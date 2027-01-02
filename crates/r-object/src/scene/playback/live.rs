//! A resolution a live scene keeps from frame to frame ([`crate::scene::live`]): resolved once, then extended by each
//! take's new frames, actions, motion keys, camera keys and instances, and applied to a document kept at the latest
//! frame's state by setting only what the take changed.
//!
//! The rule it keeps: after each take, it and the document it applies to are what resolving the whole recording anew at
//! the latest frame gives, and what [`Resolved::apply_state`] makes of the file's document then
//! ([`crate::scene::live::Live`] checks it frame by frame under `R_OBJECT_LIVE_CHECK`). Each piece is worked out by the code
//! that resolves a recording at once ([`effect_events`], [`StateEvents::add`], [`track_key`], [`file_timeline`]), on the
//! new entries only: a recording's entries come in time order, so what an earlier take worked out stays as it was, and the
//! new events go after it. Where that does not hold (an entry before the last one, an action of a kind whose effect
//! reaches back or forward in time, a new instance an earlier path could name) the take says so ([`Grown::anew`]) and
//! the live scene resolves the recording anew. One entry before the last is taken up: a parenting of an instance that came
//! in the same take (a recorder hides an instance that appears later by taking it out of the world from the start), which
//! changes nothing an earlier take worked out ([`parents_only`]).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use anyhow::Result;
use glam::{Affine3A, Vec3};
use rbx_dom_weak::types::{Ref, Variant};

use super::live_emitters::NEED_MARGIN;
use super::{
	Action, Channel, ChannelState, Document, Emit, Event, Movers, Mover, PathCache, Paths, Playback, PreparedViewer, Resolved, StateEvents, StateTouched, Timeline, TimelineSink, Track, TrailAnchor, Burst,
	descendants, effect_events, file_timeline, out_of_world_timeline, props, quantize, rest_cframe, system_key, track_key, world_runs, world_spans,
};

/// What a live scene's resolution keeps beside its own fields ([`Resolved::live`]).
pub(super) struct Extra {
	take: u64,
	/// Roblox's own GUI is left out (a live scene without the screen: [`crate::scene::live::Live::without_screen`])
	pub(super) no_chrome: bool,
	/// Each emitter's view over the frames so far ([`Resolved::watched_live`])
	pub(super) views: parking_lot::Mutex<HashMap<(Ref, u64), ViewScan>>,
	/// What stays of the births of emitters that aren't drawn now, or were in the state before this one
	pub(super) births: parking_lot::Mutex<HashMap<(Ref, u64), super::live_emitters::Drawn>>,
	/// What the Emits gave, through the last frame swept, of the emitters that waited to be drawn again
	pub(super) called: parking_lot::Mutex<HashMap<Ref, super::live_emitters::Called>>,
	/// Precomputed camera frustum params parallel to `Resolved::playback.viewer` (avoids per-emitter `tan`/`sqrt`).
	pub(super) prepared_viewer: Vec<PreparedViewer>,
	/// Each effect's timeline's version: a view masks it again when it changes
	versions: HashMap<Ref, u64>,
	/// The tracks the last take gave keys, and the moment after which their poses may differ from before
	pub(super) track_from: HashMap<usize, f32>,
	/// First frame at which a new CFrame or parent assignment takes effect.
	pub(super) written_from: f32,
	/// First frame an action of the last take moves something in or parents it (a trail scanned through it already is
	/// scanned again)
	pub(super) placed_from: f32,
	/// Earliest change across tracks, for mounts that can have changed parents.
	pub(super) motion_from: f32,
	/// Each emitter's history from the frame before ([`super::live_emitters`])
	pub(super) emitters: parking_lot::Mutex<super::live_emitters::LiveEmitters>,
	/// What else the last take changed that an emitter's history is worked out from: the effects whose timelines it
	/// changed; whether instances came or went or moved under others, or the movers were found again (any emitter's
	/// place may have changed: `places` too); the channels it gave states; and the instances whose place-making
	/// channels changed (a new channel, an attachment's: what an emitter's place on its track follows)
	pub(super) touched: HashSet<Ref>,
	pub(super) structure: bool,
	pub(super) channels: Vec<usize>,
	pub(super) places: bool,
	pub(super) place_refs: Vec<Ref>,
	/// Some channel is new (a property the playback had not set before)
	pub(super) new_channels: bool,
	/// What the last frame's live particles read of the past ([`Needs`])
	pub(super) needs: parking_lot::Mutex<Needs>,
	/// What the effects drawn last are about
	pub(super) mounts: parking_lot::Mutex<Mounts>,
	/// Burst ordinals and particle counts before the last compacted clear.
	pub(super) prior: HashMap<Ref, (u64, u64)>,
	/// The channels the last take gave a value for a frame drawn before, by index, and the first such frame: only those a view goes by
	/// ([`super::Ways`])
	late_sets: HashMap<usize, f32>,
	/// The frames before this are swept ([`LiveState::begin_sweep`]): what an emitter's view is worked out from can be forgotten there, and
	/// what was seen stays.
	pub(super) swept: f32,
	/// Keys, states or actions of the recording are gone ([`crate::scene::live::Live::forget_before`])
	pub(super) forgot: bool,
}

/// Each ForceField drawn last, by system, with what it is about ([`ParticleEmitter::mount`]), and whether one came to be about something since the last
/// sweep: the places of all its particles go by the past of that ([`Resolved::birth_mount`]), and a sweep's answer knows only what was drawn.
///
/// [`ParticleEmitter::mount`]: crate::scene::particles::ParticleEmitter::mount
#[derive(Default)]
pub(super) struct Mounts {
	drawn: Vec<(Ref, Ref)>,
	anew: bool,
}

impl Mounts {
	pub(super) fn draw(&mut self, document: &Document, particles: &[crate::scene::particles::ParticleEmitter]) {
		super::visited(particles.len());
		let about = |emitter: &crate::scene::particles::ParticleEmitter| Some((emitter.referent?, emitter.mount.filter(|mount| mount.is_some())?));
		let now = || particles.iter().filter_map(about).filter(|drawn| document.dom.get_by_ref(drawn.0).is_some_and(|instance| instance.class == "ForceField"));
		if now().eq(self.drawn.iter().copied()) {
			return;
		}
		let before: HashSet<_> = std::mem::replace(&mut self.drawn, now().collect()).into_iter().collect();
		self.anew |= self.drawn.iter().any(|drawn| !before.contains(drawn));
	}
}

/// How far back the last frame's live particles read ([`Resolved::live_particles`]): an emitter worked out again reads its
/// track and the properties of its place's chain at each live birth's frame, so a track keeps its keys, and a channel of
/// those instances its states, back to the oldest of them ([`LiveState::forget_motion`], [`LiveState::forget_channel`]).
#[derive(Clone, Default)]
pub(super) struct Needs {
	/// By track: the frame of the oldest live birth of an emitter on it
	pub(super) tracks: HashMap<usize, f32>,
	/// By instance (each emitter, and the instances its place is worked out from): the same
	pub(super) refs: HashMap<Ref, f32>,
	/// By emitter: its oldest live birth, for its Emits and Clears. Older than in `refs` where sets no longer
	/// place it ([`Resolved::live_particles`])
	pub(super) own: HashMap<Ref, f32>,
	/// By emitter: its oldest live birth, but none older than the longest life, for what its particles keep of the emitter's own
	/// properties ([`super::live_emitters::born_with`]) and for what moved them on their way ([`super::FORCES`]), whatever `refs` and
	/// `own` have for it
	pub(super) born: HashMap<Ref, f32>,
	/// The oldest live birth of an emitter whose place is not known (every list keeps back to it)
	pub(super) all: Option<f32>,
	/// By instance and by track: what of a past from before all those is still read. An emitter whose clock stands still can have particles out
	/// from long ago: a list keeps what it says at those moments, and nothing in between ([`Resolved::old_needs`])
	pub(super) moments: HashMap<Ref, Moments>,
	pub(super) track_moments: HashMap<usize, Moments>,
	/// All of them
	pub(super) every_moment: Moments,
	/// The oldest live birth, but none older than the longest life, of the emitters whose particles take over a velocity: any part can be the one whose
	/// told Velocity is read there and at all the moments, as it is that of the part an Attachment is on once they are drawn ([`Resolved::lender`])
	pub(super) told: Option<f32>,
}

/// Whether a part is told how fast it goes by `property`.
pub(super) fn tells(property: &str) -> bool {
	matches!(property, "Velocity" | "RotVelocity")
}

/// Moments that lists are read at, up to [`NEED_MARGIN`] off each: in order, by the emitter that reads them, and once all do in one list ([`Moments::join`]).
#[derive(Clone, Default)]
pub(super) struct Moments(pub(super) Vec<Arc<[f32]>>);

impl Moments {
	/// Makes one list of them all: what is looked up in them then goes through no more with each emitter that reads them.
	pub(super) fn join(&mut self) {
		// (many emitters read the same ones at which physics took a part: one list already)
		self.0.sort_unstable_by_key(|moments| moments.as_ptr() as usize);
		self.0.dedup_by(|a, b| Arc::ptr_eq(a, b));
		if self.0.len() > 1 {
			let mut all = self.0.concat();
			super::visited(all.len());
			all.sort_unstable_by(f32::total_cmp);
			all.dedup();
			self.0 = vec![all.into()];
		}
	}

	/// Which of a list's `entries`, each holding from its moment on, are read: at each moment the one that holds, and `next` more where it goes on
	/// to those (a key is on its way to the next).
	fn read<T>(&self, entries: &[T], next: usize, at: impl Fn(&T) -> f32) -> Vec<usize> {
		let by = |t: f32| entries.partition_point(|entry| at(entry) <= t + 1e-6);
		let mut read: Vec<usize> = Vec::new();
		super::visited(self.0.iter().map(|moments| moments.len()).sum());
		for &moment in self.0.iter().flat_map(|moments| moments.iter()) {
			read.extend(by(moment - NEED_MARGIN).saturating_sub(1)..(by(moment + NEED_MARGIN) + next).min(entries.len()));
		}
		read.sort_unstable();
		read.dedup();
		read
	}

	/// Whether something is read that holds `from` one moment `to` another.
	fn within(&self, from: f32, to: f32) -> bool {
		super::visited(self.0.len());
		self.0.iter().any(|moments| moments.get(moments.partition_point(|&at| at + NEED_MARGIN < from - 1e-6)).is_some_and(|&at| at - NEED_MARGIN < to))
	}
}

/// Drops a list's first `count` entries but for those `kept` (their indices, in order).
pub fn drop_but<T>(list: &mut Vec<T>, count: usize, kept: &[usize]) {
	if kept.is_empty() {
		list.drain(..count);
		return;
	}
	let (mut index, mut kept) = (0, kept.iter().peekable());
	list.retain(|_| {
		index += 1;
		kept.next_if_eq(&&(index - 1)).is_some() || index > count
	});
}

impl Needs {
	/// Keeps what `at` was from `oldest` on, and the `track` that moves it.
	pub(super) fn keep(&mut self, at: Ref, track: Option<usize>, oldest: f32) {
		let from = self.refs.entry(at).or_insert(oldest);
		*from = from.min(oldest);
		if let Some(track) = track {
			let from = self.tracks.entry(track).or_insert(oldest);
			*from = from.min(oldest);
		}
	}

	/// A list's cut no later than what reads it: `cut`, or the oldest birth `track` or `referent` reads back to.
	pub(super) fn floor(&self, cut: f32, track: Option<usize>, referent: Option<Ref>) -> f32 {
		let mut floor = cut;
		if let Some(all) = self.all {
			floor = floor.min(all);
		}
		if let Some(at) = track.and_then(|track| self.tracks.get(&track)) {
			floor = floor.min(*at);
		}
		if let Some(at) = referent.and_then(|referent| self.refs.get(&referent)) {
			floor = floor.min(*at);
		}
		floor
	}

	/// The same for a list of `referent`'s `property`.
	pub(super) fn floor_of(&self, cut: f32, referent: Ref, property: &str) -> f32 {
		let cut = self.told.filter(|_| tells(property)).map_or(cut, |told| cut.min(told));
		match self.born.get(&referent) {
			Some(&at) if super::live_emitters::born_with(property) || super::FORCES.contains(&property) => self.all.map_or(cut, |all| cut.min(all)).min(at),
			_ => self.floor(cut, None, Some(referent)),
		}
	}

	/// The moments a list of `referent`'s `property` is read at besides.
	fn moments_of(&self, referent: Ref, property: &str) -> Option<&Moments> {
		if self.told.is_some() && tells(property) {
			return Some(&self.every_moment);
		}
		self.moments.get(&referent).filter(|_| read_back(property))
	}
}

impl Extra {
	/// The version of an effect's timeline: it changes with the timeline.
	pub(super) fn version(&self, referent: Ref) -> u64 {
		self.versions.get(&referent).copied().unwrap_or(0)
	}

	/// Notes an effect's timeline changed.
	fn bump(&mut self, referent: Ref) {
		*self.versions.entry(referent).or_default() += 1;
		self.touched.insert(referent);
	}
}

/// Frustum margin band (in studs) within which past frames of a `TrailAnchor::Dynamic` emitter are
/// recorded as border frames and re-checked on ULP-level `(inv, cframe)` drift.
const DYNAMIC_BORDER_BAND: f32 = 1.0;

/// Margin-verified incremental view state for a `TrailAnchor::Dynamic` emitter: proves all past frames
/// outside [`DYNAMIC_BORDER_BAND`] keep the exact same visibility under ULP-level `(inv, cframe)` drift,
/// and re-evaluates only the few border frames.
struct DynamicViewState {
	track: usize,
	/// Reference `inv * cframe` from when the scan started.
	ref_local: Affine3A,
	/// Max `||(inv_k * cframe_k).translation - ref_local.translation||` over all frames scanned since.
	max_local_drift: f32,
	/// Max `||(inv_k * cframe_k).matrix3 - ref_local.matrix3||_F` over all frames scanned since.
	max_turn: f32,
	/// Max [`crate::scene::particles::Way::reach`] of the box over the frames scanned: a turn moves its middle and its
	/// sides by less than four times that.
	max_reach: f32,
	/// Max `||inv.matrix3||_F * ||cframe.translation|| + ||inv.translation||` over all frames scanned since.
	max_cf_scale: f32,
	/// Max `||tracks[track].pose(frame).matrix3||_F` over them.
	max_p_mat_norm: f32,
	/// Max `||tracks[track].pose(frame).translation||` over them.
	max_p_trans_norm: f32,
	/// Past frames not swept yet, `(grid_index, viewer_index, seen)`, within [`DYNAMIC_BORDER_BAND`] of any frustum plane.
	border_frames: Vec<(usize, usize, bool)>,
}

#[inline]
fn mat3a_frob(m: glam::Mat3A) -> f32 {
	(m.x_axis.length_squared() + m.y_axis.length_squared() + m.z_axis.length_squared()).sqrt()
}

/// An emitter's timeline as it went through it with what was seen of it.
struct Masked {
	timeline: Arc<Timeline>,
	/// The version of the emitter's it was masked from
	version: u64,
	/// How much of the view it holds
	turns: usize,
	/// What was swept as it was masked: what came of the calls before this stands, whatever came late since
	swept: f32,
}

/// An emitter's view as [`Resolved::watched_timeline`] works it out, through the frames scanned so far.
pub(super) struct ViewScan {
	take: u64,
	/// What it was worked out for: the emitter's frame, bit for bit ([`view_key`])
	key: Vec<u32>,
	/// The channels it goes by ([`Resolved::sent_by`])
	sent_by: Vec<usize>,
	/// The emitter's way now, and the box of one that stands still and that nothing changes
	cached_way: Option<(crate::scene::particles::Way, Option<(Vec3, Vec3)>)>,
	/// Margin-verified state for incremental `TrailAnchor::Dynamic` scanning.
	dynamic: Option<DynamicViewState>,
	/// The grid's frames scanned
	frames: usize,
	/// The viewer's key the last frame scanned was seen from
	viewer: usize,
	/// (the static emitter's: the viewer key it last looked from, and what it saw)
	last_viewer: usize,
	last_seen: f32,
	/// (from, seen, the frame it starts at)
	view: Vec<(f32, f32, usize)>,
	masked: Option<Masked>,
	/// What the clocks seen through it go on from ([`LiveState::fold_clocks`])
	folded: Option<Arc<super::Folded>>,
	/// Whether frames in which its emitter was drawn are still to be scanned, or again ([`ViewScan::taken_up`])
	behind: bool,
}

/// What a take changed of a [`LiveState`]'s resolution, which [`LiveState::apply`] sets in the document drawn.
#[derive(Default)]
#[doc(hidden)]
pub struct Grown {
	/// Why it could not be extended: the recording is resolved anew
	#[doc(hidden)]
	pub anew: Option<&'static str>,
	channels: Vec<usize>,
	tracks: Vec<usize>,
	/// Previously active tracks whose `last_key.0 >= prev_time`, needing one final `apply` after time advances past their last key.
	settle_tracks: Vec<usize>,
	/// The movers were found again (a new moving target)
	movers: bool,
	/// New movers (in new instances)
	new_movers: usize,
	parents: Vec<usize>,
	refs: Vec<usize>,
	file_refs: Vec<(Ref, &'static str)>,
	grafted: Vec<Ref>,
}

/// Sparse delta between the file [`Document`] and the latest applied frame state over a single
/// shared `Document`, avoiding duplicating untouched instances and properties in [`crate::scene::live::Live`].
#[doc(hidden)]
pub struct FileOverlay {
	/// True while `document` holds the applied frame state (and `props`/`seeds` hold file values).
	/// False while `document` holds the file state (and `props`/`seeds`/`applied_*` hold applied values).
	in_applied: bool,
	/// When `in_applied == true`: original file value (`None` = unset in file) of each modified property, by instance.
	/// When `in_applied == false`: saved applied value (`None` = unset in applied) of each modified property.
	props: HashMap<Ref, Vec<(rbx_dom_weak::Ustr, Option<Variant>)>, foldhash::fast::RandomState>,
	/// Original file parent for every instance playback has ever reparented.
	file_parent: HashMap<Ref, Ref, foldhash::fast::RandomState>,
	/// Original file children order for every non-null parent that has ever lost or gained a reparented child.
	file_orders: HashMap<Ref, Vec<Ref>, foldhash::fast::RandomState>,
	/// Saved applied parents while `in_applied == false` (only entries where `applied_parent != file_parent`).
	applied_parent: HashMap<Ref, Ref, foldhash::fast::RandomState>,
	/// Saved applied moved-in child orders per non-null target parent while `in_applied == false`.
	applied_moved_in_orders: HashMap<Ref, Vec<Ref>, foldhash::fast::RandomState>,
	/// Swapped with `document.seeds` on `switch_to_file` / `switch_to_applied` (empty while `in_applied == true`).
	seeds: HashMap<Ref, u64>,
}

impl FileOverlay {
	fn from_undo(undo: super::Undo, applied_doc: &Document) -> Self {
		let super::in_scene::Originals { props: originals, file_parent, mut file_orders } = undo.into_originals();
		let mut props: HashMap<Ref, Vec<(rbx_dom_weak::Ustr, Option<Variant>)>, foldhash::fast::RandomState> = HashMap::default();
		for ((referent, name), value) in originals {
			props.entry(referent).or_default().push((name, value));
		}
		// Any non-null target parent that received a moved-in child without losing any of its own
		// file children is not in `undo.parent_orders`; derive its pristine file children by omitting
		// children whose file parent is elsewhere.
		for (&referent, &orig_parent) in &file_parent {
			if let Some(cur_parent) = applied_doc.dom.get_by_ref(referent).map(|instance| instance.parent())
				&& cur_parent.is_some()
				&& cur_parent != orig_parent
				&& !file_orders.contains_key(&cur_parent)
			{
				let orig_children: Vec<Ref> = applied_doc
					.dom
					.get_by_ref(cur_parent)
					.map(|instance| {
						instance
							.children()
							.iter()
							.copied()
							.filter(|child| file_parent.get(child).copied().unwrap_or(cur_parent) == cur_parent)
							.collect()
					})
					.unwrap_or_default();
				file_orders.insert(cur_parent, orig_children);
			}
		}
		Self {
			in_applied: true,
			props,
			file_parent,
			file_orders,
			applied_parent: HashMap::default(),
			applied_moved_in_orders: HashMap::default(),
			seeds: HashMap::new(),
		}
	}

	/// Swaps the properties and seeds held here with `doc`'s own.
	fn swap_values(&mut self, doc: &mut Document) {
		for (&referent, values) in &mut self.props {
			swap_held(doc, referent, values);
		}
		doc.swap_seeds(&mut self.seeds);
	}

	/// Swaps the properties held here of `targets` alone (each there once) with `doc`'s own: these instances read as the file has
	/// them until it is called again. Only while `doc` holds the applied state.
	#[doc(hidden)]
	pub fn swap_targets(&mut self, doc: &mut Document, targets: &[Ref]) {
		debug_assert!(self.in_applied || targets.is_empty());
		for &referent in targets {
			if let Some(values) = self.props.get_mut(&referent) {
				swap_held(doc, referent, values);
			}
		}
	}

	/// Whether `doc` holds the applied state.
	#[doc(hidden)]
	pub fn in_applied(&self) -> bool {
		self.in_applied
	}

	/// Restores `doc` to the exact file state, saving the current applied values inside this overlay.
	#[doc(hidden)]
	pub fn switch_to_file(&mut self, doc: &mut Document) {
		if !self.in_applied {
			return;
		}
		self.swap_values(doc);
		self.applied_parent.clear();
		self.applied_moved_in_orders.clear();
		for (&referent, &orig_parent) in &self.file_parent {
			let cur = doc.dom.get_by_ref(referent).map_or(Ref::none(), |instance| instance.parent());
			if cur != orig_parent {
				self.applied_parent.insert(referent, cur);
			}
		}
		for &cur_parent in self.applied_parent.values() {
			if cur_parent.is_some() && !self.applied_moved_in_orders.contains_key(&cur_parent) {
				let moved: Vec<Ref> = doc
					.dom
					.get_by_ref(cur_parent)
					.map(|instance| {
						instance
							.children()
							.iter()
							.copied()
							.filter(|child| self.applied_parent.get(child) == Some(&cur_parent))
							.collect()
					})
					.unwrap_or_default();
				self.applied_moved_in_orders.insert(cur_parent, moved);
			}
		}
		let mut remaining: HashMap<Ref, Ref, foldhash::fast::RandomState> = self
			.applied_parent
			.keys()
			.filter_map(|&referent| self.file_parent.get(&referent).map(|&fp| (referent, fp)))
			.collect();
		for (&parent, order) in &self.file_orders {
			if !parent.is_some() {
				continue;
			}
			for &child in order {
				if remaining.get(&child) == Some(&parent) {
					doc.dom.transfer_within(child, parent);
					remaining.remove(&child);
				}
			}
		}
		for (referent, orig_parent) in remaining {
			if doc.dom.get_by_ref(referent).is_some() {
				doc.dom.transfer_within(referent, orig_parent);
			}
		}
		for (&parent, order) in &self.file_orders {
			if !parent.is_some() {
				continue;
			}
			let prefix = match doc.dom.get_by_ref(parent) {
				Some(instance) => {
					let current = instance.children();
					if current == order.as_slice() {
						continue;
					}
					current.iter().zip(order).take_while(|(a, b)| a == b).count()
				}
				None => continue,
			};
			for &child in &order[prefix..] {
				if doc.dom.get_by_ref(child).is_some_and(|instance| instance.parent() == parent) {
					doc.dom.transfer_within(child, parent);
				}
			}
		}
		self.in_applied = false;
	}

