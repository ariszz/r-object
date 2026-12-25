//! A MeshPart's or SpecialMesh's own texture: its alpha is the part's coverage only past
//! `scene::OPAQUE_TRANSPARENCY`, in its colour and its shadow alike, and a MeshPart showing an EditableMesh
//! casts no shadow (docs/materials.md "Texture alpha on MeshParts and SpecialMeshes"); a part of a Humanoid's model takes
//! it past Transparency 0. Held to recordings maintainers made with our own automation tool (studio-automation) of a Roblox
//! Studio 0.751.0.7511587 client at identity 2 and graphics quality level 21: red 4-stud cards of Studio's built-in quad
//! mesh under a 64 x 64 tan EditableImage of ours (alpha 0, 128 or 255, or 255 and 0 by halves) before a green wall (the
//! tests' 32 x 32 views at 320 x 320, the middle read as the middle 10 x 10) or over a floor under the sun or a shadowed
//! PointLight (96 x 96); two takes in fresh sessions that agree at every pixel (automation/rules/texture-alpha, 2026-12-19).

use super::fixture_state::{FixtureState, file_uri};
use super::recorded_scenes::Shot;
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Content, ContentId, Enum, Vector3};

// SpecialMeshes of the install's own square mesh under its gradient.png, whose alpha runs from 0 at the edges, stored black, to 255 in the
// middle. Two recordings of our own automation tool (studio-automation), a level the mean of both over 3 x 3 pixels
static MESH_ALPHA_WALL: Shot = Shot::installed("doc-mesh-alpha-wall", [0.0, 50.0, 24.0], [0.0, 50.0, 0.0], 50.0);
static MESH_ALPHA_SUN: Shot = Shot::installed("doc-mesh-alpha-sun", [0.0, 58.0, 22.0], [0.0, 50.0, 0.0], 50.0);
static MESH_ALPHA_LAMP: Shot = Shot::installed("doc-mesh-alpha-lamp", [0.0, 58.0, 22.0], [0.0, 50.0, 0.0], 50.0);
static MESH_ALPHA_VIEWPORT: Shot = Shot::installed("doc-mesh-alpha-viewport", [0.0, 50.0, 24.0], [0.0, 50.0, 0.0], 50.0).with_gui_scale(1.5);

pub(super) struct Kit {
	pub(super) renderer: Renderer,
	pub(super) state: FixtureState,
	/// a 4 x 4 stud quad, both faces (vertex_colour_tests::quad_mesh)
	pub(super) mesh: String,
	/// the same quad as the engine emulator writes an EditableMesh's snapshot
	editable: String,
	/// the quad with every vertex at alpha 0
	clear: String,
}

/// How the card draws its texture.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
	MeshPart,
	SpecialMesh,
	/// a MeshPart of a mesh whose vertices are at alpha 0
	Clear,
}

/// Where a card's MeshPart is: alone in the model, as an R15 or R6 character's Head, or as an Accessory's Handle
/// on an R15 character.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Holder {
	Alone,
	R15Head,
	R6Head,
	Handle,
}

impl Kit {
	pub(super) fn new(name: &str) -> Self {
		let state = FixtureState::new(name);
		std::fs::create_dir_all(state.path().join("editable-meshes")).unwrap();
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let bytes = super::vertex_colour_tests::quad_mesh([255; 4]);
		let mesh_path = state.path().join("card.mesh");
		std::fs::write(&mesh_path, &bytes).unwrap();
		let editable_path = state.path().join("editable-meshes").join("0123456789abcdef-232.mesh");
		std::fs::write(&editable_path, &bytes).unwrap();
		let clear_path = state.path().join("clear.mesh");
		std::fs::write(&clear_path, super::vertex_colour_tests::quad_mesh([255, 255, 255, 0])).unwrap();
		Self { renderer: Renderer::new(gpu, assets).expect("a renderer"), mesh: file_uri(&mesh_path), editable: file_uri(&editable_path), clear: file_uri(&clear_path), state }
	}

	/// A 64 x 64 image of (204, 153, 102): its left half (u < 0.5) at alpha `left`, its right half at `right`.
	pub(super) fn map(&self, left: u8, right: u8) -> String {
		let path = self.state.path().join(format!("tan-{left}-{right}.png"));
		let rgba: Vec<u8> = (0..64u32 * 64).flat_map(|index| [204, 153, 102, if index % 64 < 32 { left } else { right }]).collect();
		crate::output::write_png(&path, 64, 64, &rgba, false).unwrap();
		file_uri(&path)
	}

