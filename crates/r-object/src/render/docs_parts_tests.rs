//! What Roblox's documentation states about how parts look: their shape, size, colour, transparency and surfaces.
//! The pages are those of create.roblox.com/docs, from github.com/Roblox/creator-docs at 998990ac. Each test quotes the
//! sentence its expected picture comes from.

use glam::{Affine3A, Quat, Vec3};
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{BrickColor, Color3, ContentId, Enum, Ref, Vector3};

use super::camera::CameraSpec;
use super::documented_tests::{Studio, daylight, lit};
use super::{Background, ViewRequest};
use crate::scene::build::{ModelBuilder, PartSpec, cframe};
use crate::scene::extract::extract;
use crate::scene::{Environment, Scene};

pub(super) const SIDE: usize = 96;
/// Pixels a stud, in a view 6 studs across from 100 studs away (nearly parallel rays)
pub(super) const STUD: f32 = 16.0;

/// A picture of the origin from 100 studs away, the world's Y up in it.
#[doc(hidden)]
pub struct Shot(pub Vec<u8>);

impl Shot {
	/// The colour `right` and `up` studs from the picture's middle.
	pub fn at(&self, right: f32, up: f32) -> [i32; 3] {
		let (x, y) = ((SIDE as f32 * 0.5 + right * STUD) as usize, (SIDE as f32 * 0.5 - up * STUD) as usize);
		self.pixel(x.min(SIDE - 1), y.min(SIDE - 1))
	}

	pub fn pixel(&self, x: usize, y: usize) -> [i32; 3] {
		let at = (y * SIDE + x) * 4;
		std::array::from_fn(|channel| self.0[at + channel] as i32)
	}

	/// The background, past the corner of anything up to 5 studs wide.
	pub fn behind(&self) -> [i32; 3] {
		self.pixel(1, 1)
	}

	/// Whether an ellipse this wide and tall is what shows round the middle.
	pub fn is_ellipse(&self, across: f32, tall: f32) -> bool {
		(0..32).map(|step| (step as f32 * std::f32::consts::TAU / 32.0).sin_cos()).all(|(sin, cos)| {
			let shown = |reach: f32| self.drawn(cos * across * 0.5 * reach, sin * tall * 0.5 * reach);
			shown(0.5) && shown(0.9) && !shown(1.12)
		})
	}

	/// Whether anything brighter than the black background shows there.
	pub fn drawn(&self, right: f32, up: f32) -> bool {
		self.at(right, up).iter().sum::<i32>() > 30
	}

	fn shown(&self) -> Vec<(usize, usize)> {
		(0..SIDE * SIDE).map(|index| (index % SIDE, index / SIDE)).filter(|&(x, y)| self.pixel(x, y).iter().sum::<i32>() > 30).collect()
	}

	/// How many square studs of the picture something covers.
	pub fn area(&self) -> f32 {
		self.shown().len() as f32 / (STUD * STUD)
	}

	/// How wide and tall what shows is, in studs.
	pub fn extent(&self) -> (f32, f32) {
		let shown = self.shown();
		let across = |axis: fn(&(usize, usize)) -> usize| shown.iter().map(axis).max().map_or(0, |max| max + 1 - shown.iter().map(axis).min().unwrap()) as f32 / STUD;
		(across(|at| at.0), across(|at| at.1))
	}

	/// How far any channel of any pixel is from `other`'s.
	pub fn furthest(&self, other: &Shot) -> i32 {
		self.0.iter().zip(&other.0).map(|(a, b)| (*a as i32 - *b as i32).abs()).max().unwrap_or(0)
	}
}

#[doc(hidden)]
pub fn view(from: Vec3, background: f32) -> ViewRequest {
	let fov = 2.0 * (SIDE as f32 / STUD * 0.5 / 100.0).atan().to_degrees();
	ViewRequest { width: SIDE as u32, height: SIDE as u32, camera: CameraSpec::LookAt { eye: (from * 100.0).to_array(), target: [0.0; 3], fov }, background: Background::Color([background; 3]), bloom: false, ..Default::default() }
}

#[doc(hidden)]
pub fn shoot(studio: &Studio, scene: &Scene, request: &ViewRequest) -> Shot {
	let (images, _) = studio.renderer.render(scene, std::slice::from_ref(request)).unwrap();
	Shot(images[0].rgba.clone())
}

/// [`look`] from 2000 studs away, where a near side looks no larger than a far one.
pub(super) fn outline(studio: &Studio, model: ModelBuilder, from: Vec3) -> Shot {
	let fov = 2.0 * (SIDE as f32 / STUD * 0.5 / 2000.0).atan().to_degrees();
	shoot(studio, &lit(model, daylight), &ViewRequest { camera: CameraSpec::LookAt { eye: (from * 2000.0).to_array(), target: [0.0; 3], fov }, ..view(from, 0.0) })
}

/// `model` in flat light, seen from `from` over black.
#[doc(hidden)]
pub fn look(studio: &Studio, model: ModelBuilder, from: Vec3) -> Shot {
	shoot(studio, &lit(model, daylight), &view(from, 0.0))
}

/// The side a part's front face (-Z) is seen from; the world's +X is at the left there.
#[doc(hidden)]
pub const FRONT: Vec3 = Vec3::NEG_Z;
/// The directions of the faces, in the order of NormalId: right, top, back, left, bottom, front
#[doc(hidden)]
pub const FACES: [Vec3; 6] = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z];

/// A white 4-stud part with what `change` makes of it.
#[doc(hidden)]
pub fn one(change: impl FnOnce(&mut PartSpec)) -> ModelBuilder {
	let mut spec = PartSpec { name: "Body".into(), size: Vec3::splat(4.0), color: [255; 3], ..Default::default() };
	change(&mut spec);
	let mut model = ModelBuilder::new("Docs");
	model.part(&spec);
	model
}

