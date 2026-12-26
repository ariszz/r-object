	use super::*;
	use crate::render::fixture_state::{FixtureState, file_uri};
	use crate::scene::build::{ModelBuilder, PartSpec};
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{Content, Vector3};

	/// A renderer reading Roblox's built-in content from an empty folder, as on a machine without Studio or
	/// the Player (CI's): what a Roblox install would hold cannot load wherever the tests run.
	fn renderer(state: &std::path::Path) -> Renderer {
		renderer_on(crate::render::test_gpu(), state)
	}

	fn renderer_on(gpu: Arc<Gpu>, state: &std::path::Path) -> Renderer {
		let no_install = state.join("no-roblox-install");
		std::fs::create_dir_all(&no_install).unwrap();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, studio_content: Some(no_install), ..r_object_assets::AssetConfig::new(state) });
		Renderer::new(gpu, assets).expect("a renderer")
	}

	fn view(eye: [f32; 3]) -> ViewRequest {
		ViewRequest { width: 160, height: 96, camera: CameraSpec::LookAt { eye, target: [0.0, 1.0, 0.0], fov: 70.0 }, ..Default::default() }
	}

	/// A floor, a row of blocks, a mesh that cannot load (offline) and a decal whose image cannot load.
	fn scene() -> Scene {
		let mut model = ModelBuilder::new("Yard");
		let part = |name: &str, at: Vec3, size: Vec3| PartSpec { name: name.into(), cframe: Affine3A::from_translation(at), size, ..Default::default() };
		model.part(&part("Floor", Vec3::new(0.0, -0.5, 0.0), Vec3::new(40.0, 1.0, 40.0)));
		for index in 0..6 {
			model.part(&part(&format!("Block{index}"), Vec3::new(index as f32 * 4.0 - 10.0, 1.0, 2.0), Vec3::new(2.0, 2.0, 2.0)));
		}
		let broken = model.part(&PartSpec { class: "MeshPart", ..part("Broken", Vec3::new(4.0, 1.5, -4.0), Vec3::splat(3.0)) });
		model.set(broken, "MeshContent", Content::from_uri("rbxassetid://4040404"));
		model.set(broken, "InitialSize", Vector3::new(3.0, 3.0, 3.0));
		let signed = model.part(&part("Sign", Vec3::new(-4.0, 1.5, -4.0), Vec3::new(3.0, 3.0, 0.4)));
		model.child(signed, InstanceBuilder::new("Decal").with_property("TextureContent", Content::from_uri("rbxassetid://5050505")));
		crate::scene::extract::extract(&model.into_document())
	}

	/// A renderer that has drawn a plain floor. A process's first render does work once for every renderer
	/// after it (4 s on a desktop's software adapter), which the tests below would count against the 30 s
	/// their renders must follow each other within.
	fn warmed(state: &std::path::Path) -> Renderer {
		warmed_on(crate::render::test_gpu(), state)
	}

	fn warmed_on(gpu: Arc<Gpu>, state: &std::path::Path) -> Renderer {
		let renderer = renderer_on(gpu, state);
		let mut model = ModelBuilder::new("Warm");
		model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(40.0, 1.0, 40.0), ..Default::default() });
		renderer.render(&crate::scene::extract::extract(&model.into_document()), &[view([14.0, 9.0, -16.0])]).unwrap();
		renderer
	}

	/// A live view's frame the GPU has no room for (past R_OBJECT_GPU_ROOM_PERCENT of its budget) draws what fits, as a
	/// Roblox client goes on drawing: the mesh it could not load is left out, said among the frame's missing assets and
	/// counted, and the frames after it draw too. A render of the same scene, a batch's, still fails (the guard against
	/// a job taking the machine's memory), and so does a live frame under `R_OBJECT_LIVE_GPU_ROOM=fail`.
	#[test]
	fn a_live_frame_the_gpu_has_no_room_for_draws_what_fits() {
		let state = FixtureState::new("live-room");
		let renderer = warmed(state.path());
		let mesh = state.path().join("quad.mesh");
		std::fs::write(&mesh, super::vertex_colour_tests::quad_mesh([255; 4])).unwrap();
		let uri = file_uri(&mesh);
		let scene = |with_mesh: bool| {
			let mut model = ModelBuilder::new("Yard");
			let part = |name: &str, at: Vec3, size: Vec3| PartSpec { name: name.into(), cframe: Affine3A::from_translation(at), size, ..Default::default() };
			model.part(&part("Floor", Vec3::new(0.0, -0.5, 0.0), Vec3::new(40.0, 1.0, 40.0)));
			model.part(&part("Block", Vec3::new(-4.0, 1.0, 2.0), Vec3::new(2.0, 2.0, 2.0)));
			if with_mesh {
				let card = model.part(&PartSpec { class: "MeshPart", ..part("Card", Vec3::new(4.0, 2.0, 0.0), Vec3::new(4.0, 4.0, 0.2)) });
				model.set(card, "MeshContent", Content::from_uri(&uri));
				model.set(card, "InitialSize", Vector3::new(4.0, 4.0, 0.2));
			}
			crate::scene::extract::extract(&model.into_document())
		};
		let views = [view([0.0, 6.0, -14.0])];
		let kept = ClipKept::live();
		let (_, stats) = renderer.render_kept(&scene(false), &views, &kept).expect("a live frame with room");
		assert_eq!(stats.room_refused, 0);
		renderer.refuse_room_for_tests(true);
		let full = |reasons: &[String]| reasons.iter().any(|reason| reason.contains(GPU_FULL));
		let (images, stats) = renderer.render_kept(&scene(true), &views, &kept).expect("a live frame the GPU has no room for, drawn without what it refused");
		assert!(full(&stats.missing), "the refusal is said: {:?}", stats.missing);
		assert!(stats.room_refused > 0);
		assert!(images[0].texture.is_some() || !images[0].rgba.is_empty(), "the frame is drawn");
		renderer.render_kept(&scene(true), &views, &kept).expect("the frames after it draw too");
		let Err(error) = renderer.render(&scene(true), &views) else { panic!("a render the GPU has no room for fails") };
		assert!(format!("{error:#}").contains(GPU_FULL), "{error:#}");
		let failing = ClipKept::live().room_degrading(false);
		let Err(error) = renderer.render_kept(&scene(true), &views, &failing) else { panic!("R_OBJECT_LIVE_GPU_ROOM=fail: a live frame fails as before") };
		assert!(format!("{error:#}").contains(GPU_FULL), "{error:#}");
		renderer.refuse_room_for_tests(false);
	}

	fn assert_fresh(state: &std::path::Path, scene: &Scene, views: &[ViewRequest], (images, missing): (&[ViewImage], &[String]), label: &str) {
		let (fresh, stats) = renderer(state).render(scene, views).unwrap();
		assert!(images.iter().zip(&fresh).all(|(image, fresh)| image.rgba == fresh.rgba), "{label}: other pixels than a fresh renderer's");
		assert_eq!(missing, stats.missing, "{label}: other failures than a fresh renderer reports");
	}

	/// A scene drawn again from another camera takes its preparation from the render before, also when
	/// some of its loads failed (reported again, as a fresh preparation reports them; until they are
	/// retried: prepared::retry_tests), and an edited one from its second preparation on; every render
	/// draws and reports what a fresh renderer does.
	///
	/// The renders follow each other and are compared with fresh renderers' after: the preparation stands
	/// for a fresh one only until the failed loads are retried, 30 s after the first render met them, and a
	/// renderer takes longer than that to start on CI's software adapter (its pipelines are compiled on the
	/// CPU), so one started between two renders had the second prepare the scene again.
	#[test]
	fn a_scene_drawn_from_a_moving_camera_reuses_its_preparation_through_failed_loads() {
		let state = FixtureState::new("camera-reuse");
		let renderer = warmed(state.path());
		let scene = scene();
		let mut edited = scene.clone();
		Arc::make_mut(&mut edited.parts[2]).cframe.translation.y += 1.5;
		let mut drawn = Vec::new();
		let started = std::time::Instant::now();
		let first_views = vec![view([14.0, 9.0, -16.0])];
		let (first, first_stats) = renderer.render(&scene, &first_views).unwrap();
		assert!(!first_stats.geometry_reused);
		assert!(first_stats.missing.iter().any(|reason| reason.contains("4040404")) && first_stats.missing.iter().any(|reason| reason.contains("5050505")), "the failed loads: {:?}", first_stats.missing);
		drawn.push((&scene, first_views, (first, first_stats.missing.clone()), "the first render".to_string()));
		for (index, eye) in [[-12.0, 7.0, -18.0], [0.0, 14.0, -20.0], [18.0, 5.0, 6.0]].into_iter().enumerate() {
			let views = vec![view(eye), view([eye[2], eye[1], eye[0]])];
			let (images, stats) = renderer.render(&scene, &views).unwrap();
			assert!(stats.geometry_reused, "camera {index}: the preparation kept from the render before ({:.1} s after the first)", started.elapsed().as_secs_f32());
			assert_eq!(stats.missing, first_stats.missing, "camera {index}: the same failures reported");
			drawn.push((&scene, views, (images, stats.missing), format!("camera {index}")));
		}
		// an edited scene is prepared again, then kept once it is drawn again unchanged (its failed parts
		// are prepared anew each time it is prepared, which made it a moving scene for good)
		let mut reused = Vec::new();
		for (index, eye) in [[10.0, 9.0, -14.0], [-9.0, 9.0, -14.0], [0.0, 12.0, -18.0], [6.0, 6.0, -12.0]].into_iter().enumerate() {
			let views = vec![view(eye)];
			let (images, stats) = renderer.render(&edited, &views).unwrap();
			assert_eq!(stats.missing, first_stats.missing);
			reused.push(stats.geometry_reused);
			drawn.push((&edited, views, (images, stats.missing), format!("the edited scene, render {index}")));
		}
		assert_eq!(reused, [false, false, true, true], "the edited scene kept from its second preparation ({:.1} s after the first render)", started.elapsed().as_secs_f32());
		for (scene, views, (images, missing), label) in &drawn {
			assert_fresh(state.path(), scene, views, (images, missing), label);
		}
	}

	/// A render reports each failed load once, however many views it draws. Each view loads the sun's
	/// texture for itself.
	#[test]
	fn a_render_reports_each_failure_once_however_many_views_it_draws() {
		let state = FixtureState::new("failures-once");
		let renderer = renderer(state.path());
		let mut scene = scene();
		scene.environment.sky = Some(crate::scene::environment::Sky { sun_texture: "rbxasset://sky/no-such-sun.jpg".into(), ..Default::default() });
		let views = [[14.0, 9.0, -16.0], [-12.0, 7.0, -18.0], [0.0, 14.0, -20.0]].map(view);
		let (_, three) = renderer.render(&scene, &views).unwrap();
		let sun = three.missing.iter().filter(|reason| reason.contains("sky/no-such-sun.jpg")).count();
		assert_eq!(sun, 1, "the sun's texture reported missing once: {:?}", three.missing);
		let (_, one) = renderer.render(&scene, &views[..1]).unwrap();
		assert_eq!(three.missing, one.missing, "three views report what one does");
	}

	/// Shadowed local lights' maps take their layers in the scene's order, so cameras that reach the
	/// same lights draw with the same maps whichever is nearest; they draw what a fresh renderer draws.
	///
	/// The renders follow each other and are compared with fresh renderers' after: maps are kept once seen
	/// twice within 30 s, which a renderer started between the two renders outlasted on CI.
	///
	/// A PointLight's shadow is blurred by its size on the picture ([`point_shadow_spread`]), so two cameras share its maps
	/// only where they see it at the same step: the lamps reach 30 studs, which both cameras see between half and 1.5 times
	/// the half height of their view (0.60, 0.78 and 1.08). At 16 each saw its nearest lamp past a half and the other two
	/// under it, so the two outer lamps took other steps from each camera and each camera's maps were its own.
	#[test]
	fn cameras_reaching_the_same_lights_share_their_shadow_maps() {
		let state = FixtureState::new("camera-shadows");
		let renderer = warmed(state.path());
		let mut model = ModelBuilder::new("Hall");
		let part = |name: &str, at: Vec3, size: Vec3| PartSpec { name: name.into(), cframe: Affine3A::from_translation(at), size, ..Default::default() };
		model.part(&part("Floor", Vec3::new(0.0, -0.5, 0.0), Vec3::new(60.0, 1.0, 30.0)));
		for (index, x) in [-20.0f32, 0.0, 20.0].into_iter().enumerate() {
			model.part(&part(&format!("Pillar{index}"), Vec3::new(x + 3.0, 2.0, 2.0), Vec3::new(1.0, 4.0, 1.0)));
			let lamp = model.part(&PartSpec { cast_shadow: false, ..part(&format!("Lamp{index}"), Vec3::new(x, 6.0, 0.0), Vec3::splat(0.5)) });
			model.child(lamp, InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 30.0f32).with_property("Brightness", 3.0f32));
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		// no sun: its cascades follow the camera
		scene.environment.global_shadows = false;
		scene.environment.clock_time = 0.0;
		let (left, right) = (view([-45.0, 14.0, -30.0]), view([45.0, 14.0, -30.0]));
		let mut drawn = Vec::new();
		for (round, request) in [&left, &right, &left, &right].into_iter().enumerate() {
			let (images, stats) = renderer.render(&scene, std::slice::from_ref(request)).unwrap();
			if round == 1 {
				assert_eq!(renderer.shadows.stats().0, 1, "the second camera's maps are the first's, kept once seen twice");
			}
			drawn.push((request, (images, stats.missing)));
		}
		for (round, (request, (images, missing))) in drawn.iter().enumerate() {
			assert_fresh(state.path(), &scene, std::slice::from_ref(*request), (images, missing), &format!("render {round}"));
		}
	}

	/// Direct renderer wiring: `load_mesh` on an offline view must isolate its failure from the shared online cache.
	#[test]
	fn offline_load_mesh_does_not_poison_online_failure_cache() {
		let state = FixtureState::new("offline-mesh-wiring");
		let gpu = crate::render::test_gpu();
		let config = r_object_assets::AssetConfig { offline: false, store: None, studio_content: Some(state.path().join("no-studio")), ..r_object_assets::AssetConfig::new(state.path()) };
		let online_assets = r_object_assets::Assets::new(config);
		let online = Renderer::new(gpu, online_assets.clone()).expect("a renderer");
		let offline = online.with_assets(online_assets.with_offline(true));
		assert!(offline.load_mesh("rbxassetid://8080808").is_err());
		assert_eq!(online.meshes.failures_for(false), (None, 0), "offline load_mesh miss poisoned online failure cache");
		assert!(online.meshes.failures_for(true).0.is_some(), "offline load_mesh miss should be remembered for offline callers");
	}

	/// An offline fallback (a `SurfaceAppearance.TexturePack` that isn't cached, reported in `stats.missing`) must neither publish shared `PreparedPart`s nor cache a
	/// non-`offline_only` `PreparedGeometry`, while still letting repeat offline views reuse it.
	#[test]
	fn silent_offline_pack_fallback_does_not_poison_online_preparations() {
		let state = FixtureState::new("silent-pack-fallback");
		let gpu = crate::render::test_gpu();
		let config = r_object_assets::AssetConfig { offline: false, store: None, studio_content: Some(state.path().join("no-studio")), ..r_object_assets::AssetConfig::new(state.path()) };
		let online_assets = r_object_assets::Assets::new(config);
		let online = Renderer::new(gpu, online_assets.clone()).expect("a renderer");
		let offline = online.with_assets(online_assets.with_offline(true));
		let mut model = ModelBuilder::new("SilentPack");
		model.part(&PartSpec { name: "Block".into(), size: Vec3::splat(4.0), ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		Arc::make_mut(&mut scene.parts[0]).surface_appearance = Some(crate::scene::SurfaceAppearance { texture_pack: Some("rbxassetid://9090909".into()), emissive_strength: 0.0, ..Default::default() });
		let request = view([8.0, 6.0, -10.0]);
		let (_, first) = offline.render(&scene, std::slice::from_ref(&request)).unwrap();
		assert!(first.missing.iter().any(|m| m.contains("9090909")), "the pack reported: {:?}", first.missing);
		let key = super::scene_key(&scene).unwrap();
		assert!(online.preparations.get(&key, online.dropped_failures(false), false).is_none(), "silent offline pack fallback poisoned online Preparations");
		assert_eq!(online.preparations.part_stats().0, 0, "silent offline pack fallback published shared PreparedParts");
		let (_, second) = offline.render(&scene, std::slice::from_ref(&request)).unwrap();
		assert!(second.geometry_reused, "offline view should still reuse its isolated offline_only preparation");
	}

	/// A clip frame prepared on an offline view that hit a fallback (an uncached `TexturePack`, reported) must NOT mark its parts reusable in `ClipKept`, so
	/// subsequent frames re-prepare instead of carrying the fallback forward.
	#[test]
	fn silent_offline_pack_fallback_is_not_reusable_across_clip_frames() {
		let state = FixtureState::new("silent-pack-clip-reusable");
		let gpu = crate::render::test_gpu();
		let config = r_object_assets::AssetConfig { offline: false, store: None, studio_content: Some(state.path().join("no-studio")), ..r_object_assets::AssetConfig::new(state.path()) };
		let online_assets = r_object_assets::Assets::new(config);
		let online = Renderer::new(gpu, online_assets.clone()).expect("a renderer");
		let offline = online.with_assets(online_assets.with_offline(true));
		let build_scene = |mover_x: f32| {
			let mut model = ModelBuilder::new("SilentPackClip");
			model.part(&PartSpec { name: "Block".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, 0.0)), size: Vec3::splat(4.0), ..Default::default() });
			model.part(&PartSpec { name: "Mover".into(), cframe: Affine3A::from_translation(Vec3::new(mover_x, 2.0, 0.0)), size: Vec3::splat(2.0), ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			Arc::make_mut(&mut scene.parts[0]).surface_appearance = Some(crate::scene::SurfaceAppearance { texture_pack: Some("rbxassetid://9090910".into()), emissive_strength: 0.0, ..Default::default() });
			scene
		};
		let request = view([8.0, 6.0, -14.0]);
		let kept = super::ClipKept::new();
		let scene0 = build_scene(0.0);
		let sky0 = offline.prepare_environment(&scene0);
		let (mut views0, mut stats0) = offline.submit_frame(&scene0, std::slice::from_ref(&request), sky0, None, Default::default(), None, Some((&kept, false))).unwrap();
		views0.pop().unwrap().finish(&mut stats0).unwrap();
		assert!(stats0.missing.iter().any(|m| m.contains("9090910")), "the pack reported: {:?}", stats0.missing);
		let key0 = super::scene_key(&scene0).unwrap();
		let flags = vec![0u8; scene0.parts.len()];
		assert!(
			!kept.geometry.last.lock().as_ref().expect("clip keeps last frame").same_part(0, &key0, &flags, true),
			"silent offline fallback part must not be marked reusable in ClipKept"
		);
		// Frame 1 moves part 1 while part 0 stays identical: because part 0 was not marked reusable,
		// all parts are prepared anew (`moving == false`), not patched from frame 0's fallback.
		let scene1 = build_scene(5.0);
		let sky1 = offline.prepare_environment(&scene1);
		let (mut views1, mut stats1) = offline.submit_frame(&scene1, std::slice::from_ref(&request), sky1, None, Default::default(), None, Some((&kept, false))).unwrap();
		views1.pop().unwrap().finish(&mut stats1).unwrap();
		assert!(
			!kept.geometry.last.lock().as_ref().expect("clip keeps last frame").moving,
			"frame 1 reused silent-fallback part 0 from ClipKept instead of re-preparing it"
		);
	}

	/// Many parts sharing an unavailable offline SurfaceAppearance texture check that texture once per
	/// prepare batch rather than once per part, while reporting every part's flat-grey fallback in order.
	#[test]
	fn offline_playable_deduplicates_failed_surface_appearance_checks() {
		let state = FixtureState::new("offline-playable-dedup");
		let config = r_object_assets::AssetConfig { offline: false, store: None, studio_content: Some(state.path().join("no-studio")), ..r_object_assets::AssetConfig::new(state.path()) };
		let online_assets = r_object_assets::Assets::new(config);
		let online = Renderer::new(crate::render::test_gpu(), online_assets.clone()).expect("a renderer");
		let renderer = online.with_assets(online_assets.with_offline(true));
		let make_scene = |count: usize| {
			let mut model = ModelBuilder::new("Grass");
			for i in 0..count {
				model.part(&PartSpec { name: format!("Card{i}"), cframe: Affine3A::from_translation(Vec3::new(i as f32 * 0.5, 1.0, 0.0)), size: Vec3::splat(1.0), ..Default::default() });
			}
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.play = true;
			for part in &mut scene.parts {
				let p = Arc::make_mut(part);
				p.surfaces = [0; 6];
				p.surface_appearance = Some(crate::scene::SurfaceAppearance {
					color_map: Some("rbxassetid://86255662727309".into()),
					metalness_map: Some("rbxassetid://86255662727310".into()),
					color: Vec3::new(0.4, 0.8, 0.3),
					emissive_strength: 0.0,
					..Default::default()
				});
			}
			scene
		};
		let request = view([10.0, 6.0, -14.0]);
		// Warm sky/default textures once, then measure an empty render's baseline hits/misses
		let _ = renderer.render(&make_scene(0), std::slice::from_ref(&request)).unwrap();
		let empty_hits_0 = renderer.textures.hits.load(std::sync::atomic::Ordering::Relaxed);
		let _ = renderer.render(&make_scene(0), std::slice::from_ref(&request)).unwrap();
		let empty_hits = renderer.textures.hits.load(std::sync::atomic::Ordering::Relaxed) - empty_hits_0;

		let misses_before = renderer.textures.misses.load(std::sync::atomic::Ordering::Relaxed);
		let hits_before = renderer.textures.hits.load(std::sync::atomic::Ordering::Relaxed);
		let (_img40, stats40) = renderer.render(&make_scene(40), std::slice::from_ref(&request)).unwrap();
		let misses_40 = renderer.textures.misses.load(std::sync::atomic::Ordering::Relaxed) - misses_before;
		let hits_40 = renderer.textures.hits.load(std::sync::atomic::Ordering::Relaxed) - hits_before - empty_hits;
		assert_eq!(misses_40, 1, "40 cards sharing a missing appearance must probe the first failed texture once (got {misses_40} misses)");
		assert_eq!(hits_40, 0, "40 cards sharing a missing appearance must not repeat texture cache lookups per card (got {hits_40} hits)");
		let fallback_msgs: Vec<&String> = stats40.missing.iter().filter(|m| m.contains("SurfaceAppearance cannot be generated")).collect();
		assert_eq!(fallback_msgs.len(), 40, "every card must still report its fallback");
		assert!(fallback_msgs[0].contains("Card0") && fallback_msgs[39].contains("Card39"));
	}

	/// `fit_vram_with` relieves idle caches whenever measured adapter-wide free VRAM falls below
	/// `GPU_HEADROOM_PERCENT` (even when this process's Vulkan budget still looks ample or is absent),
	/// keeps caches under healthy headroom, and never changes rendered pixels or blocks a solo draw.
	#[test]
	fn fit_vram_relieves_idle_caches_on_adapter_free_headroom_and_preserves_pixels() {
		const GIB: u64 = 1 << 30;
		let state = FixtureState::new("fit-vram-headroom");
		// (a device of its own: it counts the targets kept, which the renderers on one device share)
		let renderer = warmed_on(Arc::new(Gpu::new().expect("a GPU (or the software adapter)")), state.path());
		let scene = scene();
		let request = view([14.0, 9.0, -16.0]);
		let gate = crate::budget::GpuGate::default();
		let (before, _) = renderer.render_gated(&scene, std::slice::from_ref(&request), Some(&gate)).unwrap();
		let prep_before = renderer.preparations.stats().0;
		let reuse_before = renderer.reuse.stats().0;
		assert!(prep_before > 0 && reuse_before > 0, "render must populate idle caches (prep={prep_before}, reuse={reuse_before})");

		let ample_vram = Some(super::gpu::Vram { usage: GIB, budget: 16 * GIB, ..Default::default() });
		let healthy_free = Some(crate::budget::GpuFree { free: 10 * GIB, total: 16 * GIB });
		let low_free = Some(crate::budget::GpuFree { free: 512 << 20, total: 16 * GIB });

		// Healthy adapter headroom and ample budget keep idle caches warm.
		assert_eq!(renderer.fit_vram_with(ample_vram, healthy_free), ample_vram);
		assert_eq!(renderer.preparations.stats().0, prep_before, "healthy headroom must not evict preparations");
		assert_eq!(renderer.reuse.stats().0, reuse_before, "healthy headroom must not evict reused targets");

		// Low adapter-wide free VRAM (< 10% headroom) relieves idle caches even while process budget usage is low.
		assert_eq!(renderer.fit_vram_with(ample_vram, low_free), ample_vram);
		assert_eq!(renderer.preparations.stats().0, 0, "low adapter free VRAM must relieve idle preparations");
		assert_eq!(renderer.reuse.stats().0, 0, "low adapter free VRAM must relieve unheld targets");

		// Next gated render draws byte-identical pixels without waiting and repopulates caches.
		let (after, _) = renderer.render_gated(&scene, std::slice::from_ref(&request), Some(&gate)).unwrap();
		assert_eq!(before[0].rgba, after[0].rgba, "cache relief must not change rendered pixels");
		assert_eq!(gate.status()["waited"], 0, "solo draw must never wait after cache relief");
		assert!(renderer.preparations.stats().0 > 0 && renderer.reuse.stats().0 > 0);

		// Works even without VK_EXT_memory_budget (`vram == None`) when adapter counter shows low free VRAM.
		assert_eq!(renderer.fit_vram_with(None, low_free), None);
		assert_eq!(renderer.preparations.stats().0, 0, "adapter free relief must still run when vram budget is None");
		assert_eq!(renderer.reuse.stats().0, 0);

		// Process VRAM budget threshold (> 85% usage) still relieves when adapter counter is absent.
		let _ = renderer.render_gated(&scene, std::slice::from_ref(&request), Some(&gate)).unwrap();
		assert!(renderer.preparations.stats().0 > 0);
		let high_vram = Some(super::gpu::Vram { usage: 15 * GIB, budget: 16 * GIB, ..Default::default() });
		assert_eq!(renderer.fit_vram_with(high_vram, None), high_vram);
		assert_eq!(renderer.preparations.stats().0, 0, "process budget over 85% must still relieve idle caches");

	}

	/// Deterministic A -> B -> A race tests (zero sleeps):
	/// 1. File moves A -> B between `load_texture`'s snapshot and `std::fs::read`, then returns to A.
	/// 2. File moves A -> B between `SceneKey` (`prepare_environment`) and `load_texture` (`render_with`),
	///    then returns to A.
	///
	/// In both cases, what is kept under A's key must never be B, so the final render on A draws A.
	#[test]
	fn a_to_b_to_a_during_render_never_caches_b_under_a() {
		let state = FixtureState::new("race-render");
		let tex = state.path().join("tex.png");
		let red_png = {
			let p = state.path().join("red.png");
			crate::output::write_png(&p, 8, 8, &[235, 30, 30, 255].repeat(64), true).unwrap();
			std::fs::read(&p).unwrap()
		};
		let blue_png = {
			let p = state.path().join("blue.png");
			crate::output::write_png(&p, 8, 8, &[30, 60, 235, 255].repeat(64), true).unwrap();
			std::fs::read(&p).unwrap()
		};
		std::fs::write(&tex, &red_png).unwrap();
		let tex_uri = file_uri(&tex);
		let mut model = ModelBuilder::new("RacePanel");
		model.part(&PartSpec { name: "Panel".into(), size: Vec3::new(6.0, 6.0, 1.0), color: [255, 255, 255], ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		Arc::make_mut(&mut scene.parts[0]).surface_appearance = Some(crate::scene::SurfaceAppearance { color_map: Some(tex_uri), emissive_strength: 0.0, ..Default::default() });
		let request = ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -8.0], target: [0.0; 3], fov: 50.0 }, ..Default::default() };

		// Capture clean reference renders for A (red) and B (blue).
		let ref_renderer = renderer(&state.path().join("ref"));
		let (want_red, _) = ref_renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		std::fs::write(&tex, &blue_png).unwrap();
		let (want_blue, _) = ref_renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		assert_ne!(want_red[0].rgba, want_blue[0].rgba, "red and blue reference renders must differ");
		drop(ref_renderer);

		// Case 1: A -> B right after `load_texture`'s snapshot and before `std::fs::read`, then back to A.
		let r1 = renderer(&state.path().join("case1"));
		std::fs::write(&tex, &red_png).unwrap();
		let hook_tex = tex.clone();
		let hook_blue = blue_png.clone();
		super::set_test_read_hook(tex.clone(), move || {
			std::fs::write(&hook_tex, &hook_blue).unwrap();
		});
		let (during1, _) = r1.render(&scene, std::slice::from_ref(&request)).unwrap();
		assert_eq!(during1[0].rgba, want_blue[0].rgba, "case 1: hook should have swapped file to B before read");
		std::fs::write(&tex, &red_png).unwrap();
		let (after1, stats1) = r1.render(&scene, std::slice::from_ref(&request)).unwrap();
		assert!(!stats1.geometry_reused, "case 1: moving render must not have been kept in Preparations");
		assert_eq!(after1[0].rgba, want_red[0].rgba, "case 1: returning to A must draw A, not cached B");
		drop(r1);

		// Case 2: A -> B between `SceneKey` (`prepare_environment`) and `load_texture` (`render_with`),
		// then back to A (even though `load_texture` cleanly read B with a valid stamp for B!).
		let r2 = renderer(&state.path().join("case2"));
		std::fs::write(&tex, &red_png).unwrap();
		let sky_keyed_at_a = r2.prepare_environment(&scene);
		std::fs::write(&tex, &blue_png).unwrap();
		let (during2, _) = r2.render_with(&scene, std::slice::from_ref(&request), sky_keyed_at_a).unwrap();
		assert_eq!(during2[0].rgba, want_blue[0].rgba, "case 2: render saw B during load_texture");
		std::fs::write(&tex, &red_png).unwrap();
		let (after2, stats2) = r2.render(&scene, std::slice::from_ref(&request)).unwrap();
		assert!(!stats2.geometry_reused, "case 2: mismatched SceneKey(A) + texture(B) must not be kept in Preparations");
		assert_eq!(after2[0].rgba, want_red[0].rgba, "case 2: returning to A must draw A, not cached B");
	}

	/// Deterministic A -> B -> A race test on `load_mesh` (zero sleeps): a local mesh that moves
	/// between snapshot and read is never kept in `Renderer::meshes` under A's key.
	#[test]
	fn a_to_b_to_a_on_local_mesh_never_caches_b_under_a() {
		let state = FixtureState::new("race-mesh");
		let mesh_bytes = |extent: f32| -> Vec<u8> {
			format!("version 1.01\n1\n[0,0,0][0,0,1][0,0,0][{extent},0,0][0,0,1][1,0,0][0,{extent},0][0,0,1][0,1,0]\n").into_bytes()
		};
		let mesh_a = mesh_bytes(1.0);
		let mesh_b = mesh_bytes(5.0);
		let path = state.path().join("shape.mesh");
		std::fs::write(&path, &mesh_a).unwrap();
		let uri = file_uri(&path);

		let r = renderer(&state.path().join("state"));
		let hook_path = path.clone();
		let hook_b = mesh_b.clone();
		super::set_test_read_hook(path.clone(), move || {
			std::fs::write(&hook_path, &hook_b).unwrap();
		});
		let during = r.load_mesh(&uri).unwrap();
		assert!((during.bounds.1.x - 5.0).abs() < 1e-3, "hook should have swapped mesh to B (bounds.x=5)");
		assert_eq!(during.proof, super::resources::StampProof::Moved, "moving mesh must be marked Moved");
		std::fs::write(&path, &mesh_a).unwrap();
		let after = r.load_mesh(&uri).unwrap();
		assert!((after.bounds.1.x - 1.0).abs() < 1e-3, "returning to A must load A (bounds.x=1), not cached B");
		assert!(matches!(after.proof, super::resources::StampProof::Proven(_)), "settled load of A must be Proven");
	}

	/// Guards stamping the local asset URI in `Renderer::load_union`: rewriting a local CSGMDL union
	/// under the same path must reload it instead of serving the cached earlier union geometry.
	#[test]
	fn rewriting_local_union_reloads_union_mesh() {
		let csgmdl_v2 = |extent_x: f32| super::documented_tests::one_face_union([Vec3::ZERO, Vec3::new(extent_x, 0.0, 0.0), Vec3::new(extent_x, 1.0, 0.0), Vec3::new(0.0, 1.0, 0.0)], Vec3::Z);
		let state = FixtureState::new("union-stamp");
		let path = state.path().join("part.csg");
		let uri = file_uri(&path);
		let r = renderer(&state.path().join("state"));

		std::fs::write(&path, csgmdl_v2(1.0)).unwrap();
		let first = r.load_union(Some(&uri), None, 0.0).unwrap();
		assert!((first.bounds.1.x - 1.0).abs() < 1e-3, "first union bounds {:?}", first.bounds);

		std::fs::write(&path, csgmdl_v2(5.0)).unwrap();
		let second = r.load_union(Some(&uri), None, 0.0).unwrap();
		assert!((second.bounds.1.x - 5.0).abs() < 1e-3, "rewriting local union must reload geometry, got {:?}", second.bounds);
	}

	/// Guards stamping the local URI in `Renderer::texture_pack`: rewriting a local texture-pack XML
	/// under the same path must reload its map references instead of returning the cached pack.
	#[test]
	fn rewriting_local_texture_pack_reloads_pack() {
		let state = FixtureState::new("pack-stamp");
		let path = state.path().join("pack.xml");
		let uri = file_uri(&path);
		let r = renderer(&state.path().join("state"));

		std::fs::write(&path, b"<roblox><texturepack_version>2</texturepack_version><color>111111</color></roblox>").unwrap();
		let first = r.texture_pack(&uri).unwrap();
		assert_eq!(first.color.as_deref(), Some("rbxassetid://111111"));

		std::fs::write(&path, b"<roblox><texturepack_version>2</texturepack_version><color>222222</color></roblox>").unwrap();
		let second = r.texture_pack(&uri).unwrap();
		assert_eq!(second.color.as_deref(), Some("rbxassetid://222222"), "rewriting local texture pack must reload it");
	}

	/// Guards stamping local skybox face URIs in `Renderer::environment`: rewriting a local skybox face
	/// PNG must invalidate `self.skies` and `self.environments` and render the new sky colour.
	#[test]
	fn rewriting_local_skybox_face_reloads_sky_environment() {
		let state = FixtureState::new("sky-stamp");
		let make_png = |name: &str, rgba: [u8; 4]| -> Vec<u8> {
			let p = state.path().join(name);
			crate::output::write_png(&p, 8, 8, &rgba.repeat(64), true).unwrap();
			std::fs::read(&p).unwrap()
		};
		let red = make_png("red.png", [235, 30, 30, 255]);
		let blue = make_png("blue.png", [30, 50, 235, 255]);
		let faces: [std::path::PathBuf; 6] = std::array::from_fn(|i| state.path().join(format!("face_{i}.png")));
		for p in &faces {
			std::fs::write(p, &red).unwrap();
		}
		let skybox: [String; 6] = std::array::from_fn(|i| file_uri(&faces[i]));
		let mut scene = crate::scene::Scene::default();
		scene.environment.sky = Some(crate::scene::environment::Sky { skybox, celestial_bodies_shown: false, ..Default::default() });
		let request = ViewRequest { width: 32, height: 32, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -5.0], target: [0.0; 3], fov: 60.0 }, background: Background::Sky, bloom: false, ..Default::default() };

		let r = renderer(&state.path().join("state"));
		let (first, _) = r.render(&scene, std::slice::from_ref(&request)).unwrap();
		let mid = |rgba: &[u8]| {
			let i = ((16 * 32 + 16) * 4) as usize;
			(rgba[i] as i32, rgba[i + 1] as i32, rgba[i + 2] as i32)
		};
		let (r1, _, b1) = mid(&first[0].rgba);
		assert!(r1 > b1 + 40, "initial skybox should be red, got {r1},{b1}");

		for p in &faces {
			std::fs::write(p, &blue).unwrap();
		}
		let (second, _) = r.render(&scene, std::slice::from_ref(&request)).unwrap();
		let (r2, _, b2) = mid(&second[0].rgba);
		assert!(b2 > r2 + 40, "rewritten local skybox faces must redraw blue, got {r2},{b2}");
	}
