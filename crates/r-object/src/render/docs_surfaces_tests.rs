//! What Roblox's documentation states about decals, textures and surface appearances.
//! The pages are those of create.roblox.com/docs, from github.com/Roblox/creator-docs at 998990ac. Each test quotes the
//! sentence its expected picture comes from.

use glam::Vec3;
use rbx_dom_weak::types::{Color3, Content, ContentId, Enum, Variant, Vector2, Vector3};

use super::camera::CameraSpec;
use super::docs_meshes_tests::{BLUE, GREEN, RED, WHITE, hue, mesh_file, mesh_part, square, with};
use super::docs_parts_tests::{FACES, FRONT, Shot, body, look, one, shoot, under_sky, under_skybox, view};
use super::documented_tests::{Made, Studio, daylight, lit, morning};
use super::{Background, ViewRequest};
use crate::scene::Environment;
use crate::scene::build::ModelBuilder;

const BLACK: [u8; 4] = [0, 0, 0, 255];

/// A black part of this size with `decal` on its front.
fn board(size: Vec3, decal: Made) -> ModelBuilder {
	let mut model = one(|part| (part.size, part.color) = (size, [0; 3]));
	let part = body(&model);
	model.child(part, decal);
	model
}

/// A black 4-stud block with `decal` on its front.
fn plate(decal: Made) -> ModelBuilder {
	board(Vec3::splat(4.0), decal)
}

/// A white 4-stud card with this SurfaceAppearance.
fn card(studio: &Studio, appearance: Made) -> ModelBuilder {
	let mesh = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	let mut model = mesh_part(&mesh);
	let part = body(&model);
	model.child(part, appearance);
	model
}

/// The surface `builder` makes: a SurfaceAppearance on a card, a Decal or Texture on a plate.
fn surface(studio: &Studio, builder: Made) -> ModelBuilder {
	if builder.class == "SurfaceAppearance" { card(studio, builder) } else { plate(builder) }
}

fn decal() -> Made {
	Made::new("Decal")
}

fn appearance() -> Made {
	Made::new("SurfaceAppearance")
}

/// A Texture of `image`, its pixels' edges kept sharp.
fn texture(image: &ContentId, across: f32, tall: f32) -> Made {
	Made::new("Texture").with_property("ColorMap", image.clone()).with_property("StudsPerTileU", across).with_property("StudsPerTileV", tall).with_property("ResampleMode", Enum::from_u32(1))
}

/// An image whose left (or, with `upright`, upper) half is the first colour and the other the second.
fn halves(studio: &Studio, name: &str, upright: bool, colors: [[u8; 4]; 2]) -> ContentId {
	let pixels: Vec<[u8; 4]> = (0..256).map(|index| colors[usize::from(if upright { index / 16 >= 8 } else { index % 16 >= 8 })]).collect();
	studio.image(name, 16, &pixels)
}

/// A flat image of this shade of grey.
fn grey(studio: &Studio, shade: u8) -> ContentId {
	studio.flat(&format!("grey-{shade}.dds"), [shade, shade, shade, 255])
}

fn bright(shot: &Shot, right: f32, up: f32) -> bool {
	shot.at(right, up)[0] > 60
}

fn content(id: &ContentId) -> Variant {
	Content::from_uri(id.as_str()).into()
}

fn tint(color: [f32; 3]) -> Color3 {
	Color3::new(color[0], color[1], color[2])
}

/// A decal on one face of a black block: whether it shows, seen from each of the six directions.
fn face_shown(face: u32) -> [bool; 6] {
	let studio = Studio::without_an_install(&format!("decal-face-{face}"));
	let white = studio.flat("white.dds", WHITE);
	FACES.map(|from| bright(&look(&studio, plate(decal().with_property("ColorMap", white.clone()).with_property("Face", Enum::from_u32(face))), from), 0.5, 0.5))
}

/// FaceInstance.Face: "Sets which face of the parent BasePart the object appears on." Enum.NormalId.Right: "The right face of a Part."
#[test]
fn a_decal_on_the_right_face() {
	assert_eq!(face_shown(0), [true, false, false, false, false, false]);
}

/// FaceInstance.Face at Enum.NormalId.Top: "The top face of a Part."
#[test]
fn a_decal_on_the_top_face() {
	assert_eq!(face_shown(1), [false, true, false, false, false, false]);
}

/// FaceInstance.Face at Enum.NormalId.Back: "The back face of a Part."
#[test]
fn a_decal_on_the_back_face() {
	assert_eq!(face_shown(2), [false, false, true, false, false, false]);
}

/// FaceInstance.Face at Enum.NormalId.Left: "The left face of a Part."
#[test]
fn a_decal_on_the_left_face() {
	assert_eq!(face_shown(3), [false, false, false, true, false, false]);
}

/// FaceInstance.Face at Enum.NormalId.Bottom: "The bottom face of a Part."
#[test]
fn a_decal_on_the_bottom_face() {
	assert_eq!(face_shown(4), [false, false, false, false, true, false]);
}

/// FaceInstance.Face at Enum.NormalId.Front: "The front face of a Part."
#[test]
fn a_decal_on_the_front_face() {
	assert_eq!(face_shown(5), [false, false, false, false, false, true]);
}

/// Decal.Color3: "The Color3 tint of the Decal.", and "Note that this property only sets the tint of the decal rather than the color;
/// unless the image associated with the Decal was originally pure white, then the color cannot be freely changed using this property."
#[test]
fn a_decals_color3_tints_its_image() {
	let studio = Studio::without_an_install("decal-tint");
	let (white, blue) = (studio.flat("white.dds", WHITE), studio.flat("blue.dds", BLUE));
	let shown = |image: &ContentId, color: [f32; 3]| look(&studio, plate(decal().with_property("ColorMap", image.clone()).with_property("Color3", tint(color))), FRONT).at(0.5, 0.5);
	assert_eq!(hue(shown(&white, [1.0, 0.0, 0.0])), 0, "a white image takes the tint's colour");
	assert_eq!(hue(shown(&white, [0.0, 1.0, 0.0])), 1);
	assert_eq!(hue(shown(&blue, [1.0, 1.0, 1.0])), 2, "a white tint leaves the image");
	assert!(shown(&blue, [1.0, 0.0, 0.0]).iter().all(|&channel| channel < 20), "a blue image can't turn red");
}

/// G:parts/textures-decals: "Change the texture or decal Color3 property to set a color tint using RGB color codes."
#[test]
fn a_texture_is_tinted_as_a_decal_is() {
	let studio = Studio::without_an_install("texture-tint");
	let white = studio.flat("white.dds", WHITE);
	for class in ["Decal", "Texture"] {
		let shown = look(&studio, plate(Made::new(class).with_property("ColorMap", white.clone()).with_property("Color3", tint([0.0, 0.0, 1.0]))), FRONT).at(0.5, 0.5);
		assert_eq!(hue(shown), 2, "{class}");
	}
}

/// Decal.ColorMap: "This property takes a content ID to determine the color and opacity of the surface."
#[test]
fn a_decals_color_map_is_its_colour_and_opacity() {
	let studio = Studio::without_an_install("decal-color-map");
	let image = halves(&studio, "half.dds", false, [GREEN, [0, 255, 0, 0]]);
	let shot = look(&studio, plate(decal().with_property("ColorMap", image)), FRONT);
	assert_eq!(hue(shot.at(-1.0, 0.5)), 1);
	assert!(!shot.drawn(1.0, 0.5), "where the image is transparent the black part shows: {:?}", shot.at(1.0, 0.5));
}

