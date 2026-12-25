//! What Roblox's public documentation (Roblox/creator-docs at 998990ac) says Lighting's properties do to a picture, one test
//! per documented member or rule. Pages: reference/engine/classes/Lighting, reference/engine/enums/LightingStyle and
//! Technology, environment/lighting. The rest of them: docs_light_tests.rs.

use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Color3, Enum, Variant};

use super::docs_light_tests::{UP, Views, grey, lighting, scene, skybox, slab, top_and_bottom, view};
use super::*;
use super::recorded_scenes::Shot;
use crate::scene::build::{ModelBuilder, PartSpec, cframe};

type Properties<'a> = &'a [(&'static str, Variant)];

/// The sun 45 degrees up towards +X (at the latitude of the earth's tilt it passes overhead).
const MORNING: [(&str, f32); 3] = [("ClockTime", 9.0), ("GeographicLatitude", 23.5), ("Brightness", 1.0)];

/// Parts, `properties` over [`MORNING`]'s.
fn morning(parts: &[PartSpec], properties: Properties) -> Scene {
	let mut all: Vec<(&'static str, Variant)> = MORNING.iter().map(|&(name, value)| (name, value.into())).collect();
	all.extend(properties.iter().cloned());
	scene(parts, &all, vec![])
}

fn color(r: f32, g: f32, b: f32) -> Variant {
	Color3::new(r, g, b).into()
}

/// A white floor whose top is at height 0.
fn floor() -> PartSpec {
	PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, -2.0, 0.0)), size: Vec3::new(160.0, 4.0, 160.0), ..slab([200; 3]) }
}

/// A block `side` studs wide and 12 tall standing on the [`floor`] at `at`.
fn block(at: Vec3, side: f32) -> PartSpec {
	PartSpec { name: "Block".into(), cframe: Affine3A::from_translation(at + Vec3::Y * 6.0), size: Vec3::new(side, 12.0, side), ..Default::default() }
}

fn moved(parts: &[PartSpec], by: Vec3) -> Vec<PartSpec> {
	parts.iter().map(|part| PartSpec { cframe: Affine3A::from_translation(by) * part.cframe, ..part.clone() }).collect()
}

/// The camera `height` studs over the floor at `at`, looking down: +X is right.
fn above(at: Vec3, height: f32) -> ViewRequest {
	view(at + Vec3::new(0.0, height, 0.01), at)
}

fn floor_level(views: &Views, scene: &Scene, x: f32, z: f32) -> f32 {
	views.middle(scene, &above(Vec3::new(x, 0.0, z), 10.0))[0]
}

/// The studs over which the floor goes from a tenth to nine tenths of the way between its darkest and its brightest, along X
/// through `at`.
fn edge_width(views: &Views, scene: &Scene, at: Vec3, quality: Option<u32>) -> f32 {
	edge_width_from(views, scene, at, quality, 20.0)
}

/// [`edge_width`] seen from `height` studs up: the lower, the finer its pixels.
fn edge_width_from(views: &Views, scene: &Scene, at: Vec3, quality: Option<u32>, height: f32) -> f32 {
	let pixels = views.draw(scene, &ViewRequest { quality, ..above(at, height) });
	let row: Vec<f32> = pixels[64 * 32..64 * 33].iter().map(|pixel| (pixel[0] / 255.0).powi(2)).collect();
	let (low, high) = row.iter().fold((f32::MAX, f32::MIN), |(low, high), level| (low.min(*level), high.max(*level)));
	assert!(high > low + 0.02, "an edge in {row:?}");
	let between = row.iter().filter(|level| **level > low + (high - low) * 0.1 && **level < low + (high - low) * 0.9).count();
	between as f32 * 2.0 * height * 20f32.to_radians().tan() / 64.0
}

/// Where the [`MORNING`] sun's shadow of a 12-stud block at the origin ends on the floor.
const SHADOW_END: Vec3 = Vec3::new(-18.0, 0.0, 0.0);

fn style(soft: bool, quality: bool) -> [(&'static str, Variant); 3] {
	[("LightingStyle", Enum::from_u32(soft as u32).into()), ("PrioritizeLightingQuality", quality.into()), ("GlobalShadows", true.into())]
}

/// The greatest difference between two pictures of the same block's shadow (the block itself out of the picture: its edges
/// fall on the pixels anew), the second with everything `by` studs along X and Z.
fn shifted(views: &Views, scene: impl Fn(&[PartSpec]) -> Scene, by: f32) -> f32 {
	let parts = [PartSpec { size: Vec3::new(400.0, 4.0, 400.0), ..floor() }, block(Vec3::ZERO, 12.0)];
	let by = Vec3::new(by, 0.0, by);
	let [still, gone] = [Vec3::ZERO, by].map(|by| views.draw(&scene(&moved(&parts, by)), &above(SHADOW_END - Vec3::X * 4.0 + by, 40.0)));
	still.iter().zip(&gone).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max)
}

/// `properties` as a place file saves them, drawn after it is read.
fn saved(parts: &[PartSpec], properties: Properties) -> Scene {
	let mut model = ModelBuilder::new("Docs");
	for part in parts {
		model.part(part);
	}
	let root = model.dom.root_ref();
	let workspace = model.child(root, InstanceBuilder::new("Workspace"));
	model.dom.transfer_within(model.model, workspace);
	let mut all: Vec<(&'static str, Variant)> = MORNING.iter().map(|&(name, value)| (name, value.into())).collect();
	all.extend(properties.iter().cloned());
	model.child(root, lighting(&all, vec![]));
	let mut bytes = Vec::new();
	rbx_binary::to_writer(&mut bytes, &model.dom, model.dom.root().children()).unwrap();
	crate::scene::extract::extract(&crate::scene::load::read_bytes(&bytes).unwrap())
}

fn technology(value: u32) -> [(&'static str, Variant); 2] {
	[("Technology", Enum::from_u32(value).into()), ("GlobalShadows", true.into())]
}

/// A roof over the whole floor, 20 studs up.
fn roof() -> PartSpec {
	PartSpec { name: "Roof".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 22.0, 0.0)), size: Vec3::new(400.0, 4.0, 400.0), ..Default::default() }
}

/// The floor in the open and under the [`roof`].
fn outdoors_and_in(views: &Views, properties: Properties) -> [[f32; 3]; 2] {
	let mut all = vec![("GlobalShadows", true.into())];
	all.extend(properties.iter().cloned());
	[vec![floor()], vec![floor(), roof()]].map(|parts| views.middle(&scene(&parts, &all, vec![]), &above(Vec3::ZERO, 12.0)))
}

