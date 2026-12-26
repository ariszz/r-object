//! Which area the light grid covers (notes/render.md "Light grid").
//!
//! A Roblox client keeps the sky's grid in a box of 8 x 4 x 8 chunks of 128 x 64 x 128 studs near the camera. It follows
//! the point straight ahead of the camera as far away as the nearest part the picture shows any of (the nearest point of that
//! part's box, in the picture or not), taken [`AHEAD`] studs farther along the look along X and Z. The box stays while that
//! point is from a chunk under its middle up to, not at, a chunk over it along each axis; else its middle goes to the nearest
//! multiple of a chunk along each. Whatever is read outside the box is open, and parts outside it block nothing.
//! [`LightBox`] is the one place that says where the box is: the grid is cut to it (`lightgrid::place`) and the shader tests
//! against it (shadow.wgsl `light_grid_kept`, frame.light_box_low).
//!
//! The grid's sun keeps chunks of its own, round the view's focus (shadow.wgsl `light_grid_sun`): a grid carrying it covers
//! those too where they meet the box, and the sky's light still starts at the box's top.

use std::sync::Arc;

use glam::{Vec3, Vec3A};
use parking_lot::Mutex;

use super::ViewRequest;
use super::camera::Camera;
use crate::scene::{Part, Scene};

const CHUNK: Vec3 = Vec3::new(128.0, 64.0, 128.0);
/// The box's half extents.
const HALF: Vec3 = Vec3::new(512.0, 128.0, 512.0);
/// The box's outer studs, which read open: along X and Z, and along Y half a voxel (the dark side of a block 300 studs high,
/// scene board shapes/block-huge, turns as light as the open 125 to 126 studs below the ground, where the box ends at 128).
const RIM: Vec3 = Vec3::new(8.0, 2.0, 8.0);
/// How far past the nearest thing the point the box follows is, along the look's X and Z: half a chunk.
const AHEAD: f32 = 64.0;

