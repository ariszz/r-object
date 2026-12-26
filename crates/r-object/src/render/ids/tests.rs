	use crate::render::fixture_state::FixtureState;
	use std::sync::Arc;

	use glam::{Affine3A, Vec3};

	use crate::render::camera::CameraSpec;
	use crate::render::{Background, ViewRequest};
	use crate::scene::build::{ModelBuilder, PartSpec};

	/// An opaque wall with two see-through sheets in front of it (one over its left half, one over all
	/// of it) and one behind it: the wall is the opaque part where it is, the sheets in front count once
	/// per pixel they cover, the one behind never, and the sky past the wall's edges has no opaque part.
	#[test]
	fn layers_count_the_see_through_fragments_in_front_of_the_opaque_part() {
		let state = FixtureState::new("layers");
		let renderer = state.renderer();
		let mut model = ModelBuilder::new("Layers");
		let at = |x: f32, z: f32| Affine3A::from_translation(Vec3::new(x, 0.0, z));
		let wall_ref = model.part(&PartSpec { name: "Wall".into(), size: Vec3::new(8.0, 8.0, 1.0), ..Default::default() });
		// a decal on the wall's face toward the camera (Back, +Z): a blended layer of the wall's own, at
		// its depth; one on the face away from it (Front) is hidden
		let image = state.path().join("decal.png");
		crate::output::write_png(&image, 4, 4, &[255u8; 64], true).unwrap();
		for face in [2, 5] {
			model.child(wall_ref, rbx_dom_weak::InstanceBuilder::new("Decal").with_property("Texture", rbx_dom_weak::types::ContentId::from(image.display().to_string())).with_property("Face", rbx_dom_weak::types::Enum::from_u32(face)));
		}
		model.part(&PartSpec { name: "Left".into(), cframe: at(-2.0, 2.0), size: Vec3::new(4.0, 8.0, 0.2), transparency: 0.5, ..Default::default() });
		model.part(&PartSpec { name: "All".into(), cframe: at(0.0, 3.0), size: Vec3::new(8.0, 8.0, 0.2), transparency: 0.8, ..Default::default() });
		model.part(&PartSpec { name: "Behind".into(), cframe: at(0.0, -3.0), size: Vec3::new(8.0, 8.0, 0.2), transparency: 0.5, ..Default::default() });
		let scene = crate::scene::extract::extract(&model.into_document());
		let index = |name: &str| scene.parts.iter().position(|part| part.path.ends_with(name)).unwrap_or_else(|| panic!("{name} in the scene"));
		let (wall, left, all, behind) = (index("Wall"), index("Left"), index("All"), index("Behind"));
		let view = ViewRequest { width: 96, height: 64, msaa: 1, bloom: false, layers: true, background: Background::Sky, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 30.0], target: [0.0; 3], fov: 30.0 }, ..Default::default() };
		let (images, _) = renderer.render(&scene, std::slice::from_ref(&view)).expect("a render");
		let layers = images[0].layers.as_ref().expect("the layers");
		assert_eq!((layers.width, layers.height, layers.opaque.len(), layers.depth.len(), layers.blended.len()), (96, 64, 96 * 64, 96 * 64, 96 * 64));
		let at_pixel = |x: u32, y: u32| (y * 96 + x) as usize;
		// the wall's left half (behind both sheets), right half (behind one), and the sky beside it
		let (left_half, right_half, sky) = (at_pixel(40, 32), at_pixel(56, 32), at_pixel(2, 32));
		assert_eq!(layers.opaque[left_half], wall as u32 + 1);
		assert_eq!(layers.opaque[right_half], wall as u32 + 1);
		assert_eq!(layers.opaque[sky], 0);
		assert!(layers.depth[left_half] > 0.0 && layers.depth[sky] == 0.0, "depth {} at the wall, {} at the sky", layers.depth[left_half], layers.depth[sky]);
		// the decal on the wall's face, one sheet or two
		assert_eq!((layers.blended[left_half], layers.blended[right_half], layers.blended[sky]), (3, 2, 0));
		assert_eq!(layers.part_blended[behind], 0, "the sheet behind the wall is hidden");
		let wall_pixels = layers.opaque.iter().filter(|&&id| id == wall as u32 + 1).count() as u32;
		assert_eq!(layers.part_blended[wall], wall_pixels, "the wall's decal over its whole face toward the camera, the other hidden");
		let total: u32 = layers.blended.iter().sum();
		assert_eq!(layers.part_blended[left] + layers.part_blended[all] + layers.part_blended[wall], total, "each part's fragments add up to the pixels' layers");
		assert!(layers.part_blended[all] > layers.part_blended[left] * 3 / 2, "the full sheet covers about twice the half one");
		// the layers alone (ViewRequest::layers_only: no image drawn) are the same numbers, at this camera, one
		// inside the scene, under levels of detail, and with a part moved between the two
		let same = |scene: &crate::scene::Scene, view: &ViewRequest, what: &str| {
			let (whole, _) = renderer.render(scene, std::slice::from_ref(view)).expect("a render");
			let alone = ViewRequest { layers_only: true, ..view.clone() };
			let (images, _) = renderer.render(scene, std::slice::from_ref(&alone)).expect("a render of the layers alone");
			assert!(images[0].rgba.is_empty() && !whole[0].rgba.is_empty(), "{what}: no image with the layers alone");
			let (a, b) = (whole[0].layers.as_ref().expect("the layers"), images[0].layers.as_ref().expect("the layers alone"));
			assert_eq!((a.width, a.height), (b.width, b.height), "{what}");
			assert!(a.opaque == b.opaque, "{what}: the opaque parts differ");
			assert!(a.depth.iter().map(|depth| depth.to_bits()).eq(b.depth.iter().map(|depth| depth.to_bits())), "{what}: the depths differ");
			assert!(a.blended == b.blended && a.part_blended == b.part_blended, "{what}: the see-through layers differ");
			a.opaque.iter().filter(|id| **id > 0).count()
		};
		assert!(same(&scene, &view, "the wall") > 500);
		let inside = ViewRequest { camera: CameraSpec::LookAt { eye: [1.0, 0.5, 2.5], target: [-3.0, 0.0, -8.0], fov: 70.0 }, width: 128, height: 72, ..view.clone() };
		same(&scene, &inside, "between the sheets");
		let detailed = ViewRequest { lod: Some(crate::lod::Lod { quality: 3, cull: true }), ..view.clone() };
		same(&scene, &detailed, "under levels of detail");
		let orbit = ViewRequest { camera: CameraSpec::default(), ..view.clone() };
		same(&scene, &orbit, "the default orbit");
		let mut moved = scene.clone();
		Arc::make_mut(&mut moved.parts[left]).cframe.translation.x += 3.0;
		same(&moved, &view, "a sheet moved");
	}

	/// A camera inside a single-sided Part sees through its back faces in `part_ids` (`--ids`) and
	/// `layers` just as it does in the main pass; a `DoubleSided` part keeps its back faces in both.
	#[test]
	fn camera_inside_single_sided_part_culls_back_faces_in_ids_and_layers() {
		let state = FixtureState::new("inside-ids");
		let renderer = state.renderer();
		let mut model = ModelBuilder::new("Inside");
		model.part(&PartSpec { name: "Enclosure".into(), size: Vec3::splat(4.0), color: [0, 0, 255], ..Default::default() });
		model.part(&PartSpec { name: "Backdrop".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -10.0)), size: Vec3::new(40.0, 40.0, 1.0), color: [255, 0, 0], ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let enclosure = scene.parts.iter().position(|part| part.path.ends_with("Enclosure")).unwrap();
		let backdrop = scene.parts.iter().position(|part| part.path.ends_with("Backdrop")).unwrap();
		let view = ViewRequest {
			width: 64,
			height: 64,
			msaa: 1,
			bloom: false,
			ids: true,
			layers: true,
			background: Background::Sky,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: [0.0, 0.0, -10.0], fov: 70.0 },
			..Default::default()
		};
		let (images, _) = renderer.render(&scene, std::slice::from_ref(&view)).expect("single-sided render");
		let center = 32 * 64 + 32;
		assert_eq!(images[0].ids.as_ref().unwrap()[center], backdrop as u32 + 1, "single-sided enclosure back faces must not claim part_ids");
		assert_eq!(images[0].layers.as_ref().unwrap().opaque[center], backdrop as u32 + 1, "single-sided enclosure back faces must not claim opaque layers");
		let pixel = &images[0].rgba[center * 4..center * 4 + 3];
		assert!(pixel[0] > 120 && pixel[2] < 60, "expected red backdrop through single-sided enclosure, got {pixel:?}");

		// A DoubleSided enclosure draws its back faces in RGBA, part_ids, and layers.
		Arc::make_mut(&mut scene.parts[enclosure]).double_sided = true;
		let (images, _) = renderer.render(&scene, std::slice::from_ref(&view)).expect("double-sided render");
		assert_eq!(images[0].ids.as_ref().unwrap()[center], enclosure as u32 + 1, "DoubleSided enclosure back faces must appear in part_ids");
		assert_eq!(images[0].layers.as_ref().unwrap().opaque[center], enclosure as u32 + 1, "DoubleSided enclosure back faces must appear in opaque layers");
		let pixel = &images[0].rgba[center * 4..center * 4 + 3];
		assert!(pixel[2] > 100 && pixel[0] < 60, "expected blue DoubleSided enclosure interior, got {pixel:?}");
	}
