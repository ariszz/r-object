	use super::*;
	use crate::render::fixture_state::offline_renderer;

	/// What a Roblox client draws for joint surfaces and for meshes that are not there: a Motor's yellow
	/// pin and dark disc on its face (a Hinge's pin alone, nothing on an invisible part), a MeshPart
	/// without a mesh as its box at 0.64 of a block's albedo, and nothing for a union whose data fails.
	#[test]
	fn joints_draw_and_missing_meshes_fall_back_as_a_client_does() {
		let (_state, renderer) = offline_renderer("joint");
		let environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(0.7), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		// straight down onto a 4-stud block's top from 20 studs: 64 pixels across 7.05 studs
		let size = 64u32;
		let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 22.0, -0.01], target: [0.0, 2.0, 0.0], fov: 20.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		let draw = |class: &'static str, setup: &dyn Fn(&mut crate::scene::Part)| -> Vec<[u8; 3]> {
			let mut model = crate::scene::build::ModelBuilder::new("Joint");
			model.part(&crate::scene::build::PartSpec { class, name: "Block".into(), size: Vec3::splat(4.0), color: [255, 255, 255], cast_shadow: false, ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = environment.clone();
			setup(Arc::make_mut(&mut scene.parts[0]));
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			images[0].rgba.chunks(4).map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect()
		};
		// the pixel `studs` right of the face's centre
		let at = |image: &[[u8; 3]], studs: f32| image[(size / 2 * size) as usize + (size as f32 * 0.5 + studs * size as f32 / 7.05) as usize];
		let motor = draw("Part", &|part| part.surfaces[1] = SURFACE_MOTOR);
		let (pin, disc, face) = (at(&motor, 0.05), at(&motor, 0.32), at(&motor, 1.2));
		assert!(pin[0] > 100 && pin[0].abs_diff(pin[1]) < 4 && pin[2] < 10, "the pin: {pin:?}");
		assert!(disc[0] < 60 && disc[0].abs_diff(disc[2]) < 4, "the disc: {disc:?}");
		assert!(face[0] > 150, "the face: {face:?}");
		let hinge = draw("Part", &|part| part.surfaces[1] = SURFACE_HINGE);
		assert_eq!(at(&hinge, 0.05), pin);
		// a TrussPart's and a SpecialMesh part's on their box's face
		for geometry in [Geometry::Truss { style: 0 }, Geometry::Special { mesh_type: 3, mesh: None, scale: Vec3::ONE, offset: Vec3::ZERO }] {
			let drawn = draw("Part", &|part| {
				part.surfaces[1] = SURFACE_MOTOR;
				part.geometry = geometry.clone();
			});
			assert_eq!((at(&drawn, 0.05), at(&drawn, 0.32)), (pin, disc), "{geometry:?}");
		}
		assert!(at(&hinge, 0.32)[0] > 150, "a Hinge has no disc: {:?}", at(&hinge, 0.32));
		let invisible = draw("Part", &|part| {
			part.surfaces[1] = SURFACE_MOTOR;
			part.transparency = 1.0;
		});
		assert_eq!(at(&invisible, 0.05), [0, 0, 0], "an invisible part's joint");
		// a MeshPart without a mesh: its box, darker than a block of its colour
		let block = draw("Part", &|_| ());
		let meshless = draw("MeshPart", &|part| assert!(matches!(part.geometry, Geometry::Block)));
		let (lit, dark) = (at(&block, 1.2)[0] as f32, at(&meshless, 1.2)[0] as f32);
		assert!((0.78..0.86).contains(&(dark / lit)), "a MeshPart without a mesh {dark} against a block's {lit}");
		// a union whose asset cannot be loaded draws nothing
		let union = draw("Part", &|part| part.geometry = Geometry::Union { asset: Some("rbxassetid://1".into()), mesh_data: None, initial_size: Vec3::splat(4.0), use_part_color: true, fidelity: 0, smoothing: 0.0 });
		assert_eq!(at(&union, 1.2), [0, 0, 0], "a union whose data fails");
	}

	/// A joint's pin and disc are lit as their colour as shown times the light, with no specular, and cast no
	/// shadow: under the sun 30 degrees up at Brightness 2 (8 o'clock) a client's pin reads 118 and its disc 41 seen
	/// from above, where SmoothPlastic of their colours reads 125 and 44 (fixtures/joint-surfaces.luau "east").
	#[test]
	fn joints_take_their_own_light_and_cast_no_shadow() {
		let (_state, renderer) = offline_renderer("joint-light");
		let size = 64u32;
		let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 22.0, -0.01], target: [0.0, 2.0, 0.0], fov: 20.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		let draw = |shadows: bool| -> Vec<[u8; 3]> {
			let mut model = crate::scene::build::ModelBuilder::new("Joint");
			model.part(&crate::scene::build::PartSpec { name: "Block".into(), size: Vec3::splat(4.0), color: [255, 255, 255], ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = crate::scene::Environment { brightness: 2.0, ambient: Vec3::ZERO, outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, clock_time: 8.0, geographic_latitude: 0.0, global_shadows: shadows, ..Default::default() };
			Arc::make_mut(&mut scene.parts[0]).surfaces[1] = SURFACE_MOTOR;
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			images[0].rgba.chunks(4).map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect()
		};
		let at = |image: &[[u8; 3]], studs: f32| image[(size / 2 * size) as usize + (size as f32 * 0.5 + studs * size as f32 / 7.05) as usize];
		let lit = draw(false);
		let (pin, disc) = (at(&lit, 0.05), at(&lit, 0.32));
		assert!(pin[0].abs_diff(118) <= 2 && pin[1].abs_diff(118) <= 2 && pin[2] <= 2, "the pin under a low sun: {pin:?}");
		assert!(disc.iter().all(|&channel| channel.abs_diff(41) <= 2), "the disc under a low sun: {disc:?}");
		let shadowed = draw(true);
		let most = lit.iter().zip(&shadowed).map(|(a, b)| (0..3).map(|channel| a[channel].abs_diff(b[channel])).max().unwrap()).max().unwrap();
		assert!(most <= 2, "the joint shades nothing: {most} of 255 between the sun's shadows off and on");
	}

	/// A SpecialMesh Cylinder draws the Part Cylinder of its mesh's box (Size times Scale): along X, round at the
	/// smaller of that box's Y and Z, not stretched to it (fixtures/special-cylinders.luau in a Roblox client).
	#[test]
	fn a_cylinder_special_mesh_is_round_at_its_boxs_smaller_side() {
		let (_state, renderer) = offline_renderer("special-cylinder");
		let environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(0.7), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		// 64 pixels across 14.1 studs at the part's centre, 40 studs off along `axis`
		let size = 64u32;
		let draw = |part_size: Vec3, scale: Vec3, eye: [f32; 3]| -> Vec<[u8; 3]> {
			let mut model = crate::scene::build::ModelBuilder::new("Special");
			model.part(&crate::scene::build::PartSpec { name: "Part".into(), size: part_size, color: [255, 255, 255], cast_shadow: false, ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = environment.clone();
			Arc::make_mut(&mut scene.parts[0]).geometry = Geometry::Special { mesh_type: crate::scene::extract::mesh_type::CYLINDER, mesh: None, scale, offset: Vec3::ZERO };
			let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye, target: [0.0; 3], fov: 20.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			images[0].rgba.chunks(4).map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect()
		};
		// the pixel `up` studs above the view's centre (at the part's depth)
		let above = |image: &[[u8; 3]], up: f32| image[((size as f32 * 0.5 - up * size as f32 / 14.1) as usize * size as usize) + size as usize / 2][0];
		// a 10 x 10 x 1 part seen from the front: a bar 1 stud across, not the 10-stud square
		let bar = draw(Vec3::new(10.0, 10.0, 1.0), Vec3::ONE, [0.0, 0.0, -40.0]);
		assert!(above(&bar, 0.0) > 100, "the bar's middle: {}", above(&bar, 0.0));
		assert_eq!(above(&bar, 3.0), 0, "3 studs over a bar 1 across");
		// 4 x 2 x 6 at Scale (1, 2, 0.5), end-on: the box 4 x 4 x 3, round 3 across
		let round = draw(Vec3::new(4.0, 2.0, 6.0), Vec3::new(1.0, 2.0, 0.5), [40.0, 0.0, 0.0]);
		assert!(above(&round, 1.2) > 100, "inside the circle 3 across: {}", above(&round, 1.2));
		assert_eq!(above(&round, 1.8), 0, "past the circle 3 across, inside the box's Y of 4");
	}

	/// A CylinderMesh stands along the part's Y, where a SpecialMesh Cylinder lies along X (board meshes/cylindermesh,
	/// a 2-stud part at Scale (1, 1.5, 1): the Roblox client draws a cylinder 3 tall and 2 across, r-object drew it lying down).
	#[test]
	fn a_cylinder_mesh_stands_along_y() {
		let (_state, renderer) = offline_renderer("cylinder-mesh");
		let environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(0.7), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		// 64 pixels across 14.1 studs at the part's centre, seen from the front
		let size = 64u32;
		let draw = |part_size: Vec3, scale: Vec3| -> Vec<[u8; 3]> {
			let mut model = crate::scene::build::ModelBuilder::new("CylinderMesh");
			let part = model.part(&crate::scene::build::PartSpec { name: "Part".into(), size: part_size, color: [255, 255, 255], cast_shadow: false, ..Default::default() });
			model.child(part, rbx_dom_weak::InstanceBuilder::new("CylinderMesh").with_property("Scale", rbx_dom_weak::types::Vector3::new(scale.x, scale.y, scale.z)));
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = environment.clone();
			let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0; 3], fov: 20.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			images[0].rgba.chunks(4).map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect()
		};
		// the pixel `right` studs beside and `up` studs above the view's centre (at the part's depth)
		let at = |image: &[[u8; 3]], right: f32, up: f32| {
			let per_stud = size as f32 / 14.1;
			image[(size as f32 * 0.5 - up * per_stud) as usize * size as usize + (size as f32 * 0.5 + right * per_stud) as usize][0]
		};
		// the board's case: 3 tall (Size Y times Scale Y), where a cylinder along X is 2 across
		let tall = draw(Vec3::splat(2.0), Vec3::new(1.0, 1.5, 1.0));
		assert!(at(&tall, 0.0, 1.3) > 100, "1.3 studs up a cylinder 3 tall: {}", at(&tall, 0.0, 1.3));
		assert_eq!(at(&tall, 0.0, 1.8), 0, "past the top of a cylinder 3 tall");
		// a 4 x 2 x 2 part: 2 tall and round at the smaller of X and Z (2 across), not 4 long along X
		let wide = draw(Vec3::new(4.0, 2.0, 2.0), Vec3::ONE);
		assert!(at(&wide, 0.0, 0.0) > 100, "the cylinder's middle: {}", at(&wide, 0.0, 0.0));
		assert_eq!(at(&wide, 1.5, 0.0), 0, "1.5 studs beside a cylinder 2 across");
		assert_eq!(at(&wide, -1.5, 0.0), 0, "1.5 studs beside a cylinder 2 across");
	}

	/// A SpecialMesh flattened by a Scale of 0 on an axis draws a plate lit as a face turned along that axis, as a Roblox
	/// client draws it (`thin_mesh_scale`; board meshes/*-zero-scale), where r-object drew NaN light.
	#[test]
	fn a_special_mesh_scaled_to_zero_draws_a_plate_lit_as_its_face() {
		let (_state, renderer) = offline_renderer("special-zero");
		let environment = crate::scene::Environment { brightness: 2.0, ambient: Vec3::splat(0.2), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		// the pixel at the view's centre, on a 4-stud part at the origin seen from above and in front
		let size = 32u32;
		let draw = |kind: u32, scale: Vec3| -> [u8; 3] {
			let mut model = crate::scene::build::ModelBuilder::new("Special");
			model.part(&crate::scene::build::PartSpec { name: "Part".into(), size: Vec3::splat(4.0), color: [200, 120, 60], cast_shadow: false, ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = environment.clone();
			Arc::make_mut(&mut scene.parts[0]).geometry = Geometry::Special { mesh_type: kind, mesh: None, scale, offset: Vec3::ZERO };
			let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 40.0, -20.0], target: [0.0; 3], fov: 10.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			let at = ((size / 2) * size + size / 2) as usize * 4;
			[images[0].rgba[at], images[0].rgba[at + 1], images[0].rgba[at + 2]]
		};
		use crate::scene::extract::mesh_type;
		let top = draw(mesh_type::BRICK, Vec3::ONE);
		assert!(top[0] > 60 && top[0] > top[2] + 20, "the block's top face: {top:?}");
		for kind in [mesh_type::BRICK, mesh_type::SPHERE, mesh_type::WEDGE] {
			let plate = draw(kind, Vec3::new(1.0, 0.0, 1.0));
			assert!(plate.iter().zip(top).all(|(a, b)| a.abs_diff(b) <= 3), "mesh type {kind} at Scale (1, 0, 1): {plate:?}, lit as the block's top face {top:?}");
		}
	}
