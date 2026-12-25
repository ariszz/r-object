//! Sky-derived lighting: the skybox cube, its light along six axes, a prefiltered
//! specular cube, the split-sum BRDF lookup table, and the sun's direction and colour.
//!
//! Cube faces are filled through [`cube_direction`] — the texel → direction table every graphics
//! API shares — from [`roblox_sky_direction`], Roblox's skybox face layout, so the hardware lookup
//! returns Roblox's sky for any direction.

use glam::{Vec2, Vec3};
use rayon::prelude::*;

/// Linear RGB radiance images for the six cube faces in API order (+X, -X, +Y, -Y, +Z, -Z).
#[derive(Clone)]
pub struct CubeImage {
	pub size: u32,
	pub faces: [Vec<Vec3>; 6],
}

/// The direction of texel (s, t) of a cube face (s, t in 0..1, t downward).
pub fn cube_direction(face: usize, s: f32, t: f32) -> Vec3 {
	let sc = 2.0 * s - 1.0;
	let tc = 2.0 * t - 1.0;
	let direction = match face {
		0 => Vec3::new(1.0, -tc, -sc),
		1 => Vec3::new(-1.0, -tc, sc),
		2 => Vec3::new(sc, 1.0, tc),
		3 => Vec3::new(sc, -1.0, -tc),
		4 => Vec3::new(sc, -tc, 1.0),
		_ => Vec3::new(-sc, -tc, -1.0),
	};
	direction.normalize()
}

/// The cube face and (s, t) a direction samples.
pub fn cube_lookup(direction: Vec3) -> (usize, f32, f32) {
	let a = direction.abs();
	let (face, sc, tc, ma) = if a.x >= a.y && a.x >= a.z {
		if direction.x > 0.0 { (0, -direction.z, -direction.y, a.x) } else { (1, direction.z, -direction.y, a.x) }
	} else if a.y >= a.z {
		if direction.y > 0.0 { (2, direction.x, direction.z, a.y) } else { (3, direction.x, -direction.z, a.y) }
	} else if direction.z > 0.0 {
		(4, direction.x, -direction.y, a.z)
	} else {
		(5, -direction.x, -direction.y, a.z)
	};
	(face, (sc / ma + 1.0) * 0.5, (tc / ma + 1.0) * 0.5)
}

/// Roblox's skybox: which Sky image (Bk, Dn, Ft, Lf, Rt, Up = 0..5) a direction falls on, and
/// where (u right, v down) in it. Measured on Studio's default sky (`sky-faces`,
/// tools/analysis/sky_faces.py, correlation ≥ 0.987): Ft at -Z and Bk at +Z, upright seen from
/// inside; Lf at +X and Rt at -X (named from the viewer's back, as many skybox formats do); Up and
/// Dn turned a quarter turn (u runs towards -Z, v towards -X on Up and +X on Dn).
pub fn roblox_sky_direction(direction: Vec3) -> (usize, f32, f32) {
	let a = direction.abs();
	let (image, u, v) = if a.x >= a.y && a.x >= a.z {
		if direction.x > 0.0 {
			// Lf: looking +X, right is +Z
			(3, direction.z / a.x, -direction.y / a.x)
		} else {
			// Rt: looking -X, right is -Z
			(4, -direction.z / a.x, -direction.y / a.x)
		}
	} else if a.y >= a.z {
		if direction.y > 0.0 {
			(5, -direction.z / a.y, -direction.x / a.y)
		} else {
			(1, -direction.z / a.y, direction.x / a.y)
		}
	} else if direction.z > 0.0 {
		// Bk: looking +Z, right is -X
		(0, -direction.x / a.z, -direction.y / a.z)
	} else {
		// Ft: looking -Z, right is +X
		(2, direction.x / a.z, -direction.y / a.z)
	};
	(image, (u + 1.0) * 0.5, (v + 1.0) * 0.5)
}

/// A decoded sky face, row-major.
pub struct SkyFace {
	pub width: u32,
	pub height: u32,
	pub pixels: SkyPixels,
}

/// A sky face's texels: their linear radiance, or an 8-bit image's RGBA texels with the radiance of
/// each channel value, worked out as a texel is read (the same floats: a 1024² face held as radiance
/// took 12 MB, and the default sky's six faces with their copies 130 MB while its maps were made).
pub enum SkyPixels {
	Radiance(Vec<Vec3>),
	Texels { rgba: Vec<u8>, radiance: Box<[f32; 256]> },
}

impl SkyFace {
	/// The RGBA8 texels of a face made from them.
	pub fn texels(&self) -> Option<&[u8]> {
		match &self.pixels {
			SkyPixels::Texels { rgba, .. } => Some(rgba),
			SkyPixels::Radiance(_) => None,
		}
	}

	/// The radiance of texel (x, y).
	pub fn texel(&self, x: u32, y: u32) -> Vec3 {
		let index = (y * self.width + x) as usize;
		match &self.pixels {
			SkyPixels::Radiance(pixels) => pixels[index],
			SkyPixels::Texels { rgba, radiance } => Vec3::new(radiance[rgba[index * 4] as usize], radiance[rgba[index * 4 + 1] as usize], radiance[rgba[index * 4 + 2] as usize]),
		}
	}

	fn sample(&self, u: f32, v: f32) -> Vec3 {
		let x = (u * self.width as f32 - 0.5).clamp(0.0, self.width as f32 - 1.0);
		let y = (v * self.height as f32 - 0.5).clamp(0.0, self.height as f32 - 1.0);
		let (x0, y0) = (x.floor() as u32, y.floor() as u32);
		let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
		let (fx, fy) = (x - x0 as f32, y - y0 as f32);
		let top = self.texel(x0, y0).lerp(self.texel(x1, y0), fx);
		let bottom = self.texel(x0, y1).lerp(self.texel(x1, y1), fx);
		top.lerp(bottom, fy)
	}
}

/// SkyboxOrientation's turn of the skybox: a direction in the world looks along `rotation ·
/// direction` in its images. Rz · Rx · Ry: Sky.SkyboxOrientation "applies rotation **first** around the
/// **Y** axis", environment/skybox "then **X**, and then **Z**", each about the world's axis, so Y spins the
/// sky about a pole that X and Z then tilt ("spin around the **Y** axis (keeping the horizon level), then
/// tilt this axis by setting **X** and **Z**"). Which way a positive angle turns the docs don't say: our
/// own choice is the right-hand rule, as CFrame.Angles turns a part.
pub fn sky_rotation(orientation_degrees: Vec3) -> glam::Mat3 {
	glam::Mat3::from_euler(glam::EulerRot::ZXY, orientation_degrees.z.to_radians(), orientation_degrees.x.to_radians(), orientation_degrees.y.to_radians()).transpose()
}

/// Builds the sky cube from the six Roblox skybox images (Bk, Dn, Ft, Lf, Rt, Up).
pub fn sky_cube(images: &[SkyFace; 6], size: u32, orientation_degrees: Vec3) -> CubeImage {
	let rotation = sky_rotation(orientation_degrees);
	cube_from(size, |_, _, direction| {
		let (image, u, v) = roblox_sky_direction(rotation * direction);
		images[image].sample(u, v)
	})
}

/// A cube of `size` texels a face from each texel's face, index on it and direction, the texels in
/// parallel.
fn cube_from(size: u32, texel: impl Fn(usize, usize, Vec3) -> Vec3 + Sync) -> CubeImage {
	let faces: Vec<Vec<Vec3>> = (0..6)
		.map(|face| {
			(0..size * size)
				.into_par_iter()
				.map(|index| {
					let (x, y) = (index % size, index / size);
					texel(face, index as usize, cube_direction(face, (x as f32 + 0.5) / size as f32, (y as f32 + 0.5) / size as f32))
				})
				.collect()
		})
		.collect();
	CubeImage { size, faces: faces.try_into().unwrap_or_else(|_| unreachable!()) }
}

/// A plain sky's radiance at a direction's `height` (its y, 1 straight up): from `horizon` to `zenith` above it and to `ground`
/// below it.
pub fn gradient(height: f32, zenith: Vec3, horizon: Vec3, ground: Vec3) -> Vec3 {
	if height >= 0.0 { horizon.lerp(zenith, height.powf(0.6)) } else { horizon.lerp(ground, (-height).powf(0.4)) }
}

/// A plain sky for when no skybox images are available: a vertical gradient.
pub fn gradient_cube(size: u32, zenith: Vec3, horizon: Vec3, ground: Vec3) -> CubeImage {
	let faces: Vec<Vec<Vec3>> = (0..6)
		.map(|face| {
			let mut pixels = Vec::with_capacity((size * size) as usize);
			for y in 0..size {
				for x in 0..size {
					let direction = cube_direction(face, (x as f32 + 0.5) / size as f32, (y as f32 + 0.5) / size as f32);
					pixels.push(gradient(direction.y, zenith, horizon, ground));
				}
			}
			pixels
		})
		.collect();
	CubeImage { size, faces: faces.try_into().unwrap_or_else(|_| unreachable!()) }
}

impl CubeImage {
	pub fn sample(&self, direction: Vec3) -> Vec3 {
		let (face, s, t) = cube_lookup(direction);
		let size = self.size;
		let x = ((s * size as f32) as u32).min(size - 1);
		let y = ((t * size as f32) as u32).min(size - 1);
		self.faces[face][(y * size + x) as usize]
	}

	/// Bilinear lookup that continues across face edges (a texel beyond an edge is the neighbouring
	/// face's texel in that direction), like a GPU's seamless cube filtering.
	pub fn sample_bilinear(&self, direction: Vec3) -> Vec3 {
		let (face, s, t) = cube_lookup(direction);
		let size = self.size as f32;
		let (x, y) = (s * size - 0.5, t * size - 0.5);
		let (x0, y0) = (x.floor(), y.floor());
		let (fx, fy) = (x - x0, y - y0);
		let texel = |xi: f32, yi: f32| -> Vec3 {
			if xi >= 0.0 && yi >= 0.0 && xi < size && yi < size {
				self.faces[face][(yi as u32 * self.size + xi as u32) as usize]
			} else {
				self.sample(cube_direction(face, (xi + 0.5) / size, (yi + 0.5) / size))
			}
		};
		let top = texel(x0, y0).lerp(texel(x0 + 1.0, y0), fx);
		let bottom = texel(x0, y0 + 1.0).lerp(texel(x0 + 1.0, y0 + 1.0), fx);
		top.lerp(bottom, fy)
	}

	/// Every texel times the time of day's tint along its direction ([`tint_at`]).
	pub fn tinted(&self, tint: (Vec3, Vec3)) -> CubeImage {
		cube_from(self.size, |face, index, direction| self.faces[face][index] * tint_at(tint, direction))
	}

	/// The sky a surface mirrors under the time of day's tint: where the sky is drawn at T of its daytime light, the one
	/// mirrored has T squared of it, per channel and at the height mirrored (the faint light on top of it is shaders/mesh.wgsl's
	/// MIRROR_GLOW, with what is still unsure). Measured on a white Metal and a black SmoothPlastic ball under
	/// the default sky alone, at 16 pairs of an hour from 17:45 to 6:15 and a latitude, recorded with our own automation tool
	/// (studio-automation, 3d-light/lane-sky-balls-*), against the sky drawn in the same picture: the metal a mean 1.7 of 255 off
	/// on the 11 the rule was chosen on and 2.1 on the five others, where a mirror of the sky as drawn is 77 and 96 off.
	pub fn mirrored(&self, tint: (Vec3, Vec3)) -> CubeImage {
		cube_from(self.size, |face, index, direction| {
			let drawn = tint_at(tint, direction);
			self.faces[face][index] * drawn * drawn
		})
	}

