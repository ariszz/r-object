	use crate::render::fixture_state::FixtureState;
	use glam::{Affine3A, Vec3};

	use super::super::camera::CameraSpec;
	use super::super::{ClipKept, Renderer, ViewRequest};

	/// Twelve posts on a floor, a block and a ball `x` studs along it, and one part more or not
	fn row(x: f32, see_through: bool, extra: bool) -> crate::scene::Scene {
		let mut model = crate::scene::build::ModelBuilder::new("Row");
		let part = |name: &str, at: Vec3, size: Vec3| crate::scene::build::PartSpec { name: name.into(), cframe: Affine3A::from_translation(at), size, ..Default::default() };
		model.part(&part("Floor", Vec3::new(0.0, -0.5, 0.0), Vec3::new(40.0, 1.0, 40.0)));
		for index in 0..12 {
			model.part(&part(&format!("Post{index}"), Vec3::new(index as f32 * 3.0 - 16.0, 2.0, 6.0), Vec3::new(1.0, 4.0, 1.0)));
		}
		model.part(&crate::scene::build::PartSpec { transparency: if see_through { 0.5 } else { 0.0 }, ..part("Block", Vec3::new(x, 1.0, 2.0), Vec3::new(2.0, 2.0, 2.0)) });
		model.part(&part("Ball", Vec3::new(-x, 3.0, 0.0), Vec3::new(1.5, 1.5, 1.5)));
		if extra {
			model.part(&part("Extra", Vec3::new(3.0, 1.0, -2.0), Vec3::new(1.0, 1.0, 1.0)));
		}
		crate::scene::extract::extract(&model.into_document())
	}

	/// A clip's frames each prepared while the frame before records its commands (Renderer::prepare_frame on a thread
	/// of its own, from finish_frame's `before_draw`) draw what the frames drawn one after another do, pixel for pixel:
	/// parts moving, one turning see-through, one more part, and back.
	#[test]
	fn a_clip_frame_prepared_beside_the_last_ones_draw_is_the_frame_drawn_after_it() {
		let state = FixtureState::new("clip-ahead");
		let gpu = crate::render::test_gpu();
		let renderer = |gpu| Renderer::new(gpu, r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) })).expect("a renderer");
		let (one_by_one, ahead) = (renderer(gpu.clone()), renderer(gpu));
		let scenes: Vec<crate::scene::Scene> = [(-6.0, false, false), (-4.0, false, false), (-2.0, true, false), (0.0, true, false), (1.0, false, true), (2.0, false, true), (3.0, false, false), (3.0, false, false)].into_iter().map(|(x, see_through, extra)| row(x, see_through, extra)).collect();
		let request = ViewRequest { width: 256, height: 144, camera: CameraSpec::LookAt { eye: [0.0, 8.0, -16.0], target: [0.0, 1.0, 2.0], fov: 70.0 }, ..Default::default() };
		let views = std::slice::from_ref(&request);
		let kept = ClipKept::new();
		let expected: Vec<Vec<u8>> = scenes
			.iter()
			.map(|scene| {
				let sky = one_by_one.prepare_environment(scene);
				let (mut pending, mut stats) = one_by_one.submit_frame(scene, views, sky, None, Default::default(), None, Some((&kept, false))).unwrap();
				pending.pop().unwrap().finish(&mut stats).unwrap().rgba
			})
			.collect();
		let kept = ClipKept::new();
		let mut prepared = Some(ahead.prepare_frame(&scenes[0], views, ahead.prepare_environment(&scenes[0]), &kept).unwrap());
		for (index, scene) in scenes.iter().enumerate() {
			std::thread::scope(|scope| {
				let mut next = None;
				let (mut pending, mut stats) = ahead
					.finish_frame(prepared.take().unwrap(), scene, views, None, Default::default(), (&kept, false), &mut || {
						if let Some(scene) = scenes.get(index + 1) {
							let (ahead, kept) = (&ahead, &kept);
							next = Some(scope.spawn(move || ahead.prepare_frame(scene, views, ahead.prepare_environment(scene), kept).unwrap()));
						}
					})
					.unwrap();
				let rgba = pending.pop().unwrap().finish(&mut stats).unwrap().rgba;
				assert!(rgba == expected[index], "frame {index} prepared beside the last one's draw differs from the frame drawn after it");
				prepared = next.map(|next| next.join().unwrap());
			});
		}
	}

	#[test]
	fn coplanar_clip_reorders_draws_when_a_panel_crosses_a_cell_edge() {
		use crate::scene::build::{ModelBuilder, PartSpec};

		let state = FixtureState::new("clip-coplanar");
		let renderer = state.renderer();
		let request = ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 12.0], target: [0.0; 3], fov: 30.0 }, ..Default::default() };
		let kept = ClipKept::new();
		// The second panel wins within one cell. Across the edge, the fixed panel is in the later cell.
		for x in [0.5, -0.5, -1.0, 0.0] {
			let mut model = ModelBuilder::new("Panels");
			for (name, at, color) in [("Fixed", 1.0, [25, 75, 240]), ("Moving", x, [230, 40, 25])] {
				model.part(&PartSpec { name: name.into(), cframe: Affine3A::from_translation(Vec3::new(at, 0.0, -0.2)), size: Vec3::new(4.0, 4.0, 0.4), color, cast_shadow: false, ..Default::default() });
			}
			let scene = crate::scene::extract::extract(&model.into_document());
			let sky = renderer.prepare_environment(&scene);
			let (mut views, mut stats) = renderer.submit_frame(&scene, std::slice::from_ref(&request), sky, None, Default::default(), None, Some((&kept, false))).unwrap();
			let rgba = views.pop().unwrap().finish(&mut stats).unwrap().rgba;
			let pixel = &rgba[(32 * 64 + 32) * 4..][..3];
			assert_eq!(pixel[0] > pixel[2], x >= 0.0, "panel at {x}: {pixel:?}");
			let last = kept.geometry.last.lock();
			let last = last.as_ref().expect("clip frame");
			assert_eq!(last.offsets, super::Layout::of(&last.geometry.parts).offsets, "panel at {x}");
		}
	}

	/// A clip's frames prepared from its last frame (its unchanged parts taken by their bytes, the
	/// layout patched) draw what each frame drawn alone does: parts moving, one turning see-through,
	/// one more part (laid out anew), and back.
	#[test]
	fn a_clip_frame_from_the_last_one_draws_as_it_alone() {
		let state = FixtureState::new("clip-geometry");
		let renderer = state.renderer();
		let request = ViewRequest { width: 256, height: 144, camera: CameraSpec::LookAt { eye: [0.0, 8.0, -16.0], target: [0.0, 1.0, 2.0], fov: 70.0 }, ..Default::default() };
		let kept = ClipKept::new();
		let frame = |scene: &crate::scene::Scene, kept: Option<&ClipKept>| {
			let sky = renderer.prepare_environment(scene);
			let (mut views, mut stats) = renderer.submit_frame(scene, std::slice::from_ref(&request), sky, None, Default::default(), None, kept.map(|kept| (kept, false))).unwrap();
			views.pop().unwrap().finish(&mut stats).unwrap().rgba
		};
		let mut patched = 0;
		for (x, see_through, extra) in [(-6.0, false, false), (-4.0, false, false), (-2.0, false, false), (-2.0, true, false), (0.0, true, false), (1.0, false, true), (2.0, false, true), (3.0, false, false)] {
			let scene = row(x, see_through, extra);
			let from_last = frame(&scene, Some(&kept));
			assert!(from_last == frame(&scene, None), "the frame at {x} (see-through {see_through}, extra {extra}) from the last frame is the one drawn alone");
			patched += usize::from(kept.geometry.last.lock().as_ref().is_some_and(|last| last.moving));
		}
		assert!(patched >= 4, "frames were made from the last frame ({patched})");
	}
