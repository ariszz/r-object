//! What Roblox's documentation states about materials, one test per member or sentence it quotes: the built-in materials' maps,
//! MaterialService's overrides, MaterialVariant's maps and properties. Every expected value is the documentation's; no picture is
//! compared with an earlier one of r-object's. The pages are those of create.roblox.com/docs, from
//! github.com/Roblox/creator-docs at 998990ac.
//!
//! Roblox's own textures are not here: small flat images stand in for them under the asset ids the documentation lists, so a
//! part that shows a stand-in's colour, lean, gloss or metal draws the asset the documentation names for it.
//!
//! Nor is any file of a Roblox install, and no test reads one: each renderer is given a folder of its own as the install, and
//! looks nowhere else. Where r-object reads a file of an install, that folder holds a gray or striped image made here. The flat
//! images show the same whatever that file holds; a case that would turn on the file itself is a known failure, here and on a
//! machine without an install alike.

use std::cell::OnceCell;
use std::rc::Rc;

use glam::Vec3;
use rbx_dom_weak::types::{Color3, Color3uint8, Content, ContentId, Enum, Ref, Vector3};
use rbx_dom_weak::{InstanceBuilder, WeakDom};

use super::docs_light_tests::Views;
use super::documented_tests::dds;
use super::fixture_state::{FixtureState, cached_file};
use super::camera::CameraSpec;
use super::{Background, Renderer, ViewRequest};
use crate::scene::build::cframe;
use crate::scene::environment::{Environment, Sky};
use crate::scene::extract::extract;
use crate::scene::load::Document;
use crate::scene::playback::{Action, Playback};
use crate::scene::{Scene, props};

mod base_materials;
mod newer_materials;

/// A picture's side in pixels.
const SIDE: usize = 48;
const MIDDLE: (usize, usize) = (SIDE / 2, SIDE / 2);

type Pixel = [i32; 3];

/// A renderer of its own, offline, whose asset cache holds images of the tests' making.
struct Bench {
	renderer: Renderer,
	_state: FixtureState,
}

/// An image 16 texels a side from its texels' colours.
fn image(texel: impl Fn(usize, usize) -> [u8; 4]) -> Vec<[u8; 4]> {
	(0..256).map(|index| texel(index % 16, index / 16)).collect()
}

fn flat(color: [u8; 4]) -> Vec<[u8; 4]> {
	vec![color; 256]
}

impl Bench {
	/// `images` under their asset ids; `files` in the folder that stands in for a Roblox install's content.
	fn new(images: &[(String, Vec<[u8; 4]>)], files: &[(&str, Vec<u8>)]) -> Self {
		let Views { renderer, state } = Views::with_studio(files);
		// Warm the asset cache before drawing. The renderer still uses the folder for textures.
		for (id, pixels) in images {
			let uri = format!("rbxassetid://{id}");
			std::fs::write(cached_file(state.path(), &uri, "bin"), dds(16, pixels)).unwrap();
			renderer.assets.fetch(&uri).expect("a stand-in");
		}
		for (path, _) in files {
			renderer.assets.fetch(&format!("rbxasset://{path}")).expect("a stand-in file");
		}
		Self { renderer, _state: state }
	}

	/// The scene from 10 studs before the face at -Z, nothing missing.
	fn picture(&self, scene: &Scene, background: f32) -> Picture {
		self.view(scene, ViewRequest { background: Background::Color([background; 3]), ..front() })
	}

	fn view(&self, scene: &Scene, request: ViewRequest) -> Picture {
		let (picture, missing) = self.draw(scene, request);
		assert!(missing.is_empty(), "missing: {missing:?}");
		picture
	}

	/// The picture where a built-in material may show, none of whose own maps these images stand in for.
	fn bare(&self, scene: &Scene) -> Picture {
		self.draw(scene, ViewRequest { background: Background::Color([0.0; 3]), ..front() }).0
	}

	/// Its middle.
	fn glance(&self, scene: &Scene) -> Pixel {
		self.bare(scene).middle()
	}

	fn draw(&self, scene: &Scene, request: ViewRequest) -> (Picture, Vec<String>) {
		let (mut images, stats) = self.renderer.render(scene, std::slice::from_ref(&request)).unwrap();
		(Picture { rgba: images.remove(0).rgba }, stats.missing)
	}
}

fn front() -> ViewRequest {
	ViewRequest { width: SIDE as u32, height: SIDE as u32, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 30.0 }, bloom: false, ..Default::default() }
}

struct Picture {
	rgba: Vec<u8>,
}

impl Picture {
	fn at(&self, (x, y): (usize, usize)) -> Pixel {
		std::array::from_fn(|channel| self.rgba[(y * SIDE + x) * 4 + channel] as i32)
	}

	fn middle(&self) -> Pixel {
		self.at(MIDDLE)
	}

	/// The green of the middle row across the plate.
	fn row(&self) -> Vec<i32> {
		(8..40).map(|x| self.at((x, SIDE / 2))[1]).collect()
	}
}

#[track_caller]
fn alike(what: &str, got: Pixel, want: Pixel, within: i32) {
	assert!(got.iter().zip(want).all(|(got, want)| (got - want).abs() <= within), "{what}: {got:?}, expected {want:?}");
}

/// `Enum.Material`'s value of this name.
fn material(name: &str) -> u32 {
	props::database().enums["Material"].items.iter().find(|(item, _)| **item == name).map(|(_, value)| *value).unwrap_or_else(|| panic!("no material {name}"))
}

/// A place with a Workspace and a MaterialService.
struct Place {
	dom: WeakDom,
	workspace: Ref,
	service: Ref,
}

impl Place {
	fn new() -> Self {
		let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
		let root = dom.root_ref();
		let workspace = dom.insert(root, InstanceBuilder::new("Workspace").with_name("Workspace"));
		let service = dom.insert(root, InstanceBuilder::new("MaterialService").with_name("MaterialService"));
		Self { dom, workspace, service }
	}

	/// A white block 4 studs wide and high facing the camera, of `material`, its MaterialVariant `variant`.
	fn plate(mut self, material: &str, variant: &str) -> Self {
		self.block(material, variant, Vec3::ZERO, Vec3::new(4.0, 4.0, 1.0), [255; 3], 0.0);
		self
	}

	fn block(&mut self, name: &str, variant: &str, at: Vec3, size: Vec3, color: [u8; 3], transparency: f32) -> Ref {
		let mut part = InstanceBuilder::new("Part")
			.with_name(name)
			.with_property("CFrame", cframe(glam::Affine3A::from_translation(at)))
			.with_property("Size", Vector3::new(size.x, size.y, size.z))
			.with_property("Color", Color3uint8::new(color[0], color[1], color[2]))
			.with_property("Material", Enum::from_u32(material(name)))
			.with_property("MaterialVariant", variant)
			.with_property("Transparency", transparency)
			.with_property("Anchored", true);
		for face in ["TopSurface", "BottomSurface", "FrontSurface", "BackSurface", "LeftSurface", "RightSurface"] {
			part = part.with_property(face, Enum::from_u32(0));
		}
		self.dom.insert(self.workspace, part)
	}

	/// A MaterialVariant in MaterialService.
	fn variant(self, name: &str, base: &str, set: impl FnOnce(InstanceBuilder) -> InstanceBuilder) -> Self {
		let service = self.service;
		self.variant_in(service, name, base, set)
	}

	fn variant_in(mut self, parent: Ref, name: &str, base: &str, set: impl FnOnce(InstanceBuilder) -> InstanceBuilder) -> Self {
		self.dom.insert(parent, set(InstanceBuilder::new("MaterialVariant").with_name(name).with_property("BaseMaterial", Enum::from_u32(material(base)))));
		self
	}

	/// Sets a property of MaterialService.
	fn serving(mut self, property: &str, value: impl Into<rbx_dom_weak::types::Variant>) -> Self {
		self.dom.get_by_ref_mut(self.service).unwrap().properties.insert(rbx_dom_weak::ustr(property), value.into());
		self
	}

	/// The place's scene in the dark (no ambient, no sun, a black sky, no reflections of it) until `light` sets some.
	fn scene(self, light: impl FnOnce(&mut Environment)) -> Scene {
		lit(&Document::new(self.dom), light)
	}
}

fn lit(document: &Document, light: impl FnOnce(&mut Environment)) -> Scene {
	let mut scene = extract(document);
	let environment = &mut scene.environment;
	(environment.ambient, environment.outdoor_ambient, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0);
	(environment.environment_diffuse_scale, environment.environment_specular_scale) = (0.0, 0.0);
	(environment.clock_time, environment.global_shadows) = (12.0, false);
	environment.sky = Some(sky("7000000"));
	light(environment);
	scene
}

/// A Sky of one image on every side.
fn sky(id: &str) -> Sky {
	Sky { skybox: std::array::from_fn(|_| format!("rbxassetid://{id}")), celestial_bodies_shown: false, star_count: 0, ..Default::default() }
}

/// The same light on every surface.
fn flat_light(environment: &mut Environment) {
	environment.ambient = Vec3::splat(0.6);
}

/// The sun alone, 30 degrees up before the plate.
fn high_sun(environment: &mut Environment) {
	(environment.brightness, environment.geographic_latitude) = (1.0, -36.5);
}

/// The sun alone, behind the camera: the plate's middle mirrors it straight back.
fn facing_sun(environment: &mut Environment) {
	(environment.brightness, environment.geographic_latitude) = (1.0, -66.5);
}

/// A white sky and nothing else: what shows is its reflection.
fn white_sky(environment: &mut Environment) {
	environment.sky = Some(sky("7000001"));
	environment.environment_specular_scale = 1.0;
}

/// A material's maps as the Materials guide lists them, in its order: ColorMap, Normal, Metalness, Roughness.
type Listed = (&'static str, [&'static str; 4]);

/// A stand-in colour of a material's own: no two materials of a table alike, and each with a dark channel, so none passes for a
/// part drawn without its map.
fn stand_in_color(index: usize) -> [u8; 4] {
	const LEVELS: [u8; 4] = [60, 120, 180, 235];
	let colors = (0..64).map(|n| [LEVELS[n % 4], LEVELS[n / 4 % 4], LEVELS[n / 16], 255]);
	colors.filter(|color| color[..3].iter().any(|&channel| channel <= LEVELS[1])).nth(index).expect("a colour each")
}

/// What varies from the plain stand-ins (a grey ColorMap, a flat Normal, no Metalness, full Roughness).
#[derive(Clone, Copy, PartialEq)]
enum Varied {
	Nothing,
	Color,
	Normal,
	Metalness,
	Roughness,
}

/// A bench whose stand-ins for the documented maps differ from the plain ones in `varied`.
fn listed(varied: Varied) -> Rc<Bench> {
	// Reuse a bench on this test thread and drop its files when the thread exits.
	thread_local! {
		static BENCHES: [OnceCell<Rc<Bench>>; 5] = const { [const { OnceCell::new() }; 5] };
	}
	BENCHES.with(|benches| {
		benches[varied as usize].get_or_init(|| {
			let mut images = vec![("7000000".to_string(), flat([0, 0, 0, 255])), ("7000001".to_string(), flat([255; 4]))];
			// (a table at a time: maps that both list are the same image)
			for (index, (_, maps)) in MAPS_2022.iter().enumerate().chain(MAPS_PRE_2022.iter().enumerate()) {
				let stand_ins = [
					if varied == Varied::Color { stand_in_color(index) } else { [150, 150, 150, 255] },
					// 30 degrees up the picture, the high sun straight on it
					if varied == Varied::Normal { [127, 191, 237, 255] } else { [127, 127, 254, 255] },
					if varied == Varied::Metalness { [255; 4] } else { [0, 0, 0, 255] },
					if varied == Varied::Roughness { [40, 40, 40, 255] } else { [255; 4] },
				];
				// Foil lists one image as its ColorMap and its Metalness before 2022: the ColorMap's stands
				for (id, color) in maps.iter().zip(stand_ins).filter(|(id, _)| !id.is_empty()) {
					if !images.iter().any(|(known, _)| known == id) {
						images.push((id.to_string(), flat(color)));
					}
				}
			}
			Rc::new(Bench::new(&images, &[]))
		}).clone()
	})
}

/// A white plate of `name` in a place with or without the 2022 materials.
fn built_in(name: &str, use_2022: bool, light: impl FnOnce(&mut Environment)) -> Scene {
	Place::new().serving("Use2022MaterialsXml", use_2022).plate(name, "").scene(light)
}

/// A part of material `name` shows the maps the Materials guide lists for it: in flat light its ColorMap stand-in's colour,
/// as a plain part of that Color does; under a high sun the Normal map's lean; its Roughness map's gloss facing the sun; its
/// Metalness map's metal under a white sky.
#[track_caller]
fn shows_its_documented_maps(name: &str, use_2022: bool) {
	shows_maps_of(if use_2022 { &MAPS_2022 } else { &MAPS_PRE_2022 }, name, use_2022);
}

/// In a place without the 2022 materials, a part of a material that was terrain's alone before them (the guide lists it under
/// "Pre-2022 Terrain" and not under "Pre-2022 Base") shows its 2022 maps, the only ones it has on parts. Roblox staff,
/// https://devforum.roblox.com/t/1786221: "Whether you use the 2022 or pre-2022 materials, you will receive new “parity” materials
/// ensuring that materials that were formerly terrain-only are now available on parts. Note there are only 2022 versions of these".
#[track_caller]
fn shows_its_only_maps(name: &str) {
	assert!(MAPS_PRE_2022.iter().all(|(listed, _)| *listed != name), "{name} has maps of its own before 2022");
	shows_maps_of(&MAPS_2022, name, false);
}

