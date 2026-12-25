//! The direct light: the sun on plates of known roughness, metalness and normal, read as radiance and held against the
//! microfacet model mesh.wgsl's `direct_light` is (GGX, Smith's masking in Schlick's form, Schlick's Fresnel), worked out
//! here on its own. Scenes that need no Roblox content.

use super::fixture_state::{FixtureState, cached_file, file_uri};
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{ContentId, Enum, Vector3};

/// How far the camera stands from the plates, in studs.
const DISTANCE: f32 = 20.0;

/// The roughness map the Glass of these tests and of glass_tests has, of 255: Roblox's own is not there offline, and a missing map reads as 1.
const GLASS_ROUGHNESS: u8 = 13;
/// The brightest a surface is drawn, once exposed (common.wgsl's EXPOSED_CAP).
const EXPOSED_CAP: f32 = 7.84;

/// Puts an even roughness map of GLASS_ROUGHNESS in the place of Glass's own, in the asset cache under `state`, before the Assets
/// that read it are made.
pub(super) fn serve_glass_roughness(state: &std::path::Path) {
	serve_even_map(state, materials::built_in_textures(1568, true).and_then(|glass| glass.maps[3]).expect("Glass has a roughness map"), [GLASS_ROUGHNESS; 3]);
}

/// Puts even maps of these levels in the place of a material's own 2022 maps: colour, normal, metalness and roughness.
pub(super) fn serve_even_maps(state: &std::path::Path, material: u32, levels: [[u8; 3]; 4]) {
	let maps = materials::built_in_textures(material, true).expect("a material with maps").maps;
	for (id, level) in maps.iter().zip(levels) {
		serve_even_map(state, id.expect("each of the four maps"), level);
	}
}

/// One even map in the asset cache.
fn serve_even_map(state: &std::path::Path, id: &str, [r, g, b]: [u8; 3]) {
	crate::output::write_png(&cached_file(state, &format!("rbxassetid://{id}"), "bin"), 8, 8, &[r, g, b, 255].repeat(64), false).unwrap();
}

struct Kit {
	renderer: Renderer,
	state: FixtureState,
	quad: String,
	black: String,
}

/// A plate's look.
#[derive(Clone, Copy)]
struct Plate {
	/// the maps' levels; `None` for a part of `material`
	maps: Option<(u8, u8, u8)>,
	material: u32,
	color: u8,
	/// a black Decal over a part
	decal: bool,
	/// in a place with the 2022 materials
	use_2022: bool,
	/// a normal map of one direction, its x and y
	normal: Option<(u8, u8)>,
}

/// Where a plate stands: the camera this many degrees from the sun, the plate's normal `turn` degrees from the half
/// vector, about it by `about`.
#[derive(Clone, Copy, Debug)]
struct Place {
	view: f32,
	turn: f32,
	about: f32,
}

fn maps(color: u8, metalness: u8, roughness: u8) -> Plate {
	Plate { maps: Some((color, metalness, roughness)), material: 272, color: 255, decal: false, use_2022: true, normal: None }
}

fn part(material: u32, color: u8) -> Plate {
	Plate { maps: None, material, color, decal: false, use_2022: true, normal: None }
}

fn sun() -> Vec3 {
	environment::sun_direction(14.5, 0.0)
}

/// The directions to the camera, and of the plate's x, y and normal.
fn frame(place: Place) -> (Vec3, [Vec3; 3]) {
	let side = sun().cross(Vec3::Y).normalize();
	let (sin, cos) = place.view.to_radians().sin_cos();
	let view = (sun() * cos + side * sin).normalize();
	let half = (view + sun()).normalize();
	let across = half.cross(Vec3::new(0.3, 1.0, 0.2)).normalize();
	let axis = glam::Quat::from_axis_angle(half, place.about.to_radians()) * across;
	let normal = (glam::Quat::from_axis_angle(axis, place.turn.to_radians()) * half).normalize();
	let x = Vec3::Y.cross(normal).normalize();
	(view, [x, normal.cross(x), normal])
}

