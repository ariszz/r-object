//! What the crate `scene` has of `render::particles`, which itself is in `effects`

use glam::{DAffine3, DMat3, DVec3, Vec3};

/// Unlit particles emit Color² · Brightness at this radiance, like beams. Gray squares and beams at LightInfluence 0.25 and 0.5 in a
/// Roblox 0.751 client (studio-automation particle-light and particle-day, 13,210 levels, two takes, in the default fog) are best at
/// 1.9368 to 1.9372 ± 0.0002 with each particle's light rounded to the nearest step and at 1.9373 to 1.9381 with it going up from 0.55 of
/// one: 96 % of the levels exactly either way, 93.6 % at 1.935.
pub const PARTICLE_RADIANCE: f32 = crate::render::scene_scale::WHITE_RADIANCE;

/// The longest a particle lives, whatever its emitter's Lifetime (seconds): a Roblox client draws a particle
/// of a longer Lifetime as one of 20 s, its sequences over life, its OneShot sheet and its end alike, though
/// the property keeps its value (fixtures/particle-probes.luau "life20" in a 0.747 client on its exact frame
/// clock: sheets of Lifetime 20.5, 21, 25, 30 and 1000 show Lifetime 20's frame at 3 s, 19.5 its own;
/// Transparency 0 -> 1 over a Lifetime of 1000 half faded at 10 s, as over 20; Lifetimes 30 and 1000 drawn at
/// 19.8 s and gone at 20.2; a Lifetime read back as the file or a script set it, 1000 or 30-40).
#[doc(hidden)]
pub const LONGEST_LIFE: f32 = 20.0;

/// Seconds within which a particle's age counts as reaching its Lifetime ([`expired`]): f32 frame times
/// land a few microseconds either side of a whole frame, and a client's 0.0667 s Lifetime ends at 4 frames
/// (66.667 ms), as if it counted in coarser steps (whole milliseconds would do).
#[doc(hidden)]
pub const AGE_EDGE: f32 = 1e-4;

/// Seconds within which a frozen particle's spawning-clock age still counts as within its Lifetime
/// ([`expired`]).
#[doc(hidden)]
pub const LIFE_EDGE: f32 = 1e-5;

/// Whether a particle of this `lifetime` is gone, at its `age` in particle time and by the spawning clock (`lived`).
#[doc(hidden)]
pub fn expired(age: f32, lived: f32, lifetime: f32) -> bool {
	lifetime <= 0.0 || age >= lifetime - AGE_EDGE || lived > lifetime + LIFE_EDGE
}

/// The directions of `Enum.NormalId` as Studio's emitters send particles along them: the look vector (Front) turned
/// to the face in single precision, so all but Front lean by what the turn's sine or cosine leaves of zero. Only a
/// VelocityPerpendicular particle going straight up or down shows it ([`perpendicular_up`]).
#[doc(hidden)]
pub const NORMALS: [Vec3; 6] = [
	Vec3::new(1.0, 0.0, QUARTER_COS),
	Vec3::new(0.0, 1.0, QUARTER_COS),
	Vec3::new(-2.0 * QUARTER_COS, 0.0, 1.0),
	Vec3::new(-1.0, 0.0, QUARTER_COS),
	Vec3::new(0.0, -1.0, QUARTER_COS),
	Vec3::NEG_Z,
];
/// The size of cos(π/2) in single precision; sin(π) is twice that.
const QUARTER_COS: f32 = 4.371_139e-8;

/// Which way is up in the image of a VelocityPerpendicular particle moving along `velocity` (unit length): the world's
/// up less its share along the motion, however little of it is left. One going straight up or down so turns by the
/// rounding in its emitter's rotation and face ([`NORMALS`]): 931 cards leaving up and down off attachments and parts
/// turned by quarters, in exact numbers and as CFrame.Angles gives them, some with a negative Speed, LockedToPart, Drag
/// or falling back (the image turns round with the motion), lie in Studio 0.751 as this puts them, to a degree
/// (recorded_upright_cards_tests). None, and nothing drawn, where the squares of the motion's lean are too small for a
/// normal number: Studio draws a lean of 1e-18 and none of 1e-19.
#[inline]
#[doc(hidden)]
pub fn perpendicular_up(velocity: Vec3) -> Option<Vec3> {
	let squared = |lean: f32| if (lean * lean).is_normal() { lean * lean } else { 0.0 };
	let lean = squared(velocity.x) + squared(velocity.z);
	(lean > 0.0).then(|| Vec3::new(-velocity.x * velocity.y, lean, -velocity.z * velocity.y).normalize())
}

