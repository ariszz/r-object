	use super::*;
	use crate::render::fixture_state::{FixtureState, offline_renderer};

	/// Surface types without a material texture (the pre-2022 Plastic) still take the face's frame.
	#[test]
	fn surface_types_tile_the_face_frame_without_a_texture_pack() {
		assert_eq!(uv_mode(0, false, 1 << 4), UV_PLANAR);
		assert_eq!(uv_mode(0, false, 0), UV_MESH);
		assert_eq!(uv_mode(TEX_MATERIAL, false, 0), UV_PLANAR);
	}

	/// Without a Roblox install (a CI runner, a machine without Studio) the default sky is r-object's own
	/// stand-in ([`own_sky`], [`own_art::file`]), so a world misses nothing of it; a ViewportFrame without
	/// a Sky draws no sky and takes no light from one, and misses nothing either.
	#[test]
	fn a_viewport_frame_without_a_sky_needs_no_built_in_sky() {
		let state = FixtureState::new("viewport-frame-sky");
		let no_install = state.path().join("no-roblox-install");
		std::fs::create_dir_all(&no_install).unwrap();
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, studio_content: Some(no_install), ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(gpu, assets).expect("a renderer");
		let mut model = crate::scene::build::ModelBuilder::new("Plate");
		model.part(&crate::scene::build::PartSpec { name: "Plate".into(), size: Vec3::new(4.0, 4.0, 1.0), material: 272, color: [255, 255, 255], ..Default::default() });
		let world = crate::scene::extract::extract(&model.into_document());
		let request = ViewRequest { width: 32, height: 32, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 40.0 }, background: Background::Frame { color: [0.2, 0.4, 0.6], alpha: 1.0 }, bloom: false, ..Default::default() };
		let (_, stats) = renderer.render(&world, std::slice::from_ref(&request)).unwrap();
		assert!(!stats.missing.iter().any(|missing| missing.contains("sky")), "a world misses nothing of the default sky: {:?}", stats.missing);
		let mut framed = world.clone();
		framed.in_viewport_frame(crate::scene::environment::ViewportLighting { ambient: Vec3::ONE, light_color: Vec3::ZERO, light_direction: Vec3::NEG_Z, sky: None });
		let (_, stats) = renderer.render(&framed, std::slice::from_ref(&request)).unwrap();
		assert!(stats.missing.is_empty(), "a ViewportFrame without a Sky misses nothing: {:?}", stats.missing);
	}

	/// A ViewportFrame's target (`Background::Frame`) is cleared to the frame's background colour at its
	/// opacity, and a part's anti-aliased edge averages the part's colour with the clear colour as it is,
	/// whatever the opacity (Studio 0.747: a white part's edge over a half-transparent background is the
	/// mean of white and that colour at the mean opacity).
	#[test]
	fn a_viewport_frames_target_is_cleared_to_its_background() {
		let (_state, renderer) = offline_renderer("viewport-frame");
		let mut model = crate::scene::build::ModelBuilder::new("Plate");
		model.part(&crate::scene::build::PartSpec { name: "Plate".into(), size: Vec3::new(4.0, 4.0, 1.0), material: 272, color: [255, 255, 255], ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.in_viewport_frame(crate::scene::environment::ViewportLighting { ambient: Vec3::ONE, light_color: Vec3::ZERO, light_direction: Vec3::NEG_Z, sky: None });
		let colour = [0.2f32, 0.4, 0.6];
		let size = 64u32;
		let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 40.0 }, background: Background::Frame { color: colour, alpha: 0.5 }, bloom: false, ..Default::default() };
		let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		let pixel = |x: u32, y: u32| -> [f32; 4] { let i = ((y * size + x) * 4) as usize; std::array::from_fn(|c| images[0].rgba[i + c] as f32 / 255.0) };
		let corner = pixel(1, 1);
		assert!((0..3).all(|c| (corner[c] - colour[c]).abs() < 1.5 / 255.0) && (corner[3] - 0.5).abs() < 1.5 / 255.0, "the clear colour at its opacity: {corner:?}");
		let middle = pixel(size / 2, size / 2);
		assert!(middle[3] > 254.0 / 255.0 && middle[0] > 0.9, "the part opaque: {middle:?}");
		// along the middle row, every pixel the part covers in part: the straight mean, at the mean opacity
		let row: Vec<[f32; 4]> = (0..size).map(|x| pixel(x, size / 2)).collect();
		let edges: Vec<&[f32; 4]> = row.iter().filter(|p| p[3] > 0.52 && p[3] < 0.98).collect();
		assert!(!edges.is_empty(), "an anti-aliased edge");
		for edge in edges {
			let covered = (edge[3] - 0.5) / 0.5;
			let blue = 1.0 * covered + colour[2] * (1.0 - covered);
			assert!((edge[2] - blue).abs() < 3.0 / 255.0, "the edge's colour is the straight mean ({blue}): {edge:?}");
		}
	}
