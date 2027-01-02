//! The shadow maps of the lights with Shadows that a frame draws again (client 0.751; notes/cost.md "Shadows in motion").
//!
//! - A light has a map for each way it shines, six for a PointLight: a square pyramid that ends at its Range ([`Way`]).
//! - A light that changed, or that the view meets for the first time, has all of them drawn; else those that the box of a changed group
//!   ([`super::groups`]) reaches, as it is or as it was. A map due out of the view or beyond [`FARTHEST`] waits for the light to come back.
//! - A PointLight or SpotLight hidden by the view waits too ([`Lamp::test`], [`Own::shows`]).
//! - A frame draws the maps of [`MOST`] lights. Where more are due they take turns, the near ones and those amid the view more often
//!   ([`Lamp::rank`]).
//! - A PointLight takes in the groups whose box comes within its Range as a ball, and of those the single parts that a pyramid holds.
//! - A map that meets the boxes of enough groups at rest ([`COPIED`]) keeps a copy of those and draws the recent groups over it. As a group comes
//!   to rest or stirs again, those at rest are drawn once more.
//! - A map takes a draw for each mesh and look, one for a Humanoid's model, and two that blur it.
//! - It costs the client's CPU by the groups whose box it meets, casting or not, copied or not, a little by their parts and by what stands near the light
//!   without being met ([`NEAR`]), and next to nothing by its draws; and a light that is due and waits its turn costs some too ([`Lit`]).
//! - A light's maps have one of three sizes, by how large what it lights looks ([`Lamp::looks`], [`Size`]): the smaller the maps, the larger a
//!   caster has to be and the coarser a mesh is drawn. When their size changes all of them are drawn again, and what
//!   rests stays at rest.

use std::collections::{HashMap, HashSet};

use glam::Vec3;

use super::groups::{Caster, FRAME, Groups, rested};
use super::{Bounds, Lit, View, hashed};
use crate::cost::Count;
use crate::scene::{LightKind, Scene};

/// The draws that blur a map, an empty one too, and the one that copies what rests into it.
const BLUR: Count = Count { draws: 2, triangles: 4 };
const COPY: Count = Count { draws: 1, triangles: 1 };
/// The most lights whose maps one frame draws again.
const MOST: usize = 8;
/// How near a light a group's box comes for its parts and emitters to count for each of the light's maps (client 0.751: those at 64 studs do, and in one
/// fit of 32 readings the ones within 128 tell as much as those within 512).
pub(super) const NEAR: f32 = 128.0;
/// How far beyond its Range a light's maps are still drawn (Range 12: 608 studs off, not 614; Range 50: 645, not 655).
const FARTHEST: f32 = 600.0;
/// Frames still drawing a light after a wall covers it (client 0.751 drew three frames in six of eight trials, two in the others).
const AFTER_COVER: u8 = 3;
/// The tangent of half the angle of each way of a PointLight (by a game's three lamps drawn one at a time: what needs 1.0525 is held, what needs
/// 1.0564 isn't).
const WIDE: f32 = 1.053;
/// The groups at rest whose box a map meets, casters of theirs in it or not, that have it copied.
const COPIED: usize = 3;
/// The frames that a light due since this one counts as having waited.
const HEAD: f64 = 1.25;
/// The steps in which it matters how large a light looks: shares of half the view's width.
const STEP: f32 = 0.08;
/// How many of them a light needs for the largest maps, and for the middle ones.
const LARGEST: i32 = 6;
const MIDDLE: i32 = 3;
/// How many steps larger than at its smallest a light has to look before its maps grow again.
const GROWS: i32 = 2;
/// The longest side a caster needs in a PointLight's maps of each size, for each stud it is away: some texels of theirs.
const LEAST: [f32; 3] = [0.0060, 0.0088, 0.0186];

/// A light with Shadows.
pub(super) struct Lamp {
	/// Which it is: its path, and its number among those of that path.
	key: u64,
	/// Its place and turn, and all that is set on it.
	state: u64,
	kind: LightKind,
	place: Vec3,
	range: f32,
	/// Whether the depth buffer hid the whole box of what it lights.
	covered: bool,
	/// Six for a PointLight, one for the others.
	ways: Vec<Way>,
}

/// One way a light shines: a square pyramid, a flat end at its Range.
struct Way {
	along: Vec3,
	/// The two axes of its square.
	across: [Vec3; 2],
	/// The tangent of half its angle.
	wide: f32,
	/// Half its width where it starts: for a SurfaceLight half the longest side of its face, both ways.
	foot: f32,
	/// Half the sides of a SurfaceLight's face.
	sides: [f32; 2],
}

impl Way {
	fn new(along: Vec3, wide: f32, foot: f32) -> Self {
		let up = if along.y.abs() > 0.7 { Vec3::Z } else { Vec3::Y };
		let side = along.cross(up).normalize_or_zero();
		Way { along, across: [side, side.cross(along)], wide, foot, sides: [0.0; 2] }
	}
}

impl Lamp {
	/// The lights of `scene` that cast shadows.
	pub fn all(scene: &Scene) -> Vec<Self> {
		let mut known: HashMap<&str, u32> = HashMap::new();
		let lit = scene.lights.iter().filter(|light| light.shadows && light.range > 0.0 && light.brightness > 0.0 && light.color != Vec3::ZERO);
		let mut points = HashSet::new();
		lit.filter_map(|light| {
			let count = known.entry(&light.path).or_default();
			*count += 1;
			// Count occurrences before sharing maps, so a later lamp of the same path keeps its key.
			let lamp = Lamp::of(light);
			if light.kind == LightKind::Point && !points.insert(lamp.state) {
				return None;
			}
			Some(Lamp { key: hashed(&(&light.path, *count)), ..lamp })
		})
		.collect()
	}

	fn of(light: &crate::scene::Light) -> Self {
		let turn = light.cframe.matrix3;
		// Enum.NormalId: Right, Top, Back, Left, Bottom, Front
		let way = match light.face {
			0 => turn.x_axis,
			1 => turn.y_axis,
			2 => turn.z_axis,
			3 => -turn.x_axis,
			4 => -turn.y_axis,
			_ => -turn.z_axis,
		};
		let along = Vec3::from(way).normalize_or_zero();
		let mut place = Vec3::from(light.cframe.translation);
		let (mut foot, mut sides) = (0.0, [0.0; 2]);
		if light.kind == LightKind::Surface {
			// (from the middle of its face; one of 8 x 2 starts as wide both ways)
			let axis = light.face.min(5) as usize % 3;
			let mut size = light.part_size.abs();
			place += along * (size[axis] * 0.5);
			size[axis] = 0.0;
			foot = size.max_element() * 0.5;
			sides = [size[(axis + 1) % 3] * 0.5, size[(axis + 2) % 3] * 0.5];
		}
		let ways = if light.kind == LightKind::Point {
			Vec3::AXES.into_iter().flat_map(|axis| [axis, -axis]).map(|axis| Way::new(axis, WIDE, 0.0)).collect()
		} else {
			vec![Way { sides, ..Way::new(along, (light.angle.clamp(0.0, 170.0).to_radians() * 0.5).tan(), foot) }]
		};
		let bits = light.cframe.to_cols_array().map(f32::to_bits);
		let looks = [light.range, light.angle, light.brightness, light.color.x, light.color.y, light.color.z].map(f32::to_bits);
		let size = (light.kind == LightKind::Surface).then(|| light.part_size.abs().to_array().map(f32::to_bits));
		let state = hashed(&(std::mem::discriminant(&light.kind), bits, looks, light.face, size));
		Lamp { key: 0, state, kind: light.kind, place, range: light.range, covered: false, ways }
	}

	/// What a light that shines one way has of `value`; a PointLight none.
	fn cone<T>(&self, value: impl Fn(&Way) -> T) -> Option<T> {
		if let [way] = &self.ways[..] { Some(value(way)) } else { None }
	}

	/// Whether its maps are drawn in a view at all.
	fn seen(&self, view: &View) -> bool {
		view.sees_ball(self.place, self.range + self.cone(|way| way.foot).unwrap_or(0.0)) && self.place.distance(view.eye) - self.range < FARTHEST
	}

	/// The middle and half sides of the box round the light, along the cone's axes where it has one.
	fn extent(&self) -> (Vec3, Vec3) {
		self.cone(|way| {
			let side = self.range * way.wide / way.wide.hypot(1.0);
			(self.place + way.along * (self.range * 0.5), Vec3::new(side + way.sides[0], side + way.sides[1], self.range * 0.5))
		})
		.unwrap_or((self.place, Vec3::splat(self.range)))
	}

	/// A wall that leaves a PointLight's box peeking out can hide a SpotLight at the same place. Estimate it by the box used for map size.
	pub(super) fn test(&mut self, view: &View, culler: &crate::cost::cull::Culler) {
		self.covered = false;
		if self.kind == LightKind::Surface || !self.seen(view) {
			return;
		}
		let (middle, half) = self.extent();
		let bounds = self.cone(|way| {
			let frame = glam::Affine3A::from_cols(way.across[0].into(), way.across[1].into(), way.along.into(), middle.into());
			crate::cost::world_box(&frame, half * 2.0)
		})
		.unwrap_or((middle - half, middle + half));
		self.covered = !culler.visible(bounds);
	}

	/// Whether a box comes within `reach` of it.
	fn nears(&self, (low, high): Bounds, reach: f32) -> bool {
		self.place.distance_squared(self.place.clamp(low, high)) < reach * reach
	}

	/// Whether a group's box is one it looks at.
	fn meets(&self, bounds: Bounds) -> bool {
		self.ways.len() == 1 || self.nears(bounds, self.range)
	}

	/// Whether a box reaches into the map of one way. (It is looked at by each plane of the pyramid, so a large one beside its tip counts too.)
	fn holds(&self, way: &Way, (low, high): Bounds) -> bool {
		let (middle, half) = ((low + high) * 0.5 - self.place, (high - low) * 0.5);
		let within = |plane: Vec3, off: f32| middle.dot(plane) + half.dot(plane.abs()) + off > 0.0;
		within(way.along, 0.0) && within(-way.along, self.range) && way.across.iter().all(|&side| [side, -side].iter().all(|&side| within(way.along * way.wide - side, way.foot)))
	}

	fn casts(&self, way: &Way, caster: &Caster, least: f32) -> bool {
		caster.longest >= least * self.place.distance((caster.bounds.0 + caster.bounds.1) * 0.5) && self.holds(way, caster.bounds)
	}

	/// How soon its turn comes round, by its distance and how far off the view's middle it is. (Its Range and Brightness have no part in it.)
	fn rank(&self, view: &View) -> f64 {
		let to = self.place - view.eye;
		let far = to.length().max(1.0);
		let off = (to.dot(view.look) / far).clamp(-1.0, 1.0).acos().to_degrees();
		1.0 / (f64::from(far).powf(1.35) * (0.53 + f64::from(off) / 30.0))
	}

	/// How large what it lights looks, in [`STEP`]s: half the diagonal of the box round its ball, or along a cone round that (wider by a SurfaceLight's
	/// face), over how deep the middle of the box lies in the view.
	fn looks(&self, view: &View) -> i32 {
		let (middle, half) = self.extent();
		let depth = (middle - view.eye).dot(view.look).max(1e-3);
		(half.length() / (depth * view.wide * STEP) + 1e-4).min(1e6) as i32
	}

	/// The longest side a caster needs in its maps, for each stud it is away: more in small ones and in that of a wide cone.
	fn least(&self, size: usize) -> f32 {
		LEAST[size] * self.cone(|way| way.wide / WIDE).unwrap_or(1.0)
	}
}

