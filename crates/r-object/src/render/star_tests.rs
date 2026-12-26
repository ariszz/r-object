	use super::*;
	use crate::render::fixture_state::FixtureState;

	/// Stars over a black skybox at midnight, seen straight up (notes/render.md "Stars"): drawn only
	/// with CelestialBodiesShown, about 0.6 · StarCount / 2π a steradian above the horizon, StarCount
	/// past 5,000 drawing 5,000's, none at noon.
	#[test]
	fn stars_are_drawn_at_night_with_the_celestial_bodies() {
		let state = FixtureState::new("star");
		let content = state.path().join("content");
		std::fs::create_dir_all(content.join("textures")).unwrap();
		crate::output::write_png(&content.join("textures").join("black.png"), 1, 1, &[0, 0, 0, 255], true).unwrap();
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(gpu, assets).expect("a renderer");
		let mut model = crate::scene::build::ModelBuilder::new("Plate");
		model.part(&crate::scene::build::PartSpec { name: "Plate".into(), cframe: glam::Affine3A::from_translation(Vec3::new(0.0, -500.0, 0.0)), size: Vec3::new(1.0, 1.0, 1.0), ..Default::default() });
		let world = crate::scene::extract::extract(&model.into_document());
		let size = 256u32;
		let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 10.0, 0.0], target: [0.0, 110.0, 0.01], fov: 90.0 }, background: Background::Sky, bloom: false, ..Default::default() };
		let lit = |clock_time: f32, shown: bool, star_count: i32| -> Vec<u8> {
			let mut scene = world.clone();
			scene.environment.clock_time = clock_time;
			scene.environment.sky = Some(crate::scene::environment::Sky {
				skybox: std::array::from_fn(|_| "rbxasset://textures/black.png".into()),
				celestial_bodies_shown: shown,
				sun_angular_size: 0.0,
				moon_angular_size: 0.0,
				star_count,
				..Default::default()
			});
			let (images, stats) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			assert!(stats.missing.is_empty(), "{:?}", stats.missing);
			let rgba = &images[0].rgba;
			(0..rgba.len()).step_by(4).map(|index| rgba[index].max(rgba[index + 1]).max(rgba[index + 2])).collect()
		};
		let count = |pixels: &[u8]| pixels.iter().filter(|&&value| value > 2).count();
		let night = lit(0.0, true, 3000);
		// 0.6 · 3000 / 2π stars a steradian over the view's 2.09 sr, most of them 2-3 pixels, the
		// faintest under 3 of 255
		let shown = count(&night);
		assert!((600..2400).contains(&shown), "{shown} star pixels at midnight");
		assert_eq!(count(&lit(0.0, false, 3000)), 0, "no stars without the celestial bodies");
		assert_eq!(count(&lit(0.0, true, 0)), 0, "none at StarCount 0");
		assert_eq!(count(&lit(12.0, true, 3000)), 0, "none at noon");
		let most = lit(0.0, true, 5000);
		assert_eq!(lit(0.0, true, 10000), most, "StarCount past 5,000 draws 5,000's");
		assert!(count(&most) as f32 > 1.4 * shown as f32, "5,000 stars over 3,000: {} against {shown}", count(&most));
		// at dawn twilight's, fewer and dimmer: fewer pixels over 2 of 255
		let dawn = count(&lit(5.5, true, 3000));
		assert!(dawn > 0 && dawn < shown, "{dawn} star pixels at 5.5 against {shown}");
	}

	#[test]
	fn star_light_follows_the_clock_the_suns_height_and_the_diffuse_scale() {
		use environment::star_light;
		// (the scene board's scenes: latitude, then ClockTimes with the night's stars, with twilight's and without any)
		let recorded: [(f32, [&[f32]; 3]); 6] = [
			(41.733, [&[0.0, 1.0, 3.0, 5.04, 5.1, 18.98, 19.0, 19.5, 23.9, -0.5], &[5.5, 5.8, 6.0, 6.3, 17.66, 17.9, 18.2, 18.5], &[6.5, 7.0, 12.0, 17.5]]),
			(-55.9, [&[], &[19.68], &[]]),
			(-86.9, [&[], &[19.73], &[]]),
			(-24.3, [&[19.44], &[], &[]]),
			(-40.1, [&[], &[], &[6.71]]),
			(-90.0, [&[], &[], &[8.0]]),
		];
		for (latitude, [night, twilight, none]) in recorded {
			for &clock in night {
				assert_eq!(star_light(clock, latitude, 1.0), (1.0, false), "night at {clock}, latitude {latitude}");
			}
			for &clock in twilight {
				assert_eq!(star_light(clock, latitude, 1.0), (1.0, true), "twilight at {clock}, latitude {latitude}");
			}
			for &clock in none {
				assert_eq!(star_light(clock, latitude, 1.0).0, 0.0, "none at {clock}, latitude {latitude}");
			}
		}
		assert!((star_light(0.0, 41.733, 0.0).0 - 0.89).abs() < 1e-6 && (star_light(0.0, 41.733, 0.5).0 - 0.945).abs() < 1e-6);
	}
