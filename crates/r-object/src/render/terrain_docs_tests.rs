//! What Roblox's documentation states about the materials of a Terrain, as pictures: TerrainDetail and MaterialVariant
//! (reference/engine/classes), the guides parts/custom-terrain-materials and parts/materials, and Terrain's water. The pages are those of
//! create.roblox.com/docs, from github.com/Roblox/creator-docs at 998990ac.

use glam::{IVec3, Vec3};
use rbx_dom_weak::types::{Color3, Content, ContentId, Enum, Variant};
use rbx_dom_weak::{InstanceBuilder, WeakDom};

use super::camera::CameraSpec;
use super::documented_tests::Studio;
use super::{Background, ViewRequest};
use crate::scene::extract::extract;
use crate::scene::load::Document;
use crate::scene::terrain::{Cell, SlotEntry, VOXELS, Voxels};
use crate::scene::{Environment, Scene};

const SIDE: usize = 160;
const GRASS: u32 = 1280;
const ROCK: u32 = 896;
const GRASS_SLOT: u8 = 2;
/// The slot of a custom material the tests set.
const SLOT: u8 = 40;

/// A block of `slot`, `cells` cells (4 studs) a side, its lowest corner at the world's middle.
fn block(slot: u8, cells: IVec3) -> Voxels {
	let mut voxels = Voxels::default();
	for x in 0..cells.x {
		for y in 0..cells.y {
			for z in 0..cells.z {
				voxels.set(IVec3::new(x, y, z), Cell { slot, solid: 255, liquid: 0 });
			}
		}
	}
	voxels
}

/// A block of a custom material: `variant` on `base`, white.
fn custom(variant: &str, base: u32, color: [u8; 3]) -> Voxels {
	let mut voxels = block(SLOT, IVec3::splat(6));
	voxels.slots.push(SlotEntry { slot: SLOT, base, color, cleared: false, variant: variant.into() });
	voxels
}

/// A place with the 2022 materials, of `voxels`, whose MaterialService has `properties` and holds `variants`, lit by `light` alone.
fn place(voxels: &Voxels, terrain: &[(&str, Variant)], properties: &[(&str, Variant)], variants: Vec<InstanceBuilder>, light: impl FnOnce(&mut Environment)) -> Scene {
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	let workspace = dom.insert(root, InstanceBuilder::new("Workspace"));
	dom.insert(workspace, terrain.iter().fold(InstanceBuilder::new("Terrain").with_property(VOXELS, Variant::BinaryString(voxels.encode().into())), |terrain, (name, value)| terrain.with_property(*name, value.clone())));
	let service = dom.insert(root, properties.iter().fold(InstanceBuilder::new("MaterialService").with_property("Use2022Materials", true), |service, (name, value)| service.with_property(*name, value.clone())));
	for variant in variants {
		dom.insert(service, variant);
	}
	let mut scene = extract(&Document::new(dom));
	let environment = &mut scene.environment;
	environment.ambient = Vec3::ZERO;
	environment.outdoor_ambient = Vec3::ZERO;
	environment.brightness = 0.0;
	environment.environment_diffuse_scale = 0.0;
	environment.environment_specular_scale = 0.0;
	light(environment);
	scene
}

fn daylight(environment: &mut Environment) {
	environment.ambient = Vec3::splat(0.6);
}

