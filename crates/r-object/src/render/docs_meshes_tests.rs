//! What Roblox's documentation states about how meshes and solid modeled parts look.
//! The pages are those of create.roblox.com/docs, from github.com/Roblox/creator-docs at 998990ac. Each test quotes the
//! sentence its expected picture comes from.

use glam::{Affine3A, Vec3};
use rbx_dom_weak::types::{BinaryString, BrickColor, Color3, Content, ContentId, Enum, Ref, Vector3};

use super::camera::CameraSpec;
use super::docs_parts_tests::{FRONT, Shot, body, look, one, outline, shoot, view};
use super::documented_tests::{Made, Studio, daylight, lit};
use super::{Background, ViewRequest};
use crate::lod::Lod;
use crate::scene::build::{ModelBuilder, PartSpec, cframe};

/// A flat four-cornered face of a mesh file: its corners counterclockwise seen from where `normal` points.
#[derive(Clone)]
#[doc(hidden)]
pub struct Face {
	#[doc(hidden)]
	pub corners: [Vec3; 4],
	normal: Vec3,
	color: [u8; 4],
}

/// The square from -2 to 2 studs across and up, facing -Z (a part's front).
#[doc(hidden)]
pub fn square(color: [u8; 4]) -> Face {
	Face { corners: [Vec3::new(-2.0, -2.0, 0.0), Vec3::new(-2.0, 2.0, 0.0), Vec3::new(2.0, 2.0, 0.0), Vec3::new(2.0, -2.0, 0.0)], normal: Vec3::NEG_Z, color }
}

fn put(bytes: &mut Vec<u8>, values: &[f32]) {
	values.iter().for_each(|value| bytes.extend_from_slice(&value.to_le_bytes()));
}

fn put_u32(bytes: &mut Vec<u8>, values: &[u32]) {
	values.iter().for_each(|value| bytes.extend_from_slice(&value.to_le_bytes()));
}

fn put_u16(bytes: &mut Vec<u8>, values: &[u16]) {
	values.iter().for_each(|value| bytes.extend_from_slice(&value.to_le_bytes()));
}

/// A FileMesh 4.01 with these levels of detail, the finest first, all of them marked high quality. With `tip`, the corners above the
/// middle belong to a bone Tip there and the rest to a bone Root.
#[doc(hidden)]
pub fn mesh_file(levels: &[Vec<Face>], tip: bool) -> Vec<u8> {
	let faces: Vec<&Face> = levels.iter().flatten().collect();
	let (bones, names): (u16, &[u8]) = if tip { (2, b"Root\0Tip\0") } else { (0, b"") };
	let mut bytes = b"version 4.01\n".to_vec();
	put_u16(&mut bytes, &[24, 3]);
	put_u32(&mut bytes, &[faces.len() as u32 * 4, faces.len() as u32 * 2]);
	put_u16(&mut bytes, &[levels.len() as u16 + 1, bones]);
	put_u32(&mut bytes, &[names.len() as u32]);
	put_u16(&mut bytes, &[u16::from(tip)]);
	bytes.extend_from_slice(&[levels.len() as u8, 0]);
	for face in &faces {
		for corner in face.corners {
			put(&mut bytes, &corner.to_array());
			put(&mut bytes, &face.normal.to_array());
			put(&mut bytes, &[(2.0 - corner.x) / 4.0, (2.0 - corner.y) / 4.0]);
			bytes.extend_from_slice(&[0, 127, 127, 254]);
			bytes.extend_from_slice(&face.color);
		}
	}
	if tip {
		// four bone slots and their weights a vertex; the subset's slot 0 is Root and 1 is Tip
		for corner in faces.iter().flat_map(|face| face.corners) {
			bytes.extend_from_slice(&[u8::from(corner.y > 0.01), 0, 0, 0, 255, 0, 0, 0]);
		}
	}
	for face in 0..faces.len() as u32 {
		put_u32(&mut bytes, &[0, 1, 2, 0, 2, 3].map(|corner| face * 4 + corner));
	}
	let mut offset = 0;
	put_u32(&mut bytes, &[0]);
	for level in levels {
		offset += level.len() as u32 * 2;
		put_u32(&mut bytes, &[offset]);
	}
	if tip {
		for (name, parent) in [(0u32, 0xFFFFu16), (5, 0)] {
			put_u32(&mut bytes, &[name]);
			put_u16(&mut bytes, &[parent, 0xFFFF]);
			put(&mut bytes, &[2.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
		}
		bytes.extend_from_slice(names);
		put_u32(&mut bytes, &[0, faces.len() as u32 * 2, 0, faces.len() as u32 * 4, 2]);
		let mut table = [0xFFFFu16; 26];
		(table[0], table[1]) = (0, 1);
		put_u16(&mut bytes, &table);
	}
	bytes
}

/// Solid modeled mesh data (CSGMDL version 5) with these levels of detail, the finest first.
#[doc(hidden)]
pub fn union_data(levels: &[Vec<Face>]) -> BinaryString {
	let faces: Vec<&Face> = levels.iter().flatten().collect();
	let vertices = faces.len() * 4;
	let mut bytes = b"CSGMDL".to_vec();
	put_u32(&mut bytes, &[5]);
	put_u16(&mut bytes, &[vertices as u16]);
	faces.iter().flat_map(|face| face.corners).for_each(|corner| put(&mut bytes, &corner.to_array()));
	put_u16(&mut bytes, &[vertices as u16]);
	put_u32(&mut bytes, &[vertices as u32 * 6]);
	for face in &faces {
		(0..4).for_each(|_| put_u16(&mut bytes, &face.normal.to_array().map(|value| (value * 32767.0 + 32767.0).round() as u16)));
	}
	put_u16(&mut bytes, &[vertices as u16]);
	faces.iter().for_each(|face| (0..4).for_each(|_| bytes.extend_from_slice(&face.color)));
	// no NormalIds, UVs or tangents
	put_u16(&mut bytes, &[0, 0, 0]);
	put_u32(&mut bytes, &[0]);
	let indices: Vec<u32> = (0..faces.len() as u32).flat_map(|face| [0, 1, 2, 0, 2, 3].map(|corner| face * 4 + corner)).collect();
	put_u32(&mut bytes, &[indices.len() as u32, indices.len() as u32 * 3]);
	let mut last = 0u32;
	for index in indices {
		let step = index.wrapping_sub(last) & 0x7F_FFFF;
		bytes.extend_from_slice(&[0x80 | (step >> 16) as u8, (step >> 8) as u8, step as u8]);
		last = index;
	}
	bytes.push(levels.len() as u8 + 1);
	let mut marker = 0;
	put_u32(&mut bytes, &[0]);
	for level in levels {
		marker += level.len() as u32 * 6;
		put_u32(&mut bytes, &[marker]);
	}
	BinaryString::from(bytes)
}

/// A UnionOperation of this mesh data, `size` studs large, drawn in its faces' own colours.
#[doc(hidden)]
pub fn union(levels: &[Vec<Face>], size: Vec3) -> ModelBuilder {
	operation("UnionOperation", levels, size)
}

/// A solid modelling part of `class` ([`union`]'s).
fn operation(class: &'static str, levels: &[Vec<Face>], size: Vec3) -> ModelBuilder {
	let mut model = ModelBuilder::new("Docs");
	let root = model.model;
	let size = Vector3::new(size.x, size.y, size.z);
	model.child(
		root,
		Made::new(class)
			.with_property("CFrame", cframe(Affine3A::IDENTITY))
			.with_property("Size", size)
			.with_property("InitialSize", size)
			.with_property("Material", Enum::from_u32(272))
			.with_property("UsePartColor", false)
			.with_property("Color", Color3::new(1.0, 1.0, 1.0))
			.with_property("MeshData", union_data(levels)),
	);
	model
}

/// r-engine's REngineMesh, version 2 (r_object_mesh's rengine.rs), of these faces, each corner with the UV given: what r-engine's
/// GeometryService writes for a MeshPart's result
fn rengine_data(faces: &[(Face, [[f32; 2]; 4])]) -> BinaryString {
	let triangles: Vec<_> =
		faces.iter().flat_map(|(face, uv)| [[0, 1, 2], [0, 2, 3]].map(|k| (k.map(|i| face.corners[i]), face.color, face.normal, k.map(|i| uv[i])))).collect();
	let count = triangles.len() as u32;
	let mut bytes = b"RENGMESH".to_vec();
	put_u32(&mut bytes, &[2, count * 3, count]);
	triangles.iter().for_each(|(corners, ..)| corners.iter().for_each(|corner| put(&mut bytes, &corner.to_array())));
	triangles.iter().for_each(|(_, _, normal, _)| (0..3).for_each(|_| put(&mut bytes, &normal.to_array())));
	triangles.iter().for_each(|(_, color, ..)| (0..3).for_each(|_| bytes.extend_from_slice(color)));
	triangles.iter().for_each(|_| bytes.extend_from_slice(&[0; 3]));
	put_u32(&mut bytes, &(0..count * 3).collect::<Vec<_>>());
	triangles.iter().for_each(|(.., uv)| uv.iter().for_each(|corner| put(&mut bytes, corner)));
	BinaryString::from(bytes)
}

/// A white 4-stud MeshPart of `mesh`.
#[doc(hidden)]
pub fn mesh_part(mesh: &ContentId) -> ModelBuilder {
	let mut model = one(|part| (part.class, part.size) = ("MeshPart", Vec3::new(4.0, 4.0, 0.2)));
	let part = body(&model);
	model.set(part, "MeshId", mesh.clone());
	model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.2));
	model
}

