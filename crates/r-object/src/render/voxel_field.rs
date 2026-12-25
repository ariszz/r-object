//! The local lights' voxels baked once a view (notes/render.md "Local lights"): particles, beams and
//! trails with LightInfluence read Studio's voxels per pixel, 64 of them for each light in reach
//! (`voxel_light`), which made those effects the frame's whole cost where they pile up (one effect's
//! aura: 890 particles covering a 1650 px view 97 times over under 2 lights, 89 ms of its 90). The
//! voxels are a fixed field, so a compute pass writes it over the box the lit effects span, each voxel
//! its 27 neighbours' fade summed over the lights (shaders/voxel_field.wgsl) into a 3D texture, and a
//! pixel takes one trilinear sample of it, two voxels along each axis weighed as `voxel_light` weighs
//! them: the same sum whatever the lights (shaders/voxel_read.wgsl; 8 loads of a buffer instead cost
//! that effect 8-10 ms more).
//! A point outside the field, or a view whose lit effects span more than [`MOST_VOXELS`], reads the
//! lights' voxels as before. Under LightingStyle Soft every surface reads them too (64 voxels for each
//! light a pixel made a large place's opaque pass 2.3-5.9 ms slower than under Realistic): the field
//! then also covers the surfaces the view draws, out from the camera as far as it holds them
//! ([`view_extent`]), the farther ones reading the lights' voxels. Under Soft a shadowed Point- or SpotLight's voxels
//! also lose what the parts round it hold back ([`visibility`]).

use glam::{IVec3, Vec3};

use super::lightgrid::LocalFillers;
use super::profile::Profile;
use super::reuse::Lease;

/// The most voxels a view's field holds (8 MB): a box of 400 studs a side.
pub const MOST_VOXELS: u64 = 1 << 20;

/// The field's texels: the lights' sum (rgb).
pub const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// The field's sides are whole multiples of this many voxels: a view's field the size of the last
/// one's draws into the texture it gave back (render::reuse), as an effect turning with the camera
/// moves its box a voxel either way.
const ROUND: i32 = 8;

/// How far from the camera effects take the voxels' light (common.wgsl VOXEL_LIGHT_REACH), studs.
pub const LIGHT_REACH: f32 = 493.0;

/// How far towards the camera a particle reads the voxels (particle.wgsl), studs.
pub const PARTICLE_READ: f32 = 6.0;

/// Where in the field a view's effects read (the first voxel's index and how many along each axis).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
	pub origin: IVec3,
	pub size: IVec3,
}

impl Extent {
	/// The voxels a point in `lit` reads (two along each axis round it), within the lights' reach
	/// boxes (`lights`: each light's centre and how far its voxels reach round it, the face's half
	/// extents added for a SurfaceLight): None when no light reaches the effects or the box would
	/// hold more than [`MOST_VOXELS`].
	pub fn of(lit: (Vec3, Vec3), lights: impl Iterator<Item = (Vec3, f32)>) -> Option<Extent> {
		Extent::spanning(lit, lights)?.ok()
	}

	/// [`Extent::of`] telling apart a box no light reaches (None) and one too large (Some(Err)).
	fn spanning(lit: (Vec3, Vec3), lights: impl Iterator<Item = (Vec3, f32)>) -> Option<Result<Extent, ()>> {
		let reached = lights.fold(None, |reached: Option<(Vec3, Vec3)>, (centre, reach)| {
			let (low, high) = (centre - Vec3::splat(reach), centre + Vec3::splat(reach));
			Some(reached.map_or((low, high), |(min, max)| (min.min(low), max.max(high))))
		})?;
		let (low, high) = (lit.0.max(reached.0), lit.1.min(reached.1));
		if low.cmpgt(high).any() || !low.is_finite() || !high.is_finite() {
			return None;
		}
		let first = ((low - 2.0) * 0.25).floor();
		let last = ((high - 2.0) * 0.25).floor() + 1.0;
		let count = last - first + 1.0;
		if (count.x as f64) * (count.y as f64) * (count.z as f64) > MOST_VOXELS as f64 {
			return Some(Err(()));
		}
		let size = (count.as_ivec3() + (ROUND - 1)) / ROUND * ROUND;
		Some((size.x as u64 * size.y as u64 * size.z as u64 <= MOST_VOXELS).then_some(Extent { origin: first.as_ivec3(), size }).ok_or(()))
	}

	fn voxels(&self) -> u32 {
		(self.size.x * self.size.y * self.size.z) as u32
	}
}

/// Under LightingStyle Soft, what a shadowed Point- or SpotLight's voxels keep of it past the parts round it, before
/// they are blurred: the light starts whole in the voxel holding it and the seven next to that one along +X, +Y and +Z
/// (a block in one of those shadows nothing), and every other voxel takes it from its neighbours one voxel nearer to
/// those along each axis it lies outside them on, weighted by a squared distance ([`propagate`]), each less the share
/// of the voxel's cross-section the parts in it cover along that axis ([`LocalFillers::cover`]), down to none.
/// studio-automation 3d-light/lane-voxel-spread (Technology Voxel, quality 21): 15 cells of one or two 4-stud blocks and
/// 4 places of the lamp in its voxel, the light lost on the floor beside them off by 0.0022 to 0.0035 of the lamp's, as
/// the cells without a part are. The plain distance instead of its square leaves up to 0.0084, multiplying what two
/// blocks of Transparency 0.5 let through 0.0065 there. Per light a box of voxels round it, one byte each.
pub(super) struct Visibility {
	/// Per light: its box's first voxel and the first byte of its values in `bytes` (-1: the light keeps all of it),
	/// then its voxels along X, Y and Z.
	table: Vec<[i32; 8]>,
	bytes: Vec<u8>,
}

/// One light's visibility: its box's first voxel, its voxels along X, Y and Z, a byte each.
struct Seen {
	first: IVec3,
	size: IVec3,
	bytes: Vec<u8>,
}

/// The lights' visibilities kept between views and frames, by the fillers', the light's position's and its Range's
/// bits (a still's views, a clip's frames whose parts stand still); the latest used last, at most KEPT of them.
static KEPT_SEEN: std::sync::Mutex<Vec<(u64, std::sync::Arc<Seen>)>> = std::sync::Mutex::new(Vec::new());
const KEPT: usize = 64;