/// Decal.ColorMapContent: "This property takes a Content object to determine the color and opacity of the surface."
#[test]
fn a_decals_color_map_content_is_its_colour_and_opacity() {
	let studio = Studio::without_an_install("decal-color-content");
	let image = halves(&studio, "half.dds", true, [RED, [255, 0, 0, 0]]);
	let shot = look(&studio, plate(decal().with_property("ColorMapContent", content(&image))), FRONT);
	assert_eq!(hue(shot.at(0.5, 1.0)), 0);
	assert!(!shot.drawn(0.5, -1.0), "{:?}", shot.at(0.5, -1.0));
}

/// Decal.Transparency: "Determines the transparency of the Decal with 0 being completely opaque and 1 completely transparent."
#[test]
fn a_decals_transparency_fades_it() {
	let studio = Studio::without_an_install("decal-transparency");
	let white = studio.flat("white.dds", WHITE);
	let shown = |transparency: f32| look(&studio, plate(decal().with_property("ColorMap", white.clone()).with_property("Transparency", transparency)), FRONT).at(0.5, 0.5)[0];
	let plain = look(&studio, plate(decal()), FRONT).at(0.5, 0.5)[0];
	let shades = [0.0, 0.25, 0.5, 0.75].map(shown);
	assert!(shades.windows(2).all(|pair| pair[0] > pair[1] + 10), "{shades:?}");
	assert!((shown(1.0) - plain).abs() <= 1, "nothing of it at 1");
}

/// G:parts/textures-decals: "Change the texture or decal Transparency property to a value between the default of 0 (fully visible) and 1
/// (invisible).", and "Set the Transparency property to any value between the default of 0 (fully visible) and 1 (invisible)."
#[test]
fn a_decal_or_texture_is_fully_visible_by_default() {
	let studio = Studio::without_an_install("texture-transparency");
	let white = studio.flat("white.dds", WHITE);
	for class in ["Decal", "Texture"] {
		let shown = |transparency: Option<f32>| {
			let mut image = Made::new(class).with_property("ColorMap", white.clone());
			if let Some(transparency) = transparency {
				image = image.with_property("Transparency", transparency);
			}
			look(&studio, plate(image), FRONT).at(0.5, 0.5)[0]
		};
		assert_eq!(shown(None), shown(Some(0.0)), "{class}");
		assert!(shown(None) > shown(Some(0.5)) + 30 && shown(Some(0.5)) > shown(Some(1.0)) + 30 && shown(Some(1.0)) < 10, "{class}");
	}
}

/// Decal.LocalTransparencyModifier: "When this property is set to 1, the Decal will be completely invisible regardless of its original
/// transparency. When it is set to 0, the decal's rendered transparency will match the Transparency value."
#[test]
fn a_decals_local_transparency_modifier_fades_it_further() {
	let studio = Studio::without_an_install("decal-local-transparency");
	let white = studio.flat("white.dds", WHITE);
	let shown = |transparency: f32, modifier: Option<f32>| {
		let mut image = decal().with_property("ColorMap", white.clone()).with_property("Transparency", transparency);
		if let Some(modifier) = modifier {
			image = image.with_property("LocalTransparencyModifier", modifier);
		}
		look(&studio, plate(image), FRONT).at(0.5, 0.5)[0]
	};
	for transparency in [0.0, 0.4] {
		assert_eq!(shown(transparency, Some(0.0)), shown(transparency, None), "0 on {transparency}");
		assert!(shown(transparency, Some(1.0)) < 10, "1 on {transparency}");
		let half = shown(transparency, Some(0.5));
		assert!(half < shown(transparency, None) - 10 && half > 20, "0.5 on {transparency}: {half}");
	}
}

/// Whether a decal of a white and a black half, its UVs changed by `change`, is white at each of these places from 0 (the face's left, or
/// with `upright` its top) to 1.
fn white_at(studio: &Studio, upright: bool, change: impl Fn(Made) -> Made, places: [f32; 3]) -> [bool; 3] {
	let image = halves(studio, &format!("half-{upright}.dds"), upright, [WHITE, BLACK]);
	let shot = look(studio, plate(change(decal().with_property("ColorMap", image))), FRONT);
	places.map(|place| {
		let at = place * 4.0 - 2.0;
		if upright { bright(&shot, 0.5, -at) } else { bright(&shot, at, 0.5) }
	})
}

fn along(upright: bool, value: f32, other: f32) -> Vector2 {
	if upright { Vector2::new(other, value) } else { Vector2::new(value, other) }
}

/// Decal.UVOffset: "This property controls the UV coordinate translation. The Vector2.X value (U offset) and Vector2.Y value (V offset)
/// are added to every corresponding UV coordinate during texture mapping." With 0.25 added, the image's middle shows a quarter of the
/// face earlier.
#[test]
fn a_decals_uv_offset_is_added_to_its_uvs() {
	let studio = Studio::without_an_install("decal-uv-offset");
	for upright in [false, true] {
		let shown = |offset: f32, places: [f32; 3]| white_at(&studio, upright, |decal| decal.with_property("UVOffset", along(upright, offset, 0.0)), places);
		assert_eq!(shown(0.0, [0.15, 0.35, 0.65]), [true, true, false], "along V: {upright}");
		assert_eq!(shown(0.25, [0.15, 0.35, 0.65]), [true, false, false], "along V: {upright}");
		assert_eq!(shown(-0.25, [0.35, 0.65, 0.85]), [true, true, false], "along V: {upright}");
	}
}

/// Decal.UVScale: "Stretches or compresses the UV coordinates by multiplying a scale factor.", and "The Vector2.X value (U scale) and
/// Vector2.Y value (V scale) are multiplied by every corresponding UV coordinate during texture mapping."
#[test]
fn a_decals_uv_scale_multiplies_its_uvs() {
	let studio = Studio::without_an_install("decal-uv-scale");
	for upright in [false, true] {
		let shown = |scale: f32, places: [f32; 3]| white_at(&studio, upright, |decal| decal.with_property("UVScale", along(upright, scale, 1.0)), places);
		assert_eq!(shown(2.0, [0.1, 0.2, 0.35]), [true, true, false], "the image's middle at a quarter, along V: {upright}");
		assert_eq!(shown(0.5, [0.15, 0.65, 0.95]), [true, true, true], "its middle at the far edge, along V: {upright}");
	}
}

/// Decal.ZIndex: "This property determines the order in which decals on the same Face of a BasePart are rendered. Lower values are
/// rendered first, so a decal with a higher ZIndex renders on top of those with a lower ZIndex."
#[test]
fn the_decal_with_the_higher_z_index_is_on_top() {
	let studio = Studio::without_an_install("decal-z-index");
	let (red, blue) = (studio.flat("red.dds", RED), studio.flat("blue.dds", BLUE));
	let shown = |first: i32, second: i32| {
		let mut model = plate(decal().with_property("ColorMap", red.clone()).with_property("ZIndex", first));
		let part = body(&model);
		model.child(part, decal().with_property("ColorMap", blue.clone()).with_property("ZIndex", second));
		hue(look(&studio, model, FRONT).at(0.5, 0.5))
	};
	assert_eq!([shown(1, 2), shown(2, 1), shown(100, 10), shown(-1, 0)], [2, 0, 0, 2]);
}

/// The steps of the picture's row (or, `upright`, its column) a quarter stud from the middle where it turns from bright to dark or back.
fn edges(shot: &Shot, upright: bool) -> Vec<i32> {
	let lit: Vec<bool> = (0..96).map(|step| if upright { shot.pixel(44, step) } else { shot.pixel(step, 44) }[0] > 60).collect();
	(1..96).filter(|&step| lit[step] != lit[step - 1]).map(|step| step as i32).collect()
}

/// Texture.StudsPerTileU: "Sets the horizontal size, in studs, of the tiled image applied by the Texture." A tile of a white and a black
/// half has an edge every half of it.
#[test]
fn a_textures_tiles_are_as_wide_as_studs_per_tile_u() {
	tiles_are_as_large_as_they_say(false);
}

