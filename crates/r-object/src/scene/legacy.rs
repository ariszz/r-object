//! Legacy effects (notes/render.md "Legacy effects"): Fire, Smoke, Sparkles, Explosion and the
//! ForceField instance are Studio's built-in particle effects. Each becomes the ParticleEmitters
//! that draw it, with Studio's textures (`content/textures/particles`) and the measured rates,
//! sizes, motion and light, scaled by the instance's properties; the renderer simulates and draws
//! them as any emitter's.

use glam::{Affine3A, Vec2, Vec3};
use rbx_dom_weak::Instance;
use rbx_dom_weak::types::Ref;

use super::load::Document;
use super::particles::{EMISSION_CAP, LEAST, NumberKeys, ParticleEmitter, Room, Takes};
use super::props;

#[doc(hidden)]
pub use r_object_scene::scene::legacy::in_scene;
pub(crate) use in_scene::SMOKE_LIFE;
use in_scene::{FIRE_RISE, FIRE_SPEED, Reference, fire_size, shares, smoke_most, smoke_size};

/// One particle system of a legacy effect at the effect's reference settings (Fire Size 5 and Heat
/// 9, Smoke Size 1 and RiseVelocity 1, ...); `read` scales it by the instance's properties.
#[derive(Clone, Debug, PartialEq)]
pub struct System {
	pub name: &'static str,
	pub texture: &'static str,
	/// Particles per second (0: only emitted, as an Explosion's).
	pub rate: f32,
	/// Particles an emit sends (an Explosion going off).
	pub count: u32,
	pub lifetime: (f32, f32),
	/// Studs per second along the emitter's up axis, spread within ±`spread` degrees.
	pub speed: (f32, f32),
	pub spread: f32,
	/// Spawn: a cube of this half-side about the emitter (0: its point), or a box of these half-sides
	/// (`spawn`, when not zero).
	pub radius: f32,
	pub spawn: Vec3,
	/// Studs the spawn sits along the emitter's up axis.
	pub offset: f32,
	/// Studs per second² along the emitter's up axis, and Drag.
	pub rise: f32,
	pub drag: f32,
	/// Studs per second² in the world, whichever way the emitter faces.
	pub drift: Vec3,
	/// Half the quad's side (ParticleEmitter Size) over the particle's life: (time 0..1, size), and its
	/// Squash (negative: wider than tall).
	pub size: Vec<(f32, f32)>,
	pub squash: f32,
	/// The Size sequence runs over this many seconds of age instead of the particle's life (Fire).
	pub size_seconds: Option<f32>,
	/// Transparency over life.
	pub transparency: Vec<(f32, f32)>,
	/// Each particle's opacity is drawn within this share of the keys' above or below it.
	pub opacity_spread: f32,
	/// Emitted light: Brightness (x = render::WHITE_RADIANCE · Brightness · colour² · texel²), LightEmission,
	/// LightInfluence.
	pub brightness: f32,
	pub light_emission: f32,
	pub light_influence: f32,
	/// Degrees, and degrees per second.
	pub rotation: (f32, f32),
	pub rot_speed: (f32, f32),
	/// Particles leave outwards, across the emitter's up axis (a ring), instead of along it, or in
	/// every direction from within a ball of `radius` (`sphere`).
	pub outwards: bool,
	pub sphere: bool,
	/// Colour over life (time 0..1, sRGB), times the effect's colour; none: the effect's colour.
	pub colors: Vec<(f32, Vec3)>,
	/// The share by which the texel's colour is mixed towards white (Fire's sparks).
	pub white_share: f32,
	/// What it takes of a view's room for 16,000 particles: a client's own numbers (`room`).
	pub room: Room,
	/// Texels show above this alpha threshold, over this width (width 0: the alpha as is).
	pub alpha_ramp: (f32, f32),
	/// Blends in linear light in the legacy effects' layer (no effect does now); else in the √ space with the
	/// ParticleEmitters: Fire (a client's ring-coded flames), Smoke (legacy-smoke-cover), and, in the recordings of 2026-12-24, Sparkles
	/// (live4-1), the Explosion (expl-1) and the ForceField (live5-1).
	pub linear: bool,
	/// The spin turns the texture within the quad, which stays upright.
	pub spin_texture: bool,
	/// Draws the particles of the system of this name (its random stream: the same births, places and
	/// turns), as Sparkles' white cores draw over their stars.
	pub stream: Option<&'static str>,
}

impl System {
	fn new(name: &'static str, texture: &'static str) -> Self {
		Self {
			name,
			texture,
			rate: 0.0,
			count: 0,
			lifetime: (1.0, 1.0),
			speed: (0.0, 0.0),
			spread: 0.0,
			radius: 0.0,
			spawn: Vec3::ZERO,
			offset: 0.0,
			rise: 0.0,
			drag: 0.0,
			drift: Vec3::ZERO,
			size: vec![(0.0, 1.0), (1.0, 1.0)],
			squash: 0.0,
			size_seconds: None,
			transparency: vec![(0.0, 0.0), (1.0, 0.0)],
			opacity_spread: 0.0,
			brightness: 1.0,
			light_emission: 0.0,
			light_influence: 0.0,
			rotation: (0.0, 360.0),
			rot_speed: (0.0, 0.0),
			outwards: false,
			sphere: false,
			colors: Vec::new(),
			white_share: 0.0,
			room: Room::OWN,
			alpha_ramp: (0.0, 0.0),
			linear: true,
			spin_texture: false,
			stream: None,
		}
	}
}

