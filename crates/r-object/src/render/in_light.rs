//! What the crate `light` has of `render`, which itself is in `render`

use super::*;
use anyhow::Context;
use anyhow::Result;
use anyhow::anyhow;
use bytemuck::Pod;
use bytemuck::Zeroable;
use glam::Vec3;
use rayon::prelude::*;
use std::sync::Arc;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
#[doc(hidden)]
pub struct LightData {
	#[doc(hidden)]
	pub position: [f32; 4],
	#[doc(hidden)]
	pub direction: [f32; 4],
	#[doc(hidden)]
	pub color: [f32; 4],
	#[doc(hidden)]
	pub right: [f32; 4],
	#[doc(hidden)]
	pub up: [f32; 4],
	/// x: the first of its six shadow map layers (-1 without Shadows), y 1 with Shadows, z how far
	/// behind a SurfaceLight's face its shadow is cast from, w its faces' texels a side
	#[doc(hidden)]
	pub shadow: [f32; 4],
	/// What its voxels give particles, beams, trails and far surfaces (common.wgsl `voxel_light`):
	/// rgb 1.98 · Brightness · Color², w how far from the light they reach
	#[doc(hidden)]
	pub voxel_color: [f32; 4],
	/// x: 1 when far surfaces take its voxels, 0 for a light placed with a playback (light-latency);
	/// y: what its shadow's depth goes over: its Range ([`shared_graze_ranges`]), a SurfaceLight's from its shadow's point
	/// behind the face; z: the tangent of half its Angle when its map is one aimed face (0: six faces); w: the first of its
	/// shadow's moment layers in `light_point_moments`
	#[doc(hidden)]
	pub extra: [f32; 4],
	/// rgb: 1 for each channel of its Color a client cannot light with ([`light_void`]), 0 otherwise; w unused
	#[doc(hidden)]
	pub blackout: [f32; 4],
}

/// Where a view's sun shadow maps reach ([`view_sun_cascades`]): its quality's, none under `RObjectNoSunShadowMaps`.
#[doc(hidden)]
pub fn sun_reach(quality: &crate::quality::Quality, environment: &crate::scene::Environment) -> Option<crate::quality::SunReach> {
	quality.sun_shadows.filter(|_| environment.sun_shadow_maps)
}

/// The sun the light grid carries for `views` (lightgrid::grid_sun): only when one of them can see past its sun
/// shadow maps (a level without them, or a camera farther than their reach from a corner of the scene's `bounds`),
/// where it shades the sun, or when the scene has GUIs in the world the sun lights, whose sides turned from it take
/// their back light through it (gui.wgsl `gui_light`). Carrying it doubled the grid's build on 30,000 blocks over
/// 1,536 x 324 x 1,536 studs, for views that never read it.
#[doc(hidden)]
pub fn grid_sun_for(scene: &Scene, views: &[ViewRequest], bounds: Option<(Vec3, Vec3)>) -> Option<Vec3> {
	let sun = lightgrid::grid_sun(scene)?;
	let lit_guis = scene.guis.iter().any(|gui| matches!(gui.kind, crate::scene::guis::GuiKind::Surface(_) | crate::scene::guis::GuiKind::Billboard(_)) && gui.light_influence > 0.0);
	if lit_guis {
		return Some(sun);
	}
	let (min, max) = bounds?;
	let environment = &scene.environment;
	let past = |view: &ViewRequest| match sun_reach(&view_quality(view, environment), environment) {
		None => true,
		Some(reach) => {
			let camera = view.camera.place(bounds, view.width.max(1), view.height.max(1));
			(0..8).any(|corner| {
				let point = Vec3::new(if corner & 1 == 0 { min.x } else { max.x }, if corner & 2 == 0 { min.y } else { max.y }, if corner & 4 == 0 { min.z } else { max.z });
				camera.distance(point) > reach.full
			})
		}
	};
	views.iter().any(past).then_some(sun)
}

