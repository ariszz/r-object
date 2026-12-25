//! What Roblox's public documentation (Roblox/creator-docs at 998990ac) says the post-processing effects do to a picture, one
//! test per documented member or rule. Pages: reference/engine/classes/PostEffect, BloomEffect, BlurEffect,
//! ColorCorrectionEffect, ColorGradingEffect, DepthOfFieldEffect and SunRaysEffect, reference/engine/enums/TonemapperPreset,
//! environment/post-processing-effects. The rest of them: docs_light_tests.rs.

use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Color3, Enum, UDim, UDim2, Variant};

use super::docs_light_tests::{Views, grey, lighting, skybox, view};
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};

type Properties<'a> = &'a [(&'static str, Variant)];
type Picture = Vec<[f32; 3]>;

/// Where an effect is put.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Home {
	Lighting,
	CurrentCamera,
	AnotherCamera,
	Part,
}

const SIDE: u32 = 128;

fn board(name: &str, at: Vec3, size: Vec3, color: [u8; 3]) -> PartSpec {
	PartSpec { name: name.into(), cframe: Affine3A::from_translation(at), size, color, cast_shadow: false, ..Default::default() }
}

/// A light board and a black one before a blue sky, off the way to the sun.
fn boards() -> Vec<PartSpec> {
	vec![board("Light", Vec3::new(-12.0, 0.0, -40.0), Vec3::new(14.0, 14.0, 1.0), [240, 200, 120]), board("Dark", Vec3::new(12.0, 0.0, -40.0), Vec3::new(14.0, 14.0, 1.0), [20; 3])]
}

/// `parts` lit by the ambient, the sun 30 degrees up along -Z, with `effects` in their homes.
fn place(views: &Views, parts: &[PartSpec], effects: Vec<(Home, InstanceBuilder)>, properties: Properties) -> Scene {
	let mut model = ModelBuilder::new("Docs");
	let mut holder = None;
	for part in parts {
		holder = Some(model.part(part));
	}
	let root = model.dom.root_ref();
	let workspace = model.child(root, InstanceBuilder::new("Workspace"));
	let other = model.child(workspace, InstanceBuilder::new("Camera").with_name("Other"));
	let current = model.child(workspace, InstanceBuilder::new("Camera"));
	model.set(workspace, "CurrentCamera", Variant::Ref(current));
	let mut all: Vec<(&'static str, Variant)> = vec![("ClockTime", 12.0f32.into()), ("GeographicLatitude", (-36.5f32).into()), ("Ambient", grey(0.6)), ("OutdoorAmbient", grey(0.6))];
	all.extend(properties.iter().cloned());
	let lit = model.child(root, lighting(&all, vec![skybox(views, [[60, 90, 160]; 6])]));
	for (home, effect) in effects {
		let parent = match home {
			Home::Lighting => lit,
			Home::CurrentCamera => current,
			Home::AnotherCamera => other,
			Home::Part => holder.expect("a part"),
		};
		model.child(parent, effect);
	}
	crate::scene::extract::extract(&model.into_document())
}

fn ahead() -> ViewRequest {
	ViewRequest { width: SIDE, height: SIDE, background: Background::Sky, bloom: true, camera: CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.3, -1.0], fov: 70.0 }, ..view(Vec3::ZERO, Vec3::NEG_Z) }
}

fn effect(class: &str, properties: Properties) -> InstanceBuilder {
	InstanceBuilder::new(class).with_properties(properties.iter().cloned())
}

/// The [`boards`] with `effects` in Lighting.
fn with(views: &Views, effects: Vec<InstanceBuilder>) -> Picture {
	views.draw(&place(views, &boards(), effects.into_iter().map(|effect| (Home::Lighting, effect)).collect(), &[]), &ahead())
}

/// An effect of each class that shows in the picture of the [`boards`].
fn strong(class: &str) -> InstanceBuilder {
	match class {
		"BloomEffect" => effect(class, &[("Intensity", 2.0f32.into()), ("Size", 30.0f32.into()), ("Threshold", 0.0f32.into())]),
		"BlurEffect" => effect(class, &[("Size", 24.0f32.into())]),
		"ColorCorrectionEffect" => effect(class, &[("Saturation", (-1.0f32).into())]),
		"ColorGradingEffect" => effect(class, &[("TonemapperPreset", Enum::from_u32(1).into())]),
		"DepthOfFieldEffect" => effect(class, &[("FocusDistance", 5.0f32.into()), ("InFocusRadius", 1.0f32.into()), ("FarIntensity", 1.0f32.into()), ("NearIntensity", 1.0f32.into())]),
		"SunRaysEffect" => effect(class, &[("Intensity", 0.5f32.into()), ("Spread", 0.5f32.into())]),
		_ => panic!("{class}"),
	}
}

/// The most any channel of any pixel differs between two pictures.
fn apart(a: &Picture, b: &Picture) -> f32 {
	a.iter().zip(b).flat_map(|(a, b)| (0..3).map(move |channel| (a[channel] - b[channel]).abs())).fold(0.0, f32::max)
}

/// `class` works in Lighting and in the current camera, while Enabled, and nowhere else.
fn works_enabled_in_lighting_or_the_camera(class: &str) {
	let views = Views::new();
	let shown = |home: Home, enabled: bool| views.draw(&place(&views, &boards(), vec![(home, strong(class).with_property("Enabled", enabled))], &[]), &ahead());
	let bare = with(&views, vec![]);
	let working = shown(Home::Lighting, true);
	assert!(apart(&working, &bare) > 10.0, "{class} in Lighting changes the picture: {}", apart(&working, &bare));
	assert!(shown(Home::CurrentCamera, true) == working, "{class} in the current camera");
	for home in [Home::Lighting, Home::CurrentCamera] {
		assert!(shown(home, false) == bare, "{class} not Enabled in {home:?}");
	}
	for home in [Home::AnotherCamera, Home::Part] {
		assert!(shown(home, true) == bare, "{class} in {home:?}");
	}
}

/// What each picture's effect adds to its own bare picture, at a low and at the highest quality level.
fn changes_with_the_quality_level(class: &str) {
	let views = Views::new();
	let by = |level: u32| {
		let request = ViewRequest { quality: Some(level), ..ahead() };
		let [bare, shown] = [vec![], vec![(Home::Lighting, strong(class))]].map(|effects| views.draw(&place(&views, &boards(), effects, &[]), &request));
		apart(&bare, &shown)
	};
	let (low, high) = (by(1), by(21));
	assert!(high > 10.0 && low < high - 5.0, "{class}: changes {low} at level 1, {high} at 21");
}

/// classes/BloomEffect: "Like other post-processing effects, BloomEffect will only work while Enabled and when
/// parented to Lighting or Workspace.CurrentCamera."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/BloomEffect
#[test]
fn bloom_works_enabled_in_lighting_or_the_camera() {
	works_enabled_in_lighting_or_the_camera("BloomEffect");
}

/// classes/BlurEffect: "Like other post-processing effects, BlurEffect will only work while Enabled and when parented to Lighting or
/// Workspace.CurrentCamera."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/BlurEffect
#[test]
fn blur_works_enabled_in_lighting_or_the_camera() {
	works_enabled_in_lighting_or_the_camera("BlurEffect");
}

/// classes/ColorCorrectionEffect: "Like other post-processing effects, ColorCorrectionEffect will only work while Enabled and when
/// parented to Lighting or Workspace.CurrentCamera."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/ColorCorrectionEffect
#[test]
fn color_correction_works_enabled_in_lighting_or_the_camera() {
	works_enabled_in_lighting_or_the_camera("ColorCorrectionEffect");
}

