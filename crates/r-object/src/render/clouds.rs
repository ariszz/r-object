//! Terrain Clouds: the sky pass marches each sky pixel's ray through the cloud volumes of the user's
//! Studio install, read at run time, the shape volume `content/sky/clouds.dds` (256 x 256 x 32, its mips by
//! distance) eaten by the detail volume `cloudDetail3D.dds` (64³), cut where Cover puts its threshold, lit by
//! the sun, the sky and the flat ambient, and laid over the sky; they also dim the sun on what is near the
//! camera ([`sun_cover`]). Without an install r-object's own volumes ([`own`]) stand in for the two files
//! ([`stand_in`], through `own_art::file`).
//! The model is a plain one (clouds.wgsl, [`generic`]; docs/rendering.md "Clouds"), its figures fitted to Studio's pictures.

use crate::scene::environment::{Atmosphere, Clouds};

/// The Covers whose thresholds were measured ([`Tuning::thresholds`]), with 0 and 1 at the ends.
const COVERS: [f32; 6] = [0.3, 0.5, 0.6, 0.7, 0.8, 0.9];

/// The shape field's threshold by Cover, in between linearly.
pub fn threshold(cover: f32) -> f32 {
	let measured = tuned().thresholds;
	let mut table = vec![(0.0, 0.0)];
	table.extend(COVERS.iter().copied().zip(measured));
	table.push((1.0, 1.0));
	let cover = cover.clamp(0.0, 1.0);
	let upper = table.iter().position(|&(at, _)| at >= cover).unwrap_or(table.len() - 1).max(1);
	let ((x0, y0), (x1, y1)) = (table[upper - 1], table[upper]);
	y0 + (y1 - y0) * (cover - x0) / (x1 - x0)
}

/// The march and how the clouds are lit and laid over the sky (the sky pass's `clouds` and
/// `over_clouds`). `R_OBJECT_TUNE_CLOUDS="key=value,..."` sets them for fits (the keys are the fields' names).
#[derive(Clone, Copy, Debug)]
pub struct Tuning {
	/// The march's steps through the layer
	pub steps: f32,
	/// The detail volume's amplitude against the shape field's values
	pub detail: f32,
	/// The detail volume's scale: its texture coordinate per unit of the clouds' space
	pub detail_scale: f32,
	/// Where the march's samples fall along the ray (a share of the way in)
	pub jitter: f32,
	/// The cover under which a pixel shows the sky alone
	pub cutoff: f32,
	/// How far the clouds' own √ radiance is weighed by the square of their cover as the sky's is
	/// (1, plain alpha blending) rather than added as it is (0)
	pub blend: f32,
	/// The sun's light's weight where it reaches into the cloud (through the phase function and the shadow)
	pub sun: f32,
	/// How much a high sun takes off the sky's light: that light over (1 + `sky` · the sun's height)², the height
	/// as the sine of it
	pub sky: f32,
	/// The share of the sun's light at every point, however deep in the cloud
	pub spread: f32,
	/// The optical depth towards the sun's scale
	pub shadow: f32,
	/// The threshold at Cover 0.3, 0.5, 0.6, 0.7, 0.8 and 0.9 (where they come from: [`generic::TUNING`])
	pub thresholds: [f32; 6],
	/// The extinction's scale (Density's own scale)
	pub extinction: f32,
	/// Density's exponent
	pub density_power: f32,
}

#[doc(hidden)]
pub mod generic;
mod own;
pub use generic::{TUNING, sun_cover};


