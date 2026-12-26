	use crate::render::documented_tests::lit;
	use crate::render::fixture_state::FixtureState;
	use crate::render::lightgrid::tests::random_shares;
	use glam::{Affine3A, Quat, Vec3};
	use rbx_dom_weak::types::Enum;

	use super::super::camera::CameraSpec;
	use super::super::{Background, ClipKept, ViewRequest};
	use super::KeptShadows;
	use crate::scene::build::{ModelBuilder, PartSpec};

	/// A dim room under the sun (its cascades' shadows) and two shadowed PointLights, a SpotLight and a SurfaceLight, frame
	/// `frame` of its parts moving: blocks circling under each light and through the point lights' faces, one still from
	/// frame 4 to 18 (long enough to settle into the static depth, then taken out of it) and from 40 on, one turning in
	/// place, and from frame 22 one more part (the parts' draws laid out anew).
	fn room(frame: usize) -> crate::scene::Scene {
		room_in(frame, None)
	}

	/// [`room`] in a ball 400 studs across round it all, turned by `shell` radians about Y.
	fn room_in(frame: usize, shell: Option<f32>) -> crate::scene::Scene {
		let t = frame as f32;
		let mut model = ModelBuilder::new("KeptShadows");
		let part = |name: &str, cframe: Affine3A, size: Vec3| PartSpec { name: name.into(), cframe, size, color: [255; 3], material: 272, ..Default::default() };
		model.part(&part("Floor", Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), Vec3::new(140.0, 1.0, 140.0)));
		for (index, (x, z)) in [(-12.0, 9.0), (10.0, -14.0), (34.0, 8.0), (-34.0, -6.0), (4.0, 20.0)].into_iter().enumerate() {
			model.part(&part(&format!("Block{index}"), Affine3A::from_translation(Vec3::new(x, 2.0, z)), Vec3::new(3.0, 4.0, 2.0)));
		}
		let lamp = |model: &mut ModelBuilder, name: &str, at: Vec3, size: Vec3| model.part(&PartSpec { name: name.into(), cframe: Affine3A::from_translation(at), size, transparency: 1.0, cast_shadow: false, ..Default::default() });
		let point = lamp(&mut model, "PointLamp", Vec3::new(0.0, 9.0, 0.0), Vec3::ONE);
		model.child(point, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 50.0f32).with_property("Brightness", 4.0f32));
		let second = lamp(&mut model, "PointLamp2", Vec3::new(20.0, 7.0, 24.0), Vec3::ONE);
		model.child(second, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 30.0f32).with_property("Brightness", 4.0f32));
		let spot = lamp(&mut model, "SpotLamp", Vec3::new(34.0, 12.0, 0.0), Vec3::ONE);
		model.child(spot, rbx_dom_weak::InstanceBuilder::new("SpotLight").with_property("Shadows", true).with_property("Range", 40.0f32).with_property("Angle", 80.0f32).with_property("Face", Enum::from_u32(4)).with_property("Brightness", 4.0f32));
		let surface = lamp(&mut model, "SurfaceLamp", Vec3::new(-34.0, 8.0, 0.0), Vec3::new(4.0, 1.0, 4.0));
		model.child(surface, rbx_dom_weak::InstanceBuilder::new("SurfaceLight").with_property("Shadows", true).with_property("Range", 30.0f32).with_property("Angle", 100.0f32).with_property("Face", Enum::from_u32(4)).with_property("Brightness", 4.0f32));
		let around = |centre: Vec3, radius: f32, speed: f32| centre + Vec3::new(radius * (t * speed).cos(), 0.0, radius * (t * speed).sin());
		model.part(&part("Circling", Affine3A::from_translation(around(Vec3::new(0.0, 2.0, 0.0), 11.0, 0.35)), Vec3::new(2.0, 4.0, 2.0)));
		model.part(&part("Above", Affine3A::from_translation(around(Vec3::new(0.0, 9.0, 0.0), 4.0, 0.5)), Vec3::splat(1.5)));
		model.part(&part("UnderSpot", Affine3A::from_translation(around(Vec3::new(34.0, 2.0, 0.0), 6.0, 0.45)), Vec3::new(2.0, 3.0, 2.0)));
		model.part(&part("UnderSurface", Affine3A::from_translation(around(Vec3::new(-34.0, 2.0, 0.0), 5.0, 0.4)), Vec3::new(2.0, 3.0, 2.0)));
		model.part(&part("UnderSecond", Affine3A::from_translation(around(Vec3::new(20.0, 1.5, 24.0), 5.0, 0.55)), Vec3::new(1.5, 3.0, 1.5)));
		// still from frame 4 to 18, and from 40 on
		let held = if (4..18).contains(&frame) { 4.0 } else { t.min(40.0) };
		model.part(&part("Pausing", Affine3A::from_translation(Vec3::new(-6.0 + 0.6 * held, 1.5, -6.0)), Vec3::splat(3.0)));
		model.part(&part("Turning", Affine3A::from_rotation_translation(Quat::from_rotation_y(t * 0.3), Vec3::new(6.0, 3.0, 4.0)), Vec3::new(6.0, 0.5, 1.0)));
		if frame >= 22 {
			model.part(&part("Late", Affine3A::from_translation(Vec3::new(-3.0, 1.0, 12.0)), Vec3::splat(2.0)));
		}
		if let Some(turn) = shell {
			model.part(&PartSpec { shape: Some(0), ..part("Shell", Affine3A::from_rotation_translation(Quat::from_rotation_y(turn), Vec3::new(0.0, 4.0, 0.0)), Vec3::splat(400.0)) });
		}
		dim(model)
	}

	/// The scene of `model` under a dim afternoon sun with shadows, and no other light than its own.
	fn dim(model: ModelBuilder) -> crate::scene::Scene {
		lit(model, |environment| (environment.brightness, environment.clock_time, environment.global_shadows, environment.sun_shadow_maps) = (0.4, 15.0, true, true))
	}

	/// A point or spot light's maps are drawn with places given from its origin and read with places in the world: both put a place on
	/// the same spot of the map wherever between two texels the light stands (drawn from its own place and read from the rounded one,
	/// a shadow's edge fell up to a texel off).
	#[test]
	fn a_lamps_maps_are_read_where_they_are_drawn() {
		use super::super::{ShadowLight, light_shadow_matrices_about, light_shadow_matrices_at};
		for side in [128, 256, 384] {
			for (origin, aim) in [
				(Vec3::new(-2.83, 1.16, -0.14), glam::Vec4::ZERO),
				(Vec3::new(41.237, 9.519, -63.333), glam::Vec4::ZERO),
				(Vec3::new(3.004, 0.991, -2.117), glam::Vec4::new(0.6, -0.8, 0.0, 1.2)),
			] {
				let light = ShadowLight { origin, reach: 20.0, aim, near: 0.05, face: 0.0, range: 20.0, side, blur: 0.0823, across: 1.05 };
				let texel = light.texel() / light.across;
				for (drawn, read) in light_shadow_matrices_about(&light).iter().zip(&light_shadow_matrices_at(&light)) {
					for from in [Vec3::new(4.0, 1.3, -0.7), Vec3::new(-5.0, 2.0, 3.0), Vec3::new(0.4, -6.0, 1.1), Vec3::new(1.7, 7.0, -2.0), Vec3::new(1.0, 2.0, 8.0), Vec3::new(-2.0, 0.5, -9.0)] {
						let (drawn, read) = (*drawn * from.extend(1.0), *read * (origin + from).extend(1.0));
						if read.w < 0.1 {
							continue;
						}
						let apart = (drawn.truncate() / drawn.w - read.truncate() / read.w).truncate().abs().max_element();
						assert!(apart < 0.02 * texel, "side {side}, light at {origin}: {from} is drawn {} texels from where it is read", apart / texel);
					}
				}
			}
		}
	}

	/// A live view's light shadows drawn with the static casters kept apart (each face drawn again only where a changed
	/// part covered or covers it, from its static casters' depth) are the bytes of the frames drawing every shadow map
	/// whole (the kept maps of whole lights, and a render keeping nothing), frame after frame of the room's parts moving,
	/// settling, moving again and being added to; and the frames did draw from kept faces.
	/// The texels a box can cover in a point light's face ([`super::Rect::within`]) hold every point of it the face's
	/// rasteriser keeps (past the near plane, within the face): boxes about a light at random places and sizes, beside
	/// it, around it and behind its faces' eyes, each point of a 9 x 9 x 9 grid through each box projected into each
	/// face. A rod beside the light through two faces' eye planes covers a strip of each (where a box reaching behind a
	/// face's eye took the whole face), and a box wholly behind a face's eye covers none of it.
	#[test]
	fn a_casters_texels_hold_all_it_can_cover() {
		use super::super::{ShadowLight, light_shadow_matrices_at};
		use super::Rect;
		let size = 512u32;
		let light = ShadowLight { origin: Vec3::new(3.0, 7.0, -2.0), reach: 40.0, aim: glam::Vec4::ZERO, near: 0.05, face: 0.0, range: 40.0, side: 384, blur: 0.0823, across: 1.191_753_6 };
		let faces = light_shadow_matrices_at(&light);
		let mut next = random_shares(0x9e37_79b9);
		let corners = |centre: Vec3, extent: Vec3| std::array::from_fn::<Vec3, 8, _>(|index| centre + extent * Vec3::new(if index & 1 == 0 { -1.0 } else { 1.0 }, if index & 2 == 0 { -1.0 } else { 1.0 }, if index & 4 == 0 { -1.0 } else { 1.0 }));
		let mut kept = 0usize;
		for case in 0..400 {
			let reach = if case % 4 == 0 { 2.0 } else { 15.0 };
			let centre = light.origin + Vec3::new(next() * 2.0 - 1.0, next() * 2.0 - 1.0, next() * 2.0 - 1.0) * reach;
			let extent = Vec3::new(0.05 + next() * 3.0, 0.05 + next() * 3.0, 0.05 + next() * 3.0);
			let box_corners = corners(centre, extent);
			for face in &faces {
				let rect = Rect::within(box_corners, face, size, light.near);
				for (i, j, k) in (0..729).map(|n| (n % 9, n / 9 % 9, n / 81)) {
					let point = centre + extent * (Vec3::new(i as f32, j as f32, k as f32) / 4.0 - 1.0);
					let clip = *face * point.extend(1.0);
					if clip.z < 0.0 || clip.x.abs() > clip.w || clip.y.abs() > clip.w {
						continue;
					}
					let (x, y) = ((clip.x / clip.w * 0.5 + 0.5) * size as f32, (0.5 - clip.y / clip.w * 0.5) * size as f32);
					kept += 1;
					assert!(x >= rect.x0 as f32 && x <= rect.x1 as f32 && y >= rect.y0 as f32 && y <= rect.y1 as f32, "case {case}: {point} at ({x}, {y}) outside {rect:?}");
				}
			}
		}
		assert!(kept > 100_000, "{kept} points kept");
		// a rod 1.5 studs beside the light along x, through the +x and -x faces' eye planes (x = the light's) and seen in
		// both: each takes the strip along its edge nearest the rod
		let rod = corners(light.origin + Vec3::new(0.0, 0.0, 1.5), Vec3::new(1.5, 0.3, 0.3));
		for face in &faces[..2] {
			let rect = Rect::within(rod, face, size, light.near);
			assert!(rod.iter().any(|corner| (*face * corner.extend(1.0)).w < 0.0), "the rod reaches behind the face's eye");
			assert!(!rect.is_empty() && rect.x1 - rect.x0 < size / 4, "{rect:?}: not a strip of the face");
		}
		// wholly behind the +x face's eye
		let behind = corners(light.origin - Vec3::new(5.0, 0.0, 0.0), Vec3::splat(1.0));
		assert!(Rect::within(behind, &faces[0], size, light.near).is_empty());
	}

	/// No point a light's face keeps lies farther from the light than [`super::farthest_kept`]: points about point and
	/// spot lights at random, those each face keeps (past its near plane, before its far one, within its sides), and some
	/// of them past four fifths of it.
	#[test]
	fn a_face_keeps_nothing_past_its_farthest() {
		use super::super::{ShadowLight, light_shadow_matrices_at};
		let mut next = random_shares(0x51ed_270b);
		let lights = [
			ShadowLight { origin: Vec3::new(3.0, 7.0, -2.0), reach: 40.0, aim: glam::Vec4::ZERO, near: 0.05, face: 0.0, range: 40.0, side: 384, blur: 0.0823, across: 1.191_753_6 },
			ShadowLight { origin: Vec3::new(-50.0, 12.0, 8.0), reach: 25.0, aim: glam::Vec4::new(0.0, -1.0, 0.0, 40f32.to_radians().tan()), near: 0.05, face: 0.0, range: 25.0, side: 384, blur: 0.141, across: 40f32.to_radians().tan() },
			ShadowLight { origin: Vec3::new(0.0, 3.0, 90.0), reach: 12.0, aim: glam::Vec4::new(0.6, -0.8, 0.0, 1.2), near: 0.3, face: 0.0, range: 12.0, side: 384, blur: 0.141, across: 1.2 },
		];
		for light in &lights {
			let faces = light_shadow_matrices_at(light);
			let count = if light.aim.w > 0.0 { 1 } else { 6 };
			for face in &faces[..count] {
				let farthest = super::farthest_kept(face, light.origin);
				let mut most = 0.0f32;
				for _ in 0..40_000 {
					let point = light.origin + (Vec3::new(next(), next(), next()) * 2.0 - 1.0) * light.reach * 2.0;
					let clip = *face * point.extend(1.0);
					if clip.z < 0.0 || clip.z > clip.w || clip.x.abs() > clip.w || clip.y.abs() > clip.w {
						continue;
					}
					let distance = point.distance(light.origin);
					assert!(distance <= farthest, "{point} kept {distance} from the light, past {farthest}");
					most = most.max(distance);
				}
				assert!(most > farthest * 0.8, "the farthest kept {most} of {farthest}");
			}
		}
	}

	/// A ball round the room's four lights, turning every frame, is none of their casters: no face reaches its triangles
	/// (each light's farthest kept point lies inside its hollow), so the lights draw again just what they draw with it
	/// still, and the frames are the bytes of a render keeping nothing (which draws it into every face).
	#[test]
	fn a_shell_round_the_lights_casts_into_none_of_their_faces() {
		let _one = crate::render::recorded_pictures::one_at_a_time();
		let state = FixtureState::new("kept-shell");
		let renderer = state.renderer();
		let views = [ViewRequest { width: 192, height: 192, camera: CameraSpec::LookAt { eye: [0.0, 60.0, 0.01], target: [0.0, 0.0, 0.0], fov: 80.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() }];
		// (one after another, for what each keeps is 0.4 GB of maps)
		let clip = |turn: f32| {
			let kept = ClipKept::live();
			let frames = (0..26).map(|frame| {
				let (images, _) = renderer.render_kept(&room_in(frame, Some(frame as f32 * turn)), &views, &kept).unwrap();
				let counts = kept.shadows.state.lock().lights.as_ref().expect("the lights' maps kept").counts;
				(images, counts)
			});
			frames.collect::<Vec<_>>()
		};
		let (still, turning) = (clip(0.0), clip(0.4));
		for (frame, ((from_turning, counts), (_, still))) in turning.iter().zip(&still).enumerate() {
			let (fresh, _) = renderer.render(&room_in(frame, Some(frame as f32 * 0.4)), &views).unwrap();
			let lit = from_turning[0].rgba.chunks(4).filter(|pixel| pixel[0] > 8).count();
			assert!(lit > 1000, "frame {frame}: the lights reach the floor ({lit} pixels lit)");
			let differing = from_turning[0].rgba.chunks(4).zip(fresh[0].rgba.chunks(4)).filter(|(a, b)| a != b).count();
			assert_eq!(differing, 0, "frame {frame}: the kept faces differ from a render keeping nothing");
			assert_eq!(counts, still, "frame {frame}: the turning shell drew faces again (lights drawn whole, faces in part, draws, texels)");
		}
	}

	/// A face's changed rectangles ([`super::Rects`]) each hold whole every rectangle added, lie apart and are at most
	/// `Rects::MOST`: 2,000 rectangles added at random places and sizes, 40 to a set, each set checked after each one.
	#[test]
	fn changed_rects_cover_what_was_added() {
		use super::{Rect, Rects};
		let mut seed = 0x2545_f491u32;
		let mut next = move |most: u32| {
			seed ^= seed << 13;
			seed ^= seed >> 17;
			seed ^= seed << 5;
			seed % most
		};
		for _ in 0..50 {
			let (mut rects, mut added) = (Rects::default(), Vec::new());
			for _ in 0..40 {
				let (x0, y0) = (next(1000), next(1000));
				let wide = if next(4) == 0 { 400 } else { 40 };
				let rect = Rect { x0, y0, x1: x0 + 1 + next(wide), y1: y0 + 1 + next(40) };
				rects.add(rect);
				added.push(rect);
				let held: Vec<Rect> = rects.iter().copied().collect();
				assert!(held.len() <= Rects::MOST);
				for (index, a) in held.iter().enumerate() {
					assert!(held[index + 1..].iter().all(|b| !a.overlaps(b)), "{held:?} overlap");
				}
				for rect in &added {
					assert!(held.iter().any(|held| held.x0 <= rect.x0 && rect.x1 <= held.x1 && held.y0 <= rect.y0 && rect.y1 <= held.y1), "{rect:?} not within one of {held:?}");
				}
			}
		}
	}

	/// Parts laid out in another order keep each draw's place within its part; a part that draws another number of times
	/// leaves nothing to follow.
	#[test]
	fn draws_are_followed_into_another_order() {
		use super::Slots;
		assert!(matches!(Slots::between(&[0, 1, 1, 2], &[0, 1, 1, 2], 3), Slots::Same));
		let Slots::Moved(slots) = Slots::between(&[0, 1, 1, 2], &[2, 0, 1, 1], 3) else { panic!("the same draws in another order") };
		assert_eq!(slots, [1, 2, 3, 0]);
		assert!(matches!(Slots::between(&[0, 1, 1, 2], &[0, 0, 1, 2], 3), Slots::New));
		assert!(matches!(Slots::between(&[0, 1], &[0, 1, 1], 2), Slots::New));
	}

	#[test]
	fn a_kept_light_face_empties_and_returns_with_the_pose() {
		use crate::render::docs_meshes_tests::{WHITE, mesh_file, mesh_part, square, with};
		use crate::render::docs_parts_tests::body;
		use crate::render::documented_tests::{Made, Studio, daylight};
		use crate::scene::build::cframe;

		let _one = crate::render::recorded_pictures::one_at_a_time();
		let studio = Studio::without_an_install("posed-face-return");
		let mut face = square(WHITE);
		for corner in &mut face.corners {
			corner.y += 3.0;
		}
		let mesh = studio.file("panel.mesh", &mesh_file(&[vec![face]], true));
		let clip = ClipKept { kept_shadows: true, shadows: KeptShadows::new(true), ..ClipKept::live() };
		// The panel's bind pose misses the lamp. The posed panel is its only caster.
		// Keep all positions in one draw cell so the face updates incrementally.
		for (frame, x) in [40.0, 1.0, 40.0, 41.0].into_iter().enumerate() {
			let mut model = with(with(mesh_part(&mesh), "HasSkinnedMesh", true), "DoubleSided", true);
			let part = body(&model);
			let root = model.child(part, Made::new("Bone").with_name("Root"));
			model.child(root, Made::new("Bone").with_name("Tip").with_property("CFrame", cframe(Affine3A::from_translation(Vec3::X * x))));
			let at = |z| Affine3A::from_translation(Vec3::new(40.0, 3.0, z));
			model.part(&PartSpec { name: "Wall".into(), cframe: at(4.0), size: Vec3::new(14.0, 14.0, 0.2), cast_shadow: false, ..Default::default() });
			let lamp = model.part(&PartSpec { name: "Lamp".into(), cframe: at(-6.0), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(lamp, Made::new("PointLight").with_property("Shadows", true).with_property("Range", 18.0f32).with_property("Brightness", 4.0f32));
			let scene = lit(model, daylight);
			let request = ViewRequest {
				width: 96,
				height: 96,
				camera: CameraSpec::LookAt { eye: [40.0, 3.0, -14.0], target: [40.0 + frame as f32, 3.0, 0.0], fov: 50.0 },
				background: Background::Color([0.0; 3]),
				bloom: false,
				..Default::default()
			};
			if frame == 1 {
				let layers = ViewRequest { layers: true, layers_only: true, ..request.clone() };
				let image = studio.renderer.render_kept(&scene, &[layers], &clip).unwrap().0.remove(0);
				assert!(image.layers.is_some() && image.rgba.is_empty());
			}
			let views = std::slice::from_ref(&request);
			let kept = studio.renderer.render_kept(&scene, views, &clip).unwrap().0.remove(0);
			let fresh = studio.renderer.render(&scene, views).unwrap().0.remove(0);
			assert!(kept.rgba == fresh.rgba, "frame {frame} differs from a fresh render");
			let state = clip.shadows.state.lock();
			let lights = state.lights.as_ref().expect("point light shadows");
			assert_eq!(lights.counts[0], usize::from(frame == 0));
			assert_eq!(lights.split[0].faces[4].drawn(), frame != 1);
			if frame == 3 {
				assert!(lights.counts[3] > 0, "the last move must restore texels within the face");
			}
		}
	}

	#[test]
	fn static_dynamic_shadows_match_whole_frame_bit_for_bit() {
		let _one = crate::render::recorded_pictures::one_at_a_time();
		let state = FixtureState::new("kept-split");
		let renderer = state.renderer();
		// still for 30 frames (the sun's cascades kept), then a dolly (drawn again every frame)
		let views = |frame: usize| {
			let along = frame.saturating_sub(30) as f32;
			let eye = [0.8 * along, 60.0 - 0.5 * along, 0.01 + 0.6 * along];
			[ViewRequest { width: 192, height: 192, camera: CameraSpec::LookAt { eye, target: [0.3 * along, 0.0, 0.0], fov: 80.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() }]
		};
		// (the whole lights' clip first, by itself, for what each keeps is 0.4 GB of maps)
		let whole = ClipKept { shadows: KeptShadows::new(false), ..ClipKept::live() };
		let from_whole: Vec<_> = (0..60).map(|frame| renderer.render_kept(&room(frame), &views(frame), &whole).unwrap().0).collect();
		drop(whole);
		let split = ClipKept::live();
		assert!(split.shadows.split, "a live view keeps static casters apart unless R_OBJECT_STATIC_SHADOW_SPLIT=0");
		let mut kept_faces = 0;
		// frames whose lights all held what they drew, and the faces they drew again in part
		let (mut kept_frames, mut part_faces) = (0, 0);
		for (frame, from_whole) in from_whole.iter().enumerate() {
			let scene = room(frame);
			let views = views(frame);
			let (from_split, _) = renderer.render_kept(&scene, &views, &split).unwrap();
			let (fresh, _) = renderer.render(&scene, &views).unwrap();
			let lit = from_split[0].rgba.chunks(4).filter(|pixel| pixel[0] > 8).count();
			assert!(lit > 1000, "frame {frame}: the lights reach the floor ({lit} pixels lit)");
			let differing = |other: &[u8]| from_split[0].rgba.chunks(4).zip(other.chunks(4)).filter(|(a, b)| a != b).count();
			assert_eq!(differing(&from_whole[0].rgba), 0, "frame {frame}: the split faces differ from the kept whole lights");
			assert_eq!(differing(&fresh[0].rgba), 0, "frame {frame}: the split faces differ from a render keeping nothing");
			let kept = split.shadows.state.lock();
			let lights = kept.lights.as_ref().expect("the lights' maps kept");
			assert_eq!(lights.split.len(), 4, "frame {frame}: four shadowed lights");
			kept_faces += lights.split.iter().flat_map(|light| light.faces.iter()).filter(|face| !face.statics.is_empty()).count();
			kept_frames += (lights.counts[0] == 0) as usize;
			part_faces += lights.counts[1];
		}
		assert!(kept_faces > 0, "faces took static casters");
		// (all but the first frame and the one a part joins draw only what changed)
		assert!(kept_frames >= 50 && part_faces > 0, "the lights kept what they drew: {kept_frames} frames, {part_faces} faces drawn in part");
	}

	/// A caster whose colour or material changes while its mesh, transform, and cast settings stay put (and a moving
	/// non-shadow-casting part) leaves kept local-light and sun shadows untouched, matching a fresh render bit for bit;
	/// once the caster actually moves, shadows update and still match bit for bit.
	#[test]
	fn color_only_change_keeps_local_and_sun_shadows() {
		let _one = crate::render::recorded_pictures::one_at_a_time();
		let state = FixtureState::new("kept-color");
		let renderer = state.renderer();
		let views = [ViewRequest { width: 192, height: 192, camera: CameraSpec::LookAt { eye: [0.0, 40.0, 0.01], target: [0.0, 0.0, 0.0], fov: 80.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() }];
		let make_scene = |frame: usize| {
			let mut model = ModelBuilder::new("ColorOnlyShadow");
			model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(100.0, 1.0, 100.0), color: [255; 3], material: 272, ..Default::default() });
			let lamp = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 10.0, 0.0)), size: Vec3::ONE, transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(lamp, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 50.0f32).with_property("Brightness", 4.0f32));
			let caster_x = if frame >= 12 { 10.0 } else { 6.0 };
			let r = ((frame * 29) % 255) as u8;
			let g = ((frame * 53 + 80) % 255) as u8;
			let material = if frame.is_multiple_of(2) { 272 } else { 256 };
			model.part(&PartSpec { name: "ColorAnimCaster".into(), cframe: Affine3A::from_translation(Vec3::new(caster_x, 2.0, 4.0)), size: Vec3::new(3.0, 4.0, 3.0), color: [r, g, 200], material, ..Default::default() });
			model.part(&PartSpec { name: "MovingNonCaster".into(), cframe: Affine3A::from_translation(Vec3::new(-8.0 + frame as f32 * 0.5, 2.0, -4.0)), size: Vec3::splat(2.0), color: [200, 100, 50], material: 272, cast_shadow: false, ..Default::default() });
			dim(model)
		};
		let split = ClipKept::live();
		let whole = ClipKept { shadows: KeptShadows::new(false), ..ClipKept::live() };
		for frame in 0..15 {
			let scene = make_scene(frame);
			let (from_split, _) = renderer.render_kept(&scene, &views, &split).unwrap();
			let (from_whole, _) = renderer.render_kept(&scene, &views, &whole).unwrap();
			let (fresh, _) = renderer.render(&scene, &views).unwrap();
			let diff = |other: &[u8]| from_split[0].rgba.chunks(4).zip(other.chunks(4)).filter(|(a, b)| a != b).count();
			assert_eq!(diff(&from_whole[0].rgba), 0, "frame {frame}: split differs from whole");
			assert_eq!(diff(&fresh[0].rgba), 0, "frame {frame}: split differs from fresh");
			let counts = split.shadows.state.lock().lights.as_ref().expect("kept lights").counts;
			if (1..12).contains(&frame) {
				assert_eq!(counts[0], 0, "frame {frame}: color-only change redrew whole light");
				// after static promotion completes (frame 8), zero partial faces and zero shadow draws
				if frame >= 10 {
					assert_eq!((counts[1], counts[2]), (0, 0), "frame {frame}: color-only change redrew faces/draws {counts:?}");
				}
			} else if frame == 12 {
				assert!(counts[1] > 0, "frame {frame}: moving the caster must redraw affected faces");
			}
		}
	}

	/// A SpotLight whose Angle alone changes blurs its moments by another width ([`super::ShadowLight::blur`]), so a live
	/// view takes them again: each frame is the bytes of a fresh render, and one at the same Angle draws no light again.
	#[test]
	fn a_spot_lights_angle_takes_its_moments_again() {
		let _one = crate::render::recorded_pictures::one_at_a_time();
		let state = FixtureState::new("kept-angle");
		let renderer = state.renderer();
		let views = [ViewRequest { width: 192, height: 192, camera: CameraSpec::LookAt { eye: [0.0, 24.0, 0.01], target: [0.0, 0.0, 0.0], fov: 60.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() }];
		let make_scene = |angle: f32| {
			let mut model = ModelBuilder::new("SpotAngle");
			model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(60.0, 1.0, 60.0), color: [255; 3], material: 272, ..Default::default() });
			let lamp = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 12.0, 0.0)), size: Vec3::ONE, transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(lamp, rbx_dom_weak::InstanceBuilder::new("SpotLight").with_property("Shadows", true).with_property("Range", 40.0f32).with_property("Angle", angle).with_property("Face", Enum::from_u32(4)).with_property("Brightness", 4.0f32));
			model.part(&PartSpec { name: "Caster".into(), cframe: Affine3A::from_translation(Vec3::new(1.0, 5.0, 0.0)), size: Vec3::new(2.0, 0.5, 2.0), color: [255; 3], material: 272, ..Default::default() });
			lit(model, |environment| environment.global_shadows = true)
		};
		let split = ClipKept::live();
		let whole = ClipKept { shadows: KeptShadows::new(false), ..ClipKept::live() };
		for (frame, angle) in [60.0, 60.0, 120.0, 120.0, 90.0].into_iter().enumerate() {
			let scene = make_scene(angle);
			let (from_split, _) = renderer.render_kept(&scene, &views, &split).unwrap();
			let (from_whole, _) = renderer.render_kept(&scene, &views, &whole).unwrap();
			let (fresh, _) = renderer.render(&scene, &views).unwrap();
			let diff = |other: &[u8]| other.chunks(4).zip(fresh[0].rgba.chunks(4)).filter(|(a, b)| a != b).count();
			assert_eq!(diff(&from_split[0].rgba), 0, "frame {frame} (Angle {angle}): kept faces differ from a fresh render");
			assert_eq!(diff(&from_whole[0].rgba), 0, "frame {frame} (Angle {angle}): kept lights differ from a fresh render");
			let drawn = split.shadows.state.lock().lights.as_ref().expect("kept lights").counts[0];
			assert_eq!(drawn > 0, matches!(frame, 0 | 2 | 4), "frame {frame} (Angle {angle}): {drawn} lights drawn whole");
		}
	}

	/// A large cylinder enclosing an off-center light (where the box-centered hollow ball is smaller than the light's
	/// distance plus reach) still redraws zero faces as it turns every frame because every spatial triangle cluster
	/// lies past the light's farthest kept point, matching a fresh render bit for bit.
	#[test]
	fn moving_off_center_shell_around_light_redraws_no_faces() {
		let _one = crate::render::recorded_pictures::one_at_a_time();
		let state = FixtureState::new("kept-cluster");
		let renderer = state.renderer();
		let views = [ViewRequest { width: 192, height: 192, camera: CameraSpec::LookAt { eye: [100.0, 45.0, 0.01], target: [100.0, 0.0, 0.0], fov: 80.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() }];
		let make_scene = |turn: f32| {
			let mut model = ModelBuilder::new("OffCenterShell");
			model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(100.0, -0.5, 0.0)), size: Vec3::new(60.0, 1.0, 60.0), color: [255; 3], material: 272, ..Default::default() });
			model.part(&PartSpec { name: "Pillar".into(), cframe: Affine3A::from_translation(Vec3::new(106.0, 2.0, 3.0)), size: Vec3::new(2.0, 4.0, 2.0), color: [220; 3], material: 272, ..Default::default() });
			let lamp = model.part(&PartSpec { name: "OffCenterLamp".into(), cframe: Affine3A::from_translation(Vec3::new(100.0, 4.0, 0.0)), size: Vec3::ONE, transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(lamp, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 28.0f32).with_property("Brightness", 4.0f32));
			// Cylinder along X: length 400 (x in [-200, 200]), radius 80 around y/z -> box-centered hollow radius ~80,
			// so hollow fails at offset 100 + farthest ~48.5 = 148.5 > 80, while every wall/cap cluster is >= 78 away.
			model.part(&PartSpec {
				name: "CylinderShell".into(),
				shape: Some(2),
				cframe: Affine3A::from_rotation_translation(Quat::from_rotation_x(turn), Vec3::new(0.0, 4.0, 0.0)),
				size: Vec3::new(400.0, 160.0, 160.0),
				color: [180; 3],
				material: 272,
				..Default::default()
			});
			dim(model)
		};
		let kept = ClipKept::live();
		for frame in 0..14 {
			let scene = make_scene(frame as f32 * 0.35);
			let (from_kept, _) = renderer.render_kept(&scene, &views, &kept).unwrap();
			let (fresh, _) = renderer.render(&scene, &views).unwrap();
			let diff = from_kept[0].rgba.chunks(4).zip(fresh[0].rgba.chunks(4)).filter(|(a, b)| a != b).count();
			assert_eq!(diff, 0, "frame {frame}: off-center cylinder shell differs from fresh render");
			let counts = kept.shadows.state.lock().lights.as_ref().expect("kept lights").counts;
			if frame >= 10 {
				assert_eq!((counts[0], counts[1], counts[2]), (0, 0, 0), "frame {frame}: distant rotating shell redrew faces {counts:?}");
			}
		}
	}
