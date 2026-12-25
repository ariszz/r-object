// parity-page: measured-rules group="ForceField contact glow by distance"
//! How near a ForceField's glow takes the surface behind it to be, by the distance from the camera, against an unmodified Studio in Edit
//! mode, recorded through its documented scripting API and screen captures (studio-harness: `r-object studio`, Studio 0.752.400.7521760), graphics quality
//! level 21, a 1063 x 1189 view, the 0.02 stud and 499 stud scenes taken again in a second session, alike to the pixel: a black ForceField block 0.02 studs before white Neon at six distances from
//! 8 to 79.1 studs, and one flush with it 498.8 and 499 studs off.

use super::fixture_state::FixtureState;
use super::*;
use crate::scene::camera::{CameraInstance, FieldOfViewMode, OrthographicMode, ProjectionType};

/// A ForceField's contact glow reads the depth behind it in steps of 1/65,535 of 500 studs and nothing from 499 studs on
/// (mesh.wgsl FORCEFIELD_DEPTH_STEP): the green of a black ForceField block before white Neon in Studio 0.752.400 (Edit,
/// quality level 21, 1063 x 1189), 0.02 studs off at six distances, where one glow for that gap would read 40 to 44, and
/// flush with it on either side of the last distance it glows at.
#[test]
fn a_forcefields_contact_glow_reads_the_depth_behind_in_steps_and_ends_at_499_studs() {
	let state = FixtureState::new("forcefield-depth");
	let renderer = state.renderer();
	let looking = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
	let perspective = |near: Option<f32>| CameraSpec::CFrame { components: looking, fov: 4.0, near };
	let green = |distance: f32, gap: f32, camera: CameraSpec| -> u8 {
		let side = distance * 0.1;
		let block = |name: &str, front: f32, depth: f32, shade: u8, material: u32| crate::scene::build::PartSpec { name: name.into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, front - depth / 2.0)), size: Vec3::new(side, side, depth), color: [shade; 3], material, cast_shadow: false, ..Default::default() };
		let mut model = crate::scene::build::ModelBuilder::new("Field");
		model.part(&block("Neon", -distance, 1.0, 255, 288));
		model.part(&block("Field", -distance + gap + 0.5, 0.5, 0, 1584));
		let scene = crate::scene::extract::extract(&model.into_document());
		let request = ViewRequest { width: 32, height: 32, camera, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		images[0].rgba[(16 * 32 + 16) * 4 + 1]
	};
	for (distance, studio) in [(8.0, 50), (12.5, 31), (20.0, 31), (35.0, 31), (70.0, 47), (79.1, 54)] {
		let shown = green(distance, 0.02, perspective(None));
		assert!(shown.abs_diff(studio) <= 2, "0.02 studs before Neon {distance} studs off: {shown}, Studio {studio}");
	}
	// (at any near plane: the depth stored for 499 studs can read back as 498.99997, by the arithmetic with 0.140625, on an RTX 5080
	// with 0.17 and 0.33)
	for near_plane in [None, Some(0.140625), Some(0.17), Some(0.33), Some(0.05), Some(1.0), Some(7.7)] {
		let (near, far) = (green(498.8, 0.0, perspective(near_plane)), green(499.0, 0.0, perspective(near_plane)));
		assert!(near < 16 && far > 250, "flush with Neon 498.8 and 499 studs off, near plane {near_plane:?}: {near} and {far}, Studio 8 and 255");
	}
	// before an orthographic camera the glow is whole, whatever the gap and the distance (Studio's beta feature Orthographic Camera)
	let orthographic = |studs: f32| CameraSpec::Instance(CameraInstance { components: looking, field_of_view: 70.0, field_of_view_mode: FieldOfViewMode::Vertical, projection_type: ProjectionType::Orthographic, orthographic_mode: OrthographicMode::Vertical, orthographic_size: studs, focus: None });
	for (distance, gap) in [(8.0, 0.0), (8.0, 0.02), (100.0, 0.02), (510.0, 0.0), (510.0, 0.02), (10.02, 0.02), (10.27, 0.27), (15.0, 5.0), (110.0, 100.0), (310.0, 300.0)] {
		let shown = green(distance, gap, orthographic(distance * 0.05));
		assert!(shown < 16, "{gap} studs before Neon {distance} studs from an orthographic camera: {shown}, Studio 3 to 9");
	}
}

/// A ForceField flush with a wall glows alike up to the wall's own edges, where the next pixel shows what lies far behind: in the scene
/// board's coplanar/decal-under-flush-ForceField (Studio 0.751, both takes) the slab's outer rows and columns read as its middle does,
/// where the depth taken towards the next pixel whatever it showed drew them up to 33 of 255 lighter.
#[test]
fn a_flush_forcefield_glows_alike_up_to_the_edges_of_what_it_touches() {
	let rules = FixtureState::new("forcefield-edges");
	let renderer = rules.renderer();
	let block = |name: &str, z: f32, depth: f32, shade: u8, material: u32| crate::scene::build::PartSpec { name: name.into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, z)), size: Vec3::new(4.0, 4.0, depth), color: [shade; 3], material, cast_shadow: false, ..Default::default() };
	let mut model = crate::scene::build::ModelBuilder::new("Flush");
	model.part(&block("Wall", -0.5, 1.0, 255, 288));
	model.part(&block("Field", 0.1, 0.2, 0, 1584));
	let scene = crate::scene::extract::extract(&model.into_document());
	// 4 studs are 30.4 of the 64 pixels across the wall's front: pixels 17 to 46 are covered whole
	let fov = 2.0 * (4.0f32 / 30.4 * 32.0 / 10.0).atan().to_degrees();
	let request = ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov }, background: Background::Color([1.0; 3]), bloom: false, ..Default::default() };
	let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
	let green = |x: usize, y: usize| images[0].rgba[(y * 64 + x) * 4 + 1];
	let middle = green(32, 32);
	for (x, y) in [(17, 32), (46, 32), (32, 17), (32, 46), (17, 17), (46, 46)] {
		assert!(green(x, y).abs_diff(middle) <= 1, "at {x}, {y} the slab shows {}, in its middle {middle}", green(x, y));
	}
	assert!(middle < 40, "flush with the wall the slab is nearly solid: {middle}");
}