fn tuned() -> Tuning {
	static TUNED: std::sync::OnceLock<Tuning> = std::sync::OnceLock::new();
	*TUNED.get_or_init(|| {
		let mut tuning = TUNING;
		for pair in std::env::var("R_OBJECT_TUNE_CLOUDS").unwrap_or_default().split(',') {
			let Some((key, value)) = pair.split_once('=') else {
				continue;
			};
			let Ok(value) = value.trim().parse::<f32>() else {
				continue;
			};
			let field = match key.trim() {
				"steps" => &mut tuning.steps,
				"detail" => &mut tuning.detail,
				"detail_scale" => &mut tuning.detail_scale,
				"jitter" => &mut tuning.jitter,
				"cutoff" => &mut tuning.cutoff,
				"blend" => &mut tuning.blend,
				"sun" => &mut tuning.sun,
				"sky" => &mut tuning.sky,
				"spread" => &mut tuning.spread,
				"shadow" => &mut tuning.shadow,
				"t30" => &mut tuning.thresholds[0],
				"t50" => &mut tuning.thresholds[1],
				"t60" => &mut tuning.thresholds[2],
				"t70" => &mut tuning.thresholds[3],
				"t80" => &mut tuning.thresholds[4],
				"t90" => &mut tuning.thresholds[5],
				"extinction" => &mut tuning.extinction,
				"density_power" => &mut tuning.density_power,
				_ => continue,
			};
			*field = value;
		}
		tuning
	})
}

/// The sky pass's six rows of cloud parameters (sky.wgsl `SkyParams`): `clouds` (x 1 when drawn, y the threshold, z
/// Density, w the steps), `cloud_color` (Color, w the detail's amplitude), `cloud_shape_params` (the detail's scale, the
/// march's start, the cutoff, the blend), `cloud_light` (sun, sky, spread, shadow), `cloud_sky` (the share of the scene's
/// sun they are lit by, `sun`; w the extinction) and `cloud_spare` (x the blur between rays, z and w what an Atmosphere leaves of them: [`atmosphere_fade`]).
#[doc(hidden)]
pub fn sky_uniform(clouds: Option<&Clouds>, atmosphere: Option<&Atmosphere>, sun: glam::Vec3, output: [u32; 2]) -> [[f32; 4]; 6] {
	let Some(clouds) = clouds else {
		return [[0.0; 4]; 6];
	};
	let tuning = tuned();
	let density = clouds.density.clamp(0.0, 1.0).powf(tuning.density_power);
	let color = clouds.color.max(glam::Vec3::ZERO);
	let [fade, fade_power] = atmosphere_fade(atmosphere);
	let blur = (buffer_scale(output) - 1.0) / (BUFFER_SCALE - 1.0);
	[
		[1.0, threshold(clouds.cover), density, tuning.steps.round().max(1.0)],
		[color.x, color.y, color.z, tuning.detail],
		[tuning.detail_scale, tuning.jitter, tuning.cutoff, tuning.blend],
		[tuning.sun, tuning.sky, tuning.spread, tuning.shadow],
		[sun.x, sun.y, sun.z, tuning.extinction],
		[blur, 0.0, fade, fade_power],
	]
}

/// What an Atmosphere leaves of the clouds along a direction `e` above the horizon: exp(-c sin(e)^-b),
/// [c, b]; [0, 0] without one. A Roblox client (0.747, level 21, Offset 0-0.5, Haze 0; notes/render.md
/// "Clouds"): none faded at Density 0.1, half their contrast against the hazed sky about 4 degrees up
/// at 0.3, 10 at 0.45, 17 at 0.6, 28 at 0.8: c = 0.544 max(Density - 0.08, 0)^3.4, b 1.95 (rms 0.024
/// over five Densities and eleven elevations). Offset 1 fades less and Haze 1 a little less (not
/// followed).
pub(crate) fn atmosphere_fade(atmosphere: Option<&Atmosphere>) -> [f32; 2] {
	let Some(atmosphere) = atmosphere else {
		return [0.0, 0.0];
	};
	[0.544 * (atmosphere.density - 0.08).max(0.0).powf(3.4), 1.95]
}

/// At most four output pixels per ray each way. The two tent filters together reach two rays either
/// side. Keep their span within a thirty-second of the longer side (128 rays), down to a ray per
/// pixel with no blur. Otherwise a thumbnail can miss the wisps and blur over every gap.
const BUFFER_SCALE: f32 = 4.0;

fn buffer_scale([width, height]: [u32; 2]) -> f32 {
	(width.max(height) as f32 / 128.0).clamp(1.0, BUFFER_SCALE)
}

