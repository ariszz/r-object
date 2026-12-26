//! Cameras: an orbit around the scene's bounds (fitted to the view), a look-at, or an explicit
//! CFrame, with Roblox's vertical field of view.

use glam::{Affine3A, Mat4, Vec3};
use serde::{Deserialize, Serialize};

use crate::scene::camera::{CameraInstance, FieldOfViewMode, OrthographicMode, ProjectionType};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum CameraSpec {
	/// Looks at the bounds' centre from `yaw` / `pitch` degrees (yaw 0 = in front of the model,
	/// on its -Z side looking +Z; yaw 90 = its right (+X) side; pitch up from the horizon). The
	/// distance fits every corner of the bounds into the view, keeping `padding` (a fraction of
	/// the view) free at the tightest edge, unless `distance` is given.
	#[serde(rename_all = "camelCase")]
	Orbit {
		#[serde(default)]
		yaw: f32,
		#[serde(default = "default_pitch")]
		pitch: f32,
		#[serde(default)]
		distance: Option<f32>,
		#[serde(default = "default_padding")]
		padding: f32,
		#[serde(default)]
		target: Option<[f32; 3]>,
		#[serde(default = "default_fov")]
		fov: f32,
	},
	/// A client's `CFrame.lookAt(eye, target)`, its near plane a client's ([`CLIENT_NEAR`]).
	#[serde(rename_all = "camelCase")]
	LookAt {
		eye: [f32; 3],
		target: [f32; 3],
		#[serde(default = "default_fov")]
		fov: f32,
	},
	/// A Roblox CFrame: position then the rotation matrix by rows (x y z R00 R01 R02 R10 ... R22),
	/// looking down its -Z axis.
	#[serde(rename_all = "camelCase")]
	CFrame {
		components: [f32; 12],
		#[serde(default = "default_fov")]
		fov: f32,
		/// The near plane (studs), 0.1 by default.
		#[serde(default)]
		near: Option<f32>,
	},
	/// A Roblox Camera by its properties: its FieldOfViewMode and, with ProjectionType Orthographic, its OrthographicMode
	/// and OrthographicSize.
	Instance(CameraInstance),
	/// The scene's own camera, its Workspace's CurrentCamera ([`CameraSpec::in_scene`]); the default orbit in a scene without one.
	Current,
}

fn default_pitch() -> f32 {
	20.0
}

fn default_padding() -> f32 {
	0.08
}

/// A Roblox client's near plane, studs: `Camera.NearPlaneZ` is -0.1 wherever the camera stands and whatever it looks
/// at (Studio 0.750: from 6, 11 and 500 studs off its focus alike).
pub const CLIENT_NEAR: f32 = 0.1;

pub fn default_fov() -> f32 {
	70.0
}

impl Default for CameraSpec {
	fn default() -> Self {
		CameraSpec::Orbit { yaw: 30.0, pitch: default_pitch(), distance: None, padding: default_padding(), target: None, fov: default_fov() }
	}
}

/// A camera placed for a view.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
	pub eye: Vec3,
	/// Camera-to-world transform (looks down -Z, +Y up).
	pub world: Affine3A,
	/// Vertical field of view, degrees.
	pub fov: f32,
	pub near: f32,
	/// How far behind where it stands an orthographic camera's `eye` is ([`PULL`]), studs; 0 for a perspective one.
	pub pull: f32,
}

/// An orthographic camera is drawn as a perspective one this far behind it, studs, whose angle of view spans its studs
/// where it stands: what is 500 studs off is drawn 0.4 % small, and depths are told apart to 0.01 studs. Everything that
/// reads a camera's eye, angle and near plane then draws orthographic views too; what goes by the distance from the camera
/// takes it from where the camera stands ([`Camera::distance`], common.wgsl `camera_distance`).
pub const PULL: f32 = 131_072.0;

impl Camera {
	/// A perspective camera.
	pub fn perspective(eye: Vec3, world: Affine3A, fov: f32, near: f32) -> Camera {
		Camera { eye, world, fov, near, pull: 0.0 }
	}

	/// An orthographic camera that stands at `world` and shows `studs` from the bottom to the top of its view.
	pub fn orthographic(mut world: Affine3A, studs: f32) -> Camera {
		world.translation += world.matrix3.z_axis * PULL;
		Camera { eye: world.translation.into(), world, fov: 2.0 * (studs.max(1e-3) * 0.5 / PULL).atan().to_degrees(), near: PULL + CLIENT_NEAR, pull: PULL }
	}

	/// Where the camera stands: its eye, but for an orthographic one's.
	pub fn stand(&self) -> Vec3 {
		self.eye - Vec3::from(self.world.matrix3.z_axis) * self.pull
	}

	/// How far `point` is from the camera, studs.
	pub fn distance(&self, point: Vec3) -> f32 {
		(self.eye.distance(point) - self.pull).max(0.0)
	}