/// The lobe every light's highlight has on a surface of a roughness (materials::HIGHLIGHT_LEAST).
fn highlight(roughness: f32, nh: f32, nl: f32, nv: f32) -> f32 {
	let alpha = (materials::HIGHLIGHT_LEAST + (1.0 - materials::HIGHLIGHT_LEAST) * roughness).powi(2);
	let d = alpha * alpha / (nh * nh * (alpha * alpha - 1.0) + 1.0).powi(2);
	let strength = materials::HIGHLIGHT_STRENGTH * (1.0 + materials::HIGHLIGHT_ROUGH * alpha * alpha);
	strength * d * 0.25 / (materials::HIGHLIGHT_MASK + (1.0 - materials::HIGHLIGHT_MASK) * (nl + nv) / 2.0)
}

/// The model: what a plate reflects of the sun at Brightness 1, EnvironmentSpecularScale `scale`.
fn law(plate: Plate, place: Place, scale: f32) -> f32 {
	let (view, [x, y, normal]) = frame(place);
	let fade = 1.0 - DISTANCE / materials::SPECULAR_FADE[0];
	let (albedo, metalness, roughness) = match plate.maps {
		Some((color, metalness, roughness)) => (materials::MAP_ALBEDO * color as f32 / 255.0, metalness as f32 / 255.0, roughness as f32 / 255.0),
		None if plate.decal => (0.0, 0.0, materials::decal_shine(plate.material, plate.use_2022).0),
		None if plate.material == 1568 => ((plate.color as f32 / 255.0).powi(2), 0.0, GLASS_ROUGHNESS as f32 / 255.0),
		None => ((plate.color as f32 / 255.0).powi(2), 0.0, 0.4),
	};
	// (the maps are black or white alone: their decode does not matter)
	let slope = match (plate.maps, plate.normal) {
		(Some(_), Some((nx, ny))) => Vec2::new(nx as f32, ny as f32) / 127.0 - 1.0,
		_ => Vec2::ZERO,
	};
	let up = if plate.normal.is_some() { (1.0 - slope.length_squared()).sqrt() } else { 1.0 };
	let n = (x * slope.x + y * slope.y + normal * up).normalize();
	let half = (view + sun()).normalize();
	let (nl, nv, nh, vh) = (n.dot(sun()).max(0.0), n.dot(view), n.dot(half), view.dot(half));
	let m = metalness * scale * fade;
	let dielectric = if plate.decal { materials::decal_shine(plate.material, plate.use_2022).1 } else { 0.04 };
	let f0 = dielectric * (1.0 - m) + albedo * m;
	let f = f0 + (1.0 - f0) * (1.0 - vh).powi(5);
	// per π of the sun's radiance, as the diffuse term is
	nl * (albedo * (1.0 - m) * (1.0 - scale * fade * f) + highlight(roughness, nh, nl, nv) * f)
}

impl Kit {
	fn new(name: &str) -> Self {
		let state = FixtureState::new(name);
		serve_glass_roughness(state.path());
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let mut kit = Self { renderer: Renderer::new(gpu, assets).expect("a renderer"), state, quad: String::new(), black: String::new() };
		// a quad a stud wide facing +Z, u along +X and the image's up along +Y, its tangents the file's own
		let mut bytes = b"version 2.00\n".to_vec();
		bytes.extend_from_slice(&12u16.to_le_bytes());
		bytes.extend_from_slice(&[40, 12]);
		bytes.extend_from_slice(&4u32.to_le_bytes());
		bytes.extend_from_slice(&2u32.to_le_bytes());
		for (x, y) in [(-0.5f32, -0.5f32), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
			for value in [x, y, 0.0, 0.0, 0.0, 1.0, x + 0.5, 0.5 - y] {
				bytes.extend_from_slice(&value.to_le_bytes());
			}
			bytes.extend_from_slice(&[254, 127, 127, 254]);
			bytes.extend_from_slice(&[255; 4]);
		}
		for index in [0u32, 1, 2, 0, 2, 3] {
			bytes.extend_from_slice(&index.to_le_bytes());
		}
		let path = kit.state.path().join("quad.mesh");
		std::fs::write(&path, bytes).unwrap();
		kit.quad = file_uri(&path);
		kit.black = kit.image([0; 3]);
		kit
	}