/// `R_OBJECT_TUNE_LEGACY="fire.flame.rate=50,..."` overrides a system's numbers (keys `<class>.<system>.
/// <field>`: rate, count, lifetime (both ends), lifetime0, lifetime1, speed, speed0, speed1, spread,
/// radius, spawnx, spawny, spawnz, offset, rise, drag, drift (along Z), brightness, emission, influence, size (scales
/// every key), start and grow (a two-key size's first value and growth), squash, opacity (scales
/// every key's opacity), spin, white, threshold, width, linear); the calibration fits read
/// through it.
fn tune(class: &str, mut system: System) -> System {
	let Ok(list) = std::env::var("R_OBJECT_TUNE_LEGACY") else {
		return system;
	};
	let prefix = format!("{class}.{}.", system.name);
	for pair in list.split(',') {
		let Some((key, value)) = pair.split_once('=') else {
			continue;
		};
		let Some(field) = key.trim().strip_prefix(prefix.as_str()) else {
			continue;
		};
		let Ok(value) = value.trim().parse::<f32>() else {
			continue;
		};
		match field {
			"rate" => system.rate = value,
			"count" => system.count = value.max(0.0) as u32,
			"lifetime" => system.lifetime = (value, value),
			"lifetime0" => system.lifetime.0 = value,
			"lifetime1" => system.lifetime.1 = value,
			"speed" => system.speed = (value, value),
			"speed0" => system.speed.0 = value,
			"speed1" => system.speed.1 = value,
			"spread" => system.spread = value,
			"radius" => system.radius = value,
			"rise" => system.rise = value,
			"drag" => system.drag = value,
			"drift" => system.drift.z = value,
			"brightness" => system.brightness = value,
			"emission" => system.light_emission = value,
			"influence" => system.light_influence = value,
			"size" => system.size.iter_mut().for_each(|key| key.1 *= value),
			"opacity" => system.transparency.iter_mut().for_each(|key| key.1 = 1.0 - (1.0 - key.1) * value),
			"spin" => system.rot_speed = (-value, value),
			"white" => system.white_share = value,
			"threshold" => system.alpha_ramp.0 = value,
			"width" => system.alpha_ramp.1 = value,
			"linear" => system.linear = value > 0.5,
			"squash" => system.squash = value,
			"spawnx" => system.spawn.x = value,
			"spawny" => system.spawn.y = value,
			"spawnz" => system.spawn.z = value,
			"offset" => system.offset = value,
			"grow" => {
				let first = system.size.first().map_or(0.0, |key| key.1);
				system.size = vec![(0.0, first), (1.0, first + value)];
			}
			"start" => {
				let growth = system.size.last().map_or(0.0, |key| key.1) - system.size.first().map_or(0.0, |key| key.1);
				system.size = vec![(0.0, value), (1.0, value + growth)];
			}
			_ => {}
		}
	}
	system
}

/// The room of a system whose particles stand for `each` of a client's, its turn `later` places after its own.
///
/// How many particles a client's effects take of a view's 16,000, and that each of their systems is an emitter of its own there, left out or
/// drawn whole (recordings limit3 to limit5 of 2026-12-28, studio-automation, two takes: after one emitter that leaves a known room and
/// the effect, a row of emitters of 1024, 512 ... 1 particles shows by which of them are drawn what is left; recorded_crowd_tests):
/// - Fire: 86 in the flame, 148 in the sparks, whatever its Size and Heat. Smoke: 35.
/// - Sparkles: 39 stars, and 9 of a system of small dots, where ours draws a core on every star.
/// - ForceField: 40 in the rings, then 16 stars, then 30 in the shield.
/// - Explosion: two systems of fire and one of sparks, 100 each, then 6 in the ring, 120 in the smoke, 4 in the flash: 430 for 0.35 s, 427 at
///   0.5 s, 377 at 0.6, 275 from 0.7 to 1, 246 at 1.4, none from 1.5. Ours has one fireball for the two of fire, and its systems' lives are those
///   of what shows of them: 326 at 0.6 s, 320 from 0.7 to 1.2, then 120 to 1.6.
fn room(each: f32, later: i32) -> Room {
	Room { takes: Takes::Each(each), later, half: None }
}

/// The same of an Explosion's. All of one 160 studs off goes before a ParticleEmitter at 31 and one 200 off after it; 250 off it goes before
/// emitters at 117 and 300 off after them: its systems' boxes reach from 133 to 169 studs, far more than its particles fly.
fn blast_room(each: f32, later: i32) -> Room {
	Room { half: Some(150.0), ..room(each, later) }
}

/// Fire's systems at Size 5, Heat 9 (notes/render.md "Legacy effects": which of these numbers recording live-1 of
/// 2026-12-24 confirms): one flame (fire_main.dds) and one spark (fire_sparks_main.dds) a
/// frame, both blending in the √ space as ParticleEmitters do, the spark after the flame. The flame, of
/// Color: its texel's stored colour times its alpha gives the light (31.2 (g a)² of Color² at 0 EV for
/// a white one; the texture's colour is not unpremultiplied), it covers 0.394 a in the √ space
/// (LightEmission 0.606); its life 0.95-1.5 s, its opacity up over the first 0.16 of it and down over
/// the last 0.25; it shrinks by its age, 0.645 Size across at birth less 0.46 Size a second, turning
/// at up to 70 degrees a second either way. The spark, of SecondaryColor, adds its light (7.8 at 0 EV for
/// a white texel) with its texel's colour mixed halfway towards white (its black texels give 0.24 of
/// white ones' light), its life 1.55-2.6 s, its opacity holding 0.89 from 0.58 of it, falling from
/// 0.69 to 0.27 at its end; 0.185 Size across less 0.061 Size a second, turning on its own. Both leave
/// from within 0.04 Size (the spark 0.06) of the emitter at 0.0894 Heat + 0.0069 Size² studs a second,
/// rising 0.28 Heat + 0.008 Size² a second² (`fire_motion`).
fn fire_systems() -> Vec<System> {
	// the flame's half side by age over 1.5 s (zero from 1.40 s), its opacity over its life
	let flame = System {
		rate: 60.0,
		lifetime: (0.95, 1.5),
		speed: (FIRE_SPEED, FIRE_SPEED),
		spread: 5.0,
		radius: 0.175,
		rise: FIRE_RISE,
		size: vec![(0.0, 1.6125), (0.9348, 0.0), (1.0, 0.0)],
		size_seconds: Some(1.5),
		transparency: vec![(0.0, 0.83), (0.075, 0.32), (0.125, 0.10), (0.175, 0.0), (0.725, 0.0), (0.775, 0.024), (0.825, 0.088), (0.875, 0.262), (0.925, 0.563), (0.975, 0.755), (1.0, 0.85)],
		brightness: 31.19 / crate::render::particles::PARTICLE_RADIANCE,
		light_emission: 0.606,
		rot_speed: (-70.0, 70.0),
		linear: false,
		room: room(1.17, 0),
		..System::new("flame", "rbxasset://textures/particles/fire_main.dds")
	};
	// the spark's half side by age over 2.6 s; its colour cools a little at mid-life (red and green 0.82
	// and 0.87 of blue)
	let sparks = System {
		rate: 60.0,
		lifetime: (1.55, 2.6),
		speed: (0.8 * FIRE_SPEED, 0.8 * FIRE_SPEED),
		spread: 5.0,
		radius: 0.3,
		rise: 1.24 * FIRE_RISE,
		drag: 0.397,
		size: vec![(0.0, 0.4625), (1.0, 0.0681)],
		size_seconds: Some(2.6),
		transparency: vec![(0.0, 0.62), (0.075, 0.16), (0.125, 0.044), (0.175, 0.0), (0.3, 0.0), (0.375, 0.036), (0.475, 0.076), (0.575, 0.109), (0.675, 0.109), (0.725, 0.142), (0.775, 0.264), (0.825, 0.377), (0.875, 0.465), (0.925, 0.578), (0.975, 0.673), (1.0, 0.72)],
		colors: vec![(0.0, Vec3::ONE), (0.2, Vec3::ONE), (0.65, Vec3::new(0.82, 0.87, 1.0)), (1.0, Vec3::new(0.92, 0.93, 1.0))],
		brightness: 7.8 / crate::render::particles::PARTICLE_RADIANCE,
		light_emission: 1.0,
		white_share: 0.49,
		rot_speed: (-65.0, 65.0),
		linear: false,
		room: room(1.19, 0),
		..System::new("sparks", "rbxasset://textures/particles/fire_sparks_main.dds")
	};
	vec![flame, sparks]
}