/// The direction of a face (`Enum.NormalId`) in the emitter's space.
#[doc(hidden)]
pub fn emission_normal(face: u32) -> Vec3 {
	NORMALS[face.min(5) as usize]
}

/// Studio's particle step under Drag (seconds): a frame at 60 a second.
#[doc(hidden)]
pub const DRAG_STEP: f32 = 1.0 / 60.0;

/// How fast Drag slows a particle, as a power of e a second. One this near 0 does nothing.
#[inline(always)]
#[doc(hidden)]
pub fn pull_back(drag: f32) -> f64 {
	let k = f64::from(drag * std::f32::consts::LN_2);
	if k.is_nan() || k.abs() < 1e-5 { 0.0 } else { k }
}

/// What became of the particles emitted in one frame since, where their emitter's Acceleration, Drag or LockedToPart changed on
/// their way: the place and velocity now of each, from those it left with. One particle's differ from another's of that frame only
/// by these two, so the pieces between the changes ([`Flight::under`], [`Flight::carried`]) fold into one for all of them
/// ([`Flight::then`]). What the Acceleration gave them stays apart from what they left with: Drag lets them glide on by the one
/// smoothly and by the other in steps. What the wind gives is there for any wind, which can still change ([`Flight::in_wind`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
	/// The place now for the place it left from
	place: DAffine3,
	/// The way gone for the velocity it left with
	way: DMat3,
	/// What that one is now
	velocity: DMat3,
	/// The way gone for a velocity an Acceleration gave it before: Drag slows it as the other
	glide: DMat3,
	/// The velocity it has from the Acceleration
	gained: DVec3,
	/// The way gone by a wind, and the velocity it has from it
	drift: DMat3,
	blown: DMat3,
	/// It was emitted LockedToPart: it took over no velocity from its part
	pub locked: bool,
}

impl Flight {
	/// No time has gone by.
	pub const NONE: Self = Self { place: DAffine3::IDENTITY, way: DMat3::ZERO, velocity: DMat3::IDENTITY, glide: DMat3::ZERO, gained: DVec3::ZERO, drift: DMat3::ZERO, blown: DMat3::ZERO, locked: false };

	/// The same for one emitted LockedToPart or not.
	pub fn just_left(locked: bool) -> Self {
		Self { locked, ..Self::NONE }
	}

	/// `seconds` of particle time under the same Acceleration (in the world) and Drag: with the wind ([`Flight::in_wind`]), what
	/// `render::particles::EmitterSim::motion` works out.
	pub fn under(acceleration: Vec3, drag: f32, seconds: f64) -> Self {
		Self::slowed(acceleration, drag, seconds, (1.0, (-pull_back(drag) * seconds).exp()))
	}

	/// After `seconds` of the Drag `k`: the way gone for a velocity left with, and the way gone and the velocity gained by an Acceleration of 1. `one` and
	/// `decay`: the share of a velocity left at the start and at the end, all of it divided by the same number.
	#[inline(always)]
	fn given(k: f64, seconds: f64, (one, decay): (f64, f64)) -> [f64; 3] {
		if k == 0.0 {
			return [seconds, 0.5 * seconds * seconds, seconds];
		}
		let step = k * f64::from(DRAG_STEP);
		let smooth = (one - decay) / k;
		[smooth * step / (1.0 - (-step).exp()), (seconds * one - smooth) / k, smooth]
	}