/// Texture.StudsPerTileV: "Sets the vertical size, in studs, of the tiled image applied by the Texture."
#[test]
fn a_textures_tiles_are_as_tall_as_studs_per_tile_v() {
	tiles_are_as_large_as_they_say(true);
}

fn tiles_are_as_large_as_they_say(upright: bool) {
	let studio = Studio::without_an_install(&format!("texture-tiles-{upright}"));
	// the tiles' other half, and their size the other way, show in neither row nor column
	let image = halves(&studio, "half.dds", upright, [WHITE, BLACK]);
	for tile in [1.0f32, 1.5, 2.0] {
		let texture = if upright { texture(&image, 7.0, tile) } else { texture(&image, tile, 7.0) };
		let found = edges(&look(&studio, plate(texture), FRONT), upright);
		// all but the face's own last edge, where a tile is cut off
		let whole = &found[..found.len().saturating_sub(1)];
		assert!(whole.len() >= 3 && whole.windows(2).all(|pair| ((pair[1] - pair[0]) as f32 - tile * 8.0).abs() <= 1.0), "tiles of {tile} studs: edges at {found:?}");
	}
}

/// Texture.StudsPerTileU and Texture.StudsPerTileV: "Unlike with Decal, the size of the repeated image is unaffected by the dimensions of the BasePart. Instead,
/// resizing the BasePart only increases the number of times the texture repeats."; Texture: "Unlike Decals, the texture applied by a Texture
/// will repeat when the parent BasePart is resized, with the size of the repeating textures determined by the StudsPerTileU and
/// StudsPerTileV properties."; G:parts/textures-decals: "Instead, scaling a part only increases or decreases the number of times the texture
/// repeats."
#[test]
fn a_larger_part_repeats_its_texture_more_often() {
	let studio = Studio::without_an_install("texture-resized");
	for upright in [false, true] {
		let image = halves(&studio, &format!("half-{upright}.dds"), upright, [WHITE, BLACK]);
		for (size, repeats) in [(2.0f32, 2usize), (4.0, 4)] {
			let found = edges(&look(&studio, board(Vec3::splat(size), texture(&image, 1.0, 1.0)), FRONT), upright);
			// a bright half a tile, each with two edges
			assert_eq!(found.len(), repeats * 2, "a part {size} studs large, along V: {upright}: {found:?}");
		}
	}
}

/// G:parts/textures-decals: "The StudsPerTileU and StudsPerTileV properties determine the size of each "tile" in studs."; "A Texture is an
/// image you can place on any face of a part or union that repeats both horizontally and vertically on the size of the surface."
#[test]
fn a_texture_repeats_both_ways_on_any_face() {
	let studio = Studio::without_an_install("texture-both");
	let mut pixels = [BLACK; 256];
	(0..256).filter(|index| index % 16 < 8 && index / 16 < 8).for_each(|index| pixels[index] = WHITE);
	let image = studio.image("corner.dds", 16, &pixels);
	for (face, from) in FACES.into_iter().enumerate() {
		let shot = look(&studio, plate(texture(&image, 2.0, 1.0).with_property("Face", Enum::from_u32(face as u32))), from);
		let lit: Vec<(usize, usize)> = (0..96 * 96).map(|index| (index % 96, index / 96)).filter(|&(x, y)| shot.pixel(x, y)[0] > 60).collect();
		assert!((lit.len() as f32 / 256.0 - 4.0).abs() < 0.3, "face {face}: a quarter of each tile, {} of 16 square studs", lit.len() as f32 / 256.0);
		let runs = |axis: fn(&(usize, usize)) -> usize| {
			let lines: std::collections::BTreeSet<usize> = lit.iter().map(axis).collect();
			lines.iter().filter(|&&line| !lines.contains(&(line + 1))).count()
		};
		let mut seen = [runs(|at| at.0), runs(|at| at.1)];
		// (a top or bottom face may lie either way in the picture)
		if face % 3 == 1 {
			seen.sort();
		}
		assert_eq!(seen, [2, 4], "face {face}: two tiles one way and four the other");
	}
}

/// G:parts/textures-decals: "Instead, scaling a part only increases or decreases the number of times the texture repeats.", and "any face of a
/// part or union": a union's Texture keeps its tiles' size too.
#[test]
fn a_larger_union_repeats_its_texture_more_often() {
	let studio = Studio::without_an_install("texture-union");
	let image = halves(&studio, "half.dds", false, [WHITE, BLACK]);
	for (size, repeats) in [(2.0f32, 2usize), (4.0, 4)] {
		let half = size * 0.5;
		let corners = [Vec3::new(-half, -half, 0.0), Vec3::new(half, -half, 0.0), Vec3::new(half, half, 0.0), Vec3::new(-half, half, 0.0)];
		let mut model = ModelBuilder::new("Docs");
		let root = model.model;
		let union = model.child(
			root,
			Made::new("UnionOperation")
				.with_property("CFrame", crate::scene::build::cframe(glam::Affine3A::IDENTITY))
				.with_property("Size", Vector3::new(size, size, 1.0))
				.with_property("InitialSize", Vector3::new(size, size, 1.0))
				.with_property("UsePartColor", true)
				.with_property("Color", tint([0.0; 3]))
				.with_property("MeshData", rbx_dom_weak::types::BinaryString::from(super::documented_tests::one_face_union(corners, Vec3::NEG_Z))),
		);
		model.child(union, texture(&image, 1.0, 1.0));
		let found = edges(&look(&studio, model, FRONT), false);
		assert_eq!(found.len(), repeats * 2, "a union {size} studs large: {found:?}");
	}
}

/// G:parts/textures-decals: "In contrast, a Decal is an image that stretches to fit the area of a part or union's surface."
#[test]
fn a_decal_stretches_over_its_face() {
	let studio = Studio::without_an_install("decal-stretches");
	let image = halves(&studio, "half.dds", false, [WHITE, RED]);
	for size in [Vec3::new(4.0, 2.0, 1.0), Vec3::new(2.0, 5.0, 1.0)] {
		let shot = look(&studio, board(size, decal().with_property("ColorMap", image.clone()).with_property("ResampleMode", Enum::from_u32(1))), FRONT);
		let (across, tall) = shot.extent();
		assert!((across - size.x).abs() < 0.14 && (tall - size.y).abs() < 0.14, "{size}: {across} x {tall}");
		for out in [0.2, size.x * 0.5 - 0.2] {
			assert!(shot.at(-out, 0.5)[1] > 100 && shot.at(out, 0.5)[1] < 20, "{size}: one image, its halves either side of the middle");
		}
	}
}

/// Texture.OffsetStudsU: "Determines the offset in studs of the rendered texture's horizontal coordinate.", and "This property determines
/// how far the rendered texture is offset on the horizontal axis, in studs, as visualized here."
#[test]
fn a_textures_offset_studs_u_moves_it_sideways() {
	offsets_move_by_studs(false);
}

/// Texture.OffsetStudsV: "Determines the offset in studs of the rendered texture's vertical coordinate.", and "This property determines how
/// far the rendered texture is offset on the vertical axis, in studs, as visualized here."
#[test]
fn a_textures_offset_studs_v_moves_it_up_or_down() {
	offsets_move_by_studs(true);
}