fn close(a: [f32; 3], b: [f32; 3], by: f32) -> bool {
	a.iter().zip(b).all(|(a, b)| (a - b).abs() <= by)
}

/// Lighting.Ambient: "As long as the red, green, and blue channels of this property do not exceed the corresponding channels in
/// OutdoorAmbient, the change in hue will be reserved for areas occluded from the sun/moon."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn an_ambient_below_outdoor_ambient_colours_the_roofed_alone() {
	let views = Views::new();
	let outdoor = ("OutdoorAmbient", color(0.6, 0.6, 0.6));
	let [plain_open, plain_roofed] = outdoors_and_in(&views, std::slice::from_ref(&outdoor));
	let [open, roofed] = outdoors_and_in(&views, &[outdoor, ("Ambient", color(0.6, 0.1, 0.1))]);
	assert!(close(open, plain_open, 1.0), "the open floor keeps its hue: {open:?}, {plain_open:?}");
	assert!(roofed[0] > roofed[2] + 30.0 && roofed[0] > plain_roofed[0] + 20.0, "the roofed floor turns red: {roofed:?}, {plain_roofed:?}");
}

/// Lighting.OutdoorAmbient: "As long as the red, green, and blue channels of Ambient do not exceed the corresponding channels in
/// OutdoorAmbient, the hue of the lighting in outdoor areas will be determined by this property."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn outdoor_ambient_sets_the_hue_outdoors() {
	let views = Views::new();
	let blue = ("OutdoorAmbient", color(0.3, 0.4, 0.8));
	let [alone, _] = outdoors_and_in(&views, std::slice::from_ref(&blue));
	assert!(alone[2] > alone[1] + 20.0 && alone[1] > alone[0] + 5.0, "{alone:?}");
	let [open, roofed] = outdoors_and_in(&views, &[blue, ("Ambient", color(0.3, 0.1, 0.0))]);
	assert!(close(open, alone, 1.0), "whatever the lower Ambient: {open:?}, {alone:?}");
	assert!(roofed[0] > roofed[2] + 5.0, "which shows indoors: {roofed:?}");
}

/// Lighting.Brightness: "For example, setting OutdoorAmbient to [255, 255, 255] will make the place appear brighter than its
/// default value of 127, 127, 127 (as it is more white)."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn a_white_outdoor_ambient_is_brighter_than_the_default() {
	let views = Views::new();
	let open = |properties: Properties| outdoors_and_in(&views, properties)[0][0];
	let default = open(&[("OutdoorAmbient", grey(127.0 / 255.0))]);
	assert!(open(&[("OutdoorAmbient", grey(1.0))]) > default + 20.0, "{default}");
}

/// Lighting.AmbientOcclusionIntensity: "Ambient occlusion only renders when the device and graphics quality level support it."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn ambient_occlusion_needs_a_high_quality_level() {
	let views = Views::new();
	let parts = [floor(), block(Vec3::ZERO, 12.0)];
	// the floor right at the block's foot
	let darkening = |quality: u32| {
		let [with, without] = [1.0f32, 0.0].map(|intensity| {
			let request = ViewRequest { width: 320, height: 180, quality: Some(quality), ..view(Vec3::new(0.0, 20.0, 34.0), Vec3::new(0.0, 0.0, 6.4)) };
			views.middle(&scene(&parts, &[("Ambient", grey(0.6)), ("AmbientOcclusionIntensity", intensity.into())], vec![]), &request)[0]
		});
		without - with
	};
	assert_eq!(darkening(1), 0.0, "the lowest level");
	assert!(darkening(21) > 6.0, "the highest: {}", darkening(21));
}

/// Lighting.ClockTime: "A numerical representation (in hours) of the current time of day used by Lighting."; the guide's pairs:
/// "0 = 00:00:00", "6.3 = 06:18:00", "17 = 17:00:00".
/// Source: docs https://create.roblox.com/docs/environment/lighting
#[test]
fn clock_time_is_time_of_day_in_hours() {
	let views = Views::new();
	let parts = [floor(), block(Vec3::ZERO, 12.0)];
	let shown = |time: (&'static str, Variant)| views.draw(&scene(&parts, &[time, ("Brightness", 3.0f32.into()), ("GeographicLatitude", 23.5f32.into()), ("GlobalShadows", true.into())], vec![]), &above(Vec3::ZERO, 60.0));
	let pictures: Vec<_> = [(0.0f32, "00:00:00"), (6.3, "06:18:00"), (17.0, "17:00:00")]
		.map(|(hours, text)| {
			let picture = shown(("ClockTime", hours.into()));
			assert!(picture == shown(("TimeOfDay", Variant::String(text.into()))), "{hours} = {text}");
			picture
		})
		.into();
	assert!(pictures[0] != pictures[1] && pictures[1] != pictures[2] && pictures[0] != pictures[2], "each hour has its own light");
}

/// Lighting.GeographicLatitude: environment/lighting: "The GeographicLatitude property represents the geographic latitude in
/// degrees." A degree of latitude raises or lowers the sun's and the moon's highest point by a degree.
/// Source: docs https://create.roblox.com/docs/environment/lighting
#[test]
fn a_degree_of_latitude_turns_the_sun_and_moon_by_a_degree() {
	for (from, to) in [(0.0f32, 30.0f32), (10.0, 50.0), (23.5, -20.0), (40.0, 41.0)] {
		for (time, body) in [(12.0, environment::sun_direction as fn(f32, f32) -> Vec3), (0.0, environment::moon_direction)] {
			let turned = body(time, from).angle_between(body(time, to)).to_degrees();
			assert!((turned - (to - from).abs()).abs() < 0.05, "{from} to {to} at {time}: {turned}");
		}
	}
}

/// Lighting.GeographicLatitude: "The geographic latitude, in degrees, of the scene, influencing the result of Lighting time on the
/// position of the sun and moon."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn the_latitude_moves_the_shadows_of_one_time() {
	let views = Views::new();
	let parts = [floor(), block(Vec3::ZERO, 12.0)];
	for (time, brightness) in [(12.0f32, 1.0f32), (0.0, 4.0)] {
		let level = |latitude: f32, z: f32| {
			let properties = [("ClockTime", Variant::from(time)), ("Brightness", brightness.into()), ("GeographicLatitude", latitude.into()), ("GlobalShadows", true.into())];
			floor_level(&views, &scene(&parts, &properties, vec![]), 0.0, z)
		};
		// 40 degrees off the overhead either way: a 12-stud block's shadow reaches 10 studs past its foot, on one side or the other
		let sides = |latitude: f32| [level(latitude, -11.0), level(latitude, 11.0)];
		let (one, other, overhead) = (sides(63.5), sides(-16.5), sides(23.5));
		assert!(overhead[0] > 20.0 && (overhead[0] - overhead[1]).abs() <= 2.0, "at {time}: {overhead:?}");
		assert!(one[0] < one[1] * 0.3 && other[1] < other[0] * 0.3, "at {time}: {one:?}, {other:?}");
	}
}

