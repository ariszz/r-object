//! Textures kept on disk as the GPU takes them (`<state dir>/textures/<code>/<key>.tex`): a downloaded
//! asset's texture (its upload decoded, mip-mapped and block-compressed as r-object does it) with every level's rows padded to wgpu's copy alignment. One found there goes up with one read
//! into a staging buffer and one copy per level, without decoding and compressing it again.
//!
//! Downloaded assets are keyed by URI (an asset id's download is cached for good in r-object-assets). Local files (`file://` or plain paths) are keyed by the BLAKE3 hash of their
//! raw bytes (`local:v1`), so an unchanged local texture skips PNG/JPEG decode, mip generation and
//! BC encoding across renders and wakes (and streams mips through `render::residency`), while a file
//! rewritten in place produces a new key automatically. Studio's own content and composites are made
//! every time. `<code>` is a hash of the code that makes a texture's texels (build.rs:
//! render::texels, r-object-image and its
//! locked dependencies), so another build's textures never stand in for this one's, and a rebuild
//! that changed none of it finds them all. Only a texture made from the sources its name stands for
//! is kept (texels::Made::kept). The least recently used go past [`budget`]; another code's folder a
//! day after it was last used.
//!
//! The content store (r_object_assets::store) keeps them for every state dir: a texture this state dir
//! has not kept is taken from the store's `textures/<code>/` (hard-linked in, its header checked
//! against its length first), or from another state dir that used the store, before it is made; one
//! made here goes to the store too.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use anyhow::Result;
use parking_lot::Mutex;

use super::gpu::Gpu;
use super::resources::GpuTexture;
use super::texels::TextureUse;
use super::texels::{FLAG_ALPHA, FLAG_DXT5NM, FLAG_NORMAL_RG, HEADER, header};

#[doc(hidden)]
pub use r_object_draw::render::texture_files::in_draw;
pub(crate) use in_draw::Source;

/// The code that makes a texture's texels (build.rs).
const CODE: &str = env!("R_OBJECT_TEXTURE_CODE");

/// The disk the textures may take (`R_OBJECT_TEXTURE_FILES_MB`); the least recently used go past it.
fn budget() -> u64 {
	std::env::var("R_OBJECT_TEXTURE_FILES_MB").ok().and_then(|value| value.parse::<u64>().ok()).unwrap_or(4096) << 20
}
/// The folder is pruned at most this often.
const PRUNE_EVERY: Duration = Duration::from_secs(60);
/// Another code's textures go this long after they were last used.
const OLD_CODES: Duration = Duration::from_secs(24 * 3600);
/// A code's folder marked used (its `.used` file's time) at most this often by a process.
const MARK_USED_EVERY: Duration = Duration::from_secs(3600);

