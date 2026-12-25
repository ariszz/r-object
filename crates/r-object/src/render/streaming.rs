//! A window can omit parts and maps while their assets load. A normal render
//! of the same clip (including a screenshot) always resolves the complete material.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use r_object_assets::{Download, LocalMiss};

use super::resources::{GpuTexture, TextureUse};
use super::{ClipKept, PartMaterial, RenderStats, Renderer, Scene, ViewImage, ViewRequest, downloads};

/// Threads that download, and threads that only load what is on disk: a download never stands in
/// front of those.
const WORKERS: usize = 3;
const LOCAL_WORKERS: usize = 4;
const QUEUE_SIZE: usize = 512;
const HISTORY_LIMIT: usize = 4096;

pub(super) type FrameMaps<'a> = (&'a MapStream, &'a Mutex<Vec<Arc<GpuTexture>>>);

#[derive(Clone, Eq, PartialEq, Hash)]
enum Key {
	Image(String, TextureUse),
	Pack(String),
	Sky,
	Detail,
	Mesh(String),
	/// (a union with the bits of its SmoothingAngle)
	Union(String, u32),
	InlineUnion(Arc<Vec<u8>>, u32),
	Skin(String),
	Occluder(String),
}

fn remote(uri: &str) -> bool {
	matches!(r_object_assets::ContentId::parse(uri), Ok(r_object_assets::ContentId::Asset { .. }))
}

/// `R_OBJECT_STREAM_LOCAL=0`: every load on the downloading threads, in the order asked for.
fn local_lane() -> bool {
	static LOCAL: OnceLock<bool> = OnceLock::new();
	*LOCAL.get_or_init(|| std::env::var("R_OBJECT_STREAM_LOCAL").as_deref() != Ok("0"))
}

/// A window's downloads are looked up together and made side by side: in the owner's lobby a file that
/// had to be downloaded was drawn 1.2 s after it was asked for (p50), against 3.6 s one at a time.
/// `R_OBJECT_STREAM_BATCH=0`: each download is looked up and fetched by the thread that loads it, as before.
/// A draw that asks for an image or a mesh whose file is on disk reads it itself and draws it in the same frame. In
/// the owner's lobby such a file was ready 12 ms after a draw asked (p50) and drawn 141 ms after: by the next draw,
/// one that re-prepared every part that had waited. `R_OBJECT_INLINE_LOCAL=0`: the draw only asks, as before.
fn inline_local() -> bool {
	static ON: OnceLock<bool> = OnceLock::new();
	#[cfg(test)]
	if tests::QUEUE_ONLY.with(std::cell::Cell::get) {
		return false;
	}
	*ON.get_or_init(|| std::env::var("R_OBJECT_INLINE_LOCAL").as_deref() != Ok("0"))
}

/// What one thread spends reading files its draws asked for, in any [`INLINE_WINDOW`]: past it, the draw asks the
/// threads behind the queue, as before, so a frame that meets many new files is not held up by them.
const INLINE_BUDGET: Duration = Duration::from_millis(2);
const INLINE_WINDOW: Duration = Duration::from_millis(16);

thread_local! {
	/// This thread's [`INLINE_WINDOW`]: when it began, and what was spent in it
	static INLINE_SPENT: std::cell::Cell<(Option<Instant>, Duration)> = const { std::cell::Cell::new((None, Duration::ZERO)) };
}

/// A window's list ([`Renderer::window_loads`]) holds what its draws found loaded already too (an earlier window's or a
/// warm-up's), and its skins: in the owner's lobby 47 images a window drew were loaded before it asked, so no later
/// window read them ahead. `R_OBJECT_LIST_USED=0`: the list is only the images and meshes the window loaded, as before.
fn list_used() -> bool {
	static ON: OnceLock<bool> = OnceLock::new();
	*ON.get_or_init(|| std::env::var("R_OBJECT_LIST_USED").as_deref() != Ok("0"))
}

fn batched() -> bool {
	static BATCHED: OnceLock<bool> = OnceLock::new();
	*BATCHED.get_or_init(|| std::env::var("R_OBJECT_STREAM_BATCH").as_deref() != Ok("0"))
}

impl Key {
	/// The files a load of this reads from the network, as far as its name says.
	fn downloads(&self) -> Vec<Download> {
		match self {
			Key::Image(uri, _) => vec![Download::Asset(downloads::key_source(uri).to_owned())],
			Key::Mesh(uri) if uri.starts_with(super::HEAD_MESH) && matches!(super::MeshVariant::source(uri), Ok((_, super::MeshVariant::HeadInset(_)))) => {
				vec![Download::Asset(super::HEAD_MESH.to_owned())]
			}
			Key::Mesh(uri) | Key::Skin(uri) | Key::Occluder(uri) => vec![Download::Asset(uri.clone())],
			Key::Union(uri, _) | Key::Pack(uri) => vec![Download::Asset(uri.clone())],
			Key::InlineUnion(..) | Key::Sky | Key::Detail => Vec::new(),
		}
	}
}

#[derive(Default)]
pub(super) struct Loads {
	queue: OnceLock<mpsc::SyncSender<Key>>,
	worker_assets: OnceLock<r_object_assets::Assets>,
	/// What is on its way, and when a draw last asked for it: the latest is downloaded first.
	pending: Mutex<HashMap<Key, Instant>>,
	images: Mutex<HashSet<String>>,
	/// Every download a load so far is made of, and when it was first loaded.
	downloads: Mutex<HashMap<Download, Instant>>,
	/// Every image and mesh loaded so far ([`load_line`]), and when it first was: what a later window reads ahead.
	loaded: Mutex<HashMap<String, Instant>>,
	/// Where the window's lookups began in the texture, mesh and skin caches ([`super::resources::Cache::mark`]): what
	/// its draws found there is on its list ([`Renderer::window_loads`]) whoever loaded it
	asked_from: OnceLock<[u64; 3]>,
	sky: Mutex<WindowSky>,
	changed: AtomicBool,
	// A request during this draw makes its picture incomplete even if the worker has
	// finished by the time the capture checks the queue.
	requested: AtomicBool,
	/// Every request a draw made, whether or not it was queued already.
	requests: AtomicU64,
	// A shared material input changed. Unlike a part map this can affect the whole scene.
	geometry_pending: AtomicBool,
	#[cfg(test)]
	done: parking_lot::Condvar,
}

/// Only keep the newest lighting request when the time of day changes every frame.
#[derive(Default)]
struct WindowSky {
	wanted: Option<crate::scene::Environment>,
	last: std::sync::Weak<super::EnvironmentMaps>,
}

#[derive(Default)]
pub(super) struct MapStream {
	active: AtomicBool,
	loads: OnceLock<Arc<Loads>>,
}

impl ClipKept {
	/// Remote image assets requested by this window, for a later cache warmup.
	/// Includes maps on parts which have since left the scene.
	pub fn streamed_images(&self) -> Vec<String> {
		let Some(loads) = self.maps.loads.get() else { return Vec::new() };
		let mut images: Vec<_> = loads.images.lock().iter().cloned().collect();
		images.sort_unstable();
		images
	}

	/// The downloads that what this window has drawn is made of, the first wanted first, and when that
	/// was: to have them on disk before a later window asks ([`r_object_assets::Fetcher::background`]).
	pub fn streamed_downloads(&self) -> Vec<(Download, Instant)> {
		let Some(loads) = self.maps.loads.get() else { return Vec::new() };
		let mut downloads: Vec<_> = loads.downloads.lock().iter().map(|(download, at)| (download.clone(), *at)).collect();
		downloads.sort_unstable_by_key(|(_, at)| *at);
		downloads
	}
}

impl Renderer {
	/// The images, meshes and skins `kept`'s window drew, the first loaded first, as [`Renderer::read_ahead`] takes them:
	/// what it loaded and what its draws found loaded already, by an earlier window or a
	/// warm-up ([`list_used`]). Only what a file or a download names: a local file's key stamps its state on disk.
	pub fn window_loads(&self, kept: &ClipKept) -> Vec<String> {
		let Some(loads) = kept.maps.loads.get() else { return Vec::new() };
		let mut lines = loads.loaded.lock().clone();
		if let Some(&[textures, meshes, skins]) = loads.asked_from.get().filter(|_| list_used()) {
			// (a key that names its asset as the window asked for it: a read-ahead of it fills this same entry)
			let named = |uri: &str| !uri.starts_with(super::composite::KEY_PREFIX) && super::local_snapshot_for(uri).is_none() && super::content_key(uri) == uri;
			let mut found = Vec::new();
			found.extend(self.textures.asked_since(textures).into_iter().filter(|((uri, _), _)| named(uri)).map(|((uri, usage), at)| (Key::Image(uri, usage), at)));
			found.extend(self.meshes.asked_since(meshes).into_iter().filter_map(|(key, at)| Some((Key::Mesh(key.strip_prefix("mesh:").filter(|uri| named(uri))?.to_owned()), at))));
			found.extend(self.skins.sources.asked_since(skins).into_iter().filter(|(uri, _)| named(uri)).map(|(uri, at)| (Key::Skin(uri), at)));
			for (key, at) in found {
				if let Some(line) = load_line(&key) {
					lines.entry(line).and_modify(|first| *first = (*first).min(at)).or_insert(at);
				}
			}
		}
		let mut lines: Vec<_> = lines.into_iter().collect();
		lines.sort_unstable_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
		lines.into_iter().map(|(line, _)| line).collect()
	}

