	use super::*;
	use crate::render::fixture_state::FixtureState;
	use crate::render::resources::TextureUse;
	use crate::render::{CameraSpec, content_key, texture_files};

	#[test]
	fn a_wider_level_brings_its_material_and_both_decals_into_the_plan() {
		use crate::render::docs_meshes_tests::{GREEN, RED, WHITE, mesh_file, mesh_part, square, with};
		use crate::render::docs_parts_tests::{FRONT, body, view};
		use crate::render::documented_tests::{Made, Studio, daylight, lit};
		use crate::scene::build::cframe;
		use glam::{Affine3A, Vec3};
		use rbx_dom_weak::types::{Enum, Vector3};

		let studio = Studio::without_an_install("lod-groups");
		let mut wide = square(WHITE);
		for corner in &mut wide.corners {
			corner.x *= 2.0;
		}
		let mesh = studio.file("clip.mesh", &mesh_file(&[vec![square(WHITE)], vec![wide]], false));
		let mut model = with(mesh_part(&mesh), "Size", Vector3::new(100.0, 40.0, 0.2));
		let part = body(&model);
		model.set(part, "CFrame", cframe(Affine3A::from_translation(Vec3::X * 280.0)));
		for (name, color) in [("red.dds", RED), ("green.dds", GREEN)] {
			model.child(part, Made::new("Decal").with_property("Texture", studio.flat(name, color)).with_property("Face", Enum::from_u32(5)));
		}
		let scene = lit(model, daylight);
		let mut request = ViewRequest {
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -300.0], target: [0.0; 3], fov: 70.0 },
			..view(FRONT, 0.0)
		};
		let ahead = studio.renderer.prepare_views(&scene, std::slice::from_ref(&request), None, None, None).unwrap();
		let prepared = &ahead.prepared;
		let fine = studio.renderer.residency_plan(&scene, prepared, &request);
		assert!(fine.rasters.last().unwrap().draws.is_empty());
		for client in [false, true] {
			request.quality = client.then_some(21);
			request.lod = (!client).then_some(crate::lod::Lod { quality: 21, cull: false });
			let plan = studio.renderer.residency_plan(&scene, prepared, &request);
			let draws = &plan.rasters.last().unwrap().draws;
			assert_eq!(draws.len(), 3);
			assert_eq!(draws.iter().filter(|draw| draw.decal).count(), 2);
			assert!(!Arc::ptr_eq(&draws[0].material, &draws[1].material));
			let groups = studio.renderer.view_groups(prepared, std::slice::from_ref(&plan), &mut Report::default(), None, true, false).unwrap();
			assert_eq!(groups.groups.len(), 3);
			for draw in draws {
				assert!(groups.get(&draw.material).is_some());
			}
			if let Some(lod) = request.lod {
				let (selected, _) = crate::render::levels::for_view(&scene, prepared, &plan.camera, lod, None);
				let selected = selected.expect("the lower level enters the view");
				for draw in &selected.draws {
					assert_eq!(draw.indices, draw.mesh.lods[1]);
					assert!(groups.get(&draw.material).is_some());
				}
			}
		}
	}

	#[test]
	fn a_spot_light_needs_the_alpha_map_at_the_pose_outside_the_view() {
		use crate::render::docs_meshes_tests::{WHITE, mesh_file, mesh_part, square, with};
		use crate::render::docs_parts_tests::{FRONT, body, view};
		use crate::render::documented_tests::{Made, Studio, daylight, lit};
		use crate::scene::build::{PartSpec, cframe};
		use glam::{Affine3A, Vec3};
		use rbx_dom_weak::types::Enum;

		let studio = Studio::without_an_install("posed-cutout");
		let mut face = square([255, 255, 255, 200]);
		for corner in &mut face.corners {
			corner.y += 3.0;
		}
		let mesh = studio.file("tip.mesh", &mesh_file(&[vec![face]], true));
		let mut model = with(with(mesh_part(&mesh), "HasSkinnedMesh", true), "Transparency", 0.2f32);
		let part = body(&model);
		model.set(part, "TextureID", studio.image("cut.dds", 2, &[WHITE, [0; 4], WHITE, [0; 4]]));
		let root = model.child(part, Made::new("Bone").with_name("Root"));
		model.child(root, Made::new("Bone").with_name("Tip").with_property("CFrame", cframe(Affine3A::from_translation(Vec3::X * 40.0))));
		let lamp = model.part(&PartSpec {
			cframe: Affine3A::from_translation(Vec3::new(40.0, 3.0, -5.0)),
			transparency: 1.0,
			cast_shadow: false,
			..Default::default()
		});
		model.child(lamp, Made::new("SpotLight").with_property("Shadows", true).with_property("Range", 10.0f32).with_property("Face", Enum::from_u32(2)));
		let scene = lit(model, daylight);
		let request = view(FRONT, 0.0);
		let ahead = studio.renderer.prepare_views(&scene, std::slice::from_ref(&request), None, None, None).unwrap();
		let prepared = &ahead.prepared;
		let draw = &prepared.casters().draws[0];
		assert!(draw.mesh.bind.is_some() && draw.shadow_cutout && draw.material.maps[0].is_some());
		let light = crate::render::shadow_light(&prepared.lights[0]);
		assert!(draw.shadows_light(light.origin, light.reach));
		assert!(draw.bound.0.distance(light.origin) > light.reach + 2.0 * draw.bound.1);
		let plan = studio.renderer.residency_plan(&scene, prepared, &request);
		assert!(plan.rasters.last().unwrap().draws.is_empty());
		assert_eq!(plan.shadows.len(), 1);
		assert!(std::ptr::eq(plan.shadows[0].0, draw));
	}

	/// A renderer that sends every render's maps through the feedback, however few
	fn feedback_renderer(state: &FixtureState) -> Renderer {
		let renderer = state.renderer();
		renderer.residency_from.store(0, std::sync::atomic::Ordering::Relaxed);
		renderer
	}

	/// An image of `side` texels with its mips, as a kept texture file the cache finds for `uri`
	fn image_file(state: &FixtureState, renderer: &Renderer, uri: &str, side: u32, seed: u32) -> Arc<GpuTexture> {
		let rgba: Vec<u8> = (0..side * side * 4).map(|index| (index.wrapping_add(seed).wrapping_mul(2654435761) >> 13) as u8).collect();
		let mut image = r_object_image::Image::from_rgba8(side, side, rgba);
		r_object_image::generate_mips_with(&mut image, r_object_image::MipFilter::Triangle, true);
		let path = state.path().join(format!("{seed}.tex"));
		assert!(texture_files::write(&path, &image, TextureUse::Color));
		let key = uri.to_string();
		renderer.textures.get_or_load(&(content_key(&key), TextureUse::Color), || texture_files::open(&path, &key).ok_or_else(|| anyhow!("the texture file"))).unwrap()
	}

	/// A decal's image held from a coarser level (what a view far from it samples) draws exactly as
	/// the whole image does.
	#[test]
	fn maps_held_from_a_coarser_level_draw_as_whole_ones() {
		let state = FixtureState::new("residency");
		let renderer = feedback_renderer(&state);
		let uri = "rbxassetid://424242";
		let texture = image_file(&state, &renderer, uri, 256, 0);
		// an 8-stud plate with the image on its front, 40 studs away in a 64 px view: 9 px across
		let mut model = crate::scene::build::ModelBuilder::new("Plate");
		model.part(&crate::scene::build::PartSpec { name: "Plate".into(), size: glam::Vec3::new(8.0, 8.0, 1.0), ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		std::sync::Arc::make_mut(&mut scene.parts[0]).decals.push(crate::scene::Decal { surface: Default::default(), face: 5, texture: uri.into(), color: glam::Vec3::ONE, transparency: 0.0, z_index: 1, tiling: None, uv_offset: [0.0; 2], uv_scale: [1.0; 2] });
		let request = ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0; 3], fov: 70.0 }, ..Default::default() };
		let (from_coarser, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		let held = texture.held().expect("its levels read");
		assert!(held.base > 0 && held.base <= texture.max_base(), "held from level {}", held.base);
		texture.levels_from(&renderer.gpu, 0, &|_| Ok(())).unwrap();
		let (whole, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		assert_eq!(texture.held().unwrap().base, 0);
		assert!(from_coarser[0].rgba.chunks(4).any(|pixel| pixel != whole[0].rgba[..4].as_ref()), "the decal shows");
		assert!(from_coarser[0].rgba == whole[0].rgba, "the same pixels");
	}

	/// A clip's frames under one camera skip the feedback once it has seen their parts: a part moved
	/// close to the camera in a later frame (a new preparation, unseen) draws with its maps whole, as the
	/// frame drawn on its own does.
	#[test]
	fn a_clip_skips_the_feedback_for_what_it_saw_and_reads_the_rest_whole() {
		let state = FixtureState::new("clip-residency");
		let renderer = feedback_renderer(&state);
		let (still_uri, mover_uri) = ("rbxassetid://434343", "rbxassetid://434344");
		let (still_map, mover_map) = (image_file(&state, &renderer, still_uri, 512, 1), image_file(&state, &renderer, mover_uri, 256, 2));
		// two 8-stud plates with an image each, 80 studs off; the second comes to 6 studs from the camera
		let scene_at = |near: f32| {
			let mut model = crate::scene::build::ModelBuilder::new("Plates");
			model.part(&crate::scene::build::PartSpec { name: "Still".into(), size: glam::Vec3::new(8.0, 8.0, 1.0), cframe: glam::Affine3A::from_translation(glam::Vec3::new(-6.0, 0.0, 0.0)), ..Default::default() });
			model.part(&crate::scene::build::PartSpec { name: "Mover".into(), size: glam::Vec3::new(8.0, 8.0, 1.0), cframe: glam::Affine3A::from_translation(glam::Vec3::new(4.0, 0.0, near)), ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			for (part, uri) in scene.parts.iter_mut().zip([still_uri, mover_uri]) {
				std::sync::Arc::make_mut(part).decals.push(crate::scene::Decal { surface: Default::default(), face: 5, texture: uri.into(), color: glam::Vec3::ONE, transparency: 0.0, z_index: 1, tiling: None, uv_offset: [0.0; 2], uv_scale: [1.0; 2] });
			}
			scene
		};
		let request = ViewRequest { width: 96, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -80.0], target: [0.0; 3], fov: 70.0 }, ..Default::default() };
		let kept = super::super::ClipKept::new();
		let frame = |scene: &Scene| {
			let sky = renderer.prepare_environment(scene);
			let (mut views, mut stats) = renderer.submit_frame(scene, std::slice::from_ref(&request), sky, None, Default::default(), None, Some((&kept, true))).unwrap();
			views.pop().unwrap().finish(&mut stats).map(|image| (image.rgba, stats.residency_ms)).unwrap()
		};
		let (_, first_feedback) = frame(&scene_at(0.0));
		assert!(still_map.held().is_some_and(|held| held.base > 0) && mover_map.held().is_some_and(|held| held.base > 0), "read from coarser levels");
		// the same frame again: its parts seen, no feedback
		let (_, again) = frame(&scene_at(0.0));
		assert!(first_feedback > 0.0 && again == 0.0, "feedback {first_feedback} ms, then {again} ms");
		let (near, _) = frame(&scene_at(-74.0));
		assert!(mover_map.held().unwrap().base == 0 && still_map.held().unwrap().base > 0, "the moved part's map read whole, the still one's kept");
		let (whole, _) = renderer.render(&scene_at(-74.0), std::slice::from_ref(&request)).unwrap();
		assert!(near == whole[0].rgba, "the frame is the one drawn on its own");
	}
