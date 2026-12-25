// parity-page: measured-rules group="Size and distance culls by what a part draws"
//! What a low graphics quality level leaves out for being small or far, against an unmodified Studio (studio-public-api
//! mesh-size-cull/size.luau and mesh-size-cull/distance.luau, Studio 0.751.0.7511598, quality level 1, a 2734 x 1236 view): Edit mode in
//! two takes and, for the sizes, a playtest's client, alike to within 1 of 255. The box in world axes round what a part draws decides it,
//! wherever the part itself is, for a SpecialMesh (FileMesh, Brick, Sphere, Cylinder, Wedge, Head), a BlockMesh, a plain part, a MeshPart
//! and a union.

use std::collections::BTreeSet;
use std::f32::consts::FRAC_PI_4;
use std::sync::Arc;

use glam::{Affine3A, Vec3};
use rbx_dom_weak::types::{ContentId, Enum, Vector3};

use super::camera::CameraSpec;
use super::docs_meshes_tests::{WHITE, mesh_file, square, union_data};
use super::documented_tests::{Made, Studio, daylight, lit};
use super::{Background, ViewRequest};
use crate::lod::Lod;
use crate::scene::build::{ModelBuilder, PartSpec, cframe};
use crate::scene::extract::mesh_type;

fn vector(value: Vec3) -> Vector3 {
	Vector3::new(value.x, value.y, value.z)
}

/// A white part.
fn part(name: &str, at: Affine3A, size: Vec3) -> PartSpec {
	PartSpec { name: name.into(), cframe: at, size, color: [255; 3], cast_shadow: false, ..Default::default() }
}

/// A SpecialMesh of this MeshType, or a BlockMesh, that draws at `scale` and `offset`.
fn special(kind: u32, scale: Vec3, offset: Vec3) -> Made {
	let mesh = if kind == mesh_type::BLOCK_MESH { Made::new("BlockMesh") } else { Made::new("SpecialMesh").with_property("MeshType", Enum::from_u32(kind)) };
	mesh.with_property("Scale", vector(scale)).with_property("Offset", vector(offset))
}

/// Mesh files of the 4-stud square that faces a part's front: in the mesh's middle, and a stud behind it.
fn squares(studio: &Studio) -> [ContentId; 2] {
	let mut behind = square(WHITE);
	behind.corners.iter_mut().for_each(|corner| corner.z = 1.0);
	[studio.file("square.mesh", &mesh_file(&[vec![square(WHITE)]], false)), studio.file("behind.mesh", &mesh_file(&[vec![behind]], false))]
}

/// The names of the parts that show from `distance` studs before the origin, in a view `tall` studs high there, and how many the view left
/// out, with the parts and the camera moved `along` X.
fn shown(studio: &Studio, model: ModelBuilder, along: f32, distance: f32, tall: f32, level: ViewRequest) -> (BTreeSet<String>, usize) {
	let mut scene = lit(model, daylight);
	scene.parts.iter_mut().for_each(|part| Arc::make_mut(part).cframe.translation.x += along);
	let fov = 2.0 * (tall * 0.5 / distance).atan().to_degrees();
	let camera = CameraSpec::LookAt { eye: [along, 0.0, -distance], target: [along, 0.0, 0.0], fov };
	let request = ViewRequest { width: 1000, height: 1000, camera, background: Background::Color([0.0; 3]), bloom: false, ids: true, ..level };
	let (images, _) = studio.renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
	let drawn = images[0].ids.as_ref().unwrap().iter().zip(images[0].rgba.chunks_exact(4)).filter(|(id, color)| **id > 0 && color[..3] > [60; 3][..]);
	let names = drawn.map(|(&id, _)| id).collect::<BTreeSet<_>>().into_iter().map(|id| scene.parts[id as usize - 1].path.rsplit('.').next().unwrap().to_owned()).collect();
	(names, images[0].lod.as_ref().unwrap().culled)
}

