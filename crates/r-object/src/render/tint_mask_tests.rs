	use super::*;
	use crate::render::fixture_state::{file_uri, offline_renderer};

#[doc(hidden)]
#[cfg(test)]
pub use r_object_test_kit::render::tint_mask_tests::in_test_kit;
pub(crate) use in_test_kit::flat_light;

	/// A SurfaceAppearance in AlphaMode TintMask multiplies its texel by Color mixed from white by the
	/// texel's alpha, both as stored, and decodes the product as it decodes the map (Studio, tintmask-ramp):
	/// each cell draws as an untinted map holding that product does, the texel itself at alpha 0.
	#[test]
	fn a_tint_mask_mixes_color_into_the_stored_texel() {
		let (state, renderer) = offline_renderer("tint-mask");
		let (texel, color) = ([204u8, 128, 77], Vec3::new(0.3, 0.6, 0.9));
		let size = 32u32;
		let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 20.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		let draw = |name: &str, rgba: [u8; 4], color: Vec3| -> [i32; 3] {
			let path = state.path().join(format!("{name}.png"));
			crate::output::write_png(&path, 8, 8, &rgba.repeat(64), false).unwrap();
			let mut model = crate::scene::build::ModelBuilder::new("Plate");
			model.part(&crate::scene::build::PartSpec { name: "Plate".into(), size: Vec3::new(4.0, 4.0, 1.0), cast_shadow: false, ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = flat_light(0.7);
			Arc::make_mut(&mut scene.parts[0]).surface_appearance = Some(crate::scene::SurfaceAppearance { color_map: Some(file_uri(&path)), alpha_mode: 2, color, ..Default::default() });
			let (images, stats) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			// the colour map loaded: nothing can be missing here but a file an rbxasset:// name reads from a
			// Studio install
			assert!(stats.missing.iter().all(|reason| reason.contains("rbxasset://")), "{name}: missing {:?}", stats.missing);
			let index = ((size / 2 * size + size / 2) * 4) as usize;
			std::array::from_fn(|c| images[0].rgba[index + c] as i32)
		};
		for alpha in [0u8, 73, 146, 219, 255] {
			let weight = alpha as f32 / 255.0;
			let stored: [u8; 3] = std::array::from_fn(|c| (texel[c] as f32 * (1.0 + (color[c] - 1.0) * weight)).round() as u8);
			let tinted = draw(&format!("tinted-{alpha}"), [texel[0], texel[1], texel[2], alpha], color);
			let reference = draw(&format!("reference-{alpha}"), [stored[0], stored[1], stored[2], 0], Vec3::ONE);
			assert!(tinted.iter().zip(reference).all(|(tinted, reference)| (tinted - reference).abs() <= 2), "alpha {alpha}: tinted {tinted:?}, an untinted map of {stored:?} {reference:?}");
			assert!(reference.iter().all(|value| (12..240).contains(value)), "alpha {alpha}: the plate lit within range {reference:?}");
		}
	}

	/// Under TintMask the glow takes the tinted colour, not the stored texel, and the mask by its red
	/// channel (Studio, tintmask-emission): a texel O / C at alpha 1 under Color C glows as O at alpha 0
	/// does with a white mask; with its own stored texel as the mask it glows as O's own mask does once
	/// EmissiveTint is C's red.
	#[test]
	fn a_tint_mask_glows_in_the_tinted_colour() {
		let (state, renderer) = offline_renderer("tint-mask-emission");
		let size = 32u32;
		let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 20.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		let uri = |name: &str, rgba: [u8; 4]| -> String {
			let path = state.path().join(format!("{name}.png"));
			crate::output::write_png(&path, 8, 8, &rgba.repeat(64), false).unwrap();
			file_uri(&path)
		};
		let draw = |name: &str, texel: [u8; 4], color: Vec3, mask: [u8; 3], tint: Vec3, strength: f32| -> [i32; 3] {
			let mut model = crate::scene::build::ModelBuilder::new("Plate");
			model.part(&crate::scene::build::PartSpec { name: "Plate".into(), size: Vec3::new(4.0, 4.0, 1.0), cast_shadow: false, ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = flat_light(0.3);
			Arc::make_mut(&mut scene.parts[0]).surface_appearance = Some(crate::scene::SurfaceAppearance {
				color_map: Some(uri(&format!("{name}-map"), texel)),
				alpha_mode: 2,
				color,
				emissive_mask: Some(uri(&format!("{name}-mask"), [mask[0], mask[1], mask[2], 255])),
				emissive_strength: strength,
				emissive_tint: tint,
				..Default::default()
			});
			let (images, stats) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			assert!(stats.missing.iter().all(|reason| reason.contains("rbxasset://")), "{name}: missing {:?}", stats.missing);
			let index = ((size / 2 * size + size / 2) * 4) as usize;
			std::array::from_fn(|c| images[0].rgba[index + c] as i32)
		};
		let cases: [(&str, [u8; 3], Vec3); 2] = [("gray", [82, 82, 82], Vec3::splat(0.4)), ("warm", [92, 38, 20], Vec3::new(0.6, 0.3, 0.2))];
		for (case, original, color) in cases {
			let stored: [u8; 3] = std::array::from_fn(|c| (original[c] as f32 / color[c]).round().min(255.0) as u8);
			let dark = draw(&format!("{case}-dark"), [original[0], original[1], original[2], 0], Vec3::ONE, [255; 3], Vec3::ONE, 0.0);
			for strength in [1.0f32, 2.0, 4.0] {
				let label = format!("{case} strength {strength}");
				let reference = draw(&format!("{case}-{strength}-original"), [original[0], original[1], original[2], 0], Vec3::ONE, [255; 3], Vec3::ONE, strength);
				assert!(reference[0] - dark[0] > 20, "{label}: the white mask glows {reference:?} over {dark:?}");
				let tinted = draw(&format!("{case}-{strength}-tinted"), [stored[0], stored[1], stored[2], 255], color, [255; 3], Vec3::ONE, strength);
				assert!(tinted.iter().zip(reference).all(|(tinted, reference)| (tinted - reference).abs() <= 2), "{label}: {stored:?} under {color} glows {tinted:?}, {original:?} {reference:?}");
				let own = draw(&format!("{case}-{strength}-own"), [original[0], original[1], original[2], 0], Vec3::ONE, original, Vec3::ONE, strength);
				let masked = draw(&format!("{case}-{strength}-masked"), [stored[0], stored[1], stored[2], 255], color, stored, Vec3::splat(color.x), strength);
				assert!(masked.iter().zip(own).all(|(masked, own)| (masked - own).abs() <= 2), "{label}: its stored mask under EmissiveTint {} glows {masked:?}, {original:?}'s own {own:?}", color.x);
			}
		}
	}
