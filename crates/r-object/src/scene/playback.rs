//! Playback: an effect at a moment of its timeline (notes/render.md "Playback"). Time 0 is when the
//! effect is placed in the world (an attack clones its effects then); `time` is the moment drawn.
//! Actions emit particles, enable and disable emitters, trails, beams and lights, change TimeScale
//! and set properties at given times; tweens interpolate properties; motion moves parts, models and
//! attachments along keyframed CFrames. The state at `time` is applied to the model before its scene
//! is extracted ([`Resolved::apply_state`]); then trails get the points their attachments left and
//! emitters the particles they emitted, when and where ([`Resolved::apply_history`]).


use anyhow::{Context, Result, bail};
use glam::{Affine3A, Vec3};
use rayon::prelude::*;
use rbx_dom_weak::Instance;
use rbx_dom_weak::types::{Ref, Variant, VariantType};
use serde::{Deserialize, Serialize};

use super::nonfinite;
use super::load::Document;
use super::trails::{Laid, Lay, Laying, TrailPoint, oldest_within};
use super::{Scene, props, turns};
use crate::render::particles::in_scene::{LONGEST_LIFE, expired};
use flown::{Flown, Run};

#[doc(hidden)]
pub use r_object_scene::scene::playback::in_scene;
pub(crate) use in_scene::skewed;
pub use in_scene::{Action, Birth, Births, Change, Emit, Motion, MotionKey, Tween, TweenKey, resolve};

/// Studio's rendered frames come at 60 a second: trails take a point and the world updates once a
/// frame (the capture Studio's RenderStepped, 58-60 a second in edit mode).
pub const FRAME_RATE: f32 = 60.0;

/// The most of a frame's step that counts towards Rate emission in that frame (the rest counts with
/// the next one; particle-rate-start).
const EMISSION_STEP: f32 = 1.0 / 60.0;

/// How close a tween's steps must come to its delay or its iteration's length to reach it: the f32
/// times of frames a minute or more into a playback are several microseconds off their 1/60 s grid,
/// and an exact multiple of a frame (a delay of 0.25 s, 15 frames) must end on its frame. Also how far
/// after a moment drawn a frame may come and still be drawn ([`drawn_through`]).
const FRAME_SLACK: f32 = 1e-4;

/// One unit in the last decimal place of a recorded event or key time.
const KEY_SLACK: f32 = 1e-5;
/// A playback without recorded frames lists its frames up to the end of the minute after the moment drawn, no further for a
/// later event: a clip resolves it again once a minute then.
const MINUTE: f32 = 60.0;
/// The latest moment drawn without recorded frames and the longest prewarm, in seconds (ten days): the frames before a moment
/// are all listed.
const LONGEST: f32 = 864_000.0;

/// How far a Rate emitter's count must pass a whole particle before it emits one. A client's frames are
/// never exactly 1/60 s apart, and of 134 particles due on a frame 75 came in it and 59 in the next
/// (recording live-1 of 2026-12-24: Rates 1 to 60 switched on and read off by the height each particle had
/// risen to), so no recording tells which side a count exactly on a whole particle falls. r-object takes the
/// next frame.
const RATE_WHOLE: f64 = 1e-9;

/// The most particles one step's births are listed for, and the most a [`RateScan`] holds: twice what an emitter draws from.
const RATE_HELD: usize = 8192;

/// How many whole particles a Rate emitter's `count` emits, and the count left: what taking 1 off for as long as it is past a whole one
/// ([`RATE_WHOLE`]) gives, to the bit. A count past 2^53, up to which f64 has every whole number, is taken as 2^53.
fn whole_particles(count: f64) -> (u64, f64) {
	if count.is_nan() || count <= 1.0 + RATE_WHOLE {
		return (0, count);
	}
	let count = count.min((1u64 << 53) as f64);
	let whole = count.floor() - 1.0;
	let left = count - whole;
	if left > 1.0 + RATE_WHOLE { (whole as u64 + 1, left - 1.0) } else { (whole as u64, left) }
}

/// A frame's step of particle time `step` (its wall step `wall`) as Rate emission counts it: the part
/// that counts in that frame (at most 1/60 s of wall time's worth) and the rest, which counts with the
/// next frame (particle-rate-start), 4/60 s of a frame in all: what is longer is lost to Rate (client 0.751, frames held
/// to a length: Rate 40 gave 39 a second at 33 and 40 ms a frame, and 2.6 to 2.7 a frame at 100, 150 and 250 ms), while
/// the particles age by all of it. Steps within 0.1 ms of 1/60 s are a 60-frames-a-second grid's and
/// count exactly 1/60 s: the f32 times of a long playback are a few microseconds apart from their frames,
/// which would decide a whole particle reached exactly (Rate 60, 30, 20...) one way or the other.
fn emission_step(step: f32, wall: f32) -> (f64, f64) {
	const STEP: f64 = 1.0 / 60.0;
	let snap = |value: f64| if (value - STEP).abs() < 1e-4 { STEP } else { value };
	let (step, wall) = (snap(f64::from(step)), snap(f64::from(wall)));
	let share = |steps: f64| step * (steps * STEP / wall.max(1e-6)).min(1.0);
	let counted = share(1.0);
	(counted, share(4.0) - counted)
}

/// The least of the effects' level of detail (crate::render::distance_lod) a trail's MinLength is divided by:
/// from 955 studs on Studio's trails spaced their points ten times MinLength (trail-lod).
const TRAIL_LOD_FLOOR: f32 = 0.1;

#[doc(hidden)]
pub use super::trails::TRAIL_HELD;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Playback {
	/// The moment drawn, seconds after the start.
	#[serde(default)]
	pub time: f32,
	/// What happens when (any order).
	#[serde(default)]
	pub actions: Vec<Action>,
	/// Properties interpolated over time.
	#[serde(default)]
	pub tweens: Vec<Tween>,
	/// Parts, models and attachments moving along keyframed CFrames.
	#[serde(default)]
	pub motion: Vec<Motion>,
	/// When the world updates, seconds after the start (Studio's rendered frames, as a capture
	/// recorded them): trails take a point at each, and every event happens at the first of them at
	/// or after its time. Default: every 1/60 s from 0.
	#[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "some_frames")]
	pub frames: Option<Vec<f32>>,
	/// Emitters and trails enabled in the file have been running this many seconds at time 0
	/// (default 0: they start at 0, as an effect cloned into the world does).
	#[serde(default)]
	pub prewarm: f32,
	/// A recording of play (an engine emulator's `r-engine record`): drawn as a running game draws it
	/// ([`super::Scene::play`]).
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub play: bool,
	/// The format a recording was made in (r-engine's `playbackVersion`; its docs/cli.md says what each number means): None is
	/// version 1. From 2 on a character's body parts hold in their Color what its BodyColors wrote ([`super::load::Document::format`]).
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub playback_version: Option<u32>,
	/// The camera the playback was watched through (a recording's camera track: `r-object video
	/// --camera-track` gives it), each key from its moment until the next: Studio updates only the
	/// emitters it could draw, so one out of that camera's view gives no particles, and those it has go on ageing ([`ViewerKey`]).
	/// Empty: every emitter runs all along.
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub viewer: Vec<ViewerKey>,
	/// What the game had `ContentProvider:PreloadAsync` load while it stood in the world, by path, with all under it: a client then holds its
	/// pictures whole and not as large as they are seen (a desktop timeline's `loading`; nothing else reads it).
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub preloaded: Vec<String>,
	/// Where the picture is drawn from when there is no `viewer` (a still's camera): trails space their
	/// points by their distance from it ([`Resolved::apply_history`]). None: as from up close.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub trail_eye: Option<[f32; 3]>,
	/// What kind of device the recorded client ran on (a recording's `summary.json` beside its playback: its client
	/// profile's `device.kind`), `None` when the recording does not say (a desktop's: [`super::chrome::Device`]).
	#[serde(skip)]
	pub device: Option<String>,
	/// Draws every emitter's random stream anew, as another cast of the same effect would show (how far
	/// one draw strays from another: notes/render.md "Particles"); empty: the streams of every other render.
	/// In the job, not the environment, so it reaches whichever service runs it.
	#[serde(default, skip_serializing_if = "String::is_empty")]
	pub salt: String,
	/// What a client's graphics level leaves of the streams in the viewer's view (none: all of them). An estimate's, for its own
	/// preset: no recording says it.
	#[serde(skip)]
	#[doc(hidden)]
	pub streams: Option<StreamShare>,
}

/// How a client's graphics level thins its particles: it makes room for so many of what the emitters in the view would hold together by
/// their Rate and Lifetime, and cuts the births of every stream by a share that falls with its distance (notes/cost.md "Effects"). An
/// Emit gives all it was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct StreamShare {
	/// The particles it makes room for.
	pub room: f64,
}

impl StreamShare {
	/// What a stream so many studs from the camera counts for, against one at it: 0.85 at 100 studs and nothing from 410.
	fn weight(distance: f32) -> f64 {
		let distance = f64::from(distance);
		if distance <= 100.0 { 1.0 - 0.0015 * distance } else { (0.85 * (410.0 - distance) / 310.0).max(0.0) }
	}

	/// The share a stream at the camera keeps of its births among `streams`, each what it would hold and its distance in studs:
	/// infinite where there is room for them all. What the near ones can't use of theirs goes to the others, and one at the camera
	/// keeps a tenth however many there are.
	pub fn at_camera(self, streams: &[(f64, f32)]) -> f64 {
		if streams.iter().map(|stream| stream.0).sum::<f64>() <= self.room {
			return f64::INFINITY;
		}
		let mut share = 0.0;
		loop {
			let (mut whole, mut weighed) = (0.0, 0.0);
			for &(stock, distance) in streams {
				let weight = Self::weight(distance);
				if share * weight >= 1.0 {
					whole += stock;
				} else {
					weighed += stock * weight;
				}
			}
			let next = (self.room - whole) / weighed;
			// (no more of them are whole, or only those that count for nothing are not)
			if !next.is_finite() || next <= share {
				return share.max(0.1);
			}
			share = next;
		}
	}

	/// The share a stream so far from the camera keeps where one at it keeps `at_camera`: a fiftieth at least.
	pub fn at(at_camera: f64, distance: f32) -> f64 {
		if at_camera.is_finite() { (at_camera * Self::weight(distance)).clamp(0.02, 1.0) } else { 1.0 }
	}

	/// Crowding leaves at least two births a second, or the whole stream if it asks for fewer.
	pub fn for_rate(share: f64, rate: f64) -> f64 {
		if share >= 1.0 || rate <= 2.0 { 1.0 } else { share.max(2.0 / rate) }
	}
}

/// One key of the camera a playback was watched through: from `at` the camera stands at this Roblox
/// CFrame (x, y, z and the rotation's rows), with this vertical field of view (degrees) and the view's
/// width over its height.
///
/// Studio does not update an emitter it does not draw (particle-offscreen: Rate columns and a burst
/// started while the camera looked the other way for 3 s show, once it is back, a column grown from
/// the emitter since then and the burst still a heap at the emitter, at 0.1, 0.5 and 1.5 s). As it comes
/// back into view one step takes it through all the time it was out: what it had goes on by that much, by the
/// TimeScale it has then, and Rate has nothing to give for it (client 0.751: a burst with a Lifetime of 3 s seen for
/// half a second lived on for 2.4, 2.3, 2.2, 1.7 and 0 s after 0.1, 0.25, 0.5, 1 and 2 s of looking away, in
/// place and with its part gone from it alike, and a stream of a second's Lifetime came back with what was
/// left of it; particle-offscreen's column watched for 1.5 s, unseen for 1 s and given TimeScale 0 as the camera came back
/// held its 1.5 s, no gap at its foot). An emitter 2 studs past the view's edge sending its particles across it runs. What counts is
/// the box it is culled by ([`super::particles::Way`]; client 0.751, three seconds beside the view: one 10
/// studs past the edge whose particles fly 40 along it gives nothing, one 70 past whose particles Drag stops
/// at 48 runs, for its box reaches 166; particle-offscreen-reach: emitters 1, 5 and 10 studs past the edge
/// whose particles fly 15 studs in their life run, one 20 studs past does not, and one 20 studs past whose
/// particles fly 30 does). One behind a wall runs. A cutscene
/// that builds its scene away from the camera and runs its emitters while it loads (one ran six seconds
/// so in Studio) shows them starting as its camera arrives.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ViewerKey {
	pub at: f32,
	pub cframe: [f32; 12],
	pub fov: f32,
	pub aspect: f32,
}

/// Precomputed camera frustum parameters for [`ViewerKey::sees`], hoisting `tan()` and `sqrt()` out of
/// per-emitter loops.
#[derive(Clone, Copy, Debug)]
struct PreparedViewer {
	eye: Vec3,
	/// The normals of the view's four sides and its near plane, into it, of length 1.
	planes: [Vec3; 5],
}

impl PreparedViewer {
	fn of(key: &ViewerKey) -> Self {
		let c = &key.cframe;
		let eye = Vec3::new(c[0], c[1], c[2]);
		let right = Vec3::new(c[3], c[6], c[9]);
		let up = Vec3::new(c[4], c[7], c[10]);
		let back = Vec3::new(c[5], c[8], c[11]);
		let half_height = (key.fov.clamp(1.0, 179.0).to_radians() * 0.5).tan();
		let half_width = half_height * key.aspect.max(1e-3);
		let (across, down) = (back * -half_width, back * -half_height);
		Self { eye, planes: [across - right, across + right, down - up, down + up, -back].map(Vec3::normalize_or_zero) }
	}

	/// How far a box (its least and greatest corner) reaches past the side of the view it reaches least past, in studs: above 0 some
	/// of it is in the view (its four sides and its near plane). So far, at least, it has to move or grow for that to change.
	#[inline]
	fn depth_in(&self, (low, high): (Vec3, Vec3)) -> f32 {
		if !(low.is_finite() && high.is_finite()) {
			return f32::INFINITY;
		}
		let (offset, half) = ((low + high) * 0.5 - self.eye, (high - low) * 0.5);
		self.planes.iter().map(|plane| plane.dot(offset) + plane.abs().dot(half)).fold(f32::INFINITY, f32::min)
	}

	#[inline]
	fn sees(&self, bounds: (Vec3, Vec3)) -> bool {
		self.depth_in(bounds) > 0.0
	}
}

impl ViewerKey {
	/// Whether some of a box is in this camera's view.
	#[doc(hidden)]
	pub fn sees(&self, bounds: (Vec3, Vec3)) -> bool {
		PreparedViewer::of(self).sees(bounds)
	}
}

/// TweenService's easing (`Enum.EasingStyle`, `Enum.EasingDirection`) of a 0..1 fraction.
pub fn ease(alpha: f32, style: Option<&str>, direction: Option<&str>) -> f32 {
	let t = alpha.clamp(0.0, 1.0);
	let ease_in = |t: f32| -> f32 {
		match style.unwrap_or("Linear") {
			"Sine" => 1.0 - (t * std::f32::consts::FRAC_PI_2).cos(),
			"Quad" => t * t,
			"Cubic" => t * t * t,
			"Quart" => t.powi(4),
			"Quint" => t.powi(5),
			"Exponential" => {
				if t <= 0.0 {
					0.0
				} else {
					2f32.powf(10.0 * t - 10.0)
				}
			}
			"Circular" => 1.0 - (1.0 - t * t).max(0.0).sqrt(),
			"Back" => 2.70158 * t * t * t - 1.70158 * t * t,
			// not Penner's (period 0.3): Studio's GetValue is sin(13π/2·t)·2^(10(t−1)), a period of 4/13
			"Elastic" => {
				if t <= 0.0 || t >= 1.0 {
					t
				} else {
					(6.5 * std::f32::consts::PI * t).sin() * 2f32.powf(10.0 * t - 10.0)
				}
			}
			"Bounce" => 1.0 - bounce_out(1.0 - t),
			_ => t,
		}
	};
	match direction.unwrap_or("Out") {
		"In" => ease_in(t),
		"InOut" => {
			if t < 0.5 {
				ease_in(2.0 * t) * 0.5
			} else {
				1.0 - ease_in(2.0 - 2.0 * t) * 0.5
			}
		}
		_ => 1.0 - ease_in(1.0 - t),
	}
}

fn bounce_out(t: f32) -> f32 {
	let (n, d) = (7.5625, 2.75);
	if t < 1.0 / d {
		n * t * t
	} else if t < 2.0 / d {
		let t = t - 1.5 / d;
		n * t * t + 0.75
	} else if t < 2.5 / d {
		let t = t - 2.25 / d;
		n * t * t + 0.9375
	} else {
		let t = t - 2.625 / d;
		n * t * t + 0.984375
	}
}

/// [`resolve`] for many paths of one document: each parent's children by name indexed at its first
/// lookup, each path found once (a cutscene's 17,000 actions name parts in a folder of 3,000: a scan
/// of the folder per action took a second a document).
#[doc(hidden)]
pub struct Paths<'d> {
	document: &'d Document,
	cache: std::cell::RefCell<PathCache>,
}

/// What [`Paths`] has found: each parent's children by name, and each path (a live scene keeps it from take to take
/// while no instance comes: [`live`]).
#[derive(Default)]
struct PathCache {
	children: std::collections::HashMap<Ref, std::collections::HashMap<String, Vec<Ref>>>,
	found: std::collections::HashMap<String, Vec<Ref>>,
}

impl<'d> Paths<'d> {
	#[doc(hidden)]
	pub fn new(document: &'d Document) -> Self {
		Self::with(document, PathCache::default())
	}

	fn with(document: &'d Document, cache: PathCache) -> Self {
		Self { document, cache: std::cell::RefCell::new(cache) }
	}

	fn into_cache(self) -> PathCache {
		self.cache.into_inner()
	}

	fn known(&self, path: &str) -> bool {
		super::load::trim_path(path).is_empty() || self.cache.borrow().found.contains_key(path)
	}

	/// What `path` names, as [`resolve`] finds it.
	fn get(&self, path: &str) -> Result<Vec<Ref>> {
		if let Some(found) = self.cache.borrow().found.get(path) {
			return Ok(found.clone());
		}
		let document = self.document;
		if super::load::trim_path(path).is_empty() {
			return Ok(document.roots.clone());
		}
		let segments = super::load::steps_in(&document.dom, path)?;
		let mut current = vec![document.dom.root_ref()];
		for segment in &segments {
			let mut next = Vec::new();
			for &referent in &current {
				let Some(instance) = document.dom.get_by_ref(referent) else {
					continue;
				};
				if segment == "*" {
					next.extend(instance.children().iter().copied());
					continue;
				}
				let mut cache = self.cache.borrow_mut();
				let by_name = cache.children.entry(referent).or_insert_with(|| {
					let mut by_name: std::collections::HashMap<String, Vec<Ref>> = std::collections::HashMap::new();
					for &child in instance.children() {
						if let Some(child_instance) = document.dom.get_by_ref(child) {
							by_name.entry(child_instance.name.clone()).or_default().push(child);
						}
					}
					by_name
				});
				if let Some(named) = by_name.get(segment.as_str()) {
					next.extend(named.iter().copied());
				}
			}
			// a name that is not there is a mistake; every child of what has none is nothing
			if next.is_empty() && segment != "*" {
				bail!("playback: no instance {path:?} ({segment:?} not found)");
			}
			current = next;
		}
		self.cache.borrow_mut().found.insert(path.to_string(), current.clone());
		Ok(current)
	}

	/// An action's new parent: the first instance at `path`, or none for "" and "nil".
	fn parent(&self, path: &str) -> Result<Ref> {
		let path = super::load::trim_path(path);
		if path.is_empty() || path == "nil" {
			return Ok(Ref::none());
		}
		self.get(path)?.first().copied().with_context(|| format!("playback: no parent {path:?}"))
	}
}

/// Read the seed before parent actions can change an emitter's path or its place
/// among same-named children. A live recording can gain either the emitter or
/// the action after it starts.
fn keep_emitter_seeds(file: &Document, parents: &std::collections::HashMap<Ref, usize>, effects: impl Iterator<Item = Ref>, seeds: &mut std::collections::HashMap<Ref, u64>) {
	if parents.is_empty() {
		return;
	}
	for id in effects {
		let Some(instance) = file.dom.get_by_ref(id).filter(|instance| instance.class == "ParticleEmitter") else { continue };
		if seeds.contains_key(&id) {
			continue;
		}
		let Some(parent) = file.dom.get_by_ref(instance.parent()) else { continue };
		let together = std::iter::successors(Some(parent), |ancestor| file.dom.get_by_ref(ancestor.parent()))
			.any(|ancestor| parents.contains_key(&ancestor.referent()));
		if !together && !parents.contains_key(&id) {
			continue;
		}
		if parent.children().len() == 1 || (!together && parents.len() == 1) {
			seeds.insert(id, super::particles::seed(file, id));
			continue;
		}
		// Count in file order once for a whole group, even when separate actions move its members.
		let mut copies = std::collections::HashMap::new();
		for &child in parent.children() {
			let Some(sibling) = file.dom.get_by_ref(child).filter(|sibling| sibling.class == "ParticleEmitter") else { continue };
			let copy = copies.entry(sibling.name.as_str()).or_insert(0);
			if together || parents.contains_key(&child) {
				seeds.entry(child).or_insert_with(|| super::particles::seed_for_copy(file, child, *copy));
			}
			*copy += 1;
		}
	}
}

/// Whether an instance is in the world at a moment of a playback, each instance's parent then from `parent_of`.
fn stands_in_world(document: &Document, referent: Ref, parent_of: impl Fn(Ref) -> Ref) -> bool {
	let mut current = referent;
	for _ in 0..4096 {
		let registered = document.roots.contains(&current);
		if registered && document.root_stands(current, &parent_of) {
			return true;
		}
		let parent = parent_of(current);
		if !registered && document.arriving_root(current, parent) {
			return true;
		}
		current = parent;
		// (nil, or a GUI above: nothing in the world)
		let Some(holder) = document.dom.get_by_ref(current) else {
			return false;
		};
		if super::extract::walk_stops(document, current, holder.class.as_str()) {
			return false;
		}
	}
	false
}

/// When each of `instances` is in the world while the playback parents things elsewhere (`parents`, each
/// instance's (time, new parent; none out of the world) in time order): (time, in the world) from `start`,
/// a change at every parenting that moves it in or out, for those whose own or an ancestor's parent the
/// playback sets; the rest are left out.
fn world_spans(document: &Document, parents: &[(Ref, Vec<(f32, Ref)>)], start: f32, instances: impl Iterator<Item = Ref>) -> Vec<(Ref, Vec<(f32, bool)>)> {
	if parents.is_empty() {
		return Vec::new();
	}
	let moved: std::collections::HashMap<Ref, &[(f32, Ref)]> = parents.iter().map(|(referent, events)| (*referent, events.as_slice())).collect();
	let mut times: Vec<f32> = parents.iter().flat_map(|(_, events)| events.iter().map(|&(time, _)| time)).filter(|&time| time > start).collect();
	times.sort_by(f32::total_cmp);
	times.dedup();
	// the parent at `time`: the last one the playback gave at or before it, else the file's
	let parent_at = |referent: Ref, time: f32| -> Ref {
		match moved.get(&referent).and_then(|events| events[..events.partition_point(|(at, _)| *at <= time + 1e-6)].last()) {
			Some(&(_, parent)) => parent,
			None => document.dom.get_by_ref(referent).map_or(Ref::none(), |instance| instance.parent()),
		}
	};
	let in_world = |referent: Ref, time: f32| stands_in_world(document, referent, |referent| parent_at(referent, time));
	let mut out = Vec::new();
	for referent in instances {
		// only what has the playback's parenting in its line
		let mut current = referent;
		let mut touched = false;
		while current.is_some() {
			if moved.contains_key(&current) {
				touched = true;
				break;
			}
			current = document.dom.get_by_ref(current).map_or(Ref::none(), |instance| instance.parent());
		}
		if !touched {
			continue;
		}
		let mut spans = vec![(start, in_world(referent, start))];
		for &time in &times {
			let inside = in_world(referent, time);
			if spans.last().is_some_and(|&(_, last)| last != inside) {
				spans.push((time, inside));
			}
		}
		if spans.len() > 1 {
			out.push((referent, spans));
		}
	}
	out
}

/// Whether a client runs nothing of an instance of `class` out of the world, and starts it afresh back in
/// ([`Timeline::in_world`]): emitters, trails, beams and the legacy Fire, Smoke and Sparkles; an Explosion
/// goes off again ([`Timeline::goes_off_entering`]). A ForceField back in fades in as a new one does
/// ([`Resolved::forcefield_onset`]).
fn world_runs(class: &str) -> bool {
	matches!(class, "ParticleEmitter" | "Trail" | "Beam" | "Fire" | "Smoke" | "Sparkles" | "Explosion")
}

#[doc(hidden)]
pub fn descendants(document: &Document, referent: Ref) -> Vec<Ref> {
	let mut list = Vec::new();
	let mut stack = vec![referent];
	while let Some(current) = stack.pop() {
		list.push(current);
		if let Some(instance) = document.dom.get_by_ref(current) {
			stack.extend(instance.children().iter().copied());
		}
	}
	list
}

#[doc(hidden)]
pub fn affine(components: &[f32], rest: Affine3A) -> Result<Affine3A> {
	match components.len() {
		3 => Ok(Affine3A::from_mat3_translation(rest.matrix3.into(), Vec3::new(components[0], components[1], components[2]))),
		12 => Ok(cframe_transform(components.try_into()?)),
		count => bail!("playback: a CFrame has 3 or 12 numbers, not {count}"),
	}
}

/// A Roblox CFrame's 12 numbers (position, then the rotation by rows) as a transform.
pub fn cframe_transform(c: &[f32; 12]) -> Affine3A {
	let matrix = glam::Mat3::from_cols(Vec3::new(c[3], c[6], c[9]), Vec3::new(c[4], c[7], c[10]), Vec3::new(c[5], c[8], c[11]));
	Affine3A::from_mat3_translation(matrix, Vec3::new(c[0], c[1], c[2]))
}

/// A transform as a Roblox CFrame's 12 numbers (position, then the rotation by rows).
pub fn transform_cframe(transform: &Affine3A) -> [f32; 12] {
	let (m, p) = (transform.matrix3, transform.translation);
	[p.x, p.y, p.z, m.x_axis.x, m.y_axis.x, m.z_axis.x, m.x_axis.y, m.y_axis.y, m.z_axis.y, m.x_axis.z, m.y_axis.z, m.z_axis.z]
}

/// `alpha` of the way from `a` to `b`: the position lerped, the rotation slerped, the way round `CFrame:Lerp`
/// goes ([`turns`]). What a motion draws between two keys, and a camera track
/// ([`crate::video::track_camera`]) the same way, so a camera that
/// rides a moving part stays where it is on the part. One rotation at both keys stays to its last bit, which
/// a quaternion would round: it turns the image of a flat particle going straight up (render::particles
/// `perpendicular_up`).
pub fn between(a: &Affine3A, b: &Affine3A, alpha: f32) -> Affine3A {
	let position = Vec3::from(a.translation).lerp(Vec3::from(b.translation), alpha);
	if a.matrix3 == b.matrix3 {
		return Affine3A { matrix3: a.matrix3, translation: position.into() };
	}
	Affine3A::from_rotation_translation(turns::lerp(turns::rotation(a), turns::rotation(b), alpha), position)
}

/// The last world update before `time`: the playback's frames, else the 1/60 s grid ([`frame_times`]);
/// `time` itself when there is none. A recorded key at `time` held its value up to this update.
pub fn update_before(frames: Option<&[f32]>, time: f32) -> f32 {
	match frames {
		Some(frames) => match frames.partition_point(|&frame| frame < time - KEY_SLACK) {
			0 => time,
			index => frames[index - 1],
		},
		// in f64: a key minutes in is closer to its update than f32 tells apart
		None => (((f64::from(time) - 1e-5) * f64::from(FRAME_RATE)).floor() / f64::from(FRAME_RATE)) as f32,
	}
}

#[doc(hidden)]
pub type Key<T> = (f32, T, Option<String>, Option<String>);

enum KeySample<'a, T> {
	Key(&'a T),
	Between(&'a T, &'a T, f32),
}

/// A recording rounds times to five decimals. As in [`quantize`], a frame within one such unit
/// of a key is that key, on either side. Use its value directly: even a tiny blend from a distant
/// position can put a burst out of view. Leave the frame clock and the rest of each curve alone.
fn sample_keys<'a, T>(keys: &'a [Key<T>], t: f32, cursor: Option<&mut usize>) -> Option<KeySample<'a, T>> {
	let last = keys.last()?;
	if t > last.0 {
		return Some(KeySample::Key(&last.1));
	}
	let index = if let Some(cursor) = cursor {
		while *cursor < keys.len() && keys[*cursor].0 < t {
			*cursor += 1;
		}
		*cursor
	} else if keys.len() >= 2 && keys[keys.len() - 2].0 < t {
		keys.len() - 1
	} else {
		keys.partition_point(|key| key.0 < t)
	};
	if index == 0 {
		return Some(KeySample::Key(&keys[0].1));
	}
	let (t0, a, ..) = &keys[index - 1];
	let Some((t1, b, easing, direction)) = keys.get(index) else {
		return Some(KeySample::Key(&last.1));
	};
	if t - t0 <= KEY_SLACK && t - t0 < t1 - t {
		return Some(KeySample::Key(a));
	}
	if t1 - t <= KEY_SLACK {
		return Some(KeySample::Key(b));
	}
	Some(KeySample::Between(a, b, ease((t - t0) / (t1 - t0), easing.as_deref(), direction.as_deref())))
}

/// A target's resolved motion: its keys as world transforms and its pose at rest.
#[derive(Clone, Debug, PartialEq)]
#[doc(hidden)]
pub struct Track {
	#[doc(hidden)]
	pub referent: Ref,
	#[doc(hidden)]
	pub rest: Affine3A,
	/// (a clip's threads, each with a playback resolved against its own document, hold the same list: [`Resolved::share_keys`])
	#[doc(hidden)]
	pub keys: std::sync::Arc<Vec<Key<Affine3A>>>,
	/// [`Motion::physics_from`]
	#[doc(hidden)]
	pub physics_from: Option<f32>,
}

impl Track {
	#[doc(hidden)]
	pub fn pose(&self, t: f32) -> Affine3A {
		self.sample(t, None)
	}

	/// Like [`Track::pose`], advancing a monotonic key cursor in O(1) amortized across sorted `t`.
	#[doc(hidden)]
	pub fn pose_cursor(&self, t: f32, cursor: &mut usize) -> Affine3A {
		self.sample(t, Some(cursor))
	}

	fn sample(&self, t: f32, cursor: Option<&mut usize>) -> Affine3A {
		match sample_keys(&self.keys, t, cursor) {
			None => self.rest,
			Some(KeySample::Key(pose)) => *pose,
			// A held pose stays exact: even a lerp with itself or rebuilding the rotation from
			// its quaternion can shift a still part enough to change its shading.
			Some(KeySample::Between(a, b, _)) if a == b => *a,
			Some(KeySample::Between(a, b, alpha)) => between(a, b, alpha),
		}
	}

	/// What the motion does to everything under the target at `t` (its pose over its rest).
	fn delta(&self, t: f32) -> Affine3A {
		self.pose(t) * self.rest.inverse()
	}
}

/// An instance's world CFrame in the file: a part's CFrame, an attachment's (its parent's times its
/// own), a model's pivot (WorldPivot, else its PrimaryPart's CFrame, else the centre of its parts).
pub fn rest_cframe(document: &Document, referent: Ref) -> Option<Affine3A> {
	let instance = document.dom.get_by_ref(referent)?;
	if props::is_a(instance, "Attachment") {
		return super::beams::world_cframe(document, referent);
	}
	if props::is_a(instance, "BasePart") {
		return props::cframe(instance, "CFrame");
	}
	if props::is_a(instance, "PVInstance") || instance.class == "Folder" {
		if let Some(pivot) = props::cframe(instance, "WorldPivotData") {
			return Some(pivot);
		}
		if let Some((_, primary)) = props::reference(instance, "PrimaryPart").and_then(|id| super::beams::primary_part(document, id)) {
			return Some(primary);
		}
		let centers: Vec<Vec3> = descendants(document, referent)
			.into_iter()
			.filter_map(|child| document.dom.get_by_ref(child))
			.filter(|child| props::is_a(child, "BasePart"))
			.filter_map(|part| props::cframe(part, "CFrame").map(|cframe| Vec3::from(cframe.translation)))
			.collect();
		if centers.is_empty() {
			return Some(Affine3A::IDENTITY);
		}
		let (min, max) = centers.iter().fold((Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)), |(min, max), center| (min.min(*center), max.max(*center)));
		return Some(Affine3A::from_translation((min + max) * 0.5));
	}
	None
}

/// The most frames a recording lists, over four hours of them at 60 a second: every trail and emitter goes through them all.
#[doc(hidden)]
pub const MOST_FRAMES: usize = 1_000_000;

/// A recording's frames as they are read, up to [`MOST_FRAMES`].
#[derive(Default)]
#[doc(hidden)]
pub struct Frames(pub Vec<f32>);

impl<'de> Deserialize<'de> for Frames {
	fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
		struct Read;
		impl<'de> serde::de::Visitor<'de> for Read {
			type Value = Frames;

			fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
				write!(formatter, "at most {MOST_FRAMES} frame times")
			}

			fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut times: A) -> std::result::Result<Frames, A::Error> {
				let mut frames = Vec::new();
				while let Some(time) = times.next_element()? {
					if frames.len() == MOST_FRAMES {
						return Err(serde::de::Error::custom(format!("a recording lists at most {MOST_FRAMES} frames")));
					}
					frames.push(time);
				}
				Ok(Frames(frames))
			}
		}
		deserializer.deserialize_seq(Read)
	}
}

fn some_frames<'de, D: serde::Deserializer<'de>>(deserializer: D) -> std::result::Result<Option<Vec<f32>>, D::Error> {
	Ok(Option::<Frames>::deserialize(deserializer)?.map(|frames| frames.0))
}

/// The world updates of a playback up to `end`: its frame times (finite and sorted in ascending
/// time order), or every 1/60 s from 0, and every 1/60 s of the prewarm before 0.
#[doc(hidden)]
pub fn frame_times(frames: Option<&[f32]>, end: f32, prewarm: f32) -> Vec<f32> {
	let mut times: Vec<f32> = (1..=(prewarm.max(0.0) * FRAME_RATE).ceil() as usize).rev().map(|index| -(index as f32) / FRAME_RATE).collect();
	match frames {
		Some(frames) => {
			let mut recorded: Vec<f32> = frames.iter().copied().filter(|&time| time.is_finite() && time >= 0.0 && time <= end + 1e-4).collect();
			recorded.sort_by(f32::total_cmp);
			times.extend(recorded);
		}
		None => times.extend((0..=(end.max(0.0) * FRAME_RATE + 1e-3).floor() as usize).map(|index| index as f32 / FRAME_RATE)),
	}
	times
}

/// The last time a moment at `time` lists frames up to: an event after the moment drawn waits for a frame too, so the
/// frames go on to `events_latest`, but without `recorded` ones not past the next minute's end.
fn grid_end(events_latest: Option<f32>, recorded: bool, time: f32) -> f32 {
	let ahead = if recorded { f32::INFINITY } else { ((time / MINUTE).floor() + 2.0) * MINUTE };
	events_latest.map_or(time, |latest| time.max(latest.min(ahead)))
}

/// The time an event happens: the first frame at or after it (events between frames wait for the
/// next one, as a script's do). `frames` is sorted in ascending time order.
#[doc(hidden)]
pub fn quantize(frames: &[f32], time: f32) -> f32 {
	let target = time - KEY_SLACK;
	if let Some(&last) = frames.last() {
		if last < target {
			return time;
		}
		if frames.len() >= 2 && frames[frames.len() - 2] < target {
			return last;
		}
	}
	let index = frames.partition_point(|&frame| frame < target);
	frames.get(index).copied().unwrap_or(time)
}

/// What a moment at `time` draws of `grid` (sorted in ascending time order): how many of its frames, every one up to
/// [`FRAME_SLACK`] after `time`, and the moment drawn. With `recorded` frames that is the last of them where that one
/// comes after `time`: a recording writes its frames' times rounded (k/60 s at 5 decimals, up for k = 1, 4, 7...), so a
/// clip's moment k/60 s falls microseconds before the time of the frame it is, and shows that frame's emits and sets as
/// it does the trails and Rate steps drawn through it. The 1/60 s grid of a playback without them is exact: a moment
/// before one of its frames is before it.
fn drawn_through(grid: &[f32], recorded: bool, time: f32) -> (usize, f32) {
	let end = grid.partition_point(|&frame| frame <= time + FRAME_SLACK);
	let moment = grid[..end].last().filter(|_| recorded).map_or(time, |&last| last.max(time));
	(end, moment)
}

/// When a TimeScale set at `time` starts to count: the frame before the one it is set in, whose
/// step it already governs (particle-emission emit-times, timescale-change: frozen particles are a
/// frame younger than the frame they were frozen in).
#[doc(hidden)]
pub fn quantize_step(frames: &[f32], time: f32) -> f32 {
	let index = frames.partition_point(|&frame| frame < time - KEY_SLACK);
	if index < frames.len() { frames[index.saturating_sub(1)] } else { time }
}

/// The client's device a recording says it ran on: its folder's `summary.json` (`r-engine record` writes it with the recording)
/// holds the client profile it ran with, when it had one.
fn recorded_device(folder: &std::path::Path) -> Option<String> {
	let summary: serde_json::Value = serde_json::from_slice(&std::fs::read(folder.join("summary.json")).ok()?).ok()?;
	summary["clientProfile"]["profile"]["device"]["kind"].as_str().map(str::to_string)
}

/// A JSON value as the Variant of the type `existing` has (the property's current value or default):
/// UDim2s are `[xScale, xOffset, yScale, yOffset]`, UDims `[scale, offset]`, binary strings base64 and Rects `[minX, minY,
/// maxX, maxY]` (a GUI's sizes, placements and image rects, as a SurfaceGui's content animates them;
/// offsets round to whole pixels, as Roblox stores them). A property keeps its type, as in Roblox,
/// where `Size = "big"` is an error: a value its type cannot take is one here too, never stored (r-object's
/// readers would draw the property's default, and rbx_binary refuses a GUI holding it: guis::content).
#[doc(hidden)]
pub fn variant(value: &serde_json::Value, existing: Option<&Variant>) -> Result<Variant> {
	use rbx_dom_weak::types::{BrickColor, Color3, Color3uint8, ColorSequence, ColorSequenceKeypoint, Content, ContentId, EnumItem, Font, FontStyle, FontWeight, NumberRange, NumberSequence, NumberSequenceKeypoint, Rect, UDim, UDim2, Vector2, Vector3};
	// (none for a list holding anything else: the numbers after it are not one place further up)
	let numbers = |value: &serde_json::Value| -> Option<Vec<f32>> { value.as_array()?.iter().map(|item| nonfinite::number(item).map(|item| item as f32)).collect() };
	// "nan", "inf" and "-inf" are numbers where the property is one
	let spelled = match (value, existing) {
		(serde_json::Value::String(text), Some(Variant::Float32(_))) => nonfinite::word(text).map(|number| Variant::Float32(number as f32)),
		(serde_json::Value::String(text), Some(Variant::Float64(_))) => nonfinite::word(text).map(Variant::Float64),
		(serde_json::Value::String(text), Some(Variant::NumberSequence(_))) => nonfinite::word(text)
			.map(|number| NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, number as f32, 0.0), NumberSequenceKeypoint::new(1.0, number as f32, 0.0)] }.into()),
		_ => None,
	};
	if let Some(converted) = spelled {
		return Ok(converted);
	}
	let converted = match (value, existing) {
		(serde_json::Value::Bool(flag), _) => Variant::Bool(*flag),
		(serde_json::Value::Number(number), existing) => {
			let number = number.as_f64().unwrap_or_default();
			match existing {
				Some(Variant::Float64(_)) => Variant::Float64(number),
				Some(Variant::Int32(_)) => Variant::Int32(number as i32),
				Some(Variant::Int64(_)) => Variant::Int64(number as i64),
				Some(Variant::NumberSequence(_)) => NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, number as f32, 0.0), NumberSequenceKeypoint::new(1.0, number as f32, 0.0)] }.into(),
				Some(Variant::NumberRange(_)) => NumberRange::new(number as f32, number as f32).into(),
				Some(Variant::Enum(_)) => rbx_dom_weak::types::Enum::from_u32(number as u32).into(),
				Some(Variant::EnumItem(item)) => EnumItem { ty: item.ty.clone(), value: number as u32 }.into(),
				Some(Variant::BrickColor(_)) => match BrickColor::from_number(number as u16) {
					Some(color) => color.into(),
					None => bail!("{} is not a BrickColor number", shown(value)),
				},
				// text, as Luau writes a number given to a string property (`Text = 5` shows "5")
				Some(Variant::String(_)) => Variant::String(number.to_string()),
				_ => Variant::Float32(number as f32),
			}
		}
		(serde_json::Value::String(text), existing) => match existing {
			// "" clears it, as `Image = ""` leaves ImageContent none
			Some(Variant::Content(_)) if text.trim().is_empty() => Content::none().into(),
			Some(Variant::Content(_)) => Content::from_uri(text.as_str()).into(),
			Some(Variant::ContentId(_)) => ContentId::from(text.as_str()).into(),
			// bytes travel as base64 text, as r-engine records a Terrain's voxels
			Some(Variant::BinaryString(_)) => match crate::scene::terrain::unbase64(text.as_bytes()) {
				Some(bytes) => Variant::BinaryString(bytes.into()),
				None => bail!("{} is not base64", shown(value)),
			},
			// (as it records the colours SetMaterialColor sets)
			Some(existing @ Variant::MaterialColors(_)) => {
				match crate::scene::terrain::unbase64(text.as_bytes()).and_then(|bytes| rbx_dom_weak::types::MaterialColors::decode(&bytes).ok()) {
					Some(colors) => Variant::MaterialColors(colors),
					None => bail!("{} is not {}", shown(value), takes(existing)),
				}
			}
			_ => Variant::String(text.clone()),
		},
		// sequences: [[time, value, envelope], ...] or [[time, r, g, b], ...]
		(serde_json::Value::Array(items), existing) if items.first().is_some_and(|item| item.is_array()) => {
			let rows: Vec<Vec<f32>> = items.iter().map(|item| numbers(item).unwrap_or_default()).collect();
			match existing {
				Some(Variant::ColorSequence(_)) => {
					if rows.iter().any(|row| row.len() < 4) {
						bail!("playback: a ColorSequence key is [time, r, g, b]");
					}
					ColorSequence { keypoints: rows.iter().map(|row| ColorSequenceKeypoint::new(row[0], Color3::new(row[1], row[2], row[3]))).collect() }.into()
				}
				_ => {
					if rows.iter().any(|row| row.len() < 2) {
						bail!("playback: a NumberSequence key is [time, value, envelope]");
					}
					NumberSequence { keypoints: rows.iter().map(|row| NumberSequenceKeypoint::new(row[0], row[1], row.get(2).copied().unwrap_or(0.0))).collect() }.into()
				}
			}
		}
		(serde_json::Value::Array(_), existing) => {
			let numbers = numbers(value).unwrap_or_default();
			match (numbers.len(), existing) {
				(2, Some(Variant::NumberRange(_))) => NumberRange::new(numbers[0], numbers[1]).into(),
				(2, Some(Variant::UDim(_))) => UDim::new(numbers[0], numbers[1].round() as i32).into(),
				(4, Some(Variant::UDim2(_))) => UDim2::new(UDim::new(numbers[0], numbers[1].round() as i32), UDim::new(numbers[2], numbers[3].round() as i32)).into(),
				(4, Some(Variant::Rect(_))) => Rect::new(Vector2::new(numbers[0], numbers[1]), Vector2::new(numbers[2], numbers[3])).into(),
				(2, Some(Variant::Vector2(_))) => Vector2::new(numbers[0], numbers[1]).into(),
				(3, Some(Variant::ColorSequence(_))) => {
					let color = Color3::new(numbers[0], numbers[1], numbers[2]);
					ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, color), ColorSequenceKeypoint::new(1.0, color)] }.into()
				}
				// (a team's colour in recordings: its Color3, the palette's nearest one)
				(3, Some(Variant::BrickColor(_))) => nearest_brick_color([numbers[0], numbers[1], numbers[2]]).into(),
				(3, Some(Variant::Color3(_))) => Color3::new(numbers[0], numbers[1], numbers[2]).into(),
				(3, Some(Variant::Color3uint8(_))) => Color3uint8::new((numbers[0] * 255.0).round() as u8, (numbers[1] * 255.0).round() as u8, (numbers[2] * 255.0).round() as u8).into(),
				(3, _) => Vector3::new(numbers[0], numbers[1], numbers[2]).into(),
				// a model's pivot (WorldPivotData) holds an optional one
				(12, Some(Variant::OptionalCFrame(_))) => Variant::OptionalCFrame(Some(crate::scene::build::cframe(affine(&numbers, Affine3A::IDENTITY)?))),
				(12, _) => crate::scene::build::cframe(affine(&numbers, Affine3A::IDENTITY)?).into(),
				(_, Some(existing)) => bail!("{} is not {}", shown(value), takes(existing)),
				(count, None) => bail!("playback: a value of {count} numbers"),
			}
		}
		// a FontFace, as r-engine records one: {"family": uri, "weight": 100..900, "style": 0 or 1}
		(serde_json::Value::Object(map), Some(font @ Variant::Font(_))) => {
			let family = map.get("family").and_then(|family| family.as_str());
			let weight = map.get("weight").and_then(|weight| weight.as_u64()).and_then(|weight| u16::try_from(weight).ok()).and_then(FontWeight::from_u16);
			let style = map.get("style").and_then(|style| style.as_u64()).and_then(|style| u8::try_from(style).ok()).and_then(FontStyle::from_u8);
			match (family, weight, style) {
				(Some(family), Some(weight), Some(style)) => Font { family: family.to_string(), weight, style, cached_face_id: None }.into(),
				_ => bail!("{} is not {}", shown(value), takes(font)),
			}
		}
		(other, _) => bail!("playback: cannot set {other}"),
	};
	if let Some(existing) = existing
		&& converted.ty() != existing.ty()
	{
		bail!("{} is not {}", shown(value), takes(existing));
	}
	Ok(converted)
}

/// The BrickColor nearest a colour (0..1 components).
fn nearest_brick_color(color: [f32; 3]) -> rbx_dom_weak::types::BrickColor {
	use rbx_dom_weak::types::BrickColor;
	let distance = |brick: &BrickColor| {
		let rgb = brick.to_color3uint8();
		[rgb.r, rgb.g, rgb.b].into_iter().zip(color).map(|(have, want)| (have as f32 / 255.0 - want).powi(2)).sum::<f32>()
	};
	(1..=1100u16).filter_map(BrickColor::from_number).min_by(|a, b| distance(a).total_cmp(&distance(b))).unwrap_or(BrickColor::MediumStoneGrey)
}

/// A playback value as messages quote it: text in quotes, anything else as JSON.
fn shown(value: &serde_json::Value) -> String {
	match value {
		serde_json::Value::String(text) => format!("{text:?}"),
		other => other.to_string(),
	}
}

/// What a property of `existing`'s type takes in a playback, for messages.
fn takes(existing: &Variant) -> String {
	match existing {
		Variant::UDim2(_) => "a UDim2 ([xScale, xOffset, yScale, yOffset])".into(),
		Variant::UDim(_) => "a UDim ([scale, offset])".into(),
		Variant::Rect(_) => "a Rect ([minX, minY, maxX, maxY])".into(),
		Variant::Vector2(_) => "a Vector2 ([x, y])".into(),
		Variant::Vector3(_) => "a Vector3 ([x, y, z])".into(),
		Variant::Color3(_) | Variant::Color3uint8(_) => "a Color3 ([r, g, b] from 0 to 1, or #rrggbb)".into(),
		Variant::CFrame(_) | Variant::OptionalCFrame(_) => "a CFrame (its 12 numbers, x, y, z, R00 ... R22)".into(),
		Variant::NumberSequence(_) => "a NumberSequence (a number, or [[time, value, envelope], ...])".into(),
		Variant::ColorSequence(_) => "a ColorSequence ([r, g, b], or [[time, r, g, b], ...])".into(),
		Variant::NumberRange(_) => "a NumberRange (a number, or [min, max])".into(),
		Variant::Bool(_) => "a bool (true or false)".into(),
		Variant::Float32(_) | Variant::Float64(_) | Variant::Int32(_) | Variant::Int64(_) => "a number".into(),
		Variant::Enum(_) | Variant::EnumItem(_) => "an enum (its item's number)".into(),
		Variant::String(_) => "text".into(),
		Variant::MaterialColors(_) => "a MaterialColors (its bytes as base64)".into(),
		Variant::Content(_) | Variant::ContentId(_) => "content (a URI, \"\" for none)".into(),
		Variant::Font(_) => "a Font ({\"family\": URI, \"weight\": 100 to 900, \"style\": 0 or 1})".into(),
		other => format!("a {:?}", other.ty()),
	}
}

/// A keyframe tween's value at `time`: its first key's before it, its last key's after it, eased
/// between; keys relative to the property's value in the file (`initial`) taken from it.
#[doc(hidden)]
pub fn tween_at(tween: &Tween, time: f32, initial: Option<&serde_json::Value>) -> Option<serde_json::Value> {
	let mut keys: Vec<&TweenKey> = tween.keys.iter().collect();
	keys.sort_by(|a, b| a.at.total_cmp(&b.at));
	let value = |key: &TweenKey| resolved_value(&key.value, None, initial, initial).unwrap_or_else(|| key.value.clone());
	let first = keys.first()?;
	if time <= first.at {
		return Some(value(first));
	}
	Some(match keys.windows(2).find(|pair| time <= pair[1].at) {
		Some(pair) => {
			let span = pair[1].at - pair[0].at;
			let alpha = if span > 1e-6 { ease((time - pair[0].at) / span, pair[1].easing.as_deref(), pair[1].direction.as_deref()) } else { 1.0 };
			lerp_value(&value(pair[0]), &value(pair[1]), alpha)
		}
		None => value(keys[keys.len() - 1]),
	})
}

/// A property value between two keys (numbers, vectors, colours, sequences key by key; a CFrame's
/// position lerped and its rotation slerped, as CFrame:Lerp), `alpha` of the way; anything else
/// changes at the end.
#[doc(hidden)]
pub fn lerp_value(a: &serde_json::Value, b: &serde_json::Value, alpha: f32) -> serde_json::Value {
	let cframe = |value: &serde_json::Value| -> Option<Affine3A> {
		let numbers: Vec<f32> = value.as_array().filter(|array| array.len() == 12)?.iter().map(|item| item.as_f64().map(|item| item as f32)).collect::<Option<_>>()?;
		affine(&numbers, Affine3A::IDENTITY).ok()
	};
	match (a, b) {
		(serde_json::Value::Number(a), serde_json::Value::Number(b)) => {
			let (a, b) = (a.as_f64().unwrap_or_default(), b.as_f64().unwrap_or_default());
			serde_json::json!(a + (b - a) * alpha as f64)
		}
		// a skewed CFrame (a window camera's: scene::guis) has no rotation to slerp: its numbers are
		// lerped one by one below, so it stays as skewed as its keys
		(serde_json::Value::Array(_), serde_json::Value::Array(_)) if cframe(a).is_some_and(|from| !skewed(&from)) && cframe(b).is_some_and(|to| !skewed(&to)) => {
			let (from, to) = (cframe(a).unwrap_or_default(), cframe(b).unwrap_or_default());
			let position = Vec3::from(from.translation).lerp(Vec3::from(to.translation), alpha);
			cframe_json(Affine3A::from_rotation_translation(turns::lerp(turns::rotation(&from), turns::rotation(&to), alpha), position))
		}
		(serde_json::Value::Array(a), serde_json::Value::Array(b)) if a.len() == b.len() => {
			serde_json::Value::Array(a.iter().zip(b).map(|(a, b)| lerp_value(a, b, alpha)).collect())
		}
		_ => if alpha < 1.0 { a.clone() } else { b.clone() },
	}
}

/// A CFrame as a playback value: `CFrame.new(x, y, z, R00, R01, R02, R10, R11, R12, R20, R21, R22)`'s numbers.
#[doc(hidden)]
pub fn cframe_json(cframe: Affine3A) -> serde_json::Value {
	let (m, t) = (cframe.matrix3, cframe.translation);
	serde_json::json!([t.x, t.y, t.z, m.x_axis.x, m.y_axis.x, m.z_axis.x, m.x_axis.y, m.y_axis.y, m.z_axis.y, m.x_axis.z, m.y_axis.z, m.z_axis.z])
}

/// A property's value as the file holds it (or its class's default; Lighting's as it is drawn without it), as a playback
/// value: what a tween starts from when nothing changed the property before, and `{"initial": true}`. A content
/// value is the URI drawn from either of its names ("" for none).
#[doc(hidden)]
pub fn authored(instance: &Instance, property: &str) -> Option<serde_json::Value> {
	use serde_json::json;
	if let Some(names) = super::load::content_names(instance.class.as_str(), property) {
		let uri = if instance.class == "CharacterMesh" {
			super::character::character_mesh_asset(instance, names)
		} else {
			props::content(instance, &[names.content, names.legacy])
		};
		return Some(json!(uri.unwrap_or_default()));
	}
	if property == "Color" && props::is_a(instance, "BasePart") && !instance.properties.contains_key(&rbx_dom_weak::ustr(property)) {
		// (the BrickColor, where the file holds only that)
		return Some(json!(props::part_color(instance).to_array()));
	}
	// (one made in memory can hold it under its old name alone)
	let moved = super::load::held_under_old_name(instance, property);
	let number = |value: f32| nonfinite::json(value as f64);
	let numbers = |values: &[f32]| serde_json::Value::Array(values.iter().map(|&value| number(value)).collect());
	let unheld = super::environment::Environment::unheld(instance, property);
	let value = match unheld.as_ref().or(moved.as_ref()) {
		Some(value) => value,
		// (files don't keep it, so the database has no default of it either)
		None if property == "LocalTransparencyModifier" => props::get(instance, property).unwrap_or(&Variant::Float32(0.0)),
		None => props::get(instance, property)?,
	};
	if nonfinite::is_field_of_view(property) {
		let field_of_view = |fov: f32| nonfinite::written_field_of_view(property, if nonfinite::in_radians(property) { nonfinite::viewport_radians(fov) } else { fov });
		match value {
			Variant::Float32(fov) => return Some(number(field_of_view(*fov))),
			Variant::Float64(fov) => return Some(number(field_of_view(*fov as f32))),
			_ => {}
		}
	}
	if nonfinite::holds(value) {
		match value {
			Variant::Float32(value) => return Some(number(*value)),
			Variant::Float64(value) => return Some(nonfinite::json(*value)),
			Variant::Color3(color) => return Some(numbers(&[color.r, color.g, color.b])),
			Variant::Vector2(vector) => return Some(numbers(&[vector.x, vector.y])),
			Variant::UDim(udim) => return Some(numbers(&[udim.scale, udim.offset as f32])),
			Variant::UDim2(udim) => return Some(numbers(&[udim.x.scale, udim.x.offset as f32, udim.y.scale, udim.y.offset as f32])),
			Variant::NumberSequence(sequence) => return Some(sequence.keypoints.iter().map(|key| numbers(&[key.time, key.value, key.envelope])).collect()),
			Variant::ColorSequence(sequence) => return Some(sequence.keypoints.iter().map(|key| numbers(&[key.time, key.color.r, key.color.g, key.color.b])).collect()),
			_ => {}
		}
	}
	Some(match value {
		Variant::Bool(value) => json!(value),
		Variant::Float32(value) => json!(value),
		Variant::Float64(value) => json!(value),
		Variant::Int32(value) => json!(value),
		Variant::Int64(value) => json!(value),
		Variant::Enum(value) => json!(value.to_u32()),
		Variant::Color3(color) => json!([color.r, color.g, color.b]),
		Variant::Color3uint8(color) => json!([color.r as f32 / 255.0, color.g as f32 / 255.0, color.b as f32 / 255.0]),
		Variant::Vector3(vector) => json!([vector.x, vector.y, vector.z]),
		Variant::Vector2(vector) => json!([vector.x, vector.y]),
		Variant::UDim(udim) => json!([udim.scale, udim.offset]),
		Variant::UDim2(udim) => json!([udim.x.scale, udim.x.offset, udim.y.scale, udim.y.offset]),
		Variant::Rect(rect) => json!([rect.min.x, rect.min.y, rect.max.x, rect.max.y]),
		Variant::NumberRange(range) => json!([range.min, range.max]),
		Variant::NumberSequence(sequence) => json!(sequence.keypoints.iter().map(|key| [key.time, key.value, key.envelope]).collect::<Vec<_>>()),
		Variant::ColorSequence(sequence) => json!(sequence.keypoints.iter().map(|key| [key.time, key.color.r, key.color.g, key.color.b]).collect::<Vec<_>>()),
		Variant::CFrame(_) | Variant::OptionalCFrame(_) => cframe_json(props::cframe(instance, property)?),
		Variant::String(text) => json!(text),
		Variant::ContentId(id) => json!(id.as_str()),
		Variant::Content(content) => json!(content.as_uri().unwrap_or_default()),
		Variant::Font(font) => font_json(font),
		Variant::EnumItem(item) => json!(item.value),
		Variant::BrickColor(color) => json!(*color as u16),
		_ => return None,
	})
}

/// A playback value as the property then takes it: `{"add": x}` added to `current` (a number, or a
/// vector or colour component by component; a number adds to every component), `{"initial": true}`
/// its value in the file, anything else as it is. With `facet` the value is that of a CFrame ([`Facet`]): the CFrame it has,
/// that part of it written so. None when there is nothing to add to.
#[doc(hidden)]
pub fn resolved_value(value: &serde_json::Value, facet: Option<Facet>, current: Option<&serde_json::Value>, initial: Option<&serde_json::Value>) -> Option<serde_json::Value> {
	fn added(base: &serde_json::Value, add: &serde_json::Value) -> serde_json::Value {
		match (base, add) {
			(serde_json::Value::Number(a), serde_json::Value::Number(b)) => serde_json::json!(a.as_f64().unwrap_or_default() + b.as_f64().unwrap_or_default()),
			(serde_json::Value::Array(a), serde_json::Value::Array(b)) if a.len() == b.len() => serde_json::Value::Array(a.iter().zip(b).map(|(a, b)| added(a, b)).collect()),
			(serde_json::Value::Array(a), serde_json::Value::Number(_)) => serde_json::Value::Array(a.iter().map(|a| added(a, add)).collect()),
			_ => base.clone(),
		}
	}
	if let Some(facet) = facet {
		let cframe = current.or(initial)?;
		if value.get("initial").and_then(|flag| flag.as_bool()) == Some(true) {
			// (the file's own numbers: angles and back would round them)
			let (mut cframe, held) = (cframe.clone(), initial?.as_array()?);
			let range = if facet == Facet::Place { 0..3 } else { 3..12 };
			cframe.as_array_mut()?.get_mut(range.clone())?.clone_from_slice(held.get(range)?);
			return Some(cframe);
		}
		let numbers = resolved_value(value, None, facet.read(cframe).as_ref(), initial.and_then(|initial| facet.read(initial)).as_ref())?;
		return facet.write(cframe, &numbers);
	}
	match value {
		serde_json::Value::Object(map) if map.get("initial").and_then(|flag| flag.as_bool()) == Some(true) => initial.cloned(),
		serde_json::Value::Object(map) if map.contains_key("add") => Some(added(current.or(initial)?, &map["add"])),
		other => Some(other.clone()),
	}
}

/// What a property of a part or an attachment is of its CFrame: no property of its own (no file holds it), so a playback's
/// writes of it are the CFrame's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub enum Facet {
	/// Position: its place
	Place,
	/// Orientation: its rotation about Y, X, then Z, in degrees (`CFrame.fromEulerAnglesYXZ`)
	Orientation,
	/// Rotation: the same about X, Y, then Z (`CFrame.fromEulerAnglesXYZ`)
	Rotation,
}

impl Facet {
	fn named(property: &str) -> Option<Self> {
		match property {
			"Position" => Some(Self::Place),
			"Orientation" => Some(Self::Orientation),
			"Rotation" => Some(Self::Rotation),
			_ => None,
		}
	}

	fn of(document: &Document, referent: Ref, property: &str) -> Option<Self> {
		let facet = Self::named(property)?;
		document.dom.get_by_ref(referent).filter(|instance| props::is_a(instance, "BasePart") || props::is_a(instance, "Attachment")).map(|_| facet)
	}

	/// What such a property takes.
	fn check(value: &serde_json::Value) -> Result<()> {
		let vector = |value: &serde_json::Value| value.as_array().is_some_and(|numbers| numbers.len() == 3 && numbers.iter().all(|number| number.is_number()));
		let relative = value.get("initial").and_then(|flag| flag.as_bool()) == Some(true) || value.get("add").is_some_and(|add| add.is_number() || vector(add));
		if !relative && !vector(value) {
			bail!("{} is not a Vector3 ([x, y, z])", shown(value));
		}
		Ok(())
	}

	/// What it reads from a CFrame's numbers: angles as Studio 0.751 reads them back (an Orientation of 350 is -10, one of
	/// (100, 0, 0) is (80, 180, 180), and at 90 up or down the last angle is 0).
	#[doc(hidden)]
	pub fn read(self, cframe: &serde_json::Value) -> Option<serde_json::Value> {
		let numbers = cframe.as_array()?;
		if self == Self::Place {
			return numbers.get(..3).map(|place| serde_json::json!(place));
		}
		let turn: Vec<f64> = numbers.get(3..12)?.iter().map(serde_json::Value::as_f64).collect::<Option<_>>()?;
		use std::f64::consts::FRAC_PI_2;
		let r = |row: usize, column: usize| turn[row * 3 + column];
		// Straight up or down the last angle is 0 and the first holds the whole turn: Studio 0.751 takes it so from a sine 7
		// steps of a 32-bit float below 1, not from 8. A rotation that isn't quite square can stand on end with a smaller one:
		// what is left of the level axis is rounding then, and Studio reads angles from it that turn the part when written back.
		// Those keep the turn here. (r-engine's recordings gave the same seven steps, `orientation` in its src/world/frame.rs.
		// `LEVEL` is chosen, not measured: well above that rounding, and a square rotation with so little left is within
		// `UPRIGHT` anyway.)
		const UPRIGHT: f64 = 1.0 - 7.5 / (1u32 << 24) as f64;
		const LEVEL: f64 = 1e-4;
		let on_end = |up: f64, a: f64, b: f64| up.abs() >= UPRIGHT || a.hypot(b) < LEVEL;
		let angles = if self == Self::Orientation {
			let up = -r(1, 2);
			if on_end(up, r(0, 2), r(2, 2)) {
				[FRAC_PI_2.copysign(up), (-r(2, 0)).atan2(r(0, 0)), 0.0]
			} else {
				[up.clamp(-1.0, 1.0).asin(), r(0, 2).atan2(r(2, 2)), r(1, 0).atan2(r(1, 1))]
			}
		} else {
			let up = r(0, 2);
			if on_end(up, r(1, 2), r(2, 2)) {
				[r(2, 1).atan2(r(1, 1)), FRAC_PI_2.copysign(up), 0.0]
			} else {
				[(-r(1, 2)).atan2(r(2, 2)), up.clamp(-1.0, 1.0).asin(), (-r(0, 1)).atan2(r(0, 0))]
			}
		};
		// (half a turn is 180, whichever side the rounding falls)
		Some(serde_json::json!(angles.map(f64::to_degrees).map(|angle| if angle < -180.0 + 1e-4 { 180.0 } else { angle })))
	}

	/// The CFrame with it written so, the rest as it was.
	#[doc(hidden)]
	pub fn write(self, cframe: &serde_json::Value, value: &serde_json::Value) -> Option<serde_json::Value> {
		let mut cframe = cframe.clone();
		let (numbers, value) = (cframe.as_array_mut()?, value.as_array()?.get(..3)?);
		if self == Self::Place {
			numbers.get_mut(..3)?.clone_from_slice(value);
			return Some(cframe);
		}
		let [(sx, cx), (sy, cy), (sz, cz)] = [0, 1, 2].map(|axis| value[axis].as_f64().unwrap_or_default().to_radians().sin_cos());
		let turn = if self == Self::Orientation {
			[cy * cz + sy * sx * sz, sy * sx * cz - cy * sz, sy * cx, cx * sz, cx * cz, -sx, cy * sx * sz - sy * cz, sy * sz + cy * sx * cz, cy * cx]
		} else {
			[cy * cz, -cy * sz, sy, cx * sz + sx * sy * cz, cx * cz - sx * sy * sz, -sx * cy, sx * sz - cx * sy * cz, sx * cz + cx * sy * sz, cx * cy]
		};
		numbers.get_mut(3..12)?.clone_from_slice(&turn.map(|number| serde_json::json!(number)));
		Some(cframe)
	}
}

/// A TweenService tween's value `elapsed` seconds into one of its iterations from `from` (to `to`, and
/// back again within the iteration when it reverses), held at the iteration's end past it.
fn tweened(channel: &Channel, tween: &Tween, from: &serde_json::Value, elapsed: f32) -> serde_json::Value {
	let to = tween.to.as_ref().and_then(|to| channel.given(&channel.entered(to), None, Some(from), channel.file_value(channel.facet(tween)).as_ref())).unwrap_or_else(|| from.clone());
	let duration = tween.duration.max(0.0);
	let cycle = tween_cycle(tween);
	if duration <= 0.0 || elapsed >= cycle {
		return channel.written(if tween.reverses { from.clone() } else { to });
	}
	let elapsed = elapsed.max(0.0);
	// reversing, time carries through the turn: the way back is the same curve traced backwards
	let progress = if elapsed <= duration { elapsed / duration } else { 2.0 - elapsed / duration };
	let eased = |progress: f32| ease(progress, Some(tween.easing.as_deref().unwrap_or("Quad")), Some(tween.direction.as_deref().unwrap_or("Out")));
	let alpha = eased(progress);
	// a boolean is true but where the tween stands at false: one to true is from its first step on, one to false until its
	// position rounds to the end, the last 3 % of a Quint's way (TweenService on Enabled, Visible and Anchored, Studio 0.751:
	// also past the end with Back, back again, and through the delay of a repeat)
	let on = |from: bool, to: bool| {
		let alpha = if tween.reverses && (elapsed - duration).abs() < FRAME_SLACK { eased(turn(duration)) } else { alpha };
		if from { to || alpha != 1.0 } else { to && alpha != 0.0 }
	};
	if let (Some(from), Some(to)) = (from.as_bool(), to.as_bool()) {
		return serde_json::Value::Bool(on(from, to));
	}
	// (an IgnoreGuiInset is one too: off where the ScreenInsets are CoreUISafeInsets)
	if channel.property == "ScreenInsets" {
		let ignores = |insets: &serde_json::Value| insets.as_f64() != Some(2.0);
		let (from_on, to_on) = (ignores(from), ignores(&to));
		if from_on != to_on {
			return if on(from_on, to_on) == to_on { to } else { from.clone() };
		}
	}
	channel.interpolate(from, &to, alpha)
}

/// How far a reversing tween of `duration` is in the frame on its turn: TweenService adds its steps of a 60th of a second up in
/// 32 bits, so that one of 0.25 s stands at the end there and one of 0.5 s has just passed it (Studio 0.751).
fn turn(duration: f32) -> f32 {
	let elapsed = (0..(duration * 60.0).round() as u32).fold(0.0f32, |sum, _| sum + 1.0 / 60.0);
	if elapsed <= duration { elapsed / duration } else { 2.0 - elapsed / duration }
}

/// One iteration of a TweenService tween: its duration, twice that when it reverses.
fn tween_cycle(tween: &Tween) -> f32 {
	tween.duration.max(0.0) * if tween.reverses { 2.0 } else { 1.0 }
}

/// Where a class now keeps a property the engine replaced ([`super::load::Replaced`]), as the readers move a file's value there:
/// the names it is written under, with the value they take. An instance made in memory can still hold the old property, which is
/// then written too. None for any other property. A value that is none of the old property's changes nothing, and `unread` says so.
/// A TrussPart's Style keeps its name here ([`StateEvents::channel`] knows both), but a value that is none of its is left out too.
fn moved_property(document: &Document, referent: Ref, name: &str, value: &serde_json::Value, unread: &mut unread::Unread) -> Option<Vec<(&'static str, serde_json::Value)>> {
	let instance = document.dom.get_by_ref(referent)?;
	let mut left_out = || unread.add(&format!("{}.{name}", document.path_of(referent)), &shown(value));
	if instance.class == "TrussPart" && matches!(name, "Style" | "style") {
		let taken = is_style(value);
		if !taken {
			left_out();
		}
		return Some(taken.then(|| (interned(name), value.clone())).into_iter().collect());
	}
	let replaced = super::load::replaced(instance.class.as_str(), name)?;
	let Some(moved) = moved_value(replaced, value) else {
		left_out();
		return Some(Vec::new());
	};
	let own = instance.properties.contains_key(&rbx_dom_weak::ustr(name)).then(|| (interned(name), value.clone()));
	Some(replaced.new_names().iter().map(|&new| (new, moved.clone())).chain(own).collect())
}

/// Whether a TrussPart's Style takes `value`.
fn is_style(value: &serde_json::Value) -> bool {
	is_initial(value) || value.get("add").map_or_else(|| variant(value, Some(&rbx_dom_weak::types::Enum::from_u32(0).into())).is_ok(), |add| add.is_number())
}

/// What the new names of a property take for a playback's `value` of the old one; None for one that is none of its values. An
/// IgnoreGuiInset of true stays one: what it does depends on the ScreenInsets it meets ([`Channel::given`]).
fn moved_value(replaced: &super::load::Replaced, value: &serde_json::Value) -> Option<serde_json::Value> {
	use rbx_dom_weak::types::{BrickColor, Enum};
	let existing: Variant = match replaced.old {
		VariantType::Bool => false.into(),
		VariantType::BrickColor => BrickColor::MediumStoneGrey.into(),
		_ => Enum::from_u32(0).into(),
	};
	// (a UDim stays one: something to add to it and a NaN in it are what they are for the new names)
	let pair = |value: &serde_json::Value, number: fn(&serde_json::Value) -> bool| value.as_array().is_some_and(|pair| pair.len() == 2 && pair.iter().all(number));
	let udim = || value.get("add").map_or_else(|| pair(value, |value| nonfinite::number(value).is_some()), |add| add.is_number() || pair(add, serde_json::Value::is_number));
	if is_initial(value) || (replaced.old == VariantType::UDim && udim()) {
		return Some(value.clone());
	}
	let old = if replaced.old == VariantType::UDim { None } else { variant(value, Some(&existing)).ok() };
	Some(match replaced.moved(&old?)? {
		Variant::Enum(_) if value.as_bool() == Some(true) => value.clone(),
		Variant::Enum(item) => serde_json::json!(item.to_u32()),
		Variant::Font(font) => font_json(&font),
		Variant::Color3uint8(color) => serde_json::json!([color.r, color.g, color.b].map(|channel| channel as f32 / 255.0)),
		_ => return None,
	})
}

/// Whether a set of `name` to `value` changes nothing wherever it goes, being none of its values ([`moved_property`]).
#[doc(hidden)]
pub fn changes_nothing(name: &str, value: &serde_json::Value) -> bool {
	match name {
		"Style" | "style" => !is_style(value),
		_ => super::load::replaced_name(name).is_some_and(|replaced| moved_value(replaced, value).is_none()),
	}
}

/// What an action sets on one instance, under the names it keeps the properties by ([`moved_property`]); a name set itself
/// wins over the one it replaced.
fn moved_sets<'s>(document: &Document, referent: Ref, set: &'s std::collections::BTreeMap<String, serde_json::Value>, unread: &mut unread::Unread) -> std::borrow::Cow<'s, std::collections::BTreeMap<String, serde_json::Value>> {
	let mut sets = std::borrow::Cow::Borrowed(set);
	for (name, value) in set {
		let Some(moved) = moved_property(document, referent, name, value, unread) else {
			continue;
		};
		let sets = sets.to_mut();
		sets.remove(name);
		for (new, value) in moved {
			if !set.contains_key(new) || new == name {
				sets.insert(new.to_string(), value);
			}
		}
	}
	sets
}

/// A tween under the names `referent` keeps its property by ([`moved_property`]); just itself for any other property. One to a
/// value that is none of the property's is left out, as a key with one is, and any of a part's BrickColor: TweenService refuses
/// it (Studio 0.751), where keys are r-object's own.
fn moved_tweens(document: &Document, referent: Ref, tween: &std::sync::Arc<Tween>, unread: &mut unread::Unread) -> Vec<std::sync::Arc<Tween>> {
	let replaced = document.dom.get_by_ref(referent).and_then(|instance| super::load::replaced(instance.class.as_str(), &tween.property));
	if tween.keys.is_empty() && replaced.is_some_and(|replaced| replaced.old == VariantType::BrickColor) {
		unread.add_tween(&format!("{}.{}", document.path_of(referent), tween.property), "Color");
		return Vec::new();
	}
	let mut moved = |value: &serde_json::Value| moved_property(document, referent, &tween.property, value, unread);
	// (which names it has doesn't depend on the value)
	let Some(names) = moved(&serde_json::json!({"initial": true})) else {
		return vec![tween.clone()];
	};
	let to = tween.to.as_ref().map(|to| moved(to).unwrap_or_default());
	let keys: Vec<_> = tween.keys.iter().map(|key| (key, moved(&key.value).unwrap_or_default())).collect();
	let named = |values: &[(&str, serde_json::Value)], name: &str| values.iter().find(|(new, _)| *new == name).map(|(_, value)| value.clone());
	names
		.iter()
		.map(|(name, _)| Tween {
			property: name.to_string(),
			to: to.as_ref().and_then(|to| named(to, name)),
			keys: keys.iter().filter_map(|(key, values)| Some(TweenKey { value: named(values, name)?, ..TweenKey::clone(key) })).collect(),
			..Tween::clone(tween)
		})
		.filter(|tween| tween.to.is_some() || !tween.keys.is_empty())
		.map(std::sync::Arc::new)
		.collect()
}

/// A FontFace as a playback writes one.
fn font_json(font: &rbx_dom_weak::types::Font) -> serde_json::Value {
	serde_json::json!({"family": font.family, "weight": font.weight.as_u16(), "style": font.style.as_u8()})
}

/// Whether `property` is the time of a Lighting: ClockTime, or its other name.
fn is_time(document: &Document, referent: Ref, property: &str) -> bool {
	matches!(property, "ClockTime" | "TimeOfDay") && document.dom.get_by_ref(referent).is_some_and(|instance| instance.class == "Lighting")
}

/// A value written to a Lighting's `property` ([`is_time`]) as its ClockTime takes it: ClockTime takes a number, TimeOfDay text
/// or a number read as text, either of them something to add and `{"initial": true}`.
fn time_value(property: &str, value: &serde_json::Value) -> Result<serde_json::Value> {
	// (an infinity becomes 0 in Studio as any number outside the day does: `Channel::written`)
	let number = |value: &serde_json::Value| nonfinite::number(value).map(|number| serde_json::json!(if number.is_finite() { number } else { 1e30 }));
	// a NaN is 20:45:52 there (Studio 0.751)
	const NAN_TIME: f64 = 20.0 + 45.0 / 60.0 + 52.0 / 3600.0;
	let text = property == "TimeOfDay";
	let taken = match value {
		serde_json::Value::Object(map) if map.get("initial").and_then(|flag| flag.as_bool()) == Some(true) => Some(value.clone()),
		serde_json::Value::Object(map) => map.get("add").and_then(number).map(|add| serde_json::json!({"add": add})),
		serde_json::Value::String(_) | serde_json::Value::Number(_) if text => {
			let written = value.as_str().map_or_else(|| value.to_string(), str::to_string);
			let Some(hours) = super::environment::time_of_day(&written) else {
				bail!("{} is not a time (\"18:00:00\")", shown(value));
			};
			Some(serde_json::json!(hours))
		}
		_ if text => None,
		value if nonfinite::number(value).is_some_and(f64::is_nan) => Some(serde_json::json!(NAN_TIME)),
		value => number(value),
	};
	taken.with_context(|| format!("{} is not {}", shown(value), takes(&if text && value.get("add").is_none() { Variant::String(String::new()) } else { Variant::Float32(0.0) })))
}

/// A TweenService tween as a Roblox client steps it, once a frame after the frame's scripts and before
/// its render (TweenService's clock is the frames' steps; a headless and a rendered client step it by
/// RenderStepped's deltaTime, 1/60 s each frame): in the frame it is played in it takes the property
/// from every tween before (they write no more) and takes its first step, so that frame draws it a
/// step in, from the value the property had then (that frame's sets before or after the Play
/// included); a delay counts those steps until they reach it, its last frame writing nothing and its
/// leftover dropped, and the playing steps start from that frame; an iteration ends at the first frame
/// its steps reach its length (twice that reversing, the turn's time carried), writing its end, and a
/// repeat starts again from the next frame, after the delay again when it has one, from the same start
/// value. A set is lost in a frame the tween writes (fixtures: notes/render.md "Playback"). Tweens of a CFrame and of its
/// facets ([`Facet`]) run together, only one of the same property ending the other: each frame the last played steps first
/// and the first played last, each writing what it is of, so that the first played shows where two write the same
/// (Studio 0.751; a delay or a repeat keeps a tween's place in that order).
struct Running {
	tween: std::sync::Arc<Tween>,
	facet: Option<Facet>,
	/// The value it goes from (its facet's), taken at its first playing step.
	from: Option<serde_json::Value>,
	/// Where the steps of the current phase are counted from: the frame before the one the tween was
	/// played in, the frame its delay ended in, or the frame its last iteration ended in.
	origin: f32,
	/// Counting its delay (no writes) rather than playing.
	delaying: bool,
	/// Iterations finished.
	done: i32,
}

/// One property of one instance over a playback: what sets and tweens it, in time order, or a
/// keyframe tween holding it at every moment.
#[doc(hidden)]
pub struct Channel {
	#[doc(hidden)]
	pub referent: Ref,
	/// One timeline under the public name, including writes under the file or legacy name.
	#[doc(hidden)]
	pub property: &'static str,
	/// The other name, set alike where the instance holds it.
	#[doc(hidden)]
	pub alias: Option<&'static str>,
	/// CharacterMesh's legacy name takes an int64 instead of a URI.
	#[doc(hidden)]
	pub integer_id: bool,
	/// A BrickColor (Team.TeamColor): a colour's number. There are none between two, and none a sum away.
	#[doc(hidden)]
	pub brick_color: bool,
	/// The value in the file (or the class's default).
	#[doc(hidden)]
	pub initial: Option<serde_json::Value>,
	#[doc(hidden)]
	pub events: Vec<(f32, Event)>,
	#[doc(hidden)]
	pub keyframes: Vec<std::sync::Arc<Tween>>,
	/// Pre-sorted and pre-resolved keyframe entries (populated in [`Channel::finalize`]), one list per tween.
	#[doc(hidden)]
	pub sorted_keyframes: Vec<(Option<Facet>, Vec<Key<serde_json::Value>>)>,
	/// Precomputed state immediately after each event in `events` (populated in [`Channel::finalize`]),
	/// so [`Channel::at`] runs in O(log E) with bit-for-bit identical results.
	#[doc(hidden)]
	pub states: Vec<(f32, ChannelState)>,
	/// How many of `events` (sorted) `states` follow: a live scene's later events go on from there ([`live`])
	#[doc(hidden)]
	pub done: usize,
	/// Some of those is a tween's play
	#[doc(hidden)]
	pub tweens: bool,
}

#[doc(hidden)]
pub enum ChannelState {
	Value {
		json: Option<serde_json::Value>,
		/// Lazily converted primary property Variant (base document state is invariant across frames)
		primary: std::sync::OnceLock<Variant>,
		/// Lazily converted alias property Variant (`Some(None)` when instance lacks the alias property)
		alias: std::sync::OnceLock<Option<Variant>>,
	},
	/// TweenService tweens' iterations over `base` (None: one of them writes it all), in the order they write.
	Tween { base: Option<serde_json::Value>, steps: Vec<Step> },
}

/// A tween's iteration: its value `t - start` into it from `from` ([`tweened`]).
#[derive(Clone)]
#[doc(hidden)]
pub struct Step {
	start: f32,
	from: serde_json::Value,
	tween: std::sync::Arc<Tween>,
	facet: Option<Facet>,
}

impl ChannelState {
	fn value(json: Option<serde_json::Value>) -> Self {
		Self::Value { json, primary: std::sync::OnceLock::new(), alias: std::sync::OnceLock::new() }
	}
}

#[doc(hidden)]
pub enum Event {
	/// The value from this time on (an action's `set` or `enabled`), and what it is of a CFrame.
	Set(serde_json::Value, Option<Facet>),
	/// A TweenService tween starts.
	Tween(std::sync::Arc<Tween>),
}

/// Keep integer JSON exact even above f64's last consecutive integer. Recordings can also
/// spell an ID as a floating-point number.
fn character_mesh_id(value: &serde_json::Value) -> Option<i64> {
	value.as_i64().or_else(|| {
		let number = value.as_f64()?;
		let range = i64::MIN as f64..-(i64::MIN as f64);
		(value.is_f64() && range.contains(&number)).then_some(number as i64)
	})
}

impl Channel {
	/// What an action or a tween writes ([`resolved_value`]) where the property is at `current`. A true on ScreenInsets is an
	/// IgnoreGuiInset's: DeviceSafeInsets where they are CoreUISafeInsets, else what they are
	/// (create.roblox.com/docs/reference/engine/classes/ScreenGui#IgnoreGuiInset). Nothing for something to add to a BrickColor.
	fn given(&self, value: &serde_json::Value, facet: Option<Facet>, current: Option<&serde_json::Value>, initial: Option<&serde_json::Value>) -> Option<serde_json::Value> {
		if self.brick_color && value.get("add").is_some() {
			return None;
		}
		if self.property == "ScreenInsets" && value.as_bool() == Some(true) {
			return match current.or(initial).cloned() {
				Some(insets) if insets.as_f64() != Some(2.0) => Some(insets),
				_ => Some(serde_json::json!(1)),
			};
		}
		resolved_value(value, facet, current, initial)
	}

	/// Limit each written sample, leaving the tween's target alone. Later changes start from what was written.
	fn written(&self, value: serde_json::Value) -> serde_json::Value {
		if nonfinite::is_field_of_view(self.property)
			&& let Some(fov) = nonfinite::number(&value)
		{
			return nonfinite::json(nonfinite::written_field_of_view(self.property, fov as f32) as f64);
		}
		// (Lighting's alone has the name.) A time outside the day becomes 0 in Studio (0.751), on a tween's way too
		if self.property == "ClockTime" && value.as_f64().is_some_and(|hours| !(0.0..24.0).contains(&(hours as f32))) {
			return serde_json::json!(0);
		}
		value
	}

	/// What a tween of this channel writes of a CFrame: it keeps the name the playback gave it.
	fn facet(&self, tween: &Tween) -> Option<Facet> {
		if self.property == "CFrame" { Facet::named(&tween.property) } else { None }
	}

	/// The value in the file, or a facet's of it.
	fn file_value(&self, facet: Option<Facet>) -> Option<serde_json::Value> {
		let initial = self.initial.as_ref()?;
		facet.map_or_else(|| Some(initial.clone()), |facet| facet.read(initial))
	}

	/// A tween's or a key's value as the channel keeps it: a ViewportFrame's field of view in radians (an action's comes so from
	/// [`nonfinite::taken`]).
	fn entered<'a>(&self, value: &'a serde_json::Value) -> std::borrow::Cow<'a, serde_json::Value> {
		if nonfinite::in_radians(self.property) { std::borrow::Cow::Owned(nonfinite::viewport_value(value)) } else { std::borrow::Cow::Borrowed(value) }
	}

	/// Check the spelling used by the recording before the two names share one timeline.
	fn check_asset(&self, name: &str, value: &serde_json::Value) -> Result<()> {
		if self.integer_id && !value.is_object() {
			if self.alias == Some(name) && (character_mesh_id(value).is_none() || value.as_f64().is_some_and(|number| number.fract() != 0.0)) {
				bail!("playback: CharacterMesh.{name} takes an integer asset ID, got {}", shown(value));
			}
			if name == self.property && !value.is_string() {
				bail!("playback: CharacterMesh.{name} takes a content URI, got {}", shown(value));
			}
		}
		Ok(())
	}

	/// A tween's `to` and keys as a set of the property would take them, before it plays: on its way a value of another form
	/// would leave the property as it was, without a word. A property r-object doesn't know, and a NaN or an infinity a set
	/// passes over, go by.
	fn check_tween(&self, document: &Document, tween: &Tween) -> Result<()> {
		tween.to.iter().chain(tween.keys.iter().map(|key| &key.value)).try_for_each(|value| self.check_value(document, &tween.property, value))
	}

	/// A value of `property` (the name the playback gave it), an `add` among them, as a set of the property would take it.
	fn check_value(&self, document: &Document, property: &str, value: &serde_json::Value) -> Result<()> {
		/// Whether `added` in [`resolved_value`] has a number for every one of the base's.
		fn adds(base: &serde_json::Value, add: &serde_json::Value) -> bool {
			match (base, add) {
				(serde_json::Value::Number(_), add) => add.is_number(),
				(serde_json::Value::Array(base), serde_json::Value::Array(add)) => base.len() == add.len() && base.iter().zip(add).all(|(base, add)| adds(base, add)),
				(serde_json::Value::Array(base), add) => add.is_number() && base.iter().all(|base| adds(base, add)),
				_ => false,
			}
		}
		let instance = document.dom.get_by_ref(self.referent);
		let named = |name: &str| instance.and_then(|instance| props::get(instance, name));
		let Some(existing) = named(property).or_else(|| self.alias.and_then(|_| named(self.property))) else {
			return Ok(());
		};
		// (an IgnoreGuiInset's: [`Channel::given`])
		if self.property == "ScreenInsets" && value.as_bool() == Some(true) {
			return Ok(());
		}
		let value = match value.as_object() {
			Some(map) if map.get("initial").and_then(|flag| flag.as_bool()) == Some(true) => return Ok(()),
			Some(map) if map.contains_key("add") => {
				if self.initial.as_ref().is_some_and(|initial| adds(initial, &map["add"])) {
					return Ok(());
				}
				&map["add"]
			}
			_ => value,
		};
		if nonfinite::taken(instance, property, value).is_none() {
			return Ok(());
		}
		self.primary_variant(value, Some(existing)).with_context(|| format!("playback: {}.{property}", document.path_of(self.referent)))?;
		Ok(())
	}

	fn interpolate(&self, from: &serde_json::Value, to: &serde_json::Value, alpha: f32) -> serde_json::Value {
		// Asset IDs step like their URI aliases. Numeric interpolation invents IDs and rounds large keys. The numbers between two
		// BrickColors are other ones or none, and those between two ScreenInsets other insets.
		if self.integer_id || self.brick_color || self.property == "ScreenInsets" {
			return if alpha < 1.0 { from.clone() } else { to.clone() };
		}
		let value = lerp_value(from, to, alpha);
		if nonfinite::in_radians(self.property) {
			// a frame without a view (0, and less, which is written as 0) gets one, or loses it, at once
			let none = |value: &serde_json::Value| nonfinite::number(value).is_some_and(|fov| fov <= 0.0);
			if none(from) || none(to) {
				return self.written(if alpha < 1.0 { from.clone() } else { to.clone() });
			}
			// (between two views an easing that goes below 0 on its way keeps one: a camera's least)
			if let Some(fov) = nonfinite::number(&value).filter(|fov| !fov.is_nan()) {
				return self.written(nonfinite::json(fov.max(1f64.to_radians())));
			}
		}
		self.written(value)
	}

	fn primary_variant(&self, value: &serde_json::Value, existing: Option<&Variant>) -> Result<Variant> {
		use rbx_dom_weak::types::Content;
		if !self.integer_id {
			return variant(value, existing);
		}
		if let Some(id) = character_mesh_id(value) {
			let content = if id > 0 { Content::from_uri(format!("rbxassetid://{id}")) } else { Content::none() };
			return Ok(Variant::Content(content));
		}
		variant(value, Some(&Variant::Content(Content::none())))
	}

	fn alias_variant(&self, value: &serde_json::Value, old: &Variant) -> Result<Variant> {
		if !self.integer_id {
			return variant(value, Some(old));
		}
		if let Some(id) = character_mesh_id(value) {
			return Ok(Variant::Int64(id));
		}
		// A URI without a numeric ID (including a clear) must not leave the old asset as a fallback.
		let uri = value.as_str().context("expected an asset ID or content URI")?;
		let id = match r_object_assets::ContentId::parse(uri) {
			Ok(r_object_assets::ContentId::Asset { id, .. }) => i64::try_from(id).unwrap_or_default(),
			_ => 0,
		};
		Ok(Variant::Int64(id))
	}

	#[doc(hidden)]
	pub fn finalize(&mut self, grid: &[f32]) {
		let initial = self.initial.as_ref();
		if !self.keyframes.is_empty() {
			self.sorted_keyframes = self
				.keyframes
				.iter()
				.map(|tween| {
					let mut keys: Vec<&TweenKey> = tween.keys.iter().collect();
					keys.sort_by(|a, b| a.at.total_cmp(&b.at));
					let facet = self.facet(tween);
					let held = self.file_value(facet);
					let keys = keys
						.into_iter()
						.map(|key| {
							let entered = self.entered(&key.value);
							let given = self.given(&entered, None, held.as_ref(), held.as_ref());
							let value = given.or_else(|| held.clone().filter(|_| self.brick_color)).unwrap_or_else(|| entered.into_owned());
							(key.at, value, key.easing.clone(), key.direction.clone())
						})
						// (a ViewportFrame ignores a NaN here as in a set)
						.filter(|(_, value, ..)| !nonfinite::in_radians(self.property) || nonfinite::number(value).is_none_or(|fov| !fov.is_nan()))
						.collect();
					(facet, keys)
				})
				.collect();
			// (keys of the whole property leave its sets and other tweens nothing; those of a facet, what they don't write)
			if self.sorted_keyframes.iter().any(|(facet, _)| facet.is_none()) {
				return;
			}
		}
		// sets and plays in time order, an action's before a tween's at one time; the tweens stepped frame
		// by frame on the playback's grid as a Roblox client steps them ([`Running`])
		self.events.sort_by(|a, b| a.0.total_cmp(&b.0));
		let events = &self.events;
		let current = |value: &Option<serde_json::Value>| value.clone().or_else(|| self.initial.clone());
		// (a BrickColor is at a tween's goal at once)
		let start = |value: &Option<serde_json::Value>| current(value).filter(|_| !self.brick_color);
		let previous_frame = |t: f32| match grid.partition_point(|&frame| frame < t - KEY_SLACK) {
			0 => t - EMISSION_STEP,
			index => grid[index - 1],
		};
		let mut value: Option<serde_json::Value> = None;
		// (in the order they were played)
		let mut running: Vec<Running> = Vec::new();
		let mut states: Vec<(f32, ChannelState)> = Vec::with_capacity(events.len());
		let mut next = 0usize;
		let mut last: Option<f32> = None;
		loop {
			// the next frame: the next event's, or the next one of the grid while a tween runs
			let after = |t: f32| last.is_none_or(|last| t > last + 1e-6);
			let event_time = events.get(next).map(|(time, _)| *time);
			let time = if !running.is_empty() {
				let index = grid.partition_point(|&frame| last.is_some_and(|last| frame <= last + 1e-6));
				match (grid.get(index).copied(), event_time) {
					(Some(frame), Some(event)) if event < frame - 1e-6 && after(event) => event,
					(Some(frame), _) => frame,
					(None, Some(event)) => event,
					(None, None) => break,
				}
			} else {
				match event_time {
					Some(event) => event,
					None => break,
				}
			};
			last = Some(time);
			let first = next;
			while next < events.len() && events[next].0 <= time + 1e-6 {
				next += 1;
			}
			let here = &events[first..next];
			// the frame's sets, and its plays: a tween takes the property from the one of the same name before, before either
			// steps (that one writes no more, its value stays the last it wrote)
			let mut set_here = false;
			for (_, event) in here {
				match event {
					Event::Set(set, facet) => {
						// (lost where a tween writes the same: its step comes after the frame's scripts)
						value = self.given(set, *facet, current(&value).as_ref(), initial).map(|v| self.written(v)).or(value);
						set_here = true;
					}
					Event::Tween(tween) => {
						let facet = self.facet(tween);
						running.retain(|run| run.facet != facet);
						running.push(Running { tween: tween.clone(), facet, from: None, origin: previous_frame(time), delaying: tween.delay > 0.0, done: 0 });
					}
				}
			}
			// the frame's tween steps, the first played writing last
			let base = value.clone();
			let mut steps: Vec<Step> = Vec::new();
			let mut ended = false;
			for index in (0..running.len()).rev() {
				let run = &mut running[index];
				let (tween, facet) = (run.tween.clone(), run.facet);
				if run.delaying {
					// the delay ends in the frame its steps reach it, which writes nothing
					if time - run.origin >= tween.delay - FRAME_SLACK {
						run.delaying = false;
						run.origin = time;
					}
					continue;
				}
				let now = current(&value);
				if run.from.is_none() {
					run.from = start(&value).and_then(|now| facet.map_or_else(|| Some(now.clone()), |facet| facet.read(&now)));
				}
				let write = |wrote: serde_json::Value| match facet {
					Some(facet) => now.as_ref().and_then(|now| facet.write(now, &wrote)),
					None => Some(wrote),
				};
				let Some(from) = run.from.clone() else {
					// nothing to go from (a value r-object cannot read): the end at once
					value = tween.to.as_ref().and_then(|to| self.given(&self.entered(to), facet, None, initial)).map(|v| self.written(v)).or(value);
					running.remove(index);
					ended = true;
					continue;
				};
				let elapsed = time - run.origin;
				let cycle = tween_cycle(&tween);
				if cycle <= 0.0 || elapsed >= cycle - FRAME_SLACK {
					// the iteration ends: its end value, then the next one from the next frame
					value = write(tweened(self, &tween, &from, cycle));
					ended = true;
					run.done += 1;
					if tween.repeat_count < 0 || run.done <= tween.repeat_count {
						run.origin = time;
						run.delaying = tween.delay > 0.0;
					} else {
						running.remove(index);
					}
				} else {
					value = write(tweened(self, &tween, &from, elapsed));
					steps.push(Step { start: run.origin, from, tween, facet });
				}
			}
			// (an end is the frame's alone where another goes on: that one shows from the next)
			let state = if ended || steps.is_empty() {
				ChannelState::value(value.clone())
			} else {
				ChannelState::Tween { base: base.filter(|_| steps.iter().all(|step| step.facet.is_some())), steps }
			};
			// the same piece goes on: one state per change
			let same = match (states.last().map(|(_, state)| state), &state) {
				(Some(ChannelState::Value { json: a, .. }), ChannelState::Value { json: b, .. }) => a == b,
				(Some(ChannelState::Tween { steps: a, .. }), ChannelState::Tween { base, steps: b }) => {
					(base.is_none() || !set_here) && a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.start.to_bits() == b.start.to_bits() && std::sync::Arc::ptr_eq(&a.tween, &b.tween))
				}
				_ => false,
			};
			if !same {
				states.push((time, state));
			}
		}
		self.states = states;
		self.done = self.events.len();
		self.tweens = self.events.iter().any(|(_, event)| matches!(event, Event::Tween(_)));
	}

	/// Whether this is an Enabled or a TimeScale with more than plain values set: a tween, or a set that reads the value
	/// before it (`add`) or the file's (`initial`).
	fn works_out_switch(&self) -> bool {
		matches!(self.property, "Enabled" | "TimeScale") && (!self.keyframes.is_empty() || self.events.iter().any(|(_, event)| !matches!(event, Event::Set(value, _) if plain_switch(value))))
	}

	/// An effect's switches or TimeScales as this channel ([`Channel::works_out_switch`]) has them at each frame: each
	/// change, and each value set.
	fn switch_events(&self, class: &str, grid: &[f32], timeline: &mut Timeline) {
		let (enabled, scale) = (self.property == "Enabled" && switchable(class), self.property == "TimeScale" && timed(class));
		if !enabled && !scale {
			return;
		}
		let mut before = None;
		let mut next = 0;
		for &frame in grid {
			let first = next;
			next += self.events[first..].partition_point(|(at, _)| *at <= frame + 1e-6);
			let Some(value) = self.at(frame).or_else(|| (next > 0).then(|| self.initial.clone()).flatten()) else { continue };
			if next == first && before.as_ref() == Some(&value) {
				continue;
			}
			if enabled {
				timeline.enabled.extend(value.as_bool().map(|on| (frame, on)));
			} else if let Some(scale) = value.as_f64() {
				let scale = props::time_scale_of(scale as f32);
				timeline.time_scale.push((quantize_step(grid, frame), scale));
				timeline.spawn_scale.push((frame, scale));
			}
			before = Some(value);
		}
	}

	/// Whether the property has another value at `to` than at `from`.
	fn differs(&self, from: f32, to: f32) -> bool {
		if self.keyframes.is_empty() {
			let index = |t: f32| self.states.partition_point(|(time, _)| *time <= t + 1e-6);
			let last = index(to);
			// (the same set all along)
			if index(from) == last && (last == 0 || matches!(self.states[last - 1].1, ChannelState::Value { .. })) {
				return false;
			}
		}
		let value = |t: f32| self.at(t).or_else(|| self.initial.clone());
		value(from) != value(to)
	}

	/// The property at `t`; None while nothing has changed it.
	#[doc(hidden)]
	pub fn at(&self, t: f32) -> Option<serde_json::Value> {
		if !self.keyframes.is_empty() {
			// (a key back to a value the file doesn't hold is still `{"initial": true}`: until the next one nothing has changed)
			let unheld = |value: &serde_json::Value| value.get("initial").is_some();
			let mut held = self.event_value(t);
			for (facet, keys) in &self.sorted_keyframes {
				let value = match sample_keys(keys, t, None) {
					None => continue,
					Some(KeySample::Key(value)) if unheld(value) => continue,
					Some(KeySample::Between(a, b, _)) if unheld(a) || unheld(b) => continue,
					Some(KeySample::Key(value)) => self.written(value.clone()),
					Some(KeySample::Between(a, b, alpha)) => self.interpolate(a, b, alpha),
				};
				held = match facet {
					Some(facet) => held.as_ref().or(self.initial.as_ref()).and_then(|cframe| facet.write(cframe, &value)).or(held),
					None => Some(value),
				};
			}
			return held;
		}
		self.event_value(t)
	}

	/// The two ends of a range, or one number twice, at `t`; `now` where it holds neither.
	fn range_at(&self, t: f32, now: (f32, f32)) -> (f32, f32) {
		let value = if t.is_finite() { self.at(t) } else { None };
		let number = |value: &serde_json::Value| value.as_f64().map(|value| value as f32);
		match value.as_ref().or(self.initial.as_ref()) {
			Some(serde_json::Value::Array(ends)) if ends.len() == 2 => number(&ends[0]).zip(number(&ends[1])).unwrap_or(now),
			Some(value) => number(value).map_or(now, |value| (value, value)),
			None => now,
		}
	}

	/// When something first changes it, of what the playback still has.
	fn first_change(&self) -> f32 {
		if self.keyframes.is_empty() { self.states.first().map_or(f32::INFINITY, |(at, _)| *at) } else { f32::NEG_INFINITY }
	}

	/// What the sets and the tweens without keys leave of it at `t`; None before the first, and under keys of the whole property.
	fn event_value(&self, t: f32) -> Option<serde_json::Value> {
		let index = self.states.partition_point(|(time, _)| *time <= t + 1e-6);
		if index == 0 {
			return None;
		}
		match &self.states[index - 1].1 {
			ChannelState::Value { json, .. } => json.clone(),
			ChannelState::Tween { base, steps } => steps.iter().fold(base.clone(), |value, step| {
				let wrote = tweened(self, &step.tween, &step.from, t - step.start);
				match step.facet {
					Some(facet) => value.as_ref().or(self.initial.as_ref()).and_then(|cframe| facet.write(cframe, &wrote)),
					None => Some(wrote),
				}
			}),
		}
	}

	/// Reads the part's size (the file's before its first write) at `t` without cloning `serde_json::Value` on the common
	/// non-tweened path.
	fn part_size_at(&self, t: f32) -> Option<Vec3> {
		let to_vec3 = |value: &serde_json::Value| -> Option<Vec3> {
			let values = value.as_array().filter(|values| values.len() == 3)?;
			Some(Vec3::new(values[0].as_f64().unwrap_or_default() as f32, values[1].as_f64().unwrap_or_default() as f32, values[2].as_f64().unwrap_or_default() as f32))
		};
		if self.keyframes.is_empty() {
			let index = self.states.partition_point(|(time, _)| *time <= t + 1e-6);
			if index == 0 {
				return self.initial.as_ref().and_then(to_vec3);
			}
			if let ChannelState::Value { json, .. } = &self.states[index - 1].1 {
				return json.as_ref().or(self.initial.as_ref()).and_then(to_vec3);
			}
		}
		self.at(t).as_ref().and_then(to_vec3)
	}

	/// Reads a scalar property at `t` without cloning `serde_json::Value` on the common non-tweened path.
	#[doc(hidden)]
	pub fn at_f32(&self, t: f32) -> Option<f32> {
		if self.keyframes.is_empty() {
			let index = self.states.partition_point(|(time, _)| *time <= t + 1e-6);
			if index == 0 {
				return None;
			}
			if let ChannelState::Value { json, .. } = &self.states[index - 1].1 {
				return json.as_ref().and_then(|v| v.as_f64()).map(|v| v as f32);
			}
		}
		self.at(t).and_then(|v| v.as_f64()).map(|v| v as f32)
	}
}

/// What an action or tween with `class` applies to: every instance of that class (or one inheriting
/// it) at or under each target; without one, the targets.
fn of_class(document: &Document, targets: Vec<Ref>, class: Option<&str>) -> Vec<Ref> {
	match class {
		None => targets,
		Some(class) => targets.into_iter().flat_map(|target| descendants(document, target)).filter(|&referent| document.dom.get_by_ref(referent).is_some_and(|instance| props::is_a(instance, class))).collect(),
	}
}


/// What draws nothing in the world but changes the Lighting it is in: post effects, a Sky, an
/// Atmosphere.
fn environment_class(class: &str) -> bool {
	matches!(class, "Sky" | "Atmosphere" | "BloomEffect" | "BlurEffect" | "ColorCorrectionEffect" | "ColorGradingEffect" | "DepthOfFieldEffect" | "SunRaysEffect")
}

#[cfg(test)]
thread_local! {
	/// The instances [`in_gui`] has looked at
	static GUI_STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Whether `referent` is a GUI or a GUI object, or in one: whatever it is, it is then part of what that GUI is drawn from (its image goes by all it
/// holds, an effect too, and a ViewportFrame's Sky is the frame's own). `known`: this by the instance, so that many under the same ones ask those once.
fn in_gui(document: &Document, referent: Ref, known: &mut std::collections::HashMap<Ref, bool>) -> bool {
	let (mut path, mut current) = (Vec::new(), referent);
	let within = loop {
		if let Some(&within) = known.get(&current) {
			break within;
		}
		let Some(instance) = document.dom.get_by_ref(current) else { break false };
		#[cfg(test)]
		GUI_STEPS.set(GUI_STEPS.get() + 1);
		path.push(current);
		if props::is_a(instance, "GuiBase") {
			break true;
		}
		current = instance.parent();
	};
	known.extend(path.into_iter().map(|at| (at, within)));
	within
}

/// The classes `enabled` turns on and off: effects, lights, Highlights, and post effects (with a Sky
/// and an Atmosphere, which a playback keeps out of the Lighting while their Enabled is false).
fn switchable(class: &str) -> bool {
	matches!(class, "ParticleEmitter" | "Trail" | "Beam" | "PointLight" | "SpotLight" | "SurfaceLight" | "Highlight" | "Fire" | "Smoke" | "Sparkles") || environment_class(class)
}

/// Whether an `enabled` action switches `instance` (`referent`, at or under one of its `targets`): what
/// is switchable, of its class if it names one. A Sky, an Atmosphere or a post effect only when its path
/// or class is named: under a broader path (`--disable ""`, bisecting a frame) it is the look the effects
/// play in, not one of them.
fn switches(action: &Action, instance: &Instance, referent: Ref, targets: &[Ref]) -> bool {
	let class = instance.class.as_str();
	switchable(class) && action.class.as_deref().is_none_or(|named| props::is_a(instance, named)) && (!environment_class(class) || action.class.is_some() || targets.contains(&referent))
}

/// `{"initial": true}`: the file's value.
fn is_initial(value: &serde_json::Value) -> bool {
	value.get("initial").and_then(|flag| flag.as_bool()) == Some(true)
}

/// An Enabled or a TimeScale [`effect_events`] reads as it is, not `{"initial": true}` or an `add`.
fn plain_switch(value: &serde_json::Value) -> bool {
	value.is_boolean() || value.is_number()
}

/// Whether `action` sets an Enabled or a TimeScale by the value before it or the file's, which only a resolution works out
/// ([`Channel::works_out_switch`]).
fn sets_a_worked_switch(action: &Action) -> bool {
	["Enabled", "TimeScale"].iter().any(|name| action.set.get(*name).is_some_and(|value| !plain_switch(value)))
}

/// The classes with a TimeScale (`timeScale` sets it).
fn timed(class: &str) -> bool {
	matches!(class, "ParticleEmitter" | "Fire" | "Smoke" | "Sparkles" | "Explosion")
}

/// How an `"emit"` mode plays a ParticleEmitter by its EmitCount, EmitDelay and EmitDuration
/// attributes, a convention effect scripts use (r-object's own reading of it, not measured in Studio).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ByAttributes {
	/// `"attributes"`: EmitCount (5 without one) EmitDelay after the call (at once without one), and
	/// Enabled from the call until EmitDuration after it, 0 without one (an emitter enabled in the file
	/// is switched off at once too).
	Attributes,
	/// `"immediate"`: the same without the delay: EmitCount at once whatever its EmitDelay.
	Immediate,
	/// `"cutscene"`: cutscene timing: after EmitDelay, enabled for EmitDuration when it is above 0 (no burst), else EmitCount emitted
	/// (`ParticleEmitter:Emit`'s own 16 without one).
	Cutscene,
	/// `"delayed"`: r-object's rule before 2026-10-10, which the Studio timeline runs were captured with
	/// and still play (`studio::calibrate::timeline`'s runner): EmitCount (5 without one) after
	/// EmitDelay, and enabled from then for EmitDuration when it is above 0.
	Delayed,
}

impl ByAttributes {
	pub fn parse(mode: &str) -> Result<Self> {
		Ok(match mode {
			"attributes" => Self::Attributes,
			"immediate" => Self::Immediate,
			"cutscene" => Self::Cutscene,
			"delayed" => Self::Delayed,
			other => bail!("playback: emit {other:?} (a count, \"attributes\", \"immediate\", \"cutscene\" or \"delayed\")"),
		})
	}

	/// An emitter's events for an emit called at `at` (each at the first frame at or after its
	/// time, as a script's waits end).
	fn schedule(self, instance: &Instance, grid: &[f32], at: f32, timeline: &mut Timeline) {
		let delay = props::attribute_number(instance, "EmitDelay").unwrap_or(0.0).max(0.0);
		let duration = props::attribute_number(instance, "EmitDuration").unwrap_or(0.0).max(0.0);
		let count = |default: f32| props::attribute_number(instance, "EmitCount").unwrap_or(default).max(0.0).round() as u32;
		match self {
			// Enabled = true, then Enabled = false Duration later, both from the call
			Self::Attributes | Self::Immediate => {
				let burst = if self == Self::Attributes { at + delay } else { at };
				timeline.emits.push(Burst::at(quantize(grid, burst), count(5.0)));
				timeline.enabled.push((quantize(grid, at), true));
				timeline.enabled.push((quantize(grid, at + duration), false));
			}
			Self::Cutscene if duration > 0.0 => {
				timeline.enabled.push((quantize(grid, at + delay), true));
				timeline.enabled.push((quantize(grid, at + delay + duration), false));
			}
			Self::Cutscene => timeline.emits.push(Burst::at(quantize(grid, at + delay), count(16.0))),
			Self::Delayed => {
				let start = quantize(grid, at + delay);
				timeline.emits.push(Burst::at(start, count(5.0)));
				if duration > 0.0 {
					timeline.enabled.push((start, true));
					timeline.enabled.push((quantize(grid, at + delay + duration), false));
				}
			}
		}
	}
}

/// One burst of an emitter's playback: when and how many. It leaves from where the emitter's part or
/// attachment is at that time, the frame's particle step ([`Action::cframe`]).
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct Burst {
	#[doc(hidden)]
	pub at: f32,
	#[doc(hidden)]
	pub count: u32,
}

impl Burst {
	#[doc(hidden)]
	pub fn at(at: f32, count: u32) -> Self {
		Self { at, count }
	}
}

/// A change of a [`ScaleCurve`]: `(time, scale_after, cumulative_integral_at_time)`.
type Knot = (f32, f32, f32);

/// Precomputed piecewise-linear integral of a sorted `(time, scale)` step function from `start`.
/// Produces bit-for-bit identical `f32` results to [`Timeline::integral`] in O(log N) time.
#[derive(Clone, Debug, Default, PartialEq)]
#[doc(hidden)]
pub struct ScaleCurve {
	valid: bool,
	/// True when every active scale is non-negative (so the integral is non-decreasing in time).
	monotonic: bool,
	start: f32,
	initial_scale: f32,
	/// Of the knots let go of, those that hold at the emitter's calls ([`ScaleCurve::folded`]): there are more with each, so its copies share them
	#[doc(hidden)]
	pub called: grown::Grown<Knot>,
	/// Active knots strictly after `start`, but those.
	#[doc(hidden)]
	pub knots: Vec<Knot>,
}

impl ScaleCurve {
	#[doc(hidden)]
	pub fn from_scales(scales: &[(f32, f32)], start: f32) -> Self {
		let mut initial_scale = scales.first().map(|(_, scale)| *scale).unwrap_or(1.0);
		let mut monotonic = initial_scale >= 0.0;
		let mut knots = Vec::new();
		let mut total = 0.0f32;
		let mut previous = start;
		let mut scale = initial_scale;
		for &(time, next) in scales {
			if time <= start {
				scale = next;
				initial_scale = next;
				monotonic = next >= 0.0;
				continue;
			}
			total += (time - previous) * scale;
			knots.push((time, next, total));
			previous = time;
			scale = next;
			monotonic &= next >= 0.0;
		}
		Self { valid: true, monotonic, start, initial_scale, called: Default::default(), knots }
	}

	fn valid_for(&self, start: f32) -> bool {
		self.valid && self.start.to_bits() == start.to_bits()
	}

	/// Takes the curve on through `scales` appended to those it was made from, each after `start` and the last of them:
	/// the curve [`ScaleCurve::from_scales`] makes from them all, bit for bit (the same sums in the same order).
	fn extend(&mut self, scales: &[(f32, f32)]) {
		let (mut previous, mut scale, mut total) = self.held(f32::INFINITY).unwrap_or((self.start, self.initial_scale, 0.0f32));
		for &(time, next) in scales {
			total += (time - previous) * scale;
			self.knots.push((time, next, total));
			previous = time;
			scale = next;
			self.monotonic &= next >= 0.0;
		}
	}

	/// The last change before `t`.
	fn held(&self, t: f32) -> Option<Knot> {
		let before = |&(time, ..): &Knot| time < t;
		let own = self.knots.last().filter(|last| before(last)).or_else(|| self.knots.get(self.knots.partition_point(before).checked_sub(1)?)).copied();
		let newest = self.called.last().filter(|last| own.is_none_or(|own| own.0 < last.0));
		newest.and_then(|_| self.called.last_before(before)).filter(|called| own.is_none_or(|own| own.0 < called.0)).or(own)
	}

	/// The curve up to `cut`, the changes before it, of which only those stay that the moments `read`, the `calls` and what comes from
	/// `cut` on go by: there [`ScaleCurve::at`] gives what it gave, and so does the curve taken on through the later changes
	/// ([`ScaleCurve::extend`]), bit for bit. `calls`: those since the last time. What those before go by stays from the one on that holds at `first`.
	fn folded(&self, cut: f32, read: &[f32], calls: &[Burst], first: f32) -> Self {
		visited(read.len() + calls.len());
		let mut knots: Vec<Knot> = read.iter().map(|&t| t.min(cut)).chain([cut]).filter_map(|t| self.held(t)).collect();
		knots.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
		knots.dedup_by_key(|knot| knot.0);
		let mut called = self.called.clone();
		called.forget(called.partition_point(|&(time, ..)| time < first).saturating_sub(1));
		for knot in calls.iter().filter_map(|call| self.held(call.at.min(cut))) {
			if called.last().is_none_or(|last| last.0 < knot.0) {
				called.push(knot);
			}
		}
		Self { called, knots, ..*self }
	}

	/// The curve as it was before `end`: without what changed from then on.
	fn before(&self, end: f32) -> Self {
		let before = |&(time, ..): &Knot| time < end;
		let knots = &self.knots[..self.knots.partition_point(before)];
		visited(knots.len());
		let mut called = self.called.clone();
		called.truncate(called.partition_point(before));
		Self { called, knots: knots.to_vec(), ..*self }
	}

	/// Its last change: when, and the scale from then on.
	fn last(&self) -> (f32, f32) {
		self.held(f32::INFINITY).map_or((self.start, self.initial_scale), |(time, scale, _)| (time, scale))
	}

	#[doc(hidden)]
	pub fn at(&self, t: f32) -> f32 {
		match self.held(t) {
			Some((previous, scale, total)) => total + (t - previous).max(0.0) * scale,
			None => (t - self.start).max(0.0) * self.initial_scale,
		}
	}
}

/// What happens to one emitter or trail over the playback.
#[derive(Clone, Debug, Default, PartialEq)]
#[doc(hidden)]
pub struct Timeline {
	/// (time, enabled)
	#[doc(hidden)]
	pub enabled: Vec<(f32, bool)>,
	/// (time, TimeScale) for ageing: from the step of the frame it is set in
	#[doc(hidden)]
	pub time_scale: Vec<(f32, f32)>,
	/// (time, TimeScale) for spawning and dying: from the step after the frame it is set in
	#[doc(hidden)]
	pub spawn_scale: Vec<(f32, f32)>,
	#[doc(hidden)]
	pub emits: Vec<Burst>,
	#[doc(hidden)]
	pub clears: Vec<f32>,
	/// (time, offset) of each Beam:SetTextureOffset
	#[doc(hidden)]
	pub offsets: Vec<(f32, f32)>,
	/// (from, 1 or 0) of each turn of the viewer's camera to the emitter and away from it ([`Timeline::watched`]); empty: in
	/// view all along
	#[doc(hidden)]
	pub seen: Vec<(f32, f32)>,
	#[doc(hidden)]
	pub time_curve: ScaleCurve,
	#[doc(hidden)]
	pub spawn_curve: ScaleCurve,
	/// What its clocks go on from, where a live scene let go of what set them before ([`Timeline::fold`])
	#[doc(hidden)]
	pub folded: Option<std::sync::Arc<Folded>>,
}

/// An emitter's clocks as they stood before a frame of a live scene, `cut` ([`Timeline::fold`]).
#[doc(hidden)]
#[derive(Debug, PartialEq)]
pub struct Folded {
	cut: f32,
	time: ScaleCurve,
	spawn: ScaleCurve,
	/// The Emits that waited for the viewer to come back ([`Timeline::watched`]) and did by the cut, by when they were told: when they were given, and
	/// whether a Clear had taken them
	given: grown::Grown<(f32, f32, bool)>,
}

impl Timeline {
	/// Lets go of what switched it and set its TimeScale before `cut`, but the last of each. Its clocks stay what they are
	/// from there on and at the moments `read`, those particles still out were emitted at, and its `calls`; Rate goes on from a scan taken
	/// through `cut` ([`Resolved::rate_prefixes`]). What it goes on from is given back.
	#[doc(hidden)]
	pub fn fold(&mut self, cut: f32, read: &[f32], calls: &[Burst]) -> std::sync::Arc<Folded> {
		self.fold_given(cut, read, calls, Default::default())
	}

	/// [`Timeline::fold`] for a timeline [`Timeline::watched`] from `base`: its turns in and out of the view before `cut` go too, but the last
	/// of them, and what came of the Emits told before that stays.
	#[doc(hidden)]
	pub fn fold_watched(&mut self, base: &Timeline, cut: f32, read: &[f32]) -> std::sync::Arc<Folded> {
		self.seen.drain(..self.seen.partition_point(|&(from, _)| from < cut).saturating_sub(1));
		// (out of the view there, its clocks since it left are worked out again when it is back)
		let left = self.seen.first().filter(|&&(_, seen)| seen <= 0.0).map(|&(left, _)| left);
		let read: Vec<f32> = read.iter().copied().chain(left).collect();
		// (what came of those given before the last cut is known)
		let (mut given, since) = self.folded.as_ref().map_or((Default::default(), f32::NEG_INFINITY), |folded| (folded.given.clone(), folded.cut));
		let first = base.emits.first().map_or(f32::INFINITY, |burst| burst.at);
		given.forget(given.partition_point(|&(told, ..)| told < first));
		let new = self.emits.partition_point(|burst| burst.at <= since)..self.emits.partition_point(|burst| burst.at <= cut);
		visited(new.len());
		for (told, came) in base.emits[new.clone()].iter().zip(&self.emits[new]).filter(|(told, came)| told.at != came.at || told.count != came.count) {
			// (a Clear takes all of a frame or none: one of nothing says nothing of the others)
			given.push((told.at, came.at, told.count > 0 && came.count == 0));
		}
		let calls = std::mem::take(&mut self.emits);
		let folded = self.fold_given(cut, &read, &calls, given);
		self.emits = calls;
		folded
	}

	fn fold_given(&mut self, cut: f32, read: &[f32], calls: &[Burst], given: grown::Grown<(f32, f32, bool)>) -> std::sync::Arc<Folded> {
		let since = self.folded.as_ref().map_or(f32::NEG_INFINITY, |folded| folded.cut);
		let first = calls.first().map_or(f32::INFINITY, |call| call.at);
		let calls = &calls[calls.partition_point(|call| call.at < since)..calls.partition_point(|call| call.at < cut)];
		let folded = |curve: &ScaleCurve| curve.folded(cut, read, calls, first);
		let folded = std::sync::Arc::new(Folded { cut, time: folded(&self.time_curve), spawn: folded(&self.spawn_curve), given });
		for (scales, curve, first) in [(&mut self.time_scale, &mut self.time_curve, &folded.time), (&mut self.spawn_scale, &mut self.spawn_curve, &folded.spawn)] {
			scales.splice(..scales.partition_point(|&(time, _)| time < cut), [first.last()]).for_each(drop);
			curve.called = first.called.clone();
			curve.knots.splice(..curve.knots.partition_point(|&(time, ..)| time < cut), first.knots.iter().copied()).for_each(drop);
		}
		self.enabled.drain(..self.enabled.partition_point(|&(time, _)| time < cut).saturating_sub(1));
		self.folded = Some(folded.clone());
		folded
	}

	/// Its switches from the one on that holds at `t`.
	fn switches_from(&self, t: f32) -> Vec<(f32, bool)> {
		let switches = &self.enabled[self.enabled.partition_point(|&(time, _)| time <= t + 1e-6).saturating_sub(1)..];
		visited(switches.len());
		switches.to_vec()
	}

	/// The most switches or TimeScales it holds before `cut`.
	fn clock_events_before(&self, cut: f32) -> usize {
		let scales = [&self.time_scale, &self.spawn_scale].map(|scales| scales.partition_point(|&(time, _)| time < cut));
		scales.into_iter().fold(self.enabled.partition_point(|&(time, _)| time < cut), usize::max)
	}

	/// The lengths of its lists of events: enabled, time_scale, spawn_scale, emits, clears, offsets.
	#[doc(hidden)]
	pub fn lens(&self) -> [usize; 6] {
		[self.enabled.len(), self.time_scale.len(), self.spawn_scale.len(), self.emits.len(), self.clears.len(), self.offsets.len()]
	}

	fn sorted(mut self, start: f32) -> Self {
		self.enabled.sort_by(|a, b| a.0.total_cmp(&b.0));
		self.time_scale.sort_by(|a, b| a.0.total_cmp(&b.0));
		self.spawn_scale.sort_by(|a, b| a.0.total_cmp(&b.0));
		self.emits.sort_by(|a, b| a.at.total_cmp(&b.at));
		self.clears.sort_by(f32::total_cmp);
		self.offsets.sort_by(|a, b| a.0.total_cmp(&b.0));
		self.with_curves(start)
	}

	#[doc(hidden)]
	pub fn with_curves(mut self, start: f32) -> Self {
		visited(self.time_scale.len() + self.spawn_scale.len() + self.folded.as_ref().map_or(0, |folded| folded.time.knots.len() + folded.spawn.knots.len()));
		let Some(folded) = &self.folded else {
			self.time_curve = ScaleCurve::from_scales(&self.time_scale, start);
			self.spawn_curve = ScaleCurve::from_scales(&self.spawn_scale, start);
			return self;
		};
		(self.time_curve, self.spawn_curve) = (folded.time.clone(), folded.spawn.clone());
		for (scales, curve) in [(&self.time_scale, &mut self.time_curve), (&self.spawn_scale, &mut self.spawn_curve)] {
			curve.extend(&scales[scales.partition_point(|&(time, _)| time < folded.cut)..]);
		}
		self
	}

	/// Takes its curves (from `start`) on through the TimeScales from `lens` on, put behind those before them: what
	/// [`Timeline::with_curves`] makes of them all. False, and nothing done, where the curves aren't those before.
	#[doc(hidden)]
	pub fn extend_curves(&mut self, lens: [usize; 6], start: f32) -> bool {
		let after = |scales: &[(f32, f32)]| scales.first().is_none_or(|&(time, _)| time > start);
		if !self.time_curve.valid_for(start) || !self.spawn_curve.valid_for(start) || lens[1] == 0 || lens[2] == 0 || !after(&self.time_scale[lens[1]..]) || !after(&self.spawn_scale[lens[2]..]) {
			return false;
		}
		self.time_curve.extend(&self.time_scale[lens[1]..]);
		self.spawn_curve.extend(&self.spawn_scale[lens[2]..]);
		true
	}

	/// `base` as an emitter goes through it that a camera has in view by turns (`view`: from when on, 1 in view, 0
	/// out of it; [`ViewerKey`]), its clocks from `start`. Out of the view Rate gives nothing ([`Timeline::runs`]), an Emit waits for the
	/// frame the emitter comes back in, of `grid` (one that still waits isn't there, and one that a Clear takes first gives nothing), and its
	/// clocks go on by the TimeScale it comes back with. All that goes on from `folded` where what came before was let go of
	/// ([`Timeline::fold_watched`]).
	#[doc(hidden)]
	pub fn watched(base: &Timeline, view: &[(f32, f32)], grid: &[f32], folded: Option<&std::sync::Arc<Folded>>, start: f32) -> Self {
		Self::watched_on(Default::default(), base, view, grid, folded, start)
	}

	/// [`Timeline::watched`] where what came of the first Emits is known, and those of the Clears (`calls`). None is there that waits for the
	/// emitter to come back: those are the last ones.
	fn watched_on((mut emits, mut clears): (Vec<Burst>, Vec<f32>), base: &Timeline, view: &[(f32, f32)], grid: &[f32], folded: Option<&std::sync::Arc<Folded>>, start: f32) -> Self {
		let told = &base.emits[emits.len()..];
		emits.extend(told.iter().map_while(|&burst| Self::given(burst, base, view, grid, folded)));
		visited(base.enabled.len() + base.clears.len() - clears.len() + base.offsets.len());
		clears.extend_from_slice(&base.clears[clears.len()..]);
		Self { enabled: base.enabled.clone(), emits, clears, offsets: base.offsets.clone(), ..Self::watched_clocks(base, view, folded, start) }
	}

	/// Its Emits and Clears before `at`, taken out of it, or copied where something else holds it too.
	fn calls_before(timeline: &mut std::sync::Arc<Self>, at: f32) -> (Vec<Burst>, Vec<f32>) {
		let emits = timeline.emits.partition_point(|burst| burst.at < at);
		let clears = timeline.clears.partition_point(|&clear| clear < at);
		let Some(timeline) = std::sync::Arc::get_mut(timeline) else {
			visited(emits + clears);
			return (timeline.emits[..emits].to_vec(), timeline.clears[..clears].to_vec());
		};
		timeline.emits.truncate(emits);
		timeline.clears.truncate(clears);
		(std::mem::take(&mut timeline.emits), std::mem::take(&mut timeline.clears))
	}

	/// What becomes of an Emit told to `base` by the `view`: when it is given, and whether a Clear took it before (none of its particles). None: it
	/// waits, and so do those after it.
	fn given(burst: Burst, base: &Timeline, view: &[(f32, f32)], grid: &[f32], folded: Option<&std::sync::Arc<Folded>>) -> Option<Burst> {
		visited(1);
		let left = folded.map_or(0, |folded| view.partition_point(|&(from, _)| from < folded.cut).saturating_sub(1));
		let view = &view[left..];
		let frame = grid.partition_point(|&frame| frame < burst.at - 1e-6);
		let Some(turn) = view.partition_point(|&(from, _)| index_before(grid, frame) >= from).checked_sub(1) else {
			// (told before the turns that are left)
			let given = folded.and_then(|folded| folded.given.get(folded.given.partition_point(|&(told, ..)| told < burst.at))).filter(|&(told, ..)| told == burst.at);
			return Some(given.map_or(burst, |(_, at, lost)| Burst { at, count: if lost { 0 } else { burst.count } }));
		};
		if view[turn].1 > 0.0 {
			return Some(burst);
		}
		let back = view[turn..].iter().find(|&&(_, seen)| seen > 0.0)?.0;
		let at = *grid.get(grid.partition_point(|&frame| frame <= back))?;
		// (a Clear told before it in its own frame doesn't take it)
		let lost = base.clears.get(base.clears.partition_point(|&clear| clear <= burst.at)).is_some_and(|&clear| clear <= at);
		Some(Burst { at, count: if lost { 0 } else { burst.count } })
	}

	/// The clocks of [`Timeline::watched`].
	fn watched_clocks(base: &Timeline, view: &[(f32, f32)], folded: Option<&std::sync::Arc<Folded>>, start: f32) -> Self {
		visited(view.len());
		let cut = folded.map_or(f32::NEG_INFINITY, |folded| folded.cut);
		let view = &view[view.partition_point(|&(from, _)| from < cut).saturating_sub(1)..];
		// one that was out of the view at the cut and is back goes by the TimeScale it came back with since it left, before the cut
		let left = view.first().filter(|&&(left, seen)| seen <= 0.0 && left < cut && view.len() > 1).map(|&(left, _)| left);
		let folded = match (folded, left) {
			(Some(folded), Some(left)) if left > start => Some(std::sync::Arc::new(Folded { cut: left, time: folded.time.before(left), spawn: folded.spawn.before(left), given: folded.given.clone() })),
			(_, Some(_)) => None,
			(folded, None) => folded.cloned(),
		};
		let clocks = |scales: &[(f32, f32)], curve: fn(&Folded) -> &ScaleCurve| {
			let mut scales = waited(scales, view);
			if let Some(folded) = &folded {
				scales.splice(..scales.partition_point(|&(time, _)| time < folded.cut), [curve(folded).last()]).for_each(drop);
			}
			scales
		};
		Self {
			time_scale: clocks(&base.time_scale, |folded| &folded.time),
			spawn_scale: clocks(&base.spawn_scale, |folded| &folded.spawn),
			seen: view.to_vec(),
			folded,
			..Default::default()
		}
		.with_curves(start)
	}

	/// Whether the step from `t` on gives particles: not out of the viewer's view.
	#[doc(hidden)]
	pub fn runs(&self, t: f32) -> bool {
		self.seen.is_empty() || step_value(&self.seen, t) > 0.0
	}

	/// Whether the view's new turns only add to this timeline, `base` [`Timeline::watched`] by a view before them (its curves from
	/// `start`): no Emit waits for the emitter to come back, and its TimeScale stays what it was as it left.
	#[doc(hidden)]
	pub fn watch_extends(&self, base: &Timeline, turns: &[(f32, f32)], start: f32) -> bool {
		let Some(&(first, _)) = turns.first() else {
			return false;
		};
		let left = self.seen.last().filter(|&&(_, seen)| seen <= 0.0).map_or(first, |&(from, _)| from);
		first > start
			&& self.seen.last().is_none_or(|&(from, _)| from < first)
			&& turns.windows(2).all(|pair| pair[0].0 < pair[1].0)
			&& base.emits.last().is_none_or(|burst| burst.at <= left)
			&& [&base.time_scale, &base.spawn_scale].into_iter().all(|list| list.last().is_none_or(|&(time, _)| time <= left))
			&& self.time_curve.valid_for(start)
			&& self.spawn_curve.valid_for(start)
	}

	/// A corrected mount can change visibility for an interval already stepped. A
	/// turn at the last stepped frame affects only the next interval.
	#[doc(hidden)]
	pub fn same_clocks_before(&self, other: &Self, end: f32) -> bool {
		if std::ptr::eq(self, other) {
			return true;
		}
		// (one let go of what came before some frame, and so what the other holds from then is the same)
		let from = [self, other].into_iter().filter_map(|timeline| timeline.folded.as_ref()).map(|folded| folded.cut).fold(f32::NEG_INFINITY, f32::max);
		let since = |scales: &[(f32, f32)]| {
			let since = scales.partition_point(|&(at, _)| at < from)..scales.partition_point(|&(at, _)| at < end.max(from));
			visited(since.len());
			since
		};
		let same = |a: &[(f32, f32)], b: &[(f32, f32)]| a[since(a)] == b[since(b)];
		// (back in the view, its clocks may go another way from before that frame on: [`Timeline::watched`])
		let clocks = |timeline: &Self| [timeline.time_curve.at(end), timeline.spawn_curve.at(end)].map(f32::to_bits);
		same(&self.time_scale, &other.time_scale) && same(&self.spawn_scale, &other.spawn_scale) && same(&self.seen, &other.seen) && clocks(self) == clocks(other)
	}

	#[doc(hidden)]
	pub fn enabled_at(&self, t: f32) -> bool {
		if let Some(&(last_t, on)) = self.enabled.last()
			&& last_t <= t + 1e-6
		{
			return on;
		}
		let index = self.enabled.partition_point(|(time, _)| *time <= t + 1e-6);
		index > 0 && self.enabled[index - 1].1
	}

	/// Earliest enable event `(time, true)` strictly after `t + 1e-6`, if any.
	fn next_enabled_after(&self, t: f32) -> Option<f32> {
		let index = self.enabled.partition_point(|(time, _)| *time <= t + 1e-6);
		self.enabled[index..].iter().inspect(|_| visited(1)).find(|(_, on)| *on).map(|&(time, _)| time)
	}

	/// Forced switches ([`Action::force`], in time order) win: from the first on only they switch it,
	/// and its emits while forced off are dropped.
	fn force(&mut self, switches: &[(f32, bool)]) {
		let Some(&(first, _)) = switches.first() else {
			return;
		};
		self.enabled.retain(|(time, _)| *time < first - 1e-6);
		self.enabled.extend_from_slice(switches);
		let off = |t: f32| {
			let index = switches.partition_point(|(time, _)| *time <= t + 1e-6);
			index > 0 && !switches[index - 1].1
		};
		self.emits.retain(|burst| !off(burst.at));
	}

	/// Out of the world (`spans`: (time, in the world) from the start, [`world_spans`]) a Roblox client runs
	/// nothing of an emitter: taken out, its particles are gone and it emits no more; parented back in it
	/// starts as one switched on in that frame (its Rate counted from there), and an Emit made while it was
	/// out leaves then (`fixtures/playback-timing.luau` "parentout", a 0.747 client on its exact frame
	/// clock: a Rate 10 emitter switched on, parented out after 9 frames and in after 21 showed only the
	/// particle of its seventh frame back, as its switched-on twin's first; one under a Model parented out
	/// and back alike; three emitted 3 frames after it was parented out, back in 3 frames later, left in
	/// that frame). Trails, Beams and the legacy Fire, Smoke and Sparkles alike (`fixtures/playback-timing.luau`
	/// "parentout2", the same client and clock, three sessions; [`world_runs`]): a Trail taken out, or its
	/// part's Model, keeps nothing of what it left and starts afresh where it is back (one switched off and on
	/// keeps both pieces); a Beam's TextureSpeed scroll starts again at 0 back in, as a beam switched on does
	/// (0.387 of its length behind its twin's, which had scrolled for 334 frames: 0.398 by that); a Fire, a
	/// Smoke and a Sparkles parented out and back hold what their twins switched on that frame hold (light
	/// 471 / 97 / 261 against 453 / 96 / 254; on throughout 544 / 1,394 / 572). Studio recordings hide what
	/// is not there with Enabled, so this decides hand-written playbacks.
	fn in_world(mut self, spans: &[(f32, bool)]) -> Self {
		let world_at = |t: f32| {
			let index = spans.partition_point(|(time, _)| *time <= t + 1e-6);
			index == 0 || spans[index - 1].1
		};
		let mut times: Vec<f32> = self.enabled.iter().map(|&(time, _)| time).chain(spans.iter().map(|&(time, _)| time)).collect();
		times.sort_by(f32::total_cmp);
		times.dedup();
		let mut enabled = Vec::new();
		for time in times {
			let on = self.enabled_at(time) && world_at(time);
			if enabled.last().is_none_or(|&(_, last)| last != on) {
				enabled.push((time, on));
			}
		}
		self.enabled = enabled;
		// gone with what the frame it leaves in spawned: out of the world it takes no step (a clear keeps its
		// own frame's births)
		for pair in spans.windows(2) {
			if pair[0].1 && !pair[1].1 {
				self.clears.push(pair[1].0 + 1e-5);
			}
		}
		self.emits = std::mem::take(&mut self.emits)
			.into_iter()
			.filter_map(|burst| {
				if world_at(burst.at) {
					return Some(burst);
				}
				spans.iter().inspect(|_| visited(1)).find(|&&(time, inside)| inside && time > burst.at + 1e-6).map(|&(time, _)| Burst::at(time, burst.count))
			})
			.collect();
		self
	}

	/// This one where its emitter is never in the world, for a scan of its Rate that is through `from`: nothing is given, and its clocks go on.
	fn never_in_world(&self, from: f32, start: f32) -> Self {
		let clears = &self.clears[self.clears.partition_point(|&clear| clear <= from + 1e-6).saturating_sub(1)..];
		visited(clears.len() + self.seen.len());
		let (time_scale, spawn_scale, seen) = (self.time_scale.clone(), self.spawn_scale.clone(), self.seen.clone());
		Self { enabled: vec![(start, false)], time_scale, spawn_scale, clears: clears.to_vec(), seen, folded: self.folded.clone(), ..Default::default() }.with_curves(start)
	}

	/// An Explosion goes off each time it enters the world, as when it is first parented there, and once
	/// for what went off with it in a frame. Recording live-1 of 2026-12-24 (studio-automation, Studio 0.751 at its
	/// normal pace, eight Explosions a picture): taken out 6 or 40 frames after going off they show nothing while
	/// they are out, and put back 10, 14 or 54 frames later all eight look 4, 12 and 24 frames on as new ones do.
	/// Out of the world it is gone ([`Timeline::in_world`]).
	fn goes_off_entering(mut self, spans: &[(f32, bool)]) -> Self {
		for pair in spans.windows(2) {
			if !pair[0].1 && pair[1].1 && !self.emits.iter().any(|burst| (burst.at - pair[1].0).abs() < 1e-5) {
				self.emits.push(Burst::at(pair[1].0, 1));
			}
		}
		self
	}

	/// The last moment by `t` its clocks are known at: while an emitter is out of the view they go by the TimeScale it will come back with
	/// ([`Timeline::watched`]).
	fn known_to(&self, t: f32) -> f32 {
		self.seen.last().filter(|&&(_, seen)| seen <= 0.0).map_or(t, |&(left, _)| left.min(t))
	}

	fn last_clear(&self, t: f32) -> Option<f32> {
		if let Some(&last) = self.clears.last()
			&& last <= t + 1e-6
		{
			return Some(last);
		}
		let index = self.clears.partition_point(|&time| time <= t + 1e-6);
		(index > 0).then(|| self.clears[index - 1])
	}

	/// The first moment this one is another than `now` at: of its switches and TimeScales from `clocks` on, and its calls after `calls`.
	fn parts_from(&self, now: &Self, clocks: f32, calls: f32) -> f32 {
		fn parts<T: Copy>(a: &[(f32, T)], b: &[(f32, T)], from: f32, same: impl Fn(T, T) -> bool) -> f32 {
			visited(a.len() + b.len());
			if a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.0 == b.0 && same(a.1, b.1)) {
				return f32::INFINITY;
			}
			let at = |list: &[(f32, T)], t: f32| list.partition_point(|&(time, _)| time <= t).checked_sub(1).map(|index| list[index].1);
			let apart = |t: f32| match (at(a, t), at(b, t)) {
				(Some(a), Some(b)) => !same(a, b),
				(a, b) => a.is_some() != b.is_some(),
			};
			a.iter().chain(b).map(|&(time, _)| time).filter(|&time| time >= from && apart(time)).fold(f32::INFINITY, f32::min)
		}
		fn call<T: Copy + PartialEq>(a: &[T], b: &[T], after: f32, at: impl Fn(T) -> f32) -> f32 {
			let [a, b] = [a, b].map(|list| &list[list.partition_point(|&call| at(call) <= after)..]);
			visited(a.len() + b.len());
			let same = a.iter().zip(b).take_while(|(a, b)| a == b).count();
			a.get(same).into_iter().chain(b.get(same)).map(|&call| at(call)).fold(f32::INFINITY, f32::min)
		}
		let scales = |a: f32, b: f32| a.to_bits() == b.to_bits();
		parts(&self.enabled, &now.enabled, clocks, |a, b| a == b)
			.min(parts(&self.time_scale, &now.time_scale, clocks, scales))
			.min(parts(&self.spawn_scale, &now.spawn_scale, clocks, scales))
			.min(call(&self.emits, &now.emits, calls, |burst| burst.at))
			.min(call(&self.clears, &now.clears, calls, |at| at))
	}

	/// What the step of a frame that switches an emitter off goes by besides the particles it had: the last Clear, and whether an
	/// Emit of that frame waits for it.
	fn calls_at(&self, frame: f32) -> (f32, bool) {
		let end = self.emits.partition_point(|burst| burst.at <= frame + 1e-6);
		let waits = self.emits[..end].iter().rev().take_while(|burst| burst.at > frame - 1e-6).any(|burst| burst.count > 0);
		(self.last_clear(frame).unwrap_or(f32::NEG_INFINITY), waits)
	}

	fn cleared_between(&self, previous: f32, frame: f32) -> bool {
		let Some(&last) = self.clears.last() else {
			return false;
		};
		if last <= previous {
			return false;
		}
		let index = self.clears.partition_point(|&clear| clear <= previous);
		self.clears.get(index).is_some_and(|&clear| clear <= frame + 1e-6)
	}

	/// Particle time at `t`: the integral of TimeScale from the start (TimeScale slows ageing and
	/// emission alike: notes/render.md "Particles").
	#[doc(hidden)]
	pub fn particle_time(&self, start: f32, t: f32) -> f32 {
		if self.time_curve.valid_for(start) {
			self.time_curve.at(t)
		} else {
			Self::integral(&self.time_scale, start, t)
		}
	}

	/// The spawning clock at `t`: as particle time, but a TimeScale set in a frame counts from the
	/// frame's next step.
	#[doc(hidden)]
	pub fn spawn_time(&self, start: f32, t: f32) -> f32 {
		if self.spawn_curve.valid_for(start) {
			self.spawn_curve.at(t)
		} else {
			Self::integral(&self.spawn_scale, start, t)
		}
	}

	#[doc(hidden)]
	pub fn integral(scales: &[(f32, f32)], start: f32, t: f32) -> f32 {
		let mut total = 0.0;
		let mut previous = start;
		let mut scale = scales.first().map(|(_, scale)| *scale).unwrap_or(1.0);
		for &(time, next) in scales {
			if time <= start {
				scale = next;
				continue;
			}
			if time >= t {
				break;
			}
			total += (time - previous) * scale;
			previous = time;
			scale = next;
		}
		total + (t - previous).max(0.0) * scale
	}
}

/// The TimeScales an emitter's clocks go by that is in view by turns (`view`, as [`Timeline::watched`] takes it): each stretch out of
/// it goes by the one the emitter has as it comes back.
fn waited(scales: &[(f32, f32)], view: &[(f32, f32)]) -> Vec<(f32, f32)> {
	visited(scales.len() + view.len());
	let (mut waited, mut taken) = (Vec::with_capacity(scales.len()), 0);
	for pair in view.windows(2).filter(|pair| pair[0].1 <= 0.0) {
		let changed = [pair[0].0, pair[1].0].map(|t| scales.partition_point(|&(time, _)| time <= t));
		if changed[0] < changed[1] {
			waited.extend_from_slice(&scales[taken..changed[0]]);
			waited.push((pair[0].0, scales[changed[1] - 1].1));
			taken = changed[1];
		}
	}
	waited.extend_from_slice(&scales[taken..]);
	waited
}

/// The time of the frame before `frame` of `grid`, from which on the viewer's turn of that frame counts.
fn index_before(grid: &[f32], frame: usize) -> f32 {
	frame.checked_sub(1).map_or(f32::NEG_INFINITY, |before| grid[before.min(grid.len() - 1)])
}

/// A step function's value at `t`: from its time on, the first one before it too (1 where there is none).
fn step_value(list: &[(f32, f32)], t: f32) -> f32 {
	match list.partition_point(|(time, _)| *time <= t) {
		0 => list.first().map_or(1.0, |&(_, value)| value),
		index => list[index - 1].1,
	}
}

pub use in_scene::Undo;

#[doc(hidden)]
pub mod live;
mod grown;
mod live_emitters;
mod unread;
mod flown;
pub(crate) use live::Changes;

/// A property's name for as long as the process runs: a resolution keys its channels by it without
/// borrowing the playback ([`Resolved`] outlives the playback's growth in a live scene).
fn interned(name: &str) -> &'static str {
	rbx_dom_weak::ustr(name).as_str()
}

/// A motion key as its track holds it: its moment, the target's world CFrame then, its easing.
fn track_key(motion: &Motion, rest: Affine3A, key: &MotionKey) -> Result<Key<Affine3A>> {
	let pose = if motion.relative { rest * affine(&key.cframe, Affine3A::IDENTITY)? } else { affine(&key.cframe, rest)? };
	Ok((key.at, pose, key.easing.clone(), key.direction.clone()))
}

/// An effect's timeline from the file's state, before the playback's events (None for what has none): an
/// emitter, trail or legacy effect enabled in the file runs from the start (the prewarm before it), at its TimeScale.
fn file_timeline(instance: &Instance, prewarm: f32) -> Option<Timeline> {
	let class = instance.class.as_str();
	if !matches!(class, "ParticleEmitter" | "Trail" | "Beam" | "Fire" | "Smoke" | "Sparkles" | "ForceField" | "Explosion") {
		return None;
	}
	let mut timeline = Timeline::default();
	// an Explosion is not switched on: it goes off (below); a ForceField's systems run on and it
	// shows while Visible, fading in when shown after the start ([`Resolved::forcefield_onset`])
	let on = match class {
		"Explosion" => false,
		"ForceField" => true,
		_ => props::bool(instance, "Enabled", true),
	};
	if on {
		timeline.enabled.push((-prewarm, true));
	}
	if timed(class) {
		timeline.time_scale.push((-prewarm, props::time_scale(instance)));
		timeline.spawn_scale.push((-prewarm, props::time_scale(instance)));
	}
	Some(timeline)
}

/// The effects a playback takes out of the world and back, by instance: their timeline before that, and when each is in the world
type OutOfWorld = std::collections::HashMap<Ref, (Timeline, Vec<(f32, bool)>)>;
/// A reference property's keys: the instance, the property and each key's moment and referent
type RefKeys = (Ref, &'static str, Vec<(f32, Ref)>);

/// The most particles that are made of an emitter's bursts still out, the first of them first. A Roblox client makes about as many:
/// all of an `Emit(24000)`, some 60,000 of an `Emit(100000)`, counted once the others' lifetimes had passed (studio-automation
/// inbox-emit, 2026-12-27). It draws none while more than 16,000 are out ([`crate::render::particles`]).
const MOST_OF_BURSTS: u64 = 1 << 16;

thread_local! {
	static VISITED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Notes how many of an emitter's calls, switches, sets or frames were gone through, for the tests that count them ([`visits`]).
#[doc(hidden)]
pub fn visited(count: usize) {
	if crate::testing::on() {
		VISITED.with(|visited| visited.set(visited.get() + count));
	}
}

/// How many this thread has gone through (tests).
#[doc(hidden)]
pub fn visits() -> usize {
	VISITED.with(std::cell::Cell::get)
}

/// How many particles are made of a burst of `count` alone, each giving `emit_count` of them (a legacy effect's; else one). What
/// comes after the burst still counts all of it.
#[doc(hidden)]
pub fn made_of_burst(count: u32, emit_count: Option<u32>) -> u64 {
	(u64::from(count) * u64::from(emit_count.unwrap_or(1))).min(MOST_OF_BURSTS)
}

/// The particles made of an emitter's bursts so far that may still be out at the next one, by the longest life there is.
#[derive(Default)]
#[doc(hidden)]
pub struct BurstsOut {
	/// Each burst that particles were made of: its frame, its particle time and how many
	made: std::collections::VecDeque<(f32, f32, u64)>,
	out: u64,
}

impl BurstsOut {
	/// Lets go of those that are older at particle time `now` than any can get.
	fn expire(&mut self, now: f32) {
		while let Some(&(_, before, made)) = self.made.front()
			&& now - before > LONGEST_LIFE
		{
			self.made.pop_front();
			self.out -= made;
		}
	}

	/// How many particles are made of the next `burst`, at particle time `born`: as many as there is room for.
	fn make(&mut self, burst: &Burst, born: f32, emit_count: Option<u32>) -> u64 {
		self.expire(born);
		let made = made_of_burst(burst.count, emit_count).min(MOST_OF_BURSTS - self.out);
		if made > 0 {
			self.made.push_back((burst.at, born, made));
			self.out += made;
		}
		made
	}
}

/// Where an action's effect events go: each effect's timeline, or, for an effect the playback takes out of the world
/// and back, the timeline before that (`raw`, a live scene's: [`Resolved::out_of_world`]); each one given events is
/// noted in `touched` with its lists' lengths before ([`Timeline::lens`]).
struct TimelineSink<'m> {
	timelines: &'m mut std::collections::HashMap<Ref, Timeline>,
	raw: Option<&'m mut OutOfWorld>,
	touched: Option<&'m mut std::collections::HashMap<Ref, [usize; 6]>>,
	/// The effects' Enabled and TimeScale that [`Channel::switch_events`] gives, not the actions one by one
	worked: Option<&'m std::collections::HashSet<(Ref, &'static str)>>,
}

impl TimelineSink<'_> {
	fn takes(&self, referent: Ref, property: &'static str) -> bool {
		self.worked.is_none_or(|worked| !worked.contains(&(referent, property)))
	}

	fn get(&mut self, referent: Ref) -> Option<&mut Timeline> {
		let raw = self.raw.as_deref().is_some_and(|raw| raw.contains_key(&referent));
		let timeline = if raw { self.raw.as_deref_mut().and_then(|map| map.get_mut(&referent)).map(|(timeline, _)| timeline) } else { self.timelines.get_mut(&referent) }?;
		if let Some(touched) = self.touched.as_deref_mut() {
			touched.entry(referent).or_insert_with(|| timeline.lens());
		}
		Some(timeline)
	}
}

/// The instances at or under `target` an action reaches: all of them, or, for an action given again to instances that
/// came later (a live scene's: [`live`]), those (each at or under it).
fn reached<'r>(document: &Document, target: Ref, reach: Option<&'r [Ref]>) -> std::borrow::Cow<'r, [Ref]> {
	match reach {
		Some(reach) => std::borrow::Cow::Borrowed(reach),
		None => std::borrow::Cow::Owned(descendants(document, target)),
	}
}

/// What an action's `set` and `parent` apply to of its `targets` ([`of_class`]): for an action given again to instances that
/// came later, those of its class, and none without a class (a target itself is never one of them).
fn set_on(action: &Action, document: &Document, targets: Vec<Ref>, reach: Option<&[Ref]>) -> Vec<Ref> {
	match (reach, action.class.as_deref()) {
		(None, class) => of_class(document, targets, class),
		(Some(_), None) => Vec::new(),
		(Some(reach), Some(class)) => reach.iter().copied().filter(|&referent| document.dom.get_by_ref(referent).is_some_and(|instance| props::is_a(instance, class))).collect(),
	}
}

/// The frame a recording's clear at `time` belongs to when it notes that something left the world: r-engine writes that clear
/// 0.00001 s after the frame's time rounded to five decimals, so up to one and a half of them after the frame, and an f32 holds
/// both only to its own step there (0.00003 s after four minutes).
fn left_in(grid: &[f32], time: f32) -> Option<f32> {
	let frame = *grid[..grid.partition_point(|&frame| frame <= time)].last()?;
	(time - frame <= 1.5e-5 + (time.next_up() - time)).then_some(frame)
}

/// The frame a clear at `time` empties its effects at.
fn cleared_at(grid: &[f32], time: f32) -> f32 {
	left_in(grid, time).unwrap_or_else(|| quantize(grid, time))
}

/// What an action does to the effects at or under its target: their switches, TimeScales, bursts and clears (to those
/// of `reach` only when it is given: [`reached`]).
fn effect_events(action: &Action, document: &Document, paths: &Paths<'_>, grid: &[f32], sink: &mut TimelineSink<'_>, reach: Option<&[Ref]>) -> Result<()> {
	let at = quantize(grid, action.at);
	let by_attributes = match &action.emit {
		Some(Emit::Mode(mode)) => Some(ByAttributes::parse(mode)?),
		_ => None,
	};
	// an emit's `cframe` and `partSize` (where a recording saw the emitter at the call) are checked but
	// not used: a Roblox client spawns an Emit's particles at its next particle step, from where the
	// emitter is then ([`Action::cframe`])
	match &action.cframe {
		Some(_) if !matches!(action.emit, Some(Emit::Count(_))) => bail!("playback: {}: a cframe goes with an emit count", action.target),
		Some(components) if components.len() != 12 => bail!("playback: {}: an emit's cframe has 12 numbers, not {}", action.target, components.len()),
		_ => {}
	}
	// a script's `effect.Enabled = false` or `effect.TimeScale = 0`: the target's own (or, with a class, every such effect's
	// at or under it), as [`StateEvents::add`] sets them
	let set_enabled = action.set.get("Enabled").and_then(|value| value.as_bool());
	let set_scale = action.set.get("TimeScale").and_then(|value| value.as_f64()).map(|scale| props::time_scale_of(scale as f32));
	if set_enabled.is_some() || set_scale.is_some() {
		for referent in set_on(action, document, paths.get(&action.target)?, reach) {
			let Some(instance) = document.dom.get_by_ref(referent) else {
				continue;
			};
			let class = instance.class.as_str();
			let (enabled, scale) = (set_enabled.filter(|_| switchable(class) && sink.takes(referent, "Enabled")), set_scale.filter(|_| timed(class) && sink.takes(referent, "TimeScale")));
			if enabled.is_none() && scale.is_none() {
				continue;
			}
			let Some(timeline) = sink.get(referent) else {
				continue;
			};
			timeline.enabled.extend(enabled.map(|enabled| (at, enabled)));
			if let Some(scale) = scale {
				timeline.time_scale.push((quantize_step(grid, action.at), scale));
				timeline.spawn_scale.push((at, scale));
			}
		}
	}
	// What only sets or parents touches no effect timeline otherwise; skip the path lookup and subtree walk.
	if action.enabled.is_none() && action.time_scale.is_none() && action.emit.is_none() && action.texture_offset.is_none() && !action.clear {
		return Ok(());
	}
	for target in paths.get(&action.target)? {
		for &referent in reached(document, target, reach).iter() {
			let Some(instance) = document.dom.get_by_ref(referent) else {
				continue;
			};
			if action.class.as_deref().is_some_and(|class| !props::is_a(instance, class)) {
				continue;
			}
			let class = instance.class.as_str();
			let does_enabled = action.enabled.is_some() && switchable(class) && sink.takes(referent, "Enabled");
			let does_scale = action.time_scale.is_some() && timed(class);
			let does_emit = (class == "Explosion" && action.emit.is_some())
				|| (class == "ParticleEmitter" && (matches!(action.emit, Some(Emit::Count(_))) || by_attributes.is_some()));
			let does_offset = action.texture_offset.is_some() && class == "Beam";
			if !does_enabled && !does_scale && !does_emit && !does_offset && !action.clear {
				continue;
			}
			let Some(timeline) = sink.get(referent) else {
				continue;
			};
			let emitted_before = timeline.emits.len();
			if let Some(enabled) = action.enabled
				&& does_enabled
			{
				timeline.enabled.push((at, enabled));
			}
			if let Some(scale) = action.time_scale
				&& does_scale
			{
				let scale = props::time_scale_of(scale);
				timeline.time_scale.push((quantize_step(grid, action.at), scale));
				timeline.spawn_scale.push((at, scale));
			}
			// an Explosion goes off at each emit (a copy of it parented then)
			if class == "Explosion" && action.emit.is_some() {
				timeline.emits.push(Burst::at(at, 1));
			}
			if class == "ParticleEmitter" {
				match (&action.emit, by_attributes) {
					(Some(Emit::Count(count)), _) => timeline.emits.push(Burst::at(at, *count)),
					(_, Some(by_attributes)) => by_attributes.schedule(instance, grid, action.at, timeline),
					_ => {}
				}
			}
			if action.clear {
				let at = cleared_at(grid, action.at);
				// what the frame's earlier actions emitted is among the "existing particles that have been emitted" and goes with
				// the rest; what this action or a later one of the frame emits stays (the burst itself is kept, so later ones are unchanged)
				for burst in timeline.emits[..emitted_before].iter_mut().filter(|burst| (burst.at - at).abs() < 1e-6) {
					burst.count = 0;
				}
				timeline.clears.push(at);
			}
			if let Some(offset) = action.texture_offset
				&& does_offset
			{
				timeline.offsets.push((at, offset));
			}
		}
	}
	Ok(())
}

/// Every property set or switched and every instance parented elsewhere or given another reference, their events in
/// the actions' order (sorted by time after: [`Channel::finalize`]).
#[derive(Default)]
#[doc(hidden)]
pub struct StateEvents {
	#[doc(hidden)]
	pub channels: Vec<Channel>,
	known: std::collections::HashMap<(Ref, &'static str), usize>,
	parents: Vec<(Ref, Vec<(f32, Ref)>)>,
	parent_by_ref: std::collections::HashMap<Ref, usize>,
	refs: Vec<RefKeys>,
	ref_by_key: std::collections::HashMap<(Ref, &'static str), usize>,
	/// A warning for each value left out ([`moved_property`])
	unread: unread::Unread,
}

/// What [`StateEvents::add`] gave events (a live scene's take: [`live`]), each once or more.
#[derive(Default)]
#[doc(hidden)]
pub struct StateTouched {
	channels: Vec<usize>,
	parents: Vec<usize>,
	refs: Vec<usize>,
}

impl StateEvents {
	/// All actions against one file. Parents take effect later and channels keep their indices,
	/// so the same path and class switch the same channels, in the same order, every time.
	fn from_actions(actions: &[Action], document: &Document, paths: &Paths<'_>, grid: &[f32]) -> Result<Self> {
		let mut state = Self::default();
		let mut switches = std::collections::HashMap::<_, Vec<usize>>::new();
		let mut saved = 0;
		for (index, action) in actions.iter().enumerate() {
			state.unread.reading(Some(index));
			if let Some(enabled) = action.enabled && action.set.is_empty() && action.parent.is_none() {
				let key = (action.target.as_str(), action.class.as_deref());
				if let Some(channels) = switches.get(&key) {
					let at = quantize(grid, action.at);
					for &channel in channels {
						state.switch(channel, at, enabled);
					}
					continue;
				}
				// Collect on repeat visits only. Once the lists hold as many indices as
				// there are channels, reuse them without collecting more overlapping paths.
				if saved < state.channels.len() && paths.known(&action.target) {
					let mut touched = StateTouched::default();
					state.add(action, document, paths, grid, None, Some(&mut touched))?;
					if !touched.channels.is_empty() {
						saved += touched.channels.len();
						switches.insert(key, touched.channels);
					}
					continue;
				}
			}
			state.add(action, document, paths, grid, None, None)?;
		}
		state.unread.reading(None);
		Ok(state)
	}

	fn switch(&mut self, index: usize, at: f32, enabled: bool) {
		self.channels[index].events.push((at, Event::Set(serde_json::Value::Bool(enabled), None)));
	}

	/// The channel of a property of an instance, made when there is none.
	fn channel(&mut self, document: &Document, referent: Ref, property: &str) -> usize {
		let instance = document.dom.get_by_ref(referent);
		let time = is_time(document, referent, property);
		let names = instance.and_then(|instance| match property {
			"MaterialVariant" | "MaterialVariantSerialized" if props::is_a(instance, "BasePart") => Some(("MaterialVariant", "MaterialVariantSerialized")),
			"Use2022Materials" | "Use2022MaterialsXml" if instance.class == "MaterialService" => Some(("Use2022Materials", "Use2022MaterialsXml")),
			// (files keep it as "style")
			"Style" | "style" if instance.class == "TrussPart" => Some(("Style", "style")),
			_ => super::load::content_names(instance.class.as_str(), property).map(|names| (names.content, names.legacy)),
		});
		let (property, alias) = match names {
			Some((name, other)) => (name, Some(other)),
			// one time under two names, and ClockTime is the one drawn where a Lighting has both
			None if time => ("ClockTime", None),
			None => (interned(property), None),
		};
		let channels = &mut self.channels;
		*self.known.entry((referent, property)).or_insert_with(|| {
			// Restore what the file draws even when only the serialized property has a value.
			let initial = instance.and_then(|instance| match alias {
				Some("MaterialVariantSerialized") => Some(serde_json::json!(super::extract::material_variant_name(instance))),
				Some("Use2022MaterialsXml") => Some(serde_json::json!(super::extract::uses_2022(instance))),
				Some("style") => Some(serde_json::json!(super::extract::truss_style(instance))),
				None if property == "Health" && instance.class == "Humanoid" => Some(nonfinite::json(super::chrome::drawn_health(document, instance) as f64)),
				_ => authored(instance, property),
			});
			let integer_id = alias.is_some() && instance.is_some_and(|instance| instance.class == "CharacterMesh");
			channels.push(Channel {
				referent,
				property,
				alias,
				integer_id,
				brick_color: matches!(instance.and_then(|instance| props::get(instance, property)), Some(Variant::BrickColor(_))),
				initial,
				events: Vec::new(),
				keyframes: Vec::new(),
				sorted_keyframes: Vec::new(),
				states: Vec::new(),
				done: 0,
				tweens: false,
			});
			channels.len() - 1
		})
	}

	/// An action's sets, switches, new parents and references (to those of `reach` only when it is given: [`reached`]).
	#[doc(hidden)]
	pub fn add(&mut self, action: &Action, document: &Document, paths: &Paths<'_>, grid: &[f32], reach: Option<&[Ref]>, mut touched: Option<&mut StateTouched>) -> Result<()> {
		let at = quantize(grid, action.at);
		let mut targets = paths.get(&action.target)?;
		let own = if action.set.is_empty() && action.parent.is_none() {
			Vec::new()
		} else {
			set_on(action, document, if action.enabled.is_none() { std::mem::take(&mut targets) } else { targets.clone() }, reach)
		};
		for &referent in &own {
			for (name, value) in moved_sets(document, referent, &action.set, &mut self.unread).iter() {
				// an instance reference names an instance by its path (null: none), as a beam is given
				// its attachments after it appeared
				if document.dom.get_by_ref(referent).is_some_and(|instance| props::is_reference(instance, name)) {
					let named = match value {
						serde_json::Value::Null => Ref::none(),
						serde_json::Value::String(path) if matches!(super::load::trim_path(path), "" | "nil") => Ref::none(),
						serde_json::Value::String(path) => paths.get(path)?.first().copied().with_context(|| format!("playback: {}.{name}: no instance {path:?}", document.path_of(referent)))?,
						other => bail!("playback: {}.{name} is an instance reference: the path of the instance it names, or null for none, not {}", document.path_of(referent), shown(other)),
					};
					let name = interned(name);
					let refs = &mut self.refs;
					let idx = *self.ref_by_key.entry((referent, name)).or_insert_with(|| {
						refs.push((referent, name, Vec::new()));
						refs.len() - 1
					});
					refs[idx].2.push((at, named));
					if let Some(touched) = touched.as_deref_mut() {
						touched.refs.push(idx);
					}
					continue;
				}
				let time = if is_time(document, referent, name) { Some(time_value(name, value).with_context(|| format!("playback: {}.{name}", document.path_of(referent)))?) } else { None };
				let Some(value) = nonfinite::taken(document.dom.get_by_ref(referent), name, time.as_ref().unwrap_or(value)) else {
					continue;
				};
				let facet = Facet::of(document, referent, name);
				if facet.is_some() {
					Facet::check(&value).with_context(|| format!("playback: {}.{name}", document.path_of(referent)))?;
				}
				let name = if facet.is_some() { "CFrame" } else { name.as_str() };
				let index = self.channel(document, referent, name);
				self.channels[index].check_asset(name, &value)?;
				// (what doesn't add would leave the property as it was, without a word; any other wrong value is refused as it is set)
				if facet.is_none() && value.get("add").is_some() {
					self.channels[index].check_value(document, name, &value)?;
				}
				self.channels[index].events.push((at, Event::Set(value, facet)));
				if let Some(touched) = touched.as_deref_mut() {
					touched.channels.push(index);
				}
			}
		}
		if let Some(path) = &action.parent {
			let parent = paths.parent(path)?;
			for &referent in &own {
				if parent.is_some() && descendants(document, referent).contains(&parent) {
					bail!("playback: {} cannot go under {path:?}, which is in it", document.path_of(referent));
				}
				let parents = &mut self.parents;
				let idx = *self.parent_by_ref.entry(referent).or_insert_with(|| {
					parents.push((referent, Vec::new()));
					parents.len() - 1
				});
				parents[idx].1.push((at, parent));
				if let Some(touched) = touched.as_deref_mut() {
					touched.parents.push(idx);
				}
			}
		}
		if let Some(enabled) = action.enabled {
			for &target in &targets {
				for &referent in reached(document, target, reach).iter() {
					if document.dom.get_by_ref(referent).is_some_and(|instance| switches(action, instance, referent, &targets)) {
						let index = self.channel(document, referent, "Enabled");
						self.switch(index, at, enabled);
						if let Some(touched) = touched.as_deref_mut() {
							touched.channels.push(index);
						}
					}
				}
			}
		}
		Ok(())
	}
}

/// What a [`Resolved`] reads of the playback it was resolved from, its own copy.
#[derive(Clone, Debug, Default)]
struct Settings {
	prewarm: f32,
	viewer: Vec<ViewerKey>,
	trail_eye: Option<[f32; 3]>,
	device: Option<String>,
	streams: Option<StreamShare>,
	frames: Option<Vec<f32>>,
	/// Whether it has an action or a tween (events the grid times)
	events: bool,
	/// How many tweens it has
	tweens: usize,
	/// The latest of its actions' and tweens' moments, ten seconds on ([`Playback::latest`]); None without any
	events_latest: Option<f32>,
}

impl Settings {
	fn of(playback: &Playback) -> Self {
		Self {
			prewarm: playback.prewarm,
			viewer: playback.viewer.clone(),
			trail_eye: playback.trail_eye,
			device: playback.device.clone(),
			streams: playback.streams,
			frames: playback.frames.clone(),
			events: !playback.actions.is_empty() || !playback.tweens.is_empty(),
			tweens: playback.tweens.len(),
			events_latest: playback.events_latest(),
		}
	}

	/// [`Playback::latest`]
	fn latest(&self, time: f32) -> f32 {
		grid_end(self.events_latest, self.frames.is_some(), time)
	}
}

/// Per-frame timing and substep counts from [`Resolved::apply_history_timed`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HistoryStats {
	pub particle_ms: f64,
	pub particle_substeps: u64,
	/// Before the particles (the trails and what comes first), and after them (beams, Roblox's own GUI)
	pub before_ms: f64,
	pub after_ms: f64,
	/// A live scene's emitters that went on from the frame before ([`live_emitters`])
	pub emitters_kept: u64,
}

/// A playback ready to apply to one document: targets resolved, events at their frames. Only the
/// moment drawn and the frames up to it depend on the time: [`Resolved::at`] moves it to another
/// moment of the same document (a clip's frames), which resolving again gave exactly (a barrage
/// recording's 6,021 actions took 42 ms a frame to resolve).
pub struct Resolved<'a> {
	/// What it reads of the playback it was resolved from: its own copy, which a live scene extends frame by frame
	playback: Settings,
	/// The moment drawn, seconds after the start
	time: f32,
	/// Every frame up to `latest`: the times events wait for
	grid: Vec<f32>,
	/// The last time `grid` covers ([`grid_end`])
	latest: f32,
	tracks: Vec<Track>,
	/// The tracks each of the playback's motions made, in its order (a live scene adds keys to them: [`live`])
	motion_tracks: Vec<std::ops::Range<usize>>,
	/// First index in `tracks` for each track target referent, for O(1) lookup.
	track_by_ref: std::collections::HashMap<Ref, usize>,
	/// Per instance, the nearest moving target at or above it (index into `tracks`).
	moving: parking_lot::RwLock<std::collections::HashMap<Ref, Option<usize>>>,
	/// What `moving` holds before a moment's own lookups, kept apart (a live scene's: [`live`]); empty otherwise.
	moving_base: std::collections::HashMap<Ref, Option<usize>>,
	/// What the tracks move, found at the first moment's state (every moment starts from the file's:
	/// [`Undo::restore`]), so later moments need not walk the document again, and `moving` as that walk
	/// left it (what a moment's history then reads, as when each moment walked)
	movers: std::sync::OnceLock<Movers>,
	#[doc(hidden)]
	pub timelines: std::collections::HashMap<Ref, Timeline>,
	/// Original seeds for emitters affected by parent actions.
	emitter_seeds: std::collections::HashMap<Ref, u64>,
	/// The effects the playback takes out of the world and back: their timelines before that, and when each is in the
	/// world ([`Timeline::in_world`])
	out_of_world: OutOfWorld,
	frames: Vec<f32>,
	/// Every property set, switched or tweened.
	channels: Vec<Channel>,
	/// Index in `channels` by `(referent, property)` for O(1) lookup.
	channel_by_key: std::collections::HashMap<(Ref, &'static str), usize>,
	/// Those of a Rate, by their emitter: most emitters have none.
	rate_channels: std::collections::HashMap<Ref, usize>,
	/// The same of an Acceleration, Drag and LockedToPart.
	force_channels: std::collections::HashMap<Ref, [Option<usize>; 3]>,
	/// Every instance parented elsewhere: (time, parent; none out of the world), in time order.
	parents: Vec<(Ref, Vec<(f32, Ref)>)>,
	/// Index in `parents` by moved referent for O(1) lookup.
	parent_by_ref: std::collections::HashMap<Ref, usize>,
	/// Every instance reference set (a beam given its attachments after it appeared): (instance,
	/// property, (time, the instance it names; none for null) in time order).
	refs: Vec<RefKeys>,
	ref_by_key: std::collections::HashMap<(Ref, &'static str), usize>,
	/// Only implicit model pivots need their possible part contributors.
	birth_boxes: parking_lot::Mutex<std::collections::HashMap<Ref, std::sync::Arc<BirthBox>>>,
	/// By instance, those of `parents` that were put under it at any time, or have it as their `homes`
	birth_children: std::sync::OnceLock<std::collections::HashMap<Ref, std::collections::BTreeSet<usize>>>,
	/// Where the file has each of `parents`' instances, and what it has each of `refs`' references name.
	homes: Vec<Ref>,
	named: Vec<Ref>,
	/// The forced switches of every instance they reach ([`Action::force`]): (time, on), in time order.
	forced: std::collections::HashMap<Ref, Vec<(f32, bool)>>,
	/// Each Rate emitter's monotonic accumulator and live-birth ring through the last grid frame
	/// drawn ([`Resolved::apply_history_timed`]), by its instance and which of its systems it is
	/// ([`system_key`]).
	scans: parking_lot::Mutex<std::collections::HashMap<(Ref, u64), RateScan>>,
	/// What a stream at the viewer's camera keeps of its births in the step to each frame so far ([`StreamShare::at_camera`]), and
	/// where that camera is at the frame before (empty: every stream keeps all of its own).
	shares: parking_lot::RwLock<Vec<(f64, Vec3)>>,
	/// Each Trail's incremental grid scan up to the last frame drawn, so later moments append new
	/// grid points instead of replaying from `t = 0`.
	#[doc(hidden)]
	pub trails: parking_lot::Mutex<std::collections::HashMap<Ref, TrailScan>>,
	/// Each Beam's incremental grid scroll offset up to the last frame drawn.
	beams: parking_lot::Mutex<std::collections::HashMap<Ref, BeamScan>>,
	/// Scroll through the frames a live recording has forgotten. A correction replays only the retained suffix.
	beam_prefixes: std::collections::HashMap<Ref, BeamScan>,
	/// The same for a changed Rate: its emitter's scan as it stood at the last frame forgotten.
	rate_prefixes: std::collections::HashMap<(Ref, u64), RateScan>,
	/// When each Lifetime was first changed, where a live recording can have forgotten that ([`Longest`]).
	lifetimes: std::collections::HashMap<Ref, f32>,
	/// Each emitter's viewer-masked timeline (with precomputed [`ScaleCurve`]s) over the grid
	/// ([`Resolved::watched_timeline`]), worked out once per grid.
	views: parking_lot::Mutex<std::collections::HashMap<(Ref, u64), std::sync::Arc<Timeline>>>,
	/// What Roblox's own GUI is read from over the recording, with the local player and the stats it was read
	/// for ([`Resolved::chrome_track`]).
	chrome: parking_lot::Mutex<Option<ChromeTrack>>,
	/// What a live scene keeps from frame to frame beside ([`live`])
	live: Option<Box<live::Extra>>,
	/// The history's fast forms ([`history_fast`]), a live scene's only ([`Self::for_live`]); off, it works out every
	/// moment as before them
	fast: bool,
	#[doc(hidden)]
	pub trail_full_scans: std::sync::atomic::AtomicUsize,
	#[doc(hidden)]
	pub trail_frames_scanned: std::sync::atomic::AtomicUsize,
	#[doc(hidden)]
	pub trail_points_visited: std::sync::atomic::AtomicUsize,
	#[doc(hidden)]
	pub trail_changes_kept: std::sync::atomic::AtomicUsize,
	/// (made from the playback; it reads nothing of it after: [`Settings`])
	_playback: std::marker::PhantomData<&'a Playback>,
	/// What it says of values it left out ([`StateEvents`])
	unread: unread::Unread,
}

/// The local player and its stats.
type ChromePlaces = (Option<Ref>, Vec<Ref>);

/// What Roblox's own GUI is read from: whom it was read for, how far the frames went where the recording lists none
/// ([`Resolved::unlisted_end`]), and what was read.
type ChromeTrack = (ChromePlaces, Option<f32>, std::sync::Arc<super::chrome::Track>);

struct BirthBox {
	fixed: Vec<super::beams::TreePart>,
	/// The box of the `fixed` ones.
	still: Option<super::beams::PartsBox>,
	/// Parts with a varying pose, size or ancestor, whether to check membership, and their place in the model's tree.
	parts: Vec<(Ref, bool, usize)>,
}

#[derive(Default)]
struct Movers {
	list: Vec<Mover>,
	at_rest: std::collections::HashMap<Ref, Option<usize>>,
	/// Exact time-invariant `tracks[index].rest.inverse() * part_rest` for moving parts carried by
	/// an ancestor track (`tracks[index].referent != part`), captured once on the rest document.
	part_in_track: std::collections::HashMap<Ref, (usize, Affine3A)>,
	/// A carried pivot cannot be recovered from today's pose after a large translation.
	model_rest: std::collections::HashMap<Ref, Affine3A>,
}

impl Movers {
	fn add(&mut self, r: &Resolved<'_>, file: &Document, instance: &Instance) {
		let referent = instance.referent();
		if props::is_a(instance, "BasePart") {
			if let Some(index) = r.track_of(file, referent) {
				self.list.push(Mover::Part(referent, index));
				if r.tracks[index].referent != referent && let Some(rest) = props::cframe(instance, "CFrame") {
					self.part_in_track.insert(referent, (index, r.tracks[index].rest.inverse() * rest));
				}
			}
		} else if props::is_a(instance, "Model") && let Some(index) = r.track_of(file, referent) {
			self.list.push(Mover::Model(referent, index));
			if r.tracks[index].referent != referent && let Some(rest) = props::cframe(instance, "WorldPivotData") {
				self.model_rest.insert(referent, rest);
			}
		}
	}
}

/// Parts and model pivots move before local property overrides. World-keyed attachments follow afterwards.
#[derive(Clone, Copy)]
enum Mover {
	Part(Ref, usize),
	Model(Ref, usize),
}

/// Whether a live scene's history takes its fast forms ([`Resolved::for_live`]); `R_OBJECT_LIVE_HISTORY_FAST=0` puts back the
/// forms before them exactly. A scene drawn once (`r-object render`, `r-object video`) never takes them. On, a live scene works out
/// each emitter's history from the frame before where it is worked out the same way each frame
/// ([`live_emitters::LiveEmitters`]), and each trail's and beam's from theirs; what it hands the draw is what the forms
/// before hand it, bit for bit. An emitter on a moving part goes on too, its births' places worked out again each frame: its
/// particles start at the track's pose at their frame times the pose's inverse at the moment drawn times the emitter's frame
/// drawn, which differs by a last bit from moment to moment. (Its exact place on the track, as a trail's attachment's
/// is, held from frame to frame but drew a few pixels a level apart in `r-object video`.) Its births keep the particles it
/// draws none of, as before: they take room under the 4,096 a Rate's births fill.
#[doc(hidden)]
pub fn history_fast() -> bool {
	static FAST: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*FAST.get_or_init(|| !std::env::var("R_OBJECT_LIVE_HISTORY_FAST").is_ok_and(|value| value.trim() == "0"))
}

/// Whether a beam scrolls at its TextureSpeed as the file has it until a playback first changes it, keeping the scroll
/// built up when it drops to 0 (unless `R_OBJECT_BEAM_SCROLL_KEPT=0`: at the speed it has at the moment drawn all along, as
/// before, so a beam held at 0 drew unscrolled). [`Resolved::beam_scroll`]
fn beam_scroll_kept() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| !std::env::var("R_OBJECT_BEAM_SCROLL_KEPT").is_ok_and(|value| value.trim() == "0"))
}

/// One birth recorded by [`RateScan`] so forward steps materialize still-living particles without
/// re-scanning already-processed grid frames.
#[derive(Clone, Copy)]
struct RateBirth {
	frame: f32,
	pt: f32,
	cur_s: f32,
	stream: u64,
}

/// An emitter's Rate over time ([`Resolved::rates`]): what changes it, where anything does, and what it is now.
#[derive(Clone, Copy)]
struct Rates<'a> {
	channel: Option<&'a Channel>,
	/// Until something changes it
	file: f32,
}

impl<'a> Rates<'a> {
	/// Of a ParticleEmitter whose Rate nothing changes.
	fn of_file(emitter: &Instance) -> Self {
		Self { channel: None, file: Self::drawn(props::f32(emitter, "Rate", 20.0)) }
	}

	fn of(channel: &'a Channel) -> Self {
		// (as extraction reads it: one that is not a finite number is written as a word)
		let file = channel.initial.as_ref().and_then(nonfinite::number).map_or(20.0, |rate| rate as f32);
		Self { channel: Some(channel), file: Self::drawn(file) }
	}

	// (a clamp would leave NaN, which extraction reads as the most there can be)
	#[allow(clippy::manual_clamp)]
	fn drawn(rate: f32) -> f32 {
		rate.min(super::particles::MAX_RATE).max(0.0)
	}

	/// Whether it emits at some moment: one whose Rate changed may have, whatever it is now.
	fn any(&self) -> bool {
		self.channel.is_some() || self.file > 0.0
	}

	fn at(&self, t: f32) -> f32 {
		self.channel.and_then(|channel| channel.at_f32(t)).map_or(self.file, Self::drawn)
	}

	/// Whether it is the `other`'s at each of `frames`.
	fn same(&self, other: &Self, frames: &[f32]) -> bool {
		let (Some(&first), Some(&last)) = (frames.first(), frames.last()) else { return true };
		let same = |t: f32| self.at(t).to_bits() == other.at(t).to_bits();
		let channels = [self.channel, other.channel];
		if channels.iter().flatten().any(|channel| channel.tweens || !channel.keyframes.is_empty()) {
			return frames.iter().copied().all(same);
		}
		same(first) && channels.iter().flatten().flat_map(|channel| &channel.states).map(|(at, _)| *at).filter(|at| *at > first && *at <= last + 1e-6).all(same)
	}
}

/// How long an emitter's particles live at most: of a range the longest, and from the moment something changes its Lifetime on as long as any can.
/// The frames before a change go by the file's: a live scene can have forgotten them by then ([`live::LiveState::checkpoint_rates`]).
#[derive(Clone, Copy)]
struct Longest {
	/// Of those that can be out at the moment drawn
	now: f32,
	/// Of those out before `changed`
	file: f32,
	/// When something first changes it (INFINITY: nothing does)
	changed: f32,
}

impl Longest {
	/// Of a Lifetime that nothing changes.
	fn file(longest: f32) -> Self {
		Self { now: longest, file: longest, changed: f32::INFINITY }
	}

	/// The longest one of the particles out at `frame` lives.
	fn at(&self, frame: f32) -> f32 {
		if frame < self.changed - 1e-6 { self.file } else { self.now }
	}

	/// Whether the frames through `last` go by the same with the `other`.
	fn same(&self, other: &Self, last: Option<f32>) -> bool {
		let before = |longest: &Self| last.is_none_or(|last| last < longest.changed - 1e-6);
		self.now.to_bits() == other.now.to_bits() && self.file.to_bits() == other.file.to_bits() && (self.changed.to_bits() == other.changed.to_bits() || before(self) && before(other))
	}
}

/// An emitter's Rate accumulator after frame `index - 1` of the grid, made at the moment `time` for
/// this `rate` (the file's) and longest lifetime. With non-negative `TimeScale`, births already expired at `time`
/// stay expired at every later moment, so forward steps drop expired entries from `live` and advance
/// only across newly-reached grid frames `index..frames.len()`. While its emitter is out of the view those stay that had not
/// expired as it left ([`RateScan::expired`]).
#[derive(Clone)]
struct RateScan {
	/// The previous view while a scan travels between resolutions or has no live slot.
	mask: Option<std::sync::Arc<Timeline>>,
	/// The Rate spawns before each burst (in the timeline's emits' order) the scan has passed.
	burst_rates: grown::Grown<u64>,
	time: f32,
	rate: f32,
	longest: Longest,
	index: usize,
	accumulated: f64,
	/// First disabled frame, including when a later step skips to the next switch.
	paused_at: Option<f32>,
	deferred: f64,
	on: bool,
	previous: Option<f32>,
	stream: u64,
	live: std::collections::VecDeque<RateBirth>,
	/// The latest birth, an Emit's or Rate's, dead or cleared since too: its frame and its moment by the particle and the spawning clock.
	newest: Option<(f32, f32, f32)>,
	/// Where the last frame switched the emitter off or resumed its credit, the calls its step went by: one that comes later for that frame can change them.
	stopped: Option<(f32, bool)>,
	/// What its clocks were at the last frame, bit for bit ([`RateScan::on_clocks`]).
	clocks: Option<[u32; 2]>,
	capped: bool,
	/// The last frame that switched the emitter off as it left the view, with something left over of the step before, and whether that still gave
	/// particles: that goes by the clock there, which is known once the emitter is back.
	left_over: Option<(f32, bool)>,
	/// While that isn't known ([`Resolved::rate_through`]): this scan had it given none. This one has it give them.
	refused: Option<Box<RateScan>>,
}

impl RateScan {
	/// A scan from the grid's first frame.
	fn new(time: f32, rate: f32, longest: Longest) -> Self {
		Self {
			mask: None,
			burst_rates: Default::default(), time, rate, longest, index: 0, accumulated: 0.0, paused_at: None, deferred: 0.0, on: false,
			previous: None, stream: 0, live: std::collections::VecDeque::new(), newest: None, stopped: None, clocks: None, capped: false, left_over: None, refused: None,
		}
	}

	fn copied(&self) -> Self {
		visited(self.live.len() + self.refused.as_ref().map_or(0, |refused| refused.live.len()));
		self.clone()
	}

	/// Goes on from this one on `timeline`, whose clocks can have been worked out anew since and are known until `known`.
	fn taken_up(mut self, timeline: &Timeline, start: f32, known: f32) -> Self {
		if let (Some(refused), Some((frame, _))) = (self.refused.take(), self.left_over) {
			let refused = refused.taken_up(timeline, start, known);
			if frame > known + 1e-6 {
				self.refused = Some(Box::new(refused));
			} else if !refused.holds_one(timeline, start, frame, refused.longest.at(frame)) {
				return refused;
			}
		}
		for birth in &mut self.live {
			(birth.pt, birth.cur_s) = (timeline.particle_time(start, birth.frame), timeline.spawn_time(start, birth.frame));
		}
		if let Some((at, born, spawned)) = &mut self.newest {
			(*born, *spawned) = (timeline.particle_time(start, *at), timeline.spawn_time(start, *at));
		}
		self
	}

	/// Whether the latest particle, its Rate's or an Emit's, is still out at `at` by the `longest` life.
	fn holds_one(&self, timeline: &Timeline, start: f32, at: f32, longest: f32) -> bool {
		let (now, spawn_now) = (timeline.particle_time(start, at), timeline.spawn_time(start, at));
		self.newest.is_some_and(|(_, born, spawned)| !expired((now - born).max(0.0), (spawn_now - spawned).max(0.0), longest.min(LONGEST_LIFE)))
	}

	/// Whether the step to `frame`, the first out of the view, switches the emitter off with something left over of the step before, and by what is known
	/// `until` then a particle can still be out there: whether one is goes by the TimeScale it comes back with.
	fn is_open(&self, timeline: &Timeline, start: f32, until: f32, frame: f32, longest: Longest) -> bool {
		self.on && self.deferred > 0.0 && !timeline.enabled_at(frame) && self.previous.is_some_and(|previous| !timeline.runs(previous))
			&& self.newest.is_some_and(|(at, ..)| at >= timeline.calls_at(frame).0) && self.holds_one(timeline, start, until.max(start), longest.at(frame))
	}

	/// Whether its last frame has the moments on `timeline` it had: a TimeScale that comes late for that frame moves them, and those
	/// of the particles emitted in it.
	fn on_clocks(&self, timeline: &Timeline, start: f32) -> bool {
		self.clocks_at(timeline, start) == self.clocks
	}

	fn clocks_at(&self, timeline: &Timeline, start: f32) -> Option<[u32; 2]> {
		self.previous.map(|at| [timeline.particle_time(start, at), timeline.spawn_time(start, at)].map(f32::to_bits))
	}

	/// Whether it goes on through the frames after its last ([`RateScan::holds`]): none of its births are left out.
	fn goes_on(&self, timeline: &Timeline, start: f32, until: (f32, usize), rate: f32, longest: Longest) -> bool {
		!self.capped && self.holds(timeline, start, until, rate, longest)
	}

	/// Whether the frames it went through, of `frames` by `time`, are as they were: its emitter's clocks, `rate` (the file's), `longest` and what was
	/// switched in the last one. What comes late for one before that drops the scan ([`RateScan::counted`]).
	fn holds(&self, timeline: &Timeline, start: f32, (time, frames): (f32, usize), rate: f32, longest: Longest) -> bool {
		self.on_clocks(timeline, start)
			&& self.time <= time
			&& self.rate.to_bits() == rate.to_bits()
			&& self.longest.same(&longest, self.previous)
			&& self.index <= frames
			// A switch on the last frame affects the next step. A newly
			// arrived burst must precede Rate births on its own frame.
			&& self.previous.is_none_or(|frame| timeline.enabled_at(frame) == self.on && self.stopped.is_none_or(|calls| calls == timeline.calls_at(frame)))
			&& self.live.back().is_none_or(|last| {
				timeline.emits.get(self.burst_rates.len()).is_none_or(|burst| burst.at > last.frame + 1e-6)
			})
	}

	/// How many of its births, the oldest, have expired by the emitter's clock `now`. They are there only while that is out of the view: by the
	/// TimeScale it comes back with they can still be out.
	fn expired(&self, now: f32) -> usize {
		self.live.partition_point(|birth| (now - birth.pt).max(0.0) > self.longest.now)
	}

	/// The frames its births are from, from `from` on. (None is left out: at [`MAX_RATE`](super::particles::MAX_RATE) 8,000 are out within
	/// [`LONGEST_LIFE`], and it lists [`RATE_HELD`].)
	fn given(&self, from: f32) -> impl Iterator<Item = f32> + '_ {
		self.live.range(self.live.partition_point(|birth| birth.frame < from)..).map(|birth| birth.frame)
	}

	/// The moments its clocks are read at.
	fn reads(&self) -> impl Iterator<Item = f32> + '_ {
		let newest = [self.newest, self.refused.as_ref().and_then(|refused| refused.newest)];
		self.given(f32::NEG_INFINITY).chain(newest.into_iter().flatten().map(|(at, ..)| at)).chain(self.left_over.map(|(at, _)| at))
	}

	/// Those of its births that an emitter drawn with `births` has no room for (under 4,096 with its bursts' particles, which lie in front), the
	/// latest first: they come out once others are gone.
	fn undrawn(&self, births: &std::collections::VecDeque<Birth>) -> impl Iterator<Item = &RateBirth> {
		let drawn = births.back().filter(|birth| birth.stream < Birth::BURST_STREAM).map_or(0, |birth| birth.stream);
		self.live.iter().rev().take_while(move |birth| birth.stream > drawn)
	}

	/// Whether what is set, switched or called at `at` changes a step it took: each counts with the Rate of the frame before, say. For its last frame
	/// [`RateScan::holds`] tells.
	fn counted(&self, at: f32) -> bool {
		self.previous.is_some_and(|previous| at < previous - 1e-6)
	}

	/// Steps Rate's accumulator through `frames` from `index` on (the playback's frames through the moment drawn; module
	/// docs of [`Resolved::emitter_history`]'s Rate). The births already dead at `now` leave the live ring first (the emitter's clock at the last
	/// moment that is known: [`Timeline::known_to`]); a
	/// `monotonic` clock's births go into it, the first [`RATE_HELD`] of the others to `direct` (frame, particle time, spawn time,
	/// stream). Of the births due in the step to a frame it makes the `share` of that frame's index ([`Resolved::shares`]). The substeps taken.
	#[allow(clippy::too_many_arguments)]
	fn step(&mut self, frames: &[f32], share: impl Fn(usize) -> f64, timeline: &Timeline, start: f32, now: f32, cleared: f32, longest: Longest, rates: Rates<'_>, monotonic: bool, mut direct: impl FnMut(f32, f32, f32, u64)) -> u64 {
		while self.live.front().is_some_and(|birth| birth.frame < cleared || (now - birth.pt).max(0.0) > longest.now) {
			self.live.pop_front();
		}
		self.capped = false;
		let mut direct_room = RATE_HELD;
		let constant = rates.channel.is_none().then_some(f64::from(rates.file));
		let mut previous_spawn = self.previous.map(|prev| timeline.spawn_time(start, prev));
		let mut substeps = 0u64;
		let frame_count = frames.len();
		let mut index = self.index;
		while index < frame_count {
			let frame = frames[index];
			while self.burst_rates.len() < timeline.emits.len() && timeline.emits[self.burst_rates.len()].at <= frame + 1e-6 {
				let burst = &timeline.emits[self.burst_rates.len()];
				if burst.count > 0 {
					self.newest = Some((burst.at, timeline.particle_time(start, burst.at), timeline.spawn_time(start, burst.at)));
				}
				self.burst_rates.push(self.stream);
			}
			let enabled = timeline.enabled_at(frame);
			// The frame an emitter is switched off in still counts its Rate, but only while it holds a particle: a client 0.751 steps
			// no emitter that is off and empty. So one switched off and cleared in one frame, in either order, shows none, and one that
			// also emits after its Clear shows that frame's Rate too (render::recorded_stray_particles_tests). Of a Lifetime
			// that is a range or changed before, the longest counts.
			self.stopped = (self.on && !enabled).then(|| timeline.calls_at(frame));
			let mut steps = self.stopped.is_none_or(|(cleared, _)| self.newest.is_some_and(|(at, ..)| at >= cleared) && self.holds_one(timeline, start, frame, longest.at(frame)));
			if self.stopped.is_some() && self.deferred > 0.0 && self.previous.is_some_and(|previous| !timeline.runs(previous)) {
				// (told before the step: [`Resolved::rate_through`])
				steps = self.left_over.filter(|&(at, _)| at == frame).map_or(steps, |(_, told)| told);
				self.left_over = Some((frame, steps));
			}
			// Contiguous disabled span: neither `on` nor `enabled` produces births or mutates
			// accumulator state; jump straight to the next enable event while keeping the exact
			// `previous` frame needed for its `deferred` head start.
			if !self.on && !enabled {
				match timeline.next_enabled_after(frame) {
					Some(next_on) => {
						let next_idx = frames.partition_point(|&f| f < next_on - 1e-6).max(index + 1);
						if next_idx >= frame_count {
							self.previous = Some(frames[frame_count - 1]);
							break;
						}
						self.previous = Some(frames[next_idx - 1]);
						previous_spawn = None;
						index = next_idx;
						continue;
					}
					None => {
						self.previous = Some(frames[frame_count - 1]);
						break;
					}
				}
			}
			substeps += 1;
			let mut frame_spawn = None;
			if self.on && steps && let Some(prev) = self.previous {
				let prev_s = previous_spawn.unwrap_or_else(|| timeline.spawn_time(start, prev));
				let cur_s = timeline.spawn_time(start, frame);
				frame_spawn = Some(cur_s);
				let (counted, rest) = emission_step(if timeline.runs(prev) { cur_s - prev_s } else { 0.0 }, frame - prev);
				let rate = match constant {
					Some(rate) => rate,
					None => f64::from(rates.at(prev)),
				};
				self.accumulated += rate * StreamShare::for_rate(share(index), rate) * (self.deferred + counted);
				self.deferred = rest;
				let (emitted, left) = whole_particles(self.accumulated);
				if emitted > 0 {
					self.accumulated = left;
					let before = self.stream;
					// (far below u64's end, for the bursts' particles counted on top)
					self.stream = (before + emitted).min(1 << 62);
					let pt = timeline.particle_time(start, frame);
					let age = (now - pt).max(0.0);
					self.newest = Some((frame, pt, cur_s));
					if frame >= cleared && age <= longest.now {
						// they share all but their number, so only those there is room for are listed
						let room = if monotonic { RATE_HELD.saturating_sub(self.live.len()) } else { direct_room };
						let listed = (self.stream - before).min(room as u64);
						for stream in before + 1..=before + listed {
							if monotonic {
								self.live.push_back(RateBirth { frame, pt, cur_s, stream });
							} else {
								direct(frame, pt, cur_s, stream);
							}
						}
						if monotonic {
							self.capped |= self.stream - before > listed;
						} else {
							direct_room -= listed as usize;
						}
					}
				}
			}
			if self.on && !enabled {
				self.paused_at = Some(frame);
			}
			if enabled && !self.on {
				// Only a constant Rate carries through a pause. A Clear at either
				// boundary or in the skipped interval starts a fresh stream.
				let paused = self.paused_at.take();
				if constant.is_none() || paused.is_none_or(|off| timeline.last_clear(frame).is_some_and(|at| at >= off)) {
					self.accumulated = 0.0;
				} else {
					// A late Clear at this frame invalidates a resumed scan too.
					self.stopped = Some(timeline.calls_at(frame));
				}
				// the enabling frame's own excess over 1/60 s, counted with the next frame
				self.deferred = match self.previous {
					Some(prev) => {
						let prev_s = previous_spawn.unwrap_or_else(|| timeline.spawn_time(start, prev));
						let cur_s = frame_spawn.unwrap_or_else(|| timeline.spawn_time(start, frame));
						frame_spawn = Some(cur_s);
						emission_step(if timeline.runs(prev) { cur_s - prev_s } else { 0.0 }, frame - prev).1
					}
					None => 0.0,
				};
			}
			self.on = enabled;
			self.previous = Some(frame);
			previous_spawn = frame_spawn;
			index += 1;
		}
		self.index = frame_count;
		self.clocks = self.clocks_at(timeline, start);
		substeps
	}
}

/// The properties that move an emitter's particles on their way ([`flown::Forces`]).
const FORCES: [&str; 3] = ["Acceleration", "Drag", "LockedToPart"];

/// Notes those of the `channels` from `first` on that move an emitter's particles ([`Resolved::force_channels`]).
fn note_forces(noted: &mut std::collections::HashMap<Ref, [Option<usize>; 3]>, channels: &[Channel], first: usize) {
	for (index, channel) in channels.iter().enumerate().skip(first) {
		if let Some(force) = FORCES.iter().position(|name| *name == channel.property) {
			noted.entry(channel.referent).or_default()[force] = Some(index);
		}
	}
}

/// Where an emitter emits from at the moment drawn ([`Resolved::emitter_place`]): the part, attachment or mount it
/// follows, that one's frame now, its moving target and how its frame follows that target over time.
struct EmitterPlace {
	parent: Ref,
	parent_now: Affine3A,
	track: Option<usize>,
	anchor: TrailAnchor,
	/// Its parent or a local CFrame can differ between births.
	historical: bool,
	/// A legacy system's own frame on its mount
	offset: Option<Affine3A>,
	/// It stays where it is whatever moves (`parent_now` is its own frame): a legacy system with no mount, an emitter
	/// outside a part or an attachment
	fixed: bool,
}

impl EmitterPlace {
	/// Where `referent`, the emitter that emits from there, is over time.
	fn frames<'a>(&'a self, document: &'a Document, referent: Ref) -> EmitterFrames<'a> {
		EmitterFrames { anchor: &self.anchor, source: self.historical.then_some((document, referent)), mount: self.offset.map(|offset| (self.parent, offset)) }
	}
}

/// When an effect is drawn, whatever moves it: in the world, and where its class needs one in a part or an attachment. Its emitters are out of
/// the view while it isn't.
struct Held<'a> {
	spans: &'a [(f32, bool)],
	/// Where it needs a part or an attachment and the playback parents it
	parented: Option<(&'a Document, Ref)>,
}

impl Held<'_> {
	fn at(&self, r: &Resolved<'_>, t: f32) -> bool {
		self.spans[..self.spans.partition_point(|&(at, _)| at <= t + 1e-6)].last().is_none_or(|&(_, inside)| inside)
			&& self.parented.is_none_or(|(document, referent)| {
				document.dom.get_by_ref(r.birth_parent(document, referent, t)).is_some_and(|parent| props::is_a(parent, "BasePart") || props::is_a(parent, "Attachment"))
			})
	}
}

/// What the box is made of that an emitter is culled by, as it was set in each frame. A client goes by that: in recording view-1 of 2026-12-27
/// (studio-automation, two takes) emitters behind the camera whose Size, Speed or Acceleration bring their box into the view after 3 seconds
/// show what they emitted from then on, not what the 3 seconds would have given them, and one whose Size had it in the view for the 3 seconds
/// and doesn't any more keeps those particles.
struct Ways<'a> {
	document: &'a Document,
	emitter: &'a super::particles::ParticleEmitter,
	/// What changes any of it ([`Resolved::sent_by`])
	sent_by: Vec<&'a Channel>,
	/// What [`Ways::at`] gives from this moment on, all that `emitter` holds
	from: f32,
	now: (super::particles::Way, f32, Vec3),
	/// Which state each of `sent_by` was in where it was last read, and what [`Ways::at`] gave there
	read: Option<(Vec<usize>, (super::particles::Way, f32, Vec3))>,
}

impl Ways<'_> {
	/// Its way in the frame `t`, how fast a legacy system rises, and the box that one's particles leave from.
	fn at(&mut self, t: f32) -> (super::particles::Way, f32, Vec3) {
		if self.sent_by.is_empty() || t + 1e-6 >= self.from {
			return self.now;
		}
		let states: Vec<usize> = self.sent_by.iter().map(|channel| channel.states.partition_point(|(at, _)| *at <= t + 1e-6)).collect();
		let steady = self.sent_by.iter().all(|channel| !channel.tweens && channel.keyframes.is_empty());
		if steady && let Some((read, given)) = &self.read && *read == states {
			return *given;
		}
		let given = self.read_at(t);
		self.read = Some((states, given));
		given
	}

	fn read_at(&self, t: f32) -> (super::particles::Way, f32, Vec3) {
		let Some(instance) = self.emitter.referent.and_then(|referent| self.document.dom.get_by_ref(referent)) else { return self.now };
		let mut then = rbx_dom_weak::InstanceBuilder::new(instance.class);
		for name in sent_by_names(instance) {
			let held = props::get(instance, name);
			let value = match self.sent_by.iter().find(|channel| channel.property == *name) {
				Some(channel) => {
					let kind = held.cloned().or_else(|| sent_kind(name, instance));
					channel.at(t).or_else(|| channel.initial.clone()).and_then(|value| channel.primary_variant(&value, kind.as_ref()).ok())
				}
				None => held.cloned(),
			};
			if let Some(value) = value {
				then = then.with_property(*name, value);
			}
		}
		let then = rbx_dom_weak::WeakDom::new(then);
		match &self.emitter.reference {
			None => (super::particles::Sends::of(then.root()).way(), 0.0, self.emitter.size),
			Some(reference) => {
				let sent = reference.sent(then.root());
				(super::particles::Sends { speed: sent.speed, largest: sent.largest, ..self.emitter.sends() }.way(), sent.rise, sent.spawn)
			}
		}
	}

	/// Its way in the frame `t` where its place is `cframe`, and the size of its part or of the box a legacy system's particles leave from.
	fn placed(&mut self, r: &Resolved<'_>, mount: EmitterFrames<'_>, size_channel: Option<&Channel>, t: f32, cframe: &Affine3A) -> (super::particles::Way, Vec3) {
		let (way, rise, size) = self.at(t);
		if self.emitter.mount.is_none() {
			return (way, mount.size_at(r, self.emitter, size_channel, t));
		}
		// (a system that sends its particles outwards lies on its side: scene::legacy)
		let up = if self.emitter.shape == 2 { cframe.matrix3.x_axis } else { cframe.matrix3.y_axis };
		(way.accelerated(Vec3::from(up).normalize_or(Vec3::Y) * rise), size)
	}

	/// The box there.
	fn bounds(&mut self, r: &Resolved<'_>, mount: EmitterFrames<'_>, size_channel: Option<&Channel>, t: f32, cframe: &Affine3A) -> (Vec3, Vec3) {
		let (way, size) = self.placed(r, mount, size_channel, t, cframe);
		way.bounds(cframe, size)
	}
}

/// The properties of an effect that [`Ways`] goes by.
fn sent_by_names(instance: &Instance) -> &'static [&'static str] {
	match instance.class.as_str() {
		"ParticleEmitter" => &super::particles::SENT_BY,
		"Fire" | "Smoke" => &super::legacy::SENT_BY,
		_ => &[],
	}
}

/// A value of the type one of them has, for an instance that doesn't hold it.
fn sent_kind(name: &str, instance: &Instance) -> Option<Variant> {
	use rbx_dom_weak::types::{Enum, NumberRange, NumberSequence, Vector2, Vector3};
	Some(match name {
		"Speed" | "Lifetime" => NumberRange::new(5.0, 5.0).into(),
		"Size" if instance.class == "ParticleEmitter" => NumberSequence { keypoints: Vec::new() }.into(),
		"Size" | "Heat" | "RiseVelocity" | "Drag" => Variant::Float32(0.0),
		"SpreadAngle" => Vector2::new(0.0, 0.0).into(),
		"Acceleration" => Vector3::new(0.0, 0.0, 0.0).into(),
		"EmissionDirection" => Enum::from_u32(1).into(),
		"LockedToPart" => Variant::Bool(false),
		_ => return None,
	})
}

/// Births and the viewer must sample the same mount, including its rounding.
#[derive(Clone, Copy)]
struct EmitterFrames<'a> {
	anchor: &'a TrailAnchor,
	source: Option<(&'a Document, Ref)>,
	/// What a legacy system follows (its instance's parent, or a ForceField's torso), and its own frame on it
	/// ([`EmitterPlace::offset`])
	mount: Option<(Ref, Affine3A)>,
}

impl EmitterFrames<'_> {
	/// The bounds at the particle step belong to the same parent as its frame.
	fn size_at(self, r: &Resolved<'_>, emitter: &super::particles::ParticleEmitter, size_channel: Option<&Channel>, time: f32) -> Vec3 {
		if let Some((document, id)) = self.source && self.mount.is_none() && r.parent_by_ref.contains_key(&id) {
			let parent = r.birth_parent(document, id, time);
			let Some(part) = document.dom.get_by_ref(parent).filter(|instance| props::is_a(instance, "BasePart")) else {
				return Vec3::ZERO;
			};
			return r.channel(parent, "Size").and_then(|channel| channel.part_size_at(time))
				.unwrap_or_else(|| props::vec3(part, "Size", Vec3::new(4.0, 1.0, 2.0)));
		}
		size_channel.and_then(|channel| channel.part_size_at(time)).unwrap_or(emitter.size)
	}

	/// A property override on a tracked attachment can expose the track of a
	/// supporting part. An unrelated track's first key must not restart this scan.
	fn changed_from(self, r: &Resolved<'_>, live: &live::Extra) -> f32 {
		let mut from = match *self.anchor {
			TrailAnchor::Dynamic { track, .. } | TrailAnchor::Tracked { track, .. } => live.track_from.get(&track).copied().unwrap_or(f32::INFINITY),
			TrailAnchor::Static { .. } => f32::INFINITY,
		};
		let Some((document, emitter)) = self.source else { return from };
		from = from.min(live.written_from);
		if live.track_from.is_empty() {
			return from;
		}
		if r.parent_by_ref.contains_key(&emitter) {
			return from.min(live.motion_from);
		}
		for at in r.birth_chain(document, r.birth_mount(document, emitter, self.mount.map(|(mount, _)| mount), r.time), r.time) {
			if r.changing_mount(at) || document.dom.get_by_ref(at).is_some_and(|instance| {
				props::is_a(instance, "Model") && !props::is_a(instance, "WorldRoot") && r.birth_primary(document, at, r.time).is_none()
					&& (r.channel(at, "WorldPivotData").is_some() || props::cframe(instance, "WorldPivotData").is_none())
			}) {
				return from.min(live.motion_from);
			}
			let track = r.birth_track(at);
			if let Some(changed) = track.and_then(|track| live.track_from.get(&track)) {
				from = from.min(*changed);
			}
		}
		from
	}

	fn sample(self, r: &Resolved<'_>, time: f32) -> Affine3A {
		if let Some((document, emitter)) = self.source
			&& let Some(frame) = r.birth_frame(document, r.birth_mount(document, emitter, self.mount.map(|(mount, _)| mount), time), time)
		{
			return self.mount.map_or(frame, |(_, offset)| frame * offset);
		}
		self.anchor.sample(&r.tracks, time)
	}
}

/// How one endpoint of a Trail is anchored over time so [`TrailScan`] keys on exact, time-invariant
/// transform bits when the attachment rides a moving track (reusing cached points on every frame
/// without `pose(time)^-1` drift or rescans from `t = 0`).
#[derive(Clone, Copy)]
enum TrailAnchor {
	/// Attachment rides `tracks[track]` at a fixed local transform `local` relative to `pose(t)`.
	Tracked { track: usize, local: Affine3A },
	/// Fallback when a property channel or complex ancestry overrides the tracked frame.
	Dynamic { track: usize, inv: Affine3A, cframe: Affine3A },
	/// Attachment does not belong to any moving track.
	Static { cframe: Affine3A },
}

impl TrailAnchor {
	fn sample(&self, tracks: &[Track], t: f32) -> Affine3A {
		match *self {
			Self::Tracked { track, local } => tracks[track].pose(t) * local,
			Self::Dynamic { track, inv, cframe } => (tracks[track].pose(t) * inv) * cframe,
			Self::Static { cframe } => cframe,
		}
	}

	/// Which of the tracks it goes by.
	fn track(&self) -> Option<usize> {
		match *self {
			Self::Tracked { track, .. } | Self::Dynamic { track, .. } => Some(track),
			Self::Static { .. } => None,
		}
	}

	/// Like [`TrailAnchor::sample`], using a monotonic track key cursor across sorted `t`.
	fn sample_cursor(&self, tracks: &[Track], t: f32, cursor: &mut usize) -> Affine3A {
		match *self {
			Self::Tracked { track, local } => tracks[track].pose_cursor(t, cursor) * local,
			Self::Dynamic { track, inv, cframe } => (tracks[track].pose_cursor(t, cursor) * inv) * cframe,
			Self::Static { cframe } => cframe,
		}
	}

	fn bits_eq(&self, other: &Self) -> bool {
		match (self, other) {
			(Self::Tracked { track: t1, local: l1 }, Self::Tracked { track: t2, local: l2 }) => t1 == t2 && affine_bits_eq(l1, l2),
			(Self::Dynamic { track: t1, inv: i1, cframe: c1 }, Self::Dynamic { track: t2, inv: i2, cframe: c2 }) => t1 == t2 && affine_bits_eq(i1, i2) && affine_bits_eq(c1, c2),
			(Self::Static { cframe: c1 }, Self::Static { cframe: c2 }) => affine_bits_eq(c1, c2),
			_ => false,
		}
	}
}

/// Where one end of a Trail is over time.
#[derive(Clone, Copy)]
enum TrailEnd {
	Anchored(TrailAnchor),
	/// What carries its attachment is set or tweened, or changes its parent ([`Resolved::birth_frame`])
	Written,
}

impl TrailScan {
	fn written(&self) -> bool {
		matches!((self.end0, self.end1), (TrailEnd::Written, _) | (_, TrailEnd::Written))
	}

	/// A live scene's take wrote a place, from `placed_from` on: at a frame it was scanned through already, its points there can stand
	/// elsewhere now.
	fn place(&mut self, placed_from: f32) {
		if placed_from <= self.previous + 1e-6 {
			self.moved = self.moved.min(placed_from);
		}
	}

	/// Whether it goes on where the trail was last given its attachments at `from`. (Earlier than it knows: that is forgotten.)
	fn begins(&self, from: f32) -> bool {
		from <= self.from + 1e-6
	}

	/// When the oldest point came that its past is kept for ([`Resolved::trail_needs`]), if any: the oldest that is there, or while nothing
	/// changes the trail and its ends are in motion, the oldest that has time left.
	fn needs(&self) -> Option<f32> {
		let first = if let Some(lay) = &self.lay {
			lay.ends(&self.points).into_iter().flatten().next().or(self.points.first())
		} else if self.written() {
			self.points.first()
		} else {
			let over = |point: &TrailPoint| self.time - point.time > self.by.lifetime;
			self.points.get(self.points.partition_point(over)).or(self.pending.as_ref().filter(|point| !over(point)))
		};
		first.map(|point| point.time)
	}

	/// Whether it is what the trail goes on from at `time`, with these attachments, in a scene that forgot when it was given them.
	fn has(&self, trail: &super::trails::Trail, time: f32) -> bool {
		self.from <= time + 1e-6 && self.attachment0 == trail.attachment0 && self.attachment1 == trail.attachment1
	}

	/// Whether its points stand where they did.
	fn stands(&self) -> bool {
		!self.written() || self.moved == f32::INFINITY
	}

	/// Something came late, a Lifetime and the rest for the frames `at` ([`Late`]). Whether the scan is kept: not where it laid a texture by one
	/// of them, unless the scene let go of its past (`forgot`) and it can't be made anew. Then it goes back to them.
	fn revise(&mut self, at: Option<&Late>, forgot: bool) -> bool {
		let Some(at) = at.map(|at| at.map(|at| if at <= self.time + 1e-6 { at } else { f32::INFINITY })).filter(|at| *at != [f32::INFINITY; 2]) else { return true };
		self.late = std::array::from_fn(|which| self.late[which].min(at[which]));
		forgot || self.lay.is_none()
	}

	/// Whether an end goes by the motion of something that it didn't go by: the first keys of that can be for frames it was scanned through already,
	/// and hold for all those before them.
	fn starts_moving(&self, end0: &TrailEnd, end1: &TrailEnd) -> bool {
		[(&self.end0, end0), (&self.end1, end1)].into_iter().any(|ends| match ends {
			(TrailEnd::Anchored(was), TrailEnd::Anchored(now)) => now.track().is_some_and(|track| was.track() != Some(track)),
			_ => false,
		})
	}

	/// Whether a scene that let go of its past goes back to an earlier frame of it, or on with other ends.
	fn turns(&self, end0: &TrailEnd, end1: &TrailEnd) -> bool {
		self.late != [f32::INFINITY; 2] || !self.stands() || !self.end0.same(end0) || !self.end1.same(end1)
	}
}

impl TrailEnd {
	fn same(&self, other: &Self) -> bool {
		match (self, other) {
			(Self::Anchored(a), Self::Anchored(b)) => a.bits_eq(b),
			(Self::Written, Self::Written) => true,
			_ => false,
		}
	}
}

/// A trail's grid-frame ribbon history through `self.frames[..index]`, before appending any
/// between-frame head or trimming expired / over-length tail points. Reused only when every
/// [`TrailEnd`] bit matches identically so `MinLength` decisions never drift with frame order,
/// density, or thread scheduling while hitting the cache on every moving-part frame.
///
/// Of the points that expired it keeps those Roblox still does ([`TRAIL_HELD`]), from the last one the
/// moment drawn dropped if that is before them, and the length of the ribbon behind the first of these
/// (`dropped`): the points before it are older than Lifetime at every later moment too, and all they gave
/// was that length, summed in their order. A Lifetime longer than one the history was cut for (`cut_for`)
/// would want those points back: the history is then made again from the first frame.
#[derive(Clone)]
#[doc(hidden)]
pub struct TrailScan {
	time: f32,
	index: usize,
	attachment0: Ref,
	attachment1: Ref,
	/// The frame that gave it these attachments, before which it has nothing (none: the file did)
	from: f32,
	/// From when on its past is kept: at no moment drawn since did it need less ([`TrailScan::needs`])
	known: f32,
	end0: TrailEnd,
	end1: TrailEnd,
	min_length: f32,
	previous: f32,
	fresh: bool,
	#[doc(hidden)]
	pub points: Vec<TrailPoint>,
	/// The newest point while it still follows the attachments (MinLength over 0).
	pending: Option<TrailPoint>,
	/// The length of the ribbon behind `points[0]`: that of the expired points no longer kept
	#[doc(hidden)]
	pub dropped: f32,
	/// The shortest Lifetime points were let go for (infinite: none were)
	#[doc(hidden)]
	pub cut_for: f32,
	/// The time of the oldest point Roblox still keeps, without a `lay`
	#[doc(hidden)]
	pub held_from: f32,
	/// The texture on `points` and `pending` where the playback changes what it lies by ([`Resolved::laying`]): `points` lost what
	/// each frame cut then, whichever moments were drawn
	lay: Option<Lay>,
	/// How many of `points` the last frame found, and the one that followed the attachments then: what it cut ([`Lay::from`])
	found: (usize, Option<TrailPoint>),
	/// What the texture lay by at the moment drawn
	by: Laying,
	/// How many channels the playback had: with none more it still changes nothing of a trail it changed nothing of
	channels: usize,
	/// The first frames that something of the trail's own came late for since
	late: Late,
	/// The first frame that a place came late for since: from there on it is read again, if one of its ends is written
	moved: f32,
}

/// The first frames that a Lifetime and that anything else of a trail came late for (infinite: none did). The points go by the one
/// ([`Lay::late`]) and are read again from the other on.
type Late = [f32; 2];

/// Whether something told to be `on` from `at` on makes another of its switches, in time order: not where it was so before, and nothing else told
/// at that frame has it otherwise.
fn switches_over(enabled: &[(f32, bool)], (at, on): (f32, bool)) -> bool {
	let first = enabled.partition_point(|&(time, _)| time < at - 1e-6);
	let end = enabled.partition_point(|&(time, _)| time <= at + 1e-6);
	enabled[..first].last().is_none_or(|&(_, was)| was != on) || enabled[first..end].iter().any(|&(_, told)| told != on)
}

/// What an instance named by actions was told that changes a trail ([`Resolved::told_trails`]): from when on, and how it was switched.
struct Told {
	from: Late,
	switches: Vec<(f32, bool)>,
}

impl Default for Told {
	fn default() -> Self {
		Self { from: [f32::INFINITY; 2], switches: Vec::new() }
	}
}

/// What a Trail's texture lies by, and what lets go of its points for good ([`Resolved::laying`]).
const LAID_BY: [&str; 4] = ["TextureMode", "TextureLength", "Lifetime", "MaxLength"];

/// Whether changing a property changes where a Trail's texture lies.
fn lays(name: &str) -> bool {
	LAID_BY.contains(&name) || matches!(name, "Enabled" | "MinLength" | "Attachment0" | "Attachment1")
}

/// What a Beam's look is set by, but for its switch and its attachments ([`Resolved::beam_changes`]).
const BEAM_PROPERTIES: [&str; 16] = [
	"Brightness", "Color", "CurveSize0", "CurveSize1", "FaceCamera", "LightEmission", "LightInfluence", "Segments", "TextureContent", "TextureLength", "TextureMode",
	"TextureSpeed", "Transparency", "Width0", "Width1", "ZOffset",
];

/// A beam's accumulated `TextureSpeed` scroll through `self.frames[..index]` (excluding the
/// fractional trailing step to `self.time`); while it is off (`previous` none), the offset that waits for it to be
/// switched on.
#[derive(Clone, Copy)]
struct BeamScan {
	time: f32,
	index: usize,
	speed: f32,
	offset: f64,
	previous: Option<f32>,
}

impl BeamScan {
	/// Whether an offset waits for the beam to be switched on.
	fn waits(&self) -> bool {
		self.previous.is_none() && self.offset != 0.0
	}
}

fn affine_bits_eq(a: &Affine3A, b: &Affine3A) -> bool {
	a.translation.to_array().map(f32::to_bits) == b.translation.to_array().map(f32::to_bits)
		&& a.matrix3.x_axis.to_array().map(f32::to_bits) == b.matrix3.x_axis.to_array().map(f32::to_bits)
		&& a.matrix3.y_axis.to_array().map(f32::to_bits) == b.matrix3.y_axis.to_array().map(f32::to_bits)
		&& a.matrix3.z_axis.to_array().map(f32::to_bits) == b.matrix3.z_axis.to_array().map(f32::to_bits)
}

/// One continuous emitter still enabled past the playback's last event (never disabled or moved
/// out of the world). Its particle count climbs for its longest particle lifetime after it was enabled,
/// reaching steady state at `steady_state_at`.
#[derive(Clone, Debug, PartialEq)]
pub struct LoopingEmitter {
	pub path: String,
	pub class: String,
	/// Enabled in the file before any playback action (starts empty at `t=0` unless `prewarm > 0`).
	pub file_enabled: bool,
	/// Earliest non-negative time in seconds when steady state is reached.
	pub steady_state_at: f32,
}

/// Natural-end and looping-emitter provenance for a [`Playback`] on a [`Document`].
#[derive(Clone, Debug, PartialEq)]
pub struct NaturalEnd {
	/// Resolved end time in seconds (clamped to `[0.1, 120.0]`, fallback `2.0`).
	pub seconds: f32,
	/// Short provenance tag: `"actions"`, `"tweens"`, `"infinite-tween"`, `"motion"`,
	/// `"looping-emitters"`, `"looping-emitters-and-playback"`, or `"fallback-empty"`.
	pub source: &'static str,
	/// Human-readable explanation of where `seconds` came from.
	pub detail: String,
	/// True when no playback events or looping emitters existed and the 2 s fallback ran.
	pub fallback: bool,
	/// True when at least one tween repeats forever (`repeatCount < 0`; sampled for 1 cycle).
	pub has_infinite_tween: bool,
	/// Continuous emitters still enabled past the playback's last event, in deterministic path order.
	pub looping_emitters: Vec<LoopingEmitter>,
	/// Earliest moment `>= 0` when all `looping_emitters` reach steady state (`None` if none).
	pub steady_state_at: Option<f32>,
}

impl Playback {
	/// Supply the updates in a window that gives every frame drawn, unless the playback already gives them.
	/// Before the window the usual grid still runs. Prewarm is added by `frame_times` at resolution.
	#[doc(hidden)]
	pub fn supply_frames(&mut self, times: &[f64]) {
		let Some(&first) = times.first() else { return };
		if self.frames.is_some() {
			return;
		}
		let first = first as f32;
		let mut frames = frame_times(None, first, 0.0);
		frames.truncate(frames.partition_point(|&frame| frame < first - FRAME_SLACK));
		frames.extend(times.iter().map(|&time| time as f32));
		frames.dedup();
		self.frames = Some(frames);
	}

	/// Reads a playback JSON file from disk.
	pub fn load_file(path: &std::path::Path) -> Result<Self> {
		let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
		let mut playback: Self = serde_json::from_slice(&bytes).with_context(|| format!("--playback {}", path.display()))?;
		playback.device = path.parent().and_then(recorded_device);
		Ok(playback)
	}

	/// Has `document`, read whole (with its map), drawn with this playback: as a recording of play in its format or not, with its random
	/// streams, and a file's limbs by their BodyColors where it touches one ([`Document::limbs_as_read`]).
	pub fn played_on(&self, document: &mut Document) {
		document.play = self.play;
		document.salt = self.salt.clone();
		if self.play {
			document.format(self.playback_version);
		} else if self.touches_body_colors(document) {
			document.limbs_as_read();
		}
	}

	/// Whether it sets or tweens a BodyColors' colour, or parents a BodyColors.
	fn touches_body_colors(&self, document: &Document) -> bool {
		let colour = |property: &str| super::character::BODY_COLORS.iter().any(|&(name, brick)| property == name || property == brick);
		if !document.has_body_colors() {
			return false;
		}
		if self.actions.iter().any(|action| action.set.keys().any(|name| colour(name))) || self.tweens.iter().any(|tween| colour(&tween.property)) {
			return true;
		}
		let paths = Paths::new(document);
		let is_body_colors = |&referent: &Ref| document.dom.get_by_ref(referent).is_some_and(|instance| instance.class == "BodyColors");
		self.actions.iter().filter(|action| action.parent.is_some()).any(|action| paths.get(&action.target).is_ok_and(|targets| set_on(action, document, targets, None).iter().any(is_body_colors)))
	}

	/// Applies CLI overrides (`--emit`, `--enable`, `--disable`, `--set`, `--tween`, `--parent`,
	/// `R_OBJECT_PARTICLE_SALT`, `--time`) on top of a playback loaded from a file.
	pub fn merge_overlay(&mut self, overlay: Playback, override_time: Option<f32>) {
		if let Some(time) = override_time {
			self.time = time;
		}
		if !overlay.salt.is_empty() {
			self.salt = overlay.salt;
		}
		self.actions.extend(overlay.actions);
		self.tweens.extend(overlay.tweens);
		self.motion.extend(overlay.motion);
		if overlay.play {
			self.play = true;
		}
		if overlay.playback_version.is_some() {
			self.playback_version = overlay.playback_version;
		}
		if !overlay.viewer.is_empty() {
			self.viewer = overlay.viewer;
		}
		if overlay.frames.is_some() {
			self.frames = overlay.frames;
		}
		if overlay.prewarm != 0.0 {
			self.prewarm = overlay.prewarm;
		}
		if !overlay.preloaded.is_empty() {
			self.preloaded = overlay.preloaded;
		}
	}

	/// Resolves the effective playback for a job: inline `playback` (when supplied directly), else
	/// `playback_file` read from disk, with any `overlay` and explicit `time` override merged on top.
	pub fn resolve_source(playback: Option<&Playback>, file: Option<&std::path::Path>, overlay: Option<&Playback>, time: Option<f32>) -> Result<Option<Playback>> {
		if playback.is_none() && file.is_none() && overlay.is_none() && time.is_none() {
			return Ok(None);
		}
		let mut resolved = match (playback, file) {
			(Some(playback), _) => playback.clone(),
			(None, Some(path)) => Self::load_file(path)?,
			(None, None) => Playback::default(),
		};
		match overlay {
			Some(overlay) => resolved.merge_overlay(overlay.clone(), time),
			None => {
				if let Some(time) = time {
					resolved.time = time;
				}
			}
		}
		Ok(Some(resolved))
	}

	/// A file's document as a job draws it: `select` alone where one is given, read as a recording's where `playback` is one, and in
	/// the state the playback has at its moment. Without a playback it is as the file holds it.
	pub fn document_at(bytes: &[u8], select: Option<&str>, playback: Option<&Playback>) -> Result<Document> {
		let mut document = super::load::read_bytes_as(bytes, playback.is_some_and(|playback| playback.play))?;
		if let Some(select) = select {
			document.select(select)?;
		}
		if let Some(playback) = playback {
			playback.played_on(&mut document);
			playback.resolve(&document)?.apply_state(&mut document)?;
		}
		Ok(document)
	}

	/// No motion, tweens, property sets, switching or parenting at any moment: only emits (and
	/// Clear, TimeScale), which the extracted scene's history carries ([`Resolved::apply_history`]).
	pub fn changes_nothing(&self) -> bool {
		self.motion.is_empty() && self.tweens.is_empty() && self.actions.iter().all(|action| action.set.is_empty() && action.enabled.is_none() && action.parent.is_none())
	}

	/// Whether one path names Lighting, a child of Lighting, or Workspace.Terrain.Clouds.
	pub(crate) fn path_touches_lighting(path: &str) -> bool {
		let clouds = |segments: &[String]| segments.len() >= super::load::CLOUDS_PATH.len() && segments.iter().zip(super::load::CLOUDS_PATH).all(|(segment, name)| segment == name);
		// (what the camera holds: its post effects)
		let camera = |segments: &[String]| segments.len() > 2 && segments[0] == "Workspace" && segments[1] == "Camera";
		super::load::split_path(path).is_ok_and(|segments| segments.first().is_some_and(|first| first == "Lighting") || clouds(&segments) || camera(&segments))
	}

	/// Whether one action touches Lighting or Workspace.Terrain.Clouds.
	#[doc(hidden)]
	pub fn action_touches_lighting(action: &Action) -> bool {
		Self::path_touches_lighting(&action.target) || action.parent.as_deref().is_some_and(Self::path_touches_lighting)
	}

	/// Whether it names the Lighting or the Terrain's Clouds (a target or a new parent under either): a
	/// model file is then given them for it to change ([`super::load::Document::give_lighting`]).
	pub fn touches_lighting(&self) -> bool {
		self.actions.iter().any(Self::action_touches_lighting) || self.tweens.iter().any(|tween| Self::path_touches_lighting(&tween.target))
	}

	/// Resolves targets and events against `document` (before [`Resolved::apply_state`]).
	pub fn resolve<'a>(&'a self, document: &Document) -> Result<Resolved<'a>> {
		self.resolve_at(document, self.time)
	}

	/// The latest of its actions' and tweens' moments, ten seconds on; None without any.
	fn events_latest(&self) -> Option<f32> {
		self.actions.iter().map(|action| action.at).chain(self.tweens.iter().map(|tween| tween.at)).map(|at| at + 10.0).reduce(f32::max)
	}

	/// [`grid_end`]
	fn latest(&self, time: f32) -> f32 {
		grid_end(self.events_latest(), self.frames.is_some(), time)
	}

	/// Natural end of the playback in seconds (for `r-object cost --duration auto`): the latest action
	/// (plus the maximum particle/trail lifetime tail, clamped to 10 s), tween finish (one cycle for
	/// infinite repeats), motion keyframe, or looping emitter steady-state window (`steady_state_at + 1 s`),
	/// falling back to 2 s and capped at 120 s.
	///
	/// Detailed natural-end and looping-emitter analysis of this playback against `document`.
	pub fn natural_end_info(&self, document: &Document) -> NaturalEnd {
		let mut action_end = 0.0f32;
		let mut tween_end = 0.0f32;
		let mut motion_end = 0.0f32;
		let mut has_infinite_tween = false;
		// how long what an effect has out lives on
		let life_of = |instance: &rbx_dom_weak::Instance| {
			let life = match instance.class.as_str() {
				"ParticleEmitter" => match props::get(instance, "Lifetime") {
					Some(Variant::NumberRange(range)) => range.min.max(range.max),
					_ => 10.0,
				},
				"Trail" => props::f32(instance, "Lifetime", 2.0),
				"Fire" => 1.5,
				"Smoke" => super::legacy::SMOKE_LIFE,
				"Sparkles" => 1.5,
				"Explosion" => 1.0,
				_ => return None,
			};
			Some(if life.is_finite() { life.clamp(0.0, 10.0) } else { 0.0 })
		};
		// the longest of those a changed `property` leaves out, where it is one that starts or stops them
		let left_by = |target: &str, class: Option<&str>, property: &str| {
			if !matches!(property, "Rate" | "Enabled") {
				return 0.0;
			}
			let targets = resolve(document, target).map_or_else(|_| Vec::new(), |targets| of_class(document, targets, class));
			let instances = targets.into_iter().filter_map(|referent| document.dom.get_by_ref(referent));
			instances.filter(|instance| property == "Enabled" || instance.class == "ParticleEmitter").filter_map(life_of).fold(0.0, f32::max)
		};

		for action in &self.actions {
			let at = if action.at.is_finite() { action.at.max(0.0) } else { 0.0 };
			action_end = action_end.max(at);
			for property in action.set.keys() {
				action_end = action_end.max(at + left_by(&action.target, action.class.as_deref(), property));
			}
			if (action.emit.is_some() || action.enabled.is_some())
				&& let Ok(targets) = resolve(document, &action.target)
			{
				for target in targets {
					for referent in descendants(document, target) {
						let Some(instance) = document.dom.get_by_ref(referent) else {
							continue;
						};
						if action.class.as_deref().is_some_and(|class| !props::is_a(instance, class)) {
							continue;
						}
						let Some(life) = life_of(instance) else { continue };
						let (delay, dur) = match &action.emit {
							Some(Emit::Mode(_)) => (
								props::attribute_number(instance, "EmitDelay").unwrap_or(0.0).max(0.0),
								props::attribute_number(instance, "EmitDuration").unwrap_or(0.0).max(0.0),
							),
							_ => (0.0, 0.0),
						};
						action_end = action_end.max(at + delay + dur + life);
					}
				}
			}
		}
		for tween in &self.tweens {
			let left = left_by(&tween.target, tween.class.as_deref(), &tween.property);
			if !tween.keys.is_empty() {
				for key in &tween.keys {
					if key.at.is_finite() {
						tween_end = tween_end.max(key.at.max(0.0) + left);
					}
				}
			} else if tween.to.is_some() {
				has_infinite_tween |= tween.repeat_count < 0;
				tween_end = tween_end.max(tween.span().1 + left);
			}
		}
		for motion in &self.motion {
			for key in &motion.keys {
				if key.at.is_finite() {
					motion_end = motion_end.max(key.at.max(0.0));
				}
			}
		}

		let finite_end = action_end.max(tween_end).max(motion_end);
		let looping_emitters = self.detect_looping_emitters(document);
		let steady_state_at = looping_emitters.iter().map(|e| e.steady_state_at).reduce(f32::max);
		let steady_window = steady_state_at.map(|t| t + 1.0);

		let finite_parts = || {
			let mut parts = Vec::new();
			if action_end > 0.0 {
				parts.push(format!("actions {:.2}s", action_end));
			}
			if tween_end > 0.0 {
				if has_infinite_tween {
					parts.push(format!("infinite tween 1 cycle {:.2}s", tween_end));
				} else {
					parts.push(format!("tweens {:.2}s", tween_end));
				}
			}
			if motion_end > 0.0 {
				parts.push(format!("motion {:.2}s", motion_end));
			}
			parts.join(", ")
		};

		let (raw_seconds, source, detail, fallback) = if let Some(steady_at) = steady_state_at {
			let target = steady_window.unwrap_or(steady_at + 1.0);
			let combined = finite_end.max(target);
			let count = looping_emitters.len();
			if finite_end > 0.0 {
				(
					combined,
					"looping-emitters-and-playback",
					format!(
						"{count} looping emitter{} (steady state at {steady_at:.2}s + 1.00s window) and playback ({})",
						if count == 1 { "" } else { "s" },
						finite_parts()
					),
					false,
				)
			} else {
				(
					combined,
					"looping-emitters",
					format!(
						"{count} looping emitter{} still running (steady state at {steady_at:.2}s + 1.00s steady window)",
						if count == 1 { "" } else { "s" }
					),
					false,
				)
			}
		} else if !finite_end.is_finite() || finite_end <= 0.0 {
			(
				2.0,
				"fallback-empty",
				"fallback 2.00s (no playback actions, tweens, motion, or looping emitters)".to_string(),
				true,
			)
		} else {
			let source = if tween_end >= action_end && tween_end >= motion_end {
				if has_infinite_tween { "infinite-tween" } else { "tweens" }
			} else if action_end >= motion_end {
				"actions"
			} else {
				"motion"
			};
			(finite_end, source, finite_parts(), false)
		};

		let seconds = if !raw_seconds.is_finite() || raw_seconds <= 0.0 {
			2.0
		} else {
			raw_seconds.clamp(0.1, 120.0)
		};

		NaturalEnd {
			seconds,
			source,
			detail,
			fallback,
			has_infinite_tween,
			looping_emitters,
			steady_state_at,
		}
	}

	/// Continuous emitters (`ParticleEmitter` with `Rate > 0`, `Fire`, `Smoke`, `Sparkles`) that are
	/// in the world and still enabled after the playback's last event.
	fn detect_looping_emitters(&self, document: &Document) -> Vec<LoopingEmitter> {
		struct State {
			path: String,
			class: String,
			initial_in_world: bool,
			initial_enabled: bool,
			in_world: Vec<(f32, bool)>,
			enabled: Vec<(f32, bool)>,
			forced: Vec<(f32, bool)>,
			rate_events: Vec<(f32, f32)>,
			time_scale_events: Vec<(f32, f32)>,
			raw_life: f32,
		}

		let mut world_set: std::collections::HashSet<Ref> = std::collections::HashSet::new();
		for &root in &document.roots {
			world_set.extend(descendants(document, root));
		}

		let prewarm = if self.prewarm.is_finite() { self.prewarm.max(0.0) } else { 0.0 };
		let mut states: std::collections::HashMap<Ref, State> = std::collections::HashMap::new();
		for instance in document.dom.descendants() {
			let class = instance.class.as_str();
			if !matches!(class, "ParticleEmitter" | "Fire" | "Smoke" | "Sparkles") {
				continue;
			}
			let referent = instance.referent();
			let initial_in_world = world_set.contains(&referent);
			let initial_enabled = props::bool(instance, "Enabled", true);
			let initial_rate = if class == "ParticleEmitter" {
				props::f32(instance, "Rate", 20.0).max(0.0)
			} else {
				1.0
			};
			let initial_time_scale = props::time_scale(instance);
			let raw_life = match class {
				"ParticleEmitter" => match props::get(instance, "Lifetime") {
					Some(Variant::NumberRange(range)) => range.min.max(range.max),
					_ => 10.0,
				},
				"Fire" => 1.5,
				"Smoke" => super::legacy::SMOKE_LIFE,
				"Sparkles" => 1.5,
				_ => 0.0,
			};
			states.insert(
				referent,
				State {
					path: document.path_of(referent),
					class: class.to_string(),
					initial_in_world,
					initial_enabled,
					in_world: vec![(-prewarm, initial_in_world)],
					enabled: if initial_enabled { vec![(-prewarm, true)] } else { Vec::new() },
					forced: Vec::new(),
					rate_events: vec![(-prewarm, initial_rate)],
					time_scale_events: vec![(-prewarm, initial_time_scale)],
					raw_life,
				},
			);
		}
		if states.is_empty() {
			return Vec::new();
		}
		let paths = Paths::new(document);
		let mut parents: Vec<(Ref, Vec<(f32, Ref)>)> = Vec::new();

		for action in &self.actions {
			let at = if action.at.is_finite() { action.at.max(0.0) } else { 0.0 };
			let Ok(targets) = resolve(document, &action.target) else {
				continue;
			};
			let by_attributes = match &action.emit {
				Some(Emit::Mode(mode)) => ByAttributes::parse(mode).ok(),
				_ => None,
			};
			for &target in &targets {
				for referent in descendants(document, target) {
					let Some(instance) = document.dom.get_by_ref(referent) else {
						continue;
					};
					let Some(state) = states.get_mut(&referent) else {
						continue;
					};
					if action.class.as_deref().is_some_and(|class| !props::is_a(instance, class)) {
						continue;
					}
					if let Some(on) = action.enabled {
						if action.force {
							state.forced.push((at, on));
						} else {
							state.enabled.push((at, on));
						}
					}
					if let Some(ts) = action.time_scale {
						state.time_scale_events.push((at, props::time_scale_of(ts)));
					}
					if instance.class == "ParticleEmitter"
						&& let Some(mode) = by_attributes
					{
						let delay = props::attribute_number(instance, "EmitDelay").unwrap_or(0.0).max(0.0);
						let dur = props::attribute_number(instance, "EmitDuration").unwrap_or(0.0).max(0.0);
						match mode {
							ByAttributes::Attributes | ByAttributes::Immediate => {
								state.enabled.push((at, true));
								state.enabled.push((at + dur, false));
							}
							ByAttributes::Cutscene | ByAttributes::Delayed if dur > 0.0 => {
								state.enabled.push((at + delay, true));
								state.enabled.push((at + delay + dur, false));
							}
							_ => {}
						}
					}
				}
			}

			// Property sets (`set`) and parenting (`parent`) use `of_class` targeting.
			if !action.set.is_empty() || action.parent.is_some() {
				let own = of_class(document, targets, action.class.as_deref());
				if !action.set.is_empty() {
					for &referent in &own {
						let Some(state) = states.get_mut(&referent) else {
							continue;
						};
						// (`{"initial": true}`: the file's value, the first event of a Rate and a TimeScale)
						let number = |name: &str, file: f32| action.set.get(name).and_then(|v| if is_initial(v) { Some(file) } else { v.as_f64().map(|v| v as f32) });
						if let Some(on) = action.set.get("Enabled").and_then(|v| if is_initial(v) { Some(state.initial_enabled) } else { v.as_bool() }) {
							state.enabled.push((at, on));
						}
						if state.class == "ParticleEmitter"
							&& let Some(rate) = number("Rate", state.rate_events[0].1)
						{
							state.rate_events.push((at, rate.max(0.0)));
						}
						if let Some(scale) = number("TimeScale", state.time_scale_events[0].1) {
							state.time_scale_events.push((at, props::time_scale_of(scale)));
						}
					}
				}
				if let Some(path) = &action.parent {
					let parent = paths.parent(path).unwrap_or_else(|_| Ref::none());
					for &moved in &own {
						match parents.iter_mut().find(|(referent, _)| *referent == moved) {
							Some((_, events)) => events.push((at, parent)),
							None => parents.push((moved, vec![(at, parent)])),
						}
					}
				}
			}
		}

		// (where each stands goes by all that is parented by then: what is put into a model taken out before is out too)
		for (_, events) in &mut parents {
			events.sort_by(|a, b| a.0.total_cmp(&b.0));
		}
		// (from before the first of them, for the change one at the start makes)
		let effects: Vec<Ref> = states.keys().copied().collect();
		for (referent, spans) in world_spans(document, &parents, -prewarm - 1.0, effects.into_iter()) {
			if let Some(state) = states.get_mut(&referent) {
				state.in_world = spans;
			}
		}

		// Finite tweens on Rate / TimeScale / Enabled can turn a looping emitter off.
		for tween in &self.tweens {
			if tween.repeat_count < 0 || tween.reverses {
				continue;
			}
			let prop = tween.property.as_str();
			if !matches!(prop, "Rate" | "TimeScale" | "Enabled") {
				continue;
			}
			let Ok(targets) = resolve(document, &tween.target) else {
				continue;
			};
			// (one to true is on from its first step)
			let mut on_from = None;
			// (a file may list its keys in any order)
			let final_val = if let Some(last) = tween.keys.iter().max_by(|a, b| a.at.total_cmp(&b.at)) {
				last.value.as_f64().or(last.value.as_bool().map(f64::from)).map(|v| (last.at, v as f32))
			} else if let Some(to) = tween.to.as_ref().and_then(|v| v.as_f64().or(v.as_bool().map(f64::from))) {
				let (starts, ends) = tween.span();
				on_from = (to == 1.0).then_some(starts);
				Some((ends, to as f32))
			} else {
				None
			};
			let Some((end_at, end_val)) = final_val else {
				continue;
			};
			for referent in of_class(document, targets, tween.class.as_deref()) {
				if let Some(state) = states.get_mut(&referent) {
					if prop == "Rate" && state.class == "ParticleEmitter" {
						state.rate_events.push((end_at, end_val.max(0.0)));
					} else if prop == "TimeScale" {
						state.time_scale_events.push((end_at, props::time_scale_of(end_val)));
					} else if prop == "Enabled" {
						state.enabled.extend(on_from.map(|from| (from, true)));
						state.enabled.push((end_at, end_val != 0.0));
					}
				}
			}
		}

		let open_since = |events: &mut Vec<(f32, bool)>| -> Option<f32> {
			events.sort_by(|a, b| a.0.total_cmp(&b.0));
			if !events.last().is_some_and(|(_, on)| *on) {
				return None;
			}
			let mut since = events.last().unwrap().0;
			for &(t, on) in events.iter().rev() {
				if on {
					since = t;
				} else {
					break;
				}
			}
			Some(since)
		};

		let mut out = Vec::new();
		for mut state in states.into_values() {
			if !state.forced.is_empty() {
				state.forced.sort_by(|a, b| a.0.total_cmp(&b.0));
				let first = state.forced[0].0;
				state.enabled.retain(|(t, _)| *t < first - 1e-6);
				state.enabled.extend_from_slice(&state.forced);
			}
			let Some(in_world_since) = open_since(&mut state.in_world) else {
				continue;
			};
			let Some(enabled_since_raw) = open_since(&mut state.enabled) else {
				continue;
			};
			state.rate_events.sort_by(|a, b| a.0.total_cmp(&b.0));
			let final_rate = state.rate_events.last().map(|(_, r)| *r).unwrap_or(0.0);
			if final_rate <= 0.0 {
				continue;
			}
			state.time_scale_events.sort_by(|a, b| a.0.total_cmp(&b.0));
			let final_ts = state.time_scale_events.last().map(|(_, s)| *s).unwrap_or(1.0);
			if final_ts <= 0.0 {
				continue;
			}
			// (as many of its particles are out as will be only a life after its Rate last changed)
			let rate_since = state.rate_events.iter().rev().take_while(|(_, rate)| *rate == final_rate).last().map_or(enabled_since_raw, |(at, _)| *at);
			let enabled_since = enabled_since_raw.max(in_world_since).max(rate_since);
			let lifetime = if state.raw_life.is_finite() {
				(state.raw_life.max(0.0) / final_ts).clamp(0.0, 20.0)
			} else {
				0.0
			};
			let steady_state_at = (enabled_since + lifetime).max(0.0);
			out.push(LoopingEmitter {
				path: state.path,
				class: state.class,
				file_enabled: state.initial_in_world && state.initial_enabled,
				steady_state_at,
			});
		}
		out.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.class.cmp(&b.class)));
		out
	}

	/// [`Playback::resolve`] for the moment `time` (whatever `self.time` holds).
	pub fn resolve_at<'a>(&'a self, document: &Document, time: f32) -> Result<Resolved<'a>> {
		self.resolve_owned(document, time)
	}

	/// [`Playback::resolve_at`], holding nothing of the playback: a live scene keeps it while its recording grows
	/// ([`live`]).
	#[doc(hidden)]
	pub fn resolve_owned(&self, document: &Document, time: f32) -> Result<Resolved<'static>> {
		self.resolve_with(document, time, &Paths::new(document))
	}

	/// [`Playback::resolve_owned`] finding the targets with `paths`.
	fn resolve_with(&self, document: &Document, time: f32, paths: &Paths<'_>) -> Result<Resolved<'static>> {
		self.resolve_channels(document, time, paths, None)
	}

	/// Resolve an offline replay while keeping the given parts at their initial transparency.
	/// The caller checks the initial state and group membership on the unmodified document.
	#[doc(hidden)]
	pub fn resolve_holding_transparency(&self, document: &Document, time: f32, parts: &std::collections::HashSet<Ref>) -> Result<Resolved<'static>> {
		self.resolve_channels(document, time, &Paths::new(document), (!parts.is_empty()).then_some(parts))
	}

	fn resolve_channels(&self, document: &Document, time: f32, paths: &Paths<'_>, hold: Option<&std::collections::HashSet<Ref>>) -> Result<Resolved<'static>> {
		if time.is_nan() {
			bail!("playback: the time to draw is not a number");
		}
		let past = || anyhow::anyhow!("playback: a time of {time} s is past the ten days a playback can run (times count from the playback's start)");
		if self.frames.is_none() && time > LONGEST {
			return Err(past());
		}
		if self.prewarm > LONGEST {
			bail!("playback: a prewarm of {} s is past the ten days a playback can run", self.prewarm);
		}
		let latest = self.latest(time);
		let grid = frame_times(self.frames.as_deref(), latest, self.prewarm);
		// (a recording with no frame up to the moment lists none for it either)
		if grid.is_empty() && time > LONGEST {
			return Err(past());
		}
		let mut tracks = Vec::new();
		let mut motion_tracks = Vec::with_capacity(self.motion.len());
		for motion in &self.motion {
			let first = tracks.len();
			for referent in paths.get(&motion.target)? {
				if let Some(tag) = &motion.tagged {
					if !document.dom.get_by_ref(referent).is_some_and(|instance| super::follow::has_tag(instance, tag)) {
						continue;
					}
				}
				let rest = rest_cframe(document, referent).with_context(|| format!("playback: {} has no CFrame to move", motion.target))?;
				let mut keys = Vec::with_capacity(motion.keys.len());
				for key in &motion.keys {
					keys.push(track_key(motion, rest, key)?);
				}
				keys.sort_by(|a, b| a.0.total_cmp(&b.0));
				tracks.push(Track { referent, rest, keys: keys.into(), physics_from: motion.physics_from });
			}
			motion_tracks.push(first..tracks.len());
		}
		// every property set, switched or tweened, and every instance parented elsewhere, their events
		// in time order (an action's before a tween's at the same time)
		let mut state = StateEvents::from_actions(&self.actions, document, paths, &grid)?;
		let tweens: Vec<std::sync::Arc<Tween>> = self.tweens.iter().cloned().map(std::sync::Arc::new).collect();
		for tween in &tweens {
			if tween.keys.is_empty() && tween.to.is_none() {
				bail!("playback: tween {}.{} has neither keys nor to", tween.target, tween.property);
			}
			// a Lighting's time as the values its channel holds
			let mut tween = tween.clone();
			if matches!(tween.property.as_str(), "ClockTime" | "TimeOfDay")
				&& let Some(referent) = of_class(document, paths.get(&tween.target)?, tween.class.as_deref()).into_iter().find(|&referent| is_time(document, referent, &tween.property))
			{
				let Tween { property, to, keys, .. } = std::sync::Arc::make_mut(&mut tween);
				for value in to.iter_mut().chain(keys.iter_mut().map(|key| &mut key.value)) {
					*value = time_value(property, value).with_context(|| format!("playback: {}.{property}", document.path_of(referent)))?;
				}
			}
			let tween = &tween;
			// played in the frame at or after `at` (its delay is counted from there: [`Running`])
			let start = quantize(&grid, tween.at);
			let mut written = Vec::new();
			for referent in of_class(document, paths.get(&tween.target)?, tween.class.as_deref()) {
				written.extend(moved_tweens(document, referent, tween, &mut state.unread).into_iter().map(|tween| (referent, tween)));
			}
			for (referent, tween) in &written {
				let referent = *referent;
				let facet = Facet::of(document, referent, &tween.property);
				if facet.is_some() {
					for value in tween.to.iter().chain(tween.keys.iter().map(|key| &key.value)) {
						Facet::check(value).with_context(|| format!("playback: {}.{}", document.path_of(referent), tween.property))?;
					}
				}
				let index = state.channel(document, referent, if facet.is_some() { "CFrame" } else { &tween.property });
				if state.channels[index].integer_id {
					for value in tween.to.iter().chain(tween.keys.iter().map(|key| &key.value)) {
						state.channels[index].check_asset(&tween.property, value)?;
					}
				}
				state.channels[index].check_tween(document, tween)?;
				if tween.keys.is_empty() {
					state.channels[index].events.push((start, Event::Tween(tween.clone())));
				} else {
					let channel = &mut state.channels[index];
					let same = channel.keyframes.iter().position(|other| channel.facet(other) == facet);
					same.map(|same| channel.keyframes.remove(same));
					channel.keyframes.push(tween.clone());
				}
			}
		}
		if let Some(parts) = hold {
			// After resolving targets, one wildcard can still animate a visible sibling.
			// Ordinary sets are otherwise checked when applied. Validate them before omission.
			for channel in &state.channels {
				if matches!(channel.property, "MeshContent" | "MeshId") && document.dom.get_by_ref(channel.referent).is_some_and(|v| v.class == "MeshPart") {
					bail!("holding transparency requires stable MeshPart mesh IDs throughout playback");
				}
				if channel.property == "Transparency" && parts.contains(&channel.referent) {
					for (_, event) in &channel.events {
						if let Event::Set(value, _) = event {
							channel.check_value(document, channel.property, value)?;
						}
					}
				}
			}
			state.channels.retain(|channel| channel.property != "Transparency" || !parts.contains(&channel.referent));
			state.known.clear();
			state.known.extend(state.channels.iter().enumerate().map(|(i, c)| ((c.referent, c.property), i)));
		}
		let StateEvents { mut channels, known, mut parents, parent_by_ref, mut refs, ref_by_key, mut unread } = state;
		unread.settle();
		for channel in &mut channels {
			channel.finalize(&grid);
		}
		// every emitter, trail and legacy effect's events, from the file's state and the actions
		let mut timelines: std::collections::HashMap<Ref, Timeline> = std::collections::HashMap::new();
		for instance in document.dom.descendants() {
			if let Some(timeline) = file_timeline(instance, self.prewarm) {
				timelines.insert(instance.referent(), timeline);
			}
		}
		{
			// switches and TimeScales whose values their channel works out: tweens, and sets back to the file's value or of an `add`
			let worked: std::collections::HashSet<(Ref, &'static str)> = channels.iter().filter(|channel| channel.works_out_switch()).map(|channel| (channel.referent, channel.property)).collect();
			let mut sink = TimelineSink { timelines: &mut timelines, raw: None, touched: None, worked: Some(&worked) };
			for action in &self.actions {
				effect_events(action, document, paths, &grid, &mut sink, None)?;
			}
			for channel in channels.iter().filter(|channel| worked.contains(&(channel.referent, channel.property))) {
				if let (Some(instance), Some(timeline)) = (document.dom.get_by_ref(channel.referent), timelines.get_mut(&channel.referent)) {
					channel.switch_events(instance.class.as_str(), &grid, timeline);
				}
			}
		}
		// an Explosion nothing emits goes off when the effect is placed in the world, at 0
		for instance in document.dom.descendants() {
			if instance.class == "Explosion"
				&& let Some(timeline) = timelines.get_mut(&instance.referent())
				&& timeline.emits.is_empty()
			{
				timeline.emits.push(Burst::at(quantize(&grid, 0.0), 1));
			}
		}
		// forced switches win over the playback's own
		let forced = self.forced_switches(document, paths, &grid)?;
		for (referent, switches) in &forced {
			if let Some(timeline) = timelines.get_mut(referent) {
				timeline.force(switches);
			}
		}
		let start = -self.prewarm;
		let mut timelines: std::collections::HashMap<Ref, Timeline> = timelines.into_iter().map(|(referent, timeline)| (referent, timeline.sorted(start))).collect();
		let rate_channels = channels.iter().enumerate().filter(|(_, channel)| channel.property == "Rate").map(|(index, channel)| (channel.referent, index)).collect();
		let mut force_channels = Default::default();
		note_forces(&mut force_channels, &channels, 0);
		for (_, events) in &mut parents {
			events.sort_by(|a, b| a.0.total_cmp(&b.0));
		}
		// what a Roblox client runs of an emitter, a trail, a beam or a legacy effect the playback takes out of
		// the world and back ([`Timeline::in_world`])
		let mut out_of_world = std::collections::HashMap::new();
		for (referent, spans) in world_spans(document, &parents, start, timelines.keys().copied().filter(|&referent| document.dom.get_by_ref(referent).is_some_and(|instance| world_runs(instance.class.as_str())))) {
			if let Some(timeline) = timelines.get_mut(&referent) {
				let explosion = document.dom.get_by_ref(referent).is_some_and(|instance| instance.class == "Explosion");
				let moved = out_of_world_timeline(timeline, &spans, explosion, start);
				out_of_world.insert(referent, (std::mem::replace(timeline, moved), spans));
			}
		}
		for (_, _, events) in &mut refs {
			events.sort_by(|a, b| a.0.total_cmp(&b.0));
		}
		let mut emitter_seeds = std::collections::HashMap::new();
		keep_emitter_seeds(document, &parent_by_ref, timelines.keys().copied(), &mut emitter_seeds);
		let homes = parents.iter().map(|(referent, _)| document.dom.get_by_ref(*referent).map_or(Ref::none(), |instance| instance.parent())).collect();
		let named = refs.iter().map(|(referent, property, _)| document.dom.get_by_ref(*referent).and_then(|instance| props::reference(instance, property)).unwrap_or(Ref::none())).collect();
		let mut track_by_ref = std::collections::HashMap::with_capacity(tracks.len());
		for (index, track) in tracks.iter().enumerate() {
			track_by_ref.entry(track.referent).or_insert(index);
		}
		let (end, time) = drawn_through(&grid, self.frames.is_some(), time);
		let frames = grid[..end].to_vec();
		Ok(Resolved {
			playback: Settings::of(self),
			time,
			grid,
			latest,
			tracks,
			motion_tracks,
			track_by_ref,
			moving: Default::default(),
			moving_base: Default::default(),
			movers: Default::default(),
			out_of_world,
			emitter_seeds,
			timelines,
			frames,
			channels,
			channel_by_key: known,
			rate_channels,
			force_channels,
			parents,
			parent_by_ref,
			refs,
			ref_by_key,
			birth_boxes: Default::default(),
			birth_children: Default::default(),
			homes,
			named,
			forced,
			scans: Default::default(),
			shares: Default::default(),
			trails: Default::default(),
			beams: Default::default(),
			beam_prefixes: Default::default(),
			rate_prefixes: Default::default(),
			lifetimes: Default::default(),
			views: Default::default(),
			chrome: Default::default(),
			live: None,
			fast: false,
			trail_full_scans: Default::default(),
			trail_frames_scanned: Default::default(),
			trail_points_visited: Default::default(),
			trail_changes_kept: Default::default(),
			_playback: std::marker::PhantomData,
			unread,
		})
	}

	/// The forced switches ([`Action::force`]) of every switchable instance they reach: at or under
	/// the target in the file, and at or under whatever the playback parents under what they reach.
	fn forced_switches(&self, document: &Document, paths: &Paths<'_>, grid: &[f32]) -> Result<std::collections::HashMap<Ref, Vec<(f32, bool)>>> {
		let mut forced: std::collections::HashMap<Ref, Vec<(f32, bool)>> = std::collections::HashMap::new();
		if !self.actions.iter().any(|action| action.force && action.enabled.is_some()) {
			return Ok(forced);
		}
		// (instance, new parent) of every parenting into the world
		let mut moves: Vec<(Ref, Ref)> = Vec::new();
		for action in &self.actions {
			let Some(path) = &action.parent else {
				continue;
			};
			let parent = paths.parent(path)?;
			if parent.is_some() {
				moves.extend(of_class(document, paths.get(&action.target)?, action.class.as_deref()).into_iter().map(|referent| (referent, parent)));
			}
		}
		for action in self.actions.iter().filter(|action| action.force) {
			let Some(on) = action.enabled else {
				continue;
			};
			let at = quantize(grid, action.at);
			let targets = paths.get(&action.target)?;
			let mut reached: std::collections::HashSet<Ref> = std::collections::HashSet::new();
			for &target in &targets {
				reached.extend(descendants(document, target));
			}
			loop {
				let before = reached.len();
				for &(moved, parent) in &moves {
					if reached.contains(&parent) && !reached.contains(&moved) {
						reached.extend(descendants(document, moved));
					}
				}
				if reached.len() == before {
					break;
				}
			}
			for referent in reached {
				if document.dom.get_by_ref(referent).is_some_and(|instance| switches(action, instance, referent, &targets)) {
					forced.entry(referent).or_default().push((at, on));
				}
			}
		}
		for switches in forced.values_mut() {
			switches.sort_by(|a, b| a.0.total_cmp(&b.0));
		}
		Ok(forced)
	}
}

/// What a moment's history keeps for a later moment of a playback that only grows at its end (a recording drawn as it is
/// made: [`super::live`]): the emitters' Rate scans, the trails' scans and the beams' forgotten prefixes. A later
/// moment resolved anew takes them up ([`Resolved::resume`]) where its frames begin with the ones they covered, as
/// [`Resolved::at`] keeps them for a moment of the same resolution.
#[doc(hidden)]
pub struct Scans {
	grid: Vec<f32>,
	scans: std::collections::HashMap<(Ref, u64), RateScan>,
	/// What stays of each live emitter's births ([`live_emitters::Drawn`])
	births: std::collections::HashMap<(Ref, u64), live_emitters::Drawn>,
	trails: std::collections::HashMap<Ref, TrailScan>,
	/// How each of those trails was switched, in time order
	switches: std::collections::HashMap<Ref, Vec<(f32, bool)>>,
	/// How many of the playback's actions and tweens they were made with
	actions: usize,
	tweens: usize,
	beam_prefixes: std::collections::HashMap<Ref, BeamScan>,
	rate_prefixes: std::collections::HashMap<(Ref, u64), RateScan>,
	lifetimes: std::collections::HashMap<Ref, f32>,
	/// The changed Rates the scans went by
	rates: std::collections::HashMap<Ref, Channel>,
	/// The timelines the scans went by, where one can have changed since
	timelines: std::collections::HashMap<Ref, Timeline>,
}

impl Resolved<'_> {
	/// What this moment's history keeps for a later one ([`Scans`]), of a playback with so many `actions`.
	#[doc(hidden)]
	pub fn into_scans(self, actions: usize) -> Scans {
		let mut scans = self.scans.into_inner();
		let mut trails = self.trails.into_inner();
		let mut births = Default::default();
		if let Some(live) = self.live {
			births = live.births.into_inner();
			live.emitters.into_inner().into_scans(&mut scans, &mut births, &mut trails);
		}
		let switched = |trail: &Ref| {
			let mut enabled = self.out_of_world.get(trail).map(|(raw, _)| raw).or_else(|| self.timelines.get(trail))?.enabled.clone();
			// (one that failed to grow can have later ones behind them)
			enabled.sort_by(|a, b| a.0.total_cmp(&b.0));
			Some((*trail, enabled))
		};
		let switches = trails.keys().filter_map(switched).collect();
		let tweens = self.playback.tweens;
		let rates = self.channels.into_iter().filter(|channel| channel.property == "Rate").map(|channel| (channel.referent, channel)).collect();
		Scans { tweens, grid: self.frames, scans, births, trails, switches, actions, beam_prefixes: self.beam_prefixes, rate_prefixes: self.rate_prefixes, lifetimes: self.lifetimes, rates, timelines: self.timelines }
	}

	/// Marks this as a live scene's, whether it keeps its history from frame to frame or works it out anew at each
	/// (a live scene's Anew and Check modes): it takes the history's fast forms where `fast` ([`history_fast`] but in tests).
	#[doc(hidden)]
	pub fn for_live(&mut self, fast: bool) {
		self.fast = fast;
	}

	/// Takes up what an earlier moment's history kept, when this one's frames begin with the frames it covered (as
	/// [`Resolved::at`] keeps a resolution's scans while its grid only grows).
	#[doc(hidden)]
	pub fn resume(&mut self, mut kept: Scans, document: &Document, playback: &Playback) {
		let went = std::mem::take(&mut kept.timelines);
		self.take_up(kept, document, playback);
		self.drop_changed(&went, f32::NEG_INFINITY, f32::NEG_INFINITY);
	}

	/// Drops the Rate scans that went through a frame which something came late for: a switch, a TimeScale, a call or a parenting that their
	/// emitter's timeline didn't have (`went`, those they went by). Before `clocks` and `calls` a sweep has let go of some of them
	/// ([`Timeline::parts_from`]). They are kept from the next sweep on ([`Resolved::keep_rate`]).
	fn drop_changed(&mut self, went: &std::collections::HashMap<Ref, Timeline>, clocks: f32, calls: f32) {
		let mut late = Vec::new();
		self.scans.get_mut().retain(|&(referent, system), scan| {
			let (Some(old), Some(now)) = (went.get(&referent), self.timelines.get(&referent)) else { return true };
			let stays = !scan.counted(old.parts_from(now, clocks, calls));
			if !stays {
				late.push(((referent, system), scan.rate, scan.longest));
			}
			stays
		});
		for (key, rate, longest) in late {
			self.keep_rate(key, rate, longest);
		}
	}

	/// Has the sweeps take an emitter's Rate scan on to what they forget ([`live::LiveState::checkpoint_rates`]): what comes late for it once can
	/// do so in every frame, and each time only the frames since are gone through again.
	fn keep_rate(&mut self, key: (Ref, u64), rate: f32, longest: Longest) {
		self.rate_prefixes.entry(key).or_insert_with(|| RateScan::new(self.time, rate, longest));
	}

	fn take_up(&mut self, kept: Scans, document: &Document, playback: &Playback) {
		// Matching frame times alone cannot validate a beam's speed, switches or offsets. Only the
		// forgotten prefix is immutable, even when a failed grow already appended more frames.
		let common = kept.grid.iter().zip(&self.frames).take_while(|(a, b)| a.to_bits() == b.to_bits()).count();
		self.beam_prefixes = kept.beam_prefixes;
		self.beam_prefixes.retain(|_, scan| scan.index <= common);
		self.rate_prefixes = kept.rate_prefixes;
		self.lifetimes = kept.lifetimes;
		self.rate_prefixes.retain(|_, scan| scan.index <= common);
		if common < kept.grid.len() {
			// (the oldest particles' flights hold: the sets from then are forgotten. But not where they were folded up to a set that is still to
			// come, back before it)
			let time = self.time;
			let flown = |flown: Flown| if flown.cut.is_none_or(|cut| cut.set <= time + 1e-6) { flown } else { Flown::default() };
			if let Some(live) = self.live.as_mut() {
				*live.births.get_mut() = kept.births.into_iter().map(|(key, drawn)| (key, live_emitters::Drawn { flown: flown(drawn.flown), ..drawn })).collect();
			}
			return;
		}
		let mut scans = kept.scans;
		// a Rate that came late for a frame whose step is counted (what is forgotten stays as it was)
		scans.retain(|(referent, system), scan| {
			let Some(channel) = self.rate_channels.get(referent).map(|&index| &self.channels[index]) else { return true };
			let old = kept.rates.get(referent).map_or(Rates { channel: None, file: scan.rate }, Rates::of);
			let from = self.rate_prefixes.get(&(*referent, *system)).map_or(0, |prefix| prefix.index.saturating_sub(1));
			let to = self.frames.partition_point(|&frame| scan.counted(frame));
			Rates::of(channel).same(&old, &self.frames[from.min(to)..to])
		});
		*self.scans.get_mut() = scans;
		*self.trails.get_mut() = kept.trails;
		if let Some(live) = self.live.as_mut() {
			*live.births.get_mut() = kept.births;
		}
		// (a place written since, late for a frame scanned already: such a trail is scanned again from the first frame, so
		// where its older sets are forgotten the length behind it, `dropped`, counts from the oldest set left. One whose past is gone and
		// that keeps a `lay` goes back to that frame only)
		let (actions, tweens) = (&playback.actions[kept.actions.min(playback.actions.len())..], &playback.tweens[kept.tweens.min(playback.tweens.len())..]);
		let since = |acts: fn(&Action) -> bool, changes: fn(&str) -> bool| {
			let sets = actions.iter().filter(|action| acts(action))
				// (an action that clears as well does so in the frame before the rest of it, or in the same)
				.map(|action| if action.clear { cleared_at(&self.grid, action.at) } else { quantize(&self.grid, action.at) });
			let tweens = tweens.iter().filter(|tween| changes(&tween.property))
				// (keys give the value before the first of them too)
				.map(|tween| if tween.keys.is_empty() { quantize(&self.grid, tween.at) } else { f32::NEG_INFINITY });
			sets.chain(tweens).fold(f32::INFINITY, f32::min)
		};
		let placed_from = since(live::places, live::changes_place);
		// (nor where a changed trail's texture lies, unless its past is gone: then it goes back to that frame)
		let told = self.told_trails(document, actions, tweens);
		let forgot = self.forgot();
		let mut trails = std::mem::take(self.trails.get_mut());
		trails.retain(|&trail, scan| {
			scan.channels = usize::MAX;
			scan.place(placed_from);
			let laid_from = if told.is_empty() { [f32::INFINITY; 2] } else { self.told_from(document, trail, &told, kept.switches.get(&trail)) };
			let late = laid_from.map(|at| if at <= scan.previous + 1e-6 { at } else { f32::INFINITY });
			scan.revise(Some(&late), forgot) && (forgot || scan.stands())
		});
		*self.trails.get_mut() = trails;
	}

	/// What `actions` and `tweens` say that changes a trail they name, or that is under what they name: from which frames on, by the instance named.
	fn told_trails(&self, document: &Document, actions: &[Action], tweens: &[Tween]) -> std::collections::HashMap<Ref, Told> {
		let mut told: std::collections::HashMap<Ref, Told> = Default::default();
		if self.trails.lock().is_empty() {
			return told;
		}
		let paths = Paths::new(document);
		let mut say = |target: &str, from: Late, switch: Option<(f32, bool)>| {
			// (a path that names nothing has no resolution)
			for named in paths.get(target).unwrap_or_default() {
				let told = told.entry(named).or_default();
				told.from = std::array::from_fn(|which| told.from[which].min(from[which]));
				told.switches.extend(switch);
			}
		};
		let laid = |name: &str, at: f32| match name {
			"Lifetime" => [at, f32::INFINITY],
			name if lays(name) => [f32::INFINITY, at],
			_ => [f32::INFINITY; 2],
		};
		for action in actions {
			// (an action that clears as well does so in the frame before the rest of it, or in the same)
			let at = if action.clear { cleared_at(&self.grid, action.at) } else { quantize(&self.grid, action.at) };
			// (what isn't simply on or off, or wins over other switches, may change any frame from there on: only a resolution tells)
			let (enabled, set) = (action.enabled, action.set.get("Enabled"));
			let switch = enabled.or_else(|| set.and_then(|value| value.as_bool())).filter(|&on| !action.force && set.is_none_or(|value| value.as_bool() == Some(on)));
			let whole = if action.clear || action.parent.is_some() || switch.is_none() && (enabled.is_some() || set.is_some()) { at } else { f32::INFINITY };
			let from = action.set.keys().filter(|name| *name != "Enabled").map(|name| laid(name, at)).fold([f32::INFINITY, whole], |from, late| std::array::from_fn(|which| from[which].min(late[which])));
			if switch.is_some() || from != [f32::INFINITY; 2] {
				say(&action.target, from, switch.map(|on| (at, on)));
			}
		}
		for tween in tweens {
			// (keys give the value before the first of them too)
			let from = laid(&tween.property, if tween.keys.is_empty() { quantize(&self.grid, tween.at) } else { f32::NEG_INFINITY });
			if from != [f32::INFINITY; 2] {
				say(&tween.target, from, None);
			}
		}
		told
	}

	/// From when on a `trail` is another by what was `told` of it and of all that has held it: not where it was `switched` so before (none: as the
	/// file has it).
	fn told_from(&self, document: &Document, trail: Ref, told: &std::collections::HashMap<Ref, Told>, switched: Option<&Vec<(f32, bool)>>) -> Late {
		let file = [(f32::NEG_INFINITY, document.dom.get_by_ref(trail).is_none_or(|instance| props::bool(instance, "Enabled", true)))];
		let was = switched.filter(|switched| !switched.is_empty()).map_or(&file[..], Vec::as_slice);
		let mut late = [f32::INFINITY; 2];
		let (mut open, mut seen) = (vec![trail], std::collections::HashSet::new());
		while let Some(at) = open.pop() {
			if at.is_none() || !seen.insert(at) {
				continue;
			}
			if let Some(told) = told.get(&at) {
				let over = told.switches.iter().filter(|&&switch| switches_over(was, switch)).map(|&(from, _)| from);
				late = [late[0].min(told.from[0]), over.fold(late[1].min(told.from[1]), f32::min)];
			}
			open.extend(document.dom.get_by_ref(at).map(|instance| instance.parent()));
			open.extend(self.parent_by_ref.get(&at).into_iter().flat_map(|&index| self.parents[index].1.iter().map(|&(_, parent)| parent)));
		}
		late
	}
}

impl Resolved<'_> {
	/// The moment this resolved playback currently stands at.
	pub fn time(&self) -> f32 {
		self.time
	}

	/// The moment drawn for `time` in this playback: `time`, or the recorded frame just after it that it draws
	/// ([`drawn_through`]).
	pub fn moment(&self, time: f32) -> f32 {
		drawn_through(&self.grid, self.playback.frames.is_some(), time).1
	}

	/// The frame the moment shows: the last of the playback's frames at or before it, as its events wait for them (a
	/// moment a few microseconds before a frame, its time rounded, still shows the frame before, unless the frame's own
	/// time is the rounded one, a recorded frame's: [`drawn_through`]).
	pub fn frame_time(&self) -> f32 {
		match self.grid.partition_point(|&frame| frame <= self.time + 1e-6) {
			0 => self.time,
			count => self.grid[count - 1],
		}
	}

	/// The kind of device the recorded client ran on (a desktop's unless its recording says otherwise).
	pub fn device(&self) -> super::chrome::Device {
		match self.playback.device.as_deref() {
			Some("touch" | "phone" | "tablet") => super::chrome::Device::Touch,
			Some("gamepad" | "console") => super::chrome::Device::Gamepad,
			_ => super::chrome::Device::Desktop,
		}
	}

	/// Whether [`Resolved::at`] moves to every moment up to `last`, so nothing resolves the playback again.
	#[doc(hidden)]
	pub fn holds_to(&self, last: f32) -> bool {
		// (the frames' end never falls as the moment moves on: the same at both ends is the same between them)
		last <= LONGEST && (!self.playback.events || [f32::NEG_INFINITY, last].iter().all(|&time| self.playback.latest(time).to_bits() == self.latest.to_bits()))
	}

	/// Moves to the moment `time` of the same document, as resolving it there gives, when its frames
	/// are those this one waits for (false: resolve again).
	pub fn at(&mut self, time: f32) -> bool {
		// (resolving says why it refuses such a moment)
		if time.is_nan() || (time > LONGEST && (self.playback.frames.is_none() || self.grid.is_empty())) {
			return false;
		}
		let latest = self.playback.latest(time);
		if latest.to_bits() != self.latest.to_bits() {
			// with no action or tween nothing is timed by the grid: resolving again gives this but for
			// the grid's end (a map clip without a playback resolved its whole document every frame)
			if self.playback.events {
				return false;
			}
			let new_grid = frame_times(self.playback.frames.as_deref(), latest, self.playback.prewarm);
			let extends_prefix = new_grid.len() >= self.grid.len() && self.grid.iter().zip(&new_grid).all(|(a, b)| a.to_bits() == b.to_bits());
			self.grid = new_grid;
			self.latest = latest;
			self.views.get_mut().clear();
			if !extends_prefix || !self.playback.viewer.is_empty() {
				self.scans.get_mut().clear();
			}
			if !extends_prefix {
				self.shares.get_mut().clear();
				self.trails.get_mut().clear();
				self.beams.get_mut().clear();
				self.beam_prefixes.clear();
				self.rate_prefixes.clear();
			}
		}
		let (end, moment) = drawn_through(&self.grid, self.playback.frames.is_some(), time);
		self.time = moment;
		self.frames.clear();
		self.frames.extend_from_slice(&self.grid[..end]);
		// what moves each instance follows the parents of the moment drawn
		self.moving.get_mut().clear();
		true
	}

	/// The instances whose sets, switches and tweens leave a property another value at the moment drawn than at `from`.
	pub fn changed_since(&self, from: f32) -> std::collections::HashSet<Ref> {
		// (a recorded frame's own time may be the rounded one: what it set was there at `from`)
		let from = self.moment(from);
		let mut changed: std::collections::HashSet<_> = self.channels.iter().filter(|channel| channel.differs(from, self.time)).map(|channel| channel.referent).collect();
		for ((referent, _, events), &initial) in self.refs.iter().zip(&self.named) {
			let value = |t: f32| match events.partition_point(|(at, _)| *at <= t + 1e-6) {
				0 => initial,
				i => events[i - 1].1,
			};
			if value(from) != value(self.time) {
				changed.insert(*referent);
			}
		}
		// Dedicated timeScale actions have no property channel. spawn_scale is keyed at the write,
		// unlike the ageing clock which starts one step earlier.
		for (&referent, timeline) in &self.timelines {
			let raw = self.out_of_world.get(&referent).map_or(timeline, |(raw, _)| raw);
			let scales = &raw.spawn_scale;
			if scales.len() > 1 && step_value(scales, from) != step_value(scales, self.time) {
				changed.insert(referent);
			}
		}
		changed
	}

	/// A tracked attachment can itself frame another track, even through Folders. The file's
	/// traversal order stops being useful once a parent action moves one under another.
	fn ordered_attachments(&self, document: &Document) -> Vec<(Ref, usize)> {
		let mut attachments: Vec<_> = self.track_by_ref.iter().filter_map(|(&referent, &track)| {
			let instance = document.dom.get_by_ref(referent)?;
			props::is_a(instance, "Attachment").then_some((referent, track))
		}).collect();
		attachments.sort_by_cached_key(|&(referent, track)| {
			let mut depth = 0usize;
			let mut current = referent;
			while let Some(instance) = document.dom.get_by_ref(current) {
				if props::is_a(instance, "BasePart") || props::is_a(instance, "Model") {
					break;
				}
				depth += 1;
				current = instance.parent();
			}
			(depth, track)
		});
		attachments
	}

	/// Read the same posed parent as extraction, after parts, pivots, references and parents
	/// have settled. A local property set or tween still wins over world motion.
	fn attachment_local(&self, document: &Document, referent: Ref, track: usize) -> Option<Variant> {
		if self.changed_value(referent, "CFrame", self.time).is_some() {
			return None;
		}
		let parent = document.dom.get_by_ref(referent)?.parent();
		let frame = super::beams::parent_frame(document, parent).unwrap_or(Affine3A::IDENTITY);
		Some(crate::scene::build::cframe(frame.inverse() * self.tracks[track].pose(self.time)).into())
	}

	/// The nearest moving target at or above an instance.
	fn track_of(&self, document: &Document, referent: Ref) -> Option<usize> {
		if let Some(known) = self.moving.read().get(&referent) {
			return *known;
		}
		if let Some(known) = self.moving_base.get(&referent) {
			return *known;
		}
		let found = match self.track_by_ref.get(&referent).copied() {
			Some(index) => Some(index),
			None => {
				let parent = document.dom.get_by_ref(referent).map(|instance| instance.parent()).filter(|parent| parent.is_some());
				parent.and_then(|parent| self.track_of(document, parent))
			}
		};
		self.moving.write().insert(referent, found);
		found
	}

	/// An emitter's viewer-masked timeline over the grid ([`Playback::viewer`]), none without a
	/// viewer: from each frame of the grid's previous one on, 1 where the viewer's camera at that
	/// frame has some of the box the emitter is culled by in view ([`super::particles::Way::bounds`]),
	/// made of what it was set to in that frame ([`Ways`]), else 0, also where it isn't drawn then ([`Held`]; [`Timeline::watched`]).
	/// Worked out once per grid.
	fn watched_timeline(&self, document: &Document, referent: Ref, base: &Timeline, emitter: &super::particles::ParticleEmitter, mount: EmitterFrames<'_>, size_channel: Option<&Channel>) -> Option<std::sync::Arc<Timeline>> {
		let viewer = &self.playback.viewer;
		if viewer.is_empty() {
			return None;
		}
		if let Some(live) = &self.live {
			return Some(self.watched_live(live, document, referent, base, emitter, mount, size_channel));
		}
		let view_key = (referent, system_key(emitter));
		if let Some(cached) = self.views.lock().get(&view_key) {
			return Some(cached.clone());
		}
		let sent_by = self.sent_by(document, referent);
		// (what is worked out here holds for every moment of the grid, whichever is drawn)
		let mut ways = self.ways(document, emitter, &sent_by, emitter.way(), f32::INFINITY);
		let held = self.held(document, referent);
		let mut view: Vec<(f32, f32)> = Vec::new();
		let mut viewer_idx = 0usize;
		let static_bounds = match mount.anchor {
			TrailAnchor::Static { cframe } if mount.source.is_none() && size_channel.is_none() && sent_by.is_empty() => Some(ways.bounds(self, mount, None, 0.0, cframe)),
			_ => None,
		};
		let mut last_viewer_idx = usize::MAX;
		let mut last_seen = 0.0f32;
		for (index, &frame) in self.grid.iter().enumerate() {
			while viewer_idx + 1 < viewer.len() && viewer[viewer_idx + 1].at <= frame + 1e-4 {
				viewer_idx += 1;
			}
			let seen = if !held.at(self, frame) {
				0.0
			} else if let Some(bounds) = static_bounds {
				if viewer_idx != last_viewer_idx {
					last_viewer_idx = viewer_idx;
					last_seen = if viewer[viewer_idx].sees(bounds) { 1.0 } else { 0.0 };
				}
				last_seen
			} else {
				let bounds = ways.bounds(self, mount, size_channel, frame, &mount.sample(self, frame));
				if viewer[viewer_idx].sees(bounds) { 1.0 } else { 0.0 }
			};
			let from = if index == 0 { f32::NEG_INFINITY } else { self.grid[index - 1] };
			if view.last().is_none_or(|&(_, last)| last != seen) {
				view.push((from, seen));
			}
		}
		let watched = std::sync::Arc::new(Timeline::watched(base, &view, &self.grid, None, -self.playback.prewarm));
		self.views.lock().insert(view_key, watched.clone());
		Some(watched)
	}

	/// The channels an emitter's view goes by ([`Ways`]), by index.
	fn sent_by(&self, document: &Document, referent: Ref) -> Vec<usize> {
		let names = document.dom.get_by_ref(referent).map_or(&[][..], sent_by_names);
		names.iter().filter_map(|name| self.channel_by_key.get(&(referent, *name)).copied()).collect()
	}

	/// What it goes by in each frame: `emitter` holds what it is set to from the moment `from` on, and its way is `now`.
	fn ways<'a>(&'a self, document: &'a Document, emitter: &'a super::particles::ParticleEmitter, sent_by: &[usize], now: super::particles::Way, from: f32) -> Ways<'a> {
		let rise = emitter.reference.and_then(|reference| Some(reference.sent(document.dom.get_by_ref(emitter.referent?)?).rise)).unwrap_or(0.0);
		Ways { document, emitter, sent_by: sent_by.iter().map(|&index| &self.channels[index]).collect(), from, now: (now, rise, emitter.size), read: None }
	}

	fn held<'a>(&'a self, document: &'a Document, referent: Ref) -> Held<'a> {
		let needs = document.dom.get_by_ref(referent).is_some_and(|instance| matches!(instance.class.as_str(), "ParticleEmitter" | "Fire" | "Smoke" | "Sparkles"));
		Held {
			spans: self.out_of_world.get(&referent).map_or(&[], |(_, spans)| spans),
			parented: (needs && self.parent_by_ref.contains_key(&referent)).then_some((document, referent)),
		}
	}

	/// Sets the model's state at the moment drawn: every moving part's CFrame and every moving
	/// attachment's (relative to its parent), the actions' `set`s and Enabled, and the tweens. What it
	/// changed comes back to undo.
	pub fn apply_state(&self, document: &mut Document) -> Result<Undo> {
		if self.parents.len() > 1 {
			self.check_parents(document, self.parents.iter().map(|&(child, _)| child))?;
		}
		let mut undo = Undo::default();
		if let Err(error) = self.write_state(document, &mut undo) {
			// A conversion can fail after earlier writes, before the attachment times were saved.
			undo.replace_attached(document, Default::default());
			undo.restore(document);
			return Err(error);
		}
		let attached = self.attached(document);
		undo.replace_attached(document, attached);
		Ok(undo)
	}

	fn write_state(&self, document: &mut Document, undo: &mut Undo) -> Result<()> {
		let time = self.time;
		// motion: parts follow their nearest moving target, moving attachments are placed, and models'
		// pivots go along as PivotTo carries them (an attachment under a model is relative to its pivot:
		// an effect's pieces fly with the attachments under their models)
		let mut moves: Vec<(Ref, Affine3A)> = Vec::new();
		let mut pivots: Vec<(Ref, Affine3A)> = Vec::new();
		if !self.tracks.is_empty() {
			let mut first = false;
			let Movers { list: movers, at_rest, .. } = self.movers.get_or_init(|| {
				first = true;
				let mut movers = Movers::default();
				for instance in document.dom.descendants() {
					movers.add(self, document, instance);
				}
				movers.at_rest = self.moving.read().clone();
				movers
			});
			// (a moment moved to with `at` starts from what the walk left, as the walk itself did)
			if !first {
				let mut moving = self.moving.write();
				for (&referent, &found) in at_rest {
					moving.insert(referent, found);
				}
			}
			for &mover in movers {
				// a track's own target goes where its keys put it; what hangs under it follows by the delta
				// (pose times rest inverse times rest: exact in theory, but a part parked far away, as the
				// game's part pools park theirs 9e9 studs out, loses its place to f32 rounding that way)
				match mover {
					Mover::Part(referent, index) => {
						if let Some(rest) = document.dom.get_by_ref(referent).and_then(|instance| props::cframe(instance, "CFrame")) {
							let track = &self.tracks[index];
							moves.push((referent, if track.referent == referent { track.pose(time) } else { track.delta(time) * rest }));
						}
					}
					Mover::Model(referent, index) => {
						if let Some(rest) = document.dom.get_by_ref(referent).and_then(|instance| props::cframe(instance, "WorldPivotData")) {
							let track = &self.tracks[index];
							pivots.push((referent, if track.referent == referent { track.pose(time) } else { track.delta(time) * rest }));
						}
					}
				}
			}
		}
		for (referent, cframe) in moves {
			undo.set(document, referent, "CFrame", crate::scene::build::cframe(cframe).into());
		}
		for (referent, pivot) in pivots {
			undo.set(document, referent, "WorldPivotData", Variant::OptionalCFrame(Some(crate::scene::build::cframe(pivot))));
		}
		// every property as its sets, switches and tweens leave it by then
		for channel in &self.channels {
			if channel.keyframes.is_empty() {
				let index = channel.states.partition_point(|(at, _)| *at <= time + 1e-6);
				if index == 0 {
					continue;
				}
				if let ChannelState::Value { json, primary, alias } = &channel.states[index - 1].1 {
					let Some(value) = json.as_ref() else {
						continue;
					};
					let converted = match primary.get() {
						Some(cached) => cached.clone(),
						None => {
							let existing = document.dom.get_by_ref(channel.referent).and_then(|instance| props::get(instance, channel.property).cloned());
							let converted = channel.primary_variant(value, existing.as_ref()).with_context(|| format!("playback: {}.{}", document.path_of(channel.referent), channel.property))?;
							// (a relative local path set is read where the document's are)
							let converted = document.local_content(converted);
							let _ = primary.set(converted.clone());
							converted
						}
					};
					undo.set(document, channel.referent, channel.property, converted);
					if let Some(alias_name) = channel.alias {
						let converted = match alias.get() {
							Some(cached) => cached.clone(),
							None => {
								let computed = match document.dom.get_by_ref(channel.referent).and_then(|instance| instance.properties.get(&rbx_dom_weak::ustr(alias_name)).cloned()) {
									Some(old) => {
										let converted = channel.alias_variant(value, &old).with_context(|| format!("playback: {}.{alias_name}", document.path_of(channel.referent)))?;
										Some(document.local_content(converted))
									}
									None => None,
								};
								let _ = alias.set(computed.clone());
								computed
							}
						};
						if let Some(converted) = converted {
							undo.set(document, channel.referent, alias_name, converted);
						}
					}
					continue;
				}
			}
			let Some(value) = channel.at(time) else {
				continue;
			};
			let existing = document.dom.get_by_ref(channel.referent).and_then(|instance| props::get(instance, channel.property).cloned());
			let converted = channel.primary_variant(&value, existing.as_ref()).with_context(|| format!("playback: {}.{}", document.path_of(channel.referent), channel.property))?;
			// (a relative local path set is read where the document's are)
			let converted = document.local_content(converted);
			undo.set(document, channel.referent, channel.property, converted);
			// the other name too where the instance holds it, which would draw otherwise
			if let Some(alias) = channel.alias
				&& let Some(old) = document.dom.get_by_ref(channel.referent).and_then(|instance| instance.properties.get(&rbx_dom_weak::ustr(alias)).cloned())
			{
				let converted = channel.alias_variant(&value, &old).with_context(|| format!("playback: {}.{alias}", document.path_of(channel.referent)))?;
				let converted = document.local_content(converted);
				undo.set(document, channel.referent, alias, converted);
			}
		}
		// and every instance under the parent it has by then (a post effect in the Lighting).
		// Apply non-null reparents in forward order (preserving arrival order under new parents)
		// and detaches (parent = none) in reverse order so bulk removal from a large container
		// pops from the back in O(N) rather than shifting its child Vec in O(N^2).
		let mut detaches: Vec<Ref> = Vec::new();
		for (referent, events) in &self.parents {
			let pos = events.partition_point(|(at, _)| *at <= time + 1e-6);
			if pos > 0 {
				let target = events[pos - 1].1;
				if target.is_some() {
					undo.reparent(document, *referent, target);
				} else {
					detaches.push(*referent);
				}
			}
		}
		for referent in detaches.into_iter().rev() {
			undo.reparent(document, referent, Ref::none());
		}
		// every instance reference as its sets leave it (a beam's attachments)
		for (referent, property, events) in &self.refs {
			let pos = events.partition_point(|(at, _)| *at <= time + 1e-6);
			if pos > 0 {
				undo.set(document, *referent, property, Variant::Ref(events[pos - 1].1));
			}
		}
		for (referent, track) in self.ordered_attachments(document) {
			if let Some(local) = self.attachment_local(document, referent, track) {
				undo.set(document, referent, "CFrame", local);
			}
		}
		// forced switches over whatever switched, set or tweened Enabled
		for (referent, switches) in &self.forced {
			let pos = switches.partition_point(|(at, _)| *at <= time + 1e-6);
			if pos > 0 {
				undo.set(document, *referent, "Enabled", Variant::Bool(switches[pos - 1].1));
			}
		}
		Ok(())
	}

	/// Has its moving parts' keys be those of `first`, the keys of another playback resolved from the same recording against a
	/// copy of the same document (taken from this one when there are none): each of a clip's seven threads held 6.6 MB of equal
	/// keys. A track whose keys differ keeps its own.
	#[doc(hidden)]
	pub fn share_keys(&mut self, first: &mut Vec<std::sync::Arc<Vec<Key<Affine3A>>>>) {
		if first.is_empty() {
			first.extend(self.tracks.iter().map(|track| track.keys.clone()));
			return;
		}
		for (track, keys) in self.tracks.iter_mut().zip(first) {
			if track.keys == *keys {
				track.keys = keys.clone();
			}
		}
	}

	/// Every instance whose state it changes at some moment: the moving targets (what hangs under
	/// them moves with them), every property's instance, every instance parented elsewhere and each
	/// of its new parents, every forced switch's instance, every instance whose references it sets
	/// and each part it connects to a joint.
	/// What it leaves alone is as in the file at every moment (video.rs: a root none of these is at,
	/// under or above is extracted once).
	pub fn touched(&self) -> Vec<Ref> {
		let mut touched: Vec<Ref> = self.tracks.iter().map(|track| track.referent).collect();
		touched.extend(self.channels.iter().map(|channel| channel.referent));
		for (referent, events) in &self.parents {
			touched.push(*referent);
			touched.extend(events.iter().map(|(_, parent)| *parent).filter(|parent| parent.is_some()));
		}
		touched.extend(self.forced.keys().copied());
		let mut endpoints = std::collections::HashSet::new();
		for (referent, property, events) in &self.refs {
			touched.push(*referent);
			// A joint can first reach an otherwise self-contained folder later in the clip.
			// Let RootReuse separate its target from independent siblings before the first frame.
			if matches!(*property, "Part0" | "Part1") {
				// Repeated assignments in a growing recording leave the reuse plan unchanged.
				touched.extend(events.iter().map(|&(_, part)| part).filter(|part| part.is_some() && endpoints.insert(*part)));
			}
		}
		touched
	}

	/// The channel of one property of one instance, if anything changes it.
	fn channel(&self, referent: Ref, property: &str) -> Option<&Channel> {
		self.channel_by_key.get(&(referent, property)).map(|&index| &self.channels[index])
	}

	/// What the playback last set or tweened a property to by `time` (events of the frame at `time` included); `None`
	/// before its first change, or when the playback never changes it.
	pub fn changed_value(&self, referent: Ref, property: &str, time: f32) -> Option<serde_json::Value> {
		self.channel(referent, property)?.at(time)
	}

	/// Every value the playback sets a property to, with its time, oldest first (a tween's pieces left out).
	pub fn change_times(&self, referent: Ref, property: &str) -> Vec<(f32, serde_json::Value)> {
		let states = self.channel(referent, property).map(|channel| channel.states.as_slice()).unwrap_or_default();
		states
			.iter()
			.filter_map(|(time, state)| match state {
				ChannelState::Value { json: Some(value), .. } => Some((*time, value.clone())),
				_ => None,
			})
			.collect()
	}

	/// What a property is at the playback's frames: each value it changes to, with the frame's time, oldest first. A
	/// keyframe tween's are its own values at its keys' frames (their times are rounded to 10 microseconds in a recording)
	/// and between them where each frame stands. They end with the frames listed, the last of which every moment from then
	/// on shows ([`Resolved::frame_time`]); without any, a moment shows itself, and 60ths of a second stand for the frames
	/// as far as [`Resolved::unlisted_end`].
	pub(super) fn steps(&self, referent: Ref, property: &str) -> Vec<(f32, serde_json::Value)> {
		let Some(channel) = self.channel(referent, property) else {
			return Vec::new();
		};
		if channel.keyframes.is_empty() && !channel.states.iter().any(|(_, state)| matches!(state, ChannelState::Tween { .. })) {
			return self.change_times(referent, property);
		}
		let unlisted = self.unlisted_end().into_iter().flat_map(|drawn| {
			let end = channel.sorted_keyframes.iter().filter_map(|(_, keys)| keys.last()).map(|key| key.0).reduce(f32::max).unwrap_or(0.0);
			(1..).map(|index| index as f32 / FRAME_RATE).take_while(move |&frame| frame <= end + 1.0 / FRAME_RATE && frame <= drawn)
		});
		let mut steps: Vec<(f32, serde_json::Value)> = Vec::new();
		for frame in self.grid.iter().copied().filter(|&frame| frame >= 0.0).chain(unlisted) {
			if let Some(value) = channel.at(frame)
				&& steps.last().is_none_or(|(_, before)| *before != value)
			{
				steps.push((frame, value));
			}
		}
		steps
	}

	/// How far the 60ths of a second go that stand for the frames of a recording that lists none up to the moment drawn: to
	/// the end of the minute after it. `None` when it lists any.
	fn unlisted_end(&self) -> Option<f32> {
		self.grid.is_empty().then(|| ((self.time / MINUTE).floor() + 2.0) * MINUTE)
	}

	/// The playback's frames, as far as it lists them ([`grid_end`]).
	#[doc(hidden)]
	pub fn frames_to_come(&self) -> &[f32] {
		&self.grid
	}

	/// What the file has a reference of an instance's name, and what the playback sets it to (time, instance: none for
	/// null), oldest first; `None` when it never sets it.
	pub(super) fn reference_steps(&self, referent: Ref, property: &str) -> Option<(Ref, &[(f32, Ref)])> {
		let &index = self.ref_by_key.get(&(referent, property))?;
		Some((self.named[index], &self.refs[index].2))
	}

	/// Every instance the playback parents elsewhere: where the file has it, and where it is put (none: out of the world),
	/// oldest first.
	pub(super) fn parent_steps(&self) -> impl Iterator<Item = (Ref, Ref, &[(f32, Ref)])> {
		self.parents.iter().zip(&self.homes).map(|((referent, changes), home)| (*referent, *home, changes.as_slice()))
	}

	/// What Roblox's own GUI is read from over the recording, made once for a local player and its stats (and for as far as
	/// [`Resolved::unlisted_end`] goes).
	pub(super) fn chrome_track(&self, places: ChromePlaces, make: impl FnOnce() -> super::chrome::Track) -> std::sync::Arc<super::chrome::Track> {
		let mut kept = self.chrome.lock();
		match kept.as_ref() {
			Some((of, end, track)) if *of == places && *end == self.unlisted_end() => track.clone(),
			_ => {
				let track = std::sync::Arc::new(make());
				*kept = Some((places, self.unlisted_end(), track.clone()));
				track
			}
		}
	}

	/// The value a property the playback changes holds in the file (or its class's default, when the file has none).
	pub fn file_value(&self, referent: Ref, property: &str) -> Option<serde_json::Value> {
		self.channel(referent, property)?.initial.clone()
	}

	/// Whether all it changes over time is the Lighting itself, the Terrain's Clouds, and Skies, Atmospheres and post effects, and all
	/// it moves is such ones and Folders of them: these draw nothing in the world, so what is drawn stays as in the file, and each
	/// moment needs only its Lighting read again (video.rs). Anything else in the Lighting counts as drawn. A joint there can pose a part of
	/// the world (scene::bones), a part comes into the world with a `parent`, and an instance of the Lighting can be selected
	/// ([`Document::select`]). What is in a GUI, or comes into one or out of it, is that GUI's content ([`in_gui`]).
	pub fn changes_only_lighting(&self, document: &Document) -> bool {
		let clouds = document.clouds();
		let known = std::cell::RefCell::default();
		let in_gui = |referent: Ref| in_gui(document, referent, &mut known.borrow_mut());
		let lit = |referent: Ref| {
			let effect = || document.dom.get_by_ref(referent).is_some_and(|instance| environment_class(instance.class.as_str())) && !in_gui(referent);
			Some(referent) == document.lighting || Some(referent) == clouds || effect()
		};
		let moves_only_lit = || {
			let mut met = std::collections::HashSet::new();
			let mut stack: Vec<Ref> = self.parents.iter().map(|(referent, _)| *referent).collect();
			while let Some(referent) = stack.pop() {
				if met.insert(referent)
					&& let Some(instance) = document.dom.get_by_ref(referent)
				{
					if instance.class != "Folder" && !lit(referent) {
						return false;
					}
					stack.extend(instance.children());
				}
			}
			!self.parents.iter().any(|(moved, parents)| in_gui(*moved) || parents.iter().any(|&(_, parent)| in_gui(parent)))
		};
		self.tracks.is_empty() && self.channels.iter().all(|channel| lit(channel.referent)) && self.refs.iter().all(|(referent, ..)| lit(*referent)) && moves_only_lit()
	}

	/// Fills the extracted scene's history: each trail's points and each emitter's particles (when
	/// and where it emitted them). `document` is the model at the moment drawn (after `apply_state`),
	/// the scene extracted from it.
	pub fn apply_history(&self, document: &Document, scene: &mut Scene) {
		let _ = self.apply_history_timed(document, scene);
	}

	/// Says which values of the playback's it left out ([`moved_property`]).
	#[doc(hidden)]
	pub fn warn_of_unread(&self, scene: &mut Scene) {
		scene.warnings.extend_from_slice(self.unread.lines());
	}

	/// The shares of its opacity a ForceField shows at `time` when it was shown after the playback's start (parented
	/// into the world, or set Visible, whichever came last), `None` for anything else: its shield's, and its rings' and
	/// stars'. Recordings live-1 and live2-1 of 2026-12-24 (studio-automation, Studio 0.751 at its normal pace): 26
	/// pictures of one 7 to 136 frames after it was shown, beside one there all along, every picture's age from its own
	/// frames. A new one, one taken out and put back and one set Visible again come in alike. The shield's root of light,
	/// which its opacity adds to, is smoothstep((t + 0.08) / 1.88) of the other's within 0.015 root mean square. The
	/// rings come in on their own, with next to nothing for 0.4 s and all of it by 0.95 s: their root of light
	/// is smoothstep((t - 0.39) / 0.56) of the other's within 0.03. The stars rise out of the rings from then on, and
	/// r-object lets them in with the rings.
	fn forcefield_onset(&self, document: &Document, referent: Ref, time: f32) -> Option<(f32, f32)> {
		let smoothstep = |x: f32| {
			let x = x.clamp(0.0, 1.0);
			x * x * (3.0 - 2.0 * x)
		};
		if document.dom.get_by_ref(referent).is_none_or(|instance| instance.class != "ForceField") {
			return None;
		}
		let start = -self.playback.prewarm;
		// the start of its present run in the world and of its present run of Visible
		let mut since = f32::NEG_INFINITY;
		for (_, spans) in world_spans(document, &self.parents, start, std::iter::once(referent)) {
			for pair in spans.windows(2) {
				if !pair[0].1 && pair[1].1 && pair[1].0 <= time + 1e-6 {
					since = since.max(pair[1].0);
				}
			}
		}
		if let Some(channel) = self.channel(referent, "Visible") {
			let visible = |t: f32| channel.at(t).or_else(|| channel.initial.clone()).and_then(|value| value.as_bool()).unwrap_or(true);
			for &(at, _) in &channel.events {
				if at <= time + 1e-6 && at > start && !visible(at - 1e-4) && visible(at) {
					since = since.max(at);
				}
			}
		}
		if since <= start {
			return None;
		}
		let age = time - since;
		Some((smoothstep((age + 0.08) / 1.88), smoothstep((age - 0.39) / 0.56)))
	}

	/// Where an emitter's particles start over time: the pose at `t` of the track that moves it times the pose's inverse at
	/// the moment drawn times the frame it emits from then (`parent_now`), with every history form ([`history_fast`]);
	/// that frame where nothing moves it.
	fn emitter_anchor(&self, track: Option<usize>, parent_now: Affine3A, time: f32) -> TrailAnchor {
		match track {
			None => TrailAnchor::Static { cframe: parent_now },
			Some(index) => TrailAnchor::Dynamic { track: index, inv: self.tracks[index].pose(time).inverse(), cframe: parent_now },
		}
	}

	/// Exact anchor for one Trail attachment at `time`: when the attachment rides a moving track
	/// without an overriding `CFrame` property channel, computes its time-invariant local transform
	/// relative to `tracks[index].pose(t)` directly from `document` (and `movers.part_in_track` for
	/// parts inside moving models) so [`TrailScan`] matches exact bits and hits the cache every frame.
	fn trail_anchor(&self, document: &Document, attachment: Ref, cframe: Affine3A, track: Option<usize>, time: f32) -> TrailAnchor {
		let Some(index) = track else {
			return TrailAnchor::Static { cframe };
		};
		let track_ref = self.tracks[index].referent;
		if self.channel(track_ref, "CFrame").is_none() {
			let mut cur = attachment;
			let mut local = Affine3A::IDENTITY;
			while let Some(instance) = document.dom.get_by_ref(cur) {
				if cur == track_ref {
					// Only `BasePart` and `Attachment` tracks share `tracks[index].pose(t)` as the
					// parent frame (`beams::world_cframe`); a `Model` track moves its `WorldPivotData`,
					// which frames its attachments only without a `PrimaryPart` (`beams::model_pivot`).
					if props::is_a(instance, "BasePart") || props::is_a(instance, "Attachment") {
						return TrailAnchor::Tracked { track: index, local };
					}
					break;
				}
				if props::is_a(instance, "Attachment") {
					local = props::cframe(instance, "CFrame").unwrap_or(Affine3A::IDENTITY) * local;
					cur = instance.parent();
					continue;
				}
				if props::is_a(instance, "BasePart") {
					if self.channel(cur, "CFrame").is_none()
						&& let Some(movers) = self.movers.get()
						&& let Some(&(part_track, part_offset)) = movers.part_in_track.get(&cur)
						&& part_track == index
					{
						return TrailAnchor::Tracked { track: index, local: part_offset * local };
					}
					break;
				}
				break;
			}
		}
		TrailAnchor::Dynamic { track: index, inv: self.tracks[index].pose(time).inverse(), cframe }
	}

	/// When each Highlight that the playback parents or names an Adornee for had the last of either by the moment drawn
	/// ([`Document::attached`]). One set to what it is already changes nothing.
	fn attached(&self, document: &Document) -> std::collections::HashMap<Ref, f32> {
		let mut attached = std::collections::HashMap::new();
		let mut changed = |highlight: Ref, file: Ref, changes: &[(f32, Ref)]| {
			if document.dom.get_by_ref(highlight).is_none_or(|instance| instance.class != "Highlight") {
				return;
			}
			let mut held = file;
			for &(at, to) in changes.iter().take_while(|(at, _)| *at <= self.time + 1e-6) {
				if to != held {
					let last = attached.entry(highlight).or_insert(at);
					*last = at.max(*last);
					held = to;
				}
			}
		};
		for ((highlight, changes), &home) in self.parents.iter().zip(&self.homes) {
			changed(*highlight, home, changes);
		}
		for ((highlight, _, changes), &named) in self.refs.iter().zip(&self.named).filter(|((_, name, _), _)| *name == "Adornee") {
			changed(*highlight, named, changes);
		}
		attached
	}

	/// The applied document holds today's parents. Before a first move use the file's parent,
	/// including when the emitter itself moved between attachments.
	fn birth_parent(&self, document: &Document, referent: Ref, time: f32) -> Ref {
		if let Some(&index) = self.parent_by_ref.get(&referent) {
			let changes = &self.parents[index].1;
			let end = changes.partition_point(|(at, _)| *at <= time + 1e-6);
			return changes[..end].last().map_or(self.homes[index], |&(_, parent)| parent);
		}
		document.dom.get_by_ref(referent).map_or(Ref::none(), |instance| instance.parent())
	}

	/// Two individually legal parent writes can close a loop. Check the final
	/// links together before applying them, without walking unrelated subtrees.
	fn check_parents(&self, document: &Document, children: impl Iterator<Item = Ref>) -> Result<()> {
		// Once a walk reaches a root, a later walk can stop as soon as it joins it.
		let mut visited = std::collections::HashMap::new();
		for (walk, mut current) in children.enumerate() {
			while current.is_some() {
				if let Some(previous) = visited.insert(current, walk) {
					if previous == walk {
						bail!("playback: cyclic parent assignment at {}", self.time);
					}
					break;
				}
				current = self.birth_parent(document, current, self.time);
			}
		}
		Ok(())
	}

	/// What the emitter `referent` is on at `time`: its parent then, or the torso a ForceField is about (its `mount`,
	/// which isn't its parent).
	fn birth_mount(&self, document: &Document, referent: Ref, mount: Option<Ref>, time: f32) -> Ref {
		match mount {
			Some(torso) if document.dom.get_by_ref(referent).is_some_and(|instance| instance.parent() != torso) => torso,
			_ => self.birth_parent(document, referent, time),
		}
	}

	fn changing_mount(&self, at: Ref) -> bool {
		self.parent_by_ref.contains_key(&at) || self.ref_by_key.contains_key(&(at, "PrimaryPart"))
	}

	/// Use the file's mover assignment. The drawn parent may have changed.
	fn birth_track(&self, at: Ref) -> Option<usize> {
		self.track_by_ref.get(&at).copied()
			.or_else(|| self.moving_base.get(&at).copied().flatten())
			.or_else(|| self.movers.get()?.at_rest.get(&at).copied().flatten())
	}

	fn birth_primary(&self, document: &Document, model: Ref, time: f32) -> Option<Ref> {
		let primary = match self.reference_steps(model, "PrimaryPart") {
			Some((initial, changes)) => {
				let end = changes.partition_point(|(at, _)| *at <= time + 1e-6);
				changes[..end].last().map_or(initial, |&(_, part)| part)
			}
			None => props::reference(document.dom.get_by_ref(model)?, "PrimaryPart")?,
		};
		super::beams::primary_part(document, primary).map(|_| primary)
	}

	/// A property value takes precedence over Motion. Before the first set, use
	/// the file value, never a later override in the posed document.
	fn birth_pose(&self, document: &Document, at: Ref, property: &str, time: f32) -> Option<Affine3A> {
		let instance = document.dom.get_by_ref(at)?;
		let channel = self.channel(at, property);
		let frame = |value| match value {
			Variant::CFrame(frame) | Variant::OptionalCFrame(Some(frame)) => Some(props::to_affine(&frame)),
			_ => None,
		};
		if let Some(channel) = channel
			&& let Some(value) = live::channel_value(document, channel, time, props::get(instance, property)).ok()?
		{
			return frame(value);
		}
		if property == "CFrame" {
			if let Some(&index) = self.track_by_ref.get(&at) {
				return Some(self.tracks[index].pose(time));
			}
			if let Some(&(index, local)) = self.movers.get().and_then(|movers| movers.part_in_track.get(&at)) {
				return Some(self.tracks[index].pose(time) * local);
			}
		}
		let initial = match channel {
			Some(channel) => frame(channel.primary_variant(channel.initial.as_ref()?, None).ok()?)?,
			None => props::cframe(instance, property)?,
		};
		if property == "WorldPivotData" && let Some(index) = self.birth_track(at) {
			let track = &self.tracks[index];
			return Some(if track.referent == at {
				track.pose(time)
			} else {
				track.delta(time) * *self.movers.get()?.model_rest.get(&at)?
			});
		}
		Some(initial)
	}

	/// Visit the union of possible children once per implicit pivot. Include
	/// moved-out parts too. The union can contain cycles even in a valid clip.
	fn birth_box(&self, document: &Document, model: Ref) -> BirthBox {
		let children = self.birth_children.get_or_init(|| {
			let mut children = std::collections::HashMap::<Ref, std::collections::BTreeSet<usize>>::new();
			for (index, ((_, changes), &home)) in self.parents.iter().zip(&self.homes).enumerate() {
				visited(changes.len());
				for parent in std::iter::once(home).chain(changes.iter().map(|&(_, parent)| parent)) {
					children.entry(parent).or_default().insert(index);
				}
			}
			children
		});
		let mut bounds = BirthBox { fixed: Vec::new(), still: None, parts: Vec::new() };
		let mut seen = std::collections::HashSet::new();
		let mut stack = vec![(model, false)];
		while let Some((at, moved)) = stack.pop() {
			if !seen.insert(at) {
				continue;
			}
			let Some(instance) = document.dom.get_by_ref(at) else { continue };
			let moved = moved || (at != model && self.parent_by_ref.contains_key(&at));
			// (popped in the tree's order, parts that were moved in after its own children)
			let own = stack.len();
			stack.extend(instance.children().iter().map(|&child| (child, moved)));
			if let Some(extra) = children.get(&at) {
				stack.extend(extra.iter().map(|&index| (self.parents[index].0, true)));
			}
			stack[own..].reverse();
			if !props::is_a(instance, "BasePart") {
				continue;
			}
			let order = seen.len();
			if moved || self.birth_track(at).is_some() || self.channel(at, "CFrame").is_some() || self.channel(at, "Size").is_some() {
				bounds.parts.push((at, moved, order));
			} else if let Some(frame) = props::cframe(instance, "CFrame") {
				bounds.fixed.push(super::beams::TreePart { order, frame, size: props::vec3(instance, "Size", Vec3::new(4.0, 1.0, 2.0)) });
			}
		}
		bounds.still = super::beams::PartsBox::of(&bounds.fixed);
		bounds
	}

	fn birth_bounds(&self, document: &Document, model: Ref) -> std::sync::Arc<BirthBox> {
		self.birth_boxes.lock().entry(model).or_insert_with(|| std::sync::Arc::new(self.birth_box(document, model))).clone()
	}

	fn birth_box_pivot(&self, document: &Document, model: Ref, time: f32) -> Affine3A {
		let cached = self.birth_bounds(document, model);
		let mut varying = Vec::with_capacity(cached.parts.len());
		for &(part, moved, order) in &cached.parts {
			if moved {
				let parents = std::iter::successors(Some(part), |&at| {
					let parent = self.birth_parent(document, at, time);
					parent.is_some().then_some(parent)
				});
				if !parents.take(4096).any(|at| at == model) {
					continue;
				}
			}
			let Some(frame) = self.birth_pose(document, part, "CFrame", time) else { continue };
			let default = Vec3::new(4.0, 1.0, 2.0);
			let size = match self.channel(part, "Size") {
				Some(channel) => channel.part_size_at(time).unwrap_or(default),
				None => document.dom.get_by_ref(part).map_or(default, |instance| props::vec3(instance, "Size", default)),
			};
			varying.push(super::beams::TreePart { order, frame, size });
		}
		let bounds = cached.still.map(|still| still.with(&cached.fixed, &varying)).or_else(|| super::beams::PartsBox::of(&varying));
		bounds.map_or(Affine3A::IDENTITY, |bounds| bounds.pivot())
	}

	/// Follow the spatial ancestry of what an emitter is on at `time` ([`Resolved::birth_mount`]), or of a trail's
	/// attachment, through non-spatial containers as beams::parent_frame does. Bound the walk even for a cyclic parent
	/// assignment at a frame the caller skipped.
	fn birth_chain<'a>(&'a self, document: &'a Document, mount: Ref, time: f32) -> impl Iterator<Item = Ref> + 'a {
		std::iter::successors(Some(mount), move |&current| {
			let instance = document.dom.get_by_ref(current)?;
			if props::is_a(instance, "BasePart") || props::is_a(instance, "WorldRoot") {
				return None;
			}
			if props::is_a(instance, "Model") {
				return self.birth_primary(document, current, time);
			}
			let next = self.birth_parent(document, current, time);
			next.is_some().then_some(next)
		}).take(4096)
	}

	/// A property channel overrides Motion only once it has a value. A part's CFrame is
	/// absolute, an attachment's is local, and an attachment's Motion is already in world space.
	fn birth_frame(&self, document: &Document, mount: Ref, time: f32) -> Option<Affine3A> {
		// Match beams::parent_frame: settle each parent's world pose before applying its
		// child. Combining a small tip with a large local offset first can erase the tip.
		let mut inner = [None, None];
		let mut above = Vec::new();
		let mut chain = self.birth_chain(document, mount, time).peekable();
		let base = loop {
			let current = chain.next()?;
			let instance = document.dom.get_by_ref(current)?;
			if instance.class == "Terrain" || props::is_a(instance, "WorldRoot") {
				break Affine3A::IDENTITY;
			}
			let local = if props::is_a(instance, "Model") {
				let Some(&primary) = chain.peek() else {
					break self.birth_pose(document, current, "WorldPivotData", time)
						.unwrap_or_else(|| self.birth_box_pivot(document, current, time));
				};
				self.birth_pose(document, primary, "PivotOffset", time).unwrap_or(Affine3A::IDENTITY)
			} else if props::is_a(instance, "Attachment") || props::is_a(instance, "BasePart") {
				let frame = self.birth_pose(document, current, "CFrame", time).unwrap_or(Affine3A::IDENTITY);
				if props::is_a(instance, "BasePart") || (self.track_by_ref.contains_key(&current) && self.changed_value(current, "CFrame", time).is_none()) {
					break frame;
				}
				frame
			} else {
				if self.birth_parent(document, current, time).is_none() {
					break Affine3A::IDENTITY;
				}
				continue;
			};
			if let Some(slot) = inner.iter_mut().find(|slot| slot.is_none()) {
				*slot = Some(local);
			} else {
				above.push(local);
			}
		};
		Some(above.into_iter().rev().chain(inner.into_iter().rev().flatten()).fold(base, |world, local| world * local))
	}

	/// Where an emitter emits from at the moment drawn ([`EmitterPlace`]); None where its part has no frame.
	fn emitter_place(&self, document: &Document, emitter: &super::particles::ParticleEmitter, referent: Ref) -> Option<EmitterPlace> {
		// a legacy effect's system follows its mount (an Explosion's stays where it went off)
		let parent = emitter.mount.unwrap_or_else(|| document.dom.get_by_ref(referent).map(|instance| instance.parent()).unwrap_or_else(Ref::none));
		// an emitter outside a part or an attachment stays at the world's origin whatever moves
		// (vfx-model-emitter)
		let orphan = emitter.mount.is_none() && document.dom.get_by_ref(parent).is_none_or(|instance| !props::is_a(instance, "BasePart") && !props::is_a(instance, "Attachment"));
		let fixed = emitter.mount.is_some_and(|mount| mount.is_none()) || orphan;
		let (parent_now, offset) = if fixed {
			(emitter.cframe, None)
		} else {
			let frame = rest_cframe(document, parent)?;
			// a legacy effect's system keeps its own frame on the mount (its offset along the effect's up
			// axis, the turn a system emitting outwards takes): scene::legacy made it from the same rest
			if emitter.mount.is_some() { (emitter.cframe, Some(frame.inverse() * emitter.cframe)) } else { (frame, None) }
		};
		let track = if fixed { None } else { self.track_of(document, parent) };
		let mut historical = !fixed
			&& (self.parent_by_ref.contains_key(&referent)
				|| self.birth_chain(document, parent, self.time).any(|at| {
					self.channel(at, "CFrame").is_some() || self.changing_mount(at)
						|| self.channel(at, "WorldPivotData").is_some()
						|| document.dom.get_by_ref(at).is_some_and(|instance| {
							// A moving folder carries parts below it, but supplies no
							// frame to an attachment between it and a part above it.
							if instance.class == "Folder" && self.track_by_ref.contains_key(&at) {
								return true;
							}
							props::is_a(instance, "Model") && !props::is_a(instance, "WorldRoot")
								&& match self.birth_primary(document, at, self.time) {
									Some(part) => self.birth_track(part).is_some() || track.is_some() || self.channel(part, "PivotOffset").is_some(),
									None => self.movers.get().is_some_and(|movers| movers.model_rest.contains_key(&at))
										|| (props::cframe(instance, "WorldPivotData").is_none()
											&& (!self.parents.is_empty() || !self.tracks.is_empty() || !self.channels.is_empty())),
								}
						})
				}));
		// Inverting today's pose loses small birth coordinates when a moving part parks
		// far away. Use the track directly, or its one fixed attachment offset. Longer
		// chains need birth_frame to compose their offsets in parent order.
		let target = track.filter(|_| !historical && emitter.mount.is_none()).map(|index| self.tracks[index].referent);
		let anchor = match target {
			Some(id) if parent == id || (emitter.attachment && document.dom.get_by_ref(parent)?.parent() == id) => {
				self.trail_anchor(document, parent, parent_now, track, self.time)
			}
			_ => {
				if emitter.attachment && let Some(instance) = target.and_then(|id| document.dom.get_by_ref(id)) {
					historical = props::is_a(instance, "BasePart") || props::is_a(instance, "Attachment");
				}
				self.emitter_anchor(track, parent_now, self.time)
			}
		};
		Some(EmitterPlace { parent, parent_now, track, anchor, historical, offset, fixed })
	}

	/// Which channel has the size of the part an emitter emits over, where the playback changes it (a legacy effect has its own size).
	fn emitter_sizes(&self, emitter: &super::particles::ParticleEmitter, parent: Ref) -> Option<usize> {
		if emitter.mount.is_none() { self.channel_by_key.get(&(parent, "Size")).copied() } else { None }
	}

	/// Works out the [`Self::shares`] of the frames since the last moment: in the step to a frame the streams that run in it take part,
	/// those switched on and in the viewer's view at the frame before.
	fn share_streams(&self, document: &Document, emitters: &[super::particles::ParticleEmitter], streams: StreamShare) {
		let mut shares = self.shares.write();
		let first = shares.len();
		if first >= self.frames.len() {
			return;
		}
		// (no step leads to the first frame of all)
		if first == 0 {
			shares.push((f64::INFINITY, Vec3::ZERO));
		}
		let before = &self.frames[first.saturating_sub(1)..self.frames.len() - 1];
		// what each stream would hold and where it is, and which run at each of those frames
		let mut streaming: Vec<(f64, Ref, EmitterPlace)> = Vec::new();
		let mut running: Vec<Vec<usize>> = vec![Vec::new(); before.len()];
		let empty_timeline = Timeline::default();
		for emitter in emitters {
			let stock = emitter.stream_stock();
			let Some(referent) = emitter.referent.filter(|_| stock > 0.0) else { continue };
			let Some(place) = self.emitter_place(document, emitter, referent) else { continue };
			let base = self.timelines.get(&referent).unwrap_or(&empty_timeline);
			let sizes = self.emitter_sizes(emitter, place.parent).map(|index| &self.channels[index]);
			let watched = self.watched_timeline(document, referent, base, emitter, place.frames(document, referent), sizes);
			let timeline = watched.as_deref().unwrap_or(base);
			for (running, &frame) in running.iter_mut().zip(before) {
				if timeline.enabled_at(frame) && timeline.runs(frame) {
					running.push(streaming.len());
				}
			}
			streaming.push((stock, referent, place));
		}
		let viewer = &self.playback.viewer;
		shares.extend(running.iter().zip(before).map(|(running, &frame)| {
			let held = || running.iter().map(|&index| &streaming[index]);
			if held().map(|stream| stream.0).sum::<f64>() <= streams.room {
				return (f64::INFINITY, Vec3::ZERO);
			}
			let key = viewer.partition_point(|key| key.at <= frame + 1e-4).saturating_sub(1);
			let eye = viewer.get(key).map(|key| Vec3::from_slice(&key.cframe[..3]));
			// (without a viewer none is farther than another)
			let held: Vec<(f64, f32)> = held().map(|(stock, referent, place)| {
				(*stock, eye.map_or(0.0, |eye| eye.distance(place.frames(document, *referent).sample(self, frame).translation.into())))
			}).collect();
			(streams.at_camera(&held), eye.unwrap_or_default())
		}));
	}

	/// One emitter's particles at the moment drawn ([`Resolved::apply_history_timed`]), and the substeps its Rate's
	/// scan took. A live scene's emitter with the fast forms keeps its own scan and view and what this worked out
	/// (`kept`: [`live_emitters::Kept`]); otherwise the resolution's maps hold them.
	fn emitter_history(&self, document: &Document, emitter: &mut super::particles::ParticleEmitter, mut kept: Option<&mut live_emitters::Kept>) -> u64 {
		let time = self.time;
		let empty_timeline = Timeline::default();
		let Some(referent) = emitter.referent else {
			return 0;
		};
		// (only legacy effects' systems have a mount)
		if emitter.mount.is_some()
			&& let Some((shield, rings)) = self.forcefield_onset(document, referent, time)
		{
			let shown = if super::legacy::is_shield_disc(&emitter.path) { shield } else { rings };
			for key in &mut emitter.transparency {
				key.1 = 1.0 - shown * (1.0 - key.1);
				key.2 *= shown;
			}
		}
		let base_timeline = self.timelines.get(&referent).unwrap_or(&empty_timeline);
		let Some(EmitterPlace { parent, parent_now, track, anchor, historical, offset, fixed }) = self.emitter_place(document, emitter, referent) else {
			return 0;
		};
		let mount = EmitterFrames { anchor: &anchor, source: historical.then_some((document, referent)), mount: offset.map(|offset| (parent, offset)) };
		let frame_at = |t: f32| mount.sample(self, t);
		// LockedToPart particles stay behind once physics moves the part (Motion::physics_from)
		let physics = track.and_then(|index| self.tracks[index].physics_from).filter(|&from| emitter.locked_to_part && time > from);
		let follow_of = |born: f32| physics.map(|from| frame_at(born.max(from)));
		// a part emitter spawns over the part's size at the time (an attack run: a burst at 0 from
		// parts tweened from 0.001 to 20 studs leaves from their centre); a legacy effect's own size
		let size_index = self.emitter_sizes(emitter, parent);
		let size_channel = size_index.map(|index| &self.channels[index]);
		let size_at = |t: f32| -> Vec3 { mount.size_at(self, emitter, size_channel, t) };
		let pushed = |t: f32| self.pushed(track, t);
		let velocity_at = |t: f32| if pushed(t) { (Vec3::from(frame_at(t + 1.0 / 120.0).translation) - Vec3::from(frame_at(t - 1.0 / 120.0).translation)) * 60.0 } else { Vec3::ZERO };
		// out of the viewer's view it emits nothing, and what it has goes on ageing
		// In a live slot the view owns the previous mask. Elsewhere the scan carries it.
		let had_view = kept.as_ref().is_some_and(|slot| slot.view.is_some());
		let watched_tl = match kept.as_deref_mut() {
			Some(kept) if !self.playback.viewer.is_empty() => {
				let live = self.live.as_deref().expect("a kept emitter is a live scene's");
				let version = live.version(referent);
				let key = live::view_key(mount);
				// (one that left the scene and came back goes on from the scan it left: [`live_emitters::LiveEmitters::align`])
				let view = kept.view.get_or_insert_with(|| live.views.lock().remove(&(referent, system_key(emitter))).unwrap_or_else(live::ViewScan::new));
				let (timeline, revised) = view.advance(self, live, document, || base_timeline, emitter, mount, size_channel, Some(key), version);
				if revised {
					kept.rate = None;
					self.scans.lock().remove(&(referent, system_key(emitter)));
				}
				Some(timeline.clone())
			}
			_ => self.watched_timeline(document, referent, base_timeline, emitter, mount, size_channel),
		};
		let timeline = watched_tl.as_deref().unwrap_or(base_timeline);
		let start = -self.playback.prewarm;
		let now = timeline.particle_time(start, time);
		let spawn_now = timeline.spawn_time(start, time);
		let aged = timeline.particle_time(start, timeline.known_to(time).max(start));
		let cleared = timeline.last_clear(time).unwrap_or(f32::NEG_INFINITY);
		let longest = self.longest_born(emitter, referent);
		// a burst that has not come yet, or that a Clear took
		let out = |at: f32| at > time + 1e-6 || at < cleared;
		let mut bursts_out = BurstsOut::default();
		visited(timeline.emits.len());
		let made: Vec<u64> = timeline.emits.iter().map(|burst| if out(burst.at) { 0 } else { bursts_out.make(burst, timeline.particle_time(start, burst.at), emitter.emit_count) }).collect();
		// (a burst as old as any particle gets has none out: it only takes its room under the cap on births)
		let over = |burst: &Burst| now - timeline.particle_time(start, burst.at) > LONGEST_LIFE;
		let gone: usize = timeline.emits.iter().zip(&made).filter(|(burst, _)| over(burst)).map(|(_, made)| *made as usize).sum();
		let in_bursts = made.iter().sum::<u64>() as usize - gone;
		let mut births = Vec::with_capacity(in_bursts);
		// (each birth's frame, and for Dynamic anchors its cached track poses [t, t+1/120, t-1/120], for a kept emitter)
		let mut birth_frames: Vec<f32> = Vec::new();
		let mut birth_poses: Vec<[Affine3A; 3]> = Vec::new();
		let keeping = kept.is_some();
		let keeping_dynamic = keeping && !historical && matches!(anchor, TrailAnchor::Dynamic { .. });
		if keeping {
			birth_frames.reserve_exact(in_bursts);
		}
		if keeping_dynamic {
			birth_poses.reserve_exact(in_bursts);
		}
		let sample_birth = |at: f32| -> (Affine3A, Vec3, Option<[Affine3A; 3]>) {
			if keeping_dynamic && let TrailAnchor::Dynamic { track, inv, cframe } = anchor {
				let p0 = self.tracks[track].pose(at);
				let p1 = self.tracks[track].pose(at + 1.0 / 120.0);
				let p2 = self.tracks[track].pose(at - 1.0 / 120.0);
				let cf = (p0 * inv) * cframe;
				let vel = if pushed(at) { (Vec3::from(((p1 * inv) * cframe).translation) - Vec3::from(((p2 * inv) * cframe).translation)) * 60.0 } else { Vec3::ZERO };
				(cf, vel, Some([p0, p1, p2]))
			} else {
				(frame_at(at), velocity_at(at), None)
			}
		};
		let takes = self.takes_velocity(emitter, referent);
		// each particle's place among the emitter's spawns: the burst particles before a burst, and (once
		// Rate's scan has passed it) the Rate spawns before it
		let per_burst = emitter.emit_count.unwrap_or(1) as u64;
		let mut bursts_before = Vec::with_capacity(timeline.emits.len() + 1);
		let (ordinal, particles) = self.live.as_ref().and_then(|live| live.prior.get(&referent)).copied().unwrap_or_default();
		bursts_before.push(particles * per_burst);
		for emitted in &base_timeline.emits {
			bursts_before.push(bursts_before[bursts_before.len() - 1] + emitted.count as u64 * per_burst);
		}
		let mut burst_births: Vec<(usize, usize)> = Vec::with_capacity(in_bursts);
		for (burst, emitted) in timeline.emits.iter().enumerate() {
			let at = emitted.at;
			if made[burst] == 0 || over(emitted) {
				continue;
			}
			let pt = timeline.particle_time(start, at);
			let spawned = timeline.spawn_time(start, at);
			// where its part or attachment is at the burst's frame, whatever moved it between Emit calls
			// in that frame: a Roblox client spawns an Emit's particles at its next particle step
			// ([`Action::cframe`])
			let (cframe, velocity, poses) = sample_birth(at);
			let size = size_at(at);
			for index in 0..made[burst] {
				burst_births.push((births.len(), burst));
				births.push(Birth { at, born: pt, spawned, cframe, velocity, spin: Vec3::ZERO, stream: Birth::BURST_STREAM + ((ordinal + burst as u64) << 20) + index, index: bursts_before[burst] + index, size, follow: follow_of(at) });
				if keeping {
					birth_frames.push(at);
					if let Some(p) = poses {
						birth_poses.push(p);
					}
				}
			}
		}
		let burst_count = births.len();
		let mut substeps_taken = 0u64;
		let mut scanned: Option<(bool, bool)> = None;
		// Rate: Studio's per-frame accumulator, in step across emitters (particle-emission rate,
		// particle-moving stream: the particles sit where the emitter was at frames). Each frame's
		// step spawns with the state of the frame before: an emitter enabled in a frame adds Rate times
		// each later step's particle time and emits a particle at that frame for every whole one, the
		// frame it is disabled in still counts while it holds a particle or an Emit waits
		// (recorded_stray_particles_tests), and a TimeScale set in a frame spawns at the old one for
		// that step (particle-rate-edges: Rate 4 enabled at 0.37 s emits in the frame of its
		// disabling at 1.62 s; frozen emitters still spawn in the freezing frame). A step counts up to
		// 1/60 s in its own frame and the rest with the next frame (particle-rate-start: Rates 2-18
		// from the first frame and from 0.3 s, 22 ms frames: Studio's particles a frame younger where a
		// long frame crossed a whole one by less than its excess over 1/60 s; 155 of 166 ages, 109
		// before). That rest is the frame's, not the emitter's: an emitter enabled in a long frame
		// counts the frame's excess with the next one too (particle-rate-fast: Rates 4-65 enabled at 0.2
		// s in three captures; their particles' ages fit a head start of the enabling frame's excess
		// over 1/60 s, 0 / 5.1 / 7.0 ms there, 102 of 112 against 90 without it). The first frame's
		// own step is not recorded, so emitters enabled in it (from the file, or by an action at 0)
		// start without one: Studio's there fit head starts of 8, 0 and 21 ms in the three captures.
		// The Rate a step counts is the frame before's too (flight rows 1 and 2, two takes: Rate 400 set to 0 in
		// frame 15 leaves the births of frames 4 to 15, as Enabled = false there does; 0 set to 400 emits from
		// frame 16 on), and what has built up stays through a change, a Rate of 0, a Clear and an Emit
		let rates = self.rates(emitter, referent);
		if rates.any() {
			// births already dead at the moment drawn take no room under the cap: counted from 0, Rate
			// 400 filled it with particles long gone by 10.2 s and the emitter stopped (map
			// clips from 10 s: a map's Specks thinned to none, 4,718 particles to 1,464)
			let monotonic = timeline.time_curve.valid_for(start) && timeline.time_curve.monotonic;
			let scan_key = (referent, system_key(emitter));
			// Advance strictly forward from the previous moment's live-birth ring when valid,
			// so already-scanned grid frames are never replayed.
			let resume = if monotonic {
				let scan = match kept.as_deref_mut() {
					// (or the one a resolution made anew took up: [`Resolved::resume`])
					Some(kept) => kept.rate.take().or_else(|| self.scans.lock().remove(&scan_key)),
					None => self.scans.lock().remove(&scan_key),
				};
				scan.filter(|scan| {
					(had_view || scan.mask.is_some()) == watched_tl.is_some()
						&& scan.mask.as_ref().is_none_or(|old| old.same_clocks_before(timeline, scan.time))
						&& scan.goes_on(timeline, start, (time, self.frames.len()), rates.file, longest)
				})
			} else {
				None
			};
			let mut scan = self.rate_from(scan_key, resume, timeline, rates.file, longest, monotonic);
			// the bursts at or before a frame come before its Rate spawns
			let through = |frame: f32| bursts_before[timeline.emits.partition_point(|emitted| emitted.at <= frame + 1e-6)];
			let shares = self.shares.read();
			let viewed = !self.playback.viewer.is_empty();
			let share = |index: usize| match shares.get(index) {
				Some(&(at_camera, eye)) if at_camera.is_finite() && emitter.mount.is_none() => {
					StreamShare::at(at_camera, if viewed { eye.distance(frame_at(self.frames[index - 1]).translation.into()) } else { 0.0 })
				}
				_ => 1.0,
			};
			let substeps = scan.step(&self.frames, share, timeline, start, if monotonic { aged } else { now }, cleared, longest, rates, monotonic, |frame, pt, cur_s, stream| {
				if gone + births.len() < 4096 {
					births.push(Birth {
						at: frame,
						born: pt,
						spawned: cur_s,
						cframe: frame_at(frame),
						velocity: velocity_at(frame),
						spin: Vec3::ZERO,
						stream,
						index: stream - 1 + through(frame),
						size: size_at(frame),
						follow: follow_of(frame),
					});
				}
			});
			let capped = scan.capped;
			if monotonic {
				(scan.time, scan.rate, scan.longest) = (time, rates.file, longest);
				for birth in scan.live.range(scan.expired(now)..) {
					if gone + births.len() >= 4096 {
						break;
					}
					let (cframe, velocity, poses) = sample_birth(birth.frame);
					births.push(Birth {
						at: birth.frame,
						born: birth.pt,
						spawned: birth.cur_s,
						cframe,
						velocity,
						spin: Vec3::ZERO,
						stream: birth.stream,
						index: birth.stream - 1 + through(birth.frame),
						size: size_at(birth.frame),
						follow: follow_of(birth.frame),
					});
					if keeping {
						birth_frames.push(birth.frame);
						if let Some(p) = poses {
							birth_poses.push(p);
						}
					}
				}
			}
			// a burst the scan has not reached comes after every Rate spawn so far
			for (at_birth, burst) in burst_births.drain(..) {
				births[at_birth].index += scan.burst_rates.get(burst).unwrap_or(scan.stream);
			}
			if monotonic {
				scan.mask = if kept.is_none() { watched_tl.clone() } else { None };
				match kept.as_deref_mut() {
					Some(kept) => kept.rate = Some(scan),
					None => {
						self.scans.lock().insert(scan_key, scan);
					}
				}
			}
			substeps_taken = substeps;
			scanned = Some((monotonic, capped));
		}
		let told = takes && self.tell_velocities(document, referent, parent, &mut births);
		emitter.cframe = parent_now;
		emitter.clocks = (now, spawn_now);
		if let Some(kept) = kept.as_deref_mut() {
			// (it goes on from here next frame whenever Rate's scan goes on and the clock never runs back,
			// including Dynamic moving emitters which refresh living births with exact `(pose * inv) * cframe` arithmetic)
			let incremental = self.fast
				&& emitter.mount.is_none()
				&& physics.is_none()
				&& !told
				&& scanned.is_none_or(|(monotonic, capped)| monotonic && !capped)
				&& timeline.time_curve.valid_for(start)
				&& timeline.time_curve.monotonic;
			kept.worked = Some(live_emitters::Worked {
				props: live_emitters::signature(emitter),
				parent,
				fixed,
				track,
				anchor,
				historical,
				chain: live_emitters::place_chain(document, parent, track.map(|index| self.tracks[index].referent)),
				size_index,
				version: self.live.as_deref().map_or(0, |live| live.version(referent)),
				cleared,
				longest,
				told,
				incremental,
				bursts: burst_count,
				gone,
				bursts_out,
				burst_next: timeline.emits.partition_point(|emitted| emitted.at <= time + 1e-6),
				frames: birth_frames.into(),
				poses: birth_poses.into(),
				bursts_before,
				stream: kept.rate.as_ref().map_or(0, |scan| scan.stream),
			});
		}
		let births: std::collections::VecDeque<Birth> = births.into();
		emitter.flights = self.flights(document, emitter, &births, mount, track, timeline, emitter.clocks, kept.map(|kept| (&mut kept.flown, kept.rate.as_ref())));
		emitter.births = Some(std::sync::Arc::new(births));
		substeps_taken
	}

	/// What a Rate's scan starts from: the one before (`resume`), or, as what is forgotten of a changed Rate or of switches and TimeScales is in
	/// it, the scan kept from then ([`Resolved::rate_prefixes`]) where that got farther.
	fn rate_from(&self, key: (Ref, u64), resume: Option<RateScan>, timeline: &Timeline, rate: f32, longest: Longest, monotonic: bool) -> RateScan {
		let prefix = self.rate_prefixes.get(&key).filter(|prefix| monotonic && prefix.index <= self.frames.len());
		match (resume.filter(|scan| prefix.is_none_or(|prefix| scan.index >= prefix.index)), prefix) {
			(Some(scan), _) => scan,
			(None, Some(prefix)) => prefix.copied().taken_up(timeline, -self.playback.prewarm, f32::INFINITY),
			(None, None) => RateScan::new(self.time, rate, longest),
		}
	}

	/// An emitter's Rate through the first `end` of the frames, from the scan `resume` or from the start: what is forgotten of what set it is in there
	/// ([`Resolved::rate_prefixes`]). `until`: when its clock is known last. Out of the view after that its Rate gives nothing but what was left over
	/// of the step before: where a switch decides on that, both ways are kept ([`RateScan::refused`]) until the emitter is back. `rates`, `longest`: its Rates, and the longest one of its particles lives.
	fn rate_through(&self, resume: Option<RateScan>, end: usize, timeline: &Timeline, until: f32, rates: Rates<'_>, longest: Longest) -> RateScan {
		let (start, time) = (-self.playback.prewarm, self.frames[end - 1]);
		let mut scan = resume.map_or_else(|| RateScan::new(time, rates.file, longest), |scan| scan.taken_up(timeline, start, until));
		let cleared = timeline.last_clear(time).unwrap_or(f32::NEG_INFINITY);
		// (out of the view its clock goes by the TimeScale it comes back with: until it is back, none of its particles is too old)
		let now = timeline.particle_time(start, time.min(until).max(start));
		visited(end - scan.index.min(end));
		let through = |scan: &mut RateScan, end: usize| {
			// (a live scene's streams share nothing: [`Resolved::shares`])
			scan.step(&self.frames[..end], |_| 1.0, timeline, start, now, cleared, longest, rates, true, |_, _, _, _| {});
			(scan.time, scan.longest, scan.mask) = (time, longest, None);
		};
		let known = self.frames[..end].partition_point(|&frame| frame <= until + 1e-6);
		if scan.index < known {
			through(&mut scan, known);
		}
		if scan.index == known && let Some(&frame) = self.frames[..end].get(known).filter(|&&frame| scan.is_open(timeline, start, until, frame, longest)) {
			let refused = RateScan { left_over: Some((frame, false)), ..scan.copied() };
			(scan.left_over, scan.refused) = (Some((frame, true)), Some(Box::new(refused)));
		}
		if let Some(refused) = scan.refused.as_deref_mut() {
			through(refused, end);
		}
		through(&mut scan, end);
		scan
	}

	/// Whether any of the emitter's particles may take over a velocity (VelocityInheritance).
	fn takes_velocity(&self, emitter: &super::particles::ParticleEmitter, referent: Ref) -> bool {
		emitter.mount.is_none() && (!emitter.locked_to_part || self.channel(referent, "LockedToPart").is_some()) && (emitter.velocity_inheritance != 0.0 || self.channel(referent, "VelocityInheritance").is_some())
	}

	/// Whether the recording or the file says how fast `part` goes: its Velocity (at its own centre) and RotVelocity. A part the physics
	/// moves that has none but the file's goes by its motion, as before recordings held them.
	fn tells_velocity(&self, document: &Document, part: Ref) -> bool {
		["Velocity", "RotVelocity"].into_iter().any(|name| {
			self.channel(part, name).is_some()
				|| self.track_of(document, part).is_none_or(|track| self.tracks[track].physics_from.is_none())
					&& document.dom.get_by_ref(part).is_some_and(|part| props::is_a(part, "BasePart") && props::vec3(part, name, Vec3::ZERO) != Vec3::ZERO)
		})
	}

	/// The part whose velocity the particles of an emitter in `holder` take over, and whether the emitter lies in the part itself, not in an
	/// Attachment of it.
	fn lender(document: &Document, mut holder: Ref) -> (Ref, bool) {
		let mut itself = true;
		while let Some(attachment) = document.dom.get_by_ref(holder).filter(|held| props::is_a(held, "Attachment")) {
			(holder, itself) = (attachment.parent(), false);
		}
		(holder, itself)
	}

	/// How fast the part an emitter in `holder` lies in went at `time` and how it turned, as [`Resolved::tells_velocity`] has it. In an
	/// Attachment only the part's centre counts, wherever the Attachment is: no turning (Roblox 0.751, pictures of two takes).
	fn told_velocity(&self, document: &Document, holder: Ref, time: f32) -> Option<(Vec3, Vec3)> {
		let (part, itself) = Self::lender(document, holder);
		if !self.tells_velocity(document, part) {
			return None;
		}
		let of = |name: &str| {
			let told = self.channel(part, name).and_then(|channel| channel.part_size_at(time));
			told.or_else(|| Some(props::vec3(document.dom.get_by_ref(part)?, name, Vec3::ZERO))).filter(|told| told.is_finite()).unwrap_or(Vec3::ZERO)
		};
		Some((of("Velocity"), if itself { of("RotVelocity") } else { Vec3::ZERO }))
	}

	/// Gives each birth the velocity its part is said to have had then, whatever moved the part: a Roblox client's particle takes over the
	/// velocity set on an anchored part too, and one of a part moved by its CFrame only what was set (Roblox 0.751, pictures of two takes). Whether any was given one.
	fn tell_velocities(&self, document: &Document, referent: Ref, parent: Ref, births: &mut [Birth]) -> bool {
		let moved = self.parent_by_ref.contains_key(&referent);
		let mut any = false;
		for birth in births.iter_mut() {
			let parent = if moved { self.birth_parent(document, referent, birth.at) } else { parent };
			if let Some((velocity, spin)) = self.told_velocity(document, parent, birth.at) {
				(birth.velocity, birth.spin) = (velocity, spin);
				any = true;
			}
		}
		any
	}

	/// Whether the physics moves what `track` carries at `t`: a part moved by its CFrame has no velocity of its own.
	fn pushed(&self, track: Option<usize>, t: f32) -> bool {
		track.and_then(|index| self.tracks[index].physics_from).is_some_and(|from| t >= from)
	}

	/// When an attachment of `trail` last became another one, at or before `time`: the trail starts anew there.
	fn reattached(&self, trail: Ref, time: f32) -> f32 {
		["Attachment0", "Attachment1"].into_iter().filter_map(|name| self.reference_steps(trail, name)).fold(f32::NEG_INFINITY, |last, (first, events)| {
			let end = events.partition_point(|(at, _)| *at <= time + 1e-6);
			// Skip repeated writes of the same attachment.
			for index in (0..end).rev() {
				let (at, named) = events[index];
				let previous = if index == 0 { first } else { events[index - 1].1 };
				if named != previous {
					return last.max(at);
				}
			}
			last
		})
	}

	/// What `emitter`'s Rate was and is: a change counts from its frame on and leaves the particles out as they are.
	fn rates(&self, emitter: &super::particles::ParticleEmitter, referent: Ref) -> Rates<'_> {
		let channel = if emitter.mount.is_none() { self.rate_channels.get(&referent) } else { None };
		channel.map_or(Rates { channel: None, file: emitter.rate }, |&index| Rates::of(&self.channels[index]))
	}

	/// The longest life a particle still out may have: a changed Lifetime leaves those emitted before as they are.
	fn longest_born(&self, emitter: &super::particles::ParticleEmitter, referent: Ref) -> Longest {
		if emitter.mount.is_none() { self.longest(referent, emitter.lifetime) } else { Longest::file(emitter.lifetime.0.max(emitter.lifetime.1).min(LONGEST_LIFE)) }
	}

	/// The same of the emitter `referent`, whose Lifetime is `now` where nothing changes it.
	fn longest(&self, referent: Ref, now: (f32, f32)) -> Longest {
		let Some(channel) = self.channel(referent, "Lifetime") else { return Longest::file(now.0.max(now.1).min(LONGEST_LIFE)) };
		let (least, most) = channel.range_at(f32::NEG_INFINITY, now);
		Longest { now: LONGEST_LIFE, file: least.max(most).min(LONGEST_LIFE), changed: self.lifetimes.get(&referent).map_or(f32::INFINITY, |&at| at).min(channel.first_change()) }
	}

	/// The moments any of `channels` may have changed by now, in order, from the one on that `oldest` was in: each set's own, and
	/// each frame of a tween.
	fn moments<'a>(&self, channels: impl Iterator<Item = &'a Channel>, oldest: f32) -> Vec<f32> {
		let oldest_frame = self.frames.partition_point(|frame| *frame <= oldest + 1e-6).max(1) - 1;
		let mut moments = vec![f32::NEG_INFINITY];
		for channel in channels {
			let first = channel.states.partition_point(|(at, _)| *at <= oldest + 1e-6).max(1) - 1;
			for (index, (at, state)) in channel.states.iter().enumerate().skip(first).take_while(|(_, (at, _))| *at <= self.time + 1e-6) {
				moments.push(*at);
				if matches!(state, ChannelState::Tween { .. }) {
					let until = channel.states.get(index + 1).map_or(self.time, |next| next.0.min(self.time));
					let stepped = self.frames.partition_point(|frame| frame <= at).max(oldest_frame);
					let end = self.frames.partition_point(|frame| *frame <= until);
					moments.extend_from_slice(&self.frames[stepped.min(end)..end]);
				}
			}
			if !channel.keyframes.is_empty() {
				// (nothing changes from the first frame past the last key on, but what the oldest was emitted with counts)
				let last_key = channel.sorted_keyframes.iter().filter_map(|(_, keys)| keys.last()).map(|key| key.0).fold(f32::NEG_INFINITY, f32::max);
				let end = self.frames.len().min(self.frames.partition_point(|frame| *frame < last_key).max(oldest_frame) + 1);
				moments.extend_from_slice(&self.frames[oldest_frame.min(end)..end]);
			}
		}
		visited(moments.len());
		moments.sort_by(f32::total_cmp);
		moments.dedup();
		moments
	}

	/// The Acceleration, Drag and LockedToPart that moved the particles of the ParticleEmitter `referent` since `oldest` or, where given, since the
	/// `cut`, each from the frame before the one it was set in: a frame's step goes by the values its scripts leave. None where nothing
	/// changes them. `now`: what it has, for those that nothing does.
	fn forces(&self, referent: Ref, now: flown::Forces, timeline: &Timeline, oldest: f32, cut: Option<Run>) -> Option<Vec<Run>> {
		let [pull, drag, locked] = self.force_channels.get(&referent)?.map(|index| index.map(|index| &self.channels[index]));
		// (what the file holds may be a word: [`nonfinite::number`])
		let number = |value: &serde_json::Value| nonfinite::number(value).map(|value| value as f32);
		// (one whose sets from then are forgotten: what it was at the cut)
		let was: flown::Forces = cut.map(|cut| cut.forces).unwrap_or_default();
		fn held<T>(value: Option<Option<T>>, now: T, was: T) -> T {
			value.map_or(now, |value| value.unwrap_or(was))
		}
		let at = |t: f32| -> flown::Forces {
			let value = |channel: Option<&Channel>| channel.map(|channel| channel.at(t).or_else(|| channel.initial.clone().filter(|_| cut.is_none())));
			let axes = |value: serde_json::Value| value.as_array().filter(|axes| axes.len() == 3).map(|axes| Vec3::from_array([0, 1, 2].map(|axis| number(&axes[axis]).unwrap_or_default()))).unwrap_or_default();
			(
				held(value(pull).map(|value| value.map(axes)), now.0, was.0),
				held(value(drag).map(|value| value.map(|value| number(&value).unwrap_or_default())), now.1, was.1),
				held(value(locked).map(|value| value.map(|value| value.as_bool().unwrap_or_default())), now.2, was.2),
			)
		};
		let clock = |from: f32| f64::from(timeline.particle_time(-self.playback.prewarm, from));
		let first = cut.map_or_else(|| {
			let forces = at(oldest);
			Run { from: f32::NEG_INFINITY, set: oldest, time: f64::NEG_INFINITY, forces, locked_before: forces.2 }
		}, |cut| Run { time: clock(cut.from), ..cut });
		let mut runs = vec![first];
		for t in self.moments([pull, drag, locked].into_iter().flatten(), first.set).into_iter().filter(|t| *t > first.set + 1e-6) {
			let forces = at(t);
			let last = runs[runs.len() - 1];
			if last.forces != forces {
				let before = self.frames.partition_point(|frame| *frame < t - 1e-6);
				let from = before.checked_sub(1).map_or(f32::NEG_INFINITY, |index| self.frames[index]);
				// (`from` never goes down: of several set in one frame, all have the step before it)
				let locked_before = if last.from < from { last.forces.2 } else { last.locked_before };
				runs.push(Run { from, set: t, time: clock(from), forces, locked_before });
			}
		}
		Some(runs)
	}

	/// How many of an emitter's `runs` are to be folded now, once there are many: those that nothing can change any more and that were set longer ago
	/// than the longest life. `before`: what comes late is for no moment before this. The last of the runs from then stays.
	fn runs_to_fold(&self, runs: &[Run], before: f32) -> usize {
		if runs.len() <= live::FOLDED_FROM {
			return 0;
		}
		let before = before.min(self.time - LONGEST_LIFE);
		let Some(last) = self.frames.partition_point(|&frame| frame <= before).checked_sub(1).map(|last| self.frames[last]) else { return 0 };
		runs.partition_point(|run| run.set <= last + 1e-6).max(1) - 1
	}

	/// Takes the folded flights of an emitter on through the first `count` of its runs, for those `born` in them (the latest first), and lets go
	/// of these runs. One that wasn't among its births as the cut went by goes by what is left of its sets. The emitter: which it is, what moves its
	/// particles now ([`Resolved::forces`]) and its timeline. `known`: until when its clock is ([`Flown::known`]). `place`: where it was, and when
	/// physics took the part it was on then.
	#[allow(clippy::too_many_arguments)]
	fn fold_flights(&self, (referent, now, timeline): (Ref, flown::Forces, &Timeline), flown: &mut Flown, known: (f32, f64), count: usize, born: &[flown::Born], place: &mut impl FnMut(f32) -> (Affine3A, f32)) {
		visited(flown.folded.len() + born.len());
		flown.folded.retain(|&at, _| born.binary_search_by(|birth| f32::from_bits(at).total_cmp(&birth.0)).is_ok());
		if let Some(gap) = &mut flown.gap {
			gap.turned.retain(|at, _| flown.folded.contains_key(at));
		}
		let start = flown.runs[0];
		let mut lost = born[born.partition_point(|birth| birth.0 >= start.from - 1e-6)..].to_vec();
		lost.retain(|birth| !flown.folded.contains_key(&birth.0.to_bits()));
		if let Some(first) = lost.last()
			&& let Some(mut early) = self.forces(referent, now, timeline, first.0, None)
		{
			// (what came of the time in a gap is there for all)
			let end = if flown.gap.is_some() { known } else { (start.from, start.time) };
			early.truncate(early.partition_point(|run| run.from < end.0).max(1));
			flown.fly(&early, end, &lost, false, place);
		}
		if count > 0 {
			flown.fold(count, known, born, place);
		}
	}

	/// When physics takes the part that an emitter with the mount `mount` was on at `at`: its particles stay behind from there
	/// ([`Motion::physics_from`]).
	fn physics_at(&self, mount: EmitterFrames<'_>, track: Option<usize>, at: f32) -> f32 {
		let track = match mount.source {
			Some((document, emitter)) => self.birth_chain(document, emitter, at).find_map(|above| self.birth_track(above)),
			None => track,
		};
		track.and_then(|index| self.tracks[index].physics_from).unwrap_or(f32::INFINITY)
	}

	/// How the particles of `emitter` have come along that were out as its Acceleration, Drag or LockedToPart changed: from there on
	/// each goes on by the new values from the place and velocity it had (flight rows 3 to 6, Studio 0.751.0.7511605, two takes:
	/// the 44 particles of each lie 0.08 and 0.04 studs from this at the median, 0.33 at most). Particles go along with their part,
	/// its turns too, in the steps they are LockedToPart in, frozen or not, and Acceleration is along the emitter's axes in those.
	/// `births`: its particles, at `now` and `spawn_now` on `timeline`'s clocks; `mount`: where it was; `kept`: a live scene's, from
	/// the last frame drawn and then for the next, with its Rate's scan. Of an emitter that is out of the view it stays as it is, with particles too that are expired
	/// by the TimeScale it has there: it can come back with another one ([`Resolved::sweep_needs`] folds what it can).
	#[allow(clippy::too_many_arguments)]
	fn flights(&self, document: &Document, emitter: &super::particles::ParticleEmitter, births: &std::collections::VecDeque<Birth>, mount: EmitterFrames<'_>, track: Option<usize>, timeline: &Timeline, (now, spawn_now): (f32, f32), kept: Option<(&mut Flown, Option<&RateScan>)>) -> Option<super::particles::Flights> {
		let (mut kept, rate) = kept.unzip();
		let until = timeline.known_to(self.time);
		let seen = until >= self.time;
		let referent = emitter.referent.filter(|referent| emitter.mount.is_none() && self.force_channels.contains_key(referent))?;
		// one entry a frame, of those that can still be out (one whose Lifetime is no number lasts as long as any)
		let lifetime = self.channel(referent, "Lifetime");
		let born = flown::born_in(births, |birth| {
			let (low, high) = lifetime.map_or(emitter.lifetime, |channel| channel.range_at(birth.at, emitter.lifetime));
			let longest = if low.is_nan() || high.is_nan() { LONGEST_LIFE } else { low.max(high).min(LONGEST_LIFE) };
			!expired(now - birth.born, spawn_now - birth.spawned, longest)
		});
		// (as far back as those of its Rate too that there is no room for yet: all that is drawn can be gone, or be of a later Emit)
		let waiting = rate.flatten().filter(|_| seen).and_then(|rate| rate.undrawn(births).last()).map(|birth| birth.frame);
		// (and of those that are over by now, but not by what nothing can come late for)
		let over = kept.as_ref().filter(|_| seen).and_then(|kept| kept.out.iter().copied().reduce(f32::min));
		let Some(oldest) = born.last().map(|birth| birth.0).into_iter().chain(waiting).chain(over).reduce(f32::min) else {
			if seen && let Some(kept) = kept {
				*kept = Flown::default();
			}
			return None;
		};
		let forces = (emitter.acceleration, emitter.drag, emitter.locked_to_part);
		let clock = |at: f32| f64::from(timeline.particle_time(-self.playback.prewarm, at));
		let mut flown = kept.as_deref_mut().map(std::mem::take).unwrap_or_default();
		// (by what the last sweep knew of its clock: the TimeScale of the frame it is back in can still come late)
		flown.back(flown.settled, clock);
		flown.runs = self.forces(referent, forces, timeline, oldest, flown.cut)?;
		flown::merge(&mut flown.runs, flown.settled, |at| self.physics_at(mount, track, at));
		let settled = std::mem::take(&mut flown.places);
		let mut places = flown::Places::new();
		let mut place = |at: f32| {
			*places.entry(at.to_bits()).or_insert_with(|| settled.get(&at.to_bits()).copied().unwrap_or_else(|| (mount.sample(self, at), self.physics_at(mount, track, at))))
		};
		if kept.is_some() && seen {
			let count = self.runs_to_fold(&flown.runs, flown.before);
			// (those there is no room for yet come along too, and those that are over but for what can come late)
			let mut later: Vec<flown::Born> = Vec::new();
			if count > 0 || !flown.folded.is_empty() {
				for birth in rate.flatten().into_iter().flat_map(|rate| rate.undrawn(births)) {
					if later.last().is_none_or(|last| last.0 != birth.frame) {
						later.push((birth.frame, f64::from(birth.pt), mount.sample(self, birth.frame)));
					}
				}
				for &at in flown.out.iter().filter(|&&at| born.binary_search_by(|birth| at.total_cmp(&birth.0)).is_err()) {
					// (the place of one folded before is in its flight)
					let place = if flown.folded.contains_key(&at.to_bits()) { Affine3A::IDENTITY } else { mount.sample(self, at) };
					later.push((at, clock(at), place));
				}
			}
			let all = if later.is_empty() {
				std::borrow::Cow::Borrowed(&born)
			} else {
				later.extend(&born);
				later.sort_by(|a, b| b.0.total_cmp(&a.0));
				later.dedup_by_key(|birth| birth.0);
				std::borrow::Cow::Owned(later)
			};
			let known = flown.known(flown.settled, clock);
			self.fold_flights((referent, forces, timeline), &mut flown, known, count, &all, &mut place);
		}
		flown::merge(&mut flown.runs, until, |at| self.physics_at(mount, track, at));
		let runs = &flown.runs;
		let (first, last) = (runs[0].from, runs[runs.len() - 1].from);
		let flying = born.partition_point(|birth| birth.0 > last + 1e-6)..born.partition_point(|birth| birth.0 >= first - 1e-6);
		let (mut flights, after) = flown::legs(runs, (self.time, f64::from(now)), &born[flying], !flown.folded.is_empty(), &mut place);
		let back = flown.came_back(timeline.seen.last().map_or(f32::NEG_INFINITY, |&(turned, _)| turned), clock);
		flights.extend(born.iter().filter_map(|birth| Some((birth.0, flown.to_cut(birth.0, back)?.then(&after)))));
		if let Some(kept) = kept {
			if seen {
				flown.cut = (!flown.folded.is_empty()).then_some(flown.runs[0]);
				places.retain(|&at, _| flown.cut.is_some_and(|cut| f32::from_bits(at) <= cut.from));
			}
			*kept = Flown { places: if seen { places } else { settled }, ..flown };
		}
		if flights.is_empty() {
			return None;
		}
		flights.reverse();
		// (the wind as it is now: nothing tells what it was)
		let wind = document.dom.get_by_ref(referent).map_or(Vec3::ZERO, |instance| super::particles::wind_on(document, instance));
		Some(flights.into_iter().map(|(at, flight)| (at, flight.in_wind(wind))).collect())
	}

	/// What the particles of `emitter` were emitted with, where Lifetime, Speed, Rotation, RotSpeed or what [`Launch`] holds changed while
	/// any still out was: these go for "newly emitted particles" only. By the recording's time: the emitter's clock stands still at
	/// TimeScale 0, where what it was set to before a particle and after it would share one moment.
	///
	/// Read once for each frame that particles still out were emitted in, however often it was set in between.
	fn born_with(&self, document: &Document, emitter: &super::particles::ParticleEmitter) -> Option<std::sync::Arc<[(f32, super::particles::BornWith)]>> {
		let referent = emitter.referent?;
		// a Smoke's puffs keep the Size they were emitted at; of the other legacy effects nothing is kept
		let smoke = emitter.mount.is_some() && document.dom.get_by_ref(referent).is_some_and(|instance| instance.class == "Smoke");
		if emitter.mount.is_some() && !smoke {
			return None;
		}
		let size = if smoke { self.channel(referent, "Size") } else { None };
		let channels = live_emitters::BORN_WITH.map(|name| if smoke { None } else { self.channel(referent, name) });
		if size.is_none() && channels.iter().all(Option::is_none) {
			return None;
		}
		// (as long as any particle lives)
		let mut frames: Vec<f32> = Vec::new();
		for birth in emitter.births.as_ref()?.iter().filter(|birth| emitter.age(birth) <= LONGEST_LIFE) {
			if frames.last() != Some(&birth.at) {
				frames.push(birth.at);
			}
		}
		if frames.is_empty() {
			return None;
		}
		frames.sort_by(f32::total_cmp);
		frames.dedup();
		// the last moment by `t` that any of them may have changed at: a set's own, or a frame of a tween
		let changed = |t: f32| {
			let frame_by = |until: f32| self.frames[..self.frames.partition_point(|frame| *frame <= until)].last().copied().unwrap_or(f32::NEG_INFINITY);
			channels.iter().flatten().chain(&size).fold(f32::NEG_INFINITY, |last, channel| {
				let count = channel.states.partition_point(|(at, _)| *at <= t + 1e-6);
				let set = channel.states[..count].last().map_or(f32::NEG_INFINITY, |(at, state)| match state {
					ChannelState::Tween { .. } => {
						let until = channel.states.get(count).map_or(self.time, |next| next.0.min(self.time));
						at.max(frame_by(until.min(t + 1e-6)))
					}
					ChannelState::Value { .. } => *at,
				});
				last.max(set).max(if channel.keyframes.is_empty() { f32::NEG_INFINITY } else { frame_by(t + 1e-6) })
			})
		};
		let pair = |channel: Option<&Channel>, t: f32, now: (f32, f32)| channel.map_or(now, |channel| channel.range_at(t, now));
		let range = |index: usize, t: f32, now: (f32, f32)| pair(channels[index], t, now);
		let number = |index: usize, t: f32, now: f32| range(index, t, (now, now)).0;
		let item = |index: usize, t: f32, now: u32| number(index, t, now as f32).max(0.0) as u32;
		let launch = |t: f32| super::particles::Launch {
			spread_angle: glam::Vec2::from(range(4, t, emitter.spread_angle.into())),
			emission_direction: item(5, t, emitter.emission_direction),
			shape: item(6, t, emitter.shape),
			shape_in_out: item(7, t, emitter.shape_in_out),
			shape_style: item(8, t, emitter.shape_style),
			shape_partial: number(9, t, emitter.shape_partial),
			velocity_inheritance: number(10, t, emitter.velocity_inheritance),
		};
		// (half the side a puff starts at is its Size)
		let smoke_start = |t: f32| pair(size, t, (1.0, 1.0)).0.clamp(0.1, 100.0);
		// (`size_add` is the whole of a puff's start here; what the present one is taken off it below)
		let read = |t: f32| super::particles::BornWith {
			lifetime: range(0, t, emitter.lifetime),
			speed: range(1, t, emitter.speed),
			rotation: range(2, t, emitter.rotation),
			rot_speed: range(3, t, emitter.rot_speed),
			size_add: if smoke { smoke_start(t) } else { 0.0 },
			launch: launch(t),
		};
		let mut changes: Vec<(f32, super::particles::BornWith)> = Vec::new();
		let mut last_read = None;
		// what each birth was emitted with, the oldest first, and what the emitter is set to now
		for at in frames.into_iter().chain([self.time]) {
			let from = changed(at);
			if last_read == Some(from) {
				continue;
			}
			last_read = Some(from);
			let with = read(from);
			match changes.last() {
				Some((_, last)) if *last == with => {}
				_ => changes.push((from, with)),
			}
		}
		if smoke {
			let now = smoke_start(self.time);
			for (_, with) in &mut changes {
				with.size_add -= now;
			}
		}
		(changes.len() > 1).then(|| changes.into())
	}

	/// Where a trail's two attachments are over time.
	fn trail_ends(&self, document: &Document, trail: &super::trails::Trail) -> (TrailEnd, TrailEnd) {
		let end = |attachment: Ref, cframe: Affine3A| {
			if self.end_written(document, attachment) {
				return TrailEnd::Written;
			}
			TrailEnd::Anchored(self.trail_anchor(document, attachment, cframe, self.track_of(document, attachment), self.time))
		};
		(end(trail.attachment0, trail.cframe0), end(trail.attachment1, trail.cframe1))
	}

	/// Whether a set, a tween or a new parent moves a trail's attachment: its past places are then those of its chain at
	/// each frame, not of a track.
	fn end_written(&self, document: &Document, attachment: Ref) -> bool {
		if self.channels.is_empty() && self.parents.is_empty() && self.refs.is_empty() {
			return false;
		}
		self.birth_chain(document, attachment, self.time).any(|at| {
			let Some(instance) = document.dom.get_by_ref(at) else { return false };
			if self.channel(at, "CFrame").is_some() {
				return true;
			}
			// (a part's place is its own, whatever its parent)
			if props::is_a(instance, "BasePart") {
				return false;
			}
			// (one made without a parent and given its only one has been nowhere else)
			let moves = self.parent_by_ref.get(&at).is_some_and(|&index| self.homes[index].is_some() || self.parents[index].1.len() > 1);
			if moves || self.ref_by_key.contains_key(&(at, "PrimaryPart")) || self.channel(at, "WorldPivotData").is_some() {
				return true;
			}
			props::is_a(instance, "Model")
				&& !props::is_a(instance, "WorldRoot")
				&& match self.birth_primary(document, at, self.time) {
					Some(part) => self.channel(part, "PivotOffset").is_some(),
					None => {
						props::cframe(instance, "WorldPivotData").is_none()
							&& self.birth_bounds(document, at).parts.iter().any(|&(part, moved, _)| moved || self.channel(part, "CFrame").is_some() || self.channel(part, "Size").is_some())
					}
				}
		})
	}

	/// What a trail's texture lies by at a frame, or by the file (at no finite time); none where the playback changes nothing of it, unless
	/// it is asked for `anyway`.
	fn laying(&self, trail: Ref, now: Laying, anyway: bool) -> Option<impl Fn(f32) -> Laying> {
		let channels = LAID_BY.map(|name| self.channel(trail, name));
		(anyway || channels.iter().any(Option::is_some)).then_some(move |frame: f32| {
			let set = channels.map(|channel| channel.filter(|_| frame.is_finite())?.at_f32(frame));
			let before = |channel: &Channel| channel.initial.as_ref().map(|value| value.as_f64().map_or(f32::NAN, |value| value as f32));
			now.with(std::array::from_fn(|index| set[index].or_else(|| before(channels[index]?))))
		})
	}

	/// A live scene let go of keys or states of the recording ([`crate::scene::live::Live::forget_before`]).
	#[doc(hidden)]
	pub fn forgot(&self) -> bool {
		self.live.as_ref().is_some_and(|live| live.forgot)
	}

	/// A trail's points at the moment drawn ([`Resolved::apply_history_timed`]), its attachments moving so: its scan
	/// (`kept`, where it holds) taken on through the frames not scanned yet, and what the next moment goes on from.
	fn trail_history(&self, document: &Document, trail: &mut super::trails::Trail, end0: TrailEnd, end1: TrailEnd, kept: Option<TrailScan>, next_frame: Option<f32>) -> TrailScan {
		let time = self.time;
		let empty_timeline = Timeline::default();
		let timeline = self.timelines.get(&trail.referent).unwrap_or(&empty_timeline);
		let (attachment0, attachment1, now0, now1) = (trail.attachment0, trail.attachment1, trail.cframe0, trail.cframe1);
		// (none while its attachment has no parent: out of the world it is nowhere)
		let place = |end: TrailEnd, attachment: Ref, t: f32| match end {
			TrailEnd::Anchored(anchor) => Some(anchor.sample(&self.tracks, t)),
			TrailEnd::Written => self.birth_frame(document, attachment, t),
		};
		let between = |t: f32, place0: Affine3A, place1: Affine3A| TrailPoint { time: t, position0: Vec3::from(place0.translation), position1: Vec3::from(place1.translation), starts_strip: false };
		let sample = |t: f32| Some(between(t, place(end0, attachment0, t)?, place(end1, attachment1, t)?));
		// (a trail is drawn only while it has both)
		let head_at = |t: f32| between(t, place(end0, attachment0, t).unwrap_or(now0), place(end1, attachment1, t).unwrap_or(now1));
		let middle = |point: &TrailPoint| (point.position0 + point.position1) * 0.5;
		// MinLength as it stood at each frame: "changing this property will only affect new segments that are drawn; any old
		// segments that have already been drawn will maintain their current length"
		// (create.roblox.com/docs/reference/engine/classes/Trail#MinLength)
		let min_channel = self.channel(trail.referent, "MinLength");
		let min_before = min_channel.and_then(|channel| channel.initial.as_ref()).and_then(|value| value.as_f64()).map(|value| value as f32);
		let min_now = trail.min_length;
		let min_at = |frame: f32| -> f32 { min_channel.map_or(min_now, |channel| channel.at_f32(frame).or(min_before).unwrap_or(min_now)) };
		// With MinLength over 0 the newest point follows the attachments, keeping the time it was made,
		// until it is MinLength from the point before (or there is none): then it stays, and the next
		// frame makes a new one where the attachments are, checked at once. So a point is as old as the
		// frame after the one before it was left: a frame older than its place where MinLength is two
		// frames of the motion, three where it is four, none where it is under a frame's. Far off the
		// spacing grows as the effects' level of detail falls, MinLength / max(lod, 0.1) by the distance
		// from the camera (trail-minlength, trail-lod: Studio's trails 40 to 2,365 studs off read so,
		// rms 0.017-0.030 of their opacity along them where r-object's points at their own frames read 0.044
		// near and 0.40 far, the far ones' heads already half opaque and their tails cut short;
		// `fixtures/draw-order.luau` "minlength" in a Roblox client: MinLength 2 and 4 at 60 studs 0.024-
		// 0.034 against 0.055-0.11, MinLength 6 at 600 studs, spaced twice it, 0.027-0.031 against 0.12,
		// MinLength 0.05 and 0 as before). MinLength 0 keeps a point each frame the attachments moved.
		let viewer = &self.playback.viewer;
		let trail_eye = self.playback.trail_eye.map(Vec3::from);
		let spacing = |point: &TrailPoint, frame: f32| -> f32 {
			let eye = if viewer.is_empty() {
				trail_eye
			} else {
				let c = &viewer[viewer.partition_point(|key| key.at <= frame + 1e-4).saturating_sub(1)].cframe;
				Some(Vec3::new(c[0], c[1], c[2]))
			};
			let min_length = min_at(frame).max(1e-4);
			eye.map_or(min_length, |eye| min_length / crate::render::distance_lod(eye.distance(middle(point))).max(TRAIL_LOD_FLOOR))
		};
		let lifetime = trail.lifetime.max(0.0);
		let kept = kept.filter(|scan| !scan.starts_moving(&end0, &end1));
		// Even when both ends match the last draw, one may have changed and changed back between draws. (What is forgotten of that the scan knows: a
		// repeated set can be all that is left of it, and is no other attachment.)
		let from = self.reattached(trail.referent, time);
		let from = kept.as_ref().filter(|scan| self.forgot() && from <= scan.time + 1e-6 && scan.has(trail, time)).map_or(from, |scan| scan.from);
		let today = Laying::of(trail);
		// (a `lay` is what a scene that let go of its past goes back by, whatever came late, or goes on by where a trail is given its first
		// place: none of it can be read anew there)
		let again = kept.as_ref().is_some_and(|scan| scan.lay.is_some() || self.forgot() && scan.turns(&end0, &end1));
		let plain = !again && kept.as_ref().is_some_and(|scan| scan.channels == self.channels.len());
		let laying = if plain { None } else { self.laying(trail.referent, today, again) };
		// What is left of the past doesn't tell what of the expired is gone, nor what else was as a Lifetime came late: the scan does. So it
		// goes on in any case, from before the first frame that something but a Lifetime came late for.
		let mut kept = kept;
		let same = |scan: &TrailScan| self.forgot() && scan.begins(from) && scan.attachment0 == trail.attachment0 && scan.attachment1 == trail.attachment1;
		if let Some((scan, laying)) = kept.as_mut().filter(|scan| same(scan)).zip(laying.as_ref()) {
			// (`found` counts points of a scan without a `lay`: from the first change on its points go without it)
			let written = scan.written();
			let lay = scan.lay.get_or_insert_with(|| {
				let (count, following) = scan.found;
				let found: Vec<_> = scan.points[..count.min(scan.points.len())].iter().copied().chain(following).collect();
				Lay::from(scan.by, &found, scan.previous, scan.held_from)
			});
			let before = |at: f32| self.frames.partition_point(|&frame| frame < at - 1e-6);
			// (what is left of the recording begins with the oldest point it knows, or as long ago as any lives)
			let longest = before(scan.time - super::trails::LONGEST_LIFE);
			let moved = if written || !scan.end0.same(&end0) || !scan.end1.same(&end1) { scan.moved } else { f32::INFINITY };
			// (before the frame that gave it its attachments it has nothing)
			let begun = before(scan.from);
			let mut index = before(moved.min(scan.late[1])).min(scan.index).max(if longest > 0 { longest + 1 } else { 0 }).max(begun);
			// (nor does anything bring back a point that was let go of, and no more of the past is there than was needed, so none for a trail
			// without points: [`Resolved::trail_needs`])
			let [gone, next] = lay.ends(&scan.points);
			let (gone, next) = (gone.map(|point| point.time), next.or(scan.pending.as_ref()).map(|point| point.time));
			index = index.max(gone.map(|gone| before(gone) + 1).or(next.map(before)).unwrap_or(scan.index)).max(before(scan.known)).min(scan.index);
			// one that followed its attachments a while: until when isn't known without the one before it, but for the frame that made the next
			let mut left = false;
			if let Some(next) = next.filter(|_| gone.is_some() && !lay.knows_step(&scan.points)) {
				left = self.frames.get(index - 1).is_some_and(|&frame| frame < next - 1e-6 && min_at(frame) > 0.0);
				index = if left { before(next) } else { index };
			}
			if index < scan.index {
				// (none where it begins: then it has what it had before, or what the file gives it)
				let frame = index.checked_sub(1).filter(|&last| last >= begun).map(|last| self.frames[last]);
				let by = laying(index.checked_sub(1).map_or(f32::NEG_INFINITY, |last| self.frames[last]));
				let at = frame.filter(|&frame| timeline.enabled_at(frame)).and_then(&sample);
				let following = at.filter(|at| min_at(at.time) > 0.0);
				let start = self.frames.get(index).copied().unwrap_or(f32::INFINITY);
				scan.points.extend(scan.pending.take());
				lay.back_to(&mut scan.points, &mut scan.dropped, start, scan.previous, following.as_ref(), by);
				if frame.is_none() {
					lay.begin(by);
				}
				if scan.points.is_empty() && at.is_none() {
					scan.dropped = 0.0;
				}
				(scan.index, scan.previous) = (index, frame.unwrap_or(f32::NEG_INFINITY));
				scan.fresh = at.is_none();
				// (it stayed where it was in the frame before the next came, whose place may be another now)
				if let (true, Some(at), [last]) = (left, following, &mut scan.points[..]) {
					(last.position0, last.position1) = (at.position0, at.position1);
				}
				// whether the newest point still followed the attachments then
				// (MaxLength can have cut the one before it: it did if it went on from there)
				if let (Some(at), [before @ .., was]) = (following, &scan.points[..])
					&& let newest = (TrailPoint { position0: at.position0, position1: at.position1, ..*was })
					&& !newest.starts_strip
					&& (was.way(&newest) > 1e-4 || before.last().is_some_and(|last| last.way(&newest) < spacing(&newest, at.time)))
				{
					scan.points.pop();
					scan.pending = Some(newest);
					lay.released = lay.released.min(scan.points.len());
					lay.laid.step(&scan.points, Some(&newest), laying(at.time).texture_length);
				}
			}
			// What came late for a frame before those that are read again: nothing from before the last Clear is there, and the Lifetimes count
			// from their frame on.
			if scan.late[1] <= scan.previous + 1e-6
				&& let Some(cleared) = timeline.last_clear(scan.previous)
			{
				lay.clear_before(&mut scan.points, &mut scan.dropped, cleared);
				scan.pending.take_if(|point| point.time < cleared - 1e-6);
			}
			if scan.late[0] <= scan.previous + 1e-6 {
				// (also for a frame before what is left of the recording: the Lifetimes since the oldest point are there still. No point goes by
				// one from longer ago than any lives.)
				// (one from before the trail was given its attachments changed none of its frames: it is what it began with)
				let late = before(scan.late[0]);
				let follows = |frame| timeline.enabled_at(frame) && min_at(frame) > 0.0 && sample(frame).is_some();
				let began = begun.checked_sub(1).filter(|_| late < begun).map(|last| laying(self.frames[last]).lifetime);
				let late = late.max(begun).max(longest).min(scan.index);
				lay.late(&mut scan.points, scan.pending, &mut scan.dropped, &self.frames[late..scan.index], began, (|frame| laying(frame).lifetime, follows));
			}
			(scan.time, scan.end0, scan.end1, scan.min_length, scan.moved) = (scan.time.min(time), end0, end1, trail.min_length, f32::INFINITY);
		}
		let mut known = f32::NEG_INFINITY;
		let (mut points, mut previous, mut fresh, mut pending, first, mut dropped_before, mut cut_for, mut held_from, mut found, mut lay) = match kept {
			Some(scan)
				if scan.time <= time
					&& scan.stands()
					&& scan.begins(from)
					&& scan.index <= self.frames.len()
					&& scan.attachment0 == trail.attachment0
					&& scan.attachment1 == trail.attachment1
					&& (min_channel.is_some() || scan.min_length.to_bits() == trail.min_length.to_bits())
					&& scan.end0.same(&end0)
					&& scan.end1.same(&end1)
					// (the points it let go of are expired under this Lifetime too; the first change wants what each frame before it
					// cut, which can't be told once a live scene let go of its past)
					&& if laying.is_some() { scan.lay.is_some() } else { scan.lay.is_none() && lifetime <= scan.cut_for } =>
			{
				known = scan.known;
				(scan.points, scan.previous, scan.fresh, scan.pending, scan.index, scan.dropped, scan.cut_for, scan.held_from, scan.found, scan.lay)
			}
			_ => {
				let first = self.frames.partition_point(|&frame| frame < from - 1e-6);
				// (its first frame can change what it had before, too: the last one's before that, or the file's)
				let lay = laying.as_ref().map(|laying| Lay::begun(laying(first.checked_sub(1).map_or(f32::NEG_INFINITY, |last| self.frames[last]))));
				(Vec::new(), f32::NEG_INFINITY, true, None, first, 0.0f32, f32::INFINITY, f32::NEG_INFINITY, (0, None), lay)
			}
		};
		if first == 0 && crate::testing::on() {
			self.trail_full_scans.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
		}
		// what a frame changes of the texture, and the TextureLength it lays new points by
		let lie = |lay: &mut Option<Lay>, points: &mut Vec<TrailPoint>, following: &mut Option<TrailPoint>, dropped: &mut f32, frame: f32| -> f32 {
			let (Some(lay), Some(laying)) = (lay, &laying) else { return 0.0 };
			let now = laying(frame);
			lay.frame(points, following, dropped, frame, now);
			now.texture_length
		};
		let step = |lay: &mut Option<Lay>, points: &[TrailPoint], newest: Option<&TrailPoint>, texture_length: f32| {
			if let Some(lay) = lay {
				lay.step(points, newest, texture_length);
			}
		};
		let mut idx = first;
		while idx < self.frames.len() {
			if crate::testing::on() {
				self.trail_frames_scanned.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
			}
			let frame = self.frames[idx];
			found = (points.len(), pending);
			let texture_length = lie(&mut lay, &mut points, &mut pending, &mut dropped_before, frame);
			// Clear() drops what the trail left so far
			if timeline.cleared_between(previous, frame) {
				points.clear();
				lay.iter_mut().for_each(Lay::clear);
				(pending, found) = (None, (0, None));
				(dropped_before, cut_for) = (0.0, f32::INFINITY);
			}
			previous = frame;
			if !timeline.enabled_at(frame) {
				fresh = true;
				// a disabled trail keeps the point that was following its attachments where it was
				if let Some(point) = pending.take() {
					points.push(point);
				}
				step(&mut lay, &points, None, texture_length);
				// Fast-skip contiguous disabled spans while keeping Clear() state exact.
				let next_idx = match timeline.next_enabled_after(frame) {
					Some(next_on) => idx + 1 + self.frames[idx + 1..].partition_point(|&f| f < next_on - 1e-6),
					None => self.frames.len(),
				};
				if next_idx > idx + 1 {
					let last_skipped = self.frames[next_idx - 1];
					for &frame in self.frames[idx + 1..next_idx].iter().filter(|_| laying.is_some()) {
						let texture_length = lie(&mut lay, &mut points, &mut None, &mut dropped_before, frame);
						step(&mut lay, &points, None, texture_length);
					}
					if timeline.cleared_between(previous, last_skipped) {
						points.clear();
						lay.iter_mut().for_each(Lay::clear);
						(dropped_before, cut_for) = (0.0, f32::INFINITY);
					}
					found = (points.len(), None);
					previous = last_skipped;
				}
				idx = next_idx;
				continue;
			}
			idx += 1;
			// with an attachment out of the world it takes no point, and starts a new strip once both are back
			let Some(mut point) = sample(frame) else {
				fresh = true;
				points.extend(pending.take());
				step(&mut lay, &points, None, texture_length);
				continue;
			};
			if min_at(frame) > 0.0 {
				// the point following the attachments moves with them, or a new one starts there
				let point = match pending.take() {
					Some(following) => TrailPoint { position0: point.position0, position1: point.position1, ..following },
					None => TrailPoint { starts_strip: fresh, ..point },
				};
				fresh = false;
				step(&mut lay, &points, Some(&point), texture_length);
				if point.starts_strip || points.last().is_none_or(|last| last.way(&point) >= spacing(&point, frame)) {
					points.push(point);
				} else {
					pending = Some(point);
				}
				continue;
			}
			// (MinLength 0 from here on: the point that was following the attachments stays where it was)
			points.extend(pending.take());
			// a new point once either attachment moved from the last one
			if !fresh
				&& let Some(last) = points.last()
				&& last.way(&point) < 1e-4
			{
				step(&mut lay, &points, None, texture_length);
				continue;
			}
			point.starts_strip = fresh;
			fresh = false;
			step(&mut lay, &points, Some(&point), texture_length);
			points.push(point);
		}
		if let Some(lay) = &mut lay {
			lay.settle(&mut points, &mut dropped_before);
			let visited = std::mem::take(&mut lay.visited);
			if crate::testing::on() {
				self.trail_changes_kept.store(lay.changes(), std::sync::atomic::Ordering::Relaxed);
				self.trail_points_visited.fetch_add(visited, std::sync::atomic::Ordering::Relaxed);
			}
		}
		// (the history kept for the next frame: these, less what this moment drops below)
		let scanned = points.len();
		// Roblox lets go of the expired points once there are TRAIL_HELD of them (a `lay` has them, as its frames count them by the
		// Lifetime of each)
		let (mut held, mut gone) = (points.partition_point(|point| point.time < held_from), 0);
		for &frame in self.frames[first..].iter().filter(|_| lay.is_none()) {
			while gone < scanned && frame - points[gone].time > lifetime {
				gone += 1;
			}
			if gone >= held + TRAIL_HELD {
				held = gone;
				// (from after the last of those: the frame less a Lifetime can round to its time)
				held_from = points.get(gone).map_or_else(|| points[gone - 1].time.next_up(), |point| point.time);
			}
		}
		points.extend(pending);
		let mut laid_now = lay.as_ref().map_or_else(Laid::default, |lay| lay.at(&points, dropped_before, today));
		// (a tween's Lifetime at a moment between two frames counts for that moment alone)
		let lives = lay.as_ref().map_or_else(Default::default, |lay| lay.lives_at(&points, time, today));
		points.truncate(scanned);
		// the head follows the attachments while enabled, unless the very next grid frame disables or
		// clears the trail (a pooled part parked offscreen on its disable frame must not pull the head
		// partway to the park position at moments just before that frame)
		let stopping = next_frame.is_some_and(|next| !timeline.enabled_at(next) || timeline.cleared_between(previous, next));
		if let Some(mut following) = pending {
			// the point following the attachments is the head, as old as when it was made
			if timeline.enabled_at(time) && !stopping {
				let now = head_at(time);
				following.position0 = now.position0;
				following.position1 = now.position1;
				laid_now.step(&points, Some(&following), today.texture_length);
			}
			points.push(following);
		} else if timeline.enabled_at(time)
			&& !stopping
			&& let Some(last) = points.last()
			&& last.time < time - 1e-6
		{
			let head = head_at(time);
			if last.way(&head) > 1e-4 {
				laid_now.step(&points, Some(&head), today.texture_length);
				points.push(head);
			}
		}
		// points older than Lifetime are gone
		let mut dropped = dropped_before;
		let mut drop_count = 0usize;
		// the last of the history's points dropped here that Roblox needs no more, or the first it still keeps,
		// and the ribbon's length behind it: the history starts there from now on (TrailScan). Its own length to
		// the point after it is not kept: that point may be the head, which moves
		let mut kept_from = (0usize, dropped_before);
		while points.len() - drop_count > 1 && lives.over(drop_count, &points[drop_count], time, lifetime) {
			if drop_count < scanned && laying.is_none() && points[drop_count].time <= held_from {
				kept_from = (drop_count, dropped);
			}
			let gone = &points[drop_count];
			let next = &points[drop_count + 1];
			// (each piece has a texture of its own)
			dropped = if next.starts_strip { 0.0 } else { dropped + gone.way(next) };
			drop_count += 1;
		}
		if kept_from.0 > 0 {
			cut_for = cut_for.min(lifetime);
		}
		let expired = points[..drop_count].iter().enumerate().filter(|(index, point)| lay.as_ref().map_or(point.time >= held_from, |lay| *index >= lay.released));
		trail.expired = lay.iter().flat_map(|lay| &lay.held).chain(expired.map(|(_, point)| point)).fold(None, |around, point| {
			let (low, high) = around.unwrap_or((Vec3::INFINITY, Vec3::NEG_INFINITY));
			Some((low.min(point.position0).min(point.position1), high.max(point.position0).max(point.position1)))
		});
		let mut scan = TrailScan {
			time,
			index: self.frames.len(),
			attachment0: trail.attachment0,
			attachment1: trail.attachment1,
			end0,
			end1,
			min_length: trail.min_length,
			from,
			known,
			previous,
			fresh,
			points: points[kept_from.0..scanned].to_vec(),
			pending,
			dropped: kept_from.1,
			cut_for,
			held_from,
			found: (found.0.saturating_sub(kept_from.0), found.1),
			lay: None,
			by: today,
			channels: self.channels.len(),
			late: [f32::INFINITY; 2],
			moved: f32::INFINITY,
		};
		if drop_count > 0 {
			points.drain(..drop_count);
			laid_now.drop_oldest(drop_count);
		}
		// (also where a `lay` cut those before it already)
		if let Some(first) = points.first_mut() {
			first.starts_strip = true;
		}
		if points.len() == 1 && lives.over(drop_count, &points[0], time, lifetime) {
			points.clear();
			laid_now = Laid::default();
		}
		// (what goes is settled: from here on a point's time says how much of today's Lifetime it has behind it)
		for point in points.iter_mut().filter(|_| laying.is_some()) {
			point.time = lives.drawn(point, time, lifetime);
		}
		let oldest = oldest_within(&points, trail.max_length);
		if oldest > 0 {
			// (only its own piece's)
			let piece = points[1..=oldest].iter().rposition(|point| point.starts_strip).map(|index| index + 1);
			dropped = if piece.is_some() { 0.0 } else { dropped } + points[piece.unwrap_or(0)..=oldest].windows(2).map(|pair| pair[0].way(&pair[1])).sum::<f32>();
			points.drain(..oldest);
			laid_now.drop_oldest(oldest);
			points[0].starts_strip = true;
		}
		trail.points = points;
		trail.time = time;
		trail.dropped_length = dropped;
		trail.laid = laid_now;
		scan.lay = lay;
		scan.known = known.max(scan.needs().unwrap_or(time));
		scan
	}

	/// A beam's TextureSpeed scroll at the moment drawn ([`Resolved::apply_history_timed`]): its scan (`kept`, where it
	/// holds) taken on through the frames not scanned yet, and the texture's offset now. Before the playback first changes
	/// the speed, the beam scrolls at the file's (the channel's initial value): a beam held at TextureSpeed 0 keeps the
	/// scroll it built up, as a Roblox client's does (the scene board's animated-textures beams, held and slowed to
	/// 0.0001 alike). The scroll starts at moment 0, in a recording of play too: a speed a script sets after k
	/// RenderSteppeds finds the texture moved by (k - 1) / 60 s (a Roblox client 0.751, the same beams: k = 10, 30
	/// and 45, speeds 0.5 to 3.3 either way, each TextureMode). A client 0.747's recordings had it a frame less, and
	/// recordings of play started a frame later for it.
	fn beam_scroll(&self, beam: &super::beams::Beam, kept: Option<BeamScan>) -> (BeamScan, f32) {
		self.scan_beam(beam.referent, beam.texture_speed, beam.texture.is_some(), kept, &self.frames, self.time)
	}

	/// Also used before trimming a live recording, including beams with no drawable endpoints.
	fn scan_beam(&self, referent: Ref, speed: f32, textured: bool, kept: Option<BeamScan>, frames: &[f32], time: f32) -> (BeamScan, f32) {
		let empty_timeline = Timeline::default();
		let timeline = self.timelines.get(&referent).unwrap_or(&empty_timeline);
		let speed_channel = self.channel(referent, "TextureSpeed");
		let initial = speed_channel.filter(|_| beam_scroll_kept()).and_then(|channel| channel.initial.as_ref()).and_then(|value| value.as_f64()).map(|value| value as f32);
		let speed_at = |t: f32| -> f32 { speed_channel.and_then(|channel| channel.at_f32(t)).or(initial).unwrap_or(speed) };
		// With the file speed known, a later change does not affect the steps already taken.
		// A parked scan can be older than the prefix that now stands in for discarded channel states.
		let valid = |scan: &BeamScan| scan.time <= time && scan.index <= frames.len() && (initial.is_some() || scan.speed.to_bits() == speed.to_bits());
		let prefix = self.beam_prefixes.get(&referent).copied().filter(valid);
		let scan = kept.filter(valid).filter(|scan| prefix.is_none_or(|old| scan.index >= old.index)).or(prefix);
		let (mut offset, mut previous, mut first) = scan.map_or((0.0f64, None, 0usize), |scan| (scan.offset, scan.previous, scan.index));
		// whether it was on in the frame before (the scan's last one, whose switches may be forgotten)
		let on_before = |index: usize| match scan {
			Some(scan) if scan.index == index => scan.previous.is_some(),
			_ => index > 0 && timeline.enabled_at(frames[index - 1]),
		};
		// nothing before the frame the scroll last starts again in counts, an offset set there neither: while it is off
		// nothing scrolls, and in the frame it is switched on in the scroll starts anyway, from an offset that waits
		let mut until = frames.len();
		while let Some(restart) = self.beam_restart(referent, &timeline.clears, &frames[..until], first) {
			if on_before(restart) && timeline.enabled_at(frames[restart]) {
				(offset, previous, first) = (0.0, None, restart);
				break;
			}
			until = restart;
		}
		// SetTextureOffset does nothing without a texture at the call's frame. Both texture names share one channel.
		let textured_at = |frame| {
			let Some(channel) = self.channel(referent, "TextureContent") else {
				return textured;
			};
			let value = channel.at(frame);
			value.as_ref().or(channel.initial.as_ref()).and_then(|value| value.as_str()).is_some_and(|uri| !uri.trim().is_empty())
		};
		let mut next = if first == 0 { 0 } else { timeline.offsets.partition_point(|(at, _)| *at <= frames[first - 1] + 1e-6) };
		for (index, &frame) in frames.iter().enumerate().skip(first) {
			let from = next;
			while next < timeline.offsets.len() && timeline.offsets[next].0 <= frame + 1e-6 {
				next += 1;
			}
			let put = timeline.offsets[from..next].last();
			if !timeline.enabled_at(frame) {
				// Its scroll ends. An offset set while it is off, or out of the world, waits for the frame it is on in, but a
				// frame in the world that changes anything else of it, its switch too, takes the offset with it.
				if previous.take().is_some() {
					offset = 0.0;
				}
				if let Some(&(_, put)) = put {
					offset = -(put as f64);
				}
				if offset != 0.0 && self.beam_changes(referent, index.checked_sub(1).map_or(frame, |before| frames[before]), frame) {
					offset = 0.0;
				}
				continue;
			}
			let put = put.filter(|_| textured_at(frame));
			if let Some(prev) = previous
				&& frame > prev
			{
				offset += (speed_at(frame) * (frame - prev)) as f64;
			}
			if let Some(&(_, put)) = put {
				offset = -(put as f64);
			}
			previous = Some(frame);
		}
		let scan = BeamScan { time, index: frames.len(), speed, offset, previous };
		// Fractional trailing step from the last grid frame to `time` (not cached in BeamScan).
		let mut final_offset = offset;
		if !timeline.enabled_at(time) {
			final_offset = 0.0;
		} else if let Some(prev) = previous
			&& time > prev
		{
			final_offset += (speed_at(time) * (time - prev)) as f64;
		}
		(scan, final_offset.rem_euclid(1.0) as f32)
	}

	/// Whether a beam in the world at `frame` changes after the frame before it, at `from`: its switch, a property, which
	/// attachments it has, what holds it, or it is back in the world or cleared. Set to what it is already nothing
	/// changes, and neither does a beam whose attachments move.
	fn beam_changes(&self, referent: Ref, from: f32, frame: f32) -> bool {
		// (the steps after `from` by `frame`, each against the one before it; the first of all against `file`)
		fn turns<T: Copy + PartialEq>(steps: &[(f32, T)], file: Option<T>, from: f32, frame: f32) -> bool {
			let through = |t: f32| steps.partition_point(|&(at, _)| at <= t + 1e-6);
			(through(from)..through(frame)).any(|index| index.checked_sub(1).map(|before| steps[before].1).or(file).is_some_and(|before| before != steps[index].1))
		}
		let (own, spans) = match self.out_of_world.get(&referent) {
			Some((raw, spans)) => (Some(raw), spans.as_slice()),
			None => (self.timelines.get(&referent), &[][..]),
		};
		let inside = |t: f32| spans[..spans.partition_point(|&(at, _)| at <= t + 1e-6)].last().is_none_or(|&(_, inside)| inside);
		// (1 and 1.0 are one number)
		let number = |value: &Option<serde_json::Value>| value.as_ref().and_then(|value| value.as_f64());
		let same = |a: &Option<serde_json::Value>, b: &Option<serde_json::Value>| a == b || number(a).is_some_and(|a| number(b) == Some(a));
		if !inside(frame) {
			return false;
		}
		!inside(from)
			|| own.is_some_and(|own| turns(&own.enabled, None, from, frame) || own.clears.iter().any(|&at| at > from + 1e-6 && at <= frame + 1e-6))
			|| ["Attachment0", "Attachment1"].into_iter().filter_map(|name| self.reference_steps(referent, name)).any(|(file, steps)| turns(steps, Some(file), from, frame))
			|| self.parent_by_ref.get(&referent).is_some_and(|&index| turns(&self.parents[index].1, Some(self.homes[index]), from, frame))
			|| BEAM_PROPERTIES.into_iter().filter_map(|name| self.channel(referent, name)).any(|channel| {
				let at = |t: f32| channel.at(t).or_else(|| channel.initial.clone());
				let through = |t: f32| channel.states.partition_point(|&(at, _)| at <= t + 1e-6);
				let mut before = at(from);
				channel.states[through(from)..through(frame)].iter().any(|(_, state)| match state {
					ChannelState::Value { json, .. } => {
						let now = json.clone().or_else(|| channel.initial.clone());
						let turned = !same(&before, &now);
						before = now;
						turned
					}
					_ => true,
				}) || ((channel.tweens || !channel.keyframes.is_empty()) && !same(&at(from), &at(frame)))
			})
	}

	/// The last frame, from the `first` on, in which a beam's scroll starts again at 0: its Attachment0 or Attachment1 is
	/// another than in the frame before (exchanged for one at the same place too, or the two swapped), or a clear falls in
	/// it (the beam or what holds it parented out of the world and back between two frames). A beam is not drawn while an
	/// attachment is none, and starts again where it has it back. Only which attachments they are counts: set to none and
	/// back within a frame, moved to another part, or out of the world for a while they leave the scroll going (a Roblox
	/// client 0.751, r-object#152).
	fn beam_restart(&self, referent: Ref, clears: &[f32], frames: &[f32], first: usize) -> Option<usize> {
		let &last = frames.last()?;
		let frame_of = |at: f32| Some(frames.partition_point(|&frame| frame + 1e-6 < at)).filter(|&index| index >= first.max(1));
		let mut restart = clears[..clears.partition_point(|&at| at <= last + 1e-6)].last().and_then(|&at| frame_of(at));
		for (file, steps) in ["Attachment0", "Attachment1"].into_iter().filter_map(|name| self.reference_steps(referent, name)) {
			let given = |frame: f32| steps.partition_point(|&(at, _)| at <= frame + 1e-6);
			let end = |count: usize| count.checked_sub(1).map_or(file, |index| steps[index].1);
			let mut count = given(last);
			// back from the last step to the last frame that changed the attachment
			while let Some(index) = count.checked_sub(1).and_then(|step| frame_of(steps[step].0)) {
				let before = given(frames[index - 1]);
				if end(before) != end(count) {
					restart = restart.max(Some(index));
					break;
				}
				count = before;
			}
		}
		restart
	}

	/// [`Resolved::apply_history`], returning particle stepping time and evaluated emission substeps
	/// for per-frame reporting.
	pub fn apply_history_timed(&self, document: &Document, scene: &mut Scene) -> HistoryStats {
		let history_start = web_time::Instant::now();
		self.warn_of_unread(scene);
		let time = self.time;
		// the moment drawn
		scene.time = time;
		super::terrain::advance(scene, time);
		// the model is placed at the start, its lights with it
		for light in &mut scene.lights {
			light.placed = true;
		}
		let next_frame = self.grid.get(self.grid.partition_point(|&frame| frame <= time + 1e-6)).copied();
		if let Some(live) = self.live.as_deref() {
			self.trails.lock().retain(|_, scan| {
				scan.place(live.placed_from);
				live.forgot || scan.stands()
			});
		}
		match self.live.as_deref() {
			// a live scene's trails go on from the frame before ([`live_emitters`])
			Some(live) if self.fast => self.live_trails(live, document, &mut scene.trails, next_frame),
			_ => {
				for trail in &mut scene.trails {
					let (end0, end1) = self.trail_ends(document, trail);
					let kept = self.trails.lock().remove(&trail.referent);
					let scan = self.trail_history(document, trail, end0, end1, kept, next_frame);
					self.trails.lock().insert(trail.referent, scan);
				}
			}
		}
		// Both history paths key their caches by seed. Set it before live slots are aligned.
		if !self.emitter_seeds.is_empty() {
			for emitter in &mut scene.particles {
				if let Some(&seed) = emitter.referent.and_then(|id| self.emitter_seeds.get(&id)) {
					emitter.seed = seed;
				}
			}
		}
		if let Some(streams) = self.playback.streams.filter(|_| self.live.is_none()) {
			self.share_streams(document, &scene.particles, streams);
		}
		if let Some(live) = self.live.as_deref() {
			live.mounts.lock().draw(document, &scene.particles);
		}
		// each emitter's particles on every core: what one emits depends on no other
		let particle_start = web_time::Instant::now();
		let before_ms = (particle_start - history_start).as_secs_f64() * 1000.0;
		let particle_substeps = std::sync::atomic::AtomicU64::new(0);
		let play = |emitter: &mut super::particles::ParticleEmitter| {
			let substeps = self.emitter_history(document, emitter, None);
			emitter.born_with = self.born_with(document, emitter);
			if substeps > 0 {
				particle_substeps.fetch_add(substeps, std::sync::atomic::Ordering::Relaxed);
			}
		};
		let mut emitters_kept = 0;
		match self.live.as_deref() {
			// a live scene's emitters go on from the frame before ([`live_emitters`])
			Some(live) if self.fast => {
				let (substeps, kept) = self.live_particles(live, document, &mut scene.particles);
				particle_substeps.fetch_add(substeps, std::sync::atomic::Ordering::Relaxed);
				emitters_kept = kept;
			}
			_ => {
				if crate::par::spread(scene.particles.len(), crate::par::CLIP_EMITTERS) {
					scene.particles.par_iter_mut().for_each(play);
				} else {
					scene.particles.iter_mut().for_each(play);
				}
			}
		}
		let particle_ms = particle_start.elapsed().as_secs_f64() * 1000.0;
		let after_start = web_time::Instant::now();
		// beams: TextureSpeed scrolls the texture frame by frame, each frame by its step times the speed
		// set in that frame, from the frame the beam is enabled in; a disabled beam starts again at 0, as one
		// given another attachment does (beam-scroll: within 0.003 of a repeat in every mode, late, toggle and tween)
		match self.live.as_deref() {
			// a live scene's beams go on from the frame before ([`live_emitters`])
			Some(live) if self.fast => self.live_beams(live, &mut scene.beams),
			_ => {
				for beam in &mut scene.beams {
					let kept = self.beams.lock().get(&beam.referent).copied();
					let (scan, offset) = self.beam_scroll(beam, kept);
					self.beams.lock().insert(beam.referent, scan);
					beam.texture_offset = offset;
				}
			}
		}
		// a client's own GUI over the game's, last of the GUIs (a recording of play: a client's view)
		if !self.live.as_ref().is_some_and(|live| live.no_chrome)
			&& let Some(chrome) = super::chrome::read(document, self, self.device())
		{
			scene.guis.push(super::guis::chrome(chrome));
		}
		HistoryStats { particle_ms, particle_substeps: particle_substeps.load(std::sync::atomic::Ordering::Relaxed), before_ms, after_ms: after_start.elapsed().as_secs_f64() * 1000.0, emitters_kept }
	}
}

/// The command line's forms of playback events (`r-object render` and `r-object video` --set, --tween,
/// --parent). `<path>.<Property>` names a property: the instance path dotted from the file's root
/// (`Lighting.Grade`, `Lighting.*`, `Effect["A.B"]`) and the property last.
pub mod spec {
	use anyhow::{Context, Result, bail};

	use super::{Action, Tween};

	/// A value: true / false, a number, `#rrggbb` (a colour), numbers with commas (a vector, or a
	/// colour 0-1), a JSON array as a playback file writes one (`[0.3, 0, 0.3, 0]` a UDim2, `[[0, 1, 0],
	/// [1, 0, 0]]` a NumberSequence), `initial` (the property's value in the file), else text.
	pub fn value(text: &str) -> serde_json::Value {
		let text = text.trim();
		match text {
			"true" => return serde_json::json!(true),
			"false" => return serde_json::json!(false),
			"initial" => return serde_json::json!({"initial": true}),
			_ => {}
		}
		if let Ok(number) = text.parse::<f64>() {
			return serde_json::json!(number);
		}
		// a playback file's arrays, which the commas below would leave as text ("[0.3" is no number)
		if text.starts_with('[')
			&& let Ok(array @ serde_json::Value::Array(_)) = serde_json::from_str(text)
		{
			return array;
		}
		if let Some(hex) = text.strip_prefix('#')
			&& hex.len() == 6
			&& let Ok(rgb) = u32::from_str_radix(hex, 16)
		{
			return serde_json::json!([((rgb >> 16) & 255) as f64 / 255.0, ((rgb >> 8) & 255) as f64 / 255.0, (rgb & 255) as f64 / 255.0]);
		}
		match text.split(',').map(|part| part.trim().parse::<f64>().ok()).collect::<Option<Vec<f64>>>() {
			Some(numbers) if numbers.len() > 1 => serde_json::json!(numbers),
			_ => serde_json::json!(text),
		}
	}

	/// `<path>.<Property>[+|-]=<value>`: the instance path, the property and the value (with `+=` or
	/// `-=`, added to the property's value then).
	fn assignment(text: &str) -> Result<(String, String, serde_json::Value)> {
		let equals = text.find('=').with_context(|| format!("{text:?}: <path>.<Property>=<value>"))?;
		let (left, right) = (&text[..equals], &text[equals + 1..]);
		let (left, sign) = match left.strip_suffix('+') {
			Some(left) => (left, Some(1.0)),
			None => match left.strip_suffix('-') {
				Some(left) => (left, Some(-1.0)),
				None => (left, None),
			},
		};
		let mut segments = crate::scene::load::path_steps(left)?;
		// (`game.<Property>` names no instance)
		if segments.len() < 2 || segments.len() == 2 && left.trim_start().starts_with("game.") {
			bail!("{text:?}: name the instance and the property, <path>.<Property>");
		}
		let property = segments.pop().unwrap_or_default();
		let value = match sign {
			Some(sign) => serde_json::json!({ "add": scaled(&value(right), sign) }),
			None => value(right),
		};
		let mut target = String::new();
		for segment in &segments {
			crate::scene::load::push_segment(&mut target, segment);
		}
		Ok((target, property, value))
	}

	fn scaled(value: &serde_json::Value, by: f64) -> serde_json::Value {
		match value {
			serde_json::Value::Number(number) => serde_json::json!(number.as_f64().unwrap_or_default() * by),
			serde_json::Value::Array(items) => serde_json::Value::Array(items.iter().map(|item| scaled(item, by)).collect()),
			other => other.clone(),
		}
	}

	/// `text`'s `@<seconds>` at its end, if it has one.
	fn at(text: &str) -> Result<(&str, f32)> {
		match text.rsplit_once('@') {
			Some((rest, seconds)) => Ok((rest, seconds.trim().parse().with_context(|| format!("{text:?}: the seconds after @"))?)),
			None => Ok((text, 0.0)),
		}
	}

	/// `--set <path>.<Property>[+|-]=<value>[@<seconds>]`.
	pub fn set(text: &str) -> Result<Action> {
		let (rest, seconds) = at(text)?;
		let (target, property, value) = assignment(rest)?;
		Ok(Action { at: seconds, target, set: [(property, value)].into(), ..Default::default() })
	}

	/// `--tween <path>.<Property>[+|-]=<value>[@<start>[+<duration>]][:<EasingStyle>][:<EasingDirection>]
	/// [:reverses][:repeat=<n>][:delay=<s>][:class=<Class>]`: TweenService from the property's value
	/// at the start (TweenInfo's 1 s, Quad, Out unless given).
	pub fn tween(text: &str) -> Result<Tween> {
		let mut tokens = text.split(':');
		let head = tokens.next().unwrap_or_default();
		let (rest, timing) = head.rsplit_once('@').unwrap_or((head, ""));
		let (target, property, to) = assignment(rest)?;
		let mut tween = Tween { target, property, to: Some(to), duration: 1.0, ..Default::default() };
		if !timing.is_empty() {
			let (start, duration) = timing.split_once('+').unwrap_or((timing, ""));
			tween.at = start.trim().parse().with_context(|| format!("{text:?}: the start after @"))?;
			if !duration.is_empty() {
				tween.duration = duration.trim().parse().with_context(|| format!("{text:?}: the duration after +"))?;
			}
		}
		const STYLES: [&str; 11] = ["Linear", "Sine", "Quad", "Cubic", "Quart", "Quint", "Exponential", "Circular", "Back", "Elastic", "Bounce"];
		for token in tokens.map(str::trim).filter(|token| !token.is_empty()) {
			let (key, setting) = token.split_once('=').unwrap_or((token, ""));
			match (key.to_ascii_lowercase().as_str(), setting) {
				("in", "") => tween.direction = Some("In".into()),
				("out", "") => tween.direction = Some("Out".into()),
				("inout", "") => tween.direction = Some("InOut".into()),
				("reverses", "") => tween.reverses = true,
				("repeat", count) => tween.repeat_count = count.trim().parse().with_context(|| format!("{text:?}: repeat=<times again, -1 for ever>"))?,
				("delay", seconds) => tween.delay = seconds.trim().parse().with_context(|| format!("{text:?}: delay=<seconds>"))?,
				("class", class) if !class.is_empty() => tween.class = Some(class.trim().to_string()),
				(style, "") if STYLES.iter().any(|name| name.eq_ignore_ascii_case(style)) => tween.easing = STYLES.iter().find(|name| name.eq_ignore_ascii_case(style)).map(|name| name.to_string()),
				_ => bail!("{text:?}: {token:?} is not an easing style ({}), a direction (In, Out, InOut), reverses, repeat=<n>, delay=<s> or class=<Class>", STYLES.join(", ")),
			}
		}
		Ok(tween)
	}

	/// `--parent <path>=<new parent path>[@<seconds>]` ("" or nil: out of the world).
	pub fn parent(text: &str) -> Result<Action> {
		let (rest, seconds) = at(text)?;
		let (target, parent) = rest.split_once('=').with_context(|| format!("{text:?}: <path>=<new parent path>[@<seconds>]"))?;
		Ok(Action { at: seconds, target: crate::scene::load::trim_path(target).to_string(), parent: Some(crate::scene::load::trim_path(parent).to_string()), ..Default::default() })
	}
}


#[cfg(test)]
mod look_tests {
	use super::*;

	/// However many effects a class-filtered action sends to one deep Folder, and to another beside it, what is above them is looked at once.
	#[test]
	fn many_effects_sent_to_one_folder_ask_once_what_is_above_it() {
		use crate::scene::build::ModelBuilder;
		use rbx_dom_weak::InstanceBuilder;
		for (effects, depth) in [(10, 1000), (1000, 1000), (1000, 10)] {
			let mut model = ModelBuilder::new("Deep");
			let store = model.child(model.model, InstanceBuilder::new("Folder").with_name("Store"));
			for _ in 0..effects {
				model.child(store, InstanceBuilder::new("BlurEffect"));
			}
			let mut at = model.model;
			for level in 0..depth {
				at = model.child(at, InstanceBuilder::new("Folder").with_name(format!("Level{level}")));
			}
			for name in ["First", "Second"] {
				model.child(at, InstanceBuilder::new("Folder").with_name(name));
			}
			let document = model.into_document();
			let deepest = (0..depth).map(|level| format!("Level{level}.")).collect::<String>();
			let playback: Playback = serde_json::from_value(serde_json::json!({"actions": [
				{"at": 1, "target": "Deep.Store", "class": "BlurEffect", "parent": format!("Deep.{deepest}First")},
				{"at": 2, "target": "Deep.Store", "class": "BlurEffect", "parent": format!("Deep.{deepest}Second")},
			]})).unwrap();
			let resolved = playback.resolve(&document).unwrap();
			assert_eq!(resolved.parents.len(), effects, "each effect moves");
			let before = GUI_STEPS.get();
			assert!(resolved.changes_only_lighting(&document));
			let steps = GUI_STEPS.get() - before;
			// (the effects, the levels, and the two Folders, the Store, the model and what holds it)
			assert!((effects + depth..=effects + depth + 6).contains(&steps), "{effects} effects to {depth} levels: {steps} steps");
		}
	}
}

#[cfg(test)]
mod switch_tests {
	use super::*;
	use rbx_dom_weak::{InstanceBuilder, WeakDom};
	use serde_json::json;

	#[test]
	fn an_emitter_enters_with_its_parked_model() {
		let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
		let root = dom.root_ref();
		let workspace = dom.insert(root, InstanceBuilder::new("Workspace"));
		let storage = dom.insert(root, InstanceBuilder::new("ReplicatedStorage"));
		let model = dom.insert(storage, InstanceBuilder::new("Model"));
		let part = dom.insert(model, InstanceBuilder::new("Part"));
		let emitter = dom.insert(part, InstanceBuilder::new("ParticleEmitter"));
		let document = Document::new(dom);
		let moves = [(model, vec![(0.5, workspace), (1.0, storage)])];
		let spans = world_spans(&document, &moves, 0.0, std::iter::once(emitter));
		assert_eq!(spans, vec![(emitter, vec![(0.0, false), (0.5, true), (1.0, false)])]);
	}

	fn one_at_a_time(actions: &[Action], document: &Document, grid: &[f32]) -> Result<StateEvents> {
		let paths = Paths::new(document);
		let mut state = StateEvents::default();
		for (index, action) in actions.iter().enumerate() {
			state.unread.reading(Some(index));
			state.add(action, document, &paths, grid, None, None)?;
		}
		state.unread.reading(None);
		Ok(state)
	}

	fn set((at, event): &(f32, Event)) -> (u32, &serde_json::Value, Option<Facet>) {
		match event {
			Event::Set(value, facet) => (at.to_bits(), value, *facet),
			Event::Tween(_) => panic!("a tween before tweens were read"),
		}
	}

	/// Compare before sorting or taking the last value at a time, so that even a repeated write counts.
	#[test]
	fn repeated_switches_keep_every_write_in_order() {
		let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
		let rack = dom.insert(dom.root_ref(), InstanceBuilder::new("Model").with_name("Rack"));
		let post = || InstanceBuilder::new("TrussPart").with_name("Post")
			.with_child(InstanceBuilder::new("Fire").with_property("Enabled", false))
			.with_child(InstanceBuilder::new("Smoke"));
		let first = dom.insert(rack, post());
		dom.insert(rack, post());
		let mut document = Document::new(dom);
		// The empty target reaches the first post's effects twice, once through the rack.
		document.roots.push(first);
		let grid = [0.0, 0.25, 1.0];
		let together = |actions: &[Action]| StateEvents::from_actions(actions, &document, &Paths::new(&document), &grid);
		let mut actions: Vec<Action> = serde_json::from_value(json!([
			{"at":0.9, "target":"", "enabled":false},
			{"at":0.9, "target":"", "enabled":false},
			{"at":0.250009, "target":"", "enabled":true},
			{"at":0.250011, "target":"", "enabled":false},
			{"target":"Rack.Post", "enabled":false},
			{"target":"Rack.Post", "class":"Fire", "enabled":true},
			{"target":"Rack.Post", "class":"Beam", "enabled":true},
			{"target":"Rack.Post", "class":"Beam", "enabled":false},
			{"target":"Rack.Post", "enabled":false, "parent":""},
			{"target":"Rack.Post", "enabled":true, "set":{"Position":[1,2,3], "Style":{"add":"bad"}}},
			{"target":"Rack", "enabled":false},
			{"target":"Rack", "enabled":true, "set":{"PrimaryPart":"Rack.Post"}},
			{"at":0.2, "target":"Rack.*.Fire", "enabled":false},
			{"at":0.2, "target":"Rack.*.Fire", "enabled":true, "set":{"Enabled":false}},
			{"at":0.21, "target":"Rack.Post", "class":"Fire", "enabled":false},
			{"at":0.25, "target":"Rack.Post", "enabled":true, "timeScale":0.5}
		])).unwrap();
		// Revisit the same paths after channels have been added to the state.
		for _ in 0..5 {
			actions.extend_from_within(..);
		}
		// Start with the overlapping roots, a class filter or a wildcard so each can be reused
		// before the saved lists have filled up.
		for first in ["", "Rack.Post", "Rack.*.Fire"] {
			let start = actions.iter().position(|a| a.target == first).unwrap();
			actions.rotate_left(start);
			let mut expected = one_at_a_time(&actions, &document, &grid).unwrap();
			let mut actual = together(&actions).unwrap();
			assert!(!expected.refs.is_empty() && !expected.parents.is_empty());
			assert_eq!(actual.known, expected.known);
			assert_eq!(actual.parents, expected.parents);
			assert_eq!(actual.parent_by_ref, expected.parent_by_ref);
			assert_eq!(actual.refs, expected.refs);
			assert_eq!(actual.ref_by_key, expected.ref_by_key);
			assert_eq!(actual.channels.len(), expected.channels.len());
			for (a, b) in actual.channels.iter().zip(&expected.channels) {
				assert_eq!((a.referent, a.property, a.alias, a.integer_id, a.brick_color, &a.initial), (b.referent, b.property, b.alias, b.integer_id, b.brick_color, &b.initial));
				assert_eq!(a.events.len(), b.events.len());
				for (i, (left, right)) in a.events.iter().zip(&b.events).enumerate() {
					assert_eq!(set(left), set(right), "{:?}.{}, event {i}", a.referent, a.property);
				}
				assert!(a.keyframes.is_empty() && a.sorted_keyframes.is_empty() && a.states.is_empty() && a.done == 0 && !a.tweens);
			}
			expected.unread.settle();
			actual.unread.settle();
			assert!(!expected.unread.lines().is_empty());
			assert_eq!(actual.unread.lines(), expected.unread.lines());
			let kept: Vec<_> = actions.iter().enumerate().map(|(i, a)| (!a.set.contains_key("Style")).then_some(i)).collect();
			actual.unread.forgot(&kept);
			assert!(actual.unread.lines().is_empty());
		}

		for bad in [
			json!({"target":"Rack.Missing", "enabled":true}),
			json!({"target":"Rack", "enabled":true, "parent":"Rack.Post"}),
			json!({"target":"Rack.Post", "enabled":true, "set":{"Position":2}}),
		] {
			actions.push(serde_json::from_value(bad).unwrap());
			let error = one_at_a_time(&actions, &document, &grid).err().unwrap();
			assert_eq!(format!("{:#}", together(&actions).err().unwrap()), format!("{error:#}"));
			actions.pop();
		}
	}
}

#[cfg(test)]
mod skewed_cframes {
	use super::*;

	/// A window camera's skewed CFrame tweened from key to key stays skewed: its numbers are lerped,
	/// where an upright CFrame's rotation is slerped (which squares the axes).
	#[test]
	fn a_skewed_cframe_tween_keeps_its_skew() {
		let a = serde_json::json!([1.0, 2.0, 3.0, -0.85, 0.0, 0.0, 0.0, 0.75, 0.0, -0.014, -0.11, -1.0]);
		let b = serde_json::json!([3.0, 2.0, 3.0, -0.71, 0.0, 0.0, 0.0, 0.65, 0.0, -0.005, -0.09, -1.0]);
		let numbers = |value: &serde_json::Value| -> Vec<f64> { value.as_array().unwrap().iter().map(|n| n.as_f64().unwrap()).collect() };
		assert_eq!(numbers(&lerp_value(&a, &b, 0.0)), numbers(&a));
		let half = numbers(&lerp_value(&a, &b, 0.5));
		assert!((half[3] + 0.78).abs() < 1e-6 && (half[7] - 0.7).abs() < 1e-6 && (half[0] - 2.0).abs() < 1e-6, "{half:?}");
		let upright = serde_json::json!([0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
		assert!(!skewed(&affine(&numbers(&upright).iter().map(|&n| n as f32).collect::<Vec<_>>(), Affine3A::IDENTITY).unwrap()));
		assert!(skewed(&affine(&numbers(&a).iter().map(|&n| n as f32).collect::<Vec<_>>(), Affine3A::IDENTITY).unwrap()));
	}
}

/// Which of its instance's emitters this is, for what its history keeps from moment to moment: a legacy effect draws
/// several, told apart by the system's name at the end of their path (FNV-1a), and a ParticleEmitter is the only one. The
/// rest of the path changes where the playback parents the instance elsewhere, while its history goes on.
fn system_key(emitter: &super::particles::ParticleEmitter) -> u64 {
	if emitter.mount.is_none() { 0 } else { system_named(system_name(emitter)) }
}

fn system_name(emitter: &super::particles::ParticleEmitter) -> &str {
	emitter.path.rsplit('#').next().unwrap_or_default()
}

fn system_named(name: &str) -> u64 {
	name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x100_0000_01b3))
}

/// The timeline of an effect the playback takes out of the world and back (`spans`: [`world_spans`]), from `raw`, the one
/// it would have in the world throughout.
fn out_of_world_timeline(raw: &Timeline, spans: &[(f32, bool)], explosion: bool, start: f32) -> Timeline {
	visited(raw.lens().iter().sum::<usize>() + raw.time_curve.knots.len() + raw.spawn_curve.knots.len() + spans.len());
	let moved = raw.clone().in_world(spans);
	if explosion { moved.goes_off_entering(spans) } else { moved }.sorted(start)
}


#[cfg(test)]
mod nonfinite_tests {
	use super::*;
	use rbx_dom_weak::types::{Color3, UDim, UDim2, Vector2};
	use rbx_dom_weak::{InstanceBuilder, WeakDom, ustr};

	/// A ScreenGui's box with a corner, stroke, padding and scale, a child, a label, a list and a 3D part.
	fn gui() -> Document {
		let none = UDim::new(0.0, 0);
		let frame = |name: &str| {
			InstanceBuilder::new("Frame")
				.with_name(name)
				.with_property("Position", UDim2::new(UDim::new(0.0, 20), UDim::new(0.0, 20)))
				.with_property("Size", UDim2::new(UDim::new(0.0, 60), UDim::new(0.0, 40)))
				.with_property("AnchorPoint", Vector2::new(0.0, 0.0))
				.with_property("Rotation", 0.0f32)
				.with_property("BackgroundTransparency", 0.0f32)
				.with_property("BackgroundColor3", Color3::new(1.0, 0.0, 0.0))
				.with_property("Visible", true)
		};
		let item = |name: &str| {
			InstanceBuilder::new("Frame")
				.with_name(name)
				.with_property("Size", UDim2::new(UDim::new(0.0, 16), UDim::new(0.0, 30)))
				.with_property("Rotation", 0.0f32)
				.with_property("Visible", true)
		};
		let padding = InstanceBuilder::new("UIPadding")
			.with_property("PaddingLeft", none)
			.with_property("PaddingRight", none)
			.with_property("PaddingTop", none)
			.with_property("PaddingBottom", none);
		let screen = InstanceBuilder::new("ScreenGui")
			.with_name("G")
			.with_child(
				frame("Box")
					.with_child(InstanceBuilder::new("UICorner").with_property("CornerRadius", UDim::new(0.0, 4)))
					.with_child(InstanceBuilder::new("UIStroke").with_property("Thickness", 2.0f32).with_property("Enabled", true))
					.with_child(padding)
					.with_child(InstanceBuilder::new("UIScale").with_property("Scale", 1.0f32))
					.with_child(frame("Child")),
			)
			.with_child(InstanceBuilder::new("TextLabel").with_name("Label").with_property("Text", "x").with_property("TextTransparency", 0.0f32))
			.with_child(frame("List").with_child(InstanceBuilder::new("UIListLayout").with_property("Padding", none)).with_child(item("A")).with_child(item("B")));
		let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
		let root = dom.root_ref();
		let service = dom.insert(root, InstanceBuilder::new("StarterGui"));
		dom.insert(service, screen);
		let workspace = dom.insert(root, InstanceBuilder::new("Workspace"));
		dom.insert(workspace, InstanceBuilder::new("Part").with_property("Transparency", 0.25f32));
		Document::new(dom)
	}

	/// The instance at a dotted path, each step a name or a class.
	fn found(dom: &WeakDom, path: &str) -> Ref {
		path.split('.').fold(dom.root_ref(), |at, name| {
			let children = dom.get_by_ref(at).unwrap().children();
			*children.iter().find(|&&child| dom.get_by_ref(child).is_some_and(|child| child.name == name || child.class == name)).unwrap_or_else(|| panic!("{path}"))
		})
	}

	fn held<'a>(dom: &'a WeakDom, path: &str, property: &str) -> &'a Variant {
		dom.get_by_ref(found(dom, path)).unwrap().properties.get(&ustr(property)).unwrap_or_else(|| panic!("{path}.{property}"))
	}

	/// The document after one set, its GUI's copy as r-interface takes it, and whether that copy was rewritten.
	fn played(target: &str, property: &str, value: serde_json::Value) -> (Document, WeakDom, bool) {
		let mut document = gui();
		let playback: Playback = serde_json::from_value(serde_json::json!({
			"time": 1.0,
			"actions": [{"at": 0.5, "target": target, "set": {property: value}}],
		}))
		.unwrap();
		let _undo = playback.resolve(&document).unwrap().apply_state(&mut document).unwrap();
		let screen = found(&document.dom, "StarterGui.G");
		let mut copy = WeakDom::new(InstanceBuilder::new("DataModel"));
		let clone = document.dom.clone_into_external(screen, &mut copy);
		let root = copy.root_ref();
		copy.transfer_within(clone, root);
		let rewritten = crate::scene::nonfinite::sanitize_gui(&mut copy, clone);
		// (paths into the copy start at the ScreenGui, under its own model)
		let service = copy.insert(root, InstanceBuilder::new("StarterGui"));
		copy.transfer_within(clone, service);
		(document, copy, rewritten)
	}

	const BOX: &str = "StarterGui.G.Box";

	fn hidden(copy: &WeakDom, path: &str) -> bool {
		*held(copy, path, "Visible") == Variant::Bool(false)
	}

	/// One recording per measured case: a Position, Size, AnchorPoint, Rotation or UIScale that is
	/// not finite draws nothing of the object.
	#[test]
	fn an_object_with_no_place_is_not_drawn() {
		for (target, property, value) in [
			(BOX, "Position", serde_json::json!(["nan", 20, 0, 20])),
			(BOX, "Position", serde_json::json!(["inf", 20, 0, 20])),
			(BOX, "Size", serde_json::json!(["nan", 60, 0, 40])),
			(BOX, "Size", serde_json::json!([0, 60, "-inf", 40])),
			(BOX, "AnchorPoint", serde_json::json!(["nan", 0])),
			(BOX, "Rotation", serde_json::json!("nan")),
			(BOX, "Rotation", serde_json::json!("inf")),
			("StarterGui.G.Box.UIScale", "Scale", serde_json::json!("nan")),
		] {
			let (_, copy, rewritten) = played(target, property, value.clone());
			assert!(rewritten && hidden(&copy, BOX), "{property} {value}");
		}
		let (_, copy, _) = played(BOX, "AnchorPoint", serde_json::json!(["inf", "-inf"]));
		assert_eq!(*held(&copy, BOX, "AnchorPoint"), Variant::Vector2(Vector2::new(1.0, 0.0)));
		let (_, copy, _) = played("StarterGui.G.Box.UIScale", "Scale", serde_json::json!("inf"));
		assert_eq!(*held(&copy, "StarterGui.G.Box.UIScale", "Scale"), Variant::Float32(1000.0));
	}

	#[test]
	fn a_bad_background_stroke_and_corner_draw_as_a_client_draws_them() {
		let (_, copy, _) = played(BOX, "BackgroundTransparency", serde_json::json!("nan"));
		assert_eq!(*held(&copy, BOX, "BackgroundTransparency"), Variant::Float32(1.0));
		assert!(!hidden(&copy, BOX), "what it holds still draws");
		let (_, copy, _) = played(BOX, "BackgroundTransparency", serde_json::json!("-inf"));
		assert_eq!(*held(&copy, BOX, "BackgroundTransparency"), Variant::Float32(0.0));
		let (_, copy, _) = played(BOX, "BackgroundColor3", serde_json::json!(["nan", 0.5, "inf"]));
		assert_eq!(*held(&copy, BOX, "BackgroundColor3"), Variant::Color3(Color3::new(0.0, 0.5, 0.0)));
		for (value, radius) in [("nan", 1.0), ("inf", 1.0), ("-inf", 0.0)] {
			let (_, copy, _) = played("StarterGui.G.Box.UICorner", "CornerRadius", serde_json::json!([value, 0]));
			assert_eq!(*held(&copy, "StarterGui.G.Box.UICorner", "CornerRadius"), Variant::UDim(UDim::new(radius, 0)), "{value}");
		}
		for value in ["nan", "inf", "-inf"] {
			let (_, copy, _) = played("StarterGui.G.Box.UIStroke", "Thickness", serde_json::json!(value));
			assert_eq!(*held(&copy, "StarterGui.G.Box.UIStroke", "Enabled"), Variant::Bool(false), "{value}");
		}
		let (_, copy, _) = played("StarterGui.G.Label", "TextTransparency", serde_json::json!("-inf"));
		assert_eq!(*held(&copy, "StarterGui.G.Label", "TextTransparency"), Variant::Float32(1.0));
	}

	#[test]
	fn a_nan_left_or_top_padding_pads_by_the_parents_size() {
		const PADDING: &str = "StarterGui.G.Box.UIPadding";
		for side in ["PaddingLeft", "PaddingTop"] {
			let (_, copy, _) = played(PADDING, side, serde_json::json!(["nan", 0]));
			assert_eq!(*held(&copy, PADDING, side), Variant::UDim(UDim::new(1.0, 0)), "{side}");
			assert!(!hidden(&copy, "StarterGui.G.Box.Child"));
		}
		for (side, value) in [("PaddingRight", "nan"), ("PaddingBottom", "nan"), ("PaddingLeft", "inf"), ("PaddingTop", "-inf"), ("PaddingRight", "inf")] {
			let (_, copy, _) = played(PADDING, side, serde_json::json!([value, 0]));
			assert!(hidden(&copy, "StarterGui.G.Box.Child") && !hidden(&copy, BOX), "{side} {value}");
		}
	}

	#[test]
	fn a_list_item_with_no_size_takes_the_whole_list_with_it() {
		for (target, property, value) in [
			("StarterGui.G.List.A", "Size", serde_json::json!(["nan", 16, 0, 30])),
			("StarterGui.G.List.UIListLayout", "Padding", serde_json::json!(["nan", 0])),
		] {
			let (_, copy, _) = played(target, property, value);
			let list = "StarterGui.G.List";
			assert!(hidden(&copy, "StarterGui.G.List.A") && hidden(&copy, "StarterGui.G.List.B") && !hidden(&copy, list), "{property}");
		}
		let (_, copy, _) = played("StarterGui.G.List.A", "Rotation", serde_json::json!("nan"));
		assert!(!hidden(&copy, "StarterGui.G.List.A"), "a list's item with a bad rotation still draws");
	}

	/// The 3D scene keeps the value it had, a camera's field of view is clamped as Roblox clamps it
	/// (a NaN holds the one before),
	/// text stays text, and a playback of plain numbers is as before.
	#[test]
	fn only_gui_instances_take_them_and_numbers_are_as_before() {
		let (document, _, rewritten) = played("Workspace.Part", "Transparency", serde_json::json!("nan"));
		assert_eq!(*held(&document.dom, "Workspace.Part", "Transparency"), Variant::Float32(0.25));
		assert!(!rewritten);
		let (document, _, rewritten) = played("StarterGui.G.Label", "Text", serde_json::json!("nan"));
		assert_eq!(*held(&document.dom, "StarterGui.G.Label", "Text"), Variant::String("nan".into()));
		assert!(!rewritten);
		let (document, copy, rewritten) = played(BOX, "BackgroundTransparency", serde_json::json!(0.5));
		assert_eq!(*held(&document.dom, BOX, "BackgroundTransparency"), Variant::Float32(0.5));
		assert_eq!(*held(&copy, BOX, "BackgroundTransparency"), Variant::Float32(0.5));
		assert!(!rewritten);
		let key = r#""cframe":[0,0,0,1,0,0,0,1,0,0,0,1]"#;
		let text = format!(r#"[{{"at":0,{key},"fov":"nan"}},{{"at":1,{key},"fov":"inf"}},{{"at":2,{key},"fov":"-inf"}},{{"at":3,{key},"fov":55}},{{"at":4,{key}}}]"#);
		let keys: Vec<crate::video::CameraKey> = serde_json::from_str(&text).unwrap();
		let (keys, _) = crate::video::normalize_camera_track(keys, true);
		assert_eq!(keys.iter().map(|key| key.fov).collect::<Vec<_>>(), [70.0, 120.0, 1.0, 55.0, 70.0]);
	}
}

#[cfg(test)]
mod rate_tests {
	use super::*;

	/// The rule as it reads: 1 comes off the count, and a particle leaves, for as long as it is past a whole one.
	fn one_by_one(mut count: f64) -> (u64, f64) {
		let mut emitted = 0;
		while count > 1.0 + RATE_WHOLE {
			count -= 1.0;
			emitted += 1;
		}
		(emitted, count)
	}

	/// [`RateScan::step`] of an emitter that is on all along, each particle taken off the count and listed by itself.
	#[allow(clippy::too_many_arguments)]
	fn step_one_by_one(scan: &mut RateScan, frames: &[f32], timeline: &Timeline, now: f32, longest: f32, rate: f64, monotonic: bool, mut direct: impl FnMut(f32, f32, f32, u64)) {
		while scan.live.front().is_some_and(|birth| (now - birth.pt).max(0.0) > longest) {
			scan.live.pop_front();
		}
		scan.capped = false;
		for &frame in &frames[scan.index..] {
			let cur_s = timeline.spawn_time(0.0, frame);
			if let Some(previous) = scan.previous {
				let (counted, rest) = emission_step(cur_s - timeline.spawn_time(0.0, previous), frame - previous);
				scan.accumulated += rate * (scan.deferred + counted);
				scan.deferred = rest;
				let pt = timeline.particle_time(0.0, frame);
				while scan.accumulated > 1.0 + RATE_WHOLE {
					scan.accumulated -= 1.0;
					scan.stream += 1;
					if (now - pt).max(0.0) <= longest {
						if monotonic && !scan.capped {
							if scan.live.len() < RATE_HELD {
								scan.live.push_back(RateBirth { frame, pt, cur_s, stream: scan.stream });
							} else {
								scan.capped = true;
							}
						} else if !monotonic {
							direct(frame, pt, cur_s, scan.stream);
						}
					}
				}
			}
			scan.previous = Some(frame);
		}
		scan.index = frames.len();
	}

	/// Everything a scan holds, by its bits, its births last.
	type Held = (u64, u64, Option<u32>, u64, bool, Vec<(u32, u32, u32, u64)>);
	fn held(scan: &RateScan) -> Held {
		let births = scan.live.iter().map(|birth| (birth.frame.to_bits(), birth.pt.to_bits(), birth.cur_s.to_bits(), birth.stream)).collect();
		(scan.accumulated.to_bits(), scan.deferred.to_bits(), scan.previous.map(f32::to_bits), scan.stream, scan.capped, births)
	}

	#[test]
	fn whole_particles_leave_a_count_as_one_by_one() {
		let mut counts = vec![0.0, -3.5, 1.0, 1.0 + RATE_WHOLE, 2.0, 2.0 + RATE_WHOLE, f64::MIN_POSITIVE];
		for whole in [1.0f64, 2.0, 3.0, 7.0, 64.0, 1000.0, 65_536.0, 1_000_000.0] {
			for past in [0.0, 1e-12, 0.9e-9, 1e-9, 1.1e-9, 1e-7, 0.25, 1.0 / 3.0, 0.5, 0.999_999_999, 0.999_999_999_5] {
				counts.extend([whole + past, (whole + past).next_up(), (whole + past).next_down()]);
			}
		}
		counts.extend((1..4000).map(|at| at as f64 * 0.137 * (at % 13) as f64));
		for count in counts {
			let (emitted, left) = whole_particles(count);
			let (expected, kept) = one_by_one(count);
			assert_eq!((emitted, left.to_bits()), (expected, kept.to_bits()), "{count}");
		}
	}

	/// Far past what can be taken off one by one: the count is still split exactly, up to 2^53, and is 2^53 from there on.
	#[test]
	fn a_huge_count_leaves_a_whole_particle_or_less() {
		let most = (1u64 << 53) as f64;
		for count in [4.0e11 + 0.25, 1e15 + 0.5, most - 1.0] {
			let (emitted, left) = whole_particles(count);
			assert!(left > 0.0 && left <= 1.0 + RATE_WHOLE, "{count} leaves {left}");
			assert_eq!(emitted as f64 + left, count);
		}
		for count in [most, most * 2.0, 1e30, f64::MAX, f64::INFINITY] {
			assert_eq!(whole_particles(count), ((1 << 53) - 1, 1.0), "{count}");
		}
		assert_eq!(whole_particles(f64::NAN).0, 0);
	}

	// Only the first step is in view. Its first 1/60 s gives a third of a
	// particle at Rate 20. A long step also gives 3/60 s on the next frame.
	#[test]
	fn a_turn_away_counts_only_excess_from_the_last_visible_step() {
		for (first, expected) in [(1.0 / 60.0, vec![]), (0.125, vec![0.25f32])] {
			let frames = [0.0, first, 0.25, 0.375];
			let base = Timeline { enabled: vec![(0.0, true)], ..Default::default() };
			let timeline = Timeline::watched(&base, &[(0.0, 1.0), (first, 0.0)], &frames, None, 0.0);
			let mut scan = RateScan::new(0.0, 20.0, Longest::file(3.0));
			scan.step(&frames, |_| 1.0, &timeline, 0.0, frames[3], f32::NEG_INFINITY, Longest::file(3.0), Rates { channel: None, file: 20.0 }, true, |_, _, _, _| unreachable!());
			assert_eq!(scan.live.iter().map(|birth| birth.frame).collect::<Vec<_>>(), expected);
			assert!((scan.accumulated - 1.0 / 3.0).abs() < 1e-9);
			assert_eq!(scan.deferred, 0.0);
		}
	}

	// A Clear on either boundary or inside a skipped disabled span must not
	// let the old stream start its next run partway to its first particle.
	#[test]
	fn a_cleared_disabled_gap_restarts_a_constant_rate() {
		let frames: Vec<_> = (0..=24).map(|i| i as f32 / 60.0).collect();
		for clear in [15, 18, 21] {
			let timeline = Timeline {
				enabled: vec![(0.0, true), (frames[15], false), (frames[21], true)],
				clears: vec![frames[clear]],
				..Default::default()
			};
			for ends in [vec![24], vec![15, 19, 21, 24]] {
				let mut scan = RateScan::new(0.0, 11.0, Longest::file(3.0));
				for end in ends {
					let now = frames[end];
					let cleared = timeline.last_clear(now).unwrap_or(f32::NEG_INFINITY);
					scan.step(&frames[..=end], |_| 1.0, &timeline, 0.0, now, cleared, Longest::file(3.0), Rates { channel: None, file: 11.0 }, true, |_, _, _, _| unreachable!());
				}
				assert!(scan.live.is_empty());
				assert!((scan.accumulated - 33.0 / 60.0).abs() < 1e-8);
			}
		}
	}

	#[test]
	fn crowding_leaves_two_births_a_second_in_a_small_stream() {
		let frames: Vec<_> = (0..=216).map(|i| i as f32 / 60.0).collect();
		let timeline = Timeline { enabled: vec![(0.0, true)], ..Default::default() };
		// 3.6 seconds beside fifty 80/s streams at 40 studs at level 1 (notes/cost.md, Effects).
		for (rate, expected) in [(0.0, 0), (0.5, 1), (1.0, 3), (1.75, 6), (2.0, 7), (4.0, 7), (8.0, 7), (12.0, 8), (24.0, 17)] {
			let mut scan = RateScan::new(0.0, rate, Longest::file(0.06));
			scan.step(&frames, |_| 0.2, &timeline, 0.0, 3.6, f32::NEG_INFINITY, Longest::file(0.06), Rates { channel: None, file: rate }, true, |_, _, _, _| unreachable!());
			assert_eq!(scan.stream, expected, "rate {rate}");
		}
	}

	// Studio 0.751, 60/s, 1.55 s life, 48 frames looking down, 48 in or out of view, then 24 down.
	// The last seven return samples implied 94 / 45 / 20 particles (continuous / away / Clear).
	// The capture missed its growth control. Pin the deterministic grid here, not the noisy counters.
	#[test]
	fn a_camera_turn_stops_births_but_leaves_the_stock_ageing() {
		let frames: Vec<_> = (0..=120).map(|i| i as f32 / 60.0).collect();
		let down = [(0.0, 1.0)];
		let away = [(0.0, 1.0), (frames[48], 0.0), (frames[96], 1.0)];
		let stock = |view: &[(f32, f32)], clears: Vec<f32>| {
			let base = Timeline { enabled: vec![(0.0, true)], clears, ..Default::default() };
			let timeline = Timeline::watched(&base, view, &frames, None, 0.0);
			let mut scan = RateScan::new(0.0, 60.0, Longest::file(1.55));
			let mut counts = Vec::new();
			for index in [45, 93, 114, 115, 116, 117, 118, 119, 120] {
				let now = timeline.particle_time(0.0, frames[index]);
				let cleared = timeline.last_clear(frames[index]).unwrap_or(f32::NEG_INFINITY);
				scan.step(&frames[..=index], |_| 1.0, &timeline, 0.0, now, cleared, Longest::file(1.55), Rates { channel: None, file: 60.0 }, true, |_, _, _, _| unreachable!());
				counts.push(scan.live.iter().filter(|birth| !expired(now - birth.pt, now - birth.cur_s, 1.55)).count());
			}
			counts
		};
		// At frame 93 the away stock is still alive but out of view. Its oldest particles expire on return.
		assert_eq!(stock(&down, vec![]), [44, 92, 93, 93, 93, 93, 93, 93, 93]);
		assert_eq!(stock(&away, vec![]), [44, 47, 45, 45, 45, 45, 45, 45, 45]);
		assert_eq!(stock(&down, vec![frames[97]]), [44, 92, 18, 19, 20, 21, 22, 23, 24]);
	}

	#[test]
	fn a_rate_scan_steps_as_one_by_one() {
		let slowed = Timeline { enabled: vec![(0.0, true)], time_scale: vec![(0.0, 1.0), (0.4, 0.3)], spawn_scale: vec![(0.0, 1.0), (0.4, 0.3)], ..Default::default() };
		let steady = Timeline { enabled: vec![(0.0, true)], ..Default::default() };
		for (timeline, gap) in [&steady, &slowed].into_iter().flat_map(|timeline| [0.004f32, 1.0 / 60.0, 0.022, 0.5, 7.0, 300.0].map(|gap| (timeline, gap))) {
			let mut frames = vec![0.0f32];
			for step in [1.0 / 60.0, gap, 1.0 / 60.0, 1.0 / 60.0, gap, gap, 1.0 / 60.0, 1.0 / 60.0] {
				frames.push(frames[frames.len() - 1] + step);
			}
			for rate in [0.3f32, 1.0, 7.0, 30.0, 59.9, 60.0, 400.0, 5000.0] {
				for (longest, monotonic) in [(0.05f32, true), (10.0, true), (1000.0, true), (0.05, false), (1000.0, false)] {
					let at = format!("gap {gap}, Rate {rate}, Lifetime {longest}, monotonic {monotonic}");
					let (mut scan, mut plain) = (RateScan::new(0.0, rate, Longest::file(longest)), RateScan::new(0.0, rate, Longest::file(longest)));
					for through in [2, 4, 7, frames.len()] {
						let now = timeline.particle_time(0.0, frames[through - 1]);
						let (mut direct, mut expected) = (Vec::new(), Vec::new());
						scan.step(&frames[..through], |_| 1.0, timeline, 0.0, now, f32::NEG_INFINITY, Longest::file(longest), Rates { channel: None, file: rate }, monotonic, |frame, pt, cur_s, stream| direct.push((frame.to_bits(), pt.to_bits(), cur_s.to_bits(), stream)));
						step_one_by_one(&mut plain, &frames[..through], timeline, now, longest, f64::from(rate), monotonic, |frame, pt, cur_s, stream| {
							if expected.len() < RATE_HELD {
								expected.push((frame.to_bits(), pt.to_bits(), cur_s.to_bits(), stream));
							}
						});
						assert!(held(&scan) == held(&plain), "{at}, through frame {through}");
						assert!(direct == expected, "{at}, through frame {through}");
					}
				}
			}
		}
	}
}