/// How large a Sparkles star's white core is beside the star (measured with the stars, `sparkles_systems`; it only happens to lie near 1/π).
#[allow(clippy::approx_constant)]
#[doc(hidden)]
pub const SPARKLES_CORE: f32 = 0.318;

/// Sparkles' systems: stars in SparkleColor, and a small white core over each that doesn't take the colour (the same particles:
/// `System::stream`). Read off recordings live3-1 and live4-1 of 2026-12-24 (studio-automation, Studio 0.751 at its normal pace): 15
/// Sparkles a picture with one star each, 0.08 to 1.33 s old, white, red and blue before black, white and black before gray, so that
/// each star's light, cover and core show by themselves.
/// - 510 stars lie where 4.75 to 5.25 studs a second put them, straight on, from a box 0.25 studs either way, in directions spread
///   evenly over a little more than the upper half of a sphere (100 degrees; 90 and 110 fit clearly worse).
/// - The sprite is read at the level a graphics card picks for a star's size: read whole, the stars fit as well but come out with a third of
///   the cores' light and 0.87 of the stars', because this sprite's coarser levels lose light.
/// - A star grows evenly from 0.5 to 1.2 studs either way over its life of 1.33 s, is turned by any angle, and fades in its last third.
/// - Its light changes with its age, white at first, then faintly red, green and yellow.
/// - One Sparkles has 30 a second: at that rate steady ones, which nothing else was fitted on, are drawn with 0.93 to 0.95 of the recorded
///   light over black, 0.91 to 0.95 over gray and 1.06 of the darkening by black ones.
fn sparkles_systems() -> Vec<System> {
	let stars = System {
		rate: 30.0,
		lifetime: (1.333, 1.333),
		speed: (4.75, 5.25),
		spread: 100.0,
		radius: 0.25,
		size: vec![(0.0, 0.462), (1.0, 1.204)],
		transparency: vec![(0.0, 0.0), (0.614, 0.0), (1.0, 1.0)],
		brightness: 3.288,
		// a star covers 0.45 of what is behind it where its texture is whole
		light_emission: 0.551,
		colors: [
			(0.0, 0.954, 0.954, 0.954),
			(0.1, 0.929, 0.929, 0.929),
			(0.2, 0.873, 0.827, 0.844),
			(0.3, 0.739, 0.617, 0.621),
			(0.4, 0.457, 0.417, 0.431),
			(0.5, 0.416, 0.396, 0.397),
			(0.6, 0.495, 0.519, 0.445),
			(0.7, 0.703, 0.601, 0.569),
			(0.8, 0.68, 0.669, 0.62),
			(0.9, 0.941, 0.917, 1.0),
			(1.0, 0.941, 0.917, 1.0),
		]
		.map(|(time, red, green, blue)| (time, Vec3::new(red, green, blue)))
		.to_vec(),
		linear: false,
		room: room(0.975, 0),
		..System::new("stars", "rbxasset://textures/particles/sparkles_main.dds")
	};
	let cores = System {
		name: "cores",
		stream: Some("stars"),
		size: stars.size.iter().map(|&(time, size)| (time, size * SPARKLES_CORE)).collect(),
		transparency: vec![(0.0, 0.9), (0.1, 0.71), (0.2, 0.66), (0.3, 0.67), (0.4, 0.39), (0.5, 0.0), (0.6, 0.21), (0.7, 0.44), (0.8, 0.62), (0.9, 0.9), (1.0, 1.0)],
		brightness: 0.368,
		light_emission: 1.0,
		colors: Vec::new(),
		room: room(0.22, 0),
		..stars.clone()
	};
	vec![stars, cores]
}