	/// Restores `doc` from the file state back to the latest applied frame state (preserving any new
	/// children grafted while in file state).
	#[doc(hidden)]
	pub fn switch_to_applied(&mut self, doc: &mut Document) {
		if self.in_applied {
			return;
		}
		self.swap_values(doc);
		for (&parent, order) in &mut self.file_orders {
			if let Some(instance) = doc.dom.get_by_ref(parent) {
				order.clear();
				order.extend_from_slice(instance.children());
			}
		}
		let mut detached: HashSet<Ref, foldhash::fast::RandomState> = HashSet::default();
		for (&parent, order) in &self.file_orders {
			if !parent.is_some() {
				continue;
			}
			for &child in order.iter().rev() {
				if self.applied_parent.contains_key(&child) && detached.insert(child) {
					doc.dom.transfer_within(child, Ref::none());
				}
			}
		}
		for &referent in self.applied_parent.keys() {
			if detached.insert(referent) && doc.dom.get_by_ref(referent).is_some() {
				doc.dom.transfer_within(referent, Ref::none());
			}
		}
		for (target, moved) in self.applied_moved_in_orders.drain() {
			for child in moved {
				if doc.dom.get_by_ref(child).is_some() && doc.dom.get_by_ref(target).is_some() {
					doc.dom.transfer_within(child, target);
				}
			}
		}
		self.applied_parent.clear();
		self.in_applied = true;
	}

	#[inline]
	fn record_prop(&mut self, referent: Ref, name: rbx_dom_weak::Ustr, current: Option<Variant>) {
		debug_assert!(self.in_applied && !self.holds(referent, name));
		self.props.entry(referent).or_default().push((name, current));
	}

	#[inline]
	fn holds(&self, referent: Ref, name: rbx_dom_weak::Ustr) -> bool {
		self.held(referent, name).is_some()
	}

	#[inline]
	fn held(&self, referent: Ref, name: rbx_dom_weak::Ustr) -> Option<&Option<Variant>> {
		self.props.get(&referent)?.iter().find(|(held, _)| *held == name).map(|(_, value)| value)
	}

	#[inline]
	fn file_prop<'a>(&'a self, applied_doc: &'a Document, referent: Ref, name: rbx_dom_weak::Ustr) -> Option<&'a Variant> {
		debug_assert!(self.in_applied);
		match self.held(referent, name) {
			Some(saved) => saved.as_ref(),
			None => applied_doc.dom.get_by_ref(referent).and_then(|instance| instance.properties.get(&name)),
		}
	}

	#[inline]
	fn file_parent(&self, applied_doc: &Document, referent: Ref) -> Ref {
		debug_assert!(self.in_applied);
		self.file_parent
			.get(&referent)
			.copied()
			.unwrap_or_else(|| applied_doc.dom.get_by_ref(referent).map_or(Ref::none(), |instance| instance.parent()))
	}

	#[inline]
	fn file_children<'a>(&'a self, applied_doc: &'a Document, parent: Ref) -> &'a [Ref] {
		debug_assert!(self.in_applied);
		match self.file_orders.get(&parent) {
			Some(order) => order.as_slice(),
			None => applied_doc.dom.get_by_ref(parent).map_or(&[], |instance| instance.children()),
		}
	}

	fn record_reparent(&mut self, applied_doc: &Document, referent: Ref, now_parent: Ref, target: Ref) {
		debug_assert!(self.in_applied);
		self.file_parent.entry(referent).or_insert(now_parent);
		if now_parent.is_some() {
			self.file_orders.entry(now_parent).or_insert_with(|| {
				applied_doc.dom.get_by_ref(now_parent).map(|instance| instance.children().to_vec()).unwrap_or_default()
			});
		}
		if target.is_some() {
			self.file_orders.entry(target).or_insert_with(|| {
				applied_doc.dom.get_by_ref(target).map(|instance| instance.children().to_vec()).unwrap_or_default()
			});
		}
	}
}

/// Swaps the values held of an instance with its own.
fn swap_held(doc: &mut Document, referent: Ref, values: &mut [(rbx_dom_weak::Ustr, Option<Variant>)]) {
	if let Some(instance) = doc.dom.get_by_ref_mut(referent) {
		for (name, other) in values {
			*other = match other.take() {
				Some(value) => instance.properties.insert(*name, value),
				None => instance.properties.remove(name),
			};
		}
	}
}

/// What [`LiveState::grow`] reads of the file that the applied document can hold otherwise.
#[doc(hidden)]
pub enum FileReads {
	/// The properties of these instances alone, each there once
	Targets(Vec<Ref>),
	/// Any instance's, or where the instances are
	All,
}

enum FileView<'a> {
	Dual(&'a Document),
	Single(&'a mut FileOverlay),
}

impl FileView<'_> {
	/// Record the original value once in single-document mode, and report only actual changes.
	fn write_property(&mut self, applied: &mut Document, referent: Ref, name: rbx_dom_weak::Ustr, value: Option<Variant>, changes: &mut Changes) {
		let Some(instance) = applied.dom.get_by_ref(referent) else {
			return;
		};
		if instance.properties.get(&name) == value.as_ref() {
			return;
		}
		// a part moved or resized keeps the random draws of where it was loaded (Part::seed)
		if matches!(name.as_str(), "CFrame" | "Size") {
			applied.keep_seed(referent);
		}
		if let Some(instance) = applied.dom.get_by_ref_mut(referent) {
			if let FileView::Single(overlay) = self
				&& !overlay.holds(referent, name)
			{
				overlay.record_prop(referent, name, instance.properties.get(&name).cloned());
			}
			match value {
				Some(value) => {
					if let Some(slot) = instance.properties.get_mut(&name) {
						*slot = value;
					} else {
						instance.properties.insert(name, value);
					}
				}
				None => {
					instance.properties.remove(&name);
				}
			}
		}
		changes.props.push((referent, name));
	}
}

pub use super::in_scene::Changes;

/// File poses and overrides parallel to [`Movers::list`].
#[derive(Clone, Copy)]
struct MoverCache {
	rest: Option<Affine3A>,
	is_self: bool,
	has_override: bool,
}

/// Readers of the posed frame, indexed only as far as the next tracked attachment.
/// Marking that attachment in parent-first order propagates to the rest of the chain.
struct AttachmentFrames {
	order: Vec<(Ref, usize)>,
	readers: HashMap<Ref, Vec<usize>>,
	boxes: HashSet<Ref>,
	dirty: Vec<bool>,
}

impl AttachmentFrames {
	fn new(r: &Resolved<'_>, document: &Document) -> Self {
		let order = r.ordered_attachments(document);
		let mut readers: HashMap<Ref, Vec<usize>> = HashMap::new();
		let mut boxes = HashSet::new();
		for (index, &(referent, _)) in order.iter().enumerate() {
			readers.entry(referent).or_default().push(index);
			let mut current = document.dom.get_by_ref(referent).expect("tracked attachment").parent();
			while let Some(instance) = document.dom.get_by_ref(current) {
				if instance.class == "Terrain" || props::is_a(instance, "WorldRoot") {
					break;
				}
				if props::is_a(instance, "Model") {
					readers.entry(current).or_default().push(index);
					if let Some(primary) = props::reference(instance, "PrimaryPart")
						&& crate::scene::beams::primary_part(document, primary).is_some()
					{
						readers.entry(primary).or_default().push(index);
					} else if props::cframe(instance, "WorldPivotData").is_none() {
						boxes.insert(current);
					}
					break;
				}
				let part = props::is_a(instance, "BasePart");
				if part || props::is_a(instance, "Attachment") {
					readers.entry(current).or_default().push(index);
					if part || r.track_by_ref.contains_key(&current) {
						break;
					}
				}
				current = instance.parent();
			}
		}
		Self { dirty: vec![true; order.len()], order, readers, boxes }
	}

	fn mark(&mut self, referent: Ref) {
		if let Some(indices) = self.readers.get(&referent) {
			for &index in indices {
				self.dirty[index] = true;
			}
		}
	}

	fn update(&mut self, r: &Resolved<'_>, document: &Document, grown: &Grown, changes: &Changes) {
		if self.order.is_empty() {
			return;
		}
		if !changes.parents.is_empty() || !changes.came.is_empty()
			|| grown.refs.iter().any(|&index| r.refs[index].1 == "PrimaryPart")
			|| grown.file_refs.iter().any(|&(_, name)| name == "PrimaryPart")
			|| grown.channels.iter().any(|&index| r.channels[index].property == "WorldPivotData")
		{
			*self = Self::new(r, document);
			return;
		}
		for &track in grown.tracks.iter().chain(&grown.settle_tracks) {
			self.mark(r.tracks[track].referent);
		}
		for &index in &grown.channels {
			let channel = &r.channels[index];
			if channel.property == "CFrame" {
				self.mark(channel.referent);
			}
		}
		for &(referent, name) in &changes.props {
			if matches!(name.as_str(), "CFrame" | "Size" | "PivotOffset" | "WorldPivotData") {
				self.mark(referent);
				if !self.boxes.is_empty() && document.dom.get_by_ref(referent).is_some_and(|instance| props::is_a(instance, "BasePart")) {
					let mut current = referent;
					while let Some(instance) = document.dom.get_by_ref(current) {
						if self.boxes.contains(&current) {
							self.mark(current);
						}
						current = instance.parent();
					}
				}
			}
		}
	}
}

/// By the name a write has in the recording: `Position`, `Orientation` and `Rotation` too, which move the `CFrame`.
pub(super) fn changes_place(name: &str) -> bool {
	matches!(name, "CFrame" | "Position" | "Orientation" | "Rotation" | "PivotOffset" | "WorldPivotData" | "PrimaryPart" | "Size")
}

/// Whether an action moves something or parents it elsewhere.
pub(super) fn places(action: &Action) -> bool {
	action.parent.is_some() || action.set.keys().any(|name| changes_place(name))
}

/// Whether something still out, a particle or a trail's point, goes by `name` as it was back then.
fn read_back(name: &str) -> bool {
	birth_property(name) || super::live_emitters::born_with(name)
}

fn birth_property(name: &str) -> bool {
	changes_place(name) || super::FORCES.contains(&name) || matches!(name, "Enabled" | "TimeScale" | "Lifetime" | "Speed" | "RotSpeed" | "MinLength" | "MaxLength" | "TextureLength" | "TextureMode" | "Attachment0" | "Attachment1" | "Velocity" | "RotVelocity")
}

/// Whether a live scene's timelines keep what an instance's switches and TimeScales were once their actions are forgotten
/// ([`LiveScans::clocks`]): the emitters'.
fn keeps_clock(document: &Document, referent: Ref) -> bool {
	document.dom.get_by_ref(referent).is_some_and(|instance| matches!(instance.class.as_str(), "ParticleEmitter" | "Fire" | "Smoke" | "Sparkles"))
}

/// Whether an action switches effects or sets their TimeScale.
#[doc(hidden)]
pub fn sets_clock(action: &Action) -> bool {
	action.enabled.is_some() || action.time_scale.is_some() || action.set.keys().any(|name| clock_property(name))
}

fn clock_property(name: &str) -> bool {
	matches!(name, "Enabled" | "TimeScale")
}

/// The emitters that an effect lasting until it is switched off draws with: which of its systems each is ([`system_key`]), its particles a second
/// before anything changes its Rate, and the longest one lives.
pub(super) fn lasting_emitters(instance: &rbx_dom_weak::Instance) -> Vec<(u64, f32, f32)> {
	if instance.class == "ParticleEmitter" {
		return vec![(0, super::Rates::of_file(instance).file, crate::scene::particles::longest_lifetime(instance))];
	}
	crate::scene::legacy::lasting(instance.class.as_str()).iter().map(|&(name, rate, longest)| (super::system_named(name), rate, longest)).collect()
}

/// How many switches, TimeScales or turns in and out of the view an emitter's clocks go through before they go on from a frame behind them
/// ([`LiveState::fold_clocks`]).
pub(super) const FOLDED_FROM: usize = 256;

/// A write already resolved beyond the last recorded frame. Indices stay valid
/// when old actions are forgotten, since channels and references are append-only.
enum Pending {
	Channel(usize),
	Reference(usize),
	Resolve,
}

/// When each effect was in the world: (time, in the world) at every change
type WorldSpans = HashMap<Ref, Vec<(f32, bool)>>;

/// Move the old timeline lists only while rebuilding. Cleared calls still
/// determine both burst ordinals and particle indices.
#[doc(hidden)]
pub struct LiveScans {
	scans: super::Scans,
	through: Option<f32>,
	prior: HashMap<Ref, (u64, u64)>,
	calls: Vec<(Ref, Vec<Burst>, Vec<f32>)>,
	/// The frame the removed parentings go through, and when each effect was in the world up to it ([`world_spans`])
	worlds: Option<(f32, WorldSpans)>,
	/// The frame the removed switches and TimeScales go through, and each emitter's up to it (a timeline of nothing else)
	clocks: Option<(f32, Vec<(Ref, Timeline)>)>,
	/// The emitters' views and whether each was drawn at the last frame, and the frames that stand of them ([`Extra::swept`])
	views: Vec<((Ref, u64), ViewScan, bool)>,
	/// [`Extra::called`]
	called: HashMap<Ref, super::live_emitters::Called>,
	swept: f32,
	forgot: bool,
}

/// Reads a Fire, Smoke, Sparkles, Explosion or ForceField as if it were under another parent (`scene::legacy::read_on`, which a crate above this
/// one has).
pub type ReadEffect = fn(&Document, Ref, &rbx_dom_weak::Instance, Ref, &mut Vec<String>) -> Vec<crate::scene::particles::ParticleEmitter>;

/// What a sweep goes by ([`LiveState::begin_sweep`]).
struct Sweep {
	/// What it can forget is before this
	cut: f32,
	/// The moment it was worked out at
	time: f32,
	needs: Needs,
	/// How many calls more go by it
	calls: usize,
}

/// For how many calls after the one that worked it out [`Needs`] stands while there are emitters. Finding what those read takes
/// a visit to each of them ([`Resolved::sweep_needs`]), and most calls sweep a small part of the lists.
const SWEEP_STANDS: usize = 15;

/// A recording's resolution a live scene extends take by take (module docs).
#[doc(hidden)]
pub struct LiveState {
	resolved: Resolved<'static>,
	paths: PathCache,
	/// Each channel by the content ID name it also sets ([`Channel::alias`])
	alias_of: HashMap<(Ref, &'static str), usize>,
	/// How much of the playback it holds: actions, each motion's keys, frames, camera keys
	actions: usize,
	keys: Vec<usize>,
	frames: usize,
	viewer: usize,
	/// The actions that reach under their target (effects, switches, a class's instances), by target: what an instance
	/// that comes under it is given ([`LiveState::graft`])
	reaching: HashMap<Ref, Vec<usize>>,
	/// Some action names everything drawn or every child (`""`, `*`): a new instance changes what it names
	wildcards: bool,
	/// The Explosions that went off at 0 for want of an emit ([`Playback::resolve_at`]), and those an emit reaches
	explosions_at_start: HashSet<Ref>,
	emitted: HashSet<Ref>,
	/// The effects (of [`world_runs`] classes) with an instance the playback parents in their file's line, and whether
	/// each is in the world now
	world: HashMap<Ref, bool>,
	/// The latest action's frame, and the latest parenting's
	last_action: f32,
	last_parent: f32,
	/// Latest first, so the next frame takes its writes from the end.
	pending: Vec<(f32, Pending)>,
	/// Frame through which the timelines own calls removed from the recording.
	calls_through: Option<f32>,
	/// Frame through which [`Resolved::out_of_world`] owns parentings removed from the recording.
	parents_through: Option<f32>,
	/// Frame through which the emitters' timelines own switches and TimeScales removed from the recording.
	clocks_through: Option<f32>,
	/// Each parented instance's parent at the latest frame (by its index in [`Resolved::parents`])
	targets: Vec<Ref>,
	/// The instances under each parent that are not its in the file, by their index in [`Resolved::parents`]
	moved_in: HashMap<Ref, BTreeMap<usize, Ref>>,
	/// Each mover's index in [`Movers::list`], by its instance
	mover_index: HashMap<Ref, usize>,
	/// Part and model mover indices by track.
	track_movers: Vec<Vec<usize>>,
	/// Tracked attachments depend on the applied hierarchy, independent of file-space movers.
	attachments: Option<AttachmentFrames>,
	/// Precomputed per-mover data parallel to [`Movers::list`].
	mover_cache: Vec<MoverCache>,
	/// Frame-stamped cache of `tracks[i].delta(time)` so shared parent tracks compute `pose * rest^-1` once per frame.
	delta_cache: Vec<(u64, Affine3A)>,
	apply_epoch: u64,
	/// Reusable buffer for dirty mover indices in `LiveState::apply`.
	scratch_dirty_movers: Vec<usize>,
	/// Track indices whose last key timestamp was `>= resolved.time` at the end of the previous frame
	/// (so `Track::pose(time)` can still change on the next frame even without new keys, e.g. leaving `between(..., 1.0)`).
	unsettled_tracks: Vec<usize>,
	/// Why it cannot be extended at all: each frame is resolved anew
	unsupported: Option<&'static str>,
	/// What the last sweep went by, and how many were worked out
	sweep: Option<Sweep>,
	sweeps: usize,
}

impl LiveState {
	/// The recording resolved at its latest frame, and `applied`, a copy of `file`, brought to that frame's state.
	#[doc(hidden)]
	pub fn new(playback: &Playback, file: &Document, time: f32, no_chrome: bool, fast: bool, applied: &mut Document) -> Result<Self> {
		let mut state = Self::build_on_file(playback, file, time, no_chrome, fast)?;
		let _ = state.resolved.apply_state(applied)?;
		state.resolved.moving.get_mut().clear();
		Ok(state)
	}

	/// Like [`LiveState::new`], but mutates `document` in place from file state to applied state and
	/// returns the sparse [`FileOverlay`] capturing the file baseline without cloning `document`.
	#[doc(hidden)]
	pub fn new_in_place(playback: &Playback, document: &mut Document, time: f32, no_chrome: bool, fast: bool) -> Result<(Self, FileOverlay)> {
		let mut state = Self::build_on_file(playback, document, time, no_chrome, fast)?;
		let undo = state.resolved.apply_state(document)?;
		state.resolved.moving.get_mut().clear();
		let overlay = FileOverlay::from_undo(undo, document);
		Ok((state, overlay))
	}

	fn build_on_file(playback: &Playback, file: &Document, time: f32, no_chrome: bool, fast: bool) -> Result<Self> {
		let paths = Paths::new(file);
		let mut resolved = playback.resolve_with(file, time, &paths)?;
		resolved.for_live(fast);
		let prepared_viewer = resolved.playback.viewer.iter().map(PreparedViewer::of).collect();
		resolved.live = Some(Box::new(Extra {
			take: 0,
			no_chrome,
			views: Default::default(),
			births: Default::default(),
			called: Default::default(),
			prepared_viewer,
			versions: Default::default(),
			track_from: Default::default(),
			written_from: f32::INFINITY,
			placed_from: f32::INFINITY,
			motion_from: f32::INFINITY,
			emitters: Default::default(),
			touched: HashSet::new(),
			structure: false,
			channels: Vec::new(),
			places: false,
			place_refs: Vec::new(),
			new_channels: false,
			needs: Default::default(),
			mounts: Default::default(),
			prior: Default::default(),
			late_sets: Default::default(),
			swept: f32::NEG_INFINITY,
			forgot: false,
		}));
		let alias_of = resolved.channels.iter().enumerate().filter_map(|(index, channel)| channel.alias.map(|alias| ((channel.referent, alias), index))).collect();
		let mut state = Self {
			resolved,
			paths: PathCache::default(),
			alias_of,
			actions: 0,
			keys: playback.motion.iter().map(|motion| motion.keys.len()).collect(),
			frames: playback.frames.as_ref().map_or(0, Vec::len),
			viewer: playback.viewer.len(),
			reaching: HashMap::new(),
			wildcards: false,
			explosions_at_start: HashSet::new(),
			emitted: HashSet::new(),
			world: HashMap::new(),
			last_action: f32::NEG_INFINITY,
			last_parent: f32::NEG_INFINITY,
			pending: Vec::new(),
			calls_through: None,
			parents_through: None,
			clocks_through: None,
			targets: Vec::new(),
			moved_in: HashMap::new(),
			mover_index: HashMap::new(),
			track_movers: Vec::new(),
			attachments: None,
			mover_cache: Vec::new(),
			delta_cache: Vec::new(),
			apply_epoch: 0,
			scratch_dirty_movers: Vec::new(),
			unsettled_tracks: Vec::new(),
			unsupported: (!playback.tweens.is_empty()).then_some("tweens"),
			sweep: None,
			sweeps: 0,
		};
		let paths = Paths::with(file, paths.into_cache());
		for (index, action) in playback.actions.iter().enumerate() {
			state.note(file, &paths, index, action)?;
		}
		state.actions = playback.actions.len();
		state.paths = paths.into_cache();
		let r = &state.resolved;
		if state.last_action > r.time {
			for (i, channel) in r.channels.iter().enumerate() {
				for &(at, _) in channel.events.iter().rev().take_while(|(at, _)| *at > r.time) {
					state.pending.push((at, Pending::Channel(i)));
				}
			}
			for (i, (_, _, events)) in r.refs.iter().enumerate() {
				for &(at, _) in events.iter().rev().take_while(|(at, _)| *at > r.time) {
					state.pending.push((at, Pending::Reference(i)));
				}
			}
			state.pending.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
		}
		for (&referent, timeline) in &r.timelines {
			if file.dom.get_by_ref(referent).is_some_and(|instance| instance.class == "Explosion") && !state.emitted.contains(&referent) && !timeline.emits.is_empty() {
				state.explosions_at_start.insert(referent);
			}
		}
		state.last_parent = r.parents.iter().flat_map(|(_, events)| events.iter().map(|&(at, _)| at)).fold(f32::NEG_INFINITY, f32::max);
		let effects: Vec<Ref> = r.timelines.keys().copied().filter(|&referent| file.dom.get_by_ref(referent).is_some_and(|instance| world_runs(instance.class.as_str()))).collect();
		for referent in effects {
			state.note_world(file, referent);
		}
		let r = &state.resolved;
		let targets: Vec<Ref> = r.parents.iter().map(|(referent, events)| target_at(file, *referent, events, r.time)).collect();
		for (index, &target) in targets.iter().enumerate() {
			let referent = r.parents[index].0;
			if target.is_some() && file.dom.get_by_ref(referent).map(|instance| instance.parent()) != Some(target) {
				state.moved_in.entry(target).or_default().insert(index, referent);
			}
		}
		state.targets = targets;
		state.unsettled_tracks = state.resolved.tracks.iter().enumerate().filter_map(|(i, track)| track.keys.last().is_some_and(|k| k.0 >= state.resolved.time).then_some(i)).collect();
		state.find_movers(file);
		Ok(state)
	}

