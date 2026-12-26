//! What the crate `effects` has of `render::residency`, which itself is in `render`

use super::*;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;

/// How many levels finer than the finest a view's fragments pick a map goes up from.
#[doc(hidden)]
pub const MARGIN: u32 = 2;

/// Below this many bytes the views' maps could save, they are read whole without the feedback
/// (`Renderer::residency_from`).
#[doc(hidden)]
pub const FEEDBACK_FROM: u64 = 32 << 20;

/// `R_OBJECT_RESIDENCY=off` holds every material map whole (the levels a view reads, measured).
#[doc(hidden)]
pub fn enabled() -> bool {
	static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ENABLED.get_or_init(|| !std::env::var("R_OBJECT_RESIDENCY").is_ok_and(|value| value.eq_ignore_ascii_case("off") || value == "0"))
}

/// One way a view's passes rasterise draws that read material maps: their target's size and samples.
#[doc(hidden)]
pub struct Raster<'a> {
	pub width: u32,
	pub height: u32,
	pub samples: u32,
	pub draws: Vec<&'a DrawItem>,
}

/// How a view draws the parts that read material maps: its camera and size, and its rasters (more
/// than it may draw: what more covers only reads more levels); and the parts whose colour map's alpha
/// cuts their shadow, in view or not, each with the finest texel (studs) a shadow map of the view may
/// draw it at (`Renderer::shadow_texels`).
#[doc(hidden)]
pub struct ViewPlan<'a> {
	#[doc(hidden)]
	pub camera: Camera,
	#[doc(hidden)]
	pub render: (u32, u32),
	#[doc(hidden)]
	pub rasters: Vec<Raster<'a>>,
	#[doc(hidden)]
	pub shadows: Vec<(&'a DrawItem, f32)>,
}

/// What a clip's residency feedback has seen while its camera holds still: the view it drew (camera,
/// sizes, rasters) and the prepared parts that went through it. A later frame under the same view finds
/// most parts unchanged, the same preparation (render::prepared keeps an unchanged part's): its draws
/// make the fragments they made then, each picking the levels it picked, and a map's levels only
/// grow, so it needs no level it does not hold. The frame then skips the feedback and its wait for the
/// GPU (a 1440p map sim's frame waited 5.7 ms for it, every frame); the maps of the parts it has not
/// seen (moved, posed, new) are read whole.
#[derive(Default)]
#[doc(hidden)]
pub struct ClipResidency {
	seen: Mutex<Option<Seen>>,
	/// Cached `ViewGroups` for live views (`whole == true`) keyed by `PreparedPart::id`s, avoiding
	/// per-frame `residency_plan` + 484-material HashMap rebuilds once all maps are at base 0.
	#[doc(hidden)]
	pub whole: Mutex<Option<WholeCache>>,
}

#[doc(hidden)]
pub struct WholeCache {
	#[doc(hidden)]
	pub part_ids: Vec<u64>,
	#[doc(hidden)]
	pub guards: HashMap<usize, std::sync::Weak<MaterialBinding>>,
	#[doc(hidden)]
	pub groups: Arc<HashMap<usize, wgpu::BindGroup>>,
}

struct Seen {
	view: Vec<u32>,
	/// By address, held so that no other part takes its address meanwhile
	parts: HashMap<usize, Arc<super::super::prepared::PreparedPart>>,
}

/// The views' cameras, sizes and rasters, as bits.
fn view_key(plans: &[ViewPlan]) -> Vec<u32> {
	let mut key = Vec::new();
	for plan in plans {
		let camera = &plan.camera;
		key.extend(camera.eye.to_array().map(f32::to_bits));
		key.extend(camera.world.to_cols_array().map(f32::to_bits));
		key.extend([camera.fov.to_bits(), camera.near.to_bits(), plan.render.0, plan.render.1, plan.rasters.len() as u32]);
		for raster in &plan.rasters {
			key.extend([raster.width, raster.height, raster.samples]);
		}
	}
	key
}

/// The index of `draw` among `prepared`'s draws (each raster's draws borrow them).
fn draw_index(prepared: &Prepared, draw: &DrawItem) -> usize {
	(std::ptr::from_ref(draw) as usize - prepared.draws.as_ptr() as usize) / std::mem::size_of::<DrawItem>()
}

impl ClipResidency {
	/// Whether an earlier frame's feedback is kept (its view may be this frame's).
	#[doc(hidden)]
	pub fn has_seen(&self) -> bool {
		self.seen.lock().is_some()
	}

	/// The maps of the plans' draws whose parts the feedback has not seen under this view, or `None`
	/// when it drew another view (or none).
	#[doc(hidden)]
	pub fn unseen_maps(&self, prepared: &Prepared, plans: &[ViewPlan]) -> Option<std::collections::HashSet<u32>> {
		let seen = self.seen.lock();
		let seen = seen.as_ref().filter(|seen| seen.view == view_key(plans))?;
		let mut maps = std::collections::HashSet::new();
		for draw in plans.iter().flat_map(|plan| plan.rasters.iter().flat_map(|raster| &raster.draws)) {
			let part = &prepared.parts[prepared.draw_parts[draw_index(prepared, draw)] as usize];
			if !seen.parts.contains_key(&(Arc::as_ptr(part) as usize)) {
				maps.extend(draw.material.maps.iter().flatten().filter(|map| map.id != 0).map(|map| map.id));
			}
		}
		Some(maps)
	}

