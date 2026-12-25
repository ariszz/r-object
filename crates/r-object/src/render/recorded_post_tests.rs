//! Post effects against recordings of Studio 0.751.0.7511587 and 0.751.630.7511057 at graphics quality level 21, one scene a case:
//! through its public API (studio-harness), or by maintainers with our own automation tool (studio-automation). No light from the sky's
//! images reaches a surface that is read. The points were fixed from the scenes' geometry before any of them was recorded;
//! recorded_light_tests.rs says how a level is read.

use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Color3, Enum};

use super::recorded_light_tests::{Block, Case};

/// Eye, target and vertical field of view
const LAYOUT_1_CAMERA: ([f32; 3], [f32; 3], f32) = ([0.0, 0.0, 30.0], [0.0, 0.0, 0.0], 50.0);
/// Points, in reading order: tiles 1 to 5 of the upper row, tiles 1 to 5 of the lower row, the wall between the rows.
const LAYOUT_1: [Block; 11] = [
	([400.0, 400.0, 1.0], [0.0, 0.0, -1.0], [20, 20, 20], 272),
	([4.0, 4.0, 1.0], [-10.0, 2.5, 0.0], [40, 40, 40], 272),
	([4.0, 4.0, 1.0], [-5.0, 2.5, 0.0], [80, 80, 80], 272),
	([4.0, 4.0, 1.0], [0.0, 2.5, 0.0], [120, 120, 120], 272),
	([4.0, 4.0, 1.0], [5.0, 2.5, 0.0], [160, 160, 160], 272),
	([4.0, 4.0, 1.0], [10.0, 2.5, 0.0], [255, 255, 255], 272),
	([4.0, 4.0, 1.0], [-10.0, -2.5, 0.0], [200, 40, 40], 272),
	([4.0, 4.0, 1.0], [-5.0, -2.5, 0.0], [40, 200, 40], 272),
	([4.0, 4.0, 1.0], [0.0, -2.5, 0.0], [40, 40, 200], 272),
	([4.0, 4.0, 1.0], [5.0, -2.5, 0.0], [230, 140, 40], 272),
	([4.0, 4.0, 1.0], [10.0, -2.5, 0.0], [40, 200, 220], 272),
];
/// Eye, target and vertical field of view
const LAYOUT_2_CAMERA: ([f32; 3], [f32; 3], f32) = ([0.0, 0.0, 30.0], [0.0, 0.0, 0.0], 50.0);
/// Points, in reading order: the white square 0.2, 0.5 and 4 studs inside its left edge; the wall 0.2, 0.5 and 1 studs left
/// of where the white square hides it; the middle of the thin bar; the middle of the red square.
const LAYOUT_2: [Block; 4] = [
	([400.0, 400.0, 1.0], [0.0, 0.0, -1.0], [20, 20, 20], 272),
	([8.0, 8.0, 1.0], [-6.0, 0.0, 0.0], [255, 255, 255], 272),
	([0.5, 8.0, 1.0], [4.0, 0.0, 0.0], [255, 255, 255], 272),
	([4.0, 4.0, 1.0], [9.0, 0.0, 0.0], [200, 40, 40], 272),
];
/// Eye, target and vertical field of view
const LAYOUT_3_CAMERA: ([f32; 3], [f32; 3], f32) = ([0.0, 0.0, 30.0], [0.0, 0.0, 0.0], 50.0);
/// Points, in reading order: the wall 0.3, 0.6, 1, 1.5 and 2.5 studs left of where the white bar hides it, 0.4 and 0.9 studs
/// above the white cube, and 0.4 and 0.9 studs below the orange cube.
const LAYOUT_3: [Block; 4] = [
	([400.0, 400.0, 1.0], [0.0, 0.0, -1.0], [255, 255, 255], 272),
	([4.0, 10.0, 1.0], [-6.0, 0.0, 0.0], [255, 255, 255], 288),
	([1.0, 1.0, 1.0], [4.0, 2.0, 0.0], [255, 255, 255], 288),
	([1.0, 1.0, 1.0], [9.0, -2.0, 0.0], [255, 120, 40], 288),
];
/// Eye, target and vertical field of view
const LAYOUT_4_CAMERA: ([f32; 3], [f32; 3], f32) = ([0.0, 0.0, 0.0], [0.0, 0.0, -10.0], 50.0);
/// Points, in reading order: the boards 8, 16, 28, 40, 60 and 110 studs away, each at 2 % and 0.6 % of its depth into the
/// white side, then 0.6 % and 2 % into the dark side.
const LAYOUT_4: [Block; 13] = [
	([2000.0, 2000.0, 1.0], [0.0, 0.0, -300.0], [20, 20, 20], 272),
	([0.48, 3.2, 0.5], [-3.04, 0.0, -8.25], [255, 255, 255], 272),
	([0.48, 3.2, 0.5], [-2.56, 0.0, -8.25], [60, 60, 60], 272),
	([0.96, 6.4, 0.5], [-3.84, 0.0, -16.25], [255, 255, 255], 272),
	([0.96, 6.4, 0.5], [-2.88, 0.0, -16.25], [60, 60, 60], 272),
	([1.68, 11.2, 0.5], [-2.8, 0.0, -28.25], [255, 255, 255], 272),
	([1.68, 11.2, 0.5], [-1.12, 0.0, -28.25], [60, 60, 60], 272),
	([2.4, 16.0, 0.5], [1.6, 0.0, -40.25], [255, 255, 255], 272),
	([2.4, 16.0, 0.5], [4.0, 0.0, -40.25], [60, 60, 60], 272),
	([3.6, 24.0, 0.5], [10.8, 0.0, -60.25], [255, 255, 255], 272),
	([3.6, 24.0, 0.5], [14.4, 0.0, -60.25], [60, 60, 60], 272),
	([6.6, 44.0, 0.5], [35.2, 0.0, -110.25], [255, 255, 255], 272),
	([6.6, 44.0, 0.5], [41.8, 0.0, -110.25], [60, 60, 60], 272),
];
/// Eye, target and vertical field of view
const LAYOUT_5_CAMERA: ([f32; 3], [f32; 3], f32) = ([0.0, 50.0, 0.0], [6.48, 56.48, -3.99], 70.0);
const LAYOUT_5: [Block; 4] = [
	([1000.0, 0.2, 2000.0], [-491.5, 60.1, 0.0], [163, 162, 165], 272),
	([1000.0, 0.2, 2000.0], [511.5, 60.1, 0.0], [163, 162, 165], 272),
	([3.0, 0.2, 1000.0], [10.0, 60.1, -507.66], [163, 162, 165], 272),
	([3.0, 0.2, 1000.0], [10.0, 60.1, 495.34], [163, 162, 165], 272),
];