	pub(super) fn surface_image(&self, uri: &str) -> anyhow::Result<Arc<GpuTexture>> {
		let Some(stream) = self.surface_stream() else { return self.load_whole(uri, TextureUse::Data) };
		let result = stream.image(self, uri, TextureUse::Data);
		if result.as_ref().is_err_and(|error| error.is::<Pending>()) {
			stream.geometry_pending.store(true, Ordering::Release);
		}
		result
	}

	pub(super) fn surface_stream(&self) -> Option<&Arc<Loads>> {
		static SURFACES: OnceLock<bool> = OnceLock::new();
		self.stream.as_ref().filter(|_| *SURFACES.get_or_init(|| std::env::var("R_OBJECT_STREAM_SURFACES").as_deref() != Ok("0")))
	}

	pub(super) fn sky_stream(&self) -> Option<&Arc<Loads>> {
		static SKY: OnceLock<bool> = OnceLock::new();
		self.stream.as_ref().filter(|_| *SKY.get_or_init(|| std::env::var("R_OBJECT_STREAM_SKY").as_deref() != Ok("0")))
	}

	pub(super) fn mesh_stream(&self) -> Option<&Arc<Loads>> {
		static MESHES: OnceLock<bool> = OnceLock::new();
		self.stream.as_ref().filter(|_| *MESHES.get_or_init(|| std::env::var("R_OBJECT_STREAM_MESHES").as_deref() != Ok("0")))
	}

	pub(super) fn union_stream(&self) -> Option<&Arc<Loads>> {
		static UNIONS: OnceLock<bool> = OnceLock::new();
		self.stream.as_ref().filter(|_| *UNIONS.get_or_init(|| std::env::var("R_OBJECT_STREAM_UNIONS").as_deref() != Ok("0")))
	}

	pub(super) fn effect_stream(&self) -> Option<&Arc<Loads>> {
		static EFFECTS: OnceLock<bool> = OnceLock::new();
		self.stream.as_ref().filter(|_| *EFFECTS.get_or_init(|| std::env::var("R_OBJECT_STREAM_EFFECTS").as_deref() != Ok("0")))
	}

	pub(super) fn effect_image(&self, uri: &str, usage: TextureUse) -> anyhow::Result<Arc<GpuTexture>> {
		match self.effect_stream() {
			Some(stream) => stream.image(self, uri, usage),
			None => self.load_whole(uri, usage),
		}
	}

	/// The worlds in ViewportFrames stream as the window's own does.
	fn world_stream(&self) -> Option<&Arc<Loads>> {
		static WORLDS: OnceLock<bool> = OnceLock::new();
		self.stream.as_ref().filter(|_| *WORLDS.get_or_init(|| std::env::var("R_OBJECT_STREAM_WORLDS").as_deref() != Ok("0")))
	}

	/// What the world of one of a view's ViewportFrames keeps between frames. In a window's draw it loads
	/// beside the frames too, on the window's workers; a capture of the same clip waits for it.
	pub(super) fn world_clip(&self, clip: &ClipKept, key: String) -> Arc<ClipKept> {
		let world = clip.worlds.lock().entry(key).or_insert_with(|| Arc::new(ClipKept::new())).clone();
		world.maps.active.store(clip.maps.active() && self.world_stream().is_some(), Ordering::Release);
		if let Some(loads) = clip.maps.loads.get() {
			let _ = world.maps.loads.set(loads.clone());
		}
		world
	}

	fn decal_stream(&self) -> Option<&Arc<Loads>> {
		static DECALS: OnceLock<bool> = OnceLock::new();
		self.stream.as_ref().filter(|_| *DECALS.get_or_init(|| std::env::var("R_OBJECT_STREAM_DECALS").as_deref() != Ok("0")))
	}

	pub(super) fn decal_texture(&self, uri: &str, stand_ins: Option<&super::ClipStandIns>) -> anyhow::Result<Arc<GpuTexture>> {
		if let Some(stream) = self.decal_stream() {
			return stream.image(self, uri, TextureUse::Color);
		}
		self.load_texture_in(uri, TextureUse::Color, stand_ins)
	}

	/// Draw one frame of an interactive window. A cold image map arrives on a later frame.
	/// Use `render_kept` for captures, playback and comparisons, even on this same clip.
	pub fn render_interactive(&self, scene: &Scene, views: &[ViewRequest], kept: &mut ClipKept) -> anyhow::Result<(Vec<ViewImage>, RenderStats)> {
		self.with_window(kept, |renderer, kept| renderer.render_kept(scene, views, kept))
	}

	/// A profiler shot may be deferred, unlike an explicit screenshot. A pipelined
	/// window may already be on a different scene from the last draw, so check both
	/// for outstanding work and for requests made while preparing this exact view.
	pub fn try_capture_interactive(&self, scene: &Scene, view: ViewRequest, kept: &mut ClipKept) -> anyhow::Result<Option<(impl FnOnce() -> anyhow::Result<ViewImage> + Send + use<>, RenderStats)>> {
		if kept.maps.loads.get().is_some_and(|loads| !loads.pending.lock().is_empty()) {
			return Ok(None);
		}
		self.with_window(kept, |renderer, kept| {
			if let Some(loads) = &renderer.stream {
				loads.requested.store(false, Ordering::Release);
			}
			let shot = renderer.capture_kept(scene, view, kept)?;
			if renderer.stream.as_ref().is_some_and(|loads| loads.requested.load(Ordering::Acquire)) {
				return Ok(None);
			}
			Ok(Some(shot))
		})
	}

	fn with_window<T>(&self, kept: &mut ClipKept, draw: impl FnOnce(&Self, &ClipKept) -> anyhow::Result<T>) -> anyhow::Result<T> {
		static ENABLED: OnceLock<bool> = OnceLock::new();
		// The caller chooses whether to wait. Window playback can draw a Scene with
		// live=false (immutable geometry), including when a new place opens.
		let active = *ENABLED.get_or_init(|| std::env::var("R_OBJECT_STREAM_MAPS").as_deref() != Ok("0"));
		kept.maps.active.store(active, Ordering::Release);
		let result = if active {
			// A frame has a nonblocking view of the same caches. Workers and captures
			// keep their ordinary handles, even if they run alongside this draw.
			let mut window = self.with_assets(self.assets.clone());
			let loads = kept.maps.loads.get_or_init(Default::default);
			loads.asked_from.get_or_init(|| [self.textures.mark(), self.meshes.mark(), self.skins.sources.mark()]);
			window.stream = Some(loads.clone());
			// An explicit rollback can restore a synchronous loader. In ordinary play
			// only the workers have a handle that can fetch or join a cache load.
			if window.mesh_stream().is_some() && window.union_stream().is_some() && window.surface_stream().is_some()
				&& window.decal_stream().is_some() && window.effect_stream().is_some() && window.sky_stream().is_some()
				&& window.world_stream().is_some()
			{
				loads.worker_assets.get_or_init(|| self.assets.clone());
				window.assets = self.assets.without_fetches();
			}
			let drawn = draw(&window, kept);
			// Every lookup of a window's draw goes through its stream. One that does not is a bug: it fails
			// a test, and in an app its asset is missing from this picture, which the log says once.
			if let Some(asset) = window.assets.blocked_fetch() {
				#[cfg(test)]
				panic!("a window draw reached a blocking asset lookup: {asset}");
				#[cfg(not(test))]
				{
					static SAID: AtomicBool = AtomicBool::new(false);
					if !SAID.swap(true, Ordering::Relaxed) {
						eprintln!("r-object: a window draw reached a blocking asset lookup: {asset}");
					}
				}
			}
			drawn
		} else {
			draw(self, kept)
		};
		kept.maps.active.store(false, Ordering::Release);
		result
	}
}

impl MapStream {
	pub(super) fn active(&self) -> bool {
		self.active.load(Ordering::Acquire)
	}

	/// The requests draws have made so far. A preparation that added none is complete.
	pub(super) fn requests(&self) -> u64 {
		self.loads.get().map_or(0, |loads| loads.requests.load(Ordering::Acquire))
	}

	/// The next regular render must also revisit any incomplete parts, even if their loads
	/// are still in flight. Its normal cache lookup waits for the worker in that case.
	pub(super) fn refresh(&self) -> bool {
		self.loads.get().is_some_and(|loads| !self.active() || loads.changed.swap(false, Ordering::AcqRel))
	}

	pub(super) fn retry_geometry(&self) -> bool {
		self.loads.get().is_some_and(|loads| loads.geometry_pending.swap(false, Ordering::AcqRel))
	}