/// The page doesn't say in words which way an offset moves the image: either way counts, but the same one for every offset.
fn offsets_move_by_studs(upright: bool) {
	let studio = Studio::without_an_install(&format!("texture-offset-{upright}"));
	let image = halves(&studio, "half.dds", upright, [WHITE, BLACK]);
	// where the image's middle, from bright to dark, shows on the face, in studs from its start
	let found = |offset: f32| -> Vec<f32> {
		let texture = texture(&image, 3.0, 3.0).with_property(if upright { "OffsetStudsV" } else { "OffsetStudsU" }, offset);
		let shot = look(&studio, plate(texture), FRONT);
		let lit = |step: usize| if upright { shot.pixel(44, step) } else { shot.pixel(step, 44) }[0] > 60;
		(17..79).filter(|&step| lit(step - 1) && !lit(step)).map(|step| (step as f32 - 16.0) / 16.0).collect()
	};
	let still = found(0.0);
	assert!(still.len() == 1 && (still[0] - 1.5).abs() < 0.1, "the middle of a 3-stud tile: {still:?}");
	let moved = |offset: f32, way: f32| {
		found(offset).iter().any(|at| {
			let off = (at - still[0] - way * offset).rem_euclid(3.0);
			off.min(3.0 - off) < 0.1
		})
	};
	assert!([1.0f32, -1.0].into_iter().any(|way| [0.5, 1.0, 1.25].into_iter().all(|offset| moved(offset, way))), "{still:?}, moved {:?}, {:?} and {:?}", found(0.5), found(1.0), found(1.25));
	assert_eq!(found(3.0), still, "a whole tile on it looks the same");
}

/// The shades along the middle row of a picture from dark to bright across an image's one edge: how many lie between the two.
fn between(shot: &Shot) -> usize {
	let row: Vec<i32> = (18..78).map(|x| shot.pixel(x, 44)[0]).collect();
	let (low, high) = (*row.iter().min().unwrap(), *row.iter().max().unwrap());
	assert!(high - low > 60, "no edge: {row:?}");
	row.iter().filter(|&&value| value > low + 8 && value < high - 8).count()
}

/// G:parts/textures-decals: "By default, 3D surfaces blend neighboring pixels, so low-resolution pixel art looks blurry up close. To render
/// each source pixel as a crisp square, set the ResampleMode property of a Texture, Decal, or SurfaceAppearance to Pixelated. The default
/// value is Default, so existing surfaces don't change until you opt in."
/// Decal.ResampleMode: "Pixelated uses nearest-neighbor filtering to preserve the sharp edges of pixels"
#[test]
fn pixel_art_is_blurry_until_pixelated() {
	let studio = Studio::without_an_install("pixel-art");
	let image = studio.image("two.dds", 2, &[WHITE, BLACK, WHITE, BLACK]);
	for class in ["Decal", "Texture", "SurfaceAppearance"] {
		let shown = |mode: Option<u32>| {
			let mut builder = Made::new(class).with_property("ColorMap", image.clone());
			if class == "Texture" {
				builder = builder.with_property("StudsPerTileU", 4.0f32).with_property("StudsPerTileV", 4.0f32);
			}
			if let Some(mode) = mode {
				builder = builder.with_property("ResampleMode", Enum::from_u32(mode));
			}
			look(&studio, surface(&studio, builder), FRONT)
		};
		let (unset, smooth, crisp) = (shown(None), shown(Some(0)), shown(Some(1)));
		assert_eq!(unset.furthest(&smooth), 0, "{class}: unset is Default");
		assert!(between(&smooth) > 10 && between(&crisp) <= 2, "{class}: {} shades between the pixels, {} pixelated", between(&smooth), between(&crisp));
	}
}

/// G:parts/textures-decals: "On a tiled Texture, the setting applies to every tile."
#[test]
fn every_tile_of_a_pixelated_texture_is_crisp() {
	let studio = Studio::without_an_install("pixelated-tiles");
	let image = studio.image("two.dds", 2, &[WHITE, BLACK, WHITE, BLACK]);
	let shot = look(&studio, plate(texture(&image, 1.0, 1.0)), FRONT);
	let row: Vec<i32> = (17..79).map(|x| shot.pixel(x, 44)[0]).collect();
	let high = *row.iter().max().unwrap();
	let mixed = row.iter().filter(|&&value| value > 12 && value < high - 12).count();
	assert!(mixed <= 8, "at most a pixel at each edge of four tiles: {mixed} in {row:?}");
	assert_eq!(edges(&shot, false).len(), 8, "all four tiles");
}

/// G:parts/textures-decals: "At a distance, the engine uses mipmaps, so distant pixel art blends like any other texture." A board of
/// alternating black and white pixels, four to a pixel of the picture each way, is an even grey.
#[test]
fn distant_pixel_art_blends() {
	let studio = Studio::without_an_install("pixelated-far");
	let pixels: Vec<[u8; 4]> = (0..256 * 256).map(|index| if (index % 256 + index / 256) % 2 == 0 { WHITE } else { BLACK }).collect();
	let image = studio.image("checker.dds", 256, &pixels);
	for builder in [decal(), appearance()] {
		let class = builder.class;
		let shot = look(&studio, surface(&studio, builder.with_property("ColorMap", image.clone()).with_property("ResampleMode", Enum::from_u32(1))), FRONT);
		let shades: Vec<i32> = (20..76).flat_map(|x| (20..76).map(move |y| (x, y))).map(|(x, y)| shot.pixel(x, y)[0]).collect();
		let (low, high) = (*shades.iter().min().unwrap(), *shades.iter().max().unwrap());
		assert!(low > 25 && high - low < 24, "{class}: from {low} to {high}");
	}
}

/// Decal.ResampleMode: "For physically based rendering (PBR) decals, pixelated filtering applies to all texture maps using the color map's
/// pixel grid."; G:parts/textures-decals: "On a SurfaceAppearance or a Decal with PBR maps, every map is sampled on the color map's pixel
/// grid, so make every map the same size as the color map to keep them aligned." A mask of eight columns under a colour map of two glows
/// in two even halves.
#[test]
fn pixelated_maps_lie_on_the_color_maps_grid() {
	let studio = Studio::without_an_install("pixelated-grid");
	let color = studio.image("color.dds", 2, &[WHITE; 4]);
	let mask = studio.image("mask.dds", 8, &std::array::from_fn::<_, 64, _>(|index| if index % 2 == 0 { WHITE } else { BLACK }));
	for builder in [decal(), appearance()] {
		let class = builder.class;
		let builder = builder.with_property("ColorMap", color.clone()).with_property("EmissiveMaskContent", content(&mask));
		let shown = |mode: u32| {
			let model = surface(&studio, builder.clone().with_property("ResampleMode", Enum::from_u32(mode)));
			let shot = shoot(&studio, &lit(model, |_| {}), &view(FRONT, 0.0));
			let spread = |from: usize, to: usize| {
				let row: Vec<i32> = (from..to).map(|x| shot.pixel(x, 44)[0]).collect();
				row.iter().max().unwrap() - row.iter().min().unwrap()
			};
			spread(19, 46).max(spread(50, 77))
		};
		assert!(shown(0) > 60, "{class}: the mask's columns show in Default: {}", shown(0));
		assert!(shown(1) <= 2, "{class}: one shade in each of the colour map's pixels: {}", shown(1));
	}
}

/// What shows near the middle of a Decal's plate or a SurfaceAppearance's card in the dark but for `light`.
fn dark(studio: &Studio, builder: Made, light: impl FnOnce(&mut Environment)) -> [i32; 3] {
	shoot(studio, &lit(surface(studio, builder), light), &view(FRONT, 0.0)).at(0.5, 0.5)
}

/// A Decal and a SurfaceAppearance with this colour map and an emissive mask that is white all over.
fn glowing(studio: &Studio, shade: u8) -> [Made; 2] {
	let (color, mask) = (grey(studio, shade), grey(studio, 255));
	[decal(), appearance()].map(|builder| builder.with_property("ColorMap", color.clone()).with_property("EmissiveMaskContent", content(&mask)))
}