/// `R_OBJECT_NO_LIGHT_BOX` covers the middle of the scene again (at most 384 x 96 x 384 voxels), read within 512 studs of
/// the multiple of 128 nearest the camera along X and Z.
#[doc(hidden)]
pub fn enabled() -> bool {
	static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ENABLED.get_or_init(|| std::env::var_os("R_OBJECT_NO_LIGHT_BOX").is_none())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct LightBox {
	#[doc(hidden)]
	pub middle: Vec3,
	/// The floor of the chunk the view's focus is in: the middle of the chunks the sun is kept in
	#[doc(hidden)]
	pub focus: Vec3,
}

impl LightBox {
	/// The box of a view whose box was `last` the frame before (none for a still).
	fn of(scene: &Scene, camera: &Camera, aspect: f32, focus: Vec3, last: Option<LightBox>) -> LightBox {
		LightBox { focus: (focus / CHUNK).floor() * CHUNK, ..Self::ahead(scene, camera, aspect, last) }
	}

	#[doc(hidden)]
	pub fn ahead(scene: &Scene, camera: &Camera, aspect: f32, last: Option<LightBox>) -> LightBox {
		let look = Vec3::from(-camera.world.matrix3.z_axis.normalize_or_zero());
		// (with nothing in the picture, round the camera)
		let distance = nearest(&scene.parts, camera, aspect).unwrap_or(0.0);
		Self::following(camera.eye + look * distance, look, last)
	}

	/// The box for a nearest thing at `nearest` straight ahead.
	#[doc(hidden)]
	pub fn following(nearest: Vec3, look: Vec3, last: Option<LightBox>) -> LightBox {
		let point = nearest + (look * AHEAD).with_y(0.0);
		let holds = |last: &LightBox| {
			let off = (point - last.middle) / CHUNK;
			off.cmpge(Vec3::NEG_ONE).all() && off.cmplt(Vec3::ONE).all()
		};
		last.filter(holds).unwrap_or(LightBox { middle: (point / CHUNK + 0.5).floor() * CHUNK, focus: Vec3::ZERO })
	}

	#[doc(hidden)]
	pub const fn at(middle: Vec3, focus: Vec3) -> LightBox {
		LightBox { middle, focus }
	}

	/// Its lowest and highest corner, on the grid's voxels.
	pub fn corners(&self) -> (Vec3, Vec3) {
		(self.middle - HALF, self.middle + HALF)
	}

	/// Those of the chunks the sun is kept in: the four along each axis from two below the focus's.
	pub fn sun_corners(&self) -> (Vec3, Vec3) {
		(self.focus - CHUNK * 2.0, self.focus + CHUNK * 2.0)
	}
}

/// frame.light_box_low and frame.light_box_high for a view: the corners of what it reads the grid within. `sun_apart`: the sun is read only within it too (w 1; `lightgrid::Place::sun_apart`). Without a box
/// ([`enabled`]) the square round the camera, at every height.
#[doc(hidden)]
pub fn uniform(light_box: Option<LightBox>, sun_apart: bool, eye: Vec3) -> ([f32; 4], [f32; 4]) {
	match light_box {
		Some(light_box) => {
			let (low, high) = light_box.corners();
			((low + RIM).extend(f32::from(u8::from(sun_apart))).into(), (high - RIM).extend(0.0).into())
		}
		None => {
			let middle = (eye / CHUNK.x + 0.5).floor() * CHUNK.x;
			([middle.x - HALF.x, -1e30, middle.z - HALF.z, 0.0], [middle.x + HALF.x, 1e30, middle.z + HALF.z, 0.0])
		}
	}
}

/// Each view's box, going on from those of the clip's last frame (`kept`); none when [`enabled`] says so. Views asked
/// again get the same boxes: one just placed is within half a chunk of its point.
#[doc(hidden)]
pub fn of_views(scene: &Scene, views: &[ViewRequest], bounds: Option<(Vec3, Vec3)>, kept: Option<&Mutex<Vec<LightBox>>>) -> Vec<Option<LightBox>> {
	if !enabled() {
		return vec![None; views.len()];
	}
	let mut last = kept.map(Mutex::lock);
	let boxes: Vec<LightBox> = views
		.iter()
		.enumerate()
		.map(|(index, view)| {
			let (width, height) = (view.width.max(1), view.height.max(1));
			let before = last.as_ref().and_then(|last| last.get(index).copied());
			let camera = view.camera.place(bounds, width, height);
			LightBox::of(scene, &camera, width as f32 / height as f32, super::view_focus(&view.camera, &camera, bounds), before)
		})
		.collect();
	if let Some(last) = &mut last {
		last.clone_from(&boxes);
	}
	boxes.into_iter().map(Some).collect()
}

/// The first view's box ([`of_views`]), which a preparation's own grid is cut to.
#[doc(hidden)]
pub fn first(scene: &Scene, views: &[ViewRequest], bounds: Option<(Vec3, Vec3)>, kept: Option<&Mutex<Vec<LightBox>>>) -> Option<LightBox> {
	of_views(scene, views, bounds, kept).first().copied().flatten()
}

/// How far from the camera the nearest of the drawn parts whose box reaches into the picture is, by its box's nearest point.
fn nearest(parts: &[Arc<Part>], camera: &Camera, aspect: f32) -> Option<f32> {
	let up = (camera.fov.to_radians() * 0.5).tan();
	let across = up * aspect;
	// the picture's sides through the eye, facing in (camera space, looking down -Z)
	let sides = [Vec3A::new(1.0, 0.0, -across), Vec3A::new(-1.0, 0.0, -across), Vec3A::new(0.0, 1.0, -up), Vec3A::new(0.0, -1.0, -up)].map(Vec3A::normalize);
	let view = camera.world.inverse();
	let mut best = f32::INFINITY;
	for part in parts {
		if part.shadow_only || (part.transparency >= 1.0 && part.decals.is_empty()) {
			continue;
		}
		let half = Vec3A::from(part.size) * 0.5;
		let center = view.transform_point3a(part.cframe.translation);
		let radius = half.length();
		// (neither nearer nor farther: a part that is not a number, which is in no picture)
		let nearer = center.length() - radius < best;
		if !nearer || sides.iter().any(|side| side.dot(center) < -radius) {
			continue;
		}
		let axes = view.matrix3 * part.cframe.matrix3;
		let closest = center + axes * (axes.transpose() * -center).clamp(-half, half);
		let distance = closest.length();
		if distance < best && (sides.iter().all(|side| side.dot(closest) >= 0.0) || reaches(center, axes, half, &sides)) {
			best = distance;
		}
	}
	best.is_finite().then_some(best)
}

/// Whether any of a box's faces reaches between the picture's sides.
fn reaches(center: Vec3A, axes: glam::Mat3A, half: Vec3A, sides: &[Vec3A; 4]) -> bool {
	(0..3).any(|axis| {
		let (next, last) = ((axis + 1) % 3, (axis + 2) % 3);
		let (u, v) = (axes.col(next) * half[next], axes.col(last) * half[last]);
		[-half[axis], half[axis]].into_iter().any(|side| {
			let face = center + axes.col(axis) * side;
			Face::new([face - u - v, face + u - v, face + u + v, face - u + v]).cut(sides).count > 0
		})
	})
}

/// A box's face as the picture's four sides cut it: each side adds one corner at most.
struct Face {
	corners: [Vec3A; 8],
	count: usize,
}

impl Face {
	fn new(face: [Vec3A; 4]) -> Face {
		let mut corners = [Vec3A::ZERO; 8];
		corners[..4].copy_from_slice(&face);
		Face { corners, count: 4 }
	}

	fn edges(&self) -> impl Iterator<Item = (Vec3A, Vec3A)> + '_ {
		(0..self.count).map(|index| (self.corners[index], self.corners[(index + 1) % self.count]))
	}

	fn push(&mut self, corner: Vec3A) {
		// (rounding can cross a side more than twice)
		if self.count < self.corners.len() {
			self.corners[self.count] = corner;
			self.count += 1;
		}
	}

	fn cut(self, sides: &[Vec3A; 4]) -> Face {
		sides.iter().fold(self, |face, side| {
			let mut left = Face { corners: [Vec3A::ZERO; 8], count: 0 };
			for (from, to) in face.edges() {
				let (a, b) = (side.dot(from), side.dot(to));
				if a >= 0.0 {
					left.push(from);
				}
				if (a >= 0.0) != (b >= 0.0) {
					left.push(from + (to - from) * (a / (a - b)));
				}
			}
			left
		})
	}
}

