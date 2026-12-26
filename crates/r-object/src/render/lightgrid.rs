//! Roblox's light grid: OutdoorAmbient and the sky's light occluded by parts in 4-stud voxels
//! (notes/render.md "Light grid"; experiments lightgrid, lg-*).
//!
//! Each voxel holds how much sky light enters it from above: the mean over its eight horizontal
//! neighbours one layer up (not the one straight above) of the light entering them less what fills
//! them ([`pass`]), in whole steps of 1/255 ([`mean_of_eight`]), 1 above everything and outside the grid; it stores
//! 1 - (1 - L)^4. A part fills a voxel by the share of the voxel's horizontal cross-section it covers inside the voxel's layer
//! for blocks (times the share of the block's height inside the layer, a voxel's height of it counting in full:
//! [`Filler::deep`]), balls, cylinders and wedges by how near its middle lies to theirs ([`Filler::shape_share`]), times 1 - Transparency; an
//! upright sheet by the share of the voxel's side it covers (`Filler::sheet_share`), a leaning one by the larger of that and
//! the share of the cross-section it covers seen from above, by area ([`Slant`]); a SpecialMesh as
//! the shape it draws in its mesh's box. Parts side by side add up (their union, kept per stud of the
//! cross-section); beside a sheet the voxel fills by the larger of that union and the sheets' side share
//! ([`Cover`]). A MeshPart or union counts by the shape it collides with, each convex piece of it by how near the voxel lies
//! to the piece's middle ([`Hull`]), and not at all at CollisionFidelity Box. FileMesh SpecialMeshes and parts without CastShadow
//! do not count.
//! Surfaces read it trilinearly between voxel centres 6 studs along their normal (shaders/mesh.wgsl).
//! A second channel carries the sun's light through the voxels from their neighbours towards the sun
//! ([`propagate_sun`]; what the parts cover of it: [`sun_voxels`]): what shades the sun where
//! a view's shadow maps do not reach (past their reach from the camera at every graphics quality level, and everywhere
//! below the levels that draw them: crate::quality), within the Roblox client's chunks round Camera.Focus
//! (shaders/shadow.wgsl `light_grid_sun`).

use std::sync::Arc;

use glam::{Mat3A, Vec3, Vec3A};
use rayon::prelude::*;

use super::light_box::LightBox;
use crate::scene::collision::{Solid, Triangles};
use crate::scene::extract::mesh_type;
use crate::scene::{Geometry, Part, Scene};

#[doc(hidden)]
pub use r_object_scene::render::lightgrid::in_scene;
pub(crate) use in_scene::is_local_filler;
use in_scene::{Fill, Shape, fill};

/// The voxel's side in studs.
pub const VOXEL: f32 = 4.0;
/// The grid's largest extent in voxels without a view's box ([`LightBox`]), horizontally and vertically (larger scenes
/// keep the voxels around their middle and the top; surfaces outside read the nearest edge).
const MAX_XZ: usize = 384;
const MAX_Y: usize = 96;
/// A voxel's cross-section in cells of a stud: where parts share a voxel, their coverage combines
/// per cell (lg-occupancy "slats": bars 1 stud wide every 2 studs fill half of each voxel, as one
/// part covering half would).
#[doc(hidden)]
pub const CELLS: usize = 4;
/// What an upright sheet across a whole voxel's side fills of every voxel it stands in, for the sky's light
/// ([`Filler::sheet_share`]).
#[doc(hidden)]
pub const SHEET: f32 = 0.70;

/// How far past its outermost parts the grid goes on sideways (studs), at least and at most: by as much as the parts reach
/// from the lowest to the highest in between ([`place`]). The sky's light past its sides counts as open, while a wall also
/// takes light from the air voxels before it, and the darkness it leaves there comes a voxel further out with each layer
/// down until the light's whole steps round it away ([`mean_of_eight`]), eight to ten voxels out.
/// With two voxels of them a wall 40 studs high at the edge of a place stood 0.02 to 0.05 more open at its foot than the
/// same wall further in, and a Roblox client (0.751) draws both alike (studio-automation, 2026-12-20: walls 36 x 40 x 1 by
/// z = 0, -4 and -64 under OutdoorAmbient alone, 0.098 closed at the foot in each). A wall 300 studs high
/// is 0.093 rms off the client's with 16 studs of them, 0.032 with 24, 0.007 with 32 and 0.003 with 40 and with 48
/// (sim-84ee404, ro-issues-1224/wall back-900).
const AROUND: [f32; 2] = [16.0, 40.0];
/// From how many voxels on one round or sloped part's layers are filled side by side ([`build_filler`]).
const LAYERS_APART: usize = 4096;

pub struct LightGrid {
	/// World position of the grid's minimum corner (a multiple of 4).
	pub origin: Vec3,
	/// Voxels along X, Y, Z.
	pub dims: [usize; 3],
	/// Visibility 0..255, X fastest, then Y, then Z (a 3D texture's layout).
	pub values: Vec<u8>,
	/// The sun's light through the grid ([`grid_sun`]), as `values`.
	pub sun: Option<Vec<u8>>,
}

/// The least share of a voxel a hull counts for: under a 32nd alone, but many small ones in a voxel add up (sixteen of 1 stud take 6 of
/// 32: ro-issues-1223/dense3 crowd).
const HULL_LEAST: f32 = 1.0 / 256.0;
/// How far from a hull's middle it fills a voxel by that, in half extents of its box ([`Hull::share`]): 2 - 2 HULL_LEAST^(1/3).
const HULL_REACH: f32 = 1.6851;
/// The steps a voxel's fill by hulls and shapes is kept in: whole 32nds.
#[doc(hidden)]
pub const HULL_STEPS: f32 = 32.0;
/// How far short of a whole 32nd a shape's share still counts as it ([`Filler::shape_share`]): 14.93 reads as 15, 13.86 as 13.
const SHAPE_SHORT: f32 = 0.1;
/// How much of each side of a hull's box fills nothing, in studs.
const HULL_SKIN: f32 = 0.05;
/// Half the least thickness a hull fills by: a plate thinner than its two skins, down to 0.001 studs, still closes a voxel whose middle it
/// lies in (studio-automation ro-issues-1223/unions3 thin-standing and thin-lying). How far beside the middle one so thin fills anything
/// is not measured.
const HULL_THIN: f32 = 1e-3;

/// A convex piece of a MeshPart's or union's collision shape as the grid sees it.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct Hull {
	/// The middle of its box, in the world.
	#[doc(hidden)]
	pub middle: Vec3A,
	/// Half the size of the world's box round its box (turned as its part is), less [`HULL_SKIN`], [`HULL_THIN`] at least.
	#[doc(hidden)]
	pub half: Vec3A,
	/// Its longest side over a voxel's, whichever way it is turned: how near full it can fill one.
	#[doc(hidden)]
	pub most: f32,
}

impl Hull {
	#[doc(hidden)]
	pub fn new(middle: Vec3A, rotation: Mat3A, half: Vec3A) -> Self {
		Self { middle, half: (rotation.abs() * half - HULL_SKIN).max(Vec3A::splat(HULL_THIN)), most: half.max_element() / (VOXEL * 0.5) }
	}

	/// The share it fills of the voxel whose middle is `at`: (1 - u / 2)^3, u the voxel's distance from the hull's middle in the half
	/// extents of its box, and (its longest side / 4)^3 at most. So a wall 2 studs thick through a voxel's middle fills all of it,
	/// half a stud aside 13 of 32.
	/// Recorded with our own automation tool (studio-automation ro-issues-1223/grid, dense and dense3): a ceiling of blocks open at ten
	/// voxels, each holding MeshParts of the install's own box and ball meshes at Hull fidelity, whose fills the floor below shows in
	/// 32nds. 228 of 255 openings read as this gives them, the others a 32nd off. Over an open floor, which it was not fitted to, a plate
	/// 40 studs wide reads within 6 of 255 levels of it, and balls 24 and 30 across within 9 and 17.
	#[doc(hidden)]
	pub fn share(&self, at: Vec3A) -> f32 {
		let share = (1.0 - 0.5 * ((at - self.middle) / self.half).length()).min(self.most).clamp(0.0, 1.0).powi(3);
		if share >= HULL_LEAST { share } else { 0.0 }
	}

	/// The box within which it fills voxels.
	fn reach(&self) -> (Vec3A, Vec3A) {
		(self.middle - self.half * HULL_REACH, self.middle + self.half * HULL_REACH)
	}
}

/// What hulls that fill `share` of a voxel together take of its light: whole 32nds.
fn hull_steps(share: f32) -> f32 {
	((share.min(1.0) * HULL_STEPS + 1e-3).floor() / HULL_STEPS).min(1.0)
}

/// Each convex piece `part` collides with that fills any voxel. A union whose data gives no pieces fills nothing: unions are mostly made
/// to be cut into, and one piece the size of its box would close what was cut open.
fn hulls(part: &Part) -> Vec<Hull> {
	let (Geometry::MeshPart { initial_size, .. } | Geometry::Union { initial_size, .. }) = &part.geometry else {
		return Vec::new();
	};
	let rotation = part.cframe.matrix3;
	let hulls: Vec<Hull> = match part.collision.as_ref().map(|collision| collision.solid()) {
		None | Some(Solid::Open) => Vec::new(),
		Some(Solid::Pieces(pieces)) if initial_size.min_element() > 0.0 => {
			let scale = part.size / *initial_size;
			let boxed = |&(low, high): &(Vec3, Vec3)| {
				let (middle, half) = (Vec3A::from((low + high) * 0.5 * scale), Vec3A::from((high - low) * 0.5 * scale));
				Hull::new(part.cframe.translation + rotation * middle, rotation, half)
			};
			pieces.boxes.iter().map(boxed).collect()
		}
		Some(Solid::Whole) if matches!(part.geometry, Geometry::Union { .. }) => Vec::new(),
		Some(Solid::Whole | Solid::Pieces(_)) => vec![Hull::new(part.cframe.translation, rotation, Vec3A::from(part.size * 0.5))],
	};
	hulls.into_iter().filter(|hull| hull.share(hull.middle) > 0.0).collect()
}

/// The middle and half extents of the world's box within which `part` fills voxels.
fn filled_bounds(part: &Part, fill: Fill, hulls: &[Hull]) -> (Vec3A, Vec3A) {
	if !matches!(fill, Fill::Hulls) {
		let (size, center) = filled_box(part);
		return (center, part.cframe.matrix3.abs() * Vec3A::from(size * 0.5));
	}
	let around = hulls.iter().map(Hull::reach).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
	around.map_or((part.cframe.translation, Vec3A::ZERO), |(low, high)| ((low + high) * 0.5, (high - low) * 0.5))
}

/// A part as the grid sees it.
#[derive(Clone)]
#[doc(hidden)]
pub struct Filler {
	#[doc(hidden)]
	pub fill: Fill,
	#[doc(hidden)]
	pub opacity: f32,
	#[doc(hidden)]
	pub size: Vec3,
	#[doc(hidden)]
	pub center: Vec3A,
	#[doc(hidden)]
	pub half: Vec3A,
	/// World to the part's frame.
	#[doc(hidden)]
	pub inverse: Mat3A,
	/// Half the world box's extent.
	#[doc(hidden)]
	pub extent: Vec3A,
	/// A box whose axes lie along the world's: its world box is exact.
	#[doc(hidden)]
	pub aligned: bool,
	/// A box standing as an upright sheet: thinner than a voxel across one horizontal axis and taller than it is
	/// thick (its height's world span, its middle line's ends in X and Z); or leaning off upright ([`Filler::leaning`]).
	#[doc(hidden)]
	pub sheet: Option<Sheet>,
	/// A sheet leaning off upright seen from above.
	#[doc(hidden)]
	pub slant: Option<Slant>,
	/// The pieces of a MeshPart's or union's collision shape ([`hulls`]); none for the others.
	#[doc(hidden)]
	pub hulls: Vec<Hull>,
}

/// An upright or leaning sheet as the grid sees it ([`Filler::sheet_share`]).
#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct Sheet {
	bottom: f32,
	top: f32,
	from: [f32; 2],
	to: [f32; 2],
	/// Precomputed horizontal length `hypot(to.x - from.x, to.z - from.z)`.
	len: f32,
	/// A leaning sheet's middle line moves this far along X and Z per stud of height from `middle` (0 upright).
	lean: [f32; 2],
	middle: f32,
}

/// Per-layer precomputed state for [`Sheet`] so every `(x, z)` voxel in one `y` layer reuses the vertical
/// bounds and shifted slice starts.
#[derive(Clone, Copy)]
struct SheetLayer {
	from: [f32; 2],
	delta: [f32; 2],
	len: f32,
	height: f32,
	fill: f32,
	leaning: bool,
	slice: f32,
	starts: [[f32; 2]; LEAN_SLICES],
	/// Conservative horizontal AABB `[min_x, max_x, min_z, max_z]` of the middle line across this layer.
	bounds: [f32; 4],
	/// Upper bound on its share in this layer (with a tiny safety margin).
	most: f32,
}

impl Sheet {
	fn new(bottom: f32, top: f32, from: [f32; 2], to: [f32; 2], lean: [f32; 2], middle: f32) -> Self {
		let len = (to[0] - from[0]).hypot(to[1] - from[1]);
		Self { bottom, top, from, to, len, lean, middle }
	}

	/// Precomputes the sheet's state in the layer `[corner_y, corner_y + VOXEL]`, `top` of whose side it fills; `None` when the
	/// sheet does not overlap the layer.
	fn layer(self, corner_y: f32, top: f32) -> Option<SheetLayer> {
		let (low, high) = (self.bottom.max(corner_y), self.top.min(corner_y + VOXEL));
		let height = (high - low).clamp(0.0, VOXEL) / VOXEL;
		if height <= 0.0 {
			return None;
		}
		let delta = [self.to[0] - self.from[0], self.to[1] - self.from[1]];
		let leaning = self.lean != [0.0; 2];
		let slice = (high - low) / LEAN_SLICES as f32;
		let mut starts = [[0.0f32; 2]; LEAN_SLICES];
		let bounds = if leaning {
			let (mut min_x, mut max_x) = (f32::INFINITY, f32::NEG_INFINITY);
			let (mut min_z, mut max_z) = (f32::INFINITY, f32::NEG_INFINITY);
			for (k, slot) in starts.iter_mut().enumerate() {
				let shift = low + (k as f32 + 0.5) * slice - self.middle;
				let sx = self.from[0] + shift * self.lean[0];
				let sz = self.from[1] + shift * self.lean[1];
				*slot = [sx, sz];
				let ex = sx + delta[0];
				let ez = sz + delta[1];
				min_x = min_x.min(sx).min(ex);
				max_x = max_x.max(sx).max(ex);
				min_z = min_z.min(sz).min(ez);
				max_z = max_z.max(sz).max(ez);
			}
			let pad = (min_x.abs().max(max_x.abs()).max(min_z.abs()).max(max_z.abs()) * 1e-5).max(1e-3);
			[min_x - pad, max_x + pad, min_z - pad, max_z + pad]
		} else {
			let ex = self.from[0] + delta[0];
			let ez = self.from[1] + delta[1];
			let (min_x, max_x) = (self.from[0].min(ex), self.from[0].max(ex));
			let (min_z, max_z) = (self.from[1].min(ez), self.from[1].max(ez));
			let pad = (min_x.abs().max(max_x.abs()).max(min_z.abs()).max(max_z.abs()) * 1e-5).max(1e-3);
			[min_x - pad, max_x + pad, min_z - pad, max_z + pad]
		};
		let max_side = if leaning { LEAN_SLICES as f32 * slice / VOXEL } else { height };
		Some(SheetLayer { from: self.from, delta, len: self.len, height, fill: top, leaning, slice, starts, bounds, most: top * max_side + 1e-5 })
	}
}

impl SheetLayer {
	#[inline]
	fn clip(&self, start: [f32; 2], corner_x: f32, corner_z: f32) -> f32 {
		let (mut t0, mut t1) = (0.0f32, 1.0f32);
		let dx = self.delta[0];
		let sx = start[0];
		if dx.abs() < 1e-6 {
			if sx < corner_x || sx > corner_x + VOXEL {
				return 0.0;
			}
		} else if dx > 0.0 {
			if sx >= corner_x + VOXEL || corner_x - sx >= dx {
				return 0.0;
			}
			if sx < corner_x {
				t0 = t0.max((corner_x - sx) / dx);
			}
			if corner_x + VOXEL - sx < dx {
				t1 = t1.min((corner_x + VOXEL - sx) / dx);
			}
			if t1 <= t0 {
				return 0.0;
			}
		} else {
			let neg = -dx;
			if sx <= corner_x || sx - (corner_x + VOXEL) >= neg {
				return 0.0;
			}
			if sx > corner_x + VOXEL {
				t0 = t0.max((corner_x + VOXEL - sx) / dx);
			}
			if sx - corner_x < neg {
				t1 = t1.min((corner_x - sx) / dx);
			}
			if t1 <= t0 {
				return 0.0;
			}
		}
		let dz = self.delta[1];
		let sz = start[1];
		if dz.abs() < 1e-6 {
			if sz < corner_z || sz > corner_z + VOXEL {
				return 0.0;
			}
		} else if dz > 0.0 {
			if sz >= corner_z + VOXEL || corner_z - sz >= dz {
				return 0.0;
			}
			if sz < corner_z {
				t0 = t0.max((corner_z - sz) / dz);
			}
			if corner_z + VOXEL - sz < dz {
				t1 = t1.min((corner_z + VOXEL - sz) / dz);
			}
		} else {
			let neg = -dz;
			if sz <= corner_z || sz - (corner_z + VOXEL) >= neg {
				return 0.0;
			}
			if sz > corner_z + VOXEL {
				t0 = t0.max((corner_z + VOXEL - sz) / dz);
			}
			if sz - corner_z < neg {
				t1 = t1.min((corner_z - sz) / dz);
			}
		}
		if t1 <= t0 { 0.0 } else { ((t1 - t0) * self.len / VOXEL).min(1.0) }
	}

	/// Its share of the voxel at `(corner_x, corner_z)` in this layer, bit-identical to [`Filler::sheet_share`].
	#[inline]
	fn share(&self, corner_x: f32, corner_z: f32) -> f32 {
		if corner_x + VOXEL < self.bounds[0] || corner_x > self.bounds[1] || corner_z + VOXEL < self.bounds[2] || corner_z > self.bounds[3] {
			return 0.0;
		}
		if !self.leaning {
			let along = self.clip(self.from, corner_x, corner_z);
			return self.fill * along * self.height;
		}
		let mut sum = 0.0f32;
		for &start in &self.starts {
			sum += self.clip(start, corner_x, corner_z);
		}
		let side = sum * self.slice / VOXEL;
		self.fill * side
	}
}

/// A sheet leaning off upright seen from above ([`Filler::cells`]): its level axis and the level direction it leans along
/// (unit, in X and Z), and its section across the level axis (a rectangle leaning `sin` / `cos` off upright). It covers
/// each stud cell of a voxel by the area its footprint within the voxel's layer covers (any depth counting in full), not
/// by the vertical lines through the cells' middles a turned block takes: the light-grid fixture's "slant"
/// in a Roblox client (0.747, 2026-12-02), rows of sheets 4 x 24 through the layer from 8 to 12, one in the middle of each
/// column of voxels, leaning 45, 60 and 75 degrees leave the floor at 159, 117 and 45 of 255 when 0.05 thick and 142, 81
/// and 0 when 0.5 thick: voxels filled by (4 sin + t cos) / 4 (0.72, 0.87 and 0.97; 0.80, 0.93 and 1), each within 2.5
/// of 255; the cells' middles closed them all or left them open. The sky's alone: the sun's takes [`LocalFiller::box_share`].
#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct Slant {
	#[doc(hidden)]
	pub middle: Vec3A,
	#[doc(hidden)]
	pub along: [f32; 2],
	#[doc(hidden)]
	pub across: [f32; 2],
	#[doc(hidden)]
	pub half_along: f32,
	/// Precomputed 4 `(across, y)` corners of the rotated cross-section.
	#[doc(hidden)]
	pub section: [[f32; 2]; 4],
	/// Precomputed cell projection spread `(near, far)` across the rectangle.
	#[doc(hidden)]
	pub spread: (f32, f32),
}

/// A [`Slant`]'s cross-section cut to one `y` layer `[corner_y, corner_y + VOXEL]`, reused across all
/// `(x, z)` voxels in that layer.
#[derive(Clone, Copy)]
struct SlantLayer {
	low: f32,
	high: f32,
	centre_x: f32,
	centre_z: f32,
	reach_x: f32,
	reach_z: f32,
}