/// Smoke's puffs at RiseVelocity 1 for `size` and `opacity`: white (Color tints them), lit, blending as ParticleEmitters do
/// (legacy-smoke-cover: the √-space blend, inverted per pixel, gives the same coverage for white puffs over a dark wall and black ones
/// over a lit panel; in linear light a black puff would hide 1.9 stud² where it hides 16). Read off the first puffs of 40 Smokes at a time
/// (simulator recordings, Roblox Studio 0.751: black before a gray wall, RiseVelocity -4 to 25, Size 0.1 to 5, frozen 0.05 to 5.2 s
/// after they were switched on), each of them the texture itself:
/// - The first puff leaves a seventh of a second after the Smoke is switched on, as a ParticleEmitter's would at Rate 7 (their widths give 0.136 s
///   between Enabled and the puff's first moment), then one every seventh: always-on Smokes all cover the same, 1.04, 5.9 and 16.2 stud² after 1, 2 and 3 s
///   at Opacity 0.1.
/// - It leaves within a stud of the emitter each way, evenly, in a box that turns with it: from a point-sized part, an 8 x 2 x 8 and a 2 x 8 x 2
///   one and from an Attachment alike.
/// - It leaves at 0.836 to 0.997 of RiseVelocity, up to 27.8 degrees off either way, and slows by a Drag of 0.1: that gives the mean and the scatter
///   of the puffs at nine velocities and ages (27 numbers, misfit 13.7 in standard errors squared; without the Drag 54.7, with 0.2 44.3).
/// - It is pulled along the world's +Z by 0.38 studs a second², with no wind and whichever way its part is turned: seen from the side 87 puffs
///   lay 0.58, 0.80 and 1.98 studs that way at 1.8, 2.4 and 3.3 s (0.38 ± 0.02), and before and behind panels 540 from the front and from
///   behind showed as much as 0.38 gives, at Sizes 0.1 to 5 and at every age alike. A Fire isn't.
/// - It starts 2 Size studs across and grows 4 studs a second (a straight line to the end, at Sizes 0.1 to 5).
/// - Its cover is Opacity times the texel's alpha times 0.2, 0.42, 0.79, 0.84 and 0.97 at 0.01, 0.16, 0.36, 0.46 and 0.86 s, 1 from 1.5 to 3.3 s,
///   then 0.84, 0.73, 0.51 and 0.24 at 3.66, 3.86, 4.26 and 4.76 s, and none is left at 5.06 s.
/// - It is turned by up to about 120 degrees either way.
fn smoke_system(size: f32, opacity: f32) -> System {
	let fade = |share: f32| 1.0 - opacity * share;
	System {
		rate: 7.0,
		lifetime: (SMOKE_LIFE, SMOKE_LIFE),
		speed: (0.836, 0.997),
		spread: 27.8,
		drag: 0.1,
		drift: Vec3::new(0.0, 0.0, 0.38),
		radius: 1.0,
		size: vec![(0.0, size), (1.0, smoke_most(size))],
		transparency: vec![(0.0, fade(0.17)), (0.08, fade(0.82)), (0.2, fade(0.97)), (0.3, fade(1.0)), (0.674, fade(1.0)), (1.0, fade(0.115))],
		rotation: (-120.0, 120.0),
		rot_speed: (-10.0, 10.0),
		light_influence: 1.0,
		linear: false,
		..System::new("puffs", "rbxasset://textures/particles/smoke_main.dds")
	}
}

/// The ForceField's systems about its middle (`forcefield_mount`), fitted to recording live5-1 of 2026-12-24 (studio-automation, Studio
/// 0.751 at its normal pace: one shield round an invisible R6 character, 3.3 s after it was put in, 43 pictures from eight sides before
/// a black wall and a gray one; `notes/render.md` "Legacy effects"). It looks the same from every side at one height, so all of it faces
/// the camera, and it blends in the root of light, as ParticleEmitters do. The figures are fitted to the mean picture, how many
/// sprites there are to how much the pictures differ; a still doesn't show how the rings turn and grow in time.
/// - The shield, forcefield_glow_main as it is, its own faint alpha its cover: the same in every picture within 1 %. It lets 0.84 of
///   the wall through at the rim, where one disc would let 0.95: 3.6 discs, their light's root 8.05 times their cover. Their sizes give
///   the soft fringe outside the rim. (Recorded, they also lie up to 0.2 studs apart across the screen, which is not drawn.)
/// - Two systems of rings (forcefield_vortex_main), 3.3 alive in each: 8 and 7 studs wide, 5 and 4 tall, their texture turning in the
///   upright quad; white ones above the middle and pink ones under it (1 : 0.70 : 0.72).
/// - Warm stars rising 4.25 to 4.75 studs a second out of the middle, seen to 6 studs up, 0.28 studs across (their sprite read at the
///   coarser level a graphics card picks: 0.020 off, read whole 0.030).
///
/// Their colours: FORCEFIELD_COLORS.
fn forcefield_systems() -> Vec<System> {
	// (`later`: a client's one system of rings takes its turn first, then the stars, then its one shield)
	let all = |all: f32, later: i32| Room { takes: Takes::All(all), later, half: None };
	let disc = |name: &'static str, size: f32, opacity: f32, later: i32| System {
		rate: 10.0,
		lifetime: (0.1, 0.1),
		size: vec![(0.0, size), (1.0, size)],
		transparency: vec![(0.0, 1.0 - opacity), (1.0, 1.0 - opacity)],
		brightness: 33.5,
		linear: false,
		room: all(7.5, later),
		..System::new(name, "rbxasset://textures/particles/forcefield_glow_main.dds")
	};
	let rings = |name: &'static str, offset: f32, spawn: Vec3, size: f32, squash: f32, brightness: f32, later: i32| System {
		rate: 2.75,
		lifetime: (1.0, 1.4),
		spawn,
		offset,
		size: vec![(0.0, 0.6 * size), (1.0, size)],
		squash,
		brightness,
		light_emission: 0.94,
		rot_speed: (-180.0, 180.0),
		spin_texture: true,
		linear: false,
		room: all(20.0, later),
		..System::new(name, "rbxasset://textures/particles/forcefield_vortex_main.dds")
	};
	let stars = System {
		rate: 11.0,
		lifetime: (1.0, 1.4),
		spawn: Vec3::new(1.1, 0.5, 1.1),
		offset: 0.36,
		speed: (4.25, 4.75),
		spread: 14.0,
		size: vec![(0.0, 0.14), (1.0, 0.14)],
		transparency: vec![(0.0, 0.0), (0.8, 0.0), (1.0, 1.0)],
		brightness: 4.966,
		light_emission: 0.83,
		linear: false,
		room: all(16.0, -5),
		..System::new("stars", "rbxasset://textures/particles/sparkles_main.dds")
	};
	vec![
		disc("fringe", 5.211, 0.583, 3),
		disc("rim", 5.016, 1.0, 2),
		disc("glow", 4.827, 1.0, 1),
		disc("inner", 4.588, 1.0, 0),
		rings("rings", 0.82, Vec3::new(0.08, 0.66, 0.08), 3.126, -0.298, 0.18, -4),
		rings("pink", -0.18, Vec3::new(0.15, 0.83, 0.15), 2.495, -0.386, 0.752, -5),
		stars,
	]
}

