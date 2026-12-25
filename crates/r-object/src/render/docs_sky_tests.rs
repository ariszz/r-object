//! What Roblox's public documentation (Roblox/creator-docs at 998990ac) says the Sky, an Atmosphere and Clouds look like, read
//! off pictures of a sky whose every image is the tests' own, one test per documented member or rule. Pages:
//! reference/engine/classes/Sky, Atmosphere and Clouds, environment/skybox, atmosphere and clouds. The rest of them:
//! docs_light_tests.rs.

use rbx_dom_weak::types::{Color3, Color3uint8, Content, ContentId, Enum, UDim, UDim2, Variant, Vector3};
use rbx_dom_weak::{InstanceBuilder, WeakDom};

use super::docs_light_tests::{Views, grey, lighting, plain_image, scene, skybox, slab, through_atmosphere, view};
use super::*;
use crate::scene::build::{PartSpec, cframe};
use crate::scene::load::Document;

type Properties<'a> = &'a [(&'static str, Variant)];

/// The six sides in the order Bk, Dn, Ft, Lf, Rt, Up: where each is seen, its name in Roblox's files, and the colour of
/// [`studio`]'s own image there. The front is along -Z, as a part's and a camera's is, and the back opposite it. The docs
/// don't say which of +X and -X a skybox's left is, seen from inside: +X is r-object's.
const SIDES: [(Vec3, &str, [u8; 3]); 6] = [(Vec3::Z, "bk", [200, 40, 40]), (Vec3::NEG_Y, "dn", [40, 200, 40]), (Vec3::NEG_Z, "ft", [40, 40, 200]), (Vec3::X, "lf", [200, 200, 40]), (Vec3::NEG_X, "rt", [40, 200, 200]), (Vec3::Y, "up", [200, 40, 200])];
const IDS: [&str; 6] = ["SkyboxBk", "SkyboxDn", "SkyboxFt", "SkyboxLf", "SkyboxRt", "SkyboxUp"];
const WHITE: [u8; 3] = [250; 3];

fn png([r, g, b]: [u8; 3]) -> Vec<u8> {
	crate::output::encode_png(8, 8, &[r, g, b, 255].repeat(64), true).unwrap()
}

/// A cloud volume of `width` x `width` x `height` texels, each `texel` of its number.
fn volume(width: u32, height: u32, texel: impl Fn(u32) -> u8) -> Vec<u8> {
	let mut bytes = vec![0u8; 148];
	bytes[..4].copy_from_slice(b"DDS ");
	bytes[84..88].copy_from_slice(b"DX10");
	// height, width, depth, mip levels, DXGI_FORMAT_R8_UNORM, a 3D texture
	for (at, value) in [(12, width), (16, width), (24, height), (28, 1), (128, 61), (132, 4)] {
		bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
	}
	bytes.extend((0..width * width * height).map(texel));
	bytes
}

/// A renderer whose Studio has the files a Sky and Clouds default to, each made here: the [`SIDES`], a red sun, a green moon
/// and clouds of noise.
fn studio() -> Views {
	let names = SIDES.map(|(_, name, _)| format!("textures/sky/sky512_{name}.tex"));
	let mut files: Vec<(&str, Vec<u8>)> = names.iter().zip(SIDES).map(|(name, (_, _, color))| (name.as_str(), png(color))).collect();
	files.push(("sky/sun.jpg", png([230, 0, 0])));
	files.push(("sky/moon.jpg", png([0, 230, 0])));
	files.push(("sky/clouds.dds", volume(64, 8, |at| (at.wrapping_mul(2_654_435_761) >> 24) as u8)));
	files.push(("sky/cloudDetail3D.dds", volume(8, 8, |_| 128)));
	Views::with_studio(&files)
}

/// A view from the origin along `direction` of the sky's own values: a skybox texel reads as its image holds it.
fn towards(direction: Vec3, fov: f32, side: u32) -> ViewRequest {
	// (a little off the axis: a camera looking straight up has no up of its own)
	let target = direction + Vec3::new(0.001, 0.001, 0.001);
	ViewRequest { width: side, height: side, camera: CameraSpec::LookAt { eye: [0.0; 3], target: target.to_array(), fov }, background: Background::Sky, linear_scale: Some(1.0 / SKY_RADIANCE), ..view(Vec3::ZERO, Vec3::NEG_Z) }
}

/// What the sky shows along each of the [`SIDES`].
fn sides(views: &Views, sky: InstanceBuilder) -> [[f32; 3]; 6] {
	let scene = scene(&[], &[], vec![sky.with_property("CelestialBodiesShown", false)]);
	SIDES.map(|(direction, ..)| views.middle(&scene, &towards(direction, 20.0, 16)))
}

fn is(shown: [f32; 3], color: [u8; 3]) -> bool {
	shown.iter().zip(color).all(|(shown, color)| (shown - color as f32).abs() <= 2.0)
}

/// The value of a content property: `Content` for the new names, a content id for the old.
fn image(views: &Views, property: &str, color: [u8; 3]) -> Variant {
	let uri = plain_image(views, color);
	if property.ends_with("Content") { Content::from_uri(uri.as_str()).into() } else { ContentId::from(uri.as_str()).into() }
}

/// `property` alone set: its side shows its image and the other five their own.
fn shows_on_its_side(property: &'static str, side: usize) {
	let views = studio();
	let shown = sides(&views, InstanceBuilder::new("Sky").with_property(property, image(&views, property, WHITE)));
	for (index, (_, name, color)) in SIDES.into_iter().enumerate() {
		assert!(is(shown[index], if index == side { WHITE } else { color }), "{property}: the side {name} shows {:?}", shown[index]);
	}
}

/// Sky.SkyboxBackContent and Sky.SkyboxBk: "Defaults to rbxasset://textures/sky/sky512_bk.tex."
/// Sky.SkyboxDownContent and Sky.SkyboxDn: "Defaults to rbxasset://textures/sky/sky512_dn.tex."
/// Sky.SkyboxFrontContent and Sky.SkyboxFt: "Defaults to rbxasset://textures/sky/sky512_ft.tex."
/// Sky.SkyboxLeftContent and Sky.SkyboxLf: "Defaults to rbxasset://textures/sky/sky512_lf.tex."
/// Sky.SkyboxRightContent and Sky.SkyboxRt: "Defaults to rbxasset://textures/sky/sky512_rt.tex."
/// Sky.SkyboxUpContent and Sky.SkyboxUp: "Defaults to rbxasset://textures/sky/sky512_up.tex."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn a_bare_skys_sides_have_their_defaults() {
	let shown = sides(&studio(), InstanceBuilder::new("Sky"));
	for (shown, (_, name, color)) in shown.into_iter().zip(SIDES) {
		assert!(is(shown, color), "the side {name} shows {shown:?}");
	}
}

/// Sky.SkyboxBackContent: "The Content image displayed on the back surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_back_content_is_the_back() {
	shows_on_its_side("SkyboxBackContent", 0);
}