	/// What [`LiveState::grow`] reads of the file for this take. Pure-motion / camera-only / idle takes read none of it, and sets and
	/// switches on instances whose paths were found before read those alone, with what is under them where they reach there:
	/// single-document mode only else needs to bring back the whole file state, whose cost grows with all a playback ever changed.
	#[doc(hidden)]
	pub fn file_reads(&self, document: &Document, overlay: &FileOverlay, playback: &Playback, grafted: &[Ref], file_refs: &[(Ref, &'static str)]) -> FileReads {
		if !grafted.is_empty() || !file_refs.is_empty() || playback.motion.len() > self.keys.len() {
			return FileReads::All;
		}
		let mut own: HashSet<Ref, foldhash::fast::RandomState> = HashSet::default();
		let mut stack = Vec::new();
		for action in &playback.actions[self.actions.min(playback.actions.len())..] {
			let Some(targets) = self.paths.found.get(&action.target).filter(|_| action.parent.is_none()) else {
				return FileReads::All;
			};
			let effect = action.enabled.is_some() || action.time_scale.is_some() || action.emit.is_some() || action.texture_offset.is_some() || action.clear;
			let reaches_under = effect || action.class.is_some();
			stack.extend_from_slice(targets);
			while let Some(referent) = stack.pop() {
				let Some(instance) = document.dom.get_by_ref(referent) else { continue };
				let reads_others = |(name, value): (&String, &serde_json::Value)| {
					// (an old name's refused value is told by the instance's path, and a reference is an instance found by one)
					instance.class == "TrussPart" && matches!(name.as_str(), "Style" | "style")
						|| super::super::load::replaced(instance.class.as_str(), name).is_some()
						|| value.as_str().is_some_and(|path| !self.paths.found.contains_key(path)) && props::is_reference(instance, name)
				};
				// (a Humanoid's first Health is the file's, which goes by what the file has at its root: chrome::drawn_health)
				if instance.class == "Humanoid"
					&& action.set.contains_key("Health")
					&& !self.resolved.channel_by_key.contains_key(&(referent, "Health"))
					&& overlay.file_orders.contains_key(&document.dom.root_ref())
				{
					return FileReads::All;
				}
				// (where a playback took a child or put one, the file has others under it)
				if action.set.iter().any(reads_others) || reaches_under && overlay.file_orders.contains_key(&referent) {
					return FileReads::All;
				}
				own.insert(referent);
				if reaches_under {
					stack.extend_from_slice(instance.children());
				}
			}
		}
		FileReads::Targets(own.into_iter().collect())
	}

	/// The resolution at the latest frame.
	#[doc(hidden)]
	pub fn resolved(&self) -> &Resolved<'static> {
		&self.resolved
	}

	/// Whether every time-evolving effect in `scene` (particles, ForceField onset, trails, scrolling beams, textured ForceFields)
	/// produces the exact same result from `from` through `to` with no new actions or motion.
	#[doc(hidden)]
	pub fn effects_still(&self, applied: &Document, scene: &crate::scene::Scene, from: f32, to: f32) -> bool {
		if to == from {
			return true;
		}
		let r = &self.resolved;
		for emitter in &scene.particles {
			if emitter.births.as_deref().is_some_and(|births| !births.is_empty()) || !emitter.bursts.is_empty() {
				return false;
			}
			if let Some(referent) = emitter.referent {
				if emitter.mount.is_some() && r.forcefield_onset(applied, referent, to) != r.forcefield_onset(applied, referent, from) {
					return false;
				}
				if let Some(timeline) = r.timelines.get(&referent) {
					if emitter.rate > 0.0
						&& (timeline.enabled_at(from) || timeline.enabled_at(to) || timeline.next_enabled_after(from).is_some_and(|next| next <= to + 1e-6))
					{
						return false;
					}
					if timeline.emits.iter().any(|burst| burst.at > from - 1e-6 && burst.at <= to + 1e-6) {
						return false;
					}
				} else if emitter.enabled && emitter.rate > 0.0 {
					return false;
				}
			} else if emitter.enabled && emitter.rate > 0.0 {
				return false;
			}
		}
		for trail in &scene.trails {
			if !trail.points.is_empty() {
				return false;
			}
			let active = r.timelines.get(&trail.referent).map_or(trail.enabled, |timeline| {
				timeline.enabled_at(from) || timeline.enabled_at(to) || timeline.next_enabled_after(from).is_some_and(|next| next <= to + 1e-6)
			});
			if active {
				return false;
			}
		}
		for beam in &scene.beams {
			if beam.texture_speed != 0.0 {
				let active = r.timelines.get(&beam.referent).is_none_or(|timeline| {
					timeline.enabled_at(from) || timeline.enabled_at(to) || timeline.next_enabled_after(from).is_some_and(|next| next <= to + 1e-6)
				});
				if active {
					return false;
				}
			}
		}
		!scene.parts.iter().any(|part| part.forcefield_texture().is_some())
	}

	/// What its history keeps for a resolution made anew ([`super::Scans`]).
	#[doc(hidden)]
	pub fn into_scans(self) -> super::Scans {
		self.resolved.into_scans(self.actions)
	}

	/// A kept scene also needs the calls a sweep removed from its actions. `playback`: with what came since.
	#[doc(hidden)]
	pub fn into_live_scans(mut self, file: &Document, playback: &Playback) -> LiveScans {
		let newest = self.resolved.grid.last().copied().unwrap_or(f32::NEG_INFINITY);
		let corrected = playback.actions[self.actions.min(playback.actions.len())..].iter().any(|action| self.action_frame(action.at) <= newest);
		let r = &self.resolved;
		// (its calls up to those taken out of the actions are the same then)
		let calls_through = self.calls_through.unwrap_or(f32::NEG_INFINITY);
		let went = |timeline: &Timeline| {
			let emits = timeline.emits[timeline.emits.partition_point(|burst| burst.at <= calls_through)..].to_vec();
			let clears = timeline.clears[timeline.clears.partition_point(|&at| at <= calls_through)..].to_vec();
			let went = Timeline { enabled: timeline.enabled.clone(), time_scale: timeline.time_scale.clone(), spawn_scale: timeline.spawn_scale.clone(), emits, clears, ..Default::default() };
			super::visited(went.lens().iter().sum());
			went
		};
		let went = if corrected { r.timelines.iter().filter(|(id, _)| keeps_clock(file, **id)).map(|(&id, timeline)| (id, went(timeline))).collect() } else { HashMap::new() };
		let mut calls = Vec::new();
		let (mut prior, mut views, mut called, mut swept, mut forgot) = (HashMap::new(), Vec::new(), HashMap::new(), f32::NEG_INFINITY, false);
		if let Some(live) = self.resolved.live.as_mut() {
			(prior, called, swept, forgot) = (std::mem::take(&mut live.prior), std::mem::take(live.called.get_mut()), live.swept, live.forgot);
			views.extend(live.views.get_mut().drain().map(|(key, view)| (key, view, false)));
			views.extend(live.emitters.get_mut().take_views().into_iter().map(|(key, view)| (key, view, true)));
		}
		let mut removed = HashMap::new();
		let clocks = self.clocks_through.map(|through| {
			let r = &self.resolved;
			let clocks = r.timelines.iter().filter(|(id, _)| keeps_clock(file, **id)).map(|(id, timeline)| {
				let raw = r.out_of_world.get(id).map_or(timeline, |(raw, _)| raw);
				let clock = Timeline {
					enabled: raw.enabled[..raw.enabled.partition_point(|&(at, _)| at <= through)].to_vec(),
					// (a TimeScale counts from the frame before the one it is set in: [`super::quantize_step`])
					time_scale: raw.time_scale[..raw.time_scale.partition_point(|&(at, _)| at < through)].to_vec(),
					spawn_scale: raw.spawn_scale[..raw.spawn_scale.partition_point(|&(at, _)| at <= through)].to_vec(),
					folded: raw.folded.clone(),
					..Default::default()
				};
				(*id, clock)
			});
			(through, clocks.collect())
		});
		if let Some(through) = self.calls_through {
			let r = &mut self.resolved;
			for (&id, timeline) in &mut r.timelines {
				let moved = r.out_of_world.get_mut(&id);
				let direct = moved.is_none();
				let raw = moved.map_or(timeline, |(raw, _)| raw);
				if (raw.emits.is_empty() && raw.clears.is_empty()) || !keeps_clock(file, id) {
					continue;
				}
				raw.emits.truncate(raw.emits.partition_point(|burst| burst.at <= through));
				raw.clears.truncate(raw.clears.partition_point(|&at| at <= through));
				// A clear removes earlier births. A burst cancelled on its
				// frame still takes an ordinal, but contributes zero particles.
				// Reparenting can defer calls, so preserve raw order there.
				if direct && let Some(&clear) = raw.clears.last() {
					let n = raw.emits.partition_point(|burst| burst.at < clear);
					let taken = raw.emits[n..].iter().take_while(|burst| burst.at == clear && burst.count == 0).count();
					let n = n + taken;
					if let Some(called) = called.get_mut(&id) {
						called.taken_up(clear, taken, raw.clears.len());
					}
					if n != 0 {
						let (ordinal, particles) = prior.entry(id).or_default();
						*ordinal += n as u64;
						*particles += raw.emits[..n].iter().map(|burst| u64::from(burst.count)).sum::<u64>();
						raw.emits = raw.emits.split_off(n);
						removed.insert(id, n);
					}
					raw.clears = vec![clear];
				}
				if !raw.emits.is_empty() || !raw.clears.is_empty() {
					calls.push((id, std::mem::take(&mut raw.emits), std::mem::take(&mut raw.clears)));
				}
			}
		}
		let through = self.calls_through;
		// The recording still has each instance's last parent, but not when an effect left the world and came back.
		let worlds = self.parents_through.map(|through| {
			let before = |spans: &[(f32, bool)]| spans[..spans.partition_point(|&(at, _)| at <= through)].to_vec();
			(through, self.resolved.out_of_world.iter().map(|(&id, (_, spans))| (id, before(spans))).filter(|(_, spans)| spans.len() > 1).collect())
		});
		let mut scans = self.into_scans();
		for (&(id, _), scan) in scans.scans.iter_mut().chain(&mut scans.rate_prefixes) {
			if let Some(&n) = removed.get(&id) {
				let left = |scan: &mut super::RateScan| scan.burst_rates = scan.burst_rates.iter().skip(n).collect();
				scan.refused.as_deref_mut().into_iter().for_each(left);
				left(scan);
			}
		}
		scans.timelines = went;
		LiveScans { scans, through, prior, calls, worlds, clocks, views, called, swept, forgot }
	}

	/// Splice by frame, never by count. A retained mixed action may have
	/// replayed some of the prefix. World spans are applied to raw calls once.
	#[doc(hidden)]
	pub fn resume(&mut self, mut kept: LiveScans, file: &Document, playback: &Playback) {
		let went = std::mem::take(&mut kept.scans.timelines);
		self.take_up(kept, file, playback);
		let through = |through: Option<f32>| through.unwrap_or(f32::NEG_INFINITY);
		self.resolved.drop_changed(&went, through(self.clocks_through), through(self.calls_through));
	}

	fn take_up(&mut self, kept: LiveScans, file: &Document, playback: &Playback) {
		let clocks = kept.clocks.map(|(through, clocks)| {
			// (one that comes later than anything a sweep leaves out)
			let late = playback.actions[kept.scans.actions.min(playback.actions.len())..].iter().any(|action| sets_clock(action) && self.action_frame(action.at) <= through);
			(through, late, clocks)
		});
		let newest = kept.scans.grid.last().copied().unwrap_or(f32::NEG_INFINITY);
		let corrected = playback.actions[kept.scans.actions.min(playback.actions.len())..].iter().any(|action| self.action_frame(action.at) <= newest);
		let r = &mut self.resolved;
		if let Some(live) = r.live.as_mut() {
			live.forgot = kept.forgot;
		}
		let goes_on = kept.scans.grid.len() <= r.grid.len() && kept.scans.grid.iter().zip(&r.grid).all(|(a, b)| a.to_bits() == b.to_bits());
		r.take_up(kept.scans, file, playback);
		let start = -r.playback.prewarm;
		if let Some(live) = r.live.as_mut() {
			if goes_on {
				live.swept = kept.swept;
				*live.called.get_mut() = kept.called;
			}
			let stand = r.grid.partition_point(|&frame| frame < live.swept);
			let views = live.views.get_mut();
			for (key, mut view, drawn) in kept.views.into_iter().filter(|((id, _), ..)| r.timelines.contains_key(id)) {
				// (one that isn't drawn can't be looked at again until it is: only where something came late)
				view.taken_up(if !goes_on { 0 } else if drawn || corrected { stand } else { usize::MAX }, &r.grid, &r.playback.viewer);
				views.insert(key, view);
			}
		}
		if let Some((through, late, clocks)) = clocks {
			self.clocks_through = Some(through);
			for (id, clock) in clocks {
				let Some(timeline) = r.timelines.get_mut(&id) else { continue };
				let go_on = |now: &mut Timeline| {
					let cut = clock.folded.as_ref().map(|folded| folded.cut);
					now.enabled = spliced(clock.enabled, &now.enabled, |at| at <= through, late, cut);
					now.time_scale = spliced(clock.time_scale, &now.time_scale, |at| at < through, late, cut);
					now.spawn_scale = spliced(clock.spawn_scale, &now.spawn_scale, |at| at <= through, late, cut);
					now.folded = clock.folded;
				};
				if let Some((raw, spans)) = r.out_of_world.get_mut(&id) {
					go_on(raw);
					*timeline = out_of_world_timeline(raw, spans, false, start);
				} else {
					go_on(timeline);
					*timeline = std::mem::take(timeline).with_curves(start);
				}
			}
		}
		if let Some((through, worlds)) = kept.worlds {
			self.parents_through = Some(through);
			for (id, mut spans) in worlds {
				let Some(timeline) = r.timelines.get_mut(&id) else { continue };
				// (none here where the parentings left never take it out of the world, or back)
				let (raw, now) = r.out_of_world.entry(id).or_insert_with(|| (timeline.clone(), Vec::new()));
				let (before, after) = now.split_at(now.partition_point(|&(at, _)| at <= through));
				// A parenting that came late for its frame can leave it elsewhere than the removed ones did.
				for (at, inside) in before.last().map(|&(_, inside)| (through, inside)).into_iter().chain(after.iter().copied()) {
					if spans.last().is_some_and(|&(_, last)| last != inside) {
						spans.push((at, inside));
					}
				}
				*now = spans;
				let explosion = file.dom.get_by_ref(id).is_some_and(|instance| instance.class == "Explosion");
				*timeline = out_of_world_timeline(raw, now, explosion, start);
			}
		}
		let Some(through) = kept.through else { return };
		self.calls_through = Some(through);
		if let Some(live) = r.live.as_mut() {
			live.prior = kept.prior;
		}
		for (id, mut emits, mut clears) in kept.calls {
			let Some(timeline) = r.timelines.get_mut(&id) else { continue };
			let raw = r.out_of_world.get_mut(&id).map_or(&mut *timeline, |(raw, _)| raw);
			emits.extend(raw.emits.iter().filter(|burst| burst.at > through).copied());
			clears.extend(raw.clears.iter().copied().filter(|&at| at > through));
			raw.emits = emits;
			raw.clears = clears;
			// (never an Explosion: [`keeps_clock`])
			if let Some((raw, spans)) = r.out_of_world.get(&id) {
				*timeline = out_of_world_timeline(raw, spans, false, start);
			}
		}
	}

	/// Whether it cannot be extended at all (each frame is resolved anew from the whole recording, which then keeps it all).
	#[doc(hidden)]
	pub fn unsupported(&self) -> bool {
		self.unsupported.is_some()
	}

	/// How many of the playback's motion `index`'s keys it took in (None: not that motion yet).
	#[doc(hidden)]
	pub fn keys_taken(&self, index: usize) -> Option<usize> {
		self.keys.get(index).copied()
	}

	/// How many of the playback's actions it took in.
	#[doc(hidden)]
	pub fn actions_taken(&self) -> usize {
		self.actions
	}

	/// A sweep can run between push and grow. Only the drawn grid can be checkpointed. Returns the cut it goes by.
	///
	/// While there are emitters, one that isn't `eager` goes by what the last one found for [`SWEEP_STANDS`] calls, and by
	/// its cut: what could be forgotten then can be now, as every particle since is from after that cut. A ForceField's are where its torso was
	/// ([`Mounts`]), so one that got to another, or is back, ends that.
	#[doc(hidden)]
	pub fn begin_sweep(&mut self, document: &Document, playback: &Playback, cut: f32, eager: bool, effect: ReadEffect) -> f32 {
		// A correction between push and grow can still revise an earlier
		// step. Keep that whole frame out of every checkpoint in this sweep.
		let cut = playback.actions[self.actions.min(playback.actions.len())..].iter()
			.fold(cut, |cut, action| cut.min(self.action_frame(action.at)));
		let behind = self.resolved.live.as_mut().is_some_and(|live| std::mem::take(&mut live.mounts.get_mut().anew) || live.views.get_mut().values().any(|view| view.behind));
		if let Some(sweep) = self.sweep.as_mut().filter(|sweep| !eager && !behind && sweep.calls > 0 && cut >= sweep.cut) {
			sweep.calls -= 1;
			return sweep.cut;
		}
		self.look_back(document, effect);
		let r = &mut self.resolved;
		let mut needs = if r.fast { r.live.as_mut().map(|live| live.needs.get_mut().clone()).unwrap_or_default() } else { Needs::default() };
		if !r.fast && r.live.is_some() {
			let mut retain = |id, frame: f32| {
				let oldest = frame - NEED_MARGIN;
				for at in std::iter::once(id).chain(r.birth_chain(document, r.birth_parent(document, id, frame), frame)) {
					// Moving parent chains and model pivots can involve other
					// supports between births. Keep the conservative floor there.
					if r.changing_mount(at) || document.dom.get_by_ref(at).is_some_and(|instance| props::is_a(instance, "Model") && !props::is_a(instance, "WorldRoot")) {
						needs.all = Some(needs.all.map_or(oldest, |old| old.min(oldest)));
					}
					let first = needs.refs.entry(at).or_insert(oldest);
					*first = first.min(oldest);
					if let Some(track) = r.birth_track(at) {
						let first = needs.tracks.entry(track).or_insert(oldest);
						*first = first.min(oldest);
					}
				}
			};
			let start = -r.playback.prewarm;
			for (&id, timeline) in &r.timelines {
				if timeline.emits.is_empty() || document.dom.get_by_ref(id).is_none_or(|instance| instance.class != "ParticleEmitter") {
					continue;
				}
				// (a viewer can hold an emitter's clock back, which this timeline doesn't know)
				let now = timeline.spawn_time(start, r.time);
				let all = !r.playback.viewer.is_empty() || !timeline.time_curve.monotonic;
				let out = |burst: &super::Burst| all || now - timeline.spawn_time(start, burst.at) <= super::LONGEST_LIFE;
				let clear = timeline.last_clear(r.time).unwrap_or(f32::NEG_INFINITY);
				let first = timeline.emits.partition_point(|burst| burst.at < clear);
				if let Some(burst) = timeline.emits[first..].iter().take_while(|burst| burst.at <= r.time + 1e-6).find(|burst| burst.count != 0 && out(burst)) {
					retain(id, burst.at);
				}
			}
			for (&(id, _), scan) in r.scans.lock().iter() {
				if scan.time == r.time && let Some(birth) = scan.live.front() {
					retain(id, birth.frame);
				}
			}
			for (&trail, scan) in r.trails.lock().iter() {
				r.trail_needs(document, trail, scan, &mut needs);
			}
		}
		let cut = cut.min(r.time);
		if let Some(live) = r.live.as_mut() {
			live.swept = live.swept.max(cut - FORGET_MARGIN);
		}
		let (emitters, taken) = r.live.as_deref().map(|live| r.sweep_needs(live, document, &self.world, &mut needs)).unwrap_or_default();
		r.rate_prefixes.extend(taken);
		self.sweep = Some(Sweep { cut, time: r.time, needs, calls: if emitters { SWEEP_STANDS } else { 0 } });
		self.sweeps += 1;
		cut
	}

	/// Works out what a viewer saw of the emitters that aren't drawn, up to when they were last, where something that came late undid it or they
	/// never were drawn: what it takes can be forgotten next.
	fn look_back(&self, document: &Document, effect: ReadEffect) {
		let r = &self.resolved;
		let Some(live) = r.live.as_deref().filter(|_| !r.playback.viewer.is_empty()) else { return };
		for (&id, timeline) in &r.timelines {
			// (nothing is seen of one that was never in the world: [`LiveState::parented`])
			if self.world.get(&id) == Some(&false) && !r.out_of_world.contains_key(&id) {
				continue;
			}
			let Some(instance) = document.dom.get_by_ref(id) else { continue };
			let mut views = live.views.lock();
			let drawn = |key| live.emitters.lock().view(key).is_some();
			let behind: Vec<_> = lasting_emitters(instance).into_iter().map(|(system, ..)| (id, system)).filter(|&key| !drawn(key) && views.get(&key).is_none_or(|view| view.behind)).collect();
			if behind.is_empty() {
				continue;
			}
			let (version, held) = (live.version(id), r.held(document, id));
			// (only what came since what stands of its view, and is settled, is looked at: one that wasn't drawn there was seen in none of it)
			let settled = r.grid.partition_point(|&frame| frame < live.swept);
			let first = behind.iter().map(|key| views.get(key).map_or(0, |view| view.frames)).fold(settled, usize::min);
			let last = r.grid[first..].iter().rev().inspect(|_| super::visited(1)).find(|&&frame| held.at(r, frame));
			let parent = last.map_or(Ref::none(), |&frame| r.birth_parent(document, id, frame));
			let emitters = match instance.class.as_str() {
				_ if last.is_none() => Vec::new(),
				"ParticleEmitter" => crate::scene::particles::read_on(document, id, instance, parent, &mut Vec::new()).into_iter().collect(),
				_ => effect(document, id, instance, parent, &mut Vec::new()),
			};
			for key in behind {
				let view = views.entry(key).or_insert_with(ViewScan::new);
				let Some(emitter) = emitters.iter().find(|emitter| system_key(emitter) == key.1) else {
					view.pass_over(&r.grid, &r.playback.viewer, timeline, (version, live.swept), -r.playback.prewarm);
					continue;
				};
				let anchor = TrailAnchor::Static { cframe: emitter.cframe };
				let offset = emitter.mount.and_then(|mount| Some((instance.parent(), super::rest_cframe(document, mount)?.inverse() * emitter.cframe)));
				let mount = super::EmitterFrames { anchor: &anchor, source: Some((document, id)), mount: offset };
				let size = r.emitter_sizes(emitter, parent).map(|index| &r.channels[index]);
				view.advance(r, live, document, || timeline, emitter, mount, size, Some(view_key(mount)), version);
			}
		}
	}

	/// Latest eligible frame. A raw time before the cut can land on a retained frame.
	#[doc(hidden)]
	pub fn last_frame_before(&self, cut: f32) -> Option<f32> {
		let frames = &self.resolved.frames;
		let end = frames.partition_point(|&frame| frame < cut - FORGET_MARGIN);
		frames[..end].last().copied()
	}

	/// A delayed event may require replay. Preserve burst order (even a cleared
	/// burst contributes to stream indices) and the poses read by live births.
	#[doc(hidden)]
	pub fn particle_history<'a>(&'a self, document: &Document, overlay: Option<&FileOverlay>) -> impl Fn(&Action) -> bool + use<'a> {
		let r = &self.resolved;
		let needs = self.sweep.as_ref().map(|sweep| &sweep.needs);
		// Subtree actions resolve on the file, including with a single applied document.
		let (mut scopes, mut clock_scopes, mut force_scopes) = (HashMap::new(), HashMap::new(), HashMap::new());
		if let Some(needs) = &needs {
			let widen = |scopes: &mut HashMap<Ref, f32>, id: Ref, floor: f32| {
				let mut at = id;
				while at.is_some() {
					let held = scopes.entry(at).or_insert(f32::INFINITY);
					if *held <= floor {
						break;
					}
					*held = floor;
					at = match overlay {
						Some(overlay) if overlay.in_applied => overlay.file_parent(document, at),
						_ => document.dom.get_by_ref(at).map_or(Ref::none(), |instance| instance.parent()),
					};
				}
			};
			for (&id, &floor) in needs.refs.iter().chain(&needs.own) {
				widen(&mut scopes, id, floor);
				// (the emitters' timelines keep their own switches and clocks)
				if r.timelines.contains_key(&id) && !keeps_clock(document, id) {
					widen(&mut clock_scopes, id, floor);
				}
			}
			// (what moved an emitter's particles is read less far back than the rest)
			for &id in r.force_channels.keys() {
				let floor = needs.floor_of(f32::INFINITY, id, super::FORCES[0]);
				if floor < f32::INFINITY {
					widen(&mut force_scopes, id, floor);
				}
			}
		}
		let before = |oldest: Option<f32>| oldest.map(|at| self.last_frame_before(at).unwrap_or(f32::NEG_INFINITY));
		let oldest = needs.as_ref().and_then(|needs| needs.refs.values().chain(needs.own.values()).chain(needs.born.values()).copied().chain(needs.all).reduce(f32::min));
		let last = before(oldest);
		let last_placed = before(needs.as_ref().and_then(|needs| needs.refs.values().copied().chain(needs.all).reduce(f32::min)));
		move |action: &Action| {
			let call = action.emit.is_some() || action.clear;
			let targets = || self.paths.found.get(&action.target);
			if call && !self.pending.is_empty() && targets().is_some_and(|ids| ids.iter().any(|id| {
				// Keep the previous group while its next burst is queued.
				// Older groups are already represented by the timeline.
				let Some(timeline) = r.timelines.get(id) else { return false };
				if timeline.emits.last().is_none_or(|burst| burst.at <= r.time) {
					return false;
				}
				let end = timeline.clears.partition_point(|&at| at <= r.time);
				end < 2 || self.action_frame(action.at) >= timeline.clears[end - 2]
			})) {
				return true;
			}
			let since = |last: Option<f32>| last.is_some_and(|last| action.at - 1e-5 > last);
			if !since(last) {
				return false;
			}
			if action.parent.is_some() && since(last_placed) {
				return true;
			}
			let clock = sets_clock(action);
			let read = |name: &&String| !clock_property(name) && read_back(name);
			let sets = action.set.keys().any(|name| read(&name));
			if !call && !clock && !sets {
				return false;
			}
			let scopes = if !call && action.set.keys().filter(read).all(|name| super::FORCES.contains(&name.as_str())) { &force_scopes } else { &scopes };
			targets().is_none_or(|ids| ids.iter().any(|&id| {
				let within = |scopes: &HashMap<Ref, f32>| scopes.get(&id).copied().unwrap_or(f32::INFINITY);
				let mut floor = if call || (sets && action.class.is_some()) { within(scopes) } else { f32::INFINITY };
				if let Some(needs) = &needs {
					if call {
						floor = needs.own.get(&id).map_or(floor, |&at| floor.min(at)).min(needs.floor(floor, None, Some(id)));
					} else if sets {
						floor = action.set.keys().filter(read).map(|name| needs.floor_of(floor, id, name)).fold(floor, f32::min);
					}
					if clock {
						floor = floor.min(within(&clock_scopes)).min(needs.all.unwrap_or(f32::INFINITY));
					}
				}
				floor < f32::INFINITY && self.last_frame_before(floor).is_none_or(|at| action.at - 1e-5 > at)
			}))
		}
	}