/// classes/DepthOfFieldEffect: "Like other post-processing effects, DepthOfFieldEffect will only work while Enabled and when parented to
/// Lighting or Workspace.CurrentCamera."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/DepthOfFieldEffect
#[test]
fn depth_of_field_works_enabled_in_lighting_or_the_camera() {
	works_enabled_in_lighting_or_the_camera("DepthOfFieldEffect");
}

/// classes/SunRaysEffect: "Like other post-processing effects, SunRaysEffect will only work while Enabled and when parented to Lighting
/// or Workspace.CurrentCamera."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/SunRaysEffect
#[test]
fn sun_rays_work_enabled_in_lighting_or_the_camera() {
	works_enabled_in_lighting_or_the_camera("SunRaysEffect");
}

/// PostEffect.Enabled: "Toggles whether or not the PostEffect is enabled."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/PostEffect
#[test]
fn every_post_effect_can_be_turned_off() {
	let views = Views::new();
	let bare = with(&views, vec![]);
	for class in ["BloomEffect", "BlurEffect", "ColorCorrectionEffect", "ColorGradingEffect", "DepthOfFieldEffect", "SunRaysEffect"] {
		let [on, off] = [true, false].map(|enabled| with(&views, vec![strong(class).with_property("Enabled", enabled)]));
		assert!(on != bare && off == bare, "{class}");
		assert!(with(&views, vec![strong(class)]) == on, "{class} is on by default");
	}
}

/// classes/PostEffect: "They change how the world looks after it has been rendered." What each pixel shows, not what made it, is what an
/// effect takes: a part, a see-through part, a Neon one and the sky all lose their green and blue to one red tint.
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/PostEffect
#[test]
fn post_effects_change_the_finished_picture() {
	let views = Views::new();
	let mut parts = boards();
	parts.push(PartSpec { transparency: 0.5, ..board("Glassy", Vec3::new(0.0, -6.0, -30.0), Vec3::new(8.0, 8.0, 1.0), [80, 220, 220]) });
	parts.push(PartSpec { material: 288, ..board("Neon", Vec3::new(0.0, 20.0, -40.0), Vec3::new(6.0, 6.0, 1.0), [80, 120, 255]) });
	let shown = |effects: Vec<(Home, InstanceBuilder)>| views.draw(&place(&views, &parts, effects, &[]), &ahead());
	let bare = shown(vec![]);
	let red = shown(vec![(Home::Lighting, effect("ColorCorrectionEffect", &[("TintColor", Color3::new(1.0, 0.0, 0.0).into())]))]);
	for (index, (bare, red)) in bare.iter().zip(&red).enumerate() {
		assert!((bare[0] - red[0]).abs() <= 1.0 && red[1] == 0.0 && red[2] == 0.0, "pixel {index}: {bare:?} turns {red:?}");
	}
}

/// classes/PostEffect: "They do not affect GuiObjects." A ScreenGui's orange half and its half-clear edge keep their colours over a world
/// that every effect changes.
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/PostEffect
#[test]
fn post_effects_leave_guis_alone() {
	use super::gui_files::GuiImage;
	use super::guis::plan;
	let views = Views::new();
	let request = ViewRequest { gui_scale: Some(1.0), ..ahead() };
	let (side, orange) = (SIDE as usize, [230u8, 120, 40, 255]);
	let shown = |effect: Option<InstanceBuilder>| {
		let mut scene = place(&views, &boards(), effect.into_iter().map(|effect| (Home::Lighting, effect)).collect(), &[]);
		let mut gui = ModelBuilder::new("Gui");
		let player_gui = gui.child(gui.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
		gui.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Hud").with_property("ScreenInsets", Enum::from_u32(1)));
		scene.guis = crate::scene::extract::extract(&gui.into_document()).guis;
		assert_eq!(scene.guis.len(), 1);
		// (the GUI's image as r-interface would lay it out: its left half orange, the rest clear)
		let images = plan(&scene, &request.camera.place(None, SIDE, SIDE), &request)
			.into_iter()
			.map(|draw| {
				let (columns, rows) = r_interface::image_size(draw.key.canvas(), draw.key.scale(), draw.key.margin());
				let rgba: Vec<u8> = (0..rows).flat_map(|_| (0..columns).flat_map(|column| if column < columns / 2 { orange } else { [0; 4] })).collect();
				(draw.key, Arc::new(GuiImage::from_rgba(columns, rows, rgba).unwrap()), false)
			})
			.collect();
		let (mut textures, mut warnings, mut skipped) = (Default::default(), Vec::new(), Default::default());
		views.renderer.upload_guis(images, &mut textures, &mut warnings, &mut skipped);
		assert!(warnings.is_empty(), "{warnings:?}");
		let (pending, mut stats) = views.renderer.submit_views(&scene, std::slice::from_ref(&request), None, None, Some((textures, skipped)), None, None).unwrap();
		pending.into_iter().next().unwrap().finish(&mut stats).unwrap().rgba
	};
	let half = |image: &[u8], right: bool| -> Vec<u8> { image.chunks(4).enumerate().filter(|(at, _)| if right { at % side > side / 2 } else { at % side < side / 2 - 1 }).flat_map(|(_, pixel)| pixel.to_vec()).collect() };
	let bare = shown(None);
	assert!(half(&bare, false).chunks(4).all(|pixel| pixel.iter().zip(orange).all(|(shown, orange)| shown.abs_diff(orange) <= 1)), "the GUI's own colour");
	for class in ["BloomEffect", "BlurEffect", "ColorCorrectionEffect", "ColorGradingEffect", "DepthOfFieldEffect", "SunRaysEffect"] {
		let image = shown(Some(strong(class)));
		assert!(half(&image, false) == half(&bare, false), "{class}: the GUI");
		assert!(half(&image, true) != half(&bare, true), "{class}: the world beside it");
	}
}

/// The level of the dark surround `pixels` right of a bright board's edge, with a BloomEffect; without one at `None`.
fn halo(views: &Views, part: PartSpec, bloom: Option<[f32; 3]>, pixels: &[usize]) -> Vec<f32> {
	let effects = bloom.map(|[intensity, size, threshold]| (Home::Lighting, effect("BloomEffect", &[("Intensity", intensity.into()), ("Size", size.into()), ("Threshold", threshold.into())])));
	let mut scene = place(views, &[part], effects.into_iter().collect(), &[]);
	scene.environment.sky = None;
	let request = ViewRequest { width: 800, height: 800, background: Background::Color([0.0; 3]), bloom: true, ..view(Vec3::new(0.0, 0.0, 40.0), Vec3::ZERO) };
	let drawn = views.draw(&scene, &request);
	// the board is 10 of the 29.1 studs across the picture
	let edge = 400 + (5.0f32 / (39.5 * 20f32.to_radians().tan()) * 400.0).ceil() as usize;
	pixels.iter().map(|by| drawn[800 * 400 + edge + by][1]).collect()
}

fn lit_board(level: u8) -> PartSpec {
	board("Board", Vec3::ZERO, Vec3::new(10.0, 10.0, 1.0), [level; 3])
}

/// BloomEffect.Intensity: "Determines the additive blending intensity." Nothing gets darker, and a higher one adds more.
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/BloomEffect
#[test]
fn blooms_intensity_is_how_much_it_adds() {
	let views = Views::new();
	let shown = |intensity: f32| with(&views, vec![effect("BloomEffect", &[("Intensity", intensity.into()), ("Size", 30.0f32.into()), ("Threshold", 0.0f32.into())])]);
	let pictures = [0.0, 0.5, 1.5].map(shown);
	for pair in pictures.windows(2) {
		assert!(pair[0].iter().zip(&pair[1]).all(|(less, more)| (0..3).all(|channel| more[channel] >= less[channel] - 1.0)), "it only adds");
		let mean = |picture: &Picture| picture.iter().map(|pixel| pixel[0]).sum::<f32>() / picture.len() as f32;
		assert!(mean(&pair[1]) > mean(&pair[0]) + 3.0, "{} to {}", mean(&pair[0]), mean(&pair[1]));
	}
}

/// BloomEffect.Size: "Determines the radius of the bloom in pixels."; "Size determines the radius of the bloom effect in pixels in a
/// similar manner to BlurEffect.Size. Larger values create a wider bloom effect"
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/BloomEffect
#[test]
fn blooms_size_is_how_far_it_reaches() {
	let views = Views::new();
	let beside: Vec<usize> = (3..200).collect();
	// how many pixels from the board its glow still is a tenth of what it is right beside it
	let radius = |size: f32| {
		let halo = halo(&views, lit_board(230), Some([1.0, size, 0.0]), &beside);
		assert!(halo[0] > 5.0, "{size}: {}", halo[0]);
		halo.iter().position(|level| *level < halo[0] * 0.3).unwrap_or(halo.len())
	};
	let radii = [8.0, 24.0, 56.0].map(radius);
	assert!(radii[0] < radii[1] && radii[1] < radii[2], "{radii:?}");
}

/// The light behind the recorded bars, in tone-curve input units: what the fog puts over a black sheet 143 studs away. It shows as 1 of
/// 255; six faint sheets recorded before it, with and without a bloom, are drawn to the level with 0.00195 to 0.00215 of it. A
/// BlurEffect blurs √light, where even this counts: on black the bar blurred without a glow would be up to 9 levels darker beside it.
const BEHIND_THE_BAR: f32 = 0.0021;

/// The row through the middle of a 644 x 404 picture of a SurfaceGui 16 pixels wide, white at Brightness 3, its pixels 320 to 336,
/// before the light that lies behind the recorded one, with `effects` in the Lighting.
fn across_a_bright_bar(views: &Views, effects: Vec<InstanceBuilder>) -> Vec<f32> {
	super::plain_frames::draw();
	// 8 pixels a stud
	let away = 404.0 / 16.0 / 20f32.to_radians().tan();
	// a background's colour is squared to light
	let behind = Background::Color([BEHIND_THE_BAR.sqrt(); 3]);
	let request = ViewRequest { width: 644, height: 404, background: behind, bloom: true, ..view(Vec3::new(0.0, 0.0, -away), Vec3::ZERO) };
	let mut model = ModelBuilder::new("Docs");
	let bar = model.part(&board("Bar", Vec3::new(-0.75, 0.0, 0.5), Vec3::new(2.0, 60.0, 1.0), [0; 3]));
	let sheet = InstanceBuilder::new("Frame")
		.with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)))
		.with_property("BackgroundColor3", Color3::new(1.0, 1.0, 1.0))
		.with_property("BorderSizePixel", 0i32);
	model.child(bar, InstanceBuilder::new("SurfaceGui").with_property("Brightness", 3.0f32).with_property("LightInfluence", 0.0f32).with_child(sheet));
	let root = model.dom.root_ref();
	model.child(root, lighting(&[], effects));
	let mut scene = crate::scene::extract::extract(&model.into_document());
	scene.environment.sky = None;
	views.draw(&scene, &request)[644 * 202..644 * 203].iter().map(|pixel| pixel[1]).collect()
}