static LAST_PRUNE: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether the texture of `key` (a texture cache key: a URI or an EmissiveMask's) is made from a
/// downloaded asset, which never changes.
#[doc(hidden)]
pub fn cacheable(key: &str) -> bool {
	let source = super::downloads::key_source(key);
	!key.contains('#') && matches!(r_object_assets::ContentId::parse(source), Ok(r_object_assets::ContentId::Asset { .. }))
}

/// The local file path a texture key names (no `#` fragment, composite or mask).
#[doc(hidden)]
pub fn local_file_path(key: &str) -> Option<PathBuf> {
	if key.contains('#') || key.starts_with(super::composite::KEY_PREFIX) || super::downloads::key_source(key) != key {
		return None;
	}
	match r_object_assets::ContentId::parse(key) {
		Ok(r_object_assets::ContentId::File(path)) => Some(path),
		_ => None,
	}
}

#[doc(hidden)]
pub fn directory_for(state_dir: &Path) -> PathBuf {
	state_dir.join("textures").join(CODE)
}

/// The content store's folder of this code's textures.
fn store_directory_for(store: Option<&Path>) -> Option<PathBuf> {
	store.map(|store| store.join("textures").join(CODE))
}

/// The file name the texture of `key` drawn as `usage` is kept under (`bc`: the device takes
/// block-compressed formats).
#[doc(hidden)]
pub fn name(key: &str, usage: TextureUse, bc: bool) -> String {
	let hash = blake3::hash(format!("{key}\n{usage:?}\n{bc}").as_bytes());
	format!("{}.tex", &hash.to_hex()[..32])
}

/// The file name a local file with `bytes` drawn as `usage` is kept under, keyed by its content (and apart when it
/// keeps its blue, [`keeps_blue`]: a file kept before as a BC5 normal map never stands in for it).
#[doc(hidden)]
pub fn local_name(uri: &str, bytes: &[u8], usage: TextureUse, bc: bool) -> String {
	let content = blake3::hash(bytes).to_hex();
	let kind = if super::texels::keeps_blue(uri, usage) { "local:v1:blue" } else { "local:v1" };
	name(&format!("{kind}\n{content}"), usage, bc)
}

/// Keeps `file` (render::texels makes every one) at `path`; false when it could not be written. Uses a
/// unique temp file per write (`r_object_assets::store::write`), so concurrent writers racing on the same
/// `.tex` key never collide.
#[doc(hidden)]
pub fn keep(path: &Path, file: &super::texels::Kept) -> bool {
	let written = r_object_assets::store::write(path, file.bytes()).is_ok();
	if let Some(dir) = path.parent() {
		prune_dir(dir);
	}
	written
}

/// [`keep`] of the texture made from `image` (as uploaded) for `usage`, for tests.
#[doc(hidden)]
pub fn write(path: &Path, image: &r_object_image::Image, usage: TextureUse) -> bool {
	super::texels::Kept::of(image, usage).is_some_and(|file| keep(path, &file))
}

/// Gives the content store the texture kept at `path` (a name of the same file).
#[doc(hidden)]
pub fn publish_to(path: &Path, store_root: Option<&Path>) {
	if let Some(store) = store_directory_for(store_root)
		&& let Some(name) = path.file_name()
		&& r_object_assets::store::link(path, &store.join(name)).is_ok()
		&& let Some(root) = store_root
	{
		r_object_assets::store::maybe_prune(root);
	}
}

/// Other state dirs that currently have a `textures/<CODE>` folder, cached briefly per `(store, own)`
/// so hundreds of offline texture misses do not re-read `state-dirs.txt` and stat every registered
/// state dir on every lookup.
fn other_texture_dirs(store_root: &Path, state_dir: &Path) -> Vec<PathBuf> {
	type Key = (PathBuf, PathBuf);
	type Entry = (Instant, Vec<PathBuf>);
	static CACHE: std::sync::OnceLock<Mutex<std::collections::HashMap<Key, Entry>>> = std::sync::OnceLock::new();
	const TTL: Duration = Duration::from_secs(10);
	let key = (store_root.to_path_buf(), state_dir.to_path_buf());
	let cache = CACHE.get_or_init(Default::default);
	if let Some((at, dirs)) = cache.lock().get(&key)
		&& at.elapsed() < TTL
	{
		return dirs.clone();
	}
	let dirs: Vec<PathBuf> = r_object_assets::store::state_dirs(store_root, state_dir)
		.into_iter()
		.map(|dir| dir.join("textures").join(CODE))
		.filter(|dir| dir.is_dir())
		.collect();
	let mut guard = cache.lock();
	if guard.len() > 32 {
		guard.retain(|_, (at, _)| at.elapsed() < TTL);
	}
	guard.insert(key, (Instant::now(), dirs.clone()));
	dirs
}

/// The texture kept as `name` elsewhere, the content store first, then another state dir that used
/// it: a whole file (its header checked against its length) is made this state dir's too, at `own`
/// (hard-linked), and the store's.
#[doc(hidden)]
pub fn take_kept_for(state_dir: &Path, store_root: Option<&Path>, name: &str, own: &Path, label: &str) -> Option<GpuTexture> {
	let store = store_directory_for(store_root).map(|store| (store.join(name), true));
	let others: Vec<(PathBuf, bool)> = store_root
		.map(|root| other_texture_dirs(root, state_dir))
		.unwrap_or_default()
		.into_iter()
		.map(|dir| (dir.join(name), false))
		.collect();
	take_from(store.into_iter().chain(others), own, label, store_root)
}

/// [`take_kept_for`] from `candidates` (a file, and whether it is the store's).
#[doc(hidden)]
pub fn take_from(candidates: impl Iterator<Item = (PathBuf, bool)>, own: &Path, label: &str, store_root: Option<&Path>) -> Option<GpuTexture> {
	for (candidate, in_store) in candidates {
		if !candidate.is_file() {
			continue;
		}
		// whole (its header and length agree), and marked used; the store's goes when it is not
		let Some(found) = open(&candidate, label) else {
			if in_store {
				let _ = std::fs::remove_file(&candidate);
			}
			continue;
		};
		if r_object_assets::store::link(&candidate, own).is_err() {
			return Some(found);
		}
		if !in_store {
			publish_to(own, store_root);
		}
		return open(own, label).or(Some(found));
	}
	None
}

/// The coarsest level a texture of `format`, `width` x `height` and `levels` levels may be held from:
/// its own sizes halve evenly down to it (so each level after it is the same size, and a view samples
/// its texels at the same coordinates and filter weights, as the full texture's: the shader picks
/// levels by the full size, mesh.wgsl MaterialInfo), in whole 4 x 4 blocks when block-compressed.
#[doc(hidden)]
pub fn max_base(format: r_object_image::PixelFormat, width: u32, height: u32, levels: u32) -> u32 {
	let block = if format.block_bytes().is_some() { 4 } else { 1 };
	let mut base = 0;
	while base + 1 < levels && width.is_multiple_of(block << (base + 1)) && height.is_multiple_of(block << (base + 1)) {
		base += 1;
	}
	base
}

/// The staging buffers kept texture levels go up through, a batch at a time ([`Staging::read`]): two
/// buffers taking turns, each mapped again once its last batch's copies are done (the files of one
/// read while the other's copies run), not a buffer of each texture's own: 32 MB of staging however
/// many go up (a map's 180 maps in 27 ms, as fast as each its own buffer).
#[doc(hidden)]
pub struct Staging {
	buffers: Mutex<[Option<(wgpu::Buffer, super::gpu::Submitted)>; 2]>,
}

/// Its size: the most a batch carries (larger textures go up through buffers of their own).
const STAGING_BYTES: u64 = 32 << 20;

impl Staging {
	pub fn new() -> Self {
		Self { buffers: Mutex::new([None, None]) }
	}

	/// Lets go of the buffers (an idle renderer's).
	pub fn release(&self) -> u64 {
		self.buffers.lock().iter_mut().filter_map(Option::take).map(|(buffer, _)| buffer.size()).sum()
	}

	/// Each of `wanted`'s textures' levels from its base on, read and put on the GPU (those that
	/// still need them: another render may have read them meanwhile). `room` refuses levels the GPU
	/// has no room for.
	#[doc(hidden)]
	pub fn read(&self, gpu: &Gpu, wanted: &[(&std::sync::Arc<GpuTexture>, u32)], room: &dyn Fn(u64) -> Result<()>) -> Result<()> {
		use rayon::prelude::*;
		let align = |bytes: u64| bytes.next_multiple_of(256);
		let mut small = Vec::new();
		for &(texture, base) in wanted {
			let Some(source) = texture.source() else { continue };
			let base = base.min(source.max_base);
			if align(source.span(base).0) > STAGING_BYTES {
				texture.levels_from(gpu, base, room)?;
			} else {
				small.push((texture, source, base));
			}
		}
		// as large as the batches need: a still of a few small textures takes a few MB of staging, not 32
		let size = small.iter().map(|(_, source, base)| align(source.span(*base).0)).sum::<u64>().clamp(4, STAGING_BYTES);
		let mut buffers = self.buffers.lock();
		let mut turn = 0;
		let mut rest = &small[..];
		while !rest.is_empty() {
			// a batch: as many as fit, their files held until their levels are in (Source::file)
			let mut count = 0;
			let mut end = 0;
			while count < rest.len() && end + align(rest[count].1.span(rest[count].2).0) <= STAGING_BYTES {
				end += align(rest[count].1.span(rest[count].2).0);
				count += 1;
			}
			let (batch, next) = rest.split_at(count);
			rest = next;
			let mut guards: Vec<parking_lot::MutexGuard<'_, std::fs::File>> = batch.iter().map(|(_, source, _)| source.lock()).collect();
			let todo: Vec<usize> = (0..batch.len()).filter(|&index| batch[index].0.held().is_none_or(|held| held.base > batch[index].2)).collect();
			if todo.is_empty() {
				continue;
			}
			room(todo.iter().map(|&index| batch[index].1.span(batch[index].2).1).sum())?;
			let slot = turn % 2;
			turn += 1;
			let staging = match buffers[slot].take() {
				Some((staging, copied)) => {
					// mapped again once its last batch's copies are done
					let (sender, mapped) = std::sync::mpsc::channel();
					staging.slice(..).map_async(wgpu::MapMode::Write, move |result| {
						let _ = sender.send(result);
					});
					gpu.wait_mapped(copied, &mapped)?.map_err(|error| anyhow::anyhow!("texture staging: {error}"))?;
					staging
				}
				None => gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("texture staging"), size, usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: true }),
			};
			let mut offsets = Vec::with_capacity(todo.len());
			let mut offset = 0;
			for &index in &todo {
				offsets.push(offset);
				offset += align(batch[index].1.span(batch[index].2).0);
			}
			let read = {
				let mut mapped = staging.slice(..).get_mapped_range_mut();
				let mut slices = Vec::with_capacity(todo.len());
				let mut free: &mut [u8] = &mut mapped;
				for (position, &index) in todo.iter().enumerate() {
					let length = offsets.get(position + 1).copied().unwrap_or(offset) - offsets[position];
					let (slice, after) = std::mem::take(&mut free).split_at_mut(length as usize);
					let span = batch[index].1.span(batch[index].2).0 as usize;
					slices.push((index, &mut slice[..span]));
					free = after;
				}
				let mut jobs: Vec<(&mut std::fs::File, u32, &Source, &mut [u8])> = Vec::with_capacity(todo.len());
				let mut by_index: Vec<Option<&mut std::fs::File>> = guards.iter_mut().map(|guard| Some(&mut **guard)).collect();
				for (index, slice) in slices {
					jobs.push((by_index[index].take().expect("one read per source"), batch[index].2, batch[index].1, slice));
				}
				// Not on the shared pool: every worker there can be waiting for one of these files, held until
				// their levels are in (another clip's effects load their textures on it together).
				super::inner_pool().install(|| jobs.into_par_iter().try_for_each(|(file, base, source, slice)| source.read_into(file, base, slice)))
			};
			staging.unmap();
			read?;
			let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("texture upload") });
			let made: Vec<super::resources::Held> = todo.iter().zip(&offsets).map(|(&index, &offset)| batch[index].1.make(gpu, &mut encoder, &staging, offset, batch[index].2)).collect();
			let copied = gpu.submit([encoder.finish()]);
			// held once their copies are submitted: a render's submissions after this one find them filled
			for (&index, held) in todo.iter().zip(made) {
				batch[index].0.hold(held);
			}
			drop(guards);
			buffers[slot] = Some((staging, copied));
		}
		// let go of once their copies are done: kept, they took 32 MB of a service between its jobs
		*buffers = [None, None];
		Ok(())
	}
}