	/// Which of the first keys of the playback's motion `index`, those `before` its floor, are read all the same ([`Needs::moments`]).
	#[doc(hidden)]
	pub fn motion_read(&self, index: usize, before: &[super::MotionKey]) -> Vec<usize> {
		let (Some(Sweep { needs, .. }), Some(tracks)) = (&self.sweep, self.resolved.motion_tracks.get(index)) else {
			return Vec::new();
		};
		let mut read: Vec<usize> = tracks.clone().filter_map(|track| needs.track_moments.get(&track)).flat_map(|moments| moments.read(before, 1, |key| key.at)).collect();
		read.sort_unstable();
		read.dedup();
		read
	}

	/// Whether what `action` set of `name` (None: its parent) is read still ([`Needs::moments`]), `from` its frame `to` that of the next such set.
	#[doc(hidden)]
	pub fn action_read(&self, action: &Action, name: Option<&str>, from: f32, to: f32) -> bool {
		let Some(Sweep { needs, .. }) = self.sweep.as_ref().filter(|sweep| !sweep.needs.every_moment.0.is_empty()) else { return false };
		let within = |moments: &Moments| moments.within(from, to);
		match (self.paths.found.get(&action.target), name) {
			(_, Some(name)) if !read_back(name) => false,
			(Some(ids), Some(name)) if action.class.is_none() => ids.iter().any(|&id| needs.moments_of(id, name).is_some_and(within)),
			// (whatever a class or a parenting reaches below)
			_ => within(&needs.every_moment),
		}
	}

	/// The playback's motion `index` forgot `count` of its first keys ([`crate::scene::live::Live::forget_before`]): its tracks
	/// forget theirs before `cut` too ([`forget_track`]). Returns the tracks' keys forgotten.
	#[doc(hidden)]
	pub fn forget_motion(&mut self, index: usize, count: usize, cut: f32, eager: bool) -> usize {
		if let Some(taken) = self.keys.get_mut(index) {
			*taken -= count.min(*taken);
		}
		let Some(tracks) = self.resolved.motion_tracks.get(index).cloned() else {
			self.note_forgotten(count);
			return 0;
		};
		let needs = self.sweep.as_ref().map(|sweep| &sweep.needs);
		let forgotten = tracks.map(|index| {
			let track = &mut self.resolved.tracks[index];
			let floor = needs.map_or(cut, |needs| needs.floor(cut, Some(index), Some(track.referent)));
			forget_track(track, floor, eager, needs.and_then(|needs| needs.track_moments.get(&index)))
		}).sum();
		// (the motion's own keys too: a scene resolved anew has no more of them than are left there)
		self.note_forgotten(count + forgotten);
		forgotten
	}

	/// How far back the playback's motion `index` is read ([`Needs`]): `cut`, or its tracks' oldest live birth.
	#[doc(hidden)]
	pub fn motion_floor(&self, index: usize, cut: f32) -> f32 {
		let (Some(Sweep { needs, .. }), Some(tracks)) = (&self.sweep, self.resolved.motion_tracks.get(index)) else {
			return cut;
		};
		tracks.clone().map(|track| needs.floor(cut, Some(track), Some(self.resolved.tracks[track].referent))).fold(cut, f32::min)
	}

	/// The keys its tracks hold, and the states and events its channels hold (tests).
	#[doc(hidden)]
	pub fn held(&self) -> [usize; 3] {
		let r = &self.resolved;
		[r.tracks.iter().map(|track| track.keys.len()).sum(), r.channels.iter().map(|channel| channel.states.len()).sum(), r.channels.iter().map(|channel| channel.events.len()).sum()]
	}

	/// How many emitters that aren't drawn it holds births or flights of (tests).
	#[doc(hidden)]
	pub fn parked(&self) -> usize {
		self.resolved.live.as_ref().map_or(0, |live| live.births.lock().len())
	}

	/// How many Emits it holds that gave particles which can still be out, by what is swept (tests).
	#[doc(hidden)]
	pub fn calls_held(&self) -> usize {
		self.resolved.live.as_ref().map_or(0, |live| live.called.lock().values().map(super::live_emitters::Called::held).sum())
	}

	/// How many sweeps it worked out what they go by for (tests).
	#[doc(hidden)]
	pub fn sweeps(&self) -> usize {
		self.sweeps
	}

	/// How many channels it holds.
	#[doc(hidden)]
	pub fn channel_count(&self) -> usize {
		self.resolved.channels.len()
	}

	#[doc(hidden)]
	pub fn action_frame(&self, at: f32) -> f32 {
		quantize(&self.resolved.grid, at)
	}

	/// An offset or a clear between frames belongs to the next grid frame. A raw timestamp before
	/// the cut can still be waiting for a frame outside the checkpoint.
	#[doc(hidden)]
	pub fn offset_before_cut(&self, at: f32, cut: f32) -> bool {
		let frame = self.action_frame(at);
		frame < cut - FORGET_MARGIN && frame + 1e-6 < self.resolved.time
	}

	/// Compact the scroll independently of extraction. A beam can spend the entire window
	/// without an endpoint, including before its first draw. Keep the latest frame revisable.
	fn checkpoint_beam(&mut self, document: &Document, referent: Ref, cut: f32) {
		let r = &mut self.resolved;
		let Some(instance) = document.dom.get_by_ref(referent).filter(|instance| instance.class == "Beam") else { return };
		let end = r.frames.partition_point(|&frame| frame < cut - FORGET_MARGIN && frame + 1e-6 < r.time);
		if end == 0 || r.beam_prefixes.get(&referent).is_some_and(|scan| scan.index >= end) {
			return;
		}
		// In single-document mode these may be the applied values. A channel supplies its
		// own file value before its first event, so the fallback matters only without one.
		let speed = props::f32(instance, "TextureSpeed", 1.0);
		let textured = props::content(instance, &["TextureContent", "Texture"]).is_some();
		let (prefix, _) = r.scan_beam(referent, speed, textured, None, &r.frames[..end], r.frames[end - 1]);
		r.beam_prefixes.insert(referent, prefix);
	}

	/// A rebuild can lose offsets and switch events with the actions, even when no channel was cut.
	#[doc(hidden)]
	pub fn checkpoint_beams<'a>(&mut self, document: &Document, overlay: Option<&FileOverlay>, dropped: impl Iterator<Item = &'a Action>, cut: f32) -> bool {
		let mut scopes = HashSet::new();
		let mut parents = false;
		for action in dropped {
			parents |= action.parent.is_some();
			let subtree = action.texture_offset.is_some() || action.enabled.is_some() || action.clear;
			if subtree || action.set.keys().any(|name| matches!(name.as_str(), "TextureSpeed" | "Texture" | "TextureContent" | "Enabled" | "Attachment0" | "Attachment1")) {
				scopes.insert((action.target.as_str(), action.class.as_deref(), subtree || action.class.is_some()));
			}
		}
		let mut beams = HashSet::new();
		// A moved ancestor can have acquired children through earlier parent actions.
		// Only effects with a parent track in their line can have changed world membership.
		if parents {
			beams.extend(self.world.keys().copied());
		}
		let mut stack = Vec::new();
		for (path, class, subtree) in scopes {
			// StateEvents::add already resolved these paths on the file, before any overlay.
			if super::super::load::trim_path(path).is_empty() {
				stack.extend_from_slice(&document.roots);
			} else if let Some(targets) = self.paths.found.get(path) {
				stack.extend_from_slice(targets);
			} else {
				// Retain the actions if a target is ever evicted from the file's path cache.
				return false;
			}
			while let Some(referent) = stack.pop() {
				let Some(instance) = document.dom.get_by_ref(referent) else { continue };
				if instance.class == "Beam" && class.is_none_or(|class| props::is_a(instance, class)) {
					beams.insert(referent);
				}
				if subtree {
					let children = match overlay {
						Some(overlay) if overlay.in_applied => overlay.file_children(document, referent),
						_ => instance.children(),
					};
					stack.extend_from_slice(children);
				}
			}
		}
		// (any change of a beam in the frames forgotten can take a waiting offset with it)
		beams.extend(self.resolved.beam_prefixes.iter().filter(|(_, scan)| scan.waits()).map(|(&referent, _)| referent));
		for referent in beams {
			self.checkpoint_beam(document, referent, cut);
		}
		true
	}

	/// The same for a changed Rate: the scan of each of the effect's emitters taken on to the last frame before `cut` stands for what is forgotten.
	/// Not where its clock is no number (a TimeScale of NaN in the file, the only one that isn't 0 to 1): no Rate gives births on it.
	fn checkpoint_rate(&mut self, document: &Document, referent: Ref, cut: f32) {
		let r = &mut self.resolved;
		let Some(instance) = document.dom.get_by_ref(referent) else { return };
		let end = r.frames.partition_point(|&frame| frame < cut - FORGET_MARGIN && frame + 1e-6 < r.time);
		let Some(&time) = r.frames[..end].last() else { return };
		let Some(base) = r.timelines.get(&referent) else { return };
		let start = -r.playback.prewarm;
		for (system, rate, longest) in lasting_emitters(instance) {
			let key = (referent, system);
			if r.rate_prefixes.get(&key).is_some_and(|scan| scan.index >= end) {
				continue;
			}
			let mask = r.live.as_mut().filter(|_| !r.playback.viewer.is_empty()).and_then(|live| {
				let version = live.version(referent);
				if let Some(Some(view)) = live.emitters.get_mut().view(key)
					&& let Some(mask) = view.mask()
				{
					return Some((mask, view.known_to(&r.grid, time)));
				}
				let view = live.views.get_mut().get_mut(&key)?;
				view.pass_over(&r.grid, &r.playback.viewer, base, (version, live.swept), start);
				Some((view.mask()?, view.known_to(&r.grid, time)))
			});
			let (timeline, until) = mask.as_ref().map_or((base, f32::INFINITY), |(mask, until)| (&**mask, *until));
			if !timeline.time_curve.valid_for(start) || !timeline.time_curve.monotonic {
				continue;
			}
			// (one that has never been in the world has no spans yet: [`LiveState::parented`])
			let never = (self.world.get(&referent) == Some(&false) && !r.out_of_world.contains_key(&referent))
				.then(|| timeline.never_in_world(r.rate_prefixes.get(&key).and_then(|scan| scan.previous).unwrap_or(f32::NEG_INFINITY), start));
			let timeline = never.as_ref().unwrap_or(timeline);
			let longest = r.longest(referent, (longest, longest));
			let rates = r.rate_channels.get(&referent).map_or(super::Rates { channel: None, file: rate }, |&index| super::Rates::of(&r.channels[index]));
			let resume = r.rate_prefixes.remove(&key);
			let scan = r.rate_through(resume, end, timeline, until, rates, longest);
			r.rate_prefixes.insert(key, scan);
		}
	}

	/// [`LiveState::checkpoint_beams`] for the changed Rates, whichever actions go: a rebuild loses their emitters' switches too. So for the emitters
	/// something came late for ([`Resolved::keep_rate`]), and those whose Rate goes on past calls that go: a step that switches one off reads them.
	#[doc(hidden)]
	pub fn checkpoint_rates(&mut self, document: &Document, cut: f32) {
		for index in 0..self.resolved.channels.len() {
			self.keep_lifetime(index);
		}
		let r = &self.resolved;
		let called = |timeline: &Timeline| timeline.emits.first().is_some_and(|burst| burst.at < cut) || timeline.clears.first().is_some_and(|&at| at < cut);
		let mut emitters: HashSet<Ref> = r.rate_channels.keys().copied().chain(r.rate_prefixes.keys().map(|&(id, _)| id)).collect();
		emitters.extend(r.timelines.iter().filter(|(_, timeline)| called(timeline) && timeline.enabled.iter().inspect(|_| super::visited(1)).any(|&(_, on)| on)).map(|(&id, _)| id).filter(|&id| keeps_clock(document, id)));
		for referent in emitters {
			self.checkpoint_rate(document, referent, cut);
		}
	}

	/// Keeps when an emitter's Lifetime was first changed, before the scene forgets that ([`Longest`](super::Longest)).
	fn keep_lifetime(&mut self, index: usize) {
		let channel = &self.resolved.channels[index];
		if channel.property == "Lifetime" {
			let changed = channel.first_change();
			self.resolved.lifetimes.entry(channel.referent).and_modify(|at| *at = at.min(changed)).or_insert(changed);
		}
	}

