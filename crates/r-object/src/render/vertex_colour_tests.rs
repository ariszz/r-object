	use super::*;
	use crate::render::fixture_state::{file_uri, offline_renderer};
	use rbx_dom_weak::types::{Content, Vector3};

	/// A 4 x 4 stud quad facing -Z (both sides) as a FileMesh 2.00 whose every vertex has `color`.
	#[doc(hidden)]
	pub fn quad_mesh(color: [u8; 4]) -> Vec<u8> {
		let mut bytes = b"version 2.00\n".to_vec();
		bytes.extend_from_slice(&12u16.to_le_bytes());
		bytes.extend_from_slice(&[40, 12]);
		bytes.extend_from_slice(&4u32.to_le_bytes());
		bytes.extend_from_slice(&4u32.to_le_bytes());
		for (x, y) in [(-2.0f32, -2.0f32), (2.0, -2.0), (2.0, 2.0), (-2.0, 2.0)] {
			for value in [x, y, 0.0, 0.0, 0.0, -1.0, (x + 2.0) / 4.0, (y + 2.0) / 4.0] {
				bytes.extend_from_slice(&value.to_le_bytes());
			}
			bytes.extend_from_slice(&[255, 127, 127, 127]);
			bytes.extend_from_slice(&color);
		}
		for face in [[0u32, 1, 2], [0, 2, 3], [0, 2, 1], [0, 3, 2]] {
			for index in face {
				bytes.extend_from_slice(&index.to_le_bytes());
			}
		}
		bytes
	}

	/// A flat mesh draws flat however deep its part (MESH_FLAT_EXTENT): in a Roblox client (mesh-flat-axis)
	/// a game's quad mesh, its corners 1.3e-6 studs either side of its plane, on a part 100 studs deep
	/// draws as on a thin plate. Here a 4-stud quad whose top edge sits 6.5e-7 studs nearer than its
	/// bottom one, on a part 4 studs deep, seen head-on, is as wide at its top as at its bottom.
	#[test]
	fn a_flat_meshs_noise_is_not_stretched_to_its_parts_depth() {
		let (state, renderer) = offline_renderer("flat-mesh");
		let noise = 6.5e-7f32;
		let mut bytes = b"version 2.00\n".to_vec();
		bytes.extend_from_slice(&12u16.to_le_bytes());
		bytes.extend_from_slice(&[36, 12]);
		bytes.extend_from_slice(&4u32.to_le_bytes());
		bytes.extend_from_slice(&4u32.to_le_bytes());
		for (x, y) in [(-2.0f32, -2.0f32), (2.0, -2.0), (2.0, 2.0), (-2.0, 2.0)] {
			let z = if y > 0.0 { -noise } else { noise };
			for value in [x, y, z, 0.0, 0.0, -1.0, (x + 2.0) / 4.0, (y + 2.0) / 4.0, 0.0] {
				bytes.extend_from_slice(&value.to_le_bytes());
			}
		}
		for face in [[0u32, 1, 2], [0, 2, 3], [0, 2, 1], [0, 3, 2]] {
			for index in face {
				bytes.extend_from_slice(&index.to_le_bytes());
			}
		}
		let path = state.path().join("flat.mesh");
		std::fs::write(&path, bytes).unwrap();
		let uri = file_uri(&path);
		let size = 96u32;
		let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -12.0], target: [0.0; 3], fov: 40.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		let mut model = crate::scene::build::ModelBuilder::new("Model");
		let part = model.part(&crate::scene::build::PartSpec { class: "MeshPart", name: "Quad".into(), size: glam::Vec3::new(4.0, 4.0, 4.0), color: [255; 3], material: 288, cast_shadow: false, ..Default::default() });
		model.set(part, "MeshContent", Content::from_uri(uri.as_str()));
		model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 2.0 * noise));
		let scene = crate::scene::extract::extract(&model.into_document());
		let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		let rgba = &images[0].rgba;
		let lit = |row: u32| (0..size).filter(|&column| rgba[((row * size + column) * 4) as usize] > 100).count();
		let rows: Vec<u32> = (0..size).filter(|&row| lit(row) > 0).collect();
		let (top, bottom) = (lit(rows[1]), lit(rows[rows.len() - 2]));
		assert!(rows.len() > 20 && top.abs_diff(bottom) <= 1, "the quad's top row {top} px wide, its bottom {bottom} ({} rows)", rows.len());
	}

	/// A MeshPart's FileMesh vertex colours multiply its TextureID / TextureContent as they multiply its
	/// colour, whatever its Color; under a SurfaceAppearance in AlphaMode Overlay they tint the part
	/// colour its map reveals and not the map, and in AlphaMode Transparency they do nothing
	/// (fixtures/vertex-colour-maps.luau in a Roblox 0.747 client). Each case draws as a quad without
	/// vertex colours whose colour or texture holds that product does.
	#[test]
	fn vertex_colours_tint_a_mesh_parts_colour_map() {
		let (state, renderer) = offline_renderer("vertex-colour-map");
		let file = |name: &str, bytes: &[u8]| -> String {
			let path = state.path().join(name);
			std::fs::write(&path, bytes).unwrap();
			file_uri(&path)
		};
		let image = |name: &str, rgba: [u8; 4]| -> String {
			let path = state.path().join(format!("{name}.png"));
			crate::output::write_png(&path, 8, 8, &rgba.repeat(64), false).unwrap();
			file_uri(&path)
		};
		let vertex = [255u8, 128, 64];
		let tinted_mesh = file("tinted.mesh", &quad_mesh([vertex[0], vertex[1], vertex[2], 255]));
		let white_mesh = file("white.mesh", &quad_mesh([255; 4]));
		let times = |a: [u8; 3], b: [u8; 3]| -> [u8; 3] { std::array::from_fn(|c| (a[c] as f32 * b[c] as f32 / 255.0).round() as u8) };
		let size = 32u32;
		let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 20.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		// (mesh, Color, TextureContent, SurfaceAppearance (ColorMap, AlphaMode))
		let draw = |name: &str, mesh: &str, color: [u8; 3], texture: Option<String>, appearance: Option<(String, u32)>| -> [i32; 3] {
			let mut model = crate::scene::build::ModelBuilder::new("Model");
			let part = model.part(&crate::scene::build::PartSpec { class: "MeshPart", name: "Quad".into(), size: glam::Vec3::new(4.0, 4.0, 0.05), color, material: 272, cast_shadow: false, ..Default::default() });
			model.set(part, "MeshContent", Content::from_uri(mesh));
			model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.05));
			if let Some(texture) = &texture {
				model.set(part, "TextureContent", Content::from_uri(texture.as_str()));
			}
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = super::tint_mask_tests::flat_light(0.7);
			if let Some((map, alpha_mode)) = appearance {
				Arc::make_mut(&mut scene.parts[0]).surface_appearance = Some(crate::scene::SurfaceAppearance { color_map: Some(map), alpha_mode, ..Default::default() });
			}
			let (images, stats) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			assert!(stats.missing.iter().all(|reason| reason.contains("rbxasset://")), "{name}: missing {:?}", stats.missing);
			let index = ((size / 2 * size + size / 2) * 4) as usize;
			let pixel: [i32; 3] = std::array::from_fn(|c| images[0].rgba[index + c] as i32);
			assert!(pixel.iter().any(|value| *value > 20), "{name}: the quad drawn {pixel:?}");
			pixel
		};
		let same = |label: &str, got: [i32; 3], want: [i32; 3]| assert!(got.iter().zip(want).all(|(got, want)| (got - want).abs() <= 2), "{label}: {got:?}, expected {want:?}");
		let cream = [204u8, 204, 128];
		// a white map leaves the vertex colours as they are, a tan one takes them; the part's Color shows nowhere
		for texel in [[255u8, 255, 255], [204, 153, 102]] {
			let map = image(&format!("map-{}-{}-{}", texel[0], texel[1], texel[2]), [texel[0], texel[1], texel[2], 255]);
			let product = times(texel, vertex);
			let reference = draw("reference", &white_mesh, [255; 3], Some(image(&format!("product-{}-{}-{}", product[0], product[1], product[2]), [product[0], product[1], product[2], 255])), None);
			same(&format!("map {texel:?} under vertex colour {vertex:?}"), draw("tinted", &tinted_mesh, [255; 3], Some(map.clone()), None), reference);
			same(&format!("map {texel:?} under vertex colour {vertex:?} on a cream part"), draw("tinted-cream", &tinted_mesh, cream, Some(map), None), reference);
		}
		// an Overlay map at alpha 128 over the part colour: the vertex colours tint the colour, not the map
		let overlay = image("overlay", [204, 153, 102, 128]);
		let reference = draw("overlay-reference", &white_mesh, times(cream, vertex), None, Some((overlay.clone(), 0)));
		same("Overlay over a vertex-coloured part", draw("overlay", &tinted_mesh, cream, None, Some((overlay, 0))), reference);
		// in AlphaMode Transparency the map alone: no tint
		let opaque = image("opaque", [204, 153, 102, 255]);
		let reference = draw("transparency-reference", &white_mesh, cream, None, Some((opaque.clone(), 1)));
		same("Transparency over a vertex-coloured part", draw("transparency", &tinted_mesh, cream, None, Some((opaque.clone(), 1))), reference);
		// an EditableImage ColorMap on a SurfaceAppearance decodes with the square (matching MeshPart
		// TextureContent), while an ordinary ColorMap decodes with the sRGB curve
		let editable_dir = state.path().join("editable-images");
		std::fs::create_dir_all(&editable_dir).unwrap();
		let editable_path = editable_dir.join("1-0.png");
		crate::output::write_png(&editable_path, 8, 8, &[204, 153, 102, 255].repeat(64), false).unwrap();
		let editable_uri = file_uri(&editable_path);
		let tex_ref = draw("editable-ref", &white_mesh, [255; 3], Some(opaque.clone()), None);
		let editable_sa = draw("editable-sa", &white_mesh, [255; 3], None, Some((editable_uri, 0)));
		let srgb_sa = draw("srgb-sa", &white_mesh, [255; 3], None, Some((opaque, 0)));
		same("EditableImage SurfaceAppearance ColorMap decodes with the square", editable_sa, tex_ref);
		assert!(editable_sa[1] - srgb_sa[1] >= 6, "ordinary ColorMap stays sRGB-decoded ({srgb_sa:?}) below square-decoded EditableImage ({editable_sa:?})");
	}