	/// Every texel times the time of day's tint as the sky's light takes it: the colour above the
	/// horizon for every direction above it and the one below for every direction under it, not
	/// blended as the drawn sky ([`tint_at`]; light-night-sky's sky runs, the default skybox lighting a
	/// floor, a wall and tilted tiles by itself at ClockTime 0-22: Studio's light over r-object's with the
	/// drawn sky's blend 0.47-0.85 on the floor at twilight and 1.11-1.53 at midnight, now 0.95-1.08,
	/// midnight's walls 1.05-1.15).
	pub fn tinted_by_halves(&self, (above, below): (Vec3, Vec3)) -> CubeImage {
		cube_from(self.size, |face, index, direction| {
			let shown = if direction.y > 0.0 { above } else { below };
			self.faces[face][index] * shown * shown
		})
	}

	/// Box-filtered half-size cube.
	pub fn downsample(&self) -> CubeImage {
		let size = (self.size / 2).max(1);
		let faces: Vec<Vec<Vec3>> = self
			.faces
			.iter()
			.map(|face| {
				let mut pixels = Vec::with_capacity((size * size) as usize);
				for y in 0..size {
					for x in 0..size {
						let at = |dx: u32, dy: u32| face[((y * 2 + dy).min(self.size - 1) * self.size + (x * 2 + dx).min(self.size - 1)) as usize];
						pixels.push((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25);
					}
				}
				pixels
			})
			.collect();
		CubeImage { size, faces: faces.try_into().unwrap_or_else(|_| unreachable!()) }
	}

	/// The sky light along the six axes, +X, -X, +Y, -Y, +Z, -Z: the clamped-cosine average of the
	/// cube's texels (by solid angle) around each axis, what a surface of albedo 1 facing that way
	/// reflects (irradiance / π; a uniform sky gives its radiance). Studio's sky light is this ambient
	/// cube of the sky box-filtered to 4 x 4 texels a face, blended by the normal's squared
	/// components (shaders/common.wgsl `sky_light`; notes/render.md "Sky").
	pub fn ambient_cube(&self) -> [Vec3; 6] {
		let axes = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
		let mut light = [Vec3::ZERO; 6];
		let mut weights = [0.0f32; 6];
		let size = self.size;
		for face in 0..6 {
			for y in 0..size {
				for x in 0..size {
					let s = (x as f32 + 0.5) / size as f32;
					let t = (y as f32 + 0.5) / size as f32;
					let (sc, tc) = (2.0 * s - 1.0, 2.0 * t - 1.0);
					let weight = 4.0 / ((1.0 + sc * sc + tc * tc).powf(1.5) * (size * size) as f32);
					let direction = cube_direction(face, s, t);
					let color = self.faces[face][(y * size + x) as usize];
					for (index, axis) in axes.iter().enumerate() {
						let cosine = axis.dot(direction).max(0.0) * weight;
						light[index] += color * cosine;
						weights[index] += cosine;
					}
				}
			}
		}
		std::array::from_fn(|index| light[index] / weights[index])
	}
}

fn hammersley(index: u32, count: u32) -> Vec2 {
	Vec2::new(index as f32 / count as f32, index.reverse_bits() as f32 * 2.328_306_4e-10)
}

fn importance_sample_ggx(xi: Vec2, roughness: f32, normal: Vec3) -> Vec3 {
	let (tangent, bitangent) = tangent_frame(normal);
	about(ggx_half(xi, roughness), normal, tangent, bitangent)
}

/// A GGX half vector about +Z.
fn ggx_half(xi: Vec2, roughness: f32) -> Vec3 {
	let a = roughness * roughness;
	let phi = 2.0 * std::f32::consts::PI * xi.x;
	let cos_theta = ((1.0 - xi.y) / (1.0 + (a * a - 1.0) * xi.y)).sqrt();
	let sin_theta = (1.0 - cos_theta * cos_theta).max(0.0).sqrt();
	Vec3::new(sin_theta * phi.cos(), sin_theta * phi.sin(), cos_theta)
}

/// The tangent and bitangent a half vector about +Z is turned about `normal` with.
fn tangent_frame(normal: Vec3) -> (Vec3, Vec3) {
	let up = if normal.z.abs() < 0.999 { Vec3::Z } else { Vec3::X };
	let tangent = up.cross(normal).normalize();
	(tangent, normal.cross(tangent))
}

fn about(h: Vec3, normal: Vec3, tangent: Vec3, bitangent: Vec3) -> Vec3 {
	(tangent * h.x + bitangent * h.y + normal * h.z).normalize()
}

/// The specular mip chain: level 0 is the sky at 128 texels a side, each further level half the size and GGX-filtered
/// (N = V = R) at roughness `i / (levels - 1)` from the level before it, so the blur accumulates down the chain: 6
/// levels, looked up at lod 0.375 + 4.5 · roughness (shaders/mesh.wgsl), explain metal spheres of roughness 0..1 under
/// Studio's sky (ibl-spheres; a quarter of a level less since the levels are kept as they are here). Level 0 is kept as
/// [`stored`] keeps it; every other level is filtered from the half-size mip of the one before, and that mip and the level
/// are kept at [`SKY_LEVEL_SCALE`] of their light.
pub fn prefilter_specular(source: &CubeImage, levels: u32) -> Vec<CubeImage> {
	let [chain] = prefilter_specular_all([source], levels);
	chain
}

/// [`prefilter_specular`] of cubes of one size together: each sample's direction is worked out once
/// for all of them, and every level's rows are filtered in parallel (a clip whose Lighting changes
/// filters a chain, and the haze's, each frame).
pub fn prefilter_specular_all<const N: usize>(sources: [&CubeImage; N], levels: u32) -> [Vec<CubeImage>; N] {
	let kept = |color: Vec3| stored(color * SKY_LEVEL_SCALE) / SKY_LEVEL_SCALE;
	let map = |mut cube: CubeImage, keep: &(dyn Fn(Vec3) -> Vec3 + Sync)| {
		cube.faces.par_iter_mut().flatten().for_each(|texel| *texel = keep(*texel));
		cube
	};
	let mut chains: [Vec<CubeImage>; N] = sources.map(|source| vec![map(source.clone(), &stored)]);
	let samples = 128u32;
	for level in 1..levels as usize {
		let roughness = level as f32 / (levels - 1) as f32;
		let mips: [CubeImage; N] = std::array::from_fn(|index| map(chains[index][level - 1].downsample(), &kept));
		let size = mips.first().map_or(1, |mip| mip.size);
		let halves: Vec<Vec3> = (0..samples).map(|index| ggx_half(hammersley(index, samples), roughness)).collect();
		let rows: Vec<[Vec<Vec3>; N]> = (0..6 * size)
			.into_par_iter()
			.map(|row| {
				let (face, y) = ((row / size) as usize, row % size);
				let mut pixels: [Vec<Vec3>; N] = std::array::from_fn(|_| Vec::with_capacity(size as usize));
				for x in 0..size {
					let normal = cube_direction(face, (x as f32 + 0.5) / size as f32, (y as f32 + 0.5) / size as f32);
					let (tangent, bitangent) = tangent_frame(normal);
					let mut sums = [Vec3::ZERO; N];
					let mut weight = 0.0;
					for &half in &halves {
						let h = about(half, normal, tangent, bitangent);
						let l = 2.0 * normal.dot(h) * h - normal;
						let n_dot_l = normal.dot(l);
						if n_dot_l > 0.0 {
							for (sum, cube) in sums.iter_mut().zip(&mips) {
								*sum += cube.sample_bilinear(l) * n_dot_l;
							}
							weight += n_dot_l;
						}
					}
					for (pixels, sum) in pixels.iter_mut().zip(sums) {
						pixels.push(kept(if weight > 0.0 { sum / weight } else { Vec3::ZERO }));
					}
				}
				pixels
			})
			.collect();
		for (index, chain) in chains.iter_mut().enumerate() {
			let faces: [Vec<Vec3>; 6] = std::array::from_fn(|face| rows[face * size as usize..(face + 1) * size as usize].iter().flat_map(|row| row[index].iter().copied()).collect());
			chain.push(CubeImage { size, faces });
		}
	}
	chains
}

/// The share of their light the mirrored sky's filtered levels are stored at, which moves where an R11G11B10 texel's steps
/// fall. Measured on a SmoothPlastic ball under the default sky (the scene board's recordings, Studio 0.751, quality 21)
/// against the light it mirrors: of 45 ways to keep the chain, the best have level 0 as it is, the rest at 0.66 to 0.74 and
/// each filtered from the stored mip, and need no colour correction on top (0.998). With the rest as they are too, blue
/// comes out 2.6 % too bright. Within 0.66 to 0.74, 0.70 is best for blue on a 2022 Metal floor seen low (0.64 % off, 1.20 % at
/// 0.72) and, held out, on 106 black SmoothPlastic faces of the board (1.07 levels rms against 1.22). Balls of
/// Reflectance 0.5 to 1, which show level 0, fit a scale of 1 (0.99 to 1.08) best.
const SKY_LEVEL_SCALE: f32 = 0.70;

/// What an R11G11B10 float texel keeps of a colour: its mantissas cut to 6 bits (red, green) and 5
/// (blue), rounded towards zero, a mean loss of 0.35 · 2⁻⁶ and 0.35 · 2⁻⁵ (as Studio's bloom levels
/// keep theirs, shaders/bloom.wgsl).
pub fn stored(color: Vec3) -> Vec3 {
	let cut = |value: f32, mask: u32| f32::from_bits(value.max(0.0).to_bits() & mask);
	Vec3::new(cut(color.x, 0xfffe_0000), cut(color.y, 0xfffe_0000), cut(color.z, 0xfffc_0000))
}

/// Split-sum BRDF table (Karis 2013): x = roughness, y = N·V (texel centres) → (scale, bias) of F0. GGX with
/// α = roughness² and the height-correlated Smith visibility (Heitz 2014).
pub fn brdf_lut(size: u32) -> Vec<[f32; 2]> {
	let samples = 512;
	// (a column's texels share their roughness, so its half vectors)
	let halves: Vec<Vec<Vec3>> = (0..size).into_par_iter().map(|x| ggx_halves((x as f32 + 0.5) / size as f32, samples)).collect();
	(0..size * size)
		.into_par_iter()
		.map(|index| split_sum_over(&halves[(index % size) as usize], ((index % size) as f32 + 0.5) / size as f32, ((index / size) as f32 + 0.5) / size as f32))
		.collect()
}

/// A side of [`brdf_table`], in texels
pub const BRDF_TEXELS: u32 = 128;

/// [`brdf_lut`] of [`BRDF_TEXELS`] a side as Rg16Float words, worked out once a process for all its renderers.
pub fn brdf_table() -> &'static [u16] {
	static TABLE: std::sync::OnceLock<Vec<u16>> = std::sync::OnceLock::new();
	if let Some(table) = TABLE.get() {
		return table;
	}
	// (worked out before the cell is asked for: a rayon worker waiting inside its initialiser could take on another
	// renderer's start, which would wait for the cell its own thread is filling)
	let table = brdf_lut(BRDF_TEXELS).iter().flat_map(|[a, b]| [super::half(*a), super::half(*b)]).collect();
	TABLE.get_or_init(|| table)
}

