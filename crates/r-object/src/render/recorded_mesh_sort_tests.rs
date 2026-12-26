// parity-page: measured-rules group="Draw order of FileMeshes far from their parts"
//! Which of two overlapping surfaces shows on top when one is a FileMesh drawn far from its part, and how a depth of field blurs one,
//! against an unmodified Studio in Edit mode, recorded through its documented scripting API and screen captures (studio-public-api
//! filemesh-sort: sort.luau, cells.luau, cells-near.luau and depth-of-field.luau, two takes each from separate sessions, Studio
//! 0.751.0.7511598), graphics quality level 21. The recordings draw meshes Studio comes with whose boxes lie far from their origins;
//! the meshes here are the tests' own, laid out much as those are.

use super::fixture_state::{FixtureState, file_uri};
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use crate::scene::environment::PostEffect;
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Color3, ContentId, Enum, Ref, Vector3};

#[doc(hidden)]
#[cfg(test)]
pub use r_object_test_kit::render::recorded_mesh_sort_tests::in_test_kit;
pub(crate) use in_test_kit::squares;

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
/// The middle of the card's mesh ([`Stage::card`]), a square 128 across, as the recordings' mesh lies about its origin
const CARD_MIDDLE: Vec3 = Vec3::new(96.0, 384.0, 80.0);

struct Stage {
	renderer: Renderer,
	state: FixtureState,
	card: String,
}

impl Stage {
	const SIZE: (u32, u32) = (640, 384);

	fn new(name: &str) -> Self {
		let state = FixtureState::new(name);
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(crate::render::test_gpu(), assets).expect("a renderer");
		let mut stage = Self { renderer, state, card: String::new() };
		stage.card = stage.mesh("card.mesh", &[(CARD_MIDDLE, 64.0)]);
		stage
	}

	fn mesh(&self, name: &str, shape: &[(Vec3, f32)]) -> String {
		let path = self.state.path().join(name);
		std::fs::write(&path, squares(shape)).unwrap();
		file_uri(&path)
	}

	/// A part 1 stud across drawn by the FileMesh `mesh`.
	fn part(model: &mut ModelBuilder, cframe: Affine3A, color: [u8; 3], transparency: f32, mesh: &str, scale: Vec3, offset: Vec3) -> Ref {
		let vector = |v: Vec3| Vector3::new(v.x, v.y, v.z);
		let part = model.part(&PartSpec { name: "Card".into(), cframe, size: Vec3::ONE, color, transparency, cast_shadow: false, ..Default::default() });
		let kind = Enum::from_u32(crate::scene::extract::mesh_type::FILE_MESH);
		model.child(part, InstanceBuilder::new("SpecialMesh").with_property("MeshType", kind).with_property("MeshId", ContentId::from(mesh)).with_property("Scale", vector(scale)).with_property("Offset", vector(offset)));
		part
	}

	/// The pixels at `points`, seen from `eye` towards the middle under `effects`.
	fn pixels(&self, model: ModelBuilder, effects: Vec<PostEffect>, eye: [f32; 3], points: &[Vec3]) -> Vec<[u8; 3]> {
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.environment.effects = effects;
		let (width, height) = Self::SIZE;
		let camera = CameraSpec::LookAt { eye, target: [0.0; 3], fov: 24.0 };
		let project = camera.place(None, width, height).view_projection(width as f32 / height as f32);
		let view = ViewRequest { width, height, camera, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		let (images, _) = self.renderer.render(&scene, &[view]).unwrap();
		let pixel = |point: &Vec3| {
			let clip = project * point.extend(1.0);
			let (x, y) = (((clip.x / clip.w * 0.5 + 0.5) * width as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * height as f32) as usize);
			images[0].rgba[(y * width as usize + x) * 4..][..3].try_into().unwrap()
		};
		points.iter().map(pixel).collect()
	}
}

/// The colour on top in a pixel: neither where none clearly leads, as where nothing is drawn.
fn top(pixel: &[u8; 3]) -> &'static str {
	match i32::from(pixel[0]) - i32::from(pixel[2]) {
		20.. => "red",
		..=-20 => "blue",
		_ => "neither",
	}
}