/// The part `one` made.
#[doc(hidden)]
pub fn body(model: &ModelBuilder) -> Ref {
	model.dom.get_by_ref(model.model).unwrap().children()[0]
}

/// A 4-stud SmoothPlastic Part that holds only these properties besides.
fn bare(change: impl FnOnce(InstanceBuilder) -> InstanceBuilder) -> ModelBuilder {
	let mut model = ModelBuilder::new("Docs");
	let root = model.model;
	let part = InstanceBuilder::new("Part").with_property("CFrame", cframe(Affine3A::IDENTITY)).with_property("Size", Vector3::new(4.0, 4.0, 4.0)).with_property("Material", Enum::from_u32(272));
	model.child(root, change(part));
	model
}

/// A skybox of one colour, reflected in full.
#[doc(hidden)]
pub fn under_sky(studio: &Studio, scene: &mut Scene, color: [u8; 3]) {
	let image = studio.flat(&format!("sky-{}-{}-{}.dds", color[0], color[1], color[2]), [color[0], color[1], color[2], 255]);
	under_skybox(&mut scene.environment, &image);
}

#[doc(hidden)]
pub fn under_skybox(environment: &mut Environment, image: &ContentId) {
	environment.sky = Some(crate::scene::environment::Sky { skybox: std::array::from_fn(|_| image.as_str().to_string()), celestial_bodies_shown: false, star_count: 0, ..Default::default() });
	environment.environment_specular_scale = 1.0;
}

/// BasePart.Color: "The Color property determines the color of a part."
#[test]
fn a_parts_color_is_its_colour() {
	let studio = Studio::without_an_install("part-color");
	for (color, strongest) in [([255, 40, 40], 0), ([40, 255, 40], 1), ([40, 40, 255], 2)] {
		let shown = look(&studio, one(|part| part.color = color), FRONT).at(0.0, 0.0);
		for other in (0..3).filter(|&other| other != strongest) {
			assert!(shown[strongest] > shown[other] + 60, "{color:?} shows as {shown:?}");
		}
	}
}

/// BasePart.BrickColor: "This property determines the color of a part." A part that holds only a BrickColor has the colour the
/// palette's table gives it (reference/engine/datatypes/BrickColor): Bright red 196, 40, 28; Bright blue 13, 105, 172.
#[test]
fn a_parts_brick_color_is_its_colour() {
	let studio = Studio::without_an_install("part-brick-color");
	for (brick, rgb) in [(21u16, [196u8, 40, 28]), (23, [13, 105, 172])] {
		let named = look(&studio, bare(|part| part.with_property("BrickColor", BrickColor::from_number(brick).unwrap())), FRONT);
		let plain = look(&studio, one(|part| part.color = rgb), FRONT);
		assert!(named.furthest(&plain) <= 1, "BrickColor {brick}: {:?} against {:?}", named.at(0.0, 0.0), plain.at(0.0, 0.0));
	}
}

/// G:parts/index: "While a part is gray by default, you can change it to any color through the following methods."
#[test]
fn a_part_is_grey_until_coloured() {
	let studio = Studio::without_an_install("part-default-grey");
	let plain = look(&studio, bare(|part| part), FRONT).at(0.0, 0.0);
	let black = look(&studio, one(|part| part.color = [0; 3]), FRONT).at(0.0, 0.0);
	let white = look(&studio, one(|_| ()), FRONT).at(0.0, 0.0);
	assert!(plain.iter().max().unwrap() - plain.iter().min().unwrap() <= 6, "no hue: {plain:?}");
	assert!(plain[0] > black[0] + 30 && plain[0] < white[0] - 30, "between black {black:?} and white {white:?}: {plain:?}");
	let coloured = look(&studio, bare(|part| part.with_property("Color", Color3::new(0.0, 0.0, 1.0))), FRONT).at(0.0, 0.0);
	assert!(coloured[2] > coloured[0] + 60, "{coloured:?}");
}

/// BasePart.Color and BasePart.BrickColor: "Other visual properties of a part are determined by Transparency and Reflectance": a part's
/// colour changes neither how much of what is behind it shows nor, at full Reflectance, its picture.
#[test]
fn a_parts_colour_leaves_its_transparency_and_reflectance() {
	let studio = Studio::without_an_install("part-other-visuals");
	for bricks in [false, true] {
		let painted = |red: bool, property: &str, value: f32| {
			bare(|part| {
				let part = part.with_property(property, value);
				match (bricks, red) {
					(false, true) => part.with_property("Color", Color3::new(1.0, 0.0, 0.0)),
					(false, false) => part.with_property("Color", Color3::new(0.0, 0.0, 1.0)),
					(true, true) => part.with_property("BrickColor", BrickColor::from_number(21).unwrap()),
					(true, false) => part.with_property("BrickColor", BrickColor::from_number(23).unwrap()),
				}
			})
		};
		let through = |red: bool| {
			let over = |background: f32| shoot(&studio, &lit(painted(red, "Transparency", 0.5), |_| {}), &view(FRONT, background)).at(0.0, 0.0);
			let (white, black) = (over(1.0), over(0.0));
			std::array::from_fn::<i32, 3, _>(|channel| white[channel] - black[channel])
		};
		let (red, blue) = (through(true), through(false));
		assert!(red[0] > 60 && red == blue, "a white wall behind shows alike through red {red:?} and blue {blue:?}");
		let mirror = |red: bool| {
			let mut scene = lit(painted(red, "Reflectance", 1.0), daylight);
			under_sky(&studio, &mut scene, [200; 3]);
			shoot(&studio, &scene, &view(FRONT, 0.0)).at(0.0, 0.0)
		};
		let (red, blue) = (mirror(true), mirror(false));
		assert!(red[0] > 60 && (0..3).all(|channel| (red[channel] - blue[channel]).abs() <= 2), "a full mirror shows no colour of its own: {red:?} and {blue:?}");
	}
}