/// Lighting.EnvironmentDiffuseScale: "Ambient light that is derived from the environment with a default of 0."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn the_sky_lights_by_environment_diffuse_scale() {
	let views = Views::new();
	let shown = |sky: [u8; 3], scale: f32| views.middle(&scene(&[slab([200; 3])], &[("EnvironmentDiffuseScale", scale.into())], vec![skybox(&views, [sky; 6])]), &view(UP, Vec3::ZERO));
	let (red, blue) = ([230, 60, 60], [60, 60, 230]);
	assert_eq!(shown(red, 0.0), [0.0; 3]);
	let [half, full] = [0.5, 1.0].map(|scale| shown(red, scale));
	assert!(full[0] > half[0] + 10.0 && half[0] > 10.0, "{half:?}, {full:?}");
	assert!(full[0] > full[2] + 20.0 && shown(blue, 1.0)[2] > shown(blue, 1.0)[0] + 20.0, "the sky's own colour: {full:?}, {:?}", shown(blue, 1.0));
	assert_eq!(untouched().environment_diffuse_scale, 0.0);
}

/// A Lighting that holds no property.
fn untouched() -> crate::scene::Environment {
	let mut model = ModelBuilder::new("Docs");
	let root = model.dom.root_ref();
	model.child(root, InstanceBuilder::new("Lighting"));
	crate::scene::extract::extract(&model.into_document()).environment
}

/// A 6-stud ball before a camera that looks along -Z, under a sky green behind the camera and dark elsewhere.
fn ball_level(views: &Views, ball: PartSpec, scale: f32) -> [f32; 3] {
	let sky = skybox(views, [[20, 230, 20], [20; 3], [20; 3], [20; 3], [20; 3], [20; 3]]);
	let ball = PartSpec { name: "Ball".into(), shape: Some(0), cframe: Affine3A::IDENTITY, size: Vec3::splat(6.0), color: [255; 3], cast_shadow: false, ..ball };
	views.middle(&scene(&[ball], &[("EnvironmentSpecularScale", scale.into())], vec![sky]), &view(Vec3::new(0.0, 0.0, 20.0), Vec3::ZERO))
}

/// Lighting.EnvironmentSpecularScale: "Specular light derived from environment with a default of 0."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn the_sky_is_reflected_by_environment_specular_scale() {
	let views = Views::new();
	// (a Metal ball: what a part's own Reflectance mirrors is that property's, not this one's)
	let [none, half, full] = [0.0, 0.5, 1.0].map(|scale| ball_level(&views, PartSpec { material: 1088, ..Default::default() }, scale));
	assert_eq!(none, [0.0; 3]);
	assert!(full[1] >= half[1] + 3.0 && half[1] >= 3.0 && full[1] >= full[0] + 5.0, "{half:?}, {full:?}");
	assert_eq!(untouched().environment_specular_scale, 0.0);
}

/// environment/lighting: "When set near a value of 1, smooth objects better reflect the environment and metal appears more
/// realistic."
/// Source: docs https://create.roblox.com/docs/environment/lighting
#[test]
fn smooth_and_metal_parts_reflect_the_sky_near_a_specular_scale_of_1() {
	let views = Views::new();
	for (name, material) in [("SmoothPlastic", 272), ("Metal", 1088)] {
		let shown = |scale: f32| ball_level(&views, PartSpec { material, ..Default::default() }, scale);
		let [low, near] = [0.1, 0.95].map(shown);
		assert!(near[1] > low[1] + 5.0 && near[1] > near[0] + 5.0, "{name}: {low:?} at 0.1, {near:?} at 0.95");
	}
}

/// Lighting.FogColor: "A Color3 value giving the hue of Lighting fog."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn fog_has_its_own_hue() {
	let views = Views::new();
	let board = PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -100.0)), size: Vec3::new(80.0, 80.0, 1.0), ..slab([200; 3]) };
	let shown = |r: f32, g: f32, b: f32| views.middle(&scene(std::slice::from_ref(&board), &[("Ambient", grey(0.5)), ("FogColor", color(r, g, b)), ("FogStart", 0.0f32.into()), ("FogEnd", 90.0f32.into())], vec![]), &view(Vec3::ZERO, Vec3::NEG_Z));
	for (channel, fog) in [(0, shown(0.8, 0.2, 0.2)), (1, shown(0.2, 0.8, 0.2)), (2, shown(0.2, 0.2, 0.8))] {
		let others = [fog[(channel + 1) % 3], fog[(channel + 2) % 3]];
		assert!(fog[channel] > others[0] + 60.0 && (others[0] - others[1]).abs() <= 1.0, "{fog:?}");
	}
}

/// Lighting.GlobalShadows: "When set to true, shadows are rendered in sheltered areas depending on the position of the sun and
/// moon."; environment/lighting: "When enabled, the GlobalShadows property renders shadows."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn global_shadows_follow_the_sun_and_the_moon() {
	let views = Views::new();
	let parts = [floor(), block(Vec3::ZERO, 12.0)];
	// the sun at 9 and the moon at 21 o'clock are towards +X, at 15 and 3 towards -X
	for (body, hours, brightness) in [("the sun", [9.0f32, 15.0], 1.0f32), ("the moon", [21.0, 3.0], 4.0)] {
		let [east, west] = hours.map(|hour| {
			let scene = morning(&parts, &[("ClockTime", hour.into()), ("Brightness", brightness.into()), ("GlobalShadows", true.into())]);
			[-12.0, 12.0].map(|x| floor_level(&views, &scene, x, 0.0))
		});
		assert!(east[1] > 20.0 && east[0] < east[1] * 0.2, "{body} towards +X: {east:?}");
		assert!(west[0] > 20.0 && west[1] < west[0] * 0.2, "{body} towards -X: {west:?}");
	}
}

/// Lighting.GlobalShadows: "When false, shadows are not drawn and no distinction is made between indoor and outdoor areas."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn without_global_shadows_nothing_is_sheltered() {
	let views = Views::new();
	let off = [("GlobalShadows", Variant::from(false)), ("Ambient", color(0.2, 0.2, 0.2)), ("OutdoorAmbient", color(0.4, 0.4, 0.4))];
	let level = |parts: &[PartSpec]| floor_level(&views, &morning(parts, &off), -12.0, 0.0);
	let open = level(&[floor()]);
	assert!(open > 40.0);
	assert_eq!(level(&[floor(), block(Vec3::ZERO, 12.0)]), open, "behind a block");
	assert_eq!(level(&[floor(), roof()]), open, "indoors");
}

