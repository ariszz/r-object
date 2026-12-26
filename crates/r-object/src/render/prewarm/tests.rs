	use crate::render::fixture_state::FixtureState;
	use glam::{Affine3A, Vec3};

	use super::*;
	use crate::render::camera::CameraSpec;
	use crate::render::gpu::{Gpu, GpuAdapter};
	use crate::render::{ClipKept, Renderer, ViewRequest};

	#[test]
	fn cpu_prewarm_produces_pixel_identical_render() {
		let state = FixtureState::new("cpu-prewarm");
		let mut model = crate::scene::build::ModelBuilder::new("PrewarmScene");
		model.part(&crate::scene::build::PartSpec {
			name: "Floor".into(),
			cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)),
			size: Vec3::new(40.0, 1.0, 40.0),
			color: [166, 173, 184],
			..Default::default()
		});
		model.part(&crate::scene::build::PartSpec {
			name: "Pillar".into(),
			cframe: Affine3A::from_translation(Vec3::new(-3.0, 3.0, 2.0)),
			size: Vec3::new(2.0, 6.0, 2.0),
			color: [217, 89, 64],
			..Default::default()
		});
		model.part(&crate::scene::build::PartSpec {
			name: "Arch".into(),
			cframe: Affine3A::from_translation(Vec3::new(2.5, 2.0, 1.0)),
			size: Vec3::new(4.0, 4.0, 4.0),
			color: [64, 140, 217],
			..Default::default()
		});
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.environment.global_shadows = true;
		let request = ViewRequest {
			width: 256,
			height: 144,
			camera: CameraSpec::LookAt { eye: [0.0, 6.0, -14.0], target: [0.0, 2.0, 1.0], fov: 70.0 },
			..Default::default()
		};
		let views = std::slice::from_ref(&request);
		let make_assets = || r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let gpu = crate::render::test_gpu();

		let cold = Renderer::new(gpu.clone(), make_assets()).expect("cold renderer");
		let kept_cold = ClipKept::live();
		let (cold_images, _) = cold.render_kept(&scene, views, &kept_cold).expect("cold render");

		let prewarm = CpuPrewarm::build(&scene, views, &make_assets(), gpu.supports_bc());
		assert!(prewarm.stats().has_light_grid, "GlobalShadows scene must prewarm light grid");
		let warm = Renderer::new_with_prewarm(gpu.clone(), make_assets(), Some(prewarm)).expect("warm renderer");
		warm.prewarm_live_pipelines(request.msaa);
		let kept_warm = ClipKept::live();
		let (warm_images, _) = warm.render_kept(&scene, views, &kept_warm).expect("warm render");

		assert!(warm.prewarm.light_grid.lock().is_none(), "resident_grid must consume prewarmed LightGrid on frame 0");
		assert_eq!(cold_images[0].rgba, warm_images[0].rgba, "frame 0: prewarmed + parallel-PSO render must match cold render pixel-for-pixel");

		// Frame 1: unchanged fillers (hits detail-less LiveGrid key cache with zero rebuild)
		let (cold_f1, _) = cold.render_kept(&scene, views, &kept_cold).expect("cold render f1");
		let (warm_f1, _) = warm.render_kept(&scene, views, &kept_warm).expect("warm render f1");
		assert_eq!(cold_f1[0].rgba, warm_f1[0].rgba, "frame 1: detail-less prewarmed light grid key hit must match cold render pixel-for-pixel");

		// Frame 2: move a light-grid filler so LiveGrid lazily rebuilds full incremental Detail
		let mut moved = scene.clone();
		let mut pillar = (*moved.parts[1]).clone();
		pillar.cframe = Affine3A::from_translation(Vec3::new(1.0, 3.0, 2.0));
		moved.parts[1] = Arc::new(pillar);
		let (cold_f2, _) = cold.render_kept(&moved, views, &kept_cold).expect("cold render f2");
		let (warm_f2, _) = warm.render_kept(&moved, views, &kept_warm).expect("warm render f2");
		assert_eq!(cold_f2[0].rgba, warm_f2[0].rgba, "frame 2: lazy Detail rebuild on filler move must match cold render pixel-for-pixel");

		// Frame 3: move the filler again to verify incremental Detail updates work after lazy rebuild
		let mut moved2 = moved.clone();
		let mut pillar2 = (*moved2.parts[1]).clone();
		pillar2.cframe = Affine3A::from_translation(Vec3::new(2.0, 3.0, 2.0));
		moved2.parts[1] = Arc::new(pillar2);
		let (cold_f3, _) = cold.render_kept(&moved2, views, &kept_cold).expect("cold render f3");
		let (warm_f3, _) = warm.render_kept(&moved2, views, &kept_warm).expect("warm render f3");
		assert_eq!(cold_f3[0].rgba, warm_f3[0].rgba, "frame 3: incremental update after lazy Detail rebuild must match cold render pixel-for-pixel");
	}

	/// A dusk sky's maps prewarmed draw what they draw made cold: the sky mirrored, which is dimmer than the one drawn
	/// ([`environment::CubeImage::mirrored`]), and the one distant surfaces fade into through an Atmosphere.
	#[test]
	fn a_prewarmed_dusk_sky_is_mirrored_as_a_cold_one() {
		let state = FixtureState::new("cpu-prewarm-dusk");
		let content = state.path().join("content");
		std::fs::create_dir_all(content.join("textures")).unwrap();
		let texels: Vec<u8> = (0..64u32).flat_map(|texel| [90 + texel as u8, 140, 230 - texel as u8, 255]).collect();
		crate::output::write_png(&content.join("textures/dusk.png"), 8, 8, &texels, true).unwrap();
		let mut model = crate::scene::build::ModelBuilder::new("DuskScene");
		// (SmoothPlastic, which needs no texture; the near one black, so that what it shows is the sky it mirrors)
		for (name, at, color) in [("Near", Vec3::new(-3.0, 2.0, 0.0), [0; 3]), ("Far", Vec3::new(60.0, 10.0, 400.0), [255; 3])] {
			model.part(&crate::scene::build::PartSpec { name: name.into(), cframe: Affine3A::from_translation(at), size: Vec3::splat(at.z / 20.0 + 4.0), color, material: 272, ..Default::default() });
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.environment.clock_time = 18.0;
		scene.environment.environment_specular_scale = 1.0;
		scene.environment.sky = Some(crate::scene::environment::Sky { skybox: std::array::from_fn(|_| "rbxasset://textures/dusk.png".into()), celestial_bodies_shown: false, star_count: 0, ..Default::default() });
		scene.environment.atmosphere = Some(crate::scene::environment::Atmosphere { density: 0.4, offset: 0.0, color: Vec3::new(0.8, 0.7, 0.6), decay: Vec3::splat(0.4), glare: 0.0, haze: 1.0 });
		let request = ViewRequest { width: 256, height: 144, camera: CameraSpec::LookAt { eye: [0.0, 4.0, -14.0], target: [0.0, 3.0, 1.0], fov: 70.0 }, ..Default::default() };
		let views = std::slice::from_ref(&request);
		let make_assets = || r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, studio_content: Some(content.clone()), ..r_object_assets::AssetConfig::new(state.path()) });
		let gpu = crate::render::test_gpu();
		let cold = Renderer::new(gpu.clone(), make_assets()).expect("cold renderer");
		let (cold_images, stats) = cold.render_kept(&scene, views, &ClipKept::live()).expect("cold render");
		assert!(stats.missing.is_empty(), "{:?}", stats.missing);
		let prewarm = CpuPrewarm::build(&scene, views, &make_assets(), gpu.supports_bc());
		assert!(prewarm.stats().has_environment, "the dusk sky is prewarmed");
		let warm = Renderer::new_with_prewarm(gpu.clone(), make_assets(), Some(prewarm)).expect("warm renderer");
		let (warm_images, _) = warm.render_kept(&scene, views, &ClipKept::live()).expect("warm render");
		assert_eq!(cold_images[0].rgba, warm_images[0].rgba, "a prewarmed dusk sky must draw as a cold one, pixel for pixel");
	}

	#[test]
	fn adapter_read_pipeline_cache_and_on_adapter_with_cache() {
		let found = GpuAdapter::find().expect("adapter");
		let _supports_bc = found.supports_bc();
		let cached = Gpu::read_pipeline_cache(&found);
		let gpu = Gpu::on_adapter_with_cache(&found, cached.as_deref()).expect("device with preloaded cache");
		assert_eq!(gpu.supports_bc(), found.supports_bc());
	}