/// `model` with `name` set on its part.
#[doc(hidden)]
pub fn with(mut model: ModelBuilder, name: &str, value: impl Into<rbx_dom_weak::types::Variant>) -> ModelBuilder {
	let part = body(&model);
	model.set(part, name, value);
	model
}

#[doc(hidden)]
pub const WHITE: [u8; 4] = [255; 4];
#[doc(hidden)]
pub const RED: [u8; 4] = [255, 0, 0, 255];
#[doc(hidden)]
pub const GREEN: [u8; 4] = [0, 255, 0, 255];
#[doc(hidden)]
pub const BLUE: [u8; 4] = [0, 0, 255, 255];

/// Which channel is the brightest: 0 red, 1 green, 2 blue.
#[doc(hidden)]
pub fn hue(color: [i32; 3]) -> usize {
	let strongest = (0..3).max_by_key(|&channel| color[channel]).unwrap();
	assert!((0..3).all(|channel| channel == strongest || color[strongest] > color[channel] + 60), "no clear hue: {color:?}");
	strongest
}

/// MeshPart.DoubleSided: "Determines whether to render both faces of polygons in the mesh.", and "This property determines whether to
/// render both faces of polygons in the mesh." A card's back shows only with it.
#[test]
fn a_double_sided_mesh_shows_from_behind() {
	let studio = Studio::without_an_install("mesh-double-sided");
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	let shows = |double_sided: bool, from: Vec3| look(&studio, with(mesh_part(&card), "DoubleSided", double_sided), from).drawn(0.5, 0.5);
	assert!(shows(false, FRONT) && !shows(false, Vec3::Z), "one side without it");
	assert!(shows(true, FRONT) && shows(true, Vec3::Z), "both sides with it");
}

/// MeshPart.MeshId: "The asset URIs of the mesh that is displayed on the MeshPart."
#[test]
fn a_mesh_parts_mesh_id_is_the_mesh_it_shows() {
	let studio = Studio::without_an_install("mesh-id");
	let half = Face { corners: square(WHITE).corners.map(|corner| Vec3::new(corner.x, corner.y.max(0.0), 0.0)), ..square(WHITE) };
	let (whole, half) = (studio.file("whole.mesh", &mesh_file(&[vec![square(WHITE)]], false)), studio.file("half.mesh", &mesh_file(&[vec![half]], false)));
	let shot = look(&studio, mesh_part(&whole), FRONT);
	assert!(shot.drawn(0.0, 1.0) && shot.drawn(0.0, -1.0));
	let shot = look(&studio, mesh_part(&half), FRONT);
	assert!(shot.drawn(0.0, 1.0) && !shot.drawn(0.0, -1.0));
}

/// MeshPart.MeshContent: "The mesh that is displayed on the MeshPart. Supports asset URIs and EditableMesh objects."
#[test]
fn a_mesh_parts_mesh_content_is_the_mesh_it_shows() {
	let studio = Studio::without_an_install("mesh-content");
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	let by_id = look(&studio, mesh_part(&card), FRONT);
	let mut model = one(|part| (part.class, part.size) = ("MeshPart", Vec3::new(4.0, 4.0, 0.2)));
	let part = body(&model);
	model.set(part, "MeshContent", Content::from_uri(card.as_str()));
	model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.2));
	let by_content = look(&studio, model, FRONT);
	assert!(by_content.drawn(0.0, 0.0) && by_content.furthest(&by_id) == 0);
}

/// MeshPart.TextureID: "The texture applied to the MeshPart.", and "When this property is set to an empty string, no texture will be
/// applied to the mesh."
#[test]
fn a_mesh_parts_texture_id_is_its_texture() {
	let studio = Studio::without_an_install("mesh-texture-id");
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	let (red, blue) = (studio.flat("red.dds", RED), studio.flat("blue.dds", BLUE));
	let shown = |texture: ContentId| look(&studio, with(mesh_part(&card), "TextureID", texture), FRONT);
	assert_eq!(hue(shown(red).at(0.0, 0.0)), 0);
	assert_eq!(hue(shown(blue).at(0.0, 0.0)), 2);
	assert_eq!(shown(ContentId::from("")).furthest(&look(&studio, mesh_part(&card), FRONT)), 0, "none with an empty string");
}

/// MeshPart.TextureContent: "The texture applied to the MeshPart.", and "When this property is set to Content.none, no texture will be
/// applied to the mesh."
#[test]
fn a_mesh_parts_texture_content_is_its_texture() {
	let studio = Studio::without_an_install("mesh-texture-content");
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	let green = studio.flat("green.dds", GREEN);
	let shown = |texture: Content| look(&studio, with(mesh_part(&card), "TextureContent", texture), FRONT);
	assert_eq!(hue(shown(Content::from_uri(green.as_str())).at(0.0, 0.0)), 1);
	assert_eq!(shown(Content::none()).furthest(&look(&studio, mesh_part(&card), FRONT)), 0, "none with Content.none");
}

/// The picture's middle from `distance` studs away under levels of detail, of a model 200 studs across.
fn from_afar(studio: &Studio, model: ModelBuilder, distance: f32) -> [i32; 3] {
	let camera = CameraSpec::LookAt { eye: [0.0, 0.0, -distance], target: [0.0; 3], fov: 70.0 };
	let request = ViewRequest { width: 96, height: 96, camera, background: Background::Color([0.0; 3]), bloom: false, lod: Some(Lod { quality: 21, cull: false }), ..Default::default() };
	shoot(studio, &lit(model, daylight), &request).at(0.0, 0.0)
}

/// A square in red, the same in green and in blue: the finest level, the one between and the coarsest
fn coloured_levels() -> [Vec<Face>; 3] {
	[RED, GREEN, BLUE].map(|color| vec![square(color)])
}

/// A MeshPart 200 studs across whose mesh has three levels of detail, at this RenderFidelity.
fn three_levels(studio: &Studio, fidelity: Option<u32>) -> ModelBuilder {
	let mesh = studio.file("levels.mesh", &mesh_file(&coloured_levels(), false));
	let model = with(mesh_part(&mesh), "Size", Vector3::new(200.0, 200.0, 0.2));
	match fidelity {
		Some(fidelity) => with(model, "RenderFidelity", Enum::from_u32(fidelity)),
		None => model,
	}
}

/// MeshPart.RenderFidelity: "The level of detail used to render the MeshPart.", and "The default value is Automatic, meaning the mesh's detail is based on its distance from the camera as
/// outlined in the following table": less than 250 studs, highest; 250-500 studs, medium; 500 or more studs, lowest.
/// Enum.RenderFidelity.Automatic: "Object's level of detail is dynamically controlled by its distance from the camera (see table above)."
#[test]
fn a_meshs_detail_goes_by_its_distance_by_default() {
	let studio = Studio::without_an_install("mesh-automatic");
	for (distance, level) in [(150.0, 0), (245.0, 0), (255.0, 1), (495.0, 1), (505.0, 2), (900.0, 2)] {
		assert_eq!(hue(from_afar(&studio, three_levels(&studio, None), distance)), level, "{distance} studs away");
	}
}

/// MeshPart.RenderFidelity at Enum.RenderFidelity.Precise: "Object is rendered in the highest fidelity regardless of its distance from the camera."
#[test]
fn a_precise_mesh_keeps_its_highest_detail() {
	let studio = Studio::without_an_install("mesh-precise");
	for distance in [200.0, 300.0, 600.0, 1500.0] {
		assert_eq!(hue(from_afar(&studio, three_levels(&studio, Some(1)), distance)), 0, "{distance} studs away");
	}
}

/// MeshPart.RenderFidelity at Enum.RenderFidelity.Performance: "Push performance as much as possible, trying to maintain quality if possible, and discarding
/// appearance if that's necessary": a Performance mesh never has more detail than an Automatic one, and far away the least.
#[test]
fn a_performance_mesh_has_no_more_detail_than_an_automatic_one() {
	let studio = Studio::without_an_install("mesh-performance");
	for distance in [200.0, 300.0, 600.0, 1500.0] {
		let level = |fidelity: u32| hue(from_afar(&studio, three_levels(&studio, Some(fidelity)), distance));
		assert!(level(2) >= level(0), "{distance} studs away: level {} against Automatic's {}", level(2), level(0));
	}
	assert_eq!(hue(from_afar(&studio, three_levels(&studio, Some(2)), 1500.0)), 2);
}

/// A white part of `size` with `mesh` in it.
fn modified(size: Vec3, mesh: Made) -> ModelBuilder {
	let mut model = one(|part| part.size = size);
	let part = body(&model);
	model.child(part, mesh);
	model
}

fn special(mesh_type: u32) -> Made {
	Made::new("SpecialMesh").with_property("MeshType", Enum::from_u32(mesh_type))
}