fn shot(studio: &Studio, scene: &Scene, eye: Vec3, target: Vec3, fov: f32) -> Vec<[i32; 3]> {
	let request = ViewRequest { width: SIDE as u32, height: SIDE as u32, camera: CameraSpec::LookAt { eye: eye.into(), target: target.into(), fov }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
	let (images, _) = studio.renderer.render(scene, std::slice::from_ref(&request)).unwrap();
	images[0].rgba.as_chunks::<4>().0.iter().map(|pixel| [pixel[0] as i32, pixel[1] as i32, pixel[2] as i32]).collect()
}

/// The middle of a [`block`] of 6 cells.
const MIDDLE: Vec3 = Vec3::splat(12.0);

/// What the middle of each side of a [`block`] shows: up, four sides, down.
fn faces(studio: &Studio, scene: &Scene) -> [[i32; 3]; 6] {
	[Vec3::Y, Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z, Vec3::NEG_Y].map(|side| shot(studio, scene, MIDDLE + (side + Vec3::splat(0.001)) * 100.0, MIDDLE, 4.0)[SIDE * SIDE / 2 + SIDE / 2])
}

/// The block's top, seen from straight above, `studs` studs across.
fn top(studio: &Studio, scene: &Scene, studs: f32) -> Vec<[i32; 3]> {
	let top = Vec3::new(12.0, 24.0, 12.0);
	shot(studio, scene, top + Vec3::new(0.0, 200.0, 0.02), top, 2.0 * (studs * 0.5 / 200.0).atan().to_degrees())
}

fn average(pixels: &[[i32; 3]]) -> [i32; 3] {
	[0, 1, 2].map(|channel| pixels.iter().map(|pixel| pixel[channel]).sum::<i32>() / pixels.len() as i32)
}

/// Which of red, green and blue a colour is, if it is one.
fn hue([r, g, b]: [i32; 3]) -> &'static str {
	match (r > 60, g > 60, b > 60) {
		(true, false, false) => "red",
		(false, true, false) => "green",
		(false, false, true) => "blue",
		(true, true, true) => "white",
		(false, false, false) => "black",
		_ => "mixed",
	}
}

fn variant(name: &str, base: u32) -> InstanceBuilder {
	InstanceBuilder::new("MaterialVariant").with_name(name).with_property("BaseMaterial", Enum::from_u32(base))
}

fn detail(face: u32) -> InstanceBuilder {
	InstanceBuilder::new("TerrainDetail").with_property("Face", Enum::from_u32(face))
}

struct Colors {
	red: ContentId,
	green: ContentId,
	blue: ContentId,
	white: ContentId,
}

fn colors(studio: &Studio) -> Colors {
	Colors { red: studio.flat("red.dds", [255, 0, 0, 255]), green: studio.flat("green.dds", [0, 255, 0, 255]), blue: studio.flat("blue.dds", [0, 0, 255, 255]), white: studio.flat("white.dds", [255; 4]) }
}

fn content(id: &ContentId) -> Content {
	Content::from_uri(id.as_str())
}

/// TerrainDetail: "Terrain renders with different textures for it's top(+y), bottom(-y), and side(horizontal to y axis) faces.", "At most 3
/// TerrainDetail objects can be added to MaterialVariant, one for each face."; TerrainDetail.Face "The face this TerrainDetail overrides.";
/// TerrainDetail.ColorMap and TerrainDetail.ColorMapContent "Determines the color of the surface."
#[test]
fn terrain_details_color_the_top_the_sides_and_the_bottom() {
	let studio = Studio::without_an_install("terrain-details");
	let colors = colors(&studio);
	for with_content in [false, true] {
		let detail = |face: u32, map: &ContentId| if with_content { detail(face).with_property("ColorMapContent", content(map)) } else { detail(face).with_property("ColorMap", map.clone()) };
		let material = variant("Layers", ROCK).with_property("ColorMap", colors.white.clone()).with_child(detail(0, &colors.red)).with_child(detail(1, &colors.green)).with_child(detail(2, &colors.blue));
		let scene = place(&custom("Layers", ROCK, [255; 3]), &[], &[], vec![material], daylight);
		assert_eq!(faces(&studio, &scene).map(hue), ["red", "green", "green", "green", "green", "blue"], "top, sides, bottom");
	}
}