/// The colours of `forcefield_systems` (sRGB: the ratios of the measured light's roots).
const FORCEFIELD_COLORS: [Vec3; 7] = [Vec3::ONE, Vec3::ONE, Vec3::ONE, Vec3::ONE, Vec3::new(0.97, 1.0, 0.97), Vec3::new(1.0, 0.7, 0.72), Vec3::new(1.0, 0.87, 0.88)];

/// An Explosion's systems (whatever its BlastRadius), all sent at once when it goes off, back to front, fitted to recording expl-1 of 2026-12-24
/// (studio-automation, Studio 0.751 at its normal pace, 139 pictures of eight Explosions each, 2 to 110 frames old, before a black wall and a gray one,
/// at exposure -2 and 0, every picture's age from its own frame's clock; `notes/render.md` "Legacy effects"). They blend in the root of light, as
/// ParticleEmitters do: so read, the flash and the ring cover nothing and red and blue give one cover. The figures are fitted to the means over all
/// Explosions of one age of the light and of the cover by distance from the middle, and to how even one Explosion is all round: with 16 and 11
/// sprites in the fireball and the smoke one Explosion is three times as uneven as recorded (at 18 frames its light differs by 0.34 and 0.47 of the
/// mean round circles of 1.5 to 3.5 and 4 to 6 studs, recorded 0.07 and 0.15), with 64 and 55 by 0.09 and 0.16. How the sprites move is what fits, not known.
/// - A flash (explosion01_implosion_main) behind the rest, its light 0.52 : 0.84 : 1, 45 studs across and shrinking, there for 6 to 23 frames (24 %
///   are gone at 10). Its strength differs by 23 % either way from one to the next.
/// - A ring (explosion01_shockwave_main) rushing out 191 studs a second, fading over 41 frames, its strength 56 % either way.
/// - 45 sparks thrown out every way, 59 to 97 studs a second under Drag 3.1, shrinking evenly to nothing at 34 frames.
/// - A fireball (explosion01_core_main), its light 1 : 0.222 : 0.06 at every age: red 5.75 in the middle at 10 frames, 1.2 at 16, 0.46 at 23, 0.085 at 37.
/// - Smoke over it (explosion01_smoke_main), black: from 10 frames on the fireball is brighter at its edge than in its middle. It lets 0.04 of the wall
///   through the middle at 19 frames, 0.12 at 37, 0.28 at 51, 0.46 at 61, 0.79 at 76 and all of it at 110.
fn explosion_systems() -> Vec<System> {
	let opacity = |keys: &[(f32, f32)]| keys.iter().map(|&(time, value)| (time, 1.0 - value)).collect::<Vec<_>>();
	let flash = System {
		count: 1,
		lifetime: (0.102, 0.375),
		size: vec![(0.0, 22.475), (0.25, 21.027), (0.5, 18.69), (0.75, 15.837), (1.0, 12.586)],
		transparency: opacity(&[(0.0, 0.81), (0.95, 0.81), (1.0, 0.0)]),
		opacity_spread: 0.235,
		brightness: 4.602,
		light_emission: 1.0,
		linear: false,
		room: blast_room(4.0, 4),
		..System::new("flash", "rbxasset://textures/particles/explosion01_implosion_main.dds")
	};
	let ring = System {
		count: 1,
		lifetime: (0.687, 0.687),
		size: vec![(0.0, 2.258), (0.25, 33.804), (0.5, 62.959), (0.75, 89.903), (1.0, 114.804)],
		transparency: opacity(&[(0.0, 0.642), (0.025, 0.604), (0.05, 0.577), (0.1, 0.532), (0.2, 0.455), (0.35, 0.354), (0.5, 0.264), (0.75, 0.127), (1.0, 0.0)]),
		opacity_spread: 0.557,
		brightness: 2.267,
		light_emission: 1.0,
		linear: false,
		room: blast_room(6.0, 1),
		..System::new("ring", "rbxasset://textures/particles/explosion01_shockwave_main.dds")
	};
	let sparks = System {
		count: 45,
		lifetime: (0.57, 0.57),
		speed: (59.06, 97.07),
		drag: 3.06,
		radius: 0.21,
		sphere: true,
		size: vec![(0.0, 1.3), (1.0, 0.0)],
		brightness: 0.253,
		light_emission: 1.0,
		linear: false,
		room: blast_room(2.22, -1),
		..System::new("sparks", "rbxasset://textures/particles/explosion01_core_main.dds")
	};
	let fireball = System {
		count: 64,
		lifetime: (1.267, 1.267),
		speed: (9.361, 27.124),
		drag: 4.317,
		radius: 1.074,
		sphere: true,
		size: vec![(0.0, 5.734), (0.053, 4.504), (0.092, 4.397), (0.132, 5.686), (0.171, 4.829), (0.25, 6.501), (0.355, 7.156), (0.487, 6.944), (0.671, 6.164), (1.0, 4.785)],
		transparency: opacity(&[(0.0, 0.584), (0.053, 0.584), (0.092, 0.584), (0.132, 0.203), (0.171, 0.275), (0.25, 0.144), (0.355, 0.091), (0.487, 0.098), (0.671, 0.026), (1.0, 0.0)]),
		brightness: 38.694,
		colors: [(0.0, 0.833), (0.039, 0.912), (0.053, 1.0), (0.072, 0.817), (0.092, 0.667), (0.112, 0.615), (0.132, 0.567), (0.151, 0.618), (0.171, 0.673), (0.211, 0.625), (0.25, 0.581), (0.303, 0.495), (0.355, 0.421), (0.421, 0.196), (0.487, 0.091), (0.579, 0.11), (0.671, 0.132), (1.0, 0.01)].map(|(time, light): (f32, f32)| (time, Vec3::new(1.0, 1.021, 0.955) * light)).to_vec(),
		linear: false,
		room: blast_room(3.125, -3),
		..System::new("fireball", "rbxasset://textures/particles/explosion01_core_main.dds")
	};
	let smoke = System {
		count: 55,
		lifetime: (1.6, 1.6),
		speed: (3.139, 16.543),
		drag: 0.102,
		radius: 0.0,
		sphere: true,
		size: vec![(0.0, 1.0), (0.042, 1.465), (0.073, 1.921), (0.104, 3.023), (0.135, 4.543), (0.198, 5.378), (0.281, 5.189), (0.385, 4.563), (0.531, 3.493), (0.792, 4.939), (1.0, 7.035)],
		transparency: opacity(&[(0.0, 0.0), (0.042, 0.0), (0.073, 0.0), (0.104, 0.021), (0.135, 0.048), (0.198, 0.09), (0.281, 0.12), (0.385, 0.098), (0.531, 0.478), (0.792, 0.126), (1.0, 0.0)]),
		brightness: 0.0,
		linear: false,
		room: blast_room(2.18, -1),
		..System::new("smoke", "rbxasset://textures/particles/explosion01_smoke_main.dds")
	};
	vec![flash, ring, sparks, fireball, smoke]
}