/// The GGX half vectors about +Z that [`split_sum_over`] sums over at a roughness.
fn ggx_halves(roughness: f32, samples: u32) -> Vec<Vec3> {
	(0..samples).map(|sample| importance_sample_ggx(hammersley(sample, samples), roughness, Vec3::Z)).collect()
}

/// One entry of [`brdf_lut`]: (scale, bias) of F0 at a roughness and N·V, over the roughness' half vectors
/// ([`ggx_halves`]).
fn split_sum_over(halves: &[Vec3], roughness: f32, n_dot_v: f32) -> [f32; 2] {
	let v = Vec3::new((1.0 - n_dot_v * n_dot_v).sqrt(), 0.0, n_dot_v);
	let a2 = (roughness * roughness).powi(2);
	let (mut a, mut b) = (0.0f32, 0.0f32);
	for &h in halves {
		let l = 2.0 * v.dot(h) * h - v;
		let n_dot_l = l.z;
		if n_dot_l > 0.0 {
			let n_dot_h = h.z.max(1e-6);
			let v_dot_h = v.dot(h).max(0.0);
			let g = 2.0 * n_dot_v * n_dot_l / (n_dot_l * (n_dot_v * n_dot_v * (1.0 - a2) + a2).sqrt() + n_dot_v * (n_dot_l * n_dot_l * (1.0 - a2) + a2).sqrt());
			let g_vis = g * v_dot_h / (n_dot_h * n_dot_v);
			let fc = (1.0 - v_dot_h).powi(5);
			a += (1.0 - fc) * g_vis;
			b += fc * g_vis;
		}
	}
	[a / halves.len() as f32, b / halves.len() as f32]
}

/// Direction towards the sun for a clock time and latitude, as `Lighting:GetSunDirection()` returns
/// it (fitted to Studio 0.741 samples within 1e-4, notes/sun-samples.txt): the sun circles the Z
/// axis, its circle tilted by `latitude - 23.5` degrees.
// Keep one evaluation path: folding a constant hour's sine at a call site can round
// differently from the same clock time passed to direct_light at run time.
#[inline(never)]
pub fn sun_direction(clock_time: f32, latitude_degrees: f32) -> Vec3 {
	let hour_angle = (clock_time - 12.0) / 24.0 * std::f32::consts::TAU;
	let tilt = (latitude_degrees - 23.5).to_radians();
	Vec3::new(-hour_angle.sin() * tilt.cos(), hour_angle.cos() * tilt.cos(), tilt.sin())
}

/// `Lighting:GetMoonDirection()`: the sun's direction mirrored in X and Y.
pub fn moon_direction(clock_time: f32, latitude_degrees: f32) -> Vec3 {
	moon_from_sun(sun_direction(clock_time, latitude_degrees))
}

fn moon_from_sun(sun: Vec3) -> Vec3 {
	Vec3::new(-sun.x, -sun.y, sun.z)
}

/// How much of the sun's disc shows by its height (the sine of it), as a share of its weight over the sky's √ radiance: all of it
/// above the horizon, none from 5.7 degrees under it, whatever the hour (our own automation tool's Studio recordings of the discs
/// over a black sky, studio-automation studio-greys 3d-light/lane-discs-south: within 0.24 levels of 255 on the scenes fitted,
/// 0.18 on those held out).
pub fn sun_disc(height: f32) -> f32 {
	(1.0 + 10.0 * height).clamp(0.0, 1.0)
}

/// What dims the moon's disc at EnvironmentDiffuseScale 0, by ClockTime ([`moon_disc`]): read back from the disc over a black sky
/// at two latitudes (studio-automation studio-greys 3d-light/lane-discs-south-43 and -90). The path from 5:00 to 5:30 rests on
/// one reading at 5:15.
const MOON_DIMMED: [(f32, f32); 9] = [
	(0.0, 0.0),
	(5.0, 0.071),
	(5.5, 0.15),
	(6.0, 0.15),
	(6.5, 1.0),
	(17.5, 1.0),
	(18.0, 0.2),
	(18.333, 0.0),
	(24.0, 0.0),
];

/// How much of the moon's disc shows, as a share of its weight over the sky's √ radiance: 1.1 less the green of the hour's tint
/// above the horizon ([`SKY_TINT`], 1 by day), at most all of it; so 0.9 at midnight and 0.1 by day. That is at
/// EnvironmentDiffuseScale 1; at 0 [`MOON_DIMMED`] stands in the tint's place, and between them the two are mixed in proportion.
/// It goes by the clock alone, not by the moon's height or the latitude, and the moon is drawn under the horizon too. Recorded in
/// one session of our own automation tool (a Roblox 0.751 client, studio-automation ro-sky-1224/takeA) from 12:00 to 23:30 at
/// EnvironmentDiffuseScale 1, 0.5 and 0: within 0.005 of it from 22:00, where the sky behind is dark, and within 0.045 at the
/// other hours, where the disc was read over a brighter sky. A second session over a black sky, recorded after the rule was
/// written (ro-sky-1224/takeC, 18 hours at 1 and 0), is within 0.0025 of it everywhere.
pub fn moon_disc(clock_time: f32, diffuse_scale: f32) -> f32 {
	let clock = clock_time.rem_euclid(24.0);
	let tint = tint_rows(&SKY_TINT, clock).0.y;
	let unscaled = table(&MOON_DIMMED, clock);
	(1.1 - (unscaled + (tint - unscaled) * diffuse_scale.clamp(0.0, 1.0))).min(1.0)
}

/// The one directional light Lighting gives: where it comes from and its strength per channel as a
/// share of Brightness (a white surface facing it reaches this · Brightness, tinted by
/// ColorShift_Top).
#[derive(Clone, Copy, Debug)]
pub struct DirectLight {
	pub direction: Vec3,
	pub strength: Vec3,
}

/// The sun's strength per channel by ClockTime from 5.25 to 18.75, whether it is up or not yet: it
/// comes up within half an hour of sunrise, yellow first (blue from 6.15 to 6.5), and goes down within
/// half an hour before sunset, by the time, not the sun's height (light-night-sky, light-night-terms,
/// light-night-twilight: a white wall facing -Z over the noon sun's, every 0.05 hours; 6.25 at
/// latitudes 0, 30 and 60 alike, the sun 3.0-3.7 degrees up); below the horizon it still lights what
/// faces it, little.
const SUN_STRENGTH: [(f32, [f32; 3]); 31] = [
	(5.25, [0.008, 0.008, 0.008]),
	(5.4, [0.007, 0.007, 0.007]),
	(5.5, [0.005, 0.005, 0.005]),
	(5.75, [0.002, 0.002, 0.002]),
	(6.0, [0.0, 0.0, 0.0]),
	(6.05, [0.105, 0.105, 0.0]),
	(6.1, [0.41, 0.41, 0.0]),
	(6.15, [0.663, 0.663, 0.005]),
	(6.2, [0.707, 0.707, 0.042]),
	(6.25, [0.752, 0.752, 0.113]),
	(6.3, [0.801, 0.801, 0.221]),
	(6.35, [0.849, 0.849, 0.364]),
	(6.4, [0.896, 0.896, 0.538]),
	(6.45, [0.953, 0.953, 0.752]),
	(6.5, [1.0, 1.0, 1.0]),
	(17.5, [1.0, 1.0, 1.0]),
	(17.55, [0.688, 0.688, 0.672]),
	(17.6, [0.427, 0.427, 0.409]),
	(17.65, [0.233, 0.233, 0.216]),
	(17.7, [0.097, 0.097, 0.081]),
	(17.75, [0.018, 0.018, 0.011]),
	(17.8, [0.018, 0.014, 0.008]),
	(17.85, [0.018, 0.011, 0.008]),
	(17.9, [0.018, 0.008, 0.007]),
	(17.95, [0.018, 0.007, 0.005]),
	(18.0, [0.018, 0.005, 0.005]),
	(18.25, [0.018, 0.011, 0.011]),
	(18.5, [0.018, 0.018, 0.018]),
	(18.6, [0.020, 0.020, 0.020]),
	(18.7, [0.020, 0.020, 0.020]),
	(18.75, [0.020, 0.020, 0.020]),
];
/// The sun's light by day on a white surface facing it, over Brightness: [`SUN_STRENGTH`] counts in it. Measured on the open sunlit
/// SmoothPlastic floors of 299 scenes of the scene board (Studio 0.751, quality 21; floors in full shadow need none of it, and with
/// it the median scene is within 0.0002 of Studio's light in every colour); 131 scenes from 6.6 to 17.5 o'clock ask for the same
/// share of their sun's light at every hour, and the hinge and motor pins of surfaces/*-front-close, which show the sun alone, for
/// 1.0065 and 1.0047 in red and green.
const SUN_BY_DAY: Vec3 = Vec3::new(1.0075, 1.004, 1.0025);
/// The hours whose sun [`SUN_STRENGTH`] gives; [`SUN_BY_DAY`] counts in them alone.
const SUN_HOURS: std::ops::Range<f32> = 5.25..18.75;
/// What [`direct_light`] raises the sun by at a ClockTime ([`SUN_BY_DAY`], or 1 outside its hours). Terrain Clouds are lit
/// without it: at noon sky/clouds-1-1-clock-12 has 45,000 pixels past the scene board's limit without it and 133,000 with it.
pub fn sun_raise(clock_time: f32) -> Vec3 {
	if SUN_HOURS.contains(&clock_time.rem_euclid(24.0)) { SUN_BY_DAY } else { Vec3::ONE }
}
/// The moon's strength by ClockTime from 19.375 to 4.625 (hours past 19.375; 24 + the morning
/// hours): it follows the time, not the moon's height, the evening a little brighter than the
/// morning (light-night, light-night-twilight: white floors and walls over r-object's; at midnight
/// 0.071-0.073 at latitudes -30, 0, 23.5 and 60, the moon 36 to 90 degrees up).
const MOON_STRENGTH: [(f32, f32); 14] = [
	(19.375, 0.026),
	(19.75, 0.029),
	(20.0, 0.0298),
	(21.0, 0.0383),
	(22.0, 0.0485),
	(23.0, 0.0586),
	(24.0, 0.0714),
	(25.0, 0.0578),
	(26.0, 0.0465),
	(27.0, 0.0351),
	(28.0, 0.0263),
	(28.25, 0.025),
	(28.5, 0.023),
	(28.625, 0.023),
];
/// The sky supplies at least this much of Brightness · EnvironmentDiffuseScale² along the selected
/// direction whenever the sun or moon alone gives less, including the gap between the two curves
/// (light-night-terms, -twilight: a white wall's light with it over without it, 0.206 ± 0.003 from
/// 19.5 to 4.5 and from 5.3 to 6 and 17.75 to 18.7 at the default Lighting, where the sky specular
/// keeps 0.961 of the noon sun's; 0.052-0.068 at EnvironmentDiffuseScale 0.5, 0.206 · 0.25 = 0.052,
/// the moon alone 0.072 at midnight; white, shadowing as the sun, ColorShift_Top tinting it; none of
/// it from Ambient, OutdoorAmbient or EnvironmentSpecularScale).
const NIGHT_SKY_LIGHT: f32 = 0.214;

fn table(points: &[(f32, f32)], at: f32) -> f32 {
	let next = points.iter().position(|&(time, _)| time >= at).unwrap_or(points.len() - 1);
	if next == 0 {
		return points[0].1;
	}
	let ((t0, v0), (t1, v1)) = (points[next - 1], points[next]);
	v0 + (v1 - v0) * ((at - t0) / (t1 - t0).max(1e-6)).clamp(0.0, 1.0)
}

