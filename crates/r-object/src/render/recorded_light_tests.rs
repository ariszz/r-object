//! Light sources against Studio recordings taken through the public API (studio-harness, Studio 0.751.630, graphics quality
//! level 21): each scene is rebuilt from the recording's own script, and the floor's levels are read at the recording's
//! camera, in the same picture: the whole view Studio drew, with its glow, of which the recording keeps the middle. The
//! expected levels are the means of 4x4 pixels of the recorded picture round the point, 0 to 255, unrounded: graphics adapters
//! draw the same point a tenth of a level apart, so a rounded level can pass on one and fail on another.
//!
//! These hold what is right, and are not on the parity page: r-object's own constants for local lights and the built-in glow
//! were fitted on these recordings (bloom::BUILT_IN_GLOW, lights.wgsl POINT_SHADOW_WARP), so
//! they are no independent match.

use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Color3, Enum, Variant};

use super::docs_light_tests::{Views, lighting};
use super::*;
use super::recorded_pictures::{Picture, Place, one_at_a_time};
use super::recorded_scenes::{MATCH, Shot, VIEW};
use crate::scene::build::{ModelBuilder, PartSpec};

struct Light {
	class: &'static str,
	at: Vec3,
	brightness: f32,
	range: f32,
	color: [u8; 3],
	shadows: bool,
	/// A SpotLight's or SurfaceLight's Angle, pointing down.
	angle: Option<f32>,
}

const fn point(x: f32, y: f32, z: f32, brightness: f32, range: f32, color: [u8; 3], shadows: bool) -> Light {
	Light { class: "PointLight", at: Vec3::new(x, y, z), brightness, range, color, shadows, angle: None }
}

const WHITE: [u8; 3] = [255; 3];
const WARM: [u8; 3] = [255, 200, 120];
const BLUE: [u8; 3] = [120, 180, 255];

/// A white floor of SmoothPlastic.
fn floor(at: Vec3, size: Vec3) -> PartSpec {
	PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(at), size, color: WHITE, material: 272, ..Default::default() }
}

/// `parts` at midnight without sun, moon or ambient light, and `lights` over them.
fn night(parts: &[PartSpec], lights: &[Light]) -> Scene {
	night_with(parts, lights, &[])
}