/// One of each kind of thing, `measure` its size as the cull takes it before it turns: the diagonal of its box times 3,780, over its
/// distance times the tangent of half the field of view. Returns the names of those that are turned and of the others.
fn one_of_each(studio: &Studio, model: &mut ModelBuilder, measure: f32, column: f32, tangent_by_distance: f32) -> [Vec<String>; 2] {
	let diagonal = measure * tangent_by_distance / 3780.0;
	let [middle, behind] = squares(studio);
	let (cube, bar) = (Vec3::ONE.normalize(), Vec3::new(12.0, 1.0, 1.0).normalize());
	let mut names = [Vec::new(), Vec::new()];
	let mut row = 0;
	let mut place = |name: &str, turned: bool| {
		let name = format!("{name} {measure}");
		names[usize::from(!turned)].push(name.clone());
		row += 1;
		let turn = if turned { Affine3A::from_rotation_z(FRAC_PI_4) } else { Affine3A::IDENTITY };
		(name, Affine3A::from_translation(Vec3::new(column, 13.0 - 1.3 * row as f32, 0.0)) * turn)
	};
	for (name, turned) in [("Part", false), ("Part turned", true)] {
		let (name, at) = place(name, turned);
		model.part(&part(&name, at, cube * diagonal));
	}
	// a flat square on parts far smaller and far larger than it, at the part, away from it by its Offset, and 80 studs behind and before
	// the part by where it is in its file
	let flat = diagonal / 32f32.sqrt();
	for (name, turned, size, file, depth, offset) in [
		("FileMesh on a small part", false, 0.05, &middle, 1.0, 0.0),
		("FileMesh on a large part", false, 20.0, &middle, 1.0, 0.0),
		("FileMesh turned", true, 0.05, &middle, 1.0, 0.0),
		("FileMesh by its Offset", false, 0.05, &middle, 1.0, -40.0),
		("FileMesh 80 studs behind its part", false, 0.05, &behind, 80.0, 0.0),
		("FileMesh 80 studs before its part", false, 0.05, &behind, -80.0, 0.0),
	] {
		let (name, at) = place(name, turned);
		let away = if std::ptr::eq(file, &behind) { depth } else { offset };
		let body = model.part(&part(&name, at * Affine3A::from_translation(Vec3::Z * -away), Vec3::splat(size)));
		model.child(body, special(mesh_type::FILE_MESH, Vec3::new(flat, flat, depth), Vec3::Z * offset).with_property("MeshId", file.clone()));
	}
	for (name, size, kind, shape, offset) in [
		("Brick", 0.05, mesh_type::BRICK, cube, 0.0),
		("Brick by its Offset", 20.0, mesh_type::BRICK, cube, -40.0),
		("Sphere", 0.05, mesh_type::SPHERE, cube, 0.0),
		("Cylinder", 20.0, mesh_type::CYLINDER, cube, 0.0),
		("Wedge", 0.05, mesh_type::WEDGE, cube, 0.0),
		("Head", 0.05, mesh_type::HEAD, cube, 0.0),
		("BlockMesh", 20.0, mesh_type::BLOCK_MESH, cube, 0.0),
		("Brick bar", 0.05, mesh_type::BRICK, bar, 0.0),
	] {
		let (name, at) = place(name, false);
		let body = model.part(&part(&name, at * Affine3A::from_translation(Vec3::Z * -offset), Vec3::splat(size)));
		model.child(body, special(kind, shape * diagonal / size, Vec3::Z * offset));
	}
	let side = diagonal / 2f32.sqrt();
	let size = Vec3::new(side, side, 0.05);
	let (name, at) = place("MeshPart turned", true);
	let body = model.part(&PartSpec { class: "MeshPart", ..part(&name, at, size) });
	model.set(body, "MeshId", middle.clone());
	model.set(body, "InitialSize", Vector3::new(4.0, 4.0, 0.05));
	let (name, at) = place("Union turned", true);
	let root = model.model;
	let union = Made::new("UnionOperation").with_property("CFrame", cframe(at)).with_property("Size", vector(size)).with_property("InitialSize", Vector3::new(4.0, 4.0, 0.05));
	let body = model.child(root, union.with_property("MeshData", union_data(&[vec![square(WHITE)]])));
	model.dom.get_by_ref_mut(body).unwrap().name = name;
	names
}

