//! A renderer fixture owns its state from creation, even if setting up the renderer fails.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Absolute measurements that depend on a built-in file only apply with that file installed.
/// The fixture still draws and checks the rules shared with the stand-in.
#[doc(hidden)]
pub fn compare_installed(assets: &r_object_assets::Assets, path: &str, what: &str) -> bool {
	if assets.studio_file(path).is_some() {
		return true;
	}
	assert!(std::env::var_os("R_OBJECT_REQUIRE_INSTALL").is_none_or(|value| value != "1"), "{what} needs an install with {path}");
	eprintln!("not compared: {what} needs an install with {path}");
	false
}

/// Escape a literal percent before adding escapes. A raw '#' starts a renderer key suffix.
#[doc(hidden)]
pub fn file_uri(path: &Path) -> String {
	let path = path.to_str().expect("a UTF-8 fixture path");
	#[cfg(windows)]
	let path = path.replace('\\', "/");
	let encoded = path.replace('%', "%25").replace(' ', "%20").replace('#', "%23").replace('?', "%3F");
	if encoded.starts_with('/') {
		format!("file://{encoded}")
	} else {
		format!("file:///{encoded}")
	}
}

/// Where the asset cache under `state` keeps a URI's `extension` file (`assets/<2 hex>/<FNV-1a 128 hex>`), its folder made. The hash is
/// written out here so that a change of the layout people's caches are stored in fails a test.
#[doc(hidden)]
pub fn cached_file(state: &Path, uri: &str, extension: &str) -> PathBuf {
	let hash = uri.bytes().fold(0x6c62272e07bb014262b821756295c58du128, |hash, byte| (hash ^ byte as u128).wrapping_mul(0x0000000001000000000000000000013b));
	let hex = format!("{hash:032x}");
	let folder = state.join("assets").join(&hex[..2]);
	fs::create_dir_all(&folder).unwrap();
	folder.join(format!("{hex}.{extension}"))
}

/// A new state and its offline renderer. Bind them in this order: the renderer then goes before its folder does.
#[doc(hidden)]
pub fn offline_renderer(name: &str) -> (FixtureState, super::Renderer) {
	let state = FixtureState::new(name);
	let renderer = state.renderer();
	(state, renderer)
}

/// An image's mean level over its red, green and blue.
#[doc(hidden)]
pub fn mean_level(image: &super::ViewImage) -> f32 {
	image.rgba.chunks(4).map(|pixel| pixel[..3].iter().map(|&channel| channel as f32).sum::<f32>() / 3.0).sum::<f32>() / (image.rgba.len() / 4) as f32
}

#[doc(hidden)]
pub struct FixtureState(#[doc(hidden)] pub PathBuf);

impl FixtureState {
	#[doc(hidden)]
	pub fn new(name: &str) -> Self {
		static NEXT: AtomicUsize = AtomicUsize::new(0);
		Self::create_in(&std::env::temp_dir(), &NEXT).unwrap_or_else(|error| panic!("creating renderer state for {name}: {error}"))
	}

	fn create_in(parent: &Path, next: &AtomicUsize) -> io::Result<Self> {
		let mut builder = fs::DirBuilder::new();
		builder.recursive(false);
		#[cfg(unix)]
		{
			use std::os::unix::fs::DirBuilderExt;
			builder.mode(0o700);
		}
		for _ in 0..128 {
			let id = next.fetch_add(1, Ordering::Relaxed);
			let path = parent.join(format!("r-object-render-{}-{id}", std::process::id()));
			match builder.create(&path) {
				Ok(()) => return Ok(Self(path)),
				Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
				Err(error) => return Err(error),
			}
		}
		Err(io::Error::new(io::ErrorKind::AlreadyExists, "no free renderer state directory"))
	}

	#[doc(hidden)]
	pub fn path(&self) -> &Path {
		&self.0
	}

	/// An offline renderer that keeps its files here.
	#[doc(hidden)]
	pub fn renderer(&self) -> super::Renderer {
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(self.path()) });
		super::Renderer::new(super::test_gpu(), assets).expect("a renderer")
	}
}

/// A texture's texels, rows unpadded (COPY_SRC).
#[doc(hidden)]
pub fn read_rgba(gpu: &super::gpu::Gpu, texture: &wgpu::Texture) -> Vec<u8> {
	let (width, height) = (texture.width(), texture.height());
	let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
	let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("test read"), size: u64::from(row * height), usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
	let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("test read") });
	encoder.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) } }, wgpu::Extent3d { width, height, depth_or_array_layers: 1 });
	let submitted = gpu.submit([encoder.finish()]);
	let (sender, mapped) = std::sync::mpsc::channel();
	buffer.slice(..).map_async(wgpu::MapMode::Read, move |result| {
		let _ = sender.send(result);
	});
	gpu.wait_mapped(submitted, &mapped).unwrap().unwrap();
	let data = buffer.slice(..).get_mapped_range();
	data.chunks(row as usize).flat_map(|line| line[..width as usize * 4].to_vec()).collect()
}

impl Drop for FixtureState {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.0);
	}
}

#[test]
fn a_collision_leaves_the_first_fixture_alone() {
	let parent = FixtureState::new("collision");
	let first = FixtureState::create_in(parent.path(), &AtomicUsize::new(0)).unwrap();
	let marker = first.path().join("marker");
	fs::write(&marker, b"first").unwrap();

	let second = FixtureState::create_in(parent.path(), &AtomicUsize::new(0)).unwrap();
	assert_ne!(first.path(), second.path());
	let path = second.path().to_owned();
	fs::write(path.join("marker"), b"second").unwrap();
	drop(second);
	assert!(!path.try_exists().unwrap());
	assert_eq!(fs::read(marker).unwrap(), b"first");
}

#[test]
fn file_uri_round_trips_literal_escapes_and_fragments() {
	let state = FixtureState::new("local file");
	let path = state.path().join("image %20#1.png");
	fs::write(&path, b"fixture").unwrap();
	let uri = file_uri(&path);
	assert!(uri.ends_with("/image%20%2520%231.png"));
	let r_object_assets::ContentId::File(decoded) = r_object_assets::ContentId::parse(&uri).unwrap() else {
		panic!("expected a local file");
	};
	assert_eq!(decoded, path);
	assert_eq!(fs::read(decoded).unwrap(), b"fixture");
}