	/// World to camera: the camera's turn transposed and its place turned by that, in 32 bits as Roblox takes them. A general
	/// inverse's rounding moves the picture by 0.7 pixels at 100,000 studs from the origin and 0.8 at 1,000,000
	/// (`far_views_lie_where_the_recordings_have_them`); a camera whose axes are no rotation keeps it.
	pub fn view(&self) -> Mat4 {
		let turn = self.world.matrix3.transpose();
		if !(turn * self.world.matrix3).abs_diff_eq(glam::Mat3A::IDENTITY, 1e-4) {
			return Mat4::from(self.world.inverse());
		}
		Mat4::from(Affine3A { matrix3: turn, translation: -(turn * self.world.translation) })
	}

	/// The view-projection's inverse (in 64 bits for an orthographic camera, whose far eye 32 do not hold).
	pub fn inverse_view_projection(&self, aspect: f32) -> Mat4 {
		let view_projection = self.view_projection(aspect);
		if self.pull > 0.0 { view_projection.as_dmat4().inverse().as_mat4() } else { view_projection.inverse() }
	}

	/// Reversed-Z infinite perspective projection (depth 1 at `near`, 0 at infinity).
	pub fn projection(&self, aspect: f32) -> Mat4 {
		Mat4::perspective_infinite_reverse_rh(self.fov.to_radians(), aspect, self.near)
	}

	pub fn view_projection(&self, aspect: f32) -> Mat4 {
		self.projection(aspect) * self.view()
	}

	/// The world position drawn at pixel `(x, y)` of a `width` x `height` view whose depth buffer holds
	/// `depth` there ([`Camera::projection`]'s: `near / distance along the view`), taken at the pixel's
	/// centre as the rasteriser samples it. `None` where nothing was drawn (depth 0).
	pub fn world_at(&self, (x, y): (u32, u32), (width, height): (u32, u32), depth: f32) -> Option<glam::DVec3> {
		if !(depth > 0.0 && depth.is_finite()) {
			return None;
		}
		let along = self.near as f64 / depth as f64;
		let up = along * ((self.fov as f64).to_radians() * 0.5).tan();
		let right = up * width as f64 / height as f64;
		let ndc_x = (x as f64 + 0.5) / width as f64 * 2.0 - 1.0;
		let ndc_y = 1.0 - (y as f64 + 0.5) / height as f64 * 2.0;
		let [x_axis, y_axis, z_axis] = [self.world.matrix3.x_axis, self.world.matrix3.y_axis, self.world.matrix3.z_axis].map(|axis| Vec3::from(axis).as_dvec3());
		Some(self.eye.as_dvec3() + x_axis * (ndc_x * right) + y_axis * (ndc_y * up) - z_axis * along)
	}

	/// Unprojects clip positions to directions from the camera: its rotation and projection inverted,
	/// the eye at the origin. The inverse view-projection loses the rays' precision far from the origin
	/// (a survey's cameras ~2,050 studs out drew the sky 0.5 % small and 2 px off).
	pub fn ray_unprojection(&self, aspect: f32) -> Mat4 {
		let rotation = Affine3A { matrix3: self.world.matrix3, translation: glam::Vec3A::ZERO };
		(self.projection(aspect) * Mat4::from(rotation.inverse())).inverse()
	}

	/// The key every see-through draw is ordered by, the farthest first: `point`'s depth along the camera's
	/// forward axis, not its distance from the eye (blend-depth-order, the engine 0.747: a part 180 studs
	/// tall at Transparency 0.3 with rows of unlit effects along its top face; from one eye 32 studs out,
	/// looking 10.6 degrees down all four rows draw over the face and looking 7.1 degrees up only the
	/// nearest, the eye unmoved; a row nearer the eye than the part's middle by 16 studs but 8 deeper
	/// along the look draws under; of the 1,260 readings in the 63 frames kept, 1,028 follow this and
	/// 912 follow distance).
	pub fn depth(&self, point: Vec3) -> f32 {
		(point - self.eye).dot(-Vec3::from(self.world.matrix3.z_axis))
	}

	/// This camera exactly, as a spec (a view placed once and drawn by more than one renderer).
	pub fn spec(&self) -> CameraSpec {
		if self.pull > 0.0 {
			let stand = self.stand();
			let mut components = self.cframe_components();
			components[..3].copy_from_slice(&stand.to_array());
			return CameraSpec::Instance(CameraInstance {
				components,
				field_of_view: default_fov(),
				field_of_view_mode: FieldOfViewMode::Vertical,
				projection_type: ProjectionType::Orthographic,
				orthographic_mode: OrthographicMode::Vertical,
				orthographic_size: 2.0 * self.pull * (self.fov.to_radians() * 0.5).tan(),
				focus: None,
			});
		}
		CameraSpec::CFrame { components: self.cframe_components(), fov: self.fov, near: Some(self.near) }
	}