/// Decal.EmissiveMaskContent and SurfaceAppearance.EmissiveMaskContent: "An emissive mask is a grayscale image where black pixels correspond
/// to no emissivity and white pixels correspond to full emissivity.", "It defaults to an empty content, in which case the decal doesn't
/// glow."; the SurfaceAppearance page: "An emissive mask is a grayscale image where black pixels correspond to no emissivity, and white pixels
/// correspond to full emissivity."
#[test]
fn an_emissive_mask_glows_from_black_to_white() {
	let studio = Studio::without_an_install("emissive-mask");
	for builder in [decal(), appearance()] {
		let class = builder.class;
		let builder = builder.with_property("ColorMap", grey(&studio, 255));
		let glow = |shade: u8| dark(&studio, builder.clone().with_property("EmissiveMaskContent", content(&grey(&studio, shade))), |_| {})[0];
		let (none, black, half, white) = (dark(&studio, builder.clone(), |_| {})[0], glow(0), glow(90), glow(255));
		assert!(none < 6 && black < 6 && half > black + 20 && white > half + 20, "{class}: none {none}, black {black}, grey {half}, white {white}");
	}
}

/// Decal.EmissiveStrength: "Negative values are treated as 0, and a value of 0 turns off the glow.", and "This value is a multiplier that
/// controls how strong the emissive contribution from EmissiveMaskContent is across the surface."; Decal.EmissiveMaskContent: "Use
/// EmissiveStrength and EmissiveTint to control how bright the glow is and what color it has."
#[test]
fn a_decals_emissive_strength_multiplies_its_glow() {
	let studio = Studio::without_an_install("decal-emissive-strength");
	let [decal, _] = glowing(&studio, 120);
	let glow = |strength: f32, color: [f32; 3]| dark(&studio, decal.clone().with_property("EmissiveStrength", strength).with_property("EmissiveTint", tint(color)), |_| {});
	let shades = [0.0, 0.5, 1.0, 2.0].map(|strength| glow(strength, [1.0; 3])[0]);
	assert!(shades[0] < 6 && shades.windows(2).all(|pair| pair[1] > pair[0] + 10), "{shades:?}");
	assert_eq!(glow(1.0, [1.0; 3]), dark(&studio, decal.clone(), |_| {}), "1 by default");
	assert!(glow(-2.0, [1.0; 3])[0] < 6, "a negative one turns it off");
	assert_eq!(hue(glow(2.0, [0.0, 0.0, 1.0])), 2, "the tint is its colour");
}

/// SurfaceAppearance.EmissiveStrength: "This value is a multiplier to control how strong the emissive contribution is across the surface."
#[test]
fn a_surface_appearances_emissive_strength_multiplies_its_glow() {
	let studio = Studio::without_an_install("appearance-emissive-strength");
	let [_, appearance] = glowing(&studio, 120);
	let shades = [0.0, 0.5, 1.0, 2.0].map(|strength| dark(&studio, appearance.clone().with_property("EmissiveStrength", strength), |_| {})[0]);
	assert!(shades[0] < 6 && shades.windows(2).all(|pair| pair[1] > pair[0] + 10), "{shades:?}");
	assert_eq!(shades[2], dark(&studio, appearance.clone(), |_| {})[0], "1 by default");
}

/// Decal.EmissiveStrength: "If the final emissive contribution goes beyond the supported dynamic range, it's clamped, which can make the
/// emissive areas appear fully white at large strength values."; SurfaceAppearance.EmissiveStrength: "If the final contribution of emissives
/// goes beyond supported dynamic range, it will get clamped; this could result in emissive contribution appearing all white when using large
/// emissive strength values."
#[test]
fn a_very_strong_glow_is_white() {
	let studio = Studio::without_an_install("emissive-clamped");
	for builder in glowing(&studio, 255) {
		let class = builder.class;
		let glow = |strength: f32| dark(&studio, builder.clone().with_property("EmissiveTint", tint([0.6, 0.3, 0.3])).with_property("EmissiveStrength", strength), |_| {});
		let (plain, strong) = (glow(1.0), glow(10_000.0));
		assert!(plain[0] > plain[1] + 20, "{class}: its tint at 1: {plain:?}");
		assert!(strong.iter().all(|&channel| channel >= 250), "{class}: {strong:?}");
	}
}

/// Decal.EmissiveStrength: "Since this value is a multiplier, the maximum value that avoids clamping depends on the other contributing
/// values, including EmissiveTint, ColorMapContent, and the combined lighting contribution."; SurfaceAppearance.EmissiveStrength: "Since this
/// value is a multiplier, the maximum value to prevent clamping depends on all of the other contributing values, including EmissiveTint,
/// ColorMap and combined lighting contribution."
#[test]
fn a_darker_surface_takes_a_stronger_glow() {
	let studio = Studio::without_an_install("emissive-room");
	for (white, dim) in glowing(&studio, 255).into_iter().zip(glowing(&studio, 90)) {
		let class = white.class;
		// what doubling the strength from 3 still adds
		let room = |builder: &Made, shade: f32| {
			let glow = |strength: f32| dark(&studio, builder.clone().with_property("EmissiveTint", tint([shade; 3])).with_property("EmissiveStrength", strength), |_| {})[0];
			glow(6.0) - glow(3.0)
		};
		assert!(room(&white, 1.0) <= 3, "{class}: a white map is clamped at 3 already, {} more", room(&white, 1.0));
		assert!(room(&dim, 1.0) > 15, "{class}: a grey map isn't, {} more", room(&dim, 1.0));
		assert!(room(&white, 0.25) > 15, "{class}: nor is a darker tint, {} more", room(&white, 0.25));
	}
}

/// Decal.EmissiveTint: "Determines the tinting color for the emissive contribution.", "This value is a Color3 that tints the emissive
/// contribution from EmissiveMaskContent. Defaults to white, which leaves the emissive color unchanged. Each component is clamped between 0
/// and 1, and black turns off the glow."
#[test]
fn a_decals_emissive_tint_colours_its_glow() {
	let studio = Studio::without_an_install("emissive-tint");
	let [decal, _] = glowing(&studio, 160);
	let glow = |color: [f32; 3]| dark(&studio, decal.clone().with_property("EmissiveTint", tint(color)), |_| {});
	assert_eq!([glow([1.0, 0.0, 0.0]), glow([0.0, 1.0, 0.0]), glow([0.0, 0.0, 1.0])].map(hue), [0, 1, 2]);
	assert_eq!(glow([1.0; 3]), dark(&studio, decal.clone(), |_| {}), "white by default");
	assert!(glow([0.0; 3]).iter().all(|&channel| channel < 6), "black turns it off");
	assert_eq!(glow([4.0, -3.0, 0.5]), glow([1.0, 0.0, 0.5]), "clamped between 0 and 1");
}

/// SurfaceAppearance.EmissiveTint: "Determines the tinting color for emissive contribution.", and "This value is an RGB color for tinting
/// emissive contribution."
#[test]
fn a_surface_appearances_emissive_tint_colours_its_glow() {
	let studio = Studio::without_an_install("appearance-emissive-tint");
	let [_, appearance] = glowing(&studio, 160);
	let glow = |color: [f32; 3]| dark(&studio, appearance.clone().with_property("EmissiveTint", tint(color)), |_| {});
	assert_eq!([glow([1.0, 0.0, 0.0]), glow([0.0, 1.0, 0.0]), glow([0.0, 0.0, 1.0])].map(hue), [0, 1, 2]);
	assert!(glow([0.0; 3]).iter().all(|&channel| channel < 6));
}

/// SurfaceAppearance.EmissiveMaskContent: "The emissive contribution gets added to total lighting contribution across the surface, and the sum
/// gets multiplied by the albedo texture, which would be sampled from ColorMap if provided."
#[test]
fn a_glow_is_multiplied_by_the_color_map() {
	let studio = Studio::without_an_install("emissive-albedo");
	let mask = grey(&studio, 255);
	let shown = |name: &str, color: [u8; 4]| dark(&studio, appearance().with_property("ColorMap", studio.flat(name, color)).with_property("EmissiveMaskContent", content(&mask)), |_| {});
	assert_eq!([shown("red.dds", RED), shown("green.dds", GREEN), shown("blue.dds", BLUE)].map(hue), [0, 1, 2], "a white glow in the surface's own colour");
	assert!(shown("black.dds", BLACK).iter().all(|&channel| channel < 6), "none on a black one");
}