fn vector(x: f32, y: f32, z: f32) -> Vector3 {
	Vector3::new(x, y, z)
}

/// DataModelMesh.Offset: "The Offset property changes the relative position the mesh will be rendered at.", and "For example, an offset
/// of 0, 5, 0 will cause the mesh to be displayed 5 studs above the position of the BasePart." (from further away than `look`, to see
/// that high)
#[test]
fn a_meshs_offset_moves_what_it_shows() {
	let studio = Studio::without_an_install("mesh-offset");
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	let meshes = [Made::new("BlockMesh"), Made::new("CylinderMesh"), special(6), special(3), Made::new("FileMesh").with_property("MeshId", card)];
	for mesh in meshes {
		let shown = |offset: Vector3| {
			let mut request = view(FRONT, 0.0);
			// 24 studs across: 4 pixels a stud
			request.camera = CameraSpec::LookAt { eye: [0.0, 0.0, -400.0], target: [0.0; 3], fov: 2.0 * (12.0f32 / 400.0).atan().to_degrees() };
			let shot = shoot(&studio, &lit(modified(Vec3::splat(4.0), mesh.clone().with_property("Offset", offset)), daylight), &request);
			let rows: Vec<usize> = (0..96).filter(|&y| shot.pixel(48, y).iter().sum::<i32>() > 30).collect();
			(48.0 - (rows[0] + rows[rows.len() - 1] + 1) as f32 * 0.5) / 4.0
		};
		assert!(shown(vector(0.0, 0.0, 0.0)).abs() < 0.2, "{}: at the part without an offset", mesh.class);
		assert!((shown(vector(0.0, 5.0, 0.0)) - 5.0).abs() < 0.2, "{}: {} studs up", mesh.class, shown(vector(0.0, 5.0, 0.0)));
	}
}

/// DataModelMesh.Offset: "The position of the BasePart remains unchanged": what else hangs on the part, such as a Beam's attachment or
/// a Decal's part, reads the part's own CFrame and Size.
#[test]
fn a_meshs_offset_leaves_the_part_where_it_is() {
	let scene = crate::scene::extract::extract(&modified(Vec3::splat(4.0), special(6).with_property("Offset", vector(0.0, 5.0, 0.0))).into_document());
	assert_eq!((Vec3::from(scene.parts[0].cframe.translation), scene.parts[0].size), (Vec3::ZERO, Vec3::splat(4.0)));
}

/// DataModelMesh.Scale: "BlockMesh objects or SpecialMesh objects with SpecialMesh.FileType set to 'Brick', 'Wedge' or 'Sphere' scale
/// uniformly relative to the BasePart.Size of their parent".
#[test]
fn a_bricks_scale_is_relative_to_its_part() {
	let studio = Studio::without_an_install("mesh-scale-brick");
	for mesh in [Made::new("BlockMesh"), special(6), special(2), special(3)] {
		for size in [Vec3::new(4.0, 2.0, 3.0), Vec3::new(2.0, 4.0, 1.0)] {
			let (across, tall) = look(&studio, modified(size, mesh.clone().with_property("Scale", vector(0.5, 1.25, 1.0))), FRONT).extent();
			assert!((across - size.x * 0.5).abs() < 0.2 && (tall - size.y * 1.25).abs() < 0.2, "{} on {size}: {across} x {tall}", mesh.class);
		}
	}
}

/// DataModelMesh.Scale: "SpecialMesh objects with SpecialMesh.FileType set to 'FileMesh' scale relative to the original dimensions of the
/// mesh when it was uploaded to Roblox": the part's own size doesn't count.
#[test]
fn a_file_meshs_scale_is_relative_to_the_file() {
	let studio = Studio::without_an_install("mesh-scale-file");
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	for size in [1.0f32, 3.0] {
		let mesh = special(5).with_property("MeshId", card.clone()).with_property("Scale", vector(0.5, 1.25, 1.0));
		let (across, tall) = look(&studio, modified(Vec3::splat(size), mesh), FRONT).extent();
		assert!((across - 2.0).abs() < 0.14 && (tall - 5.0).abs() < 0.14, "on a part of {size}: {across} x {tall}");
	}
}

/// DataModelMesh.Scale: "CylinderMesh objects or SpecialMesh objects with SpecialMesh.FileType set to 'Cylinder' scale relative to the
/// BasePart.Size of their parent. Uniformly for the cylinders height axis and maintaining a 1:1 ratio for the length and width of the
/// cylinder, using the lowest value." A CylinderMesh stands upright; a SpecialMesh's cylinder lies along X as a Part's does.
#[test]
fn a_cylinders_scale_keeps_it_round() {
	let studio = Studio::without_an_install("mesh-scale-cylinder");
	let upright = || modified(Vec3::new(4.0, 2.0, 3.0), Made::new("CylinderMesh").with_property("Scale", vector(1.0, 2.0, 0.5)));
	let (across, tall) = look(&studio, upright(), FRONT).extent();
	assert!((across - 1.5).abs() < 0.14 && (tall - 4.0).abs() < 0.14, "a CylinderMesh: {across} wide, {tall} tall");
	let (across, deep) = look(&studio, upright(), Vec3::Y).extent();
	assert!((across - 1.5).abs() < 0.14 && (deep - 1.5).abs() < 0.14, "a CylinderMesh from above: {across} x {deep}");
	let lying = || modified(Vec3::new(2.0, 4.0, 3.0), special(4).with_property("Scale", vector(2.0, 1.0, 0.5)));
	let (long, tall) = look(&studio, lying(), FRONT).extent();
	assert!((long - 4.0).abs() < 0.14 && (tall - 1.5).abs() < 0.14, "a Cylinder: {long} long, {tall} thick");
}

/// CylinderMesh: "This means the BasePart can be resized normally, but the cross section of the cylinder will always remain a circle and
/// cannot be stretched or compressed."
#[test]
fn a_cylinder_meshs_cross_section_is_a_circle() {
	let studio = Studio::without_an_install("cylinder-mesh");
	for size in [Vec3::new(4.0, 3.0, 2.0), Vec3::new(2.0, 1.0, 5.0), Vec3::new(3.0, 4.0, 3.0)] {
		let least = size.x.min(size.z);
		let model = || modified(size, Made::new("CylinderMesh"));
		let above = outline(&studio, model(), Vec3::Y);
		let (across, deep) = above.extent();
		assert!((across - least).abs() < 0.14 && (deep - least).abs() < 0.14, "{size}: {across} x {deep} from above");
		assert!(above.is_ellipse(least, least), "{size}: not round");
		let (_, tall) = look(&studio, model(), FRONT).extent();
		assert!((tall - size.y).abs() < 0.14, "{size}: {tall} tall");
	}
}

/// DataModelMesh.VertexColor: "determines the hue change of the FileMesh.TextureId of a FileMesh."
#[test]
fn a_vertex_color_changes_its_textures_hue() {
	let studio = Studio::without_an_install("mesh-vertex-color");
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	let yellow = studio.flat("yellow.dds", [255, 255, 0, 255]);
	let shown = |color: Vector3| look(&studio, modified(Vec3::splat(1.0), special(5).with_property("MeshId", card.clone()).with_property("TextureId", yellow.clone()).with_property("VertexColor", color)), FRONT).at(0.5, 0.5);
	let plain = shown(vector(1.0, 1.0, 1.0));
	assert!(plain[0] > 100 && plain[1] > 100 && plain[2] < 20, "its own hue at 1, 1, 1: {plain:?}");
	assert_eq!(hue(shown(vector(1.0, 0.0, 0.0))), 0);
	assert_eq!(hue(shown(vector(0.0, 1.0, 0.0))), 1);
}

/// DataModelMesh.VertexColor: "determines the hue change of the FileMesh.TextureId of a FileMesh": a BlockMesh and a CylinderMesh have
/// no texture whose hue it could change.
#[test]
fn a_vertex_color_leaves_a_block_mesh_alone() {
	let studio = Studio::without_an_install("mesh-vertex-color-block");
	for class in ["BlockMesh", "CylinderMesh"] {
		let plain = look(&studio, modified(Vec3::splat(4.0), Made::new(class)), FRONT);
		let coloured = look(&studio, modified(Vec3::splat(4.0), Made::new(class).with_property("VertexColor", vector(1.0, 0.0, 0.0))), FRONT);
		assert!(coloured.furthest(&plain) <= 1, "{class}: {:?} against {:?}", coloured.at(0.0, 0.0), plain.at(0.0, 0.0));
	}
}

/// FileMesh.MeshId: "The MeshId is the content ID of the mesh that is to be displayed."; FileMesh.MeshContent: "The mesh content applied
/// to the parent BasePart."
#[test]
fn a_file_mesh_shows_its_mesh() {
	let studio = Studio::without_an_install("file-mesh");
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	for class in ["FileMesh", "SpecialMesh"] {
		let file = || Made::new(class).with_property("MeshType", Enum::from_u32(5));
		let by_id = look(&studio, modified(Vec3::splat(1.0), file().with_property("MeshId", card.clone())), FRONT);
		let by_content = look(&studio, modified(Vec3::splat(1.0), file().with_property("MeshContent", Content::from_uri(card.as_str()))), FRONT);
		assert!((by_id.area() - 16.0).abs() < 0.6, "{class}: the file's 4 x 4 square, not the part: {}", by_id.area());
		assert_eq!(by_content.furthest(&by_id), 0, "{class}");
	}
}