/// Decides "ColorCorrectionEffect.Brightness 0.3". ColorCorrectionEffect: Brightness, Contrast and Saturation adjust the
/// picture; TintColor multiplies it.
/// Recording: 3d-light/audit-colorcorrectioneffect-colorcorrectioneffect-brightness-0-3/2026-12-17-232604-83d8aa (repeat
/// 1).
#[test]
fn recorded_colorcorrectioneffect_brightness_0_3() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_1_CAMERA, parts: &LAYOUT_1, lighting, children: vec![InstanceBuilder::new("ColorCorrectionEffect").with_property("Brightness", 0.3f32).with_property("Contrast", 0.0f32).with_property("Saturation", 0.0f32).with_property("TintColor", Color3::new(1.0, 1.0, 1.0))] }.shows(&[
		([-10.0, 2.5, 0.5], [97.0, 97.0, 97.0]),
		([-5.0, 2.5, 0.5], [145.0, 145.0, 145.0]),
		([0.0, 2.5, 0.5], [198.5625, 198.5625, 198.5625]),
		([5.0, 2.5, 0.5], [242.75, 242.75, 242.75]),
		([10.0, 2.5, 0.5], [255.0, 255.0, 255.0]),
		([-10.0, -2.5, 0.5], [255.0, 97.0, 97.0]),
		([-5.0, -2.5, 0.5], [97.0, 255.0, 97.0]),
		([0.0, -2.5, 0.5], [97.0, 97.0, 255.0]),
		([5.0, -2.5, 0.5], [255.0, 222.125, 97.0]),
		([10.0, -2.5, 0.5], [97.0, 255.0, 255.0]),
		([0.0, 5.5, -0.5], [82.0, 82.0, 82.0]),
	]);
}

/// Decides "ColorCorrectionEffect.Brightness -0.3". ColorCorrectionEffect: Brightness, Contrast and Saturation adjust the
/// picture; TintColor multiplies it.
/// Recording: 3d-light/audit-colorcorrectioneffect-colorcorrectioneffect-brightness-minus0-3/2026-12-17-232645-8a37c6
/// (repeat 1).
#[test]
fn recorded_colorcorrectioneffect_brightness_minus_0_3() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_1_CAMERA, parts: &LAYOUT_1, lighting, children: vec![InstanceBuilder::new("ColorCorrectionEffect").with_property("Brightness", -0.3f32).with_property("Contrast", 0.0f32).with_property("Saturation", 0.0f32).with_property("TintColor", Color3::new(1.0, 1.0, 1.0))] }.shows(&[
		([-10.0, 2.5, 0.5], [0.0, 0.0, 0.0]),
		([-5.0, 2.5, 0.5], [0.0, 0.0, 0.0]),
		([0.0, 2.5, 0.5], [45.5625, 45.5625, 45.5625]),
		([5.0, 2.5, 0.5], [89.75, 89.75, 89.75]),
		([10.0, 2.5, 0.5], [148.0, 148.0, 148.0]),
		([-10.0, -2.5, 0.5], [121.0, 0.0, 0.0]),
		([-5.0, -2.5, 0.5], [0.0, 121.0, 0.0]),
		([0.0, -2.5, 0.5], [0.0, 0.0, 121.0]),
		([5.0, -2.5, 0.5], [137.75, 69.125, 0.0]),
		([10.0, -2.5, 0.5], [0.0, 121.0, 133.0]),
		([0.0, 5.5, -0.5], [0.0, 0.0, 0.0]),
	]);
}

/// Decides "ColorCorrectionEffect.Contrast 1". ColorCorrectionEffect: Brightness, Contrast and Saturation adjust the
/// picture; TintColor multiplies it.
/// Recording: 3d-light/audit-colorcorrectioneffect-colorcorrectioneffect-contrast-1/2026-12-17-232736-db9ba8 (repeat 1).
#[test]
fn recorded_colorcorrectioneffect_contrast_1() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_1_CAMERA, parts: &LAYOUT_1, lighting, children: vec![InstanceBuilder::new("ColorCorrectionEffect").with_property("Brightness", 0.0f32).with_property("Contrast", 1.0f32).with_property("Saturation", 0.0f32).with_property("TintColor", Color3::new(1.0, 1.0, 1.0))] }.shows(&[
		([-10.0, 2.5, 0.5], [0.0, 0.0, 0.0]),
		([-5.0, 2.5, 0.5], [9.375, 9.375, 9.375]),
		([0.0, 2.5, 0.5], [116.5625, 116.5625, 116.5625]),
		([5.0, 2.5, 0.5], [204.75, 204.75, 204.75]),
		([10.0, 2.5, 0.5], [255.0, 255.0, 255.0]),
		([-10.0, -2.5, 0.5], [255.0, 0.0, 0.0]),
		([-5.0, -2.5, 0.5], [0.0, 255.0, 0.0]),
		([0.0, -2.5, 0.5], [0.0, 0.0, 255.0]),
		([5.0, -2.5, 0.5], [255.0, 164.125, 0.0]),
		([10.0, -2.5, 0.5], [0.0, 255.0, 255.0]),
		([0.0, 5.5, -0.5], [0.0, 0.0, 0.0]),
	]);
}

/// Decides "ColorCorrectionEffect.Contrast -1". ColorCorrectionEffect: Brightness, Contrast and Saturation adjust the
/// picture; TintColor multiplies it.
/// Recording: 3d-light/audit-colorcorrectioneffect-colorcorrectioneffect-contrast-minus1/2026-12-17-232828-c21e9d (repeat
/// 1).
#[test]
fn recorded_colorcorrectioneffect_contrast_minus_1() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_1_CAMERA, parts: &LAYOUT_1, lighting, children: vec![InstanceBuilder::new("ColorCorrectionEffect").with_property("Brightness", 0.0f32).with_property("Contrast", -1.0f32).with_property("Saturation", 0.0f32).with_property("TintColor", Color3::new(1.0, 1.0, 1.0))] }.shows(&[
		([-10.0, 2.5, 0.5], [127.0, 127.0, 127.0]),
		([-5.0, 2.5, 0.5], [127.0, 127.0, 127.0]),
		([0.0, 2.5, 0.5], [127.0, 127.0, 127.0]),
		([5.0, 2.5, 0.5], [127.0, 127.0, 127.0]),
		([10.0, 2.5, 0.5], [127.0, 127.0, 127.0]),
		([-10.0, -2.5, 0.5], [127.0, 127.0, 127.0]),
		([-5.0, -2.5, 0.5], [127.0, 127.0, 127.0]),
		([0.0, -2.5, 0.5], [127.0, 127.0, 127.0]),
		([5.0, -2.5, 0.5], [127.0, 127.0, 127.0]),
		([10.0, -2.5, 0.5], [127.0, 127.0, 127.0]),
		([0.0, 5.5, -0.5], [127.0, 127.0, 127.0]),
	]);
}