/// TerrainDetail: "TerrainDetail overrides the terrain appearance of a certain face.": the faces without one keep the variant's. "When more
/// than one TerrainDetail objects with the same face exist under a MaterialVariant, only one of them works."
#[test]
fn a_terrain_detail_overrides_its_face_alone() {
	let studio = Studio::without_an_install("terrain-detail-one");
	let colors = colors(&studio);
	let material = variant("Cap", ROCK).with_property("ColorMap", colors.green.clone()).with_child(detail(0).with_property("ColorMap", colors.red.clone()));
	let scene = place(&custom("Cap", ROCK, [255; 3]), &[], &[], vec![material], daylight);
	assert_eq!(faces(&studio, &scene).map(hue), ["red", "green", "green", "green", "green", "green"]);
	let twice = variant("Cap", ROCK).with_property("ColorMap", colors.white.clone()).with_child(detail(0).with_property("ColorMap", colors.red.clone())).with_child(detail(0).with_property("ColorMap", colors.blue.clone()));
	let shown = hue(faces(&studio, &place(&custom("Cap", ROCK, [255; 3]), &[], &[], vec![twice], daylight))[0]);
	assert!(shown == "red" || shown == "blue", "one of the two: {shown}");
}

/// TerrainDetail: "If a MaterialVariant has no TerrainDetail children, all faces are rendered as MaterialVariant specified."
#[test]
fn a_variant_without_details_is_on_every_face() {
	let studio = Studio::without_an_install("terrain-variant");
	let colors = colors(&studio);
	let scene = place(&custom("Plain", ROCK, [255; 3]), &[], &[], vec![variant("Plain", ROCK).with_property("ColorMap", colors.green.clone())], daylight);
	assert_eq!(faces(&studio, &scene).map(hue), ["green"; 6]);
}

/// Custom terrain materials: "You can choose a Material Variant to apply custom textures, or adjust the Color to tint the material."
#[test]
fn a_custom_materials_color_tints_its_variant() {
	let studio = Studio::without_an_install("terrain-variant-tint");
	let white = colors(&studio).white;
	for (color, want) in [([255, 0, 0], "red"), ([0, 0, 255], "blue"), ([255, 255, 255], "white")] {
		for material in [Some("Tinted"), None] {
			let scene = place(&custom(material.unwrap_or(""), ROCK, color), &[], &[], vec![variant("Tinted", ROCK).with_property("ColorMap", white.clone())], daylight);
			assert_eq!(hue(faces(&studio, &scene)[0]), want, "{color:?} on {material:?}");
		}
	}
}

/// Custom terrain materials: "To create a custom material, call SetMaterialSlot() with a free slot, a base material, the name of a
/// MaterialVariant in MaterialService whose BaseMaterial matches or an empty string": one of another base material is not it.
#[test]
fn a_custom_materials_variant_is_one_of_its_base_material() {
	let studio = Studio::without_an_install("terrain-variant-base");
	let colors = colors(&studio);
	let variants = || vec![variant("Same", GRASS).with_property("ColorMap", colors.red.clone()), variant("Same", ROCK).with_property("ColorMap", colors.green.clone())];
	for (base, want) in [(GRASS, "red"), (ROCK, "green"), (1296, "white")] {
		let scene = place(&custom("Same", base, [255; 3]), &[], &[], variants(), daylight);
		assert_eq!(hue(faces(&studio, &scene)[0]), want, "on base material {base}");
	}
}

/// Custom terrain materials: "If you delete a MaterialVariant that a slot uses, the slot keeps its base material and tint but loses the
/// variant."
#[test]
fn a_slot_whose_variant_is_gone_keeps_its_tint() {
	let studio = Studio::without_an_install("terrain-variant-gone");
	let map = colors(&studio).green;
	let shown = |variants: Vec<InstanceBuilder>, name: &str| faces(&studio, &place(&custom(name, ROCK, [255, 0, 0]), &[], &[], variants, daylight));
	let gone = shown(Vec::new(), "Mossy");
	assert_eq!(gone.map(hue), ["red"; 6]);
	assert_eq!(gone, shown(Vec::new(), ""), "as a slot that has none");
	assert_ne!(gone, shown(vec![variant("Mossy", ROCK).with_property("ColorMap", map)], "Mossy"), "and not as with it");
}