/// The visibility of each light that takes one (`lights`: its position and Range, None for one that keeps all of it),
/// None when no light does; the lights' own in parallel, those already worked out kept ([`KEPT_SEEN`]).
pub(super) fn visibility(fillers: &LocalFillers, lights: impl Iterator<Item = Option<(Vec3, f32)>>) -> Option<Visibility> {
	use rayon::prelude::*;
	struct LightQuery {
		key: u64,
		position: Vec3,
		range: f32,
		first: IVec3,
		size: IVec3,
		candidates: Vec<u32>,
	}
	let queries: Vec<Option<LightQuery>> = lights
		.map(|light| {
			light.filter(|_| !fillers.is_empty()).map(|(position, range)| {
				// the voxels the light's injection reaches (the bake's 1.007 R), and one round them
				let reach = 1.007 * range.max(0.0) + 4.0;
				let first = ((position - reach) * 0.25).floor().as_ivec3();
				let size = ((position + reach) * 0.25).floor().as_ivec3() - first + 1;
				let dims = [size.x as usize, size.y as usize, size.z as usize];
				let candidates = fillers.query(first.as_vec3() * 4.0, dims);
				let key = fillers.light_key(&candidates, position, range);
				LightQuery { key, position, range, first, size, candidates }
			})
		})
		.collect();
	let kept: Vec<Option<std::sync::Arc<Seen>>> = {
		let kept = KEPT_SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
		queries.iter().map(|query| query.as_ref().and_then(|q| kept.iter().find(|(at, _)| *at == q.key).map(|(_, seen)| seen.clone()))).collect()
	};
	let misses = queries.iter().zip(&kept).filter(|(query, kept)| query.is_some() && kept.is_none()).count();
	let compute = |(query, kept): (&Option<LightQuery>, Option<std::sync::Arc<Seen>>)| {
		let q = query.as_ref()?;
		kept.or_else(|| {
			let dims = [q.size.x as usize, q.size.y as usize, q.size.z as usize];
			// (a voxel past the injection's reach takes no light, and the voxels nearer the light take nothing from it)
			let bytes = match fillers.cover(&q.candidates, q.first.as_vec3() * 4.0, dims, q.position, 1.007 * q.range.max(0.0) + 2.0 * 3f32.sqrt()) {
				Some(cover) => propagate(&cover, q.first, dims, q.position),
				None => vec![255u8; dims[0] * dims[1] * dims[2]],
			};
			Some(std::sync::Arc::new(Seen { first: q.first, size: q.size, bytes }))
		})
	};
	let seen: Vec<Option<std::sync::Arc<Seen>>> = if misses == 0 {
		kept
	} else if misses <= 1 {
		queries.iter().zip(kept).map(compute).collect()
	} else {
		queries.par_iter().zip(kept).map(compute).collect()
	};
	{
		let mut kept = KEPT_SEEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
		for (query, seen) in queries.iter().zip(&seen) {
			if let (Some(q), Some(seen)) = (query, seen) {
				kept.retain(|(at, _)| *at != q.key);
				kept.push((q.key, seen.clone()));
			}
		}
		let over = kept.len().saturating_sub(KEPT);
		kept.drain(..over);
	}
	let total_bytes: usize = seen.iter().flatten().map(|s| s.bytes.len()).sum();
	let mut table = Vec::with_capacity(seen.len());
	let mut bytes = Vec::with_capacity(total_bytes.next_multiple_of(4).max(4));
	for seen in &seen {
		match seen {
			Some(seen) => {
				table.push([seen.first.x, seen.first.y, seen.first.z, bytes.len() as i32, seen.size.x, seen.size.y, seen.size.z, 0]);
				bytes.extend_from_slice(&seen.bytes);
			}
			None => table.push([0, 0, 0, -1, 0, 0, 0, 0]),
		}
	}
	if !table.iter().any(|entry| entry[3] >= 0) {
		return None;
	}
	// Pad to a u32 word boundary (at least 4 bytes) so Baker::bake uploads `bytes` directly without copying.
	let padded = bytes.len().next_multiple_of(4).max(4);
	bytes.resize(padded, 0);
	Some(Visibility { table, bytes })
}

/// What each of the voxels from `first` (`dims` along X, Y, Z, index x + nx (z + nz y)) keeps of the light at `light`, in
/// bytes, past parts covering `cover` of it along each axis ([`Visibility`]). A voxel's neighbours nearer the light count
/// by the square of a distance along their axis from the light's own place: on its lower side to the voxel's lower face,
/// on its upper side to the lower face of the voxel before it.
fn propagate(cover: &[Vec<f32>; 3], first: IVec3, [nx, ny, nz]: [usize; 3], light: Vec3) -> Vec<u8> {
	let size = [nx, ny, nz];
	let first = first.to_array();
	let light = (light * 0.25).to_array();
	let source = light.map(|at| at.floor() as i32);
	let lo: [usize; 3] = std::array::from_fn(|axis| (source[axis] - first[axis]).clamp(0, size[axis] as i32) as usize);
	let hi: [usize; 3] = std::array::from_fn(|axis| (source[axis] + 2 - first[axis]).clamp(0, size[axis] as i32) as usize);
	// Every stepped neighbour must stay inside [0..n): holds whenever the 2x2x2 source box overlaps the grid.
	assert!((0..3).all(|axis| lo[axis] < hi[axis]), "source {source:?} outside grid {first:?}..+{size:?}");
	// each axis's voxels outward from the source's: its band, then up, then down, each with the step to its nearer
	// neighbour and that one's weight (never none, for a light on a voxel's upper face)
	let order = |axis: usize| -> Vec<(usize, isize, f32)> {
		let weight = |face: usize| ((first[axis] + face as i32) as f32 - light[axis]).powi(2).max(1e-6);
		(lo[axis]..hi[axis]).map(|at| (at, 0, 0.0)).chain((hi[axis]..size[axis]).map(|at| (at, -1, weight(at - 1)))).chain((0..lo[axis]).rev().map(|at| (at, 1, weight(at)))).collect()
	};
	let (xs, ys, zs) = (order(0), order(1), order(2));
	let stride = [1isize, (nx * nz) as isize, nx as isize];
	let mut kept = vec![1.0f32; nx * ny * nz];
	for &(y, step_y, wy) in &ys {
		for &(z, step_z, wz) in &zs {
			for &(x, step_x, wx) in &xs {
				if step_x == 0 && step_y == 0 && step_z == 0 {
					continue;
				}
				let v = x + nx * (z + nz * y);
				let (mut light, mut total) = (0.0f32, 0.0f32);
				for (axis, step, weight) in [(0, step_x, wx), (1, step_y, wy), (2, step_z, wz)] {
					if step != 0 {
						light += weight * (kept[(v as isize + step * stride[axis]) as usize] - cover[axis][v]).max(0.0);
						total += weight;
					}
				}
				kept[v] = light / total;
			}
		}
	}
	kept.iter().map(|value| (value * 255.0).round() as u8).collect()
}

/// The bake's pipeline.
pub(super) struct Baker {
	layout: wgpu::BindGroupLayout,
	pipeline: wgpu::ComputePipeline,
}