/// Decides "ColorCorrectionEffect.Saturation 1". ColorCorrectionEffect: Brightness, Contrast and Saturation adjust the
/// picture; TintColor multiplies it.
/// Recording: 3d-light/audit-colorcorrectioneffect-colorcorrectioneffect-saturation-1/2026-12-17-232920-9488b4 (repeat 1).
#[test]
fn recorded_colorcorrectioneffect_saturation_1() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_1_CAMERA, parts: &LAYOUT_1, lighting, children: vec![InstanceBuilder::new("ColorCorrectionEffect").with_property("Brightness", 0.0f32).with_property("Contrast", 0.0f32).with_property("Saturation", 1.0f32).with_property("TintColor", Color3::new(1.0, 1.0, 1.0))] }.shows(&[
		([-10.0, 2.5, 0.5], [20.5, 20.5, 20.5]),
		([-5.0, 2.5, 0.5], [68.375, 68.375, 68.375]),
		([0.0, 2.5, 0.5], [122.0, 122.0, 122.0]),
		([5.0, 2.5, 0.5], [166.0, 166.0, 166.0]),
		([10.0, 2.5, 0.5], [224.0, 224.0, 224.0]),
		([-10.0, -2.5, 0.5], [255.0, 0.0, 0.0]),
		([-5.0, -2.5, 0.5], [0.0, 255.0, 0.0]),
		([0.0, -2.5, 0.5], [0.6875, 0.6875, 255.0]),
		([5.0, -2.5, 0.5], [255.0, 136.125, 0.0]),
		([10.0, -2.5, 0.5], [0.0, 255.0, 255.0]),
		([0.0, 5.5, -0.5], [5.375, 5.375, 5.375]),
	]);
}

/// Decides "ColorCorrectionEffect.Saturation -1". ColorCorrectionEffect: Brightness, Contrast and Saturation adjust the
/// picture; TintColor multiplies it.
/// Recording: 3d-light/audit-colorcorrectioneffect-colorcorrectioneffect-saturation-minus1/2026-12-17-233005-fbdffc (repeat
/// 1).
#[test]
fn recorded_colorcorrectioneffect_saturation_minus_1() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_1_CAMERA, parts: &LAYOUT_1, lighting, children: vec![InstanceBuilder::new("ColorCorrectionEffect").with_property("Brightness", 0.0f32).with_property("Contrast", 0.0f32).with_property("Saturation", -1.0f32).with_property("TintColor", Color3::new(1.0, 1.0, 1.0))] }.shows(&[
		([-10.0, 2.5, 0.5], [20.5, 20.5, 20.5]),
		([-5.0, 2.5, 0.5], [68.375, 68.375, 68.375]),
		([0.0, 2.5, 0.5], [122.0, 122.0, 122.0]),
		([5.0, 2.5, 0.5], [166.0, 166.0, 166.0]),
		([10.0, 2.5, 0.5], [224.0, 224.0, 224.0]),
		([-10.0, -2.5, 0.5], [80.4375, 80.4375, 80.4375]),
		([-5.0, -2.5, 0.5], [118.0, 118.0, 118.0]),
		([0.0, -2.5, 0.5], [40.0, 40.0, 40.0]),
		([5.0, -2.5, 0.5], [155.125, 155.125, 155.125]),
		([10.0, -2.5, 0.5], [138.8125, 138.8125, 138.8125]),
		([0.0, 5.5, -0.5], [5.375, 5.375, 5.375]),
	]);
}

/// Decides "ColorCorrectionEffect.TintColor red". ColorCorrectionEffect: Brightness, Contrast and Saturation adjust the
/// picture; TintColor multiplies it.
/// Recording: 3d-light/audit-colorcorrectioneffect-colorcorrectioneffect-tintcolor-red/2026-12-17-233055-1e7ca1 (repeat 1).
#[test]
fn recorded_colorcorrectioneffect_tintcolor_red() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_1_CAMERA, parts: &LAYOUT_1, lighting, children: vec![InstanceBuilder::new("ColorCorrectionEffect").with_property("Brightness", 0.0f32).with_property("Contrast", 0.0f32).with_property("Saturation", 0.0f32).with_property("TintColor", Color3::new(1.0, 0.0, 0.0))] }.shows(&[
		([-10.0, 2.5, 0.5], [20.5, 0.0, 0.0]),
		([-5.0, 2.5, 0.5], [68.375, 0.0, 0.0]),
		([0.0, 2.5, 0.5], [122.0, 0.0, 0.0]),
		([5.0, 2.5, 0.5], [166.0, 0.0, 0.0]),
		([10.0, 2.5, 0.5], [224.0, 0.0, 0.0]),
		([-10.0, -2.5, 0.5], [197.75, 0.0, 0.0]),
		([-5.0, -2.5, 0.5], [20.4375, 0.0, 0.0]),
		([0.0, -2.5, 0.5], [20.4375, 0.0, 0.0]),
		([5.0, -2.5, 0.5], [214.0, 0.0, 0.0]),
		([10.0, -2.5, 0.5], [20.5, 0.0, 0.0]),
		([0.0, 5.5, -0.5], [5.375, 0.0, 0.0]),
	]);
}

/// Decides "ColorGradingEffect.TonemapperPreset Default". ColorGradingEffect.TonemapperPreset: the tone mapping curve.
/// Recording: 3d-light/audit-colorgradingeffect-colorgradingeffect-tonemapperpreset-default/2026-12-17-233150-cb9ff8
/// (repeat 1).
#[test]
fn recorded_colorgradingeffect_tonemapperpreset_default() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into()), ("ExposureCompensation", 0.9f32.into())];
	Case { camera: LAYOUT_1_CAMERA, parts: &LAYOUT_1, lighting, children: vec![InstanceBuilder::new("ColorGradingEffect").with_property("TonemapperPreset", Enum::from_u32(0))] }.shows(&[
		([-10.0, 2.5, 0.5], [36.0, 36.0, 36.0]),
		([-5.0, 2.5, 0.5], [108.0, 108.0, 108.0]),
		([0.0, 2.5, 0.5], [170.0, 170.0, 170.0]),
		([5.0, 2.5, 0.5], [208.625, 208.625, 208.625]),
		([10.0, 2.5, 0.5], [244.0, 244.0, 244.0]),
		([-10.0, -2.5, 0.5], [230.0, 36.0, 36.0]),
		([-5.0, -2.5, 0.5], [36.0, 230.0, 36.0]),
		([0.0, -2.5, 0.5], [36.0, 36.0, 230.0]),
		([5.0, -2.5, 0.5], [239.0, 192.0, 36.0]),
		([10.0, -2.5, 0.5], [36.0, 230.0, 236.8125]),
		([0.0, 5.5, -0.5], [10.0, 10.0, 10.0]),
	]);
}

/// Decides "ColorGradingEffect.TonemapperPreset Retro". ColorGradingEffect.TonemapperPreset: the tone mapping curve.
/// Recording: 3d-light/audit-colorgradingeffect-colorgradingeffect-tonemapperpreset-retro/2026-12-17-233227-f3f736 (repeat
/// 1).
#[test]
fn recorded_colorgradingeffect_tonemapperpreset_retro() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into()), ("ExposureCompensation", 0.9f32.into())];
	Case { camera: LAYOUT_1_CAMERA, parts: &LAYOUT_1, lighting, children: vec![InstanceBuilder::new("ColorGradingEffect").with_property("TonemapperPreset", Enum::from_u32(1))] }.shows(&[
		([-10.0, 2.5, 0.5], [57.0, 57.0, 57.0]),
		([-5.0, 2.5, 0.5], [109.0, 109.0, 109.0]),
		([0.0, 2.5, 0.5], [166.6875, 166.6875, 166.6875]),
		([5.0, 2.5, 0.5], [224.0, 224.0, 224.0]),
		([10.0, 2.5, 0.5], [255.0, 255.0, 255.0]),
		([-10.0, -2.5, 0.5], [255.0, 57.0, 57.0]),
		([-5.0, -2.5, 0.5], [57.0, 255.0, 57.0]),
		([0.0, -2.5, 0.5], [57.0, 57.0, 255.0]),
		([5.0, -2.5, 0.5], [255.0, 195.125, 57.0]),
		([10.0, -2.5, 0.5], [57.0, 255.0, 255.0]),
		([0.0, 5.5, -0.5], [26.0, 26.0, 26.0]),
	]);
}

