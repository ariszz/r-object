	use super::*;
	use crate::render::fixture_state::FixtureState;
	use crate::render::lightgrid::tests::block;
	use crate::scene::{Part, Scene};

	/// A particle keeps the Speed it was emitted with, so a live view draws one sent into it from outside also once a script has set its
	/// emitter's Speed to 0: 60 studs left of the view, sent right at 60 studs/s, in its middle after a second.
	#[test]
	fn a_live_view_keeps_the_particles_sent_into_it_before_their_emitter_slowed() {
		use crate::render::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::playback::{Action, Emit, Playback};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let camera = CameraSpec::LookAt { eye: [0.0, 0.0, 20.0], target: [0.0; 3], fov: 40.0 }.place(None, 100, 100);
		let frustums = [Frustum::new(camera.view_projection(1.0))];
		let outside = |before: f32, after: f32| {
			let mut model = ModelBuilder::new("Fx");
			let to_the_right = Affine3A::from_rotation_translation(glam::Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2), Vec3::X * -60.0);
			let arm = model.part(&PartSpec { name: "Arm".into(), size: Vec3::splat(0.2), cframe: to_the_right, ..PartSpec::default() });
			model.child(
				arm,
				InstanceBuilder::new("ParticleEmitter")
					.with_name("Jet")
					.with_property("Rate", 0.0f32)
					.with_property("Lifetime", NumberRange::new(4.0, 4.0))
					.with_property("Speed", NumberRange::new(before, before)),
			);
			let mut document = model.into_document();
			let action = |at: f32| Action { at, target: "Fx.Arm.Jet".into(), ..Default::default() };
			let actions = vec![Action { emit: Some(Emit::Count(1)), ..action(0.0) }, Action { set: [("Speed".into(), serde_json::json!([after, after]))].into(), ..action(0.5) }];
			let playback = Playback { time: 1.0, actions, ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let undo = resolved.apply_state(&mut document).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			resolved.apply_history(&document, &mut scene);
			undo.restore(&mut document);
			let particles = particles::simulate(&scene.particles[0]);
			assert!(particles.len() == 1 && (particles[0].position.x - (before - 60.0)).abs() < 0.2, "at {}", particles[0].position);
			emitter_strictly_outside_frustums(&scene.particles[0], &frustums)
		};
		assert!(!outside(60.0, 0.0), "it stands in the middle of the view");
		assert!(outside(0.0, 0.0), "one that never left is outside");
		// the velocity it takes over from the part it leaves (VelocityInheritance) carries it there as well
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), cframe: Affine3A::from_translation(Vec3::X * -60.0), ..PartSpec::default() });
		let jet = InstanceBuilder::new("ParticleEmitter").with_property("Rate", 1.0f32).with_property("Lifetime", NumberRange::new(4.0, 4.0));
		model.child(arm, jet.with_property("Speed", NumberRange::new(0.0, 0.0)).with_property("VelocityInheritance", 1.0f32));
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let emitter = &mut scene.particles[0];
		let (cframe, size) = (emitter.cframe, emitter.size);
		let birth = |velocity: Vec3| crate::scene::playback::Birth { at: 0.0, born: 0.0, spawned: 0.0, cframe, velocity, stream: 0, index: 0, size, follow: None };
		let (still, thrown) = (birth(Vec3::ZERO), birth(Vec3::X * 60.0));
		emitter.clocks = (1.0, 1.0);
		for (birth, outside) in [(still, true), (thrown, false)] {
			emitter.births = Some(Arc::new([birth].into()));
			assert_eq!(emitter_strictly_outside_frustums(emitter, &frustums), outside);
		}
	}

	#[test]
	fn bounds_cache_matches_framing_bounds_drawn_bit_for_bit() {
		let mut rng = 0xdead_beef_cafe_1234u64;
		fn next_u64(rng: &mut u64) -> u64 {
			*rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
			*rng
		}
		fn rand_f32(rng: &mut u64, lo: f32, hi: f32) -> f32 {
			let u = ((next_u64(rng) >> 40) as f32) / ((1u32 << 24) as f32);
			lo + (hi - lo) * u
		}
		let make_part = |pos: Vec3, size: Vec3| {
			Arc::new(Part { path: "P".into(), cframe: Affine3A::from_translation(pos), size, seed: 1, ..block(Vec3::ZERO, Vec3::ONE) })
		};
		let n = 64usize;
		let mut scene = Scene::default();
		for _ in 0..n {
			scene.parts.push(make_part(
				Vec3::new(rand_f32(&mut rng, -100.0, 100.0), rand_f32(&mut rng, -50.0, 50.0), rand_f32(&mut rng, -100.0, 100.0)),
				Vec3::new(rand_f32(&mut rng, 1.0, 10.0), rand_f32(&mut rng, 1.0, 10.0), rand_f32(&mut rng, 1.0, 10.0)),
			));
		}
		let drawn = vec![None; n];
		let mut cache = BoundsCache::from_scene(&scene, &drawn);
		let assert_eq_bounds = |got: Option<(Vec3, Vec3)>, want: Option<(Vec3, Vec3)>, step: usize| {
			let (g, w) = (got.unwrap(), want.unwrap());
			assert_eq!([g.0.x.to_bits(), g.0.y.to_bits(), g.0.z.to_bits()], [w.0.x.to_bits(), w.0.y.to_bits(), w.0.z.to_bits()], "step {step} min");
			assert_eq!([g.1.x.to_bits(), g.1.y.to_bits(), g.1.z.to_bits()], [w.1.x.to_bits(), w.1.y.to_bits(), w.1.z.to_bits()], "step {step} max");
		};
		assert_eq_bounds(cache.bounds, scene.framing_bounds_drawn(&drawn), 0);
		for step in 1..=200 {
			let count = 1 + (next_u64(&mut rng) as usize % 8);
			let mut dirty = Vec::new();
			for _ in 0..count {
				let idx = next_u64(&mut rng) as usize % n;
				if !dirty.contains(&idx) {
					dirty.push(idx);
				}
			}
			for &idx in &dirty {
				let p = Arc::make_mut(&mut scene.parts[idx]);
				p.cframe = Affine3A::from_translation(Vec3::new(rand_f32(&mut rng, -120.0, 120.0), rand_f32(&mut rng, -60.0, 60.0), rand_f32(&mut rng, -120.0, 120.0)));
			}
			let got = cache.update_dirty(&scene, &drawn, &dirty);
			let want = scene.framing_bounds_drawn(&drawn);
			assert_eq_bounds(got, want, step);
		}
	}

	#[test]
	fn live_decal_runs_follow_the_projection_box() {
		use crate::scene::build::{ModelBuilder, PartSpec};

		let state = FixtureState::new("live-decal-runs");
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(crate::render::test_gpu(), assets).unwrap();
		let kept = ClipKept::live();
		let views = [ViewRequest { width: 32, height: 32, bloom: false, ..Default::default() }];
		let mut skew = Affine3A::IDENTITY;
		skew.matrix3.z_axis.x = -0.5;
		let mut slight = Affine3A::IDENTITY;
		slight.matrix3.z_axis.x = -0.00005;
		let mut model = ModelBuilder::new("Plate");
		model.part(&PartSpec { cframe: skew, size: Vec3::new(1.0, 1.0, 24.0), cast_shadow: false, ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.live = true;
		assert_eq!(scene.parts[0].cframe, skew);
		Arc::make_mut(&mut scene.parts[0]).decals.push(crate::scene::Decal {
			face: 0,
			texture: String::new(),
			color: Vec3::ONE,
			transparency: 0.0,
			z_index: 0,
			tiling: None,
			uv_offset: [0.0; 2],
			uv_scale: [1.0; 2],
			surface: Default::default(),
		});
		// Right also reaches the block's Back under this shear. Check fresh preparation
		// and both transitions. Even the slight shear contributes 0.0012 towards
		// Right after the box inverse divides Z by 24.
		for (frame, filtered) in [(skew, false), (Affine3A::IDENTITY, true), (slight, false), (Affine3A::from_rotation_y(0.7), true)] {
			Arc::make_mut(&mut scene.parts[0]).cframe = frame;
			renderer.render_kept(&scene, &views, &kept).unwrap();
			let cache = kept.live_cache.lock();
			let geometry = &cache.as_ref().unwrap().geometry;
			for draws in [&geometry.parts[0].draws, &geometry.draws] {
				let decal = draws.iter().find(|draw| draw.decal).unwrap();
				assert_eq!(decal.runs.is_some(), filtered, "{frame:?}");
			}
		}
	}

	/// A moving see-through FileMesh, and a Decal drawn on one, sort by the middle of the mesh's box (DrawItem::blend_point) also when
	/// only their draws are patched: a card 40 studs before its part goes from behind a block to before it and back.
	#[test]
	fn a_live_file_mesh_sorts_by_its_meshs_middle_as_it_moves() {
		use crate::render::{Background, CameraSpec};
		use crate::render::fixture_state::file_uri;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, ContentId, Enum};

		let state = FixtureState::new("live-mesh-sort");
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(crate::render::test_gpu(), assets).expect("a renderer");
		let (mesh, white) = (state.path().join("card.mesh"), state.path().join("white.png"));
		std::fs::write(&mesh, crate::render::recorded_mesh_sort_tests::squares(&[(Vec3::Z * 40.0, 2.0)])).unwrap();
		crate::output::write_png(&white, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
		let views = [ViewRequest { width: 32, height: 32, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 20.0], target: [0.0; 3], fov: 10.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() }];
		for decal in [false, true] {
			let mut model = ModelBuilder::new("Sort");
			let card = model.part(&PartSpec { name: "Card".into(), size: Vec3::ONE, color: [255, 0, 0], transparency: if decal { 1.0 } else { 0.3 }, cast_shadow: false, ..Default::default() });
			model.child(card, InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(crate::scene::extract::mesh_type::FILE_MESH)).with_property("MeshId", ContentId::from(file_uri(&mesh))));
			if decal {
				model.child(card, InstanceBuilder::new("Decal").with_property("Texture", ContentId::from(file_uri(&white))).with_property("Color3", Color3::new(1.0, 0.0, 0.0)).with_property("Transparency", 0.3f32));
			}
			model.part(&PartSpec { name: "Block".into(), size: Vec3::new(4.0, 4.0, 0.05), color: [0, 0, 255], transparency: 0.3, cast_shadow: false, ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.live = true;
			let kept = ClipKept::live();
			for (frame, depth) in [-1.0f32, 1.0, -1.0].into_iter().enumerate() {
				Arc::make_mut(&mut scene.parts[0]).cframe = Affine3A::from_translation(Vec3::Z * (depth - 40.0));
				let (images, _) = renderer.render_kept(&scene, &views, &kept).unwrap();
				let rgb = &images[0].rgba[(16 * 32 + 16) * 4..][..3];
				assert!(rgb[0].min(rgb[2]) > 20, "decal {decal}, frame {frame}: each shows through the other: {rgb:?}");
				assert_eq!(rgb[0] > rgb[2], depth > 0.0, "decal {decal}, frame {frame}, {depth} studs before the block: {rgb:?}");
			}
		}
	}

	#[test]
	fn live_panels_crossing_a_draw_cell_match_fresh_offsets() {
		use crate::render::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::{LivePartEdit, LiveSceneEdits};

		let state = FixtureState::new("live-cell-order");
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(crate::render::test_gpu(), assets).expect("a renderer");
		let views = [ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: [128.0, 0.0, 12.0], target: [128.0, 0.0, 0.0], fov: 30.0 }, bloom: false, ..Default::default() }];
		let mut model = ModelBuilder::new("Panels");
		for (name, x, color) in [("Fixed", 129.0, [25, 75, 240]), ("Moving", 128.5, [230, 40, 25])] {
			model.part(&PartSpec { name: name.into(), cframe: Affine3A::from_translation(Vec3::new(x, 0.0, -0.2)), size: Vec3::new(4.0, 4.0, 0.4), color, cast_shadow: false, ..Default::default() });
		}
		let mut panels = crate::scene::extract::extract(&model.into_document());
		panels.live = true;
		panels.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(0.7), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		for recorded in [false, true] {
			let mut scene = panels.clone();
			let mut fixed_id = None;
			let kept = ClipKept::live();
			let captures = ClipKept::live();
			let mut pending = Vec::new();
			if recorded {
				scene.live_edits.0 = Some(LiveSceneEdits { walk_id: 1, resized: true, part_uids: vec![1, 2], ..Default::default() });
			}
			// Transform across the edge, move within a cell, then force a full preparation on return.
			for (frame, x) in [128.5, 127.5, 127.0, 128.0].into_iter().enumerate() {
				if frame != 0 {
					let moving = Arc::make_mut(&mut scene.parts[1]);
					moving.cframe.translation.x = x;
					let full = frame == 3;
					if full {
						moving.color = Vec3::new(0.8, 0.1, 0.1);
					}
					if let Some(edits) = &mut scene.live_edits.0 {
						edits.generation += 1;
						edits.resized = false;
						edits.part_uids.clear();
						edits.parts = vec![(1, LivePartEdit { cframe: !full, full, new_uid: 2 + edits.generation, ..Default::default() })];
					}
				}
				let (images, _) = renderer.render_kept(&scene, &views, &kept).unwrap();
				if frame < 2 {
					let (read, _) = renderer.capture_kept(&scene, views[0].clone(), &captures).unwrap();
					pending.push((frame, read, images[0].rgba.clone()));
				}
				let cache = kept.live_cache.lock();
				let cache = cache.as_ref().expect("live layout");
				assert_eq!(cache.walk_id, recorded.then_some(1));
				if recorded {
					assert_eq!(cache.walk_generation, frame as u64);
					assert_eq!(cache.prev_part_uids, [1, 2 + frame as u64]);
				}
				let id = cache.geometry.parts[0].id;
				assert_eq!(*fixed_id.get_or_insert(id), id, "the fixed panel must stay prepared");
				assert!(cache.geometry.parts[1].transform_only_ok);
				let fresh = prepared::Layout::of(&cache.geometry.parts);
				assert_eq!(cache.offsets, fresh.offsets);
				assert_eq!(cache.geometry.draw_parts, fresh.draw_parts);
				assert_eq!(cache.geometry.part_draws, fresh.part_draws);
				let rgb = &images[0].rgba[(32 * 64 + 32) * 4..][..3];
				let delta = i16::from(rgb[0]) - i16::from(rgb[2]);
				assert!(if x >= 128.0 { delta > 40 } else { delta < -40 }, "recorded {recorded}, x {x}: {rgb:?}");
			}
			// Read the blue frame first. The earlier capture must still show the red panel.
			for (frame, read, expected) in pending.into_iter().rev() {
				let captured = read().unwrap();
				assert!(captured.rgba == expected, "recorded {recorded}, frame {frame}: delayed capture differs");
			}
		}
	}

	/// Multi-frame live GPU parity: `ClipKept::live()` (`LiveGpuCache` + `GpuScene` + fast effect
	/// bindings + conservative particle frustum filter) must match fresh `ClipKept::new()` pixel-for-pixel
	/// (0 differing bytes) across transform-only motion, material/transparency swaps, highlight changes,
	/// part spawn/despawn, local lights, both visible and off-frustum particle emitters, and a detail
	/// turned on under an emitter's unchanged texture, beside another emitter of that texture without one;
	/// and reports a detail or a particle texture that cannot be loaded as a fresh render does, once and under the
	/// emitter it names, however many emitters and groups share it, as they change and join.
	#[test]
	fn live_gpu_fast_path_matches_fresh_render_zero_pixel_diff() {
		use super::super::{CameraSpec, ClipKept, Renderer, ViewRequest, content_key, texture_files};
		use crate::scene::{Decal, Highlight, Light, LightKind, Tiling, particles::ParticleEmitter, playback::Birth};

		let state = FixtureState::new("live-gpu-parity");
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(gpu, assets).expect("a renderer");

		// Pre-populate two remote-keyed textures for tiled-Texture scrolling and effect-URI reuse.
		let make_tex = |name: &str, uri: &str, hi: [u8; 4], lo: [u8; 4]| {
			let side = 32u32;
			let rgba: Vec<u8> = (0..side * side)
				.flat_map(|i| if ((i % side) / 8 + (i / side) / 8).is_multiple_of(2) { hi } else { lo })
				.collect();
			let mut img = r_object_image::Image::from_rgba8(side, side, rgba);
			r_object_image::generate_mips_with(&mut img, r_object_image::MipFilter::Triangle, true);
			let path = state.path().join(name);
			assert!(texture_files::write(&path, &img, TextureUse::Color));
			let key = uri.to_string();
			let _ = renderer
				.textures
				.get_or_load(&(content_key(&key), TextureUse::Color), || texture_files::open(&path, &key).ok_or_else(|| anyhow!("tex")));
		};
		let tile_uri = "rbxassetid://990011";
		let fx_uri_a = "rbxassetid://990022";
		let fx_uri_b = "rbxassetid://990033";
		make_tex("tile.tex", tile_uri, [240, 200, 40, 255], [30, 50, 180, 255]);
		make_tex("fx_a.tex", fx_uri_a, [255, 120, 80, 255], [255, 255, 255, 200]);
		make_tex("fx_b.tex", fx_uri_b, [80, 220, 255, 255], [200, 255, 255, 200]);

		let make_part = |name: &str, pos: Vec3, size: Vec3, color: Vec3, transparency: f32, material: u32| {
			Arc::new(Part { path: format!("Workspace.{name}"), cframe: Affine3A::from_translation(pos), size, color, material, transparency, seed: 7, ..block(Vec3::ZERO, Vec3::ONE) })
		};

		for scene_live in [false, true] {
			let mut scene = Scene { live: scene_live, play: true, ..Default::default() };
			scene.parts.push(make_part("Floor", Vec3::new(0.0, -1.0, 0.0), Vec3::new(40.0, 2.0, 40.0), Vec3::new(0.45, 0.48, 0.52), 0.0, 256));
			scene.parts.push(make_part("MoverA", Vec3::new(-4.0, 2.0, 0.0), Vec3::new(3.0, 3.0, 3.0), Vec3::new(0.85, 0.25, 0.2), 0.0, 256));
			scene.parts.push(make_part("MoverB", Vec3::new(4.0, 2.5, -1.0), Vec3::new(2.5, 4.0, 2.5), Vec3::new(0.2, 0.7, 0.9), 0.35, 1568));
			scene.parts.push(make_part("Swapper", Vec3::new(0.0, 1.5, 4.0), Vec3::new(3.0, 2.0, 3.0), Vec3::new(0.25, 0.85, 0.35), 0.0, 1088));
			// Attach a tiled Texture decal on Floor top face (tests fast decal-tiling patch!).
			Arc::make_mut(&mut scene.parts[0]).decals.push(Decal {
				surface: Default::default(),
				face: 1,
				texture: tile_uri.into(),
				color: Vec3::ONE,
				transparency: 0.0,
				z_index: 1,
				tiling: Some(Tiling { studs_per_tile_u: 4.0, studs_per_tile_v: 4.0, offset_studs_u: 0.0, offset_studs_v: 0.0 }),
				uv_offset: [0.0; 2],
				uv_scale: [1.0; 2],
			});
			scene.lights.push(Light {
				path: "Workspace.Lamp".into(),
				kind: LightKind::Point,
				cframe: Affine3A::from_translation(Vec3::new(0.0, 8.0, 0.0)),
				part_size: Vec3::ZERO,
				color: Vec3::new(1.0, 0.92, 0.8),
				brightness: 2.0,
				range: 24.0,
				angle: 90.0,
				face: 0,
				shadows: true,
				placed: false,
			});

			let make_emitter = |path: &str, pos: Vec3, tex: Option<&str>| ParticleEmitter {
				path: path.into(),
				cframe: Affine3A::from_translation(pos),
				size: Vec3::splat(2.0),
				attachment: false,
				rate: 20.0,
				lifetime: (1.0, 1.0),
				speed: (2.0, 3.0),
				spread_angle: glam::Vec2::new(10.0, 10.0),
				transparency: vec![(0.0, 0.0, 0.0), (1.0, 1.0, 0.0)],
				color: vec![(0.0, Vec3::ONE), (1.0, Vec3::ONE)],
				light_influence: 1.0,
				texture: tex.map(str::to_string),
				flipbook_blend_frames: false,
				births: Some(std::sync::Arc::new(std::collections::VecDeque::from([Birth {
					at: 0.0,
					born: 0.0,
					spawned: 0.0,
					cframe: Affine3A::from_translation(pos),
					velocity: Vec3::ZERO,
					size: Vec3::splat(2.0),
					follow: None,
					stream: 1,
					index: 0,
				}]))),
				clocks: (0.25, 0.25),
				seed: 42,
				..particles::tests::emitter()
			};
			// One visible textured emitter, one far behind the camera, and one visible Beam whose texture cycles.
			scene.particles.push(make_emitter("Workspace.VisibleFx", Vec3::new(0.0, 3.0, 0.0), Some(fx_uri_a)));
			scene.particles.push(make_emitter("Workspace.BehindFx", Vec3::new(0.0, 3.0, -500.0), Some(fx_uri_b)));
			scene.beams.push(crate::scene::beams::Beam {
				path: "Workspace.Ribbon".into(),
				referent: rbx_dom_weak::types::Ref::none(),
				attachment0: Affine3A::from_translation(Vec3::new(-3.0, 4.0, 0.0)),
				attachment1: Affine3A::from_translation(Vec3::new(3.0, 4.0, 0.0)),
				color: vec![(0.0, Vec3::ONE), (1.0, Vec3::ONE)],
				transparency: vec![(0.0, 0.0, 0.0), (1.0, 0.0, 0.0)],
				brightness: 1.0,
				light_emission: 0.0,
				light_influence: 0.0,
				texture: Some(fx_uri_a.to_string()),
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
			});

			let kept = ClipKept::live();
			let views = [ViewRequest {
				width: 160,
				height: 90,
				camera: CameraSpec::LookAt { eye: [14.0, 11.0, -14.0], target: [0.0, 1.5, 0.0], fov: 65.0 },
				..Default::default()
			}];

			let detail_of = |uri: &str| {
				let constant = |value: f32| vec![(0.0, value, 0.0), (1.0, value, 0.0)];
				Some(Box::new(crate::scene::particles::Layers {
					detail: Some(crate::scene::particles::Layer {
						texture: uri.to_string(),
						size: constant(0.5),
						squash: constant(0.0),
						scroll_x: constant(0.0),
						scroll_y: constant(0.0),
						rotation: (0.0, 0.0),
						rot_speed: (0.0, 0.0),
					}),
					warp: None,
					base_warp: constant(1.0),
					detail_warp: constant(1.0),
					erosion: constant(0.0),
				}))
			};
			let absent = "rbxassetid://990044";
			let (absent_x, absent_y) = ("rbxassetid://990045", "rbxassetid://990046");
			for frame in 0..24usize {
				match frame {
					0 => {}
					1..=3 => {
						let t = frame as f32;
						let a = Arc::make_mut(&mut scene.parts[1]);
						a.cframe = Affine3A::from_rotation_translation(glam::Quat::from_rotation_y(t * 0.4), Vec3::new(-4.0 + t * 1.2, 2.0 + t * 0.3, t * 0.5));
						let b = Arc::make_mut(&mut scene.parts[2]);
						b.cframe = Affine3A::from_translation(Vec3::new(4.0 - t * 0.6, 2.5, -1.0 + t * 0.7));
						// Pulse in-bucket transparency on MoverB (exercises fast transparency patch!).
						b.transparency = 0.2 + t * 0.15;
						// Scroll tiled texture without moving Floor (exercises tiling-only fast patch).
						if let Some(tiling) = &mut Arc::make_mut(&mut scene.parts[0]).decals[0].tiling {
							tiling.offset_studs_u = t * 0.75;
							tiling.offset_studs_v = -t * 0.5;
						}
					}
					4 => {}
					5 => {
						let a = Arc::make_mut(&mut scene.parts[1]);
						a.cframe = Affine3A::from_translation(Vec3::new(-1.0, 3.0, 1.5));
						let s = Arc::make_mut(&mut scene.parts[3]);
						s.color = Vec3::new(0.95, 0.8, 0.15);
						s.transparency = 0.4;
						s.material = 288;
					}
					6 => {
						scene.highlights.push(Highlight {
							parts: vec![1],
							fill_color: Vec3::new(1.0, 0.1, 0.1),
							fill_transparency: 0.5,
							outline_color: Vec3::ONE,
							outline_transparency: 0.0,
							depth_mode: 0,
						});
					}
					7 => {
						scene.highlights.clear();
						let a = Arc::make_mut(&mut scene.parts[1]);
						a.cframe = Affine3A::from_translation(Vec3::new(1.5, 2.2, -2.0));
					}
					8 => {
						scene.parts.push(make_part("Spawned", Vec3::new(-3.0, 2.0, -3.0), Vec3::new(2.0, 2.0, 2.0), Vec3::new(0.9, 0.3, 0.8), 0.0, 256));
					}
					9 => {
						let spawned = Arc::make_mut(&mut scene.parts[4]);
						spawned.cframe = Affine3A::from_translation(Vec3::new(-2.0, 3.0, -2.0));
					}
					10 => {
						// Despawn part (exercises incremental !same_len removal) + swap emitter & beam URIs to cached fx_uri_b.
						scene.parts.pop();
						scene.particles[0].texture = Some(fx_uri_b.to_string());
						scene.beams[0].texture = Some(fx_uri_b.to_string());
					}
					11 => {
						// Swap emitter & beam URIs back to cached fx_uri_a (exercises FastEffectBindings in-place Arc::make_mut reuse).
						scene.particles[0].texture = Some(fx_uri_a.to_string());
						scene.beams[0].texture = Some(fx_uri_a.to_string());
					}
					12 => {
						// Remove off-frustum emitter + move + scroll simultaneously.
						scene.particles.pop();
						if let Some(tiling) = &mut Arc::make_mut(&mut scene.parts[0]).decals[0].tiling {
							tiling.offset_studs_u = 3.25;
						}
					}
					13 => {
						// A detail turned on under the same texture (in place: its bind group binds the detail)
						scene.particles[0].layers = detail_of(fx_uri_b);
					}
					14 => {
						// A second emitter of the same texture without a detail (assembled: one group each)
						scene.particles.push(make_emitter("Workspace.PlainFx", Vec3::new(2.0, 3.0, 2.0), Some(fx_uri_a)));
					}
					15 => {
						// The two trade the detail (in place, both from the cache)
						scene.particles[0].layers = None;
						scene.particles[1].layers = detail_of(fx_uri_b);
					}
					16 => {
						// Both emitters of the texture under a detail that cannot be loaded (one group, two emitters)
						scene.particles[0].layers = detail_of(absent);
						scene.particles[1].layers = detail_of(absent);
					}
					17 => {
						// The first drops its detail: the second's failed one is still reported, from the entry they shared
						scene.particles[0].layers = None;
					}
					18 => {
						// The first takes it back, the second on another texture (two groups that share the failed detail)
						scene.particles[0].layers = detail_of(absent);
						scene.particles[1].texture = Some(fx_uri_b.to_string());
					}
					19 => {
						// A third joins without a layer (assembled from the cache: two groups share the failed detail)
						scene.particles.push(make_emitter("Workspace.ThirdFx", Vec3::new(-2.0, 3.0, 2.0), Some(fx_uri_a)));
					}
					20 => {
						// A texture that cannot be loaded under two groups: the second emitter's (with the failed detail) and the third's
						scene.particles[1].texture = Some(absent_x.to_string());
						scene.particles[2].texture = Some(absent_x.to_string());
					}
					21 => {
						// A fourth joins (assembled: the two groups share the failed texture)
						scene.particles.push(make_emitter("Workspace.FourthFx", Vec3::new(2.0, 3.0, -2.0), Some(fx_uri_a)));
					}
					22 => {
						// Another texture that cannot be loaded, the fourth's and a fifth's (one group of two emitters)
						scene.particles[3].texture = Some(absent_y.to_string());
						scene.particles.push(make_emitter("Workspace.FifthFx", Vec3::new(-2.0, 3.0, -2.0), Some(absent_y)));
					}
					23 => {
						// A sixth joins (assembled: two failed textures, each shared by two emitters)
						scene.particles.push(make_emitter("Workspace.SixthFx", Vec3::new(0.0, 3.0, 3.0), Some(fx_uri_b)));
					}
					_ => unreachable!(),
				}
				let (fast_imgs, fast_stats) = renderer.render_kept(&scene, &views, &kept).expect("fast render");
				let fresh = ClipKept::new();
				let (ref_imgs, ref_stats) = renderer.render_kept(&scene, &views, &fresh).expect("fresh render");
				if frame >= 16 {
					let reported = |missing: &[String]| missing.iter().filter(|line| line.contains(absent) && line.ends_with("(its layer is not drawn)")).cloned().collect::<Vec<_>>();
					assert_eq!(reported(&ref_stats.missing).len(), 1, "live={scene_live} frame {frame}: a fresh render reports the failed detail once: {:?}", ref_stats.missing);
					assert_eq!(reported(&fast_stats.missing), reported(&ref_stats.missing), "live={scene_live} frame {frame}: the fast path reports the failed detail as a fresh render does");
				}
				let not_drawn = |missing: &[String]| missing.iter().filter(|line| line.ends_with("(its layer is not drawn)") || line.ends_with("(its particles are not drawn)")).cloned().collect::<Vec<_>>();
				assert_eq!(not_drawn(&fast_stats.missing), not_drawn(&ref_stats.missing), "live={scene_live} frame {frame}: the fast path reports what is not drawn as a fresh render does");
				if frame >= 22 {
					assert!(ref_stats.missing.iter().any(|line| line.contains(absent_y)), "live={scene_live} frame {frame}: {:?}", ref_stats.missing);
				}
				assert!(kept.live_cache.lock().is_some(), "live={scene_live} frame {frame}: live_cache must stay seeded");
				let diff_pixels = fast_imgs[0]
					.rgba
					.chunks_exact(4)
					.zip(ref_imgs[0].rgba.chunks_exact(4))
					.filter(|(a, b)| a != b)
					.count();
				assert_eq!(diff_pixels, 0, "live={scene_live} frame {frame}: LiveGpuCache diverged by {diff_pixels} pixels vs fresh render");
			}
		}
	}

	/// Two panels in one place, both SmoothPlastic, in a kept live view: whichever of the two takes another material (prepared::draw_order),
	/// turns see-through or goes back, the frame is the one a fresh render draws, though no draw or instance is added or removed.
	#[test]
	fn a_live_part_that_takes_another_material_takes_its_place_in_the_draw_order() {
		use super::super::{Background, CameraSpec, ClipKept, Renderer, ViewRequest};
		let state = FixtureState::new("live-gpu-order");
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(crate::render::test_gpu(), assets).expect("a renderer");
		let mut model = crate::scene::build::ModelBuilder::new("Panels");
		for (name, color) in [("A", [230, 40, 25]), ("B", [25, 75, 240])] {
			model.part(&crate::scene::build::PartSpec { name: name.into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -0.2)), size: Vec3::new(4.0, 4.0, 0.4), color, material: 272, cast_shadow: false, ..Default::default() });
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		(scene.live, scene.play) = (true, true);
		let views = [ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 12.0], target: [0.0; 3], fov: 30.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() }];
		let kept = ClipKept::live();
		// (the part changed, its material and Transparency, and whether A, the red one, then shows)
		let steps = [(0, 272, 0.0, false), (0, 288, 0.0, true), (0, 272, 0.0, false), (0, 1088, 0.0, true), (1, 288, 0.0, false), (1, 272, 0.0, true), (0, 272, 0.0, false), (1, 272, 0.5, false), (1, 272, 0.0, false)];
		for (step, (part, material, transparency, red)) in steps.into_iter().enumerate() {
			let changed = Arc::make_mut(&mut scene.parts[part]);
			(changed.material, changed.transparency) = (material, transparency);
			let (live, _) = renderer.render_kept(&scene, &views, &kept).expect("a live frame");
			let (fresh, _) = renderer.render_kept(&scene, &views, &ClipKept::new()).expect("a fresh frame");
			let pixel = |image: &[u8]| -> [u8; 3] { image[(32 * 64 + 32) * 4..][..3].try_into().unwrap() };
			assert_eq!(live[0].rgba, fresh[0].rgba, "step {step}: the middle {:?} live, {:?} fresh", pixel(&live[0].rgba), pixel(&fresh[0].rgba));
			if transparency == 0.0 {
				let shown = pixel(&live[0].rgba);
				assert_eq!(shown[0] > shown[2], red, "step {step}: {shown:?}");
			}
		}
		assert!(kept.live_cache.lock().is_some(), "the live cache stays seeded");
	}

	/// A kept view whose parts move every frame keeps its GPU-driven draws' caches at what the scene draws: a part prepared
	/// again (a new id each frame it moves) forgets its old id's draw records and occluder, which
	/// would grow by every moving part's draws a frame.
	#[test]
	fn moving_parts_leave_the_draw_caches_at_the_scenes_size() {
		use super::super::{CameraSpec, ClipKept, Renderer, ViewRequest};
		let state = FixtureState::new("live-gpu-caches");
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(gpu, assets).expect("a renderer");
		// (the caches are the GPU-driven path's: a software adapter such as a CI runner's WARP, or R_OBJECT_GPU_DRIVEN=0, draws
		// on the legacy path, which keeps none)
		if !renderer.draws_gpu_driven() {
			eprintln!("skipped: this device draws on the legacy path ({}), which keeps no indirect draw caches", renderer.gpu.adapter_info.name);
			return;
		}
		let part = |name: String, pos: Vec3| {
			Arc::new(Part { path: format!("Workspace.{name}"), cframe: Affine3A::from_translation(pos), size: Vec3::splat(2.0), color: Vec3::new(0.8, 0.3, 0.2), seed: 7, ..block(Vec3::ZERO, Vec3::ONE) })
		};
		let views = [ViewRequest { width: 64, height: 36, camera: CameraSpec::LookAt { eye: [14.0, 11.0, -14.0], target: [0.0, 1.5, 0.0], fov: 65.0 }, ..Default::default() }];
		let movers = 8;
		let mut scene = Scene { live: true, play: true, ..Default::default() };
		scene.parts.push(Arc::new(Part { size: Vec3::new(40.0, 2.0, 40.0), ..(*part("Floor".into(), Vec3::new(0.0, -1.0, 0.0))).clone() }));
		for i in 0..movers {
			scene.parts.push(part(format!("Mover{i}"), Vec3::new(i as f32 * 2.0 - 8.0, 2.0, 0.0)));
		}
		let kept = ClipKept::live();
		// (the most it held: a texture's residency changing, as other tests' loads do, clears the cache at any frame)
		let mut most = 0;
		for frame in 0..90 {
			for (i, mover) in scene.parts.iter_mut().enumerate().skip(1) {
				// Exercise both unchanged ranges and swaps across the floor's cell boundary.
				let shift = if frame % 4 < 2 { 0.0 } else { 8.0 };
				Arc::make_mut(mover).cframe = Affine3A::from_translation(Vec3::new(i as f32 * 2.0 - 8.0 + shift, 2.0 + frame as f32 * 0.05, 0.0));
			}
			renderer.render_kept(&scene, &views, &kept).expect("a frame");
			most = most.max(kept.indirect.cache_lens().0);
		}
		assert!(most <= (movers + 1) * 4, "the cache holds the scene's draws, not every frame's ({most} records)");
	}