/// The graphics quality a view draws at: its `quality` level, level 21 without one, under the scene's Lighting (its
/// LightingStyle and PrioritizeLightingQuality, as a Roblox client at that level draws them).
#[doc(hidden)]
pub fn view_quality(request: &ViewRequest, environment: &crate::scene::Environment) -> crate::quality::Quality {
	crate::quality::Quality::for_environment(request.quality.unwrap_or(crate::quality::TOP), environment)
}

/// The sky light's cube resolution, texels a face side (sky-kernel: a white image over dark ones
/// lights the axis it faces with 0.5438 of a white sky and each neighbour with 0.1140, as 4 x 4
/// texels give, 0.5437 / 0.1141; finer cubes 0.554 / 0.112).
#[doc(hidden)]
pub const SKY_LIGHT_TEXELS: u32 = 4;

/// The sky cube the reflections and the sky's irradiance start from, texels a face side.
#[doc(hidden)]
pub const SKY_CUBE_TEXELS: u32 = 256;

/// The sky pass draws the skybox's images themselves, up to this many texels a side (a place's
/// 1024² skybox drawn from the 256 cube lost its clouds' edges: the lobby-sky experiment's "sky" runs 64-85 % within
/// 2 of 255, 98.8-99.9 % from the images).
#[doc(hidden)]
pub const SKY_IMAGE_TEXELS: u32 = 1024;

/// Lighting derived from a sky, cached per sky.
pub struct EnvironmentMaps {
	#[doc(hidden)]
	pub sky: wgpu::TextureView,
	/// The skybox's own images, drawn in their detail by the sky pass (else it draws `sky`)
	#[doc(hidden)]
	pub images: Option<SkyImages>,
	#[doc(hidden)]
	pub specular: wgpu::TextureView,
	/// The chain distant surfaces fade into through the Atmosphere: `specular` unless SkyboxOrientation
	/// turns the skybox, which the fade does not take, or the time of day dims the sky, which a mirror
	/// shows dimmer than the sky they fade into ([`CubeImage::mirrored`])
	#[doc(hidden)]
	pub faded: wgpu::TextureView,
	#[doc(hidden)]
	pub specular_levels: u32,
	#[doc(hidden)]
	pub cube: [Vec3; 6],
	/// What the haze drawn adds to the reflected one's, per cube face (frame `haze_light`; the
	/// specular chain's alpha holds the haze's share, blurred level by level as the colour)
	#[doc(hidden)]
	pub haze: Option<[Vec3; 6]>,
	#[doc(hidden)]
	pub bytes: u64,
}

/// A skybox image's RGBA8 texels at `width` x `height`: its own when it has that size, else sampled
/// bilinearly on its stored values at the larger grid's texel centres, its edges clamped, as the GPU
/// samples it stretched over its face (the sky pass's images share one size).
#[doc(hidden)]
pub fn stretched_texels(face: &environment::SkyFace, width: u32, height: u32) -> std::borrow::Cow<'_, [u8]> {
	let texels = face.texels().unwrap_or_default();
	if face.width == width && face.height == height {
		return std::borrow::Cow::Borrowed(texels);
	}
	let (from_wide, from_high) = (face.width.max(1), face.height.max(1));
	let mut out = vec![0u8; (width * height * 4) as usize];
	for y in 0..height {
		let v = ((y as f32 + 0.5) / height as f32 * from_high as f32 - 0.5).clamp(0.0, (from_high - 1) as f32);
		let (y0, fy) = (v.floor() as u32, v.fract());
		let y1 = (y0 + 1).min(from_high - 1);
		for x in 0..width {
			let u = ((x as f32 + 0.5) / width as f32 * from_wide as f32 - 0.5).clamp(0.0, (from_wide - 1) as f32);
			let (x0, fx) = (u.floor() as u32, u.fract());
			let x1 = (x0 + 1).min(from_wide - 1);
			for channel in 0..4 {
				let at = |x: u32, y: u32| texels.get(((y * from_wide + x) * 4 + channel) as usize).copied().unwrap_or(0) as f32;
				let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
				let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
				out[((y * width + x) * 4 + channel) as usize] = (top + (bottom - top) * fy).round() as u8;
			}
		}
	}
	std::borrow::Cow::Owned(out)
}