/// Whether the pixels left of the bar's edge and from the edge in are within `levels` of 255 of the recorded ones.
fn shows_within(levels: f32, what: &str, row: &[f32], outside: &[f32], inside: &[f32]) {
	for (by, level) in outside.iter().enumerate() {
		let got = row[319 - by];
		assert!((got - level).abs() <= levels, "{what}, {} pixels beside the bar: {got} against {level}", by + 1);
	}
	for (by, level) in inside.iter().enumerate() {
		let got = row[320 + by];
		assert!((got - level).abs() <= levels, "{what}, {by} pixels inside the bar: {got} against {level}");
	}
}

/// The glow of a bar as Studio draws it (simulator recordings, Roblox Studio 0.751), under the built-in glow and two Sizes.
/// Source: studio-automation, the recordings render/bloom.rs names
#[test]
fn a_bars_glow_is_the_one_studio_draws() {
	const RECORDED: [(Option<f32>, [f32; 20]); 3] = [
		(None, [156.0, 135.0, 113.0, 91.0, 72.0, 55.0, 40.0, 30.0, 25.0, 21.0, 17.0, 14.0, 11.0, 9.0, 7.0, 5.0, 4.0, 3.0, 2.0, 1.0]),
		(Some(16.0), [107.0, 83.0, 61.0, 41.0, 26.0, 14.0, 6.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
		(Some(56.0), [204.0, 193.0, 182.0, 169.0, 157.0, 145.0, 133.0, 122.0, 113.0, 104.0, 95.0, 87.0, 80.0, 72.0, 65.0, 59.0, 54.0, 49.0, 44.0, 40.0]),
	];
	let views = Views::new();
	for (size, recorded) in RECORDED {
		let effects = size.map(|size| effect("BloomEffect", &[("Intensity", 1.0f32.into()), ("Size", size.into()), ("Threshold", 2.0f32.into())]));
		let row = across_a_bright_bar(&views, effects.into_iter().collect());
		shows_within(2.0, &format!("Size {size:?}"), &row, &recorded, &[]);
		assert!(row[320] > 250.0 && row[335] > 250.0, "Size {size:?}: the bar shows from pixel 320 to 336");
	}
}

/// A BlurEffect blurs the bloom along with the scene that glows (render::post Lit), and nothing it wholly blurs is brighter than the
/// scene target holds: 253. (With the glow on every pixel before the blurred picture is made, 2 levels off beside the bar.)
/// Source: studio-automation, the recordings render/post.rs Lit names
#[test]
fn a_blur_takes_the_glow_along() {
	let views = Views::new();
	let blur = |size: f32| effect("BlurEffect", &[("Size", size.into())]);
	let no_glow = || effect("BloomEffect", &[("Intensity", 0.0f32.into())]);
	let glowing = across_a_bright_bar(&views, vec![blur(24.0)]);
	shows_within(
		1.5,
		"Size 24",
		&glowing,
		&[232.0, 219.0, 202.0, 181.0, 153.0, 117.0, 88.0, 71.0, 53.0, 37.0, 27.0, 22.0, 17.0, 13.0, 10.0, 8.0, 6.0, 5.0, 4.0, 3.0],
		&[240.0, 246.0, 248.0, 250.0, 251.0, 252.0, 253.0, 253.0],
	);
	shows_within(
		1.5,
		"Size 24 without a glow",
		&across_a_bright_bar(&views, vec![blur(24.0), no_glow()]),
		&[199.0, 168.0, 133.0, 100.0, 65.0, 32.0, 16.0, 11.0, 6.0, 3.0, 2.0, 1.0],
		&[219.0, 232.0, 239.0, 243.0, 246.0, 248.0, 249.0, 249.0],
	);
	// under Size 12 part of the sharp picture shows, brighter than 253
	shows_within(
		1.5,
		"Size 6",
		&across_a_bright_bar(&views, vec![blur(6.0)]),
		&[207.0, 161.0, 118.0, 97.0, 77.0, 57.0, 43.0, 34.0, 28.0, 23.0, 18.0, 15.0, 12.0, 10.0, 8.0, 6.0],
		&[250.0, 253.0, 254.0, 254.0, 254.0, 254.0, 254.0, 254.0],
	);
}

/// BloomEffect.Threshold: "Threshold determines how bright a color can be before it blooms. If set to 1, only pure white colors will
/// bloom. If set to 0, all colors will bloom."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/BloomEffect
#[test]
fn blooms_threshold_is_how_bright_a_color_must_be() {
	let views = Views::new();
	let glow = |level: u8, threshold: f32| halo(&views, lit_board(level), Some([2.0, 40.0, threshold]), &[6])[0];
	assert!(glow(60, 0.0) > 1.0 && glow(120, 0.0) > 3.0 && glow(230, 0.0) > 5.0, "0: every colour, {} {} {}", glow(60, 0.0), glow(120, 0.0), glow(230, 0.0));
	assert_eq!([60, 120, 230].map(|level| glow(level, 1.0)), [0.0; 3], "1: none short of white");
	let white = halo(&views, PartSpec { material: 288, ..lit_board(255) }, Some([2.0, 40.0, 1.0]), &[6])[0];
	assert!(white > 5.0, "but a light as white as the screen shows: {white}");
}

/// classes/BloomEffect: "It causes brighter colors to glow, similar to applying the neon Material to everything, including the Sky."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/BloomEffect
#[test]
fn bloom_makes_parts_and_the_sky_glow() {
	let views = Views::new();
	let beside = [6];
	let bare = halo(&views, lit_board(230), None, &beside)[0];
	assert!(halo(&views, lit_board(230), Some([1.0, 40.0, 0.2]), &beside)[0] > bare + 5.0, "a light part glows as Neon does");
	// a black board before a bright sky: the sky's glow lies over its edge
	let black = board("Black", Vec3::new(0.0, 12.0, -40.0), Vec3::new(24.0, 24.0, 1.0), [0; 3]);
	let shown = |bloom: bool| {
		let effects = bloom.then(|| (Home::Lighting, effect("BloomEffect", &[("Intensity", 1.0f32.into()), ("Size", 40.0f32.into()), ("Threshold", 0.0f32.into())])));
		views.draw(&place(&views, std::slice::from_ref(&black), effects.into_iter().collect(), &[]), &ahead())
	};
	let dark = |picture: &Picture| picture.iter().map(|pixel| pixel[2]).fold(f32::MAX, f32::min);
	let (bare, glowing) = (shown(false), shown(true));
	assert!(dark(&bare) < 3.0);
	let lit = bare.iter().zip(&glowing).filter(|(bare, glowing)| bare[2] < 3.0 && glowing[2] > 5.0).count();
	assert!(lit > 50, "{lit} pixels of the board");
}

/// classes/BloomEffect: "Also, it may render differently depending on your Studio settings (see the Quality Level settings in Rendering →
/// Performance)."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/BloomEffect
#[test]
fn bloom_depends_on_the_quality_level() {
	changes_with_the_quality_level("BloomEffect");
}

/// environment/post-processing-effects: "Simulate a camera viewing a bright light and exaggerate its glow (bloom)."
/// Source: docs https://create.roblox.com/docs/environment/post-processing-effects
#[test]
fn bloom_exaggerates_a_bright_lights_glow() {
	let views = Views::new();
	let light = || PartSpec { material: 288, ..lit_board(255) };
	let pixels = [4, 20, 60];
	let (own, exaggerated) = (halo(&views, light(), None, &pixels), halo(&views, light(), Some([3.0, 56.0, 0.5]), &pixels));
	assert!(own[0] > 0.0 && own.iter().zip(&exaggerated).all(|(own, more)| *more > own + 5.0), "{own:?} by itself, {exaggerated:?} with the effect");
}

/// environment/post-processing-effects: "When this effect has a high value, parts with light colors glow."
/// Source: docs https://create.roblox.com/docs/environment/post-processing-effects
#[test]
fn a_high_bloom_makes_light_colored_parts_glow() {
	let views = Views::new();
	let glow = |level: u8, intensity: f32| halo(&views, lit_board(level), Some([intensity, 40.0, 0.2]), &[6])[0];
	assert!(glow(250, 4.0) > 15.0 && glow(250, 4.0) > glow(250, 0.2) + 10.0, "{} high, {} low", glow(250, 4.0), glow(250, 0.2));
	assert!(glow(40, 4.0) < glow(250, 4.0) * 0.2, "a dark part: {}", glow(40, 4.0));
}

/// BlurEffect.Size: "Size controls the blur radius, measured in pixels. The larger the size, the blurrier the screen will become."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/BlurEffect
#[test]
fn a_larger_blur_is_blurrier() {
	let views = Views::new();
	// the steepest step between two pixels of the boards' row
	let request = ViewRequest { width: 512, height: 512, ..ahead() };
	let steepest = |size: f32| {
		let picture = views.draw(&place(&views, &boards(), vec![(Home::Lighting, effect("BlurEffect", &[("Size", size.into())]))], &[]), &request);
		// (the boards stand in the view's lower half)
		picture[512 * 360..512 * 361].windows(2).map(|pair| (pair[0][0] - pair[1][0]).abs()).fold(0.0, f32::max)
	};
	let steps = [0.0, 8.0, 24.0, 56.0].map(steepest);
	assert!(steps[0] > 40.0 && steps.windows(2).all(|pair| pair[1] < pair[0] * 0.8), "{steps:?}");
}

/// classes/BlurEffect: "The BlurEffect applies a Gaussian blur to the entire rendered game world." A thin bright line turns into a bell
/// curve, and no edge of a part, a Neon part or the sky stays sharp.
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/BlurEffect
#[test]
fn the_blur_is_gaussian_and_over_everything() {
	let views = Views::new();
	let line = board("Line", Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.3, 60.0, 0.1), [255; 3]);
	let mut scene = place(&views, &[line], vec![(Home::Lighting, effect("BlurEffect", &[("Size", 24.0f32.into())]))], &[]);
	scene.environment.sky = None;
	let drawn = views.draw(&scene, &ViewRequest { width: 512, height: 512, bloom: false, background: Background::Color([0.0; 3]), ..view(Vec3::new(0.0, 0.0, 40.0), Vec3::ZERO) });
	let levels: Vec<f32> = drawn[512 * 256..512 * 257].iter().map(|pixel| pixel[0]).collect();
	let total: f32 = levels.iter().sum();
	let middle = levels.iter().enumerate().map(|(x, level)| x as f32 * level).sum::<f32>() / total;
	let sigma = (levels.iter().enumerate().map(|(x, level)| (x as f32 - middle).powi(2) * level).sum::<f32>() / total).sqrt();
	let peak = levels.iter().copied().fold(0.0, f32::max);
	assert!(peak > 20.0 && sigma > 2.0, "{peak} high, {sigma} pixels wide");
	for (x, level) in levels.iter().enumerate() {
		let bell = peak * (-(x as f32 - middle).powi(2) / (2.0 * sigma * sigma)).exp();
		assert!((level - bell).abs() < peak * 0.12, "pixel {x}: {level}, a Gaussian's {bell}");
	}
	// the sharp edges of the whole picture, and what is left of them
	let mut parts = boards();
	parts.push(PartSpec { material: 288, ..board("Neon", Vec3::new(0.0, 22.0, -40.0), Vec3::new(8.0, 8.0, 1.0), [80, 120, 255]) });
	parts.push(PartSpec { transparency: 0.4, ..board("Glassy", Vec3::new(0.0, -4.0, -40.0), Vec3::new(5.0, 10.0, 1.0), [255, 60, 60]) });
	let sharpest = |effects: Vec<(Home, InstanceBuilder)>| {
		let picture = views.draw(&place(&views, &parts, effects, &[]), &ViewRequest { bloom: false, ..ahead() });
		let side = SIDE as usize;
		(0..side * side - side).filter(|at| at % side != side - 1).map(|at| (0..3).map(|channel| (picture[at][channel] - picture[at + 1][channel]).abs().max((picture[at][channel] - picture[at + side][channel]).abs())).fold(0.0, f32::max)).fold(0.0, f32::max)
	};
	let (sharp, blurred) = (sharpest(vec![]), sharpest(vec![(Home::Lighting, effect("BlurEffect", &[("Size", 56.0f32.into())]))]));
	assert!(sharp > 80.0 && blurred < sharp * 0.4, "{sharp} a pixel, {blurred} blurred");
}

/// The [`boards`]' light one, dark one and the sky, as a ColorCorrectionEffect leaves them.
fn corrected(views: &Views, properties: Properties) -> [[f32; 3]; 3] {
	let picture = with(views, vec![effect("ColorCorrectionEffect", properties)]);
	let side = SIDE as usize;
	[(side * 84 + 37), (side * 84 + 91), (side * 8 + 8)].map(|at| picture[at])
}

/// ColorCorrectionEffect.Brightness: "Determines by how much the brightness of pixel colors will be shifted."; "This property determines by
/// how much the colors of pixels will be shifted."; environment/post-processing-effects: "Brightness — Sets the brightness of pixels."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/ColorCorrectionEffect
#[test]
fn color_correction_brightness_shifts_every_pixel() {
	let views = Views::new();
	let levels = [-0.4f32, -0.1, 0.0, 0.1, 0.4].map(|brightness| corrected(&views, &[("Brightness", brightness.into())]));
	for at in 0..3 {
		for channel in 0..3 {
			let values = levels.map(|level| level[at][channel]);
			assert!(values.windows(2).all(|pair| pair[1] > pair[0] || (pair[0] == pair[1] && (pair[0] == 0.0 || pair[0] == 255.0))), "place {at}, channel {channel}: {values:?}");
		}
	}
	let plain = with(&views, vec![]);
	assert!(with(&views, vec![effect("ColorCorrectionEffect", &[("Brightness", 0.0f32.into())])]) == plain, "0 shifts nothing");
}

/// ColorCorrectionEffect.Saturation: "This property determines the change in intensity of pixel colors."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/ColorCorrectionEffect
#[test]
fn color_correction_saturation_changes_how_intense_colors_are() {
	let views = Views::new();
	let spread = |color: [f32; 3]| color.iter().copied().fold(f32::MIN, f32::max) - color.iter().copied().fold(f32::MAX, f32::min);
	let levels = [-0.8f32, -0.3, 0.0, 0.3].map(|saturation| corrected(&views, &[("Saturation", saturation.into())]));
	for (at, what) in [(0, "the light board"), (2, "the sky")] {
		let values = levels.map(|level| spread(level[at]));
		assert!(values.windows(2).all(|pair| pair[1] > pair[0] + 2.0), "{what}: {values:?}");
	}
	let grey = levels.map(|level| spread(level[1]));
	assert!(grey.iter().all(|spread| *spread <= 3.0), "a grey has none to change: {grey:?}");
}

/// ColorCorrectionEffect.TintColor: "Determines by how much the RGB channels of pixels are scaled."; "This property determines by what
/// factors the RGB channels of pixel colors are scaled."; environment/post-processing-effects: "TintColor — Determines how much the RGB
/// channels of pixels scale."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/ColorCorrectionEffect
#[test]
fn color_correction_tint_scales_the_channels() {
	let views = Views::new();
	let plain = corrected(&views, &[]);
	for tint in [[0.5f32, 1.0, 1.0], [1.0, 0.25, 0.75], [0.2, 0.4, 0.8]] {
		let shown = corrected(&views, &[("TintColor", Color3::new(tint[0], tint[1], tint[2]).into())]);
		for at in 0..3 {
			for channel in 0..3 {
				let scaled = plain[at][channel] * tint[channel];
				assert!((shown[at][channel] - scaled).abs() <= 2.0, "{tint:?}, place {at}, channel {channel}: {} for {scaled}", shown[at][channel]);
			}
		}
	}
}

/// classes/ColorCorrectionEffect: "ColorCorrectionEffect can be used to adjust several color-related properties at once, including
/// Saturation, TintColor, Brightness and Contrast."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/ColorCorrectionEffect
#[test]
fn one_color_correction_does_all_four_at_once() {
	let views = Views::new();
	let all: [(&'static str, Variant); 4] = [("Saturation", (-0.4f32).into()), ("TintColor", Color3::new(1.0, 0.7, 0.5).into()), ("Brightness", 0.1f32.into()), ("Contrast", 0.3f32.into())];
	let together = with(&views, vec![effect("ColorCorrectionEffect", &all)]);
	for left_out in 0..4 {
		let three: Vec<(&'static str, Variant)> = all.iter().enumerate().filter(|(index, _)| *index != left_out).map(|(_, property)| property.clone()).collect();
		assert!(apart(&with(&views, vec![effect("ColorCorrectionEffect", &three)]), &together) > 5.0, "{} counts among the others", all[left_out].0);
	}
}

/// environment/post-processing-effects: "You can also use this effect to provide player feedback, such as tinting the screen red when their
/// character's health is low."
/// Source: docs https://create.roblox.com/docs/environment/post-processing-effects
#[test]
fn a_tint_in_the_players_camera_reddens_the_whole_screen() {
	let views = Views::new();
	let bare = with(&views, vec![]);
	let hurt = views.draw(&place(&views, &boards(), vec![(Home::CurrentCamera, effect("ColorCorrectionEffect", &[("TintColor", Color3::new(1.0, 0.35, 0.35).into())]))], &[]), &ahead());
	for (index, (bare, hurt)) in bare.iter().zip(&hurt).enumerate() {
		let share = |pixel: &[f32; 3]| pixel[0] / (pixel[0] + pixel[1] + pixel[2]).max(1.0);
		assert!(share(hurt) > share(bare) + 0.1 || bare.iter().all(|level| *level < 12.0), "pixel {index}: {bare:?} turns {hurt:?}");
	}
}

/// How far apart a strong colour's channels are, and a light and a dark grey, under a ColorGradingEffect (`None`: without one).
fn graded(views: &Views, preset: Option<u32>) -> [f32; 2] {
	let parts = [
		board("Colour", Vec3::new(-12.0, 0.0, -40.0), Vec3::new(10.0, 14.0, 1.0), [230, 60, 40]),
		board("Light", Vec3::new(0.0, 0.0, -40.0), Vec3::new(10.0, 14.0, 1.0), [220; 3]),
		board("Dark", Vec3::new(12.0, 0.0, -40.0), Vec3::new(10.0, 14.0, 1.0), [50; 3]),
	];
	let effects = preset.map(|preset| (Home::Lighting, effect("ColorGradingEffect", &[("TonemapperPreset", Enum::from_u32(preset).into())])));
	let picture = views.draw(&place(views, &parts, effects.into_iter().collect(), &[]), &ViewRequest { bloom: false, ..ahead() });
	let side = SIDE as usize;
	let [colour, light, dark] = [37, 64, 91].map(|x| picture[side * 84 + x]);
	// the saturation of the colour: its spread over its highest channel
	let (high, low) = (colour.iter().copied().fold(f32::MIN, f32::max), colour.iter().copied().fold(f32::MAX, f32::min));
	[(high - low) / high, light[0] - dark[0]]
}

/// ColorGradingEffect.TonemapperPreset, Enum.TonemapperPreset.Default: "Sets the tone mapper to use the post-2019 Roblox appearance which
/// provides vivid colors and high contrasts.": the current look, what is drawn without the effect.
/// Source: docs https://create.roblox.com/docs/reference/engine/enums/TonemapperPreset
#[test]
fn the_default_tonemapper_is_the_vivid_current_look() {
	let views = Views::new();
	assert_eq!(graded(&views, Some(0)), graded(&views, None));
	let ([saturation, contrast], [retro_saturation, retro_contrast]) = (graded(&views, Some(0)), graded(&views, Some(1)));
	assert!(saturation > retro_saturation && contrast > retro_contrast, "{saturation} and {contrast}, Retro {retro_saturation} and {retro_contrast}");
}

/// ColorGradingEffect.TonemapperPreset, Enum.TonemapperPreset.Retro: "Sets the tone mapper to imitate the pre-2019 Roblox appearance. Colors
/// look less saturated and there is less contrast between them."
/// Source: docs https://create.roblox.com/docs/reference/engine/enums/TonemapperPreset
#[test]
fn the_retro_tonemapper_is_less_saturated_and_flatter() {
	let views = Views::new();
	let ([saturation, contrast], [retro_saturation, retro_contrast]) = (graded(&views, None), graded(&views, Some(1)));
	assert!(retro_saturation < saturation - 0.02, "saturation {retro_saturation}, {saturation} without");
	assert!(retro_contrast < contrast - 5.0, "contrast {retro_contrast}, {contrast} without");
}

/// How blurred a light strip `distance` studs off is in a picture `height` pixels tall, by what a DepthOfFieldEffect focused 60 studs off
/// within 20 changes of it.
fn defocus(views: &Views, height: u32, distance: f32, near: f32, far: f32) -> f32 {
	let strip = board("Strip", Vec3::new(0.0, 0.0, -distance), Vec3::new(distance * 0.05, distance * 3.0, 0.04), [255; 3]);
	let wall = board("Wall", Vec3::new(0.0, 0.0, -distance - 1.0), Vec3::new(distance * 3.0, distance * 3.0, 1.0), [40; 3]);
	let draw = |effects: Vec<(Home, InstanceBuilder)>| views.draw(&place(views, &[strip.clone(), wall.clone()], effects, &[]), &ViewRequest { width: 320, height, bloom: false, ..view(Vec3::ZERO, Vec3::NEG_Z) });
	let focus = effect("DepthOfFieldEffect", &[("FocusDistance", 60.0f32.into()), ("InFocusRadius", 20.0f32.into()), ("NearIntensity", near.into()), ("FarIntensity", far.into())]);
	apart(&draw(vec![]), &draw(vec![(Home::Lighting, focus)]))
}

/// DepthOfFieldEffect.FarIntensity: "Intensity of the far field blur, moving out in distance from the FocusDistance point plus InFocusRadius
/// value."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/DepthOfFieldEffect
#[test]
fn far_intensity_blurs_past_the_focus() {
	let views = Views::new();
	// tall enough that what the intensity adds spreads past the blur that every intensity over 0.21 has
	let far = [0.0, 0.4, 1.0].map(|intensity| defocus(&views, 558, 400.0, 0.0, intensity));
	assert!(far[0] <= 1.0 && far[1] > 3.0 && far[2] > far[1] + 3.0, "400 studs off: {far:?}");
	assert!(defocus(&views, 180, 8.0, 0.0, 1.0) <= 1.0, "nothing nearer than the focus: {}", defocus(&views, 180, 8.0, 0.0, 1.0));
	assert!(defocus(&views, 180, 60.0, 0.0, 1.0) <= 1.0, "nor in it");
}

/// A blur leaves the middle of a wide even area as bright as it was: of 64 grays under a BlurEffect or a DepthOfFieldEffect about none
/// shows a level less. (In Studio a smooth sky keeps its brightness under a BlurEffect of Size 1 to 12 within 0.03 of a level.)
/// Source: studio-automation, the scene board's post/cc-disabled, blur-1, blur-4 and blur-12
#[test]
fn a_blur_darkens_nothing() {
	let views = Views::new();
	let tiles: Vec<PartSpec> = (0..64u8).map(|tile| board(&format!("Tile {tile}"), Vec3::new(36.0 * (f32::from(tile % 8) - 3.5), 36.0 * (f32::from(tile / 8) - 3.5), -400.0), Vec3::new(36.0, 36.0, 1.0), [40 + 3 * tile; 3])).collect();
	let request = ViewRequest { width: 512, height: 512, bloom: false, ..view(Vec3::ZERO, Vec3::NEG_Z) };
	let middles = |effects: Vec<(Home, InstanceBuilder)>| -> f32 {
		let drawn = views.draw(&place(&views, &tiles, effects, &[]), &request);
		// 8 tiles are 288 studs across, the picture 291
		(0..64).map(|tile| drawn[(32 + 64 * (tile / 8)) * 512 + 32 + 64 * (tile % 8)][1]).sum::<f32>() / 64.0
	};
	let plain = middles(vec![]);
	let far = effect("DepthOfFieldEffect", &[("FocusDistance", 60.0f32.into()), ("InFocusRadius", 20.0f32.into()), ("NearIntensity", 0.0f32.into()), ("FarIntensity", 0.5f32.into())]);
	for (what, blur) in [("Size 4", effect("BlurEffect", &[("Size", 4.0f32.into())])), ("Size 12", effect("BlurEffect", &[("Size", 12.0f32.into())])), ("FarIntensity 0.5", far)] {
		let change = middles(vec![(Home::Lighting, blur)]) - plain;
		assert!(change.abs() < 0.08, "{what}: {change} levels on average");
	}
}

/// The far blur spreads what it blurs evenly to all sides: a white square in the picture's middle looks the same with the picture turned
/// upside down. Its points once lay up to 0.18 pixels off the middle, which moved the blurred sun by as much. (A gray square: the edges of a
/// bright one lose light on two sides, `a_bright_red_edge_loses_light_to_the_left_and_below_under_the_far_blur`.)
#[test]
fn the_far_blur_moves_nothing() {
	let views = Views::new();
	let square = board("Square", Vec3::new(0.0, 0.0, -400.0), Vec3::new(40.0, 40.0, 0.04), [150; 3]);
	let wall = board("Wall", Vec3::new(0.0, 0.0, -401.0), Vec3::new(1200.0, 1200.0, 1.0), [40; 3]);
	for intensity in [0.1f32, 0.38, 0.47, 0.75, 1.0] {
		let focus = effect("DepthOfFieldEffect", &[("FocusDistance", 60.0f32.into()), ("InFocusRadius", 20.0f32.into()), ("NearIntensity", 0.0f32.into()), ("FarIntensity", intensity.into())]);
		let drawn = views.draw(&place(&views, &[square.clone(), wall.clone()], vec![(Home::Lighting, focus)], &[]), &ViewRequest { width: 404, height: 404, bloom: false, ..view(Vec3::ZERO, Vec3::NEG_Z) });
		let most = drawn.iter().zip(drawn.iter().rev()).map(|(here, there)| (here[1] - there[1]).abs()).fold(0.0, f32::max);
		assert!(most <= 1.0, "FarIntensity {intensity}: {most} levels between one side and the other");
	}
}

/// Under the far blur a surface whose red is bright loses light at its left and bottom edges, in every channel, and keeps its right and top
/// ones; a bright green or blue one stays the same on all sides. Recorded with squares of 44 pixels, one channel bright and two dim: at a light
/// of 2.8 to 7.7 in red all three channels lose half a pixel of the square's light, in green or blue none loses a hundredth.
/// Source: studio-automation, simulator recordings of 15 coloured squares, Roblox Studio 0.751
#[test]
fn a_bright_red_edge_loses_light_to_the_left_and_below_under_the_far_blur() {
	let views = Views::new();
	let wall = board("Wall", Vec3::new(0.0, 0.0, -401.0), Vec3::new(1200.0, 1200.0, 1.0), [40; 3]);
	let focus = || effect("DepthOfFieldEffect", &[("FocusDistance", 60.0f32.into()), ("InFocusRadius", 20.0f32.into()), ("NearIntensity", 0.0f32.into()), ("FarIntensity", 0.47f32.into())]);
	// what the right half has over the left and the upper over the lower, in levels times pixels of a line across the square, by channel
	let lost = |color: [u8; 3]| {
		let square = PartSpec { material: 288, ..board("Square", Vec3::new(0.0, 0.0, -400.0), Vec3::new(40.0, 40.0, 0.04), color) };
		let drawn = views.draw(&place(&views, &[square, wall.clone()], vec![(Home::Lighting, focus())], &[]), &ViewRequest { width: 404, height: 404, bloom: false, ..view(Vec3::ZERO, Vec3::NEG_Z) });
		[0, 1, 2].map(|channel| {
			let at = |x: usize, y: usize| drawn[y * 404 + x][channel];
			let over = |difference: &dyn Fn(usize, usize) -> f32| (0..202).flat_map(|out| (192..212).map(move |along| (out, along))).map(|(out, along)| difference(out, along)).sum::<f32>() / 20.0;
			[over(&|out, along| at(403 - out, along) - at(out, along)), over(&|out, along| at(along, out) - at(along, 403 - out))]
		})
	};
	for color in [[255, 255, 255], [255, 90, 90]] {
		let lost = lost(color);
		assert!(lost.iter().flatten().all(|&edge| edge > 20.0), "{color:?}: {lost:?}");
	}
	for color in [[90, 255, 90], [90, 90, 255], [110, 110, 110]] {
		let lost = lost(color);
		assert!(lost.iter().flatten().all(|edge| edge.abs() < 8.0), "{color:?}: {lost:?}");
	}
}

/// DepthOfFieldEffect.NearIntensity: "Intensity of the near field blur, between the camera and the FocusDistance point minus InFocusRadius
/// value."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/DepthOfFieldEffect
#[test]
fn near_intensity_blurs_before_the_focus() {
	let views = Views::new();
	// tall enough that a fifth of the largest blur still spreads past a pixel
	let near = [0.0, 0.1, 0.5].map(|intensity| defocus(&views, 558, 5.0, intensity, 0.0));
	assert!(near[0] <= 1.0 && near[1] > 3.0 && near[2] > near[1] + 3.0, "5 studs off: {near:?}");
	assert!(defocus(&views, 558, 400.0, 1.0, 0.0) <= 1.0, "nothing past the focus: {}", defocus(&views, 558, 400.0, 1.0, 0.0));
	assert!(defocus(&views, 558, 60.0, 1.0, 0.0) <= 1.0, "nor in it");
}

/// classes/DepthOfFieldEffect: "Also, it may render differently on low-end devices or depending on your Studio settings (see the Quality
/// Level settings in Rendering → Performance)."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/DepthOfFieldEffect
#[test]
fn depth_of_field_depends_on_the_quality_level() {
	changes_with_the_quality_level("DepthOfFieldEffect");
}

/// classes/SunRaysEffect: "Also, it may not render on low-end devices, and it may render differently depending on your Studio settings (see
/// the Quality Level settings in Rendering → Performance)."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/SunRaysEffect
#[test]
fn sun_rays_depend_on_the_quality_level() {
	changes_with_the_quality_level("SunRaysEffect");
}

/// classes/BlurEffect: "Also, it may render differently on low-end devices and/or depending on your Studio settings (see the Quality Level
/// settings in Rendering → Performance)."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/BlurEffect
/// Under level 12 Studio ends a large Size's blur sooner (post::BLUR_OWN_REACH_FROM_LEVEL), so past an edge the picture is as without one.
#[test]
fn blur_depends_on_the_quality_level() {
	let views = Views::new();
	let [low, high] = [1, 21].map(|level| {
		let request = ViewRequest { width: 1280, height: 720, quality: Some(level), ..ahead() };
		let [bare, shown] = [vec![], vec![(Home::Lighting, effect("BlurEffect", &[("Size", 56.0f32.into())]))]].map(|effects| views.draw(&place(&views, &boards(), effects, &[]), &request));
		bare.iter().zip(&shown).filter(|(bare, shown)| (0..3).any(|channel| (bare[channel] - shown[channel]).abs() > 2.0)).count()
	});
	assert!(low > 1000 && low * 5 < high * 4, "pixels a BlurEffect changes: {low} at level 1, {high} at 21");
}

/// classes/ColorCorrectionEffect: "Also, it may render differently depending on your Studio settings (see Editor Quality Level in
/// Rendering)."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/ColorCorrectionEffect
/// Studio 0.751.0.7511593 draws it alike at all levels: tiles in flat light under one, with and without a BlurEffect, are at most 1 of 255 apart
/// between levels 1, 11, 16 and 21 (studio-public-api effects-by-quality; recorded_blur_tests.rs holds levels of it).
#[test]
fn color_correction_is_the_same_at_every_quality_level() {
	let views = Views::new();
	let shown = |level: u32, corrected: bool| {
		let effects = if corrected { vec![(Home::Lighting, effect("ColorCorrectionEffect", &[("Brightness", 0.1f32.into()), ("Contrast", (-0.3f32).into()), ("Saturation", (-0.5f32).into())]))] } else { vec![] };
		let flat: Properties = &[("Brightness", 0.0f32.into()), ("EnvironmentDiffuseScale", 0.0f32.into()), ("EnvironmentSpecularScale", 0.0f32.into())];
		let picture = views.draw(&place(&views, &boards(), effects, flat), &ViewRequest { quality: Some(level), ..ahead() });
		// the middle of each board, and the sky between them (the camera looks a little up)
		[0.274, 0.5, 0.726].map(|across| picture[(SIDE * 5 / 7 * SIDE) as usize + (across * SIDE as f32) as usize])
	};
	let highest = shown(21, true);
	for (at, (bare, corrected)) in shown(21, false).iter().zip(&highest).enumerate().filter(|(at, _)| *at != 1) {
		assert!((0..3).any(|channel| (bare[channel] - corrected[channel]).abs() > 5.0), "board {at} without the effect: {bare:?}, with it {corrected:?}");
	}
	for level in [1, 6, 11, 12, 16] {
		let shown = shown(level, true);
		assert!(shown.iter().flatten().zip(highest.iter().flatten()).all(|(a, b)| (a - b).abs() <= 1.0), "level {level}: {shown:?}, at 21 {highest:?}");
	}
}

/// environment/post-processing-effects: "Depending on your Studio settings, some effects may not appear. To increase your rendering quality
/// level: ... Set it to the highest level."
/// Source: docs https://create.roblox.com/docs/environment/post-processing-effects
#[test]
fn every_effect_appears_at_the_highest_quality_level_and_some_not_at_the_lowest() {
	let views = Views::new();
	let classes = ["BloomEffect", "BlurEffect", "ColorCorrectionEffect", "ColorGradingEffect", "DepthOfFieldEffect", "SunRaysEffect"];
	let appear = |level: u32| {
		let request = ViewRequest { quality: Some(level), ..ahead() };
		let shown = |effects: Vec<(Home, InstanceBuilder)>| views.draw(&place(&views, &boards(), effects, &[]), &request);
		let bare = shown(vec![]);
		classes.map(|class| apart(&bare, &shown(vec![(Home::Lighting, strong(class))])) > 2.0)
	};
	assert_eq!(appear(21), [true; 6]);
	assert!(appear(1).contains(&false), "{:?}", appear(1));
}

/// What a SunRaysEffect adds to each pixel of a view 90 degrees wide, whose middle is the sun at 12 and [`SUN_AHEAD`], of the sky and
/// `parts`.
fn rays(views: &Views, intensity: f32, spread: f32, latitude: f32, time: f32, parts: &[PartSpec]) -> Vec<f32> {
	let request = ViewRequest { width: SIDE, height: SIDE, background: Background::Sky, bloom: false, camera: CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.5, -0.866], fov: 90.0 }, ..view(Vec3::ZERO, Vec3::NEG_Z) };
	let shown = |effects: Vec<(Home, InstanceBuilder)>| views.draw(&place(views, parts, effects, &[("GeographicLatitude", latitude.into()), ("ClockTime", time.into())]), &request);
	let rays = effect("SunRaysEffect", &[("Intensity", intensity.into()), ("Spread", spread.into())]);
	let (bare, lit) = (shown(vec![]), shown(vec![(Home::Lighting, rays)]));
	bare.iter().zip(&lit).map(|(bare, lit)| (0..3).map(|channel| lit[channel] - bare[channel]).sum::<f32>()).collect()
}

/// The pixel where the rays are the strongest, across and down: the middle of those within a tenth of the most.
fn brightest(rays: &[f32]) -> [f32; 2] {
	let most = rays.iter().copied().fold(0.0, f32::max);
	let (mut sum, mut count) = ([0.0; 2], 0.0);
	for (at, level) in rays.iter().enumerate() {
		if *level > most * 0.9 {
			sum[0] += (at % SIDE as usize) as f32;
			sum[1] += (at / SIDE as usize) as f32;
			count += 1.0;
		}
	}
	sum.map(|sum| sum / count)
}

const SUN_AHEAD: f32 = -36.5;

/// SunRaysEffect.Intensity: "Intensity determines the opacity of the sun rays. Values closer to 0 are less visible, while values closer to 1
/// become more visible."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/SunRaysEffect
#[test]
fn sun_rays_intensity_is_how_visible_they_are() {
	let views = Views::new();
	let sums = [0.0, 0.05, 0.25, 1.0].map(|intensity| rays(&views, intensity, 0.5, SUN_AHEAD, 12.0, &[]).iter().sum::<f32>() / (SIDE * SIDE) as f32);
	assert!(sums[0] == 0.0 && sums.windows(2).all(|pair| pair[1] > pair[0] + 1.0), "{sums:?}");
}

/// SunRaysEffect.Spread: "Spread determines how wide the sun rays will spread across the sky. Its value should be set between 0 and 1 as
/// values outside that range have undefined behavior."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/SunRaysEffect
#[test]
fn sun_rays_spread_is_how_wide_they_are() {
	let views = Views::new();
	// the share of the rays 25 degrees and more from the sun, which is in the view's middle
	let wide = |spread: f32| {
		let rays = rays(&views, 0.05, spread, SUN_AHEAD, 12.0, &[]);
		let outside = |at: usize| {
			let half = SIDE as f32 / 2.0;
			((at % SIDE as usize) as f32 - half).hypot((at / SIDE as usize) as f32 - half) > half * 25f32.to_radians().tan()
		};
		rays.iter().enumerate().filter(|(at, _)| outside(*at)).map(|(_, level)| level).sum::<f32>() / rays.iter().sum::<f32>()
	};
	let shares = [0.1, 0.4, 0.7, 1.0].map(wide);
	assert!(shares.windows(2).all(|pair| pair[1] > pair[0] + 0.02), "{shares:?}");
}

/// classes/SunRaysEffect: "The SunRaysEffect renders a halo of light around sun."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/SunRaysEffect
#[test]
fn sun_rays_are_a_halo_around_the_sun() {
	let views = Views::new();
	let rays = rays(&views, 0.1, 0.6, SUN_AHEAD, 12.0, &[]);
	let half = SIDE as usize / 2;
	let at = |x: usize, y: usize| rays[y * SIDE as usize + x];
	for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
		let out = [10i32, 25, 45, 60].map(|by| at((half as i32 + dx * by) as usize, (half as i32 + dy * by) as usize));
		assert!(out.windows(2).all(|pair| pair[0] > pair[1]) && out[2] > 0.0, "fading outwards on every side: {out:?}");
	}
}

/// environment/post-processing-effects: "Render a halo of light that moves with the sun (sun rays)."
/// Source: docs https://create.roblox.com/docs/environment/post-processing-effects
#[test]
fn the_halo_moves_with_the_sun() {
	let views = Views::new();
	// where the view shows the sun: 1 across the 45 degrees either side of its middle
	let camera = CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.5, -0.866], fov: 90.0 }.place(None, SIDE, SIDE);
	let half = SIDE as f32 / 2.0;
	for (latitude, time) in [(SUN_AHEAD, 12.0), (SUN_AHEAD, 10.5), (SUN_AHEAD, 13.0), (-20.0, 12.0)] {
		let clip = camera.view_projection(1.0) * environment::sun_direction(time, latitude).extend(0.0);
		let sun = [half + clip.x / clip.w * half, half - clip.y / clip.w * half];
		let halo = brightest(&rays(&views, 0.05, 0.15, latitude, time, &[]));
		assert!((halo[0] - sun[0]).hypot(halo[1] - sun[1]) < 5.0, "at {time}, latitude {latitude}: the halo at {halo:?}, the sun at {sun:?}");
	}
}

