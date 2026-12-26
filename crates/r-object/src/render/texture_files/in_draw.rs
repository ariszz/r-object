//! What the crate `draw` has of `render::texture_files`, which itself is in `effects`

use super::*;
use anyhow::Result;
use parking_lot::Mutex;
use std::io::Read;

/// A kept texture's open `.tex` file and its header.
#[doc(hidden)]
pub struct Source {
	#[doc(hidden)]
	pub file: Mutex<std::fs::File>,
	#[doc(hidden)]
	pub format: r_object_image::PixelFormat,
	#[doc(hidden)]
	pub width: u32,
	#[doc(hidden)]
	pub height: u32,
	#[doc(hidden)]
	pub levels: u32,
	#[doc(hidden)]
	pub max_base: u32,
	#[doc(hidden)]
	pub label: String,
}

impl Source {
	/// Reallocates heap strings on the calling thread so parallel prewarm worker pages are not pinned.
	pub(crate) fn repack_strings(&mut self) {
		self.label = self.label.as_str().to_owned();
	}

	#[doc(hidden)]
	pub fn lock(&self) -> parking_lot::MutexGuard<'_, std::fs::File> {
		self.file.lock()
	}

	/// Its levels from `base` on: their bytes in the file as copied (rows padded) and as held (the
	/// GPU's).
	#[doc(hidden)]
	pub fn span(&self, base: u32) -> (u64, u64) {
		let (levels, size) = layout(self.format, self.width, self.height, self.levels);
		let levels = &levels[base as usize..];
		(size - levels[0].offset, levels.iter().map(|level| level.row * level.rows).sum())
	}

	/// Reads its levels from `base` on into `staging` (as long as their span).
	#[doc(hidden)]
	pub fn read_into(&self, file: &mut std::fs::File, base: u32, staging: &mut [u8]) -> Result<()> {
		use std::io::Seek;
		let (levels, _) = layout(self.format, self.width, self.height, self.levels);
		file.seek(std::io::SeekFrom::Start(HEADER as u64 + levels[base as usize].offset))
			.and_then(|_| file.read_exact(staging))
			.map_err(|error| anyhow::anyhow!("{}: reading its kept levels: {error}", self.label))
	}

	/// A texture of its levels from `base` on, copied by `encoder` from `staging` at `offset` (where
	/// [`Source::read_into`] put them).
	#[doc(hidden)]
	pub fn make(&self, gpu: &Gpu, encoder: &mut wgpu::CommandEncoder, staging: &wgpu::Buffer, offset: u64, base: u32) -> super::super::resources::Held {
		let (levels, _) = layout(self.format, self.width, self.height, self.levels);
		let levels = &levels[base as usize..];
		let start = levels[0].offset;
		let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
			label: Some(&self.label),
			size: wgpu::Extent3d { width: (self.width >> base).max(1), height: (self.height >> base).max(1), depth_or_array_layers: 1 },
			mip_level_count: self.levels - base,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: super::super::resources::texture_format(self.format),
			usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
			view_formats: &[],
		});
		for (index, level) in levels.iter().enumerate() {
			encoder.copy_buffer_to_texture(
				wgpu::TexelCopyBufferInfo { buffer: staging, layout: wgpu::TexelCopyBufferLayout { offset: offset + level.offset - start, bytes_per_row: Some(level.padded as u32), rows_per_image: Some(level.rows as u32) } },
				wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: index as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
				level.extent,
			);
		}
		let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
		super::super::resources::Held { texture, view, base, bytes: self.span(base).1 }
	}

	/// Its levels from `base` on, read straight into a staging buffer of their own and copied level
	/// by level into a texture of their own.
	pub(crate) fn read(&self, gpu: &Gpu, file: &mut std::fs::File, base: u32, room: &dyn Fn(u64) -> Result<()>) -> Result<super::super::resources::Held> {
		let (span, bytes) = self.span(base);
		room(bytes)?;
		let staging = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("texture staging"), size: span.max(4), usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: true });
		let read = self.read_into(file, base, &mut staging.slice(..span.max(4)).get_mapped_range_mut()[..span as usize]);
		staging.unmap();
		read?;
		let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("texture upload") });
		let held = self.make(gpu, &mut encoder, &staging, 0, base);
		gpu.submit([encoder.finish()]);
		Ok(held)
	}
}