	/// The camera's CFrame components (x y z R00 R01 R02 R10 R11 R12 R20 R21 R22).
	pub fn cframe_components(&self) -> [f32; 12] {
		let m = self.world.matrix3;
		let p = self.world.translation;
		[p.x, p.y, p.z, m.x_axis.x, m.y_axis.x, m.z_axis.x, m.x_axis.y, m.y_axis.y, m.z_axis.y, m.x_axis.z, m.y_axis.z, m.z_axis.z]
	}
}

/// Below this `|look x up|^2` a client's `CFrame.lookAt` takes its right vector from X instead of the up vector
/// (|look x up| below 5e-7, r-engine's `types::look_along`, measured in Studio 0.747 to the float step).
const LOOK_AT_PARALLEL: f32 = 2.5e-13;

/// A camera as a Roblox client places `CFrame.lookAt(eye, target)`: right `(look x Y).Unit`, up `right x look`, however
/// near straight up or down it looks; only along Y itself is right `(look x X).Unit`. Seen from just above (`eye` 0.01
/// studs off the vertical), +X is down the frame and +Z left.
fn look_at(eye: Vec3, target: Vec3, fov: f32, near: f32) -> Camera {
	let forward = (target - eye).normalize_or(Vec3::NEG_Z);
	let mut right = forward.cross(Vec3::Y);
	if right.length_squared() < LOOK_AT_PARALLEL {
		right = forward.cross(Vec3::X);
	}
	let right = right.normalize();
	let up = right.cross(forward);
	let world = Affine3A::from_cols(right.into(), up.into(), (-forward).into(), eye.into());
	Camera::perspective(eye, world, fov, near)
}

/// A [`CameraSpec`] as a key: its numbers by their bits, so one spec is the same key and nothing else
/// is (0.0 and -0.0, which place the same camera, are two keys: a draw too many, never one too few).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[doc(hidden)]
pub enum CameraKey {
	Orbit { yaw: u32, pitch: u32, distance: Option<u32>, padding: u32, target: Option<[u32; 3]>, fov: u32 },
	LookAt { eye: [u32; 3], target: [u32; 3], fov: u32 },
	CFrame { components: [u32; 12], fov: u32, near: Option<u32> },
	Instance { components: [u32; 12], numbers: [u32; 2], kinds: [u8; 3], focus: Option<[u32; 3]> },
	Current,
}

impl CameraSpec {
	#[doc(hidden)]
	pub fn key(&self) -> CameraKey {
		match self {
			CameraSpec::Orbit { yaw, pitch, distance, padding, target, fov } => CameraKey::Orbit { yaw: yaw.to_bits(), pitch: pitch.to_bits(), distance: distance.map(f32::to_bits), padding: padding.to_bits(), target: target.map(|target| target.map(f32::to_bits)), fov: fov.to_bits() },
			CameraSpec::LookAt { eye, target, fov } => CameraKey::LookAt { eye: eye.map(f32::to_bits), target: target.map(f32::to_bits), fov: fov.to_bits() },
			CameraSpec::CFrame { components, fov, near } => CameraKey::CFrame { components: components.map(f32::to_bits), fov: fov.to_bits(), near: near.map(f32::to_bits) },
			CameraSpec::Instance(camera) => CameraKey::Instance {
				components: camera.components.map(f32::to_bits),
				numbers: [camera.field_of_view, camera.orthographic_size].map(f32::to_bits),
				kinds: [camera.field_of_view_mode as u8, camera.projection_type as u8, camera.orthographic_mode as u8],
				focus: camera.focus.map(|focus| focus.map(f32::to_bits)),
			},
			CameraSpec::Current => CameraKey::Current,
		}
	}

	/// This camera in `scene`: its own for [`CameraSpec::Current`].
	pub fn in_scene(&self, scene: &crate::scene::Scene) -> CameraSpec {
		match self {
			CameraSpec::Current => scene.camera.map_or_else(CameraSpec::default, CameraSpec::Instance),
			other => other.clone(),
		}
	}

	pub fn fov(&self) -> f32 {
		match self {
			CameraSpec::Orbit { fov, .. } | CameraSpec::LookAt { fov, .. } | CameraSpec::CFrame { fov, .. } => *fov,
			CameraSpec::Instance(camera) => camera.field_of_view,
			CameraSpec::Current => default_fov(),
		}
	}

	/// Where the camera stands when that does not depend on the scene's bounds (an orbit's does).
	pub fn fixed_eye(&self) -> Option<[f32; 3]> {
		match self {
			CameraSpec::Orbit { .. } | CameraSpec::Current => None,
			CameraSpec::LookAt { eye, .. } => Some(*eye),
			CameraSpec::Instance(CameraInstance { components, .. }) | CameraSpec::CFrame { components, .. } => Some([components[0], components[1], components[2]]),
		}
	}