	/// An emitter that was switched, given a TimeScale, or in and out of the view many times goes on from the last frame before `cut`: its clocks as
	/// they stood there, and its Rate's scan through there, stand for all of it. So what it holds of them has a limit, whether it is drawn or not.
	#[doc(hidden)]
	pub fn fold_clocks(&mut self, document: &Document, cut: f32) {
		let r = &mut self.resolved;
		let end = r.frames.partition_point(|&frame| frame < cut - FORGET_MARGIN && frame + 1e-6 < r.time);
		let Some(&at) = r.frames[..end].last() else { return };
		let (start, frames) = (-r.playback.prewarm, r.grid.len());
		let watched = !r.playback.viewer.is_empty();
		let Some(live) = r.live.as_mut() else { return };
		let mut long: HashSet<Ref> = r.timelines.iter()
			.filter(|(id, timeline)| r.out_of_world.get(*id).map_or(*timeline, |(raw, _)| raw).clock_events_before(at) >= FOLDED_FROM)
			.map(|(&id, _)| id)
			.collect();
		let turned = |view: &ViewScan| view.turns_before(at) >= FOLDED_FROM;
		long.extend(live.views.get_mut().iter().filter(|(_, view)| turned(view)).map(|(&(id, _), _)| id));
		long.extend(live.emitters.get_mut().views().filter(|(_, view)| turned(view)).map(|(id, _)| id));
		'emitters: for id in long {
			if !keeps_clock(document, id) {
				continue;
			}
			let r = &mut self.resolved;
			let (Some(instance), Some(live), Some(base)) = (document.dom.get_by_ref(id), r.live.as_mut(), r.timelines.get(&id)) else { continue };
			let emitters: Vec<(Ref, u64)> = lasting_emitters(instance).into_iter().map(|(system, ..)| (id, system)).collect();
			if watched {
				let version = live.version(id);
				for &emitter in &emitters {
					match live.emitters.get_mut().view(emitter) {
						Some(Some(view)) if view.stands(version, frames) => {}
						// (drawn, and not worked out for this frame yet: the next sweep)
						Some(_) => continue 'emitters,
						None => live.views.get_mut().entry(emitter).or_insert_with(ViewScan::new).pass_over(&r.grid, &r.playback.viewer, base, (version, live.swept), start),
					}
				}
			}
			self.checkpoint_rate(document, id, cut);
			let r = &mut self.resolved;
			// (and at the frames before what moves its particles changed: [`Resolved::forces`])
			let forces = r.force_channels.get(&id).into_iter().flatten().flatten().map(|&index| &r.channels[index]);
			let changed = r.moments(forces, self.sweep.as_ref().map_or(r.time, |sweep| sweep.time) - crate::render::particles::LONGEST_LIFE - NEED_MARGIN);
			let mut read: Vec<f32> = changed.into_iter().filter_map(|t| r.frames.partition_point(|&frame| frame < t - 1e-6).checked_sub(1)).map(|index| r.frames[index]).collect();
			let Some(timeline) = r.timelines.get_mut(&id) else { continue };
			read.extend(self.sweep.iter().filter_map(|sweep| sweep.needs.moments.get(&id)).flat_map(|moments| &moments.0).flat_map(|moments| moments.iter()));
			for emitter in &emitters {
				if let Some(live) = r.live.as_mut() {
					let parked = live.births.get_mut().get(emitter).map(|drawn| &drawn.flown);
					read.extend(live.emitters.get_mut().flown(*emitter).or(parked).into_iter().flat_map(super::flown::Flown::reads));
				}
				match r.rate_prefixes.get(emitter) {
					Some(scan) if scan.index >= end => read.extend(scan.reads()),
					_ if timeline.time_curve.monotonic => continue 'emitters,
					// (a clock that is no number: Rate gives no births on it)
					_ => {}
				}
			}
			let held = match r.out_of_world.get_mut(&id) {
				Some((raw, spans)) => {
					*raw = std::mem::take(raw).with_curves(start);
					raw.fold(at, &read, &timeline.emits);
					*timeline = out_of_world_timeline(raw, spans, false, start);
					raw.clock_events_before(at)
				}
				None => {
					let calls = std::mem::take(&mut timeline.emits);
					timeline.fold(at, &read, &calls);
					timeline.emits = calls;
					timeline.clock_events_before(at)
				}
			};
			assert!(held < FOLDED_FROM, "an emitter's clocks go on from {at} with {held} changes before it");
			if watched && let Some(live) = r.live.as_mut() {
				for emitter in &emitters {
					let drawn = live.emitters.get_mut().view(*emitter).flatten();
					let Some(view) = drawn.or_else(|| live.views.get_mut().get_mut(emitter)) else { continue };
					view.fold(timeline, at, &read);
					let held = view.turns_before(at);
					assert!(held < FOLDED_FROM, "an emitter's view goes on from {at} with {held} turns before it");
				}
			}
			self.clocks_through = Some(self.clocks_through.map_or(at, |old| old.max(at)));
		}
	}

	/// The most switches, TimeScales or turns in and out of the view that an emitter holds (tests).
	#[doc(hidden)]
	pub fn clock_events(&self) -> usize {
		let r = &self.resolved;
		let knots = |curve: &super::ScaleCurve| curve.knots.len() + curve.called.len();
		let of = |timeline: &Timeline| timeline.clock_events_before(f32::INFINITY).max(knots(&timeline.time_curve)).max(knots(&timeline.spawn_curve));
		let seen = |view: &ViewScan| view.mask().map_or(0, |mask| of(&mask)).max(view.view.len());
		let views = r.live.as_ref().map_or(0, |live| {
			let drawn = live.emitters.lock().views().map(|(_, view)| seen(view)).max();
			drawn.max(live.views.lock().values().map(seen).max()).unwrap_or(0)
		});
		let raw = r.out_of_world.values().map(|(raw, _)| of(raw));
		r.timelines.values().map(of).chain(raw).max().unwrap_or(0).max(views)
	}

	#[doc(hidden)]
	pub fn beam_prefix_count(&self) -> usize {
		self.resolved.beam_prefixes.len()
	}

	/// Channel `index` forgets its states before `cut` ([`forget_channel`]). Returns the states forgotten.
	#[doc(hidden)]
	pub fn forget_channel(&mut self, document: &Document, index: usize, cut: f32, eager: bool) -> usize {
		let (floor, moments) = match (&self.sweep, self.resolved.channels.get(index)) {
			// (no birth reads the Rate, and an emitter's timeline keeps its switches and clock)
			(Some(sweep), Some(channel)) if channel.property != "Rate" && !(clock_property(channel.property) && keeps_clock(document, channel.referent)) && (self.resolved.fast || read_back(channel.property)) => {
				(sweep.needs.floor_of(cut, channel.referent, channel.property), sweep.needs.moments_of(channel.referent, channel.property))
			}
			_ => (cut, None),
		};
		let Some(channel) = self.resolved.channels.get(index) else { return 0 };
		let Some((held, through)) = channel_cut(channel, floor, eager, moments) else { return 0 };
		let waits = || self.resolved.timelines.get(&channel.referent).is_some_and(|timeline| !timeline.offsets.is_empty()) || self.resolved.beam_prefixes.get(&channel.referent).is_some_and(super::BeamScan::waits);
		if matches!(channel.property, "TextureSpeed" | "TextureContent") || (super::BEAM_PROPERTIES.contains(&channel.property) && waits()) {
			self.checkpoint_beam(document, channel.referent, floor);
		} else if channel.property == "Rate" {
			self.checkpoint_rate(document, channel.referent, floor);
		}
		self.keep_lifetime(index);
		let forgotten = forget_channel(&mut self.resolved.channels[index], &held, through, eager);
		self.note_forgotten(forgotten);
		forgotten
	}

	fn note_forgotten(&mut self, count: usize) {
		if let Some(live) = self.resolved.live.as_mut() {
			live.forgot |= count > 0;
		}
	}

	/// The playback's actions were kept as `kept` says (by their index before; [`crate::scene::live::Live::forget_before`]): the
	/// actions it took in and those that reach under their targets are counted and named as they are now.
	/// `calls`, `parents` and `clocks`: the frame the sweep went through, where it took emits or clears, parentings, and
	/// switches or TimeScales.
	#[doc(hidden)]
	pub fn forgot_actions(&mut self, kept: &[bool], calls: Option<f32>, parents: Option<f32>, clocks: Option<f32>) {
		for (through, at) in [(&mut self.calls_through, calls), (&mut self.parents_through, parents), (&mut self.clocks_through, clocks)] {
			if let Some(at) = at {
				*through = Some(through.map_or(at, |old| old.max(at)));
			}
		}
		let mut now = Vec::with_capacity(kept.len());
		let mut next = 0usize;
		for &keep in kept {
			now.push(keep.then_some(next));
			next += usize::from(keep);
		}
		self.resolved.unread.forgot(&now);
		self.note_forgotten(kept.len());
		let taken = self.actions.min(kept.len());
		self.actions = kept[..taken].iter().filter(|&&keep| keep).count() + (self.actions - taken);
		self.reaching.retain(|_, indices| {
			indices.retain_mut(|index| match now.get(*index).copied().flatten() {
				Some(moved) => {
					*index = moved;
					true
				}
				None => false,
			});
			!indices.is_empty()
		});
	}

	/// Notes an action the resolution holds: what it reaches, what it needs.
	fn note(&mut self, file: &Document, paths: &Paths<'_>, index: usize, action: &Action) -> Result<()> {
		if action.force {
			self.unsupported = Some("forced switches");
		}
		if matches!(action.emit, Some(Emit::Mode(_))) {
			self.unsupported = Some("emits by attributes");
		}
		let wild = |path: &str| super::super::load::trim_path(path).is_empty() || path.contains('*');
		if wild(&action.target) || action.parent.as_deref().is_some_and(|path| path.contains('*')) || action.set.values().any(|value| value.as_str().is_some_and(|text| text.contains('*'))) {
			self.wildcards = true;
		}
		let effect = action.enabled.is_some() || action.time_scale.is_some() || action.emit.is_some() || action.texture_offset.is_some() || action.clear;
		let reaches = effect || (action.class.is_some() && (!action.set.is_empty() || action.parent.is_some()));
		if reaches || action.emit.is_some() {
			let targets = paths.get(&action.target)?;
			if reaches {
				for &target in &targets {
					self.reaching.entry(target).or_default().push(index);
				}
			}
			if action.emit.is_some() {
				for &target in &targets {
					for referent in descendants(file, target) {
						if file.dom.get_by_ref(referent).is_some_and(|instance| instance.class == "Explosion" && action.class.as_deref().is_none_or(|class| props::is_a(instance, class))) {
							self.emitted.insert(referent);
						}
					}
				}
			}
		}
		let at = quantize(&self.resolved.grid, action.at);
		self.last_action = self.last_action.max(at);
		if at > self.resolved.time && (effect || action.parent.is_some() || action.set.contains_key("Enabled") || action.set.contains_key("TimeScale")) {
			self.pending.push((at, Pending::Resolve));
		}
		Ok(())
	}

	/// Notes whether an effect has an instance the playback parents in its file's line, and if so whether it is in the
	/// world now.
	fn note_world(&mut self, file: &Document, referent: Ref) {
		let r = &self.resolved;
		let mut current = referent;
		let mut touched = false;
		while current.is_some() {
			if r.parent_by_ref.contains_key(&current) {
				touched = true;
				break;
			}
			current = file.dom.get_by_ref(current).map_or(Ref::none(), |instance| instance.parent());
		}
		if !touched {
			return;
		}
		let inside = match r.out_of_world.get(&referent) {
			Some((_, spans)) => spans.last().is_some_and(|&(_, inside)| inside),
			None => in_world(file, &r.parents, &r.parent_by_ref, referent, -r.playback.prewarm),
		};
		self.world.insert(referent, inside);
	}

	/// Finds what the tracks move in the file's document, as [`Resolved::apply_state`] does for each moment.
	fn find_movers(&mut self, file: &Document) {
		let r = &mut self.resolved;
		r.moving.get_mut().clear();
		r.moving_base.clear();
		let mut movers = Movers::default();
		if !r.tracks.is_empty() {
			for instance in file.dom.descendants() {
				movers.add(r, file, instance);
			}
		}
		r.moving_base = std::mem::take(r.moving.get_mut());
		let list = &movers.list;
		self.mover_index = list.iter().enumerate().map(|(index, mover)| (mover_ref(*mover), index)).collect();
		self.track_movers = vec![Vec::new(); r.tracks.len()];
		self.attachments = None;
		self.mover_cache.clear();
		self.mover_cache.reserve(list.len());
		for (index, &mover) in list.iter().enumerate() {
			let entry = match mover {
				Mover::Part(referent, track) => {
					self.track_movers[track].push(index);
					let rest = file.dom.get_by_ref(referent).and_then(|instance| props::cframe(instance, "CFrame"));
					let is_self = r.tracks[track].referent == referent;
					let has_override = r.channel_by_key.contains_key(&(referent, "CFrame"))
						|| self.alias_of.contains_key(&(referent, "CFrame"))
						|| r.ref_by_key.contains_key(&(referent, "CFrame"));
					MoverCache { rest, is_self, has_override }
				}
				Mover::Model(referent, track) => {
					self.track_movers[track].push(index);
					let rest = file.dom.get_by_ref(referent).and_then(|instance| props::cframe(instance, "WorldPivotData"));
					let is_self = r.tracks[track].referent == referent;
					let has_override = r.channel_by_key.contains_key(&(referent, "WorldPivotData"))
						|| self.alias_of.contains_key(&(referent, "WorldPivotData"))
						|| r.ref_by_key.contains_key(&(referent, "WorldPivotData"));
					MoverCache { rest, is_self, has_override }
				}
			};
			self.mover_cache.push(entry);
		}
		r.movers = std::sync::OnceLock::from(movers);
	}

	/// Extends the resolution by what the playback gained since the last take: its new frames, camera keys, actions and
	/// motion keys (`touched_motion`: indices of existing `playback.motion` entries that gained keys or changed `physics_from`),
	/// and the instances `file` gained (`grafted`: each new subtree's top) and the references it was given
	/// (`file_refs`). When it cannot, [`Grown::anew`] says why, and it is to be made anew.
	#[doc(hidden)]
	pub fn grow(&mut self, playback: &Playback, file: &Document, grafted: &[Ref], file_refs: &[(Ref, &'static str)], touched_motion: &[usize]) -> Result<Grown> {
		let mut grown = Grown::default();
		if let Some(reason) = self.unsupported {
			grown.anew = Some(reason);
			return Ok(grown);
		}
		if !playback.tweens.is_empty() {
			grown.anew = Some("tweens");
			return Ok(grown);
		}
		let start = -self.resolved.playback.prewarm;
		let prev_time = self.resolved.time;
		// the frames, in order
		let frames = playback.frames.as_deref().unwrap_or(&[]);
		if frames.len() < self.frames {
			grown.anew = Some("fewer frames");
			return Ok(grown);
		}
		{
			let r = &mut self.resolved;
			// With no recorded frame, time zero was provisional. Even an
			// action at zero must move onto the first positive frame.
			if r.grid.is_empty() && self.actions != 0 && !frames.is_empty() {
				grown.anew = Some("first frame after actions on an empty grid");
				return Ok(grown);
			}
			// A rewind can leave later frames on the sorted grid but outside the drawn prefix.
			// Resolve once more to bring those frames back before taking new incremental steps.
			let mut previous = r.grid.last().copied().unwrap_or(0.0).max(0.0);
			if r.frames.len() != r.grid.len() || r.grid.len() < self.frames {
				grown.anew = Some("frames beyond the last draw");
				return Ok(grown);
			}
			for &frame in &frames[self.frames..] {
				if !frame.is_finite() || frame < previous {
					grown.anew = Some("a frame out of order");
					return Ok(grown);
				}
				previous = frame;
			}
			r.grid.extend_from_slice(&frames[self.frames..]);
			r.frames.extend_from_slice(&frames[self.frames..]);
			if let Some(kept) = r.playback.frames.as_mut() {
				kept.extend_from_slice(&frames[self.frames..]);
			}
			self.frames = frames.len();
			r.time = frames.last().copied().unwrap_or(0.0);
			let new_viewer = &playback.viewer[self.viewer.min(playback.viewer.len())..];
			r.playback.viewer.extend_from_slice(new_viewer);
			if let Some(extra) = r.live.as_mut() {
				extra.prepared_viewer.extend(new_viewer.iter().map(PreparedViewer::of));
			}
			self.viewer = playback.viewer.len();
		}
		let new_actions = &playback.actions[self.actions.min(playback.actions.len())..];
		let grid_end = self.resolved.grid.last().copied().unwrap_or(f32::NEG_INFINITY);
		// the actions before the last one, or parenting at the last parenting's frame: each taken up only when it parents
		// what came in this take ([`parents_only`]), else why the take is made anew
		let mut early: Vec<(usize, &'static str)> = Vec::new();
		// A graft or completed file reference changes the file baseline, even before the first timed set.
		let mut written_from = if !grafted.is_empty() || file_refs.iter().any(|&(_, name)| name == "PrimaryPart") {
			f32::NEG_INFINITY
		} else {
			f32::INFINITY
		};
		// Exact-frame sets only need settling, even on a take with no new actions.
		// Re-quantizing can coalesce writes in a different order. Parenting and
		// effects also need their spans and step clocks worked out again.
		let mut placed_from = f32::INFINITY;
		let ahead = |at: f32| at - 1e-5 > grid_end;
		while self.pending.last().is_some_and(|&(at, _)| !ahead(at)) {
			let (at, pending) = self.pending.pop().unwrap();
			let exact = quantize(&self.resolved.grid, at) == at;
			let property = match pending {
				Pending::Channel(i) if exact => {
					grown.channels.push(i);
					self.resolved.channels[i].property
				}
				Pending::Reference(i) if exact => {
					grown.refs.push(i);
					self.resolved.refs[i].1
				}
				_ => {
					grown.anew = Some("a frame reached an earlier take's action");
					return Ok(grown);
				}
			};
			if changes_place(property) {
				written_from = written_from.min(at);
			}
		}
		for (offset, action) in new_actions.iter().enumerate() {
			// (an action ahead of the frames: the frame it waits for is not known yet)
			if ahead(action.at) {
				grown.anew = Some("an action ahead of its frame");
				return Ok(grown);
			}
			// (a resolution works out what that comes to)
			if super::sets_a_worked_switch(action) {
				grown.anew = Some("a switch or a TimeScale set by the value before");
				return Ok(grown);
			}
			if action.force {
				grown.anew = Some("a forced switch");
				return Ok(grown);
			}
			let at = quantize(&self.resolved.grid, action.at);
			if places(action) {
				written_from = written_from.min(at);
				placed_from = placed_from.min(at);
			}
			if at < self.last_action {
				early.push((offset, "an action before the last"));
			} else if action.parent.is_some() && at <= self.last_parent {
				early.push((offset, "a parenting at the last one's frame"));
			}
		}
		if let Some(extra) = self.resolved.live.as_mut() {
			extra.track_from.clear();
			extra.touched.clear();
		}
		let channels_before = self.resolved.channels.len();
		let mut paths = Paths::with(file, std::mem::take(&mut self.paths));
		let result = self.grow_with(playback, file, &mut paths, new_actions, prev_time, &early, grafted, file_refs, touched_motion, start, &mut grown);
		self.paths = paths.into_cache();
		result?;
		if grown.anew.is_some() {
			return Ok(grown);
		}
		let r = &mut self.resolved;
		for (index, channel) in r.channels.iter().enumerate().skip(channels_before).filter(|(_, channel)| channel.property == "Rate") {
			r.rate_channels.insert(channel.referent, index);
		}
		super::note_forces(&mut r.force_channels, &r.channels, channels_before);
		if r.time != prev_time {
			let prev_unsettled = std::mem::take(&mut self.unsettled_tracks);
			for track_idx in prev_unsettled {
				grown.settle_tracks.push(track_idx);
				if r.tracks.get(track_idx).and_then(|t| t.keys.last()).is_some_and(|k| k.0 >= r.time) {
					self.unsettled_tracks.push(track_idx);
				}
			}
		}
		for &track_idx in &grown.tracks {
			if r.tracks.get(track_idx).and_then(|t| t.keys.last()).is_some_and(|k| k.0 >= r.time) {
				self.unsettled_tracks.push(track_idx);
			}
		}
		if self.unsettled_tracks.len() > 1 {
			self.unsettled_tracks.sort_unstable();
			self.unsettled_tracks.dedup();
		}
		if let Some(extra) = r.live.as_mut() {
			extra.take += 1;
			extra.written_from = written_from;
			extra.placed_from = placed_from;
			extra.motion_from = extra.track_from.values().copied().fold(f32::INFINITY, f32::min);
			extra.structure = !grown.parents.is_empty() || !grown.grafted.is_empty() || grown.movers || grown.new_movers > 0;
			extra.channels.clone_from(&grown.channels);
			extra.new_channels = grown.channels.iter().any(|&index| index >= channels_before);
			// another attachment starts a beam's scroll again
			extra.touched.extend(grown.refs.iter().map(|&index| &r.refs[index]).filter(|(_, property, _)| matches!(*property, "Attachment0" | "Attachment1")).map(|(referent, ..)| *referent));
			if extra.structure || grown.channels.iter().any(|&index| index >= channels_before && matches!(r.channels[index].property, "CFrame" | "Size")) {
				r.birth_boxes.get_mut().clear();
			}
			extra.places = extra.structure
				|| grown.refs.iter().any(|&index| matches!(r.refs[index].1, "PrimaryPart" | "Attachment0" | "Attachment1"))
				|| grown.file_refs.iter().any(|&(_, name)| matches!(name, "PrimaryPart" | "Attachment0" | "Attachment1"));
			extra.place_refs.clear();
			for &index in &grown.channels {
				let referent = r.channels[index].referent;
				if index >= channels_before || file.dom.get_by_ref(referent).is_none_or(|instance| props::is_a(instance, "Attachment")) {
					extra.place_refs.push(referent);
				}
			}
		}
		let r = &mut self.resolved;
		r.playback.events = !playback.actions.is_empty();
		if let Some(latest) = new_actions.iter().map(|action| action.at + 10.0).reduce(f32::max) {
			r.playback.events_latest = Some(r.playback.events_latest.map_or(latest, |kept| kept.max(latest)));
		}
		r.latest = r.playback.latest(r.time);
		self.actions = playback.actions.len();
		Ok(grown)
	}

	#[allow(clippy::too_many_arguments)]
	fn grow_with(
		&mut self,
		playback: &Playback,
		file: &Document,
		paths: &mut Paths<'_>,
		new_actions: &[Action],
		prev_time: f32,
		early: &[(usize, &'static str)],
		grafted: &[Ref],
		file_refs: &[(Ref, &'static str)],
		touched_motion: &[usize],
		start: f32,
		grown: &mut Grown,
	) -> Result<()> {
		if !grafted.is_empty() {
			self.graft(playback, file, paths, grafted, start, grown)?;
			if grown.anew.is_some() {
				return Ok(());
			}
		}
		if !early.is_empty() {
			let came: HashSet<Ref> = grown.grafted.iter().flat_map(|&top| descendants(file, top)).collect();
			for &(offset, reason) in early {
				let action = &new_actions[offset];
				if !parents_only(action) || !paths.get(&action.target)?.iter().all(|target| came.contains(target)) {
					grown.anew = Some(reason);
					return Ok(());
				}
			}
		}
		// the beams whose attachment before the playback's first is another now
		let mut renamed = Vec::new();
		for &(referent, property) in file_refs {
			if let Some(&index) = self.resolved.ref_by_key.get(&(referent, property)) {
				let named = file.dom.get_by_ref(referent).and_then(|instance| props::reference(instance, property)).unwrap_or(Ref::none());
				if std::mem::replace(&mut self.resolved.named[index], named) != named && matches!(property, "Attachment0" | "Attachment1") {
					renamed.push(referent);
				}
			}
			grown.file_refs.push((referent, property));
		}
		// the actions' events
		let mut lens: HashMap<Ref, [usize; 6]> = HashMap::new();
		{
			let r = &mut self.resolved;
			let mut sink = TimelineSink { timelines: &mut r.timelines, raw: Some(&mut r.out_of_world), touched: Some(&mut lens), worked: None };
			for action in new_actions {
				effect_events(action, file, paths, &r.grid, &mut sink, None)?;
			}
		}
		let old_parents = self.resolved.parents.len();
		let old_refs = self.resolved.refs.len();
		let old_channels = self.resolved.channels.len();
		let mut touched = StateTouched::default();
		{
			let r = &mut self.resolved;
			let mut state = StateEvents {
				channels: std::mem::take(&mut r.channels),
				known: std::mem::take(&mut r.channel_by_key),
				parents: std::mem::take(&mut r.parents),
				parent_by_ref: std::mem::take(&mut r.parent_by_ref),
				refs: std::mem::take(&mut r.refs),
				ref_by_key: std::mem::take(&mut r.ref_by_key),
				unread: std::mem::take(&mut r.unread),
			};
			let mut result = Ok(());
			let first = self.actions.min(playback.actions.len());
			for (offset, action) in new_actions.iter().enumerate() {
				state.unread.reading(Some(first + offset));
				result = state.add(action, file, paths, &r.grid, None, Some(&mut touched));
				if result.is_err() {
					break;
				}
			}
			let StateEvents { channels, known, parents, parent_by_ref, refs, ref_by_key, unread } = state;
			(r.channels, r.channel_by_key, r.parents, r.parent_by_ref, r.refs) = (channels, known, parents, parent_by_ref, refs);
			(r.ref_by_key, r.unread) = (ref_by_key, unread);
			r.unread.settle();
			result?;
		}
		let first = self.actions.min(playback.actions.len());
		for (offset, action) in new_actions.iter().enumerate() {
			self.note(file, paths, first + offset, action)?;
		}
		// an Explosion that went off at 0 for want of an emit and now has one
		if lens.keys().any(|referent| self.explosions_at_start.contains(referent) && self.emitted.contains(referent)) {
			grown.anew = Some("an Explosion's first emit");
			return Ok(());
		}
		// Inspect the new events before merging. The final speed can equal the old one even
		// when the first event in this take changes an already integrated step.
		let mut revised: HashMap<Ref, super::Late> = HashMap::new();
		// (for each emitter the first: its Rate, a switch, a call or a parenting that came late for a frame its Rate's scan went through)
		let mut late_rates: HashMap<Ref, f32> = HashMap::new();
		let mut revise = |referent, at: f32, lifetime: bool| {
			if at > prev_time + 1e-6 {
				return;
			}
			let Some(instance) = file.dom.get_by_ref(referent) else { return };
			let laid = instance.class == "Beam" || instance.class == "Trail";
			if laid || at < prev_time - 1e-6 {
				let first = if laid { &mut revised.entry(referent).or_insert([f32::INFINITY; 2])[usize::from(!lifetime)] } else { late_rates.entry(referent).or_insert(at) };
				*first = first.min(at);
			}
		};
		for referent in renamed {
			revise(referent, f32::NEG_INFINITY, false);
		}
		for (&referent, lens) in &lens {
			let r = &self.resolved;
			if let Some(raw) = r.out_of_world.get(&referent).map(|(raw, _)| raw).or_else(|| r.timelines.get(&referent)) {
				// (an emitter told again what it was at that moment steps as it did)
				fn again<T: Copy + PartialEq>(list: &[(f32, T)], (at, value): (f32, T)) -> bool {
					list[..list.partition_point(|&(time, _)| time <= at)].last().is_some_and(|&(_, last)| last == value)
				}
				let steps = keeps_clock(file, referent);
				// (a trail switched to what it was goes on as it did)
				let trail = file.dom.get_by_ref(referent).is_some_and(|instance| instance.class == "Trail");
				let switches = |&&set: &&(f32, bool)| if trail { super::switches_over(&raw.enabled[..lens[0]], set) } else { !steps || !again(&raw.enabled[..lens[0]], set) };
				for &set in raw.enabled[lens[0]..].iter().filter(switches) {
					revise(referent, set.0, false);
				}
				for (list, len) in [(&raw.time_scale, lens[1]), (&raw.spawn_scale, lens[2])] {
					for &set in list[len..].iter().filter(|&&set| !steps || !again(&list[..len], set)) {
						revise(referent, set.0, false);
					}
				}
				for burst in &raw.emits[lens[3]..] {
					revise(referent, burst.at, false);
				}
				for &at in &raw.clears[lens[4]..] {
					revise(referent, at, false);
				}
				for &(at, _) in &raw.offsets[lens[5]..] {
					revise(referent, at, false);
				}
			}
			self.settle_timeline(file, referent, Some(*lens), start);
		}
		// the channels given events: their states on from the last
		let mut channels = touched.channels;
		channels.extend(old_channels..self.resolved.channels.len());
		channels.sort_unstable();
		channels.dedup();
		let fast = self.resolved.fast;
		let mut late_sets: HashMap<usize, f32> = HashMap::new();
		let mut late_channels: Vec<(Ref, f32)> = Vec::new();
		for &index in &channels {
			let channel = &mut self.resolved.channels[index];
			if let Some(alias) = channel.alias {
				self.alias_of.insert((channel.referent, alias), index);
			}
			let read_again = match file.dom.get_by_ref(channel.referent).map(|instance| instance.class.as_str()) {
				Some("Beam") => super::BEAM_PROPERTIES.contains(&channel.property),
				// (as where the scene is resolved anew: [`Resolved::resume`]. Its switches are in its timeline, above)
				Some("Trail") => super::lays(channel.property) && channel.property != "Enabled",
				_ => false,
			};
			if read_again {
				for &(at, _) in &channel.events[channel.done..] {
					revise(channel.referent, at, channel.property == "Lifetime");
				}
			}
			if channel.property == "Rate"
				&& let Some(at) = channel.events[channel.done..].iter().map(|&(at, _)| at).filter(|&at| at < prev_time - 1e-6).reduce(f32::min)
			{
				late_channels.push((channel.referent, at));
			}
			if (crate::scene::particles::SENT_BY.contains(&channel.property) || crate::scene::legacy::SENT_BY.contains(&channel.property))
				&& let Some(at) = channel.events[channel.done..].iter().map(|&(at, _)| at).filter(|&at| at <= prev_time + 1e-6).reduce(f32::min)
			{
				late_sets.insert(index, at);
			}
			extend(channel, &self.resolved.grid, fast);
		}
		if let Some(live) = self.resolved.live.as_mut() {
			live.late_sets = late_sets;
		}
		grown.channels.extend(channels);
		// parentings and references, in time order (stably, as resolving sorts them)
		let mut parents = touched.parents;
		parents.sort_unstable();
		// (each named once for each change it was given, its last ones)
		if let Some(children) = self.resolved.birth_children.get_mut() {
			for given in parents.chunk_by(|a, b| a == b) {
				let changes = &self.resolved.parents[given[0]].1;
				for &(_, parent) in &changes[changes.len() - given.len()..] {
					children.entry(parent).or_default().insert(given[0]);
				}
			}
		}
		parents.dedup();
		for &index in &parents {
			self.resolved.parents[index].1.sort_by(|a, b| a.0.total_cmp(&b.0));
		}
		for index in old_parents..self.resolved.parents.len() {
			let referent = self.resolved.parents[index].0;
			let home = file.dom.get_by_ref(referent).map_or(Ref::none(), |instance| instance.parent());
			if let Some(children) = self.resolved.birth_children.get_mut() {
				children.entry(home).or_default().insert(index);
			}
			self.resolved.homes.push(home);
			self.targets.push(file.dom.get_by_ref(referent).map_or(Ref::none(), |instance| instance.parent()));
		}
		let mut refs = touched.refs;
		refs.sort_unstable();
		// each named once for each step it was given, its last ones
		for given in refs.chunk_by(|a, b| a == b) {
			let (referent, property, steps) = &self.resolved.refs[given[0]];
			if matches!(*property, "Attachment0" | "Attachment1") {
				for &(at, _) in &steps[steps.len() - given.len()..] {
					revise(*referent, at, false);
				}
			}
		}
		refs.dedup();
		for &index in &refs {
			self.resolved.refs[index].2.sort_by(|a, b| a.0.total_cmp(&b.0));
		}
		for index in old_refs..self.resolved.refs.len() {
			let (referent, property, _) = self.resolved.refs[index];
			self.resolved.named.push(file.dom.get_by_ref(referent).and_then(|instance| props::reference(instance, property)).unwrap_or(Ref::none()));
		}
		grown.refs.extend(refs);
		// what the new parentings take out of the world and back
		if !parents.is_empty() {
			self.parented(file, &parents, old_parents, start, !early.is_empty(), &mut |referent, at| revise(referent, at, false));
			grown.parents.extend(parents);
		}
		if !revised.is_empty() {
			if let Some(live) = self.resolved.live.as_mut() {
				let forgot = live.forgot;
				live.emitters.get_mut().revise(&revised, forgot);
				self.resolved.trails.get_mut().retain(|referent, scan| scan.revise(revised.get(referent), forgot));
			}
			let parked = self.resolved.beams.get_mut();
			for (referent, [lifetime, at]) in revised {
				if parked.get(&referent).is_some_and(|scan| lifetime.min(at) <= scan.time + 1e-6) {
					parked.remove(&referent);
				}
			}
		}
		for (referent, at) in late_channels {
			let first = late_rates.entry(referent).or_insert(at);
			*first = first.min(at);
		}
		if !late_rates.is_empty() {
			if let Some(live) = self.resolved.live.as_mut() {
				live.emitters.get_mut().revise_rates(&late_rates);
			}
			self.resolved.scans.get_mut().retain(|(referent, _), scan| late_rates.get(referent).is_none_or(|&at| !scan.counted(at)));
			for &referent in late_rates.keys() {
				for (system, rate, longest) in file.dom.get_by_ref(referent).filter(|_| keeps_clock(file, referent)).map(lasting_emitters).unwrap_or_default() {
					self.resolved.keep_rate((referent, system), rate, super::Longest::file(longest));
				}
			}
		}
		// the motion's new keys and new moving targets
		self.motion(playback, file, paths, touched_motion, grown)?;
		if grown.movers {
			self.find_movers(file);
		}
		Ok(())
	}

	/// An effect's timeline after it was given events (`lens`: its lists' lengths before; None: made anew): the new ones
	/// in time order after the old ones, as resolving sorts them, and taken out of the world where the playback takes it.
	fn settle_timeline(&mut self, file: &Document, referent: Ref, lens: Option<[usize; 6]>, start: f32) {
		let r = &mut self.resolved;
		let explosion = file.dom.get_by_ref(referent).is_some_and(|instance| instance.class == "Explosion");
		match r.out_of_world.get_mut(&referent) {
			Some((raw, spans)) => {
				if let Some(lens) = lens {
					merge(raw, lens);
				}
				let timeline = out_of_world_timeline(raw, spans, explosion, start);
				r.timelines.insert(referent, timeline);
			}
			None => {
				if let Some(timeline) = r.timelines.get_mut(&referent) {
					match lens {
						Some(lens) => {
							let scales = timeline.time_scale.len() != lens[1] || timeline.spawn_scale.len() != lens[2];
							let behind = merge(timeline, lens);
							if scales && !(behind && timeline.extend_curves(lens, start)) {
								*timeline = std::mem::take(timeline).with_curves(start);
							}
						}
						None => *timeline = std::mem::take(timeline).sorted(start),
					}
				}
			}
		}
		if let Some(extra) = r.live.as_mut() {
			extra.bump(referent);
		}
	}

	/// What the take's parentings (`parents`, by index; those from `old` on new) take out of the world and back: each
	/// effect with one in its line is looked at the take's parenting moments, and its timeline worked out again when it
	/// came in or went out ([`world_spans`]). `early`: some of them came before the last parenting's frame (of what came
	/// in this take, [`parents_only`]): the effects under the new ones are looked at every parenting moment, as resolving
	/// looks at them.
	fn parented(&mut self, file: &Document, parents: &[usize], old: usize, start: f32, early: bool, revise: &mut impl FnMut(Ref, f32)) {
		// the effects under what the playback parents for the first time
		let mut whole: Vec<Ref> = Vec::new();
		for index in old..self.resolved.parents.len() {
			let referent = self.resolved.parents[index].0;
			let effects: Vec<Ref> = descendants(file, referent)
				.into_iter()
				.filter(|effect| (early || !self.world.contains_key(effect)) && self.resolved.timelines.contains_key(effect) && file.dom.get_by_ref(*effect).is_some_and(|instance| world_runs(instance.class.as_str())))
				.collect();
			super::keep_emitter_seeds(file, &self.resolved.parent_by_ref, effects.iter().copied(), &mut self.resolved.emitter_seeds);
			for effect in effects {
				if early {
					whole.push(effect);
					continue;
				}
				// (in the world as at the start until now: nothing in its line was parented before)
				let inside = in_world(file, &self.resolved.parents, &self.resolved.parent_by_ref, effect, start);
				self.world.insert(effect, inside);
			}
		}
		let mut times: Vec<f32> = parents.iter().flat_map(|&index| self.resolved.parents[index].1.iter().map(|&(at, _)| at)).filter(|&at| at > self.last_parent && at > start).collect();
		times.sort_by(f32::total_cmp);
		times.dedup();
		let mut changed: Vec<(Ref, Vec<(f32, bool)>)> = Vec::new();
		{
			let r = &self.resolved;
			for (&effect, &inside) in &self.world {
				let mut now = inside;
				let mut changes = Vec::new();
				for &time in &times {
					let at = in_world(file, &r.parents, &r.parent_by_ref, effect, time);
					if at != now {
						changes.push((time, at));
						now = at;
					}
				}
				if !changes.is_empty() {
					changed.push((effect, changes));
				}
			}
		}
		if let Some(&last) = times.last() {
			self.last_parent = self.last_parent.max(last);
		}
		for (effect, changes) in changed {
			revise(effect, changes[0].0);
			self.world.insert(effect, changes.last().is_some_and(|&(_, inside)| inside));
			let r = &mut self.resolved;
			match r.out_of_world.get_mut(&effect) {
				Some((_, spans)) => spans.extend(changes),
				None => {
					let raw = r.timelines.get(&effect).cloned().unwrap_or_default();
					let first = in_world(file, &r.parents, &r.parent_by_ref, effect, start);
					let mut spans = vec![(start, first)];
					spans.extend(changes);
					r.out_of_world.insert(effect, (raw, spans));
				}
			}
			self.settle_timeline(file, effect, None, start);
		}
		// (each effect under a new parenting, its spans from the start as resolving finds them: [`world_spans`] of the same
		// parentings)
		let mut seen: HashSet<Ref> = HashSet::new();
		whole.retain(|&effect| seen.insert(effect));
		for effect in whole {
			revise(effect, start);
			let r = &mut self.resolved;
			let raw = match r.out_of_world.remove(&effect) {
				Some((raw, _)) => raw,
				None => r.timelines.get(&effect).cloned().unwrap_or_default(),
			};
			match world_spans(file, &r.parents, start, std::iter::once(effect)).pop() {
				Some((_, spans)) => {
					self.world.insert(effect, spans.last().is_some_and(|&(_, inside)| inside));
					r.out_of_world.insert(effect, (raw, spans));
				}
				None => {
					let inside = in_world(file, &r.parents, &r.parent_by_ref, effect, start);
					self.world.insert(effect, inside);
					r.timelines.insert(effect, raw);
				}
			}
			self.settle_timeline(file, effect, None, start);
		}
		// each parented instance's parent now
		let r = &self.resolved;
		for &index in parents {
			let (referent, events) = &r.parents[index];
			let target = target_at(file, *referent, events, r.time);
			let home = file.dom.get_by_ref(*referent).map_or(Ref::none(), |instance| instance.parent());
			let before = self.targets[index];
			if before.is_some() && before != home
				&& let Some(moved) = self.moved_in.get_mut(&before)
			{
				moved.remove(&index);
			}
			if target.is_some() && target != home {
				self.moved_in.entry(target).or_default().insert(index, *referent);
			}
			self.targets[index] = target;
		}
	}

	/// The motion's new keys (for `touched_motion` existing entries only, O(dirty) instead of scanning all tracks),
	/// and the tracks of new moving targets.
	fn motion(&mut self, playback: &Playback, file: &Document, paths: &Paths<'_>, touched_motion: &[usize], grown: &mut Grown) -> Result<()> {
		let existing_len = self.keys.len();
		if !touched_motion.is_empty() {
			let mut touched: Vec<usize> = touched_motion.iter().copied().filter(|&index| index < existing_len).collect();
			touched.sort_unstable();
			touched.dedup();
			for index in touched {
				let motion = &playback.motion[index];
				let taken = self.keys[index].min(motion.keys.len());
				let new_keys = &motion.keys[taken..];
				let r = &mut self.resolved;
				for track_index in r.motion_tracks[index].clone() {
					let track = &mut r.tracks[track_index];
					let physics = track.physics_from != motion.physics_from;
					track.physics_from = motion.physics_from;
					if new_keys.is_empty() {
						if physics {
							grown.tracks.push(track_index);
						}
						continue;
					}
					let old = track.keys.len();
					let last = track.keys.last().map(|key| (key.0, key.1));
					for key in new_keys {
						let key = track_key(motion, track.rest, key)?;
						std::sync::Arc::make_mut(&mut track.keys).push(key);
					}
					let ordered = track.keys[old.saturating_sub(1)..].windows(2).all(|pair| pair[0].0 <= pair[1].0);
					// the moment after which its poses may differ from the ones before: none were before its last key, and
					// a first new key where the last one stood holds it to there
					let from = if !ordered {
						std::sync::Arc::make_mut(&mut track.keys).sort_by(|a, b| a.0.total_cmp(&b.0));
						f32::NEG_INFINITY
					} else {
						match last {
							Some((at, pose)) if track.keys[old].0 > at && track.keys[old].1 == pose => track.keys[old].0,
							Some((at, _)) => at,
							None => f32::NEG_INFINITY,
						}
					};
					grown.tracks.push(track_index);
					if let Some(extra) = r.live.as_mut() {
						let entry = extra.track_from.entry(track_index).or_insert(from);
						*entry = entry.min(from);
					}
				}
				self.keys[index] = motion.keys.len();
			}
		}
		for motion in &playback.motion[existing_len..] {
			let r = &mut self.resolved;
			let first = r.tracks.len();
			for referent in paths.get(&motion.target)? {
				if let Some(tag) = &motion.tagged
					&& !file.dom.get_by_ref(referent).is_some_and(|instance| crate::scene::follow::has_tag(instance, tag))
				{
					continue;
				}
				let rest = rest_cframe(file, referent).ok_or_else(|| anyhow::anyhow!("playback: {} has no CFrame to move", motion.target))?;
				let mut keys = Vec::new();
				for key in &motion.keys {
					keys.push(track_key(motion, rest, key)?);
				}
				keys.sort_by(|a, b| a.0.total_cmp(&b.0));
				let track_index = r.tracks.len();
				r.tracks.push(Track { referent, rest, keys: keys.into(), physics_from: motion.physics_from });
				r.track_by_ref.entry(referent).or_insert(track_index);
				grown.tracks.push(track_index);
				if let Some(extra) = r.live.as_mut() {
					extra.track_from.insert(track_index, f32::NEG_INFINITY);
				}
			}
			r.motion_tracks.push(first..r.tracks.len());
			self.keys.push(motion.keys.len());
			grown.movers = true;
		}
		Ok(())
	}

	/// Takes in new instances (`tops`: each new subtree's top, already in `file`): their effects' timelines, the
	/// earlier actions that reach under where they came (as resolving the recording anew gives them those actions'
	/// events), what moves them.
	fn graft(&mut self, playback: &Playback, file: &Document, paths: &mut Paths<'_>, tops: &[Ref], start: f32, grown: &mut Grown) -> Result<()> {
		if self.wildcards {
			grown.anew = Some("a new instance where an action names every child");
			return Ok(());
		}
		let mut all: Vec<Ref> = Vec::new();
		for &top in tops {
			let Some(instance) = file.dom.get_by_ref(top) else {
				continue;
			};
			let parent = instance.parent();
			// (a name a sibling has: an earlier path names the new one too)
			if file.dom.get_by_ref(parent).is_some_and(|parent| parent.children().iter().any(|&child| child != top && file.dom.get_by_ref(child).is_some_and(|child| child.name == instance.name))) {
				grown.anew = Some("a new instance named as a sibling");
				return Ok(());
			}
			// (a moving model's pivot from its parts' centre)
			let mut current = parent;
			while let Some(ancestor) = file.dom.get_by_ref(current) {
				if let Some(&track) = self.resolved.track_by_ref.get(&current)
					&& rest_cframe(file, current).is_none_or(|rest| rest != self.resolved.tracks[track].rest)
				{
					grown.anew = Some("new parts in a moving model without a pivot");
					return Ok(());
				}
				current = ancestor.parent();
			}
			paths.add_child(parent, top, &instance.name);
			all.extend(descendants(file, top));
			grown.grafted.push(top);
		}
		let fresh: Vec<Ref> = all.iter().copied().filter(|&referent| file.dom.get_by_ref(referent).and_then(|instance| file_timeline(instance, self.resolved.playback.prewarm)).is_some()).collect();
		super::keep_emitter_seeds(file, &self.resolved.parent_by_ref, fresh.iter().copied(), &mut self.resolved.emitter_seeds);
		for &referent in &fresh {
			if let Some(timeline) = file.dom.get_by_ref(referent).and_then(|instance| file_timeline(instance, self.resolved.playback.prewarm)) {
				self.resolved.timelines.insert(referent, timeline);
			}
		}
		// the earlier actions that reach under the new instances, in their order, each with the new instances under its
		// target
		let mut reach_of: std::collections::BTreeMap<usize, Vec<Ref>> = std::collections::BTreeMap::new();
		for &top in &grown.grafted {
			let under = descendants(file, top);
			let mut current = file.dom.get_by_ref(top).map_or(Ref::none(), |instance| instance.parent());
			while let Some(ancestor) = file.dom.get_by_ref(current) {
				if let Some(reaching) = self.reaching.get(&current) {
					for &index in reaching {
						reach_of.entry(index).or_default().extend(under.iter().copied());
					}
				}
				current = ancestor.parent();
			}
		}
		let old_channels = self.resolved.channels.len();
		let old_parents = self.resolved.parents.len();
		let old_refs = self.resolved.refs.len();
		let mut touched = StateTouched::default();
		for (&index, reach) in &reach_of {
			let action = &playback.actions[index];
			if paths.get(&action.target)?.len() != 1 {
				grown.anew = Some("a new instance under an action of many targets");
				return Ok(());
			}
			if super::sets_a_worked_switch(action) && reach.iter().any(|referent| fresh.contains(referent)) {
				grown.anew = Some("a new effect whose switch or TimeScale was set by the value before");
				return Ok(());
			}
			let r = &mut self.resolved;
			let mut sink = TimelineSink { timelines: &mut r.timelines, raw: None, touched: None, worked: None };
			effect_events(action, file, paths, &r.grid, &mut sink, Some(reach))?;
			let mut state = StateEvents {
				channels: std::mem::take(&mut r.channels),
				known: std::mem::take(&mut r.channel_by_key),
				parents: std::mem::take(&mut r.parents),
				parent_by_ref: std::mem::take(&mut r.parent_by_ref),
				refs: std::mem::take(&mut r.refs),
				ref_by_key: std::mem::take(&mut r.ref_by_key),
				unread: std::mem::take(&mut r.unread),
			};
			state.unread.reading(Some(index));
			let result = state.add(action, file, paths, &r.grid, Some(reach), Some(&mut touched));
			let StateEvents { channels, known, parents, parent_by_ref, refs, ref_by_key, unread } = state;
			(r.channels, r.channel_by_key, r.parents, r.parent_by_ref, r.refs) = (channels, known, parents, parent_by_ref, refs);
			(r.ref_by_key, r.unread) = (ref_by_key, unread);
			result?;
		}
		self.resolved.unread.settle();
		if self.resolved.parents.len() != old_parents || touched.parents.iter().any(|&index| index < old_parents) || self.resolved.refs.len() != old_refs || touched.refs.iter().any(|&index| index < old_refs) {
			// (an earlier action parenting a class's instances, or setting their references: not taken up later)
			grown.anew = Some("a new instance an earlier action parents");
			return Ok(());
		}
		// the new channels' states
		for index in old_channels..self.resolved.channels.len() {
			let channel = &mut self.resolved.channels[index];
			if let Some(alias) = channel.alias {
				self.alias_of.insert((channel.referent, alias), index);
			}
			channel.finalize(&self.resolved.grid);
			if channel.events.last().is_some_and(|(at, _)| *at > self.resolved.time) {
				grown.anew = Some("a new instance under a pending set");
				return Ok(());
			}
			grown.channels.push(index);
		}
		// the new effects: an Explosion nothing emits goes off at 0, then their events in time order, then out of the world
		// where the playback takes their line
		for &referent in &fresh {
			let explosion = file.dom.get_by_ref(referent).is_some_and(|instance| instance.class == "Explosion");
			if let Some(timeline) = self.resolved.timelines.get_mut(&referent) {
				if explosion {
					if timeline.emits.is_empty() {
						timeline.emits.push(Burst::at(quantize(&self.resolved.grid, 0.0), 1));
						self.explosions_at_start.insert(referent);
					} else {
						self.emitted.insert(referent);
					}
				}
				*timeline = std::mem::take(timeline).sorted(start);
			}
			if file.dom.get_by_ref(referent).is_some_and(|instance| world_runs(instance.class.as_str())) {
				let spans = world_spans(file, &self.resolved.parents, start, std::iter::once(referent));
				for (effect, spans) in spans {
					let raw = self.resolved.timelines.get(&effect).cloned().unwrap_or_default();
					self.resolved.out_of_world.insert(effect, (raw, spans));
					self.settle_timeline(file, effect, None, start);
				}
				self.note_world(file, referent);
			}
			if let Some(extra) = self.resolved.live.as_mut() {
				extra.bump(referent);
			}
		}
		// what moves the new instances
		if !self.resolved.tracks.is_empty() {
			let r = &mut self.resolved;
			// (what the last frame's history found is not the file's)
			r.moving.get_mut().clear();
			let mut movers = Movers::default();
			for &referent in &all {
				if let Some(instance) = file.dom.get_by_ref(referent) {
					movers.add(r, file, instance);
				}
			}
			let found = std::mem::take(r.moving.get_mut());
			r.moving_base.extend(found);
			let Movers { list, part_in_track, model_rest, .. } = movers;
			grown.new_movers = list.len();
			if let Some(movers) = r.movers.get_mut() {
				if self.track_movers.len() < r.tracks.len() {
					self.track_movers.resize_with(r.tracks.len(), Vec::new);
				}
				for mover in list {
					let mover_idx = movers.list.len();
					self.mover_index.insert(mover_ref(mover), mover_idx);
					let entry = match mover {
						Mover::Part(referent, track) => {
							self.track_movers[track].push(mover_idx);
							let rest = file.dom.get_by_ref(referent).and_then(|instance| props::cframe(instance, "CFrame"));
							let is_self = r.tracks[track].referent == referent;
							let has_override = r.channel_by_key.contains_key(&(referent, "CFrame"))
								|| self.alias_of.contains_key(&(referent, "CFrame"))
								|| r.ref_by_key.contains_key(&(referent, "CFrame"));
							MoverCache { rest, is_self, has_override }
						}
						Mover::Model(referent, track) => {
							self.track_movers[track].push(mover_idx);
							let rest = file.dom.get_by_ref(referent).and_then(|instance| props::cframe(instance, "WorldPivotData"));
							let is_self = r.tracks[track].referent == referent;
							let has_override = r.channel_by_key.contains_key(&(referent, "WorldPivotData"))
								|| self.alias_of.contains_key(&(referent, "WorldPivotData"))
								|| r.ref_by_key.contains_key(&(referent, "WorldPivotData"));
							MoverCache { rest, is_self, has_override }
						}
					};
					self.mover_cache.push(entry);
					movers.list.push(mover);
				}
				movers.part_in_track.extend(part_in_track);
				movers.model_rest.extend(model_rest);
			}
		}
		Ok(())
	}

	/// Brings `applied` (the document at the last frame's state) to the latest frame's: the instances that came, then
	/// every property, parent and reference the take changed, set as [`Resolved::apply_state`] sets them on the file's
	/// document. What it changed goes in `changes`.
	#[doc(hidden)]
	pub fn apply(&mut self, file: &Document, applied: &mut Document, grown: &Grown, changes: &mut Changes) -> Result<()> {
		self.apply_with(FileView::Dual(file), applied, grown, changes)
	}

	/// Single-document variant of [`LiveState::apply`]: mutates `applied` in place while recording
	/// original file properties and parents in `overlay`.
	#[doc(hidden)]
	pub fn apply_single(&mut self, applied: &mut Document, overlay: &mut FileOverlay, grown: &Grown, changes: &mut Changes) -> Result<()> {
		self.apply_with(FileView::Single(overlay), applied, grown, changes)
	}

	fn apply_with(&mut self, mut file_view: FileView<'_>, applied: &mut Document, grown: &Grown, changes: &mut Changes) -> Result<()> {
		if !grown.parents.is_empty() {
			let document = match &file_view {
				FileView::Dual(file) => *file,
				FileView::Single(_) => &*applied,
			};
			self.resolved.check_parents(document, grown.parents.iter().map(|&index| self.resolved.parents[index].0))?;
		}
		// the new instances, under their parents where they are now
		match &mut file_view {
			FileView::Dual(file) => {
				for &top in &grown.grafted {
					copy_into(file, top, applied);
					changes.came.push(top);
				}
				if !grown.grafted.is_empty() {
					applied.roots = file.roots.clone();
					applied.lighting = file.lighting;
					applied.material_service = file.material_service;
					applied.notes = file.notes.clone();
					let parents: Vec<Ref> = grown.grafted.iter().filter_map(|&top| file.dom.get_by_ref(top).map(|instance| instance.parent())).collect();
					for parent in parents {
						if self.moved_in.get(&parent).is_some_and(|moved| !moved.is_empty()) {
							self.order_with(&file_view, applied, parent, changes);
						}
					}
				}
			}
			FileView::Single(overlay) => {
				for &top in &grown.grafted {
					changes.came.push(top);
				}
				if !grown.grafted.is_empty() {
					let parents: Vec<Ref> = grown.grafted.iter().map(|&top| overlay.file_parent(applied, top)).collect();
					for parent in parents {
						if self.moved_in.get(&parent).is_some_and(|moved| !moved.is_empty()) {
							self.order_with(&file_view, applied, parent, changes);
							if !changes.orders.contains(&parent) {
								changes.orders.push(parent);
							}
						}
					}
				}
			}
		}
		// (Roblox's own GUI is read over the frames so far: anew each frame, as a resolution made anew reads it)
		*self.resolved.chrome.get_mut() = None;
		// Keep `MoverCache::has_override` accurate when any new channel, alias, or ref targets a mover's property.
		if let Some(movers) = self.resolved.movers.get() {
			for &index in &grown.channels {
				let channel = &self.resolved.channels[index];
				if (matches!(channel.property, "CFrame" | "WorldPivotData")
					|| channel.alias.is_some_and(|a| matches!(a, "CFrame" | "WorldPivotData")))
					&& let Some(&mover_idx) = self.mover_index.get(&channel.referent)
				{
					let want = match movers.list[mover_idx] {
						Mover::Part(..) => "CFrame",
						Mover::Model(..) => "WorldPivotData",
					};
					if channel.property == want || channel.alias == Some(want) {
						self.mover_cache[mover_idx].has_override = true;
					}
				}
			}
			for &index in &grown.refs {
				let (referent, property, _) = self.resolved.refs[index];
				if matches!(property, "CFrame" | "WorldPivotData")
					&& let Some(&mover_idx) = self.mover_index.get(&referent)
				{
					let want = match movers.list[mover_idx] {
						Mover::Part(..) => "CFrame",
						Mover::Model(..) => "WorldPivotData",
					};
					if property == want {
						self.mover_cache[mover_idx].has_override = true;
					}
				}
			}
		}
		// Keep `r.moving` clean for `apply_history` (zero lock via `get_mut()`).
		self.resolved.moving.get_mut().clear();
		self.apply_epoch += 1;
		let epoch = self.apply_epoch;
		if self.delta_cache.len() < self.resolved.tracks.len() {
			self.delta_cache.resize(self.resolved.tracks.len(), (0, Affine3A::IDENTITY));
		}
		let cframe_ustr = rbx_dom_weak::ustr("CFrame");
		let pivot_ustr = rbx_dom_weak::ustr("WorldPivotData");
		let mut override_keys: Vec<(Ref, &'static str, Option<Variant>)> = Vec::new();
		if let Some(movers) = self.resolved.movers.get() {
			let r = &self.resolved;
			let time = r.time;
			let mover_cache = &self.mover_cache;
			let delta_cache = &mut self.delta_cache;
			let mut eval_and_apply = |mover_idx: usize, file_view: &mut FileView<'_>| {
				let mover = movers.list[mover_idx];
				let mc = mover_cache[mover_idx];
				let delta_of = |delta_cache: &mut [(u64, Affine3A)], track: usize| -> Affine3A {
					let slot = &mut delta_cache[track];
					if slot.0 != epoch {
						slot.0 = epoch;
						slot.1 = r.tracks[track].delta(time);
					}
					slot.1
				};
				let (referent, prop_str, prop_ustr, val, is_part) = match mover {
					Mover::Part(referent, track) => {
						let Some(rest) = mc.rest else { return };
						let cframe = if mc.is_self { r.tracks[track].pose(time) } else { delta_of(delta_cache, track) * rest };
						(referent, "CFrame", cframe_ustr, Variant::from(crate::scene::build::cframe(cframe)), true)
					}
					Mover::Model(referent, track) => {
						let Some(rest) = mc.rest else { return };
						let pivot = if mc.is_self { r.tracks[track].pose(time) } else { delta_of(delta_cache, track) * rest };
						(referent, "WorldPivotData", pivot_ustr, Variant::OptionalCFrame(Some(crate::scene::build::cframe(pivot))), false)
					}
				};
				if mc.has_override {
					override_keys.push((referent, prop_str, Some(val)));
				} else if is_part {
					if applied.dom.get_by_ref(referent).is_some_and(|instance| instance.properties.get(&prop_ustr) != Some(&val)) {
						applied.keep_seed(referent);
						if let Some(instance) = applied.dom.get_by_ref_mut(referent) {
							if let FileView::Single(overlay) = file_view
								&& !overlay.holds(referent, prop_ustr)
							{
								overlay.record_prop(referent, prop_ustr, instance.properties.get(&prop_ustr).cloned());
							}
							if let Some(slot) = instance.properties.get_mut(&prop_ustr) {
								*slot = val;
							} else {
								instance.properties.insert(prop_ustr, val);
							}
						}
						changes.props.push((referent, prop_ustr));
					}
				} else if let Some(instance) = applied.dom.get_by_ref_mut(referent) {
					let changed = match instance.properties.get_mut(&prop_ustr) {
						Some(slot) if *slot == val => false,
						Some(slot) => {
							if let FileView::Single(overlay) = file_view
								&& !overlay.holds(referent, prop_ustr)
							{
								overlay.record_prop(referent, prop_ustr, Some(slot.clone()));
							}
							*slot = val;
							true
						}
						None => {
							if let FileView::Single(overlay) = file_view
								&& !overlay.holds(referent, prop_ustr)
							{
								overlay.record_prop(referent, prop_ustr, None);
							}
							instance.properties.insert(prop_ustr, val);
							true
						}
					};
					if changed {
						changes.props.push((referent, prop_ustr));
					}
				}
			};
			if grown.movers {
				for mover_idx in 0..movers.list.len() {
					eval_and_apply(mover_idx, &mut file_view);
				}
			} else {
				let first_new = movers.list.len() - grown.new_movers;
				let mut dirty_movers = std::mem::take(&mut self.scratch_dirty_movers);
				dirty_movers.clear();
				for &track in &grown.tracks {
					if let Some(list) = self.track_movers.get(track) {
						dirty_movers.extend_from_slice(list);
					}
				}
				dirty_movers.extend(first_new..movers.list.len());
				dirty_movers.sort_unstable();
				dirty_movers.dedup();
				for &mover_idx in &dirty_movers {
					eval_and_apply(mover_idx, &mut file_view);
				}
				self.scratch_dirty_movers = dirty_movers;
			}
		}
		if !override_keys.is_empty() || !grown.channels.is_empty() || !grown.refs.is_empty() || !grown.file_refs.is_empty() {
			let mut settled: std::collections::HashSet<(Ref, &'static str), foldhash::fast::RandomState> = std::collections::HashSet::default();
			for (referent, property, mover) in override_keys {
				settled.insert((referent, property));
				self.settle(&mut file_view, applied, referent, property, mover, changes)?;
			}
			for &index in &grown.channels {
				let channel = &self.resolved.channels[index];
				let (referent, property, alias) = (channel.referent, channel.property, channel.alias);
				for name in std::iter::once(property).chain(alias) {
					if settled.insert((referent, name)) {
						let mover = self.mover_value(referent, name);
						self.settle(&mut file_view, applied, referent, name, mover, changes)?;
					}
				}
			}
			for &index in &grown.refs {
				let (referent, property, _) = self.resolved.refs[index];
				if settled.insert((referent, property)) {
					self.settle(&mut file_view, applied, referent, property, None, changes)?;
				}
			}
			for &(referent, property) in &grown.file_refs {
				if settled.insert((referent, property)) {
					self.settle(&mut file_view, applied, referent, property, None, changes)?;
				}
				// With one document a completed reference is already in place before settle.
				// Only overlaid properties have a previous applied value to compare against.
				if let FileView::Single(overlay) = &file_view {
					let name = rbx_dom_weak::ustr(property);
					if !overlay.holds(referent, name) {
						changes.props.push((referent, name));
					}
				}
			}
		}
		// the parents, in the order resolving keeps them
		let mut orders: Vec<Ref> = Vec::new();
		for &index in &grown.parents {
			let referent = self.resolved.parents[index].0;
			let target = self.targets[index];
			let home = match &file_view {
				FileView::Dual(file) => file.dom.get_by_ref(referent).map_or(Ref::none(), |instance| instance.parent()),
				FileView::Single(overlay) => overlay.file_parent(applied, referent),
			};
			let now = applied.dom.get_by_ref(referent).map_or(Ref::none(), |instance| instance.parent());
			// (a parent not in the document leaves it where the file has it)
			let target = if target.is_some() && applied.dom.get_by_ref(target).is_none() { home } else { target };
			if target != now {
				if let FileView::Single(overlay) = &mut file_view {
					overlay.record_reparent(applied, referent, now, target);
				}
				applied.dom.transfer_within(referent, target);
				changes.parents.push((referent, now));
				if target.is_some() {
					orders.push(target);
				}
			}
		}
		orders.sort_unstable_by_key(|parent| format!("{parent:?}"));
		orders.dedup();
		for parent in orders {
			self.order_with(&file_view, applied, parent, changes);
		}
		// Read applied parents, including changes to ancestors, and the final model pivots.
		let r = &self.resolved;
		if !r.tracks.is_empty() {
			let frames = match &mut self.attachments {
				Some(frames) => {
					frames.update(r, applied, grown, changes);
					frames
				}
				None => self.attachments.insert(AttachmentFrames::new(r, applied)),
			};
			for index in 0..frames.order.len() {
				if !frames.dirty[index] {
					continue;
				}
				let (referent, track) = frames.order[index];
				frames.mark(referent);
				frames.dirty[index] = false;
				if let Some(local) = r.attachment_local(applied, referent, track) {
					file_view.write_property(applied, referent, cframe_ustr, Some(local), changes);
				}
			}
		}
		Ok(())
	}

	/// A moving instance's CFrame or pivot as its mover sets it at the latest frame, when it has one.
	fn mover_value(&self, referent: Ref, property: &str) -> Option<Variant> {
		if !matches!(property, "CFrame" | "WorldPivotData") {
			return None;
		}
		let r = &self.resolved;
		let movers = r.movers.get()?;
		let time = r.time;
		let mover_idx = *self.mover_index.get(&referent)?;
		let mover = movers.list[mover_idx];
		let mc = self.mover_cache[mover_idx];
		match mover {
			Mover::Part(of, track) if of == referent && property == "CFrame" => {
				let rest = mc.rest?;
				let moving = &r.tracks[track];
				return Some(crate::scene::build::cframe(if mc.is_self { moving.pose(time) } else { moving.delta(time) * rest }).into());
			}
			Mover::Model(of, track) if of == referent && property == "WorldPivotData" => {
				let rest = mc.rest?;
				let moving = &r.tracks[track];
				return Some(Variant::OptionalCFrame(Some(crate::scene::build::cframe(if mc.is_self { moving.pose(time) } else { moving.delta(time) * rest }))));
			}
			_ => {}
		}
		None
	}

	/// Sets one property of one instance in `applied` as [`Resolved::apply_state`] leaves it at the latest frame: the
	/// file's value, its mover's (`mover`), its channel's or its alias channel's, its reference's, the last of these that
	/// sets it.
	fn settle(&self, file_view: &mut FileView<'_>, applied: &mut Document, referent: Ref, property: &'static str, mover: Option<Variant>, changes: &mut Changes) -> Result<()> {
		let r = &self.resolved;
		let time = r.time;
		let name = rbx_dom_weak::ustr(property);
		let (class, file_value_owned) = match &*file_view {
			FileView::Dual(file) => {
				let Some(file_instance) = file.dom.get_by_ref(referent) else {
					return Ok(());
				};
				(file_instance.class, file_instance.properties.get(&name).cloned())
			}
			FileView::Single(overlay) => {
				let Some(instance) = applied.dom.get_by_ref(referent) else {
					return Ok(());
				};
				(instance.class, overlay.file_prop(applied, referent, name).cloned())
			}
		};
		let moved = mover.is_some();
		let mut value = mover;
		if let Some(&index) = r.channel_by_key.get(&(referent, property)) {
			let channel = &r.channels[index];
			// (what the document holds there then: the mover's value, else the file's or its class's default)
			let existing = if moved {
				value.as_ref()
			} else {
				file_value_owned.as_ref().or_else(|| props::default(class, name))
			};
			if let Some(converted) = channel_value(applied, channel, time, existing)? {
				value = Some(converted);
			}
		} else if let Some(&index) = self.alias_of.get(&(referent, property)) {
			let channel = &r.channels[index];
			if let Some(old) = file_value_owned.as_ref()
				&& let Some(converted) = alias_value(applied, channel, time, old)?
			{
				value = Some(converted);
			}
		}
		if let Some(&index) = r.ref_by_key.get(&(referent, property)) {
			let events = &r.refs[index].2;
			let pos = if events.last().is_some_and(|(at, _)| *at <= time + 1e-6) {
				events.len()
			} else {
				events.partition_point(|(at, _)| *at <= time + 1e-6)
			};
			if pos > 0 {
				value = Some(Variant::Ref(events[pos - 1].1));
			}
		}
		file_view.write_property(applied, referent, name, value.or(file_value_owned), changes);
		Ok(())
	}

	/// Puts `parent`'s children in the order [`Resolved::apply_state`] leaves them in: the file's that are still there, in
	/// the file's order, then those the playback put there, in the order it first parents them.
	fn order_with(&self, file_view: &FileView<'_>, applied: &mut Document, parent: Ref, changes: &mut Changes) {
		let r = &self.resolved;
		let mut desired: Vec<Ref> = Vec::new();
		let file_children: &[Ref] = match file_view {
			FileView::Dual(file) => file.dom.get_by_ref(parent).map_or(&[], |instance| instance.children()),
			FileView::Single(overlay) => overlay.file_children(applied, parent),
		};
		for &child in file_children {
			let stays = match r.parent_by_ref.get(&child) {
				Some(&index) => self.targets[index] == parent || (self.targets[index].is_some() && applied.dom.get_by_ref(self.targets[index]).is_none()),
				None => true,
			};
			if stays {
				desired.push(child);
			}
		}
		if let Some(moved) = self.moved_in.get(&parent) {
			desired.extend(moved.values().copied());
		}
		let Some(current) = applied.dom.get_by_ref(parent).map(|instance| instance.children().to_vec()) else {
			return;
		};
		if current == desired {
			return;
		}
		let same = current.iter().zip(&desired).take_while(|(a, b)| a == b).count();
		for &child in &desired[same..] {
			if applied.dom.get_by_ref(child).is_some() {
				applied.dom.transfer_within(child, parent);
			}
		}
		changes.orders.push(parent);
	}
}

/// What a channel sets its property to at `time` in a document whose value there is `existing` (None: it sets
/// nothing then), converted as [`Resolved::apply_state`] converts it.
pub(super) fn channel_value(document: &Document, channel: &Channel, time: f32, existing: Option<&Variant>) -> Result<Option<Variant>> {
	if channel.keyframes.is_empty() {
		let index = if channel.states.last().is_some_and(|(at, _)| *at <= time + 1e-6) {
			channel.states.len()
		} else {
			channel.states.partition_point(|(at, _)| *at <= time + 1e-6)
		};
		if index == 0 {
			return Ok(None);
		}
		if let ChannelState::Value { json, primary, .. } = &channel.states[index - 1].1 {
			let Some(value) = json.as_ref() else {
				return Ok(None);
			};
			let converted = match primary.get() {
				Some(cached) => cached.clone(),
				None => {
					let converted = channel.primary_variant(value, existing).map_err(|error| error.context(format!("playback: {}", channel.property)))?;
					let converted = document.local_content(converted);
					let _ = primary.set(converted.clone());
					converted
				}
			};
			return Ok(Some(converted));
		}
	}
	let Some(value) = channel.at(time) else {
		return Ok(None);
	};
	let converted = channel.primary_variant(&value, existing).map_err(|error| error.context(format!("playback: {}", channel.property)))?;
	Ok(Some(document.local_content(converted)))
}

/// What a channel sets its content ID name (its alias) to at `time`, where the instance holds `old` there.
fn alias_value(document: &Document, channel: &Channel, time: f32, old: &Variant) -> Result<Option<Variant>> {
	if channel.keyframes.is_empty() {
		let index = if channel.states.last().is_some_and(|(at, _)| *at <= time + 1e-6) {
			channel.states.len()
		} else {
			channel.states.partition_point(|(at, _)| *at <= time + 1e-6)
		};
		if index == 0 {
			return Ok(None);
		}
		if let ChannelState::Value { json, alias, .. } = &channel.states[index - 1].1 {
			let Some(value) = json.as_ref() else {
				return Ok(None);
			};
			let converted = match alias.get() {
				Some(cached) => cached.clone(),
				None => {
					let computed = Some(document.local_content(channel.alias_variant(value, old)?));
					let _ = alias.set(computed.clone());
					computed
				}
			};
			return Ok(converted);
		}
	}
	let Some(value) = channel.at(time) else {
		return Ok(None);
	};
	Ok(Some(document.local_content(channel.alias_variant(&value, old)?)))
}

/// The instance a mover moves.
fn mover_ref(mover: Mover) -> Ref {
	match mover {
		Mover::Part(referent, _) | Mover::Model(referent, _) => referent,
	}
}

/// Whether an action only parents its target (a path naming no wildcard) elsewhere: one before the last that parents what
/// came in its take changes nothing an earlier take worked out (what it parents has no state, timeline or parenting from
/// before, and nothing else is under it), and resolving takes each parenting in its time order whichever take it came in.
fn parents_only(action: &Action) -> bool {
	let wild = |path: &str| super::super::load::trim_path(path).is_empty() || path.contains('*');
	action.parent.as_deref().is_some_and(|parent| !parent.contains('*'))
		&& !wild(&action.target)
		&& action.set.is_empty()
		&& action.class.is_none()
		&& action.enabled.is_none()
		&& action.time_scale.is_none()
		&& action.emit.is_none()
		&& action.texture_offset.is_none()
		&& !action.clear
		&& !action.force
		&& action.cframe.is_none()
}

/// The parent an instance the playback parents has at `time`: the last one it was given by then, else the file's.
fn target_at(file: &Document, referent: Ref, events: &[(f32, Ref)], time: f32) -> Ref {
	let pos = events.partition_point(|(at, _)| *at <= time + 1e-6);
	if pos > 0 { events[pos - 1].1 } else { file.dom.get_by_ref(referent).map_or(Ref::none(), |instance| instance.parent()) }
}

/// Whether an instance is in the world at `time` while the playback parents things elsewhere, as [`world_spans`] finds it.
fn in_world(file: &Document, parents: &[(Ref, Vec<(f32, Ref)>)], parent_by_ref: &HashMap<Ref, usize>, referent: Ref, time: f32) -> bool {
	let parent_at = |referent: Ref| -> Ref {
		match parent_by_ref.get(&referent) {
			Some(&index) => target_at(file, referent, &parents[index].1, time),
			None => file.dom.get_by_ref(referent).map_or(Ref::none(), |instance| instance.parent()),
		}
	};
	super::stands_in_world(file, referent, parent_at)
}

/// A timeline's lists after events were added at their ends (`lens`: their lengths before): each in time order, the
/// new ones after the old ones at one time, as resolving sorts them all. Whether the new TimeScales all came behind the
/// old ones.
fn merge(timeline: &mut Timeline, lens: [usize; 6]) -> bool {
	fn merged<T>(list: &mut [T], from: usize, at: impl Fn(&T) -> f32) -> bool {
		if from >= list.len() {
			return true;
		}
		list[from..].sort_by(|a, b| at(a).total_cmp(&at(b)));
		let behind = from == 0 || at(&list[from]) >= at(&list[from - 1]);
		if !behind {
			list.sort_by(|a, b| at(a).total_cmp(&at(b)));
		}
		behind
	}
	// (what comes for a frame its clocks have let go of counts from the first they have not)
	if let Some(cut) = timeline.folded.as_ref().map(|folded| folded.cut) {
		timeline.enabled[lens[0]..].iter_mut().for_each(|event| event.0 = event.0.max(cut));
		for event in timeline.time_scale[lens[1]..].iter_mut().chain(&mut timeline.spawn_scale[lens[2]..]) {
			event.0 = event.0.max(cut);
		}
	}
	merged(&mut timeline.enabled, lens[0], |event| event.0);
	let behind = merged(&mut timeline.time_scale, lens[1], |event| event.0) & merged(&mut timeline.spawn_scale, lens[2], |event| event.0);
	merged(&mut timeline.emits, lens[3], |burst| burst.at);
	merged(&mut timeline.clears, lens[4], |&clear| clear);
	merged(&mut timeline.offsets, lens[5], |event| event.0);
	behind
}

/// An emitter's switches or TimeScales after its scene was resolved anew: `kept`, those up to the frame its sweeps went
/// through (`held`), then those of the actions left (`now`). `late`: some action came since for a frame before that, so what
/// `kept` hasn't is put in too, no earlier than the frame its clocks go on from (`cut`).
fn spliced<T: Copy + PartialEq>(mut kept: Vec<(f32, T)>, now: &[(f32, T)], held: impl Fn(f32) -> bool, late: bool, cut: Option<f32>) -> Vec<(f32, T)> {
	let (before, after) = now.split_at(now.partition_point(|&(at, _)| held(at)));
	if late {
		let first = cut.and(kept.first()).map_or(f32::NEG_INFINITY, |&(at, _)| at);
		for &(at, value) in before {
			if (cut.is_some() && at <= first) || kept.contains(&(at, value)) {
				continue;
			}
			let index = match cut {
				Some(cut) if at < cut => kept.partition_point(|&(other, _)| other < cut),
				_ => kept.partition_point(|&(other, _)| other <= at),
			};
			kept.insert(index, (cut.map_or(at, |cut| at.max(cut)), value));
		}
	}
	kept.extend_from_slice(after);
	kept
}

/// A channel's states on through its new events ([`Channel::finalize`] for the events after those its states follow),
/// worked out from the start where that would not give the same: a tween, keyframes, new events at or before the last.
#[doc(hidden)]
pub fn extend(channel: &mut Channel, grid: &[f32], fast: bool) {
	let from = channel.done;
	// (a tween's state comes of a tween's play: [`Channel::finalize`] notes those it went through, the take's are the rest;
	// `R_OBJECT_LIVE_HISTORY_FAST=0` looks through them all, as before)
	let tweened = !channel.keyframes.is_empty()
		|| if fast {
			channel.tweens || channel.events.get(from..).is_some_and(|new| new.iter().any(|(_, event)| matches!(event, Event::Tween(_))))
		} else {
			channel.events.iter().any(|(_, event)| matches!(event, Event::Tween(_))) || channel.states.iter().any(|(_, state)| matches!(state, ChannelState::Tween { .. }))
		};
	if from == 0 || tweened || from > channel.events.len() {
		channel.finalize(grid);
		return;
	}
	channel.events[from..].sort_by(|a, b| a.0.total_cmp(&b.0));
	if channel.events.get(from).is_some_and(|event| event.0 <= channel.events[from - 1].0 + 1e-6) {
		channel.finalize(grid);
		return;
	}
	let initial = channel.initial.as_ref();
	let mut value: Option<serde_json::Value> = match channel.states.last() {
		Some((_, ChannelState::Value { json, .. })) => json.clone(),
		_ => None,
	};
	let mut next = from;
	while next < channel.events.len() {
		let time = channel.events[next].0;
		let first = next;
		while next < channel.events.len() && channel.events[next].0 <= time + 1e-6 {
			next += 1;
		}
		for (_, event) in &channel.events[first..next] {
			if let Event::Set(set, facet) = event {
				let current = value.as_ref().or(initial);
				if let Some(resolved) = channel.given(set, *facet, current, initial) {
					value = Some(channel.written(resolved));
				}
			}
		}
		let same = matches!(channel.states.last(), Some((_, ChannelState::Value { json, .. })) if *json == value);
		if !same {
			channel.states.push((time, ChannelState::value(value.clone())));
		}
	}
	channel.done = channel.events.len();
}

/// How far before the cut an entry stands to be the state kept at it: later than this, a frame at the cut could read it
/// apart from the one before (a key exactly at a frame lerps from the one before; a state within its 1e-6 of it).
const FORGET_MARGIN: f32 = 1e-3;

/// Whether a list is in time order.
#[doc(hidden)]
pub fn in_order<T>(list: &[T], at: impl Fn(&T) -> f32) -> bool {
	super::visited(list.len());
	list.windows(2).all(|pair| at(&pair[0]) <= at(&pair[1]))
}

/// Forgets a track's keys before its last one before `cut` ([`FORGET_MARGIN`]), when they are at least half as many as
/// those kept (so each key is moved about once and the track holds at most half again what it needs): its pose at `cut` and
/// after is what it was ([`Track::pose`] holds the first key before it). Returns the keys forgotten.
pub(super) fn forget_track(track: &mut Track, cut: f32, eager: bool, moments: Option<&Moments>) -> usize {
	let before = track.keys.partition_point(|key| key.0 < cut - FORGET_MARGIN);
	if before < 2 {
		return 0;
	}
	let few = |forgotten: usize| forgotten == 0 || (!eager && forgotten * 2 < track.keys.len() - forgotten);
	if few(before - 1) || !in_order(&track.keys[..before], |key| key.0) {
		return 0;
	}
	let read = moments.map(|moments| moments.read(&track.keys[..before - 1], 1, |key| key.0)).unwrap_or_default();
	let forgotten = before - 1 - read.len();
	if few(forgotten) {
		return 0;
	}
	let keys = std::sync::Arc::make_mut(&mut track.keys);
	drop_but(keys, before - 1, &read);
	if eager {
		keys.shrink_to_fit();
	}
	forgotten
}

/// Plans the cut of a channel's states before its last one before `cut` ([`FORGET_MARGIN`]) but for those read at one of the `moments`, and its events
/// up to that state's made one set of its value at its moment for each state left (what [`Channel::finalize`] works out again on from there), when
/// they are at least half as many as those kept: its value at `cut` and after is what it was. A keyframe tween's channel, or one a tween plays,
/// keeps all. Returns the states before `cut` that stay, by index, and the count of events to replace.
fn channel_cut(channel: &Channel, cut: f32, eager: bool, moments: Option<&Moments>) -> Option<(Vec<usize>, usize)> {
	if !channel.keyframes.is_empty() || channel.tweens {
		return None;
	}
	let before = channel.states.partition_point(|(at, _)| *at < cut - FORGET_MARGIN);
	if before < 2 {
		return None;
	}
	let few = |forgotten: usize| forgotten == 0 || (!eager && forgotten * 2 < channel.states.len() - forgotten);
	if few(before - 1) {
		return None;
	}
	let mut held = moments.map(|moments| moments.read(&channel.states[..before - 1], 0, |state| state.0)).unwrap_or_default();
	held.push(before - 1);
	if few(before - held.len()) || held.iter().any(|&index| !matches!(channel.states[index].1, ChannelState::Value { json: Some(_), .. })) {
		return None;
	}
	let at = channel.states[before - 1].0;
	let done = channel.done.min(channel.events.len());
	let through = channel.events[..done].partition_point(|(time, _)| *time <= at + 1e-6);
	if through == 0 || !in_order(&channel.events[..through], |event| event.0) || channel.events[..through].iter().any(|(_, event)| matches!(event, Event::Tween(_))) {
		return None;
	}
	Some((held, through))
}

/// Cuts them as [`channel_cut`] planned. Returns the states forgotten.
fn forget_channel(channel: &mut Channel, held: &[usize], through: usize, eager: bool) -> usize {
	let sets: Vec<_> = held.iter().map(|&index| {
		let (at, ChannelState::Value { json: Some(value), .. }) = &channel.states[index] else { unreachable!() };
		(*at, Event::Set(value.clone(), None))
	}).collect();
	let count = held[held.len() - 1] + 1;
	drop_but(&mut channel.states, count, held);
	channel.done = channel.done.min(channel.events.len()) - through + sets.len();
	channel.events.splice(..through, sets).for_each(drop);
	if eager {
		channel.states.shrink_to_fit();
		channel.events.shrink_to_fit();
	}
	count - held.len()
}

/// Copies an instance and everything under it from `file` into `applied` with the same referents, under the parent it
/// has in `file`.
fn copy_into(file: &Document, top: Ref, applied: &mut Document) {
	let builder = |instance: &rbx_dom_weak::Instance| {
		rbx_dom_weak::InstanceBuilder::new(instance.class).with_referent(instance.referent()).with_name(instance.name.clone()).with_properties(instance.properties.iter().map(|(name, value)| (*name, value.clone())))
	};
	let mut queue: std::collections::VecDeque<Ref> = std::collections::VecDeque::from([top]);
	while let Some(referent) = queue.pop_front() {
		if let Some(instance) = file.dom.get_by_ref(referent) {
			if applied.dom.get_by_ref(instance.parent()).is_some() && applied.dom.get_by_ref(referent).is_none() {
				applied.dom.insert(instance.parent(), builder(instance));
			}
			queue.extend(instance.children().iter().copied());
		}
	}
}

impl Paths<'_> {
	/// Notes a child that came under `parent` in the children indexed for it.
	fn add_child(&mut self, parent: Ref, child: Ref, name: &str) {
		if let Some(by_name) = self.cache.get_mut().children.get_mut(&parent) {
			by_name.entry(name.to_string()).or_default().push(child);
		}
	}
}

/// What an emitter's view is worked out for, bit for bit, besides what it is set to: where it stands (its anchor: its frame, or its track and its
/// place on it).
pub(super) fn view_key(mount: super::EmitterFrames<'_>) -> Vec<u32> {
	let mut key: Vec<u32> = Vec::with_capacity(32);
	match *mount.anchor {
		_ if mount.source.is_some() => key.push(4),
		TrailAnchor::Tracked { track, local } => {
			key.extend([1, track as u32]);
			key.extend(local.to_cols_array().map(f32::to_bits));
		}
		TrailAnchor::Dynamic { track, inv, cframe } => {
			key.extend([2, track as u32]);
			key.extend(inv.to_cols_array().map(f32::to_bits));
			key.extend(cframe.to_cols_array().map(f32::to_bits));
		}
		TrailAnchor::Static { cframe } => {
			key.push(3);
			key.extend(cframe.to_cols_array().map(f32::to_bits));
		}
	}
	key
}

impl Resolved<'_> {
	/// [`Resolved::watched_timeline`] for a live scene's resolution: the view kept from the frame before and scanned on
	/// through the new frames (from where a track's new keys may have moved the emitter), the same as working it out over
	/// the whole grid each frame.
	#[allow(clippy::too_many_arguments)]
	pub(super) fn watched_live(&self, live: &Extra, document: &Document, referent: Ref, base: &Timeline, emitter: &crate::scene::particles::ParticleEmitter, mount: super::EmitterFrames<'_>, size_channel: Option<&Channel>) -> Arc<Timeline> {
		let view_key_of = (referent, system_key(emitter));
		let version = live.version(referent);
		let mut views = live.views.lock();
		let scan = views.entry(view_key_of).or_insert_with(ViewScan::new);
		scan.advance(self, live, document, || base, emitter, mount, size_channel, Some(view_key(mount)), version).0.clone()
	}
}

impl ViewScan {
	pub(super) fn mask(&self) -> Option<Arc<Timeline>> {
		self.masked().cloned()
	}

	pub(super) fn masked(&self) -> Option<&Arc<Timeline>> {
		self.masked.as_ref().map(|masked| &masked.timeline)
	}

	/// Its turns, as [`Timeline::watched`] takes them.
	fn turns(&self) -> Vec<(f32, f32)> {
		super::visited(self.view.len());
		self.view.iter().map(|&(from, seen, _)| (from, seen)).collect()
	}

	/// `base`'s clocks as the emitter went through them with this view (without its switches), and what comes of its calls ([`Timeline::given`]).
	pub(super) fn watched<'a>(&'a self, base: &'a Timeline, grid: &'a [f32], start: f32) -> (Timeline, impl Fn(Burst) -> Option<Burst> + use<'a>) {
		let (view, folded) = (self.turns(), self.folded.as_ref());
		let clocks = Timeline::watched_clocks(base, &view, folded, start);
		(clocks, move |burst| Timeline::given(burst, base, &view, grid, folded))
	}

	/// Whether its emitter is out of the view in the last frame of the `grid`.
	pub(super) fn away(&self, grid: &[f32]) -> bool {
		self.frames == grid.len() && self.view.last().is_some_and(|&(_, seen, _)| seen == 0.0)
	}

	/// The last moment by `t` that its emitter's clock is known at, whatever comes late for after `t`: out of the view it goes by the TimeScale it
	/// comes back with, that of the first frame it is seen in again, so until `t` is there it isn't known.
	pub(super) fn known_to(&self, grid: &[f32], t: f32) -> f32 {
		let last = self.frames.checked_sub(1).and_then(|last| grid.get(last)).copied().unwrap_or(f32::NEG_INFINITY).min(t);
		self.view[..self.view.partition_point(|&(from, ..)| from < last)].last().map_or(last, |&(from, seen, _)| if seen == 0.0 { from } else { last })
	}

	/// Whether what is seen of its emitter is worked out through all the grid's `frames`, for its timeline's `version`.
	fn stands(&self, version: u64, frames: usize) -> bool {
		self.frames == frames && self.masked.as_ref().is_some_and(|masked| masked.version == version && masked.turns == self.view.len())
	}

	/// How many turns in and out of the view it holds that came before `cut`.
	fn turns_before(&self, cut: f32) -> usize {
		self.view.partition_point(|&(from, ..)| from < cut)
	}

	/// Goes on from `cut` ([`Timeline::fold_watched`]), with the last turn before it.
	fn fold(&mut self, base: &Timeline, cut: f32, read: &[f32]) {
		let gone = self.turns_before(cut).saturating_sub(1);
		if let Some(Masked { timeline, turns, .. }) = &mut self.masked {
			if Arc::get_mut(timeline).is_none() {
				super::visited(timeline.lens().iter().sum::<usize>() + timeline.time_curve.knots.len() + timeline.spawn_curve.knots.len());
			}
			self.folded = Some(Arc::make_mut(timeline).fold_watched(base, cut, read));
			self.view.drain(..gone);
			*turns -= gone;
		}
	}

	pub(super) fn new() -> Self {
		ViewScan {
			take: 0, key: Vec::new(), sent_by: Vec::new(), cached_way: None, dynamic: None, frames: 0, viewer: 0, last_viewer: usize::MAX, last_seen: 0.0, view: Vec::new(), masked: None,
			folded: None, behind: true,
		}
	}

	/// Goes back to the first `frames` of the `grid`, or none of the frames after them scanned.
	fn go_back(&mut self, frames: usize, grid: &[f32], viewer: &[super::ViewerKey]) {
		self.frames = self.frames.min(frames);
		self.view.truncate(self.view.partition_point(|&(_, _, start)| start < self.frames));
		self.viewer = self.frames.checked_sub(1).map_or(0, |last| viewer.partition_point(|key| key.at <= grid[last] + 1e-4).saturating_sub(1));
		self.last_viewer = usize::MAX;
	}

	/// Taken up by a resolution made anew on the same `grid`: of what it saw the first `frames` stand.
	fn taken_up(&mut self, frames: usize, grid: &[f32], viewer: &[super::ViewerKey]) {
		self.behind |= frames < self.frames;
		self.go_back(frames, grid, viewer);
		self.key.clear();
		(self.take, self.cached_way, self.dynamic, self.masked) = (0, None, None, None);
	}

	/// Goes on through the frames since its emitter was drawn: it isn't ([`super::Held`]), so nothing was seen of it.
	fn pass_over(&mut self, grid: &[f32], viewer: &[super::ViewerKey], base: &Timeline, (version, swept): (u64, f32), start: f32) {
		if self.frames < grid.len() {
			if self.view.last().is_none_or(|&(_, seen, _)| seen != 0.0) {
				self.view.push((self.frames.checked_sub(1).map_or(f32::NEG_INFINITY, |last| grid[last]), 0.0, self.frames));
			}
			self.frames = grid.len();
			self.go_back(grid.len(), grid, viewer);
			self.dynamic = None;
		}
		self.behind = false;
		if !self.stands(version, grid.len()) {
			let mut old = self.masked.take();
			let timeline = Arc::new(self.seen(base, grid, start, old.as_mut().map(|old| (&mut old.timeline, old.swept))));
			self.masked = Some(Masked { timeline, version, turns: self.view.len(), swept });
		}
	}

	/// Its mask through all the frames of the grid, for an emitter that isn't drawn ([`ViewScan::pass_over`]).
	pub(super) fn passed_over(&mut self, r: &Resolved<'_>, live: &Extra, base: &Timeline, version: u64) -> Option<Arc<Timeline>> {
		self.pass_over(&r.grid, &r.playback.viewer, base, (version, live.swept), -r.playback.prewarm);
		self.mask()
	}

	/// `base` as the emitter went through it with this view. What came of the calls before a moment is taken over from the one made before this
	/// (`old`: that one, and what was swept as it was made). Of that one the clocks stay.
	fn seen(&self, base: &Timeline, grid: &[f32], start: f32, old: Option<(&mut Arc<Timeline>, f32)>) -> Timeline {
		let calls = old.map(|(old, swept)| Timeline::calls_before(old, swept)).unwrap_or_default();
		Timeline::watched_on(calls, base, &self.turns(), grid, self.folded.as_ref(), start)
	}

	/// Scans the view on through the frames not scanned yet, from where a track's new keys may have moved the emitter or a set came late for,
	/// or from the first frame not swept where it was worked out for another `key` ([`view_key`]; None: the caller knows it and what the
	/// emitter is set to are the same), and returns a borrowed reference to the masked timeline (`base`'s at `version`, masked again only when
	/// either changed) with zero `Arc` refcount churn. The flag says whether a
	/// previously stepped interval needs its births and clocks rebuilt.
	#[allow(clippy::too_many_arguments)]
	pub(super) fn advance<'a, 'b>(
		&'a mut self,
		r: &Resolved<'_>,
		live: &Extra,
		document: &Document,
		base: impl FnOnce() -> &'b Timeline,
		emitter: &crate::scene::particles::ParticleEmitter,
		mount: super::EmitterFrames<'_>,
		size_channel: Option<&Channel>,
		key: Option<Vec<u32>>,
		version: u64,
	) -> (&'a Arc<Timeline>, bool) {
		let anchor = mount.anchor;
		let viewer = &r.playback.viewer;
		let prepared_viewer = &live.prepared_viewer;
		let referent = emitter.referent.unwrap_or(Ref::none());
		let scan = self;
		// from where its frames are to be scanned again, none of them swept
		let stand = r.grid.partition_point(|&frame| frame < live.swept).min(scan.frames);
		let mut from = scan.frames;
		// A key appended at the last drawn timestamp replaces the camera for
		// that frame, including the interval that led to it.
		if from > 0 && let Some(next) = viewer.get(scan.viewer + 1)
			&& next.at <= r.grid[from - 1] + 1e-4
		{
			from = r.grid[..from].partition_point(|&frame| frame + 1e-4 < next.at);
		}
		// Only the latest take carries its correction times. After an absence
		// the view may have missed an earlier change, even at the same pose.
		if live.take.saturating_sub(scan.take) > 1 {
			from = 0;
			scan.dynamic = None;
		}
		scan.take = live.take;
		if key.is_some() || live.new_channels {
			scan.sent_by = r.sent_by(document, referent);
			scan.cached_way = None;
		}
		if !live.late_sets.is_empty() {
			let size = size_channel.and_then(|channel| r.channel_by_key.get(&(channel.referent, channel.property)));
			for index in scan.sent_by.iter().chain(size) {
				if let Some(&at) = live.late_sets.get(index) {
					from = from.min(r.grid.partition_point(|&frame| frame + 1e-6 < at));
				}
			}
		}
		let still = mount.source.is_none() && matches!(anchor, TrailAnchor::Static { .. }) && size_channel.is_none() && scan.sent_by.is_empty();
		let (way, box_still) = scan.cached_way.get_or_insert_with(|| (emitter.way(), None));
		let mut ways = r.ways(document, emitter, &scan.sent_by, *way, r.time);
		if let TrailAnchor::Static { cframe } = anchor
			&& still
			&& box_still.is_none()
		{
			*box_still = Some(ways.bounds(r, mount, None, r.time, cframe));
			scan.last_viewer = usize::MAX;
		}
		let box_still = box_still.filter(|_| still);
		if mount.source.is_none() && let TrailAnchor::Dynamic { track, inv, cframe } = *anchor
			&& r.fast
		{
			let cur_local = inv * cframe;
			let cur_cf_scale = mat3a_frob(inv.matrix3) * Vec3::from(cframe.translation).length() + Vec3::from(inv.translation).length();
			let effective_from = match live.track_from.get(&track) {
				Some(&moved) => from.min(r.grid.partition_point(|&frame| frame <= moved)),
				None => from,
			};
			let mut reused = false;
			if let Some(dyn_state) = scan.dynamic.as_mut()
				&& dyn_state.track == track
			{
				dyn_state.border_frames.drain(..dyn_state.border_frames.partition_point(|&(j, ..)| j < stand));
				let local_diff = Vec3::from(cur_local.translation - dyn_state.ref_local.translation).length();
				let turn_diff = mat3a_frob(cur_local.matrix3 - dyn_state.ref_local.matrix3);
				let fp_slack = 5e-6 * (1.0 + dyn_state.max_p_mat_norm * (cur_cf_scale + dyn_state.max_cf_scale + dyn_state.max_reach) + dyn_state.max_p_trans_norm);
				let turned = 4.0 * dyn_state.max_reach * (turn_diff + dyn_state.max_turn);
				let delta_bound = dyn_state.max_p_mat_norm * (local_diff + dyn_state.max_local_drift + turned) + fp_slack;
				if delta_bound.is_finite() && delta_bound < DYNAMIC_BORDER_BAND {
					let mut all_borders_hold = true;
					for &(j, v_idx, was_seen) in &dyn_state.border_frames {
						if j >= effective_from {
							continue;
						}
						let frame = r.grid[j];
						let bounds = ways.bounds(r, mount, size_channel, frame, &((r.tracks[track].pose(frame) * inv) * cframe));
						if prepared_viewer[v_idx].sees(bounds) != was_seen {
							all_borders_hold = false;
							break;
						}
					}
					if all_borders_hold {
						from = effective_from;
						if from < scan.frames {
							dyn_state.border_frames.retain(|&(j, _, _)| j < from);
						}
						if from < r.grid.len() {
							dyn_state.max_local_drift = dyn_state.max_local_drift.max(local_diff);
							dyn_state.max_turn = dyn_state.max_turn.max(turn_diff);
							dyn_state.max_cf_scale = dyn_state.max_cf_scale.max(cur_cf_scale);
						}
						reused = true;
					}
				}
			}
			if !reused {
				from = 0;
				scan.dynamic = Some(DynamicViewState {
					track,
					ref_local: cur_local,
					max_local_drift: 0.0,
					max_turn: 0.0,
					max_reach: 0.0,
					max_cf_scale: cur_cf_scale,
					max_p_mat_norm: 0.0,
					max_p_trans_norm: 0.0,
					border_frames: Vec::new(),
				});
			}
		} else {
			scan.dynamic = None;
			if key.as_ref().is_some_and(|key| *key != scan.key) {
				from = 0;
			} else if mount.source.is_some() {
				let changed = mount.changed_from(r, live);
				// Appending a key can change interpolation after the old key. A
				// write can also change the frame at the write itself.
				from = from.min(r.grid.partition_point(|&frame| frame <= changed && frame + 1e-6 < live.written_from));
			} else if let TrailAnchor::Tracked { track: index, .. } | TrailAnchor::Dynamic { track: index, .. } = *anchor
				&& let Some(&moved) = live.track_from.get(&index)
			{
				from = from.min(r.grid.partition_point(|&frame| frame <= moved));
			}
		}
		let from = from.max(stand);
		let mut previous = None;
		if from < scan.frames {
			previous = scan.masked.take().map(|masked| (masked, r.grid[scan.frames - 1]));
			scan.go_back(from, &r.grid, viewer);
		}
		if let Some(key) = key {
			scan.key = key;
		}
		let held = r.held(document, referent);
		let mut track_cursor = if scan.frames < r.grid.len() {
			match *anchor {
				TrailAnchor::Tracked { track, .. } | TrailAnchor::Dynamic { track, .. } => {
					let first_frame = r.grid[scan.frames];
					r.tracks[track].keys.partition_point(|k| k.0 < first_frame)
				}
				TrailAnchor::Static { .. } => 0,
			}
		} else {
			0
		};
		let (view_before, scanned) = (scan.view.len(), scan.frames);
		super::visited(r.grid.len() - scan.frames);
		for index in scan.frames..r.grid.len() {
			let frame = r.grid[index];
			while scan.viewer + 1 < viewer.len() && viewer[scan.viewer + 1].at <= frame + 1e-4 {
				scan.viewer += 1;
			}
			let seen = if !held.at(r, frame) {
				0.0
			} else if let Some(bounds) = box_still {
				if scan.viewer != scan.last_viewer {
					scan.last_viewer = scan.viewer;
					scan.last_seen = if prepared_viewer[scan.viewer].sees(bounds) { 1.0 } else { 0.0 };
				}
				scan.last_seen
			} else if let TrailAnchor::Dynamic { track, inv, cframe } = *anchor
				&& let Some(dyn_state) = scan.dynamic.as_mut()
			{
				let p = r.tracks[track].pose_cursor(frame, &mut track_cursor);
				dyn_state.max_p_mat_norm = dyn_state.max_p_mat_norm.max(mat3a_frob(p.matrix3));
				dyn_state.max_p_trans_norm = dyn_state.max_p_trans_norm.max(Vec3::from(p.translation).length());
				let at = (p * inv) * cframe;
				let (way, size) = ways.placed(r, mount, size_channel, frame, &at);
				dyn_state.max_reach = dyn_state.max_reach.max(way.reach(size));
				let bounds = way.bounds(&at, size);
				let depth = prepared_viewer[scan.viewer].depth_in(bounds);
				let visible = depth > 0.0;
				if depth.abs() <= DYNAMIC_BORDER_BAND {
					dyn_state.border_frames.push((index, scan.viewer, visible));
				}
				if visible { 1.0 } else { 0.0 }
			} else {
				let at = match anchor {
					_ if mount.source.is_some() => mount.sample(r, frame),
					TrailAnchor::Static { cframe } => *cframe,
					moving => moving.sample_cursor(&r.tracks, frame, &mut track_cursor),
				};
				let bounds = ways.bounds(r, mount, size_channel, frame, &at);
				if prepared_viewer[scan.viewer].sees(bounds) { 1.0 } else { 0.0 }
			};
			let from = if index == 0 { f32::NEG_INFINITY } else { r.grid[index - 1] };
			if scan.view.last().is_none_or(|&(_, last, _)| last != seen) {
				scan.view.push((from, seen, index));
			}
		}
		(scan.frames, scan.behind) = (r.grid.len(), false);
		if let Some(masked) = &scan.masked
			&& masked.version == version
			&& masked.turns == scan.view.len()
			&& view_before == scan.view.len()
		{
			return (&scan.masked.as_ref().expect("checked above").timeline, false);
		}
		let base = base();
		// the view went on: its new turns taken onto the timeline masked last, where nothing else of it changes by them
		let start = -r.playback.prewarm;
		if r.fast
			&& let Some(masked) = &mut scan.masked
			&& masked.version == version
			&& masked.turns > 0
		{
			let turns: Vec<(f32, f32)> = scan.view[masked.turns..].iter().map(|&(from, seen, _)| (from, seen)).collect();
			if masked.timeline.watch_extends(base, &turns, start) {
				Arc::make_mut(&mut masked.timeline).seen.extend(turns);
				masked.turns = scan.view.len();
				return (&scan.masked.as_ref().expect("checked above").timeline, false);
			}
		}
		let went_on = previous.is_none();
		let mut old = previous.or_else(|| Some((scan.masked.take()?, scanned.checked_sub(1).map_or(f32::NEG_INFINITY, |last| r.grid[last]))));
		let timeline = Arc::new(scan.seen(base, &r.grid, start, old.as_mut().map(|(old, _)| (&mut old.timeline, old.swept))));
		// (the TimeScale it came back with counts for all the time it was out: clocks already stepped through)
		let stepped = old.filter(|(old, _)| !went_on || scanned > 0 && old.version == version);
		let revised = stepped.is_some_and(|(old, end)| !old.timeline.same_clocks_before(&timeline, end));
		scan.masked = Some(Masked { timeline, version, turns: scan.view.len(), swept: live.swept });
		(&scan.masked.as_ref().expect("populated above").timeline, revised)
	}
}