	fn image(&self, rgb: [u8; 3]) -> String {
		let path = self.state.path().join(format!("{}-{}-{}.png", rgb[0], rgb[1], rgb[2]));
		crate::output::write_png(&path, 8, 8, &[rgb[0], rgb[1], rgb[2], 255].repeat(64), false).unwrap();
		file_uri(&path)
	}

	/// `scene` seen from `view` of `centre` with no ambient and a black sky, at a Brightness and ClockTime, an EnvironmentSpecularScale
	/// and a `linear_scale`.
	fn close_up(&self, mut scene: Scene, (brightness, clock_time): (f32, f32), specular_scale: f32, centre: Vec3, view: Vec3, linear_scale: f32) -> (Vec<ViewImage>, RenderStats) {
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, brightness);
		(environment.environment_diffuse_scale, environment.environment_specular_scale) = (0.0, specular_scale);
		(environment.clock_time, environment.geographic_latitude, environment.global_shadows) = (clock_time, 0.0, false);
		environment.sky = Some(crate::scene::environment::Sky { skybox: std::array::from_fn(|_| self.black.clone()), celestial_bodies_shown: false, ..Default::default() });
		let request = ViewRequest {
			width: 64,
			height: 64,
			camera: CameraSpec::LookAt { eye: (centre + view * DISTANCE).into(), target: centre.into(), fov: 2.0 },
			background: Background::Color([0.0; 3]),
			bloom: false,
			linear_scale: Some(linear_scale),
			..Default::default()
		};
		self.renderer.render(&scene, std::slice::from_ref(&request)).unwrap()
	}

	/// The middle of a plate's radiance under the sun at Brightness 1 and EnvironmentSpecularScale `scale`, the sky
	/// black, near `expected`.
	fn radiance(&self, plate: Plate, place: Place, scale: f32, expected: f32) -> f32 {
		let (view, [x, y, normal]) = frame(place);
		let centre = Vec3::new(0.0, 600.0, 0.0);
		let cframe = Affine3A::from_mat3_translation(glam::Mat3::from_cols(x, y, normal), centre);
		let mut model = ModelBuilder::new("Plate");
		if let Some((color, metalness, roughness)) = plate.maps {
			let size = Vec3::new(4.0, 4.0, 0.1);
			let part = model.part(&PartSpec { class: "MeshPart", name: "Plate".into(), cframe, size, color: [255; 3], material: 272, cast_shadow: false, ..Default::default() });
			model.set(part, "MeshId", ContentId::from(self.quad.as_str()));
			model.set(part, "InitialSize", Vector3::new(1.0, 1.0, 0.1));
			let gray = |level: u8| ContentId::from(self.image([level; 3]).as_str());
			let mut surface = InstanceBuilder::new("SurfaceAppearance").with_property("ColorMap", gray(color)).with_property("MetalnessMap", gray(metalness)).with_property("RoughnessMap", gray(roughness)).with_property("AlphaMode", Enum::from_u32(0));
			if let Some((nx, ny)) = plate.normal {
				let slope = Vec2::new(nx as f32, ny as f32) / 127.0 - 1.0;
				let blue = (((1.0 - slope.length_squared()).sqrt() + 1.0) * 127.0).round() as u8;
				surface = surface.with_property("NormalMap", ContentId::from(self.image([nx, ny, blue]).as_str()));
			}
			model.child(part, surface);
		} else {
			// its back face, NormalId Back, is the plate
			let at = Affine3A::from_mat3_translation(glam::Mat3::from_cols(x, y, normal), centre - normal * 0.05);
			let part = model.part(&PartSpec { name: "Plate".into(), cframe: at, size: Vec3::new(4.0, 4.0, 0.1), color: [plate.color; 3], material: plate.material, cast_shadow: false, ..Default::default() });
			if plate.decal {
				model.child(part, InstanceBuilder::new("Decal").with_property("Texture", ContentId::from(self.black.as_str())).with_property("Face", Enum::from_u32(2)));
			}
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.materials.use_2022 = plate.use_2022;
		// (the renderer's own target is 10 bits of √: the dim ones under a brighter sun)
		let brightness = (0.4 / expected).clamp(1.0, 10.0);
		// the picture holds √(radiance · linear_scale): 0.7 of it at the radiance expected
		let linear_scale = 0.49 / (expected * brightness);
		let (images, stats) = self.close_up(scene, (brightness, 14.5), scale, centre, view, linear_scale);
		assert!(stats.missing.iter().all(|reason| reason.contains("rbxasset")), "missing {:?}", stats.missing);
		let mut sum = 0.0;
		for row in 30..34usize {
			for column in 30..34usize {
				sum += (images[0].rgba[(row * 64 + column) * 4] as f32 / 255.0).powi(2);
			}
		}
		sum / 16.0 / linear_scale / brightness
	}

	/// Holds a plate's radiance to the law, within `tolerance` of it and the target's step in the dark.
	fn check(&self, what: &str, plate: Plate, place: Place, scale: f32, tolerance: f32) {
		let expected = law(plate, place, scale);
		let drawn = self.radiance(plate, place, scale, expected);
		assert!((drawn - expected).abs() < expected * tolerance + 5e-5, "{what} at {place:?}, EnvironmentSpecularScale {scale}: {drawn}, {expected} expected");
	}
}