/// [`night`] with `properties` of Lighting besides.
fn night_with(parts: &[PartSpec], lights: &[Light], properties: &[(&'static str, Variant)]) -> Scene {
	let mut model = ModelBuilder::new("Recorded");
	for part in parts {
		model.part(part);
	}
	for light in lights {
		let holder = model.part(&PartSpec { name: "Holder".into(), cframe: Affine3A::from_translation(light.at), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
		let [r, g, b] = light.color.map(|channel| channel as f32 / 255.0);
		let mut source = InstanceBuilder::new(light.class)
			.with_property("Brightness", light.brightness)
			.with_property("Range", light.range)
			.with_property("Color", Color3::new(r, g, b))
			.with_property("Shadows", light.shadows);
		if let Some(angle) = light.angle {
			// Enum.NormalId.Bottom
			source = source.with_property("Angle", angle).with_property("Face", Enum::from_u32(4));
		}
		model.child(holder, source);
	}
	let root = model.dom.root_ref();
	let mut all = vec![("ClockTime", Variant::from(0.0f32)), ("GeographicLatitude", 0.0f32.into()), ("GlobalShadows", true.into()), ("ShadowSoftness", 0.2f32.into())];
	all.extend(properties.iter().cloned());
	model.child(root, lighting(&all, vec![]));
	crate::scene::extract::extract(&model.into_document())
}

/// A recorded scene as r-object draws it from the recording's camera, drawn once for all the tests that read it.
pub(super) struct Recorded {
	eye: Vec3,
	target: Vec3,
	/// The camera's vertical field of view.
	fov: f32,
	scene: fn() -> Scene,
	picture: Place,
}

impl Recorded {
	pub(super) const fn new(eye: Vec3, target: Vec3, fov: f32, scene: fn() -> Scene) -> Self {
		Self { eye, target, fov, scene, picture: Place::new() }
	}

	fn picture(&'static self) -> Picture {
		self.picture.picture(|| (picture(&(self.scene)(), self.eye, self.target, self.fov, Background::Color([0.0; 3])), VIEW.0, Vec::new()))
	}
}

/// `scene` as the recording's camera saw it.
fn picture(scene: &Scene, eye: Vec3, target: Vec3, fov: f32, background: Background) -> Vec<u8> {
	let camera = CameraSpec::LookAt { eye: eye.to_array(), target: target.to_array(), fov };
	let request = ViewRequest { width: VIEW.0, height: VIEW.1, camera, background, ..Default::default() };
	let views = Views::new();
	let _one = one_at_a_time();
	let (images, _) = views.renderer.render(scene, &[request]).expect("a render");
	images.into_iter().next().unwrap().rgba
}

/// The pixel in the middle of the 4x4 round where `point` shows in such a picture.
fn shows_at(eye: Vec3, target: Vec3, fov: f32, point: Vec3) -> [usize; 2] {
	let (width, height) = (VIEW.0 as f32, VIEW.1 as f32);
	let ahead = (target - eye).normalize();
	let right = ahead.cross(Vec3::Y).normalize();
	let offset = point - eye;
	let scale = height / 2.0 / (fov.to_radians() / 2.0).tan() / offset.dot(ahead);
	[width / 2.0 + scale * offset.dot(right), height / 2.0 - scale * offset.dot(right.cross(ahead))].map(|pixel| pixel.round() as usize)
}

/// Every point shows the level Studio recorded there.
fn assert_levels(picture: &Picture, eye: Vec3, target: Vec3, fov: f32, points: impl Iterator<Item = (Vec3, [f32; 3])>) {
	let points: Vec<(Vec3, [f32; 3])> = points.collect();
	// (a mean of 16 pixels is a whole number of sixteenths)
	let rounded: Vec<f32> = points.iter().flat_map(|&(_, studio)| studio).filter(|level| (level * 16.0).fract() != 0.0).collect();
	assert!(rounded.is_empty(), "rounded off the recording, so they can pass where its own levels would not: {rounded:?}");
	assert_means(picture, 4, eye, target, fov, points);
}

/// Every point shows the level Studio recorded there, each the mean of the `side` x `side` pixels round it.
fn assert_means(picture: &Picture, side: usize, eye: Vec3, target: Vec3, fov: f32, points: Vec<(Vec3, [f32; 3])>) {
	let count = points.len();
	assert!(count >= 4);
	let mut misses = Vec::new();
	// R_OBJECT_PRINT_LEVELS: every point's level beside Studio's, for fitting (the test decides as before)
	let print = std::env::var_os("R_OBJECT_PRINT_LEVELS").is_some();
	for (point, studio) in points {
		let level = picture.mean(shows_at(eye, target, fov, point), side);
		if print {
			eprintln!("level {point} {level:?} studio {studio:?}");
		}
		if level.iter().zip(studio).any(|(level, studio)| (level - studio).abs() > MATCH) {
			misses.push(format!("{point}: {level:.1?}, Studio {studio:.1?}"));
		}
	}
	assert!(misses.is_empty(), "{} of {count} points differ: {}", misses.len(), misses.join("; "));
}

/// Every point of the floor (x, z) shows the level Studio recorded there.
pub(super) fn assert_recorded(recorded: &'static Recorded, points: &[([f32; 2], [f32; 3])]) {
	assert_levels(&recorded.picture(), recorded.eye, recorded.target, recorded.fov, points.iter().map(|&([x, z], studio)| (Vec3::new(x, 0.0, z), studio)));
}

/// Every point, of the floor or of what stands on it, shows the level Studio recorded there.
pub(super) fn assert_recorded_at(recorded: &'static Recorded, points: &[([f32; 3], [f32; 3])]) {
	assert_levels(&recorded.picture(), recorded.eye, recorded.target, recorded.fov, points.iter().map(|&(point, studio)| (Vec3::from(point), studio)));
}

/// A part of a recorded scene: its size, place, colour and Enum.Material.
pub(super) type Block = ([f32; 3], [f32; 3], [u8; 3], u32);

/// A recorded scene of blocks that one case is about.
pub(super) struct Case<'a> {
	/// Eye, target and vertical field of view.
	pub(super) camera: ([f32; 3], [f32; 3], f32),
	pub(super) parts: &'a [Block],
	/// What the scene sets of Lighting, over what the harness sets before every scene.
	pub(super) lighting: Vec<(&'static str, Variant)>,
	/// What the scene puts into Lighting.
	pub(super) children: Vec<InstanceBuilder>,
}

impl Case<'_> {
	/// Every point (of a surface, or far off for the sky) shows the level Studio recorded there.
	pub(super) fn shows(self, points: &[([f32; 3], [f32; 3])]) {
		let (picture, [eye, target], fov) = self.picture();
		assert_levels(&picture, eye, target, fov, points.iter().map(|&(point, studio)| (Vec3::from(point), studio)));
	}

	/// [`Case::shows`] for sun rays, whose noise a client draws once when it starts, another one each time: a point's level is the mean of the
	/// 64 x 64 pixels round it, over which two clients agree.
	pub(super) fn shows_in_patches(self, points: &[([f32; 3], [f32; 3])]) {
		let (picture, [eye, target], fov) = self.picture();
		assert_means(&picture, 64, eye, target, fov, points.iter().map(|&(point, studio)| (Vec3::from(point), studio)).collect());
	}

	/// The scene as r-object draws it, and the camera's eye, target and field of view.
	fn picture(self) -> (Picture, [Vec3; 2], f32) {
		let mut model = ModelBuilder::new("Recorded");
		for &(size, at, color, material) in self.parts {
			model.part(&PartSpec { name: "Block".into(), cframe: Affine3A::from_translation(at.into()), size: size.into(), color, material, ..Default::default() });
		}
		let grey = |level: u8| Variant::from(Color3::new(level as f32 / 255.0, level as f32 / 255.0, level as f32 / 255.0));
		// studio-harness's lighting(): the properties every scene starts from
		let before: [(&'static str, Variant); 15] = [
			("Ambient", grey(70)),
			("OutdoorAmbient", grey(128)),
			("Brightness", 2.0f32.into()),
			("ClockTime", 14.0f32.into()),
			("GeographicLatitude", 0.0f32.into()),
			("EnvironmentDiffuseScale", 1.0f32.into()),
			("EnvironmentSpecularScale", 1.0f32.into()),
			("ExposureCompensation", 0.0f32.into()),
			("FogColor", grey(192)),
			("FogStart", 0.0f32.into()),
			("FogEnd", 100_000.0f32.into()),
			("GlobalShadows", true.into()),
			("ShadowSoftness", 0.2f32.into()),
			("ColorShift_Top", grey(0)),
			("ColorShift_Bottom", grey(0)),
		];
		let root = model.dom.root_ref();
		model.child(root, InstanceBuilder::new("Lighting").with_properties(before).with_properties(self.lighting).with_children(self.children));
		let (eye, target, fov) = (Vec3::from(self.camera.0), Vec3::from(self.camera.1), self.camera.2);
		(Picture::of(&picture(&crate::scene::extract::extract(&model.into_document()), eye, target, fov, Background::Sky), VIEW.0), [eye, target], fov)
	}
}

/// 194.0625, the recording's, was once written as 194.1, and a point 2.06 off passed.
#[test]
#[should_panic(expected = "rounded off the recording")]
fn a_level_rounded_off_the_recording_is_refused() {
	assert_recorded(&LOCAL_LIGHTS, &[([0.0, 0.0], [194.0625; 3]), ([1.0, 0.0], [194.0625; 3]), ([2.0, 0.0], [194.0625; 3]), ([3.0, 0.0], [194.1; 3])]);
}

/// Recording 3d-light/local-lights/2026-12-16-175822-88b69e (repeat 3): six lights and two blocks over one floor.
fn local_lights() -> Scene {
	let down = |class: &'static str, at: Vec3, brightness: f32, range: f32, angle: f32, color: [u8; 3], shadows: bool| Light { class, at, brightness, range, color, shadows, angle: Some(angle) };
	let lights = [
		point(-18.0, 3.0, -10.0, 1.0, 10.0, WHITE, false),
		point(0.0, 3.0, -10.0, 4.0, 16.0, WARM, false),
		point(18.0, 4.0, -10.0, 2.0, 20.0, BLUE, true),
		down("SpotLight", Vec3::new(-18.0, 8.0, 10.0), 3.0, 14.0, 45.0, WHITE, false),
		down("SpotLight", Vec3::new(0.0, 8.0, 10.0), 2.0, 14.0, 110.0, [255, 120, 120], true),
		down("SurfaceLight", Vec3::new(18.0, 6.0, 10.0), 2.0, 10.0, 70.0, [140, 255, 140], false),
	];
	let blocker = |x: f32, z: f32| PartSpec { name: "Blocker".into(), cframe: Affine3A::from_translation(Vec3::new(x, 1.5, z)), size: Vec3::new(2.0, 3.0, 2.0), color: [200; 3], ..Default::default() };
	night(&[floor(Vec3::new(0.0, -0.5, 0.0), Vec3::new(80.0, 1.0, 60.0)), blocker(21.0, -8.0), blocker(3.0, 12.0)], &lights)
}

static LOCAL_LIGHTS: Recorded = Recorded::new(Vec3::new(0.0, 26.0, 26.0), Vec3::ZERO, 55.0, local_lights);

/// PointLight.Range 10, PointLight.Brightness 1, white, three studs over the floor. Points: right under the light, 3 studs to
/// the left, 2 to the right, and 4 to the right where the warm light's edge adds to it.
#[test]
fn recorded_point_light_of_range_10() {
	assert_recorded(&LOCAL_LIGHTS, &[([-18.0, -10.0], [224.625; 3]), ([-21.0, -10.0], [206.375; 3]), ([-16.0, -10.0], [215.5625; 3]), ([-14.0, -10.0], [215.375, 209.0, 201.0])]);
}

/// PointLight.Brightness 4 and PointLight.Color (255, 200, 120): the colour goes to white where the light is strongest.
/// Points: right under the light, 4 and 8 studs to its left, 8 studs out on the slant, and 8 and 12 studs towards the camera.
#[test]
fn recorded_bright_warm_point_light() {
	let points = [
		([0.0, -10.0], [255.0, 255.0, 249.0]),
		([-4.0, -10.0], [254.0, 249.0625, 213.25]),
		([-8.0, -10.0], [237.0, 214.9375, 136.75]),
		([-6.0, -4.0], [235.25, 212.125, 133.0]),
		([0.0, -2.0], [242.75, 225.125, 153.125]),
		([0.0, 2.0], [225.5, 192.0, 113.3125]),
	];
	assert_recorded(&LOCAL_LIGHTS, &points);
}

/// PointLight.Shadows true with PointLight.Range 20 and PointLight.Color (120, 180, 255). Points: right under the light, 6 and 10
/// studs towards the camera, and 9 studs out on the slant.
#[test]
fn recorded_blue_point_light_with_shadows() {
	let points = [([18.0, -10.0], [171.0, 225.0, 247.0]), ([18.0, -4.0], [121.25, 188.3125, 230.0]), ([18.0, 0.0], [91.1875, 157.3125, 209.9375]), ([14.0, -2.0], [118.9375, 186.0625, 228.6875])];
	assert_recorded(&LOCAL_LIGHTS, &points);
}

/// SpotLight.Angle 110, SpotLight.Range 14, SpotLight.Brightness 2, SpotLight.Shadows true, eight studs over the floor: how
/// its light falls off towards the cone's edge. Points: the cone's middle, 2, 4, 6 and 8 studs to its left, and 4 studs behind it.
#[test]
fn recorded_wide_spot_light() {
	let points = [
		([0.0, 10.0], [249.75, 181.8125, 181.3125]),
		([-2.0, 10.0], [242.1875, 152.4375, 152.4375]),
		([-4.0, 10.0], [225.1875, 112.625, 112.625]),
		([-6.0, 10.0], [177.0, 62.0, 62.0]),
		([-8.0, 10.0], [69.8125, 15.9375, 15.9375]),
		([0.0, 6.0], [224.8125, 112.25, 112.25]),
	];
	assert_recorded(&LOCAL_LIGHTS, &points);
}

/// Recording 3d-light/point-light-variants/2026-12-16-175910-be90ef (repeat 1): six PointLights over one floor.
fn variants() -> Scene {
	let lights = [
		point(-36.0, 3.0, -18.0, 2.0, 16.0, WHITE, false),
		point(0.0, 3.0, -18.0, 2.0, 16.0, WARM, false),
		point(36.0, 3.0, -18.0, 4.0, 16.0, WHITE, false),
		point(-36.0, 3.0, 18.0, 4.0, 16.0, WARM, false),
		point(0.0, 3.0, 18.0, 2.0, 16.0, WHITE, true),
		point(36.0, 4.0, 18.0, 2.0, 20.0, BLUE, true),
	];
	night(&[floor(Vec3::new(0.0, -0.5, 0.0), Vec3::new(120.0, 1.0, 84.0))], &lights)
}

static VARIANTS: Recorded = Recorded::new(Vec3::new(0.0, 160.0, 40.0), Vec3::ZERO, 55.0, variants);

/// PointLight.Range 16 and PointLight.Brightness 2, white. Points: right under the light, and 4, 8 and 11 studs out.
#[test]
fn recorded_point_light_of_range_16() {
	assert_recorded(&VARIANTS, &[([-36.0, -18.0], [249.5625, 249.5625, 249.5]), ([-32.0, -18.0], [232.0625; 3]), ([-28.0, -18.0], [206.0; 3]), ([-25.0, -18.0], [187.8125; 3])]);
}

/// PointLight.Brightness 4, white: twice the light of the same PointLight at 2. Points: right under it, and 4, 8 and 11 studs out.
#[test]
fn recorded_point_light_of_brightness_4() {
	assert_recorded(&VARIANTS, &[([36.0, -18.0], [255.0; 3]), ([32.0, -18.0], [254.0; 3]), ([28.0, -18.0], [238.0625; 3]), ([25.0, -18.0], [227.0; 3])]);
}

/// PointLight.Color (255, 200, 120) at PointLight.Brightness 2. Points: right under the light, and 4, 8 and 11 studs out.
#[test]
fn recorded_warm_point_light() {
	let points = [([0.0, -18.0], [250.0625, 240.1875, 185.25]), ([4.0, -18.0], [231.9375, 206.5, 125.3125]), ([8.0, -18.0], [205.75, 169.5, 87.0]), ([11.0, -18.0], [187.4375, 147.6875, 70.3125])];
	assert_recorded(&VARIANTS, &points);
}

/// PointLight.Shadows true, white, Range 16, with nothing in the light's way. Points: right under it, and 4, 8 and 11 studs out.
#[test]
fn recorded_point_light_with_shadows() {
	assert_recorded(&VARIANTS, &[([0.0, 18.0], [252.375; 3]), ([4.0, 18.0], [232.0; 3]), ([8.0, 18.0], [204.6875; 3]), ([11.0, 18.0], [182.3125; 3])]);
}

/// Recording 3d-light/point-light-peak/2026-12-16-175858-ddb074 (repeat 2): lights 1, 2, 4 and 7 studs over four floors, two of
/// SmoothPlastic and two of Plastic (which the tests do not read: they have no Plastic texture to draw it with).
fn peaks() -> Scene {
	let row = |z: f32, brightness: f32, range: f32| [(-54.0, 1.0), (-18.0, 2.0), (18.0, 4.0), (54.0, 7.0)].map(|(x, height)| point(x, height, z, brightness, range, WHITE, false));
	let lights: Vec<Light> = [(-44.0, 2.0, 16.0), (-8.0, 2.0, 16.0), (20.0, 1.0, 8.0), (40.0, 1.0, 8.0)].into_iter().flat_map(|(z, brightness, range)| row(z, brightness, range)).collect();
	let floors = [(-44.0, 34.0, 272), (-8.0, 34.0, 256), (20.0, 18.0, 272), (40.0, 18.0, 256)];
	night(&floors.map(|(z, depth, material)| PartSpec { material, ..floor(Vec3::new(0.0, -0.5, z), Vec3::new(144.0, 1.0, depth)) }), &lights)
}

static PEAKS: Recorded = Recorded::new(Vec3::new(0.0, 228.0, 53.0), Vec3::new(0.0, 0.0, -4.0), 55.0, peaks);

/// PointLight.Range 16 at heights of 1, 2, 4 and 7 studs: how bright the floor gets. Points: right under each
/// light, and 8 studs beside the one 1 stud up, 2, 4 and 8 beside the others.
#[test]
fn recorded_floor_under_lights_of_range_16() {
	let points = [
		([-54.0, -44.0], [246.625; 3]),
		([-46.0, -44.0], [130.5; 3]),
		([-18.0, -44.0], [248.375; 3]),
		([-16.0, -44.0], [237.9375; 3]),
		([-14.0, -44.0], [219.25; 3]),
		([-10.0, -44.0], [182.5; 3]),
		([18.0, -44.0], [249.5; 3]),
		([16.0, -44.0], [244.875; 3]),
		([14.0, -44.0], [237.75; 3]),
		([10.0, -44.0], [219.625; 3]),
		([54.0, -44.0], [249.6875; 3]),
		([52.0, -44.0], [248.875, 248.875, 248.8125]),
		([50.0, -44.0], [244.375; 3]),
		([46.0, -44.0], [235.25; 3]),
	];
	assert_recorded(&PEAKS, &points);
}

/// PointLight.Range 8 at heights of 2, 4 and 7 studs. Points: right under each light, 2 studs beside the first two, and 4 beside
/// the second and the third (there past the third's reach).
#[test]
fn recorded_floor_under_lights_of_range_8() {
	let points = [
		([-18.0, 20.0], [231.0; 3]),
		([-16.0, 20.0], [208.1875; 3]),
		([18.0, 20.0], [231.625; 3]),
		([16.0, 20.0], [222.5625; 3]),
		([14.0, 20.0], [207.25; 3]),
		([54.0, 20.0], [174.6875; 3]),
		([50.0, 20.0], [2.0; 3]),
	];
	assert_recorded(&PEAKS, &points);
}

/// Under LightingStyle Soft a shadowed PointLight (Range 12, Brightness 2.5, white) at night lights the floor below it as the client
/// does, out from the lamp (mesh.wgsl VOXEL_LIGHT_SURFACES_SOFT): OBJ-TECH's soft-lamp recordings `corner-none-top` (the lamp on a
/// voxel's corner, (0, 3, 0)) and `middle-none-top` (in a voxel's middle, (2, 2, 2)), automation/obj-board/side/soft-lamp/sim-53d9d2c,
/// the place's Technology Voxel (Soft, false), seen straight down from 30 studs; means of 4x4 pixels of take 1, equal in take 2, 2, 5,
/// 8 and 11 studs out along +X (fixtures/recorded/soft-lamp-*.rbxl, as the board builds the scenes). With VOXEL_LIGHT_SURFACES (0.981)
/// for Soft too the pool was 2-3 of 255 darker at every distance. Needs Roblox's default sky from an install.
#[test]
fn soft_lamp_pool_as_recorded() {
	SOFT_LAMP_CORNER.shows(&[
		([1440, 904], [230.9375, 231.0, 231.0]),
		([1440, 1044], [222.3125, 222.5, 222.625]),
		([1440, 1184], [207.0, 207.375, 207.75]),
		([1440, 1324], [180.5, 180.75, 181.5]),
	]);
	SOFT_LAMP_MIDDLE.shows(&[
		([1346, 997], [229.0, 229.0, 229.0625]),
		([1346, 1137], [222.625, 223.0, 223.0625]),
		([1346, 1278], [206.6875, 207.0, 207.375]),
		([1346, 1418], [179.9375, 180.625, 181.1875]),
	]);
}

static SOFT_LAMP_CORNER: Shot = Shot::installed("soft-lamp-corner", [0.01, 30.0, 0.0], [0.0, 0.0, 0.0], 60.0);
static SOFT_LAMP_MIDDLE: Shot = Shot::installed("soft-lamp-middle", [0.01, 30.0, 0.0], [0.0, 0.0, 0.0], 60.0);

/// A part parked a billion studs above the floor or along the sun leaves only the block's shadow. The 4x4 means
/// at the shadow, block, open floor and the distant cube's projected centre agree in both views. Studio 0.751.0.7511587,
/// ClockTime 14, GeographicLatitude 0, quality 21, studio-automation far-parts/20261221-213644 (far-1e9) and
/// far-parts/20261221-213909 (distant), take 1 of two independent takes. Needs Roblox's default sky from an install.
#[test]
fn far_parts_shadow_the_floor_as_recorded() {
	static ABOVE: Shot = Shot::installed_at("far-parts-far-1e9", [0.0, 14.0, -30.0], [0.0; 3], 50.0, (960, 540), 21);
	static ALONG: Shot = Shot::installed_at("far-parts-distant", [0.0, 14.0, -30.0], [0.0; 3], 50.0, (960, 540), 21);
	let points = [
		([429, 263], [68.125, 67.6875, 69.625]),
		([480, 252], [168.0, 30.0, 30.0]),
		([652, 221], [173.125, 172.125, 175.0]),
		([308, 221], [173.125, 172.0, 175.0]),
		([480, 372], [173.375, 172.3125, 175.0]),
		([600, 232], [173.1875, 172.125, 175.0]),
	];
	ABOVE.shows(&points);
	ALONG.shows(&points);
}

/// The third cascade, held out from the first two that set SUN_CASTER_REACH. A grid of 5-stud cubes at different
/// distances up the sun from their spots on the floor. The spots 12 and 24 studs either side of the projected
/// limit, in order from near to far. Studio 0.751.0.7511587, quality 21, studio-automation far-parts/20261221-214051
/// (plane3), two takes identical. Needs Roblox's default sky from an install.
#[test]
fn the_third_map_stops_casting_from_distant_cubes_as_recorded() {
	static GRID: Shot = Shot::installed_at("far-parts-plane3", [0.0, 155.0, -0.01], [0.0; 3], 50.0, (960, 540), 21);
	GRID.shows(&[
		([346, 203], [71.125, 70.125, 72.1875]),
		([547, 304], [71.125, 70.0625, 72.125]),
		([346, 337], [175.0, 174.0, 177.0]),
		([547, 203], [176.625, 175.5625, 178.0]),
	]);
}

/// The brighter side of both objects switches at dusk. Studio 0.751.0.7511587, level 21, studio-automation
/// light-measure (lm-07 and lm-11, 2026-12-21). Both takes gave the same +X minus -X mean RGB levels
/// on the box and ball respectively: -42.93 and -36.56 at 19.14, +38.65 and +38.84 at 19.32.
/// With the offline sky check only the side, using the recording's three-level minimum contrast.
#[test]
fn the_box_and_ball_change_lit_sides_at_dusk() {
	let parts = [
		PartSpec { shape: Some(0), cframe: Affine3A::from_translation(Vec3::Y * 4.0), size: Vec3::splat(6.0), color: [204; 3], ..Default::default() },
		PartSpec { cframe: Affine3A::from_rotation_translation(glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_4), -Vec3::Y * 4.0), size: Vec3::new(5.0, 4.0, 5.0), color: [204; 3], ..Default::default() },
	];
	// The client kept the centre 640 x 360 of a 644 x 404 view, with 45 degrees across the kept height.
	let focal = 180.0 / std::f64::consts::FRAC_PI_8.tan();
	let fov = (2.0 * (202.0 / focal).atan()).to_degrees() as f32;
	let camera = CameraSpec::LookAt { eye: [0.0, 0.0, 24.0], target: [0.0; 3], fov };
	let view = ViewRequest { width: 644, height: 404, camera, quality: Some(21), gui_scale: Some(1.5), ..Default::default() };
	let views = Views::new();
	let _one = one_at_a_time();
	for (clock, sign) in [(19.14f32, -1.0), (19.32, 1.0)] {
		let properties: [(&str, Variant); 9] = [
			("ClockTime", clock.into()),
			("GeographicLatitude", 38.0f32.into()),
			("Brightness", 2.0f32.into()),
			("Ambient", Color3::new(0.25, 0.25, 0.25).into()),
			("OutdoorAmbient", Color3::new(0.5, 0.5, 0.5).into()),
			("EnvironmentDiffuseScale", 1.0f32.into()),
			("EnvironmentSpecularScale", 1.0f32.into()),
			("GlobalShadows", true.into()),
			("ShadowSoftness", 0.2f32.into()),
		];
		let scene = super::docs_light_tests::scene(&parts, &properties, vec![]);
		let pixels = views.draw(&scene, &view);
		let level = |x: usize, y: usize| f64::from(pixels[y * 644 + x].iter().sum::<f32>()) / 3.0;
		let mut sums = [0.0f64; 2];
		let mut counts = [0; 2];
		// From +Z, the right half looks towards +X. Pair each pixel centre with its reflection about x = 322.
		for y in 22..382 {
			let v = (202.0 - (y as f64 + 0.5)) / focal;
			for x in 322..642 {
				let u = (x as f64 + 0.5 - 322.0) / focal;
				let delta = || level(x, y) - level(643 - x, y);
				// Ray (u,v,-1) meets the turned box at x + z = 2.5 sqrt(2). Stay inside the face.
				let depth = (24.0 - 2.5 * std::f64::consts::SQRT_2) / (1.0 - u);
				if u * depth > 0.5 && u * depth < 2.8 && (v * depth + 4.0).abs() < 1.4 {
					sums[0] += delta();
					counts[0] += 1;
				}
				// Near intersection with the ball. Read the same band of normals on either side.
				let a = 1.0 + u * u + v * v;
				let b = 24.0 + 4.0 * v;
				let disc = b * b - a * (24.0 * 24.0 + 4.0 * 4.0 - 3.0 * 3.0);
				if disc > 0.0 {
					let depth = (b - disc.sqrt()) / a;
					let nx = u * depth / 3.0;
					let ny = (v * depth - 4.0) / 3.0;
					if nx > 0.4 && nx < 0.75 && ny.abs() < 0.25 {
						sums[1] += delta();
						counts[1] += 1;
					}
				}
			}
		}
		assert_eq!(counts, [2320, 584]);
		for (i, object) in ["box", "ball"].iter().enumerate() {
			let contrast = sums[i] / f64::from(counts[i]);
			assert!(sign * contrast >= 3.0, "{clock} o'clock, {object}: +X minus -X was {contrast}, expected sign {sign}");
		}
	}
}

/// A small red ball at the edge of a spot light's cone, 48 pixels of it where two of its facets meet: the light there is what the
/// facets' covered parts take, not what each takes at the pixel's middle (mesh.wgsl `covered_position`), which is 4 to 6 of 255 more.
/// The scene board's lights/spot-shadows-False (our own automation tool, both takes the same): red, column, row.
#[test]
fn a_facet_takes_a_spot_light_where_it_covers_the_pixel_as_recorded() {
	let grey = [163; 3];
	let parts = [
		PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::Y * -0.5), size: Vec3::new(64.0, 1.0, 64.0), color: [204; 3], ..Default::default() },
		PartSpec { cframe: Affine3A::from_translation(Vec3::new(1.5, 1.5, -1.0)), size: Vec3::new(1.0, 3.0, 1.0), color: grey, ..Default::default() },
		PartSpec { shape: Some(0), cframe: Affine3A::from_translation(Vec3::new(-2.0, 0.75, 1.0)), size: Vec3::splat(1.5), color: [230, 77, 51], ..Default::default() },
		PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, -4.0)), size: Vec3::new(8.0, 4.0, 0.5), color: [128, 153, 230], ..Default::default() },
	];
	let light = Light { class: "SpotLight", at: Vec3::new(0.0, 5.0, 2.0), brightness: 3.0, range: 14.0, color: WHITE, shadows: false, angle: Some(60.0) };
	// (at the cone's edge the recording's faint light from round about is up to 5 of 255)
	let around: [(&str, Variant); 5] = [
		("Ambient", Color3::new(0.02, 0.02, 0.02).into()),
		("OutdoorAmbient", Color3::new(0.05, 0.05, 0.06).into()),
		("Brightness", 0.0f32.into()),
		("EnvironmentDiffuseScale", 1.0f32.into()),
		("EnvironmentSpecularScale", 1.0f32.into()),
	];
	let scene = night_with(&parts, &[light], &around);
	let camera = CameraSpec::LookAt { eye: [7.0, 6.0, 9.0], target: [0.0, 1.0, 0.0], fov: 55.0 };
	let view = ViewRequest { width: 640, height: 360, camera, background: Background::Color([0.0; 3]), quality: Some(21), ..Default::default() };
	let views = Views::new();
	let _one = one_at_a_time();
	let pixels = views.draw(&scene, &view);
	let recorded: [(usize, usize, u8); 48] = [
		(264, 167, 27), (268, 167, 25), (260, 168, 34), (261, 168, 37), (264, 168, 45), (268, 168, 48), (269, 168, 42), (272, 168, 25),
		(262, 169, 62), (265, 169, 68), (266, 169, 68), (269, 169, 62), (271, 169, 48), (273, 169, 36), (275, 169, 16), (267, 170, 82),
		(269, 170, 78), (273, 170, 56), (256, 171, 54), (257, 171, 61), (262, 171, 103), (263, 171, 104), (264, 171, 106), (267, 171, 101),
		(271, 171, 86), (252, 172, 29), (256, 172, 67), (260, 172, 108), (263, 172, 124), (266, 172, 119), (251, 173, 30), (256, 173, 80),
		(271, 173, 114), (278, 173, 34), (254, 174, 72), (256, 174, 92), (261, 174, 144), (274, 174, 102), (276, 174, 80), (254, 175, 80),
		(251, 176, 56), (277, 176, 85), (250, 177, 54), (252, 177, 77), (255, 177, 106), (249, 179, 52), (253, 179, 97), (250, 181, 71),
	];
	let off: Vec<f32> = recorded.iter().map(|&(x, y, red)| pixels[y * 640 + x][0] - f32::from(red)).collect();
	let mean = off.iter().sum::<f32>() / off.len() as f32;
	let most = off.iter().fold(0.0f32, |most, off| most.max(off.abs()));
	assert!(mean.abs() < 1.0 && most <= 2.0, "red is {mean} of 255 off on average and {most} at most: {off:?}");
}