fn table3(points: &[(f32, [f32; 3])], at: f32) -> Vec3 {
	let next = points.iter().position(|&(time, _)| time >= at).unwrap_or(points.len() - 1);
	if next == 0 {
		return Vec3::from(points[0].1);
	}
	let ((t0, v0), (t1, v1)) = (points[next - 1], points[next]);
	Vec3::from(v0).lerp(Vec3::from(v1), ((at - t0) / (t1 - t0).max(1e-6)).clamp(0.0, 1.0))
}

/// Sun height at which the moon takes over the directional light. On a ball and a turned box with no floor
/// (studio-automation light-measure, Studio 0.751.0.7511587), the highlight and the brighter side both followed
/// the sun down to y = -0.2998 at latitude -90 and the moon at -0.3040 at latitude 38.
const SUN_LIGHTS_DOWN_TO: f32 = -0.3;

/// The sun's height selects the light's direction. Its strength follows the clock and EnvironmentDiffuseScale,
/// even where the moon lights the scene by day or the sun lights it at night.
pub fn direct_light(clock_time: f32, latitude_degrees: f32, diffuse_scale: f32) -> DirectLight {
	// A non-finite angle would feed an invalid direction to the shadow maps even when only the sky lights the scene.
	let clock_time = if clock_time.is_finite() { clock_time } else { crate::scene::Environment::default().clock_time };
	let latitude_degrees = if latitude_degrees.is_finite() { latitude_degrees } else { crate::scene::Environment::default().geographic_latitude };
	let hours = clock_time.rem_euclid(24.0);
	let night_sky = Vec3::splat(NIGHT_SKY_LIGHT * diffuse_scale.clamp(0.0, 1.0).powi(2));
	let sun = sun_direction(clock_time, latitude_degrees);
	let direction = if sun.y < SUN_LIGHTS_DOWN_TO { moon_from_sun(sun) } else { sun };
	if SUN_HOURS.contains(&hours) {
		return DirectLight { direction, strength: (table3(&SUN_STRENGTH, hours) * SUN_BY_DAY).max(night_sky) };
	}
	let since = if hours < 12.0 { hours + 24.0 } else { hours };
	if MOON_HOURS.contains(&since) {
		let strength = Vec3::splat(table(&MOON_STRENGTH, since)).max(night_sky) * (1.0 + NIGHT_LIGHT_MORE * night_depth(clock_time));
		return DirectLight { direction, strength };
	}
	// Between the two strength curves the directional part of the sky light still reaches exposed faces.
	// Clouds still read the direction with no direct light. Preserve their previous input in that case.
	let direction = if night_sky == Vec3::ZERO { moon_from_sun(sun) } else { direction };
	DirectLight { direction, strength: night_sky }
}

/// Hours of the moon's strength curve, also used for atmospheric glare (morning hours past 24).
const MOON_HOURS: std::ops::Range<f32> = 19.375..28.625;

/// How deep in the night a ClockTime is, 0 to 1: the moon's strength ([`MOON_STRENGTH`]) from 21 o'clock's up to
/// midnight's, 0 at 21 and 3 o'clock and outside the moon's hours. The night light and the sky light's faces change by it
/// ([`NIGHT_LIGHT_MORE`], [`NIGHT_SKY_SIDE`]).
pub fn night_depth(clock_time: f32) -> f32 {
	let hours = clock_time.rem_euclid(24.0);
	let since = if hours < 12.0 { hours + 24.0 } else { hours };
	if !MOON_HOURS.contains(&since) {
		return 0.0;
	}
	let (from, peak) = (table(&MOON_STRENGTH, 21.0), table(&MOON_STRENGTH, 24.0));
	((table(&MOON_STRENGTH, since) - from) / (peak - from)).clamp(0.0, 1.0)
}

/// Deep in the night the night's light is this much stronger, times [`night_depth`], and the sky lights a face turned sideways
/// [`NIGHT_SKY_SIDE`] times what its picture gives (toward 1 by the depth; a face turned up or down as it is).
/// Recorded with our own automation tool (studio-automation), one scene a session: a white
/// SmoothPlastic wall and floor with no Ambient, at midnight at Brightness 0 to 4 (the wall facing the moon, away from it and
/// side-on), where an upward face read G and B 1-2 of 255 bright and a side face R 1 dark, and the moonlit ones 1-2 dark;
/// the same at 19.5, 21, 22.5, 1.5, 3 and 4.5 o'clock, where the changes help from 22.5 to 1.5 and leave 21 and 3 o'clock
/// best as they were.
const NIGHT_LIGHT_MORE: f32 = 0.025;
pub const NIGHT_SKY_SIDE: [f32; 3] = [1.2, 1.05, 1.0];

/// The sky light's factor at a ClockTime for a face turned sideways ([`NIGHT_SKY_SIDE`]), None when
/// [`night_depth`] is 0.
pub fn night_sky_side(clock_time: f32) -> Option<Vec3> {
	let depth = night_depth(clock_time);
	(depth > 0.0).then(|| Vec3::ONE + (Vec3::from(NIGHT_SKY_SIDE) - Vec3::ONE) * depth)
}

/// A ViewportFrame's light in Lighting's units (notes/render.md "ViewportFrames"): a white surface
/// facing a `LightColor` c reaches VIEWPORT_LIGHT · c², its `Ambient` a gives the flat ambient
/// VIEWPORT_AMBIENT · a² (about half Lighting.Ambient's 1.98 · a²), and the light travels along
/// `LightDirection`. Fitted to a game's character card images (Studio captures of the cards'
/// ViewportFrames, shown as √min(1, x) per channel): over the 57 best-aligned cards the ambient's
/// share 1.034 and the light's 1.001 by medians, one factor of 1.03 for both as good; with the light
/// coming from `LightDirection` instead its share fits -0.34. `R_OBJECT_TUNE_VIEWPORT="light,ambient,
/// towards[,neon]"` overrides them for fits (towards -1: the light comes from `LightDirection`). A Roblox
/// client's frames put the light alone at 1.01 (0.747 at level 21, fixtures/screen-guis.luau "vp-metal" and
/// "vp-studs": white Plastic and SmoothPlastic faces lit by it alone 196-197 of 255, 198 at 1.03; coloured
/// Plastic under it and an Ambient of 100 0.986 of r-object's at 1.03, in squared values; the studs' frames within 2
/// of 255 after a blur 96.8 / 91.0 -> 99.5 / 98.7 %).
const VIEWPORT_LIGHT: f32 = 1.01;
const VIEWPORT_AMBIENT: f32 = 1.03;
const VIEWPORT_TOWARDS: f32 = 1.0;
/// Neon in a ViewportFrame as a share of its emission in Lighting's world (`NEON_EMISSION`; Roblox
/// draws Neon "at the lowest quality" there), beside the light every surface there shows,
/// [`VIEWPORT_FLOOR`]: the cards with Neon fit about half (one card's shiny card: its 39,556 Neon
/// pixels a mean 2.0 of 255 off at 0.5, 15.8 at 1); a Roblox client (0.747 and 0.748 at level 21,
/// fixtures/screen-guis.luau "vp-neon-ladder": greys 0.2-0.5 and six colours, lit by the frame's light
/// or not alike) fits 0.515, its channels below white a mean 0.6 of 255 off (2.3 at 0.5); with the floor
/// (0.747, "vp-neon-ladder" and "vp-neon-zero": channels at 0 to 0.3 beside others from 0 to 1, two
/// sessions to the pixel) r-object's 156 channels below white are a mean 0.29 off, all within 1 (0.505 and
/// 0.51: 0.85 and 0.34 under; without the floor a channel at 0 read 0 where the client reads 5-6).
const VIEWPORT_NEON: f32 = 0.515;
/// What every surface in a ViewportFrame's world shows at least of its flat ambient, whatever its colour, and
/// Neon beside its emission, in Lighting's units (a Roblox client, 0.747 at level 21, fixtures/screen-guis.luau
/// "vp-floor": SmoothPlastic, Plastic, Metal and Neon of greys 0 to 0.3 read 5-6 of 255 with the frame's light off
/// and no Ambient, the frame's background 0 or as coloured; under an Ambient of 200 the greys 0, 0.02, 0.05 and
/// 0.1 read 6, 6, 10.2 and 20 where r-object drew 0, 4, 10 and 20: the larger of the two, not their sum; under the
/// light alone they gain it, 15 -> 16, 24 -> 24.7 against 16 and 24).
const VIEWPORT_FLOOR: f32 = 0.00056;

fn viewport_tune() -> [f32; 4] {
	static TUNE: std::sync::OnceLock<[f32; 4]> = std::sync::OnceLock::new();
	*TUNE.get_or_init(|| {
		let mut tuned = [VIEWPORT_LIGHT, VIEWPORT_AMBIENT, VIEWPORT_TOWARDS, VIEWPORT_NEON];
		if let Ok(text) = std::env::var("R_OBJECT_TUNE_VIEWPORT") {
			for (slot, value) in tuned.iter_mut().zip(text.split(',').filter_map(|part| part.trim().parse::<f32>().ok())) {
				*slot = value;
			}
		}
		tuned
	})
}

/// A ViewportFrame's directional light: towards where its light comes from, and its strength per
/// channel as a share of a Brightness-1 sun's.
pub fn viewport_light(lighting: &crate::scene::environment::ViewportLighting) -> DirectLight {
	let [light, _, towards, _] = viewport_tune();
	let travels = lighting.light_direction.try_normalize().unwrap_or(Vec3::NEG_Y);
	DirectLight { direction: -travels * towards.signum(), strength: lighting.light_color * lighting.light_color * light }
}

/// A ViewportFrame's flat ambient (the shader's `Frame.ambient`).
pub fn viewport_ambient(lighting: &crate::scene::environment::ViewportLighting) -> Vec3 {
	lighting.ambient * lighting.ambient * viewport_tune()[1]
}

/// Neon's emission in a ViewportFrame, as a share of what it emits in Lighting's world.
pub fn viewport_neon() -> f32 {
	viewport_tune()[3]
}

/// The light every surface in a ViewportFrame's world shows at least ([`VIEWPORT_FLOOR`]).
pub fn viewport_floor() -> f32 {
	VIEWPORT_FLOOR
}

/// Where the Atmosphere's glare sits and how bright it is as a share of the day's, per channel, at a
/// ClockTime and latitude: about the sun, at the sun's strength by the hour ([`SUN_STRENGTH`]) but
/// never below [`GLARE_NIGHT`], and about the moon at [`GLARE_NIGHT`] in the moon's hours
/// (atmosphere-sky, atmosphere-night-glare: a dark skybox under haze, Decay (1, 0.5, 0); the red,
/// even, reads the sun's table to 0.003 at 17.6, 6.1, 6.25 and 6.4; the glare about the moon from
/// 19.5 to 4.5, about the sun below the horizon at 4.75-5.5 and 18-19.25, at latitudes 0 and 45).
pub fn glare_light(clock_time: f32, latitude_degrees: f32) -> (Vec3, Vec3) {
	let hours = clock_time.rem_euclid(24.0);
	let night = Vec3::splat(GLARE_NIGHT);
	let since = if hours < 12.0 { hours + 24.0 } else { hours };
	if MOON_HOURS.contains(&since) {
		return (moon_direction(clock_time, latitude_degrees), night);
	}
	let strength = if SUN_HOURS.contains(&hours) { table3(&SUN_STRENGTH, hours) } else { Vec3::ZERO };
	(sun_direction(clock_time, latitude_degrees), strength.max(night))
}