	/// A red 4 x 4 card at `cframe` drawing the quad as `kind` with `texture` (or the EditableMesh snapshot's
	/// quad, untextured, when `editable`; the quad at vertex alpha 0 for `Kind::Clear`), at `transparency`.
	pub(super) fn card(&self, model: &mut ModelBuilder, kind: Kind, texture: Option<&str>, transparency: f32, cframe: Affine3A, editable: bool) {
		let color = [220, 40, 40];
		match kind {
			Kind::MeshPart | Kind::Clear => {
				let part = model.part(&PartSpec { class: "MeshPart", name: "Card".into(), cframe, size: Vec3::new(4.0, 4.0, 0.05), color, material: 272, transparency, ..Default::default() });
				let mesh = if editable { &self.editable } else if kind == Kind::Clear { &self.clear } else { &self.mesh };
				model.set(part, "MeshContent", Content::from_uri(mesh.as_str()));
				model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.05));
				if let Some(texture) = texture {
					model.set(part, "TextureContent", Content::from_uri(texture));
				}
			}
			Kind::SpecialMesh => {
				let part = model.part(&PartSpec { name: "Card".into(), cframe, size: Vec3::new(4.0, 4.0, 0.05), color, material: 272, transparency, ..Default::default() });
				let mut mesh = InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(5)).with_property("MeshId", ContentId::from(self.mesh.as_str()));
				if let Some(texture) = texture {
					mesh = mesh.with_property("TextureId", ContentId::from(texture));
				}
				model.child(part, mesh);
			}
		}
	}

	/// `card`'s red MeshPart quad held as `holder` says (a character: a Model with a Humanoid of the rig type).
	fn held_card(&self, model: &mut ModelBuilder, holder: Holder, texture: Option<&str>, transparency: f32, cframe: Affine3A) {
		self.card(model, Kind::MeshPart, texture, transparency, cframe, false);
		if holder == Holder::Alone {
			return;
		}
		let card = *model.dom.get_by_ref(model.model).unwrap().children().last().unwrap();
		let rig = if holder == Holder::R6Head { 0 } else { 1 };
		let character = model.child(model.model, InstanceBuilder::new("Model").with_name("Avatar"));
		model.child(character, InstanceBuilder::new("Humanoid").with_property("RigType", Enum::from_u32(rig)));
		let parent = if holder == Holder::Handle { model.child(character, InstanceBuilder::new("Accessory").with_name("Hat")) } else { character };
		model.dom.transfer_within(card, parent);
		model.dom.get_by_ref_mut(card).unwrap().name = if holder == Holder::Handle { "Handle" } else { "Head" }.into();
	}

	/// Green backdrop behind the card, covering the frame under the same lighting.
	pub(super) fn wall(model: &mut ModelBuilder) {
		model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, 3.0)), size: Vec3::new(20.0, 20.0, 1.0), color: [40, 150, 40], material: 272, cast_shadow: false, ..Default::default() });
	}

	pub(super) fn render(&self, scene: &Scene, request: &ViewRequest) -> Vec<f32> {
		let (images, stats) = self.renderer.render(scene, std::slice::from_ref(request)).unwrap();
		assert!(stats.missing.iter().all(|reason| reason.contains("rbxasset://")), "missing {:?}", stats.missing);
		images[0].rgba.chunks(4).flat_map(|pixel| pixel[..3].iter().map(|&channel| channel as f32).collect::<Vec<_>>()).collect()
	}
}

/// Up to Transparency 0.01 a MeshPart's or SpecialMesh's texture draws its stored colour under any alpha,
/// alpha 0 included, and the part's Color nowhere; past it the part's opacity is (1 - Transparency) x alpha
/// (fixtures/texture-alpha.luau in a Roblox 0.747 client: a tan image at alpha 0 on a red part reads the
/// opaque image's 147 / 104 / 56 at Transparency 0 and 0.01 and the green wall behind it at 0.02 and 0.5;
/// at alpha 128 and 0.5 as alpha 255 at 0.75). r-object revealed a MeshPart's Color under alpha (red at alpha 0)
/// and drew a SpecialMesh's texture alpha at any Transparency (the wall at alpha 0). The MeshPart half is so in the new
/// recordings (views mp-*: the image's 147 / 103.8 / 56 at 0 and 0.01 under alpha 0 and 128, the wall's 10 / 103 / 10 at 0.02
/// and 0.5, alpha 128 at 0.5 as alpha 255 at 0.75, 38 / 103 / 19). So is the SpecialMesh half (`MESH_ALPHA_WALL`): the image's
/// stored colours at 0 and 0.01, the wall through its alpha from 0.02 on. Recording:
/// automation/3d-surface/doc-mesh-alpha-wall/2026-12-25-024424-7679cd and 2026-12-25-040118-7f46b9.
/// Needs Roblox's default sky from an install.
#[test]
fn a_parts_own_texture_alpha_is_coverage_only_past_opaque_transparency() {
	let kit = Kit::new("colour");
	let draw = |kind: Kind, texture: Option<&str>, transparency: f32| middle(&kit, texture.map(|texture| (kind, Some(texture), transparency)));
	let same = |label: &str, got: [f32; 3], want: [f32; 3]| assert!(got.iter().zip(want).all(|(got, want)| (got - want).abs() <= 2.0), "{label}: {got:?}, expected {want:?}");
	let wall = draw(Kind::MeshPart, None, 0.0);
	let (zero, half, opaque) = (kit.map(0, 0), kit.map(128, 128), kit.map(255, 255));
	for kind in [Kind::MeshPart, Kind::SpecialMesh] {
		let name = if kind == Kind::MeshPart { "MeshPart" } else { "SpecialMesh" };
		let solid = draw(kind, Some(&opaque), 0.0);
		assert!((solid[0] - wall[0]).abs() > 30.0, "{name}: the opaque texture drawn {solid:?} over the wall {wall:?}");
		for transparency in [0.0, 0.01] {
			same(&format!("{name}, alpha 0 at Transparency {transparency}"), draw(kind, Some(&zero), transparency), solid);
			same(&format!("{name}, alpha 128 at Transparency {transparency}"), draw(kind, Some(&half), transparency), solid);
		}
		for transparency in [0.02, 0.5] {
			same(&format!("{name}, alpha 0 at Transparency {transparency}"), draw(kind, Some(&zero), transparency), wall);
		}
		same(&format!("{name}, alpha 128 at Transparency 0.5"), draw(kind, Some(&half), 0.5), draw(kind, Some(&opaque), 0.75));
	}
	MESH_ALPHA_WALL.shows_in_threes(&[
		([897, 493], [0.0, 0.0, 0.0]), // transparency 0, v 0.03
		([897, 557], [180.89, 180.89, 181.0]), // transparency 0, v 0.25
		([897, 574], [181.0, 181.0, 181.0]), // transparency 0, v 0.31
		([897, 629], [181.0, 180.89, 181.0]), // transparency 0, v 0.5
		([1259, 493], [0.0, 0.0, 0.0]), // transparency 0.01, v 0.03
		([1259, 557], [180.89, 180.89, 181.0]), // transparency 0.01, v 0.25
		([1259, 574], [181.0, 180.89, 181.0]), // transparency 0.01, v 0.31
		([1259, 629], [181.0, 181.0, 181.0]), // transparency 0.01, v 0.5
		([897, 855], [10.33, 103.0, 10.33]), // transparency 0.02, v 0.03
		([897, 919], [66.67, 133.33, 66.67]), // transparency 0.02, v 0.25
		([897, 936], [97.22, 146.0, 97.22]), // transparency 0.02, v 0.31
		([897, 991], [176.89, 178.89, 176.89]), // transparency 0.02, v 0.5
		([1259, 855], [10.33, 103.0, 10.33]), // transparency 0.3, v 0.03
		([1259, 919], [47.56, 124.78, 47.56]), // transparency 0.3, v 0.25
		([1259, 936], [69.0, 134.44, 69.0]), // transparency 0.3, v 0.31
		([1259, 991], [135.44, 161.0, 135.44]), // transparency 0.3, v 0.5
		([1621, 855], [10.33, 103.0, 10.33]), // transparency 0.5, v 0.03
		([1621, 919], [35.0, 119.0, 35.0]), // transparency 0.5, v 0.25
		([1621, 936], [49.11, 125.44, 49.11]), // transparency 0.5, v 0.31
		([1621, 991], [98.11, 146.0, 98.11]), // transparency 0.5, v 0.5
		([1983, 855], [10.33, 103.0, 10.33]), // transparency 0.75, v 0.03
		([1983, 919], [21.11, 110.67, 21.11]), // transparency 0.75, v 0.25
		([1983, 936], [27.33, 114.56, 27.33]), // transparency 0.75, v 0.31
		([1983, 991], [48.44, 125.11, 48.44]), // transparency 0.75, v 0.5
		([1440, 629], [10.0, 101.33, 10.0]), // bare wall, upper row
		([1440, 991], [10.22, 103.0, 10.22]), // bare wall, lower row
	]);
}

