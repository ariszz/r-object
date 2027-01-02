//! A recording drawn while it is made (r-interface's `play` window): [`Live`] takes what a recorder streaming a run
//! hands over after each frame (r-engine's `Recorder::take`: the scene's new instances, the playback's new entries, the camera's
//! new keys) and gives the scene and the camera of the latest frame.
//!
//! The rule it keeps: its scene and camera at a frame are what `r-object video` draws from the written recording of the same run
//! at that frame's moment (a streaming recorder writes exactly what its takes handed over). It holds the takes as one
//! growing recording, a document and a playback. The recording's resolution is kept from frame to frame and extended by
//! each take's entries, and a copy of the document is kept at the latest frame's state, each take setting what it changed
//! ([`super::playback::LiveState`]): a frame's work grows with what its take holds, not with the recording. What a take
//! cannot extend it by (an entry out of time order, an action whose effect reaches back) is resolved anew, as a clip
//! resolves its moments. `R_OBJECT_LIVE=anew` resolves every frame anew ([`super::playback::Playback::resolve_at`], the state
//! applied, extracted and undone, the history's scans taken up from the frame before: [`super::playback::Scans`]);
//! `R_OBJECT_LIVE_CHECK=1` does both and says where they differ.
//!
//! A host that draws only the latest frames forgets the history before a moment behind them ([`Live::forget_before`]): each
//! motion keeps its last key before that moment, each property its value then, each action that holds the latest of
//! something it sets; the rest goes. The frames from that moment on are drawn as before. What still looks further back (an
//! emitter's view worked out anew from the first frame, a resolution made anew) finds the world as it stood at that moment
//! all along.
//!
//! Its frames draw what a clip of the recording draws, with the same differences from a client: where the written
//! recording knows the future and the stream does not, they differ (a reference to an instance that comes later, which the
//! file holds from the start; the first frame of a recording whose camera moves on frame 1, which `r-object video` draws from
//! frame 1's camera).

use std::collections::HashMap;

use anyhow::{Context, Result};
use rbx_dom_weak::types::Ref;
use serde::Deserialize;

use super::load::Document;
use super::playback::live::{drop_but, in_order};
use super::playback::{Action, Changes, FileOverlay, FileReads, LiveState, Motion, Playback, Scans, ViewerKey, changes_nothing};
use super::typed_delta::in_player_gui;
use super::{Part, Scene};
use crate::render::camera::CameraSpec;
use crate::video::CameraKey;

/// Whether [`Live`] keeps a single [`Document`] with a sparse file-state overlay instead of a
/// full duplicate `Document` (`R_OBJECT_LIVE_SINGLE_DOC=0` disables and restores the dual-document
/// layout).
pub fn single_doc_enabled() -> bool {
	std::env::var("R_OBJECT_LIVE_SINGLE_DOC").as_deref() != Ok("0")
}

/// How [`Live`] stores the latest applied frame state alongside the file document.
#[doc(hidden)]
#[allow(clippy::large_enum_variant)]
pub enum KeptDoc {
	/// Full duplicate document (when `R_OBJECT_LIVE_SINGLE_DOC=0`).
	Dual(Document),
	/// Sparse file-vs-applied delta over `Live::document` (default).
	Single(FileOverlay),
}

/// What one take of a streaming recorder hands over (r-engine's `Streamed`, borrowed).
#[derive(Clone, Copy, Debug, Default)]
pub struct LiveFrame<'a> {
	/// The scene's new instances: a model file whose top-level instances go under `parents`, in order
	pub scene: Option<&'a [u8]>,
	/// The dotted path of the instance each top-level instance of `scene` goes under (empty: the recording's root)
	pub parents: &'a [String],
	/// Instance references to set as the file's values: (instance, property, the instance it names), each a path
	pub refs: &'a [(String, String, String)],
	/// The playback's new entries: `{"playbackVersion": 2, "actions": [...], "motion": [...], "frames": [...]}`, the recorder's format in
	/// its first take, and in the later ones or not ([`Playback::playback_version`])
	pub playback: &'a [u8],
	/// The camera's new keys (camera.json's form)
	pub camera: &'a [u8],
}

/// The playback entries of one take.
#[derive(Deserialize, Default)]
struct Entries {
	#[serde(default, rename = "playbackVersion")]
	playback_version: Option<u32>,
	#[serde(default)]
	actions: Vec<Action>,
	#[serde(default)]
	motion: Vec<Motion>,
	#[serde(default)]
	frames: super::playback::Frames,
}

/// How a live scene resolves its frames (module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub enum Mode {
	/// The resolution kept and extended take by take
	Kept,
	/// Resolved anew each frame (`R_OBJECT_LIVE=anew`)
	Anew,
	/// Both, compared (`R_OBJECT_LIVE_CHECK=1`)
	Check,
}