/// The share of the frames in which each light is drawn, of those due in every one: all in all of them up to [`MOST`]; of more, a frame takes
/// those that lead by their rank times the frames they have waited, and [`HEAD`].
fn turns(ranks: &[f64]) -> Vec<f64> {
	if ranks.len() <= MOST {
		return vec![1.0; ranks.len()];
	}
	// (a light comes up each time it reaches a score, the same for all: the one at which they fill a frame)
	let share = |score: f64, rank: f64| 1.0 / (score / rank - HEAD).max(1.0);
	let (mut low, mut high) = (0.0, ranks.iter().copied().fold(0.0, f64::max) * (ranks.len() as f64 + HEAD));
	for _ in 0..60 {
		let middle = (low + high) * 0.5;
		if ranks.iter().map(|&rank| share(middle, rank)).sum::<f64>() > MOST as f64 {
			low = middle;
		} else {
			high = middle;
		}
	}
	ranks.iter().map(|&rank| share(high, rank)).collect()
}

/// What the lights' maps keep from the frames before, over a timeline.
#[derive(Default)]
pub(super) struct Held {
	pub(super) focus: Option<Vec3>,
	groups: HashMap<u64, Kept>,
	lamps: HashMap<u64, Own>,
	/// The frame drawn last.
	at: Option<f32>,
	/// What its maps went through.
	pub lit: Lit,
}

struct Kept {
	state: u64,
	/// When the group came into the world. That counts as a change in the following frame too.
	came: f32,
	/// When any of it changed last, and when before that.
	changed: f32,
	earlier: f32,
}

impl Kept {
	/// Whether it is at rest for a light drawn first at `since`: in the frame at `at` seconds, and in the one before.
	fn rests(&self, since: f32, at: f32) -> [bool; 2] {
		let was = if self.changed == at { self.earlier } else { self.changed };
		let since = since.max(self.came + FRAME);
		[(self.changed, at), (was, at - FRAME)].map(|(changed, at)| rested(at, changed.max(since)))
	}
}

/// How large a light's maps are.
#[derive(Clone, Copy)]
struct Size {
	/// 0 the largest: how many levels coarser they draw a mesh.
	size: usize,
	/// How large the light looked when they came to it, or since then at its smallest.
	looked: i32,
}

impl Size {
	fn of(looks: i32) -> Self {
		Size { size: if looks >= LARGEST { 0 } else if looks >= MIDDLE { 1 } else { 2 }, looked: looks }
	}

	/// Whether they change as the light looks now: smaller at once, larger only from [`GROWS`] steps above its smallest on.
	fn changes(&mut self, looks: i32) -> bool {
		let next = Size::of(looks);
		let changes = next.size > self.size || next.size < self.size && looks >= self.looked + GROWS;
		if changes {
			*self = next;
		}
		self.looked = self.looked.min(looks);
		changes
	}
}

/// A light that the view met.
struct Own {
	kind: LightKind,
	state: u64,
	size: Size,
	/// When it was drawn first as it is.
	since: f32,
	copies: Vec<MapCopy>,
	/// Which maps are due, and for how many frames.
	due: Vec<bool>,
	waited: u32,
	/// Updates since meeting the lamp, including quiet ones. Brightness changes keep this clock.
	age: u8,
	unserved: bool,
	/// How many more frames can draw the light without another clear view of its box.
	left: u8,
}

impl Own {
	/// A clear view takes effect next frame. One already hidden stays hidden on a turn away and back.
	fn shows(&mut self, lamp: &Lamp, view: &View, gap: bool) -> bool {
		if !lamp.seen(view) {
			// A light that left while visible can draw once as it comes back behind cover.
			self.left = self.left.min(1);
			return false;
		}
		let shows = if gap { !lamp.covered } else { self.left > 0 };
		self.left = if !lamp.covered { AFTER_COVER } else if gap { 0 } else { self.left.saturating_sub(1) };
		shows
	}
}

/// What a map holds of the groups at rest, or of the others.
#[derive(Default)]
struct Layer {
	/// Those with anything that casts whose box the map meets.
	groups: HashSet<u64>,
	/// All whose box it meets, casting or not, and their parts.
	met: u64,
	parts: u64,
	batches: HashSet<u64>,
	triangles: u64,
}

impl Layer {
	/// The groups in it, as one number.
	fn told(&self) -> u64 {
		self.groups.iter().fold(0, |told, group| told.wrapping_add(*group))
	}

	fn count(&self) -> Count {
		Count { draws: self.batches.len() as u64, triangles: self.triangles }
	}
}

/// After a gap, infer the previous copy only on faces that have not been invalidated.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MapCopy {
	Unknown,
	Empty,
	Groups(u64),
}

fn copies(maps: &[[Layer; 2]]) -> impl Iterator<Item = MapCopy> {
	maps.iter().map(|[resting, _]| if resting.groups.len() >= COPIED { MapCopy::Groups(resting.told()) } else { MapCopy::Empty })
}

/// A changed caster span, or an unchanged one whose neighboring box changed.
/// Only the latter can change a resting copy without changing the group's key or age.
struct ChangedEdge<'a> {
	casters: &'a [Caster],
	range_box: Bounds,
	previous: Option<Bounds>,
}

fn changed_edges<'a>(now: &'a Groups, before: &'a Groups) -> Vec<ChangedEdge<'a>> {
	let mut changed = Vec::new();
	for (here, there, current) in [(now, before, true), (before, now, false)] {
		for (key, group) in &here.0 {
			if group.edges.is_empty() {
				continue;
			}
			let same = there.0.get(key).is_some_and(|other| other.state == group.state);
			if same && !current {
				continue;
			}
			for edge in &group.edges {
				let range_box = edge.bounds(group, here);
				// A sparse previous frame may have no caster spans. Use the same
				// part with the previous neighbor when its own group did not change.
				let previous = same.then(|| edge.bounds(group, there));
				if previous != Some(range_box) {
					changed.push(ChangedEdge { casters: &group.casters[edge.casters.clone()], range_box, previous });
				}
			}
		}
	}
	changed
}

impl ChangedEdge<'_> {
	fn stir(&self, lamp: &Lamp, own: &mut Own) {
		if lamp.meets(self.range_box) == self.previous.is_some_and(|bounds| lamp.meets(bounds)) {
			return;
		}
		let least = lamp.least(own.size.size);
		for (index, way) in lamp.ways.iter().enumerate() {
			if self.casters.iter().any(|caster| lamp.casts(way, caster, least)) {
				own.due[index] = true;
				if self.previous.is_some() {
					own.copies[index] = MapCopy::Empty;
				}
			}
		}
	}
}

impl Held {
	/// The maps drawn again in the frame at `at` seconds, which shows `now`, its groups and lights, in `view`; `before` and `was` are the world and the
	/// view a frame earlier.
	pub fn drawn(&mut self, now: (&Groups, &[Lamp]), before: (&Groups, &[Lamp]), view: &View, was: &View, at: f32) -> Count {
		let gap = !self.at.is_some_and(|last| at > last && at - last < 1.5 * FRAME);
		if gap {
			// (frames were left out: the maps are taken to stand as the one before drew them, and what changed in between to have been drawn then)
			let then = if self.at.is_none() { f32::NEG_INFINITY } else { at - 2.0 * FRAME };
			self.note(before.0, then);
			self.meet(before.1, was, then);
			for own in self.lamps.values_mut() {
				own.copies.fill(MapCopy::Unknown);
				own.waited = 0;
				own.unserved = false;
				own.age = 3;
				own.due.fill(false);
			}
		}
		self.at = Some(at);
		self.note(now.0, at);
		self.meet(now.1, view, at);
		let stirred: Vec<_> = now.0.changed(before.0).collect();
		let edges = if now.1.iter().any(|lamp| lamp.kind == LightKind::Point) { changed_edges(now.0, before.0) } else { Vec::new() };
		let mut due: Vec<(f64, &Lamp)> = Vec::new();
		for lamp in now.1 {
			let Some(own) = self.lamps.get_mut(&lamp.key) else { continue };
			own.age = own.age.saturating_add(1);
			// A mover can leave a map due while the camera looks away. Only lights in view wait their turn.
			if own.due.contains(&false) {
				for bounds in stirred.iter().copied().filter(|&bounds| lamp.meets(bounds)) {
					for (way, due) in lamp.ways.iter().zip(&mut own.due) {
						*due = *due || lamp.holds(way, bounds);
					}
					if !own.due.contains(&false) {
						break;
					}
				}
			}
			if lamp.kind == LightKind::Point {
				for edge in &edges {
					edge.stir(lamp, own);
				}
			}
			// Even a light with no maps due must remember whether it showed.
			if own.shows(lamp, view, gap) && own.due.contains(&true) {
				due.push(((f64::from(own.waited) + HEAD) * lamp.rank(view), lamp));
				own.waited += 1;
			}
		}
		// Each light takes one turn, however many of its maps need updating.
		// A recorded focus can be far from the camera and outside its view.
		if let Some(focus) = self.focus
			&& !gap && due.len() > MOST
		{
			for (score, lamp) in &mut due {
				let own = &self.lamps[&lamp.key];
				let distance = lamp.place.distance(focus).max(1.0);
				let bonus = own.age == 2 && lamp.looks(view) >= 2;
				// waited already includes this update.
				let head = 2.0 + f64::from(u8::from(own.unserved)) + f64::from(u8::from(bonus));
				*score = (head + f64::from(own.waited - 1)) / f64::from(distance);
			}
		}
		due.sort_by(|a, b| b.0.total_cmp(&a.0));
		// (where frames are left out a light counts by its share of them)
		let shares = if gap { turns(&due.iter().map(|(score, _)| score / HEAD).collect::<Vec<_>>()) } else { vec![1.0; due.len().min(MOST)] };
		let waiting = due.len() as f64 - shares.iter().sum::<f64>();
		let (mut draws, mut triangles, mut lit) = (0.0, 0.0, Lit { waiting, ..Lit::default() });
		for (share, (_, lamp)) in shares.into_iter().zip(due) {
			let (maps, met, copies) = self.maps(lamp, now.0, at);
			draws += share * maps.draws as f64;
			triangles += share * maps.triangles as f64;
			let each = share * met.len() as f64;
			lit.maps += each;
			lit.copies += share * copies as f64;
			for group in now.0.0.values().filter(|group| group.bounds.is_some_and(|bounds| lamp.nears(bounds, NEAR))) {
				lit.near += each * group.lively as f64;
			}
			for (groups, parts) in met {
				lit.groups += share * groups as f64;
				lit.parts += share * parts as f64;
			}
		}
		lit.draws = draws.round();
		self.lit = lit;
		Count { draws: draws.round() as u64, triangles: triangles.round() as u64 }
	}

	/// Takes note of the groups that changed since the last frame, as of `at`.
	fn note(&mut self, groups: &Groups, at: f32) {
		self.groups.retain(|key, _| groups.0.contains_key(key));
		for (&key, group) in &groups.0 {
			let kept = self.groups.entry(key).or_insert(Kept { state: group.state, came: at, changed: at, earlier: at });
			if kept.state != group.state {
				*kept = Kept { state: group.state, came: kept.came, changed: at, earlier: kept.changed };
			}
		}
	}