/// The middle pixel of a view of `card` (`Kit::card`'s kind, texture and Transparency, or none) before a green
/// wall 3 studs behind it, under flat light.
fn middle(kit: &Kit, card: Option<(Kind, Option<&str>, f32)>) -> [f32; 3] {
	let mut model = ModelBuilder::new("Model");
	if let Some((kind, texture, transparency)) = card {
		kit.card(&mut model, kind, texture, transparency, Affine3A::IDENTITY, false);
	}
	Kit::wall(&mut model);
	middle_of(kit, model)
}

/// The middle pixel of a view of `model` under flat light.
fn middle_of(kit: &Kit, model: ModelBuilder) -> [f32; 3] {
	let size = 32u32;
	let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 20.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let environment = &mut scene.environment;
	(environment.brightness, environment.ambient, environment.outdoor_ambient) = (0.0, Vec3::splat(0.7), Vec3::ZERO);
	(environment.environment_diffuse_scale, environment.environment_specular_scale, environment.global_shadows) = (0.0, 0.0, false);
	let pixels = kit.render(&scene, &request);
	let index = ((size / 2 * size + size / 2) * 3) as usize;
	[pixels[index], pixels[index + 1], pixels[index + 2]]
}

/// A part is opaque up to Transparency 0.01 and transparent from just past it: a MeshPart's vertex alpha 0 and
/// a texture's alpha 0 show the part at 0.01 and the wall behind it at 0.0101 and 0.011 (a Roblox 0.747 client:
/// a flat Neon card whose vertex alpha fades out from its middle is a solid disc at 0.01 and a soft glow from
/// 0.0101 up, Plastic and one-sided alike, and a texture at alpha 64 the same). r-object drew both opaque up to
/// 0.0125, so such a glow card at 0.011 was a solid disc. The new recordings show it for a MeshPart's texture, for
/// the vertex alpha of a MeshPart that shows an EditableMesh (views mp-zero-*, clear-*) and for a SpecialMesh's texture
/// (`MESH_ALPHA_WALL`). Recording: automation/3d-surface/doc-mesh-alpha-wall/2026-12-25-024424-7679cd and 2026-12-25-040118-7f46b9.
/// Needs Roblox's default sky from an install.
#[test]
fn a_part_is_transparent_just_past_transparency_0_01() {
	let kit = Kit::new("cut");
	let same = |label: &str, got: [f32; 3], want: [f32; 3]| assert!(got.iter().zip(want).all(|(got, want)| (got - want).abs() <= 2.0), "{label}: {got:?}, expected {want:?}");
	let wall = middle(&kit, None);
	let zero = kit.map(0, 0);
	let cases: [(&str, Kind, Option<&str>); 3] = [("vertex alpha 0", Kind::Clear, None), ("a MeshPart's texture at alpha 0", Kind::MeshPart, Some(&zero)), ("a SpecialMesh's texture at alpha 0", Kind::SpecialMesh, Some(&zero))];
	for (name, kind, texture) in cases {
		let solid = middle(&kit, Some((kind, texture, 0.0)));
		assert!((solid[0] - wall[0]).abs() > 30.0, "{name}: the card drawn {solid:?} over the wall {wall:?}");
		same(&format!("{name} at Transparency 0.01"), middle(&kit, Some((kind, texture, 0.01))), solid);
		for transparency in [0.0101, 0.011, 0.012] {
			same(&format!("{name} at Transparency {transparency}"), middle(&kit, Some((kind, texture, transparency))), wall);
		}
	}
	MESH_ALPHA_WALL.shows_in_threes(&[
		([1259, 493], [0.0, 0.0, 0.0]), // transparency 0.01, v 0.03
		([1259, 557], [180.89, 180.89, 181.0]), // transparency 0.01, v 0.25
		([1259, 574], [181.0, 180.89, 181.0]), // transparency 0.01, v 0.31
		([1259, 629], [181.0, 181.0, 181.0]), // transparency 0.01, v 0.5
		([1621, 493], [10.33, 103.0, 10.33]), // transparency 0.0101, v 0.03
		([1621, 557], [67.11, 133.67, 67.11]), // transparency 0.0101, v 0.25
		([1621, 574], [98.33, 146.22, 98.33]), // transparency 0.0101, v 0.31
		([1621, 629], [178.0, 179.11, 178.0]), // transparency 0.0101, v 0.5
		([1983, 493], [10.33, 103.0, 10.33]), // transparency 0.011, v 0.03
		([1983, 557], [67.0, 133.44, 67.0]), // transparency 0.011, v 0.25
		([1983, 574], [98.33, 146.33, 98.22]), // transparency 0.011, v 0.31
		([1983, 629], [177.89, 179.11, 177.78]), // transparency 0.011, v 0.5
	]);
}