impl Slant {
	fn new(rotation: Mat3A, size: Vec3, center: Vec3A) -> Option<Self> {
		let along = (0..3).find(|&axis| rotation.col(axis).y.abs() < 1e-4)?;
		let (a, b) = ((along + 1) % 3, (along + 2) % 3);
		let (thick, up) = if size[a] <= size[b] { (a, b) } else { (b, a) };
		let rise = rotation.col(up) * rotation.col(up).y.signum();
		let sin = rise.x.hypot(rise.z);
		let level = rotation.col(along);
		let length = level.x.hypot(level.z);
		(sin > 1e-6 && length > 1e-6).then(|| {
			let across = [rise.x / sin, rise.z / sin];
			let half_up = size[up] * 0.5;
			let half_thick = size[thick] * 0.5;
			let cos = rise.y;
			let corners = [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
			let section = corners.map(|(up_s, thick_s)| {
				let (u, t) = (up_s * half_up, thick_s * half_thick);
				[u * sin + t * cos, center.y + u * cos - t * sin]
			});
			let cell = VOXEL / CELLS as f32;
			let (sa, sb) = ((across[0] * cell).abs(), (across[1] * cell).abs());
			Slant {
				middle: center,
				along: [level.x / length, level.z / length],
				across,
				half_along: size[along] * 0.5,
				section,
				spread: (sa.min(sb), sa.max(sb)),
			}
		})
	}

	/// Cuts the cross-section to `[corner_y, corner_y + VOXEL]` once for an entire `y` layer.
	fn layer(&self, corner_y: f32) -> Option<SlantLayer> {
		let mut section = Polygon::default();
		for point in self.section {
			section.push(point);
		}
		let section = section.cut(|point| point[1] - corner_y).cut(|point| corner_y + VOXEL - point[1]);
		if section.count == 0 {
			return None;
		}
		let (low, high) = section.points().iter().fold((f32::MAX, f32::MIN), |(low, high), point| (low.min(point[0]), high.max(point[0])));
		if high - low <= 1e-6 {
			return None;
		}
		let reach_x = self.along[0].abs() * self.half_along + self.across[0].abs() * (high - low) * 0.5;
		let reach_z = self.along[1].abs() * self.half_along + self.across[1].abs() * (high - low) * 0.5;
		let mid = (low + high) * 0.5;
		let (centre_x, centre_z) = (self.middle.x + self.across[0] * mid, self.middle.z + self.across[1] * mid);
		Some(SlantLayer { low, high, centre_x, centre_z, reach_x, reach_z })
	}

	/// The share of each stud cell of the voxel at `(corner_x, corner_z)` within precomputed `layer`,
	/// paired with their exact mean; `None` when no cell is covered.
	fn cells_in_layer(&self, layer: SlantLayer, corner_x: f32, corner_z: f32) -> Option<([f32; CELLS * CELLS], f32)> {
		if layer.centre_x + layer.reach_x <= corner_x || layer.centre_x - layer.reach_x >= corner_x + VOXEL || layer.centre_z + layer.reach_z <= corner_z || layer.centre_z - layer.reach_z >= corner_z + VOXEL {
			return None;
		}
		let cell = VOXEL / CELLS as f32;
		// For integer coordinates below 2^24 - VOXEL, `(corner + i * cell) + cell == corner + (i + 1) * cell`
		// is exact in IEEE-754, so separable 1D corner projections match per-cell evaluation bit-for-bit.
		let exact_grid = corner_x.fract() == 0.0 && corner_z.fract() == 0.0 && corner_x.abs() < 16_777_210.0 && corner_z.abs() < 16_777_210.0;
		if !exact_grid {
			let cells = self.cells_in_layer_plain(layer, corner_x, corner_z);
			let mean = cells.iter().sum::<f32>() / (CELLS * CELLS) as f32;
			return (mean > 0.0).then_some((cells, mean));
		}
		const SIDE: usize = CELLS + 1;
		// Each axis' contribution to along(x, z) and across(x, z) is separable and produces the exact same
		// float operations `(point[0] - middle.x) * dir[0] + (point[1] - middle.z) * dir[1]` per corner.
		let ax: [f32; SIDE] = std::array::from_fn(|i| (corner_x + i as f32 * cell - self.middle.x) * self.along[0]);
		let az: [f32; SIDE] = std::array::from_fn(|k| (corner_z + k as f32 * cell - self.middle.z) * self.along[1]);
		let (u00, u40, u44, u04) = (ax[0] + az[0], ax[CELLS] + az[0], ax[CELLS] + az[CELLS], ax[0] + az[CELLS]);
		if !(u00.is_finite() && u40.is_finite() && u44.is_finite() && u04.is_finite()) {
			let cells = self.cells_in_layer_plain(layer, corner_x, corner_z);
			let mean = cells.iter().sum::<f32>() / (CELLS * CELLS) as f32;
			return (mean > 0.0).then_some((cells, mean));
		}
		let u_min = u00.min(u40).min(u44).min(u04);
		let u_max = u00.max(u40).max(u44).max(u04);
		if u_max < -self.half_along || u_min > self.half_along {
			return None;
		}
		let cx: [f32; SIDE] = std::array::from_fn(|i| (corner_x + i as f32 * cell - self.middle.x) * self.across[0]);
		let cz: [f32; SIDE] = std::array::from_fn(|k| (corner_z + k as f32 * cell - self.middle.z) * self.across[1]);
		let (v00, v40, v44, v04) = (cx[0] + cz[0], cx[CELLS] + cz[0], cx[CELLS] + cz[CELLS], cx[0] + cz[CELLS]);
		if !(v00.is_finite() && v40.is_finite() && v44.is_finite() && v04.is_finite()) {
			let cells = self.cells_in_layer_plain(layer, corner_x, corner_z);
			let mean = cells.iter().sum::<f32>() / (CELLS * CELLS) as f32;
			return (mean > 0.0).then_some((cells, mean));
		}
		let v_min = v00.min(v40).min(v44).min(v04);
		let v_max = v00.max(v40).max(v44).max(v04);
		if v_max < layer.low || v_min > layer.high {
			return None;
		}
		let all_within_ends = u_min >= -self.half_along && u_max <= self.half_along;
		if all_within_ends && v_min >= layer.low && v_max <= layer.high {
			return Some(([1.0; CELLS * CELLS], 1.0));
		}
		let mut cells = [0.0f32; CELLS * CELLS];
		let mut sum = 0.0f32;
		if all_within_ends {
			for k in 0..CELLS {
				let (cz0, cz1) = (cz[k], cz[k + 1]);
				for i in 0..CELLS {
					let (v0, v1, v2, v3) = (cx[i] + cz0, cx[i + 1] + cz0, cx[i + 1] + cz1, cx[i] + cz1);
					let lo = v0.min(v1).min(v2).min(v3);
					let hi = v0.max(v1).max(v2).max(v3);
					if hi < layer.low || lo > layer.high {
						continue;
					}
					let val = if lo >= layer.low && hi <= layer.high {
						1.0
					} else {
						(between(layer.high - lo, self.spread) - between(layer.low - lo, self.spread)).clamp(0.0, 1.0)
					};
					cells[i + CELLS * k] = val;
					sum += val;
				}
			}
			let mean = sum / (CELLS * CELLS) as f32;
			return (mean > 0.0).then_some((cells, mean));
		}
		let along = |point: [f32; 2]| (point[0] - self.middle.x) * self.along[0] + (point[1] - self.middle.z) * self.along[1];
		let across = |point: [f32; 2]| (point[0] - self.middle.x) * self.across[0] + (point[1] - self.middle.z) * self.across[1];
		let tol = (self.half_along.abs().max(layer.low.abs()).max(layer.high.abs()) * 1e-4).max(1e-4);
		for k in 0..CELLS {
			let (az0, az1) = (az[k], az[k + 1]);
			let (cz0, cz1) = (cz[k], cz[k + 1]);
			for i in 0..CELLS {
				let (u0, u1, u2, u3) = (ax[i] + az0, ax[i + 1] + az0, ax[i + 1] + az1, ax[i] + az1);
				let u_lo = u0.min(u1).min(u2).min(u3);
				let u_hi = u0.max(u1).max(u2).max(u3);
				if u_hi < -self.half_along || u_lo > self.half_along {
					continue;
				}
				let (v0, v1, v2, v3) = (cx[i] + cz0, cx[i + 1] + cz0, cx[i + 1] + cz1, cx[i] + cz1);
				let v_lo = v0.min(v1).min(v2).min(v3);
				let v_hi = v0.max(v1).max(v2).max(v3);
				if v_hi < layer.low || v_lo > layer.high {
					continue;
				}
				let val = if u_lo >= -self.half_along && u_hi <= self.half_along {
					if v_lo >= layer.low && v_hi <= layer.high {
						1.0
					} else {
						(between(layer.high - v_lo, self.spread) - between(layer.low - v_lo, self.spread)).clamp(0.0, 1.0)
					}
				} else {
					let (x, z) = (corner_x + i as f32 * cell, corner_z + k as f32 * cell);
					let mut cut = Polygon { points: [[x, z], [x + cell, z], [x + cell, z + cell], [x, z + cell], [0.0; 2], [0.0; 2], [0.0; 2], [0.0; 2]], count: 4 };
					if u_lo < -self.half_along {
						cut = cut.cut(|point| along(point) + self.half_along);
					}
					if u_hi > self.half_along - tol {
						cut = cut.cut(|point| self.half_along - along(point));
					}
					if v_lo < layer.low + tol {
						cut = cut.cut(|point| across(point) - layer.low);
					}
					if v_hi > layer.high - tol {
						cut = cut.cut(|point| layer.high - across(point));
					}
					cut.area() / (cell * cell)
				};
				cells[i + CELLS * k] = val;
				sum += val;
			}
		}
		let mean = sum / (CELLS * CELLS) as f32;
		(mean > 0.0).then_some((cells, mean))
	}

	/// Exact fallback for non-integer or huge (`>= 2^24`) voxel coordinates where `(x + i) + 1` can round
	/// differently from `x + (i + 1)`.
	fn cells_in_layer_plain(&self, layer: SlantLayer, corner_x: f32, corner_z: f32) -> [f32; CELLS * CELLS] {
		let mut cells = [0.0f32; CELLS * CELLS];
		let cell = VOXEL / CELLS as f32;
		let along = |point: [f32; 2]| (point[0] - self.middle.x) * self.along[0] + (point[1] - self.middle.z) * self.along[1];
		let across = |point: [f32; 2]| (point[0] - self.middle.x) * self.across[0] + (point[1] - self.middle.z) * self.across[1];
		for k in 0..CELLS {
			for i in 0..CELLS {
				let (x, z) = (corner_x + i as f32 * cell, corner_z + k as f32 * cell);
				let corners = [[x, z], [x + cell, z], [x + cell, z + cell], [x, z + cell]];
				let (mut u_lo, mut u_hi, mut v_lo, mut v_hi) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
				for point in corners {
					let (u, v) = (along(point), across(point));
					(u_lo, u_hi, v_lo, v_hi) = (u_lo.min(u), u_hi.max(u), v_lo.min(v), v_hi.max(v));
				}
				if u_hi < -self.half_along || u_lo > self.half_along || v_hi < layer.low || v_lo > layer.high {
					continue;
				}
				if u_lo >= -self.half_along && u_hi <= self.half_along {
					cells[i + CELLS * k] = if v_lo >= layer.low && v_hi <= layer.high {
						1.0
					} else {
						(between(layer.high - v_lo, self.spread) - between(layer.low - v_lo, self.spread)).clamp(0.0, 1.0)
					};
					continue;
				}
				let mut square = Polygon::default();
				for point in corners {
					square.push(point);
				}
				let cut = square
					.cut(|point| along(point) + self.half_along)
					.cut(|point| self.half_along - along(point))
					.cut(|point| across(point) - layer.low)
					.cut(|point| layer.high - across(point));
				cells[i + CELLS * k] = cut.area() / (cell * cell);
			}
		}
		cells
	}

	/// The share of each stud cell of the voxel at `corner` its part covers seen from above within the voxel's layer (any
	/// depth counting in full): its section cut to the layer, swept along its level axis, by area.
	fn cells(&self, corner: Vec3A) -> [f32; CELLS * CELLS] {
		self.layer(corner.y).and_then(|layer| self.cells_in_layer(layer, corner.x, corner.z)).map_or([0.0; CELLS * CELLS], |(cells, _)| cells)
	}
}

/// The share of a square lying within `t` of its nearest corner across a direction its sides project onto by `near` and
/// `far` (the square's side times the direction's components, smaller and larger): the width across it rises over `near`,
/// holds to `far` and falls to `near + far`.
#[doc(hidden)]
pub fn between(t: f32, (near, far): (f32, f32)) -> f32 {
	let t = t.clamp(0.0, near + far);
	if t <= near {
		if near > 0.0 { t * t / (2.0 * near * far) } else { 0.0 }
	} else if t <= far {
		(near * 0.5 + t - near) / far
	} else {
		1.0 - (near + far - t) * (near + far - t) / (2.0 * near * far)
	}
}

/// A small convex polygon in a plane (at most 8 corners: a square cut by four lines).
#[derive(Clone, Copy, Default)]
#[doc(hidden)]
pub struct Polygon {
	#[doc(hidden)]
	pub points: [[f32; 2]; 8],
	#[doc(hidden)]
	pub count: usize,
}

impl Polygon {
	#[inline]
	#[doc(hidden)]
	pub fn push(&mut self, point: [f32; 2]) {
		self.points[self.count] = point;
		self.count += 1;
	}

	#[doc(hidden)]
	pub fn points(&self) -> &[[f32; 2]] {
		&self.points[..self.count]
	}

	/// What lies where `distance` is not negative (Sutherland-Hodgman).
	#[inline]
	#[doc(hidden)]
	pub fn cut(&self, distance: impl Fn([f32; 2]) -> f32) -> Polygon {
		let n = self.count;
		if n == 0 {
			return Polygon::default();
		}
		let mut dist = [0.0f32; 8];
		let mut all_in = true;
		let mut any_in = false;
		for (slot, &point) in dist[..n].iter_mut().zip(&self.points[..n]) {
			let d = distance(point);
			*slot = d;
			let inside = d >= 0.0;
			all_in &= inside;
			any_in |= inside;
		}
		if all_in {
			return *self;
		}
		if !any_in {
			return Polygon::default();
		}
		let mut cut = Polygon::default();
		for index in 0..n {
			let next_index = if index + 1 == n { 0 } else { index + 1 };
			let (point, next) = (self.points[index], self.points[next_index]);
			let (a, b) = (dist[index], dist[next_index]);
			let in_a = a >= 0.0;
			if in_a {
				cut.push(point);
			}
			if in_a != (b >= 0.0) {
				let t = a / (a - b);
				cut.push([point[0] + (next[0] - point[0]) * t, point[1] + (next[1] - point[1]) * t]);
			}
		}
		cut
	}