/// A lamp before a grey wall at z = 0, with a row of four black boards between them, and the levels recorded along the row.
struct EdgeRow {
	/// The camera's distance from the wall, straight before its middle, and its vertical field of view.
	camera: (f32, f32),
	/// None for a PointLight.
	angle: Option<f32>,
	range: f32,
	at: Vec3,
	/// The boards' distance from the lamp.
	near: f32,
	/// Whether the row runs upwards, instead of to the right.
	upright: bool,
	/// The row's place and the boards' width across it: tangents seen from the lamp, as `boards` are along it.
	row: f32,
	width: f32,
	boards: [[f32; 2]; 4],
	/// The picture's column of an upright row, or the picture's row of a level one.
	line: usize,
	/// Pixels along the row, and the mean level of the eight pixels across the row there.
	levels: &'static [(usize, f32)],
}

/// The shadow edges of lamps on a wall lie where the texels of their shadow maps put them, as wide as recorded: faces of 128, 256
/// or 384 texels by the lamp's size on the picture, over 93 degrees of a PointLight's face or the whole Angle of a SpotLight, from
/// a place rounded to whole texels, blurred by a Gaussian of a set number of texels (mod.rs `ShadowLight`). Recordings (our own
/// automation tool): 3d-light/lane-point-shadow-texels-020/2026-12-23-144703-1625c3, lane-point-shadow-texels-035/
/// 2026-12-23-150407-1c514a, lane-point-shadow-texels-080/2026-12-23-170430-e0ff29 and lane-spot-shadow-texels-160/
/// 2026-12-23-145635-ffb235.
#[test]
fn a_lamps_shadow_edges_lie_on_its_maps_texels_as_recorded() {
	let rows = [
		// 128 texels
		EdgeRow {
			camera: (227.279, 45.0),
			angle: None,
			range: 18.0,
			at: Vec3::new(80.0, 40.0, 10.0),
			near: 2.0,
			upright: true,
			row: 0.0,
			width: 0.34,
			boards: [[-0.90249, -0.67146], [-0.47087, -0.25935], [0.25835, 0.45046], [0.66703, 0.8694]],
			line: 2128,
			levels: &[
				(388, 134.0), (389, 117.5), (390, 93.0), (391, 56.0), (408, 60.0), (409, 101.2), (410, 129.0), (411, 148.0), (423, 157.4), (424, 144.8),
				(425, 122.4), (426, 86.0), (442, 70.0), (443, 114.5), (444, 142.9), (445, 162.1), (484, 171.6), (485, 157.6), (486, 133.9), (487, 94.0),
				(504, 52.9), (506, 132.1), (508, 163.6), (519, 158.5), (521, 127.1), (523, 52.2), (543, 70.0), (544, 102.5), (545, 122.2), (546, 134.0),
			],
		},
		// 256 texels
		EdgeRow {
			camera: (134.16, 45.0),
			angle: None,
			range: 18.0,
			at: Vec3::new(64.0, 24.0, 10.0),
			near: 2.0,
			upright: true,
			row: 0.0,
			width: 0.34,
			boards: [[-0.85635, -0.66066], [-0.42534, -0.24268], [0.2598, 0.47731], [0.64461, 0.86908]],
			line: 2372,
			levels: &[
				(329, 140.6), (331, 117.5), (333, 66.5), (365, 51.2), (367, 116.4), (369, 149.8), (387, 156.2), (389, 127.0), (391, 64.0), (420, 49.5),
				(422, 124.0), (424, 160.1), (491, 171.2), (493, 146.6), (495, 87.4), (521, 58.0), (523, 126.4), (525, 159.1), (552, 157.4), (554, 135.0),
				(556, 82.0), (584, 68.0), (586, 120.1), (588, 143.0),
			],
		},
		// 384 texels
		EdgeRow {
			camera: (64.32, 45.0),
			angle: None,
			range: 18.0,
			at: Vec3::new(19.0, 0.0, 10.0),
			near: 2.0,
			upright: true,
			row: 0.0,
			width: 0.34,
			boards: [[-0.88446, -0.63876], [-0.43312, -0.28277], [0.28091, 0.43416], [0.64272, 0.90795]],
			line: 2016,
			levels: &[
				(529, 134.4), (531, 121.0), (533, 98.5), (535, 64.1), (613, 65.1), (615, 105.4), (617, 133.0), (619, 149.9), (672, 163.0), (674, 150.1),
				(676, 128.0), (678, 93.0), (723, 73.2), (725, 118.2), (727, 147.8), (729, 165.0), (889, 171.0), (891, 157.8), (893, 134.6), (895, 97.8),
				(940, 70.0), (942, 112.8), (944, 140.6), (946, 157.0), (997, 157.1), (999, 146.0), (1001, 125.1), (1003, 93.4), (1077, 60.0), (1079, 95.9),
				(1081, 120.9), (1083, 136.0),
			],
		},
		// 384 texels of a wide cone
		EdgeRow {
			camera: (90.741, 20.0),
			angle: Some(120.0),
			range: 33.7583,
			at: Vec3::new(-17.7778, 6.716, 4.7262),
			near: 0.9452,
			upright: false,
			row: 0.34641,
			width: 0.519_615,
			boards: [[-1.329199, -0.931623], [-0.622403, -0.232318], [0.167904, 0.586108], [0.917157, 1.302356]],
			line: 385,
			levels: &[
				(318, 13.9), (321, 25.1), (324, 35.8), (327, 44.0), (382, 79.5), (385, 72.8), (388, 58.4), (391, 37.8), (483, 43.5), (486, 85.8),
				(489, 116.6), (492, 135.2), (572, 149.2), (575, 136.4), (578, 112.8), (581, 75.5), (677, 23.4), (680, 50.1), (683, 71.1), (686, 83.5),
				(749, 47.2), (752, 39.9), (755, 29.2), (758, 16.6),
			],
		},
		// 384 texels of a narrow one
		EdgeRow {
			camera: (90.741, 20.0),
			angle: Some(30.0),
			range: 59.5605,
			at: Vec3::new(18.963, -8.6914, 19.655),
			near: 3.931,
			upright: true,
			row: 0.05359,
			width: 0.080_385,
			boards: [[-0.201136, -0.148287], [-0.095316, -0.033691], [0.030661, 0.081181], [0.13966, 0.213604]],
			line: 2453,
			levels: &[
				(1031, 27.9), (1034, 24.4), (1037, 16.2), (1109, 38.6), (1112, 83.8), (1115, 114.2), (1163, 154.8), (1166, 135.4), (1169, 94.2), (1217, 60.4),
				(1220, 126.0), (1223, 160.4), (1277, 169.6), (1280, 147.5), (1283, 102.2), (1342, 47.8), (1345, 102.5), (1348, 133.4), (1391, 111.0),
				(1394, 88.6), (1397, 52.4), (1447, 9.0), (1450, 24.5), (1453, 36.0), (1456, 40.5),
			],
		},
	];
	let views = Views::new();
	for EdgeRow { camera: (eye, fov), angle, range, at, near, upright, row, width, boards, line, levels } in rows {
		let mut model = ModelBuilder::new("Recorded");
		model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::Z * -0.5), size: Vec3::new(400.0, 240.0, 1.0), color: [204; 3], material: 272, ..Default::default() });
		// from along and across the row to the wall's X and Y
		let turn = |along: f32, across: f32, depth: f32| if upright { Vec3::new(across, along, depth) } else { Vec3::new(along, across, depth) };
		for [from, to] in boards {
			let size = turn((to - from) * near, width * near, 0.01);
			let place = at + turn((from + to) / 2.0 * near, row * near, -near - 0.005);
			model.part(&PartSpec { name: "Board".into(), cframe: Affine3A::from_translation(place), size, color: [0; 3], material: 272, ..Default::default() });
		}
		let holder = model.part(&PartSpec { name: "Holder".into(), cframe: Affine3A::from_translation(at), size: Vec3::splat(0.05), transparency: 1.0, cast_shadow: false, ..Default::default() });
		let mut light = InstanceBuilder::new(if angle.is_some() { "SpotLight" } else { "PointLight" }).with_property("Range", range).with_property("Brightness", 0.7f32).with_property("Shadows", true);
		if let Some(angle) = angle {
			// Enum.NormalId.Front
			light = light.with_property("Angle", angle).with_property("Face", Enum::from_u32(5));
		}
		model.child(holder, light);
		let root = model.dom.root_ref();
		model.child(root, lighting(&[("ClockTime", 0.0f32.into()), ("GlobalShadows", true.into())], vec![]));
		let scene = crate::scene::extract::extract(&model.into_document());
		let camera = CameraSpec::LookAt { eye: [0.0, 0.0, eye], target: [0.0; 3], fov };
		let view = ViewRequest { width: VIEW.0, height: VIEW.1, camera, background: Background::Color([0.0; 3]), quality: Some(21), ..Default::default() };
		let one = one_at_a_time();
		let pixels = views.draw(&scene, &view);
		drop(one);
		let across = |along: usize| {
			let pixel = |other: usize| if upright { along * VIEW.0 as usize + other } else { other * VIEW.0 as usize + along };
			(line - 3..line + 5).map(|other| pixels[pixel(other)][0]).sum::<f32>() / 8.0
		};
		let off: Vec<f32> = levels.iter().map(|&(along, level)| across(along) - level).collect();
		let mean = off.iter().map(|off| off.abs()).sum::<f32>() / off.len() as f32;
		let most = off.iter().fold(0.0f32, |most, off| most.max(off.abs()));
		// (an edge a tenth of a pixel off is 4 levels off)
		assert!(mean <= 1.5 && most <= 4.0, "{angle:?}, {range}: {mean} of 255 off on average and {most} at most: {off:?}");
	}
}