	/// Places the camera for a `width` x `height` view of `bounds`.
	pub fn place(&self, bounds: Option<(Vec3, Vec3)>, width: u32, height: u32) -> Camera {
		let aspect = width as f32 / height.max(1) as f32;
		match *self {
			CameraSpec::LookAt { eye, target, fov } => {
				let eye = Vec3::from(eye);
				look_at(eye, Vec3::from(target), fov, CLIENT_NEAR)
			}
			CameraSpec::CFrame { components, fov, near } => Camera::perspective(Vec3::new(components[0], components[1], components[2]), world_of(&components), fov, near.unwrap_or(CLIENT_NEAR)),
			CameraSpec::Instance(camera) => {
				let (width, height) = (width.max(1) as f32, height.max(1) as f32);
				let world = world_of(&camera.components);
				match camera.projection_type {
					ProjectionType::Perspective => Camera::perspective(world.translation.into(), world, camera.vertical_field_of_view(width, height), CLIENT_NEAR),
					ProjectionType::Orthographic => Camera::orthographic(world, camera.vertical_studs(width, height)),
				}
			}
			CameraSpec::Current => CameraSpec::default().place(bounds, width, height),
			CameraSpec::Orbit { yaw, pitch, distance, padding, target, fov } => {
				let bounds = bounds.unwrap_or((Vec3::splat(-1.0), Vec3::splat(1.0)));
				let center = target.map(Vec3::from).unwrap_or((bounds.0 + bounds.1) * 0.5);
				let direction = orbit_direction(yaw, pitch);
				let distance = distance.unwrap_or_else(|| orbit_fit(bounds, center, direction, fov, padding, aspect));
				look_at(center + direction * distance, center, fov, near_for(distance))
			}
		}
	}

	/// The camera framing `bounds` rather than what the scene draws (`--frame`, `--focus`): an orbit
	/// with its target and distance fixed for a `width` x `height` view; other cameras are fixed
	/// already.
	pub fn framing(&self, bounds: (Vec3, Vec3), width: u32, height: u32) -> CameraSpec {
		match *self {
			CameraSpec::Orbit { yaw, pitch, distance, padding, target, fov } => {
				let center = target.map(Vec3::from).unwrap_or((bounds.0 + bounds.1) * 0.5);
				let distance = distance.unwrap_or_else(|| orbit_fit(bounds, center, orbit_direction(yaw, pitch), fov, padding, width as f32 / height.max(1) as f32));
				CameraSpec::Orbit { yaw, pitch, distance: Some(distance), padding, target: Some(center.into()), fov }
			}
			ref other => other.clone(),
		}
	}
}

/// The camera-to-world transform of a CFrame's components.
fn world_of(c: &[f32; 12]) -> Affine3A {
	Affine3A::from_cols(glam::Vec3A::new(c[3], c[6], c[9]), glam::Vec3A::new(c[4], c[7], c[10]), glam::Vec3A::new(c[5], c[8], c[11]), glam::Vec3A::new(c[0], c[1], c[2]))
}

fn orbit_direction(yaw: f32, pitch: f32) -> Vec3 {
	let (yaw, pitch) = (yaw.to_radians(), pitch.to_radians());
	Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), -yaw.cos() * pitch.cos()).normalize()
}