	/// The threads behind the queue. Each key is first loaded from disk alone, on threads that never
	/// wait for the network; the ones that lack a file go on to the threads that download.
	fn workers(renderer: &Renderer, loads: &Arc<Loads>) -> mpsc::SyncSender<Key> {
		let (send, receive) = mpsc::sync_channel::<Key>(QUEUE_SIZE);
		let assets = loads.worker_assets.get().unwrap_or(&renderer.assets).clone();
		let downloader = renderer.with_assets(assets.clone());
		if !local_lane() {
			Self::spawn(WORKERS, "r-object-map", receive, loads, move |loads, key| {
				loads.load(&downloader, &key);
				loads.finish(&key);
			});
			return send;
		}
		// unbounded: what it holds is in `pending`, each key once
		let (download, downloads) = mpsc::channel::<Key>();
		let reader = renderer.with_assets(assets.clone());
		let read = move |loads: &Loads, key: &Key| {
			let local = reader.with_assets(reader.assets.local_only());
			loads.load(&local, key);
			local.assets.local_miss()
		};
		let read = Arc::new(read);
		// what the batch has downloaded is on disk: read on threads of its own too, so that a download it
		// could not make, left to the downloading threads, stands in front of none
		let fetcher = batched().then(|| {
			let (ready, landed) = mpsc::channel::<Key>();
			let (read, download) = (read.clone(), download.clone());
			Self::spawn(LOCAL_WORKERS, "r-object-landed", landed, loads, move |loads, key| {
				if read(loads, &key).is_none() || download.send(key.clone()).is_err() {
					loads.finish(&key);
				}
			});
			let wanted = Arc::downgrade(loads);
			let rank = move |key: &Key| wanted.upgrade()?.pending.lock().get(key).copied();
			r_object_assets::Fetcher::new(&assets, rank, move |key| {
				let _ = ready.send(key);
			})
		});
		Self::spawn(WORKERS, "r-object-map", downloads, loads, move |loads, key| {
			loads.load(&downloader, &key);
			loads.finish(&key);
		});
		Self::spawn(LOCAL_WORKERS, "r-object-disk", receive, loads, move |loads, key| {
			// (the detail maps are read past the caches that drop an unfinished load)
			let miss = if matches!(key, Key::Detail) { Some(LocalMiss::Busy) } else { read(loads, &key) };
			match (miss, &fetcher) {
				(None, _) => loads.finish(&key),
				(Some(LocalMiss::Download), Some(fetcher)) => {
					let downloads = key.downloads();
					fetcher.request(key, &downloads);
				}
				// (another thread's load of the same thing is joined on the downloading threads)
				_ => {
					if download.send(key.clone()).is_err() {
						loads.finish(&key);
					}
				}
			}
		});
		send
	}

	fn spawn(threads: usize, name: &str, receive: mpsc::Receiver<Key>, loads: &Arc<Loads>, work: impl Fn(&Loads, Key) + Send + Sync + 'static) {
		let receive = Arc::new(Mutex::new(receive));
		let work = Arc::new(work);
		for _ in 0..threads {
			let (receive, work, loads) = (receive.clone(), work.clone(), Arc::downgrade(loads));
			let _ = std::thread::Builder::new().name(name.into()).spawn(move || {
				loop {
					let Ok(key) = receive.lock().recv() else { break };
					let Some(loads) = loads.upgrade() else { break };
					work(&loads, key);
				}
			});
		}
	}

	/// Whether a TexturePack's description, which says which maps to stream, is still on its way.
	pub(super) fn pack_pending(&self, renderer: &Renderer, uri: &str) -> bool {
		if !self.active() || (renderer.surface_stream().is_none() && !remote(uri)) {
			return false;
		}
		let pack = super::content_key(uri);
		renderer.packs.get(&pack).is_none() && !renderer.packs.failed(&pack) && self.schedule(renderer, Key::Pack(uri.to_owned()))
	}

	pub(super) fn pending(&self, renderer: &Renderer, uri: &str, usage: TextureUse, held: &Mutex<Vec<Arc<GpuTexture>>>) -> bool {
		if !self.active() {
			return false;
		}
		if let Some(stream) = renderer.surface_stream() {
			return match stream.image(renderer, uri, usage) {
				Ok(texture) => {
					held.lock().push(texture);
					false
				}
				Err(error) => error.is::<Pending>(),
			};
		}
		let source = downloads::key_source(uri);
		if !remote(source) {
			return false;
		}
		let key = (uri.to_string(), usage);
		if self.loads.get().is_some_and(|loads| loads.pending.lock().contains_key(&Key::Image(key.0.clone(), usage))) {
			return true;
		}
		if let Some(texture) = renderer.textures.get(&key) {
			held.lock().push(texture);
			return false;
		}
		!renderer.textures.failed(&key) && self.schedule(renderer, Key::Image(key.0, usage))
	}

	fn schedule(&self, renderer: &Renderer, key: Key) -> bool {
		let loads = self.loads.get_or_init(Default::default);
		loads.schedule(renderer, key)
	}
}

#[derive(Debug)]
pub(super) struct Pending;

impl std::fmt::Display for Pending {
	fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		out.write_str("asset still loading")
	}
}

impl Loads {
	/// Loads `key` into the renderer's caches: the normal texture cache owns both the result and the
	/// retry policy for failures.
	fn load(&self, worker: &Renderer, key: &Key) {
		{
			let now = Instant::now();
			let mut downloads = self.downloads.lock();
			for download in key.downloads() {
				downloads.entry(download).or_insert(now);
			}
			drop(downloads);
			if let Some(line) = load_line(key) {
				self.loaded.lock().entry(line).or_insert(now);
			}
		}
		match key {
			Key::Image(uri, usage) => {
				{
					let mut images = self.images.lock();
					if images.len() < HISTORY_LIMIT {
						images.insert(downloads::key_source(uri).to_owned());
					}
				}
				let _ = worker.load_whole(uri, *usage);
			}
			Key::Mesh(uri) => {
				let _ = worker.load_mesh(uri);
			}
			Key::Union(uri, smoothing) => {
				let _ = worker.load_union(Some(uri), None, f32::from_bits(*smoothing));
			}
			Key::InlineUnion(data, smoothing) => {
				let _ = worker.load_union(None, Some(data), f32::from_bits(*smoothing));
			}
			Key::Skin(uri) => {
				let _ = worker.load_skin_source(uri);
			}
			Key::Occluder(uri) => {
				let _ = worker.cost_mesh(uri, &crate::cost::meshes::canonical(uri));
			}
			Key::Detail => {
				worker.detail_maps(&mut Vec::new());
			}
			Key::Sky => {
				let wanted = self.sky.lock().wanted.take();
				if let Some(environment) = wanted {
					let scene = Scene { environment, ..Default::default() };
					let maps = worker.environment(&scene, &mut Vec::new(), &mut 0);
					let mut sky = self.sky.lock();
					if worker.assets.local_miss().is_some() {
						// made without a file it lacks: made again, unless a newer one is wanted by now
						sky.wanted.get_or_insert(scene.environment);
					} else {
						sky.last = Arc::downgrade(&maps);
					}
				}
			}
			Key::Pack(uri) => {
				let _ = worker.texture_pack(uri);
			}
		}
	}

	fn finish(&self, key: &Key) {
		let mut pending = self.pending.lock();
		pending.remove(key);
		self.changed.store(true, Ordering::Release);
		#[cfg(test)]
		self.done.notify_all();
	}

	pub(super) fn defer_capture(&self) {
		self.requests.fetch_add(1, Ordering::AcqRel);
		self.requested.store(true, Ordering::Release);
	}

	pub(super) fn detail(self: &Arc<Self>, renderer: &Renderer) {
		self.geometry_pending.store(true, Ordering::Release);
		self.schedule(renderer, Key::Detail);
	}

	pub(super) fn sky(self: &Arc<Self>, renderer: &Renderer, scene: &Scene) -> Arc<super::EnvironmentMaps> {
		let last = {
			let mut sky = self.sky.lock();
			sky.wanted = Some(scene.environment.clone());
			sky.last.upgrade()
		};
		self.schedule(renderer, Key::Sky);
		last.unwrap_or_else(|| renderer.gradient_environment())
	}

	/// Only a complete upload can be bound without a synchronous read of the mip levels.
	pub(super) fn image(self: &Arc<Self>, renderer: &Renderer, uri: &str, usage: TextureUse) -> anyhow::Result<Arc<GpuTexture>> {
		let ready = || match renderer.textures.ready(&(super::content_key(uri), usage)) {
			Some(Ok(texture)) if texture.held().is_none_or(|held| held.base != 0) => None,
			ready => ready,
		};
		if let Some(result) = ready() {
			return result;
		}
		// (read here, a file that failed is asked for as before: its failure reaches the draw the way it always did)
		let key = Key::Image(uri.to_owned(), usage);
		if self.inline(renderer, &key)
			&& let Some(Ok(texture)) = ready()
		{
			return Ok(texture);
		}
		Err(self.request(renderer, key))
	}

	/// [`Loads::inline`] for a mesh: true when it is ready now.
	pub(super) fn inline_mesh(&self, renderer: &Renderer, uri: &str) -> bool {
		self.inline(renderer, &Key::Mesh(uri.to_owned()))
	}

	/// Reads `key` on this thread when its file is on disk and the thread's [`INLINE_BUDGET`] allows ([`inline_local`]):
	/// true when it loaded. Not one a thread behind the queue has already (it is joined there), nor a download.
	fn inline(&self, renderer: &Renderer, key: &Key) -> bool {
		if !inline_local() || !local_lane() || !matches!(key, Key::Image(..) | Key::Mesh(_)) || self.pending.lock().contains_key(key) {
			return false;
		}
		let now = Instant::now();
		let allowed = INLINE_SPENT.with(|spent| match spent.get() {
			(Some(began), used) if now.duration_since(began) < INLINE_WINDOW => used < INLINE_BUDGET,
			_ => {
				spent.set((Some(now), Duration::ZERO));
				true
			}
		});
		if !allowed {
			return false;
		}
		let local = renderer.with_assets(self.worker_assets.get().unwrap_or(&renderer.assets).local_only());
		self.load(&local, key);
		let used = now.elapsed();
		INLINE_SPENT.with(|spent| {
			let (began, spent_so_far) = spent.get();
			spent.set((began, spent_so_far + used));
		});
		local.assets.local_miss().is_none()
	}

	fn request(self: &Arc<Self>, renderer: &Renderer, key: Key) -> anyhow::Error {
		self.schedule(renderer, key);
		anyhow::Error::msg(Pending)
	}

	pub(super) fn mesh(self: &Arc<Self>, renderer: &Renderer, uri: &str) -> anyhow::Error {
		self.request(renderer, Key::Mesh(uri.to_owned()))
	}