/// A see-through SpecialMesh of type FileMesh sorts by the middle of its mesh's box, where the part's CFrame and the mesh's Offset and
/// Scale draw it, whichever way and however far its part is: in Studio a red one draws over a blue block of its Transparency 0.05
/// studs and more behind that middle, and under one 0.05 studs and more before it. So for a card 40 studs before its part, one 40
/// behind it, one 40 before it half by its Offset, one turned 45 degrees with its part, and one drawn by a Decal alone; and for a mesh
/// of two sheets, only the further one over the blocks (Studio's 4.35 studs behind the middle, its part 154 behind; the one here 2
/// behind with a quarter of the mesh's vertices, its part 160 behind). A sort by the part, by the sheet or by the mean of the vertices
/// draws them in another order.
#[test]
fn a_see_through_file_mesh_sorts_by_the_middle_of_its_meshs_box() {
	const DEPTHS: [f32; 6] = [-1.0, -0.2, -0.05, 0.05, 0.2, 1.0];
	let stage = Stage::new("file-mesh-sort");
	let beside = (Vec3::new(192.0, 0.0, 16.2), 16.0);
	let sheets = stage.mesh("sheets.mesh", &[(Vec3::new(0.0, 0.0, 15.8), 64.0), beside, beside, beside]);
	let white = stage.state.path().join("white.png");
	crate::output::write_png(&white, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
	struct Row<'a> {
		name: &'static str,
		mesh: &'a str,
		/// The mesh's point drawn at the cell's lower left: the middle of what shows there, at the depth of the box's middle
		pin: Vec3,
		scale: Vec3,
		offset: Vec3,
		turn: f32,
		decal: bool,
	}
	let row = |name, depth: f32| Row { name, mesh: &stage.card, pin: CARD_MIDDLE, scale: Vec3::new(3.0 / 128.0, 2.5 / 128.0, depth), offset: Vec3::ZERO, turn: 0.0, decal: false };
	let rows = [
		row("before its part", 0.5),
		row("behind its part", -0.5),
		Row { offset: Vec3::Z * 20.0, ..row("half by its Offset", 0.25) },
		Row { turn: 45.0f32.to_radians(), scale: Vec3::new(4.5 / 128.0, 2.5 / 128.0, 0.5), ..row("turned", 0.5) },
		Row { decal: true, ..row("a Decal", 0.5) },
		Row { mesh: &sheets, pin: Vec3::Z * 16.0, ..row("two sheets", 10.0) },
	];
	let cell = |row: usize, column: usize| Vec3::new((column as f32 - 2.5) * 7.0, (2.5 - row as f32) * 5.0, 0.0);
	let mut model = ModelBuilder::new("Sort");
	let mut points = Vec::new();
	for (r, row) in rows.iter().enumerate() {
		for (c, depth) in DEPTHS.into_iter().enumerate() {
			let turn = Affine3A::from_rotation_y(row.turn);
			let at = cell(r, c) - Vec3::new(0.7, 0.4, 0.0) - turn.transform_vector3(row.pin * row.scale + row.offset);
			let red = Stage::part(&mut model, Affine3A::from_translation(at) * turn, RED, if row.decal { 1.0 } else { 0.3 }, row.mesh, row.scale, row.offset);
			if row.decal {
				model.child(red, InstanceBuilder::new("Decal").with_property("Texture", ContentId::from(file_uri(&white))).with_property("Color3", Color3::new(1.0, 0.0, 0.0)).with_property("Transparency", 0.3f32));
			}
			let blue = Affine3A::from_translation(cell(r, c) + Vec3::new(0.7, 0.4, depth));
			model.part(&PartSpec { name: "Block".into(), cframe: blue, size: Vec3::new(3.0, 2.5, 0.05), color: BLUE, transparency: 0.3, cast_shadow: false, ..Default::default() });
			points.push(cell(r, c));
		}
	}
	let pixels = stage.pixels(model, vec![], [0.0, 0.0, 80.0], &points);
	for (row, pixels) in rows.iter().zip(pixels.chunks(DEPTHS.len())) {
		assert!(pixels.iter().all(|pixel| pixel[0].min(pixel[2]) > 20), "{}: each shows through the other: {pixels:?}", row.name);
		let drawn: Vec<&str> = pixels.iter().map(top).collect();
		assert_eq!(drawn, ["red", "red", "red", "blue", "blue", "blue"], "{}: on top, the block {DEPTHS:?} studs before the middle of the mesh's box", row.name);
	}
}

