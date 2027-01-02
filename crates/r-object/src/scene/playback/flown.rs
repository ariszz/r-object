//! How an emitter's particles have come along since its Acceleration, Drag or LockedToPart changed ([`super::Resolved::flights`]),
//! and what a live scene keeps of it from frame to frame: where they changed often, what lies longer ago than the longest life is
//! folded once ([`Flown::fold`]) and the sets it was worked out from are forgotten ([`super::live::Needs::born`]), so an emitter whose
//! clock stands still at TimeScale 0 holds no more however long that lasts. Nothing is folded that the scene's host can still correct.
//!
//! Out of a viewer's view an emitter's clock goes by the TimeScale it comes back with. What is folded of that time is kept for every
//! TimeScale it can be ([`Gap`]).

use std::collections::{HashMap, VecDeque};

use glam::{Affine3A, DMat3, DVec3, Vec3};

use super::Birth;
use crate::render::particles::{in_scene::{Flight, Piece, Ungrown, pull_back}, LONGEST_LIFE};

/// What moves an emitter's particles: its Acceleration, Drag and LockedToPart.
pub(super) type Forces = (Vec3, f32, bool);

/// From when on an emitter had its `forces`: `from` the frame before the one of the `set` that gave them, at `time` on its clock.
#[derive(Clone, Copy)]
pub(super) struct Run {
	pub(super) from: f32,
	pub(super) set: f32,
	pub(super) time: f64,
	pub(super) forces: Forces,
	/// LockedToPart in the step before: what those emitted at `from` left with
	pub(super) locked_before: bool,
}

/// Where an emitter was, and when physics took the part it was on then, by the moment's bits.
pub(super) type Places = HashMap<u32, (Affine3A, f32)>;

/// Those emitted in one frame: the frame, the emitter's clock at it and where it was.
pub(super) type Born = (f32, f64, Affine3A);

/// The frames `births` were emitted in, of those that are `out`, the latest first.
pub(super) fn born_in(births: &VecDeque<Birth>, out: impl Fn(&Birth) -> bool) -> Vec<Born> {
	let mut born: Vec<Born> = Vec::new();
	let mut seen = None;
	for birth in births {
		if seen.replace(birth.at) != Some(birth.at) && out(birth) {
			born.push((birth.at, f64::from(birth.born), birth.cframe));
		}
	}
	born.sort_by(|a, b| b.0.total_cmp(&a.0));
	born.dedup_by_key(|birth| birth.0);
	born
}

/// The flights through the `runs` until a moment (`until`, and the emitter's clock then) of those `born` in them, the latest first as
/// they are; and the flight through all of the runs, where `through` asks for it.
pub(super) fn legs<F: Piece>(runs: &[Run], (mut until, mut until_time): (f32, f64), born: &[Born], through: bool, place: &mut impl FnMut(f32) -> (Affine3A, f32)) -> (Vec<(f32, F)>, F) {
	let mut born = born.iter().copied().peekable();
	let mut flights = Vec::new();
	// back from the end, a run at a time: what comes after it, for all that were out then
	let mut after = F::NONE;
	for run in runs.iter().rev() {
		if born.peek().is_none() && !through {
			break;
		}
		let (acceleration, drag, locked) = run.forces;
		// (`born`: the place of those emitted at `at`)
		let mut piece = |at: f32, time: f64, born: Option<Affine3A>| {
			let seconds = (until_time - time).max(0.0);
			if !locked {
				return F::under(Some(acceleration), drag, seconds);
			}
			let frame = born.unwrap_or_else(|| place(at).0);
			carried(F::under(Some(frame.transform_vector3(acceleration)), drag, seconds), (at, frame), until, place)
		};
		while let Some((at, time, frame)) = born.next_if(|birth| birth.0 >= run.from - 1e-6) {
			// (what is set in the frame after, whose step starts at `at`, came too late for its velocity)
			let left = if run.from < at - 1e-6 { locked } else { run.locked_before };
			flights.push((at, piece(at, time, Some(frame)).then(&after).left(left)));
		}
		if born.peek().is_none() && !through {
			break;
		}
		after = piece(run.from, run.time, None).then(&after);
		(until, until_time) = (run.from, run.time);
	}
	(flights, after)
}