	pub(super) fn union(self: &Arc<Self>, renderer: &Renderer, asset: Option<&str>, data: Option<&Arc<Vec<u8>>>, smoothing: f32) -> anyhow::Error {
		let key = match data {
			Some(data) => Key::InlineUnion(data.clone(), smoothing.to_bits()),
			None => Key::Union(asset.expect("union cache key requires an asset or data").to_owned(), smoothing.to_bits()),
		};
		self.request(renderer, key)
	}

	pub(super) fn skin(self: &Arc<Self>, renderer: &Renderer, uri: &str) -> anyhow::Error {
		self.request(renderer, Key::Skin(uri.to_owned()))
	}

	pub(super) fn occluder(self: &Arc<Self>, renderer: &Renderer, uri: &str) -> anyhow::Error {
		self.request(renderer, Key::Occluder(uri.to_owned()))
	}

	fn schedule(self: &Arc<Self>, renderer: &Renderer, key: Key) -> bool {
		self.defer_capture();
		let queue = self.queue.get_or_init(|| MapStream::workers(renderer, self));
		let mut pending = self.pending.lock();
		if pending.insert(key.clone(), Instant::now()).is_none() {
			match queue.try_send(key) {
				Ok(()) => {}
				Err(mpsc::TrySendError::Full(key)) => {
					// Retry after the workers make room. Never block the drawing thread on a full queue.
					pending.remove(&key);
				}
				Err(mpsc::TrySendError::Disconnected(key)) => {
					pending.remove(&key);
					return false;
				}
			}
		}
		true
	}
}

impl MapStream {
	pub(super) fn stream(&self, renderer: &Renderer, material: &mut PartMaterial, held: &Mutex<Vec<Arc<GpuTexture>>>) {
		if !self.active() {
			return;
		}
		let mut omit = |slot: &mut Option<String>, usage, flags: u32| {
			if slot.as_deref().is_some_and(|uri| self.pending(renderer, uri, usage, held)) {
				*slot = None;
				material.flags &= !flags;
				material.streaming = true;
			}
		};
		let key = &mut material.key;
		let color = super::TEX_COLOR | super::TEX_SRGB | super::TEX_ALPHA_OVERLAY | super::TEX_ALPHA_TRANSPARENCY | super::TEX_ALPHA_TINTMASK;
		omit(&mut key.color, TextureUse::Color, color);
		omit(&mut key.normal, TextureUse::Normal, super::TEX_NORMAL);
		omit(&mut key.metalness, TextureUse::Scalar, super::TEX_METALNESS);
		omit(&mut key.roughness, TextureUse::Scalar, super::TEX_ROUGHNESS);
		omit(&mut key.emissive, TextureUse::Color, super::TEX_EMISSIVE);
	}
}

/// A load as a line of [`Renderer::window_loads`]: `image <use> <uri>`, `mesh <uri>` or `skin <uri>` ([`list_used`]);
/// the others are not read ahead (the sky is made of a scene's lighting, not a file).
fn load_line(key: &Key) -> Option<String> {
	match key {
		Key::Image(uri, usage) => Some(format!("image {usage:?} {uri}")),
		Key::Mesh(uri) => Some(format!("mesh {uri}")),
		Key::Skin(uri) if list_used() => Some(format!("skin {uri}")),
		_ => None,
	}
}

fn parse_load_line(line: &str) -> Option<Key> {
	let (kind, rest) = line.split_once(' ')?;
	match kind {
		"image" => {
			let (usage, uri) = rest.split_once(' ')?;
			let usage = match usage {
				"Color" => TextureUse::Color,
				"Data" => TextureUse::Data,
				"Normal" => TextureUse::Normal,
				"Scalar" => TextureUse::Scalar,
				_ => return None,
			};
			Some(Key::Image(uri.to_owned(), usage))
		}
		"mesh" => Some(Key::Mesh(rest.to_owned())),
		"skin" => Some(Key::Skin(rest.to_owned())),
		_ => None,
	}
}

/// A [`Renderer::read_ahead`] under way: stops when dropped (each thread after the file it is on).
pub struct ReadAhead {
	stop: Arc<AtomicBool>,
	/// Files loaded, not loaded (not on disk, left to the window, or failing), and stopped at the byte cap
	pub loaded: Arc<AtomicU64>,
	pub absent: Arc<AtomicU64>,
	pub capped: Arc<AtomicBool>,
	/// What it loaded, held until a draw asks for it (the draw holds it then) or [`HOLD_FOR`] after it began: a cache
	/// drops what nothing holds once past its budget, least recently used first, and what was read ahead is used least
	/// recently until a draw asks (the lobby's images, read 5 s in and asked for 50 s in, were gone by then).
	_held: Arc<Mutex<Held>>,
	/// What a draw asked for while held, and what it let go of unasked at [`HOLD_FOR`]
	pub asked: Arc<AtomicU64>,
	pub never_asked: Arc<AtomicU64>,
}

/// How long a read-ahead holds what no draw has asked for: the first minutes of a visit, where what the place's last
/// window drew is drawn again.
const HOLD_FOR: Duration = Duration::from_secs(120);

/// How often it looks for what a draw has asked for.
const HOLD_LOOK: Duration = Duration::from_millis(500);

/// A read-ahead sized by the GPU it loads into ([`read_ahead_cap`], [`gpu_pressed`]): at most an eighth of the
/// memory budget the system gives the process, meshes counted beside textures, and what no draw has asked for let go
/// once the GPU is past [`PRESSED_PERCENT`] of that budget. The owner's lobby read ahead 0.62 GiB more with a window's
/// whole list; on a 4 GB card that is a quarter of the GPU. `R_OBJECT_READ_AHEAD_VRAM=0`: only the caller's byte cap,
/// on textures, held for [`HOLD_FOR`] whatever the GPU holds, as before.
fn ahead_by_vram() -> bool {
	static ON: OnceLock<bool> = OnceLock::new();
	*ON.get_or_init(|| std::env::var("R_OBJECT_READ_AHEAD_VRAM").as_deref() != Ok("0"))
}

/// The share of the GPU's budget past which a read-ahead lets go of what no draw has asked for: under the point where
/// the renderer refuses new loads ([`super::Renderer::gpu_room`], 90 % by default), so a draw's own load never is.
const PRESSED_PERCENT: u64 = 80;

/// The bytes a read-ahead may hold: the caller's cap, and at most an eighth of the GPU's budget where it is known.
fn read_ahead_cap(most_bytes: u64, vram: Option<&super::gpu::Vram>) -> u64 {
	match vram.filter(|vram| vram.budget > 0 && ahead_by_vram()) {
		Some(vram) => most_bytes.min(vram.budget / 8),
		None => most_bytes,
	}
}

/// Whether the GPU is past [`PRESSED_PERCENT`] of its budget.
fn gpu_pressed(vram: Option<&super::gpu::Vram>) -> bool {
	vram.is_some_and(|vram| ahead_by_vram() && vram.budget > 0 && vram.usage > vram.budget / 100 * PRESSED_PERCENT)
}

/// Whether a read-ahead that began `began` ago still holds what no draw has asked for: until [`HOLD_FOR`], and not on a
/// GPU past [`PRESSED_PERCENT`] of its budget (the cache drops then what no draw holds).
fn holds(began: Duration, vram: Option<&super::gpu::Vram>) -> bool {
	began < HOLD_FOR && !gpu_pressed(vram)
}

#[derive(Default)]
struct Held {
	textures: Vec<Arc<GpuTexture>>,
	meshes: Vec<Arc<super::GpuMesh>>,
	bytes: u64,
}

impl Drop for ReadAhead {
	fn drop(&mut self) {
		self.stop.store(true, Ordering::Release);
	}
}

impl Renderer {
	/// Loads the images and meshes `lines` name ([`Renderer::window_loads`] of an earlier window) from disk into
	/// this renderer's caches on `threads` threads of their own, the first first, so that a window's draw finds them
	/// ready: a file on disk drawn in the frame that asks for it. Reads nothing from the network (a file not on disk
	/// is the window's to download), holds what it loaded while it lives, and stops once what it holds weighs
	/// `most_bytes` or an eighth of the GPU's budget ([`read_ahead_cap`]).
	pub fn read_ahead(&self, lines: Vec<String>, threads: usize, most_bytes: u64) -> ReadAhead {
		self.read_ahead_while(lines, threads, most_bytes, holds)
	}