/// One skybox image: its texels as stored (RGBA8) read as radiance, the same at the sky light's
/// resolution, and its size; a BC1 image's own blocks and mips too.
#[doc(hidden)]
pub struct SkyFaceImages {
	#[doc(hidden)]
	pub radiance: environment::SkyFace,
	#[doc(hidden)]
	pub light: environment::SkyFace,
	#[doc(hidden)]
	pub blocks: Option<Vec<Vec<u8>>>,
	/// A BC1 image's levels under the first as RGBA8 texels, for a GPU that can't take its blocks ([`sky_texel_levels`])
	#[doc(hidden)]
	pub below: Option<Vec<Vec<u8>>>,
	#[doc(hidden)]
	pub width: u32,
	#[doc(hidden)]
	pub height: u32,
	/// True when the face is remote or its local file bytes were proven to match its snapshot.
	#[doc(hidden)]
	pub verified: bool,
}

#[doc(hidden)]
pub type EnvCacheKey = (String, String, Option<(Vec3, Vec3)>, Option<(Vec3, Vec3)>, Option<crate::scene::environment::Atmosphere>, (Vec3, Vec3), Vec3);

/// Computes `(sky_key, env_key, tint, surface_tint, atmosphere, glare_light, glare_tint)` identically for both
/// live [`Renderer::environment`] lookups and zero-VRAM [`prewarm::CpuPrewarm`].
#[doc(hidden)]
pub fn environment_cache_key(scene: &Scene, sky_snaps: &[Option<(std::path::PathBuf, r_object_assets::FileSnapshot)>; 6]) -> EnvCacheKey {
	let sky = match &scene.environment.sky {
		Some(sky) => sky,
		None => &Default::default(),
	};
	let lighting = &scene.environment;
	let atmosphere = lighting.drawn_atmosphere().filter(|atmosphere| atmosphere.haze > 0.0);
	let glare_light = environment::glare_light(lighting.clock_time, lighting.geographic_latitude);
	let glare_tint = environment::glare_tint(lighting.color_shift_top, lighting.environment_diffuse_scale);
	let atmosphere_key = atmosphere.map(|atmosphere| {
		let glare = (atmosphere.glare > 0.0).then(|| format!("{:.4?}|{:.4}|{:.4?}", glare_light, lighting.brightness, glare_tint));
		format!("{:.4}|{:.4?}|{:.4?}|{:.4}|{glare:?}", atmosphere.haze, atmosphere.color, atmosphere.decay, atmosphere.glare)
	});
	let tint = environment::sky_tint(lighting.clock_time, lighting.environment_diffuse_scale);
	let surface_tint = environment::surface_tint(lighting.clock_time, lighting.environment_diffuse_scale);
	let tint_key = tint.zip(surface_tint).map(|tints| format!("{tints:.4?}"));
	let skybox: [String; 6] = std::array::from_fn(|index| match &sky_snaps[index] {
		Some((_, snap)) => snap.stamp.stamp_uri(&sky.skybox[index]),
		None => content_key(&sky.skybox[index]),
	});
	let sky_key = format!("{skybox:?}|{:?}", sky.skybox_orientation);
	let key = format!("{sky_key}|{atmosphere_key:?}|{tint_key:?}");
	(sky_key, key, tint, surface_tint, atmosphere, glare_light, glare_tint)
}