/// The flight of those on their part from `at`, where it stood at `frame`, `until` a moment: it takes them along. Once physics moves the part they are on
/// then they stay behind ([`super::Motion::physics_from`]).
fn carried<F: Piece>(flight: F, (at, frame): (f32, Affine3A), until: f32, place: &mut impl FnMut(f32) -> (Affine3A, f32)) -> F {
	let physics = place(until).1;
	if at >= physics { flight } else { flight.carried(place(until.min(physics)).0.as_daffine3() * frame.as_daffine3().inverse()) }
}

/// What a live scene keeps of an emitter's flights.
pub(super) struct Flown {
	/// Where it was at the changes up to the cut, the sets from then being forgotten
	pub(super) places: Places,
	/// The flights up to the cut of those emitted before it, by their frame's bits, but for what came of them in the `gap`
	pub(super) folded: HashMap<u32, Flight>,
	/// The time before the cut that its emitter was out of the view in, as long as it isn't back
	pub(super) gap: Option<Gap>,
	/// The run that starts at the cut. What was set up to its set is not read again
	pub(super) cut: Option<Run>,
	/// The runs drawn last, from the cut on
	pub(super) runs: Vec<Run>,
	/// What the last sweep found: the frames before this that particles were emitted in which can still be out, also where they are not by now
	/// ([`super::Resolved::sweep_needs`]). Nothing set from there on is folded
	pub(super) before: f32,
	pub(super) out: Vec<f32>,
	/// And until when it is known how its emitter's clock goes, whatever comes late
	pub(super) settled: f32,
}

impl Default for Flown {
	fn default() -> Self {
		Self { places: Places::new(), folded: HashMap::new(), gap: None, cut: None, runs: Vec::new(), before: f32::NEG_INFINITY, out: Vec::new(), settled: f32::NEG_INFINITY }
	}
}

impl Flown {
	/// Folds the first `count` of its runs, for those `born` in them (the latest first) and those folded before. `known`: until when it is known how its
	/// emitter's clock went, and what it was then.
	pub(super) fn fold(&mut self, count: usize, known: (f32, f64), born: &[Born], place: &mut impl FnMut(f32) -> (Affine3A, f32)) {
		let mut runs: Vec<Run> = self.runs.drain(..count).collect();
		let (first, cut) = (runs[0], self.runs[0]);
		let since = |at: f32| born.partition_point(|birth| birth.0 >= at - 1e-6);
		let (from, to) = (since(cut.from), since(first.from));
		let out = cut.from > known.0 + 1e-6;
		let end = if out { known } else { (cut.from, cut.time) };
		// (one emitted in the frame it left the view in was out all of the time from there)
		let left = if out { since(known.0 + 2e-6).clamp(from, to) } else { from };
		let seen = if out { runs.partition_point(|run| run.from < known.0 - 1e-6) } else { count };
		// (the run it left the view in goes on out of it)
		let split = out && seen > 0 && runs.get(seen).is_none_or(|run| run.from > known.0 + 1e-6);
		if out && self.gap.is_none() {
			let physics = (split && runs[seen - 1].forces.2).then(|| place(runs.get(seen).map_or(cut.from, |run| run.from)).1);
			self.gap = Some(Gap::new(known.0, physics));
		}
		if seen > 0 {
			self.fly(&runs[..seen], end, &born[left..to], !self.folded.is_empty(), place);
		} else {
			self.folded.extend(born[left..to].iter().map(|birth| (birth.0.to_bits(), Flight::just_left(first.locked_before))));
		}
		if !out {
			return;
		}
		if split {
			let last = runs[seen - 1];
			runs[seen - 1] = Run { from: known.0, time: known.1, locked_before: last.forces.2, ..last };
			runs.drain(..seen - 1);
		} else {
			runs.drain(..seen);
		}
		let Some(gap) = self.gap.as_mut() else { return };
		// (what is left of a run it was LockedToPart in, apart)
		let (mut runs, mut born) = (&runs[..], &born[from..left]);
		let mut went = Vec::new();
		if split && gap.physics.is_some() {
			let end = runs.get(1).map_or((cut.from, cut.time), |next| (next.from, next.time));
			let (later, within) = born.split_at(born.partition_point(|birth| birth.0 >= end.0 - 1e-6));
			went = gap.go_on(&runs[..1], true, end, within, place);
			(runs, born) = (&runs[1..], later);
		}
		if !runs.is_empty() {
			went.extend(gap.go_on(runs, false, (cut.from, cut.time), born, place));
		}
		self.folded.extend(went.into_iter().map(|(at, locked)| (at.to_bits(), Flight::just_left(locked))));
	}