	#[inline]
	#[doc(hidden)]
	pub fn area(&self) -> f32 {
		let n = self.count;
		if n < 3 {
			return 0.0;
		}
		let mut twice = 0.0f32;
		for index in 0..n {
			let next_index = if index + 1 == n { 0 } else { index + 1 };
			let (p, q) = (self.points[index], self.points[next_index]);
			twice += p[0] * q[1] - q[0] * p[1];
		}
		twice.abs() * 0.5
	}
}

/// The size and the centre of the box a part fills voxels within. A SpecialMesh fills the box of the mesh it draws: the
/// part's size times abs(Scale), moved by Offset (Roblox applies abs(Scale) to primitive SpecialMeshes, matching
/// render::mod); a head the cylinder standing in it on its smaller horizontal extent (in the engine it closes the floor
/// under a 24-stud one's middle, which the drawn mesh, 0.8 of that across, would leave at 0.1).
fn filled_box(part: &Part) -> (Vec3, Vec3A) {
	match &part.geometry {
		Geometry::Special { mesh_type, scale, offset, .. } => {
			let size = part.size * scale.abs();
			let size = if *mesh_type == mesh_type::HEAD {
				let horizontal = size.x.min(size.z);
				Vec3::new(horizontal, size.y, horizontal)
			} else {
				size
			};
			(size, part.cframe.translation + part.cframe.matrix3 * Vec3A::from(*offset))
		}
		_ => (part.size, part.cframe.translation),
	}
}

/// The most boxes a terrain draw is split into ([`terrain_boxes`]).
const TERRAIN_BOXES: usize = 16;

/// The boxes a terrain draw fills for a local light's voxels, as low and high corners in the part's space (its middle at
/// `origin` in the world): one round each connected piece of the surface, so light passes between the pieces. The part's own
/// size is no measure of them: it reaches to a whole tile for the material's UVs, and a slot without a material shares the
/// chunk's vertices with faces other parts draw.
///
/// A flat piece is one face of a solid whose sides lie in other draws. Two over the same ground that face away from each
/// other close the slab between them. Any other reaches into its solid by half a cell, and at least to the first sample
/// inside, which leaves the air on its other side open. A draw in more than [`TERRAIN_BOXES`] pieces keeps one box round
/// them all.
fn terrain_boxes(mesh: &Triangles, origin: Vec3) -> Vec<(Vec3, Vec3)> {
	struct Piece {
		low: Vec3,
		high: Vec3,
		/// The way its triangles face, by their area
		facing: Vec3,
	}
	const FLAT: f32 = 1e-3;
	fn first(joined: &mut [u32], mut at: u32) -> u32 {
		while joined[at as usize] != at {
			joined[at as usize] = joined[joined[at as usize] as usize];
			at = joined[at as usize];
		}
		at
	}
	let triangles = mesh.indices.as_chunks::<3>().0;
	let mut joined: Vec<u32> = (0..mesh.positions.len() as u32).collect();
	for &[a, b, c] in triangles {
		let a = first(&mut joined, a);
		for other in [b, c] {
			let other = first(&mut joined, other);
			joined[other as usize] = a;
		}
	}
	let mut piece_of = vec![usize::MAX; mesh.positions.len()];
	let mut pieces: Vec<Piece> = Vec::new();
	for triangle in triangles {
		let [a, b, c] = triangle.map(|index| Vec3::from(mesh.positions[index as usize]));
		let (low, high, facing) = (a.min(b).min(c), a.max(b).max(c), (b - a).cross(c - a));
		let index = &mut piece_of[first(&mut joined, triangle[0]) as usize];
		if let Some(piece) = pieces.get_mut(*index) {
			(piece.low, piece.high) = (piece.low.min(low), piece.high.max(high));
			piece.facing += facing;
		} else {
			*index = pieces.len();
			pieces.push(Piece { low, high, facing });
		}
	}
	if pieces.len() > TERRAIN_BOXES {
		let all = pieces.iter().map(|piece| (piece.low, piece.high)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
		return all.into_iter().collect();
	}
	let flat = |piece: &Piece| (0..3).find(|&axis| piece.high[axis] - piece.low[axis] < FLAT && piece.facing[axis] != 0.0);
	let mut boxes = Vec::with_capacity(pieces.len());
	for piece in &pieces {
		let (mut low, mut high) = (piece.low, piece.high);
		let Some(axis) = flat(piece) else {
			boxes.push((low, high));
			continue;
		};
		let inward = -piece.facing[axis].signum();
		let across = |other: &Piece| (other.low[axis] - low[axis]) * inward;
		let opposite = pieces
			.iter()
			.filter(|other| flat(other) == Some(axis) && across(other) > 0.0)
			.filter(|other| [(axis + 1) % 3, (axis + 2) % 3].iter().all(|&side| (other.low[side] - low[side]).abs() < FLAT && (other.high[side] - high[side]).abs() < FLAT))
			.min_by(|a, b| across(a).total_cmp(&across(b)))
			.filter(|other| other.facing[axis] * inward > 0.0);
		if let Some(other) = opposite {
			// (once for the two of them)
			if inward > 0.0 {
				boxes.push((low, high.max(other.high)));
			}
			continue;
		}
		let cell = crate::scene::terrain::CELL;
		// (the samples lie in the cells' middles)
		let at = (low[axis] + origin[axis]) / cell - 0.5;
		let sample = if inward > 0.0 { at.floor() + 1.0 } else { at.ceil() - 1.0 };
		let depth = ((sample - at).abs() * cell).max(cell * 0.5);
		if inward > 0.0 {
			high[axis] += depth;
		} else {
			low[axis] -= depth;
		}
		boxes.push((low, high));
	}
	boxes
}

/// [`terrain_boxes`] of the triangles `key` names, kept from one [`LocalFillers`] to the next: those are gathered again
/// whenever a part moves, while the terrain stands.
fn kept_terrain_boxes(key: u64, mesh: &Triangles, origin: Vec3) -> Arc<[(Vec3, Vec3)]> {
	type Kept = std::collections::HashMap<(u64, [u32; 3]), Arc<[(Vec3, Vec3)]>>;
	static KEPT: std::sync::LazyLock<parking_lot::Mutex<Kept>> = std::sync::LazyLock::new(Default::default);
	let key = (key, origin.to_array().map(f32::to_bits));
	let mut kept = KEPT.lock();
	if let Some(boxes) = kept.get(&key) {
		return boxes.clone();
	}
	// (an edited chunk leaves its old boxes behind)
	if kept.len() >= 1 << 14 {
		kept.clear();
	}
	let boxes: Arc<[(Vec3, Vec3)]> = terrain_boxes(mesh, origin).into();
	kept.insert(key, boxes.clone());
	boxes
}

impl Filler {
	#[doc(hidden)]
	pub fn new(part: &Part, fill: Fill) -> Self {
		let mut filler = Self::filling(part, fill, filled_box(part));
		if matches!(fill, Fill::Hulls) {
			filler.hulls = hulls(part);
			(filler.center, filler.extent) = filled_bounds(part, fill, &filler.hulls);
		}
		filler
	}

	/// What a ball, cylinder or wedge fills of the voxel at `corner`, in whole 32nds: its footprint times, along each of its own
	/// axes, how much of its length lies in the voxel (up to a voxel's 4 studs of it, the voxel taken as a cube along those axes). A
	/// round side counts that of the voxel's distance from the middle, once for each axis it is round across, so a ball cubed and a
	/// cylinder squared; a slope counts for both axes it lies across, where it leaves less of them. The footprint is the area seen
	/// from above, or [`SHEET`] of the area seen from the side where that is more (each side counting up to 4 studs of it).
	///
	/// Recorded with our own automation tool (studio-automation ro-issues-1223/dense, parts and shapes2, Roblox 0.751): a ceiling of
	/// blocks open at ten voxels, each holding a ball, cylinder, wedge or corner wedge 1 to 8 studs long, moved and turned, or a
	/// SpecialMesh, whose fill the floor below shows in 32nds. 284 of 290 openings read as this gives them, the other six the 32nd
	/// above where it gives half of one more.
	fn shape_share(&self, shape: Shape, corner: Vec3A) -> f32 {
		(self.shape_seen(shape, corner, 1, SHEET) * HULL_STEPS + SHAPE_SHORT).floor() / HULL_STEPS
	}

	/// [`Filler::shape_share`] seen along the world's `axis`, not in steps: the area seen from there, or `beside` of the area seen from
	/// the side where that is more.
	fn shape_seen(&self, shape: Shape, corner: Vec3A, axis: usize, beside: f32) -> f32 {
		let at = self.inverse * (corner + Vec3A::splat(VOXEL * 0.5) - self.center);
		let size = self.size.max(Vec3::splat(1e-3));
		// how much of a length `long` lies in the voxel, whose middle is `under` studs inside its end
		let lies = |under: f32, long: f32| ((VOXEL * 0.5 + under) / long.min(VOXEL)).clamp(0.0, 1.0);
		let along = |axis: usize| lies(size[axis] * 0.5 - at[axis].abs(), size[axis]);
		let round = |away: f32, across: f32| lies(across * 0.5 - away, across);
		// how far each of its axes points along the one it is seen along, and each side up to a voxel's length
		let (up, side) = (self.inverse.col(axis).abs(), size.min(Vec3::splat(VOXEL)));
		let footprint = |top: f32| {
			let standing = if up.x >= up.y && up.x >= up.z { 0 } else if up.y >= up.z { 1 } else { 2 };
			let flank = side[standing] * side[(standing + 1) % 3].max(side[(standing + 2) % 3]) * up[standing];
			(top.max(beside * flank) / (VOXEL * VOXEL)).min(1.0)
		};
		// (round across two of its axes: the same area however it is rolled)
		let cylinder = |standing: usize| {
			let (a, b) = ((standing + 1) % 3, (standing + 2) % 3);
			let across = size[a].min(size[b]);
			let wide = across.min(VOXEL);
			footprint(wide * (wide * up[standing] + side[standing] * up[a].hypot(up[b]))) * along(standing) * round(at[a].hypot(at[b]), across).powi(2)
		};
		match shape {
			Shape::Ball | Shape::Ellipsoid => {
				// (an ellipsoid as the ball that reaches as far as it does towards the voxel's middle)
				let half = if matches!(shape, Shape::Ball) { Vec3A::splat(size.min_element() * 0.5) } else { Vec3A::from(size * 0.5) };
				let away = at.length();
				let across = if away > 1e-3 { 2.0 * away / (at / half).length() } else { 2.0 * half.min_element() };
				let wide = |row: Vec3A| (2.0 * (row * half).length()).min(VOXEL);
				let (a, b) = [(1, 2), (0, 2), (0, 1)][axis];
				wide(self.inverse.col(a)) * wide(self.inverse.col(b)) / (VOXEL * VOXEL) * round(away, across).powi(3)
			}
			Shape::Cylinder => cylinder(0),
			Shape::Upright => cylinder(1),
			Shape::Wedge | Shape::CornerWedge => {
				let mut least = [along(0), along(1), along(2)];
				// full height at one end of `axis`, down to nothing at the other
				let mut slope = |axis: usize, towards: f32| {
					let under = towards * at[axis] * size.y / size[axis] - at.y;
					least[1] = least[1].min(lies(under, size.y));
					least[axis] = least[axis].min(lies(under * size[axis] / size.y, size[axis]));
				};
				if matches!(shape, Shape::Wedge) {
					slope(2, 1.0);
				} else {
					// (the apex above the +X, -Z corner)
					slope(0, 1.0);
					slope(2, -1.0);
				}
				footprint(side.y * side.z * up.x + side.x * side.z * up.y + side.x * side.y * up.z) * least.iter().product::<f32>()
			}
		}
	}

	/// What it fills of the voxel at `corner` where that adds to what others fill of it: the pieces of a collision shape together, or
	/// a shape's share. None for a block, whose cover of the voxel's cross-section overlaps the others'.
	#[doc(hidden)]
	pub fn added(&self, corner: Vec3A) -> Option<f32> {
		match self.fill {
			Fill::Hulls => Some(self.hull_cover(corner)),
			Fill::Shape(shape) => Some(self.shape_share(shape, corner)),
			Fill::Box => None,
		}
	}

	/// What the pieces of its collision shape fill of the voxel at `corner` together.
	fn hull_cover(&self, corner: Vec3A) -> f32 {
		let at = corner + Vec3A::splat(VOXEL * 0.5);
		self.hulls.iter().fold(0.0, |sum, hull| sum + hull.share(at))
	}

	/// Whether it closes a voxel it covers by `share` by its opacity alone, whatever else is there (hulls and shapes add up instead).
	fn closes(&self, share: f32) -> bool {
		share >= 1.0 - 1e-6 && matches!(self.fill, Fill::Box)
	}

	/// What a voxel it covers by `share` lets through of the `left` that parts covering it whole leave, with nothing else in it.
	fn alone(&self, share: f32, left: f32) -> f32 {
		let taken = (share * self.opacity).min(1.0);
		if matches!(self.fill, Fill::Box) { left * (1.0 - taken) } else { (left - hull_steps(taken)).max(0.0) }
	}

	/// What `part` fills in the box of this size and centre, turned as the part is.
	fn filling(part: &Part, fill: Fill, (size, center): (Vec3, Vec3A)) -> Self {
		let rotation = part.cframe.matrix3;
		let half = Vec3A::from(size * 0.5);
		// a box with one axis upright: the thinner of its two others across, the longer along
		let sheet = matches!(fill, Fill::Box)
			.then(|| (0..3).find(|&axis| rotation.col(axis).y.abs() > 0.9999))
			.flatten()
			.and_then(|up| {
				let (a, b) = ((up + 1) % 3, (up + 2) % 3);
				let (across, along) = if size[a] <= size[b] { (a, b) } else { (b, a) };
				(size[across] < VOXEL && size[up] > size[across]).then(|| {
					let reach = rotation.col(along) * half[along];
					Sheet::new(center.y - half[up], center.y + half[up], [center.x - reach.x, center.z - reach.z], [center.x + reach.x, center.z + reach.z], [0.0; 2], center.y)
				})
			})
			.or_else(|| matches!(fill, Fill::Box).then(|| Self::leaning(rotation, size, center, half)).flatten());
		let slant = sheet.and_then(|sheet| (sheet.lean != [0.0; 2]).then(|| Slant::new(rotation, size, center)).flatten());
		let inverse = rotation.transpose();
		Filler {
			fill,
			sheet,
			slant,
			hulls: Vec::new(),
			opacity: 1.0 - part.transparency.clamp(0.0, 1.0),
			size,
			center,
			half,
			inverse,
			extent: rotation.abs() * half,
			aligned: matches!(fill, Fill::Box) && (0..3).all(|column| rotation.col(column).abs().max_element() > 0.9999),
		}
	}

	/// A box leaning off upright as a sheet: one axis level, the thinner of its others under a voxel (and no longer than
	/// the level one), the third taller than it is thick and not lying flat.
	fn leaning(rotation: Mat3A, size: Vec3, center: Vec3A, half: Vec3A) -> Option<Sheet> {
		let along = (0..3).find(|&axis| rotation.col(axis).y.abs() < 1e-4)?;
		let (a, b) = ((along + 1) % 3, (along + 2) % 3);
		let (across, up) = if size[a] <= size[b] { (a, b) } else { (b, a) };
		if !(size[across] < VOXEL && size[up] > size[across] && size[across] <= size[along]) {
			return None;
		}
		let rise = rotation.col(up) * rotation.col(up).y.signum();
		if rise.y < 1e-3 {
			return None;
		}
		let reach = rotation.col(along) * half[along];
		// (its height counts its thickness too)
		let height = half[up] * rise.y + half[across] * rotation.col(across).y.abs();
		Some(Sheet::new(
			center.y - height,
			center.y + height,
			[center.x - reach.x, center.z - reach.z],
			[center.x + reach.x, center.z + reach.z],
			[rise.x / rise.y, rise.z / rise.y],
			center.y,
		))
	}

	/// The share of each stud cell of the voxel at `corner` (its minimum) the part fills, cell
	/// (i, k) at i + CELLS k; an upright sheet fills `top` of its share.
	#[doc(hidden)]
	pub fn cells(&self, corner: Vec3A, top: f32) -> [f32; CELLS * CELLS] {
		let cells = self.footprint(corner);
		// an upright sheet's share where it is more than its coverage, over the whole cross-section
		let side = self.side(&cells, corner, top);
		if side > 0.0 { [side; CELLS * CELLS] } else { cells }
	}

	/// What an upright sheet covers of the voxel's side ([`Filler::sheet_share`]) where it is more than its `footprint`
	/// seen from above, else 0.
	fn side(&self, footprint: &[f32; CELLS * CELLS], corner: Vec3A, top: f32) -> f32 {
		let sheet = self.sheet_share(corner, top);
		if sheet > footprint.iter().sum::<f32>() / (CELLS * CELLS) as f32 { sheet } else { 0.0 }
	}

	/// The share of each stud of the voxel's cross-section the part covers, seen from above.
	#[doc(hidden)]
	pub fn footprint(&self, corner: Vec3A) -> [f32; CELLS * CELLS] {
		let mut cells = [0.0f32; CELLS * CELLS];
		let cell = VOXEL / CELLS as f32;
		match self.fill {
			Fill::Box if self.aligned => {
				let (lo, hi) = (self.center - self.extent, self.center + self.extent);
				// the share of the block's height inside the layer, a voxel's height of it in full (lg-layer)
				let inside = hi.y.min(corner.y + VOXEL) - lo.y.max(corner.y);
				if inside <= 1e-3 {
					return cells;
				}
				let deep = self.deep(inside, hi.y - lo.y);
				let overlap = |lo: f32, hi: f32, start: f32| (hi.min(start + cell) - lo.max(start)).clamp(0.0, cell) / cell;
				for k in 0..CELLS {
					let z = overlap(lo.z, hi.z, corner.z + k as f32 * cell);
					if z == 0.0 {
						continue;
					}
					for i in 0..CELLS {
						cells[i + CELLS * k] = overlap(lo.x, hi.x, corner.x + i as f32 * cell) * z * deep;
					}
				}
			}
			Fill::Box if self.slant.is_some() => cells = self.slant.unwrap().cells(corner),
			Fill::Box => {
				// a vertical line through each cell's centre, across the layer, against the turned box
				let up = self.inverse * Vec3A::Y;
				for k in 0..CELLS {
					for i in 0..CELLS {
						let start = self.inverse * (corner + Vec3A::new((i as f32 + 0.5) * cell, 0.0, (k as f32 + 0.5) * cell) - self.center);
						// the vertical line's whole run through the box, then its run within the layer
						let (mut t0, mut t1) = (f32::NEG_INFINITY, f32::INFINITY);
						for axis in 0..3 {
							if up[axis].abs() < 1e-6 {
								if start[axis].abs() > self.half[axis] {
									t1 = f32::NEG_INFINITY;
								}
							} else {
								let a = (-self.half[axis] - start[axis]) / up[axis];
								let b = (self.half[axis] - start[axis]) / up[axis];
								t0 = t0.max(a.min(b));
								t1 = t1.min(a.max(b));
							}
						}
						let inside = t1.min(VOXEL) - t0.max(0.0);
						if inside > 0.0 {
							cells[i + CELLS * k] = self.deep(inside, t1 - t0);
						}
					}
				}
			}
			Fill::Hulls | Fill::Shape(_) => cells = [self.added(corner).unwrap_or(0.0).min(1.0); CELLS * CELLS],
		}
		cells
	}

	/// What a block `inside` studs deep in a voxel's layer covers of the cells it stands over, `through` studs of it along
	/// the same vertical line in all. The sky's and the sun's grid take the share of the block's height inside the layer,
	/// up to a voxel's height of it: a block within one layer closes it whatever its thickness, one across a grid line
	/// fills each layer by its share (lg-layer in Studio 0.750, a floor read straight down under 32-stud roofs: slabs 0.4,
	/// 1, 2 and 4 thick with their top 0.1-1.6 over a grid line, or 2 and 4 thick with their bottom 0.1-2.4 under it, leave
	/// the floor 181 (shares 0.05-0.4; open 181), 177 (0.5), 171 (0.6), 162 (0.7), 153 (0.75), 142 (0.8), 103 (0.9) and 35
	/// (0.975) whatever their thickness, r-object 181, 176, 171, 161, 153, 142, 101 and 37; any slab within the layer, 0.1 thick
	/// on its floor or under its ceiling, 0; a slab 8 thick across two layers closes both; the floor of a gap a voxel wide
	/// between blocks rising 0, 0.4, 1, 2, 3, 3.6 and 4 over a grid line, 154, 150, 143, 128, 107, 91 and 76, r-object 153, 149,
	/// 142, 128, 107, 89 and 75).
	fn deep(&self, inside: f32, through: f32) -> f32 {
		(inside / through.min(VOXEL)).min(1.0)
	}

	/// The share of each stud cell of the voxel at `corner` for a turned box (`Fill::Box`, `!self.aligned`),
	/// using precomputed `up = self.inverse * Vec3A::Y`.
	fn turned_box_cells(&self, corner: Vec3A, up: Vec3A) -> [f32; CELLS * CELLS] {
		let mut cells = [0.0f32; CELLS * CELLS];
		let cell = VOXEL / CELLS as f32;
		let up_tiny = [up.x.abs() < 1e-6, up.y.abs() < 1e-6, up.z.abs() < 1e-6];
		for k in 0..CELLS {
			let z_off = (k as f32 + 0.5) * cell;
			for i in 0..CELLS {
				let start = self.inverse * (corner + Vec3A::new((i as f32 + 0.5) * cell, 0.0, z_off) - self.center);
				// the vertical line's whole run through the box, then its run within the layer
				let (mut t0, mut t1) = (f32::NEG_INFINITY, f32::INFINITY);
				for axis in 0..3 {
					if up_tiny[axis] {
						if start[axis].abs() > self.half[axis] {
							t1 = f32::NEG_INFINITY;
							break;
						}
					} else {
						let a = (-self.half[axis] - start[axis]) / up[axis];
						let b = (self.half[axis] - start[axis]) / up[axis];
						if up[axis] > 0.0 {
							t0 = t0.max(a);
							t1 = t1.min(b);
						} else {
							t0 = t0.max(b);
							t1 = t1.min(a);
						}
						if t1.min(VOXEL) <= t0.max(0.0) {
							break;
						}
					}
				}
				let inside = t1.min(VOXEL) - t0.max(0.0);
				if inside > 0.0 {
					cells[i + CELLS * k] = self.deep(inside, t1 - t0);
				}
			}
		}
		cells
	}

	/// What an upright sheet takes of the voxel at `corner`: the share of the voxel's side its middle line and height cover,
	/// `top` of it ([`SHEET`]; the sun's light takes covers of its own: [`SunCover`]). Of the sky's light that is a fixed
	/// amount of the open sky's, as of any part ([`pass`]): a sheet lets 0.30 of the open sky by, and nothing where
	/// 0.70 of it or less comes in.
	///
	/// Roblox Studio (studio-automation, 2026-12-20, OutdoorAmbient alone, walls of two rooms and lone walls read as openness
	/// against r-object's own pictures): the back wall of a room whose walls, 0.5 and 1 thick, end flush under its roof, 1 / 2.5 / 4 /
	/// 5.5 studs up 0.55 / 0.61 / 0.62 / 0.64 and 0.48 / 0.54 / 0.54 / 0.55 (the fixed amount 0.57 / 0.62 / 0.63 / 0.65 and 0.50 / 0.54 /
	/// 0.55 / 0.56; a share of what enters, whole from 2 studs under the sheet's top, 0.68 / 0.72 / 0.69 / 0.66 and 0.62 / 0.65 / 0.61 /
	/// 0.58). Three rooms and twelve walls in all: 0.020 rms off, where that share was 0.050. (Those pictures hold the ambient
	/// occlusion too, 3 to 5 % at these places; without it: the_walls_of_a_room_let_in_as_little_of_the_sky_as_studios.)
	///
	/// It gives the light-grid fixture's rows of sheets too. Its "shapes" in the engine (0.747): sheets 0.5 thick and 4 tall
	/// through one layer, one in each column of voxels, darken the floor under them as voxels 0.7 full would, alike turned 30 or
	/// 45 degrees and from a voxel's length up; 3 studs long about 0.45 (2 long or 2 tall 0.3: the floor all but open)
	/// (horizontal coverage alone, 0.125, left the floor open; filling the voxels across the sheet's thickness closed it). Its
	/// "lean" (2026-12-01): rows of such sheets from 8 studs up to 9, 10, 11, 12, 13 and 14 leave the floor under them at 181,
	/// 180, 175.3, 160.6, 114.8 and 0 of 255 (open 181): the layer from 8 to 12 takes 0.35, 0.52 and 0.70 as the sheet stands in
	/// 1/2, 3/4 and all of its height, and with the top 1 or 2 studs over it takes its 0.70 off the 0.83 or 0.65 the next layer
	/// leaves. Its "walls" and lg-specular: down the face of an 80 x 40 x 0.5-stud wall (0.5 to 2 thick, 20 or 40 tall)
	/// OutdoorAmbient falls as in front of a wall whose voxels are full. A sheet leaning off upright takes the same share of the
	/// voxel's side, its middle line taken at heights through the layer and its height counting its thickness: the fixture's
	/// "slant" in a Roblox client (0.747, 2026-12-02), rows of sheets 4 x 24 through the layer from 8 to 12 leaning 10, 20 and 30
	/// degrees, leave the floor at 162, 165.1 and 170.3 of 255 when 0.05 thick and 160, 162 and 166.4 when 0.5 thick (upright
	/// 160.8): 0.70 of (4 cos + t sin) / 4, the numbers within 1 of 255; past about 40 degrees the share seen from above is
	/// larger ([`Slant`]).
	#[doc(hidden)]
	pub fn sheet_share(&self, corner: Vec3A, top: f32) -> f32 {
		let Some(sheet) = self.sheet else {
			return 0.0;
		};
		let (low, high) = (sheet.bottom.max(corner.y), sheet.top.min(corner.y + VOXEL));
		let height = (high - low).clamp(0.0, VOXEL) / VOXEL;
		if height <= 0.0 {
			return 0.0;
		}
		// the middle line clipped to the voxel's square (Liang-Barsky): the share of the voxel's side it covers
		let along = |shift: f32| -> f32 {
			let (mut t0, mut t1) = (0.0f32, 1.0f32);
			for (axis, low) in [(0, corner.x), (1, corner.z)] {
				let start = sheet.from[axis] + shift * sheet.lean[axis];
				let delta = sheet.to[axis] - sheet.from[axis];
				if delta.abs() < 1e-6 {
					if start < low || start > low + VOXEL {
						return 0.0;
					}
					continue;
				}
				let a = (low - start) / delta;
				let b = (low + VOXEL - start) / delta;
				t0 = t0.max(a.min(b));
				t1 = t1.min(a.max(b));
			}
			if t1 <= t0 { 0.0 } else { ((t1 - t0) * sheet.len / VOXEL).min(1.0) }
		};
		if sheet.lean == [0.0; 2] {
			return top * along(0.0) * height;
		}
		// a leaning sheet's middle line at heights through the voxel's layer, each slice's share by its height
		let slice = (high - low) / LEAN_SLICES as f32;
		let side = (0..LEAN_SLICES).map(|k| along(low + (k as f32 + 0.5) * slice - sheet.middle)).sum::<f32>() * slice / VOXEL;
		top * side
	}
}

/// The grid's fitted constants: `R_OBJECT_TUNE_GRID="sheet=0.6,chunk=64,chunkwidth=128"` overrides
/// them (the fits' renders).
#[doc(hidden)]
pub struct Tune {
	#[doc(hidden)]
	pub sheet: f32,
	/// [`CHUNK_HEIGHT`]
	chunk: f32,
	/// [`CHUNK_WIDTH`]
	chunk_width: f32,
}

/// How many heights through a voxel's layer a leaning sheet's share is taken at ([`Filler::sheet_share`]).
const LEAN_SLICES: usize = 8;

#[doc(hidden)]
pub fn tune() -> &'static Tune {
	static TUNE: std::sync::OnceLock<Tune> = std::sync::OnceLock::new();
	TUNE.get_or_init(|| {
		let mut tune = Tune { sheet: SHEET, chunk: CHUNK_HEIGHT, chunk_width: CHUNK_WIDTH };
		for pair in std::env::var("R_OBJECT_TUNE_GRID").unwrap_or_default().split(',') {
			let Some((key, value)) = pair.split_once('=') else {
				continue;
			};
			let Ok(value) = value.trim().parse::<f32>() else {
				continue;
			};
			match key.trim() {
				"sheet" => tune.sheet = value,
				"chunk" => tune.chunk = value,
				"chunkwidth" => tune.chunk_width = value,
				_ => {}
			}
		}
		tune
	})
}

/// Everything a filler's voxels read of its part: its fill, frame, size, transparency and a
/// SpecialMesh's type, Scale and Offset.
fn encode(part: &Part, fill: Fill, key: &mut Vec<u8>) {
	let floats = |key: &mut Vec<u8>, values: &[f32]| key.extend_from_slice(bytemuck::cast_slice(values));
	let tag = match fill {
		Fill::Box => 0u8,
		Fill::Shape(shape) => 1 + shape as u8,
		Fill::Hulls => u8::MAX,
	};
	key.push(tag);
	floats(key, &[part.transparency]);
	floats(key, &part.size.to_array());
	floats(key, &part.cframe.to_cols_array());
	if let Geometry::Special { mesh_type, scale, offset, .. } = &part.geometry {
		key.extend_from_slice(&mesh_type.to_le_bytes());
		floats(key, &scale.abs().to_array());
		floats(key, &offset.to_array());
	}
	if let (Fill::Hulls, Geometry::MeshPart { initial_size, .. } | Geometry::Union { initial_size, .. }, Some(collision)) = (fill, &part.geometry, &part.collision) {
		key.push(matches!(part.geometry, Geometry::Union { .. }) as u8);
		floats(key, &initial_size.to_array());
		key.extend_from_slice(&collision.solid_key().to_le_bytes());
	}
}

/// Everything [`build_in`] reads, in order: where the grid lies in a view's box, the sun it carries and the parts that
/// fill it ([`encode`]). Equal keys build equal grids.
pub fn key(scene: &Scene, sun: Option<Vec3>, light_box: Option<LightBox>) -> Vec<u8> {
	let mut key = Vec::new();
	if let Some(place) = light_box.and_then(|_| place_in(scene, light_box, sun.is_some())) {
		key.extend_from_slice(bytemuck::cast_slice(&place.origin.to_array()));
		key.extend_from_slice(bytemuck::cast_slice(&place.dims.map(|voxels| voxels as u32)));
		key.extend_from_slice(&(place.sky_layers as u32).to_le_bytes());
	}
	if let Some(sun) = sun {
		key.extend_from_slice(bytemuck::cast_slice(&sun.to_array()));
	}
	for part in &scene.parts {
		if let Some(fill) = fill(part) {
			encode(part, fill, &mut key);
		}
	}
	key
}

/// How many parts fill the grid.
pub fn filler_count(scene: &Scene) -> usize {
	scene.parts.iter().filter(|part| fill(part).is_some()).count()
}

/// A part as a shadowed local light's voxels see it under LightingStyle Soft (render::voxel_field::visibility): along each axis it
/// covers of a voxel the share of its cross-section the part's box takes up there, whatever its thickness and wherever in the
/// voxel it stands; a box that reaches on into the next voxel along the axis covers each by its share of the box's thickness (of a
/// voxel's, for a thicker one). Parts in one voxel add up, each by 1 - Transparency, to the whole of it at most. Every part that casts
/// shadows counts by its box, MeshParts, unions, balls and cylinders too, but for MeshParts that collide as their box
/// (CollisionFidelity Box), which hold nothing back (fixtures/lighting-style.luau "meshes" in a Roblox client: a sphere's
/// shell round the light, a pyramid beside it and a bevelled block in the voxel next to it leave the light whole at Box
/// fidelity; at Default or Hull the block darkens as a Part of its box does, so the client goes by what the MeshPart
/// collides with: the lobby's foliage, all Box, holds nothing back), and wedges, which cover little where their slope cuts a voxel
/// ([`WEDGE_COVER`]).
///
/// Measured with our own automation tool (studio-automation, Studio 0.751, Technology Voxel, quality 21;
/// 3d-light/lane-voxel-parts): walls 0.6 thick at four places in their voxel, a plate at three heights, a ball, a cylinder and pairs of
/// half blocks 4 studs from a lamp: the light lost on the floor within 0.0024 to 0.0035 of the lamp's, as the cells without a part are.
#[doc(hidden)]
pub struct LocalFiller {
	#[doc(hidden)]
	pub filler: Filler,
	#[doc(hidden)]
	pub lo: Vec3A,
	#[doc(hidden)]
	pub hi: Vec3A,
	/// Half-voxel (2 studs) projected onto each local axis of the box, for OBB-vs-voxel-AABB culling
	#[doc(hidden)]
	pub voxel_proj: Vec3A,
	/// A wedge's shape, which covers less than its box
	#[doc(hidden)]
	pub slope: Option<Shape>,
	/// Hash of this filler's exact geometry and opacity, for per-light visibility caching
	#[doc(hidden)]
	pub hash: u64,
}

/// What a voxel cut by a wedge's slope is covered along every axis, of what the wedge's box covers: 0.32, 0.30 and 0.30 along X, Y and Z for a
/// 4-stud WedgePart filling its voxel, 0.28, 0.30 and 0.30 for the same turned by 90 degrees (3d-light/lane-voxel-parts). A voxel
/// wholly under the slope counts as the box's and one wholly over it as empty, and a CornerWedgePart as a wedge: not measured.
#[doc(hidden)]
pub const WEDGE_COVER: f32 = 0.3;

/// How many columns a turned box's cover of a voxel is taken at ([`LocalFiller::turned_share`]), and the step between them in the
/// Fibonacci lattice they stand in: an edge along either side of the voxel passes them one by one, so the cover changes by a
/// hundredth at a time as a part turns.
const COLUMNS: usize = 89;
const COLUMN_STEP: usize = 55;

/// Whether `u`, in a part's box (each coordinate in -1..1 spans the part), lies under the slope of a wedge.
fn under_slope(shape: Shape, u: Vec3A) -> bool {
	match shape {
		// full height at +Z, the slope down to the front (-Z) edge
		Shape::Wedge => u.y <= u.z,
		// the apex above the +X, -Z corner
		Shape::CornerWedge => u.y <= u.x && u.y <= -u.z,
		_ => true,
	}
}

impl LocalFiller {
	#[doc(hidden)]
	pub fn new(filler: Filler, slope: Option<Shape>, hash: u64) -> Self {
		let (lo, hi) = (filler.center - filler.extent, filler.center + filler.extent);
		let turned = filler.inverse.abs();
		let voxel_proj = (turned.x_axis + turned.y_axis + turned.z_axis) * (VOXEL * 0.5);
		LocalFiller { filler, lo, hi, voxel_proj, slope, hash }
	}