/// Studio tints the skybox by the time of day, from a colour above to one below the horizon (sky-time,
/// sky-night, sky-elements dim: a white skybox per channel; a ball lit by the sky alone follows it):
/// none from 6.5 to 17.5, orange at dawn and dusk, purple near the horizon early in the night.
/// (ClockTime, above, below) as display (√) multipliers, linear between, round the clock
/// ([`tint_at`] blends them). From 17.5 to 19 o'clock
/// our own automation tool's frames decide it (studio-automation sim-53d9d2c, the scene board's scenes of those hours
/// that show a plain sky): straight lines through 18.0, 18.333 and 19.0, fitted on 40 scenes and checked on 19 others,
/// picked by their keys before any was looked at. What is left of the sky's mean error, about 0.2 levels of 255 a
/// channel, is there at 17.5 too, where nothing is tinted. At 19.0 Studio is still half a level brighter looking up
/// (sun/clock-19-sky). The night and the dawn are the same
/// recordings', from 19.0 to 6.5: straight lines through the hours below, fitted to the scenes' plain sky over
/// r-object's own untinted sky from the same camera. The sky's mean error a channel is 0.27 levels of 255 by night (72
/// scenes, 21 to 4.1 o'clock), 0.40 in the evening (20, to 21) and 0.39 at dawn (18, from 5). No recording shows
/// a plain sky between 19.9 and 21 or between 4.1 and 5 o'clock: there the lines are a guess, and the points at 4 and 5
/// rest on one scene each.
const SKY_TINT: [(f32, [f32; 3], [f32; 3]); 14] = [
	(0.0, [0.2, 0.203, 0.202], [0.102, 0.101, 0.102]),
	(3.0, [0.123, 0.124, 0.124], [0.2, 0.199, 0.199]),
	(4.0, [0.093, 0.098, 0.098], [0.212, 0.208, 0.275]),
	(5.0, [0.16, 0.162, 0.194], [0.338, 0.271, 0.295]),
	(5.5, [0.299, 0.249, 0.106], [0.399, 0.3, 0.298]),
	(6.0, [0.302, 0.252, 0.108], [0.3, 0.2, 0.297]),
	(6.5, [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]),
	(17.5, [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]),
	(18.0, [0.5, 0.3, 0.15], [0.4, 0.3, 0.2]),
	(18.333, [0.1, 0.1, 0.1], [0.3, 0.2, 0.3]),
	(19.0, [0.1, 0.1, 0.1], [0.3, 0.2, 0.3]),
	(20.0, [0.124, 0.129, 0.124], [0.301, 0.201, 0.299]),
	(21.0, [0.142, 0.147, 0.147], [0.203, 0.199, 0.199]),
	(24.0, [0.2, 0.203, 0.202], [0.102, 0.101, 0.102]),
];

/// The tint of the sky as surfaces take it, its light on them and what distant surfaces fade into, by ClockTime. Fitted to
/// our own automation tool's recordings (studio-automation sim-53d9d2c, the scene board's scenes from 17:30 to 6:30): for
/// 106 of them, how much sky light an upward face needs for the recording's mean over the tiles it lights, and how much a
/// side face needs; a side face takes both halves of the sky alike, 0.94, 0.91 and 0.93 (red, green, blue) of the light
/// above the horizon per unit of the light below it. 52 more were held out, picked by a seeded draw before any was looked
/// at. The rows at 17:30 to 17:52, 6:15 to 6:30 and midnight are kept as they were; the others were added one at a time,
/// each only where leaving a clock's scenes out of the fit showed it lowers their miss by 3 % or more, which gave the six at
/// 18:00, 18:18, 23:00, 4:30, 5:30 and 6:00.
/// Unsure: blue is too flat from 4:30 to 5:30, too dark around 5:00 (by 2.5 of 255 in atmosphere/fuzz-00 at 5:04, held
/// out, and 1.9 in particles/fuzz-12 at 5:06): only one fitting scene is near, so no row was added there. The 18:00 row is
/// pulled up by the scenes at 17:54, as no fitting scene shows lit ground at 18:00 (the technology scenes were left out:
/// most of their pixels miss for another reason), and sun/clock-18-sky, held out, is 1.7 of 255 too red with it. These
/// three draw more past the rule than before, and the board's atmosphere scenes 0.8 % more. Below the horizon only side
/// faces measure the light, as upward faces don't take it.
const SURFACE_TINT: [(f32, [f32; 3], [f32; 3]); 15] = [
	(0.0, [0.202, 0.202, 0.202], [0.096, 0.096, 0.096]),
	(4.5, [0.193, 0.155, 0.139], [0.267, 0.261, 0.272]),
	(5.5, [0.327, 0.258, 0.143], [0.414, 0.313, 0.294]),
	(6.0, [0.334, 0.273, 0.137], [0.336, 0.221, 0.302]),
	(6.25, [0.649, 0.624, 0.549], [0.649, 0.598, 0.647]),
	(6.375, [0.830, 0.816, 0.774], [0.830, 0.802, 0.829]),
	(6.5, [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]),
	(17.5, [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]),
	(17.625, [0.879, 0.830, 0.786], [0.851, 0.830, 0.802]),
	(17.75, [0.751, 0.649, 0.571], [0.700, 0.649, 0.598]),
	(17.875, [0.627, 0.473, 0.358], [0.547, 0.473, 0.398]),
	(18.0, [0.590, 0.328, 0.190], [0.393, 0.354, 0.212]),
	(18.3, [0.161, 0.143, 0.125], [0.325, 0.213, 0.304]),
	(23.0, [0.241, 0.212, 0.205], [0.152, 0.171, 0.200]),
	(24.0, [0.202, 0.202, 0.202], [0.096, 0.096, 0.096]),
];

/// How much of the night's sky, drawn and as light, is the sky's light itself, by ClockTime: all of
/// it from 20.75 to 3.25, none from 4 to 20 (light-night-sky, -sky2: at EnvironmentDiffuseScale 0 the
/// default sky is black at 21-3 o'clock and as it is at 4-6 and 18-20; 2-5 of 255 at 3.5 and 20.5).
const NIGHT_SKY_SHARE: [(f32, f32); 6] = [(3.25, 1.0), (3.5, 0.9), (4.0, 0.0), (20.0, 0.0), (20.5, 0.9), (20.75, 1.0)];

/// The skybox's display tint above and below the horizon at a ClockTime ([`SKY_TINT`]) under
/// EnvironmentDiffuseScale `diffuse_scale`: the night's own sky light scales with its square, as the
/// moon's does (light-night-sky2: the sky's light on a white wall at midnight 0.10-0.18 of itself at
/// 0.5, the scale and the square together; the sky drawn 1-2 of 255 where it shows 3-9); None by day.
pub fn sky_tint(clock_time: f32, diffuse_scale: f32) -> Option<(Vec3, Vec3)> {
	tint_in(&SKY_TINT, clock_time, diffuse_scale)
}

/// [`sky_tint`] for the sky's light on surfaces and what distant ones fade into ([`SURFACE_TINT`]); what they mirror follows
/// the sky drawn ([`CubeImage::mirrored`]).
pub fn surface_tint(clock_time: f32, diffuse_scale: f32) -> Option<(Vec3, Vec3)> {
	tint_in(&SURFACE_TINT, clock_time, diffuse_scale)
}

fn tint_in(rows: &[(f32, [f32; 3], [f32; 3])], clock_time: f32, diffuse_scale: f32) -> Option<(Vec3, Vec3)> {
	let clock = clock_time.rem_euclid(24.0);
	if (6.5..=17.5).contains(&clock) {
		return None;
	}
	let share = if (3.25..20.75).contains(&clock) { table(&NIGHT_SKY_SHARE, clock) } else { 1.0 };
	let scale = (1.0 - share * (1.0 - diffuse_scale.clamp(0.0, 1.0).powi(2))).sqrt();
	let (above, below) = tint_rows(rows, clock);
	Some((above * scale, below * scale))
}

/// The tint above and below the horizon at an hour from 0 to 24, on straight lines between the rows.
fn tint_rows(rows: &[(f32, [f32; 3], [f32; 3])], clock: f32) -> (Vec3, Vec3) {
	let next = rows.iter().position(|row| row.0 >= clock).unwrap_or(rows.len() - 1).max(1);
	let ((c0, a0, b0), (c1, a1, b1)) = (rows[next - 1], rows[next]);
	let t = ((clock - c0) / (c1 - c0)).clamp(0.0, 1.0);
	(Vec3::from(a0).lerp(Vec3::from(a1), t), Vec3::from(b0).lerp(Vec3::from(b1), t))
}

/// The most stars a Sky draws: StarCount above it draws as many as this (the Roblox client 0.747, a dark
/// skybox at midnight seen straight up: 5,000, 6,000 and 10,000 drew the same 1,173 and 1,197 stars in two
/// sessions, 4,000 drew 936 and 983).
pub const STARS_MAX: i32 = 5000;

/// The hours between which a Sky draws no stars, at any latitude. In the scene board's scenes (a 0.751 client, two takes each)
/// there are stars until 6.30 and from 17.66 o'clock and none at 6.50, 7 and 17.50; none at 8 o'clock at latitude -90 with the
/// sun 11.5 degrees under the horizon, nor at 6.71 at -40.1; but some at 19.73 at -86.9 with the sun 8.8 degrees up. The middle
/// of what those leave open.
const STAR_DAY: (f32, f32) = (6.42, 17.58);
/// The sun's height (the sine of its angle over the horizon) from which the stars there are then are twilight's, fewer and
/// dimmer (shaders/sky.wgsl STAR_TWILIGHT), and not the night's. It goes by the sun and not by the clock: every such scene with
/// the sun from 7.1 degrees under the horizon up has twilight's, at 5.5 to 6 and 18 to 18.5 o'clock at the default latitude and
/// at 19.68 at -55.9, and every one with it 12.8 degrees under or lower the night's, as strong at any hour. Between the two it
/// is the sun's height at 18.835 o'clock at the default latitude, not recorded again yet.
const STAR_NIGHT: f32 = -0.206;

/// What the stars keep at EnvironmentDiffuseScale 0, linear up to all of them at 1 (the upper quartile
/// and decile of their light against the same at 1: midnight 0.875, 0.917, 0.942, 0.985 at 0, 0.25,
/// 0.5, 0.75; 20 and 3 o'clock 0.91 and 0.90 at 0; 18.5 0.87).
const STAR_DIFFUSE: f32 = 0.89;

/// The stars at a ClockTime, GeographicLatitude and EnvironmentDiffuseScale: their light as a share of what it is at
/// EnvironmentDiffuseScale 1 ([`STAR_DIFFUSE`]; 0: none are drawn), which the sky pass scales each star by (shaders/sky.wgsl
/// `stars`, [`STAR_DAY`]), and whether they are twilight's ([`STAR_NIGHT`]). ExposureCompensation scales them as it does the sky.
pub fn star_light(clock_time: f32, latitude: f32, diffuse_scale: f32) -> (f32, bool) {
	if (STAR_DAY.0..STAR_DAY.1).contains(&clock_time.rem_euclid(24.0)) {
		return (0.0, false);
	}
	(STAR_DIFFUSE + (1.0 - STAR_DIFFUSE) * diffuse_scale.clamp(0.0, 1.0), sun_direction(clock_time, latitude).y >= STAR_NIGHT)
}