/// Materials: "Material overrides apply one custom material to every instance of a base material in a place, including terrain that uses that
/// base material."
#[test]
fn a_material_override_is_on_the_terrain_too() {
	let studio = Studio::without_an_install("terrain-override");
	let colors = colors(&studio);
	let scene = |slot: u8| place(&block(slot, IVec3::splat(6)), &[], &[("GrassName", "Lawn".into())], vec![variant("Lawn", GRASS).with_property("ColorMap", colors.red.clone())], daylight);
	assert_eq!(faces(&studio, &scene(GRASS_SLOT)).map(hue), ["red"; 6], "Grass");
	assert_ne!(hue(faces(&studio, &scene(8))[0]), "red", "Rock is not overridden");
}

/// The top of a block of a variant with a TerrainDetail there of these properties.
fn topped(properties: &[(&str, Variant)], light: impl FnOnce(&mut Environment)) -> Scene {
	let top = properties.iter().fold(detail(0), |detail, (name, value)| detail.with_property(*name, value.clone()));
	place(&custom("Top", ROCK, [255; 3]), &[], &[], vec![variant("Top", ROCK).with_child(top)], light)
}

/// A picture of `size` by `size` pixels, `left` in its left half and `right` in its right.
fn halves(studio: &Studio, name: &str, left: [u8; 4], right: [u8; 4]) -> ContentId {
	let size = 16;
	let pixels: Vec<[u8; 4]> = (0..size * size).map(|index| if index % size < size / 2 { left } else { right }).collect();
	studio.image(name, size, &pixels)
}

mod mapped_reflections;
mod projection;

/// How many times the middle row turns from dark to light and back.
fn edges(pixels: &[[i32; 3]]) -> usize {
	let row: Vec<bool> = pixels[SIDE * (SIDE / 2)..SIDE * (SIDE / 2 + 1)].iter().map(|pixel| pixel[0] > 60).collect();
	let column: Vec<bool> = (0..SIDE).map(|y| pixels[y * SIDE + SIDE / 2][0] > 60).collect();
	[row, column].iter().map(|line| line.windows(2).filter(|pair| pair[0] != pair[1]).count()).max().unwrap()
}

/// TerrainDetail.StudsPerTile: "Determines the scale of textures. Larger values for this property will lead to the textures appearing
/// larger, and repeating less frequently."
#[test]
fn a_terrain_details_tiles_are_studs_per_tile_across() {
	let studio = Studio::without_an_install("terrain-studs-per-tile");
	let map = halves(&studio, "stripes.dds", [0, 0, 0, 255], [255; 4]);
	for (studs, want) in [(2.0f32, 16), (4.0, 8), (8.0, 4)] {
		let scene = topped(&[("ColorMap", map.clone().into()), ("StudsPerTile", studs.into())], daylight);
		let got = edges(&top(&studio, &scene, 16.0));
		assert!(got.abs_diff(want) <= 1, "{studs} studs a tile: {got} edges over 16 studs, not {want}");
	}
}

/// How much of a picture of a TerrainDetail's top, 4 tiles across, differs from itself one tile on, with this MaterialPattern. The tile
/// is dark with a bright corner. No Roblox install is read: the Organic pattern tiles by r-object's own noise (render::organic_noise).
fn apart_a_tile_on(name: &str, pattern: u32) -> f32 {
	let studio = Studio::without_an_install(name);
	let pixels: Vec<[u8; 4]> = (0..256).map(|index| if index % 16 < 6 && index / 16 < 6 { [255; 4] } else { [0, 0, 0, 255] }).collect();
	let map = studio.image("corner.dds", 16, &pixels);
	let picture = top(&studio, &topped(&[("ColorMap", map.into()), ("StudsPerTile", 4.0f32.into()), ("MaterialPattern", Enum::from_u32(pattern).into())], daylight), 16.0);
	// (a tile is 40 pixels)
	let moved = (0..SIDE * (SIDE - 40)).filter(|index| (picture[*index][0] - picture[index + SIDE * 40][0]).abs() > 60).count();
	moved as f32 / (SIDE * (SIDE - 40)) as f32
}

