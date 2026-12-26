	use crate::render::fixture_state::FixtureState;
	use super::super::*;
	use crate::scene::build::{ModelBuilder, PartSpec};

	/// An uncompressed DDS file, 512 texels a side, one level: a normal map of two stripes leaning +x and -x.
	fn stripes() -> Vec<u8> {
		let mut bytes = b"DDS ".to_vec();
		let mut word = |value: u32| bytes.extend_from_slice(&value.to_le_bytes());
		[124, 0x100f, 512, 512, 2048, 0, 1].into_iter().for_each(&mut word);
		(0..11).for_each(|_| word(0));
		[32, 0x41, 0, 32, 0x00ff_0000, 0x0000_ff00, 0x0000_00ff, 0xff00_0000].into_iter().for_each(&mut word);
		[0x1000, 0, 0, 0, 0].into_iter().for_each(&mut word);
		for _ in 0..512 {
			for x in 0..512 {
				// B, G, R, A: x in red
				let red: u8 = if x < 256 { 200 } else { 56 };
				bytes.extend_from_slice(&[255, 128, red, 255]);
			}
		}
		bytes
	}

	/// A white 40-stud slab of `material` seen straight down from 3 studs under a low sun from the east: its 320 x 180
	/// picture's red channel, averaged down each column.
	fn columns(renderer: &Renderer, material: u32, use_2022: bool) -> Vec<f32> {
		let mut model = ModelBuilder::new("Slab");
		model.part(&PartSpec { name: "Slab".into(), size: Vec3::new(40.0, 1.0, 40.0), color: [255; 3], material, ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.materials.use_2022 = use_2022;
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 2.0);
		(environment.environment_diffuse_scale, environment.environment_specular_scale) = (0.0, 0.0);
		(environment.clock_time, environment.geographic_latitude, environment.global_shadows) = (8.0, 0.0, false);
		let request = ViewRequest {
			width: 320,
			height: 180,
			camera: CameraSpec::LookAt { eye: [0.0, 3.5, -0.003], target: [0.0, 0.5, 0.0], fov: 70.0 },
			background: Background::Color([0.0; 3]),
			bloom: false,
			..Default::default()
		};
		let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		(0..320).map(|x| (0..180).map(|y| images[0].rgba[(y * 320 + x) * 4] as f32).sum::<f32>() / 180.0).collect()
	}

	/// The column profile less its 9-column mean: the relief without the light's slow change across the view.
	fn relief(columns: &[f32]) -> Vec<f32> {
		(4..columns.len() - 4).map(|x| columns[x] - columns[x - 4..=x + 4].iter().sum::<f32>() / 9.0).collect()
	}

	fn spread(relief: &[f32]) -> f32 {
		(relief.iter().map(|value| value * value).sum::<f32>() / relief.len() as f32).sqrt()
	}

	/// Pre-2022 Plastic shows the install's detail normal map (here two stripes a tile) every 1 / 1.3 studs, at its
	/// strength; SmoothPlastic and 2022 Plastic show none (render::materials::DETAIL_PRE2022).
	#[test]
	fn pre_2022_plastic_shows_its_detail_normal_map() {
		let state = FixtureState::new("detail-maps");
		let content = state.path().join("content");
		std::fs::create_dir_all(content.join("textures").join("plastic")).unwrap();
		std::fs::write(content.join("textures").join("plastic").join("normaldetail.dds"), stripes()).unwrap();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(crate::render::test_gpu(), assets).expect("a renderer");
		let plastic = relief(&columns(&renderer, materials::PLASTIC, false));
		let smooth = relief(&columns(&renderer, 272, false));
		let plastic_2022 = relief(&columns(&renderer, materials::PLASTIC, true));
		assert!(spread(&plastic) > 3.0, "pre-2022 Plastic: {}", spread(&plastic));
		assert!(spread(&smooth) < 0.5 && spread(&plastic_2022) < 0.5, "SmoothPlastic {}, 2022 Plastic {}", spread(&smooth), spread(&plastic_2022));
		// the stripes repeat every tile: 1 / 1.3 studs, 180 / (2 x 3 x tan 35°) = 42.84 pixels a stud
		let at = |lag: usize| plastic.iter().zip(&plastic[lag..]).map(|(x, y)| x * y).sum::<f32>() / (plastic.len() - lag) as f32;
		let period = (20..50).max_by(|a, b| at(*a).total_cmp(&at(*b))).unwrap();
		assert!((period as f32 - 42.84 / 1.3).abs() <= 1.0, "period {period} px");
	}

	/// Retrying detail normal maps past [`RETRY`] offline keeps the existing array texture, does not
	/// re-fetch, re-decode, or re-upload already-loaded layers, uploads zero bytes when missing layers
	/// remain unavailable, and still reports the missing layers.
	#[test]
	fn retry_only_reloads_missing_detail_layers() {
		let state = FixtureState::new("detail-retry");
		let content = state.path().join("content");
		let plastic_dds = content.join("textures").join("plastic").join("normaldetail.dds");
		std::fs::create_dir_all(plastic_dds.parent().unwrap()).unwrap();
		std::fs::write(&plastic_dds, stripes()).unwrap();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(crate::render::test_gpu(), assets).expect("a renderer");

		let mut missing1 = Vec::new();
		let maps1 = renderer.detail_maps(&mut missing1);
		assert_eq!(missing1.len(), materials::DETAIL_MAPS.len() - 1);
		let (errors_before, uploads_before) = {
			let mut guard = renderer.detail_maps.lock();
			let cache = guard.as_mut().unwrap();
			assert!(cache.errors[0].is_none() && cache.errors[1..].iter().all(Option::is_some));
			// Force the next call past RETRY and remove Plastic's DDS to prove layer 0 is never re-read
			cache.made -= super::RETRY + std::time::Duration::from_secs(1);
			(cache.errors.clone(), cache.uploads)
		};
		std::fs::remove_file(&plastic_dds).unwrap();

		let mut missing2 = Vec::new();
		let maps2 = renderer.detail_maps(&mut missing2);
		assert!(Arc::ptr_eq(&maps1, &maps2), "retry must reuse the existing array texture");
		assert_eq!(missing2, missing1, "retry must keep reporting still-missing layers");
		{
			let guard = renderer.detail_maps.lock();
			let cache = guard.as_ref().unwrap();
			assert_eq!(cache.errors, errors_before);
			assert_eq!(cache.uploads, uploads_before, "still-missing offline retry must upload 0 bytes");
		}
		// Layer 0 stays intact on the GPU after retry
		let plastic = relief(&columns(&renderer, materials::PLASTIC, false));
		assert!(spread(&plastic) > 3.0, "pre-2022 Plastic after retry: {}", spread(&plastic));
	}