/// The radiance tint along `direction`: the display tints above and below the horizon blend linearly
/// on the sky's cube, by saturate(0.75 (1 - y / max(|x|, |z|))): all "above" from the side faces' top
/// edge, all "below" a third of the way down them (sky-elements dim: the share in √ space follows
/// the cube's coordinate within 0.015 sd, against 0.03 for the elevation's sine or tangent).
pub fn tint_at((above, below): (Vec3, Vec3), direction: Vec3) -> Vec3 {
	let side = direction.x.abs().max(direction.z.abs());
	let blend = if side > 0.0 {
		(0.75 * (1.0 - direction.y / side)).clamp(0.0, 1.0)
	} else if direction.y > 0.0 {
		0.0
	} else {
		1.0
	};
	let shown = above.lerp(below, blend);
	shown * shown
}

/// How much of the skybox Studio's Atmosphere haze hides by elevation e (atmosphere-haze: a white
/// skybox through an orange Color, the blue channel keeps the skybox's share alone): the share
/// left is exp(-τ0 · (sin(e) + [`HAZE_HORIZON`])^-b) above the horizon, none below it. Fitted per Haze
/// within 0.0044 rms up to Haze 2 (a step of those captures there is 0.012) and 0.0002 from 3;
/// (Haze, τ0, b), interpolated linearly between. Up to Haze 2 only the exponent grows, 2 % hidden at
/// the zenith; from 2 to 3 the haze thickens (τ0 to 1.02) and above 3 it climbs up the sky, leaving a
/// hole of 36 % skybox straight up.
///
/// Nothing but the haze hides the sky: with a floor of 0.992 up to Haze 2 and of 0.84 from 3 in the offset's place every
/// Haze fitted worse (rms 0.0060 for 0.0036 at 0.05, 0.0018 for 0.0002 at 10), and the recorded Atmosphere case Color red (Haze 2; its green and blue show the skybox's share alone) had
/// 0.934 of the skybox left 27 degrees up, 0.133 at 3 and 0.029 at 2 where that gave 0.921, 0.124 and 0.021; now 0.930, 0.132
/// and 0.027. The glare, which follows the haze's square, says the same ([`AtmosphereSky::sky`]).
const HAZE_PROFILE: [(f32, f32, f32); 22] = [
	(0.05, 0.0233, 0.61),
	(0.1, 0.0228, 0.642),
	(0.25, 0.022, 0.729),
	(0.5, 0.021, 0.869),
	(0.75, 0.0206, 1.001),
	(1.0, 0.0201, 1.132),
	(1.5, 0.0207, 1.365),
	(2.0, 0.0208, 1.602),
	(2.05, 0.0737, 1.616),
	(2.1, 0.1251, 1.644),
	(2.15, 0.1764, 1.668),
	(2.2, 0.2271, 1.693),
	(2.4, 0.4286, 1.797),
	(2.6, 0.6325, 1.891),
	(2.8, 0.8327, 1.999),
	(3.0, 1.0154, 2.098),
	(3.5, 1.0168, 2.347),
	(4.0, 1.0178, 2.597),
	(5.0, 1.0202, 3.096),
	(6.0, 1.0232, 3.591),
	(8.0, 1.0283, 4.586),
	(10.0, 1.0332, 5.582),
];

/// What the haze profile adds to the sine of the elevation: the haze ends a little below the horizon.
const HAZE_HORIZON: f32 = 0.005;

/// The haze light: Studio lights the haze with the sky light's ambient cube of the skybox (a white
/// skybox's haze is 1.024 x its radiance; one-image skies blend by n² like the sky light,
/// atmosphere-sky face0..5), here relative to the cube [`CubeImage::ambient_cube`] returns.
const HAZE_LIGHT_SCALE: f32 = 1.024;

/// The glare: 0.975 · Brightness · Glare (atmosphere-glare: linear in both, the same at every sun
/// height while the sun is up), about the sun in a lobe ((1 + cos θ) / 2)^n per channel whose
/// exponent n follows that channel's Decay ([`glare_exponent`]: Decay 1 fills the sky evenly, Decay
/// 0 narrows it to about 40 degrees; Color plays no part); dimmer by night ([`glare_light`]).
const GLARE_SCALE: f32 = 0.975;
/// The night's glare as a share of the day's (atmosphere-sky at 0, 18 and 19 o'clock, the haze's own
/// light the skybox's untinted: the even red reads 0.221; atmosphere-night-glare: so from 17.75 to
/// 6.25 wherever the sun's table gives less, green and blue alike at 19.25 and 4.75-5.5; just after
/// sunset, 17.75-17.9, Studio's blue reads 0.256, the Roblox client 0.747's no more than its red).
const GLARE_NIGHT: f32 = 0.221;

/// ColorShift_Top tints the glare keeping its channels' sum: 1 + k (s² - mean(s²)) per channel, k =
/// 1.73 (1 - 0.47 EnvironmentDiffuseScale) (atmosphere-shift: Haze 10, Glare 1, no sky light, the
/// haze's own light taken off: a dusk place's pink (1, 0.525, 0.675) gives 1.739 / 0.479 / 0.791 of the
/// untinted glare, red 2.164 / 0.423 / 0.428, white the same as black, at every ClockTime and
/// exposure; lobby-sky tint-black-*: 0.765 and 0.53 of that at EnvironmentDiffuseScale 0.5 and 1,
/// nothing from Ambient, OutdoorAmbient or EnvironmentSpecularScale).
const GLARE_SHIFT: f32 = 1.73;
const GLARE_SHIFT_DIFFUSE: f32 = 0.47;

/// The glare's tint under ColorShift_Top `shift` and EnvironmentDiffuseScale `diffuse_scale`. The
/// sun's light has a rule of its own ([`sun_tint`]), the same at EnvironmentDiffuseScale 0 under a
/// white sun.
pub fn glare_tint(shift: Vec3, diffuse_scale: f32) -> Vec3 {
	let squared = shift * shift;
	let strength = GLARE_SHIFT * (1.0 - GLARE_SHIFT_DIFFUSE * diffuse_scale.max(0.0));
	(Vec3::ONE + strength * (squared - Vec3::splat(squared.element_sum() / 3.0))).max(Vec3::ZERO)
}

/// The directional light's strength per channel (`strength`, [`direct_light`]'s) under ColorShift_Top
/// `shift` and EnvironmentDiffuseScale `diffuse_scale`, linear in the scale between two tints (u =
/// shift², D = u - mean(u), r the strength's root mean square):
/// at 0 strength + 1.73 r D, the glare's shift added in proportion to the light's brightness, not its
/// colour; at 1 strength (1 - 0.955 |D|) + 1.69 r |D| u, the light's own colour kept by how grey the
/// shift is and the shift's colour laid on by how far from grey it is (shift-diffuse: 19 shifts,
/// primaries, mixes, half tones and greys, at EnvironmentDiffuseScale 0-1 in quarters at noon and 0
/// and 1 at 6.3; dawn-tint at 6.1-6.5 and 17.6-17.7: mean error 0.5 % of the light against 10 % for
/// the glare's rule, which kept the light's colour and turned a red shift's green and blue to 0.69 at
/// 1 where Studio shows 0.22, and a blue shift at dawn to 0.36 of the yellow sun's blue for 0.91).
pub fn sun_tint(strength: Vec3, shift: Vec3, diffuse_scale: f32) -> Vec3 {
	let mix = diffuse_scale.clamp(0.0, 1.0);
	let squared = shift * shift;
	let deviation = squared - Vec3::splat(squared.element_sum() / 3.0);
	let spread = deviation.length();
	let brightness = (strength.length_squared() / 3.0).sqrt();
	let none = strength + SUN_SHIFT * brightness * deviation;
	let full = strength * (1.0 - SUN_SHIFT_KEEP * spread) + SUN_SHIFT_FULL * brightness * spread * squared;
	none.lerp(full, mix).max(Vec3::ZERO)
}

/// [`sun_tint`]'s figures: the shift's weight at EnvironmentDiffuseScale 0, and at 1 the light's own
/// colour's loss and the shift colour's weight by the shift's distance from grey.
const SUN_SHIFT: f32 = 1.73;
const SUN_SHIFT_KEEP: f32 = 0.955;
const SUN_SHIFT_FULL: f32 = 1.69;

/// [`AtmosphereSky`] as the sky pass reads it: haze (τ0, b, floor, 1 when on), the haze colour, the
/// light along +X, -X, +Y, -Y, +Z, -Z, the glare, its exponents, the sun's direction.
#[derive(Clone, Copy, Debug, Default)]
pub struct AtmosphereParams {
	pub haze: [f32; 4],
	pub color: [f32; 4],
	pub light: [[f32; 4]; 6],
	pub glare: [f32; 4],
	pub decay: [f32; 4],
	pub sun: [f32; 4],
}

/// The Atmosphere's sky: what Studio draws behind everything, and what its reflections and the
/// light distant objects fade into are made from (atmosphere-light: the sky specular changes with
/// the haze, the sky diffuse does not).
#[derive(Clone, Copy, Debug)]
pub struct AtmosphereSky {
	/// The haze profile (τ0, b) for the Haze; None without haze
	haze: Option<(f32, f32)>,
	/// Color², the haze's tint of the sky light
	color: Vec3,
	/// The skybox's ambient cube times the haze light scale: +X, -X, +Y, -Y, +Z, -Z
	light: [Vec3; 6],
	/// The glare's radiance at its peak, per channel
	glare: Vec3,
	/// The glare lobe's exponent per channel (from Decay)
	decay: Vec3,
	sun: Vec3,
}

impl AtmosphereSky {
	/// `light` is the skybox's ambient cube ([`CubeImage::ambient_cube`]), `glare` [`glare_light`]'s
	/// direction and share, `brightness` Lighting.Brightness and `glare_tint` [`glare_tint`]'s.
	pub fn new(atmosphere: &crate::scene::environment::Atmosphere, light: [Vec3; 6], (towards, share): (Vec3, Vec3), brightness: f32, glare_tint: Vec3) -> Self {
		let haze = (atmosphere.haze > 0.0).then(|| haze_profile(atmosphere.haze));
		Self {
			haze,
			color: atmosphere.color * atmosphere.color,
			light: light.map(|value| value * HAZE_LIGHT_SCALE),
			glare: glare_tint * share * (GLARE_SCALE * brightness.max(0.0) * atmosphere.glare.max(0.0)),
			decay: atmosphere.decay.map(glare_exponent),
			sun: towards,
		}
	}

	/// What the haze of `drawn`, the same Atmosphere under another sky light, shows over this one's
	/// per cube face (+X, -X, +Y, -Y, +Z, -Z), the haze's share along a direction still to apply
	/// ([`Self::haze_cube`]).
	pub fn light_over(&self, drawn: &AtmosphereSky) -> [Vec3; 6] {
		std::array::from_fn(|face| self.color * (drawn.light[face] - self.light[face]))
	}

	/// The haze's share of the sky ([`Self::haze`]) per direction, in every channel.
	pub fn haze_cube(&self, size: u32) -> CubeImage {
		cube_from(size, |_, _, direction| Vec3::splat(self.haze(direction)))
	}

