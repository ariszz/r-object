//! What a scene costs Roblox to draw from a camera: draw calls and triangles per render pass as
//! Roblox's own counters report them (`Stats.SceneDrawcallCount`, the Shift+F2 render stats,
//! `SceneAnalysisService:GetTriangleCompositionAsync`), the batches behind them, and what would cut
//! them most.
//!
//! Roblox draws its world in batches: every copy of one geometry with one appearance is one draw call
//! however many there are, however far apart and whatever their colours, sizes or rotations; most of
//! a map's draw calls come from what splits batches. The rules here were measured in the capture
//! Studio against those counters, one property at a time (notes/cost.md has each measurement), and
//! `r-object cost --studio` checks a whole scene's views against them.

pub mod agent;
pub mod attribute;
mod canvas;
pub use r_object_scene::cost::cull;
pub use r_object_extract::cost::edits;
pub mod findings;
pub mod grid;
pub use r_object_extract::cost::ids;
pub mod images;
pub mod levels;
pub mod loading;
pub mod memory;
pub use r_object_scene::cost::meshes;
mod motion;
mod order;
pub mod pixels;
pub mod prices;
pub mod report;
mod slices;
pub mod timeline;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use rayon::prelude::*;

use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::render::camera::Camera;
use crate::scene::character::Characters;
use crate::scene::extract::{GLASS, Undrawn, blank_decals, mesh_type};
use crate::scene::load::Document;
use crate::scene::playback::StreamShare;
use crate::scene::{Geometry, Part, Scene, props};
use canvas::{Area, Measurements, Reach, both};
use cull::{Culler, world_box};
use meshes::Meshes;
use slices::Pictures;

#[doc(hidden)]
pub use r_object_scene::cost::in_scene;
#[doc(hidden)]
pub use r_object_scene::cost::in_draw;
pub(crate) use in_scene::FORCEFIELD;
pub(crate) use in_draw::{ALPHA_TRANSPARENCY, Occluder};
#[cfg(test)]
pub(crate) use in_draw::{occluding_for, triangles_box};
use in_draw::occluder_shape;
/// `Enum.Material.Plastic` and SmoothPlastic
const PLASTIC: u32 = 256;
const SMOOTH_PLASTIC: u32 = 272;
/// Roblox's own weighting of a draw call against triangles (its Studio assistant's scene-analysis
/// skill: "each draw call costs roughly the equivalent of 20,000 triangles"): how opportunities rank.
pub const TRIANGLES_PER_DRAW: f64 = 20_000.0;
/// The level of detail an item draws from a camera at `eye` with a vertical field of view of `fov`
/// degrees, and its triangles there (crate::lod: by the distance to its box, Performance taking its
/// whole chain, Automatic its high-quality levels; a Performance mesh without a chain the levels
/// Roblox made for it, where its level-of-detail representation did not load). Roblox's cloud levels of detail (Workspace
/// MeshStreamingAndImprovedLods) replace this where enabled; many live places have it Disabled.
fn item_level(item: &Item, eye: Vec3, fov: f32) -> (usize, u64) {
	level_under(item, item.lod, eye, fov)
}

/// [`item_level`] under another fidelity's rule.
fn level_under(item: &Item, rule: Option<ItemLod>, eye: Vec3, fov: f32) -> (usize, u64) {
	let Some(rule) = rule else { return (0, u64::from(item.triangles[0])) };
	let (low, high) = item.level_bounds.unwrap_or(item.bounds);
	at_level(item, rule, crate::lod::level_at(crate::lod::box_distance(eye, low, high), fov))
}

/// The level of detail an item draws at where `level` is asked for, and its triangles there.
fn at_level(item: &Item, rule: ItemLod, level: usize) -> (usize, u64) {
	if item.triangles.len() < 2 && rule.fidelity == crate::lod::PERFORMANCE {
		return (level, (f64::from(item.triangles[0]) * f64::from(crate::lod::RUNTIME_LEVELS[level])).round() as u64);
	}
	let level = crate::lod::fidelity_level(rule.fidelity, level, item.triangles.len(), rule.high_quality);
	(level, u64::from(item.triangles[level]))
}

/// Counts for one mesh. A layer sums them in u64.
struct MapTriangles {
	sun: [u32; motion::STEPS],
	lamps: [u32; 3],
}

impl MapTriangles {
	fn same(sun: [u32; motion::STEPS]) -> Self {
		Self { sun, lamps: [sun[0], sun[1], sun[2]] }
	}

	fn fixed(count: u32) -> Self {
		Self::same([count; motion::STEPS])
	}
}

/// Performance uses its own levels in the camera but casts the Automatic mesh in the sun's maps
/// (same asset in all three fidelities, Studio 0.751). Keep local lights on their own steps.
fn in_maps(item: &Item, part: &Part, meshes: &Meshes) -> MapTriangles {
	let Some(rule) = item.lod else { return MapTriangles::fixed(item.triangles[0]) };
	let mut maps = MapTriangles::same(std::array::from_fn(|level| at_level(item, rule, level).1 as u32));
	if rule.fidelity == crate::lod::PERFORMANCE {
		maps.sun = if let Some(stats) = meshes.of(&part.geometry).filter(|stats| !stats.lods.is_empty()) {
			std::array::from_fn(|step| stats.lods[crate::lod::fidelity_level(crate::lod::AUTOMATIC, step, stats.lods.len(), stats.high_quality)])
		} else {
			[item.triangles[0]; motion::STEPS]
		};
	}
	maps
}

/// What a MeshPart's RenderFidelity takes of its chain (crate::lod).
#[derive(Clone, Copy, Debug)]
pub struct ItemLod {
	pub fidelity: u32,
	/// The file's high-quality levels (Automatic takes those)
	pub high_quality: u8,
}

/// Which of the two lists of see-through things a DepthOfFieldEffect makes Roblox draw a thing in (client 0.751): one
/// takes what is nearer than where the far blur is whole, the other what reaches past its start, so what lies between draws
/// twice (notes/cost.md "Under a DepthOfFieldEffect").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FarBlur {
	/// FocusDistance and InFocusRadius together, as depth along the view.
	start: f32,
	whole: f32,
}

impl FarBlur {
	fn new(start: f32) -> Self {
		let start = start.max(0.0);
		FarBlur { start, whole: (1280.0 * (start + 0.5)).sqrt() }
	}

	/// Whether a thing whose middle lies `depth` studs along the view and which reaches `radius` studs around it draws in
	/// the near list and in the far one. One wider than a third of the start's depth is always in the far one.
	fn lists(&self, depth: f32, radius: f32) -> (bool, bool) {
		(depth - radius < self.whole, depth + radius > self.start || radius * 3.0 > self.start)
	}
}

/// The cells of the world Roblox keeps its parts in ([`crate::lod::GROUP_CELL`]), each with the box round all that stand in
/// it.
#[derive(Default)]
struct Cells {
	index: HashMap<glam::IVec3, u32>,
	boxes: Vec<(Vec3, Vec3)>,
}

impl Cells {
	/// Adds a part to the cell of its middle (none for one that is not finite).
	fn add(&mut self, middle: Vec3, (low, high): (Vec3, Vec3)) -> Option<u32> {
		let index = *self.index.entry(crate::lod::group_cell(middle)?).or_insert_with(|| {
			self.boxes.push((low, high));
			self.boxes.len() as u32 - 1
		});
		let bounds = &mut self.boxes[index as usize];
		*bounds = (bounds.0.min(low), bounds.1.max(high));
		Some(index)
	}
}

/// A place in a depth-sorted list of see-through things, where only neighbours of one batch share a draw.
struct Sorted {
	depth: f32,
	/// Its label (`u32::MAX`: always alone), its level of detail and distance band, and the pass of a ForceField part.
	batch: (u32, u8, u8),
	item: usize,
	triangles: u64,
	/// Left out itself (out of view, hidden or too small), which still parts what sorts on either side of it, unless that is alike.
	left_out: bool,
	/// Drawn in the other list alone: it parts what sorts on either side of it, alike or not.
	elsewhere: bool,
	/// Drawn in the near list as well.
	again: bool,
}

/// The depth-sorted lists of a view: refracting Glass, what draws sharp, and what a far blur takes.
#[derive(Default)]
struct Lists {
	glass: Vec<Sorted>,
	near: Vec<Sorted>,
	far: Vec<Sorted>,
}

/// The box each item's distance band goes by ([`Analysis::distance_band`]): the one round everything whose middle is in its cell of
/// the world, whatever its batch and seen or not, the parts longer than a cell and a half ([`crate::lod::LARGEST`]) by themselves (client
/// 0.751: a block's draws followed a Wood block's place in its cell, and the invisible parts of five maps count; notes/cost.md "A client's
/// levels"). `standing`: the middle and box of every part that stands still.
fn band_boxes(items: &[Item], standing: &[(Vec3, (Vec3, Vec3))]) -> Vec<(Vec3, Vec3)> {
	let group = |middle: Vec3, (low, high): (Vec3, Vec3)| Some((crate::lod::group_cell(middle)?, (high - low).cmpgt(crate::lod::LARGEST).any()));
	let mut boxes: HashMap<(glam::IVec3, bool), (Vec3, Vec3)> = HashMap::new();
	for &(middle, bounds) in standing {
		if let Some(group) = group(middle, bounds) {
			let entry = boxes.entry(group).or_insert(bounds);
			*entry = (entry.0.min(bounds.0), entry.1.max(bounds.1));
		}
	}
	items.iter().map(|item| group(item.center, item.bounds).and_then(|group| boxes.get(&group).copied()).unwrap_or(item.bounds)).collect()
}

/// The segments Roblox draws a Beam with from `eye`: all of them while its farther end is within 200 studs, then fewer,
/// falling to a tenth at 920 studs, at least one (Studio 0.751 Scene Analysis, two triangles a segment: a 40-segment
/// beam at 150, 200, 450, 600, 750, 825, 900 and 1,000 studs read 80, 78, 54, 38, 24, 16, 8 and 8 triangles, a
/// 10-segment one at 300, 600 and 900 read 16, 8 and 2, zoom made no difference, and a beam running 600 studs off
/// to the side took its far end's count). For straight beams keep the length limit (client 0.751: of 10 segments a
/// beam 0.05, 0.1, 0.2 and 0.5 studs long drew 1, 2, 4 and 10).
fn beam_segments(beam: &crate::scene::beams::Beam, eye: Vec3) -> u32 {
	if beam.curve_size0 != 0.0 || beam.curve_size1 != 0.0 {
		// Studio 0.751: all 62 curved probes match the ribbon's row spacing, including a half-stud
		// bow at Y = 40031.75 where rounding the world positions to f32 costs one more interval.
		use crate::render::beams::{bezier, control, kept_rows, lod_segments};
		let points = control(beam);
		let segments = lod_segments(beam.segments, points[0], points[3], eye);
		let rows: Vec<_> = (0..=segments).map(|i| bezier(points, i as f32 / segments as f32)).collect();
		return (kept_rows(&rows).count() - 1) as u32;
	}
	let far = eye.distance(Vec3::from(beam.attachment0.translation)).max(eye.distance(Vec3::from(beam.attachment1.translation)));
	let share = ((1000.0 - far) / 800.0).clamp(0.1, 1.0);
	let steps = (beam_length(beam) / 0.05 + 0.01) as u32;
	((beam.segments.max(1) as f32 * share).floor() as u32).min(steps).max(1)
}

/// The length of a straight Beam; of a curved one the most it can be.
fn beam_length(beam: &crate::scene::beams::Beam) -> f32 {
	(beam.attachment1.translation - beam.attachment0.translation).length() + beam.curve_size0.abs() + beam.curve_size1.abs()
}

/// Skinned meshes outside a Humanoid's model batch per cube of this many studs (cost-probes k2).
const SKINNED_CELL: f32 = 128.0;
/// Bones a FastCluster holds: a part takes one, each Bone under it one more (cost-probes m11, m12).
const CLUSTER_BONES: u32 = 72;

/// Roblox's render passes, as `SceneAnalysisService:GetTriangleCompositionAsync` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Pass {
	Opaque,
	Transparent,
	Particles,
	#[serde(rename = "UI")]
	Ui,
	Sky,
	Cloud,
	GenericPostProcess,
	/// Left out of `total`: Roblox caches shadow maps, and its guidance leaves them out of budgets.
	Shadows,
	/// The ScreenGuis, left out of `total`: Roblox counts 2D UI apart from the scene (`Stats.UI2DDrawcallCount`).
	#[serde(rename = "UI2D")]
	Ui2d,
}

impl Pass {
	pub fn name(self) -> &'static str {
		match self {
			Pass::Opaque => "Opaque",
			Pass::Transparent => "Transparent",
			Pass::Particles => "Particles",
			Pass::Ui => "UI",
			Pass::Sky => "Sky",
			Pass::Cloud => "Cloud",
			Pass::GenericPostProcess => "GenericPostProcess",
			Pass::Shadows => "Shadows",
			Pass::Ui2d => "UI2D",
		}
	}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Count {
	pub draws: u64,
	pub triangles: u64,
}

// Terrain's Clouds finish in Transparent, alongside the batches of see-through objects.
const CLOUD_OVERLAY: Count = Count { draws: 1, triangles: 1 };

/// Work outside the batches, shared by the draw breakdown and per-instance attribution.
fn shared_passes(passes: &BTreeMap<Pass, Count>) -> impl Iterator<Item = (Pass, Count)> + '_ {
	passes.iter().filter_map(|(&pass, &count)| match pass {
		Pass::Sky | Pass::Cloud | Pass::Particles | Pass::GenericPostProcess => Some((pass, count)),
		Pass::Transparent if passes.contains_key(&Pass::Cloud) => Some((pass, CLOUD_OVERLAY)),
		_ => None,
	})
}

impl Count {
	pub fn add(&mut self, draws: u64, triangles: u64) {
		self.draws += draws;
		self.triangles += triangles;
	}

	/// Draw calls plus triangles at Roblox's weighting ([`TRIANGLES_PER_DRAW`]).
	pub fn weight(&self) -> f64 {
		self.draws as f64 + self.triangles as f64 / TRIANGLES_PER_DRAW
	}
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CostOptions {
	/// `Enum.Technology` to count for, the scene's Lighting's when absent (transparent Glass depends
	/// on it).
	pub technology: Option<u32>,
	/// Graphics quality level 1-21 (21 when absent, where most was measured), as a client draws it ([`levels`]).
	pub quality: Option<u32>,
	/// Client graphics slider bar 1-10 (`SavedQualityLevel`), mapped to engine quality 1-21 via
	/// [`crate::lod::client_to_engine_quality`] (an even spread: bar 3 -> engine 5, 1,600 studs).
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub client_quality: Option<u32>,
	/// Frustum culling only.
	pub no_occlusion: bool,
	/// Every mesh at full detail, as Studio draws at MeshPartDetailLevel Level00 (`cost --check` without `--lod`
	/// sets it; a fresh Studio profile starts at DistanceBased);
	/// otherwise each MeshPart at the level of detail its distance and RenderFidelity give
	/// (crate::lod: Performance its whole chain past 250, 500, 2,000 and 3,000 studs to its box at a
	/// 70-degree field of view, Automatic its high-quality levels).
	pub full_detail: bool,
	/// The triangles Roblox draws each mesh with, by its asset id, under 250 studs and from 250, 500, 2,000 and 3,000
	/// (`r-object cost --mesh-levels`), in place of what the mesh's file and RenderFidelity Automatic say ([`Meshes::with_levels`]).
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub mesh_levels: Option<std::collections::BTreeMap<String, Vec<u32>>>,
	/// Decimal asset ids explicitly omitted from playback. Their parts still move and have bounds.
	#[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
	pub excluded_meshes: std::collections::BTreeSet<String>,
	/// Images and texture packs the target client cannot load, even if the local asset cache has them.
	#[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
	pub excluded_textures: std::collections::BTreeSet<String>,
	/// Timeline only. Loaded mesh IDs and expected host counts to keep at Transparency 1.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub hold_hidden_meshes: Vec<(String, usize)>,
	/// With `r-object cost --check`: what the capture Studio's edit mode leaves out at `quality` is left out, which it counts with, not what a
	/// client does ([`levels`]).
	#[serde(default)]
	pub studio: bool,
	/// Batches, occluders used, missed occluders and tested groups listed per view in the job's report
	/// (24 when absent; cost.json lists every one).
	pub top: Option<usize>,
	/// No draw-call and heat images, only the numbers.
	pub no_images: bool,
	/// A grid run's cell size in studs (`r-object cost --grid`): its `grid<x>_<z>-<yaw>` views make
	/// `grid.json` and the grid pictures instead of an image per view.
	pub grid: Option<f32>,
	/// The area a grid run covers, as its report names it.
	pub grid_area: Option<String>,
	/// Write `items.json` (`r-object cost --items`): every item and, per view, the ones drawn (level,
	/// triangles) and the ones occlusion hides.
	pub items: bool,
	/// Estimate deduplicated mesh and texture memory in bytes (`r-object cost --memory`; off by default
	/// so runs that do not ask for memory read no textures and download no packs).
	pub memory: bool,
	/// Every emitter in `visible.fullest` (`r-object cost --all-emitters`), not the fullest few.
	pub all_emitters: bool,
	/// The cost loop (cost::agent): every view's work attributed to instances and priced in phone ms,
	/// the instance tree, ranked findings with their edits (`analysis.json`, `tree.json`,
	/// `analysis.txt`).
	pub attribute: bool,
	/// With `attribute`: count each view's pixels (a layers render of it): opaque pixels, blended
	/// layers and lights per instance.
	pub pixels: bool,
	/// `phone` or `desktop` (cost::prices::Preset): the device the pixels are counted for.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub preset: Option<String>,
	/// An explicit phone screen, using the view's size instead of the preset's fixed size.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub mobile: Option<prices::MobileScreen>,
	/// Pixels counted at this fraction of the preset's resolution each way (1: every pixel; the
	/// preset's own when absent: a third for the phone, a half for the desktop).
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub pixel_scale: Option<u32>,
	/// With `attribute`: `<view>.heat-cost.png`, `-overdraw`, `-lights` and `-density`.
	pub heat: bool,
	/// With `attribute`: edits to try (cost::edits), each trial costed against the same views.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub edits: Option<edits::EditsFile>,
	/// With `edits`: draw every view before and after, and report the pixels each trial changes.
	pub look: bool,
	/// With `edits`: write each trial's changes and the Lune scripts applying them here.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub export: Option<std::path::PathBuf>,
	/// With `attribute`: instances explained view by view.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub explain: Vec<String>,
	/// With `attribute`: limits per view (agent::Budget::parse).
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub budget: Option<String>,
	/// With `budget`: the run fails when a view is over it.
	pub fail_over_budget: bool,
	/// Multi-frame timeline costing (`--duration` or `--times`): steps a playback from one load and
	/// writes `timeline.json` and `analysis.txt`.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub timeline: Option<timeline::TimelineOptions>,
}

impl CostOptions {
	pub(crate) fn quality(&self) -> u32 {
		if let Some(bar) = self.client_quality {
			crate::lod::client_to_engine_quality(bar)
		} else {
			self.quality.unwrap_or(if self.mobile.is_some() { prices::Preset::PHONE_QUALITY } else { 21 }).clamp(1, 21)
		}
	}
}

/// What draws, as Roblox counts it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
	Part,
	Decal,
	Texture,
	Highlight,
	Emitter,
	Beam,
	Trail,
	Billboard,
	Surface,
	Adornment,
	NameTag,
	ScreenGui,
}

/// Which clusters a part's draws join.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cluster {
	/// The world's instanced batches.
	Static,
	/// A Humanoid's model (a FastCluster): its parts batch only with each other. The second field
	/// counts the clusters it fills before (72 bones each).
	Character(u32, u16),
	/// A skinned mesh outside a Humanoid: FastClusters by the cell it is in, 72 bones each.
	Skinned([i32; 3], u16),
}

impl Cluster {
	/// The same model or cell's cluster of this number (from 0).
	fn numbered(self, number: u16) -> Self {
		match self {
			Cluster::Static => Cluster::Static,
			Cluster::Character(id, _) => Cluster::Character(id, number),
			Cluster::Skinned(cell, _) => Cluster::Skinned(cell, number),
		}
	}
}

/// One thing Roblox draws: its batch (`label`, shared by everything that draws with it), its pass
/// and triangles, and where it is.
#[derive(Clone, Debug)]
pub struct Item {
	pub kind: Kind,
	pub pass: Pass,
	/// Index into [`Analysis::labels`]: items with one label are one batch; `None` draws alone.
	pub label: Option<u32>,
	/// Drawn sorted by depth with the transparent geometry: one label shares a draw only with what
	/// lies at the same depth along the view (ForceField, transparent parts holding decals,
	/// Highlights; notes/cost.md "Sorted").
	pub sorted: bool,
	/// Draw calls each batch of it makes (2: ForceField, transparent Glass under Unified or below
	/// quality 16; 12: a SelectionBox).
	pub draws: u32,
	/// Triangles per level of detail (one entry: no chain), each draw's.
	pub triangles: Vec<u32>,
	/// A MeshPart whose level of detail steps down with distance (its fidelity's hold on its chain);
	/// `None`: always full detail.
	pub lod: Option<ItemLod>,
	/// The box its level goes by: the one round its batch's copies in its cell ([`crate::lod::group_boxes`]),
	/// its own when absent.
	pub level_bounds: Option<(Vec3, Vec3)>,
	/// The middle and the size of the box in world axes round what a part draws: the quality leaves it out where that is
	/// too far or too small (crate::quality::drawn). `None` for what that does not leave out.
	pub cull: Option<(Vec3, Vec3)>,
	/// The box around it in the world, which the view takes it by.
	pub bounds: (Vec3, Vec3),
	/// The corners of a part's own box, turned as it is, by which it is hidden ([`Item::tested`]).
	pub corners: Option<[Vec3; 8]>,
	pub center: Vec3,
	/// What it sorts by among the see-through things: of a part and its decals the middle of the mesh it draws, which a
	/// SpecialMesh's Offset moves off the part's.
	pub middle: Vec3,
	/// Index into `scene.parts` (parts, their decals and Highlights).
	pub part: Option<usize>,
	pub path: String,
	/// The geometry and appearance parts of the label (opportunities compare them).
	pub geometry: Option<u32>,
	pub appearance: Option<u32>,
	pub transparent: bool,
	pub cluster: Cluster,
	/// Range limit. For a BillboardGui measure depth to its anchor along the view axis,
	/// for a SurfaceGui or a Humanoid's name the straight line to it.
	pub max_distance: f32,
	/// Left out of occlusion culling (AlwaysOnTop Highlights, what a Highlight covers and the shapes no wall hides; GUIs and
	/// adornments are left out by their kind).
	pub always: bool,
	/// Every draw of it is wasted: nothing of it shows (a Beam or emitter at Transparency 1, a Beam
	/// of width 0).
	pub invisible: bool,
	/// A FastCluster's (a Humanoid's model, skinned meshes' cell) box: the cluster is culled as one.
	pub cluster_bounds: Option<(Vec3, Vec3)>,
	/// Drawn in the depth-sorted queue of transparent things, where only consecutive items of one
	/// batch share a draw (m10): transparent parts, decals on transparent or invisible parts, every
	/// emitter, beam and trail, GUIs and adornments not AlwaysOnTop; a ForceField part twice (its two
	/// passes, each a run of its own). Not a character's see-through parts.
	pub queued: u8,
	/// Refracting Glass: sorted among its like in a queue of its own.
	pub glass: bool,
	/// The cell of the world it stands in ([`Analysis::cells`]): a queued part or decal that is out of view still parts the runs
	/// around it while its cell is in view, an effect does not (hidden by what stands before it, either does).
	pub cell: Option<u32>,
}

/// The preceding row of an every-frame timeline. Only ordinary blocks have measured transitions.
/// The raw test decides the next row even when this row still draws a newly covered block.
#[derive(Default)]
struct BlockHistory {
	clear: HashSet<rbx_dom_weak::types::Ref>,
	unavailable: HashSet<rbx_dom_weak::types::Ref>,
}

/// A large solid part that never occludes, and why: what a block inside it would hide is what
/// [`OcclusionWork::missed`] reports. (Not cut-outs and slightly transparent parts: a block would
/// show through them.)
struct NotOccluder {
	part: Option<usize>,
	bounds: (Vec3, Vec3),
	cframe: glam::Affine3A,
	size: Vec3,
	reason: String,
	path: String,
}

/// Parts that never occlude, considered as missed occluders while they cover at least this share of
/// the view (smaller ones would hide little).
const MISSED_MIN_SHARE: f32 = 0.01;
/// Missed occluders tried per view, the largest on screen first.
const MISSED_PER_VIEW: usize = 12;
/// cost.json of more views than this is written compact (a grid's).
const PRETTY_VIEWS: usize = 64;

/// A scene prepared for the cost model: everything that draws, the occluders and the meshes.
pub struct Analysis {
	pub items: Vec<Item>,
	/// Item indices of depth-tested Highlight masks with an outline and no fill.
	outline_items: HashSet<usize>,
	pub labels: Vec<String>,
	/// The mesh behind a geometry label (its key in `meshes`), and whether it is a union's.
	pub geometry_meshes: HashMap<u32, (String, bool)>,
	occluders: Vec<Occluder>,
	not_occluders: Vec<NotOccluder>,
	pub meshes: Meshes,
	/// The characters (Humanoid models) by path.
	pub characters: Vec<String>,
	/// `Enum.Technology` counted for.
	pub technology: u32,
	pub quality: u32,
	pub clouds: bool,
	/// Whether Lighting holds an Atmosphere, which takes the sky's place: no Sky pass is counted.
	pub atmosphere: bool,
	/// The far blur of a DepthOfFieldEffect. None without one, without FarIntensity, or below the quality that draws it.
	pub far_blur: Option<FarBlur>,
	/// The boxes round all parts, invisible ones too, in each cell of the world.
	cells: Vec<(Vec3, Vec3)>,
	/// The box each item's distance band goes by ([`band_boxes`]).
	bands: Vec<(Vec3, Vec3)>,
	/// What its quality level draws.
	level: levels::Level,
	pub sun: Vec3,
	pub moon: Vec3,
	/// The sun's and moon's angular sizes in degrees (0: not shown).
	pub celestial: (f32, f32),
	pub warnings: Vec<String>,
	/// Workspace.MeshStreamingAndImprovedLods as the place sets it (Enabled ignores RenderFidelity).
	pub mesh_streaming: Option<u32>,
	/// Each item's [`tested_group`], found once for every view that tests it
	tested_groups: Vec<std::sync::OnceLock<String>>,
	/// The emitters' items (by index into `items`) with their particles, for the share of each view
	/// they cover, and the `CameraFollow` part each rides on (scene::follow).
	emitters: HashMap<usize, EmitterItem>,
	/// The emitters without a particle at this moment, switched off or not: where theirs would be, and which they are.
	idle_emitters: Vec<((Vec3, Vec3), Option<rbx_dom_weak::types::Ref>)>,
	/// The beams' and trails' items, for what their ribbons shade from each view.
	beams: HashMap<usize, crate::scene::beams::Beam>,
	trails: HashMap<usize, crate::scene::trails::Trail>,
	/// The SurfaceGuis' items with their face's centre and normal: each draws for an eye in front of its face only.
	surface_faces: HashMap<usize, (Vec3, Vec3)>,
	/// The BillboardGui each billboard item (one a texture run) is of, with the box round what it shows ([`shown`]).
	billboard_guis: HashMap<usize, (rbx_dom_weak::types::Ref, crate::scene::guis::BillboardGui, Option<BillboardReach>)>,
	/// The triangles of each billboard item whose GUI draws otherwise at another distance, by the studs a pixel is from there on ([`by_pixel`]): 0
	/// where the GUI has no such draw.
	billboard_steps: HashMap<usize, Vec<(f32, u32)>>,
	/// How many GUI pixels tall a view is.
	tall: f32,
	/// Each ScreenGui's, BillboardGui's and SurfaceGui's items ([`Quads`]).
	gui_items: HashMap<usize, GuiItem>,
	/// Each ScreenGui that drew, including those whose quads all joined another one's draw, and the looks its quads have, hashed ([`GuiTexture::look`]).
	screen_areas: HashMap<rbx_dom_weak::types::Ref, (crate::scene::guis::ScreenArea, Vec<u64>)>,
	/// The name tags' items (the name's, and apart the health bar's), for what a camera shows of them.
	name_tags: HashMap<usize, (crate::scene::guis::NameTag, bool)>,
	/// The parts under a Highlight that the scene leaves out as unseen, by their items.
	unseen: HashMap<usize, std::sync::Arc<Part>>,
	/// Those under none that have a Decal or Texture without an image, which draws and casts all the same.
	blank: Vec<std::sync::Arc<Part>>,
	/// Hosts left out of the replay's geometry, including the separate Decal pass in motion.
	excluded_parts: HashSet<rbx_dom_weak::types::Ref>,
}

/// An emitter's steady state, and the part following the camera it stands on, if any.
struct EmitterItem {
	/// Index in Scene::particles before skipping idle emitters.
	scene_index: usize,
	emitter: crate::scene::particles::ParticleEmitter,
	particles: Vec<crate::render::particles::Particle>,
	follow: Option<crate::scene::follow::Follow>,
}

impl EmitterItem {
	/// How many of the level's particles its stream asks for ([`StreamShare`]): none while it is switched off or stands still.
	fn stock(&self) -> f64 {
		if self.emitter.enabled && self.emitter.time_scale > 0.0 { self.emitter.stream_stock() } else { 0.0 }
	}

	/// The share its stream keeps in a view where one at the camera keeps `at_camera` ([`Analysis::streams_at`]).
	fn share(&self, at_camera: f64, eye: Vec3, offset: Vec3) -> f64 {
		if self.emitter.mount.is_some() {
			return 1.0;
		}
		StreamShare::for_rate(StreamShare::at(at_camera, self.distance(eye, offset)), f64::from(self.emitter.rate))
	}

	/// How far from a camera it stands, moved by `offset` (a CameraFollow part's).
	fn distance(&self, eye: Vec3, offset: Vec3) -> f32 {
		eye.distance(Vec3::from(self.emitter.cframe.translation) + offset)
	}

	/// The triangles of its particles in front of the camera, of its stream's the `share` ([`Self::share`]).
	fn front_triangles(&self, eye: Vec3, look: Vec3, offset: Vec3, share: f64) -> u64 {
		let front = self.particles.iter().filter(|p| (p.position + offset - eye).dot(look) > 0.0);
		if share >= 1.0 {
			return 2 * front.count() as u64;
		}
		let (streamed, burst) = front.fold((0u64, 0u64), |(streamed, burst), p| if p.rate { (streamed + 1, burst) } else { (streamed, burst + 1) });
		// a part of a particle counts as one for as many emitters as its share of one: many small streams keep their share together
		let part = (self.emitter.seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 11) as f64 / (1u64 << 53) as f64;
		2 * (burst + (streamed as f64 * share + part) as u64)
	}

	/// How many viewports' worth of blended pixels its particles shade from `camera`, moved by
	/// `offset` (a CameraFollow part's): the GPU's fill work for them, however transparent.
	fn fill(&self, camera: &Camera, aspect: f32, offset: Vec3) -> f32 {
		if offset == Vec3::ZERO {
			return crate::render::particles::shaded(&self.emitter, &self.particles, camera, aspect);
		}
		let mut emitter = self.emitter.clone();
		emitter.cframe.translation += glam::Vec3A::from(offset);
		let particles: Vec<_> = self.particles.iter().map(|particle| crate::render::particles::Particle { position: particle.position + offset, ..*particle }).collect();
		crate::render::particles::shaded(&emitter, &particles, camera, aspect)
	}
}

/// The box Roblox culls a Beam by, in the world: its two ends, grown every way by half the largest of Width0, Width1, CurveSize0
/// and CurveSize1 (client 0.751: where 25 beams left the view, each to four sides, to a twentieth of a stud).
/// Where the curve really runs, a curve that bends the other way (a CurveSize below 0), Segments, FaceCamera and ZOffset change
/// nothing.
fn beam_box(beam: &crate::scene::beams::Beam) -> (Vec3, Vec3) {
	let (a, b) = (Vec3::from(beam.attachment0.translation), Vec3::from(beam.attachment1.translation));
	let reach = Vec3::splat(beam.width0.max(beam.width1).max(beam.curve_size0).max(beam.curve_size1).max(0.0) * 0.5);
	(a.min(b) - reach, a.max(b) + reach)
}

/// What a beam or trail shades from a view, in viewports, as its ribbon's triangles land on screen.
fn ribbon_fill(vertices: &[crate::render::beams::BeamVertex], camera: &Camera, aspect: f32) -> f64 {
	let view = camera.view_projection(aspect);
	crate::render::particles::shaded_area(&view, vertices.chunks_exact(3).map(|t| [Vec3::from(t[0].position), Vec3::from(t[1].position), Vec3::from(t[2].position)])) as f64
}

#[derive(Default)]
struct Labels {
	names: Vec<String>,
	index: HashMap<String, u32>,
}

impl Labels {
	fn of_str(&mut self, label: &str) -> u32 {
		self.index.get(label).copied().unwrap_or_else(|| self.of(label.to_string()))
	}

	fn of(&mut self, label: String) -> u32 {
		if let Some(&index) = self.index.get(&label) {
			return index;
		}
		let index = self.names.len() as u32;
		self.names.push(label.clone());
		self.index.insert(label, index);
		index
	}
}

fn material_name(value: u32) -> String {
	props::enum_name("Material", value).map(str::to_string).unwrap_or_else(|| format!("Material {value}"))
}

fn face_name(face: u32) -> &'static str {
	["Right", "Top", "Back", "Left", "Bottom", "Front"].get(face as usize).copied().unwrap_or("?")
}

/// What a part draws, as a box of its own axes: its cframe and size, or with a SpecialMesh those of the mesh, which its Scale and
/// Offset take past the part (a FileMesh's from its file, in studs, and two studs each way where it names none, client 0.751; the others'
/// from the part's Size).
fn drawn_block(part: &Part, meshes: &Meshes) -> (glam::Affine3A, Vec3) {
	let Geometry::Special { mesh_type: kind, scale, offset, .. } = &part.geometry else {
		return (part.cframe, part.size);
	};
	let (low, high) = match (*kind, meshes.of(&part.geometry)) {
		(mesh_type::FILE_MESH, Some(stats)) => stats.bounds,
		(mesh_type::FILE_MESH, None) if meshless(part) => (Vec3::NEG_ONE, Vec3::ONE),
		(mesh_type::FILE_MESH, None) => return (part.cframe, part.size),
		_ => (part.size * -0.5, part.size * 0.5),
	};
	let (low, high) = (low * *scale, high * *scale);
	(part.cframe * glam::Affine3A::from_translation((low + high) * 0.5 + *offset), (high - low).abs())
}

/// Whether a part should show a mesh and names none: a MeshPart, or a SpecialMesh of MeshType FileMesh. Each draws a block, those of
/// every material together, apart from the other kind and from blocks (client 0.751).
fn meshless(part: &Part) -> bool {
	match &part.geometry {
		Geometry::Block => part.class == "MeshPart",
		Geometry::Special { mesh_type: mesh_type::FILE_MESH, mesh, .. } => mesh.is_none(),
		_ => false,
	}
}

/// The box in world axes round a drawn block ([`drawn_block`]), as [`Item::cull`] has it.
fn cull_box(cframe: &glam::Affine3A, size: Vec3) -> (Vec3, Vec3) {
	(Vec3::from(cframe.translation), crate::lod::world_size(cframe, size))
}

/// Whether no wall hides a part: a TrussPart, a Head, a CylinderMesh and a MeshPart that names no mesh draw behind one that hides every
/// other shape, their Decals too (client 0.751).
fn unhidden(part: &Part) -> bool {
	match part.geometry {
		Geometry::Block => meshless(part),
		Geometry::Truss { .. } => true,
		Geometry::Special { mesh_type: kind, .. } => matches!(kind, mesh_type::HEAD | mesh_type::CYLINDER_MESH),
		_ => false,
	}
}

/// What the Material of a part still tells apart where its SpecialMesh hides it, as a Head and a file's mesh do: ForceField, and Glass
/// while it is see-through (client 0.751); none where it shows.
fn hidden_material(part: &Part, document: &Document) -> Option<&'static str> {
	let Geometry::Special { mesh_type: kind, .. } = part.geometry else { return None };
	if (meshless(part) && part.texture.is_none()) || part.body_part.is_some() || !matches!(kind, mesh_type::HEAD | mesh_type::FILE_MESH) {
		return None;
	}
	// (the scene has such a part in the material it is drawn as)
	let own = part.referent.and_then(|referent| document.dom.get_by_ref(referent)).map_or(part.material, |own| props::enum_value(own, "Material", part.material));
	Some(match own {
		FORCEFIELD => " ForceField",
		GLASS if part.transparency > crate::scene::opaque_transparency(part) => " Glass",
		_ => "",
	})
}

/// A part's geometry as Roblox batches it: its shape, mesh, file mesh or union.
fn geometry_label(part: &Part) -> String {
	match &part.geometry {
		_ if meshless(part) => (if part.class == "MeshPart" { "Block of a MeshPart without a mesh" } else { "Block of a SpecialMesh without a mesh" }).into(),
		Geometry::Block => "Block".into(),
		Geometry::Ball => "Ball".into(),
		Geometry::Cylinder => "Cylinder".into(),
		Geometry::Wedge => "Wedge".into(),
		Geometry::CornerWedge => "CornerWedge".into(),
		Geometry::Truss { style } => format!("Truss {style} of {} segments", truss_segments(part)),
		Geometry::Cone => "Cone".into(),
		Geometry::MeshPart { mesh, .. } => format!("MeshPart {}", short(mesh)),
		Geometry::Special { mesh_type: kind, mesh, .. } => match (*kind, mesh) {
			(mesh_type::FILE_MESH, Some(mesh)) => format!("SpecialMesh {}", short(mesh)),
			// drawn with the parts of that shape, whatever the mesh's Scale and VertexColor (client 0.751)
			(mesh_type::BRICK | mesh_type::TORSO | mesh_type::BLOCK_MESH, _) => "Block".into(),
			(mesh_type::SPHERE, _) => "Ball".into(),
			(mesh_type::CYLINDER, _) => "Cylinder".into(),
			(mesh_type::WEDGE, _) => "Wedge".into(),
			(mesh_type::CORNER_WEDGE, _) => "CornerWedge".into(),
			// the upright cylinder, with neither the lying one nor a part's
			(mesh_type::CYLINDER_MESH, _) => "CylinderMesh".into(),
			(mesh_type::HEAD_WITHOUT_MESH, _) => "SpecialMesh FileMesh".into(),
			(kind, _) => format!("SpecialMesh {}", props::enum_name("MeshType", kind).unwrap_or("?")),
		},
		Geometry::Union { .. } => format!("Union {}", meshes::mesh_key(&part.geometry).unwrap_or_default()),
		Geometry::Collision { key, .. } => format!("Collision {key:016x}"),
	}
}

/// An asset as labels show it: its id alone (`rbxassetid://123` as `123`), other content as given.
fn short(uri: &str) -> String {
	let canonical = meshes::canonical(uri);
	canonical.strip_prefix("rbxassetid://").map(str::to_string).unwrap_or(canonical)
}

/// The Reflectance from which a Plastic or SmoothPlastic part batches apart from those without any (client 0.751: 0.01 beside
/// 0 one draw, 0.02 two, 0.2 beside 0.5 one): the first that is 4 of 255.
const REFLECTIVE: f32 = 4.0 / 255.0;

/// A part's appearance as Roblox batches it: a SurfaceAppearance's maps (which then decide alone:
/// Material and TextureID no longer split; its TexturePack only when it has no maps: a large place's
/// views with copies of one mesh whose packs differ matched Studio without them), else its material (and
/// MaterialVariant), texture and, of the plastics, whether it reflects; and whether a mesh is DoubleSided.
fn appearance_label(part: &Part, scene: &Scene, document: &Document) -> String {
	let sides = if part.double_sided { " double-sided" } else { "" };
	if let Some(sa) = &part.surface_appearance {
		let maps = [&sa.color_map, &sa.normal_map, &sa.roughness_map, &sa.metalness_map];
		if maps.iter().all(|map| map.is_none()) {
			// MeshParts with no mesh or maps batch by alpha mode on client 0.751 at Q5 and Q21.
			if meshless(part) && part.class == "MeshPart" && part.transparency == 0.0 && sa.texture_pack.is_none() && sa.emissive_mask.is_none() && sa.alpha_mode == ALPHA_TRANSPARENCY {
				return format!("SurfaceAppearance pack - transparency{sides}");
			}
			return format!("SurfaceAppearance pack {}{sides}", sa.texture_pack.as_deref().map(short).unwrap_or_else(|| "-".into()));
		}
		let maps: Vec<String> = maps.iter().map(|map| map.as_deref().map(short).unwrap_or_else(|| "-".into())).collect();
		return format!("SurfaceAppearance {}{sides}", maps.join("/"));
	}
	let hidden = hidden_material(part, document);
	let any = meshless(part) || (hidden.is_some() && part.texture.is_some());
	let mut label = if any { "any material".to_string() } else { material_name(part.material) };
	label.push_str(hidden.unwrap_or_default());
	if let Some(variant) = scene.materials.variant(part.material, &part.material_variant).filter(|_| !any) {
		// Two otherwise default Plastic variants with different names shared a draw, apart from bare Plastic (client 0.751).
		if part.material == PLASTIC
			&& part.class == "Part"
			&& matches!(part.geometry, Geometry::Block)
			&& part.transparency == 0.0
			&& variant.color_map.is_none()
			&& variant.normal_map.is_none()
			&& variant.roughness_map.is_none()
			&& variant.metalness_map.is_none()
			&& variant.emissive_mask.is_none()
			&& variant.texture_pack.is_none()
			&& variant.pattern == 0
			&& variant.alpha_mode == 3
			&& variant.studs_per_tile == 10.0
			&& variant.emissive_strength == 1.0
			&& variant.emissive_tint == Vec3::ONE
		{
			label.push_str(" default variant");
		} else {
			label.push_str(&format!(" ({})", variant.name));
		}
	}
	if let Some(texture) = &part.texture {
		label.push_str(&format!(" texture {}", short(texture)));
	}
	if !any && matches!(part.material, PLASTIC | SMOOTH_PLASTIC) && part.reflectance >= REFLECTIVE {
		label.push_str(" reflective");
	}
	label.push_str(sides);
	label
}

/// `Enum.SurfaceType`s that Roblox draws as cylinders on the face, and the triangles of each.
const HINGE: u32 = 6;
const MOTOR: u32 = 7;
const STEPPING_MOTOR: u32 = 8;
const CYLINDER_TRIANGLES: u32 = 96;

/// The surface types of a Plastic part's faces, but for the Smooth ones, as its batch takes them (client 0.751): two parts share
/// a draw only with the same type on the same face. So for a part's own shapes and the SpecialMeshes that show its surface; a Head,
/// a BlockMesh and a file's mesh do not, and in the other materials surface types split nothing. Decals on them split alike.
fn surface_types(part: &Part, scene: &Scene) -> String {
	let shows = match &part.geometry {
		Geometry::Block | Geometry::Ball | Geometry::Cylinder | Geometry::Wedge | Geometry::CornerWedge => true,
		Geometry::Special { mesh_type: kind, .. } => matches!(*kind, mesh_type::BRICK | mesh_type::SPHERE | mesh_type::CYLINDER | mesh_type::WEDGE | mesh_type::CORNER_WEDGE),
		_ => false,
	};
	if !shows || meshless(part) || part.material != PLASTIC || scene.materials.variant(part.material, &part.material_variant).is_some() {
		return String::new();
	}
	let named = |(face, &kind): (usize, &u32)| (kind != 0).then(|| format!(" {} {}", props::enum_name("SurfaceType", kind).unwrap_or("?"), face_name(face as u32)));
	part.surfaces.iter().enumerate().filter_map(named).collect()
}

/// The segments of two studs a truss is made of, along its longest side (its size is theirs: [`crate::scene::truss_box`]).
fn truss_segments(part: &Part) -> u32 {
	(part.size.max_element() / 2.0) as u32
}

/// Triangles of a truss of so many segments and an `Enum.Style` (client 0.751, 27 of 1 to 10 segments): one segment has the same
/// in every style, though two styles of it still draw apart.
fn truss_triangles(segments: u32, style: u32) -> u32 {
	let each = match style {
		// AlternatingSupports, BridgeStyleSupports
		0 if segments > 1 => 64,
		1 if segments > 1 => 48,
		_ => 32,
	};
	64 + each * segments
}

/// Triangles a part's shape draws (a1, g1), per level of detail for meshes.
fn part_triangles(part: &Part, meshes: &Meshes) -> Vec<u32> {
	match &part.geometry {
		// (a limb in another material or with Reflectance, client 0.751)
		Geometry::MeshPart { mesh, .. } if part.class == "Part" && mesh.starts_with("rbxasset://avatar/meshes/") && part.transparency <= crate::scene::opaque_transparency(part) && !(matches!(part.material, PLASTIC | SMOOTH_PLASTIC) && part.reflectance < REFLECTIVE) => vec![12],
		// Terrain's generated meshes have no asset key. Count the indices the renderer submits.
		Geometry::Collision { mesh, .. } if part.class == "Terrain" => vec![(mesh.indices.len() / 3) as u32],
		Geometry::Block => vec![12],
		Geometry::Truss { style } => vec![truss_triangles(truss_segments(part), *style)],
		Geometry::Cone => vec![64],
		Geometry::Ball => vec![432],
		Geometry::Cylinder => vec![96],
		Geometry::Wedge | Geometry::CornerWedge => vec![10],
		Geometry::Special { mesh_type: kind, .. } if *kind != mesh_type::FILE_MESH => match *kind {
			mesh_type::SPHERE => vec![432],
			mesh_type::HEAD => vec![846],
			mesh_type::CYLINDER | mesh_type::CYLINDER_MESH => vec![96],
			mesh_type::WEDGE | mesh_type::CORNER_WEDGE => vec![10],
			mesh_type::PRISM | mesh_type::PYRAMID | mesh_type::PARALLEL_RAMP | mesh_type::RIGHT_ANGLE_RAMP | mesh_type::HEAD_WITHOUT_MESH => vec![0],
			_ => vec![12],
		},
		Geometry::Special { mesh: None, .. } => vec![12],
		geometry => meshes.of(geometry).map_or_else(|| vec![0], |stats| match geometry {
			Geometry::MeshPart { fidelity: crate::lod::PERFORMANCE, .. } if !stats.performance.is_empty() => stats.performance.clone(),
			_ => stats.lods.clone(),
		}),
	}
}

/// What the analysis takes of one part alone, whatever stands around it: its boxes, triangles and labels.
#[derive(Debug, PartialEq)]
struct PartFacts {
	/// [`drawn_block`], the inverse of its cframe, and the boxes round it.
	drawn: (glam::Affine3A, Vec3),
	inverse: glam::Affine3A,
	bounds: (Vec3, Vec3),
	cull: (Vec3, Vec3),
	corners: [Vec3; 8],
	triangles: Vec<u32>,
	high_quality: u8,
	geometry: String,
	mesh_key: Option<String>,
	appearance: String,
	surfaces: String,
	cuts_out: bool,
	/// [`occluder_shape`] and the short name of its mesh, once asked for.
	occluder: std::sync::OnceLock<OccluderFacts>,
}

/// What [`occluder_shape`] gives.
type KeptShape = Result<(cull::Shape, Option<(u32, meshes::Detail)>), Option<String>>;

#[derive(Debug, PartialEq)]
struct OccluderFacts {
	shape: KeptShape,
	mesh: Option<String>,
}

impl PartFacts {
	fn of(part: &Part, scene: &Scene, document: &Document, meshes: &Meshes) -> Self {
		let drawn = drawn_block(part, meshes);
		let (cframe, size) = &drawn;
		Self {
			inverse: cframe.inverse(),
			bounds: world_box(cframe, *size),
			cull: cull_box(cframe, *size),
			corners: cull::box_corners(cframe, *size),
			triangles: part_triangles(part, meshes),
			high_quality: meshes.of(&part.geometry).map_or(0, |stats| stats.high_quality),
			geometry: geometry_label(part),
			mesh_key: meshes::mesh_key(&part.geometry),
			appearance: appearance_label(part, scene, document),
			surfaces: surface_types(part, scene),
			cuts_out: scene.materials.cuts_out(part),
			occluder: std::sync::OnceLock::new(),
			drawn,
		}
	}

	fn occluder(&self, part: &Part, meshes: &Meshes) -> &OccluderFacts {
		self.occluder.get_or_init(|| OccluderFacts {
			shape: occluder_shape(part, meshes),
			mesh: match &part.geometry {
				Geometry::MeshPart { mesh, .. } => Some(short(mesh)),
				_ => None,
			},
		})
	}
}

/// The [`PartFacts`] of the last scene analysed, for the parts the next one shares with it (a replay's frames share those that
/// nothing moves: [`crate::scene::extract::RootReuse`]). They hold while the place's materials and the job's options stay; a
/// mesh's own figures are those of its file.
#[derive(Default)]
pub(crate) struct KeptParts {
	/// `R_OBJECT_SCENE_REUSE=check`: what is kept is compared with what the part gives now.
	pub check: bool,
	materials: crate::scene::Materials,
	/// By the part's address, which it holds.
	last: HashMap<usize, (Arc<Part>, Arc<PartFacts>)>,
	now: HashMap<usize, (Arc<Part>, Arc<PartFacts>)>,
}

impl KeptParts {
	fn start(&mut self, scene: &Scene) {
		self.last = std::mem::take(&mut self.now);
		if self.materials != scene.materials {
			self.materials = scene.materials.clone();
			self.last.clear();
		}
	}

	fn of(&mut self, part: &Arc<Part>, scene: &Scene, document: &Document, meshes: &Meshes) -> Arc<PartFacts> {
		let at = Arc::as_ptr(part) as usize;
		let kept = self.last.remove(&at).or_else(|| self.now.get(&at).cloned());
		if self.check
			&& let Some((_, facts)) = &kept
		{
			let fresh = PartFacts::of(part, scene, document, meshes);
			if facts.occluder.get().is_some() {
				fresh.occluder(part, meshes);
			}
			assert!(**facts == fresh, "R_OBJECT_SCENE_REUSE=check: what is kept of {} is not what it gives now", part.path);
		}
		let (part, facts) = kept.unwrap_or_else(|| (part.clone(), Arc::new(PartFacts::of(part, scene, document, meshes))));
		self.now.insert(at, (part, facts.clone()));
		facts
	}
}

/// What a label says for the image of a Decal or Texture without one.
const NO_IMAGE: &str = "(no image)";

/// What a Decal or Texture shares its draw by: its class, its image, its face and of the part it lies on the geometry (`shape`), the
/// surface types a Plastic one shows, whether it is ForceField and whether it is see-through (client 0.751: no other material splits
/// them, and those on half see-through and on invisible parts draw together). A SpecialMesh's Head or file mesh takes a picture all
/// over, whatever the face, so there the face splits nothing.
fn decal_label(class: &str, image: &str, face: u32, part: &Part, shape: &str, scene: &Scene, document: &Document) -> String {
	let field = if part.material == FORCEFIELD || hidden_material(part, document) == Some(" ForceField") { " ForceField" } else { "" };
	let state = if part.transparency > crate::scene::opaque_transparency(part) { " transparent" } else { "" };
	let all_over = matches!(part.geometry, Geometry::Special { mesh_type: mesh_type::HEAD | mesh_type::FILE_MESH, .. });
	let face = if all_over { "any" } else { face_name(face) };
	format!("{class} {image} · {face} face · on {shape}{field}{}{state}", surface_types(part, scene))
}

/// What `scene` leaves out of the world, and Roblox keeps or draws ([`crate::scene::extract::undrawn`]).
pub(crate) fn undrawn(scene: &Scene, document: &Document) -> Undrawn {
	crate::scene::extract::undrawn(document, &scene.parts.iter().filter_map(|part| part.referent).collect())
}

/// The parts whose meshes the analysis of a scene needs: its own, and those left out that draw something.
pub(crate) fn meshed_parts(scene: &Scene, undrawn: &Undrawn) -> Vec<std::sync::Arc<Part>> {
	scene.parts.iter().chain(undrawn.parts.iter().filter_map(|part| part.part.as_ref())).cloned().collect()
}

/// Triangles a Decal or Texture on a face of a part draws: a MeshPart uses dominant box-face
/// assignment (d1: 100 meshes with a Top decal, 39 triangles each of 238; exact for uniformly scaled
/// MeshParts); Unions keep the positive-component rule because the renderer uses a non-dominant rule for
/// them and no Studio count is recorded. A SpecialMesh's Head (846) or FileMesh draws its whole mesh again
/// whatever the face, a ball or sphere mesh one of its six patches (72), a cylinder's end caps 24 and its
/// side faces 12; blocks, wedges and corner wedges 2 (Studio 0.751 Scene Analysis, one Decal at a time;
/// the FileMesh in client 0.751, on six faces of five meshes, with an image and without). A truss shows none, nor
/// does a MeshPart without a mesh; a FileMesh without one shows it on all of its block.
fn decal_triangles(part: &Part, face: u32, meshes: &Meshes) -> u32 {
	match &part.geometry {
		Geometry::MeshPart { .. } => meshes.of(&part.geometry).map(|stats| stats.facing[face.min(5) as usize]).unwrap_or(2),
		Geometry::Union { .. } => meshes.of(&part.geometry).map(|stats| stats.facing_positive[face.min(5) as usize]).unwrap_or(2),
		Geometry::Block if meshless(part) => 0,
		Geometry::Special { mesh_type: mesh_type::FILE_MESH, mesh: None, .. } => 12,
		Geometry::Special { mesh_type: mesh_type::FILE_MESH, .. } => meshes.of(&part.geometry).and_then(|stats| stats.lods.first().copied()).unwrap_or(2),
		Geometry::Special { mesh_type: mesh_type::HEAD, .. } => 846,
		Geometry::Ball | Geometry::Special { mesh_type: mesh_type::SPHERE, .. } => 72,
		// faces are NormalId values: 0 Right and 3 Left are a cylinder's end caps
		Geometry::Cylinder | Geometry::Special { mesh_type: mesh_type::CYLINDER | mesh_type::CYLINDER_MESH, .. } => {
			if face == 0 || face == 3 { 24 } else { 12 }
		}
		Geometry::Truss { .. } => 0,
		_ => 2,
	}
}

/// Whether Glass at a Transparency above 0 draws twice: always under Unified, under Future at
/// quality 14 and below (gl2: 1 draw at 16 to 21, 2 at 1 to 14).
fn glass_draws_twice(technology: u32, quality: u32) -> bool {
	match technology {
		3 | 4 => quality <= 15,
		_ => true,
	}
}

/// The Bones under a part (not those under parts inside it): each takes a bone of its FastCluster.
fn bones_under(document: &Document, referent: rbx_dom_weak::types::Ref) -> u32 {
	let mut bones = 0;
	let mut stack = vec![referent];
	while let Some(current) = stack.pop() {
		for &child in document.dom.get_by_ref(current).map(rbx_dom_weak::Instance::children).unwrap_or_default() {
			if let Some(instance) = document.dom.get_by_ref(child).filter(|child| !props::class_is_a(child.class.as_str(), "BasePart")) {
				bones += u32::from(instance.class == "Bone");
				stack.push(child);
			}
		}
	}
	bones
}

/// A FastCluster's number after the first, for its batch labels.
fn cluster_number(chunk: u16) -> String {
	if chunk == 0 { String::new() } else { format!(" (cluster {})", chunk + 1) }
}

/// Whether a client paints a part of a Humanoid's model into the one texture the character's body draws with, all such parts of it in
/// one draw (client 0.751, one character at a time, once its textures have come): of an R6 body of Parts without Reflectance the limbs in
/// the plastics and a head with a Head or a file's mesh on it, whatever its Material, picture and face, and the SpecialMeshes with a TextureId of
/// its Accessories, whatever their part's Material but ForceField, Reflectance and tint. MeshParts draw apart, and so does a SpecialMesh in no
/// Accessory.
fn painted(part: &Part, document: &Document) -> bool {
	if part.class != "Part" || part.material == FORCEFIELD || part.transparency > crate::scene::opaque_transparency(part) || part.surface_appearance.is_some() {
		return false;
	}
	// (the scene has a limb that is a plain block as the character's limb mesh)
	let limb = || body(part) && !is_head(part, document) && matches!(part.geometry, Geometry::MeshPart { .. }) && matches!(part.material, PLASTIC | SMOOTH_PLASTIC);
	painted_head(part, document) || limb() || worn(part, document)
}

/// A piece of an R6 body of Parts.
fn body(part: &Part) -> bool {
	part.body_part == Some(0) && part.reflectance < REFLECTIVE
}

fn is_head(part: &Part, document: &Document) -> bool {
	part.referent.and_then(|referent| document.dom.get_by_ref(referent)).is_some_and(|instance| instance.name == "Head")
}

/// Whether a part is a head that is [`painted`], its face with it.
fn painted_head(part: &Part, document: &Document) -> bool {
	body(part) && is_head(part, document) && matches!(part.geometry, Geometry::Special { mesh_type: mesh_type::HEAD | mesh_type::FILE_MESH, .. })
}

/// Whether a part is an Accessory's, with a file's mesh and a TextureId on it.
fn worn(part: &Part, document: &Document) -> bool {
	let holder = || document.dom.get_by_ref(document.dom.get_by_ref(part.referent?)?.parent());
	part.texture.is_some() && matches!(part.geometry, Geometry::Special { mesh_type: mesh_type::FILE_MESH, mesh: Some(_), .. }) && holder().is_some_and(|holder| props::is_a(holder, "Accoutrement"))
}

/// What one GUI quad draws with: Roblox starts a new draw where the texture changes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum GuiTexture {
	Plain,
	Image(String),
	ScrollBar(&'static str),
	/// A background or image with rounded corners: only one of the same size and radius shares its draw.
	Rounded(Box<GuiTexture>, String),
	/// Text of any font: the glyphs share one atlas.
	Glyphs,
	/// The large letters of a BillboardGui, of any font ([`Area::large_text`]).
	LargeGlyphs,
	/// The outlines of those letters.
	LargeOutlines,
	/// UIShadows, whatever their blur, spread and corners.
	Shadow,
	/// A UIStroke round a frame with an arc in a corner: only one of the same edges shares its draw.
	Ring(String),
	/// A gradient's UIStroke, a CanvasGroup's or a ViewportFrame's draw: it joins no other.
	Own,
	/// Where a draw ends whatever follows: round a gradient's object, and on a screen round a clipping frame's content.
	Break,
}

/// An interface's buffer holds the corners of 2,500 plain quads: what no longer fits begins the next one, and with it a draw, whatever drew before it.
/// Client 0.751: 2,500 plain quads are one draw and 2,559 two; 400 texts of 10 letters take two, 200 of 26 three and 400 five,
/// 200 of 130 quads eleven; 1,499 frames, one with a gradient and 1,500 more are four draws, not three.
const BUFFER: u32 = 10_000;

/// The corners of a UIShadow, whose quads share theirs, six by nine of them (client 0.751: fifty UIShadows are one draw, 159 two and 400 three,
/// so 134 to 158 fill a buffer).
const SHADOW_CORNERS: u32 = 70;

impl GuiTexture {
	/// Allow for shared corners on screens. World GUIs keep four per quad except for shadows.
	fn corners(&self, quads: &Quads, screen: bool) -> u32 {
		match self {
			GuiTexture::Shadow => quads.corners,
			GuiTexture::Own => quads.all * 4,
			_ if screen => quads.corners,
			_ => quads.all * 4,
		}
	}

	fn kind(&self) -> QuadKind {
		match self {
			GuiTexture::Plain | GuiTexture::Break => QuadKind::Plain,
			GuiTexture::Image(_) | GuiTexture::ScrollBar(_) => QuadKind::Picture,
			GuiTexture::Glyphs | GuiTexture::LargeGlyphs | GuiTexture::LargeOutlines => QuadKind::Letters,
			GuiTexture::Ring(_) | GuiTexture::Own => QuadKind::Own,
			GuiTexture::Shadow => QuadKind::Shadow,
			GuiTexture::Rounded(of, _) => of.kind(),
		}
	}

	/// What makes a draw's look, by which one after another of the same costs little: what joins no other draw looks alike all the same, and so do
	/// UIStrokes round frames of any size.
	fn look(&self) -> &GuiTexture {
		if matches!(self, GuiTexture::Ring(_)) { &GuiTexture::Own } else { self }
	}
}

/// The kinds of quads whose triangles cost the CPU differently on a screen ([`prices::Screens`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuadKind {
	Plain,
	/// Pictures and the pieces of scroll bars.
	Picture,
	Letters,
	/// UIStrokes, CanvasGroups, ViewportFrames and the pieces of a sliced picture with corners.
	Own,
	Shadow,
}

/// The GUI of one draw, the triangles that cost next to nothing and the ViewportFrames in it, and what else a ScreenGui's draw costs by.
struct GuiItem {
	gui: rbx_dom_weak::types::Ref,
	soft: u32,
	viewports: u32,
	screen: Option<ScreenDraw>,
}

/// What a draw on a screen costs by ([`prices::Screens`]).
#[derive(Clone, Copy, Debug)]
struct ScreenDraw {
	kind: QuadKind,
	pixels: f64,
	gradient_pixels: f64,
	/// Whether no draw before it looks the same, whatever ScreenGui they are of, and whether one of the last two does.
	first: bool,
	again: bool,
	/// Whether its corners are rounded.
	rounded: bool,
	/// The objects with a UIGradient in it.
	gradients: u32,
}

/// Quads that draw together, and how many of them cost the CPU next to nothing: those that soften the edges of what is turned
/// ([`softened`]), and most of a UIShadow's. `viewports`: the ViewportFrames among them. `gradients`: the objects with a UIGradient that begin
/// among them. `reach`: the box they lie in on their canvas.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Quads {
	all: u32,
	/// Buffer space on a screen, independent of the two triangles per quad.
	corners: u32,
	pixels: f64,
	gradient_pixels: f64,
	soft: u32,
	viewports: u32,
	gradients: u32,
	reach: Option<Reach>,
}

impl Quads {
	/// `own` quads in a box of the canvas, with four more round each where their edges are `softened`.
	fn of(own: u32, softened: bool, reach: Reach) -> Self {
		let soft = if softened { 4 * own } else { 0 };
		// A softened box has four inner and four outer corners for its five quads.
		let corners = if softened { 8 * own } else { 4 * own };
		Self { all: own + soft, corners, soft, pixels: 0.0, gradient_pixels: 0.0, viewports: 0, gradients: 0, reach: Some(reach) }
	}

	fn covering(self, pixels: f64) -> Self {
		Self { pixels, ..self }
	}
}

impl std::ops::AddAssign for Quads {
	fn add_assign(&mut self, other: Self) {
		self.all += other.all;
		self.corners += other.corners;
		self.pixels += other.pixels;
		self.gradient_pixels += other.gradient_pixels;
		self.soft += other.soft;
		self.viewports += other.viewports;
		self.gradients += other.gradients;
		self.reach = both(self.reach, other.reach);
	}
}

/// The quads of each draw of a BillboardGui's or SurfaceGui's content, two triangles a quad: its quads in the order
/// they draw, one draw per run of one texture (Studio 0.751 Scene Analysis "UI": ten frames one draw of twenty
/// triangles, a frame and a label two, three images of one picture one and of three pictures three, two triangles
/// a glyph and none a space, two fonts one draw), ended round an object with a UIGradient. A shown background's border is four quads more. Text with a
/// TextStrokeTransparency draws each glyph five times; a UIStroke draws the glyphs again with their text (before it and apart where
/// they are large, [`Area::large_text`]), or round a frame a draw of its own of four or eight quads ([`gui_strokes`]). A sliced image draws up to nine ([`slices`]). An object turned off the canvas's axes draws five quads for each of
/// its own ([`softened`]). A CanvasGroup adds a quad for its picture. Whether its content counts depends on the GUI. What stands out of its `canvas` (its GUI pixels
/// across and down) draws nothing ([`canvas`]).
fn gui_runs(document: &Document, root: rbx_dom_weak::types::Ref, canvas: &Area) -> Vec<Quads> {
	texture_runs(false, ordered_quads(document, root, false, 0.0, canvas).into_iter().map(|quad| (0, quad))).into_iter().map(|(_, _, count)| count).collect()
}

/// The shown quads of a GUI, or of a CanvasGroup turned by `turned` degrees, in the order they draw: `area` is where what is in it
/// stands.
fn ordered_quads(document: &Document, root: rbx_dom_weak::types::Ref, screen: bool, turned: f32, area: &Area) -> Vec<(i32, GuiTexture, Quads)> {
	let global = document.dom.get_by_ref(root).is_some_and(|gui| props::enum_value(gui, "ZIndexBehavior", 1) == 0);
	let mut quads = Vec::new();
	gui_quads(document, root, global, screen, turned, area, &mut quads);
	if global {
		quads.sort_by_key(|&(z, _, _)| z);
	}
	quads
}

/// A draw per run of one texture, ended at a `Break` and where an object no longer fits its buffer ([`BUFFER`]): the root its first quad came
/// under, its texture and its quads.
fn texture_runs(screen: bool, quads: impl Iterator<Item = (usize, (i32, GuiTexture, Quads))>) -> Vec<(usize, GuiTexture, Quads)> {
	let mut runs: Vec<(usize, GuiTexture, Quads)> = Vec::new();
	let mut broken = false;
	// the corners in the buffer so far
	let mut held = 0;
	for (root, (_, texture, mut count)) in quads {
		if texture == GuiTexture::Break {
			broken = true;
			continue;
		}
		let mut corners = texture.corners(&count, screen);
		if held + corners > BUFFER {
			(held, broken) = (0, true);
		}
		// (a text longer than a buffer takes as many as it needs)
		while corners > BUFFER {
			let pixels = count.pixels * f64::from(BUFFER / 4) / f64::from(count.all);
			let gradient_pixels = count.gradient_pixels * f64::from(BUFFER / 4) / f64::from(count.all);
			let part = Quads { all: BUFFER / 4, corners: BUFFER, soft: count.soft.min(BUFFER / 4), pixels, gradient_pixels, ..count };
			count.gradient_pixels -= gradient_pixels;
			corners -= BUFFER;
			count.corners = corners;
			count.pixels -= pixels;
			(count.all, count.soft, count.gradients) = (count.all - part.all, count.soft - part.soft, 0);
			runs.push((root, texture.clone(), part));
		}
		held += corners;
		match runs.last_mut() {
			Some((_, last, total)) if !broken && texture != GuiTexture::Own && *last == texture => *total += count,
			_ => runs.push((root, texture, count)),
		}
		broken = false;
	}
	runs
}

/// The children in drawing order and one place per GuiObject, including the hidden ones. Use the same layout for what
/// draws and what the client makes again on a change.
fn gui_children<'a, 'p>(document: &'a Document, instance: &'a rbx_dom_weak::Instance, global: bool, area: &Area<'p>, sizes: &mut Measurements) -> (Vec<&'a rbx_dom_weak::Instance>, std::vec::IntoIter<Area<'p>>) {
	let mut children: Vec<_> = instance.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).collect();
	let objects: Vec<_> = children.iter().copied().filter(|child| props::class_is_a(child.class.as_str(), "GuiObject")).collect();
	let mut places = area.place_with(document, &children, &objects, sizes);
	// Equal layout keys follow tree order, independently of sibling paint order.
	if !global && !children.is_sorted_by_key(|child| props::i32(child, "ZIndex", 1)) {
		let mut pairs: Vec<_> = objects.into_iter().zip(places).collect();
		pairs.sort_by_key(|(object, _)| props::i32(object, "ZIndex", 1));
		places = pairs.into_iter().map(|(_, place)| place).collect();
		children.sort_by_key(|child| props::i32(child, "ZIndex", 1));
	}
	(children, places.into_iter())
}

/// The shown quads under `referent`, each with its ZIndex: siblings in ZIndex order (Sibling behaviour), or the tree's
/// order for the caller to sort (Global). Draws also end round a gradient's object, on a screen round a clipping frame's content too,
/// each only where it draws anything, and a text's contextual UIStroke joins its glyphs (client 0.751, one case at a time). A
/// CanvasGroup on a Sibling screen draws one quad alone: the client keeps its picture. `turned`: how far the parents turn them, in degrees.
/// `area`: where they are placed.
fn gui_quads(document: &Document, referent: rbx_dom_weak::types::Ref, global: bool, screen: bool, turned: f32, area: &Area, quads: &mut Vec<(i32, GuiTexture, Quads)>) {
	let mut sizes = Measurements::default();
	// Keep the root mode when a group orders its children as siblings.
	let root = document.dom.get_by_ref(referent);
	let layers = GuiLayers {
		screen,
		group_contents: if screen {
			global
		} else {
			global || !root.is_some_and(|gui| gui.class == "BillboardGui" && props::bool(gui, "AlwaysOnTop", false))
		},
		surface_viewports: !screen && !global && root.is_some_and(|gui| gui.class == "SurfaceGui"),
	};
	let mut steps = vec![GuiStep::Under { holder: referent, global, turned, area: *area }];
	while let Some(step) = steps.pop() {
		let left = steps.len();
		match step {
			GuiStep::Under { holder, global, turned, area } => under(document, holder, global, turned, &area, &mut steps, &mut sizes),
			GuiStep::Object { object, at } => object_quads(document, object, layers, at, quads, &mut steps),
			GuiStep::Quads(more) => quads.extend(more),
			GuiStep::Group { object, turned, place, first } => {
				let (z, reach) = (props::i32(object, "ZIndex", 1), place.reach(turned));
				let content = texture_runs(screen, quads.split_off(first).into_iter().map(|quad| (0, quad)));
				for (_, _, quad_count) in content {
					quads.push((z, GuiTexture::Own, quad_count));
				}
				let layer = Quads::of(1, corner(document, object).is_none() && softened(turned), reach);
				quads.push((z, GuiTexture::Own, layer.covering(place.covered(reach))));
				gui_strokes(document, object, false, z, &place, reach, quads);
			}
			GuiStep::End { before, z } => end_apart(quads, before, z),
		}
		steps[left..].reverse();
	}
}

/// What [`gui_quads`] has left to do, the next last.
enum GuiStep<'a> {
	/// What `holder` holds.
	Under { holder: rbx_dom_weak::types::Ref, global: bool, turned: f32, area: Area<'a> },
	Object { object: &'a rbx_dom_weak::Instance, at: GuiPlace<'a> },
	Quads(Vec<(i32, GuiTexture, Quads)>),
	/// A CanvasGroup's own draws, its content's quads there from `first` on.
	Group { object: &'a rbx_dom_weak::Instance, turned: f32, place: Area<'a>, first: usize },
	/// [`end_apart`].
	End { before: usize, z: i32 },
}

/// Where an object is drawn: `turned` by its parents.
struct GuiPlace<'a> {
	global: bool,
	turned: f32,
	place: Area<'a>,
	/// Whether a grid or table layout sizes it, whatever its own Size
	laid_out: bool,
}

/// The steps of what `holder` holds, in the order it draws.
fn under<'a>(document: &'a Document, holder: rbx_dom_weak::types::Ref, global: bool, turned: f32, area: &Area<'a>, steps: &mut Vec<GuiStep<'a>>, sizes: &mut Measurements) {
	let Some(instance) = document.dom.get_by_ref(holder) else { return };
	let (children, mut places) = gui_children(document, instance, global, area, sizes);
	let laid_out = children.iter().any(|child| matches!(child.class.as_str(), "UIGridLayout" | "UITableLayout"));
	for object in children {
		if !props::class_is_a(object.class.as_str(), "GuiObject") {
			steps.push(GuiStep::Under { holder: object.referent(), global, turned, area: *area });
			continue;
		}
		let place = places.next().unwrap_or(*area);
		if props::bool(object, "Visible", true) {
			steps.push(GuiStep::Object { object, at: GuiPlace { global, turned, place, laid_out } });
		}
	}
}

/// Which render targets contribute their own content to the root's counters (client 0.751).
#[derive(Clone, Copy)]
struct GuiLayers {
	screen: bool,
	group_contents: bool,
	surface_viewports: bool,
}

/// An object's quads up to what it holds, and the steps of the rest.
fn object_quads<'a>(document: &'a Document, object: &'a rbx_dom_weak::Instance, layers: GuiLayers, at: GuiPlace<'a>, quads: &mut Vec<(i32, GuiTexture, Quads)>, steps: &mut Vec<GuiStep<'a>>) {
	let GuiLayers { screen, group_contents, surface_viewports } = layers;
	let GuiPlace { global, turned, place, laid_out } = at;
	let class = object.class.as_str();
	let z = props::i32(object, "ZIndex", 1);
	let turned = turned + place.rotation(object);
	let within = place.within(document, object, turned != 0.0);
	let reach = place.reach(turned);
	if class == "CanvasGroup" {
		if props::f32(object, "GroupTransparency", 0.0) < 1.0 && place.drawn() {
			if group_contents {
				// (a group draws what it holds in the order of its siblings)
				steps.push(GuiStep::Under { holder: object.referent(), global: false, turned, area: within });
			}
			steps.push(GuiStep::Group { object, turned, place, first: quads.len() });
		}
		return;
	}
	if !place.drawn() {
		steps.push(GuiStep::Under { holder: object.referent(), global, turned, area: within });
		return;
	}
	let shaded = has_gradient(document, object);
	let corner = corner(document, object).map(|radii| {
		if screen && let Some(size) = place.pixel_size() {
			let side = size[0].min(size[1]);
			let pixels = radii.map(|radius| (radius[0] * side + radius[1] * place.scale()).min(side * 0.5));
			format!("{pixels:?} {size:?}")
		} else {
			format!("{radii:?} {:?}", props::udim2(object, "Size"))
		}
	});
	let soft = !shaded && corner.is_none() && softened(turned);
	let drawn = |texture: GuiTexture| match &corner {
		Some(corner) => GuiTexture::Rounded(Box::new(texture), corner.clone()),
		None => texture,
	};
	for _ in 0..shadows(document, object) {
		quads.push((z, GuiTexture::Shadow, Quads { reach: Some(reach), ..SHADOW }));
	}
	let pixels = if screen { place.covered(reach) } else { 0.0 };
	let before = quads.len();
	if shaded {
		quads.push((z, GuiTexture::Break, Quads::default()));
	}
	let roomless = !laid_out && takes_no_room(document, object) && !place.lengths().iter().all(|v| v.is_some_and(|l| l > 0.0));
	// A borderless Sibling viewport submits one picture even when its image is clear.
	// Its opaque background is already in that picture.
	let viewport = class == "ViewportFrame" && !roomless;
	let composite = viewport && screen && !global && props::i32(object, "BorderSizePixel", 1) == 0;
	if !composite && props::f32(object, "BackgroundTransparency", 0.0) < 1.0 && !roomless {
		let border = if props::i32(object, "BorderSizePixel", 1) > 0 { 4 } else { 0 };
		quads.push((z, drawn(GuiTexture::Plain), Quads::of(1 + border, soft, reach).covering(pixels)));
	}
	if matches!(class, "ImageLabel" | "ImageButton")
		&& !roomless
		&& props::f32(object, "ImageTransparency", 0.0) < 1.0
		&& let Some(image) = slices::image(object)
	{
		match slices::quads(object, &image, &place) {
			1 => quads.push((z, drawn(GuiTexture::Image(image)), Quads::of(1, soft, reach).covering(pixels))),
			// rounded, each part draws by itself (client 0.751: nine draws of two triangles)
			parts if corner.is_some() => {
				for _ in 0..parts {
					quads.push((z, GuiTexture::Own, Quads::of(1, soft, reach).covering(pixels / f64::from(parts))));
				}
			}
			parts => quads.push((z, GuiTexture::Image(image), Quads::of(parts, soft, reach).covering(pixels))),
		}
	}
	if viewport {
		let image = props::f32(object, "ImageTransparency", 0.0) < 1.0;
		if composite || (screen && image) {
			quads.push((z, GuiTexture::Own, Quads { viewports: 1, pixels, ..Quads::of(1, soft, reach) }));
		} else if surface_viewports && image && props::f32(object, "BackgroundTransparency", 0.0) >= 1.0 {
			// Scene submission only. No screen viewport timing calibration for surfaces.
			quads.push((z, GuiTexture::Own, Quads::of(1, soft, reach)));
		}
	}
	let text_object = matches!(class, "TextLabel" | "TextButton" | "TextBox");
	if text_object {
		let (all, tagged) = visible_glyphs(object);
		let shown = if props::f32(object, "TextTransparency", 0.0) < 1.0 { all } else { 0 };
		// (a stroke draws at a Transparency of 1 too, and under a text that shows nothing)
		let stroke = strokes(document, object).find(|stroke| contextual(stroke));
		let outline = if stroke.is_some() { all } else { tagged.min(shown) };
		// one with a gradient draws by itself, and one of large letters with others such, before the text
		let large = place.large_text(document, object);
		let shaded = stroke.is_some_and(|stroke| has_gradient(document, stroke));
		let apart = large || shaded;
		let reach = place.text_reach(document, object);
		let pixels = if screen { place.letter_pixels(document, object, reach) } else { 0.0 };
		if apart && outline > 0 {
			let quads_drawn = Quads::of(outline, false, reach).covering(pixels * f64::from(outline));
			quads.push((z, if shaded { GuiTexture::Own } else { GuiTexture::LargeOutlines }, quads_drawn));
		}
		// On screen a plain contextual UIStroke replaces the native outline. Two letters
		// with both drew eight triangles, as with the UIStroke alone (client 0.751).
		let copies = if screen && stroke.is_some() && !shaded { 1 } else { text_copies(object) };
		let glyphs = shown * copies + if apart { 0 } else { outline };
		if glyphs > 0 {
			let quads_drawn = Quads::of(glyphs, false, reach).covering(pixels * f64::from(glyphs));
			quads.push((z, if large { GuiTexture::LargeGlyphs } else { GuiTexture::Glyphs }, quads_drawn));
		}
	}
	gui_strokes(document, object, text_object, z, &place, reach, quads);
	if shaded {
		if let Some((_, _, first)) = quads.get_mut(before + 1) {
			first.gradients = 1;
			// One CPU setup per object. Its layers can span textures and buffers.
			for (_, _, layer) in &mut quads[before + 1..] {
				layer.gradient_pixels = layer.pixels;
			}
		}
		end_apart(quads, before, z);
	}
	let clips = screen && props::bool(object, "ClipsDescendants", class == "ScrollingFrame");
	let before = quads.len();
	if clips {
		quads.push((z, GuiTexture::Break, Quads::default()));
	}
	steps.push(GuiStep::Under { holder: object.referent(), global, turned, area: within });
	let bars = if roomless { 0 } else { scroll_bars(object, &place) };
	if bars > 0 {
		steps.push(GuiStep::Quads((0..bars).flat_map(|_| ["top", "middle", "bottom"]).map(|piece| (z, GuiTexture::ScrollBar(piece), Quads::of(1, false, reach))).collect()));
	}
	if clips {
		steps.push(GuiStep::End { before, z });
	}
}

/// Ends what draws apart from the `Break` at `before` on; where nothing came after it nothing is ended (client 0.751: two frames
/// stay one draw with a clear frame between them that has a UIGradient, or that clips an object out of it).
fn end_apart(quads: &mut Vec<(i32, GuiTexture, Quads)>, before: usize, z: i32) {
	if quads.len() == before + 1 {
		quads.truncate(before);
	} else {
		quads.push((z, GuiTexture::Break, Quads::default()));
	}
}

/// A UIShadow's quads: 54 at any BlurRadius from 0 to 300, Spread, Offset, Transparency (1 too), size (none too), corner and turn, and those
/// of all objects in one draw (client 0.751, one case at a time). They cost the CPU as much as eight of a frame's
/// (200 of them .33 ms, 50 .10).
const SHADOW: Quads = Quads { all: 54, corners: SHADOW_CORNERS, soft: 46, viewports: 0, gradients: 0, pixels: 0.0, gradient_pixels: 0.0, reach: None };

/// The UIShadows of a GUI object, drawn beneath it.
fn shadows(document: &Document, object: &rbx_dom_weak::Instance) -> usize {
	object.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).filter(|child| child.class == "UIShadow" && props::bool(child, "Enabled", true)).count()
}

/// The scroll bars a ScrollingFrame shows, an image each for the top, middle and bottom of one (client 0.751: three draws of a quad a
/// bar): one for each way it scrolls in which its canvas outgrows its window. Automatic canvases use the window computed during layout.
fn scroll_bars(object: &rbx_dom_weak::Instance, place: &Area) -> u32 {
	if object.class != "ScrollingFrame" || !props::bool(object, "ScrollingEnabled", true) || props::i32(object, "ScrollBarThickness", 12) <= 0 || props::f32(object, "ScrollBarImageTransparency", 0.0) >= 1.0 {
		return 0;
	}
	if let Some(bars) = place.bars() {
		return bars;
	}
	// Enum.ScrollingDirection: X 1, Y 2, XY 4; Enum.AutomaticSize: X 1, Y 2, XY 3
	let (direction, automatic) = (props::enum_value(object, "ScrollingDirection", 4), props::enum_value(object, "AutomaticCanvasSize", 0));
	let canvas = props::udim2(object, "CanvasSize").unwrap_or([0.0, 0.0, 2.0, 0.0]);
	let window = props::udim2(object, "Size").unwrap_or_default();
	let outgrows = |axis: usize| {
		let (scale, offset) = (canvas[axis * 2], canvas[axis * 2 + 1]);
		// An offset canvas can be compared with the laid-out window even when Size uses a scale.
		if scale == 0.0 && offset > 0.0 && window[axis * 2] != 0.0 && let Some(length) = place.lengths()[axis] {
			return (offset * place.scale()).trunc() > length + 0.01;
		}
		let length = (window[axis * 2] == 0.0).then_some(window[axis * 2 + 1]);
		automatic & (1 << axis) == 0 && (scale > 1.0 || (scale == 1.0 && offset > 0.0) || length.is_some_and(|length| scale * length + offset > length))
	};
	(0..2).filter(|&axis| (direction == 4 || direction == 1 << axis) && outgrows(axis)).count() as u32
}

/// Whether a GUI object takes no room, so its background, border and image draw nothing (an image label parked at size 0 to
/// preload its image): its Size is 0 across or down, with no AutomaticSize and no UIFlexItem or UISizeConstraint to give it room.
fn takes_no_room(document: &Document, object: &rbx_dom_weak::Instance) -> bool {
	let Some([x_scale, x_offset, y_scale, y_offset]) = props::udim2(object, "Size") else { return false };
	((x_scale == 0.0 && x_offset == 0.0) || (y_scale == 0.0 && y_offset == 0.0))
		&& props::enum_value(object, "AutomaticSize", 0) == 0
		&& !object.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).any(|child| matches!(child.class.as_str(), "UIFlexItem" | "UISizeConstraint"))
}

/// Whether Roblox softens the edges of what is turned so far, in degrees, with four quads more round each of its own (client
/// 0.751: an image turned 0.1 degrees draws one quad, one turned -0.10826, 0.12, 5, 45, 89.8 or 90.2 five, one at a right angle one).
fn softened(turned: f32) -> bool {
	let past = turned.rem_euclid(90.0);
	past.min(90.0 - past) > 0.1
}

/// The radii of a GUI object's UICorner in shares of the shorter side and pixels, none for square corners. A shader rounds them, so no
/// quads soften their edges.
fn corner(document: &Document, object: &rbx_dom_weak::Instance) -> Option<[[f32; 2]; 4]> {
	let corner = object.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).find(|child| child.class == "UICorner")?;
	// what it holds itself (props::get falls back to the class's default): a file read holds the corners' own radii, into
	// which its CornerRadius went, a scene that is built or played may hold the CornerRadius
	let held = |name: &str| match corner.properties.get(&rbx_dom_weak::ustr(name)) {
		Some(rbx_dom_weak::types::Variant::UDim(radius)) => Some([radius.scale, radius.offset as f32]),
		_ => None,
	};
	let whole = held("CornerRadius").unwrap_or([0.0, 8.0]);
	let radii = ["TopLeftRadius", "TopRightRadius", "BottomLeftRadius", "BottomRightRadius"].map(|name| held(name).unwrap_or(whole));
	(radii != [[0.0; 2]; 4]).then_some(radii)
}

/// Whether an enabled UIGradient colours a GUI object or a UIStroke.
fn has_gradient(document: &Document, instance: &rbx_dom_weak::Instance) -> bool {
	instance.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).any(|child| child.class == "UIGradient" && props::bool(child, "Enabled", true))
}

/// The UIStrokes of a GUI object that are on and have a width.
fn strokes<'a>(document: &'a Document, object: &'a rbx_dom_weak::Instance) -> impl Iterator<Item = &'a rbx_dom_weak::Instance> {
	let children = object.children().iter().filter_map(move |&child| document.dom.get_by_ref(child));
	children.filter(|child| child.class == "UIStroke" && props::bool(child, "Enabled", true) && props::f32(child, "Thickness", 1.0) > 0.0)
}

/// Whether a UIStroke of a text object outlines its glyphs (ApplyStrokeMode Contextual), not its frame.
fn contextual(stroke: &rbx_dom_weak::Instance) -> bool {
	props::enum_value(stroke, "ApplyStrokeMode", 0) == 0
}

/// The radius in pixels from which the arc in a corner of a UIStroke takes a quad of its own, 1 + 1/√2 (client 0.751: with round joins a Thickness
/// of 1.7 none and 1.72 one; inside its frame a corner of 1.70 none and 1.75 one).
const ARC: f32 = 1.707;

/// How far the outer and the inner edge of a UIStroke lie from its frame's, in pixels, less than 0 inside it. `side`: the frame's shorter one,
/// `scale`: of the UIScales over it, which widen the stroke too.
fn stroke_edges(stroke: &rbx_dom_weak::Instance, side: f32, scale: f32) -> [f32; 2] {
	let thickness = props::f32(stroke, "Thickness", 1.0);
	let thickness = if props::enum_value(stroke, "StrokeSizingMode", 0) == 1 { thickness * side } else { thickness * scale };
	let offset = match props::get(stroke, "BorderOffset") {
		Some(rbx_dom_weak::types::Variant::UDim(offset)) => offset.scale * side + offset.offset as f32 * scale,
		_ => 0.0,
	};
	// (Outer, Center, Inner)
	let outer = match props::enum_value(stroke, "BorderStrokePosition", 0) {
		1 => offset + thickness * 0.5,
		2 => offset,
		_ => offset + thickness,
	};
	[outer, outer - thickness]
}

/// The radii of a UIStroke's outer and inner edge at a corner of its frame, both 0 where it draws with plain quads, and whether the arc has a
/// quad of its own (client 0.751, `stroke_corners` 1 to 4: every stroke of them). `edges`: [`stroke_edges`].
fn stroke_corner(radius: f32, [outer, inner]: [f32; 2], join: u32) -> ([f32; 2], bool) {
	// (a square corner stays one, however far out)
	let at = |edge: f32| if radius > 0.0 { (radius + edge).max(0.0) } else { 0.0 };
	let inside = at(inner);
	match join {
		0 => {
			let outside = if radius > 0.0 || inner <= 0.0 { (radius + outer).max(0.0) } else { outer - inner };
			([outside, inside], inside > 0.0 || outside >= ARC)
		}
		// Bevel and Miter: one that lies in its frame goes by its outer edge alone, one that reaches out of it by its inner
		_ if outer <= 0.0 => ([at(outer), 0.0], at(outer) >= ARC || (join == 1 && at(outer) > 0.0)),
		_ => ([inside; 2], inside > 0.0),
	}
}

/// The quads of each UIStroke round the frame of a GUI object (one of a text's glyphs draws in [`gui_quads`]): one a side and one for each corner
/// with an arc ([`stroke_corner`]). Where the frame's corners have unlike radii, those next to each other that look alike draw together, with a
/// side more for each such run.
fn gui_strokes(document: &Document, object: &rbx_dom_weak::Instance, text_object: bool, z: i32, place: &Area, reach: Reach, quads: &mut Vec<(i32, GuiTexture, Quads)>) {
	/// The length of a side that isn't known, in pixels.
	const UNKNOWN: f32 = 100.0;
	let size = place.pixel_size().unwrap_or_else(|| place.lengths().map(|length| length.unwrap_or(UNKNOWN)));
	let side = size[0].min(size[1]);
	let radii = corner(document, object).unwrap_or_default().map(|[share, pixels]| (share * side + pixels * place.scale()).min(side * 0.5));
	// (round the frame, not the order they are written in)
	let radii = [0, 2, 3, 1].map(|at| radii[at]);
	let unlike = radii.iter().any(|radius| *radius != radii[0]);
	for stroke in strokes(document, object) {
		if (text_object && contextual(stroke)) || props::f32(stroke, "Transparency", 0.0) >= 1.0 {
			continue;
		}
		let edges = stroke_edges(stroke, side, place.scale());
		let past = edges[0].max(0.0);
		let reach = [reach[0] - past, reach[1] - past, reach[2] + past, reach[3] + past];
		let join = props::enum_value(stroke, "LineJoinMode", 0);
		let shaded = has_gradient(document, stroke);
		for run in radii.map(|radius| stroke_corner(radius, edges, join)).chunk_by(|a, b| a == b) {
			let (edge, arc) = run[0];
			let texture = if shaded {
				GuiTexture::Own
			} else if edge == [0.0; 2] {
				GuiTexture::Plain
			} else {
				GuiTexture::Ring(format!("{size:?} {:.2} {:.2} {:.2} {}", edges[0], edge[0], edge[1], if unlike { run.len() } else { 0 }))
			};
			let sides = run.len() + usize::from(unlike);
			let arcs = if arc { run.len() } else { 0 };
			let mut count = Quads::of((sides + arcs) as u32, false, reach);
			if !unlike && join == 0 && matches!(texture, GuiTexture::Ring(_)) {
				// Four sides share twelve corners, with one more per arc.
				count.corners = 12 + arcs as u32;
			}
			quads.push((z, texture, count));
		}
	}
}

/// A text's own stroke, unlike a UIStroke, draws the letters four more times.
fn text_copies(object: &rbx_dom_weak::Instance) -> u32 {
	if props::f32(object, "TextStrokeTransparency", 1.0) < 1.0 { 5 } else { 1 }
}

/// The glyphs a TextLabel draws quads for (its text's characters but spaces, RichText's tags left out; an empty TextBox's are its
/// PlaceholderText's, client 0.751), and how many of them stand in a RichText `<stroke>`, which draws them once more.
fn visible_glyphs(object: &rbx_dom_weak::Instance) -> (u32, u32) {
	let mut text = props::string(object, "Text").unwrap_or_default();
	if text.is_empty() && object.class == "TextBox" {
		text = props::string(object, "PlaceholderText").unwrap_or_default();
	}
	let count = |text: &str| text.chars().filter(|c| !c.is_whitespace() && !c.is_control()).count() as u32;
	if !props::bool(object, "RichText", false) {
		// In plain printable ASCII each byte is one grapheme. Keep the full text for layout.
		let limit = props::i32(object, "MaxVisibleGraphemes", -1);
		if limit >= 0 && object.class == "TextLabel" && text.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
			return (count(&text[..text.len().min(limit as usize)]), 0);
		}
		return (count(&text), 0);
	}
	let plain = |run: &str| {
		let mut run = run.to_string();
		for (entity, character) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")] {
			run = run.replace(entity, character);
		}
		count(&run)
	};
	let (mut all, mut tagged, mut open_strokes) = (0, 0, 0u32);
	let mut rest = text.as_str();
	loop {
		let tag = rest.find('<').and_then(|open| Some((open, open + rest[open..].find('>')?)));
		let glyphs = plain(tag.map_or(rest, |(open, _)| &rest[..open]));
		all += glyphs;
		if open_strokes > 0 {
			tagged += glyphs;
		}
		let Some((open, close)) = tag else { return (all, tagged) };
		let name = &rest[open + 1..close];
		if name.starts_with("stroke") {
			open_strokes += 1;
		} else if name.starts_with("/stroke") {
			open_strokes = open_strokes.saturating_sub(1);
		}
		rest = &rest[close + 1..];
	}
}

/// Gives each of the ScreenGuis made again in one frame its share of the looks their draws have: one costs once, however many of them have it.
fn share_looks(screens: &mut HashMap<rbx_dom_weak::types::Ref, prices::GuiContent>, areas: &HashMap<rbx_dom_weak::types::Ref, (crate::scene::guis::ScreenArea, Vec<u64>)>) {
	let mut holders: HashMap<u64, u32> = HashMap::new();
	for &look in screens.keys().flat_map(|gui| &areas[gui].1) {
		*holders.entry(look).or_default() += 1;
	}
	for (gui, content) in screens {
		content.looks = areas[gui].1.iter().map(|look| 1.0 / f64::from(holders[look])).sum();
	}
}

/// What the client goes through as it makes a ScreenGui again ([`prices::Remake`]). It visits what lies outside the view too,
/// but the pictures and letters there cost it little. A child can be in view even where its parent is not.
fn gui_content(document: &Document, gui: rbx_dom_weak::types::Ref, area: &Area, changed: &HashSet<rbx_dom_weak::types::Ref>) -> prices::GuiContent {
	let mut content = prices::GuiContent::default();
	let global = document.dom.get_by_ref(gui).is_some_and(|gui| props::enum_value(gui, "ZIndexBehavior", 1) == 0);
	let mut sizes = Measurements::default();
	let mut stack = vec![(gui, *area, 0.0f32)];
	while let Some((holder, area, turned)) = stack.pop() {
		let Some(holder) = document.dom.get_by_ref(holder) else { continue };
		let (children, mut places) = gui_children(document, holder, global, &area, &mut sizes);
		// Moving a frame beside a list of plain frames took more than sizing one of the list itself.
		let steady = holder.class == "Frame" && places.len() > 1 && !children.iter().any(|child| changed.contains(&child.referent()));
		for object in children {
			let class = object.class.as_str();
			if !props::class_is_a(class, "GuiObject") {
				stack.push((object.referent(), area, turned));
				continue;
			}
			let place = places.next().unwrap_or(area);
			if !props::bool(object, "Visible", true) {
				continue;
			}
			let turned = turned + place.rotation(object);
			stack.push((object.referent(), place.within(document, object, turned != 0.0), turned));
			let clear = |name: &str| props::f32(object, name, 0.0) >= 1.0;
			let picture = if matches!(class, "ImageLabel" | "ImageButton") && !clear("ImageTransparency") { slices::image(object) } else { None };
			if !place.drawn() {
				content.outside += 1;
				content.outside_pictures += u32::from(picture.is_some());
				continue;
			}
			let inner = || object.children().iter().filter_map(|&child| document.dom.get_by_ref(child));
			content.objects += 1;
			content.holders += u32::from(inner().any(|child| props::is_a(child, "GuiObject")));
			if !clear("BackgroundTransparency") {
				content.backgrounds += 1;
				content.steady_frames += u32::from(steady && class == "Frame");
			}
			if let Some(image) = picture {
				content.pictures += 1;
				content.slices += slices::quads(object, &image, &place) - 1;
			}
			let text_object = matches!(class, "TextLabel" | "TextButton" | "TextBox");
			let glyphs = if text_object { visible_glyphs(object).0 } else { 0 };
			if glyphs > 0 && !clear("TextTransparency") {
				content.texts += 1;
				content.glyphs += glyphs * text_copies(object);
			}
			for child in inner() {
				match child.class.as_str() {
					"UIStroke" if text_object => {
						content.text_strokes += 1;
						content.stroke_glyphs += glyphs;
					}
					"UIStroke" => content.strokes += 1,
					"UIGradient" => content.gradients += 1,
					"UICorner" => content.corners += 1,
					"UIShadow" => content.shadows += 1,
					_ => {}
				}
			}
		}
	}
	content
}

/// The parts of an item not decided by the rule that made it.
impl Item {
	/// The corners of the box that occlusion tests it by: a FastCluster's in the world, for the cluster hides whole (client 0.751: a
	/// character of blocks behind a wall came back with all its triangles as its box passed the wall's edge), a part's own,
	/// or what is around anything else in the world.
	fn tested(&self) -> [Vec3; 8] {
		match (self.cluster_bounds, self.corners) {
			(Some(bounds), _) => cull::corners(bounds),
			(None, Some(corners)) => corners,
			(None, None) => cull::corners(self.bounds),
		}
	}
}

struct ItemBase {
	bounds: (Vec3, Vec3),
	center: Vec3,
	path: String,
}

fn effect(kind: Kind, pass: Pass, draws: u32, triangles: u32, base: ItemBase, invisible: bool, max_distance: f32, always: bool) -> Item {
	Item {
		kind,
		pass,
		label: None,
		sorted: pass == Pass::Transparent,
		draws,
		triangles: vec![triangles],
		lod: None,
		cull: None,
		bounds: base.bounds,
		corners: None,
		center: base.center,
		middle: base.center,
		part: None,
		path: base.path,
		geometry: None,
		appearance: None,
		transparent: pass == Pass::Transparent,
		cluster: Cluster::Static,
		max_distance,
		always,
		invisible,
		cluster_bounds: None,
		level_bounds: None,
		queued: u8::from(pass == Pass::Transparent || (matches!(kind, Kind::Billboard | Kind::Surface | Kind::Adornment) && !always)),
		glass: false,
		cell: None,
	}
}

impl Analysis {
	/// Everything that draws in `scene` (read from `document`), by the measured rules.
	pub fn new(scene: &Scene, document: &Document, assets: &r_object_assets::Assets, options: &CostOptions) -> Self {
		Self::new_with(scene, document, assets, options, &HashMap::new())
	}

	/// [`Analysis::new`], the parts in `merges` (scene index: merge name) counted as one mesh per merge:
	/// copies of one appearance among them one batch (cost::edits' merge).
	pub fn new_with(scene: &Scene, document: &Document, assets: &r_object_assets::Assets, options: &CostOptions, merges: &HashMap<usize, String>) -> Self {
		let preset = options.preset.as_deref().and_then(prices::Preset::named);
		Self::with_screen(scene, document, assets, options, merges, preset.map(|p| p.gui_size()))
	}

	fn with_screen(scene: &Scene, document: &Document, assets: &r_object_assets::Assets, options: &CostOptions, merges: &HashMap<usize, String>, screen: Option<[f32; 2]>) -> Self {
		let undrawn = undrawn(scene, document);
		let meshes = Meshes::load_for(&meshed_parts(scene, &undrawn), assets, &mut meshes::MeshCache::new(), &options.excluded_meshes);
		let mut pictures = Pictures::default();
		pictures.add(document, assets);
		Self::new_with_meshes(scene, document, undrawn, meshes, &pictures, options, merges, screen, &mut KeptParts::default())
	}

	/// [`Analysis::new_with`] taking what is [`undrawn`] and already-loaded [`Meshes`] of the [`meshed_parts`] and [`Pictures`]
	/// (reused across timeline frames).
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn new_with_meshes(scene: &Scene, document: &Document, undrawn: Undrawn, meshes: Meshes, pictures: &Pictures, options: &CostOptions, merges: &HashMap<usize, String>, screen: Option<[f32; 2]>, kept: &mut KeptParts) -> Self {
		kept.start(scene);
		let technology = options.technology.unwrap_or(scene.environment.technology);
		let quality = options.quality();
		let meshes = match &options.mesh_levels {
			Some(levels) => meshes.with_levels(levels),
			None => meshes,
		};
		let mut labels = Labels::default();
		let mut items = Vec::new();
		let mut occluders = Vec::new();
		let mut not_occluders = Vec::new();
		let mut warnings: Vec<String> = meshes.missing.iter().map(|missing| format!("mesh not loaded (its triangles count 0): {missing}")).collect();
		warnings.extend(meshes.absent.iter().map(|mesh| {
			if meshes::excluded_id(&options.excluded_meshes, mesh) {
				format!("mesh excluded from playback: {mesh}")
			} else {
				format!("no such mesh (Roblox draws nothing of the parts that show it): {mesh}")
			}
		}));
		let mut characters: Vec<String> = Vec::new();
		let mut humanoid_models = Characters::default();
		let mut character_index: HashMap<rbx_dom_weak::types::Ref, u32> = HashMap::new();
		let mut cells = Cells::default();
		let mut standing: Vec<(Vec3, (Vec3, Vec3))> = Vec::new();
		// each model or cell's clusters so far: (number of the last, bones in it)
		let mut cluster_fill: HashMap<Cluster, (u16, u32)> = HashMap::new();
		// each part's batch label, the cell of the world it stands in and its cluster, for its Highlight
		let mut part_labels: Vec<(Option<u32>, Option<u32>, Cluster)> = vec![(None, None, Cluster::Static); scene.parts.len()];
		let mut geometry_meshes = HashMap::new();
		// the label of a part of the world by its geometry's, its appearance's and whether it is see-through
		let mut static_labels: HashMap<(u32, u32, bool), u32> = HashMap::new();
		let mut unseen = HashMap::new();
		let mut blank = Vec::new();
		let mut excluded_parts = HashSet::new();

		// the characters whose body is [`painted`]: what they wear without one draws apart (client 0.751: a hat and hair alone two draws)
		let bodies: HashSet<rbx_dom_weak::types::Ref> = scene.parts.iter().filter(|part| part.body_part.is_some() && painted(part, document)).filter_map(|part| humanoid_models.model_of(document, part.referent?)).collect();
		// (and what the scene leaves out, where a Highlight covers it)
		let highlighted = undrawn.parts.iter().filter(|part| part.highlighted).filter_map(|part| part.part.as_ref());
		for (index, part) in scene.parts.iter().enumerate().map(|(index, part)| (Some(index), part)).chain(highlighted.map(|part| (None, part))) {
			// (an adornment's pieces are counted from its instance below, as a client's draws of it)
			if crate::scene::adornments::is_piece(part) {
				continue;
			}
			if meshes.nowhere(&part.geometry) {
				if !options.excluded_meshes.is_empty() && meshes::mesh_key(&part.geometry).is_some_and(|key| meshes::excluded_id(&options.excluded_meshes, &key)) {
					excluded_parts.extend(part.referent);
				}
				continue;
			}
			let facts = kept.of(part, scene, document, &meshes);
			let ((drawn_at, drawn_size), bounds) = (facts.drawn, facts.bounds);
			let center = Vec3::from(part.cframe.translation);
			// what it and its decals sort by among the see-through things (client 0.751)
			let middle = Vec3::from(drawn_at.translation);
			let character = part.referent.and_then(|referent| humanoid_models.model_of(document, referent));
			let cluster = match character {
				Some(model) => {
					let next = characters.len() as u32;
					let id = *character_index.entry(model).or_insert_with(|| {
						characters.push(document.path_of(model));
						next
					});
					Cluster::Character(id, 0)
				}
				None if part.skeleton.is_some() => Cluster::Skinned((center / SKINNED_CELL).floor().as_ivec3().to_array(), 0),
				None => Cluster::Static,
			};
			let cell = if cluster == Cluster::Static { cells.add(center, bounds) } else { None };
			if cluster == Cluster::Static {
				standing.push((center, bounds));
			}
			let triangles = &facts.triangles;
			let geometry = match index.and_then(|index| merges.get(&index)) {
				Some(name) => labels.of(format!("merged mesh {name}")),
				None => labels.of_str(&facts.geometry),
			};
			if let Some(key) = &facts.mesh_key {
				geometry_meshes.entry(geometry).or_insert_with(|| (key.clone(), matches!(part.geometry, Geometry::Union { .. })));
			}
			// (a character's or a skinned cluster's: not measured)
			let appearance = if cluster == Cluster::Static && !facts.surfaces.is_empty() {
				labels.of(format!("{}{}", facts.appearance, facts.surfaces))
			} else if cluster != Cluster::Static && character.is_some_and(|model| bodies.contains(&model)) && painted(part, document) {
				labels.of_str("its body and what it wears, painted as one")
			} else {
				labels.of_str(&facts.appearance)
			};
			// characters and skinned meshes keep full detail and cull with their clusters (not measured)
			let lod = match &part.geometry {
				Geometry::MeshPart { fidelity, .. } if !options.full_detail && part.class == "MeshPart" && part.skeleton.is_none() && part.body_part.is_none() => {
					let high_quality = facts.high_quality;
					let steps = *fidelity == crate::lod::PERFORMANCE || (*fidelity == crate::lod::AUTOMATIC && high_quality > 1 && triangles.len() > 1);
					steps.then_some(ItemLod { fidelity: *fidelity, high_quality })
				}
				_ => None,
			};
			let cull = (cluster == Cluster::Static).then_some(facts.cull);
			// (client 0.751: a block or a mesh at 0.01 shares its draw with a solid one, a block at 0.012 and a mesh at 0.014 do not)
			let transparent = part.transparency > crate::scene::opaque_transparency(part);
			let seen = part.transparency < 1.0;
			// a part under a Highlight, whatever the Highlight shows and even with Enabled off, is never hidden by what stands
			// before it, nor its decals, and draws as the see-through ones do when it is invisible; but not in a Humanoid's model
			// (client 0.751)
			let covered = cluster == Cluster::Static && part.referent.is_some_and(|referent| undrawn.highlighted.contains(&referent));
			let drawn = seen || covered;
			// (a Humanoid's model hides as a whole, a Head in it too: not measured by itself)
			let always = covered || (cluster == Cluster::Static && unhidden(part));
			// (a Head without a TextureId draws once as ForceField, client 0.751, and so does a file's mesh, which the scene has as plastic;
			// a character's classic Head is no Glass, and a ForceField only where it shows its own Material)
			let hidden = hidden_material(part, document);
			let head = crate::render::classic_head_material(part);
			let forcefield = head.unwrap_or(part.material) == FORCEFIELD && (hidden.is_none() || part.texture.is_some());
			// a FastCluster holds 72 bones, a part one and each Bone under it one more; the next part
			// that overflows it starts another, drawn apart (m11: skinned meshes of 17 Bones four to a
			// draw, of 8 eight; m12: a Humanoid of 72 blocks one draw, 73 two, 145 three)
			let cluster = match cluster {
				Cluster::Character(..) | Cluster::Skinned(..) if drawn && !transparent => {
					let cost = 1 + part.referent.map_or(0, |referent| bones_under(document, referent));
					let fill = cluster_fill.entry(cluster).or_insert((0, 0));
					if fill.1 > 0 && fill.1 + cost > CLUSTER_BONES {
						*fill = (fill.0 + 1, 0);
					}
					fill.1 += cost;
					cluster.numbered(fill.0)
				}
				_ => cluster,
			};
			if drawn {
				let glass = part.material == GLASS && part.surface_appearance.is_none() && transparent;
				let twice = glass && head.is_none() && hidden.is_none() && glass_draws_twice(technology, quality);
				let suffix = if transparent { " · transparent" } else { "" };
				let (pass, label, sorted) = match cluster {
					// a character's transparent parts draw one by one with the transparent geometry
					// (h1: 10 meshes at 0.5, Transparent +10)
					Cluster::Character(..) | Cluster::Skinned(..) if transparent => (Pass::Transparent, None, false),
					Cluster::Character(id, chunk) => (Pass::Opaque, Some(labels.of(format!("character {}{} · {}", characters[id as usize], cluster_number(chunk), labels.names[appearance as usize]))), false),
					Cluster::Skinned(cell, chunk) => (Pass::Opaque, Some(labels.of(format!("skinned meshes in cell {cell:?}{} · {}{suffix}", cluster_number(chunk), labels.names[appearance as usize]))), false),
					Cluster::Static => {
						let label = *static_labels
							.entry((geometry, appearance, transparent))
							.or_insert_with(|| labels.of(format!("{} · {}{suffix}", labels.names[geometry as usize], labels.names[appearance as usize])));
						(Pass::Opaque, Some(label), false)
					}
				};
				match index {
					Some(index) => part_labels[index] = (label, cell, cluster),
					None => {
						unseen.insert(items.len(), part.clone());
					}
				}
				// ForceField's two passes are two queue entries of one draw each (a1, t1: a row across the
				// view two draws, along it two a part); a character's see-through parts are in no queue (client
				// 0.751: one between others of a run left them one draw); a file's mesh of ForceField without a TextureId is among what
				// blends too, solid as it looks (client 0.751: Glass before it hides it, and it writes no depth)
				let queued = if forcefield { 2 } else if (transparent || part.blends_opaque) && cluster == Cluster::Static { 1 } else { 0 };
				items.push(Item {
					kind: Kind::Part,
					pass,
					label,
					sorted,
					draws: if twice { 2 } else { 1 },
					triangles: triangles.clone(),
					lod,
					cull,
					bounds,
					corners: Some(facts.corners),
					center,
					middle,
					part: index,
					path: part.path.clone(),
					geometry: Some(geometry),
					appearance: Some(appearance),
					transparent,
					cluster,
					max_distance: f32::INFINITY,
					always,
					invisible: false,
					cluster_bounds: None,
					level_bounds: None,
					queued,
					glass,
					cell,
				});
				// a Hinge, Motor or SteppingMotor surface has cylinders that no batch takes (client 0.751: one, two and three
				// blocks with one on top, in every material)
				if !transparent && cluster == Cluster::Static && matches!(part.geometry, Geometry::Block) {
					for cylinders in part.surfaces.iter().filter_map(|&kind| match kind { HINGE => Some(1), MOTOR | STEPPING_MOTOR => Some(2), _ => None }) {
						let base = ItemBase { bounds, center, path: part.path.clone() };
						items.push(Item { queued: 0, ..effect(Kind::Adornment, Pass::Opaque, cylinders, CYLINDER_TRIANGLES, base, false, f32::INFINITY, covered) });
					}
				}
				// occluders: opaque static parts of any material and thickness (a5: Neon and Glass walls and
				// walls of 0.01 studs hid like any), not a SurfaceAppearance whose alpha cuts holes (m17: an
				// AlphaMode Transparency one hid nothing, even without a map), nor unions or trusses (staff:
				// unions "can be occluded but are not used to occlude"); notes/occlusion.md "Occluders"
				// (a MaterialVariant's cuts them too, as the renderer has it)
				if !transparent && !part.blends_opaque && !facts.cuts_out && cluster == Cluster::Static && !forcefield {
					let OccluderFacts { shape, mesh } = facts.occluder(part, &meshes);
					match shape {
						Ok((shape, detail)) => {
							let (positions, detail) = detail.unzip();
							let block = if part.class == "Part" && matches!(part.geometry, Geometry::Block) { index.zip(part.referent) } else { None };
							let (shape, mesh) = (shape.clone(), mesh.clone());
							occluders.push(Occluder { part: index, block, bounds, cframe: drawn_at, inv_cframe: facts.inverse, size: drawn_size, shape, positions, detail, path: part.path.clone(), mesh });
						}
						Err(Some(reason)) => not_occluders.push(NotOccluder { part: index, bounds, cframe: drawn_at, size: drawn_size, reason: reason.clone(), path: part.path.clone() }),
						Err(None) => {}
					}
				}
			}
			// decals: one batch per class, texture and face, across every part (d2: 1000 on top
			// faces one draw, six faces six); a character's fold into its cluster, but one of an image, whatever faces it is on, where it
			// lies on a Part that isn't a [`painted_head`] (client 0.751)
			// (each character's by themselves, as its cluster: not measured with two)
			let on_character = if let Cluster::Character(id, _) = cluster { Some(id) } else { None };
			if on_character.is_some() && (part.class != "Part" || transparent || painted_head(part, document)) {
				continue;
			}
			let shown = part.decals.iter().filter(|decal| decal.transparency < 1.0).map(|decal| (decal.face, decal.tiling.is_some(), short(&decal.texture)));
			// (and those without an image, which the scene leaves out and Roblox draws)
			let blank = part.referent.and_then(|referent| document.dom.get_by_ref(referent)).map_or_else(Vec::new, |part| blank_decals(document, part));
			for (face, tiled, image) in shown.chain(blank.into_iter().map(|(face, tiled)| (face, tiled, NO_IMAGE.to_string()))) {
				let triangles = decal_triangles(part, face, &meshes);
				if triangles == 0 && (meshless(part) || matches!(part.geometry, Geometry::MeshPart { .. } | Geometry::Truss { .. })) {
					continue;
				}
				let (kind, class) = if tiled { (Kind::Texture, "Texture") } else { (Kind::Decal, "Decal") };
				// and per what they lie on (m1: one image on blocks and two meshes three draws)
				let label = if let Some(id) = on_character { format!("{class} {image} on the Parts of {}", characters[id as usize]) } else { decal_label(class, &image, face, part, &labels.names[geometry as usize], scene, document) };
				let label = labels.of(label);
				items.push(Item {
					kind,
					pass: Pass::Opaque,
					label: Some(label),
					// on a transparent or invisible part they join the transparent queue (t1, m10)
					sorted: false,
					draws: 1,
					triangles: vec![triangles],
					lod: None,
					cull,
					bounds,
					corners: Some(facts.corners),
					center,
					middle,
					part: index,
					path: part.path.clone(),
					geometry: None,
					appearance: None,
					transparent: transparent && seen,
					cluster,
					max_distance: f32::INFINITY,
					always,
					invisible: false,
					cluster_bounds: None,
					level_bounds: None,
					queued: if transparent { 1 } else { 0 },
					glass: false,
					cell,
				});
			}
		}

		// what the scene leaves out still stands in its cell, and its Decals without an image draw
		for left_out in undrawn.parts.iter().filter(|part| !part.highlighted || part.part.is_none()) {
			let (drawn_at, drawn_size) = left_out.part.as_ref().map_or((left_out.cframe, left_out.size), |part| drawn_block(part, &meshes));
			let (center, bounds) = (Vec3::from(left_out.cframe.translation), world_box(&drawn_at, drawn_size));
			let cell = cells.add(center, bounds);
			standing.push((center, bounds));
			let Some((part, instance)) = left_out.part.as_ref().filter(|part| !meshes.nowhere(&part.geometry)).and_then(|part| Some((part, document.dom.get_by_ref(part.referent?)?))) else { continue };
			blank.push(part.clone());
			for (face, tiled) in blank_decals(document, instance) {
				let triangles = decal_triangles(part, face, &meshes);
				if triangles == 0 {
					continue;
				}
				let (kind, class) = if tiled { (Kind::Texture, "Texture") } else { (Kind::Decal, "Decal") };
				let label = labels.of(decal_label(class, NO_IMAGE, face, part, &geometry_label(part), scene, document));
				let base = ItemBase { bounds, center, path: part.path.clone() };
				items.push(Item { label: Some(label), middle: Vec3::from(drawn_at.translation), cull: Some(cull_box(&drawn_at, drawn_size)), corners: Some(cull::box_corners(&drawn_at, drawn_size)), queued: 1, cell, ..effect(kind, Pass::Opaque, 1, triangles, base, false, f32::INFINITY, false) });
			}
		}

		// Highlights: each draws again the opaque parts that it is the one to show on, in the batches those make in each cell of
		// the world and each character (client 0.751), one with neither a fill nor an outline nothing (Studio 0.751)
		let mut shown_on: HashMap<rbx_dom_weak::types::Ref, Vec<usize>> = HashMap::new();
		for (index, part) in scene.parts.iter().enumerate() {
			if let Some(highlight) = part.referent.and_then(|referent| undrawn.highlight_on(document, referent)).filter(|_| crate::scene::extract::takes_highlight(part) && !meshes.nowhere(&part.geometry)) {
				shown_on.entry(highlight).or_default().push(index);
			}
		}
		let highlights = undrawn.highlights.iter().filter_map(|&referent| Some((document.dom.get_by_ref(referent)?, shown_on.get(&referent)?)));
		let highlights = highlights.filter(|(highlight, _)| props::bool(highlight, "Enabled", true) && (props::f32(highlight, "FillTransparency", 0.5) < 1.0 || props::f32(highlight, "OutlineTransparency", 0.0) < 1.0));
		let mut outline_items = HashSet::new();
		for (number, (highlight, parts)) in highlights.enumerate() {
			let occluded = props::enum_value(highlight, "DepthMode", 0) == 1;
			let outline_only = occluded && props::f32(highlight, "FillTransparency", 0.5) >= 1.0 && props::f32(highlight, "OutlineTransparency", 0.0) < 1.0;
			for &index in parts {
				let part = &scene.parts[index];
				let (label, cell, cluster) = part_labels[index];
				let base = label.map(|label| labels.names[label as usize].clone()).unwrap_or_else(|| geometry_label(part));
				let label = labels.of(format!("Highlight {} · {base}{}", number + 1, cell.map_or(String::new(), |cell| format!(" · cell {cell}"))));
				let (drawn_at, drawn_size) = drawn_block(part, &meshes);
				let covered = part.skeleton.is_none() && part.referent.is_some_and(|referent| humanoid_models.model_of(document, referent).is_none());
				if outline_only {
					outline_items.insert(items.len());
				}
				items.push(Item {
					kind: Kind::Highlight,
					pass: Pass::Opaque,
					label: Some(label),
					sorted: false,
					draws: 1,
					triangles: part_triangles(part, &meshes),
					lod: None,
					cull: None,
					bounds: world_box(&drawn_at, drawn_size),
					corners: Some(cull::box_corners(&drawn_at, drawn_size)),
					center: Vec3::from(part.cframe.translation),
					middle: Vec3::from(part.cframe.translation),
					part: Some(index),
					path: part.path.clone(),
					geometry: None,
					appearance: None,
					transparent: false,
					cluster,
					max_distance: f32::INFINITY,
					always: props::enum_value(highlight, "DepthMode", 0) == 0 || covered,
					invisible: false,
					cluster_bounds: None,
					level_bounds: None,
					queued: 0,
					glass: false,
					cell: None,
				});
			}
		}

		// effects: each ParticleEmitter with live particles, each Beam and each Trail draws alone
		// (p1, tr1); a Beam at Transparency 1 or width 0 still does
		let (mut emitter_items, mut idle_emitters) = (HashMap::new(), Vec::new());
		let (mut beam_items, mut trail_items) = (HashMap::new(), HashMap::new());
		for (scene_index, emitter) in scene.particles.iter().enumerate() {
			let particles = if scene.live { crate::render::particles::simulate(emitter) } else { crate::render::particles::for_cost(emitter) };
			if particles.is_empty() {
				let place = Vec3::from(emitter.cframe.translation);
				let bounds = Some(emitter.way().bounds(&emitter.cframe, emitter.size)).filter(|(low, high)| low.is_finite() && high.is_finite()).unwrap_or((place, place));
				idle_emitters.push((bounds, emitter.referent));
				continue;
			}
			// (and where its particles are, which may fly out of that box; a legacy effect's alone, whose box is not known)
			let legacy = emitter.mount.is_some();
			let (mut low, mut high) = Some(emitter.way().bounds(&emitter.cframe, emitter.size)).filter(|(low, high)| !legacy && low.is_finite() && high.is_finite()).unwrap_or((Vec3::INFINITY, Vec3::NEG_INFINITY));
			for particle in &particles {
				let around = Vec3::splat(if legacy { particle.size } else { 0.0 });
				low = low.min(particle.position - around);
				high = high.max(particle.position + around);
			}
			let invisible = emitter.transparency.iter().all(|key| key.1 - key.2.abs() >= 1.0);
			// sorted among the see-through things by where its parent (part or attachment) stands, not by its
			// cloud (Studio 0.751: an emitter whose cloud drifted between two see-through sheets while its part
			// stood behind them left them one draw, and one under an Attachment between them split them)
			let center = Vec3::from(emitter.cframe.translation);
			items.push(effect(Kind::Emitter, Pass::Transparent, 1, particles.len() as u32 * 2, ItemBase { bounds: (low, high), center, path: emitter.path.clone() }, invisible, f32::INFINITY, false));
			emitter_items.insert(items.len() - 1, EmitterItem { scene_index, emitter: emitter.clone(), particles, follow: emitter.follow.filter(|_| emitter.births.is_none()) });
		}
		// (one of no length at all draws nothing, one of 0.001 studs does: client 0.751)
		for beam in scene.beams.iter().filter(|beam| beam_length(beam) > 0.0) {
			let (a, b) = (Vec3::from(beam.attachment0.translation), Vec3::from(beam.attachment1.translation));
			let bounds = beam_box(beam);
			let invisible = beam.transparency.iter().all(|(_, value, envelope)| value - envelope.abs() >= 1.0) || (beam.width0 == 0.0 && beam.width1 == 0.0);
			items.push(effect(Kind::Beam, Pass::Transparent, 1, beam.segments.max(1) * 2, ItemBase { bounds, center: (a + b) * 0.5, path: beam.path.clone() }, invisible, f32::INFINITY, false));
			beam_items.insert(items.len() - 1, beam.clone());
		}
		for trail in scene.trails.iter().filter(|trail| trail.points.len() >= 2) {
			let (mut low, mut high) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
			for point in &trail.points {
				low = low.min(point.position0.min(point.position1));
				high = high.max(point.position0.max(point.position1));
			}
			// (the expired points it still keeps draw nothing, and hold it in the view all the same)
			if let Some((least, most)) = trail.expired {
				(low, high) = (low.min(least), high.max(most));
			}
			// sorted by its newest point (client 0.751: one that ended among see-through sheets split them, one that only ran
			// through them and ended beyond did not)
			let newest = &trail.points[trail.points.len() - 1];
			let center = (newest.position0 + newest.position1) * 0.5;
			items.push(effect(Kind::Trail, Pass::Transparent, 1, (trail.points.len() as u32 - 1) * 2, ItemBase { bounds: (low, high), center, path: trail.path.clone() }, false, f32::INFINITY, false));
			trail_items.insert(items.len() - 1, trail.clone());
		}

		// GUIs and adornments: a BillboardGui or SurfaceGui draws its content's texture runs in the UI pass (a
		// SurfaceGui from its face's side only); a SelectionBox is twelve draws (an edge each), a handle adornment one,
		// of its shape's triangles (v1)
		let mut billboards: HashMap<rbx_dom_weak::types::Ref, &crate::scene::guis::BillboardGui> = HashMap::new();
		let mut surfaces: HashMap<rbx_dom_weak::types::Ref, (&crate::scene::guis::SurfaceGui, f32, bool)> = HashMap::new();
		let mut name_tags = HashMap::new();
		let mut screens = Vec::new();
		for gui in &scene.guis {
			match &gui.kind {
				crate::scene::guis::GuiKind::Billboard(billboard) => {
					billboards.insert(gui.referent, billboard);
				}
				crate::scene::guis::GuiKind::Surface(surface) => {
					surfaces.insert(gui.referent, (surface, gui.max_distance, gui.always_on_top));
				}
				// a ScreenGui of the player's PlayerGui: drawn whatever the camera sees (below)
				crate::scene::guis::GuiKind::Screen(screen) => screens.push((screen.display_order, gui.referent, gui.path.clone(), screen.area)),
				// the name (ten triangles a glyph: its stroked text) and, shown, the health bar (h1: one draw of 16)
				crate::scene::guis::GuiKind::NameTag(tag) => {
					let glyphs = tag.text.chars().filter(|c| !c.is_whitespace()).count() as u32;
					let bounds = (tag.head - Vec3::ONE, tag.head + Vec3::ONE);
					let base = ItemBase { bounds, center: tag.head, path: gui.path.clone() };
					name_tags.insert(items.len(), (tag.clone(), false));
					items.push(effect(Kind::NameTag, Pass::Ui, 1, glyphs * 10, base, false, f32::INFINITY, false));
					if tag.health.is_some() {
						let base = ItemBase { bounds, center: tag.head, path: gui.path.clone() };
						name_tags.insert(items.len(), (tag.clone(), true));
						items.push(effect(Kind::NameTag, Pass::Ui, 1, 16, base, false, f32::INFINITY, false));
					}
				}
				_ => {}
			}
		}
		let mut gui_items = HashMap::new();
		// the ScreenGuis draw in DisplayOrder as one list: a run of one texture goes on from one into the next
		screens.sort_by_key(|&(order, ..)| order);
		// (with no preset the view's size is not known here, and everything counts as in it)
		let area = |covers| screen.map_or_else(|| Area::unknown(pictures), |size| Area::screen(size, covers, pictures));
		let mut screen_areas = HashMap::new();
		let quads = screens.iter().enumerate().flat_map(|(screen, &(_, referent, _, covers))| {
			let ordered = ordered_quads(document, referent, true, 0.0, &area(covers));
			if !ordered.is_empty() {
				let looks: std::collections::BTreeSet<_> = ordered.iter().map(|(_, texture, _)| texture.look()).filter(|&look| *look != GuiTexture::Break).map(motion::hashed).collect();
				screen_areas.insert(referent, (covers, looks.into_iter().collect()));
			}
			ordered.into_iter().map(move |quad| (screen, quad))
		});
		let runs = texture_runs(true, quads);
		let mut looks = HashSet::new();
		for (at, &(screen, ref texture, quads)) in runs.iter().enumerate() {
			let base = ItemBase { bounds: (Vec3::ZERO, Vec3::ZERO), center: Vec3::ZERO, path: screens[screen].2.clone() };
			let again = runs[at.saturating_sub(2)..at].iter().any(|(_, before, _)| before.look() == texture.look());
			let first = looks.insert(texture.look());
			let draw = ScreenDraw { kind: texture.kind(), first, again, rounded: matches!(texture, GuiTexture::Rounded(..)), gradients: quads.gradients, pixels: quads.pixels, gradient_pixels: quads.gradient_pixels };
			gui_items.insert(items.len(), GuiItem { gui: screens[screen].1, soft: quads.soft * 2, viewports: quads.viewports, screen: Some(draw) });
			items.push(effect(Kind::ScreenGui, Pass::Ui2d, 1, quads.all * 2, base, false, f32::INFINITY, true));
		}
		let mut surface_faces = HashMap::new();
		let mut billboard_guis = HashMap::new();
		let mut billboard_steps = HashMap::new();
		let mut stack: Vec<rbx_dom_weak::types::Ref> = document.held_roots();
		while let Some(referent) = stack.pop() {
			let Some(instance) = document.dom.get_by_ref(referent) else { continue };
			stack.extend(instance.children().iter().copied());
			let class = instance.class.as_str();
			if matches!(class, "BillboardGui" | "SurfaceGui") && props::bool(instance, "Enabled", true) {
				let path = document.path_of(referent);
				if let Some(&billboard) = billboards.get(&referent) {
					let (anchor, size) = (billboard.anchor + billboard.world_offset, billboard.size);
					let max_distance = props::f32(instance, "MaxDistance", f32::INFINITY);
					let max_distance = if max_distance > 0.0 { max_distance } else { f32::INFINITY };
					// (each view culls it as it faces its camera, [`facing`]; here its studs all round, its pixels at 30 studs)
					let radius = (glam::Vec2::new(size[0] + size[1] * PIXEL, size[2] + size[3] * PIXEL).length() * 0.5).max(1.0);
					let runs = |pixel: f32| gui_runs(document, referent, &Area::canvas([size[0] / pixel + size[1], size[2] / pixel + size[3]], pictures).of_billboard());
					let draws = runs(PIXEL);
					let far = if size[0] == 0.0 && size[2] == 0.0 { Vec::new() } else { runs(2.0 * PIXEL) };
					let fit = fitted_sign(document, instance, size);
					let reach = shown(&draws, &far, fit);
					let steps = if (size[0] != 0.0 || size[2] != 0.0) && goes_by_pixels(document, referent) { by_pixel(|pixel| runs(pixel).iter().map(|quads| quads.all * 2).collect()) } else { Vec::new() };
					let most = steps.iter().map(|(_, draws)| draws.len()).fold(draws.len(), usize::max);
					for at in 0..most {
						let quads = draws.get(at).copied().unwrap_or_default();
						if steps.len() > 1 {
							billboard_steps.insert(items.len(), steps.iter().map(|(from, draws)| (*from, draws.get(at).copied().unwrap_or(0))).collect());
						}
						let base = ItemBase { bounds: (anchor - Vec3::splat(radius), anchor + Vec3::splat(radius)), center: anchor, path: path.clone() };
						billboard_guis.insert(items.len(), (referent, billboard.clone(), reach));
						gui_items.insert(items.len(), GuiItem { gui: referent, soft: quads.soft * 2, viewports: quads.viewports, screen: None });
						items.push(effect(Kind::Billboard, Pass::Ui, 1, quads.all * 2, base, false, max_distance, props::bool(instance, "AlwaysOnTop", false)));
					}
				} else if let Some(&(surface, max_distance, always)) = surfaces.get(&referent) {
					let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(u, v)| surface.point(u, v));
					let bounds = corners.iter().fold((corners[0], corners[0]), |(low, high), &corner| (low.min(corner), high.max(corner)));
					let max_distance = if max_distance > 0.0 { max_distance } else { f32::INFINITY };
					for quads in gui_runs(document, referent, &Area::canvas(surface.canvas, pictures)) {
						let base = ItemBase { bounds, center: surface.point(0.5, 0.5), path: path.clone() };
						surface_faces.insert(items.len(), (surface.point(0.5, 0.5), surface.normal()));
						gui_items.insert(items.len(), GuiItem { gui: referent, soft: quads.soft * 2, viewports: quads.viewports, screen: None });
						items.push(effect(Kind::Surface, Pass::Ui, 1, quads.all * 2, base, false, max_distance, always));
					}
				}
			}
			let (draws, triangles) = match class {
				"SelectionBox" => (12, 12),
				"SurfaceSelection" => (4, 12),
				// (client 0.751: of 3, 4 and 8 sides 4, 6 and 14)
				"PyramidHandleAdornment" => (1, 2 * props::i32(instance, "Sides", 4).max(3) as u32 - 2),
				"BoxHandleAdornment" => (1, 12),
				"SphereHandleAdornment" | "SelectionSphere" => (1, 324),
				// a cylinder with an InnerRadius draws nothing Scene Analysis counts
				"CylinderHandleAdornment" if props::f32(instance, "InnerRadius", 0.0) > 0.0 => (0, 0),
				"CylinderHandleAdornment" | "LineHandleAdornment" => (1, 96),
				"ConeHandleAdornment" => (1, 48),
				"ImageHandleAdornment" => (1, 2),
				_ => (0, 0),
			};
			if draws > 0 && crate::scene::adornments::visible(document, instance) {
				let explicit = props::reference(instance, "Adornee").filter(|target| target.is_some());
				let target = explicit.unwrap_or_else(|| instance.parent());
				let model_box = class == "SelectionBox" && explicit.is_some()
					&& props::f32(instance, "LineThickness", 0.15) > 0.0 && props::f32(instance, "Transparency", 0.0) < 1.0
					&& props::f32(instance, "SurfaceTransparency", 1.0) >= 1.0;
				if let Some(object) = document.dom.get_by_ref(target)
					&& (props::is_a(object, "BasePart") || (model_box && object.class == "Model"))
					&& let Some((cframe, size)) = crate::scene::adornments::adornee(document, target)
				{
					let bounds = world_box(&cframe, size);
					let base = ItemBase { bounds, center: (bounds.0 + bounds.1) * 0.5, path: document.path_of(referent) };
					items.push(effect(Kind::Adornment, Pass::Ui, draws, triangles, base, false, f32::INFINITY, props::bool(instance, "AlwaysOnTop", false)));
				}
			}
		}

		// FastClusters are drawn whole: each part's box becomes its cluster's
		let mut boxes: HashMap<Cluster, (Vec3, Vec3)> = HashMap::new();
		for item in items.iter().filter(|item| matches!(item.cluster, Cluster::Character(..) | Cluster::Skinned(..))) {
			let entry = boxes.entry(item.cluster).or_insert(item.bounds);
			*entry = (entry.0.min(item.bounds.0), entry.1.max(item.bounds.1));
		}
		for item in &mut items {
			item.cluster_bounds = boxes.get(&item.cluster).copied();
		}
		// a batch's copies in one cell of the world take one level of detail
		let stepping: Vec<usize> = (0..items.len()).filter(|&index| items[index].label.is_some() && (items[index].lod.is_some() || items[index].cluster == Cluster::Static)).collect();
		// (those of another RenderFidelity by themselves: client 0.751)
		let copies: Vec<_> = stepping.iter().map(|&index| ((items[index].label, items[index].lod.map(|lod| lod.fidelity)), items[index].center, items[index].bounds)).collect();
		for (index, bounds) in stepping.into_iter().zip(crate::lod::group_boxes(&copies)) {
			items[index].level_bounds = Some(bounds);
		}
		let bands = band_boxes(&items, &standing);
		if !matches!(technology, 4 | 5) {
			warnings.push(format!("Lighting.Technology {technology}: the rules were measured under Future and Unified"));
		}
		// Decals and Textures on meshes: MeshParts use dominant-axis box-face assignment (matching
		// mesh.wgsl's `box_face` on uniformly scaled MeshParts) and skip empty faces; calibrated on
		// one probe mesh/face only (d1: 39/238) and uncalibrated generally (notes/cost.md, case e146). Unions take the
		// faces turned their way at all, which no Studio count checks.
		let (mesh_decals, mesh_decal_triangles) = items
			.iter()
			.filter(|item| matches!(item.kind, Kind::Decal | Kind::Texture))
			.filter(|item| item.part.is_some_and(|index| matches!(scene.parts[index].geometry, Geometry::MeshPart { .. } | Geometry::Union { .. })))
			.fold((0u32, 0u32), |(count, sum), item| (count + 1, sum + item.triangles.first().copied().unwrap_or(0)));
		if mesh_decals >= 20 && mesh_decal_triangles >= 20_000 {
			warnings.push(format!(
				"{mesh_decals} Decals or Textures on MeshParts and unions count {mesh_decal_triangles} triangles: which of a mesh's triangles a face takes is calibrated on one MeshPart's face only, and on no union (read those triangles and draws as an upper bound; non-uniformly scaled MeshParts can differ)"
			));
		}
		let mesh_streaming = document
			.dom
			.root()
			.children()
			.iter()
			.filter_map(|child| document.dom.get_by_ref(*child))
			.find(|child| child.class == "Workspace")
			.and_then(|workspace| match props::get(workspace, "MeshStreamingAndImprovedLods") {
				Some(rbx_dom_weak::types::Variant::Enum(value)) => Some(value.to_u32()),
				_ => None,
			});
		let environment = &scene.environment;
		Analysis {
			tested_groups: (0..items.len()).map(|_| std::sync::OnceLock::new()).collect(),
			items,
			labels: labels.names,
			outline_items,
			geometry_meshes,
			occluders,
			not_occluders,
			meshes,
			characters,
			technology,
			quality,
			clouds: environment.clouds.is_some(),
			atmosphere: environment.atmosphere.is_some(),
			far_blur: crate::render::post::depth_of_field(&environment.effects)
				.filter(|focus| focus[2] > 0.0 && crate::quality::Quality::new(quality, false, true).sun_rays_depth_of_field)
				.map(|focus| FarBlur::new(focus[0] + focus[1])),
			cells: cells.boxes,
			bands,
			level: if options.studio { levels::Level::studio(quality) } else { levels::Level::client(quality) },
			sun: crate::render::environment::sun_direction(environment.clock_time, environment.geographic_latitude),
			moon: crate::render::environment::moon_direction(environment.clock_time, environment.geographic_latitude),
			// a place without a Sky draws Roblox's default one: sun 21 degrees, moon 11
			celestial: match &environment.sky {
				Some(sky) if !sky.celestial_bodies_shown => (0.0, 0.0),
				Some(sky) => (sky.sun_angular_size, sky.moon_angular_size),
				None => (21.0, 11.0),
			},
			warnings,
			mesh_streaming,
			emitters: emitter_items,
			idle_emitters,
			beams: beam_items,
			trails: trail_items,
			surface_faces,
			billboard_guis,
			billboard_steps,
			tall: screen.map_or(TALL, |[_, tall]| tall),
			gui_items,
			screen_areas,
			name_tags,
			unseen,
			blank,
			excluded_parts,
		}
	}
}

/// The occluders Roblox's culling rasterizes from `camera`, those covering most of the view first: in the
/// view, not around the camera, large enough, and a mesh simple enough for its size on screen (one too
/// detailed for its size goes to `too_detailed` with the cells it takes and those it needs).
fn ranked_occluders<'a>(occluders: impl IntoIterator<Item = &'a Occluder>, culler: &Culler, camera: &Camera, mut too_detailed: impl FnMut(&'a Occluder, f32, f32)) -> Vec<(f32, &'a Occluder)> {
	let mut ranked: Vec<(f32, &Occluder)> = occluders
		.into_iter()
		.filter(|occluder| {
			// (a mesh whose box alone the camera stands in, before one of its faces, hides what lies behind them no less)
			let within = occluder.encloses(camera.stand());
			if within || !culler.in_frustum(occluder.bounds) {
				return false;
			}
			if let Err((cells, needed)) = occluder.large_enough(culler) {
				if occluder.detail.is_some() {
					too_detailed(occluder, cells, needed);
				}
				return false;
			}
			occluder.clears_pixel_limit(culler)
		})
		.map(|occluder| {
			// how much of the view it covers: each face pair's area as seen from the camera
			let center = Vec3::from(occluder.cframe.translation);
			let to = center - camera.eye;
			let distance = to.length().max(1.0);
			let direction = to / distance;
			let half = occluder.size * 0.5;
			let axes = [Vec3::from(occluder.cframe.matrix3.x_axis), Vec3::from(occluder.cframe.matrix3.y_axis), Vec3::from(occluder.cframe.matrix3.z_axis)];
			let area = half.y * half.z * direction.dot(axes[0]).abs() + half.x * half.z * direction.dot(axes[1]).abs() + half.x * half.y * direction.dot(axes[2]).abs();
			(area / (distance * distance), occluder)
		})
		.collect();
	ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
	ranked
}

/// A culler for `camera` (a view of `aspect`) with what Roblox's occlusion culling rasterizes of
/// `occluders` from there, as a view's cost takes them ([`Analysis::view`]): every one, which
/// [`occluding_for`] limits to what may hide the boxes tested (tests).
#[cfg(test)]
pub(crate) fn occluding(occluders: &[Occluder], camera: &Camera, aspect: f32) -> Culler {
	let mut culler = Culler::new(camera, aspect);
	let ranked: Vec<&Occluder> = ranked_occluders(occluders, &culler, camera, |_, _, _| {}).into_iter().map(|(_, occluder)| occluder).collect();
	for (rank, occluder) in ranked.into_iter().enumerate() {
		culler.occlude_as(&occluder.shape.triangles(), rank.min(u16::MAX as usize - 1) as u16);
	}
	culler
}

/// A batch a view draws: its draw calls, instances and triangles.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Batch {
	pub label: String,
	pub pass: Pass,
	pub kind: Kind,
	pub draws: u64,
	pub instances: u64,
	pub triangles: u64,
	/// Sorted by depth: its instances draw apart unless they lie at one depth.
	#[serde(skip_serializing_if = "std::ops::Not::not")]
	pub sorted: bool,
	/// Every draw of it is wasted (nothing of it shows).
	#[serde(skip_serializing_if = "std::ops::Not::not")]
	pub invisible: bool,
	/// Paths of a few of its instances.
	pub examples: Vec<String>,
	/// Its items (indices into [`Analysis::items`]).
	#[serde(skip)]
	pub items: Vec<usize>,
	/// The level of detail and the distance band its copies share ([`levels::Level::bands`]).
	#[serde(skip)]
	pub level: u8,
	#[serde(skip)]
	pub band: u8,
	/// Which depth-sorted list it draws in and in which of a ForceField part's passes: copies draw at least once in each.
	#[serde(skip)]
	pub list: (u8, u8),
}

impl Batch {
	pub fn weight(&self) -> f64 {
		self.draws as f64 + self.triangles as f64 / TRIANGLES_PER_DRAW
	}
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Visible {
	pub parts: u64,
	pub transparent_parts: u64,
	pub meshes: u64,
	pub unions: u64,
	pub decals: u64,
	pub emitters: u64,
	/// Emitters in the view without a particle at this moment, most of them switched off.
	pub idle_emitters: u64,
	pub particles: u64,
	/// How many viewports' worth of pixels the particles in view cover (each particle's square on
	/// screen, overlaps counted each time): the blending work they give the GPU, which on phones is
	/// what transparent effects cost most.
	pub particle_fill: f64,
	/// The emitters covering most of the view, the most first (at most [`FULLEST`]).
	pub fullest: Vec<EmitterFill>,
	pub beams: u64,
	pub invisible_beams: u64,
	pub trails: u64,
	pub billboards: u64,
	pub highlights: u64,
	pub adornments: u64,
	pub characters: u64,
}

/// Emitters a view lists as covering most of it.
pub const FULLEST: usize = 8;

/// An emitter's share of a view's particle fill.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EmitterFill {
	pub path: String,
	/// Viewports' worth of pixels its particles cover.
	pub fill: f64,
	pub particles: u64,
}

/// What occlusion culling does for one view: the objects it tests and the occluders it rasterizes
/// first.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcclusionWork {
	/// Objects in the view the culler tests against its depth buffer, each by its screen box (a character's
	/// and a skinned mesh's by its cluster's).
	pub tested: u64,
	/// Parts able to occlude in the view (opaque, large enough, a mesh simple enough for its size).
	pub candidates: u64,
	/// Of them, meshes, and their triangles.
	pub candidate_meshes: u64,
	pub candidate_mesh_triangles: u64,
	/// Those rasterized, the ones covering most of the view first.
	pub occluders: u64,
	/// Of them, meshes; and their distinct vertex positions (a block counts 8).
	pub mesh_occluders: u64,
	pub occluder_positions: u64,
	/// Their pixels on a 256-pixel-wide view (overlaps counted each time), and their triangles.
	pub occluder_pixels: f64,
	pub occluder_triangles: u64,
	/// The tested objects' screen boxes in pixels of a 256-pixel-wide view, all of them and the
	/// hidden ones (a hidden box is checked to its last pixel).
	pub tested_pixels: f64,
	pub hidden_pixels: f64,
	/// Objects it hid.
	pub hidden: u64,
	/// Each occluder rasterized, the largest on screen first, with what it hides (in cost.json; the
	/// job's report keeps the first `top`).
	pub used: Vec<OccluderUse>,
	/// Large opaque parts that do not occlude, and what a block inside each would hide.
	pub missed: Vec<MissedOccluder>,
	/// Where the tested objects are: their model or folder (up to three names deep), most first.
	pub groups: Vec<TestedGroup>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OccluderUse {
	pub path: String,
	/// A mesh's asset id.
	#[serde(skip_serializing_if = "Option::is_none")]
	pub mesh_id: Option<String>,
	/// A mesh's distinct vertex positions (8 for a part's own shape), and its triangles.
	pub positions: u32,
	pub triangles: u32,
	pub mesh: bool,
	pub pixels: f32,
	/// Objects it hides (those most of whose screen box it covers), and their triangles.
	pub hidden: u64,
	pub hidden_triangles: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissedOccluder {
	pub path: String,
	pub reason: String,
	pub pixels: f32,
	/// Objects drawn now that a block filling its box would hide, and their triangles.
	pub would_hide: u64,
	pub would_hide_triangles: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TestedGroup {
	pub group: String,
	pub tested: u64,
	pub hidden: u64,
}

/// An instance path's names ([`crate::scene::load::path_steps`]): `A.B["C.d"].E` is A, B, C.d, E. What isn't a path is one name.
pub fn path_names(path: &str) -> Vec<String> {
	crate::scene::load::path_steps(path).unwrap_or_else(|_| vec![path.to_string()])
}

/// The path an instance's path leads on from: `A.B` for `A.B["C.d"]`.
pub fn parent_path(path: &str) -> String {
	let mut names = path_names(path);
	names.pop();
	let mut parent = String::new();
	for name in &names {
		crate::scene::load::push_segment(&mut parent, name);
	}
	parent
}

/// The model or folder an object belongs to for [`TestedGroup`]: its nearest ancestor with a name of
/// its own (not "Model", "Folder", "default", ...), so that copies of one prop group together
/// wherever they stand; loose parts by the folder holding them.
fn tested_group(path: &str) -> String {
	const GENERIC: [&str; 12] = ["model", "folder", "default", "part", "meshpart", "union", "mesh", "meshes", "group", "assets", "props", "workspace"];
	let names = path_names(path);
	let parents = &names[..names.len().saturating_sub(1)];
	match parents.iter().rposition(|name| {
		let name = name.to_lowercase();
		!GENERIC.contains(&name.as_str()) && !name.chars().all(|c| c.is_ascii_digit())
	}) {
		Some(index) if index > 0 => format!("{} ({})", parents[index], parents[..index].join(".")),
		_ => format!("loose parts in {}", parents.join(".")),
	}
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Culled {
	/// Outside the view.
	pub frustum: u64,
	/// Hidden behind occluders.
	pub occluded: u64,
	/// Beyond their MaxDistance.
	pub distance: u64,
	/// Left out by the graphics quality: past its view distance, or too small on screen ([`levels`]).
	pub quality: u64,
}

/// A view's cost, as Roblox's counters would report it from that camera.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewCost {
	pub name: String,
	/// Every pass but Shadows (Roblox's guidance leaves them out of budgets).
	pub total: Count,
	pub passes: BTreeMap<Pass, Count>,
	pub visible: Visible,
	pub culled: Culled,
	pub occlusion: OcclusionWork,
	/// Every batch drawn, the costliest first ([`Batch::weight`]); summary.json keeps the top ones.
	pub batches: Vec<Batch>,
	pub opportunities: Vec<report::Opportunity>,
	/// What RenderFidelity Performance would change for each mesh with a level-of-detail chain
	/// that draws full detail now.
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub level_gains: Vec<report::LevelGain>,
	/// Where the draws go: draw calls and the instances they draw, by kind (batches of copies,
	/// parts drawn alone, decals, sorted parts, characters, effects, GUIs, the sky).
	pub breakdown: BTreeMap<&'static str, (u64, u64)>,
	/// Each item drawn (index into [`Analysis::items`], its level of detail, the triangles its draws
	/// take), for `items.json` (`--items`).
	#[serde(skip)]
	pub drawn: Vec<(u32, u8, u64)>,
	/// Each item in view that occlusion culling hides, for `items.json`.
	#[serde(skip)]
	pub hidden: Vec<u32>,
	/// Particles retained in the shared pass for each occluded emitter, after stream thinning.
	#[serde(skip)]
	pub(crate) hidden_particles: Vec<(usize, u64)>,
	/// The emitters without particles in it ([`Visible::idle_emitters`]).
	#[serde(skip)]
	pub(crate) idle_emitters: Vec<u32>,
}

/// One entry of `items.json`'s table (`r-object cost --items`): a thing the scene draws, where it is and
/// what it costs at each level of detail.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ItemEntry<'a> {
	path: &'a str,
	/// Its part's index in the scene (`r-object render --ids` numbers parts the same way, plus one).
	#[serde(skip_serializing_if = "Option::is_none")]
	part: Option<usize>,
	kind: Kind,
	pass: Pass,
	/// The mesh's asset id or content key (MeshParts and unions), if any.
	#[serde(skip_serializing_if = "Option::is_none")]
	mesh: Option<&'a str>,
	/// The name of the batch it draws in: things of one name draw together where their order allows.
	#[serde(skip_serializing_if = "Option::is_none")]
	batch: Option<&'a str>,
	/// Triangles per level of detail (one draw's).
	triangles: &'a [u32],
	draws: u32,
	/// RenderFidelity's hold on the chain (0 Automatic, 1 Precise, 2 Performance), when it steps.
	#[serde(skip_serializing_if = "Option::is_none")]
	fidelity: Option<u32>,
	min: [f32; 3],
	max: [f32; 3],
	center: [f32; 3],
	transparent: bool,
	/// Its part's CastShadow, Transparency, Size and class.
	#[serde(skip_serializing_if = "Option::is_none")]
	cast_shadow: Option<bool>,
	#[serde(skip_serializing_if = "Option::is_none")]
	part_transparency: Option<f32>,
	#[serde(skip_serializing_if = "Option::is_none")]
	size: Option<[f32; 3]>,
	#[serde(skip_serializing_if = "Option::is_none")]
	class: Option<&'a str>,
}

/// `items.json`: every item the analysis holds and, per view, what it draws and what occlusion hides.
fn write_items(path: &std::path::Path, scene: &Scene, analysis: &Analysis, costs: &[ViewCost]) -> anyhow::Result<()> {
	let items: Vec<ItemEntry> = analysis
		.items
		.iter()
		.map(|item| {
			let part = item.part.and_then(|index| scene.parts.get(index));
			ItemEntry {
				path: &item.path,
				part: item.part,
				kind: item.kind,
				pass: item.pass,
				mesh: item.geometry.and_then(|geometry| analysis.geometry_meshes.get(&geometry)).map(|(key, _)| key.as_str()),
				batch: item.label.map(|label| analysis.labels[label as usize].as_str()),
				triangles: &item.triangles,
				draws: item.draws,
				fidelity: item.lod.map(|lod| lod.fidelity),
				min: item.bounds.0.to_array(),
				max: item.bounds.1.to_array(),
				center: item.center.to_array(),
				transparent: item.transparent,
				cast_shadow: part.map(|part| part.cast_shadow),
				part_transparency: part.map(|part| part.transparency),
				size: part.map(|part| part.size.to_array()),
				class: part.map(|part| part.class.as_str()),
			}
		})
		.collect();
	let views: Vec<serde_json::Value> = costs
		.iter()
		.map(|cost| serde_json::json!({ "name": cost.name, "drawn": cost.drawn, "hidden": cost.hidden }))
		.collect();
	crate::output::write_json_atomic(path, &serde_json::json!({ "items": items, "views": views }), false)
}

/// What kind of draw a batch is, for [`ViewCost::breakdown`].
fn breakdown_kind(analysis: &Analysis, batch: &Batch) -> &'static str {
	let first = &analysis.items[batch.items[0]];
	match batch.kind {
		Kind::Part => match first.cluster {
			Cluster::Character(..) => "character draws",
			Cluster::Skinned(..) => "skinned-mesh clusters",
			Cluster::Static if batch.sorted => "sorted parts (ForceField, transparent with decals)",
			Cluster::Static if batch.instances > 1 => "batches of copies",
			Cluster::Static => "parts drawn alone",
		},
		Kind::Decal | Kind::Texture => "decal batches",
		Kind::Highlight => "highlight draws",
		Kind::Emitter => "emitters",
		Kind::Beam => "beams",
		Kind::Trail => "trails",
		Kind::Billboard | Kind::Surface | Kind::Adornment | Kind::NameTag => "GUIs and adornments",
		Kind::ScreenGui => "screen GUIs",
	}
}

/// The studs a GUI pixel of a BillboardGui counts for where no view is given: a pixel's 30 studs away.
const PIXEL: f32 = 0.04;

/// How many GUI pixels tall a view is taken to be where no preset says it.
const TALL: f32 = 1080.0;

/// The studs a pixel of a BillboardGui is at the nearest and the farthest that [`by_pixel`] looks: 1.5 and 1,540 studs off at a FieldOfView of 70 in a view of
/// 1,080 pixels.
const PIXELS: [f32; 2] = [1.0 / 512.0, 2.0];

/// Whether how many pixels its studs come to decides what a BillboardGui draws: of one with a sliced image, whose parts need room, and with a TextScaled
/// text, whose letters are large or not (client 0.751).
fn goes_by_pixels(document: &Document, gui: rbx_dom_weak::types::Ref) -> bool {
	let mut stack = vec![gui];
	while let Some(referent) = stack.pop() {
		let Some(object) = document.dom.get_by_ref(referent) else { continue };
		if props::bool(object, "TextScaled", false) || slices::sliced(object) {
			return true;
		}
		stack.extend(object.children().iter().copied());
	}
	false
}

/// The `draws` of a BillboardGui, the triangles of each, by the studs a pixel of it is: every row holds from there to the next one's, to a fiftieth.
/// They are looked at each time a pixel is twice as large, and between two that differ; what comes and goes again in between is missed.
fn by_pixel(draws: impl Fn(f32) -> Vec<u32>) -> Vec<(f32, Vec<u32>)> {
	let [mut pixel, farthest] = PIXELS;
	let mut steps = vec![(pixel, draws(pixel))];
	while pixel < farthest {
		let nearer = pixel;
		pixel *= 2.0;
		let after = draws(pixel);
		while let Some((from, last)) = steps.last().filter(|step| step.1 != after).cloned() {
			let (mut low, mut high, mut there) = (from.max(nearer), pixel, after.clone());
			while high > low * 1.02 {
				let middle = (low * high).sqrt();
				let drawn = draws(middle);
				if drawn == last {
					low = middle;
				} else {
					(high, there) = (middle, drawn);
				}
			}
			steps.push((high, there));
		}
	}
	steps
}

/// Where a sign and its labels take their size and position wholly in studs, the pixels in its box are the reach of its fitted text.
fn fitted_sign(document: &Document, gui: &rbx_dom_weak::Instance, size: [f32; 4]) -> bool {
	let scaled = |[_, x, _, y]: [f32; 4]| x == 0.0 && y == 0.0;
	size[0] > 0.0 && size[2] > 0.0 && scaled(size) && gui.children().iter().all(|&child| {
		let Some(label) = document.dom.get_by_ref(child) else { return false };
		matches!(label.class.as_str(), "TextLabel" | "TextButton" | "TextBox") && label.children().is_empty()
			&& props::bool(label, "TextScaled", false) && props::enum_value(label, "AutomaticSize", 0) == 0
			&& props::udim2(label, "Size").is_some_and(scaled)
			&& props::udim2(label, "Position").is_none_or(scaled)
	})
}

#[derive(Clone, Copy, Debug)]
struct BillboardReach {
	studs: Reach,
	pixels: Reach,
	fitted: bool,
}

/// The box round everything that the draws of a BillboardGui show, by which they leave the view together (client 0.751), from its rectangle's
/// upper left corner: in studs, and what each edge moves by a stud of a pixel's size. `near` and `far`: its draws where a pixel is [`PIXEL`]
/// studs and twice that; no `far` for one of so many pixels.
fn shown(near: &[Quads], far: &[Quads], fitted: bool) -> Option<BillboardReach> {
	let round = |draws: &[Quads]| draws.iter().fold(None, |all, quads| both(all, quads.reach));
	let (near, far) = (round(near)?, round(far));
	// (letters keep their pixels while the rectangle keeps its studs: where they end, in studs, goes straight with a pixel's)
	let Some(far) = far else { return Some(BillboardReach { studs: [0.0; 4], pixels: near, fitted: false }) };
	let pixels = [0, 1, 2, 3].map(|edge| 2.0 * far[edge] - near[edge]);
	let studs = [0, 1, 2, 3].map(|edge| (near[edge] - pixels[edge]) * PIXEL);
	Some(BillboardReach { studs, pixels, fitted })
}

/// Where a BillboardGui's middle stands as a camera sees it, and the box Roblox culls it by: in world axes, round
/// what it shows as the rectangle faces the camera (client 0.751: a frame that fills it, at five sizes, at 10, 25 and
/// 60 studs, under a camera level, 15 and 45 degrees down left the view to the right, above and below to 0.1 studs by it, one that fills a
/// quarter by its quarter; text passes its letters, [`Area::text_reach`]). `reach`: that box ([`shown`]); `None`: the whole rectangle.
/// Return also the studs per pixel at the displayed position, for the draws a GUI of that size makes.
fn facing(billboard: &crate::scene::guis::BillboardGui, reach: Option<BillboardReach>, camera: &Camera, height: f32) -> (Vec3, (Vec3, Vec3), f32) {
	let [right, up, back] = [camera.world.matrix3.x_axis, camera.world.matrix3.y_axis, camera.world.matrix3.z_axis].map(Vec3::from);
	let offset = billboard.offset(right, up, back);
	let place = billboard.anchor + billboard.world_offset + right * offset.x + up * offset.y + back * offset.z;
	let field = 2.0 * (camera.fov.to_radians() * 0.5).tan();
	let pixel_at = |point: Vec3| field * (camera.eye - point).dot(back).max(0.0) / height;
	let pixel = pixel_at(place);
	let [wide, wide_pixels, tall, tall_pixels] = billboard.size;
	let (wide, tall) = (wide + wide_pixels * pixel, tall + tall_pixels * pixel);
	let middle = place + right * (billboard.size_offset[0] * wide) + up * (billboard.size_offset[1] * tall);
	let [left, top, end, bottom] = reach.map_or([0.0, 0.0, wide, tall], |reach| {
		// A raised sign keeps about the text margin it had at its anchor (client 0.751, 34 studs ahead and 7.3 up).
		let unit = if reach.fitted && pixel > 0.0 { pixel.max(pixel_at(billboard.anchor)) } else { pixel };
		[0, 1, 2, 3].map(|edge| reach.studs[edge] + reach.pixels[edge] * unit)
	});
	let half = right.abs() * ((end - left) * 0.5) + up.abs() * ((bottom - top) * 0.5);
	let drawn = middle + right * ((left + end - wide) * 0.5) - up * ((top + bottom - tall) * 0.5);
	(middle, (drawn - half, drawn + half), pixel)
}

/// Draws of the sky: one per face of the skybox the view sees, and the sun and moon (each a square
/// of its angular size) when in view (sky.luau: 1 at FOV 20 looking level, 3 at 70, 7 at 120).
fn sky(camera: &Camera, aspect: f32, sun: Vec3, moon: Vec3, (sun_size, moon_size): (f32, f32)) -> Count {
	// (an orthographic view's near plane is as far off as its eye: here the eye is where the camera stands)
	let culler = Culler::new(&Camera { eye: Vec3::ZERO, world: glam::Affine3A { translation: glam::Vec3A::ZERO, ..camera.world }, near: camera.near - camera.pull, pull: 0.0, ..*camera }, aspect);
	let mut faces = 0;
	const DISTANCE: f32 = 1000.0;
	for axis in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z] {
		let center = axis * DISTANCE;
		let half = (Vec3::ONE - axis.abs()) * DISTANCE;
		if culler.in_frustum((center - half - axis.abs(), center + half + axis.abs())) {
			faces += 1;
		}
	}
	let mut bodies = 0;
	for (direction, size) in [(sun, sun_size), (moon, moon_size)] {
		if size <= 0.0 {
			continue;
		}
		let point = direction.normalize_or_zero() * DISTANCE;
		let half = (size.to_radians() * 0.5).tan() * DISTANCE;
		if culler.in_frustum((point - Vec3::splat(half), point + Vec3::splat(half))) {
			bodies += 1;
		}
	}
	// Studio 0.751 reports whole triangles for the pass: 9, 18, 28, 37, 46 for one to five
	// faces, 10, 29, 38, 48 with a body over one, three, four or five faces.
	Count { draws: faces + bodies, triangles: (28 * faces + 4 * bodies) / 3 }
}

impl Analysis {
	/// Which of its level's distance bands ([`levels::Level::bands`]) an item batches in from `eye`.
	fn distance_band(&self, index: usize, item: &Item, eye: Vec3) -> u8 {
		if item.cluster != Cluster::Static || item.label.is_none() {
			return 0;
		}
		let (low, high) = self.bands[index];
		let distance = crate::lod::box_distance(eye, low, high);
		self.level.bands.iter().filter(|&&edge| distance >= edge).count() as u8
	}

	/// Puts a queued item into the lists it draws in from a view, with the triangles it draws there (None: it is left out
	/// itself and only parts what sorts on either side of it).
	fn sort_in(&self, lists: &mut Lists, culler: &Culler, camera: &Camera, (index, item): (usize, &Item), triangles: Option<u64>) {
		let depth = culler.depth_of(item.middle);
		let stand = camera.stand();
		let level = item_level(item, stand, camera.fov).0 as u8;
		let band = self.distance_band(index, item, stand);
		let (near, far) = match self.far_blur {
			// (Glass and adornments draw as ever, blurred or not)
			Some(blur) if !item.glass && item.kind != Kind::Adornment => blur.lists(depth - camera.pull, self.reach(index, item)),
			_ => (true, false),
		};
		for pass in 0..item.queued {
			let sorted = |again| Sorted {
				depth,
				batch: (item.label.unwrap_or(u32::MAX), level << 4 | band, pass),
				item: index,
				triangles: triangles.unwrap_or(0),
				left_out: triangles.is_none(),
				elsewhere: false,
				again,
			};
			if item.glass {
				lists.glass.push(sorted(false));
				continue;
			}
			// (one queue gone through twice: what draws in one of the lists alone still parts the other's runs)
			lists.near.push(Sorted { elsewhere: triangles.is_some() && !near, ..sorted(false) });
			if self.far_blur.is_some() {
				lists.far.push(Sorted { elsewhere: triangles.is_some() && !far, ..sorted(near) });
			}
		}
	}

	/// How far around its middle a see-through thing reaches, as a far blur takes it: a part to its box's corners, a GUI
	/// nowhere, a beam to its ends, an emitter and a trail to the farthest corner of the box round their particles' and points'
	/// places, whatever their sizes and widths (client 0.751).
	fn reach(&self, index: usize, item: &Item) -> f32 {
		let corner = |middle: Vec3, places: &mut dyn Iterator<Item = Vec3>| places.fold(Vec3::ZERO, |far, place| far.max((place - middle).abs())).length();
		match item.kind {
			Kind::Billboard | Kind::Surface => 0.0,
			Kind::Beam => self.beams.get(&index).map_or(0.0, |beam| (beam.attachment1.translation - beam.attachment0.translation).length() * 0.5),
			Kind::Emitter => self.emitters.get(&index).map_or(0.0, |emitter| {
				corner(Vec3::from(emitter.emitter.cframe.translation), &mut emitter.particles.iter().map(|particle| particle.position))
			}),
			Kind::Trail => self.trails.get(&index).map_or(0.0, |trail| {
				corner(item.center, &mut trail.points.iter().flat_map(|point| [point.position0, point.position1]))
			}),
			_ => (item.bounds.1 - item.bounds.0).length() * 0.5,
		}
	}

	/// What a stream at the camera keeps of its particles in a view, by what the emitters in it would hold together, behind a wall or
	/// not ([`StreamShare::at_camera`]). A timeline's are thinned as they are born ([`crate::scene::playback::Playback::streams`]).
	fn streams_at(&self, eye: Vec3, look: Vec3, culler: &Culler) -> f64 {
		let Some(streams) = self.level.streams else {
			return f64::INFINITY;
		};
		let mut held: Vec<(f64, f32)> = self.emitters.iter().filter_map(|(&index, item)| {
			let offset = item.follow.map_or(Vec3::ZERO, |follow| follow.offset(eye, look));
			let bounds = (self.items[index].bounds.0 + offset, self.items[index].bounds.1 + offset);
			(culler.in_frustum(bounds) && crate::lod::box_distance(eye, bounds.0, bounds.1) <= self.level.effects).then(|| (item.stock(), item.distance(eye, offset)))
		}).collect();
		// (in one order: the sums' last digits say nothing of the map's)
		held.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
		streams.at_camera(&held)
	}

	/// The cost from one camera (`aspect`: the view's width over its height).
	pub fn view(&self, name: &str, camera: &Camera, aspect: f32, options: &CostOptions) -> ViewCost {
		self.view_with_culler(name, camera, aspect, options, None).0
	}

	/// The same, keeping the view's depth buffer for the lights of a timeline.
	fn view_with_culler(&self, name: &str, camera: &Camera, aspect: f32, options: &CostOptions, mut history: Option<&mut BlockHistory>) -> (ViewCost, Culler) {
		let mut culler = Culler::measured(camera, aspect);
		// what goes by the distance from the camera takes it from here: an orthographic camera's eye is far behind it
		let stand = camera.stand();
		// which parts are too far or too small at the quality (crate::quality::drawn; none before an orthographic camera,
		// as the renderer draws it)
		let lod = crate::lod::Lod { quality: self.quality, cull: camera.pull == 0.0 };
		let mut occlusion = OcclusionWork::default();
		let previous = history.as_deref_mut().map(std::mem::take).unwrap_or_default();
		let mut blocks = HashMap::new();
		let mut solid_depth = None;
		// meshes in the view too detailed for their size there (missed occluders)
		let too_detailed: std::cell::RefCell<Vec<(&Occluder, f32, f32)>> = std::cell::RefCell::new(Vec::new());
		if !options.no_occlusion {
			// every occluder that covers enough of the view: 472 views of ten maps matched Studio's draws best with no
			// limit once the occluder rules were right (-0.3 %; the 64 largest +3.9 %)
			let ranked = ranked_occluders(&self.occluders, &culler, camera, |occluder, cells, needed| too_detailed.borrow_mut().push((occluder, cells, needed)));
			occlusion.candidates = ranked.len() as u64;
			for (_, occluder) in &ranked {
				if occluder.positions.is_some() {
					occlusion.candidate_meshes += 1;
					occlusion.candidate_mesh_triangles += occluder.shape.count() as u64;
				}
			}
			if let Some(now) = history.as_deref_mut() {
				for wall in &self.occluders {
					if let Some((part, id)) = wall.block && culler.in_frustum(wall.bounds) {
						blocks.insert(part, id);
						if wall.encloses(stand) {
							now.unavailable.insert(id);
						}
					}
				}
			}
			let late = |wall: &Occluder| wall.block.is_some_and(|(_, id)| previous.unavailable.contains(&id));
			culler.occlude_all(ranked.iter().enumerate().filter(|(_, (_, wall))| !late(wall)).map(|(rank, (_, wall))| (&wall.shape, rank as u16)));
			let mut deferred = Vec::new();
			for (rank, (_, occluder)) in ranked.into_iter().enumerate() {
				let pixels = culler.screen_extent(occluder.bounds).0;
				occlusion.occluders += 1;
				occlusion.occluder_positions += occluder.positions.unwrap_or(8) as u64;
				occlusion.mesh_occluders += occluder.positions.is_some() as u64;
				occlusion.occluder_pixels += pixels as f64;
				occlusion.occluder_triangles += occluder.shape.count() as u64;
				occlusion.used.push(OccluderUse {
					path: occluder.path.clone(),
					mesh_id: occluder.mesh.clone(),
					positions: occluder.positions.unwrap_or(8),
					triangles: occluder.shape.count() as u32,
					mesh: occluder.positions.is_some(),
					pixels,
					hidden: 0,
					hidden_triangles: 0,
				});
				if late(occluder) {
					deferred.push((rank, occluder));
				}
			}
			// A block hidden or around the eye last time needs one view before hiding solids again.
			// Keep the full current depth for lights, characters and effects.
			// A block still completely hidden cannot change any depth. Only a reveal needs a copy.
			if deferred.iter().any(|(_, wall)| culler.visible_box(cull::box_corners(&wall.cframe, wall.size))) {
				solid_depth = Some(culler.clone());
			}
			culler.occlude_all(deferred.into_iter().map(|(rank, wall)| (&wall.shape, rank as u16)));
		}
		// tested objects drawn, for the missed occluders below; tested objects by group
		let mut shown: Vec<(usize, u64)> = Vec::new();
		let mut tested_groups: HashMap<&str, (u64, u64)> = HashMap::new();
		let mut culled = Culled::default();
		let mut visible = Visible::default();
		// batches by label, depth (sorted ones) and level of detail; items without a label alone
		let mut groups: HashMap<(u32, i64, u8, usize), usize> = HashMap::new();
		let mut batches: Vec<Batch> = Vec::new();
		let mut particles_pass = 0u64;
		// the see-through things in their depth-sorted lists, and which cells of the world bring theirs in
		let mut lists = Lists::default();
		let cells_seen: Vec<bool> = self.cells.iter().map(|&bounds| culler.in_frustum(bounds)).collect();
		let mut characters_seen: HashSet<u32> = HashSet::new();
		let mut billboards_seen: HashSet<Option<&rbx_dom_weak::types::Ref>> = HashSet::new();
		let record = options.items || options.attribute;
		let mut drawn: Vec<(u32, u8, u64)> = Vec::new();
		let mut hidden: Vec<u32> = Vec::new();
		let mut hidden_particles = Vec::new();
		let mut character_opaque: HashMap<u32, (HashSet<u32>, u64)> = HashMap::new();
		let look = -Vec3::from(camera.world.matrix3.z_axis);
		let at_camera = self.streams_at(stand, look, &culler);
		let mut fills: Vec<EmitterFill> = Vec::new();
		for (index, stored) in self.items.iter().enumerate() {
			// an emitter on a CameraFollow part stands under this view's camera, as a game's client
			// keeps it (scene::follow)
			let moved;
			let (item, offset) = if let Some(follow) = self.emitters.get(&index).and_then(|emitter| emitter.follow) {
				let offset = follow.offset(stand, look);
				moved = Item { bounds: (stored.bounds.0 + offset, stored.bounds.1 + offset), center: stored.center + offset, middle: stored.middle + offset, ..stored.clone() };
				(&moved, offset)
			} else if let Some((_, billboard, reach)) = self.billboard_guis.get(&index) {
				let (center, bounds, pixel) = facing(billboard, *reach, camera, self.tall);
				let mut item = Item { bounds, center, ..stored.clone() };
				if let Some(steps) = self.billboard_steps.get(&index) {
					let triangles = steps.iter().rev().find(|step| step.0 <= pixel).or(steps.first()).map_or(0, |step| step.1);
					// (a draw the GUI has at other distances)
					if triangles == 0 {
						continue;
					}
					item.triangles = vec![triangles];
				}
				moved = item;
				(&moved, Vec3::ZERO)
			} else {
				(stored, Vec3::ZERO)
			};
			// a ScreenGui draws over the view, not at a place in the world
			let on_screen = item.kind == Kind::ScreenGui;
			if !on_screen && !culler.in_frustum(item.cluster_bounds.unwrap_or(item.bounds)) {
				culled.frustum += 1;
				if item.queued > 0 && item.cell.is_some_and(|cell| cells_seen[cell as usize]) {
					self.sort_in(&mut lists, &culler, camera, (index, item), None);
				}
				continue;
			}
			// a SurfaceGui draws from its face's side only
			if self.surface_faces.get(&index).is_some_and(|&(center, normal)| (camera.eye - center).dot(normal) <= 0.0) {
				culled.frustum += 1;
				continue;
			}
			// (an emitter's box takes in its particles' size: one of 20-stud particles went at 1,620 studs where a block went at 1,597)
			if matches!(item.kind, Kind::Emitter | Kind::Beam | Kind::Trail | Kind::Surface) && crate::lod::box_distance(stand, item.bounds.0, item.bounds.1) > self.level.effects {
				culled.quality += 1;
				continue;
			}
			// Roblox draws only the particles whose middle is in front of the camera (Studio 0.751: emitters
			// behind the camera whose particles drift forward counted those past its plane, 266 and 184 of
			// 400 as their spread predicts; one 50 studs back with 56-stud particles none; to the sides of
			// the view an emitter is kept or culled whole)
			let in_front = self.emitters.get(&index).map(|emitter| emitter.front_triangles(stand, look, offset, emitter.share(at_camera, stand, offset)));
			if in_front == Some(0) {
				culled.frustum += 1;
				continue;
			}
			// the particle pass takes every emitter in view, hidden or not (o1: emitters behind
			// a wall lose their own draws, not the pass's)
			particles_pass += in_front.unwrap_or(0);
			let distance = if on_screen {
				0.0
			} else if let Some((_, billboard, _)) = self.billboard_guis.get(&index) {
				culler.depth_of(billboard.anchor) - camera.pull
			} else {
				item.center.distance(stand)
			};
			if distance > item.max_distance {
				culled.distance += 1;
				continue;
			}
			// a name tag shows its name, its bar, both or neither (never the local character's own)
			if let Some((tag, bar)) = self.name_tags.get(&index)
				&& !tag.shown(stand).is_ok_and(|(name, health)| (if *bar { health } else { name }) > 0.0)
			{
				culled.distance += 1;
				continue;
			}
			// Too small on screen takes the emitter's own draw, but leaves its particles in the shared pass above.
			let cull = item.cull.or_else(|| {
				let (low, high) = item.bounds;
				(self.level.effects.is_finite() && matches!(item.kind, Kind::Emitter | Kind::Beam)).then_some(((low + high) * 0.5, high - low))
			});
			if let Some((middle, size)) = cull
				&& !(if options.studio && lod.cull {
					let half = size * 0.5;
					self.level.drawn(stand, camera.fov, (middle - half, middle + half), middle, size.length())
				} else {
					lod.drawn(camera, middle, size)
				})
			{
				culled.quality += 1;
				if item.queued > 0 {
					self.sort_in(&mut lists, &culler, camera, (index, item), None);
				}
				continue;
			}
			let box_tested = item.tested();
			// (no wall hides a BillboardGui, a SurfaceGui, a handle or a SelectionBox: client 0.751, behind one that hid the parts there)
			let tested = !item.always && !matches!((item.kind, item.pass), (Kind::Billboard | Kind::Surface, _) | (Kind::Adornment, Pass::Ui));
			occlusion.tested += u64::from(tested);
			let (level, triangles) = item_level(item, stand, camera.fov);
			let beam = (item.kind == Kind::Beam).then(|| self.beams.get(&index)).flatten().map(|beam| 2 * u64::from(beam_segments(beam, stand)));
			let triangles = in_front.or(beam).unwrap_or(triangles);
			if tested && !options.no_occlusion {
				let group = tested_groups.entry(self.tested_groups[index].get_or_init(|| tested_group(&item.path)).as_str()).or_default();
				group.0 += 1;
				let pixels = culler.screen_extent(item.cluster_bounds.unwrap_or(item.bounds)).0 as f64;
				occlusion.tested_pixels += pixels;
				let solid = item.cluster == Cluster::Static && item.pass == Pass::Opaque && item.queued == 0 && !item.transparent
					&& matches!(item.kind, Kind::Part | Kind::Decal | Kind::Texture);
				let depth = if solid { solid_depth.as_ref().unwrap_or(&culler) } else { &culler };
				let clear = depth.visible_box(box_tested);
				let mut redraw = false;
				if solid && let Some(now) = history.as_deref_mut()
					&& let Some(&id) = item.part.and_then(|part| blocks.get(&part))
				{
					if item.kind == Kind::Part {
						if clear {
							now.clear.insert(id);
						} else {
							now.unavailable.insert(id);
						}
					}
					redraw = !clear && previous.clear.contains(&id);
				}
				if !clear && !redraw {
					occlusion.hidden_pixels += pixels;
					group.1 += 1;
					if let Some(owner) = depth.hidden_by(box_tested).and_then(|owner| occlusion.used.get_mut(owner as usize)) {
						owner.hidden += 1;
						owner.hidden_triangles += triangles;
					}
					culled.occluded += 1;
					if record {
						hidden.push(index as u32);
						if let Some(front) = in_front {
							hidden_particles.push((index, front / 2));
						}
					}
					if item.queued > 0 {
						self.sort_in(&mut lists, &culler, camera, (index, item), None);
					}
					continue;
				}
				// A draw retained by history is not a saving from adding a missed occluder to this depth.
				if clear && (solid_depth.is_none() || culler.visible_box(box_tested)) {
					shown.push((index, triangles));
				}
			}
			if record {
				drawn.push((index as u32, level as u8, triangles * item.draws as u64));
			}
			let depth = if item.sorted { (culler.depth_of(item.center) * 100.0).round() as i64 } else { 0 };
			// copies batch per distance band from the camera
			let band = self.distance_band(index, item, stand);
			let key = match item.label {
				Some(label) => {
					// A character's label includes its display path. Same-named models still have separate clusters.
					let owner = match (item.kind, item.cluster) {
						(Kind::Part | Kind::Decal | Kind::Texture, Cluster::Character(id, _)) => id as usize,
						_ => usize::MAX,
					};
					(label, depth, (level as u8) << 4 | band, owner)
				}
				None => (u32::MAX, 0, 0, index),
			};
			if item.queued > 0 {
				self.sort_in(&mut lists, &culler, camera, (index, item), Some(triangles));
			}
			let batch = if item.queued > 0 { usize::MAX } else { *groups.entry(key).or_insert_with(|| {
				batches.push(Batch {
					label: match item.label {
						Some(label) => self.labels[label as usize].clone(),
						None => format!("{:?} {}", item.kind, item.path),
					},
					pass: item.pass,
					kind: item.kind,
					draws: item.draws as u64,
					instances: 0,
					triangles: 0,
					sorted: item.sorted,
					invisible: item.invisible,
					examples: Vec::new(),
					items: Vec::new(),
					level: level as u8,
					band,
					list: (0, 0),
				});
				batches.len() - 1
			}) };
			if batch != usize::MAX {
				let entry = &mut batches[batch];
				entry.instances += 1;
				entry.triangles += triangles * item.draws as u64;
				if entry.examples.len() < 3 && !entry.examples.contains(&item.path) {
					entry.examples.push(item.path.clone());
				}
				entry.items.push(index);
			}
			match item.kind {
				Kind::Part => {
					visible.parts += 1;
					if item.transparent {
						visible.transparent_parts += 1;
					}
					if let Cluster::Character(id, _) = item.cluster {
						characters_seen.insert(id);
						if item.pass == Pass::Opaque {
							let entry = character_opaque.entry(id).or_default();
							entry.0.extend(item.appearance);
							entry.1 += triangles;
						}
					}
					match item.geometry.and_then(|geometry| self.geometry_meshes.get(&geometry)) {
						Some((_, true)) => visible.unions += 1,
						Some((_, false)) => visible.meshes += 1,
						None => {}
					}
				}
				Kind::Decal | Kind::Texture => visible.decals += 1,
				Kind::Highlight => visible.highlights += 1,
				Kind::Emitter => {
					visible.emitters += 1;
					visible.particles += triangles / 2;
					if let Some(emitter) = self.emitters.get(&index) {
						let fill = emitter.share(at_camera, stand, offset) * emitter.fill(camera, aspect, offset) as f64;
						visible.particle_fill += fill;
						fills.push(EmitterFill { path: item.path.clone(), fill, particles: triangles / 2 });
					}
				}
				Kind::Beam => {
					visible.beams += 1;
					if item.invisible {
						visible.invisible_beams += 1;
					}
					if let Some(beam) = self.beams.get(&index) {
						let mut vertices = Vec::new();
						crate::render::beams::triangles_before(beam, camera, &mut vertices);
						let fill = ribbon_fill(&vertices, camera, aspect);
						visible.particle_fill += fill;
						fills.push(EmitterFill { path: item.path.clone(), fill, particles: 0 });
					}
				}
				Kind::Trail => {
					visible.trails += 1;
					if let Some(trail) = self.trails.get(&index) {
						let mut vertices = Vec::new();
						crate::render::trails::triangles(trail, camera.eye, &mut vertices);
						let fill = ribbon_fill(&vertices, camera, aspect);
						visible.particle_fill += fill;
						fills.push(EmitterFill { path: item.path.clone(), fill, particles: 0 });
					}
				}
				Kind::Billboard => visible.billboards += u64::from(billboards_seen.insert(self.billboard_guis.get(&index).map(|(gui, ..)| gui))),
				Kind::Surface => {}
				Kind::Adornment => visible.adornments += 1,
				Kind::NameTag | Kind::ScreenGui => {}
			}
		}
		fills.sort_by(|a, b| b.fill.total_cmp(&a.fill).then_with(|| a.path.cmp(&b.path)));
		if !options.all_emitters {
			fills.truncate(FULLEST);
		}
		visible.fullest = fills;
		let in_reach = |(low, high): (Vec3, Vec3)| culler.in_frustum((low, high)) && crate::lod::box_distance(camera.eye, low, high) <= self.level.effects;
		let idle_emitters: Vec<u32> = self.idle_emitters.iter().enumerate().filter(|(_, (bounds, _))| in_reach(*bounds)).map(|(index, _)| index as u32).collect();
		visible.idle_emitters = idle_emitters.len() as u64;
		// each list back to front, neighbours of one batch sharing a draw (m10). Its things come cell of the world by cell, in the order
		// they came into the world, a file's from the top down, a part with its decals. What lies equally deep draws with the decals
		// after the rest, a few in that order (client 0.751: a block, a ball, a block and a ball side by side are four draws, and two put
		// in with the blocks first) and more of them mixed ([`order`])
		let decal = |sorted: &Sorted| matches!(self.items[sorted.item].kind, Kind::Decal | Kind::Texture);
		let turn = |sorted: &Sorted| {
			let item = &self.items[sorted.item];
			(item.cell, sorted.batch.2, item.part.unwrap_or(usize::MAX), decal(sorted), sorted.item)
		};
		for (list_index, mut list) in (0u8..).zip([lists.glass, lists.near, lists.far]) {
			list.sort_by_key(turn);
			order::sort(&mut list, &|a: &Sorted, b: &Sorted| b.depth.total_cmp(&a.depth).then_with(|| decal(a).cmp(&decal(b))));
			let mut run = None;
			let mut open = None;
			for sorted in list {
				if sorted.elsewhere {
					(run, open) = (None, None);
					continue;
				}
				if sorted.batch.0 == u32::MAX || run != Some(sorted.batch) {
					run = Some(sorted.batch);
					open = None;
				}
				if sorted.left_out {
					continue;
				}
				let item = &self.items[sorted.item];
				let batch = *open.get_or_insert_with(|| {
					batches.push(Batch {
						label: match item.label {
							Some(label) => self.labels[label as usize].clone(),
							None => format!("{:?} {}", item.kind, item.path),
						},
						pass: item.pass,
						kind: item.kind,
						draws: item.draws as u64,
						instances: 0,
						triangles: 0,
						sorted: true,
						invisible: item.invisible,
						examples: Vec::new(),
						items: Vec::new(),
						level: sorted.batch.1 >> 4,
						band: sorted.batch.1 & 15,
						list: (list_index, sorted.batch.2),
					});
					batches.len() - 1
				});
				let entry = &mut batches[batch];
				if sorted.batch.2 == 0 && !sorted.again {
					entry.instances += 1;
				}
				entry.items.push(sorted.item);
				entry.triangles += sorted.triangles * item.draws as u64;
				if entry.examples.len() < 3 && !entry.examples.contains(&item.path) {
					entry.examples.push(item.path.clone());
				}
			}
		}
		let mut passes: BTreeMap<Pass, Count> = BTreeMap::new();
		for batch in &batches {
			passes.entry(batch.pass).or_default().add(batch.draws, batch.triangles);
		}
		// the particle pass: one draw over every live particle in view (p1)
		if particles_pass > 0 {
			passes.entry(Pass::Particles).or_default().add(1, particles_pass);
		}
		// (Studio 0.751 Scene Analysis: with any Atmosphere in Lighting no Sky pass, whatever its Density or
		// Haze; without one, a skybox's three draws and a fourth looking up, with a Sky object or without)
		if !self.atmosphere {
			let sky = sky(camera, aspect, self.sun, self.moon, self.celestial);
			if sky.draws > 0 {
				passes.entry(Pass::Sky).or_default().add(sky.draws, sky.triangles);
			}
		}
		// Terrain's Clouds: five cloud draws and a transparent one (x1)
		if self.clouds {
			passes.entry(Pass::Cloud).or_default().add(5, 5);
			passes.entry(Pass::Transparent).or_default().add(CLOUD_OVERLAY.draws, CLOUD_OVERLAY.triangles);
		}
		// characters under Unified: two post-process draws once any is in view, and dynamic shadows of
		// a draw per opaque appearance plus one (h1: blocks 2, three materials 4, R15 3, R6 2);
		// under Future neither (h2: their shadows are cached like the world's)
		visible.characters = characters_seen.len() as u64;
		if !characters_seen.is_empty() && self.technology == 5 {
			passes.entry(Pass::GenericPostProcess).or_default().add(2, 2);
			for id in &characters_seen {
				let (appearances, triangles) = character_opaque.get(id).cloned().unwrap_or_default();
				passes.entry(Pass::Shadows).or_default().add(appearances.len() as u64 + 1, triangles + 12);
			}
		}
		let mut total = Count::default();
		for (pass, count) in &passes {
			if !matches!(pass, Pass::Shadows | Pass::Ui2d) {
				total.add(count.draws, count.triangles);
			}
		}
		let opportunities = report::opportunities(self, &batches);
		let level_gains = report::level_gains(self, &batches, stand, camera.fov);
		let mut breakdown: BTreeMap<&'static str, (u64, u64)> = BTreeMap::new();
		for batch in &batches {
			let entry = breakdown.entry(breakdown_kind(self, batch)).or_default();
			entry.0 += batch.draws;
			entry.1 += batch.instances;
		}
		let fixed: u64 = shared_passes(&passes).map(|(_, count)| count.draws).sum();
		if fixed > 0 {
			breakdown.insert("sky, clouds and shared passes", (fixed, 0));
		}
		batches.sort_by(|a, b| b.weight().total_cmp(&a.weight()).then_with(|| a.label.cmp(&b.label)).then_with(|| a.pass.cmp(&b.pass)).then_with(|| a.kind.cmp(&b.kind)));
		occlusion.hidden = culled.occluded;
		if options.no_occlusion {
			occlusion.tested = 0;
		} else {
			// what a block filling each large non-occluder would hide of what is drawn now
			let mut missed: Vec<_> = self
				.not_occluders
				.iter()
				.filter(|part| {
					let local = part.cframe.inverse().transform_point3(stand).abs();
					!local.cmple(part.size * 0.5).all() && culler.in_frustum(part.bounds)
				})
				.map(|part| (culler.screen_extent(part.bounds).0, part.part, &part.cframe, part.size, part.reason.clone(), &part.path))
				.collect();
			for (occluder, cells, needed) in too_detailed.into_inner() {
				let faces = occluder.detail.map_or(0, |detail| detail.faces);
				let reason = format!("a mesh of {faces} flat faces, too detailed for its size here (it would occlude {:.1} times as large)", (needed / cells.max(1.0)).sqrt());
				missed.push((culler.screen_extent(occluder.bounds).0, occluder.part, &occluder.cframe, occluder.size, reason, &occluder.path));
			}
			let least = MISSED_MIN_SHARE * cull::BUFFER_WIDTH as f32 * cull::BUFFER_WIDTH as f32 / aspect.max(0.01);
			missed.retain(|entry| entry.0 >= least);
			missed.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.5.cmp(b.5)));
			for (pixels, part, cframe, size, reason, path) in missed.into_iter().take(MISSED_PER_VIEW) {
				let mut trial = culler.clone();
				for triangle in cull::block_triangles(cframe, size) {
					trial.occlude(triangle);
				}
				let mut entry = MissedOccluder { path: path.clone(), reason, pixels, would_hide: 0, would_hide_triangles: 0 };
				for &(index, triangles) in &shown {
					// not what lies inside the part itself
					let item = &self.items[index];
					let same = part.zip(item.part).map_or_else(|| item.path == entry.path, |(a, b)| a == b);
					if !same && !trial.visible_box(item.tested()) {
						entry.would_hide += 1;
						entry.would_hide_triangles += triangles;
					}
				}
				if entry.would_hide > 0 {
					occlusion.missed.push(entry);
				}
			}
			occlusion.missed.sort_by(|a, b| b.would_hide.cmp(&a.would_hide).then_with(|| a.path.cmp(&b.path)));
			let mut groups: Vec<TestedGroup> = tested_groups.into_iter().map(|(group, (tested, hidden))| TestedGroup { group: group.to_string(), tested, hidden }).collect();
			groups.sort_by(|a, b| b.tested.cmp(&a.tested).then(a.group.cmp(&b.group)));
			groups.truncate(12);
			occlusion.groups = groups;
		}
		(ViewCost { name: name.to_string(), total, passes, visible, culled, occlusion, batches, opportunities, level_gains, breakdown, drawn, hidden, hidden_particles, idle_emitters }, culler)
	}

	/// What the whole scene holds, whatever a view sees.
	pub fn scene_counts(&self) -> SceneCounts {
		let mut counts = SceneCounts::default();
		let mut batches = HashSet::new();
		let mut alone = 0;
		let mut meshes = HashSet::new();
		let mut billboards = HashSet::new();
		for (index, item) in self.items.iter().enumerate() {
			match item.label {
				Some(label) if !item.sorted => {
					batches.insert(label);
				}
				_ => alone += 1,
			}
			match item.kind {
				Kind::Part => {
					counts.parts += 1;
					if item.transparent {
						counts.transparent_parts += 1;
					}
					match item.geometry.and_then(|geometry| self.geometry_meshes.get(&geometry).map(|mesh| (geometry, mesh))) {
						Some((_, (_, true))) => counts.unions += 1,
						Some((geometry, (_, false))) => {
							counts.meshes += 1;
							meshes.insert(geometry);
						}
						None => {}
					}
				}
				Kind::Decal | Kind::Texture => counts.decals += 1,
				Kind::Emitter => counts.emitters += 1,
				Kind::Beam => {
					counts.beams += 1;
					if item.invisible {
						counts.invisible_beams += 1;
					}
				}
				Kind::Trail => counts.trails += 1,
				Kind::Billboard => counts.billboards += u64::from(billboards.insert(self.billboard_guis.get(&index).map(|(gui, ..)| gui))),
				Kind::Highlight => counts.highlights += 1,
				_ => {}
			}
		}
		counts.unique_meshes = meshes.len() as u64;
		counts.meshes_without_lods = self.meshes.stats.values().filter(|stats| stats.lods.len() == 1 && !stats.skinned).count() as u64;
		counts.characters = self.characters.len() as u64;
		counts.batches = batches.len() as u64 + alone;
		counts
	}
}

/// What the whole scene holds, whatever a view sees.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneCounts {
	pub parts: u64,
	pub transparent_parts: u64,
	pub meshes: u64,
	pub unique_meshes: u64,
	/// Distinct meshes whose file has no level-of-detail chain (no step down whatever the distance).
	pub meshes_without_lods: u64,
	pub unions: u64,
	pub decals: u64,
	pub emitters: u64,
	pub beams: u64,
	pub invisible_beams: u64,
	pub trails: u64,
	pub billboards: u64,
	pub highlights: u64,
	pub characters: u64,
	/// Batches were everything in view at once (no culling).
	pub batches: u64,
}

/// The cost of a job's views, and the opportunities over them all.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostReport {
	pub technology: u32,
	pub quality: u32,
	pub occlusion: bool,
	/// Workspace.MeshStreamingAndImprovedLods as the file sets it (0 Default, 1 Disabled, 2 Enabled).
	#[serde(skip_serializing_if = "Option::is_none")]
	pub mesh_streaming: Option<u32>,
	pub scene: SceneCounts,
	/// Deduplicated mesh and texture memory upper-bound estimate in bytes (populated only when `--memory` is requested).
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub memory: Option<memory::MemoryReport>,
	pub views: Vec<ViewCost>,
	/// The views' opportunities, what they would save on average over the views first.
	pub opportunities: Vec<report::Summary>,
	/// The report as text (`r-object cost` prints it).
	pub lines: Vec<String>,
	pub warnings: Vec<String>,
	/// The cost loop's summary (`analysis.txt`, and the what-if's), printed after `lines`.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub agent: Vec<String>,
	/// Views over the run's budget (`--budget`).
	pub over_budget: usize,
}

/// A view's cost images and numbers for a job: the analysis of `scene` (read from `document`), each
/// view's cost from its camera and size (`shots`), `<view>.draws.png` and `<view>.heat.png` (unless
/// `no_images`), and `cost.json` with every batch. The report returned keeps each view's costliest
/// batches only.
#[allow(clippy::too_many_arguments)]
pub fn run(
	renderer: &dyn crate::render::ImageRenderer,
	scene: &Scene,
	document: &Document,
	options: &CostOptions,
	views: &[crate::job::NamedView],
	shots: &[(Camera, u32, u32)],
	out: &std::path::Path,
	gpu: Option<&crate::budget::GpuGate>,
	reload: Option<&dyn Fn() -> anyhow::Result<Document>>,
	input: &str,
	// (Lighting, MaterialService) lent by another file
	lent: (bool, bool),
) -> anyhow::Result<CostReport> {
	// the cost loop: its own costing of every view (attributed, with pixels), the report's from it
	let (analysis, costs, memory, agent_lines, over_budget) = if options.attribute && options.grid.is_none() {
		let preset = agent::preset_of(options, shots.first().map_or((1920, 1080), |(_, width, height)| (*width, *height)))?;
		let quality = prices::Quality::of_scale(options.quality(), options.client_quality, preset.phone);
		let setup = agent::Setup { renderer, options, names: views.iter().map(|view| view.name.clone()).collect(), shots, preset, quality, gpu, lent_lighting: lent.0, lent_materials: lent.1 };
		let (costed, lines, over) = agent::run(&setup, scene, document, reload, out, input)?;
		(costed.analysis, costed.costs, costed.memory, lines, over)
	} else {
		let analysis = Analysis::new(scene, document, renderer.assets(), options);
		// each view on every core (a map's 20-stud grid, 440 views: 4.6 s one after another)
		let costs: Vec<ViewCost> = views.par_iter().zip(shots.par_iter()).map(|(view, (camera, width, height))| analysis.view(&view.name, camera, *width as f32 / (*height).max(1) as f32, options)).collect();
		let memory = options.memory.then(|| memory::measure_client(scene, &analysis.meshes, renderer.assets(), &options.excluded_textures, &memory::seen(scene, &analysis, shots.iter().zip(&costs).map(|((camera, width, height), cost)| (camera, (*width, *height), cost)))));
		(analysis, costs, memory, Vec::new(), 0)
	};
	let mut grid_lines = Vec::new();
	if let Some(spacing) = options.grid {
		let cameras: Vec<Camera> = shots.iter().map(|(camera, _, _)| *camera).collect();
		let cells = grid::cells(&costs, &cameras);
		grid::write(&cells, spacing, out)?;
		if !options.no_images && !cells.is_empty() {
			let (spec, width, height) = grid::overhead(&cells, spacing);
			let camera = spec.place(None, width, height);
			let background = views.first().map(|view| view.view.background).unwrap_or_default();
			let request = crate::render::ViewRequest { width, height, camera: spec, background, msaa: 4, bloom: false, ..Default::default() };
			let (drawn, _) = renderer.render_gated(scene, std::slice::from_ref(&request), gpu)?;
			if let Some(image) = drawn.first() {
				let values: [(&str, grid::Value); 3] = [("draws", |cell| cell.draws), ("triangles", |cell| cell.triangles), ("occlusion", |cell| cell.occluder_positions)];
				for (suffix, value) in values {
					let painted = grid::paint(&image.rgba, &camera, image.width, image.height, &cells, spacing, value);
					crate::output::write_png(&out.join(format!("grid.{suffix}.png")), image.width, image.height, &painted, true)?;
				}
			}
		}
		grid_lines = grid::lines(&cells, spacing, options.grid_area.as_deref().unwrap_or("the map"));
	}
	if !options.no_images && options.grid.is_none() {
		let mut scenes = Vec::new();
		let mut requests = Vec::new();
		let mut names = Vec::new();
		for ((view, (camera, width, height)), cost) in views.iter().zip(shots).zip(&costs) {
			for (heat, suffix) in [(false, "draws"), (true, "heat")] {
				scenes.push(images::scene(scene, &analysis, cost, heat));
				requests.push(crate::render::ViewRequest {
					width: *width,
					height: *height,
					gui_scale: options.mobile.map(|screen| screen.dpi_scale),
					camera: camera.spec(),
					background: view.view.background,
					msaa: 4,
					bloom: false,
					..Default::default()
				});
				names.push(format!("{}.{suffix}.png", view.name));
			}
		}
		for ((cost_scene, request), name) in scenes.iter().zip(&requests).zip(&names) {
			let (drawn, _) = renderer.render_gated(cost_scene, std::slice::from_ref(request), gpu)?;
			if let Some(image) = drawn.first() {
				crate::output::write_png(&out.join(name), image.width, image.height, &image.rgba, true)?;
			}
		}
	}
	let mut warnings = analysis.warnings.clone();
	if let Some(mem) = &memory {
		warnings.extend(memory::missing_texture_warnings(mem));
	}
	let mut report = CostReport {
		technology: analysis.technology,
		quality: analysis.quality,
		occlusion: !options.no_occlusion,
		mesh_streaming: analysis.mesh_streaming,
		scene: analysis.scene_counts(),
		memory,
		opportunities: report::summarize(&costs),
		views: costs,
		lines: Vec::new(),
		warnings,
		agent: agent_lines,
		over_budget,
	};
	if options.items {
		write_items(&out.join("items.json"), scene, &analysis, &report.views)?;
	}
	report.lines = report::lines(&report);
	report.lines.extend(grid_lines);
	// a grid's hundreds of views written compact: pretty, a map's 20-stud grid (440 views) wrote
	// 140 MB here, 80 % of it each view's occluders
	if report.views.len() <= PRETTY_VIEWS {
		crate::output::write_json_atomic(&out.join("cost.json"), &report, true)?;
	} else {
		write_compact(&out.join("cost.json"), &mut report)?;
	}
	// the report the job returns (summary.json, the service's answer, --json) keeps each view's first
	// `top` batches, occluders used, missed occluders and tested groups; cost.json keeps every one (a
	// grid's summary.json held every occluder of every view: 134 MB, its --json 74 MB more)
	let top = options.top.unwrap_or(24);
	for view in &mut report.views {
		view.batches.truncate(top);
		view.occlusion.used.truncate(top);
		view.occlusion.missed.truncate(top);
		view.occlusion.groups.truncate(top);
	}
	Ok(report)
}

/// `report` as compact JSON, as serde writes it, its views serialized on every core a batch at a time
/// and written into the rest of it in order (a grid's 440 views: 80 MB).
fn write_compact(path: &std::path::Path, report: &mut CostReport) -> anyhow::Result<()> {
	use std::io::Write;
	let views = std::mem::take(&mut report.views);
	let shell = serde_json::to_vec(&*report);
	report.views = views;
	let shell = shell?;
	const MARK: &[u8] = b"\"views\":[]";
	let Some(at) = shell.windows(MARK.len()).position(|window| window == MARK) else {
		return crate::output::write_json_atomic(path, &*report, false);
	};
	let views = &report.views;
	crate::output::write_atomic_with(path, |writer| {
		writer.write_all(&shell[..at + MARK.len() - 1])?;
		let batch = rayon::current_num_threads().max(1) * 4;
		for (index, chunk) in views.chunks(batch).enumerate() {
			let written: Vec<Vec<u8>> = chunk.par_iter().map(serde_json::to_vec).collect::<Result<_, _>>()?;
			for (offset, view) in written.iter().enumerate() {
				if index + offset > 0 {
					writer.write_all(b",")?;
				}
				writer.write_all(view)?;
			}
		}
		writer.write_all(&shell[at + MARK.len() - 1..])?;
		Ok(())
	})
}

#[cfg(test)]
mod tests {
	use glam::{Affine3A, Vec3};
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{Enum, NumberSequence, NumberSequenceKeypoint, Ref};

	use super::*;
	use crate::scene::build::{ModelBuilder, PartSpec};

	const WOOD: u32 = 512;

	fn analyze(model: ModelBuilder) -> (Analysis, Scene) {
		analyze_document(model.into_document())
	}

	fn analyze_document(document: Document) -> (Analysis, Scene) {
		analyze_under(document, 4)
	}

	/// [`analyze`] with the lighting of `technology`: 4 Future, 5 Unified.
	fn analyze_under(document: Document, technology: u32) -> (Analysis, Scene) {
		let scene = crate::scene::extract::extract(&document);
		let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&state) });
		(Analysis::new(&scene, &document, &assets, &CostOptions { technology: Some(technology), ..Default::default() }), scene)
	}

	/// The view from 80 studs south and 60 up, looking at the origin.
	fn view(analysis: &Analysis) -> ViewCost {
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0, 60.0, 80.0], target: [0.0, 0.0, 0.0], fov: 70.0 }.place(None, 1644, 1116);
		analysis.view("test", &camera, 1644.0 / 1116.0, &CostOptions::default())
	}

	fn opaque(view: &ViewCost) -> Count {
		view.passes.get(&Pass::Opaque).copied().unwrap_or_default()
	}

	/// Rasterizing only the occluders that may write the pixels boxes are tested by answers each of those boxes as
	/// rasterizing all of them does: random blocks, cameras and boxes.
	#[test]
	fn occluders_for_the_tested_boxes_hide_what_all_of_them_hide() {
		let mut seed = 0x9e37_79b9_7f4a_7c15u64;
		let mut random = move || {
			seed ^= seed << 13;
			seed ^= seed >> 7;
			seed ^= seed << 17;
			(seed >> 40) as f32 / (1u64 << 24) as f32
		};
		let (mut compared, mut hidden, mut skipped) = (0, 0, 0);
		for _ in 0..160 {
			let eye = [random() * 80.0 - 40.0, random() * 30.0 + 2.0, random() * 80.0 - 40.0];
			let target = [random() * 20.0 - 10.0, random() * 5.0, random() * 20.0 - 10.0];
			let camera = crate::render::camera::CameraSpec::LookAt { eye, target, fov: 40.0 + random() * 50.0 }.place(None, 1920, 1080);
			let aspect = 1920.0 / 1080.0;
			let blocks: Vec<(Affine3A, Vec3)> = (0..40)
				.map(|_| {
					let rotation = glam::Quat::from_euler(glam::EulerRot::XYZ, random() * 6.3, random() * 6.3, random() * 6.3);
					let place = Vec3::new(random() * 60.0 - 30.0, random() * 10.0, random() * 60.0 - 30.0);
					(Affine3A::from_rotation_translation(rotation, place), Vec3::new(random() * 12.0 + 0.2, random() * 12.0 + 0.2, random() * 12.0 + 0.2))
				})
				.collect();
			let occluder = |(cframe, size): &(Affine3A, Vec3)| Occluder { part: None, block: None, bounds: cull::world_box(cframe, *size), cframe: *cframe, inv_cframe: cframe.inverse(), size: *size, shape: cull::Shape::block(cframe, *size), positions: None, detail: None, path: String::new(), mesh: None };
			let all: Vec<Occluder> = blocks.iter().map(occluder).collect();
			let paired: Vec<(Occluder, (Vec3, Vec3))> = blocks.iter().map(occluder).map(|occluder| {
				let shape = triangles_box(&occluder);
				(occluder, shape)
			}).collect();
			let boxes: Vec<(Vec3, Vec3)> = (0..1 + (random() * 12.0) as usize)
				.map(|_| {
					let centre = Vec3::new(random() * 70.0 - 35.0, random() * 12.0, random() * 70.0 - 35.0);
					let half = Vec3::splat(random() * 2.0 + 0.1);
					(centre - half, centre + half)
				})
				.collect();
			let whole = occluding(&all, &camera, aspect);
			let refs: Vec<&(Occluder, (Vec3, Vec3))> = paired.iter().collect();
			let (within, rasterized) = occluding_for(&refs, &camera, aspect, &boxes);
			let ranked = ranked_occluders(&all, &cull::Culler::new(&camera, aspect), &camera, |_, _, _| {}).len();
			skipped += ranked - rasterized;
			for bounds in &boxes {
				assert_eq!(whole.visible(*bounds), within.visible(*bounds), "{bounds:?} from {eye:?} to {target:?}");
				compared += 1;
				hidden += usize::from(!whole.visible(*bounds));
			}
		}
		// (the comparison means something: boxes hidden, occluders left out)
		assert!(compared > 100 && hidden > 10 && skipped > 100, "{compared} boxes, {hidden} hidden, {skipped} occluders left out");
	}

	fn grid(model: &mut ModelBuilder, count: usize, spec: impl Fn(usize) -> PartSpec) -> Vec<Ref> {
		(0..count)
			.map(|index| {
				let position = Vec3::new((index % 10) as f32 * 6.0 - 27.0, 2.0, (index / 10) as f32 * 6.0 - 27.0);
				model.part(&PartSpec { cframe: Affine3A::from_translation(position), ..spec(index) })
			})
			.collect()
	}

	// Studio 0.751.0.7511587, Future, 1280x720. Counts above the empty scene at both levels.
	#[test]
	fn mapless_surface_modes_and_default_plastic_variants_batch_as_on_the_client() {
		let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&state) });
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [64.0, 40032.0, 116.0], target: [64.0, 40032.0, 94.0], fov: 70.0 }.place(None, 1280, 720);
		let check = |model: ModelBuilder, draws| {
			let document = model.into_document();
			let scene = crate::scene::extract::extract(&document);
			for quality in [5, 21] {
				let options = CostOptions { technology: Some(4), quality: Some(quality), ..Default::default() };
				let analysis = Analysis::new(&scene, &document, &assets, &options);
				assert_eq!(opaque(&analysis.view("pair", &camera, 1280.0 / 720.0, &options)), Count { draws, triangles: 24 });
			}
		};
		let spec = |x| PartSpec { material: PLASTIC, size: Vec3::splat(3.0), cframe: Affine3A::from_translation(Vec3::new(x, 40032.0, 94.0)), ..Default::default() };
		for (a, b, draws) in [(0, 0, 1), (1, 1, 1), (0, 1, 2), (1, 0, 2)] {
			let mut model = ModelBuilder::new("Surface");
			for (x, mode) in [(61.0, a), (67.0, b)] {
				let part = model.part(&PartSpec { class: "MeshPart", ..spec(x) });
				model.child(part, InstanceBuilder::new("SurfaceAppearance").with_property("AlphaMode", Enum::from_u32(mode)));
			}
			check(model, draws);
		}
		for (a, b, draws) in [("A", "A", 1), ("A", "B", 1), ("B", "A", 1), ("A", "", 2), ("Missing", "", 1)] {
			let mut model = ModelBuilder::new("Variants");
			let service = model.child(model.model, InstanceBuilder::new("MaterialService"));
			for name in ["A", "B"] {
				model.child(service, InstanceBuilder::new("MaterialVariant").with_name(name).with_property("BaseMaterial", Enum::from_u32(PLASTIC)));
			}
			for (x, name) in [(61.0, a), (67.0, b)] {
				let part = model.part(&spec(x));
				model.set(part, "MaterialVariant", name);
			}
			check(model, draws);
		}
	}

	#[test]
	fn copies_batch_whatever_their_colour_size_and_transparency_but_not_their_material() {
		let mut model = ModelBuilder::new("Blocks");
		grid(&mut model, 100, |index| PartSpec { size: Vec3::splat(1.0 + (index % 4) as f32), color: [index as u8, 50, 200], material: PLASTIC, ..Default::default() });
		let (analysis, _) = analyze(model);
		assert_eq!(opaque(&view(&analysis)), Count { draws: 1, triangles: 1200 });

		let mut model = ModelBuilder::new("Materials");
		grid(&mut model, 100, |index| PartSpec { material: if index % 2 == 0 { PLASTIC } else { WOOD }, size: Vec3::splat(3.0), ..Default::default() });
		assert_eq!(opaque(&view(&analyze(model).0)).draws, 2);

		// transparent copies are a batch of their own, however transparent
		let mut model = ModelBuilder::new("Transparent");
		grid(&mut model, 100, |index| PartSpec { transparency: if index % 2 == 0 { 0.0 } else { 0.1 + (index % 9) as f32 / 10.0 }, size: Vec3::splat(3.0), ..Default::default() });
		let view = view(&analyze(model).0);
		assert_eq!(opaque(&view).draws, 2);
		assert_eq!(view.visible.transparent_parts, 50);
	}

	#[test]
	fn shapes_are_batches_of_their_own() {
		let mut model = ModelBuilder::new("Shapes");
		grid(&mut model, 40, |index| PartSpec { shape: Some([1, 0, 2, 1][index % 4]), size: Vec3::splat(3.0), ..Default::default() });
		model.part(&PartSpec { class: "WedgePart", size: Vec3::splat(3.0), ..Default::default() });
		// Block, Ball, Cylinder, Wedge
		assert_eq!(opaque(&view(&analyze(model).0)), Count { draws: 4, triangles: 20 * 12 + 10 * 432 + 10 * 96 + 10 });
	}

	#[test]
	fn decals_on_balls_cylinders_and_heads_draw_their_shape() {
		// Studio 0.751 Scene Analysis, one Decal at a time: a block's face 2 triangles, a ball's one of its six
		// patches, a cylinder's end cap 24 and its side 12, a Head SpecialMesh's its whole mesh, even on an
		// invisible head.
		let count = |shape: Option<u32>, head: bool, transparency: f32, face: Option<u32>| {
			let mut model = ModelBuilder::new("Decal");
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, 0.0)), size: Vec3::splat(4.0), shape, transparency, ..Default::default() });
			if head {
				model.child(part, InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(mesh_type::HEAD)));
			}
			if let Some(face) = face {
				model.child(part, InstanceBuilder::new("Decal").with_property("Texture", "rbxasset://textures/face.png").with_property("Face", Enum::from_u32(face)));
			}
			opaque(&view(&analyze(model).0))
		};
		// (PartType: 0 ball, 1 block, 2 cylinder; NormalId: 1 top, 3 left, 5 front)
		for (shape, head, face, triangles) in [(Some(1), false, 5, 2), (Some(0), false, 5, 72), (Some(2), false, 3, 24), (Some(2), false, 1, 12), (None, true, 5, 846)] {
			let (bare, faced) = (count(shape, head, 0.0, None), count(shape, head, 0.0, Some(face)));
			assert_eq!((faced.draws - bare.draws, faced.triangles - bare.triangles), (1, triangles), "shape {shape:?} head {head} face {face}");
		}
		assert_eq!(count(None, true, 1.0, Some(5)), Count { draws: 1, triangles: 846 });
	}

	#[test]
	fn decals_batch_by_texture_and_face() {
		let mut model = ModelBuilder::new("Decals");
		let parts = grid(&mut model, 20, |_| PartSpec { size: Vec3::splat(3.0), ..Default::default() });
		for (index, part) in parts.iter().enumerate() {
			let face = if index % 2 == 0 { 1 } else { 5 };
			model.child(*part, InstanceBuilder::new("Decal").with_property("Texture", "rbxasset://textures/face.png").with_property("Face", Enum::from_u32(face)));
		}
		let view = view(&analyze(model).0);
		// the blocks, then the decals on their top and front faces
		assert_eq!(opaque(&view).draws, 3);
		assert!(view.opportunities.iter().any(|opportunity| opportunity.kind == "decalFaces" && opportunity.saves.draws == 1));
	}

	fn saved(view: &ViewCost, kind: &str) -> Vec<u64> {
		view.opportunities.iter().filter(|opportunity| opportunity.kind == kind).map(|opportunity| opportunity.saves.draws).collect()
	}

	/// One image on one face of parts of several shapes is a batch each, which no other face would save.
	#[test]
	fn a_decal_on_one_face_of_unlike_parts_is_on_no_several_faces() {
		let mut model = ModelBuilder::new("Decals");
		for part in grid(&mut model, 20, |index| PartSpec { size: Vec3::splat(3.0), class: if index % 2 == 0 { "Part" } else { "WedgePart" }, smooth: true, ..Default::default() }) {
			model.child(part, InstanceBuilder::new("Decal").with_property("Texture", "rbxasset://textures/face.png").with_property("Face", Enum::from_u32(1)));
		}
		let view = view(&analyze(model).0);
		assert_eq!(view.batches.iter().filter(|batch| batch.kind == Kind::Decal).count(), 2);
		assert_eq!(saved(&view, "decalFaces"), [0u64; 0]);
	}

	/// See-through parts save the draws that others between them part, not those each takes by itself: a Glass part's two under Unified.
	#[test]
	fn see_through_parts_save_only_the_draws_others_between_them_part() {
		let row = |materials: &[u32]| {
			let mut model = ModelBuilder::new("Panes");
			for (index, &material) in materials.iter().enumerate() {
				model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, index as f32 * 8.0 - 12.0)), size: Vec3::new(6.0, 6.0, 0.5), material, transparency: 0.5, ..Default::default() });
			}
			view(&analyze_under(model.into_document(), 5).0)
		};
		let pane = row(&[GLASS]);
		assert_eq!(pane.batches.iter().filter(|batch| batch.sorted).map(|batch| batch.draws).collect::<Vec<_>>(), [2], "a pane's draws");
		assert_eq!(saved(&pane, "sorted"), [0u64; 0], "a pane alone");
		assert_eq!(saved(&row(&[SMOOTH_PLASTIC, SMOOTH_PLASTIC, SMOOTH_PLASTIC]), "sorted"), [0u64; 0], "neighbours share a draw");
		assert_eq!(saved(&row(&[SMOOTH_PLASTIC, WOOD, SMOOTH_PLASTIC]), "sorted"), [1], "the wooden one parts the others");
	}

	/// Copies on both sides of a distance band draw apart at one level of detail: nothing for "levelsOfDetail".
	#[test]
	fn a_distance_band_is_no_level_of_detail() {
		let mut model = ModelBuilder::new("Far");
		for z in [0.0, -900.0] {
			model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, z)), size: Vec3::splat(40.0), ..Default::default() });
		}
		let view = view(&analyze(model).0);
		assert_eq!(view.batches.iter().filter(|batch| batch.kind == Kind::Part).count(), 2);
		assert_eq!(saved(&view, "levelsOfDetail"), [0u64; 0]);
	}

	#[test]
	fn same_named_characters_keep_their_own_batches() {
		let mut model = ModelBuilder::new("World");
		for x in [-5.0, 5.0] {
			let rig = model.child(model.model, InstanceBuilder::new("Model").with_name("Rig"));
			model.child(rig, InstanceBuilder::new("Humanoid"));
			for y in [-2.0, 2.0] {
				let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(x, y, -40.0)), size: Vec3::splat(2.0), ..Default::default() });
				model.dom.transfer_within(part, rig);
			}
		}
		let (analysis, _) = analyze(model);
		let view = view_north(&analysis);
		let parts: Vec<_> = view.batches.iter().filter(|batch| batch.kind == Kind::Part).collect();
		assert_eq!(parts.len(), 2);
		assert!(parts.iter().all(|batch| batch.instances == 2 && batch.draws == 1));
	}

	/// The two draws a character adds to post-processing are Unified's alone, and so is what leaving it out saves of them.
	#[test]
	fn a_characters_post_process_draws_are_saved_under_unified_alone() {
		let mut model = ModelBuilder::new("World");
		let character = model.child(model.model, InstanceBuilder::new("Model").with_name("Npc"));
		model.child(character, InstanceBuilder::new("Humanoid"));
		for index in 0..3 {
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(index as f32 * 6.0, 2.0, 0.0)), size: Vec3::splat(3.0), ..Default::default() });
			model.dom.transfer_within(part, character);
		}
		let (mut analysis, _) = analyze(model);
		let mut under = |technology: u32| {
			analysis.technology = technology;
			let view = view(&analysis);
			(view.passes.get(&Pass::GenericPostProcess).map_or(0, |count| count.draws), view.opportunities.iter().find(|opportunity| opportunity.kind == "characters").unwrap().title.clone())
		};
		let ((future, without), (unified, with)) = (under(4), under(5));
		assert_eq!((future, unified), (0, 2));
		let drawn = |title: &str| title.split("apart: ").nth(1).unwrap().split(' ').next().unwrap().parse::<u64>().unwrap();
		assert_eq!(drawn(&with), drawn(&without) + 2);
	}

	/// An orthographic camera's eye is far behind where it stands, and what goes by the distance counts from where it stands: the parts,
	/// the beams' segments and the sky are those a perspective camera at the same place has in view.
	#[test]
	fn an_orthographic_view_counts_from_where_its_camera_stands() {
		let mut model = ModelBuilder::new("Ortho");
		let parts = grid(&mut model, 20, |_| PartSpec { size: Vec3::splat(3.0), ..Default::default() });
		let ends = [-3.0, 3.0].map(|x| model.child(parts[0], InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(x, 6.0, 0.0))))));
		model.child(parts[0], InstanceBuilder::new("Beam").with_property("Attachment0", ends[0]).with_property("Attachment1", ends[1]).with_property("Segments", 40i32));
		let (analysis, _) = analyze(model);
		let straight = crate::render::camera::CameraSpec::LookAt { eye: [0.0, 5.0, 80.0], target: [0.0, 5.0, 0.0], fov: 70.0 }.place(None, 1644, 1116);
		let flat = Camera::orthographic(straight.world, 120.0);
		let [straight, flat] = [straight, flat].map(|camera| analysis.view("test", &camera, 1644.0 / 1116.0, &CostOptions::default()));
		let beam = |view: &ViewCost| view.batches.iter().find(|batch| batch.kind == Kind::Beam).map(|batch| batch.triangles);
		assert!(straight.visible.parts > 0 && beam(&straight).is_some());
		assert_eq!((flat.visible.parts, beam(&flat)), (20, beam(&straight)));
		assert!(flat.passes.get(&Pass::Sky).is_some_and(|sky| sky.draws > 0), "{:?}", flat.passes);
	}

	/// A MaterialVariant whose image cuts holes hides nothing, as a SurfaceAppearance's.
	#[test]
	fn a_wall_with_a_cut_out_material_variant_hides_nothing() {
		let hidden = |alpha_mode: u32| {
			let mut model = ModelBuilder::new("Wall");
			grid(&mut model, 20, |_| PartSpec { size: Vec3::splat(2.0), ..Default::default() });
			let wall = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 30.0, 45.0)), size: Vec3::new(400.0, 200.0, 4.0), material: SMOOTH_PLASTIC, ..Default::default() });
			model.set(wall, "MaterialVariant", "Holes");
			let service = model.child(model.model, InstanceBuilder::new("MaterialService"));
			let variant = InstanceBuilder::new("MaterialVariant").with_name("Holes").with_property("BaseMaterial", Enum::from_u32(SMOOTH_PLASTIC));
			model.child(service, variant.with_property("ColorMap", "rbxasset://textures/face.png").with_property("AlphaMode", Enum::from_u32(alpha_mode)));
			let (analysis, scene) = analyze(model);
			assert!(scene.materials.variant(SMOOTH_PLASTIC, "Holes").is_some());
			view(&analysis).occlusion.hidden
		};
		assert_eq!((hidden(0), hidden(ALPHA_TRANSPARENCY)), (20, 0));
	}

	/// An adornment's pieces are drawn over the world's culling: none is an occluder, for effects either.
	#[test]
	fn an_adornments_piece_occludes_nothing() {
		let mut model = ModelBuilder::new("Box");
		model.part(&PartSpec { size: Vec3::splat(20.0), ..Default::default() });
		let mut part = (*analyze(model).1.parts[0]).clone();
		let meshes = Meshes { stats: HashMap::new(), missing: Vec::new(), absent: Default::default() };
		assert!(in_draw::part_occluder(&part, &meshes).is_some());
		part.class = "BoxHandleAdornment".into();
		assert!(in_draw::part_occluder(&part, &meshes).is_none());
	}

	#[test]
	fn forcefield_draws_each_part_twice() {
		let mut model = ModelBuilder::new("ForceField");
		for index in 0..4 {
			model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, index as f32 * 6.0)), size: Vec3::splat(3.0), material: FORCEFIELD, ..Default::default() });
		}
		// four depths from this camera: a pair of draws each
		assert_eq!(opaque(&view(&analyze(model).0)).draws, 8);
	}

	/// A character's classic Head counts as it is drawn (render::classic_head_material): a see-through one as SmoothPlastic in every
	/// Material, with no second draw for Glass or ForceField, and an opaque one of Neon or Glass as a plain lit one.
	#[test]
	fn a_characters_classic_head_counts_as_it_is_drawn() {
		let head = |material: u32, transparency: f32| {
			let mut model = ModelBuilder::new("World");
			let character = model.child(model.model, InstanceBuilder::new("Model").with_name("Npc"));
			model.child(character, InstanceBuilder::new("Humanoid"));
			let part = model.part(&PartSpec { name: "Head".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, 0.0)), size: Vec3::splat(3.0), material, transparency, ..Default::default() });
			model.child(part, InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(mesh_type::HEAD)));
			model.dom.transfer_within(part, character);
			let (analysis, scene) = analyze(model);
			let part = scene.parts.iter().find(|part| part.path.ends_with("Head")).unwrap();
			(format!("{:?}", view(&analysis).passes), super::pixels::shading_weight(part))
		};
		for transparency in [0.0, 0.5] {
			let smooth = head(SMOOTH_PLASTIC, transparency);
			for material in [GLASS, 288, 512] {
				assert_eq!(head(material, transparency), smooth, "material {material} at {transparency}");
			}
		}
		assert_eq!(head(FORCEFIELD, 0.5), head(SMOOTH_PLASTIC, 0.5));
		assert_ne!(head(FORCEFIELD, 0.0), head(SMOOTH_PLASTIC, 0.0), "an opaque one shows its own");
	}

	#[test]
	fn beams_draw_alone_even_when_they_show_nothing() {
		let mut model = ModelBuilder::new("Beams");
		let parts = grid(&mut model, 4, |_| PartSpec { transparency: 1.0, size: Vec3::ONE, ..Default::default() });
		for (index, part) in parts.iter().enumerate() {
			let a = model.child(*part, InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(-3.0, 0.0, 0.0)))));
			let b = model.child(*part, InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(3.0, 2.0, 0.0)))));
			let mut beam = InstanceBuilder::new("Beam").with_property("Attachment0", a).with_property("Attachment1", b).with_property("Segments", 10i32);
			if index == 0 {
				beam = beam.with_property("Transparency", NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 1.0, 0.0), NumberSequenceKeypoint::new(1.0, 1.0, 0.0)] });
			}
			model.child(*part, beam);
		}
		let view = view(&analyze(model).0);
		assert_eq!(view.passes.get(&Pass::Transparent).copied().unwrap_or_default(), Count { draws: 4, triangles: 80 });
		assert_eq!(view.visible.invisible_beams, 1);
		// the invisible parts holding them draw nothing
		assert_eq!(opaque(&view).draws, 0);
	}

	#[test]
	fn a_humanoid_model_draws_apart_from_the_world() {
		let mut model = ModelBuilder::new("World");
		grid(&mut model, 10, |_| PartSpec { size: Vec3::splat(3.0), ..Default::default() });
		let character = model.child(model.model, InstanceBuilder::new("Model").with_name("Npc"));
		model.child(character, InstanceBuilder::new("Humanoid"));
		for index in 0..10 {
			let spec = PartSpec { cframe: Affine3A::from_translation(Vec3::new(index as f32 * 6.0 - 27.0, 2.0, 30.0)), size: Vec3::splat(3.0), ..Default::default() };
			let part = model.part(&spec);
			model.dom.transfer_within(part, character);
		}
		let (analysis, _) = analyze(model);
		let view = view(&analysis);
		// the world's blocks, and the character's (the same blocks, its own cluster)
		assert_eq!(opaque(&view).draws, 2);
		assert_eq!(view.visible.characters, 1);
	}

	/// A character of Parts in a client's 0.751 (its settled counts, one character at a time): the body and what it wears draw as one.
	#[test]
	fn a_humanoids_body_and_what_it_wears_draw_as_one() {
		const PLAIN: (u32, f32) = (PLASTIC, 0.0);
		let limbs = |looks: [(u32, f32); 5]| {
			let named = [("Torso", [2.0, 2.0, 1.0], [0.0, 0.0, 0.0]), ("Left Arm", [1.0, 2.0, 1.0], [-1.5, 0.0, 0.0]), ("Right Arm", [1.0, 2.0, 1.0], [1.5, 0.0, 0.0]), ("Left Leg", [1.0, 2.0, 1.0], [-0.5, -2.0, 0.0]), ("Right Leg", [1.0, 2.0, 1.0], [0.5, -2.0, 0.0])];
			named.into_iter().zip(looks).map(|((name, size, at), look)| piece(name, size, at, look)).collect::<Vec<_>>()
		};
		fn piece(name: &str, size: [f32; 3], at: [f32; 3], (material, reflectance): (u32, f32)) -> InstanceBuilder {
			let at = crate::scene::build::cframe(Affine3A::from_translation(Vec3::from(at)));
			let size = rbx_dom_weak::types::Vector3::new(size[0], size[1], size[2]);
			InstanceBuilder::new("Part").with_name(name).with_property("Size", size).with_property("CFrame", at).with_property("Material", rbx_dom_weak::types::Enum::from_u32(material)).with_property("Reflectance", reflectance)
		}
		let special = |kind: u32, mesh: &str, texture: &str| {
			let mesh = |builder: InstanceBuilder| if mesh.is_empty() { builder } else { builder.with_property("MeshId", rbx_dom_weak::types::ContentId::from(mesh)) };
			let builder = mesh(InstanceBuilder::new("SpecialMesh").with_property("MeshType", rbx_dom_weak::types::Enum::from_u32(kind)));
			if texture.is_empty() { builder } else { builder.with_property("TextureId", rbx_dom_weak::types::ContentId::from(texture)) }
		};
		let head = |look| piece("Head", [2.0, 1.0, 1.0], [0.0, 1.5, 0.0], look).with_child(special(mesh_type::HEAD, "", ""));
		let handle = |number: u32, look| piece("Handle", [1.0; 3], [0.0, 1.6, 0.0], look).with_child(special(mesh_type::FILE_MESH, &format!("rbxassetid://{number}1"), &format!("rbxassetid://{number}2")));
		let worn = |number: u32, look| InstanceBuilder::new("Accessory").with_child(handle(number, look));
		let plain = || limbs([PLAIN; 5]);
		let with = |mut parts: Vec<InstanceBuilder>, more: Vec<InstanceBuilder>| {
			parts.extend(more);
			parts
		};
		let wood = (512, 0.0);
		let smooth = (SMOOTH_PLASTIC, 0.0);
		let block = |look| piece("Head", [2.0, 1.0, 1.0], [0.0, 1.5, 0.0], look);
		let file = |look, texture: &str| block(look).with_child(special(mesh_type::FILE_MESH, "rbxassetid://31", texture));
		let decal = |face: u32| InstanceBuilder::new("Decal").with_property("Texture", rbx_dom_weak::types::ContentId::from("rbxassetid://9")).with_property("Face", rbx_dom_weak::types::Enum::from_u32(face));
		let pictured = |limb: usize, faces: &[u32]| {
			let mut parts = plain();
			let part = std::mem::replace(&mut parts[limb], InstanceBuilder::new("Folder"));
			parts[limb] = part.with_children(faces.iter().map(|&face| decal(face)));
			parts
		};
		let rows: [(&str, Vec<InstanceBuilder>, u64); 25] = [
			("limbs and a head of Wood", with(plain(), vec![head(wood)]), 1),
			("limbs and a head that reflects", with(plain(), vec![head((PLASTIC, 0.5))]), 2),
			("limbs and a head of a file's mesh, Wood", with(plain(), vec![file(wood, "rbxassetid://32")]), 1),
			("limbs and a head of a file's mesh without a picture", with(plain(), vec![file(PLAIN, "")]), 1),
			("limbs and a head that is a block", with(plain(), vec![block(PLAIN)]), 2),
			("that with a face", with(plain(), vec![block(PLAIN).with_child(decal(5))]), 3),
			("a head with two faces", with(plain(), vec![head(PLAIN).with_children([decal(5), decal(5)])]), 1),
			("a Decal on an arm", pictured(1, &[5]), 2),
			("a Decal on two sides of the torso", pictured(0, &[5, 3]), 2),
			("a hat of ForceField", with(plain(), vec![worn(1, (FORCEFIELD, 0.0))]), 3),
			("limbs of Wood, a head and a hat", with(limbs([wood; 5]), vec![head(PLAIN), worn(1, PLAIN)]), 2),
			("limbs of Wood and a hat", with(limbs([wood; 5]), vec![worn(1, PLAIN)]), 2),
			("a hat and a head that is a block", vec![block(PLAIN), worn(1, PLAIN)], 2),
			("limbs", plain(), 1),
			("limbs and a head", with(plain(), vec![head(PLAIN)]), 1),
			("limbs of SmoothPlastic, a head of Plastic", with(limbs([smooth; 5]), vec![head(PLAIN)]), 1),
			("a hat and hair", with(plain(), vec![worn(1, PLAIN), worn(2, PLAIN)]), 1),
			("a hat of Wood", with(plain(), vec![worn(1, wood)]), 1),
			("a hat that reflects", with(plain(), vec![worn(1, (PLASTIC, 0.5))]), 1),
			("a hat in no Accessory", with(plain(), vec![handle(1, PLAIN)]), 2),
			("a hat and hair alone", vec![worn(1, PLAIN), worn(2, PLAIN)], 2),
			("limbs of Wood", limbs([wood; 5]), 1),
			("limbs of Wood, a head of Plastic", with(limbs([wood; 5]), vec![head(PLAIN)]), 2),
			("limbs of Plastic and Wood", limbs([wood, PLAIN, wood, PLAIN, PLAIN]), 2),
			("limbs, some of which reflect", limbs([(PLASTIC, 0.5), PLAIN, (PLASTIC, 0.5), PLAIN, PLAIN]), 2),
		];
		for (name, parts, draws) in rows {
			let mut model = ModelBuilder::new("World");
			let rig = InstanceBuilder::new("Model").with_name("Rig").with_child(InstanceBuilder::new("Humanoid")).with_children(parts);
			model.child(model.model, rig);
			assert_eq!(opaque(&view(&analyze(model).0)).draws, draws, "{name}");
		}
	}

	/// The view a client's of 1920 x 1080 has from the origin along -Z.
	fn view_north(analysis: &Analysis) -> ViewCost {
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov: 70.0 }.place(None, 1920, 1080);
		analysis.view("north", &camera, 1920.0 / 1080.0, &CostOptions::default())
	}

	/// A rig of blocks 40 studs away behind a wall at 10, moved to the right, as client 0.751 drew it: a character comes out from
	/// behind the wall as a whole, the same blocks without a Humanoid one by one.
	#[test]
	fn a_character_behind_a_wall_hides_and_shows_as_a_whole() {
		let pieces = [(Vec3::new(2.0, 2.0, 1.0), Vec3::ZERO), (Vec3::ONE, Vec3::new(0.0, 1.5, 0.0)), (Vec3::new(1.0, 2.0, 1.0), Vec3::new(-1.5, 0.0, 0.0)), (Vec3::new(1.0, 2.0, 1.0), Vec3::new(1.5, 0.0, 0.0)), (Vec3::new(1.0, 2.0, 1.0), Vec3::new(-0.5, -2.0, 0.0)), (Vec3::new(1.0, 2.0, 1.0), Vec3::new(0.5, -2.0, 0.0))];
		for (humanoid, right, drawn) in [(true, 13.5, 0), (true, 14.0, 6), (false, 13.5, 0), (false, 14.0, 1), (false, 15.0, 3), (false, 17.0, 6)] {
			let mut model = ModelBuilder::new("World");
			model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -10.0)), size: Vec3::new(8.0, 10.0, 0.2), ..Default::default() });
			let rig = model.child(model.model, InstanceBuilder::new("Model").with_name("Rig"));
			if humanoid {
				model.child(rig, InstanceBuilder::new("Humanoid"));
			}
			for (size, at) in pieces {
				let part = model.part(&PartSpec { cframe: Affine3A::from_translation(at + Vec3::new(right, 0.0, -40.0)), size, ..Default::default() });
				model.dom.transfer_within(part, rig);
			}
			assert_eq!(opaque(&view_north(&analyze(model).0)).triangles, 12 + 12 * drawn, "humanoid {humanoid}, {right} studs to the right");
		}
	}

	/// Bars behind a wall, as client 0.751 draws them: hidden by their own box, not the one around them in the world. The first
	/// passes the wall's edge by that one alone. The second lies beside the view, 65 pixels past its right side, and is still in it by
	/// that one: farther out than the border's cells reach, nothing can hide it.
	#[test]
	fn a_turned_part_is_hidden_by_its_own_box() {
		let bar = |place: Vec3, turn: f32, length: f32| (Affine3A::from_rotation_translation(glam::Quat::from_rotation_y(turn.to_radians()), place), Vec3::new(length, 1.0, 1.0));
		for (wide, (cframe, size), drawn) in [
			(9.0, bar(Vec3::new(15.0, 0.0, -40.0), 63.43, 22.36), 0),
			(6.0, bar(Vec3::new(15.0, 0.0, -40.0), 63.43, 22.36), 12),
			(40.0, bar(Vec3::new(0.0, 0.0, -40.0), 38.77, 30.0), 0),
			(40.0, bar(Vec3::new(51.67, 0.0, -37.66), 38.77, 30.0), 12),
			(40.0, bar(Vec3::new(80.0, 0.0, -37.66), 38.77, 30.0), 0),
		] {
			let mut model = ModelBuilder::new("Wall");
			model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -10.0)), size: Vec3::new(wide, 20.0, 0.2), ..Default::default() });
			model.part(&PartSpec { cframe, size, ..Default::default() });
			assert_eq!(opaque(&view_north(&analyze(model).0)).triangles, 12 + drawn, "a wall {wide} wide, a bar at {}", cframe.translation);
		}
	}

	/// How far past the view's right edge the middle of a part 100 studs away still drew in client 0.751: by the box of the mesh its
	/// SpecialMesh draws, whatever its own Size.
	#[test]
	fn a_part_leaves_the_view_with_the_mesh_it_draws() {
		let edge = 35f32.to_radians().tan() * 1920.0 / 1080.0 * 100.0;
		for (kind, size, scale, offset, reach) in [
			(mesh_type::BRICK, 1.0, Vec3::new(20.0, 1.0, 1.0), Vec3::ZERO, 10.6),
			(mesh_type::BRICK, 20.0, Vec3::splat(0.1), Vec3::ZERO, 2.25),
			(mesh_type::SPHERE, 1.0, Vec3::splat(20.0), Vec3::ZERO, 22.47),
			(mesh_type::BRICK, 1.0, Vec3::new(20.0, 1.0, 1.0), Vec3::new(-30.0, 0.0, 0.0), 40.6),
		] {
			for (past, draws) in [(-0.2, 1), (0.2, 0)] {
				let mut model = ModelBuilder::new("Mesh");
				let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(edge + reach + past, 0.0, -100.0)), size: Vec3::splat(size), ..Default::default() });
				let mesh = InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(kind));
				let vector = |v: Vec3| rbx_dom_weak::types::Vector3::new(v.x, v.y, v.z);
				model.child(part, mesh.with_property("Scale", vector(scale)).with_property("Offset", vector(offset)));
				assert_eq!(opaque(&view_north(&analyze(model).0)).draws, draws, "mesh type {kind} of {scale} at {offset}, {past:+} from {reach} past the edge");
			}
		}
	}

	#[test]
	fn a_humanoid_model_fills_a_cluster_per_72_parts() {
		for (parts, draws) in [(72, 1), (73, 2), (145, 3)] {
			let mut model = ModelBuilder::new("World");
			let character = model.child(model.model, InstanceBuilder::new("Model").with_name("Npc"));
			model.child(character, InstanceBuilder::new("Humanoid"));
			for index in 0..parts {
				let position = Vec3::new((index % 15) as f32 * 2.0 - 14.0, 2.0, (index / 15) as f32 * 2.0 - 10.0);
				let part = model.part(&PartSpec { cframe: Affine3A::from_translation(position), size: Vec3::ONE, ..Default::default() });
				model.dom.transfer_within(part, character);
			}
			assert_eq!(opaque(&view(&analyze(model).0)).draws, draws, "{parts} parts");
		}
	}

	/// Client 0.751 at saved 3, render 5. Keep the last tile above the default bottom clip:
	/// a clipped tile must not consume the last slot, even on a downsampled phone view.
	#[test]
	fn a_clipped_phone_tile_leaves_room_for_the_last_visible_quad() {
		use rbx_dom_weak::types::{UDim, UDim2};
		let options = mobile_launch_options(3, 5, 3);
		let size = (960, 540);
		assert_eq!(agent::preset_of(&options, size).unwrap().gui_size(), [768.0, 432.0]);
		let tile = |x, y| InstanceBuilder::new("Frame")
			.with_property("BorderSizePixel", 0i32)
			.with_property("Position", UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y)))
			.with_property("Size", UDim2::new(UDim::new(0.0, 8), UDim::new(0.0, 8)));
		let shown = |last| {
			let mut tiles: Vec<_> = (0..2_500).map(|i| tile(10 * (i % 70), 10 * (i / 70))).collect();
			tiles.push(last);
			shown_with_options(tiles, size, &options)
		};
		assert_eq!(shown(tile(800, 10)), (1, 5_000));
		assert_eq!(shown(tile(760, 10)), (2, 5_002));
	}

	/// The live 80 equal streams at 12 studs held 4,832 particles. The saved slider
	/// must not select level 3's smaller room. A local light added no shadow work.
	#[test]
	fn the_phone_render_level_sets_stream_shares_and_both_shadow_gates() {
		let level = mobile_launch_options(3, 5, 3).quality();
		let phone = prices::Quality::of_scale(level, None, true);
		assert!(!phone.sun_shadows && !phone.per_pixel_lights);
		let desktop = prices::Quality::of_scale(21, None, false);
		assert!(desktop.sun_shadows && desktop.per_pixel_lights);
		for soft in [false, true] {
			for prioritize in [false, true] {
				let render = crate::quality::Quality::new(level, soft, prioritize);
				assert!(render.sun_shadows.is_none());
				assert_eq!(render.light_reach, [0.0; 2]);
			}
		}
		let streams = levels::Level::client(level).streams.unwrap();
		let budget = crate::quality::Quality::new(level, false, true).particle_budget;
		assert!((budget - 4_832.0).abs() <= 0.05 * 4_832.0);
		let kept = |n: usize| {
			let share = StreamShare::at(streams.at_camera(&vec![(100.0, 12.0); n]), 12.0);
			(n as f64 * 100.0 * StreamShare::for_rate(share, 100.0)).round() as u64
		};
		assert_eq!(kept(32), 3_200);
		assert!(kept(80).abs_diff(4_832) * 20 <= 4_832);
	}

	#[test]
	fn a_beams_box_reaches_half_its_curve_size() {
		// a beam 15 studs behind the camera: drawn once its box (world-aligned, so its corner reaches
		// 1.4 times as far along this view) comes past it
		for (curve, drawn) in [(18.0f32, 0), (24.0, 1)] {
			let mut model = ModelBuilder::new("Beam");
			let eye = Vec3::new(0.0, 60.0, 80.0);
			let behind = eye + eye.normalize() * 15.0;
			let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(behind), transparency: 1.0, size: Vec3::ONE, ..Default::default() });
			let a = model.child(holder, InstanceBuilder::new("Attachment"));
			let b = model.child(holder, InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::X))));
			let beam = InstanceBuilder::new("Beam").with_property("Attachment0", a).with_property("Attachment1", b).with_property("Width0", 0.0f32).with_property("Width1", 0.0f32).with_property("CurveSize0", curve).with_property("CurveSize1", -curve);
			model.child(holder, beam);
			let view = view(&analyze(model).0);
			assert_eq!(view.passes.get(&Pass::Transparent).copied().unwrap_or_default().draws, drawn, "CurveSize {curve}");
		}
	}

	/// Where a beam left the view, camera moved to its right, left and down at 200 studs from it: the far edge of its box on that
	/// side, past the view's (client 0.751, beam_bounds).
	#[test]
	fn a_beam_leaves_the_view_by_its_widest_width_or_curve() {
		let along = Vec3::new(20.0, 0.0, 0.0);
		let cases: [(&str, Vec3, [f32; 4], [f32; 3]); 9] = [
			("1 wide", along, [1.0, 1.0, 0.0, 0.0], [21.13, 1.09, 0.87]),
			("6 wide", along, [6.0, 6.0, 0.0, 0.0], [26.76, 6.72, 5.09]),
			("2 and 10 wide", along, [2.0, 10.0, 0.0, 0.0], [31.2, 11.23, 8.52]),
			("no width", along, [0.0; 4], [20.03, -0.02, 0.01]),
			("CurveSize0 8", along, [1.0, 1.0, 8.0, 0.0], [28.98, 9.01, 6.8]),
			("both CurveSizes -8", along, [1.0, 1.0, -8.0, -8.0], [21.13, 1.09, 0.87]),
			("both CurveSizes 20, 6 wide", along, [6.0, 6.0, 20.0, 20.0], [42.44, 22.48, 17.02]),
			("slanted, 6 wide", Vec3::new(20.0, 10.0, 0.0), [6.0, 6.0, 0.0, 0.0], [26.76, 6.72, 5.09]),
			("toward the eye, 6 wide", Vec3::new(0.0, 0.0, 20.0), [6.0, 6.0, 0.0, 0.0], [6.72, 6.72, 5.09]),
		];
		let (up, right) = (35f32.to_radians().tan(), 35f32.to_radians().tan() * 1920.0 / 1080.0);
		for (name, to, [width0, width1, curve0, curve1], edges) in cases {
			let mut model = ModelBuilder::new("Beam");
			let holder = model.part(&PartSpec { size: Vec3::splat(0.05), ..Default::default() });
			let a = model.child(holder, InstanceBuilder::new("Attachment"));
			let b = model.child(holder, InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(to))));
			let beam = InstanceBuilder::new("Beam").with_property("Attachment0", a).with_property("Attachment1", b);
			model.child(holder, beam.with_property("Width0", width0).with_property("Width1", width1).with_property("CurveSize0", curve0).with_property("CurveSize1", curve1));
			let (low, high) = beam_box(&crate::scene::extract::extract(&model.into_document()).beams[0]);
			// (the view widens with the depth of the box's far side)
			let found = [high.x - right * low.z, -low.x - right * low.z, -low.y - up * low.z];
			assert!(found.iter().zip(edges).all(|(found, edge)| (found - edge).abs() < 0.05), "{name}: {found:?}, the client's {edges:?}");
		}
	}

	/// Objects nested however deep in a GUI are counted.
	#[test]
	fn a_deep_guis_texture_runs_are_counted() {
		let full = rbx_dom_weak::types::UDim2::new(rbx_dom_weak::types::UDim::new(1.0, 0), rbx_dom_weak::types::UDim::new(1.0, 0));
		// (a draw ends with its buffer)
		for (class, levels, draws) in [("Frame", 50_000, vec![BUFFER / 4; 20]), ("CanvasGroup", 5_000, vec![1; 5_000])] {
			let mut model = ModelBuilder::new("Guis");
			let part = model.part(&PartSpec::default());
			let gui = model.child(part, InstanceBuilder::new("SurfaceGui"));
			let mut holder = gui;
			for _ in 0..levels {
				holder = model.child(holder, InstanceBuilder::new(class).with_property("BorderSizePixel", 0i32).with_property("Size", full));
			}
			let runs = gui_runs(&model.into_document(), gui, &Area::canvas([100.0, 100.0], &Pictures::default()));
			assert_eq!(runs.iter().map(|quads| quads.all).collect::<Vec<_>>(), draws, "{class}");
		}
	}

	#[test]
	fn a_hidden_adornment_suppresses_its_childs_draw() {
		for visible in [false, true] {
			let mut model = ModelBuilder::new("Handles");
			let target = model.part(&PartSpec { transparency: 1.0, ..Default::default() });
			let parent = model.child(model.model, InstanceBuilder::new("BoxHandleAdornment").with_property("Visible", visible));
			let child = model.child(parent, InstanceBuilder::new("BoxHandleAdornment"));
			model.set(child, "Adornee", target);
			let count = view(&analyze(model).0).passes.get(&Pass::Ui).copied().unwrap_or_default();
			assert_eq!(count, if visible { Count { draws: 1, triangles: 12 } } else { Count::default() });
		}
	}

	/// The UI pass of the BillboardGuis, SurfaceGuis and adornments under one part before the test camera.
	#[test]
	fn guis_draw_their_texture_runs() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let size = UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0));
		// (an object without a Size takes no room: at the canvas's corner nothing of it draws)
		let full = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
		let frame = || InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", full);
		let image = |uri: &str| InstanceBuilder::new("ImageLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", full).with_property("Image", rbx_dom_weak::types::ContentId::from(uri));
		let mut model = ModelBuilder::new("Guis");
		let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, 0.0)), size: Vec3::splat(4.0), transparency: 1.0, ..Default::default() });
		// ten frames: one draw of twenty triangles
		let gui = model.child(part, InstanceBuilder::new("BillboardGui").with_property("Size", size));
		for _ in 0..10 {
			model.child(gui, frame());
		}
		// a frame, then ten glyphs (a space has none): two
		let gui = model.child(part, InstanceBuilder::new("BillboardGui").with_property("Size", size));
		model.child(gui, frame());
		model.child(gui, InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", full).with_property("Text", "Hello World"));
		// three images of one picture in one draw, another after them in its own
		let gui = model.child(part, InstanceBuilder::new("BillboardGui").with_property("Size", size));
		for uri in ["rbxasset://textures/a.png", "rbxasset://textures/a.png", "rbxasset://textures/a.png", "rbxasset://textures/b.png"] {
			model.child(gui, image(uri));
		}
		// a SurfaceGui draws from its face's side only: Back (+Z) faces the camera, Front does not
		for face in [2, 5] {
			let gui = model.child(part, InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(face)));
			model.child(gui, frame());
		}
		model.child(part, InstanceBuilder::new("BoxHandleAdornment"));
		model.child(part, InstanceBuilder::new("SphereHandleAdornment"));
		let view = view(&analyze(model).0);
		assert_eq!(view.passes.get(&Pass::Ui).copied().unwrap_or_default(), Count { draws: 1 + 2 + 2 + 1 + 1 + 1, triangles: 20 + 22 + 8 + 2 + 12 + 324 });
		assert_eq!(view.visible.billboards, 3);
	}

	#[test]
	fn a_selection_box_uses_its_explicit_models_bounds() {
		for (filled, explicit, width) in [(true, true, 0.15f32), (false, true, 0.15), (true, false, 0.15), (true, true, 0.0)] {
			let mut model = ModelBuilder::new("Bounds");
			let group = model.child(model.model, InstanceBuilder::new("Model"));
			if filled {
				let part = model.part(&PartSpec { size: Vec3::splat(4.0), transparency: 1.0, ..Default::default() });
				model.dom.transfer_within(part, group);
			}
			let selection = model.child(group, InstanceBuilder::new("SelectionBox").with_property("LineThickness", width));
			if explicit {
				model.set(selection, "Adornee", group);
			}
			let count = view(&analyze(model).0).passes.get(&Pass::Ui).copied().unwrap_or_default();
			assert_eq!(count, if filled && explicit && width > 0.0 { Count { draws: 12, triangles: 144 } } else { Count::default() });
		}
	}

	/// An adornment in a ViewportFrame draws in the place's world, not in the frame (a client's, parity-inbox-154 "frames"), so it counts;
	/// the frame's parts and constraints don't.
	#[test]
	fn an_adornment_in_a_viewport_frame_counts_where_it_draws() {
		let mut model = ModelBuilder::new("Sign");
		let part = model.part(&PartSpec { size: Vec3::splat(4.0), transparency: 1.0, ..Default::default() });
		let gui = model.child(part, InstanceBuilder::new("BillboardGui"));
		let frame = model.child(gui, InstanceBuilder::new("ViewportFrame"));
		let held = model.part(&PartSpec { size: Vec3::splat(2.0), ..Default::default() });
		let ends = [-1.0f32, 1.0].map(|x| model.child(held, InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::X * x)))));
		model.child(held, InstanceBuilder::new("RodConstraint").with_property("Visible", true).with_property("Attachment0", rbx_dom_weak::types::Variant::Ref(ends[0])).with_property("Attachment1", rbx_dom_weak::types::Variant::Ref(ends[1])));
		let bounds = model.child(held, InstanceBuilder::new("SelectionBox"));
		model.set(bounds, "Adornee", held);
		model.dom.transfer_within(held, frame);
		let (analysis, scene) = analyze(model);
		let view = view(&analysis);
		assert!(!scene.parts.iter().any(|part| part.class == "RodConstraint"));
		assert_eq!((opaque(&view).draws, view.passes.get(&Pass::Ui).copied().unwrap_or_default()), (0, Count { draws: 12, triangles: 144 }));
	}

	#[test]
	fn gui_borders_strokes_and_canvas_groups_draw_as_studio_counts_them() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let size = UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0));
		// (an object without a Size takes no room: at the canvas's corner nothing of it draws)
		let full = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
		let label = |text: &str| InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", full).with_property("Text", text);
		let frame = || InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", full);
		let mut model = ModelBuilder::new("Guis");
		let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, 0.0)), size: Vec3::splat(4.0), transparency: 1.0, ..Default::default() });
		let billboard = |model: &mut ModelBuilder| model.child(part, InstanceBuilder::new("BillboardGui").with_property("Size", size));
		// a frame's default border: five quads
		let gui = billboard(&mut model);
		model.child(gui, InstanceBuilder::new("Frame").with_property("Size", full));
		// two labels, their glyphs in one draw, stroked text five quads a glyph
		let gui = billboard(&mut model);
		model.child(gui, label("ab"));
		model.child(gui, label("cd").with_property("TextStrokeTransparency", 0.0f32));
		// a UIStroke draws the glyphs again with their text, or round a frame, thin as this, four quads
		let gui = billboard(&mut model);
		let text = model.child(gui, label("ab"));
		model.child(text, InstanceBuilder::new("UIStroke"));
		let gui = billboard(&mut model);
		let outlined = model.child(gui, frame());
		model.child(outlined, InstanceBuilder::new("UIStroke"));
		// a CanvasGroup: its content, then one quad
		let gui = billboard(&mut model);
		let group = model.child(gui, InstanceBuilder::new("CanvasGroup").with_property("BorderSizePixel", 0i32).with_property("Size", full));
		model.child(group, frame());
		model.child(group, label("ab"));
		// a cylinder with an inner radius draws nothing
		model.child(part, InstanceBuilder::new("CylinderHandleAdornment").with_property("InnerRadius", 1.0f32));
		let view = view(&analyze(model).0);
		assert_eq!(view.passes.get(&Pass::Ui).copied().unwrap_or_default(), Count { draws: 1 + 1 + 1 + 2 + 3, triangles: 10 + 24 + 8 + 10 + 8 });
	}

	/// Client 0.751: a text of four glyphs in a SurfaceGui, its strokes and how faint each is.
	#[test]
	fn a_texts_stroke_in_the_world_draws_with_it_however_faint() {
		use rbx_dom_weak::types::{Enum, UDim, UDim2};
		let drawn = |text_transparency: f32, strokes: &[(f32, u32)]| {
			let mut model = ModelBuilder::new("Guis");
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, 0.0)), size: Vec3::splat(4.0), transparency: 1.0, ..Default::default() });
			let gui = model.child(part, InstanceBuilder::new("BillboardGui").with_property("Size", UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0))));
			let label = InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)));
			let text = model.child(gui, label.with_property("Text", "abcd").with_property("TextTransparency", text_transparency));
			for &(transparency, mode) in strokes {
				model.child(text, InstanceBuilder::new("UIStroke").with_property("Thickness", 2.0f32).with_property("Transparency", transparency).with_property("ApplyStrokeMode", Enum::from_u32(mode)));
			}
			let count = view(&analyze(model).0).passes.get(&Pass::Ui).copied().unwrap_or_default();
			(count.draws, count.triangles)
		};
		let (contextual, border) = (0, 1);
		assert_eq!(drawn(0.0, &[]), (1, 8));
		assert_eq!(drawn(0.0, &[(0.0, contextual)]), (1, 16));
		assert_eq!(drawn(0.0, &[(0.0, contextual), (0.0, contextual)]), (1, 16), "two strokes");
		assert_eq!(drawn(0.0, &[(1.0, contextual)]), (1, 16), "one that shows nothing");
		assert_eq!([drawn(1.0, &[]), drawn(1.0, &[(0.0, contextual)]), drawn(1.0, &[(1.0, contextual)])], [(0, 0), (1, 8), (1, 8)], "a text that shows nothing");
		assert_eq!(drawn(0.0, &[(0.0, border)]), (2, 24), "round the label");
	}

	/// Client 0.751, the same on a screen and in the world: words of five glyphs with a RichText `<stroke>`, with UIStrokes and with
	/// UIGradients, and frames with those.
	#[test]
	fn rich_strokes_and_gradients_draw_alike_on_a_screen_and_in_the_world() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let full = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
		let word = |text: &str| InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("RichText", true).with_property("Size", full).with_property("Text", text);
		let frame = || InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", full);
		let gradient = || InstanceBuilder::new("UIGradient");
		let stroke = || InstanceBuilder::new("UIStroke");
		let miter = || stroke().with_property("LineJoinMode", Enum::from_u32(2));
		let painted = || word("Hello").with_child(stroke().with_child(gradient()));
		let shown = |objects: &dyn Fn() -> Vec<InstanceBuilder>| {
			let count = |on_screen: bool| {
				let mut model = ModelBuilder::new("Guis");
				let pass = if on_screen {
					let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
					model.child(player_gui, InstanceBuilder::new("ScreenGui").with_children(objects()));
					Pass::Ui2d
				} else {
					let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, 0.0)), size: Vec3::splat(4.0), transparency: 1.0, ..Default::default() });
					model.child(part, InstanceBuilder::new("BillboardGui").with_property("Size", UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0))).with_children(objects()));
					Pass::Ui
				};
				let count = view(&analyze(model).0).passes.get(&pass).copied().unwrap_or_default();
				(count.draws, count.triangles)
			};
			assert_eq!(count(true), count(false), "on a screen and in the world");
			count(true)
		};
		assert_eq!(shown(&|| vec![word("Hello")]), (1, 10));
		assert_eq!(shown(&|| vec![word("<stroke thickness='2'>Hello</stroke>")]), (1, 20));
		assert_eq!(shown(&|| vec![word("Hel<stroke thickness='2'>lo</stroke>")]), (1, 14), "the glyphs in it alone");
		assert_eq!(shown(&|| vec![word("<stroke thickness='2'>Hello</stroke>").with_child(stroke())]), (1, 20), "with a UIStroke");
		assert_eq!(shown(&|| vec![frame(), frame().with_child(gradient()), frame()]), (3, 6));
		assert_eq!(shown(&|| vec![word("Hello").with_child(gradient()), word("Hello")]), (2, 20));
		// a stroke with a gradient draws before its text, whose glyphs join the next text's
		assert_eq!(shown(&|| vec![painted()]), (2, 20));
		assert_eq!(shown(&|| vec![painted(), painted()]), (4, 40));
		assert_eq!(shown(&|| vec![painted(), word("Hello")]), (2, 30));
		assert_eq!(shown(&|| vec![word("Hello"), painted()]), (3, 30));
		assert_eq!(shown(&|| vec![painted().with_child(gradient())]), (2, 20), "both with one");
		assert_eq!(shown(&|| vec![word("Hello").with_child(gradient()).with_child(stroke())]), (1, 20), "the text with one");
		assert_eq!(shown(&|| vec![word("Hello").with_child(stroke().with_child(gradient().with_property("Enabled", false)))]), (1, 20), "one that is off");
		assert_eq!(shown(&|| vec![frame().with_child(miter().with_child(gradient())), frame()]), (3, 12), "round a frame");
	}

	/// Client 0.751: texts of two letters in a BillboardGui and a SurfaceGui, small and large, outlined and not.
	#[test]
	fn large_letters_of_a_billboard_draw_apart_from_small_ones_and_from_their_outlines() {
		use rbx_dom_weak::types::{Font, FontStyle, FontWeight, UDim, UDim2};
		let pixels = |across: i32, down: i32| UDim2::new(UDim::new(0.0, across), UDim::new(0.0, down));
		let text = |size: f32| {
			let family = Font { family: "rbxasset://fonts/families/Montserrat.json".into(), weight: FontWeight::Regular, style: FontStyle::Normal, cached_face_id: None };
			let label = InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", pixels(600, 60)).with_property("Text", "Hx");
			label.with_property("TextSize", size).with_property("FontFace", family)
		};
		let outline = || InstanceBuilder::new("UIStroke").with_property("Thickness", 1.0f32);
		let outlined = |size: f32| text(size).with_child(outline());
		let scaled = |label: InstanceBuilder, scale: f32| label.with_child(InstanceBuilder::new("UIScale").with_property("Scale", scale));
		let drawn_in = |class: &str, texts: Vec<InstanceBuilder>| {
			let mut model = ModelBuilder::new("Guis");
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, 0.0)), size: Vec3::splat(24.0), transparency: 1.0, ..Default::default() });
			let gui = InstanceBuilder::new(class).with_children(texts);
			model.child(part, if class == "BillboardGui" { gui.with_property("Size", pixels(900, 500)).with_property("AlwaysOnTop", true) } else { gui.with_property("Face", rbx_dom_weak::types::Enum::from_u32(2)) });
			let count = view(&analyze(model).0).passes.get(&Pass::Ui).copied().unwrap_or_default();
			(count.draws, count.triangles)
		};
		let drawn = |texts: Vec<InstanceBuilder>| drawn_in("BillboardGui", texts);
		assert_eq!([33.0, 33.9, 34.0, 60.0].map(|size| drawn(vec![outlined(size)])), [(1, 8), (1, 8), (2, 8), (2, 8)], "by its size");
		assert_eq!([(22.0, 1.5), (23.0, 1.5), (35.0, 0.955), (36.0, 0.955)].map(|(size, scale)| drawn(vec![scaled(outlined(size), scale)]).0), [1, 2, 1, 2], "under a UIScale");
		let legacy = |size: f32| InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", pixels(600, 60)).with_property("Text", "Hx").with_property("TextSize", size).with_child(outline());
		assert_eq!([22.0, 23.0].map(|size| drawn(vec![legacy(size)]).0), [1, 2], "in the Legacy font");
		assert_eq!(drawn_in("SurfaceGui", vec![outlined(60.0)]), (1, 8), "in a SurfaceGui");
		assert_eq!(drawn(vec![text(20.0), text(60.0)]), (2, 8), "a small one and a large one");
		assert_eq!(drawn(vec![outlined(20.0), outlined(20.0)]), (1, 16), "two small ones, outlined");
		assert_eq!(drawn(vec![outlined(60.0), outlined(60.0)]), (4, 16), "two large ones, outlined");
		assert_eq!(drawn(vec![text(60.0), text(60.0), outlined(60.0)]), (3, 16), "three large ones, the last outlined");
		let hidden = |size: f32| outlined(size).with_property("TextTransparency", 1.0f32);
		assert_eq!(drawn(vec![hidden(60.0), hidden(60.0)]), (1, 8), "two outlines alone");
		assert_eq!(drawn(vec![hidden(60.0), text(60.0)]), (2, 8), "an outline alone and a text");
		assert_eq!(drawn(vec![text(60.0).with_property("TextStrokeTransparency", 0.0f32)]), (1, 20), "with a TextStrokeTransparency");
		let rich = |size: f32| text(size).with_property("RichText", true).with_property("Text", "<stroke color=\"#FF0000\" thickness=\"2\">Hx</stroke>");
		assert_eq!([20.0, 60.0].map(|size| drawn(vec![rich(size)])), [(1, 8), (2, 8)], "with a RichText stroke");
		let sized_word = |size: f32, value: &str| outlined(size).with_property("RichText", true).with_property("Text", value);
		let small = || sized_word(40.0, r#"<font size="20">Hx</font>"#);
		let large = || sized_word(20.0, r#"<font size="40">Hx</font>"#);
		assert_eq!(drawn(vec![small()]), (1, 8), "a small word in a large billboard label");
		assert_eq!(drawn(vec![large()]), (2, 8), "a large word in a small billboard label");
		assert_eq!(drawn_in("SurfaceGui", vec![large()]), (1, 8), "a surface has no large glyph page");
		let held = |size: f32, limit: &str, to: i32| outlined(size).with_child(InstanceBuilder::new("UITextSizeConstraint").with_property(limit, to));
		assert_eq!([drawn(vec![held(60.0, "MaxTextSize", 20)]), drawn(vec![held(20.0, "MinTextSize", 40)])], [(1, 8), (2, 8)], "held by a UITextSizeConstraint");
		let fitted = |high: i32, limit: i32| {
			let label = outlined(14.0).with_property("TextScaled", true).with_property("Size", pixels(600, high));
			drawn(vec![label.with_child(InstanceBuilder::new("UITextSizeConstraint").with_property("MaxTextSize", limit))]).0
		};
		assert_eq!([(20, 100), (30, 100), (31, 100), (60, 100), (60, 20)].map(|(high, limit)| fitted(high, limit)), [1, 1, 2, 2, 2], "with TextScaled");
		// (a damage number: its digits, the same outlined, and a word)
		let number = |scale: f32| drawn([text(90.0), outlined(90.0), outlined(36.0)].map(|text| scaled(text, scale)).into()).0;
		assert_eq!([1.0, 0.955, 0.924, 0.5].map(number), [5, 5, 4, 4]);
	}

	#[test]
	fn name_tags_draw_ten_triangles_a_glyph_and_a_shown_health_bar_one_draw_more() {
		let mut model = ModelBuilder::new("World");
		let character = model.child(model.model, InstanceBuilder::new("Model").with_name("Npc"));
		model.child(character, InstanceBuilder::new("Humanoid").with_property("Health", 50.0f32));
		let head = model.part(&PartSpec { name: "Head".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 12.0, 16.0)), size: Vec3::ONE, ..Default::default() });
		model.dom.transfer_within(head, character);
		let view = view(&analyze(model).0);
		assert_eq!(view.passes.get(&Pass::Ui).copied().unwrap_or_default(), Count { draws: 2, triangles: 3 * 10 + 16 });
	}

	#[test]
	fn a_recordings_local_character_shows_no_name_tag_of_its_own() {
		let mut model = ModelBuilder::new("World");
		let mut rig = |x: f32| {
			let character = model.child(model.model, InstanceBuilder::new("Model").with_name("Rig"));
			model.child(character, InstanceBuilder::new("Humanoid"));
			let head = model.part(&PartSpec { name: "Head".into(), cframe: Affine3A::from_translation(Vec3::new(x, 12.0, 16.0)), size: Vec3::ONE, ..Default::default() });
			model.dom.transfer_within(head, character);
			character
		};
		let local = rig(-4.0);
		rig(4.0);
		let root = model.dom.root_ref();
		let players = model.dom.insert(root, InstanceBuilder::new("Players"));
		model.dom.insert(players, InstanceBuilder::new("Player").with_property("Character", local));
		let view = view(&analyze(model).0);
		assert_eq!(view.passes.get(&Pass::Ui).copied().unwrap_or_default(), Count { draws: 1, triangles: 3 * 10 });
	}

	/// The ScreenGuis of the PlayerGui draw in UI2D, outside the total; an object with no room draws nothing.
	#[test]
	fn screen_guis_draw_apart_from_the_scene() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let sized = |x: i32, y: i32| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		let mut model = ModelBuilder::new("World");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
		let gui = model.child(player_gui, InstanceBuilder::new("ScreenGui"));
		model.child(gui, InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", sized(100, 40)));
		// parked at size 0 to preload its image
		model.child(gui, InstanceBuilder::new("ImageLabel").with_property("Size", sized(0, 0)).with_property("Image", rbx_dom_weak::types::ContentId::from("rbxasset://textures/a.png")));
		model.child(gui, InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", sized(100, 40)).with_property("Text", "Hi there"));
		let shown = view(&analyze(model).0);
		assert_eq!(shown.passes.get(&Pass::Ui2d).copied(), Some(Count { draws: 2, triangles: 2 + 7 * 2 }));
		assert_eq!(shown.total, view(&analyze(ModelBuilder::new("World")).0).total);
	}

	/// Moving the same screens among containers under PlayerGui keeps the shared draw.
	#[test]
	fn screen_guis_draw_through_player_gui_folders() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let screen = || {
			InstanceBuilder::new("ScreenGui").with_children((0..11).map(|_| {
				InstanceBuilder::new("Frame")
					.with_property("BorderSizePixel", 0i32)
					.with_property("Size", UDim2::new(UDim::new(0.0, 20), UDim::new(0.0, 12)))
			}))
		};
		let mut model = ModelBuilder::new("World");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
		let folder = model.child(player_gui, InstanceBuilder::new("Folder"));
		let nested = model.child(folder, InstanceBuilder::new("Folder"));
		let group = model.child(player_gui, InstanceBuilder::new("Model"));
		for i in 0..100 {
			let parent = match i {
				0 => nested,
				1 => group,
				_ => folder,
			};
			model.child(parent, screen());
		}
		model.child(folder, screen().with_name("Off").with_property("Enabled", false));
		let elsewhere = model.child(model.model, InstanceBuilder::new("Folder"));
		model.child(elsewhere, screen().with_name("Stray"));
		let (analysis, scene) = analyze(model);
		assert_eq!(scene.guis.len(), 100);
		assert!(scene.skipped_guis.iter().any(|entry| entry.path.ends_with(".Off") && entry.reason == "disabled"));
		assert!(scene.skipped_guis.iter().any(|entry| entry.path.ends_with(".Stray") && entry.reason == "ScreenGui outside PlayerGui"));
		assert_eq!(view(&analysis).passes.get(&Pass::Ui2d).copied(), Some(Count { draws: 1, triangles: 2200 }));
	}

	/// Studio 0.751, one case at a time: screen GUIs join runs across ScreenGuis in DisplayOrder, end them round a
	/// gradient's object and a clipping frame's content, and draw a text's contextual stroke once with its text.
	#[test]
	fn screen_guis_share_and_end_their_runs() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let sized = |x: i32, y: i32| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		let frame = move || InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", sized(60, 40));
		let label = move || InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", sized(100, 40)).with_property("Text", "Hi there");
		let shown = |build: &dyn Fn(&mut ModelBuilder, Ref)| {
			let mut model = ModelBuilder::new("World");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
			build(&mut model, player_gui);
			view(&analyze(model).0).passes.get(&Pass::Ui2d).copied().unwrap_or_default()
		};
		// two ScreenGuis of frames: one draw
		let two = shown(&|model: &mut ModelBuilder, player_gui: Ref| {
			for order in [5, 0] {
				let gui = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_property("DisplayOrder", order));
				model.child(gui, frame());
			}
		});
		assert_eq!(two, Count { draws: 1, triangles: 4 });
		// Each screen starts with its own render target. Equal positions in the two lists do not make them one texture.
		for class in ["CanvasGroup", "ViewportFrame"] {
			let targets = shown(&|model, player_gui| {
				for order in [5, 0] {
					let gui = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_property("DisplayOrder", order));
					model.child(gui, InstanceBuilder::new(class).with_property("BackgroundTransparency", 1.0f32).with_property("Size", sized(60, 40)));
				}
			});
			assert_eq!(targets, Count { draws: 2, triangles: 4 }, "{class}");
		}
		// text with a contextual UIStroke: the glyphs twice in one draw, however many strokes
		let stroked = shown(&|model: &mut ModelBuilder, player_gui: Ref| {
			let gui = model.child(player_gui, InstanceBuilder::new("ScreenGui"));
			let text = model.child(gui, label());
			model.child(text, InstanceBuilder::new("UIStroke"));
			model.child(text, InstanceBuilder::new("UIStroke").with_property("Thickness", 4.0f32));
		});
		assert_eq!(stroked, Count { draws: 1, triangles: 4 * 7 });
		// a gradient's frame and a clipping frame's content each draw apart from the frames round them
		for clips in [false, true] {
			let apart = shown(&|model: &mut ModelBuilder, player_gui: Ref| {
				let gui = model.child(player_gui, InstanceBuilder::new("ScreenGui"));
				model.child(gui, frame());
				if clips {
					let window = model.child(gui, frame().with_property("BackgroundTransparency", 1.0f32).with_property("ClipsDescendants", true));
					model.child(window, frame());
				} else {
					let shaded = model.child(gui, frame());
					model.child(shaded, InstanceBuilder::new("UIGradient"));
				}
				model.child(gui, frame());
			});
			assert_eq!(apart, Count { draws: 3, triangles: 6 }, "clips {clips}");
		}
	}

	/// All 100 ScreenGuis in this draw change, even where one starts no draw of its own. A hidden one stays out.
	#[test]
	fn the_screens_that_draw_include_those_that_join_a_draw() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let mut model = ModelBuilder::new("World");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
		let side = UDim::new(0.0, 8);
		let frame = || InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", UDim2::new(side, side));
		for _ in 0..100 {
			model.child(player_gui, InstanceBuilder::new("ScreenGui").with_children((0..11).map(|_| frame())));
		}
		let hidden = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_child(frame().with_property("Visible", false)));
		let (analysis, _) = analyze(model);
		assert_eq!(analysis.screen_areas.len(), 100);
		assert!(!analysis.screen_areas.contains_key(&hidden));
		assert_eq!(view(&analysis).passes[&Pass::Ui2d], Count { draws: 1, triangles: 2200 });
	}

	/// What each draw of a screen costs by: frames alike but for their corners, strokes, a gradient, letters and shadows, each looked at beside the draws
	/// before it, the last two of them first (`None`), on through the next ScreenGui.
	#[test]
	fn a_screens_draws_are_told_apart_by_their_looks() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let mut model = ModelBuilder::new("World");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
		let side = UDim::new(0.0, 50);
		let frame = || InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", UDim2::new(side, side));
		let round = |radius: i32| frame().with_child(InstanceBuilder::new("UICorner").with_property("CornerRadius", UDim::new(0.0, radius)));
		let first = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_children([
			round(8), round(12), round(8), round(12), frame().with_child(InstanceBuilder::new("UIStroke")), frame().with_child(InstanceBuilder::new("UIStroke")),
		]));
		let label = InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", UDim2::new(side, side)).with_property("Text", "ab");
		let second = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_property("DisplayOrder", 1i32).with_children([
			frame().with_child(InstanceBuilder::new("UIGradient")), frame().with_child(InstanceBuilder::new("UIShadow")), label, round(8),
		]));
		let (analysis, _) = analyze(model);
		let mut draws: Vec<_> = analysis.gui_items.iter().map(|(&at, item)| (at, item)).collect();
		draws.sort_by_key(|&(at, _)| at);
		let told: Vec<_> = draws.iter().map(|(_, item)| (item.gui == first, item.screen.unwrap())).map(|(gui, draw)| {
			assert!(!(draw.first && draw.again));
			(gui, draw.kind, (!draw.again).then_some(draw.first), draw.rounded, draw.gradients)
		}).collect();
		assert_eq!(told, [
			(true, QuadKind::Plain, Some(true), true, 0),
			(true, QuadKind::Plain, Some(true), true, 0),
			(true, QuadKind::Plain, None, true, 0),
			(true, QuadKind::Plain, None, true, 0),
			(true, QuadKind::Plain, Some(true), false, 0),
			(true, QuadKind::Own, Some(true), false, 0),
			(true, QuadKind::Plain, None, false, 0),
			(true, QuadKind::Own, None, false, 0),
			(false, QuadKind::Plain, None, false, 1),
			(false, QuadKind::Shadow, Some(true), false, 0),
			(false, QuadKind::Plain, None, false, 0),
			(false, QuadKind::Letters, Some(true), false, 0),
			(false, QuadKind::Plain, Some(false), true, 0),
		]);
		assert_eq!((analysis.screen_areas[&first].1.len(), analysis.screen_areas[&second].1.len()), (4, 4));
		// made again together they share the looks they both have, a plain frame's and a rounded one's
		let mut screens = HashMap::from([first, second].map(|gui| (gui, prices::GuiContent::default())));
		share_looks(&mut screens, &analysis.screen_areas);
		assert_eq!((screens[&first].looks, screens[&second].looks), (3.0, 3.0));
		screens.remove(&first);
		share_looks(&mut screens, &analysis.screen_areas);
		assert_eq!(screens[&second].looks, 4.0);
	}

	/// Draw and remake use the same positions and slice margins. An object outside the view may have a child in it.
	#[test]
	fn a_changed_screen_costs_its_shown_pieces_and_the_visit_to_what_lies_outside() {
		use rbx_dom_weak::types::{ContentId, Rect, UDim, UDim2, Vector2};

		let pixels = |x: i32, y: i32| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		let frame = |x| InstanceBuilder::new("Frame").with_property("Size", pixels(30, 20)).with_property("Position", pixels(x, 0));
		let picture = InstanceBuilder::new("ImageLabel")
			.with_property("BackgroundTransparency", 1.0f32)
			.with_property("Image", ContentId::from("rbxasset://textures/a.png"))
			.with_property("ImageRectSize", Vector2::new(128.0, 128.0))
			.with_property("Size", pixels(30, 20))
			.with_property("ScaleType", Enum::from_u32(1))
			.with_property("SliceCenter", Rect::new(Vector2::new(8.0, 8.0), Vector2::new(16.0, 16.0)));
		let text = InstanceBuilder::new("TextLabel").with_property("Text", "ab").with_property("Size", pixels(60, 40))
			.with_property("BackgroundTransparency", 1.0f32).with_property("TextStrokeTransparency", 0.5f32);
		let root = InstanceBuilder::new("ScreenGui")
			.with_child(frame(1300).with_child(frame(-100)))
			.with_child(frame(5).with_property("ClipsDescendants", true).with_child(frame(100)))
			.with_child(frame(0).with_property("Visible", false).with_child(frame(100)))
			.with_child(picture)
			.with_child(text);
		let document = Document::new(rbx_dom_weak::WeakDom::new(root));
		let pictures = Pictures::default();
		let area = Area::screen([1280.0, 720.0], crate::scene::guis::ScreenArea::Whole, &pictures);
		let content = gui_content(&document, document.dom.root_ref(), &area, &HashSet::new());
		assert_eq!(content, prices::GuiContent { outside: 2, objects: 4, holders: 1, backgrounds: 2, pictures: 1, slices: 5, texts: 1, glyphs: 10, ..Default::default() });
		let shown = prices::GuiContent { outside: 0, ..content };
		assert!((prices::REMAKE.ms(&content) - prices::REMAKE.ms(&shown) - 2.0 * prices::REMAKE.outside_ms).abs() < 1e-10);
	}

	#[test]
	fn rebuilding_a_clipped_picture_costs_one_visit_without_drawing_it() {
		use rbx_dom_weak::types::{ContentId, UDim, UDim2};
		let pixels = |x, y| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		let picture = |class| InstanceBuilder::new(class)
			.with_property("Image", ContentId::from("rbxasset://textures/a.png"))
			.with_property("Position", pixels(80, 0))
			.with_property("Size", pixels(20, 20));
		let holder = InstanceBuilder::new("Frame").with_property("Size", pixels(40, 40)).with_property("ClipsDescendants", true)
			.with_child(picture("ImageLabel"))
			.with_child(picture("ImageButton").with_property("ImageTransparency", 1.0f32))
			.with_child(picture("ImageLabel").with_property("Visible", false));
		let document = Document::new(rbx_dom_weak::WeakDom::new(InstanceBuilder::new("ScreenGui").with_child(holder)));
		let pictures = Pictures::default();
		let area = Area::screen([1280.0, 720.0], crate::scene::guis::ScreenArea::Whole, &pictures);
		let content = gui_content(&document, document.dom.root_ref(), &area, &HashSet::new());
		assert_eq!((content.outside, content.outside_pictures, content.pictures, content.slices), (2, 1, 0, 0));
		let plain = prices::GuiContent { outside_pictures: 0, ..content };
		assert!((prices::REMAKE.ms(&content) - prices::REMAKE.ms(&plain) - 0.000_053).abs() < 1e-10);
	}

	#[test]
	fn a_gradient_pays_once_for_setup_and_for_every_layer_it_covers() {
		use rbx_dom_weak::types::{ContentId, UDim, UDim2};
		let side = UDim::new(0.0, 64);
		let image = InstanceBuilder::new("ImageLabel").with_property("Size", UDim2::new(side, side))
			.with_property("Image", ContentId::from("rbxasset://textures/a.png")).with_property("BorderSizePixel", 0i32)
			.with_property("BackgroundTransparency", 0.0f32).with_child(InstanceBuilder::new("UIGradient"));
		let mut model = ModelBuilder::new("World");
		let player = model.child(model.model, InstanceBuilder::new("PlayerGui"));
		model.child(player, InstanceBuilder::new("ScreenGui").with_child(image));
		let document = model.into_document();
		let scene = crate::scene::extract::extract(&document);
		let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&state) });
		let options = CostOptions { preset: Some("desktop".into()), attribute: true, ..Default::default() };
		let analysis = Analysis::with_screen(&scene, &document, &assets, &options, &HashMap::new(), Some([1280.0, 720.0]));
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0, 0.0, 5.0], target: [0.0; 3], fov: 70.0 }.place(None, 1280, 720);
		let cost = analysis.view("screen", &camera, 16.0 / 9.0, &options);
		let owners = attribute::Owners::new(&document, &scene, &analysis, false);
		let preset = agent::preset_of(&options, (1280, 720)).unwrap();
		let work = attribute::view(&scene, &analysis, &owners, &ids::InstanceIds::new(&document), &cost, &camera, None, &preset, &prices::Quality::of_scale(21, None, false)).total;
		assert_eq!((work.screen_draws.gradients, work.screen_draws.draws), (1.0, 2.0));
		assert!(work.card.interface > 0.0);
		assert_eq!(work.card.interface_gradient, work.card.interface);
	}

	/// The 2D draws and triangles of a ScreenGui's objects in a view of 1920 x 1080.
	fn shown_on_screen(objects: Vec<InstanceBuilder>) -> (u64, u64) {
		shown_in_window(objects, (1920, 1080))
	}

	fn shown_in_window(objects: Vec<InstanceBuilder>, size: (u32, u32)) -> (u64, u64) {
		shown_with_options(objects, size, &CostOptions { preset: Some("desktop".into()), ..Default::default() })
	}

	fn shown_with_options(objects: Vec<InstanceBuilder>, size: (u32, u32), options: &CostOptions) -> (u64, u64) {
		shown_screen_with_options(InstanceBuilder::new("ScreenGui").with_children(objects), size, options)
	}

	fn shown_screen_with_options(screen: InstanceBuilder, size: (u32, u32), options: &CostOptions) -> (u64, u64) {
		let mut model = ModelBuilder::new("World");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
		model.child(player_gui, screen);
		let document = model.into_document();
		let scene = crate::scene::extract::extract(&document);
		let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&state) });
		let preset = agent::preset_of(options, size).unwrap();
		let analysis = Analysis::with_screen(&scene, &document, &assets, options, &HashMap::new(), Some(preset.gui_size()));
		let count = view(&analysis).passes.get(&Pass::Ui2d).copied().unwrap_or_default();
		(count.draws, count.triangles)
	}

	#[test]
	fn mobile_launch_keeps_the_legacy_screen_until_a_scale_is_given() {
		let phone = CostOptions { preset: Some("phone".into()), ..Default::default() };
		let preset = agent::preset_of(&phone, (960, 540)).unwrap();
		assert_eq!(serde_json::to_value(&preset).unwrap(), serde_json::json!({
			"name": "phone", "width": 2532, "height": 1170, "analysisScale": 3, "quality": 2, "phone": true
		}));
		assert_eq!(preset.gui_size(), [844.0, 390.0]);
		assert_eq!(preset.analysis_size(), (844, 390));
		assert_eq!(preset.gui_scale_at(390), None);
		let desktop = CostOptions { preset: Some("desktop".into()), ..Default::default() };
		let window = agent::preset_of(&desktop, (1280, 720)).unwrap();
		assert_eq!(serde_json::to_value(&window).unwrap(), serde_json::json!({
			"name": "desktop", "width": 1280, "height": 720, "analysisScale": 2, "quality": 21, "phone": false
		}));
		assert_eq!(window.gui_size(), [1280.0, 720.0]);
		assert_eq!(window.gui_scale_at(360), None);
	}

	fn mobile_launch_options(saved: u32, render: u32, divisor: u32) -> CostOptions {
		serde_json::from_value(serde_json::json!({
			"preset": "phone", "mobile": { "dpiScale": 1.25, "savedQuality": saved },
			"quality": render, "pixelScale": divisor
		})).unwrap()
	}

	#[test]
	fn mobile_launch_separates_sampling_from_the_screen_and_render_level() {
		for (saved, render) in [(3, 5), (0, 8), (10, 15), (3, 12)] {
			for divisor in [1, 2, 3, 4, 8] {
				let options = mobile_launch_options(saved, render, divisor);
				let preset = agent::preset_of(&options, (960, 540)).unwrap();
				assert_eq!(preset.gui_size(), [768.0, 432.0]);
				assert_eq!(preset.analysis_size(), (960 / divisor, 540 / divisor));
				let height = preset.analysis_size().1;
				assert!((height as f32 / preset.gui_scale_at(height).unwrap() - 432.0).abs() < 0.001);
				assert_eq!(serde_json::to_value(&preset).unwrap()["mobile"]["savedQuality"], saved);
				let quality = prices::Quality::of_scale(options.quality(), options.client_quality, preset.phone);
				assert_eq!((preset.quality, quality.level, quality.max_rate), (render, render, 100.0));
				assert!(!preset.uses_desktop_pricing());
			}
		}
	}

	#[test]
	fn a_mobile_screen_at_level_five_splits_after_2500_quads() {
		use rbx_dom_weak::types::{UDim, UDim2};
		let options = mobile_launch_options(3, 5, 1);
		let preset = agent::preset_of(&options, (960, 540)).unwrap();
		assert_eq!(preset.gui_size(), [768.0, 432.0]);
		let tile = |x, y| InstanceBuilder::new("Frame")
			.with_property("BorderSizePixel", 0i32)
			.with_property("Position", UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y)))
			.with_property("Size", UDim2::new(UDim::new(0.0, 8), UDim::new(0.0, 8)));
		let shown = |objects: Vec<InstanceBuilder>| {
			let screen = InstanceBuilder::new("ScreenGui").with_property("IgnoreGuiInset", true).with_children(objects);
			shown_screen_with_options(screen, (960, 540), &options)
		};
		assert_eq!(shown(vec![tile(800, 10)]), (0, 0));
		assert_eq!(shown(vec![tile(760, 424)]), (1, 2));
		for (n, expected) in [(2500, (1, 5000)), (2501, (2, 5002))] {
			let tiles = (0..n).map(|i| if i == 2500 { tile(700, 0) } else { tile(10 * (i % 70), 10 * (i / 70)) });
			assert_eq!(shown(tiles.collect()), expected);
		}
	}

	#[test]
	fn level_five_limits_crowded_streams_but_keeps_an_explicit_burst() {
		let options = mobile_launch_options(3, 5, 1);
		let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state) });
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov: 70.0 }.place(None, 960, 540);
		let sample = |streams: usize, burst: u32| {
			let mut model = ModelBuilder::new("Streams");
			let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::NEG_Z * 12.0), transparency: 1.0, size: Vec3::ONE, ..Default::default() });
			for _ in 0..streams + usize::from(burst > 0) {
				particle_emitter(&mut model, holder, 100.0, 0.0);
			}
			let document = model.into_document();
			let mut scene = crate::scene::extract::extract(&document);
			for emitter in &mut scene.particles {
				emitter.lifetime = (1.0, 1.0);
			}
			if burst > 0 {
				let emitter = &mut scene.particles[0];
				emitter.enabled = false;
				emitter.lifetime = (5.0, 5.0);
				emitter.bursts.push((0.1, burst));
			}
			Analysis::new(&scene, &document, &assets, &options).view("test", &camera, 960.0 / 540.0, &options)
		};
		let idle = sample(0, 0).total;
		for (streams, burst, draws, particles) in [(0, 64, 2, 64), (32, 0, 33, 3200), (80, 0, 81, 4800)] {
			let view = sample(streams, burst);
			assert_eq!(view.visible.particles, particles);
			if streams == 80 {
				assert!(view.visible.particles.abs_diff(4832) * 20 <= 4832);
			}
			assert_eq!(view.passes[&Pass::Particles], Count { draws: 1, triangles: 2 * particles });
			assert_eq!(view.total, Count { draws: idle.draws + draws, triangles: idle.triangles + 4 * particles });
		}
		// Studio 0.751 saw 4,832 live at 8,000 requested. Both estimates fell within the probe's 5% tolerance.
		let budget = crate::quality::Quality::new(options.quality(), false, true).particle_budget;
		let rendered = (8000.0 * crate::quality::Quality::particle_share(budget, 8000.0)).round() as u64;
		assert_eq!(rendered, 4926);
		assert!(rendered.abs_diff(4832) * 20 <= 4832);
	}

	#[test]
	fn mobile_launch_clips_a_frame_visible_on_the_legacy_phone() {
		use rbx_dom_weak::types::{UDim, UDim2};
		let frame = || InstanceBuilder::new("Frame")
			.with_property("BorderSizePixel", 0i32)
			.with_property("Position", UDim2::new(UDim::new(0.0, 800), UDim::new(0.0, 10)))
			.with_property("Size", UDim2::new(UDim::new(0.0, 20), UDim::new(0.0, 20)));
		let phone = CostOptions { preset: Some("phone".into()), ..Default::default() };
		assert_eq!(shown_with_options(vec![frame()], (960, 540), &phone), (1, 2));
		for divisor in [1, 3, 8] {
			assert_eq!(shown_with_options(vec![frame()], (960, 540), &mobile_launch_options(3, 5, divisor)), (0, 0));
		}
	}

	#[test]
	fn desktop_window_sets_the_pixel_count_and_the_edge_of_the_gui() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let frame = || InstanceBuilder::new("Frame")
			.with_property("BorderSizePixel", 0i32)
			.with_property("Position", UDim2::new(UDim::new(0.0, 1400), UDim::new(0.0, 10)))
			.with_property("Size", UDim2::new(UDim::new(0.0, 40), UDim::new(0.0, 40)));
		assert_eq!(shown_on_screen(vec![frame()]), (1, 2));
		assert_eq!(shown_in_window(vec![frame()], (1280, 720)), (0, 0));
		let preset = |name: &str| agent::preset_of(&CostOptions { preset: Some(name.into()), ..Default::default() }, (1280, 720)).unwrap();
		assert_eq!(preset("desktop").analysis_size(), (640, 360));
		assert_eq!(preset("phone").gui_size(), [844.0, 390.0]);
		let options = CostOptions { preset: Some("phone".into()), pixel_scale: Some(1), ..Default::default() };
		let phone = agent::preset_of(&options, (1280, 720)).unwrap();
		assert_eq!(phone.analysis_size(), (2532, 1170));
		assert_eq!(phone.gui_size(), [844.0, 390.0]);
	}

	/// Client 0.751, one case at a time: what stands between two frames ends their draw only where it draws something.
	#[test]
	fn what_draws_nothing_ends_no_run() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let sized = |x: i32, y: i32| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		let frame = || InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", sized(60, 60));
		let clear = || frame().with_property("BackgroundTransparency", 1.0f32);
		let gradient = || InstanceBuilder::new("UIGradient");
		let clipping = |object: InstanceBuilder| object.with_property("ClipsDescendants", true);
		let between = |object: InstanceBuilder| shown_on_screen(vec![frame(), object, frame()]);
		assert_eq!(between(clear().with_child(gradient())), (1, 4), "a gradient on nothing");
		assert_eq!(between(clear().with_children([gradient(), frame()])), (1, 6), "a gradient on nothing that holds a frame");
		assert_eq!(between(frame().with_child(gradient())), (3, 6));
		assert_eq!(between(frame().with_child(gradient().with_property("Enabled", false))), (1, 6));
		assert_eq!([between(clipping(clear())), between(clipping(frame()))], [(1, 4), (1, 6)], "nothing to clip");
		assert_eq!(between(clipping(clear()).with_child(clear())), (1, 4));
		assert_eq!(between(clipping(clear()).with_child(frame())), (3, 6));
		assert_eq!(between(clipping(clear()).with_child(frame().with_property("Position", sized(90, 5)))), (1, 4), "clipped away");
		let group = InstanceBuilder::new("CanvasGroup").with_property("BorderSizePixel", 0i32).with_property("Size", sized(60, 60));
		let screen = InstanceBuilder::new("ScreenGui").with_property("ZIndexBehavior", rbx_dom_weak::types::Enum::from_u32(1))
			.with_children([frame(), group.with_children([frame(), frame()]), frame()]);
		assert_eq!(shown_screen_with_options(screen, (1920, 1080), &CostOptions { preset: Some("desktop".into()), ..Default::default() }), (3, 6), "a Sibling group's picture, whatever it holds");
		let beside = UDim2::new(UDim::new(1.0, 0), UDim::new(0.0, 0));
		assert_eq!(shown_on_screen(vec![frame().with_property("Position", beside).with_child(InstanceBuilder::new("UIStroke"))]), (0, 0), "past the view's edge");
	}

	/// Studio 0.751.0.7511587, Level21. Both directions gave the same UI2D counts.
	#[test]
	fn contextual_screen_stroke_replaces_the_native_outline() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let offset = |x, y| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		for class in ["TextLabel", "TextButton", "TextBox"] {
			for (text, size, transparency, triangles) in [
				("A B", 18.0f32, 0.0f32, [4, 20, 8, 8]),
				("A B", 18.0, 0.5, [4, 20, 8, 8]),
				("A B", 32.0, 0.0, [4, 20, 8, 8]),
				("ABCDEF", 18.0, 0.0, [12, 60, 24, 24]),
			] {
				// Bare, native only, contextual only, both.
				for (state, expected) in triangles.into_iter().enumerate() {
					let mut item = InstanceBuilder::new(class).with_property("BackgroundTransparency", 1.0f32).with_property("BorderSizePixel", 0i32)
						.with_property("Position", offset(20, 50)).with_property("Size", offset(340, 50))
						.with_property("Font", Enum::from_u32(1)).with_property("Text", text).with_property("TextSize", size)
						.with_property("TextStrokeTransparency", if state & 1 == 1 { transparency } else { 1.0 });
					if class == "TextBox" {
						item = item.with_property("TextEditable", false).with_property("PlaceholderText", "");
					}
					if state >= 2 {
						item = item.with_child(InstanceBuilder::new("UIStroke").with_property("ApplyStrokeMode", Enum::from_u32(0))
							.with_property("Thickness", 1.0f32).with_property("Transparency", transparency));
					}
					assert_eq!(shown_in_window(vec![item], (1280, 720)), (1, expected), "{class} {text} {size} {transparency} state {state}");
				}
			}
		}
	}

	/// Studio 0.751.0.7511587, Level21. TextBounds stayed 67 by 18 at all three limits.
	#[test]
	fn grapheme_limits_cap_the_quads_of_a_plain_label() {
		for (limit, expected) in [(-1, (1, 12)), (0, (0, 0)), (3, (1, 6))] {
			let label = capped_text("TextLabel", "ABCDEF", limit);
			assert_eq!(shown_in_window(vec![label], (1280, 720)), expected, "limit {limit}");
		}
	}

	fn capped_text(class: &str, text: &str, limit: i32) -> InstanceBuilder {
		use rbx_dom_weak::types::{UDim, UDim2};

		let offset = |x, y| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		InstanceBuilder::new(class).with_property("BackgroundTransparency", 1.0f32)
			.with_property("Position", offset(80, 80)).with_property("Size", offset(180, 54))
			.with_property("Font", Enum::from_u32(1)).with_property("TextSize", 18.0f32)
			.with_property("Text", text).with_property("MaxVisibleGraphemes", limit)
	}

	#[test]
	fn grapheme_limits_include_spaces_and_apply_before_outlines() {
		let label = |limit| capped_text("TextLabel", "A BC", limit);
		let shown = |item| shown_in_window(vec![item], (1280, 720));
		assert_eq!(shown(label(2)), (1, 2));
		assert_eq!(shown(label(i32::MAX)), (1, 6));
		assert_eq!(shown(label(2).with_property("TextStrokeTransparency", 0.0f32)), (1, 10));
		assert_eq!(shown(label(2).with_child(InstanceBuilder::new("UIStroke"))), (1, 4));
		assert_eq!(shown(label(0).with_child(InstanceBuilder::new("UIStroke"))), (0, 0));
	}

	#[test]
	fn grapheme_prefix_is_limited_to_plain_printable_ascii_labels() {
		let shown = |class, text, rich: bool| {
			let item = capped_text(class, text, 1).with_property("RichText", rich);
			shown_in_window(vec![item], (1280, 720))
		};
		assert_eq!(shown("TextLabel", "éB", false), (1, 4));
		assert_eq!(shown("TextLabel", "A\r\nB", false), (1, 4));
		assert_eq!(shown("TextLabel", "<stroke>AB</stroke>", true), (1, 8));
		assert_eq!(shown("TextButton", "AB", false), (1, 4));
		assert_eq!(shown("TextBox", "AB", false), (1, 4));
	}

	fn clipped_bottom_frame(mode: u32, overlap: i32) -> (u64, u64) {
		use rbx_dom_weak::types::{UDim, UDim2, Vector2};

		let offset = |x, y| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		let frame = |w, h| InstanceBuilder::new("Frame").with_property("Size", offset(w, h)).with_property("BorderSizePixel", 0i32);
		let content = frame(40, 16).with_property("Position", offset(0, 4)).with_property("BackgroundTransparency", 1.0f32);
		let item = frame(if mode == 3 { 4 } else { 40 }, if mode == 0 { 20 } else { 4 })
			.with_property("Position", offset(0, 44)).with_property("AnchorPoint", Vector2::new(0.0, 1.0))
			.with_property("AutomaticSize", Enum::from_u32(mode)).with_child(content);
		let panel = frame(56, 24 + overlap).with_property("BackgroundTransparency", 1.0f32).with_property("ClipsDescendants", true).with_child(item);
		shown_in_window(vec![panel], (1280, 720))
	}

	#[test]
	fn a_manual_frame_draws_at_every_positive_overlap() {
		for mode in [0, 2, 3] {
			assert_eq!(clipped_bottom_frame(mode, 0), (0, 0));
		}
		for overlap in [1, 2, 4, 8] {
			assert_eq!(clipped_bottom_frame(0, overlap), (1, 2));
		}
	}

	#[test]
	#[ignore = "Studio 0.751 measured the same rectangle but submitted no automatic frame through eight pixels"]
	fn automatic_height_stays_hidden_through_eight_pixels() {
		for mode in [2, 3] {
			for overlap in [1, 2, 4, 8] {
				assert_eq!(clipped_bottom_frame(mode, overlap), (0, 0), "AutomaticSize {mode}, overlap {overlap}");
			}
		}
	}

	/// Studio 0.751.0.7511587, viewport-canvas-disc. One target at a time, above the empty view.
	#[test]
	fn viewport_and_group_pictures_follow_their_gui() {
		use rbx_dom_weak::types::{Enum, UDim, UDim2};
		let pixels = |w, h| UDim2::new(UDim::new(0.0, w), UDim::new(0.0, h));
		let object = |class: &str, w, h| InstanceBuilder::new(class).with_property("BorderSizePixel", 0i32).with_property("Size", pixels(w, h));
		let viewport = |background: f32, image: f32| {
			object("ViewportFrame", 96, 96).with_property("BackgroundTransparency", background).with_property("ImageTransparency", image)
				.with_children([InstanceBuilder::new("Camera"), InstanceBuilder::new("WorldModel").with_child(InstanceBuilder::new("Part"))])
		};
		let pair = || {
			let frame = || object("Frame", 30, 30);
			[frame(), frame().with_property("Position", pixels(40, 0))]
		};
		let group = || object("CanvasGroup", 120, 100).with_property("BackgroundTransparency", 1.0f32);
		let two = || group().with_children(pair());
		let drawn = |class: &str, global: bool, content: InstanceBuilder| {
			let screen = class == "ScreenGui";
			let root = InstanceBuilder::new(class).with_property("ZIndexBehavior", Enum::from_u32(u32::from(!global)));
			let root = if class == "BillboardGui" { root.with_property("AlwaysOnTop", true) } else { root };
			let dom = rbx_dom_weak::WeakDom::new(root.with_child(content.with_property("Position", pixels(20, 20))));
			let gui = dom.root_ref();
			let document = crate::scene::load::Document::new(dom);
			let pictures = Pictures::default();
			let area = Area::canvas(if screen { [1280.0, 720.0] } else { [360.0, 200.0] }, &pictures);
			let area = if class == "BillboardGui" { area.of_billboard() } else { area };
			let quads = ordered_quads(&document, gui, screen, 0.0, &area);
			let runs = texture_runs(screen, quads.into_iter().map(|quad| (0, quad)));
			(runs.len(), runs.iter().map(|(_, _, q)| 2 * q.all).sum::<u32>())
		};
		for (background, image) in [(1.0, 0.0), (1.0, 1.0), (0.0, 0.0)] {
			assert_eq!(drawn("ScreenGui", false, viewport(background, image)), (1, 2));
		}
		assert_eq!(drawn("ScreenGui", false, viewport(1.0, 0.0).with_property("Visible", false)), (0, 0));
		assert_eq!(drawn("SurfaceGui", false, viewport(1.0, 0.0)), (1, 2));
		assert_eq!(drawn("ScreenGui", false, two()), (1, 2));
		assert_eq!(drawn("ScreenGui", true, two()), (2, 6));
		assert_eq!(drawn("BillboardGui", false, two()), (1, 2));
		assert_eq!(drawn("BillboardGui", false, group().with_child(two().with_property("Size", pixels(80, 80)))), (1, 2));
		assert_eq!(drawn("BillboardGui", false, two().with_property("GroupTransparency", 1.0f32)), (0, 0));
		// Preserve the existing Global world path pending its own control.
		assert_eq!(drawn("BillboardGui", true, two()), (2, 6));
	}

	/// Client 0.751, one case at a time: a text and its stroke, however clear either is, a TextBox's placeholder, UIShadows, a ViewportFrame.
	#[test]
	fn faded_texts_placeholders_and_shadows_draw_what_roblox_draws_of_them() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let sized = |side: i32| UDim2::new(UDim::new(0.0, side), UDim::new(0.0, side));
		let object = |class: &str| InstanceBuilder::new(class).with_property("BackgroundTransparency", 1.0f32).with_property("BorderSizePixel", 0i32).with_property("Size", sized(60));
		let text = |clear: f32, stroke: Option<f32>| {
			let label = object("TextLabel").with_property("Text", "abcde").with_property("TextTransparency", clear);
			shown_on_screen(vec![label.with_children(stroke.map(|clear| InstanceBuilder::new("UIStroke").with_property("Transparency", clear)))])
		};
		assert_eq!([text(0.0, None), text(0.0, Some(0.0)), text(0.0, Some(1.0))], [(1, 10), (1, 20), (1, 20)]);
		assert_eq!([text(1.0, None), text(1.0, Some(0.0)), text(1.0, Some(1.0))], [(0, 0), (1, 10), (1, 10)]);
		let entry = |text: &str, clear: f32| shown_on_screen(vec![object("TextBox").with_property("Text", text).with_property("PlaceholderText", "Find it").with_property("TextTransparency", clear)]);
		assert_eq!([entry("", 0.0), entry("ab", 0.0), entry("", 1.0)], [(1, 12), (1, 4), (0, 0)]);
		let shadow = || InstanceBuilder::new("UIShadow");
		assert_eq!(shown_on_screen(vec![object("Frame").with_child(shadow())]), (1, 108));
		assert_eq!(shown_on_screen(vec![object("Frame").with_child(shadow().with_property("Transparency", 1.0f32))]), (1, 108), "a clear one");
		assert_eq!(shown_on_screen(vec![object("Frame").with_property("Position", sized(100)).with_property("Size", sized(0)).with_child(shadow())]), (1, 108), "of an object of no size");
		assert_eq!(shown_on_screen(vec![object("Frame").with_children([shadow(), shadow()])]), (1, 216));
		assert_eq!(shown_on_screen(vec![object("Frame").with_child(shadow()), object("Frame").with_child(shadow())]), (1, 216), "two objects'");
		assert_eq!(shown_on_screen(vec![object("Frame").with_property("BackgroundTransparency", 0.0f32).with_child(shadow())]), (2, 110));
		assert_eq!(shown_on_screen(vec![object("Frame").with_children([shadow(), InstanceBuilder::new("UIGradient")])]), (1, 108));
		assert_eq!(shown_on_screen(vec![object("ViewportFrame")]), (1, 2));
	}

	/// Six screens, each a marker and 1,024 objects in groups of three images and two frames.
	/// With a stroke on the first frame of each group of 1,024, the first buffer ends at a texture change.
	#[test]
	fn screen_buffers_cross_roots_and_can_end_between_textures() {
		use rbx_dom_weak::types::{ContentId, UDim, UDim2};

		for (sparse, draws, triangles, cuts) in [
			(false, 2_463, 12_300, [(1_001, 2_500), (2_002, 5_000)]),
			(true, 2_474, 12_348, [(1_003, 2_503), (2_005, 5_005)]),
		] {
			let mut model = ModelBuilder::new("World");
			let player = model.child(model.model, InstanceBuilder::new("PlayerGui"));
			let side = UDim::new(0.0, 18);
			let object = |class: &str| InstanceBuilder::new(class).with_property("BorderSizePixel", 0i32).with_property("Size", UDim2::new(side, side));
			for _ in 0..6 {
				let objects = (0..1_024).map(|j| {
					if j % 5 < 3 {
						object("ImageLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Image", ContentId::from("rbxasset://textures/a.png"))
					} else if sparse && j == 3 {
						object("Frame").with_child(InstanceBuilder::new("UIStroke"))
					} else {
						object("Frame")
					}
				});
				model.child(player, InstanceBuilder::new("ScreenGui").with_child(object("Frame")).with_children(objects));
			}
			let (analysis, _) = analyze(model);
			assert_eq!(view(&analysis).passes[&Pass::Ui2d], Count { draws, triangles });
			let runs: Vec<_> = analysis.items.iter().enumerate().filter_map(|(i, item)| Some((analysis.gui_items.get(&i)?.screen?, item.triangles[0] / 2))).collect();
			assert_eq!(runs.iter().filter(|(draw, _)| draw.first).count(), if sparse { 3 } else { 2 });
			assert_eq!(runs.iter().filter(|(draw, _)| draw.again).count(), 2_459);
			for (at, quads) in cuts {
				assert_eq!(runs[..at].iter().map(|(_, n)| n).sum::<u32>(), quads);
				assert_eq!(runs[at - 1].0.kind, QuadKind::Plain);
				assert_eq!(runs[at].0.kind, if sparse && at == 1_003 { QuadKind::Picture } else { QuadKind::Plain });
				assert!(!runs[at].0.first && runs[at].0.again);
			}
		}
	}

	#[test]
	fn screen_boxes_and_round_strokes_share_buffer_corners() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let side = UDim::new(0.0, 20);
		let frame = || InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", UDim2::new(side, side));
		let turned = || frame().with_property("Rotation", 45.0f32);
		let boxes = |n| shown_on_screen((0..n).map(|_| turned()).collect());
		assert_eq!([1_250, 1_251].map(boxes), [(1, 12_500), (2, 12_510)]);
		let ring = |thickness: f32, n| {
			let stroke = InstanceBuilder::new("UIStroke").with_property("Thickness", thickness);
			let holder = frame().with_property("BackgroundTransparency", 1.0f32).with_child(stroke);
			shown_on_screen(std::iter::once(holder).chain((0..n).map(|_| frame())).collect())
		};
		assert_eq!([2_496, 2_497, 2_498].map(|n| ring(1.0, n)), [(2, 5_000), (2, 5_002), (3, 5_004)]);
		assert_eq!(ring(2.0, 2_496), (2, 5_008));
		assert_eq!(ring(2.0, 2_497), (3, 5_010));

		for class in ["SurfaceGui", "BillboardGui"] {
			let root = InstanceBuilder::new(class).with_children((0..501).map(|_| turned()));
			let document = Document::new(rbx_dom_weak::WeakDom::new(root));
			let runs = gui_runs(&document, document.dom.root_ref(), &Area::canvas([100.0, 100.0], &Pictures::default()));
			assert_eq!(runs.iter().map(|q| q.all).collect::<Vec<_>>(), [2_500, 5]);
		}
	}


	/// Client 0.751: grids of texts and of UIShadows, and how many draws they took.
	#[test]
	fn a_draw_of_an_interface_holds_so_many_quads() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let pixels = |x: i32, y: i32| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		let clear = |class: &str, place: UDim2, size: UDim2| {
			InstanceBuilder::new(class).with_property("BackgroundTransparency", 1.0f32).with_property("BorderSizePixel", 0i32).with_property("Position", place).with_property("Size", size)
		};
		let texts = |count: i32, text: &str| {
			shown_on_screen((0..count).map(|index| clear("TextLabel", pixels(index % 8 * 240, index / 8 * 20), pixels(230, 20)).with_property("Text", text)).collect())
		};
		let alphabet = "abcdefghijklmnopqrstuvwxyz";
		assert_eq!([(77, alphabet), (200, alphabet), (400, alphabet), (400, "abcdefghij")].map(|(count, text)| texts(count, text)), [(1, 4_004), (3, 10_400), (5, 20_800), (2, 8_000)]);
		let long = texture_runs(true, std::iter::once((0, (0, GuiTexture::Glyphs, Quads { all: 6_000, corners: 24_000, pixels: 42_000.0, ..Default::default() }))));
		assert_eq!(long.iter().map(|(_, _, quads)| quads.all).collect::<Vec<_>>(), [2_500, 2_500, 1_000], "a text by itself");
		assert_eq!(long.iter().map(|(_, _, quads)| quads.pixels).collect::<Vec<_>>(), [17_500.0, 17_500.0, 7_000.0]);
		assert_eq!(GuiTexture::Shadow.corners(&SHADOW, true), 70);
		let shadows = |count: i32| {
			shown_on_screen((0..count).map(|index| clear("Frame", pixels(index % 30 * 64, index / 30 * 64), pixels(40, 40)).with_child(InstanceBuilder::new("UIShadow"))).collect())
		};
		assert_eq!([50, 159, 161, 200, 400].map(shadows), [(1, 5_400), (2, 17_172), (2, 17_388), (2, 21_600), (3, 43_200)]);
		// one buffer for whatever draws: plain frames, one of them with a gradient or none
		let frames = |count: i32, gradient: Option<i32>| {
			let frame = |index: i32| {
				let place = pixels(index % 64 * 20, index % 2_500 / 64 * 17);
				let frame = InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Position", place).with_property("Size", pixels(5, 5));
				if gradient == Some(index) { frame.with_child(InstanceBuilder::new("UIGradient")) } else { frame }
			};
			shown_on_screen((0..count).map(frame).collect())
		};
		assert_eq!([2_500, 2_501, 2_559, 2_561].map(|count| frames(count, None)), [(1, 5_000), (2, 5_002), (2, 5_118), (2, 5_122)]);
		assert_eq!(frames(3_000, Some(1_499)), (4, 6_000));
	}

	/// Client 0.751, one case at a time: the draws and quads of turned and rounded objects and of strokes by their joins.
	#[test]
	fn turned_and_rounded_gui_objects_and_strokes_draw_the_quads_roblox_gives_them() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let frame = |side: i32, rotation: f32| {
			InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", UDim2::new(UDim::new(0.0, side), UDim::new(0.0, side))).with_property("Rotation", rotation)
		};
		let image = |rotation: f32| {
			let label = InstanceBuilder::new("ImageLabel").with_property("Size", UDim2::new(UDim::new(0.0, 60), UDim::new(0.0, 60)));
			label.with_property("BackgroundTransparency", 1.0f32).with_property("Image", rbx_dom_weak::types::ContentId::from("rbxasset://textures/a.png")).with_property("Rotation", rotation)
		};
		let rounded = |object: InstanceBuilder, radius: i32| object.with_child(InstanceBuilder::new("UICorner").with_property("CornerRadius", UDim::new(0.0, radius)));
		let stroked = |object: InstanceBuilder, thickness: f32, join: u32| object.with_child(InstanceBuilder::new("UIStroke").with_property("Thickness", thickness).with_property("LineJoinMode", Enum::from_u32(join)));
		let shown = |objects: Vec<InstanceBuilder>| {
			let mut model = ModelBuilder::new("World");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
			model.child(player_gui, InstanceBuilder::new("ScreenGui").with_children(objects));
			let count = view(&analyze(model).0).passes.get(&Pass::Ui2d).copied().unwrap_or_default();
			(count.draws, count.triangles / 2)
		};
		assert_eq!([0.1, -0.108_261, 0.2, 30.0, 89.8, 90.0, 180.0].map(|turn| shown(vec![image(turn)])), [(1, 1), (1, 5), (1, 5), (1, 5), (1, 5), (1, 1), (1, 1)]);
		assert_eq!(shown(vec![frame(200, 30.0).with_child(image(0.0)).with_child(image(-30.0))]), (2, 5 + 5 + 1), "turned by their parent, and back");
		assert_eq!(shown(vec![rounded(frame(60, 30.0), 8)]), (1, 1), "rounded corners");
		assert_eq!(shown(vec![frame(60, 30.0).with_child(InstanceBuilder::new("UIGradient"))]), (1, 1), "a gradient");
		assert_eq!([1.0, 3.0].map(|thickness| shown(vec![stroked(frame(60, 0.0), thickness, 0)])), [(2, 1 + 4), (2, 1 + 8)]);
		assert_eq!([1, 2].map(|join| shown(vec![stroked(frame(60, 0.0), 3.0, join), stroked(frame(60, 0.0), 3.0, join)])), [(1, 10), (1, 10)], "Bevel and Miter");
		assert_eq!(shown(vec![stroked(rounded(frame(60, 0.0), 8), 1.0, 2)]), (2, 1 + 8), "round corners' stroke");
		assert_eq!(shown(vec![rounded(frame(60, 0.0), 8), rounded(frame(60, 0.0), 8)]), (1, 2));
		assert_eq!(shown(vec![rounded(frame(60, 0.0), 8), rounded(frame(60, 0.0), 9), rounded(frame(90, 0.0), 9)]), (3, 3), "other radii and sizes");
		let scrolling = |canvas: [f32; 2]| {
			let size = UDim2::new(UDim::new(0.0, 60), UDim::new(0.0, 60));
			let scale = UDim2::new(UDim::new(canvas[0], 0), UDim::new(canvas[1], 0));
			InstanceBuilder::new("ScrollingFrame").with_property("BorderSizePixel", 0i32).with_property("Size", size).with_property("CanvasSize", scale)
		};
		assert_eq!([[0.0, 2.0], [2.0, 0.0], [2.0, 2.0], [1.0, 1.0]].map(|canvas| shown(vec![scrolling(canvas)])), [(4, 4), (4, 4), (7, 7), (1, 1)], "a bar for each way the canvas outgrows the window");
		assert_eq!(shown(vec![scrolling([0.0, 2.0]).with_property("ScrollBarThickness", 0i32)]), (1, 1));
		assert_eq!(shown(vec![scrolling([0.0, 2.0]).with_property("ScrollingEnabled", false)]), (1, 1));
		assert_eq!(shown(vec![scrolling([2.0, 2.0]).with_property("ScrollingDirection", Enum::from_u32(2))]), (4, 4), "down only");
	}

	/// UIStrokes round 40 px frames in client 0.751 (`stroke_corners` 1 to 4): draws and quads by the corner's radius, the join, the Thickness and
	/// where the stroke lies.
	#[test]
	fn a_stroke_draws_by_the_radii_of_its_edges() {
		use rbx_dom_weak::types::{UDim, UDim2};

		const ROUND: u32 = 0;
		const BEVEL: u32 = 1;
		const MITER: u32 = 2;
		const OUTER: u32 = 0;
		const CENTER: u32 = 1;
		const INNER: u32 = 2;
		let frame = |size: [i32; 2], clear: bool| {
			let frame = InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("BackgroundTransparency", if clear { 1.0f32 } else { 0.0 });
			frame.with_property("Size", UDim2::new(UDim::new(0.0, size[0]), UDim::new(0.0, size[1])))
		};
		let stroke = |thickness: f32, join: u32, place: u32| {
			let stroke = InstanceBuilder::new("UIStroke").with_property("Thickness", thickness).with_property("LineJoinMode", Enum::from_u32(join));
			stroke.with_property("BorderStrokePosition", Enum::from_u32(place))
		};
		let round = |radius: f32, side: f32| InstanceBuilder::new("UICorner").with_property("CornerRadius", UDim::new(radius / side, 0));
		let ring = |radius: f32, thickness: f32, join: u32, place: u32| frame([40; 2], true).with_child(round(radius, 40.0)).with_child(stroke(thickness, join, place));
		let shown = |objects: Vec<InstanceBuilder>| {
			let mut model = ModelBuilder::new("World");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
			model.child(player_gui, InstanceBuilder::new("ScreenGui").with_children(objects));
			let count = view(&analyze(model).0).passes.get(&Pass::Ui2d).copied().unwrap_or_default();
			(count.draws, count.triangles / 2)
		};
		// radii without and with a quad for a corner's arc
		for (join, place, thickness, without, with) in [
			(ROUND, OUTER, 1.0, 0.0, 0.1),
			(MITER, OUTER, 3.0, 0.0, 0.1),
			(BEVEL, OUTER, 3.0, 0.0, 0.1),
			(MITER, CENTER, 1.0, 0.5, 0.52),
			(MITER, CENTER, 5.0, 2.5, 2.52),
			(BEVEL, CENTER, 3.0, 1.3, 1.6),
			(ROUND, CENTER, 1.0, 0.25, 0.8),
			(MITER, INNER, 0.5, 1.7, 1.75),
			(MITER, INNER, 5.0, 1.7, 1.75),
			(ROUND, INNER, 1.0, 0.8, 1.3),
			(ROUND, INNER, 1.5, 1.3, 1.6),
			(ROUND, INNER, 3.0, 1.6, 2.0),
			(BEVEL, INNER, 3.0, 0.0, 0.25),
		] {
			let drawn = [without, with].map(|radius| shown(vec![ring(radius, thickness, join, place)]));
			assert_eq!(drawn, [(1, 4), (1, 8)], "join {join}, place {place}, Thickness {thickness}");
		}
		assert_eq!(shown(vec![ring(0.25, 3.0, ROUND, CENTER)]), (1, 8), "an arc of 1.75 outside");
		// in the plain draw of the frames beside it, or in one of its own
		let between = |radius: f32, thickness: f32, join: u32, place: u32| shown(vec![frame([40; 2], false), ring(radius, thickness, join, place), frame([40; 2], false)]);
		assert_eq!([0.0, 0.25, 2.2].map(|radius| between(radius, 1.0, MITER, INNER)), [(1, 6), (3, 6), (3, 10)]);
		assert_eq!([0.0, 2.2, 6.0].map(|radius| between(radius, 5.0, MITER, CENTER)), [(1, 6), (1, 6), (3, 10)]);
		assert_eq!([0.0, 0.8, 1.3].map(|radius| between(radius, 1.0, ROUND, INNER)), [(1, 6), (3, 6), (3, 10)]);
		assert_eq!([1.0, 5.0].map(|thickness| between(0.0, thickness, ROUND, CENTER)), [(3, 6), (3, 10)]);
		// two of them side by side
		let beside = |one: InstanceBuilder, other: InstanceBuilder| shown(vec![one, other]).0;
		let outer = || ring(4.0, 1.0, MITER, OUTER);
		let others = [ring(4.0, 1.0, MITER, OUTER), ring(4.0, 1.0, BEVEL, OUTER), ring(4.0, 2.0, MITER, OUTER), ring(5.0, 1.0, MITER, OUTER), ring(4.0, 1.0, ROUND, OUTER), ring(4.0, 1.0, MITER, INNER)];
		assert_eq!(others.map(|other| beside(outer(), other)), [1, 1, 2, 2, 2, 2]);
		let inner = || ring(4.0, 1.0, MITER, INNER);
		let others = [ring(4.0, 2.0, MITER, INNER), ring(4.0, 1.0, BEVEL, INNER), ring(5.0, 1.0, MITER, INNER), ring(4.0, 1.0, ROUND, INNER)];
		assert_eq!(others.map(|other| beside(inner(), other)), [1, 1, 2, 2], "its Thickness lies inside");
		let shaded = frame([40; 2], true).with_child(round(4.0, 40.0)).with_child(stroke(1.0, MITER, OUTER).with_child(InstanceBuilder::new("UIGradient")));
		assert_eq!(beside(outer(), shaded), 2, "a gradient");
		// a UIScale widens it, a share is of the frame's shorter side, a BorderOffset moves it
		let scaled = |radius: f32, thickness: f32| shown(vec![ring(radius, thickness, MITER, CENTER).with_child(InstanceBuilder::new("UIScale").with_property("Scale", 2.0f32))]).1;
		assert_eq!([(1.5, 2.0), (1.5, 3.0), (3.5, 6.0), (3.5, 8.0)].map(|(radius, thickness)| scaled(radius, thickness)), [8, 4, 8, 4]);
		let shared = |side: i32, radius: f32, share: f32| {
			let stroke = stroke(share, MITER, CENTER).with_property("StrokeSizingMode", Enum::from_u32(1));
			shown(vec![frame([side, 100], true).with_child(round(radius, side as f32)).with_child(stroke)]).1
		};
		assert_eq!([(40, 2.5, 0.1), (40, 1.5, 0.1), (80, 2.5, 0.1), (80, 5.0, 0.1)].map(|(side, radius, share)| shared(side, radius, share)), [8, 4, 4, 8]);
		let moved = |radius: f32, offset: i32, join: u32, place: u32| {
			let stroke = stroke(1.0, join, place).with_property("BorderOffset", UDim::new(0.0, offset));
			shown(vec![frame([40; 2], true).with_child(round(radius, 40.0)).with_child(stroke)]).1
		};
		assert_eq!([(1.0, -2), (1.0, 2), (3.0, -2), (3.0, -4)].map(|(radius, offset)| moved(radius, offset, MITER, OUTER)), [4, 8, 8, 4]);
		assert_eq!([ROUND, MITER].map(|join| moved(3.0, -2, join, CENTER)), [8, 4]);
		assert_eq!([OUTER, CENTER, INNER].map(|place| moved(0.0, 4, ROUND, place)), [4; 3], "square ones, farther out");
	}

	/// The same with a UICorner of unlike radii, a stroke 3 px wide.
	#[test]
	fn a_stroke_round_unlike_corners_draws_them_by_turns() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let shown = |radii: [i32; 4], place: u32, join: u32| {
			let names = ["TopLeftRadius", "TopRightRadius", "BottomLeftRadius", "BottomRightRadius"];
			let corner = names.into_iter().zip(radii).fold(InstanceBuilder::new("UICorner"), |corner, (name, radius)| corner.with_property(name, UDim::new(0.0, radius)));
			let stroke = InstanceBuilder::new("UIStroke").with_property("Thickness", 3.0f32).with_property("LineJoinMode", Enum::from_u32(join));
			let stroke = stroke.with_property("BorderStrokePosition", Enum::from_u32(place));
			let frame = InstanceBuilder::new("Frame").with_property("BackgroundTransparency", 1.0f32).with_property("Size", UDim2::new(UDim::new(0.0, 40), UDim::new(0.0, 40)));
			let mut model = ModelBuilder::new("World");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
			model.child(player_gui, InstanceBuilder::new("ScreenGui").with_child(frame.with_child(corner).with_child(stroke)));
			let count = view(&analyze(model).0).passes.get(&Pass::Ui2d).copied().unwrap_or_default();
			(count.draws, count.triangles / 2)
		};
		// Outer, Center and Inner, each with Miter and Round
		for (radii, read) in [
			([6, 0, 0, 0], [(2, 7), (2, 10), (2, 7), (2, 7), (2, 7), (2, 7)]),
			([6, 6, 0, 0], [(3, 9), (3, 11), (3, 9), (3, 9), (3, 9), (3, 9)]),
			([1, 0, 0, 0], [(2, 7), (2, 10), (1, 5), (2, 7), (2, 6), (2, 6)]),
			([1, 1, 1, 0], [(3, 10), (3, 11), (1, 5), (3, 10), (3, 7), (3, 7)]),
			([6, 1, 1, 1], [(2, 10), (2, 10), (2, 7), (2, 10), (2, 7), (2, 7)]),
			([6, 6, 6, 1], [(3, 11), (3, 11), (3, 10), (3, 11), (3, 10), (3, 10)]),
		] {
			let drawn = [0, 1, 2].map(|place| [2, 0].map(|join| shown(radii, place, join)));
			assert_eq!(drawn.as_flattened(), read, "{radii:?}");
		}
	}

	/// One change beside a list of frames and one in the list, as in the paired readings.
	#[test]
	fn a_pin_beside_the_list_leaves_the_frames_together() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let side = UDim::new(0.0, 10);
		let frame = || InstanceBuilder::new("Frame").with_property("Size", UDim2::new(side, side));
		let mut model = ModelBuilder::new("World");
		let screen = model.child(model.model, InstanceBuilder::new("ScreenGui"));
		let list = model.child(screen, frame().with_property("BackgroundTransparency", 1.0f32));
		let first = model.child(list, frame());
		model.child(list, frame());
		let pin = model.child(screen, frame());
		let document = model.into_document();
		let pictures = Pictures::default();
		let area = Area::screen([1920.0, 1080.0], crate::scene::guis::ScreenArea::Whole, &pictures);
		let count = |changed| gui_content(&document, screen, &area, &HashSet::from([changed])).steady_frames;
		assert_eq!([pin, first, list].map(count), [2, 0, 2]);
	}

	/// A file read holds a UICorner's radius in its four corners, whether it was written with them or with a CornerRadius.
	#[test]
	fn a_files_rounded_gui_objects_share_a_draw_by_the_radii_of_their_corners() {
		use rbx_dom_weak::types::{UDim, UDim2};

		const CORNERS: [&str; 4] = ["TopLeftRadius", "TopRightRadius", "BottomLeftRadius", "BottomRightRadius"];
		let rounded = |side: i32, radii: &[(&str, i32)]| {
			let corner = radii.iter().fold(InstanceBuilder::new("UICorner"), |corner, &(name, radius)| corner.with_property(name, UDim::new(0.0, radius)));
			let frame = InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", UDim2::new(UDim::new(0.0, side), UDim::new(0.0, side)));
			frame.with_child(corner)
		};
		let shown = |objects: Vec<InstanceBuilder>| {
			let mut model = ModelBuilder::new("World");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
			model.child(player_gui, InstanceBuilder::new("ScreenGui").with_children(objects));
			let document = crate::scene::load::read_bytes(&model.to_rbxm().unwrap()).unwrap();
			let count = view(&analyze_document(document).0).passes.get(&Pass::Ui2d).copied().unwrap_or_default();
			(count.draws, count.triangles / 2)
		};
		let all = |radius: i32| CORNERS.map(|name| (name, radius));
		for (how, eight, nine, square) in [("CornerRadius", vec![("CornerRadius", 8)], vec![("CornerRadius", 9)], vec![("CornerRadius", 0)]), ("the corners", all(8).to_vec(), all(9).to_vec(), all(0).to_vec())] {
			assert_eq!(shown(vec![rounded(60, &eight), rounded(60, &eight)]), (1, 2), "{how}: one radius");
			assert_eq!(shown(vec![rounded(60, &eight), rounded(60, &nine)]), (2, 2), "{how}: two radii");
			assert_eq!(shown(vec![rounded(60, &square), rounded(90, &square)]), (1, 2), "{how}: square corners of two sizes");
		}
		for corner in 0..4 {
			let mut other = all(8);
			other[corner].1 = 9;
			assert_eq!(shown(vec![rounded(60, &all(8)), rounded(60, &other)]), (2, 2), "another {}", CORNERS[corner]);
			let mut one = all(0);
			one[corner].1 = 8;
			assert_eq!(shown(vec![rounded(60, &one), rounded(90, &one)]), (2, 2), "{} alone", CORNERS[corner]);
		}
	}

	/// Client 0.751, frames across 50 columns. Equal Sizes in scale can give different widths in pixels.
	#[test]
	fn rounded_frames_share_a_draw_by_their_pixel_size_and_radius() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let frames = |width: f32, height: f32, count: i32| {
			let scale = |x: f32, y: f32| UDim2::new(UDim::new(x, 0), UDim::new(y, 0));
			let frame = |i: i32| {
				InstanceBuilder::new("Frame")
					.with_property("Position", scale((i % 50) as f32 / 50.0, (i / 50) as f32 / 40.0))
					.with_property("Size", scale(0.8 / 50.0, 0.8 / 40.0))
					.with_property("BorderSizePixel", 0i32)
					.with_child(InstanceBuilder::new("UICorner").with_property("CornerRadius", UDim::new(0.0, 4)))
			};
			let root = InstanceBuilder::new("ScreenGui").with_children((0..count).map(frame));
			let document = Document::new(rbx_dom_weak::WeakDom::new(root));
			let pictures = Pictures::default();
			let area = Area::screen([width, height], crate::scene::guis::ScreenArea::BelowTopBar, &pictures);
			let quads = ordered_quads(&document, document.dom.root_ref(), true, 0.0, &area);
			texture_runs(true, quads.into_iter().map(|quad| (0, quad))).len()
		};
		assert_eq!(frames(1280.0, 720.0, 500), 400);
		assert_eq!(frames(1280.0, 720.0, 400), 320);
		assert_eq!(frames(1920.0, 1080.0, 400), 160);
		let rounded = |scale: f32, pixels: i32| {
			let side = UDim::new(0.0, 60);
			InstanceBuilder::new("Frame")
				.with_property("BorderSizePixel", 0i32)
				.with_property("Size", UDim2::new(side, side))
				.with_child(InstanceBuilder::new("UICorner").with_property("CornerRadius", UDim::new(scale, pixels)))
		};
		assert_eq!(shown_on_screen(vec![rounded(0.1, 0), rounded(0.0, 6)]), (1, 4));
		assert_eq!(shown_on_screen(vec![rounded(0.0, 30), rounded(0.0, 100)]), (1, 4));
		assert_eq!(shown_on_screen(vec![rounded(0.0, 8), rounded(0.0, 9)]), (2, 4));
	}

	/// Client 0.751: a sliced image turned, rounded and between others of its picture (one that is not read has equal margins here).
	#[test]
	fn a_sliced_image_draws_its_nine_parts_in_one_draw_but_rounded() {
		use rbx_dom_weak::types::{Rect, UDim, UDim2, Vector2};

		let image = || {
			let label = InstanceBuilder::new("ImageLabel").with_property("Size", UDim2::new(UDim::new(0.0, 180), UDim::new(0.0, 180))).with_property("BackgroundTransparency", 1.0f32);
			label.with_property("Image", rbx_dom_weak::types::ContentId::from("rbxasset://textures/no such picture.png"))
		};
		let sliced = || image().with_property("ScaleType", Enum::from_u32(1)).with_property("SliceCenter", Rect::new(Vector2::new(20.0, 20.0), Vector2::new(40.0, 40.0)));
		let shown = |objects: Vec<InstanceBuilder>| {
			let mut model = ModelBuilder::new("World");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
			model.child(player_gui, InstanceBuilder::new("ScreenGui").with_children(objects));
			let count = view(&analyze(model).0).passes.get(&Pass::Ui2d).copied().unwrap_or_default();
			(count.draws, count.triangles)
		};
		assert_eq!(shown(vec![sliced(), image(), sliced()]), (1, 38));
		assert_eq!(shown(vec![sliced().with_property("Rotation", 30.0f32)]), (1, 90));
		assert_eq!(shown(vec![sliced().with_child(InstanceBuilder::new("UICorner"))]), (9, 18));
		assert_eq!(shown(vec![sliced(), sliced().with_child(InstanceBuilder::new("UIGradient")), sliced()]), (3, 54));
	}

	/// A point `ahead` studs along the test view's look (behind the camera when negative), `aside` studs east.
	fn along(ahead: f32, aside: f32) -> Vec3 {
		let eye = Vec3::new(0.0, 60.0, 80.0);
		eye - eye.normalize() * ahead + Vec3::X * aside
	}

	/// An emitter of `rate` particles a second living 2 s under `holder`, sent out its back face (+Z) at `speed`
	/// (0: they stay where they appear).
	fn particle_emitter(model: &mut ModelBuilder, holder: Ref, rate: f32, speed: f32) {
		let emitter = InstanceBuilder::new("ParticleEmitter")
			.with_property("Rate", rate)
			.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(2.0, 2.0))
			.with_property("Speed", rbx_dom_weak::types::NumberRange::new(speed, speed))
			.with_property("EmissionDirection", Enum::from_u32(2));
		model.child(holder, emitter);
	}

	/// Where one emitter at a time, 200 studs before the camera, left the view in client 0.751: how far past the view's left, right,
	/// lower and upper edge its middle stood, in studs.
	#[test]
	fn an_emitter_leaves_the_view_by_the_box_roblox_gives_it() {
		use crate::scene::particles::ParticleEmitter;
		fn flat(size: f32) -> crate::scene::particles::NumberKeys {
			vec![(0.0, size, 0.0), (1.0, size, 0.0)]
		}
		let quarter = Affine3A::from_rotation_z(45f32.to_radians());
		// (its name, whether the part is turned 45 degrees, what it sets, how far past each edge it left)
		type Case = (&'static str, bool, fn(&mut ParticleEmitter), [f32; 4]);
		let cases: [Case; 15] = [
			("size 0.2", false, |e| e.size_keys = flat(0.2), [2.28, 2.28, 1.73, 1.73]),
			("size 5", false, |e| e.size_keys = flat(5.0), [11.31, 11.31, 8.52, 8.52]),
			("an envelope of 1", false, |e| e.size_keys = vec![(0.0, 1.0, 1.0), (1.0, 1.0, 1.0)], [4.58, 4.58, 3.44, 3.44]),
			("in a part turned 45 degrees", true, |e| e.size = Vec3::new(20.0, 4.0, 6.0), [14.88, 14.88, 12.67, 12.67]),
			("speed 10", false, |e| e.speed = (10.0, 10.0), [2.28, 22.32, 1.73, 1.73]),
			("speed 1, size 4", false, |e| (e.speed, e.size_keys) = ((1.0, 1.0), flat(4.0)), [8.62, 11.07, 6.87, 6.87]),
			("speed -10 to -5", false, |e| e.speed = (-10.0, -5.0), [12.26, 2.28, 1.73, 1.73]),
			("spread 45", false, |e| (e.speed, e.spread_angle) = ((10.0, 10.0), glam::Vec2::splat(45.0)), [19.87, 39.91, 25.79, 25.79]),
			("spread 45, turned 45 degrees", true, |e| (e.speed, e.spread_angle) = ((10.0, 10.0), glam::Vec2::splat(45.0)), [30.32, 44.50, 22.03, 36.20]),
			("spread 45, size 4", false, |e| (e.speed, e.spread_angle, e.size_keys) = ((10.0, 10.0), glam::Vec2::splat(45.0), flat(4.0)), [24.62, 46.64, 30.86, 30.86]),
			("spread 120", false, |e| (e.speed, e.spread_angle) = ((10.0, 10.0), glam::Vec2::splat(120.0)), [33.89, 43.87, 31.19, 31.19]),
			("spread -15 and 1000", false, |e| (e.speed, e.spread_angle) = ((10.0, 10.0), glam::Vec2::new(-15.0, 1000.0)), [42.13, 46.80, 20.71, 20.71]),
			("speed 10, held back 10", false, |e| (e.speed, e.acceleration) = ((10.0, 10.0), Vec3::new(-10.0, 0.0, 0.0)), [2.28, 7.11, 1.73, 1.73]),
			("speed 20, drag 5, up 10", false, |e| (e.speed, e.drag, e.acceleration) = ((20.0, 20.0), 5.0, Vec3::new(0.0, 10.0, 0.0)), [2.28, 12.98, 1.73, 7.72]),
			("pulled 10 to the right, turned 45 degrees", true, |e| e.acceleration = Vec3::new(10.0, 0.0, 0.0), [2.68, 22.72, 12.14, 12.14]),
		];
		let mut model = ModelBuilder::new("Emitter");
		let part = model.part(&PartSpec { size: Vec3::splat(0.05), ..Default::default() });
		particle_emitter(&mut model, part, 30.0, 0.0);
		let plain = crate::scene::extract::extract(&model.into_document()).particles[0].clone();
		let (up, right) = (35f32.to_radians().tan(), 35f32.to_radians().tan() * 1920.0 / 1080.0);
		for (name, turned, set, edges) in cases {
			let mut emitter = ParticleEmitter { emission_direction: 0, size_keys: flat(1.0), ..plain.clone() };
			set(&mut emitter);
			emitter.cframe = if turned { quarter } else { Affine3A::IDENTITY };
			let (low, high) = emitter.way().bounds(&emitter.cframe, emitter.size);
			// (the view widens with the depth of the box's far side)
			let found = [-low.x - right * low.z, high.x - right * low.z, -low.y - up * low.z, high.y - up * low.z];
			assert!(found.iter().zip(edges).all(|(found, edge)| (found - edge).abs() < 0.1), "{name}: {found:?}, the client's {edges:?}");
		}
	}

	/// Emitters of a map with LockedToPart whose Acceleration, by the world's axes, would put them in or out of the view the other way:
	/// whether client 0.751 took their particles in. Each part's up axis leans 80 degrees to a side, its particles fly out below it.
	#[test]
	fn a_locked_emitters_box_lies_along_its_own_axes() {
		let mut model = ModelBuilder::new("Emitter");
		let part = model.part(&PartSpec { size: Vec3::new(2.38, 0.41, 5.35), ..Default::default() });
		particle_emitter(&mut model, part, 25.0, 0.0);
		let plain = crate::scene::extract::extract(&model.into_document()).particles[0].clone();
		let specks = crate::scene::particles::ParticleEmitter { emission_direction: 4, locked_to_part: true, speed: (15.52, 20.69), lifetime: (2.0, 2.5), drag: 5.0, acceleration: Vec3::new(0.0, 20.69, 0.0), size_keys: vec![(0.0, 0.724, 0.18), (1.0, 0.0, 0.0)], ..plain };
		let lean = |to: f32| Affine3A::from_cols(glam::Vec3A::X * -to, glam::Vec3A::new(0.0, 0.1737, 0.9848 * to), glam::Vec3A::new(0.0, 0.9848, -0.1737 * to), glam::Vec3A::ZERO);
		let (north, east, south, west) = (Vec3::NEG_Z, Vec3::X, Vec3::Z, Vec3::NEG_X);
		// (where it stands, which way its up axis leans along Z, the camera's place and way, whether its particles counted)
		for (at, leans, eye, way, counted) in [
			(Vec3::new(-13.64, 37.87, -110.52), -1.0, Vec3::new(100.32, 64.88, -26.24), north, true),
			(Vec3::new(-14.19, 37.87, 55.95), 1.0, Vec3::new(100.32, 64.88, -26.24), south, true),
			(Vec3::new(71.31, 37.87, 55.95), 1.0, Vec3::new(30.87, 65.3, 31.86), south, true),
			(Vec3::new(42.81, 37.87, 55.95), 1.0, Vec3::new(30.87, 65.3, 31.86), east, false),
			(Vec3::new(14.31, 37.87, 55.95), 1.0, Vec3::new(30.87, 65.3, 31.86), west, false),
			(Vec3::new(-70.64, 37.87, -110.52), -1.0, Vec3::new(30.87, 65.3, 31.86), west, false),
			(Vec3::new(14.86, 37.87, -110.52), -1.0, Vec3::new(-34.01, 72.85, -31.05), east, false),
		] {
			let target = eye + way * 0.996_8 + Vec3::NEG_Y * 0.079_7;
			let camera = crate::render::camera::CameraSpec::LookAt { eye: eye.to_array(), target: target.to_array(), fov: 70.0 }.place(None, 1920, 1080);
			let bounds = specks.way().bounds(&Affine3A { translation: at.into(), ..lean(leans) }, specks.size);
			assert_eq!(Culler::new(&camera, 1920.0 / 1080.0).in_frustum(bounds), counted, "at {at} from {eye} looking {way}");
		}
	}

	#[test]
	fn sky_triangles_are_counted_across_the_pass() {
		for (fov, sun, draws, triangles) in [(20.0, 0.0, 1, 9), (20.0, 21.0, 2, 10), (70.0, 0.0, 3, 28), (70.0, 21.0, 4, 29)] {
			let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov }.place(None, 1920, 1080);
			assert_eq!(sky(&camera, 16.0 / 9.0, Vec3::NEG_Z, Vec3::Z, (sun, 0.0)), Count { draws, triangles }, "fov {fov}, sun {sun}");
		}
	}

	#[test]
	fn an_atmosphere_takes_the_skys_place() {
		for (atmosphere, sky_draws) in [(false, true), (true, false)] {
			let mut dom = rbx_dom_weak::WeakDom::new(InstanceBuilder::new("DataModel"));
			let root = dom.root_ref();
			dom.insert(root, InstanceBuilder::new("Workspace").with_child(InstanceBuilder::new("Part")));
			let lighting = dom.insert(root, InstanceBuilder::new("Lighting"));
			if atmosphere {
				dom.insert(lighting, InstanceBuilder::new("Atmosphere").with_property("Density", 0.0f32));
			}
			let document = crate::scene::load::Document::new(dom);
			let scene = crate::scene::extract::extract(&document);
			let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
			let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&state) });
			let view = view(&Analysis::new(&scene, &document, &assets, &CostOptions::default()));
			assert_eq!(view.passes.get(&Pass::Sky).is_some_and(|sky| sky.draws > 0), sky_draws, "atmosphere {atmosphere}");
		}
	}

	/// What a camera at `eye` looking along -Z counts of `parts` in a Workspace with `effects` in its Lighting.
	fn seen_from(eye: Vec3, parts: Vec<InstanceBuilder>, effects: Vec<InstanceBuilder>) -> ViewCost {
		// (Unified: Glass draws twice at any quality)
		seen_at(5, None, eye, parts, effects)
	}

	/// [`seen_from`] under a Lighting.Technology, at a quality level or the preset's own.
	fn seen_at(technology: u32, quality: Option<u32>, eye: Vec3, parts: Vec<InstanceBuilder>, effects: Vec<InstanceBuilder>) -> ViewCost {
		let options = CostOptions { quality, ..Default::default() };
		let mut dom = rbx_dom_weak::WeakDom::new(InstanceBuilder::new("DataModel"));
		let root = dom.root_ref();
		dom.insert(root, InstanceBuilder::new("Workspace").with_children(parts));
		dom.insert(root, InstanceBuilder::new("Lighting").with_property("Technology", rbx_dom_weak::types::Enum::from_u32(technology)).with_children(effects));
		let document = crate::scene::load::Document::new(dom);
		let scene = crate::scene::extract::extract(&document);
		let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state) });
		let camera = crate::render::camera::CameraSpec::LookAt { eye: eye.to_array(), target: (eye - Vec3::Z).to_array(), fov: 70.0 }.place(None, 1920, 1080);
		Analysis::new(&scene, &document, &assets, &options).view("test", &camera, 1920.0 / 1080.0, &options)
	}

	fn block_at(size: Vec3, position: Vec3, transparency: f32) -> InstanceBuilder {
		InstanceBuilder::new("Part")
			.with_property("Size", rbx_dom_weak::types::Vector3::new(size.x, size.y, size.z))
			.with_property("Transparency", transparency)
			.with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(position)))
	}

	/// Studio 0.751, local Texture. The first visible view has the same
	/// two draws and fourteen triangles as the next, after any of four leads.
	#[test]
	fn a_local_texture_draws_on_the_first_view_of_its_block() {
		let options = CostOptions { quality: Some(21), ..Default::default() };
		let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state) });
		for (transparency, attached) in [(1.0f32, false), (1.0, true), (0.0, false), (0.0, true)] {
			let mut model = ModelBuilder::new("Tile");
			let block = model.part(&PartSpec { size: Vec3::splat(6.0), transparency, ..Default::default() });
			let face = || InstanceBuilder::new("Texture").with_property("Texture", "rbxasset://textures/gradient.png").with_property("Face", Enum::from_u32(5));
			if attached {
				model.child(block, face());
			}
			let mut doc = model.into_document();
			let mut history = BlockHistory::default();
			let mut count = |doc: &Document, x: f32| {
				let camera = crate::render::camera::CameraSpec::LookAt { eye: [x, 0.0, 24.0], target: [x, 0.0, 0.0], fov: 70.0 }.place(None, 1280, 720);
				let analysis = Analysis::new(&crate::scene::extract::extract(doc), doc, &assets, &options);
				let view = analysis.view_with_culler("tile", &camera, 16.0 / 9.0, &options, Some(&mut history)).0;
				(world_draws(&view), view.batches.iter().map(|b| b.triangles).sum::<u64>())
			};
			assert_eq!(count(&doc, 200.0), (0, 0));
			doc.dom.get_by_ref_mut(block).unwrap().properties.insert(rbx_dom_weak::ustr("Transparency"), 0.0f32.into());
			if !attached {
				doc.dom.insert(block, face());
			}
			assert_eq!(count(&doc, 200.0), (0, 0));
			assert_eq!(count(&doc, 0.0), (2, 14));
			assert_eq!(count(&doc, 0.0), (2, 14));
		}
	}

	fn wedge_at(position: Vec3, transparency: f32) -> InstanceBuilder {
		block_at(Vec3::splat(3.0), position, transparency).with_property("Shape", rbx_dom_weak::types::Enum::from_u32(3))
	}

	fn billboard_at(position: Vec3, on_top: bool) -> InstanceBuilder {
		let frame = InstanceBuilder::new("Frame")
			.with_property("Size", rbx_dom_weak::types::UDim2::new(rbx_dom_weak::types::UDim::new(1.0, 0), rbx_dom_weak::types::UDim::new(1.0, 0)))
			.with_property("BorderSizePixel", 0i32);
		let gui = InstanceBuilder::new("BillboardGui")
			.with_property("Size", rbx_dom_weak::types::UDim2::new(rbx_dom_weak::types::UDim::new(3.0, 0), rbx_dom_weak::types::UDim::new(3.0, 0)))
			.with_property("AlwaysOnTop", on_top)
			.with_child(frame);
		block_at(Vec3::ONE, position, 1.0).with_child(gui)
	}

	/// Client 0.751: a world GUI between two translucent blocks adds its own draw and, unless on top,
	/// splits theirs. Detaching its part leaves Adornee set but removes both extra draws.
	#[test]
	fn world_guis_follow_their_parts_out_of_the_world() {
		use rbx_dom_weak::types::{UDim, UDim2, Vector2};

		let seen = |class: &str, mode: &str| {
			let mut model = ModelBuilder::new("World");
			let eye = Vec3::new(72.0, 40032.0, 110.0);
			let block = |x: f32, depth: f32, alpha: f32| block_at(Vec3::new(6.0, 4.0, 1.0), eye + Vec3::new(x, 0.0, -depth), alpha);
			model.child(model.model, block(0.0, 28.0, 0.6));
			model.child(model.model, block(0.0, 32.0, 0.6));
			let part = model.child(model.model, block(if mode == "side" { 22.0 } else { 0.0 }, 30.0, 1.0));
			let player = model.child(model.model, InstanceBuilder::new("PlayerGui"));
			let gui = model.child(if mode == "parent" { part } else { player }, InstanceBuilder::new(class));
			if !matches!(mode, "nil" | "parent") {
				model.set(gui, "Adornee", part);
			}
			model.set(gui, "AlwaysOnTop", mode == "top");
			model.set(gui, "MaxDistance", match mode {
				"far" => 24.0f32,
				"side" => 33.0,
				_ => 100.0,
			});
			if class == "BillboardGui" {
				model.set(gui, "Size", UDim2::new(UDim::new(0.0, 100), UDim::new(0.0, 64)));
			} else {
				model.set(gui, "CanvasSize", Vector2::new(100.0, 64.0));
				model.set(gui, "SizingMode", Enum::from_u32(0));
				model.set(gui, "Face", Enum::from_u32(if mode == "back" { 5 } else { 2 }));
			}
			let full = UDim::new(1.0, 0);
			model.child(gui, InstanceBuilder::new("Frame").with_property("Size", UDim2::new(full, full)).with_property("BorderSizePixel", 0i32));
			let mut document = model.into_document();
			if mode == "detached" {
				document.dom.transfer_within(part, Ref::none());
				assert_eq!(props::reference(document.dom.get_by_ref(gui).unwrap(), "Adornee"), Some(part));
				assert!(document.dom.get_by_ref(part).unwrap().parent().is_none());
			}
			let camera = crate::render::camera::CameraSpec::LookAt { eye: eye.to_array(), target: (eye - Vec3::Z).to_array(), fov: 70.0 }.place(None, 1280, 720);
			let view = analyze_document(document).0.view("test", &camera, 1280.0 / 720.0, &CostOptions { quality: Some(21), ..Default::default() });
			[Pass::Opaque, Pass::Ui].map(|pass| view.passes.get(&pass).map_or((0, 0), |count| (count.draws, count.triangles)))
		};
		let hidden = [(1, 24), (0, 0)];
		let shown = [(2, 24), (1, 2)];
		for class in ["BillboardGui", "SurfaceGui"] {
			for mode in ["explicit", "parent"] {
				assert_eq!(seen(class, mode), shown, "{class} {mode}");
			}
			assert_eq!(seen(class, "top"), [(1, 24), (1, 2)], "{class} on top");
			for mode in ["nil", "far", "detached"] {
				assert_eq!(seen(class, mode), hidden, "{class} {mode}");
			}
		}
		assert_eq!(seen("BillboardGui", "side"), shown);
		assert_eq!(seen("SurfaceGui", "side"), hidden);
		assert_eq!(seen("SurfaceGui", "back"), hidden);
	}

	/// Client 0.751: a wall that hides a part hides neither a BillboardGui nor a SurfaceGui behind it.
	#[test]
	fn no_wall_hides_a_gui() {
		let seen = |parts: Vec<InstanceBuilder>| {
			let view = seen_from(Vec3::ZERO, parts, Vec::new());
			[Pass::Opaque, Pass::Ui].map(|pass| view.passes.get(&pass).map_or((0, 0), |count| (count.draws, count.triangles)))
		};
		let far = Vec3::new(0.0, 0.0, -20.0);
		let sign = || {
			let sides = |scale: f32| rbx_dom_weak::types::UDim2::new(rbx_dom_weak::types::UDim::new(scale, 0), rbx_dom_weak::types::UDim::new(scale, 0));
			let frame = InstanceBuilder::new("Frame").with_property("Size", sides(1.0)).with_property("BorderSizePixel", 0i32);
			// (Enum.NormalId.Back, the face towards the camera)
			block_at(Vec3::ONE, far, 1.0).with_child(InstanceBuilder::new("SurfaceGui").with_property("Face", rbx_dom_weak::types::Enum::from_u32(2)).with_child(frame))
		};
		let wall = || block_at(Vec3::new(60.0, 40.0, 0.5), Vec3::new(0.0, 0.0, -10.0), 0.0);
		assert_eq!(seen(vec![wall(), block_at(Vec3::ONE, far, 0.0)]), [(1, 12), (0, 0)], "the wall hides a block");
		assert_eq!(seen(vec![wall(), billboard_at(far, false)]), [(1, 12), (1, 2)], "not a billboard");
		assert_eq!(seen(vec![wall(), sign()]), [(1, 12), (1, 2)], "nor a sign");
	}

	/// How far past the view's edge a BillboardGui's middle stands as client 0.751 draws it no more, by its Size, the camera's tilt and
	/// the depth.
	#[test]
	fn a_billboard_leaves_the_view_by_the_box_round_its_rectangle_as_it_faces_the_camera() {
		let aspect = 1920.0 / 1080.0;
		// (Size, degrees the camera looks down, studs ahead, right of the view, above and below it)
		let left: [([f32; 4], f32, f32, [f32; 3]); 11] = [
			([10.0, 0.0, 10.0, 0.0], 0.0, 25.0, [5.0, 5.0, 5.0]),
			([10.0, 0.0, 10.0, 0.0], 15.0, 10.0, [8.1, 6.1, 5.0]),
			([10.0, 0.0, 10.0, 0.0], 45.0, 60.0, [11.3, 5.0, 5.0]),
			([44.0, 0.0, 4.6, 0.0], 0.0, 10.0, [22.0, 2.3, 2.3]),
			([44.0, 0.0, 4.6, 0.0], 15.0, 25.0, [23.4, 2.8, 2.3]),
			([4.0, 0.0, 20.0, 0.0], 15.0, 10.0, [8.2, 12.2, 10.0]),
			([4.0, 0.0, 20.0, 0.0], 45.0, 25.0, [14.4, 10.0, 10.0]),
			([0.0, 260.0, 0.0, 128.0], 0.0, 60.0, [10.2, 5.0, 4.9]),
			([0.0, 260.0, 0.0, 128.0], 15.0, 25.0, [5.5, 2.5, 2.1]),
			([0.0, 260.0, 0.0, 128.0], 45.0, 60.0, [16.3, 5.0, 5.0]),
			([0.0, 20.0, 0.0, 20.0], 0.0, 25.0, [0.3, 0.3, 0.3]),
		];
		for (size, down, ahead, past) in left {
			let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: Vec3::new(0.0, -down.to_radians().sin(), -down.to_radians().cos()).to_array(), fov: 70.0 }.place(None, 1920, 1080);
			let culler = Culler::measured(&camera, aspect);
			let tall = ahead * 35f32.to_radians().tan();
			for ((way, edge), past) in [(Vec3::X, tall * aspect), (Vec3::Y, tall), (Vec3::NEG_Y, tall)].into_iter().zip(past) {
				let drawn = |past: f32| {
					let anchor = camera.world.transform_point3(way * (edge + past) - Vec3::Z * ahead);
					let gui = crate::scene::guis::BillboardGui { anchor, half_axes: [Vec3::ZERO; 3], size, size_offset: [0.0; 2], camera_offset: Vec3::ZERO, extents_offset: Vec3::ZERO, world_offset: Vec3::ZERO };
					culler.in_frustum(facing(&gui, None, &camera, TALL).1)
				};
				assert_eq!([past - 0.15, past + 0.15].map(drawn), [true, false], "{size:?} {down} degrees down, {ahead} ahead, {way}");
			}
		}
	}

	/// Client 0.751, looking 15 degrees down. A raised sign can still draw well past the right edge.
	#[test]
	fn a_raised_billboard_keeps_the_margin_of_its_fitted_text() {
		use rbx_dom_weak::types::{UDim, UDim2, Vector3};
		let down = 15f32.to_radians();
		let look = Vec3::new(0.0, -down.sin(), -down.cos());
		let studs = |x, y| UDim2::new(UDim::new(x, 0), UDim::new(y, 0));
		let label = |text: &str| InstanceBuilder::new("TextLabel").with_property("Size", studs(1.0, 1.0))
			.with_property("BackgroundTransparency", 1.0f32).with_property("Text", text)
			.with_property("TextScaled", true).with_property("TextWrapped", true);
		let drawn = |height: u32, anchor: Vec3, rise: f32, tall: f32, object: InstanceBuilder| {
			let mut model = ModelBuilder::new("World");
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(anchor), transparency: 1.0, ..Default::default() });
			let gui = InstanceBuilder::new("BillboardGui").with_property("Size", studs(17.0, tall))
				.with_property("StudsOffsetWorldSpace", Vector3::new(0.0, rise, 0.0)).with_child(object);
			model.child(part, gui);
			let mut analysis = analyze(model).0;
			analysis.tall = height as f32;
			let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: look.to_array(), fov: 70.0 }.place(None, height * 16 / 9, height);
			let ui = analysis.view("down", &camera, 16.0 / 9.0, &CostOptions::default()).passes.get(&Pass::Ui).copied().unwrap_or_default();
			(ui.draws, ui.triangles)
		};
		// 34 studs ahead and 7.3 up. The last sighting in ten bisections was 21.59 studs past the edge for text
		// and 6.89 for a frame. Check two positions of each search (the text estimate is still short by 0.15).
		let at = |past: f32| look * 34.0 + Vec3::X * (34.0 * 35f32.to_radians().tan() * 16.0 / 9.0 + past);
		let frame = || InstanceBuilder::new("Frame").with_property("Size", studs(1.0, 1.0)).with_property("BorderSizePixel", 0i32);
		assert_eq!([21.2273, 21.7051].map(|past| drawn(720, at(past), 7.3, 2.6, label("Echo Relay"))), [(1, 18), (0, 0)]);
		assert_eq!([6.8925, 7.0120].map(|past| drawn(720, at(past), 7.3, 2.6, frame())), [(1, 2), (0, 0)]);
		let inset = label("Echo Relay").with_property("Position", UDim2::new(UDim::new(0.0, 1), UDim::new(0.0, 0)));
		assert_eq!(drawn(720, at(21.2273), 7.3, 2.6, inset), (0, 0), "a label placed in pixels keeps its previous box");
		// A second view, 15 glyphs on two lines, each drawn five times. Losing the sign cost 1 draw and 150 triangles.
		let two_lines = || label("Blue sky\nLanterns").with_property("TextStrokeTransparency", 0.15f32);
		let anchor = Vec3::new(55.54675, -8.24514, -23.01471);
		assert_eq!([360, 720, 1080].map(|height| drawn(height, anchor, 7.6, 5.2, two_lines())), [(1, 150), (0, 0), (0, 0)]);
	}

	/// What a BillboardGui draws by its distance in client 0.751, in a view of 1280 x 720: as large in this one of 1,080, half as far again.
	#[test]
	fn a_billboards_studs_are_as_many_pixels_as_the_view_shows_of_them() {
		use rbx_dom_weak::types::{ContentId, Rect, UDim, UDim2, Vector2};
		let studs = |across: f32, down: f32| UDim2::new(UDim::new(across, 0), UDim::new(down, 0));
		let drawn = |size: [f32; 2], away: f32, object: InstanceBuilder| {
			let mut model = ModelBuilder::new("World");
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -1.5 * away)), transparency: 1.0, ..Default::default() });
			model.child(part, InstanceBuilder::new("BillboardGui").with_property("Size", studs(size[0], size[1])).with_child(object));
			let count = view_north(&analyze(model).0).passes.get(&Pass::Ui).copied().unwrap_or_default();
			(count.draws, count.triangles)
		};
		// an image of a picture of 128 x 128, .3 and .9 of 3.5 studs, 30 studs off: 18 and 54 pixels
		let sliced = |share: f32, center: [f32; 4], scale: f32| {
			let image = InstanceBuilder::new("ImageLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", studs(share, share)).with_property("Image", ContentId::from("rbxassetid://1"));
			let image = image.with_property("ImageRectSize", Vector2::new(128.0, 128.0)).with_property("ScaleType", Enum::from_u32(1)).with_property("SliceScale", scale);
			drawn([3.5; 2], 30.0, image.with_property("SliceCenter", Rect::new(Vector2::new(center[0], center[1]), Vector2::new(center[2], center[3]))))
		};
		for (center, triangles) in [
			([0.0, 0.0, 0.0, 0.0], 2),
			([20.0, 20.0, 40.0, 40.0], 8),
			([64.0, 64.0, 192.0, 192.0], 2),
			([0.0, 64.0, 0.0, 192.0], 4),
			([64.0, 0.0, 192.0, 0.0], 4),
			([10.0, 10.0, 246.0, 246.0], 8),
			([0.0, 0.0, 256.0, 256.0], 2),
			([128.0, 128.0, 128.0, 128.0], 2),
		] {
			assert_eq!([0.3, 0.9].map(|share| sliced(share, center, 1.0)), [(1, triangles); 2], "{center:?}");
		}
		assert_eq!([0.1, 0.5, 2.0].map(|scale| sliced(0.9, [64.0, 64.0, 192.0, 192.0], scale)), [(1, 8), (1, 8), (1, 2)], "SliceScale");
		// an outlined TextScaled text that fills 8 studs by so many: one draw while its letters are small
		let text = || {
			let label = InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", studs(1.0, 1.0)).with_property("Text", "Hx").with_property("TextScaled", true);
			label.with_child(InstanceBuilder::new("UIStroke").with_property("Thickness", 1.0f32))
		};
		for (down, draws) in [(1.0, [2, 1, 1, 1, 1]), (2.0, [2, 2, 1, 1, 1]), (4.0, [2, 2, 2, 1, 1])] {
			assert_eq!([10.0, 20.0, 40.0, 80.0, 160.0].map(|away| drawn([8.0, down], away, text())), draws.map(|draws| (draws, 8)), "{down} studs down");
		}
		// the pixels of 4 studs at 10, 30, 60 and 200 (AbsoluteSize, 1280 x 720)
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov: 70.0 }.place(None, 1280, 720);
		let pixels = |away: f32| {
			let gui = crate::scene::guis::BillboardGui { anchor: Vec3::NEG_Z * away, half_axes: [Vec3::ZERO; 3], size: [4.0, 0.0, 4.0, 0.0], size_offset: [0.0; 2], camera_offset: Vec3::ZERO, extents_offset: Vec3::ZERO, world_offset: Vec3::ZERO };
			(4.0 / facing(&gui, None, &camera, 720.0).2).round() as i32
		};
		assert_eq!([10.0, 30.0, 60.0, 200.0].map(pixels), [206, 69, 34, 10]);
	}

	#[test]
	fn the_draws_of_a_billboard_are_found_by_a_pixels_size() {
		// three draws nearer than .05 studs a pixel, two to .06, one of other triangles from there on
		let steps = by_pixel(|pixel| if pixel < 0.05 { vec![2, 2, 2] } else if pixel < 0.06 { vec![4, 2] } else { vec![6] });
		assert_eq!(steps.iter().map(|step| step.1.clone()).collect::<Vec<_>>(), [vec![2, 2, 2], vec![4, 2], vec![6]]);
		for (step, from) in steps.iter().zip([PIXELS[0], 0.05, 0.06]) {
			assert!((from..=from * 1.02).contains(&step.0), "{} for {from}", step.0);
		}
		assert_eq!(by_pixel(|_| vec![2]).len(), 1);
	}

	/// How many pixels past the view's edges the middle of a BillboardGui that holds a text stands as client 0.751 draws it no more.
	#[test]
	fn a_text_in_a_billboard_leaves_the_view_long_after_its_rectangle() {
		use rbx_dom_weak::types::{Enum, Font, FontStyle, FontWeight, UDim, UDim2, Variant, Vector2};

		// (the GUI's size, what its text is given, how far the client drew)
		type Row<'a> = ([i32; 2], Vec<(&'a str, Variant)>, [i32; 4]);
		// how far its middle stands past the left, right, upper and lower edge, for one object in a GUI of so many pixels
		let past = |size: [i32; 2], object: InstanceBuilder| {
			let ahead = 34.0;
			let pixel = 2.0 * ahead * 35f32.to_radians().tan() / 1080.0;
			let edges = [(Vec3::NEG_X, 960.0), (Vec3::X, 960.0), (Vec3::Y, 540.0), (Vec3::NEG_Y, 540.0)];
			let dom = rbx_dom_weak::WeakDom::new(InstanceBuilder::new("BillboardGui").with_child(object));
			let root = dom.root_ref();
			let document = crate::scene::load::Document::new(dom);
			let runs = gui_runs(&document, root, &Area::canvas(size.map(|pixels| pixels as f32), &Pictures::default()).of_billboard());
			let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov: 70.0 }.place(None, 1920, 1080);
			let culler = Culler::measured(&camera, 1920.0 / 1080.0);
			edges.map(|(way, edge)| {
				let drawn = |past: f32| {
					let anchor = way * ((edge + past) * pixel) - Vec3::Z * ahead;
					let gui = crate::scene::guis::BillboardGui { anchor, half_axes: [Vec3::ZERO; 3], size: [0.0, size[0] as f32, 0.0, size[1] as f32], size_offset: [0.0; 2], camera_offset: Vec3::ZERO, extents_offset: Vec3::ZERO, world_offset: Vec3::ZERO };
					culler.in_frustum(facing(&gui, shown(&runs, &[], false), &camera, TALL).1)
				};
				(-40..600).rev().find(|&past| drawn(past as f32)).unwrap_or(-40)
			})
		};
		let full = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
		let frame = || InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", full);
		assert!(past([300, 100], frame()).into_iter().zip([149i32, 149, 49, 49]).all(|(ours, client)| (ours - client).abs() <= 1), "a frame goes by its rectangle");
		let text = |set: Vec<(&str, Variant)>| {
			let family = Font { family: "rbxasset://fonts/families/GothamSSm.json".into(), weight: FontWeight::Bold, style: FontStyle::Normal, cached_face_id: None };
			let label = InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Text", "Echo Relay").with_property("FontFace", family);
			set.into_iter().fold(label.with_property("Size", full), |label, (name, value)| label.with_property(name, value))
		};
		let size = |pixels: f32| ("TextSize", Variant::from(pixels));
		let rows: [Row<'_>; 11] = [
			([300, 100], vec![size(8.0)], [67, 69, 54, 48]),
			([300, 100], vec![size(20.0)], [113, 120, 84, 70]),
			([300, 100], vec![size(40.0)], [190, 207, 135, 108]),
			([900, 100], vec![size(40.0)], [190, 206, 135, 108]),
			([300, 100], vec![size(90.0)], [384, 418, 260, 206]),
			([300, 100], vec![size(40.0), ("Text", "E".into())], [98, 121, 133, 106]),
			([300, 100], vec![size(40.0), ("TextXAlignment", Enum::from_u32(0).into())], [137, 260, 135, 108]),
			([300, 100], vec![size(40.0), ("TextYAlignment", Enum::from_u32(0).into())], [190, 207, 105, 138]),
			([900, 16], vec![("TextScaled", true.into())], [165, 160, 157, 148]),
			([900, 39], vec![("TextScaled", true.into())], [236, 242, 192, 171]),
			([900, 90], vec![("TextScaled", true.into())], [392, 421, 269, 217]),
		];
		for (gui, set, client) in rows {
			let ours = past(gui, text(set.clone()));
			assert!(ours.into_iter().zip(client).all(|(ours, client)| (ours - client).abs() <= 12), "{set:?} in {gui:?}: {ours:?}, client {client:?}");
		}
		// as large as its letters it stands about its AnchorPoint
		let hung = |aside: i32| {
			let place = UDim2::new(UDim::new(0.5, aside), UDim::new(0.5, 0));
			let none = UDim2::new(UDim::new(0.0, 0), UDim::new(0.0, 0));
			past([300, 100], text(vec![size(40.0), ("Size", none.into()), ("AutomaticSize", Enum::from_u32(3).into()), ("AnchorPoint", Vector2::new(0.5, 0.5).into()), ("Position", place.into())]))
		};
		let filling = past([300, 100], text(vec![size(40.0)]));
		assert_eq!(hung(0), filling);
		assert!(hung(-100).into_iter().zip([filling[0] - 100, filling[1] + 100, filling[2], filling[3]]).all(|(aside, filling)| (aside - filling).abs() <= 1), "{:?}, {filling:?}", hung(-100));
		// two draws go together, by the box round both (`gui_box`): a frame's sides and its text's top and bottom
		let stroke = |thickness: f32| InstanceBuilder::new("UIStroke").with_property("Thickness", thickness);
		for (object, client) in [
			(frame().with_child(text(vec![size(20.0)])), [149, 149, 84, 70]),
			(frame().with_child(stroke(10.0)), [159, 159, 60, 59]),
			(text(vec![size(20.0)]).with_child(stroke(12.0)), [113, 120, 84, 70]),
			(text(vec![size(40.0)]).with_child(stroke(2.0)), [190, 207, 135, 108]),
		] {
			let ours = past([300, 100], object);
			assert!(ours.into_iter().zip(client).all(|(ours, client): (i32, i32)| (ours - client).abs() <= 6), "{ours:?}, client {client:?}");
		}
	}

	#[test]
	fn see_through_things_out_of_view_part_a_run_while_their_cell_is_in_view() {
		// eight cards 20 to 34 studs ahead, in the cell of the world from X 0 to 128 and Z -128 to 0
		let eye = Vec3::new(64.0, 32.0, 0.0);
		let cards = |more: Vec<InstanceBuilder>| {
			let mut parts: Vec<InstanceBuilder> = (0..8).map(|i| block_at(Vec3::new(3.0, 3.0, 0.2), eye + Vec3::new((i as f32 - 4.0) * 2.0, 0.0, -20.0 - 2.0 * i as f32), 0.5)).collect();
			parts.extend(more);
			opaque(&seen_from(eye, parts, Vec::new())).draws
		};
		let ahead = |side: f32, depth: f32| eye + Vec3::new(side, 0.0, -depth);
		assert_eq!(cards(vec![]), 1);
		assert_eq!(cards(vec![wedge_at(ahead(20.0, 27.0), 0.5)]), 3, "one in view among them");
		assert_eq!(cards(vec![wedge_at(ahead(50.0, 27.0), 0.5)]), 2, "out of view, in their cell");
		assert_eq!(cards(vec![wedge_at(ahead(70.0, 27.0), 0.5)]), 1, "out of view, alone in the next cell");
		assert_eq!(cards(vec![wedge_at(ahead(70.0, 27.0), 0.5), block_at(Vec3::ONE, ahead(66.0, 100.0), 1.0)]), 2, "with an invisible part of that cell in view");
		assert_eq!(cards(vec![wedge_at(ahead(56.0, 40.0), 0.5)]), 1, "out of view, behind them all");
		let wall = block_at(Vec3::new(24.0, 24.0, 0.5), ahead(20.0, 12.0), 0.0);
		assert_eq!(cards(vec![wedge_at(ahead(30.0, 27.0), 0.5), wall]), 1 + 2, "hidden behind a wall");
		// what is not in their list
		let glass = |side: f32| wedge_at(ahead(side, 27.0), 0.5).with_property("Material", rbx_dom_weak::types::Enum::from_u32(GLASS));
		assert_eq!([cards(vec![glass(20.0)]), cards(vec![glass(50.0)])], [1 + 2, 1], "refracting Glass");
		let character = InstanceBuilder::new("Model").with_children([InstanceBuilder::new("Humanoid"), wedge_at(ahead(20.0, 27.0), 0.5).with_name("HumanoidRootPart")]);
		assert_eq!(cards(vec![character]), 1, "a character's see-through part");
		// Glass that draws once (Future at quality 21) is in a list of its own no less
		let at = |more: Vec<InstanceBuilder>, material: u32, far: f32| {
			let mut parts: Vec<InstanceBuilder> = (0..8).map(|i| block_at(Vec3::new(4.0, 4.0, 0.2), eye + Vec3::new(i as f32 - 4.0, 0.0, -20.0 - 2.0 * i as f32), 0.5).with_property("Material", rbx_dom_weak::types::Enum::from_u32(material))).collect();
			parts.extend(more);
			let field = InstanceBuilder::new("DepthOfFieldEffect").with_property("FocusDistance", 5f32).with_property("InFocusRadius", 2f32).with_property("FarIntensity", far);
			opaque(&seen_at(4, Some(21), eye, parts, vec![field]))
		};
		let ball = |material: u32| wedge_at(ahead(0.0, 27.0), 0.5).with_property("Material", rbx_dom_weak::types::Enum::from_u32(material));
		let wedge = 10;
		for far in [0.0, 0.5] {
			let (once, twice) = (|draws: u32| Count { draws: draws as u64, triangles: 96 }, |draws: u32, more: u64| Count { draws: draws as u64, triangles: 96 + more });
			assert_eq!(at(vec![], GLASS, far), once(1), "far {far}");
			assert_eq!(at(vec![ball(GLASS)], GLASS, far), twice(3, wedge), "Glass among Glass, far {far}");
			let blurred = if far > 0.0 { 2 } else { 1 };
			assert_eq!(at(vec![ball(WOOD)], GLASS, far), twice(1 + blurred, wedge * blurred as u64), "Wood among Glass, far {far}");
		}
		assert_eq!(at(vec![ball(GLASS)], WOOD, 0.0), Count { draws: 2, triangles: 96 + wedge }, "Glass among Wood");
		assert_eq!([cards(vec![billboard_at(ahead(20.0, 27.0), false)]), cards(vec![billboard_at(ahead(20.0, 27.0), true)])], [2, 1], "a billboard, and one on top of everything");
		// a beam and an emitter: hidden behind a wall they part the cards too, out of view they don't
		let beam = |side: f32| {
			let end = |x: f32| InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(x, 0.0, 0.0))));
			let (from, to) = (end(-0.5), end(0.5));
			let beam = InstanceBuilder::new("Beam").with_property("Attachment0", from.referent()).with_property("Attachment1", to.referent());
			block_at(Vec3::ONE, ahead(side, 27.0), 1.0).with_children([from, to, beam])
		};
		let emitter = |side: f32| {
			let emitter = InstanceBuilder::new("ParticleEmitter")
				.with_property("Rate", 20f32)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(2.0, 2.0))
				.with_property("Speed", rbx_dom_weak::types::NumberRange::new(0.0, 0.0));
			block_at(Vec3::ONE, ahead(side, 27.0), 1.0).with_child(emitter)
		};
		let wall = || block_at(Vec3::new(24.0, 24.0, 0.5), ahead(20.0, 12.0), 0.0);
		assert_eq!([cards(vec![beam(30.0), wall()]), cards(vec![beam(50.0)])], [1 + 2, 1], "a beam");
		assert_eq!([cards(vec![emitter(30.0), wall()]), cards(vec![emitter(50.0)])], [1 + 2, 1], "an emitter");
	}

	/// Four alike cards 20 to 30 studs ahead, and a thing whose part's SpecialMesh lies elsewhere: it sorts by the mesh, wherever the part
	/// is (client 0.751: a Decal, a Texture and a see-through Sphere, the mesh 25 studs ahead among eight cards, and 35 and 15).
	#[test]
	fn see_through_things_sort_by_the_mesh_they_are_on() {
		let number = rbx_dom_weak::types::Enum::from_u32;
		let draws = |class: Option<&str>, part: f32, mesh: f32| {
			let mut parts: Vec<InstanceBuilder> = [20.0f32, 23.0, 27.0, 30.0].iter().map(|depth| block_at(Vec3::new(3.0, 3.0, 0.2), Vec3::new(-6.0, 0.0, -depth), 0.5)).collect();
			let special = InstanceBuilder::new("SpecialMesh")
				.with_property("MeshType", number(if class.is_some() { mesh_type::BRICK } else { mesh_type::SPHERE }))
				.with_property("Offset", rbx_dom_weak::types::Vector3::new(0.0, 0.0, part - mesh));
			let holder = block_at(Vec3::splat(2.0), Vec3::new(6.0, 0.0, -part), if class.is_some() { 1.0 } else { 0.5 }).with_child(special);
			parts.push(match class {
				Some(class) => holder.with_child(InstanceBuilder::new(class).with_property("Texture", "rbxassetid://1").with_property("Face", number(2))),
				None => holder,
			});
			opaque(&seen_from(Vec3::ZERO, parts, Vec::new())).draws
		};
		for class in [Some("Decal"), Some("Texture"), None] {
			assert_eq!([(25.0, 25.0), (35.0, 25.0), (15.0, 25.0)].map(|(part, mesh)| draws(class, part, mesh)), [3; 3], "{class:?} among the cards");
			assert_eq!([(25.0, 35.0), (35.0, 35.0), (25.0, 15.0)].map(|(part, mesh)| draws(class, part, mesh)), [2; 3], "{class:?} behind or before them");
		}
	}

	#[test]
	fn a_far_blur_draws_see_through_things_by_where_they_lie_in_it() {
		// in focus to 30 studs
		let field = |far: f32| {
			vec![
				InstanceBuilder::new("DepthOfFieldEffect")
					.with_property("FocusDistance", 20.0f32)
					.with_property("InFocusRadius", 10.0f32)
					.with_property("FarIntensity", far)
					.with_property("NearIntensity", 0.75f32),
			]
		};
		let drawn = |size: Vec3, transparency: f32, ahead: f32, far: f32| opaque(&seen_from(Vec3::ZERO, vec![block_at(size, Vec3::new(0.0, 0.0, -ahead), transparency)], field(far)));
		let (once, twice) = (Count { draws: 1, triangles: 12 }, Count { draws: 2, triangles: 24 });
		// (client 0.751: a 2-stud block drew twice from 28.27 to 199.31 studs)
		let cube = Vec3::splat(2.0);
		assert_eq!([28.2, 28.35, 199.2, 199.45].map(|ahead| drawn(cube, 0.5, ahead, 0.2)), [once, twice, twice, once]);
		assert_eq!(drawn(cube, 0.5, 60.0, 0.0), once, "no far blur");
		assert_eq!(drawn(cube, 0.0, 60.0, 0.2), once, "opaque");
		// one that reaches farther around its middle than a third of the focus draws twice wherever it stands
		assert_eq!([13.9, 14.2].map(|side| drawn(Vec3::new(side, side, 1.0), 0.5, 5.0, 0.2)), [once, twice]);
		let glass = block_at(cube, Vec3::new(0.0, 0.0, -60.0), 0.5).with_property("Material", rbx_dom_weak::types::Enum::from_u32(GLASS));
		assert_eq!(opaque(&seen_from(Vec3::ZERO, vec![glass], field(0.2))), twice, "refracting Glass draws twice as ever");
		let gui = seen_from(Vec3::ZERO, vec![billboard_at(Vec3::new(0.0, 0.0, -60.0), false)], field(0.2));
		assert_eq!(gui.passes.get(&Pass::Ui).copied().unwrap_or_default(), Count { draws: 2, triangles: 4 });
		// the two lists batch apart: cards in focus and cards where the blur is whole share no draw, and each draws once
		let cards = |depths: &[f32]| {
			let parts = depths.iter().flat_map(|&depth| (0..8).map(move |i| block_at(Vec3::new(3.0, 3.0, 0.2), Vec3::new((i as f32 - 4.0) * 0.5, 0.0, -depth - i as f32 * 0.5), 0.5)));
			opaque(&seen_from(Vec3::ZERO, parts.collect(), field(0.2)))
		};
		assert_eq!(cards(&[15.0]), Count { draws: 1, triangles: 96 });
		assert_eq!(cards(&[15.0, 210.0]), Count { draws: 2, triangles: 192 });
		assert_eq!(cards(&[15.0, 100.0, 210.0]), Count { draws: 2, triangles: 384 });
	}

	/// Client 0.751: eight cards wide enough to be in both lists of a far blur, 20 to 34 or 380 to 394 studs ahead, and one thing among them that is in the
	/// near list alone, or in the far one.
	#[test]
	fn what_draws_in_one_list_of_a_far_blur_parts_the_other_too() {
		let among = |middle: f32, more: Vec<InstanceBuilder>| {
			let mut parts: Vec<InstanceBuilder> = (0..8).map(|i| block_at(Vec3::new(100.0, 100.0, 0.2), Vec3::new(i as f32 - 4.0, 0.0, 7.0 - middle - 2.0 * i as f32), 0.5)).collect();
			parts.extend(more);
			let field = InstanceBuilder::new("DepthOfFieldEffect").with_property("FocusDistance", 100.0f32).with_property("InFocusRadius", 0.0f32).with_property("FarIntensity", 0.5f32);
			let count = opaque(&seen_from(Vec3::ZERO, parts, vec![field]));
			(count.draws, count.triangles)
		};
		for middle in [27.0, 387.0] {
			assert_eq!(among(middle, vec![]), (2, 192), "{middle}");
			assert_eq!(among(middle, vec![wedge_at(Vec3::new(0.0, 0.0, -middle), 0.5)]), (5, 192 + 10), "another thing, {middle}");
			assert_eq!(among(middle, vec![block_at(Vec3::new(4.0, 4.0, 0.2), Vec3::new(0.0, 0.0, -middle), 0.5)]), (3, 192 + 12), "a card alike, {middle}");
		}
	}

	/// 300 particles standing on a part 40 studs wide and deep drew twice from 28.2 studs before the focus ends in client 0.751: from the
	/// corner of the box round them, farther than any of them stands from the part's middle.
	#[test]
	fn an_emitter_reaches_to_the_corner_of_its_particles_box_under_a_far_blur() {
		let twice = |ahead: f32| {
			let emitter = InstanceBuilder::new("ParticleEmitter")
				.with_property("Rate", 300f32)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(1.0, 1.0))
				.with_property("Speed", rbx_dom_weak::types::NumberRange::new(0.0, 0.0));
			let field = InstanceBuilder::new("DepthOfFieldEffect").with_property("FocusDistance", 100f32).with_property("InFocusRadius", 0f32).with_property("FarIntensity", 0.5f32);
			let plate = block_at(Vec3::new(40.0, 0.2, 40.0), Vec3::new(0.0, 0.0, -ahead), 1.0).with_child(emitter);
			seen_from(Vec3::ZERO, vec![plate], vec![field]).passes.get(&Pass::Transparent).copied().unwrap_or_default().draws == 2
		};
		assert_eq!([71.0, 72.4].map(twice), [false, true]);
	}

	/// Client 0.751: a small block 20 studs ahead and one more part of its look, or two of them farther off.
	#[test]
	fn a_batchs_distance_goes_by_the_box_round_its_copies_in_a_cell() {
		let eye = Vec3::new(64.0, 32.0, 64.0);
		let draws = |parts: Vec<InstanceBuilder>| opaque(&seen_from(eye, parts, Vec::new())).draws;
		let small = |side: f32, ahead: f32| block_at(Vec3::splat(4.0), eye + Vec3::new(side, 0.0, -ahead), 0.0);
		let beside = |size: Vec3, offset: Vec3| draws(vec![small(0.0, 20.0), block_at(size, eye + offset, 0.0)]);
		assert_eq!(beside(Vec3::new(2048.0, 16.0, 2048.0), Vec3::new(880.0, -20.0, -869.0)), 1, "a plate under the eye, its middle 1,237 studs away");
		assert_eq!(beside(Vec3::new(400.0, 1.0, 400.0), Vec3::new(0.0, -20.0, -700.0)), 1, "one that begins 500 studs away");
		assert_eq!(beside(Vec3::new(400.0, 2.0, 2.0), Vec3::new(0.0, 0.0, -640.0)), 2, "a bar across the view 639 studs away");
		assert_eq!([(590.0, 610.0), (580.0, 690.0)].map(|(near, far)| draws(vec![small(6.0, near), small(-6.0, far)])), [1, 1], "in one cell of the world");
		assert_eq!(draws(vec![small(6.0, 560.0), small(-6.0, 610.0)]), 2, "in two");
	}

	#[test]
	fn plastic_that_reflects_and_double_sided_meshes_batch_apart() {
		// (client 0.751: a hundred parts, every other one changed)
		let draws = |material: u32, reflectance: [f32; 2]| {
			let parts = reflectance.iter().enumerate().map(|(i, &reflectance)| {
				block_at(Vec3::splat(2.0), Vec3::new(i as f32 * 4.0, 0.0, -20.0), 0.0)
					.with_property("Material", rbx_dom_weak::types::Enum::from_u32(material))
					.with_property("Reflectance", reflectance)
			});
			opaque(&seen_from(Vec3::ZERO, parts.collect(), Vec::new())).draws
		};
		for plastic in [PLASTIC, SMOOTH_PLASTIC] {
			assert_eq!([[0.0, 0.5], [0.0, 0.02], [0.0, 0.01], [0.2, 0.5]].map(|pair| draws(plastic, pair)), [2, 2, 1, 1], "{plastic}");
		}
		assert_eq!(draws(WOOD, [0.0, 0.5]), 1, "other materials");
		let mesh = |side: f32, double_sided: bool| {
			block_at(Vec3::splat(2.0), Vec3::new(side, 0.0, -20.0), 0.0).with_class("MeshPart").with_property("MeshId", "rbxassetid://1").with_property("DoubleSided", double_sided)
		};
		assert_eq!(opaque(&seen_from(Vec3::ZERO, vec![mesh(0.0, false), mesh(4.0, false)], Vec::new())).draws, 1);
		assert_eq!(opaque(&seen_from(Vec3::ZERO, vec![mesh(0.0, false), mesh(4.0, true)], Vec::new())).draws, 2);
	}

	/// Two parts side by side as client 0.751 drew them: surface types split a Plastic batch, face by face.
	#[test]
	fn plastic_with_other_surface_types_batches_apart() {
		const STUDS: u32 = 3;
		const INLET: u32 = 4;
		const WELD: u32 = 2;
		const NEON: u32 = 288;
		let number = rbx_dom_weak::types::Enum::from_u32;
		// (a file that leaves the types out means a Part's defaults, studs on top and inlets below)
		let smoothed = |part: InstanceBuilder| ["Top", "Bottom", "Front", "Back", "Left", "Right"].iter().fold(part, |part, face| part.with_property(format!("{face}Surface").as_str(), number(0)));
		let draws = |material: u32, shape: u32, mesh: Option<(&str, u32)>, faces: [&[(&str, u32)]; 2]| {
			let parts = faces.iter().enumerate().map(|(i, faces)| {
				let part = smoothed(block_at(Vec3::splat(2.0), Vec3::new(i as f32 * 4.0, 0.0, -20.0), 0.0)).with_property("Material", number(material)).with_property("Shape", number(shape));
				let part = faces.iter().fold(part, |part, &(face, kind)| part.with_property(face, number(kind)));
				match mesh {
					Some(("SpecialMesh", kind)) => part.with_child(InstanceBuilder::new("SpecialMesh").with_property("MeshType", number(kind))),
					Some((class, _)) => part.with_child(InstanceBuilder::new(class)),
					None => part,
				}
			});
			opaque(&seen_from(Vec3::ZERO, parts.collect(), Vec::new())).draws
		};
		let smooth: &[(&str, u32)] = &[];
		let studs: &[(&str, u32)] = &[("TopSurface", STUDS)];
		assert_eq!(draws(PLASTIC, 1, None, [smooth, studs]), 2, "studs on one");
		assert_eq!(draws(PLASTIC, 1, None, [studs, studs]), 1, "on both");
		assert_eq!(draws(PLASTIC, 1, None, [studs, &[("FrontSurface", STUDS)]]), 2, "on another face");
		assert_eq!(draws(PLASTIC, 1, None, [studs, &[("TopSurface", STUDS), ("BottomSurface", INLET)]]), 2, "and inlets below");
		assert_eq!(draws(PLASTIC, 1, None, [&[("LeftSurface", WELD)], &[("RightSurface", WELD)]]), 2, "types that look smooth too");
		assert_eq!([0, 2, 3, 4].map(|shape| draws(PLASTIC, shape, None, [smooth, studs])), [2; 4], "a ball, a cylinder and wedges");
		assert_eq!([SMOOTH_PLASTIC, WOOD, NEON].map(|material| draws(material, 1, None, [smooth, studs])), [1; 3], "other materials");
		let special = |kind: u32| Some(("SpecialMesh", kind));
		assert_eq!([mesh_type::BRICK, mesh_type::SPHERE, mesh_type::CYLINDER, mesh_type::WEDGE].map(|kind| draws(PLASTIC, 1, special(kind), [smooth, studs])), [2; 4], "SpecialMeshes that show the surface");
		assert_eq!(draws(PLASTIC, 1, special(mesh_type::HEAD), [smooth, studs]), 1, "a Head");
		assert_eq!(draws(PLASTIC, 1, Some(("BlockMesh", 0)), [smooth, studs]), 1, "a BlockMesh");
		// and the decals on them
		let pictures = |kind: u32| {
			let part = |i: usize| smoothed(block_at(Vec3::splat(2.0), Vec3::new(i as f32 * 4.0, 0.0, -20.0), 0.0)).with_property("Material", number(PLASTIC));
			let decal = || InstanceBuilder::new("Decal").with_property("Texture", "rbxassetid://1").with_property("Face", number(2));
			let parts = vec![part(0).with_child(decal()), part(1).with_property("TopSurface", number(kind)).with_child(decal())];
			opaque(&seen_from(Vec3::ZERO, parts, Vec::new()))
		};
		assert_eq!([0, STUDS].map(pictures), [Count { draws: 2, triangles: 28 }, Count { draws: 4, triangles: 28 }]);
	}

	#[test]
	fn terrain_counts_the_triangles_of_each_generated_mesh() {
		use crate::scene::collision::Triangles;

		let mut model = ModelBuilder::new("Ground");
		model.part(&PartSpec { size: Vec3::ONE, ..Default::default() });
		let (analysis, scene) = analyze(model);
		let mut part = (*scene.parts[0]).clone();
		part.class = "Terrain".into();
		assert_eq!(part_triangles(&part, &analysis.meshes), [12]);

		// Shared corners make the vertex count a poor proxy for the submitted triangles.
		let positions = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0, 1.0]];
		for (path, indices, expected) in [
			("Terrain", vec![0, 2, 1, 1, 2, 3], 2),
			("Terrain#water", vec![0, 2, 1], 1),
			("Terrain#grass", vec![0, 2, 1, 1, 2, 3, 0, 1, 3], 3),
			("Terrain", vec![], 0),
		] {
			part.path = path.into();
			let mesh = Arc::new(Triangles { positions: positions.to_vec(), indices, ..Default::default() });
			part.geometry = Geometry::Collision { mesh, key: 1, initial_size: part.size };
			assert_eq!(part_triangles(&part, &analysis.meshes), [expected], "{path}");
			part.class = "Part".into();
			assert_eq!(part_triangles(&part, &analysis.meshes), [0], "{path}");
			part.class = "Terrain".into();
		}
	}

	/// FileMeshes with a TextureId and no file, which a file's SpecialMesh of any other MeshType opens as ([`crate::scene::load`]), and Heads
	/// without one, side by side in client 0.751.
	#[test]
	fn a_picture_without_a_mesh_draws_a_block_whatever_its_material() {
		const NEON: u32 = 288;
		let number = rbx_dom_weak::types::Enum::from_u32;
		let drawn = |parts: &[(u32, u32)], transparency: f32, picture: &str, decal: bool| {
			let parts = parts.iter().enumerate().map(|(i, &(kind, material))| {
				let mesh = InstanceBuilder::new("SpecialMesh").with_property("MeshType", number(kind)).with_property("TextureId", picture);
				let part = block_at(Vec3::splat(3.0), Vec3::new(i as f32 * 8.0 - 4.0, 0.0, -30.0), transparency).with_property("Material", number(material)).with_child(mesh);
				if decal { part.with_child(InstanceBuilder::new("Decal").with_property("Texture", "rbxassetid://2").with_property("Face", number(2))) } else { part }
			});
			let count = opaque(&seen_from(Vec3::ZERO, parts.collect(), Vec::new()));
			(count.draws, count.triangles)
		};
		let picture = "rbxassetid://1";
		let blocks = |material: u32, transparency: f32| drawn(&[(mesh_type::FILE_MESH, WOOD), (mesh_type::FILE_MESH, material)], transparency, picture, false);
		assert_eq!(drawn(&[(mesh_type::FILE_MESH, WOOD)], 0.0, picture, false), (1, 12));
		assert_eq!([blocks(PLASTIC, 0.0), blocks(GLASS, 0.0), blocks(NEON, 0.5)], [(1, 24); 3]);
		assert_eq!([blocks(GLASS, 0.5), blocks(FORCEFIELD, 0.0), blocks(FORCEFIELD, 0.5)], [(2, 24), (3, 36), (3, 36)], "Glass once, ForceField twice");
		assert_eq!(drawn(&[(mesh_type::FILE_MESH, PLASTIC)], 0.0, picture, true), (2, 24), "with a Decal");
		// a script's keeps its shape, and the picture shows nowhere
		assert_eq!(drawn(&[(mesh_type::HEAD, PLASTIC)], 0.0, picture, false), (1, 846), "a running game's Head");
		// without a picture a Head hides its material too, and draws once in any
		let heads = |material: u32, transparency: f32| drawn(&[(mesh_type::HEAD, WOOD), (mesh_type::HEAD, material)], transparency, "", false);
		assert_eq!([heads(NEON, 0.0), heads(FORCEFIELD, 0.0), heads(FORCEFIELD, 0.5), heads(GLASS, 0.5)], [(1, 1692), (2, 1692), (2, 1692), (2, 1692)]);
	}

	/// What a pyramid and a selected surface draw on an invisible part in client 0.751.
	#[test]
	fn pyramids_and_selected_surfaces_draw() {
		let drawn = |adornments: Vec<InstanceBuilder>| {
			let part = block_at(Vec3::splat(3.0), Vec3::new(0.0, 0.0, -30.0), 1.0).with_children(adornments);
			let count = seen_from(Vec3::ZERO, vec![part], Vec::new()).passes.get(&Pass::Ui).copied().unwrap_or_default();
			(count.draws, count.triangles)
		};
		let pyramid = |sides: i32| InstanceBuilder::new("PyramidHandleAdornment").with_property("Sides", sides);
		assert_eq!([3, 4, 8].map(|sides| drawn(vec![pyramid(sides)])), [(1, 4), (1, 6), (1, 14)]);
		assert_eq!(drawn(vec![InstanceBuilder::new("PyramidHandleAdornment")]), (1, 6));
		let selection = |face: u32| InstanceBuilder::new("SurfaceSelection").with_property("TargetSurface", rbx_dom_weak::types::Enum::from_u32(face));
		assert_eq!([1, 2, 3].map(|face| drawn(vec![selection(face)])), [(4, 48); 3]);
	}

	/// SpecialMesh Heads in client 0.751 with Decals and Textures on several faces.
	#[test]
	fn a_heads_decals_draw_together_whatever_their_faces() {
		let number = rbx_dom_weak::types::Enum::from_u32;
		let drawn = |heads: usize, pictures: &[(&str, &str, u32)]| {
			let heads = (0..heads).map(|i| {
				let pictures = pictures.iter().map(|&(class, image, face)| InstanceBuilder::new(class).with_property("Texture", image).with_property("Face", number(face)));
				let head = InstanceBuilder::new("SpecialMesh").with_property("MeshType", number(mesh_type::HEAD));
				block_at(Vec3::splat(3.0), Vec3::new(i as f32 * 8.0 - 4.0, 0.0, -30.0), 0.0).with_child(head).with_children(pictures)
			});
			let count = opaque(&seen_from(Vec3::ZERO, heads.collect(), Vec::new()));
			(count.draws, count.triangles)
		};
		let (one, other) = ("rbxassetid://1", "rbxassetid://2");
		assert_eq!(drawn(1, &[0, 1, 2, 3, 4, 5].map(|face| ("Decal", one, face))), (2, 7 * 846), "on every face");
		assert_eq!(drawn(1, &[("Decal", one, 5), ("Decal", other, 5)]), (3, 3 * 846), "two pictures");
		assert_eq!(drawn(2, &[("Decal", one, 5), ("Texture", one, 5), ("Decal", one, 1), ("Texture", one, 1)]), (3, 10 * 846), "Decals and Textures on two heads");
	}

	/// Parts side by side in client 0.751 with one Decal each, the same picture on the same face.
	#[test]
	fn decals_split_by_surface_types_and_forcefield_but_by_no_other_material() {
		const STUDS: u32 = 3;
		let number = rbx_dom_weak::types::Enum::from_u32;
		let drawn = |parts: &[(u32, u32, u32, f32)]| {
			let parts = parts.iter().enumerate().map(|(i, &(shape, material, top, transparency))| {
				let part = block_at(Vec3::splat(3.0), Vec3::new(i as f32 * 4.0 - 8.0, 0.0, -30.0), transparency).with_property("Material", number(material)).with_property("Shape", number(shape));
				let part = ["Bottom", "Front", "Back", "Left", "Right"].iter().fold(part, |part, face| part.with_property(format!("{face}Surface").as_str(), number(0)));
				part.with_property("TopSurface", number(top)).with_child(InstanceBuilder::new("Decal").with_property("Texture", "rbxassetid://1").with_property("Face", number(2)))
			});
			let count = opaque(&seen_from(Vec3::ZERO, parts.collect(), Vec::new()));
			(count.draws, count.triangles)
		};
		// Enum.Material
		let (brick, marble, neon) = (848, 784, 288);
		let five = |shape: u32, transparency: f32| drawn(&[PLASTIC, WOOD, brick, marble, neon].map(|material| (shape, material, 0, transparency)));
		assert_eq!([1, 0, 2, 3, 4].map(|shape| five(shape, 0.0)), [(6, 70), (6, 2520), (6, 540), (6, 60), (6, 60)], "a draw for the Decals of five materials");
		assert_eq!([0.5, 1.0].map(|transparency| five(1, transparency)), [(6, 70), (1, 10)]);
		let studs = |material: u32, transparency: f32| drawn(&[(1, material, STUDS, transparency), (1, material, 0, transparency)]);
		assert_eq!([studs(PLASTIC, 0.0), studs(PLASTIC, 0.5), studs(PLASTIC, 1.0), studs(WOOD, 0.0)], [(4, 28), (4, 28), (2, 4), (2, 28)], "studs on one of them");
		let field = |transparency: f32| drawn(&[(1, WOOD, 0, transparency), (1, FORCEFIELD, 0, transparency)]);
		assert_eq!([0.5, 1.0].map(field), [(5, 40), (2, 4)], "one of ForceField");
		assert_eq!(drawn(&[0.5, 1.0, 0.5, 1.0].map(|transparency| (1, SMOOTH_PLASTIC, 0, transparency))), (2, 32), "half see-through and invisible by turns");
	}

	/// A part under a mesh of a shape and a part of its own shape beside it, in client 0.751.
	#[test]
	fn meshes_of_a_shape_draw_with_the_parts_of_that_shape() {
		let number = rbx_dom_weak::types::Enum::from_u32;
		let part = |shape: u32, side: f32| block_at(Vec3::splat(3.0), Vec3::new(side, 0.0, -30.0), 0.0).with_property("Material", number(WOOD)).with_property("Shape", number(shape));
		let drawn = |mesh: InstanceBuilder, other: InstanceBuilder| {
			let count = opaque(&seen_from(Vec3::ZERO, vec![part(1, -4.0).with_child(mesh), other], Vec::new()));
			(count.draws, count.triangles)
		};
		let special = |kind: u32| InstanceBuilder::new("SpecialMesh").with_property("MeshType", number(kind));
		let (block, ball, cylinder, wedge, corner) = (1, 0, 2, 3, 4);
		for (kind, shape, triangles) in [
			(mesh_type::BRICK, block, 24),
			(mesh_type::TORSO, block, 24),
			(mesh_type::SPHERE, ball, 864),
			(mesh_type::CYLINDER, cylinder, 192),
			(mesh_type::WEDGE, wedge, 20),
			(mesh_type::CORNER_WEDGE, corner, 20),
		] {
			assert_eq!(drawn(special(kind), part(shape, 4.0)), (1, triangles), "MeshType {kind}");
		}
		let brick = || special(mesh_type::BRICK);
		assert_eq!(drawn(brick().with_property("Scale", rbx_dom_weak::types::Vector3::new(0.5, 0.5, 0.5)), part(block, 4.0)), (1, 24), "of half the size");
		assert_eq!(drawn(brick().with_property("VertexColor", rbx_dom_weak::types::Vector3::new(1.0, 0.0, 0.0)), part(block, 4.0)), (1, 24), "red");
		assert_eq!(drawn(brick().with_property("TextureId", "rbxassetid://1"), part(block, 4.0)), (1, 24), "a picture shows on a FileMesh alone");
		assert_eq!(drawn(special(mesh_type::FILE_MESH).with_property("TextureId", "rbxassetid://1"), part(block, 4.0)), (2, 24), "a FileMesh's picture");
		assert_eq!(drawn(InstanceBuilder::new("BlockMesh"), part(block, 4.0)), (1, 24), "a BlockMesh");
		assert_eq!(drawn(InstanceBuilder::new("BlockMesh"), part(block, 4.0).with_child(brick())), (1, 24), "a BlockMesh and a Brick");
		assert_eq!(drawn(InstanceBuilder::new("CylinderMesh"), part(cylinder, 4.0)), (2, 192), "a CylinderMesh");
		assert_eq!(drawn(InstanceBuilder::new("CylinderMesh"), part(block, 4.0).with_child(special(mesh_type::CYLINDER))), (2, 192), "a CylinderMesh and a Cylinder");
	}

	/// Rows of half see-through blocks (B) and balls (O) in client 0.751: each farther than the last, each nearer, all alike deep, and on a
	/// circle round the camera, where the third lies deepest and those on either side of it alike.
	#[test]
	fn see_through_things_of_one_depth_draw_in_the_order_they_came_in() {
		let number = rbx_dom_weak::types::Enum::from_u32;
		// (the camera in the middle of a cell of the world)
		let eye = Vec3::new(64.0, 32.0, 0.0);
		let shaped = |letter: char, place: Vec3| block_at(Vec3::splat(3.0), eye + place, 0.5).with_property("Shape", number(if letter == 'O' { 0 } else { 1 }));
		let draws = |parts: Vec<InstanceBuilder>| opaque(&seen_from(eye, parts, Vec::new())).draws;
		let farther = |i: f32| Vec3::new(i * 4.0 - 12.0, 0.0, -20.0 - 4.0 * i);
		let nearer = |i: f32| Vec3::new(i * 4.0 - 12.0, 0.0, -40.0 + 4.0 * i);
		let level = |i: f32| Vec3::new(i * 4.0 - 12.0, 0.0, -30.0);
		let round = |i: f32| {
			let (sin, cos) = (i * 8.0 - 24.0).to_radians().sin_cos();
			Vec3::new(sin * 30.0, 0.0, cos * -30.0)
		};
		let row = |letters: &str, place: &dyn Fn(f32) -> Vec3| draws(letters.chars().enumerate().map(|(i, letter)| shaped(letter, place(i as f32 + 1.0))).collect());
		for (letters, drawn) in [
			("BOB", [3, 3, 3, 3]),
			("BBO", [2, 2, 2, 2]),
			("OBB", [2, 2, 2, 2]),
			("BOBO", [4, 4, 4, 3]),
			("BBOO", [2, 2, 2, 4]),
			("OOBB", [2, 2, 2, 4]),
			("BOOB", [3, 3, 3, 2]),
		] {
			assert_eq!([row(letters, &farther), row(letters, &nearer), row(letters, &level), row(letters, &round)], drawn, "{letters}");
		}
		// a block, a ball, a block, a ball and a block side by side, put in the blocks first, and each a little nearer than the one to its left
		let blocks_first = |much: f32| draws([(1.0, 'B'), (3.0, 'B'), (5.0, 'B'), (2.0, 'O'), (4.0, 'O')].map(|(i, letter)| shaped(letter, level(i) + Vec3::Z * i * much)).into());
		assert_eq!([0.0, 0.0005, 0.03].map(blocks_first), [2, 5, 5]);
		// a cell of the world after the other: the next begins 64 studs to the right
		let cells = |letters: [char; 4]| draws([56.0, 72.0, 60.0, 76.0].into_iter().zip(letters).map(|(x, letter)| shaped(letter, Vec3::new(x, 0.0, -120.0))).collect());
		assert_eq!([cells(['B', 'O', 'B', 'O']), cells(['B', 'B', 'O', 'O'])], [2, 4]);
		let materials = (0..5).map(|i| shaped('B', level(i as f32 + 1.0)).with_property("Material", number(if i % 2 == 0 { SMOOTH_PLASTIC } else { WOOD })));
		assert_eq!(draws(materials.collect()), 5, "blocks of two materials by turns");
		// the Decals on them after the parts: three alike blocks, then two pictures by turns
		let decal = |image: &str| InstanceBuilder::new("Decal").with_property("Texture", image).with_property("Face", number(2));
		let pictures = |transparency: f32| draws((0..3).map(|i| shaped('B', level(i as f32 + 1.0)).with_property("Transparency", transparency).with_children(["rbxassetid://1", "rbxassetid://2"].map(decal))).collect());
		assert_eq!([0.5, 1.0].map(pictures), [1 + 6, 6]);
		let apart = [56.0, 72.0, 60.0, 76.0].map(|x| shaped('B', Vec3::new(x, 0.0, -120.0)).with_child(decal("rbxassetid://1")));
		assert_eq!(draws(apart.into()), 2, "after those of every cell");
		// 72 cards in nine rows of eight, put in column by column, the last three columns' of another shape or with another picture
		let cards = |transparency: f32, balls: bool, pictures: Option<[&'static str; 2]>| {
			let card = |i: i32| {
				let (last, row) = (i / 9 >= 5, i % 9);
				let place = Vec3::new(((i / 9) as f32 - 4.5) * 7.0, 0.0, -100.0 - 2.0 * row as f32);
				let block = shaped(if balls && last { 'O' } else { 'B' }, place).with_property("Transparency", transparency);
				match pictures {
					Some(pictures) => block.with_child(decal(pictures[usize::from(last)])),
					None => block,
				}
			};
			draws((0..72).map(card).collect())
		};
		let (one, two) = (["rbxassetid://1", "rbxassetid://1"], ["rbxassetid://1", "rbxassetid://2"]);
		assert_eq!([cards(0.5, false, None), cards(0.5, true, None)], [1, 38], "cards alone");
		assert_eq!([cards(0.5, false, Some(one)), cards(0.5, false, Some(two))], [18, 55], "with pictures");
		assert_eq!([cards(1.0, false, Some(one)), cards(1.0, false, Some(two))], [1, 38], "the pictures alone");
	}

	/// Two blocks in client 0.751, a Decal on each or not, the second one hardly see-through.
	#[test]
	fn a_part_draws_as_a_solid_one_up_to_a_hundredth() {
		let drawn = |transparency: f32, decals: bool| {
			let block = |side: f32, transparency: f32| {
				let block = block_at(Vec3::splat(3.0), Vec3::new(side, 0.0, -30.0), transparency);
				let decal = InstanceBuilder::new("Decal").with_property("Texture", "rbxassetid://1").with_property("Face", rbx_dom_weak::types::Enum::from_u32(2));
				if decals { block.with_child(decal) } else { block }
			};
			let count = opaque(&seen_from(Vec3::ZERO, vec![block(-4.0, 0.0), block(4.0, transparency)], Vec::new()));
			(count.draws, count.triangles)
		};
		assert_eq!([0.001, 0.006, 0.01, 0.012, 0.02].map(|transparency| drawn(transparency, false)), [(1, 24), (1, 24), (1, 24), (2, 24), (2, 24)]);
		assert_eq!(drawn(0.01, true), (2, 28), "with Decals");
		// a wall before a ball hides it as long as it is a solid one
		let wall = |transparency: f32| {
			let ball = block_at(Vec3::splat(3.0), Vec3::new(0.0, 0.0, -40.0), 0.0).with_property("Shape", rbx_dom_weak::types::Enum::from_u32(0));
			let count = opaque(&seen_from(Vec3::ZERO, vec![block_at(Vec3::new(30.0, 30.0, 1.0), Vec3::Z * -20.0, transparency), ball], Vec::new()));
			(count.draws, count.triangles)
		};
		assert_eq!([0.0, 0.005, 0.01, 0.015].map(wall), [(1, 12), (1, 12), (1, 12), (2, 444)]);
	}

	/// Trusses in client 0.751: each length and style alone, and two side by side.
	#[test]
	fn a_truss_draws_by_its_segments_and_style() {
		let number = rbx_dom_weak::types::Enum::from_u32;
		let truss = |size: [f32; 3], style: u32, side: f32| block_at(Vec3::from(size), Vec3::new(side, 0.0, -30.0), 0.0).with_class("TrussPart").with_property("Style", number(style));
		let drawn = |parts: Vec<InstanceBuilder>| {
			let count = opaque(&seen_from(Vec3::ZERO, parts, Vec::new()));
			(count.draws, count.triangles)
		};
		// (AlternatingSupports, BridgeStyleSupports, NoSupports)
		for (size, triangles) in [
			([2.0, 2.0, 2.0], [96, 96, 96]),
			([2.0, 3.0, 2.0], [96, 96, 96]),
			([2.0, 4.0, 2.0], [192, 160, 128]),
			([4.0, 4.0, 4.0], [192, 160, 128]),
			([1.0, 6.0, 1.0], [256, 208, 160]),
			([2.0, 8.0, 2.0], [320, 256, 192]),
			([2.0, 20.0, 2.0], [704, 544, 384]),
			([20.0, 2.0, 2.0], [704, 544, 384]),
			([2.0, 2.0, 20.0], [704, 544, 384]),
		] {
			assert_eq!([0, 1, 2].map(|style| drawn(vec![truss(size, style, 0.0)])), triangles.map(|triangles| (1, triangles)), "{size:?}");
		}
		let tall = [2.0, 8.0, 2.0];
		for other in [tall, [2.0, 9.0, 2.0], [8.0, 2.0, 2.0], [2.0, 2.0, 8.0], [1.0, 8.0, 1.0]] {
			assert_eq!(drawn(vec![truss(tall, 0, -8.0), truss(other, 0, 8.0)]), (1, 640), "beside {other:?}");
		}
		assert_eq!(drawn(vec![truss([2.0; 3], 2, -4.0), truss([2.0; 3], 1, 4.0)]), (2, 192), "one segment each, of two styles");
		assert_eq!(drawn(vec![truss([2.0; 3], 0, -4.0), block_at(Vec3::splat(2.0), Vec3::new(4.0, 0.0, -30.0), 0.0)]), (2, 108), "and a block");
		let decal = InstanceBuilder::new("Decal").with_property("Face", number(2));
		assert_eq!(drawn(vec![truss(tall, 0, 0.0).with_child(decal)]), (1, 320), "a Decal without a picture");
	}

	/// One, two and three blocks with a hinge or a motor on top in client 0.751.
	#[test]
	fn hinges_and_motors_draw_cylinders_of_their_own() {
		let number = rbx_dom_weak::types::Enum::from_u32;
		let drawn = |kind: u32, count: usize| {
			let part = |i: usize| block_at(Vec3::splat(2.0), Vec3::new(i as f32 * 4.0 - 4.0, 0.0, -20.0), 0.0).with_property("TopSurface", number(kind));
			let count = opaque(&seen_from(Vec3::ZERO, (0..count).map(part).collect(), Vec::new()));
			(count.draws, count.triangles)
		};
		assert_eq!([1, 2, 3].map(|count| drawn(HINGE, count)), [(2, 108), (3, 216), (4, 324)]);
		assert_eq!([1, 2, 3].map(|count| drawn(MOTOR, count)), [(3, 204), (5, 408), (7, 612)]);
	}

	#[test]
	fn a_beam_with_no_length_draws_nothing_and_a_short_one_few_segments() {
		let beam = |length: f32, curve: f32| {
			let end = |x: f32| InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(x, 0.0, 0.0))));
			let (from, to) = (end(0.0), end(length));
			let beam = InstanceBuilder::new("Beam")
				.with_property("Attachment0", from.referent())
				.with_property("Attachment1", to.referent())
				.with_property("Segments", 10i32)
				.with_property("CurveSize0", curve);
			let view = seen_from(Vec3::ZERO, vec![block_at(Vec3::ONE, Vec3::new(0.0, 0.0, -20.0), 1.0).with_children([from, to, beam])], Vec::new());
			let count = view.passes.get(&Pass::Transparent).copied().unwrap_or_default();
			(count.draws, count.triangles)
		};
		assert_eq!([0.0, 0.001, 0.05, 0.1, 0.2, 0.5, 10.0].map(|length| beam(length, 0.0)), [(0, 0), (1, 2), (1, 2), (1, 4), (1, 8), (1, 20), (1, 20)]);
		assert_eq!(beam(0.0, 2.0), (1, 18), "a loop");
	}

	fn beam_count(start: Vec3, delta: Vec3, curves: (f32, f32), segments: i32, face: bool) -> Count {
		let a = InstanceBuilder::new("Attachment");
		let b = InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(delta)));
		let beam = InstanceBuilder::new("Beam")
			.with_property("Attachment0", a.referent())
			.with_property("Attachment1", b.referent())
			.with_property("Width0", 0.5f32)
			.with_property("Width1", 0.5f32)
			.with_property("FaceCamera", face)
			.with_property("Segments", segments)
			.with_property("CurveSize0", curves.0)
			.with_property("CurveSize1", curves.1);
		let part = block_at(Vec3::splat(2.0), start, 1.0).with_children([a, b, beam]);
		let view = seen_at(4, Some(21), Vec3::new(64.0, 40032.0, 116.0), vec![part], Vec::new());
		view.passes.get(&Pass::Transparent).copied().unwrap_or_default()
	}

	#[test]
	fn short_curved_beams_skip_rows_near_the_last_kept_row() {
		// Studio 0.751, Q21: the inline and bowed strips each added one draw and six triangles.
		let start = Vec3::new(64.0, 40032.0, 106.0);
		let inline = beam_count(start, Vec3::X * 0.125, (0.0625, 0.0625), 10, true);
		let bowed = beam_count(start, Vec3::Y * 0.125, (0.0625, -0.0625), 10, true);
		assert_eq!([inline, bowed], [Count { draws: 1, triangles: 6 }; 2]);
	}

	#[test]
	fn a_gentle_beam_keeps_seven_intervals_at_its_world_position() {
		// Studio 0.751: row 3 falls within 0.05 studs of row 2 here. Evaluating near the origin keeps it.
		let start = Vec3::new(64.0, 40031.75, 106.0);
		assert_eq!(beam_count(start, Vec3::Y * 0.5, (0.03125, -0.03125), 10, true), Count { draws: 1, triangles: 14 });
	}

	#[test]
	fn straight_beams_keep_the_length_limit() {
		let start = Vec3::new(64.0, 40032.0, 106.0);
		assert_eq!(beam_count(start, Vec3::X * 0.125, (0.0, 0.0), 10, true).triangles, 4);
		assert_eq!(beam_count(start, Vec3::X * 0.461655, (0.0, 0.0), 10, false), Count { draws: 1, triangles: 18 });
	}

	#[test]
	fn signed_and_dense_beams_keep_well_spaced_rows() {
		let signed = beam_count(Vec3::new(64.0, 40032.0, 106.0), Vec3::Y * 3.0, (-1.0, 1.0), 10, false);
		let dense = beam_count(Vec3::new(64.0, 40022.0, 36.0), Vec3::Y * 20.0, (250.0, 250.0), 300, true);
		assert_eq!(signed, Count { draws: 1, triangles: 20 });
		assert_eq!(dense, Count { draws: 1, triangles: 600 });
	}

	#[test]
	fn a_beam_on_a_moving_end_draws_one_segment_until_it_closes() {
		let count = |gap: f32| {
			let moving = InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::X * gap)));
			let still = InstanceBuilder::new("Attachment");
			let beam = InstanceBuilder::new("Beam")
				.with_property("Attachment0", moving.referent())
				.with_property("Attachment1", still.referent())
				.with_property("Segments", 10i32);
			let part = block_at(Vec3::ONE, Vec3::new(0.0, 0.0, -20.0), 1.0).with_children([moving.with_child(beam), still]);
			let view = seen_from(Vec3::ZERO, vec![part], Vec::new());
			view.passes.get(&Pass::Transparent).copied().unwrap_or_default()
		};
		assert_eq!(count(0.0), Count { draws: 0, triangles: 0 });
		for gap in [1.0 / 16384.0, 1.0 / 2048.0, 0.001] {
			assert_eq!(count(gap), Count { draws: 1, triangles: 2 });
		}
	}

	#[test]
	fn decals_without_an_image_draw_all_the_same() {
		let decal = |transparency: f32| InstanceBuilder::new("Decal").with_property("Face", rbx_dom_weak::types::Enum::from_u32(5)).with_property("Transparency", transparency);
		let drawn = |part: InstanceBuilder| opaque(&seen_from(Vec3::ZERO, vec![part], Vec::new()));
		let block = |transparency: f32| block_at(Vec3::splat(2.0), Vec3::new(0.0, 0.0, -20.0), transparency);
		assert_eq!(drawn(block(0.0).with_child(decal(0.0))), Count { draws: 2, triangles: 12 + 2 });
		assert_eq!(drawn(block(0.0).with_child(decal(1.0))), Count { draws: 1, triangles: 12 }, "invisible itself");
		assert_eq!(drawn(block(1.0).with_child(decal(0.0))), Count { draws: 1, triangles: 2 }, "on an invisible part");
	}

	#[test]
	fn two_short_lived_emitters_in_a_still() {
		// In client 0.751, clearing these in turn removed 1 draw and 4 triangles apiece.
		let mut model = ModelBuilder::new("Short");
		let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(along(40.0, 0.0)), transparency: 1.0, size: Vec3::ONE, ..Default::default() });
		for _ in 0..2 {
			let emitter = InstanceBuilder::new("ParticleEmitter")
				.with_property("Rate", 5f32)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.1, 0.2))
				.with_property("Speed", rbx_dom_weak::types::NumberRange::new(0.0, 0.0));
			model.child(holder, emitter);
		}
		let view = view(&analyze(model).0);
		assert_eq!(view.passes.get(&Pass::Transparent).copied().unwrap_or_default(), Count { draws: 2, triangles: 4 });
		assert_eq!(view.passes.get(&Pass::Particles).copied().unwrap_or_default(), Count { draws: 1, triangles: 4 });
	}

	#[test]
	fn bursts_among_transparent_blocks_share_one_particle_pass() {
		// Studio 0.751, medians over frames 11–15 with Emit on frame 8. Compare changes from idle to leave the sky out.
		const SLATE: u32 = 800;
		let eye = Vec3::new(64.0, 40032.0, 116.0);
		let camera = crate::render::camera::CameraSpec::LookAt { eye: eye.to_array(), target: (eye - Vec3::Z).to_array(), fov: 70.0 }.place(None, 1280, 720);
		let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state) });
		for spacing in [0.0, 1.0] {
			let mut model = ModelBuilder::new("Dust");
			for i in 1..=6 {
				model.part(&PartSpec {
					cframe: Affine3A::from_translation(eye - Vec3::Z * (40.0 + i as f32 * spacing)),
					size: Vec3::new(9.0, 9.0, 1.0),
					material: if i % 2 == 0 { SLATE } else { WOOD },
					transparency: 0.25,
					..Default::default()
				});
			}
			for (x, depth) in [(-2.0, 39.0), (2.0, 42.0)] {
				let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(eye + Vec3::new(x, 0.0, -depth)), transparency: 1.0, size: Vec3::ONE, ..Default::default() });
				particle_emitter(&mut model, holder, 15.0, 0.0);
			}
			let document = model.into_document();
			let mut scene = crate::scene::extract::extract(&document);
			for emitter in &mut scene.particles {
				emitter.enabled = false;
				emitter.lifetime = (0.2, 0.4);
			}
			for quality in [8, 21] {
				let options = CostOptions { quality: Some(quality), ..Default::default() };
				let mut sample = |left: u32, right: u32| {
					for emitter in &mut scene.particles {
						let count = if emitter.cframe.translation.x < eye.x { left } else { right };
						emitter.bursts.clear();
						if count > 0 {
							emitter.bursts.push((0.1, count));
						}
					}
					let view = Analysis::new(&scene, &document, &assets, &options).view("test", &camera, 1280.0 / 720.0, &options);
					assert_eq!(opaque(&view), Count { draws: 6, triangles: 72 });
					let particles = u64::from(left + right);
					assert_eq!(view.visible.particles, particles);
					let shared = view.passes.get(&Pass::Particles).copied().unwrap_or_default();
					assert_eq!(shared, Count { draws: u64::from(particles > 0), triangles: 2 * particles });
					view.total
				};
				let idle = sample(0, 0);
				for (left, right, draws, triangles) in [(3, 0, 2, 12), (0, 7, 2, 28), (3, 7, 3, 40)] {
					let expected = Count { draws: idle.draws + draws, triangles: idle.triangles + triangles };
					assert_eq!(sample(left, right), expected, "quality {quality}, spacing {spacing}, bursts {left} and {right}");
				}
			}
		}
	}

	#[test]
	fn particles_behind_the_camera_are_not_counted() {
		// the particle pass of one emitter in a 40-stud box around a point `ahead` of the camera
		let particles = |ahead: f32| {
			let mut model = ModelBuilder::new("Cloud");
			let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(along(ahead, 0.0)), transparency: 1.0, size: Vec3::splat(40.0), ..Default::default() });
			particle_emitter(&mut model, holder, 100.0, 0.0);
			let view = view(&analyze(model).0);
			view.passes.get(&Pass::Particles).copied().unwrap_or_default().triangles
		};
		// all 200 particles in front; about half of them with the box centred on the camera; none behind it
		assert_eq!(particles(60.0), 400);
		let around = particles(0.0);
		assert!((120..=280).contains(&around), "{around}");
		assert_eq!(particles(-60.0), 0);
	}

	#[test]
	fn an_emitters_stream_is_thinned_and_its_bursts_are_not() {
		let mut model = ModelBuilder::new("Dust");
		let holder = model.part(&PartSpec { size: Vec3::ONE, ..Default::default() });
		particle_emitter(&mut model, holder, 100.0, 0.0);
		let mut analysis = analyze(model).0;
		let item = analysis.emitters.values_mut().next().unwrap();
		item.emitter.lifetime = (10.0, 30.0);
		// (their mean, 20 s, counts as 10)
		assert_eq!(item.stock(), 1000.0);
		for p in &mut item.particles {
			p.position = Vec3::NEG_Z;
			p.rate = false;
		}
		let triangles = |item: &EmitterItem| item.front_triangles(Vec3::ZERO, Vec3::NEG_Z, Vec3::ZERO, 0.25);
		assert_eq!(item.particles.len(), 200);
		assert_eq!(triangles(item), 400);
		for p in &mut item.particles[..100] {
			p.rate = true;
		}
		item.particles[199].position = Vec3::Z;
		let kept = triangles(item) / 2 - 99;
		assert!((25..=26).contains(&kept), "{kept}");
		item.emitter.time_scale = 0.0;
		assert_eq!(item.stock(), 0.0);
	}

	#[test]
	fn a_phones_rate_cap_leaves_burst_pixels_whole() {
		let mut model = ModelBuilder::new("Dust");
		let holder = model.part(&PartSpec { size: Vec3::ONE, ..Default::default() });
		particle_emitter(&mut model, holder, 400.0, 0.0);
		let (mut analysis, scene) = analyze(model);
		let (&index, item) = analysis.emitters.iter_mut().next().unwrap();
		let mut p = item.particles[0];
		p.position = Vec3::ZERO;
		p.size = 40.0;
		p.opacity = 1.0;
		p.rate = true;
		item.particles = vec![p, crate::render::particles::Particle { rate: false, ..p }];
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 70.0 }.place(None, 12, 12);
		let mut layers = crate::render::Layers { width: 12, height: 12, opaque: vec![0; 144], blended: vec![0; 144], depth: vec![0.0; 144], ..Default::default() };
		layers.depth[..72].fill(camera.near / 5.0);
		for (level, phone, expected) in [(5, true, 90), (21, true, 90), (21, false, 144)] {
			let result = pixels::view(&scene, &analysis, &[index], &camera, &layers, &prices::Quality::of_scale(level, None, phone), false, true);
			assert_eq!((result.effect_blended[&index], result.effect_hidden[&index]), (expected, expected));
		}
	}

	#[test]
	fn small_streams_in_a_still_view_keep_their_minimum_rate() {
		for (rate, expected) in [(1.0, 2), (2.0, 4), (5.0, 4), (15.0, 6)] {
			let mut model = ModelBuilder::new("Dust");
			let holder = model.part(&PartSpec { size: Vec3::ONE, ..Default::default() });
			particle_emitter(&mut model, holder, rate, 0.0);
			let analysis = analyze(model).0;
			let item = analysis.emitters.values().next().unwrap();
			let eye = Vec3::Z * 40.0;
			let share = item.share(0.2 / 0.94, eye, Vec3::ZERO);
			assert_eq!(item.front_triangles(eye, Vec3::NEG_Z, Vec3::ZERO, share), 2 * expected, "rate {rate}");
		}
	}

	#[test]
	fn a_hidden_stream_keeps_its_share_of_the_particle_pass() {
		let sample = |level, studio, positions: &[f32], wall| {
			let mut model = ModelBuilder::new("Streams");
			for &ahead in positions {
				let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(along(ahead, 0.0)), transparency: 1.0, size: Vec3::ONE, ..Default::default() });
				particle_emitter(&mut model, holder, 600.0, 0.0);
			}
			if wall {
				model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 30.0, 45.0)), size: Vec3::new(400.0, 200.0, 4.0), material: PLASTIC, ..Default::default() });
			}
			let document = model.into_document();
			let scene = crate::scene::extract::extract(&document);
			let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
			let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&state) });
			let options = CostOptions { quality: Some(level), studio, attribute: true, ..Default::default() };
			let analysis = Analysis::new(&scene, &document, &assets, &options);
			let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0, 60.0, 80.0], target: [0.0; 3], fov: 70.0 }.place(None, 1644, 1116);
			let cost = analysis.view("stream", &camera, 1644.0 / 1116.0, &options);
			if wall {
				let owners = attribute::Owners::new(&document, &scene, &analysis, false);
				let preset = prices::Preset::for_view("desktop", 1644, 1116).unwrap();
				let work = attribute::view(&scene, &analysis, &owners, &ids::InstanceIds::new(&document), &cost, &camera, None, &preset, &prices::Quality::of_scale(level, None, false)).total;
				assert_eq!(work.particles, cost.passes[&Pass::Particles].triangles as f64 / 2.0);
				assert_eq!(work.card.pass_only, work.particles - cost.visible.particles as f64);
			}
			cost
		};
		// Client 0.751 measured about 802 particles at level 1 with one Rate 600, Lifetime 2 stream.
		let one = sample(1, false, &[20.0], false).visible.particles;
		assert!(one.abs_diff(802) * 20 <= 802);
		let near = |count: u64, wanted: f64| assert!((count as f64 - wanted).abs() <= 8.0, "{count} against {wanted}");
		// six would hold 4,800, and level 1 makes room for 2,400: 358 of them the one's behind the wall
		let hidden = sample(1, false, &[20.0, 20.0, 20.0, 20.0, 20.0, 100.0], true);
		near(hidden.visible.particles, 2_042.0);
		near(hidden.passes[&Pass::Particles].triangles, 2.0 * 2_400.0);
		near(hidden.passes[&Pass::Transparent].triangles, 2.0 * 2_042.0);
		assert_eq!((hidden.passes[&Pass::Particles].draws, hidden.passes[&Pass::Transparent].draws), (1, 5));
		// (neither one behind the camera nor one past the level's reach asks for any of it)
		let outside = sample(1, false, &[20.0, 20.0, 20.0, 20.0, 20.0, 20.0, -100.0, 700.0], false);
		near(outside.passes[&Pass::Particles].triangles, 2.0 * 2_400.0);
		assert_eq!(sample(1, false, &[20.0; 3], false).visible.particles, 3 * one);
		assert_eq!(sample(8, false, &[20.0; 8], false).visible.particles, 8 * one);
		near(sample(8, false, &[20.0; 12], false).passes[&Pass::Particles].triangles, 2.0 * 6_600.0);
		assert_eq!(sample(1, true, &[20.0; 6], false).visible.particles, 6 * one);
		assert_eq!(sample(1, true, &[60_000.0], false).passes[&Pass::Transparent].draws, 1);
	}

	#[test]
	fn distant_beams_leave_by_the_size_of_their_box() {
		for (half, near, far) in [(0.5, 1200.0, 1600.0), (20.0, 50_000.0, 55_000.0)] {
			// Depth, even when the beam is much further from the eye off to the side.
			for (distance, aside, expected) in [(near, 0.0, 1), (near, near * 0.6, 1), (far, 0.0, 0)] {
				let mut model = ModelBuilder::new("Beam");
				let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(along(distance, aside)), transparency: 1.0, size: Vec3::ONE, ..Default::default() });
				let [a, b] = [-half, half].map(|x| {
					model.child(holder, InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::X * x))))
				});
				let beam = InstanceBuilder::new("Beam")
					.with_property("Attachment0", a)
					.with_property("Attachment1", b)
					.with_property("Width0", half)
					.with_property("Width1", half)
					.with_property("FaceCamera", true);
				model.child(holder, beam);
				let counts = view(&analyze(model).0).passes.get(&Pass::Transparent).copied().unwrap_or_default();
				assert_eq!(counts.draws, expected, "half {half}, distance {distance}, aside {aside}");
			}
		}
	}

	#[test]
	fn a_distant_stream_leaves_its_particles_in_the_shared_pass() {
		for (size, near, far) in [(0.5, 2000.0, 3000.0), (20.0, 50_000.0, 55_000.0)] {
			for (distance, own_draw) in [(near, true), (far, false), (110_000.0, false)] {
				let mut model = ModelBuilder::new("Emitter");
				let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(along(distance, 0.0)), transparency: 1.0, size: Vec3::ONE, ..Default::default() });
				let keypoints = vec![NumberSequenceKeypoint::new(0.0, size, 0.0), NumberSequenceKeypoint::new(1.0, size, 0.0)];
				let emitter = InstanceBuilder::new("ParticleEmitter")
					.with_property("Rate", 32.0f32)
					.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(2.0, 2.0))
					.with_property("Speed", rbx_dom_weak::types::NumberRange::new(0.0, 0.0))
					.with_property("Size", NumberSequence { keypoints });
				model.child(holder, emitter);
				let costs = view(&analyze(model).0);
				for (pass, drawn) in [(Pass::Transparent, own_draw), (Pass::Particles, distance < 100_000.0)] {
					let expected = if drawn { Count { draws: 1, triangles: 128 } } else { Count::default() };
					assert_eq!(costs.passes.get(&pass).copied().unwrap_or_default(), expected, "size {size}, distance {distance}, {pass:?}");
				}
			}
		}
	}

	#[test]
	fn a_beam_draws_fewer_segments_far_off() {
		let mut model = ModelBuilder::new("Beams");
		for distance in [100.0, 300.0, 600.0, 1500.0] {
			let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(along(distance, 0.0)), transparency: 1.0, size: Vec3::ONE, ..Default::default() });
			let a = model.child(holder, InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(-Vec3::X))));
			let b = model.child(holder, InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::X))));
			model.child(holder, InstanceBuilder::new("Beam").with_property("Attachment0", a).with_property("Attachment1", b).with_property("Segments", 10i32));
		}
		let view = view(&analyze(model).0);
		// 10, 8, 4 and 1 segments of two triangles
		assert_eq!(view.passes.get(&Pass::Transparent).copied().unwrap_or_default(), Count { draws: 4, triangles: 46 });
	}

	#[test]
	fn an_emitter_sorts_by_its_parent() {
		// two see-through sheets 40 and 80 studs ahead, an emitter's part 100 ahead whose particles drift back between
		// the sheets: the emitter sorts behind both, and between them only when it hangs from an Attachment 60 ahead
		for (attached, speed, sheet_draws) in [(false, 30.0, 1), (true, 0.0, 2)] {
			let mut model = ModelBuilder::new("Sheets");
			for (ahead, aside) in [(40.0, -3.0), (80.0, 3.0)] {
				model.part(&PartSpec { cframe: Affine3A::from_translation(along(ahead, aside)), transparency: 0.5, size: Vec3::new(4.0, 4.0, 0.2), ..Default::default() });
			}
			let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(along(100.0, 0.0)), transparency: 1.0, size: Vec3::ONE, ..Default::default() });
			let parent = if attached {
				let offset = along(60.0, 0.0) - along(100.0, 0.0);
				model.child(holder, InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(offset))))
			} else {
				holder
			};
			particle_emitter(&mut model, parent, 40.0, speed);
			let view = view(&analyze(model).0);
			assert_eq!(opaque(&view).draws, sheet_draws, "attached {attached}");
		}
	}

	// Client 0.751, 1280 by 720, with the independent one-row counter read already accounted for.
	#[test]
	fn block_history_follows_both_sides_of_a_slide() {
		let mut model = ModelBuilder::new("Slide");
		for (sign, rows) in [(-1.0, 4), (1.0, 2)] {
			for x in -2..=2 {
				for y in 0..rows {
					let at = Vec3::new(8.0 * sign + x as f32 * 0.6, (y as f32 - (rows - 1) as f32 * 0.5) * 0.6, -40.0);
					model.part(&PartSpec { cframe: Affine3A::from_translation(at), size: Vec3::splat(0.3), ..Default::default() });
				}
			}
		}
		let middle = PartSpec { size: Vec3::new(4.0, 4.0, 0.4), ..Default::default() };
		let left = model.part(&middle);
		let right = model.part(&middle);
		let front = model.part(&PartSpec { size: Vec3::new(3.2, 3.2, 0.4), ..Default::default() });
		let document = model.into_document();
		let mut scene = crate::scene::extract::extract(&document);
		let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&state) });
		let options = CostOptions::default();
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov: 40.0 }.place(None, 1280, 720);
		let mut history = BlockHistory::default();
		let mut sample = |show: bool, x: f32| -> [u64; 3] {
			for (id, x, z) in [(left, if show { -4.0 } else { -100.0 }, -20.0), (right, if show { 4.0 } else { 100.0 }, -20.0), (front, x, -10.0)] {
				let part = scene.parts.iter_mut().find(|p| p.referent == Some(id)).unwrap();
				std::sync::Arc::make_mut(part).cframe = Affine3A::from_translation(Vec3::new(x, 0.0, z));
			}
			let analysis = Analysis::new(&scene, &document, &assets, &options);
			std::array::from_fn(|_| opaque(&analysis.view_with_culler("row", &camera, 16.0 / 9.0, &options, Some(&mut history)).0).triangles)
		};
		assert_eq!(sample(false, 100.0), [360; 3]);
		assert_eq!(sample(true, 100.0), [384, 24, 24]);
		assert_eq!(sample(true, -2.0), [36, 24, 24]);
		assert_eq!(sample(true, 100.0), [264, 264, 24]);
		assert_eq!(sample(true, -2.0), [36, 24, 24]);
		assert_eq!(sample(true, 2.0), [276, 264, 24]);
		assert_eq!(sample(true, -2.0), [156, 144, 24]);
	}

	// Opaque triangles above the two occluders, looking straight down at 8,000 studs.
	fn seam_triangles(wall_z: f32, target_z: f32) -> u64 {
		let mut model = ModelBuilder::new("Seam");
		for (at, size) in [
			([-3.561566, 311.41403, -121.34058], [417.72635, 66.894_8, 556.4104]),
			([0.617712, 160.03288, -449.45523 + wall_z], [333.71518, 373.329_6, 73.964775]),
			([75.69352, 23.714647, -367.16412 + target_z], [14.45612, 11.422, 7.48976]),
		] {
			model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::from_array(at)), size: Vec3::from_array(size), ..Default::default() });
		}
		let eye = Vec3::Y * 8_000.0;
		let world = Affine3A { matrix3: glam::Mat3A::from_cols(Vec3::X.into(), Vec3::NEG_Z.into(), Vec3::Y.into()), translation: eye.into() };
		let camera = crate::render::camera::Camera::perspective(eye, world, 70.0, 0.1);
		let result = analyze(model).0.view("seam", &camera, 16.0 / 9.0, &CostOptions::default());
		opaque(&result).triangles - 24
	}

	#[test]
	fn a_distant_target_shows_through_the_open_seam_and_goes_behind_the_roof() {
		assert_eq!(seam_triangles(-12.0, 0.0), 12);
		for wall in [6.0, 12.0, 24.0] {
			assert_eq!(seam_triangles(wall, 0.0), 0);
		}
		assert_eq!(seam_triangles(0.0, 1.0), 0);
	}

	#[test]
	fn the_distant_seam_closes_between_zero_and_six_studs() {
		assert_eq!([-6.0, 0.0, 6.0].map(|z| seam_triangles(z, 0.0)), [12, 12, 0]);
		assert_eq!(seam_triangles(0.0, 1.0), 0);
	}

	#[test]
	fn block_history_leaving_the_eye_and_starting_a_fresh_view() {
		let mut model = ModelBuilder::new("Eye");
		for x in 0..10 {
			for y in 0..6 {
				let at = Vec3::new((x as f32 - 4.5) * 0.45, (y as f32 - 2.5) * 0.45, -36.0);
				model.part(&PartSpec { cframe: Affine3A::from_translation(at), size: Vec3::splat(0.25), ..Default::default() });
			}
		}
		model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -8.0)), size: Vec3::new(4.0, 4.0, 1.0), ..Default::default() });
		let (analysis, _) = analyze(model);
		let camera = |z| crate::render::camera::CameraSpec::LookAt { eye: [0.0, 0.0, z], target: [0.0, 0.0, -36.0], fov: 40.0 }.place(None, 1280, 720);
		let options = CostOptions::default();
		let mut history = BlockHistory::default();
		let mut row = |z: f32, options: &CostOptions| {
			let (priced, depth) = analysis.view_with_culler("row", &camera(z), 16.0 / 9.0, options, Some(&mut history));
			if z == 0.0 && !options.no_occlusion {
				let target = analysis.items.iter().find(|item| item.center.z < -20.0).unwrap();
				assert!(!depth.visible_box(target.tested()));
			}
			opaque(&priced).triangles
		};
		assert_eq!(row(0.0, &options), 12);
		assert_eq!(row(-8.0, &options), 732);
		assert_eq!(row(0.0, &options), 732);
		assert_eq!(opaque(&analysis.view("still", &camera(0.0), 16.0 / 9.0, &options)).triangles, 12);
		assert_eq!(row(0.0, &options), 732);
		assert_eq!(row(0.0, &options), 12);
		assert_eq!(row(-8.0, &options), 732);
		assert_eq!(row(0.0, &CostOptions { no_occlusion: true, ..Default::default() }), 732);
		assert_eq!(row(0.0, &options), 12);
	}

	#[test]
	fn a_missed_occluder_can_hide_a_same_named_sibling() {
		let mut model = ModelBuilder::new("Wall");
		let wall = model.part(&PartSpec { cframe: Affine3A::from_translation(-Vec3::Z * 10.0), size: Vec3::new(16.0, 10.0, 1.0), ..Default::default() });
		model.child(wall, InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(mesh_type::SPHERE)));
		model.part(&PartSpec { cframe: Affine3A::from_translation(-Vec3::Z * 40.0), size: Vec3::splat(2.0), ..Default::default() });
		let (analysis, scene) = analyze(model);
		assert_eq!(scene.parts[0].path, scene.parts[1].path);
		let view = view_north(&analysis);
		assert_eq!(view.occlusion.missed.len(), 1);
		let missed = &view.occlusion.missed[0];
		assert_eq!((missed.would_hide, missed.would_hide_triangles), (1, 12));
	}

	#[test]
	fn a_wall_hides_what_is_behind_it() {
		let mut model = ModelBuilder::new("Wall");
		grid(&mut model, 20, |index| PartSpec { material: [256, 512, 784, 800, 816, 832, 848, 864, 880, 896, 912, 928, 944, 960, 976, 992, 1008, 1024, 1040, 1056][index], size: Vec3::splat(2.0), ..Default::default() });
		let wall = PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 30.0, 45.0)), size: Vec3::new(400.0, 200.0, 4.0), material: PLASTIC, ..Default::default() };
		model.part(&wall);
		let (analysis, _) = analyze(model);
		let view = view(&analysis);
		assert_eq!(opaque(&view).draws, 1);
		assert_eq!(view.culled.occluded, 20);
		let frustum = analysis.view("test", &crate::render::camera::CameraSpec::LookAt { eye: [0.0, 60.0, 80.0], target: [0.0, 0.0, 0.0], fov: 70.0 }.place(None, 1644, 1116), 1644.0 / 1116.0, &CostOptions { no_occlusion: true, ..Default::default() });
		assert_eq!(opaque(&frustum).draws, 20);
		// the work: 21 objects tested, all of them occluders (the cubes too: a few pixels wide), the
		// wall, the largest, hiding the 20
		assert_eq!((view.occlusion.tested, view.occlusion.occluders, view.occlusion.hidden), (21, 21, 20));
		assert_eq!(view.occlusion.used[0].hidden, 20);
	}

	/// A mesh's occluder as the limit on its detail sees it: its flat faces, how much of its box they fill along each axis, its box.
	fn detailed(faces: u32, fill: [f32; 3], cframe: Affine3A, size: Vec3) -> Occluder {
		Occluder { part: None, block: None, bounds: cull::world_box(&cframe, size), cframe, inv_cframe: cframe.inverse(), size, shape: cull::Shape::block(&cframe, size), positions: Some(faces), detail: Some(meshes::Detail { faces, fill }), path: String::new(), mesh: None }
	}

	/// The cells of the occlusion buffer that meshes' boxes took on screen, faced straight on, when they began to hide a block
	/// behind them (client 0.751, occluder_many): their flat faces, and how full of them the box is seen so.
	#[test]
	fn a_mesh_hides_from_the_size_its_detail_asks() {
		let recorded = [
			(92, 0.76, 503.0), (128, 0.77, 697.0), (139, 0.88, 645.0), (178, 0.85, 874.0), (233, 1.0, 958.0), (288, 1.0, 1226.0), (364, 0.45, 3540.0), (512, 0.78, 2690.0),
			(529, 1.0, 2258.0), (714, 0.53, 5609.0), (1057, 1.0, 4228.0), (1876, 1.0, 7557.0), (2346, 0.85, 11329.0), (3064, 0.72, 16991.0),
		];
		for (faces, front, cells) in recorded {
			let needed = detailed(faces, [0.0, 0.0, front], Affine3A::IDENTITY, Vec3::ONE).cells_needed(Vec3::Z * 10.0);
			assert!((needed / cells - 1.0f32).abs() < 0.07, "{faces} faces filling {front} of the box: {needed}, the client's {cells}");
		}
		// A block has a fixed limit independent of mesh detail.
		let block = Occluder { positions: None, detail: None, ..detailed(6, [1.0; 3], Affine3A::IDENTITY, Vec3::ONE) };
		assert_eq!(block.cells_needed(Vec3::Z * 10.0), 21.0);
	}

	/// Small walls in front of a block (client 0.751). Their longer edges clear the
	/// pixel cutoff. The transition repeats at the same cell boundary across distances.
	#[test]
	fn a_small_wall_needs_enough_area_to_hide_a_block() {
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov: 70.0 }.place(None, 1280, 720);
		let aspect = 16.0 / 9.0;
		for distance in [400.0, 8_000.0, 24_000.0] {
			let cell = distance * 2.0 * 35_f32.to_radians().tan() / 256.0;
			let target = world_box(&Affine3A::from_translation(-Vec3::Z * distance * 1.6), Vec3::splat(cell * 1.6 * 0.24));
			for (width, height, hides) in [
				(1.75, 7.0, false),
				(2.0, 8.0, true),
				(8.0, 2.0, false), // 10 columns by 2 rows
				(3.75, 2.5, false),
				(3.78, 2.52, true),
				(3.76, 3.76, false),
				(3.78, 3.78, true),
			] {
				let size = Vec3::new(width, height, 0.08) * cell;
				let wall = Occluder { positions: None, detail: None, ..detailed(6, [1.0; 3], Affine3A::from_translation(-Vec3::Z * distance), size) };
				let mut depth = Culler::measured(&camera, aspect);
				let ranked = ranked_occluders([&wall], &depth, &camera, |_, _, _| unreachable!());
				depth.occlude_all(ranked.iter().map(|(_, wall)| (&wall.shape, 0)));
				assert_eq!(!depth.visible(target), hides, "{distance} studs, {width} by {height}");
			}
		}
	}

	/// At half-cell offsets a square can span five rows and columns even when
	/// both of its projected sides fall below the old two-pixel cutoff.
	#[test]
	fn a_small_wall_can_hide_a_block_between_grid_lines() {
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov: 70.0 }.place(None, 1280, 720);
		let cell = 400.0 * 2.0 * 35_f32.to_radians().tan() / 256.0;
		let centre = Vec3::new(cell * 4.0 / 9.0, cell * 0.5, -400.0);
		let target = world_box(&Affine3A::from_translation(centre * 1.6), Vec3::splat(cell * 1.6 * 0.24));
		for (width, height, cells, hides) in [
			(3.2, 3.5, 15.0, false),
			(3.5, 3.5, 25.0, true),
			// At 5.25 cells wide each edge extends one eighth into the next column.
			(5.24, 3.0, 15.0, false),
			(5.26, 3.0, 21.0, true),
			// Both thin walls qualify, but neither covers the target's cells.
			(5.625, 1.25, 21.0, false),
			(1.546875, 5.5, 21.0, false),
		] {
			let size = Vec3::new(width * 8.0 / 9.0, height, 0.08) * cell;
			let wall = Occluder { positions: None, detail: None, ..detailed(6, [1.0; 3], Affine3A::from_translation(centre), size) };
			let mut depth = Culler::measured(&camera, 16.0 / 9.0);
			assert_eq!(depth.block_cells(cull::box_corners(&wall.cframe, size)), cells);
			assert_eq!(wall.large_enough(&depth).is_ok(), cells >= 21.0);
			if width == 3.5 {
				assert!(wall.clears_pixel_limit(&depth));
				assert!(!detailed(1, [1.0; 3], wall.cframe, size).clears_pixel_limit(&depth));
			}
			let ranked = ranked_occluders([&wall], &depth, &camera, |_, _, _| unreachable!());
			depth.occlude_all(ranked.iter().map(|(_, wall)| (&wall.shape, 0)));
			assert_eq!(!depth.visible(target), hides, "{width} by {height}");
		}
	}

	/// A mesh whose box alone holds the camera hides what its faces stand before; a part's own shape does not (client 0.751: a building
	/// of a map, the camera a stud under the top of its box, hid the plants and lamps behind its roof).
	#[test]
	fn a_mesh_hides_from_a_camera_in_its_box() {
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov: 70.0 }.place(None, 1920, 1080);
		let hides = |positions: Option<u32>, detail: Option<meshes::Detail>| {
			// (a plate 10 studs ahead in a box 40 studs wide that holds the camera, 5 studs off its middle)
			let plate = cull::Shape::block(&Affine3A::from_translation(Vec3::new(0.0, 0.0, -10.0)), Vec3::new(12.0, 12.0, 1.0));
			let mesh = Occluder { shape: plate, positions, detail, ..detailed(6, [1.0; 3], Affine3A::from_translation(Vec3::new(0.0, 0.0, -5.0)), Vec3::splat(40.0)) };
			let culler = occluding(&[mesh], &camera, 1920.0 / 1080.0);
			[0.0, 30.0].map(|x| !culler.visible((Vec3::new(x - 1.0, -1.0, -31.0), Vec3::new(x + 1.0, 1.0, -29.0))))
		};
		assert_eq!(hides(Some(8), Some(meshes::Detail { faces: 6, fill: [1.0; 3] })), [true, false]);
		assert_eq!(hides(None, None), [false, false]);
	}

	/// Meshes turned to the camera 60 studs before them: the cells their turned extent was wide when they began to hide a block
	/// behind them (client 0.751, occluder_turned). Measured by the box around them in the world instead of their
	/// own, some of them would have to be a third larger.
	#[test]
	fn a_turned_mesh_is_measured_by_its_own_box() {
		type Case = (u32, [f32; 3], [f32; 3], (f32, f32), f32);
		let recorded: [Case; 14] = [
			(1288, [1.0, 1.0, 0.86], [10.0, 4.02, 2.32], (0.0, 0.0), 128.9),
			(1288, [1.0, 1.0, 0.86], [10.0, 4.02, 2.32], (0.0, 30.0), 133.6),
			(1288, [1.0, 1.0, 0.86], [10.0, 4.02, 2.32], (0.0, 45.0), 130.0),
			(1288, [1.0, 1.0, 0.86], [10.0, 4.02, 2.32], (35.0, 30.0), 105.0),
			(1167, [1.0; 3], [2.02, 10.0, 8.23], (0.0, 45.0), 91.0),
			(1167, [1.0; 3], [2.02, 10.0, 8.23], (35.0, 30.0), 132.4),
			(1101, [0.91, 1.0, 0.91], [9.98, 5.45, 10.0], (0.0, 30.0), 136.0),
			(706, [0.4, 1.0, 0.4], [7.45, 10.0, 7.46], (0.0, 0.0), 105.9),
			(706, [0.4, 1.0, 0.4], [7.45, 10.0, 7.46], (0.0, 45.0), 105.9),
			(2790, [0.57, 0.79, 0.57], [10.0, 6.75, 10.0], (0.0, 30.0), 275.0),
			(2790, [0.57, 0.79, 0.57], [10.0, 6.75, 10.0], (35.0, 30.0), 212.3),
			(988, [1.0, 0.7, 0.93], [10.0, 1.86, 3.76], (0.0, 60.0), 171.4),
			(296, [1.0; 3], [4.92, 10.0, 4.98], (0.0, 45.0), 45.4),
			(296, [1.0; 3], [4.92, 10.0, 4.98], (35.0, 30.0), 53.3),
		];
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov: 70.0 }.place(None, 1920, 1080);
		let aspect = 1920.0 / 1080.0;
		let culler = cull::Culler::measured(&camera, aspect);
		for (faces, fill, size, (pitch, yaw), across) in recorded {
			let turn = glam::Quat::from_rotation_x(pitch.to_radians()) * glam::Quat::from_rotation_y(yaw.to_radians());
			let extent = |size: Vec3| {
				let (low, high) = cull::world_box(&Affine3A::from_quat(turn), size);
				high - low
			};
			let size = Vec3::from(size);
			for (share, hides) in [(0.95, false), (1.05, true)] {
				let wide = extent(size).x.max(extent(size).y);
				let size = size * (across * share / 512.0 * 2.0 * 60.0 * 35f32.to_radians().tan() * aspect / wide);
				let place = Vec3::NEG_Z * (60.0 + extent(size).z * 0.5);
				let mesh = detailed(faces, fill, Affine3A::from_rotation_translation(turn, place), size);
				assert_eq!(mesh.large_enough(&culler).is_ok(), hides, "{faces} faces turned {pitch} and {yaw}, {across} cells wide times {share}: {:?}", mesh.large_enough(&culler));
			}
		}
	}

	#[test]
	fn any_material_and_thickness_occludes_and_a_ball_does() {
		const NEON: u32 = 288;
		for (wall, label) in [
			(PartSpec { size: Vec3::new(400.0, 200.0, 4.0), material: NEON, ..Default::default() }, "Neon"),
			(PartSpec { size: Vec3::new(400.0, 200.0, 0.05), material: PLASTIC, ..Default::default() }, "0.05 studs"),
			(PartSpec { size: Vec3::splat(400.0), shape: Some(0), ..Default::default() }, "a ball"),
		] {
			let mut model = ModelBuilder::new("Wall");
			grid(&mut model, 20, |_| PartSpec { size: Vec3::splat(2.0), ..Default::default() });
			let at = if label == "a ball" { Vec3::new(0.0, 30.0, -160.0) } else { Vec3::new(0.0, 30.0, 45.0) };
			model.part(&PartSpec { cframe: Affine3A::from_translation(at), ..wall });
			let view = view(&analyze(model).0);
			if label == "a ball" {
				// a ball behind the grid hides nothing of it, and nothing hides the ball
				assert_eq!(view.occlusion.hidden, 0, "{label}");
			} else {
				assert_eq!(view.occlusion.hidden, 20, "{label}");
			}
		}
		// a ball halfway between the camera and the grid, covering it
		let mut model = ModelBuilder::new("Ball");
		grid(&mut model, 20, |_| PartSpec { size: Vec3::splat(2.0), ..Default::default() });
		model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 30.0, 40.0)), size: Vec3::splat(60.0), shape: Some(0), ..Default::default() });
		assert_eq!(view(&analyze(model).0).occlusion.hidden, 20);
	}

	#[test]
	fn tested_objects_group_by_their_named_model() {
		assert_eq!(path_names(r#"Map.Assets.Bush["Plane.049"].Leaf"#), vec!["Map", "Assets", "Bush", "Plane.049", "Leaf"]);
		// a name that holds a double quote is written in single ones; what isn't a path is one name
		assert_eq!(path_names(r#"Map['5" pipe [old]'].Leaf"#), vec!["Map", r#"5" pipe [old]"#, "Leaf"]);
		assert_eq!(path_names("Map.[x['y"), vec!["Map.[x['y"]);
		assert!(path_names("").is_empty());
		for (path, parent) in [("Map.Leaf", "Map"), (r#"Map.Bush["Plane.049"]"#, "Map.Bush"), (r#"Map["v1.2"].Leaf"#, r#"Map["v1.2"]"#), ("Map", ""), ("", "")] {
			assert_eq!(parent_path(path), parent, "{path}");
		}
		assert_eq!(tested_group("MainLobby.Assets.Model.Model.challengedoor1.default"), "challengedoor1 (MainLobby.Assets.Model.Model)");
		assert_eq!(tested_group("MainLobby.Assets.Model.Part"), "loose parts in MainLobby.Assets.Model");
		assert_eq!(tested_group(r#"Map.Assets.Bush["Plane.049"]"#), "Bush (Map.Assets)");
	}

	#[test]
	fn mesh_decals_skip_zero_triangle_faces_while_block_decals_keep_all_six() {
		let temp = std::env::temp_dir().join(format!("r-object-cost-decal-test-{}", std::process::id()));
		let _ = std::fs::create_dir_all(&temp);
		let mesh_path = temp.join("flat_top.mesh");
		let mesh_text = concat!(
			"version 1.01\n2\n",
			"[-1,0,1][0,1,0][0,0,0][1,0,1][0,1,0][1,0,0][1,0,-1][0,1,0][0,1,0]",
			"[-1,0,1][0,1,0][0,0,0][1,0,-1][0,1,0][1,0,0][-1,0,-1][0,1,0][0,1,0]\n"
		);
		std::fs::write(&mesh_path, mesh_text).unwrap();
		let mesh_uri = format!("file://{}", mesh_path.to_string_lossy().replace('\\', "/"));

		let mut model = ModelBuilder::new("MeshDecal");
		let mp = model.child(
			model.model,
			InstanceBuilder::new("MeshPart")
				.with_name("Flat")
				.with_property("Size", rbx_dom_weak::types::Vector3::new(4.0, 0.2, 4.0))
				.with_property("InitialSize", rbx_dom_weak::types::Vector3::new(2.0, 0.1, 2.0))
				.with_property("MeshId", rbx_dom_weak::types::ContentId::from(mesh_uri))
				.with_property("CFrame", crate::scene::build::cframe(Affine3A::IDENTITY)),
		);
		for face in 0..6u32 {
			model.child(mp, InstanceBuilder::new("Texture").with_name(format!("T{face}")).with_property("Texture", "rbxasset://textures/face.png").with_property("Face", Enum::from_u32(face)));
		}
		let v = view(&analyze(model).0);
		let tex_batches: Vec<&Batch> = v.batches.iter().filter(|b| b.kind == Kind::Texture).collect();
		assert_eq!(tex_batches.iter().map(|b| b.draws).sum::<u64>(), 1);
		assert_eq!(tex_batches.iter().map(|b| b.triangles).sum::<u64>(), 2);

		// Plain block still submits all 6 faces x 2 tris = 12 tris
		let mut block_model = ModelBuilder::new("BlockDecal");
		let block = block_model.part(&PartSpec { size: Vec3::splat(4.0), ..Default::default() });
		for face in 0..6u32 {
			block_model.child(block, InstanceBuilder::new("Texture").with_name(format!("T{face}")).with_property("Texture", "rbxasset://textures/face.png").with_property("Face", Enum::from_u32(face)));
		}
		let bv = view(&analyze(block_model).0);
		let btex: Vec<&Batch> = bv.batches.iter().filter(|b| b.kind == Kind::Texture).collect();
		assert_eq!(btex.iter().map(|b| b.draws).sum::<u64>(), 6);
		assert_eq!(btex.iter().map(|b| b.triangles).sum::<u64>(), 12);
		let _ = std::fs::remove_dir_all(&temp);
	}

	/// Client 0.751 at quality 10: a block 50 studs off draws with one beside the camera while the box round everything in its cell holds the
	/// camera, whatever stretches it that far: another batch's part, one nobody sees, none longer than a cell and a half.
	#[test]
	fn a_block_batches_by_the_box_round_everything_in_its_cell() {
		const SLATE: u32 = 800;
		// (cells end every 128, 64 and 128 studs: the camera looks into the next one from 10 studs before it)
		let eye = Vec3::new(64.0, 32.0, 10.0);
		let block = |size: Vec3, position: Vec3, material: u32, clear: f32| block_at(size, position, clear).with_property("Material", Enum::from_u32(material));
		let draws = |quality: u32, bar: Option<(f32, f32)>| {
			let mut parts = vec![
				block(Vec3::ONE, Vec3::new(62.5, 32.0, 4.0), PLASTIC, 0.0),
				block(Vec3::ONE, Vec3::new(67.0, 35.0, 40.0), WOOD, 0.0),
				block(Vec3::ONE, Vec3::new(65.5, 32.0, -40.0), PLASTIC, 0.0),
				block(Vec3::ONE, Vec3::new(70.0, 46.0, -40.0), WOOD, 0.0),
			];
			parts.extend(bar.map(|(long, clear)| block(Vec3::new(2.0, 1.0, long), Vec3::new(64.0, 25.0, -2.0), SLATE, clear)));
			opaque(&seen_at(4, Some(quality), eye, parts, Vec::new())).draws
		};
		assert_eq!(draws(10, None), 3, "two bands of Plastic and a Wood block (the other is behind the camera)");
		assert_eq!([190.0, 195.0].map(|long| draws(10, Some((long, 0.0)))), [3, 4], "a bar of 190 studs stretches its cell's box, of 195 not");
		assert_eq!([190.0, 230.0].map(|long| draws(10, Some((long, 1.0)))), [2, 3], "nor does it matter that nobody sees it");
		assert_eq!(draws(4, None), 2, "level 4 knows no bands");
	}

	/// Client 0.751 at 960 x 540. The distant ribbon and face leave the view at level 5, the billboard stays.
	#[test]
	fn distant_trails_and_faces_leave_but_billboards_stay() {
		use crate::scene::trails::TrailPoint;
		use rbx_dom_weak::types::{UDim, UDim2};

		let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state) });
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov: 70.0 }.place(None, 960, 540);
		for (quality, distance, shown) in [(5, 32.0, 1), (21, 32.0, 1), (5, 1680.0, 0), (21, 1680.0, 1)] {
			let options = CostOptions { quality: Some(quality), ..Default::default() };
			let center = -Vec3::Z * distance;
			let mut model = ModelBuilder::new("Ribbon");
			let part = model.child(model.model, block_at(Vec3::ONE, center, 1.0));
			let a = model.child(part, InstanceBuilder::new("Attachment"));
			let b = model.child(part, InstanceBuilder::new("Attachment"));
			model.child(part, InstanceBuilder::new("Trail").with_property("Attachment0", a).with_property("Attachment1", b));
			let document = model.into_document();
			let mut scene = crate::scene::extract::extract(&document);
			let half = if distance == 32.0 { 2.0 } else { 16.0 };
			let trail = &mut scene.trails[0];
			trail.time = 4.0 / 60.0;
			for i in 0..5 {
				let at = center + Vec3::X * ((i as f32 - 2.0) * half);
				trail.points.push(TrailPoint { time: i as f32 / 60.0, position0: at + Vec3::Y * half, position1: at - Vec3::Y * half, starts_strip: i == 0 });
			}
			let view = Analysis::new(&scene, &document, &assets, &options).view("trail", &camera, 16.0 / 9.0, &options);
			assert_eq!(view.visible.trails, shown, "trail level {quality} at {distance}");

			for (class, expected) in [("SurfaceGui", shown), ("BillboardGui", 1)] {
				let full = UDim::new(1.0, 0);
				let tile = InstanceBuilder::new("Frame").with_property("Size", UDim2::new(full, full)).with_property("BorderSizePixel", 0i32);
				let gui = InstanceBuilder::new(class).with_property("AlwaysOnTop", true).with_property("MaxDistance", 3000f32).with_child(tile);
				let gui = if class == "SurfaceGui" {
					gui.with_property("Face", Enum::from_u32(2))
				} else {
					let side = UDim::new(0.0, 48);
					gui.with_property("Size", UDim2::new(side, side))
				};
				let size = if distance == 32.0 { Vec3::splat(8.0) } else { Vec3::new(64.0, 64.0, 1.0) };
				let view = seen_at(4, Some(quality), Vec3::ZERO, vec![block_at(size, center, 1.0).with_child(gui)], vec![]);
				assert_eq!(view.passes.get(&Pass::Ui).map_or(0, |count| count.draws), expected, "{class} level {quality} at {distance}");
			}
		}
	}

	#[test]
	fn edit_and_client_use_their_own_view_distances() {
		let mut model = ModelBuilder::new("World");
		model.part(&PartSpec { size: Vec3::splat(20.0), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -400.0)), ..Default::default() });
		let document = model.into_document();
		let scene = crate::scene::extract::extract(&document);
		let state = std::env::temp_dir().join(format!("r-object-cost-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&state) });
		let camera = crate::render::camera::CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, -1.0], fov: 70.0 }.place(None, 1280, 720);
		let draws = |studio, level| {
			let options = CostOptions { studio, quality: Some(level), no_occlusion: true, ..Default::default() };
			opaque(&Analysis::new(&scene, &document, &assets, &options).view("level", &camera, 16.0 / 9.0, &options)).draws
		};
		assert_eq!((draws(false, 1), draws(true, 1), draws(true, 4)), (1, 0, 1));
	}

	/// Client 0.751: how far ahead a second block stands when it stops drawing with the first, each in a cell of its own.
	#[test]
	fn copies_part_at_their_levels_distances() {
		let draws = |quality: u32, near: f32, far: f32| {
			let beside = |ahead: f32, side: f32| {
				let size = (ahead * 0.02).max(0.3);
				block_at(Vec3::splat(size), Vec3::new(side * (size * 0.5 + 0.02), 32.0, -ahead - size * 0.5), 0.0)
			};
			opaque(&seen_at(4, Some(quality), Vec3::new(0.0, 32.0, 0.0), vec![beside(near, -1.0), beside(far, 1.0)], Vec::new())).draws
		};
		for (quality, before, edge) in [(5, 0.5, 10.0), (8, 0.5, 40.0), (8, 41.0, 119.0), (10, 0.5, 2.0), (10, 2.1, 99.0), (10, 100.0, 241.0), (16, 0.5, 190.0), (16, 192.0, 393.0), (16, 397.0, 811.8), (21, 0.5, 600.0), (21, 606.0, 1200.0)] {
			assert_eq!([edge * 0.98, edge * 1.02].map(|far| draws(quality, before, far)), [1, 2], "level {quality}: {edge}");
		}
		assert_eq!(draws(4, 0.5, 1500.0), 1, "level 4 knows no bands");
	}

	/// Two copies of a mesh in one cell of the world, 200 and 300 studs off: the far one keeps its full detail with a near one of its own
	/// RenderFidelity, not with one of another (client 0.751: trees of 1,242 triangles at Performance and at Automatic).
	#[test]
	fn copies_of_another_fidelity_take_a_level_of_their_own() {
		let temp = std::env::temp_dir().join(format!("r-object-cost-fidelity-test-{}", std::process::id()));
		std::fs::create_dir_all(&temp).unwrap();
		let path = temp.join("hundred.mesh");
		let triangle = "[-1,-1,0][0,0,1][0,0,0][1,-1,0][0,0,1][1,0,0][0,1,0.5][0,0,1][0,1,0]";
		std::fs::write(&path, format!("version 1.01\n100\n{}\n", triangle.repeat(100))).unwrap();
		let uri = format!("file://{}", path.to_string_lossy().replace('\\', "/"));
		let drawn = |near: u32| {
			let mut model = ModelBuilder::new("Trees");
			for (fidelity, x, ahead) in [(near, 10.0, 205.0), (crate::lod::PERFORMANCE, 30.0, 305.0)] {
				let tree = InstanceBuilder::new("MeshPart")
					.with_property("Size", rbx_dom_weak::types::Vector3::new(10.0, 10.0, 10.0))
					.with_property("InitialSize", rbx_dom_weak::types::Vector3::new(2.0, 2.0, 0.1))
					.with_property("RenderFidelity", Enum::from_u32(fidelity))
					.with_property("MeshId", rbx_dom_weak::types::ContentId::from(uri.clone()))
					.with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(x, 10.0, 180.0 - ahead))));
				model.child(model.model, tree);
			}
			let camera = crate::render::camera::CameraSpec::LookAt { eye: [20.0, 10.0, 180.0], target: [20.0, 10.0, 0.0], fov: 70.0 }.place(None, 1920, 1080);
			let (analysis, scene) = analyze(model);
			// A Performance copy's generated levels change the camera and local light counts. The file has only one level for the sun.
			let tree = analysis.items.iter().find(|item| item.lod.is_some_and(|rule| rule.fidelity == crate::lod::PERFORMANCE)).unwrap();
			let maps = in_maps(tree, &scene.parts[tree.part.unwrap()], &analysis.meshes);
			assert_eq!(maps.lamps, [100, 49, 24]);
			assert_eq!(maps.sun, [100; 4]);
			opaque(&analysis.view("trees", &camera, 1920.0 / 1080.0, &CostOptions::default())).triangles
		};
		assert_eq!([crate::lod::PERFORMANCE, crate::lod::AUTOMATIC].map(drawn), [200, 149]);
		let _ = std::fs::remove_dir_all(&temp);
	}

	#[test]
	fn a_client_quality_bar_is_spread_over_the_engine_levels() {
		let mut model = ModelBuilder::new("QualityDist");
		model.part(&PartSpec { name: "Near".into(), cframe: Affine3A::from_translation(Vec3::new(-40.0, 0.0, -100.0)), size: Vec3::splat(20.0), ..Default::default() });
		model.part(&PartSpec { name: "Far".into(), cframe: Affine3A::from_translation(Vec3::new(40.0, 0.0, -1000.0)), size: Vec3::splat(20.0), ..Default::default() });
		let document = model.into_document();
		let scene = crate::scene::extract::extract(&document);
		let state = std::env::temp_dir().join(format!("r-object-cost-qual-test-{}", std::process::id()));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&state) });
		let cam = crate::render::camera::CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: [0.0, 0.0, -100.0], fov: 70.0 }.place(None, 1920, 1080);

		let edit2 = CostOptions { quality: Some(2), ..Default::default() };
		let client3 = CostOptions { client_quality: Some(3), ..Default::default() };
		let client1 = CostOptions { client_quality: Some(1), ..Default::default() };

		let v_e2 = Analysis::new(&scene, &document, &assets, &edit2).view("v", &cam, 16.0 / 9.0, &edit2);
		let v_c3 = Analysis::new(&scene, &document, &assets, &client3).view("v", &cam, 16.0 / 9.0, &client3);
		let v_c1 = Analysis::new(&scene, &document, &assets, &client1).view("v", &cam, 16.0 / 9.0, &client1);

		assert_eq!(v_e2.visible.parts, 1);
		assert_eq!(v_c3.visible.parts, 2);
		assert_eq!(v_c1.visible.parts, 1);

		let q_e2 = prices::Quality::of_scale(edit2.quality(), edit2.client_quality, true);
		let q_c3 = prices::Quality::of_scale(client3.quality(), client3.client_quality, true);
		assert_eq!((q_e2.scale, q_e2.view_distance, q_e2.mapping_basis), ("edit", 800.0, None));
		assert_eq!((q_c3.scale, q_c3.client_level, q_c3.level, q_c3.view_distance), ("client", Some(3), 5, 1600.0));
		assert!(q_c3.mapping_basis.is_some_and(|s| s.contains("unmeasured")));
		assert!(!q_c3.sun_shadows && !q_c3.per_pixel_lights && !q_c3.bloom);
		let _ = std::fs::remove_dir_all(&state);
	}

	#[test]
	fn special_mesh_decals_draw_the_whole_mesh_and_many_mesh_decals_warn_uncalibrated() {
		let temp = std::env::temp_dir().join(format!("r-object-cost-special-decal-test-{}", std::process::id()));
		let _ = std::fs::create_dir_all(&temp);
		// Tilted triangle (normal ≈ (+0.577, +0.577, +0.577)): the dominant axis gives it to one face.
		let tilted_path = temp.join("tilted.mesh");
		let mut tilted_body = String::from("version 1.01\n1000\n");
		for _ in 0..1000 {
			tilted_body.push_str("[1,0,0][0,1,0][0,0,0][0,1,0][0,1,0][1,0,0][0,0,1][0,1,0][0,1,0]");
		}
		tilted_body.push('\n');
		std::fs::write(&tilted_path, &tilted_body).unwrap();
		let mesh_uri = format!("file://{}", tilted_path.to_string_lossy().replace('\\', "/"));

		// a FileMesh with 6 Textures draws the whole mesh for each, whichever way its triangles face, in one draw (client 0.751: an arm
		// of 44 triangles with a Decal on every face two draws, 308 triangles)
		let mut sp_model = ModelBuilder::new("SpecialDecal");
		let part = sp_model.part(&PartSpec { size: Vec3::splat(4.0), ..Default::default() });
		sp_model.child(
			part,
			InstanceBuilder::new("SpecialMesh")
				.with_property("MeshType", Enum::from_u32(mesh_type::FILE_MESH))
				.with_property("MeshId", rbx_dom_weak::types::ContentId::from(mesh_uri.clone())),
		);
		for face in 0..6u32 {
			sp_model.child(part, InstanceBuilder::new("Texture").with_name(format!("T{face}")).with_property("Texture", "rbxasset://textures/face.png").with_property("Face", Enum::from_u32(face)));
		}
		let sp_v = view(&analyze(sp_model).0);
		let sp_tex: Vec<&Batch> = sp_v.batches.iter().filter(|b| b.kind == Kind::Texture).collect();
		assert_eq!(sp_tex.iter().map(|b| b.draws).sum::<u64>(), 1, "whatever the face");
		assert_eq!(sp_tex.iter().map(|b| b.triangles).sum::<u64>(), 6000, "each of the six draws the mesh's 1000 triangles");

		// MeshPart with 24 textures (24 * 1000 = 24,000 tris) triggers honest uncalibrated upper-bound warning
		let mut warn_model = ModelBuilder::new("WarnMeshDecal");
		for i in 0..24 {
			let mp = warn_model.child(
				warn_model.model,
				InstanceBuilder::new("MeshPart")
					.with_name(format!("M{i}"))
					.with_property("Size", rbx_dom_weak::types::Vector3::new(2.0, 2.0, 2.0))
					.with_property("InitialSize", rbx_dom_weak::types::Vector3::new(2.0, 2.0, 2.0))
					.with_property("MeshId", rbx_dom_weak::types::ContentId::from(mesh_uri.clone()))
					.with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new((i as f32) * 3.0, 0.0, 0.0)))),
			);
			// Face 0 (Right +X) wins the (+1,+1,+1) tie in box_face
			warn_model.child(mp, InstanceBuilder::new("Texture").with_name("T0").with_property("Texture", "rbxasset://textures/face.png").with_property("Face", Enum::from_u32(0)));
		}
		let (warn_analysis, _) = analyze(warn_model);
		assert!(
			warn_analysis.warnings.iter().any(|w| w.contains("is calibrated on one MeshPart's face only, and on no union") && w.contains("upper bound")),
			"expected honest uncalibrated upper-bound warning, got: {:?}",
			warn_analysis.warnings
		);
		let _ = std::fs::remove_dir_all(&temp);
	}

	/// A solid file's mesh of ForceField without a TextureId is sorted with the see-through parts, so it parts a run of them as one
	/// of them does; in SmoothPlastic, which it looks like, it doesn't.
	#[test]
	fn a_force_field_mesh_without_a_picture_sorts_with_what_blends() {
		let folder = std::env::temp_dir().join(format!("r-object-cost-field-mesh-{}", std::process::id()));
		std::fs::create_dir_all(&folder).unwrap();
		let file = folder.join("one.mesh");
		std::fs::write(&file, "version 1.01\n1\n[1,0,0][0,0,1][0,0,0][0,1,0][0,0,1][1,0,0][0,0,0][0,0,1][0,1,0]\n").unwrap();
		let mesh = rbx_dom_weak::types::ContentId::from(format!("file://{}", file.to_string_lossy().replace('\\', "/")));
		let between = |material: u32| {
			let special = InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(mesh_type::FILE_MESH)).with_property("MeshId", mesh.clone());
			let middle = block_at(Vec3::splat(3.0), Vec3::new(0.0, 0.0, -30.0), 0.0).with_property("Material", Enum::from_u32(material)).with_child(special);
			let parts = vec![block_at(Vec3::splat(2.0), Vec3::new(-6.0, 0.0, -20.0), 0.5), middle, block_at(Vec3::splat(2.0), Vec3::new(6.0, 0.0, -40.0), 0.5)];
			opaque(&seen_from(Vec3::ZERO, parts, Vec::new())).draws
		};
		assert_eq!([SMOOTH_PLASTIC, FORCEFIELD].map(between), [2, 3]);
		let _ = std::fs::remove_dir_all(&folder);
	}

	#[test]
	fn a_highlight_with_neither_fill_nor_outline_draws_nothing() {
		let drawn = |transparency: f32| {
			let mut model = ModelBuilder::new("Highlights");
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, 0.0)), size: Vec3::splat(4.0), ..Default::default() });
			model.child(part, InstanceBuilder::new("Highlight").with_property("FillTransparency", transparency).with_property("OutlineTransparency", transparency));
			opaque(&view(&analyze(model).0))
		};
		assert_eq!((drawn(1.0), drawn(0.5)), (Count { draws: 1, triangles: 12 }, Count { draws: 2, triangles: 24 }));
	}

	/// A MeshPart of no asset, shown or invisible, by itself and under a Highlight; one whose mesh is refused or not read here
	/// still counts a draw.
	#[test]
	fn a_mesh_that_is_no_asset_draws_nothing() {
		let folder = std::env::temp_dir().join(format!("r-object-cost-no-mesh-{}", std::process::id()));
		std::fs::create_dir_all(&folder).unwrap();
		std::fs::write(folder.join("unreadable.mesh"), "not a mesh").unwrap();
		let drawn = |class: &str, file: &str, transparency: f32, highlight: bool| {
			let uri = format!("file://{}", folder.join(file).to_string_lossy().replace('\\', "/"));
			let mut model = ModelBuilder::new("NoMesh");
			let mesh = rbx_dom_weak::types::ContentId::from(uri);
			let part = InstanceBuilder::new(class)
				.with_property("Size", rbx_dom_weak::types::Vector3::new(4.0, 4.0, 4.0))
				.with_property("Transparency", transparency)
				.with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(0.0, 2.0, 0.0))));
			let part = if class == "MeshPart" {
				part.with_property("InitialSize", rbx_dom_weak::types::Vector3::new(4.0, 4.0, 4.0)).with_property("MeshId", mesh)
			} else {
				part.with_child(InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(mesh_type::FILE_MESH)).with_property("MeshId", mesh))
			};
			let part = model.child(model.model, part);
			model.child(part, InstanceBuilder::new("Decal").with_property("Texture", "rbxasset://textures/face.png"));
			if highlight {
				model.child(part, InstanceBuilder::new("Highlight"));
			}
			let analysis = analyze(model).0;
			(view(&analysis).total.draws, analysis.warnings.iter().filter(|warning| warning.contains("no such mesh")).count())
		};
		for class in ["MeshPart", "Part"] {
			let nothing = drawn(class, "none.mesh", 1.0, false).0;
			for (transparency, highlight) in [(0.0, false), (0.0, true), (1.0, true)] {
				assert_eq!(drawn(class, "none.mesh", transparency, highlight), (nothing, 1), "{class}, Transparency {transparency}, a Highlight {highlight}");
				assert!(drawn(class, "unreadable.mesh", transparency, highlight) > (nothing, 0), "{class}, one that is there and can't be read, {transparency}, {highlight}");
			}
		}
		let _ = std::fs::remove_dir_all(&folder);
	}

	/// Parts side by side in client 0.751 that should show a mesh and name none: a MeshPart, and one with a SpecialMesh.
	#[test]
	fn a_part_that_names_no_mesh_draws_a_block() {
		let number = rbx_dom_weak::types::Enum::from_u32;
		let (mesh_part, special, block) = (0, 1, 2);
		let part = |kind: u32, material: u32, side: f32, transparency: f32, faces: &[u32]| {
			let part = block_at(Vec3::splat(3.0), Vec3::new(side, 0.0, -30.0), transparency).with_property("Material", number(material));
			let part = part.with_children(faces.iter().map(|&face| InstanceBuilder::new("Decal").with_property("Texture", "rbxassetid://1").with_property("Face", number(face))));
			match kind {
				0 => part.with_class("MeshPart"),
				1 => part.with_child(InstanceBuilder::new("SpecialMesh").with_property("MeshType", number(mesh_type::FILE_MESH))),
				_ => part,
			}
		};
		let drawn = |parts: Vec<InstanceBuilder>| {
			let count = opaque(&seen_from(Vec3::ZERO, parts, Vec::new()));
			(count.draws, count.triangles)
		};
		// Enum.Material: Plastic, Wood, Brick, Marble, Neon
		let five = |kind: u32, transparency: f32, faces: &[u32]| drawn([PLASTIC, WOOD, 848, 784, 288].iter().enumerate().map(|(i, &material)| part(kind, material, i as f32 * 4.0 - 8.0, transparency, faces)).collect());
		assert_eq!([five(mesh_part, 0.0, &[]), five(mesh_part, 0.5, &[]), five(mesh_part, 0.0, &[2])], [(1, 60); 3], "five MeshParts of five materials, with a Decal each too");
		assert_eq!([five(special, 0.0, &[]), five(special, 0.0, &[2])], [(1, 60), (2, 120)], "five SpecialMeshes, whose Decals cover all of the block");
		let two = |kind: u32, other: u32| drawn(vec![part(kind, WOOD, -4.0, 0.0, &[]), part(other, WOOD, 4.0, 0.0, &[])]);
		assert_eq!([two(mesh_part, block), two(special, block), two(mesh_part, special)], [(2, 24); 3], "each apart from the others");
		assert_eq!(drawn(vec![part(special, WOOD, -4.0, 0.0, &[1, 2]), part(special, WOOD, 4.0, 0.0, &[1, 2])]), (2, 72), "Decals on two faces");
		assert_eq!([mesh_part, special].map(|kind| drawn(vec![part(kind, WOOD, 0.0, 1.0, &[2])])), [(0, 0), (1, 12)], "invisible");
		let ball = block_at(Vec3::splat(3.0), Vec3::new(0.0, 0.0, -40.0), 0.0).with_property("Shape", number(0));
		assert_eq!(drawn(vec![block_at(Vec3::new(30.0, 30.0, 1.0), Vec3::Z * -20.0, 0.0).with_class("MeshPart"), ball]), (2, 444), "one hides nothing behind it");
	}

	/// The draws and triangles that Highlights add in client 0.751, each one's alone and all together, the parts standing on
	/// both sides of a cell's edge.
	#[test]
	fn a_part_shows_one_highlight_and_batches_by_cell_under_it() {
		// (what holds the parts, from which each Highlight hangs: 0 the Model, 1 a Model in it, 2 the last part, 3 the World with
		// the Model its Adornee)
		let added = |parts: &[(u32, f32)], inner: usize, over: &[u8], enabled: &[bool]| {
			let make = |enabled: &[bool]| {
				let mut model = ModelBuilder::new("World");
				let elsewhere = over.iter().zip(enabled).find(|(over, _)| **over == 3).map(|(_, &on)| model.child(model.model, InstanceBuilder::new("Highlight").with_property("Enabled", on)));
				let holder = model.child(model.model, InstanceBuilder::new("Model").with_name("Holder"));
				let within = model.child(holder, InstanceBuilder::new("Model").with_name("Within"));
				let mut last = holder;
				for (index, &(material, x)) in parts.iter().enumerate() {
					let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(x, 4.0, -30.0)), size: Vec3::splat(1.5), ..Default::default() });
					model.set(part, "Material", Enum::from_u32(material));
					model.dom.transfer_within(part, if index < inner { within } else { holder });
					last = part;
				}
				if let Some(elsewhere) = elsewhere {
					model.set(elsewhere, "Adornee", holder);
				}
				for (over, &on) in over.iter().zip(enabled).filter(|(over, _)| **over != 3) {
					model.child([holder, within, last][*over as usize], InstanceBuilder::new("Highlight").with_property("Enabled", on).with_property("FillTransparency", 1f32));
				}
				opaque(&view_north(&analyze(model).0))
			};
			let (off, on) = (make(&vec![false; enabled.len()]), make(enabled));
			(on.draws - off.draws, on.triangles - off.triangles)
		};
		let (plastic, wood) = (272, 512); // Enum.Material
		let row: Vec<(u32, f32)> = (1..=3).map(|i| (plastic, (i - 2) as f32 * 2.5)).collect();
		let seven: Vec<(u32, f32)> = (1..=7).map(|i| (plastic, (i - 4) as f32 * 2.5)).collect();
		assert_eq!(added(&seven, 0, &[0], &[true]), (2, 84), "seven alike in two cells");
		assert_eq!(added(&[(plastic, 2.0), (wood, 4.0), (plastic, 6.0)], 0, &[0], &[true]), (2, 36), "two materials in one");
		assert_eq!(added(&row, 0, &[0, 0], &[true, false]), (0, 0), "two in one Model, the first enabled");
		assert_eq!(added(&row, 0, &[0, 0], &[false, true]), (2, 36), "the second enabled");
		assert_eq!(added(&row, 0, &[0, 0], &[true, true]), (2, 36), "both");
		assert_eq!(added(&row, 0, &[3, 0], &[true, true]), (2, 36), "one elsewhere, over the Model");
		assert_eq!(added(&row, 0, &[0, 2], &[true, false]), (2, 24), "one over a part of it");
		assert_eq!(added(&row, 0, &[0, 2], &[true, true]), (3, 36), "both of those");
		let (inner, outer) = ([(plastic, -2.5), (plastic, 0.0), (plastic, 2.5), (plastic, 5.0)], [true, true]);
		assert_eq!(added(&inner, 3, &[1, 0], &[false, true]), (1, 12), "a Model in the Model: the outer one's");
		assert_eq!(added(&inner, 3, &[1, 0], &outer), (3, 48), "and both");
	}

	/// Client 0.751: of a Highlight in a Model and one outside with the Model its Adornee, the last attached counts, wherever the
	/// Model has been since.
	#[test]
	fn the_highlight_last_attached_to_a_model_shows() {
		use crate::scene::playback::{Action, Playback};
		let mut model = ModelBuilder::new("World");
		let fighter = model.child(model.model, InstanceBuilder::new("Model").with_name("Fighter"));
		for index in 0..4 {
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(index as f32 * 3.0 - 4.5, 4.0, -30.0)), size: Vec3::splat(2.0), ..Default::default() });
			model.dom.transfer_within(part, fighter);
		}
		model.child(fighter, InstanceBuilder::new("Highlight").with_name("Own").with_property("Enabled", false));
		// (after the Model in the file, so that it is also the file's last until the Model has left and come back)
		model.child(model.model, InstanceBuilder::new("Highlight").with_name("Turn"));
		model.child(model.model, InstanceBuilder::new("Folder").with_name("Stash"));
		let mut document = model.into_document();
		let set = |at: f32, target: &str, name: &str, value: &str| Action { at, target: format!("World.{target}"), set: [(name.to_string(), serde_json::json!(value))].into(), ..Default::default() };
		let parent = |at: f32, target: &str, to: &str| Action { at, target: format!("World.{target}"), parent: Some(to.into()), ..Default::default() };
		let actions = vec![
			set(0.1, "Turn", "Adornee", "World.Fighter"),
			parent(0.2, "Fighter", "World.Stash"),
			parent(0.3, "Fighter", "World"),
			parent(0.4, "Fighter.Own", "World.Stash"),
			parent(0.5, "Fighter.Own", "World.Fighter"),
			parent(0.6, "Turn", "World.Stash"),
			parent(0.7, "Turn", "World"),
		];
		let mut outlined = |time: f32| {
			let playback = Playback { time, actions: actions.clone(), ..Default::default() };
			let undo = playback.resolve(&document).unwrap().apply_state(&mut document).unwrap();
			let scene = crate::scene::extract::extract(&document);
			let undrawn = undrawn(&scene, &document);
			let shown = scene.parts.iter().filter(|part| part.path.contains("Fighter")).filter_map(|part| undrawn.highlight_on(&document, part.referent?)).filter_map(|highlight| document.dom.get_by_ref(highlight));
			let shown = shown.map(|highlight| highlight.name.clone()).collect::<Vec<_>>();
			undo.restore(&mut document);
			assert!(document.attached.is_empty() && shown.iter().all(|name| *name == shown[0]), "at {time}: {shown:?}");
			shown.first().cloned().unwrap_or_default()
		};
		assert_eq!([0.15, 0.35, 0.45, 0.55, 0.75].map(&mut outlined), ["Turn", "Turn", "Turn", "Own", "Turn"]);
	}

	/// What client 0.751 drew of the parts of a Model or Folder under a Highlight whose fill and outline are both transparent.
	#[test]
	fn a_highlight_makes_the_invisible_parts_it_covers_draw() {
		let (block, wedge) = (1, 3); // Enum.PartType
		// (its class and Humanoid, the Highlight's Enabled if there is one, each part's shape, place and transparency)
		let drawn = |class: &str, humanoid: bool, highlight: Option<bool>, parts: &[(u32, Vec3, f32)]| {
			let mut model = ModelBuilder::new("World");
			let holder = model.child(model.model, InstanceBuilder::new(class).with_name("Holder"));
			if humanoid {
				model.child(holder, InstanceBuilder::new("Humanoid"));
			}
			for &(shape, at, transparency) in parts {
				let part = model.part(&PartSpec { shape: Some(shape), cframe: Affine3A::from_translation(at + Vec3::new(0.0, 0.0, -30.0)), size: Vec3::splat(2.0), transparency, ..Default::default() });
				model.dom.transfer_within(part, holder);
			}
			if let Some(enabled) = highlight {
				model.child(holder, InstanceBuilder::new("Highlight").with_property("Enabled", enabled).with_property("FillTransparency", 1f32).with_property("OutlineTransparency", 1f32));
			}
			opaque(&view_north(&analyze(model).0))
		};
		let row = [(block, Vec3::new(-3.0, 0.0, 0.0), 1.0), (block, Vec3::ZERO, 1.0), (block, Vec3::new(3.0, 0.0, 0.0), 1.0)];
		let (nothing, row_drawn) = (Count::default(), Count { draws: 1, triangles: 36 });
		assert_eq!(drawn("Model", false, None, &row), nothing, "without a Highlight");
		assert_eq!(drawn("Model", false, Some(true), &row), row_drawn, "three in a Model");
		assert_eq!(drawn("Model", false, Some(false), &row), row_drawn, "a Highlight that is not Enabled");
		assert_eq!(drawn("Folder", false, Some(true), &row), nothing, "a Folder");
		assert_eq!(drawn("Model", true, Some(true), &row), nothing, "a Humanoid's model");
		// they draw among the see-through parts: with those of their shape and material, a draw apart where another lies between
		let deep = |middle| [(block, Vec3::new(-3.0, 0.0, 0.0), 1.0), (middle, Vec3::new(0.0, 0.0, -5.0), 0.5), (block, Vec3::new(3.0, 0.0, -10.0), 1.0)];
		assert_eq!(drawn("Model", false, Some(true), &deep(block)), row_drawn, "round a half-transparent block");
		assert_eq!(drawn("Model", false, Some(true), &deep(wedge)).draws, 3, "round a half-transparent wedge");
	}

	/// A block with a Decal behind a wall in client 0.751, under a Highlight that shows nothing.
	#[test]
	fn what_a_highlight_covers_is_never_hidden() {
		let behind = |highlight: Option<bool>, humanoid: bool, transparency: f32| {
			let mut model = ModelBuilder::new("World");
			model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -10.0)), size: Vec3::new(30.0, 20.0, 0.5), ..Default::default() });
			let holder = model.child(model.model, InstanceBuilder::new("Model"));
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -40.0)), size: Vec3::splat(2.0), transparency, ..Default::default() });
			model.child(part, InstanceBuilder::new("Decal").with_property("Texture", "rbxassetid://1").with_property("Face", Enum::from_u32(2)));
			model.dom.transfer_within(part, holder);
			if humanoid {
				model.child(holder, InstanceBuilder::new("Humanoid"));
			}
			if let Some(enabled) = highlight {
				model.child(holder, InstanceBuilder::new("Highlight").with_property("Enabled", enabled).with_property("FillTransparency", 1f32).with_property("OutlineTransparency", 1f32));
			}
			opaque(&view_north(&analyze(model).0)).triangles - 12
		};
		assert_eq!(behind(None, false, 0.0), 0, "without a Highlight");
		assert_eq!([true, false].map(|enabled| behind(Some(enabled), false, 0.0)), [14; 2], "with one, enabled or not");
		assert_eq!(behind(Some(false), false, 0.5), 14, "see-through");
		assert_eq!(behind(Some(true), true, 0.0), 0, "a Humanoid's model");
	}

	/// Draws of what stands in the world, without the sky's.
	fn world_draws(view: &ViewCost) -> u64 {
		[Pass::Opaque, Pass::Transparent, Pass::Ui].iter().filter_map(|pass| view.passes.get(pass)).map(|count| count.draws).sum()
	}

	/// One thing behind the middle of a wide wall in client 0.751, `hide_kinds`: draws beside the wall's own.
	#[test]
	fn a_wall_hides_all_but_trusses_heads_cylinder_meshes_and_adornments() {
		let behind = |part: PartSpec, inside: Option<InstanceBuilder>| {
			let mut model = ModelBuilder::new("World");
			model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -10.0)), size: Vec3::new(30.0, 20.0, 0.5), ..Default::default() });
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -40.0)), size: Vec3::new(2.0, 1.0, 1.0), ..part });
			if let Some(inside) = inside {
				model.child(part, inside);
			}
			world_draws(&view_north(&analyze(model).0)) - 1
		};
		let mesh = |kind: u32| InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(kind));
		assert_eq!(behind(PartSpec::default(), None), 0, "a block");
		assert_eq!([mesh_type::TORSO, mesh_type::SPHERE, mesh_type::CYLINDER, mesh_type::WEDGE, mesh_type::BRICK].map(|kind| behind(PartSpec::default(), Some(mesh(kind)))), [0; 5], "other SpecialMeshes");
		assert_eq!(behind(PartSpec::default(), Some(mesh(mesh_type::HEAD))), 1, "a Head");
		assert_eq!(behind(PartSpec::default(), Some(mesh(mesh_type::HEAD).with_property("Scale", rbx_dom_weak::types::Vector3::new(1.25, 1.25, 1.25)))), 1, "a scaled one");
		assert_eq!(behind(PartSpec { transparency: 0.5, ..Default::default() }, Some(mesh(mesh_type::HEAD))), 1, "a see-through one");
		assert_eq!(behind(PartSpec::default(), Some(InstanceBuilder::new("CylinderMesh"))), 1, "a CylinderMesh");
		assert_eq!(behind(PartSpec::default(), Some(InstanceBuilder::new("BlockMesh"))), 0, "a BlockMesh");
		assert_eq!(behind(PartSpec::default(), Some(InstanceBuilder::new("BoxHandleAdornment"))), 1, "a handle on a block");
		assert_eq!(behind(PartSpec { class: "TrussPart", ..Default::default() }, None), 1, "a truss");
		assert_eq!(behind(PartSpec { class: "MeshPart", ..Default::default() }, None), 1, "a MeshPart without a mesh");
		// (a Humanoid's model hides as a whole, its Head with it)
		let mut model = ModelBuilder::new("World");
		model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -10.0)), size: Vec3::new(30.0, 20.0, 0.5), ..Default::default() });
		let head = block_at(Vec3::new(2.0, 1.0, 1.0), Vec3::new(0.0, 0.0, -40.0), 0.0).with_name("Head").with_child(mesh(mesh_type::HEAD));
		model.child(model.model, InstanceBuilder::new("Model").with_children([InstanceBuilder::new("Humanoid"), head]));
		assert_eq!(world_draws(&view_north(&analyze(model).0)), 1, "the wall alone, before a character's Head");
	}

	/// With a limit of 1,000 the two signs together cost 3 draws and 52 triangles at 1,291 studs
	/// (900 ahead) in client 0.751. At 1,324 (1,227 ahead) both are gone. Use the same runs on one part.
	#[test]
	fn billboard_range_culls_all_the_runs_together() {
		use rbx_dom_weak::types::{UDim, UDim2};

		let at = |across: f32, ahead: f32, header: bool| {
			let mut model = ModelBuilder::new("Signs");
			let place = Vec3::new(across, 0.0, -ahead);
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(place), size: Vec3::ONE, transparency: 1.0, ..Default::default() });
			let size = UDim2::new(UDim::new(0.0, 260), UDim::new(0.0, 128));
			let full = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
			let sign = || InstanceBuilder::new("BillboardGui").with_property("Size", size).with_property("MaxDistance", 1000f32);
			let text = |s: &str| InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32).with_property("Size", full).with_property("Text", s);
			let gui = model.child(part, sign());
			model.child(gui, InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", full));
			model.child(gui, text("Hello"));
			if header {
				model.child(part, sign().with_child(text("12345678901234567890")));
			}
			view_north(&analyze(model).0).passes.get(&Pass::Ui).copied().unwrap_or_default()
		};
		assert_eq!(at(926.0, 900.0, true), Count { draws: 3, triangles: 52 });
		assert_eq!(at(926.0, 900.0, false), Count { draws: 2, triangles: 12 });
		assert_eq!(at(498.0, 1227.0, true), Count::default());
		assert_eq!(at(350.0, 1250.0, false), Count::default());
	}

	#[test]
	fn billboard_range_uses_depth_to_the_anchor() {
		use rbx_dom_weak::types::{UDim, UDim2, Vector3};
		let drawn = |class: &str, away: f32, off: f32, offset: f32, limit: f32| {
			let size = |scale: f32, pixels: i32| UDim2::new(UDim::new(scale, pixels), UDim::new(scale, pixels));
			let gui = InstanceBuilder::new(class).with_property("MaxDistance", limit).with_property("Face", Enum::from_u32(2));
			let gui = gui.with_property("Size", size(0.0, 20)).with_property("StudsOffsetWorldSpace", Vector3::new(0.0, 0.0, offset));
			let gui = gui.with_child(InstanceBuilder::new("Frame").with_property("Size", size(1.0, 0)).with_property("BorderSizePixel", 0i32));
			let mut model = ModelBuilder::new("Far");
			let place = Vec3::new(off.to_radians().sin(), 0.0, -off.to_radians().cos()) * away;
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(place), size: Vec3::ONE, transparency: 1.0, ..Default::default() });
			model.child(part, gui);
			view_north(&analyze(model).0).passes.get(&Pass::Ui).copied().unwrap_or_default().draws
		};
		assert_eq!([0.0, 45.0].map(|off| drawn("BillboardGui", 130.0, off, 0.0, 100.0)), [0, 1]);
		assert_eq!([99.0, 102.0].map(|away| drawn("BillboardGui", away, 0.0, 0.0, 100.0)), [1, 0]);
		assert_eq!([140.0, 144.0].map(|away| drawn("BillboardGui", away, 45.0, 0.0, 100.0)), [1, 0]);
		assert_eq!(drawn("BillboardGui", 112.0, 0.0, 20.0, 100.0), 0);
		assert_eq!(drawn("BillboardGui", 165.0, 0.0, 0.0, 0.0), 1);
		assert_eq!([99.0, 102.0].map(|away| drawn("SurfaceGui", away, 0.0, 0.0, 100.0)), [1, 0]);
	}

	#[test]
	fn the_places_mesh_lod_setting_is_read() {
		let mut document = ModelBuilder::new("Lods").into_document();
		let root = document.dom.root_ref();
		document.dom.insert(root, InstanceBuilder::new("Workspace").with_property("MeshStreamingAndImprovedLods", Enum::from_u32(1)));
		let scene = crate::scene::extract::extract(&document);
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(std::env::temp_dir().join("r-object-cost-lods")) });
		assert_eq!(Analysis::new(&scene, &document, &assets, &CostOptions::default()).mesh_streaming, Some(1));
	}
}