/// Lighting.GlobalShadows: "Shadows are calculated using a voxel system and each lighting voxel is 4×4×4 studs." A scene moved by
/// whole voxels looks the same; by half of one it doesn't.
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn voxel_shadows_sit_on_a_grid_of_4_studs() {
	let views = Views::new();
	let voxel = |parts: &[PartSpec]| morning(parts, &style(true, false));
	let [whole, half] = [[4.0, 8.0, -12.0], [2.0, 6.0, -10.0]].map(|steps| steps.map(|by| shifted(&views, voxel, by)));
	assert!(whole.iter().all(|by| *by <= 2.0) && half.iter().all(|by| *by > 10.0), "by whole voxels: {whole:?}, by halves: {half:?}");
}

/// Lighting.GlobalShadows: "This means objects need to be larger than 4×4×4 studs to display a realistic shadow."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn a_voxel_shadow_needs_an_object_larger_than_a_voxel() {
	let views = Views::new();
	// the share of the floor's light the shadow's middle loses
	let lost = |side: f32| {
		let level = |parts: &[PartSpec]| (floor_level(&views, &morning(parts, &style(true, false)), -6.0 - side / 2.0, 0.0) / 255.0).powi(2);
		1.0 - level(&[floor(), block(Vec3::ZERO, side)]) / level(&[floor()])
	};
	let (wide, thin) = (lost(16.0), lost(1.0));
	assert!(wide > 0.5, "16 studs wide: {wide}");
	assert!(thin < wide * 0.5, "a post 1 stud wide: {thin}");
}

/// Lighting.GlobalShadows: "Shadows are also recalculated when BaseParts are moving." The live scene a window draws is kept between
/// frames, and so is what the renderer keeps of it.
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn shadows_move_with_a_moving_part() {
	let views = Views::new();
	for quality in [true, false] {
		let mut model = ModelBuilder::new("Docs");
		model.part(&floor());
		let mover = model.part(&block(Vec3::new(0.0, 0.0, -24.0), 12.0));
		let root = model.dom.root_ref();
		let mut all: Vec<(&'static str, Variant)> = MORNING.iter().map(|&(name, value)| (name, value.into())).collect();
		all.extend(style(true, quality));
		model.child(root, lighting(&all, vec![]));
		let mut document = model.into_document();
		let mut kept = crate::scene::extract::kept::KeptWalk::new(&document, false);
		let mut levels = Vec::new();
		for z in [-24.0f32, 0.0, 24.0, 0.0] {
			document.dom.get_by_ref_mut(mover).unwrap().properties.insert("CFrame".into(), cframe(Affine3A::from_translation(Vec3::new(0.0, 6.0, z))).into());
			let mut changes = crate::scene::playback::Changes::default();
			changes.props.push((mover, "CFrame".into()));
			kept.update_seen(&document, &changes, None);
			levels.push([-24.0, 0.0, 24.0].map(|z| floor_level(&views, kept.scene(), -12.0, z)));
		}
		for (levels, shadowed) in levels.iter().zip([0, 1, 2, 1]) {
			for (at, level) in levels.iter().enumerate() {
				let open = levels.iter().copied().fold(0.0, f32::max);
				assert!(open > 60.0 && if at == shadowed { *level < open * 0.7 } else { *level > open * 0.95 }, "shadow maps {quality}: the block by place {shadowed}: {levels:?}");
			}
		}
	}
}

/// Enum.LightingStyle.Realistic, Lighting.LightingStyle: "The most advanced and realistic lighting and shadows Roblox can deliver.";
/// environment/lighting: "Realistic provides the most advanced and realistic lighting and shadows Roblox can deliver, while Soft
/// produces a flat, retro-Roblox look with softer lights and shadows." Its sun and its lamps both cast sharp shadows.
/// Source: docs https://create.roblox.com/docs/environment/lighting
#[test]
fn realistic_lighting_has_the_sharper_shadows() {
	let views = Views::new();
	for (what, width) in [("the sun's", sun_edge as fn(&Views, bool, bool) -> f32), ("a lamp's", lamp_edge)] {
		let [realistic, soft] = [false, true].map(|soft| width(&views, soft, false));
		assert!(realistic < 1.0 && soft > realistic * 2.0, "{what} shadow's edge: {realistic} studs wide, {soft} under Soft");
	}
}

fn sun_edge(views: &Views, soft: bool, quality: bool) -> f32 {
	edge_width(views, &morning(&[floor(), block(Vec3::ZERO, 12.0)], &style(soft, quality)), SHADOW_END, None)
}

/// The edge of the shadow a lamp 16 studs up casts on the floor past a plate 8 studs up.
fn lamp_edge(views: &Views, soft: bool, quality: bool) -> f32 {
	let mut model = ModelBuilder::new("Docs");
	model.part(&floor());
	model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::new(8.0, 8.0, 0.0)), size: Vec3::new(16.0, 1.0, 16.0), ..Default::default() });
	let lamp = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 16.0, 0.0)), size: Vec3::ONE, transparency: 1.0, cast_shadow: false, ..Default::default() });
	model.child(lamp, InstanceBuilder::new("PointLight").with_property("Range", 60.0f32).with_property("Brightness", 2.0f32).with_property("Shadows", true));
	let root = model.dom.root_ref();
	model.child(root, lighting(&style(soft, quality), vec![]));
	// (seen from under the plate and past the lamp: the plate is see-through for neither, so from 7 studs up)
	let scene = crate::scene::extract::extract(&model.into_document());
	let height = 7.0;
	let pixels = views.draw(&scene, &ViewRequest { camera: CameraSpec::LookAt { eye: [0.0, height, 0.01], target: [0.0; 3], fov: 100.0 }, ..above(Vec3::ZERO, height) });
	let row: Vec<f32> = pixels[64 * 32..64 * 33].iter().map(|pixel| (pixel[0] / 255.0).powi(2)).collect();
	// the light left of the edge falls off with its distance, so the edge is read against the light at the same place without
	// the plate's shadow, on the other side of the lamp
	let share: Vec<f32> = (32..64).map(|x| row[x] / row[63 - x].max(1e-4)).collect();
	let between = share.iter().filter(|share| **share > 0.1 && **share < 0.9).count();
	between as f32 * 2.0 * height * 50f32.to_radians().tan() / 64.0
}