/// Level 1 draws a thing by the size of what it draws: in Studio 0.751 each kind here at a measure of 60 (the diagonal of its box times
/// 3,780, over its distance times the tangent of half the field of view) shows and at 44 doesn't, on a 0.05-stud part, on a 20-stud
/// one, and with its part tens of studs from it. Turned 45 degrees it shows at 44 too and not at 32: the box is the one in world axes.
/// 10,000 studs from the world's origin as well (not recorded), where a draw's clip box is wider than what it draws.
#[test]
fn a_part_too_small_to_draw_is_one_that_draws_too_small() {
	let studio = Studio::without_an_install("mesh-size-cull");
	let (distance, tall) = (250.0, 28.0);
	for along in [0.0, 10_000.0] {
		let mut model = ModelBuilder::new("Docs");
		let mut names = |measure: f32, column: f32| one_of_each(&studio, &mut model, measure, column, tall * 0.5);
		let ([turned_32, straight_32], [turned_44, straight_44], [turned_60, straight_60]) = (names(32.0, -6.0), names(44.0, 0.0), names(60.0, 6.0));
		let expected: BTreeSet<String> = [turned_44, turned_60, straight_60].concat().into_iter().collect();
		let hidden = [turned_32, straight_32, straight_44].concat();
		let (drawn, culled) = shown(&studio, model, along, distance, tall, ViewRequest { quality: Some(1), ..Default::default() });
		assert!(drawn == expected, "{along} studs along X: missing {:?}, not left out {:?}", expected.difference(&drawn).collect::<Vec<_>>(), drawn.difference(&expected).collect::<Vec<_>>());
		assert_eq!(culled, hidden.len());
	}
}

/// `--lod roblox:1` goes by the same box: a mesh that is well over its size cull shows on a 0.05-stud part, one well under it doesn't on
/// a 20-stud part.
#[test]
fn the_edit_qualitys_size_cull_goes_by_what_a_part_draws_too() {
	let studio = Studio::without_an_install("mesh-size-cull-lod");
	let (distance, tall) = (250.0, 28.0);
	let [middle, _] = squares(&studio);
	let mut model = ModelBuilder::new("Docs");
	for (name, column, measure, size) in [("large", -2.0, 60.0, 0.05), ("small", 2.0, 14.0, 20.0)] {
		let flat = measure * tall * 0.5 / 3780.0 / 32f32.sqrt();
		let body = model.part(&part(name, Affine3A::from_translation(Vec3::X * column), Vec3::splat(size)));
		model.child(body, special(mesh_type::FILE_MESH, Vec3::new(flat, flat, 1.0), Vec3::ZERO).with_property("MeshId", middle.clone()));
	}
	let (drawn, culled) = shown(&studio, model, 0.0, distance, tall, ViewRequest { lod: Some(Lod { quality: 1, cull: true }), ..Default::default() });
	assert_eq!((drawn.into_iter().collect::<Vec<_>>(), culled), (vec!["large".to_owned()], 1));
}

/// Level 1 draws nothing from 500 studs on, by the distance to what a thing draws: in Studio 0.751 a 12-stud square whose nearest point is
/// 499.89 studs off shows and one 500.43 studs off doesn't, with its part there too, 160 studs nearer and 160 studs farther.
#[test]
fn the_view_distance_ends_by_what_a_part_draws() {
	let studio = Studio::without_an_install("mesh-view-distance");
	let [_, behind] = squares(&studio);
	let mut model = ModelBuilder::new("Docs");
	let mut names = [Vec::new(), Vec::new()];
	for (hidden, distance) in [(0, 497.0), (1, 503.0)] {
		for (row, (kind, away)) in [("a part", None), ("a mesh at its part", Some(0.05)), ("a mesh behind its part", Some(160.0)), ("a mesh before its part", Some(-160.0))].into_iter().enumerate() {
			let name = format!("{kind} {distance} studs off");
			let at = Vec3::new(hidden as f32 * 16.0 - 8.0, 24.0 - 16.0 * row as f32, distance - 500.0);
			match away {
				None => model.part(&part(&name, Affine3A::from_translation(at), Vec3::new(12.0, 12.0, 0.05))),
				Some(away) => {
					let body = model.part(&part(&name, Affine3A::from_translation(at - Vec3::Z * away), Vec3::splat(0.05)));
					model.child(body, special(mesh_type::FILE_MESH, Vec3::new(3.0, 3.0, away), Vec3::ZERO).with_property("MeshId", behind.clone()))
				}
			};
			names[hidden].push(name);
		}
	}
	let [expected, hidden] = names.map(|names| names.into_iter().collect::<BTreeSet<_>>());
	let (drawn, culled) = shown(&studio, model, 0.0, 500.0, 70.0, ViewRequest { quality: Some(1), ..Default::default() });
	assert_eq!((drawn, culled), (expected, hidden.len()));
}