	/// Takes note of the lights that the view meets as they are now for the first time: all their maps are due.
	fn meet(&mut self, lamps: &[Lamp], view: &View, at: f32) {
		self.lamps.retain(|key, _| lamps.iter().any(|lamp| lamp.key == *key));
		for lamp in lamps {
			if !lamp.seen(view) {
				// A change out of view invalidates the maps even if undone before the light returns.
				if self.lamps.get(&lamp.key).is_some_and(|own| own.state != lamp.state) {
					self.lamps.remove(&lamp.key);
				}
				continue;
			}
			let looks = lamp.looks(view);
			let (size, since, waited, left, age, unserved) = match self.lamps.get_mut(&lamp.key) {
				Some(own) if own.kind == lamp.kind && own.due.len() == lamp.ways.len() => {
					let (resized, changed) = (own.size.changes(looks), own.state != lamp.state);
					if !resized && !changed {
						continue;
					}
					// (one that moved grows its maps as late as one at rest: `lamp_lod2`; what rests in one whose maps alone change size goes on resting)
					(own.size, if changed { at } else { own.since }, own.waited, own.left, own.age, own.unserved)
				}
				_ => (Size::of(looks), at, 0, 1, 0, true),
			};
			let (copies, due) = (vec![MapCopy::Empty; lamp.ways.len()], vec![true; lamp.ways.len()]);
			self.lamps.insert(lamp.key, Own { kind: lamp.kind, state: lamp.state, size, since, copies, due, waited, left, age, unserved });
		}
	}

	/// The maps of a light that are due, drawn; the groups that each of them meets, with their parts; and how many are drawn over a copy.
	fn maps(&mut self, lamp: &Lamp, groups: &Groups, at: f32) -> (Count, Vec<(u64, u64)>, u64) {
		let (mut drawn, mut met, mut copied) = (Count::default(), Vec::new(), 0);
		let Some(own) = self.lamps.get_mut(&lamp.key) else { return (drawn, met, copied) };
		let size = own.size.size;
		let least = lamp.least(size);
		// (what each map holds, by whether it is at rest; and by whether it was in the frame before, for copies not known)
		let known = !own.copies.contains(&MapCopy::Unknown);
		let mut maps: Vec<[Layer; 2]> = lamp.ways.iter().map(|_| Default::default()).collect();
		let mut were: Vec<[Layer; 2]> = lamp.ways.iter().map(|_| Default::default()).collect();
		for (&key, group) in &groups.0 {
			let Some(bounds) = group.bounds else { continue };
			let ordinary = lamp.meets(bounds);
			// A caster at an edge can be in Range by the other cell's box. Keep the
			// original group for changes and copies, and the caster box for the planes.
			let reaches = |edge: &super::groups::Edge| lamp.meets(edge.bounds(group, groups));
			if !ordinary && !group.edges.iter().any(reaches) {
				continue;
			}
			let in_range = |index: usize| {
				let at = group.edges.partition_point(|edge| edge.casters.end <= index);
				group.edges.get(at).filter(|edge| edge.casters.contains(&index)).map_or(ordinary, reaches)
			};
			let [rests, rested] = self.groups.get(&key).map_or([false; 2], |kept| kept.rests(own.since, at));
			for (index, way) in lamp.ways.iter().enumerate().filter(|(_, way)| lamp.holds(way, bounds)) {
				for (maps, rests) in [(&mut maps, rests), (&mut were, rested)].into_iter().take(if known { 1 } else { 2 }) {
					let layer = &mut maps[index][usize::from(!rests)];
					layer.met += 1;
					layer.parts += group.all;
					if group.casters.is_empty() {
						continue;
					}
					layer.groups.insert(key);
					for (i, caster) in group.casters.iter().enumerate() {
						if !lamp.casts(way, caster, least) || !in_range(i) {
							continue;
						}
						layer.batches.insert(if group.character { key } else { caster.lamp_batch });
						layer.triangles += u64::from(caster.triangles.lamps[size]);
					}
				}
			}
		}
		if !known {
			for (held, previous) in own.copies.iter_mut().zip(copies(&were)) {
				if *held == MapCopy::Unknown {
					*held = previous;
				}
			}
		}
		for (((copy, held), [resting, recent]), due) in copies(&maps).zip(&mut own.copies).zip(&maps).zip(&mut own.due) {
			if !std::mem::take(due) {
				continue;
			}
			drawn.add(BLUR.draws, BLUR.triangles);
			let recent_alone = recent.count();
			// (client 0.751: six maps in the frames that draw over copies cost no less than in those before)
			met.push((recent.met + resting.met, recent.parts + resting.parts));
			if let MapCopy::Groups(_) = copy {
				copied += 1;
				drawn.add(COPY.draws + recent_alone.draws, COPY.triangles + recent_alone.triangles);
				if copy != *held {
					let resting = resting.count();
					drawn.add(resting.draws, resting.triangles);
				}
			} else {
				drawn.add(resting.batches.union(&recent.batches).count() as u64, resting.triangles + recent.triangles);
			}
			*held = copy;
		}
		own.waited = 0;
		own.unserved = false;
		(drawn, met, copied)
	}
}

#[cfg(test)]
mod tests {
	use super::super::groups::Part;
	use super::*;
	use glam::Affine3A;
	use rbx_dom_weak::types::Ref;

	/// A light with Shadows in a part of `size`, turned to +X.
	fn light(kind: LightKind, place: Vec3, range: f32, angle: f32, size: Vec3) -> Lamp {
		let cframe = Affine3A::from_translation(place);
		Lamp::of(&crate::scene::Light { path: "Light".into(), kind, cframe, part_size: size, color: Vec3::ONE, brightness: 1.0, range, angle, face: 0, shadows: true, placed: false })
	}

	fn cube(middle: Vec3, side: f32) -> Bounds {
		(middle - side * 0.5, middle + side * 0.5)
	}

	fn ways(lamp: &Lamp, bounds: Bounds) -> usize {
		lamp.ways.iter().filter(|way| lamp.holds(way, bounds)).count()
	}

	/// The probes' view: along -Z from `eye`, FieldOfView 70, 16:9.
	fn view(eye: Vec3) -> View {
		let camera = crate::render::camera::CameraSpec::LookAt { eye: eye.into(), target: (eye - Vec3::Z).into(), fov: 70.0 }.place(None, 1280, 720);
		View::of(&camera, 1280.0 / 720.0)
	}

	fn block(referent: Ref, middle: Vec3, size: Vec3, casts: bool) -> Part {
		let bounds = (middle - size * 0.5, middle + size * 0.5);
		let cell = crate::lod::group_cell(middle).unwrap();
		let state = hashed(&(middle.to_array().map(f32::to_bits), size.to_array().map(f32::to_bits), casts));
		let caster = Caster { bounds, diagonal: size.length(), longest: size.max_element(), batch: 0, lamp_batch: 0, triangles: super::super::MapTriangles::fixed(12) };
		Part { referent, rig: None, cell, bounds, state, shown: casts, look: None, casters: casts.then_some(caster).into_iter().collect() }
	}

	#[test]
	fn replacing_a_lamp_at_the_same_path_rebuilds_its_maps() {
		let (mut held, groups, mut changed) = (Held::default(), Groups::default(), Groups::default());
		changed.take(block(Ref::new(), -Vec3::Z * 22.0, Vec3::ONE, false));
		let view = view(Vec3::Z * 20.0);
		let make = |kind| [Lamp::of(&crate::scene::Light { kind, range: 40.0, ..point_at(Vec3::ZERO) })];
		let (spot, point, surface) = (make(LightKind::Spot), make(LightKind::Point), make(LightKind::Surface));
		let full = Count { draws: 12, triangles: 24 };
		held.drawn((&groups, &spot), (&groups, &[]), &view, &view, 0.0);
		assert_eq!(held.drawn((&groups, &point), (&groups, &spot), &view, &view, FRAME), full);
		assert_eq!(held.drawn((&groups, &point), (&groups, &point), &view, &view, 2.0 * FRAME), Count::default());
		assert_eq!(held.drawn((&changed, &point), (&groups, &point), &view, &view, 3.0 * FRAME), BLUR);
		assert_eq!(held.drawn((&changed, &spot), (&changed, &point), &view, &view, 4.0 * FRAME), BLUR);
		assert_eq!(held.lamps[&0].due.len(), 1);
		assert_eq!(held.drawn((&changed, &surface), (&changed, &spot), &view, &view, 5.0 * FRAME), BLUR);
		assert_eq!(held.drawn((&changed, &surface), (&changed, &surface), &view, &view, 6.0 * FRAME), Count::default());
	}

	#[test]
	fn a_surface_follows_its_holder_even_when_neither_box_reaches_the_new_map() {
		let (place, holder) = (Vec3::splat(10.0), Ref::new());
		let view = view(place + Vec3::Z * 20.0);
		let make = |kind, x| light(kind, place, 40.0, 90.0, Vec3::new(x, 2.0, 2.0));
		for kind in [LightKind::Point, LightKind::Spot] {
			assert_eq!(make(kind, 2.0).state, make(kind, 4.0).state);
		}
		let (mut held, mut old, mut new) = (Held::default(), Groups::default(), Groups::default());
		old.take(block(holder, place, Vec3::splat(2.0), false));
		new.take(block(holder, place, Vec3::new(4.0, 2.0, 2.0), false));
		let (small, big) = ([make(LightKind::Surface, 2.0)], [make(LightKind::Surface, 4.0)]);
		assert_eq!(big[0].place.x, 12.0);
		assert_eq!(big[0].state, make(LightKind::Surface, -4.0).state);
		held.drawn((&old, &small), (&old, &[]), &view, &view, 0.0);
		assert_eq!(held.drawn((&new, &big), (&old, &small), &view, &view, FRAME), BLUR);
		assert_eq!(held.lamps[&0].since, FRAME);
		assert_eq!(held.drawn((&new, &big), (&new, &big), &view, &view, 2.0 * FRAME), Count::default());
	}

	#[test]
	fn a_change_undone_out_of_view_still_invalidates_the_lamp() {
		let (mut held, groups) = (Held::default(), Groups::default());
		let (here, away) = (view(Vec3::Z * 20.0), view(Vec3::Z * 640.0));
		let a = [Lamp::of(&crate::scene::Light { range: 40.0, ..point_at(Vec3::ZERO) })];
		let b = [Lamp::of(&crate::scene::Light { range: 40.0, brightness: 2.0, ..point_at(Vec3::ZERO) })];
		held.drawn((&groups, &a), (&groups, &[]), &here, &here, 0.0);
		assert_eq!(held.drawn((&groups, &b), (&groups, &a), &away, &here, FRAME), Count::default());
		assert_eq!(held.drawn((&groups, &a), (&groups, &b), &here, &away, 2.0 * FRAME), Count { draws: 12, triangles: 24 });
	}

	#[test]
	fn an_edge_caster_stirs_just_its_own_face_when_it_starts_or_stops_casting() {
		let (place, holder, part) = (Vec3::splat(10.0), Ref::new(), Ref::new());
		let view = view(place + Vec3::Z * 20.0);
		let lamp = [light(LightKind::Point, place, 10.0, 90.0, Vec3::ONE)];
		let groups = |x, casts| {
			let mut groups = Groups::default();
			groups.take(block(holder, place, Vec3::ONE, false));
			groups.take(block(part, Vec3::new(x, 18.0, 10.0), Vec3::ONE, casts));
			groups
		};
		for (x, extra) in [(-0.02, 0), (-0.01, 1)] {
			let (mut held, on, off) = (Held::default(), groups(x, true), groups(x, false));
			let first = held.drawn((&on, &lamp), (&on, &[]), &view, &view, 0.0);
			assert_eq!(first, Count { draws: 12 + extra, triangles: 24 + 12 * extra });
			let mut step = |at, now, was| held.drawn((now, &lamp), (was, &lamp), &view, &view, FRAME * at);
			assert_eq!(step(1.0, &on, &on), Count::default());
			assert_eq!(step(2.0, &off, &on), Count { draws: 2 * extra, triangles: 4 * extra });
			assert_eq!(step(3.0, &off, &off), Count::default());
			assert_eq!(step(4.0, &on, &off), Count { draws: 3 * extra, triangles: 16 * extra });
			assert_eq!(step(5.0, &on, &on), Count::default());
			// A synthesized previous frame has the same part states but no caster analysis.
			let mut sparse = groups(x, true);
			for group in sparse.0.values_mut() {
				group.edges.clear();
				group.casters.clear();
			}
			assert_eq!(step(8.0, &on, &sparse), Count::default());
		}
	}