/// The sun's floor under a card 6 studs up (from between the card and its shadow), or a shadowed PointLight's
/// 4 studs over the card; the levels of a view of that floor.
fn shadow_scene(kit: &Kit, card: Option<(Kind, Option<&str>, f32, bool)>, lamp: bool) -> (Scene, ViewRequest) {
	held_shadow_scene(kit, card, Holder::Alone, lamp)
}

/// `shadow_scene` with the card's MeshPart held as `holder` says.
fn held_shadow_scene(kit: &Kit, card: Option<(Kind, Option<&str>, f32, bool)>, holder: Holder, lamp: bool) -> (Scene, ViewRequest) {
	let height = 6.0;
	let mut model = ModelBuilder::new("Cards");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(200.0, 1.0, 200.0), color: [255; 3], material: 272, ..Default::default() });
	if let Some((kind, texture, transparency, editable)) = card {
		let cframe = Affine3A::from_translation(Vec3::new(0.0, height, 0.0)) * Affine3A::from_rotation_x(-std::f32::consts::FRAC_PI_2);
		if holder == Holder::Alone {
			kit.card(&mut model, kind, texture, transparency, cframe, editable);
		} else {
			kit.held_card(&mut model, holder, texture, transparency, cframe);
		}
	}
	if lamp {
		let carrier = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, height + 4.0, 0.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
		model.child(carrier, InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 30.0f32).with_property("Brightness", 3.0f32));
	}
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let environment = &mut scene.environment;
	(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
	(environment.clock_time, environment.geographic_latitude) = (12.0, 30.0);
	if lamp {
		environment.brightness = 0.0;
	}
	(scene, super::shadow_cutout_tests::view(Vec3::ZERO, if lamp { 0.0 } else { height }))
}

/// Of the floor an opaque card shades, the shares a case leaves dark (over 0.8 of that card's shadow) and lit
/// (under 0.2).
pub(super) fn split(none: &[f32], opaque: &[f32], case: &[f32]) -> (f32, f32) {
	let level = |pixels: &[f32], index: usize| (pixels[index * 3] + pixels[index * 3 + 1] + pixels[index * 3 + 2]) / 3.0;
	let footprint: Vec<usize> = (0..none.len() / 3).filter(|&index| level(none, index) - level(opaque, index) > 30.0).collect();
	assert!(footprint.len() > 400, "the opaque card's shadow covers {} pixels", footprint.len());
	let share = |index: usize| (level(none, index) - level(case, index)) / (level(none, index) - level(opaque, index));
	let dark = footprint.iter().filter(|&&index| share(index) > 0.8).count() as f32 / footprint.len() as f32;
	let lit = footprint.iter().filter(|&&index| share(index) < 0.2).count() as f32 / footprint.len() as f32;
	(dark, lit)
}