/// A recording drawn while it is made (module docs).
pub struct Live {
	document: Document,
	#[doc(hidden)]
	pub playback: Playback,
	/// Each moving target's entry in the playback's motion, by its path: the takes' keys go on its keys
	motion: HashMap<String, usize>,
	/// O(1) mapping from stable streaming recorder IDs to live DOM referents, paths, and motion indices.
	records: super::typed_delta::RecordTable,
	/// Indices of existing `playback.motion` entries that received new keys or `physics_from` updates since the last frame.
	touched_motion: Vec<usize>,
	camera: Vec<CameraKey>,
	/// The width over the height of the view the frames are drawn at: the emitters a client updates are those its camera
	/// could draw ([`ViewerKey`])
	aspect: f32,
	/// The history's scans of the last frame resolved anew
	#[doc(hidden)]
	pub scans: Option<Scans>,
	/// The Lighting and the Terrain's Clouds a playback that changes them is given are given
	lit: bool,
	/// The walk's stretches kept between frames resolved anew ([`super::extract::RootReuse`], as a clip keeps them), for
	/// the instances the playback touched and the takes of new instances there were when they were made (a new instance
	/// anywhere makes them anew: they hold the document's shape)
	reuse: Option<(Vec<Ref>, u64, super::extract::RootReuse)>,
	/// The takes that brought new instances so far
	grafts: u64,
	/// Leaves out the recording's `PlayerGui` (its ScreenGuis), which the host draws itself ([`Live::without_screen`])
	screen: bool,
	/// The recording's resolution kept at its latest frame, the document at that frame's state
	/// (or its sparse overlay over `self.document`) and its walk ([`super::extract::kept::KeptWalk`]:
	/// the scene kept)
	#[doc(hidden)]
	pub kept: Option<(LiveState, KeptDoc, super::extract::kept::KeptWalk)>,
	/// Whether [`Live::kept`] uses [`KeptDoc::Single`] instead of cloning `self.document`.
	single_doc: bool,
	/// The last scene resolved anew ([`Live::frame`])
	resolved_anew: Option<Scene>,
	/// What came since the frame last drawn: each new subtree's top, each reference set as the file's
	grafted: Vec<Ref>,
	file_refs: Vec<(Ref, &'static str)>,
	/// The document changed otherwise since (given a Lighting): the kept resolution is made anew
	#[doc(hidden)]
	pub anew: bool,
	mode: Mode,
	/// The frames drawn, and of those the ones `R_OBJECT_LIVE_CHECK` found different
	drawn: u64,
	#[doc(hidden)]
	pub differed: u64,
	/// The frames `R_OBJECT_LIVE_CHECK` found the kept document different in
	#[doc(hidden)]
	pub documents_differed: u64,
	/// The frames whose kept resolution was made anew after the first (a take it could not be extended by)
	remade: u64,
	/// Whether any take since the last [`Live::frame`] changed instances, references, actions, motion, lighting, or aspect
	dirty_since_draw: bool,
	/// Latest timestamp of any action or motion key kept in `playback`, so advancing past a future event is never called still
	max_event_at: f32,
	/// Camera bit-signature and moment of the last [`Live::frame`]
	last_drawn_camera: Option<([u32; 12], u32, Option<u32>)>,
	last_drawn_time: f32,
	/// The emitters the kept frames drew, and those of them that went on from the frame before
	/// ([`super::playback::HistoryStats::emitters_kept`])
	#[doc(hidden)]
	pub emitters_drawn: u64,
	#[doc(hidden)]
	pub emitters_kept: u64,
	/// The steps their Rates took (tests)
	#[doc(hidden)]
	pub emission_steps: u64,
	/// Whether its history takes the fast forms ([`super::playback::history_fast`])
	history_fast: bool,
	/// Where [`Live::forget_before`] goes on from
	forgetting: Forgetting,
	/// The terrain drawn from typed chunk changes or the recording's full snapshots
	#[doc(hidden)]
	pub terrain: super::terrain::LiveTerrain,
}

/// Where [`Live::forget_before`] goes on from: the next motion and channel it looks at, and its calls.
#[derive(Default)]
struct Forgetting {
	motion: usize,
	channel: usize,
	calls: u64,
}

/// The calls [`Live::forget_before`] spreads a sweep of the motion and the channels over (and forgets actions once in).
#[doc(hidden)]
pub const FORGET_SWEEP: usize = 240;

/// What [`Live::forget_before`] forgot: motion keys (the playback's and its tracks'), channel states and actions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Forgot {
	pub keys: usize,
	pub track_keys: usize,
	pub states: usize,
	pub actions: usize,
}

/// Bit-exact signature of a [`CameraSpec::CFrame`] (what [`Live::camera`] always returns), for change detection.
fn camera_bits(spec: &CameraSpec) -> Option<([u32; 12], u32, Option<u32>)> {
	match spec {
		CameraSpec::CFrame { components, fov, near } => Some((components.map(f32::to_bits), fov.to_bits(), near.map(f32::to_bits))),
		_ => None,
	}
}

impl Default for Live {
	fn default() -> Self {
		Self::new()
	}
}

impl Live {
	/// An empty recording of play.
	pub fn new() -> Self {
		let mut document = Document::new(rbx_dom_weak::WeakDom::new(rbx_dom_weak::InstanceBuilder::new("DataModel")));
		document.play = true;
		let playback = Playback { play: true, frames: Some(Vec::new()), ..Default::default() };
		let mode = if std::env::var_os("R_OBJECT_LIVE_CHECK").is_some_and(|value| !value.is_empty() && value != "0") {
			Mode::Check
		} else if std::env::var("R_OBJECT_LIVE").is_ok_and(|value| value == "anew") {
			Mode::Anew
		} else {
			Mode::Kept
		};
		Self {
			document,
			playback,
			motion: HashMap::new(),
			records: super::typed_delta::RecordTable::new(),
			touched_motion: Vec::new(),
			camera: Vec::new(),
			aspect: 16.0 / 9.0,
			scans: None,
			lit: false,
			reuse: None,
			grafts: 0,
			screen: true,
			kept: None,
			single_doc: single_doc_enabled(),
			resolved_anew: None,
			grafted: Vec::new(),
			file_refs: Vec::new(),
			anew: false,
			mode,
			drawn: 0,
			differed: 0,
			documents_differed: 0,
			remade: 0,
			dirty_since_draw: true,
			max_event_at: f32::NEG_INFINITY,
			last_drawn_camera: None,
			last_drawn_time: f32::NEG_INFINITY,
			emitters_drawn: 0,
			emitters_kept: 0,
			emission_steps: 0,
			history_fast: super::playback::history_fast(),
			forgetting: Forgetting::default(),
			terrain: Default::default(),
		}
	}

	/// Resolves each frame as `mode` says, whatever the environment says (tests).
	#[doc(hidden)]
	pub fn with_mode(mut self, mode: Mode) -> Self {
		self.mode = mode;
		self
	}

	/// Takes the history's fast forms or not, whatever `R_OBJECT_LIVE_HISTORY_FAST` says (tests).
	#[doc(hidden)]
	pub fn with_history_fast(mut self, fast: bool) -> Self {
		self.history_fast = fast;
		self
	}

	/// Selects single-document overlay or dual-document mode regardless of `R_OBJECT_LIVE_SINGLE_DOC` (tests).
	#[doc(hidden)]
	pub fn with_single_doc(mut self, single: bool) -> Self {
		self.single_doc = single;
		self
	}

	/// Ensures `self.document` holds the exact file state when single-document overlay mode is active.
	fn ensure_file(&mut self) {
		if let Some((_, KeptDoc::Single(overlay), _)) = self.kept.as_mut() {
			overlay.switch_to_file(&mut self.document);
		}
	}

	/// Ensures `self.document` holds the latest applied state when single-document overlay mode is active.
	fn ensure_applied(&mut self) {
		if let Some((_, KeptDoc::Single(overlay), _)) = self.kept.as_mut() {
			overlay.switch_to_applied(&mut self.document);
		}
	}

	/// Leaves the recording's ScreenGuis out (the instances and the changes in its `PlayerGui`): a host that draws the
	/// screen's GUI over the world itself (r-interface's `play`) spends nothing on them. The world is drawn as before (a clip drawn
	/// with `R_OBJECT_NO_GUIS=screen`).
	pub fn without_screen(mut self) -> Self {
		self.ensure_file();
		self.screen = false;
		self.kept = None;
		self.dirty_since_draw = true;
		self
	}