#[track_caller]
fn shows_maps_of(table: &[Listed], name: &str, use_2022: bool) {
	let (_, maps) = table.iter().find(|(listed, _)| *listed == name).expect("a row of the table");
	// (Foil and Ice share a ColorMap before 2022)
	let index = table.iter().position(|(_, other)| other[0] == maps[0]).unwrap();
	let middle = |varied: Varied, light: fn(&mut Environment)| listed(varied).picture(&built_in(name, use_2022, light), 0.0).middle();
	let compared = |varied: Varied, light: fn(&mut Environment)| (middle(Varied::Nothing, light)[1], middle(varied, light)[1]);

	let [red, green, blue, _] = stand_in_color(index);
	let mut plain = Place::new();
	plain.block("SmoothPlastic", "", Vec3::ZERO, Vec3::new(4.0, 4.0, 1.0), [red, green, blue], 0.0);
	let color = listed(Varied::Color).picture(&plain.scene(flat_light), 0.0).middle();
	let untextured = painted([255; 3]);
	assert!(color.iter().zip(untextured).any(|(color, white)| white - color > 40), "its stand-in {color:?} looks as no map does: {untextured:?}");
	alike(&format!("{name}'s ColorMap {}", maps[0]), middle(Varied::Color, flat_light), color, 10);

	let (upright, leaning) = compared(Varied::Normal, high_sun);
	assert!(leaning > upright + 5, "{name}'s Normal {}: {leaning} leaning to the sun, {upright} flat", maps[1]);
	if !maps[2].is_empty() && maps[2] != maps[0] {
		let (dull, metal) = compared(Varied::Metalness, white_sky);
		assert!(metal > dull + 20, "{name}'s Metalness {}: {metal} as metal, {dull} as none", maps[2]);
	}
	let (rough, smooth) = compared(Varied::Roughness, facing_sun);
	assert!(smooth > rough + 20, "{name}'s Roughness {}: {smooth} smooth, {rough} rough", maps[3]);

	// Those stand-ins lean, shine and gloss alike for every material. Where no image exists but the ones listed for this one, it
	// still draws with nothing missing: each map that showed above is its own.
	let sky = [("7000000".to_string(), flat([0, 0, 0, 255]))];
	let own = maps.iter().zip([150, 127, 0, 255]).filter(|(id, _)| !id.is_empty()).map(|(id, gray)| (id.to_string(), flat([gray, gray, 255, 255])));
	Bench::new(&sky.into_iter().chain(own).collect::<Vec<_>>(), &[]).picture(&built_in(name, use_2022, flat_light), 0.0);
}

/// The stand-ins the MaterialVariant tests name.
fn bench() -> Rc<Bench> {
	thread_local! {
		static BENCH: Rc<Bench> = {
			let grey = |value: u8| flat([value, value, value, 255]);
			let images = [
				("7000000", flat([0, 0, 0, 255])),
				("7000001", flat([255; 4])),
				(RED, flat([200, 60, 60, 255])),
				(BLUE, flat([60, 60, 200, 255])),
				(GREY, grey(128)),
				// the red image, all of it clear
				(CLEAR, flat([200, 60, 60, 0])),
				// clear above, opaque below
				(HALF, image(|_, y| [200, 60, 60, if y < 8 { 0 } else { 255 }])),
				// from clear at its left to opaque at its right
				(FADE, image(|x, _| [255, 255, 255, (x * 17) as u8])),
				// a white stripe up each tile's left half
				(STRIPES, image(|x, _| if x < 8 { [255; 4] } else { [0, 0, 0, 255] })),
				// a blotch off the tile's middle
				(BLOTCH, image(|x, y| if (x as i32 - 5).pow(2) + (y as i32 - 10).pow(2) < 14 { [255; 4] } else { [0, 0, 0, 255] })),
				(UP, flat([127, 191, 237, 255])),
				(DOWN, flat([127, 63, 237, 255])),
				(LEFT, flat([63, 127, 237, 255])),
				(RIGHT, flat([191, 127, 237, 255])),
				(FLAT, flat([127, 127, 255, 255])),
				(A_BYTE_UP, flat([128, 128, 255, 255])),
				(BLACK, grey(0)),
				(WHITE, grey(255)),
				// black in each tile's left half, white in its right
				(BLACK_WHITE, image(|x, _| if x < 8 { [0, 0, 0, 255] } else { [255; 4] })),
			];
			Rc::new(Bench::new(&images.map(|(id, pixels)| (id.to_string(), pixels)), &[]))
		};
	}
	BENCH.with(Rc::clone)
}

const RED: &str = "7000010";
const BLUE: &str = "7000011";
const GREY: &str = "7000012";
const CLEAR: &str = "7000013";
const HALF: &str = "7000014";
const FADE: &str = "7000015";
const STRIPES: &str = "7000016";
const BLOTCH: &str = "7000017";
const UP: &str = "7000018";
const DOWN: &str = "7000019";
const LEFT: &str = "7000020";
const RIGHT: &str = "7000021";
const FLAT: &str = "7000022";
const BLACK: &str = "7000023";
const WHITE: &str = "7000025";
const BLACK_WHITE: &str = "7000026";
const A_BYTE_UP: &str = "7000027";

/// Sets a map property by either of its names: the ContentId one or the Content one ("...Content").
fn map(builder: InstanceBuilder, property: &str, id: &str) -> InstanceBuilder {
	let uri = format!("rbxassetid://{id}");
	if property.ends_with("Content") { builder.with_property(property, Content::from_uri(uri)) } else { builder.with_property(property, ContentId::from(uri)) }
}

/// The plate drawn with a variant of `maps`, a tile covering it, under `light`.
fn worn(maps: &[(&str, &str)], light: impl FnOnce(&mut Environment)) -> Picture {
	dressed(|builder| maps.iter().fold(builder, |builder, (property, id)| map(builder, property, id)), light)
}

/// The plate drawn with the variant `set` makes, 4 studs a tile: one tile covers it.
fn dressed(set: impl FnOnce(InstanceBuilder) -> InstanceBuilder, light: impl FnOnce(&mut Environment)) -> Picture {
	let scene = Place::new().variant("Worn", "Plastic", |builder| set(builder.with_property("StudsPerTile", 4.0f32))).plate("Plastic", "Worn").scene(light);
	bench().picture(&scene, 0.0)
}

/// A plain part of `color` in flat light.
fn painted(color: [u8; 3]) -> Pixel {
	let mut place = Place::new();
	place.block("SmoothPlastic", "", Vec3::ZERO, Vec3::new(4.0, 4.0, 1.0), color, 0.0);
	bench().picture(&place.scene(flat_light), 0.0).middle()
}

const RED_PAINT: [u8; 3] = [200, 60, 60];
const BLUE_PAINT: [u8; 3] = [60, 60, 200];

/// MaterialService's property of `name` gives the built-in material to the variant it names, if that variant's BaseMaterial is
/// the material; another material's parts, and a variant of that name on another material, take none of it.
#[track_caller]
fn its_name_overrides_the_built_in(name: &str) {
	// (the neighbour of another material, built in without any map)
	let other = if name == "SmoothPlastic" { "Plastic" } else { "SmoothPlastic" };
	let place = |base: &str| Place::new().variant("Worn", base, |builder| map(builder, "ColorMap", RED)).serving(&format!("{name}Name"), "Worn");
	let shown = |scene: &Scene| bench().glance(scene);
	let red = painted(RED_PAINT);
	alike(&format!("a {name} part"), shown(&place(name).plate(name, "").scene(flat_light)), red, 10);
	alike(&format!("a {other} part"), shown(&place(name).plate(other, "").scene(flat_light)), painted([255; 3]), 2);
	let unmatched = shown(&place(other).plate(name, "").scene(flat_light));
	assert!(unmatched[1] > red[1] + 40, "{name}Name names a variant of {other}: {unmatched:?}");
}

/// A variant whose BaseMaterial is `name` replaces that material on the parts that name it, and no other material.
#[track_caller]
fn a_variant_belongs_to(name: &str) {
	let other = if name == "SmoothPlastic" { "Plastic" } else { "SmoothPlastic" };
	let place = || Place::new().variant("Worn", name, |builder| map(builder, "ColorMap", BLUE));
	alike(&format!("a {name} part"), bench().picture(&place().plate(name, "Worn").scene(flat_light), 0.0).middle(), painted(BLUE_PAINT), 10);
	alike(&format!("a {other} part of that variant"), bench().glance(&place().plate(other, "Worn").scene(flat_light)), painted([255; 3]), 2);
}

/// The Materials guide's "Current Base" table (<https://create.roblox.com/docs/parts/materials#base-materials>): the asset ids of each material's
/// ColorMap, Normal, Metalness and Roughness ("" where it lists none).
const MAPS_2022: [Listed; 39] = [
	("Asphalt", ["9930003046", "9429449876", "", "9429450346"]),
	("Basalt", ["9920482056", "9438412214", "", "9438412457"]),
	("Brick", ["9920482813", "9438453152", "", "9438453413"]),
	("Cardboard", ["14108651729", "14108654002", "", "14108654299"]),
	("Carpet", ["14108662587", "14108663154", "", "14108663726"]),
	("CeramicTiles", ["17429425079", "17429425915", "17429426100", "17429426861"]),
	("ClayRoofTiles", ["18147681935", "18147683410", "", "18147684855"]),
	("Cobblestone", ["9919718991", "9438457162", "", "9438457470"]),
	("Concrete", ["9920484153", "9466554006", "", "9466554186"]),
	("CorrodedMetal", ["9920589327", "9439548484", "9439548749", "9439556441"]),
	("CrackedLava", ["9920484943", "9438508790", "", "9438509046"]),
	("DiamondPlate", ["10237720195", "9438583222", "9438583347", "9438583558"]),
	("Fabric", ["9920517696", "9873280412", "", "9873282563"]),
	("Foil", ["9466552117", "9424786192", "9424786272", "9424786620"]),
	("Glacier", ["9920518732", "9438812958", "", "9438851286"]),
	("Glass", ["9438868521", "7547304785", "", "7547304892"]),
	("Granite", ["9920550238", "9438882935", "", "9438883109"]),
	("Grass", ["9920551868", "9438955773", "", "9438955997"]),
	("Ground", ["9920554482", "9439043558", "", "9439043765"]),
	("Ice", ["9920555943", "9467301039", "", "9467301203"]),
	("LeafyGrass", ["9920557906", "9439080781", "", "9439080950"]),
	("Leather", ["14108670073", "14108670486", "", "14108670748"]),
	("Limestone", ["9920561437", "9439415191", "", "9439415495"]),
	("Marble", ["9439430596", "9439431240", "", "9439431383"]),
	("Metal", ["9920574687", "9873295432", "9873318201", "9873318890"]),
	("Mud", ["9920578473", "9439509827", "", "9439510012"]),
	("Pavement", ["9920579943", "9439519281", "", "9439519532"]),
	("Pebble", ["9920581082", "9439528644", "", "9439537267"]),
	("Plaster", ["14108671255", "14108671870", "", "14108672378"]),
	("Rock", ["9920587470", "9439538417", "", "9439545859"]),
	("RoofShingles", ["119722544879522", "77534750680073", "", "129397260312247"]),
	("Rubber", ["14108673018", "14108674698", "14108674894", "14108675142"]),
	("Salt", ["9920590225", "9439565809", "", "9439566688"]),
	("Sand", ["9920591683", "9439577084", "", "9439577327"]),
	("Sandstone", ["9920596120", "9439596530", "", "9439596711"]),
	("Slate", ["9920599782", "9439612514", "", "9439612733"]),
	("Snow", ["9920620284", "9439632006", "", "9439632145"]),
	("Wood", ["9920625290", "9439641376", "", "9439648605"]),
	("WoodPlanks", ["9920626778", "9439650689", "", "9439658127"]),
];

/// The Materials guide's "Pre-2022 Base" table (<https://create.roblox.com/docs/parts/materials#base-materials>): the asset ids of each material's
/// ColorMap, Normal, Metalness and Roughness ("" where it lists none).
const MAPS_PRE_2022: [Listed; 18] = [
	("Brick", ["7546648254", "7546649654", "", "7546650017"]),
	("Cobblestone", ["7546651802", "7546652689", "", "7546652892"]),
	("Concrete", ["7546653328", "7546653707", "", "7546653868"]),
	("CorrodedMetal", ["7547183598", "7547181182", "7547184321", "7547184588"]),
	("DiamondPlate", ["7546654401", "7546654536", "7547162002", "7547162137"]),
	("Fabric", ["7547100606", "7547100915", "", "7547101072"]),
	("Foil", ["7546644642", "7546644903", "7546644642", "7546644963"]),
	("Glass", ["7547304577", "7547304785", "", "7547304892"]),
	("Granite", ["7547164400", "7546654648", "", "7547164660"]),
	("Grass", ["7547167347", "7547168653", "", "7547169207"]),
	("Ice", ["7546644642", "7547171198", "", "7547171276"]),
	("Marble", ["7547174345", "7547176060", "", "7547177213"]),
	("Metal", ["7547178395", "7547287997", "7547288112", "7547179082"]),
	("Pebble", ["7547291174", "7546645052", "", "7547291306"]),
	("Sand", ["7547294684", "7547294810", "", "7547295087"]),
	("Slate", ["7547297050", "7547297808", "", "7547298051"]),
	("Wood", ["7547190453", "7547190548", "7547190619", "7547303147"]),
	("WoodPlanks", ["7547301709", "7547188159", "7547188891", "7547332869"]),
];

/// BasePart.Material: "The `Material` property allows you to set a part's texture"; "the SmoothPlastic material has no texture at all.
/// Some material textures like DiamondPlate and Granite have very visible textures." A striped image in Granite's place shows on the
/// Granite part and not on the SmoothPlastic one.
#[test]
fn a_parts_material_sets_its_texture() {
	let granite = MAPS_2022.iter().find(|(name, _)| *name == "Granite").unwrap().1;
	let images = [("7000000", flat([0, 0, 0, 255])), (granite[0], image(|x, _| if x < 8 { [255; 4] } else { [60, 60, 60, 255] })), (granite[1], flat([127, 127, 255, 255])), (granite[3], flat([255; 4]))];
	let bench = Bench::new(&images.map(|(id, pixels)| (id.to_string(), pixels)), &[]);
	let spread = |name: &str| {
		let mut place = Place::new().serving("Use2022MaterialsXml", true);
		place.block(name, "", Vec3::ZERO, Vec3::new(40.0, 40.0, 1.0), [255; 3], 0.0);
		let row = bench.view(&place.scene(flat_light), ViewRequest { camera: CameraSpec::LookAt { eye: [0.0, 0.0, -30.0], target: [0.0; 3], fov: 40.0 }, ..front() }).row();
		row.iter().max().unwrap() - row.iter().min().unwrap()
	};
	assert!(spread("Granite") > 60, "Granite: {}", spread("Granite"));
	assert_eq!(spread("SmoothPlastic"), 0);
}