/// Enum.LightingStyle.Soft, Lighting.LightingStyle: "A flat, retro-Roblox look with softer lights and shadows." A lamp lights the
/// faces turned to it and those turned away less unlike each other.
/// Source: docs https://create.roblox.com/docs/reference/engine/enums/LightingStyle
#[test]
fn soft_lighting_is_flat() {
	let views = Views::new();
	// a lamp above and left of a cube: its top, its front
	let faces = |soft: bool| {
		let mut model = ModelBuilder::new("Docs");
		model.part(&PartSpec { cframe: Affine3A::IDENTITY, size: Vec3::splat(8.0), color: [200; 3], cast_shadow: false, ..Default::default() });
		let lamp = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 12.0, 5.0)), size: Vec3::ONE, transparency: 1.0, cast_shadow: false, ..Default::default() });
		model.child(lamp, InstanceBuilder::new("PointLight").with_property("Range", 40.0f32).with_property("Brightness", 1.0f32));
		let root = model.dom.root_ref();
		model.child(root, lighting(&style(soft, false), vec![]));
		let scene = crate::scene::extract::extract(&model.into_document());
		let top = views.middle(&scene, &view(Vec3::new(0.0, 20.0, 0.01), Vec3::new(0.0, 4.0, 0.0)))[0];
		let front = views.middle(&scene, &view(Vec3::new(0.0, 0.0, 20.0), Vec3::new(0.0, 0.0, 4.0)))[0];
		front / top
	};
	let (soft, realistic) = (faces(true), faces(false));
	assert!(realistic < 0.7 && soft > realistic + 0.15, "the front's share of the top's level: {soft} under Soft, {realistic} under Realistic");
}

/// Lighting.LightingStyle: "The actual shadowing path also depends on PrioritizeLightingQuality (for example, Soft with that
/// property enabled uses shadow maps rather than voxel lighting)."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn soft_lighting_with_quality_first_uses_shadow_maps() {
	let views = Views::new();
	let (maps, voxels, realistic) = (sun_edge(&views, true, true), sun_edge(&views, true, false), sun_edge(&views, false, true));
	assert_eq!(maps, realistic, "Realistic's shadow maps");
	assert!(voxels > maps * 2.0, "{voxels} studs of voxels, {maps} of shadow maps");
}

/// Lighting.PrioritizeLightingQuality: "As the rendering quality level reduces, a setting of true prioritizes features such as
/// advanced shadows and high-quality shaders at closer distances" (the same sentence in environment/lighting): the shadow maps
/// stay at levels that no longer draw them with false.
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn quality_first_keeps_the_shadow_maps_at_lower_levels() {
	let views = Views::new();
	let parts = [floor(), block(Vec3::ZERO, 12.0)];
	let edge = |level: u32, quality: bool| edge_width(&views, &morning(&parts, &style(false, quality)), SHADOW_END, Some(level));
	assert_eq!(edge(21, true), edge(21, false), "the same at the highest level");
	assert!(edge(10, true) < edge(10, false) * 0.5, "at level 10: {} studs, {} with false", edge(10, true), edge(10, false));
	let kept = |quality: bool| (1..=21).filter(|level| crate::quality::Quality::new(*level, false, quality).sun_shadows.is_some()).count();
	assert!(kept(true) > kept(false));
}

/// Lighting.PrioritizeLightingQuality: "As the rendering quality level reduces, a setting of `true` prioritizes features such as
/// advanced shadows and high-quality shaders at closer distances, while a setting of `false` prioritizes view distance."
/// Where the docs and the client differ, the client decides (the recording automation/obj-board/side/view-distance/sim-53d9d2c,
/// two takes a scene, alike at every point read here; needs Roblox's default sky from an install, as the recording's scene had it):
/// a row of white pillars every 50 studs out to 2,000 seen along the row, at graphics quality levels 5, 9, 13 and 21, its place's
/// Technology ShadowMap (Soft, true) or Voxel (Soft, false), so that the two differ in PrioritizeLightingQuality alone. The client
/// draws the same pillars with either: out to 1,000 studs at 5 and 9, all 40 (2,000) at 13 and 21. What differs is the shading:
/// at 9 true still lights the floor and pillars as at 13, false as at 5, and at 5 the two differ by a few levels; at 13 and 21
/// they are alike. Points: the floor at three places and two pillars' faces, means of 4x4 pixels of the recorded take 1 (equal in
/// take 2); the farthest drawn pillar of those on the row's right side (x = 3), as found in the recording. (Shadows don't show in
/// this scene: the floor ends before the first pillar. The shadows' half is quality_first_keeps_the_shadow_maps_at_lower_levels.)
/// Needs Roblox's default sky from an install.
#[test]
fn prioritize_lighting_quality_draws_as_recorded_at_lower_levels() {
	// (the farthest right-side pillar drawn, then the floor at three points and two pillar faces)
	VD_SHADOWMAP_5.judged(pillars_as_recorded(20, [[186.0, 198.0, 208.0], [186.0, 198.0, 208.0], [186.0, 198.0, 208.0], [201.0, 220.0, 230.0], [201.0, 220.0, 230.0]]));
	VD_VOXEL_5.judged(pillars_as_recorded(20, [[189.0, 202.0, 211.0], [189.0, 202.0, 211.0], [189.0, 202.0, 211.0], [201.0, 220.0, 230.0], [201.0, 220.0, 230.0]]));
	VD_SHADOWMAP_9.judged(pillars_as_recorded(20, [[188.0, 203.0, 212.0], [188.0, 202.875, 212.0], [188.0, 202.375, 212.0], [203.0, 221.0, 230.3125], [203.0, 221.0, 230.5625]]));
	VD_VOXEL_9.judged(pillars_as_recorded(20, [[186.0, 198.0, 208.0], [186.0, 198.0, 208.0], [186.0, 198.0, 208.0], [201.0, 220.0, 230.0], [201.0, 220.0, 230.0]]));
	VD_SHADOWMAP_13.judged(pillars_as_recorded(40, [[188.75, 203.9375, 213.0], [188.5, 203.0, 213.0], [188.75, 203.0625, 213.0], [203.0, 221.0, 230.0], [203.0, 221.0, 230.0]]));
	VD_VOXEL_13.judged(pillars_as_recorded(40, [[188.0, 202.8125, 212.0], [188.0, 202.25, 212.0], [188.0, 202.0, 212.0], [203.0, 221.0, 230.375], [203.0, 221.0, 230.75]]));
	VD_SHADOWMAP_21.judged(pillars_as_recorded(40, [[189.0, 204.0, 213.0625], [188.875, 203.9375, 213.0], [189.0, 204.0, 213.0], [203.0, 221.0, 230.0], [203.0, 221.0, 230.0]]));
	VD_VOXEL_21.judged(pillars_as_recorded(40, [[189.0, 204.0, 213.0625], [188.875, 203.9375, 213.0], [189.0, 204.0, 213.0], [203.0, 221.0, 230.0], [203.0, 221.0, 230.0]]));
}