const PLACES: [Place; 6] = [
	Place { view: 10.0, turn: 0.0, about: 0.0 },
	Place { view: 50.0, turn: 14.0, about: 40.0 },
	Place { view: 90.0, turn: 5.0, about: 150.0 },
	Place { view: 90.0, turn: 30.0, about: 250.0 },
	Place { view: 130.0, turn: 10.0, about: 200.0 },
	Place { view: 20.0, turn: 45.0, about: 100.0 },
];

/// A SurfaceAppearance's plates of four roughnesses, dielectrics and metals, at and round the sun's mirror direction and
/// up to 130 degrees of view.
#[test]
fn the_sun_s_light_is_the_microfacet_model() {
	let kit = Kit::new("law");
	for place in PLACES {
		for roughness in [77u8, 128, 190, 255] {
			kit.check("a black dielectric", maps(0, 0, roughness), place, 0.0, 0.03);
		}
		kit.check("a white dielectric", maps(255, 0, 128), place, 0.0, 0.015);
		kit.check("a white dielectric", maps(255, 0, 190), place, 1.0, 0.015);
		kit.check("a white metal", maps(255, 255, 128), place, 1.0, 0.03);
		kit.check("a white metal, half fading in", maps(255, 255, 190), place, 0.5, 0.02);
	}
}

/// Parts without textures shine by the law of every light's highlight (materials::HIGHLIGHT_LEAST), whatever EnvironmentSpecularScale is;
/// a Decal at its own roughness whatever its part's.
#[test]
fn parts_and_decals_shine_at_their_roughness() {
	let kit = Kit::new("parts");
	for place in PLACES {
		kit.check("black SmoothPlastic", part(272, 0), place, 0.0, 0.02);
		kit.check("white SmoothPlastic", part(272, 255), place, 0.0, 0.01);
		kit.check("white SmoothPlastic at EnvironmentSpecularScale 1", part(272, 255), place, 1.0, 0.03);
		if place.turn < 40.0 {
			kit.check("a black Decal", Plate { decal: true, ..part(272, 255) }, place, 0.0, 0.03);
			// (its part's material and the place's material set give it another roughness and reflectance)
			for use_2022 in [false, true] {
				kit.check("a black Decal over Metal", Plate { decal: true, use_2022, ..part(1088, 255) }, place, 0.0, 0.03);
			}
		}
	}
}

/// The sun's highlight on Glass is wider than Glass's roughness makes it, by the law of every highlight (materials::HIGHLIGHT_LEAST): at its
/// middle, on its shoulder and in its tail a black plate reflects what the law gives, at either EnvironmentSpecularScale, up to the
/// brightest a surface is drawn (its middle is past that).
#[test]
fn the_sun_s_highlight_on_glass_is_wider_than_its_roughness() {
	assert!(include_str!("../../shaders/common.wgsl").contains(&format!("const EXPOSED_CAP: f32 = {EXPOSED_CAP:?};")), "common.wgsl's EXPOSED_CAP differs from the test's");
	let kit = Kit::new("glass");
	for turn in [0.0, 1.5, 3.0, 6.0, 14.0] {
		for scale in [0.0, 1.0] {
			let place = Place { view: 50.0, turn, about: 40.0 };
			let expected = law(part(1568, 0), place, scale).min(EXPOSED_CAP);
			let drawn = kit.radiance(part(1568, 0), place, scale, expected);
			assert!((drawn - expected).abs() < expected * 0.05 + 5e-5, "black Glass at {place:?}, EnvironmentSpecularScale {scale}: {drawn}, {expected} expected");
		}
	}
}