/// Up to Transparency 0.01 a MeshPart's or SpecialMesh's textured card casts its whole shadow whatever its
/// texture's alpha; past it the texture's alpha times 1 - Transparency cuts it at 0.252, as a
/// SurfaceAppearance's in AlphaMode Transparency does (fixtures/texture-alpha.luau in a Roblox 0.747 client,
/// from the sun and a shadowed PointLight: alpha 0 casts the full shadow at Transparency 0, none at 0.3; a card
/// opaque on one half at 0.3 shades the floor under that half). A
/// MeshPart showing an EditableMesh casts none. r-object cast no sun shadow from a SpecialMesh whose texture has
/// alpha, and a MeshPart's full shadow at any texture alpha. The new recordings show the MeshPart's and the
/// EditableMesh's part of it from the sun and the PointLight (views sun-*, lamp-*: alpha 0 at 0 all of the card's shadow
/// dark, at 0.3 all of it lit, the half-opaque map 0.40-0.49 dark and 0.49-0.51 lit, the EditableMesh card none). A SpecialMesh's
/// is so too (`MESH_ALPHA_SUN`, `MESH_ALPHA_LAMP`): whole at 0 and 0.01, cut along the image's alpha at 0.02 and 0.3. Recordings:
/// automation/3d-surface/doc-mesh-alpha-sun/2026-12-25-024506-9249e1 and 2026-12-25-040105-3a26b7,
/// automation/3d-surface/doc-mesh-alpha-lamp/2026-12-25-024641-192de8 and 2026-12-25-040049-ad91b6.
/// Needs Roblox's default sky from an install.
#[test]
fn a_parts_own_texture_cuts_its_shadow_past_opaque_transparency_and_editable_meshes_cast_none() {
	let kit = Kit::new("shadow");
	let (zero, halves) = (kit.map(0, 0), kit.map(255, 0));
	for lamp in [false, true] {
		let by = if lamp { "a PointLight" } else { "the sun" };
		let draw = |card: Option<(Kind, Option<&str>, f32, bool)>| {
			let (scene, request) = shadow_scene(&kit, card, lamp);
			kit.render(&scene, &request)
		};
		let none = draw(None);
		let opaque = draw(Some((Kind::MeshPart, None, 0.0, false)));
		for kind in [Kind::MeshPart, Kind::SpecialMesh] {
			let name = if kind == Kind::MeshPart { "MeshPart" } else { "SpecialMesh" };
			let (dark, _) = split(&none, &opaque, &draw(Some((kind, Some(&zero), 0.0, false))));
			assert!(dark > 0.95, "{by}, {name} at alpha 0, Transparency 0: {dark} of the card's shadow dark; all of it expected");
			let (_, lit) = split(&none, &opaque, &draw(Some((kind, Some(&zero), 0.3, false))));
			assert!(lit > 0.95, "{by}, {name} at alpha 0, Transparency 0.3: {lit} of the card's shadow lit; all of it expected");
			let (dark, lit) = split(&none, &opaque, &draw(Some((kind, Some(&halves), 0.3, false))));
			assert!((0.35..0.65).contains(&dark) && (0.35..0.65).contains(&lit), "{by}, {name} at alpha 255 | 0, Transparency 0.3: {dark} dark, {lit} lit; half of it each expected");
		}
		let (_, lit) = split(&none, &opaque, &draw(Some((Kind::MeshPart, None, 0.0, true))));
		assert!(lit > 0.95, "{by}, an EditableMesh's MeshPart: {lit} of the card's shadow lit; all of it expected");
	}
	MESH_ALPHA_SUN.shows_in_threes(&[
		([606, 770], [48.11, 47.67, 49.11]), // transparency 0, v 0.03
		([595, 778], [29.44, 29.0, 30.0]), // transparency 0, v 0.12
		([584, 785], [29.56, 29.0, 30.0]), // transparency 0, v 0.2
		([570, 796], [29.44, 29.0, 30.0]), // transparency 0, v 0.31
		([543, 815], [29.56, 29.0, 30.0]), // transparency 0, v 0.5
		([1023, 770], [48.33, 47.78, 49.11]), // transparency 0.01, v 0.03
		([1017, 778], [29.44, 29.0, 30.0]), // transparency 0.01, v 0.12
		([1012, 785], [29.44, 29.0, 30.0]), // transparency 0.01, v 0.2
		([1005, 796], [29.44, 29.0, 30.0]), // transparency 0.01, v 0.31
		([991, 815], [29.44, 29.0, 30.0]), // transparency 0.01, v 0.5
		([1440, 770], [177.0, 176.0, 179.0]), // transparency 0.02, v 0.03
		([1440, 778], [172.67, 171.78, 174.56]), // transparency 0.02, v 0.12
		([1440, 785], [123.78, 122.78, 125.44]), // transparency 0.02, v 0.2
		([1440, 796], [29.44, 29.0, 30.0]), // transparency 0.02, v 0.31
		([1440, 815], [29.44, 29.0, 30.0]), // transparency 0.02, v 0.5
		([1857, 770], [177.0, 176.11, 179.0]), // transparency 0.3, v 0.03
		([1863, 778], [177.0, 176.11, 179.0]), // transparency 0.3, v 0.12
		([1868, 785], [165.67, 164.67, 167.67]), // transparency 0.3, v 0.2
		([1875, 796], [29.67, 29.33, 30.33]), // transparency 0.3, v 0.31
		([1889, 815], [29.44, 29.0, 30.0]), // transparency 0.3, v 0.5
		([2274, 770], [47.89, 47.33, 49.0]), // plain block, v 0.03
		([2285, 778], [29.44, 29.0, 30.0]), // plain block, v 0.12
		([2296, 785], [29.44, 29.0, 30.0]), // plain block, v 0.2
		([2310, 796], [29.44, 29.0, 30.0]), // plain block, v 0.31
		([2337, 815], [29.56, 29.0, 30.0]), // plain block, v 0.5
		([560, 1010], [177.0, 176.67, 179.0]), // lit floor, left
		([2320, 1010], [177.0, 176.67, 179.0]), // lit floor, right
	]);
	MESH_ALPHA_LAMP.shows_in_threes(&[
		([653, 736], [38.67, 38.22, 39.67]), // transparency 0, v 0.03
		([635, 749], [60.44, 60.0, 61.67]), // transparency 0, v 0.12
		([619, 761], [81.0, 80.33, 82.67]), // transparency 0, v 0.2
		([595, 778], [101.56, 100.56, 103.11]), // transparency 0, v 0.31
		([550, 810], [114.89, 114.11, 116.78]), // transparency 0, v 0.5
		([1047, 736], [47.22, 46.44, 48.33]), // transparency 0.01, v 0.03
		([1038, 749], [84.33, 83.33, 86.0]), // transparency 0.01, v 0.12
		([1029, 761], [114.44, 113.56, 116.33]), // transparency 0.01, v 0.2
		([1017, 778], [142.0, 141.0, 143.78]), // transparency 0.01, v 0.31
		([995, 810], [158.56, 157.78, 160.44]), // transparency 0.01, v 0.5
		([1440, 736], [225.56, 225.0, 226.67]), // transparency 0.02, v 0.03
		([1440, 749], [232.11, 231.67, 233.0]), // transparency 0.02, v 0.12
		([1440, 761], [228.0, 227.33, 228.89]), // transparency 0.02, v 0.2
		([1440, 778], [142.0, 141.0, 143.78]), // transparency 0.02, v 0.31
		([1440, 810], [158.67, 157.67, 160.44]), // transparency 0.02, v 0.5
		([1833, 736], [225.67, 225.0, 226.67]), // transparency 0.3, v 0.03
		([1842, 749], [232.11, 231.67, 233.0]), // transparency 0.3, v 0.12
		([1851, 761], [236.0, 235.44, 236.67]), // transparency 0.3, v 0.2
		([1863, 778], [142.0, 141.0, 143.78]), // transparency 0.3, v 0.31
		([1885, 810], [158.67, 157.78, 160.44]), // transparency 0.3, v 0.5
		([2227, 736], [38.0, 37.56, 38.89]), // plain block, v 0.03
		([2245, 749], [59.22, 58.67, 60.44]), // plain block, v 0.12
		([2261, 761], [79.89, 79.0, 81.22]), // plain block, v 0.2
		([2285, 778], [100.11, 99.44, 101.67]), // plain block, v 0.31
		([2330, 810], [113.56, 112.78, 115.44]), // plain block, v 0.5
		([560, 1010], [68.44, 67.89, 69.67]), // lit floor, left
		([2320, 1010], [68.56, 67.89, 69.67]), // lit floor, right
	]);
}