/// The colours of `explosion_systems` (sRGB): the roots of their light's ratios against their textures'.
const EXPLOSION_COLORS: [Vec3; 5] = [Vec3::new(0.72, 0.915, 1.0), Vec3::new(0.97, 0.99, 1.0), Vec3::new(1.0, 0.73, 0.38), Vec3::ONE, Vec3::ONE];

/// Where a ForceField draws: in a Model, about the UpperTorso of an R15 Humanoid named Humanoid and else the Torso, 0.36 studs under
/// its centre (recording live5-1 of 2026-12-24: the shield's middle from the side; from straight above 0.1 over it on the screen); anywhere else, a part included, at the world's
/// origin. The part it stands on, or none. The docs say one in a BasePart emits from the part's Position; Studio 0.751 draws its
/// shield about the origin instead: a ForceField in a 1-stud part at (10, 0.5, 10) shows none about that part and a shield about
/// the origin, in Edit and from a play test's client (studio-harness 3d-draw/audit-fire-smoke-sparkles/2026-12-18-212120-c6258d,
/// 3d-draw-play/audit-fire-smoke-sparkles/2026-12-18-212357-c63faa), and the board's one in a Model of a part at (0, 3, 0) and no
/// Humanoid stands on the floor about the origin too.
fn forcefield_mount(document: &Document, parent: Ref) -> (Vec3, Ref) {
	let torso = document.dom.get_by_ref(parent).filter(|model| props::is_a(model, "Model")).and_then(|model| {
		let children: Vec<&Instance> = model.children().iter().filter_map(|child| document.dom.get_by_ref(*child)).collect();
		let r15 = children.iter().any(|child| child.class == "Humanoid" && child.name == "Humanoid" && props::enum_value(child, "RigType", 0) == 1);
		let name = if r15 { "UpperTorso" } else { "Torso" };
		children.into_iter().find(|child| child.name == name && props::is_a(child, "BasePart")).map(|torso| torso.referent())
	});
	match torso.and_then(|torso| Some((props::cframe(document.dom.get_by_ref(torso)?, "CFrame")?, torso))) {
		Some((cframe, torso)) => (Vec3::from(cframe.translation) - Vec3::Y * 0.36, torso),
		None => (Vec3::ZERO, Ref::none()),
	}
}

/// The world CFrame an effect parented to `parent` emits from: a part's CFrame or an attachment's
/// (bone's) world CFrame; None elsewhere.
const WIND_DRAG: f32 = 0.397;

fn emitter_frame(document: &Document, parent: Ref) -> Option<Affine3A> {
	let instance = document.dom.get_by_ref(parent)?;
	if props::is_a(instance, "Attachment") {
		super::beams::world_cframe(document, parent)
	} else if props::is_a(instance, "BasePart") {
		props::cframe(instance, "CFrame")
	} else {
		None
	}
}

fn keys(points: &[(f32, f32)]) -> NumberKeys {
	points.iter().map(|&(time, value)| (time, value, 0.0)).collect()
}

/// Where and how an effect's systems emit: the frame (its up axis the emission direction), what it
/// follows in a playback, its quads `scale` times the reference size, its speed and rise those
/// factors times the reference's, and its switches.
#[derive(Clone, Copy)]
struct Placement {
	frame: Affine3A,
	mount: Ref,
	scale: f32,
	speed: f32,
	rise: f32,
	enabled: bool,
	time_scale: f32,
	/// The instance's LocalTransparencyModifier.
	faded: f32,
	wind: Vec3,
}

/// The box a system's particles leave from.
fn spawn_box(system: &System, scale: f32) -> Vec3 {
	if system.sphere {
		Vec3::splat((2.0 * system.radius * scale).max(1e-3))
	} else if system.outwards {
		Vec3::splat(1e-3)
	} else if system.spawn != Vec3::ZERO {
		2.0 * system.spawn * scale
	} else {
		Vec3::splat(2.0 * system.radius * scale)
	}
}