impl Baker {
	pub fn new(device: &wgpu::Device, cache: Option<&wgpu::PipelineCache>) -> Baker {
		let entry = |binding: u32, ty: wgpu::BindingType| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::COMPUTE, ty, count: None };
		let buffer = |ty: wgpu::BufferBindingType| wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
		let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("voxel field"),
			entries: &[
				entry(0, buffer(wgpu::BufferBindingType::Uniform)),
				entry(1, buffer(wgpu::BufferBindingType::Storage { read_only: true })),
				entry(2, wgpu::BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly, format: FORMAT, view_dimension: wgpu::TextureViewDimension::D3 }),
				entry(3, buffer(wgpu::BufferBindingType::Storage { read_only: true })),
				entry(4, buffer(wgpu::BufferBindingType::Storage { read_only: true })),
			],
		});
		let source = format!("{}\n{}", super::pipelines::shader_source("common.wgsl", super::pipelines::COMMON), super::pipelines::shader_source("voxel_field.wgsl", include_str!("../../shaders/voxel_field.wgsl")));
		let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("voxel field"), source: wgpu::ShaderSource::Wgsl(source.into()) });
		let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("voxel field"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
		let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("voxel field"), layout: Some(&pipeline_layout), module: &module, entry_point: Some("bake"), compilation_options: Default::default(), cache });
		Baker { layout, pipeline }
	}

	/// Records the bake of `extent` from the view's `lights` (`count` of them; what of each its voxels keep:
	/// [`visibility`]; `soft`: LightingStyle Soft, the chunks behind a SurfaceLight's face hold none of it) into a texture of this
	/// render's.
	#[allow(clippy::too_many_arguments)]
	pub fn bake(&self, encoder: &mut wgpu::CommandEncoder, lease: &Lease, lights: &wgpu::Buffer, count: u32, visibility: Option<&Visibility>, soft: bool, extent: Extent, profile: &Profile) -> wgpu::TextureView {
		let voxels = extent.voxels();
		let field = lease
			.texture(&wgpu::TextureDescriptor {
				label: Some("voxel field"),
				size: wgpu::Extent3d { width: extent.size.x as u32, height: extent.size.y as u32, depth_or_array_layers: extent.size.z as u32 },
				mip_level_count: 1,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D3,
				format: FORMAT,
				usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
				view_formats: &[],
			})
			.create_view(&Default::default());
		let origin = extent.origin.to_array();
		let info: [u32; 8] = [origin[0] as u32, origin[1] as u32, origin[2] as u32, u32::from(visibility.is_some()) | u32::from(soft) << 1, extent.size.x as u32, extent.size.y as u32, extent.size.z as u32, count];
		let info = lease.buffer("voxel field info", wgpu::BufferUsages::UNIFORM, bytemuck::cast_slice(&info));
		// (a word at least either way: a binding is never empty; visibility.bytes is pre-padded to 4-byte alignment)
		let (table, bytes): (&[[i32; 8]], &[u8]) = visibility.map_or((&[[0, 0, 0, -1, 0, 0, 0, 0]], &[0u8; 4]), |seen| (&seen.table, &seen.bytes));
		let table = lease.buffer("voxel field visibility table", wgpu::BufferUsages::STORAGE, bytemuck::cast_slice(table));
		let words = lease.buffer("voxel field visibility", wgpu::BufferUsages::STORAGE, bytes);
		let group = lease.device().create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("voxel field"),
			layout: &self.layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: info.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 1, resource: lights.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&field) },
				wgpu::BindGroupEntry { binding: 3, resource: table.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 4, resource: words.as_entire_binding() },
			],
		});
		let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("voxel field"), timestamp_writes: profile.compute_pass("voxel field") });
		pass.set_pipeline(&self.pipeline);
		pass.set_bind_group(0, &group, &[]);
		pass.dispatch_workgroups(voxels.div_ceil(64), 1, 1);
		drop(pass);
		field
	}
}

/// How far out along its geometric normal a surface reads the voxels (mesh.wgsl `local_lights`), studs.
pub const SURFACE_READ: f32 = 6.0;

/// The box where surfaces read the voxels when every surface takes them (LightingStyle Soft), from the
/// spheres round what the view draws: grown by the read's offset, and within the distance where they
/// read the field ([`super::LOCAL_LIGHT_FAR_START`]: past it a light placed with a playback fades out of
/// their light, which the field doesn't tell apart) of the camera at `eye`. None without any.
pub(super) fn surfaces(spheres: impl Iterator<Item = (Vec3, f32)>, eye: Vec3) -> Option<(Vec3, Vec3)> {
	let (low, high) = spheres.fold(None, |spanned: Option<(Vec3, Vec3)>, (centre, radius)| {
		let (low, high) = (centre - Vec3::splat(radius), centre + Vec3::splat(radius));
		Some(spanned.map_or((low, high), |(min, max)| (min.min(low), max.max(high))))
	})?;
	let reach = Vec3::splat(super::LOCAL_LIGHT_FAR_START + SURFACE_READ);
	let (low, high) = ((low - SURFACE_READ).max(eye - reach), (high + SURFACE_READ).min(eye + reach));
	low.cmple(high).all().then_some((low, high))
}

/// What a view shows out to `depth` studs from its camera: the box round the eye and its frustum's
/// corners at that depth.
pub(super) fn frustum_box(camera: &super::camera::Camera, aspect: f32, depth: f32) -> (Vec3, Vec3) {
	let axes = camera.world.matrix3;
	let (right, up, forward) = (Vec3::from(axes.x_axis).normalize(), Vec3::from(axes.y_axis).normalize(), -Vec3::from(axes.z_axis).normalize());
	let tan = (camera.fov.to_radians() * 0.5).tan();
	// (an orthographic view is as wide at every depth)
	let (stand, wide) = (camera.stand(), if camera.pull > 0.0 { camera.pull } else { depth });
	[(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)].into_iter().fold((stand, stand), |(low, high), (x, y)| {
		let corner = stand + forward * depth + (right * (x * tan * aspect) + up * (y * tan)) * wide;
		(low.min(corner), high.max(corner))
	})
}