	/// The width over the height of the view the next frames are drawn at.
	pub fn set_aspect(&mut self, aspect: f32) {
		if aspect.is_finite() && aspect > 0.0 && aspect.to_bits() != self.aspect.to_bits() {
			self.aspect = aspect;
			self.dirty_since_draw = true;
		}
	}

	/// Takes the recorder's format from the first take that gives one ([`Document::format`]) and went well, at its end; it is the whole
	/// recording's.
	fn format(&mut self, version: Option<u32>) {
		if version.is_none() || self.playback.playback_version.is_some() {
			return;
		}
		self.playback.playback_version = version;
		self.document.format(version);
		// (what was drawn before it came is read again)
		self.grafts += 1;
		self.anew = true;
		self.dirty_since_draw = true;
	}

	/// Adds a take.
	pub fn push(&mut self, frame: LiveFrame<'_>) -> Result<()> {
		let entries: Entries = if frame.playback.is_empty() { Entries::default() } else { serde_json::from_slice(frame.playback).context("a live frame's playback")? };
		if let Some(bytes) = frame.scene {
			let mut fragment = super::load::read_bytes_as(bytes, true).context("a live frame's new instances")?;
			let mut parents = frame.parents.to_vec();
			if !self.screen {
				let tops: Vec<Ref> = fragment.dom.root().children().to_vec();
				let mut kept = Vec::with_capacity(parents.len());
				for (top, parent) in tops.into_iter().zip(parents) {
					let player_gui = parent.trim().is_empty() && fragment.dom.get_by_ref(top).is_some_and(|instance| instance.class == "PlayerGui");
					if player_gui || in_player_gui(&parent) {
						fragment.dom.destroy(top);
					} else {
						kept.push(parent);
					}
				}
				parents = kept;
			}
			if !parents.is_empty() {
				self.ensure_file();
				let tops: Vec<Ref> = fragment.dom.root().children().to_vec();
				self.document.graft(fragment, &parents)?;
				self.terrain.graft(&self.document, &tops);
				self.grafted.extend(tops);
				self.grafts += 1;
				self.dirty_since_draw = true;
			}
		}
		let screen = self.screen;
		if !frame.refs.is_empty() {
			self.ensure_file();
		}
		for (instance, property, named) in frame.refs.iter().filter(|(instance, ..)| screen || !in_player_gui(instance)) {
			let (Some(&instance), Some(&named)) = (super::playback::resolve(&self.document, instance)?.first(), super::playback::resolve(&self.document, named)?.first()) else {
				continue;
			};
			if let Some(holder) = self.document.dom.get_by_ref_mut(instance) {
				holder.properties.insert(property.as_str().into(), rbx_dom_weak::types::Variant::Ref(named));
				self.file_refs.push((instance, rbx_dom_weak::ustr(property).as_str()));
				self.grafts += 1;
				self.dirty_since_draw = true;
			}
		}
		let actions_before = self.playback.actions.len();
		for action in entries.actions.into_iter().filter(|action| screen || !in_player_gui(&action.target)) {
			self.dirty_since_draw = true;
			self.max_event_at = self.max_event_at.max(action.at);
			self.playback.actions.push(action);
		}
		// (a rig moving in a ScreenGui's ViewportFrame is left out with its ScreenGui)
		for motion in entries.motion.into_iter().filter(|motion| screen || !in_player_gui(&motion.target)) {
			self.dirty_since_draw = true;
			for key in &motion.keys {
				self.max_event_at = self.max_event_at.max(key.at);
			}
			match self.motion.get(&motion.target) {
				Some(&index) => {
					let kept = &mut self.playback.motion[index];
					kept.keys.extend(motion.keys);
					kept.physics_from = motion.physics_from;
					self.touched_motion.push(index);
				}
				None => {
					let index = self.playback.motion.len();
					self.motion.insert(motion.target.clone(), index);
					self.playback.motion.push(motion);
				}
			}
		}
		if let Some(frames) = self.playback.frames.as_mut() {
			frames.extend(entries.frames.0);
		}
		if !frame.camera.is_empty() {
			let keys: Vec<CameraKey> = serde_json::from_slice(frame.camera).context("a live frame's camera keys")?;
			for mut key in keys {
				key.hold_fov(self.camera.last().map_or_else(crate::render::camera::default_fov, |last| last.fov));
				self.playback.viewer.push(ViewerKey { at: key.at, cframe: key.cframe, fov: key.fov, aspect: self.aspect });
				self.camera.push(key);
			}
		}
		// (a playback that changes the Lighting or the Terrain's Clouds draws them from the recording's own, else r-object's default:
		// job::SceneCache::give_lighting without another place's; only check the actions added in this take)
		if !self.lit && self.playback.actions[actions_before..].iter().any(Playback::action_touches_lighting) {
			self.ensure_file();
			self.document.give_lighting(None);
			self.lit = true;
			self.grafts += 1;
			self.anew = true;
			self.dirty_since_draw = true;
		}
		self.format(entries.playback_version);
		Ok(())
	}

	/// Adds a typed streaming take directly into the live document and playback without `.rbxm` or JSON
	/// serialization/deserialization ([`super::typed_delta::TypedDeltaFrame`]).
	pub fn push_typed(&mut self, mut frame: super::typed_delta::TypedDeltaFrame) -> Result<()> {
		self.push_typed_reuse(&mut frame)
	}

