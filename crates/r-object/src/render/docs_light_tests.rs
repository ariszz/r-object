//! What Roblox's public documentation (Roblox/creator-docs at 922ac3d7) says about how Lighting, its children and light
//! sources look, one test per quoted sentence. What is read from the properties: `scene/docs_light_tests.rs`.

use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Color3, Enum, Variant};

use super::fixture_state::{FixtureState, file_uri};
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use crate::scene::environment::{Atmosphere, Sky};

#[doc(hidden)]
pub struct Views {
	#[doc(hidden)]
	pub renderer: Renderer,
	#[doc(hidden)]
	pub state: FixtureState,
}

impl Views {
	#[doc(hidden)]
	pub fn new() -> Self {
		Self::with_studio(&[])
	}

	/// A renderer whose Studio holds `files` alone (their paths in its content folder), whatever is installed here.
	#[doc(hidden)]
	pub fn with_studio(files: &[(&str, Vec<u8>)]) -> Self {
		let state = FixtureState::new("docs-light");
		let content = state.path().join("content");
		std::fs::create_dir_all(&content).unwrap();
		for (name, bytes) in files {
			let path = content.join(name);
			std::fs::create_dir_all(path.parent().unwrap()).unwrap();
			std::fs::write(path, bytes).unwrap();
		}
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, studio_content: Some(content), ..r_object_assets::AssetConfig::new(state.path()) });
		Self { renderer: Renderer::new(gpu, assets).expect("a renderer"), state }
	}

	#[doc(hidden)]
	pub fn draw(&self, scene: &Scene, view: &ViewRequest) -> Vec<[f32; 3]> {
		let (images, _) = self.renderer.render(scene, std::slice::from_ref(view)).expect("a render");
		images[0].rgba.chunks(4).map(|pixel| [pixel[0] as f32, pixel[1] as f32, pixel[2] as f32]).collect()
	}

	/// The picture's middle pixel, 0 to 255.
	#[doc(hidden)]
	pub fn middle(&self, scene: &Scene, view: &ViewRequest) -> [f32; 3] {
		self.draw(scene, view)[((view.height / 2) * view.width + view.width / 2) as usize]
	}
}

#[doc(hidden)]
pub fn view(eye: Vec3, target: Vec3) -> ViewRequest {
	ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: eye.to_array(), target: target.to_array(), fov: 40.0 }, background: Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() }
}

#[doc(hidden)]
pub const UP: Vec3 = Vec3::new(0.0, 40.0, 1.0);

