//! PointLight, SpotLight and SurfaceLight against a Studio recording taken through the public API (studio-harness, Studio
//! 0.751.630.7511057, graphics quality level 21): 3d-light/lane-light-sources-mixed/2026-12-17-231730-cc3054 (repeat 3),
//! twelve lights at ranges, brightnesses, angles and sizes no other recording has, one test per light. r-object's constants for lights were fitted on other
//! recordings (recorded_light_tests.rs) and fixed before this one was made; so were the points, from the scene's geometry.

use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Color3, Enum, Variant};

use super::docs_light_tests::lighting;
use super::recorded_light_tests::{Recorded, assert_recorded_at};
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};

/// Each light: its class, place, the size of the part that holds it, Range, Brightness, Color, Shadows, Face (Enum.NormalId)
/// and Angle (both of no effect on a PointLight).
type Light = (&'static str, [f32; 3], [f32; 3], f32, f32, [f32; 3], bool, u32, f32);
const LIGHTS: [Light; 12] = [
	("SpotLight", [-36.0, 9.0, -24.0], [1.0, 1.0, 1.0], 24.0, 3.0, [255.0, 255.0, 255.0], false, 4, 20.0),
	("SpotLight", [-12.0, 8.0, -24.0], [1.0, 1.0, 1.0], 20.0, 1.5, [255.0, 170.0, 90.0], false, 4, 60.0),
	("SpotLight", [12.0, 6.0, -24.0], [1.0, 1.0, 1.0], 18.0, 0.7, [255.0, 255.0, 255.0], true, 4, 100.0),
	("SpotLight", [36.0, 5.0, -24.0], [1.0, 1.0, 1.0], 30.0, 5.0, [140.0, 200.0, 255.0], false, 4, 140.0),
	("SurfaceLight", [-36.0, 7.0, 0.0], [4.0, 1.0, 2.0], 14.0, 1.5, [255.0, 255.0, 255.0], false, 4, 0.0),
	("SurfaceLight", [-12.0, 5.0, 0.0], [2.0, 1.0, 2.0], 22.0, 4.0, [255.0, 255.0, 255.0], true, 4, 45.0),
	("SurfaceLight", [12.0, 8.0, 0.0], [1.0, 1.0, 5.0], 18.0, 2.5, [255.0, 120.0, 160.0], false, 4, 120.0),
	("SurfaceLight", [36.0, 4.0, 0.0], [3.0, 1.0, 3.0], 10.0, 0.4, [255.0, 255.0, 255.0], false, 4, 160.0),
	("PointLight", [-36.0, 3.0, 24.0], [1.0, 1.0, 1.0], 11.0, 0.6, [255.0, 255.0, 255.0], false, 4, 90.0),
	("PointLight", [-12.0, 8.0, 24.0], [1.0, 1.0, 1.0], 26.0, 3.0, [200.0, 255.0, 170.0], false, 4, 90.0),
	("PointLight", [12.0, 5.0, 24.0], [1.0, 1.0, 1.0], 19.0, 6.0, [255.0, 255.0, 255.0], true, 4, 90.0),
	("PointLight", [36.0, 2.0, 24.0], [1.0, 1.0, 1.0], 6.0, 1.4, [255.0, 90.0, 60.0], false, 4, 90.0),
];
/// The size and place of what stands on the floor.
const BLOCKS: [([f32; 3], [f32; 3]); 4] = [
	([6.0, 5.0, 0.5], [-12.0, 2.5, -31.0]),
	([6.0, 5.0, 0.5], [12.0, 2.5, -7.0]),
	([6.0, 5.0, 0.5], [12.0, 2.5, 17.0]),
	([1.0, 2.0, 1.0], [-9.0, 1.0, 1.0]),
];

fn scene() -> Scene {
	let mut model = ModelBuilder::new("Recorded");
	let mut part = |size: [f32; 3], at: [f32; 3], transparency: f32| {
		model.part(&PartSpec { name: "Part".into(), cframe: Affine3A::from_translation(at.into()), size: size.into(), color: [163, 162, 165], material: 272, transparency, ..Default::default() })
	};
	part([400.0, 1.0, 400.0], [0.0, -0.5, 0.0], 0.0);
	for (size, at) in BLOCKS {
		part(size, at, 0.0);
	}
	let holders = LIGHTS.map(|light| part(light.2, light.1, 1.0));
	for ((class, _, _, range, brightness, color, shadows, face, angle), holder) in LIGHTS.into_iter().zip(holders) {
		let [r, g, b] = color.map(|channel| channel / 255.0);
		let properties = [("Range", Variant::from(range)), ("Brightness", brightness.into()), ("Color", Color3::new(r, g, b).into()), ("Shadows", shadows.into())];
		let mut light = InstanceBuilder::new(class).with_properties(properties);
		if class != "PointLight" {
			light = light.with_property("Face", Enum::from_u32(face)).with_property("Angle", angle);
		}
		model.child(holder, light);
	}
	let root = model.dom.root_ref();
	let properties = [("ClockTime", Variant::from(0.0f32)), ("GeographicLatitude", 0.0f32.into()), ("GlobalShadows", true.into()), ("ShadowSoftness", 0.2f32.into())];
	model.child(root, lighting(&properties, vec![]));
	crate::scene::extract::extract(&model.into_document())
}

static MIXED_LIGHTS: Recorded = Recorded::new(Vec3::new(10.0, 92.0, 88.0), Vec3::new(0.0, 0.0, 2.0), 50.0, scene);

/// SpotLight, Range 24, Brightness 3, Angle 20. Points: right under the light, 0.6 studs to its left, 1.1 studs to its
/// left, 3.1 studs to its left, past the cone, 0.8 studs before it.
#[test]
fn recorded_mixed_spot_light_range_24_brightness_3_angle_20() {
	assert_recorded_at(&MIXED_LIGHTS, &[([-36.0, 0.0, -24.0], [232.25, 231.75, 233.125]), ([-36.6, 0.0, -24.0], [218.8125, 218.125, 219.875]), ([-37.1, 0.0, -24.0], [149.125, 148.3125, 151.0]), ([-39.1, 0.0, -24.0], [1.0, 1.0, 1.0]), ([-36.0, 0.0, -23.2], [195.5625, 194.6875, 196.9375])]);
}

/// SpotLight, Range 20, Brightness 1.5, Angle 60. Points: right under the light, 1.6 studs to its left, 3.2 studs to its
/// left, 6.1 studs to its left, past the cone, 2.3 studs before it, middle of the board behind it, the board behind it,
/// near its foot.
#[test]
fn recorded_mixed_spot_light_range_20_brightness_1_and_a_half_angle_60() {
	assert_recorded_at(&MIXED_LIGHTS, &[([-12.0, 0.0, -24.0], [199.0, 133.0, 49.0625]), ([-13.6, 0.0, -24.0], [175.125, 106.6875, 36.5]), ([-15.2, 0.0, -24.0], [81.0625, 38.6875, 11.5625]), ([-18.1, 0.0, -24.0], [1.0, 1.0, 1.0]), ([-12.0, 0.0, -21.7], [151.625, 86.1875, 27.6875]), ([-12.0, 2.5, -30.75], [1.0, 1.0, 1.0]), ([-13.5, 0.8, -30.75], [1.0, 1.0, 1.0])]);
}

/// SpotLight, Range 18, Brightness 0.7, Angle 100, Shadows. Points: right under the light, 2.5 studs to its left, 5 studs
/// to its left, 8.7 studs to its left, past the cone, 3.6 studs before it.
#[test]
fn recorded_mixed_spot_light_range_18_brightness_point_7_angle_100_shadows() {
	assert_recorded_at(&MIXED_LIGHTS, &[([12.0, 0.0, -24.0], [143.6875, 142.875, 145.875]), ([9.5, 0.0, -24.0], [101.875, 100.9375, 103.5625]), ([7.0, 0.0, -24.0], [23.6875, 23.5, 24.25]), ([3.3, 0.0, -24.0], [1.0, 1.0, 1.0]), ([12.0, 0.0, -20.4], [80.5625, 80.125, 81.8125])]);
}

/// SpotLight, Range 30, Brightness 5, Angle 140. Points: right under the light, 4.8 studs to its left, 9.6 studs to its
/// left, 15.2 studs to its left, past the cone, 6.9 studs before it.
#[test]
fn recorded_mixed_spot_light_range_30_brightness_5_angle_140() {
	assert_recorded_at(&MIXED_LIGHTS, &[([36.0, 0.0, -24.0], [201.8125, 237.25, 249.0]), ([31.2, 0.0, -24.0], [86.25, 141.75, 184.6875]), ([26.4, 0.0, -24.0], [8.4375, 16.3125, 27.125]), ([20.8, 0.0, -24.0], [1.0, 1.0, 1.0]), ([36.0, 0.0, -17.1], [49.3125, 90.625, 130.5625])]);
}

/// SurfaceLight, Range 14, Brightness 1.5, Angle 0. Points: right under the light, 0.7 studs to its left, 1.4 studs to its
/// left, 3.5 studs to its left, past the cone, 1 studs before it.
#[test]
fn recorded_mixed_surface_light_range_14_brightness_1_and_a_half_angle_0() {
	assert_recorded_at(&MIXED_LIGHTS, &[([-36.0, 0.0, 0.0], [200.0, 199.0, 201.0]), ([-36.7, 0.0, 0.0], [200.0, 199.0, 201.0]), ([-37.4, 0.0, 0.0], [200.0, 199.0, 201.0]), ([-39.5, 0.0, 0.0], [1.0, 1.0, 1.0]), ([-36.0, 0.0, 1.0], [117.4375, 116.75, 118.1875])]);
}

/// SurfaceLight, Range 22, Brightness 4, Angle 45, Shadows. Points: right under the light, 1 studs to its left, 2 studs to
/// its left, 4.4 studs to its left, past the cone, 1.4 studs before it.
#[test]
fn recorded_mixed_surface_light_range_22_brightness_4_angle_45_shadows() {
	assert_recorded_at(&MIXED_LIGHTS, &[([-12.0, 0.0, 0.0], [242.0, 242.0, 243.0]), ([-13.0, 0.0, 0.0], [242.0, 242.0, 242.875]), ([-14.0, 0.0, 0.0], [215.75, 215.25, 216.8125]), ([-16.4, 0.0, 0.0], [1.5, 2.0625, 1.5]), ([-12.0, 0.0, 1.4], [240.5, 240.625, 241.125])]);
}

/// SurfaceLight, Range 18, Brightness 2.5, Angle 120. Points: right under the light, 4.7 studs to its left, 9.4 studs to
/// its left, 15 studs to its left, past the cone, 6.7 studs before it, middle of the board behind it, the board behind it,
/// near its foot.
#[test]
fn recorded_mixed_surface_light_range_18_brightness_2_and_a_half_angle_120() {
	assert_recorded_at(&MIXED_LIGHTS, &[([12.0, 0.0, 0.0], [227.0, 115.0, 166.0]), ([7.3, 0.0, 0.0], [193.375, 74.3125, 119.0]), ([2.6, 0.0, 0.0], [47.8125, 10.75, 19.8125]), ([-3.0, 0.0, 0.0], [1.0, 1.0, 1.0]), ([12.0, 0.0, 6.7], [216.5625, 100.4375, 149.125]), ([12.0, 2.5, -6.75], [126.3125, 35.1875, 61.9375]), ([10.5, 0.8, -6.75], [148.6875, 45.0625, 77.6875])]);
}

/// SurfaceLight, Range 10, Brightness 0.4, Angle 160. Points: right under the light, 3.2 studs to its left, 6.4 studs to
/// its left, 7.8 studs to its left, 4.6 studs before it.
#[test]
fn recorded_mixed_surface_light_range_10_brightness_point_4_angle_160() {
	assert_recorded_at(&MIXED_LIGHTS, &[([36.0, 0.0, 0.0], [103.0, 102.625, 104.3125]), ([32.8, 0.0, 0.0], [85.9375, 85.1875, 87.5]), ([29.6, 0.0, 0.0], [28.125, 27.625, 28.625]), ([28.2, 0.0, 0.0], [14.4375, 14.1875, 14.6875]), ([36.0, 0.0, 4.6], [77.0, 76.9375, 78.375])]);
}

/// PointLight, Range 11, Brightness 0.6. Points: right under the light, 3.7 studs to its left, 7.4 studs to its left, 9
/// studs to its left, 5.3 studs before it.
#[test]
fn recorded_mixed_point_light_range_11_brightness_point_6() {
	assert_recorded_at(&MIXED_LIGHTS, &[([-36.0, 0.0, 24.0], [134.8125, 134.6875, 136.5]), ([-39.7, 0.0, 24.0], [96.8125, 96.0, 98.5]), ([-43.4, 0.0, 24.0], [65.0625, 64.625, 66.375]), ([-45.0, 0.0, 24.0], [28.4375, 28.125, 28.875]), ([-36.0, 0.0, 29.3], [83.625, 82.9375, 84.9375])]);
}

/// PointLight, Range 26, Brightness 3. Points: right under the light, 8.7 studs to its left, 17.3 studs to its left, 21
/// studs to its left, 12.4 studs before it.
#[test]
fn recorded_mixed_point_light_range_26_brightness_3() {
	assert_recorded_at(&MIXED_LIGHTS, &[([-12.0, 0.0, 24.0], [211.0625, 234.3125, 190.3125]), ([-20.7, 0.0, 24.0], [182.625, 215.0, 157.6875]), ([-29.3, 0.0, 24.0], [167.1875, 196.0, 149.5625]), ([-33.0, 0.0, 24.0], [140.875, 157.625, 133.8125]), ([-12.0, 0.0, 36.4], [173.75, 208.4375, 148.1875])]);
}

/// PointLight, Range 19, Brightness 6, Shadows. Points: right under the light, 6.4 studs to its left, 12.8 studs to its
/// left, 15.6 studs to its left, 9.2 studs before it, middle of the board behind it, the board behind it, near its foot.
#[test]
fn recorded_mixed_point_light_range_19_brightness_6_shadows() {
	assert_recorded_at(&MIXED_LIGHTS, &[([12.0, 0.0, 24.0], [255.0, 255.0, 255.0]), ([5.6, 0.0, 24.0], [245.25, 247.0, 244.75]), ([-0.8, 0.0, 24.0], [234.3125, 240.0, 231.625]), ([-3.6, 0.0, 24.0], [214.375, 230.4375, 204.375]), ([12.0, 0.0, 33.2], [235.8125, 235.5, 236.5625]), ([12.0, 2.5, 17.25], [253.0, 253.0, 253.0625]), ([10.5, 0.8, 17.25], [250.3125, 250.25, 250.5])]);
}

/// PointLight, Range 6, Brightness 1.4. Points: right under the light, 2 studs to its left, 4 studs to its left, 4.8 studs
/// to its left, 2.8 studs before it.
#[test]
fn recorded_mixed_point_light_range_6_brightness_1_4() {
	assert_recorded_at(&MIXED_LIGHTS, &[([36.0, 0.0, 24.0], [196.9375, 46.4375, 21.4375]), ([34.0, 0.0, 24.0], [170.1875, 33.1875, 15.25]), ([32.0, 0.0, 24.0], [131.1875, 20.9375, 9.6875]), ([31.2, 0.0, 24.0], [68.5625, 9.4375, 4.4375]), ([36.0, 0.0, 26.8], [164.5625, 31.0625, 14.125])]);
}