/// A wall the setting sun shines nearly along (ClockTime 18.2) shows no shadow of its own: the blur of its sun shadow map takes
/// texels past the map's far side, and with those left empty a dark streak of up to 3.5 levels ran down the wall. The scene
/// board's banding/fuzz-03 (our own automation tool, both takes): the wall's level, the mean of its three channels, is the same
/// all along each of three rows of the picture. (The level itself hangs on the sky, which a test has no pictures of.)
#[test]
fn a_wall_along_the_suns_rays_shows_no_streak_as_recorded() {
	let mut model = ModelBuilder::new("Recorded");
	model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 6.0, -3.0)), size: Vec3::new(80.0, 40.0, 1.0), color: [135, 163, 168], material: 272, ..Default::default() });
	let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(-1.07, 9.13, 5.0)), size: Vec3::splat(0.2), transparency: 1.0, ..Default::default() });
	// Enum.NormalId.Front
	let light = InstanceBuilder::new("SurfaceLight").with_property("Range", 36.8f32).with_property("Brightness", 1.0f32).with_property("Color", Color3::new(0.43, 0.76, 0.94)).with_property("Angle", 45.4f32).with_property("Face", Enum::from_u32(5));
	model.child(holder, light);
	let root = model.dom.root_ref();
	// (what the board sets before every scene, then this one's own two)
	let grey = |share: f32| Variant::from(Color3::new(share, share, share));
	let sunset: [(&str, Variant); 9] = [
		("Ambient", grey(0.25)),
		("OutdoorAmbient", grey(0.5)),
		("Brightness", 2.0f32.into()),
		("GeographicLatitude", 38.0f32.into()),
		("EnvironmentDiffuseScale", 1.0f32.into()),
		("EnvironmentSpecularScale", 1.0f32.into()),
		("GlobalShadows", true.into()),
		("ClockTime", 18.2f32.into()),
		("ExposureCompensation", 0.66f32.into()),
	];
	model.child(root, lighting(&sunset, vec![]));
	let scene = crate::scene::extract::extract(&model.into_document());
	// the board's picture is the middle 640 x 360 of this one, 70 degrees high
	let camera = CameraSpec::LookAt { eye: [0.0, 6.0, 25.0], target: [0.0, 6.0, -3.0], fov: 76.3197 };
	let view = ViewRequest { width: 644, height: 404, camera, quality: Some(21), ..Default::default() };
	let views = Views::new();
	let _one = one_at_a_time();
	let pixels = views.draw(&scene, &view);
	for (row, recorded) in [(120, 110.1f32), (150, 109.2), (180, 108.6)] {
		let levels: Vec<f32> = (540..600).map(|column| pixels[(row + 22) * 644 + column + 2].iter().take(3).sum::<f32>() / 3.0).collect();
		let mean = levels.iter().sum::<f32>() / levels.len() as f32;
		assert!((mean - recorded).abs() < 5.0, "row {row}: {mean} of 255, recorded {recorded}");
		assert!(levels.iter().all(|level| (level - mean).abs() < 1.2), "row {row} is not even: {levels:?}");
	}
}