/// TerrainDetail.MaterialPattern: "Determines texture tiling method.": Regular repeats its tile, Organic does not.
#[test]
fn a_terrain_details_pattern_repeats_or_not() {
	let (regular, organic) = (apart_a_tile_on("terrain-pattern-regular", 0), apart_a_tile_on("terrain-pattern-organic", 1));
	assert!(regular < 0.02, "Regular: a tile on, the same: {regular}");
	assert!(organic > 0.05, "Organic: not: {organic}");
}

/// The top of a block in the dark with a white TerrainDetail there whose emissive mask is black on its left and white on its right; its
/// darkest and lightest pixel.
fn glowing(studio: &Studio, properties: &[(&str, Variant)]) -> [[i32; 3]; 2] {
	let mask = halves(studio, "mask.dds", [0, 0, 0, 255], [255; 4]);
	let mut all: Vec<(&str, Variant)> = vec![("EmissiveMaskContent", content(&mask).into()), ("StudsPerTile", 8.0f32.into())];
	all.extend(properties.iter().cloned());
	let pixels = top(studio, &topped(&all, |_| {}), 16.0);
	let sum = |pixel: &&[i32; 3]| pixel.iter().sum::<i32>();
	[*pixels.iter().min_by_key(sum).unwrap(), *pixels.iter().max_by_key(sum).unwrap()]
}

/// TerrainDetail.EmissiveMaskContent: "An emissive mask is a grayscale image where black pixels correspond to no emissivity, and white
/// pixels correspond to full emissivity."; TerrainDetail.EmissiveStrength: "This value is a multiplier to control how strong the emissive
/// contribution is across the surface."
#[test]
fn a_terrain_detail_glows_where_its_mask_is_white() {
	let studio = Studio::without_an_install("terrain-emissive");
	let white = ("ColorMap", Variant::from(colors(&studio).white));
	let glow = |strength: f32| glowing(&studio, &[white.clone(), ("EmissiveStrength", strength.into())]);
	let levels = [0.0f32, 0.1, 0.3, 1.0].map(|strength| {
		let [dark, light] = glow(strength);
		assert!(dark.iter().all(|&channel| channel < 8), "black in the mask: no glow at {strength}: {dark:?}");
		light[0]
	});
	assert!(levels[0] < 8 && levels.windows(2).all(|pair| pair[1] > pair[0] + 10), "white in the mask glows by the strength: {levels:?}");
}

/// TerrainDetail.EmissiveTint: "Determines the tinting color for emissive contribution.", "This value is an RGB color for tinting emissive
/// contribution."
#[test]
fn a_terrain_details_glow_is_tinted() {
	let studio = Studio::without_an_install("terrain-emissive-tint");
	let white = ("ColorMap", Variant::from(colors(&studio).white));
	for (tint, want) in [(Color3::new(1.0, 0.0, 0.0), "red"), (Color3::new(0.0, 0.0, 1.0), "blue"), (Color3::new(1.0, 1.0, 1.0), "white"), (Color3::new(0.0, 0.0, 0.0), "black")] {
		let [_, light] = glowing(&studio, &[white.clone(), ("EmissiveStrength", 1.0f32.into()), ("EmissiveTint", tint.into())]);
		assert_eq!(hue(light), want, "{tint:?}: {light:?}");
	}
}