	/// [`Self::read_ahead`], holding what no draw has asked for while `holds` says so of the time since it began and of
	/// the GPU's memory.
	fn read_ahead_while(
		&self,
		lines: Vec<String>,
		threads: usize,
		most_bytes: u64,
		holds: impl Fn(Duration, Option<&super::gpu::Vram>) -> bool + Send + 'static,
	) -> ReadAhead {
		let keys: Arc<Vec<Key>> = Arc::new(lines.iter().filter_map(|line| parse_load_line(line)).collect());
		let ahead = ReadAhead { stop: Arc::default(), loaded: Arc::default(), absent: Arc::default(), capped: Arc::default(), _held: Arc::default(), asked: Arc::default(), never_asked: Arc::default() };
		{
			// (a draw that has asked holds its own: more than the cache's and this one's)
			let (held, stop, asked, never) = (ahead._held.clone(), ahead.stop.clone(), ahead.asked.clone(), ahead.never_asked.clone());
			let gpu = self.gpu.clone();
			let _ = std::thread::Builder::new().name("r-object-ahead-hold".into()).spawn(move || {
				let began = Instant::now();
				while !stop.load(Ordering::Acquire) && holds(began.elapsed(), gpu.vram().as_ref()) {
					std::thread::sleep(HOLD_LOOK);
					let mut held = held.lock();
					let before = held.textures.len() + held.meshes.len();
					held.textures.retain(|texture| Arc::strong_count(texture) <= 2);
					held.meshes.retain(|mesh| Arc::strong_count(mesh) <= 2);
					asked.fetch_add((before - held.textures.len() - held.meshes.len()) as u64, Ordering::Relaxed);
				}
				let mut held = held.lock();
				never.fetch_add((held.textures.len() + held.meshes.len()) as u64, Ordering::Relaxed);
				let (left, asked) = (held.textures.len() + held.meshes.len(), asked.load(Ordering::Relaxed));
				*held = Held::default();
				if asked + left as u64 > 0 {
					eprintln!("r-object: read ahead {asked} images and meshes a draw asked for; {left} not asked for in {} s, let go", began.elapsed().as_secs());
				}
			});
		}
		let next = Arc::new(std::sync::atomic::AtomicUsize::new(0));
		let most_bytes = read_ahead_cap(most_bytes, self.gpu.vram().as_ref());
		for index in 0..threads.max(1) {
			let (keys, next, renderer) = (keys.clone(), next.clone(), self.with_assets(self.assets.clone()));
			let (stop, loaded, absent, capped, held) = (ahead.stop.clone(), ahead.loaded.clone(), ahead.absent.clone(), ahead.capped.clone(), ahead._held.clone());
			let _ = std::thread::Builder::new().name(format!("r-object-ahead-{index}")).spawn(move || {
				while !stop.load(Ordering::Acquire) {
					let Some(key) = keys.get(next.fetch_add(1, Ordering::AcqRel)) else { break };
					if held.lock().bytes > most_bytes {
						capped.store(true, Ordering::Release);
						break;
					}
					// (a fresh local view a file: its miss is the file's)
					let local = renderer.with_assets(renderer.assets.local_only());
					let ok = match key {
						Key::Image(uri, usage) => local.load_whole(uri, *usage).map(|texture| {
							let mut held = held.lock();
							held.bytes += texture.bytes();
							held.textures.push(texture);
						}),
						Key::Mesh(uri) => local.load_mesh(uri).map(|mesh| {
							let mut held = held.lock();
							if ahead_by_vram() {
								held.bytes += super::resources::Weighed::bytes(&*mesh);
							}
							held.meshes.push(mesh);
						}),
						// (not held: a place's skin sources fit well inside their cache's 512 MiB)
						Key::Skin(uri) => local.load_skin_source(uri).map(drop),
						_ => continue,
					}
					.is_ok();
					let counter = if ok && local.assets.local_miss().is_none() { &loaded } else { &absent };
					counter.fetch_add(1, Ordering::Relaxed);
				}
			});
		}
		ahead
	}
}

#[cfg(test)]
mod tests {
	use crate::render::fixture_state::{FixtureState, file_uri};
	/// What no draw has asked for is held for the first minutes and not a moment longer.
	#[test]
	fn a_read_ahead_holds_for_the_first_minutes_of_a_visit() {
		assert!(holds(Duration::ZERO, None));
		assert!(holds(HOLD_FOR - Duration::from_nanos(1), None));
		assert!(!holds(HOLD_FOR, None));
	}