	/// [`Flight::under`] of any wind, divided as what it gains is ([`Flight::given`]).
	#[inline(always)]
	fn slowed(acceleration: Vec3, drag: f32, seconds: f64, (one, decay): (f64, f64)) -> Self {
		let acceleration = acceleration.as_dvec3();
		let k = pull_back(drag);
		let [way, pulled, gained] = Self::given(k, seconds, (one, decay));
		Self {
			place: DAffine3::from_translation(acceleration * pulled),
			way: DMat3::from_diagonal(DVec3::splat(way)),
			velocity: DMat3::from_diagonal(DVec3::splat(decay)),
			glide: DMat3::from_diagonal(DVec3::splat(gained)),
			gained: acceleration * gained,
			drift: DMat3::from_diagonal(DVec3::splat(if k == 0.0 { 0.0 } else { seconds * one - way })),
			blown: DMat3::from_diagonal(DVec3::splat(if k == 0.0 { 0.0 } else { one - decay })),
			locked: false,
		}
	}

	/// The same `out` of all wind.
	fn sheltered(self, out: bool) -> Self {
		if out { Self { drift: DMat3::ZERO, blown: DMat3::ZERO, ..self } } else { self }
	}

	/// [`Piece::pulled`], divided as [`Flight::given`] is.
	fn of_pulls(k: f64, seconds: f64, (one, decay): (f64, f64)) -> Self {
		let [way, glide, velocity] = Self::given(k, seconds, (one, decay));
		let towards = if k == 0.0 { 0.0 } else { (seconds * one - way) / k };
		let [way, glide, velocity] = [towards, glide, velocity].map(|by| DMat3::from_diagonal(DVec3::splat(by)));
		Self { way, glide, velocity, ..Self::NONE }
	}

	/// The same with the `wind` that blew all the way. No piece comes before or after it then.
	#[inline(always)]
	pub fn in_wind(self, wind: Vec3) -> Self {
		let wind = wind.as_dvec3();
		Self { place: DAffine3 { translation: self.place.translation + self.drift * wind, ..self.place }, gained: self.gained + self.blown * wind, drift: DMat3::ZERO, blown: DMat3::ZERO, ..self }
	}

	/// This one with what the pulls of a time in it gave that was left out ([`Piece::pulled`]): towards the wind, as it was `turned` there, and
	/// by the `acceleration`. `pulled`: what came of a pull of 1 by now.
	pub fn with(self, pulled: &Self, (turned, acceleration): (DMat3, DVec3)) -> Self {
		Self {
			place: DAffine3 { translation: self.place.translation + pulled.glide * acceleration, ..self.place },
			gained: self.gained + pulled.velocity * acceleration,
			drift: self.drift + pulled.way * turned,
			blown: self.blown + pulled.velocity * turned,
			..self
		}
	}

	/// The same with their part gone by `moved` meanwhile, which takes them along.
	pub fn carried(self, moved: DAffine3) -> Self {
		let turned = moved.matrix3;
		Self {
			place: moved * self.place,
			way: turned * self.way,
			velocity: turned * self.velocity,
			glide: turned * self.glide,
			gained: turned * self.gained,
			drift: turned * self.drift,
			blown: turned * self.blown,
			..self
		}
	}

	/// This piece and then the `next`.
	pub fn then(self, next: &Self) -> Self {
		self.joined(next, &Joint { places: [1.0; 2], flown: 1.0, ways: [1.0; 2], gained: [1.0; 2] })
	}

	/// This piece and then the `next`, each product of the two times its factor.
	#[inline(always)]
	fn joined(self, next: &Self, by: &Joint) -> Self {
		let turned = next.place.matrix3;
		Self {
			place: DAffine3 { matrix3: turned * self.place.matrix3, translation: turned * self.place.translation * by.places[0] + next.place.translation * by.places[1] + next.glide * self.gained * by.flown },
			way: turned * self.way * by.ways[0] + next.way * self.velocity * by.ways[1],
			velocity: next.velocity * self.velocity,
			glide: turned * self.glide * by.ways[0] + next.glide * self.velocity * by.ways[1],
			gained: next.velocity * self.gained * by.gained[0] + next.gained * by.gained[1],
			drift: turned * self.drift * by.places[0] + next.drift * by.places[1] + next.way * self.blown * by.flown,
			blown: next.velocity * self.blown * by.gained[0] + next.blown * by.gained[1],
			..self
		}
	}