/// BasePart.Reflectance: "The Reflectance property determines how much a part reflects the sky. A value of 0 indicates the part is not
/// reflective at all"
#[test]
fn reflectance_is_how_much_of_the_sky_a_part_reflects() {
	let studio = Studio::without_an_install("part-reflectance");
	// what a red sky adds to a blue part, over the same part under a black sky
	let reflected = |reflectance: f32| {
		let shown = |sky: [u8; 3]| {
			let mut scene = lit(one(|part| (part.color, part.reflectance) = ([0, 0, 255], reflectance)), daylight);
			under_sky(&studio, &mut scene, sky);
			scene.environment.environment_specular_scale = 0.0;
			shoot(&studio, &scene, &view(FRONT, 0.0)).at(0.0, 0.0)[0]
		};
		shown([220, 0, 0]) - shown([0, 0, 0])
	};
	let shares: Vec<i32> = [0.0, 0.25, 0.5, 0.75, 1.0].map(reflected).to_vec();
	assert!(shares[0] <= 1, "none at 0: {shares:?}");
	assert!(shares.windows(2).all(|pair| pair[1] > pair[0] + 5), "more the higher it is: {shares:?}");
}

/// BasePart.Reflectance: "Reflectance may or may not be ignored depending on the Material of the part." Which materials ignore it is
/// Studio's own, in Edit mode (studio-public-api 3d-surface/reflectance-materials-2022/2026-12-20-072508-9c57aa and
/// 3d-surface/reflectance-materials-pre-2022/2026-12-20-072757-8b5637, blocks at 0 and 0.5: materials::NO_REFLECTANCE). Under a red sky a
/// SmoothPlastic part at 0.5 turns red, and a Brick one looks as it does at 0.
#[test]
fn a_parts_material_decides_whether_its_reflectance_shows() {
	let studio = Studio::without_an_install("part-material-reflectance");
	let shown = |material: u32, reflectance: f32| {
		let mut scene = lit(one(|part| (part.color, part.material, part.reflectance) = ([0, 0, 255], material, reflectance)), daylight);
		under_sky(&studio, &mut scene, [220, 0, 0]);
		scene.environment.environment_specular_scale = 0.0;
		shoot(&studio, &scene, &view(FRONT, 0.0)).at(0.0, 0.0)
	};
	let (smooth_plastic, brick) = (272, 848);
	let (bare, mirror) = (shown(smooth_plastic, 0.0), shown(smooth_plastic, 0.5));
	assert!(mirror[0] > bare[0] + 10, "SmoothPlastic shows its Reflectance: {bare:?} at 0, {mirror:?} at 0.5");
	assert_eq!(shown(brick, 0.5), shown(brick, 0.0), "Brick ignores it");
}

/// BasePart.Reflectance, its summary: "Determines how much a part reflects the skybox." At 1 a part shows the skybox's own colour.
#[test]
fn a_full_mirror_shows_the_skybox() {
	let studio = Studio::without_an_install("part-mirror");
	let shown = |sky: [u8; 3]| {
		let mut scene = lit(one(|part| part.reflectance = 1.0), daylight);
		under_sky(&studio, &mut scene, sky);
		shoot(&studio, &scene, &view(FRONT, 0.0)).at(0.0, 0.0)
	};
	let (red, green) = (shown([220, 0, 0]), shown([0, 220, 0]));
	assert!(red[0] > 80 && red[1] < red[0] / 3, "a red skybox: {red:?}");
	assert!(green[1] > 80 && green[0] < green[1] / 3, "a green skybox: {green:?}");
}

/// BasePart.Size: "Determines the dimensions of a part (length, height, width)."
#[test]
fn a_parts_size_is_its_dimensions() {
	let studio = Studio::without_an_install("part-size");
	// (from above Z runs across the picture)
	for (from, across, tall) in [(FRONT, 1.0, 2.0), (Vec3::X, 4.0, 2.0), (Vec3::Y, 4.0, 1.0)] {
		let seen = look(&studio, one(|part| part.size = Vec3::new(1.0, 2.0, 4.0)), from).extent();
		assert!((seen.0 - across).abs() < 0.14 && (seen.1 - tall).abs() < 0.14, "from {from}: {seen:?}");
	}
}

/// BasePart.Size: "By BlockMesh to partially determine the rendered rectangular prism." The prism is the part's Size times the mesh's
/// Scale: the same Scale on a larger part draws a larger one.
#[test]
fn a_block_meshs_prism_goes_by_the_parts_size() {
	let studio = Studio::without_an_install("block-mesh-size");
	for (size, scale) in [(2.0f32, 1.0f32), (4.0, 1.0), (4.0, 0.5)] {
		let mut model = one(|part| part.size = Vec3::splat(size));
		let part = body(&model);
		model.child(part, InstanceBuilder::new("BlockMesh").with_property("Scale", Vector3::new(scale, 1.0, 1.0)));
		let seen = look(&studio, model, FRONT).extent();
		assert!((seen.0 - size * scale).abs() < 0.14 && (seen.1 - size).abs() < 0.14, "Size {size}, Scale {scale}: {seen:?}");
	}
}

/// BasePart.Size: "By SpecialMesh for certain MeshTypes to determine the size of the rendered mesh." A Brick, a Wedge and a Sphere
/// take it; a FileMesh keeps its file's own size (the Scale page: "relative to the original dimensions of the mesh").
#[test]
fn some_special_meshes_take_the_parts_size() {
	let studio = Studio::without_an_install("special-mesh-size");
	let quad = studio.file("quad.mesh", &super::vertex_colour_tests::quad_mesh([255; 4]));
	let seen = |mesh_type: u32, size: f32| {
		let mut model = one(|part| part.size = Vec3::splat(size));
		let part = body(&model);
		model.child(part, InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(mesh_type)).with_property("MeshId", quad.clone()));
		look(&studio, model, FRONT).extent().0
	};
	for mesh_type in [6, 2, 3] {
		assert!((seen(mesh_type, 2.0) - 2.0).abs() < 0.14 && (seen(mesh_type, 5.0) - 5.0).abs() < 0.14, "MeshType {mesh_type}: {} and {}", seen(mesh_type, 2.0), seen(mesh_type, 5.0));
	}
	assert!((seen(5, 2.0) - 4.0).abs() < 0.14 && (seen(5, 5.0) - 4.0).abs() < 0.14, "a 4-stud file mesh: {} and {}", seen(5, 2.0), seen(5, 5.0));
}

