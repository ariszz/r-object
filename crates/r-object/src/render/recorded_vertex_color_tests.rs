// parity-page: measured-rules group="VertexColor of a SpecialMesh"
//! How a SpecialMesh's VertexColor above 2 and below 0 tints its texture, against an unmodified Studio, recorded through its documented
//! scripting API and screen captures (studio-public-api vertex-color: tint.luau and far.luau, takes of a play test's client from two
//! separate sessions, Studio 0.751.0.7511605), graphics quality level 21.

use super::fixture_state::file_uri;
use super::texture_alpha_tests::Kit;
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{CFrame, ContentId, Enum, Matrix3, UDim, UDim2, Vector3};

/// A FileMesh, a card of 4 x 4 studs, under a white texture tinted by `color`.
fn card(kit: &Kit, color: Vec3) -> InstanceBuilder {
	let (mesh, white) = (kit.state.path().join("card.mesh"), kit.state.path().join("white.png"));
	std::fs::write(&mesh, super::vertex_colour_tests::quad_mesh([255; 4])).unwrap();
	crate::output::write_png(&white, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
	InstanceBuilder::new("SpecialMesh")
		.with_property("MeshType", Enum::from_u32(crate::scene::extract::mesh_type::FILE_MESH))
		.with_property("MeshId", ContentId::from(file_uri(&mesh)))
		.with_property("TextureId", ContentId::from(file_uri(&white)))
		.with_property("VertexColor", Vector3::new(color.x, color.y, color.z))
}

/// The middle of a [`card`] in `material`, in an Ambient of `ambient` of 255 and no other light.
fn middle(kit: &Kit, material: u32, color: Vec3, ambient: f32) -> [f32; 3] {
	let mut model = ModelBuilder::new("Model");
	let part = model.part(&PartSpec { size: Vec3::ONE, color: [210, 120, 60], material, ..Default::default() });
	model.child(part, card(kit, color));
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let env = &mut scene.environment;
	(env.brightness, env.ambient, env.outdoor_ambient) = (0.0, Vec3::splat(ambient / 255.0), Vec3::splat(ambient / 255.0));
	(env.environment_diffuse_scale, env.environment_specular_scale, env.global_shadows) = (0.0, 0.0, false);
	let camera = CameraSpec::LookAt { eye: [0.0, 0.0, -20.0], target: [0.0; 3], fov: 20.0 };
	let request = ViewRequest { width: 64, height: 64, camera, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
	kit.render(&scene, &request)[(32 * 64 + 32) * 3..][..3].try_into().unwrap()
}

/// VertexColor tints a texture by its square, with no end at 2: a white one at 2.5, 3, 4, 6, 8 and 12 goes on getting brighter, and one
/// below 0 looks as the same number above it. r-object drew all above 2 as 2 and all below 0 black.
#[test]
fn a_vertex_color_tints_by_its_square_above_2_and_below_0_too() {
	let kit = Kit::new("vertex-color");
	for (value, studio) in [(1.0, 8.0), (2.0, 28.0), (2.5, 42.0), (3.0, 57.0), (4.0, 89.0), (5.0, 121.0), (6.0, 148.0), (8.0, 191.0), (12.0, 233.0), (-1.0, 8.0), (-3.0, 57.0), (-6.0, 148.0)] {
		let shown = middle(&kit, materials::SMOOTH_PLASTIC, Vec3::splat(value), 24.0);
		assert!(shown.iter().all(|level| (level - studio).abs() <= 2.0), "VertexColor {value}: {shown:?}, Studio {studio}");
	}
	let mixed = middle(&kit, materials::SMOOTH_PLASTIC, Vec3::new(8.0, 2.0, -4.0), 24.0);
	assert!(mixed.iter().zip([191.0, 28.0, 89.0]).all(|(level, studio): (&f32, f32)| (level - studio).abs() <= 2.0), "a channel each: {mixed:?}");
}

/// On a ForceField VertexColor does stop at 2, and at -2, which looks the same: Studio's ball reads 14 at 1 and -1, and 39 or 40 at 2, 3,
/// 12, -3 and -6 (a card has one face where the ball has two, so its own levels are lower).
#[test]
fn a_vertex_color_stops_at_2_on_a_forcefield() {
	let kit = Kit::new("vertex-color-forcefield");
	let shown = |value: f32| middle(&kit, crate::cost::FORCEFIELD, Vec3::splat(value), 24.0)[0];
	let (one, two) = (shown(1.0), shown(2.0));
	assert!(two > one + 10.0, "VertexColor 1: {one}, 2: {two}");
	assert_eq!(shown(-1.0), one);
	for value in [3.0, 12.0, 1e20, -2.0, -3.0, -6.0] {
		assert_eq!(shown(value), two, "VertexColor {value}, as 2");
	}
}

/// The square goes on far past any colour: in an Ambient of 2 of 255 Studio's red reads 20 at 20, 95 at 50 and 196 at 100. From 256 to
/// 3e38, either way from 0, it reads 255, its own glow included, which this view leaves out; infinite or no number it is black.
#[test]
fn a_vertex_color_far_past_any_colour_stays_one() {
	let kit = Kit::new("vertex-color-far");
	let far = [(20.0, 20.0), (50.0, 95.0), (100.0, 196.0), (1e3, 255.0), (1e4, 255.0), (1e20, 255.0), (-1e20, 255.0), (3e38, 255.0)];
	for (value, studio) in far.into_iter().chain([(f32::INFINITY, 0.0), (f32::NEG_INFINITY, 0.0), (f32::NAN, 0.0)]) {
		let shown = middle(&kit, materials::SMOOTH_PLASTIC, Vec3::new(value, 0.0, 0.0), 2.0);
		assert!((shown[0] - studio).abs() <= 3.0 && shown[1] < 5.0 && shown[2] < 5.0, "VertexColor {value}: {shown:?}, Studio {studio}");
	}
}

/// Nor does it harm what is drawn beside or over it: see-through Glass in a ViewportFrame, which nothing else limits, stays within what
/// the frame's half floats hold. The Glass block before the card and the blocks at its sides look the same at any VertexColor. No recording.
#[test]
fn a_vertex_color_far_past_any_colour_harms_no_neighbour_in_a_viewport_frame() {
	let kit = Kit::new("vertex-color-viewport");
	let part = |material: u32, transparency: f32, position: Vector3| {
		InstanceBuilder::new("Part").with_property("Size", Vector3::new(1.0, 1.0, 1.0)).with_property("Material", Enum::from_u32(material)).with_property("Transparency", transparency).with_property("CFrame", CFrame::new(position, Matrix3::identity()))
	};
	let shown = |value: f32| {
		let mut frame = InstanceBuilder::new("ViewportFrame").with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)));
		frame = frame.with_child(part(materials::GLASS, 0.25, Vector3::new(0.0, 0.0, 0.0)).with_child(card(&kit, Vec3::splat(value))));
		for (material, x, z) in [(materials::GLASS, 0.0, -2.0), (materials::GLASS, 3.5, 0.0), (materials::SMOOTH_PLASTIC, -3.5, 0.0)] {
			frame = frame.with_child(part(material, 0.0, Vector3::new(x, 0.0, z)));
		}
		let mut model = ModelBuilder::new("Model");
		let player = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
		model.child(player, InstanceBuilder::new("ScreenGui").with_child(frame));
		let scene = crate::scene::extract::extract(&model.into_document());
		let camera = CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 50.0 };
		let request = ViewRequest { width: 64, height: 64, camera, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		// (Glass's own pictures are Roblox's and not here: it is drawn without them)
		let (images, _) = kit.renderer.render(&scene.guis[0].viewports[0].scene, std::slice::from_ref(&request)).unwrap();
		images[0].rgba.chunks(4).map(|pixel| [pixel[0], pixel[1], pixel[2]]).collect::<Vec<_>>()
	};
	let plain = shown(1.0);
	for value in [1e3, 1e4, 1e9, -1e20, 3e38] {
		let tinted = shown(value);
		for (index, (tinted, plain)) in tinted.iter().zip(&plain).enumerate() {
			let (x, y) = ((index % 64) as i32 - 32, (index / 64) as i32 - 32);
			// (left out: the edges of the card and of the block before it)
			let (on_card, on_block) = (x.abs().max(y.abs()) < 12, x.abs().max(y.abs()) < 4);
			if on_block || x.abs().max(y.abs()) > 16 {
				assert_eq!(tinted, plain, "VertexColor {value}, a neighbour at {x}, {y}");
			} else if on_card && x.abs().max(y.abs()) > 7 {
				assert_eq!(*tinted, [255; 3], "VertexColor {value}, the card at {x}, {y}");
			}
		}
	}
}