	#[test]
	fn a_neighbor_can_change_one_edge_caster_in_a_resting_copy() {
		let place = Vec3::splat(10.0);
		let view = view(place + Vec3::Z * 20.0);
		let lamp = [light(LightKind::Point, place, 10.0, 90.0, Vec3::ONE)];
		let refs = [(); 6].map(|_| Ref::new());
		let scene = |x| {
			let mut groups = Groups::default();
			// Neither ordinary box comes within Range. The neighbor admits
			// the lower caster both times, the higher one only at x = 3.
			groups.take(block(refs[0], Vec3::new(x, 18.0, 30.0), Vec3::ONE, false));
			groups.take(block(refs[1], Vec3::new(-0.01, 14.0, 10.0), Vec3::ONE, true));
			groups.take(block(refs[2], Vec3::new(-0.01, 18.0, 10.0), Vec3::ONE, true));
			for &id in &refs[3..] {
				let mut part = block(id, place - Vec3::X * 5.0, Vec3::ONE, true);
				part.rig = Some(id);
				groups.take(part);
			}
			groups
		};
		let (mut held, one, two) = (Held::default(), scene(2.0), scene(3.0));
		held.drawn((&one, &lamp), (&one, &lamp), &view, &view, 0.0);
		// At rest the copy contains the same four groups, but one more cube.
		assert_eq!(held.drawn((&two, &lamp), (&one, &lamp), &view, &view, FRAME), Count { draws: 7, triangles: 65 });
		assert_eq!(held.drawn((&one, &lamp), (&two, &lamp), &view, &view, 2.0 * FRAME), Count { draws: 7, triangles: 53 });
		assert_eq!(held.drawn((&one, &lamp), (&one, &lamp), &view, &view, 3.0 * FRAME), Count::default());
	}

	#[test]
	fn a_point_light_is_drawn_for_a_box_within_its_ball_the_ways_it_reaches() {
		let lamp = light(LightKind::Point, Vec3::ZERO, 12.0, 0.0, Vec3::ZERO);
		// (client 0.751, a part of 1 moving by a lamp of Range 12: 2, 4 and 6 draws of blur, then none)
		for (middle, drawn) in [((9.0, 6.0, 0.0), 1), ((9.0, 8.0, 0.0), 2), ((7.0, 7.0, 7.0), 3), ((9.0, 9.0, 0.0), 0), ((8.0, 8.0, 8.0), 0)] {
			let bounds = cube(middle.into(), 1.0);
			assert_eq!(if lamp.meets(bounds) { ways(&lamp, bounds) } else { 0 }, drawn, "{middle:?}");
		}
		// (what the maps held of single blocks: how many of the six)
		let slab = |x: f32, side: f32| (Vec3::new(x - side * 0.5, -4.5, side * -0.5), Vec3::new(x + side * 0.5, -3.5, side * 0.5));
		for (bounds, held) in [
			(cube(Vec3::new(6.0, 6.0, 0.0), 1.0), 2),
			(cube(Vec3::new(6.0, 4.6, 0.0), 1.0), 1),
			(slab(0.0, 14.0), 5),
			(slab(0.0, 6.0), 1),
			(cube(Vec3::X * 25.0, 40.0), 5),
			(slab(0.0, 100.0), 5),
			(slab(40.0, 100.0), 5),
		] {
			assert_eq!(ways(&lamp, bounds), held, "{bounds:?}");
		}
		// a column beyond its Range is in the maps above and below it all the same, once its group's box comes within it
		let column = (Vec3::new(29.0, -100.0, -1.0), Vec3::new(31.0, 100.0, 1.0));
		assert_eq!((lamp.meets(column), ways(&lamp, column)), (false, 2));
	}

	#[test]
	fn a_caster_at_a_cell_edge_reaches_the_lamps_by_its_group_then_by_its_own_box() {
		// Client 0.751, eight unseen holders and one caster. Switching CastShadow on
		// added six draws in total. Turning off seven lamps left their holders in place.
		let lights = [
			(15.95, -33.892, 24.149, 40.0, 1),
			(37.0, 18.8, -26.0, 43.0, 1),
			(15.95, -33.892, -25.851, 40.0, 0),
			(-6.0, 18.8, 38.0, 43.0, 1),
			(-41.05, -33.892, 24.149, 40.0, 0),
			(-6.0, 18.8, -26.0, 43.0, 1),
			(37.0, 18.8, 38.0, 43.0, 2),
			(-49.0, 18.8, 38.0, 43.0, 0),
		];
		let mut groups = Groups::default();
		let mut add = |middle: Vec3, size: Vec3, shown| {
			let bounds = (middle - size * 0.5, middle + size * 0.5);
			let cell = crate::lod::group_cell(middle).unwrap();
			let mut part = Part { referent: Ref::new(), rig: None, cell, bounds, state: 0, shown, look: None, casters: Vec::new() };
			if shown {
				part.casters.push(Caster { bounds, diagonal: size.length(), longest: size.max_element(), batch: 0, lamp_batch: 0, triangles: super::super::MapTriangles::fixed(12) });
			}
			groups.take(part);
		};
		for (x, y, z, _, _) in lights {
			add(Vec3::new(x, y, z), Vec3::splat(0.2), false);
		}
		add(Vec3::new(0.0, 2.12738, -0.01437), Vec3::new(3.657, 3.976, 2.7), true);
		let view = view(Vec3::Z * 80.0);
		for (x, y, z, range, faces) in lights {
			let lamp = light(LightKind::Point, Vec3::new(x, y, z), range, 0.0, Vec3::ZERO);
			let count = Held::default().drawn((&groups, &[lamp]), (&Groups::default(), &[]), &view, &view, 1.0);
			assert_eq!(count, Count { draws: 12 + faces, triangles: 24 + faces * 12 }, "{x}, {y}, {z}");
		}
	}

	#[test]
	fn an_edge_applies_to_all_of_one_parts_casters_without_moving_its_siblings() {
		// Looking along a diagonal. The three parts reach the same pair of
		// pyramids, but only the middle one's neighbor comes within Range.
		let view = view(Vec3::Z * 40.0);
		let place = Vec3::new(10.0, 10.0, 0.0);
		let lamp = light(LightKind::Point, place, 12.0, 0.0, Vec3::ZERO);
		let mut groups = Groups::default();
		let mut add = |middle: Vec3, batches: &[u64]| {
			let bounds = cube(middle, 0.4);
			let casters = batches.iter().map(|&batch| Caster {
				bounds, diagonal: 0.4 * 3f32.sqrt(), longest: 0.4, batch, lamp_batch: batch, triangles: super::super::MapTriangles::fixed(12),
			}).collect();
			let cell = crate::lod::group_cell(middle).unwrap();
			groups.take(Part { referent: Ref::new(), rig: None, cell, bounds, state: 0, shown: !batches.is_empty(), look: None, casters });
		};
		add(Vec3::new(1.0, 1.0, -0.5), &[1]);
		add(Vec3::new(1.0, 1.0, -0.01), &[2, 3]);
		add(Vec3::new(1.0, 1.0, -0.1), &[4]);
		add(place, &[]);
		assert_eq!(groups.0.len(), 2);
		let group = groups.0.values().find(|group| !group.casters.is_empty()).unwrap();
		assert_eq!(group.all, 3);
		assert!(!lamp.meets(group.bounds.unwrap()));
		assert_eq!(group.edges[0].casters, 1..3);
		let count = Held::default().drawn((&groups, &[lamp]), (&Groups::default(), &[]), &view, &view, 1.0);
		assert_eq!(count, Count { draws: 16, triangles: 72 });
	}

	#[test]
	fn a_point_lights_maps_are_a_little_wider_than_a_quarter_turn() {
		// (client 0.751, the third game's three lamps drawn one at a time: which of the game's pieces one map of each held)
		for (lamp, along, low, high, held) in [
			((-49.0, 18.8, -26.0), Vec3::NEG_Z, (-28.437, 5.665, -45.559), (-28.251, 6.297, -45.372), true),
			((-49.0, 18.8, -26.0), Vec3::NEG_X, (-94.681, 10.473, 22.269), (-66.47, 12.098, 25.407), false),
			((-6.0, 18.8, -26.0), Vec3::NEG_X, (-31.386, 45.52, -79.223), (-24.434, 60.296, -50.677), true),
			((37.0, 18.8, -26.0), Vec3::NEG_Y, (7.39, -1.444, -18.124), (15.613, 5.078, -9.273), false),
			((37.0, 18.8, -26.0), Vec3::NEG_Y, (-3.755, -1.678, -31.247), (15.499, 7.098, 0.204), true),
		] {
			let lamp = light(LightKind::Point, lamp.into(), 30.0, 0.0, Vec3::ZERO);
			let way = lamp.ways.iter().find(|way| way.along.dot(along) > 0.99).unwrap();
			assert_eq!(lamp.holds(way, (low.into(), high.into())), held, "{low:?}");
		}
	}

	#[test]
	fn a_cone_reaches_as_far_and_as_wide_as_the_clients() {
		let spot = light(LightKind::Spot, Vec3::ZERO, 12.0, 60.0, Vec3::splat(0.2));
		for (along, held) in [(-0.5, false), (1.0, true), (11.9, true), (12.3, false)] {
			assert_eq!(ways(&spot, cube(Vec3::X * along, 0.4)) == 1, held, "{along} ahead");
		}
		for (degrees, held) in [(0.0f32, true), (20.0, true), (28.0, true), (32.0, false), (60.0, false)] {
			let (up, ahead) = degrees.to_radians().sin_cos();
			assert_eq!(ways(&spot, cube(Vec3::new(ahead, up, 0.0) * 8.0, 0.1)) == 1, held, "{degrees} degrees off");
		}
		assert_eq!(ways(&spot, (Vec3::splat(-60.0), Vec3::splat(60.0))), 1, "a box all round it");
		// a face of 8 up and 2 across shines as wide both ways, 6 ahead of it
		let surface = light(LightKind::Surface, Vec3::ZERO, 12.0, 60.0, Vec3::new(0.2, 8.0, 2.0));
		for (aside, held) in [(0.0, true), (7.0, true), (8.0, false), (9.0, false)] {
			for way in [Vec3::Y, Vec3::Z] {
				assert_eq!(ways(&surface, cube(Vec3::X * 6.0 + way * aside, 0.4)) == 1, held, "{aside} along {way}");
			}
		}
	}

	#[test]
	fn a_lamp_is_drawn_while_its_ball_meets_the_view_within_600_studs() {
		let seen = |place: Vec3, range: f32| light(LightKind::Point, place, range, 0.0, Vec3::ZERO).seen(&view(Vec3::ZERO));
		for (far, range, drawn) in [(608.0, 12.0, true), (614.0, 12.0, false), (645.0, 50.0, true), (655.0, 50.0, false), (300.0, 0.5, true)] {
			assert_eq!(seen(Vec3::NEG_Z * far, range), drawn, "Range {range} at {far}");
		}
		for (place, drawn) in [((60.0, 0.0, -40.0), true), ((75.0, 0.0, -40.0), false), ((0.0, 0.0, 11.0), true), ((0.0, 0.0, 13.0), false)] {
			assert_eq!(seen(place.into(), 12.0), drawn, "{place:?}");
		}
	}