/// The rim of a plate under its own SurfaceLight on top: where a side of the plate covers most of a pixel, its first 0.01 studs
/// are lit as whole as the face is, and the pixel reads the face's own level. The scene board's lights/surface-face-Top
/// (our own automation tool, both takes the same): column and row, 227 to 231 of 255 each, where r-object had left them dark.
#[test]
fn a_surface_light_lights_the_rim_round_its_face_as_recorded() {
	let mut model = ModelBuilder::new("Recorded");
	let plate = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::Y * 3.0), size: Vec3::new(3.0, 0.4, 3.0), color: [163; 3], ..Default::default() });
	// Enum.NormalId.Top
	let light = InstanceBuilder::new("SurfaceLight").with_property("Range", 12.0f32).with_property("Brightness", 3.0f32).with_property("Angle", 90.0f32).with_property("Face", Enum::from_u32(1));
	model.child(plate, light);
	let root = model.dom.root_ref();
	model.child(root, lighting(&[("ClockTime", 0.0f32.into()), ("Brightness", 0.0f32.into())], vec![]));
	let scene = crate::scene::extract::extract(&model.into_document());
	let camera = CameraSpec::LookAt { eye: [7.0, 6.0, 9.0], target: [0.0, 1.0, 0.0], fov: 55.0 };
	let view = ViewRequest { width: 640, height: 360, camera, background: Background::Color([0.0; 3]), quality: Some(21), ..Default::default() };
	let views = Views::new();
	let _one = one_at_a_time();
	let pixels = views.draw(&scene, &view);
	let rim = [(262, 123), (271, 125), (280, 127), (289, 129), (298, 131), (307, 133), (316, 135), (325, 137), (333, 136), (341, 133), (349, 130), (354, 128), (362, 125), (367, 123)];
	let dark: Vec<_> = rim.iter().map(|&(x, y)| (x, y, pixels[y * 640 + x][0])).filter(|&(_, _, red)| (red - 231.0).abs() > 2.0).collect();
	assert!(dark.is_empty(), "not lit as the face is: {dark:?}");
}