	/// Folds the `runs` until a moment (`end`, and its emitter's clock then) for those `born` in them, and where they go `through` all of them for those folded before.
	pub(super) fn fly(&mut self, runs: &[Run], end: (f32, f64), born: &[Born], through: bool, place: &mut impl FnMut(f32) -> (Affine3A, f32)) {
		let taken = self.gap.as_ref().and_then(|gap| gap.physics);
		// (a run that goes on out of the view takes them along as the part does that they are on at its end)
		let (flights, whole): (Vec<(f32, Flight)>, Flight) = legs(runs, end, born, through, &mut |at| {
			let (frame, physics) = place(at);
			(frame, taken.filter(|_| at == end.0).unwrap_or(physics))
		});
		let last = &runs[runs.len() - 1];
		if let (Some(taken), Some(gap)) = (taken, self.gap.as_mut()) {
			let pull = pull_back(last.forces.1.max(0.0));
			let turned = |at: f32, frame: Affine3A, place: &mut dyn FnMut(f32) -> (Affine3A, f32)| {
				let now = if at >= taken { frame } else { place(end.0.min(taken)).0 };
				((now.matrix3 * frame.matrix3.inverse()).as_dmat3() * pull, now.transform_vector3(last.forces.0).as_dvec3())
			};
			if through {
				let before = turned(last.from, place(last.from).0, place);
				gap.turned.extend(self.folded.keys().map(|&at| (at, before)));
			}
			for &(at, _, frame) in born {
				let from = if at >= last.from - 1e-6 { (at, frame) } else { (last.from, place(last.from).0) };
				gap.turned.insert(at.to_bits(), turned(from.0, from.1, place));
			}
		}
		if through {
			for flight in self.folded.values_mut() {
				*flight = flight.then(&whole);
			}
		}
		self.folded.extend(flights.into_iter().map(|(at, flight)| (at.to_bits(), flight)));
	}

	/// Its emitter was seen since the gap (it is known how its `clock` went `until` after that): what it flew there goes by the TimeScale it came back with.
	pub(super) fn back(&mut self, until: f32, clock: impl Fn(f32) -> f64) {
		let Some(scale) = self.came_back(until, clock) else { return };
		let Some(gap) = self.gap.take() else { return };
		super::visited(self.folded.len());
		for (&at, flight) in &mut self.folded {
			*flight = gap.through(f32::from_bits(at), *flight, Some(scale));
		}
	}

	/// The TimeScale its emitter came back with from the gap by its `clock`, where it was `seen` since.
	pub(super) fn came_back(&self, seen: f32, clock: impl Fn(f32) -> f64) -> Option<f64> {
		let (gap, cut) = (self.gap.as_ref().filter(|gap| gap.from + 1e-6 < seen)?, self.cut?);
		Some((clock(cut.from) - clock(gap.from)) / (f64::from(cut.from) - f64::from(gap.from)))
	}

	/// Until when it is known how its emitter's `clock` went (`until`, or the frame that an open gap goes on from), and what it was then.
	pub(super) fn known(&self, until: f32, clock: impl Fn(f32) -> f64) -> (f32, f64) {
		let until = self.gap.as_ref().map_or(until, |gap| gap.from);
		(until, clock(until))
	}

	/// The moments its emitter's clock is read at.
	pub(super) fn reads(&self) -> impl Iterator<Item = f32> {
		self.cut.map(|cut| cut.from).into_iter().chain(self.gap.as_ref().map(|gap| gap.from)).filter(|at| at.is_finite())
	}