/// Decides "BlurEffect.Size 2". BlurEffect.Size: the size of the blur.
/// Recording: 3d-light/audit-blureffect-blureffect-size-2/2026-12-17-232506-d7d717 (repeat 1).
#[test]
fn recorded_blureffect_size_2() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_2_CAMERA, parts: &LAYOUT_2, lighting, children: vec![InstanceBuilder::new("BlurEffect").with_property("Size", 2.0f32)] }.shows(&[
		([-9.8, 0.0, 0.5], [223.75, 223.75, 223.75]),
		([-9.5, 0.0, 0.5], [224.0, 224.0, 224.0]),
		([-6.0, 0.0, 0.5], [224.0, 224.0, 224.0]),
		([-10.54, 0.0, -0.5], [6.5, 6.5, 6.5]),
		([-10.84, 0.0, -0.5], [5.375, 5.375, 5.375]),
		([-11.34, 0.0, -0.5], [5.375, 5.375, 5.375]),
		([4.0, 0.0, 0.5], [224.0, 224.0, 224.0]),
		([9.0, 0.0, 0.5], [197.875, 20.0, 20.0]),
	]);
}

/// Decides "BlurEffect.Size 12". BlurEffect.Size: the size of the blur.
/// Recording: 3d-light/audit-blureffect-blureffect-size-12/2026-12-17-232417-76ab7c (repeat 1).
#[test]
fn recorded_blureffect_size_12() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_2_CAMERA, parts: &LAYOUT_2, lighting, children: vec![InstanceBuilder::new("BlurEffect").with_property("Size", 12.0f32)] }.shows(&[
		([-9.8, 0.0, 0.5], [214.5, 214.5, 214.5]),
		([-9.5, 0.0, 0.5], [224.0, 224.0, 224.0]),
		([-6.0, 0.0, 0.5], [224.0, 224.0, 224.0]),
		([-10.54, 0.0, -0.5], [26.75, 26.75, 26.75]),
		([-10.84, 0.0, -0.5], [5.0, 5.0, 5.0]),
		([-11.34, 0.0, -0.5], [5.0, 5.0, 5.0]),
		([4.0, 0.0, 0.5], [217.75, 217.75, 217.75]),
		([9.0, 0.0, 0.5], [198.0, 20.0, 20.0]),
	]);
}

/// Decides "BlurEffect.Size 56". BlurEffect.Size: the size of the blur.
/// Recording: 3d-light/audit-blureffect-blureffect-size-56/2026-12-17-232535-481223 (repeat 1).
#[test]
fn recorded_blureffect_size_56() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_2_CAMERA, parts: &LAYOUT_2, lighting, children: vec![InstanceBuilder::new("BlurEffect").with_property("Size", 56.0f32)] }.shows(&[
		([-9.8, 0.0, 0.5], [174.0, 174.0, 174.0]),
		([-9.5, 0.0, 0.5], [204.25, 204.25, 204.25]),
		([-6.0, 0.0, 0.5], [224.0, 224.0, 224.0]),
		([-10.54, 0.0, -0.5], [106.0, 106.0, 106.0]),
		([-10.84, 0.0, -0.5], [51.5, 51.5, 51.5]),
		([-11.34, 0.0, -0.5], [6.25, 6.25, 6.25]),
		([4.0, 0.0, 0.5], [115.5, 115.5, 115.5]),
		([9.0, 0.0, 0.5], [198.0, 20.0, 20.0]),
	]);
}

/// Decides "BloomEffect.Intensity 0.4". BloomEffect: Intensity is the glow's strength, Size its spread, Threshold the
/// brightness above which things glow.
/// Recording: 3d-light/audit-bloomeffect-bloomeffect-intensity-0-4/2026-12-17-231901-834dfa (repeat 1).
#[test]
fn recorded_bloomeffect_intensity_0_4() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(0.0, 0.0, 0.0).into()), ("OutdoorAmbient", Color3::new(0.0, 0.0, 0.0).into()), ("ClockTime", 0.0f32.into())];
	Case { camera: LAYOUT_3_CAMERA, parts: &LAYOUT_3, lighting, children: vec![InstanceBuilder::new("BloomEffect").with_property("Intensity", 0.4f32).with_property("Size", 24.0f32).with_property("Threshold", 1.0f32)] }.shows(&[
		([-8.57, 0.0, -0.5], [162.0, 162.0, 160.25]),
		([-8.87, 0.0, -0.5], [77.0, 77.0, 75.25]),
		([-9.27, 0.0, -0.5], [23.5, 23.5, 22.75]),
		([-9.77, 0.0, -0.5], [4.25, 4.25, 4.25]),
		([-10.77, 0.0, -0.5], [0.0, 0.0, 0.0]),
		([4.0, 2.9, -0.5], [137.0, 137.0, 134.4375]),
		([4.0, 3.4, -0.5], [25.0625, 25.0625, 24.0]),
		([9.0, -2.9, -0.5], [138.6875, 35.25, 1.0]),
		([9.0, -3.4, -0.5], [26.4375, 4.75, 0.0]),
	]);
}

/// Decides "BloomEffect.Intensity 3". BloomEffect: Intensity is the glow's strength, Size its spread, Threshold the
/// brightness above which things glow.
/// Recording: 3d-light/audit-bloomeffect-bloomeffect-intensity-3/2026-12-17-231946-467147 (repeat 1).
#[ignore = "known failing: 1 of 9 points differ: [-9.27, 0, -0.5]: [120.8, 120.8, 118.0], Studio [119.8, 119.8, 115.2] (blue 2.8 off where 2 is allowed)"]
#[test]
fn recorded_bloomeffect_intensity_3() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(0.0, 0.0, 0.0).into()), ("OutdoorAmbient", Color3::new(0.0, 0.0, 0.0).into()), ("ClockTime", 0.0f32.into())];
	Case { camera: LAYOUT_3_CAMERA, parts: &LAYOUT_3, lighting, children: vec![InstanceBuilder::new("BloomEffect").with_property("Intensity", 3.0f32).with_property("Size", 24.0f32).with_property("Threshold", 1.0f32)] }.shows(&[
		([-8.57, 0.0, -0.5], [250.5, 250.5, 249.5]),
		([-8.87, 0.0, -0.5], [216.25, 216.25, 214.0]),
		([-9.27, 0.0, -0.5], [119.75, 119.75, 115.25]),
		([-9.77, 0.0, -0.5], [28.0, 28.0, 27.0]),
		([-10.77, 0.0, -0.5], [0.0, 0.0, 0.0]),
		([4.0, 2.9, -0.5], [245.625, 245.625, 244.6875]),
		([4.0, 3.4, -0.5], [124.375, 124.375, 120.1875]),
		([9.0, -2.9, -0.5], [246.0, 154.5625, 3.75]),
		([9.0, -3.4, -0.5], [129.5, 31.875, 1.0]),
	]);
}

