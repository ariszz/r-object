// parity-page: measured-rules group="BlurEffect by view size"
//! BlurEffect's width against an unmodified Studio in Edit mode, recorded through its documented scripting API and screen captures
//! (studio-harness: `r-object studio`, Studio 0.752.400.7521760), graphics quality level 21, a 1063 x 1189 view, two takes in separate sessions, alike to the pixel: a straight edge
//! between two flat greys (blur-edgebright-*, blur-edge-*). The recordings of a 2880 x 1620 view are in recorded_post_tests.rs.

use super::fixture_state::FixtureState;
use super::recorded_scenes::Shot;
use super::*;
use crate::scene::Environment;
use crate::scene::build::{ModelBuilder, PartSpec};
use crate::scene::environment::PostEffect;

/// The straight edge between two flat greys under a BlurEffect, against Studio 0.752.400.7521760 through its public API at graphics quality
/// level 21 in a view of 1063 x 1189 (blur-edgebright-*, blur-edge-*, 2026-12-22): the levels at 13 distances from the edge's
/// own pixel, each the mean of 80 rows, which are alike.
#[test]
fn a_blurred_edge_shows_studio_s_levels_in_a_view_1189_pixels_tall() {
	const AT: [i32; 13] = [-40, -28, -20, -14, -8, -4, 0, 4, 8, 14, 20, 28, 40];
	let recorded: [([u8; 2], f32, [f32; 13]); 7] = [
		([20, 255], 2.0, [5.0, 5.0, 5.0, 5.0, 5.8, 10.0, 143.0, 222.0, 224.0, 224.0, 224.0, 224.0, 224.0]),
		([20, 255], 8.0, [5.0, 5.0, 5.0, 5.0, 6.0, 24.0, 143.0, 216.0, 223.6, 224.0, 224.0, 224.0, 224.0]),
		([20, 255], 12.0, [5.0, 5.0, 5.0, 6.0, 14.0, 55.0, 143.0, 201.0, 219.0, 224.0, 224.0, 224.0, 224.0]),
		([20, 255], 24.0, [5.0, 5.0, 7.0, 18.0, 51.0, 95.0, 143.0, 180.0, 203.0, 217.0, 223.0, 224.0, 224.0]),
		([20, 255], 48.0, [6.0, 15.0, 33.0, 58.0, 93.0, 119.0, 143.0, 164.0, 181.0, 199.0, 211.0, 219.0, 224.0]),
		([40, 150], 40.0, [20.0, 24.0, 31.0, 43.0, 60.0, 74.0, 89.0, 104.0, 117.0, 133.0, 144.0, 153.0, 156.0]),
		([40, 150], 56.0, [23.0, 31.0, 42.0, 53.0, 68.0, 78.0, 89.0, 100.0, 110.0, 124.0, 134.0, 144.0, 153.0]),
	];
	let state = FixtureState::new("recorded-blur");
	let renderer = state.renderer();
	for (greys, size, levels) in recorded {
		let mut model = ModelBuilder::new("Edge");
		for (side, grey) in [-15.0, 15.0].into_iter().zip(greys) {
			model.part(&PartSpec { name: "Half".into(), cframe: Affine3A::from_translation(Vec3::new(side, 0.0, -0.5)), size: Vec3::new(30.0, 20.0, 1.0), color: [grey; 3], material: 272, cast_shadow: false, ..Default::default() });
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.environment = Environment { effects: vec![PostEffect::Blur { size }], brightness: 0.0, ambient: Vec3::ONE, outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Environment::default() };
		let camera = CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0, 0.0, 0.0], fov: 53.130_1 };
		let view = ViewRequest { width: 1063, height: 1189, camera, background: Background::Sky, ..Default::default() };
		let (images, _) = renderer.render(&scene, &[view]).expect("a render");
		let shown = AT.map(|x| images[0].rgba[(594 * 1063 + (531 + x) as usize) * 4] as f32);
		assert!(shown.iter().zip(levels).all(|(shown, level)| (shown - level).abs() <= 1.01), "Size {size}, {greys:?}: {shown:?}, Studio {levels:?}");
	}
}

// six tiles before a wall in flat light under a BlurEffect of Size 56 and a ColorCorrectionEffect (tools/board/places/effects-by-quality.rbxlx,
// opened as it is) in an unmodified Studio 0.751.0.7511593 on a Mac, Edit mode, a view of 1117 x 619 points at two pixels a point
// (studio-public-api effects-by-quality, two takes a level, alike to the pixel at every place here), at levels 11 and 12
static AT_11: Shot = Shot::new("board/effects-by-quality.rbxlx", [0.0, 50.0, 30.0], [0.0, 50.0, 0.0], 50.0).seen_at((2234, 1238), 11);
static AT_12: Shot = Shot::new("board/effects-by-quality.rbxlx", [0.0, 50.0, 30.0], [0.0, 50.0, 0.0], 50.0).seen_at((2234, 1238), 12);

/// Under level 12 a large blur ends sooner than its Size says (post::BLUR_OWN_REACH_FROM_LEVEL): how each place changes from level 12 to
/// 11, in the middle of the green tile, 44 and 24 pixels within its left edge, 24 to 60 past it and 36 past its right one. The changes and
/// not the levels, and to within 3 of 255: on that Mac every reach is a texel longer than r-object's, at both levels.
#[test]
fn a_large_blur_ends_sooner_at_level_11_than_at_12() {
	let recorded: [([usize; 2], [f32; 3], [f32; 3]); 8] = [
		([1117, 416], [89.0, 158.0, 63.0], [89.0, 158.0, 63.0]),
		([1026, 416], [88.75, 157.0, 62.5], [87.0, 152.75, 61.0]),
		([1006, 416], [84.25, 143.5, 58.25], [82.75, 139.5, 56.75]),
		([958, 416], [53.5, 62.5, 34.0], [55.0, 66.25, 35.0]),
		([946, 416], [46.5, 45.0, 28.75], [49.0, 51.0, 30.5]),
		([934, 416], [42.5, 34.5, 25.5], [45.0, 40.75, 27.5]),
		([922, 416], [42.0, 34.0, 25.0], [43.0, 35.5, 26.0]),
		([1288, 416], [46.5, 45.0, 28.75], [49.0, 51.0, 30.5]),
	];
	let [low, whole] = [&AT_11, &AT_12].map(|shot| recorded.map(|(at, ..)| shot.level(at)));
	for (((at, studio_low, studio_whole), low), whole) in recorded.into_iter().zip(low).zip(whole) {
		let [drawn, studio] = [(low, whole), (studio_low, studio_whole)].map(|(low, whole)| Vec3::from(low) - Vec3::from(whole));
		assert!((drawn - studio).abs().max_element() <= 3.0, "{at:?} changes by {drawn}, in Studio by {studio}");
	}
}