	/// Per axis, the share of the voxel from `at` (its least corner) the part covers across it ([`LocalFiller`]), opaque;
	/// None where it does not reach into the voxel.
	fn share(&self, at: Vec3A) -> Option<[f32; 3]> {
		let share = self.box_share(at)?;
		let Some(shape) = self.slope else {
			return Some(share);
		};
		// which of the voxel's corners, brought onto the box, lie under the slope (a little inside the voxel: a slope that only
		// touches it cuts nothing)
		const INSET: f32 = 0.01;
		let under = (0..8u32)
			.filter(|corner| {
				let corner = at + INSET + Vec3A::new((corner & 1) as f32, (corner >> 1 & 1) as f32, (corner >> 2) as f32) * (VOXEL - 2.0 * INSET);
				let local = (self.filler.inverse * (corner - self.filler.center) / self.filler.half).clamp(Vec3A::NEG_ONE, Vec3A::ONE);
				under_slope(shape, local)
			})
			.count();
		match under {
			0 => None,
			8 => Some(share),
			_ => Some(share.map(|share| share * WEDGE_COVER)),
		}
	}

	/// [`LocalFiller::share`] of the part's box.
	#[doc(hidden)]
	pub fn box_share(&self, at: Vec3A) -> Option<[f32; 3]> {
		let filler = &self.filler;
		if filler.aligned {
			let inside = self.hi.min(at + VOXEL) - self.lo.max(at);
			if inside.min_element() <= 1e-3 {
				return None;
			}
			let deep = inside / (self.hi - self.lo).min(Vec3A::splat(VOXEL));
			let side = (inside / VOXEL).min(Vec3A::ONE);
			return Some([deep.x * side.y * side.z, side.x * deep.y * side.z, side.x * side.y * deep.z]);
		}
		let middle = (filler.inverse * (at + Vec3A::splat(VOXEL * 0.5) - filler.center)).abs();
		let margin = (at.abs().max_element().max(filler.center.abs().max_element()) * 1e-5).max(1e-3);
		if (middle - filler.half - self.voxel_proj).max_element() > margin {
			return None;
		}
		if (middle + self.voxel_proj + Vec3A::splat(margin) - filler.half).max_element() < 0.0 {
			return Some([1.0; 3]);
		}
		let share = self.turned_share(at);
		(share != [0.0; 3]).then_some(share)
	}

	/// [`LocalFiller::box_share`] of a turned box, column by column: how much of each column's run through the box lies in the
	/// voxel.
	fn turned_share(&self, at: Vec3A) -> [f32; 3] {
		let (inverse, half) = (self.filler.inverse, self.filler.half);
		let step = VOXEL / COLUMNS as f32;
		std::array::from_fn(|axis| {
			let along = inverse.col(axis);
			let mut covered = 0.0f32;
			for column in 0..COLUMNS {
				let mut from = at;
				from[(axis + 1) % 3] += (column as f32 + 0.5) * step;
				from[(axis + 2) % 3] += ((column * COLUMN_STEP % COLUMNS) as f32 + 0.5) * step;
				let from = inverse * (from - self.filler.center);
				let (mut enters, mut leaves) = (f32::NEG_INFINITY, f32::INFINITY);
				for side in 0..3 {
					if along[side].abs() < 1e-6 {
						if from[side].abs() > half[side] {
							leaves = f32::NEG_INFINITY;
						}
						continue;
					}
					let (a, b) = ((-half[side] - from[side]) / along[side], (half[side] - from[side]) / along[side]);
					enters = enters.max(a.min(b));
					leaves = leaves.min(a.max(b));
				}
				let inside = leaves.min(VOXEL) - enters.max(0.0);
				if inside > 0.0 {
					covered += inside / (leaves - enters).min(VOXEL);
				}
			}
			covered / COLUMNS as f32
		})
	}
}

/// Coarse 2D X-Z spatial grid indexing [`LocalFiller`]s so each light visits only the fillers whose
/// world AABB can overlap its voxel box.
#[doc(hidden)]
pub struct LocalGrid {
	origin: [f32; 2],
	dims: [usize; 2],
	inv_cell: f32,
	starts: Vec<u32>,
	indices: Vec<u32>,
	/// Fillers spanning too many cells or lying outside the clamped grid (and all fillers for small scenes)
	overflow: Vec<u32>,
}

const LOCAL_GRID_CELL: f32 = 32.0;
const LOCAL_GRID_MAX_SIDE: usize = 128;
const LOCAL_GRID_MAX_CELLS_PER_FILLER: usize = 16;

impl LocalGrid {
	fn build(fillers: &[LocalFiller]) -> Self {
		// Compute bounds from compact fillers (ignoring huge baseplates/skyboxes that span > 256 studs)
		// so one giant floor does not blow out the grid resolution for normal parts.
		let (mut lo_x, mut hi_x) = (f32::INFINITY, f32::NEG_INFINITY);
		let (mut lo_z, mut hi_z) = (f32::INFINITY, f32::NEG_INFINITY);
		for lf in fillers {
			let sx = lf.hi.x - lf.lo.x;
			let sz = lf.hi.z - lf.lo.z;
			if sx <= LOCAL_GRID_CELL * 8.0 && sz <= LOCAL_GRID_CELL * 8.0 && lf.lo.x.abs() < 1e6 && lf.lo.z.abs() < 1e6 {
				lo_x = lo_x.min(lf.lo.x);
				hi_x = hi_x.max(lf.hi.x);
				lo_z = lo_z.min(lf.lo.z);
				hi_z = hi_z.max(lf.hi.z);
			}
		}
		if fillers.len() <= 32 || !lo_x.is_finite() || !lo_z.is_finite() {
			return Self {
				origin: [0.0; 2],
				dims: [0, 0],
				inv_cell: 0.0,
				starts: Vec::new(),
				indices: Vec::new(),
				overflow: (0..fillers.len() as u32).collect(),
			};
		}
		let span_x = (hi_x - lo_x).max(LOCAL_GRID_CELL);
		let span_z = (hi_z - lo_z).max(LOCAL_GRID_CELL);
		let cell = LOCAL_GRID_CELL.max(span_x / LOCAL_GRID_MAX_SIDE as f32).max(span_z / LOCAL_GRID_MAX_SIDE as f32);
		let inv_cell = 1.0 / cell;
		let ox = (lo_x * inv_cell).floor() * cell;
		let oz = (lo_z * inv_cell).floor() * cell;
		let nx = (((hi_x - ox) * inv_cell).floor() as usize + 1).clamp(1, LOCAL_GRID_MAX_SIDE);
		let nz = (((hi_z - oz) * inv_cell).floor() as usize + 1).clamp(1, LOCAL_GRID_MAX_SIDE);
		let cell_range = |lf: &LocalFiller| -> Option<(usize, usize, usize, usize)> {
			let x0f = ((lf.lo.x - ox) * inv_cell).floor();
			let x1f = ((lf.hi.x - ox) * inv_cell).floor();
			let z0f = ((lf.lo.z - oz) * inv_cell).floor();
			let z1f = ((lf.hi.z - oz) * inv_cell).floor();
			if x0f < 0.0 || z0f < 0.0 || x1f >= nx as f32 || z1f >= nz as f32 {
				return None;
			}
			let (x0, x1, z0, z1) = (x0f as usize, x1f as usize, z0f as usize, z1f as usize);
			let count = (x1 - x0 + 1).saturating_mul(z1 - z0 + 1);
			(count <= LOCAL_GRID_MAX_CELLS_PER_FILLER).then_some((x0, x1, z0, z1))
		};
		let mut starts = vec![0u32; nx * nz + 1];
		let mut overflow = Vec::new();
		for (idx, lf) in fillers.iter().enumerate() {
			if let Some((x0, x1, z0, z1)) = cell_range(lf) {
				for cz in z0..=z1 {
					let base = cz * nx;
					for cx in x0..=x1 {
						starts[base + cx + 1] += 1;
					}
				}
			} else {
				overflow.push(idx as u32);
			}
		}
		for i in 1..starts.len() {
			starts[i] += starts[i - 1];
		}
		let mut next = starts.clone();
		let mut indices = vec![0u32; *starts.last().unwrap() as usize];
		for (idx, lf) in fillers.iter().enumerate() {
			if let Some((x0, x1, z0, z1)) = cell_range(lf) {
				for cz in z0..=z1 {
					let base = cz * nx;
					for cx in x0..=x1 {
						let cell_idx = base + cx;
						indices[next[cell_idx] as usize] = idx as u32;
						next[cell_idx] += 1;
					}
				}
			}
		}
		Self { origin: [ox, oz], dims: [nx, nz], inv_cell, starts, indices, overflow }
	}
}

#[doc(hidden)]
pub struct LocalFillers {
	#[doc(hidden)]
	pub fillers: Vec<LocalFiller>,
	#[doc(hidden)]
	pub grid: LocalGrid,
}

impl LocalFillers {
	#[doc(hidden)]
	pub fn new(scene: &Scene) -> Self {
		use std::hash::{Hash, Hasher};
		let mut boxes: Vec<(&Part, (Vec3, Vec3A))> = Vec::with_capacity(scene.parts.len());
		// (a MeshPart that collides as its box, CollisionFidelity Box, holds nothing back)
		for part in scene.parts.iter().map(|part| &**part).filter(|part| is_local_filler(part)) {
			match &part.geometry {
				Geometry::Collision { mesh, key, .. } if part.class == "Terrain" => {
					for &(low, high) in kept_terrain_boxes(*key, mesh, part.cframe.translation.into()).iter() {
						let center = part.cframe.transform_point3((low + high) * 0.5);
						boxes.push((part, ((high - low).max(Vec3::splat(0.01)), center.into())));
					}
				}
				_ => boxes.push((part, filled_box(part))),
			}
		}
		let fillers: Vec<LocalFiller> = boxes
			.into_iter()
			.map(|(part, filled)| {
				let filler = Filler::filling(part, Fill::Box, filled);
				let mut hasher = std::collections::hash_map::DefaultHasher::new();
				for value in [filler.center.to_array(), filler.half.to_array(), filler.inverse.x_axis.to_array(), filler.inverse.y_axis.to_array(), filler.inverse.z_axis.to_array()].iter().flatten().chain([&filler.opacity]) {
					value.to_bits().hash(&mut hasher);
				}
				let slope = match part.geometry {
					Geometry::Wedge => Some(Shape::Wedge),
					Geometry::CornerWedge => Some(Shape::CornerWedge),
					_ => None,
				};
				slope.map(|shape| shape as u8).hash(&mut hasher);
				LocalFiller::new(filler, slope, hasher.finish())
			})
			.collect();
		let grid = LocalGrid::build(&fillers);
		LocalFillers { fillers, grid }
	}

	#[doc(hidden)]
	pub fn is_empty(&self) -> bool {
		self.fillers.is_empty()
	}

	/// Indices of fillers whose world AABB can overlap the voxel box `[min, min + dims * VOXEL]`,
	/// sorted in ascending original filler order without duplicates.
	#[doc(hidden)]
	pub fn query(&self, min: Vec3, dims: [usize; 3]) -> Vec<u32> {
		let max = min + Vec3::new(dims[0] as f32, dims[1] as f32, dims[2] as f32) * VOXEL;
		let overlaps = |lf: &LocalFiller| lf.hi.x >= min.x && lf.lo.x <= max.x && lf.hi.y >= min.y && lf.lo.y <= max.y && lf.hi.z >= min.z && lf.lo.z <= max.z;
		let mut out = Vec::new();
		for &idx in &self.grid.overflow {
			if overlaps(&self.fillers[idx as usize]) {
				out.push(idx);
			}
		}
		let [nx, nz] = self.grid.dims;
		if nx > 0 && nz > 0 {
			let [ox, oz] = self.grid.origin;
			let inv = self.grid.inv_cell;
			let x0f = ((min.x - ox) * inv).floor();
			let x1f = ((max.x - ox) * inv).floor();
			let z0f = ((min.z - oz) * inv).floor();
			let z1f = ((max.z - oz) * inv).floor();
			if x1f >= 0.0 && z1f >= 0.0 && x0f < nx as f32 && z0f < nz as f32 {
				let x0 = x0f.max(0.0) as usize;
				let x1 = (x1f as usize).min(nx - 1);
				let z0 = z0f.max(0.0) as usize;
				let z1 = (z1f as usize).min(nz - 1);
				for cz in z0..=z1 {
					let base = cz * nx;
					for cx in x0..=x1 {
						let cell = base + cx;
						let start = self.grid.starts[cell] as usize;
						let end = self.grid.starts[cell + 1] as usize;
						for &idx in &self.grid.indices[start..end] {
							if overlaps(&self.fillers[idx as usize]) {
								out.push(idx);
							}
						}
					}
				}
			}
		}
		out.sort_unstable();
		out.dedup();
		out
	}

	/// Per-light visibility cache key: hashes only the light's position, range and the fillers that
	/// overlap its voxel box, so moving parts elsewhere do not invalidate unaffected lights.
	#[doc(hidden)]
	pub fn light_key(&self, candidates: &[u32], position: Vec3, range: f32) -> u64 {
		use std::hash::{Hash, Hasher};
		let mut hasher = std::collections::hash_map::DefaultHasher::new();
		(position.to_array().map(f32::to_bits), range.to_bits(), candidates.len()).hash(&mut hasher);
		for &idx in candidates {
			self.fillers[idx as usize].hash.hash(&mut hasher);
		}
		hasher.finish()
	}

	/// Per axis (X, Y, Z), the share of its cross-section across that axis the parts cover ([`LocalFiller`]) of each of the
	/// voxels from `min` (a multiple of the voxel), `dims` along X, Y and Z, index x + nx (z + nz y), for those whose
	/// middle lies within `radius` of `centre` (the others 0); None where they cover none of those.
	#[doc(hidden)]
	pub fn cover(&self, candidates: &[u32], min: Vec3, dims: [usize; 3], centre: Vec3, radius: f32) -> Option<[Vec<f32>; 3]> {
		let [nx, ny, nz] = dims;
		let mut cover: Option<[Vec<f32>; 3]> = None;
		let to_middle = Vec3A::from(min) + VOXEL * 0.5 - Vec3A::from(centre);
		for &idx in candidates {
			let local = &self.fillers[idx as usize];
			let Some((first, last)) = reach(&local.filler, min, dims) else {
				continue;
			};
			for y in first[1]..=last[1] {
				for z in first[2]..=last[2] {
					for x in first[0]..=last[0] {
						let from_min = Vec3A::new(x as f32, y as f32, z as f32) * VOXEL;
						if (from_min + to_middle).length_squared() > radius * radius {
							continue;
						}
						let Some(share) = local.share(Vec3A::from(min) + from_min) else {
							continue;
						};
						let cover = cover.get_or_insert_with(|| std::array::from_fn(|_| vec![0.0; nx * ny * nz]));
						for (axis, share) in cover.iter_mut().zip(share) {
							let covered = &mut axis[x + nx * (z + nz * y)];
							*covered = (*covered + share * local.filler.opacity).min(1.0);
						}
					}
				}
			}
		}
		cover
	}
}

/// The scene's grid, carrying the sun while it is up ([`grid_sun`]).
pub fn build(scene: &Scene) -> Option<LightGrid> {
	build_from(scene, None, false, grid_sun(scene)).map(|state| LightGrid { origin: state.origin, dims: state.dims, values: state.values, sun: state.sun })
}

/// The direction the grid's sun light comes from while the sun or moon is up; `None` otherwise and in a
/// ViewportFrame's world. A view reads it where its shadow maps do not reach: past their reach from the camera at
/// every graphics quality level (the client's `voxsun` from 900 studs up is the same at levels 3-21), everywhere at
/// a level without them or under `RObjectNoSunShadowMaps` (crate::quality, render::view_sun_cascades).
pub fn grid_sun(scene: &Scene) -> Option<Vec3> {
	let environment = &scene.environment;
	if environment.viewport.is_some() {
		return None;
	}
	let direct = super::environment::direct_light(environment.clock_time, environment.geographic_latitude, environment.environment_diffuse_scale);
	(direct.direction.y > 0.0 && direct.strength.max_element() > 0.0).then_some(direct.direction)
}

/// What a build keeps for the next one's update: each filler's key and voxels, the voxels'
/// transmissions and the light entering every layer, and what the sun's light was propagated with.
#[doc(hidden)]
pub struct Detail {
	keys: Vec<u8>,
	ranges: Vec<std::ops::Range<usize>>,
	#[doc(hidden)]
	pub filled: Vec<Vec<(u32, f32)>>,
	#[doc(hidden)]
	pub transmission: Vec<f32>,
	#[doc(hidden)]
	pub entering: Vec<u8>,
	/// The sun the state's `sun` was propagated from
	sun_from: Option<Vec3>,
	/// What lets the sun's light be propagated again only where it can change ([`propagate_sun_again`])
	#[doc(hidden)]
	pub sun: Option<SunDetail>,
}

/// What the sun's light was propagated with: each voxel's light (as the transmissions' layout), what each voxel lets through of this
/// sun's, and what covers it.
#[doc(hidden)]
pub struct SunDetail {
	#[doc(hidden)]
	pub light: Vec<f32>,
	#[doc(hidden)]
	pub transmission: Vec<f32>,
	#[doc(hidden)]
	pub cover: SunCover,
}

/// Which of a grid's voxels may hold other values than the grid it was updated from ([`GridState::change`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Change {
	/// Built anew, from no grid.
	Anew,
	/// Those within the box from `min` to `max` (voxels along X, Y and Z, `max` excluded): none when it is empty.
	Within { min: [usize; 3], max: [usize; 3] },
}

impl Change {
	#[doc(hidden)]
	pub const NONE: Change = Change::Within { min: [usize::MAX; 3], max: [0; 3] };

	/// No voxel's values changed.
	pub fn none(&self) -> bool {
		matches!(self, Change::Within { min, max } if (0..3).any(|axis| min[axis] >= max[axis]))
	}

	fn add(&mut self, x: usize, y: usize, z: usize) {
		if let Change::Within { min, max } = self {
			for (axis, at) in [x, y, z].into_iter().enumerate() {
				min[axis] = min[axis].min(at);
				max[axis] = max[axis].max(at + 1);
			}
		}
	}

	fn whole(dims: [usize; 3]) -> Change {
		Change::Within { min: [0; 3], max: dims }
	}
}

/// Live uploads use one tight box per occupied tile. Two distant changes
/// must not force a write of all the unchanged texels between them.
#[derive(Default)]
#[doc(hidden)]
pub struct Patches {
	pub boxes: std::collections::HashMap<[usize; 3], Change, foldhash::fast::RandomState>,
}

#[doc(hidden)]
pub struct Changes<'a> {
	#[doc(hidden)]
	pub overall: Change,
	#[doc(hidden)]
	pub patches: Option<&'a mut Patches>,
}

impl Changes<'_> {
	fn whole(&mut self, dims: [usize; 3]) {
		self.overall = Change::whole(dims);
		if let Some(patches) = &mut self.patches {
			patches.boxes.clear();
		}
	}

	fn add(&mut self, x: usize, y: usize, z: usize) {
		self.overall.add(x, y, z);
		if let Some(patches) = &mut self.patches {
			const TILE: usize = 32;
			let tile = [x / TILE, y / TILE, z / TILE];
			patches.boxes.entry(tile).or_insert(Change::NONE).add(x, y, z);
		}
	}
}

/// A built grid, with what its next update needs when it was asked to keep that.
pub struct GridState {
	pub origin: Vec3,
	pub dims: [usize; 3],
	/// [`Place::sky_layers`] and [`Place::sun_apart`]
	#[doc(hidden)]
	pub sky_layers: usize,
	#[doc(hidden)]
	pub sun_apart: bool,
	/// Its visibility per voxel, as [`LightGrid::values`]
	pub values: Vec<u8>,
	/// The sun's light per voxel, as [`LightGrid::sun`]
	pub sun: Option<Vec<u8>>,
	/// Where its values differ from those of the grid it was updated from
	pub change: Change,
	#[doc(hidden)]
	pub fillers: usize,
	#[doc(hidden)]
	pub detail: Option<Detail>,
}

impl GridState {
	#[doc(hidden)]
	pub fn check(&self, scene: &Scene, sun: Option<Vec3>, light_box: Option<LightBox>) {
		let fresh = build_in(scene, None, true, sun, light_box).expect("live grid without fillers");
		assert_eq!(self.place(), fresh.place());
		assert_eq!(Some(self.place()), place_in(scene, light_box, sun.is_some()));
		assert!(self.values == fresh.values, "sky bytes differ");
		assert!(self.sun == fresh.sun, "sun bytes differ");
		let detail = self.detail.as_ref().unwrap();
		let expected = fresh.detail.as_ref().unwrap();
		assert!(same_bits(&detail.transmission, &expected.transmission), "transmission differs");
		assert!(detail.entering == expected.entering, "entering light differs");
		assert_eq!(detail.sun_from, expected.sun_from);
		if let Some(reference) = &expected.sun {
			let actual = detail.sun.as_ref().unwrap();
			assert!(same_bits(&actual.light, &reference.light), "sun light differs");
			assert!(same_bits(&actual.transmission, &reference.transmission), "sun transmission differs");
			assert!(actual.cover.sides == reference.cover.sides, "sun cover differs");
		}
	}

	/// Where it lies ([`place_in`] of its scene, box and sun).
	pub fn place(&self) -> Place {
		Place { origin: self.origin, dims: self.dims, sky_layers: self.sky_layers, sun_apart: self.sun_apart }
	}

	pub fn fillers(&self) -> usize {
		self.fillers
	}

	pub fn kept(&self) -> bool {
		self.detail.is_some()
	}

	/// Lets go of what only an update reads.
	pub fn forget(&mut self) {
		self.detail = None;
		self.values = Vec::new();
		self.sun = None;
	}

	/// Lets go of what only propagates the sun's light again where it changed (the next update propagates it anew
	/// where any of its transmissions changed); whether there was any.
	pub fn forget_sun(&mut self) -> bool {
		self.detail.as_mut().and_then(|detail| detail.sun.take()).is_some()
	}

	pub fn bytes(&self) -> u64 {
		let detail = self.detail.as_ref().map_or(0, |detail| {
			let sun = detail.sun.as_ref().map_or(0, |sun| (sun.light.len() + sun.transmission.len()) * 4 + sun.cover.bytes());
			detail.keys.len() + detail.ranges.len() * 16 + detail.filled.iter().map(|voxels| voxels.len() * 8 + 24).sum::<usize>() + detail.transmission.len() * 4 + detail.entering.len() + sun
		});
		(self.values.len() + self.sun.as_ref().map_or(0, Vec::len) + detail) as u64
	}
}

/// The scene's grid, carrying `sun`'s light if given ([`grid_sun`]; only a view that sees past its sun shadow maps
/// reads it, render::grid_sun_for). From `previous` (a state kept from a scene with as many fillers in the same
/// grid) only the voxels the changed fillers filled or fill now are combined again, and the light below them
/// propagated again; otherwise it is built anew. `keep` keeps what the next update needs.
pub fn build_from(scene: &Scene, previous: Option<GridState>, keep: bool, sun: Option<Vec3>) -> Option<GridState> {
	build_in(scene, previous, keep, sun, None)
}