/// BasePart.CFrame: "The CFrame property determines both the position and orientation of the BasePart in the world."
#[test]
fn a_parts_cframe_places_and_turns_it() {
	let studio = Studio::without_an_install("part-cframe");
	let moved = look(&studio, one(|part| (part.size, part.cframe) = (Vec3::ONE, Affine3A::from_translation(Vec3::new(-1.5, 2.0, 0.0)))), FRONT);
	assert!(moved.drawn(1.5, 2.0) && !moved.drawn(0.0, 0.0) && (moved.area() - 1.0).abs() < 0.15, "{}", moved.area());
	let upright = look(&studio, one(|part| (part.size, part.cframe) = (Vec3::new(4.0, 1.0, 1.0), Affine3A::from_rotation_z(std::f32::consts::FRAC_PI_2))), FRONT);
	assert!(upright.drawn(0.0, 1.8) && upright.drawn(0.0, -1.8) && !upright.drawn(1.0, 0.0), "a quarter turn stands a bar upright");
	// an eighth about Z raises the +X end, at the picture's left
	let leaning = look(&studio, one(|part| (part.size, part.cframe) = (Vec3::new(4.0, 0.5, 1.0), Affine3A::from_quat(Quat::from_rotation_z(std::f32::consts::FRAC_PI_4)))), FRONT);
	assert!(leaning.drawn(-1.2, 1.2) && leaning.drawn(1.2, -1.2) && !leaning.drawn(1.2, 1.2));
}

/// BasePart.Transparency: "The Transparency property controls the visibility of a part on a scale of 0 to 1 where 0 is completely visible
/// (opaque) and 1 is completely invisible (not rendered at all)."
#[test]
fn transparency_runs_from_opaque_to_invisible() {
	let studio = Studio::without_an_install("part-transparency");
	// a black part before white: what shows through it
	let shot = |transparency: f32| shoot(&studio, &lit(one(|part| (part.color, part.transparency) = ([0; 3], transparency)), |_| {}), &view(FRONT, 1.0));
	let shown: Vec<i32> = [0.0, 0.25, 0.5, 0.75, 1.0].map(|transparency| shot(transparency).at(0.0, 0.0)[0]).to_vec();
	assert!(shown[0] < 5 && shown[4] == shot(1.0).behind()[0], "{shown:?}");
	assert!(shown.windows(2).all(|pair| pair[1] > pair[0] + 20), "{shown:?}");
}

/// BasePart.Transparency: "While fully transparent parts are not rendered at all, partially transparent objects have some significant
/// rendering costs." The scene holds nothing to draw at 1, the part still at 0.95.
#[test]
fn a_fully_transparent_part_is_not_rendered_at_all() {
	let drawn = |transparency: f32| extract(&one(|part| part.transparency = transparency).into_document()).parts.len();
	assert_eq!([0.5, 0.95, 1.0].map(drawn), [1, 1, 0]);
}

/// G:parts/index: "Transparency sets a part's visibility to any value between the default value of 0 (fully visible) and 1 (fully
/// transparent)."
#[test]
fn a_part_is_fully_visible_by_default() {
	let studio = Studio::without_an_install("part-default-transparency");
	let shown = |transparency: Option<f32>, background: f32| {
		let model = bare(|part| match transparency {
			Some(transparency) => part.with_property("Transparency", transparency),
			None => part,
		});
		shoot(&studio, &lit(model, daylight), &view(FRONT, background))
	};
	assert_eq!(shown(None, 0.0).furthest(&shown(Some(0.0), 0.0)), 0);
	assert_eq!(shown(None, 0.0).at(0.0, 0.0), shown(None, 1.0).at(0.0, 0.0), "nothing behind it shows");
	assert_eq!(shown(Some(1.0), 0.0).area(), 0.0);
}

/// BasePart.LocalTransparencyModifier: "It does not replicate from client to server and is useful for when a part should not render for a
/// specific client, such as how the player does not see their character's body parts when they zoom into first person mode": at 1 nothing
/// of an opaque part renders. (Whether it replicates is not a picture, and is not checked here.)
#[test]
fn a_part_hidden_for_this_client_does_not_render() {
	let studio = Studio::without_an_install("part-hidden");
	let shown = |modifier: f32| look(&studio, bare(|part| part.with_property("LocalTransparencyModifier", modifier)), FRONT).area();
	assert!(shown(0.0) > 15.0);
	assert_eq!(shown(1.0), 0.0);
}