/// Fit at the origin first. Adding a one-stud offset to a distant centre can lose the yaw.
fn orbit_fit((min, max): (Vec3, Vec3), center: Vec3, direction: Vec3, fov: f32, padding: f32, aspect: f32) -> f32 {
	let probe = look_at(direction, Vec3::ZERO, fov, 0.1);
	let right = Vec3::from(probe.world.matrix3.x_axis);
	let up = Vec3::from(probe.world.matrix3.y_axis);
	let limit = 1.0 - padding.clamp(0.0, 0.9);
	let tan_y = (fov.to_radians() * 0.5).tan() * limit;
	let tan_x = tan_y * aspect;
	let point = |index: u32| Vec3::new(if index & 1 == 0 { min.x } else { max.x }, if index & 2 == 0 { min.y } else { max.y }, if index & 4 == 0 { min.z } else { max.z });
	let mut needed: f32 = 0.0;
	let mut front: f32 = 0.0;
	for index in 0..8 {
		let corner = point(index) - center;
		let along = corner.dot(direction);
		front = front.max(along);
		needed = needed.max(corner.dot(right).abs() / tan_x + along).max(corner.dot(up).abs() / tan_y + along);
	}
	// at least a twentieth of a stud off (the near plane is a hundredth): an effect a fifth of a stud
	// across fills the view (an effect's black hole, which half a stud's floor left a dot)
	// A narrow end facing the eye can fit between the sides yet be nearer than the near plane.
	// Solve distance - front >= near_for(distance), including both clamps, rounding away from the face.
	let clearance = near_for(front / (1.0 - NEAR_RATE));
	let mut distance = needed.max(0.05).max((front + clearance).next_up());
	// Check the rounded pose if the horizontal offset spans fewer than 256 world
	// coordinate steps. Even losing just one axis changes roll.
	let step = center.abs().max_element() * f32::EPSILON;
	// Even at the origin the eye can be far away. Rounding its depth can eat the side padding.
	let depth_step = step.max(distance * f32::EPSILON);
	let stable_yaw = step * 256.0 <= direction.x.abs().max(direction.z.abs()) * distance;
	// A narrow field of view can magnify cancellation of the world translation past the padding.
	let depth = distance - front;
	let side_margin = depth * tan_x.min(tan_y) * (1.0 - limit);
	if stable_yaw && depth_step * 256.0 <= depth && depth >= near_for(distance) + depth_step && step * 2.0 <= side_margin {
		return distance;
	}

	// Moving the eye to fit a rounded pose can change the pose again. Keep a distance
	// that actually fits and refine towards it. Check both the rendered matrix and the
	// eye-relative rays, since large world translations can cancel in the matrix.
	let mut low = 0.05;
	let mut high = f32::INFINITY;
	for attempt in 0..10 {
		let eye = center + direction * distance;
		let camera = look_at(eye, center, fov, near_for(distance));
		let clip = camera.view_projection(aspect);
		let fits = |p: glam::Vec4| p.w >= camera.near && p.x.abs().max(p.y.abs()) <= limit * p.w;
		if eye != center && (0..8).all(|i| fits(clip * point(i).extend(1.0)) && fits(clip * (point(i) - eye).extend(0.0))) {
			high = distance;
		} else {
			low = distance;
		}
		distance = if high.is_finite() {
			low.midpoint(high)
		} else if stable_yaw && attempt < 3 {
			// Try nearby representable eyes before doubling a long distance.
			distance + depth_step * (1 << attempt) as f32
		} else {
			(distance * 2.0).max(step)
		};
	}
	if high.is_finite() { high } else { distance }
}

const NEAR_RATE: f32 = 0.002;

