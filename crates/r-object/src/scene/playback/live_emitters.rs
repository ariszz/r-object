//! A live scene's emitters, beams and trails from frame to frame ([`Resolved::live_particles`], [`Resolved::live_beams`],
//! [`Resolved::live_trails`]). A beam's scroll goes on through the new frames where its switches, TextureSpeed and
//! attachments stand still from before them on ([`BeamSlot`]); a trail's scan goes on from its slot, its attachments' anchors kept while
//! nothing they are worked out from changed ([`TrailSlot`]).
//!
//! An emitter: Each keeps the births it drew and what
//! its history was worked out from ([`Worked`]); where nothing of that changed but the frames, it goes on from there:
//! the Rate births its scan let go of leave, the new frames' births come, the ages move on. Anything else (its timeline, its place,
//! its properties, a Clear, a scan that filled) works its history out again ([`Resolved::emitter_history`]). Either way
//! what it draws is what working its history out at the moment gives, bit for bit (`R_OBJECT_LIVE_CHECK`;
//! `live_history_matches_anew_across_moving_emitters_bursts_and_long_sessions`).
//!
//! It goes on only where its history is worked out the same way each frame: a frame that stands still
//! ([`TrailAnchor::Static`]) or rides a moving track ([`TrailAnchor::Dynamic`]: its births' places are worked out again
//! each frame, [`super::history_fast`]), a clock that never runs back, Rate's scan going on with room in its ring, no
//! mount and no physics holding its particles back.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use glam::{Affine3A, Vec3};
use rbx_dom_weak::types::Ref;

use super::flown::{self, Flown};
use super::{LONGEST_LIFE, BeamScan, TrailScan, Birth, Births, ChannelState, Document, EmitterPlace, Longest, RateScan, Resolved, Timeline, TrailAnchor, affine_bits_eq, live, system_key};
use crate::scene::beams::Beam;
use crate::scene::trails::Trail;
use crate::scene::particles::{Flights, ParticleEmitter};

/// How much earlier than a live birth's frame its emitter's history reads its track and properties ([`live::Needs`]):
/// the velocity's poses half a 60 Hz frame either side.
pub(super) const NEED_MARGIN: f32 = 1.0 / 120.0;

/// A live scene's emitters, in the drawn scene's order ([`Resolved::live_particles`]).
#[derive(Default)]
pub(super) struct LiveEmitters {
	slots: Vec<Slot>,
	/// Each emitter's slot, found when one is asked for ([`LiveEmitters::slot`]) and again once the slots changed
	slot_of: std::cell::OnceCell<HashMap<(Ref, u64), usize>>,
	beams: Vec<BeamSlot>,
	trails: Vec<TrailSlot>,
}

/// One trail's: its scan through the frames so far, and its attachments' anchors.
struct TrailSlot {
	referent: Ref,
	scan: Option<TrailScan>,
}

/// An anchor kept from the frame before for an attachment now at `cframe`: one on a track while nothing its place on the
/// track is worked out from changed ([`live::Extra::places`]), a still one while it stands where it stood.
fn end_holds(end: &super::TrailEnd, cframe: &glam::Affine3A) -> bool {
	match end {
		super::TrailEnd::Anchored(TrailAnchor::Tracked { .. }) => true,
		super::TrailEnd::Anchored(TrailAnchor::Static { cframe: was }) => affine_bits_eq(was, cframe),
		super::TrailEnd::Anchored(TrailAnchor::Dynamic { .. }) | super::TrailEnd::Written => false,
	}
}

/// One beam's: its scan through the frames so far, and what its scroll stands on from some moment on ([`Steady`]).
struct BeamSlot {
	referent: Ref,
	scan: Option<BeamScan>,
	steady: Option<Steady>,
}

/// A beam's switch, TextureSpeed and attachments from some moment on (each from its last change, `enabled_from`, `speed_from` and `anew`, as
/// [`Timeline::enabled_at`] and [`super::Channel::at_f32`] read them there), for its TextureSpeed property and its speed
/// channel then.
#[derive(Clone, Copy)]
struct Steady {
	enabled_from: f32,
	enabled: bool,
	speed_from: f32,
	speed: f32,
	/// The last clear or attachment set: its scroll can start again there
	anew: f32,
	texture_speed: f32,
	speed_index: Option<usize>,
}

/// One emitter's: what tells it apart from the others, the births it drew last and what they were worked out from.
struct Slot {
	referent: Option<Ref>,
	system: u64,
	births: Births,
	kept: Kept,
}

/// What a kept emitter's history goes on from: its Rate's scan, its view and what it worked out last.
#[derive(Default)]
pub(super) struct Kept {
	pub(super) rate: Option<RateScan>,
	/// That scan was let go of last for what came late ([`LiveEmitters::revise_rates`])
	pub(super) revised: bool,
	pub(super) view: Option<live::ViewScan>,
	pub(super) worked: Option<Worked>,
	/// What its flights go on from ([`Resolved::flights`])
	pub(super) flown: Flown,
}

/// The properties a ParticleEmitter's particles keep as they were at their birth.
pub(super) const BORN_WITH: [&str; 11] = ["Lifetime", "Speed", "Rotation", "RotSpeed", "SpreadAngle", "EmissionDirection", "Shape", "ShapeInOut", "ShapeStyle", "ShapePartial", "VelocityInheritance"];

/// Whether an emitter's particles keep `property` as it was at their birth: one of [`BORN_WITH`], or a Smoke's Size.
pub(super) fn born_with(property: &str) -> bool {
	property == "Size" || BORN_WITH.contains(&property)
}

/// What stays of an emitter that isn't drawn, or whose resolution is made anew.
#[derive(Default)]
pub(super) struct Drawn {
	/// The frame of the latest of the births it was drawn with, and of its Rate's that there was no room for yet
	pub(super) newest: f32,
	/// The frames they were emitted in
	pub(super) frames: Vec<f32>,
	/// [`Kept::flown`]
	pub(super) flown: Flown,
}

/// Which Emits of an emitter gave particles: none does once there is no room for more ([`super::BurstsOut`]). It goes on from the last one counted:
/// nothing comes late for a moment before that, and those older than any particle can get by then are let go of.
#[derive(Default)]
pub(super) struct Called {
	/// The last Clear, and how many came before: another one of its frame can take Emits counted already
	cleared: (f32, usize),
	/// How many of the Emits since then are counted
	counted: usize,
	out: super::BurstsOut,
}

impl Called {
	/// Goes on to `until`: the frames of the Emits of a ParticleEmitter's `timeline` that particles were made of, but for some of those older than any
	/// can get. `given`: what came of each ([`Timeline::given`]), by the `clock`. `cleared`: the last Clear by then.
	fn count(&mut self, timeline: &Timeline, given: impl Fn(super::Burst) -> Option<super::Burst>, clock: impl Fn(f32) -> f32, cleared: f32, until: f32) -> impl Iterator<Item = f32> {
		let cleared = (cleared, timeline.clears.partition_point(|&at| at <= cleared));
		let calls = &timeline.emits[timeline.emits.partition_point(|burst| burst.at < cleared.0)..];
		if self.cleared != cleared || self.counted > calls.len() {
			*self = Self { cleared, ..Default::default() };
		}
		for burst in calls[self.counted..].iter().map_while(|&burst| given(burst).filter(|burst| burst.at <= until + 1e-6)) {
			super::visited(1);
			self.out.make(&burst, clock(burst.at), None);
			self.counted += 1;
		}
		self.out.expire(clock(until));
		self.out.made.iter().map(|&(at, ..)| at)
	}

	/// Goes on where a rebuild leaves out the `emits` of its last Clear's frame that came before it, and all but that one of `clears` Clears: `clear`.
	pub(super) fn taken_up(&mut self, clear: f32, emits: usize, clears: usize) {
		if self.cleared.0 == clear {
			self.counted = self.counted.saturating_sub(emits);
		}
		self.cleared.1 = self.cleared.1.saturating_sub(clears - 1);
	}

	/// How many of the Emits it holds (tests).
	pub(super) fn held(&self) -> usize {
		self.out.made.len()
	}
}

/// What an emitter's history was worked out from, and how its births stand.
pub(super) struct Worked {
	/// The emitter's properties the history reads ([`signature`])
	pub(super) props: Signature,
	pub(super) parent: Ref,
	/// Its place is its own frame, not its parent's ([`EmitterPlace::fixed`])
	pub(super) fixed: bool,
	pub(super) track: Option<usize>,
	pub(super) anchor: TrailAnchor,
	pub(super) historical: bool,
	/// The instances its place is worked out from: its parent and those up to its moving target ([`place_chain`])
	pub(super) chain: Vec<Ref>,
	pub(super) size_index: Option<usize>,
	/// The version of its timeline ([`live::Extra::version`])
	pub(super) version: u64,
	/// Its last Clear
	pub(super) cleared: f32,
	pub(super) longest: Longest,
	/// Its births' velocities are those their parts were said to have ([`Resolved::tell_velocities`])
	pub(super) told: bool,
	/// It can go on from here (module docs)
	pub(super) incremental: bool,
	/// How many of its births are bursts' (in front of Rate's)
	pub(super) bursts: usize,
	/// How many more its bursts made that are as old as any particle gets, and not among its births any more
	pub(super) gone: usize,
	/// What its next burst has room for ([`super::BurstsOut`])
	pub(super) bursts_out: super::BurstsOut,
	/// The first of its timeline's emits not drawn yet
	pub(super) burst_next: usize,
	/// Each birth's frame
	pub(super) frames: VecDeque<f32>,
	/// Cached track poses `[pose(f), pose(f + 1/120), pose(f - 1/120)]` parallel to `frames` for `TrailAnchor::Dynamic`.
	pub(super) poses: VecDeque<[Affine3A; 3]>,
	/// The burst particles before each burst
	pub(super) bursts_before: Vec<u64>,
	/// The Rate spawns so far
	pub(super) stream: u64,
}