/// A Lighting without any light but what `properties` and `children` give it.
#[doc(hidden)]
pub fn lighting(properties: &[(&'static str, Variant)], children: Vec<InstanceBuilder>) -> InstanceBuilder {
	let dark: [(&'static str, Variant); 7] = [
		("LightingStyle", Enum::from_u32(0).into()),
		("PrioritizeLightingQuality", true.into()),
		("Brightness", 0.0f32.into()),
		("OutdoorAmbient", Color3::new(0.0, 0.0, 0.0).into()),
		("GlobalShadows", false.into()),
		("EnvironmentDiffuseScale", 0.0f32.into()),
		("EnvironmentSpecularScale", 0.0f32.into()),
	];
	InstanceBuilder::new("Lighting").with_properties(dark).with_properties(properties.iter().cloned()).with_children(children)
}

/// `parts` under a [`lighting`].
#[doc(hidden)]
pub fn scene(parts: &[PartSpec], properties: &[(&'static str, Variant)], children: Vec<InstanceBuilder>) -> Scene {
	let mut model = ModelBuilder::new("Docs");
	for part in parts {
		model.part(part);
	}
	let root = model.dom.root_ref();
	model.child(root, lighting(properties, children));
	crate::scene::extract::extract(&model.into_document())
}

#[doc(hidden)]
pub fn grey(level: f32) -> Variant {
	Color3::new(level, level, level).into()
}

/// A slab whose top is at the origin's height, drawn whole by a [`view`] of the origin.
#[doc(hidden)]
pub fn slab(color: [u8; 3]) -> PartSpec {
	PartSpec { name: "Slab".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -2.0, 0.0)), size: Vec3::new(80.0, 4.0, 80.0), color, cast_shadow: false, ..Default::default() }
}

/// A Sky without sun, moon or stars whose six images are each one colour: Bk, Dn, Ft, Lf, Rt, Up (they look along +Z, -Y,
/// -Z, +X, -X and +Y: environment::roblox_sky_direction).
#[doc(hidden)]
pub fn skybox(views: &Views, colors: [[u8; 3]; 6]) -> InstanceBuilder {
	const FACES: [&str; 6] = ["SkyboxBk", "SkyboxDn", "SkyboxFt", "SkyboxLf", "SkyboxRt", "SkyboxUp"];
	let mut sky = InstanceBuilder::new("Sky").with_property("CelestialBodiesShown", false);
	for (name, color) in FACES.into_iter().zip(colors) {
		sky = sky.with_property(name, rbx_dom_weak::types::ContentId::from(plain_image(views, color).as_str()));
	}
	sky
}

/// The address of an image of one colour.
#[doc(hidden)]
pub fn plain_image(views: &Views, [r, g, b]: [u8; 3]) -> String {
	let name = format!("plain-{r}-{g}-{b}.png");
	let path = views.state.path().join(&name);
	if !path.exists() {
		crate::output::write_png(&path, 8, 8, &[r, g, b, 255].repeat(64), true).unwrap();
	}
	file_uri(&path)
}

#[test]
fn one_ambient_lights_everything_without_global_shadows() {
	// reference/engine/classes/Lighting: "when `Class.Lighting.GlobalShadows|GlobalShadows` is disabled, there is no distinction
	// between areas occluded from the sky and non-occluded areas. In this case, `OutdoorAmbient` will be ignored and the hue
	// from the `Class.Lighting.Ambient|Ambient` property will be applied everywhere."
	// Studio does draw no distinction, but with OutdoorAmbient raised to Ambient, not with Ambient alone: recording
	// 3d-light/fog/2026-12-16-115907-1d33a3 (Ambient 70, OutdoorAmbient 128, GlobalShadows off) shows a floor and white
	// pillars before the fog starts as bright as OutdoorAmbient 128 lights them.
	let views = Views::new();
	let roof = PartSpec { name: "Roof".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 20.0, 0.0)), size: Vec3::new(400.0, 1.0, 400.0), color: [200; 3], cast_shadow: false, ..Default::default() };
	let under = Vec3::new(0.0, 15.0, 1.0);
	let shown = |ambient: [f32; 3], outdoor: f32, shadows: bool, roofed: bool| {
		let [r, g, b] = ambient;
		let parts = if roofed { vec![slab([200; 3]), roof.clone()] } else { vec![slab([200; 3])] };
		let eye = if roofed { under } else { UP };
		views.middle(&scene(&parts, &[("Ambient", Color3::new(r, g, b).into()), ("OutdoorAmbient", grey(outdoor)), ("GlobalShadows", shadows.into())], vec![]), &view(eye, Vec3::ZERO))
	};
	let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1.0);
	let hued = [0.6, 0.45, 0.3];
	let alone = shown(hued, 0.0, false, false);
	assert!(alone[0] > alone[1] && alone[1] > alone[2] && alone[2] > 5.0, "Ambient's own hue: {alone:?}");
	// OutdoorAmbient above Ambient in every channel: its grey lights the open, as Ambient set to it does
	let raised = shown(hued, 0.8, false, false);
	assert!(close(raised, shown([0.8; 3], 0.0, false, false)), "OutdoorAmbient raised to Ambient: {raised:?}");
	// and the roofed alike
	assert!(close(shown(hued, 0.8, false, true), shown([0.8; 3], 0.0, false, true)), "no distinction under a roof");
	// OutdoorAmbient below Ambient leaves Ambient's hue
	assert!(close(shown(hued, 0.1, false, false), alone), "Ambient wins where it is brighter");
}

#[test]
fn outdoor_ambient_is_at_least_ambient() {
	// reference/engine/classes/Lighting, OutdoorAmbient: "The effective `OutdoorAmbient` value is clamped to be greater than or
	// equal to `Class.Lighting.Ambient|Ambient` in all channels"
	let views = Views::new();
	let shown = |ambient: [f32; 3], outdoor: [f32; 3]| {
		let color = |[r, g, b]: [f32; 3]| Variant::from(Color3::new(r, g, b));
		views.middle(&scene(&[slab([200; 3])], &[("Ambient", color(ambient)), ("OutdoorAmbient", color(outdoor)), ("GlobalShadows", true.into())], vec![]), &view(UP, Vec3::ZERO))
	};
	let (clamped, effective) = (shown([0.6, 0.1, 0.3], [0.2, 0.5, 0.3]), shown([0.0; 3], [0.6, 0.5, 0.3]));
	assert!(clamped.iter().zip(effective).all(|(a, b)| (a - b).abs() <= 1.0), "{clamped:?} against {effective:?}");
}

