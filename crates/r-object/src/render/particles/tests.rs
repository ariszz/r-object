	use super::*;
	use std::sync::Arc;
	use crate::render::fixture_state::{FixtureState, file_uri, offline_renderer};
	use crate::render::vfx_docs_tests::constant;
	use crate::scene::playback::Birth;

	/// [`coverage_at`] of an emitter that does not follow the camera.
	fn coverage(emitter: &ParticleEmitter, particles: &[Particle], camera: &Camera, aspect: f32, rate: f32) -> f32 {
		coverage_at(emitter, particles, camera, aspect, rate, Vec3::ZERO)
	}

	/// A still white emitter on an attachment at the origin, emitting upwards.
	pub(in crate::render) fn emitter() -> ParticleEmitter {
		ParticleEmitter {
			path: "Test.Emitter".into(),
			cframe: glam::Affine3A::IDENTITY,
			size: Vec3::ZERO,
			attachment: true,
			enabled: true,
			rate: 0.0,
			lifetime: (10.0, 10.0),
			speed: (0.0, 0.0),
			spread_angle: glam::Vec2::ZERO,
			acceleration: Vec3::ZERO,
			drag: 0.0,
			velocity_inheritance: 0.0,
			locked_to_part: false,
			emission_direction: 1,
			shape: 0,
			shape_in_out: 0,
			shape_style: 0,
			shape_partial: 1.0,
			rotation: (0.0, 0.0),
			rot_speed: (0.0, 0.0),
			size_keys: vec![(0.0, 1.0, 0.0), (1.0, 1.0, 0.0)],
			squash: vec![(0.0, 0.0, 0.0), (1.0, 0.0, 0.0)],
			transparency: vec![(0.0, 0.0, 0.0), (1.0, 0.0, 0.0)],
			color: vec![(0.0, Vec3::ONE)],
			light_emission: 0.0,
			light_influence: 0.0,
			brightness: 1.0,
			texture: None,
			orientation: 0,
			z_offset: 0.0,
			time_scale: 1.0,
			flipbook_layout: 0,
			flipbook_mode: 0,
			flipbook_framerate: (1.0, 1.0),
			flipbook_start_random: false,
			flipbook_blend_frames: true,
			flipbook_size: (1, 1),
			bursts: Vec::new(),
			referent: None,
			births: None,
			clocks: (0.0, 0.0),
			follow: None,
			seed: 7,
			emit_count: None,
			mount: None,
			cap: crate::scene::particles::EMISSION_CAP,
			linear: false,
			white_share: 0.0,
			room: crate::scene::particles::Room::OWN,
			size_seconds: None,
			alpha_ramp: (0.0, 0.0),
			reckoned: None,
			reference: None,
			spin_texture: false,
			wind: Vec3::ZERO,
			layers: None,
			born_with: None,
			flights: None,
		}
	}

	#[test]
	fn a_recorded_burst_samples_the_lifetime_range_and_both_sides_of_its_box() {
		let birth = Birth {
			at: 0.0,
			born: 0.0,
			spawned: 0.0,
			cframe: glam::Affine3A::IDENTITY,
			velocity: Vec3::ZERO,
			spin: Vec3::ZERO,
			stream: 1 << 40,
			index: 0,
			size: Vec3::splat(8.0),
			follow: None,
		};
		let births = (0..203).map(|i| Birth { stream: birth.stream + i, index: i, ..birth }).collect();
		let mut e = ParticleEmitter { attachment: false, size: birth.size, births: Some(Arc::new(births)), lifetime: (0.2, 2.0), ..emitter() };
		let mut outside = false;
		for seed in 0..32 {
			e.seed = seed;
			e.clocks = (0.0, 0.0);
			let full = for_cost(&e);
			assert_eq!(full.len(), 203);
			for axis in 0..3 {
				let front = full.iter().filter(|p| p.position[axis] > 0.0).count();
				assert!((95..=108).contains(&front));
			}
			// At 1.068 s the expected population is
			// 203 × (2 - 1.068) / 1.8 = 105.1, before the camera cuts the box.
			e.clocks = (1.068, 1.068);
			let late = for_cost(&e);
			assert!((105..=106).contains(&late.len()));
			for p in &late {
				let i = (p.stream - birth.stream) as usize;
				assert_eq!(p.position, full[i].position);
			}
			outside |= !(105..=106).contains(&simulate(&e).len());
		}
		assert!(outside);
		e.births = Some(Arc::new((1..=64).map(|stream| Birth { stream, index: stream - 1, ..birth }).collect()));
		// Rate's: 64 x (2 - 1.068) / 1.8 = 33.1 live, each where it was born.
		e.clocks = (0.0, 0.0);
		let born: Vec<Vec3> = simulate(&e).iter().map(|p| p.position).collect();
		e.clocks = (1.068, 1.068);
		let kept = for_cost(&e);
		assert_eq!(kept.len(), 33);
		assert!(kept.iter().all(|p| p.position == born[p.stream as usize - 1]));
		// A second Emit at a later time starts a new range, even when both share one emitter.
		let first = (0..20).map(|i| Birth { stream: birth.stream + i, index: i, ..birth });
		let later = (0..12).map(|i| Birth {
			at: 0.5, born: 0.5, spawned: 0.5, stream: birth.stream + (1 << 20) + i, index: 20 + i, ..birth
		});
		e.births = Some(Arc::new(first.chain(later).collect()));
		e.lifetime = (0.25, 2.25);
		e.clocks = (1.25, 1.25);
		let live = for_cost(&e);
		assert_eq!(live.iter().filter(|p| p.stream < birth.stream + (1 << 20)).count(), 10);
		assert_eq!(live.len(), 10 + 9);
	}

	/// Rate 11.15 and Lifetime 1.79 to 3.59, 30 particles on average: client 0.751 drew 30 to 34 of them in one take of a replay and 27 to 32
	/// in another, a second long each.
	#[test]
	fn a_recorded_stream_has_its_mean_population() {
		let birth = Birth { at: 0.0, born: 0.0, spawned: 0.0, cframe: glam::Affine3A::IDENTITY, velocity: Vec3::ZERO, spin: Vec3::ZERO, stream: 1, index: 0, size: Vec3::ONE, follow: None };
		let rate = 11.1538_f32;
		let at = |seed: u64, time: f32| {
			let births = (0..).map(|i| Birth { at: i as f32 / rate, born: i as f32 / rate, spawned: i as f32 / rate, stream: i + 1, index: i, ..birth }).take_while(|birth| birth.at <= time).collect();
			ParticleEmitter { births: Some(Arc::new(births)), rate, lifetime: (1.7931, 3.5862), seed, clocks: (time, time), ..emitter() }
		};
		let mut outside = false;
		for seed in 0..4 {
			for step in 0..60 {
				let e = at(seed, 4.0 + step as f32 * 0.093);
				assert!((29..=31).contains(&for_cost(&e).len()), "{} at step {step}", for_cost(&e).len());
				outside |= !(29..=31).contains(&simulate(&e).len());
			}
		}
		assert!(outside, "one draw of the Lifetimes does not");
		// (it fills as the client's does: all of the first second's births live, and one Lifetime for all is left to the death test)
		assert_eq!(for_cost(&at(1, 1.0)).len(), 12);
		assert_eq!(for_cost(&ParticleEmitter { lifetime: (2.0, 2.0), ..at(1, 6.0) }).len(), simulate(&ParticleEmitter { lifetime: (2.0, 2.0), ..at(1, 6.0) }).len());
	}

	#[test]
	fn a_disc_emitting_up_starts_on_the_top_face_or_through_the_part() {
		let mut rng = Rng::new(3, 1);
		let disc = |shape_style| ParticleEmitter { attachment: false, shape: 3, shape_style, ..emitter() };
		let (volume, surface) = (disc(0), disc(1));
		for side in [2.0, 3.0] {
			let size = Vec3::splat(side);
			let half = side * 0.5;
			let (mut below, mut above) = (false, false);
			for _ in 0..200 {
				let (face, _) = spawn(&surface, &surface.launch(), size, &mut rng);
				assert_eq!(face.y, half, "surface of {side}: {face}");
				let (inside, _) = spawn(&volume, &volume.launch(), size, &mut rng);
				assert!(inside.y.abs() <= half, "volume of {side}: {inside}");
				below |= inside.y < 0.0;
				above |= inside.y > 0.0;
			}
			assert!(below && above, "volume of {side} should span both sides of the centre");
		}
	}

	/// An 8 x 8 white image's URI.
	fn white_image(state: &FixtureState) -> String {
		let path = state.path().join("white.png");
		crate::output::write_png(&path, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
		file_uri(&path)
	}

	/// The pixel a view of `width` x `height` pixels under `project` shows `at` in.
	fn pixel_at(project: &Mat4, at: Vec3, (width, height): (u32, u32)) -> (usize, usize) {
		let clip = *project * at.extend(1.0);
		(((clip.x / clip.w * 0.5 + 0.5) * width as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * height as f32) as usize)
	}

	/// The sum of what `read` gives for the `side` x `side` pixels round (x, y).
	fn box_sum(image: &super::super::ViewImage, (x, y): (usize, usize), side: usize, read: impl Fn(&[u8]) -> f32) -> f32 {
		let mut sum = 0.0;
		for dy in 0..side {
			for dx in 0..side {
				let index = ((y + dy - side / 2) * image.width as usize + x + dx - side / 2) * 4;
				sum += read(&image.rgba[index..index + 4]);
			}
		}
		sum
	}

	/// [`spawn`] from the emitter as it is.
	fn leave(emitter: &ParticleEmitter, size: Vec3, rng: &mut Rng) -> (Vec3, Vec3) {
		spawn(emitter, &emitter.launch(), size, rng)
	}

	#[test]
	fn cylinders_and_discs_take_their_frame_and_shape_partial() {
		let part = |shape: u32, partial: f32, direction: u32| ParticleEmitter { attachment: false, shape, shape_partial: partial, emission_direction: direction, ..emitter() };
		let size = Vec3::splat(4.0);
		let mut rng = Rng::new(3, 1);
		// a cone (ShapePartial 0) emitting Right runs along the part's Z axis, its tip at +Z
		let cone = part(2, 0.0, 0);
		for _ in 0..200 {
			let (point, _) = spawn(&cone, &cone.launch(), size, &mut rng);
			let radius = glam::Vec2::new(point.x, point.y).length();
			assert!(radius <= (2.0 - point.z) * 0.5 + 1e-4, "{point}");
		}
		// a Disc at ShapePartial -0.5 emitting Top lies across Y, from the radius out to 1.5 times it
		let ring = part(3, -0.5, 1);
		for _ in 0..200 {
			let (point, direction) = spawn(&ring, &ring.launch(), size, &mut rng);
			let radius = glam::Vec2::new(point.x, point.z).length();
			assert!((2.0 - 1e-3..=3.0 + 1e-3).contains(&radius), "{point}");
			assert!(direction.abs_diff_eq(Vec3::Y, 1e-6), "{direction}");
		}
		// Studio's cone crowds its full end as u³: half of its particles within an eighth of its length
		let near = (0..2000).filter(|_| taper(0.0, false, rng.unit()).0 < 0.125).count();
		assert!((900..1100).contains(&near), "{near}");
		// near ShapePartial 1 the spread is all but even
		let (along, scale) = taper(0.999_9, false, 0.5);
		assert!((along - 0.5).abs() < 1e-3 && (scale - 1.0).abs() < 1e-3);
		// past 1 a client carries the Cylinder on past its wide end, the radius growing on: at 2, 39 % of
		// the particles up to 0.1 of the length out; below 0 past its full end: at -0.5, 57 % up to 0.12
		// (fixtures/particle-probes.luau "taper"), where an even spread over the volume kept them inside
		let draws: Vec<(f32, f32)> = (0..4000).map(|_| taper(2.0, false, rng.unit())).collect();
		let past = draws.iter().filter(|(along, _)| *along > 1.0).count();
		assert!((1470..1650).contains(&past), "{past}");
		assert!(draws.iter().all(|&(along, scale)| (0.0..=1.1).contains(&along) && (scale - (1.0 + along)).abs() < 1e-5));
		let draws: Vec<f32> = (0..4000).map(|_| taper(-0.5, false, rng.unit()).0).collect();
		let past = draws.iter().filter(|along| **along < 0.0).count();
		assert!((2180..2370).contains(&past), "{past}");
		assert!(draws.iter().all(|along| (-0.121..=1.0).contains(along)));
		// the surface style carries on less: at 3, 52 % up to 0.14 out
		let past = (0..4000).filter(|_| taper(3.0, true, rng.unit()).0 > 1.0).count();
		assert!((2000..2180).contains(&past), "{past}");
		// across a flat part a Cylinder's particles leave along the stretched radius, mostly along its
		// wide side (a 2 x 1 x 8 part from Top: 92 % of them nearer Z than Y)
		let flat = part(2, 1.0, 1);
		let along_wide = (0..400)
			.filter(|_| {
				let (_, direction) = spawn(&flat, &flat.launch(), Vec3::new(2.0, 1.0, 8.0), &mut rng);
				direction.z.abs() > direction.y.abs()
			})
			.count();
		assert!(along_wide > 340, "{along_wide}");
	}

	#[test]
	fn spheres_spawn_on_the_clients_polygon_ball() {
		let ball = |style: u32, partial: f32, direction: u32| ParticleEmitter { attachment: false, shape: 1, shape_style: style, shape_partial: partial, emission_direction: direction, ..emitter() };
		let mut rng = Rng::new(5, 1);
		let rings: Vec<f32> = (0..=SPHERE_STEPS).map(|ring| (std::f32::consts::PI * ring as f32 / SPHERE_STEPS as f32).cos()).collect();
		// the Surface style: between 0.972 and 1 of the radius, half of it on the 15 rings about the
		// emission direction (Front: the part's -Z), leaving along the radius
		let (mut on_ring, mut nearest) = (0, 1.0f32);
		for _ in 0..4000 {
			let (point, direction) = leave(&ball(1, 1.0, 5), Vec3::splat(2.0), &mut rng);
			assert!((0.9725..=1.0 + 1e-5).contains(&point.length()), "{point}");
			assert!((direction - point.normalize()).length() < 1e-5);
			on_ring += rings.iter().any(|&ring| (-point.z - ring).abs() < 1e-5) as u32;
			nearest = nearest.min(point.length());
		}
		assert!((1900..2250).contains(&on_ring), "{on_ring}");
		assert!(nearest < 0.98, "{nearest}");
		// the Volume style: 1 - (1 - u)³ of the way out, the client's quantiles 0.136 / 0.261 / 0.466 / 0.86 /
		// 0.988 of the radius at 0.05 / 0.1 / 0.2 / 0.5 / 0.9 (an even ball's 0.37 / 0.46 / 0.58 / 0.79 / 0.97)
		let mut radii: Vec<f32> = (0..8000).map(|_| leave(&ball(0, 1.0, 1), Vec3::splat(2.0), &mut rng).0.length()).collect();
		radii.sort_by(f32::total_cmp);
		for (share, client) in [(0.05, 0.136), (0.1, 0.261), (0.2, 0.466), (0.5, 0.86), (0.9, 0.988)] {
			let r_object = radii[(share * radii.len() as f32) as usize];
			assert!((r_object - client).abs() < 0.03, "{share}: {r_object} against {client}");
		}
		// ShapePartial 0.5: the upper dome with its rings 6 degrees apart, none on its rim
		let half: Vec<Vec3> = (0..4000).map(|_| leave(&ball(1, 0.5, 1), Vec3::splat(2.0), &mut rng).0).collect();
		assert!(half.iter().all(|point| point.y > 1e-4), "{:?}", half.iter().map(|point| point.y).fold(1.0, f32::min));
		let eighth = (48.0f32).to_radians().cos();
		let on_eighth = half.iter().filter(|point| (point.y - eighth).abs() < 1e-5).count();
		assert!((110..210).contains(&on_eighth), "{on_eighth}");
		// a flat part's ball is drawn by its faces' area there: a 40 x 20 x 10 part's crowds its broad
		// faces (the client: |z| over the radius 0.63 at the median, an even spread's 0.5)
		let size = Vec3::new(40.0, 20.0, 10.0);
		let mut across: Vec<f32> = (0..4000).map(|_| (leave(&ball(1, 1.0, 1), size, &mut rng).0 / (size * 0.5)).normalize().z.abs()).collect();
		across.sort_by(f32::total_cmp);
		assert!((0.58..0.68).contains(&across[2000]), "{}", across[2000]);
	}

	#[test]
	fn lifetime_ends_at_the_age_boundary_but_keeps_the_freezing_step() {
		let visible = |lifetime: f32, age, lived| {
			let e = ParticleEmitter { lifetime: (lifetime, lifetime), ..emitter() };
			particle(&e, &e.cframe, e.size, Vec3::ZERO, age, lived, 0, &mut Rng::new(e.seed, 0)).is_some()
		};

		// fixtures/playback-timing.luau: a 60 Hz clock reaches a whole-frame Lifetime on the frame itself.
		for (seconds, count) in [(2.4 / 60.0, 3), (3.0 / 60.0, 3), (0.0667, 4), (4.5 / 60.0, 5), (6.0 / 60.0, 6), (7.5 / 60.0, 8)] {
			for index in 0..=count {
				let age = index as f32 / 60.0;
				assert_eq!(visible(seconds, age, age), index < count, "step {index}, lifetime {seconds}");
			}
		}
		for step in [3.0f32, 6.0] {
			let (age, lived) = ((step - 1.0) / 60.0, step / 60.0);
			assert!(visible(lived, age, lived.next_up()));
			assert!(!visible(lived, age, lived + 1.0 / 60.0));
		}
	}

	#[test]
	fn a_still_count_samples_the_live_population() {
		// Client 0.751, two emitters of Rate 5 and Lifetime 0.1 to 0.2: their view drew
		// 22 times in 11 of 12 readings and 20 once. A picture keeps its random snapshot.
		let sparse = ParticleEmitter { rate: 5.0, lifetime: (0.1, 0.2), ..emitter() };
		let mut empty = 0;
		for seed in 0..64 {
			let e = ParticleEmitter { seed, ..sparse.clone() };
			if simulate(&e).is_empty() {
				empty += 1;
			}
			assert_eq!(for_cost(&e).len(), 1);
		}
		assert!(empty > 0 && empty < 64);
		assert!(for_cost(&ParticleEmitter { rate: 2.0, ..sparse.clone() }).is_empty());

		// Rate 30 with Lifetime 0.25 to 0.5 holds 11.25 on average. Repeating one
		// path must not turn a single unusually long draw of lifetimes into 72 of them.
		for seed in 0..64 {
			let e = ParticleEmitter { seed, rate: 30.0, lifetime: (0.25, 0.5), ..emitter() };
			let held = for_cost(&e);
			assert!((11..=12).contains(&held.len()));
			assert!(held.windows(2).all(|p| p[0].age >= p[1].age));
			assert!(held.iter().all(|p| p.age < 0.5 && p.rate));
		}
		let capped = ParticleEmitter { rate: 2.0, lifetime: (10.0, 30.0), ..emitter() };
		assert_eq!(for_cost(&capped).len(), 35);
		let burst = ParticleEmitter { bursts: vec![(0.05, 7)], ..sparse };
		assert_eq!(for_cost(&burst).len(), simulate(&burst).len());
	}

	#[test]
	fn a_still_count_samples_both_sides_of_a_box() {
		// A stationary 315-particle cloud on a part, cut through its middle along each axis.
		let cloud = ParticleEmitter { attachment: false, size: Vec3::splat(40.0), rate: 42.0, lifetime: (7.5, 7.5), ..emitter() };
		for seed in 0..32 {
			let particles = for_cost(&ParticleEmitter { seed, ..cloud.clone() });
			assert_eq!(particles.len(), 315);
			for axis in 0..3 {
				let front = particles.iter().filter(|p| p.position[axis] > 0.0).count();
				assert!((150..=165).contains(&front), "{seed} axis {axis} drew {front}");
			}
		}
	}

	#[test]
	fn steady_state_holds_rate_times_lifetime() {
		let emitter = ParticleEmitter { rate: 40.0, lifetime: (1.5, 1.5), ..emitter() };
		let count = simulate(&emitter).len();
		assert!((59..=61).contains(&count), "{count}");
		assert!(simulate(&ParticleEmitter { enabled: false, ..emitter }).is_empty());
	}

	#[test]
	fn opacity_keeps_whole_255ths() {
		// particle-faint-stack: opacities of 0.99, 1.01, 1.99 and 2.01 255ths draw as 0, 1, 1 and 2
		let opacity = |level: f32| {
			let emitter = ParticleEmitter { rate: 1.0, lifetime: (100.0, 100.0), transparency: vec![(0.0, 1.0 - level / 255.0, 0.0), (1.0, 1.0 - level / 255.0, 0.0)], ..emitter() };
			simulate(&emitter).first().map(|particle| particle.opacity * 255.0)
		};
		for (level, kept) in [(0.99f32, 0.0f32), (1.01, 1.0), (1.99, 1.0), (2.01, 2.0), (255.0, 255.0)] {
			let drawn = opacity(level).expect("a particle");
			assert!((drawn - kept).abs() < 1e-3, "{level} 255ths drew {drawn}");
		}
		// Transparency 0.5 and 0.8, exact in 255ths, keep themselves
		assert!((opacity(127.5).unwrap() - 127.0).abs() < 1e-3);
		assert!((opacity(51.0).unwrap() - 51.0).abs() < 1e-3);
		// a colour alike
		let color = Vec3::new(0.92, 0.49, 0.57);
		let drawn = simulate(&ParticleEmitter { rate: 1.0, lifetime: (100.0, 100.0), color: vec![(0.0, color), (1.0, color)], ..emitter() })[0].color * 255.0;
		assert!(drawn.distance(Vec3::new(234.0, 124.0, 145.0)) < 1e-3, "{drawn}");
		// a legacy effect's fitted opacities stay as they are
		let legacy = ParticleEmitter { mount: Some(rbx_dom_weak::types::Ref::none()), ..emitter() };
		assert!((whole_255ths(&legacy, 0.5 / 255.0) - 0.5 / 255.0).abs() < 1e-9);
	}

	/// A piece of a flight ([`Flight::under`]) is the way [`EmitterSim::motion`] has a particle go, with Drag, a negative one and
	/// wind as well; carried by its part, that way in the part's frame, as a LockedToPart particle's is.
	#[test]
	fn a_flight_under_the_same_forces_is_the_motion() {
		use crate::render::particles::in_scene::Flight;
		let (start, velocity, pull) = (Vec3::new(3.0, -2.0, 7.0), Vec3::new(4.0, 9.0, -1.0), Vec3::new(6.0, -20.0, 2.0));
		let moved = glam::Affine3A::from_rotation_translation(Quat::from_rotation_y(0.7), Vec3::new(5.0, 1.0, -3.0));
		for (drag, wind) in [(0.0, Vec3::ZERO), (3.0, Vec3::ZERO), (-0.5, Vec3::ZERO), (20.0, Vec3::new(8.0, 0.0, -2.0))] {
			for age in [0.0f32, 0.01, 0.4, 2.0] {
				let sim = EmitterSim::new(&ParticleEmitter { drag, acceleration: pull, ..emitter() }, false);
				let (at, speed) = sim.motion(start, velocity, pull, wind, age, false);
				let any = Flight::under(pull, drag, f64::from(age));
				let flight = any.in_wind(wind);
				let same = |(place, going): (Vec3, Vec3), at: Vec3, speed: Vec3| (place - at).length() < 1e-4 * (1.0 + at.length()) && (going - speed).length() < 1e-4 * (1.0 + speed.length());
				assert!(same(flight.of(start, velocity), at, speed), "Drag {drag}, {age} s");
				let along = any.carried(moved.as_daffine3()).in_wind(wind);
				assert!(same(along.of(start, velocity), moved.transform_point3(at), moved.transform_vector3(speed)), "Drag {drag}, {age} s, along");
				assert!(same(any.then(&Flight::NONE).in_wind(wind).of(start, velocity), at, speed) && same(Flight::NONE.then(&any).in_wind(wind).of(start, velocity), at, speed), "and nothing");
			}
		}
	}

	/// Cut anywhere, a flight ends where the uncut one does, whatever the Drag and with wind as well; and with one axis of the
	/// Acceleration changed at each cut, the others go as they would without.
	#[test]
	fn a_flight_cut_where_nothing_changes_is_the_same() {
		use crate::render::particles::in_scene::Flight;
		let (start, velocity, pull) = (Vec3::new(3.0, -2.0, 7.0), Vec3::new(4.0, 9.0, -1.0), Vec3::new(60.0, -20.0, 2.0));
		for drag in [0.0, 0.5, 5.0, 60.0, -0.5] {
			for wind in [Vec3::ZERO, Vec3::new(8.0, 0.0, -2.0)] {
				let sim = EmitterSim::new(&ParticleEmitter { drag, acceleration: pull, ..emitter() }, false);
				for cuts in [&[0.5f64, 0.5][..], &[0.013, 0.987], &[0.2, 0.7, 0.1], &[1.0 / 64.0; 64]] {
					let pieces = |pull: &dyn Fn(usize) -> Vec3| cuts.iter().enumerate().map(|(i, &seconds)| Flight::under(pull(i), drag, seconds)).collect::<Vec<_>>();
					let near = |a: Vec3, b: Vec3| (a - b).length() < 2e-4 * (1.0 + b.length());
					let whole = sim.motion(start, velocity, pull, wind, cuts.iter().sum::<f64>() as f32, false);
					// (joined from the first on, and from the last back)
					let first = pieces(&|_| pull).iter().fold(Flight::NONE, |flight, piece| flight.then(piece)).in_wind(wind).of(start, velocity);
					let last = pieces(&|_| pull).iter().rev().fold(Flight::NONE, |flight, piece| piece.then(&flight)).in_wind(wind).of(start, velocity);
					assert!(near(first.0, whole.0) && near(first.1, whole.1), "Drag {drag}, wind {wind}, {} pieces: {first:?}, not {whole:?}", cuts.len());
					assert!(near(last.0, whole.0) && near(last.1, whole.1), "Drag {drag}, wind {wind}, {} pieces: {last:?}, not {whole:?}", cuts.len());
					let up = pieces(&|i| pull.with_y(i as f32 * 10.0)).iter().rev().fold(Flight::NONE, |flight, piece| piece.then(&flight)).in_wind(wind).of(start, velocity);
					assert!(near(up.0.with_y(0.0), whole.0.with_y(0.0)) && near(up.1.with_y(0.0), whole.1.with_y(0.0)), "Drag {drag}, wind {wind}, Y changed: {up:?}, not {whole:?}");
				}
			}
		}
	}

	/// Where [`EmitterSim::motion`] has a particle of `emitter` with this Acceleration and Drag, leaving the origin at `velocity`.
	fn motion(velocity: Vec3, acceleration: Vec3, drag: f32, wind: Vec3, age: f32) -> (Vec3, Vec3) {
		EmitterSim::new(&ParticleEmitter { drag, acceleration, ..emitter() }, false).motion(Vec3::ZERO, velocity, acceleration, wind, age, false)
	}

	/// A slight Drag leaves a particle under an Acceleration nearly where none does: sent out against it at the speed it turns round
	/// in `age` seconds, how far each lies from the one without Drag in Studio 0.751 (two sessions' mean; they differ by 0.1 at most).
	#[test]
	fn particles_under_a_slight_drag_lie_as_studio_has_them() {
		const DRAGS: [f32; 11] = [1e-6, 1e-5, 1.5e-5, 3e-5, 1e-4, 3e-4, 1e-3, 3e-3, 1e-2, 3e-2, -1e-3];
		let studio: [(f32, f32, [f32; 11]); 5] = [
			(100.0, 2.0, [0.02, 0.01, 0.01, 0.03, 0.01, 0.00, -0.02, -0.11, -0.42, -1.31, 0.09]),
			(20.0, 4.0, [0.00, 0.01, 0.03, 0.03, 0.02, 0.01, -0.06, -0.20, -0.70, -2.07, 0.11]),
			(20.0, 8.0, [0.01, 0.01, 0.00, 0.00, -0.05, -0.15, -0.54, -1.72, -5.69, -16.24, 0.63]),
			(400.0, 1.0, [0.01, 0.01, 0.01, 0.03, 0.03, 0.00, -0.01, -0.05, -0.22, -0.64, 0.04]),
			(100.0, 4.0, [0.00, -0.01, -0.01, 0.00, -0.02, -0.08, -0.35, -1.08, -3.57, -10.50, 0.38]),
		];
		for (pull, age, places) in studio {
			let at = |drag: f32| motion(Vec3::new(pull * age / 2.0, 0.0, 0.0), Vec3::new(-pull, 0.0, 0.0), drag, Vec3::ZERO, age);
			let (none, falling) = at(0.0);
			for (drag, place) in DRAGS.into_iter().zip(places) {
				let (position, velocity) = at(drag);
				assert!((position.x - none.x - place).abs() < 0.1, "Drag {drag}, pulled {pull} for {age} s: {} studs from where none has it, Studio {place}", position.x - none.x);
				// (the speed it is sent out at halves every 1 / Drag seconds, and what the Acceleration gives it goes towards pull / (Drag ln 2))
				let k = f64::from(drag) * std::f64::consts::LN_2;
				let lost = -(-k * f64::from(age)).exp_m1();
				let law = f64::from(pull) * (f64::from(age) / 2.0 * (1.0 - lost) - lost / k);
				assert!((f64::from(velocity.x) / law - 1.0).abs() < 1e-4, "Drag {drag}, pulled {pull} for {age} s: {velocity}, not {law}; without Drag {falling}");
			}
		}
	}

	/// From no Drag up, and down, over the longest life, nothing jumps: with an Acceleration, with none, and with wind, each a thousandth
	/// more Drag than the last moves the particle by less than a thousandth of a stud and of the way it goes at the greatest speed that Drag
	/// lets it have (either side of [`SLIGHT_DRAG`] as well).
	#[test]
	fn a_drag_a_little_greater_holds_a_particle_back_a_little_more() {
		for (velocity, pull, wind) in [(40.0f32, 0.0f32, 0.0f32), (0.0, 30.0, 0.0), (100.0, -10.0, 0.0), (5.0, 0.0, 20.0)] {
			for age in [0.05f32, 1.0, 7.3, 20.0] {
				let at = |drag: f32| motion(Vec3::X * velocity, Vec3::X * pull, drag, Vec3::X * wind, age).0.x;
				let way = (velocity.abs() + wind.abs()) * age + pull.abs() * age * age / 2.0;
				for sign in [1.0f32, -1.0] {
					let (mut last, mut drag) = (at(0.0), 1.5e-5f32);
					while drag < 0.2 {
						let now = at(sign * drag);
						// (under 0 it doubles the speed every 1 / Drag seconds)
						let grown = if sign < 0.0 { (drag * age).exp2() } else { 1.0 };
						assert!((now - last).abs() < 1e-3 * (way * grown + 1.0), "speed {velocity}, pull {pull}, wind {wind}, {age} s: {last}, then {now} at Drag {}", sign * drag);
						(last, drag) = (now, drag * 1.001);
					}
				}
			}
		}
	}

	#[test]
	fn projected_births_require_supported_spread_only_at_the_eye_plane() {
		let size = Vec3::splat(8.0);
		let births = (1..=64).map(|stream| Birth {
			at: 0.0,
			born: 0.0,
			spawned: 0.0,
			cframe: glam::Affine3A::IDENTITY,
			velocity: Vec3::ZERO,
			spin: Vec3::ZERO,
			stream,
			index: stream - 1,
			size,
			follow: None,
		}).collect();
		let mut e = ParticleEmitter {
			attachment: false,
			size,
			births: Some(Arc::new(births)),
			clocks: (0.25, 0.25),
			lifetime: (0.5, 1.0),
			speed: (1.0, 2.0),
			spread_angle: glam::Vec2::splat(720.0),
			..emitter()
		};
		let front = front_population(&e, Vec3::ZERO, -Vec3::Z).unwrap();
		assert!(front.clipped_volume && (front.mean - 32.0).abs() < 1e-10);
		assert!((front.by_position - 16.0).abs() < 1e-10 && front.by_life == 0.0);
		e.spread_angle.y = 45.0;
		assert!(front_population(&e, Vec3::ZERO, -Vec3::Z).is_none());
		let all = front_population(&e, 10.0 * Vec3::Z, -Vec3::Z).unwrap();
		assert!(!all.clipped_volume && all.mean == 64.0);
		e.clocks = (0.75, 0.75);
		let fading = front_population(&e, 10.0 * Vec3::Z, -Vec3::Z).unwrap();
		assert!((fading.mean - 31.9872).abs() < 1e-4 && fading.by_life > 0.0);
	}

	#[test]
	fn a_box_clipped_by_the_eye_integrates_over_its_launch_sites() {
		assert_eq!(box_front(0.0, [0.0; 3]), 0.0);
		assert_eq!(box_front(0.25, [1.0, 0.0, 0.0]), 0.75);
		assert_eq!(box_front(-0.5, [1.0, 1.0, 0.0]), 0.125);
		assert!((box_front(-0.5, [1.0; 3]) - 1.0 / 6.0).abs() < 1e-12);
		assert!((spread_front(0.0, [5.0, 3.0, 1.0], 0.0, 5.0) - 0.5).abs() < 1e-10);
		assert_eq!(spread_front(1.0, [0.0; 3], 2.0, 2.0), 0.75);
		let mut pop = FrontPopulation::default();
		pop.add(1.0, 0.5, 0.25);
		assert_eq!(pop.mean, 0.125);
		assert_eq!(pop.by_position + pop.by_life, pop.mean * (1.0 - pop.mean));
	}

	#[test]
	fn drag_halves_the_speed_every_one_over_drag_seconds() {
		let (_, velocity) = motion(Vec3::new(8.0, 0.0, 0.0), Vec3::ZERO, 2.0, Vec3::ZERO, 0.5);
		assert!((velocity.x - 4.0).abs() < 1e-4, "{velocity}");
		// with acceleration the velocity tends to Acceleration / (Drag · ln 2)
		let (_, velocity) = motion(Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0), 1.0, Vec3::ZERO, 100.0);
		assert!((velocity.y + 1.0 / std::f32::consts::LN_2).abs() < 1e-3, "{velocity}");
		// the distance as Studio's frames add it up: 24 steps of a sixtieth of a second at Drag 20
		let (position, _) = motion(Vec3::new(20.0, 0.0, 0.0), Vec3::ZERO, 20.0, Vec3::ZERO, 0.4);
		let step = (-20.0 * std::f32::consts::LN_2 / 60.0).exp();
		let frames: f32 = (0..24).map(|frame| 20.0 / 60.0 * step.powi(frame)).sum();
		assert!((position.x - frames).abs() < 1e-3, "{position} against {frames}");
	}

	/// Particles cap their light once exposed, as surfaces do, and land in steps of the exposed light:
	/// particle-bright's faint red squares (Transparency 0.9, Brightness 1 / 4 / 15 / 25, over a black
	/// wall in the dark) and particle-quantize's 50 stacked gray ones of opacity 1.01 / 255 (Color 0.36),
	/// each experiment as captured, against a Roblox client's levels at -2, 0 and +2 EV (0.747;
	/// notes/render.md "Particles")
	#[test]
	fn particles_cap_and_step_their_light_once_exposed() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use glam::Affine3A;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint, ContentId, NumberRange};
		let (state, renderer) = offline_renderer("particle-exposure");
		let white = white_image(&state);
		// (wall, eye, field of view, ambient, then per emitter where, Size, colour, opacity, Brightness, count;
		// and the client's levels per EV)
		type Emitter = (Vec3, f32, [f32; 3], f32, f32, u32);
		type Case<'a> = (f32, Vec3, f32, f32, &'a [Emitter], [(f32, &'a [f32]); 3]);
		let red = [1.0, 0.0, 0.0];
		let bright: [Emitter; 4] = [(Vec3::new(6.0, 2.5, 0.0), 1.0, red, 0.1, 1.0, 1), (Vec3::new(2.0, 2.5, 0.0), 1.0, red, 0.1, 4.0, 1), (Vec3::new(-2.0, 2.5, 0.0), 1.0, red, 0.1, 15.0, 1), (Vec3::new(-6.0, 2.5, 0.0), 1.0, red, 0.1, 25.0, 1)];
		let quantize: [Emitter; 1] = [(Vec3::new(2.5, 1.0, 0.0), 1.2, [0.36; 3], 1.01 / 255.0, 1.0, 50)];
		let cases: [Case; 2] = [
			(10.0, Vec3::new(0.0, 0.0, -45.0), 30.0, 0.0, &bright, [(-2.0, &[3.0, 10.0, 31.0, 32.3]), (0.0, &[11.6, 35.5, 35.5, 35.5]), (2.0, &[42.0, 42.0, 42.0, 42.0])]),
			(6.0, Vec3::new(0.0, -4.0, -75.0), 25.0, 0.5, &quantize, [(-2.0, &[0.0]), (0.0, &[12.0]), (2.0, &[17.6])]),
		];
		for (wall, eye, fov, ambient, emitters, client) in cases {
			let mut model = ModelBuilder::new("Exposure");
			model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, wall)), size: Vec3::new(200.0, 100.0, 1.0), color: [0, 0, 0], cast_shadow: false, ..Default::default() });
			for &(at, size, color, opacity, brightness, _) in emitters {
				let holder = model.part(&PartSpec { name: "Holder".into(), cframe: Affine3A::from_translation(at), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
				let color = Color3::new(color[0], color[1], color[2]);
				model.child(
					holder,
					InstanceBuilder::new("ParticleEmitter")
						.with_property("Texture", ContentId::from(white.clone()))
						.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, color), ColorSequenceKeypoint::new(1.0, color)] })
						.with_property("Size", constant(size))
						.with_property("Transparency", constant(1.0 - opacity))
						.with_property("Lifetime", NumberRange::new(10.0, 10.0))
						.with_property("Speed", NumberRange::new(0.0, 0.0))
						.with_property("Rate", 0.0f32)
						.with_property("LightEmission", 1.0f32)
						.with_property("Brightness", brightness),
				);
			}
			let mut scene = crate::scene::extract::extract(&model.into_document());
			for (emitter, &(.., count)) in scene.particles.iter_mut().zip(emitters) {
				emitter.bursts = vec![(0.0, count)];
			}
			let spec = super::super::CameraSpec::LookAt { eye: eye.into(), target: (eye + Vec3::Z * -eye.z).into(), fov };
			let (width, height) = (548u32, 372u32);
			let project = spec.place(None, width, height).view_projection(width as f32 / height as f32);
			for (exposure, levels) in client {
				scene.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(ambient), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, exposure_compensation: exposure, ..Default::default() };
				let view = super::super::ViewRequest { width, height, camera: spec.clone(), background: super::super::Background::Sky, ..Default::default() };
				let (images, _) = renderer.render(&scene, &[view]).unwrap();
				for (&(at, ..), &level) in emitters.iter().zip(levels) {
					let read = box_sum(&images[0], pixel_at(&project, at, (width, height)), 5, |pixel| pixel[..3].iter().map(|&channel| channel as f32).fold(0.0, f32::max)) / 25.0;
					assert!((read - level).abs() <= 1.5, "EV {exposure}, the emitter at {at}: {read} where the client shows {level}");
				}
			}
		}
	}

	/// The scene target stops what blends at its cap each time (particle.wgsl `fs_target_cap`; a Roblox
	/// client, 0.748, quality 21): 4 and 16 additive white squares at Brightness 4 under a black one of
	/// Transparency 0.2 read 97 of 255, the black square over the cap (r-object's float target drew 254), and a
	/// lone white square at Brightness 1 under a black one of 0.5, below the cap, 132 as before. The 97 is held to the level: it is a fifth of the
	/// target's 2.785 of √light, and with a cap of 7.84 (2.8) it was 98.
	#[test]
	fn what_blends_stops_at_the_target_cap() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint, ContentId, NumberRange};
		let (state, renderer) = offline_renderer("particle-cap");
		let white = white_image(&state);
		// (where, squares under, their Brightness, the black square's opacity, the client's level)
		let cases = [(Vec3::new(-3.5, 0.0, 0.0), 4u32, 4.0f32, 0.8f32, 97.0f32), (Vec3::new(0.0, 0.0, 0.0), 16, 4.0, 0.8, 97.0), (Vec3::new(3.5, 0.0, 0.0), 1, 1.0, 0.5, 132.0)];
		let mut model = ModelBuilder::new("TargetCap");
		model.part(&PartSpec { name: "Wall".into(), cframe: glam::Affine3A::from_translation(Vec3::new(0.0, 0.0, 10.0)), size: Vec3::new(200.0, 100.0, 1.0), color: [0, 0, 0], cast_shadow: false, ..Default::default() });
		let emitter = |color: Color3, size: f32, opacity: f32, light_emission: f32, brightness: f32, z_offset: f32| {
			InstanceBuilder::new("ParticleEmitter")
				.with_property("Texture", ContentId::from(white.clone()))
				.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, color), ColorSequenceKeypoint::new(1.0, color)] })
				.with_property("Size", constant(size))
				.with_property("Transparency", constant(1.0 - opacity))
				.with_property("Lifetime", NumberRange::new(10.0, 10.0))
				.with_property("Speed", NumberRange::new(0.0, 0.0))
				.with_property("Rate", 0.0f32)
				.with_property("LightEmission", light_emission)
				.with_property("ZOffset", z_offset)
				.with_property("Brightness", brightness)
		};
		for &(at, _, brightness, opacity, _) in &cases {
			let holder = model.part(&PartSpec { name: "Holder".into(), cframe: glam::Affine3A::from_translation(at), size: Vec3::splat(0.05), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(holder, emitter(Color3::new(1.0, 1.0, 1.0), 2.0, 1.0, 1.0, brightness, 0.0));
			model.child(holder, emitter(Color3::new(0.0, 0.0, 0.0), 1.2, opacity, 0.0, 1.0, 1.0));
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		for (index, emitter) in scene.particles.iter_mut().enumerate() {
			emitter.bursts = vec![(0.0, if index % 2 == 0 { cases[index / 2].1 } else { 1 })];
		}
		scene.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::ZERO, outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		let spec = super::super::CameraSpec::LookAt { eye: [0.0, 0.0, -15.0], target: [0.0, 0.0, 0.0], fov: 30.0 };
		let (width, height) = (640u32, 360u32);
		let project = spec.place(None, width, height).view_projection(width as f32 / height as f32);
		let view = super::super::ViewRequest { width, height, camera: spec, background: super::super::Background::Sky, bloom: false, ..Default::default() };
		let (images, _) = renderer.render(&scene, &[view]).unwrap();
		for (at, count, _, opacity, level) in cases {
			let read = box_sum(&images[0], pixel_at(&project, at, (width, height)), 1, |pixel| pixel[0] as f32);
			let limit = if count > 1 { 0.5 } else { 2.0 };
			assert!((read - level).abs() <= limit, "{count} squares under a black one of opacity {opacity}: {read} where the client shows {level}");
		}
	}

	/// Beams that add light stop at the scene target's cap as particles do (a Roblox client, 0.748, quality
	/// 21): 4 and 16 solid white beams of LightEmission 1 stacked under a black square of Transparency 0.5
	/// read 224 of 255, as a lone one does (r-object drew 255 where no cap came before the square), and a lone
	/// beam at Brightness 1 under one of 0.5, below the cap, 132.
	#[test]
	fn beams_that_add_light_stop_at_the_target_cap() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint, ContentId, NumberRange, Variant};
		let (state, renderer) = offline_renderer("beam-cap");
		let white = white_image(&state);
		let white_color = ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, Color3::new(1.0, 1.0, 1.0)), ColorSequenceKeypoint::new(1.0, Color3::new(1.0, 1.0, 1.0))] };
		let black = ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, Color3::new(0.0, 0.0, 0.0)), ColorSequenceKeypoint::new(1.0, Color3::new(0.0, 0.0, 0.0))] };
		// (where, beams stacked, the client's level)
		let cases = [(Vec3::new(-4.0, 0.0, 0.0), 4usize, 224.0f32), (Vec3::new(0.0, 0.0, 0.0), 16, 224.0), (Vec3::new(4.0, 0.0, 0.0), 1, 132.0)];
		let mut model = ModelBuilder::new("BeamCap");
		model.part(&PartSpec { name: "Wall".into(), cframe: glam::Affine3A::from_translation(Vec3::new(0.0, 0.0, 10.0)), size: Vec3::new(200.0, 100.0, 1.0), color: [0, 0, 0], cast_shadow: false, ..Default::default() });
		for &(at, beams, _) in &cases {
			let holder = model.part(&PartSpec { name: "Holder".into(), cframe: glam::Affine3A::from_translation(at), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			let end = |y: f32| InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(glam::Affine3A::from_translation(Vec3::new(0.0, y, 0.0))));
			let (a0, a1) = (model.child(holder, end(1.0)), model.child(holder, end(-1.0)));
			for _ in 0..beams {
				model.child(
					holder,
					InstanceBuilder::new("Beam")
						.with_property("Attachment0", Variant::Ref(a0))
						.with_property("Attachment1", Variant::Ref(a1))
						.with_property("Color", white_color.clone())
						.with_property("Transparency", constant(0.0))
						.with_property("Width0", 2.0f32)
						.with_property("Width1", 2.0f32)
						.with_property("FaceCamera", true)
						.with_property("LightEmission", 1.0f32)
						.with_property("LightInfluence", 0.0f32),
				);
			}
			model.child(
				holder,
				InstanceBuilder::new("ParticleEmitter")
					.with_property("Texture", ContentId::from(white.clone()))
					.with_property("Color", black.clone())
					.with_property("Size", constant(1.2))
					.with_property("Transparency", constant(0.5))
					.with_property("Lifetime", NumberRange::new(10.0, 10.0))
					.with_property("Speed", NumberRange::new(0.0, 0.0))
					.with_property("Rate", 0.0f32)
					.with_property("LightEmission", 0.0f32)
					.with_property("ZOffset", 1.0f32),
			);
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		for emitter in scene.particles.iter_mut() {
			emitter.bursts = vec![(0.0, 1)];
		}
		scene.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::ZERO, outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		let spec = super::super::CameraSpec::LookAt { eye: [0.0, 0.0, -15.0], target: [0.0, 0.0, 0.0], fov: 30.0 };
		let (width, height) = (640u32, 360u32);
		let project = spec.place(None, width, height).view_projection(width as f32 / height as f32);
		let view = super::super::ViewRequest { width, height, camera: spec, background: super::super::Background::Sky, bloom: false, ..Default::default() };
		let (images, _) = renderer.render(&scene, &[view]).unwrap();
		for (at, beams, level) in cases {
			let read = box_sum(&images[0], pixel_at(&project, at, (width, height)), 1, |pixel| pixel[0] as f32);
			assert!((read - level).abs() <= 2.0, "{beams} beams under a black square of Transparency 0.5: {read} where the client shows {level}");
		}
	}

	#[test]
	fn lit_particles_take_the_stronger_ambient_per_channel() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{ContentId, NumberRange};

		let (state, renderer) = offline_renderer("particle-ambient");
		let mut model = ModelBuilder::new("Ambient");
		let anchor = model.part(&PartSpec { name: "Anchor".into(), transparency: 1.0, cast_shadow: false, ..Default::default() });
		model.child(
			anchor,
			InstanceBuilder::new("ParticleEmitter")
				.with_property("Texture", ContentId::from(white_image(&state)))
				.with_property("Size", constant(8.0))
				.with_property("Speed", NumberRange::new(0.0, 0.0))
				.with_property("Rate", 0.0f32)
				.with_property("LightInfluence", 1.0f32),
		);
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.particles[0].bursts = vec![(0.0, 1)];
		scene.environment = crate::scene::Environment {
			brightness: 0.0,
			ambient: Vec3::new(0.6, 0.0, 0.8),
			outdoor_ambient: Vec3::new(0.0, 0.8, 0.6),
			environment_diffuse_scale: 0.0,
			environment_specular_scale: 0.0,
			..Default::default()
		};
		let view = super::super::ViewRequest {
			width: 64,
			height: 64,
			camera: super::super::CameraSpec::LookAt { eye: [0.0, 0.0, 45.0], target: [0.0; 3], fov: 45.0 },
			background: super::super::Background::Color([0.0; 3]),
			bloom: false,
			..Default::default()
		};
		let (images, _) = renderer.render(&scene, &[view]).unwrap();
		let center = (32 * 64 + 32) * 4;
		for (&actual, expected) in images[0].rgba[center..center + 3].iter().zip([158, 199, 199]) {
			assert!(actual.abs_diff(expected) <= 1, "particle level {actual}, Roblox {expected}");
		}
	}

	/// An image file's coarser levels keep what a Roblox client's keep: its texels averaged on the stored
	/// values, the colour under transparent ones as it is. 256-texel images of alternate columns at 4
	/// texels a pixel, white beside black under alpha 0 and white beside opaque black, read 51 and 130 in a
	/// client (0.747, fixtures/texture-mips.luau "chain", two sessions; r-object's levels in linear light by a
	/// tent read 91 and 188)
	#[test]
	fn minified_image_files_keep_the_clients_levels() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use glam::Affine3A;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{ContentId, NumberRange};
		let (state, renderer) = offline_renderer("particle-mips");
		// 256-texel images whose even columns are opaque white and odd ones `odd`; where each is drawn, and
		// the client's level there
		let cases: [([u8; 4], Vec3, f32); 2] = [([0, 0, 0, 0], Vec3::new(15.0, 0.0, 0.0), 51.0), ([0, 0, 0, 255], Vec3::new(-15.0, 0.0, 0.0), 130.0)];
		let (width, height, fov, distance) = (240u32, 120u32, 40.0f32, 60.0f32);
		// 64 px across at 4 texels a pixel: the quad spans twice Size
		let size = 64.0 * (fov.to_radians() * 0.5).tan() * distance / (height as f32 * 0.5) / 2.0;
		let mut model = ModelBuilder::new("Mips");
		model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, 30.0)), size: Vec3::new(200.0, 100.0, 1.0), color: [0, 0, 0], cast_shadow: false, ..Default::default() });
		for (index, &(odd, at, _)) in cases.iter().enumerate() {
			let rgba: Vec<u8> = (0..256 * 256).flat_map(|texel| if texel % 2 == 0 { [255; 4] } else { odd }).collect();
			let path = state.path().join(format!("columns-{index}.png"));
			crate::output::write_png(&path, 256, 256, &rgba, false).unwrap();
			let uri = file_uri(&path);
			let holder = model.part(&PartSpec { name: "Holder".into(), cframe: Affine3A::from_translation(at), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(
				holder,
				InstanceBuilder::new("ParticleEmitter")
					.with_property("Texture", ContentId::from(uri))
					.with_property("Size", constant(size))
					.with_property("Lifetime", NumberRange::new(10.0, 10.0))
					.with_property("Speed", NumberRange::new(0.0, 0.0))
					.with_property("Rate", 0.0f32)
					.with_property("LightEmission", 0.0f32)
					.with_property("LightInfluence", 0.0f32)
					.with_property("Brightness", 1.0f32),
			);
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		for emitter in scene.particles.iter_mut() {
			emitter.bursts = vec![(0.0, 1)];
		}
		scene.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::ZERO, outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		let spec = super::super::CameraSpec::LookAt { eye: [0.0, 0.0, -distance], target: [0.0; 3], fov };
		let project = spec.place(None, width, height).view_projection(width as f32 / height as f32);
		let view = super::super::ViewRequest { width, height, camera: spec, background: super::super::Background::Sky, ..Default::default() };
		let (images, _) = renderer.render(&scene, &[view]).unwrap();
		for &(odd, at, level) in &cases {
			let read = box_sum(&images[0], pixel_at(&project, at, (width, height)), 9, |pixel| pixel[0] as f32) / 81.0;
			assert!((read - level).abs() <= 2.0, "white beside {odd:?}: {read} where the client shows {level}");
		}
	}

	/// A cross-fade weighs each frame's colour by its alpha: a white frame half faded into a transparent one
	/// reads the same whether black or white lies under the transparent texels (a Roblox client's 2 x 2 sheets,
	/// fixtures/playback-timing.luau "crossfade": 130 of 255 at blend 1/2 both; mixed straight, r-object drew the
	/// black one 46)
	#[test]
	fn cross_fades_weigh_each_frame_by_its_alpha() {
		// opaque white into transparent texels, black or white beneath
		let (images, middles) = half_faded("particle-crossfade", 240, &[([255; 4], [0, 0, 0, 0], Vec3::new(5.0, 0.0, 0.0)), ([255; 4], [255, 255, 255, 0], Vec3::new(-5.0, 0.0, 0.0))]);
		let reads: Vec<f32> = middles.into_iter().map(|middle| box_sum(&images[0], middle, 5, |pixel| pixel[0] as f32) / 25.0).collect();
		assert!(reads.iter().all(|read| (read - 130.0).abs() <= 3.0) && (reads[0] - reads[1]).abs() <= 1.0, "black beneath {}, white beneath {}: the client shows 130 for both", reads[0], reads[1]);
	}

	/// A view `width` pixels wide of 2 x 2 OneShot sheets before a black wall, half way through the cross-fade from their first
	/// frame to their second, and each sheet's middle there. `sheets`: the texel of the left frames, of the right ones, and where.
	fn half_faded(name: &str, width: u32, sheets: &[([u8; 4], [u8; 4], Vec3)]) -> (Vec<super::super::ViewImage>, Vec<(usize, usize)>) {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use glam::Affine3A;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{ContentId, Enum, NumberRange};
		let (state, renderer) = offline_renderer(name);
		let (height, fov, distance) = (120u32, 40.0f32, 30.0f32);
		let mut model = ModelBuilder::new("Fade");
		model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, 30.0)), size: Vec3::new(200.0, 100.0, 1.0), color: [0, 0, 0], cast_shadow: false, ..Default::default() });
		for (index, &(left, right, at)) in sheets.iter().enumerate() {
			let rgba: Vec<u8> = (0..64 * 64).flat_map(|texel| if texel % 64 < 32 { left } else { right }).collect();
			let path = state.path().join(format!("sheet-{index}.png"));
			crate::output::write_png(&path, 64, 64, &rgba, false).unwrap();
			let uri = file_uri(&path);
			let holder = model.part(&PartSpec { name: "Holder".into(), cframe: Affine3A::from_translation(at), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(
				holder,
				InstanceBuilder::new("ParticleEmitter")
					.with_property("Texture", ContentId::from(uri))
					.with_property("Size", constant(1.5))
					.with_property("Lifetime", NumberRange::new(0.3, 0.3))
					.with_property("Speed", NumberRange::new(0.0, 0.0))
					.with_property("Rate", 0.0f32)
					.with_property("LightEmission", 0.0f32)
					.with_property("LightInfluence", 0.0f32)
					.with_property("Brightness", 1.0f32)
					// Grid2x2, OneShot, cross-faded
					.with_property("FlipbookLayout", Enum::from_u32(1))
					.with_property("FlipbookMode", Enum::from_u32(1))
					.with_property("FlipbookBlendFrames", true),
			);
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		// 0.05 s old: 3 · 0.05 / 0.3, half way from the first frame to the second
		for emitter in scene.particles.iter_mut() {
			emitter.bursts = vec![(0.05, 1)];
		}
		scene.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::ZERO, outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		let spec = super::super::CameraSpec::LookAt { eye: [0.0, 0.0, -distance], target: [0.0; 3], fov };
		let project = spec.place(None, width, height).view_projection(width as f32 / height as f32);
		let view = super::super::ViewRequest { width, height, camera: spec, background: super::super::Background::Sky, ..Default::default() };
		let (images, _) = renderer.render(&scene, &[view]).unwrap();
		(images, sheets.iter().map(|&(.., at)| pixel_at(&project, at, (width, height))).collect())
	}

	/// Two partly transparent frames of different colours cross-fade weighed by their alphas, as a white
	/// frame and a transparent one do (a Roblox client half way between them over black, 0.747,
	/// `fixtures/playback-timing.luau` "crossfade2", two sessions alike: red into blue at alphas 255 / 255,
	/// 128 / 128, 255 / 64 and 64 / 255 read (130, 0, 130), (49, 0, 49), (132, 0, 14) and (14, 0, 132))
	#[test]
	fn cross_fades_of_two_colours_weigh_each_frame_by_its_alpha() {
		// (red's alpha, blue's alpha, where, the client's red and blue)
		let cases: [(u8, u8, Vec3, [f32; 2]); 4] = [(255, 255, Vec3::new(7.5, 0.0, 0.0), [130.0, 130.0]), (128, 128, Vec3::new(2.5, 0.0, 0.0), [49.0, 49.0]), (255, 64, Vec3::new(-2.5, 0.0, 0.0), [132.0, 14.0]), (64, 255, Vec3::new(-7.5, 0.0, 0.0), [14.0, 132.0])];
		let (images, middles) = half_faded("particle-crossfade2", 320, &cases.map(|(red, blue, at, _)| ([255, 0, 0, red], [0, 0, 255, blue], at)));
		for ((red, blue, _, client), middle) in cases.into_iter().zip(middles) {
			let sum = [0, 2].map(|channel| box_sum(&images[0], middle, 5, |pixel| pixel[channel] as f32 / 25.0));
			assert!((sum[0] - client[0]).abs() <= 2.0 && (sum[1] - client[1]).abs() <= 2.0, "red at {red} into blue at {blue}: {sum:?}, the client's {client:?}");
		}
	}

	/// WindAffectsDrag: Drag pulls the velocity towards Workspace.GlobalWind, the velocity relative to it
	/// decaying as the speed does (a Roblox client's particles at rest under GlobalWind 20 studs a second
	/// along X, measured at 0.969 and 1.985 s; fixtures/particle-probes.luau "wind")
	#[test]
	fn wind_pulls_particles_by_the_stepped_drag() {
		let wind = Vec3::new(20.0, 0.0, 0.0);
		for (drag, age, client) in [(0.5, 0.969, 2.86), (1.0, 0.969, 5.16), (2.0, 0.969, 8.55), (5.0, 0.969, 13.62), (0.5, 1.985, 10.88), (1.0, 1.985, 17.96), (2.0, 1.985, 25.98), (5.0, 1.985, 33.70)] {
			let (position, _) = motion(Vec3::ZERO, Vec3::ZERO, drag, wind, age);
			assert!((position.x - client).abs() < 0.08, "Drag {drag} at {age} s: {} against the client's {client}", position.x);
			assert_eq!((position.y, position.z), (0.0, 0.0));
		}
		// none without Drag; a particle leaving upwards rises as without wind and drifts as one at rest
		assert_eq!(motion(Vec3::ZERO, Vec3::ZERO, 0.0, wind, 1.0).0, Vec3::ZERO);
		let (rising, _) = motion(Vec3::new(0.0, 5.0, 0.0), Vec3::ZERO, 1.0, wind, 0.969);
		let (still, _) = motion(Vec3::new(0.0, 5.0, 0.0), Vec3::ZERO, 1.0, Vec3::ZERO, 0.969);
		assert!((rising.y - still.y).abs() < 1e-4 && (rising.y - 3.545).abs() < 0.02, "{rising}");
		assert!((rising.x - 5.16).abs() < 0.08, "{rising}");
		// the velocity tends to the wind
		let (_, velocity) = motion(Vec3::ZERO, Vec3::ZERO, 2.0, wind, 20.0);
		assert!((velocity - wind).length() < 1e-3, "{velocity}");
	}

	/// The wind is Workspace.GlobalWind of the place, for emitters with WindAffectsDrag only; a model file
	/// has none
	#[test]
	fn global_wind_reaches_wind_affected_emitters() {
		use rbx_dom_weak::InstanceBuilder;
		let place = |wind_affects: bool, with_workspace: bool| {
			let emitter = InstanceBuilder::new("ParticleEmitter").with_name("E").with_property("WindAffectsDrag", wind_affects).with_property("Drag", 1.0f32);
			let part = InstanceBuilder::new("Part").with_name("P").with_child(emitter);
			let root = if with_workspace {
				InstanceBuilder::new("DataModel").with_child(InstanceBuilder::new("Workspace").with_property("GlobalWind", rbx_dom_weak::types::Vector3::new(20.0, 0.0, -5.0)).with_child(part))
			} else {
				InstanceBuilder::new("DataModel").with_child(part)
			};
			let document = crate::scene::load::Document::new(rbx_dom_weak::WeakDom::new(root));
			let emitter = document.dom.descendants().find(|instance| instance.class == "ParticleEmitter").map(|instance| instance.referent()).unwrap();
			let instance = document.dom.get_by_ref(emitter).unwrap();
			crate::scene::particles::read(&document, emitter, instance, &mut Vec::new()).unwrap().wind
		};
		assert_eq!(place(true, true), Vec3::new(20.0, 0.0, -5.0));
		assert_eq!(place(false, true), Vec3::ZERO);
		assert_eq!(place(true, false), Vec3::ZERO);
	}

	#[test]
	fn flipbook_frames() {
		// OneShot: the 16 frames of a 4 x 4 sheet over the lifetime
		let emitter = ParticleEmitter { flipbook_layout: 2, flipbook_mode: 1, flipbook_blend_frames: false, ..emitter() };
		let mut rng = Rng::new(1, 1);
		assert_eq!(flipbook(&emitter, 0.0, 16.0, 0, &mut rng).0, 0);
		assert_eq!(flipbook(&emitter, 5.5, 16.0, 0, &mut rng).0, 5);
		assert_eq!(flipbook(&emitter, 16.0, 16.0, 0, &mut rng).0, 15);
		// Loop at 2 frames a second wraps after 8 seconds
		let looping = ParticleEmitter { flipbook_mode: 0, flipbook_framerate: (2.0, 2.0), ..emitter };
		assert_eq!(flipbook(&looping, 8.75, 100.0, 0, &mut rng).0, 1);
	}

	/// ParticleFlipbookMode.PingPong returns to the first frame. FlipbookBlendFrames
	/// crossfades linearly to that frame, including on a live emitter whose birth is cached.
	#[test]
	fn ping_pong_blends_back_to_the_first_frame() {
		use crate::scene::playback::Birth;

		let birth = Birth {
			at: 0.0,
			born: 0.0,
			spawned: 0.0,
			cframe: glam::Affine3A::IDENTITY,
			velocity: Vec3::ZERO,
			spin: Vec3::ZERO,
			stream: 1 << 40,
			index: 0,
			size: Vec3::ZERO,
			follow: None,
		};
		for (layout, last) in [(1, 3), (2, 15), (3, 63), (4, 1)] {
			let mut sheet = ParticleEmitter {
				flipbook_layout: layout,
				flipbook_size: (2, 1),
				flipbook_mode: 2,
				flipbook_framerate: (16.0, 16.0),
				flipbook_blend_frames: true,
				births: Some(Arc::new(VecDeque::from([birth]))),
				..emitter()
			};
			let mut cached = CachedEmitterSlot::new(&sheet);
			let turn = last as f32;
			for (position, expected) in [
				(0.0, (0, 1, 0.0)),
				(turn + 0.25, (last, last - 1, 0.25)),
				(2.0 * turn - 0.5, (1, 0, 0.5)),
				(2.0 * turn, (0, 1, 0.0)),
			] {
				let age = position / 16.0;
				sheet.clocks = (age, age);
				assert_eq!(simulate(&sheet)[0].frames, expected, "layout {layout} at {position}");
				assert_eq!(cached.simulate_live(&sheet)[0].frames, expected, "cached layout {layout} at {position}");
			}
		}
	}

	/// Unblended, Loop and PingPong sheets show the frame before at a whole frame, as OneShot ones do: a
	/// Roblox client's 4 x 4 sheets frozen whole frames old on its 60-frames-a-second clock
	/// (fixtures/playback-timing.luau "edges", two sessions)
	#[test]
	fn unblended_loops_show_the_frame_before_at_a_whole_frame() {
		let mut rng = Rng::new(1, 1);
		let sheet = |mode: u32, framerate: f32| ParticleEmitter { flipbook_layout: 2, flipbook_mode: mode, flipbook_blend_frames: false, flipbook_framerate: (framerate, framerate), ..emitter() };
		// (mode, framerate, frames of age, the client's frame); Loop 0, PingPong 2
		let cases = [(0, 30.0, 1, 0), (0, 30.0, 2, 0), (0, 30.0, 3, 1), (0, 30.0, 4, 1), (0, 40.0, 2, 1), (0, 40.0, 3, 1), (0, 40.0, 9, 5), (0, 40.0, 11, 7), (0, 60.0, 1, 0), (0, 60.0, 8, 7), (0, 120.0, 8, 15), (0, 120.0, 9, 1), (2, 30.0, 4, 1), (2, 60.0, 11, 10), (2, 120.0, 8, 15), (2, 120.0, 9, 13), (2, 120.0, 11, 9)];
		for (mode, framerate, frames, client) in cases {
			let (frame, _, blend) = flipbook(&sheet(mode, framerate), frames as f32 / 60.0, 5.0, 0, &mut rng);
			assert_eq!((frame, blend), (client, 0.0), "mode {mode} at {framerate} frames a second, {frames} frames old");
		}
		// cross-faded, a whole frame shows itself
		let blended = ParticleEmitter { flipbook_blend_frames: true, ..sheet(0, 60.0) };
		assert_eq!(flipbook(&blended, 8.0 / 60.0, 5.0, 0, &mut rng).0, 8);
	}

	/// Cross-faded, a OneShot sheet runs to its last frame at the end of the life: 15 · age / Lifetime on
	/// a 4 x 4 sheet, 3 on a 2 x 2 and 63 on an 8 x 8 (a Roblox client's frames, fixtures/
	/// playback-timing.luau "sheet" and "sheet2"), not 16, 4 and 64 as unblended sheets keep; unblended,
	/// a frame reached exactly still shows the one before (the client's frame 7 at 16 · age / Lifetime =
	/// 8.0).
	#[test]
	fn cross_faded_one_shot_sheets_end_on_their_last_frame() {
		let mut rng = Rng::new(1, 1);
		for (layout, count) in [(1u32, 4.0f32), (2, 16.0), (3, 64.0)] {
			let blended = ParticleEmitter { flipbook_layout: layout, flipbook_mode: 1, flipbook_blend_frames: true, ..emitter() };
			for life in [0.1f32, 0.3, 0.55, 0.9] {
				let (frame, next, blend) = flipbook(&blended, life * 0.15, 0.15, 0, &mut rng);
				let position = (count - 1.0) * life;
				assert_eq!(frame, position.floor() as u32, "{count} frames at {life}");
				assert_eq!(next, frame + 1);
				assert!((blend - position.fract()).abs() < 1e-4, "{count} frames at {life}: blend {blend}");
			}
			// the last frame whole at the end of the life
			let (frame, _, blend) = flipbook(&blended, 0.15, 0.15, 0, &mut rng);
			assert_eq!((frame, blend), (count as u32 - 1, 0.0));
		}
		// unblended, each frame keeps a sixteenth of the life, the one before at a whole frame (an age of 3
		// frames at Lifetime 0.1 s, as the client was frozen at)
		let unblended = ParticleEmitter { flipbook_layout: 2, flipbook_mode: 1, flipbook_blend_frames: false, ..emitter() };
		assert_eq!(flipbook(&unblended, 0.55 * 0.15, 0.15, 0, &mut rng), (8, 9, 0.0));
		assert_eq!(flipbook(&unblended, 3.0 / 60.0, 0.1, 0, &mut rng), (7, 8, 0.0));
		assert_eq!(flipbook(&unblended, 2.0 / 60.0, 0.1, 0, &mut rng), (5, 6, 0.0));
		assert_eq!(flipbook(&unblended, 0.0, 0.1, 0, &mut rng), (0, 1, 0.0));
		// from a random first frame s, s + (15 - s) · age / Lifetime
		let random = ParticleEmitter { flipbook_layout: 2, flipbook_mode: 1, flipbook_blend_frames: true, flipbook_start_random: true, ..emitter() };
		for stream in 0..16 {
			let start = {
				let mut rng = Rng::new(7, stream);
				rng.range(random.flipbook_framerate);
				(rng.unit() * 16.0).floor()
			};
			let (frame, _, blend) = flipbook(&random, 0.5 * 0.15, 0.15, 0, &mut Rng::new(7, stream));
			let position = start + (15.0 - start) * 0.5;
			assert_eq!(frame, position.floor() as u32);
			assert!((blend - position.fract()).abs() < 1e-4);
		}
	}

	/// A Random sheet's frames by particle: xorshift32((index << 16) + step) mod count, the step at the
	/// index's measured phase (a Roblox client's sheets frozen 0-63 frames old on its 60-frames-a-second
	/// clock, fixtures/playback-timing.luau "random": each row one capture half, 64 emitters' particles of
	/// that index; two sessions alike)
	#[test]
	fn random_sheets_follow_each_particles_place_in_its_emitter() {
		// (index, layout: 1 = 2 x 2, 2 = 4 x 4, 3 = 8 x 8, framerate, the client's frames at 0, 1, 2... frames old)
		let phase_zero: Vec<u32> = [vec![11; 61], vec![10; 3]].concat();
		let cases: [(u64, u32, f32, &[u32]); 15] = [
			(118, 2, 1.0, &phase_zero),
			(0, 2, 60.0, &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 1, 0, 3, 2, 5, 4, 7, 6, 9, 8, 11, 10, 13, 12, 15, 14, 2, 3, 0, 1, 6, 7, 4, 5, 10, 11, 8, 9, 14, 15, 12, 13, 3, 2, 1, 0, 7, 6, 5, 4, 11, 10, 9, 8, 15, 14, 13, 12]),
			(0, 2, 30.0, &[0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13, 14, 14, 15, 15, 1, 1, 0, 0, 3, 3, 2, 2]),
			(11, 2, 60.0, &[5, 5, 4, 7, 6, 1, 0, 3, 2, 13, 12, 15, 14, 9, 8, 11, 10, 4, 5, 6, 7, 0, 1, 2, 3, 12, 13, 14, 15, 8, 9, 10, 11, 7, 6, 5, 4, 3, 2, 1, 0, 15, 14, 13, 12, 11, 10, 9, 8, 6, 7, 4, 5, 2, 3, 0, 1, 14, 15, 12, 13, 10, 11, 8]),
			(12, 2, 30.0, &[6, 6, 7, 7, 4, 4, 5, 5, 2, 2, 3, 3, 0, 0, 1, 1, 14, 14, 15, 15, 12, 12, 13, 13, 10, 10, 11, 11, 8, 8, 9, 9, 7, 7, 6, 6]),
			(7, 3, 60.0, &[35, 2, 33, 0, 39, 6, 37, 4, 43, 10, 41, 8, 47, 14, 45, 12, 18, 51, 16, 49, 22, 55, 20, 53, 26, 59, 24, 57, 30, 63, 28, 61, 1, 32, 3, 34, 5, 36, 7, 38, 9, 40, 11, 42, 13, 44, 15, 46, 48, 17, 50, 19, 52, 21, 54, 23, 56, 25, 58, 27, 60, 29, 62, 31]),
			(7, 1, 60.0, &[3, 2, 1, 0, 3, 2, 1, 0, 3, 2, 1, 0, 3, 2, 1, 0, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 2, 3, 0, 1, 1, 0, 3, 2]),
			(2, 2, 120.0, &[1, 3, 5, 7, 9, 11, 13, 15, 0, 2, 4, 6, 8, 10, 12, 14, 3, 1, 7, 5, 11, 9, 15, 13, 2, 0, 6, 4, 10, 8, 14, 12]),
			(2, 2, 7.5, &[1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 3, 3, 3, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 5, 5, 5, 5, 5, 5, 5, 5, 4, 4]),
			(30, 3, 30.0, &[47, 47, 14, 14, 45, 45, 12, 12, 43, 43, 10, 10, 41, 41, 8, 8, 39, 39, 6, 6, 37, 37, 4, 4, 35, 35, 2, 2, 33, 33, 0, 0, 30, 30, 63, 63]),
			(31, 1, 12.0, &[3, 3, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 3, 3, 3, 3, 3, 2, 2, 2, 2, 2, 1, 1, 1]),
			(56, 2, 7.5, &[12, 12, 13, 13, 13, 13, 13, 13, 13, 13, 14, 14, 14, 14, 14, 14, 14, 14, 15, 15, 15, 15, 15, 15, 15, 15, 8, 8, 8, 8]),
			(57, 2, 60.0, &[12, 13, 14, 15, 8, 9, 10, 11, 4, 5, 6, 7, 0, 1, 2, 3, 13, 12, 15, 14, 9, 8, 11, 10, 5, 4, 7, 6, 1, 0, 3, 2]),
			(103, 2, 90.0, &[3, 1, 0, 6, 5, 11, 10, 8, 15, 13, 12, 3, 0, 6, 7, 5, 10, 8, 9, 15, 12, 1, 0, 2, 5, 7, 6, 8, 11, 13, 12, 14]),
			(102, 3, 20.0, &[19, 50, 50, 50, 17, 17, 17, 48, 48, 48, 23, 23, 23, 54, 54, 54, 21, 21, 21, 52, 52, 52, 27, 27, 27, 58, 58, 58]),
		];
		for (index, layout, framerate, client) in cases {
			let sheet = ParticleEmitter { flipbook_layout: layout, flipbook_mode: 3, flipbook_blend_frames: false, flipbook_framerate: (framerate, framerate), lifetime: (5.0, 5.0), ..emitter() };
			let drawn: Vec<u32> = (0..client.len()).map(|frames| flipbook(&sheet, frames as f32 / 60.0, 5.0, index, &mut Rng::new(1, 1)).0).collect();
			assert_eq!(drawn, client, "particle {index} of a {layout} sheet at {framerate} frames a second");
		}
		// past index 127 each particle has its own phase too (8 x 8 sheets at framerate 1, 0-63 frames old;
		// two sessions alike): the first step at 52, 2, 59 and 8 frames, the second for 165 at 62
		let runs = |parts: &[(u32, usize)]| -> Vec<u32> { parts.iter().flat_map(|&(frame, count)| std::iter::repeat_n(frame, count)).collect() };
		let past: [(u64, Vec<u32>); 4] = [(130, runs(&[(33, 52), (0, 12)])), (165, runs(&[(18, 2), (51, 60), (16, 2)])), (202, runs(&[(5, 59), (36, 5)])), (255, runs(&[(31, 8), (62, 56)]))];
		for (index, client) in past {
			let sheet = ParticleEmitter { flipbook_layout: 3, flipbook_mode: 3, flipbook_blend_frames: false, flipbook_framerate: (1.0, 1.0), lifetime: (5.0, 5.0), ..emitter() };
			for seed in 1..4 {
				let drawn: Vec<u32> = (0..client.len()).map(|frames| flipbook(&sheet, frames as f32 / 60.0, 5.0, index, &mut Rng::new(seed, 1)).0).collect();
				assert_eq!(drawn, client, "particle {index} of an 8 x 8 sheet at framerate 1 (seed {seed})");
			}
		}
		// an emitter's twelfth particle twelve frames old, and so on (P25's coded sheets: one emitter caught
		// at 0-11 frames, a particle each): 0, 1, 3, 2, 6, 7, 5, 4, 12, 12, 15, 15 at 60, 0, 1, 0, 0, 0, 1, 0... at 30
		for (framerate, client) in [(60.0, [0, 1, 3, 2, 6, 7, 5, 4, 12, 12, 15, 15]), (30.0, [0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0])] {
			let sheet = ParticleEmitter { flipbook_layout: 2, flipbook_mode: 3, flipbook_blend_frames: false, flipbook_framerate: (framerate, framerate), lifetime: (5.0, 5.0), ..emitter() };
			let drawn: Vec<u32> = (0..12u64).map(|k| flipbook(&sheet, k as f32 / 60.0, 5.0, k, &mut Rng::new(1, 1)).0).collect();
			assert_eq!(drawn, client, "{framerate} frames a second");
		}
	}

	/// A Random sheet with FlipbookStartRandom runs its particle's own sequence a whole number of steps on,
	/// at the same phase; cross-faded it blends a step's frame into the next by the step's fraction (a Roblox
	/// client's coded 8 x 8 sheets followed frame by frame, and 2 x 2 red, green, blue and white sheets
	/// frozen 0-63 frames old, two sessions alike; fixtures/playback-timing.luau "random")
	#[test]
	fn random_sheets_start_whole_steps_on_and_cross_fade_by_the_step() {
		// (framerate, the client's frames of a first particle at 0, 1, 2... frames old)
		let started: [(f32, &[u32]); 3] = [
			(60.0, &[23, 54, 21, 52, 27, 58, 25, 56, 31, 62, 29, 60, 4, 37, 6, 39, 0, 33, 2, 35, 12, 45, 14, 47]),
			(20.0, &[11, 11, 40, 40, 40, 9, 9, 9, 46, 46, 46, 15, 15, 15, 44, 44, 44, 13, 13, 13, 19, 19, 19, 50]),
			(7.5, &[13, 13, 13, 13, 13, 19, 19, 19, 19, 19, 19, 19, 19, 50, 50, 50, 50, 50, 50, 50, 50, 17, 17, 17]),
		];
		for (framerate, client) in started {
			let plain = ParticleEmitter { flipbook_layout: 3, flipbook_mode: 3, flipbook_framerate: (framerate, framerate), lifetime: (5.0, 5.0), ..emitter() };
			let start = ParticleEmitter { flipbook_start_random: true, ..plain.clone() };
			let sequence = |sheet: &ParticleEmitter, seed: u64, shift: f32| -> Vec<u32> { (0..client.len()).map(|frames| flipbook(sheet, frames as f32 / 60.0 + shift / framerate, 5.0, 0, &mut Rng::new(seed, 1)).0).collect() };
			// the client's: the plain sequence some whole steps on, under the sheet's 64
			assert!((0..64).any(|steps| sequence(&plain, 1, steps as f32) == client), "{framerate}: {client:?}");
			// r-object's: likewise, a step drawn per particle
			for seed in 1..6 {
				let drawn = sequence(&start, seed, 0.0);
				assert!((0..64).any(|steps| sequence(&plain, seed, steps as f32) == drawn), "{framerate}, seed {seed}: {drawn:?}");
			}
		}
		// (index, framerate, age in frames, the client's frame, next and blend)
		type Blended = (u64, f32, u32, (u32, u32, f32));
		let blended: [Blended; 8] = [
			(0, 1.0, 8, (0, 1, 0.560)),
			(0, 1.0, 17, (0, 1, 0.714)),
			(0, 1.0, 44, (1, 2, 0.159)),
			(0, 1.0, 57, (1, 2, 0.376)),
			(3, 2.0, 5, (1, 0, 0.275)),
			(3, 2.0, 13, (1, 0, 0.544)),
			(3, 2.0, 33, (0, 3, 0.203)),
			(3, 2.0, 45, (0, 3, 0.612)),
		];
		for (index, framerate, frames, (frame, next, blend)) in blended {
			let sheet = ParticleEmitter { flipbook_layout: 1, flipbook_mode: 3, flipbook_blend_frames: true, flipbook_framerate: (framerate, framerate), lifetime: (5.0, 5.0), ..emitter() };
			let drawn = flipbook(&sheet, frames as f32 / 60.0, 5.0, index, &mut Rng::new(1, 1));
			assert!(drawn.0 == frame && drawn.1 == next && (drawn.2 - blend).abs() < 0.01, "particle {index} at {frames} frames: {drawn:?}, the client's {frame} -> {next} at {blend}");
		}
	}

	#[test]
	fn spread_stays_within_its_angles() {
		let mut rng = Rng::new(3, 3);
		for _ in 0..1000 {
			// (30, 0) from Top turns about X only: no X component, at most 30 degrees off Y
			let direction = spread(Vec3::Y, glam::Vec2::new(30.0, 0.0), &mut rng);
			assert!(direction.x.abs() < 1e-5 && direction.y >= 30f32.to_radians().cos() - 1e-5, "{direction}");
		}
	}

	/// Decides "particle-quad" (studio-automation automation/particles/particle-quad/20261231T163820).
	/// In both Studio 0.751.0.7511587 client runs the centres were 12 studs (480 pixels) apart.
	/// The opaque squares spanned 160 and 320 pixels on each axis at Size 2 and 4 respectively.
	#[test]
	fn quads_span_twice_the_size() {
		let camera = super::super::camera::CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0, 0.0, 0.0], fov: 20.0 }.place(None, 100, 100);
		for (size, side) in [(2.0, 4.0), (4.0, 8.0)] {
			let emitter = ParticleEmitter { size_keys: vec![(0.0, size, 0.0), (1.0, size, 0.0)], bursts: vec![(0.0, 1)], ..emitter() };
			let mut vertices = Vec::new();
			quads(&emitter, &simulate(&emitter), &camera, 1.0, None, &mut vertices);
			assert_eq!(vertices.len(), 6);
			for axis in 0..2 {
				let coords = vertices.iter().map(|vertex| vertex.position[axis]);
				let span = coords.clone().fold(f32::MIN, f32::max) - coords.fold(f32::MAX, f32::min);
				assert!((span - side).abs() < 1e-4, "Size {size}, axis {axis}: {span} studs");
			}
		}
	}

	/// ZOffset, positive or negative, leaves a particle's quad where it is, the same size on screen, and hands the
	/// shader the offset for its corners' depths; a quad is dropped only once every corner is behind the eye or brought past
	/// it, a flat one whose middle the offset brings past the eye keeping the corners still in front
	/// (`fixtures/draw-order.luau` "zcut" in a Roblox client: such squares show their far part).
	#[test]
	fn zoffset_moves_only_the_corners_depth() {
		// the camera 10 studs above the emitter looking down at it 30 studs ahead
		let camera = super::super::camera::CameraSpec::LookAt { eye: [0.0, 10.0, -30.0], target: [0.0, 0.0, 0.0], fov: 40.0 }.place(None, 100, 100);
		let draw = |orientation: u32, z_offset: f32| {
			let emitter = ParticleEmitter { orientation, z_offset, speed: (0.01, 0.01), size_keys: vec![(0.0, 2.0, 0.0), (1.0, 2.0, 0.0)], bursts: vec![(0.0, 1)], ..emitter() };
			let mut vertices = Vec::new();
			quads(&emitter, &simulate(&emitter), &camera, 1.0, None, &mut vertices);
			vertices
		};
		let depth = camera.depth(Vec3::ZERO);
		let plain = draw(3, 0.0);
		let offset = draw(3, depth - 0.5);
		assert_eq!(plain.len(), 6);
		assert_eq!(plain.iter().map(|vertex| vertex.position).collect::<Vec<_>>(), offset.iter().map(|vertex| vertex.position).collect::<Vec<_>>());
		assert!(offset.iter().all(|vertex| vertex.z_offset == depth - 0.5));
		// a flat square (moving up, lying on the ground) whose middle goes 0.5 studs past the eye still draws:
		// its far corners stay in front; one facing the camera, all at one depth, does not
		assert_eq!(draw(3, depth + 0.5).len(), 6);
		assert!(draw(0, depth + 0.5).is_empty());
		// all four corners brought past the eye: nothing
		assert!(draw(3, depth + 5.0).is_empty());
		// a negative ZOffset alike, its quad where it is and its corners' depths pushed back (`fixtures/draw-order.luau`
		// "zstrip" in a Roblox client), whether it faces the camera or lies flat
		for orientation in [0, 3] {
			let pushed = draw(orientation, -3.0);
			assert_eq!(draw(orientation, 0.0).iter().map(|vertex| vertex.position).collect::<Vec<_>>(), pushed.iter().map(|vertex| vertex.position).collect::<Vec<_>>());
			assert!(pushed.iter().all(|vertex| vertex.z_offset == -3.0));
		}
	}

	#[test]
	fn only_quads_facing_the_camera_fade_by_depth() {
		let camera = super::super::camera::CameraSpec::LookAt { eye: [0.0, 20.0, -40.0], target: [0.0, 0.0, 0.0], fov: 20.0 }.place(None, 100, 100);
		let fade_depth = |orientation| {
			let emitter = ParticleEmitter { orientation, speed: (1.0, 1.0), size_keys: vec![(0.0, 4.0, 0.0), (1.0, 4.0, 0.0)], bursts: vec![(0.0, 1)], ..emitter() };
			let mut vertices = Vec::new();
			quads(&emitter, &simulate(&emitter), &camera, 1.0, None, &mut vertices);
			assert!(!vertices.is_empty(), "orientation {orientation} drew nothing");
			vertices[0].soft_depth
		};
		// camera-facing quads fade in over their Size in front of what is behind them
		assert_eq!(fade_depth(0), 4.0 * SOFT_DEPTH);
		// those of the other three orientations do not: at Size 4 and a fraction of a stud off the floor
		// that fade would leave almost nothing of a ground ring, and the engine draws it plainly
		for orientation in [1, 2, 3] {
			assert!(fade_depth(orientation) < 0.01, "orientation {orientation}");
		}
	}

	/// A Roblox client draws no velocity-oriented particle moving at 1e-4 studs a second or slower, by the
	/// speed it has then (fixtures/particle-probes.luau "slow"); camera-facing ones draw at any speed
	#[test]
	fn velocity_oriented_particles_slower_than_the_least_speed_draw_nothing() {
		let camera = super::super::camera::CameraSpec::LookAt { eye: [0.0, 20.0, -40.0], target: [0.0, 0.0, 0.0], fov: 20.0 }.place(None, 100, 100);
		let drawn = |orientation: u32, speed: f32, drag: f32| {
			// emitted a second before the render
			let emitter = ParticleEmitter { orientation, speed: (speed, speed), drag, lifetime: (5.0, 5.0), size_keys: vec![(0.0, 1.0, 0.0), (1.0, 1.0, 0.0)], bursts: vec![(1.0, 1)], ..emitter() };
			let mut vertices = Vec::new();
			quads(&emitter, &simulate(&emitter), &camera, 1.0, None, &mut vertices);
			!vertices.is_empty()
		};
		for orientation in [2, 3] {
			// a game's black hole's flipbooks, at 2.8e-5 studs a second, and the client's cut
			assert!(!drawn(orientation, 2.8e-5, 0.0) && !drawn(orientation, 1e-4, 0.0), "orientation {orientation}");
			assert!(drawn(orientation, 1.1e-4, 0.0) && drawn(orientation, 1.5e-4, 0.0), "orientation {orientation}");
		}
		// one slowed under it by Drag goes too (from 1 stud a second, a second on: 2^-12 and 2^-14 of it left)
		assert!(drawn(2, 1.0, 12.0) && !drawn(2, 1.0, 14.0));
		assert!(drawn(0, 2.8e-5, 0.0) && drawn(0, 0.0, 0.0));
	}

	#[test]
	fn shaded_area_is_what_lands_on_screen() {
		let camera = super::super::camera::CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0, 0.0, 0.0], fov: 20.0 }.place(None, 100, 100);
		let view = camera.view_projection(1.0);
		let half = 40.0 * 10f32.to_radians().tan();
		let square = |depth: f32, shift: f32, size: f32| {
			let corner = |x: f32, y: f32| Vec3::new(x + shift, y, depth);
			[[corner(-size, -size), corner(size, -size), corner(size, size)], [corner(-size, -size), corner(size, size), corner(-size, size)]]
		};
		// a square a quarter of the view's height across, at the camera's target: 1/16 of the view
		let whole = shaded_area(&view, square(0.0, 0.0, half * 0.25).into_iter());
		assert!((whole - 1.0 / 16.0).abs() < 1e-3, "{whole}");
		// half off the view's right edge: half of it
		let cut = shaded_area(&view, square(0.0, half, half * 0.25).into_iter());
		assert!((cut - 1.0 / 32.0).abs() < 1e-3, "{cut}");
		// wider than the view: all of it, once
		let over = shaded_area(&view, square(0.0, 0.0, half * 5.0).into_iter());
		assert!((over - 1.0).abs() < 1e-3, "{over}");
		// lying flat, seen from 60 degrees off its face: half the area
		let flat = |x: f32, z: f32| {
			let angle = 60f32.to_radians();
			Vec3::new(x * 0.25 * half, z * angle.cos() * 0.25 * half, z * angle.sin() * 0.25 * half)
		};
		let tilted = shaded_area(&view, [[flat(-1.0, -1.0), flat(1.0, -1.0), flat(1.0, 1.0)], [flat(-1.0, -1.0), flat(1.0, 1.0), flat(-1.0, 1.0)]].into_iter());
		assert!((tilted - 1.0 / 32.0).abs() < 2e-3, "{tilted}");
		// edge on, and behind the eye: nothing
		let edge = |x: f32, z: f32| Vec3::new(x, 0.0, z);
		assert!(shaded_area(&view, [[edge(-1.0, -1.0), edge(1.0, -1.0), edge(1.0, 1.0)]].into_iter()) < 1e-6);
		assert!(shaded_area(&view, square(-60.0, 0.0, 1.0).into_iter()) < 1e-6);
	}

	/// 16,000 particles out are drawn, as many as an emitter draws; of 16,001 none are, until one of them is gone.
	#[test]
	fn an_emitter_with_too_many_out_draws_none() {
		let birth = |stream: u64| crate::scene::playback::Birth {
			at: 0.0,
			born: 0.0,
			spawned: 0.0,
			cframe: glam::Affine3A::IDENTITY,
			velocity: Vec3::ZERO,
			spin: Vec3::ZERO,
			stream: (1 << 40) + stream,
			index: stream,
			size: Vec3::ONE,
			follow: None,
		};
		let of = |count: usize, lifetime: (f32, f32), age: f32| ParticleEmitter {
			lifetime,
			births: Some(std::sync::Arc::new((0..count as u64).map(birth).collect())),
			clocks: (age, age),
			..emitter()
		};
		let drawn = |emitter: &ParticleEmitter| {
			let particles = simulate(emitter);
			assert_eq!(CachedEmitterSlot::new(emitter).simulate_live(emitter).len(), particles.len());
			particles.len()
		};
		assert_eq!(drawn(&of(MOST_OUT, (5.0, 5.0), 1.0)), MAX_PARTICLES);
		assert_eq!(drawn(&of(MOST_OUT + 1, (5.0, 5.0), 1.0)), 0);
		// (of 24,000 with lifetimes from 1 to 20 s about 15,200 are out at 8 s, and 17,700 at 6 s)
		assert_eq!(drawn(&of(24_000, (1.0, 20.0), 6.0)), 0);
		assert_eq!(drawn(&of(24_000, (1.0, 20.0), 8.0)), MAX_PARTICLES);
		assert_eq!(drawn(&of(24_000, (1.0, 20.0), 20.0)), 0);
	}

	#[test]
	fn overdraw_is_capped() {
		// 20000 particles each filling the view: thinned to about MAX_OVERDRAW of them
		let emitter = ParticleEmitter { size_keys: vec![(0.0, 50.0, 0.0), (1.0, 50.0, 0.0)], bursts: vec![(0.0, 20000)], ..emitter() };
		let camera = super::super::camera::CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0, 0.0, 0.0], fov: 20.0 }.place(None, 100, 100);
		let particles = simulate(&emitter);
		let covered = coverage(&emitter, &particles, &camera, 1.0, 1.0);
		assert!((covered - 20000.0).abs() < 1e-2, "{covered}");
		let mut vertices = Vec::new();
		quads(&emitter, &particles, &camera, MAX_OVERDRAW / covered, None, &mut vertices);
		// their opacity summed: the cap's worth, in about a tenth more quads (each particle's draw is
		// random: within a few percent of the cap)
		let drawn = vertices.iter().map(|vertex| vertex.color[3]).sum::<f32>() / 6.0;
		assert!((drawn - MAX_OVERDRAW).abs() < MAX_OVERDRAW * 0.05, "{drawn}");
		assert!(vertices.len() / 6 <= (MAX_OVERDRAW * 1.12) as usize, "{}", vertices.len() / 6);
	}

	/// A FacingCameraWorldUp quad counts by what it covers of the view: its two triangles as they are drawn, though it leans, lies back or
	/// has its middle beside the view. Checked with 100 x 100 rays from the eye, which meet them no nearer than the near plane. The estimate
	/// that says whether to count them at all isn't below that for any of these.
	#[test]
	fn a_leaning_quad_counts_as_it_lands_on_the_view() {
		let facing = ParticleEmitter { orientation: 1, bursts: vec![(2.0, 1)], ..emitter() };
		let made = simulate(&facing)[0];
		let (mut wrong, mut most) = (Vec::new(), 0.0f32);
		let mut check = |name: String, axes: glam::Mat3, fov: f32, aspect: f32, particle: Particle| {
			let camera = Camera::perspective(Vec3::ZERO, glam::Affine3A::from_mat3(axes), fov, 0.1);
			let view = camera.view_projection(aspect);
			let mut vertices: Vec<ParticleVertex> = Vec::new();
			quads(&facing, &[particle], &camera, 1.0, Some(&view), &mut vertices);
			let triangles: Vec<[Vec3; 3]> = vertices.chunks_exact(3).map(|corners| [0, 1, 2].map(|corner| Vec3::from(corners[corner].position))).collect();
			let tan = (fov.to_radians() * 0.5).tan();
			let met = |ray: Vec3| {
				triangles.iter().filter(|[a, b, c]| {
					let normal = (b - a).cross(c - a);
					let depth = a.dot(normal) / ray.dot(normal);
					let inside = |from: &Vec3, to: &Vec3| (to - from).cross(ray * depth - from).dot(normal) >= 0.0;
					depth >= 0.1 && inside(a, b) && inside(b, c) && inside(c, a)
				}).count()
			};
			let across = |index: usize| (index as f32 + 0.5) / 50.0 - 1.0;
			let drawn = (0..10_000).map(|index| met(axes * Vec3::new(across(index % 100) * tan * aspect, across(index / 100) * tan, -1.0))).sum::<usize>() as f32 / 1e4;
			let counted = coverage(&facing, &[particle], &camera, aspect, 1.0);
			let summary = precompute_emitter(&facing, &[particle]).1;
			let near = coverage_depth(&facing, &camera, camera.depth(particle.position), camera.depth(particle.position)).unwrap();
			let bound = covers_at_most(&facing, &summary, &camera, aspect, near);
			if (counted - drawn).abs() > 0.02 || bound < counted - 1e-4 {
				wrong.push(format!("{name}: counted {counted}, at most {bound}, drawn {drawn}"));
			}
			most = most.max(counted);
			counted
		};
		let still = |position: Vec3, size: f32| Particle { position, size, rotation: 0.0, squash: 0.0, ..made };
		// a square view of 2 degrees, the quad's middle 8.5 studs to its right and 6 ahead: it covers all of it
		let leaning = glam::Mat3::from_cols(Vec3::new(0.28, 0.96, 0.0), Vec3::new(-0.96, 0.28, 0.0), Vec3::Z);
		assert!((check("from beside".into(), leaning, 2.0, 1.0, still(Vec3::new(1.228, 8.496, -6.0), 5.0)) - 1.0).abs() < 1e-4);
		// 4 by 4 studs of a level view of 20 by 20, and leaning by 60 degrees half as much
		for (roll, share) in [(0.0f32, 0.04), (60.0, 0.02)] {
			let axes = glam::Mat3::from_rotation_z(roll.to_radians());
			assert!((check(format!("rolled by {roll}"), axes, 90.0, 1.0, still(Vec3::NEG_Z * 10.0, 2.0)) - share).abs() < 1e-4);
		}
		for pitch in [-90, -60, -20, 0, 35, 90] {
			for (roll, place) in [0, 25, 90, 130].into_iter().flat_map(|roll| [(0.0, 0.0), (0.3, -0.2), (-0.7, 0.8), (1.6, 0.4)].map(|place| (roll, place))) {
				for (ahead, rotation, squash) in [(0.3, 0.0, 0.0), (1.2, 30.0, 0.5), (4.0, 100.0, -1.5)] {
					for (fov, aspect) in [(100.0f32, 1.0f32), (40.0, 2.25)] {
						let axes = glam::Mat3::from_rotation_x((pitch as f32).to_radians()) * glam::Mat3::from_rotation_z((roll as f32).to_radians());
						let half = (fov.to_radians() * 0.5).tan() * ahead;
						let particle = Particle { rotation, squash, ..still(axes * Vec3::new(place.0 * half * aspect, place.1 * half, -ahead), 1.0) };
						check(format!("pitch {pitch}, roll {roll}, at {place:?}, {ahead} ahead, field of view {fov}"), axes, fov, aspect, particle);
					}
				}
			}
		}
		assert!(most > 0.9 && wrong.is_empty(), "{most}, {wrong:#?}");
		// A square over the view 6 studs ahead shows nothing with a ZOffset of 6 or more, nor within 0.1 of that, where the near plane is; nor
		// 0.05 ahead. Of an upright one seen from 60 degrees above it a ZOffset can leave a part.
		let level = Camera::perspective(Vec3::ZERO, glam::Affine3A::IDENTITY, 90.0, 0.1);
		let covers = |z_offset: f32, camera: &Camera, particle: Particle| coverage(&ParticleEmitter { z_offset, ..facing.clone() }, &[particle], camera, 1.0, 1.0);
		let ahead = |studs: f32| still(Vec3::NEG_Z * studs, 20.0);
		let all = |share: f32| (share - 1.0).abs() < 1e-4;
		assert_eq!([0.0, -3.0, 5.85, 5.95, 6.0, 10.0].map(|z_offset| covers(z_offset, &level, ahead(6.0))).map(all), [true, true, true, false, false, false]);
		assert_eq!([5.95, 6.0, 10.0].map(|z_offset| covers(z_offset, &level, ahead(6.0))), [0.0; 3]);
		assert!(covers(0.0, &level, ahead(0.05)) == 0.0 && all(covers(0.0, &level, ahead(0.15))));
		// (one moved away from the eye shows there too, and the estimate knows)
		let away = ParticleEmitter { z_offset: -3.0, ..facing.clone() };
		let summary = precompute_emitter(&away, &[still(Vec3::NEG_Z * 0.05, 0.04)]).1;
		let bound = covers_at_most(&away, &summary, &level, 1.0, coverage_depth(&away, &level, 0.05, 0.05).unwrap());
		let counted = covers(-3.0, &level, still(Vec3::NEG_Z * 0.05, 0.04));
		assert!((counted - 0.64).abs() < 1e-3 && bound >= counted, "{counted}, at most {bound}");
		// (nor is it below a square that a ZOffset towards the eye leaves a strip of there)
		let (toward, small) = (ParticleEmitter { z_offset: 0.01, ..facing.clone() }, glam::Mat3::from_rotation_x(-45f32.to_radians()));
		let pitched = Camera::perspective(Vec3::ZERO, glam::Affine3A::from_mat3(small), 90.0, 0.1);
		let strip = still(small * Vec3::NEG_Z * 0.01, 0.01);
		let bound = covers_at_most(&toward, &precompute_emitter(&toward, &[strip]).1, &pitched, 1.0, coverage_depth(&toward, &pitched, 0.01, 0.01).unwrap());
		let counted = covers(0.01, &pitched, strip);
		assert!(counted > 0.01 && bound >= counted, "{counted}, at most {bound}");
		// a square with a corner in the eye, seen from its edge, covers nothing whatever its ZOffset
		let down = Camera::perspective(Vec3::ZERO, glam::Affine3A::from_mat3(glam::Mat3::from_cols(Vec3::X, Vec3::NEG_Z, Vec3::Y)), 70.0, 0.1);
		for (z_offset, size) in [0.0, -1.0, 0.5].into_iter().flat_map(|z_offset| [1.0, 17.0, 2000.0].map(|size| (z_offset, size))) {
			assert_eq!(covers(z_offset, &down, still(Vec3::new(size, -size, 0.0), size)), 0.0, "ZOffset {z_offset}, Size {size}");
		}
		// (and one as large as any covers no more than the view)
		for size in [1e4, 1e7, 1e10] {
			let counted = covers(0.0, &down, still(Vec3::new(2.0, -6.0, -5.0), size));
			assert!((0.0..=1.0).contains(&counted), "Size {size}: {counted}");
		}
		let steep = Camera::perspective(Vec3::ZERO, glam::Affine3A::from_mat3(glam::Mat3::from_rotation_x(-60f32.to_radians())), 90.0, 0.1);
		let upright = still(steep.world.transform_vector3(Vec3::NEG_Z * 4.0), 2.0);
		let [whole, part, none] = [0.0, 4.0, 6.0].map(|z_offset| covers(z_offset, &steep, upright));
		assert!(part > 0.1 * whole && part < 0.9 * whole && none == 0.0, "{whole} {part} {none}");
	}

	#[test]
	fn zoffset_clips_overdraw_without_resizing_the_particle() {
		let camera = Camera::perspective(Vec3::ZERO, glam::Affine3A::IDENTITY, 90.0, 0.25);
		let at = |depth: f32, z_offset: f32, orientation: u32| {
			let emitter = ParticleEmitter { z_offset, orientation, bursts: vec![(0.0, 1)], ..emitter() };
			let mut particles = simulate(&emitter);
			particles[0].position = Vec3::NEG_Z * depth;
			particles[0].size = depth.abs() * 0.5;
			particles[0].velocity = Vec3::new(1.0, 0.0, 1.0);
			coverage(&emitter, &particles, &camera, 1.0, 1.0)
		};
		// Half the view across, even when pushed out from inside the near plane.
		for (depth, offset) in [(1.0, 0.0), (1.0, 0.75), (0.125, -0.5)] {
			assert!((at(depth, offset, 0) - 0.25).abs() < 1e-5);
		}
		assert_eq!(at(1.0, 0.875, 0), 0.0);
		assert_eq!(at(0.125, 0.0, 0), 0.0);
		assert_eq!(at(-0.125, -0.5, 0), 0.0);
		assert!(at(1.0, 0.875, 2) > 0.0);
	}

	#[test]
	fn near_plane_rounding_keeps_offset_corners_in_the_budget() {
		let eye = Vec3::new(64.0, 0.0, 64.0);
		let axes = glam::Mat3::from_cols(Vec3::new(0.8, 0.0, -0.6), Vec3::Y, Vec3::new(0.6, 0.0, 0.8));
		let world = glam::Affine3A::from_mat3_translation(axes, eye);
		let camera = Camera::perspective(eye, world, 90.0, 0.1);
		let mut burst = ParticleEmitter { z_offset: 4.900002, bursts: vec![(0.0, 1)], ..emitter() };
		let mut particle = simulate(&burst)[0];
		particle.position = eye - Vec3::new(3.0, 0.0, 4.0);
		particle.size = 7.0;
		let depth = camera.depth(particle.position);
		assert!(depth - burst.z_offset < camera.near);
		assert_eq!(coverage_depth(&burst, &camera, depth, depth), Some(depth));
		assert_eq!(coverage(&burst, &[particle], &camera, 1.0, 1.0), 1.0);
		let view = camera.view_projection(1.0);
		let mut vertices = Vec::new();
		quads_at(&burst, &[particle], &camera, 1.0, 1.0, Some(&view), true, &mut vertices, None);
		assert_eq!(vertices.len(), 6);
		burst.z_offset = 4.95;
		assert_eq!(coverage(&burst, &[particle], &camera, 1.0, 1.0), 0.0);
		burst.z_offset = 0.0;
		assert_eq!(coverage_depth(&burst, &camera, -1.0, depth), Some(camera.near));
	}

	/// A place in clip space as the shader takes it (common.wgsl `clip_position`: each product and its sum rounded once).
	fn as_shaded(view: &Mat4, at: Vec3) -> glam::Vec4 {
		let step = |column: glam::Vec4, by: f32, sum: glam::Vec4| glam::Vec4::from_array(std::array::from_fn(|index| column[index].mul_add(by, sum[index])));
		step(view.z_axis, at.z, step(view.y_axis, at.y, view.x_axis * at.x)) + view.w_axis
	}

	/// It at the depth the emitter's ZOffset gives it there (particle.wgsl `particle_vertex`).
	fn at_offset(clip: glam::Vec4, camera: &Camera, z_offset: f32) -> glam::Vec4 {
		let (moved, share) = (clip.w - z_offset, camera.far_share());
		if z_offset == 0.0 { clip } else { clip.with_z(clip.w * (camera.near / if moved.abs() < 1e-6 { -1e-6 } else { moved } - share) / (1.0 - share)) }
	}

	/// The corners of a FacingCameraWorldUp square as it is drawn: top left, top right, bottom left, bottom right.
	fn upright(particle: &Particle, camera: &Camera) -> [Vec3; 4] {
		let axes = (Vec3::from(camera.world.matrix3.x_axis), Vec3::Y);
		quad_corners(particle.position, axes, particle.size, 1.0, particle.rotation.to_radians().sin_cos(), false).0
	}

	/// The part of the view a triangle in clip space covers, clipped in 64 bits.
	fn clipped_area(triangle: [glam::Vec4; 3]) -> f32 {
		let planes: [fn(glam::DVec4) -> f64; 6] = [|c| c.w - c.z, |c| c.z, |c| c.w + c.x, |c| c.w - c.x, |c| c.w + c.y, |c| c.w - c.y];
		let mut polygon = triangle.map(|corner| corner.as_dvec4()).to_vec();
		for side in planes {
			let edges = polygon.iter().zip(polygon.iter().cycle().skip(1));
			let cut = |(&from, &to): (&glam::DVec4, &glam::DVec4)| {
				let (a, b) = (side(from), side(to));
				[(a >= 0.0).then_some(from), ((a >= 0.0) != (b >= 0.0)).then(|| from + (to - from) * (a / (a - b)))]
			};
			polygon = edges.flat_map(cut).flatten().collect();
		}
		let on_view: Vec<glam::DVec2> = polygon.iter().filter(|corner| corner.w > 0.0).map(|corner| glam::DVec2::new(corner.x, corner.y) / corner.w).collect();
		(on_view.iter().zip(on_view.iter().cycle().skip(1)).map(|(from, to)| from.perp_dot(*to)).sum::<f64>().abs() * 0.125) as f32
	}

	/// A FacingCameraWorldUp square counts for what it shows where a plane it is clipped at lies within rounding of it. The shader rounds a
	/// corner's depth once a product, the processor in separate steps: in each of these the second is on the hidden side for all four corners
	/// and the first is not. Just beyond that it counts nothing.
	#[test]
	fn an_upright_square_within_rounding_of_a_plane_counts_as_shown() {
		let axes = glam::Mat3::from_cols(Vec3::new(0.8, 0.0, -0.6), Vec3::Y, Vec3::new(0.6, 0.0, 0.8));
		let placed = |eye: Vec3, near: f32| Camera::perspective(eye, glam::Affine3A::from_mat3_translation(axes, eye), 30.0, near);
		let made = simulate(&ParticleEmitter { bursts: vec![(0.0, 1)], ..emitter() })[0];
		// (the eye, the near plane, the square's middle and Size, its ZOffset, the depth its corners have to pass, how far the ZOffset has to
		// move for it to be well before that)
		let cases = [
			("at the near plane by a ZOffset", Vec3::new(21.0, 0.0, 86.5), 0.1, Vec3::new(17.999_992, 0.0, 82.5), 2.5, 4.900005, 0.1, 0.01),
			("at the near plane by a ZOffset away from the eye", Vec3::new(58.0, 0.0, 50.75), 10.0, Vec3::new(54.4, 0.0, 45.95), 2.5, -3.999998, 10.0, 0.01),
			("at the near plane without a ZOffset", Vec3::new(38.5, 0.0, 26.0), 0.1, Vec3::new(38.44, 0.0, 25.92), 0.25, 0.0, 0.1, 0.01),
			("at the eye", Vec3::new(62.5, 0.0, 41.5), 0.1, Vec3::new(62.499_992, 0.0, 41.499_992), 0.25, -1.0, 1.0, 1.0),
		];
		for (name, eye, near, center, size, z_offset, plane, away) in cases {
			let camera = placed(eye, near);
			let view = camera.view_projection(1.0);
			for rotation in [0.0, 45.0] {
				let burst = ParticleEmitter { orientation: 1, z_offset, ..emitter() };
				let particle = Particle { position: center, size, rotation, ..made };
				let counted = |emitter: &ParticleEmitter| (coverage(emitter, &[particle], &camera, 1.0, 1.0), world_up_shows(emitter, &[particle], &camera, &view, 1.0, Vec3::ZERO));
				if rotation == 0.0 {
					let corners = upright(&particle, &camera).map(|corner| (as_shaded(&view, corner).w, (view * corner.extend(1.0)).w));
					let shown = |depth: f32| if name == "at the eye" { depth > 0.0 } else { depth - z_offset >= plane };
					assert!(corners.iter().all(|&(fused, separate)| shown(fused) && !shown(separate)), "{name}: {corners:?}");
				}
				let (share, shows) = counted(&burst);
				// (0.996 in the eye by 32-bit rounding; turned by 45 degrees it leaves the view's corners out)
				assert!(shows && share > if rotation == 0.0 { 0.99 } else { 0.8 } && share < 1.001, "{name}, Rotation {rotation}: {share}");
				let summary = precompute_emitter(&burst, &[particle]).1;
				let depth = camera.depth(center);
				let bound = covers_at_most(&burst, &summary, &camera, 1.0, coverage_depth(&burst, &camera, depth, depth).unwrap());
				assert!(bound >= share - 1e-4, "{name}, Rotation {rotation}: {share}, at most {bound}");
				// enough of them to be thinned
				assert!(coverage(&burst, &vec![particle; 6000], &camera, 1.0, 1.0) > MAX_OVERDRAW, "{name}, Rotation {rotation}");
				assert_eq!(counted(&ParticleEmitter { z_offset: z_offset + away, ..burst }), (0.0, false), "{name}, Rotation {rotation}, {away} nearer");
			}
		}
	}

	/// A FacingCameraWorldUp square right before the eye counts for the whole view if a ZOffset away from the eye puts it past the near plane,
	/// as a desktop card draws it from 2^-20 to 2^-149 studs ahead, by Vulkan and by DirectX 12 (Windows' software adapter down to about 2^-24;
	/// recorded_world_up_tests `squares_a_zoffset_leaves_at_the_near_plane_are_thinned` renders one). In the eye and behind it, without a ZOffset and with one towards the eye it counts nothing.
	#[test]
	fn an_upright_square_right_before_the_eye_counts_as_shown() {
		let camera = Camera::perspective(Vec3::ZERO, glam::Affine3A::IDENTITY, 90.0, 0.1);
		let made = simulate(&ParticleEmitter { bursts: vec![(0.0, 1)], ..emitter() })[0];
		let counted = |ahead: f32, size: f32, rotation: f32, z_offset: f32| {
			let (burst, particle) = (ParticleEmitter { orientation: 1, z_offset, ..emitter() }, Particle { position: Vec3::NEG_Z * ahead, size, rotation, ..made });
			let shows = world_up_shows(&burst, &[particle], &camera, &camera.view_projection(1.0), 1.0, Vec3::ZERO);
			let bound = covers_at_most(&burst, &precompute_emitter(&burst, &[particle]).1, &camera, 1.0, coverage_depth(&burst, &camera, ahead, ahead).unwrap());
			(coverage(&burst, &vec![particle; 12_000], &camera, 1.0, 1.0) / 12_000.0, shows, bound)
		};
		let near = 2f32.powi(-21);
		// (the last is small, and its estimate has to be as large)
		for (ahead, size) in [(near, 0.125), (near, 3.0), (near, 1000.0), (near / 4.0, 3.0), (2f32.powi(-40), 3.0), (2f32.powi(-80), 0.125), (f32::from_bits(1), 0.125), (1e-9, 1e-7)] {
			for rotation in [0.0, 20.0, 45.0] {
				let (share, shows, bound) = counted(ahead, size, rotation, -1.0);
				assert!((share - 1.0).abs() < 1e-3 && shows && bound == 1.0, "Size {size}, Rotation {rotation}, {ahead:e} ahead: {share}, at most {bound}");
			}
		}
		for (ahead, z_offset) in [(0.0, -1.0), (-near, -1.0), (-f32::from_bits(1), -1.0), (near, 0.0), (near, 1.0)] {
			let (share, shows, _) = counted(ahead, 0.125, 0.0, z_offset);
			assert!(share == 0.0 && !shows, "{ahead:e} ahead, ZOffset {z_offset}: {share}");
		}
	}

	/// A FacingCameraWorldUp square counts for its two triangles as the shader places them, within a hundredth and 1/5000 of the view: 2,500
	/// random ones for each kind of view, up to 50,000 studs out, within rounding of the near plane, of the eye and of where a ZOffset ends at
	/// the eye. Placed in separate steps, many would count for something else. And 20,000 from 2^-40 to 2^-10 studs before an eye at the world's
	/// middle, where a place isn't rounded.
	#[test]
	fn upright_squares_count_for_what_the_shader_shows() {
		let made = simulate(&ParticleEmitter { bursts: vec![(0.0, 1)], ..emitter() })[0];
		let (mut wrong, mut vertices) = (Vec::new(), Vec::<ParticleVertex>::new());
		// what it shows and, placed in separate steps, would show: None for one that is not drawn or shows nothing either way
		let mut compare = |name: &str, camera: &Camera, particle: Particle, z_offset: f32| {
			let view = camera.view_projection(1.0);
			let emitter = ParticleEmitter { orientation: 1, z_offset, ..emitter() };
			vertices.clear();
			quads_at(&emitter, &[particle], camera, 1.0, 1.0, Some(&view), true, &mut vertices, None);
			let landed = |place: &dyn Fn(Vec3) -> glam::Vec4| {
				let [top_left, top_right, bottom_left, bottom_right] = upright(&particle, camera).map(|corner| at_offset(place(corner), camera, z_offset));
				clipped_area([top_left, bottom_left, bottom_right]) + clipped_area([top_left, bottom_right, top_right])
			};
			let (shown, apart) = (landed(&|corner| as_shaded(&view, corner)), landed(&|corner| view * corner.extend(1.0)));
			let counted = coverage(&emitter, &[particle], camera, 1.0, 1.0);
			if vertices.is_empty() || shown.max(counted) <= 1e-6 {
				return None;
			}
			if (counted - shown).abs() > shown * 0.01 + 2e-4 || (counted <= 1e-6 && shown > 1e-5) {
				wrong.push(format!("{name}: counts {counted}, shows {shown}: {camera:?}, {particle:?}, ZOffset {z_offset}"));
			}
			Some((shown, apart))
		};
		let from = |axes: glam::Mat3, eye: Vec3| glam::Affine3A::from_mat3_translation(axes, eye);
		// a square whose lower edge alone is past an orthographic view's near plane, and one 0.15 studs ahead of an eye 50,000 studs out both ways
		let down = glam::Mat3::from_rotation_y(0.6435) * glam::Mat3::from_rotation_x(-std::f32::consts::FRAC_PI_4);
		let edge = Particle { position: Vec3::new(9.893934, 9.611092, 9.858579), size: 5.0, rotation: 0.0, ..made };
		let (shown, _) = compare("an edge past the near plane", &Camera::orthographic(from(down, Vec3::new(10.0, 5.0, 10.0)), 2.0), edge, 0.0).unwrap();
		assert!(shown > 0.1 && shown < 0.2, "{shown}");
		let (aside, out) = (glam::Mat3::from_cols(Vec3::new(0.8, 0.0, -0.6), Vec3::Y, Vec3::new(0.6, 0.0, 0.8)), Vec3::new(50_000.0, 0.0, 50_000.0));
		let near_one = Particle { position: out - aside.z_axis * 0.15, size: 0.2, rotation: 0.0, ..made };
		let (shown, _) = compare("far out", &Camera::perspective(out, from(aside, out), 70.0, 0.1), near_one, 0.0).unwrap();
		assert!(shown > 0.999, "{shown}");
		let mut rng = Rng::new(3, 5);
		for reach in [300.0, 3000.0, 10_000.0, 50_000.0] {
			// (the last is an orthographic view 5 studs high)
			for near in [Some(0.01), Some(0.1), Some(10.0), None] {
				let name = format!("{reach} studs out, near plane {near:?}");
				let (mut compared, mut apart) = (0, 0);
				for index in 0..2500 {
					let mut within = |from: f32, to: f32| from + (to - from) * rng.unit();
					let (turned, pitch, roll) = (within(-3.0, 3.0), if index % 3 == 0 { 0.0 } else { within(-1.5, 1.5) }, if index % 5 == 0 { within(-1.0, 1.0) } else { 0.0 });
					let axes = glam::Mat3::from_rotation_y(turned) * glam::Mat3::from_rotation_x(pitch) * glam::Mat3::from_rotation_z(roll);
					let stand = Vec3::new(within(-reach, reach), within(-reach, reach) * 0.2, within(-reach, reach));
					let camera = near.map_or_else(|| Camera::orthographic(from(axes, stand), 5.0), |near| Camera::perspective(stand, from(axes, stand), 60.0, near));
					let (near, rounding) = (near.unwrap_or(0.1), reach * 4e-7);
					// at the near plane by a ZOffset, at the eye by one, in the eye with one away from it, at the near plane without one
					let (ahead, z_offset) = match index % 4 {
						0 | 1 => {
							let ahead = within(0.2, 20.0);
							(ahead, ahead - if index % 4 == 0 { near } else { 0.0 } + within(-rounding, rounding))
						}
						2 => (within(0.0, rounding), -near - 1.0),
						_ => (near + within(-0.5, 0.5) * near.min(1.0), 0.0),
					};
					let particle = Particle { position: stand - axes.z_axis * ahead, size: ahead.max(0.1) * within(0.3, 2.0), rotation: if index % 8 < 4 { 0.0 } else { within(0.0, 360.0) }, ..made };
					if let Some((shown, separate)) = compare(&name, &camera, particle, z_offset) {
						compared += 1;
						apart += usize::from((shown - separate).abs() > shown * 0.01 + 2e-4);
					}
				}
				assert!(compared > 1000 && (near.is_none() || apart > 25), "{name}: {compared} compared, {apart} of them other in separate steps");
			}
		}
		let mut compared = 0;
		for index in 0..20_000 {
			let mut within = |from: f32, to: f32| from + (to - from) * rng.unit();
			let (ahead, near) = (2f32.powf(within(-40.0, -10.0)), [0.05, 0.1, 1.0, 10.0][index % 4]);
			let axes = glam::Mat3::from_rotation_x([0.0, within(-1.5, 1.5), 2f32.powf(within(-24.0, -2.0))][index / 4 % 3]);
			let size = [within(0.05, 3.0), 2f32.powf(within(-20.0, 0.0)), ahead * within(0.2, 20.0)][index / 12 % 3];
			let z_offset = [-within(0.0, 1.2) * near - 0.01, -2f32.powf(within(-24.0, 2.0)), 2f32.powf(within(-24.0, 0.0))][index / 36 % 3];
			let particle = Particle { position: axes * Vec3::NEG_Z * ahead, size, rotation: if index % 2 == 0 { 0.0 } else { within(0.0, 360.0) }, ..made };
			compared += usize::from(compare("right before the eye", &Camera::perspective(Vec3::ZERO, from(axes, Vec3::ZERO), 60.0, near), particle, z_offset).is_some());
		}
		assert!(compared > 2000, "{compared} compared right before the eye");
		assert!(wrong.is_empty(), "{} squares count for something else than they show: {:#?}", wrong.len(), &wrong[..wrong.len().min(8)]);
	}

	/// A square near the eye and the near plane that shows more than a millionth of the view takes its room among the view's 16,000 particles and
	/// isn't passed over when the view's coverage is counted: 240,000 random ones, of the three orientations that let a square tilt, with a
	/// ZOffset either way or none. Each has room before an emitter of 16,000, which it then leaves out. Among those that show, at least 50 for
	/// each orientation have no corner past the near plane at the depth their ZOffset gives them, some by a ZOffset that leaves corners behind
	/// the eye, some behind it already with none left there. (The velocity orientations' squares are small enough for their emitter's box to hold.)
	#[test]
	fn a_square_that_shows_near_the_eye_takes_its_room() {
		let made = simulate(&ParticleEmitter { bursts: vec![(0.0, 1)], ..emitter() })[0];
		let large = ParticleEmitter { bursts: vec![(0.0, MOST_OUT as u32)], ..emitter() };
		let summary = |emitter: &ParticleEmitter, particles: &[Particle]| precompute_emitter(emitter, particles).1;
		let mut emitters = [emitter(), large];
		let last = summary(&emitters[1], &simulate(&emitters[1]));
		let mut prepared = PreparedParticles { particles: vec![Vec::new(); 2], pre: Vec::new(), groups: Vec::new(), summaries: vec![last; 2], drawn_count: 0 };
		let (mut missed, mut strips, mut vertices) = (Vec::new(), [[0; 2]; 4], Vec::<ParticleVertex>::new());
		let mut rng = Rng::new(15, 185);
		for index in 0..240_000 {
			let mut within = |from: f32, to: f32| from + (to - from) * rng.unit();
			let (orientation, near) = (1 + index % 3, [0.05, 0.1, 1.0, 10.0][index as usize / 3 % 4]);
			let axes = glam::Mat3::from_rotation_y(within(-3.0, 3.0)) * glam::Mat3::from_rotation_x(within(-1.5, 1.5)) * glam::Mat3::from_rotation_z(if index % 5 == 0 { within(-1.0, 1.0) } else { 0.0 });
			let eye = Vec3::new(within(-100.0, 100.0), within(-20.0, 20.0), within(-100.0, 100.0));
			let camera = Camera::perspective(eye, glam::Affine3A::from_mat3_translation(axes, eye), 70.0, near);
			let size = within(0.05, if orientation == 1 { 3.0 } else { 0.7 });
			let ahead = within(0.0, 1.0) * [0.3, 1.0, near * 1.5][index as usize / 12 % 3];
			let z_offset = if index % 7 == 0 { 0.0 } else { within(-1.0, 1.0) * (1.2 * near + 2.0 * size) };
			let position = eye + axes * Vec3::new(within(-0.5, 0.5) * size, within(-0.5, 0.5) * size, -ahead);
			let velocity = Vec3::new(within(-1.0, 1.0), within(-1.0, 1.0), within(-1.0, 1.0));
			let particle = Particle { position, size, velocity, rotation: if index % 2 == 0 { 0.0 } else { within(0.0, 360.0) }, ..made };
			(emitters[0].orientation, emitters[0].z_offset, emitters[0].cframe.translation) = (orientation, z_offset, position.into());
			emitters[0].size_keys = vec![(0.0, size, 0.0), (1.0, size, 0.0)];
			vertices.clear();
			quads_at(&emitters[0], &[particle], &camera, 1.0, 1.0, None, false, &mut vertices, None);
			let view = camera.view_projection(1.0);
			let corners: Vec<_> = vertices.iter().map(|vertex| at_offset(as_shaded(&view, vertex.position.into()), &camera, z_offset)).collect();
			let shown: f32 = corners.chunks_exact(3).map(|corners| clipped_area([corners[0], corners[1], corners[2]])).sum();
			if shown <= 1e-6 {
				continue;
			}
			if corners.iter().all(|corner| corner.w - z_offset < near) {
				strips[orientation as usize][usize::from(corners.iter().all(|corner| corner.w > z_offset))] += 1;
			}
			emitters[1].cframe.translation = (eye - axes.z_axis * 60.0).into();
			prepared.summaries[0] = summary(&emitters[0], &[particle]);
			prepared.particles[0] = vec![particle];
			let (left_out, unseen) = crowded_out(&emitters, &prepared, &camera, 1.0, 1.0);
			if left_out != [false, true] || !unseen.is_empty() {
				missed.push(format!("shows {shown}, near plane at {near}, {ahead} ahead, Orientation {orientation}, Size {size}, ZOffset {z_offset}"));
			}
		}
		assert!(strips[1..].iter().flatten().all(|&strips| strips >= 50), "{strips:?}");
		assert!(missed.is_empty(), "{} squares that show take no room: {:#?}", missed.len(), &missed[..missed.len().min(8)]);
	}

	#[test]
	fn offset_bursts_on_opposite_sides_of_the_near_plane() {
		let camera = Camera::perspective(Vec3::ZERO, glam::Affine3A::IDENTITY, 90.0, 0.1);
		let count = 2 * MAX_OVERDRAW as usize;
		let mut burst = ParticleEmitter { bursts: vec![(0.0, 1)], ..emitter() };
		let mut particle = simulate(&burst)[0];
		let mut covered = |depth: f32, offset: f32| {
			burst.z_offset = offset;
			particle.position = Vec3::NEG_Z * depth;
			particle.size = 2.0;
			coverage(&burst, &vec![particle; count], &camera, 1.0, 1.0)
		};
		assert_eq!(covered(1.0, 0.95), 0.0);
		assert_eq!(covered(0.05, -1.0), count as f32);
		// The fast path must not skip the full sum when even the farthest centre is inside the near plane.
		assert_eq!(coverage_depth(&burst, &camera, 0.025, 0.05), Some(0.025));
		assert_eq!(coverage_depth(&burst, &camera, -0.05, 0.05), Some(0.0));
	}

	#[test]
	fn clipped_offset_burst_neither_writes_vertices_nor_thins_a_visible_particle() {
		let camera = Camera::perspective(Vec3::ZERO, glam::Affine3A::IDENTITY, 90.0, 0.1);
		let view = camera.view_projection(1.0);
		let burst = ParticleEmitter { z_offset: 0.95, bursts: vec![(0.0, 1)], ..emitter() };
		let mut particle = simulate(&burst)[0];
		particle.position = Vec3::NEG_Z;
		particle.size = 2.0;
		let hidden = vec![particle; 65_536];
		let mut vertices = Vec::new();
		let covered = coverage(&burst, &hidden, &camera, 1.0, 1.0);
		assert_eq!(covered, 0.0);
		quads_at(&burst, &hidden, &camera, 1.0, 1.0, Some(&view), true, &mut vertices, None);
		assert_eq!(vertices.capacity(), 0);

		// The fast builder uses precomputed rotation and stretch and the same depth check.
		let (pre, _, _) = precompute_emitter(&burst, &[particle]);
		let (corners, _) = quad_corners(particle.position, (Vec3::X, Vec3::Y), particle.size, pre[0].stretch, (pre[0].sin_r, pre[0].cos_r), false);
		assert!(depth_clipped(&camera, &burst, Some(&view), &corners));
		for orientation in 1..=3 {
			let tilted = ParticleEmitter { orientation, z_offset: burst.z_offset, ..emitter() };
			assert!(!depth_clipped(&camera, &tilted, Some(&view), &corners));
		}
		// Moving the same cloud back in front of the plane must restore coverage.
		assert_eq!(coverage_at(&burst, &[particle], &camera, 1.0, 1.0, Vec3::NEG_Z * 0.25), 1.0);
		let visible = emitter();
		particle.opacity = 0.001;
		let total = covered + coverage(&visible, &[particle], &camera, 1.0, 1.0);
		assert_eq!(total, 1.0);
		quads_at(&visible, &[particle], &camera, 1.0, 1.0, Some(&view), true, &mut vertices, None);
		assert_eq!(vertices.len(), 6);
		assert_eq!(vertices[0].color[3], particle.opacity);
		// The cost estimator still receives the unshifted triangles.
		quads(&burst, &[particle], &camera, 1.0, Some(&view), &mut vertices);
		assert_eq!(vertices.len(), 12);
	}

	#[test]
	fn opposite_clip_planes_do_not_reject_a_quad() {
		let camera = Camera::perspective(Vec3::ZERO, glam::Affine3A::IDENTITY, 90.0, 0.1);
		let view = camera.view_projection(1.0);
		let edge = |x, w: f32| Vec3::new(x, 0.25, -w);
		let left = edge(-0.25, 0.96);
		let right = edge(0.25, 1.04);
		let corners = [left, right, left - Vec3::Y * 0.5, right - Vec3::Y * 0.5];
		// Two z < 0 and two z > w. The middle of each horizontal edge passes both planes.
		assert!(!offset_clipped(&view, 1.0, &corners));
		assert!(offset_clipped(&view, 1.1, &corners));
		assert!(offset_clipped(&view, 0.95, &corners));
		assert!(!offset_clipped(&view, 0.94, &corners));
		assert!(offset_clipped(&view, 1.0, &[Vec3::NEG_Z; 4]));
		assert!(!offset_clipped(&view, 0.95, &[Vec3::ZERO; 4]));
		assert!(!offset_clipped(&Mat4::IDENTITY, 0.95, &corners));
	}

	#[test]
	fn an_emitter_keeps_its_rate_times_its_mean_lifetime_alive() {
		let kept = |enabled, rate, lifetime| kept_alive(&ParticleEmitter { enabled, rate, lifetime, ..emitter() });
		assert_eq!([kept(true, 400.0, (5.0, 5.0)), kept(true, 10.0, (1.0, 3.0)), kept(true, 0.0, (5.0, 5.0)), kept(false, 400.0, (5.0, 5.0))], [2000.0, 20.0, 0.0, 0.0]);
	}

	#[test]
	fn coverage_counts_what_is_on_screen() {
		let camera = super::super::camera::CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0, 0.0, 0.0], fov: 20.0 }.place(None, 100, 100);
		let at = |x: f32, z: f32, size: f32| {
			let emitter = ParticleEmitter { cframe: glam::Affine3A::from_translation(Vec3::new(x, 0.0, z)), size_keys: vec![(0.0, size, 0.0), (1.0, size, 0.0)], bursts: vec![(0.0, 10)], ..emitter() };
			coverage(&emitter, &simulate(&emitter), &camera, 1.0, 1.0)
		};
		// in the middle of the view, 40 studs off: 10 quads a quarter of its height across
		let tan = 10f32.to_radians().tan();
		let quarter = 40.0 * tan * 0.25;
		assert!((at(0.0, 0.0, quarter) - 10.0 / 16.0).abs() < 1e-4, "{}", at(0.0, 0.0, quarter));
		// as big beside the view, half on it, and wholly off it
		let edge = 40.0 * tan;
		assert!((at(edge, 0.0, quarter) - 10.0 / 32.0).abs() < 1e-4, "{}", at(edge, 0.0, quarter));
		assert_eq!(at(edge + 2.0 * quarter, 0.0, quarter), 0.0);
		// a huge one beside the eye, and one behind it, show nothing
		assert_eq!(at(60.0, -38.0, 20.0), 0.0);
		assert_eq!(at(0.0, -50.0, 20.0), 0.0);
		// one round the eye fills the view
		assert!((at(0.0, -39.0, 20.0) - 10.0).abs() < 1e-4, "{}", at(0.0, -39.0, 20.0));
	}

	#[test]
	fn thinning_fades_a_margin_and_keeps_the_share() {
		let draws: Vec<f32> = (0..100_000).map(|index| (index as f32 + 0.5) / 100_000.0).collect();
		for share in [0.0, 0.01, 0.1, 0.3, 0.5, 0.8, 0.9, 0.93, 0.97, 0.999, 1.0] {
			let drawn = draws.iter().map(|&draw| thinned(share, draw)).sum::<f32>() / draws.len() as f32;
			let quads = draws.iter().filter(|&&draw| thinned(share, draw) > 0.0).count() as f32 / draws.len() as f32;
			assert!((drawn - share).abs() < 1e-3, "{share}: {drawn}");
			assert!(quads <= share * (1.0 + THIN_MARGIN * 0.5) + 1e-3, "{share}: {quads} of the quads");
		}
		// a particle draws more as the share grows, never less
		for &draw in draws.iter().step_by(997) {
			let mut last = 0.0;
			for step in 0..=200 {
				let now = thinned(step as f32 / 200.0, draw);
				assert!(now >= last - 1e-6, "{draw}");
				last = now;
			}
			assert_eq!(last, 1.0);
		}
	}

	#[test]
	fn thinning_keeps_the_same_particles_as_others_die() {
		// the oldest gone (as from one frame to the next) and the cap's share a little different: the
		// particles still drawn are the ones drawn before, but for the few at the share's margin
		let emitter = ParticleEmitter { size_keys: vec![(0.0, 50.0, 0.0), (1.0, 50.0, 0.0)], bursts: vec![(0.0, 2000)], ..emitter() };
		let camera = super::super::camera::CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0, 0.0, 0.0], fov: 20.0 }.place(None, 100, 100);
		let particles = simulate(&emitter);
		let drawn = |list: &[Particle], keep: f32| -> std::collections::HashSet<u64> {
			list.iter()
				.filter(|particle| {
					let mut vertices = Vec::new();
					quads(&emitter, std::slice::from_ref(*particle), &camera, keep, None, &mut vertices);
					!vertices.is_empty()
				})
				.map(|particle| particle.stream)
				.collect()
		};
		let before = drawn(&particles, 0.30);
		let after = drawn(&particles[200..], 0.31);
		let survivors: std::collections::HashSet<u64> = before.iter().filter(|stream| particles[200..].iter().any(|particle| particle.stream == **stream)).copied().collect();
		let lost = survivors.difference(&after).count();
		let gained = after.difference(&survivors).count();
		assert_eq!(lost, 0, "particles that stopped drawing");
		assert!(gained < 40, "{gained} particles started drawing for a 0.01 change of the share");
	}

	/// Sparkles' white cores draw on their stars' particles: the same births, places and turns, the
	/// stars in SparkleColor (times their own colours over life) and the cores white.
	#[test]
	fn sparkles_cores_share_their_stars_particles() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let mut model = ModelBuilder::new("Cores");
		let part = model.part(&PartSpec { name: "Holder".into(), size: Vec3::splat(0.2), ..Default::default() });
		model.child(part, rbx_dom_weak::InstanceBuilder::new("Sparkles").with_property("SparkleColor", rbx_dom_weak::types::Color3::new(1.0, 0.0, 0.0)));
		let scene = crate::scene::extract::extract(&model.into_document());
		let find = |name: &str| scene.particles.iter().find(|emitter| emitter.path.ends_with(name)).expect(name);
		let (stars, cores) = (find("#stars"), find("#cores"));
		assert_eq!(stars.seed, cores.seed);
		assert!(stars.color.iter().all(|(_, color)| color.x > 0.0 && color.y == 0.0 && color.z == 0.0) && cores.color[0].1 == Vec3::ONE);
		let (a, b) = (simulate(stars), simulate(cores));
		assert!(!a.is_empty() && a.len() == b.len());
		for (star, core) in a.iter().zip(&b) {
			assert!(star.position.distance(core.position) < 1e-5 && star.rotation == core.rotation && (core.size - crate::scene::legacy::SPARKLES_CORE * star.size).abs() < 1e-5);
		}
	}

	/// How Sparkles' stars fly, against the single stars over 0.45 s old of recordings live3-1 and live4-1 of 2026-12-24
	/// (studio-automation, Studio 0.751), seen from the side: their places over their ages.
	#[test]
	fn sparkles_stars_fly_as_recorded() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let mut model = ModelBuilder::new("Sparkling");
		for index in 0..40 {
			let part = model.part(&PartSpec { name: format!("Holder{index}"), size: Vec3::splat(0.05), ..Default::default() });
			model.child(part, rbx_dom_weak::InstanceBuilder::new("Sparkles"));
		}
		let scene = crate::scene::extract::extract(&model.into_document());
		let mut places = Vec::new();
		for stars in scene.particles.iter().filter(|emitter| emitter.path.ends_with("#stars")) {
			assert_eq!(stars.rate, 30.0);
			// (a star's size gives its age: it grows evenly)
			let ages = |size: f32| (size - 0.462) / (1.204 - 0.462) * 1.333;
			places.extend(simulate(stars).iter().map(|star| (star.position, ages(star.size))).filter(|(_, age)| *age > 0.45).map(|(place, age)| place / age));
		}
		let count = places.len() as f32;
		let mean = |of: &dyn Fn(&Vec3) -> f32| places.iter().map(of).sum::<f32>() / count;
		let (up, sideways) = (mean(&|place| place.y), mean(&|place| place.x * place.x).sqrt());
		let about = mean(&|place| (place.y - up) * (place.y - up)).sqrt();
		assert!(
			count > 500.0 && (up - 2.17).abs() < 0.3 && (about - 1.73).abs() < 0.2 && (sideways - 3.22).abs() < 0.2,
			"{count} stars: up {up} +- {about}, sideways {sideways} studs a second"
		);
	}

	/// How far from its Fire a flame is, by Size and Heat, against single flames of recording live-1 of 2026-12-24
	/// (studio-automation, Studio 0.751; the mean of 10 or 15 Fires, to 0.01 to 0.05 studs). Size's share of the
	/// speed points up whatever the Heat's.
	#[test]
	fn flames_rise_by_size_and_heat_as_recorded() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		// (Size, Heat, the flames' mean age in seconds, studs over the Fire)
		let recorded = [
			(2.0f32, -9.0f32, 0.663f32, -1.081f32),
			(5.0, -9.0, 0.663, -0.916),
			(10.0, -9.0, 0.805, -0.687),
			(2.0, 0.0, 0.668, 0.022),
			(5.0, 0.0, 0.681, 0.169),
			(10.0, 0.0, 0.699, 0.657),
			(2.0, 9.0, 0.685, 1.158),
			(5.0, 9.0, 0.752, 1.512),
			(10.0, 9.0, 0.763, 2.002),
			(2.0, 25.0, 0.658, 3.026),
			(5.0, 25.0, 0.689, 3.446),
			(10.0, 25.0, 0.679, 3.805),
		];
		for (size, heat, age, height) in recorded {
			let mut model = ModelBuilder::new("Torch");
			let part = model.part(&PartSpec { name: "Holder".into(), size: Vec3::splat(0.2), ..Default::default() });
			model.child(part, rbx_dom_weak::InstanceBuilder::new("Fire").with_property("Size", size).with_property("Heat", heat));
			let scene = crate::scene::extract::extract(&model.into_document());
			let flame = scene.particles.iter().find(|emitter| emitter.path.ends_with("#flame")).unwrap();
			let risen = flame.speed.0 * age + flame.acceleration.y * age * age / 2.0;
			assert!((risen - height).abs() < 0.12, "Size {size}, Heat {heat}: {risen} studs up after {age} s, {height} recorded");
		}
	}

	/// A legacy Fire's flames and sparks, as a Roblox client draws them (scene::legacy): a flame's size follows
	/// its age whatever its life (0.645 Size across at birth less 0.46 Size a second), its sparks leave
	/// slower and rise faster against a drag; the flame blends in the √ space, the sparks add, their texel's
	/// colour mixed halfway towards white.
	#[test]
	fn fire_flames_shrink_by_their_age_and_sparks_glow_from_black_texels() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let mut model = ModelBuilder::new("Torch");
		let part = model.part(&PartSpec { name: "Holder".into(), size: Vec3::splat(0.2), ..Default::default() });
		model.child(part, rbx_dom_weak::InstanceBuilder::new("Fire").with_property("Size", 10.0f32).with_property("Heat", 25.0f32));
		let scene = crate::scene::extract::extract(&model.into_document());
		let find = |name: &str| scene.particles.iter().find(|emitter| emitter.path.ends_with(name)).expect(name);
		let (flame, sparks) = (find("#flame"), find("#sparks"));
		assert!(!flame.linear && !sparks.linear && flame.white_share == 0.0 && (sparks.white_share - 0.49).abs() < 1e-6);
		assert!((flame.light_emission - 0.606).abs() < 1e-6 && sparks.light_emission == 1.0);
		let particles = simulate(flame);
		assert!(particles.len() > 40);
		for particle in &particles {
			let across = 2.0 * particle.size;
			let expected = (10.0 * (0.645 - 0.46 * particle.age)).max(0.0);
			assert!((across - expected).abs() < 0.03, "a flame {:.3} s old is {across} across, {expected} measured", particle.age);
		}
		// lives of 0.95-1.5 s, so particles of one age differ in their share of life but not in size
		let (speed, rise) = (flame.speed.0, flame.acceleration.length());
		assert!((speed - (0.0894 * 25.0 + 0.0069 * 100.0)).abs() < 1e-3 && (rise - (0.28 * 25.0 + 0.008 * 100.0)).abs() < 1e-3, "{speed} {rise}");
		assert!((sparks.speed.0 - 0.8 * speed).abs() < 1e-3 && (sparks.acceleration.length() - 1.24 * rise).abs() < 1e-3);
	}

	/// A legacy effect's system draws its particles back to front from the camera (a client's steady Fire
	/// with ring-coded textures shows each flame's rings at its own height), a ParticleEmitter's oldest first.
	#[test]
	fn legacy_systems_draw_back_to_front() {
		let camera = super::super::camera::CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0, 0.0, 0.0], fov: 40.0 }.place(None, 640, 480);
		// three particles: the oldest nearest the camera, the newest farthest
		let particle = |z: f32, age: f32| Particle { position: Vec3::new(0.0, 0.0, z), velocity: Vec3::ZERO, age, lifetime: 1.0, size: 0.5, squash: 0.0, rotation: 0.0, color: Vec3::ONE, opacity: 1.0, frames: (0, 0, 0.0), rate: false, stream: 0 };
		let particles = [particle(-2.0, 3.0), particle(0.0, 2.0), particle(2.0, 1.0)];
		let depths = |emitter: &ParticleEmitter| {
			let mut vertices = Vec::new();
			quads(emitter, &particles, &camera, 1.0, None, &mut vertices);
			vertices.chunks(6).map(|quad| quad[0].position[2]).collect::<Vec<f32>>()
		};
		assert_eq!(depths(&emitter()), vec![-2.0, 0.0, 2.0], "a ParticleEmitter's oldest first");
		let legacy = ParticleEmitter { mount: Some(rbx_dom_weak::types::Ref::none()), ..emitter() };
		assert_eq!(depths(&legacy), vec![2.0, 0.0, -2.0], "a legacy system's farthest first");
	}

	/// Smoke's puffs leave within a stud of the emitter, spread about its up axis, and slow a little: the first puffs of 40 Smokes at RiseVelocity
	/// 10, which leave a seventh of a second after they are switched on, stood 7.0 studs up 1 s after that and 21.7 after 3 s in the mean, 2.0 and
	/// 6.2 studs to the sides (standard deviation, to about a tenth for 40 puffs; simulator recordings, Roblox Studio 0.751).
	#[test]
	fn smoke_puffs_spread_as_they_rise() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let mut model = ModelBuilder::new("Chimney");
		let part = model.part(&PartSpec { name: "Holder".into(), size: Vec3::splat(0.2), ..Default::default() });
		model.child(part, rbx_dom_weak::InstanceBuilder::new("Smoke").with_property("RiseVelocity", 10.0f32));
		let scene = crate::scene::extract::extract(&model.into_document());
		let emitter = scene.particles.iter().find(|emitter| emitter.path.ends_with("#puffs")).expect("puffs");
		let origin = Vec3::from(emitter.cframe.translation);
		let puffs = |age: f32| -> Vec<Vec3> { simulate(&ParticleEmitter { enabled: false, bursts: vec![(age, 1000)], ..emitter.clone() }).iter().map(|puff| puff.position - origin).collect() };
		for (age, up, aside) in [(1.0f32, 7.02f32, 2.03f32), (3.0, 21.73, 6.19)] {
			let offsets = puffs(age - 1.0 / 7.0);
			let rise = offsets.iter().map(|offset| offset.y).sum::<f32>() / offsets.len() as f32;
			let sides = (offsets.iter().map(|offset| offset.x * offset.x).sum::<f32>() / offsets.len() as f32).sqrt();
			assert!((rise - up).abs() < 0.05 * up && (sides - aside).abs() < 0.2 * aside, "after {age} s: {rise} studs up and {sides} aside, recorded {up} and {aside}");
		}
		let born = puffs(0.0);
		assert!(born.iter().all(|offset| offset.abs().max_element() <= 1.001) && born.iter().any(|offset| offset.x > 0.9), "they start within a stud of the emitter");
	}

	/// A VelocityParallel quad lies across its motion and the camera's view axis, not turned to face the ray to it:
	/// a square 8 studs off the screen's middle moving 10 degrees off the view axis lies in the vertical plane of
	/// its motion, which the eye nearly shares (a client draws it 3 px wide); one moving along the view axis lies
	/// across the camera's right (fixtures/particle-probes.luau "vp").
	#[test]
	fn velocity_parallel_quads_lie_across_the_view_axis() {
		let camera = super::super::camera::CameraSpec::LookAt { eye: [0.0, 4.0, -12.9], target: [0.0, 4.0, 0.0], fov: 50.0 }.place(None, 1644, 1116);
		let view_axis = Vec3::from(camera.world.matrix3.z_axis);
		// the quad's edges along its image's u and v
		let edges = |at: Vec3, direction: Vec3| -> (Vec3, Vec3) {
			let up = direction.normalize();
			let right = up.cross(if up.y.abs() < 0.9 { Vec3::Y } else { Vec3::X }).normalize();
			let frame = glam::Affine3A::from_mat3_translation(glam::Mat3::from_cols(right, up, right.cross(up)), at);
			let emitter = ParticleEmitter { cframe: frame, orientation: 2, speed: (1.0, 1.0), bursts: vec![(0.0, 1)], ..emitter() };
			let mut vertices = Vec::new();
			quads(&emitter, &simulate(&emitter), &camera, 1.0, None, &mut vertices);
			assert_eq!(vertices.len(), 6);
			let corner = |index: usize| Vec3::from(vertices[index].position);
			// top left, bottom left, bottom right, top left, bottom right, top right
			(corner(5) - corner(0), corner(0) - corner(1))
		};
		let angle = 10f32.to_radians();
		let motion = Vec3::new(angle.sin(), 0.0, -angle.cos());
		let (u, v) = edges(Vec3::new(-2.2, 8.5, 0.0), motion);
		assert!(u.normalize().dot(motion) > 0.9999, "u along the motion: {u}");
		assert!(v.normalize().dot(view_axis).abs() < 1e-5 && v.normalize().dot(motion).abs() < 1e-5, "v across the motion and the view axis: {v}");
		let (u, v) = edges(Vec3::new(-6.6, 8.5, 0.0), -view_axis);
		assert!(u.normalize().dot(-view_axis) > 0.9999, "u along the motion: {u}");
		assert!(v.normalize().dot(Vec3::from(camera.world.matrix3.x_axis)).abs() > 0.9999, "v along the camera's right: {v}");
	}

	/// A particle lives 20 s at most whatever its Lifetime: one of Lifetime 1000 is half through a Transparency of 0
	/// -> 1 at 10 s, gone at 20.2 s while 19.8 s still draws, and its cross-faded 4 x 4 sheet shows frame 0.75 at 1 s
	/// (fixtures/particle-probes.luau "life20" in a client).
	#[test]
	fn particles_live_twenty_seconds_at_most() {
		let long = ParticleEmitter { lifetime: (1000.0, 1000.0), transparency: vec![(0.0, 0.0, 0.0), (1.0, 1.0, 0.0)], bursts: vec![(10.0, 1), (19.8, 1), (20.2, 1)], ..emitter() };
		let particles = simulate(&long);
		assert_eq!(particles.iter().map(|particle| particle.age).collect::<Vec<_>>(), vec![19.8, 10.0]);
		assert!((particles[1].opacity - 0.5).abs() < 0.01, "half faded at 10 s: {}", particles[1].opacity);
		let sheet = ParticleEmitter { lifetime: (1000.0, 1000.0), flipbook_layout: 2, flipbook_mode: 1, flipbook_blend_frames: true, bursts: vec![(1.0, 1)], ..emitter() };
		let (frame, next, blend) = simulate(&sheet)[0].frames;
		assert_eq!((frame, next), (0, 1));
		assert!((blend - 0.75).abs() < 1e-4, "15 · 1 / 20: {blend}");
		// a steady emitter of that Lifetime holds 20 s of its Rate
		let steady = ParticleEmitter { lifetime: (1000.0, 1000.0), rate: 2.0, ..emitter() };
		let count = simulate(&steady).len();
		assert!((39..=41).contains(&count), "{count}");
	}

	#[test]
	fn parking_a_moving_part_keeps_earlier_particle_sites() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use crate::scene::load::Document;
		use crate::scene::playback::{Action, Changes, Emit, LiveState, Motion, MotionKey, Playback, Resolved};
		use glam::Affine3A;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, NumberRange};

		let dt = 1.0 / 64.0;
		let far = 134_217_728.0;
		let pose = |y: f32| Affine3A::from_translation(Vec3::Y * y);
		let key = |at, y| MotionKey { at, cframe: vec![0.0, y, 0.0], ..Default::default() };
		for depth in 0..=2 {
			let mut model = ModelBuilder::new("Fx");
			let mut parent = model.part(&PartSpec { name: "Arm".into(), cframe: pose(1.0), size: Vec3::splat(8.0), ..Default::default() });
			let mut target = String::from("Fx.Arm");
			for (name, y) in [("Tip", 2.0), ("End", 4.0)].into_iter().take(depth) {
				parent = model.child(parent, InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", cframe(pose(y))));
				target.push('.');
				target.push_str(name);
			}
			target.push_str(".Dust");
			model.child(parent, InstanceBuilder::new("ParticleEmitter").with_name("Dust")
				.with_property("Rate", 0.0f32).with_property("Speed", NumberRange::new(0.0, 0.0))
				.with_property("ShapeStyle", Enum::from_u32(1)).with_property("LockedToPart", false));
			let mut file = model.into_document();
			let mut applied = file.copy();
			let burst = |at| Action { at, target: target.clone(), emit: Some(Emit::Count(1)), ..Default::default() };
			let mut playback = Playback { frames: Some(vec![0.0, dt]), actions: vec![burst(dt * 0.5)], ..Default::default() };
			let mut live = LiveState::new(&playback, &file, dt, true, true, &mut applied).unwrap();
			let first = [5.0f32, 3.0, 7.0][depth];
			let mut cache = LiveParticleSimCache::default();
			let mut check = |r: &Resolved<'_>, doc: &Document, step| {
				let mut scene = crate::scene::extract::extract(doc);
				let stats = r.apply_history_timed(doc, &mut scene);
				let mut expected = vec![first];
				if step == 4 {
					expected.push(first + 31.0);
				}
				let cached = cache.simulate(&scene.particles);
				for particles in [&simulate(&scene.particles[0]), &cached[0]] {
					assert_eq!(particles.iter().map(|p| p.position.y).collect::<Vec<_>>(), expected, "{target} step {step}");
				}
				stats.emitters_kept
			};
			check(live.resolved(), &applied, 1);
			// The first packet had no track. Its new keys hold the birth pose through dt.
			playback.motion.push(Motion { target: "Fx.Arm".into(), keys: vec![key(0.0, 1.0), key(dt, 1.0)], ..Default::default() });
			for (step, y) in [(2, far), (3, far * 2.0), (4, 32.0)] {
				let at = step as f32 * dt;
				playback.frames.as_mut().unwrap().push(at);
				playback.motion[0].keys.push(key(at, y));
				if step == 4 {
					playback.actions.push(burst(at));
				}
				let grown = live.grow(&playback, &file, &[], &[], &[0]).unwrap();
				assert_eq!(grown.anew, None);
				live.apply(&file, &mut applied, &grown, &mut Changes::default()).unwrap();
				let kept = check(live.resolved(), &applied, step);
				if step == 3 {
					assert_eq!(kept, 1);
				}
			}
			let mut replay = playback.resolve(&file).unwrap();
			for step in [4, 1, 3, 2] {
				assert!(replay.at(step as f32 * dt));
				let undo = replay.apply_state(&mut file).unwrap();
				check(&replay, &file, step);
				undo.restore(&mut file);
			}
		}
	}

	/// The same mount poses at every update, once as a motion track and once as a property write.
	/// Compare the same emitter and random streams so that a part's local spawn points match.
	#[test]
	fn particle_sites_match_across_cframe_writes_and_motion() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use crate::scene::playback::{Action, Emit, Motion, MotionKey, Playback, transform_cframe};
		use glam::{Affine3A, Mat3};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;

		let mut differences = Vec::new();
		for (attached, move_tip) in [(false, false), (true, false), (true, true)] {
			for locked in [true, false] {
				let mut model = ModelBuilder::new("Fx");
				let start = Affine3A::from_translation(Vec3::new(-13.0, -4.0, 0.0));
				let offset = Affine3A::from_translation(Vec3::X * 2.0);
				let turn = Mat3::from_cols(Vec3::Y, Vec3::NEG_X, Vec3::Z);
				let end = Affine3A::from_mat3_translation(turn, Vec3::new(11.0, -6.0, 0.0));
				let part = model.part(&PartSpec { name: "Arm".into(), cframe: start, size: Vec3::splat(2.0), ..Default::default() });
				let parent = if attached { model.child(part, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(offset))) } else { part };
				model.child(parent, InstanceBuilder::new("ParticleEmitter").with_name("Dust")
					.with_property("Enabled", false)
					.with_property("Rate", 125.0f32)
					.with_property("Speed", NumberRange::new(0.0, 0.0))
					.with_property("Lifetime", NumberRange::new(5.0, 5.0))
					.with_property("LockedToPart", locked));
				let mut document = model.into_document();
				let dust = |at| Action { at, target: (if attached { "Fx.Arm.Tip.Dust" } else { "Fx.Arm.Dust" }).into(), ..Default::default() };
				let base = Playback {
					frames: Some((0..=7).map(|i| i as f32 / 100.0).collect()),
					actions: vec![
						Action { emit: Some(Emit::Count(1)), ..dust(0.025) },
						Action { enabled: Some(true), ..dust(0.031) },
						Action { emit: Some(Emit::Count(1)), ..dust(0.045) },
						Action { enabled: Some(false), ..dust(0.055) },
						Action { emit: Some(Emit::Count(1)), ..dust(0.057) },
					],
					..Default::default()
				};
				let (target, a, b, local) = if move_tip {
					("Fx.Arm.Tip", start * offset, end * offset, start.inverse() * end * offset)
				} else {
					("Fx.Arm", start, end, end)
				};
				let key = |at, pose| MotionKey { at, cframe: transform_cframe(&pose).to_vec(), ..Default::default() };
				let mut tracked = base.clone();
				tracked.motion.push(Motion { target: target.into(), keys: vec![key(0.05, a), key(0.06, b)], ..Default::default() });
				let mut written = base;
				written.actions.push(Action {
					at: 0.055,
					target: target.into(),
					set: [("CFrame".into(), serde_json::json!(transform_cframe(&local)))].into_iter().collect(),
					..Default::default()
				});
				let mut read = |playback: &Playback, time| {
					let resolved = playback.resolve_at(&document, time).unwrap();
					let undo = resolved.apply_state(&mut document).unwrap();
					let mut scene = crate::scene::extract::extract(&document);
					resolved.apply_history(&document, &mut scene);
					undo.restore(&mut document);
					scene.particles.remove(0)
				};
				let before = read(&written, 0.05);
				let mut cache = CachedEmitterSlot::new(&before);
				assert_eq!(cache.simulate_live(&before).len(), 3);
				let reference = read(&tracked, 0.07);
				let later = read(&written, 0.07);
				assert!(Vec3::from(later.cframe.translation).distance(reference.cframe.translation.into()) < 1e-4);
				let expected = simulate(&reference);
				assert_eq!(expected.len(), 5);
				assert_eq!(expected.iter().filter(|p| p.rate).count(), 2);
				// At 70 ms the bursts from 30 and 50 ms and the first Rate birth predate the turn.
				assert_eq!(expected.iter().filter(|p| p.age > 0.015).count(), 3);
				if attached {
					for p in &expected {
						let x = if locked || p.age < 0.015 { 11.0 } else { -11.0 };
						assert!(p.position.distance(Vec3::new(x, -4.0, 0.0)) < 1e-4);
					}
				}
				for (path, actual) in [("direct", simulate(&later)), ("cached", cache.simulate_live(&later))] {
					assert_eq!(actual.len(), expected.len());
					for p in actual {
						let want = expected.iter().find(|q| q.stream == p.stream).unwrap();
						if !p.position.is_finite() || want.position.distance(p.position) > 1e-4 {
							differences.push((attached, move_tip, locked, path, p.stream, want.position, p.position));
						}
					}
				}
			}
		}
		assert!(differences.is_empty(), "(attached, moved tip, locked, path, stream, track, write): {differences:?}");
	}

	#[test]
	fn delayed_bursts_use_the_mount_at_the_particle_step() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use crate::scene::live::{Live, LiveFrame};
		use crate::scene::playback::transform_cframe;
		use glam::Affine3A;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Attributes, Enum, NumberRange, Variant};
		use serde_json::json;

		let dt = 1.0f32 / 64.0;
		let pose = |y: f32| Affine3A::from_translation(Vec3::Y * y);
		let cf = |y| transform_cframe(&pose(y));
		let mut model = ModelBuilder::new("Fx");
		let plate = model.part(&PartSpec { name: "Plate".into(), cframe: pose(2.0), size: Vec3::splat(8.0), ..Default::default() });
		let tip = model.child(plate, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(pose(10.0))));
		let attributes = Attributes::new().with("EmitCount", Variant::Float64(1.0)).with("EmitDelay", Variant::Float64(f64::from(dt * 0.5)));
		model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust")
			.with_property("Rate", 0.0f32).with_property("Speed", NumberRange::new(0.0, 0.0))
			.with_property("ShapeStyle", Enum::from_u32(1)).with_property("LockedToPart", false).with_property("Attributes", attributes));
		let bytes = model.to_rbxm().unwrap();
		let mut file = model.into_document();
		let dust = "Fx.Plate.Tip.Dust";
		let expected: [&[f32]; 5] = [
			&[12.0],
			&[12.0, 6.0, 6.0, 6.0],
			&[12.0, 6.0, 6.0, 6.0, 26.0],
			&[12.0, 6.0, 6.0, 6.0, 26.0, 30.0],
			&[12.0, 6.0, 6.0, 6.0, 26.0, 30.0],
		];
		// An off-grid count and a scheduled burst both wait for step two. The two
		// calls bracketing its parent write see that same settled part.
		for delayed in [false, true] {
			let mut first = vec![json!({"at": dt, "target": dust, "emit": 1})];
			let mut second = Vec::new();
			if delayed {
				first.push(json!({"at": dt, "target": dust, "emit": "delayed"}));
			} else {
				second.push(json!({"at": 1.5 * dt, "target": dust, "emit": 1}));
			}
			second.extend([
				json!({"at": 2.0 * dt, "target": dust, "emit": 1, "cframe": cf(12.0)}),
				json!({"at": 2.0 * dt, "target": dust, "parent": "Fx.Plate"}),
				json!({"at": 2.0 * dt, "target": dust, "emit": 1, "cframe": cf(2.0), "partSize": [8,8,8]}),
			]);
			let packets = [
				first, second,
				vec![
					json!({"at": 3.0 * dt, "target": dust, "emit": 1, "cframe": cf(2.0), "partSize": [8,8,8]}),
					json!({"at": 3.0 * dt, "target": "Fx.Plate", "set": {"CFrame": cf(20.0), "Size": [12,12,12]}}),
				],
				vec![
					json!({"at": 4.0 * dt, "target": dust, "emit": 1, "cframe": cf(20.0), "partSize": [12,12,12]}),
					json!({"at": 4.0 * dt, "target": dust, "parent": "Fx.Plate.Tip"}),
				],
				vec![json!({"at": 5.0 * dt, "target": "Fx.Plate", "set": {"CFrame": cf(-4.0), "Size": [4,4,4]}})],
			];
			let mut live = Live::new().without_screen();
			let mut cache = LiveParticleSimCache::default();
			let mut check = |scene: &Scene, index: usize| {
				assert_eq!(scene.particles.len(), 1);
				let cached = cache.simulate(&scene.particles);
				for particles in [&simulate(&scene.particles[0]), &cached[0]] {
					assert_eq!(particles.iter().map(|p| p.position.y).collect::<Vec<_>>(), expected[index], "delayed={delayed} index={index}");
				}
			};
			for (index, actions) in packets.into_iter().enumerate() {
				let at = (index + 1) as f32 * dt;
				let frames = if index == 0 { vec![0.0, at] } else { vec![at] };
				let playback = serde_json::to_vec(&json!({"frames": frames, "actions": actions})).unwrap();
				let scene = (index == 0).then_some(bytes.as_slice());
				live.push(LiveFrame { scene, parents: &[String::new()], playback: &playback, ..Default::default() }).unwrap();
				check(live.frame().unwrap(), index);
			}
			let mut replay = live.recording().1.resolve(&file).unwrap();
			for index in [4, 0, 3, 1, 2] {
				assert!(replay.at((index + 1) as f32 * dt));
				let undo = replay.apply_state(&mut file).unwrap();
				let mut scene = crate::scene::extract::extract(&file);
				replay.apply_history(&file, &mut scene);
				undo.restore(&mut file);
				check(&scene, index);
			}
		}
	}

	#[test]
	fn reparenting_keeps_the_random_draws_of_rate_and_burst_particles() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::live::{Live, LiveFrame};
		use rbx_dom_weak::{InstanceBuilder, types::NumberRange};
		use serde_json::json;

		// Equal part transforms and bounds isolate the random draws. Rates identify
		// the two same-named copies and the one already at their destination.
		let mut model = ModelBuilder::new("Fx");
		let a = model.part(&PartSpec { name: "A".into(), ..Default::default() });
		let b = model.part(&PartSpec { name: "B".into(), ..Default::default() });
		model.child(model.model, InstanceBuilder::new("Folder").with_name("Group"));
		for (parent, rate) in [(a, 128.0f32), (a, 192.0), (b, 256.0)] {
			model.child(parent, InstanceBuilder::new("ParticleEmitter").with_name("Dust")
				.with_property("Rate", rate)
				.with_property("Speed", NumberRange::new(1.0, 9.0))
				.with_property("Lifetime", NumberRange::new(0.03125, 0.125))
				.with_property("Rotation", NumberRange::new(0.0, 360.0))
				.with_property("RotSpeed", NumberRange::new(-45.0, 45.0)));
		}
		let bytes = model.to_rbxm().unwrap();
		let mut file = model.into_document();
		let dt = 1.0f32 / 64.0;
		let packets = [
			vec![json!({"at": dt, "target": "Fx", "emit": 4})],
			vec![json!({"at": 2.0 * dt, "target": "Fx.A", "parent": "Fx.Group"})],
			vec![json!({"at": 3.0 * dt, "target": "Fx.A.Dust", "parent": "Fx.B"})],
			vec![json!({"at": 4.0 * dt, "target": "Fx.A.Dust", "emit": 2})],
			vec![json!({"at": 5.0 * dt, "target": "Fx.A.Dust", "parent": "Fx.A"})],
			vec![json!({"at": 6.0 * dt, "target": "Fx.A", "parent": "Fx"})],
		];
		let draws = |scene: &Scene, cache: &mut LiveParticleSimCache| {
			let cached = cache.simulate(&scene.particles);
			let mut draws = Vec::new();
			for (emitter, particles) in scene.particles.iter().zip(cached) {
				let sample = |p: &Particle| (p.stream, p.position, p.velocity, p.rotation);
				let direct: Vec<_> = simulate(emitter).iter().map(sample).collect();
				assert_eq!(particles.iter().map(sample).collect::<Vec<_>>(), direct);
				draws.push((emitter.rate as u32, emitter.seed, direct));
			}
			draws.sort_by_key(|row| row.0);
			assert_eq!(draws.len(), 3);
			assert_ne!(draws[0].1, draws[1].1);
			draws
		};
		let mut live = Live::new().without_screen();
		let mut cache = LiveParticleSimCache::default();
		let mut control = Live::new().without_screen();
		let mut expected = Vec::new();
		for (index, actions) in packets.into_iter().enumerate() {
			let at = (index + 1) as f32 * dt;
			let frames = if index == 0 { vec![0.0, at] } else { vec![at] };
			let scene = (index == 0).then_some(bytes.as_slice());
			let push = |run: &mut Live, actions: &[serde_json::Value]| {
				let playback = serde_json::to_vec(&json!({"frames": frames, "actions": actions})).unwrap();
				run.push(LiveFrame { scene, parents: &[String::new()], playback: &playback, ..Default::default() }).unwrap();
			};
			push(&mut live, &actions);
			push(&mut control, if actions[0].get("parent").is_some() { &[] } else { &actions });
			let want = draws(control.frame().unwrap(), &mut LiveParticleSimCache::default());
			let frame = live.frame().unwrap();
			if index == 1 {
				assert!(want.iter().all(|row| row.2.iter().any(|p| p.0 == 1) && row.2.iter().any(|p| p.0 == 1 << 40)));
				assert!(frame.particles.iter().any(|e| e.path == "Fx.Group.A.Dust"));
			}
			assert_eq!(draws(frame, &mut cache), want, "live step {index}");
			expected.push(want);
		}
		let mut replay = live.recording().1.resolve(&file).unwrap();
		for index in [3, 0, 5, 2, 4, 1] {
			assert!(replay.at((index + 1) as f32 * dt));
			let undo = replay.apply_state(&mut file).unwrap();
			let mut scene = crate::scene::extract::extract(&file);
			replay.apply_history(&file, &mut scene);
			undo.restore(&mut file);
			assert_eq!(draws(&scene, &mut cache), expected[index], "archive step {index}");
		}
		// Resolve another cast with its own salt from the same file. Each copy
		// must still agree with its unmoved twin and differ from the first cast.
		file.salt = "second".into();
		let mut cast = |run: &Live| {
			let mut playback = run.recording().1.clone();
			playback.salt.clone_from(&file.salt);
			let resolved = playback.resolve_at(&file, 3.0 * dt).unwrap();
			let undo = resolved.apply_state(&mut file).unwrap();
			let mut scene = crate::scene::extract::extract(&file);
			resolved.apply_history(&file, &mut scene);
			undo.restore(&mut file);
			draws(&scene, &mut cache)
		};
		let second = cast(&live);
		assert_eq!(second, cast(&control));
		assert!(second.iter().zip(&expected[2]).all(|(a, b)| a.1 != b.1));
	}

	#[test]
	fn live_particle_sim_cache_matches_simulate_bit_for_bit() {
		use crate::scene::playback::Birth;
		let assert_particles_bits_eq = |got: &[Particle], want: &[Particle], ctx: &str| {
			assert_eq!(got.len(), want.len(), "{ctx}: len mismatch");
			for (i, (a, b)) in got.iter().zip(want).enumerate() {
				assert!(vec3_bits_eq_p(a.position, b.position), "{ctx}[{i}] position {:?} != {:?}", a.position, b.position);
				assert!(vec3_bits_eq_p(a.velocity, b.velocity), "{ctx}[{i}] velocity {:?} != {:?}", a.velocity, b.velocity);
				assert_eq!(a.age.to_bits(), b.age.to_bits(), "{ctx}[{i}] age");
				assert_eq!(a.size.to_bits(), b.size.to_bits(), "{ctx}[{i}] size");
				assert_eq!(a.squash.to_bits(), b.squash.to_bits(), "{ctx}[{i}] squash");
				assert_eq!(a.rotation.to_bits(), b.rotation.to_bits(), "{ctx}[{i}] rotation");
				assert!(vec3_bits_eq_p(a.color, b.color), "{ctx}[{i}] color");
				assert_eq!(a.opacity.to_bits(), b.opacity.to_bits(), "{ctx}[{i}] opacity");
				assert_eq!((a.frames.0, a.frames.1, a.frames.2.to_bits()), (b.frames.0, b.frames.1, b.frames.2.to_bits()), "{ctx}[{i}] frames");
				assert_eq!(a.rate, b.rate, "{ctx}[{i}] rate");
				assert_eq!(a.stream, b.stream, "{ctx}[{i}] stream");
			}
		};

		let mut cache = LiveParticleSimCache::default();
		let mut emitters = Vec::new();
		for shape in 0..4u32 {
			for fb_mode in 0..4u32 {
				let locked = (shape + fb_mode) % 2 == 1;
				let mut e = ParticleEmitter {
					path: format!("Workspace.E_{shape}_{fb_mode}"),
					seed: 100 + shape as u64 * 17 + fb_mode as u64,
					shape,
					shape_in_out: (shape + fb_mode) % 3,
					shape_style: fb_mode % 2,
					shape_partial: if shape == 2 { 0.35 } else { 0.75 },
					lifetime: (0.4, 1.2),
					speed: (2.0, 9.0),
					spread_angle: glam::Vec2::new(if shape % 2 == 0 { 35.0 } else { 0.0 }, 25.0),
					acceleration: Vec3::new(0.5, -9.8, 0.25),
					drag: [0.0, 4.5, 0.001, 4.5][fb_mode as usize],
					wind: Vec3::new(3.0, 0.0, -1.5),
					locked_to_part: locked,
					rotation: (-45.0, 45.0),
					rot_speed: (-90.0, 120.0),
					size_keys: vec![(0.0, 0.5, if shape == 1 { 0.2 } else { 0.0 }), (1.0, 2.0, 0.0)],
					squash: vec![(0.0, -0.3, if fb_mode == 2 { 0.1 } else { 0.0 }), (1.0, 0.4, 0.0)],
					transparency: vec![(0.0, 0.1, 0.0), (0.5, 0.4, if shape == 3 { 0.1 } else { 0.0 }), (1.0, 1.0, 0.0)],
					color: vec![(0.0, Vec3::new(1.0, 0.2, 0.1)), (1.0, Vec3::new(0.1, 0.5, 1.0))],
					flipbook_layout: 2,
					flipbook_mode: fb_mode,
					flipbook_framerate: (8.0, 24.0),
					flipbook_start_random: fb_mode % 2 == 1,
					flipbook_blend_frames: shape % 2 == 1,
					births: Some(Arc::new(VecDeque::new())),
					clocks: (0.0, 0.0),
					..emitter()
				};
				let mut q = VecDeque::new();
				// Include bursts (stream >= 1<<40) and rate spawns (including index >= 256 for Random flipbook rng draw)
				for b in 0..3u64 {
					q.push_back(Birth {
						at: 0.0,
						born: 0.0,
						spawned: 0.0,
						cframe: glam::Affine3A::from_rotation_translation(Quat::from_rotation_y(0.2 * b as f32), Vec3::new(b as f32, 1.0, 0.0)),
						velocity: Vec3::ZERO,
						spin: Vec3::ZERO,
						size: Vec3::new(2.0, 3.0, 4.0),
						follow: None,
						stream: (1 << 40) + b,
						index: 255 + b,
					});
				}
				for r in 1..=6u64 {
					q.push_back(Birth {
						at: r as f32 * 0.05,
						born: r as f32 * 0.05,
						spawned: r as f32 * 0.05,
						cframe: glam::Affine3A::from_translation(Vec3::new(0.0, r as f32 * 0.1, 0.0)),
						velocity: Vec3::ZERO,
						spin: Vec3::ZERO,
						size: Vec3::new(1.5, 2.5, 3.5),
						follow: None,
						stream: r,
						index: 254 + r,
					});
				}
				e.births = Some(Arc::new(q));
				emitters.push(e);
			}
		}

		for step in 1..=12usize {
			let t = step as f32 * 0.1;
			for (ei, e) in emitters.iter_mut().enumerate() {
				e.clocks = (t, t);
				e.cframe = glam::Affine3A::from_rotation_translation(Quat::from_rotation_z(t * 0.3), Vec3::new(t, 2.0, -t * 0.5));
				let q = Arc::make_mut(e.births.as_mut().unwrap());
				// Pop an old rate birth on even steps and push a new one every step
				if step.is_multiple_of(2)
					&& let Some(pos) = q.iter().position(|b| b.stream < (1 << 40))
				{
					q.remove(pos);
				}
				let next_stream = 6 + step as u64;
				q.push_back(Birth {
					at: t - 0.01,
					born: t - 0.01,
					spawned: t - 0.01,
					cframe: e.cframe,
					velocity: Vec3::ZERO,
					spin: Vec3::ZERO,
					size: Vec3::new(2.0, 2.0, 2.0),
					follow: None,
					stream: next_stream,
					index: 254 + next_stream,
				});
				// Mutate a birth's cframe in place on step 5 and an emitter property on step 8
				if step == 5 && let Some(first) = q.front_mut() {
					first.cframe = glam::Affine3A::from_translation(Vec3::new(9.0, 1.0, -2.0));
				}
				if step == 8 && ei % 3 == 0 {
					e.drag += 1.0;
				}
			}
			let cached = cache.simulate(&emitters);
			for (ei, (got, e)) in cached.iter().zip(&emitters).enumerate() {
				let want = simulate(e);
				assert_particles_bits_eq(got, &want, &format!("step {step} emitter {ei}"));
			}
		}
	}

	/// A layer lies over its quad as Studio 0.749's beta lays it: once over the quad at Size 1, scaled about the middle
	/// (DetailSize 0.5 tiles it twice), turned clockwise on screen (DetailRotation 90 shows the texture's bottom left at
	/// the top left), squashed as a particle is (1: half as wide, twice as tall) and scrolled left and up for positive
	/// speeds (crate::scene::particles::Layers)
	#[test]
	fn layers_lie_over_the_quad_as_studio_lays_them() {
		let at = |size: f32, squash: f32, turn: f32, scroll: [f32; 2], point: [f32; 2]| {
			let (linear, middle) = LayerPose { size, squash, turn, scroll: scroll.into() }.mapping();
			linear * glam::Vec2::from(point) + middle
		};
		let near = |a: glam::Vec2, b: [f32; 2]| assert!(a.distance(b.into()) < 1e-5, "{a} where {b:?}");
		near(at(1.0, 0.0, 0.0, [0.0, 0.0], [-0.5, -0.5]), [0.0, 0.0]);
		near(at(1.0, 0.0, 0.0, [0.0, 0.0], [0.5, 0.5]), [1.0, 1.0]);
		near(at(0.5, 0.0, 0.0, [0.0, 0.0], [-0.25, -0.25]), [0.0, 0.0]);
		near(at(2.0, 0.0, 0.0, [0.0, 0.0], [-0.5, -0.5]), [0.25, 0.25]);
		near(at(1.0, 0.0, 90.0, [0.0, 0.0], [-0.25, -0.25]), [0.25, 0.75]);
		near(at(1.0, 1.0, 0.0, [0.0, 0.0], [-0.25, -0.25]), [0.0, 0.375]);
		near(at(1.0, -1.0, 0.0, [0.0, 0.0], [-0.25, -0.25]), [0.375, 0.0]);
		near(at(1.0, 0.0, 0.0, [0.25, -0.5], [0.0, 0.0]), [0.75, 0.0]);
		// a texture's vector turns with its layer: right becomes down at 90 degrees clockwise
		let turned = LayerPose { turn: 90.0, ..Default::default() }.turned() * glam::Vec2::X;
		assert!(turned.distance(glam::Vec2::Y) < 1e-6, "{turned}");
	}

	/// A particle's layers keep upright as its quad turns: at Rotation 90 (counterclockwise) the frame's top left lies
	/// at the layers' bottom left, and a warp's right moves the frame's read down the frame. A full warp moves the
	/// frame's read 0.1 of it, squashed or not, and a detail's at Size 0.5 twice as far in the detail's texture.
	#[test]
	fn quad_layers_keep_upright_as_the_quad_turns() {
		let upright = LayerPose { size: 1.0, ..Default::default() };
		let layers = |detail: LayerPose| ParticleLayers { detail: Some(detail), warp: Some(upright), base_warp: 1.0, detail_warp: 1.0, erosion: 0.0 };
		let near = |a: &[f32], b: &[f32]| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5), "{a:?} where {b:?}");
		// corners top left, top right, bottom left, bottom right, as the frame reads them
		let corners = |points: [[f32; 2]; 4]| points.map(|[x, y]| Vec3::new(x, y, 0.0));

		let square = corners([[-1.0, 1.0], [1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]]);
		let quad = quad_layers(&layers(upright), &square, (2.0, 2.0), [1.0, 1.0]);
		near(&quad.vertex(0, 0.0, 0.0).layer_uv[..2], &[0.0, 0.0]);
		near(&quad.warp_base, &[0.1, 0.0, 0.0, 0.1]);

		// the frame's right along the screen's up, its down along the screen's right
		let turned = corners([[-1.0, -1.0], [-1.0, 1.0], [1.0, -1.0], [1.0, 1.0]]);
		let quad = quad_layers(&layers(upright), &turned, (2.0, 2.0), [1.0, 1.0]);
		near(&quad.vertex(0, 0.0, 0.0).layer_uv[..2], &[0.0, 1.0]);
		near(&quad.warp_base, &[0.0, 0.1, -0.1, 0.0]);

		// Squash 1: half as wide, twice as tall
		let squashed = corners([[-0.5, 2.0], [0.5, 2.0], [-0.5, -2.0], [0.5, -2.0]]);
		let quad = quad_layers(&layers(LayerPose { size: 0.5, ..upright }), &squashed, (1.0, 4.0), [1.0, 1.0]);
		near(&quad.vertex(0, 0.0, 0.0).layer_uv[..2], &[-0.5, -0.5]);
		near(&quad.warp_base, &[0.1, 0.0, 0.0, 0.1]);
		near(&quad.warp_detail, &[0.2, 0.0, 0.0, 0.2]);
	}

	/// Under a rolled camera a FacingCameraWorldUp quad's right and up are not at right angles, and rolled by 90 degrees they lie on one
	/// another. Its layers lie on it as on one a level camera sees, turned and squashed or not (our own choice: Studio's own layers on
	/// such a quad are not measured).
	#[test]
	fn a_leaning_quads_layers_lie_on_it_as_on_an_upright_one() {
		use crate::scene::particles::{Layer, Layers};
		let constant = |value: f32| vec![(0.0, value, 0.0), (1.0, value, 0.0)];
		let whole = Layer { texture: "rbxassetid://1".into(), size: constant(1.0), squash: constant(0.0), scroll_x: constant(0.0), scroll_y: constant(0.0), rotation: (0.0, 0.0), rot_speed: (0.0, 0.0) };
		let layers = Layers { detail: Some(whole.clone()), warp: Some(whole), base_warp: constant(1.0), detail_warp: constant(1.0), erosion: constant(0.0) };
		let layered = ParticleEmitter { orientation: 1, bursts: vec![(2.0, 1)], layers: Some(Box::new(layers)), ..emitter() };
		for (rotation, squash) in [(0.0, 0.0), (40.0, 0.0), (0.0, 0.7), (110.0, -0.5)] {
			let particle = Particle { rotation, squash, ..simulate(&layered)[0] };
			let seen = |roll: f32| {
				let world = glam::Affine3A::from_mat3_translation(glam::Mat3::from_rotation_z(roll), particle.position + Vec3::Z * 30.0);
				let camera = Camera::perspective(world.translation.into(), world, 70.0, 0.1);
				let (mut vertices, mut found): (Vec<ParticleVertex>, _) = (Vec::new(), Vec::new());
				quads_at(&layered, &[particle], &camera, 1.0, 1.0, None, false, &mut vertices, Some((&mut found, LayersLoaded { detail: true, warp: true })));
				assert_eq!((vertices.len(), found.len()), (6, 6), "rolled by {roll}");
				found.into_iter().flat_map(|vertex| [vertex.layer_uv, vertex.warp_base, vertex.warp_detail]).flatten().collect::<Vec<f32>>()
			};
			let level = seen(0.0);
			if (rotation, squash) == (0.0, 0.0) {
				// (top left, bottom left, bottom right, top left, bottom right, top right; three groups of four a corner)
				let corners: Vec<[f32; 2]> = level.chunks_exact(12).map(|corner| [corner[0], corner[1]]).collect();
				let near = corners.iter().flatten().zip([0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0]).all(|(ours, its)| (ours - its).abs() < 1e-5);
				assert!(near, "{corners:?}");
			}
			for roll in [0.5, 1.4, std::f32::consts::FRAC_PI_2] {
				let rolled = seen(roll);
				assert!(rolled.iter().zip(&level).all(|(ours, its)| (ours - its).abs() < 1e-5), "Rotation {rotation}, Squash {squash}, rolled by {roll}: {rolled:?} where {level:?}");
			}
		}
	}

	/// What an emitter is kept in a view by holds every corner of its quads, however they lean, turn and are squashed, and is no wider than
	/// the farthest of them
	#[test]
	fn no_corner_lies_past_its_emitters_reach() {
		for orientation in [0, 1] {
			let facing = ParticleEmitter { orientation, bursts: vec![(2.0, 1)], ..emitter() };
			let made = simulate(&facing)[0];
			let mut farthest = 0.0f32;
			for roll in (0..=if orientation == 1 { 90 } else { 0 }).step_by(10) {
				let (sin, cos) = (roll as f32).to_radians().sin_cos();
				for (rotation, squash) in (0..180).step_by(15).flat_map(|rotation| [-3.0, -0.5, 0.0, 0.7, 3.0].map(|squash| (rotation as f32, squash))) {
					let particle = Particle { rotation, squash, ..made };
					let (pre, summary, _) = precompute_emitter(&facing, &[particle]);
					let (corners, _) = quad_corners(Vec3::ZERO, (Vec3::new(cos, sin, 0.0), Vec3::Y), particle.size, pre[0].stretch, (pre[0].sin_r, pre[0].cos_r), false);
					let reached = corners.iter().map(|corner| corner.length()).fold(0.0, f32::max) / summary.corner_reach;
					assert!(reached < 1.0 + 1e-5, "Orientation {orientation}, rolled by {roll}, Rotation {rotation}, Squash {squash}: {reached} of its reach");
					farthest = farthest.max(reached);
				}
			}
			assert!(farthest > 1.0 - 1e-5, "Orientation {orientation}: no corner past {farthest} of its reach");
		}
	}

	/// A particle's layers turn by Rotation + RotSpeed · age and scroll by their speeds' integral over its age, and its
	/// strengths and AlphaErosion are its sequences at its life (particle-layers' detail-turn, DetailRotation 90 and
	/// DetailRotSpeed 45 a second at ages 0 and 2: 0.88 / 0.87 → 1.00 / 0.95; at age 0 it lies at its Rotation)
	#[test]
	fn a_particles_layers_turn_and_scroll_by_its_age() {
		use crate::scene::particles::{Layer, Layers};
		let constant = |value: f32| vec![(0.0, value, 0.0), (1.0, value, 0.0)];
		let detail = Layer { texture: "rbxassetid://1".into(), size: constant(1.0), squash: constant(0.0), scroll_x: constant(0.1), scroll_y: vec![(0.0, 0.0, 0.0), (0.4, -0.4, 0.0), (1.0, -0.4, 0.0)], rotation: (10.0, 10.0), rot_speed: (90.0, 90.0) };
		let warp = Layer { texture: "rbxassetid://2".into(), rotation: (0.0, 0.0), rot_speed: (0.0, 0.0), ..detail.clone() };
		let layers = Layers { detail: Some(detail), warp: Some(warp), base_warp: constant(1.0), detail_warp: constant(0.5), erosion: vec![(0.0, 0.0, 0.0), (1.0, 1.0, 0.0)] };
		let layered = ParticleEmitter { bursts: vec![(2.0, 1)], layers: Some(Box::new(layers.clone())), ..emitter() };
		let particle = simulate(&layered)[0];
		let drawn = particle_layers(&layered, &layers, &particle, LayersLoaded { detail: true, warp: true });
		let pose = drawn.detail.expect("its detail");
		assert!((pose.turn - 190.0).abs() < 1e-3, "{}", pose.turn);
		// 0.1 a second for 2 s; Y ramps to -0.4 over 4 s of its 10 s life, so its first 2 s average -0.1
		assert!((pose.scroll - glam::Vec2::new(0.2, -0.2)).length() < 1e-4, "{}", pose.scroll);
		assert!(drawn.warp.is_some_and(|warp| warp.turn == 0.0), "{drawn:?}");
		assert!((drawn.detail_warp - 0.5).abs() < 1e-6 && (drawn.erosion - 0.2).abs() < 1e-3, "{drawn:?}");
		// a layer that did not load is left out, the rest kept
		let without = particle_layers(&layered, &layers, &particle, LayersLoaded { detail: false, warp: true });
		assert!(without.detail.is_none() && without.warp.is_some() && (without.erosion - drawn.erosion).abs() < 1e-6, "{without:?}");
		let without = particle_layers(&layered, &layers, &particle, LayersLoaded { detail: true, warp: false });
		assert!(without.warp.is_none() && without.detail.is_some(), "{without:?}");
		// the rest of the particle is drawn as without layers
		let plain = simulate(&ParticleEmitter { bursts: vec![(2.0, 1)], ..emitter() })[0];
		assert_eq!((plain.position, plain.size, plain.rotation, plain.opacity), (particle.position, particle.size, particle.rotation, particle.opacity));
	}

	/// A particle's layers read their sequences at the life its own sequences are read at, its Lifetime drawn again as
	/// the particle drew it: AlphaErosion and Transparency on one ramp erode a particle as much as it has faded, for a
	/// ranged Lifetime and particles from Rate and a burst
	#[test]
	fn a_particles_layers_read_its_own_life() {
		use crate::scene::particles::Layers;
		let ramp = vec![(0.0, 0.0, 0.0), (1.0, 1.0, 0.0)];
		let none = vec![(0.0, 0.0, 0.0), (1.0, 0.0, 0.0)];
		let layers = Layers { detail: None, warp: None, base_warp: none.clone(), detail_warp: none, erosion: ramp.clone() };
		let emitter = ParticleEmitter { lifetime: (1.0, 20.0), rate: 2.0, bursts: vec![(3.0, 16)], transparency: ramp, layers: Some(Box::new(layers.clone())), ..emitter() };
		let particles = simulate(&emitter);
		assert!(particles.iter().filter(|particle| particle.rate).count() > 8 && particles.iter().filter(|particle| !particle.rate).count() > 8, "{}", particles.len());
		for particle in &particles {
			let erosion = particle_layers(&emitter, &layers, particle, LayersLoaded { detail: true, warp: true }).erosion;
			// the particle's opacity is cut down to whole 255ths
			let faded = 1.0 - particle.opacity;
			assert!(erosion <= faded + 1e-4 && faded - erosion <= 1.0 / 255.0 + 1e-4, "age {}: eroded {erosion}, faded {faded}", particle.age);
		}
	}

	/// A particle's layers go by the Lifetime it was born with, whatever its emitter's has been set to since.
	#[test]
	fn a_particles_layers_keep_the_lifetime_it_was_born_with() {
		use crate::scene::particles::{BornWith, Layers};
		use crate::scene::playback::Birth;
		let (ramp, none) = (vec![(0.0, 0.0, 0.0), (1.0, 1.0, 0.0)], vec![(0.0, 0.0, 0.0), (1.0, 0.0, 0.0)]);
		let layers = Layers { detail: None, warp: None, base_warp: none.clone(), detail_warp: none, erosion: ramp.clone() };
		let birth = Birth { at: 0.0, born: 0.0, spawned: 0.0, cframe: glam::Affine3A::IDENTITY, velocity: Vec3::ZERO, spin: Vec3::ZERO, stream: 1 << 40, index: 0, size: Vec3::ZERO, follow: None };
		let now = ParticleEmitter { lifetime: (20.0, 20.0), layers: Some(Box::new(layers.clone())), transparency: ramp, births: Some(Arc::new(VecDeque::from([birth]))), clocks: (2.0, 2.0), ..emitter() };
		let born = BornWith { lifetime: (4.0, 4.0), ..now.born_with(0.0) };
		let emitter = ParticleEmitter { born_with: Some([(0.0, born)].into()), ..now };
		for particle in [simulate(&emitter)[0], CachedEmitterSlot::new(&emitter).simulate_live(&emitter)[0]] {
			let erosion = particle_layers(&emitter, &layers, &particle, LayersLoaded { detail: true, warp: true }).erosion;
			assert!((erosion - 0.5).abs() < 1e-3 && (particle.opacity - 0.5).abs() < 0.01, "eroded {erosion}, opacity {}", particle.opacity);
		}
	}

	/// Particles with layers draw by the rules `particle-layers` measures (crate::scene::particles::Layers), each case
	/// one particle of a small texture made here: a detail lies over the texture by its own alpha (a red, green, blue and
	/// white quartered detail at DetailRotation 90 shows blue at the top left, at DetailSize 0.5 red a quarter in from
	/// the top left and white an eighth in; an orange texture under an opaque white detail draws white, under a
	/// half-clear one half way to white), unless it cannot be loaded (the orange kept); AlphaErosion 0.5 takes a texel's
	/// alpha 0.4 to nothing and 0.8 to what 0.6 shows uneroded; a full red warp moves a bar in the middle of the texture
	/// 0.1 of the quad to the left, and in a Grid2x2 sheet 0.1 of the frame, its reads kept to the frame (a red frame
	/// beside a green one stays red); a detail under a ZOffset draws the same through the effects' occlusion gate, and
	/// one wholly behind a plate is culled by it; a plain particle drawn after layered ones draws as plain
	#[test]
	fn particles_draw_their_detail_warp_and_erosion() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Content, ContentId, Enum, NumberRange};

		let (state, renderer) = offline_renderer("particle-layers");
		let image = |name: &str, width: u32, height: u32, texel: &dyn Fn(u32, u32) -> [u8; 4]| {
			let path = state.path().join(name);
			let pixels: Vec<u8> = (0..height).flat_map(|y| (0..width).flat_map(move |x| texel(x, y))).collect();
			crate::output::write_png(&path, width, height, &pixels, false).unwrap();
			file_uri(&path)
		};
		let white = image("white.png", 8, 8, &|_, _| [255; 4]);
		let quarters = image("quarters.png", 8, 8, &|x, y| match (x < 4, y < 4) {
			(true, true) => [255, 0, 0, 255],
			(false, true) => [0, 255, 0, 255],
			(true, false) => [0, 0, 255, 255],
			(false, false) => [255; 4],
		});
		// alpha 0, 0.2, 0.4, 0.6, 0.8, 1 by column
		let steps = image("steps.png", 6, 1, &|x, _| [255, 255, 255, (x * 51) as u8]);
		// opaque columns 7 and 8 of 16
		let bar = image("bar.png", 16, 16, &|x, _| if (7..9).contains(&x) { [255; 4] } else { [255, 255, 255, 0] });
		// a full red warp, and an orange texture
		let right = image("right.png", 4, 4, &|_, _| [255, 128, 0, 255]);
		// white at half alpha
		let half = image("half.png", 8, 8, &|_, _| [255, 255, 255, 128]);
		// a Grid2x2 sheet: a red frame (the first), green beside it, blue and white below
		let sheet = image("sheet.png", 16, 16, &|x, y| match (x < 8, y < 8) {
			(true, true) => [255, 0, 0, 255],
			(false, true) => [0, 255, 0, 255],
			(true, false) => [0, 0, 255, 255],
			(false, false) => [255; 4],
		});
		let absent = file_uri(&state.path().join("absent.png"));
		let mut model = ModelBuilder::new("Layers");
		// each case's texture and layer properties, at x = 6 studs apart (a property left out reads as a new emitter has
		// it: sizes and strengths 1; the warps here are uniform, so their size is moot)
		let cases: Vec<(&str, Vec<(&str, rbx_dom_weak::types::Variant)>)> = vec![
			(&white, vec![("DetailEnabled", true.into()), ("DetailContent", Content::from_uri(quarters.as_str()).into()), ("DetailRotation", NumberRange::new(90.0, 90.0).into())]),
			(&white, vec![("DetailEnabled", true.into()), ("DetailContent", Content::from_uri(quarters.as_str()).into()), ("DetailSize", constant(0.5).into())]),
			(&steps, vec![("AlphaErosion", constant(0.5).into())]),
			(&steps, vec![]),
			(&bar, vec![("WarpEnabled", true.into()), ("WarpContent", Content::from_uri(right.as_str()).into())]),
			(&right, vec![("DetailEnabled", true.into()), ("DetailContent", Content::from_uri(white.as_str()).into())]),
			(&right, vec![("DetailEnabled", true.into()), ("DetailContent", Content::from_uri(absent.as_str()).into())]),
			// Grid2x2, OneShot: its first frame at age 0
			(&sheet, vec![("FlipbookLayout", Enum::from_u32(1).into()), ("FlipbookMode", Enum::from_u32(1).into()), ("WarpEnabled", true.into()), ("WarpContent", Content::from_uri(right.as_str()).into())]),
			(&right, vec![("DetailEnabled", true.into()), ("DetailContent", Content::from_uri(half.as_str()).into())]),
			// the first case under a ZOffset, which draws through the effects' occlusion gate where the GPU has one
			(&white, vec![("DetailEnabled", true.into()), ("DetailContent", Content::from_uri(quarters.as_str()).into()), ("DetailRotation", NumberRange::new(90.0, 90.0).into()), ("ZOffset", 1.0f32.into())]),
			// a plain particle drawn after layered ones (4 to 8) that come after a plain one (3): the cases tie in depth, so
			// they draw in this order, the ZOffsets of cases 9 and 11 putting them after it
			(&white, vec![]),
			// a small layered particle under ZOffset 4 a stud behind a plate (below): the gate culls it, where drawn it
			// would be pulled over the plate
			(&white, vec![("DetailEnabled", true.into()), ("DetailContent", Content::from_uri(white.as_str()).into()), ("Size", constant(0.5).into()), ("ZOffset", 4.0f32.into())]),
		];
		let mut centers: Vec<Vec3> = (0..cases.len()).map(|index| Vec3::new((index as f32 - (cases.len() - 1) as f32 / 2.0) * 6.0, 0.0, 0.0)).collect();
		centers[11].z = -1.0;
		// the plate covers the particle's culling box (its place ± its size) as the camera sees it, off the view's axis;
		// the anchors draw nothing, and the GPU-driven path, which runs the effects' gate, needs a part to draw
		model.part(&PartSpec { name: "Plate".into(), cframe: glam::Affine3A::from_translation(Vec3::new(32.0, 0.0, 0.0)), size: Vec3::new(5.0, 5.0, 0.2), color: [0, 255, 255], material: 288, ..Default::default() });
		for ((texture, set), center) in cases.iter().zip(&centers) {
			// a speck of a part, so its particle starts where it stands
			let anchor = model.part(&PartSpec { name: "Anchor".into(), cframe: glam::Affine3A::from_translation(*center), size: Vec3::splat(0.01), transparency: 1.0, cast_shadow: false, ..Default::default() });
			let mut emitter = InstanceBuilder::new("ParticleEmitter")
				.with_property("Texture", ContentId::from(*texture))
				.with_property("Size", constant(2.0))
				.with_property("Speed", NumberRange::new(0.0, 0.0))
				.with_property("Rate", 0.0f32);
			for (name, value) in set {
				emitter = emitter.with_property(*name, value.clone());
			}
			model.child(anchor, emitter);
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		for emitter in &mut scene.particles {
			emitter.bursts = vec![(0.0, 1)];
		}
		scene.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::ZERO, outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, ..Default::default() };
		// 15 pixels a stud
		let spec = super::super::CameraSpec::LookAt { eye: [0.0, 0.0, 30.0], target: [0.0; 3], fov: 30.0 };
		let (width, height) = (1100u32, 240u32);
		let project = spec.place(None, width, height).view_projection(width as f32 / height as f32);
		let view = super::super::ViewRequest { width, height, camera: spec, background: super::super::Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		let (images, stats) = renderer.render(&scene, &[view]).unwrap();
		assert!(stats.missing.iter().any(|reason| reason.contains("absent.png") && reason.ends_with("(its layer is not drawn)")), "the detail that cannot be loaded is reported: {:?}", stats.missing);
		// the pixel at a point of a case's 4-stud quad, 0..1 across and down it
		let read = |case: usize, u: f32, v: f32| {
			let (x, y) = pixel_at(&project, centers[case] + Vec3::new((u - 0.5) * 4.0, (0.5 - v) * 4.0, 0.0), (width, height));
			let index = (y * width as usize + x) * 4;
			[images[0].rgba[index], images[0].rgba[index + 1], images[0].rgba[index + 2]]
		};
		let blue = read(0, 0.25, 0.25);
		assert!(blue[2] > 100 && blue[0] < 20 && blue[1] < 20, "DetailRotation 90's top left: {blue:?}");
		let red = read(1, 0.375, 0.375);
		assert!(red[0] > 100 && red[1] < 20 && red[2] < 20, "DetailSize 0.5 a quarter in: {red:?}");
		let tiled = read(1, 0.125, 0.125);
		assert!(tiled.iter().all(|&channel| channel > 100), "DetailSize 0.5 an eighth in: {tiled:?}");
		// the 0.4 and 0.8 columns' middles, eroded, against the 0.6 column's uneroded
		assert_eq!(read(2, 2.5 / 6.0, 0.5), [0, 0, 0], "alpha 0.4 eroded by 0.5");
		let (eroded, plain) = (read(2, 4.5 / 6.0, 0.5)[0], read(3, 3.5 / 6.0, 0.5)[0]);
		// (erosion doubles the alpha's slope across the column, so half a pixel off its middle reads a few levels apart)
		assert!(plain > 50 && eroded.abs_diff(plain) <= 5, "alpha 0.8 eroded by 0.5 reads {eroded}, alpha 0.6 {plain}");
		assert!(read(4, 0.4, 0.5)[0] > 100 && read(4, 0.53, 0.5)[0] < 20, "the bar warped left: {:?} at 0.4, {:?} at 0.53", read(4, 0.4, 0.5), read(4, 0.53, 0.5));
		let whitened = read(5, 0.5, 0.5);
		assert!(whitened[2] > 100 && whitened[0].abs_diff(whitened[2]) <= 2, "an orange texture under a white detail: {whitened:?}");
		let kept = read(6, 0.5, 0.5);
		assert!(kept[0] > 100 && kept[2] < 20, "an orange texture under a detail that cannot be loaded: {kept:?}");
		// 0.85 across the frame reads 0.95 of it (0.1 of the frame, not of the sheet); 0.97 would read 1.07, past the
		// frame, and reads its edge, at most half the green beside it
		let inside = read(7, 0.85, 0.5);
		assert!(inside[0] > 100 && inside[1] < 20, "a warp moves 0.1 of the frame: {inside:?}");
		let edge = read(7, 0.97, 0.5);
		assert!(edge[0] > 100, "a warp past the frame reads its edge: {edge:?}");
		// half a white detail over orange: half way to white, where taking the colour's place would draw it white
		let over = read(8, 0.5, 0.5);
		assert!(over[0] > 200 && over[2] > 40 && over[2] < 220, "an orange texture under a half-clear white detail: {over:?}");
		let offset = read(9, 0.25, 0.25);
		assert!(offset[2] > 100 && offset[0] < 20 && offset[1] < 20, "DetailRotation 90's top left under a ZOffset: {offset:?}");
		let after = read(10, 0.5, 0.5);
		assert!(after.iter().all(|&channel| channel > 200), "a plain particle after layered ones: {after:?}");
		let plate = read(11, 0.5, 0.5);
		assert!(plate[0] < 20 && plate[1] > 100 && plate[2] > 100, "a layered particle under ZOffset 4 behind a plate: {plate:?}");
	}

	/// A particle reads its light at the same places whether each pixel does or its picture: the corners' places, 6 studs along each one's own line
	/// to the eye, with straight lines between over two triangles, the outermost texels' middles drawn at its edges. Close to the eye the corners'
	/// lines part: the middle of an 8-stud square 5 studs aside of it and a quarter ahead takes its light 4.9 studs off, not 6.
	#[test]
	fn a_particle_past_the_last_picture_reads_its_light_where_that_would() {
		let corners = [(-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].map(|(x, y)| Vec3::new(3.5 + x * 4.0, -3.5 + y * 4.0, -0.25));
		let mut full = vec![Default::default(); in_light::PICTURES_ACROSS * in_light::PICTURES_ACROSS];
		let read = in_light::carried(&corners, Vec3::ZERO, &mut full).map(|[x, y, z, w]| (Vec3::new(x, y, z), w));
		assert!(full.len() == in_light::PICTURES_ACROSS * in_light::PICTURES_ACROSS && read.iter().all(|&(_, w)| w == 0.0), "read at each pixel: {read:?}");
		let mut pictures = Vec::new();
		assert_eq!(in_light::carried(&corners, Vec3::ZERO, &mut pictures), [[0.5, 0.5, 0.0, 1.0], [7.5, 0.5, 0.0, 1.0], [0.5, 7.5, 0.0, 1.0], [7.5, 7.5, 0.0, 1.0]]);
		let [first, second, third, fourth] = pictures[0].map(|corner| Vec3::from_slice(&corner));
		// (particle.wgsl `fs_light_picture`, a sixteenth in from each corner)
		let there = |x: f32, y: f32| if x >= y { first + (second - first) * x + (third - second) * y } else { first + (third - fourth) * x + (fourth - first) * y };
		for ((place, _), (x, y)) in read.iter().zip([(0.0625, 0.0625), (0.9375, 0.0625), (0.0625, 0.9375), (0.9375, 0.9375)]) {
			assert!(place.distance(there(x, y)) < 0.01, "{place} at {x}, {y}, {} in the picture", there(x, y));
		}
		let middle = (read[0].0 + read[3].0) / 2.0;
		assert!(middle.distance(Vec3::new(3.38, -3.38, 0.82)) < 0.02, "the middle's at {middle}");
	}

	/// The shader draws the picture of a particle's light with as many texels as its places are worked out for.
	#[test]
	fn the_shader_has_as_many_light_texels() {
		let shader = include_str!("../../../shaders/particle.wgsl");
		assert!(shader.contains(&format!("const LIGHT_TEXELS: f32 = {}.0;", in_light::LIGHT_TEXELS)));
	}

	/// Of the lights out of a view its particles take those whose voxels reach where they read, the 64 nearest at most, and none
	/// without such particles or for one that reads its light in the view alone: a light that reaches there is the view's own.
	#[test]
	fn only_lights_near_a_particles_reads_are_taken_from_out_of_the_view() {
		let light = |x: f32| {
			let cframe = glam::Affine3A::from_translation(Vec3::new(x, 0.0, -100.0));
			crate::render::light_data(&crate::scene::Light { path: "PointLight".into(), kind: crate::scene::LightKind::Point, cframe, part_size: Vec3::ONE, color: Vec3::ONE, brightness: 1.0, range: 8.0, angle: 90.0, face: 5, shadows: true, placed: false })
		};
		let lights = [0.0, 180.0, 90.0, 230.0].map(light);
		// 90 degrees across, from the origin along -Z
		let view = Mat4::perspective_infinite_reverse_rh(std::f32::consts::FRAC_PI_2, 1.0, 0.1);
		let taken = |pictures: &[in_light::LightPicture], lights: &[crate::render::in_light::LightData], own: &[usize], stand: Vec3| lights_aside(pictures, lights, own, stand, view).iter().map(|light| light.position[0]).collect::<Vec<_>>();
		let mut pictures = Vec::new();
		let _ = in_light::carried(&[(-200.0, 200.0), (200.0, 200.0), (-200.0, -200.0), (200.0, -200.0)].map(|(x, y)| Vec3::new(x, y, -100.0)), Vec3::ZERO, &mut pictures);
		assert_eq!(taken(&pictures, &lights, &[0], Vec3::ZERO), [90.0, 180.0], "the view's own and one past the particle left out");
		assert!(taken(&[], &lights, &[0], Vec3::ZERO).is_empty(), "no lit particle in view");
		assert!(taken(&pictures, &lights, &[0], Vec3::Y * 1000.0).is_empty(), "past the voxels' reach of the camera");
		assert_eq!(taken(&pictures, &vec![lights[2]; 600], &[], Vec3::ZERO).len(), 64);
		// two lights beside the view that don't reach it, between a particle far off and one near
		let square = |z: f32, half: f32| {
			let mut pictures = Vec::new();
			let _ = in_light::carried(&[(-half, half), (half, half), (-half, -half), (half, -half)].map(|(x, y)| Vec3::new(x, y, z)), Vec3::ZERO, &mut pictures);
			pictures
		};
		let beside = |x: f32, z: f32| crate::render::in_light::LightData { position: [x, 0.0, z, 0.0], ..light(0.0) };
		let lights = [beside(60.0, -10.0), beside(0.0, 23.0)];
		let far = [square(-100.0, 90.0), square(-20.0, 1.0)].concat();
		assert!(taken(&far, &lights, &[], Vec3::ZERO).is_empty(), "both particles read their light in the view");
		assert_eq!(taken(&[far, square(-2.0, 1.0)].concat(), &lights, &[], Vec3::ZERO), [0.0], "one 2 studs off reads it 4 behind the eye, where a light behind the camera reaches");
	}