/// What an emitter's history reads of its properties, bit for bit ([`signature`]).
pub(super) type Signature = [u32; 28];

/// Rates' scans by emitter
type Scans = Vec<((Ref, u64), RateScan)>;

/// An emitter's properties its history reads: its particles' way, its size and shape (its view), its lifetimes, Rate,
/// a legacy system's emit count, whether its particles are locked to its part and whether it has a mount.
pub(super) fn signature(emitter: &ParticleEmitter) -> Signature {
	let mut signature = [0; 28];
	signature[..13].copy_from_slice(&emitter.way().bits());
	signature[13..].copy_from_slice(&[
		emitter.size.x.to_bits(),
		emitter.size.y.to_bits(),
		emitter.size.z.to_bits(),
		emitter.shape_partial.to_bits(),
		emitter.lifetime.0.to_bits(),
		emitter.lifetime.1.to_bits(),
		emitter.rate.to_bits(),
		u32::from(emitter.attachment),
		emitter.shape,
		emitter.emission_direction,
		emitter.shape_style,
		u32::from(emitter.locked_to_part),
		emitter.emit_count.unwrap_or(u32::MAX),
		u32::from(emitter.emit_count.is_some()),
		u32::from(emitter.mount.is_some()),
	]);
	signature
}

/// The instances an emitter's place is worked out from ([`Worked::chain`]): its parent, and on up to its moving target
/// (the attachments and parts between, whose frames and channels make its place on the track).
pub(super) fn place_chain(document: &Document, parent: Ref, track: Option<Ref>) -> Vec<Ref> {
	let mut chain = vec![parent];
	if let Some(track) = track {
		let mut at = parent;
		while at != track && chain.len() < 32 {
			match document.dom.get_by_ref(at) {
				Some(instance) if instance.parent().is_some() => {
					at = instance.parent();
					chain.push(at);
				}
				_ => break,
			}
		}
	}
	chain
}

impl Slot {
	fn new(emitter: &ParticleEmitter) -> Self {
		Self { referent: emitter.referent, system: system_key(emitter), births: Births::default(), kept: Kept::default() }
	}

	/// What stays of it, if it has any births. (Out of the view it can have flights of some that it isn't drawn with.)
	fn drawn(&mut self) -> Option<Drawn> {
		let folded = self.kept.flown.folded.keys().map(|&at| f32::from_bits(at)).reduce(f32::max);
		// (the last of its Rate's that there is no room for yet lives longest)
		let undrawn = self.kept.rate.as_ref().filter(|_| !self.births.is_empty()).and_then(|rate| rate.undrawn(&self.births).next()).map(|birth| birth.frame);
		let newest = self.births.iter().map(|birth| birth.at).chain(folded).chain(undrawn).reduce(f32::max)?;
		let mut frames: Vec<f32> = self.births.iter().map(|birth| birth.at).collect();
		frames.dedup();
		let flown = Flown { runs: Vec::new(), ..std::mem::take(&mut self.kept.flown) };
		Some(Drawn { newest, frames, flown })
	}

	/// Whether it is out of a viewer's view in the last frame of the `grid`.
	fn away(&self, grid: &[f32]) -> bool {
		self.kept.view.as_ref().is_some_and(|view| view.away(grid))
	}

	fn is(&self, emitter: &ParticleEmitter) -> bool {
		self.referent == emitter.referent
			&& (emitter.births.as_ref().is_some_and(|births| Arc::ptr_eq(births, &self.births)) || self.system == system_key(emitter))
	}
}

impl LiveEmitters {
	/// Lines its slots up with the drawn scene's emitters: each emitter takes the slot it had, by its referent and which
	/// of the instance's systems it is ([`system_key`]), or a new one. One that left the scene (its part
	/// parented out of the world) leaves its Rate and view scans where a resolution keeps them, to go on from when it
	/// comes back, as a resolution's emitter does ([`Resolved::emitter_history`]), not from the start.
	fn align(&mut self, particles: &[ParticleEmitter], r: &Resolved<'_>, live: &live::Extra) {
		if self.slots.len() == particles.len() && self.slots.iter().zip(particles).all(|(slot, emitter)| slot.is(emitter)) {
			return;
		}
		self.slot_of.take();
		let mut old: HashMap<(Option<Ref>, u64), Slot> = self.slots.drain(..).map(|slot| ((slot.referent, slot.system), slot)).collect();
		self.slots = particles.iter().map(|emitter| old.remove(&(emitter.referent, system_key(emitter))).unwrap_or_else(|| {
			let mut slot = Slot::new(emitter);
			if let Some(drawn) = emitter.referent.and_then(|referent| live.births.lock().remove(&(referent, slot.system))) {
				slot.kept.flown = drawn.flown;
			}
			slot
		})).collect();
		for ((referent, system), mut slot) in old {
			let Some(referent) = referent else { continue };
			let key = (referent, system);
			if let Some(mut drawn) = slot.drawn() {
				// (its Rate's scan let go of as it leaves: which births there was no room for is known once that is worked out anew, and
				// none is later than now)
				if slot.kept.revised && slot.kept.rate.is_none() {
					let (timeline, start) = (r.timelines.get(&referent), -r.playback.prewarm);
					drawn.newest = drawn.newest.max(r.time);
					// (nor does its Rate still give all it was drawn with: [`Resolved::sweep_needs`] goes by that scan too, where its clock can be read)
					if timeline.is_some_and(|timeline| timeline.time_curve.valid_for(start) && timeline.time_curve.monotonic) {
						drawn.frames = slot.births.iter().filter(|birth| birth.stream >= Birth::BURST_STREAM).map(|birth| birth.at).collect();
						drawn.frames.dedup();
					}
				}
				live.births.lock().insert(key, drawn);
			}
			if let Some(mut rate) = slot.kept.rate {
				// A fresh resolution takes up the Rate scan without the parked view.
				rate.mask = slot.kept.view.as_ref().and_then(live::ViewScan::mask);
				r.scans.lock().insert(key, rate);
			}
			if let Some(view) = slot.kept.view {
				live.views.lock().insert(key, view);
			}
		}
	}

	/// Drop revised scans before alignment can park one or the steady path can consume one.
	/// A scene that let go of its past (`forgot`) keeps a trail's, which goes back to the frame that something came late for.
	pub(super) fn revise(&mut self, revised: &HashMap<Ref, super::Late>, forgot: bool) {
		for slot in &mut self.trails {
			slot.scan.take_if(|scan| !scan.revise(revised.get(&slot.referent), forgot));
		}
		for slot in &mut self.beams {
			if let Some(&[lifetime, at]) = revised.get(&slot.referent)
				&& slot.scan.is_some_and(|scan| lifetime.min(at) <= scan.time + 1e-6)
			{
				slot.scan = None;
				slot.steady = None;
			}
		}
	}

	/// Drops the scans that counted what came late: `late`, the earliest Rate, switch, call or parenting of each emitter.
	pub(super) fn revise_rates(&mut self, late: &HashMap<Ref, f32>) {
		for slot in &mut self.slots {
			if let Some(&at) = slot.referent.and_then(|referent| late.get(&referent))
				&& slot.kept.rate.as_ref().is_some_and(|scan| scan.counted(at))
			{
				slot.kept.rate = None;
				slot.kept.revised = true;
			}
		}
	}

	/// What is kept of an emitter's flights. None: it isn't drawn.
	pub(super) fn flown(&self, emitter: (Ref, u64)) -> Option<&Flown> {
		Some(&self.slots[self.slot(emitter)?].kept.flown)
	}

	/// Whether an emitter is drawn, and not known to be out of a viewer's view.
	fn in_view(&self, emitter: (Ref, u64), grid: &[f32]) -> bool {
		self.slot(emitter).is_some_and(|slot| !self.slots[slot].away(grid))
	}

	/// The view of an emitter, by its instance and which of its systems it is ([`system_key`]), if it has one. None: it isn't drawn.
	pub(super) fn view(&mut self, emitter: (Ref, u64)) -> Option<Option<&mut live::ViewScan>> {
		let slot = self.slot(emitter)?;
		Some(self.slots[slot].kept.view.as_mut())
	}

	pub(super) fn views(&self) -> impl Iterator<Item = (Ref, &live::ViewScan)> {
		self.slots.iter().filter_map(|slot| Some((slot.referent?, slot.kept.view.as_ref()?)))
	}

	/// Their views, for a resolution made anew: each Rate's scan takes along what it had seen.
	pub(super) fn take_views(&mut self) -> Vec<((Ref, u64), live::ViewScan)> {
		self.slots.iter_mut().filter_map(|slot| {
			let (referent, view) = (slot.referent?, slot.kept.view.take()?);
			if let Some(rate) = &mut slot.kept.rate {
				rate.mask = view.mask();
			}
			Some(((referent, slot.system), view))
		}).collect()
	}

	fn slot(&self, emitter: (Ref, u64)) -> Option<usize> {
		let slot_of = self.slot_of.get_or_init(|| {
			let mut slot_of = HashMap::with_capacity(self.slots.len());
			for (index, slot) in self.slots.iter().enumerate() {
				if let Some(referent) = slot.referent {
					slot_of.entry((referent, slot.system)).or_insert(index);
				}
			}
			slot_of
		});
		slot_of.get(&emitter).copied()
	}

	/// Its emitters' Rate scans and births and its trails' scans, for a resolution made anew ([`super::Scans`]).
	pub(super) fn into_scans(self, scans: &mut HashMap<(Ref, u64), RateScan>, births: &mut HashMap<(Ref, u64), Drawn>, trails: &mut HashMap<Ref, TrailScan>) {
		for mut slot in self.slots {
			if let Some(referent) = slot.referent
				&& let Some(drawn) = slot.drawn()
			{
				births.insert((referent, slot.system), drawn);
			}
			if let (Some(referent), Some(mut rate)) = (slot.referent, slot.kept.rate) {
				if let Some(view) = &slot.kept.view {
					rate.mask = view.mask();
				}
				scans.insert((referent, slot.system), rate);
			}
		}
		for slot in self.trails {
			if let Some(scan) = slot.scan {
				trails.insert(slot.referent, scan);
			}
		}
	}