/// BasePart.Material: "The Glass material changes rendering behavior on moderate graphics settings by applying a bit of reflectiveness
/// (similar to Reflectance) and perspective distortion. The effect is especially pronounced on sphere-shaped parts." A ball before
/// a striped wall: Glass moves the stripes seen through it and takes on a white sky, SmoothPlastic as clear does neither.
#[test]
fn glass_distorts_what_is_behind_it_and_reflects_a_bit() {
	let picture = |material: Option<&str>, light: fn(&mut Environment)| {
		let mut place = Place::new().variant("Stripes", "Plastic", |builder| map(builder, "ColorMap", STRIPES).with_property("StudsPerTile", 2.0f32));
		place.block("Plastic", "Stripes", Vec3::new(0.0, 0.0, 6.0), Vec3::new(40.0, 40.0, 1.0), [255; 3], 0.0);
		if let Some(material) = material {
			let ball = place.block(material, "", Vec3::ZERO, Vec3::splat(4.0), [255; 3], 0.9);
			place.dom.get_by_ref_mut(ball).unwrap().properties.insert(rbx_dom_weak::ustr("Shape"), Enum::from_u32(0).into());
		}
		bench().bare(&place.scene(light))
	};
	// where the wall's stripes change from dark to light and back along the middle row
	let edges = |picture: &Picture| {
		let row = picture.row();
		let half = (row.iter().max().unwrap() + row.iter().min().unwrap()) / 2;
		row.windows(2).enumerate().filter(|(_, pair)| (pair[0] > half) != (pair[1] > half)).map(|(x, _)| x as i32).collect::<Vec<i32>>()
	};
	let bare = edges(&picture(None, flat_light));
	let (clear, glass) = (edges(&picture(Some("SmoothPlastic"), flat_light)), edges(&picture(Some("Glass"), flat_light)));
	assert!(bare.len() >= 2 && clear == bare, "through SmoothPlastic {clear:?}, bare {bare:?}");
	assert!(glass != bare, "through Glass {glass:?}, bare {bare:?}");
	// (the ball's rim, 14 pixels off its middle)
	let rim = |material: &str| picture(Some(material), white_sky).at((MIDDLE.0, MIDDLE.1 - 14))[1];
	assert!(rim("Glass") > 12, "Glass reflects {} of the sky", rim("Glass"));
}

/// BasePart.Material: "Semi‑transparent parts behind Glass parts are not visible."
#[test]
fn glass_hides_see_through_parts_behind_it() {
	let shown = |pane: &str, behind: Option<f32>| {
		let mut place = Place::new();
		place.block(pane, "", Vec3::ZERO, Vec3::new(4.0, 4.0, 0.2), [255; 3], 0.5);
		if let Some(transparency) = behind {
			place.block("SmoothPlastic", "", Vec3::new(0.0, 0.0, 3.0), Vec3::new(3.0, 3.0, 0.2), [255, 0, 0], transparency);
		}
		bench().glance(&place.scene(flat_light))
	};
	alike("a see-through part behind Glass", shown("Glass", Some(0.5)), shown("Glass", None), 1);
	let (behind, none) = (shown("SmoothPlastic", Some(0.5)), shown("SmoothPlastic", None));
	assert!(behind[0] > none[0] + 15, "behind SmoothPlastic it shows: {behind:?}, {none:?} without it");
	let solid = shown("Glass", Some(0.0));
	assert!(solid[0] > shown("Glass", None)[0] + 15, "an opaque part shows through Glass: {solid:?}");
}

fn played(document: &mut Document, actions: &[Action], time: f32) -> Scene {
	let playback = Playback { time, actions: actions.to_vec(), ..Default::default() };
	let resolved = playback.resolve(document).expect("a playback");
	let undo = resolved.apply_state(document).expect("its state");
	let scene = lit(document, flat_light);
	undo.restore(document);
	scene
}

/// BasePart.MaterialVariant: "The system searches the MaterialVariant instance with the specified `MaterialVariant` name and Material
/// type. If it successfully finds a matching MaterialVariant instance, it uses that instance to replace the default material. The
/// default material can be the built-in material or an override MaterialVariant specified in MaterialService."
#[test]
fn a_parts_material_variant_replaces_its_default_material() {
	let shown = |names: &str, overridden: bool| {
		let mut place = Place::new().variant("Red", "Plastic", |builder| map(builder, "ColorMap", RED)).variant("Blue", "Plastic", |builder| map(builder, "ColorMap", BLUE)).variant("Wooden", "Wood", |builder| map(builder, "ColorMap", BLUE));
		if overridden {
			place = place.serving("PlasticName", "Blue");
		}
		bench().glance(&place.plate("Plastic", names).scene(flat_light))
	};
	alike("the variant the part names", shown("Red", false), painted(RED_PAINT), 10);
	alike("over the override", shown("Red", true), painted(RED_PAINT), 10);
	alike("no such name: the built-in material", shown("Green", false), painted([255; 3]), 2);
	alike("no such name: the override", shown("Green", true), painted(BLUE_PAINT), 10);
	alike("a name of another material's variant", shown("Wooden", false), painted([255; 3]), 2);

	// Change and then clear the name on a saved part. The empty name reveals the base override.
	let mut place = Place::new()
		.variant("Saved", "Plastic", |builder| map(builder, "ColorMap", RED))
		.variant("Other", "Plastic", |builder| map(builder, "ColorMap", GREY))
		.variant("Default", "Plastic", |builder| map(builder, "ColorMap", BLUE))
		.serving("PlasticName", "Default");
	let part = place.block("Plastic", "", Vec3::ZERO, Vec3::new(4.0, 4.0, 1.0), [255; 3], 0.0);
	let properties = &mut place.dom.get_by_ref_mut(part).unwrap().properties;
	properties.remove(&rbx_dom_weak::ustr("MaterialVariant"));
	properties.insert(rbx_dom_weak::ustr("MaterialVariantSerialized"), "Saved".into());
	let mut document = Document::new(place.dom);
	let set = |at, value| Action { at, target: "Workspace.Plastic".into(), set: [("MaterialVariant".to_owned(), value)].into(), ..Default::default() };
	let actions = vec![set(1.0, serde_json::json!("Other")), set(2.0, serde_json::json!("")), set(3.0, serde_json::json!({"initial": true}))];
	for (time, color) in [(0.0, RED_PAINT), (1.0, [128; 3]), (2.0, BLUE_PAINT), (3.0, RED_PAINT)] {
		let scene = played(&mut document, &actions, time);
		alike(&format!("MaterialVariant at {time} s"), bench().glance(&scene), painted(color), 10);
	}
}

/// A Plastic part shown through a MaterialVariant, its own or its base material's override, draws none of its surface types: Studio
/// draws such blocks with TopSurface Studs smooth (3d-surface/audit-material-variants/2026-12-19-182044-061865). The built-in Plastic
/// keeps its studs, and so does a part naming a variant there is none of.
#[test]
fn a_plastic_part_shown_through_a_variant_draws_no_studs() {
	const STUDS: u32 = 3;
	let shown = |variant: &str, overridden: bool, surface: u32| {
		let mut place = Place::new().variant("Red", "Plastic", |builder| map(builder, "ColorMap", RED));
		if overridden {
			place = place.serving("PlasticName", "Red");
		}
		let part = place.block("Plastic", variant, Vec3::ZERO, Vec3::new(4.0, 4.0, 1.0), [255; 3], 0.0);
		for face in ["FrontSurface", "BackSurface"] {
			place.dom.get_by_ref_mut(part).unwrap().properties.insert(rbx_dom_weak::ustr(face), Enum::from_u32(surface).into());
		}
		bench().bare(&place.scene(high_sun)).rgba
	};
	for (what, variant, overridden) in [("the built-in material", "", false), ("no such variant", "Green", false)] {
		assert_ne!(shown(variant, overridden, STUDS), shown(variant, overridden, 0), "{what}: no studs drawn");
	}
	for (what, variant, overridden) in [("its own variant", "Red", false), ("the override", "", true), ("no such variant, the override", "Green", true)] {
		assert!(shown(variant, overridden, STUDS) == shown(variant, overridden, 0), "{what}: studs drawn");
	}
}

/// MaterialService.Use2022Materials: "When it's false, built-in materials use the material pack before 2022. When it's true, built-in
/// materials use the material pack released in 2022." A Brick part shows the ColorMap of the pack the place picks.
#[test]
fn use_2022_materials_switches_the_material_pack() {
	let place_of = |table: &[Listed]| table.iter().position(|(name, _)| *name == "Brick").unwrap();
	assert_ne!(stand_in_color(place_of(&MAPS_2022)), stand_in_color(place_of(&MAPS_PRE_2022)), "the two packs' stand-ins look the same");
	for (use_2022, table) in [(true, &MAPS_2022[..]), (false, &MAPS_PRE_2022[..])] {
		let index = place_of(table);
		let [red, green, blue, _] = stand_in_color(index);
		let mut plain = Place::new();
		plain.block("SmoothPlastic", "", Vec3::ZERO, Vec3::new(4.0, 4.0, 1.0), [red, green, blue], 0.0);
		let bench = listed(Varied::Color);
		let brick = bench.picture(&built_in("Brick", use_2022, flat_light), 0.0).middle();
		let expected = bench.picture(&plain.scene(flat_light), 0.0).middle();
		alike(&format!("Use2022Materials {use_2022}"), brick, expected, 10);

		let mut document = Document::new(Place::new().serving("Use2022MaterialsXml", !use_2022).plate("Brick", "").dom);
		let switch = Action { at: 1.0, target: "MaterialService".into(), set: [("Use2022Materials".to_owned(), serde_json::json!(use_2022))].into(), ..Default::default() };
		let changed = played(&mut document, &[switch], 1.5);
		alike(&format!("switched to Use2022Materials {use_2022}"), bench.picture(&changed, 0.0).middle(), expected, 10);
	}
}

/// MaterialService:SetBaseMaterialOverride(): "Set a MaterialVariant name that overrides a built-in material." Set at 1 s of a recording,
/// the built-in Brick shows until then and the variant from then on.
#[test]
fn a_base_material_override_set_during_play_shows_from_then_on() {
	let mut document = Document::new(Place::new().variant("Worn", "Brick", |builder| map(builder, "ColorMap", RED)).plate("Brick", "").dom);
	let mut shown = |time: f32| {
		let actions = vec![Action { at: 1.0, target: "MaterialService".into(), set: [("BrickName".to_string(), serde_json::json!("Worn"))].into(), ..Default::default() }];
		bench().glance(&played(&mut document, &actions, time))
	};
	let (before, after) = (shown(0.5), shown(1.5));
	let red = painted(RED_PAINT);
	assert!(before[1] > red[1] + 40, "before: {before:?}");
	alike("after", after, red, 10);
}

/// Of two MaterialVariants of one name and base material in a place, a part draws the one made last, which is the later one in the
/// file (Studio 0.752, a server and its client: r-engine's tools/parity/probes/loopback/material_variant_twins_place.luau), in a
/// Folder or beside it; a variant of that name for another material changes nothing.
#[test]
fn of_two_variants_of_one_name_the_later_one_draws() {
	let shown = |first: &str, second: &str, in_folder: bool| {
		let mut place = Place::new().variant("Twin", "Plastic", |builder| map(builder, "ColorMap", first)).variant("Twin", "Wood", |builder| map(builder, "ColorMap", first));
		let parent = if in_folder { place.dom.insert(place.service, InstanceBuilder::new("Folder").with_name("Later")) } else { place.service };
		let place = place.variant_in(parent, "Twin", "Plastic", |builder| map(builder, "ColorMap", second)).plate("Plastic", "Twin");
		bench().glance(&place.scene(flat_light))
	};
	for in_folder in [false, true] {
		alike(&format!("red, then blue (in a Folder: {in_folder})"), shown(RED, BLUE, in_folder), painted(BLUE_PAINT), 10);
		alike(&format!("blue, then red (in a Folder: {in_folder})"), shown(BLUE, RED, in_folder), painted(RED_PAINT), 10);
	}
}

/// MaterialService:GetMaterialVariant(): "Get the effective MaterialVariant reference given a MaterialVariant name and BaseMaterial. This
/// MaterialVariant must be a descendant of MaterialService." A variant in a Folder in MaterialService is a part's; the same variant in the
/// Workspace is not, and the part draws its built-in material.
#[test]
fn the_effective_variant_is_a_descendant_of_material_service() {
	let shown = |in_service: bool| {
		let mut place = Place::new();
		let parent = if in_service { place.dom.insert(place.service, InstanceBuilder::new("Folder").with_name("Variants")) } else { place.workspace };
		let place = place.variant_in(parent, "Worn", "Brick", |builder| map(builder, "ColorMap", RED)).plate("Brick", "Worn");
		bench().glance(&place.scene(flat_light))
	};
	let red = painted(RED_PAINT);
	alike("in a Folder in MaterialService", shown(true), red, 10);
	let outside = shown(false);
	assert!(outside[1] > red[1] + 40, "in the Workspace: the built-in Brick, {outside:?}");

	// Borrowing a place's materials cannot turn a stray Workspace variant into the part's red map.
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	let workspace = dom.insert(root, InstanceBuilder::new("Workspace"));
	let variant = InstanceBuilder::new("MaterialVariant").with_name("Worn").with_property("BaseMaterial", Enum::from_u32(material("SmoothPlastic")));
	dom.insert(workspace, map(variant, "ColorMap", RED));
	let lender = Document::new(dom);
	let mut scene = Place::new().plate("SmoothPlastic", "Worn").scene(flat_light);
	scene.take_materials(&crate::scene::extract::materials(&lender));
	alike("the built-in SmoothPlastic", bench().glance(&scene), painted([255; 3]), 2);
}