	/// Like [`Live::push_typed`], borrowing `frame` mutably so callers can reuse `TypedDeltaFrame`
	/// vector capacities across frames with zero per-frame allocations.
	pub fn push_typed_reuse(&mut self, frame: &mut super::typed_delta::TypedDeltaFrame) -> Result<()> {
		let screen = self.screen;
		if let Some(terrain) = frame.terrain.take() {
			self.terrain.merge(&terrain).map_err(|error| anyhow::anyhow!("{error}"))?;
			self.dirty_since_draw = true;
		}
		if !frame.instances.is_empty() || !frame.file_roots.is_empty() || !frame.refs.is_empty() {
			self.ensure_file();
			let (tops, refs) = self.records.apply_instances(&mut self.document, frame, screen)?;
			if !tops.is_empty() {
				self.grafted.extend(tops);
				self.grafts += 1;
				self.dirty_since_draw = true;
			}
			if !refs.is_empty() {
				self.file_refs.extend(refs);
				self.grafts += 1;
				self.dirty_since_draw = true;
			}
		}
		let actions_before = self.playback.actions.len();
		if !frame.actions.is_empty() {
			self.records.convert_actions(frame, screen, &mut self.playback.actions);
			for action in &self.playback.actions[actions_before..] {
				self.dirty_since_draw = true;
				self.max_event_at = self.max_event_at.max(action.at);
			}
		}
		for entry in &frame.motion {
			if !screen && self.records.referent(entry.record_id).is_none() {
				continue;
			}
			let physics_from = entry.physics_from.map(|v| v as f32);
			if let Some(index) = self.records.motion_index(entry.record_id) {
				self.dirty_since_draw = true;
				let kept = &mut self.playback.motion[index];
				let max_at = self.records.extend_motion_keys(frame, entry, &mut kept.keys);
				self.max_event_at = self.max_event_at.max(max_at);
				kept.physics_from = physics_from;
				self.touched_motion.push(index);
				continue;
			}
			let Some(path) = self.records.path(entry.record_id) else {
				continue;
			};
			if !screen && in_player_gui(path) {
				continue;
			}
			self.dirty_since_draw = true;
			let index = match self.motion.get(path) {
				Some(&index) => {
					let kept = &mut self.playback.motion[index];
					let max_at = self.records.extend_motion_keys(frame, entry, &mut kept.keys);
					self.max_event_at = self.max_event_at.max(max_at);
					kept.physics_from = physics_from;
					self.touched_motion.push(index);
					index
				}
				None => {
					let mut keys = Vec::with_capacity(entry.keys_len as usize);
					let max_at = self.records.extend_motion_keys(frame, entry, &mut keys);
					self.max_event_at = self.max_event_at.max(max_at);
					let index = self.playback.motion.len();
					let target = path.to_string();
					self.motion.insert(target.clone(), index);
					self.playback.motion.push(Motion { target, tagged: None, relative: false, keys, physics_from });
					index
				}
			};
			self.records.set_motion_index(entry.record_id, index);
		}
		if let Some(frames) = self.playback.frames.as_mut() {
			frames.extend(frame.frames.iter().map(|&t| t as f32));
		}
		if !frame.camera.is_empty() {
			for mut key in super::typed_delta::RecordTable::camera_keys(frame) {
				key.hold_fov(self.camera.last().map_or_else(crate::render::camera::default_fov, |last| last.fov));
				self.playback.viewer.push(ViewerKey { at: key.at, cframe: key.cframe, fov: key.fov, aspect: self.aspect });
				self.camera.push(key);
			}
		}
		if !self.lit && self.playback.actions[actions_before..].iter().any(Playback::action_touches_lighting) {
			self.ensure_file();
			self.document.give_lighting(None);
			self.lit = true;
			self.grafts += 1;
			self.anew = true;
			self.dirty_since_draw = true;
		}
		self.format(frame.playback_version);
		Ok(())
	}

	/// Whether drawing the latest frame would produce the exact same scene and camera as the last [`Live::frame`]:
	/// no new instances, references, actions, motion, camera change, future event, local GUI files,
	/// or time-evolving effects (active emitters, live trails, scrolling beams). Used by live hosts (`r-interface` `play`) to
	/// skip redundant 3D draws on idle frames.
	pub fn is_still_since_draw(&self) -> bool {
		if self.mode != Mode::Kept || self.screen || self.drawn == 0 || self.dirty_since_draw || self.anew || !self.grafted.is_empty() || !self.file_refs.is_empty() {
			return false;
		}
		if !self.playback.tweens.is_empty() {
			return false;
		}
		let Some((state, kept_doc, walk)) = self.kept.as_ref() else {
			return false;
		};
		let applied = match kept_doc {
			KeptDoc::Dual(doc) => doc,
			KeptDoc::Single(_) => &self.document,
		};
		let time = self.time();
		if !time.is_finite() || time < self.last_drawn_time || self.max_event_at > self.last_drawn_time {
			return false;
		}
		if camera_bits(&self.camera()) != self.last_drawn_camera {
			return false;
		}
		if self.terrain.moves(time) {
			return false;
		}
		let scene = walk.scene();
		if !state.effects_still(applied, scene, scene.time, time) {
			return false;
		}
		if scene.guis.iter().any(|gui| {
			!gui.local_files.is_empty()
				|| gui.viewports.iter().any(|viewport| !viewport.over_local_files().is_empty())
		}) {
			return false;
		}
		true
	}

	/// The latest frame's moment, seconds after the recording's first.
	pub fn time(&self) -> f32 {
		self.playback.frames.as_ref().and_then(|frames| frames.last().copied()).unwrap_or(0.0)
	}

	/// The camera of the latest frame (the recording's camera track at its moment: `r-object video --camera-track`).
	pub fn camera(&self) -> CameraSpec {
		if self.camera.is_empty() {
			return CameraSpec::CFrame { components: crate::video::default_camera_cframe(), fov: crate::render::camera::default_fov(), near: None };
		}
		crate::video::track_camera(&self.camera, self.time(), self.playback.frames.as_deref()).0
	}

	/// The scene of the latest frame, as a clip of the written recording resolves it at that frame's moment.
	pub fn scene(&mut self) -> Result<Scene> {
		self.frame().cloned()
	}

	/// [`Live::scene`], kept by the live scene (drawn from where it is: a frame's scene changes where the takes changed
	/// it, and is not copied).
	pub fn frame(&mut self) -> Result<&Scene> {
		self.drawn += 1;
		match self.mode {
			Mode::Kept => {
				self.scene_kept(None)?;
			}
			Mode::Anew => {
				let scene = self.scene_anew(None)?;
				self.dirty_since_draw = false;
				self.last_drawn_camera = camera_bits(&self.camera());
				self.last_drawn_time = self.time();
				self.resolved_anew = Some(scene);
				return Ok(self.resolved_anew.as_ref().expect("resolved above"));
			}
			Mode::Check => {
				let mut kept_document = None;
				self.scene_kept(Some(&mut kept_document))?;
				self.ensure_file();
				let anew_result = self.scene_anew(kept_document.as_ref());
				self.ensure_applied();
				let mut anew = anew_result?;
				if !self.screen {
					anew.guis.retain(|gui| !matches!(gui.kind, super::guis::GuiKind::Screen(_) | super::guis::GuiKind::Chrome(_)));
				}
				let kept = &self.kept.as_ref().expect("kept above").2;
				let (a, b) = (compared(kept.scene()), compared(&anew));
				let same = same_at_recording_precision(&a, &b);
				if !same {
					self.differed += 1;
				}
				// (the first few)
				if !same && self.differed <= 3 {
					let at = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
					let from = at.saturating_sub(300);
					let around = |text: &str| text.get(from..(at + 300).min(text.len())).unwrap_or("").to_string();
					eprintln!(
						"live check: frame {} at {:.5}: the kept scene differs from the one resolved anew ({} of {} frames so far) at byte {at}:\n  kept: ...{}\n  anew: ...{}",
						self.drawn,
						self.time(),
						self.differed,
						self.drawn,
						around(&a),
						around(&b)
					);
				}
			}
		}
		self.dirty_since_draw = false;
		self.last_drawn_camera = camera_bits(&self.camera());
		self.last_drawn_time = self.time();
		Ok(self.kept.as_ref().expect("kept above").2.scene())
	}