/// A ParticleEmitter drawing `system` of the effect `referent` at `placement` in `color` (sRGB).
fn emitter(document: &Document, referent: Ref, class: &str, system: System, placement: &Placement, color: Vec3) -> ParticleEmitter {
	let system = tune(class, system);
	let path = format!("{}#{}", document.path_of(referent), system.name);
	let Placement { frame, mount, scale, speed, rise, enabled, time_scale, faded, wind } = *placement;
	let mut transparency: NumberKeys = system.transparency.iter().map(|&(time, value)| (time, value, (1.0 - value) * system.opacity_spread)).collect();
	props::fade_keys(&mut transparency, faded);
	let drag = if wind != Vec3::ZERO && system.drag <= 0.0 { WIND_DRAG } else { system.drag };
	let up = Vec3::from(frame.matrix3.y_axis).normalize_or(Vec3::Y);
	let frame = frame * Affine3A::from_translation(Vec3::Y * system.offset);
	// outwards: a cylinder about the frame's up axis (a ParticleEmitter's cylinder runs along its
	// part's X axis) of no size, its particles leaving radially
	let frame = if system.outwards { frame * Affine3A::from_rotation_z(std::f32::consts::FRAC_PI_2) } else { frame };
	let stream = system.stream.map_or(path.clone(), |name| format!("{}#{name}", document.path_of(referent)));
	let seed = stream.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x100_0000_01b3));
	ParticleEmitter {
		path,
		cframe: frame,
		size: spawn_box(&system, scale),
		attachment: system.radius <= 0.0 && system.spawn == Vec3::ZERO && !system.outwards && !system.sphere,
		enabled,
		rate: system.rate,
		lifetime: system.lifetime,
		speed: (system.speed.0 * speed, system.speed.1 * speed),
		spread_angle: Vec2::splat(system.spread),
		acceleration: up * system.rise * rise + system.drift,
		drag,
		velocity_inheritance: 0.0,
		locked_to_part: false,
		emission_direction: 1,
		shape: if system.sphere {
			1
		} else if system.outwards {
			2
		} else {
			0
		},
		shape_in_out: 0,
		shape_style: 0,
		shape_partial: 1.0,
		rotation: system.rotation,
		rot_speed: system.rot_speed,
		size_keys: system.size.iter().map(|&(time, value)| (time, value * scale, 0.0)).collect(),
		squash: keys(&[(0.0, system.squash), (1.0, system.squash)]),
		transparency,
		color: if system.colors.is_empty() { vec![(0.0, color)] } else { system.colors.iter().map(|&(time, value)| (time, value * color)).collect() },
		light_emission: system.light_emission,
		light_influence: system.light_influence,
		brightness: system.brightness,
		texture: Some(system.texture.to_string()),
		orientation: 0,
		z_offset: 0.0,
		time_scale,
		flipbook_layout: 0,
		flipbook_mode: 0,
		flipbook_framerate: (1.0, 1.0),
		flipbook_start_random: false,
		flipbook_blend_frames: false,
		flipbook_size: (1, 1),
		bursts: Vec::new(),
		referent: Some(referent),
		births: None,
		clocks: (0.0, 0.0),
		follow: None,
		seed,
		emit_count: (system.count > 0).then_some(system.count),
		mount: Some(mount),
		// (the world lights a Smoke, whose light has a limit: recorded_effect_light_tests)
		cap: if system.light_influence > 0.0 { -EMISSION_CAP } else { f32::MAX },
		linear: system.linear,
		white_share: system.white_share,
		room: system.room,
		size_seconds: system.size_seconds,
		alpha_ramp: system.alpha_ramp,
		reckoned: None,
		reference: Some(Reference { speed: system.speed.1, largest: system.size.iter().map(|&(_, value)| value).fold(0.0, f32::max), rise: system.rise, spawn: spawn_box(&system, 1.0) }),
		spin_texture: system.spin_texture,
		wind,
		layers: None,
		born_with: None,
		flights: None,
	}
}

/// Gives an effect's emitters the box they are ordered by among the see-through things at their depth (`ParticleEmitter::reach`: the nearest
/// draws first, under the others). A client orders its effects by such boxes too, but our systems are fits to what shows of them, and their
/// own flights' boxes end a little beside where its effects change sides. Recording ties-1 of 2026-12-25 (studio-automation, two takes alike,
/// at most 24 things in view): effects of each kind beside still squares of 1 to 21 studs and beside one another, level and from 45 degrees above
/// and below. These boxes give 51 of its 52 pairs, the last a tie:
/// - Fire: flame and sparks go together, the sparks over the flame from either side. A square of Size 1 lies over a Fire of Size 5 and one of 1.4
///   under it; from above one of 6.6 over it and one of 8 under it. So it is narrow and tall: 0.125 Size either way, 0.36 Size at its foot and
///   1.3 times its sparks' flight.
/// - Sparkles: a square of Size 7 lies over them, one of 7.5 under them, where the stars' flights reach 8.45.
/// - Smoke: at Size 5 squares up to 21 lie over it, at Size 1 up to about 15 (r-object PR 97): its puffs' flights without their drift
///   (`System::drift`) and Size studs more.
/// - Explosion: its layers go one by one. The flash, the ring and the fireball lie under squares of 2 to 45, the sparks and the smoke over them. (Of
///   the fire only the bright part of the first half second does; a dimmer one after it lies over the squares, which one fireball can't show.)
/// - ForceField: not recorded beside others; its systems go together by the box round all their flights.
fn reckon(class: &str, size: f32, mut systems: Vec<ParticleEmitter>) -> Vec<ParticleEmitter> {
	const UNDER: (Vec3, Vec3) = (Vec3::splat(-1e6), Vec3::splat(1e6));
	const OVER: (Vec3, Vec3) = (Vec3::splat(-LEAST), Vec3::splat(LEAST));
	let flights: Vec<_> = systems.iter().map(ParticleEmitter::flights).collect();
	let boxes = match class {
		"fire" => {
			let (low, high) = flights[1];
			let (across, foot) = ((0.125 * size).max(LEAST), (0.36 * size).max(LEAST));
			vec![(Vec3::new(-across, (1.3 * low.y).min(-foot), -across), Vec3::new(across, (1.3 * high.y).max(foot), across)); systems.len()]
		}
		"sparkles" => vec![(flights[0].0 * 0.888, flights[0].1 * 0.888); systems.len()],
		"smoke" => {
			let (low, high) = ParticleEmitter { acceleration: Vec3::ZERO, ..systems[0].clone() }.flights();
			vec![(low - size, high + size)]
		}
		"explosion" => vec![UNDER, UNDER, OVER, UNDER, OVER],
		_ => vec![flights.iter().fold((Vec3::ZERO, Vec3::ZERO), |all, one| (all.0.min(one.0), all.1.max(one.1))); systems.len()],
	};
	assert_eq!(boxes.len(), systems.len(), "a box for each system of {class}");
	for (system, reckoned) in systems.iter_mut().zip(boxes) {
		system.reckoned = Some(reckoned);
	}
	systems
}

/// How many emitters [`read`] has for an instance of `class` at most.
pub(super) fn count(class: &str) -> usize {
	match class {
		"Fire" => fire_systems().len(),
		"Sparkles" => sparkles_systems().len(),
		"Smoke" => 1,
		"ForceField" => forcefield_systems().len(),
		"Explosion" => explosion_systems().len(),
		_ => 0,
	}
}

/// The ParticleEmitters drawing a Fire, Smoke, Sparkles, Explosion or ForceField instance (none for
/// one Studio does not draw).
pub fn read(document: &Document, referent: Ref, instance: &Instance, warnings: &mut Vec<String>) -> Vec<ParticleEmitter> {
	read_on(document, referent, instance, instance.parent(), warnings)
}

