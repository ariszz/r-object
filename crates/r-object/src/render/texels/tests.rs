	use super::*;
	use crate::render::fixture_state::{FixtureState, cached_file};

	#[test]
	fn layouts_pad_rows_and_round_blocks() {
		let (levels, size) = layout(r_object_image::PixelFormat::Bc1, 13, 6, 4);
		assert_eq!(levels.len(), 4);
		// 4 blocks of 8 bytes a row, 2 rows of blocks, padded to 256
		assert_eq!((levels[0].row, levels[0].padded, levels[0].rows), (32, 256, 2));
		assert_eq!((levels[0].extent.width, levels[0].extent.height), (16, 8));
		// 1 x 1: a whole block
		assert_eq!((levels[3].row, levels[3].rows, levels[3].extent.width), (8, 1, 4));
		assert_eq!(size, levels.iter().map(|level| level.padded * level.rows).sum::<u64>());
		let (levels, _) = layout(r_object_image::PixelFormat::Rgba8, 100, 3, 2);
		assert_eq!((levels[1].row, levels[1].padded, levels[1].rows, levels[1].offset), (200, 256, 1, 3 * 512));
	}

	/// A renderer reading assets offline from a cache under the temporary folder `name` that holds `uri` as a 16 x 16 PNG of `rgba`.
	fn seeded(name: &str, uri: &str, rgba: &[u8]) -> (FixtureState, super::super::Renderer) {
		let state = FixtureState::new(name);
		let config = r_object_assets::AssetConfig { offline: true, studio_content: Some(state.path().join("no-studio")), ..r_object_assets::AssetConfig::new(state.path()) };
		let renderer = super::super::Renderer::new(super::super::test_gpu(), r_object_assets::Assets::new(config)).expect("a renderer");
		let png = state.path().join("image.png");
		crate::output::write_png(&png, 16, 16, rgba, true).unwrap();
		let bytes = std::fs::read(&png).unwrap();
		std::fs::write(cached_file(state.path(), uri, "bin"), &bytes).unwrap();
		std::fs::write(cached_file(state.path(), uri, "json"), serde_json::json!({"uri": uri, "fetched_at": 1, "source_host": "test", "size": bytes.len(), "kind": "png"}).to_string()).unwrap();
		(state, renderer)
	}

	/// A SurfaceAppearance's EmissiveMask image is drawn as its red alone, box-filtered on the stored values into the
	/// smaller levels (`mask_key`): a red checker of 0 and
	/// 255 under blue, green and a varying alpha reads 127.5 at every level above 0, where a colour map's chain in linear
	/// light would read 188.
	#[test]
	fn emissive_masks_box_filter_their_red() {
		let uri = "rbxassetid://7171717";
		let rgba: Vec<u8> = (0..16 * 16).flat_map(|index| [if (index % 16 + index / 16) % 2 == 0 { 255 } else { 0 }, 90, 200, (index * 7 % 256) as u8]).collect();
		let (_state, renderer) = seeded("emissive-mask", uri, &rgba);

		let key = mask_key(uri);
		assert_ne!(key, uri);
		assert!(key.ends_with(uri));
		// content that is not an asset keeps its image key
		assert_eq!(mask_key("rbxasset://textures/x.png"), "rbxasset://textures/x.png");
		let image = renderer.texture_image(&key, TextureUse::Color).expect("the upload").into_image();
		let rgba = r_object_image::to_rgba8(&image);
		assert_eq!(rgba.levels.len(), 5);
		for level in 1..rgba.levels.len() {
			let red: Vec<f32> = rgba.levels[level].chunks_exact(4).map(|texel| texel[0] as f32).collect();
			let mean = red.iter().sum::<f32>() / red.len() as f32;
			assert!((mean - 127.5).abs() < 3.0, "level {level}: red {mean}");
		}
		drop(renderer);
	}

	/// Each smaller level of a material's downloaded colour map averages four texels of the one before each way, 1-3-3-1, in linear light: one white
	/// texel on black shows in four texels of the next level, 9, 3, 3 and 1 parts of 64 (a 2 x 2 average gives one texel its 16). That
	/// is how the 64 x 64 level of a 1024 map a client shows comes out of the map: fitted freely on a slab that repeats it 1,600 times, the
	/// average falls off as 0.38, 0.30, 0.20, 0.08, 0.02 in steps of four texels from its middle, for 0.37, 0.30, 0.19, 0.10, 0.04 by
	/// 1-3-3-1 and 0.5, 0.5, 0 by the 2 x 2 average. An image on a Decal or a mesh keeps the 2 x 2 average: a published image that a client
	/// draws on a Texture follows it at the 256 x 256 and the 64 x 64 level, not 1-3-3-1.
	/// Source: studio-automation sim-84ee404, organic-slab of 2026-12-24 16:32 UTC (reg4) and maps2 of 18:46 UTC (tex4, alp4w)
	#[test]
	fn a_materials_colour_map_spreads_as_a_clients_and_an_images_does_not() {
		let uri = "rbxassetid://7373737";
		let rgba: Vec<u8> = (0..16 * 16).flat_map(|index| if index == 6 * 16 + 6 { [255; 4] } else { [0, 0, 0, 255] }).collect();
		let (_state, renderer) = seeded("colour-levels", uri, &rgba);
		assert_eq!(super::super::downloads::key_source(&raw_key(&material_key(uri))), uri);
		assert_eq!(material_key("rbxasset://textures/x.png"), "rbxasset://textures/x.png");
		for (key, spread) in [(material_key(uri), [9.0, 3.0, 3.0, 1.0]), (uri.to_string(), [16.0, 0.0, 0.0, 0.0])] {
			// uncompressed, to read the average itself
			let image = renderer.texture_image(&raw_key(&key), TextureUse::Color).expect("the upload").into_image();
			let linear = |x: usize, y: usize| {
				let stored = image.levels[1][(y * 8 + x) * 4] as f32 / 255.0;
				if stored <= 0.04045 { stored / 12.92 } else { ((stored + 0.055) / 1.055).powf(2.4) }
			};
			for ((x, y), parts) in [(3, 3), (2, 3), (3, 2), (2, 2), (4, 3), (1, 3)].into_iter().zip(spread.into_iter().chain([0.0; 2])) {
				assert!((linear(x, y) * 64.0 - parts).abs() < 0.1, "{key}, texel {x}, {y}: {} parts of 64, not {parts}", linear(x, y) * 64.0);
			}
		}
		drop(renderer);
	}

	/// Decal.ResampleMode: "Pixelated mode uses uncompressed texture assets to avoid compression artifacts." Every map of a Pixelated
	/// asset is read as RGBA8, never block-compressed, under a key of its own, and is fetched as the asset itself.
	#[test]
	fn pixelated_maps_are_read_uncompressed() {
		let uri = "rbxassetid://7272727";
		let rgba: Vec<u8> = (0..16 * 16u32).flat_map(|index| [(index * 37 % 256) as u8, (index * 91 % 256) as u8, (index * 13 % 256) as u8, 255]).collect();
		let (_state, renderer) = seeded("pixelated", uri, &rgba);
		let key = raw_key(uri);
		assert!(key.starts_with(RAW_PREFIX) && key != uri);
		assert_eq!(super::super::downloads::key_source(&key), uri);
		assert_eq!(super::super::downloads::key_source(&raw_key(&mask_key(uri))), uri);
		assert_eq!(raw_key("rbxasset://textures/x.png"), "rbxasset://textures/x.png");
		for usage in [TextureUse::Color, TextureUse::Normal, TextureUse::Scalar] {
			let image = renderer.texture_image(&key, usage).expect("the upload").into_image();
			assert!(!image.format.is_block_compressed(), "{usage:?}: {:?}", image.format);
			match renderer.plan(usage, Colour::Asset, true) {
				Plan::Chain(_, _, format) => assert!(!format.is_block_compressed(), "{usage:?}: {format:?}"),
				Plan::Normal(bc) => assert!(!bc, "{usage:?}"),
				Plan::Client => {}
			}
		}
		let mask = renderer.texture_image(&raw_key(&mask_key(uri)), TextureUse::Color).expect("the mask").into_image();
		assert!(!mask.format.is_block_compressed(), "mask: {:?}", mask.format);
		drop(renderer);
	}

	#[test]
	fn normal_mips_renormalise_the_averaged_normals() {
		// unit normals (0, 0.707, 0.707) twice and (0, 0, 1) twice: their sum normalised has
		// y = 0.383, where a box filter of the stored values gives 0.354
		let tilt = (0.5f32.sqrt() * 127.5 + 127.5).round() as u8;
		let texels = [[128, tilt, 255, 255], [128, tilt, 255, 255], [128, 128, 255, 255], [128, 128, 255, 255]];
		let mut image = r_object_image::Image::from_rgba8(2, 2, texels.iter().flatten().copied().collect());
		normal_mips(&mut image);
		assert_eq!(image.levels.len(), 2);
		let y = image.levels[1][1] as f32 / 127.5 - 1.0;
		assert!((y - 0.383).abs() < 0.01, "y {y}");
	}

	/// A normal map's chain made a row at a time is normal_mips' then encode_bc5's, bit for bit and
	/// with the same flags: sides that halve evenly (streamed), thin and unit ones, odd ones (made
	/// whole), with and without BC, and alpha that varies.
	#[test]
	fn normal_chains_match_normal_mips_bit_for_bit() {
		let mut seed = 4242u32;
		let mut next = move || {
			seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
			(seed >> 24) as u8
		};
		for (width, height) in [(16u32, 16u32), (32, 8), (8, 32), (64, 4), (4, 4), (2, 2), (1, 1), (1, 8), (12, 12), (20, 8), (6, 4)] {
			let pixels: Vec<u8> = (0..width * height).flat_map(|_| [next(), next(), 255, next()]).collect();
			for bc in [false, true] {
				let mut expected = r_object_image::Image::from_rgba8(width, height, pixels.clone());
				normal_mips(&mut expected);
				let expected = r_object_image::encode_bc5(&expected).filter(|_| bc).unwrap_or(expected);
				let got = normal_chain(r_object_image::Image::from_rgba8(width, height, pixels.clone()), bc);
				assert_eq!((got.format, got.has_alpha, got.srgb, got.dxt5nm), (expected.format, expected.has_alpha, expected.srgb, expected.dxt5nm), "{width} x {height} bc {bc}");
				assert!(got.levels == expected.levels, "{width} x {height} bc {bc}");
				// fed a decoded PNG's rows
				if let Some(mut chain) = NormalChain::new(width, height, bc, true) {
					for row in pixels.chunks_exact(width as usize * 4) {
						chain.push(row);
					}
					let rows = chain.finish(expected.has_alpha);
					assert_eq!((rows.format, rows.has_alpha, rows.srgb, rows.dxt5nm, rows.width), (expected.format, expected.has_alpha, expected.srgb, expected.dxt5nm, expected.width), "rows {width} x {height} bc {bc}");
					assert!(rows.levels == expected.levels, "rows {width} x {height} bc {bc}");
				}
			}
		}
	}

	#[test]
	fn mask_layer_matches_full_expand_reference_bit_for_bit() {
		let pixels: Vec<u8> = (0..16 * 16).flat_map(|i| [(i * 19 % 256) as u8, (i * 7 % 256) as u8, (i * 3 % 256) as u8, 255]).collect();
		let mut rgba = r_object_image::Image::from_rgba8(16, 16, pixels);
		r_object_image::generate_mips(&mut rgba);
		let bc4 = r_object_image::encode_bc4(&rgba).unwrap();
		for src in [rgba, bc4] {
			for bc in [false, true] {
				let mut expected = r_object_image::to_rgba8(&src);
				expected.levels.truncate(1);
				r_object_image::generate_mips(&mut expected);
				let expected = r_object_image::encode_bc4(&expected).filter(|_| bc).unwrap_or(expected);
				let got = mask_layer(src.clone(), bc);
				assert_eq!(got.format, expected.format);
				assert_eq!(got.levels, expected.levels);
			}
		}
	}