	/// The frames `R_OBJECT_LIVE_CHECK` found the kept scene different in (tests).
	#[doc(hidden)]
	pub fn differed(&self) -> u64 {
		self.differed
	}

	/// The frames `R_OBJECT_LIVE_CHECK` found the kept document different in (tests).
	#[doc(hidden)]
	pub fn documents_differed(&self) -> u64 {
		self.documents_differed
	}

	/// The frames whose kept resolution was made anew after the first (tests).
	#[doc(hidden)]
	pub fn remade(&self) -> u64 {
		self.remade
	}

	/// Brings the kept scene to the latest frame: the kept resolution extended by the takes since the frame before, the
	/// document set where they changed it, the walk stepped again where that reaches. With `compare`, a copy of the
	/// document at the frame's state goes there.
	fn scene_kept(&mut self, compare: Option<&mut Option<Document>>) -> Result<()> {
		let time = self.time();
		static PROFILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
		let profile = *PROFILE.get_or_init(|| std::env::var_os("R_OBJECT_PROFILE").is_some());
		let started = web_time::Instant::now();
		// (a frame drawn by the latest camera: a ViewportFrame's world and a world GUI's contents out of its view wait until
		// the GUI comes into view; a checked one reads everything, as the scene resolved anew does)
		let view = match (self.mode, self.camera()) {
			(Mode::Kept, camera @ CameraSpec::CFrame { .. }) => Some(super::guis::InFront::of(&camera.place(None, 1, 1))),
			_ => None,
		};
		let grafted = std::mem::take(&mut self.grafted);
		let file_refs = std::mem::take(&mut self.file_refs);
		let touched_motion = std::mem::take(&mut self.touched_motion);
		let mut changes = Changes::default();
		let (grown, reason) = match (self.kept.as_mut(), self.anew) {
			(Some((state, kept_doc, _)), false) => {
				// (the instances that read as the file has them only while the take is taken in)
				let mut lent = Vec::new();
				if let KeptDoc::Single(overlay) = kept_doc {
					match state.file_reads(&self.document, overlay, &self.playback, &grafted, &file_refs) {
						FileReads::Targets(targets) if overlay.in_applied() => lent = targets,
						_ => overlay.switch_to_file(&mut self.document),
					}
					overlay.swap_targets(&mut self.document, &lent);
				}
				let grown = state.grow(&self.playback, &self.document, &grafted, &file_refs, &touched_motion);
				if let KeptDoc::Single(overlay) = kept_doc {
					overlay.swap_targets(&mut self.document, &lent);
				}
				match grown {
					Ok(grown) => {
						let reason = grown.anew;
						(reason.is_none().then_some(grown), reason)
					}
					Err(error) => {
						self.ensure_file();
						self.kept = None;
						return Err(error);
					}
				}
			}
			_ => (None, Some(if self.kept.is_none() { "first frame" } else { "the document changed" })),
		};
		let grown_at = started.elapsed();
		let applied_at;
		match grown {
			Some(grown) => {
				let (state, kept_doc, walk) = self.kept.as_mut().expect("grown above");
				let apply_res = match kept_doc {
					KeptDoc::Dual(applied) => state.apply(&self.document, applied, &grown, &mut changes),
					KeptDoc::Single(overlay) => {
						overlay.switch_to_applied(&mut self.document);
						state.apply_single(&mut self.document, overlay, &grown, &mut changes)
					}
				};
				if let Err(error) = apply_res {
					self.ensure_file();
					self.kept = None;
					return Err(error);
				}
				applied_at = started.elapsed();
				let applied = match kept_doc {
					KeptDoc::Dual(applied) => &*applied,
					KeptDoc::Single(_) => &self.document,
				};
				walk.update_seen(applied, &changes, view);
			}
			None => {
				self.ensure_file();
				let scans = self.kept.take().map(|(state, _, _)| state.into_live_scans(&self.document, &self.playback));
				self.remade += u64::from(scans.is_some());
				let (mut state, kept_doc) = if self.single_doc {
					let (state, overlay) = LiveState::new_in_place(&self.playback, &mut self.document, time, !self.screen, self.history_fast)?;
					(state, KeptDoc::Single(overlay))
				} else {
					let mut applied = self.document.copy();
					let state = LiveState::new(&self.playback, &self.document, time, !self.screen, self.history_fast, &mut applied)?;
					(state, KeptDoc::Dual(applied))
				};
				if let Some(scans) = scans {
					state.resume(scans, &self.document, &self.playback);
				}
				applied_at = started.elapsed();
				let applied = match &kept_doc {
					KeptDoc::Dual(applied) => applied,
					KeptDoc::Single(_) => &self.document,
				};
				let walk = super::extract::kept::KeptWalk::new(applied, !self.screen);
				self.kept = Some((state, kept_doc, walk));
				self.anew = false;
			}
		}
		let extracted_at = started.elapsed();
		let (state, kept_doc, walk) = self.kept.as_mut().expect("kept above");
		let applied = match kept_doc {
			KeptDoc::Dual(applied) => &*applied,
			KeptDoc::Single(_) => &self.document,
		};
		if let Some(warning) = self.terrain.sync_snapshot(applied, &changes, reason.is_some()) {
			walk.warn_terrain(warning);
		}
		walk.set_terrain(self.terrain.parts(applied, &walk.scene().materials, time));
		walk.before_history();
		let history = state.resolved().apply_history_timed(applied, walk.scene_mut());
		let history_at = started.elapsed();
		self.emitters_drawn += walk.scene().particles.len() as u64;
		self.emitters_kept += history.emitters_kept;
		self.emission_steps += history.particle_substeps;
		if let Some(compare) = compare {
			*compare = Some(applied.copy());
		}
		if profile {
			let ms = |duration: std::time::Duration| duration.as_secs_f64() * 1000.0;
			eprintln!(
				"profile: live kept {:.2} ms: grow {:.3}, apply {:.3}, extract {:.3}, history {:.3} [before {:.3}, particles {:.3} in {} steps, {} of {} emitters kept, after {:.3}] ({} actions, {} motion tracks; {} props, {} parents, {} came; {} stepped, {} moved in{}{})",
				ms(started.elapsed()),
				ms(grown_at),
				ms(applied_at - grown_at),
				ms(extracted_at - applied_at),
				ms(history_at - extracted_at),
				history.before_ms,
				history.particle_ms,
				history.particle_substeps,
				history.emitters_kept,
				walk.scene().particles.len(),
				history.after_ms,
				self.playback.actions.len(),
				self.playback.motion.len(),
				changes.props.len(),
				changes.parents.len(),
				changes.came.len(),
				walk.stepped,
				walk.moved,
				if reason.is_some() { ", anew: " } else { "" },
				reason.unwrap_or("")
			);
		}
		Ok(())
	}