/// The level of a flat block's top and of its underside at `time`, the sun or the moon overhead.
#[doc(hidden)]
pub fn top_and_bottom(views: &Views, time: f32, properties: &[(&'static str, Variant)]) -> [[f32; 3]; 2] {
	let mut all = vec![("ClockTime", Variant::from(time)), ("GeographicLatitude", 23.5f32.into()), ("Brightness", (if time == 12.0 { 1.0f32 } else { 4.0 }).into())];
	all.extend(properties.iter().cloned());
	let scene = scene(&[PartSpec { cframe: Affine3A::IDENTITY, ..slab([200; 3]) }], &all, vec![]);
	[40.0, -40.0].map(|y| views.middle(&scene, &view(Vec3::new(0.0, y, 1.0), Vec3::ZERO)))
}

#[test]
fn color_shift_top_colours_the_faces_towards_the_sun_only() {
	// reference/engine/classes/Lighting, ColorShift_Top: "Where the sun is directly overhead a `Class.BasePart`, the shift in
	// color will only apply to the top surface."
	let views = Views::new();
	// (this style lights the faces turned away from the sun too)
	let style = [("LightingStyle", Variant::from(Enum::from_u32(1))), ("PrioritizeLightingQuality", false.into())];
	let [plain_top, plain_bottom] = top_and_bottom(&views, 12.0, &style);
	assert!(plain_bottom[0] > 10.0, "{plain_bottom:?}");
	let [soft, quality] = style;
	let [top, bottom] = top_and_bottom(&views, 12.0, &[soft, quality, ("ColorShift_Top", Color3::new(1.0, 0.0, 0.0).into())]);
	assert!(top[0] - top[2] > plain_top[0] - plain_top[2] + 20.0, "{top:?} against {plain_top:?}");
	assert_eq!(bottom, plain_bottom);
}

#[test]
fn color_shift_bottom_colours_the_faces_away_from_the_sun_only() {
	// reference/engine/classes/Lighting, ColorShift_Bottom: "The hue represented in light reflected in the opposite surfaces to
	// those facing the sun or moon."; "Where the sun is directly overhead a `Class.BasePart`, the shift in color will only apply
	// to the bottom surface. This effect can be increased or reduced by altering `Class.Lighting.Brightness|Brightness`."; "the
	// influence of `ColorShift_Bottom` can be very hard to identify when `Class.Lighting.GlobalShadows|GlobalShadows` is enabled"
	let views = Views::new();
	let blue = ("ColorShift_Bottom", Variant::from(Color3::new(0.0, 0.0, 1.0)));
	let tint = |pixel: [f32; 3]| pixel[2] - pixel[0];
	let [plain_top, _] = top_and_bottom(&views, 12.0, &[]);
	let [top, bottom] = top_and_bottom(&views, 12.0, std::slice::from_ref(&blue));
	assert_eq!(top, plain_top);
	assert!(tint(bottom) > 20.0, "{bottom:?}");
	let [_, dimmer] = top_and_bottom(&views, 12.0, &[blue.clone(), ("Brightness", 0.25f32.into())]);
	assert!(tint(dimmer) < tint(bottom) - 5.0 && tint(dimmer) > 0.0, "Brightness 0.25: {dimmer:?}, 1: {bottom:?}");
	let [_, shadowed] = top_and_bottom(&views, 12.0, &[blue, ("GlobalShadows", true.into())]);
	assert!(tint(shadowed) > 0.0 && tint(shadowed) < tint(bottom) * 0.6, "GlobalShadows on: {shadowed:?}, off: {bottom:?}");
}

#[test]
fn exposure_compensation_doubles_per_step_and_stops_at_5() {
	// reference/engine/classes/Lighting, ExposureCompensation: "has a range from `-5` to `5`. A value of `1` indicates twice as
	// much exposure and `-1` means half as much exposure."
	let views = Views::new();
	let light = |exposure: f32, scale: f32| {
		let request = ViewRequest { linear_scale: Some(scale), ..view(UP, Vec3::ZERO) };
		let shown = views.middle(&scene(&[slab([200; 3])], &[("Ambient", grey(0.5)), ("ExposureCompensation", exposure.into())], vec![]), &request)[0] / 255.0;
		shown * shown
	};
	let one = light(0.0, 1.0);
	assert!(one > 0.02 && one < 0.4, "{one}");
	assert!((light(1.0, 1.0) / one - 2.0).abs() < 0.06 && (light(-1.0, 1.0) / one - 0.5).abs() < 0.03, "{} {one} {}", light(1.0, 1.0), light(-1.0, 1.0));
	assert_eq!(light(7.0, 0.05), light(5.0, 0.05));
	assert_eq!(light(-7.0, 20.0), light(-5.0, 20.0));
	assert!(light(5.0, 0.05) > light(4.5, 0.05) && light(-5.0, 20.0) < light(-4.5, 20.0));
}

#[test]
fn ambient_occlusion_intensity_scales_the_darkening() {
	// reference/engine/classes/Lighting, AmbientOcclusionIntensity: "The range is `0` to `1` with a default of `1`. This property
	// scales all ambient occlusion equally: `0` turns ambient occlusion off on all devices and `1` applies it fully."
	let views = Views::new();
	let floor = PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(100.0, 1.0, 100.0), color: [220; 3], ..Default::default() };
	let block = PartSpec { name: "Box".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 4.0, 0.0)), size: Vec3::splat(8.0), color: [220; 3], ..Default::default() };
	let corner = |intensity: Option<f32>| {
		let mut properties = vec![("Ambient", grey(0.6))];
		properties.extend(intensity.map(|intensity| ("AmbientOcclusionIntensity", Variant::from(intensity))));
		let request = ViewRequest { width: 320, height: 180, ..view(Vec3::new(0.0, 20.0, 30.0), Vec3::new(0.0, 0.0, 4.3)) };
		views.middle(&scene(&[floor.clone(), block.clone()], &properties, vec![]), &request)[0]
	};
	let (full, none) = (corner(None), corner(Some(0.0)));
	assert!(full < none - 6.0, "by default the floor by the box is darkened: {full} against {none}");
	assert_eq!((corner(Some(1.0)), corner(Some(3.0)), corner(Some(-1.0))), (full, full, none));
	let half = corner(Some(0.5));
	assert!(half > full + 2.0 && half < none - 2.0, "half of it: {full}, {half}, {none}");
}