	#[test]
	fn a_casters_least_side_goes_by_the_lamps_size_in_the_view() {
		// (between the largest side left out and the smallest drawn, a stud from the light)
		for (kind, range, far, angle, out, held) in [
			(LightKind::Point, 24.0, 60.0, 0.0, 0.0055, 0.0073),
			(LightKind::Point, 12.0, 60.0, 0.0, 0.0083, 0.0109),
			(LightKind::Point, 8.4, 60.0, 0.0, 0.018, 0.02),
			(LightKind::Spot, 24.0, 60.0, 30.0, 0.0042, 0.0058),
			(LightKind::Spot, 24.0, 60.0, 60.0, 0.0042, 0.0058),
			(LightKind::Spot, 24.0, 60.0, 120.0, 0.0133, 0.0183),
		] {
			let light = light(kind, Vec3::NEG_Z * far, range, angle, Vec3::ZERO);
			let least = light.least(Size::of(light.looks(&view(Vec3::ZERO))).size);
			assert!(least > out && least < held, "{kind:?} Range {range} Angle {angle}: {least}");
		}
	}

	/// Where a light's maps come to their next size as it goes away, in Ranges along the view, FieldOfView 70 (`lamp_tiles`, `lamp_cones`).
	#[test]
	fn a_lights_maps_shrink_by_how_large_the_box_round_its_light_looks() {
		let next = |light: &dyn Fn(f32) -> Lamp, size: usize| {
			let of = |away: f32| Size::of(light(away * 24.0).looks(&view(Vec3::ZERO))).size;
			let (mut near, mut far) = (0.3, 9.0);
			while far - near > 1e-3 {
				let middle = (near + far) * 0.5;
				if of(middle) > size { far = middle } else { near = middle }
			}
			near
		};
		let aside = |kind: LightKind, angle: f32, size: Vec3| move |away: f32| light(kind, Vec3::NEG_Z * away, 24.0, angle, size);
		let small = Vec3::splat(0.2);
		let point = aside(LightKind::Point, 0.0, small);
		assert!((next(&point, 0) - 2.899).abs() < 0.004 && (next(&point, 1) - 5.797).abs() < 0.006, "{}", next(&point, 0));
		for (angle, away) in [(20.0, 0.933), (40.0, 1.165), (60.0, 1.449), (75.0, 1.665), (90.0, 1.871), (120.0, 2.213), (150.0, 2.435)] {
			let found = next(&aside(LightKind::Spot, angle, small), 0);
			assert!((found - away).abs() < 0.006, "Angle {angle}: {found}, not {away}");
		}
		for (angle, size, away) in [(90.0, small, 1.878), (90.0, Vec3::new(1.0, 8.0, 2.0), 2.101), (90.0, Vec3::new(1.0, 24.0, 2.0), 2.522), (40.0, Vec3::new(1.0, 24.0, 2.0), 1.76)] {
			let found = next(&aside(LightKind::Surface, angle, size), 0);
			assert!((found - away).abs() < 0.008, "a face of {size}, Angle {angle}: {found}, not {away}");
		}
	}

	/// From one size of the light in the view to another, in sixths of what the largest maps take: they shrink at once and grow by two steps or more
	/// (`lamp_lod2`, `lamp_tiles`).
	#[test]
	fn a_lights_maps_grow_later_than_they_shrink() {
		let after = |path: &[f32]| {
			let mut size = Size::of((path[0] * 6.0) as i32);
			for step in &path[1..] {
				size.changes((step * 6.0) as i32);
			}
			size.size
		};
		// (a lamp of Range 24 at 80, 68, 62 and 59 studs; one of 8 at 28, 24 and 22; of 40 at 116.5 to 115.1)
		assert_eq!([&[0.8706f32, 1.0244] as &[f32], &[0.8706, 1.0244, 1.1238], &[0.8706, 1.0244, 1.1238, 1.1809]].map(after), [1, 1, 0]);
		assert_eq!([&[0.8294f32, 0.9676] as &[f32], &[0.8294, 0.9676, 1.0556], &[0.9954, 1.0018, 1.0049, 1.0075]].map(after), [1, 0, 1]);
		// (out to 6.5 Ranges and back in small steps: the middle maps come at 4.35, the largest at 2.9)
		assert_eq!([&[0.4434f32, 0.66] as &[f32], &[0.4434, 0.667], &[0.4434, 0.667, 0.99], &[0.4434, 0.667, 0.99, 1.001]].map(after), [2, 1, 1, 0]);
		// (out to 10.8: at 5.8 and 2.9)
		assert_eq!([&[0.268f32, 0.49] as &[f32], &[0.268, 0.51], &[0.268, 0.51, 0.9, 1.01]].map(after), [2, 1, 0]);
	}

	/// A lamp of Range 24 that itself moves away and comes back: its maps shrink past 69.6 and 139.1 studs, and grow only at 104 and 69 (`lamp_lod2`).
	#[test]
	fn a_lamp_that_moves_keeps_the_size_of_its_maps_until_they_grow() {
		let (mut held, view, empty) = (Held::default(), view(Vec3::ZERO), Groups::default());
		let lamp = |away: f32| [Lamp { key: 1, ..light(LightKind::Point, Vec3::NEG_Z * away, 24.0, 0.0, Vec3::ZERO) }];
		let (mut before, mut sizes) = (60.0, Vec::new());
		for (frame, away) in [60.0f32, 75.0, 130.0, 145.0, 130.0, 110.0, 100.0, 75.0, 66.0].into_iter().enumerate() {
			held.drawn((&empty, &lamp(away)), (&empty, &lamp(before)), &view, &view, 1.0 + frame as f32 / 60.0);
			before = away;
			sizes.push(held.lamps[&1].size.size);
		}
		assert_eq!(sizes, [0, 1, 1, 2, 2, 2, 1, 1, 0]);
	}

	/// Fourteen lamps in two lines away from the camera, 40 studs apart, and the share of 24 frames that client 0.751 drew each in while all changed in every
	/// frame.
	fn lines() -> (Vec<Lamp>, [f64; 14]) {
		let lamps = (1..=14).map(|index| Lamp { key: index, ..light(LightKind::Point, Vec3::new((index % 2) as f32 * 26.0 - 13.0, 0.0, -30.0 - 40.0 * index as f32), 12.0, 0.0, Vec3::ZERO) });
		(lamps.collect(), [1.0, 1.0, 1.0, 1.0, 1.0, 0.71, 0.5, 0.42, 0.33, 0.25, 0.25, 0.21, 0.17, 0.17])
	}

	#[test]
	fn nine_full_point_updates_follow_recorded_focus_and_activation() {
		let positions: [[f32; 3]; 9] = [
			[-28., 24., -85.], [0., 23., -85.], [27., 24., -85.], [-26., -23., -85.], [1., -24., -85.],
			[25., -22., -85.], [-23., 0., -85.], [63., 0., -85.], [0., 0., -120.],
		];
		let (view, empty) = (view(Vec3::ZERO), Groups::default());
		for (x, depth, range, warm, expected) in [
			(0.0f32, 0.0f32, 6., false, "818181818181"),
			(0., 20., 6., false, "989898989898"),
			(0., 110., 6., false, "818818818818"),
			(0., 85., 9., false, "818818818818"),
			(0., 85., 6., false, "818818818818"),
			(0., 85., 10., false, "898818818818"),
			(0., 85., 6., true, "881881881881"),
			(0., 85., 10., true, "881881881881"),
			(-35., 85., 6., false, "838383838383"),
			(35., 85., 6., false, "141414141414"),
		] {
			for reverse in [false, true] {
				let mut held = Held { focus: (depth != 0.).then(|| Vec3::new(x, 0., -depth)), ..Held::default() };
				let mut lamps: Vec<_> = positions.iter().enumerate().map(|(i, p)| Lamp {
					key: i as u64 + 1, ..light(LightKind::Point, Vec3::from(*p), range, 90., Vec3::ONE)
				}).collect();
				if reverse { lamps.reverse(); }
				if depth == 20. {
					let mut partial = Held { focus: held.focus, ..Held::default() };
					partial.drawn((&empty, &[]), (&empty, &[]), &view, &view, 0.);
					partial.meet(&lamps, &view, 0.);
					partial.lamps.get_mut(&1).unwrap().due[0] = false;
					partial.drawn((&empty, &lamps), (&empty, &[]), &view, &view, 1. / 60.);
					assert_eq!(partial.lamps[&9].waited, 1);
				}
				let mut tick = 0;
				held.drawn((&empty, &[]), (&empty, &[]), &view, &view, 0.);
				if warm {
					for _ in 0..32 {
						tick += 1;
						held.drawn((&empty, &lamps), (&empty, &[]), &view, &view, tick as f32 / 60.);
					}
				}
				for digit in expected.bytes() {
					tick += 1;
					for lamp in &mut lamps { lamp.state ^= 1; }
					let count = held.drawn((&empty, &lamps), (&empty, &[]), &view, &view, tick as f32 / 60.);
					assert_eq!(count.draws, 96);
					assert!(held.lamps[&u64::from(digit - b'0')].waited > 0);
				}
				let drain = held.drawn((&empty, &lamps), (&empty, &[]), &view, &view, (tick + 1) as f32 / 60.);
				assert_eq!(drain.draws, 12);
			}
		}
	}

	#[test]
	fn focus_orders_lights_regardless_of_kind_or_dirty_faces() {
		let eye = Vec3::new(48., 40032., 253.);
		let (view, empty) = (view(eye), Groups::default());
		let positions: [[f32; 3]; 9] = [
			[0., 0., -85.], [0., 23., -85.], [1., -24., -85.], [25., -22., -85.], [-26., -23., -85.],
			[27., 24., -85.], [-28., 24., -85.], [63., 0., -85.], [0., 0., -120.],
		];
		for spots in [&[][..], &[1], &[5], &[8], &[9], &[8, 9]] {
			let mut lamps: Vec<_> = positions.iter().enumerate().map(|(i, p)| {
				let key = i as u64 + 1;
				let kind = if spots.contains(&key) { LightKind::Spot } else { LightKind::Point };
				Lamp { key, ..light(kind, eye + Vec3::from(*p), 12., 110., Vec3::ONE) }
			}).collect();
			for _ in 0..2 {
				for (focus, turns) in [(eye - Vec3::Z * 20., [9, 8]), (Vec3::new(0., -509.45, 0.), [6, 7])] {
					let mut held = Held { focus: Some(focus), ..Held::default() };
					let scene = (&empty, lamps.as_slice());
					held.drawn((&empty, &[]), (&empty, &[]), &view, &view, 0.);
					for tick in 1..=4 {
						held.drawn(scene, scene, &view, &view, tick as f32 / 60.);
					}
					for (i, deferred) in turns.into_iter().enumerate() {
						for own in held.lamps.values_mut() { own.due.fill(true); }
						held.drawn(scene, scene, &view, &view, (5 + i) as f32 / 60.);
						assert_eq!(held.lit.waiting, 1.);
						assert_eq!(held.lamps[&deferred].waited, 1);
						let served_spots = spots.iter().filter(|&&key| key != deferred).count();
						assert_eq!(held.lit.maps, (48 - 5 * served_spots) as f64);
					}
					held.drawn(scene, scene, &view, &view, 7. / 60.);
					assert_eq!(held.lit.maps, if spots.contains(&turns[1]) { 1. } else { 6. });
					assert!(held.lamps.values().all(|own| own.waited == 0 && !own.due.contains(&true)));
				}
				lamps.reverse();
			}
		}
	}

