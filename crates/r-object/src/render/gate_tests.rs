	use super::*;
	use crate::render::fixture_state::FixtureState;

	/// An offline renderer on a device of its own (the tests count the targets kept) and the scene of a plate.
	fn plate(name: &str) -> (FixtureState, Renderer, Scene) {
		let state = FixtureState::new(name);
		let gpu = Arc::new(Gpu::new().expect("a GPU (or the software adapter)"));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(gpu, assets).expect("a renderer");
		let mut model = crate::scene::build::ModelBuilder::new("Plate");
		model.part(&crate::scene::build::PartSpec { name: "Plate".into(), size: glam::Vec3::new(8.0, 1.0, 8.0), ..Default::default() });
		(state, renderer, crate::scene::extract::extract(&model.into_document()))
	}

	/// A draw's targets as `target_sets` estimates them, against what the pool holds after the draw, and
	/// draws admitted by the gate drawing what they draw without it.
	#[test]
	fn a_draw_takes_no_more_than_its_targets_estimate_and_the_gate_changes_no_pixel() {
		let (_state, renderer, scene) = plate("gate");
		let camera = CameraSpec::LookAt { eye: [12.0, 10.0, -12.0], target: [0.0; 3], fov: 70.0 };
		let views = [ViewRequest { width: 640, height: 360, camera: camera.clone(), ..Default::default() }, ViewRequest { width: 320, height: 320, supersample: 2, camera, ..Default::default() }];
		let sets = renderer.target_sets(&views);
		assert_eq!(sets.iter().map(|set| set.key).collect::<Vec<_>>(), [(640, 360, 4), (640, 640, 4)]);
		assert!(sets.iter().all(|set| !set.kept));
		let gate = crate::budget::GpuGate::default();
		let (gated, _) = renderer.render_gated(&scene, &views, Some(&gate)).unwrap();
		let (kept_textures, kept_bytes, _, _) = renderer.reuse.stats();
		let estimate: u64 = sets.iter().map(|set| set.bytes).sum();
		assert!(kept_textures > 0 && kept_bytes <= estimate, "the draw kept {kept_bytes} bytes of targets, estimated {estimate}");
		assert!(renderer.target_sets(&views).iter().all(|set| set.kept), "both sizes' sets kept for the next draw");
		assert_eq!((gate.status()["admitted"].as_u64(), gate.status()["drawing"].as_u64()), (Some(1), Some(0)));
		let (plain, _) = renderer.render(&scene, &views).unwrap();
		assert!(gated.iter().zip(&plain).all(|(gated, plain)| gated.rgba == plain.rgba), "the same pixels through the gate");
	}

	/// Where the gate takes only so many draws at once, a still's draw keeps its place until its views
	/// are read back; a gate held by memory, read or unseen, gives it back once they are submitted. One
	/// admission either way, the same pixels, and a draw whose views fail to read back leaves its place.
	#[test]
	fn a_still_keeps_its_place_at_a_counting_gate_until_it_is_read_back() {
		use crate::budget::{DrawLimits, GpuGate};
		let (_state, renderer, scene) = plate("gate-readback");
		let views = [ViewRequest { width: 320, height: 180, camera: CameraSpec::LookAt { eye: [12.0, 10.0, -12.0], target: [0.0; 3], fov: 70.0 }, ..Default::default() }];
		let (plain, _) = renderer.render(&scene, &views).unwrap();
		for (limits, held) in [(DrawLimits { always: 1, unseen: 0 }, 1), (DrawLimits { always: 2, unseen: 0 }, 1), (DrawLimits::default(), 0), (DrawLimits { always: 0, unseen: 2 }, 0)] {
			let gate = GpuGate::limited(limits);
			let mut drawing = None;
			let (gated, _) = renderer
				.render_read(&scene, &views, Some(&gate), |pending, stats| {
					drawing = gate.status()["drawing"].as_u64();
					pending.into_iter().map(|view| view.finish(stats)).collect()
				})
				.unwrap();
			assert_eq!(drawing, Some(held), "the draws at the gate while a still's views are read back ({limits:?})");
			assert_eq!((gate.status()["admitted"].as_u64(), gate.status()["drawing"].as_u64()), (Some(1), Some(0)), "{limits:?}");
			assert!(gated[0].rgba == plain[0].rgba, "the same pixels through the gate ({limits:?})");
		}
		let gate = GpuGate::limited(DrawLimits { always: 1, unseen: 0 });
		assert!(renderer.render_read(&scene, &views, Some(&gate), |_, _| Err(anyhow!("the readback failed"))).is_err());
		assert_eq!((gate.status()["admitted"].as_u64(), gate.status()["drawing"].as_u64()), (Some(1), Some(0)));
	}

	/// `relieve` while a draw runs (a draw short of GPU memory beside a game, a busy service's check each
	/// second) keeps the scratch targets the draw holds, so a draw beside it takes them and makes no second
	/// set, and what it let go of is made again for the next draw with the same pixels.
	#[test]
	fn relieving_keeps_the_targets_a_draw_holds_and_changes_no_pixel() {
		let (_state, renderer, scene) = plate("relieve");
		let views = [ViewRequest { width: 320, height: 180, camera: CameraSpec::LookAt { eye: [12.0, 10.0, -12.0], target: [0.0; 3], fov: 70.0 }, ..Default::default() }];
		let (before, _) = renderer.render(&scene, &views).unwrap();
		assert!(renderer.target_sets(&views).iter().all(|set| set.kept));
		let target = wgpu::TextureDescriptor {
			label: Some("held"),
			size: wgpu::Extent3d { width: 48, height: 16, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: wgpu::TextureFormat::Rgba16Float,
			usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
			view_formats: &[],
		};
		let drawing = renderer.reuse.lease(&renderer.gpu);
		let held = drawing.scratch(&target);
		assert!(renderer.relieve(u64::MAX) > 0);
		assert!(renderer.target_sets(&views).iter().all(|set| !set.kept), "the targets no draw holds were let go of");
		assert!(renderer.reuse.lease(&renderer.gpu).scratch(&target) == held, "a draw beside the one holding a target made a second");
		drop(drawing);
		let (after, _) = renderer.render(&scene, &views).unwrap();
		assert!(before.iter().zip(&after).all(|(before, after)| before.rgba == after.rgba), "other pixels once what relieve let go of was made again");
	}