/// TerrainDetail.EmissiveStrength: "If the final contribution of emissives goes beyond supported dynamic range, it will get clamped; this
/// could result in emissive contribution appearing all white when using large emissive strength values.", "Since this value is a multiplier,
/// the maximum value to prevent clamping depends on all of the other contributing values, including EmissiveTint, ColorMap and combined
/// lighting contribution."
#[test]
fn a_strong_glow_is_clamped_to_white() {
	let studio = Studio::without_an_install("terrain-emissive-clamp");
	let map = studio.flat("pale.dds", [255, 190, 160, 255]);
	let glow = |strength: f32, tint: f32| glowing(&studio, &[("ColorMap", map.clone().into()), ("EmissiveStrength", strength.into()), ("EmissiveTint", Color3::new(tint, tint, tint).into())])[1];
	let weak = glow(0.3, 1.0);
	assert!(weak[0] > weak[2] + 10 && weak[0] < 250, "a weak glow keeps its colour: {weak:?}");
	let strong = glow(1000.0, 1.0);
	assert!(strong.iter().all(|&channel| channel >= 250), "a strong one is all white: {strong:?}");
	let faint = glow(10.0, 0.1);
	assert!(faint.iter().min() < glow(10.0, 1.0).iter().min(), "a darker tint is clamped later: {faint:?}");
}

/// A sky and a sun over the terrain, its reflections at this EnvironmentSpecularScale.
fn outdoors(specular: f32) -> impl FnOnce(&mut Environment) {
	move |environment| {
		*environment = Environment { environment_specular_scale: specular, environment_diffuse_scale: 1.0, ..Environment::default() };
		environment.ambient = Vec3::ZERO;
		environment.outdoor_ambient = Vec3::ZERO;
	}
}

/// TerrainDetail.MetalnessMap and TerrainDetail.MetalnessMapContent: "A metalness map is a grayscale image where black pixels correspond to
/// non-metals and white pixels correspond to metals.", "Metals only reflect light the same color as the metal, and they reflect much more
/// light than non-metals."
#[test]
fn a_metal_terrain_detail_reflects_in_its_own_color() {
	let studio = Studio::without_an_install("terrain-metalness");
	let colors = colors(&studio);
	let smooth = studio.flat("smooth.dds", [0, 0, 0, 255]);
	let black = studio.flat("black.dds", [0, 0, 0, 255]);
	for name in ["MetalnessMap", "MetalnessMapContent"] {
		// the terrain under a sky, lit by nothing but its reflections
		let shown = |map: &ContentId| {
			let map: Variant = if name == "MetalnessMap" { map.clone().into() } else { content(map).into() };
			let sky = |environment: &mut Environment| {
				outdoors(1.0)(environment);
				(environment.environment_diffuse_scale, environment.brightness) = (0.0, 0.0);
			};
			average(&top(&studio, &topped(&[("ColorMap", colors.red.clone().into()), ("RoughnessMap", smooth.clone().into()), (name, map)], sky), 8.0))
		};
		let (metal, other) = (shown(&colors.white), shown(&black));
		assert!(metal[0] > 40 && metal[1] < 12 && metal[2] < 12, "{name}: a red metal reflects red alone: {metal:?}");
		assert!(metal[0] > 2 * other[0], "{name}: and much more than what is no metal: {metal:?}, {other:?}");
	}
}

/// TerrainDetail.MetalnessMap and TerrainDetail.MetalnessMapContent: "When Lighting.EnvironmentSpecularScale is 0, metalness has no
/// effect."
#[test]
fn metalness_does_nothing_without_environment_reflections() {
	let studio = Studio::without_an_install("terrain-metalness-off");
	let colors = colors(&studio);
	let black = studio.flat("black.dds", [0, 0, 0, 255]);
	for name in ["MetalnessMap", "MetalnessMapContent"] {
		let shown = |map: &ContentId, specular: f32| {
			let map: Variant = if name == "MetalnessMap" { map.clone().into() } else { content(map).into() };
			average(&top(&studio, &topped(&[("ColorMap", colors.red.clone().into()), (name, map)], outdoors(specular)), 8.0))
		};
		let apart = |specular: f32| {
			let (metal, other) = (shown(&colors.white, specular), shown(&black, specular));
			[0, 1, 2].map(|channel: usize| (metal[channel] - other[channel]).abs()).into_iter().max().unwrap()
		};
		assert!(apart(0.0) <= 2, "{name} at 0: {}", apart(0.0));
		assert!(apart(1.0) > 5, "{name} at 1: {}", apart(1.0));
	}
}