	/// What was read ahead is held until a draw asks for it (the draw holds it then), and what no draw asked for is let go
	/// once the hold ends: the cache does not drop the one, and nothing stays pinned past the first minutes. The test ends
	/// the hold: at a time of its own, a busy machine or a GPU other programs had filled ended it before the draw asked.
	#[test]
	fn read_ahead_holds_what_no_draw_has_asked_for_and_lets_go_once_one_has() {
		let state = FixtureState::new("read-ahead-hold");
		let content = state.path().join("content");
		std::fs::create_dir_all(content.join("textures")).unwrap();
		for name in ["asked", "unasked"] {
			std::fs::write(content.join("textures").join(format!("{name}.png")), crate::output::encode_png(4, 4, &[30, 90, 200, 255].repeat(16), true).unwrap()).unwrap();
		}
		let config = r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) };
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		let lines = ["asked", "unasked"].map(|name| format!("image Color rbxasset://textures/{name}.png")).to_vec();
		let over = Arc::new(AtomicBool::new(false));
		let ends = over.clone();
		let ahead = renderer.read_ahead_while(lines, 1, u64::MAX, move |_, _| !ends.load(Ordering::Acquire));
		let until = |done: &dyn Fn() -> bool| {
			let deadline = Instant::now() + Duration::from_secs(10);
			while !done() && Instant::now() < deadline {
				std::thread::sleep(Duration::from_millis(20));
			}
		};
		until(&|| ahead.loaded.load(Ordering::Acquire) == 2);
		// a draw asks for one: it holds it from then on, and the read-ahead lets go of it
		let key = (super::super::content_key("rbxasset://textures/asked.png"), TextureUse::Color);
		let drawn = renderer.textures.ready(&key).expect("read ahead").expect("loaded");
		until(&|| ahead.asked.load(Ordering::Acquire) == 1);
		assert_eq!((ahead.asked.load(Ordering::Acquire), ahead.never_asked.load(Ordering::Acquire)), (1, 0));
		// the other, asked for by none, is let go when the hold ends
		over.store(true, Ordering::Release);
		until(&|| ahead.never_asked.load(Ordering::Acquire) == 1);
		assert_eq!((ahead.asked.load(Ordering::Acquire), ahead.never_asked.load(Ordering::Acquire)), (1, 1));
		drop(drawn);
	}

	/// What an earlier window loaded is read from disk into the caches before a draw asks: the draw finds it ready.
	/// A file not on disk is left to the window, and the byte cap stops it.
	#[test]
	fn read_ahead_loads_what_an_earlier_window_loaded() {
		let state = FixtureState::new("read-ahead");
		let content = state.path().join("content");
		std::fs::create_dir_all(content.join("textures")).unwrap();
		for name in ["first", "second"] {
			std::fs::write(content.join("textures").join(format!("{name}.png")), crate::output::encode_png(4, 4, &[90, 160, 30, 255].repeat(16), true).unwrap()).unwrap();
		}
		let config = r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) };
		let lines = |names: &[&str]| names.iter().map(|name| format!("image Color rbxasset://textures/{name}.png")).collect::<Vec<_>>();
		let wait = |ahead: &ReadAhead, files: u64| {
			let deadline = Instant::now() + Duration::from_secs(20);
			while ahead.loaded.load(Ordering::Acquire) + ahead.absent.load(Ordering::Acquire) < files && !ahead.capped.load(Ordering::Acquire) && Instant::now() < deadline {
				std::thread::sleep(Duration::from_millis(5));
			}
		};
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config.clone())).unwrap();
		let mut listed = lines(&["first", "missing", "second"]);
		// (a skin is read as its source is: one not on disk is left to the window too)
		listed.push("skin rbxasset://missing-skin.mesh".into());
		let ahead = renderer.read_ahead(listed, 2, u64::MAX);
		wait(&ahead, 4);
		assert_eq!((ahead.loaded.load(Ordering::Acquire), ahead.absent.load(Ordering::Acquire)), (2, 2));
		for name in ["first", "second"] {
			let key = (super::super::content_key(&format!("rbxasset://textures/{name}.png")), TextureUse::Color);
			assert!(renderer.textures.ready(&key).is_some_and(|ready| ready.is_ok()), "{name} was not read ahead");
		}
		// a cap of nothing: the first file, then no more
		let capped = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		let ahead = capped.read_ahead(lines(&["first", "second"]), 1, 0);
		wait(&ahead, 2);
		assert_eq!(ahead.loaded.load(Ordering::Acquire), 1);
		assert!(ahead.capped.load(Ordering::Acquire));
	}

	/// A window's list holds what its draws found loaded already (by a warm-up here) beside what it loaded itself, so a
	/// later window reads both ahead; what was loaded and no draw of the window asked for is not on it.
	#[test]
	fn a_window_lists_what_its_draws_found_loaded_already() {
		let state = FixtureState::new("window-loads");
		let content = state.path().join("content");
		std::fs::create_dir_all(content.join("textures")).unwrap();
		for name in ["warm", "unasked", "read"] {
			std::fs::write(content.join("textures").join(format!("{name}.png")), crate::output::encode_png(4, 4, &[60, 120, 240, 255].repeat(16), true).unwrap()).unwrap();
		}
		let uri = |name: &str| format!("rbxasset://textures/{name}.png");
		let config = r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) };
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		// a warm-up loads two before the window opens; its draw asks for one of them and for one on disk only
		for name in ["warm", "unasked"] {
			renderer.load_whole(&uri(name), TextureUse::Color).unwrap();
		}
		let mut kept = ClipKept::new();
		renderer
			.with_window(&mut kept, |window, _| {
				let stream = window.surface_stream().expect("a window streams");
				for name in ["warm", "read"] {
					let deadline = Instant::now() + Duration::from_secs(10);
					while stream.image(window, &uri(name), TextureUse::Color).is_err() && Instant::now() < deadline {
						std::thread::sleep(Duration::from_millis(5));
					}
				}
				Ok(())
			})
			.unwrap();
		let listed = renderer.window_loads(&kept);
		let line = |name: &str| format!("image Color {}", uri(name));
		assert!(listed.contains(&line("warm")) && listed.contains(&line("read")), "{listed:?}");
		assert!(!listed.contains(&line("unasked")), "{listed:?}");
	}

	/// A read-ahead takes at most an eighth of the GPU's budget, and lets go of what no draw asked for past 80 % of it.
	#[test]
	fn a_read_ahead_is_sized_by_the_gpu() {
		use super::super::gpu::Vram;
		const GIB: u64 = 1 << 30;
		// the owner's 16 GB card: the caller's 1 GiB; a 4 GB card's ~3.5 GiB budget: under half a GiB
		assert_eq!(read_ahead_cap(GIB, Some(&Vram { usage: 0, budget: 15 * GIB, ..Default::default() })), GIB);
		assert_eq!(read_ahead_cap(GIB, Some(&Vram { usage: 0, budget: 7 * GIB / 2, ..Default::default() })), 7 * GIB / 16);
		// no budget known (another backend): the caller's cap
		assert_eq!(read_ahead_cap(GIB, None), GIB);
		assert_eq!(read_ahead_cap(GIB, Some(&Vram { usage: 0, budget: 0, ..Default::default() })), GIB);
		assert!(!gpu_pressed(Some(&Vram { usage: 3 * GIB, budget: 4 * GIB, ..Default::default() })));
		assert!(gpu_pressed(Some(&Vram { usage: 33 * GIB / 10, budget: 4 * GIB, ..Default::default() })));
		assert!(!gpu_pressed(None));
	}

	/// The lines a window records are the ones read-ahead takes back.
	#[test]
	fn a_load_line_reads_back_as_its_key() {
		for key in [Key::Image("rbxassetid://7".into(), TextureUse::Normal), Key::Image("rbxasset://a b.png".into(), TextureUse::Scalar), Key::Mesh("rbxassetid://9#lod=1".into()), Key::Skin("rbxassetid://11".into())] {
			assert!(parse_load_line(&load_line(&key).unwrap()) == Some(key.clone()), "a load line did not read back");
		}
		assert!(load_line(&Key::Sky).is_none() && parse_load_line("sky").is_none() && parse_load_line("image Bogus x").is_none());
	}

	thread_local! {
		/// This test thread's draws only ask, as `R_OBJECT_INLINE_LOCAL=0` has them ([`inline_local`]).
		pub(super) static QUEUE_ONLY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
	}

	/// A file on disk is read by the draw that asks for it and drawn by it, nothing queued; with the draws only asking,
	/// it is queued for the next one, as before.
	#[test]
	fn a_draw_reads_a_file_on_disk_itself_and_draws_it() {
		let state = FixtureState::new("inline");
		let content = state.path().join("content");
		std::fs::create_dir_all(content.join("textures")).unwrap();
		std::fs::write(content.join("textures").join("on-disk.png"), crate::output::encode_png(4, 4, &[200, 40, 10, 255].repeat(16), true).unwrap()).unwrap();
		let config = r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) };
		for queue_only in [false, true] {
			QUEUE_ONLY.with(|cell| cell.set(queue_only));
			let mut renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config.clone())).unwrap();
			let loads = Arc::new(Loads::default());
			let (send, receive) = mpsc::sync_channel(4);
			assert!(loads.queue.set(send).is_ok());
			let maps = MapStream { active: AtomicBool::new(true), loads: OnceLock::from(loads.clone()) };
			renderer.stream = Some(loads);
			let held = Mutex::default();
			let pending = maps.pending(&renderer, "rbxasset://textures/on-disk.png", TextureUse::Color, &held);
			let queued = receive.try_iter().count();
			assert_eq!((pending, queued, held.lock().len()), if queue_only { (true, 1, 0) } else { (false, 0, 1) }, "queue only: {queue_only}");
		}
		QUEUE_ONLY.with(|cell| cell.set(false));
	}

	use super::*;
	use crate::render::camera::CameraSpec;
	use crate::render::resources::LoadOutcome;
	use crate::scene::SurfaceAppearance;
	use crate::scene::build::{ModelBuilder, PartSpec};
	use crate::scene::environment::ViewportLighting;
	use glam::Vec3;
	use std::time::Duration;

	#[test]
	fn window_draws_while_a_map_loads_then_matches_a_fresh_capture() {
		if std::env::var("R_OBJECT_STREAM_MAPS").as_deref() == Ok("0") {
			return;
		}
		draw_during_load(ImageKind::Map);
		draw_during_load(ImageKind::Pack);
	}

	#[test]
	fn window_draws_without_a_pending_decal_then_shows_it() {
		if std::env::var("R_OBJECT_STREAM_MAPS").as_deref() != Ok("0") && std::env::var("R_OBJECT_STREAM_DECALS").as_deref() != Ok("0") {
			draw_during_load(ImageKind::Decal);
		}
	}

	#[test]
	fn window_draws_while_a_beam_image_loads() {
		if std::env::var("R_OBJECT_STREAM_MAPS").as_deref() != Ok("0") && std::env::var("R_OBJECT_STREAM_EFFECTS").as_deref() != Ok("0") {
			draw_during_load(ImageKind::Beam);
		}
	}

	enum ImageKind {
		Beam,
		Map,
		Pack,
		Decal,
	}

	fn draw_during_load(kind: ImageKind) {
		let pack = matches!(kind, ImageKind::Pack);
		let state = FixtureState::new("stream");
		let config = r_object_assets::AssetConfig {
			store: None,
			offline: false,
			studio_content: Some(state.path().join("no-install")),
			..r_object_assets::AssetConfig::new(state.path())
		};
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		let mut model = ModelBuilder::new("Streaming");
		model.part(&PartSpec { size: Vec3::splat(4.0), ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		// A ViewportFrame deliberately removes beams before drawing them.
		if !matches!(kind, ImageKind::Beam) {
			scene.in_viewport_frame(ViewportLighting {
				ambient: Vec3::ONE,
				light_color: Vec3::ZERO,
				light_direction: Vec3::NEG_Y,
				sky: None,
			});
		}
		// Window playback extracts an ordinary scene. It reserves live for mutable geometry.
		assert!(!scene.live);
		scene.play = true;
		let uri = "rbxassetid://7070709";
		let pack_uri = "rbxassetid://7070710";
		let part = Arc::make_mut(&mut scene.parts[0]);
		match kind {
			ImageKind::Beam => scene.beams.push(crate::scene::beams::Beam {
				path: "Workspace.Ribbon".into(),
				referent: rbx_dom_weak::types::Ref::none(),
				attachment0: glam::Affine3A::from_translation(Vec3::new(-3.0, 0.0, -3.0)),
				attachment1: glam::Affine3A::from_translation(Vec3::new(3.0, 0.0, -3.0)),
				color: vec![(0.0, Vec3::ONE), (1.0, Vec3::ONE)],
				transparency: vec![(0.0, 0.0, 0.0), (1.0, 0.0, 0.0)],
				brightness: 1.0,
				light_emission: 0.0,
				light_influence: 0.0,
				texture: Some(uri.to_string()),
				texture_length: 1.0,
				texture_mode: 0,
				texture_speed: 0.0,
				texture_offset: 0.0,
				width0: 1.5,
				width1: 1.5,
				curve_size0: 0.0,
				curve_size1: 0.0,
				segments: 4,
				face_camera: true,
				z_offset: 0.0,
			}),
			ImageKind::Decal => part.decals.push(crate::scene::Decal {
				surface: Default::default(),
				face: 5,
				texture: uri.into(),
				color: Vec3::ONE,
				transparency: 0.0,
				z_index: 0,
				tiling: None,
				uv_offset: [0.0; 2],
				uv_scale: [1.0; 2],
			}),
			ImageKind::Map | ImageKind::Pack => {
				part.surface_appearance = Some(SurfaceAppearance {
					pixelated: false,
					color_map: Some(uri.into()),
					normal_map: None,
					metalness_map: None,
					roughness_map: None,
					texture_pack: pack.then(|| pack_uri.into()),
					alpha_mode: 0,
					color: Vec3::ONE,
					emissive_mask: None,
					emissive_strength: 0.0,
					emissive_tint: Vec3::ONE,
				});
			}
		}
		let views = [ViewRequest {
			width: 96,
			height: 96,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -8.0], target: [0.0; 3], fov: 65.0 },
			..Default::default()
		}];
		let mut kept = ClipKept::live();
		assert!(!kept.maps.active() && kept.live_gpu && !renderer.assets.config().offline);
		let mut capture = ClipKept::live();
		// Only the image under test should be in flight.
		let _ = renderer.prepare_environment(&scene);
		let _ = renderer.celestial_bodies(&scene.environment, &mut Vec::new());
		let image = r_object_image::Image::from_rgba8(4, 4, [240, 16, 8, 255].repeat(16));
		let color = GpuTexture::upload(&renderer.gpu, uri, &image, TextureUse::Color).unwrap();
		let key = (uri.to_string(), TextureUse::Color);
		// Release only after the pending draws, even when compiling their pipelines takes longer than ten seconds.
		// On a panic the sender drops, so the loader can finish without a real download.
		let (started, ready) = mpsc::channel();
		let (release, wait) = mpsc::channel();
		let loader = renderer.with_assets(renderer.assets.clone());
		let load = std::thread::spawn(move || {
			let hold = || {
				started.send(()).unwrap();
				let _ = wait.recv();
			};
			if pack {
				// Usage 3 makes the appearance select its own colour map once the XML arrives.
				loader.textures.insert_cached(key, color);
				loader.packs.get_or_load_checked(&pack_uri.to_string(), &loader.assets, || {
					hold();
					let value = crate::render::TexturePack { usage: 3, ..Default::default() };
					Ok(LoadOutcome { value, keep: true })
				}).unwrap();
			} else {
				loader.textures.get_or_load_checked(&key, &loader.assets, || {
					hold();
					Ok(LoadOutcome { value: color, keep: true })
				}).unwrap();
			}
		});
		ready.recv().unwrap();
		// A new scene can arrive between the last window draw and the profiler shot.
		assert!(renderer.try_capture_interactive(&scene, views[0].clone(), &mut capture).unwrap().is_none());
		let cold = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
		let again = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
		assert!(renderer.try_capture_interactive(&scene, views[0].clone(), &mut kept).unwrap().is_none());
		renderer.render_interactive(&scene, &views, &mut capture).unwrap();
		assert!(cold[0].rgba == again[0].rgba);
		let loads = kept.maps.loads.get().unwrap();
		assert_eq!(loads.pending.lock().len(), 1);
		release.send(()).unwrap();
		load.join().unwrap();
		let shot = renderer.render_kept(&scene, &views, &capture).unwrap().0;
		{
			let mut pending = loads.pending.lock();
			loads.done.wait_while_for(&mut pending, |keys| !keys.is_empty(), Duration::from_secs(30));
			assert!(pending.is_empty());
		}
		if !pack {
			assert_eq!(kept.streamed_images(), [uri]);
		}
		let resident = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
		let (read, _) = renderer.try_capture_interactive(&scene, views[0].clone(), &mut kept).unwrap().expect("a resident view can be captured");
		let fresh = renderer.render_kept(&scene, &views, &ClipKept::live()).unwrap().0;
		let captured = std::thread::spawn(read).join().unwrap().unwrap();
		assert!(captured.rgba == fresh[0].rgba, "a later frame changed the queued capture");
		assert!(cold[0].rgba != fresh[0].rgba, "the map should change the picture");
		assert!(shot[0].rgba == fresh[0].rgba, "synchronous capture reused the pending material");
		assert!(resident[0].rgba == fresh[0].rgba, "completed map did not replace the pending material");
	}

	/// The world in a ViewportFrame loads beside the window's frames as the rest of the window does, and
	/// once it is there its preparation is kept.
	#[test]
	fn window_draws_while_a_viewport_frames_world_loads() {
		if ["R_OBJECT_STREAM_MAPS", "R_OBJECT_STREAM_WORLDS"].iter().any(|name| std::env::var(name).as_deref() == Ok("0")) {
			return;
		}
		let state = FixtureState::new("stream-world");
		let config = r_object_assets::AssetConfig { store: None, offline: false, studio_content: Some(state.path().join("no-install")), ..r_object_assets::AssetConfig::new(state.path()) };
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		let uri = "rbxassetid://7070719";
		let mut model = ModelBuilder::new("World");
		model.part(&PartSpec { size: Vec3::splat(4.0), ..Default::default() });
		let mut world = crate::scene::extract::extract(&model.into_document());
		world.in_viewport_frame(ViewportLighting { ambient: Vec3::ONE, light_color: Vec3::ZERO, light_direction: Vec3::NEG_Y, sky: None });
		Arc::make_mut(&mut world.parts[0]).surface_appearance = Some(SurfaceAppearance {
			pixelated: false,
			color_map: Some(uri.into()),
			normal_map: None,
			metalness_map: None,
			roughness_map: None,
			texture_pack: None,
			alpha_mode: 0,
			color: Vec3::ONE,
			emissive_mask: None,
			emissive_strength: 0.0,
			emissive_tint: Vec3::ONE,
		});
		let view = ViewRequest { width: 96, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -8.0], target: [0.0; 3], fov: 65.0 }, ..Default::default() };
		// Only the map under test should be in flight.
		let _ = renderer.prepare_environment(&world);
		let image = r_object_image::Image::from_rgba8(4, 4, [240, 16, 8, 255].repeat(16));
		let color = GpuTexture::upload(&renderer.gpu, uri, &image, TextureUse::Color).unwrap();
		let key = (uri.to_string(), TextureUse::Color);
		let (started, ready) = mpsc::channel();
		let (release, wait) = mpsc::channel();
		let loader = renderer.with_assets(renderer.assets.clone());
		let load = std::thread::spawn(move || {
			loader.textures.get_or_load_checked(&key, &loader.assets, || {
				started.send(()).unwrap();
				let _ = wait.recv();
				Ok(LoadOutcome { value: color, keep: true })
			}).unwrap();
		});
		ready.recv().unwrap();
		let mut kept = ClipKept::live();
		let draw = |kept: &mut ClipKept| {
			renderer.with_window(kept, |window, kept| {
				let clip = window.world_clip(kept, "Board#f0".into());
				let (mut images, stats) = window.render_viewport(&world, &view, Some(&clip))?;
				assert_eq!(window.assets.blocked_fetch(), None, "the world asked for its map in the draw");
				Ok((images.remove(0).rgba, stats.geometry_reused))
			}).unwrap()
		};
		let cold = draw(&mut kept);
		let again = draw(&mut kept);
		assert!(cold.0 == again.0 && !again.1, "an incomplete preparation was kept");
		release.send(()).unwrap();
		load.join().unwrap();
		{
			let loads = kept.maps.loads.get().unwrap();
			let mut pending = loads.pending.lock();
			loads.done.wait_while_for(&mut pending, |keys| !keys.is_empty(), Duration::from_secs(30));
			assert!(pending.is_empty());
		}
		let whole = draw(&mut kept);
		let fresh = renderer.render_viewport(&world, &view, None).unwrap().0.remove(0).rgba;
		assert!(whole.0 == fresh, "the loaded map did not replace the pending one");
		assert!(cold.0 != fresh, "the map should change the picture");
		assert!(draw(&mut kept) == (fresh, true), "a complete world was prepared again");
	}

	#[test]
	fn a_new_draw_lookup_cannot_fetch_or_join_an_in_flight_cache_cell() {
		let state = FixtureState::new("window-guard");
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig::new(state.path()))).unwrap();
		let uri = "rbxasset://missing.mesh";
		let assets = renderer.assets.without_fetches();
		assert!(assets.with_offline(true).fetch(uri).is_err());
		assert_eq!(assets.blocked_fetch(), Some(uri));
		assert!(renderer.assets.blocked_fetch().is_none());

		let window = renderer.assets.without_fetches();
		let (release, wait) = mpsc::channel();
		let (ready, start) = mpsc::channel();
		let loader = renderer.with_assets(renderer.assets.clone());
		let key = uri.to_owned();
		let load = std::thread::spawn(move || {
			loader.packs.get_or_load_checked(&key, &loader.assets, || {
				ready.send(()).unwrap();
				let _ = wait.recv();
				Ok(LoadOutcome { value: super::super::TexturePack::default(), keep: true })
			}).unwrap();
		});
		start.recv().unwrap();
		let lookup = || renderer.packs.get_or_load_checked(&uri.to_owned(), &window, || panic!("window started a blocking load"));
		assert!(lookup().is_err());
		release.send(()).unwrap();
		load.join().unwrap();
		assert!(window.blocked_fetch().is_some());
		assert!(lookup().is_ok());
	}

	#[test]
	fn a_file_on_disk_never_waits_behind_downloads() {
		if !local_lane() {
			return;
		}
		let state = FixtureState::new("window-local");
		let file = state.path().join("map.png");
		crate::output::write_png(&file, 4, 4, &[240, 16, 8, 255].repeat(16), true).unwrap();
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig::new(state.path()))).unwrap();
		// More downloads than there are threads for them, all stuck.
		let stuck: Vec<String> = (0..WORKERS + LOCAL_WORKERS + 1).map(|i| format!("rbxassetid://70080{i}")).collect();
		let (ready, start) = mpsc::channel();
		let gate = Arc::new(parking_lot::RwLock::new(()));
		let closed = gate.write();
		let holders: Vec<_> = stuck.iter().cloned().map(|uri| {
			let (loader, ready, gate) = (renderer.with_assets(renderer.assets.clone()), ready.clone(), gate.clone());
			std::thread::spawn(move || {
				loader.packs.get_or_load_checked(&uri, &loader.assets, || {
					ready.send(()).unwrap();
					drop(gate.try_read_for(Duration::from_secs(30)));
					Ok(LoadOutcome { value: super::super::TexturePack::default(), keep: true })
				}).unwrap();
			})
		}).collect();
		for _ in &stuck {
			start.recv().unwrap();
		}
		let loads = Arc::new(Loads::default());
		for uri in &stuck {
			loads.schedule(&renderer, Key::Pack(uri.clone()));
		}
		let uri = file_uri(&file);
		let image = Key::Image(uri, TextureUse::Color);
		loads.schedule(&renderer, image.clone());
		{
			let mut pending = loads.pending.lock();
			loads.done.wait_while_for(&mut pending, |keys| keys.contains_key(&image), Duration::from_secs(20));
			assert!(!pending.contains_key(&image), "a local file waited behind a download");
			assert_eq!(pending.len(), stuck.len());
		}
		drop(closed);
		for holder in holders {
			holder.join().unwrap();
		}
		let mut pending = loads.pending.lock();
		loads.done.wait_while_for(&mut pending, |keys| !keys.is_empty(), Duration::from_secs(20));
		assert!(pending.is_empty(), "the downloads' threads never took the rest");
	}

	#[test]
	fn window_queues_local_material_files_and_shared_atlases() {
		// (as R_OBJECT_INLINE_LOCAL=0: a draw only asks)
		QUEUE_ONLY.with(|queue_only| queue_only.set(true));
		if std::env::var("R_OBJECT_STREAM_SURFACES").as_deref() == Ok("0") {
			return;
		}
		let state = FixtureState::new("window-surfaces");
		let mut renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig::new(state.path()))).unwrap();
		let loads = Arc::new(Loads::default());
		let (send, receive) = mpsc::sync_channel(3);
		assert!(loads.queue.set(send).is_ok());
		let maps = MapStream { active: AtomicBool::new(true), loads: OnceLock::from(loads.clone()) };
		renderer.stream = Some(loads);
		let held = Mutex::default();
		for _ in 0..2 {
			assert!(maps.pending(&renderer, "rbxasset://missing.png", TextureUse::Color, &held));
			assert!(maps.pack_pending(&renderer, "rbxasset://missing.xml"));
			assert!(renderer.surface_image(super::super::SURFACE_ALBEDO).err().unwrap().is::<Pending>());
		}
		assert_eq!(receive.try_iter().count(), 3);
		assert_eq!(renderer.textures.misses.load(Ordering::Relaxed), 0);
		assert_eq!(renderer.packs.misses.load(Ordering::Relaxed), 0);
		assert!(maps.retry_geometry());
	}

	#[test]
	fn a_window_does_not_lock_the_detail_array_while_it_loads() {
		if std::env::var("R_OBJECT_STREAM_SURFACES").as_deref() == Ok("0") {
			return;
		}
		let state = FixtureState::new("window-detail");
		let mut renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig::new(state.path()))).unwrap();
		let loads = Arc::new(Loads::default());
		let (send, receive) = mpsc::sync_channel(1);
		assert!(loads.queue.set(send).is_ok());
		renderer.stream = Some(loads.clone());
		let (release, wait) = mpsc::channel();
		let (ready, start) = mpsc::channel();
		let loader = renderer.with_assets(renderer.assets.clone());
		let load = std::thread::spawn(move || {
			let _held = loader.detail_maps.lock();
			ready.send(()).unwrap();
			let _ = wait.recv();
		});
		start.recv().unwrap();
		for _ in 0..2 {
			assert!(renderer.draw_detail_maps(&mut Vec::new()).is_none());
		}
		release.send(()).unwrap();
		load.join().unwrap();
		assert!(matches!(receive.try_recv(), Ok(Key::Detail)));
		assert!(loads.geometry_pending.load(Ordering::Acquire));
	}

	#[test]
	fn a_window_queues_the_sky_and_sun_without_reading_their_sources() {
		// (as R_OBJECT_INLINE_LOCAL=0: a draw only asks)
		QUEUE_ONLY.with(|queue_only| queue_only.set(true));
		if std::env::var("R_OBJECT_STREAM_SKY").as_deref() == Ok("0") {
			return;
		}
		let state = FixtureState::new("window-sky");
		let mut renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig::new(state.path()))).unwrap();
		let mut scene = Scene::default();
		scene.environment.clock_time = 12.0;
		scene.environment.sky = Some(crate::scene::environment::Sky {
			skybox: std::array::from_fn(|i| format!("rbxasset://missing-{i}.png")),
			sun_texture: "rbxasset://missing-sun.png".into(),
			moon_angular_size: 0.0,
			..Default::default()
		});
		let loads = Arc::new(Loads::default());
		let (send, receive) = mpsc::sync_channel(2);
		assert!(loads.queue.set(send).is_ok());
		renderer.stream = Some(loads);
		for _ in 0..2 {
			let maps = renderer.environment(&scene, &mut Vec::new(), &mut 0);
			assert!(Arc::ptr_eq(&maps, &renderer.gradient_environment()));
			let bodies = renderer.celestial_bodies(&scene.environment, &mut Vec::new());
			assert!(bodies.sun_texture.is_none());
		}
		assert!(matches!(receive.try_recv(), Ok(Key::Sky)));
		assert!(matches!(receive.try_recv(), Ok(Key::Image(uri, TextureUse::Color)) if uri.ends_with("missing-sun.png")));
		assert_eq!(renderer.skies.misses.load(Ordering::Relaxed), 0);
		assert_eq!(renderer.textures.misses.load(Ordering::Relaxed), 0);
	}

	#[test]
	fn a_cold_mesh_only_queues_work_even_without_a_worker() {
		// (as R_OBJECT_INLINE_LOCAL=0: a draw only asks)
		QUEUE_ONLY.with(|queue_only| queue_only.set(true));
		let state = FixtureState::new("queue");
		let config = r_object_assets::AssetConfig::new(state.path());
		let mut renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		let loads = Arc::new(Loads::default());
		let (send, receive) = mpsc::sync_channel(3);
		assert!(loads.queue.set(send).is_ok());
		renderer.stream = Some(loads.clone());
		// No disk, network or worker is needed. A fourth, distinct key finds the queue full.
		for _ in 0..2 {
			assert!(renderer.load_mesh("rbxasset://missing.mesh").err().unwrap().is::<Pending>());
			assert!(renderer.load_skin_source("rbxasset://missing.mesh").err().unwrap().is::<Pending>());
			assert!(renderer.cost_mesh("rbxasset://missing.mesh", "missing").err().unwrap().is::<Pending>());
			assert!(renderer.load_mesh("rbxasset://full.mesh").err().unwrap().is::<Pending>());
		}
		assert_eq!(renderer.meshes.misses.load(Ordering::Relaxed), 0);
		assert_eq!(renderer.skins.sources.misses.load(Ordering::Relaxed), 0);
		assert_eq!(renderer.cost_meshes.misses.load(Ordering::Relaxed), 0);
		assert_eq!(loads.pending.lock().len(), 3);
		assert_eq!(receive.try_iter().count(), 3);
	}

	#[test]
	fn window_switches_meshes_while_requests_are_in_flight() {
		check_meshes(0..3);
	}

	#[test]
	fn window_loads_a_union_while_its_mesh_is_in_flight() {
		check_meshes(3..4);
	}

	fn check_meshes(indices: std::ops::Range<u32>) {
		if std::env::var("R_OBJECT_STREAM_MESHES").as_deref() == Ok("0") || std::env::var("R_OBJECT_STREAM_MAPS").as_deref() == Ok("0") {
			return;
		}
		use crate::render::resources::LoadError;
		use crate::scene::Geometry;

		let state = FixtureState::new("stream-mesh");
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig {
			store: None,
			offline: false,
			studio_content: Some(state.path().join("no-install")),
			..r_object_assets::AssetConfig::new(state.path())
		})).unwrap();
		let mut model = ModelBuilder::new("Preview");
		model.part(&PartSpec { size: Vec3::splat(4.0), ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.in_viewport_frame(ViewportLighting { ambient: Vec3::ONE, light_color: Vec3::ZERO, light_direction: Vec3::NEG_Y, sky: None });
		// Window playback extracts an ordinary scene. It reserves live for mutable geometry.
		assert!(!scene.live);
		scene.play = true;
		let views = [ViewRequest {
			width: 96,
			height: 96,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -8.0], target: [0.0; 3], fov: 65.0 },
			..Default::default()
		}];
		let mut kept = ClipKept::live();
		assert!(!kept.maps.active() && kept.live_gpu && !renderer.assets.config().offline);
		renderer.render_kept(&scene, &views, &kept).unwrap();
		for idx in indices {
			let union = idx == 3;
			if union && std::env::var("R_OBJECT_STREAM_UNIONS").as_deref() == Ok("0") {
				continue;
			}
			let uri = format!("rbxassetid://{}", 7033001 + idx);
			let part = Arc::make_mut(&mut scene.parts[0]);
			part.class = "MeshPart".into();
			part.geometry = match idx {
				1 => Geometry::Special { mesh_type: crate::scene::extract::mesh_type::FILE_MESH, mesh: Some(uri.clone()), scale: Vec3::splat(4.0), offset: Vec3::ZERO },
				3 => Geometry::Union { asset: Some(uri.clone()), mesh_data: None, initial_size: Vec3::ONE, use_part_color: true, fidelity: 0, smoothing: 0.0 },
				_ => Geometry::MeshPart { mesh: uri.clone(), initial_size: Vec3::ONE, fidelity: 0 },
			};
			let key = if union { format!("union:{uri}") } else { format!("mesh:{uri}") };
			let loader = renderer.with_assets(renderer.assets.clone());
			let (ready, start) = mpsc::channel();
			let (release, wait) = mpsc::channel();
			let worker = std::thread::spawn(move || {
				let value = crate::render::GpuMesh::upload(&loader.gpu, "preview", &crate::render::geometry::block());
				let loaded = loader.meshes.get_or_load_checked(&key, &loader.assets, || {
					ready.send(()).unwrap();
					let _ = wait.recv();
					if idx == 2 {
						return Err(LoadError::Cached(anyhow::anyhow!("refused")));
					}
					Ok(LoadOutcome { value, keep: true })
				});
				assert_eq!(loaded.is_err(), idx == 2);
			});
			start.recv().unwrap();
			let first = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
			let again = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
			assert!(first[0].rgba == again[0].rgba);
			release.send(()).unwrap();
			worker.join().unwrap();
			let loads = kept.maps.loads.get().unwrap();
			let mut pending = loads.pending.lock();
			loads.done.wait_while_for(&mut pending, |keys| !keys.is_empty(), Duration::from_secs(30));
			assert!(pending.is_empty());
			drop(pending);
			let misses = renderer.meshes.misses.load(Ordering::Relaxed);
			let complete = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
			let reference = renderer.render_kept(&scene, &views, &ClipKept::live()).unwrap().0;
			assert_eq!(renderer.meshes.misses.load(Ordering::Relaxed), misses);
			assert_eq!(first[0].rgba == reference[0].rgba, idx == 2);
			assert!(complete[0].rgba == reference[0].rgba, "preview {idx} never settled");
		}
	}
}