	/// Lines its trails' slots up with the drawn scene's trails, by referent (one that left leaves its scan where a
	/// resolution keeps it: [`LiveEmitters::align`]).
	fn align_trails(&mut self, trails: &[Trail], r: &Resolved<'_>) {
		if self.trails.len() == trails.len() && self.trails.iter().zip(trails).all(|(slot, trail)| slot.referent == trail.referent) {
			return;
		}
		let mut old: HashMap<Ref, TrailSlot> = self.trails.drain(..).map(|slot| (slot.referent, slot)).collect();
		self.trails = trails.iter().map(|trail| old.remove(&trail.referent).unwrap_or(TrailSlot { referent: trail.referent, scan: None })).collect();
		for (referent, slot) in old {
			if let Some(scan) = slot.scan {
				r.trails.lock().insert(referent, scan);
			}
		}
	}

	/// Lines its beams' slots up with the drawn scene's beams, by referent (one that left leaves its scan where a
	/// resolution keeps it: [`LiveEmitters::align`]).
	fn align_beams(&mut self, beams: &[Beam], r: &Resolved<'_>) {
		if self.beams.len() == beams.len() && self.beams.iter().zip(beams).all(|(slot, beam)| slot.referent == beam.referent) {
			return;
		}
		let mut old: HashMap<Ref, BeamSlot> = self.beams.drain(..).map(|slot| (slot.referent, slot)).collect();
		self.beams = beams.iter().map(|beam| old.remove(&beam.referent).unwrap_or(BeamSlot { referent: beam.referent, scan: None, steady: None })).collect();
		for (referent, slot) in old {
			if let Some(scan) = slot.scan {
				r.beams.lock().insert(referent, scan);
			}
		}
	}
}