/// Decodes one skybox image on CPU into radiance, sky-light level, and optional BC1 blocks.
#[doc(hidden)]
pub fn decode_sky_face(assets: &r_object_assets::Assets, uri: &str, snap: Option<&(std::path::PathBuf, r_object_assets::FileSnapshot)>) -> Result<SkyFaceImages> {
	let (fetched, verified) = match snap {
		Some((path, snap)) => {
			run_test_read_hook(path);
			assets.fetch_local_with_snapshot(uri, path, *snap).map_err(|error| anyhow!("{error}"))?
		}
		None => (assets.fetch(uri).map_err(|error| anyhow!("{error}"))?, !names_local_file(uri)),
	};
	let image = r_object_image::decode(&fetched.bytes).map_err(|error| anyhow!("{uri}: {error}"))?;
	let blocks = (image.format == r_object_image::PixelFormat::Bc1 && image.layers <= 1 && image.depth <= 1 && image.width % 4 == 0 && image.height % 4 == 0).then(|| image.levels.clone());
	let mut image = r_object_image::to_rgba8(&image);
	let level = image.levels.first().context("sky face without pixels")?;
	let radiance = |texel: Vec3| linear(texel) * SKY_RADIANCE;
	let table: Box<[f32; 256]> = Box::new(std::array::from_fn(|value| radiance(Vec3::splat(value as f32 / 255.0)).x));
	let mip = (0..image.levels.len()).find(|&level| {
		let (width, height, _) = image.level_size(level);
		width <= SKY_LIGHT_TEXELS && height <= SKY_LIGHT_TEXELS
	});
	let light_scale = own_sky::light_scale(&fetched);
	let light = match mip {
		Some(mip) if mip > 0 => {
			let (width, height, _) = image.level_size(mip);
			let pixels = image.levels[mip].chunks_exact(4).map(|px| radiance(Vec3::new(px[0] as f32, px[1] as f32, px[2] as f32) / 255.0) * light_scale).collect();
			environment::SkyFace { width, height, pixels: environment::SkyPixels::Radiance(pixels) }
		}
		_ => {
			let side = SKY_LIGHT_TEXELS;
			let mut pixels = Vec::with_capacity((side * side) as usize);
			for y in 0..side {
				for x in 0..side {
					let (x0, x1) = (x * image.width / side, ((x + 1) * image.width / side).max(x * image.width / side + 1).min(image.width));
					let (y0, y1) = (y * image.height / side, ((y + 1) * image.height / side).max(y * image.height / side + 1).min(image.height));
					let mut sum = Vec3::ZERO;
					for py in y0.min(image.height - 1)..y1 {
						for px in x0.min(image.width - 1)..x1 {
							let at = ((py * image.width + px) * 4) as usize;
							sum += radiance(Vec3::new(level[at] as f32, level[at + 1] as f32, level[at + 2] as f32) / 255.0);
						}
					}
					let count = ((x1 - x0.min(image.width - 1)) * (y1 - y0.min(image.height - 1))).max(1) as f32;
					pixels.push(sum / count * light_scale);
				}
			}
			environment::SkyFace { width: side, height: side, pixels: environment::SkyPixels::Radiance(pixels) }
		}
	};
	let (width, height) = (image.width, image.height);
	let rgba = std::mem::take(&mut image.levels[0]);
	let below = blocks.is_some().then(|| image.levels.split_off(1));
	let face = environment::SkyFace { width, height, pixels: environment::SkyPixels::Texels { rgba, radiance: table } };
	Ok(SkyFaceImages { radiance: face, light, blocks, below, width, height, verified })
}

/// Six skybox faces as RGBA8 levels, [level][face], from the first of at most SKY_IMAGE_TEXELS a side, with that level's size:
/// the images' own smaller levels where all six are square, of one size and have as many (`below`: BC1 images, the levels the
/// GPU reads of their blocks, so the sky is the same in either form), box-filtered ones otherwise.
#[doc(hidden)]
pub fn sky_texel_levels(images: &[&[u8]], below: Vec<Option<Vec<Vec<u8>>>>, sizes: &[(u32, u32)], width: u32, height: u32) -> (u32, u32, Vec<Vec<Vec<u8>>>) {
	let alike = width == height && sizes.iter().all(|size| *size == (width, height));
	let own: Option<Vec<Vec<Vec<u8>>>> = below.into_iter().collect();
	let Some(own) = own.filter(|faces| alike && faces.iter().all(|face| face.len() == faces[0].len())) else {
		return build_sky_rgba_mips(images, width, height);
	};
	let count = own[0].len() + 1;
	let first = (0..count).find(|&level| (width >> level) <= SKY_IMAGE_TEXELS).unwrap_or(0);
	let levels = (first..count)
		.map(|level| match level {
			0 => images.iter().map(|face| face.to_vec()).collect(),
			_ => own.iter().map(|face| face[level - 1].clone()).collect(),
		})
		.collect();
	((width >> first).max(1), (height >> first).max(1), levels)
}