/// The same as if the instance were under `parent`.
pub fn read_on(document: &Document, referent: Ref, instance: &Instance, parent: Ref, warnings: &mut Vec<String>) -> Vec<ParticleEmitter> {
	let class = instance.class.as_str();
	match class {
		"Fire" => {
			let Some(frame) = emitter_frame(document, parent) else {
				warnings.push(format!("{}: Fire outside a part or attachment (not drawn)", document.path_of(referent)));
				return Vec::new();
			};
			let size = fire_size(instance);
			let (scale, speed, rise) = shares(instance);
			let placement = Placement {
				frame,
				mount: parent,
				scale,
				speed,
				rise,
				enabled: props::bool(instance, "Enabled", true),
				time_scale: props::time_scale(instance),
				faded: props::local_transparency(instance),
				wind: super::particles::global_wind(document),
			};
			let colors = [props::color(instance, "Color", Vec3::new(236.0, 139.0, 70.0) / 255.0), props::color(instance, "SecondaryColor", Vec3::new(139.0, 80.0, 55.0) / 255.0)];
			reckon("fire", size, fire_systems().into_iter().zip(colors).map(|(system, color)| emitter(document, referent, "fire", system, &placement, color)).collect())
		}
		"Sparkles" => {
			let Some(frame) = emitter_frame(document, parent) else {
				warnings.push(format!("{}: Sparkles outside a part or attachment (not drawn)", document.path_of(referent)));
				return Vec::new();
			};
			let placement = Placement {
				frame,
				mount: parent,
				scale: 1.0,
				speed: 1.0,
				rise: 1.0,
				enabled: props::bool(instance, "Enabled", true),
				time_scale: props::time_scale(instance),
				faded: 0.0,
				wind: Vec3::ZERO,
			};
			// SparkleColor tints the stars; their cores stay white
			let colors = [props::color(instance, "SparkleColor", Vec3::new(144.0, 25.0, 255.0) / 255.0), Vec3::ONE];
			reckon("sparkles", 0.0, sparkles_systems().into_iter().zip(colors).map(|(system, color)| emitter(document, referent, "sparkles", system, &placement, color)).collect())
		}
		"Smoke" => {
			let Some(frame) = emitter_frame(document, parent) else {
				warnings.push(format!("{}: Smoke outside a part or attachment (not drawn)", document.path_of(referent)));
				return Vec::new();
			};
			let (scale, speed, rise) = shares(instance);
			let placement = Placement {
				frame,
				mount: parent,
				scale,
				speed,
				rise,
				enabled: props::bool(instance, "Enabled", true),
				time_scale: props::time_scale(instance),
				faded: 0.0,
				wind: super::particles::global_wind(document),
			};
			let size = smoke_size(instance);
			let system = smoke_system(size, props::f32(instance, "Opacity", 0.5).clamp(0.0, 1.0));
			reckon("smoke", size, vec![emitter(document, referent, "smoke", system, &placement, props::color(instance, "Color", Vec3::ONE))])
		}
		"ForceField" => {
			// Visible false draws nothing (legacy-forcefield-look invisible)
			if !props::bool(instance, "Visible", true) {
				return Vec::new();
			}
			let (center, mount) = forcefield_mount(document, parent);
			let placement = Placement { frame: Affine3A::from_translation(center), mount, scale: 1.0, speed: 1.0, rise: 1.0, enabled: true, time_scale: 1.0, faded: 0.0, wind: Vec3::ZERO };
			reckon("forcefield", 0.0, forcefield_systems().into_iter().zip(FORCEFIELD_COLORS).map(|(system, color)| emitter(document, referent, "forcefield", system, &placement, color)).collect())
		}
		"Explosion" => {
			// Visible false shows nothing (it still pushes and breaks joints)
			if !props::bool(instance, "Visible", true) {
				return Vec::new();
			}
			// the same whatever the BlastRadius (legacy-explosion-radius1, -radius16: at 1 and 16 the light
			// per stud² within 10 % of 4's, the fireball as wide), where it went off
			let position = props::vec3(instance, "Position", Vec3::ZERO);
			let placement = Placement {
				frame: Affine3A::from_translation(position),
				mount: Ref::none(),
				scale: 1.0,
				speed: 1.0,
				rise: 1.0,
				enabled: false,
				time_scale: props::time_scale(instance),
				faded: props::local_transparency(instance).clamp(0.0, 1.0),
				wind: Vec3::ZERO,
			};
			reckon("explosion", 0.0, explosion_systems().into_iter().zip(EXPLOSION_COLORS).map(|(system, color)| emitter(document, referent, "explosion", system, &placement, color)).collect())
		}
		_ => Vec::new(),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// What a playback goes by for an effect that isn't drawn, and for one set to something else before, is what `read` gives.
	#[test]
	fn a_lasting_effects_systems_are_those_a_playback_counts_on() {
		for class in ["Fire", "Sparkles", "Smoke"] {
			for (size, other) in [(5.0, 9.0), (2.5, -20.0), (17.0, 25.0)] {
				let effect = rbx_dom_weak::InstanceBuilder::new(class).with_property("Size", size).with_property("Heat", other).with_property("RiseVelocity", other);
				let part = rbx_dom_weak::InstanceBuilder::new("Part").with_property("CFrame", rbx_dom_weak::types::CFrame::identity()).with_child(effect);
				let document = Document::new(rbx_dom_weak::WeakDom::new(rbx_dom_weak::InstanceBuilder::new("DataModel").with_child(part)));
				let instance = document.dom.descendants().find(|instance| instance.class == class).unwrap();
				let emitters = read(&document, instance.referent(), instance, &mut Vec::new());
				let systems: Vec<_> = emitters.iter().map(|emitter| (emitter.path.rsplit('#').next().unwrap(), emitter.rate, emitter.lifetime.0.max(emitter.lifetime.1))).collect();
				assert_eq!(systems, in_scene::lasting(class), "{class}");
				for emitter in &emitters {
					let sent = emitter.reference.unwrap().sent(instance);
					let sends = emitter.sends();
					assert_eq!((sent.speed, sent.largest, sent.rise, sent.spawn), (sends.speed, sends.largest, sends.acceleration.y, emitter.size), "{}", emitter.path);
				}
			}
		}
	}
}