/// BasePart.CastShadow: "Determines whether or not a part casts a shadow."
#[test]
fn cast_shadow_is_whether_a_part_casts_one() {
	let studio = Studio::without_an_install("part-shadow");
	let floor = |cast: bool| {
		let mut model = ModelBuilder::new("Docs");
		model.part(&PartSpec { name: "Floor".into(), size: Vec3::new(40.0, 1.0, 40.0), cframe: Affine3A::from_translation(Vec3::NEG_Y * 0.5), color: [255; 3], ..Default::default() });
		model.part(&PartSpec { name: "Post".into(), size: Vec3::new(1.0, 12.0, 1.0), cframe: Affine3A::from_translation(Vec3::Y * 6.0), color: [255; 3], cast_shadow: cast, ..Default::default() });
		let scene = lit(model, |environment| {
			(environment.clock_time, environment.geographic_latitude, environment.brightness, environment.global_shadows) = (9.0, 30.0, 2.0, true);
			environment.ambient = Vec3::splat(0.2);
		});
		shoot(&studio, &scene, &view(Vec3::Y, 0.0))
	};
	let (with, without) = (floor(true), floor(false));
	let darker = (0..SIDE * SIDE).filter(|index| with.0[index * 4] as i32 + 30 < without.0[index * 4] as i32).count();
	assert!(darker > 2 * (STUD * STUD) as usize / 2, "{darker} pixels of shadow");
	let brightest = *without.0.iter().step_by(4).max().unwrap() as i32;
	let shaded = (0..SIDE * SIDE).filter(|index| (without.0[index * 4] as i32) < brightest - 60).count();
	assert!(shaded < 4, "none without it: {shaded} pixels");
}

/// How much of a 4-stud square a shape covers from the front, back, right, left and above.
fn covers(studio: &Studio, shape: u32) -> [f32; 5] {
	[FRONT, Vec3::Z, Vec3::X, Vec3::NEG_X, Vec3::Y].map(|from| outline(studio, one(|part| part.shape = Some(shape)), from).area() / 16.0)
}

fn near(seen: [f32; 5], expected: [f32; 5]) -> bool {
	seen.iter().zip(expected).all(|(seen, expected)| (seen - expected).abs() < 0.05)
}

/// Part.Shape: "The Shape property sets the overall shape of the object to one of a predetermined list of built-in shapes." Each of the
/// five shapes has outlines of its own.
#[test]
fn a_parts_shape_is_one_of_five() {
	let studio = Studio::without_an_install("part-shapes");
	let outlines: Vec<[i32; 5]> = (0..5).map(|shape| covers(&studio, shape).map(|share| (share * 10.0).round() as i32)).collect();
	for (index, outline) in outlines.iter().enumerate() {
		assert!(!outlines[..index].contains(outline), "shape {index} looks as another does: {outlines:?}");
	}
}

/// Enum.PartType.Ball: "A spherical shape."
#[test]
fn a_ball_is_a_sphere() {
	let seen = covers(&Studio::without_an_install("shape-ball"), 0);
	assert!(near(seen, [std::f32::consts::FRAC_PI_4; 5]), "{seen:?}");
}

/// Enum.PartType.Block: "A block shape."
#[test]
fn a_block_is_a_rectangular_prism() {
	let seen = covers(&Studio::without_an_install("shape-block"), 1);
	assert!(near(seen, [1.0; 5]), "{seen:?}");
}

/// Enum.PartType.Cylinder: "A cylinder shape oriented along the X axis."
#[test]
fn a_cylinder_lies_along_x() {
	let round = std::f32::consts::FRAC_PI_4;
	let seen = covers(&Studio::without_an_install("shape-cylinder"), 2);
	assert!(near(seen, [1.0, 1.0, round, round, 1.0]), "{seen:?}");
}

/// Enum.PartType.Wedge: "A wedge shape with a slope on one side." The slope's outline shows from the two sides it runs between.
#[test]
fn a_wedge_slopes_on_one_side() {
	let seen = covers(&Studio::without_an_install("shape-wedge"), 3);
	assert!(near(seen, [1.0, 1.0, 0.5, 0.5, 1.0]), "{seen:?}");
}

/// Enum.PartType.CornerWedge: "A wedge shape with slopes on two sides."
#[test]
fn a_corner_wedge_slopes_on_two_sides() {
	let seen = covers(&Studio::without_an_install("shape-corner-wedge"), 4);
	assert!(near(seen, [0.5, 0.5, 0.5, 0.5, 1.0]), "{seen:?}");
}

/// A truss 8 studs tall with a black board down its middle, so only the near face's beams show, white.
fn truss(studio: &Studio, style: u32, from: Vec3) -> Shot {
	let mut model = ModelBuilder::new("Docs");
	let truss = model.part(&PartSpec { class: "TrussPart", name: "Truss".into(), size: Vec3::new(2.0, 8.0, 2.0), color: [255; 3], ..Default::default() });
	model.set(truss, "Style", Enum::from_u32(style));
	let board = Vec3::select(from.abs().cmpgt(Vec3::splat(0.5)), Vec3::splat(0.05), Vec3::new(1.9, 7.9, 1.9));
	model.part(&PartSpec { name: "Board".into(), size: board, color: [0; 3], ..Default::default() });
	look(studio, model, from)
}

/// Which way the support of the near face's opening from `y` to `y + 2` studs runs: 1 up to the right, -1 down to the right, 0 none.
fn support(shot: &Shot, y: f32) -> i32 {
	let rising = shot.drawn(-0.4, y + 0.6) && shot.drawn(0.4, y + 1.4);
	let falling = shot.drawn(-0.4, y + 1.4) && shot.drawn(0.4, y + 0.6);
	i32::from(rising) - i32::from(falling)
}

/// TrussPart.Style: "Sets what the truss looks like"
#[test]
fn a_trusss_style_is_its_look() {
	let studio = Studio::without_an_install("truss-style");
	let looks: Vec<Shot> = (0..3).map(|style| truss(&studio, style, Vec3::X)).collect();
	for (a, b) in [(0, 1), (0, 2), (1, 2)] {
		assert!(looks[a].furthest(&looks[b]) > 60, "styles {a} and {b} look alike");
	}
}

/// Enum.Style.AlternatingSupports: "Truss beams contain alternating supports."
#[test]
fn a_trusss_supports_alternate() {
	let studio = Studio::without_an_install("truss-alternating");
	for from in [FRONT, Vec3::X] {
		let shot = truss(&studio, 0, from);
		// the view holds the openings from -2 to 0 and 0 to 2 studs whole
		let (lower, upper) = (support(&shot, -2.0), support(&shot, 0.0));
		assert!(lower != 0 && lower == -upper, "from {from}: {lower} then {upper}");
	}
}