/// FileMesh.TextureId: "The TextureId is the content ID of the image that is to be applied to used for the meshes texture. When the
/// TextureId property is set to an empty string, no texture will be applied to the mesh."; FileMesh.TextureContent: "When TextureContent
/// is set to Content.none, no texture is applied to the mesh."
#[test]
fn a_file_mesh_shows_its_texture() {
	let studio = Studio::without_an_install("file-mesh-texture");
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	let blue = studio.flat("blue.dds", BLUE);
	for class in ["FileMesh", "SpecialMesh"] {
		let shown = |change: &dyn Fn(Made) -> Made| {
			let mesh = Made::new(class).with_property("MeshType", Enum::from_u32(5)).with_property("MeshId", card.clone());
			look(&studio, modified(Vec3::splat(1.0), change(mesh)), FRONT)
		};
		let plain = shown(&|mesh| mesh);
		assert_eq!(hue(shown(&|mesh| mesh.with_property("TextureId", blue.clone())).at(0.5, 0.5)), 2, "{class}");
		assert_eq!(hue(shown(&|mesh| mesh.with_property("TextureContent", Content::from_uri(blue.as_str()))).at(0.5, 0.5)), 2, "{class}");
		assert_eq!(shown(&|mesh| mesh.with_property("TextureId", ContentId::from(""))).furthest(&plain), 0, "{class}: an empty string");
		assert_eq!(shown(&|mesh| mesh.with_property("TextureContent", Content::none())).furthest(&plain), 0, "{class}: Content.none");
	}
}

/// How much of the box a mesh type fills, seen from the front, the right and above.
fn fills(studio: &Studio, mesh_type: u32) -> [f32; 3] {
	[FRONT, Vec3::X, Vec3::Y].map(|from| look(studio, modified(Vec3::splat(4.0), special(mesh_type)), from).area() / 16.0)
}

/// Whether a part with this mesh looks as `plain` does from the front, the right, behind and above.
fn looks_as(studio: &Studio, mesh_type: u32, size: Vec3, plain: impl Fn(&mut PartSpec)) -> i32 {
	[FRONT, Vec3::X, Vec3::Z, Vec3::Y]
		.map(|from| {
			let shaped = look(studio, one(|part| {
				part.size = size;
				plain(part);
			}), from);
			look(studio, modified(size, special(mesh_type)), from).furthest(&shaped)
		})
		.into_iter()
		.max()
		.unwrap()
}

/// SpecialMesh.MeshType: "The mesh that the SpecialMeshobject applies to the BasePart depends on the MeshType property."
#[test]
fn a_special_meshs_type_is_its_shape() {
	let studio = Studio::without_an_install("mesh-type");
	let outlines: Vec<[i32; 3]> = [2, 3, 4, 6, 8].map(|mesh_type| fills(&studio, mesh_type).map(|share| (share * 10.0).round() as i32)).to_vec();
	for (index, outline) in outlines.iter().enumerate() {
		assert!(!outlines[..index].contains(outline), "two types look alike: {outlines:?}");
	}
}

/// Enum.MeshType.Brick: "The mesh is a brick (just like the shape of a default BasePart)."; SpecialMesh: "A block shape, equivalent to a
/// BlockMesh".
#[test]
fn a_brick_mesh_is_a_block() {
	let studio = Studio::without_an_install("mesh-brick");
	let size = Vec3::new(4.0, 2.0, 3.0);
	assert!(looks_as(&studio, 6, size, |_| ()) <= 1, "a plain part");
	for from in [FRONT, Vec3::X, Vec3::Y] {
		let block = look(&studio, modified(size, Made::new("BlockMesh")), from);
		assert!(look(&studio, modified(size, special(6)), from).furthest(&block) <= 1, "a BlockMesh from {from}");
	}
}

/// Enum.MeshType.Wedge: "The mesh is a wedge."; SpecialMesh: "A wedge shape, identical to a WedgePart".
#[test]
fn a_wedge_mesh_is_a_wedge_part() {
	let studio = Studio::without_an_install("mesh-wedge");
	let furthest = looks_as(&studio, 2, Vec3::new(4.0, 2.0, 3.0), |part| part.class = "WedgePart");
	assert!(furthest <= 2, "{furthest} apart");
}

/// Enum.MeshType.Cylinder: "The mesh is a cylinder."; SpecialMesh: "A cylinder, identical to a Part with a Part.Shape of 'Cylinder'".
#[test]
fn a_cylinder_mesh_type_is_a_cylinder_part() {
	let studio = Studio::without_an_install("mesh-cylinder");
	for size in [Vec3::new(4.0, 2.0, 2.0), Vec3::new(2.0, 4.0, 3.0)] {
		let furthest = looks_as(&studio, 4, size, |part| part.shape = Some(2));
		assert!(furthest <= 2, "{size}: {furthest} apart");
	}
}

/// Enum.MeshType.Sphere: "The mesh is a sphere."; SpecialMesh: "A sphere shape, similar to a Part with a Part.Shape of 'Ball' but can be
/// freely resized on all axis".
#[test]
fn a_sphere_mesh_stretches_on_every_axis() {
	let studio = Studio::without_an_install("mesh-sphere");
	assert!(looks_as(&studio, 3, Vec3::splat(4.0), |part| part.shape = Some(0)) <= 2, "a Ball on a cube");
	let size = Vec3::new(5.0, 2.0, 3.0);
	for (from, across, tall) in [(FRONT, size.x, size.y), (Vec3::X, size.z, size.y), (Vec3::Y, size.z, size.x)] {
		let shot = outline(&studio, modified(size, special(3)), from);
		let seen = shot.extent();
		assert!((seen.0 - across).abs() < 0.2 && (seen.1 - tall).abs() < 0.2, "from {from}: {seen:?}");
		assert!(shot.is_ellipse(across, tall), "from {from}: not an ellipse");
	}
}

/// Enum.MeshType.FileMesh: "The mesh is determined by the Roblox mesh asset ID provided."; SpecialMesh: "A user uploaded Mesh, equivalent
/// to FileMesh".
#[test]
fn a_file_mesh_type_takes_the_mesh_id() {
	let studio = Studio::without_an_install("mesh-type-file");
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	let shown = |mesh: Made| look(&studio, modified(Vec3::splat(1.0), mesh.with_property("MeshId", card.clone())), FRONT);
	let file = shown(special(5));
	assert!((file.area() - 16.0).abs() < 0.6, "{}", file.area());
	assert_eq!(file.furthest(&shown(Made::new("FileMesh"))), 0);
	assert!((shown(special(6)).area() - 1.0).abs() < 0.2, "a Brick ignores it");
}

/// A white floor under a morning sun, seen from above, with a red 2-stud part on it whose SpecialMesh is of this type (none: an
/// empty floor): the part and its shadow show in the middle.
pub(super) fn on_a_floor(studio: &Studio, mesh_type: Option<u32>) -> Shot {
	let mut model = ModelBuilder::new("Docs");
	model.part(&PartSpec { name: "Floor".into(), size: Vec3::new(40.0, 1.0, 40.0), cframe: Affine3A::from_translation(Vec3::NEG_Y * 0.5), color: [255; 3], ..Default::default() });
	if let Some(mesh_type) = mesh_type {
		let part = model.part(&PartSpec { name: "Body".into(), size: Vec3::splat(2.0), cframe: Affine3A::from_translation(Vec3::Y), color: [255, 0, 0], ..Default::default() });
		model.child(part, special(mesh_type));
	}
	let scene = lit(model, |environment| {
		(environment.clock_time, environment.geographic_latitude, environment.brightness, environment.global_shadows) = (9.0, 30.0, 2.0, true);
		environment.ambient = Vec3::splat(0.2);
	});
	shoot(studio, &scene, &view(Vec3::Y, 0.0))
}

/// PartOperation.RenderFidelity: "The default value is Automatic, meaning the part's detail is based on its distance from the camera as
/// outlined in the following table": less than 250 studs, highest; 250-500 studs, medium; 500 or more studs, lowest.
#[test]
fn a_unions_detail_goes_by_its_distance_by_default() {
	let studio = Studio::without_an_install("union-automatic");
	for (distance, level) in [(150.0, 0), (245.0, 0), (255.0, 1), (495.0, 1), (505.0, 2), (900.0, 2)] {
		assert_eq!(hue(from_afar(&studio, far_union(None), distance)), level, "{distance} studs away");
	}
}

/// A union 200 studs across with three levels of detail, at this fidelity.
fn far_union(fidelity: Option<u32>) -> ModelBuilder {
	let size = Vector3::new(200.0, 200.0, 0.2);
	let model = with(union(&coloured_levels(), Vec3::new(4.0, 4.0, 0.2)), "Size", size);
	match fidelity {
		Some(fidelity) => with(model, "RenderFidelity", Enum::from_u32(fidelity)),
		None => model,
	}
}