/// Box-filters six skybox RGBA8 faces down to mip levels starting at `<= SKY_IMAGE_TEXELS`.
fn build_sky_rgba_mips(images: &[&[u8]], width: u32, height: u32) -> (u32, u32, Vec<Vec<Vec<u8>>>) {
	let mut below: Vec<Vec<Vec<u8>>> = Vec::new();
	fn level_faces<'a>(images: &[&'a [u8]], below: &'a [Vec<Vec<u8>>], level: usize) -> Vec<&'a [u8]> {
		if level == 0 { images.to_vec() } else { below[level - 1].iter().map(Vec::as_slice).collect() }
	}
	let mut level_size = (width, height);
	while level_size.0 > 1 || level_size.1 > 1 {
		let (wide, high) = level_size;
		let next = ((wide / 2).max(1), (high / 2).max(1));
		let previous = level_faces(images, &below, below.len());
		let halved: Vec<Vec<u8>> = previous
			.par_iter()
			.map(|face| {
				let mut out = vec![0u8; (next.0 * next.1 * 4) as usize];
				for y in 0..next.1 {
					for x in 0..next.0 {
						for channel in 0..4 {
							let at = |dx: u32, dy: u32| face[((((y * 2 + dy).min(high - 1)) * wide + (x * 2 + dx).min(wide - 1)) * 4 + channel) as usize] as u32;
							out[((y * next.0 + x) * 4 + channel) as usize] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
						}
					}
				}
				out
			})
			.collect();
		below.push(halved);
		level_size = next;
	}
	let count = below.len() + 1;
	let first = (0..count).find(|&level| (width.max(height) >> level) <= SKY_IMAGE_TEXELS).unwrap_or(0);
	let mut owned: Vec<Vec<Vec<u8>>> = Vec::with_capacity(count - first);
	if first == 0 {
		owned.push(images.iter().map(|face| face.to_vec()).collect());
		owned.extend(below);
	} else {
		owned.extend(below.into_iter().skip(first - 1));
	}
	(((width >> first).max(1)), ((height >> first).max(1)), owned)
}

/// Converts a cubemap (with optional haze alpha cube) to packed `Rgba16Float` half-precision words.
#[doc(hidden)]
pub fn cube_to_halves(cube: &CubeImage, alpha: Option<&CubeImage>) -> Vec<u16> {
	let mut halves = Vec::with_capacity(cube.faces.iter().map(|face| face.len() * 4).sum());
	for (face, texels) in cube.faces.iter().enumerate() {
		for (index, c) in texels.iter().enumerate() {
			halves.extend([half(c.x), half(c.y), half(c.z), half(alpha.map_or(1.0, |alpha| alpha.faces[face][index].x))]);
		}
	}
	halves
}

/// One mip level of a prefiltered specular cubemap: `(side_texels, packed_rgba16f_halves)`.
#[doc(hidden)]
pub type SpecularLevel = (u32, Vec<u16>);
/// A full prefiltered specular cubemap chain: `(base_side_texels, mip_levels)`.
#[doc(hidden)]
pub type SpecularChain = (u32, Vec<SpecularLevel>);

