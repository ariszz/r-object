//! The pre-2022 materials' detail normal maps ([`materials::DETAIL_MAPS`]) as one array texture, a layer each, that
//! mesh.wgsl reads over a part's own relief (notes/materials.md "Detail normal maps").
//!
//! Every layer is 512 x 512 RGBA8 with the normal's x in red and y in green. Plastic's file keeps its own levels: their
//! relief holds to level 3 and fades from level 4, which is how the grain leaves with distance. Other maps get
//! averaged and renormalised levels ([`texels::normal_mips`]).

use super::{materials, texels, Renderer};
use anyhow::{Context, Result, anyhow, bail};
use std::sync::Arc;
use std::time::Instant;

#[doc(hidden)]
pub use r_object_draw::render::detail::in_draw;
#[doc(hidden)]
pub use r_object_effects::render::detail::in_effects;
pub(crate) use in_draw::DetailMaps;
pub(crate) use in_effects::DetailCache;
use in_effects::{LEVELS, RETRY, SIDE, flat_levels};

impl Renderer {
	#[doc(hidden)]
	pub fn draw_detail_maps(&self, missing: &mut Vec<String>) -> Option<Arc<DetailMaps>> {
		let Some(stream) = self.surface_stream() else { return Some(self.detail_maps(missing)) };
		// The worker owns this lock through all its downloads and uploads.
		if let Some(held) = self.detail_maps.try_lock()
			&& let Some(cache) = held.as_ref()
			&& (cache.missing.is_empty() || cache.made.elapsed() < RETRY)
		{
			missing.extend(cache.missing.iter().cloned());
			return Some(cache.maps.clone());
		}
		stream.detail(self);
		None
	}

	/// The detail maps, made the first time a scene draws a material that has one (and missing layers
	/// retried past [`RETRY`] in place without recreating or re-uploading already-loaded layers). Each
	/// missing layer adds why to `missing`.
	#[doc(hidden)]
	pub fn detail_maps(&self, missing: &mut Vec<String>) -> Arc<DetailMaps> {
		let mut held = self.detail_maps.lock();
		let cache = match held.as_mut() {
			Some(cache) if cache.missing.is_empty() || cache.made.elapsed() < RETRY => cache,
			Some(cache) => {
				self.retry_detail_maps(cache);
				cache
			}
			None => held.insert(self.make_detail_maps()),
		};
		missing.extend(cache.missing.iter().cloned());
		cache.maps.clone()
	}

	fn upload_detail_layer(&self, texture: &wgpu::Texture, layer: usize, levels: &[Vec<u8>]) -> u64 {
		let mut bytes = 0u64;
		for (level, data) in levels.iter().enumerate() {
			let side = SIDE >> level;
			self.gpu.write_texture(
				wgpu::TexelCopyTextureInfo { texture, mip_level: level as u32, origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 }, aspect: wgpu::TextureAspect::All },
				data,
				wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
				wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
			);
			bytes += data.len() as u64;
		}
		bytes
	}

	fn make_detail_maps(&self) -> DetailCache {
		let device = &self.gpu.device;
		let texture = device.create_texture(&wgpu::TextureDescriptor {
			label: Some("detail normal maps"),
			size: wgpu::Extent3d { width: SIDE, height: SIDE, depth_or_array_layers: materials::DETAIL_MAPS.len() as u32 },
			mip_level_count: LEVELS,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: wgpu::TextureFormat::Rgba8Unorm,
			usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
			view_formats: &[],
		});
		let mut bytes = 0u64;
		let mut flat: Option<Vec<Vec<u8>>> = None;
		let mut errors: [Option<String>; materials::DETAIL_MAPS.len()] = std::array::from_fn(|_| None);
		for (layer, uri) in materials::DETAIL_MAPS.iter().enumerate() {
			match self.detail_levels(uri) {
				Ok(levels) => {
					bytes += self.upload_detail_layer(&texture, layer, &levels);
				}
				Err(error) => {
					errors[layer] = Some(format!("detail normal map {uri}: {error:#}"));
					let levels = flat.get_or_insert_with(flat_levels);
					bytes += self.upload_detail_layer(&texture, layer, levels);
				}
			}
		}
		self.gpu.uploaded(bytes);
		let view = texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
		let missing = errors.iter().flatten().cloned().collect();
		DetailCache { maps: Arc::new(DetailMaps { texture, view }), errors, missing, made: Instant::now(), uploads: bytes }
	}

	/// Retries only layers that have not loaded yet, uploading into the existing array texture so loaded
	/// layers are never re-decoded or re-uploaded and still-missing layers keep their flat texels.
	fn retry_detail_maps(&self, cache: &mut DetailCache) {
		let mut bytes = 0u64;
		for (layer, uri) in materials::DETAIL_MAPS.iter().enumerate() {
			if cache.errors[layer].is_none() {
				continue;
			}
			match self.detail_levels(uri) {
				Ok(levels) => {
					bytes += self.upload_detail_layer(&cache.maps.texture, layer, &levels);
					cache.errors[layer] = None;
				}
				Err(error) => {
					cache.errors[layer] = Some(format!("detail normal map {uri}: {error:#}"));
				}
			}
		}
		if bytes > 0 {
			self.gpu.uploaded(bytes);
			cache.uploads += bytes;
		}
		cache.missing = cache.errors.iter().flatten().cloned().collect();
		cache.made = Instant::now();
	}

	/// One layer's levels, RGBA8 with x in red and y in green: an image file as it is (its own levels), a pack's normal
	/// map with renormalised levels.
	fn detail_levels(&self, uri: &str) -> Result<Vec<Vec<u8>>> {
		let map = if uri.starts_with("rbxassetid://") { self.texture_pack(uri)?.normal.clone().with_context(|| format!("{uri}: the pack has no normal map"))? } else { uri.to_string() };
		let fetched = self.assets.fetch(&map).map_err(|error| anyhow!("{error}"))?;
		let mut image = r_object_image::to_rgba8(&r_object_image::decode(&fetched.bytes).map_err(|error| anyhow!("{map}: {error}"))?);
		if image.width != SIDE || image.height != SIDE {
			bail!("{map}: {} x {}, not {SIDE} x {SIDE}", image.width, image.height);
		}
		if image.dxt5nm {
			// x from the alpha channel
			for level in &mut image.levels {
				for texel in level.chunks_exact_mut(4) {
					texel[0] = texel[3];
				}
			}
		}
		if image.levels.len() == 1 {
			texels::normal_mips(&mut image);
		}
		if image.levels.len() < LEVELS as usize {
			bail!("{map}: {} levels", image.levels.len());
		}
		image.levels.truncate(LEVELS as usize);
		Ok(image.levels)
	}
}