/// A MeshPart's vertex alpha cuts its shadow as its texture's does: whole up to Transparency 0.01, cut past it
/// (fixtures/texture-alpha.luau in a Roblox 0.747 client). r-object cast the full shadow at any vertex alpha.
/// Not measured: a file mesh's vertex alpha has no allowed stand-in (an EditableMesh's casts no shadow at all).
#[test]
fn a_meshparts_vertex_alpha_cuts_its_shadow_past_opaque_transparency() {
	let kit = Kit::new("shadow-vertex-alpha");
	for lamp in [false, true] {
		let by = if lamp { "a PointLight" } else { "the sun" };
		let draw = |card: Option<(Kind, Option<&str>, f32, bool)>| {
			let (scene, request) = shadow_scene(&kit, card, lamp);
			kit.render(&scene, &request)
		};
		let none = draw(None);
		let opaque = draw(Some((Kind::MeshPart, None, 0.0, false)));
		let (dark, _) = split(&none, &opaque, &draw(Some((Kind::Clear, None, 0.0, false))));
		assert!(dark > 0.95, "{by}, vertex alpha 0 at Transparency 0: {dark} of the card's shadow dark; all of it expected");
		let (_, lit) = split(&none, &opaque, &draw(Some((Kind::Clear, None, 0.3, false))));
		assert!(lit > 0.95, "{by}, vertex alpha 0 at Transparency 0.3: {lit} of the card's shadow lit; all of it expected");
	}
}

/// A part of a Humanoid's model takes its own texture's alpha as coverage at any Transparency over 0, where one alone keeps
/// the stored colour up to 0.01; at Transparency 0 an R15 Head, an R6 Head and an Accessory's Handle show the stored colour,
/// as a MeshPart alone does (views r15-*, r6-*, handle-*, mp-*: a red quad under a tan image at alpha 0, 128 or 255 reads the
/// image's 147 / 103.8 / 56 at 0 on all of them, the green wall's 10 / 103 / 10 at 0.00001 under alpha 0 on the character's
/// parts, and the image at 0.00001 on the MeshPart alone; the red quad untextured 158.9 / 10 / 10).
#[test]
fn a_characters_parts_take_their_texture_alpha_past_0_and_show_the_stored_colour_at_0() {
	let kit = Kit::new("characters");
	// the middle pixel of a card held as `holder` (None: the wall alone)
	let draw = |card: Option<(Holder, Option<&str>, f32)>| -> [f32; 3] {
		let mut model = ModelBuilder::new("Model");
		if let Some((holder, texture, transparency)) = card {
			kit.held_card(&mut model, holder, texture, transparency, Affine3A::IDENTITY);
		}
		Kit::wall(&mut model);
		middle_of(&kit, model)
	};
	let mut wrong = Vec::new();
	let mut same = |label: &str, got: [f32; 3], want: [f32; 3]| {
		if got.iter().zip(want).any(|(got, want)| (got - want).abs() > 2.0) {
			wrong.push(format!("{label}: {got:?}, expected {want:?}"));
		}
	};
	let (zero, half, opaque) = (kit.map(0, 0), kit.map(128, 128), kit.map(255, 255));
	let wall = draw(None);
	let tan = draw(Some((Holder::Alone, Some(&opaque), 0.0)));
	let red = draw(Some((Holder::R15Head, None, 0.0)));
	assert!((tan[0] - wall[0]).abs() > 30.0 && (red[1] - tan[1]).abs() > 30.0, "the cards: tan {tan:?}, red {red:?}, wall {wall:?}");
	// at 0 every holder shows the stored colour
	for (holder, texture) in [(Holder::R15Head, &zero), (Holder::R15Head, &half), (Holder::R15Head, &opaque), (Holder::Alone, &zero), (Holder::R6Head, &zero), (Holder::Handle, &zero)] {
		same(&format!("{holder:?} under {texture}, Transparency 0"), draw(Some((holder, Some(texture.as_str()), 0.0))), tan);
	}
	// past 0 a character's parts take the alpha, a part alone not before scene::OPAQUE_TRANSPARENCY
	for holder in [Holder::R15Head, Holder::R6Head, Holder::Handle] {
		same(&format!("{holder:?} at alpha 0, Transparency 0.00001"), draw(Some((holder, Some(&zero), 0.00001))), wall);
		same(&format!("{holder:?} at alpha 255, Transparency 0.00001"), draw(Some((holder, Some(&opaque), 0.00001))), tan);
	}
	same("a MeshPart alone at alpha 0, Transparency 0.00001", draw(Some((Holder::Alone, Some(&zero), 0.00001))), tan);
	assert!(wrong.is_empty(), "{wrong:?}");
}

