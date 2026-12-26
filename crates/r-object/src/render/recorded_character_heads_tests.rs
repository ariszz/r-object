// parity-page: measured-rules group="A character's classic Head by its Material"
//! The Material of a character's classic Head (a Part under a SpecialMesh), against an unmodified Studio recorded through its documented
//! scripting API and screen captures (studio-public-api head-material, two sessions' Edit mode and a play test's client,
//! Studio 0.751.0.7511605), graphics quality level 21: R15 and R6 heads of MeshType Head and FileMesh, with and without a TextureId,
//! beside the same SpecialMesh on a lone part, the sun behind the camera and its highlight in view. 43 materials at Transparency 0;
//! Plastic, SmoothPlastic, Neon, Glass, ForceField, Metal, DiamondPlate, Foil and Sand at 0.5 too, with and without a black Decal.

use super::fixture_state::file_uri;
use super::texture_alpha_tests::Kit;
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use crate::scene::extract::mesh_type;
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Content, Enum, Vector3};

/// `Enum.Material` values.
const PLASTIC: u32 = 256;
const SMOOTH_PLASTIC: u32 = 272;
const NEON: u32 = 288;
const WOOD: u32 = 512;
const METAL: u32 = 1088;
const SAND: u32 = 1296;
const GLASS: u32 = 1568;
const FORCEFIELD: u32 = 1584;

/// A head's SpecialMesh.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mesh {
	Head,
	File,
	Textured,
}

struct Heads {
	kit: Kit,
	ball: String,
	map: String,
}

impl Heads {
	fn new(name: &str) -> Self {
		let kit = Kit::new(name);
		let path = kit.state.path().join("ball.mesh");
		std::fs::write(&path, super::neon_mesh_tests::ball_mesh()).unwrap();
		let map = kit.map(255, 255);
		Self { kit, ball: file_uri(&path), map }
	}

	/// A head before a grey wall, on a rig of `rig`'s RigType or on no character; None is the wall alone.
	fn scene(&self, head: Option<(Option<u32>, Mesh, u32, f32)>, decal: bool) -> Scene {
		let mut model = ModelBuilder::new("Rig");
		let root = model.model;
		if let Some((rig, mesh, material, transparency)) = head {
			if let Some(rig) = rig {
				model.child(root, InstanceBuilder::new("Humanoid").with_property("RigType", Enum::from_u32(rig)).with_property("DisplayDistanceType", Enum::from_u32(2)));
			}
			let head = model.part(&PartSpec { name: "Head".into(), size: Vec3::splat(1.2), color: [204, 153, 102], material, transparency, ..Default::default() });
			let mut special = InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(if mesh == Mesh::Head { mesh_type::HEAD } else { mesh_type::FILE_MESH }));
			if mesh != Mesh::Head {
				special = special.with_property("MeshContent", Content::from_uri(self.ball.as_str())).with_property("Scale", Vector3::new(0.3, 0.3, 0.3));
			}
			if mesh == Mesh::Textured {
				special = special.with_property("TextureContent", Content::from_uri(self.map.as_str()));
			}
			model.child(head, special);
			if decal {
				// (two: a head can take a single one into its own surface, `composite_face`)
				for _ in 0..2 {
					model.child(head, InstanceBuilder::new("Decal").with_property("TextureContent", Content::from_uri(self.map.as_str())).with_property("Face", Enum::from_u32(5)));
				}
			}
		}
		model.part(&PartSpec { name: "Wall".into(), size: Vec3::new(20.0, 20.0, 1.0), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, 4.0)), color: [60, 90, 120], material: SMOOTH_PLASTIC, cast_shadow: false, ..Default::default() });
		crate::scene::extract::extract(&model.into_document())
	}

	/// Its picture, under the sun beside the camera or under a flat light alone.
	fn picture(&self, head: Option<(Option<u32>, Mesh, u32, f32)>, sun: bool) -> Vec<f32> {
		let mut scene = self.scene(head, false);
		let env = &mut scene.environment;
		(env.clock_time, env.geographic_latitude, env.brightness) = (9.0, 60.0, if sun { 3.0 } else { 0.0 });
		(env.ambient, env.outdoor_ambient) = (Vec3::splat(if sun { 0.2 } else { 0.6 }), Vec3::ZERO);
		(env.environment_diffuse_scale, env.environment_specular_scale, env.global_shadows) = (0.0, 0.0, false);
		let request = ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -6.0], target: [0.0; 3], fov: 20.0 }, background: Background::Color([0.0; 3]), bloom: !sun, ..Default::default() };
		self.kit.render(&scene, &request)
	}

	/// What its head is drawn with, and its Decals' roughness.
	fn drawn(&self, rig: Option<u32>, mesh: Mesh, material: u32, transparency: f32) -> (InstanceData, f32) {
		let scene = self.scene(Some((rig, mesh, material, transparency)), true);
		let part = scene.parts.iter().find(|part| part.path.ends_with("Head")).unwrap();
		let context = PartContext { neon_share: 1.0, use_2022: true, viewport: false, surface_maps: false, play: false, stand_ins: None, local_keys: None };
		let mut errors = Vec::new();
		let surface = self.kit.renderer.part_material(part, &scene.materials, &mut errors, None, None);
		let shape = self.kit.renderer.part_mesh(part).map(|mesh| (mesh, true));
		let (prepared, _) = self.kit.renderer.prepare_part(part, shape, surface, errors, 0, &context);
		assert_eq!(prepared.instances.len(), 3, "a head and its Decals: {:?}", prepared.missing);
		let (decals, head): (Vec<_>, Vec<_>) = prepared.instances.into_iter().partition(|instance| instance.flags[1] & TEX_DECAL != 0);
		(head[0], decals[0].params[0])
	}
}