/// A plate 0.4 studs thick with a SurfaceLight on the face that looks `ahead` from `at`, `size` studs wide and high, on the plane z = 0.
struct OwnFace {
	at: [f32; 2],
	ahead: [f32; 3],
	size: [f32; 2],
	grey: u8,
	brightness: f32,
	/// The face's middle in Studio at EnvironmentSpecularScale 0 and 1.
	shows: [[f32; 3]; 2],
}

/// Seen 10 degrees from straight ahead but for the second (0), the third (20) and the last (25).
const OWN_FACES: [OwnFace; 7] = [
	OwnFace { at: [-12.5, 0.5], ahead: [0.469419, -0.018777, 0.882776], size: [6.0, 4.0], grey: 180, brightness: 0.5, shows: [[151.0; 3], [99.875; 3]] },
	OwnFace { at: [-2.7, -0.8], ahead: [0.166196, 0.049243, 0.984863], size: [0.3, 0.3], grey: 180, brightness: 0.5, shows: [[171.0; 3], [104.5; 3]] },
	OwnFace { at: [-2.7, 1.8], ahead: [-0.123491, 0.082327, 0.988925], size: [0.3, 0.3], grey: 180, brightness: 0.5, shows: [[141.0; 3], [108.0; 3]] },
	OwnFace { at: [6.0, 0.5], ahead: [-0.18368, -0.015307, 0.982867], size: [3.0, 3.0], grey: 0, brightness: 4.0, shows: [[194.1875; 3]; 2] },
	OwnFace { at: [-13.0, -6.3], ahead: [0.477915, 0.231605, 0.847323], size: [3.0, 3.0], grey: 255, brightness: 0.5, shows: [[193.0; 3], [132.3125; 3]] },
	OwnFace { at: [-6.5, -6.3], ahead: [0.239687, 0.232312, 0.942646], size: [3.0, 3.0], grey: 180, brightness: 2.0, shows: [[234.0; 3], [201.0; 3]] },
	OwnFace { at: [13.0, -6.3], ahead: [-0.26428, 0.128074, 0.955904], size: [3.0, 3.0], grey: 180, brightness: 0.5, shows: [[138.0; 3], [112.0; 3]] },
];

fn own_faces(specular_scale: f32) -> Scene {
	let mut model = ModelBuilder::new("Recorded");
	for &OwnFace { at: [x, y], ahead, size: [width, height], grey, brightness, .. } in &OWN_FACES {
		let ahead = Vec3::from(ahead).normalize();
		let right = ahead.cross(Vec3::Y).normalize();
		// (a part's Front looks along its -Z)
		let axes = glam::Mat3::from_cols(right, right.cross(ahead), -ahead);
		let cframe = Affine3A::from_mat3_translation(axes, Vec3::new(x, y, 0.0) - ahead * 0.2);
		let plate = model.part(&PartSpec { cframe, size: Vec3::new(width, height, 0.4), color: [grey; 3], cast_shadow: false, ..Default::default() });
		// Enum.NormalId.Front
		let light = InstanceBuilder::new("SurfaceLight").with_property("Range", 6.0f32).with_property("Brightness", brightness).with_property("Angle", 60.0f32).with_property("Face", Enum::from_u32(5));
		model.child(plate, light);
	}
	let black = Variant::from(Color3::new(0.0, 0.0, 0.0));
	let night: [(&str, Variant); 6] = [("ClockTime", 0.0f32.into()), ("Brightness", 0.0f32.into()), ("Ambient", black.clone()), ("OutdoorAmbient", black), ("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", specular_scale.into())];
	let root = model.dom.root_ref();
	model.child(root, lighting(&night, vec![]));
	crate::scene::extract::extract(&model.into_document())
}

/// A SurfaceLight lights its own face from straight behind: with a highlight that the angle of view alone sets, on a black plate as on a
/// white one, and at EnvironmentSpecularScale 1 with a diffuse part that loses that much more to Fresnel the more squarely the face is
/// seen (mesh.wgsl `behind_lobe`). With no highlight there the first would show 131 of 255 at scale 0, the one
/// before the last 224 and the black one 0.
#[test]
fn a_surface_light_shines_on_its_own_face_as_recorded() {
	const EYE: Vec3 = Vec3::new(0.0, 0.0, 16.0);
	static SCALE_0: Recorded = Recorded::new(EYE, Vec3::ZERO, 64.0, || own_faces(0.0));
	static SCALE_1: Recorded = Recorded::new(EYE, Vec3::ZERO, 64.0, || own_faces(1.0));
	for (recorded, scale) in [(&SCALE_0, 0), (&SCALE_1, 1)] {
		let points: Vec<_> = OWN_FACES.iter().map(|face| ([face.at[0], face.at[1], 0.0], face.shows[scale])).collect();
		assert_recorded_at(recorded, &points);
	}
}

/// The shadow edges of a block under a SurfaceLight lie where a map of 384 texels over the light's own cone puts them, seen from
/// the cone's apex behind the face, that place rounded to whole texels, and are as wide as recorded (mod.rs `ShadowLight`). The
/// scene board's pairs/single-light-night-surface (our own automation tool, sim-53d9d2c, both takes the same): column, row and green level of
/// 64 pixels of the floor, evenly among those where a tenth to nine tenths of the light are left.
#[test]
fn a_surface_lights_shadow_edges_lie_on_its_maps_texels_as_recorded() {
	let mut model = ModelBuilder::new("Recorded");
	let turned = Affine3A::from_translation(Vec3::Y * 1.5) * Affine3A::from_rotation_y(20.0f32.to_radians());
	for part in [
		PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::Y * -0.5), size: Vec3::new(256.0, 1.0, 256.0), color: [163; 3], material: 272, ..Default::default() },
		PartSpec { cframe: turned, size: Vec3::splat(3.0), color: [217, 89, 38], material: 272, ..Default::default() },
		PartSpec { cframe: Affine3A::from_translation(Vec3::new(-4.2, 1.5, -1.8)), size: Vec3::splat(3.0), color: [242; 3], material: 272, ..Default::default() },
	] {
		model.part(&part);
	}
	let holder = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(1.8, 6.6, 2.4)), size: Vec3::new(1.8, 0.2, 1.8), transparency: 1.0, ..Default::default() });
	let light = InstanceBuilder::new("SurfaceLight")
		.with_property("Range", 15.0f32)
		.with_property("Brightness", 2.0f32)
		.with_property("Shadows", true)
		.with_property("Angle", 90.0f32)
		// Enum.NormalId.Bottom
		.with_property("Face", Enum::from_u32(4));
	model.child(holder, light);
	let around: [(&str, Variant); 6] = [
		("ClockTime", 0.0f32.into()),
		("Brightness", 0.0f32.into()),
		("Ambient", Color3::new(0.03, 0.03, 0.04).into()),
		("OutdoorAmbient", Color3::new(0.05, 0.05, 0.07).into()),
		("EnvironmentDiffuseScale", 1.0f32.into()),
		("EnvironmentSpecularScale", 1.0f32.into()),
	];
	let root = model.dom.root_ref();
	model.child(root, lighting(&around, vec![]));
	let scene = crate::scene::extract::extract(&model.into_document());
	let camera = CameraSpec::LookAt { eye: [4.8, 3.9, 6.6], target: [-0.9, 1.35, 0.0], fov: 50.0 };
	let view = ViewRequest { width: 640, height: 360, camera, background: Background::Color([0.0; 3]), quality: Some(21), ..Default::default() };
	let views = Views::new();
	let _one = one_at_a_time();
	let pixels = views.draw(&scene, &view);
	let recorded: [(usize, usize, u8); 64] = [
		(255, 209, 67), (250, 213, 47), (444, 215, 46), (444, 217, 58), (443, 219, 41), (444, 221, 90), (233, 224, 55), (230, 226, 48),
		(227, 228, 55), (222, 231, 89), (442, 232, 133), (441, 234, 127), (226, 236, 57), (226, 238, 138), (439, 239, 70), (440, 241, 137),
		(234, 243, 100), (236, 245, 158), (438, 246, 137), (240, 248, 163), (438, 249, 121), (245, 251, 131), (437, 252, 137), (247, 254, 179),
		(435, 255, 64), (253, 257, 168), (437, 258, 166), (257, 260, 184), (268, 260, 30), (269, 261, 31), (273, 262, 27), (276, 263, 28),
		(435, 263, 137), (291, 264, 31), (292, 265, 27), (295, 266, 30), (298, 267, 26), (302, 268, 25), (313, 268, 29), (433, 269, 117),
		(323, 270, 30), (321, 271, 28), (322, 272, 26), (429, 272, 71), (339, 273, 30), (336, 274, 30), (339, 275, 26), (427, 275, 172),
		(350, 276, 29), (350, 277, 27), (422, 277, 169), (359, 278, 31), (361, 279, 29), (364, 280, 29), (417, 280, 68), (375, 281, 32),
		(376, 282, 33), (386, 282, 35), (385, 283, 32), (388, 284, 35), (391, 285, 32), (411, 285, 101), (408, 286, 138), (408, 287, 192),
	];
	let off: Vec<f32> = recorded.iter().map(|&(x, y, green)| pixels[y * 640 + x][1] - f32::from(green)).collect();
	let mean = off.iter().map(|off| off.abs()).sum::<f32>() / off.len() as f32;
	let most = off.iter().fold(0.0f32, |most, off| most.max(off.abs()));
	// (where most is lost the next pixels are 70 to 80 apart: 12 is a sixth of a pixel; the old map, wider and softer, was 11
	// off on average and 53 at most)
	assert!(mean < 2.5 && most < 12.0, "{mean} of 255 off on average and {most} at most: {off:?}");
}