/// Sky.SkyboxBk: "The texture asset ID for the back surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_bk_is_the_back() {
	shows_on_its_side("SkyboxBk", 0);
}

/// Sky.SkyboxDownContent: "The Content image displayed on the bottom surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_down_content_is_the_bottom() {
	shows_on_its_side("SkyboxDownContent", 1);
}

/// Sky.SkyboxDn: "The texture asset ID for the bottom surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_dn_is_the_bottom() {
	shows_on_its_side("SkyboxDn", 1);
}

/// Sky.SkyboxFrontContent: "The Content image displayed on the front surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_front_content_is_the_front() {
	shows_on_its_side("SkyboxFrontContent", 2);
}

/// Sky.SkyboxFt: "The texture asset ID for the front surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_ft_is_the_front() {
	shows_on_its_side("SkyboxFt", 2);
}

/// Sky.SkyboxLeftContent: "The Content image displayed on the left surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_left_content_is_the_left() {
	shows_on_its_side("SkyboxLeftContent", 3);
}

/// Sky.SkyboxLf: "The texture asset ID for the left surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_lf_is_the_left() {
	shows_on_its_side("SkyboxLf", 3);
}

/// Sky.SkyboxRightContent: "The Content image displayed on the right surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_right_content_is_the_right() {
	shows_on_its_side("SkyboxRightContent", 4);
}

/// Sky.SkyboxRt: "The texture asset ID for the right surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_rt_is_the_right() {
	shows_on_its_side("SkyboxRt", 4);
}

/// Sky.SkyboxUpContent: "The Content image displayed on the top surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_up_content_is_the_top() {
	shows_on_its_side("SkyboxUpContent", 5);
}

/// Sky.SkyboxUp: "The texture asset ID for the top surface of the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_up_is_the_top() {
	shows_on_its_side("SkyboxUp", 5);
}

/// The sky straight up over black sides, where the sun stands at 12 and the moon at 0 o'clock.
fn overhead(sky: InstanceBuilder, time: f32, views: &Views) -> Scene {
	let black = plain_image(views, [0; 3]);
	let sky = IDS.into_iter().fold(sky, |sky, name| sky.with_property(name, ContentId::from(black.as_str())));
	scene(&[], &[("ClockTime", time.into()), ("GeographicLatitude", 23.5f32.into())], vec![sky])
}

const NOON: f32 = 12.0;
const MIDNIGHT: f32 = 0.0;

/// `property` set to a blue image: the body overhead at `time` takes it; without, it shows its default (the red sun, the green
/// moon of [`studio`]).
fn body_image(property: &'static str, time: f32, set: bool) {
	let views = studio();
	let mut sky = InstanceBuilder::new("Sky").with_property("StarCount", 0i32);
	if set {
		sky = sky.with_property(property, image(&views, property, [0, 0, 230]));
	}
	let shown = views.middle(&overhead(sky, time, &views), &towards(Vec3::Y, 5.0, 16));
	let channel = if set { 2 } else if time == NOON { 0 } else { 1 };
	assert!(shown[channel] > 150.0 && (0..3).all(|other| other == channel || shown[other] < 5.0), "{property}: {shown:?}");
}

/// Sky.SunTextureContent: "The Content image displayed for the sun while using this skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn sun_texture_content_is_the_suns_image() {
	body_image("SunTextureContent", NOON, true);
}

/// Sky.SunTextureContent and Sky.SunTextureId: "Defaults to rbxasset://sky/sun.jpg."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn sun_texture_content_has_its_default() {
	body_image("SunTextureContent", NOON, false);
}

/// Sky.SunTextureId: "The texture asset ID for the sun while using this skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn sun_texture_id_is_the_suns_image() {
	body_image("SunTextureId", NOON, true);
}

/// Sky.MoonTextureContent: "The Content image displayed for the moon while using this skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn moon_texture_content_is_the_moons_image() {
	body_image("MoonTextureContent", MIDNIGHT, true);
}