/// PartOperation.RenderFidelity: "The level of detail used to render the solid modeled part." Enum.RenderFidelity.Automatic and
/// Enum.RenderFidelity.Precise, "rendered in the highest fidelity regardless of its distance from the camera".
#[test]
fn a_precise_union_keeps_its_highest_detail() {
	let studio = Studio::without_an_install("union-precise");
	for (distance, automatic) in [(200.0, 0), (300.0, 1), (600.0, 2)] {
		assert_eq!(hue(from_afar(&studio, far_union(Some(0)), distance)), automatic, "Automatic, {distance} studs away");
		assert_eq!(hue(from_afar(&studio, far_union(Some(1)), distance)), 0, "Precise, {distance} studs away");
	}
}

/// Two 2-stud wide faces meeting at an upright edge in the middle, each turned `half` degrees away from the other, their shading lit
/// from one side.
fn ridge(half: f32, colors: [[u8; 4]; 2]) -> Vec<Face> {
	let back = 2.0 * half.to_radians().tan();
	let (sine, cosine) = half.to_radians().sin_cos();
	[-1.0f32, 1.0]
		.into_iter()
		.zip(colors)
		.map(|(side, color)| {
			let (near, far) = (Vec3::new(0.0, 0.0, -back * 0.5), Vec3::new(side * 2.0, 0.0, back * 0.5));
			let up = Vec3::Y * 2.0;
			let corners = if side < 0.0 { [far - up, far + up, near + up, near - up] } else { [near - up, near + up, far + up, far - up] };
			Face { corners, normal: Vec3::new(side * sine, 0.0, -cosine), color }
		})
		.collect()
}

/// How much the shading jumps across the ridge's edge, and how much it changes across one of its faces.
fn jump(studio: &Studio, half: f32, colors: [[u8; 4]; 2], smoothing: f32) -> (i32, i32) {
	let deep = 2.0 * half.to_radians().tan();
	let model = with(union(&[ridge(half, colors)], Vec3::new(4.0, 4.0, deep)), "SmoothingAngle", smoothing);
	let scene = lit(model, |environment| {
		super::documented_tests::morning(environment);
		environment.ambient = Vec3::splat(0.1);
	});
	let shot = shoot(studio, &scene, &view(FRONT, 0.0));
	((shot.at(0.1, 0.0)[0] - shot.at(-0.1, 0.0)[0]).abs(), (shot.at(0.1, 0.0)[0] - shot.at(1.8, 0.0)[0]).abs().max((shot.at(-0.1, 0.0)[0] - shot.at(-1.8, 0.0)[0]).abs()))
}

/// PartOperation.SmoothingAngle: "This property represents an angle in degrees for a threshold value between face normals on a solid
/// modeled part. If the normal difference is less than the value, normals will be adjusted to smooth the difference."
#[test]
fn a_unions_smoothing_angle_smooths_lesser_edges() {
	let studio = Studio::without_an_install("union-smoothing");
	// 40 degrees between the two faces
	let (sharp, flat) = jump(&studio, 20.0, [WHITE; 2], 0.0);
	assert!(sharp > 25 && flat <= 2, "at 0 each face is flat: {sharp} across the edge, {flat} over a face");
	let (below, flat) = jump(&studio, 20.0, [WHITE; 2], 35.0);
	assert!(below == sharp && flat <= 2, "at 35 as at 0: {below} and {sharp}, {flat} over a face");
	let (smooth, _) = jump(&studio, 20.0, [WHITE; 2], 45.0);
	assert!(smooth * 4 < sharp, "at 45 the edge is gone: {smooth} against {sharp}");
}

/// PartOperation.SmoothingAngle: "An angle in degrees which affects the smooth shading of a solid modeled part.", and "Note that
/// smoothing does not affect the normals between different materials or different colors."
#[test]
fn a_unions_smoothing_stops_at_another_colour() {
	let studio = Studio::without_an_install("union-smoothing-colours");
	let colors = [WHITE, [254, 254, 254, 255]];
	let (sharp, _) = jump(&studio, 20.0, colors, 0.0);
	let (kept, _) = jump(&studio, 20.0, colors, 60.0);
	assert!(sharp > 25 && (kept - sharp).abs() <= 1, "{kept} across the edge of two colours, {sharp} without smoothing");
}

/// PartOperation.SmoothingAngle: "While a value between 30 and 70 degrees usually produces a good result, values between 90 and 180 are
/// not recommended as they may cause a "shadowing" effect on unions with sharp edges."
#[test]
fn a_smoothing_angle_over_ninety_shades_sharp_edges() {
	let studio = Studio::without_an_install("union-smoothing-shadow");
	// an 88 degree edge keeps its flat faces at 30 and 70; past it they shade towards the edge
	for angle in [30.0, 70.0] {
		let (edge, flat) = jump(&studio, 44.0, [WHITE; 2], angle);
		assert!(edge > 40 && flat <= 2, "at {angle}: {edge} across the edge, {flat} over a face");
	}
	for angle in [90.0, 180.0] {
		let (_, shaded) = jump(&studio, 44.0, [WHITE; 2], angle);
		assert!(shaded > 15, "at {angle}: {shaded} over a face");
	}
}

/// PartOperation.UsePartColor: "When true, the entire union will be colored as per BasePart.Color or BasePart.BrickColor. When false, the
/// parts in the union will maintain their original colors".
#[test]
fn a_union_uses_its_part_color_or_its_faces() {
	let studio = Studio::without_an_install("union-part-color");
	let halves = || {
		let half = |side: f32, color: [u8; 4]| Face { corners: square(color).corners.map(|corner| Vec3::new((corner.x + side * 2.0) * 0.5, corner.y, 0.0)), ..square(color) };
		with(union(&[vec![half(-1.0, RED), half(1.0, BLUE)]], Vec3::new(4.0, 4.0, 0.2)), "Color", Color3::new(0.0, 1.0, 0.0))
	};
	let own = look(&studio, halves(), FRONT);
	// the world's -X is at the right seen from the front
	assert_eq!([hue(own.at(1.0, 0.0)), hue(own.at(-1.0, 0.0))], [0, 2]);
	let whole = look(&studio, with(halves(), "UsePartColor", true), FRONT);
	assert_eq!([hue(whole.at(1.0, 0.0)), hue(whole.at(-1.0, 0.0))], [1, 1]);
	let mut bricked = with(halves(), "UsePartColor", true);
	let part = body(&bricked);
	bricked.dom.get_by_ref_mut(part).unwrap().properties.remove(&rbx_dom_weak::ustr("Color"));
	let bricked = look(&studio, with(bricked, "BrickColor", BrickColor::from_number(23).unwrap()), FRONT);
	// Bright blue is 13, 105, 172 (reference/engine/datatypes/BrickColor)
	let plain = look(&studio, one(|part| (part.size, part.color) = (Vec3::new(4.0, 4.0, 0.2), [13, 105, 172])), FRONT).at(0.0, 0.0);
	for half in [bricked.at(1.0, 0.0), bricked.at(-1.0, 0.0)] {
		assert!((0..3).all(|channel| (half[channel] - plain[channel]).abs() <= 2), "Bright blue: {half:?} against {plain:?}");
	}
}

/// G:parts/solid-modeling: "You can adjust the tint of the resulting part(s) by changing their Color, but it will be mixed (multiplied)
/// with the face colors. This tints the result rather than overriding the face colors completely." A MeshPart whose faces are yellow,
/// with a cyan Color, is green; with a white one, yellow.
#[test]
fn a_mesh_results_color_multiplies_its_face_colors() {
	let studio = Studio::without_an_install("mesh-face-colors");
	let yellow = studio.file("yellow.mesh", &mesh_file(&[vec![square([255, 255, 0, 255])]], false));
	let shown = |color: Color3| look(&studio, with(mesh_part(&yellow), "Color", color), FRONT).at(0.5, 0.5);
	let plain = shown(Color3::new(1.0, 1.0, 1.0));
	assert!(plain[0] > 100 && plain[1] > 100 && plain[2] < 20, "{plain:?}");
	assert_eq!(hue(shown(Color3::new(0.0, 1.0, 1.0))), 1);
}

/// G:parts/solid-modeling: "PartOperations always have boxmapped UVs, which means each face will have the material/texture/decal from one
/// direction (one of -x, +x, -y, +y, -z, +z) applied to it. This can stretch textures." A face turned 36.9 degrees from the front takes
/// its stripes from there: 2 studs apart from the front, so 2.5 studs apart along the face.
#[test]
fn a_unions_turned_face_stretches_its_texture() {
	let studio = Studio::without_an_install("union-stretch");
	let stripes = studio.image("stripes.dds", 2, &[[255, 255, 255, 255], [255, 255, 255, 255], [0, 0, 0, 255], [0, 0, 0, 255]]);
	let normal = Vec3::new(0.0, 0.6, -0.8);
	let up = Vec3::new(0.0, 0.8, 0.6) * 2.5;
	let face = Face { corners: [-Vec3::X * 2.0 - up, -Vec3::X * 2.0 + up, Vec3::X * 2.0 + up, Vec3::X * 2.0 - up], normal, color: [0, 0, 0, 255] };
	let mut model = union(&[vec![face]], Vec3::new(4.0, 4.0, 3.0));
	let part = body(&model);
	let texture = Made::new("Texture").with_property("Texture", stripes).with_property("Face", Enum::from_u32(5)).with_property("StudsPerTileU", 2.0f32).with_property("StudsPerTileV", 2.0f32).with_property("ResampleMode", Enum::from_u32(1));
	model.child(part, texture);
	let shot = look(&studio, model, FRONT);
	let lit: Vec<bool> = (0..60).map(|step| shot.at(0.5, 1.9 - step as f32 / 16.0)[0] > 60).collect();
	let edges: Vec<usize> = (1..60).filter(|&step| lit[step] != lit[step - 1]).collect();
	assert!(edges.len() >= 3 && edges.windows(2).all(|pair| (15..=17).contains(&(pair[1] - pair[0]))), "a stripe every 16 pixels seen from the front: {edges:?}");
}