/// MaterialVariant.AlphaMode: "This property determines how the alpha channel of the MaterialVariant.ColorMap is used.", each mode as
/// the AlphaMode enum says: Overlay "overlays the ColorMap on top of the underlying part color based on the map's alpha channel",
/// Transparency "uses the ColorMap alpha channel to control the transparency of the surface", TintMask "to control the amount of
/// Color tinting", Opaque "ignores the ColorMap alpha channel and assumes an opacity value of 1 everywhere".
#[test]
#[ignore = "known failing: docs vs older measurement, waiting for PARITY-2 SURFACE F8"]
fn a_variants_alpha_mode_decides_what_its_colour_maps_alpha_does() {
	// a red map, clear above and opaque below, before a black background
	let shown = |alpha_mode: Option<u32>, color: [u8; 3]| {
		let mut place = Place::new().variant("Worn", "Plastic", |builder| {
			let builder = map(builder.with_property("StudsPerTile", 4.0f32), "ColorMap", HALF);
			match alpha_mode {
				Some(mode) => builder.with_property("AlphaMode", Enum::from_u32(mode)),
				None => builder,
			}
		});
		place.block("Plastic", "Worn", Vec3::ZERO, Vec3::new(4.0, 4.0, 1.0), color, 0.0);
		let picture = bench().picture(&place.scene(flat_light), 0.0);
		// the tile's clear half and its opaque one, whichever way up the part's tiles begin
		let mut halves = [picture.at((MIDDLE.0, 14)), picture.at((MIDDLE.0, 34))];
		halves.sort_by_key(|half| half[0]);
		halves
	};
	let [clear, opaque] = shown(Some(3), BLUE_PAINT);
	alike("Opaque: the alpha ignored", clear, opaque, 1);
	alike("Opaque is the default", shown(None, BLUE_PAINT)[0], clear, 0);
	let [clear, opaque] = shown(Some(0), BLUE_PAINT);
	alike("Overlay: the part's colour where the map is clear", clear, painted(BLUE_PAINT), 4);
	alike("Overlay: the map where it is opaque", opaque, painted(RED_PAINT), 10);
	let [clear, opaque] = shown(Some(1), [255; 3]);
	alike("Transparency: nothing where the map is clear", clear, [0; 3], 1);
	alike("Transparency: the surface where it is opaque", opaque, painted(RED_PAINT), 10);
	let [tinted, untinted] = shown(Some(2), BLUE_PAINT);
	alike("TintMask: the map itself where its alpha is 0", untinted, painted(RED_PAINT), 10);
	assert!(tinted[0] < untinted[0] - 40, "TintMask: tinted by the part's colour where it is 1: {tinted:?}, {untinted:?}");
}

/// The plate with a white variant in AlphaMode Transparency and `color_map`, at `transparency` before a background.
fn see_through(color_map: &str, transparency: f32, background: f32) -> Picture {
	let mut place = Place::new().variant("Worn", "Plastic", |builder| map(builder, "ColorMap", color_map).with_property("AlphaMode", Enum::from_u32(1)).with_property("StudsPerTile", 4.0f32));
	place.block("Plastic", "Worn", Vec3::ZERO, Vec3::new(4.0, 4.0, 1.0), [255; 3], transparency);
	bench().picture(&place.scene(flat_light), background)
}

/// MaterialVariant.AlphaMode: "When set to Transparency and the MeshPart.Transparency is set to `0`, opaque pixels in the ColorMap renders
/// as completely opaque in the 3D scene."
#[test]
#[ignore = "known failing: docs vs older measurement, waiting for PARITY-2 SURFACE F8"]
fn opaque_pixels_of_a_transparency_variant_are_completely_opaque() {
	let (dark, bright) = (see_through(RED, 0.0, 0.0).middle(), see_through(RED, 0.0, 1.0).middle());
	assert_eq!(dark, bright, "what stands behind it shows through");
	alike("the map's colour", dark, painted(RED_PAINT), 10);
	let nothing = bench().picture(&Place::new().scene(flat_light), 1.0).middle();
	assert!(nothing[1] > 100, "a bright background: {nothing:?}");
	alike("its clear pixels show what stands behind", see_through(CLEAR, 0.0, 1.0).middle(), nothing, 1);
}

/// MaterialVariant.AlphaMode: "When set to Transparency and the MeshPart.Transparency is set to at least `0.02`, a different blending method
/// is used that can better represent smooth transparency gradients and soft edges." A map from clear to opaque blends from the
/// background to the surface without a step.
#[test]
#[ignore = "known failing: docs vs older measurement, waiting for PARITY-2 SURFACE F8"]
fn a_transparency_variant_blends_smooth_gradients() {
	let row = see_through(FADE, 0.02, 0.0).row();
	// from the row's darkest pixel on, where a tile begins
	let start = (0..row.len()).min_by_key(|&x| (row[x], x)).unwrap();
	let rise: Vec<i32> = row[start..].to_vec();
	let top = (0..rise.len()).max_by_key(|&x| rise[x]).unwrap();
	let rise = &rise[..=top];
	assert!(rise.len() > 8 && rise[top] - rise[0] > 100, "{row:?}");
	assert!(rise.windows(2).all(|pair| pair[1] >= pair[0] - 1 && pair[1] - pair[0] < (rise[top] - rise[0]) / 3), "a step in {rise:?}");
}

/// MaterialVariant.BaseMaterial: "Category Material this variant belongs to." Two variants of one name: each material's parts take the one
/// that belongs to it.
#[test]
fn a_variants_base_material_is_the_category_it_belongs_to() {
	let shown = |material: &str| {
		let place = Place::new().variant("Worn", "Wood", |builder| map(builder, "ColorMap", RED)).variant("Worn", "Metal", |builder| map(builder, "ColorMap", BLUE));
		bench().picture(&place.plate(material, "Worn").scene(flat_light), 0.0).middle()
	};
	alike("Wood", shown("Wood"), painted(RED_PAINT), 10);
	alike("Metal", shown("Metal"), painted(BLUE_PAINT), 10);
}

/// The colour a variant's map gives the surface, as that of a plain part; its alpha does nothing.
#[track_caller]
fn colors_the_surface(property: &str) {
	alike("a red map", worn(&[(property, RED)], flat_light).middle(), painted(RED_PAINT), 10);
	alike("a blue map", worn(&[(property, BLUE)], flat_light).middle(), painted(BLUE_PAINT), 10);
	alike("a clear red map", worn(&[(property, CLEAR)], flat_light).middle(), worn(&[(property, RED)], flat_light).middle(), 1);
}

/// MaterialVariant.ColorMap: "This property determines the color of the surface. This texture is sometimes called the albedo texture. The
/// alpha channel is not used."
#[test]
fn a_variants_color_map_is_its_surfaces_colour() {
	colors_the_surface("ColorMap");
}

/// MaterialVariant.ColorMapContent: "Determines the color of the surface. Only supports asset URIs as textures."
#[test]
fn a_variants_color_map_content_is_its_surfaces_colour() {
	colors_the_surface("ColorMapContent");
}

/// How much light the variant's mask gives off in the dark, linear (the picture before the tone curve).
fn glow(set: impl FnOnce(InstanceBuilder) -> InstanceBuilder, light: impl FnOnce(&mut Environment)) -> [f32; 3] {
	const SCALE: f32 = 0.05;
	let scene = Place::new().variant("Worn", "Plastic", set).plate("Plastic", "Worn").scene(light);
	let shown = bench().view(&scene, ViewRequest { background: Background::Color([0.0; 3]), linear_scale: Some(SCALE), ..front() }).middle();
	shown.map(|value| (value as f32 / 255.0).powi(2) / SCALE)
}

fn close(what: &str, got: f32, want: f32) {
	assert!((got - want).abs() <= want.abs() * 0.06 + 0.02, "{what}: {got}, expected {want}");
}

/// MaterialVariant.EmissiveMaskContent: "This property determines the apparent emissivity across the surface. An emissive mask is a
/// grayscale image where black pixels correspond to no emissivity, and white pixels correspond to full emissivity. The emissive
/// contribution gets added to total lighting contribution across the surface, and the sum gets multiplied by the albedo texture".
#[test]
fn a_variants_emissive_mask_adds_its_glow_to_the_light() {
	let masked = |mask: &'static str, color: Option<&'static str>, light: fn(&mut Environment)| {
		glow(
			|builder| {
				let builder = map(builder, "EmissiveMaskContent", mask);
				if let Some(color) = color { map(builder, "ColorMap", color) } else { builder }
			},
			light,
		)
	};
	let dark: fn(&mut Environment) = |_| {};
	assert!(masked(BLACK, None, dark)[1] < 0.01, "a black mask glows");
	let (half, full) = (masked(GREY, None, dark)[1], masked(WHITE, None, dark)[1]);
	assert!(full > half * 1.5 && half > 0.1, "grey {half}, white {full}");
	// the glow and the light add up
	let lit = masked(BLACK, None, flat_light)[1];
	close("the sum", masked(WHITE, None, flat_light)[1], full + lit);
	// and the ColorMap multiplies the sum: by as much as it does the light alone
	let share = masked(BLACK, Some(GREY), flat_light)[1] / masked(BLACK, Some(WHITE), flat_light)[1];
	close("the sum times the albedo", masked(WHITE, Some(GREY), flat_light)[1], masked(WHITE, Some(WHITE), flat_light)[1] * share);
}

/// MaterialVariant.EmissiveStrength: "This value is a multiplier to control how strong the emissive contribution is across the surface."
#[test]
fn a_variants_emissive_strength_multiplies_its_glow() {
	let at = |strength: f32| glow(|builder| map(builder, "EmissiveMaskContent", WHITE).with_property("EmissiveStrength", strength), |_| {})[1];
	let one = at(1.0);
	assert!(one > 0.2 && at(0.0) < 0.01, "{one} at 1, {} at 0", at(0.0));
	for strength in [0.25f32, 0.5, 2.0] {
		close(&format!("EmissiveStrength {strength}"), at(strength), one * strength);
	}
}

/// The lowest EmissiveStrength, by steps of a fifth, at which the plate's red stops growing: where it is clamped.
fn clamps_at(color: &'static str, tint: f32, ambient: f32) -> f32 {
	let red = |strength: f32| {
		dressed(
			|builder| map(map(builder, "EmissiveMaskContent", WHITE), "ColorMap", color).with_property("EmissiveStrength", strength).with_property("EmissiveTint", Color3::new(tint, tint, tint)),
			|environment| environment.ambient = Vec3::splat(ambient),
		)
		.middle()[0]
	};
	let most = red(1.0e6);
	let mut strength = 0.05f32;
	while red(strength) < most {
		strength *= 1.2;
		assert!(strength < 1.0e4, "never clamped");
	}
	strength
}

/// MaterialVariant.EmissiveStrength: "If the final contribution of emissives goes beyond supported dynamic range, it will get clamped; this
/// could result in emissive contribution appearing all white when using large emissive strength values."
#[test]
fn a_large_emissive_strength_is_clamped_to_white() {
	let shown = |strength: f32| dressed(|builder| map(builder, "EmissiveMaskContent", WHITE).with_property("EmissiveStrength", strength).with_property("EmissiveTint", Color3::new(1.0, 0.5, 0.3)), |_| {}).middle();
	let (orange, large) = (shown(0.3), shown(1000.0));
	assert!(orange[0] > orange[2] + 40, "a small strength keeps the tint: {orange:?}");
	assert!(large.iter().all(|&channel| channel >= 250), "a large one is white: {large:?}");
	assert_eq!(shown(2000.0), large, "clamped: no more of it at twice the strength");
}

/// MaterialVariant.EmissiveStrength: "Since this value is a multiplier, the maximum value to prevent clamping depends on all of the other
/// contributing values, including EmissiveTint, ColorMap and combined lighting contribution."
#[test]
fn where_an_emissive_strength_clamps_depends_on_the_rest() {
	let plain = clamps_at(WHITE, 1.0, 0.0);
	let (dim_tint, dark_map, in_light) = (clamps_at(WHITE, 0.4, 0.0), clamps_at(GREY, 1.0, 0.0), clamps_at(WHITE, 1.0, 1.0));
	assert!(dim_tint > plain * 1.5, "a darker EmissiveTint leaves more room: {dim_tint}, {plain}");
	assert!(dark_map > plain * 1.5, "a darker ColorMap too: {dark_map}, {plain}");
	assert!(in_light < plain, "light on the surface leaves less: {in_light}, {plain}");
}

fn tinted(tint: [f32; 3], mask: &'static str, light: impl FnOnce(&mut Environment)) -> [f32; 3] {
	glow(|builder| map(builder, "EmissiveMaskContent", mask).with_property("EmissiveTint", Color3::new(tint[0], tint[1], tint[2])), light)
}

/// MaterialVariant.EmissiveTint: the glow of a white mask in the tint's colour, none of it under a black tint.
#[test]
fn a_variants_emissive_tint_colours_its_glow() {
	let red = tinted([1.0, 0.0, 0.0], WHITE, |_| {});
	assert!(red[0] > 0.2 && red[1] < 0.01 && red[2] < 0.01, "a red tint: {red:?}");
	assert!(tinted([0.0; 3], WHITE, |_| {}).iter().all(|&channel| channel < 0.01), "a black tint");
}

/// MaterialVariant.EmissiveTint: "Determines the tinting color for emissive contribution." The light on the surface stays as it was.
#[test]
fn an_emissive_tint_leaves_the_light_on_the_surface_alone() {
	let lit = tinted([1.0; 3], BLACK, flat_light);
	let (light, glowing) = (tinted([1.0, 0.0, 0.0], BLACK, flat_light), tinted([1.0, 0.0, 0.0], WHITE, flat_light));
	for channel in 0..3 {
		close("no glow: the light alone", light[channel], lit[channel]);
	}
	close("green under a red tint: the light alone", glowing[1], lit[1]);
	assert!(glowing[0] > lit[0] + 0.2, "red: {} over {}", glowing[0], lit[0]);
}

/// MaterialVariant.EmissiveTint: "This value is an RGB color for tinting emissive contribution." Each channel of the glow is scaled by its
/// own channel of the tint alone.
#[test]
fn an_emissive_tint_is_an_rgb_colour() {
	let white = tinted([1.0; 3], WHITE, |_| {});
	let two = tinted([1.0, 0.5, 0.0], WHITE, |_| {});
	let swapped = tinted([0.0, 0.5, 1.0], WHITE, |_| {});
	close("red whole", two[0], white[0]);
	assert!(two[1] > white[1] * 0.1 && two[1] < white[1] * 0.9 && two[2] < 0.01, "green in part, blue none: {two:?} of {white:?}");
	close("blue whole, the others' shares swapped", swapped[2], white[2]);
	close("green the same", swapped[1], two[1]);
	assert!(swapped[0] < 0.01);
}