/// The texture kept at `path`, its levels read once asked for ([`GpuTexture::levels_from`]); `None`
/// when there is none (or it cannot be read).
#[doc(hidden)]
pub fn open(path: &Path, label: &str) -> Option<GpuTexture> {
	let mut file = std::fs::File::options().read(true).write(true).open(path).or_else(|_| std::fs::File::open(path)).ok()?;
	let mut head = [0u8; HEADER];
	file.read_exact(&mut head).ok()?;
	let header = header(&head)?;
	if file.metadata().ok()?.len() != HEADER as u64 + header.size {
		return None;
	}
	// used: the least recently used go first
	let _ = file.set_modified(SystemTime::now());
	let flag = |bit: u32| header.flags & bit != 0;
	let source = Source {
		file: Mutex::new(file),
		format: header.format,
		width: header.width,
		height: header.height,
		levels: header.levels,
		max_base: max_base(header.format, header.width, header.height, header.levels),
		label: label.to_string(),
	};
	Some(GpuTexture::on_disk(source, header.width, header.height, [flag(FLAG_ALPHA), flag(FLAG_DXT5NM), flag(FLAG_NORMAL_RG)], header.bytes))
}

/// Opens a remote downloaded asset's persisted `.tex` file without touching the GPU, warming the OS
/// page cache sequentially through a tiny scratch buffer so wake-time uploads copy from RAM without
/// reopening files or adding to process private working set.
pub(super) fn open_prewarmed_remote(uri: &str, usage: TextureUse, bc: bool, config: &r_object_assets::AssetConfig) -> Option<GpuTexture> {
	if config.refresh || !cacheable(uri) {
		return None;
	}
	let state_dir = &config.state_dir;
	let store_root = config.store.as_deref();
	let dir = directory_for(state_dir);
	let name = name(uri, usage, bc);
	let own = dir.join(&name);
	let texture = open(&own, uri).or_else(|| take_kept_for(state_dir, store_root, &name, &own, uri))?;
	mark_used_in(&dir);
	if let Some(source) = texture.source() {
		let mut file = source.lock();
		let mut scratch = [0u8; 64 << 10];
		while let Ok(read) = file.read(&mut scratch) {
			if read == 0 {
				break;
			}
		}
	}
	Some(texture)
}