/// How bright the sun's reflection on the top is at its brightest over the top's least bright pixel, and the share of the picture at least
/// half as bright as that.
fn highlight(studio: &Studio, name: &str, roughness: u8) -> [f32; 2] {
	let map = studio.flat("roughness.dds", [roughness, roughness, roughness, 255]);
	let black = studio.flat("ground.dds", [10, 10, 10, 255]);
	let map: Variant = if name == "RoughnessMap" { map.into() } else { content(&map).into() };
	let scene = topped(&[("ColorMap", black.into()), (name, map)], |environment| {
		environment.brightness = 3.0;
		(environment.clock_time, environment.geographic_latitude) = (12.0, 0.0);
	});
	let top = Vec3::new(12.0, 24.0, 12.0);
	let pixels = shot(studio, &scene, top + Vec3::new(0.0, 9.0, 0.02), top, 90.0);
	let levels: Vec<i32> = pixels.iter().map(|pixel| pixel[1]).collect();
	let (low, high) = (*levels.iter().min().unwrap(), *levels.iter().max().unwrap());
	let half = levels.iter().filter(|&&level| (level - low) * 2 >= high - low).count();
	[(high - low) as f32, half as f32 / levels.len() as f32]
}

/// TerrainDetail.RoughnessMap and TerrainDetail.RoughnessMapContent: "A roughness map is a grayscale image where black pixels correspond to a
/// maximally smooth surface, and white pixels correspond to a maximally rough surface.", "Reflections on smooth surfaces are sharp and
/// concentrated.", "Reflections on rough surfaces are more blurry and dispersed."
#[test]
fn a_terrain_details_reflections_are_sharp_when_smooth_and_wide_when_rough() {
	let studio = Studio::without_an_install("terrain-roughness");
	for name in ["RoughnessMap", "RoughnessMapContent"] {
		let [[smooth, smooth_share], [middling, middling_share], [rough, _]] = [30, 110, 255].map(|roughness| highlight(&studio, name, roughness));
		assert!(smooth > middling + 10.0 && middling > rough, "{name}: brighter the smoother: {smooth} {middling} {rough}");
		assert!(smooth_share < middling_share * 0.6, "{name}: smaller the smoother: {smooth_share} {middling_share}");
	}
}

/// TerrainDetail.NormalMap and TerrainDetail.NormalMapContent: "This range is stretched slightly from -1 to 1 so that a byte value of 127 maps
/// to exactly 0.", "A uniform (127,127,255) image translates to a completely flat normal map where the normal is everywhere perpendicular to
/// the mesh surface."; "Modifies the lighting of the surface by adding bumps, dents, cracks, and curves without adding more polygons."
#[test]
fn a_flat_normal_map_changes_nothing_and_a_tilted_one_the_light() {
	let studio = Studio::without_an_install("terrain-normal-map");
	let white = colors(&studio).white;
	for name in ["NormalMap", "NormalMapContent"] {
		let shown = |normal: Option<[u8; 3]>| {
			let mut properties: Vec<(&str, Variant)> = vec![("ColorMap", white.clone().into())];
			if let Some([x, y, z]) = normal {
				let map = studio.flat(&format!("normal-{x}-{y}.dds"), [x, y, z, 255]);
				properties.push((name, if name == "NormalMap" { map.into() } else { content(&map).into() }));
			}
			let scene = topped(&properties, |environment| {
				environment.brightness = 1.0;
				(environment.clock_time, environment.geographic_latitude) = (9.0, 0.0);
			});
			average(&top(&studio, &scene, 8.0))[1]
		};
		let (none, flat) = (shown(None), shown(Some([127, 127, 255])));
		assert!(none > 60 && (none - flat).abs() <= 1, "{name}: flat {flat}, none {none}");
		let tilted = [shown(Some([215, 127, 215])), shown(Some([39, 127, 215])), shown(Some([127, 215, 215])), shown(Some([127, 39, 215]))];
		assert!(tilted.iter().max().unwrap() > &(none + 5) && tilted.iter().min().unwrap() < &(none - 5), "{name}: towards the sun and away from it: {tilted:?} round {none}");
	}
}