/// A depth of field blurs a see-through FileMesh by how far its mesh is, not its part: in Studio, with all that is more than 22 studs out
/// blurred, one drawn 20 studs out stays sharp with its part 80 studs behind it, and one drawn 80 studs out blurs with its part beside
/// the camera, each as a block there and a FileMesh with its part 1.25 studs behind it do.
#[test]
fn a_depth_of_field_blurs_a_file_mesh_by_where_its_mesh_is() {
	const EYE: Vec3 = Vec3::new(0.0, 0.0, 50.0);
	let stage = Stage::new("file-mesh-field");
	let mut model = ModelBuilder::new("Field");
	let mut points = Vec::new();
	for (r, distance) in [20.0f32, 80.0].into_iter().enumerate() {
		for (c, depth) in [None, Some(1.0 / 64.0), Some([1.0, -1.0][r])].into_iter().enumerate() {
			let side = distance / 10.0;
			let middle = EYE + Vec3::new((c as f32 - 1.0) * 0.2, (0.5 - r as f32) * 0.2, -1.0) * distance;
			if let Some(depth) = depth {
				let scale = Vec3::new(side / 128.0, side / 128.0, depth);
				Stage::part(&mut model, Affine3A::from_translation(middle - CARD_MIDDLE * scale), RED, 0.3, &stage.card, scale, Vec3::ZERO);
			} else {
				model.part(&PartSpec { name: "Block".into(), cframe: Affine3A::from_translation(middle), size: Vec3::new(side, side, 0.05), color: RED, transparency: 0.3, cast_shadow: false, ..Default::default() });
			}
			// its middle, and the first pixel outside its left edge
			points.push(middle);
			points.push(middle - Vec3::X * (side * 0.5 + distance * 2.0 * 12.0f32.to_radians().tan() / Stage::SIZE.1 as f32));
		}
	}
	let field = PostEffect::DepthOfField { far_intensity: 1.0, focus_distance: 20.0, in_focus_radius: 2.0, near_intensity: 0.0 };
	let pixels = stage.pixels(model, vec![field], EYE.into(), &points);
	assert!(pixels.iter().step_by(2).all(|middle| top(middle) == "red"), "each is drawn: {pixels:?}");
	let beside: Vec<u8> = pixels.iter().skip(1).step_by(2).map(|pixel| pixel[0]).collect();
	assert!(beside[..3].iter().all(|&red| red < 3), "20 studs out nothing of them spreads past their edges: {beside:?}");
	assert!(beside[3..].iter().all(|&red| red > 6), "80 studs out each spreads past its edge: {beside:?}");
}

/// Opaque FileMeshes in one plane go by their parts' world cells along X (128 studs from 0), not their meshes': in Studio, with the parts
/// in two cells, 80 studs from the plane or 3, the same one shows whichever was made first; with both in one cell, the one made last.
/// Which of two cells shows is not the same in every recording (docs/rendering.md, Coplanar faces), so it is left open here.
#[test]
fn opaque_file_meshes_in_one_plane_go_by_their_parts_cells() {
	let stage = Stage::new("file-mesh-cells");
	let mut model = ModelBuilder::new("Cells");
	let mut points = Vec::new();
	// each: the plane along X, and the red mesh's Scale along its Z (the blue one's part is 1.25 studs before the plane)
	let columns = [(2.0, 1.0 / 64.0), (-2.0, 1.0 / 64.0), (2.0, 1.0), (-2.0, -1.0)];
	for (c, (plane, depth)) in columns.into_iter().enumerate() {
		for (r, red_first) in [true, false].into_iter().enumerate() {
			let middle = Vec3::new(plane, (0.5 - r as f32) * 6.0, (c as f32 - 1.5) * 7.0);
			// (the mesh's Z along the world's X, exactly, so that the two lie in one plane)
			let turn = glam::Mat3A::from_cols(glam::Vec3A::NEG_Z, glam::Vec3A::Y, glam::Vec3A::X);
			let mut card = |color, depth: f32, aside: Vec3| {
				let scale = Vec3::new(3.0 / 128.0, 2.5 / 128.0, depth);
				let at = middle + aside - Vec3::from(turn * glam::Vec3A::from(CARD_MIDDLE * scale));
				Stage::part(&mut model, Affine3A::from_mat3_translation(turn.into(), at), color, 0.0, &stage.card, scale, Vec3::ZERO);
			};
			let (red, blue) = ((RED, depth, Vec3::new(0.0, -0.4, -0.7)), (BLUE, 1.0 / 64.0, Vec3::new(0.0, 0.4, 0.7)));
			for (color, depth, aside) in if red_first { [red, blue] } else { [blue, red] } {
				card(color, depth, aside);
			}
			points.push(middle);
		}
	}
	let drawn: Vec<&str> = stage.pixels(model, vec![], [50.0, 0.0, 0.0], &points).iter().map(top).collect();
	assert!(!drawn.contains(&"neither"), "one of them shows in each: {drawn:?}");
	assert_eq!(drawn[..4], ["blue", "red", "blue", "red"], "both parts in one cell: the one made last");
	assert_eq!(drawn[4], drawn[5], "the red one's part in the cell before the plane's: the same one, whichever was made first");
	assert_eq!(drawn[6], drawn[7], "the red one's part in the cell after the plane's: the same one, whichever was made first");
}