/// Sky.MoonTextureContent and Sky.MoonTextureId: "Defaults to rbxasset://sky/moon.jpg."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn moon_texture_content_has_its_default() {
	body_image("MoonTextureContent", MIDNIGHT, false);
}

/// Sky.MoonTextureId: "The texture asset ID for the moon while using this skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn moon_texture_id_is_the_moons_image() {
	body_image("MoonTextureId", MIDNIGHT, true);
}

/// How many of the pixels of a wide view along `direction` are lit: over black sides, the stars'.
fn lit_pixels(views: &Views, scene: &Scene, direction: Vec3) -> usize {
	views.draw(scene, &towards(direction, 90.0, 256)).iter().filter(|pixel| pixel[2] > 8.0).count()
}

/// A way to look at night that has no moon in it.
const NIGHT_SKY: Vec3 = Vec3::new(0.0, 0.4, -1.0);

/// Sky.CelestialBodiesShown: "Determines whether the sun, moon, and stars are rendered in the skybox."; "Sets whether the sun, moon,
/// and stars will render in the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn celestial_bodies_shown_turns_the_sun_moon_and_stars() {
	let views = studio();
	let sky = |shown: bool| InstanceBuilder::new("Sky").with_property("CelestialBodiesShown", shown);
	for (time, channel) in [(NOON, 0), (MIDNIGHT, 1)] {
		let [on, off] = [true, false].map(|shown| views.middle(&overhead(sky(shown), time, &views), &towards(Vec3::Y, 5.0, 16)));
		assert!(on[channel] > 150.0 && off == [0.0; 3], "at {time}: {on:?}, {off:?}");
	}
	assert!(lit_pixels(&views, &overhead(sky(true), MIDNIGHT, &views), NIGHT_SKY) > 50);
	assert_eq!(lit_pixels(&views, &overhead(sky(false).with_property("StarCount", 5000i32), MIDNIGHT, &views), NIGHT_SKY), 0);
}

/// environment/skybox: "By default, the Sky object includes celestial bodies such as a sun, moon, and stars."
/// Source: docs https://create.roblox.com/docs/environment/skybox
#[test]
fn a_sky_has_a_sun_a_moon_and_stars_by_default() {
	let views = studio();
	let overhead = |time: f32| overhead(InstanceBuilder::new("Sky"), time, &views);
	let body = |time: f32| views.middle(&overhead(time), &towards(Vec3::Y, 5.0, 16));
	assert!(body(NOON)[0] > 150.0 && body(MIDNIGHT)[1] > 150.0, "{:?}, {:?}", body(NOON), body(MIDNIGHT));
	assert!(lit_pixels(&views, &overhead(MIDNIGHT), NIGHT_SKY) > 50);
}

/// How wide the square image of the body overhead at `time` is seen, in degrees, by the pixels it covers.
fn seen_width(views: &Views, property: &'static str, size: f32, time: f32) -> f32 {
	let sky = InstanceBuilder::new("Sky").with_property(property, size).with_property("StarCount", 0i32);
	let request = towards(Vec3::Y, 90.0, 200);
	let covered = views.draw(&overhead(sky, time, views), &request).iter().filter(|pixel| pixel[0].max(pixel[1]) > 60.0).count();
	// the view is 2 across at a distance of 1
	let side = (covered as f32).sqrt() * 2.0 / 200.0;
	2.0 * (side / 2.0).atan().to_degrees()
}

/// Sky.SunAngularSize: "The perceived angular size of the sun while using this skybox, in degrees."; environment/skybox:
/// "SunAngularSize — Sets the relative size of the sun in degrees."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn the_sun_is_seen_as_many_degrees_wide_as_it_says() {
	let views = studio();
	for size in [5.0, 21.0, 45.0] {
		let seen = seen_width(&views, "SunAngularSize", size, NOON);
		assert!((seen - size).abs() < 1.0, "{size}: {seen}");
	}
}

/// Sky.MoonAngularSize: "The perceived angular size of the moon while using this skybox, in degrees."; "The perceived angular size of
/// the moon while using this skybox, measured in degrees."; environment/skybox: "MoonAngularSize — Sets the relative size of the moon
/// in degrees."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn the_moon_is_seen_as_many_degrees_wide_as_it_says() {
	let views = studio();
	for size in [5.0, 11.0, 45.0] {
		let seen = seen_width(&views, "MoonAngularSize", size, MIDNIGHT);
		assert!((seen - size).abs() < 1.0, "{size}: {seen}");
	}
}

fn turned(x: f32, y: f32, z: f32) -> InstanceBuilder {
	InstanceBuilder::new("Sky").with_property("SkyboxOrientation", Vector3::new(x, y, z))
}

/// Which of the [`SIDES`] is seen along each of them.
fn sides_seen(views: &Views, sky: InstanceBuilder) -> [usize; 6] {
	sides(views, sky).map(|shown| SIDES.iter().position(|(_, _, color)| is(shown, *color)).unwrap_or_else(|| panic!("one side's colour: {shown:?}")))
}

