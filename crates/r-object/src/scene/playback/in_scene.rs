//! What the crate `scene` has of `scene::playback`, which itself is in `playback`

use super::*;
use anyhow::Result;
use anyhow::bail;
use glam::Affine3A;
use glam::Vec3;
use rbx_dom_weak::types::Ref;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Action {
	/// Seconds after the start.
	#[serde(default)]
	pub at: f32,
	/// A dotted instance path from the file's root (as `select`; every instance of that path; `*` any
	/// child). Emit, enabled, timeScale and clear apply to it and to the ParticleEmitters, Trails,
	/// Beams, lights, Highlights and post effects under it; `set` and `parent` to it alone.
	pub target: String,
	/// ParticleEmitter:Emit(n), or a mode reading each emitter's EmitCount, EmitDelay and EmitDuration
	/// attributes ([`ByAttributes`]): "attributes" (EmitCount after EmitDelay, enabled from the call
	/// for EmitDuration), "immediate" (the same without the delay), "cutscene" (cutscene timing) or
	/// "delayed" (the calibration runs').
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub emit: Option<Emit>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub enabled: Option<bool>,
	/// With `enabled`: a switch that wins, as the command line's `--enable` / `--disable` are. From
	/// `at` on, what it reaches stays switched so whatever else the playback does (other switches,
	/// sets and tweens of Enabled), wherever the playback parents it, and what the playback parents
	/// under it is reached too; switched off, it emits nothing more. A later forced switch takes over.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub force: bool,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub time_scale: Option<f32>,
	/// ParticleEmitter:Clear(), Trail:Clear().
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub clear: bool,
	/// Beam:SetTextureOffset(offset): where a beam's texture cycle stands from this time on, in cycles; its TextureSpeed goes
	/// on from there. "Increasing the offset will act in the inverse direction to the TextureSpeed property", and it does
	/// nothing to a beam without a texture.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub texture_offset: Option<f32>,
	/// Emit, enabled, timeScale and clear apply only to instances of this class (or one inheriting it)
	/// under the target (e.g. "Trail": a projectile's trails, not its emitters); `set` and `parent`
	/// then apply to every such instance at or under it.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub class: Option<String>,
	/// Properties of the target from this time on (numbers, booleans, [x, y, z] vectors and colours,
	/// 12-number CFrames, strings and content URIs, sequences and ranges, an instance reference as the
	/// dotted path of the instance it names or null for none), or relative to its value then (`{"add":
	/// 4}`, numbers and vectors), or as in the file (`{"initial": true}`).
	#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
	pub set: BTreeMap<String, serde_json::Value>,
	/// The target's parent from this time on: a dotted path (`Lighting`, where a post effect an effect
	/// carries takes effect, as code parents it there), or "" for none (out of the world, as `Parent =
	/// nil`).
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub parent: Option<String>,
	/// With an `emit` count: the world CFrame (12 numbers) of the emitter's part or attachment at the
	/// call, as recordings write it. Read and checked, not drawn from: a Roblox client spawns an Emit's
	/// particles at its next particle step, from where the emitter is then, so the bursts of a script
	/// that moves an attachment between Emit calls in one frame all leave from its last place, and an
	/// Emit called after a frame's render from where the next frame's step finds it (notes/render.md
	/// "Playback"). A burst leaves from where the playback has the part or attachment at its frame.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub cframe: Option<Vec<f32>>,
	/// With `cframe`, an emitter on a part: the part's Size at the call. Not drawn from either: a part
	/// emitter spawns over the part's Size at the burst's frame.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub part_size: Option<[f32; 3]>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Emit {
	Count(u32),
	/// "attributes", "immediate", "cutscene" or "delayed" ([`ByAttributes`])
	Mode(String),
}

/// A property of one target over time (numbers, vectors, colours, CFrames), one of two ways:
/// - `keys`: between keyframes, each segment eased like TweenService (`easing` / `direction` of the
///   key it ends at; Linear when absent), the first key's value before it and the last's after it:
///   the property at every moment.
/// - `to`: as `TweenService:Create(target, TweenInfo.new(duration, easing, direction, repeatCount,
///   reverses, delay), {[property] = to}):Play()` at `at`: from the value the property has when it
///   starts to `to` (TweenInfo's defaults: 1 s, Quad, Out), back again each time with `reverses`; a
///   later tween of the property takes over from where this one is, and a set while it runs is lost.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Tween {
	pub target: String,
	pub property: String,
	#[serde(default, skip_serializing_if = "Vec::is_empty")]
	pub keys: Vec<TweenKey>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub to: Option<serde_json::Value>,
	/// When `Play` is called (seconds after the start); the tween starts `delay` later.
	#[serde(default)]
	pub at: f32,
	#[serde(default = "one_second")]
	pub duration: f32,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub easing: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub direction: Option<String>,
	/// Times played again after the first (-1: for ever).
	#[serde(default)]
	pub repeat_count: i32,
	#[serde(default)]
	pub reverses: bool,
	#[serde(default)]
	pub delay: f32,
	/// The tween applies to every instance of this class (or one inheriting it) at or under the
	/// target instead: "Light" fades every light of an effect, as effect scripts often do.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub class: Option<String>,
}