	/// The flight up to the cut of those emitted at `at`, if it is folded, by the TimeScale its emitter came `back` with from the gap; for one still out
	/// of the view by its clock as it stands.
	pub(super) fn to_cut(&self, at: f32, back: Option<f64>) -> Option<Flight> {
		let flight = self.folded.get(&at.to_bits())?;
		Some(self.gap.as_ref().map_or(*flight, |gap| gap.through(at, *flight, back)))
	}
}

/// How many TimeScales the flights of a [`Gap`] are worked out for, and which: the share of the greatest one is a power of these points' places. Without
/// Drag what comes of a TimeScale goes by its first and second power, and three of them give the rest exactly. With Drag it goes by powers of e. From these 48
/// a particle at 50 studs/s in changing Accelerations of up to 100 is read back to 0.00003 studs and studs/s at a Drag of 20, to 0.001 at 100. What a negative
/// Drag has it grow by is kept apart ([`Ungrown`]): it is read back to 1 part in 30,000 at -60, to 1 in 10,000 at -100, and to 1 in 5,000 where a Drag
/// of 60 follows on one of -60.
const SCALES: [(usize, i32); 2] = [(3, 1), (48, 4)];

/// What became of an emitter's particles while it was out of a viewer's view, up to the cut, for every TimeScale it can come back with.
pub(super) struct Gap {
	/// The frame it left the view in
	pub(super) from: f32,
	/// The greatest TimeScale worked out for: by a greater one all of its particles are gone
	most: f64,
	/// From when on (`from`, or the later frame that some were emitted in)
	ways: Vec<Way>,
	/// Where it left the view in the middle of a run that it was LockedToPart in, when physics took the part it was on at the run's end
	pub(super) physics: Option<f32>,
	/// What comes of a pull of 1 in what is left of that run ([`Piece::pulled`]). In one run the wind and the Acceleration turn with the part since each particle
	/// was there, so what they give after `from` isn't the same for all
	rest: Option<Way>,
	/// By the frame particles were emitted in before `from`, its bits: the wind's pull and the Acceleration as they had turned by then
	pub(super) turned: HashMap<u32, (DMat3, DVec3)>,
}

/// From when on, the flight by the emitter's clock as it stood, and those by the [`SCALES`], each without what it has grown by there.
type Way = (f32, Flight, Vec<Ungrown>);

impl Gap {
	fn new(from: f32, physics: Option<f32>) -> Self {
		Self { from, most: 1.0, ways: vec![(from, Flight::NONE, vec![Ungrown::NONE; SCALES[0].0])], physics, rest: None, turned: HashMap::new() }
	}

	fn way(&self, at: f32) -> &Way {
		self.ways.iter().rev().find(|way| way.0 <= at + 1e-6).unwrap_or(&self.ways[0])
	}

	/// The `flight` up to it of those emitted at `at`, taken on through all of it, by the TimeScale `scale` or by its clock as it stands.
	fn through(&self, at: f32, flight: Flight, scale: Option<f64>) -> Flight {
		let by = |way: &Way| scale.map_or(way.1, |scale| read(&way.2, scale / self.most).grown());
		let flight = flight.then(&by(self.way(at)));
		match (&self.rest, self.turned.get(&at.to_bits())) {
			(Some(rest), Some(&turned)) => flight.with(&by(rest), turned),
			_ => flight,
		}
	}