/// [`build_from`], the grid cut to a view's box: none where no filler reaches into it.
pub fn build_in(scene: &Scene, previous: Option<GridState>, keep: bool, sun: Option<Vec3>, light_box: Option<LightBox>) -> Option<GridState> {
	build_grid(scene, previous, keep, sun, light_box, None)
}

#[doc(hidden)]
pub fn build_live(scene: &Scene, previous: Option<GridState>, sun: Option<Vec3>, light_box: Option<LightBox>, patches: &mut Patches) -> Option<GridState> {
	build_grid(scene, previous, true, sun, light_box, Some(patches))
}

fn build_grid(scene: &Scene, previous: Option<GridState>, keep: bool, sun: Option<Vec3>, light_box: Option<LightBox>, patches: Option<&mut Patches>) -> Option<GridState> {
	let need_keys = keep || previous.as_ref().is_some_and(|p| p.detail.is_some());
	let mut keys = Vec::new();
	let mut ranges = Vec::new();
	let capacity = if patches.is_some() { previous.as_ref().map_or(0, GridState::fillers) } else { scene.parts.len() };
	let mut fillers = Vec::with_capacity(capacity);
	for part in &scene.parts {
		if let Some(fill) = fill(part) {
			if need_keys {
				let start = keys.len();
				encode(part, fill, &mut keys);
				ranges.push(start..keys.len());
			}
			fillers.push(Filler::new(part, fill));
		}
	}
	let Place { origin: min, dims, sky_layers, sun_apart } = place(fillers.iter().map(|filler| (filler.center, filler.extent)), light_box, sun.is_some())?;
	// (a kept grid of the same size moved elsewhere: what it propagated is this one's where its transmissions are)
	let mut same_size = None;
	if let Some(GridState { origin, dims: kept_dims, sky_layers: kept_layers, values, sun: kept_sun, detail: Some(detail), .. }) = previous
		&& kept_dims == dims
		&& kept_layers == sky_layers
	{
		if origin == min && (patches.is_some() || detail.ranges.len() == ranges.len()) {
			if let Some(state) = update(&fillers, (&keys, &ranges), (min, dims, sky_layers), (values, kept_sun), detail, keep, sun, patches) {
				return Some(GridState { sun_apart, ..state });
			}
		} else if patches.is_none() {
			same_size = Some(Propagated { values, sun: kept_sun, detail, floors: chunk_floors(origin, kept_dims, sky_layers) });
		}
	}
	Some(GridState { sun_apart, ..full(&fillers, (keys, ranges), (min, dims, sky_layers), keep, sun, same_size) })
}

/// How far a grid of `dims` voxels reaches, in studs.
pub fn size(dims: [usize; 3]) -> Vec3 {
	Vec3::from(dims.map(|voxels| voxels as f32)) * VOXEL
}

/// Where the scene's grid lies ([`place`]).
pub fn place_in(scene: &Scene, light_box: Option<LightBox>, sun: bool) -> Option<Place> {
	// (gathered once: they are gone over for the box and for the sun's chunks)
	let filled = |part: &Arc<Part>| {
		let fill = fill(part)?;
		let hulls = if matches!(fill, Fill::Hulls) { hulls(part) } else { Vec::new() };
		(!matches!(fill, Fill::Hulls) || !hulls.is_empty()).then(|| filled_bounds(part, fill, &hulls))
	};
	place(scene.parts.iter().filter_map(filled).collect::<Vec<_>>().into_iter(), light_box, sun)
}

/// Where a grid lies ([`place`]).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
	/// Its minimum corner.
	pub origin: Vec3,
	/// Its voxels along X, Y and Z.
	pub dims: [usize; 3],
	/// How many of its layers lie under the top of the view's box, where the sky's light starts: all of them without one.
	pub sky_layers: usize,
	/// The chunks the sun is kept in lie apart from the view's box: the grid holds the box alone.
	pub sun_apart: bool,
}

/// Where the grid of fillers with these boxes (their centres and half extents) lies: around those that reach into the view's
/// box, as far as it goes, and for a grid that carries the sun around those in the chunks the sun is kept in too, where
/// those meet the box; none when none does.
fn place(fillers: impl Iterator<Item = (Vec3A, Vec3A)> + Clone, light_box: Option<LightBox>, sun: bool) -> Option<Place> {
	let around = |low: Vec3, high: Vec3| {
		let corners = fillers.clone().map(|(center, extent)| (Vec3::from(center - extent), Vec3::from(center + extent)));
		let (lo, hi) = corners.filter(|(lo, hi)| lo.cmplt(high).all() && hi.cmpgt(low).all()).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))?;
		// open voxels around ([`AROUND`]), two below and one above (the light entering it is the open sky's)
		let beside = (hi.y - lo.y).clamp(AROUND[0], AROUND[1]);
		let min = ((lo - Vec3::new(beside, 8.0, beside)) / VOXEL).floor() * VOXEL;
		let max = ((hi + Vec3::new(beside, 4.0, beside)) / VOXEL).ceil() * VOXEL;
		Some((min.max(low), max.min(high)))
	};
	if let Some(light_box) = light_box {
		let (low, high) = light_box.corners();
		let top = high.y;
		let sky = around(low, high);
		let (low, high) = light_box.sun_corners();
		let lit = if sun { around(low, high) } else { None };
		let (mut low, mut high) = sky.or(lit)?;
		let mut sun_apart = false;
		if let (Some(_), Some((from, to))) = (sky, lit) {
			if from.cmple(high).all() && to.cmpge(low).all() {
				(low, high) = (low.min(from), high.max(to));
			} else {
				sun_apart = true;
			}
		}
		let layers = |from: f32, to: f32| ((to - from) / VOXEL) as usize;
		let dims = [layers(low.x, high.x), layers(low.y, high.y), layers(low.z, high.z)];
		return Some(Place { origin: low, dims, sky_layers: layers(low.y, top.max(low.y)).min(dims[1]), sun_apart });
	}
	let (mut min, mut max) = around(Vec3::splat(f32::NEG_INFINITY), Vec3::splat(f32::INFINITY))?;
	let limits = Vec3::new(MAX_XZ as f32, MAX_Y as f32, MAX_XZ as f32) * VOXEL;
	for axis in 0..3 {
		if max[axis] - min[axis] > limits[axis] {
			let middle = ((min[axis] + max[axis]) * 0.5 / VOXEL).round() * VOXEL;
			// keep the top (where the light enters) when cutting vertically
			if axis == 1 {
				min[axis] = max[axis] - limits[axis];
			} else {
				min[axis] = middle - limits[axis] * 0.5;
				max[axis] = middle + limits[axis] * 0.5;
			}
		}
	}
	// (at least a voxel along each axis: past about 1e11 studs a float cannot hold the cut's span around the middle, and
	// the cut came out empty)
	let dims = [((max.x - min.x) / VOXEL) as usize, ((max.y - min.y) / VOXEL) as usize, ((max.z - min.z) / VOXEL) as usize].map(|n| n.max(1));
	Some(Place { origin: min, dims, sky_layers: dims[1], sun_apart: false })
}

/// A voxel's minimum corner (voxel x + nx (z + nz y)).
#[doc(hidden)]
pub fn corner(voxel: usize, min: Vec3, [nx, _, nz]: [usize; 3]) -> Vec3A {
	let (x, rest) = (voxel % nx, voxel / nx);
	let (z, y) = (rest % nz, rest / nz);
	Vec3A::from(min) + Vec3A::new(x as f32, y as f32, z as f32) * VOXEL
}

/// The voxels a filler's world box reaches within the grid: the first and the last along X, Y and Z; none
/// where it lies outside.
#[doc(hidden)]
pub fn reach(filler: &Filler, min: Vec3, [nx, ny, nz]: [usize; 3]) -> Option<([usize; 3], [usize; 3])> {
	let first = ((Vec3::from(filler.center - filler.extent) - min) / VOXEL).floor().max(Vec3::ZERO);
	let last = ((Vec3::from(filler.center + filler.extent) - min) / VOXEL).floor().min(Vec3::new((nx - 1) as f32, (ny - 1) as f32, (nz - 1) as f32));
	if first.x > last.x || first.y > last.y || first.z > last.z {
		return None;
	}
	Some(([first.x as usize, first.y as usize, first.z as usize], [last.x as usize, last.y as usize, last.z as usize]))
}

/// Which fillers can cover a voxel, by blocks of BLOCK voxels a side: those whose world box reaches the
/// block, in their order (a voxel a filler covers is one its box reaches: [`voxels`]). An update asked every
/// filler for each voxel it combined again ([`voxel_transmission`]): on a place of 30,000 parts two reads
/// of each part's list a voxel, for the handful that reach it.
struct Blocks {
	dims: [usize; 3],
	/// Each block's first number in `numbers` (and the end after the last block's)
	starts: Vec<u32>,
	numbers: Vec<u32>,
}

const BLOCK: usize = 4;

impl Blocks {
	fn new<T>(fillers: &[Filler], filled: &[Vec<T>], min: Vec3, dims: [usize; 3]) -> Self {
		let blocks = dims.map(|voxels| voxels.div_ceil(BLOCK));
		let reaches: Vec<Option<([usize; 3], [usize; 3])>> = fillers.iter().zip(filled).map(|(filler, filled)| if filled.is_empty() { None } else { reach(filler, min, dims) }).collect();
		let each = |first: [usize; 3], last: [usize; 3], visit: &mut dyn FnMut(usize)| {
			for y in first[1] / BLOCK..=last[1] / BLOCK {
				for z in first[2] / BLOCK..=last[2] / BLOCK {
					for x in first[0] / BLOCK..=last[0] / BLOCK {
						visit(x + blocks[0] * (z + blocks[2] * y));
					}
				}
			}
		};
		let mut starts = vec![0u32; blocks[0] * blocks[1] * blocks[2] + 1];
		for (first, last) in reaches.iter().flatten() {
			each(*first, *last, &mut |block| starts[block + 1] += 1);
		}
		for block in 1..starts.len() {
			starts[block] += starts[block - 1];
		}
		// (each block's numbers ascend: the fillers are placed in their order)
		let mut next = starts.clone();
		let mut numbers = vec![0u32; *starts.last().unwrap() as usize];
		for (number, reach) in reaches.iter().enumerate() {
			if let Some((first, last)) = reach {
				each(*first, *last, &mut |block| {
					numbers[next[block] as usize] = number as u32;
					next[block] += 1;
				});
			}
		}
		Self { dims, starts, numbers }
	}

	/// The fillers whose box reaches `voxel`'s block, ascending.
	fn near(&self, voxel: u32) -> &[u32] {
		let [nx, _, nz] = self.dims;
		let (x, rest) = (voxel as usize % nx, voxel as usize / nx);
		let (z, y) = (rest % nz, rest / nz);
		let blocks = self.dims.map(|voxels| voxels.div_ceil(BLOCK));
		let block = x / BLOCK + blocks[0] * (z / BLOCK + blocks[2] * (y / BLOCK));
		&self.numbers[self.starts[block] as usize..self.starts[block + 1] as usize]
	}
}

/// Cached per-cell coverage of one partial voxel of a leaning sheet or a turned block so [`combine_full`]
/// never recomputes it.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub enum CachedCells {
	/// The footprint, and the side share, which is the larger
	Side([f32; CELLS * CELLS], f32),
	Cells([f32; CELLS * CELLS]),
}

/// What the single per-filler pass in [`full`] produces.
#[doc(hidden)]
pub struct FillerBuild {
	#[doc(hidden)]
	pub sky: Vec<(u32, f32)>,
	/// Cached cells for partial sky voxels (`share < 1.0 - 1e-6`) of leaning sheets and turned blocks, in lockstep with
	/// the partial entries of `sky`. Empty for other fillers.
	#[doc(hidden)]
	pub sky_cache: Vec<CachedCells>,
}

/// Converts a world-space `[min_x, max_x, min_z, max_z]` box into an inclusive voxel range clamped to
/// `first..=last`, returning `None` when disjoint. Falls back to `first..=last` at extreme coordinates
/// where `f32` subtraction loses sub-voxel precision.
#[inline]
fn layer_xz_range(bounds: [f32; 4], min: Vec3, first: [usize; 3], last: [usize; 3]) -> Option<(usize, usize, usize, usize)> {
	if min.abs().max_element() >= 1e5 || bounds.iter().any(|v| !v.is_finite() || v.abs() >= 1e5) {
		return Some((first[0], last[0], first[2], last[2]));
	}
	let x0f = ((bounds[0] - min.x) / VOXEL - 1e-3).floor();
	let x1f = ((bounds[1] - min.x) / VOXEL + 1e-3).floor();
	let z0f = ((bounds[2] - min.z) / VOXEL - 1e-3).floor();
	let z1f = ((bounds[3] - min.z) / VOXEL + 1e-3).floor();
	if x1f < first[0] as f32 || x0f > last[0] as f32 || z1f < first[2] as f32 || z0f > last[2] as f32 {
		return None;
	}
	let x0 = (x0f.max(first[0] as f32) as usize).max(first[0]);
	let x1 = (x1f.min(last[0] as f32) as usize).min(last[0]);
	let z0 = (z0f.max(first[2] as f32) as usize).max(first[2]);
	let z1 = (z1f.min(last[2] as f32) as usize).min(last[2]);
	(x0 <= x1 && z0 <= z1).then_some((x0, x1, z0, z1))
}

/// The exact mean of a uniform `[value; CELLS * CELLS]` cell array, matching
/// `[value; CELLS * CELLS].iter().sum::<f32>() / (CELLS * CELLS) as f32` bit-for-bit.
#[inline]
fn uniform_share(value: f32) -> f32 {
	[value; CELLS * CELLS].iter().sum::<f32>() / (CELLS * CELLS) as f32
}

/// Computes a filler's sky voxels, and its cached cells for shared-voxel combining, in one pass.
#[doc(hidden)]
pub fn build_filler(filler: &Filler, min: Vec3, dims: [usize; 3], sky_top: f32) -> FillerBuild {
	let [nx, _, nz] = dims;
	let is_slant = matches!(filler.fill, Fill::Box) && filler.slant.is_some();
	let mut sky = if is_slant { Vec::with_capacity(16) } else { Vec::new() };
	let mut sky_cache = if is_slant { Vec::with_capacity(16) } else { Vec::new() };
	let Some((first, last)) = reach(filler, min, dims) else {
		return FillerBuild { sky, sky_cache };
	};
	match filler.fill {
		Fill::Box if filler.slant.is_some() => {
			let slant = filler.slant.unwrap();
			let sheet = filler.sheet.unwrap();
			for y in first[1]..=last[1] {
				let corner_y = min.y + y as f32 * VOXEL;
				let slant_layer = slant.layer(corner_y);
				let sheet_layer = sheet.layer(corner_y, sky_top);
				if slant_layer.is_none() && sheet_layer.is_none() {
					continue;
				}
				// Tight XZ voxel bounds covering the union of the slant footprint and sheet middle line in this layer.
				let bounds = match (slant_layer, sheet_layer) {
					(Some(sl), Some(sh)) => [
						(sl.centre_x - sl.reach_x).min(sh.bounds[0]),
						(sl.centre_x + sl.reach_x).max(sh.bounds[1]),
						(sl.centre_z - sl.reach_z).min(sh.bounds[2]),
						(sl.centre_z + sl.reach_z).max(sh.bounds[3]),
					],
					(Some(sl), None) => [sl.centre_x - sl.reach_x, sl.centre_x + sl.reach_x, sl.centre_z - sl.reach_z, sl.centre_z + sl.reach_z],
					(None, Some(sh)) => sh.bounds,
					(None, None) => unreachable!(),
				};
				let Some((x0, x1, z0, z1)) = layer_xz_range(bounds, min, first, last) else {
					continue;
				};
				let sheet_cap = sheet_layer.map_or(0.0, |sh| sh.most);
				let y_off = nz * y;
				for z in z0..=z1 {
					let corner_z = min.z + z as f32 * VOXEL;
					let row_off = nx * (z + y_off);
					for x in x0..=x1 {
						let corner_x = min.x + x as f32 * VOXEL;
						let voxel = (x + row_off) as u32;
						let slant_hit = slant_layer.and_then(|sl| slant.cells_in_layer(sl, corner_x, corner_z));
						let geom_share = slant_hit.map_or(0.0, |(_, share)| share);
						let sky_sheet = match sheet_layer {
							Some(sh) if !(sheet_cap.is_finite() && geom_share >= sheet_cap) => sh.share(corner_x, corner_z),
							_ => 0.0,
						};
						let sky_uniform = sky_sheet > geom_share;
						let sky_share = if sky_uniform { uniform_share(sky_sheet) } else { geom_share };
						if sky_share > 0.0 {
							sky.push((voxel, sky_share));
							if sky_share < 1.0 - 1e-6 {
								sky_cache.push(if sky_uniform { CachedCells::Side(slant_hit.map_or([0.0; CELLS * CELLS], |(cells, _)| cells), sky_sheet) } else { CachedCells::Cells(slant_hit.unwrap().0) });
							}
						}
					}
				}
			}
		}
		Fill::Box if filler.aligned => {
			let (lo, hi) = (filler.center - filler.extent, filler.center + filler.extent);
			let cell = VOXEL / CELLS as f32;
			let overlap = |lo: f32, hi: f32, start: f32| (hi.min(start + cell) - lo.max(start)).clamp(0.0, cell) / cell;
			for y in first[1]..=last[1] {
				let corner_y = min.y + y as f32 * VOXEL;
				let inside = hi.y.min(corner_y + VOXEL) - lo.y.max(corner_y);
				let sheet_layer = filler.sheet.and_then(|s| s.layer(corner_y, sky_top));
				if inside <= 1e-3 && sheet_layer.is_none() {
					continue;
				}
				let sheet_cap = sheet_layer.map_or(0.0, |sh| sh.most);
				let deep = if inside > 1e-3 { filler.deep(inside, hi.y - lo.y) } else { 0.0 };
				let y_off = nz * y;
				for z in first[2]..=last[2] {
					let corner_z = min.z + z as f32 * VOXEL;
					let oz: [f32; CELLS] = if inside > 1e-3 { std::array::from_fn(|k| overlap(lo.z, hi.z, corner_z + k as f32 * cell)) } else { [0.0; CELLS] };
					let oz_any = oz[0] > 0.0 || oz[1] > 0.0 || oz[2] > 0.0 || oz[3] > 0.0;
					if !oz_any && sheet_layer.is_none() {
						continue;
					}
					let oz_full = deep == 1.0 && oz[0] == 1.0 && oz[1] == 1.0 && oz[2] == 1.0 && oz[3] == 1.0;
					let row_off = nx * (z + y_off);
					for x in first[0]..=last[0] {
						let corner_x = min.x + x as f32 * VOXEL;
						let voxel = (x + row_off) as u32;
						let geom_share = if oz_any {
							let ox: [f32; CELLS] = std::array::from_fn(|i| overlap(lo.x, hi.x, corner_x + i as f32 * cell));
							if oz_full && ox[0] == 1.0 && ox[1] == 1.0 && ox[2] == 1.0 && ox[3] == 1.0 {
								1.0
							} else {
								let mut sum = 0.0f32;
								for &zk in &oz {
									if zk == 0.0 {
										continue;
									}
									for &xi in &ox {
										sum += xi * zk * deep;
									}
								}
								sum / (CELLS * CELLS) as f32
							}
						} else {
							0.0
						};
						let sky_sheet = match sheet_layer {
							Some(sh) if !(sheet_cap.is_finite() && geom_share >= sheet_cap) => sh.share(corner_x, corner_z),
							_ => 0.0,
						};
						let sky_uniform = sky_sheet > geom_share;
						let sky_share = if sky_uniform { uniform_share(sky_sheet) } else { geom_share };
						if sky_share > 0.0 {
							sky.push((voxel, sky_share));
						}
					}
				}
			}
		}
		Fill::Box => {
			// Turned non-leaning block (may be a turned upright sheet): hoist `up` and OBB-vs-voxel-AABB reject/accept.
			let up = filler.inverse * Vec3A::Y;
			let abs_inv = filler.inverse.abs();
			let voxel_proj = (abs_inv.x_axis + abs_inv.y_axis + abs_inv.z_axis) * (VOXEL * 0.5);
			let center_max = filler.center.abs().max_element();
			let obb_ok = center_max < 1e5;
			for y in first[1]..=last[1] {
				let corner_y = min.y + y as f32 * VOXEL;
				let sheet_layer = filler.sheet.and_then(|s| s.layer(corner_y, sky_top));
				let sheet_cap = sheet_layer.map_or(0.0, |sh| sh.most);
				let y_off = nz * y;
				for z in first[2]..=last[2] {
					let corner_z = min.z + z as f32 * VOXEL;
					let row_off = nx * (z + y_off);
					for x in first[0]..=last[0] {
						let corner_x = min.x + x as f32 * VOXEL;
						let voxel = (x + row_off) as u32;
						let at = Vec3A::new(corner_x, corner_y, corner_z);
						let (geom_share, box_cells) = if obb_ok && at.abs().max_element() < 1e5 {
							let abs_c = (filler.inverse * (at + Vec3A::splat(VOXEL * 0.5) - filler.center)).abs();
							let margin = (at.abs().max_element().max(center_max) * 1e-4).max(1e-2);
							if (abs_c - filler.half - voxel_proj).max_element() > margin {
								(0.0, None)
							} else if (abs_c + voxel_proj + Vec3A::splat(margin) - filler.half).max_element() < 0.0 {
								(1.0, None)
							} else {
								let c = filler.turned_box_cells(at, up);
								(c.iter().sum::<f32>() / (CELLS * CELLS) as f32, Some(c))
							}
						} else {
							let c = filler.turned_box_cells(at, up);
							(c.iter().sum::<f32>() / (CELLS * CELLS) as f32, Some(c))
						};
						let sky_sheet = match sheet_layer {
							Some(sh) if !(sheet_cap.is_finite() && geom_share >= sheet_cap) => sh.share(corner_x, corner_z),
							_ => 0.0,
						};
						let sky_uniform = sky_sheet > geom_share;
						let sky_share = if sky_uniform { uniform_share(sky_sheet) } else { geom_share };
						if sky_share > 0.0 {
							sky.push((voxel, sky_share));
							if sky_share < 1.0 - 1e-6 {
								sky_cache.push(if sky_uniform { CachedCells::Side(box_cells.unwrap_or([0.0; CELLS * CELLS]), sky_sheet) } else { CachedCells::Cells(box_cells.unwrap()) });
							}
						}
					}
				}
			}
		}
		Fill::Hulls => {
			// (each piece over the voxels it reaches, added up over the box round them all)
			let span: [usize; 3] = std::array::from_fn(|axis| last[axis] + 1 - first[axis]);
			let mut shares = vec![0.0f32; span[0] * span[1] * span[2]];
			for hull in &filler.hulls {
				let (low, high) = hull.reach();
				let (low, high) = ((Vec3::from(low) - min) / VOXEL - 0.5, (Vec3::from(high) - min) / VOXEL - 0.5);
				let from: [usize; 3] = std::array::from_fn(|axis| (low[axis].floor().max(first[axis] as f32) as usize).min(last[axis] + 1));
				let to: [usize; 3] = std::array::from_fn(|axis| if high[axis] < first[axis] as f32 { 0 } else { (high[axis].ceil() as usize).min(last[axis]) + 1 });
				for y in from[1]..to[1] {
					for z in from[2]..to[2] {
						for x in from[0]..to[0] {
							let at = Vec3A::from(min) + Vec3A::new(x as f32, y as f32, z as f32) * VOXEL + Vec3A::splat(VOXEL * 0.5);
							shares[x - first[0] + span[0] * (z - first[2] + span[2] * (y - first[1]))] += hull.share(at);
						}
					}
				}
			}
			for (index, share) in shares.into_iter().enumerate().filter(|&(_, share)| share > 0.0) {
				let (x, rest) = (index % span[0], index / span[0]);
				let (z, y) = (rest % span[2], rest / span[2]);
				sky.push(((x + first[0] + nx * (z + first[2] + nz * (y + first[1]))) as u32, share));
			}
		}
		Fill::Shape(shape) => {
			let layer = |y: usize| {
				let mut layer = Vec::new();
				let y_off = nz * y;
				for z in first[2]..=last[2] {
					let row_off = nx * (z + y_off);
					for x in first[0]..=last[0] {
						let voxel = x + row_off;
						let share = filler.shape_share(shape, corner(voxel, min, dims));
						if share > 0.0 {
							layer.push((voxel as u32, share));
						}
					}
				}
				layer
			};
			// (one part over many voxels is a frame's whole wait: its layers side by side)
			let voxels: usize = (0..3).map(|axis| last[axis] + 1 - first[axis]).product();
			if voxels >= LAYERS_APART {
				sky = (first[1]..last[1] + 1).into_par_iter().map(layer).collect::<Vec<_>>().concat();
			} else {
				for y in first[1]..=last[1] {
					sky.append(&mut layer(y));
				}
			}
		}
	}
	FillerBuild { sky, sky_cache }
}