/// The view's field: the box where its effects read the voxels (`effects`), and when surfaces take
/// them too ([`surfaces`]) those the view shows (`visible`, boxed by `frustum` out to a distance) as far
/// from the camera as the one field still holds them, the farther ones reading the lights' voxels: a
/// wide view over lights hundreds of studs apart (a large place's) spans more voxels than
/// [`MOST_VOXELS`], and its near surfaces fill most of its pixels. None when no light reaches them.
pub(super) fn view_extent<I: Iterator<Item = (Vec3, f32)>>(effects: Option<(Vec3, Vec3)>, visible: Option<(Vec3, Vec3)>, frustum: impl Fn(f32) -> (Vec3, Vec3), lights: impl Fn() -> I) -> Option<Extent> {
	// effects spread too far for one field read the lights as before, the surfaces still get theirs
	let effects = effects.filter(|lit| visible.is_none() || !matches!(Extent::spanning(*lit, lights()), Some(Err(()))));
	let with = |depth: f32| {
		let shown = visible.and_then(|(low, high)| {
			let (near_low, near_high) = frustum(depth);
			let (low, high) = (low.max(near_low), high.min(near_high));
			low.cmple(high).all().then_some((low, high))
		});
		union(effects, shown).and_then(|lit| Extent::spanning(lit, lights()))
	};
	let effects_alone = || effects.and_then(|lit| Extent::of(lit, lights()));
	let deepest = super::LOCAL_LIGHT_FAR_START + SURFACE_READ;
	if visible.is_none() {
		return effects_alone();
	}
	match with(deepest) {
		Some(Ok(extent)) => return Some(extent),
		None => return None,
		Some(Err(())) => {}
	}
	// the deepest distance whose box fits, to a stud (nearer boxes no light reaches fit too)
	let (mut fits, mut over) = (0.0f32, deepest);
	while over - fits > 1.0 {
		let middle = (fits + over) * 0.5;
		if matches!(with(middle), Some(Err(()))) {
			over = middle;
		} else {
			fits = middle;
		}
	}
	with(fits).and_then(Result::ok).or_else(effects_alone)
}

/// The box `points` span, grown by `margin` (None without any).
pub(super) fn bounds(points: impl Iterator<Item = Vec3>, margin: f32) -> Option<(Vec3, Vec3)> {
	points.fold(None, |bounds: Option<(Vec3, Vec3)>, point| Some(bounds.map_or((point, point), |(low, high)| (low.min(point), high.max(point))))).map(|(low, high)| (low - Vec3::splat(margin), high + Vec3::splat(margin)))
}