impl Resolved<'_> {
	/// [`Resolved::apply_history_timed`]'s emitters for a live scene's resolution: each goes on from the frame before
	/// where it can (module docs), else its history is worked out again. The Rate substeps taken, and the emitters that
	/// went on.
	pub(super) fn live_particles(&self, live: &live::Extra, document: &Document, particles: &mut [ParticleEmitter]) -> (u64, u64) {
		let mut emitters = live.emitters.lock();
		emitters.align(particles, self, live);
		let (mut substeps, mut kept) = (0, 0);
		for (slot, emitter) in emitters.slots.iter_mut().zip(particles.iter_mut()) {
			// the emitter drawn last frame has the slot's births; one read anew (something of it changed) has none
			let read_anew = emitter.births.take().is_none_or(|births| !Arc::ptr_eq(&births, &slot.births));
			substeps += match self.go_on(live, document, slot, emitter, read_anew) {
				Some((taken, clocks, flights)) => {
					emitter.births = Some(slot.births.clone());
					emitter.clocks = clocks;
					emitter.flights = flights;
					emitter.born_with = self.born_with(document, emitter);
					kept += 1;
					taken
				}
				None => {
					slot.kept.worked = None;
					let taken = self.emitter_history(document, emitter, Some(&mut slot.kept));
					slot.births = emitter.births.clone().unwrap_or_default();
					emitter.born_with = self.born_with(document, emitter);
					taken
				}
			};
		}
		// how far back the live births read: their frames, and a velocity's half frame either side ([`live::Needs`])
		let mut needs = live::Needs::default();
		for (slot, emitter) in emitters.slots.iter().zip(particles.iter()) {
			if slot.births.is_empty() {
				continue;
			}
			// (births whose place is not known: every list keeps all)
			let Some(worked) = slot.kept.worked.as_ref() else {
				needs.all = Some(f32::NEG_INFINITY);
				continue;
			};
			// Both runs are in frame order: bursts first, then Rate births. A burst's births may still be there when they are
			// gone, and nothing draws them: only those still out read back. (Only where the clock never runs back and there is no
			// mount: `into_live_scans` keeps the calls of ParticleEmitters alone.)
			let gone = if worked.incremental {
				slot.births.iter().take(worked.bursts).take_while(|birth| emitter.lived(birth) > LONGEST_LIFE).count()
			} else {
				0
			};
			let burst = worked.frames.get(gone).filter(|_| gone < worked.bursts);
			let Some(made) = burst.into_iter().chain(worked.frames.get(worked.bursts)).copied().reduce(f32::min) else { continue };
			// At TimeScale 0, also the one its emitter comes back into the view with, a birth doesn't age. Of what placed one from longer ago than
			// the longest life, and of what it was emitted with, only what holds at its frame is read ([`Resolved::old_needs`]); the
			// emitter's Emits and Clears are read back to it.
			let earliest = made.max(self.time - LONGEST_LIFE);
			let oldest = earliest - NEED_MARGIN;
			if let Some(id) = emitter.referent {
				for (needs, at) in [(&mut needs.own, made), (&mut needs.born, earliest)] {
					let from = needs.entry(id).or_insert(at - NEED_MARGIN);
					*from = from.min(at - NEED_MARGIN);
				}
			}
			if let Some(track) = worked.track {
				let at = needs.tracks.entry(track).or_insert(oldest);
				*at = at.min(oldest);
			}
			// A local attachment depends on its supporting part even without Motion.
			// After a move, the former mount can still supply an earlier birth pose.
			// A velocity its part was said to have is read at each birth's frame, wherever the part stands.
			if (worked.historical || worked.told) && let Some(id) = emitter.referent {
				let mut models = std::collections::HashSet::new();
				let mut retain = |at: Ref| {
					if at.is_none() {
						return;
					}
					let first = needs.refs.entry(at).or_insert(oldest);
					*first = first.min(oldest);
					if let Some(track) = self.birth_track(at) {
						let first = needs.tracks.entry(track).or_insert(oldest);
						*first = first.min(oldest);
					}
				};
				let mut previous = None;
				// A mount parented once at creation has the same chain for all
				// retained births. Only later parent changes require another walk.
				let changes_after_birth = |at: Ref| self.parent_by_ref.get(&at)
					.and_then(|&index| self.parents[index].1.last())
					.is_some_and(|&(at, _)| at > earliest);
				let mut moved = changes_after_birth(id);
				// (nor only where they were born: the ends of what a changed Acceleration, Drag or LockedToPart cuts their way into)
				let cuts = slot.kept.flown.runs.iter().filter(|run| run.set > earliest + 1e-6).map(|run| run.from);
				for frame in worked.frames.iter().skip(gone).copied().chain(cuts).map(|frame| frame.max(earliest)) {
					if previous == Some(frame) {
						continue;
					}
					previous = Some(frame);
					for at in self.birth_chain(document, self.birth_mount(document, id, emitter.mount, frame), frame) {
						moved |= changes_after_birth(at);
						retain(at);
						let Some(instance) = document.dom.get_by_ref(at) else { continue };
						if !super::props::is_a(instance, "Model") || super::props::is_a(instance, "WorldRoot") || (moved && !models.insert(at)) {
							continue;
						}
						self.model_supports(document, at, oldest, &mut retain);
					}
					if !moved {
						break;
					}
				}
			}
			for &referent in worked.chain.iter().chain(emitter.referent.iter()).chain(std::iter::once(&worked.parent)) {
				let at = needs.refs.entry(referent).or_insert(oldest);
				*at = at.min(oldest);
			}
		}
		let mut parked = live.births.lock();
		// (one that left the world is cleared as it goes: none of its particles is there again when it is back)
		// (nor is any that got as old as a particle can. With a viewer that is known once it is back: its clock then goes by the TimeScale it
		// has there. Once a sweep has forgotten something all this goes by what is swept: a TimeScale or a parenting can come late for later)
		let (start, empty) = (-self.playback.prewarm, Timeline::default());
		let settled = self.frames[..self.swept(live)].last().copied().unwrap_or(self.time);
		parked.retain(|(id, _), drawn| {
			let timeline = self.timelines.get(id).unwrap_or(&empty);
			document.dom.get_by_ref(*id).is_some()
				&& timeline.last_clear(settled).is_none_or(|cleared| drawn.newest >= cleared)
				&& (!self.playback.viewer.is_empty() || timeline.particle_time(start, settled) - timeline.particle_time(start, drawn.newest) <= LONGEST_LIFE)
		});
		drop(parked);
		// (trails are drawn before: their scans are this frame's)
		for slot in &emitters.trails {
			if let Some(scan) = &slot.scan {
				self.trail_needs(document, slot.referent, scan, &mut needs);
			}
		}
		// one not drawn now, an attachment of it out of the world, goes on from its scan when it is back
		for (&trail, scan) in self.trails.lock().iter().filter(|(_, scan)| scan.time > self.time - crate::scene::trails::LONGEST_LIFE) {
			self.trail_needs(document, trail, scan, &mut needs);
		}
		*live.needs.lock() = needs;
		(substeps, kept)
	}

	/// How far back the emitters read, those too that aren't drawn now and will be again, back from a Folder, say: to the first frame a particle still
	/// out can be from. Its timeline and its Rate's scan tell of them, whatever was drawn: so a
	/// Clear counts, and a resolution made anew in between changes nothing. Out of a viewer's
	/// view an emitter's clock is known up to when it left, and by the TimeScale it comes back with all that were out then can still be.
	/// Of the past longer ago than the longest life
	/// only what holds at such a frame is read ([`Resolved::old_needs`]). `world`: whether each effect is in the world.
	///
	/// All of it goes by the last frame that is swept: a TimeScale or a parenting can come late for any after that, and bring back
	/// what is over by now. What was emitted since is from after the cut, and nothing of that is forgotten.
	///
	/// Returns whether any emitter has or had something to emit, and the Rates' scans through the last frame swept that it made.
	pub(super) fn sweep_needs(&self, live: &live::Extra, document: &Document, world: &HashMap<Ref, bool>, needs: &mut live::Needs) -> (bool, Scans) {
		let (mut any, mut taken) = (false, Vec::new());
		let (start, viewed, longest_ago) = (-self.playback.prewarm, !self.playback.viewer.is_empty(), self.time - LONGEST_LIFE);
		let (mut seen, mut taken_then) = (HashMap::new(), None);
		let mut retain = |needs: &mut live::Needs, id: Ref, oldest: f32| {
			let oldest = oldest - NEED_MARGIN;
			let from = needs.born.entry(id).or_insert(oldest);
			*from = from.min(oldest);
			self.carriers(document, vec![id], oldest, &mut seen, |at, track| needs.keep(at, track, oldest));
		};
		let (mut emitters, mut parked, scans, mut called) = (live.emitters.lock(), live.births.lock(), self.scans.lock(), live.called.lock());
		let mut views = live.views.lock();
		called.retain(|&id, _| document.dom.get_by_ref(id).is_some());
		let end = self.swept(live);
		// (one emitted in the first frame that isn't swept, also by an Emit that comes late, has the velocity its part had from before that one:
		// a track's keys can lie between the frames)
		if let Some(&next) = self.frames.get(end).filter(|_| !self.timelines.is_empty()) {
			needs.all = Some(needs.all.map_or(next - NEED_MARGIN, |all| all.min(next - NEED_MARGIN)));
		}
		let Some(&settled) = self.frames[..end].last() else { return (any, taken) };
		// (without the fast forms an emitter's scan is of this moment where it is drawn)
		let drawn_now = |emitters: &LiveEmitters, scans: &HashMap<(Ref, u64), RateScan>, key: (Ref, u64)| if self.fast { emitters.in_view(key, &self.grid) } else { scans.get(&key).is_some_and(|scan| scan.time == self.time) };
		for (&id, base) in &self.timelines {
			// (nor does one that was never in the world give anything: [`live::LiveState::parented`])
			if world.get(&id) == Some(&false) && !self.out_of_world.contains_key(&id) {
				continue;
			}
			let Some(instance) = document.dom.get_by_ref(id) else { continue };
			let cleared = base.last_clear(settled).unwrap_or(f32::NEG_INFINITY);
			for (system, rate, longest) in live::lasting_emitters(instance) {
				let key = (id, system);
				let rates = self.rate_channels.get(&id).map_or(super::Rates { channel: None, file: rate }, |&index| super::Rates::of(&self.channels[index]));
				if base.emits.is_empty() && !rates.any() && !parked.contains_key(&key) {
					continue;
				}
				let now = drawn_now(&emitters, &scans, key);
				let slot = if self.fast { emitters.slot(key) } else { None };
				let mut slot = slot.map(|slot| &mut emitters.slots[slot]);
				any = true;
				// its clock, and until when that is known: with a viewer up to when it was in the view last
				let view = slot.as_ref().map_or_else(|| views.get(&key), |slot| slot.kept.view.as_ref()).filter(|_| viewed);
				let (mut went, given) = view.map(|view| view.watched(base, &self.grid, start)).unzip();
				let timeline = went.as_ref().unwrap_or(base);
				let until = if viewed { view.map_or(f32::NEG_INFINITY, |view| view.known_to(&self.grid, settled)) } else { settled };
				let clock = |at: f32| timeline.particle_time(start, at);
				let longest = self.longest(id, (longest, longest));
				let aged = clock(until.max(start));
				let over = self.frames.partition_point(|&frame| aged - clock(frame) > longest.now);
				let from = self.frames.get(over).copied().unwrap_or(self.time).max(cleared) - 1e-6;
				// (its switches are read at the last frame of its scan and from the one before `from` on)
				let scan = slot.as_ref().map_or_else(|| scans.get(&key), |slot| slot.kept.rate.as_ref());
				if let Some(went) = went.as_mut().filter(|_| rates.any()) {
					let before = self.frames[..self.frames.partition_point(|&frame| frame < from)].last().copied().unwrap_or(start);
					went.enabled = base.switches_from(scan.and_then(|scan| scan.previous).map_or(before, |previous| previous.min(before)));
				}
				let timeline = went.as_ref().unwrap_or(base);
				let clock = |at: f32| timeline.particle_time(start, at);
				let drawn = parked.get(&key).filter(|drawn| drawn.newest >= from);
				// (a call that waits for the frame it is back in has given nothing yet: its particles come out then, with what the emitter has then)
				let mut out: Vec<f32> = Vec::new();
				if instance.class == "ParticleEmitter" && !base.emits.is_empty() {
					let given = |burst| given.as_ref().map_or(Some(burst), |given| given(burst));
					out.extend(called.entry(id).or_default().count(base, given, clock, cleared, until));
				}
				drop(given);
				out.extend(drawn.iter().flat_map(|drawn| &drawn.frames));
				let read = timeline.time_curve.valid_for(start) && timeline.time_curve.monotonic;
				if let Some(slot) = slot.as_ref().filter(|_| now && !(read && instance.class == "ParticleEmitter")) {
					// (only what it is drawn with tells of all its births)
					out.extend(slot.births.iter().map(|birth| birth.at).filter(|&frame| frame < longest_ago));
				}
				let mut more = !read;
				if rates.any() && read {
					// (not from a scan that something came late for, nor one that has let go already of what still can be out: from after the last frame
					// swept only where none grew too old since and nothing was cleared)
					let aged = clock(if viewed { view.map_or(start, |view| view.known_to(&self.grid, self.time)) } else { self.time }.max(start));
					let all = self.frames.get(over).is_none_or(|&frame| aged - clock(frame) <= longest.now) && base.last_clear(self.time).unwrap_or(f32::NEG_INFINITY) <= cleared;
					let holds = |scan: &&RateScan| {
						(scan.index <= end || all) && !scan.capped
							// (nor one that went by a clock that isn't known yet)
							&& scan.left_over.is_none_or(|(at, _)| at <= until + 1e-6)
							&& scan.mask.as_ref().is_none_or(|mask| mask.same_clocks_before(timeline, scan.time))
							&& scan.holds(timeline, start, (self.time, self.frames.len()), rates.file, longest)
					};
					let scan = scan.filter(holds).into_iter().chain(self.rate_prefixes.get(&key)).max_by_key(|scan| scan.index);
					// (what is left over of the last step in the view can still give one in the frame after)
					let first = self.frames.partition_point(|&frame| frame < from);
					let last = end.min(self.frames.partition_point(|&frame| frame <= until + 1e-6) + 1);
					let since = self.rate_goes_on(timeline, rates, scan, first..last);
					// (one that has gone on for so long, or did before its clock stopped: then which births it gave is known)
					if self.fast && since.is_some_and(|at| at < longest_ago) {
						let resume = scan.map(RateScan::copied);
						let mask = match &slot {
							_ if !viewed => None,
							Some(slot) => slot.kept.view.as_ref().and_then(live::ViewScan::mask),
							None => views.get_mut(&key).and_then(|view| view.passed_over(self, live, base, live.version(id))),
						};
						let scan = self.rate_through(resume, end, mask.as_deref().unwrap_or(base), until, rates, longest);
						out.extend(scan.given(from));
						taken.push((key, scan));
					} else {
						out.extend(scan.into_iter().flat_map(|scan| scan.given(from)));
						if let Some(at) = since {
							retain(needs, id, at);
							more = true;
						}
					}
				}
				super::visited(out.len());
				out.retain(|&frame| frame >= from);
				let before = live.swept.min(longest_ago);
				if let Some(slot) = slot.as_mut().filter(|_| now && self.force_channels.contains_key(&id)) {
					(slot.kept.flown.before, slot.kept.flown.settled) = (before, until);
					slot.kept.flown.out = out.iter().copied().filter(|&frame| frame < before).collect();
				}
				let Some(oldest) = out.iter().copied().reduce(f32::min) else {
					// (none of its particles can be there again)
					if !more && drawn.is_none_or(|drawn| drawn.newest <= settled) {
						parked.remove(&key);
					}
					continue;
				};
				if !self.fast {
					// (what moves one drawn is walked through from its birth on: [`Resolved::flights`])
					retain(needs, id, oldest);
					continue;
				}
				retain(needs, id, oldest.max(longest_ago));
				if oldest < longest_ago {
					let has = drawn.is_some();
					let kept = match &mut slot {
						Some(slot) => Some(&mut slot.kept.flown),
						None => parked.get_mut(&key).filter(|_| has).map(|drawn| &mut drawn.flown),
					};
					// (of one drawn now they go on as it is drawn: [`Resolved::flights`])
					let mut flown = if now { Flown { cut: kept.and_then(|flown| flown.cut), ..Default::default() } } else { kept.map(std::mem::take).unwrap_or_default() };
					let clock = |at: f32| f64::from(clock(at));
					flown.back(until, clock);
					let forces = crate::scene::particles::forces(instance);
					flown.runs = self.forces(id, forces, timeline, oldest, flown.cut).filter(|_| instance.class == "ParticleEmitter").unwrap_or_default();
					super::visited(flown.runs.len());
					let mount = super::EmitterFrames { anchor: &TrailAnchor::Static { cframe: Affine3A::IDENTITY }, source: Some((document, id)), mount: None };
					flown::merge(&mut flown.runs, until, |at| self.physics_at(mount, None, at));
					let count = if now { 0 } else { self.runs_to_fold(&flown.runs, before) };
					if count > 0 {
						let known = flown.known(until, clock);
						let newest = self.fold_waiting(document, (id, forces, timeline), &mut flown, known, count, &out);
						// (as of one that left the scene drawn now: [`Slot::drawn`])
						if slot.is_none() {
							parked.entry(key).or_default().newest = newest;
						}
					}
					(flown.before, flown.settled, flown.out) = (before, until, out.iter().copied().filter(|&frame| frame < before).collect());
					// (where it left the view what it flew there begins)
					out.extend(Some(until).filter(|until| viewed && flown.gap.is_none() && until.is_finite()));
					out.retain(|&frame| frame < longest_ago);
					self.old_needs(document, id, out, &flown.runs, taken_then.get_or_insert_with(|| self.taken_before(longest_ago)), needs);
					match &mut slot {
						Some(_) if now => {}
						Some(slot) => slot.kept.flown = flown,
						// (what it goes by from the cut on is read anew when it is back)
						None => if let Some(drawn) = parked.get_mut(&key).filter(|_| has || count > 0) {
							drawn.flown = Flown { runs: Vec::new(), ..flown };
						}
					}
				}
			}
		}
		// (a part's told Velocity counts from there on wherever an Attachment goes while this stands, or later)
		super::visited(self.channels.len());
		if self.channels.iter().any(|channel| live::tells(channel.property)) {
			let takes = |id: &Ref| self.channel(*id, "VelocityInheritance").is_some() || document.dom.get_by_ref(*id).is_some_and(|instance| super::props::f32(instance, "VelocityInheritance", 0.0) != 0.0);
			needs.told = needs.born.iter().chain(&needs.refs).filter(|(id, _)| takes(id)).map(|(_, &at)| at).reduce(f32::min);
		}
		needs.moments.values_mut().chain(needs.track_moments.values_mut()).chain([&mut needs.every_moment]).for_each(live::Moments::join);
		(any, taken)
	}

	/// How many of the frames are swept: nothing can come late for them, nor is their birth or clock another one by what comes late for a later one.
	fn swept(&self, live: &live::Extra) -> usize {
		self.frames.partition_point(|&frame| frame < live.swept && frame + 1e-6 < self.time)
	}

	/// Folds the first `count` runs of what is kept of the flights of an emitter that waits, for those emitted in the frames `out`
	/// ([`Resolved::fold_flights`]). The latest of these frames.
	fn fold_waiting(&self, document: &Document, emitter: (Ref, flown::Forces, &Timeline), flown: &mut Flown, known: (f32, f64), count: usize, out: &[f32]) -> f32 {
		let (id, _, timeline) = emitter;
		let anchor = TrailAnchor::Static { cframe: Affine3A::IDENTITY };
		let mount = super::EmitterFrames { anchor: &anchor, source: Some((document, id)), mount: None };
		let mut born: Vec<flown::Born> = out.iter().map(|&at| (at, f64::from(timeline.particle_time(-self.playback.prewarm, at)), Affine3A::IDENTITY)).collect();
		born.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
		born.dedup_by_key(|birth| birth.0);
		let settled = std::mem::take(&mut flown.places);
		// (the place of those folded before is in their flights)
		for birth in born.iter_mut().filter(|birth| !flown.folded.contains_key(&birth.0.to_bits())) {
			birth.2 = mount.sample(self, birth.0);
		}
		let mut places = flown::Places::new();
		let mut place = |at: f32| *places.entry(at.to_bits()).or_insert_with(|| settled.get(&at.to_bits()).copied().unwrap_or_else(|| (mount.sample(self, at), self.physics_at(mount, None, at))));
		self.fold_flights(emitter, flown, known, count, &born, &mut place);
		flown.cut = (!flown.folded.is_empty()).then_some(flown.runs[0]);
		places.retain(|&at, _| flown.cut.is_some_and(|cut| f32::from_bits(at) <= cut.from));
		flown.places = places;
		born[0].0
	}

	/// When physics took the parts that it took `before` a moment ([`super::Motion::physics_from`]), in order: the last [`live::FOLDED_FROM`] moments.
	fn taken_before(&self, before: f32) -> Arc<[f32]> {
		super::visited(self.tracks.len());
		let mut taken: Vec<f32> = self.tracks.iter().filter_map(|track| track.physics_from).filter(|&from| from < before).collect();
		taken.sort_unstable_by(f32::total_cmp);
		taken.dedup();
		taken[taken.len().saturating_sub(live::FOLDED_FROM)..].into()
	}

	/// Keeps of the past longer ago than the longest life what an emitter reads of it at the frames `out` its particles from then were emitted in, and
	/// where what moved them since changed (its `runs`: [`Resolved::flights`]): its own sets and those of all that carried it, and nothing in between. `taken`: when physics took any part, that long
	/// ago ([`Resolved::taken_before`]).
	fn old_needs(&self, document: &Document, emitter: Ref, mut out: Vec<f32>, runs: &[flown::Run], taken: &Arc<[f32]>, needs: &mut live::Needs) {
		out.extend(runs.iter().flat_map(|run| [run.from, run.set]).filter(|&at| at.is_finite() && at < self.time - LONGEST_LIFE));
		out.sort_unstable_by(f32::total_cmp);
		out.dedup();
		let moments: Arc<[f32]> = out.into();
		let Some(&first) = moments.first() else { return };
		// (the part it is on, or was, physics can have taken longer ago than those)
		let on = [self.track_of(document, emitter), self.birth_chain(document, emitter, self.time).find_map(|above| self.birth_track(above))];
		let mut own: Vec<f32> = on.into_iter().flatten().filter_map(|track| self.tracks[track].physics_from).collect();
		let mut keep = |moments: Arc<[f32]>, own: &mut Vec<f32>| {
			if moments.is_empty() {
				return;
			}
			self.carriers_at(document, emitter, moments.clone(), |at, track, moments| {
				if let Some(track) = track {
					own.extend(self.tracks[track].physics_from);
					needs.track_moments.entry(track).or_default().0.push(moments.clone());
				}
				needs.moments.entry(at).or_default().0.push(moments);
			});
			needs.every_moment.0.push(moments);
		};
		keep(moments, &mut own);
		// (those LockedToPart stay where the emitter was as physics took the part it is on when they are drawn: that can be any, and it can be locked later)
		let since = taken.partition_point(|&from| from <= first);
		keep(if since == 0 { taken.clone() } else { taken[since..].into() }, &mut own);
		own.retain(|&from| from > first && taken.first().is_some_and(|&earliest| from < earliest));
		own.sort_unstable_by(f32::total_cmp);
		own.dedup();
		keep(own.into(), &mut Vec::new());
	}

	/// Whether something of the step to the frame `at` counts with the next one, by its Rate's `scan` where that ends there.
	fn left_over(&self, timeline: &Timeline, scan: Option<&RateScan>, at: usize) -> bool {
		let spawn = |index: usize| timeline.spawn_time(-self.playback.prewarm, self.frames[index]);
		match scan {
			Some(scan) if scan.index == at + 1 => scan.deferred > 0.0,
			_ => at > 0 && super::emission_step(spawn(at) - spawn(at - 1), self.frames[at] - self.frames[at - 1]).1 > 0.0,
		}
	}

	/// The first `of` the grid's frames in which a Rate can have given a particle since its `scan` (None: since the
	/// start): the emitter was switched on in the frame before, with a Rate, and its clock went on since, or a frame longer than counts at once
	/// left some of it over ([`super::emission_step`]).
	fn rate_goes_on(&self, timeline: &Timeline, rates: super::Rates<'_>, scan: Option<&RateScan>, of: std::ops::Range<usize>) -> Option<f32> {
		let frames = &self.frames[..of.end];
		let spawn = |index: usize| timeline.spawn_time(-self.playback.prewarm, frames[index]);
		let frame_of = |t: f32| frames.partition_point(|&frame| frame < t - 1e-6);
		let mut at = scan.map_or(0, |scan| scan.index.saturating_sub(1)).max(of.start.saturating_sub(1));
		while at + 1 < frames.len() {
			super::visited(1);
			let frame = frames[at];
			if !timeline.enabled_at(frame) {
				at = frame_of(timeline.next_enabled_after(frame)?).max(at + 1);
				continue;
			}
			if rates.at(frame) <= 0.0 {
				let channel = rates.channel?;
				at = if channel.tweens || !channel.keyframes.is_empty() {
					at + 1
				} else {
					frame_of(channel.states.get(channel.states.partition_point(|(set, _)| *set <= frame + 1e-6))?.0).max(at + 1)
				};
				continue;
			}
			let clock = spawn(at);
			let still = if self.left_over(timeline, scan, at) { 0 } else { frames[at + 1..].partition_point(|&frame| timeline.spawn_time(-self.playback.prewarm, frame) <= clock) };
			if still == 0 {
				return Some(frames[at + 1]);
			}
			at += still;
		}
		None
	}

	/// What can carry a Model from `oldest` on: the PrimaryPart it is given by then and every later one, and where it has
	/// none and no pivot the parts its box is around.
	fn model_supports(&self, document: &Document, model: Ref, oldest: f32, retain: &mut impl FnMut(Ref)) {
		if self.model_primaries(document, model, oldest, f32::INFINITY, retain) {
			for &(part, ..) in &self.birth_bounds(document, model).parts {
				retain(part);
			}
		}
	}

	/// The PrimaryParts a Model has `from` one moment `to` another, and whether it is carried by the parts its box is around in between.
	fn model_primaries(&self, document: &Document, model: Ref, from: f32, to: f32, retain: &mut impl FnMut(Ref)) -> bool {
		let primary = self.birth_primary(document, model, from);
		let mut fallback = primary.is_none();
		primary.into_iter().for_each(&mut *retain);
		if let Some((initial, changes)) = self.reference_steps(model, "PrimaryPart") {
			// The primary at the floor and every later choice can
			// support a retained birth or its velocity samples.
			let changes = &changes[..changes.partition_point(|&(time, _)| time <= to)];
			let end = changes.partition_point(|&(time, _)| time <= from);
			super::visited(changes.len() - end);
			retain(changes[..end].last().map_or(initial, |&(_, part)| part));
			for &(_, part) in &changes[end..] {
				retain(part);
				fallback |= crate::scene::beams::primary_part(document, part).is_none();
			}
		}
		fallback && self.birth_pose(document, model, "WorldPivotData", from).is_none()
	}

	/// How far back a trail reads: what comes late, a place or something of its own, has it scanned again from there on. The oldest point
	/// of one that is changed, or whose attachments are set or tweened, can be from long ago (a trail that is off or stands still makes no
	/// new ones), but none older than the longest Lifetime is drawn, whatever Lifetime the playback gives it later. One in motion that
	/// nothing has changed reads back to its oldest point that has time left, so nothing once it was off or stood still for its Lifetime.
	pub(super) fn trail_needs(&self, document: &Document, trail: Ref, scan: &TrailScan, needs: &mut live::Needs) {
		let floor = |at: f32| at.max(self.time - crate::scene::trails::LONGEST_LIFE) - NEED_MARGIN;
		let first = scan.needs();
		// its own switches and MinLength back to there too, and to the Clear that took what was before
		let cleared = self.timelines.get(&trail).and_then(|timeline| timeline.last_clear(self.time));
		if let Some(own) = first.into_iter().chain(cleared).reduce(f32::min).map(floor) {
			let from = needs.refs.entry(trail).or_insert(own);
			*from = from.min(own);
		}
		let Some(oldest) = first.map(floor) else { return };
		// An end in motion is read again with the other one, back to where that is written late: also the first time it is.
		for end in [scan.end0, scan.end1] {
			if let super::TrailEnd::Anchored(super::TrailAnchor::Tracked { track, .. } | super::TrailAnchor::Dynamic { track, .. }) = end {
				let from = needs.tracks.entry(track).or_insert(oldest);
				*from = from.min(oldest);
			}
		}
		let written = [(scan.end0, scan.attachment0), (scan.end1, scan.attachment1)].into_iter()
			.filter(|(end, _)| matches!(end, super::TrailEnd::Written)).map(|(_, attachment)| attachment).collect();
		self.carriers(document, written, oldest, &mut HashMap::new(), |at, track| needs.keep(at, track, oldest));
	}

	/// Visits the instances `open` and all that carried them from `oldest` on, a parent they had only for a while too, each with the track that moves it.
	/// `seen`: those visited already, all that carried them too, and from when on.
	fn carriers(&self, document: &Document, mut open: Vec<Ref>, oldest: f32, seen: &mut HashMap<Ref, f32>, mut visit: impl FnMut(Ref, Option<usize>)) {
		while let Some(at) = open.pop() {
			if at.is_none() || seen.get(&at).is_some_and(|&from| from <= oldest) {
				continue;
			}
			seen.insert(at, oldest);
			visit(at, self.birth_track(at));
			// (up from it as [`Resolved::birth_chain`] goes at one frame)
			let Some(instance) = document.dom.get_by_ref(at) else { continue };
			if super::props::is_a(instance, "BasePart") || super::props::is_a(instance, "WorldRoot") {
				continue;
			}
			if super::props::is_a(instance, "Model") {
				self.model_supports(document, at, oldest, &mut |part| open.push(part));
				continue;
			}
			open.push(self.birth_parent(document, at, oldest));
			if let Some(&index) = self.parent_by_ref.get(&at) {
				let changes = &self.parents[index].1;
				let changes = &changes[changes.partition_point(|&(time, _)| time <= oldest)..];
				super::visited(changes.len());
				open.extend(changes.iter().map(|&(_, parent)| parent));
			}
		}
	}

	/// Visits the `emitter` and all that carried it at one of the `moments` (in order), or up to [`NEED_MARGIN`] off it, each with the track that moves it and
	/// with the moments it did at. What carried it in between, however often that changed, is passed over.
	fn carriers_at(&self, document: &Document, emitter: Ref, moments: Arc<[f32]>, mut visit: impl FnMut(Ref, Option<usize>, Arc<[f32]>)) {
		let mut seen: HashMap<Ref, Vec<Arc<[f32]>>> = HashMap::new();
		let mut open = HashMap::from([(emitter, vec![moments])]);
		// (a step up at a time, for all moments at once)
		while !open.is_empty() {
			for (at, mut lists) in std::mem::take(&mut open) {
				let before = seen.entry(at).or_default();
				let moments = if lists.len() == 1 && before.is_empty() {
					lists.remove(0)
				} else {
					// (parents that it had for a moment each can close a loop)
					let mut moments: Vec<f32> = lists.iter().flat_map(|moments| moments.iter().copied()).filter(|moment| before.iter().all(|seen| seen.binary_search_by(|at| at.total_cmp(moment)).is_err())).collect();
					moments.sort_unstable_by(f32::total_cmp);
					moments.dedup();
					moments.into()
				};
				let (Some(instance), Some(&first), Some(&last)) = (document.dom.get_by_ref(at), moments.first(), moments.last()) else { continue };
				super::visited(moments.len());
				before.push(moments.clone());
				visit(at, self.birth_track(at), moments.clone());
				if super::props::is_a(instance, "BasePart") || super::props::is_a(instance, "WorldRoot") {
					continue;
				}
				let mut carried: HashMap<Ref, Vec<f32>> = HashMap::new();
				if super::props::is_a(instance, "Model") {
					let boxed: Arc<[f32]> = moments.iter().copied().filter(|&moment| {
						self.model_primaries(document, at, moment - NEED_MARGIN, moment + NEED_MARGIN, &mut |part| carried.entry(part).or_default().push(moment))
					}).collect();
					if !boxed.is_empty() {
						for &(part, ..) in &self.birth_bounds(document, at).parts {
							open.entry(part).or_default().push(boxed.clone());
						}
					}
				} else {
					let changes = self.parent_by_ref.get(&at).map_or(&[][..], |&index| &self.parents[index].1);
					let within = |from: f32, to: f32| &changes[changes.partition_point(|&(time, _)| time <= from - NEED_MARGIN)..changes.partition_point(|&(time, _)| time <= to + NEED_MARGIN)];
					if within(first, last).is_empty() {
						open.entry(self.birth_parent(document, at, first)).or_default().push(moments);
						continue;
					}
					for &moment in moments.iter() {
						let parents = within(moment, moment);
						super::visited(parents.len());
						for parent in std::iter::once(self.birth_parent(document, at, moment - NEED_MARGIN)).chain(parents.iter().map(|&(_, parent)| parent)) {
							carried.entry(parent).or_default().push(moment);
						}
					}
				}
				for (at, mut moments) in carried {
					moments.dedup();
					open.entry(at).or_default().push(moments.into());
				}
			}
		}
	}

	/// [`Resolved::apply_history_timed`]'s trails for a live scene's resolution: each scan goes on from its slot, its
	/// attachments' anchors kept where they hold ([`end_holds`]).
	pub(super) fn live_trails(&self, live: &live::Extra, document: &Document, trails: &mut [Trail], next_frame: Option<f32>) {
		let mut emitters = live.emitters.lock();
		emitters.align_trails(trails, self);
		for (slot, trail) in emitters.trails.iter_mut().zip(trails.iter_mut()) {
			let (end0, end1) = match &slot.scan {
				Some(scan)
					if scan.attachment0 == trail.attachment0
						&& scan.attachment1 == trail.attachment1
						&& !live.places
						&& live.place_refs.is_empty()
						&& end_holds(&scan.end0, &trail.cframe0)
						&& end_holds(&scan.end1, &trail.cframe1) =>
				{
					(scan.end0, scan.end1)
				}
				_ => self.trail_ends(document, trail),
			};
			// (or the one a resolution made anew took up: [`Resolved::resume`])
			let mut kept = slot.scan.take().or_else(|| self.trails.lock().remove(&trail.referent));
			kept.iter_mut().for_each(|scan| scan.place(live.placed_from));
			slot.scan = Some(self.trail_history(document, trail, end0, end1, kept, next_frame));
		}
	}

	/// [`Resolved::apply_history_timed`]'s beams for a live scene's resolution: each scroll goes on through the new frames
	/// where its switches and speed stood still from before them on (module docs), else its scan is taken on as a
	/// resolution's is ([`Resolved::beam_scroll`]).
	pub(super) fn live_beams(&self, live: &live::Extra, beams: &mut [Beam]) {
		let mut emitters = live.emitters.lock();
		emitters.align_beams(beams, self);
		let time = self.time;
		for (slot, beam) in emitters.beams.iter_mut().zip(beams.iter_mut()) {
			let changed = live.touched.contains(&beam.referent)
				|| slot.steady.is_none_or(|steady| {
					steady.texture_speed.to_bits() != beam.texture_speed.to_bits()
						|| match steady.speed_index {
							Some(index) => live.channels.contains(&index),
							None => live.new_channels && self.channel_by_key.contains_key(&(beam.referent, "TextureSpeed")),
						}
				});
			if changed {
				slot.steady = self.beam_steady(beam);
			}
			if let (Some(steady), Some(scan)) = (slot.steady, slot.scan.as_mut())
				&& scan.time <= time
				&& scan.index <= self.frames.len()
				&& scan.speed.to_bits() == beam.texture_speed.to_bits()
				// (what takes a waiting offset with it is for the scan to find)
				&& (steady.enabled || !scan.waits())
			{
				let frames = &self.frames[scan.index..];
				let steady_at = |t: f32| steady.enabled_from <= t + 1e-6 && steady.speed_from <= t + 1e-6;
				let scanned = scan.index.checked_sub(1).map_or(f32::NEG_INFINITY, |index| self.frames[index]);
				if frames.first().is_none_or(|&first| steady_at(first)) && steady_at(time) && steady.anew <= scanned + 1e-6 {
					for &frame in frames {
						if !steady.enabled {
							scan.offset = 0.0;
							scan.previous = None;
							continue;
						}
						if let Some(prev) = scan.previous
							&& frame > prev
						{
							scan.offset += (steady.speed * (frame - prev)) as f64;
						}
						scan.previous = Some(frame);
					}
					(scan.time, scan.index) = (time, self.frames.len());
					let mut offset = scan.offset;
					if !steady.enabled {
						offset = 0.0;
					} else if let Some(prev) = scan.previous
						&& time > prev
					{
						offset += (steady.speed * (time - prev)) as f64;
					}
					beam.texture_offset = offset.rem_euclid(1.0) as f32;
					continue;
				}
			}
			// (or the one a resolution made anew took up: [`Resolved::resume`])
			let kept = slot.scan.or_else(|| self.beams.lock().remove(&beam.referent));
			let (scan, offset) = self.beam_scroll(beam, kept);
			slot.scan = Some(scan);
			beam.texture_offset = offset;
		}
	}

	/// What a beam's scroll stands on from its switch's and its speed channel's last changes on ([`Steady`]); None
	/// where its speed is tweened or its texture's offset is set.
	fn beam_steady(&self, beam: &Beam) -> Option<Steady> {
		if self.timelines.get(&beam.referent).is_some_and(|timeline| !timeline.offsets.is_empty()) {
			return None;
		}
		let (enabled_from, enabled) = match self.timelines.get(&beam.referent).and_then(|timeline| timeline.enabled.last()) {
			Some(&(at, on)) => (at, on),
			None => (f32::NEG_INFINITY, false),
		};
		let mut anew = self.timelines.get(&beam.referent).and_then(|timeline| timeline.clears.last()).copied().unwrap_or(f32::NEG_INFINITY);
		for name in ["Attachment0", "Attachment1"] {
			if let Some(&(at, _)) = self.reference_steps(beam.referent, name).and_then(|(_, steps)| steps.last()) {
				anew = anew.max(at);
			}
		}
		let speed_index = self.channel_by_key.get(&(beam.referent, "TextureSpeed")).copied();
		let (speed_from, speed) = match speed_index.map(|index| &self.channels[index]) {
			None => (f32::NEG_INFINITY, beam.texture_speed),
			Some(channel) if !channel.keyframes.is_empty() => return None,
			Some(channel) => match channel.states.last() {
				None => (f32::NEG_INFINITY, beam.texture_speed),
				Some((at, ChannelState::Value { json, .. })) => (*at, json.as_ref().and_then(|value| value.as_f64()).map_or(beam.texture_speed, |value| value as f32)),
				Some(_) => return None,
			},
		};
		Some(Steady { enabled_from, enabled, speed_from, speed, anew, texture_speed: beam.texture_speed, speed_index })
	}

	/// An emitter going on from the frame before (module docs): its births brought to the moment drawn, and the Rate
	/// substeps taken, with its clocks and its particles' flights at that moment; None where its history is to be worked out
	/// again.
	fn go_on(&self, live: &live::Extra, document: &Document, slot: &mut Slot, emitter: &mut ParticleEmitter, read_anew: bool) -> Option<(u64, (f32, f32), Option<Flights>)> {
		let referent = emitter.referent?;
		let time = self.time;
		let worked = slot.kept.worked.as_mut()?;
		if !worked.incremental || live.touched.contains(&referent) || (read_anew && signature(emitter) != worked.props) {
			return None;
		}
		// where it emits from now, as [`Resolved::emitter_place`] works it out (its parent's frame read again, not the
		// one the scene read it with: an attachment's is worked out another way, an ulp apart), and set so as
		// [`Resolved::emitter_history`] sets it
		let historical = worked.historical;
		// The first CFrame write may be on an untracked ancestor outside the old chain.
		let check_place = historical || live.places || (live.new_channels && live.written_from.is_finite())
			|| (!live.place_refs.is_empty() && worked.chain.iter().any(|referent| live.place_refs.contains(referent)));
		let (parent_now, anchor) = if check_place {
			let EmitterPlace { parent, parent_now, track, anchor, historical: now_historical, fixed, .. } = self.emitter_place(document, emitter, referent)?;
			let size_index = self.channel_by_key.get(&(parent, "Size")).copied();
			if historical != now_historical || (historical && live.structure) {
				return None;
			}
			let anchor_ok = historical || matches!((anchor, worked.anchor), (TrailAnchor::Dynamic { track: a, .. }, TrailAnchor::Dynamic { track: b, .. }) if a == b) || anchor.bits_eq(&worked.anchor);
			if parent != worked.parent || fixed != worked.fixed || track != worked.track || !anchor_ok || size_index != worked.size_index {
				return None;
			}
			(parent_now, anchor)
		} else if let TrailAnchor::Dynamic { track, .. } = worked.anchor {
			let parent_now = if worked.fixed { emitter.cframe } else { super::rest_cframe(document, worked.parent)? };
			let anchor = TrailAnchor::Dynamic { track, inv: self.tracks[track].pose(time).inverse(), cframe: parent_now };
			(parent_now, anchor)
		} else if worked.fixed || (!read_anew && matches!(worked.anchor, TrailAnchor::Static { .. })) {
			// (one the walk kept holds the frame set last frame: the walk reads it again when anything that frame is
			// worked out from changes, its attachment's chain up to the part or its Model's parts: extract::kept)
			(emitter.cframe, worked.anchor)
		} else {
			(super::rest_cframe(document, worked.parent)?, worked.anchor)
		};
		// (a part that came to say how fast it goes: every particle out is asked again)
		if self.takes_velocity(emitter, referent) && self.tells_velocity(document, Self::lender(document, worked.parent).0) {
			return None;
		}
		// a frame that stands still: where it stood
		if !historical && let TrailAnchor::Static { cframe } = worked.anchor
			&& !affine_bits_eq(&cframe, &parent_now)
		{
			return None;
		}
		// (what working its history out again reads is the same either way: its own frame where it is fixed, else its
		// parent's)
		emitter.cframe = parent_now;
		let emitter = &*emitter;
		// (physics took its part over: its particles stay behind)
		if emitter.locked_to_part
			&& let Some(track) = worked.track
			&& self.tracks[track].physics_from.is_some_and(|from| time > from)
		{
			return None;
		}
		let empty = Timeline::default();
		let size_channel = worked.size_index.map(|index| &self.channels[index]);
		let mount = super::EmitterFrames { anchor: &anchor, source: historical.then_some((document, referent)), mount: None };
		let timeline: &Timeline = if self.playback.viewer.is_empty() {
			self.timelines.get(&referent).unwrap_or(&empty)
		} else {
			let view = slot.kept.view.as_mut()?;
			let (_, revised) = view.advance(self, live, document, || self.timelines.get(&referent).unwrap_or(&empty), emitter, mount, size_channel, None, worked.version);
			if revised {
				// Old bursts also carry both clocks. Rebuild them and the Rate accumulator together.
				slot.kept.rate = None;
				return None;
			}
			slot.kept.view.as_ref()?.masked()?
		};
		let start = -self.playback.prewarm;
		if !timeline.time_curve.valid_for(start) || !timeline.time_curve.monotonic {
			return None;
		}
		let now = timeline.particle_time(start, time);
		let spawn_now = timeline.spawn_time(start, time);
		let cleared = timeline.last_clear(time).unwrap_or(f32::NEG_INFINITY);
		if cleared.to_bits() != worked.cleared.to_bits() {
			return None;
		}
		let longest = worked.longest;
		let mut substeps = 0;
		let mut scan = None;
		let rates = self.rates(emitter, referent);
		if rates.any() {
			let rate = slot.kept.rate.as_mut()?;
			if rate.capped || rate.time > time || rate.rate.to_bits() != rates.file.to_bits() || !rate.longest.same(&longest, rate.previous) || rate.index > self.frames.len() {
				return None;
			}
			let aged = timeline.particle_time(start, timeline.known_to(time).max(start));
			substeps = rate.step(&self.frames, |_| 1.0, timeline, start, aged, cleared, longest, rates, true, |_, _, _, _| {});
			if rate.capped {
				return None;
			}
			rate.time = time;
			scan = Some(&*rate);
		}
		let frame_at = |t: f32| mount.sample(self, t);
		let mover = worked.track;
		let pushed = |t: f32| self.pushed(mover, t);
		let velocity_at = |t: f32| if pushed(t) { (Vec3::from(frame_at(t + 1.0 / 120.0).translation) - Vec3::from(frame_at(t - 1.0 / 120.0).translation)) * 60.0 } else { Vec3::ZERO };
		let size_at = |t: f32| -> Vec3 { mount.size_at(self, emitter, size_channel, t) };
		let sample_birth = |t: f32| -> (Affine3A, Vec3, Option<[Affine3A; 3]>) {
			if !historical && let TrailAnchor::Dynamic { track, inv, cframe } = anchor {
				let p0 = self.tracks[track].pose(t);
				let p1 = self.tracks[track].pose(t + 1.0 / 120.0);
				let p2 = self.tracks[track].pose(t - 1.0 / 120.0);
				let cf = (p0 * inv) * cframe;
				let vel = if !pushed(t) || affine_bits_eq(&p1, &p2) && cf.translation.is_finite() {
					Vec3::ZERO
				} else {
					let t1 = Vec3::from((p1 * inv).transform_point3a(cframe.translation));
					let t2 = Vec3::from((p2 * inv).transform_point3a(cframe.translation));
					(t1 - t2) * 60.0
				};
				(cf, vel, Some([p0, p1, p2]))
			} else {
				(frame_at(t), velocity_at(t), None)
			}
		};
		let is_dynamic = !historical && matches!(anchor, TrailAnchor::Dynamic { .. });
		let births = Arc::make_mut(&mut slot.births);
		let frames = &mut worked.frames;
		let poses = &mut worked.poses;
		debug_assert_eq!(births.len(), frames.len());
		debug_assert!(!is_dynamic || poses.len() == frames.len());
		// the bursts come since
		let emits = &timeline.emits;
		let ordinal = live.prior.get(&referent).map_or(0, |&(ordinal, _)| ordinal);
		// (a frame grown but not drawn brings bursts its history has not counted)
		let per_burst = u64::from(emitter.emit_count.unwrap_or(1));
		let told = self.timelines.get(&referent).map_or(&[][..], |timeline| &timeline.emits);
		while worked.bursts_before.len() <= emits.len() {
			let last = worked.bursts_before.len() - 1;
			worked.bursts_before.push(worked.bursts_before[last] + u64::from(told[last].count) * per_burst);
		}
		let mut new_bursts = false;
		while worked.burst_next < emits.len() && emits[worked.burst_next].at <= time + 1e-6 {
			let burst = worked.burst_next;
			worked.burst_next += 1;
			let at = emits[burst].at;
			if at < cleared {
				continue;
			}
			let pt = timeline.particle_time(start, at);
			let spawned = timeline.spawn_time(start, at);
			let (cframe, velocity, birth_poses) = sample_birth(at);
			let size = size_at(at);
			// after the bursts before it, in front of the Rate births
			let made = worked.bursts_out.make(&emits[burst], pt, emitter.emit_count);
			let (stream, before) = (Birth::BURST_STREAM + ((ordinal + burst as u64) << 20), worked.bursts_before[burst]);
			insert_all(births, worked.bursts, (0..made).map(|index| Birth { at, born: pt, spawned, cframe, velocity, spin: Vec3::ZERO, stream: stream + index, index: before + index, size, follow: None }));
			insert_all(frames, worked.bursts, std::iter::repeat_n(at, made as usize));
			if let Some(p) = birth_poses {
				insert_all(poses, worked.bursts, std::iter::repeat_n(p, made as usize));
			}
			worked.bursts += made as usize;
			new_bursts = true;
		}
		// those as old as any particle gets go, as working its history out again leaves them out: they only take room under
		// the cap on births
		let over = births.iter().take(worked.bursts).take_while(|birth| now - birth.born > LONGEST_LIFE).count();
		if over > 0 {
			births.drain(..over);
			frames.drain(..over);
			if is_dynamic {
				poses.drain(..over);
			}
			worked.bursts -= over;
			worked.gone += over;
		}
		if let Some(scan) = scan {
			let ring = worked.bursts;
			// the Rate births its scan let go of or that have expired, and those it took since, as far as the cap leaves room
			let old = scan.expired(now);
			let front = scan.live.get(old).map_or(u64::MAX, |birth| birth.stream);
			let mut dead = 0;
			while ring + dead < births.len() && births[ring + dead].stream < front {
				dead += 1;
			}
			if dead > 0 {
				births.drain(ring..ring + dead);
				frames.drain(ring..ring + dead);
				if is_dynamic {
					poses.drain(ring..ring + dead);
				}
			}
			let want = (scan.live.len() - old).min(4096usize.saturating_sub(worked.gone + ring));
			let have = births.len() - ring;
			if have > want {
				births.truncate(ring + want);
				frames.truncate(ring + want);
				if is_dynamic {
					poses.truncate(ring + want);
				}
			}
			let through = |frame: f32| worked.bursts_before[emits.partition_point(|emitted| emitted.at <= frame + 1e-6)];
			for birth in scan.live.range(old + have.min(want)..old + want) {
				let (cframe, velocity, birth_poses) = sample_birth(birth.frame);
				births.push_back(Birth {
					at: birth.frame,
					born: birth.pt,
					spawned: birth.cur_s,
					cframe,
					velocity,
					spin: Vec3::ZERO,
					stream: birth.stream,
					index: birth.stream - 1 + through(birth.frame),
					size: size_at(birth.frame),
					follow: None,
				});
				frames.push_back(birth.frame);
				if let Some(p) = birth_poses {
					poses.push_back(p);
				}
			}
			// a burst's place comes after the Rate spawns before it, all so far where the scan has not passed it
			if ring > 0 && (new_bursts || scan.stream != worked.stream) {
				for birth in births.range_mut(..ring) {
					let burst = (((birth.stream - (1 << 40)) >> 20) - ordinal) as usize;
					let index = birth.stream & ((1 << 20) - 1);
					birth.index = worked.bursts_before[burst] + index + scan.burst_rates.get(burst).unwrap_or(scan.stream);
				}
			}
			worked.stream = scan.stream;
		}
		// where the take's new keys may have moved its part (and for Dynamic anchors, exact `(pose * inv) * cframe`
		// refresh over all living births using cached per-birth track poses)
		if is_dynamic && let TrailAnchor::Dynamic { track, inv, cframe } = anchor {
			let anchor_changed = !anchor.bits_eq(&worked.anchor);
			worked.anchor = anchor;
			if let Some(&from) = live.track_from.get(&track) {
				for range in [0..worked.bursts, worked.bursts..births.len()] {
					for index in range.rev() {
						let frame = frames[index];
						if frame + 1.0 / 120.0 < from {
							break;
						}
						let p0 = self.tracks[track].pose(frame);
						let p1 = self.tracks[track].pose(frame + 1.0 / 120.0);
						let p2 = self.tracks[track].pose(frame - 1.0 / 120.0);
						poses[index] = [p0, p1, p2];
						if !anchor_changed {
							let cf = (p0 * inv) * cframe;
							births[index].cframe = cf;
							births[index].velocity = if !pushed(frame) || affine_bits_eq(&p1, &p2) && cf.translation.is_finite() {
								Vec3::ZERO
							} else {
								let t1 = Vec3::from((p1 * inv).transform_point3a(cframe.translation));
								let t2 = Vec3::from((p2 * inv).transform_point3a(cframe.translation));
								(t1 - t2) * 60.0
							};
						}
					}
				}
			}
			if anchor_changed {
				for ((birth, &[p0, p1, p2]), &frame) in births.iter_mut().zip(poses.iter()).zip(frames.iter()) {
					let cf = (p0 * inv) * cframe;
					birth.cframe = cf;
					birth.velocity = if !pushed(frame) || affine_bits_eq(&p1, &p2) && cf.translation.is_finite() {
						Vec3::ZERO
					} else {
						let t1 = Vec3::from((p1 * inv).transform_point3a(cframe.translation));
						let t2 = Vec3::from((p2 * inv).transform_point3a(cframe.translation));
						(t1 - t2) * 60.0
					};
				}
			}
		} else if historical || worked.track.is_some() {
			// A new Motion key can change earlier interpolated poses. A discrete write
			// only changes births from its own frame on. Both runs are in frame order.
			worked.anchor = anchor;
			let from = mount.changed_from(self, live) - 1e-6;
			for range in [0..worked.bursts, worked.bursts..births.len()] {
				for index in range.rev() {
					let frame = frames[index];
					if frame + 1.0 / 120.0 < from {
						break;
					}
					births[index].cframe = frame_at(frame);
					births[index].velocity = velocity_at(frame);
					if self.parent_by_ref.contains_key(&referent) {
						births[index].size = size_at(frame);
					}
				}
			}
		}
		// its part's size given new states
		if let Some(index) = worked.size_index
			&& live.channels.contains(&index)
		{
			for (birth, &frame) in births.iter_mut().zip(frames.iter()) {
				birth.size = size_at(frame);
			}
		}
		// (its births' ages are the time on its clocks since they were born: the clocks move on, the births stay)
		let flights = self.flights(document, emitter, births, mount, mover, timeline, (now, spawn_now), Some((&mut slot.kept.flown, slot.kept.rate.as_ref())));
		Some((substeps, (now, spawn_now), flights))
	}
}