/// The voxels a filler covers (index x + nx (z + nz y), ascending) and the share of each, a sheet's side at `top` of
/// its share ([`Filler::sheet_share`]).
fn voxels(filler: &Filler, min: Vec3, dims: [usize; 3], top: f32) -> Vec<(u32, f32)> {
	build_filler(filler, min, dims, top).sky
}

/// Several parts covering a voxel in part, combined per cell: what it lets through of the `left` that others covering it whole leave.
fn partial_cover(voxel: usize, left: f32, group: impl Iterator<Item = usize>, fillers: &[Filler], min: Vec3, dims: [usize; 3], top: f32) -> f32 {
	let mut cover = Cover::OPEN;
	for number in group {
		cover.part(&fillers[number], corner(voxel, min, dims), top);
	}
	cover.through(left)
}

/// What the parts sharing a voxel let through so far: of each stud of its cross-section seen from above (their union), and past
/// the upright sheets seen from the side, the share each covers of the voxel's side where that is the more. The voxel passes
/// the less of the two, as a sheet alone does. The scene board's two rooms say so (studio-automation sim-53d9d2c,
/// composite/room-* and lighting-style/room-Future-*: walls half a stud thick up to a roof in the same voxel): counted one on
/// top of the other, a wall's 0.35 over the half the roof leaves open, the lower half of the rooms had 0.8 of the daylight
/// Studio has there.
#[derive(Clone, Copy)]
struct Cover {
	cells: [f32; CELLS * CELLS],
	side: f32,
	/// What the pieces of MeshParts and unions, balls, cylinders and wedges fill of it, added up ([`Filler::added`]): on top of what the others cover seen from above, beside what
	/// they cover of its side (studio-automation ro-issues-1223/dense3 with-blocks: half a voxel of block and 13 of 32 of a MeshPart
	/// take 29 of 32, a quarter and 13 the 0.70 of the block's side).
	hulls: f32,
}

impl Cover {
	const OPEN: Cover = Cover { cells: [1.0; CELLS * CELLS], side: 1.0, hulls: 0.0 };

	#[inline]
	fn add(&mut self, footprint: &[f32; CELLS * CELLS], side: f32, opacity: f32) {
		for (cell, share) in self.cells.iter_mut().zip(footprint) {
			*cell *= 1.0 - (share * opacity).min(1.0);
		}
		self.side *= 1.0 - (side * opacity).min(1.0);
	}

	fn part(&mut self, filler: &Filler, corner: Vec3A, top: f32) {
		if let Some(share) = filler.added(corner) {
			self.hulls += share * filler.opacity;
			return;
		}
		let footprint = filler.footprint(corner);
		self.add(&footprint, filler.side(&footprint, corner, top), filler.opacity);
	}

	/// What the voxel lets through of the `left` that parts covering it whole leave (a half-transparent block and a half-transparent
	/// MeshPart in one voxel take 31 of 32 in a Roblox client: ro-issues-1223/dense3 with-blocks).
	#[inline]
	fn through(&self, left: f32) -> f32 {
		let seen = self.cells.iter().sum::<f32>() / (CELLS * CELLS) as f32;
		if self.hulls > 0.0 { (left * seen - hull_steps(self.hulls)).max(0.0).min(left * self.side) } else { left * seen.min(self.side) }
	}
}

/// Combines a shared partial voxel's fillers using cached cell arrays where available (avoiding
/// recomputing [`Slant::cells`] or [`Filler::sheet_share`]).
#[inline]
fn apply_cached(cover: &mut Cover, opacity: f32, cached: &CachedCells) {
	match cached {
		CachedCells::Side(footprint, side) => cover.add(footprint, *side, opacity),
		CachedCells::Cells(footprint) => cover.add(footprint, 0.0, opacity),
	}
}

fn partial_cover_cached(voxel: usize, left: f32, group: &[(u32, u32, f32, u32)], fillers: &[Filler], builds: &[FillerBuild], (min, dims): (Vec3, [usize; 3]), top: f32) -> f32 {
	let mut cover = Cover::OPEN;
	for &(_, number, _, cache_idx) in group {
		apply_partial_entry(&mut cover, voxel, number as usize, cache_idx, fillers, builds, min, dims, top);
	}
	cover.through(left)
}

/// A kept grid's propagated values and what made them, for a grid of its size built anew ([`full`]).
struct Propagated {
	values: Vec<u8>,
	sun: Option<Vec<u8>>,
	detail: Detail,
	/// Its chunk floors and sides ([`chunk_floors`]): its light holds only for a grid with the same
	floors: ChunkFloors,
}

fn full(fillers: &[Filler], (keys, ranges): (Vec<u8>, Vec<std::ops::Range<usize>>), (min, dims, sky_layers): (Vec3, [usize; 3], usize), keep: bool, sun: Option<Vec3>, earlier: Option<Propagated>) -> GridState {
	let [nx, ny, nz] = dims;
	let top = tune().sheet;
	let builds: Vec<FillerBuild> = if fillers.len() >= 128 {
		fillers.par_iter().with_min_len(64).map(|filler| build_filler(filler, min, dims, top)).collect()
	} else {
		fillers.iter().map(|filler| build_filler(filler, min, dims, top)).collect()
	};
	let transmission = combine_full(fillers, &builds, (min, dims), top);
	let cover = sun.map(|_| SunCover::new(fillers, min, dims));
	// the visibility and the sun's light are the propagation of the transmissions alone: a grid of this size whose
	// transmissions are these, bit for bit, propagated them already (a clip's grid moving with its fillers over open voxels)
	if keep
		&& let Some(Propagated { values, sun: kept_sun, detail, floors }) = earlier
		&& floors == chunk_floors(min, dims, sky_layers)
		&& detail.sun_from == sun
		&& cover.as_ref().is_none_or(|cover| kept_sun.is_some() && detail.sun.as_ref().is_some_and(|kept| kept.cover.sides == cover.sides))
		&& same_bits(&detail.transmission, &transmission)
	{
		let filled: Vec<Vec<(u32, f32)>> = builds.into_iter().map(|b| b.sky).collect();
		let sun_detail = detail.sun.zip(cover).map(|(kept, cover)| SunDetail { cover, ..kept });
		let detail = Detail { keys, ranges, filled, transmission, entering: detail.entering, sun_from: sun, sun: sun_detail };
		return GridState { origin: min, dims, sky_layers, sun_apart: false, values, sun: kept_sun, change: Change::NONE, fillers: fillers.len(), detail: Some(detail) };
	}
	let mut entering = keep.then(|| vec![0u8; nx * ny * nz]);
	let values = propagate(&transmission, dims, &chunk_floors(min, dims, sky_layers), entering.as_deref_mut());
	let (sun_values, sun_detail) = sun.zip(cover).map_or((None, None), |(sun, cover)| {
		let (values, detail) = sun_anew(cover, dims, sun, keep);
		(Some(values), detail)
	});
	let filled = keep.then(|| builds.into_iter().map(|build| build.sky).collect());
	let detail = filled.zip(entering).map(|(filled, entering)| Detail { keys, ranges, filled, transmission, entering, sun_from: sun, sun: sun_detail });
	GridState { origin: min, dims, sky_layers, sun_apart: false, values, sun: sun_values, change: Change::Anew, fillers: fillers.len(), detail }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn apply_partial_entry(cover: &mut Cover, voxel: usize, number: usize, cache_idx: u32, fillers: &[Filler], builds: &[FillerBuild], min: Vec3, dims: [usize; 3], top: f32) {
	let filler = &fillers[number];
	if cache_idx != u32::MAX {
		apply_cached(cover, filler.opacity, &builds[number].sky_cache[cache_idx as usize]);
	} else {
		cover.part(filler, corner(voxel, min, dims), top);
	}
}

/// Grids up to this many voxels combine partial voxels directly in O(N) without sorting.
const DIRECT_COMBINE_MAX: usize = 524_288;

/// Combines all fillers into the sky's transmissions.
#[doc(hidden)]
pub fn combine_full(fillers: &[Filler], builds: &[FillerBuild], (min, dims): (Vec3, [usize; 3]), sky_top: f32) -> Vec<f32> {
	let [nx, ny, nz] = dims;
	let count = nx * ny * nz;
	let mut transmission = vec![1.0f32; count];
	if count <= DIRECT_COMBINE_MAX {
		// Direct O(N) accumulation in ascending filler order (bit-identical to sorting by `(voxel, number)`).
		const MULTI_BIT: u32 = 0x8000_0000;
		let mut slot = vec![u32::MAX; count];
		let mut singles: Vec<(u32, u32, f32, u32)> = Vec::new();
		let mut multis: Vec<(u32, Cover)> = Vec::new();
		for (number, build) in builds.iter().enumerate() {
			let filler = &fillers[number];
			let has_cache = !build.sky_cache.is_empty();
			let mut cache_cursor = 0u32;
			for &(voxel, share) in &build.sky {
				let is_full = filler.closes(share);
				let cache_idx = if !is_full && has_cache {
					let c = cache_cursor;
					cache_cursor += 1;
					c
				} else {
					u32::MAX
				};
				let v = voxel as usize;
				if is_full {
					transmission[v] *= 1.0 - filler.opacity;
				} else {
					let s = slot[v];
					if s == u32::MAX {
						slot[v] = singles.len() as u32;
						singles.push((voxel, number as u32, share, cache_idx));
					} else if s < MULTI_BIT {
						let (_, n0, _, c0) = singles[s as usize];
						singles[s as usize].0 = u32::MAX;
						let mut cover = Cover::OPEN;
						apply_partial_entry(&mut cover, v, n0 as usize, c0, fillers, builds, min, dims, sky_top);
						apply_partial_entry(&mut cover, v, number, cache_idx, fillers, builds, min, dims, sky_top);
						slot[v] = MULTI_BIT | (multis.len() as u32);
						multis.push((voxel, cover));
					} else {
						apply_partial_entry(&mut multis[(s & !MULTI_BIT) as usize].1, v, number, cache_idx, fillers, builds, min, dims, sky_top);
					}
				}
			}
		}
		for &(voxel, number, share, _) in &singles {
			if voxel != u32::MAX {
				transmission[voxel as usize] = fillers[number as usize].alone(share, transmission[voxel as usize]);
			}
		}
		for (voxel, cover) in &multis {
			transmission[*voxel as usize] = cover.through(transmission[*voxel as usize]);
		}
		return transmission;
	}
	let mut partial: Vec<(u32, u32, f32, u32)> = Vec::new();
	for (number, build) in builds.iter().enumerate() {
		let filler = &fillers[number];
		let has_cache = !build.sky_cache.is_empty();
		let mut cache_cursor = 0u32;
		for &(voxel, share) in &build.sky {
			let is_full = filler.closes(share);
			let cache_idx = if !is_full && has_cache {
				let c = cache_cursor;
				cache_cursor += 1;
				c
			} else {
				u32::MAX
			};
			if is_full {
				transmission[voxel as usize] *= 1.0 - filler.opacity;
			} else {
				partial.push((voxel, number as u32, share, cache_idx));
			}
		}
	}
	if partial.len() >= 4096 {
		partial.par_sort_unstable_by_key(|&(voxel, number, _, _)| (voxel, number));
	} else {
		partial.sort_unstable_by_key(|&(voxel, number, _, _)| (voxel, number));
	}
	// Collect multi-filler partial groups so large batches can run in parallel across cores.
	let mut multi: Vec<(usize, usize)> = Vec::new();
	let mut start = 0usize;
	while start < partial.len() {
		let voxel = partial[start].0;
		let mut end = start + 1;
		while end < partial.len() && partial[end].0 == voxel {
			end += 1;
		}
		if end - start == 1 {
			let (_, number, share, _) = partial[start];
			transmission[voxel as usize] = fillers[number as usize].alone(share, transmission[voxel as usize]);
		} else {
			multi.push((start, end));
		}
		start = end;
	}
	if multi.len() >= 512 {
		let factors: Vec<(usize, f32)> = multi
			.par_iter()
			.with_min_len(128)
			.map(|&(s, e)| {
				let group = &partial[s..e];
				let voxel = group[0].0 as usize;
				(voxel, partial_cover_cached(voxel, transmission[voxel], group, fillers, builds, (min, dims), sky_top))
			})
			.collect();
		for (voxel, through) in factors {
			transmission[voxel] = through;
		}
	} else {
		for (s, e) in multi {
			let group = &partial[s..e];
			let voxel = group[0].0 as usize;
			transmission[voxel] = partial_cover_cached(voxel, transmission[voxel], group, fillers, builds, (min, dims), sky_top);
		}
	}
	transmission
}

/// What a part covers of a voxel for the sun, seen along X, Y and Z: the share of the voxel's side, in whole 255ths.
#[doc(hidden)]
pub type Sides = [u8; 3];

/// What covers the grid's voxels for the sun.
///
/// The sky's light falls, and takes what a part covers of a voxel as one number; the sun's takes what it covers **towards the sun**.
/// Along each axis a part counts by the share of the voxel's side it covers, times how much of its depth along that axis lies in the
/// voxel, times 1 - Transparency, in whole 255ths (a box as the older lamps' voxels see it: [`LocalFiller`]); the parts in a voxel add up,
/// each axis to 255 at most. The voxel then takes each axis's cover times the sun's component along it off the light, whichever side
/// that passes on through ([`SunCover::through`]).
///
/// Measured with our own automation tool (studio-automation ro-surf-1223/suncover, Roblox 0.751, LightingStyle Soft without
/// PrioritizeLightingQuality): 45 pieces in a voxel each, 16 studs over a floor, whose light gives each voxel's. Under a sun overhead a wall
/// half a stud thick takes 31 of 255 whether it is 1, 2, 3 or 4 studs tall, half a roof 127, the two together 157, two half roofs one over
/// the other everything, a room's corner 93. Under two slanted suns the roof's edge with a wall under it, crossed walls, walls side by side
/// or across a voxel's border, windows, blocks. The floor under all 45 within 1.6, 2.1 and 3.1 of 255 (rms) under the three suns, where
/// one share per voxel (a sheet's whole side) was 14, 21 and 105 off; without a number fitted. On 72 walls and plates it was not made with
/// (ro-issues-1223/parts, two times of day) 1.9 levels, from 2.6 (rms), and on MeshParts and blocks under a slanted sun
/// (ro-issues-1223/unions3 sun-far) 1.0 to 5.9, from 1.9 to 13.1.
#[doc(hidden)]
pub struct SunCover {
	/// Each filler's voxels, ascending ([`sun_voxels`]).
	#[doc(hidden)]
	pub filled: Vec<Vec<(u32, Sides)>>,
	/// Each voxel's covers by all of them together.
	#[doc(hidden)]
	pub sides: Vec<Sides>,
}

/// `sides` with one part's more.
#[inline]
fn covered(sides: Sides, more: Sides) -> Sides {
	std::array::from_fn(|axis| sides[axis].saturating_add(more[axis]))
}

impl SunCover {
	#[doc(hidden)]
	pub fn new(fillers: &[Filler], min: Vec3, dims: [usize; 3]) -> Self {
		let filled: Vec<Vec<(u32, Sides)>> = fillers.par_iter().with_min_len(64).map(|filler| sun_voxels(filler, min, dims)).collect();
		let mut sides = vec![[0u8; 3]; dims.iter().product()];
		for &(voxel, more) in filled.iter().flatten() {
			let sides = &mut sides[voxel as usize];
			*sides = covered(*sides, more);
		}
		SunCover { filled, sides }
	}

	/// What a voxel covered by some [`Sides`] lets through of the light of `sun`: 1 less each axis's cover times the sun's component
	/// along it, each product cut to a whole 255th.
	#[doc(hidden)]
	pub fn through(sun: Vec3) -> impl Fn(Sides) -> f32 {
		let takes = sun.abs().to_array().map(|part| -> [u16; 256] { std::array::from_fn(|side| (part * side as f32 + 1e-3) as u16) });
		move |sides| {
			let taken: u16 = takes.iter().zip(sides).map(|(takes, side)| takes[usize::from(side)]).sum();
			1.0 - f32::from(taken.min(255)) / 255.0
		}
	}

	/// The covers again after the `changed` fillers changed, `gone` the voxels that fillers no longer there covered: the voxels whose
	/// covers differ.
	fn update(&mut self, fillers: &[Filler], changed: &[usize], gone: Vec<u32>, (min, dims): (Vec3, [usize; 3]), live: bool) -> Vec<u32> {
		let build = |&number: &usize| sun_voxels(&fillers[number], min, dims);
		let fresh: Vec<Vec<(u32, Sides)>> = if live && changed.len() <= SERIAL_EDITS { changed.iter().map(build).collect() } else { changed.par_iter().map(build).collect() };
		let mut voxels = gone;
		for (&number, fresh) in changed.iter().zip(fresh) {
			let old = std::mem::replace(&mut self.filled[number], fresh);
			voxels.extend(old.iter().chain(&self.filled[number]).map(|&(voxel, _)| voxel));
		}
		voxels.sort_unstable();
		voxels.dedup();
		let filled = &self.filled;
		let together = |voxel: u32, near: &[u32]| {
			near.iter().fold([0u8; 3], |sides, &number| {
				let voxels = &filled[number as usize];
				voxels.binary_search_by_key(&voxel, |&(voxel, _)| voxel).map_or(sides, |at| covered(sides, voxels[at].1))
			})
		};
		let fresh: Vec<Sides> = if voxels.len() < 64 {
			let all: Vec<u32> = (0..fillers.len() as u32).collect();
			if live && fillers.len() <= SERIAL_FILLERS {
				voxels.iter().map(|&voxel| together(voxel, &all)).collect()
			} else {
				voxels.par_iter().map(|&voxel| together(voxel, &all)).collect()
			}
		} else {
			let blocks = Blocks::new(fillers, filled, min, dims);
			voxels.par_iter().map(|&voxel| together(voxel, blocks.near(voxel))).collect()
		};
		let mut fresh = fresh.into_iter();
		voxels.retain(|&voxel| {
			let (old, fresh) = (&mut self.sides[voxel as usize], fresh.next().unwrap());
			std::mem::replace(old, fresh) != fresh
		});
		voxels
	}

	fn bytes(&self) -> usize {
		self.sides.len() * 3 + self.filled.iter().map(|voxels| voxels.len() * 8 + 24).sum::<usize>()
	}
}

/// The voxels a filler covers for the sun, ascending, and what it covers of each ([`SunCover`]). A box as the older lamps' voxels see it
/// ([`LocalFiller::box_share`]); a ball, cylinder or wedge by the area it shows along each axis times how deep the voxel lies in it, as the
/// sky's takes that from above ([`Filler::shape_seen`]; not told apart from its sky's share by the one ball recorded under the sun); the
/// pieces of a collision shape by their share of the voxel along every axis.
fn sun_voxels(filler: &Filler, min: Vec3, dims: [usize; 3]) -> Vec<(u32, Sides)> {
	// (a share that is a whole 255th but for its sum's rounding is that one)
	let whole = |share: f32| (share * filler.opacity * 255.0 + 0.01) as u8;
	if matches!(filler.fill, Fill::Hulls) {
		let sides = |(voxel, share): (u32, f32)| (voxel, [(hull_steps(share * filler.opacity) * 255.0 + 0.01) as u8; 3]);
		return voxels(filler, min, dims, SHEET).into_iter().map(sides).filter(|&(_, sides)| sides != [0; 3]).collect();
	}
	let Some((first, last)) = reach(filler, min, dims) else {
		return Vec::new();
	};
	let boxed = matches!(filler.fill, Fill::Box).then(|| LocalFiller::new(filler.clone(), None, 0));
	let [nx, _, nz] = dims;
	let layer = |y: usize| {
		let mut layer = Vec::new();
		for z in first[2]..=last[2] {
			for x in first[0]..=last[0] {
				let voxel = x + nx * (z + nz * y);
				let at = corner(voxel, min, dims);
				let share = match (&boxed, filler.fill) {
					(Some(boxed), _) => boxed.box_share(at).unwrap_or_default(),
					(None, Fill::Shape(shape)) => std::array::from_fn(|axis| filler.shape_seen(shape, at, axis, 0.0)),
					(None, Fill::Box | Fill::Hulls) => unreachable!(),
				};
				let sides = share.map(whole);
				if sides != [0; 3] {
					layer.push((voxel as u32, sides));
				}
			}
		}
		layer
	};
	// (one part over many voxels is a frame's whole wait: its layers side by side)
	let voxels: usize = (0..3).map(|axis| last[axis] + 1 - first[axis]).product();
	if voxels >= LAYERS_APART {
		(first[1]..last[1] + 1).into_par_iter().map(layer).collect::<Vec<_>>().concat()
	} else {
		(first[1]..=last[1]).flat_map(layer).collect()
	}
}

/// The sun's light through the grid built anew ([`propagate_sun`]) and, with `keep`, what propagates it again
/// only where it changes ([`SunDetail`]).
fn sun_anew(cover: SunCover, dims: [usize; 3], sun: Vec3, keep: bool) -> (Vec<u8>, Option<SunDetail>) {
	let through = SunCover::through(sun);
	let transmission: Vec<f32> = cover.sides.iter().map(|&sides| through(sides)).collect();
	let mut light = keep.then(|| vec![0.0f32; transmission.len()]);
	let values = propagate_sun(&transmission, dims, sun, light.as_deref_mut());
	(values, light.map(|light| SunDetail { light, transmission, cover }))
}

/// The transmission [`full`] gives one voxel: the parts covering all of it in their order, then
/// those covering some of it together. `near` names the fillers that can cover it, ascending ([`Blocks::near`]).
fn voxel_transmission(voxel: u32, near: &[u32], fillers: &[Filler], filled: &[Vec<(u32, f32)>], min: Vec3, dims: [usize; 3], top: f32) -> f32 {
	let mut transmission = 1.0f32;
	let mut partial: Vec<(usize, f32)> = Vec::new();
	for number in near.iter().map(|number| *number as usize) {
		let voxels = &filled[number];
		let (Some(first), Some(last)) = (voxels.first(), voxels.last()) else {
			continue;
		};
		if voxel < first.0 || voxel > last.0 {
			continue;
		}
		if let Ok(at) = voxels.binary_search_by_key(&voxel, |&(voxel, _)| voxel) {
			let share = voxels[at].1;
			if fillers[number].closes(share) {
				transmission *= 1.0 - fillers[number].opacity;
			} else {
				partial.push((number, share));
			}
		}
	}
	match partial.as_slice() {
		[] => {}
		[(number, share)] => transmission = fillers[*number].alone(*share, transmission),
		group => transmission = partial_cover(voxel as usize, transmission, group.iter().map(|&(number, _)| number), fillers, min, dims, top),
	}
	transmission
}

/// Whether two grids' transmissions are the same, bit for bit.
fn same_bits(a: &[f32], b: &[f32]) -> bool {
	a.len() == b.len() && a.par_chunks(1 << 16).zip(b.par_chunks(1 << 16)).all(|(a, b)| bytemuck::cast_slice::<f32, u32>(a) == bytemuck::cast_slice::<f32, u32>(b))
}

/// A rectangle of voxel columns, x0..x1 by z0..z1.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Columns {
	x0: usize,
	x1: usize,
	z0: usize,
	z1: usize,
}