/// environment/post-processing-effects: "Objects between the player's camera and the sun shape this effect, allowing for realistic visuals of
/// light and shadow."
/// Source: docs https://create.roblox.com/docs/environment/post-processing-effects
#[test]
fn what_stands_before_the_sun_shapes_the_halo() {
	let views = Views::new();
	let sun = environment::sun_direction(12.0, SUN_AHEAD) * 60.0;
	let blocker = |side: f32, off: Vec3| board("Blocker", sun + off, Vec3::new(side, side, 1.0), [0; 3]);
	let total = |parts: &[PartSpec]| rays(&views, 0.1, 0.5, SUN_AHEAD, 12.0, parts);
	let (open, half_hidden, hidden) = (total(&[]), total(&[blocker(60.0, Vec3::X * 30.0)]), total(&[blocker(60.0, Vec3::ZERO)]));
	let sum = |rays: &[f32]| rays.iter().sum::<f32>();
	assert!(sum(&hidden) < sum(&open) * 0.5 && sum(&hidden) < sum(&half_hidden) && sum(&half_hidden) < sum(&open), "{} open, {} half hidden, {} hidden", sum(&open), sum(&half_hidden), sum(&hidden));
	// a wall before its right half leaves the halo to the left
	let side = SIDE as usize;
	let half = |rays: &[f32], right: bool| rays.iter().enumerate().filter(|(at, _)| (at % side >= side / 2) == right).map(|(_, level)| level).sum::<f32>();
	assert!(half(&half_hidden, true) < half(&half_hidden, false), "{} right, {} left", half(&half_hidden, true), half(&half_hidden, false));
}