/// How alike a picture's rows are to themselves `lag` pixels on (1: the same), over all of them.
fn repeats(rows: &[Vec<f32>], lag: usize) -> f32 {
	let mean = rows.iter().flatten().sum::<f32>() / rows.iter().map(Vec::len).sum::<usize>() as f32;
	let (mut product, mut square) = (0.0, 0.0);
	for row in rows {
		for (here, there) in row.iter().zip(&row[lag..]) {
			let (here, there) = (here - mean, there - mean);
			product += here * there;
			square += (here * here + there * there) / 2.0;
		}
	}
	product / square
}

/// A wall of blotches, one to a tile of 2 studs, seen from afar: how alike the picture is to itself one tile on, along its rows.
fn one_tile_on(pattern: u32) -> f32 {
	let mut place = Place::new().variant("Worn", "Plastic", |builder| map(builder, "ColorMap", BLOTCH).with_property("StudsPerTile", 2.0f32).with_property("MaterialPattern", Enum::from_u32(pattern)));
	place.block("Plastic", "Worn", Vec3::ZERO, Vec3::new(60.0, 60.0, 1.0), [255; 3], 0.0);
	// 24 studs of the wall's face across 144 pixels: 12 a tile
	let side = 144;
	let request = ViewRequest { width: side, height: side, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -45.285], target: [0.0; 3], fov: 30.0 }, background: Background::Color([0.0; 3]), ..front() };
	let picture = bench().view(&place.scene(flat_light), request);
	let side = side as usize;
	let rows: Vec<Vec<f32>> = (0..side).map(|y| (0..side).map(|x| picture.rgba[(y * side + x) * 4 + 1] as f32).collect()).collect();
	repeats(&rows, 12)
}

/// MaterialPattern.Regular (MaterialVariant.MaterialPattern): "Material has ordered pattern, usually man-made, like brick or wood planks." Every tile is like the one
/// before it.
#[test]
fn a_regular_pattern_repeats_tile_by_tile() {
	let alike = one_tile_on(0);
	assert!(alike > 0.8, "{alike} alike one tile on");
}

/// MaterialPattern.Organic (MaterialVariant.MaterialPattern): "Material pattern has less repetition, like stone or dirt."
#[test]
fn an_organic_pattern_repeats_less() {
	let alike = one_tile_on(1);
	assert!(alike < 0.6, "{alike} alike one tile on");
}

/// MaterialVariant.StudsPerTile: "Larger values for this property will lead to the textures appearing larger, and repeating less
/// frequently." A white stripe to a tile across 8 studs: 8 of them at 1 stud a tile, 4 at 2, 2 at 4.
#[test]
fn a_variants_studs_per_tile_is_its_tiles_size() {
	let stripes = |studs: f32| {
		let mut place = Place::new().variant("Worn", "Plastic", |builder| map(builder, "ColorMap", STRIPES).with_property("StudsPerTile", studs));
		place.block("Plastic", "Worn", Vec3::ZERO, Vec3::new(8.0, 8.0, 1.0), [255; 3], 0.0);
		let side = 160usize;
		let request = ViewRequest { width: side as u32, height: side as u32, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -20.0], target: [0.0; 3], fov: 30.0 }, background: Background::Color([0.0; 3]), ..front() };
		let picture = bench().view(&place.scene(flat_light), request);
		let white: Vec<bool> = (0..side).map(|x| picture.rgba[(side / 2 * side + x) * 4 + 1] > 100).collect();
		(white.windows(2).filter(|pair| !pair[0] && pair[1]).count(), white.iter().filter(|&&white| white).count())
	};
	let counts = [1.0f32, 2.0, 4.0].map(stripes);
	// (a tile may start inside the plate: one stripe more, in two pieces)
	for ((count, _), expected) in counts.iter().zip([8usize, 4, 2]) {
		assert!((expected..=expected + 1).contains(count), "{counts:?}");
	}
	let width = |(count, pixels): (usize, usize)| pixels as f32 / count as f32;
	assert!(width(counts[1]) > width(counts[0]) * 1.5 && width(counts[2]) > width(counts[1]) * 1.5, "{counts:?}");
}

/// A normal map leans the surface: up the picture under a sun above, to its right under a sun on that side.
#[track_caller]
fn leans_the_surface(property: &str) {
	let under = |id: &str, light: fn(&mut Environment)| worn(&[(property, id)], light).middle()[1];
	let (up, level, down) = (under(UP, high_sun), under(FLAT, high_sun), under(DOWN, high_sun));
	assert!(up > level + 5 && level > down + 5, "leaning up {up}, level {level}, down {down}");
	// the afternoon sun, its X under 0: the right of a picture seen from -Z
	let aside: fn(&mut Environment) = |environment| (environment.brightness, environment.geographic_latitude, environment.clock_time) = (1.0, -36.5, 15.0);
	let right_is_lit = super::environment::sun_direction(15.0, -36.5).x < 0.0;
	let (left, right) = (under(LEFT, aside), under(RIGHT, aside));
	assert!(right_is_lit && right > left + 5, "leaning left {left}, right {right}");
}

/// MaterialVariant.NormalMap: "Normal maps are RGB images that modify the surface's normal vector used for lighting calculations.";
/// "normals pointing towards the right side of the screen should appear more red, and normals pointing towards the top side of your
/// screen should appear more green."
#[test]
fn a_variants_normal_map_leans_its_surface() {
	leans_the_surface("NormalMap");
}

/// MaterialVariant.NormalMapContent: "This property modifies the lighting of the surface by adding bumps, dents, cracks, and curves without
/// adding more polygons."
#[test]
fn a_variants_normal_map_content_leans_its_surface() {
	leans_the_surface("NormalMapContent");
}

/// A map of (127, 127, 255) under a sun that grazes the plate, where the least lean shows: as without a map, while one byte more
/// is brighter by far.
#[track_caller]
fn its_middle_byte_is_no_lean(property: &str) {
	// 1 degree off the plate's plane
	let grazing: fn(&mut Environment) = |environment| (environment.brightness, environment.geographic_latitude) = (60.0, 22.5);
	let under = |maps: &[(&str, &str)]| worn(maps, grazing).middle();
	let (none, level, a_byte_up) = (under(&[]), under(&[(property, FLAT)]), under(&[(property, A_BYTE_UP)]));
	assert!(none[1] > 30 && a_byte_up[1] > none[1] + 8, "a byte shows: {none:?} without a map, {a_byte_up:?} at 128");
	alike("a flat map", level, none, 1);
}

/// MaterialVariant.NormalMap and MaterialVariant.NormalMapContent: "This range is stretched slightly from -1 to 1 so that a byte value of
/// 127 maps to exactly 0."
#[test]
fn a_variants_normal_map_of_127_is_flat() {
	its_middle_byte_is_no_lean("NormalMap");
	its_middle_byte_is_no_lean("NormalMapContent");
}

/// The middle of a plate's left and right halves.
fn halves(picture: &Picture) -> [Pixel; 2] {
	[picture.at((MIDDLE.0 - 9, MIDDLE.1)), picture.at((MIDDLE.0 + 9, MIDDLE.1))]
}

/// A map black in one half and white in the other: metal in the white half alone, reflecting a white sky.
#[track_caller]
fn splits_metal_from_non_metal(property: &str) {
	let shown = halves(&worn(&[("ColorMap", GREY), (property, BLACK_WHITE)], white_sky));
	let whole = |id: &str| worn(&[("ColorMap", GREY), (property, id)], white_sky).middle();
	let (non_metal, metal) = (whole(BLACK), whole(WHITE));
	assert!(metal[1] > non_metal[1] + 20, "metal {metal:?}, non-metal {non_metal:?}");
	let mut shown = shown.map(|half| half[1]);
	shown.sort();
	assert!((shown[0] - non_metal[1]).abs() <= 3 && (shown[1] - metal[1]).abs() <= 3, "{shown:?}: {} and {}", non_metal[1], metal[1]);
}

/// MaterialVariant.MetalnessMap: "This property determines which parts of the surface are metal and are non-metal."
#[test]
fn a_variants_metalness_map_makes_parts_of_its_surface_metal() {
	splits_metal_from_non_metal("MetalnessMap");
}

/// MaterialVariant.MetalnessMapContent: "Determines which parts of the surface are metal and are non-metal. Only supports asset URIs as
/// textures."
#[test]
fn a_variants_metalness_map_content_makes_parts_of_its_surface_metal() {
	splits_metal_from_non_metal("MetalnessMapContent");
}

/// Under a white sky a black map reflects as little as no map does, a non-metal, and a white one the most, a metal.
#[track_caller]
fn black_is_no_metal_and_white_is_metal(property: &str) {
	let shown = |maps: &[(&str, &str)]| worn(&[&[("ColorMap", GREY)][..], maps].concat(), white_sky).middle();
	let (non_metal, grey, metal) = (shown(&[(property, BLACK)]), shown(&[(property, GREY)]), shown(&[(property, WHITE)]));
	alike("a black map", non_metal, shown(&[]), 1);
	assert!(metal[1] > grey[1] + 10 && grey[1] > non_metal[1] + 10, "metal {metal:?}, half {grey:?}, non-metal {non_metal:?}");
}

/// MaterialVariant.MetalnessMap and MaterialVariant.MetalnessMapContent: "A metalness map is a grayscale image where black pixels
/// correspond to non-metals and white pixels correspond to metals."
#[test]
fn a_variants_metalness_map_is_black_for_non_metals_and_white_for_metals() {
	black_is_no_metal_and_white_is_metal("MetalnessMap");
	black_is_no_metal_and_white_is_metal("MetalnessMapContent");
}

/// A red metal and a red non-metal under a white sky: the metal's reflection is red, the other's white and much weaker.
#[track_caller]
fn metal_reflects_its_own_colour(property: &str) {
	let linear = |id: &str| {
		let scene = Place::new().variant("Worn", "Plastic", |builder| map(map(builder, "ColorMap", RED), property, id)).plate("Plastic", "Worn").scene(white_sky);
		bench().view(&scene, ViewRequest { background: Background::Color([0.0; 3]), linear_scale: Some(1.0), ..front() }).middle().map(|value| (value as f32 / 255.0).powi(2))
	};
	let (metal, non_metal) = (linear(WHITE), linear(BLACK));
	assert!(metal[0] > metal[1] * 4.0, "the metal's reflection is red: {metal:?}");
	assert!((non_metal[0] - non_metal[1]).abs() < 0.02 && non_metal[0] > 0.001, "the non-metal's is the sky's: {non_metal:?}");
	assert!(metal[0] > non_metal[0] * 4.0, "a metal reflects much more: {metal:?}, {non_metal:?}");
}

/// MaterialVariant.MetalnessMap and MaterialVariant.MetalnessMapContent: "Metals only reflect light the same color as the metal, and they
/// reflect much more light than non-metals."
#[test]
fn a_variants_metal_reflects_its_own_colour() {
	metal_reflects_its_own_colour("MetalnessMap");
	metal_reflects_its_own_colour("MetalnessMapContent");
}

/// At EnvironmentSpecularScale 0 a white map draws as a black one, in flat light, under the sun and under a white sky.
#[track_caller]
fn no_metal_without_specular_scale(property: &str) {
	let lights: [fn(&mut Environment); 3] = [flat_light, high_sun, |environment| {
		white_sky(environment);
		(environment.environment_diffuse_scale, environment.environment_specular_scale) = (1.0, 0.0);
	}];
	for (index, light) in lights.into_iter().enumerate() {
		let [metal, non_metal] = [WHITE, BLACK].map(|id| worn(&[("ColorMap", RED), (property, id)], light).middle());
		assert!(non_metal[0] > 20, "light {index}: lit {non_metal:?}");
		alike(&format!("light {index}"), metal, non_metal, 0);
	}
}

/// MaterialVariant.MetalnessMap and MaterialVariant.MetalnessMapContent: "When Lighting.EnvironmentSpecularScale is 0, metalness has no
/// effect."
#[test]
fn a_variants_metalness_map_needs_an_environment_specular_scale() {
	no_metal_without_specular_scale("MetalnessMap");
	no_metal_without_specular_scale("MetalnessMapContent");
}

/// The sun's reflection on a dark, wide plate facing it, linear, from the picture's middle to its edge.
fn sun_glint(maps: &[(&str, &str)]) -> Vec<f32> {
	let mut place = Place::new().variant("Worn", "Plastic", |builder| maps.iter().fold(map(builder, "ColorMap", BLACK), |builder, (property, id)| map(builder, property, id)));
	place.block("Plastic", "Worn", Vec3::ZERO, Vec3::new(40.0, 40.0, 1.0), [255; 3], 0.0);
	const SCALE: f32 = 0.02;
	let request = ViewRequest { camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 110.0 }, background: Background::Color([0.0; 3]), linear_scale: Some(SCALE), ..front() };
	let picture = bench().view(&place.scene(facing_sun), request);
	(MIDDLE.0..SIDE).map(|x| (picture.at((x, MIDDLE.1))[1] as f32 / 255.0).powi(2) / SCALE).collect()
}

/// How far from the middle, in pixels, a glint falls to half its peak.
fn half_width(glint: &[f32]) -> usize {
	glint.iter().position(|&light| light < glint[0] * 0.5).unwrap_or(glint.len())
}

/// A map black in one half and white in the other, facing the sun: on one side of the plate's middle the smooth surface's reflection,
/// on the other the rough one's.
#[track_caller]
fn splits_smooth_from_rough(property: &str) {
	let sides = |id: &str| {
		let picture = worn(&[("ColorMap", BLACK), (property, id)], facing_sun);
		[MIDDLE.0 - 5, MIDDLE.0 + 4].map(|x| picture.at((x, MIDDLE.1))[1])
	};
	let (smooth, rough, both) = (sides(BLACK), sides(WHITE), sides(BLACK_WHITE));
	let is = |half: usize, whole: [i32; 2]| (both[half] - whole[half]).abs() <= 2;
	assert!((0..2).all(|half| (smooth[half] - rough[half]).abs() > 10), "smooth {smooth:?}, rough {rough:?}");
	assert!((is(0, smooth) && is(1, rough)) || (is(0, rough) && is(1, smooth)), "{both:?}: smooth {smooth:?}, rough {rough:?}");
}