	#[test]
	fn a_single_face_keeps_its_point_lights_turn() {
		let positions: [[f32; 3]; 9] = [
			[-28., 24., -85.], [0., 23., -85.], [27., 24., -85.], [-26., -23., -85.], [1., -24., -85.],
			[25., -22., -85.], [-23., 0., -85.], [63., 0., -85.], [0., 0., -120.],
		];
		let (view, empty) = (view(Vec3::ZERO), Groups::default());
		let mut lamps: Vec<_> = positions.iter().enumerate().map(|(i, p)| Lamp {
			key: i as u64 + 1, ..light(LightKind::Point, Vec3::from(*p), 12., 90., Vec3::ONE)
		}).collect();
		for _ in 0..2 {
			// Zero leaves all nine lights due in full.
			for partial in 0..=9 {
				let mut held = Held { focus: Some(Vec3::new(0., 0., -20.)), ..Held::default() };
				let scene = (&empty, lamps.as_slice());
				held.drawn((&empty, &[]), (&empty, &[]), &view, &view, 0.);
				for tick in 1..=4 {
					held.drawn(scene, scene, &view, &view, tick as f32 / 60.);
				}
				for (tick, deferred) in [(5, 9), (6, 8)] {
					for (&key, own) in &mut held.lamps {
						own.due.fill(key != partial);
						own.due[0] = true;
					}
					held.drawn(scene, scene, &view, &view, tick as f32 / 60.);
					assert_eq!(held.lamps[&deferred].waited, 1, "partial {partial}, tick {tick}");
					assert_eq!(held.lit.maps, if partial == 0 || partial == deferred { 48. } else { 43. });
				}
				held.drawn(scene, scene, &view, &view, 7. / 60.);
				assert_eq!(held.lit.maps, if partial == 8 { 1. } else { 6. });
				assert!(held.lamps.values().all(|own| own.waited == 0 && !own.due.contains(&true)));
			}
			lamps.reverse();
		}
	}

	#[test]
	fn more_than_eight_lamps_take_turns() {
		assert_eq!(turns(&[1.0; 8]), [1.0; 8]);
		let (lamps, drawn) = lines();
		let shares = turns(&lamps.iter().map(|lamp| lamp.rank(&view(Vec3::ZERO))).collect::<Vec<_>>());
		assert!((shares.iter().sum::<f64>() - 8.0).abs() < 1e-6, "eight a frame");
		for (share, drawn) in shares.iter().zip(drawn) {
			assert!((share - drawn).abs() < 0.04, "{shares:?}");
		}
	}

	#[test]
	fn a_frame_after_another_draws_the_eight_lamps_that_lead() {
		let (_, drawn) = lines();
		let (view, empty) = (view(Vec3::ZERO), Groups::default());
		// (each a little brighter or darker than in the frame before)
		let lamps = |frame: u64| lines().0.into_iter().map(|lamp| Lamp { state: frame, ..lamp }).collect::<Vec<_>>();
		let (mut held, mut counts) = (Held::default(), [0.0f64; 14]);
		for frame in 0..264u64 {
			let count = held.drawn((&empty, &lamps(frame + 1)), (&empty, &lamps(frame)), &view, &view, 1.0 + frame as f32 / 60.0);
			assert_eq!((count.draws, count.triangles), (8 * 6 * 2, 8 * 6 * 4), "eight lamps' empty maps, blurred");
			for (index, count) in counts.iter_mut().enumerate().filter(|_| frame >= 24) {
				*count += if held.lamps[&(index as u64 + 1)].waited == 0 { 1.0 / 240.0 } else { 0.0 };
			}
		}
		// (lamps at like distances swap in whole frames, not the same ones as in the client)
		for (count, drawn) in counts.iter().zip(drawn) {
			assert!((count - drawn).abs() < 0.26, "{counts:?}");
		}
	}

	/// Where eight cells of the world meet.
	const CORNER: Vec3 = Vec3::new(128.0, 64.0, 128.0);
	const BALL: u64 = 432;

	/// The way from there into one of the cells.
	fn into(cell: usize) -> Vec3 {
		Vec3::from([1, 2, 4].map(|bit| if cell & bit == 0 { -1.0 } else { 1.0 }))
	}

	/// The probes' world: a mover that trembles 20 studs into the last cell, an unseen block of that cell round the corner, and `still` things of so many triangles.
	struct World {
		mover: Ref,
		still: Vec<(Ref, Bounds, u64)>,
	}

	impl World {
		/// `things` in each of so many of the other cells: how far into it, how large and of how many triangles.
		fn new(cells: usize, things: &[(Vec3, f32, u64)]) -> Self {
			let still = (0..cells).flat_map(|cell| things.iter().map(move |&(place, size, triangles)| (Ref::new(), cube(CORNER + into(cell) * place, size), triangles)));
			World { mover: Ref::new(), still: still.collect() }
		}

		fn groups(&self, frame: u64) -> Groups {
			let mut groups = Groups::default();
			let mut take = |referent: Ref, bounds: Bounds, state: u64, triangles: Option<u64>| {
				let caster = triangles.map(|triangles| Caster { bounds, diagonal: 1.0, longest: 1.0, batch: triangles, lamp_batch: triangles, triangles: super::super::MapTriangles::fixed(triangles as u32) });
				let cell = crate::lod::group_cell((bounds.0 + bounds.1) * 0.5).unwrap();
				groups.take(Part { referent, rig: None, cell, bounds, state, shown: caster.is_some(), look: Some(triangles.unwrap_or(0)), casters: caster.into_iter().collect() });
			};
			take(self.mover, (CORNER - 11.5, CORNER + 20.5), frame, None);
			for &(referent, bounds, triangles) in &self.still {
				take(referent, bounds, 0, Some(triangles));
			}
			groups
		}

		/// What a lamp of Range 16 by the corner has drawn in the first so many frames of it, alike neighbours once.
		fn shaken(&self, frames: u64) -> Vec<(u64, u64)> {
			self.shaken_from(frames, |_| 70.0)
		}

		/// The same, seen from so many studs away in each frame.
		fn shaken_from(&self, frames: u64, away: impl Fn(u64) -> f32) -> Vec<(u64, u64)> {
			let (lamp, mut held) = ([corner_lamp()], Held::default());
			let from = |frame: u64| view(CORNER + Vec3::Z * away(frame));
			held.drawn((&self.groups(0), &lamp), (&Groups::default(), &[]), &from(0), &from(0), 1.0);
			let mut drawn: Vec<_> = (1..=frames).map(|frame| held.drawn((&self.groups(frame), &lamp), (&self.groups(frame - 1), &lamp), &from(frame), &from(frame - 1), 1.0 + frame as f32 / 60.0)).map(|count| (count.draws, count.triangles)).collect();
			drawn.dedup();
			drawn
		}
	}

	fn corner_lamp() -> Lamp {
		light(LightKind::Point, CORNER - 0.5, 16.0, 0.0, Vec3::ZERO)
	}

	/// A wall with its right edge at `edge` times its depth (client 0.751, lamp_cover).
	fn wall_lamp(camera: &crate::render::camera::Camera, middle: Vec3, kind: LightKind, range: f32, edge: f32) -> [Lamp; 1] {
		let view = View::of(camera, 1280.0 / 720.0);
		let mut culler = crate::cost::cull::Culler::measured(camera, 1280.0 / 720.0);
		let wall = Affine3A::from_translation(camera.eye + Vec3::new(edge * 20.0 - 26.0, 0.0, -20.05));
		culler.occlude_as(&crate::cost::cull::block_triangles(&wall, Vec3::new(52.0, 48.0, 0.1)), 0);
		let cframe = Affine3A::from_translation(middle);
		let mut lamp = Lamp::of(&crate::scene::Light { path: "Light".into(), kind, cframe, part_size: Vec3::splat(0.2), color: Vec3::ONE, brightness: 1.0, range, angle: 90.0, face: 5, shadows: true, placed: false });
		assert!(lamp.seen(&view));
		lamp.test(&view, &culler);
		[lamp]
	}

	#[test]
	fn a_wall_hides_a_spot_before_a_point_light_and_a_turn_away_keeps_it_hidden() {
		let middle = CORNER - 0.5;
		let eye = middle + Vec3::Z * 60.0;
		let face = |look: Vec3| crate::render::camera::CameraSpec::LookAt { eye: eye.into(), target: (eye + look).into(), fov: 70.0 }.place(None, 1280, 720);
		let camera = face(-Vec3::Z);
		let (towards, away) = (View::of(&camera, 1280.0 / 720.0), View::of(&face(Vec3::Z), 1280.0 / 720.0));
		let still = (0..5).map(|_| (Ref::new(), cube(middle - Vec3::Z * 3.0, 0.4), 12)).collect();
		let world = World { mover: Ref::new(), still };
		for (kind, full) in [(LightKind::Point, (13, 84)), (LightKind::Spot, (3, 64))] {
			let test = |edge| wall_lamp(&camera, middle, kind, 12.0, edge);
			let (open, edge, shut) = (test(-0.5), test(0.226), test(0.27));
			assert!(!open[0].covered && shut[0].covered);
			assert_eq!(edge[0].covered, kind == LightKind::Spot);
			let mut brighter = test(0.27);
			brighter[0].state ^= 1;
			let (mut held, mut frame, mut moved) = (Held::default(), 0u8, 0u64);
			let (mut before, mut was) = (&open, &towards);
			// One bit per frame after aligning the counters. The lamp changes brightness in the last eight.
			for (lamps, here, brightness, draws) in [
				(&open, &towards, false, "1111111111"),
				(&shut, &towards, false, "111000000"),
				(&open, &away, false, "000000"),
				(&shut, &towards, false, "000000000"),
				(&open, &towards, false, "011111111"),
				(&shut, &towards, true, "11100000"),
			] {
				for (step, draw) in draws.bytes().enumerate() {
					frame += 1;
					let now = if brightness && step % 2 == 1 { &brighter } else { lamps };
					let prior = moved;
					moved += u64::from(!brightness || step == 0);
					let count = held.drawn((&world.groups(moved), now), (&world.groups(prior), before), here, was, f32::from(frame) * FRAME);
					assert_eq!((count.draws, count.triangles), if draw == b'1' { full } else { (0, 0) }, "{kind:?} frame {frame}");
					assert_eq!(held.lit.waiting, 0.0);
					(before, was) = (now, here);
				}
			}
			// The wall opens on an enabled frame. The first draw is on the next switch on.
			let mut enabled = test(-0.5);
			enabled[0].state = brighter[0].state;
			let (prior, settled) = (world.groups(moved), world.groups(moved + 1));
			let mut previous: (&Groups, &[Lamp]) = (&prior, before);
			for step in 1..=7 {
				frame += 1;
				let now: &[Lamp] = if step % 2 == 1 { &enabled } else { &[] };
				let count = held.drawn((&settled, now), previous, &towards, &towards, f32::from(frame) * FRAME);
				let want = if matches!(step, 3 | 5 | 7) { full } else { (0, 0) };
				assert_eq!((count.draws, count.triangles), want, "{kind:?} toggle {step}");
				previous = (&settled, now);
			}
		}
	}