impl Columns {
	fn add(columns: &mut Option<Columns>, x: usize, z: usize) {
		*columns = Some(match *columns {
			Some(c) => Columns { x0: c.x0.min(x), x1: c.x1.max(x + 1), z0: c.z0.min(z), z1: c.z1.max(z + 1) },
			None => Columns { x0: x, x1: x + 1, z0: z, z1: z + 1 },
		});
	}

	fn union(a: Option<Columns>, b: Option<Columns>) -> Option<Columns> {
		match (a, b) {
			(Some(a), Some(b)) => Some(Columns { x0: a.x0.min(b.x0), x1: a.x1.max(b.x1), z0: a.z0.min(b.z0), z1: a.z1.max(b.z1) }),
			(a, None) => a,
			(None, b) => b,
		}
	}

	/// One column wider on every side, within the grid.
	fn grown(self, nx: usize, nz: usize) -> Columns {
		Columns { x0: self.x0.saturating_sub(1), x1: (self.x1 + 1).min(nx), z0: self.z0.saturating_sub(1), z1: (self.z1 + 1).min(nz) }
	}
}

fn sparse_sky_enabled() -> bool {
	static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ENABLED.get_or_init(|| std::env::var("R_OBJECT_SPARSE_SKY").as_deref() != Ok("0"))
}

/// One bit per column, one row per Z. A bit covers the column and its two X neighbours
/// in the layer below. The three neighbouring rows are combined when reading the bits.
struct SkyRows {
	words: Vec<u64>,
	stride: usize,
}

impl SkyRows {
	fn new(nx: usize, nz: usize) -> Self {
		let stride = nx.div_ceil(64);
		Self { words: vec![0; stride * (nz + 2)], stride }
	}

	fn mark(&mut self, x: usize, z: usize) {
		let word = (z + 1) * self.stride + x / 64;
		let bit = 1u64 << (x % 64);
		self.words[word] |= bit | (bit << 1) | (bit >> 1);
		if bit == 1 && x != 0 {
			self.words[word - 1] |= 1 << 63;
		}
		if bit == 1 << 63 && x / 64 + 1 < self.stride {
			self.words[word + 1] |= 1;
		}
	}

	fn below(&self, z: usize, word: usize) -> u64 {
		let i = z * self.stride + word;
		self.words[i] | self.words[i + self.stride] | self.words[i + 2 * self.stride]
	}
}

/// The sorted voxels in `through` changed transmission. Follow the light down only as far
/// as it changes. An equal stored visibility alone cannot stop it: several steps of light share one.
#[doc(hidden)]
pub fn update_sky(through: &[u32], entering: &mut [u8], transmission: &[f32], values: &mut [u8], dims: [usize; 3], floors: &ChunkFloors, change: &mut Changes<'_>) -> usize {
	if through.is_empty() {
		return 0;
	}
	let [nx, ny, nz] = dims;
	let plane = nx * nz;
	let stored = visibilities();
	let mut above_rows = SkyRows::new(nx, nz);
	let mut next = SkyRows::new(nx, nz);
	let mut pending = through.iter().rev().map(|&v| v as usize).skip_while(|&v| v >= floors.sky_layers * plane).peekable();
	let mut visited = 0;
	let mut spread = false;
	for y in (0..floors.sky_layers.saturating_sub(1)).rev() {
		let base = (y + 1) * plane;
		while let Some(index) = pending.next_if(|&v| v >= base) {
			above_rows.mark(index % nx, (index - base) / nx);
			spread = true;
		}
		if !spread {
			if pending.peek().is_none() {
				break;
			}
			continue;
		}
		let (lower, upper) = entering.split_at_mut(base);
		let here = &mut lower[base - plane..];
		let above = &upper[..plane];
		let layer = &transmission[base..base + plane];
		let on_floor = floors.layers[y + 1];
		spread = false;
		next.words.fill(0);
		for z in 0..nz {
			for word in 0..above_rows.stride {
				let mut bits = above_rows.below(z, word);
				while bits != 0 {
					let x = 64 * word + bits.trailing_zeros() as usize;
					bits &= bits - 1;
					if x >= nx {
						break;
					}
					visited += 1;
					let light = entering_from(above, layer, x, z, [nx, nz], floors, on_floor);
					let old = &mut here[x + nx * z];
					if *old == light {
						continue;
					}
					*old = light;
					next.mark(x, z);
					spread = true;
					let value = stored[usize::from(light)];
					let at = &mut values[x + nx * (y + ny * z)];
					if *at != value {
						*at = value;
						change.add(x, y, z);
					}
				}
			}
		}
		std::mem::swap(&mut above_rows, &mut next);
	}
	visited
}

#[doc(hidden)]
pub fn update_sky_rectangle(through: &[u32], entering: &mut [u8], transmission: &[f32], values: &mut [u8], dims: [usize; 3], floors: &ChunkFloors, change: &mut Changes<'_>) {
	let [nx, ny, nz] = dims;
	let stored = visibilities();
	let mut columns = vec![None; ny];
	for &voxel in through {
		let (x, rest) = (voxel as usize % nx, voxel as usize / nx);
		Columns::add(&mut columns[rest / nz], x, rest % nz);
	}
	// a layer's light reads the layer above's: from the highest changed layer down
	let mut reached: Option<Columns> = None;
	for y in (0..floors.sky_layers.saturating_sub(1)).rev() {
		reached = Columns::union(reached, columns[y + 1]).map(|columns| columns.grown(nx, nz));
		let Some(region) = reached else {
			continue;
		};
		let (lower, upper) = entering.split_at_mut(nx * nz * (y + 1));
		let here = &mut lower[nx * nz * y..];
		let above = &upper[..nx * nz];
		let layer = &transmission[nx * nz * (y + 1)..nx * nz * (y + 2)];
		let on_floor = floors.layers[y + 1];
		for z in region.z0..region.z1 {
			for x in region.x0..region.x1 {
				let light = entering_from(above, layer, x, z, [nx, nz], floors, on_floor);
				here[x + nx * z] = light;
				let value = stored[usize::from(light)];
				let at = &mut values[x + nx * (y + ny * z)];
				if *at != value {
					*at = value;
					change.add(x, y, z);
				}
			}
		}
	}
}

// Tiny edits cost more to dispatch to worker threads than to combine in place.
const SERIAL_EDITS: usize = 8;
const SERIAL_FILLERS: usize = 128;

/// How many grids came from a kept one ([`update`]), in a test's process
#[doc(hidden)]
pub static UPDATES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// [`full`]'s grid from a kept one with the same bounds: the voxels
/// the changed fillers covered or cover now get their transmission again ([`voxel_transmission`]),
/// and where one changed, the light below it is propagated again over the columns it can reach (a
/// voxel's light reads the 3 x 3 columns above it: one more column on each side per layer down), and
/// the sun's light where it can change ([`propagate_sun_again`]): under the same sun with no transmission
/// changed it is the kept one. Outside live clips a change covering more than a layer returns
/// `None` so the caller can rebuild.
#[allow(clippy::too_many_arguments)]
fn update(fillers: &[Filler], (keys, ranges): (&[u8], &[std::ops::Range<usize>]), (min, dims, sky_layers): (Vec3, [usize; 3], usize), (mut values, kept_sun): (Vec<u8>, Option<Vec<u8>>), mut detail: Detail, keep: bool, sun: Option<Vec3>, patches: Option<&mut Patches>) -> Option<GridState> {
	let [nx, _, nz] = dims;
	let live = patches.is_some();
	let mut affected = Vec::new();
	// (the sun's voxels of fillers no longer there)
	let mut gone = Vec::new();
	if ranges.len() != detail.ranges.len() {
		// Align the common suffix after an insertion or deletion. Removed
		// coverage must be revisited even when no new part replaces it.
		let common = ranges.len().min(detail.ranges.len());
		let prefix = (0..common).take_while(|&i| keys[ranges[i].clone()] == detail.keys[detail.ranges[i].clone()]).count();
		let suffix = ranges.iter().rev().zip(detail.ranges.iter().rev()).take(common - prefix)
			.take_while(|(a, b)| keys[(*a).clone()] == detail.keys[(*b).clone()]).count();
		let old = prefix..detail.ranges.len() - suffix;
		let inserted = ranges.len() - prefix - suffix;
		for list in detail.filled.splice(old.clone(), std::iter::repeat_with(Vec::new).take(inserted)) {
			affected.extend(list.into_iter().map(|(voxel, _)| voxel));
		}
		if let Some(sun) = detail.sun.as_mut() {
			for list in sun.cover.filled.splice(old.clone(), std::iter::repeat_with(Vec::new).take(inserted)) {
				gone.extend(list.into_iter().map(|(voxel, _)| voxel));
			}
		}
		detail.ranges.splice(old, std::iter::repeat_n(0..0, inserted));
	}
	let changed: Vec<usize> = (0..fillers.len()).filter(|&number| keys[ranges[number].clone()] != detail.keys[detail.ranges[number].clone()]).collect();
	let top = tune().sheet;
	let build = |&number: &usize| voxels(&fillers[number], min, dims, top);
	let fresh: Vec<Vec<(u32, f32)>> = if live && changed.len() <= SERIAL_EDITS {
		changed.iter().map(build).collect()
	} else {
		changed.par_iter().map(build).collect()
	};
	let covered: usize = changed.iter().zip(&fresh).map(|(&number, voxels)| detail.filled[number].len() + voxels.len()).sum();
	if !live && covered > nx * nz {
		return None;
	}
	affected.extend(changed.iter().zip(&fresh).flat_map(|(&number, voxels)| detail.filled[number].iter().chain(voxels).map(|&(voxel, _)| voxel)));
	affected.sort_unstable();
	affected.dedup();
	for (&number, voxels) in changed.iter().zip(fresh) {
		detail.filled[number] = voxels;
	}
	let transmissions: Vec<f32> = if affected.len() < 64 {
		let all: Vec<u32> = (0..fillers.len() as u32).collect();
		let combine = |&voxel: &u32| voxel_transmission(voxel, &all, fillers, &detail.filled, min, dims, top);
		if live && fillers.len() <= SERIAL_FILLERS {
			affected.iter().map(combine).collect()
		} else {
			affected.par_iter().map(combine).collect()
		}
	} else {
		let blocks = Blocks::new(fillers, &detail.filled, min, dims);
		affected.par_iter().map(|&voxel| voxel_transmission(voxel, blocks.near(voxel), fillers, &detail.filled, min, dims, top)).collect()
	};
	if crate::testing::on() {
		UPDATES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
	}
	// the voxels whose transmission changed
	let mut through: Vec<u32> = Vec::new();
	for (&voxel, transmission) in affected.iter().zip(transmissions) {
		let old = &mut detail.transmission[voxel as usize];
		if old.to_bits() != transmission.to_bits() {
			*old = transmission;
			through.push(voxel);
		}
	}
	let mut change = Changes { overall: Change::NONE, patches };
	let floors = chunk_floors(min, dims, sky_layers);
	if sparse_sky_enabled() {
		update_sky(&through, &mut detail.entering, &detail.transmission, &mut values, dims, &floors, &mut change);
	} else {
		update_sky_rectangle(&through, &mut detail.entering, &detail.transmission, &mut values, dims, &floors, &mut change);
	}
	if keep {
		detail.keys = keys.to_vec();
		detail.ranges = ranges.to_vec();
	}
	// the sun's light: the kept one where nothing it passes through changed under the same sun, else propagated again
	// where it can change, else anew
	let kept_sun = kept_sun.filter(|_| sun.is_none() || detail.sun_from == sun);
	let (sun_values, sun_detail) = match (sun, kept_sun, detail.sun.take()) {
		(None, kept, _) => {
			if kept.is_some() {
				change.whole(dims);
			}
			(None, None)
		}
		(Some(sun), Some(mut values), Some(mut kept)) => {
			let through = SunCover::through(sun);
			let mut moved = kept.cover.update(fillers, &changed, gone, (min, dims), live);
			moved.retain(|&voxel| {
				let (old, fresh) = (&mut kept.transmission[voxel as usize], through(kept.cover.sides[voxel as usize]));
				std::mem::replace(old, fresh).to_bits() != fresh.to_bits()
			});
			if !moved.is_empty() {
				propagate_sun_again(&kept.transmission, &moved, &mut kept.light, &mut values, dims, sun, &mut change);
			}
			(Some(values), Some(kept))
		}
		// (what propagates it again let go of ([`GridState::forget_sun`]), and nothing moved)
		(Some(_), Some(values), None) if affected.is_empty() && changed.is_empty() => (Some(values), None),
		(Some(sun), _, kept) => {
			let cover = kept.map_or_else(
				|| SunCover::new(fillers, min, dims),
				|SunDetail { mut cover, .. }| {
					cover.update(fillers, &changed, gone, (min, dims), live);
					cover
				},
			);
			change.whole(dims);
			let (values, detail) = sun_anew(cover, dims, sun, keep);
			(Some(values), detail)
		}
	};
	detail.sun_from = sun;
	detail.sun = sun_detail;
	Some(GridState { origin: min, dims, sky_layers, sun_apart: false, values, sun: sun_values, change: change.overall, fillers: fillers.len(), detail: keep.then_some(detail) })
}

/// The height of a Roblox client's grid chunks (studs): their floors are the world heights that are a multiple of it
/// ([`ChunkFloors`]).
const CHUNK_HEIGHT: f32 = 64.0;
/// The width of a Roblox client's grid chunks along X and Z (studs): their sides are the multiples of it.
const CHUNK_WIDTH: f32 = 128.0;

/// Where a grid's chunk floors and chunk sides fall. A Roblox client propagates the sky's light chunk by chunk: the layer
/// just under a chunk's floor takes the light from the layer over the floor, but a neighbour there across one of the
/// chunk's sides (X or Z a multiple of [`CHUNK_WIDTH`]) it reads at its own column along that axis, as if the chunk's
/// edge went on. So beside a wall standing on a chunk side (z = 0 between the wall and the air before it) the air under
/// the floor reads its own lit column where the wall is, and is more open, while a roof standing on the floor still
/// closes the layer under it (its own column is the roof too). The client's frames (0.747, quality 21; the scene board's
/// probes of its `banding` wall, 80 x 40 x 1 studs, its front face 2.5 studs short of z = 0): just below y = 0, 64 and
/// -64 the wall reads more of the sky than its twin raised clear of the floor (by night under exposure +3 darker, by
/// 1.2-6.2 of 255 in red just below the floor, about half that further down; by day and at dusk brighter, 1-3 of 255),
/// a 4-stud-thick wall alike; nothing at y = 32; a 40-stud roof on the floor leaves the floor under it as its twin's; and
/// the scene board's `edges` walls, 120 x 70 studs across y = 0 but 30 studs from z = 0, show no band.
/// On every other layer a neighbour across one side gives its own light, and the one across two at once, over a corner where
/// four chunks meet, the mean of the two beside it ([`entering_at`]): one open voxel at such a corner lights seven of
/// the eight round it a layer down, and not the one over the corner (the_sky_goes_round_a_chunk_corner_as_recorded).
#[derive(Clone, PartialEq, Debug)]
#[doc(hidden)]
pub struct ChunkFloors {
	/// Per layer: whether it stands on a chunk floor (the light leaving it crosses the floor)
	#[doc(hidden)]
	pub layers: Vec<bool>,
	/// Per column along X and along Z: the index of its chunk, counted from the first column's (so a grid moved by whole
	/// chunks has the same)
	#[doc(hidden)]
	pub x: Vec<i64>,
	#[doc(hidden)]
	pub z: Vec<i64>,
	/// [`Place::sky_layers`]: the layers from here up let the sky's light through whatever fills them
	#[doc(hidden)]
	pub sky_layers: usize,
}

impl ChunkFloors {
	/// None, for every layer
	#[doc(hidden)]
	pub fn none(ny: usize) -> ChunkFloors {
		ChunkFloors { layers: vec![false; ny], x: Vec::new(), z: Vec::new(), sky_layers: ny }
	}
}

/// The chunk floors and sides of a grid whose minimum corner is `min`, `dims` voxels.
#[doc(hidden)]
pub fn chunk_floors(min: Vec3, [nx, ny, nz]: [usize; 3], sky_layers: usize) -> ChunkFloors {
	let (height, width) = (tune().chunk, tune().chunk_width);
	if height.is_nan() || height <= 0.0 || width.is_nan() || width <= 0.0 {
		return ChunkFloors { sky_layers, ..ChunkFloors::none(ny) };
	}
	let index = |from: f32, n: usize| {
		let first = (from / width).floor() as i64;
		(0..n).map(|i| ((from + i as f32 * VOXEL) / width).floor() as i64 - first).collect()
	};
	ChunkFloors {
		layers: (0..ny).map(|layer| ((min.y + layer as f32 * VOXEL) / height).fract() == 0.0).collect(),
		x: index(min.x, nx),
		z: index(min.z, nz),
		sky_layers,
	}
}

/// What leaves a voxel of the sky's light `entering` it: what the parts in it cover (1 less its transmission, `through`) comes
/// off as a fixed amount of the open sky's light, whatever enters. So two roofs that let half of the light by each, one under
/// the other, let none by.
///
/// Roblox Studio (studio-automation, 2026-12-20, OutdoorAmbient alone): the floor under roofs 64 x 64 in two layers, under the
/// middle and 8, 4, 2 and 0 studs in from the edge, as the stored visibility: two of Transparency 0.5 0.016, 0.137, 0.531,
/// 0.792 and 0.896 (a fixed amount 0, 0.127, 0.539, 0.824 and 0.904; a share of what enters 0.682, 0.710, 0.833, 0.929 and
/// 0.961); two of slats over half of every voxel 0.047, 0.164, 0.547, 0.801 and 0.901; one across a grid line, 0.8 and 0.2 of
/// two layers, 0, 0.059, 0.460, 0.797 and 0.903. (Studio keeps the covers in bytes, rounded down: 127 and 127 of 255 leave the
/// 0.016, two slats of 63 a voxel the 0.047.) The walls of rooms say the same ([`Filler::sheet_share`]).
#[inline(always)]
#[doc(hidden)]
pub fn pass(entering: u8, through: f32) -> u8 {
	// (a share that is a whole step but for the float's last bit keeps that step)
	entering.saturating_sub(((1.0 - through) * 255.0 + 1e-3) as u8)
}

/// The sky's light entering a voxel nothing covers.
#[doc(hidden)]
pub const OPEN: u8 = 255;

/// The mean of two voxels' light, a half rounded up.
#[inline(always)]
fn mean_of_two(a: u8, b: u8) -> u8 {
	((u16::from(a) + u16::from(b) + 1) >> 1) as u8
}

/// The light entering a voxel from its eight neighbours one layer up, those of the column before along X first and within a
/// column by Z: their mean as the client takes it, in whole steps of 1/255, a half rounded up each time ([`mean_of_two`]):
/// the corners in pairs along X and those pairs' mean, the sides in pairs round the corner and those pairs' mean, then both.
///
/// So the light far down a high wall stops falling: a wall 300 studs high and 400 wide in the open reads 0.749 of the sky 110
/// studs below its middle and 0.840 20 above it (studio-automation sim-84ee404, Studio 0.751, once the light has settled), by this
/// mean 0.753 and 0.841, and by the exact one 0.678 and 0.820: 0.003 rms off over the wall for 0.039. And it is as light on each of
/// its four sides, which neighbour with neighbour in the order they come in is not: on pillars 40 and 64 studs wide and 400 high,
/// seen from +Z and from +X, this pairing is the closest on all four (1.13 of 255 rms, that one 1.30 and up to 1.4 off at the foot).
#[inline(always)]
#[doc(hidden)]
pub fn mean_of_eight([a, b, c, d, e, f, g, h]: [u8; 8]) -> u8 {
	let four = |a, b, c, d| mean_of_two(mean_of_two(a, b), mean_of_two(c, d));
	mean_of_two(four(a, f, c, h), four(b, d, e, g))
}

/// The light entering the voxel at column (x, z) of a layer from the one above it, whose voxels pass on `passed` (by column,
/// [`OPEN`] outside the grid): the [`mean_of_eight`] of its neighbours, but for those across a chunk's side ([`ChunkFloors`]).
fn entering_at(passed: impl Fn(isize, isize) -> u8, x: usize, z: usize, floors: &ChunkFloors, under_floor: bool) -> u8 {
	let across = |chunks: &[i64], at: usize, beside: isize| usize::try_from(beside).is_ok_and(|beside| chunks.get(beside).is_some_and(|&chunk| chunk != chunks[at]));
	let own = (x as isize, z as isize);
	mean_of_eight([(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)].map(|(along_x, along_z)| {
		let beside = (own.0 + along_x, own.1 + along_z);
		match (across(&floors.x, x, beside.0), across(&floors.z, z, beside.1)) {
			(over_x, over_z) if under_floor => passed(if over_x { own.0 } else { beside.0 }, if over_z { own.1 } else { beside.1 }),
			(true, true) => mean_of_two(passed(beside.0, own.1), passed(own.0, beside.1)),
			_ => passed(beside.0, beside.1),
		}
	}))
}

/// [`entering_at`] from the entering light of the layer above (`above`) and its transmission (`layer`).
fn entering_from(above: &[u8], layer: &[f32], x: usize, z: usize, [nx, nz]: [usize; 2], floors: &ChunkFloors, under_floor: bool) -> u8 {
	let passed = |x: isize, z: isize| match (usize::try_from(x), usize::try_from(z)) {
		(Ok(x), Ok(z)) if x < nx && z < nz => pass(above[x + nx * z], layer[x + nx * z]),
		_ => OPEN,
	};
	entering_at(passed, x, z, floors, under_floor)
}

/// The visibility stored for each step of the light entering a voxel: 1 - (1 - L)^4, of 255.
fn visibilities() -> &'static [u8; 256] {
	static STORED: std::sync::OnceLock<[u8; 256]> = std::sync::OnceLock::new();
	STORED.get_or_init(|| std::array::from_fn(|light| ((1.0 - (1.0 - light as f32 / 255.0).powi(4)) * 255.0).round() as u8))
}

