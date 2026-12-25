// parity-page: measured-rules group="Decals' shine on a FileMesh or a Head"
//! Which Material a Decal shines by on a part that a FileMesh draws, against an unmodified Studio, recorded through its documented
//! scripting API and screen captures (studio-public-api decal-material: materials.luau, two takes in Edit mode from separate sessions
//! and one of a playtest's client, alike to the level, Studio 0.751.0.7511605), graphics quality level 21. The recording draws a ball
//! Studio comes with; the ball here is the tests' own.

use super::fixture_state::file_uri;
use super::neon_mesh_tests::ball_mesh;
use super::texture_alpha_tests::Kit;
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Color3, Content, ContentId, Enum};

/// Where each ball is read: the normals (x, y) of five points about the sun's glint and one far from it
const POINTS: [(f32, f32); 6] = [(-0.41, 0.79), (-0.41, 0.7), (-0.41, 0.6), (-0.3, 0.79), (-0.2, 0.6), (0.3, -0.3)];

/// A black Decal on a FileMesh shines by its part's own Material, though the mesh itself shows none of it: wide and faint over Plastic,
/// Sand and Fabric, as on a Part of Shape Ball, and with a TextureId as without. r-object 0.34.0 drew the ones without a TextureId with
/// the small bright glint a Decal has over SmoothPlastic, up to 157 levels off at these points of the recording.
#[test]
fn a_decal_on_a_file_mesh_shines_by_its_parts_own_material() {
	let kit = Kit::new("decal-material");
	let ball = kit.state.path().join("ball.mesh");
	std::fs::write(&ball, ball_mesh()).unwrap();
	let white = kit.state.path().join("white.png");
	crate::output::write_png(&white, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
	let white = file_uri(&white);
	let (sand, fabric) = (1296, 1312);
	// (its place in the recording's grid, its Material, whether the mesh has a TextureId, the recorded levels)
	let balls = [
		([-5.0, 2.5], materials::PLASTIC, false, [105.7, 104.8, 72.7, 104.7, 39.8, 0.0]),
		([5.0, 2.5], sand, false, [65.6, 57.4, 42.4, 55.1, 23.2, 0.0]),
		([10.0, 2.5], fabric, false, [44.5, 36.8, 28.1, 39.0, 18.8, 0.0]),
		([-5.0, -2.5], materials::PLASTIC, true, [99.3, 89.4, 55.1, 98.4, 30.0, 0.0]),
		([5.0, -2.5], sand, true, [61.0, 51.2, 36.2, 50.5, 20.0, 0.0]),
		([10.0, -2.5], fabric, true, [40.2, 33.2, 24.9, 35.0, 16.5, 0.0]),
	];
	let mut model = ModelBuilder::new("Model");
	for ([x, y], material, textured, _) in balls {
		let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(x, y, 0.0)), size: Vec3::splat(4.0), material, transparency: 1.0, cast_shadow: false, ..Default::default() });
		let mut mesh = InstanceBuilder::new("SpecialMesh")
			.with_property("MeshType", Enum::from_u32(crate::scene::extract::mesh_type::FILE_MESH))
			.with_property("MeshId", ContentId::from(file_uri(&ball)));
		if textured {
			mesh = mesh.with_property("TextureContent", Content::from_uri(white.as_str()));
		}
		model.child(part, mesh);
		model.child(part, InstanceBuilder::new("Decal").with_property("Texture", ContentId::from(white.as_str())).with_property("Color3", Color3::new(0.0, 0.0, 0.0)));
	}
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let env = &mut scene.environment;
	(env.clock_time, env.geographic_latitude, env.brightness, env.global_shadows) = (14.0, 0.0, 3.0, false);
	(env.ambient, env.outdoor_ambient, env.environment_diffuse_scale, env.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
	let (width, height) = (1367, 618);
	let camera = CameraSpec::LookAt { eye: [0.0, 0.0, 60.0], target: [0.0; 3], fov: 24.0 };
	let project = camera.place(None, width, height).view_projection(width as f32 / height as f32);
	// (white behind them, so that a ball that isn't drawn reads as none)
	let request = ViewRequest { width, height, camera, background: Background::Color([1.0; 3]), bloom: false, ..Default::default() };
	let pixels = kit.render(&scene, &request);
	for ([x, y], material, textured, recorded) in balls {
		for ((right, up), studio) in POINTS.into_iter().zip(recorded) {
			let normal = Vec3::new(right, up, (1.0 - right * right - up * up).sqrt());
			let clip = project * (Vec3::new(x, y, 0.0) + normal * 2.0).extend(1.0);
			let (column, row) = (((clip.x / clip.w * 0.5 + 0.5) * width as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * height as f32) as usize);
			let drawn = pixels[(row * width as usize + column) * 3 + 1];
			assert!((drawn - studio).abs() <= 10.0, "Material {material}, TextureId {textured}, at the normal {right}, {up}: {drawn}, recorded {studio}");
		}
	}
}