	/// `flights`, each by its share of them all: what lies between them, where a flight goes smoothly from one to the next.
	pub fn between<'a>(flights: impl Iterator<Item = (&'a Self, f64)>) -> Self {
		let nothing = DAffine3 { matrix3: DMat3::ZERO, translation: DVec3::ZERO };
		flights.fold(Self { place: nothing, velocity: DMat3::ZERO, ..Self::NONE }, |sum, (flight, share)| {
			Self {
				place: DAffine3 { matrix3: sum.place.matrix3 + flight.place.matrix3 * share, translation: sum.place.translation + flight.place.translation * share },
				way: sum.way + flight.way * share,
				velocity: sum.velocity + flight.velocity * share,
				glide: sum.glide + flight.glide * share,
				gained: sum.gained + flight.gained * share,
				drift: sum.drift + flight.drift * share,
				blown: sum.blown + flight.blown * share,
				locked: false,
			}
		})
	}

	/// Where a particle that left `place` at `velocity` is, and its velocity.
	pub fn of(&self, place: Vec3, velocity: Vec3) -> (Vec3, Vec3) {
		let (place, velocity) = (place.as_dvec3(), velocity.as_dvec3());
		((self.place.transform_point3(place) + self.way * velocity).as_vec3(), (self.velocity * velocity + self.gained).as_vec3())
	}
}

/// A flight that is joined of its pieces: as it is ([`Flight`]), or without what it has grown by ([`Ungrown`]).
#[doc(hidden)]
pub trait Piece: Copy {
	/// No time has gone by.
	const NONE: Self;
	/// [`Flight::under`] of any wind, which pulls only with a Drag over 0. Without an `acceleration`, out of all wind too.
	fn under(acceleration: Option<Vec3>, drag: f32, seconds: f64) -> Self;
	/// What comes of a pull of 1 in that time: the way gone towards a wind (`way`) and by an Acceleration (`glide`), and the velocity
	/// gained by either ([`Flight::with`]).
	fn pulled(drag: f32, seconds: f64) -> Self;
	/// [`Flight::carried`]
	fn carried(self, moved: DAffine3) -> Self;
	/// [`Flight::then`]
	fn then(self, next: &Self) -> Self;
	/// The same for one emitted LockedToPart or not.
	fn left(self, locked: bool) -> Self;
}

impl Piece for Flight {
	const NONE: Self = Self::NONE;

	fn under(acceleration: Option<Vec3>, drag: f32, seconds: f64) -> Self {
		Self::under(acceleration.unwrap_or_default(), drag, seconds).sheltered(acceleration.is_none() || drag <= 0.0)
	}

	fn pulled(drag: f32, seconds: f64) -> Self {
		Self::of_pulls(pull_back(drag), seconds, (1.0, (-pull_back(drag) * seconds).exp()))
	}

	fn carried(self, moved: DAffine3) -> Self {
		self.carried(moved)
	}

	fn then(self, next: &Self) -> Self {
		self.then(next)
	}

	fn left(self, locked: bool) -> Self {
		Self { locked, ..self }
	}
}

/// The factors of the products that two pieces are joined by ([`Flight::joined`]): of the place at the end of each, of the way the second goes by what
/// the first gained, of the way of each, and of the velocity gained in each.
struct Joint {
	places: [f64; 2],
	flown: f64,
	ways: [f64; 2],
	gained: [f64; 2],
}

/// How much the parts of a [`Flight`] can have grown, as powers of e: a negative Drag makes a velocity 2^1200 times as great in 20 seconds at -60, which
/// no number holds. All of them go by the time flown in proportion.
#[derive(Clone, Copy, Debug)]
struct Growth {
	velocity: f64,
	/// (the `glide`'s too)
	way: f64,
	/// Of all velocity it didn't leave with, the wind's too. -infinity: it has none
	gained: f64,
	/// Of the place's translation
	place: f64,
}

impl Growth {
	const NONE: Self = Self { velocity: 0.0, way: 0.0, gained: f64::NEG_INFINITY, place: 0.0 };

	fn each(self, change: impl Fn(f64) -> f64) -> Self {
		Self { velocity: change(self.velocity), way: change(self.way), gained: change(self.gained), place: change(self.place) }
	}
}