/// What a smooth surface in `color` with this metalness shows under a grey sky and no other light. The map is set as a content ID or, with
/// `as_content`, as Content.
fn mirrored(studio: &Studio, builder: Made, color: [u8; 4], metalness: Option<u8>, as_content: bool) -> [i32; 3] {
	let mut builder = builder.with_property("ColorMap", studio.flat(&format!("color-{}-{}-{}.dds", color[0], color[1], color[2]), color)).with_property("RoughnessMap", grey(studio, 0));
	if let Some(shade) = metalness {
		let map = grey(studio, shade);
		builder = if as_content { builder.with_property("MetalnessMapContent", content(&map)) } else { builder.with_property("MetalnessMap", map) };
	}
	let mut scene = lit(surface(studio, builder), |_| {});
	under_sky(studio, &mut scene, [200; 3]);
	shoot(studio, &scene, &view(FRONT, 0.0)).at(0.5, 0.5)
}

fn metalness_blends(studio: &Studio, builder: &Made) {
	for as_content in [false, true] {
		let shown = |metalness: Option<u8>| mirrored(studio, builder.clone(), [255, 180, 60, 255], metalness, as_content)[0];
		let (none, black, half, white) = (shown(None), shown(Some(0)), shown(Some(128)), shown(Some(255)));
		assert!((none - black).abs() <= 1, "no map is no metal: {none} and {black}");
		assert!(half > black + 15 && white > half + 15, "from a non-metal {black} over {half} to a metal {white}");
	}
}

/// Decal.MetalnessMap and Decal.MetalnessMapContent: "A metalness map controls how metallic the surface appears at each point, blending
/// between a dielectric (non-metal) and a metallic response to light. It defaults to an empty content, in which case no metalness map is
/// applied."
#[test]
fn a_decals_metalness_map_blends_to_metal() {
	metalness_blends(&Studio::without_an_install("decal-metalness"), &decal());
}

/// SurfaceAppearance.MetalnessMap and SurfaceAppearance.MetalnessMapContent: "The metalness map is a grayscale image where black pixels
/// correspond to non-metals and white pixels correspond to metals."; "Defaults to an empty content, in which case no metalness map is
/// applied."; "Most pixels in a metalness map will be either pure black or pure white, while values in between can be used to simulate dirt
/// or grunge on top of an underlying metal area."
#[test]
fn a_surface_appearances_metalness_map_goes_from_black_to_white() {
	metalness_blends(&Studio::without_an_install("appearance-metalness"), &appearance());
}

/// SurfaceAppearance.MetalnessMap and SurfaceAppearance.MetalnessMapContent: "Metals only reflect light the same color as the metal, and they
/// reflect much more light than non-metals." Under a grey sky a red metal is red, with none of the sky's green and blue; a red non-metal's
/// faint reflection has both.
#[test]
fn a_metal_reflects_its_own_colour() {
	let studio = Studio::without_an_install("appearance-metal-colour");
	for as_content in [false, true] {
		let (metal, plain) = (mirrored(&studio, appearance(), RED, Some(255), as_content), mirrored(&studio, appearance(), RED, Some(0), as_content));
		assert!(metal[0] > 100 && metal[1] < 8 && metal[2] < 8, "{metal:?}");
		assert!(metal[0] > plain[0] * 2, "a metal {metal:?}, a non-metal {plain:?}");
		assert!(plain[1] > 4 && (plain[1] - plain[2]).abs() <= 2, "a non-metal reflects the sky's own colour: {plain:?}");
	}
}

/// SurfaceAppearance.MetalnessMap and SurfaceAppearance.MetalnessMapContent: "When EnvironmentSpecularScale is 0, metalness has no effect."
#[test]
fn metalness_needs_the_environments_reflections() {
	let studio = Studio::without_an_install("appearance-metal-scale");
	for as_content in [false, true] {
		let shown = |shade: u8, specular: f32| {
			let map = grey(&studio, shade);
			let builder = appearance().with_property("ColorMap", studio.flat("color.dds", [200, 120, 60, 255]));
			let builder = if as_content { builder.with_property("MetalnessMapContent", content(&map)) } else { builder.with_property("MetalnessMap", map) };
			let mut scene = lit(card(&studio, builder), |environment| {
				morning(environment);
				environment.ambient = Vec3::splat(0.4);
			});
			under_sky(&studio, &mut scene, [200; 3]);
			scene.environment.environment_specular_scale = specular;
			shoot(&studio, &scene, &view(FRONT, 0.0)).at(0.5, 0.5)
		};
		let apart = |specular: f32| (0..3).map(|channel| (shown(0, specular)[channel] - shown(255, specular)[channel]).abs()).max().unwrap();
		assert!(apart(1.0) > 20, "at 1 a metal looks different: {:?} and {:?}", shown(0, 1.0), shown(255, 1.0));
		assert!(apart(0.0) <= 1, "at 0 it doesn't: {:?} and {:?}", shown(0, 0.0), shown(255, 0.0));
	}
}

/// A metal surface seen close up under a sky with a bright and a dark half, its roughness set by `finish`.
fn reflection(studio: &Studio, builder: &Made, finish: impl FnOnce(Made) -> Made) -> Shot {
	let sky = studio.image("half-sky.dds", 256, &Vec::from_iter((0..256 * 256).map(|index| if index % 256 < 128 { WHITE } else { BLACK })));
	let builder = finish(builder.clone().with_property("ColorMap", grey(studio, 255)).with_property("MetalnessMap", grey(studio, 255)));
	// (a thin part: the camera stands 2 studs from its middle)
	let model = with(surface(studio, builder), "Size", Vector3::new(4.0, 4.0, 0.2));
	let mut scene = lit(model, |_| {});
	under_skybox(&mut scene.environment, &sky);
	let request = ViewRequest { width: 96, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -2.0], target: [0.0; 3], fov: 70.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
	shoot(studio, &scene, &request)
}

fn roughness_blurs(studio: &Studio, builder: &Made) {
	let unset = reflection(studio, builder, |builder| builder);
	for as_content in [false, true] {
		let finished = |map: &ContentId| reflection(studio, builder, |builder| if as_content { builder.with_property("RoughnessMapContent", content(map)) } else { builder.with_property("RoughnessMap", map.clone()) });
		// how many pixels lie between the reflection's bright and its dark half
		let blur = |roughness: u8| {
			let shot = finished(&grey(studio, roughness));
			(4..92).filter(|&x| (21..200).contains(&shot.pixel(x, 44)[0])).count()
		};
		let (smooth, rough, roughest) = (blur(0), blur(110), blur(255));
		assert!(smooth < 12, "a sharp edge in a smooth surface: {smooth} of 88 pixels");
		assert!(rough > 2 * smooth && roughest > rough, "blurrier the rougher: {smooth}, {rough}, {roughest}");
		assert_eq!(unset.furthest(&finished(&ContentId::from(""))), 0, "empty by default");
	}
}

/// Decal.RoughnessMap and Decal.RoughnessMapContent: "A roughness map controls how rough or smooth the surface appears at each point, which in
/// turn determines how sharp or blurry its reflections are.", and "It defaults to an empty content, in which case no roughness map is
/// applied."
#[test]
fn a_decals_roughness_map_blurs_its_reflections() {
	roughness_blurs(&Studio::without_an_install("decal-roughness"), &decal());
}