/// G:parts/solid-modeling: "MeshParts are not boxmapped. The UVs of the main part's mesh are used. Since Roblox does not currently have
/// multi-material support, the UVs of faces originating from the other parts are given UVs of (0, 0). For best results, ensure pixel
/// (0, 0) of your texture has a reasonable color." A MeshPart that solid modelling made (r-engine's mesh of it): its +X half kept the
/// main mesh's UVs, the middle of a 4 x 4 texture, blue; its -X half came from another part, at (0, 0). The texture's four corner
/// pixels are red, so the corner shows red whichever way it wraps; the rest is blue.
#[test]
fn a_mesh_results_faces_from_other_parts_show_pixel_0_0() {
	let studio = Studio::without_an_install("mesh-result-uvs");
	let (red, blue) = ([255, 0, 0, 255], [0, 0, 255, 255]);
	let pixels: Vec<[u8; 4]> = (0..16).map(|i| if [0, 3, 12, 15].contains(&i) { red } else { blue }).collect();
	let texture = studio.image("corners.dds", 4, &pixels);
	let face = |left: f32| Face { corners: [Vec3::new(left, -2.0, 0.0), Vec3::new(left, 2.0, 0.0), Vec3::new(left + 2.0, 2.0, 0.0), Vec3::new(left + 2.0, -2.0, 0.0)], normal: Vec3::NEG_Z, color: WHITE };
	let kept = [[0.25, 0.75], [0.25, 0.25], [0.75, 0.25], [0.75, 0.75]];
	let mut model = one(|part| (part.class, part.size) = ("MeshPart", Vec3::new(4.0, 4.0, 0.2)));
	let part = body(&model);
	model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.2));
	model.set(part, "REngineMesh", rengine_data(&[(face(0.0), kept), (face(-2.0), [[0.0; 2]; 4])]));
	model.set(part, "TextureID", texture);
	let shot = look(&studio, model, FRONT);
	// (the world's -X is at the right seen from the front)
	assert_eq!(hue(shot.at(1.0, 0.0)), 0, "the other part's face, at (0, 0): red");
	assert_eq!(hue(shot.at(-1.0, 0.0)), 2, "the main mesh's face, at its own UVs: blue");
}

/// G:parts/solid-modeling: "Click Negate. The part becomes translucent with a reddish tint to indicate its state." NegateOperation's page:
/// "A negated part turns pink and translucent as an indicator of its state." How pink and how translucent is unmodified Studio's, in Edit
/// mode: 3d-surface/audit-negate-colours/2026-12-19-212840-dd028e (scene::extract NEGATE_TINT). There a negated part is its own colour
/// times (1, 0.6, 0.634), drawn at Transparency 0.4 whether its own reads 0.1 or 0.5, and opaque at 0. So before a blue wall each looks
/// like the same mesh in that colour at that Transparency.
#[test]
fn a_negated_part_is_translucent_with_a_reddish_tint() {
	let studio = Studio::without_an_install("negated");
	let before_a_wall = |mut model: ModelBuilder, transparency: f32| {
		let part = body(&model);
		model.set(part, "Transparency", transparency);
		model.part(&PartSpec { name: "Wall".into(), size: Vec3::new(16.0, 16.0, 1.0), cframe: Affine3A::from_translation(Vec3::Z * 3.0), color: [0, 0, 255], ..Default::default() });
		look(&studio, model, FRONT).at(0.0, 0.0)
	};
	let size = Vec3::new(4.0, 4.0, 0.2);
	let negated = |color: [u8; 4], transparency: f32| before_a_wall(operation("NegateOperation", &[vec![square(color)]], size), transparency);
	let plain = |color: Color3, transparency: f32| before_a_wall(with(with(union(&[vec![square(WHITE)]], size), "UsePartColor", true), "Color", color), transparency);
	let alike = |what: &str, got: [i32; 3], want: [i32; 3]| assert!((0..3).all(|channel| (got[channel] - want[channel]).abs() <= 4), "{what}: {got:?}, not {want:?}");
	let pink = Color3::new(1.0, 0.6, 0.634);
	alike("as the negation leaves it", negated(WHITE, 0.1), plain(pink, 0.4));
	alike("at Transparency 0.5", negated(WHITE, 0.5), plain(pink, 0.4));
	alike("at Transparency 0", negated(WHITE, 0.0), plain(pink, 0.0));
	alike("a green part", negated([0, 200, 0, 255], 0.1), plain(Color3::new(0.0, 0.47, 0.0), 0.4));
	let (shown, white) = (negated(WHITE, 0.1), plain(Color3::new(1.0, 1.0, 1.0), 0.0));
	assert!(shown[0] > shown[1] + 8 && shown[2] > shown[1] + 40 && shown[0] < white[0], "reddish, with the wall's blue through it: {shown:?}");
}

/// G:parts/meshes: "MaterialVariant — Represents a custom material that not only applies PBR textures to the mesh surface but also adds
/// physical properties."
#[test]
fn a_material_variants_maps_show_on_a_mesh() {
	let studio = Studio::without_an_install("mesh-variant");
	let shown = varied(&studio, false);
	assert_eq!(hue(shown.at(0.5, 0.5)), 1, "the variant's green");
}

/// G:parts/meshes: "If you both add SurfaceAppearance as a child object and set the MaterialVariant in the mesh's properties, Studio only
/// applies the texture map settings of the SurfaceAppearance object to the mesh."
#[test]
fn a_surface_appearance_beats_a_material_variant() {
	let studio = Studio::without_an_install("mesh-variant-appearance");
	let shown = varied(&studio, true);
	assert_eq!(hue(shown.at(0.5, 0.5)), 2, "the SurfaceAppearance's blue");
}

/// A card with a green MaterialVariant and, with `appearance`, a blue SurfaceAppearance.
fn varied(studio: &Studio, appearance: bool) -> Shot {
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	let (green, blue) = (studio.flat("green.dds", GREEN), studio.flat("blue.dds", BLUE));
	let mut model = with(mesh_part(&card), "MaterialVariant", "Painted");
	let root = model.model;
	model.child(root, Made::new("MaterialVariant").with_name("Painted").with_property("BaseMaterial", Enum::from_u32(272)).with_property("ColorMap", green));
	if appearance {
		let part = body(&model);
		model.child(part, Made::new("SurfaceAppearance").with_property("ColorMap", blue));
	}
	look(studio, model, FRONT)
}

#[test]
fn shadow_faces_follow_a_mesh_moved_out_of_its_bind_pose() {
	let studio = Studio::without_an_install("posed-shadow");
	let mut face = square(WHITE);
	// Translate all four corners with Tip. Both sides cast into a point light six studs away.
	for corner in &mut face.corners {
		corner.y += 3.0;
	}
	let mesh = studio.file("caster.mesh", &mesh_file(&[vec![face]], true));
	let mut model = with(with(mesh_part(&mesh), "HasSkinnedMesh", true), "Size", Vector3::new(4.0, 2.0, 0.2));
	model = with(model, "DoubleSided", true);
	let part = body(&model);
	let root = model.child(part, Made::new("Bone").with_name("Root"));
	model.child(root, Made::new("Bone").with_name("Tip").with_property("CFrame", cframe(Affine3A::from_translation(Vec3::X * 24.0))));
	let scene = lit(model, daylight);
	let ahead = studio.renderer.prepare_views(&scene, &[view(FRONT, 0.0)], None, None, None).unwrap();
	let draw = &ahead.prepared.casters().draws[0];
	let center = Vec3::new(24.0, 1.5, 0.0);
	assert!(draw.mesh.bind.is_some() && draw.drawn_bounds.contains(center));
	assert!(draw.casts_shadow && draw.double_sided);
	for (axis, layer) in [(Vec3::Z, 4), (Vec3::NEG_Z, 5)] {
		let origin = center - axis * 6.0;
		let light = super::ShadowLight { origin, reach: 8.0, aim: glam::Vec4::ZERO, near: 0.05, face: 0.0, range: 8.0, side: 384, blur: 0.0823, across: 1.05 };
		let faces = super::light_shadow_matrices_at(&light);
		assert!(draw.shadows_light(origin, light.reach));
		assert!(super::light_face_holds(origin, false, axis, super::light_face_cone(), draw));
		assert!(!super::light_face_holds(origin, false, -axis, super::light_face_cone(), draw));
		for (index, matrix) in faces.into_iter().enumerate() {
			assert_eq!(draw.in_frustum(&super::culling::Frustum::new(matrix)), index == layer);
		}
	}
	let origin = center - Vec3::Z * 4.0;
	let light_view = glam::Mat4::look_at_rh(origin, center, Vec3::Y);
	let projection = glam::Mat4::orthographic_rh(-4.0, 4.0, -4.0, 4.0, 0.0, 8.0);
	let cascade = super::SunCascade {
		index: 0,
		center,
		radius: 4.0,
		holds: 4.0,
		texels: 128,
		view_proj: projection * light_view,
		far: 8.0,
		reach: 4.0,
		weights: [[0.0; 16]; 2],
		taps: 0,
		half: 4.0,
		read: [[0; 2], [127; 2]],
	};
	assert!(draw.in_frustum(&super::culling::Frustum::new(cascade.view_proj)));
	assert!(cascade.reaches(draw, Vec3::NEG_Z));
	assert!(!draw.shadows_light(origin + Vec3::X * 100.0, 8.0));
}