	/// [`Live::scene`] resolved anew at the latest frame. With `compare`, the document's state at the frame is checked
	/// against it.
	fn scene_anew(&mut self, compare: Option<&Document>) -> Result<Scene> {
		let time = self.time();
		static PROFILE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
		let profile = *PROFILE.get_or_init(|| std::env::var_os("R_OBJECT_PROFILE").is_some());
		let started = web_time::Instant::now();
		let Self { document, playback, scans, reuse, grafts, documents_differed, history_fast, terrain, .. } = self;
		let mut resolved = playback.resolve_at(document, time)?;
		resolved.for_live(*history_fast);
		let resolved_at = started.elapsed();
		if let Some(kept) = scans.take() {
			resolved.resume(kept, document, playback);
		}
		// (made on the file's state, before the moment's: video.rs Builder::scene_checked)
		let touched = resolved.touched();
		if reuse.as_ref().is_none_or(|(kept, made_at, _)| *kept != touched || made_at != grafts) {
			let made = super::extract::RootReuse::new(document, &touched);
			*reuse = Some((touched, *grafts, made));
		}
		let reused_at = started.elapsed();
		let undo = resolved.apply_state(document)?;
		let applied_at = started.elapsed();
		if let Some(compare) = compare
			&& let Some(difference) = differs(document, compare)
		{
			*documents_differed += 1;
			eprintln!("live check: at {time:.5}: the kept document differs from the state resolved anew: {difference}");
		}
		// (checked, the whole walk)
		let mut scene = if compare.is_some() { super::extract::extract(document) } else { super::extract::extract_reusing(document, &mut reuse.as_mut().expect("made above").2, &undo) };
		// Extraction already draws a serialized snapshot. Only typed takes bring their voxels separately.
		if scene.terrain.is_none() {
			let drawn = terrain.parts(document, &scene.materials, time);
			scene.parts.extend_from_slice(drawn);
		}
		let extracted_at = started.elapsed();
		resolved.apply_history(document, &mut scene);
		let history_at = started.elapsed();
		undo.restore(document);
		*scans = Some(resolved.into_scans(playback.actions.len()));
		if profile {
			let ms = |duration: std::time::Duration| duration.as_secs_f64() * 1000.0;
			eprintln!(
				"profile: live scene {:.1} ms: resolve {:.1}, reuse {:.1}, state {:.1}, extract {:.1}, history {:.1}, restore {:.1} ({} actions, {} motion tracks, {} instances)",
				ms(started.elapsed()),
				ms(resolved_at),
				ms(reused_at - resolved_at),
				ms(applied_at - reused_at),
				ms(extracted_at - applied_at),
				ms(history_at - extracted_at),
				ms(started.elapsed() - history_at),
				playback.actions.len(),
				playback.motion.len(),
				document.dom.descendants().count()
			);
		}
		Ok(scene)
	}

	/// Forgets the recording's history before `cut` (seconds after its first frame; module docs): each motion's keys before
	/// its last one before `cut`, each property's states before its value then, the actions before `cut` that hold the latest
	/// of nothing they set (an Emit or a Clear, a value set again later). The scene and camera of every frame from `cut` on
	/// stay as they were. Each call does a slice of the work ([`FORGET_SWEEP`] calls sweep the motion and the properties, and
	/// forget actions once), so a host calls it every frame with `cut` a window behind its latest frame; a list is cut when
	/// what it would forget is at least half what it keeps. Nothing the kept resolution has not taken in is forgotten, and
	/// nothing under `R_OBJECT_LIVE=anew` or `R_OBJECT_LIVE_CHECK`, or while a playback it cannot extend (tweens, forced switches)
	/// resolves each frame anew from the whole recording.
	pub fn forget_before(&mut self, cut: f32) -> Forgot {
		let mut forgot = Forgot::default();
		if self.mode != Mode::Kept || !cut.is_finite() || cut <= 0.0 {
			return forgot;
		}
		let Some((state, _, _)) = self.kept.as_mut() else {
			return forgot;
		};
		if state.unsupported() {
			return forgot;
		}
		let cut = state.begin_sweep(&self.document, &self.playback, cut, false, super::legacy::read_on);
		let motions = self.playback.motion.len();
		for _ in 0..motions.div_ceil(FORGET_SWEEP) {
			let index = self.forgetting.motion % motions;
			self.forgetting.motion = index + 1;
			let Some(taken) = state.keys_taken(index) else { continue };
			let keys = &mut self.playback.motion[index].keys;
			let taken = taken.min(keys.len());
			let floor = state.motion_floor(index, cut);
			let before = keys[..taken].partition_point(|key| key.at < floor - 1e-3);
			let past = before.saturating_sub(1);
			let mut count = past;
			let few = |count: usize| count == 0 || count * 2 < keys.len() - count;
			let mut cut_keys = !few(past) && in_order(&keys[..before], |key| key.at);
			if cut_keys {
				let read = state.motion_read(index, &keys[..past]);
				count -= read.len();
				cut_keys = !few(count);
				if cut_keys {
					drop_but(keys, past, &read);
					forgot.keys += count;
				}
			}
			// (its tracks by their own keys: [`super::playback::LiveState::forget_motion`])
			forgot.track_keys += state.forget_motion(index, if cut_keys { count } else { 0 }, cut, false);
		}
		let channels = state.channel_count();
		for _ in 0..channels.div_ceil(FORGET_SWEEP) {
			let index = self.forgetting.channel % channels;
			self.forgetting.channel = index + 1;
			forgot.states += state.forget_channel(&self.document, index, cut, false);
		}
		self.forgetting.calls += 1;
		if self.forgetting.calls.is_multiple_of(FORGET_SWEEP as u64) {
			state.fold_clocks(&self.document, cut);
			forgot.actions = self.forget_actions_mode(cut, false);
		}
		forgot
	}