/// Enum.Style.NoSupports: "Truss beams do not contain supports."
#[test]
fn a_truss_without_supports_is_open() {
	let studio = Studio::without_an_install("truss-open");
	for from in [FRONT, Vec3::X] {
		let shot = truss(&studio, 2, from);
		for y in [-2.0, 0.0] {
			for (right, up) in [(0.0, 1.0), (-0.4, 0.6), (0.4, 0.6), (-0.4, 1.4), (0.4, 1.4)] {
				assert!(!shot.drawn(right, y + up), "from {from}: something at {right}, {}", y + up);
			}
		}
		assert!(shot.drawn(0.9, 1.0) && shot.drawn(-0.9, 1.0), "its posts stand");
	}
}

/// TrussPart: "This part type has significantly more restrictive size limitations than other parts; it must be 2*2*n studs where n is a
/// multiple of 2 with a maximum of 512."
#[test]
fn a_truss_is_two_by_two_by_an_even_length() {
	for size in [Vec3::new(2.0, 6.0, 2.0), Vec3::new(3.0, 5.3, 1.0), Vec3::new(9.0, 2.0, 2.0), Vec3::new(1.0, 1.0, 1.5), Vec3::new(2.0, 700.0, 2.0), Vec3::new(2.0, 2.0, 2048.0)] {
		let drawn = extract(&one(|part| (part.class, part.size) = ("TrussPart", size)).into_document()).parts[0].size;
		let mut sides = drawn.to_array();
		sides.sort_by(f32::total_cmp);
		assert!(sides[0] == 2.0 && sides[1] == 2.0 && sides[2] % 2.0 == 0.0 && sides[2] <= 512.0, "{size} draws {drawn}");
	}
}

/// TrussPart: "consider setting the Transparency of the TrussPart to 1 to make it invisible"
#[test]
fn a_fully_transparent_truss_is_invisible() {
	let studio = Studio::without_an_install("truss-invisible");
	let shown = |transparency: f32| look(&studio, one(|part| (part.class, part.size, part.transparency) = ("TrussPart", Vec3::new(2.0, 4.0, 2.0), transparency)), FRONT).area();
	assert!(shown(0.0) > 2.0);
	assert_eq!(shown(1.0), 0.0);
}

/// G:parts/index: "For example, parts will appear to glow if they are set to the Neon material." How far past its edge follows the picture's size:
/// in a picture 196 x 236 pixels large our own automation tool's recording (studio-automation sim-53d9d2c, the board's side set `neon-tiny`,
/// neon-dark-192) reads blue 181, 16, 12, 9, 6, 4, 3 and 2 of 255 at the first to the eighth pixel past this block's edge. Before, the glow of so small a
/// picture was drawn as wide as a larger one's: 219, 159, 135, 108, 81, 55, 34 and 18.
#[test]
fn a_neon_part_glows() {
	let studio = Studio::without_an_install("part-neon");
	let (width, height) = (196u32, 236u32);
	let fov = 2.0 * (height as f32 / STUD * 0.5 / 100.0).atan().to_degrees();
	// the colour `right` studs from the picture's middle
	let dark = |material: u32| {
		let scene = lit(one(|part| (part.size, part.color, part.material) = (Vec3::splat(2.0), [0, 170, 255], material)), |_| {});
		let camera = CameraSpec::LookAt { eye: (FRONT * 100.0).to_array(), target: [0.0; 3], fov };
		let (images, _) = studio.renderer.render(&scene, &[ViewRequest { width, height, camera, bloom: true, ..view(FRONT, 0.0) }]).unwrap();
		let rgba = images[0].rgba.clone();
		move |right: f32| -> [i32; 3] { std::array::from_fn(|channel| i32::from(rgba[((height / 2 * width + width / 2) as usize + (right * STUD) as usize) * 4 + channel])) }
	};
	let (neon, plain) = (dark(288), dark(272));
	// (a black background: the night sky's stars may still show somewhere in so large a picture, never on the block)
	assert!(plain(0.0).iter().sum::<i32>() <= 30 && plain(1.15).iter().sum::<i32>() <= 30, "no light falls on it: {:?} {:?}", plain(0.0), plain(1.15));
	assert!(neon(0.0)[2] > 150, "it shines in the dark: {:?}", neon(0.0));
	// past its edge the picture is lit too, at the third pixel by 12 of 255 in blue in the recording
	assert!(neon(1.15)[2] > 8, "and lights the picture round it: {:?}", neon(1.15));
	assert!(neon(1.15)[2] <= 20, "by no more than the recording's 12, give or take 8: {:?}", neon(1.15));
}

/// A Plastic block with this surface type on one face, seen from `from`.
fn surfaced(studio: &Studio, property: &str, surface: u32, from: Vec3) -> Shot {
	let mut model = one(|part| part.material = 256);
	let part = body(&model);
	model.set(part, property, Enum::from_u32(surface));
	look(studio, model, from)
}

fn yellow([red, green, blue]: [i32; 3]) -> bool {
	red > 30 && (red - green).abs() <= red / 10 && blue < red / 4
}

/// That the surface `property` sets is the face `face` (in NormalId order): a hinge set there shows in the middle of that face alone.
fn surface_is_on(property: &str, face: usize) {
	let studio = Studio::without_an_install(&format!("surface-{property}"));
	for (index, from) in FACES.into_iter().enumerate() {
		let middle = surfaced(&studio, property, 6, from).at(0.0, 0.0);
		assert_eq!(yellow(middle), index == face, "{property}: from {from} the middle is {middle:?}");
	}
}

/// BasePart.TopSurface: "The TopSurface property determines the type of surface used for the positive Y direction of a part."
#[test]
fn the_top_surface_is_the_positive_y_face() {
	surface_is_on("TopSurface", 1);
}