/// The Head of an R6 character shows its SpecialMesh's texture over its Color by the texture's alpha at Transparency 0, where the same
/// SpecialMesh on a part alone shows the stored colour (the scene board's tricks/head-mesh-texture-gradient and
/// -gradient-no-humanoid, two Studio Edit takes).
#[test]
fn an_r6_heads_special_mesh_shows_its_texture_over_the_heads_colour() {
	let kit = Kit::new("r6-special-head");
	let draw = |in_character: bool, texture: Option<&str>| -> [f32; 3] {
		let mut model = ModelBuilder::new("Model");
		kit.card(&mut model, Kind::SpecialMesh, texture, 0.0, Affine3A::IDENTITY, false);
		if in_character {
			let card = *model.dom.get_by_ref(model.model).unwrap().children().last().unwrap();
			let character = model.child(model.model, InstanceBuilder::new("Model").with_name("Avatar"));
			model.child(character, InstanceBuilder::new("Humanoid").with_property("RigType", Enum::from_u32(0)));
			model.dom.transfer_within(card, character);
			model.dom.get_by_ref_mut(card).unwrap().name = "Head".into();
		}
		middle_of(&kit, model)
	};
	let apart = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
	let (zero, half, opaque) = (kit.map(0, 0), kit.map(128, 128), kit.map(255, 255));
	let (red, tan) = (draw(true, None), draw(false, Some(&opaque)));
	assert!(apart(red, tan) > 30.0, "red {red:?}, tan {tan:?}");
	assert!(apart(draw(true, Some(&zero)), red) <= 2.0 && apart(draw(true, Some(&opaque)), tan) <= 2.0, "clear it shows the Color, opaque the texture");
	let mixed = draw(true, Some(&half));
	assert!(mixed[1] > red[1] + 10.0 && mixed[1] < tan[1] - 10.0, "half clear a mix: {mixed:?} between {red:?} and {tan:?}");
	assert!(apart(draw(false, Some(&zero)), tan) <= 2.0, "alone the stored colour");
}

/// A part of a Humanoid's model at Transparency 0.00001 is cut out of its shadow where its texture is clear, and an R15
/// Head at 0 as well, where an Accessory's Handle at 0 and a part alone at 0.00001 cast the whole shadow (views sun-r15-*,
/// sun-handle-*, sun-mp-zero-t0.00001: under an image at alpha 0, of the opaque card's shadow the R15 Head leaves all of it
/// lit at 0 and at 0.00001, the Handle all of it dark at 0 and lit at 0.00001, the MeshPart alone all of it dark at
/// 0.00001).
#[test]
fn a_characters_parts_cut_their_shadow_by_their_texture_past_0() {
	let kit = Kit::new("character-shadows");
	let zero = kit.map(0, 0);
	let draw = |card: Option<(Kind, Option<&str>, f32, bool)>, holder: Holder| {
		let (scene, request) = held_shadow_scene(&kit, card, holder, false);
		kit.render(&scene, &request)
	};
	let none = draw(None, Holder::Alone);
	let opaque = draw(Some((Kind::MeshPart, None, 0.0, false)), Holder::Alone);
	let mut wrong = Vec::new();
	// (holder, Transparency, whether the client casts the whole shadow there)
	for (holder, transparency, whole) in [(Holder::R15Head, 0.0f32, false), (Holder::R15Head, 0.00001, false), (Holder::Handle, 0.0, true), (Holder::Handle, 0.00001, false), (Holder::Alone, 0.00001, true)] {
		let (dark, lit) = split(&none, &opaque, &draw(Some((Kind::MeshPart, Some(&zero), transparency, false)), holder));
		if (whole && dark <= 0.95) || (!whole && lit <= 0.95) {
			wrong.push(format!("{holder:?} at alpha 0, Transparency {transparency}: {dark} of the card's shadow dark, {lit} lit; the client all of it {}", if whole { "dark" } else { "lit" }));
		}
	}
	assert!(wrong.is_empty(), "{wrong:?}");
}

/// In a ViewportFrame's world a part's own texture's alpha is its coverage at any Transparency over 0, a part alone
/// too, where in the world it keeps the stored colour up to 0.01 (fixtures/character-transparency.luau "viewport" in
/// a Roblox 0.747 client: a MeshPart's and a SpecialMesh's image of alpha 0 show the stored colour at 0 and the
/// frame's background at 0.005 and 0.01). r-object kept the world's rule there. The MeshPart half is so in the new
/// recordings (views viewport-mp-*: the image's 204 / 152.9 / 102 at 0, the frame's 0 / 150 / 0 at 0.005 and 0.01). So is the
/// SpecialMesh half (`MESH_ALPHA_VIEWPORT`): the image's stored black at 0, the frame's green from 0.00001 on. Recording:
/// automation/3d-surface/doc-mesh-alpha-viewport/2026-12-25-024928-849c4b and 2026-12-25-040017-3d79ba.
/// Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 1 of 8 differ: [390, 600]: [6.0, 6.0, 6.0], Studio [2.0, 2.0, 2.0] (the image's stored black at Transparency 0: VIEWPORT_FLOOR; a_viewport_frames_texture_alpha_but_for_its_black holds the other seven)"]
fn a_viewport_frames_parts_take_their_texture_alpha_past_0() {
	a_kits_texture_alpha_in_a_viewport_frame();
	super::plain_frames::draw();
	MESH_ALPHA_VIEWPORT.shows_in_threes(&[
		([390, 600], [2.0, 2.0, 2.0]), // transparency 0, v 0.03
		([390, 810], [254.0, 254.0, 254.11]), // transparency 0, v 0.5
		([1080, 600], [0.0, 150.0, 0.0]), // transparency 1e-05, v 0.03
		([1080, 810], [252.33, 253.11, 252.33]), // transparency 1e-05, v 0.5
		([1770, 600], [0.0, 150.0, 0.0]), // transparency 0.005, v 0.03
		([1770, 810], [251.0, 252.44, 251.44]), // transparency 0.005, v 0.5
		([2460, 600], [0.0, 150.0, 0.0]), // transparency 0.01, v 0.03
		([2460, 810], [250.33, 252.11, 250.33]), // transparency 0.01, v 0.5
	]);
}