/// Visibility per voxel (0..255, X fastest, then Y, then Z) from transmissions (X fastest, then Z,
/// then Y): the light entering each voxel from above, layer by layer from the top, is the [`mean_of_eight`] of what its
/// neighbours in the layer above let through ([`pass`], [`OPEN`] outside), across a chunk's side as [`entering_at`] says.
/// `kept` (X fastest, then Z, then Y) takes each layer's entering light.
#[doc(hidden)]
pub fn propagate(transmission: &[f32], dims: [usize; 3], floors: &ChunkFloors, mut kept: Option<&mut [u8]>) -> Vec<u8> {
	let [nx, ny, nz] = dims;
	let size = nx * nz;
	let mut values = vec![255u8; nx * ny * nz];
	let stored = visibilities();
	let mut entering = vec![OPEN; size];
	// what the layer above lets through, in a border of open voxels
	let wide = nx + 2;
	let mut passed = vec![OPEN; wide * (nz + 2)];
	// while every voxel above let all the light through, each layer's entering light is whole: stored 255
	let mut open = true;
	let parallel = size >= 16_384;
	// the columns at the chunks' sides
	let sides = |chunks: &[i64]| -> Vec<usize> { (0..chunks.len()).filter(|&at| (at > 0 && chunks[at - 1] != chunks[at]) || chunks.get(at + 1).is_some_and(|&chunk| chunk != chunks[at])).collect() };
	let (sides_x, sides_z) = (sides(&floors.x), sides(&floors.z));
	for y in (0..ny).rev() {
		let layer: &[f32] = if y + 1 == ny { &[] } else { &transmission[size * (y + 1)..size * (y + 2)] };
		if open && (y + 1 >= floors.sky_layers || if parallel { layer.par_iter().all(|&through| through == 1.0) } else { layer.iter().all(|&through| through == 1.0) }) {
			if let Some(kept) = kept.as_deref_mut() {
				kept[size * y..size * (y + 1)].fill(OPEN);
			}
			continue;
		}
		open = false;
		let let_through = |(z, row): (usize, &mut [u8])| {
			for ((passed, &entering), &through) in row[1..=nx].iter_mut().zip(&entering[nx * z..nx * (z + 1)]).zip(&layer[nx * z..nx * (z + 1)]) {
				*passed = pass(entering, through);
			}
		};
		let rows = &mut passed[wide..wide * (nz + 1)];
		if parallel {
			rows.par_chunks_mut(wide).enumerate().for_each(let_through);
		} else {
			rows.chunks_mut(wide).enumerate().for_each(let_through);
		}
		let under_floor = floors.layers.get(y + 1).copied().unwrap_or(false);
		let enter = |(z, (light, values)): (usize, (&mut [u8], &mut [u8]))| {
			let [a, b, c, d, e, f, g, h] = [(0, 0), (0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1), (2, 2)].map(|(along_x, along_z)| &passed[wide * (z + along_z) + along_x..][..nx]);
			for (x, light) in light.iter_mut().enumerate() {
				*light = mean_of_eight([a[x], b[x], c[x], d[x], e[x], f[x], g[x], h[x]]);
			}
			let by_rule = |x: usize| entering_at(|x, z| passed[(x + 1) as usize + wide * (z + 1) as usize], x, z, floors, under_floor);
			let side = sides_z.binary_search(&z).is_ok();
			if under_floor && side {
				light.iter_mut().enumerate().for_each(|(x, light)| *light = by_rule(x));
			} else if under_floor || side {
				sides_x.iter().for_each(|&x| light[x] = by_rule(x));
			}
			for (value, &light) in values[nx * y..nx * (y + 1)].iter_mut().zip(&*light) {
				*value = stored[usize::from(light)];
			}
		};
		if parallel {
			entering.par_chunks_mut(nx).zip(values.par_chunks_mut(nx * ny)).enumerate().for_each(enter);
		} else {
			entering.chunks_mut(nx).zip(values.chunks_mut(nx * ny)).enumerate().for_each(enter);
		}
		if let Some(kept) = kept.as_deref_mut() {
			kept[size * y..size * (y + 1)].copy_from_slice(&entering);
		}
	}
	values
}

/// How a voxel shares out where its sun light comes from among its three neighbours towards the sun, one along each axis: by how much of
/// its volume the sun's rays reach through the side it has in common with each. (A point of the voxel lies t = u / d along the ray from
/// each such side, u its distance from it and d the sun's component across it, and the ray came in through the nearest: over the voxel's
/// points d times the integral over t, up to 1 over the largest component, of the product of 1 - t d' over the other two.)
///
/// Measured with our own automation tool (studio-automation ro-surf-1223/suncover, Roblox 0.751), a roof over whole voxels under five
/// suns: 0.534 / 0.343 / 0.123 along X, Y and Z for a sun along 0.768, 0.589, 0.250 (this gives 0.537 / 0.342 / 0.121), and 0.629 / 0.372
/// for one along 0, 0.804, 0.595 (0.630 / 0.370); all fifteen within 0.003. The components' magnitudes to the power 1.5, a fit
/// from before, are up to 0.023 off.
fn sun_shares(sun: Vec3) -> Vec3 {
	let d = sun.abs().as_dvec3();
	let far = 1.0 / d.max_element();
	if !far.is_finite() {
		return Vec3::Y;
	}
	let share = |along: f64, a: f64, b: f64| along * far * (1.0 - far * ((a + b) / 2.0 - far * a * b / 3.0));
	glam::DVec3::new(share(d.x, d.y, d.z), share(d.y, d.z, d.x), share(d.z, d.x, d.y)).as_vec3()
}

/// What leaves a voxel of the sun's light `entering` it, a share of the open sun's: [`pass`] in fractions, as the sun's light was
/// recorded (studio-automation ro-issues-1223/unions3); the cover itself isn't cut to whole steps here.
#[inline(always)]
fn pass_sun(entering: f32, through: f32) -> f32 {
	(entering - (1.0 - through)).max(0.0)
}

/// The sun's light per voxel (0..255 linear, X fastest, then Y, then Z): the light entering each voxel from its three
/// neighbours towards the sun, one along each axis, as each passed it on (its own light less what fills it, as the sky's:
/// [`pass_sun`]; 1 outside the grid), weighted by how much of a voxel the sun reaches through each ([`sun_shares`]): from the top layer
/// down, each layer's rows from the sun's side. Surfaces read it 6 studs along their normal, as the sky's
/// (shaders/shadow.wgsl `light_grid_sun`), within the Roblox client's chunks round Camera.Focus.
///
/// Fitted on the Roblox client (0.747, graphics quality 5, fixtures/quality-levels.luau `sunslice`, `sunfield`; notes/render.md
/// "Light grid", "The sun through the grid"): upright quads that fill no voxel through bars, slabs and walls 32 studs long
/// show the field across the sun's path; under a sun 26 degrees up a caster's shadow leaves it nearly level and sinks a
/// stud for every four along X, spreading as it goes (the sun's slope is one for two), under suns 60 and 70 degrees up it
/// falls straight down, sharp, and the light entering a voxel is the one its upstream neighbours let through: a block one
/// layer tall on a floor leaves the floor 6 studs up open, a block two layers tall shades it. Field shares off the client's
/// over the quads, rms: r-object's renders with the sweep along the sun's largest component, half of each voxel's light spread
/// over its 8 neighbours and read 2 studs out (P23), 0.0515 (under the 26-degree sun 0.073), with this rule 0.0150
/// (0.021; the weights then the components to the power 1.5, before [`sun_shares`] was measured), with the light leaving each voxel
/// stored instead of the light entering it 0.051. The `sunfield` floors 0.058 -> 0.017 and the faces turned from the sun 0.226 -> 0.043
/// of their light without the grid.
///
/// That a voxel takes a fixed amount off, and not a share of what enters it: our own automation tool (studio-automation
/// ro-issues-1223/unions3 sun-far, two takes, Roblox 0.751), the floor 640 studs down beside a block 24 x 8 x 24 that fills
/// its outer voxels by halves and quarters 3.6 levels of 255 off the client's (rms; a share 10.7), beside one 8 a side 1.3 (3.5).
#[doc(hidden)]
pub fn propagate_sun(transmission: &[f32], dims: [usize; 3], sun: Vec3, mut kept: Option<&mut [f32]>) -> Vec<u8> {
	let [nx, ny, nz] = dims;
	if nx * ny * nz >= SUN_LAYERS_FROM && ny > 1 {
		return propagate_sun_layers(transmission, dims, sun, kept);
	}
	let size = nx * nz;
	let mut values = vec![255u8; nx * ny * nz];
	let Sweep { w, step_x, step_z, zs, ys, .. } = sweep(dims, sun);
	// the light the layer before passed on ([`pass_sun`]), 1 before the first
	let mut passed = vec![1.0f32; size];
	// the light the previous row along Z passed on
	let mut row_z = vec![1.0f32; nx];
	let rev_x = step_x > 0;
	for &y in &ys {
		let layer = &transmission[size * y..size * (y + 1)];
		let mut kept_layer = kept.as_deref_mut().map(|buf| &mut buf[size * y..size * (y + 1)]);
		for &z in &zs {
			let from_z = z as isize + step_z;
			let inside_z = from_z >= 0 && from_z < nz as isize;
			let row_off = nx * z;
			let val_off = nx * (y + ny * z);
			let lay_row = &layer[row_off..row_off + nx];
			let pass_row = &mut passed[row_off..row_off + nx];
			let val_row = &mut values[val_off..val_off + nx];
			let mut kept_row = kept_layer.as_deref_mut().map(|buf| &mut buf[row_off..row_off + nx]);
			let mut from_x_light = 1.0f32;
			let mut from_x_through = 1.0f32;
			macro_rules! step_voxel {
				($x:expr, $inside_z:expr) => {{
					let x = $x;
					let along_z = if $inside_z { row_z[x] } else { 1.0 };
					let here = whole_byte(w.x * pass_sun(from_x_light, from_x_through) + w.y * pass_row[x] + w.z * along_z);
					let t = lay_row[x];
					let pt = pass_sun(here, t);
					pass_row[x] = pt;
					row_z[x] = pt;
					val_row[x] = sun_value(here);
					if let Some(ref mut kr) = kept_row {
						kr[x] = here;
					}
					from_x_light = here;
					from_x_through = t;
				}};
			}
			match (rev_x, inside_z) {
				(true, true) => {
					for x in (0..nx).rev() {
						step_voxel!(x, true);
					}
				}
				(true, false) => {
					for x in (0..nx).rev() {
						step_voxel!(x, false);
					}
				}
				(false, true) => {
					for x in 0..nx {
						step_voxel!(x, true);
					}
				}
				(false, false) => {
					for x in 0..nx {
						step_voxel!(x, false);
					}
				}
			}
		}
	}
	values
}

/// Grids of this many voxels or more propagate the sun's light a layer per thread ([`propagate_sun_layers`]).
const SUN_LAYERS_FROM: usize = 1 << 20;

/// A pointer threads write disjoint elements through ([`propagate_sun_layers`]).
#[derive(Clone, Copy)]
struct Shared<T>(*mut T);
// SAFETY: the threads given one write disjoint elements, and read another's only after its release ([`propagate_sun_layers`])
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

/// [`propagate_sun`] across several threads at once (optionally filling `kept` with each voxel's light):
/// a layer's row reads the row before it in its own layer and the same row of the layer before (towards the sun), so a
/// thread takes each row of its layers once the thread before has published that row of the layer before. When `kept` is
/// `None`, a compact ring buffer of `threads.max(2)` layers holds each voxel's passed light ([`pass_sun`]),
/// avoiding both the full-grid `light` allocation and previous-layer transmission reloads. Every voxel is computed from
/// the same values by the same operations as [`propagate_sun`]: the light and the values are its, bit for bit.
#[doc(hidden)]
pub fn propagate_sun_layers(transmission: &[f32], dims: [usize; 3], sun: Vec3, kept: Option<&mut [f32]>) -> Vec<u8> {
	use std::sync::atomic::{AtomicUsize, Ordering};
	let [nx, ny, nz] = dims;
	let size = nx * nz;
	let mut values = vec![255u8; nx * ny * nz];
	let Sweep { w, step_x, step_z, zs, ys, .. } = sweep(dims, sun);
	let threads = std::thread::available_parallelism().map_or(1, |count| count.get()).clamp(1, 8).min(ny);
	let ring_slots = threads.max(2);
	let store_passed = kept.is_none();
	let mut ring = store_passed.then(|| vec![0.0f32; size * ring_slots]);
	let buf: &mut [f32] = match kept {
		Some(light) => {
			assert!(light.len() >= size * ny);
			light
		}
		None => ring.as_mut().unwrap(),
	};
	assert!(transmission.len() >= size * ny);
	// each layer's rows done (in the sweep's order of layers and rows)
	let done: Vec<AtomicUsize> = (0..ny).map(|_| AtomicUsize::new(0)).collect();
	let (buf_at, values_at) = (Shared(buf.as_mut_ptr()), Shared(values.as_mut_ptr()));
	let (zs, ys, done) = (&zs, &ys, &done);
	let rev_x = step_x > 0;
	std::thread::scope(|scope| {
		for first in 0..threads {
			scope.spawn(move || {
				let (buf_at, values_at) = (buf_at, values_at);
				let mut row_z = vec![1.0f32; nx];
				for order in (first..ny).step_by(threads) {
					let y = ys[order];
					let layer = &transmission[size * y..size * (y + 1)];
					let cur_base = size * if store_passed { order % ring_slots } else { y };
					let prev_y = (order > 0).then(|| ys[order - 1]);
					let prev_base = (order > 0).then(|| size * if store_passed { (order - 1) % ring_slots } else { ys[order - 1] });
					for (row, &z) in zs.iter().enumerate() {
						if order > 0 {
							let mut spins = 0u32;
							while done[order - 1].load(Ordering::Acquire) <= row {
								spins += 1;
								if spins < 64 {
									std::hint::spin_loop();
								} else {
									std::thread::yield_now();
								}
							}
						}
						let from_z = z as isize + step_z;
						let inside_z = from_z >= 0 && from_z < nz as isize;
						let row_off = nx * z;
						let lay_row = &layer[row_off..row_off + nx];
						let prev_lay_row = prev_y.map(|py| &transmission[size * py + row_off..size * py + row_off + nx]);
						let dst_val_off = nx * (y + ny * z);
						let mut from_x_light = 1.0f32;
						let mut from_x_through = 1.0f32;
						// SAFETY: all indices are within `buf`, `transmission`, and `values` (asserted above).
						// Each thread owns disjoint `y` slices in `values` and disjoint `cur_base` slots in `buf`
						// (`ys[order]` when `kept` is `Some`, or `order % ring_slots` where `ring_slots == threads`
						// when `threads >= 2`, or a single thread alternating 2 slots when `threads == 1`).
						// Waiting on `done[order - 1].load(Acquire) > row` transitively happens-after both
						// `order - 1` writing row `row` of `prev_base` and (in ring mode for `order >= threads`)
						// `order - threads + 1` finishing all reads of row `row` of `cur_base` (later rows never
						// revisit row `row`).
						unsafe {
							let cur_ptr = buf_at.0.add(cur_base + row_off);
							let val_ptr = values_at.0.add(dst_val_off);
							let prev_ptr = prev_base.map(|pb| buf_at.0.add(pb + row_off));
							macro_rules! step_layer {
								($x:expr, $inside_z:expr, $has_prev:expr, $passed_mode:expr) => {{
									let x = $x;
									let along_z = if $inside_z { row_z[x] } else { 1.0 };
									let passed = if $has_prev {
										if $passed_mode {
											*prev_ptr.unwrap().add(x)
										} else {
											pass_sun(*prev_ptr.unwrap().add(x), prev_lay_row.unwrap()[x])
										}
									} else {
										1.0
									};
									let here = whole_byte(w.x * pass_sun(from_x_light, from_x_through) + w.y * passed + w.z * along_z);
									let t = lay_row[x];
									let pt = pass_sun(here, t);
									row_z[x] = pt;
									*cur_ptr.add(x) = if $passed_mode { pt } else { here };
									*val_ptr.add(x) = sun_value(here);
									from_x_light = here;
									from_x_through = t;
								}};
							}
							macro_rules! run_row {
								($inside_z:expr, $has_prev:expr, $passed_mode:expr) => {
									if rev_x {
										for x in (0..nx).rev() {
											step_layer!(x, $inside_z, $has_prev, $passed_mode);
										}
									} else {
										for x in 0..nx {
											step_layer!(x, $inside_z, $has_prev, $passed_mode);
										}
									}
								};
							}
							match (inside_z, prev_base.is_some(), store_passed) {
								(true, true, true) => run_row!(true, true, true),
								(true, true, false) => run_row!(true, true, false),
								(true, false, true) => run_row!(true, false, true),
								(true, false, false) => run_row!(true, false, false),
								(false, true, true) => run_row!(false, true, true),
								(false, true, false) => run_row!(false, true, false),
								(false, false, true) => run_row!(false, false, true),
								(false, false, false) => run_row!(false, false, false),
							}
						}
						done[order].store(row + 1, Ordering::Release);
					}
				}
			});
		}
	});
	values
}

/// The sun's light entering a voxel as the client keeps it from one voxel to the next: in bytes, rounded up (a sum short of a
/// whole byte by less than a thousandth of one is that byte: the weights' own rounding).
///
/// Our own automation tool (studio-automation ro-issues-1223/parts walls and plates, two takes, Roblox 0.751), the floor 640 studs
/// down beside 72 blocks at two times of day: rounded up, where the exact sums and sums rounded to the nearest byte grow darker
/// with every voxel the light crosses, up to 10 levels of 255 under a plate 30 studs up at 16:30.
#[inline(always)]
fn whole_byte(light: f32) -> f32 {
	((light * 255.0 + 0.999) as i32).min(255) as f32 / 255.0
}

/// A voxel's stored sun light, of 255.
#[inline]
fn sun_value(light: f32) -> u8 {
	(light.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// How [`propagate_sun`] sweeps the grid under a sun: each axis's weight, the step towards the sun along X and Z
/// (+1 or -1), and the order it takes the columns, rows and layers in (from the sun's side).
struct Sweep {
	w: Vec3,
	step_x: isize,
	step_z: isize,
	xs: Vec<usize>,
	zs: Vec<usize>,
	ys: Vec<usize>,
}

fn sweep([nx, ny, nz]: [usize; 3], sun: Vec3) -> Sweep {
	let w = sun_shares(sun);
	// the neighbour towards the sun along X and Z, as a step through the indices (the layers from the sun's side too)
	let (step_x, step_z) = (if sun.x > 0.0 { 1isize } else { -1 }, if sun.z > 0.0 { 1isize } else { -1 });
	let xs: Vec<usize> = if step_x > 0 { (0..nx).rev().collect() } else { (0..nx).collect() };
	let zs: Vec<usize> = if step_z > 0 { (0..nz).rev().collect() } else { (0..nz).collect() };
	let ys: Vec<usize> = if sun.y >= 0.0 { (0..ny).rev().collect() } else { (0..ny).collect() };
	Sweep { w, step_x, step_z, xs, zs, ys }
}

/// [`propagate_sun`]'s light again after the transmissions of the voxels `through` names changed (`transmission`
/// holds the new ones), from `light`, each voxel's light it gave before (as the transmissions' layout), which takes the
/// new light, and `values` the new values. A voxel's light reads only its three neighbours towards the sun (their light
/// and transmission), so only the voxels one of whose neighbours changed are computed again, as [`propagate_sun`]
/// computes them, and a change goes no further than where the light it reaches comes out the same: the values are
/// those of the grid propagated anew, bit for bit. `change` takes the voxels whose value changed.
#[doc(hidden)]
pub fn propagate_sun_again(transmission: &[f32], through: &[u32], light: &mut [f32], values: &mut [u8], dims: [usize; 3], sun: Vec3, change: &mut Changes<'_>) {
	let [nx, ny, nz] = dims;
	let size = nx * nz;
	let Sweep { w, step_x, step_z, xs, zs, ys } = sweep(dims, sun);
	// the changed transmissions by layer, as voxels in the layer
	let mut by_layer: Vec<Vec<u32>> = vec![Vec::new(); ny];
	for &voxel in through {
		by_layer[voxel as usize / size].push(voxel % size as u32);
	}
	let mut remaining = through.len();
	// the voxels of this layer and of the one before (in the sweep's order) whose light or transmission changed, as
	// flags with their list (to clear them) and their rows; this layer's changed transmissions
	let (mut before, mut before_list, mut before_rows) = (vec![false; size], Vec::<u32>::new(), vec![false; nz]);
	let (mut now, mut now_list, mut now_rows) = (vec![false; size], Vec::<u32>::new(), vec![false; nz]);
	let (mut moved, mut moved_rows) = (vec![false; size], vec![false; nz]);
	for (order, &y) in ys.iter().enumerate() {
		if before_list.is_empty() && remaining == 0 {
			break;
		}
		for &voxel in &by_layer[y] {
			moved[voxel as usize] = true;
			moved_rows[voxel as usize / nx] = true;
		}
		remaining -= by_layer[y].len();
		let base = size * y;
		let previous = (order > 0).then(|| size * ys[order - 1]);
		for &z in &zs {
			let from_z = z as isize + step_z;
			let inside_z = from_z >= 0 && from_z < nz as isize;
			if !(before_rows[z] || moved_rows[z] || inside_z && now_rows[from_z as usize]) {
				continue;
			}
			// whether the voxel before along X changed
			let mut from_changed = false;
			for (k, &x) in xs.iter().enumerate() {
				let index = x + nx * z;
				let neighbour = inside_z.then(|| x + nx * from_z as usize);
				if !(from_changed || before[index] || moved[index] || neighbour.is_some_and(|neighbour| now[neighbour])) {
					from_changed = false;
					continue;
				}
				let (from_x_light, from_x_through) = if k == 0 {
					(1.0f32, 1.0f32)
				} else {
					let from = (x as isize + step_x) as usize + nx * z;
					(light[base + from], transmission[base + from])
				};
				let along_z = match neighbour {
					Some(neighbour) => pass_sun(light[base + neighbour], transmission[base + neighbour]),
					None => 1.0,
				};
				let passed = match previous {
					Some(previous) => pass_sun(light[previous + index], transmission[previous + index]),
					None => 1.0,
				};
				let here = whole_byte(w.x * pass_sun(from_x_light, from_x_through) + w.y * passed + w.z * along_z);
				let differs = here.to_bits() != light[base + index].to_bits();
				if differs {
					light[base + index] = here;
					let value = sun_value(here);
					let at = &mut values[x + nx * (y + ny * z)];
					if *at != value {
						*at = value;
						change.add(x, y, z);
					}
				}
				from_changed = differs || moved[index];
				if from_changed && !now[index] {
					now[index] = true;
					now_list.push(index as u32);
					now_rows[z] = true;
				}
			}
		}
		for &voxel in &by_layer[y] {
			moved[voxel as usize] = false;
			moved_rows[voxel as usize / nx] = false;
		}
		for &index in &before_list {
			before[index as usize] = false;
			before_rows[index as usize / nx] = false;
		}
		before_list.clear();
		std::mem::swap(&mut before, &mut now);
		std::mem::swap(&mut before_list, &mut now_list);
		std::mem::swap(&mut before_rows, &mut now_rows);
	}
}