/// A black SmoothPlastic ball in a closed black box, 96 x 48 x 96 studs inside, with no light but what it reflects, 16 times as bright.
/// (The recording has five more balls beside it, of materials with textures, which no reflection shows.)
fn ball_indoors() -> Scene {
	let mut model = ModelBuilder::new("Recorded");
	let walls: [([f32; 3], [f32; 3]); 6] = [
		([112.0, 8.0, 112.0], [0.0, -4.0, 0.0]),
		([112.0, 8.0, 112.0], [0.0, 52.0, 0.0]),
		([8.0, 48.0, 112.0], [-52.0, 24.0, 0.0]),
		([8.0, 48.0, 112.0], [52.0, 24.0, 0.0]),
		([96.0, 48.0, 8.0], [0.0, 24.0, -52.0]),
		([96.0, 48.0, 8.0], [0.0, 24.0, 52.0]),
	];
	for (size, at) in walls {
		model.part(&PartSpec { cframe: Affine3A::from_translation(at.into()), size: size.into(), color: [0; 3], ..Default::default() });
	}
	model.part(&PartSpec { shape: Some(0), cframe: Affine3A::from_translation(Vec3::new(11.5, 29.75, 0.0)), size: Vec3::splat(11.0), color: [0; 3], ..Default::default() });
	let black = || Variant::from(Color3::new(0.0, 0.0, 0.0));
	let properties = [
		("ClockTime", Variant::from(0.0f32)),
		("GeographicLatitude", 0.0f32.into()),
		("Brightness", 0.0f32.into()),
		("Ambient", black()),
		("OutdoorAmbient", black()),
		("EnvironmentDiffuseScale", 0.0f32.into()),
		("EnvironmentSpecularScale", 1.0f32.into()),
		("ExposureCompensation", 4.0f32.into()),
		("GlobalShadows", true.into()),
		("ShadowSoftness", 0.2f32.into()),
	];
	let root = model.dom.root_ref();
	model.child(root, lighting(&properties, vec![]));
	crate::scene::extract::extract(&model.into_document())
}

static BALL_INDOORS: Recorded = Recorded::new(Vec3::new(0.0, 24.0, 44.0), Vec3::new(0.0, 24.0, 0.0), 50.0, ball_indoors);

/// What a closed-off place shows in a black SmoothPlastic ball: a room of its own by the direction mirrored
/// (mesh.wgsl `closed_room`), where one grey drew every point of the ball alike. Points: three rows of three, 0.45 of the
/// radius apart. Recording: 3d-light/lane-indoor-reflection-materials/2026-12-23-121907-cdf2d4 (studio-automation).
#[test]
fn a_smooth_plastic_ball_indoors_mirrors_a_room_as_recorded() {
	assert_recorded_at(
		&BALL_INDOORS,
		&[
			([9.02, 32.22, 4.24], [31.4375, 31.125, 29.1875]),
			([11.5, 32.22, 4.91], [33.6875, 33.1875, 31.0625]),
			([13.98, 32.22, 4.24], [38.9375, 37.375, 33.625]),
			([9.02, 29.75, 4.91], [23.5, 22.5, 20.9375]),
			([11.5, 29.75, 5.5], [28.875, 28.0, 26.0]),
			([13.98, 29.75, 4.91], [22.0, 21.0, 19.0]),
			([9.02, 27.28, 4.24], [13.8125, 12.25, 11.0]),
			([11.5, 27.28, 4.91], [14.875, 14.0, 12.0]),
			([13.98, 27.28, 4.24], [22.5, 21.0625, 19.5]),
		],
	);
}

/// A recorded pole: its place (x, z), its size (x, z), and its shadow's two edges across the shadow, from the pole's middle (studs), at
/// ShadowSoftness 0.
type Pole = ([f32; 2], [f32; 2], [f32; 2]);

/// Eight of a field of poles under the sun alone (ClockTime 16.5), seen straight down from so high that their shadows lie in one of the sun's maps.
struct PoleField {
	map: usize,
	/// The camera's height, the poles', the floor's side and the map's texel (studs)
	height: f32,
	tall: f32,
	floor: f32,
	texel: f32,
	poles: [Pole; 8],
}

/// The fields in the client's second, third and fourth map (studio-automation 3d-light/lane-sun-map-2-hard, -3-hard and -4-hard). Each edge is
/// where the floor half way along the shadow shows half the open floor's level.
const POLE_FIELDS: [PoleField; 3] = [
	PoleField {
		map: 2,
		height: 60.0,
		tall: 5.0,
		floor: 200.0,
		texel: 0.1115,
		poles: [
			([-21.938, -30.42], [0.629, 0.666], [-0.477, 0.415]),
			([-21.671, -6.002], [0.607, 1.376], [-0.772, 0.678]),
			([-21.883, 18.008], [0.587, 1.213], [-0.652, 0.686]),
			([-6.597, -25.56], [0.634, 0.875], [-0.489, 0.514]),
			([-7.034, -1.618], [0.429, 0.586], [-0.356, 0.313]),
			([-7.007, 22.496], [0.639, 0.946], [-0.513, 0.490]),
			([7.765, -25.586], [0.667, 1.122], [-0.657, 0.569]),
			([8.118, -1.41], [0.77, 0.602], [-0.404, 0.371]),
		],
	},
	PoleField {
		map: 3,
		height: 150.0,
		tall: 13.0,
		floor: 420.0,
		texel: 0.2601,
		poles: [
			([-56.417, -93.344], [1.088, 1.166], [-0.798, 0.750]),
			([-56.622, -24.278], [1.744, 1.802], [-1.205, 1.136]),
			([-58.359, 46.392], [1.807, 3.263], [-1.943, 1.698]),
			([-17.135, -75.734], [1.275, 2.072], [-1.298, 1.043]),
			([-19.118, -5.887], [1.097, 3.696], [-1.966, 1.922]),
			([-18.346, 66.163], [0.988, 2.454], [-1.353, 1.261]),
			([20.203, -57.567], [1.301, 3.583], [-2.069, 1.819]),
			([20.629, 14.318], [1.217, 2.44], [-1.455, 1.393]),
		],
	},
	PoleField {
		map: 4,
		height: 330.0,
		tall: 32.5,
		floor: 900.0,
		texel: 0.5573,
		poles: [
			([-140.386, -195.178], [3.718, 8.79], [-5.066, 4.408]),
			([-145.01, -39.313], [4.455, 7.452], [-4.519, 3.813]),
			([-144.706, 117.046], [3.971, 8.163], [-4.686, 4.175]),
			([-43.41, -167.977], [4.591, 9.056], [-4.976, 5.028]),
			([-44.163, -10.389], [5.16, 8.49], [-4.946, 4.500]),
			([-42.26, 142.911], [4.152, 2.423], [-2.083, 1.818]),
			([50.206, -162.745], [4.619, 4.46], [-2.932, 2.613]),
			([49.857, -8.444], [4.603, 3.485], [-2.627, 2.333]),
		],
	},
];