/// Two boards 2 apart across the view, a black one and a white one, facing the camera at the origin `distance` away.
fn boards(distance: f32) -> [PartSpec; 2] {
	let width = distance * 0.2;
	[(-0.5, [0; 3]), (0.5, [255; 3])].map(|(side, color)| PartSpec {
		name: format!("Board{side}"),
		cframe: Affine3A::from_translation(Vec3::new(side * width, 0.0, -distance - 0.5)),
		size: Vec3::new(width, width, 1.0),
		color,
		cast_shadow: false,
		..Default::default()
	})
}

/// The [`boards`]' levels, black first.
fn board_levels(views: &Views, distance: f32, properties: &[(&'static str, Variant)], children: Vec<InstanceBuilder>) -> [f32; 2] {
	let mut all = vec![("Ambient", grey(0.5))];
	all.extend(properties.iter().cloned());
	let pixels = views.draw(&scene(&boards(distance), &all, children), &ViewRequest { width: 65, height: 65, ..view(Vec3::ZERO, Vec3::NEG_Z) });
	// (right of the picture is +X here: the camera looks along -Z)
	[65 * 32 + 28, 65 * 32 + 36].map(|at| pixels[at][0])
}

#[test]
fn fog_starts_at_fog_start_and_is_opaque_at_fog_end() {
	// reference/engine/classes/Lighting: FogStart, "The depth ... at which fog begins to show"; FogEnd, "at which fog will be
	// completely opaque"
	let views = Views::new();
	let fog = |start: f32, end: f32| board_levels(&views, 100.0, &[("FogColor", grey(0.6)), ("FogStart", start.into()), ("FogEnd", end.into())], vec![]);
	let clear = fog(1.0e5, 2.0e5);
	assert!(clear[0] < 10.0 && clear[1] > 60.0, "{clear:?}");
	assert_eq!(fog(105.0, 300.0), clear, "nearer than FogStart");
	let opaque = fog(10.0, 95.0);
	assert!(opaque[0] > 60.0 && (opaque[0] - opaque[1]).abs() <= 1.0, "past FogEnd both boards are the fog: {opaque:?}");
	let between = fog(10.0, 250.0);
	assert!(between[0] > clear[0] + 10.0 && between[1] - between[0] > 5.0, "{between:?}");
}

/// The share of a surface's own light that reaches the camera through an Atmosphere: the light between the two [`boards`].
#[doc(hidden)]
pub fn through_atmosphere(views: &Views, distance: f32, properties: &[(&'static str, f32)]) -> f32 {
	let atmosphere = InstanceBuilder::new("Atmosphere").with_properties(properties.iter().map(|&(name, value)| (name, Variant::from(value))));
	let difference = |children: Vec<InstanceBuilder>| {
		let mut scene = scene(&boards(distance), &[("Ambient", grey(0.5))], children);
		// (a black sky: no textures to load, and no light of its own)
		scene.environment.sky = scene.environment.sky.take().map(|sky| Sky { celestial_bodies_shown: false, ..sky });
		let pixels = views.draw(&scene, &ViewRequest { width: 65, height: 65, linear_scale: Some(1.0), ..view(Vec3::ZERO, Vec3::NEG_Z) });
		let light = |at: usize| (pixels[at][0] / 255.0).powi(2);
		light(65 * 32 + 36) - light(65 * 32 + 28)
	};
	difference(vec![InstanceBuilder::new("Sky"), atmosphere]) / difference(vec![InstanceBuilder::new("Sky")])
}

#[test]
fn a_denser_atmosphere_obscures_more() {
	// reference/engine/classes/Atmosphere, Density: "The higher the density, the more particles and the more in-game
	// objects/terrain will be obscured by them."
	let views = Views::new();
	let shares = [0.0, 0.3, 0.4, 0.6].map(|density| through_atmosphere(&views, 200.0, &[("Density", density)]));
	assert!((shares[0] - 1.0).abs() < 0.03 && shares.windows(2).all(|pair| pair[1] < pair[0] - 0.01), "{shares:?}");
}

#[test]
fn atmosphere_fog_begins_at_start_distance() {
	// reference/engine/classes/Atmosphere, StartDistance: "In-game objects/terrain closer than this distance are not obscured by
	// fog. Beyond it, fog builds up just as it does from the camera when this value is `0`"; "The default of `0` starts the fog
	// at the camera. Negative values are clamped to `0`, and values above `100000` have the same effect as `100000`."
	let views = Views::new();
	let share = |distance: f32, start: f32| through_atmosphere(&views, distance, &[("Density", 0.45), ("StartDistance", start)]);
	let near = share(100.0, 0.0);
	assert!(near < 0.9, "{near}");
	assert!((share(100.0, 150.0) - 1.0).abs() < 0.03, "closer than the start: {}", share(100.0, 150.0));
	assert!((share(350.0, 250.0) - near).abs() < 0.03, "100 studs past the start: {} against {near}", share(350.0, 250.0));
	assert!((through_atmosphere(&views, 100.0, &[("Density", 0.45)]) - near).abs() < 1e-6, "the default");
	assert_eq!(share(100.0, -50.0), near);
	let start = |start: f32| crate::scene::Environment { atmosphere_start_distance: start, ..Default::default() }.atmosphere_start();
	assert_eq!((start(250_000.0), start(100_000.0), start(-1.0), start(f32::NAN)), (100_000.0, 100_000.0, 0.0, 0.0));
}

#[test]
fn glare_and_decay_need_haze() {
	// reference/engine/classes/Atmosphere: Glare, "Must be used with a `Class.Atmosphere.Haze` level higher than 0 to see any
	// effect."; Decay, "Must be used with `Class.Atmosphere.Haze` and `Class.Atmosphere.Glare` levels higher than 0"
	let sun = Vec3::new(0.0, 0.6, 0.8);
	let sky = |haze: f32, glare: f32, decay: Vec3| {
		let atmosphere = Atmosphere { density: 0.3, offset: 0.0, color: Vec3::ONE, decay, glare, haze };
		let drawn = environment::AtmosphereSky::new(&atmosphere, [Vec3::splat(0.2); 6], (sun, Vec3::ONE), 2.0, Vec3::ONE);
		[sun, Vec3::new(0.0, 0.3, -0.95).normalize()].map(|direction| drawn.sky(direction, Vec3::new(0.1, 0.2, 0.3)))
	};
	let (grey, red) = (Vec3::splat(0.5), Vec3::new(1.0, 0.2, 0.2));
	assert_eq!(sky(0.0, 5.0, red), [Vec3::new(0.1, 0.2, 0.3); 2], "no Haze: the skybox as it is");
	assert_eq!(sky(2.0, 0.0, red), sky(2.0, 0.0, grey), "no Glare: Decay changes nothing");
	assert!(sky(2.0, 5.0, grey)[0].x > sky(2.0, 0.0, grey)[0].x, "the glare round the sun");
	assert_ne!(sky(2.0, 5.0, red), sky(2.0, 5.0, grey));
}

#[test]
fn the_sun_and_moon_are_at_most_60_degrees_wide() {
	// reference/engine/classes/Sky: SunAngularSize and MoonAngularSize are "clamped to the range `[0, 60]`";
	// environment/skybox.md: "you can disable only the sun and/or moon (while keeping the stars) by setting
	// `Class.Sky.SunAngularSize|SunAngularSize` or `Class.Sky.MoonAngularSize|MoonAngularSize` to `0`"
	let views = Views::new();
	let widths = |size: f32, clock_time: f32| {
		let environment = crate::scene::Environment { clock_time, sky: Some(Sky { sun_angular_size: size, moon_angular_size: size, ..Sky::default() }), ..Default::default() };
		let bodies = views.renderer.celestial_bodies(&environment, &mut Vec::new());
		let stars = star_uniform(&environment, 1)[0];
		([bodies.sun[3], bodies.moon[3]].map(|half| half.atan().to_degrees() * 2.0), stars)
	};
	for (size, shown) in [(0.0, 0.0), (-5.0, 0.0), (30.0, 30.0), (60.0, 60.0), (90.0, 60.0), (500.0, 60.0)] {
		let ((day, _), (night, stars)) = (widths(size, 12.0), widths(size, 0.0));
		assert!((day[0] - shown).abs() < 1e-3, "a sun of {size}: {day:?}");
		assert!((night[1] - shown).abs() < 1e-3, "a moon of {size}: {night:?}");
		assert!(stars > 0.0, "the stars stay");
	}
}

#[test]
fn the_skybox_turns_about_y_then_x_then_z() {
	// environment/skybox.md: "rotation is **applied** first around the **Y** axis, then **X**, and then **Z**"
	let degrees = Vec3::new(30.0, 75.0, 20.0);
	let turned = |v: Vec3| glam::Mat3::from_rotation_z(degrees.z.to_radians()) * (glam::Mat3::from_rotation_x(degrees.x.to_radians()) * (glam::Mat3::from_rotation_y(degrees.y.to_radians()) * v));
	// (the sky looks the other way round: which way of the image a direction shows)
	let image = environment::sky_rotation(degrees);
	for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
		assert!((image * turned(axis)).distance(axis) < 1e-5, "{axis}");
	}
}

/// A mirror ball under Lighting's Sky reflects the skybox turned by its SkyboxOrientation, as a ViewportFrame's ball
/// does (viewport.rs `a_frames_reflections_turn_with_the_global_skybox_orientation`): one rule for both. environment/skybox.md
/// names the reflection that does not turn, so the others do: "If the sky is visible in indoor reflections such as a
/// mirror surface through an open window, that specific reflected view will not be rotated." The order is the docs'
/// (Y, then X, then Z); which way a positive angle turns is our own choice, the right-hand rule ([`environment::sky_rotation`]).
#[test]
fn a_mirror_reflects_the_skybox_turned_by_skybox_orientation() {
	use rbx_dom_weak::types::Vector3;
	let views = Views::new();
	// Bk, Dn, Ft, Lf, Rt, Up (environment::roblox_sky_direction: Bk looks along +Z, Rt along -X, Up along +Y)
	const FACES: [(&str, [u8; 3]); 6] = [("SkyboxBk", [230, 20, 20]), ("SkyboxDn", [40, 40, 40]), ("SkyboxFt", [20, 230, 20]), ("SkyboxLf", [20, 20, 230]), ("SkyboxRt", [230, 230, 20]), ("SkyboxUp", [20, 230, 230])];
	let ball = PartSpec { name: "Ball".into(), shape: Some(0), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -12.0)), size: Vec3::splat(3.0), color: [255, 255, 255], reflectance: 1.0, cast_shadow: false, ..Default::default() };
	let look = view(Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0));
	// the ball's middle, 5 x 5 pixels: it reflects the direction straight back at the camera (+Z)
	let middle = |orientation: Vec3| -> [f32; 3] {
		let sky = skybox(&views, FACES.map(|(_, color)| color)).with_property("SkyboxOrientation", Vector3::new(orientation.x, orientation.y, orientation.z));
		let picture = views.draw(&scene(std::slice::from_ref(&ball), &[("EnvironmentSpecularScale", 1.0f32.into())], vec![sky]), &look);
		let mut sum = [0f32; 3];
		for y in 30..35 {
			for x in 30..35 {
				for (total, value) in sum.iter_mut().zip(picture[y * 64 + x]) {
					*total += value / 25.0;
				}
			}
		}
		sum
	};
	// the face whose colour the middle is nearest, by hue (brightness divided out)
	let face = |rgb: [f32; 3]| -> &str {
		let unit = |c: [f32; 3]| {
			let length = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().max(1e-3);
			c.map(|channel| channel / length)
		};
		let seen = unit(rgb);
		let distance = |c: [f32; 3]| (0..3).map(|i| (c[i] - seen[i]).powi(2)).sum::<f32>();
		FACES.iter().filter(|(name, _)| *name != "SkyboxDn").min_by(|a, b| distance(unit(a.1.map(f32::from))).total_cmp(&distance(unit(b.1.map(f32::from))))).unwrap().0
	};
	let unturned = middle(Vec3::ZERO);
	let about_y = middle(Vec3::new(0.0, 90.0, 0.0));
	let about_x = middle(Vec3::new(90.0, 0.0, 0.0));
	assert_eq!(face(unturned), "SkyboxBk", "unturned: {unturned:?}");
	// a right-hand turn about +Y carries -X round to +Z, and one about +X carries +Y there
	assert_eq!(face(about_y), "SkyboxRt", "90 about Y: {about_y:?}");
	assert_eq!(face(about_x), "SkyboxUp", "90 about X: {about_x:?}");
}