/// The clouds' buffer's size for a target of `render_width` x `render_height` drawn at `supersample`.
pub fn buffer_size(render_width: u32, render_height: u32, supersample: u32) -> (u32, u32) {
	let output = [render_width, render_height].map(|size| size.div_ceil(supersample.max(1)).max(1));
	let scale = buffer_scale(output);
	let [width, height] = output.map(|size| (size as f32 / scale).ceil() as u32);
	(width, height)
}


/// A DX10 DDS file's R8 3D texture: its size and each mip level's bytes.
fn read_volume(bytes: &[u8]) -> Option<([u32; 3], Vec<Vec<u8>>)> {
	if bytes.len() < 148 || &bytes[0..4] != b"DDS " || &bytes[84..88] != b"DX10" {
		return None;
	}
	let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
	let (height, width, depth, levels) = (word(12), word(16), word(24).max(1), word(28).max(1));
	// DXGI_FORMAT_R8_UNORM, a 3D resource
	if word(128) != 61 || word(132) != 4 {
		return None;
	}
	let mut at = 148;
	let mut out = Vec::new();
	for level in 0..levels {
		let size = [(width >> level).max(1), (height >> level).max(1), (depth >> level).max(1)];
		let length = (size[0] * size[1] * size[2]) as usize;
		out.push(bytes.get(at..at + length)?.to_vec());
		at += length;
	}
	Some(([width, height, depth], out))
}

/// A volume and its mips as an R8 3D texture.
fn upload(gpu: &super::gpu::Gpu, label: &str, [width, height, depth]: [u32; 3], levels: &[Vec<u8>]) -> wgpu::TextureView {
	let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
		label: Some(label),
		size: wgpu::Extent3d { width, height, depth_or_array_layers: depth },
		mip_level_count: levels.len() as u32,
		sample_count: 1,
		dimension: wgpu::TextureDimension::D3,
		format: wgpu::TextureFormat::R8Unorm,
		usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
		view_formats: &[],
	});
	for (level, texels) in levels.iter().enumerate() {
		let size = [(width >> level).max(1), (height >> level).max(1), (depth >> level).max(1)];
		gpu.write_texture(
			wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
			texels,
			wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(size[0]), rows_per_image: Some(size[1]) },
			wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: size[2] },
		);
	}
	texture.create_view(&Default::default())
}

/// The cloud volumes, the shape's and the detail's.
pub struct Volumes {
	pub shape: wgpu::TextureView,
	pub detail: wgpu::TextureView,
}

/// The file of a cloud volume: the install's, or without one its stand-in.
fn volume_file(assets: &r_object_assets::Assets, path: &str) -> Result<std::sync::Arc<r_object_assets::Fetched>, String> {
	assets.fetch(&format!("rbxasset://{path}")).map_err(|error| error.to_string())
}

fn load_volume(gpu: &super::gpu::Gpu, assets: &r_object_assets::Assets, path: &str) -> Result<wgpu::TextureView, String> {
	let (size, levels) = read_volume(&volume_file(assets, path)?.bytes).ok_or_else(|| format!("rbxasset://{path}: not an R8 3D DDS"))?;
	Ok(upload(gpu, path, size, &levels))
}

/// The cloud volumes with their mips (the install's, or r-object's own without one), or why not.
pub fn load(gpu: &super::gpu::Gpu, assets: &r_object_assets::Assets) -> Result<Volumes, String> {
	Ok(Volumes { shape: load_volume(gpu, assets, "sky/clouds.dds")?, detail: load_volume(gpu, assets, "sky/cloudDetail3D.dds")? })
}

/// A volume's first level on the CPU: its size (x, y, z) and texels, x fastest.
struct CpuVolume {
	size: [usize; 3],
	texels: Vec<u8>,
}

impl CpuVolume {
	fn read(assets: &r_object_assets::Assets, path: &str) -> Option<Self> {
		let ([width, height, depth], mut levels) = read_volume(&volume_file(assets, path).ok()?.bytes)?;
		Some(Self { size: [width as usize, height as usize, depth as usize], texels: levels.swap_remove(0) })
	}