	#[test]
	fn a_lamp_entering_the_view_behind_a_wall_can_draw_once() {
		// A light in the top left corner. A wall up to -.215 of its depth hides the ball (to -.225) but not the box (to -.205).
		let middle = CORNER - 0.5;
		let eye = middle + Vec3::new(22.4, -10.7, 66.3);
		let camera = crate::render::camera::CameraSpec::LookAt { eye: eye.into(), target: (eye - Vec3::Z).into(), fov: 18.0 }.place(None, 1280, 720);
		let away = view(middle - Vec3::Z * 60.0);
		let view = View::of(&camera, 1280.0 / 720.0);
		let test = |edge| wall_lamp(&camera, middle, LightKind::Point, 7.3, edge);
		let (edge, behind) = (test(-0.215), test(-0.17));
		assert!(!edge[0].covered && behind[0].covered);
		// The same change as in a recording with just one batch in the lamp's maps (13 draws, 19,122 triangles).
		let still = vec![(Ref::new(), cube(middle - Vec3::Z * 3.0, 0.4), 19_098)];
		let world = World { mover: Ref::new(), still };
		let mut held = Held::default();
		let (mut before, mut was) = (&edge, &away);
		for (frame, now, want) in [(1u8, &edge, (0, 0)), (2, &behind, (13, 19_122)), (3, &behind, (0, 0)), (4, &edge, (0, 0)), (5, &edge, (13, 19_122))] {
			let frame_no = u64::from(frame);
			let here = if frame == 1 { &away } else { &view };
			let count = held.drawn((&world.groups(frame_no), now), (&world.groups(frame_no - 1), before), here, was, f32::from(frame) * FRAME);
			assert_eq!((count.draws, count.triangles), want, "frame {frame}");
			assert_eq!(held.lit.waiting, 0.0);
			(before, was) = (now, here);
		}
		// After a gap use the current view. One change while hidden still costs a draw once the light shows again.
		let mut held = Held::default();
		let (moved, still) = (world.groups(1), world.groups(0));
		for (frame, now, was, groups, want) in [
			(0u8, &behind, &edge, &still, (0, 0)),
			(1, &edge, &behind, &moved, (0, 0)),
			(2, &edge, &edge, &moved, (13, 19_122)),
			(3, &edge, &edge, &moved, (0, 0)),
		] {
			let count = held.drawn((&moved, now), (groups, was), &view, &view, 1.0 + f32::from(frame) * FRAME);
			assert_eq!((count.draws, count.triangles), want, "after a gap, frame {frame}");
		}
	}

	#[test]
	fn a_lamp_draws_what_changed_while_the_camera_looked_away_once_on_return() {
		// (client 0.751, five blocks three studs to one side of the light, a mover that shows nothing)
		let middle = CORNER - 0.5;
		let lamp = [light(LightKind::Point, middle, 12.0, 0.0, Vec3::ZERO)];
		let still = (0..5).map(|_| (Ref::new(), cube(middle - Vec3::X * 3.0, 0.4), 12)).collect();
		let world = World { mover: Ref::new(), still };
		let towards = |frame| view(middle + Vec3::Z * if (3..9).contains(&frame) { -60.0 } else { 60.0 });
		for moved in [false, true] {
			let mut held = Held::default();
			let groups = |frame| world.groups(u64::from(moved && frame >= 6));
			for frame in 1..=16u8 {
				let count = held.drawn((&groups(frame), &lamp), (&groups(frame - 1), &lamp), &towards(frame), &towards(frame - 1), f32::from(frame) * FRAME);
				let want = if moved && frame == 9 { (13, 84) } else { (0, 0) };
				assert_eq!((count.draws, count.triangles), want, "moved {moved}, frame {frame}");
				assert_eq!(held.lit.waiting, 0.0);
			}
		}
	}

	#[test]
	fn a_lamp_copies_what_has_rested_for_300_frames_where_there_is_enough_of_it() {
		// (client 0.751 drew these counts, the middle ones in one frame)
		let balls: Vec<(Vec3, f32, u64)> = (1..=27).map(|ball| (Vec3::splat(3.0) + Vec3::new((ball % 3) as f32, (ball / 3 % 3) as f32, (ball / 9) as f32) * 0.5, 0.4, BALL)).collect();
		let kinds = [(3.0, BALL), (4.0, 12), (5.0, 96)].map(|(place, triangles)| (Vec3::splat(place), 0.6, triangles));
		assert_eq!(World::new(7, &balls).shaken(340), [(18, 155_112), (24, 155_118), (18, 30)]);
		// (lamps_rest, seven cells: 30/6504 at 2 through 303, 36/6510 at 304 and 18/30 from 305)
		let world = World::new(7, &kinds);
		assert_eq!(world.shaken(301), [(30, 6_504)]);
		assert_eq!(world.shaken(303), [(30, 6_504), (36, 6_510), (18, 30)]);
		assert_eq!(World::new(7, &kinds[..1]).shaken(340), [(18, 5_208), (21, 5_211), (18, 1_323)], "three maps hold a single ball each");
		assert_eq!(World::new(1, &balls).shaken(340).len(), 1, "one group at rest");
	}

	#[test]
	fn an_old_group_can_rest_in_the_301st_frame_after_its_last_move() {
		// (fight_rest_lamps: the return of still parts at reading 8, a copy at 309)
		let moved = 8.0 * FRAME;
		let kept = Kept { state: 1, came: f32::NEG_INFINITY, changed: moved, earlier: moved - FRAME };
		for (reading, want) in [(308u16, [false, false]), (309, [true, false]), (310, [true, true])] {
			assert_eq!(kept.rests(f32::NEG_INFINITY, f32::from(reading) * FRAME), want);
		}
	}

	#[test]
	fn a_map_goes_through_the_parts_of_the_groups_it_meets_casting_or_not() {
		// (client 0.751: a play's lamps took 1.30 ms a frame where nothing cast but what moved, 1.39 with all that does)
		for (things, casts) in [(0, false), (3, false), (3, true)] {
			// what stands in the mover's cell is in its group, whose box is all about the lamp: six maps meet it
			let still = (0..things).map(|thing| (Ref::new(), cube(CORNER + Vec3::splat(4.0 + thing as f32), 0.6), 12)).collect();
			let world = World { mover: Ref::new(), still };
			let groups = |frame: u64| {
				let mut groups = world.groups(frame);
				if !casts {
					groups.0.values_mut().for_each(|group| group.casters.clear());
				}
				groups
			};
			let (mut held, lamp, view) = (Held::default(), [corner_lamp()], view(CORNER + Vec3::Z * 70.0));
			let drawn = held.drawn((&groups(1), &lamp), (&groups(0), &lamp), &view, &view, 1.0);
			assert_eq!(held.lit, Lit { draws: drawn.draws as f64, maps: 6.0, groups: held.lit.groups, parts: 6.0 * (1 + things) as f64, near: held.lit.near, copies: held.lit.copies, waiting: 0.0 }, "{things} things");
			assert!(held.lit.groups >= 6.0 && held.lit.groups <= held.lit.parts, "{} groups", held.lit.groups);
			assert_eq!(drawn.draws > 12, casts, "the blur alone where nothing casts");
			held.drawn((&groups(1), &lamp), (&groups(1), &lamp), &view, &view, 1.0 + FRAME);
			assert_eq!(held.lit, Lit::default(), "at rest");
		}
		// a ball in each of the seven other cells: twelve times one is held by a map, after three of the maps have copied theirs too
		let (world, lamp, view) = (World::new(7, &[(Vec3::splat(3.0), 0.6, BALL)]), [corner_lamp()], view(CORNER + Vec3::Z * 70.0));
		let mut held = Held::default();
		held.drawn((&world.groups(0), &lamp), (&Groups::default(), &[]), &view, &view, 1.0);
		for frame in 1..=340u64 {
			held.drawn((&world.groups(frame), &lamp), (&world.groups(frame - 1), &lamp), &view, &view, 1.0 + frame as f32 / 60.0);
			assert_eq!((held.lit.maps, held.lit.waiting), (6.0, 0.0));
			assert!(held.lit.parts >= 6.0 + 12.0, "{} parts in frame {frame}", held.lit.parts);
		}
	}

	fn add_shadow_block(groups: &mut Groups, referent: Ref, middle: Vec3, side: f32) {
		let bounds = cube(middle, side);
		let cell = crate::lod::group_cell(middle).unwrap();
		let caster = Caster { bounds, diagonal: side * 3.0f32.sqrt(), longest: side, batch: 0, lamp_batch: 0, triangles: super::super::MapTriangles::fixed(12) };
		groups.take(Part { referent, rig: None, cell, bounds, state: hashed(&middle.to_array().map(f32::to_bits)), shown: true, look: Some(0), casters: vec![caster] });
	}

	#[test]
	fn a_point_lamp_refreshes_once_per_change_of_brightness_or_position() {
		// Studio 0.751: commands on 17 and 21 appeared on 18 and 22. Check the update itself, before publication.
		let eye = Vec3::new(64.0, 40032.0, 116.0);
		let view = view(eye);
		let place = eye - Vec3::Z * 18.0;
		for (casters, triangles) in [(1, 48), (12, 180)] {
			let blocks: Vec<_> = (1..=casters).map(|i| (Ref::new(), eye + Vec3::new((i % 4) as f32 * 2.0 - 3.0, (i / 4) as f32 * 2.0 - 3.0, -31.0))).collect();
			let peer = Ref::new();
			let scene = |shift: f32| {
				let mut groups = Groups::default();
				for &(id, at) in &blocks {
					add_shadow_block(&mut groups, id, at, 1.0);
				}
				add_shadow_block(&mut groups, peer, place + Vec3::new(14.0, shift, 0.0), 2.0);
				groups
			};
			let (still, moved) = (scene(0.0), scene(1.0));
			for mode in ["idle", "pulse", "shift", "both"] {
				let lamp = |high: bool| {
					let brightness = if high && mode == "pulse" { 3.0 } else { 2.0 };
					let at = if high && matches!(mode, "shift" | "both") { place + Vec3::X } else { place };
					[Lamp::of(&crate::scene::Light { brightness, range: 32.0, ..point_at(at) })]
				};
				let (low, high) = (lamp(false), lamp(true));
				let state = |frame| if (17..21).contains(&frame) { (if mode == "both" { &moved } else { &still }, &high[..]) } else { (&still, &low[..]) };
				let mut held = Held::default();
				for frame in 1..=48 {
					let count = held.drawn(state(frame), state(frame - 1), &view, &view, frame as f32 / 60.0);
					let refresh = mode != "idle" && matches!(frame, 17 | 21);
					assert_eq!(count, if refresh { Count { draws: 14, triangles } } else { Count::default() }, "{casters} casters, {mode}, frame {frame}");
				}
			}
		}
	}