	/// The plans' parts have gone through a feedback under their view (or `keep` is off: the next
	/// frame draws another view, and nothing is kept).
	#[doc(hidden)]
	pub fn saw(&self, prepared: &Prepared, plans: &[ViewPlan], keep: bool) {
		let mut seen = self.seen.lock();
		if !keep {
			*seen = None;
			return;
		}
		let mut parts = HashMap::new();
		for draw in plans.iter().flat_map(|plan| plan.rasters.iter().flat_map(|raster| &raster.draws)) {
			let part = &prepared.parts[prepared.draw_parts[draw_index(prepared, draw)] as usize];
			parts.entry(Arc::as_ptr(part) as usize).or_insert_with(|| part.clone());
		}
		*seen = Some(Seen { view: view_key(plans), parts });
	}
}

/// The material bind groups of a render's draws, with the levels their maps hold now.
#[derive(Clone)]
#[doc(hidden)]
pub struct ViewGroups {
	#[doc(hidden)]
	pub groups: Arc<HashMap<usize, wgpu::BindGroup>>,
}

impl ViewGroups {
	/// None: for views that bind no material (their layers alone, `ViewRequest::layers_only`).
	pub fn none() -> Self {
		Self { groups: Arc::new(HashMap::new()) }
	}

	/// The bind group of a material the views draw.
	pub fn of(&self, material: &MaterialBinding) -> &wgpu::BindGroup {
		&self.groups[&(std::ptr::from_ref(material) as usize)]
	}

	/// The bind group of a material, when the views or their shadow maps draw it.
	pub fn get(&self, material: &MaterialBinding) -> Option<&wgpu::BindGroup> {
		self.groups.get(&(std::ptr::from_ref(material) as usize))
	}
}

/// What a render's residency did: its time, the feedback's, and the maps it read and their bytes.
#[derive(Default)]
#[doc(hidden)]
pub struct Report {
	pub ms: f64,
	pub feedback_ms: f64,
	pub read: usize,
	pub read_bytes: u64,
	/// A live view's reads the GPU had no room for, left at the levels they hold ([`super::ClipKept::live`])
	pub refused: Vec<String>,
}

/// A part's id in [`WholeCache::part_ids`] whose maps a full GPU left short: looked at again next frame.
#[doc(hidden)]
pub const UNREAD: u64 = u64::MAX;

/// Whether the views could sample much less of their material maps than whole: an estimate from
/// the sphere round what each draw draws, seen from each view (a mesh's or decal's map spread once
/// across it, a material's tiled by its studs per tile), [`MARGIN`] levels and one more finer than
/// that; maps no view sees save all. Else the maps go up whole as the parts are prepared, without
/// the feedback's wait (a map's gameplay views and clips sample 92 % of theirs), as the meshes
/// do (read at the views instead, after the other targets and buffers, they took GPU memory blocks
/// of their own: 40-60 MB more).
#[doc(hidden)]
pub fn worth_feedback(draws: &[DrawItem], instances: &[super::super::InstanceData], views: &[ViewRequest], bounds: Option<(glam::Vec3, glam::Vec3)>, from: u64) -> bool {
	// views under levels of detail draw other triangles than a feedback would see: maps whole
	if !enabled() || views.is_empty() || views.iter().any(|view| view.lod.is_some() || view.quality.is_some()) {
		return false;
	}
	// per map: its whole bytes, coarsest allowed level and the finest level estimated
	let mut finest: HashMap<u32, (u64, u32, u32)> = HashMap::new();
	for draw in draws {
		for map in draw.material.maps.iter().flatten().filter(|map| map.id != 0 && map.held().is_none_or(|held| held.base > 0)) {
			finest.entry(map.id).or_insert((map.full_bytes, map.max_base(), u32::MAX));
		}
	}
	for view in views {
		let (width, height) = (view.width.max(1), view.height.max(1));
		let camera = view.camera.place(bounds, width, height);
		let focal = (height * view.supersample.clamp(1, 4)) as f32 * 0.5 / (camera.fov.to_radians() * 0.5).tan();
		let frustum = super::super::culling::Frustum::new(camera.view_projection(width as f32 / height as f32));
		for draw in draws.iter().filter(|draw| draw.in_frustum(&frustum)) {
			// what it draws (a decal's sphere is its part's centre alone)
			let (center, radius) = draw.drawn_bounds.sphere();
			let distance = (center.distance(camera.eye) - radius).max(camera.near);
			let instance = &instances[draw.instance as usize];
			let tiled = instance.flags[1] & super::super::TEX_MATERIAL != 0;
			for map in draw.material.maps.iter().flatten() {
				let Some(entry) = finest.get_mut(&map.id) else { continue };
				let side = map.width.max(map.height) as f32;
				let texels_per_pixel = if radius <= 0.0 {
					0.0
				} else if tiled && !draw.decal {
					side / instance.size[3].max(1e-3) * distance / focal
				} else {
					side * distance / (2.0 * radius * focal)
				};
				let level = if texels_per_pixel > 1.0 { texels_per_pixel.log2().floor() as u32 } else { 0 };
				entry.2 = entry.2.min(level);
			}
		}
	}
	let total: u64 = finest.values().map(|(bytes, ..)| bytes).sum();
	let saved: u64 = finest
		.values()
		.map(|&(bytes, max_base, level)| {
			let base = if level == u32::MAX { max_base } else { level.saturating_sub(MARGIN + 1).min(max_base) };
			bytes - (bytes >> (2 * base.min(16)))
		})
		.sum();
	saved >= from && saved * 4 >= total
}

#[doc(hidden)]
pub type PlannedBases<'a> = (Vec<&'a MaterialBinding>, Vec<(&'a Arc<GpuTexture>, u32)>);