/// BasePart.BottomSurface: "The BottomSurface property determines the type of surface used for the negative Y direction of a part."
#[test]
fn the_bottom_surface_is_the_negative_y_face() {
	surface_is_on("BottomSurface", 4);
}

/// BasePart.FrontSurface: "Determines the type of surface for the front face of a part."
#[test]
fn the_front_surface_is_the_front_face() {
	surface_is_on("FrontSurface", 5);
}

/// BasePart.BackSurface: "Determines the type of surface for the back face of a part."
#[test]
fn the_back_surface_is_the_back_face() {
	surface_is_on("BackSurface", 2);
}

/// BasePart.LeftSurface: "Determines the type of surface for the left face of a part."
#[test]
fn the_left_surface_is_the_left_face() {
	surface_is_on("LeftSurface", 3);
}

/// BasePart.RightSurface: "Determines the type of surface for the right face of a part."
#[test]
fn the_right_surface_is_the_right_face() {
	surface_is_on("RightSurface", 0);
}

/// Enum.SurfaceType.Smooth: "Adds no details on the surface."
#[test]
fn a_smooth_surface_has_no_details() {
	let studio = Studio::without_an_install("surface-smooth");
	let smooth = surfaced(&studio, "FrontSurface", 0, FRONT);
	let middle = smooth.at(0.0, 0.0);
	for (right, up) in [(-1.7, 1.7), (1.7, 1.7), (-0.5, -0.5), (0.5, 0.25), (1.0, -1.7)] {
		let there = smooth.at(right, up);
		assert!((0..3).all(|channel| (there[channel] - middle[channel]).abs() <= 1), "{there:?} at {right}, {up}, {middle:?} in the middle");
	}
}

/// Enum.SurfaceType.SmoothNoOutlines: "Previously similar to Smooth with outlines but no longer relevant since outlines have been removed."
#[test]
fn a_surface_without_outlines_is_smooth() {
	let studio = Studio::without_an_install("surface-no-outlines");
	assert_eq!(surfaced(&studio, "FrontSurface", 10, FRONT).furthest(&surfaced(&studio, "FrontSurface", 0, FRONT)), 0);
}

/// Enum.SurfaceType.Hinge: "Adds a yellow hinge to the surface."
#[test]
fn a_hinge_surface_has_a_yellow_hinge() {
	let studio = Studio::without_an_install("surface-hinge");
	let (hinge, smooth) = (surfaced(&studio, "FrontSurface", 6, FRONT), surfaced(&studio, "FrontSurface", 0, FRONT));
	assert!(yellow(hinge.at(0.0, 0.0)) && !yellow(smooth.at(0.0, 0.0)), "{:?} against {:?}", hinge.at(0.0, 0.0), smooth.at(0.0, 0.0));
	assert_eq!(hinge.at(1.5, 1.5), smooth.at(1.5, 1.5), "the face round it is as it was");
}

/// Enum.SurfaceType.Motor: "Functioned identically to a hinge with the addition of a grey ring."
#[test]
fn a_motor_surface_is_a_hinge_with_a_grey_ring() {
	let studio = Studio::without_an_install("surface-motor");
	let (motor, hinge) = (surfaced(&studio, "FrontSurface", 7, FRONT), surfaced(&studio, "FrontSurface", 6, FRONT));
	assert!(yellow(motor.at(0.0, 0.0)) && motor.at(0.0, 0.0) == hinge.at(0.0, 0.0), "the hinge is the same");
	// out from the hinge on all four sides a ring: grey, darker than the face
	let ring = |right: f32, up: f32| {
		(0..24).map(|step| step as f32 / STUD).any(|out| {
			let (there, face) = (motor.at(right * out, up * out), hinge.at(right * out, up * out));
			(there[0] - there[2]).abs() < 10 && there[0] + 40 < face[0]
		})
	};
	assert!(ring(1.0, 0.0) && ring(-1.0, 0.0) && ring(0.0, 1.0) && ring(0.0, -1.0));
	assert_eq!(motor.at(1.5, 1.5), hinge.at(1.5, 1.5));
}

/// Enum.SurfaceType.SteppingMotor: "Functioned identically to a motor."
#[test]
fn a_stepping_motor_surface_is_a_motor() {
	let studio = Studio::without_an_install("surface-stepping-motor");
	assert_eq!(surfaced(&studio, "FrontSurface", 8, FRONT).furthest(&surfaced(&studio, "FrontSurface", 7, FRONT)), 0);
}

/// Samples a stud of [`details`]
const SAMPLES: usize = 8;

/// How much brighter than a smooth one a 4-stud face of this surface type is, `SAMPLES` by `SAMPLES` samples a stud.
fn details(surface: u32) -> Vec<Vec<i32>> {
	let studio = Studio::without_an_install(&format!("surface-details-{surface}"));
	let (typed, smooth) = (surfaced(&studio, "FrontSurface", surface, FRONT), surfaced(&studio, "FrontSurface", 0, FRONT));
	let at = |index: usize| -2.0 + (index as f32 + 0.5) / SAMPLES as f32;
	(0..4 * SAMPLES).map(|row| (0..4 * SAMPLES).map(|column| typed.at(at(column), at(row))[1] - smooth.at(at(column), at(row))[1]).collect()).collect()
}

/// How much brighter the square in the middle of the 1-stud cell at (`column`, `row`) is than the cell's border: `None` where the
/// middle is not one flat square apart from the border.
fn square(details: &[Vec<i32>], column: usize, row: usize) -> Option<i32> {
	let cell = |x: usize, y: usize| details[row * SAMPLES + y][column * SAMPLES + x];
	let (middle, last) = (cell(SAMPLES / 2, SAMPLES / 2), SAMPLES - 1);
	let half = SAMPLES / 2;
	let flat = (half - 1..=half).all(|x| (half - 1..=half).all(|y| (cell(x, y) - middle).abs() <= 4));
	let border = [cell(0, 0), cell(last, 0), cell(0, last), cell(last, last), cell(half, 0), cell(half, last), cell(0, half), cell(last, half)];
	(flat && border.iter().all(|value| (value - middle).abs() > 6)).then_some(middle - border[0])
}