/// Two boxes' union.
pub(super) fn union(a: Option<(Vec3, Vec3)>, b: Option<(Vec3, Vec3)>) -> Option<(Vec3, Vec3)> {
	match (a, b) {
		(Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
		(a, b) => a.or(b),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_field_holds_both_voxels_round_every_lit_point() {
		assert_eq!(Extent::of((Vec3::ZERO, Vec3::splat(3.0)), [(Vec3::ZERO, 50.0)].into_iter()).expect("reached").size, IVec3::splat(ROUND));
		let extent = Extent::of((Vec3::new(-3.0, 0.5, 10.0), Vec3::new(5.0, 9.0, 13.9)), [(Vec3::ZERO, 50.0)].into_iter()).expect("reached");
		for point in [Vec3::new(-3.0, 0.5, 10.0), Vec3::new(5.0, 9.0, 13.9), Vec3::new(1.0, 4.0, 12.0)] {
			let base = ((point - 2.0) * 0.25).floor().as_ivec3() - extent.origin;
			assert!(base.cmpge(IVec3::ZERO).all() && (base + 1).cmplt(extent.size).all(), "{point}: {base} in {extent:?}");
		}
	}

	#[test]
	fn effects_no_light_reaches_need_none() {
		assert_eq!(Extent::of((Vec3::splat(100.0), Vec3::splat(110.0)), [(Vec3::ZERO, 20.0)].into_iter()), None);
		assert_eq!(Extent::of((Vec3::ZERO, Vec3::ONE), std::iter::empty()), None);
	}

	#[test]
	fn surfaces_read_the_field_within_the_near_distance() {
		let eye = Vec3::new(0.0, 10.0, 0.0);
		// a floor's sphere and a ball's: grown by the read's offset
		let (low, high) = surfaces([(Vec3::ZERO, 30.0), (Vec3::new(50.0, 2.0, 0.0), 2.0)].into_iter(), eye).expect("spanned");
		assert_eq!((low, high), (Vec3::splat(-36.0), Vec3::new(58.0, 36.0, 36.0)));
		// a huge baseplate stops at the distance where surfaces read the field
		let (low, high) = surfaces([(Vec3::ZERO, 5000.0)].into_iter(), eye).expect("spanned");
		assert_eq!((low, high), (eye - 586.0, eye + 586.0));
		// nothing drawn, or all of it out of reach
		assert_eq!(surfaces(std::iter::empty(), eye), None);
		assert_eq!(surfaces([(Vec3::splat(2000.0), 10.0)].into_iter(), eye), None);
	}

	#[test]
	fn a_wide_view_holds_its_near_surfaces() {
		// lights 1,000 studs apart over a floor the view sees out to its far end
		let lights = || [(Vec3::new(-500.0, 0.0, 0.0), 120.0), (Vec3::new(500.0, 0.0, 0.0), 120.0), (Vec3::ZERO, 120.0)].into_iter();
		let visible = Some((Vec3::new(-600.0, -10.0, -600.0), Vec3::new(600.0, 10.0, 600.0)));
		// a box from the camera at the origin out to `depth` along +X, as wide as deep
		let frustum = |depth: f32| (Vec3::new(0.0, -depth, -depth), Vec3::new(depth, depth, depth));
		let extent = view_extent(None, visible, frustum, lights).expect("the near part fits");
		let voxels = extent.size.x as u64 * extent.size.y as u64 * extent.size.z as u64;
		assert!(voxels <= MOST_VOXELS, "{extent:?}");
		// and holds the surfaces well out from the camera
		let far = (extent.origin.x + extent.size.x) * 4;
		assert!(far > 100, "{extent:?}");
		// effects alone, as before
		let effects = (Vec3::splat(-5.0), Vec3::splat(5.0));
		assert_eq!(view_extent(Some(effects), None, frustum, lights), Extent::of(effects, lights()));
		// effects spread over more than one field holds leave it to the surfaces
		let spread = Some((Vec3::splat(-600.0), Vec3::splat(600.0)));
		assert_eq!(view_extent(spread, None, frustum, lights), None);
		assert_eq!(view_extent(spread, visible, frustum, lights), Some(extent));
	}

	/// What each voxel of a column from `min` lets past going up or down, for a lamp at `lamp` reaching 32 studs.
	fn open_column(grid: &LocalFillers, min: Vec3, voxels: usize, lamp: Vec3) -> Vec<f32> {
		let dims = [1, voxels, 1];
		grid.cover(&grid.query(min, dims), min, dims, lamp, 32.0).map_or(vec![1.0; voxels], |cover| cover[1].iter().map(|cover| 1.0 - cover).collect())
	}

	/// What the voxel at `at` keeps past `model`'s parts of a light of Range 16 at the centre of the voxel (0..4, 8..12, 0..4).
	fn kept_past(model: crate::scene::build::ModelBuilder, at: IVec3) -> f32 {
		let scene = crate::scene::extract::extract(&model.into_document());
		let seen = visibility(&LocalFillers::new(&scene), std::iter::once(Some((Vec3::new(2.0, 10.0, 2.0), 16.0)))).expect("one light");
		let [x, y, z, first, nx, _, nz, _] = seen.table[0];
		let p = at - IVec3::new(x, y, z);
		seen.bytes[first as usize + (p.x + nx * (p.z + nz * p.y)) as usize] as f32 / 255.0
	}

	fn terrain_scene(bytes: Vec<u8>) -> crate::scene::Scene {
		use crate::scene::{extract, load::Document, terrain::VOXELS};
		use rbx_dom_weak::{InstanceBuilder, WeakDom, types::Variant};

		let terrain = InstanceBuilder::new("Terrain").with_name("Terrain").with_property(VOXELS, Variant::BinaryString(bytes.into()));
		let dom = WeakDom::new(InstanceBuilder::new("DataModel").with_child(terrain));
		extract::extract(&Document::new(dom))
	}

	/// From the lamp at X = -34, the voxel at -18 is in front of the solid at -16..-8 and
	/// the one at -6 behind it. Neither tile alignment nor a slot change moves the surface.
	#[test]
	fn terrain_materials_do_not_extend_a_shadow_into_empty_voxels() {
		use crate::scene::terrain::{Cell, SlotEntry, Voxels};
		use crate::scene::{Scene, live::Live, typed_delta::TypedDeltaFrame};
		use rbx_dom_weak::InstanceBuilder;

		let samples = |scene: &Scene| {
			let lamp = Vec3::new(-34.0, 6.0, 6.0);
			let seen = visibility(&LocalFillers::new(scene), std::iter::once(Some((lamp, 40.0)))).unwrap();
			let [x, y, z, first, nx, _, nz, _] = seen.table[0];
			[-5, -2].map(|cell| seen.bytes[(first + cell - x + nx * (1 - z + nz * (1 - y))) as usize])
		};
		let root = || InstanceBuilder::new("Terrain").with_name("Terrain");
		let mut live = Live::new().without_screen();
		let mut cells = Voxels::default();
		for (frame, (left, tint, expected)) in [
			(Some(-4), Some([10, 20, 30]), [255, 0]),
			(Some(-4), Some([30, 20, 10]), [255, 0]),
			(Some(-4), None, [255, 0]),
			(Some(-6), None, [0, 0]),
			(Some(-1), Some([10, 20, 30]), [255, 255]),
			(None, None, [255, 255]),
		].into_iter().enumerate() {
			// Keep emptied chunks as Air in the live take. The other island shares the
			// negative chunk with the custom slot, but lies behind the lamp.
			for chunk in cells.chunks.values_mut() {
				chunk.fill(Cell::default());
			}
			cells.slots.clear();
			if let Some(color) = tint {
				cells.slots.push(SlotEntry { slot: 40, base: 896, color, cleared: false, variant: String::new() });
			}
			// A third surface off the ray fixes the far end of the plain part's draw box
			// across frames 2 and 3. Only its referenced bounds reveal the move.
			for (start, slot, depth) in [(Some(-13), 8, 1), (left, 40, 1), (Some(-3), 9, 8)] {
				let Some(start) = start else { continue };
				for x in start..=start + 1 {
					for y in 1..=2 {
						for z in depth..=depth + 1 {
							cells.set(IVec3::new(x, y, z), Cell { slot, solid: 255, liquid: 0 });
						}
					}
				}
			}
			let bytes = cells.encode();
			assert_eq!(samples(&terrain_scene(bytes.clone())), expected, "file frame {frame}");
			let time = frame as f64;
			let delta = if matches!(frame, 1 | 2) { Voxels { slots: cells.slots.clone(), ..Default::default() }.encode() } else { bytes };
			let mut take = TypedDeltaFrame { frame: frame as u32, time, frames: vec![time], terrain: Some(delta), ..Default::default() };
			if frame == 0 {
				take.file_roots.push(root());
			}
			live.push_typed(take).unwrap();
			let scene = live.frame().unwrap();
			if frame == 3 && let Some(edits) = &scene.live_edits.0 {
				assert!(edits.resized || edits.parts.iter().any(|(_, edit)| edit.local_filler_dirty));
			}
			assert_eq!(samples(scene), expected, "live frame {frame}");
		}
	}

	/// One Rock draw. Closing and reopening the middle column changes neither its size nor its transform.
	#[test]
	fn a_lamp_shines_between_terrain_islands_in_one_draw() {
		use crate::scene::terrain::{Cell, Voxels};
		use crate::scene::{Scene, live::Live, typed_delta::TypedDeltaFrame};
		use rbx_dom_weak::InstanceBuilder;

		let check = |scene: &Scene, closed: bool| {
			assert_eq!(scene.parts.len(), 1);
			let grid = LocalFillers::new(scene);
			let lamp = Vec3::new(-34.0, 22.0, 6.0);
			let seen = visibility(&grid, std::iter::once(Some((lamp, 32.0)))).unwrap();
			let [x, y, z, first, nx, ny, nz, _] = seen.table[0];
			let below = first + (-9 - x) + nx * (1 - z + nz * (-2 - y));
			assert_eq!(seen.bytes[below as usize], if closed { 0 } else { 255 });
			let candidates = grid.query(IVec3::new(x, y, z).as_vec3() * 4.0, [nx as usize, ny as usize, nz as usize]);
			assert_eq!(candidates.len(), if closed { 3 } else { 2 });
			grid.light_key(&candidates, lamp, 32.0)
		};
		let mut live = Live::new().without_screen();
		let mut keys = Vec::new();
		for (frame, closed) in [false, true, false].into_iter().enumerate() {
			let mut cells = Voxels::default();
			for start in [-13, -4].into_iter().chain(closed.then_some(-9)) {
				for x in start..=start + 1 {
					for y in 1..=2 {
						for z in 1..=2 {
							cells.set(IVec3::new(x, y, z), Cell { slot: 8, solid: 255, liquid: 0 });
						}
					}
				}
			}
			let bytes = cells.encode();
			let key = check(&terrain_scene(bytes.clone()), closed);
			let time = frame as f64;
			let mut take = TypedDeltaFrame { frame: frame as u32, time, frames: vec![time], terrain: Some(bytes), ..Default::default() };
			if frame == 0 {
				take.file_roots.push(InstanceBuilder::new("Terrain").with_name("Terrain"));
			}
			live.push_typed(take).unwrap();
			let scene = live.frame().unwrap();
			if frame != 0 && let Some(edits) = &scene.live_edits.0 {
				assert!(edits.resized || edits.parts.iter().any(|(_, edit)| edit.local_filler_dirty));
			}
			assert_eq!(check(scene, closed), key);
			keys.push(key);
		}
		assert_ne!(keys[0], keys[1]);
		assert_eq!(keys[0], keys[2]);
	}

	#[test]
	fn fragmented_terrain_bounds_the_grid_work_without_dropping_the_last_island() {
		use crate::scene::terrain::{CHUNK, Cell, MAX_CELL, Voxels};

		let mut cells = Voxels::default();
		let origin = IVec3::new(-MAX_CELL, 0, MAX_CELL - CHUNK);
		for x in [1, 6, 11] {
			for y in [1, 6, 11] {
				for z in [1, 6, 11] {
					cells.set(origin + IVec3::new(x, y, z), Cell { slot: 8, solid: 255, liquid: 0 });
				}
			}
		}
		let grid = LocalFillers::new(&terrain_scene(cells.encode()));
		assert_eq!(grid.query(origin.as_vec3() * 4.0, [CHUNK as usize; 3]).len(), 1);
		for end in [1, 11] {
			let min = (origin + IVec3::splat(end)).as_vec3() * 4.0;
			assert_eq!(grid.query(min, [1; 3]).len(), 1);
		}
	}

	#[test]
	fn partially_filled_terrain_layers_block_light_but_the_cave_between_them_stays_open() {
		use crate::scene::terrain::{CHUNK, Cell, Voxels};

		// A halo keeps the layers flat. The bottom face of row zero belongs to the
		// chunk below. The thicker layers have both faces in the same draw.
		let mut cells = Voxels::default();
		for x in -1..=CHUNK {
			for z in -1..=CHUNK {
				for y in [0, 3, 4, 5, 8, 9] {
					cells.set(IVec3::new(x, y, z), Cell { slot: 8, solid: 192, liquid: 0 });
				}
			}
		}
		let grid = LocalFillers::new(&terrain_scene(cells.encode()));
		let lamp = Vec3::new(22.0, 26.0, 22.0);
		// The layers reach from 0.67 to 3.33, from 12.67 to 23.33 and from 32.67 to 39.33: one thinner than a voxel closes the voxel it is
		// in, and a thicker one covers those at its faces by the 3.33 of their 4 studs it fills, as a part does (`LocalFiller`).
		let face = 4.0 / 6.0 / 4.0;
		let expected = [1.0, 0.0, 1.0, 1.0, face, 0.0, face, 1.0, 1.0, face, face, 1.0];
		let column = open_column(&grid, Vec3::new(20.0, -4.0, 20.0), 12, lamp);
		// (terrain keeps how full a cell is in 256ths)
		assert!(column.iter().zip(expected).all(|(open, expected)| (open - expected).abs() < 1.0 / 256.0), "{column:?}, {expected:?} expected");
	}

	#[test]
	fn terrain_flat_faces_close_the_solid_layer_but_leave_water_and_air_open() {
		use crate::scene::terrain::{CHUNK, Cell, Voxels, WATER_SLOT};

		let mut cells = Voxels::default();
		// A full halo leaves two planar draws in the middle, one owned by the
		// chunk below Y = 0 and one above. Their normals point opposite ways.
		for solid in [false, true] {
			for x in -1..=CHUNK {
				for z in -1..=CHUNK {
					cells.set(IVec3::new(x, 1, z), Cell { slot: WATER_SLOT, solid: 0, liquid: 255 });
					if solid {
						cells.set(IVec3::new(x, 0, z), Cell { slot: 8, solid: 255, liquid: 0 });
					}
				}
			}
			let grid = LocalFillers::new(&terrain_scene(cells.encode()));
			if !solid {
				assert!(grid.is_empty());
				continue;
			}
			let lamp = Vec3::new(22.0, 22.0, 22.0);
			assert_eq!(open_column(&grid, Vec3::new(20.0, -4.0, 20.0), 4, lamp), [1.0, 0.0, 1.0, 1.0]);
			let seen = visibility(&grid, std::iter::once(Some((lamp, 32.0)))).unwrap();
			let [x, y, z, first, nx, _, nz, _] = seen.table[0];
			let sample = |row| seen.bytes[(first + 5 - x + nx * (5 - z + nz * (row - y))) as usize];
			assert_eq!([sample(1), sample(-2)], [255, 0]);
		}
	}

	#[test]
	fn distant_terrain_keeps_the_same_lamp_key_at_negative_coordinates() {
		use crate::scene::terrain::{Cell, Voxels};

		let mut cells = Voxels::default();
		for x in -4..=-3 {
			for y in 1..=2 {
				for z in 1..=2 {
					cells.set(IVec3::new(x, y, z), Cell { slot: 8, solid: 255, liquid: 0 });
				}
			}
		}
		let mut scene = terrain_scene(cells.encode());
		let key = |scene: &crate::scene::Scene| {
			let grid = LocalFillers::new(scene);
			// A 20-stud lamp at (-34, 6, 6), including its injection margin and one voxel.
			let candidates = grid.query(Vec3::new(-60.0, -20.0, -20.0), [13, 13, 13]);
			assert_eq!(candidates.len(), 1);
			assert!(grid.query(Vec3::new(-24.0, 4.0, 4.0), [1, 1, 1]).is_empty());
			grid.light_key(&candidates, Vec3::new(-34.0, 6.0, 6.0), 20.0)
		};
		let one = key(&scene);
		// Move copies one chunk apart. Cross the index threshold and its clamped span.
		for chunk in 1..=65 {
			let mut part = (*scene.parts[0]).clone();
			part.cframe.translation.x -= 64.0 * chunk as f32;
			scene.parts.push(std::sync::Arc::new(part));
			if matches!(chunk, 32 | 65) {
				assert_eq!(key(&scene), one);
			}
		}
	}

	/// Two opaque roofs one voxel thick. Only CastShadow changes between frames. The sky, the
	/// overhead sun beyond the shadow maps and a shadowed Soft lamp should all reach the floor
	/// under the non-caster, while the other roof still blocks all three.
	#[test]
	fn cast_shadow_controls_each_roof_in_the_sky_sun_and_lamp_grids() {
		use crate::render::lightgrid;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use glam::Affine3A;

		let roofs = [0.0, -256.0];
		let mut previous = None;
		for casts in [[true, false], [false, true], [true, false]] {
			let mut model = ModelBuilder::new("Roofs");
			let at = |x, y, z| Affine3A::from_translation(Vec3::new(x, y, z));
			model.part(&PartSpec { name: "Floor".into(), cframe: at(0.0, -2.0, -128.0), size: Vec3::new(64.0, 4.0, 320.0), ..Default::default() });
			for (i, z) in roofs.into_iter().enumerate() {
				model.part(&PartSpec { name: format!("Roof{i}"), cframe: at(0.0, 10.0, z), size: Vec3::new(48.0, 4.0, 48.0), cast_shadow: casts[i], ..Default::default() });
			}
			let scene = crate::scene::extract::extract(&model.into_document());
			assert_eq!(scene.parts.len(), 3);
			let grid = lightgrid::build_from(&scene, previous, true, Some(Vec3::Y)).unwrap();
			let lamps = roofs.into_iter().map(|z| Some((Vec3::new(2.0, 14.0, z + 2.0), 16.0)));
			let seen = visibility(&LocalFillers::new(&scene), lamps).unwrap();
			for (i, z) in roofs.into_iter().enumerate() {
				// The floor reads six studs up, one voxel below the roof. Check all four
				// columns directly under the lamp's source voxels.
				let [x0, y0, z0, start, width, _, depth, _] = seen.table[i];
				let [nx, ny, _] = grid.dims;
				let expected = if casts[i] { 0 } else { 255 };
				for x in [2.0, 6.0] {
					for dz in [2.0, 6.0] {
						let point = Vec3::new(x, 6.0, z + dz);
						let cell = ((point - grid.origin) / lightgrid::VOXEL).floor().as_uvec3();
						let index = cell.x as usize + nx * (cell.y as usize + ny * cell.z as usize);
						let local = (point / lightgrid::VOXEL).floor().as_ivec3() - IVec3::new(x0, y0, z0);
						let lamp = start + local.x + width * (local.z + depth * local.y);
						let levels = [grid.values[index], grid.sun.as_ref().unwrap()[index], seen.bytes[lamp as usize]];
						assert_eq!(levels, [expected; 3], "sky, sun, lamp at {point:?} with CastShadow {casts:?}");
					}
				}
			}
			previous = Some(grid);
		}
	}

	/// A shadowed light at the centre of the voxel (0..4, 8..12, 0..4) with one part round it (studio-automation
	/// 3d-light/lane-voxel-spread and lane-voxel-parts): a block in the next voxel along -X takes the light off the voxels
	/// behind it, one along +X (with the light's voxel the light's source) nothing; a part takes off the share of the voxel's
	/// cross-section it covers, however thin it is, by 1 - Transparency.
	#[test]
	fn a_shadowed_lights_voxels_keep_what_the_parts_let_past() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		// what the voxel at `at` keeps with one part of `size` centred at `centre`
		let kept = |centre: Vec3, size: Vec3, transparency: f32, at: IVec3| -> f32 {
			let mut model = ModelBuilder::new("Visibility");
			model.part(&PartSpec { cframe: glam::Affine3A::from_translation(centre), size, transparency, ..Default::default() });
			kept_past(model, at)
		};
		let block = Vec3::splat(4.0);
		// the block level with the light along -X darkens the voxels behind it, along +X none
		assert!(kept(Vec3::new(-2.0, 10.0, 2.0), block, 0.0, IVec3::new(-2, 2, 0)) < 0.05);
		assert!(kept(Vec3::new(6.0, 10.0, 2.0), block, 0.0, IVec3::new(3, 2, 0)) > 0.99);
		// under it: the voxel below the block dark, one beside it lit in part
		let under = |at| kept(Vec3::new(2.0, 6.0, 2.0), block, 0.0, at);
		assert!(under(IVec3::new(0, 0, 0)) < 0.05);
		let beside = under(IVec3::new(-1, 0, 0));
		assert!(beside > 0.2 && beside < 0.8, "{beside}");
		// a plate 0.4 thick across the voxel closes it; a 1-stud cube takes a sixteenth of its cross-section and a 2-stud one a
		// quarter; Transparency 0.5 half of it
		assert!(kept(Vec3::new(2.0, 6.0, 2.0), Vec3::new(4.0, 0.4, 4.0), 0.0, IVec3::new(0, 0, 0)) < 0.05);
		let cube = kept(Vec3::new(2.0, 6.0, 2.0), Vec3::ONE, 0.0, IVec3::new(0, 0, 0));
		assert!((cube - 15.0 / 16.0).abs() < 0.01, "{cube}");
		let quarter = kept(Vec3::new(2.0, 6.0, 2.0), Vec3::splat(2.0), 0.0, IVec3::new(0, 0, 0));
		assert!((quarter - 0.75).abs() < 0.01, "{quarter}");
		let half = kept(Vec3::new(2.0, 6.0, 2.0), block, 0.5, IVec3::new(0, 0, 0));
		assert!((half - 0.5).abs() < 0.01, "{half}");
	}

	/// A plate across the layer holding the light closes that layer to light going up or down through it; light going along it
	/// loses only what the plate's edge covers of each voxel.
	#[test]
	fn a_plate_closes_its_layer_only_across() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let kept = |plate_y: f32, at: IVec3| -> f32 {
			let mut model = ModelBuilder::new("Visibility");
			model.part(&PartSpec { cframe: glam::Affine3A::from_translation(Vec3::new(2.0, plate_y, 2.0)), size: Vec3::new(40.0, 0.4, 40.0), ..Default::default() });
			kept_past(model, at)
		};
		// a ceiling plate in the light's own layer (8..12): along -X under it a tenth goes in each voxel
		for (voxel, share) in [(-1, 0.9), (-2, 0.8), (-3, 0.7)] {
			let along = kept(11.6, IVec3::new(voxel, 2, 0));
			assert!((along - share).abs() < 0.01, "{voxel}: {along}");
		}
		// a floor plate in the layer under the light's (4..8): nothing under it, below the light or three voxels off
		assert!(kept(6.0, IVec3::new(0, 0, 0)) < 0.05);
		assert!(kept(6.0, IVec3::new(-3, 0, 0)) < 0.05);
	}

	/// The voxel a block fills keeps what the block lets past, as the voxels behind it do: a block level with the light along
	/// -X (studio-automation 3d-light/lane-voxel-spread: two blocks of Transparency 0.5 in a row let nothing past, each taking
	/// half of the lamp's light off, not half of what reaches it).
	#[test]
	fn a_parts_own_voxel_keeps_what_the_part_lets_past() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let kept = |blocks: i32, transparency: f32, at: IVec3| -> f32 {
			let mut model = ModelBuilder::new("Visibility");
			for block in 0..blocks {
				let centre = Vec3::new(-2.0 - 4.0 * block as f32, 10.0, 2.0);
				model.part(&PartSpec { cframe: glam::Affine3A::from_translation(centre), size: Vec3::splat(4.0), transparency, ..Default::default() });
			}
			kept_past(model, at)
		};
		for (blocks, transparency, own, next, behind) in [(1, 0.0, 0.0, 0.0, 0.0), (1, 0.5, 0.5, 0.5, 0.5), (2, 0.5, 0.5, 0.0, 0.0), (2, 0.75, 0.75, 0.5, 0.5)] {
			for (voxel, share) in [(-1, own), (-2, next), (-3, behind)] {
				let kept = kept(blocks, transparency, IVec3::new(voxel, 2, 0));
				assert!((kept - share).abs() < 0.01, "{blocks} of Transparency {transparency}, voxel {voxel}: {kept}");
			}
		}
	}

	/// The voxel holding a wall keeps none of the light going through it wherever in the voxel the wall stands (studio-automation
	/// 3d-light/lane-voxel-parts: 0.6-stud walls at four places in theirs), and a part beside the light's way its share.
	#[test]
	fn a_wall_closes_its_voxel_wherever_it_stands_in_it() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let kept = |centre: Vec3, size: Vec3, at: IVec3| -> f32 {
			let mut model = ModelBuilder::new("Visibility");
			model.part(&PartSpec { cframe: glam::Affine3A::from_translation(centre), size, ..Default::default() });
			kept_past(model, at)
		};
		let wall = Vec3::new(1.0, 16.0, 40.0);
		// in the voxel (8..12, 8..12, 0..4) two along +X from the light's, whole light reaching it
		for x in [8.5, 9.4, 10.6, 11.5] {
			for voxel in [2, 3] {
				let kept = kept(Vec3::new(x, 8.0, 2.0), wall, IVec3::new(voxel, 2, 0));
				assert_eq!(kept, 0.0, "wall at {x}, voxel {voxel}");
			}
		}
		// a block filling the voxel along X but 2 studs of it along Z: half the light goes past beside it
		let beside = kept(Vec3::new(10.0, 8.0, 2.0), Vec3::new(4.0, 16.0, 2.0), IVec3::new(2, 2, 0));
		assert!((beside - 0.5).abs() < 0.01, "{beside}");
	}

	/// What the parts in a voxel cover adds up, to all of it at most, though one stands behind the other (studio-automation
	/// 3d-light/lane-voxel-parts: pairs of half blocks), and the parts' order changes nothing.
	#[test]
	fn two_parts_in_a_voxel_add_up_whatever_the_order() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let kept = |parts: &[(Vec3, Vec3)]| -> f32 {
			let mut model = ModelBuilder::new("Visibility");
			for &(centre, size) in parts {
				model.part(&PartSpec { cframe: glam::Affine3A::from_translation(centre), size, ..Default::default() });
			}
			kept_past(model, IVec3::new(2, 2, 0))
		};
		// all in the voxel (8..12, 8..12, 0..4)
		let wall = (Vec3::new(8.5, 8.0, 2.0), Vec3::new(1.0, 16.0, 40.0));
		let behind = (Vec3::new(11.5, 10.0, 0.5), Vec3::ONE);
		let floor = (Vec3::new(10.0, 8.5, 2.0), Vec3::new(40.0, 1.0, 40.0));
		let half = (Vec3::new(9.0, 10.0, 1.0), Vec3::new(2.0, 4.0, 2.0));
		for (parts, share, name) in [([wall, behind], 0.0, "a wall and a block behind it"), ([half, behind], 0.4375, "half a block and a small one behind it"), ([half, floor], 0.25, "half a block and a floor"), ([wall, floor], 0.0, "a wall and a floor")] {
			let [a, b] = parts;
			let (one, other) = (kept(&[a, b]), kept(&[b, a]));
			assert!((one - share).abs() < 0.01, "{name}: {one}");
			assert_eq!(one, other, "{name}: the order of the parts");
		}
	}

	#[test]
	fn too_large_a_box_reads_the_lights() {
		assert_eq!(Extent::of((Vec3::splat(-2000.0), Vec3::splat(2000.0)), [(Vec3::ZERO, 5000.0)].into_iter()), None);
	}

	/// Outward band-ordered [`propagate`] must match the sorted-order reference byte-for-byte over varied box
	/// sizes, lights in the box, on a voxel's faces and outside it, and voxels covered in part, in full and not at all.
	#[test]
	fn propagate_outward_matches_sorted_reference_exact() {
		fn reference_propagate(cover: &[Vec<f32>; 3], first: IVec3, [nx, ny, nz]: [usize; 3], light: Vec3) -> Vec<u8> {
			let index = |p: IVec3| (p.x - first.x) as usize + nx * ((p.z - first.z) as usize + nz * (p.y - first.y) as usize);
			let light = light * 0.25;
			let source = light.floor().as_ivec3();
			let mut order: Vec<(i32, IVec3)> = Vec::with_capacity(nx * ny * nz);
			for y in 0..ny as i32 {
				for z in 0..nz as i32 {
					for x in 0..nx as i32 {
						let p = first + IVec3::new(x, y, z);
						let outside = (source - p).max(IVec3::ZERO) + (p - source - 1).max(IVec3::ZERO);
						order.push((outside.element_sum(), p));
					}
				}
			}
			order.sort_by_key(|&(steps, _)| steps);
			let mut kept = vec![1.0f32; nx * ny * nz];
			for &(steps, p) in &order {
				if steps == 0 {
					continue;
				}
				let (mut sum, mut total) = (0.0f32, 0.0f32);
				for axis in 0..3 {
					// the neighbour one nearer along the axis, and the face its light is weighed at
					let (step, face) = if p[axis] < source[axis] {
						(1, p[axis])
					} else if p[axis] > source[axis] + 1 {
						(-1, p[axis] - 1)
					} else {
						continue;
					};
					let weight = (face as f32 - light[axis]).powi(2).max(1e-6);
					let mut nearer = p;
					nearer[axis] += step;
					sum += weight * (kept[index(nearer)] - cover[axis][index(p)]).max(0.0);
					total += weight;
				}
				kept[index(p)] = sum / total;
			}
			kept.iter().map(|value| (value * 255.0).round() as u8).collect()
		}

		let mut seed = 0x517c_c1b7u32;
		let mut rand = || {
			seed ^= seed << 13;
			seed ^= seed >> 17;
			seed ^= seed << 5;
			seed as f32 / u32::MAX as f32
		};
		for &(first, dims, light) in &[
			(IVec3::new(-6, -4, -5), [13, 11, 12], Vec3::new(2.0, 5.0, -3.5)),
			(IVec3::new(100, -50, 200), [8, 6, 9], Vec3::new(400.0, -200.0, 800.0)),
			(IVec3::new(10, 20, 30), [7, 5, 6], Vec3::new(63.9, 94.0, 136.1)),
			(IVec3::new(0, 0, 0), [2, 2, 2], Vec3::splat(1.0)),
			(IVec3::new(-3, -3, -3), [1, 1, 1], Vec3::splat(-10.0)),
			(IVec3::new(-2, -2, -2), [5, 5, 5], Vec3::new(-11.0, -7.0, 9.0)),
		] {
			let count = dims[0] * dims[1] * dims[2];
			for thin in [false, true] {
				let cover: [Vec<f32>; 3] = std::array::from_fn(|axis| {
					(0..count)
						.map(|i| match (i + axis) % 7 {
							0 => 1.0,
							1 | 2 => 0.0,
							_ => rand() * if thin { 0.1 } else { 1.0 },
						})
						.collect()
				});
				let fast = propagate(&cover, first, dims, light);
				assert_eq!(fast, reference_propagate(&cover, first, dims, light), "first={first} dims={dims:?} light={light}");
			}
		}
	}
}