/// A pool of water 4 studs deep over a floor of `floor`, seen from above.
fn pool(studio: &Studio, floor: [u8; 3], properties: &[(&str, Variant)], light: impl FnOnce(&mut Environment)) -> [i32; 3] {
	let mut voxels = Voxels::default();
	for x in 0..10 {
		for z in 0..10 {
			voxels.set(IVec3::new(x, 0, z), Cell { slot: SLOT, solid: 255, liquid: 0 });
			voxels.set(IVec3::new(x, 1, z), Cell { slot: 0, solid: 0, liquid: 255 });
		}
	}
	voxels.slots.push(SlotEntry { slot: SLOT, base: ROCK, color: floor, cleared: false, variant: String::new() });
	let scene = place(&voxels, properties, &[], Vec::new(), light);
	let middle = Vec3::new(20.0, 8.0, 20.0);
	average(&shot(studio, &scene, middle + Vec3::new(0.0, 100.0, 0.02), middle, 5.0))
}

/// Terrain.WaterColor: "This Color3 value is blended with the water's base appearance to shift its overall hue."
#[test]
fn water_shows_the_hue_of_its_color() {
	let studio = Studio::without_an_install("terrain-water-color");
	let shown = |color: Color3| pool(&studio, [128; 3], &[("WaterColor", color.into()), ("WaterReflectance", 0.0f32.into())], daylight);
	let (red, blue) = (shown(Color3::new(1.0, 0.0, 0.0)), shown(Color3::new(0.0, 0.0, 1.0)));
	assert!(red[0] > red[2] + 20 && blue[2] > blue[0] + 20, "{red:?} {blue:?}");
}

/// Terrain.WaterTransparency: "The transparency of Terrain water, on a scale of 0 (fully opaque) to 1 (fully transparent)."
#[test]
fn water_hides_or_shows_its_floor_by_its_transparency() {
	let studio = Studio::without_an_install("terrain-water-transparency");
	let seen = |transparency: f32| {
		let [light, dark] = [[255; 3], [0; 3]].map(|floor| pool(&studio, floor, &[("WaterTransparency", transparency.into()), ("WaterReflectance", 0.0f32.into())], daylight));
		light[0] - dark[0]
	};
	let floor = [0.0f32, 0.3, 0.7, 1.0].map(seen);
	assert!(floor[0] <= 1, "at 0 nothing of the floor shows: {floor:?}");
	assert!(floor.windows(2).all(|pair| pair[1] > pair[0] + 10), "more the more transparent: {floor:?}");
}

/// Terrain.WaterReflectance: "Controls how opaque Terrain water reflections are."
#[test]
fn water_reflects_by_its_reflectance() {
	let studio = Studio::without_an_install("terrain-water-reflectance");
	let shown = |reflectance: f32| pool(&studio, [60; 3], &[("WaterReflectance", reflectance.into()), ("WaterTransparency", 0.5f32.into())], outdoors(1.0));
	let levels = [0.0f32, 0.5, 1.0].map(shown);
	let apart = |a: [i32; 3], b: [i32; 3]| (0..3).map(|channel| (a[channel] - b[channel]).abs()).max().unwrap();
	assert!(apart(levels[0], levels[2]) > 10, "the sky's reflection covers the water: {levels:?}");
	assert!(apart(levels[0], levels[1]) < apart(levels[0], levels[2]) && apart(levels[1], levels[2]) < apart(levels[0], levels[2]), "half of it at 0.5: {levels:?}");
}