/// Decides "BloomEffect.Size 8". BloomEffect: Intensity is the glow's strength, Size its spread, Threshold the brightness
/// above which things glow.
/// Recording: 3d-light/audit-bloomeffect-bloomeffect-size-8/2026-12-17-232125-d9cf51 (repeat 1).
#[test]
fn recorded_bloomeffect_size_8() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(0.0, 0.0, 0.0).into()), ("OutdoorAmbient", Color3::new(0.0, 0.0, 0.0).into()), ("ClockTime", 0.0f32.into())];
	Case { camera: LAYOUT_3_CAMERA, parts: &LAYOUT_3, lighting, children: vec![InstanceBuilder::new("BloomEffect").with_property("Intensity", 1.0f32).with_property("Size", 8.0f32).with_property("Threshold", 1.0f32)] }.shows(&[
		([-8.57, 0.0, -0.5], [48.5, 48.5, 46.75]),
		([-8.87, 0.0, -0.5], [0.0, 0.0, 0.0]),
		([-9.27, 0.0, -0.5], [0.0, 0.0, 0.0]),
		([-9.77, 0.0, -0.5], [0.0, 0.0, 0.0]),
		([-10.77, 0.0, -0.5], [0.0, 0.0, 0.0]),
		([4.0, 2.9, -0.5], [39.75, 39.75, 38.0]),
		([4.0, 3.4, -0.5], [0.0, 0.0, 0.0]),
		([9.0, -2.9, -0.5], [38.875, 7.3125, 0.0]),
		([9.0, -3.4, -0.5], [0.0, 0.0, 0.0]),
	]);
}

/// Decides "BloomEffect.Size 56". BloomEffect: Intensity is the glow's strength, Size its spread, Threshold the brightness
/// above which things glow.
/// Recording: 3d-light/audit-bloomeffect-bloomeffect-size-56/2026-12-17-232039-b67b1a (repeat 1).
#[test]
fn recorded_bloomeffect_size_56() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(0.0, 0.0, 0.0).into()), ("OutdoorAmbient", Color3::new(0.0, 0.0, 0.0).into()), ("ClockTime", 0.0f32.into())];
	Case { camera: LAYOUT_3_CAMERA, parts: &LAYOUT_3, lighting, children: vec![InstanceBuilder::new("BloomEffect").with_property("Intensity", 1.0f32).with_property("Size", 56.0f32).with_property("Threshold", 1.0f32)] }.shows(&[
		([-8.57, 0.0, -0.5], [239.0, 239.0, 237.75]),
		([-8.87, 0.0, -0.5], [198.5, 198.5, 195.25]),
		([-9.27, 0.0, -0.5], [112.0, 112.0, 109.25]),
		([-9.77, 0.0, -0.5], [26.0, 26.0, 25.25]),
		([-10.77, 0.0, -0.5], [0.0, 0.0, 0.0]),
		([4.0, 2.9, -0.5], [223.4375, 223.4375, 221.375]),
		([4.0, 3.4, -0.5], [110.5, 110.5, 107.3125]),
		([9.0, -2.9, -0.5], [225.1875, 102.4375, 2.0]),
		([9.0, -3.4, -0.5], [115.6875, 26.875, 0.625]),
	]);
}

/// Decides "BloomEffect.Threshold 0.5". BloomEffect: Intensity is the glow's strength, Size its spread, Threshold the
/// brightness above which things glow.
/// Recording: 3d-light/audit-bloomeffect-bloomeffect-threshold-0-5/2026-12-17-232215-113bbf (repeat 1).
#[test]
fn recorded_bloomeffect_threshold_0_5() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(0.0, 0.0, 0.0).into()), ("OutdoorAmbient", Color3::new(0.0, 0.0, 0.0).into()), ("ClockTime", 0.0f32.into())];
	Case { camera: LAYOUT_3_CAMERA, parts: &LAYOUT_3, lighting, children: vec![InstanceBuilder::new("BloomEffect").with_property("Intensity", 1.0f32).with_property("Size", 24.0f32).with_property("Threshold", 0.5f32)] }.shows(&[
		([-8.57, 0.0, -0.5], [228.5, 228.5, 226.5]),
		([-8.87, 0.0, -0.5], [154.5, 154.5, 152.25]),
		([-9.27, 0.0, -0.5], [61.0, 61.0, 58.5]),
		([-9.77, 0.0, -0.5], [11.75, 11.75, 11.5]),
		([-10.77, 0.0, -0.5], [0.0, 0.0, 0.0]),
		([4.0, 2.9, -0.5], [213.1875, 213.1875, 210.6875]),
		([4.0, 3.4, -0.5], [64.5625, 64.5625, 62.375]),
		([9.0, -2.9, -0.5], [214.375, 86.25, 1.75]),
		([9.0, -3.4, -0.5], [68.25, 13.4375, 0.0]),
	]);
}

/// Decides "BloomEffect.Threshold 2". BloomEffect: Intensity is the glow's strength, Size its spread, Threshold the
/// brightness above which things glow.
/// Recording: 3d-light/audit-bloomeffect-bloomeffect-threshold-2/2026-12-17-232308-7d56c0 (repeat 1).
#[ignore = "known failing: 1 of 9 points differ: [-8.87, 0, -0.5]: [109.0, 109.0, 107.2], Studio [108.5, 108.5, 105.0] (blue 2.2 off where 2 is allowed)"]
#[test]
fn recorded_bloomeffect_threshold_2() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(0.0, 0.0, 0.0).into()), ("OutdoorAmbient", Color3::new(0.0, 0.0, 0.0).into()), ("ClockTime", 0.0f32.into())];
	Case { camera: LAYOUT_3_CAMERA, parts: &LAYOUT_3, lighting, children: vec![InstanceBuilder::new("BloomEffect").with_property("Intensity", 1.0f32).with_property("Size", 24.0f32).with_property("Threshold", 2.0f32)] }.shows(&[
		([-8.57, 0.0, -0.5], [196.0, 196.0, 193.0]),
		([-8.87, 0.0, -0.5], [108.5, 108.5, 105.0]),
		([-9.27, 0.0, -0.5], [36.5, 36.5, 35.0]),
		([-9.77, 0.0, -0.5], [6.5, 6.5, 6.5]),
		([-10.77, 0.0, -0.5], [0.0, 0.0, 0.0]),
		([4.0, 2.9, -0.5], [172.375, 172.375, 169.8125]),
		([4.0, 3.4, -0.5], [38.1875, 38.1875, 37.0]),
		([9.0, -2.9, -0.5], [174.5, 53.0625, 1.0]),
		([9.0, -3.4, -0.5], [40.4375, 7.5, 0.0]),
	]);
}

