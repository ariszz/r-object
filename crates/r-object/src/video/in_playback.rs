//! What the crate `playback` has of `video`, which itself is in `video`

use super::*;
use glam::Vec3;
use serde::Deserialize;
use serde::Serialize;

/// One key of a camera track: from `at` (seconds of the playback) the camera is this Roblox CFrame
/// (position, then the rotation by rows) with this vertical field of view.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct CameraKey {
	pub at: f32,
	pub cframe: [f32; 12],
	#[serde(default = "crate::render::camera::default_fov", deserialize_with = "camera_fov")]
	pub fov: f32,
}

impl CameraKey {
	/// A NaN field of view becomes `before`, the one the camera had. What it holds now.
	#[doc(hidden)]
	pub fn hold_fov(&mut self, before: f32) -> f32 {
		if self.fov.is_nan() {
			self.fov = before;
		}
		self.fov
	}
}

/// A camera key's field of view: a number, or `"inf"` or `"-inf"` as Roblox clamps them, or `"nan"`
/// ([`CameraKey::hold_fov`]).
fn camera_fov<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<f32, D::Error> {
	let value = serde_json::Value::deserialize(deserializer)?;
	let number = crate::scene::nonfinite::number(&value).ok_or_else(|| serde::de::Error::custom(format!("a camera key's fov is a number, not {value}")))?;
	Ok(crate::scene::nonfinite::field_of_view(number as f32))
}

/// Roblox's default `Camera.CFrame` (`(0, 20, 20)` looking toward the origin), read from the
/// reflection database with the exact `CFrame.lookAt((0, 20, 20), (0, 0, 0))` fallback.
pub fn default_camera_cframe() -> [f32; 12] {
	let db = crate::scene::props::database();
	if let Some(desc) = db.classes.get("Camera")
		&& let Some(rbx_dom_weak::types::Variant::CFrame(cf)) = db.find_default_property(desc, "CFrame").or_else(|| db.find_default_property(desc, "CoordinateFrame"))
	{
		let p = cf.position;
		let m = cf.orientation;
		return [p.x, p.y, p.z, m.x.x, m.x.y, m.x.z, m.y.x, m.y.y, m.y.z, m.z.x, m.z.y, m.z.z];
	}
	let s = std::f32::consts::FRAC_1_SQRT_2;
	[0.0, 20.0, 20.0, 1.0, 0.0, 0.0, 0.0, s, s, 0.0, -s, s]
}

/// Whether `key` matches Roblox's default camera (`(0, 20, 20)` looking at the origin, `fov = 70`),
/// within `1e-3` to absorb recording float rounding.
pub fn is_default_camera_key(key: &CameraKey) -> bool {
	let default_cf = default_camera_cframe();
	let default_fov = crate::render::camera::default_fov();
	(key.fov - default_fov).abs() <= 1e-3 && key.cframe.iter().zip(default_cf).all(|(a, b)| (a - b).abs() <= 1e-3)
}

/// Maximum timestamp (seconds) for the second camera key when treating a leading engine-default
/// `(0, 20, 20)` key at `t = 0` as a frame-0 recording artifact (~1.5 frames at 60 Hz: catches
/// `1/60 s ≈ 0.0167 s` plus jitter, while keeping intentional opening shots that switch later).
const DEFAULT_CAMERA_SKIP_WINDOW: f32 = 0.025;

/// Sorts a camera track in time order and, unless `keep_default` is set, drops a leading
/// engine-default camera key at `t = 0` when the next key arrives within one frame
/// (`<= 0.025 s`, matching `r-engine` recording Roblox's unpositioned `(0, 20, 20)` camera on frame 0
/// before scripts set `Workspace.CurrentCamera` on frame 1). Single-key tracks, explicitly
/// authored keys, and tracks that stay on the default camera past the opening frame stay
/// unchanged. Returns `(keys, skipped_default)`.
pub fn normalize_camera_track(mut keys: Vec<CameraKey>, keep_default: bool) -> (Vec<CameraKey>, bool) {
	keys.sort_by(|a, b| a.at.total_cmp(&b.at));
	let skip = !keep_default
		&& keys.len() >= 2
		&& keys[0].at.abs() <= 1e-4
		&& keys[1].at > keys[0].at + 1e-4
		&& keys[1].at <= DEFAULT_CAMERA_SKIP_WINDOW
		&& is_default_camera_key(&keys[0]);
	if skip {
		keys.remove(0);
	}
	let mut fov = crate::render::camera::default_fov();
	for key in &mut keys {
		fov = key.hold_fov(fov);
	}
	(keys, skip)
}