	/// Goes on through the `runs` to `until` (and what the emitter's clock is then, as it stands), for those `born` in them (the latest first) too: which
	/// these are, and whether they were emitted LockedToPart. `rest`: it is the one run that it left the view in, whose pulls are kept apart for those before.
	fn go_on(&mut self, runs: &[Run], rest: bool, until: (f32, f64), born: &[Born], place: &mut impl FnMut(f32) -> (Affine3A, f32)) -> Vec<(f32, bool)> {
		let since = |at: f32| f64::from(at) - f64::from(self.from);
		let most = (f64::from(LONGEST_LIFE) / since(until.0)).min(1.0);
		let points = self.ways[0].2.len().max(SCALES[usize::from(runs.iter().any(|run| run.forces.1 != 0.0))].0);
		if points != self.ways[0].2.len() || most < self.most / 2.0 {
			for (.., by) in self.ways.iter_mut().chain(&mut self.rest) {
				*by = (0..points).map(|index| read(by, share(index, points) * most / self.most)).collect();
			}
			self.most = most;
		}
		let (now, whole) = Self::leg::<Flight>(runs, rest, until, born, place);
		if rest {
			let (_, pulled) = whole;
			self.rest = Some((self.from, pulled, Vec::with_capacity(points)));
		}
		for (_, way, _) in self.ways.iter_mut().chain(self.rest.iter_mut().filter(|_| !rest)) {
			*way = way.then(&whole.0);
		}
		let old = self.ways.len();
		self.ways.extend(now.iter().map(|&(at, flight)| (at, flight, Vec::with_capacity(points))));
		let (mut runs, mut born) = (runs.to_vec(), born.to_vec());
		for index in 0..points {
			let scale = share(index, points) * self.most;
			runs.iter_mut().for_each(|run| run.time = scale * since(run.from));
			born.iter_mut().for_each(|birth| birth.1 = scale * since(birth.0));
			let (flights, (whole, pulled)) = Self::leg::<Ungrown>(&runs, rest, (until.0, scale * since(until.0)), &born, place);
			for (.., by) in self.ways[..old].iter_mut().chain(self.rest.iter_mut().filter(|_| !rest)) {
				by[index] = by[index].then(&whole);
			}
			if let Some((.., by)) = self.rest.as_mut().filter(|_| rest) {
				by.push(pulled);
			}
			for ((.., by), (_, flight)) in self.ways[old..].iter_mut().zip(flights) {
				by.push(flight);
			}
		}
		self.ways.sort_by(|a, b| a.0.total_cmp(&b.0));
		now.into_iter().map(|(at, flight)| (at, flight.locked)).collect()
	}
}

impl Gap {
	/// The [`legs`] through all of the `runs`. Of the `rest` of one the flight without its pulls, and what comes of a pull of 1.
	fn leg<F: Piece>(runs: &[Run], rest: bool, until: (f32, f64), born: &[Born], place: &mut impl FnMut(f32) -> (Affine3A, f32)) -> (Vec<(f32, F)>, (F, F)) {
		let (flights, whole) = legs(runs, until, born, !rest, place);
		if !rest {
			return (flights, (whole, F::NONE));
		}
		let Run { from, time, forces: (_, drag, _), .. } = runs[0];
		let (seconds, frame) = ((until.1 - time).max(0.0), place(from).0);
		let [whole, pulled] = [F::under(None, drag, seconds), F::pulled(drag, seconds)].map(|flight| carried(flight, (from, frame), until.0, place));
		(flights, (whole, pulled))
	}
}

/// The point `index` of `points` between 0 and 1, closer together towards both ends (Chebyshev's).
fn point(index: usize, points: usize) -> f64 {
	0.5 - 0.5 * (std::f64::consts::PI * index as f64 / (points - 1) as f64).cos()
}

/// Which share of the greatest TimeScale the point `index` of `points` stands for.
fn share(index: usize, points: usize) -> f64 {
	point(index, points).powi(if points == SCALES[0].0 { SCALES[0].1 } else { SCALES[1].1 })
}

/// The flight by `scale`, a share of the greatest TimeScale, from those worked out for the [`SCALES`]: the polynomial through all of them.
fn read(by: &[Ungrown], scale: f64) -> Ungrown {
	let points = by.len();
	let power = if points == SCALES[0].0 { SCALES[0].1 } else { SCALES[1].1 };
	let scale = scale.clamp(0.0, 1.0);
	let at = scale.powf(1.0 / f64::from(power));
	if let Some(index) = (0..points).find(|&index| (point(index, points) - at).abs() < 1e-12) {
		return by[index];
	}
	let weight = |index: usize| {
		let sign = if index.is_multiple_of(2) { 1.0 } else { -1.0 };
		sign * if index == 0 || index == points - 1 { 0.5 } else { 1.0 } / (at - point(index, points))
	};
	let all: f64 = (0..points).map(weight).sum();
	Ungrown::between(by, scale, |index| weight(index) / all)
}