fn apart(a: &[f32], b: &[f32]) -> f32 {
	a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
}

/// The shading, roughness and metalness of a character's head: its own Material's while it is opaque or a FileMesh's texture is on it
/// (Neon Plastic's, Glass lit), SmoothPlastic's on any other, and never the Material's maps. The Decal on it shines by the head's own
/// Material all the same.
#[test]
fn a_characters_head_is_lit_by_its_material_when_opaque_or_textured() {
	let heads = Heads::new("character-heads-material");
	let plastic = [0.6, 0.0];
	for rig in [0, 1] {
		for mesh in [Mesh::Head, Mesh::File, Mesh::Textured] {
			for transparency in [0.0, 0.001, 0.5] {
				for (material, own) in [(PLASTIC, plastic), (SMOOTH_PLASTIC, [materials::DECAL_ROUGHNESS_SMOOTH, 0.0]), (NEON, plastic), (GLASS, [materials::decal_shine(GLASS, true).0, 0.0]), (WOOD, [0.7, 0.0]), (METAL, [0.35, 1.0]), (SAND, [0.75, 0.0]), (FORCEFIELD, [1.0, 0.0])] {
					let shown = transparency == 0.0 || mesh == Mesh::Textured;
					let (drawn, decal) = heads.drawn(Some(rig), mesh, material, transparency);
					let case = format!("rig {rig}, {mesh:?}, material {material} at {transparency}");
					assert_eq!(drawn.flags[0], if shown && material == FORCEFIELD { materials::SHADING_FORCEFIELD } else { materials::SHADING_STANDARD }, "{case}");
					assert_eq!([drawn.params[0], drawn.params[1]], if shown { own } else { [0.4, 0.0] }, "{case}");
					assert_eq!(drawn.flags[1] & TEX_MATERIAL, 0, "{case}: no maps");
					assert_eq!(decal, materials::decal_shine(material, true).0, "{case}: its Decal");
				}
			}
		}
	}
}

/// In the dark but for a flat light, with bloom, an opaque Neon head is the Plastic one with no glow around it, and a Glass one shows
/// nothing of the wall behind it. r-object 0.34.0 drew the Neon one 201 levels off.
#[test]
fn a_characters_opaque_head_neither_glows_nor_refracts() {
	let heads = Heads::new("character-heads-opaque");
	let wall = heads.picture(None, false);
	for rig in [0, 1] {
		for mesh in [Mesh::Head, Mesh::File, Mesh::Textured] {
			let plastic = heads.picture(Some((Some(rig), mesh, PLASTIC, 0.0)), false);
			assert!(apart(&plastic, &wall) > 30.0, "rig {rig}, {mesh:?}: a head is drawn");
			for material in [NEON, GLASS] {
				let off = apart(&plastic, &heads.picture(Some((Some(rig), mesh, material, 0.0)), false));
				assert!(off <= 3.0, "rig {rig}, {mesh:?}, material {material}: {off} levels from Plastic");
			}
		}
	}
}

/// Under the sun an opaque head, and a textured one at any Transparency, keeps Metal's shine and SmoothPlastic's sharper one; without a
/// texture a see-through one is the SmoothPlastic one in every material, as on a lone part.
#[test]
fn a_characters_heads_shine_as_their_material_under_the_sun() {
	let heads = Heads::new("character-heads-sun");
	let wall = heads.picture(None, true);
	for rig in [0, 1] {
		for mesh in [Mesh::Head, Mesh::File, Mesh::Textured] {
			for transparency in [0.0, 0.5] {
				let picture = |rig: Option<u32>, material: u32| heads.picture(Some((rig, mesh, material, transparency)), true);
				let smooth = picture(Some(rig), SMOOTH_PLASTIC);
				assert!(apart(&smooth, &wall) > 30.0, "rig {rig}, {mesh:?} at {transparency}: a head is drawn");
				for material in [PLASTIC, METAL, SAND] {
					let off = apart(&smooth, &picture(Some(rig), material));
					if transparency == 0.0 || mesh == Mesh::Textured {
						assert!(off > 10.0, "rig {rig}, {mesh:?}, material {material} at {transparency}: {off} levels from SmoothPlastic");
					} else {
						assert!(off <= 1.0, "rig {rig}, {mesh:?}, material {material} at {transparency}: {off} levels from SmoothPlastic");
					}
				}
				if transparency > 0.0 || mesh == Mesh::Textured {
					let off = apart(&picture(Some(rig), METAL), &picture(None, METAL));
					assert!(off <= 1.0, "rig {rig}, {mesh:?} at {transparency}: {off} levels from a lone part's");
				}
			}
		}
	}
}

/// A MeshType Head on a part of no character shows no ForceField either, at Transparency 0 and 0.5: Studio draws it as SmoothPlastic,
/// where r-object 0.34.0 drew the rim, 46 levels off.
#[test]
fn a_lone_head_shows_no_forcefield() {
	let heads = Heads::new("lone-head-forcefield");
	let wall = heads.picture(None, false);
	for transparency in [0.0, 0.5] {
		let smooth = heads.picture(Some((None, Mesh::Head, SMOOTH_PLASTIC, transparency)), false);
		assert!(apart(&smooth, &wall) > 10.0, "at {transparency}: a head is drawn");
		let off = apart(&smooth, &heads.picture(Some((None, Mesh::Head, FORCEFIELD, transparency)), false));
		assert!(off <= 1.0, "at {transparency}: {off} levels from SmoothPlastic");
	}
}