	/// The share of the skybox the haze hides looking along `direction`.
	pub fn haze(&self, direction: Vec3) -> f32 {
		let Some((tau, exponent)) = self.haze else {
			return 0.0;
		};
		if direction.y <= 0.0 {
			return 1.0;
		}
		1.0 - (-tau * (direction.y + HAZE_HORIZON).powf(-exponent)).exp()
	}

	/// These parameters for the sky pass, which draws the same [`Self::sky`] from the skybox's images
	/// (shaders/sky.wgsl `through_atmosphere`).
	pub fn shader_params(&self) -> AtmosphereParams {
		let (tau, exponent) = self.haze.unwrap_or((0.0, 0.0));
		AtmosphereParams {
			haze: [tau, exponent, HAZE_HORIZON, if self.haze.is_some() { 1.0 } else { 0.0 }],
			color: self.color.extend(0.0).to_array(),
			light: self.light.map(|light| light.extend(0.0).to_array()),
			glare: self.glare.extend(0.0).to_array(),
			decay: self.decay.extend(0.0).to_array(),
			sun: self.sun.extend(0.0).to_array(),
		}
	}

	/// The sky along `direction` (unit) whose skybox there is `skybox`.
	pub fn sky(&self, direction: Vec3, skybox: Vec3) -> Vec3 {
		let haze = self.haze(direction);
		if haze <= 0.0 {
			return skybox;
		}
		let n2 = direction * direction;
		let axis = |positive: bool, plus: usize| if positive { self.light[plus] } else { self.light[plus + 1] };
		let light = (axis(direction.x > 0.0, 0) * n2.x + axis(direction.y > 0.0, 2) * n2.y + axis(direction.z > 0.0, 4) * n2.z) / (n2.x + n2.y + n2.z).max(1e-8);
		let lobe = (0.5 + 0.5 * direction.dot(self.sun)).max(0.0);
		let glare = self.glare * Vec3::new(lobe.powf(self.decay.x), lobe.powf(self.decay.y), lobe.powf(self.decay.z));
		// the haze takes over from the skybox, its glare grows with its square (from 1 to 75 degrees up: the recorded cases
		// Glare 5 and 10 and the atmosphere-sky captures)
		skybox * (1.0 - haze) + self.color * light * haze + glare * (haze * haze)
	}
}

/// (τ0, b) of [`HAZE_PROFILE`] at a Haze.
fn haze_profile(haze: f32) -> (f32, f32) {
	let first = HAZE_PROFILE[0];
	if haze <= first.0 {
		return (first.1, first.2);
	}
	for pair in HAZE_PROFILE.windows(2) {
		let ((h0, t0, b0), (h1, t1, b1)) = (pair[0], pair[1]);
		if haze <= h1 {
			let t = (haze - h0) / (h1 - h0);
			return (t0 + (t1 - t0) * t, b0 + (b1 - b0) * t);
		}
	}
	let last = HAZE_PROFILE[HAZE_PROFILE.len() - 1];
	(last.1, last.2)
}

/// The glare lobe's exponent for a channel's Decay D: 2^(5 (1 - D) / (1 + 0.225 D)) - 1. Measured where the haze hides the whole
/// skybox (atmosphere-glare, Haze 10, below the horizon): 31.1, 20.2, 10.9, 3.75, 2.39, 1.09 and 0.33 at Decay 0, 0.1, 0.25, 0.5,
/// 0.6, 0.75 and 0.9, which this gives within 2 %; the recorded Atmosphere cases' Decay of 0.42, 0.44 and 0.49 within 3 %.
fn glare_exponent(decay: f32) -> f32 {
	let decay = decay.clamp(0.0, 1.0);
	(5.0 * (1.0 - decay) / (1.0 + 0.225 * decay)).exp2() - 1.0
}