	/// Trilinear, repeating every way, texel centres at (i + 0.5) / n, as the sampler reads it.
	fn sample(&self, at: glam::Vec3) -> f32 {
		let [nx, ny, nz] = self.size;
		let x = at.x * nx as f32 - 0.5;
		let y = at.y * ny as f32 - 0.5;
		let z = at.z * nz as f32 - 0.5;
		let (x0, y0, z0) = (x.floor(), y.floor(), z.floor());
		let (fx, fy, fz) = (x - x0, y - y0, z - z0);
		let wrap = |value: f32, n: usize| (value as i64).rem_euclid(n as i64) as usize;
		let mut sum = 0.0;
		for (dz, wz) in [(0.0, 1.0 - fz), (1.0, fz)] {
			for (dy, wy) in [(0.0, 1.0 - fy), (1.0, fy)] {
				for (dx, wx) in [(0.0, 1.0 - fx), (1.0, fx)] {
					let index = (wrap(z0 + dz, nz) * ny + wrap(y0 + dy, ny)) * nx + wrap(x0 + dx, nx);
					sum += wx * wy * wz * self.texels[index] as f32;
				}
			}
		}
		sum / 255.0
	}
}

/// The shape and detail volumes on the CPU, read once.
fn cpu_volumes(assets: &r_object_assets::Assets) -> Option<&'static (CpuVolume, CpuVolume)> {
	static VOLUMES: std::sync::OnceLock<Option<(CpuVolume, CpuVolume)>> = std::sync::OnceLock::new();
	VOLUMES.get_or_init(|| Some((CpuVolume::read(assets, "sky/clouds.dds")?, CpuVolume::read(assets, "sky/cloudDetail3D.dds")?))).as_ref()
}


/// r-object's own volume ([`own`]) for the install's file at `path` (in small letters), where no install has it: a DX10 DDS
/// file of an R8 3D texture with its levels, as [`read_volume`] reads it.
pub(super) fn stand_in(path: &str) -> Option<Vec<u8>> {
	let (shape, detail) = own::volumes();
	let volume = match path {
		"sky/clouds.dds" => shape,
		"sky/clouddetail3d.dds" => detail,
		_ => return None,
	};
	let [width, height, depth] = volume.size;
	let mut bytes = vec![0u8; 148];
	bytes[0..4].copy_from_slice(b"DDS ");
	bytes[84..88].copy_from_slice(b"DX10");
	// the header's size, height, width, depth and levels; DXGI_FORMAT_R8_UNORM, a 3D resource
	for (at, value) in [(4, 124), (12, height), (16, width), (24, depth), (28, volume.levels.len() as u32), (128, 61), (132, 4)] {
		bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
	}
	volume.levels.iter().for_each(|level| bytes.extend_from_slice(level));
	Some(bytes)
}