/// Puts `new` in `list` at `at`, all at once: what is behind it moves once.
fn insert_all<T>(list: &mut VecDeque<T>, at: usize, new: impl Iterator<Item = T>) {
	let before = list.len();
	list.extend(new);
	let added = list.len() - before;
	list.make_contiguous()[at..].rotate_right(added);
}

#[cfg(test)]
mod tests {
	use super::super::Burst;
	use super::*;

	/// The Emits counted as they come ([`Called::count`]) are those counted all at once: with Clears, also after an Emit of the same frame, and a clock that
	/// stops and goes on, so that there comes to be room again.
	#[test]
	fn emits_counted_as_they_come_are_those_counted_at_once() {
		let mut random = 0x9E37_79B9_7F4A_7C15_u64;
		let mut next = |most: u64| {
			random ^= random << 13;
			random ^= random >> 7;
			random ^= random << 17;
			random % most
		};
		let (mut left_out, mut again) = (0, 0);
		for _ in 0..60 {
			let mut timeline = Timeline { time_scale: vec![(0.0, 1.0)], spawn_scale: vec![(0.0, 1.0)], ..Default::default() };
			let mut called = Called::default();
			let mut full = false;
			for i in 0..400u16 {
				let at = f32::from(i) / 4.0;
				if next(25) == 0 {
					timeline.time_scale.push((at - 0.25, [0.0, 0.3, 1.0][next(3) as usize]));
				}
				for _ in 0..next(3) {
					timeline.emits.push(Burst::at(at, [0, 1, 1, 7, 20_000][next(5) as usize]));
				}
				if next(120) == 0 {
					timeline.emits.iter_mut().filter(|burst| burst.at == at).for_each(|burst| burst.count = 0);
					timeline.clears.push(at);
					timeline.emits.push(Burst::at(at, 3));
				}
				timeline = std::mem::take(&mut timeline).with_curves(0.0);
				let cleared = timeline.last_clear(at).unwrap_or(f32::NEG_INFINITY);
				let mut out = super::super::BurstsOut::default();
				let made: Vec<f32> = timeline.emits.iter().filter(|burst| burst.at >= cleared && out.make(burst, timeline.particle_time(0.0, burst.at), None) > 0).map(|burst| burst.at).collect();
				// (those older than any can get are let go of)
				out.expire(timeline.particle_time(0.0, at));
				let old = made.len() - out.made.len();
				assert_eq!(called.count(&timeline, Some, |at| timeline.particle_time(0.0, at), cleared, at).collect::<Vec<_>>(), made[old..], "frame {i}");
				let none = timeline.emits.last().is_some_and(|burst| burst.at == at && burst.count > 0 && made.last() != Some(&at));
				left_out += usize::from(none);
				again += usize::from(full && made.last() == Some(&at) && cleared < at);
				full = none || full && made.last() != Some(&at);
			}
		}
		assert!(left_out > 100 && again > 5, "{left_out} left out, room again {again} times");
	}
}