/// Decides "BloomEffect.Enabled false". BloomEffect: Intensity is the glow's strength, Size its spread, Threshold the
/// brightness above which things glow.
/// Recording: 3d-light/audit-bloomeffect-bloomeffect-enabled-false/2026-12-17-231810-0075e9 (repeat 1).
#[ignore = "known failing: 1 of 9 points differ: [-8.87, 0, -0.5]: [109.0, 109.0, 107.2], Studio [108.5, 108.5, 105.0] (blue 2.2 off where 2 is allowed)"]
#[test]
fn recorded_bloomeffect_enabled_false() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(0.0, 0.0, 0.0).into()), ("OutdoorAmbient", Color3::new(0.0, 0.0, 0.0).into()), ("ClockTime", 0.0f32.into())];
	Case { camera: LAYOUT_3_CAMERA, parts: &LAYOUT_3, lighting, children: vec![InstanceBuilder::new("BloomEffect").with_property("Intensity", 1.0f32).with_property("Size", 24.0f32).with_property("Threshold", 1.0f32).with_property("Enabled", false)] }.shows(&[
		([-8.57, 0.0, -0.5], [196.0, 196.0, 193.0]),
		([-8.87, 0.0, -0.5], [108.5, 108.5, 105.0]),
		([-9.27, 0.0, -0.5], [36.5, 36.5, 35.0]),
		([-9.77, 0.0, -0.5], [6.5, 6.5, 6.5]),
		([-10.77, 0.0, -0.5], [0.0, 0.0, 0.0]),
		([4.0, 2.9, -0.5], [172.375, 172.375, 169.8125]),
		([4.0, 3.4, -0.5], [38.1875, 38.1875, 37.0]),
		([9.0, -2.9, -0.5], [174.5, 53.0625, 1.0]),
		([9.0, -3.4, -0.5], [40.4375, 7.5, 0.0]),
	]);
}

/// Decides "DepthOfFieldEffect.FocusDistance 10". DepthOfFieldEffect: FocusDistance is where focus lies, InFocusRadius how
/// deep the sharp band is, FarIntensity and NearIntensity how blurred things beyond and before it are.
/// Recording: 3d-light/audit-depthoffieldeffect-depthoffieldeffect-focusdistance-10/2026-12-17-233306-5c5bac (repeat 1).
#[ignore = "known failing: [39.16, 0, -110] reads 91.2, Studio 94.25; owner RO-FX"]
#[test]
fn recorded_depthoffieldeffect_focusdistance_10() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_4_CAMERA, parts: &LAYOUT_4, lighting, children: vec![InstanceBuilder::new("DepthOfFieldEffect").with_property("InFocusRadius", 5.0f32).with_property("NearIntensity", 0.75f32).with_property("FarIntensity", 0.75f32).with_property("FocusDistance", 10.0f32)] }.shows(&[
		([-2.96, 0.0, -8.0], [224.0, 224.0, 224.0]),
		([-2.848, 0.0, -8.0], [224.0, 224.0, 224.0]),
		([-2.752, 0.0, -8.0], [42.0, 42.0, 42.0]),
		([-2.64, 0.0, -8.0], [42.0, 42.0, 42.0]),
		([-3.68, 0.0, -16.0], [224.0, 224.0, 224.0]),
		([-3.456, 0.0, -16.0], [224.0, 224.0, 224.0]),
		([-3.264, 0.0, -16.0], [42.0, 42.0, 42.0]),
		([-3.04, 0.0, -16.0], [42.0, 42.0, 42.0]),
		([-2.52, 0.0, -28.0], [224.0, 224.0, 224.0]),
		([-2.128, 0.0, -28.0], [224.0, 224.0, 224.0]),
		([-1.792, 0.0, -28.0], [42.25, 42.25, 42.25]),
		([-1.4, 0.0, -28.0], [42.0, 42.0, 42.0]),
		([2.0, 0.0, -40.0], [224.0, 224.0, 224.0]),
		([2.56, 0.0, -40.0], [223.75, 223.75, 223.75]),
		([3.04, 0.0, -40.0], [46.0, 46.0, 46.0]),
		([3.6, 0.0, -40.0], [42.0, 42.0, 42.0]),
		([11.4, 0.0, -60.0], [224.0, 224.0, 224.0]),
		([12.24, 0.0, -60.0], [222.5, 222.5, 222.5]),
		([12.96, 0.0, -60.0], [65.5, 65.5, 65.5]),
		([13.8, 0.0, -60.0], [42.0, 42.0, 42.0]),
		([36.3, 0.0, -110.0], [224.0, 224.0, 224.0]),
		([37.84, 0.0, -110.0], [218.5, 218.5, 218.5]),
		([39.16, 0.0, -110.0], [94.25, 94.25, 94.25]),
		([40.7, 0.0, -110.0], [43.0, 43.0, 43.0]),
	]);
}

/// Decides "DepthOfFieldEffect.FocusDistance 40". DepthOfFieldEffect: FocusDistance is where focus lies, InFocusRadius how
/// deep the sharp band is, FarIntensity and NearIntensity how blurred things beyond and before it are.
/// Recording: 3d-light/audit-depthoffieldeffect-depthoffieldeffect-focusdistance-40/2026-12-17-233351-0f80d3 (repeat 1).
#[test]
fn recorded_depthoffieldeffect_focusdistance_40() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_4_CAMERA, parts: &LAYOUT_4, lighting, children: vec![InstanceBuilder::new("DepthOfFieldEffect").with_property("InFocusRadius", 5.0f32).with_property("NearIntensity", 0.75f32).with_property("FarIntensity", 0.75f32).with_property("FocusDistance", 40.0f32)] }.shows(&[
		([-2.96, 0.0, -8.0], [225.0, 225.0, 225.0]),
		([-2.848, 0.0, -8.0], [220.25, 220.25, 220.25]),
		([-2.752, 0.0, -8.0], [116.75, 116.75, 116.75]),
		([-2.64, 0.0, -8.0], [43.0, 43.0, 43.0]),
		([-3.68, 0.0, -16.0], [225.0, 225.0, 225.0]),
		([-3.456, 0.0, -16.0], [219.5, 219.5, 219.5]),
		([-3.264, 0.0, -16.0], [110.25, 110.25, 110.25]),
		([-3.04, 0.0, -16.0], [43.0, 43.0, 43.0]),
		([-2.52, 0.0, -28.0], [225.0, 225.0, 225.0]),
		([-2.128, 0.0, -28.0], [224.0, 224.0, 224.0]),
		([-1.792, 0.0, -28.0], [61.0, 61.0, 61.0]),
		([-1.4, 0.0, -28.0], [43.0, 43.0, 43.0]),
		([2.0, 0.0, -40.0], [224.0, 224.0, 224.0]),
		([2.56, 0.0, -40.0], [224.0, 224.0, 224.0]),
		([3.04, 0.0, -40.0], [42.0, 42.0, 42.0]),
		([3.6, 0.0, -40.0], [42.0625, 42.0625, 42.0625]),
		([11.4, 0.0, -60.0], [224.0, 224.0, 224.0]),
		([12.24, 0.0, -60.0], [224.0, 224.0, 224.0]),
		([12.96, 0.0, -60.0], [42.1875, 42.1875, 42.1875]),
		([13.8, 0.0, -60.0], [42.1875, 42.1875, 42.1875]),
		([36.3, 0.0, -110.0], [224.0, 224.0, 224.0]),
		([37.84, 0.0, -110.0], [223.75, 223.75, 223.75]),
		([39.16, 0.0, -110.0], [48.0, 48.0, 48.0]),
		([40.7, 0.0, -110.0], [42.5625, 42.5625, 42.5625]),
	]);
}