/// Lighting.PrioritizeLightingQuality: "As the rendering quality level reduces, a setting of `true` prioritizes features such as
/// advanced shadows and high-quality shaders at closer distances, while a setting of `false` prioritizes view distance."
/// The same recording (automation/obj-board/side/view-distance/sim-53d9d2c) at levels 1 and 17, held to the same points and farthest
/// pillar as [`prioritize_lighting_quality_draws_as_recorded_at_lower_levels`] (take 1, equal in take 2): at 1 the client draws the floor and the right-side pillars out to #10 (500 studs), at 17 all of
/// them, with either setting. Needs Roblox's default sky from an install.
#[test]
fn prioritize_lighting_quality_draws_as_recorded_at_levels_1_and_17() {
	VD_SHADOWMAP_1.judged(pillars_as_recorded(10, [[189.0, 202.0, 211.0], [189.0, 202.0, 211.0], [189.0, 202.0, 211.0], [201.0, 220.0, 230.0], [201.0, 220.0, 230.0]]));
	VD_VOXEL_1.judged(pillars_as_recorded(10, [[189.0, 202.0, 211.0], [189.0, 202.0, 211.0], [189.0, 202.0, 211.0], [201.0, 220.0, 230.0], [201.0, 220.0, 230.0]]));
	VD_SHADOWMAP_17.judged(pillars_as_recorded(40, [[188.9375, 204.0, 213.0], [188.75, 203.6875, 213.0], [189.0, 203.9375, 213.0], [203.0, 221.0, 230.0], [203.0, 221.0, 230.0]]));
	VD_VOXEL_17.judged(pillars_as_recorded(40, [[188.9375, 204.0, 213.0], [188.6875, 203.375, 213.0], [189.0, 203.5, 213.0], [203.0, 221.0, 230.0], [203.0, 221.0, 230.0]]));
}

// The view-distance recording's scenes (fixtures/recorded/view-distance-*.rbxl: tools/board/scenes/_board.luau board.LIGHTING,
// ClockTime 14, the place's Technology ShadowMap or Voxel, a 64-stud floor and 3 x 24 x 3 white pillars every 50 studs along -Z,
// alternately at x = -3 and 3) drawn as the board draws them: a 644 x 404 view from (6, 6, 20) along the row whose middle
// 640 x 360 is the recording's 40-degree view, at each graphics quality level.
static VD_SHADOWMAP_1: Shot = Shot::installed_at("view-distance-shadowmap", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 1);
static VD_SHADOWMAP_5: Shot = Shot::installed_at("view-distance-shadowmap", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 5);
static VD_SHADOWMAP_9: Shot = Shot::installed_at("view-distance-shadowmap", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 9);
static VD_SHADOWMAP_13: Shot = Shot::installed_at("view-distance-shadowmap", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 13);
static VD_SHADOWMAP_17: Shot = Shot::installed_at("view-distance-shadowmap", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 17);
static VD_SHADOWMAP_21: Shot = Shot::installed_at("view-distance-shadowmap", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 21);
static VD_VOXEL_1: Shot = Shot::installed_at("view-distance-voxel", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 1);
static VD_VOXEL_5: Shot = Shot::installed_at("view-distance-voxel", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 5);
static VD_VOXEL_9: Shot = Shot::installed_at("view-distance-voxel", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 9);
static VD_VOXEL_13: Shot = Shot::installed_at("view-distance-voxel", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 13);
static VD_VOXEL_17: Shot = Shot::installed_at("view-distance-voxel", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 17);
static VD_VOXEL_21: Shot = Shot::installed_at("view-distance-voxel", VD_EYE, VD_TARGET, VD_FOV, VD_VIEW, 21);
const VD_EYE: [f32; 3] = [6.0, 6.0, 20.0];
const VD_TARGET: [f32; 3] = [0.0, 6.0, -1000.0];
/// The recording's 40 degrees widened to its 644 x 404 view (tools/board/board.py render_case)
const VD_FOV: f32 = 44.435_658;
const VD_VIEW: (u32, u32) = (644, 404);

/// What differs in a view-distance picture from the recording: the floor at three points and two pillars' faces (means of 4x4
/// pixels, within 2/255), and the farthest right-side pillar drawn (`farthest`), found as in the recording: drawn where its middle
/// differs by more than 6 of 255 from the sky 4 pixels further right.
fn pillars_as_recorded(farthest: u32, levels: [[f32; 3]; 5]) -> impl FnOnce(&super::recorded_scenes::Picture) -> super::recorded_scenes::Verdict {
	move |picture| {
		// where a point shows in the recording's 640 x 360 frame, the middle of the 644 x 404 view
		let (eye, target, fov) = (Vec3::from(VD_EYE), Vec3::from(VD_TARGET), 40.0f32);
		let project = |point: Vec3| -> (usize, usize) {
			let ahead = (target - eye).normalize();
			let right = ahead.cross(Vec3::Y).normalize();
			let offset = point - eye;
			let scale = 360.0 / 2.0 / (fov.to_radians() / 2.0).tan() / offset.dot(ahead);
			((320.0 + scale * offset.dot(right)).round() as usize + 2, (180.0 - scale * offset.dot(right.cross(ahead))).round() as usize + 22)
		};
		let pixel = |x: usize, y: usize, channel: usize| picture.at(x, y)[channel] as f32;
		let points = [Vec3::new(-10.0, 0.0, -28.0), Vec3::new(2.0, 0.0, -24.0), Vec3::new(14.0, 0.0, -30.0), Vec3::new(-3.0, 12.0, -48.5), Vec3::new(3.0, 10.0, -98.5)];
		let (mut misses, mut worst) = (Vec::new(), 0.0f32);
		for (point, studio) in points.iter().zip(levels) {
			let (x, y) = project(*point);
			let level: [f32; 3] = [0, 1, 2].map(|channel| (0..16).map(|index| pixel(x - 2 + index % 4, y - 2 + index / 4, channel)).sum::<f32>() / 16.0);
			let off = level.iter().zip(studio).map(|(got, studio)| (got - studio).abs()).fold(0.0, f32::max);
			worst = worst.max(off);
			if off > 2.0 {
				misses.push(format!("{point}: {level:.2?}, recorded {studio:?}"));
			}
		}
		let drawn = (1..=20u32)
			.map(|half| half * 2)
			.filter(|&k| {
				let (x, y) = project(Vec3::new(3.0, 18.0, -50.0 * k as f32));
				(0..3).any(|channel| (pixel(x, y, channel) - pixel(x + 4, y, channel)).abs() > 6.0)
			})
			.max()
			.unwrap_or(0);
		if drawn != farthest {
			misses.push(format!("pillars drawn to #{drawn}, recorded #{farthest}"));
		}
		super::recorded_scenes::Verdict { worst, misses, of: points.len() + 1 }
	}
}