/// MaterialVariant.RoughnessMap: "This property determines the apparent roughness across the surface."
#[test]
fn a_variants_roughness_map_varies_across_its_surface() {
	splits_smooth_from_rough("RoughnessMap");
}

/// MaterialVariant.RoughnessMapContent: "Determines the apparent roughness across the surface. Only supports asset URIs as textures."
#[test]
fn a_variants_roughness_map_content_varies_across_its_surface() {
	splits_smooth_from_rough("RoughnessMapContent");
}

/// Black is the smoothest and white the roughest: the glint's peak falls from black through grey to white.
#[track_caller]
fn black_is_smoothest_and_white_roughest(property: &str) {
	let [black, grey, white] = [BLACK, GREY, WHITE].map(|id| sun_glint(&[(property, id)])[0]);
	assert!(black > grey * 2.0 && grey > white * 2.0, "peaks: black {black}, grey {grey}, white {white}");
}

/// MaterialVariant.RoughnessMap and MaterialVariant.RoughnessMapContent: "A roughness map is a grayscale image where black pixels
/// correspond to a maximally smooth surface, and white pixels correspond to a maximally rough surface."
#[test]
fn a_variants_roughness_map_is_black_where_smooth_and_white_where_rough() {
	black_is_smoothest_and_white_roughest("RoughnessMap");
	black_is_smoothest_and_white_roughest("RoughnessMapContent");
}

/// A smooth surface's glint is bright and gone a few pixels off its middle.
#[track_caller]
fn smooth_reflections_are_sharp(property: &str) {
	let (smooth, middling) = (sun_glint(&[(property, BLACK)]), sun_glint(&[(property, GREY)]));
	assert!(half_width(&smooth) <= 3 && half_width(&smooth) < half_width(&middling), "half as bright {} and {} pixels off", half_width(&smooth), half_width(&middling));
	assert!(smooth[0] > middling[0] * 2.0, "concentrated: {} against {}", smooth[0], middling[0]);
}

/// MaterialVariant.RoughnessMap and MaterialVariant.RoughnessMapContent: "Reflections on smooth surfaces are sharp and concentrated."
#[test]
fn a_smooth_variants_reflections_are_sharp() {
	smooth_reflections_are_sharp("RoughnessMap");
	smooth_reflections_are_sharp("RoughnessMapContent");
}

/// A rough surface's glint is dim in its middle and reaches further off it than a smooth one's.
#[track_caller]
fn rough_reflections_are_dispersed(property: &str) {
	let (rough, middling) = (sun_glint(&[(property, WHITE)]), sun_glint(&[(property, GREY)]));
	assert!(half_width(&rough) > half_width(&middling) * 3 / 2, "half as bright {} and {} pixels off", half_width(&rough), half_width(&middling));
	assert!(rough[0] < middling[0] * 0.5, "dispersed: {} against {}", rough[0], middling[0]);
}

/// MaterialVariant.RoughnessMap and MaterialVariant.RoughnessMapContent: "Reflections on rough surfaces are more blurry and dispersed."
#[test]
fn a_rough_variants_reflections_are_dispersed() {
	rough_reflections_are_dispersed("RoughnessMap");
	rough_reflections_are_dispersed("RoughnessMapContent");
}

/// G:parts/materials: "If desired, adjust the **Studs Per Tile** and **Pattern** values to change how the material looks."
#[test]
fn studs_per_tile_and_pattern_change_how_a_variant_looks() {
	let shown = |studs: f32, pattern: u32| {
		let mut place = Place::new().variant("Worn", "Plastic", |builder| map(builder, "ColorMap", BLOTCH).with_property("StudsPerTile", studs).with_property("MaterialPattern", Enum::from_u32(pattern)));
		place.block("Plastic", "Worn", Vec3::ZERO, Vec3::new(8.0, 8.0, 1.0), [255; 3], 0.0);
		bench().picture(&place.scene(flat_light), 0.0)
	};
	let looks = [shown(1.0, 0), shown(2.0, 0), shown(1.0, 1), shown(2.0, 1)];
	for (index, look) in looks.iter().enumerate() {
		for other in &looks[index + 1..] {
			let changed = look.rgba.chunks_exact(4).zip(other.rgba.chunks_exact(4)).filter(|(a, b)| a[1].abs_diff(b[1]) > 20).count();
			assert!(changed > SIDE * SIDE / 20, "look {index}: {changed} pixels differ");
		}
	}
}

/// G:parts/materials: "By default, applying a custom material to parts or as an override applies that custom material as tiles across each
/// face." Blotches a stud apart on all six faces of a block, worn by the part's own name or as the override.
#[test]
fn a_custom_material_tiles_across_each_face() {
	for overridden in [false, true] {
		let mut place = Place::new().variant("Worn", "Plastic", |builder| map(builder, "ColorMap", BLOTCH).with_property("StudsPerTile", 1.0f32));
		if overridden {
			place = place.serving("PlasticName", "Worn");
		}
		place.block("Plastic", if overridden { "" } else { "Worn" }, Vec3::ZERO, Vec3::splat(4.0), [255; 3], 0.0);
		let scene = place.scene(flat_light);
		for eye in [[10.0, 0.0, 0.0], [-10.0, 0.0, 0.0], [0.0, 10.0, 0.01], [0.0, -10.0, 0.01], [0.0, 0.0, 10.0], [0.0, 0.0, -10.0f32]] {
			let picture = bench().view(&scene, ViewRequest { camera: CameraSpec::LookAt { eye, target: [0.0; 3], fov: 30.0 }, background: Background::Color([0.0; 3]), ..front() });
			// the rows and columns each cross three blotches or more
			let crossed = |line: &dyn Fn(usize) -> i32| (6..SIDE - 6).filter(|&at| line(at) <= 60 && line(at + 1) > 60).count();
			let rows = (6..SIDE - 6).map(|y| crossed(&|x| picture.at((x, y))[1])).max().unwrap();
			let columns = (6..SIDE - 6).map(|x| crossed(&|y| picture.at((x, y))[1])).max().unwrap();
			assert!(rows >= 3 && columns >= 3, "from {eye:?}: {rows} blotches across, {columns} down");
		}
	}
}

/// A Neon part glows in the dark in its own colour; one of another material shows nothing there.
#[track_caller]
fn neon_glows(use_2022: bool) {
	let shown = |name: &str| {
		let mut place = Place::new().serving("Use2022MaterialsXml", use_2022);
		place.block(name, "", Vec3::ZERO, Vec3::new(4.0, 4.0, 1.0), [200, 120, 60], 0.0);
		bench().picture(&place.scene(|_| {}), 0.0).middle()
	};
	assert_eq!(shown("SmoothPlastic"), [0; 3], "no light to see SmoothPlastic by");
	let neon = shown("Neon");
	assert!(neon[0] > 120 && neon[0] > neon[2], "Neon: {neon:?}");
}

/// Material.Neon (2022 materials), G:parts/index: "parts will appear to glow if they are set to the Neon material."
#[test]
fn a_2022_neon_part_glows() {
	neon_glows(true);
}

/// Material.Neon (pre-2022 materials), G:parts/index: "parts will appear to glow if they are set to the Neon material."
#[test]
fn a_pre_2022_neon_part_glows() {
	neon_glows(false);
}

/// The greatest difference between two pixels of a wide slab of `name` near the camera, under a low sun from its side.
fn texture_of(name: &str, use_2022: bool) -> i32 {
	let mut place = Place::new().serving("Use2022MaterialsXml", use_2022);
	place.block(name, "", Vec3::ZERO, Vec3::new(40.0, 40.0, 1.0), [255; 3], 0.0);
	let scene = place.scene(|environment| (environment.brightness, environment.geographic_latitude, environment.clock_time) = (1.0, -36.5, 16.0));
	let request = ViewRequest { camera: CameraSpec::LookAt { eye: [0.0, 0.0, -3.5], target: [0.0; 3], fov: 40.0 }, background: Background::Color([0.0; 3]), ..front() };
	let picture = listed(Varied::Nothing).view(&scene, request);
	let middle: Vec<i32> = (12..36).map(|x| picture.at((x, MIDDLE.1))[1]).collect();
	middle.iter().max().unwrap() - middle.iter().min().unwrap()
}

/// Material.SmoothPlastic (2022 materials), BasePart.Material: "the SmoothPlastic material has no texture at all."
#[test]
fn a_2022_smooth_plastic_part_has_no_texture() {
	assert!(texture_of("SmoothPlastic", true) <= 4, "{}", texture_of("SmoothPlastic", true));
}

/// Material.SmoothPlastic (pre-2022 materials), BasePart.Material: "the SmoothPlastic material has no texture at all."
#[test]
fn a_pre_2022_smooth_plastic_part_has_no_texture() {
	assert!(texture_of("SmoothPlastic", false) <= 4, "{}", texture_of("SmoothPlastic", false));
}

/// Plastic shows a texture and SmoothPlastic none, and the texture is light: it stays within a quarter of the range. (How light it
/// is waits for a Studio recording.)
#[track_caller]
fn plastic_has_a_light_texture(use_2022: bool) {
	let (texture, none) = (texture_of("Plastic", use_2022), texture_of("SmoothPlastic", use_2022));
	assert!(texture > none + 3, "Plastic {texture}, SmoothPlastic {none}");
	assert!(texture < 64, "Plastic {texture}");
}

/// Material.Plastic (pre-2022 materials), BasePart.Material: "The default Plastic material has a very light texture, while the SmoothPlastic
/// material has no texture at all." No Roblox install stands behind this test, so the texture drawn is
/// r-object's own (render::plastic_grain), and nothing measured backs how strong that is.
#[test]
#[ignore = "pending Studio recording plastic-grain-x0 (PARITY-3 SURFACES 2): no accepted source says how strong Plastic's texture is; r-object's own grain is too light to show in this view"]
fn a_pre_2022_plastic_part_has_a_very_light_texture() {
	plastic_has_a_light_texture(false);
}

/// Material.Plastic (2022 materials), BasePart.Material: "The default Plastic material has a very light texture, while the SmoothPlastic
/// material has no texture at all."
#[test]
#[ignore = "known failing: r-object draws 2022 Plastic smooth, its light texture not being a listed asset; waiting for PARITY-3 SURFACES 2 (plastic-grain-x0-2022)"]
fn a_2022_plastic_part_has_a_very_light_texture() {
	plastic_has_a_light_texture(true);
}

/// MaterialService.AsphaltName: "Specify MaterialVariant name to override built-in Asphalt. The Specified MaterialVariant must have
/// BaseMaterial set to Asphalt."
#[test]
fn asphalt_name_overrides_the_built_in_asphalt() {
	its_name_overrides_the_built_in("Asphalt");
}

/// MaterialService.BasaltName: "Specify MaterialVariant name to override built-in Basalt. The Specified MaterialVariant must have
/// BaseMaterial set to Basalt."
#[test]
fn basalt_name_overrides_the_built_in_basalt() {
	its_name_overrides_the_built_in("Basalt");
}

/// MaterialService.BrickName: "Specify MaterialVariant name to override built-in Brick. The Specified MaterialVariant must have
/// BaseMaterial set to Brick."
/// MaterialService:GetBaseMaterialOverride(): "Get the override MaterialVariant name of specified Material type."
#[test]
fn brick_name_overrides_the_built_in_brick() {
	its_name_overrides_the_built_in("Brick");
}

/// MaterialService.CardboardName: "Specify MaterialVariant name to override built-in Cardboard. The Specified MaterialVariant must have
/// BaseMaterial set to Cardboard."
#[test]
fn cardboard_name_overrides_the_built_in_cardboard() {
	its_name_overrides_the_built_in("Cardboard");
}

/// MaterialService.CarpetName: "Specify MaterialVariant name to override built-in Carpet. The Specified MaterialVariant must have
/// BaseMaterial set to Carpet."
#[test]
fn carpet_name_overrides_the_built_in_carpet() {
	its_name_overrides_the_built_in("Carpet");
}

/// MaterialService.CeramicTilesName: "Specify MaterialVariant name to override built-in CeramicTiles. The Specified MaterialVariant
/// must have BaseMaterial set to CeramicTiles."
#[test]
fn ceramic_tiles_name_overrides_the_built_in_ceramic_tiles() {
	its_name_overrides_the_built_in("CeramicTiles");
}

/// MaterialService.ClayRoofTilesName: "Specify MaterialVariant name to override built-in ClayRoofTiles. The Specified MaterialVariant
/// must have BaseMaterial set to ClayRoofTiles."
#[test]
fn clay_roof_tiles_name_overrides_the_built_in_clay_roof_tiles() {
	its_name_overrides_the_built_in("ClayRoofTiles");
}

/// MaterialService.CobblestoneName: "Specify MaterialVariant name to override built-in Cobblestone. The Specified MaterialVariant must
/// have BaseMaterial set to Cobblestone."
#[test]
fn cobblestone_name_overrides_the_built_in_cobblestone() {
	its_name_overrides_the_built_in("Cobblestone");
}

/// MaterialService.ConcreteName: "Specify MaterialVariant name to override built-in Concrete. The Specified MaterialVariant must have
/// BaseMaterial set to Concrete."
#[test]
fn concrete_name_overrides_the_built_in_concrete() {
	its_name_overrides_the_built_in("Concrete");
}

/// MaterialService.CorrodedMetalName: "Specify MaterialVariant name to override built-in CorrodedMetal. The Specified MaterialVariant
/// must have BaseMaterial set to CorrodedMetal."
#[test]
fn corroded_metal_name_overrides_the_built_in_corroded_metal() {
	its_name_overrides_the_built_in("CorrodedMetal");
}

/// MaterialService.CrackedLavaName: "Specify MaterialVariant name to override built-in CrackedLava. The Specified MaterialVariant must
/// have BaseMaterial set to CrackedLava."
#[test]
fn cracked_lava_name_overrides_the_built_in_cracked_lava() {
	its_name_overrides_the_built_in("CrackedLava");
}

/// MaterialService.DiamondPlateName: "Specify MaterialVariant name to override built-in DiamondPlate. The Specified MaterialVariant
/// must have BaseMaterial set to DiamondPlate."
#[test]
fn diamond_plate_name_overrides_the_built_in_diamond_plate() {
	its_name_overrides_the_built_in("DiamondPlate");
}