/// A grey and a coloured board under `effects`.
fn graded(views: &Views, effects: &[&[(&'static str, Variant)]]) -> [[f32; 3]; 2] {
	let boards = [(-5.0, [60, 60, 60]), (5.0, [200, 120, 40])].map(|(x, color)| PartSpec { name: format!("Board{x}"), cframe: Affine3A::from_translation(Vec3::new(x, 0.0, 0.0)), size: Vec3::new(10.0, 20.0, 1.0), color, cast_shadow: false, ..Default::default() });
	let effects = effects.iter().map(|properties| InstanceBuilder::new("ColorCorrectionEffect").with_properties(properties.iter().cloned())).collect();
	let pixels = views.draw(&scene(&boards, &[("Ambient", grey(0.7))], effects), &view(Vec3::new(0.0, 0.0, 40.0), Vec3::ZERO));
	[64 * 32 + 22, 64 * 32 + 42].map(|at| pixels[at])
}

#[test]
fn color_correction_follows_its_documented_ends() {
	// reference/engine/classes/ColorCorrectionEffect
	let views = Views::new();
	let one = |name: &'static str, value: Variant| graded(&views, &[&[(name, value)]]);
	let plain = graded(&views, &[]);
	let spread = |[dark, bright]: [[f32; 3]; 2]| bright[0] - dark[0];
	// Brightness: "A value of `-1` will cause all pixels to be completely black while a value of `1` will cause them to be white."
	assert_eq!(one("Brightness", (-1.0f32).into()), [[0.0; 3]; 2]);
	assert_eq!(one("Brightness", 1.0f32.into()), [[255.0; 3]; 2]);
	// Contrast: "Values less than `0` have reduced contrast while values greater than `0` have increased contrast."
	assert!(spread(one("Contrast", (-0.5f32).into())) < spread(plain) - 10.0 && spread(one("Contrast", 0.5f32.into())) > spread(plain) + 10.0);
	// Saturation: "eventually reaching full desaturation at `-1`"
	let [_, colour] = one("Saturation", (-1.0f32).into());
	assert!((colour[0] - colour[1]).abs() <= 1.0 && (colour[0] - colour[2]).abs() <= 1.0, "{colour:?}");
	// TintColor: "multiplicative, so changing this to `[255, 0, 0]` (red) would cause the green and blue channels to be
	// multiplied by `0`"
	let [_, red] = one("TintColor", Color3::new(1.0, 0.0, 0.0).into());
	assert_eq!(red, [plain[1][0], 0.0, 0.0]);
	// "Multiple `Class.ColorCorrectionEffect` objects can be applied at the same time and they will compose their effects together."
	let both = graded(&views, &[&[("TintColor", Color3::new(1.0, 0.0, 1.0).into())], &[("TintColor", Color3::new(1.0, 1.0, 0.0).into())]]);
	assert_eq!(both[1], red);
}

#[test]
fn the_greatest_blur_takes_priority() {
	// reference/engine/classes/BlurEffect: "Only one **BlurEffect** can be applied at once (the instance with the greatest
	// `Class.BlurEffect.Size|Size` takes priority)."
	use crate::scene::environment::PostEffect::Blur;
	let of = |sizes: &[f32]| post::blur(&sizes.iter().map(|&size| Blur { size }).collect::<Vec<_>>(), (1280, 720), 21);
	assert_eq!(of(&[8.0, 30.0, 12.0]), of(&[30.0]));
	assert_ne!(of(&[8.0, 30.0, 12.0]), of(&[12.0]));
}

#[test]
fn a_bloom_of_size_0_brightens_without_bleeding() {
	// reference/engine/classes/BloomEffect, Size: "a value of 0 will disable the bleed (but not the color adjustment)"; Intensity:
	// "determines how intensely the colors that bloom ... will additively blend with themselves. Higher values will produce
	// brighter colors."
	let views = Views::new();
	let board = PartSpec { size: Vec3::new(10.0, 10.0, 1.0), color: [200; 3], cast_shadow: false, ..Default::default() };
	const SIDE: usize = 800;
	let shown = |intensity: f32, size: f32| {
		let bloom = InstanceBuilder::new("BloomEffect").with_property("Intensity", intensity).with_property("Size", size).with_property("Threshold", 0.0f32);
		let pixels = views.draw(&scene(std::slice::from_ref(&board), &[("Ambient", grey(0.4))], vec![bloom]), &ViewRequest { width: SIDE as u32, height: SIDE as u32, bloom: true, ..view(Vec3::new(0.0, 0.0, 40.0), Vec3::ZERO) });
		// the board's middle, and the black 5 pixels beside it (the board is 10 of the 29.1 studs across the picture): Studio
		// draws Size 0 as it draws Size 8, one level of half the picture's size, which itself reaches 4 pixels (render/bloom.rs
		// bloom_levels)
		let edge = SIDE / 2 + (10.0f32 / 2.0 / (39.5 * 20f32.to_radians().tan()) * (SIDE / 2) as f32).ceil() as usize + 5;
		[pixels[SIDE * SIDE / 2 + SIDE / 2][0], pixels[SIDE * SIDE / 2 + edge][0]]
	};
	let without = shown(0.0, 0.0);
	assert!(without[0] > 40.0 && without[1] == 0.0, "{without:?}");
	let [own, beside] = shown(1.0, 0.0);
	assert!(own > without[0] + 10.0, "the color adjustment stays: {own} against {}", without[0]);
	assert_eq!(beside, 0.0, "no bleed");
	assert!(shown(2.0, 0.0)[0] > own + 5.0);
	assert!(shown(1.0, 56.0)[1] > 0.0, "a larger Size bleeds");
}

#[test]
fn depth_of_field_leaves_the_focus_radius_sharp() {
	// reference/engine/classes/DepthOfFieldEffect, InFocusRadius: "Controls the distance away from the
	// `Class.DepthOfFieldEffect.FocusDistance|FocusDistance` (on both sides) where no blur is applied. Measured in studs."
	let views = Views::new();
	let edge = |distance: f32| {
		let wall = PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -distance - 0.5)), size: Vec3::new(distance * 2.0, distance * 2.0, 1.0), color: [40; 3], cast_shadow: false, ..Default::default() };
		let strip = PartSpec { name: "Strip".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -distance - 0.02)), size: Vec3::new(distance * 0.05, distance * 2.0, 0.04), color: [255; 3], cast_shadow: false, ..Default::default() };
		let draw = |effects: Vec<InstanceBuilder>| views.draw(&scene(&[wall.clone(), strip.clone()], &[("Ambient", grey(0.6))], effects), &ViewRequest { width: 320, height: 180, ..view(Vec3::ZERO, Vec3::NEG_Z) });
		let focus = InstanceBuilder::new("DepthOfFieldEffect")
			.with_properties([("FocusDistance", 60.0f32), ("InFocusRadius", 25.0), ("NearIntensity", 1.0), ("FarIntensity", 1.0)]);
		let (sharp, focused) = (draw(vec![]), draw(vec![focus]));
		let middle = 320 * 80..320 * 100;
		sharp[middle.clone()].iter().zip(&focused[middle]).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max)
	};
	for distance in [40.0, 60.0, 80.0] {
		assert!(edge(distance) <= 1.0, "in focus at {distance}: {}", edge(distance));
	}
	for distance in [8.0, 300.0] {
		assert!(edge(distance) > 5.0, "blurred at {distance}: {}", edge(distance));
	}
}

#[test]
fn spot_lights_point_along_their_face_and_open_to_half_a_sphere() {
	// reference/engine/classes/SpotLight: "**-Z** is front, **+X** is right, **+Y** is top"; effects/light-sources.md: Angle "The
	// maximum value is `180` which illuminates a full half sphere from the apex."
	let spot = |face: u32, angle: f32| {
		let mut model = ModelBuilder::new("Spot");
		let part = model.part(&PartSpec::default());
		model.child(part, InstanceBuilder::new("SpotLight").with_property("Face", Enum::from_u32(face)).with_property("Angle", angle));
		light_data(&crate::scene::extract::extract(&model.into_document()).lights[0]).direction
	};
	for (face, axis) in [(0, Vec3::X), (1, Vec3::Y), (5, Vec3::NEG_Z)] {
		let direction = spot(face, 90.0);
		assert!(Vec3::new(direction[0], direction[1], direction[2]).distance(axis) < 1e-6, "{direction:?}");
		assert!((direction[3] - 45f32.to_radians().cos()).abs() < 1e-6, "90 degrees from side to side");
	}
	assert!(spot(5, 180.0)[3].abs() < 1e-6 && spot(5, 300.0)[3].abs() < 1e-6, "the half sphere");
}