fn one_second() -> f32 {
	1.0
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TweenKey {
	pub at: f32,
	pub value: serde_json::Value,
	/// `Enum.EasingStyle` name (Linear when absent) and `Enum.EasingDirection` name (Out).
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub easing: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub direction: Option<String>,
}

/// A target's world CFrame over time (a part's CFrame, a model's pivot, an attachment's world
/// CFrame): everything under it moves with it.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Motion {
	pub target: String,
	pub keys: Vec<MotionKey>,
	/// The keys are in the target's own frame at rest (its pose is its rest CFrame times the key):
	/// [0, 0, -20] is 20 studs ahead of where it stands.
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub relative: bool,
	/// Only the instances at the path holding this CollectionService tag move: a path names every
	/// same-named sibling (a map's "Models.Part" is one CameraFollow mist host and 49 floors).
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub tagged: Option<String>,
	/// From this moment physics moves it (a recording's free fall): its LockedToPart particles stay
	/// where it left them (a capture Studio's playtest client: four locked particles, their emitters on or off,
	/// TimeScale 1 or 0.125, stayed put while their parts fell 27 studs in a playtest; a CFrame write
	/// carries them).
	#[serde(default, rename = "physicsFrom", skip_serializing_if = "Option::is_none")]
	pub physics_from: Option<f32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MotionKey {
	pub at: f32,
	/// `CFrame.new(x, y, z, R00, R01, R02, R10, R11, R12, R20, R21, R22)` components; a position alone
	/// ([x, y, z]) keeps the target's rotation at rest.
	pub cframe: Vec<f32>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub easing: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub direction: Option<String>,
}

/// One particle emission of an emitter's playback: when it was born on the emitter's clocks (its age at the moment
/// drawn is the time on them since: [`ParticleEmitter::age`](super::particles::ParticleEmitter::age)), where the
/// emitter was then, its velocity (VelocityInheritance) and the particle's random stream.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Birth {
	/// The recording's time it was emitted at: what its emitter was set to then is its own from there on
	/// ([`ParticleEmitter::born_with`](super::particles::ParticleEmitter::born_with))
	pub at: f32,
	/// The emitter's particle time it was born at
	pub born: f32,
	/// The emitter's spawning clock then (its death test reads its age by that clock:
	/// [`ParticleEmitter::lived`](super::particles::ParticleEmitter::lived))
	pub spawned: f32,
	pub cframe: Affine3A,
	pub velocity: Vec3,
	pub stream: u64,
	/// Its place among the emitter's spawns, from 0: Emit's and Rate's alike in time order, a frame's
	/// bursts before its Rate spawns (a Random flipbook's frames follow it: render::particles::flipbook).
	pub index: u64,
	/// The emitting part's size then, or zero for an attachment, even after reparenting.
	pub size: Vec3,
	/// A LockedToPart particle's frame now when not the emitter's: where the emitter was as physics
	/// took its part over ([`Motion::physics_from`]), or where it was born after that.
	pub follow: Option<Affine3A>,
}

/// An emitter's [`Birth`]s at the moment drawn ([`super::particles::ParticleEmitter::births`]): shared, so a live scene's
/// emitter goes on from the frame before's ([`live_emitters`]) without copying them.
pub type Births = std::sync::Arc<std::collections::VecDeque<Birth>>;

/// Every instance at a dotted path from the file's root (siblings may share a name; `*` is every
/// child: `Lighting.*`, all that is in Lighting); the empty path is everything drawn (the document's
/// roots).
pub fn resolve(document: &Document, path: &str) -> Result<Vec<Ref>> {
	if path.trim().is_empty() {
		return Ok(document.roots.clone());
	}
	let segments = super::super::load::split_path(path)?;
	let mut current = vec![document.dom.root_ref()];
	for segment in &segments {
		let mut next = Vec::new();
		for referent in &current {
			let Some(instance) = document.dom.get_by_ref(*referent) else {
				continue;
			};
			next.extend(instance.children().iter().copied().filter(|&child| segment == "*" || document.dom.get_by_ref(child).is_some_and(|child| &child.name == segment)));
		}
		// a name that is not there is a mistake; every child of what has none is nothing
		if next.is_empty() && segment != "*" {
			bail!("playback: no instance {path:?} ({segment:?} not found)");
		}
		current = next;
	}
	Ok(current)
}

/// Whether a CFrame's axes are off unit length or square (a window camera's skewed CFrame).
#[doc(hidden)]
pub fn skewed(cframe: &Affine3A) -> bool {
	let m = cframe.matrix3;
	let (x, y, z) = (Vec3::from(m.x_axis), Vec3::from(m.y_axis), Vec3::from(m.z_axis));
	[x, y, z].iter().any(|axis| (axis.length() - 1.0).abs() > 0.01) || x.dot(y).abs() > 0.01 || y.dot(z).abs() > 0.01 || z.dot(x).abs() > 0.01
}

/// One change a moment's state made to the file's ([`Undo::changes`]).
pub enum Change {
	/// A property of an instance
	Property(Ref, rbx_dom_weak::Ustr),
	/// An instance's parent, and the parent it had
	Parent(Ref, Ref),
}