/// MaterialService.FabricName: "Specify MaterialVariant name to override built-in Fabric. The Specified MaterialVariant must have
/// BaseMaterial set to Fabric."
#[test]
fn fabric_name_overrides_the_built_in_fabric() {
	its_name_overrides_the_built_in("Fabric");
}

/// MaterialService.FoilName: "Specify MaterialVariant name to override built-in Foil. The Specified MaterialVariant must have
/// BaseMaterial set to Foil."
#[test]
fn foil_name_overrides_the_built_in_foil() {
	its_name_overrides_the_built_in("Foil");
}

/// MaterialService.GlacierName: "Specify MaterialVariant name to override built-in Glacier. The Specified MaterialVariant must have
/// BaseMaterial set to Glacier."
#[test]
fn glacier_name_overrides_the_built_in_glacier() {
	its_name_overrides_the_built_in("Glacier");
}

/// MaterialService.GraniteName: "Specify MaterialVariant name to override built-in Granite. The Specified MaterialVariant must have
/// BaseMaterial set to Granite."
#[test]
fn granite_name_overrides_the_built_in_granite() {
	its_name_overrides_the_built_in("Granite");
}

/// MaterialService.GrassName: "Specify MaterialVariant name to override built-in Grass. The Specified MaterialVariant must have
/// BaseMaterial set to Grass."
#[test]
fn grass_name_overrides_the_built_in_grass() {
	its_name_overrides_the_built_in("Grass");
}

/// MaterialService.GroundName: "Specify MaterialVariant name to override built-in Ground. The Specified MaterialVariant must have
/// BaseMaterial set to Ground."
#[test]
fn ground_name_overrides_the_built_in_ground() {
	its_name_overrides_the_built_in("Ground");
}

/// MaterialService.IceName: "Specify MaterialVariant name to override built-in Ice. The Specified MaterialVariant must have
/// BaseMaterial set to Ice."
#[test]
fn ice_name_overrides_the_built_in_ice() {
	its_name_overrides_the_built_in("Ice");
}

/// MaterialService.LeafyGrassName: "Specify MaterialVariant name to override built-in LeafyGrass. The Specified MaterialVariant must
/// have BaseMaterial set to LeafyGrass."
#[test]
fn leafy_grass_name_overrides_the_built_in_leafy_grass() {
	its_name_overrides_the_built_in("LeafyGrass");
}

/// MaterialService.LeatherName: "Specify MaterialVariant name to override built-in Leather. The Specified MaterialVariant must have
/// BaseMaterial set to Leather."
#[test]
fn leather_name_overrides_the_built_in_leather() {
	its_name_overrides_the_built_in("Leather");
}

/// MaterialService.LimestoneName: "Specify MaterialVariant name to override built-in Limestone. The Specified MaterialVariant must have
/// BaseMaterial set to Limestone."
#[test]
fn limestone_name_overrides_the_built_in_limestone() {
	its_name_overrides_the_built_in("Limestone");
}

/// MaterialService.MarbleName: "Specify MaterialVariant name to override built-in Marble. The Specified MaterialVariant must have
/// BaseMaterial set to Marble."
#[test]
fn marble_name_overrides_the_built_in_marble() {
	its_name_overrides_the_built_in("Marble");
}

/// MaterialService.MetalName: "Specify MaterialVariant name to override built-in Metal. The Specified MaterialVariant must have
/// BaseMaterial set to Metal."
#[test]
fn metal_name_overrides_the_built_in_metal() {
	its_name_overrides_the_built_in("Metal");
}

/// MaterialService.MudName: "Specify MaterialVariant name to override built-in Mud. The Specified MaterialVariant must have
/// BaseMaterial set to Mud."
#[test]
fn mud_name_overrides_the_built_in_mud() {
	its_name_overrides_the_built_in("Mud");
}

/// MaterialService.PavementName: "Specify MaterialVariant name to override built-in Pavement. The Specified MaterialVariant must have
/// BaseMaterial set to Pavement."
#[test]
fn pavement_name_overrides_the_built_in_pavement() {
	its_name_overrides_the_built_in("Pavement");
}

/// MaterialService.PebbleName: "Specify MaterialVariant name to override built-in Pebble. The Specified MaterialVariant must have
/// BaseMaterial set to Pebble."
#[test]
fn pebble_name_overrides_the_built_in_pebble() {
	its_name_overrides_the_built_in("Pebble");
}

/// MaterialService.PlasterName: "Specify MaterialVariant name to override built-in Plaster. The Specified MaterialVariant must have
/// BaseMaterial set to Plaster."
#[test]
fn plaster_name_overrides_the_built_in_plaster() {
	its_name_overrides_the_built_in("Plaster");
}

/// MaterialService.PlasticName: "Specify MaterialVariant name to override built-in Plastic. The Specified MaterialVariant must have
/// BaseMaterial set to Plastic."
#[test]
fn plastic_name_overrides_the_built_in_plastic() {
	its_name_overrides_the_built_in("Plastic");
}

/// MaterialService.RockName: "Specify MaterialVariant name to override built-in Rock. The Specified MaterialVariant must have
/// BaseMaterial set to Rock."
#[test]
fn rock_name_overrides_the_built_in_rock() {
	its_name_overrides_the_built_in("Rock");
}

/// MaterialService.RoofShinglesName: "Specify MaterialVariant name to override built-in RoofShingles. The Specified MaterialVariant
/// must have BaseMaterial set to RoofShingles."
#[test]
fn roof_shingles_name_overrides_the_built_in_roof_shingles() {
	its_name_overrides_the_built_in("RoofShingles");
}

/// MaterialService.RubberName: "Specify MaterialVariant name to override built-in Rubber. The Specified MaterialVariant must have
/// BaseMaterial set to Rubber."
#[test]
fn rubber_name_overrides_the_built_in_rubber() {
	its_name_overrides_the_built_in("Rubber");
}

/// MaterialService.SaltName: "Specify MaterialVariant name to override built-in Salt. The Specified MaterialVariant must have
/// BaseMaterial set to Salt."
#[test]
fn salt_name_overrides_the_built_in_salt() {
	its_name_overrides_the_built_in("Salt");
}

/// MaterialService.SandName: "Specify MaterialVariant name to override built-in Sand. The Specified MaterialVariant must have
/// BaseMaterial set to Sand."
#[test]
fn sand_name_overrides_the_built_in_sand() {
	its_name_overrides_the_built_in("Sand");
}

/// MaterialService.SandstoneName: "Specify MaterialVariant name to override built-in Sandstone. The Specified MaterialVariant must have
/// BaseMaterial set to Sandstone."
#[test]
fn sandstone_name_overrides_the_built_in_sandstone() {
	its_name_overrides_the_built_in("Sandstone");
}

/// MaterialService.SlateName: "Specify MaterialVariant name to override built-in Slate. The Specified MaterialVariant must have
/// BaseMaterial set to Slate."
#[test]
fn slate_name_overrides_the_built_in_slate() {
	its_name_overrides_the_built_in("Slate");
}

/// MaterialService.SmoothPlasticName: "Specify MaterialVariant name to override built-in SmoothPlastic. The Specified MaterialVariant
/// must have BaseMaterial set to SmoothPlastic."
#[test]
fn smooth_plastic_name_overrides_the_built_in_smooth_plastic() {
	its_name_overrides_the_built_in("SmoothPlastic");
}

/// MaterialService.SnowName: "Specify MaterialVariant name to override built-in Snow. The Specified MaterialVariant must have
/// BaseMaterial set to Snow."
#[test]
fn snow_name_overrides_the_built_in_snow() {
	its_name_overrides_the_built_in("Snow");
}

/// MaterialService.WoodName: "Specify MaterialVariant name to override built-in Wood. The Specified MaterialVariant must have
/// BaseMaterial set to Wood."
#[test]
fn wood_name_overrides_the_built_in_wood() {
	its_name_overrides_the_built_in("Wood");
}

/// MaterialService.WoodPlanksName: "Specify MaterialVariant name to override built-in WoodPlanks. The Specified MaterialVariant must
/// have BaseMaterial set to WoodPlanks."
#[test]
fn wood_planks_name_overrides_the_built_in_wood_planks() {
	its_name_overrides_the_built_in("WoodPlanks");
}

/// Material.Plastic (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_plastic_shows_on_plastic_parts_alone() {
	a_variant_belongs_to("Plastic");
}

/// Material.SmoothPlastic (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_smooth_plastic_shows_on_smooth_plastic_parts_alone() {
	a_variant_belongs_to("SmoothPlastic");
}

/// Material.Wood (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_wood_shows_on_wood_parts_alone() {
	a_variant_belongs_to("Wood");
}

/// Material.WoodPlanks (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_wood_planks_shows_on_wood_planks_parts_alone() {
	a_variant_belongs_to("WoodPlanks");
}

/// Material.Marble (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_marble_shows_on_marble_parts_alone() {
	a_variant_belongs_to("Marble");
}

/// Material.Basalt (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_basalt_shows_on_basalt_parts_alone() {
	a_variant_belongs_to("Basalt");
}

/// Material.Slate (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_slate_shows_on_slate_parts_alone() {
	a_variant_belongs_to("Slate");
}

/// Material.CrackedLava (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_cracked_lava_shows_on_cracked_lava_parts_alone() {
	a_variant_belongs_to("CrackedLava");
}

/// Material.Concrete (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_concrete_shows_on_concrete_parts_alone() {
	a_variant_belongs_to("Concrete");
}

/// Material.Limestone (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_limestone_shows_on_limestone_parts_alone() {
	a_variant_belongs_to("Limestone");
}

/// Material.Granite (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_granite_shows_on_granite_parts_alone() {
	a_variant_belongs_to("Granite");
}

/// Material.Pavement (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_pavement_shows_on_pavement_parts_alone() {
	a_variant_belongs_to("Pavement");
}

/// Material.Brick (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_brick_shows_on_brick_parts_alone() {
	a_variant_belongs_to("Brick");
}

/// Material.Pebble (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_pebble_shows_on_pebble_parts_alone() {
	a_variant_belongs_to("Pebble");
}

/// Material.Cobblestone (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_cobblestone_shows_on_cobblestone_parts_alone() {
	a_variant_belongs_to("Cobblestone");
}

/// Material.Rock (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_rock_shows_on_rock_parts_alone() {
	a_variant_belongs_to("Rock");
}

/// Material.Sandstone (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_sandstone_shows_on_sandstone_parts_alone() {
	a_variant_belongs_to("Sandstone");
}

/// Material.CorrodedMetal (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_corroded_metal_shows_on_corroded_metal_parts_alone() {
	a_variant_belongs_to("CorrodedMetal");
}

/// Material.DiamondPlate (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_diamond_plate_shows_on_diamond_plate_parts_alone() {
	a_variant_belongs_to("DiamondPlate");
}

/// Material.Foil (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_foil_shows_on_foil_parts_alone() {
	a_variant_belongs_to("Foil");
}

/// Material.Metal (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_metal_shows_on_metal_parts_alone() {
	a_variant_belongs_to("Metal");
}

/// Material.Grass (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_grass_shows_on_grass_parts_alone() {
	a_variant_belongs_to("Grass");
}

/// Material.LeafyGrass (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_leafy_grass_shows_on_leafy_grass_parts_alone() {
	a_variant_belongs_to("LeafyGrass");
}

/// Material.Sand (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_sand_shows_on_sand_parts_alone() {
	a_variant_belongs_to("Sand");
}

/// Material.Fabric (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_fabric_shows_on_fabric_parts_alone() {
	a_variant_belongs_to("Fabric");
}

/// Material.Snow (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_snow_shows_on_snow_parts_alone() {
	a_variant_belongs_to("Snow");
}

/// Material.Mud (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_mud_shows_on_mud_parts_alone() {
	a_variant_belongs_to("Mud");
}

/// Material.Ground (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_ground_shows_on_ground_parts_alone() {
	a_variant_belongs_to("Ground");
}

/// Material.Asphalt (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_asphalt_shows_on_asphalt_parts_alone() {
	a_variant_belongs_to("Asphalt");
}

/// Material.Salt (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_salt_shows_on_salt_parts_alone() {
	a_variant_belongs_to("Salt");
}

/// Material.Ice (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_ice_shows_on_ice_parts_alone() {
	a_variant_belongs_to("Ice");
}

/// Material.Glacier (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_glacier_shows_on_glacier_parts_alone() {
	a_variant_belongs_to("Glacier");
}

/// Material.Cardboard (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_cardboard_shows_on_cardboard_parts_alone() {
	a_variant_belongs_to("Cardboard");
}

/// Material.Carpet (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_carpet_shows_on_carpet_parts_alone() {
	a_variant_belongs_to("Carpet");
}

/// Material.CeramicTiles (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_ceramic_tiles_shows_on_ceramic_tiles_parts_alone() {
	a_variant_belongs_to("CeramicTiles");
}

/// Material.ClayRoofTiles (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_clay_roof_tiles_shows_on_clay_roof_tiles_parts_alone() {
	a_variant_belongs_to("ClayRoofTiles");
}

/// Material.RoofShingles (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_roof_shingles_shows_on_roof_shingles_parts_alone() {
	a_variant_belongs_to("RoofShingles");
}

/// Material.Leather (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_leather_shows_on_leather_parts_alone() {
	a_variant_belongs_to("Leather");
}

/// Material.Plaster (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_plaster_shows_on_plaster_parts_alone() {
	a_variant_belongs_to("Plaster");
}

/// Material.Rubber (MaterialVariant.BaseMaterial): "Category Material this variant belongs to."
#[test]
fn a_variant_of_rubber_shows_on_rubber_parts_alone() {
	a_variant_belongs_to("Rubber");
}

/// Material.Asphalt (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_asphalt_part_shows_its_documented_maps() {
	shows_its_documented_maps("Asphalt", true);
}

/// Material.Basalt (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_basalt_part_shows_its_documented_maps() {
	shows_its_documented_maps("Basalt", true);
}

/// Material.Brick (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_brick_part_shows_its_documented_maps() {
	shows_its_documented_maps("Brick", true);
}

/// Material.Cardboard (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_cardboard_part_shows_its_documented_maps() {
	shows_its_documented_maps("Cardboard", true);
}

/// Material.Carpet (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_carpet_part_shows_its_documented_maps() {
	shows_its_documented_maps("Carpet", true);
}

