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
#[doc(hidden)]
pub const ROUND: i32 = 8;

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
#[doc(hidden)]
pub struct Visibility {
	/// Per light: its box's first voxel and the first byte of its values in `bytes` (-1: the light keeps all of it),
	/// then its voxels along X, Y and Z.
	#[doc(hidden)]
	pub table: Vec<[i32; 8]>,
	#[doc(hidden)]
	pub bytes: Vec<u8>,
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
#[doc(hidden)]
pub fn visibility(fillers: &LocalFillers, lights: impl Iterator<Item = Option<(Vec3, f32)>>) -> Option<Visibility> {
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
#[doc(hidden)]
pub fn propagate(cover: &[Vec<f32>; 3], first: IVec3, [nx, ny, nz]: [usize; 3], light: Vec3) -> Vec<u8> {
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
#[doc(hidden)]
pub struct Baker {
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
#[doc(hidden)]
pub fn surfaces(spheres: impl Iterator<Item = (Vec3, f32)>, eye: Vec3) -> Option<(Vec3, Vec3)> {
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
#[doc(hidden)]
pub fn frustum_box(camera: &super::camera::Camera, aspect: f32, depth: f32) -> (Vec3, Vec3) {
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
#[doc(hidden)]
pub fn view_extent<I: Iterator<Item = (Vec3, f32)>>(effects: Option<(Vec3, Vec3)>, visible: Option<(Vec3, Vec3)>, frustum: impl Fn(f32) -> (Vec3, Vec3), lights: impl Fn() -> I) -> Option<Extent> {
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
#[doc(hidden)]
pub fn bounds(points: impl Iterator<Item = Vec3>, margin: f32) -> Option<(Vec3, Vec3)> {
	points.fold(None, |bounds: Option<(Vec3, Vec3)>, point| Some(bounds.map_or((point, point), |(low, high)| (low.min(point), high.max(point))))).map(|(low, high)| (low - Vec3::splat(margin), high + Vec3::splat(margin)))
}

/// Two boxes' union.
#[doc(hidden)]
pub fn union(a: Option<(Vec3, Vec3)>, b: Option<(Vec3, Vec3)>) -> Option<(Vec3, Vec3)> {
	match (a, b) {
		(Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
		(a, b) => a.or(b),
	}
}