/// Lighting.ShadowSoftness: "Controls how blurry the shadows are."; environment/lighting: "The ShadowSoftness property adjusts how
/// blurry shadows are from a value of 0 (hard edges) to 1 (soft edges)."; "Shadows — Configures how a user experiences shadows
/// within the game."
/// Source: docs https://create.roblox.com/docs/environment/lighting
#[test]
fn shadow_softness_blurs_the_edges() {
	let views = Views::new();
	let parts = [floor(), block(Vec3::ZERO, 12.0)];
	let edge = |softness: f32| {
		let mut properties = style(false, true).to_vec();
		properties.push(("ShadowSoftness", softness.into()));
		edge_width_from(&views, &morning(&parts, &properties), SHADOW_END, None, 4.0)
	};
	let widths = [0.0, 0.5, 1.0].map(edge);
	assert!(widths[0] < widths[1] && widths[1] < widths[2], "hard edges to soft ones: {widths:?}");
}

/// Lighting.ShadowSoftness: "This property only works when Technology mode is ShadowMap or Future and the device is capable of
/// rendering shadow maps."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn shadow_softness_needs_shadow_maps() {
	let views = Views::new();
	let parts = [floor(), block(Vec3::ZERO, 12.0)];
	let changes = |value: u32, quality: Option<u32>| {
		let [hard, soft] = [0.0f32, 1.0].map(|softness| {
			let mut properties = technology(value).to_vec();
			properties.push(("ShadowSoftness", softness.into()));
			views.draw(&saved(&parts, &properties), &ViewRequest { quality, ..above(SHADOW_END, 20.0) })
		});
		hard != soft
	};
	assert!(changes(3, None) && changes(4, None), "ShadowMap and Future");
	assert!(!changes(1, None), "Voxel");
	assert!(!changes(3, Some(1)) && !changes(4, Some(1)), "a quality level without shadow maps");
}

/// Enum.Technology.Voxel, Lighting.Technology: "Uses a 4×4×4 voxel map for light and shadow calculation."
/// Source: docs https://create.roblox.com/docs/reference/engine/enums/Technology
#[test]
fn a_voxel_place_draws_shadows_on_the_4_stud_grid() {
	let views = Views::new();
	let voxel = |parts: &[PartSpec]| saved(parts, &technology(1));
	assert!(shifted(&views, voxel, 4.0) <= 2.0, "moved by a voxel: {}", shifted(&views, voxel, 4.0));
	assert!(shifted(&views, voxel, 2.0) > 10.0, "moved by half of one: {}", shifted(&views, voxel, 2.0));
}

/// Enum.Technology.ShadowMap, Lighting.Technology: "Features shadow mapping that produces more realistic and crisp shadows from
/// sunlight or directional light sources."
/// Source: docs https://create.roblox.com/docs/reference/engine/enums/Technology
#[test]
fn a_shadow_map_place_has_crisp_sun_shadows() {
	let views = Views::new();
	let edge = |value: u32| edge_width(&views, &saved(&[floor(), block(Vec3::ZERO, 12.0)], &technology(value)), SHADOW_END, None);
	assert!(edge(3) < 1.0 && edge(1) > edge(3) * 2.0, "{} studs, {} under Voxel", edge(3), edge(1));
}

/// Enum.Technology.Future, Lighting.Technology: "Features the most advanced technology for high-fidelity lighting and shadows." Its
/// sun's shadows are as crisp as ShadowMap's, and a lamp's shadow, which ShadowMap leaves to the voxels, is crisp too.
/// Source: docs https://create.roblox.com/docs/reference/engine/enums/Technology
#[test]
fn a_future_place_has_crisp_lamp_shadows_too() {
	let views = Views::new();
	let edge = |value: u32| edge_width(&views, &saved(&[floor(), block(Vec3::ZERO, 12.0)], &technology(value)), SHADOW_END, None);
	assert!(edge(4) <= edge(3), "{} studs, {} under ShadowMap", edge(4), edge(3));
	let styled = |value: u32| {
		let read = saved(&[], &technology(value)).environment;
		lamp_edge(&views, read.soft_lighting(), read.prioritize_lighting_quality)
	};
	assert!(styled(4) < 1.0 && styled(3) > styled(4) * 2.0, "{} studs, {} under ShadowMap", styled(4), styled(3));
}