/// Prefilters `source` into `levels` specular mip levels packed as `Rgba16Float` words.
#[doc(hidden)]
pub fn build_specular_chain(source: &CubeImage, haze: Option<&environment::AtmosphereSky>, levels: u32) -> SpecularChain {
	let mut base = source.clone();
	while base.size > 128 {
		base = base.downsample();
	}
	let haze = haze.map(|hazed| hazed.haze_cube(base.size));
	let make = || filtered_chain(&base, haze.as_ref(), levels);
	if crate::testing::on() { kept_skies::chain(&base, haze.as_ref(), levels, make) } else { make() }
}

/// The chain filtered from `base`, its alpha from `haze` filtered as it is.
#[doc(hidden)]
pub fn filtered_chain(base: &CubeImage, haze: Option<&CubeImage>, levels: u32) -> SpecularChain {
	let (chain, shares) = match haze {
		Some(haze) => {
			let [chain, shares] = environment::prefilter_specular_all([base, haze], levels);
			(chain, Some(shares))
		}
		None => (environment::prefilter_specular(base, levels), None),
	};
	let packed = chain
		.iter()
		.enumerate()
		.map(|(level, image)| (image.size, cube_to_halves(image, shares.as_ref().map(|shares| &shares[level]))))
		.collect();
	(base.size, packed)
}

/// The skybox's six images for the sky pass (shaders/sky.wgsl `skybox`): a 2D array in Bk, Dn, Ft,
/// Lf, Rt, Up order with mips, its size in bytes, and what the pass does with them as the cube had.
#[doc(hidden)]
pub struct SkyImages {
	#[doc(hidden)]
	pub view: wgpu::TextureView,
	#[doc(hidden)]
	pub bytes: u64,
	#[doc(hidden)]
	pub rotation: glam::Mat3,
	#[doc(hidden)]
	pub tint: Option<(Vec3, Vec3)>,
	#[doc(hidden)]
	pub atmosphere: Option<environment::AtmosphereParams>,
	/// The default sky's own images (Sky::default's six sky512 files), blocks or texels alike: a cube's seamless filtering
	/// blends them where two meet (sky.wgsl `skybox`). A custom sky's images, square or not, are each sampled on their own,
	/// edges clamped: Studio draws a custom sky of six square 256 x 256 images with a step at its seams
	/// (lane-sky-seam-custom-square), softened only by the pixel's own four samples (sky.wgsl `skybox`).
	#[doc(hidden)]
	pub seamless: bool,
}

impl Weighed for EnvironmentMaps {
	fn bytes(&self) -> u64 {
		self.bytes
	}
}

/// The effects' textures and bind groups a frame drew with ([`Renderer::effect_bindings`]): the
/// next frame whose emitters, beams and trails name the same textures in the same order takes them as
/// they are. A recorded fight's 368 emitters and 71 beams (145 textures) looked their textures up
/// and made their bind groups again every frame, 1.1 ms of each frame's draw thread.
#[derive(Clone)]
#[doc(hidden)]
pub struct EffectBindings {
	/// Of the scene's effects' textures in order
	#[doc(hidden)]
	pub hash: u64,
	/// The textures, and the views their groups bind
	#[doc(hidden)]
	pub held: Vec<(Arc<GpuTexture>, wgpu::TextureView)>,
	#[doc(hidden)]
	pub particles: Vec<particles::ParticleGroup>,
	#[doc(hidden)]
	pub beams: Vec<Option<Arc<wgpu::BindGroup>>>,
	#[doc(hidden)]
	pub trails: Vec<Option<Arc<wgpu::BindGroup>>>,
	/// Missing/stand-in reports replayed when these bindings are reused
	#[doc(hidden)]
	pub missing: Vec<String>,
	/// Until when failed effect loads stand for fresh loads
	#[doc(hidden)]
	pub retry: Option<prepared::Retry>,
	/// True when prepared by an offline view with missing or stand-in textures (never reused by online views)
	#[doc(hidden)]
	pub offline_only: bool,
}