/// A normal map leans a surface by its texel, 127 of 255 being none of it, and a SurfaceAppearance without one leaves it
/// as it is.
#[test]
fn normal_maps_lean_as_documented() {
	let kit = Kit::new("normals");
	let place = |turn: f32, about: f32| Place { view: 40.0, turn, about };
	for about in [0.0, 90.0, 180.0, 270.0] {
		// (33 of 255 is an α of 0.043: half a lobe's width off, where its slope is steepest)
		kit.check("no normal map", maps(0, 0, 33), place(1.5, about), 0.0, 0.05);
		let leaning = Plate { normal: Some((150, 120)), ..maps(0, 0, 150) };
		kit.check("a normal map", leaning, place(18.0, about), 0.0, 0.05);
	}
}

/// What a SmoothPlastic plate reflects of a local light in the sun's direction (`sun()`), per unit of the diffuse light a
/// white plate takes there (materials::HIGHLIGHT_LEAST): the lobe times the Fresnel term, by the
/// angles alone, whatever a SurfaceLight's size adds to the light.
fn lamp_law(place: Place) -> f32 {
	let (view, [_, _, n]) = frame(place);
	let half = (view + sun()).normalize();
	let (nl, nv, nh, vh) = (n.dot(sun()).max(0.0), n.dot(view), n.dot(half), view.dot(half));
	let f = 0.04 + 0.96 * (1.0 - vh).powi(5);
	highlight(0.4, nh, nl, nv) * f
}

impl Kit {
	/// The middle of a SmoothPlastic plate of `color` lit by a `class` light 6 studs out in the sun's direction alone (a
	/// SurfaceLight from a face 3 studs across turned to it; no sun, sky or ambient) at an EnvironmentSpecularScale: the picture's mean of √(radiance ·
	/// `linear_scale`) squared, and whether any of it clipped.
	fn lamp_reading(&self, class: &str, color: u8, place: Place, specular_scale: f32, linear_scale: f32) -> (f32, bool) {
		let (view, [x, y, normal]) = frame(place);
		let centre = Vec3::new(0.0, 600.0, 0.0);
		let mut model = ModelBuilder::new("Plate");
		// its back face, NormalId Back, is the plate
		let at = Affine3A::from_mat3_translation(glam::Mat3::from_cols(x, y, normal), centre - normal * 0.05);
		model.part(&PartSpec { name: "Plate".into(), cframe: at, size: Vec3::new(4.0, 4.0, 0.1), color: [color; 3], material: 272, cast_shadow: false, ..Default::default() });
		// (its Front, where a SurfaceLight shines from unless its Face says otherwise, looks at the plate)
		let aside = sun().any_orthonormal_vector();
		let facing = glam::Mat3::from_cols(aside, sun().cross(aside), sun());
		let size = if class == "SurfaceLight" { Vec3::new(3.0, 3.0, 0.2) } else { Vec3::splat(0.2) };
		let lamp = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_mat3_translation(facing, centre + sun() * 6.0), size, transparency: 1.0, cast_shadow: false, ..Default::default() });
		model.child(lamp, InstanceBuilder::new(class).with_property("Range", 60.0f32).with_property("Brightness", 1.0f32));
		let scene = crate::scene::extract::extract(&model.into_document());
		let (images, _) = self.close_up(scene, (0.0, 0.0), specular_scale, centre, view, linear_scale);
		let mut sum = 0.0;
		for row in 30..34usize {
			for column in 30..34usize {
				let level = images[0].rgba[(row * 64 + column) * 4];
				if level >= 250 {
					return (1.0, true);
				}
				sum += (level as f32 / 255.0).powi(2);
			}
		}
		(sum / 16.0, false)
	}

	/// `lamp_reading`'s radiance at an exposure that puts the picture's middle between 0.05 and 0.96 of white.
	fn lamp_radiance(&self, class: &str, color: u8, place: Place, specular_scale: f32) -> f32 {
		let mut linear_scale = 1.0;
		for _ in 0..16 {
			match self.lamp_reading(class, color, place, specular_scale, linear_scale) {
				(_, true) => linear_scale *= 0.25,
				(mean, false) if mean < 0.05 => linear_scale *= 4.0,
				(mean, false) => return mean / linear_scale,
			}
		}
		panic!("no exposure reads the plate of {color} at {place:?}");
	}
}

