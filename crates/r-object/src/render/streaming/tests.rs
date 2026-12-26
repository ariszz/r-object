	use crate::render::fixture_state::{FixtureState, file_uri};
	/// What no draw has asked for is held for the first minutes and not a moment longer.
	#[test]
	fn a_read_ahead_holds_for_the_first_minutes_of_a_visit() {
		assert!(holds(Duration::ZERO, None));
		assert!(holds(HOLD_FOR - Duration::from_nanos(1), None));
		assert!(!holds(HOLD_FOR, None));
	}

	/// What was read ahead is held until a draw asks for it (the draw holds it then), and what no draw asked for is let go
	/// once the hold ends: the cache does not drop the one, and nothing stays pinned past the first minutes. The test ends
	/// the hold: at a time of its own, a busy machine or a GPU other programs had filled ended it before the draw asked.
	#[test]
	fn read_ahead_holds_what_no_draw_has_asked_for_and_lets_go_once_one_has() {
		let state = FixtureState::new("read-ahead-hold");
		let content = state.path().join("content");
		std::fs::create_dir_all(content.join("textures")).unwrap();
		for name in ["asked", "unasked"] {
			std::fs::write(content.join("textures").join(format!("{name}.png")), crate::output::encode_png(4, 4, &[30, 90, 200, 255].repeat(16), true).unwrap()).unwrap();
		}
		let config = r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) };
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		let lines = ["asked", "unasked"].map(|name| format!("image Color rbxasset://textures/{name}.png")).to_vec();
		let over = Arc::new(AtomicBool::new(false));
		let ends = over.clone();
		let ahead = renderer.read_ahead_while(lines, 1, u64::MAX, move |_, _| !ends.load(Ordering::Acquire));
		let until = |done: &dyn Fn() -> bool| {
			let deadline = Instant::now() + Duration::from_secs(10);
			while !done() && Instant::now() < deadline {
				std::thread::sleep(Duration::from_millis(20));
			}
		};
		until(&|| ahead.loaded.load(Ordering::Acquire) == 2);
		// a draw asks for one: it holds it from then on, and the read-ahead lets go of it
		let key = (super::super::content_key("rbxasset://textures/asked.png"), TextureUse::Color);
		let drawn = renderer.textures.ready(&key).expect("read ahead").expect("loaded");
		until(&|| ahead.asked.load(Ordering::Acquire) == 1);
		assert_eq!((ahead.asked.load(Ordering::Acquire), ahead.never_asked.load(Ordering::Acquire)), (1, 0));
		// the other, asked for by none, is let go when the hold ends
		over.store(true, Ordering::Release);
		until(&|| ahead.never_asked.load(Ordering::Acquire) == 1);
		assert_eq!((ahead.asked.load(Ordering::Acquire), ahead.never_asked.load(Ordering::Acquire)), (1, 1));
		drop(drawn);
	}

	/// What an earlier window loaded is read from disk into the caches before a draw asks: the draw finds it ready.
	/// A file not on disk is left to the window, and the byte cap stops it.
	#[test]
	fn read_ahead_loads_what_an_earlier_window_loaded() {
		let state = FixtureState::new("read-ahead");
		let content = state.path().join("content");
		std::fs::create_dir_all(content.join("textures")).unwrap();
		for name in ["first", "second"] {
			std::fs::write(content.join("textures").join(format!("{name}.png")), crate::output::encode_png(4, 4, &[90, 160, 30, 255].repeat(16), true).unwrap()).unwrap();
		}
		let config = r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) };
		let lines = |names: &[&str]| names.iter().map(|name| format!("image Color rbxasset://textures/{name}.png")).collect::<Vec<_>>();
		let wait = |ahead: &ReadAhead, files: u64| {
			let deadline = Instant::now() + Duration::from_secs(20);
			while ahead.loaded.load(Ordering::Acquire) + ahead.absent.load(Ordering::Acquire) < files && !ahead.capped.load(Ordering::Acquire) && Instant::now() < deadline {
				std::thread::sleep(Duration::from_millis(5));
			}
		};
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config.clone())).unwrap();
		let mut listed = lines(&["first", "missing", "second"]);
		// (a skin is read as its source is: one not on disk is left to the window too)
		listed.push("skin rbxasset://missing-skin.mesh".into());
		let ahead = renderer.read_ahead(listed, 2, u64::MAX);
		wait(&ahead, 4);
		assert_eq!((ahead.loaded.load(Ordering::Acquire), ahead.absent.load(Ordering::Acquire)), (2, 2));
		for name in ["first", "second"] {
			let key = (super::super::content_key(&format!("rbxasset://textures/{name}.png")), TextureUse::Color);
			assert!(renderer.textures.ready(&key).is_some_and(|ready| ready.is_ok()), "{name} was not read ahead");
		}
		// a cap of nothing: the first file, then no more
		let capped = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		let ahead = capped.read_ahead(lines(&["first", "second"]), 1, 0);
		wait(&ahead, 2);
		assert_eq!(ahead.loaded.load(Ordering::Acquire), 1);
		assert!(ahead.capped.load(Ordering::Acquire));
	}

	/// A window's list holds what its draws found loaded already (by a warm-up here) beside what it loaded itself, so a
	/// later window reads both ahead; what was loaded and no draw of the window asked for is not on it.
	#[test]
	fn a_window_lists_what_its_draws_found_loaded_already() {
		let state = FixtureState::new("window-loads");
		let content = state.path().join("content");
		std::fs::create_dir_all(content.join("textures")).unwrap();
		for name in ["warm", "unasked", "read"] {
			std::fs::write(content.join("textures").join(format!("{name}.png")), crate::output::encode_png(4, 4, &[60, 120, 240, 255].repeat(16), true).unwrap()).unwrap();
		}
		let uri = |name: &str| format!("rbxasset://textures/{name}.png");
		let config = r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) };
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		// a warm-up loads two before the window opens; its draw asks for one of them and for one on disk only
		for name in ["warm", "unasked"] {
			renderer.load_whole(&uri(name), TextureUse::Color).unwrap();
		}
		let mut kept = ClipKept::new();
		renderer
			.with_window(&mut kept, |window, _| {
				let stream = window.surface_stream().expect("a window streams");
				for name in ["warm", "read"] {
					let deadline = Instant::now() + Duration::from_secs(10);
					while stream.image(window, &uri(name), TextureUse::Color).is_err() && Instant::now() < deadline {
						std::thread::sleep(Duration::from_millis(5));
					}
				}
				Ok(())
			})
			.unwrap();
		let listed = renderer.window_loads(&kept);
		let line = |name: &str| format!("image Color {}", uri(name));
		assert!(listed.contains(&line("warm")) && listed.contains(&line("read")), "{listed:?}");
		assert!(!listed.contains(&line("unasked")), "{listed:?}");
	}

	/// A read-ahead takes at most an eighth of the GPU's budget, and lets go of what no draw asked for past 80 % of it.
	#[test]
	fn a_read_ahead_is_sized_by_the_gpu() {
		use super::super::gpu::Vram;
		const GIB: u64 = 1 << 30;
		// the owner's 16 GB card: the caller's 1 GiB; a 4 GB card's ~3.5 GiB budget: under half a GiB
		assert_eq!(read_ahead_cap(GIB, Some(&Vram { usage: 0, budget: 15 * GIB, ..Default::default() })), GIB);
		assert_eq!(read_ahead_cap(GIB, Some(&Vram { usage: 0, budget: 7 * GIB / 2, ..Default::default() })), 7 * GIB / 16);
		// no budget known (another backend): the caller's cap
		assert_eq!(read_ahead_cap(GIB, None), GIB);
		assert_eq!(read_ahead_cap(GIB, Some(&Vram { usage: 0, budget: 0, ..Default::default() })), GIB);
		assert!(!gpu_pressed(Some(&Vram { usage: 3 * GIB, budget: 4 * GIB, ..Default::default() })));
		assert!(gpu_pressed(Some(&Vram { usage: 33 * GIB / 10, budget: 4 * GIB, ..Default::default() })));
		assert!(!gpu_pressed(None));
	}

	/// The lines a window records are the ones read-ahead takes back.
	#[test]
	fn a_load_line_reads_back_as_its_key() {
		for key in [Key::Image("rbxassetid://7".into(), TextureUse::Normal), Key::Image("rbxasset://a b.png".into(), TextureUse::Scalar), Key::Mesh("rbxassetid://9#lod=1".into()), Key::Skin("rbxassetid://11".into())] {
			assert!(parse_load_line(&load_line(&key).unwrap()) == Some(key.clone()), "a load line did not read back");
		}
		assert!(load_line(&Key::Sky).is_none() && parse_load_line("sky").is_none() && parse_load_line("image Bogus x").is_none());
	}

	/// A file on disk is read by the draw that asks for it and drawn by it, nothing queued; with the draws only asking,
	/// it is queued for the next one, as before.
	#[test]
	fn a_draw_reads_a_file_on_disk_itself_and_draws_it() {
		let state = FixtureState::new("inline");
		let content = state.path().join("content");
		std::fs::create_dir_all(content.join("textures")).unwrap();
		std::fs::write(content.join("textures").join("on-disk.png"), crate::output::encode_png(4, 4, &[200, 40, 10, 255].repeat(16), true).unwrap()).unwrap();
		let config = r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) };
		for queue_only in [false, true] {
			QUEUE_ONLY.with(|cell| cell.set(queue_only));
			let mut renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config.clone())).unwrap();
			let loads = Arc::new(Loads::default());
			let (send, receive) = mpsc::sync_channel(4);
			assert!(loads.queue.set(send).is_ok());
			let maps = MapStream { active: AtomicBool::new(true), loads: OnceLock::from(loads.clone()) };
			renderer.stream = Some(loads);
			let held = Mutex::default();
			let pending = maps.pending(&renderer, "rbxasset://textures/on-disk.png", TextureUse::Color, &held);
			let queued = receive.try_iter().count();
			assert_eq!((pending, queued, held.lock().len()), if queue_only { (true, 1, 0) } else { (false, 0, 1) }, "queue only: {queue_only}");
		}
		QUEUE_ONLY.with(|cell| cell.set(false));
	}

	use super::*;
	use crate::render::camera::CameraSpec;
	use crate::render::resources::LoadOutcome;
	use crate::scene::SurfaceAppearance;
	use crate::scene::build::{ModelBuilder, PartSpec};
	use crate::scene::environment::ViewportLighting;
	use glam::Vec3;
	use std::time::Duration;

	#[test]
	fn window_draws_while_a_map_loads_then_matches_a_fresh_capture() {
		if std::env::var("R_OBJECT_STREAM_MAPS").as_deref() == Ok("0") {
			return;
		}
		draw_during_load(ImageKind::Map);
		draw_during_load(ImageKind::Pack);
	}

	#[test]
	fn window_draws_without_a_pending_decal_then_shows_it() {
		if std::env::var("R_OBJECT_STREAM_MAPS").as_deref() != Ok("0") && std::env::var("R_OBJECT_STREAM_DECALS").as_deref() != Ok("0") {
			draw_during_load(ImageKind::Decal);
		}
	}

	#[test]
	fn window_draws_while_a_beam_image_loads() {
		if std::env::var("R_OBJECT_STREAM_MAPS").as_deref() != Ok("0") && std::env::var("R_OBJECT_STREAM_EFFECTS").as_deref() != Ok("0") {
			draw_during_load(ImageKind::Beam);
		}
	}

	enum ImageKind {
		Beam,
		Map,
		Pack,
		Decal,
	}

	fn draw_during_load(kind: ImageKind) {
		let pack = matches!(kind, ImageKind::Pack);
		let state = FixtureState::new("stream");
		let config = r_object_assets::AssetConfig {
			store: None,
			offline: false,
			studio_content: Some(state.path().join("no-install")),
			..r_object_assets::AssetConfig::new(state.path())
		};
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		let mut model = ModelBuilder::new("Streaming");
		model.part(&PartSpec { size: Vec3::splat(4.0), ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		// A ViewportFrame deliberately removes beams before drawing them.
		if !matches!(kind, ImageKind::Beam) {
			scene.in_viewport_frame(ViewportLighting {
				ambient: Vec3::ONE,
				light_color: Vec3::ZERO,
				light_direction: Vec3::NEG_Y,
				sky: None,
			});
		}
		// Window playback extracts an ordinary scene. It reserves live for mutable geometry.
		assert!(!scene.live);
		scene.play = true;
		let uri = "rbxassetid://7070709";
		let pack_uri = "rbxassetid://7070710";
		let part = Arc::make_mut(&mut scene.parts[0]);
		match kind {
			ImageKind::Beam => scene.beams.push(crate::scene::beams::Beam {
				path: "Workspace.Ribbon".into(),
				referent: rbx_dom_weak::types::Ref::none(),
				attachment0: glam::Affine3A::from_translation(Vec3::new(-3.0, 0.0, -3.0)),
				attachment1: glam::Affine3A::from_translation(Vec3::new(3.0, 0.0, -3.0)),
				color: vec![(0.0, Vec3::ONE), (1.0, Vec3::ONE)],
				transparency: vec![(0.0, 0.0, 0.0), (1.0, 0.0, 0.0)],
				brightness: 1.0,
				light_emission: 0.0,
				light_influence: 0.0,
				texture: Some(uri.to_string()),
				texture_length: 1.0,
				texture_mode: 0,
				texture_speed: 0.0,
				texture_offset: 0.0,
				width0: 1.5,
				width1: 1.5,
				curve_size0: 0.0,
				curve_size1: 0.0,
				segments: 4,
				face_camera: true,
				z_offset: 0.0,
			}),
			ImageKind::Decal => part.decals.push(crate::scene::Decal {
				surface: Default::default(),
				face: 5,
				texture: uri.into(),
				color: Vec3::ONE,
				transparency: 0.0,
				z_index: 0,
				tiling: None,
				uv_offset: [0.0; 2],
				uv_scale: [1.0; 2],
			}),
			ImageKind::Map | ImageKind::Pack => {
				part.surface_appearance = Some(SurfaceAppearance {
					pixelated: false,
					color_map: Some(uri.into()),
					normal_map: None,
					metalness_map: None,
					roughness_map: None,
					texture_pack: pack.then(|| pack_uri.into()),
					alpha_mode: 0,
					color: Vec3::ONE,
					emissive_mask: None,
					emissive_strength: 0.0,
					emissive_tint: Vec3::ONE,
				});
			}
		}
		let views = [ViewRequest {
			width: 96,
			height: 96,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -8.0], target: [0.0; 3], fov: 65.0 },
			..Default::default()
		}];
		let mut kept = ClipKept::live();
		assert!(!kept.maps.active() && kept.live_gpu && !renderer.assets.config().offline);
		let mut capture = ClipKept::live();
		// Only the image under test should be in flight.
		let _ = renderer.prepare_environment(&scene);
		let _ = renderer.celestial_bodies(&scene.environment, &mut Vec::new());
		let image = r_object_image::Image::from_rgba8(4, 4, [240, 16, 8, 255].repeat(16));
		let color = GpuTexture::upload(&renderer.gpu, uri, &image, TextureUse::Color).unwrap();
		let key = (uri.to_string(), TextureUse::Color);
		// Release only after the pending draws, even when compiling their pipelines takes longer than ten seconds.
		// On a panic the sender drops, so the loader can finish without a real download.
		let (started, ready) = mpsc::channel();
		let (release, wait) = mpsc::channel();
		let loader = renderer.with_assets(renderer.assets.clone());
		let load = std::thread::spawn(move || {
			let hold = || {
				started.send(()).unwrap();
				let _ = wait.recv();
			};
			if pack {
				// Usage 3 makes the appearance select its own colour map once the XML arrives.
				loader.textures.insert_cached(key, color);
				loader.packs.get_or_load_checked(&pack_uri.to_string(), &loader.assets, || {
					hold();
					let value = crate::render::TexturePack { usage: 3, ..Default::default() };
					Ok(LoadOutcome { value, keep: true })
				}).unwrap();
			} else {
				loader.textures.get_or_load_checked(&key, &loader.assets, || {
					hold();
					Ok(LoadOutcome { value: color, keep: true })
				}).unwrap();
			}
		});
		ready.recv().unwrap();
		// A new scene can arrive between the last window draw and the profiler shot.
		assert!(renderer.try_capture_interactive(&scene, views[0].clone(), &mut capture).unwrap().is_none());
		let cold = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
		let again = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
		assert!(renderer.try_capture_interactive(&scene, views[0].clone(), &mut kept).unwrap().is_none());
		renderer.render_interactive(&scene, &views, &mut capture).unwrap();
		assert!(cold[0].rgba == again[0].rgba);
		let loads = kept.maps.loads.get().unwrap();
		assert_eq!(loads.pending.lock().len(), 1);
		release.send(()).unwrap();
		load.join().unwrap();
		let shot = renderer.render_kept(&scene, &views, &capture).unwrap().0;
		{
			let mut pending = loads.pending.lock();
			loads.done.wait_while_for(&mut pending, |keys| !keys.is_empty(), Duration::from_secs(30));
			assert!(pending.is_empty());
		}
		if !pack {
			assert_eq!(kept.streamed_images(), [uri]);
		}
		let resident = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
		let (read, _) = renderer.try_capture_interactive(&scene, views[0].clone(), &mut kept).unwrap().expect("a resident view can be captured");
		let fresh = renderer.render_kept(&scene, &views, &ClipKept::live()).unwrap().0;
		let captured = std::thread::spawn(read).join().unwrap().unwrap();
		assert!(captured.rgba == fresh[0].rgba, "a later frame changed the queued capture");
		assert!(cold[0].rgba != fresh[0].rgba, "the map should change the picture");
		assert!(shot[0].rgba == fresh[0].rgba, "synchronous capture reused the pending material");
		assert!(resident[0].rgba == fresh[0].rgba, "completed map did not replace the pending material");
	}

	/// The world in a ViewportFrame loads beside the window's frames as the rest of the window does, and
	/// once it is there its preparation is kept.
	#[test]
	fn window_draws_while_a_viewport_frames_world_loads() {
		if ["R_OBJECT_STREAM_MAPS", "R_OBJECT_STREAM_WORLDS"].iter().any(|name| std::env::var(name).as_deref() == Ok("0")) {
			return;
		}
		let state = FixtureState::new("stream-world");
		let config = r_object_assets::AssetConfig { store: None, offline: false, studio_content: Some(state.path().join("no-install")), ..r_object_assets::AssetConfig::new(state.path()) };
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		let uri = "rbxassetid://7070719";
		let mut model = ModelBuilder::new("World");
		model.part(&PartSpec { size: Vec3::splat(4.0), ..Default::default() });
		let mut world = crate::scene::extract::extract(&model.into_document());
		world.in_viewport_frame(ViewportLighting { ambient: Vec3::ONE, light_color: Vec3::ZERO, light_direction: Vec3::NEG_Y, sky: None });
		Arc::make_mut(&mut world.parts[0]).surface_appearance = Some(SurfaceAppearance {
			pixelated: false,
			color_map: Some(uri.into()),
			normal_map: None,
			metalness_map: None,
			roughness_map: None,
			texture_pack: None,
			alpha_mode: 0,
			color: Vec3::ONE,
			emissive_mask: None,
			emissive_strength: 0.0,
			emissive_tint: Vec3::ONE,
		});
		let view = ViewRequest { width: 96, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -8.0], target: [0.0; 3], fov: 65.0 }, ..Default::default() };
		// Only the map under test should be in flight.
		let _ = renderer.prepare_environment(&world);
		let image = r_object_image::Image::from_rgba8(4, 4, [240, 16, 8, 255].repeat(16));
		let color = GpuTexture::upload(&renderer.gpu, uri, &image, TextureUse::Color).unwrap();
		let key = (uri.to_string(), TextureUse::Color);
		let (started, ready) = mpsc::channel();
		let (release, wait) = mpsc::channel();
		let loader = renderer.with_assets(renderer.assets.clone());
		let load = std::thread::spawn(move || {
			loader.textures.get_or_load_checked(&key, &loader.assets, || {
				started.send(()).unwrap();
				let _ = wait.recv();
				Ok(LoadOutcome { value: color, keep: true })
			}).unwrap();
		});
		ready.recv().unwrap();
		let mut kept = ClipKept::live();
		let draw = |kept: &mut ClipKept| {
			renderer.with_window(kept, |window, kept| {
				let clip = window.world_clip(kept, "Board#f0".into());
				let (mut images, stats) = window.render_viewport(&world, &view, Some(&clip))?;
				assert_eq!(window.assets.blocked_fetch(), None, "the world asked for its map in the draw");
				Ok((images.remove(0).rgba, stats.geometry_reused))
			}).unwrap()
		};
		let cold = draw(&mut kept);
		let again = draw(&mut kept);
		assert!(cold.0 == again.0 && !again.1, "an incomplete preparation was kept");
		release.send(()).unwrap();
		load.join().unwrap();
		{
			let loads = kept.maps.loads.get().unwrap();
			let mut pending = loads.pending.lock();
			loads.done.wait_while_for(&mut pending, |keys| !keys.is_empty(), Duration::from_secs(30));
			assert!(pending.is_empty());
		}
		let whole = draw(&mut kept);
		let fresh = renderer.render_viewport(&world, &view, None).unwrap().0.remove(0).rgba;
		assert!(whole.0 == fresh, "the loaded map did not replace the pending one");
		assert!(cold.0 != fresh, "the map should change the picture");
		assert!(draw(&mut kept) == (fresh, true), "a complete world was prepared again");
	}

	#[test]
	fn a_new_draw_lookup_cannot_fetch_or_join_an_in_flight_cache_cell() {
		let state = FixtureState::new("window-guard");
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig::new(state.path()))).unwrap();
		let uri = "rbxasset://missing.mesh";
		let assets = renderer.assets.without_fetches();
		assert!(assets.with_offline(true).fetch(uri).is_err());
		assert_eq!(assets.blocked_fetch(), Some(uri));
		assert!(renderer.assets.blocked_fetch().is_none());

		let window = renderer.assets.without_fetches();
		let (release, wait) = mpsc::channel();
		let (ready, start) = mpsc::channel();
		let loader = renderer.with_assets(renderer.assets.clone());
		let key = uri.to_owned();
		let load = std::thread::spawn(move || {
			loader.packs.get_or_load_checked(&key, &loader.assets, || {
				ready.send(()).unwrap();
				let _ = wait.recv();
				Ok(LoadOutcome { value: super::super::TexturePack::default(), keep: true })
			}).unwrap();
		});
		start.recv().unwrap();
		let lookup = || renderer.packs.get_or_load_checked(&uri.to_owned(), &window, || panic!("window started a blocking load"));
		assert!(lookup().is_err());
		release.send(()).unwrap();
		load.join().unwrap();
		assert!(window.blocked_fetch().is_some());
		assert!(lookup().is_ok());
	}

	#[test]
	fn a_file_on_disk_never_waits_behind_downloads() {
		if !local_lane() {
			return;
		}
		let state = FixtureState::new("window-local");
		let file = state.path().join("map.png");
		crate::output::write_png(&file, 4, 4, &[240, 16, 8, 255].repeat(16), true).unwrap();
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig::new(state.path()))).unwrap();
		// More downloads than there are threads for them, all stuck.
		let stuck: Vec<String> = (0..WORKERS + LOCAL_WORKERS + 1).map(|i| format!("rbxassetid://70080{i}")).collect();
		let (ready, start) = mpsc::channel();
		let gate = Arc::new(parking_lot::RwLock::new(()));
		let closed = gate.write();
		let holders: Vec<_> = stuck.iter().cloned().map(|uri| {
			let (loader, ready, gate) = (renderer.with_assets(renderer.assets.clone()), ready.clone(), gate.clone());
			std::thread::spawn(move || {
				loader.packs.get_or_load_checked(&uri, &loader.assets, || {
					ready.send(()).unwrap();
					drop(gate.try_read_for(Duration::from_secs(30)));
					Ok(LoadOutcome { value: super::super::TexturePack::default(), keep: true })
				}).unwrap();
			})
		}).collect();
		for _ in &stuck {
			start.recv().unwrap();
		}
		let loads = Arc::new(Loads::default());
		for uri in &stuck {
			loads.schedule(&renderer, Key::Pack(uri.clone()));
		}
		let uri = file_uri(&file);
		let image = Key::Image(uri, TextureUse::Color);
		loads.schedule(&renderer, image.clone());
		{
			let mut pending = loads.pending.lock();
			loads.done.wait_while_for(&mut pending, |keys| keys.contains_key(&image), Duration::from_secs(20));
			assert!(!pending.contains_key(&image), "a local file waited behind a download");
			assert_eq!(pending.len(), stuck.len());
		}
		drop(closed);
		for holder in holders {
			holder.join().unwrap();
		}
		let mut pending = loads.pending.lock();
		loads.done.wait_while_for(&mut pending, |keys| !keys.is_empty(), Duration::from_secs(20));
		assert!(pending.is_empty(), "the downloads' threads never took the rest");
	}

	#[test]
	fn window_queues_local_material_files_and_shared_atlases() {
		// (as R_OBJECT_INLINE_LOCAL=0: a draw only asks)
		QUEUE_ONLY.with(|queue_only| queue_only.set(true));
		if std::env::var("R_OBJECT_STREAM_SURFACES").as_deref() == Ok("0") {
			return;
		}
		let state = FixtureState::new("window-surfaces");
		let mut renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig::new(state.path()))).unwrap();
		let loads = Arc::new(Loads::default());
		let (send, receive) = mpsc::sync_channel(3);
		assert!(loads.queue.set(send).is_ok());
		let maps = MapStream { active: AtomicBool::new(true), loads: OnceLock::from(loads.clone()) };
		renderer.stream = Some(loads);
		let held = Mutex::default();
		for _ in 0..2 {
			assert!(maps.pending(&renderer, "rbxasset://missing.png", TextureUse::Color, &held));
			assert!(maps.pack_pending(&renderer, "rbxasset://missing.xml"));
			assert!(renderer.surface_image(super::super::SURFACE_ALBEDO).err().unwrap().is::<Pending>());
		}
		assert_eq!(receive.try_iter().count(), 3);
		assert_eq!(renderer.textures.misses.load(Ordering::Relaxed), 0);
		assert_eq!(renderer.packs.misses.load(Ordering::Relaxed), 0);
		assert!(maps.retry_geometry());
	}

	#[test]
	fn a_window_does_not_lock_the_detail_array_while_it_loads() {
		if std::env::var("R_OBJECT_STREAM_SURFACES").as_deref() == Ok("0") {
			return;
		}
		let state = FixtureState::new("window-detail");
		let mut renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig::new(state.path()))).unwrap();
		let loads = Arc::new(Loads::default());
		let (send, receive) = mpsc::sync_channel(1);
		assert!(loads.queue.set(send).is_ok());
		renderer.stream = Some(loads.clone());
		let (release, wait) = mpsc::channel();
		let (ready, start) = mpsc::channel();
		let loader = renderer.with_assets(renderer.assets.clone());
		let load = std::thread::spawn(move || {
			let _held = loader.detail_maps.lock();
			ready.send(()).unwrap();
			let _ = wait.recv();
		});
		start.recv().unwrap();
		for _ in 0..2 {
			assert!(renderer.draw_detail_maps(&mut Vec::new()).is_none());
		}
		release.send(()).unwrap();
		load.join().unwrap();
		assert!(matches!(receive.try_recv(), Ok(Key::Detail)));
		assert!(loads.geometry_pending.load(Ordering::Acquire));
	}

	#[test]
	fn a_window_queues_the_sky_and_sun_without_reading_their_sources() {
		// (as R_OBJECT_INLINE_LOCAL=0: a draw only asks)
		QUEUE_ONLY.with(|queue_only| queue_only.set(true));
		if std::env::var("R_OBJECT_STREAM_SKY").as_deref() == Ok("0") {
			return;
		}
		let state = FixtureState::new("window-sky");
		let mut renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig::new(state.path()))).unwrap();
		let mut scene = Scene::default();
		scene.environment.clock_time = 12.0;
		scene.environment.sky = Some(crate::scene::environment::Sky {
			skybox: std::array::from_fn(|i| format!("rbxasset://missing-{i}.png")),
			sun_texture: "rbxasset://missing-sun.png".into(),
			moon_angular_size: 0.0,
			..Default::default()
		});
		let loads = Arc::new(Loads::default());
		let (send, receive) = mpsc::sync_channel(2);
		assert!(loads.queue.set(send).is_ok());
		renderer.stream = Some(loads);
		for _ in 0..2 {
			let maps = renderer.environment(&scene, &mut Vec::new(), &mut 0);
			assert!(Arc::ptr_eq(&maps, &renderer.gradient_environment()));
			let bodies = renderer.celestial_bodies(&scene.environment, &mut Vec::new());
			assert!(bodies.sun_texture.is_none());
		}
		assert!(matches!(receive.try_recv(), Ok(Key::Sky)));
		assert!(matches!(receive.try_recv(), Ok(Key::Image(uri, TextureUse::Color)) if uri.ends_with("missing-sun.png")));
		assert_eq!(renderer.skies.misses.load(Ordering::Relaxed), 0);
		assert_eq!(renderer.textures.misses.load(Ordering::Relaxed), 0);
	}

	#[test]
	fn a_cold_mesh_only_queues_work_even_without_a_worker() {
		// (as R_OBJECT_INLINE_LOCAL=0: a draw only asks)
		QUEUE_ONLY.with(|queue_only| queue_only.set(true));
		let state = FixtureState::new("queue");
		let config = r_object_assets::AssetConfig::new(state.path());
		let mut renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap();
		let loads = Arc::new(Loads::default());
		let (send, receive) = mpsc::sync_channel(3);
		assert!(loads.queue.set(send).is_ok());
		renderer.stream = Some(loads.clone());
		// No disk, network or worker is needed. A fourth, distinct key finds the queue full.
		for _ in 0..2 {
			assert!(renderer.load_mesh("rbxasset://missing.mesh").err().unwrap().is::<Pending>());
			assert!(renderer.load_skin_source("rbxasset://missing.mesh").err().unwrap().is::<Pending>());
			assert!(renderer.cost_mesh("rbxasset://missing.mesh", "missing").err().unwrap().is::<Pending>());
			assert!(renderer.load_mesh("rbxasset://full.mesh").err().unwrap().is::<Pending>());
		}
		assert_eq!(renderer.meshes.misses.load(Ordering::Relaxed), 0);
		assert_eq!(renderer.skins.sources.misses.load(Ordering::Relaxed), 0);
		assert_eq!(renderer.cost_meshes.misses.load(Ordering::Relaxed), 0);
		assert_eq!(loads.pending.lock().len(), 3);
		assert_eq!(receive.try_iter().count(), 3);
	}

	#[test]
	fn window_switches_meshes_while_requests_are_in_flight() {
		check_meshes(0..3);
	}

	#[test]
	fn window_loads_a_union_while_its_mesh_is_in_flight() {
		check_meshes(3..4);
	}

	fn check_meshes(indices: std::ops::Range<u32>) {
		if std::env::var("R_OBJECT_STREAM_MESHES").as_deref() == Ok("0") || std::env::var("R_OBJECT_STREAM_MAPS").as_deref() == Ok("0") {
			return;
		}
		use crate::render::resources::LoadError;
		use crate::scene::Geometry;

		let state = FixtureState::new("stream-mesh");
		let renderer = Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig {
			store: None,
			offline: false,
			studio_content: Some(state.path().join("no-install")),
			..r_object_assets::AssetConfig::new(state.path())
		})).unwrap();
		let mut model = ModelBuilder::new("Preview");
		model.part(&PartSpec { size: Vec3::splat(4.0), ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.in_viewport_frame(ViewportLighting { ambient: Vec3::ONE, light_color: Vec3::ZERO, light_direction: Vec3::NEG_Y, sky: None });
		// Window playback extracts an ordinary scene. It reserves live for mutable geometry.
		assert!(!scene.live);
		scene.play = true;
		let views = [ViewRequest {
			width: 96,
			height: 96,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -8.0], target: [0.0; 3], fov: 65.0 },
			..Default::default()
		}];
		let mut kept = ClipKept::live();
		assert!(!kept.maps.active() && kept.live_gpu && !renderer.assets.config().offline);
		renderer.render_kept(&scene, &views, &kept).unwrap();
		for idx in indices {
			let union = idx == 3;
			if union && std::env::var("R_OBJECT_STREAM_UNIONS").as_deref() == Ok("0") {
				continue;
			}
			let uri = format!("rbxassetid://{}", 7033001 + idx);
			let part = Arc::make_mut(&mut scene.parts[0]);
			part.class = "MeshPart".into();
			part.geometry = match idx {
				1 => Geometry::Special { mesh_type: crate::scene::extract::mesh_type::FILE_MESH, mesh: Some(uri.clone()), scale: Vec3::splat(4.0), offset: Vec3::ZERO },
				3 => Geometry::Union { asset: Some(uri.clone()), mesh_data: None, initial_size: Vec3::ONE, use_part_color: true, fidelity: 0, smoothing: 0.0 },
				_ => Geometry::MeshPart { mesh: uri.clone(), initial_size: Vec3::ONE, fidelity: 0 },
			};
			let key = if union { format!("union:{uri}") } else { format!("mesh:{uri}") };
			let loader = renderer.with_assets(renderer.assets.clone());
			let (ready, start) = mpsc::channel();
			let (release, wait) = mpsc::channel();
			let worker = std::thread::spawn(move || {
				let value = crate::render::GpuMesh::upload(&loader.gpu, "preview", &crate::render::geometry::block());
				let loaded = loader.meshes.get_or_load_checked(&key, &loader.assets, || {
					ready.send(()).unwrap();
					let _ = wait.recv();
					if idx == 2 {
						return Err(LoadError::Cached(anyhow::anyhow!("refused")));
					}
					Ok(LoadOutcome { value, keep: true })
				});
				assert_eq!(loaded.is_err(), idx == 2);
			});
			start.recv().unwrap();
			let first = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
			let again = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
			assert!(first[0].rgba == again[0].rgba);
			release.send(()).unwrap();
			worker.join().unwrap();
			let loads = kept.maps.loads.get().unwrap();
			let mut pending = loads.pending.lock();
			loads.done.wait_while_for(&mut pending, |keys| !keys.is_empty(), Duration::from_secs(30));
			assert!(pending.is_empty());
			drop(pending);
			let misses = renderer.meshes.misses.load(Ordering::Relaxed);
			let complete = renderer.render_interactive(&scene, &views, &mut kept).unwrap().0;
			let reference = renderer.render_kept(&scene, &views, &ClipKept::live()).unwrap().0;
			assert_eq!(renderer.meshes.misses.load(Ordering::Relaxed), misses);
			assert_eq!(first[0].rgba == reference[0].rgba, idx == 2);
			assert!(complete[0].rgba == reference[0].rgba, "preview {idx} never settled");
		}
	}