/// The skybox cube seen through the Atmosphere ([`AtmosphereSky::sky`] per texel).
pub fn atmosphere_cube(sky: &CubeImage, atmosphere: &AtmosphereSky) -> CubeImage {
	cube_from(sky.size, |face, index, direction| atmosphere.sky(direction, sky.faces[face][index]))
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The night light and the sky light's faces change with how deep in the night it is: not at 21 and 3 o'clock or by
	/// day, fully at midnight, part of the way between.
	#[test]
	fn the_nights_light_follows_its_depth() {
		assert_eq!(night_depth(21.0), 0.0);
		assert_eq!(night_depth(3.0), 0.0);
		assert_eq!(night_depth(12.0), 0.0);
		assert!((night_depth(0.0) - 1.0).abs() < 1e-6 && (night_depth(24.0) - 1.0).abs() < 1e-6);
		let half = night_depth(22.5);
		assert!(half > 0.3 && half < 0.6, "22.5 o'clock: {half}");
		let light = |clock: f32| direct_light(clock, 0.0, 1.0).strength.x;
		assert!((light(0.0) - NIGHT_SKY_LIGHT * (1.0 + NIGHT_LIGHT_MORE)).abs() < 1e-6);
		assert!((light(21.0) - NIGHT_SKY_LIGHT).abs() < 1e-6);
		assert_eq!(night_sky_side(21.0), None);
		assert_eq!(night_sky_side(12.0), None);
		let side = night_sky_side(0.0).expect("midnight's side faces");
		assert!((side - Vec3::from(NIGHT_SKY_SIDE)).abs().max_element() < 1e-6);
	}

	/// The moon's disc as recorded, as a share of its whole weight, 1.392: over a black sky at EnvironmentDiffuseScale 0
	/// (studio-greys 3d-light/lane-discs-south), and at 1 and 0.5 where the sky behind it is dark (ro-sky-1224/takeA).
	#[test]
	fn the_moons_disc_dims_with_the_hours_sky() {
		for (clock, weight) in [(0.0f32, 1.392f32), (4.0, 1.3925), (5.5, 1.323), (5.8, 1.323), (6.0, 1.323), (6.25, 0.7305), (6.5, 0.1406), (12.0, 0.1407), (17.5, 0.1408), (18.0, 1.2532), (18.2, 1.3921), (20.0, 1.3922)] {
			let shown = moon_disc(clock, 0.0);
			assert!((shown - weight / 1.392).abs() < 0.003, "{clock} o'clock: {shown}, recorded {}", weight / 1.392);
		}
		for (clock, whole, half) in [(22.0f32, 0.939f32, 1.001f32), (22.5, 0.929, 1.001), (23.0, 0.919, 1.001), (23.5, 0.907, 0.999)] {
			let shown = [1.0, 0.5].map(|scale| moon_disc(clock, scale));
			assert!((shown[0] - whole).abs() < 0.007 && (shown[1] - half).abs() < 0.007, "{clock} o'clock: {shown:?}, recorded {whole} and {half}");
		}
		assert!((moon_disc(18.0, 0.5) - 0.5 * (moon_disc(18.0, 0.0) + moon_disc(18.0, 1.0))).abs() < 1e-6);
		assert_eq!(moon_disc(24.0, 1.0), moon_disc(0.0, 1.0));
	}

	/// Where the sky is drawn at T of its daytime light a surface mirrors T squared of it, per channel and at the height it
	/// mirrors ([`CubeImage::mirrored`]).
	#[test]
	fn a_surface_mirrors_the_dimmed_sky_dimmed_again() {
		let day = Vec3::new(0.5, 1.0, 1.25);
		let sky = CubeImage { size: 8, faces: std::array::from_fn(|_| vec![day; 64]) };
		let tint = sky_tint(18.0, 1.0).expect("dusk dims the sky");
		let (drawn, mirrored) = (sky.tinted(tint), sky.mirrored(tint));
		for direction in [Vec3::Y, Vec3::NEG_Y, Vec3::X, Vec3::new(1.0, 0.2, 0.3), Vec3::new(-0.4, -0.2, 1.0)] {
			let share = drawn.sample(direction) / day;
			assert!((mirrored.sample(direction) - day * share * share).abs().max_element() < 1e-5, "{direction}");
		}
		let up = |sky: &CubeImage| sky.sample(Vec3::Y);
		assert!(up(&mirrored).x > up(&mirrored).z && up(&mirrored).x < 0.3 * up(&drawn).x, "{} of {}", up(&mirrored), up(&drawn));
	}

	/// What the captures read (our own pictures of Studio, `out/calibrate/atmosphere-glare` and `atmosphere-sky` in the
	/// maintainers' checkout, and the recorded Atmosphere case Color red): the glare lobe's exponent by Decay, and by elevation
	/// at Haze 2 the glare's share and the skybox's.
	#[test]
	fn the_glare_and_the_haze_are_as_measured() {
		for (decay, measured) in [(0.0f32, 31.1f32), (0.1, 20.2), (0.25, 10.9), (0.5, 3.75), (0.6, 2.39), (0.75, 1.09), (0.9, 0.328)] {
			let exponent = glare_exponent(decay);
			assert!((exponent / measured - 1.0).abs() < 0.025, "Decay {decay}: {exponent}, measured {measured}");
		}
		assert_eq!(glare_exponent(1.0), 0.0, "Decay 1 fills the sky evenly");
		let atmosphere = crate::scene::environment::Atmosphere { density: 0.395, offset: 0.0, color: Vec3::ONE, decay: Vec3::ONE, glare: 1.0, haze: 2.0 };
		let sky = AtmosphereSky::new(&atmosphere, [Vec3::ZERO; 6], (Vec3::Y, Vec3::ONE), 2.0, Vec3::ONE);
		for (degrees, measured, within) in [(5.5f32, 0.316f32, 0.01f32), (8.0, 0.136, 0.005), (11.0, 0.0598, 0.003), (15.0, 0.0251, 0.002), (26.0, 0.0055, 0.0005), (75.0, 0.0005, 0.0002)] {
			let up = degrees.to_radians();
			let share = sky.haze(Vec3::new(up.cos(), up.sin(), 0.0)).powi(2);
			assert!((share - measured).abs() < within, "the glare {degrees} degrees up: {share}, measured {measured}");
		}
		for (degrees, measured) in [(2.0f32, 0.0287f32), (3.0, 0.1326), (4.0, 0.2652), (6.0, 0.4897), (10.0, 0.7254), (17.0, 0.8697), (27.0, 0.9344)] {
			let up = degrees.to_radians();
			let left = 1.0 - sky.haze(Vec3::new(up.cos(), up.sin(), 0.0));
			assert!((left - measured).abs() < 0.006, "the skybox {degrees} degrees up: {left}, measured {measured}");
		}
	}

	#[test]
	fn viewport_frame_light() {
		// the match place's cards: LightColor 175 gray along (1, 1, 0.5), Ambient 210 gray
		let lighting = crate::scene::environment::ViewportLighting { ambient: Vec3::splat(210.0 / 255.0), light_color: Vec3::splat(175.0 / 255.0), light_direction: Vec3::new(1.0, 1.0, 0.5), sky: None };
		let light = viewport_light(&lighting);
		// towards where the light comes from: against the way LightDirection says it travels
		assert!((light.direction + Vec3::new(1.0, 1.0, 0.5).normalize()).length() < 1e-6, "{:?}", light.direction);
		assert!((light.strength - Vec3::splat((175.0f32 / 255.0).powi(2) * VIEWPORT_LIGHT)).abs().max_element() < 1e-6);
		assert!((viewport_ambient(&lighting) - Vec3::splat((210.0f32 / 255.0).powi(2) * VIEWPORT_AMBIENT)).abs().max_element() < 1e-6);
		// a LightDirection of zero length: straight down
		let down = viewport_light(&crate::scene::environment::ViewportLighting { light_direction: Vec3::ZERO, ..lighting });
		assert_eq!(down.direction, Vec3::Y);
	}

	#[test]
	fn every_level_of_the_chain_is_stored() {
		// level 0 as it is, the filtered levels at SKY_LEVEL_SCALE of their light
		let white = Vec3::splat(1.935);
		let sky = cube_from(8, |_, _, _| white);
		let chain = prefilter_specular(&sky, 3);
		let first = stored(white);
		assert!(first.z < first.x && first.x < white.x);
		assert!(chain[0].faces.iter().flatten().all(|&texel| texel == first), "level 0: {:?}", chain[0].faces[0][0]);
		let once = |color: Vec3| stored(color * SKY_LEVEL_SCALE) / SKY_LEVEL_SCALE;
		let kept = once(once(first));
		assert!(chain[1].faces.iter().flatten().all(|&texel| (texel - kept).abs().max_element() < 1e-6), "level 1: {:?}", chain[1].faces[0][0]);
	}

	#[test]
	fn prefiltering_cubes_together_changes_no_texel() {
		// the chain as it was filtered: face by face, one cube at a time, each sample turned anew
		fn one_at_a_time(source: &CubeImage, levels: u32) -> Vec<CubeImage> {
			let kept = |color: Vec3| stored(color * SKY_LEVEL_SCALE) / SKY_LEVEL_SCALE;
			let mut chain = vec![cube_from(source.size, |face, index, _| stored(source.faces[face][index]))];
			for level in 1..levels {
				let roughness = level as f32 / (levels - 1) as f32;
				let half = chain[level as usize - 1].downsample();
				let previous = &cube_from(half.size, |face, index, _| kept(half.faces[face][index]));
				let size = previous.size;
				let faces: [Vec<Vec3>; 6] = std::array::from_fn(|face| {
					let mut pixels = Vec::new();
					for y in 0..size {
						for x in 0..size {
							let normal = cube_direction(face, (x as f32 + 0.5) / size as f32, (y as f32 + 0.5) / size as f32);
							let (mut sum, mut weight) = (Vec3::ZERO, 0.0);
							for index in 0..128 {
								let h = importance_sample_ggx(hammersley(index, 128), roughness, normal);
								let l = 2.0 * normal.dot(h) * h - normal;
								let n_dot_l = normal.dot(l);
								if n_dot_l > 0.0 {
									sum += previous.sample_bilinear(l) * n_dot_l;
									weight += n_dot_l;
								}
							}
							pixels.push(kept(if weight > 0.0 { sum / weight } else { Vec3::ZERO }));
						}
					}
					pixels
				});
				chain.push(CubeImage { size, faces });
			}
			chain
		}
		let sky = gradient_cube(16, Vec3::new(0.2, 0.4, 0.9), Vec3::new(0.6, 0.7, 0.9), Vec3::new(0.3, 0.3, 0.2));
		let haze = cube_from(16, |_, _, direction| Vec3::splat(direction.y.max(0.0).powf(0.7)));
		let [sky_chain, haze_chain] = prefilter_specular_all([&sky, &haze], 4);
		for (together, alone) in [(sky_chain, one_at_a_time(&sky, 4)), (haze_chain, one_at_a_time(&haze, 4))] {
			assert_eq!(together.len(), alone.len());
			for (a, b) in together.iter().zip(&alone) {
				assert_eq!((a.size, &a.faces), (b.size, &b.faces));
			}
		}
	}

	/// The BRDF table is, bit for bit, the split sum with each texel's half vectors worked out for it alone, and every
	/// renderer of a process reads the same one.
	#[test]
	fn the_brdf_table_is_each_texels_own_split_sum() {
		let alone = |roughness: f32, n_dot_v: f32| {
			let v = Vec3::new((1.0 - n_dot_v * n_dot_v).sqrt(), 0.0, n_dot_v);
			let a2 = (roughness * roughness).powi(2);
			let (mut a, mut b) = (0.0f32, 0.0f32);
			for sample in 0..512 {
				let h = importance_sample_ggx(hammersley(sample, 512), roughness, Vec3::Z);
				let l = 2.0 * v.dot(h) * h - v;
				if l.z > 0.0 {
					let (n_dot_h, v_dot_h) = (h.z.max(1e-6), v.dot(h).max(0.0));
					let g = 2.0 * n_dot_v * l.z / (l.z * (n_dot_v * n_dot_v * (1.0 - a2) + a2).sqrt() + n_dot_v * (l.z * l.z * (1.0 - a2) + a2).sqrt());
					let g_vis = g * v_dot_h / (n_dot_h * n_dot_v);
					let fc = (1.0 - v_dot_h).powi(5);
					a += (1.0 - fc) * g_vis;
					b += fc * g_vis;
				}
			}
			[a / 512.0, b / 512.0]
		};
		let (size, table) = (BRDF_TEXELS, brdf_table());
		assert_eq!(table.len(), (size * size * 2) as usize);
		let lut = brdf_lut(size);
		let at = |index: u32| (index as f32 + 0.5) / size as f32;
		for x in (0..size).step_by(9).chain([size - 1]) {
			for y in 0..size {
				let (want, index) = (alone(at(x), at(y)), (y * size + x) as usize);
				assert_eq!(lut[index].map(f32::to_bits), want.map(f32::to_bits), "roughness {}, n·v {}", at(x), at(y));
				assert_eq!([table[index * 2], table[index * 2 + 1]], want.map(super::super::half), "roughness {}, n·v {}", at(x), at(y));
			}
		}
		assert!(std::ptr::eq(table, brdf_table()));
	}

	/// The split sum's scale and bias: a smooth surface reflects all of a white F0 and Schlick's share of a black one, a
	/// rough one less, and neither ever more than the light there is.
	#[test]
	fn split_sum_keeps_its_bounds() {
		for n_dot_v in [0.1f32, 0.5, 1.0] {
			let [a, b] = split_sum_over(&ggx_halves(0.001, 4096), 0.001, n_dot_v);
			let rise = (1.0 - n_dot_v).powi(5);
			assert!((a + b - 1.0).abs() < 0.01 && (b - rise).abs() < 0.01, "smooth, n·v {n_dot_v}: {a} {b}");
			let [rough_a, rough_b] = split_sum_over(&ggx_halves(1.0, 4096), 1.0, n_dot_v);
			assert!(rough_a > 0.0 && rough_b >= 0.0 && rough_a + rough_b < a + b, "rough, n·v {n_dot_v}: {rough_a} {rough_b}");
		}
	}

	/// By day near latitude -90 the moon lights the scene board's sun scenes at noon's strength while the sun is far under the
	/// horizon; nearer it, and wherever the sun is up, the sun does. The hours round sunrise and sunset never get there.
	#[test]
	fn the_moon_lights_by_day_where_the_sun_is_far_under() {
		let light = |clock: f32, latitude: f32| direct_light(clock, latitude, 1.0);
		for (clock, latitude) in [(12.0, -90.0), (10.0, -90.0)] {
			let light = light(clock, latitude);
			assert_eq!(light.direction, moon_direction(clock, latitude), "{clock} o'clock, {latitude}");
			assert!(light.direction.y > 0.3 && light.strength == SUN_BY_DAY, "{clock} o'clock, {latitude}: {light:?}");
		}
		for (clock, latitude) in [(8.0, -90.0), (17.0, -90.0), (12.0, -60.0), (12.0, 90.0), (12.0, 0.0)] {
			assert_eq!(light(clock, latitude).direction, sun_direction(clock, latitude), "{clock} o'clock, {latitude}");
		}
		for step in 0..=1800 {
			let latitude = step as f32 * 0.1 - 90.0;
			for clock in [5.25, 5.5, 6.0, 6.25, 6.5, 17.5, 18.0, 18.5, 18.74] {
				assert_eq!(light(clock, latitude).direction, sun_direction(clock, latitude), "{clock} o'clock, {latitude}");
			}
		}
	}

	/// The ball's highlight changes sides in both sweeps in light-measure (lm-23 to lm-25,
	/// lm-17 to lm-20). Seen from -Z, the sun still lights the ball at 9 and 9.25 near the pole and at
	/// 21.1 and 21.5 farther north. Its strength stays on the day or night curve for the hour.
	#[test]
	fn the_light_follows_the_suns_height_by_day_and_by_night() {
		for (latitude, clock, from_sun) in [
			(-90.0, 9.0, true),
			(-90.0, 9.25, true),
			(-90.0, 9.55, false),
			(-45.0, 21.1, true),
			(-45.0, 21.5, true),
			(-45.0, 21.9, false),
		] {
			let light = direct_light(clock, latitude, 1.0);
			let expected = if from_sun { sun_direction(clock, latitude) } else { moon_direction(clock, latitude) };
			assert_eq!(light.direction, expected, "{clock} o'clock, {latitude}");
			assert_eq!(light.strength, direct_light(clock, 38.0, 1.0).strength);
		}
	}

	/// At latitude 38 the two sides of the suspended box in light-measure differ by at least 37 levels
	/// of 255 in the twilight sweep. The brighter side reverses between lm-08 and lm-09 and between lm-12 and lm-13.
	#[test]
	fn the_sky_still_lights_exposed_faces_through_twilight() {
		for (clock, from_sun) in [(4.74, false), (4.82, true), (19.0, true), (19.18, true), (19.22, false)] {
			let light = direct_light(clock, 38.0, 1.0);
			let expected = if from_sun { sun_direction(clock, 38.0) } else { moon_direction(clock, 38.0) };
			assert_eq!(light.direction, expected, "{clock} o'clock");
			assert_eq!(light.strength, Vec3::splat(NIGHT_SKY_LIGHT));
			let unlit = direct_light(clock, 38.0, 0.0);
			assert_eq!(unlit.strength, Vec3::ZERO);
			assert_eq!(unlit.direction, moon_direction(clock, 38.0));
		}
	}

	/// At half diffuse scale the directional sky contribution exceeds both curves at their ends.
	/// Crossing those clock times should neither extinguish the light nor switch bodies.
	#[test]
	fn the_sky_bridges_both_strength_curves() {
		for (edge, from_sun) in [(4.625, false), (5.25, true), (18.75, true), (19.375, false)] {
			for clock in [edge - 0.001, edge, edge + 0.001] {
				let light = direct_light(clock, 38.0, 0.5);
				let expected = if from_sun { sun_direction(clock, 38.0) } else { moon_direction(clock, 38.0) };
				assert_eq!(light.direction, expected, "{clock} o'clock");
				assert_eq!(light.strength, Vec3::splat(NIGHT_SKY_LIGHT * 0.25), "{clock} o'clock");
			}
		}
	}

	#[test]
	fn sun_matches_studio_samples() {
		// latitude, clock time, Studio's GetSunDirection()
		let samples = [
			(0.0, 14.5, Vec3::new(-0.558276, 0.727560, -0.398729)),
			(41.7333, 14.5, Vec3::new(-0.578192, 0.753514, 0.312908)),
			(-30.0, 3.0, Vec3::new(0.420604, -0.420604, -0.803856)),
			(90.0, 21.0, Vec3::new(-0.281928, -0.281928, 0.917079)),
			(23.5, 6.0, Vec3::new(1.0, 0.0, 0.000004)),
		];
		for (latitude, time, expected) in samples {
			let direction = sun_direction(time, latitude);
			assert!(direction.distance(expected) < 2e-4, "{latitude} {time}: {direction} vs {expected}");
		}
	}
}