/// G:parts/meshes: "Skinning a rigged mesh allows the rigged mesh object to deform, stretch, and bend in a more realistic manner." A
/// strip whose upper half belongs to a bone: turning the bone swings that half aside, moving it away stretches the strip.
#[test]
fn a_skinned_mesh_bends_and_stretches_with_its_bones() {
	let studio = Studio::without_an_install("mesh-skinned");
	let cell = |low: f32, high: f32| Face { corners: [Vec3::new(-0.5, low, 0.0), Vec3::new(-0.5, high, 0.0), Vec3::new(0.5, high, 0.0), Vec3::new(0.5, low, 0.0)], normal: Vec3::NEG_Z, color: WHITE };
	let strip = studio.file("strip.mesh", &mesh_file(&[vec![cell(-2.0, 0.0), cell(0.0, 0.2), cell(0.2, 2.0)]], true));
	let posed = |tip: Affine3A| {
		let mut model = with(with(mesh_part(&strip), "HasSkinnedMesh", true), "DoubleSided", true);
		let part = body(&model);
		let root = model.child(part, Made::new("Bone").with_name("Root"));
		model.child(root, Made::new("Bone").with_name("Tip").with_property("CFrame", cframe(tip)));
		look(&studio, model, FRONT)
	};
	let straight = posed(Affine3A::IDENTITY);
	assert!(straight.drawn(0.0, 1.5) && straight.drawn(0.0, -1.5) && !straight.drawn(1.5, 0.0) && !straight.drawn(-1.5, 0.0));
	// a quarter turn about Z takes +Y to -X, at the right seen from the front
	let bent = posed(Affine3A::from_rotation_z(std::f32::consts::FRAC_PI_2));
	assert!(bent.drawn(1.5, 0.0) && !bent.drawn(0.0, 1.5) && bent.drawn(0.0, -1.5), "the upper half lies to the side, the lower stays");
	let stretched = posed(Affine3A::from_translation(Vec3::Y * 0.8));
	assert!((stretched.extent().1 - 4.8).abs() < 0.14, "{} studs tall", stretched.extent().1);
	assert!(stretched.drawn(0.0, 0.5), "the cell between stretches");
}

/// An R6 rig (or an R15 one) with every limb in place and these CharacterMeshes, seen from the front.
fn rig(studio: &Studio, rig_type: u32, meshes: Vec<Made>, shirt: Option<ContentId>) -> Shot {
	let mut model = ModelBuilder::new("Rig");
	let root = model.model;
	model.child(root, Made::new("Humanoid").with_property("RigType", Enum::from_u32(rig_type)).with_property("DisplayDistanceType", Enum::from_u32(2)));
	for (name, x, y) in LIMBS {
		let spec = PartSpec { name: name.into(), size: Vec3::new(1.0, 2.0, 0.5), cframe: Affine3A::from_translation(Vec3::new(x, y, 0.0)), color: [255; 3], ..Default::default() };
		model.part(&spec);
	}
	for mesh in meshes {
		model.child(root, mesh);
	}
	if let Some(shirt) = shirt {
		model.child(root, Made::new("Shirt").with_property("ShirtTemplate", shirt));
	}
	look(studio, model, FRONT)
}

/// The limbs in the order of Enum.BodyPart from Torso on, spread out so that each shows alone
const LIMBS: [(&str, f32, f32); 5] = [("Torso", 0.0, 0.0), ("Left Arm", 2.0, 1.5), ("Right Arm", -2.0, 1.5), ("Left Leg", 2.0, -1.5), ("Right Leg", -2.0, -1.5)];

/// A small card in place of a limb, in `color`.
fn limb_mesh(studio: &Studio, body_part: u32) -> Made {
	let small = Face { corners: square(WHITE).corners.map(|corner| corner * 0.15 - Vec3::Z * 0.3), ..square(WHITE) };
	let mesh = studio.file("limb.mesh", &mesh_file(&[vec![small]], false));
	Made::new("CharacterMesh").with_property("BodyPart", Enum::from_u32(body_part)).with_property("MeshContent", Content::from_uri(mesh.as_str()))
}

/// Whether each limb shows at its own size (not at its small card's).
fn whole(shot: &Shot) -> Vec<bool> {
	// the world's +X is at the left seen from the front
	LIMBS.iter().map(|&(_, x, y)| shot.drawn(-x, y + 0.6)).collect()
}

/// CharacterMesh.BodyPart: "The part of the Character's body that is affected."
#[test]
fn a_character_mesh_affects_its_body_part_alone() {
	let studio = Studio::without_an_install("character-mesh-part");
	assert_eq!(whole(&rig(&studio, 0, Vec::new(), None)), vec![true; 5]);
	for limb in 0..5 {
		let shown = whole(&rig(&studio, 0, vec![limb_mesh(&studio, limb as u32 + 1)], None));
		assert_eq!(shown, (0..5).map(|other| other != limb).collect::<Vec<_>>(), "for the {}", LIMBS[limb].0);
	}
}

/// CharacterMesh.MeshContent: "Loads a mesh and applies it to the body part given by CharacterMesh.BodyPart.", and "Defaults to empty
/// Content.": without one the limb keeps its own shape.
#[test]
fn a_character_meshs_content_is_its_body_parts_mesh() {
	let studio = Studio::without_an_install("character-mesh-content");
	let shown = rig(&studio, 0, vec![limb_mesh(&studio, 1)], None);
	assert!(shown.drawn(0.0, 0.0) && !shown.drawn(0.0, 0.6), "the small card is the torso");
	let empty = rig(&studio, 0, vec![Made::new("CharacterMesh").with_property("BodyPart", Enum::from_u32(1))], None);
	assert_eq!(empty.furthest(&rig(&studio, 0, Vec::new(), None)), 0);
}

/// CharacterMesh.BaseTextureContent: "holding the base texture applied to the R6 body part's mesh.", and "Defaults to empty Content."
#[test]
fn a_character_meshs_base_texture_content_shows() {
	let studio = Studio::without_an_install("character-mesh-base");
	let red = studio.flat("red.dds", RED);
	let shown = |mesh: Made| rig(&studio, 0, vec![mesh], None).at(0.0, 0.0);
	let plain = shown(limb_mesh(&studio, 1));
	assert!(plain.iter().all(|&channel| channel > 100), "no texture by default: {plain:?}");
	assert_eq!(hue(shown(limb_mesh(&studio, 1).with_property("BaseTextureContent", Content::from_uri(red.as_str())))), 0);
}

/// CharacterMesh.OverlayTextureContent: "The overlay covers Shirts, Pants, T-Shirts, and CharacterMesh.BaseTextureContent.", and "Defaults
/// to empty Content."
#[test]
fn a_character_meshs_overlay_content_covers_the_rest() {
	let studio = Studio::without_an_install("character-mesh-overlay");
	let (red, green, blue) = (studio.flat("red.dds", RED), studio.flat("green.dds", GREEN), studio.flat("blue.dds", BLUE));
	let mesh = || limb_mesh(&studio, 1).with_property("BaseTextureContent", Content::from_uri(red.as_str()));
	let overlaid = || mesh().with_property("OverlayTextureContent", Content::from_uri(blue.as_str()));
	assert_eq!(hue(rig(&studio, 0, vec![mesh()], None).at(0.0, 0.0)), 0, "the base texture without an overlay");
	assert_eq!(hue(rig(&studio, 0, vec![overlaid()], None).at(0.0, 0.0)), 2);
	assert_eq!(hue(rig(&studio, 0, vec![overlaid()], Some(green)).at(0.0, 0.0)), 2, "over a Shirt");
}

