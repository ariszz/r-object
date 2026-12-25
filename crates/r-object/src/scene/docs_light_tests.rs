//! What Roblox's public documentation (Roblox/creator-docs at 922ac3d7) says about the properties of Lighting, its
//! children, light sources and clouds, one test per quoted sentence. How it looks: `render/docs_light_tests.rs`.

use glam::{Affine3A, Vec3};
use rbx_dom_weak::types::{Color3, Enum, Ref, Variant, Vector3};
use rbx_dom_weak::{InstanceBuilder, WeakDom};

use super::build::{ModelBuilder, PartSpec, cframe};
use super::environment::{Environment, PostEffect};
use super::load::Document;
use super::{LightKind, Scene};

/// A place holding a Workspace with `world` in it and a Lighting with `properties` and `children`.
fn place(world: Vec<InstanceBuilder>, properties: &[(&'static str, Variant)], children: Vec<InstanceBuilder>) -> Document {
	let lighting = InstanceBuilder::new("Lighting").with_properties(properties.iter().cloned()).with_children(children);
	Document::new(WeakDom::new(InstanceBuilder::new("DataModel").with_children([InstanceBuilder::new("Workspace").with_children(world), lighting])))
}

fn environment(document: &Document) -> Environment {
	super::extract::environment(document).expect("a Lighting")
}

fn lit(properties: &[(&'static str, Variant)], children: Vec<InstanceBuilder>) -> Environment {
	environment(&place(Vec::new(), properties, children))
}

fn rgb(level: f32) -> Vec3 {
	Vec3::splat(level / 255.0)
}

#[test]
fn lighting_defaults() {
	// reference/engine/classes/Lighting: "`Ambient` defaults to `[0, 0, 0]` (black)", "`OutdoorAmbient` defaults to
	// `[127, 127, 127]`", EnvironmentDiffuseScale and EnvironmentSpecularScale "with a default of `0`",
	// ExposureCompensation "Defaults to `0`", ShadowSoftness "with a default of `0.2`", ColorShift_Bottom
	// "when `Class.Lighting.GlobalShadows|GlobalShadows` is enabled (default)"
	let lighting = lit(&[], Vec::new());
	assert_eq!(lighting.ambient, Vec3::ZERO);
	assert!((lighting.outdoor_ambient - rgb(127.0)).abs().max_element() < 1e-6, "{}", lighting.outdoor_ambient);
	assert_eq!((lighting.environment_diffuse_scale, lighting.environment_specular_scale), (0.0, 0.0));
	assert_eq!((lighting.exposure_compensation, lighting.shadow_softness, lighting.global_shadows), (0.0, 0.2, true));
}

#[test]
fn time_of_day_is_a_24_hour_string() {
	// reference/engine/classes/Lighting, TimeOfDay: `"11:00"`, `"21:30"`; environment/lighting.md: "6.3 = 06:18:00"
	for (text, hours) in [("11:00", 11.0), ("21:30", 21.5), ("06:18:00", 6.3), ("00:00:00", 0.0)] {
		let read = lit(&[("TimeOfDay", Variant::String(text.into()))], Vec::new()).clock_time;
		assert!((read - hours).abs() < 1e-4, "{text}: {read}");
	}
}

#[test]
fn sky_defaults() {
	// reference/engine/classes/Sky: the textures each property "Defaults to", SunAngularSize "Defaults to `21`",
	// MoonAngularSize "Defaults to `11`", CelestialBodiesShown "Defaults to `true`"
	let sky = lit(&[], vec![InstanceBuilder::new("Sky")]).sky.expect("a Sky");
	let face = |name: &str| format!("rbxasset://textures/sky/sky512_{name}.tex");
	assert_eq!(sky.skybox, ["bk", "dn", "ft", "lf", "rt", "up"].map(face));
	assert_eq!((sky.sun_texture.as_str(), sky.moon_texture.as_str()), ("rbxasset://sky/sun.jpg", "rbxasset://sky/moon.jpg"));
	assert_eq!((sky.sun_angular_size, sky.moon_angular_size, sky.celestial_bodies_shown), (21.0, 11.0, true));
}

#[test]
fn a_clouds_object_turned_off_leaves_another_one_drawn() {
	// reference/engine/classes/Clouds, Enabled: "Useful for toggling on/off different `Class.Clouds` objects that exist in the
	// same place."
	let clouds = |enabled: [bool; 2]| {
		let of = |enabled: bool, cover: f32| InstanceBuilder::new("Clouds").with_property("Enabled", enabled).with_property("Cover", cover);
		let terrain = InstanceBuilder::new("Terrain").with_children([of(enabled[0], 0.25), of(enabled[1], 0.75)]);
		environment(&place(vec![terrain], &[], Vec::new())).clouds.map(|clouds| clouds.cover)
	};
	assert_eq!(clouds([true, false]), Some(0.25));
	assert_eq!(clouds([false, true]), Some(0.75), "the second object alone is on");
	assert_eq!(clouds([false, false]), None);
}

/// A place whose Workspace holds two cameras, the second its CurrentCamera, each with `effects`' children.
fn cameras(other: Vec<InstanceBuilder>, current: Vec<InstanceBuilder>, lighting: Vec<InstanceBuilder>) -> Document {
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	let workspace = dom.insert(root, InstanceBuilder::new("Workspace"));
	dom.insert(workspace, InstanceBuilder::new("Camera").with_name("Other").with_children(other));
	let camera = dom.insert(workspace, InstanceBuilder::new("Camera").with_children(current));
	dom.get_by_ref_mut(workspace).unwrap().properties.insert("CurrentCamera".into(), Variant::Ref(camera));
	dom.insert(root, InstanceBuilder::new("Lighting").with_children(lighting));
	Document::new(dom)
}

#[test]
fn post_effects_work_under_lighting_and_the_current_camera() {
	// reference/engine/classes/PostEffect: "Objects of this kind should be parented to the `Class.Lighting` or the
	// `Class.Workspace.CurrentCamera` in order to work."
	let blur = |size: f32| InstanceBuilder::new("BlurEffect").with_property("Size", size);
	let effects = |document: &Document| environment(document).effects;
	assert_eq!(effects(&cameras(vec![], vec![blur(9.0)], vec![])), [PostEffect::Blur { size: 9.0 }]);
	assert_eq!(effects(&cameras(vec![], vec![blur(9.0)], vec![blur(4.0)])), [PostEffect::Blur { size: 4.0 }, PostEffect::Blur { size: 9.0 }]);
	assert!(effects(&cameras(vec![blur(9.0)], vec![], vec![])).is_empty(), "a camera that isn't the current one");
	assert!(effects(&cameras(vec![], vec![blur(9.0).with_property("Enabled", false)], vec![])).is_empty());
	// the current camera of a file that names none is the Workspace's camera
	let unnamed = place(vec![InstanceBuilder::new("Camera").with_child(blur(9.0))], &[], Vec::new());
	assert_eq!(effects(&unnamed), [PostEffect::Blur { size: 9.0 }]);
	let part = place(vec![InstanceBuilder::new("Part").with_child(blur(9.0))], &[], Vec::new());
	assert!(effects(&part).is_empty(), "an effect in a part");
	// only post effects: a Sky or an Atmosphere belongs to Lighting
	let sky = environment(&cameras(vec![], vec![InstanceBuilder::new("Sky"), InstanceBuilder::new("Atmosphere")], vec![]));
	assert!(sky.sky.is_none() && sky.atmosphere.is_none());
}

#[test]
fn a_camera_effect_changed_while_playing_is_seen() {
	// (the same sentence: the camera's effects are read again when one of them changes or moves)
	let blur = || InstanceBuilder::new("BlurEffect").with_name("Menu").with_property("Size", 9.0f32).with_property("Enabled", false);
	let mut document = cameras(vec![], vec![blur()], vec![]);
	let mut kept = super::extract::kept::KeptWalk::new(&document, false);
	assert!(kept.scene().environment.effects.is_empty());
	let effect = document.dom.descendants().find(|instance| instance.class == "BlurEffect").unwrap().referent();
	document.dom.get_by_ref_mut(effect).unwrap().properties.insert("Enabled".into(), Variant::Bool(true));
	let mut changes = super::playback::Changes::default();
	changes.props.push((effect, "Enabled".into()));
	kept.update_seen(&document, &changes, None);
	assert_eq!(kept.scene().environment.effects, [PostEffect::Blur { size: 9.0 }]);
	let camera = document.dom.get_by_ref(effect).unwrap().parent();
	let workspace = document.dom.get_by_ref(camera).unwrap().parent();
	let folder = document.dom.insert(workspace, InstanceBuilder::new("Folder"));
	let mut changes = super::playback::Changes::default();
	changes.came.push(folder);
	kept.update_seen(&document, &changes, None);
	assert_eq!(kept.scene().environment.effects.len(), 1);
	document.dom.transfer_within(effect, folder);
	let mut changes = super::playback::Changes::default();
	changes.parents.push((effect, camera));
	kept.update_seen(&document, &changes, None);
	assert!(kept.scene().environment.effects.is_empty(), "moved out of the camera");
}

#[test]
fn color_grading_is_lightings_last_one() {
	// reference/engine/classes/ColorGradingEffect: "will be ignored if parented elsewhere. Multiple instances cannot be combined
	// and only the most recently parented instance to `Class.Lighting` will be applied."
	let grading = |preset: u32| InstanceBuilder::new("ColorGradingEffect").with_property("TonemapperPreset", Enum::from_u32(preset));
	let last = |document: &Document| {
		environment(document).effects.iter().rev().find_map(|effect| match effect {
			PostEffect::ColorGrading { tonemapper } => Some(*tonemapper),
			_ => None,
		})
	};
	assert_eq!(last(&cameras(vec![], vec![grading(1)], vec![])), None, "the camera's is ignored");
	assert_eq!(last(&cameras(vec![], vec![grading(1)], vec![grading(1), grading(0)])), Some(0));
	assert_eq!(last(&cameras(vec![], vec![], vec![grading(0), grading(1)])), Some(1));
}

fn light(class: &str, properties: &[(&'static str, Variant)]) -> InstanceBuilder {
	InstanceBuilder::new(class).with_properties(properties.iter().cloned())
}

/// A part 10 studs up with `children` in it, and an attachment 3 studs right of its middle holding `attached`.
fn lamp(children: Vec<InstanceBuilder>, attached: Vec<InstanceBuilder>) -> Scene {
	let mut model = ModelBuilder::new("Lamp");
	let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(0.0, 10.0, 0.0)), size: Vec3::new(4.0, 2.0, 6.0), ..Default::default() });
	for child in children {
		model.child(part, child);
	}
	let attachment = model.child(part, InstanceBuilder::new("Attachment").with_property("CFrame", cframe(Affine3A::from_translation(Vec3::new(3.0, 0.0, 0.0)))));
	for child in attached {
		model.child(attachment, child);
	}
	super::extract::extract(&model.into_document())
}

#[test]
fn light_range_is_clamped_to_120_studs() {
	// reference/engine/classes/Lighting, ExtendLightRangeTo120: "The maximum `Class.PointLight.Range|Range` of
	// `Class.PointLight`, `Class.SpotLight`, and `Class.SurfaceLight` objects is always 120 studs"
	for class in ["PointLight", "SpotLight", "SurfaceLight"] {
		for (range, reaches) in [(60.0f32, 60.0), (120.0, 120.0), (500.0, 120.0), (f32::INFINITY, 120.0)] {
			let scene = lamp(vec![light(class, &[("Range", range.into())])], vec![light(class, &[("Range", range.into())])]);
			assert_eq!(scene.lights.iter().map(|light| light.range).collect::<Vec<_>>(), [reaches; 2], "{class} of {range}");
		}
	}
}

#[test]
fn extending_the_light_range_changes_nothing() {
	// reference/engine/classes/Lighting, ExtendLightRangeTo120: "this property does not change that clamp." Scripts can't set
	// it, but files hold it.
	let range = |extend: u32, range: f32| {
		let mut model = ModelBuilder::new("Docs");
		let part = model.part(&PartSpec::default());
		model.child(part, light("PointLight", &[("Range", range.into())]));
		let root = model.dom.root_ref();
		model.child(root, InstanceBuilder::new("Lighting").with_property("ExtendLightRangeTo120", Enum::from_u32(extend)));
		super::extract::extract(&model.into_document()).lights[0].range
	};
	// Enum.RolloutState: Default, Disabled, Enabled
	for extend in [0, 1, 2] {
		assert_eq!([60.0, 90.0, 120.0, 500.0].map(|studs| range(extend, studs)), [60.0, 90.0, 120.0, 120.0], "{extend}");
	}
}

#[test]
fn light_brightness_defaults_to_1() {
	// reference/engine/classes/Light, Brightness: "Sets how bright the emitted light is, defaults to 1."
	for class in ["PointLight", "SpotLight", "SurfaceLight"] {
		assert_eq!(lamp(vec![light(class, &[])], vec![]).lights[0].brightness, 1.0, "{class}");
	}
}

#[test]
fn lights_shine_from_the_part_or_attachment_that_holds_them() {
	// reference/engine/classes/PointLight: "it must be the direct child of a `Class.BasePart` or `Class.Attachment`"; "the light
	// will emanate from the part's `Class.BasePart.Position`"; "from the attachment's `Class.Attachment.WorldPosition`"
	let scene = lamp(vec![light("PointLight", &[]), InstanceBuilder::new("Folder").with_child(light("PointLight", &[]))], vec![light("PointLight", &[])]);
	let places: Vec<Vec3> = scene.lights.iter().map(|light| light.cframe.translation.into()).collect();
	assert_eq!(places.len(), 2, "the one in the Folder gives no light: {places:?}");
	assert!(places.contains(&Vec3::new(0.0, 10.0, 0.0)) && places.contains(&Vec3::new(3.0, 10.0, 0.0)), "{places:?}");
}

#[test]
fn a_surface_light_in_an_attachment_is_a_spot_light() {
	// reference/engine/classes/SurfaceLight: "If parented to an attachment SurfaceLight is equivalent to a `Class.SpotLight`."
	let same: [(&'static str, Variant); 4] = [("Range", 20.0f32.into()), ("Angle", 70.0f32.into()), ("Face", Enum::from_u32(1).into()), ("Shadows", true.into())];
	let scene = lamp(vec![light("SurfaceLight", &same)], vec![light("SurfaceLight", &same), light("SpotLight", &same)]);
	let (attached, held): (Vec<_>, Vec<_>) = scene.lights.iter().partition(|light| light.cframe.translation.x > 1.0);
	assert_eq!(held.iter().map(|light| light.kind).collect::<Vec<_>>(), [LightKind::Surface], "a part's keeps its face");
	assert_eq!(attached.iter().map(|light| light.kind).collect::<Vec<_>>(), [LightKind::Spot; 2]);
	let [surface, spot] = attached[..] else { panic!("two lights") };
	assert_eq!((surface.range, surface.angle, surface.face, surface.part_size), (spot.range, spot.angle, spot.face, spot.part_size));
}

#[test]
fn viewport_frame_light_defaults_and_the_global_skybox_angle() {
	// ui/viewport-frames.md: Ambient "Defaults to Color3.fromRGB(200, 200, 200)", LightColor "Color3.fromRGB(140, 140, 140)",
	// LightDirection "(-1, -1, -1)"; environment/skybox.md: "If you utilize a `Class.Sky` within a `Class.ViewportFrame`, it will
	// reflect the global `Class.Sky.SkyboxOrientation|SkyboxOrientation` values. You cannot adjust the angle per `Class.ViewportFrame`."
	let frame_light = |global: Option<f32>| {
		let (document, _) = framed_sky(global, turned(90.0));
		let scene = super::extract::extract(&document);
		scene.guis[0].viewports[0].scene.environment.viewport.clone().expect("lit by the frame")
	};
	let light = frame_light(None);
	assert!((light.ambient - rgb(200.0)).abs().max_element() < 1e-4 && (light.light_color - rgb(140.0)).abs().max_element() < 1e-4);
	assert_eq!(light.light_direction, Vec3::NEG_ONE);
	assert_eq!(light.sky.expect("the frame's Sky").skybox_orientation, Vec3::ZERO, "no Sky in Lighting: not turned");
	assert_eq!(frame_light(Some(30.0)).sky.expect("the frame's Sky").skybox_orientation, Vec3::new(0.0, 30.0, 0.0));
}

fn turned(degrees: f32) -> InstanceBuilder {
	InstanceBuilder::new("Sky").with_property("SkyboxOrientation", Vector3::new(0.0, degrees, 0.0))
}

/// A place with a Sky `global` degrees turned in Lighting, if any, and a ScreenGui's ViewportFrame that holds the Sky `own` and
/// a part; Lighting's Sky.
fn framed_sky(global: Option<f32>, own: InstanceBuilder) -> (Document, Ref) {
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	let lighting = dom.insert(root, InstanceBuilder::new("Lighting"));
	let sky = global.map_or(Ref::none(), |degrees| dom.insert(lighting, turned(degrees)));
	let player_gui = dom.insert(root, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
	let gui = dom.insert(player_gui, InstanceBuilder::new("ScreenGui"));
	let full = rbx_dom_weak::types::UDim2::new(rbx_dom_weak::types::UDim::new(1.0, 0), rbx_dom_weak::types::UDim::new(1.0, 0));
	let pose = cframe(Affine3A::from_translation(Vec3::new(0.0, 0.0, 12.0)));
	dom.insert(gui, InstanceBuilder::new("ViewportFrame").with_property("Size", full).with_property("CameraCFrame", pose).with_child(own).with_child(InstanceBuilder::new("Part")));
	let mut document = Document::new(dom);
	document.roots = vec![player_gui];
	(document, sky)
}

/// The angles the one ViewportFrame's world is drawn at: its environment's and its light's.
fn framed_angles(scene: &Scene) -> [f32; 2] {
	let environment = &scene.guis[0].viewports[0].scene.environment;
	[&environment.sky, &environment.viewport.as_ref().unwrap().sky].map(|sky| sky.as_ref().unwrap().skybox_orientation.y)
}

#[test]
fn a_kept_viewport_frame_turns_when_only_the_global_angle_changes() {
	// (environment/skybox.md, the sentence above: the frame's picture depends on an instance outside it)
	let (mut document, sky) = framed_sky(Some(30.0), InstanceBuilder::new("Sky"));
	let mut kept = super::extract::kept::KeptWalk::new(&document, false);
	assert_eq!(framed_angles(kept.scene()), [30.0; 2]);
	document.dom.get_by_ref_mut(sky).unwrap().properties.insert("SkyboxOrientation".into(), Variant::Vector3(Vector3::new(0.0, 75.0, 0.0)));
	let mut changes = super::playback::Changes::default();
	changes.props.push((sky, "SkyboxOrientation".into()));
	kept.update_seen(&document, &changes, None);
	assert_eq!(framed_angles(kept.scene()), [75.0; 2], "the live scene");
}

#[test]
fn a_played_viewport_frame_turns_when_only_the_global_angle_changes() {
	// (the same, where a playback's frames keep what its changes don't touch)
	let (mut document, _) = framed_sky(Some(30.0), InstanceBuilder::new("Sky"));
	let playback = super::playback::Playback { actions: vec![super::playback::spec::set("Lighting.Sky.SkyboxOrientation=0,75,0@0.5").unwrap()], ..Default::default() };
	let mut reuse = None;
	for (time, angle) in [(0.0, 30.0), (1.0, 75.0), (0.2, 30.0)] {
		let resolved = playback.resolve_at(&document, time).unwrap();
		let undo = resolved.apply_state(&mut document).unwrap();
		let reuse = reuse.get_or_insert_with(|| super::extract::RootReuse::new(&document, &resolved.touched()));
		assert!(reuse.count() > 0, "the GUI is kept between the frames");
		assert_eq!(framed_angles(&super::extract::extract_reusing(&document, reuse, &undo)), [angle; 2], "at {time} s");
		undo.restore(&mut document);
	}
}

#[test]
fn a_lent_lighting_turns_the_viewport_frames() {
	// (a scene drawn under another place's Lighting)
	let (document, _) = framed_sky(Some(30.0), InstanceBuilder::new("Sky"));
	let mut scene = super::extract::extract(&document);
	scene.set_environment(environment(&framed_sky(Some(120.0), InstanceBuilder::new("Sky")).0));
	assert_eq!(framed_angles(&scene), [120.0; 2]);
}

#[test]
fn new_properties_are_read_from_both_file_formats() {
	// reference/engine/classes/Atmosphere, StartDistance, and Lighting, AmbientOcclusionIntensity: properties the bundled
	// property database does not know yet
	let document = place(vec![], &[("AmbientOcclusionIntensity", 0.25f32.into()), ("Ambient", Color3::new(0.0, 0.5, 0.0).into())], vec![InstanceBuilder::new("Atmosphere").with_property("StartDistance", 250.0f32)]);
	let tops: Vec<Ref> = document.dom.root().children().to_vec();
	let (mut binary, mut xml) = (Vec::new(), Vec::new());
	rbx_binary::to_writer(&mut binary, &document.dom, &tops).unwrap();
	rbx_xml::to_writer(&mut xml, &document.dom, &tops, rbx_xml::EncodeOptions::new().property_behavior(rbx_xml::EncodePropertyBehavior::WriteUnknown)).unwrap();
	for (format, bytes) in [("binary", binary), ("XML", xml)] {
		let read = environment(&super::load::read_bytes(&bytes).unwrap());
		assert_eq!(read.ambient, Vec3::new(0.0, 0.5, 0.0), "{format}");
		assert_eq!(read.ambient_occlusion_intensity, 0.25, "{format}");
		assert!(read.atmosphere.is_some());
		assert_eq!(read.atmosphere_start_distance, 250.0, "{format}");
	}
}