/// Enum.SurfaceType.Studs: "Adds square studs across the surface."
#[test]
fn a_studs_surface_has_square_studs() {
	let studs = details(3);
	for (row, column) in (0..16).map(|cell| (cell / 4, cell % 4)) {
		assert!(square(&studs, column, row).is_some_and(|raised| raised > 0), "no stud at {column}, {row}: {:?}", &studs[..SAMPLES]);
	}
}

/// Enum.SurfaceType.Inlet: "Adds square holes across the surface where studs would be."
#[test]
fn an_inlet_surface_has_square_holes_where_studs_would_be() {
	let holes = details(4);
	for (row, column) in (0..16).map(|cell| (cell / 4, cell % 4)) {
		assert!(square(&holes, column, row).is_some_and(|raised| raised < 0), "no hole at {column}, {row}: {:?}", &holes[..SAMPLES]);
	}
}

/// Enum.SurfaceType.Universal: "Adds a checker pattern to the surface using studs and inlets."
#[test]
fn a_universal_surface_is_a_checker_of_studs_and_inlets() {
	let checker = details(5);
	let stud = |column: usize, row: usize| square(&checker, column, row).expect("a stud or an inlet") > 0;
	for (row, column) in (0..16).map(|cell| (cell / 4, cell % 4)) {
		assert_eq!(stud(column, row) == stud(0, 0), (row + column) % 2 == 0, "at {column}, {row}");
	}
}

/// That X shapes cross the face: in every cell of 1 stud, or of 2, the two diagonals differ from the middles of its sides.
fn crossed(surface: u32) {
	let marks = details(surface);
	let crosses = |size: usize| {
		let wide = size * SAMPLES;
		(0..4 / size).all(|row| {
			(0..4 / size).all(|column| {
				let cell = |(x, y): (usize, usize)| marks[row * wide + y][column * wide + x];
				let (low, high) = (wide / 4, wide - 1 - wide / 4);
				let arms = [(low, low), (high, low), (low, high), (high, high)].map(cell);
				let between = [(wide / 2, 1), (wide / 2, wide - 2), (1, wide / 2), (wide - 2, wide / 2)].map(cell);
				arms.iter().all(|arm| between.iter().all(|side| (arm - side).abs() > 6))
			})
		})
	};
	assert!(crosses(1) || crosses(2), "no X pattern");
}

/// Enum.SurfaceType.Glue: "Adds an "X" pattern across the surface."
#[test]
fn a_glue_surface_has_an_x_pattern() {
	crossed(1);
}

/// Enum.SurfaceType.Weld: "Adds an "X" pattern across the surface."
#[test]
fn a_weld_surface_has_an_x_pattern() {
	crossed(2);
}

/// A studs floor seen at a slant, as a client draws it: the studs' coordinate jumps back every 8 studs, and where a jump falls between
/// the two rows of one of the graphics card's 2 x 2 blocks of pixels, both rows show no studs (0.1 to 0.3 levels of spread along the row,
/// 1.3 to 7 on the rows round them). The camera and the floor are the recording's; the rows are those its picture shows smooth.
/// Source: studio-automation board/sim-53d9d2c surfaces (studs-baseplate)
#[test]
fn a_studs_floor_is_smooth_where_its_coordinate_jumps() {
	const WIDTH: usize = 640;
	let studio = Studio::without_an_install("surface-studs-floor");
	let mut model = one(|part| (part.material, part.size, part.cframe) = (256, Vec3::new(512.0, 20.0, 512.0), Affine3A::from_translation(Vec3::new(0.0, -10.0, 0.0))));
	let part = body(&model);
	model.set(part, "TopSurface", Enum::from_u32(3));
	let request = ViewRequest { width: WIDTH as u32, height: 360, camera: CameraSpec::LookAt { eye: [0.0, 8.0, 20.0], target: [0.0, 0.0, -20.0], fov: 60.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
	let picture = shoot(&studio, &lit(model, daylight), &request).0;
	// how far the row's pixels are from their mean
	let spread = |row: usize| {
		let values: Vec<f32> = (120..520).map(|column| picture[(row * WIDTH + column) * 4 + 1] as f32).collect();
		let mean = values.iter().sum::<f32>() / values.len() as f32;
		(values.iter().map(|value| (value - mean).powi(2)).sum::<f32>() / values.len() as f32).sqrt()
	};
	for row in [154, 174, 186, 204] {
		let (jump, before, after) = (spread(row).max(spread(row + 1)), spread(row - 2).max(spread(row - 1)), spread(row + 2).max(spread(row + 3)));
		assert!(jump < 0.4 * before.min(after), "rows {row} and {}: spread {jump}, {before} above them and {after} below", row + 1);
	}
}

/// https://devforum.roblox.com/t/changes-to-part-surfaces/334420: "Stud, Inlet, Universal, Weld, and Glue Surface textures will only appear on
/// Plastic material parts".
#[test]
fn only_plastic_shows_surface_textures() {
	let studio = Studio::without_an_install("surface-plastic-only");
	let shown = |material: u32, surface: u32| {
		let mut model = one(|part| part.material = material);
		let part = body(&model);
		model.set(part, "FrontSurface", Enum::from_u32(surface));
		look(&studio, model, FRONT)
	};
	for surface in 1..=5 {
		assert!(shown(256, surface).furthest(&shown(256, 0)) > 6, "surface {surface} on Plastic");
		for (material, name) in [(512, "Wood"), (800, "Slate"), (1088, "Metal")] {
			assert_eq!(shown(material, surface).furthest(&shown(material, 0)), 0, "surface {surface} on {name}");
		}
	}
}
