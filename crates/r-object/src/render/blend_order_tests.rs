	use super::*;
	use crate::render::fixture_state::{file_uri, offline_renderer};
	use crate::scene::build::{ModelBuilder, PartSpec};
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint, ContentId, NumberRange, NumberSequence, NumberSequenceKeypoint, Variant};

	/// A see-through part (Transparency 0.3, its top face at y 0, 40 x 24 studs) with four unlit red beams
	/// 0.1 over the face at x -15, -5, 5 and 15, each facing the camera and ordered whole: a beam is drawn over the face or
	/// under it by its depth along the camera's forward axis against the part's middle's, not by their
	/// distances from the eye (blend-depth-order, the engine 0.747, rows x -15 / -5 / 5 / 15). By distance
	/// the second and third cases read over in every row and the fourth under at x -15 and 15. Drawn once
	/// with the beams and once with an emitter's still particles in their place: both take the one key.
	#[test]
	fn a_see_through_part_and_effects_order_by_depth_along_the_cameras_forward_axis() {
		let (state, renderer) = offline_renderer("blend-order");
		const ROWS: [f32; 4] = [-15.0, -5.0, 5.0, 15.0];
		// each row a little further across, so that from a low eye no beam stands before the next row's
		const STAGGER: f32 = 0.6;
		let white = state.path().join("white.png");
		crate::output::write_png(&white, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
		let white = file_uri(&white);
		let scene = |height: f32, emitters: bool| {
			let mut model = ModelBuilder::new("Order");
			model.part(&PartSpec { name: "Water".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -height * 0.5, 0.0)), size: Vec3::new(40.0, height, 24.0), color: [0, 110, 255], transparency: 0.3, cast_shadow: false, ..Default::default() });
			let red = Color3::new(1.0, 0.0, 0.0);
			for x in ROWS {
				let holder = model.part(&PartSpec { name: "Holder".into(), cframe: Affine3A::from_translation(Vec3::new(x, 0.1, x * STAGGER)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
				if emitters {
					// ten particles that stay where they were emitted: a red square 2 studs across at the holder
					model.child(
						holder,
						InstanceBuilder::new("ParticleEmitter")
							.with_property("Texture", ContentId::from(white.clone()))
							.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, red), ColorSequenceKeypoint::new(1.0, red)] })
							.with_property("Size", NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 2.0, 0.0), NumberSequenceKeypoint::new(1.0, 2.0, 0.0)] })
							.with_property("Lifetime", NumberRange::new(5.0, 5.0))
							.with_property("Speed", NumberRange::new(0.0, 0.0))
							.with_property("Rate", 2.0f32)
							.with_property("LightEmission", 0.0f32)
							.with_property("LightInfluence", 0.0f32),
					);
					continue;
				}
				let end =|z: f32| InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(0.0, 0.0, z))));
				let (a0, a1) = (model.child(holder, end(-1.5)), model.child(holder, end(1.5)));
				model.child(
					holder,
					InstanceBuilder::new("Beam")
						.with_property("Attachment0", Variant::Ref(a0))
						.with_property("Attachment1", Variant::Ref(a1))
						.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, red), ColorSequenceKeypoint::new(1.0, red)] })
						.with_property("Transparency", NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 0.0, 0.0), NumberSequenceKeypoint::new(1.0, 0.0, 0.0)] })
						.with_property("Width0", 2.0f32)
						.with_property("Width1", 2.0f32)
						.with_property("FaceCamera", true)
						.with_property("LightEmission", 0.0f32)
						.with_property("LightInfluence", 0.0f32),
				);
			}
			crate::scene::extract::extract(&model.into_document())
		};
		const SIZE: (u32, u32) = (320, 180);
		// (the part's height, the eye, where it looks, the field of view, each row over the face)
		type Case = (f32, [f32; 3], [f32; 3], f32, [bool; 4]);
		let cases: [Case; 4] = [
			(180.0, [-32.0, 6.0, 0.0], [0.0, 0.0, 0.0], 50.0, [true, true, true, true]),
			(180.0, [-32.0, 6.0, 0.0], [0.0, 10.0, 0.0], 75.0, [true, false, false, false]),
			(180.0, [-150.0, 12.0, 0.0], [0.0, 0.0, 0.0], 16.0, [true, true, true, false]),
			(0.4, [0.0, 100.0, 0.0], [0.0, 0.0, 0.0], 30.0, [true, true, true, true]),
		];
		for (emitters, (height, eye, target, fov, over)) in [false, true].into_iter().flat_map(|emitters| cases.map(|case| (emitters, case))) {
			let effects = if emitters { "emitters" } else { "beams" };
			let spec = CameraSpec::LookAt { eye, target, fov };
			let view = ViewRequest { width: SIZE.0, height: SIZE.1, camera: spec.clone(), background: Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
			let (images, _) = renderer.render(&scene(height, emitters), &[view]).unwrap();
			let project = spec.place(None, SIZE.0, SIZE.1).view_projection(SIZE.0 as f32 / SIZE.1 as f32);
			let mut read = Vec::new();
			let drawn: Vec<bool> = ROWS
				.iter()
				.map(|&x| {
					let clip = project * Vec3::new(x, 0.1, x * STAGGER).extend(1.0);
					let (column, row) = (((clip.x / clip.w * 0.5 + 0.5) * SIZE.0 as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * SIZE.1 as f32) as usize);
					let pixel = &images[0].rgba[(row * SIZE.0 as usize + column) * 4..][..3];
					read.push([pixel[0], pixel[1], pixel[2]]);
					assert!(pixel[0] > 60, "{effects}, eye {eye:?} looking at {target:?}: nothing drawn at x {x} ({pixel:?})");
					// its own red, or that under 0.7 of the part's blue
					pixel[2] < 60
				})
				.collect();
			assert_eq!(drawn, over, "{effects}, part {height} studs tall, eye {eye:?} looking at {target:?}: the rows drawn over the face (read {read:?})");
		}
	}

	#[test]
	fn the_blend_order_runs_legacy_effects_apart() {
		assert_eq!(blend_runs(&[]), vec![BlendRun::Blended(0..0)]);
		assert_eq!(blend_runs(&[false, false]), vec![BlendRun::Blended(0..2)]);
		assert_eq!(blend_runs(&[true, false]), vec![BlendRun::Blended(0..0), BlendRun::Legacy(0..1), BlendRun::Blended(1..2)]);
		assert_eq!(blend_runs(&[false, true, true, false, true]), vec![BlendRun::Blended(0..1), BlendRun::Legacy(1..3), BlendRun::Blended(3..4), BlendRun::Legacy(4..5)]);
	}

	/// A red square 36 studs out with ZOffset 10 behind a 10 x 10 opaque block 30 studs out: a Roblox
	/// client's occlusion culling drops it where it stands, before its offset would bring it in front
	/// (`fixtures/draw-order.luau` "cull"); one reaching past the block's edge draws over it; without the
	/// block it draws.
	#[test]
	fn an_effect_behind_an_occluder_is_culled_before_its_zoffset() {
		let (state, renderer) = offline_renderer("zoffset-cull");
		let white = state.path().join("white.png");
		crate::output::write_png(&white, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
		let white = file_uri(&white);
		let red = Color3::new(1.0, 0.0, 0.0);
		// (the square's place across the view, whether the block stands)
		let scene = |x: f32, wall: bool| {
			let mut model = ModelBuilder::new("Cull");
			if wall {
				model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, 30.0)), size: Vec3::new(10.0, 10.0, 1.0), color: [128, 128, 128], cast_shadow: false, ..Default::default() });
			}
			let holder = model.part(&PartSpec { name: "Holder".into(), cframe: Affine3A::from_translation(Vec3::new(x, 0.0, 36.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(
				holder,
				InstanceBuilder::new("ParticleEmitter")
					.with_property("Texture", ContentId::from(white.clone()))
					.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, red), ColorSequenceKeypoint::new(1.0, red)] })
					.with_property("Size", NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 1.0, 0.0), NumberSequenceKeypoint::new(1.0, 1.0, 0.0)] })
					.with_property("Lifetime", NumberRange::new(5.0, 5.0))
					.with_property("Speed", NumberRange::new(0.0, 0.0))
					.with_property("Rate", 2.0f32)
					.with_property("ZOffset", 10.0f32)
					.with_property("LightEmission", 0.0f32)
					.with_property("LightInfluence", 0.0f32),
			);
			crate::scene::extract::extract(&model.into_document())
		};
		const SIZE: (u32, u32) = (160, 120);
		let spec = CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: [0.0, 0.0, 1.0], fov: 50.0 };
		let project = spec.place(None, SIZE.0, SIZE.1).view_projection(SIZE.0 as f32 / SIZE.1 as f32);
		let red_at = |x: f32, wall: bool| {
			let view = ViewRequest { width: SIZE.0, height: SIZE.1, camera: spec.clone(), background: Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
			let (images, _) = renderer.render(&scene(x, wall), &[view]).unwrap();
			let clip = project * Vec3::new(x, 0.0, 36.0).extend(1.0);
			let (column, row) = (((clip.x / clip.w * 0.5 + 0.5) * SIZE.0 as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * SIZE.1 as f32) as usize);
			let pixel = &images[0].rgba[(row * SIZE.0 as usize + column) * 4..][..3];
			pixel[0] > 120 && pixel[1] < 60
		};
		assert!(red_at(0.0, false), "the square in the open");
		assert!(!red_at(0.0, true), "the square wholly behind the block");
		assert!(red_at(5.0, true), "the square reaching past the block's edge, over it");
	}

	/// A half-transparent Brick SpecialMesh plate drawn 5 studs nearer than its part by its Offset, with a red square
	/// 1 stud behind the plate (4 nearer than the part): a Roblox client sorts the plate where it is drawn, so the
	/// square shows under it, tinted by its gray (`fixtures/draw-order.luau` "msort" mspecial); a square just before
	/// the plate shows over it, pure red.
	#[test]
	fn a_special_mesh_sorts_where_its_offset_draws_it() {
		let (state, renderer) = offline_renderer("special-sort");
		let white = state.path().join("white.png");
		crate::output::write_png(&white, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
		let white = file_uri(&white);
		let red = Color3::new(1.0, 0.0, 0.0);
		// (the square's depth)
		let scene = |depth: f32| {
			let mut model = ModelBuilder::new("Sort");
			let plate = model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, 20.0)), size: Vec3::new(16.0, 3.0, 0.2), color: [128, 128, 128], transparency: 0.5, cast_shadow: false, ..Default::default() });
			model.child(plate, InstanceBuilder::new("SpecialMesh").with_property("MeshType", rbx_dom_weak::types::Enum::from_u32(6)).with_property("Offset", rbx_dom_weak::types::Vector3::new(0.0, 0.0, -5.0)));
			let holder = model.part(&PartSpec { name: "Holder".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, depth)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(
				holder,
				InstanceBuilder::new("ParticleEmitter")
					.with_property("Texture", ContentId::from(white.clone()))
					.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, red), ColorSequenceKeypoint::new(1.0, red)] })
					.with_property("Size", NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 0.5, 0.0), NumberSequenceKeypoint::new(1.0, 0.5, 0.0)] })
					.with_property("Lifetime", NumberRange::new(5.0, 5.0))
					.with_property("Speed", NumberRange::new(0.0, 0.0))
					.with_property("Rate", 2.0f32)
					.with_property("LightEmission", 0.0f32)
					.with_property("LightInfluence", 0.0f32),
			);
			crate::scene::extract::extract(&model.into_document())
		};
		const SIZE: (u32, u32) = (160, 120);
		let spec = CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: [0.0, 0.0, 1.0], fov: 30.0 };
		let centre = |depth: f32| {
			let view = ViewRequest { width: SIZE.0, height: SIZE.1, camera: spec.clone(), background: Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
			let (images, _) = renderer.render(&scene(depth), &[view]).unwrap();
			let pixel = &images[0].rgba[((SIZE.1 / 2) * SIZE.0 + SIZE.0 / 2) as usize * 4..][..3];
			[pixel[0], pixel[1], pixel[2]]
		};
		let (behind, before) = (centre(16.0), centre(14.95));
		assert!(behind[0] > 100 && behind[1] > 15, "the square behind the plate drawn under it: {behind:?}");
		assert!(before[0] > 150 && before[1] < 8, "the square before the plate drawn over it: {before:?}");
	}

	#[test]
	fn id_pipelines_build_lazily_on_first_id_or_highlight_render() {
		let (_state, renderer) = offline_renderer("lazy-ids");
		assert!(renderer.ids.get().is_none(), "IdPipelines should not compile before first use");

		let mut model = ModelBuilder::new("Box");
		model.part(&PartSpec { name: "Block".into(), ..Default::default() });
		let scene = crate::scene::extract::extract(&model.into_document());
		let plain = ViewRequest { width: 64, height: 64, msaa: 1, bloom: false, ..Default::default() };
		let _ = renderer.render(&scene, std::slice::from_ref(&plain)).unwrap();
		assert!(renderer.ids.get().is_none(), "plain render without Highlights, --ids, or --layers must leave IdPipelines uncompiled");

		let with_ids = ViewRequest { ids: true, ..plain };
		let (images, _) = renderer.render(&scene, std::slice::from_ref(&with_ids)).unwrap();
		assert!(images[0].ids.is_some());
		assert!(renderer.ids.get().is_some(), "--ids render must lazily initialize IdPipelines");

	}