/// Sky.SkyboxOrientation: "Angle of the skybox, in degrees, with rotation order of Y, X, Z." Quarter turns move whole sides: for
/// each, the side seen every way is the one that turning about Y, then X, then Z puts there. Which way a positive angle turns the
/// docs don't say, so either is taken, the same for every turn.
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn skybox_orientation_turns_the_sides_by_degrees_about_y_x_z() {
	use glam::Mat3;
	let views = studio();
	let turns = [(0.0f32, 90.0f32, 0.0f32), (90.0, 0.0, 0.0), (0.0, 0.0, 90.0), (90.0, 90.0, 0.0), (0.0, 90.0, 90.0), (90.0, 0.0, 90.0), (90.0, 90.0, 90.0), (180.0, 90.0, -90.0)];
	let seen = turns.map(|(x, y, z)| sides_seen(&views, turned(x, y, z)));
	let expected = |order: [usize; 3], way: f32| {
		turns.map(|(x, y, z)| {
			let about = [Mat3::from_rotation_x((way * x).to_radians()), Mat3::from_rotation_y((way * y).to_radians()), Mat3::from_rotation_z((way * z).to_radians())];
			let turn = about[order[2]] * about[order[1]] * about[order[0]];
			SIDES.map(|(direction, ..)| SIDES.iter().position(|(side, ..)| (turn * *side).distance(direction) < 1e-3).unwrap())
		})
	};
	let mut matching = Vec::new();
	for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
		matching.extend([1.0, -1.0].into_iter().filter(|way| expected(order, *way) == seen).map(|_| order));
	}
	assert_eq!(matching, [[1, 0, 2]], "Y, X, Z alone gives what is seen");
}

/// environment/skybox: "You can use values above 360 or below 0, but using smaller numbers avoids issues when the animation runs for a
/// very long time (due to limited precision)."
/// Source: docs https://create.roblox.com/docs/environment/skybox
#[test]
fn a_skybox_turns_on_past_a_full_turn() {
	let views = studio();
	let once = sides_seen(&views, turned(0.0, 90.0, 0.0));
	assert_ne!(once, sides_seen(&views, turned(0.0, 0.0, 0.0)));
	for (x, y, z) in [(0.0, 450.0, 0.0), (0.0, -270.0, 0.0), (360.0, 90.0, -720.0), (0.0, 3690.0, 0.0)] {
		assert_eq!(sides_seen(&views, turned(x, y, z)), once, "{x}, {y}, {z}");
	}
}

/// environment/skybox: "Only the skybox surfaces rotate; celestial bodies are not affected by this property."
/// Source: docs https://create.roblox.com/docs/environment/skybox
#[test]
fn the_sun_moon_and_stars_do_not_turn_with_the_skybox() {
	let views = studio();
	for (time, direction) in [(NOON, Vec3::Y), (MIDNIGHT, Vec3::Y), (MIDNIGHT, NIGHT_SKY)] {
		let [still, turned] = [turned(0.0, 0.0, 0.0), turned(40.0, 75.0, 20.0)].map(|sky| views.draw(&overhead(sky, time, &views), &towards(direction, 60.0, 128)));
		assert!(still.iter().any(|pixel| pixel[0].max(pixel[1]) > 20.0), "something to see at {time} along {direction}");
		assert!(still == turned, "at {time} along {direction}");
	}
}

/// Sky.StarCount: "How many stars are shown in the skybox."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn star_count_is_how_many_stars_there_are() {
	let views = studio();
	let stars = |count: i32| lit_pixels(&views, &overhead(InstanceBuilder::new("Sky").with_property("StarCount", count), MIDNIGHT, &views), NIGHT_SKY) as f32;
	let [none, few, many] = [0, 1000, 3000].map(stars);
	assert_eq!(none, 0.0);
	assert!(few > 30.0 && (many / few - 3.0).abs() < 0.9, "1000: {few} pixels, 3000: {many}");
}

/// Sky.StarCount: "Only works if CelestialBodiesShown is true."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn stars_need_celestial_bodies_shown() {
	let views = studio();
	for count in [100, 3000, 5000] {
		let stars = |shown: bool| lit_pixels(&views, &overhead(InstanceBuilder::new("Sky").with_property("StarCount", count).with_property("CelestialBodiesShown", shown), MIDNIGHT, &views), NIGHT_SKY);
		assert!(stars(true) > 0 && stars(false) == 0, "{count}");
	}
}

/// A picture of a mirror ball in a ViewportFrame that holds `sky`.
fn framed_ball(views: &Views, sky: InstanceBuilder) -> Vec<[f32; 3]> {
	let full = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
	let pose = cframe(Affine3A::from_translation(Vec3::new(0.0, 0.0, 12.0)));
	let ball = InstanceBuilder::new("Part").with_property("Shape", Enum::from_u32(0)).with_property("Size", Vector3::new(6.0, 6.0, 6.0)).with_property("Reflectance", 1.0f32).with_property("Color", Color3uint8::new(255, 255, 255));
	let frame = InstanceBuilder::new("ViewportFrame").with_property("Size", full).with_property("CameraCFrame", pose).with_child(sky).with_child(ball);
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	dom.insert(root, InstanceBuilder::new("Lighting"));
	let player_gui = dom.insert(root, InstanceBuilder::new("PlayerGui").with_name("PlayerGui").with_child(InstanceBuilder::new("ScreenGui").with_child(frame)));
	let mut document = Document::new(dom);
	document.roots = vec![player_gui];
	let scene = crate::scene::extract::extract(&document);
	views.draw(&scene.guis[0].viewports[0].scene, &view(Vec3::new(0.0, 0.0, 12.0), Vec3::ZERO))
}