/// Marks this code's folder used (its `.used` file's time, which another code's prune goes by: a
/// folder read from, not written to, keeps its own time), at most every [`MARK_USED_EVERY`].
#[doc(hidden)]
pub fn mark_used_in(folder: &Path) {
	static LAST: Mutex<Option<Instant>> = Mutex::new(None);
	let mut last = LAST.lock();
	if last.is_some_and(|when| when.elapsed() < MARK_USED_EVERY) {
		return;
	}
	*last = Some(Instant::now());
	let _ = std::fs::create_dir_all(folder);
	let _ = std::fs::write(folder.join(".used"), b"");
}

/// Keeps the folder within [`budget`] (the least recently used go) and removes other codes' folders
/// unused for [`OLD_CODES`], at most every [`PRUNE_EVERY`].
fn prune_dir(directory: &Path) {
	{
		let mut last = LAST_PRUNE.lock();
		if last.is_some_and(|when| when.elapsed() < PRUNE_EVERY) {
			return;
		}
		*last = Some(Instant::now());
	}
	let modified = |path: &Path| std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok();
	if let Some(parent) = directory.parent()
		&& let Ok(entries) = std::fs::read_dir(parent)
	{
		for entry in entries.flatten() {
			let path = entry.path();
			// last used: written to (the folder's time) or read from (its `.used` file's, mark_used)
			let used = modified(&path).max(modified(&path.join(".used")));
			if path != directory && path.is_dir() && used.and_then(|time| time.elapsed().ok()).is_some_and(|idle| idle > OLD_CODES) {
				let _ = std::fs::remove_dir_all(&path);
			}
		}
	}
	let Ok(entries) = std::fs::read_dir(directory) else {
		return;
	};
	let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
		.flatten()
		.filter(|entry| entry.path().extension().is_some_and(|extension| extension == "tex"))
		.filter_map(|entry| {
			let metadata = entry.metadata().ok()?;
			Some((metadata.modified().ok()?, metadata.len(), entry.path()))
		})
		.collect();
	let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
	let budget = budget();
	if total <= budget {
		return;
	}
	files.sort();
	// down to three quarters, so a full folder is not pruned again at once
	for (_, size, path) in files {
		if total <= budget / 4 * 3 {
			break;
		}
		if std::fs::remove_file(&path).is_ok() {
			total -= size;
		}
	}
}