/// Decides "DepthOfFieldEffect.InFocusRadius 30". DepthOfFieldEffect: FocusDistance is where focus lies, InFocusRadius how
/// deep the sharp band is, FarIntensity and NearIntensity how blurred things beyond and before it are.
/// Recording: 3d-light/audit-depthoffieldeffect-depthoffieldeffect-infocusradius-30/2026-12-17-233431-6bd7a3 (repeat 1).
#[test]
fn recorded_depthoffieldeffect_infocusradius_30() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_4_CAMERA, parts: &LAYOUT_4, lighting, children: vec![InstanceBuilder::new("DepthOfFieldEffect").with_property("FocusDistance", 40.0f32).with_property("NearIntensity", 0.75f32).with_property("FarIntensity", 0.75f32).with_property("InFocusRadius", 30.0f32)] }.shows(&[
		([-2.96, 0.0, -8.0], [225.0, 225.0, 225.0]),
		([-2.848, 0.0, -8.0], [224.0, 224.0, 224.0]),
		([-2.752, 0.0, -8.0], [59.0, 59.0, 59.0]),
		([-2.64, 0.0, -8.0], [42.875, 42.875, 42.875]),
		([-3.68, 0.0, -16.0], [224.0, 224.0, 224.0]),
		([-3.456, 0.0, -16.0], [224.0, 224.0, 224.0]),
		([-3.264, 0.0, -16.0], [42.0, 42.0, 42.0]),
		([-3.04, 0.0, -16.0], [42.0, 42.0, 42.0]),
		([-2.52, 0.0, -28.0], [224.0, 224.0, 224.0]),
		([-2.128, 0.0, -28.0], [224.0, 224.0, 224.0]),
		([-1.792, 0.0, -28.0], [42.0, 42.0, 42.0]),
		([-1.4, 0.0, -28.0], [42.0, 42.0, 42.0]),
		([2.0, 0.0, -40.0], [224.0, 224.0, 224.0]),
		([2.56, 0.0, -40.0], [224.0, 224.0, 224.0]),
		([3.04, 0.0, -40.0], [42.0, 42.0, 42.0]),
		([3.6, 0.0, -40.0], [42.0625, 42.0625, 42.0625]),
		([11.4, 0.0, -60.0], [224.0, 224.0, 224.0]),
		([12.24, 0.0, -60.0], [224.0, 224.0, 224.0]),
		([12.96, 0.0, -60.0], [42.1875, 42.1875, 42.1875]),
		([13.8, 0.0, -60.0], [42.1875, 42.1875, 42.1875]),
		([36.3, 0.0, -110.0], [224.0, 224.0, 224.0]),
		([37.84, 0.0, -110.0], [224.0, 224.0, 224.0]),
		([39.16, 0.0, -110.0], [42.9375, 42.9375, 42.9375]),
		([40.7, 0.0, -110.0], [42.5625, 42.5625, 42.5625]),
	]);
}

/// Decides "DepthOfFieldEffect.NearIntensity 1". DepthOfFieldEffect: FocusDistance is where focus lies, InFocusRadius how
/// deep the sharp band is, FarIntensity and NearIntensity how blurred things beyond and before it are.
/// Recording: 3d-light/audit-depthoffieldeffect-depthoffieldeffect-nearintensity-1/2026-12-17-233514-bc0931 (repeat 1).
#[test]
fn recorded_depthoffieldeffect_nearintensity_1() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(1.0, 1.0, 1.0).into()), ("OutdoorAmbient", Color3::new(1.0, 1.0, 1.0).into())];
	Case { camera: LAYOUT_4_CAMERA, parts: &LAYOUT_4, lighting, children: vec![InstanceBuilder::new("DepthOfFieldEffect").with_property("FocusDistance", 40.0f32).with_property("InFocusRadius", 5.0f32).with_property("FarIntensity", 0.0f32).with_property("NearIntensity", 1.0f32)] }.shows(&[
		([-2.96, 0.0, -8.0], [225.0, 225.0, 225.0]),
		([-2.848, 0.0, -8.0], [220.25, 220.25, 220.25]),
		([-2.752, 0.0, -8.0], [116.75, 116.75, 116.75]),
		([-2.64, 0.0, -8.0], [43.0, 43.0, 43.0]),
		([-3.68, 0.0, -16.0], [225.0, 225.0, 225.0]),
		([-3.456, 0.0, -16.0], [219.5, 219.5, 219.5]),
		([-3.264, 0.0, -16.0], [110.25, 110.25, 110.25]),
		([-3.04, 0.0, -16.0], [43.0, 43.0, 43.0]),
		([-2.52, 0.0, -28.0], [225.0, 225.0, 225.0]),
		([-2.128, 0.0, -28.0], [224.0, 224.0, 224.0]),
		([-1.792, 0.0, -28.0], [61.0, 61.0, 61.0]),
		([-1.4, 0.0, -28.0], [43.0, 43.0, 43.0]),
		([2.0, 0.0, -40.0], [224.0, 224.0, 224.0]),
		([2.56, 0.0, -40.0], [224.0, 224.0, 224.0]),
		([3.04, 0.0, -40.0], [42.0, 42.0, 42.0]),
		([3.6, 0.0, -40.0], [42.0625, 42.0625, 42.0625]),
		([11.4, 0.0, -60.0], [224.0, 224.0, 224.0]),
		([12.24, 0.0, -60.0], [224.0, 224.0, 224.0]),
		([12.96, 0.0, -60.0], [42.1875, 42.1875, 42.1875]),
		([13.8, 0.0, -60.0], [42.1875, 42.1875, 42.1875]),
		([36.3, 0.0, -110.0], [224.0, 224.0, 224.0]),
		([37.84, 0.0, -110.0], [224.0, 224.0, 224.0]),
		([39.16, 0.0, -110.0], [42.6875, 42.6875, 42.6875]),
		([40.7, 0.0, -110.0], [42.5625, 42.5625, 42.5625]),
	]);
}

/// Decides "SunRaysEffect.Intensity 0.05". SunRaysEffect: Intensity is the rays' strength, Spread how far they reach from
/// the sun. Points: ceiling 14 degrees right of the sun; ceiling 20 degrees right of the sun; ceiling 14 degrees left of
/// the sun; ceiling 20 degrees left of the sun; ceiling 12 degrees below the sun; ceiling 18 degrees below the sun.
/// Recording: automation/3d-light/audit-sunrayseffect-sunrayseffect-intensity-0-05/2026-12-24-091029-cff145 and
/// 2026-12-24-095055-aa52a3 (studio-automation): the rays' noise is drawn once when a client starts, another one each
/// time, so each level is the mean of the 64 x 64 pixels round its point, and of both recordings (a rule from after two
/// earlier recordings, read by 4 x 4 pixels, were up to 5.8 apart).
#[test]
fn recorded_sunrayseffect_intensity_0_05() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("ClockTime", 9.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(0.15686275, 0.15686275, 0.15686275).into()), ("OutdoorAmbient", Color3::new(0.15686275, 0.15686275, 0.15686275).into())];
	Case { camera: LAYOUT_5_CAMERA, parts: &LAYOUT_5, lighting, children: vec![InstanceBuilder::new("SunRaysEffect").with_property("Spread", 1.0f32).with_property("Intensity", 0.05f32), InstanceBuilder::new("Sky").with_property("SunAngularSize", 60.0f32)] }.shows_in_patches(&[
		([12.016, 60.0, -2.883], [70.5118, 77.234, 103.4982]),
		([12.944, 60.0, -1.377], [48.0002, 52.5897, 72.209]),
		([7.984, 60.0, -9.432], [65.8525, 72.1653, 97.2762]),
		([7.056, 60.0, -10.938], [44.9163, 49.2383, 67.6102]),
		([15.739, 60.0, -9.691], [50.8729, 55.756, 76.4581]),
		([20.644, 60.0, -12.711], [34.13, 37.2548, 51.2164]),
	]);
}