	/// Runs a full, eager sweep of [`Live::forget_before`] across every motion track, channel, and
	/// action before `cut`, shrinking drained vectors to fit (used before an idle standby parks).
	/// Honors `Needs::floor` for every live emitter and trail so future frames remain bit-identical.
	pub fn forget_before_all(&mut self, cut: f32) -> Forgot {
		let mut forgot = Forgot::default();
		if self.mode != Mode::Kept || !cut.is_finite() || cut <= 0.0 {
			return forgot;
		}
		let Some((state, _, _)) = self.kept.as_mut() else {
			return forgot;
		};
		if state.unsupported() {
			return forgot;
		}
		let cut = state.begin_sweep(&self.document, &self.playback, cut, true, super::legacy::read_on);
		for index in 0..self.playback.motion.len() {
			let Some(taken) = state.keys_taken(index) else { continue };
			let keys = &mut self.playback.motion[index].keys;
			let taken = taken.min(keys.len());
			let floor = state.motion_floor(index, cut);
			let before = keys[..taken].partition_point(|key| key.at < floor - 1e-3);
			let past = before.saturating_sub(1);
			let mut count = 0;
			if past > 0 && in_order(&keys[..before], |key| key.at) {
				let read = state.motion_read(index, &keys[..past]);
				count = past - read.len();
				drop_but(keys, past, &read);
				keys.shrink_to_fit();
				forgot.keys += count;
			}
			forgot.track_keys += state.forget_motion(index, count, cut, true);
		}
		for index in 0..state.channel_count() {
			forgot.states += state.forget_channel(&self.document, index, cut, true);
		}
		state.fold_clocks(&self.document, cut);
		forgot.actions = self.forget_actions_mode(cut, true);
		forgot
	}

	/// The actions before `cut` that hold the latest of nothing they set, forgotten ([`Live::forget_before`]). Returns how many.
	fn forget_actions_mode(&mut self, cut: f32, eager: bool) -> usize {
		let Some((state, doc, _)) = self.kept.as_mut() else {
			return 0;
		};
		let taken = state.actions_taken().min(self.playback.actions.len());
		let actions = &self.playback.actions[..taken];
		let Some(last) = state.last_frame_before(cut) else { return 0 };
		let before_cut = |action: &Action| action.at - 1e-5 <= last;
		// After a correction the recording can be in arrival order. Match the channels' stable
		// frame order without moving actions (the live resolution holds their original indices).
		let order = (!actions.is_sorted_by(|a, b| a.at <= b.at)).then(|| {
			let mut entries: Vec<_> = actions.iter().enumerate().filter(|(_, action)| before_cut(action))
				.map(|(i, action)| (state.action_frame(action.at), i)).collect();
			entries.sort_unstable_by(|(a, i), (b, j)| a.total_cmp(b).then(i.cmp(j)));
			entries
		});
		let before = order.as_ref().map_or_else(|| actions.partition_point(before_cut), Vec::len);
		let index_at = |i: usize| order.as_ref().map_or(i, |entries| entries[i].1);
		if before == 0 {
			return 0;
		}
		super::playback::visited(actions.len());
		// what each action sets, latest first, and its frame: (what, its target, its class, the property)
		let mut latest: std::collections::HashMap<(u8, &str, Option<&str>, &str), f32> = std::collections::HashMap::new();
		let mut relative: std::collections::HashSet<(&str, Option<&str>, &str)> = std::collections::HashSet::new();
		for i in 0..before {
			let action = &actions[index_at(i)];
			for (property, value) in &action.set {
				// (a value relative to the one before: `{"add": ..}`, `{"initial": true}`; its property keeps every action)
				if value.as_object().is_some_and(|map| map.contains_key("add") || map.contains_key("initial")) && !changes_nothing(property, value) {
					relative.insert((action.target.as_str(), action.class.as_deref(), property.as_str()));
				}
			}
		}
		let overlay = match doc {
			KeptDoc::Single(overlay) => Some(&*overlay),
			KeptDoc::Dual(_) => None,
		};
		let needed = state.particle_history(&self.document, overlay);
		let mut kept = vec![true; self.playback.actions.len()];
		let mut forgotten = 0;
		for i in (0..before).rev() {
			let index = index_at(i);
			let action = &actions[index];
			// A protected write must not shadow the last pose before the oldest birth.
			if needed(action) {
				continue;
			}
			let (target, class) = (action.target.as_str(), action.class.as_deref());
			let frame = state.action_frame(action.at);
			// (the latest, or what a particle still out from before the next one reads)
			let latest_of = |next: Option<f32>, property: Option<&str>| next.is_none_or(|next| state.action_read(action, property, frame, next));
			let mut holds = action.force;
			for (property, value) in &action.set {
				// (a value left out holds nothing and hides none before it)
				if changes_nothing(property, value) {
					continue;
				}
				let property = property.as_str();
				if property == "IgnoreGuiInset" && value.as_bool() == Some(true) {
					// (what a true gives depends on the insets before it, not on another true)
					holds |= !latest.contains_key(&(0, target, class, property)) && latest.insert((4, target, class, property), frame).is_none();
					continue;
				}
				holds |= relative.contains(&(target, class, property)) | latest_of(latest.insert((0, target, class, property), frame), Some(property));
			}
			if action.enabled.is_some() {
				holds |= latest.insert((1, target, class, ""), frame).is_none();
			}
			if action.time_scale.is_some() {
				holds |= latest.insert((2, target, class, ""), frame).is_none();
			}
			if action.parent.is_some() {
				holds |= latest_of(latest.insert((3, target, class, ""), frame), None);
			}
			// (what a beam's checkpoint leaves out stays: it ends before the newest frame, also where the cut is later)
			if !holds && ((action.texture_offset.is_none() && !action.clear) || state.offset_before_cut(action.at, cut)) {
				kept[index] = false;
				forgotten += 1;
			}
		}
		drop(needed);
		drop(latest);
		drop(relative);
		drop(order);
		// (a few, against the actions kept: once their dropping would move as much as it frees)
		if !eager && forgotten * 2 < self.playback.actions.len() - forgotten {
			return 0;
		}
		if forgotten == 0 {
			return 0;
		}
		let dropped = actions.iter().zip(&kept).filter_map(|(action, &keep)| (!keep).then_some(action));
		let calls = dropped.clone().any(|action| action.emit.is_some() || action.clear).then_some(last);
		let parents = dropped.clone().any(|action| action.parent.is_some()).then_some(last);
		let clocks = dropped.clone().any(super::playback::live::sets_clock).then_some(last);
		if !state.checkpoint_beams(&self.document, overlay, dropped, cut) {
			return 0;
		}
		state.checkpoint_rates(&self.document, cut);
		let mut index = 0;
		self.playback.actions.retain(|_| {
			index += 1;
			kept[index - 1]
		});
		if eager {
			self.playback.actions.shrink_to_fit();
		}
		state.forgot_actions(&kept, calls, parents, clocks);
		forgotten
	}