/// classes/Lighting: "It includes a range of adjustable properties that you can use to change how lighting appears and interacts with
/// other objects, as summarized in Lighting Properties." Each property of that guide changes the picture of one scene.
/// Source: docs https://create.roblox.com/docs/environment/lighting
#[test]
fn every_property_of_the_lighting_guide_changes_the_picture() {
	let views = Views::new();
	let parts = [floor(), block(Vec3::ZERO, 12.0), PartSpec { name: "Ball".into(), shape: Some(0), cframe: Affine3A::from_translation(Vec3::new(14.0, 4.0, 8.0)), size: Vec3::splat(8.0), reflectance: 0.5, ..Default::default() }];
	let shown = |properties: Properties| {
		let mut all = vec![("ClockTime", Variant::from(9.0f32)), ("GeographicLatitude", 23.5f32.into()), ("Brightness", 1.0f32.into()), ("GlobalShadows", true.into()), ("OutdoorAmbient", grey(0.3)), ("FogEnd", 100.0f32.into()), ("FogStart", 60.0f32.into())];
		all.extend(properties.iter().cloned());
		views.draw(&scene(&parts, &all, vec![skybox(&views, [[120, 160, 220]; 6])]), &view(Vec3::new(10.0, 40.0, 60.0), Vec3::new(0.0, 4.0, 0.0)))
	};
	let plain = shown(&[]);
	let changed: [(&'static str, Variant); 17] = [
		("Ambient", grey(0.5)),
		("OutdoorAmbient", grey(0.6)),
		("Brightness", 2.0f32.into()),
		("ColorShift_Top", color(1.0, 0.0, 0.0)),
		("ColorShift_Bottom", color(0.0, 0.0, 1.0)),
		("ExposureCompensation", 0.5f32.into()),
		("GlobalShadows", false.into()),
		("ShadowSoftness", 1.0f32.into()),
		("ClockTime", 15.0f32.into()),
		("TimeOfDay", Variant::String("16:00:00".into())),
		("GeographicLatitude", 60.0f32.into()),
		("EnvironmentDiffuseScale", 1.0f32.into()),
		("EnvironmentSpecularScale", 1.0f32.into()),
		("LightingStyle", Enum::from_u32(1).into()),
		("FogColor", color(1.0, 0.2, 0.2)),
		("FogEnd", 80.0f32.into()),
		("FogStart", 20.0f32.into()),
	];
	let mut same = Vec::new();
	for (name, value) in changed {
		// (a Sun at 9 without quality first: the style shows in the voxels alone)
		let (before, after) = match name {
			"LightingStyle" => (shown(&[("PrioritizeLightingQuality", false.into())]), shown(&[("PrioritizeLightingQuality", false.into()), (name, value)])),
			// (Lighting.ColorShift_Bottom: "the influence of `ColorShift_Bottom` can be very hard to identify when
			// `Class.Lighting.GlobalShadows|GlobalShadows` is enabled": it shows with them off)
			"ColorShift_Bottom" => (shown(&[("GlobalShadows", false.into())]), shown(&[("GlobalShadows", false.into()), (name, value)])),
			// (TimeOfDay counts where no ClockTime is set)
			"TimeOfDay" => (plain.clone(), {
				let all = [(name, value), ("GeographicLatitude", 23.5f32.into()), ("Brightness", 1.0f32.into()), ("GlobalShadows", true.into()), ("OutdoorAmbient", grey(0.3))];
				views.draw(&scene(&parts, &all, vec![]), &view(Vec3::new(10.0, 40.0, 60.0), Vec3::new(0.0, 4.0, 0.0)))
			}),
			_ => (plain.clone(), shown(&[(name, value)])),
		};
		let most = before.iter().zip(&after).flat_map(|(a, b)| (0..3).map(move |channel| (a[channel] - b[channel]).abs())).fold(0.0, f32::max);
		if most < 3.0 {
			same.push((name, most));
		}
	}
	assert!(same.is_empty(), "{same:?}");
}

/// classes/Lighting: "Lighting may also contain an Atmosphere object to render realistic atmospheric effects, including particle
/// density, haze, glare, and color."
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/Lighting
#[test]
fn an_atmosphere_in_lighting_has_density_haze_glare_and_color() {
	let views = Views::new();
	// far hills under a low sun towards +X
	let hills = PartSpec { cframe: Affine3A::from_translation(Vec3::new(800.0, 0.0, 0.0)), size: Vec3::new(10.0, 200.0, 2000.0), ..slab([40, 90, 40]) };
	let shown = |atmosphere: Option<Properties>| {
		let mut children = vec![skybox(&views, [[90, 120, 200]; 6])];
		children.extend(atmosphere.map(|properties| InstanceBuilder::new("Atmosphere").with_properties([("Density", Variant::from(0.3f32)), ("Haze", 2.0f32.into()), ("Glare", 1.0f32.into()), ("Color", color(0.7, 0.7, 0.7))]).with_properties(properties.iter().cloned())));
		let scene = scene(std::slice::from_ref(&hills), &[("ClockTime", 7.5f32.into()), ("GeographicLatitude", 23.5f32.into()), ("Brightness", 1.0f32.into()), ("Ambient", grey(0.5))], children);
		views.draw(&scene, &ViewRequest { background: Background::Sky, ..view(Vec3::ZERO, Vec3::new(1.0, 0.25, 0.0)) })
	};
	let (none, plain) = (shown(None), shown(Some(&[])));
	assert!(none != plain, "an Atmosphere");
	let changed: [(&'static str, Variant); 4] = [("Density", 0.6f32.into()), ("Haze", 6.0f32.into()), ("Glare", 8.0f32.into()), ("Color", color(0.9, 0.4, 0.2))];
	for (name, value) in changed {
		let after = shown(Some(&[(name, value)]));
		let most = plain.iter().zip(&after).flat_map(|(a, b)| (0..3).map(move |channel| (a[channel] - b[channel]).abs())).fold(0.0, f32::max);
		assert!(most > 5.0, "{name}: {most}");
	}
}

/// environment/lighting: "The ColorShift_Top property sets a hue that reflects from surfaces facing the sun or moon."
/// Lighting.ColorShift_Top: "The hue represented in light reflected from surfaces facing the sun or moon."
/// Source: docs https://create.roblox.com/docs/environment/lighting
#[test]
fn color_shift_top_shows_under_the_sun_and_the_moon() {
	let views = Views::new();
	for (body, time) in [("sun", 12.0), ("moon", 0.0)] {
		let [plain_top, plain_bottom] = top_and_bottom(&views, time, &[]);
		let [top, bottom] = top_and_bottom(&views, time, &[("ColorShift_Top", color(1.0, 0.0, 0.0))]);
		assert!(top[0] - top[2] > plain_top[0] - plain_top[2] + 15.0, "facing the {body}: {top:?}, {plain_top:?}");
		assert_eq!(bottom, plain_bottom, "facing away from the {body}");
	}
}

/// environment/lighting: "The ColorShift_Bottom property sets a hue that reflects from surfaces that are facing away from the sun or
/// moon."
/// Source: docs https://create.roblox.com/docs/environment/lighting
#[test]
fn color_shift_bottom_shows_away_from_the_sun_and_the_moon() {
	let views = Views::new();
	for (body, time) in [("sun", 12.0), ("moon", 0.0)] {
		let [plain_top, plain_bottom] = top_and_bottom(&views, time, &[]);
		let [top, bottom] = top_and_bottom(&views, time, &[("ColorShift_Bottom", color(0.0, 0.0, 1.0))]);
		assert!(bottom[2] - bottom[0] > plain_bottom[2] - plain_bottom[0] + 10.0, "facing away from the {body}: {bottom:?}, {plain_bottom:?}");
		assert_eq!(top, plain_top, "facing the {body}");
	}
}

/// environment/lighting, Brightness: "This can help increase the contrast between brightly illuminated areas and shadows, simulating
/// bright sunshine and warmer weather."
/// Source: docs https://create.roblox.com/docs/environment/lighting
#[test]
fn a_higher_brightness_raises_the_contrast_with_the_shadows() {
	let views = Views::new();
	let contrast = |brightness: f32| {
		let scene = morning(&[floor(), block(Vec3::ZERO, 12.0)], &[("Brightness", brightness.into()), ("GlobalShadows", true.into()), ("Ambient", grey(0.3))]);
		floor_level(&views, &scene, 12.0, 0.0) - floor_level(&views, &scene, -12.0, 0.0)
	};
	let contrasts = [0.0, 0.5, 1.0, 2.0, 4.0].map(contrast);
	assert!(contrasts[0].abs() <= 1.0 && contrasts.windows(2).all(|pair| pair[1] > pair[0] + 5.0), "{contrasts:?}");
}