/// Leaves out the `runs` that nothing comes of: the emitter's clock stands still all through them, and LockedToPart is what it was before. How its
/// clock goes is known `until` a moment, and it can have gone on after that. `physics`: when physics took the part that it was on at a moment. Where
/// that isn't the same at both ends, a run takes its particles along another way than one over all of that time.
pub(super) fn merge(runs: &mut Vec<Run>, until: f32, physics: impl Fn(f32) -> f32) {
	let mut kept = 1;
	for index in 1..runs.len() {
		let run = runs[index];
		let turns = |next: &Run| run.forces.2 && {
			let (from, to) = (physics(run.from), physics(next.from));
			from != to && from.min(to) < run.from
		};
		let goes = |next: &Run| next.from > until + 1e-6 || next.time > run.time || turns(next);
		if runs.get(index + 1).is_none_or(goes) || run.forces.2 != runs[kept - 1].forces.2 {
			runs[kept] = run;
			kept += 1;
		}
	}
	runs.truncate(kept);
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The flight that a [`Gap`] gives for a TimeScale is the one worked out for it: that of a particle at 50 studs/s through 30 seconds in which the
	/// Acceleration changes every eighth of a second, taken in by three sweeps, to about a thousandth of a stud, by each of 201 TimeScales up to
	/// the one that makes 20 seconds of them, as long as a particle lives.
	#[test]
	fn a_gap_gives_the_flight_by_any_time_scale() {
		let mut place = |_: f32| (Affine3A::IDENTITY, f32::INFINITY);
		let wind = Vec3::new(0.0, 0.0, 9.0);
		for (drag, most) in [(0.0, 1e-4), (0.5, 3e-5), (20.0, 3e-5), (100.0, 1e-3)] {
			let runs = |scale: f64| (0..240u16).map(|index| {
				let from = f32::from(index) / 8.0;
				let acceleration = [Vec3::new(100.0, 0.0, 0.0), Vec3::new(-60.0, 80.0, 0.0), Vec3::new(0.0, -100.0, 0.0)][usize::from(index) % 3];
				Run { from, set: from, time: f64::from(from) * scale, forces: (acceleration, drag, false), locked_before: false }
			}).collect::<Vec<_>>();
			let mut gap = Gap::new(0.0, None);
			for (first, last) in [(0, 100), (100, 170), (170, 240)] {
				gap.go_on(&runs(0.0)[first..last], false, (last as f32 / 8.0, 0.0), &[], &mut place);
			}
			for index in 0..=200u16 {
				let scale = f64::from(index) / 200.0 * 20.0 / 30.0;
				let whole = legs(&runs(scale), (30.0, 30.0 * scale), &[], true, &mut place).1;
				let [(at, velocity), (at_whole, velocity_whole)] = [gap.through(0.0, Flight::NONE, Some(scale)), whole].map(|flight: Flight| flight.in_wind(wind).of(Vec3::ZERO, Vec3::new(50.0, 0.0, 0.0)));
				assert!(at.distance(at_whole) <= most + 3e-7 * at_whole.length() && velocity.distance(velocity_whole) <= most + 3e-7 * velocity_whole.length(), "a Drag of {drag}, a TimeScale of {scale}: {at} at {velocity} and not {at_whole} at {velocity_whole}");
			}
		}
	}

	/// The same where a negative Drag has the flights grow, by up to 2^1900 at the greatest TimeScale: whatever stays within a billion studs, a [`Gap`]
	/// gives to the share told beside each case. Also with a Drag that turns around halfway, where all of the time is one piece, where nothing pulls, with
	/// a part that takes them along and turns, and for those emitted on the way.
	#[test]
	fn a_gap_gives_a_flight_that_grows_by_any_time_scale() {
		let still = |_: f32| (Affine3A::IDENTITY, f32::INFINITY);
		let goes = |at: f32| (Affine3A::from_rotation_translation(glam::Quat::from_rotation_y(at * 0.1), Vec3::new(at * 3.0, (at * 0.5).sin() * 20.0, 7.0)), f32::INFINITY);
		let wind = Vec3::new(0.0, 0.0, 9.0);
		let mut wrong = Vec::new();
		// (the Drag in the first and the second half, how long a piece is, how much it is pulled, whether its part takes it along, and how far off it may be, for each stud)
		for ((first, second), piece, pull, locked, may) in [
			((-0.5, -0.5), 0.125, 1.0, false, 1e-6), ((-20.0, -20.0), 0.125, 1.0, false, 4e-6), ((-60.0, -60.0), 0.125, 1.0, false, 3e-5), ((-100.0, -100.0), 0.125, 1.0, false, 1e-4),
			((60.0, -60.0), 0.125, 1.0, false, 3e-5), ((-60.0, 60.0), 0.125, 1.0, false, 2e-4), ((1.0, -60.0), 0.125, 1.0, false, 3e-5), ((0.0, -60.0), 0.125, 1.0, false, 3e-5),
			((-60.0, -60.0), 30.0, 1.0, false, 3e-5), ((-60.0, -60.0), 0.125, 0.0, false, 1e-5), ((-60.0, 60.0), 0.125, 0.0, true, 1e-5),
			((-0.5, -0.5), 0.125, 1.0, true, 1e-6), ((-60.0, -60.0), 0.125, 1.0, true, 3e-5), ((20.0, -20.0), 0.125, 1.0, true, 4e-6),
		] {
			let count = (30.0 / piece) as usize;
			let runs = |scale: f64| (0..count).map(|index| {
				let from = index as f32 * piece;
				let acceleration = [Vec3::new(100.0, 0.0, 0.0), Vec3::new(-60.0, 80.0, 0.0), Vec3::new(0.0, -100.0, 0.0)][index % 3] * pull;
				Run { from, set: from, time: f64::from(from) * scale, forces: (acceleration, if index < count.div_ceil(2) { first } else { second }, locked), locked_before: locked }
			}).collect::<Vec<_>>();
			let mut place = |at: f32| if locked { goes(at) } else { still(at) };
			// (one at a change, one between two)
			let born = |scale: f64| [20.3f32, 16.0].map(|at| (at, f64::from(at) * scale, if locked { goes(at).0 } else { still(at).0 }));
			let mut gap = Gap::new(0.0, None);
			let mut from = 0;
			for (to, born) in [(count * 5 / 12, &[][..]), (count * 17 / 24, &born(0.0)[..]), (count, &[][..])] {
				if to > from {
					gap.go_on(&runs(0.0)[from..to], false, (to as f32 * piece, 0.0), born, &mut place);
				}
				from = to;
			}
			let (mut numbers, mut most) = (0, [(0.0f64, 0.0, 0.0, glam::DVec3::ZERO); 2]);
			for index in 0..=200u16 {
				// (closer together where they are small)
				let scale = (f64::from(index) / 200.0).powi(3) * 20.0 / 30.0;
				let (late, whole): (Vec<(f32, Flight)>, Flight) = legs(&runs(scale), (30.0, 30.0 * scale), &born(scale), true, &mut place);
				for (at, whole) in late.into_iter().filter(|_| count > 1).chain([(0.0, whole)]) {
					let flight = gap.through(at, Flight::NONE, Some(scale));
					for velocity in [Vec3::ZERO, Vec3::new(50.0, 0.0, 0.0)] {
						let [seen, whole] = [flight, whole].map(|flight| flight.in_wind(wind).of(Vec3::new(1.0, 2.0, 3.0), velocity));
						for (seen, whole) in [(seen.0, whole.0), (seen.1, whole.1)] {
							let (seen, whole) = (seen.as_dvec3(), whole.as_dvec3());
							if whole.length() <= 1e9 {
								numbers += 1;
								let apart = seen.distance(whole) / whole.length().max(1.0);
								let most = &mut most[usize::from(at > 0.0)];
								if apart.is_nan() || apart > most.0 {
									*most = (if apart.is_nan() { f64::INFINITY } else { apart }, scale, at, whole);
								}
							}
						}
					}
				}
			}
			if most[0].0.max(most[1].0) > may || numbers < 200 {
				wrong.push((first, second, piece, pull, locked, most, numbers));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}
}