/// Local lights of every kind shine by one law (materials::HIGHLIGHT_LEAST): a black SmoothPlastic plate reflects what it gives, per
/// unit of the light a white plate takes, at the highlight's peak, off it, and where the half vector leans so far from the view that
/// Schlick's rise is most of the Fresnel term.
#[test]
fn every_local_light_s_highlight_follows_one_law() {
	let kit = Kit::new("lamp");
	let places = [Place { view: 50.0, turn: 0.0, about: 0.0 }, Place { view: 90.0, turn: 0.0, about: 0.0 }, Place { view: 50.0, turn: 14.0, about: 40.0 }, Place { view: 90.0, turn: 30.0, about: 250.0 }, Place { view: 140.0, turn: 0.0, about: 0.0 }, Place { view: 150.0, turn: 4.0, about: 90.0 }];
	for class in ["PointLight", "SurfaceLight"] {
		for place in places {
			let black = kit.lamp_radiance(class, 0, place, 0.0);
			let white = kit.lamp_radiance(class, 255, place, 0.0);
			let drawn = black / (white - black);
			let expected = lamp_law(place);
			assert!((drawn - expected).abs() < expected * 0.04, "{class} at {place:?}: {drawn}, {expected} expected");
		}
	}
}

/// A local light's diffuse light loses the whole Fresnel term at EnvironmentSpecularScale 1, as the sun's does (`law`): a tenth to a
/// quarter of it where the light comes from across the view. Beside a large SurfaceLight the scene board's floors were up to 4 of
/// 255 too bright while it lost 0.6 of Schlick's rise (lighting-style/night-Future-*).
#[test]
fn a_local_light_s_diffuse_light_loses_the_whole_fresnel_term() {
	let kit = Kit::new("loss");
	let fade = 1.0 - DISTANCE / materials::SPECULAR_FADE[0];
	for class in ["PointLight", "SurfaceLight"] {
		for (place, least) in [(Place { view: 50.0, turn: 0.0, about: 0.0 }, 0.0), (Place { view: 130.0, turn: 10.0, about: 200.0 }, 0.09), (Place { view: 150.0, turn: 4.0, about: 90.0 }, 0.2)] {
			// (what a black plate shows is no diffuse light: its highlight, and at scale 1 the sky's reflection)
			let diffuse = |scale: f32| kit.lamp_radiance(class, 255, place, scale) - kit.lamp_radiance(class, 0, place, scale);
			let lost = 1.0 - diffuse(1.0) / diffuse(0.0);
			let (view, _) = frame(place);
			let expected = fade * (0.04 + 0.96 * (1.0 - view.dot((view + sun()).normalize())).powi(5));
			assert!(expected > least && (lost - expected).abs() < 0.012, "{class} at {place:?}: {lost} lost, {expected} expected");
		}
	}
}

/// mesh.wgsl's constants of the highlight are materials'.
#[test]
fn the_shader_s_highlight_is_the_documented_one() {
	let source = include_str!("../../shaders/mesh.wgsl");
	for (name, value) in [("HIGHLIGHT_LEAST", materials::HIGHLIGHT_LEAST), ("HIGHLIGHT_MASK", materials::HIGHLIGHT_MASK), ("HIGHLIGHT_STRENGTH", materials::HIGHLIGHT_STRENGTH), ("HIGHLIGHT_ROUGH", materials::HIGHLIGHT_ROUGH)] {
		assert!(source.contains(&format!("const {name}: f32 = {value:?};")), "mesh.wgsl's {name} differs from materials::{name}");
	}
}
