// parity-page: doc-tests area=lights
//! Rendering tricks places use, against an unmodified Studio in Edit mode (studio-public-api, Studio 0.751.0.7511587, graphics
//! quality level 21, a 644 x 404 view whose middle 640 x 360 is kept; two takes in separate sessions, alike within 1 level):
//! the scene board's `tricks` scenes (tools/board/groups/tricks.py), recorded with OBJ-BOARD's Studio runner. Each test
//! rebuilds its scene's parts and light and reads the 4x4 pixels round each point from the recording's camera. The points
//! lie where the trick decides the picture by itself, whatever the sky and the floor's own shading: in the footprint a light
//! blacks out, 0 in every channel in both takes.

use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Color3, Enum, Variant};

use super::docs_light_tests::lighting;
use super::recorded_light_tests::{Recorded, assert_recorded_at};
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};

/// The board's `lamp` scene (tricks.py `light_cases`): the board's floor and a 1 x 3 x 1 block, a grey panel 6 studs up with
/// a SpotLight of Range 14, Brightness 5, Angle 60 facing down in `color`, under the board's daylight (scenes/_board.luau
/// `board.LIGHTING`).
fn spot_lamp(color: [f32; 3], fog: bool, effects: Vec<InstanceBuilder>) -> Scene {
	let mut model = ModelBuilder::new("Recorded");
	let mut part = |size: [f32; 3], at: [f32; 3], color: [u8; 3]| model.part(&PartSpec { name: "Part".into(), cframe: Affine3A::from_translation(at.into()), size: size.into(), color, material: 272, ..Default::default() });
	part([64.0, 1.0, 64.0], [0.0, -0.5, 0.0], [163, 163, 163]);
	part([1.0, 3.0, 1.0], [1.5, 1.5, -1.0], [163, 163, 163]);
	let panel = part([3.0, 0.4, 1.5], [0.0, 6.0, 0.0], [191, 191, 191]);
	let [r, g, b] = color;
	// Enum.NormalId.Bottom
	let light = InstanceBuilder::new("SpotLight").with_properties([("Range", Variant::from(14.0f32)), ("Brightness", 5.0f32.into()), ("Angle", 60.0f32.into()), ("Face", Enum::from_u32(4).into()), ("Color", Color3::new(r, g, b).into())]);
	model.child(panel, light);
	let root = model.dom.root_ref();
	let mut properties = vec![("ClockTime", Variant::from(14.5f32)), ("GeographicLatitude", 38.0f32.into()), ("Brightness", 2.0f32.into()), ("Ambient", Color3::new(0.25, 0.25, 0.25).into()), ("OutdoorAmbient", Color3::new(0.5, 0.5, 0.5).into()), ("GlobalShadows", true.into()), ("ShadowSoftness", 0.2f32.into())];
	if fog {
		properties.extend([("FogStart", 0.0f32.into()), ("FogEnd", 40.0f32.into()), ("FogColor", Color3::new(0.7, 0.75, 0.8).into())]);
	}
	model.child(root, lighting(&properties, effects));
	crate::scene::extract::extract(&model.into_document())
}

fn negative() -> Scene {
	spot_lamp([-1.0, -1.0, -1.0], false, vec![])
}

fn huge() -> Scene {
	spot_lamp([1e30, 1e30, 1e30], false, vec![])
}

/// tricks.py LIGHT_VIEW
static NEGATIVE: Recorded = Recorded::new(Vec3::new(7.0, 6.0, 9.0), Vec3::new(0.0, 1.0, 0.0), 55.0, negative);
static HUGE: Recorded = Recorded::new(Vec3::new(7.0, 6.0, 9.0), Vec3::new(0.0, 1.0, 0.0), 55.0, huge);

/// The floor in the lamp's footprint: right under it, 1.5 studs to either side towards the camera, and 3 studs towards it.
const FOOTPRINT: [[f32; 3]; 4] = [[0.0, 0.0, 0.0], [-1.5, 0.0, 1.5], [1.5, 0.0, 1.5], [0.0, 0.0, 3.0]];

/// Decides "SpotLight.Color below 0". A SpotLight of Color (-1, -1, -1) blacks out the sunlit floor it reaches, to 0 in every
/// channel with a hard edge. Points: FOOTPRINT.
/// Recording: obj-tricks/studio-edit-tricks/2026-12-19-025900-f464db, scene tricks/spot-color-negative, key
/// 95f2cfd36d483b53969985a6 (take 1; take 2, session 2026-12-19-032718-e9582c, alike).
#[test]
fn recorded_spot_light_color_below_zero() {
	assert_recorded_at(&NEGATIVE, &FOOTPRINT.map(|point| (point, [0.0; 3])));
}

/// Decides "SpotLight.Color past what decodes". A SpotLight of Color (1e30, 1e30, 1e30) blacks out the floor it reaches
/// exactly as one below 0 does, to the pixel. Points: FOOTPRINT.
/// Recording: obj-tricks/studio-edit-tricks/2026-12-19-025900-f464db, scene tricks/spot-color-huge, key
/// 848ff2056b4da9d245ed38d5 (take 1; take 2, session 2026-12-19-032718-e9582c, alike).
#[test]
fn recorded_spot_light_color_past_what_decodes() {
	assert_recorded_at(&HUGE, &FOOTPRINT.map(|point| (point, [0.0; 3])));
}

fn negative_in_haze() -> Scene {
	spot_lamp([-1.0, -1.0, -1.0], false, vec![InstanceBuilder::new("Atmosphere").with_properties([("Density", 0.5f32), ("Haze", 2.0)])])
}

static NEGATIVE_IN_HAZE: Recorded = Recorded::new(Vec3::new(7.0, 6.0, 9.0), Vec3::new(0.0, 1.0, 0.0), 55.0, negative_in_haze);

/// An Atmosphere's haze doesn't lift what a light blacks out: 0 in every channel in both takes of tricks/spot-color-negative-haze.
#[test]
fn a_blackout_shows_through_haze() {
	assert_recorded_at(&NEGATIVE_IN_HAZE, &FOOTPRINT.map(|point| (point, [0.0; 3])));
}

fn negative_in_fog() -> Scene {
	spot_lamp([-1.0, -1.0, -1.0], true, vec![])
}

static NEGATIVE_IN_FOG: Recorded = Recorded::new(Vec3::new(7.0, 6.0, 9.0), Vec3::new(0.0, 1.0, 0.0), 55.0, negative_in_fog);

/// Decides "SpotLight.Color below 0 through fog". Nor does fog lift it, whose FogEnd of 40 studs lies close enough to show on the
/// floor round it: 0 in every channel. Points: FOOTPRINT. Recording:
/// obj-tricks/studio-edit-tricks/2026-12-20-191438-fe476d, scene tricks/spot-color-negative-fog, key dcf99e5c5dd1c5217ae56532
/// (take 1; take 2, session 2026-12-20-191825-b6b4f6, alike).
#[test]
fn a_blackout_shows_through_fog() {
	assert_recorded_at(&NEGATIVE_IN_FOG, &FOOTPRINT.map(|point| (point, [0.0; 3])));
}