	/// The recording so far: its document (the file's state) and its playback.
	pub fn recording(&self) -> (&Document, &Playback) {
		(&self.document, &self.playback)
	}
}

/// A scene as text to compare, its lineage in name order (a HashMap's own order differs from map to map).
#[doc(hidden)]
pub fn compared(scene: &Scene) -> String {
	use std::fmt::Write;
	let lineage: std::collections::BTreeMap<_, _> = scene.lineage.iter().collect();
	// (a name tag tests its occluders as a set: guis.rs NameTag)
	let mut guis = scene.guis.clone();
	for gui in &mut guis {
		super::guis::kept_world_form(gui);
		if let super::guis::GuiKind::NameTag(tag) = &mut gui.kind {
			let mut occluders: Vec<String> = tag.occluders.iter().map(|occluder| format!("{occluder:?}")).collect();
			occluders.sort();
			tag.occluders = std::sync::Arc::new(Vec::new());
			gui.path.push_str(&format!(" occluders {occluders:?}"));
		}
	}
	// (a skeleton's bones as a set: a map's order is its own)
	let bare = |parts: &[std::sync::Arc<Part>]| -> Vec<(Part, String)> {
		parts
			.iter()
			.map(|part| {
				let bones = part.skeleton.as_ref().map(|skeleton| (skeleton.bones.iter().collect::<std::collections::BTreeMap<_, _>>(), skeleton.face));
				let mut bare = Part::clone(part);
				bare.skeleton = None;
				(bare, format!("{bones:?}"))
			})
			.collect()
	};
	for gui in &mut guis {
		for viewport in &mut gui.viewports {
			let mut world = Scene::clone(&viewport.scene);
			let parts = bare(&world.parts);
			world.parts = parts.iter().map(|(part, _)| std::sync::Arc::new(part.clone())).collect();
			viewport.scene = std::sync::Arc::new(world);
			gui.path.push_str(&format!(" bones {:?}", parts.iter().map(|(_, bones)| bones).collect::<Vec<_>>()));
		}
	}
	let parts = bare(&scene.parts);
	let mut text = String::new();
	let _ = write!(text, "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {lineage:?}", parts, scene.lights, scene.beams, scene.highlights, scene.kept_glass, scene.particles, scene.trails, guis, scene.skipped_guis, scene.environment, scene.materials, scene.warnings);
	let _ = write!(text, " {:?} {:?} {:?} {:?}", scene.live, scene.setting, scene.time, scene.play);
	text
}

/// Whether two property values are the same: equal, or written the same (a NaN equals a NaN: a CFrame whose position is
/// NaN is the same CFrame, which `==` says is not).
#[doc(hidden)]
pub fn same_variant(a: &rbx_dom_weak::types::Variant, b: &rbx_dom_weak::types::Variant) -> bool {
	// (and at the recording's precision: a part's frame the kept document works out through its joints is the recorded one
	// but for the recording's rounding, as in the scene: [`same_at_recording_precision`])
	a == b || same_at_recording_precision(&format!("{a:?}"), &format!("{b:?}"))
}

/// How far apart two of a scene's numbers may be and be the same: the recording keeps five decimals (r-engine
/// `record::encode::round`), so a value the kept walk works out from it (a part's frame through its joints) and the
/// recorded one may part in the fifth decimal.
const RECORDED_PRECISION: f64 = 2e-5;

/// Whether two scenes as text ([`compared`]) are the same at the recording's precision: the same text, but for numbers
/// [`RECORDED_PRECISION`] apart or less.
#[doc(hidden)]
pub fn same_at_recording_precision(a: &str, b: &str) -> bool {
	if a == b {
		return true;
	}
	let number_at = |text: &[u8], at: usize| -> Option<(f64, usize)> {
		let mut end = at;
		if end < text.len() && text[end] == b'-' {
			end += 1;
		}
		let digits = end;
		while end < text.len() && (text[end].is_ascii_digit() || text[end] == b'.' || ((text[end] == b'e' || text[end] == b'E') && end > digits) || ((text[end] == b'-' || text[end] == b'+') && end > digits && matches!(text[end - 1], b'e' | b'E'))) {
			end += 1;
		}
		if end == digits || !text[digits].is_ascii_digit() {
			return None;
		}
		std::str::from_utf8(&text[at..end]).ok()?.parse::<f64>().ok().map(|value| (value, end))
	};
	let (a, b) = (a.as_bytes(), b.as_bytes());
	let (mut i, mut j) = (0, 0);
	while i < a.len() && j < b.len() {
		// (a number starts where the text before it is not part of a name: what follows a letter or `_` is a name's)
		let starts = |text: &[u8], at: usize| at == 0 || !(text[at - 1].is_ascii_alphanumeric() || text[at - 1] == b'_' || text[at - 1] == b'.');
		if starts(a, i) && starts(b, j)
			&& let (Some((x, end_a)), Some((y, end_b))) = (number_at(a, i), number_at(b, j))
		{
			if (x - y).abs() > RECORDED_PRECISION && !(x.is_nan() && y.is_nan()) {
				return false;
			}
			(i, j) = (end_a, end_b);
			continue;
		}
		if a[i] != b[j] {
			return false;
		}
		i += 1;
		j += 1;
	}
	i == a.len() && j == b.len()
}

/// Where two documents of the same referents differ: an instance's parent, children's order or a property; None when
/// they do not.
fn differs(a: &Document, b: &Document) -> Option<String> {
	for instance in a.dom.descendants() {
		let referent = instance.referent();
		let Some(other) = b.dom.get_by_ref(referent) else {
			return Some(format!("{} is not in the kept document", a.path_of(referent)));
		};
		if instance.parent() != other.parent() {
			return Some(format!("{}: parent {:?}, kept {:?}", a.path_of(referent), instance.parent(), other.parent()));
		}
		if instance.children() != other.children() {
			return Some(format!("{}: children {:?}, kept {:?}", a.path_of(referent), instance.children(), other.children()));
		}
		for (name, value) in &instance.properties {
			if !other.properties.get(name).is_some_and(|other| same_variant(value, other)) {
				return Some(format!("{}.{name}: {value:?}, kept {:?}", a.path_of(referent), other.properties.get(name)));
			}
		}
		for name in other.properties.keys() {
			if !instance.properties.contains_key(name) {
				return Some(format!("{}.{name}: none, kept {:?}", a.path_of(referent), other.properties.get(name)));
			}
		}
	}
	if a.roots != b.roots {
		return Some("the roots".into());
	}
	None
}

#[cfg(test)]
mod terrain_tests;
#[cfg(test)]
mod tests;