/// A [`Flight`] whose parts are divided by what they have grown: none is too great for a number then, and between two TimeScales they change
/// evenly, however fast it grows.
#[doc(hidden)]
#[derive(Clone, Copy, Debug)]
pub struct Ungrown {
	flight: Flight,
	growth: Growth,
}

impl Piece for Ungrown {
	const NONE: Self = Self { flight: Flight::NONE, growth: Growth::NONE };

	fn under(acceleration: Option<Vec3>, drag: f32, seconds: f64) -> Self {
		let velocity = -pull_back(drag) * seconds;
		let way = velocity.max(0.0);
		let flight = Flight::slowed(acceleration.unwrap_or_default(), drag, seconds, ((-way).exp(), (velocity - way).exp())).sheltered(acceleration.is_none() || drag <= 0.0);
		let pushed = flight.gained != DVec3::ZERO || flight.blown != DMat3::ZERO;
		let (gained, place) = if pushed { (way, way) } else { (f64::NEG_INFINITY, 0.0) };
		Self { flight: Flight { velocity: DMat3::IDENTITY, ..flight }, growth: Growth { velocity, way, gained, place } }
	}

	fn pulled(drag: f32, seconds: f64) -> Self {
		let velocity = -pull_back(drag) * seconds;
		let way = velocity.max(0.0);
		let flight = Flight::of_pulls(pull_back(drag), seconds, ((-way).exp(), (velocity - way).exp()));
		Self { flight, growth: Growth { velocity: way, way, ..Growth::NONE } }
	}

	fn carried(self, moved: DAffine3) -> Self {
		let moved = DAffine3 { translation: moved.translation * (-self.growth.place).exp(), ..moved };
		Self { flight: self.flight.carried(moved), ..self }
	}

	fn then(self, next: &Self) -> Self {
		let (a, b) = (self.growth, next.growth);
		let (flown, way, gained) = (b.way + a.gained, b.way + a.velocity, b.velocity + a.gained);
		let growth = Growth { velocity: a.velocity + b.velocity, way: a.way.max(way), gained: gained.max(b.gained), place: a.place.max(b.place).max(flown) };
		// (none that has grown as much as the whole is divided further, nor one of what isn't there at all)
		let by = |own: f64, whole: f64| if own == whole { 1.0 } else { (own - whole).exp() };
		let joint = Joint {
			places: [by(a.place, growth.place), by(b.place, growth.place)],
			flown: by(flown, growth.place),
			ways: [by(a.way, growth.way), by(way, growth.way)],
			gained: [by(gained, growth.gained), by(b.gained, growth.gained)],
		};
		Self { flight: self.flight.joined(&next.flight, &joint), growth }
	}

	fn left(mut self, locked: bool) -> Self {
		self.flight.locked = locked;
		self
	}
}

impl Ungrown {
	/// What lies between `flights`, by as many TimeScales from 0 up to the greatest: that by `scale`, a share of the greatest. `share`: how much each counts.
	pub fn between(flights: &[Self], scale: f64, share: impl Fn(usize) -> f64) -> Self {
		let growth = flights[flights.len() - 1].growth.each(|power| power * scale);
		let mut flight = Flight::between(flights.iter().enumerate().map(|(index, flight)| (&flight.flight, share(index))));
		if growth.place > 0.0 {
			// (what their part took them along by doesn't grow: that is all there is by a TimeScale of 0)
			let read: f64 = flights.iter().enumerate().map(|(index, flight)| (-flight.growth.place).exp() * share(index)).sum();
			flight.place.translation += flights[0].flight.place.translation * ((-growth.place).exp() - read);
		}
		Self { flight, growth }
	}

	/// The flight, grown.
	pub fn grown(self) -> Flight {
		// (in two steps: the whole can be a number where what it has grown by is none)
		let by = self.growth.each(|power| (power * 0.5).exp());
		let once = |Flight { place, way, velocity, glide, gained, drift, blown, locked }: Flight| Flight {
			place: DAffine3 { translation: place.translation * by.place, ..place },
			way: way * by.way,
			velocity: velocity * by.velocity,
			glide: glide * by.way,
			gained: gained * by.gained,
			drift: drift * by.place,
			blown: blown * by.gained,
			locked,
		};
		once(once(self.flight))
	}
}