/// A 1 x 1 x 1 stand-in: no clouds drawn.
pub fn empty(gpu: &super::gpu::Gpu) -> wgpu::TextureView {
	upload(gpu, "no clouds", [1, 1, 1], &[vec![255]])
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_buffer_is_a_quarter_of_the_view_each_way() {
		assert_eq!(buffer_size(1600, 900, 1), (400, 225));
		assert_eq!(buffer_size(1601, 902, 1), (401, 226), "a part texel covers the edge");
		assert_eq!(buffer_size(3200, 1800, 2), (400, 225), "the output's pixels, whatever the supersampling");
		assert_eq!(buffer_size(1, 1, 1), (1, 1));
	}

	#[test]
	fn small_skies_keep_the_gaps_between_clouds() {
		let clouds = Clouds { cover: 0.6, density: 0.7, color: glam::Vec3::ONE };
		let blur = |size| sky_uniform(Some(&clouds), None, glam::Vec3::ONE, size)[5][0];
		assert_eq!(buffer_size(96, 72, 1), (96, 72));
		assert_eq!(buffer_size(192, 144, 2), (96, 72));
		assert_eq!(blur([96, 72]), 0.0);
		assert_eq!(buffer_size(144, 256, 1), (72, 128));
		assert_eq!(blur([144, 256]), 1.0 / 3.0);
		assert_eq!(buffer_size(640, 360, 1), (160, 90));
		assert_eq!(blur([640, 360]), 1.0);
	}

	#[test]
	fn an_atmosphere_fades_the_clouds_by_its_density() {
		let atmosphere = |density: f32| Atmosphere { density, offset: 0.25, color: glam::Vec3::splat(0.78), decay: glam::Vec3::splat(0.44), glare: 0.0, haze: 0.0 };
		assert_eq!(atmosphere_fade(None), [0.0, 0.0]);
		assert_eq!(atmosphere_fade(Some(&atmosphere(0.05)))[0], 0.0, "too thin to fade them");
		// half their contrast about 4 degrees up at Density 0.3, 17 at 0.6 (a client's)
		let kept = |density: f32, degrees: f32| {
			let [c, b] = atmosphere_fade(Some(&atmosphere(density)));
			(-c * degrees.to_radians().sin().powf(-b)).exp()
		};
		assert!((kept(0.3, 4.0) - 0.5).abs() < 0.1 && (kept(0.6, 17.0) - 0.5).abs() < 0.1, "{} {}", kept(0.3, 4.0), kept(0.6, 17.0));
		assert!(kept(0.1, 2.0) > 0.98 && kept(0.8, 10.0) < 0.05);
	}

	#[test]
	fn the_uniform_carries_the_clouds() {
		let clouds = Clouds { cover: 0.6, density: 0.7, color: glam::Vec3::ONE };
		let rows = sky_uniform(Some(&clouds), None, glam::Vec3::ONE, [640, 360]);
		assert_eq!(rows[0], [1.0, threshold(0.6), 0.7, TUNING.steps]);
		assert_eq!(sky_uniform(None, None, glam::Vec3::ONE, [640, 360]), [[0.0; 4]; 6]);
	}

	#[test]
	fn cover_runs_through_the_measured_thresholds() {
		assert_eq!(threshold(0.0), 0.0);
		assert!((threshold(0.6) - TUNING.thresholds[2]).abs() < 1e-6);
		assert_eq!(threshold(2.0), 1.0);
		assert!((1..=20).all(|step| threshold(step as f32 / 20.0) > threshold((step - 1) as f32 / 20.0)), "the threshold rises with Cover");
	}

	/// Without an install the volumes are r-object's own, read back as the install's files would be.
	#[test]
	fn the_own_volumes_stand_in_for_the_install_files() {
		for (path, volume) in [("sky/clouds.dds", &own::volumes().0), ("sky/clouddetail3d.dds", &own::volumes().1)] {
			let (size, levels) = read_volume(&stand_in(path).expect("a stand-in")).expect("an R8 volume");
			assert_eq!((size, &levels), (volume.size, &volume.levels), "{path}");
		}
		assert!(stand_in("sky/other.dds").is_none());
	}

	#[test]
	fn reads_an_r8_volume_and_its_levels() {
		let mut bytes = vec![0u8; 148];
		bytes[0..4].copy_from_slice(b"DDS ");
		bytes[12..16].copy_from_slice(&4u32.to_le_bytes());
		bytes[16..20].copy_from_slice(&4u32.to_le_bytes());
		bytes[24..28].copy_from_slice(&2u32.to_le_bytes());
		bytes[28..32].copy_from_slice(&2u32.to_le_bytes());
		bytes[84..88].copy_from_slice(b"DX10");
		bytes[128..132].copy_from_slice(&61u32.to_le_bytes());
		bytes[132..136].copy_from_slice(&4u32.to_le_bytes());
		bytes.extend((0..32 + 4).map(|value| value as u8));
		let (size, levels) = read_volume(&bytes).unwrap();
		assert_eq!(size, [4, 4, 2]);
		assert_eq!(levels.iter().map(Vec::len).collect::<Vec<_>>(), [32, 4]);
		assert_eq!(levels[1], [32, 33, 34, 35]);
		bytes.truncate(bytes.len() - 1);
		assert!(read_volume(&bytes).is_none(), "a level cut short");
	}

}