/// The rule above but for its one open point: the image's stored black at Transparency 0 is 6 here and 2 in Roblox, as a surface in a
/// ViewportFrame shows at least VIEWPORT_FLOOR, measured on untextured parts in an older client. It may get no worse, and once it matches this fails: then this
/// test and the other's `ignore` go. Needs Roblox's default sky from an install.
#[test]
fn a_viewport_frames_texture_alpha_but_for_its_black() {
	a_kits_texture_alpha_in_a_viewport_frame();
	super::plain_frames::draw();
	MESH_ALPHA_VIEWPORT.shows_but_one(
		&[
			([390, 810], [254.0, 254.0, 254.1875]), // transparency 0, v 0.5
			([1080, 600], [0.0, 150.0, 0.0]), // transparency 1e-05, v 0.03
			([1080, 810], [251.9375, 252.875, 251.9375]), // transparency 1e-05, v 0.5
			([1770, 600], [0.0, 150.0, 0.0]), // transparency 0.005, v 0.03
			([1770, 810], [250.5625, 252.4375, 250.875]), // transparency 0.005, v 0.5
			([2460, 600], [0.0, 150.0, 0.0]), // transparency 0.01, v 0.03
			([2460, 810], [249.9375, 252.125, 249.9375]), // transparency 0.01, v 0.5
		],
		([390, 600], [2.0, 2.0, 2.0]),
		4.5,
	);
}

fn a_kits_texture_alpha_in_a_viewport_frame() {
	let kit = Kit::new("viewport");
	let size = 32u32;
	let background = [0.0, 150.0 / 255.0, 0.0];
	let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 20.0 }, background: Background::Frame { color: background, alpha: 1.0 }, bloom: false, ..Default::default() };
	let draw = |kind: Kind, texture: &str, transparency: f32| -> [f32; 3] {
		let mut model = ModelBuilder::new("Model");
		kit.card(&mut model, kind, Some(texture), transparency, Affine3A::IDENTITY, false);
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.in_viewport_frame(crate::scene::environment::ViewportLighting { ambient: Vec3::ONE, light_color: Vec3::ZERO, light_direction: Vec3::NEG_Z, sky: None });
		let pixels = kit.render(&scene, &request);
		let index = ((size / 2 * size + size / 2) * 3) as usize;
		[pixels[index], pixels[index + 1], pixels[index + 2]]
	};
	let same = |label: &str, got: [f32; 3], want: [f32; 3]| assert!(got.iter().zip(want).all(|(got, want)| (got - want).abs() <= 2.0), "{label}: {got:?}, expected {want:?}");
	let frame = [0.0, 150.0, 0.0];
	let (zero, opaque) = (kit.map(0, 0), kit.map(255, 255));
	for kind in [Kind::MeshPart, Kind::SpecialMesh] {
		let name = if kind == Kind::MeshPart { "MeshPart" } else { "SpecialMesh" };
		let solid = draw(kind, &opaque, 0.0);
		assert!((solid[0] - frame[0]).abs() > 30.0, "{name}: the opaque texture drawn {solid:?} over the frame");
		same(&format!("{name}, alpha 0 at Transparency 0"), draw(kind, &zero, 0.0), solid);
		for transparency in [0.005, 0.01] {
			same(&format!("{name}, alpha 0 at Transparency {transparency}"), draw(kind, &zero, transparency), frame);
		}
	}
}

/// Under a SurfaceAppearance in AlphaMode Transparency a MeshPart's vertex alpha cuts its shadow at Transparency 0
/// too, though its colour takes it only past scene::OPAQUE_TRANSPARENCY; in Overlay it casts whole there
/// (fixtures/character-transparency.luau "vs" in a Roblox 0.747 client: the quad's cells at vertex alpha 64 and 0
/// under an opaque map cast nothing at 0 and 0.005 in Transparency, all four in Overlay). Not measured: a file mesh's
/// vertex alpha has no allowed stand-in (an EditableMesh's MeshPart casts no shadow at all).
#[test]
fn a_surface_appearances_transparency_cuts_its_shadow_by_the_vertex_alpha_at_0() {
	let kit = Kit::new("sa-vertex-alpha");
	let opaque_map = kit.map(255, 255);
	let draw = |card: Option<(Kind, Option<u32>)>| {
		let (mut scene, request) = shadow_scene(&kit, card.map(|(kind, _)| (kind, None, 0.0, false)), false);
		if let Some((_, Some(mode))) = card {
			let card = scene.parts.iter().position(|part| part.path.ends_with("Card")).unwrap();
			let part = Arc::make_mut(&mut scene.parts[card]);
			part.surface_appearance = Some(crate::scene::SurfaceAppearance {
				pixelated: false,
				color_map: Some(opaque_map.clone()),
				normal_map: None,
				metalness_map: None,
				roughness_map: None,
				texture_pack: None,
				alpha_mode: mode,
				color: Vec3::ONE,
				emissive_mask: None,
				emissive_strength: 1.0,
				emissive_tint: Vec3::ONE,
			});
		}
		kit.render(&scene, &request)
	};
	let none = draw(None);
	let opaque = draw(Some((Kind::MeshPart, None)));
	let (_, lit) = split(&none, &opaque, &draw(Some((Kind::Clear, Some(1)))));
	assert!(lit > 0.95, "vertex alpha 0 under an opaque map in AlphaMode Transparency, Transparency 0: {lit} of the card's shadow lit; all of it expected");
	let (dark, _) = split(&none, &opaque, &draw(Some((Kind::Clear, Some(0)))));
	assert!(dark > 0.95, "vertex alpha 0 under an opaque map in AlphaMode Overlay, Transparency 0: {dark} of the card's shadow dark; all of it expected");
}