/// CharacterMesh: "It has no effect in R15 characters."; CharacterMesh.MeshContent, CharacterMesh.BaseTextureContent and
/// CharacterMesh.OverlayTextureContent: "Like the rest of CharacterMesh, it only affects R6 characters."
#[test]
fn a_character_mesh_leaves_r15_characters_alone() {
	let studio = Studio::without_an_install("character-mesh-r15");
	let blue = studio.flat("blue.dds", BLUE);
	// an R15 character's limbs, the parts named as its torso and arms are
	let shown = |mesh: bool| {
		let mut model = ModelBuilder::new("Rig");
		let root = model.model;
		model.child(root, Made::new("Humanoid").with_property("RigType", Enum::from_u32(1)).with_property("DisplayDistanceType", Enum::from_u32(2)));
		let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
		for (name, x) in [("UpperTorso", 0.0f32), ("LeftUpperArm", 1.5)] {
			let part: Ref = model.part(&PartSpec { class: "MeshPart", name: name.into(), size: Vec3::new(1.0, 2.0, 0.2), cframe: Affine3A::from_translation(Vec3::X * x), color: [255; 3], ..Default::default() });
			model.set(part, "MeshId", card.clone());
			model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.2));
		}
		if mesh {
			for body_part in 0..6 {
				let textured = limb_mesh(&studio, body_part).with_property("BaseTextureContent", Content::from_uri(blue.as_str())).with_property("OverlayTextureContent", Content::from_uri(blue.as_str()));
				model.child(root, textured);
			}
		}
		look(&studio, model, FRONT)
	};
	let plain = shown(false);
	assert!(plain.drawn(0.0, 0.5) && plain.drawn(-1.5, 0.5));
	assert_eq!(shown(true).furthest(&plain), 0);
}

/// A SpecialMesh's file with no texture on a Plastic part shines as SmoothPlastic; with a texture, and on a block, Plastic keeps its
/// own shine.
/// Source: studio-automation board/sim-53d9d2c characters, avatars (R6-hat, R6-acc-hat-mesh, R6-acc-hat-textured, R6-acc-many)
#[test]
fn a_plain_file_mesh_on_plastic_shines_as_smooth_plastic() {
	const SMOOTH_PLASTIC: u32 = 272;
	let studio = Studio::without_an_install("file-mesh-shine");
	let card = studio.file("card.mesh", &mesh_file(&[vec![square(WHITE)]], false));
	let gray = studio.flat("gray.dds", [90, 90, 90, 255]);
	let shown = |material: u32, mesh: Option<bool>| {
		let mut model = one(|part| {
			part.material = material;
			part.color = [40; 3];
			// its front face up, toward the noon sun and the camera
			part.cframe = Affine3A::from_rotation_x(std::f32::consts::FRAC_PI_2);
		});
		let part = body(&model);
		if let Some(textured) = mesh {
			let file = special(5).with_property("MeshId", card.clone());
			model.child(part, if textured { file.with_property("TextureId", gray.clone()) } else { file });
		}
		let noon = |environment: &mut crate::scene::Environment| (environment.brightness, environment.clock_time, environment.geographic_latitude) = (1.0, 12.0, 0.0);
		shoot(&studio, &lit(model, noon), &view(Vec3::Y, 0.0))
	};
	let apart = |mesh: Option<bool>| shown(super::materials::PLASTIC, mesh).furthest(&shown(SMOOTH_PLASTIC, mesh));
	assert_eq!(apart(Some(false)), 0, "the plain file");
	assert!(apart(Some(true)) > 0, "the textured one");
	assert!(apart(None) > 0, "a block");
}

/// The light grid is read 6 studs along the normal the vertices' own make between them, unnormalised: 3 studs out of the middle of a
/// face whose corners' normals lean 60 degrees either way, where more of the sky shows past a roof than 6 studs out of a flat one.
/// Source: studio-automation board/sim-53d9d2c characters, avatars, mesh-parts (R6-plain, R6-pants-grid, R6-back, mesh-sphere)
#[test]
fn a_curved_mesh_reads_the_light_grid_along_its_interpolated_normal() {
	let studio = Studio::without_an_install("grid-normal");
	let middle = |lean: f32| {
		let mut file = mesh_file(&[vec![square(WHITE)]], false);
		// a vertex is 40 bytes from byte 37 on, its normal the second three floats
		for (corner, side) in [-1.0f32, -1.0, 1.0, 1.0].into_iter().enumerate() {
			let normal = [side * lean.sin(), 0.0, -lean.cos()];
			let bytes: Vec<u8> = normal.iter().flat_map(|value| value.to_le_bytes()).collect();
			file[37 + corner * 40 + 12..][..12].copy_from_slice(&bytes);
		}
		let mut model = one(|_| ());
		let part = body(&model);
		model.child(part, special(5).with_property("MeshId", studio.file(&format!("lean-{lean}.mesh"), &file)));
		model.part(&PartSpec { name: "Roof".into(), size: Vec3::new(80.0, 1.0, 60.0), cframe: Affine3A::from_translation(Vec3::new(0.0, 6.0, -34.0)), ..Default::default() });
		let sky = |environment: &mut crate::scene::Environment| {
			(environment.brightness, environment.ambient, environment.outdoor_ambient) = (0.0, Vec3::ZERO, Vec3::splat(0.6));
			(environment.environment_diffuse_scale, environment.environment_specular_scale) = (0.0, 0.0);
			// without them nothing is sheltered from the sky
			environment.global_shadows = true;
		};
		let request = ViewRequest { camera: CameraSpec::LookAt { eye: [0.0, 0.0, -5.0], target: [0.0; 3], fov: 40.0 }, ..view(FRONT, 0.0) };
		let shot = shoot(&studio, &lit(model, sky), &request);
		let at = (request.height as usize / 2 * request.width as usize + request.width as usize / 2) * 4;
		shot.0[at + 1] as i32
	};
	let (flat, curved) = (middle(0.0), middle(std::f32::consts::FRAC_PI_3));
	assert!(curved > flat + 8, "flat {flat}, curved {curved}");
}

/// How far apart the darkest and the brightest pixel are inside the box round the picture's middle, of a model seen from so far that
/// a stud is a pixel.
fn contrast_from_afar(studio: &Studio, model: ModelBuilder, [across, tall]: [usize; 2]) -> i32 {
	const SIDE: u32 = 48;
	let fov = 2.0 * (SIDE as f32 * 0.5 / 400.0).atan().to_degrees();
	let camera = CameraSpec::LookAt { eye: [0.0, 0.0, -400.0], target: [0.0; 3], fov };
	let request = ViewRequest { width: SIDE, height: SIDE, camera, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
	let (images, _) = studio.renderer.render(&lit(model, daylight), std::slice::from_ref(&request)).unwrap();
	let middle = SIDE as usize / 2;
	let levels: Vec<i32> = (middle - tall / 2..middle + tall / 2)
		.flat_map(|y| (middle - across / 2..middle + across / 2).map(move |x| (y * SIDE as usize + x) * 4))
		.map(|at| images[0].rgba[at] as i32)
		.collect();
	levels.iter().max().unwrap() - levels.iter().min().unwrap()
}

/// Bars of black and white, `wide` pixels each, 128 pixels across, a pixel further every 16 rows (so that no spacing of the screen's
/// pixels meets them all at one place): gray from the level with both of a pair in a pixel on.
fn bars(studio: &Studio, wide: usize) -> ContentId {
	let pixels: Vec<[u8; 4]> = (0..128 * 128).map(|at| if ((at % 128 + at / 128 / 16) / wide).is_multiple_of(2) { [0, 0, 0, 255] } else { [255; 4] }).collect();
	studio.image(&format!("bars-{wide}.dds"), 128, &pixels)
}

/// A character's clothing and its face are read at their finest level however small they are on the screen, where the same image on a
/// block has blurred to gray.
/// Source: studio-automation board/sim-53d9d2c avatars, characters (R6-shirt-and-pants, crowd-ten, R6-face-close)
#[test]
fn clothing_and_faces_keep_their_finest_level() {
	let studio = Studio::without_an_install("composite-levels");
	let image = bars(&studio, 4);
	let decal = || Made::new("Decal").with_name("face").with_property("Face", Enum::from_u32(5)).with_property("Texture", image.clone());
	let mut block = one(|part| part.size = Vec3::new(14.0, 14.0, 7.0));
	let part = body(&block);
	block.child(part, decal());
	assert!(contrast_from_afar(&studio, block, [8, 8]) < 40, "a block's decal is gray");
	for rig_type in [0, 1] {
		let mut head = ModelBuilder::new("Rig");
		let root = head.model;
		head.child(root, Made::new("Humanoid").with_property("RigType", Enum::from_u32(rig_type)).with_property("DisplayDistanceType", Enum::from_u32(2)));
		let part = head.part(&PartSpec { name: "Head".into(), size: Vec3::new(14.0, 14.0, 14.0), color: [255; 3], material: 256, ..Default::default() });
		head.child(part, special(0));
		head.child(part, decal());
		let contrast = contrast_from_afar(&studio, head, [8, 8]);
		assert!(contrast > 80, "rig type {rig_type}: the face keeps its bars: {contrast}");
	}
	let mut torso = ModelBuilder::new("Rig");
	let root = torso.model;
	torso.child(root, Made::new("Humanoid").with_property("DisplayDistanceType", Enum::from_u32(2)));
	torso.child(root, Made::new("Shirt").with_property("ShirtTemplate", bars(&studio, 1)));
	// a pixel is 2.2 of the template's
	torso.part(&PartSpec { name: "Torso".into(), size: Vec3::new(13.0, 13.0, 7.0), color: [255; 3], ..Default::default() });
	let contrast = contrast_from_afar(&studio, torso, [10, 10]);
	assert!(contrast > 80, "the shirt keeps its bars: {contrast}");
}