/// Material.CeramicTiles (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_ceramic_tiles_part_shows_its_documented_maps() {
	shows_its_documented_maps("CeramicTiles", true);
}

/// Material.ClayRoofTiles (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_clay_roof_tiles_part_shows_its_documented_maps() {
	shows_its_documented_maps("ClayRoofTiles", true);
}

/// Material.Cobblestone (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_cobblestone_part_shows_its_documented_maps() {
	shows_its_documented_maps("Cobblestone", true);
}

/// Material.Concrete (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_concrete_part_shows_its_documented_maps() {
	shows_its_documented_maps("Concrete", true);
}

/// Material.CorrodedMetal (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_corroded_metal_part_shows_its_documented_maps() {
	shows_its_documented_maps("CorrodedMetal", true);
}

/// Material.CrackedLava (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_cracked_lava_part_shows_its_documented_maps() {
	shows_its_documented_maps("CrackedLava", true);
}

/// Material.DiamondPlate (2022 materials), G:parts/materials "Current Base".
#[test]
#[ignore = "known failing: docs vs older measurement (no ColorMap, which the guide lists), waiting for PARITY-100 OBJ-MATERIALS 1"]
fn a_2022_diamond_plate_part_shows_its_documented_maps() {
	shows_its_documented_maps("DiamondPlate", true);
}

/// Material.Fabric (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_fabric_part_shows_its_documented_maps() {
	shows_its_documented_maps("Fabric", true);
}

/// Material.Foil (2022 materials), G:parts/materials "Current Base".
#[test]
#[ignore = "known failing: docs vs older measurement (the Normal map alone, not the ColorMap, Metalness and Roughness the guide lists), waiting for PARITY-100 OBJ-MATERIALS 1"]
fn a_2022_foil_part_shows_its_documented_maps() {
	shows_its_documented_maps("Foil", true);
}

/// Material.Glacier (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_glacier_part_shows_its_documented_maps() {
	shows_its_documented_maps("Glacier", true);
}

/// Material.Glass (2022 materials), G:parts/materials "Current Base".
#[test]
#[ignore = "known failing: docs vs older measurement (its Normal map, which the guide lists, at a twentieth of its strength), waiting for PARITY-100 OBJ-MATERIALS 1"]
fn a_2022_glass_part_shows_its_documented_maps() {
	shows_its_documented_maps("Glass", true);
}

/// Material.Granite (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_granite_part_shows_its_documented_maps() {
	shows_its_documented_maps("Granite", true);
}

/// Material.Grass (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_grass_part_shows_its_documented_maps() {
	shows_its_documented_maps("Grass", true);
}

/// Material.Ground (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_ground_part_shows_its_documented_maps() {
	shows_its_documented_maps("Ground", true);
}

/// Material.Ice (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_ice_part_shows_its_documented_maps() {
	shows_its_documented_maps("Ice", true);
}

/// Material.LeafyGrass (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_leafy_grass_part_shows_its_documented_maps() {
	shows_its_documented_maps("LeafyGrass", true);
}

/// Material.Leather (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_leather_part_shows_its_documented_maps() {
	shows_its_documented_maps("Leather", true);
}

/// Material.Limestone (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_limestone_part_shows_its_documented_maps() {
	shows_its_documented_maps("Limestone", true);
}

/// Material.Marble (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_marble_part_shows_its_documented_maps() {
	shows_its_documented_maps("Marble", true);
}

/// Material.Metal (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_metal_part_shows_its_documented_maps() {
	shows_its_documented_maps("Metal", true);
}

/// Material.Mud (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_mud_part_shows_its_documented_maps() {
	shows_its_documented_maps("Mud", true);
}

/// Material.Pavement (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_pavement_part_shows_its_documented_maps() {
	shows_its_documented_maps("Pavement", true);
}

/// Material.Pebble (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_pebble_part_shows_its_documented_maps() {
	shows_its_documented_maps("Pebble", true);
}

/// Material.Plaster (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_plaster_part_shows_its_documented_maps() {
	shows_its_documented_maps("Plaster", true);
}

/// Material.Rock (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_rock_part_shows_its_documented_maps() {
	shows_its_documented_maps("Rock", true);
}

/// Material.RoofShingles (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_roof_shingles_part_shows_its_documented_maps() {
	shows_its_documented_maps("RoofShingles", true);
}

/// Material.Rubber (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_rubber_part_shows_its_documented_maps() {
	shows_its_documented_maps("Rubber", true);
}

/// Material.Salt (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_salt_part_shows_its_documented_maps() {
	shows_its_documented_maps("Salt", true);
}

/// Material.Sand (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_sand_part_shows_its_documented_maps() {
	shows_its_documented_maps("Sand", true);
}

/// Material.Sandstone (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_sandstone_part_shows_its_documented_maps() {
	shows_its_documented_maps("Sandstone", true);
}

/// Material.Slate (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_slate_part_shows_its_documented_maps() {
	shows_its_documented_maps("Slate", true);
}

/// Material.Snow (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_snow_part_shows_its_documented_maps() {
	shows_its_documented_maps("Snow", true);
}

/// Material.Wood (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_wood_part_shows_its_documented_maps() {
	shows_its_documented_maps("Wood", true);
}

/// Material.WoodPlanks (2022 materials), G:parts/materials "Current Base".
#[test]
fn a_2022_wood_planks_part_shows_its_documented_maps() {
	shows_its_documented_maps("WoodPlanks", true);
}

/// Material.Brick (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_brick_part_shows_its_documented_maps() {
	shows_its_documented_maps("Brick", false);
}

/// Material.Cobblestone (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_cobblestone_part_shows_its_documented_maps() {
	shows_its_documented_maps("Cobblestone", false);
}

/// Material.Concrete (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_concrete_part_shows_its_documented_maps() {
	shows_its_documented_maps("Concrete", false);
}

/// Material.CorrodedMetal (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_corroded_metal_part_shows_its_documented_maps() {
	shows_its_documented_maps("CorrodedMetal", false);
}

/// Material.DiamondPlate (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_diamond_plate_part_shows_its_documented_maps() {
	shows_its_documented_maps("DiamondPlate", false);
}

/// Material.Fabric (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_fabric_part_shows_its_documented_maps() {
	shows_its_documented_maps("Fabric", false);
}

/// Material.Foil (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_foil_part_shows_its_documented_maps() {
	shows_its_documented_maps("Foil", false);
}

/// Material.Glass (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
#[ignore = "known failing: docs vs older measurement (its Normal map, which the guide lists, at a tenth of its strength), waiting for PARITY-100 OBJ-MATERIALS 1"]
fn a_pre_2022_glass_part_shows_its_documented_maps() {
	shows_its_documented_maps("Glass", false);
}

/// Material.Granite (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_granite_part_shows_its_documented_maps() {
	shows_its_documented_maps("Granite", false);
}

/// Material.Grass (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_grass_part_shows_its_documented_maps() {
	shows_its_documented_maps("Grass", false);
}

/// Material.Ice (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_ice_part_shows_its_documented_maps() {
	shows_its_documented_maps("Ice", false);
}

/// Material.Marble (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_marble_part_shows_its_documented_maps() {
	shows_its_documented_maps("Marble", false);
}

/// Material.Metal (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_metal_part_shows_its_documented_maps() {
	shows_its_documented_maps("Metal", false);
}

/// Material.Pebble (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_pebble_part_shows_its_documented_maps() {
	shows_its_documented_maps("Pebble", false);
}

/// Material.Sand (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_sand_part_shows_its_documented_maps() {
	shows_its_documented_maps("Sand", false);
}

/// Material.Slate (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_slate_part_shows_its_documented_maps() {
	shows_its_documented_maps("Slate", false);
}

/// Material.Wood (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_wood_part_shows_its_documented_maps() {
	shows_its_documented_maps("Wood", false);
}

/// Material.WoodPlanks (pre-2022 materials), G:parts/materials "Pre-2022 Base".
#[test]
fn a_pre_2022_wood_planks_part_shows_its_documented_maps() {
	shows_its_documented_maps("WoodPlanks", false);
}

/// Material.Asphalt (pre-2022 materials).
#[test]
fn a_pre_2022_asphalt_part_shows_its_2022_maps() {
	shows_its_only_maps("Asphalt");
}

/// Material.Basalt (pre-2022 materials).
#[test]
fn a_pre_2022_basalt_part_shows_its_2022_maps() {
	shows_its_only_maps("Basalt");
}

/// Material.CrackedLava (pre-2022 materials).
#[test]
fn a_pre_2022_cracked_lava_part_shows_its_2022_maps() {
	shows_its_only_maps("CrackedLava");
}

/// Material.Glacier (pre-2022 materials).
#[test]
fn a_pre_2022_glacier_part_shows_its_2022_maps() {
	shows_its_only_maps("Glacier");
}

/// Material.Ground (pre-2022 materials).
#[test]
fn a_pre_2022_ground_part_shows_its_2022_maps() {
	shows_its_only_maps("Ground");
}

/// Material.LeafyGrass (pre-2022 materials).
#[test]
fn a_pre_2022_leafy_grass_part_shows_its_2022_maps() {
	shows_its_only_maps("LeafyGrass");
}

/// Material.Limestone (pre-2022 materials).
#[test]
fn a_pre_2022_limestone_part_shows_its_2022_maps() {
	shows_its_only_maps("Limestone");
}

/// Material.Mud (pre-2022 materials).
#[test]
fn a_pre_2022_mud_part_shows_its_2022_maps() {
	shows_its_only_maps("Mud");
}

/// Material.Pavement (pre-2022 materials).
#[test]
fn a_pre_2022_pavement_part_shows_its_2022_maps() {
	shows_its_only_maps("Pavement");
}

/// Material.Rock (pre-2022 materials).
#[test]
fn a_pre_2022_rock_part_shows_its_2022_maps() {
	shows_its_only_maps("Rock");
}

/// Material.Salt (pre-2022 materials).
#[test]
fn a_pre_2022_salt_part_shows_its_2022_maps() {
	shows_its_only_maps("Salt");
}

/// Material.Sandstone (pre-2022 materials).
#[test]
fn a_pre_2022_sandstone_part_shows_its_2022_maps() {
	shows_its_only_maps("Sandstone");
}

/// Material.Snow (pre-2022 materials).
#[test]
fn a_pre_2022_snow_part_shows_its_2022_maps() {
	shows_its_only_maps("Snow");
}

/// The shades across a 4 x 4 stud MeshPart of `name` facing the camera, `seconds` into play, its UVs laid out over the whole 0:1
/// space and its TextureID a ramp from black to white across them.
fn ramp(name: &str, use_2022: bool, seconds: f32) -> Vec<i32> {
	const RAMP: &str = "7000030";
	thread_local! {
		static BENCH: Rc<Bench> = {
			let ramp = image(|x, _| [(x * 17) as u8, (x * 17) as u8, (x * 17) as u8, 255]);
			let images = [("7000000".to_string(), flat([0, 0, 0, 255])), (RAMP.to_string(), ramp)];
			Rc::new(Bench::new(&images, &[("meshes/plate.mesh", super::vertex_colour_tests::quad_mesh([255; 4]))]))
		};
	}
	let bench = BENCH.with(Rc::clone);
	let mut place = Place::new().serving("Use2022MaterialsXml", use_2022);
	let size = Vector3::new(4.0, 4.0, 0.05);
	let plate = InstanceBuilder::new("MeshPart")
		.with_property("Size", size)
		.with_property("InitialSize", size)
		.with_property("MeshId", ContentId::from("rbxasset://meshes/plate.mesh"))
		.with_property("Material", Enum::from_u32(material(name)))
		.with_property("Anchored", true);
	place.dom.insert(place.workspace, map(plate, "TextureID", RAMP));
	let mut scene = place.scene(flat_light);
	scene.time = seconds;
	bench.picture(&scene, 0.0).row()
}

/// A ForceField shows every shade of its MeshPart's texture in its turn, the dark ones first: a window on the range, not the
/// texture at once. How long it takes and how wide the window is the docs leave open, and nothing here holds them to a number.
fn displays_its_textures_range(use_2022: bool) {
	// the ramp as a SmoothPlastic part shows it tells which shade lies where
	let shades = ramp("SmoothPlastic", use_2022, 0.0);
	let mut darkest_first: Vec<usize> = (0..shades.len()).collect();
	darkest_first.sort_by_key(|&column| shades[column]);
	let (darkest, lightest) = (darkest_first[0], darkest_first[shades.len() - 1]);
	assert!(shades[darkest] < 40 && shades[lightest] > 150, "the ramp: {shades:?}");

	// ten seconds, 20 pictures of each
	let pictures: Vec<Vec<i32>> = (0..200).map(|picture| ramp("ForceField", use_2022, picture as f32 / 20.0)).collect();
	let least: Vec<i32> = (0..shades.len()).map(|column| pictures.iter().map(|picture| picture[column]).min().unwrap()).collect();
	let shown = |picture: usize, column: usize| pictures[picture][column] > least[column] + 60;
	let first = |column: usize| (0..pictures.len()).find(|&picture| shown(picture, column)).unwrap_or_else(|| panic!("shade {} never shows", shades[column]));
	for pair in darkest_first.windows(2) {
		// (a picture's leeway: neighbours may be one shade as drawn)
		assert!(first(pair[0]) <= first(pair[1]) + 1, "shade {} shows at picture {}, before the darker {} at {}", shades[pair[1]], first(pair[1]), shades[pair[0]], first(pair[0]));
	}
	assert!(!shown(first(darkest), lightest) && !shown(first(lightest), darkest), "the darkest and the lightest show at once");
}

/// Material.ForceField (2022 materials), https://create.roblox.com/docs/reference/engine/enums/Material: "The MeshPart must also have
/// a texture applied to its TextureID, and that texture image must have a wide value range since the material displays the range
/// from dark/black to light/white values."
#[test]
fn a_2022_forcefield_displays_its_textures_range_from_dark_to_light() {
	displays_its_textures_range(true);
}

/// Material.ForceField (pre-2022 materials), https://create.roblox.com/docs/reference/engine/enums/Material: "that texture image must
/// have a wide value range since the material displays the range from dark/black to light/white values."
#[test]
fn a_pre_2022_forcefield_displays_its_textures_range_from_dark_to_light() {
	displays_its_textures_range(false);
}

mod mapped_reflections;
mod mirror_scope;