impl PoleField {
	/// The field drawn with a ShadowSoftness: the level across the shadow of a pole, half way along it, so many studs from the pole's middle.
	fn draw(&self, views: &Views, softness: f32) -> impl Fn(&Pole, f32) -> f32 {
		let mut model = ModelBuilder::new("Recorded");
		model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::Y * -0.5), size: Vec3::new(self.floor, 1.0, self.floor), color: [180; 3], material: 272, ..Default::default() });
		for ([x, z], [deep, wide], _) in self.poles {
			model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(x, self.tall / 2.0, z)), size: Vec3::new(deep, self.tall, wide), color: [180; 3], material: 272, ..Default::default() });
		}
		let root = model.dom.root_ref();
		let sun: [(&str, Variant); 5] = [("Brightness", 3.0f32.into()), ("GeographicLatitude", 38.0f32.into()), ("GlobalShadows", true.into()), ("ClockTime", 16.5f32.into()), ("ShadowSoftness", softness.into())];
		model.child(root, lighting(&sun, vec![]));
		let scene = crate::scene::extract::extract(&model.into_document());
		let camera = CameraSpec::LookAt { eye: [0.01, self.height, 0.0], target: [0.0; 3], fov: 50.0 };
		let view = ViewRequest { width: 1440, height: 810, camera, quality: Some(21), ..Default::default() };
		let one = one_at_a_time();
		let pixels = views.draw(&scene, &view);
		drop(one);
		let matrix = view.camera.place(None, view.width, view.height).view_projection(1440.0 / 810.0);
		// where the shadows of a stud's height end in the recordings
		let shadow = Vec2::new(2.2436, -0.6198) * self.tall;
		move |pole, across| {
			let at = Vec2::from(pole.0) + shadow * 0.5 + shadow.perp().normalize() * across;
			let clip = matrix * Vec4::new(at.x, 0.0, at.y, 1.0);
			let (x, y) = ((clip.x / clip.w * 0.5 + 0.5) * 1440.0 - 0.5, (0.5 - clip.y / clip.w * 0.5) * 810.0 - 0.5);
			// (between the four pixels round the point)
			let pixel = |x: f32, y: f32| pixels[y as usize * 1440 + x as usize].iter().take(3).sum::<f32>() / 3.0;
			let row = |y: f32| pixel(x.floor(), y) + (pixel(x.floor() + 1.0, y) - pixel(x.floor(), y)) * x.fract();
			row(y.floor()) + (row(y.floor() + 1.0) - row(y.floor())) * y.fract()
		}
	}
}

/// The poles' shadows end on the texels of the client's second, third and fourth sun shadow map (SUN_SHADOWS' splits, SUN_SQUARE): an edge lies
/// within 0.15 of a texel of the recorded one, where maps 1 to 3 % larger put most edges a third of a texel to a whole one off.
#[test]
fn far_shadows_end_on_the_texels_of_the_clients_maps() {
	let views = Views::new();
	let mut off = Vec::new();
	for field in &POLE_FIELDS {
		let level = field.draw(&views, 0.0);
		for pole in &field.poles {
			let step = field.texel / 20.0;
			let half = level(pole, pole.2[1] + 4.0 * field.texel) * 0.5;
			for (edge, way) in [(pole.2[0], -1.0f32), (pole.2[1], 1.0)] {
				// from three texels inside the recorded edge out to three beyond it
				let found = (-60..60).map(|index| edge + way * step * index as f32).find(|&at| level(pole, at) >= half).unwrap_or(f32::NAN);
				off.push((field.map, pole.0, way, (found - edge) / field.texel));
			}
		}
	}
	let worst: Vec<_> = off.iter().filter(|edge| edge.3.is_nan() || edge.3.abs() > 0.15).collect();
	assert!(off.len() == 48 && worst.is_empty(), "edges over 0.15 of a texel off the recorded ones (the map, the pole, which side, texels): {worst:?}; all: {off:.2?}");
}

/// ShadowSoftness widens the edges in the second to fourth map as recorded, the fourth's only past 0.2 (SUN_BLUR_MOST): how many texels lie
/// between 10 and 90 % of the open floor's level, the median of a field's sixteen edges, by ShadowSoftness.
/// (studio-automation 3d-light/lane-sun-map-2-hard, -s005, -soft and -s050, -3-hard, -soft and -s050, -4-hard, -soft, -s030 and -soft1; the fourth
/// map's pictures at 0 and 0.2 are the same to the bit.)
#[test]
fn shadow_softness_widens_each_maps_edges_as_recorded() {
	const WIDTHS: [&[(f32, f32)]; 3] =
		[&[(0.0, 1.375), (0.05, 2.1), (0.2, 3.45), (0.5, 4.975)], &[(0.0, 1.3), (0.2, 2.45), (0.5, 3.45)], &[(0.0, 1.325), (0.2, 1.325), (0.3, 2.15), (1.0, 3.225)]];
	let views = Views::new();
	let mut found = Vec::new();
	for (field, widths) in POLE_FIELDS.iter().zip(WIDTHS) {
		for &(softness, recorded) in widths {
			let level = field.draw(&views, softness);
			let mut texels = Vec::new();
			for pole in &field.poles {
				for (edge, way) in [(pole.2[0], -1.0f32), (pole.2[1], 1.0)] {
					let open = level(pole, edge + way * 6.0 * field.texel);
					let past = |share: f32| (-60..=120).find(|&index| level(pole, edge + way * field.texel / 20.0 * index as f32) >= share * open).map_or(f32::NAN, |index| index as f32 / 20.0);
					texels.push(past(0.9) - past(0.1));
				}
			}
			texels.sort_by(f32::total_cmp);
			found.push((field.map, softness, (texels[7] + texels[8]) * 0.5, recorded));
		}
	}
	assert!(found.iter().all(|&(_, _, ours, recorded)| (ours - recorded).abs() <= 0.15), "edges' widths in texels (the map, ShadowSoftness, ours, the recorded): {found:.2?}");
}

/// The client keeps the sun's moments in 16-bit floats and cuts off what lies past their last bit (shadow_blur.wgsl `stored_moments`), which leaves a
/// fine grain in its shadows' edges, a level or a few from texel to texel. r-object draws that grain where the client does: (x, y, level) are 48 of
/// the 2880 x 1620 pixels of studio-automation 3d-light/lane-sun-map-1-s020, drawn at random from those in these eight poles' shadows that the last bits move
/// by 2 to 9 levels, 40 or brighter and none within half a stud of another. Two thirds come out within 1.5 levels. Without the cut-off half of them are 2.8 off or
/// more. The rest are where one last bit, which the depths' own rounding decides, is worth several levels.
#[test]
fn shadow_edges_have_the_grain_of_the_clients_16_bit_moments() {
	const POLES: [([f32; 2], [f32; 2]); 8] = [
		([-2.941, 0.397], [0.27, 0.687]),
		([-3.242, -0.755], [0.499, 0.671]),
		([3.505, -0.667], [0.311, 0.468]),
		([3.648, 0.648], [0.45, 0.866]),
		([3.417, -1.746], [0.346, 0.35]),
		([-3.319, 1.926], [0.521, 0.496]),
		([3.445, 2.188], [0.463, 0.608]),
		([-3.279, -2.448], [0.392, 0.316]),
	];
	const PIXELS: [(usize, usize, f32); 48] = [
		(1203, 445, 64.0), (1769, 451, 87.0), (1602, 477, 100.0), (1398, 480, 50.0), (1296, 491, 131.0), (1510, 496, 99.0), (1206, 510, 58.0), (1764, 546, 68.0),
		(1625, 564, 74.0), (1309, 565, 119.0), (1388, 585, 56.0), (1464, 590, 68.0), (1556, 613, 47.0), (1233, 614, 54.0), (1766, 630, 106.0), (1400, 654, 68.0),
		(1481, 657, 49.0), (1664, 659, 104.0), (1315, 660, 71.0), (1561, 693, 93.0), (1776, 717, 126.0), (1401, 738, 116.0), (1533, 765, 101.0), (1816, 792, 96.0),
		(1351, 814, 48.0), (1688, 821, 45.0), (1293, 1235, 136.0), (1421, 1264, 131.0), (1611, 1291, 134.0), (1244, 1300, 124.0), (1440, 1350, 80.0), (1604, 1368, 104.0),
		(1173, 1386, 41.0), (1532, 1387, 91.0), (1724, 1387, 88.0), (1261, 1388, 103.0), (1347, 1413, 64.0), (1458, 1427, 64.0), (1605, 1445, 46.0), (1713, 1471, 44.0),
		(1273, 1476, 66.0), (1351, 1490, 103.0), (1168, 1494, 120.0), (1580, 1529, 60.0), (1742, 1534, 41.0), (1491, 1541, 62.0), (1206, 1558, 76.0), (1379, 1588, 99.0),
	];
	let mut model = ModelBuilder::new("Recorded");
	model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::Y * -0.5), size: Vec3::new(80.0, 1.0, 80.0), color: [180; 3], material: 272, ..Default::default() });
	for ([x, z], [deep, wide]) in POLES {
		model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(x, 1.125, z)), size: Vec3::new(deep, 2.25, wide), color: [180; 3], material: 272, ..Default::default() });
	}
	let root = model.dom.root_ref();
	let sun: [(&str, Variant); 5] = [("Brightness", 3.0f32.into()), ("GeographicLatitude", 38.0f32.into()), ("GlobalShadows", true.into()), ("ClockTime", 16.5f32.into()), ("ShadowSoftness", 0.2f32.into())];
	model.child(root, lighting(&sun, vec![]));
	let scene = crate::scene::extract::extract(&model.into_document());
	let view = ViewRequest { width: 2880, height: 1620, camera: CameraSpec::LookAt { eye: [0.01, 14.0, 0.0], target: [0.0; 3], fov: 50.0 }, quality: Some(21), ..Default::default() };
	let views = Views::new();
	let one = one_at_a_time();
	let pixels = views.draw(&scene, &view);
	drop(one);
	let off: Vec<f32> = PIXELS.iter().map(|&(x, y, level)| pixels[y * 2880 + x].iter().take(3).sum::<f32>() / 3.0 - level).collect();
	let mut sorted: Vec<f32> = off.iter().map(|off| off.abs()).collect();
	sorted.sort_by(f32::total_cmp);
	assert!(sorted[23] <= 1.2 && sorted[31] <= 1.6, "levels off the recorded ones, sorted: {sorted:.1?}; by pixel: {off:.1?}");
}