/// SurfaceAppearance.RoughnessMap and SurfaceAppearance.RoughnessMapContent: "The roughness map is a grayscale image where black pixels
/// correspond to a maximally smooth surface, and white pixels correspond to a maximally rough surface.", and "Reflections on smooth surfaces
/// are sharp and concentrated, while reflections on rough surfaces are more blurry and dispersed."; "Defaults to an empty content, in which case no roughness
/// map is applied."
#[test]
fn a_surface_appearances_roughness_map_blurs_its_reflections() {
	roughness_blurs(&Studio::without_an_install("appearance-roughness"), &appearance());
}

fn normals_turn(studio: &Studio, builder: &Made) {
	for as_content in [false, true] {
		let shown = |normal: Option<[u8; 3]>| {
			let mut builder = builder.clone().with_property("ColorMap", grey(studio, 255));
			if let Some([x, y, z]) = normal {
				let map = studio.flat(&format!("normal-{x}-{y}.dds"), [x, y, z, 255]);
				builder = if as_content { builder.with_property("NormalMapContent", content(&map)) } else { builder.with_property("NormalMap", map) };
			}
			dark(studio, builder, morning)[0]
		};
		assert!((shown(None) - shown(Some([127, 127, 255]))).abs() <= 1, "no map is as a flat one");
		// the sun is up: a surface leaning up is brighter than one leaning down
		let (up, down) = (shown(Some([127, 235, 190])), shown(Some([127, 20, 190])));
		assert!(up > down + 20, "leaning up {up}, down {down}");
		let sun = super::environment::sun_direction(9.0, 30.0);
		let (left, right) = (shown(Some([20, 127, 190])), shown(Some([235, 127, 190])));
		assert!((left - right) as f32 * sun.x.signum() > 20.0, "leaning left {left}, right {right}, the sun at {sun}");
	}
}

/// Decal.NormalMap and Decal.NormalMapContent: "A normal map perturbs the surface normals used in lighting calculations", and "It defaults to
/// an empty content, in which case no normal map is applied."
#[test]
fn a_decals_normal_map_content_turns_its_surface() {
	normals_turn(&Studio::without_an_install("decal-normal-content"), &decal());
}

/// SurfaceAppearance.NormalMapContent: "The normal map is an RGB image that modifies the surface's normal vector used for lighting
/// calculations", "Roblox expects tangent-space normal maps in the "OpenGL format" (the G channel is not inverted)", and "Defaults to an empty
/// content, in which case no normal map is applied."
#[test]
fn a_surface_appearances_normal_map_content_turns_its_surface() {
	normals_turn(&Studio::without_an_install("appearance-normal-content"), &appearance());
}

/// SurfaceAppearance.ColorMap: "This property determines the color and opacity of the surface."
#[test]
fn a_surface_appearances_color_map_is_its_colour() {
	let studio = Studio::without_an_install("appearance-color-map");
	let image = halves(&studio, "two.dds", true, [RED, BLUE]);
	let shot = look(&studio, card(&studio, appearance().with_property("ColorMap", image)), FRONT);
	assert_eq!([hue(shot.at(0.5, 1.0)), hue(shot.at(0.5, -1.0))], [0, 2]);
}

/// SurfaceAppearance.ColorMapContent: "A Content that determines the color and opacity of the surface", and "It defaults to an empty content,
/// in which case no color map is applied."
#[test]
fn a_surface_appearances_color_map_content_is_its_colour() {
	let studio = Studio::without_an_install("appearance-color-content");
	let green = studio.flat("green.dds", GREEN);
	assert_eq!(hue(look(&studio, card(&studio, appearance().with_property("ColorMapContent", content(&green))), FRONT).at(0.5, 0.5)), 1);
	// without one the mesh shows its own colour
	let bare = with(card(&studio, appearance()), "Color", tint([1.0, 0.0, 0.0]));
	assert_eq!(hue(look(&studio, bare, FRONT).at(0.5, 0.5)), 0);
}

/// SurfaceAppearance.TexturePackContent: "It is the backing storage for SurfaceAppearance.TexturePack: when the object is published, the
/// engine bakes its individual texture maps into a single texture pack asset and stores the resulting reference here." An appearance
/// that holds no map of its own and only this pack draws the pack's colour map.
#[test]
fn a_surface_appearances_texture_pack_content_holds_its_maps() {
	let studio = Studio::without_an_install("appearance-texture-pack");
	let green = studio.flat("green.dds", GREEN);
	let pack = format!("<roblox>\n  <texturepack_version>2</texturepack_version>\n  <alphamode>0</alphamode>\n  <tiling>1</tiling>\n  <color>{}</color>\n</roblox>\n", green.as_str());
	let pack = studio.file("pack.xml", pack.as_bytes());
	assert_eq!(hue(look(&studio, card(&studio, appearance().with_property("TexturePackContent", content(&pack))), FRONT).at(0.5, 0.5)), 1);
}

/// Decal.TexturePackContent: "When the Decal is a physically based rendering (PBR) surface, the engine packs its color, normal,
/// roughness, metalness, and emissive maps into a single texture-pack asset and references it here." A decal on a black block that holds
/// no map of its own and only this pack draws the pack's colour map; without the pack it draws nothing.
#[test]
fn a_decals_texture_pack_content_holds_its_maps() {
	let studio = Studio::without_an_install("decal-texture-pack");
	let green = studio.flat("green.dds", GREEN);
	let pack = format!("<roblox>\n  <texturepack_version>2</texturepack_version>\n  <alphamode>0</alphamode>\n  <tiling>1</tiling>\n  <color>{}</color>\n</roblox>\n", green.as_str());
	let pack = studio.file("decal-pack.xml", pack.as_bytes());
	assert_eq!(hue(look(&studio, plate(decal().with_property("TexturePackContent", content(&pack))), FRONT).at(0.5, 0.5)), 1);
	assert!(!look(&studio, plate(decal()), FRONT).drawn(0.5, 0.5));
}

/// SurfaceAppearance.TexturePackContent: "Defaults to an empty content." Without a pack or individual maps the mesh
/// keeps its colour, just as with an explicit Content.none.
#[test]
fn a_surface_appearances_texture_pack_is_empty_by_default() {
	let studio = Studio::without_an_install("appearance-pack-default");
	let shown = |surface| {
		let model = with(card(&studio, surface), "Color", tint([0.0, 0.0, 1.0]));
		let scene = lit(model, daylight);
		assert!(scene.parts[0].surface_appearance.as_ref().unwrap().texture_pack.is_none());
		shoot(&studio, &scene, &view(FRONT, 0.0))
	};
	let bare = shown(appearance());
	assert_eq!(hue(bare.at(0.5, 0.5)), 2);
	assert_eq!(bare.furthest(&shown(appearance().with_property("TexturePackContent", Content::none()))), 0);
}

/// Decal.TexturePackContent: "Defaults to an empty content." With no maps, a second decal above a two-colour one
/// leaves the entire lower image visible, whether its pack is omitted or explicitly empty.
#[test]
fn a_decals_texture_pack_is_empty_by_default() {
	let studio = Studio::without_an_install("decal-pack-default");
	let image = halves(&studio, "two.dds", true, [RED, BLUE]);
	let lower = || plate(decal().with_property("ColorMap", image.clone()));
	let alone = look(&studio, lower(), FRONT);
	assert_eq!([hue(alone.at(0.5, 1.0)), hue(alone.at(0.5, -1.0))], [0, 2]);
	for upper in [decal(), decal().with_property("TexturePackContent", Content::none())] {
		let mut model = lower();
		let part = body(&model);
		model.child(part, upper.with_property("ZIndex", 1i32));
		let scene = lit(model, daylight);
		assert_eq!(scene.parts[0].decals.len(), 1);
		assert_eq!(alone.furthest(&shoot(&studio, &scene, &view(FRONT, 0.0))), 0);
	}
}