/// The track's camera at a moment, and the moment the world is drawn at with it (`time` itself but at a
/// cut). A recording keys the game camera on the frames it moved in (r-engine's camera.json) and a moving
/// part on the same frames, and a part's motion is drawn lerped between its keys (scene::playback). So a
/// key holds until the world update before the next one (`frames`, the playback's, else every 1/60 s),
/// and over that update the camera goes on to the next key as a part does: position lerped, rotation
/// slerped ([`scene::playback::between`]), field of view lerped. A camera a script puts at a part every
/// frame (a cutscene's camera rig, `CurrentCamera.CFrame = Rig.Camera.CFrame`) then stays inside the part
/// at a moment between two recorded frames too, where Roblox draws none of the part (its faces turn their
/// backs to the camera). Held there while the part went on, it was drawn up to a frame behind the part: a
/// clip whose frames fell 0.33 ms before the recording's (its start trimmed to 0.683 s) showed a 1-stud
/// camera part moving 3 studs a frame as a grey square over a third of the view.
///
/// A cut ([`cuts_to`]: a change of shot, the game's camera given back after a cutscene) is not lerped
/// through: over the update before it the camera holds its key and the world is drawn at that update, the
/// frame Roblox showed then. Lerped, the view between two shots met the world of the frame before (the
/// next shot early, under the Lighting of the one it left); held over a world drawn at `time`, the camera
/// rig's part, gone on with the cut, could show in the shot it left.
/// Before the first key, the first; after the last, the last; keys in any order.
pub fn track_camera(track: &[CameraKey], time: f32, frames: Option<&[f32]>) -> (CameraSpec, f32) {
	let held = |key: &CameraKey| CameraSpec::CFrame { components: key.cframe, fov: key.fov, near: None };
	let mut keys: Vec<&CameraKey> = track.iter().collect();
	keys.sort_by(|a, b| a.at.total_cmp(&b.at));
	let next = keys.partition_point(|key| key.at <= time + 1e-4);
	if next == 0 || next == keys.len() {
		return (held(keys[next.saturating_sub(1)]), time);
	}
	let (before, after) = (keys[next - 1], keys[next]);
	let from = scene::playback::update_before(frames, after.at).max(before.at);
	if time <= from || after.at - from <= 1e-6 || (before.cframe == after.cframe && before.fov == after.fov) {
		return (held(before), time);
	}
	if cuts_to(&keys, next, frames) {
		return (held(before), from);
	}
	let alpha = (time - from) / (after.at - from);
	let pose = scene::playback::between(&scene::playback::cframe_transform(&before.cframe), &scene::playback::cframe_transform(&after.cframe), alpha);
	(CameraSpec::CFrame { components: scene::playback::transform_cframe(&pose), fov: before.fov + (after.fov - before.fov) * alpha, near: None }, time)
}

/// How far a camera must jump in one update, and how many times further than it moves in the updates on
/// either side, to cut: in studs, and in degrees turned. A cutscene's shots change by 27 to 104 studs
/// with the camera still on both sides; its camera moves up to 17 studs an update with 8 the next. A
/// cut found where there is none draws that update's frame as recorded, as Roblox showed it.
const CUT_STUDS: f32 = 1.0;
const CUT_DEGREES: f32 = 10.0;
const CUT_RATIO: f32 = 4.0;

/// Whether the camera cuts to `keys[index]` (keys in time order): it gets there from the key before in
/// one update by more than [`CUT_STUDS`] or [`CUT_DEGREES`], and by more than [`CUT_RATIO`] times what
/// it moved or turned in the update before and the one after.
fn cuts_to(keys: &[&CameraKey], index: usize, frames: Option<&[f32]>) -> bool {
	let step = |a: &CameraKey, b: &CameraKey| {
		let (a, b) = (scene::playback::cframe_transform(&a.cframe), scene::playback::cframe_transform(&b.cframe));
		let (ra, rb) = (glam::Quat::from_mat3a(&a.matrix3).normalize(), glam::Quat::from_mat3a(&b.matrix3).normalize());
		(Vec3::from(a.translation).distance(Vec3::from(b.translation)), ra.angle_between(rb).to_degrees())
	};
	let (before, after) = (keys[index - 1], keys[index]);
	let (moved, turned) = step(before, after);
	let from = scene::playback::update_before(frames, after.at);
	// a key is where the camera got to in the update before it: it moved in the update before the cut's
	// only when the key before ends that update, and in the one after only when the next key ends it
	let ahead = keys.get(index + 1).filter(|next| scene::playback::update_before(frames, next.at) <= after.at + 1e-4);
	let around = [(index >= 2 && (before.at - from).abs() <= 1e-4).then(|| step(keys[index - 2], before)), ahead.map(|next| step(after, next))];
	let (most_moved, most_turned) = around.into_iter().flatten().fold((0.0f32, 0.0f32), |(m, t), (moved, turned)| (m.max(moved), t.max(turned)));
	(moved > CUT_STUDS && moved > CUT_RATIO * most_moved) || (turned > CUT_DEGREES && turned > CUT_RATIO * most_turned)
}