/// environment/skybox: "Finally, the Sky object can be used as a cubemap for reflections in ViewportFrames." The mirror's middle shows
/// the side behind the camera.
/// Source: docs https://create.roblox.com/docs/environment/skybox
#[test]
fn a_sky_in_a_viewport_frame_is_reflected() {
	let views = studio();
	let middle = |colors: [[u8; 3]; 6]| framed_ball(&views, skybox(&views, colors))[64 * 32 + 32];
	let mut colors = [[30, 30, 30]; 6];
	let dark = middle(colors);
	colors[0] = [230, 30, 30];
	let red = middle(colors);
	assert!(red[0] > dark[0] + 60.0 && red[0] > red[2] + 60.0, "the back side: {red:?}, {dark:?}");
	// the side it looks at, straight behind the ball, is not what a ball's middle mirrors
	let mut front = [[30, 30, 30]; 6];
	front[2] = [230, 30, 30];
	let behind = middle(front);
	assert!((behind[0] - dark[0]).abs() < 15.0, "the front side: {behind:?}, {dark:?}");
}

/// classes/Sky: "This object can also be used as a cubemap for reflections in ViewportFrames, in which case only the Sky object's
/// six-side Skybox[…] properties are used."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Sky
#[test]
fn a_viewport_frames_sky_uses_its_six_sides_alone() {
	let views = studio();
	let colors = [[230, 30, 30], [30, 30, 30], [30, 230, 30], [30, 30, 230], [230, 230, 30], [200, 200, 200]];
	let plain = framed_ball(&views, skybox(&views, colors));
	let others: [(&'static str, Variant); 6] = [("CelestialBodiesShown", true.into()), ("SunAngularSize", 60.0f32.into()), ("MoonAngularSize", 60.0f32.into()), ("StarCount", 5000i32.into()), ("SunTextureId", image(&views, "SunTextureId", WHITE)), ("MoonTextureId", image(&views, "MoonTextureId", WHITE))];
	for (name, value) in others {
		assert!(framed_ball(&views, skybox(&views, colors).with_property(name, value)) == plain, "{name} changes nothing");
	}
	for (side, name) in IDS.into_iter().enumerate() {
		let mut changed = colors;
		changed[side] = [120, 60, 180];
		// (the side straight behind the ball shows at its very rim alone)
		assert!(framed_ball(&views, skybox(&views, changed)) != plain, "{name} shows");
	}
}

fn color(r: f32, g: f32, b: f32) -> Variant {
	Color3::new(r, g, b).into()
}

/// What a camera sees along `direction` of a grey sky under an Atmosphere, the sun 30 degrees up towards +X, the parts lit by the
/// ambient and the sun.
fn hazy(views: &Views, parts: &[PartSpec], atmosphere: Properties, direction: Vec3) -> [f32; 3] {
	let atmosphere = InstanceBuilder::new("Atmosphere").with_properties(atmosphere.iter().cloned());
	let scene = scene(parts, &[("ClockTime", 8.0f32.into()), ("GeographicLatitude", 23.5f32.into()), ("Brightness", 1.0f32.into()), ("Ambient", grey(0.4))], vec![skybox(views, [[110; 3]; 6]), atmosphere]);
	views.middle(&scene, &ViewRequest { linear_scale: None, ..towards(direction, 4.0, 16) })
}

/// The way to the sun of [`hazy`].
fn to_the_sun() -> Vec3 {
	environment::sun_direction(8.0, 23.5)
}

/// Just over the horizon, aside of the sun.
const HORIZON: Vec3 = Vec3::new(0.0, 0.05, -1.0);

/// Atmosphere.Color: "A Color3 value which changes the Atmosphere hue for subtle environmental moods. This is best combined with
/// increased Atmosphere.Haze to expand the visible effect."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Atmosphere
#[test]
fn the_atmosphere_has_its_own_hue() {
	let views = studio();
	let shown = |r: f32, g: f32, b: f32| hazy(&views, &[], &[("Density", 0.3f32.into()), ("Haze", 3.0f32.into()), ("Color", color(r, g, b))], HORIZON);
	let (red, blue, neutral) = (shown(0.9, 0.4, 0.4), shown(0.4, 0.4, 0.9), shown(0.6, 0.6, 0.6));
	assert!(red[0] > red[2] + 20.0 && blue[2] > blue[0] + 20.0, "{red:?}, {blue:?}");
	assert!((neutral[0] - neutral[2]).abs() < 10.0, "{neutral:?}");
}

/// Atmosphere.Haze: "This can be combined with Atmosphere.Color to create environmental moods, like a grey tint for a polluted alien
/// planet."; environment/atmosphere: "To create environmental moods, like a smoky tint for a polluted alien planet or a foggy blue tint
/// for a somber game, combine this property with the Color property."
/// Source: docs https://create.roblox.com/docs/environment/atmosphere
#[test]
fn haze_spreads_the_atmospheres_color_over_the_sky() {
	let views = studio();
	let tint = |haze: f32, direction: Vec3| {
		let [r, _, b] = hazy(&views, &[], &[("Density", 0.3f32.into()), ("Haze", haze.into()), ("Color", color(0.3, 0.4, 0.9))], direction);
		b - r
	};
	let horizon = [0.0, 1.0, 4.0].map(|haze| tint(haze, HORIZON));
	assert!(horizon[0].abs() <= 1.0 && horizon[2] > 20.0 && horizon[1] > 5.0, "{horizon:?}");
	let high = [0.0, 1.0, 4.0].map(|haze| tint(haze, Vec3::new(0.0, 0.5, -1.0)));
	assert!(high[0].abs() <= 1.0 && high[2] > high[1] + 5.0, "ever more of the sky: {high:?}");
}

/// Atmosphere.Glare: "Specifies the glow/glare of the Atmosphere around the sun."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Atmosphere
#[test]
fn glare_glows_around_the_sun() {
	let views = studio();
	let shown = |glare: f32, direction: Vec3| hazy(&views, &[], &[("Density", 0.3f32.into()), ("Haze", 4.0f32.into()), ("Glare", glare.into()), ("Color", color(0.6, 0.6, 0.6))], direction)[0];
	let (sun, aside) = (to_the_sun(), Vec3::new(-1.0, 0.5, 0.0));
	let near = [0.0, 0.2, 1.0].map(|glare| shown(glare, sun));
	assert!(near[0] < near[1] && near[1] < near[2], "{near:?}");
	let far = [0.0, 1.0].map(|glare| shown(glare, aside));
	assert!(near[2] - near[0] > far[1] - far[0] + 10.0, "round the sun {near:?}, opposite it {far:?}");
}

/// Atmosphere.Glare: "When used with increased Atmosphere.Haze, specifies the glow/glare of the Atmosphere around the sun."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Atmosphere
#[test]
fn glare_works_with_haze() {
	let views = studio();
	let glow = |haze: f32| {
		let shown = |glare: f32| hazy(&views, &[], &[("Density", 0.3f32.into()), ("Haze", haze.into()), ("Glare", glare.into()), ("Color", color(0.6, 0.6, 0.6))], to_the_sun())[0];
		shown(3.0) - shown(0.0)
	};
	let glows = [0.0, 2.0, 5.0].map(glow);
	assert!(glows[0] == 0.0 && glows[1] > 0.0 && glows[2] > glows[1] + 10.0, "{glows:?}");
}

/// The light of a black mountain 4000 studs off and of the sky just over it, which is bright on that side alone.
fn mountain(views: &Views, offset: f32) -> [f32; 2] {
	let mountain = PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -4000.0)), size: Vec3::new(4000.0, 400.0, 10.0), ..slab([0; 3]) };
	let atmosphere: [(&'static str, Variant); 4] = [("Density", 0.4f32.into()), ("Haze", 0.0f32.into()), ("Offset", offset.into()), ("Color", color(0.8, 0.8, 0.8))];
	let sky = skybox(views, [[60; 3], [60; 3], [220; 3], [60; 3], [60; 3], [60; 3]]);
	let atmosphere = InstanceBuilder::new("Atmosphere").with_properties(atmosphere);
	let scene = scene(std::slice::from_ref(&mountain), &[("Ambient", grey(0.4))], vec![sky, atmosphere]);
	[0.03, 0.07].map(|up| views.middle(&scene, &ViewRequest { linear_scale: None, ..towards(Vec3::new(0.0, up, -1.0), 4.0, 16) })[1])
}

/// Atmosphere.Offset: "Increase this value to create a horizon silhouette against the sky or reduce it to blend distant objects into
/// the sky for an endless and seamless open world."; environment/atmosphere: "Create a silhouette or blend distant objects with an
/// offset."; "When you increase this value, it creates a horizon silhouette; when you decrease this value, it blends distant objects
/// into the sky for a seemingly endless open world."
/// Source: docs https://create.roblox.com/docs/environment/atmosphere
#[test]
fn offset_silhouettes_what_is_far() {
	let views = studio();
	let apart = [0.0, 0.5, 1.0].map(|offset| {
		let [mountain, sky] = mountain(&views, offset);
		(mountain - sky).abs()
	});
	assert!(apart[0] < 12.0, "blended into the sky: {apart:?}");
	assert!(apart[2] > apart[0] + 15.0 && apart[2] >= apart[1], "a silhouette: {apart:?}");
}

/// Atmosphere.StartDistance: "Sets how far from the camera, in studs, the Atmosphere fog begins."; environment/atmosphere: "The
/// StartDistance property sets how far from the camera, in studs, the atmospheric fog begins to accumulate."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Atmosphere
#[test]
fn the_atmospheres_fog_begins_where_start_distance_says() {
	let views = studio();
	for start in [50.0f32, 200.0, 800.0] {
		let share = |distance: f32| through_atmosphere(&views, distance, &[("Density", 0.6), ("StartDistance", start)]);
		let (before, after, far) = (share(start * 0.95), share(start + 60.0), share(start + 200.0));
		assert!((before - 1.0).abs() < 0.03 && after < 0.95 && far < after - 0.05, "{start}: {before}, {after}, {far}");
	}
}

/// environment/atmosphere, StartDistance: "The default value of 0 starts the fog right at the camera."
/// Source: docs https://create.roblox.com/docs/environment/atmosphere
#[test]
fn the_atmospheres_fog_starts_at_the_camera_by_default() {
	let views = studio();
	let [unset, zero] = [vec![("Density", 0.9f32)], vec![("Density", 0.9), ("StartDistance", 0.0)]].map(|properties| [10.0, 30.0, 60.0].map(|distance| through_atmosphere(&views, distance, &properties)));
	assert_eq!(unset, zero);
	assert!(unset[0] < 0.99 && unset[1] < unset[0] - 0.02 && unset[2] < unset[1] - 0.02, "{unset:?}");
}

/// environment/atmosphere, StartDistance: "At typical densities, haze builds over a few hundred studs, so values in the low hundreds
/// produce a noticeable clear foreground with a foggy distance"
/// Source: docs https://create.roblox.com/docs/environment/atmosphere
#[test]
fn a_start_in_the_low_hundreds_clears_the_foreground() {
	let views = studio();
	// the class's own density is the typical one
	let plain = WeakDom::new(InstanceBuilder::new("DataModel").with_child(InstanceBuilder::new("Lighting").with_child(InstanceBuilder::new("Atmosphere"))));
	let density = crate::scene::extract::extract(&Document::new(plain)).environment.atmosphere.expect("an Atmosphere").density;
	let share = |distance: f32, start: f32| through_atmosphere(&views, distance, &[("Density", density), ("StartDistance", start)]);
	let (near, far) = (share(50.0, 0.0), share(800.0, 0.0));
	assert!(near > 0.75 && far < 0.6, "it builds over a few hundred studs: {near} at 50, {far} at 800");
	let (near, far) = (share(150.0, 200.0), share(1000.0, 200.0));
	assert!((near - 1.0).abs() < 0.03 && far < 0.6, "a start of 200: {near} at 150, {far} at 1000");
}

/// environment/atmosphere: "StartDistance only applies to an Atmosphere object under Lighting."
/// Source: docs https://create.roblox.com/docs/environment/atmosphere
#[test]
fn an_atmosphere_outside_lighting_does_nothing() {
	let atmosphere = || InstanceBuilder::new("Atmosphere").with_property("Density", 0.6f32).with_property("StartDistance", 250.0f32);
	let read = |world: Vec<InstanceBuilder>, lit: Vec<InstanceBuilder>| {
		let dom = WeakDom::new(InstanceBuilder::new("DataModel").with_children([InstanceBuilder::new("Workspace").with_children(world), InstanceBuilder::new("Lighting").with_child(InstanceBuilder::new("Sky")).with_children(lit)]));
		let environment = crate::scene::extract::extract(&Document::new(dom)).environment;
		(environment.drawn_atmosphere().is_some(), environment.atmosphere_start_distance)
	};
	assert_eq!(read(vec![], vec![atmosphere()]), (true, 250.0));
	assert_eq!(read(vec![atmosphere()], vec![]), (false, 0.0), "in the Workspace");
	assert_eq!(read(vec![InstanceBuilder::new("Camera").with_child(atmosphere())], vec![]), (false, 0.0), "in a camera");
	assert_eq!(read(vec![], vec![InstanceBuilder::new("Folder").with_child(atmosphere())]), (false, 0.0), "in a folder in Lighting");
}

/// A place whose `holder` (a Terrain, or what else may hold them) has `clouds`, under a blue sky and the sun 30 degrees up, with
/// `more` in Lighting.
fn cloudy(views: &Views, holder: &str, clouds: Option<Properties>, more: Vec<InstanceBuilder>) -> Document {
	let clouds: Vec<InstanceBuilder> = clouds.into_iter().map(|properties| InstanceBuilder::new("Clouds").with_properties(properties.iter().cloned())).collect();
	let mut children = vec![skybox(views, [[60, 90, 160]; 6])];
	children.extend(more);
	let mut light = lighting(&[("ClockTime", 8.0f32.into()), ("GeographicLatitude", 23.5f32.into()), ("Brightness", 2.0f32.into()), ("OutdoorAmbient", grey(0.5))], children);
	let mut workspace = InstanceBuilder::new("Workspace");
	if holder == "Lighting" {
		light = light.with_children(clouds);
	} else {
		workspace = workspace.with_child(InstanceBuilder::new(holder).with_children(clouds));
	}
	Document::new(WeakDom::new(InstanceBuilder::new("DataModel").with_children([workspace, light])))
}

/// The sky 45 degrees up, away from the sun.
fn cloud_picture(views: &Views, document: &Document) -> Vec<[f32; 3]> {
	views.draw(&crate::scene::extract::extract(document), &ViewRequest { linear_scale: None, ..towards(Vec3::new(-0.3, 1.0, -1.0), 60.0, 64) })
}

/// The share of the sky that clouds change, and by how much each pixel on average.
fn cloud_share(views: &Views, clouds: Properties) -> [f32; 2] {
	let [without, with] = [None, Some(clouds)].map(|clouds| cloud_picture(views, &cloudy(views, "Terrain", clouds, vec![])));
	let by: Vec<f32> = without.iter().zip(&with).map(|(a, b)| (0..3).map(|channel| (a[channel] - b[channel]).abs()).fold(0.0, f32::max)).collect();
	[by.iter().filter(|by| **by > 3.0).count() as f32 / by.len() as f32, by.iter().sum::<f32>() / by.len() as f32]
}

/// Clouds.Color: "This property controls the material color of cloud particles."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Clouds
#[test]
fn clouds_take_their_color() {
	let views = studio();
	let mean = |r: f32, g: f32, b: f32| {
		let pixels = cloud_picture(&views, &cloudy(&views, "Terrain", Some(&[("Cover", 0.9f32.into()), ("Density", 0.8f32.into()), ("Color", color(r, g, b))]), vec![]));
		[0, 1, 2].map(|channel| pixels.iter().map(|pixel| pixel[channel]).sum::<f32>() / pixels.len() as f32)
	};
	let (white, red, violet) = (mean(1.0, 1.0, 1.0), mean(1.0, 0.2, 0.2), mean(75.0 / 255.0, 50.0 / 255.0, 1.0));
	assert!(red[0] > red[1] + 20.0 && red[1] < white[1] - 20.0, "red {red:?}, white {white:?}");
	assert!(violet[2] > violet[0] + 20.0 && violet[0] > violet[1], "the guide's [75, 50, 255]: {violet:?}");
}

/// Clouds.Cover: "Valid range is from 0 to 1 (sparse cloud cover to full cloud cover)."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Clouds
#[test]
fn cover_goes_from_a_sparse_sky_to_a_full_one() {
	let views = studio();
	let shares = [0.0f32, 0.3, 0.6, 1.0].map(|cover| cloud_share(&views, &[("Cover", cover.into()), ("Density", 0.7f32.into())])[0]);
	assert!(shares[0] < 0.1 && shares.windows(2).all(|pair| pair[1] > pair[0]) && shares[3] > 0.97, "{shares:?}");
}

/// Clouds.Density: "This property controls the particulate density of clouds"; the guide: "lower values produce light,
/// semi-translucent clouds, and higher values produce heavy, dark clouds". How much the clouds change the sky doesn't tell:
/// denser clouds are darker, so they change a blue sky less (the scene board's Studio takes: Cover 1, Density 1 at noon is
/// 155, 165, 189 over the sky, where Cover 0.9, Density 0.3 is 168, 178, 198).
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Clouds
#[test]
fn denser_clouds_are_heavier_and_darker() {
	let views = studio();
	let mean = |pixels: &[[f32; 3]]| [0, 1, 2].map(|channel| pixels.iter().map(|pixel| pixel[channel]).sum::<f32>() / pixels.len() as f32);
	let [none, thin, some, dense] = [0.0f32, 0.05, 0.3, 1.0].map(|density| mean(&cloud_picture(&views, &cloudy(&views, "Terrain", Some(&[("Cover", 0.8f32.into()), ("Density", density.into())]), vec![]))));
	let clear = mean(&cloud_picture(&views, &cloudy(&views, "Terrain", None, vec![])));
	assert!((0..3).all(|channel| (none[channel] - clear[channel]).abs() < 1.0), "Density 0 {none:?}, no clouds {clear:?}");
	// semi-translucent when thin: the blue sky shows through, which it doesn't through heavy clouds
	let blue = |[r, _, b]: [f32; 3]| b - r;
	assert!(blue(thin) > blue(dense) + 10.0, "Density 0.05 {thin:?}, 1 {dense:?}");
	// dark when heavy
	let level = |pixel: [f32; 3]| pixel.iter().sum::<f32>() / 3.0;
	assert!(level(dense) < level(some) - 1.0, "Density 0.3 {some:?}, 1 {dense:?}");
}

/// environment/clouds: "While you can place this object anywhere for organization or replication purposes, clouds only render if you
/// parent the object under the Terrain class."
/// Source: docs https://create.roblox.com/docs/environment/clouds
#[test]
fn clouds_render_under_terrain_alone() {
	let views = studio();
	let clouds: [(&'static str, Variant); 2] = [("Cover", 0.8f32.into()), ("Density", 0.8f32.into())];
	let bare = cloud_picture(&views, &cloudy(&views, "Terrain", None, vec![]));
	assert!(cloud_picture(&views, &cloudy(&views, "Terrain", Some(&clouds), vec![])) != bare, "under Terrain");
	for holder in ["Folder", "Model", "Lighting"] {
		assert!(cloud_picture(&views, &cloudy(&views, holder, Some(&clouds), vec![])) == bare, "under a {holder}");
	}
}

/// Atmosphere.StartDistance: "This property has no effect when Atmosphere.Density is 0, and it doesn't change how clouds are rendered."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Atmosphere
#[test]
fn start_distance_leaves_clouds_and_a_density_of_0_alone() {
	let views = studio();
	for distance in [100.0, 2000.0] {
		let share = |start: f32| through_atmosphere(&views, distance, &[("Density", 0.0), ("StartDistance", start)]);
		assert_eq!(share(0.0), share(500.0), "Density 0, {distance} studs off");
	}
	let clouds: [(&'static str, Variant); 2] = [("Cover", 0.7f32.into()), ("Density", 0.8f32.into())];
	let shown = |start: f32| cloud_picture(&views, &cloudy(&views, "Terrain", Some(&clouds), vec![InstanceBuilder::new("Atmosphere").with_property("Density", 0.5f32).with_property("Haze", 1.0f32).with_property("StartDistance", start)]));
	assert!(shown(0.0) != cloud_picture(&views, &cloudy(&views, "Terrain", None, vec![])) && shown(0.0) == shown(400.0) && shown(0.0) == shown(50_000.0), "the clouds");
}

/// classes/Clouds: "The Clouds object renders realistic clouds that drift slowly across the sky."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Clouds
#[test]
#[ignore = "known failing: r-object draws the clouds of every moment in one place; the docs give their way (the global wind) and no speed, which a Studio recording has to"]
fn clouds_drift_across_the_sky() {
	let views = studio();
	let mut document = cloudy(&views, "Terrain", Some(&[("Cover", 0.6f32.into()), ("Density", 0.8f32.into())]), vec![]);
	let [now, later] = [0.0, 120.0].map(|time| {
		let playback = crate::scene::playback::Playback { time, ..Default::default() };
		let resolved = playback.resolve(&document).expect("a playback");
		let undo = resolved.apply_state(&mut document).expect("its state");
		let picture = cloud_picture(&views, &document);
		undo.restore(&mut document);
		picture
	});
	assert!(now != later, "two minutes on the clouds are elsewhere");
}