fn near_for(distance: f32) -> f32 {
	(distance * NEAR_RATE).clamp(0.01, 0.1)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn an_instance_limits_the_vertical_property_but_keeps_the_angle_held_on_resize() {
		use rbx_dom_weak::types::{CFrame, Enum, Matrix3, Vector2, Vector3};
		use rbx_dom_weak::{InstanceBuilder, WeakDom};

		let instance = |mode: &str, angle: f32| {
			serde_json::from_value::<CameraSpec>(serde_json::json!({
				"mode": "instance", "components": [0,0,0,1,0,0,0,1,0,0,0,1],
				"fieldOfViewMode": mode, "fieldOfView": angle
			})).unwrap()
		};
		for (given, expected) in [(0.5, 1.0), (70.0, 70.0), (130.0, 120.0)] {
			for (w, h) in [(400, 200), (200, 400)] {
				assert_eq!(instance("vertical", given).place(None, w, h).fov, expected);
			}
		}

		// 100 degrees vertically at 2:1 spans over 120 degrees on either held axis.
		let tangent = 50f32.to_radians().tan();
		for (mode, index, extent) in [("diagonal", 1, 5f32.sqrt()), ("maxAxis", 2, 2.0)] {
			// A 60 degree vertical view at 2:1, resized to square and portrait.
			let portrait = instance(mode, 2.0 * (30f32.to_radians().tan() * extent).atan().to_degrees());
			for (w, h) in [(200, 200), (100, 300)] {
				let axis = if mode == "diagonal" { (w as f32).hypot(h as f32) } else { h as f32 };
				let focal = h as f32 / (2.0 * (portrait.place(None, w, h).fov.to_radians() * 0.5).tan());
				assert!((axis / focal - 2.0 * 30f32.to_radians().tan() * extent).abs() < 1e-5);
			}
			let spec = instance(mode, 2.0 * (tangent * extent).atan().to_degrees());
			let dom = WeakDom::new(InstanceBuilder::new("Camera")
				.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
				.with_property("FieldOfView", 100.0f32)
				.with_property("FieldOfViewMode", Enum::from_u32(index))
				.with_property("ViewportSize", Vector2::new(400.0, 200.0)));
			let saved = CameraSpec::Instance(CameraInstance::read(dom.root()).unwrap());
			for (w, h) in [(400, 200), (300, 200), (800, 400)] {
				let aspect = w as f32 / h as f32;
				let axis = if mode == "diagonal" { aspect.hypot(1.0) } else { aspect };
				let placed = spec.place(None, w, h);
				assert!((saved.place(None, w, h).fov - placed.fov).abs() < 1e-4);
				assert!(((placed.fov.to_radians() * 0.5).tan() * axis - tangent * extent).abs() < 1e-5, "{mode} {w}x{h}");
			}
		}
	}

	/// studio-automation: the scene board's camera/far-* pictures, the box beside each one's middle against the same scene at the
	/// origin (edges registered to a few hundredths of a pixel): 32-bit positions move it sideways or up by the order the
	/// camera's matrices are worked out in. With the general inverse the last two lie 0.8 and 2.6 pixels off.
	#[test]
	fn far_views_lie_where_the_recordings_have_them() {
		let (width, height) = (644.0f32, 404.0f32);
		let fov = 2.0 * (25.0f32.to_radians().tan() * height / 360.0).atan().to_degrees();
		let turn = glam::Mat3::from_rotation_y(20.0f32.to_radians());
		let corners = |at: Vec3| {
			let camera = look_at(at + Vec3::new(6.0, 4.0, 8.0), at + Vec3::new(0.0, 1.2, 0.0), fov, 0.1);
			let projected = camera.view_projection(width / height);
			std::array::from_fn::<glam::Vec2, 8, _>(|corner| {
				let side = |bit: usize| if corner >> bit & 1 == 1 { 1.0 } else { -1.0 };
				let point = turn * Vec3::new(side(0), 1.5 * side(1), side(2)) + (at + Vec3::new(-2.0, 1.5, 0.0));
				let clip = projected * point.extend(1.0);
				glam::Vec2::new(clip.x / clip.w * width, -clip.y / clip.w * height) * 0.5
			})
		};
		let near = corners(Vec3::ZERO);
		for (at, recorded) in [
			(Vec3::new(50_000.0, 0.0, 0.0), glam::Vec2::new(0.03, 0.01)),
			(Vec3::new(100_000.0, 0.0, 0.0), glam::Vec2::new(-0.15, 0.0)),
			(Vec3::new(100_000.0, 0.0, -100_000.0), glam::Vec2::new(-0.63, 0.01)),
			(Vec3::new(0.0, 1_000_000.0, 0.0), glam::Vec2::new(-0.02, -0.46)),
		] {
			let moved = corners(at).iter().zip(&near).map(|(far, near)| *far - *near).sum::<glam::Vec2>() / 8.0;
			assert!((moved - recorded).abs().max_element() < 0.45, "{at}: {moved} pixels, recorded {recorded}");
		}
	}

	#[test]
	fn a_direct_camera_keeps_its_field_of_view() {
		for fov in [0.5, 70.0, 130.0] {
			let spec = CameraSpec::LookAt { eye: [0.0, 0.0, 1.0], target: [0.0; 3], fov };
			assert_eq!(spec.place(None, 640, 360).fov, fov);
		}
	}

	#[test]
	fn a_framed_orbit_places_as_the_orbit_of_its_box() {
		let bounds = (Vec3::new(-3.0, 0.0, -1.0), Vec3::new(5.0, 4.0, 2.0));
		let orbit = CameraSpec::Orbit { yaw: 30.0, pitch: 20.0, distance: None, padding: 0.08, target: None, fov: 40.0 };
		let fitted = orbit.place(Some(bounds), 800, 600);
		// framed once, it stands where it would for that box whatever the scene's own bounds
		let framed = orbit.framing(bounds, 800, 600).place(Some((Vec3::splat(-100.0), Vec3::splat(100.0))), 800, 600);
		assert!(fitted.eye.distance(framed.eye) < 1e-4, "{:?} against {:?}", fitted.eye, framed.eye);
	}

	#[test]
	fn an_end_on_orbit_keeps_the_front_face_past_the_near_plane() {
		let orbit = |distance| CameraSpec::Orbit { yaw: 0.0, pitch: 0.0, distance, padding: 0.08, target: None, fov: 90.0 };
		for (depth, width) in [(1.0, 0.004), (20.0, 0.025), (60.0, 0.05)] {
			let half = Vec3::new(width, width * 0.5, depth);
			let bounds = (-half, half);
			let camera = orbit(None).place(Some(bounds), 400, 400);
			let frozen = orbit(None).framing(bounds, 400, 400).place(None, 400, 400);
			assert_eq!(camera.cframe_components(), frozen.cframe_components());
			let depth_at_face = camera.depth(Vec3::NEG_Z * depth);
			assert!((camera.near..camera.near + 1e-4).contains(&depth_at_face));
			for x in [-width, width] {
				for y in [-half.y, half.y] {
					let p = camera.view_projection(1.0) * Vec3::new(x, y, -depth).extend(1.0);
					assert!(p.z <= p.w && p.x.abs().max(p.y.abs()) <= 0.92 * p.w);
				}
			}
			// A caller can still place the eye inside the clipping distance.
			let fixed = orbit(Some(depth + width)).place(Some(bounds), 400, 400);
			assert!(fixed.depth(Vec3::NEG_Z * depth) < fixed.near);
		}
	}

	#[test]
	fn an_end_on_orbit_checks_the_sides_at_the_nearest_face() {
		// A distant target rounds the eye, as does a distant eye about a target at the origin.
		for (center, half, padding, fov, width) in [
			(Vec3::Z * 100_000.0, Vec3::new(0.049, 0.02, 20.0), 0.02, 90.0, 400),
			(Vec3::ZERO, Vec3::new(0.195, 0.1, 1_000_000.0), 0.08, 90.0, 400),
			(Vec3::X * 100_000.0, Vec3::new(0.015625, 0.25, 20.0), 0.08, 5.0, 20),
		] {
			let orbit = CameraSpec::Orbit { yaw: 0.0, pitch: 0.0, distance: None, padding, target: None, fov };
			let camera = orbit.place(Some((center - half, center + half)), width, 400);
			let clip = camera.view_projection(width as f32 / 400.0);
			for corner in [center - half, center + half, center + Vec3::new(half.x, half.y, -half.z)] {
				for p in [clip * corner.extend(1.0), clip * (corner - camera.eye).extend(0.0)] {
					assert!(p.z >= 0.0 && p.z <= p.w && p.w >= camera.near);
					assert!(p.x.abs().max(p.y.abs()) <= (1.0 - padding) * p.w);
				}
			}
		}
	}

	#[test]
	fn an_orbit_fits_the_box_even_when_a_one_stud_step_loses_its_yaw() {
		for pitch in [89.9, -89.9] {
			let orbit = CameraSpec::Orbit { yaw: 0.0, pitch, distance: None, padding: 0.125, target: None, fov: 90.0 };
			for center in [Vec3::ZERO, Vec3::Z * 100_000.0] {
				// Long in each direction, then small enough for the final eye to round to the vertical.
				for half in [Vec3::new(1.0, 1.0, 16.0), Vec3::new(16.0, 1.0, 1.0), Vec3::new(0.5, 0.125, 0.125), Vec3::new(0.125, 0.125, 0.5)] {
					let bounds = (center - half, center + half);
					let camera = orbit.place(Some(bounds), 800, 400);
					let clip = camera.view_projection(2.0);
					let mut extent = 0.0f32;
					for x in [-half.x, half.x] {
						for y in [-half.y, half.y] {
							for z in [-half.z, half.z] {
								let point = clip.project_point3(center + Vec3::new(x, y, z));
								extent = extent.max(point.x.abs()).max(point.y.abs());
							}
						}
					}
					assert!((extent - 0.875).abs() < 0.01, "{center:?} {half:?} at {pitch}: {extent}");
				}
			}
		}
	}

	#[test]
	fn an_orbit_checks_the_placed_eye_when_rounding_changes_its_yaw() {
		for (yaw, pitch, z, half, width) in [
			(120.0, 89.99, 10_000.0, Vec3::new(16.0, 1.0, 1.0), 200),
			(15.0, 89.9, 1_000_000.0, Vec3::new(8.0, 1.0, 0.125), 800),
			(45.0, 89.9, 100_000.0, Vec3::new(8.0, 1.0, 0.125), 400),
			(60.0, -89.9, 100_000.0, Vec3::new(8.0, 1.0, 0.125), 200),
		] {
			let center = Vec3::Z * z;
			let bounds = (center - half, center + half);
			let orbit = CameraSpec::Orbit { yaw, pitch, distance: None, padding: 0.08, target: None, fov: 70.0 };
			let camera = orbit.place(Some(bounds), width, 400);
			let framed = orbit.framing(bounds, width, 400).place(None, width, 400);
			assert_eq!(camera.cframe_components(), framed.cframe_components());
			let clip = camera.view_projection(width as f32 / 400.0);
			let mut extent = 0.0f32;
			for x in [-half.x, half.x] {
				for y in [-half.y, half.y] {
					for z in [-half.z, half.z] {
						let p = clip * (center + Vec3::new(x, y, z)).extend(1.0);
						assert!(p.w >= camera.near);
						extent = extent.max(p.x.abs().max(p.y.abs()) / p.w);
					}
				}
			}
			assert!((extent - 0.92).abs() < 0.01, "{center:?} at {yaw}: {extent}");
		}
	}

	#[test]
	fn a_refit_that_restores_yaw_uses_the_closer_fitting_eye() {
		let center = Vec3::Z * 100_000.0;
		let half = Vec3::new(2.5, 0.125, 0.125);
		let orbit = CameraSpec::Orbit { yaw: 0.0, pitch: 89.9, distance: None, padding: 0.08, target: None, fov: 70.0 };
		let camera = orbit.place(Some((center - half, center + half)), 800, 400);
		// At 2.3 studs the Z offset survives and the whole box fits. A vertical refit alone backs up to 4.
		assert!(camera.eye.distance(center) <= 2.3);
		let point = camera.view_projection(2.0).project_point3(center + half);
		assert!(point.x.abs().max(point.y.abs()) <= 0.92);
	}

	#[test]
	fn a_distant_fitted_orbit_moves_off_its_target() {
		let center = Vec3::splat(1_000_000.0);
		let bounds = Some((center, center));
		let orbit = |distance| CameraSpec::Orbit { yaw: 45.0, pitch: 35.264, distance, padding: 0.08, target: None, fov: 70.0 };
		let camera = orbit(None).place(bounds, 800, 400);
		assert!(camera.depth(center) >= camera.near);
		assert_eq!(orbit(Some(0.05)).place(bounds, 800, 400).eye, center);
	}

	fn components(spec: CameraSpec) -> [f32; 12] {
		spec.place(None, 640, 360).cframe_components()
	}

	fn near(got: [f32; 12], want: [f32; 12]) -> bool {
		got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-5)
	}

	/// A look-at camera is a client's `CFrame.lookAt`, also when it looks nearly or exactly straight down or up: the
	/// rotation `CFrame.lookAt` gives in Studio 0.747 (r-engine's datatype tests: from the origin to (0, 10, 0),
	/// `0 0 0 0 1 -0 0 -0 -1 -1 0 -0`), and the board's view from 0.01 studs off the vertical (`grazing/tile-*`,
	/// `shapes/*-top`), whose frames r-object drew turned a quarter.
	#[test]
	fn a_look_at_camera_is_the_clients_cframe_look_at() {
		let look = |eye: [f32; 3], target: [f32; 3]| components(CameraSpec::LookAt { eye, target, fov: 50.0 });
		assert!(near(look([0.0, 0.0, 0.0], [0.0, 10.0, 0.0]), [0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -1.0, -1.0, 0.0, 0.0]));
		// straight down: right (look x X).Unit = +Z, up +X
		assert!(near(look([0.0, 10.0, 0.0], [0.0, 0.0, 0.0]), [0.0, 10.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0]));
		// 0.01 studs off the vertical from 10 up: right -Z, up -X (the frame's top is -X, its right -Z)
		let above = look([0.01, 10.0, -60.0], [0.0, 0.0, -60.0]);
		let (right, up) = ([above[3], above[6], above[9]], [above[4], above[7], above[10]]);
		assert!((right[2] + 1.0).abs() < 1e-5 && right[0].abs() < 1e-5, "right {right:?}");
		assert!((up[0] + 1.0).abs() < 1e-5 && up[2].abs() < 1e-5, "up {up:?}");
		// off the vertical: right (look x Y).Unit, up right x look
		let oblique = look([7.0, 6.0, 9.0], [0.0, 1.5, 0.0]);
		let forward = (Vec3::new(0.0, 1.5, 0.0) - Vec3::new(7.0, 6.0, 9.0)).normalize();
		let right = forward.cross(Vec3::Y).normalize();
		assert!(right.distance(Vec3::new(oblique[3], oblique[6], oblique[9])) < 1e-6);
		assert!(right.cross(forward).distance(Vec3::new(oblique[4], oblique[7], oblique[10])) < 1e-6);
	}

	/// A look-at camera clips at a client's near plane however near its target: a face 0.036 studs in front of the eye
	/// is not drawn (the board's `camera/near-plane-0.1`, 6.1 studs from its target), nor any point nearer than 0.1
	#[test]
	fn a_look_at_camera_clips_at_the_clients_near_plane() {
		for (eye, target) in [([-2.0, 1.5, 1.1], [-2.0, 1.5, -5.0]), ([6.0, 4.0, 8.0], [0.0, 1.2, 0.0]), ([0.0, 0.0, 0.0], [0.0, 0.0, -0.5])] {
			let camera = CameraSpec::LookAt { eye, target, fov: 70.0 }.place(None, 640, 360);
			assert_eq!(camera.near, CLIENT_NEAR, "from {eye:?} to {target:?}");
			// 0.05 studs ahead of the eye is in front of the near plane: clip z past w (reversed Z: depth above 1)
			let ahead = camera.eye + (Vec3::from(target) - camera.eye).normalize() * 0.05;
			let clip = camera.view_projection(640.0 / 360.0) * ahead.extend(1.0);
			assert!(clip.z > clip.w, "a point 0.05 studs ahead from {eye:?} is drawn (depth {})", clip.z / clip.w);
		}
	}

	/// An orbit looking nearly straight down keeps its yaw: the frame's up is the way it looks, as at any other pitch
	#[test]
	fn an_orbit_from_nearly_above_keeps_its_yaw() {
		let bounds = Some((Vec3::splat(-1.0), Vec3::splat(1.0)));
		for (yaw, pitch) in [(30.0f32, 88.0f32), (120.0, 89.5), (-75.0, 87.0)] {
			let camera = CameraSpec::Orbit { yaw, pitch, distance: Some(10.0), padding: 0.08, target: None, fov: 50.0 }.place(bounds, 640, 360);
			let up = Vec3::from(camera.world.matrix3.y_axis);
			// the orbit stands at (sin yaw, -cos yaw) of the centre, so the frame's up points the other way
			let away = Vec3::new(-yaw.to_radians().sin(), 0.0, yaw.to_radians().cos());
			assert!(up.dot(away) > 0.99, "yaw {yaw} pitch {pitch}: up {up:?}");
		}
	}
}