	#[test]
	fn eight_lights_take_turns_then_two_deferred_points_finish() {
		// Studio 0.751: one block per face, one spot and up to nine points, eight consecutive updates.
		let eye = Vec3::new(64.0, 40032.0, 312.0);
		let view = view(eye);
		let mut groups = Groups::default();
		let mut lights = Vec::new();
		for i in 0..10 {
			let (x, y) = if i == 0 { (52, 0) } else { (((i - 1) % 3 - 1) * 26, ((i - 1) / 3 - 1) * 26) };
			let at = eye + Vec3::new(x as f32, y as f32, -84.0);
			let kind = if i == 0 { LightKind::Spot } else { LightKind::Point };
			let light = crate::scene::Light { kind, range: 10.0, ..point_at(at) };
			for axis in [Vec3::NEG_Z, Vec3::Z, Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y] {
				add_shadow_block(&mut groups, Ref::new(), at + axis * 5.0, 1.5);
				if i == 0 {
					break;
				}
			}
			lights.push(light);
		}
		for faces in [13usize, 37, 55] {
			let mut held = Held::default();
			let mut before = Vec::new();
			for frame in 8..=24 {
				let mut now = Vec::new();
				if frame >= 9 {
					for (i, light) in lights[..=faces / 6].iter_mut().enumerate() {
						light.brightness = if frame <= 16 && frame % 2 == 1 { 1.1 } else { 1.0 };
						now.push(Lamp { key: i as u64, ..Lamp::of(light) });
					}
				}
				let count = held.drawn((&groups, &now), (&groups, &before), &view, &view, frame as f32 / 60.0);
				let expected = match (faces, frame) {
					(55, 9..=16) => if frame % 2 == 1 { 48 } else { 43 },
					(55, 17) => 12,
					(_, 9..=16) => faces as u64,
					_ => 0,
				};
				let waiting = if faces == 55 && (9..=16).contains(&frame) { 2.0 } else { 0.0 };
				assert_eq!((held.lit.maps, held.lit.waiting), (expected as f64, waiting), "{faces} faces, frame {frame}");
				assert_eq!(count, Count { draws: 3 * expected, triangles: 16 * expected }, "{faces} faces, frame {frame}");
				before = now;
			}
		}
	}

	#[test]
	fn lights_that_wait_their_turn_are_counted() {
		// (client 0.751: forty lamps due in every frame, eight of them drawn, cost .16 ms more than those eight alone)
		let (world, view) = (World::new(0, &[]), view(CORNER + Vec3::Z * 70.0));
		for (count, waiting) in [(3u64, 0.0), (8, 0.0), (40, 32.0)] {
			let lamps: Vec<Lamp> = (0..count).map(|key| Lamp { key, ..corner_lamp() }).collect();
			let mut held = Held::default();
			for frame in 1..=3u64 {
				held.drawn((&world.groups(frame), &lamps), (&world.groups(frame - 1), &lamps), &view, &view, 1.0 + frame as f32 / 60.0);
				assert!((held.lit.waiting - waiting).abs() < 1e-3, "{count} lamps, frame {frame}: {} wait", held.lit.waiting);
				assert!((held.lit.maps - 6.0 * count.min(8) as f64).abs() < 1e-3, "{} maps", held.lit.maps);
			}
		}
	}

	/// Seventeen blocks in seven cells, on five faces of the light at the corner.
	fn corner_blocks() -> Vec<Vec3> {
		let mut blocks = Vec::new();
		for (a, b) in [(-2.0, -2.0), (-2.0, 2.5), (2.5, -2.0), (2.5, 2.5)] {
			blocks.extend([Vec3::new(-7.0, a, b), Vec3::new(a, b, -7.0)]);
			if a < 0.0 || b < 0.0 {
				blocks.extend([Vec3::new(7.0, a, b), Vec3::new(a, 7.0, b), Vec3::new(a, b, 7.0)]);
			}
		}
		blocks
	}

	fn corner_point() -> crate::scene::Light {
		crate::scene::Light {
			path: "PointLight".into(),
			kind: LightKind::Point,
			cframe: Affine3A::from_translation(CORNER - 0.5),
			part_size: Vec3::splat(0.2),
			color: Vec3::ONE,
			brightness: 1.0,
			range: 16.0,
			angle: 90.0,
			face: 5,
			shadows: true,
			placed: false,
		}
	}

	fn point_at(place: Vec3) -> crate::scene::Light {
		crate::scene::Light { cframe: Affine3A::from_translation(place), range: 12.0, ..corner_point() }
	}

	#[test]
	fn an_unseen_holder_brings_two_more_casters_into_one_draw() {
		// A Range 60 point light and two pairs of 82-triangle casters in one batch.
		// The second pair fits the face, but their group's box misses the ball until a holder stretches it.
		let still = [(-3.0, 6.0), (-1.0, 6.0), (39.0, 39.0), (41.0, 39.0)].into_iter().map(|(x, y)| {
			(Ref::new(), cube(CORNER + Vec3::new(x, y, -54.0), 1.0), 82)
		}).collect();
		let world = World { mover: Ref::new(), still };
		let point = crate::scene::Light { range: 60.0, ..point_at(CORNER) };
		let twin = crate::scene::Light { color: Vec3::X, ..point.clone() };
		let scene = Scene { lights: vec![point, twin], ..Scene::default() };
		let eye = view(CORNER + Vec3::Z * 70.0);
		let drawn = |x: Option<f32>| {
			let lamp = Lamp::all(&scene);
			let mut groups = world.groups(0);
			if let Some(x) = x {
				let at = CORNER + Vec3::new(x, 15.0, -10.0);
				let cell = crate::lod::group_cell(at).unwrap();
				groups.take(Part { referent: Ref::new(), rig: None, cell, bounds: cube(at, 1.0), state: 0, shown: false, look: None, casters: Vec::new() });
			}
			let count = Held::default().drawn((&groups, &lamp), (&Groups::default(), &[]), &eye, &eye, 1.0);
			(count.draws, count.triangles)
		};
		assert_eq!(drawn(None), (26, 376));
		assert_eq!(drawn(Some(-15.0)), (26, 376), "in another cell");
		assert_eq!(drawn(Some(15.0)), (26, 704));
	}

	#[test]
	fn identical_point_lights_share_one_set_of_shadow_maps() {
		// (client 0.751: eight together, fifteen from step 211, eight again from 335)
		let still = corner_blocks().into_iter().map(|place| (Ref::new(), cube(CORNER - 0.5 + place, 0.6), 12)).collect();
		let world = World { mover: Ref::new(), still };
		let view = view(CORNER + Vec3::Z * 60.0);
		let mut held = Held::default();
		let mut before = Vec::new();
		let mut drawn = Vec::new();
		for frame in 1..=340u64 {
			let copies = if (211..335).contains(&frame) { 15 } else { 8 };
			let scene = Scene { lights: vec![corner_point(); copies], ..Scene::default() };
			let now = Lamp::all(&scene);
			assert_eq!(now.len(), 1);
			let count = held.drawn((&world.groups(frame), &now), (&world.groups(frame - 1), &before), &view, &view, 1.0 + frame as f32 * FRAME);
			drawn.push((count.draws, count.triangles));
			before = now;
		}
		drawn.dedup();
		assert_eq!(drawn, [(17, 228), (23, 234), (18, 30)]);
	}

	#[test]
	fn only_equal_point_lights_share_maps_and_other_occurrences_keep_their_keys() {
		let point = corner_point();
		let twin = crate::scene::Light { path: "Other.PointLight".into(), ..point.clone() };
		let mut moved = point.clone();
		moved.cframe.translation.x += 1.0 / 64.0;
		let spot = crate::scene::Light { kind: LightKind::Spot, ..point.clone() };
		let mut scene = Scene { lights: vec![point.clone(), point.clone(), moved, twin, spot.clone(), spot], ..Scene::default() };
		let maps = Lamp::all(&scene);
		assert_eq!(maps.len(), 4);
		assert_eq!(maps[1].key, hashed(&(&point.path, 3u32)));
		scene.lights[1].range += 1.0;
		let apart = Lamp::all(&scene);
		assert_eq!(apart.len(), 5);
		assert_eq!(apart[2].key, maps[1].key);
		scene.lights[1] = crate::scene::Light { brightness: 2.0, ..point.clone() };
		assert_eq!(Lamp::all(&scene).len(), 5);
		scene.lights[1] = crate::scene::Light { color: Vec3::X, ..point };
		assert_eq!(Lamp::all(&scene).len(), 5);
		let surface = crate::scene::Light { kind: LightKind::Surface, ..corner_point() };
		scene.lights.extend([surface.clone(), surface]);
		assert_eq!(Lamp::all(&scene).len(), 7);
	}

	#[test]
	fn a_map_copies_the_three_groups_at_rest_whose_boxes_it_meets_whatever_it_holds_of_them() {
		// (client 0.751: blocks in the five other maps, from seven cells whose boxes the one that looks down meets, and so many balls in that)
		let blocks = corner_blocks();
		for (balls, drawn) in [(0u8, [(17, 228), (23, 234), (18, 30)]), (1, [(18, 660), (24, 666), (18, 30)]), (20, [(18, 8_868), (24, 8_874), (18, 30)])] {
			let balls = (0..balls).map(|ball| (Vec3::new(-1.5 - f32::from(ball % 5) * 0.7, -7.0, -1.5 - f32::from(ball / 5) * 0.7), BALL));
			let still = blocks.iter().map(|&block| (block, 12)).chain(balls).map(|(place, triangles)| (Ref::new(), cube(CORNER - 0.5 + place, 0.6), triangles)).collect();
			assert_eq!(World { mover: Ref::new(), still }.shaken(340), drawn);
		}
		// (two aren't enough: the third fight, where a lamp's map with three roof pieces went on drawing them beside others that copied)
		let kinds = [(3.0, BALL), (4.0, 12), (5.0, 96)].map(|(place, triangles)| (Vec3::splat(place), 0.6, triangles));
		assert_eq!([2, 3].map(|cells| World::new(cells, &kinds).shaken(340).len()), [1, 3]);
	}

	#[test]
	fn maps_that_change_size_are_drawn_again_and_what_rests_stays_at_rest() {
		// (client 0.751: two of a fight's three lamps came to larger maps 50 to 85 frames after the view met them, and all three copied from the 301st on)
		let world = World::new(7, &[(Vec3::splat(3.0), 0.6, BALL), (Vec3::splat(4.0), 0.6, 12), (Vec3::splat(5.0), 0.6, 96)]);
		assert_eq!(world.shaken_from(340, |frame| if frame < 60 { 70.0 } else { 30.0 }), [(30, 6_504), (36, 6_510), (18, 30)]);
		// (once they rest, by the same rule and not measured: the copies are made anew in the frame of the change, and no other frame draws)
		let (mut held, lamp, groups) = (Held::default(), [corner_lamp()], world.groups(0));
		let mut drawn = |frame: u8, was: f32, away: f32| {
			let [now, before] = [away, was].map(|away| view(CORNER + Vec3::Z * away));
			let count = held.drawn((&groups, &lamp), (&groups, &lamp), &now, &before, 1.0 + f32::from(frame) / 60.0);
			(count.draws, count.triangles)
		};
		assert_eq!([drawn(0, 70.0, 70.0), drawn(1, 70.0, 30.0), drawn(2, 30.0, 30.0)], [(0, 0), (36, 6_510), (0, 0)]);
	}

	#[test]
	fn a_timeline_that_leaves_frames_out_copies_what_has_long_stood_there() {
		let view = view(CORNER + Vec3::Z * 70.0);
		let world = World::new(7, &[(Vec3::splat(3.0), 0.6, BALL), (Vec3::splat(4.0), 0.6, 12), (Vec3::splat(5.0), 0.6, 96)]);
		let (mut held, lamp) = (Held::default(), [corner_lamp()]);
		let mut drawn = |now: (u64, &[Lamp]), before: (u64, &[Lamp]), at: f32| {
			let count = held.drawn((&world.groups(now.0), now.1), (&world.groups(before.0), before.1), &view, &view, at);
			(count.draws, count.triangles)
		};
		assert_eq!(drawn((1, &lamp), (0, &lamp), 1.0), (18, 30));
		assert_eq!(drawn((3, &lamp), (2, &lamp), 3.0), (18, 30), "two seconds on");
		assert_eq!(drawn((3, &lamp), (3, &lamp), 5.0), (0, 0), "at rest");
		let brighter = [Lamp { state: 1, ..corner_lamp() }];
		assert_eq!(drawn((3, &brighter), (3, &lamp), 7.0), (30, 6_504), "a light that changed draws everything");
	}
}