/// SurfaceAppearance.Color: "Applies a tint to your existing colormap." A yellow map under a cyan tint is green.
#[test]
fn a_surface_appearances_color_tints_its_map() {
	let studio = Studio::without_an_install("appearance-color");
	let (white, yellow) = (studio.flat("white.dds", WHITE), studio.flat("yellow.dds", [255, 255, 0, 255]));
	let shown = |map: &ContentId, color: [f32; 3]| look(&studio, card(&studio, appearance().with_property("ColorMap", map.clone()).with_property("Color", tint(color))), FRONT).at(0.5, 0.5);
	assert_eq!(hue(shown(&white, [0.0, 0.0, 1.0])), 2);
	assert_eq!(hue(shown(&yellow, [0.0, 1.0, 1.0])), 1);
}

/// A blue card whose red colour map has this alpha in its lower half, its upper and lower half's colours and the background's, over a white
/// and over a black one.
fn alpha_halves(studio: &Studio, mode: u32, alpha: u8, transparency: f32) -> [[[i32; 3]; 3]; 2] {
	let map = halves(studio, &format!("alpha-{alpha}.dds"), true, [RED, [255, 0, 0, alpha]]);
	[1.0, 0.0].map(|background| {
		let model = card(studio, appearance().with_property("ColorMap", map.clone()).with_property("AlphaMode", Enum::from_u32(mode)));
		let model = with(with(model, "Color", tint([0.0, 0.0, 1.0])), "Transparency", transparency);
		let shot = shoot(studio, &lit(model, daylight), &view(FRONT, background));
		[shot.at(0.5, 1.0), shot.at(0.5, -1.0), shot.behind()]
	})
}

/// SurfaceAppearance.AlphaMode: "This property determines how the alpha channel of the ColorMap is used." Enum.AlphaMode.Overlay: "Overlays
/// the ColorMap on top of the underlying part color based on the map's alpha channel."
#[test]
fn an_overlay_shows_the_part_colour_where_the_map_is_transparent() {
	let [[opaque, clear, _], [_, clear_over_black, _]] = alpha_halves(&Studio::without_an_install("alpha-overlay"), 0, 0, 0.0);
	assert_eq!([hue(opaque), hue(clear)], [0, 2], "the map's red and the part's blue");
	assert_eq!(clear, clear_over_black, "nothing behind it shows");
}

/// Enum.AlphaMode.Transparency: "Uses the ColorMap alpha channel to control the transparency of the surface."
#[test]
fn a_transparent_map_shows_what_is_behind() {
	let [[opaque, clear, white], [_, clear_over_black, black]] = alpha_halves(&Studio::without_an_install("alpha-transparency"), 1, 0, 0.0);
	assert_eq!(hue(opaque), 0);
	assert!(white[0] > black[0] + 100);
	assert_eq!([clear, clear_over_black], [white, black], "the background alone");
}

/// SurfaceAppearance.AlphaMode: "When set to Transparency and the MeshPart.Transparency is set to 0, opaque pixels in the ColorMap will render
/// as completely opaque in the 3D scene."
#[test]
fn opaque_pixels_of_a_transparent_map_are_opaque() {
	let [[over_white, ..], [over_black, ..]] = alpha_halves(&Studio::without_an_install("alpha-opaque"), 1, 0, 0.0);
	assert_eq!(over_white, over_black, "nothing behind an opaque pixel shows");
}

/// SurfaceAppearance.AlphaMode: "When set to Transparency and the MeshPart.Transparency is set to at least 0.02, a different blending method is
/// used that can better represent smooth transparency gradients and soft edges." The background shows in proportion to the map's alpha.
#[test]
fn a_slightly_transparent_parts_map_fades_smoothly() {
	let studio = Studio::without_an_install("alpha-smooth");
	let shares = [0u8, 64, 128, 192, 255].map(|alpha| {
		let [[_, over_white, white], [_, over_black, black]] = alpha_halves(&studio, 1, alpha, 0.02);
		(over_white[1] - over_black[1]) as f32 / (white[1] - black[1]) as f32
	});
	assert!(shares[0] > 0.98 && shares[4] < 0.12 && shares.windows(2).all(|pair| pair[0] > pair[1] + 0.1), "{shares:?}");
}

/// Enum.AlphaMode.TintMask: "Uses the ColorMap alpha channel to control the amount of Color tinting."
#[test]
fn a_tint_mask_tints_by_the_maps_alpha() {
	let studio = Studio::without_an_install("alpha-tint-mask");
	let shown = |alpha: u8| {
		let map = studio.flat(&format!("mask-{alpha}.dds"), [255, 255, 255, alpha]);
		look(&studio, card(&studio, appearance().with_property("ColorMap", map).with_property("AlphaMode", Enum::from_u32(2)).with_property("Color", tint([1.0, 0.0, 0.0]))), FRONT).at(0.5, 0.5)
	};
	let (none, half, full) = (shown(0), shown(128), shown(255));
	assert!((none[0] - none[1]).abs() <= 2 && none[1] > 100, "the map's own white: {none:?}");
	assert_eq!(hue(full), 0);
	assert!(half[1] < none[1] - 20 && half[1] > full[1] + 20, "half the tint: {half:?}");
}

/// SurfaceAppearance.ResampleMode: "When set to the default ResamplerMode.Default, the textures smooth out using bilinear filtering when
/// displayed larger or smaller than their size in texture memory.", and "Defaults to Enum.ResamplerMode.Default."
/// Enum.ResamplerMode.Default: "Bilinear filtering of the four near pixels in the image."
#[test]
fn a_surface_appearance_blends_its_pixels_by_default() {
	let studio = Studio::without_an_install("appearance-bilinear");
	let map = studio.image("two.dds", 2, &[WHITE, BLACK, WHITE, BLACK]);
	let shown = |mode: Option<u32>| {
		let mut builder = appearance().with_property("ColorMap", map.clone());
		if let Some(mode) = mode {
			builder = builder.with_property("ResampleMode", Enum::from_u32(mode));
		}
		look(&studio, card(&studio, builder), FRONT)
	};
	assert_eq!(shown(None).furthest(&shown(Some(0))), 0);
	// between the two pixels' middles, a stud either side of the picture's
	let row: Vec<i32> = (34..62).map(|x| shown(None).pixel(x, 44)[0]).collect();
	let falls = row.windows(2).all(|pair| pair[0] >= pair[1]);
	let rises = row.windows(2).all(|pair| pair[0] <= pair[1]);
	assert!(falls || rises, "an even ramp between the two pixels: {row:?}");
	assert!(between(&shown(None)) > 10);
}

/// SurfaceAppearance.ResampleMode: "When set to Pixelated, the textures preserve the sharp edges of pixels using nearest-neighbor filtering."
/// Enum.ResamplerMode.Pixelated: "Nearest neighbor filtering of the closest pixel in the image."
#[test]
fn a_pixelated_surface_appearance_keeps_its_pixels() {
	let studio = Studio::without_an_install("appearance-pixelated");
	let map = studio.image("four.dds", 2, &[RED, GREEN, BLUE, WHITE]);
	let shot = look(&studio, card(&studio, appearance().with_property("ColorMap", map).with_property("ResampleMode", Enum::from_u32(1))), FRONT);
	for (right, up) in [(-1.0f32, 1.0f32), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)] {
		// each pixel is one colour from its middle to its corners
		let middle = shot.at(right, up);
		for (x, y) in [(-0.8, -0.8), (0.8, -0.8), (-0.8, 0.8), (0.8, 0.8)] {
			let corner = shot.at(right + x, up + y);
			assert!((0..3).all(|channel| (corner[channel] - middle[channel]).abs() <= 2), "{corner:?} in a corner of the pixel whose middle is {middle:?}");
		}
	}
	assert!(between(&shot) <= 2);
}

mod mapped_reflections;