/// Decides "SunRaysEffect.Intensity 0.5". SunRaysEffect: Intensity is the rays' strength, Spread how far they reach from
/// the sun. Points: ceiling 14 degrees right of the sun; ceiling 20 degrees right of the sun; ceiling 14 degrees left of
/// the sun; ceiling 20 degrees left of the sun; ceiling 12 degrees below the sun; ceiling 18 degrees below the sun.
/// Recording: automation/3d-light/audit-sunrayseffect-sunrayseffect-intensity-0-5/2026-12-24-091058-b32362 and
/// 2026-12-24-094932-f358d8 (studio-automation): the rays' noise is drawn once when a client starts, another one each
/// time, so each level is the mean of the 64 x 64 pixels round its point, and of both recordings (a rule from after two
/// earlier recordings, read by 4 x 4 pixels, were up to 5.8 apart).
#[test]
fn recorded_sunrayseffect_intensity_0_5() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("ClockTime", 9.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(0.15686275, 0.15686275, 0.15686275).into()), ("OutdoorAmbient", Color3::new(0.15686275, 0.15686275, 0.15686275).into())];
	Case { camera: LAYOUT_5_CAMERA, parts: &LAYOUT_5, lighting, children: vec![InstanceBuilder::new("SunRaysEffect").with_property("Spread", 1.0f32).with_property("Intensity", 0.5f32), InstanceBuilder::new("Sky").with_property("SunAngularSize", 60.0f32)] }.shows_in_patches(&[
		([12.016, 60.0, -2.883], [220.4883, 226.1725, 240.8246]),
		([12.944, 60.0, -1.377], [189.9529, 198.2366, 222.0249]),
		([7.984, 60.0, -9.432], [215.7438, 221.9711, 238.1539]),
		([7.056, 60.0, -10.938], [183.7396, 192.358, 217.649]),
		([15.739, 60.0, -9.691], [195.0647, 203.0039, 225.3867]),
		([20.644, 60.0, -12.711], [155.7084, 165.2629, 195.344]),
	]);
}

/// Decides "SunRaysEffect.Spread 0.1". SunRaysEffect: Intensity is the rays' strength, Spread how far they reach from the
/// sun. Points: ceiling 14 degrees right of the sun; ceiling 20 degrees right of the sun; ceiling 14 degrees left of the
/// sun; ceiling 20 degrees left of the sun; ceiling 12 degrees below the sun; ceiling 18 degrees below the sun.
/// Recording: automation/3d-light/audit-sunrayseffect-sunrayseffect-spread-0-1/2026-12-24-091219-a88eaa and
/// 2026-12-24-094918-da5de0 (studio-automation): the rays' noise is drawn once when a client starts, another one each
/// time, so each level is the mean of the 64 x 64 pixels round its point, and of both recordings (a rule from after two
/// earlier recordings, read by 4 x 4 pixels, were up to 5.8 apart).
#[test]
fn recorded_sunrayseffect_spread_0_1() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("ClockTime", 9.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(0.15686275, 0.15686275, 0.15686275).into()), ("OutdoorAmbient", Color3::new(0.15686275, 0.15686275, 0.15686275).into())];
	Case { camera: LAYOUT_5_CAMERA, parts: &LAYOUT_5, lighting, children: vec![InstanceBuilder::new("SunRaysEffect").with_property("Intensity", 0.25f32).with_property("Spread", 0.1f32), InstanceBuilder::new("Sky").with_property("SunAngularSize", 60.0f32)] }.shows_in_patches(&[
		([12.016, 60.0, -2.883], [230.0024, 234.5087, 245.5737]),
		([12.944, 60.0, -1.377], [144.7822, 154.3483, 185.5514]),
		([7.984, 60.0, -9.432], [225.7502, 230.79, 243.3848]),
		([7.056, 60.0, -10.938], [137.5305, 147.0574, 178.8815]),
		([15.739, 60.0, -9.691], [226.0812, 231.0425, 243.4977]),
		([20.644, 60.0, -12.711], [127.8506, 137.2024, 169.3458]),
	]);
}

/// Decides "SunRaysEffect.Spread 1". SunRaysEffect: Intensity is the rays' strength, Spread how far they reach from the
/// sun. Points: ceiling 14 degrees right of the sun; ceiling 20 degrees right of the sun; ceiling 14 degrees left of the
/// sun; ceiling 20 degrees left of the sun; ceiling 12 degrees below the sun; ceiling 18 degrees below the sun.
/// Recording: automation/3d-light/audit-sunrayseffect-sunrayseffect-spread-1/2026-12-24-091301-23dcd4 and
/// 2026-12-24-094904-d262e9 (studio-automation): the rays' noise is drawn once when a client starts, another one each
/// time, so each level is the mean of the 64 x 64 pixels round its point, and of both recordings (a rule from after two
/// earlier recordings, read by 4 x 4 pixels, were up to 5.8 apart).
#[test]
fn recorded_sunrayseffect_spread_1() {
	let lighting = vec![("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into()), ("LightingStyle", Enum::from_u32(0).into()), ("PrioritizeLightingQuality", true.into()), ("AmbientOcclusionIntensity", 0.0f32.into()), ("ClockTime", 9.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", Color3::new(0.15686275, 0.15686275, 0.15686275).into()), ("OutdoorAmbient", Color3::new(0.15686275, 0.15686275, 0.15686275).into())];
	Case { camera: LAYOUT_5_CAMERA, parts: &LAYOUT_5, lighting, children: vec![InstanceBuilder::new("SunRaysEffect").with_property("Intensity", 0.25f32).with_property("Spread", 1.0f32), InstanceBuilder::new("Sky").with_property("SunAngularSize", 60.0f32)] }.shows_in_patches(&[
		([12.016, 60.0, -2.883], [179.0818, 187.8444, 214.1707]),
		([12.944, 60.0, -1.377], [139.7472, 149.3578, 181.3403]),
		([7.984, 60.0, -9.432], [172.2345, 181.3339, 208.8879]),
		([7.056, 60.0, -10.938], [132.9452, 142.485, 174.9038]),
		([15.739, 60.0, -9.691], [145.6914, 155.2714, 186.6135]),
		([20.644, 60.0, -12.711], [105.5104, 114.3098, 145.9934]),
	]);
}
