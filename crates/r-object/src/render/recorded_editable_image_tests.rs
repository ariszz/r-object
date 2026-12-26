// parity-page: measured-rules group="EditableImages seen small"
//! How an EditableImage looks where a pixel of the view holds several of its texels, against an unmodified Studio, recorded through
//! its documented scripting API and screen captures (studio-public-api editable-image-levels: maps.luau and appearance.luau, two takes
//! each in Edit mode from separate sessions and one on a play test's client; Studio 0.751.0.7511605), graphics quality level 21.

use super::fixture_state::{FixtureState, file_uri};
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Content, ContentId, Enum, Vector3};

const SMOOTH_PLASTIC: u32 = 272;
/// Texels across a picture, drawn 3.5 to a pixel
const TEXELS: usize = 256;

/// An EditableImage has no smaller levels: checks one texel wide, drawn 3.5 texels to a pixel, show as a coarse pattern in a
/// SurfaceAppearance's ColorMap, NormalMap and MetalnessMap, a MeshPart's TextureContent and a Decal, as they do in Studio's pictures
/// at 2.4 and 4.7 texels to a pixel. An image file has them, and its checks fade to one even colour.
#[test]
fn an_editable_image_seen_small_keeps_its_pattern() {
	let state = FixtureState::new("editable-image-levels");
	let renderer = state.renderer();
	let mesh = state.path().join("card.mesh");
	std::fs::write(&mesh, super::vertex_colour_tests::quad_mesh([255; 4])).unwrap();
	let mesh = file_uri(&mesh);
	// the same pictures in the folder r-engine writes EditableImages to, and beside it
	let editable_images = state.path().join("editable-images");
	std::fs::create_dir_all(&editable_images).unwrap();
	let spreads = |folder: &std::path::Path| {
		let checks = |name: &str, a: [u8; 3], b: [u8; 3]| {
			let rgba: Vec<u8> = (0..TEXELS * TEXELS).flat_map(|i| if (i % TEXELS + i / TEXELS).is_multiple_of(2) { a } else { b }.into_iter().chain([255])).collect();
			let path = folder.join(name);
			crate::output::write_png(&path, TEXELS as u32, TEXELS as u32, &rgba, false).unwrap();
			file_uri(&path)
		};
		let (steps, leans) = (checks("steps.png", [0; 3], [255; 3]), checks("leans.png", [128, 30, 200], [128, 226, 200]));
		let mut model = ModelBuilder::new("Cards");
		let cards = [("ColorMap", &steps), ("NormalMap", &leans), ("MetalnessMap", &steps), ("TextureContent", &steps), ("Decal", &steps)];
		for (i, &(shown_by, picture)) in cards.iter().enumerate() {
			let at = Affine3A::from_translation(Vec3::new(i as f32 * 5.0 - 10.0, 0.0, 0.0));
			let color = if shown_by == "MetalnessMap" { [230, 60, 20] } else { [160; 3] };
			let class = if shown_by == "Decal" { "Part" } else { "MeshPart" };
			let part = model.part(&PartSpec { class, name: shown_by.into(), cframe: at, size: Vec3::new(4.0, 4.0, 0.05), color, material: SMOOTH_PLASTIC, cast_shadow: false, ..Default::default() });
			if class == "MeshPart" {
				model.set(part, "MeshContent", Content::from_uri(mesh.as_str()));
				model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.05));
			}
			match shown_by {
				"TextureContent" => model.set(part, shown_by, Content::from_uri(picture.as_str())),
				"Decal" => drop(model.child(part, InstanceBuilder::new("Decal").with_property("Texture", ContentId::from(picture.as_str())).with_property("Face", Enum::from_u32(5)))),
				_ => drop(model.child(part, InstanceBuilder::new("SurfaceAppearance").with_property(shown_by, ContentId::from(picture.as_str())))),
			}
		}
		let scene = crate::scene::extract::extract(&model.into_document());
		let (width, height) = (512usize, 256usize);
		let camera = CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0; 3], fov: 20.0 };
		let view = ViewRequest { width: width as u32, height: height as u32, camera, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		let rgba = renderer.render(&scene, &[view]).unwrap().0.swap_remove(0).rgba;
		// the middle 48 x 48 pixels of each card (they stand from right to left in the view)
		let pixels_per_stud = height as f32 / (2.0 * 40.0 * 10f32.to_radians().tan());
		std::array::from_fn::<_, 5, _>(|i| {
			let middle = (width as f32 / 2.0 - (i as f32 * 5.0 - 10.0) * pixels_per_stud) as usize;
			let greens: Vec<f32> = (0..48 * 48).map(|k| rgba[((height / 2 - 24 + k / 48) * width + middle - 24 + k % 48) * 4 + 1] as f32).collect();
			let mean = greens.iter().sum::<f32>() / greens.len() as f32;
			assert!(mean > 20.0, "{}: drawn at all, {mean}", cards[i].0);
			(cards[i].0, (greens.iter().map(|green| (green - mean).powi(2)).sum::<f32>() / greens.len() as f32).sqrt())
		})
	};
	let (editable, file) = (spreads(&editable_images), spreads(state.path()));
	for ((shown_by, editable), (_, file)) in editable.into_iter().zip(file) {
		let least = if shown_by == "MetalnessMap" { 1.0 } else { 10.0 };
		assert!(editable > least, "{shown_by}: an EditableImage keeps its pattern, spread {editable}");
		assert!(file < 0.6, "{shown_by}: an image file fades to one colour, spread {file}");
	}
}
