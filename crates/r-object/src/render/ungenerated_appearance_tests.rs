	use super::*;
	use crate::render::fixture_state::{file_uri, offline_renderer};
	use crate::scene::build::{ModelBuilder, PartSpec};
	use rbx_dom_weak::types::{Content, Vector3};

	/// A 4 x 4 stud card (the quad of vertex_colour_tests) facing up in a recording of play, of `color` and
	/// `material`, under a SurfaceAppearance (its ColorMap, its Color) or none; flat Ambient light alone.
	fn scene(mesh: &str, color: [u8; 3], material: u32, appearance: Option<(String, Vec3)>) -> Scene {
		let mut model = ModelBuilder::new("Card");
		let cframe = Affine3A::from_rotation_x(-std::f32::consts::FRAC_PI_2);
		let part = model.part(&PartSpec { class: "MeshPart", name: "Card".into(), cframe, size: Vec3::new(4.0, 4.0, 0.05), color, material, cast_shadow: false, ..Default::default() });
		model.set(part, "MeshContent", Content::from_uri(mesh));
		model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.05));
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.play = true;
		if let Some((map, tint)) = appearance {
			let part = scene.parts.iter_mut().find(|part| matches!(part.geometry, crate::scene::Geometry::MeshPart { .. })).unwrap();
			Arc::make_mut(part).surface_appearance = Some(crate::scene::SurfaceAppearance { color_map: Some(map), alpha_mode: 1, color: tint, ..Default::default() });
		}
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.brightness) = (Vec3::splat(0.7), Vec3::ZERO, 0.0);
		(environment.environment_diffuse_scale, environment.environment_specular_scale) = (0.0, 0.0);
		scene
	}

	/// The middle of the card, seen from above, and what could not be loaded.
	fn middle(renderer: &Renderer, scene: &Scene) -> ([u8; 3], Vec<String>) {
		let view = ViewRequest { width: 32, height: 32, camera: CameraSpec::LookAt { eye: [0.0, 6.0, -0.5], target: [0.0, 0.0, 0.0], fov: 30.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
		let (images, stats) = renderer.render(scene, &[view]).unwrap();
		let at = (16 * 32 + 16) * 4;
		let rgba = &images[0].rgba;
		([rgba[at], rgba[at + 1], rgba[at + 2]], stats.missing)
	}

	/// A running game draws a part whose SurfaceAppearance has a map it cannot load in one flat grey, a
	/// Color of 0.49, times the appearance's Color, whatever the part's own Color and material, Neon's glow
	/// included (cards of the game's foliage mesh in a Roblox 0.747 client: grey, red, white and dark parts
	/// alike under flat light and the sun, a green tint, Plastic, SmoothPlastic, Brick, Wood and Neon; a
	/// refused MetalnessMap or a missing ColorMap).
	#[test]
	fn a_part_whose_appearance_cannot_be_generated_draws_flat_grey_under_its_tint() {
		let (state, renderer) = offline_renderer("ungenerated-appearance");
		let mesh_path = state.path().join("card.mesh");
		std::fs::write(&mesh_path, super::vertex_colour_tests::quad_mesh([255; 4])).unwrap();
		let mesh = file_uri(&mesh_path);
		let missing = file_uri(&state.path().join("not-there.png"));
		for (label, color, material, tint) in [("a red Neon card", [255, 0, 0], 288, Vec3::ONE), ("a dark Plastic card under a green tint", [40, 40, 40], 256, Vec3::new(0.5, 1.0, 0.5))] {
			let (drawn, reasons) = middle(&renderer, &scene(&mesh, color, material, Some((missing.clone(), tint))));
			assert!(reasons.iter().any(|reason| reason.contains("cannot be generated")), "{label}: its appearance's failure not reported: {reasons:?}");
			let grey = (0.49 * tint * 255.0).round();
			let (plain, _) = middle(&renderer, &scene(&mesh, [grey.x as u8, grey.y as u8, grey.z as u8], 272, None));
			assert!(drawn.iter().zip(plain).all(|(&a, b)| a.abs_diff(b) <= 1), "{label}: {drawn:?}, where a SmoothPlastic card of Color {grey} draws {plain:?}");
		}
	}