/// A scene ready to draw from any camera.
#[doc(hidden)]
pub struct Prepared {
	#[doc(hidden)]
	pub geometry: Arc<prepared::PreparedGeometry>,
	/// Each view's light grid, and which of them is drawn now
	#[doc(hidden)]
	pub view_lights: Vec<ViewLight>,
	#[doc(hidden)]
	pub view: usize,
	/// While a view draws under levels of detail (`geometry` its copy, render::levels): the shared
	/// preparation, which its shadow maps draw from, at full detail as Studio draws shadows (a
	/// Performance mesh at its third level cast its full shadow, notes/cost.md "Levels of detail")
	#[doc(hidden)]
	pub casters: Option<Arc<prepared::PreparedGeometry>>,
	#[doc(hidden)]
	pub immutable: bool,
	/// Every local light (each view binds those it can see, `view_lights`)
	#[doc(hidden)]
	pub lights: Vec<LightData>,
	#[doc(hidden)]
	pub environment: Arc<EnvironmentMaps>,
	/// GlobalShadows with the sun or moon lighting: each view draws its cascades (`sun_cascades`)
	#[doc(hidden)]
	pub sun_shadows: bool,
	#[doc(hidden)]
	pub bounds: Option<(Vec3, Vec3)>,
	/// Lighting's directional light (environment::direct_light): towards it, and its strength as a
	/// share of Brightness
	#[doc(hidden)]
	pub sun_direction: Vec3,
	#[doc(hidden)]
	pub sun_strength: Vec3,
	/// Each beam's texture bind group (white where its texture cannot be loaded)
	#[doc(hidden)]
	pub beam_textures: Vec<Option<Arc<wgpu::BindGroup>>>,
	/// Each trail's texture bind group (as beams')
	#[doc(hidden)]
	pub trail_textures: Vec<Option<Arc<wgpu::BindGroup>>>,
	/// The scene's Highlights, when any covers a drawn part.
	#[doc(hidden)]
	pub highlights: Option<Arc<highlights::PreparedHighlights>>,
	/// Every emitter's particles and texture
	#[doc(hidden)]
	pub particles: particles::PreparedParticles,
}

/// The light grid as one view reads it.
#[doc(hidden)]
pub struct ViewLight {
	#[doc(hidden)]
	pub light_box: Option<light_box::LightBox>,
	/// [`lightgrid::Place::sun_apart`]
	#[doc(hidden)]
	pub sun_apart: bool,
	#[doc(hidden)]
	pub grid: Option<(wgpu::TextureView, Vec3, Vec3, Option<Vec3>)>,
}

impl std::ops::Deref for Prepared {
	type Target = prepared::PreparedGeometry;

	fn deref(&self) -> &Self::Target {
		&self.geometry
	}
}

impl Prepared {
	/// The light grid of the view drawn now.
	#[doc(hidden)]
	pub fn light(&self) -> Option<&ViewLight> {
		self.view_lights.get(self.view)
	}

	/// What shadow maps draw (and the shadow cache keys on): the shared preparation, at full detail.
	#[doc(hidden)]
	pub fn casters(&self) -> &Arc<prepared::PreparedGeometry> {
		self.casters.as_ref().unwrap_or(&self.geometry)
	}
}

/// Roblox's colour decode: a square (gamma 2.0), measured against Studio (notes/render.md).
#[doc(hidden)]
pub fn linear(color: Vec3) -> Vec3 {
	color * color
}

/// The CPU state and its exact texture belong to one live clip. Neither can
/// expire or be displaced by a different view in the shared preparation cache.
#[doc(hidden)]
pub struct LiveGrid {
	#[doc(hidden)]
	pub state: lightgrid::GridState,
	#[doc(hidden)]
	pub drawn: Arc<prepared::PreparedGrid>,
	/// Light-grid key when `state` has no incremental `Detail` (built by `CpuPrewarm` with
	/// `keep = false`): while subsequent frames produce the same key, `drawn` is reused directly;
	/// on the first filler change, `build_live` lazily builds full `Detail`.
	#[doc(hidden)]
	pub key: Option<Vec<u8>>,
}
