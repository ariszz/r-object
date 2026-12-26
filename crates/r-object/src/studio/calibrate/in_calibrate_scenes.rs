//! What the crate `calibrate-scenes` has of `studio::calibrate`, which itself is in `calibrate`

use super::*;
use anyhow::Result;
use crate::render::camera::Camera;
use crate::render::in_scene::ViewRequest;
use glam::Vec3;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Probe {
	pub label: String,
	pub position: [f32; 3],
	/// Free-form inputs for the fit (albedo, n·l, material, ...).
	pub inputs: serde_json::Value,
}

pub struct Run {
	pub label: String,
	pub environment: Environment,
	pub camera: CameraSpec,
}

pub struct Experiment {
	pub name: String,
	pub model: ModelBuilder,
	pub probes: Vec<Probe>,
	pub runs: Vec<Run>,
}

/// The view r-object draws against a capture from `camera`: at the capture's size, over the sky, and with GUIs at
/// the capture Studio's DPI scale (`studio_gui_scale`, the session's), as `r-object compare` draws them
/// (`compare::compared_view`). r-object's default (`height / 744`, 1.5 at 1116) drew a 200 x 50 BillboardGui 300
/// pixels wide against a 96 dpi Studio's 200. Legacy captures without a DPI keep the default.
#[doc(hidden)]
pub fn captured_view(camera: &Camera, width: u32, height: u32, studio_gui_scale: Option<f32>) -> ViewRequest {
	super::super::compare::compared_view(&ViewRequest { camera: camera.spec(), ..Default::default() }, width, height, None, studio_gui_scale)
}

/// Lighting with only the sun: no ambient, no sky light, no shadows.
pub fn sun_only(brightness: f32) -> Environment {
	Environment { brightness, ..dark() }
}

/// Neon tiles (three sizes, gray levels and colours) spaced apart in front of a black, unlit
/// backdrop: their own values and their bloom halos.
pub fn neon_rows() -> Experiment {
	let mut model = ModelBuilder::new("NeonRows");
	let mut probes = Vec::new();
	model.part(&PartSpec {
		name: "Backdrop".into(),
		cframe: glam::Affine3A::from_translation(Vec3::new(0.0, 0.0, 6.0)),
		size: Vec3::new(400.0, 200.0, 1.0),
		color: [0, 0, 0],
		material: 272,
		..Default::default()
	});
	let colors: [[u8; 3]; 8] = [[255, 255, 255], [200, 200, 200], [150, 150, 150], [100, 100, 100], [255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 170, 0]];
	for (row, size) in [(0, 1.0f32), (1, 2.0), (2, 4.0)] {
		for (column, color) in colors.iter().enumerate() {
			let center = Vec3::new((column as f32 - 3.5) * 12.0, (1.0 - row as f32) * 12.0, 0.0);
			let label = format!("neon{size}_{column}");
			model.part(&PartSpec {
				name: label.clone(),
				cframe: glam::Affine3A::from_translation(center),
				size: Vec3::new(size, size, 0.2),
				color: *color,
				material: 288,
				cast_shadow: false,
				..Default::default()
			});
			probes.push(Probe { label, position: (center - Vec3::Z * 0.1).into(), inputs: serde_json::json!({"color": color, "size": size}) });
		}
	}
	let dark = dark();
	// in front of the row (on its -Z side), looking +Z
	let camera = CameraSpec::LookAt { eye: [0.0, 0.0, -52.0], target: [0.0, 0.0, 0.0], fov: 70.0 };
	let runs = vec![
		Run { label: "dark".into(), environment: dark.clone(), camera: camera.clone() },
		Run { label: "sun3".into(), environment: Environment { brightness: 3.0, ..dark.clone() }, camera: camera.clone() },
		Run { label: "ambient1".into(), environment: Environment { ambient: Vec3::ONE, ..dark.clone() }, camera: camera.clone() },
		Run { label: "dark-ev-2".into(), environment: Environment { exposure_compensation: -2.0, ..dark.clone() }, camera: camera.clone() },
		Run { label: "dark-ev2".into(), environment: Environment { exposure_compensation: 2.0, ..dark }, camera },
	];
	Experiment { name: "neon-rows".into(), model, probes, runs }
}

/// The darkness every bloom / neon experiment starts from: no sun, ambient or sky light.
#[doc(hidden)]
pub fn dark() -> Environment {
	Environment {
		brightness: 0.0,
		ambient: Vec3::ZERO,
		outdoor_ambient: Vec3::ZERO,
		environment_diffuse_scale: 0.0,
		environment_specular_scale: 0.0,
		global_shadows: false,
		..Environment::default()
	}
}

/// A loaded model's instances under a fresh Model called `name`, in the document's own DOM.
#[doc(hidden)]
pub fn from_document(name: &str, document: crate::scene::load::Document) -> ModelBuilder {
	let mut model = ModelBuilder::new(name);
	model.dom = document.dom;
	let container = model.dom.insert(model.dom.root_ref(), rbx_dom_weak::InstanceBuilder::new("Model").with_name(name));
	for root in document.roots {
		model.dom.transfer_within(root, container);
	}
	model.model = container;
	model
}

/// A model file under each lighting term alone (sun, flat ambient, sky diffuse, sky specular) and
/// all together, from the default orbit camera: which term a model's mismatch comes from.
pub fn decompose(path: &std::path::Path) -> Result<Experiment> {
	let model = from_document("Decompose", crate::scene::load::read_file(path)?);
	let off = Environment { global_shadows: true, ..dark() };
	let base = Environment::default();
	let camera = CameraSpec::default();
	let runs = vec![
		Run { label: "sun".into(), environment: Environment { brightness: base.brightness, ..off.clone() }, camera: camera.clone() },
		Run { label: "ambient".into(), environment: Environment { ambient: base.ambient, outdoor_ambient: base.outdoor_ambient, ..off.clone() }, camera: camera.clone() },
		Run { label: "sky-diffuse".into(), environment: Environment { environment_diffuse_scale: 1.0, ..off.clone() }, camera: camera.clone() },
		Run { label: "sky-specular".into(), environment: Environment { environment_specular_scale: 1.0, ..off.clone() }, camera: camera.clone() },
		Run { label: "all".into(), environment: base, camera },
	];
	Ok(Experiment { name: "decompose".into(), model, probes: Vec::new(), runs })
}

/// Beam properties an experiment case sets.
#[doc(hidden)]
pub type BeamProperties = Vec<(&'static str, rbx_dom_weak::types::Variant)>;

/// A beam for the beam experiments: between two attachments (CFrames relative to an invisible
/// anchor part at `origin`), white, opaque, unlit, untextured and still unless `set` overrides it.
#[doc(hidden)]
pub fn add_beam(model: &mut ModelBuilder, name: &str, origin: Vec3, a0: glam::Affine3A, a1: glam::Affine3A, set: &[(&str, rbx_dom_weak::types::Variant)]) {
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint, NumberSequence, NumberSequenceKeypoint, Variant};

	let anchor = model.part(&PartSpec { name: name.into(), cframe: glam::Affine3A::from_translation(origin), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
	let attachment0 = model.child(anchor, InstanceBuilder::new("Attachment").with_name("A0").with_property("CFrame", crate::scene::build::cframe(a0)));
	let attachment1 = model.child(anchor, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", crate::scene::build::cframe(a1)));
	let white = Color3::new(1.0, 1.0, 1.0);
	let mut beam = InstanceBuilder::new("Beam")
		.with_name("Beam")
		.with_property("Attachment0", Variant::Ref(attachment0))
		.with_property("Attachment1", Variant::Ref(attachment1))
		.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, white), ColorSequenceKeypoint::new(1.0, white)] })
		.with_property("Transparency", NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 0.0, 0.0), NumberSequenceKeypoint::new(1.0, 0.0, 0.0)] })
		.with_property("Brightness", 1.0f32)
		.with_property("LightEmission", 0.0f32)
		.with_property("LightInfluence", 0.0f32)
		.with_property("TextureSpeed", 0.0f32)
		.with_property("Width0", 1.0f32)
		.with_property("Width1", 1.0f32)
		.with_property("Segments", 10i32);
	for (property, value) in set {
		beam = beam.with_property(*property, value.clone());
	}
	model.child(anchor, beam);
}

/// Studio's flat quad (1024 x 1024 in the XY plane, normal +Z, uv 0..1 with v down) and smooth
/// sphere: meshes whose uv layout is known.
#[doc(hidden)]
pub const QUAD_MESH: (&str, [f32; 3]) = ("rbxasset://avatar/compositing/CompositQuad.mesh", [1024.0, 1024.0, 0.000_166_830_75]);
/// Studio's classic head mesh.
#[doc(hidden)]
pub const HEAD: (&str, [f32; 3]) = ("rbxasset://avatar/heads/head.mesh", [1.197849, 1.2024246, 1.197849]);

/// Gives a MeshPart a mesh (its MeshId and InitialSize).
#[doc(hidden)]
pub fn set_mesh(model: &mut ModelBuilder, part: rbx_dom_weak::types::Ref, (uri, [x, y, z]): (&str, [f32; 3])) {
	model.set(part, "MeshId", rbx_dom_weak::types::ContentId::from(uri));
	model.set(part, "InitialSize", rbx_dom_weak::types::Vector3::new(x, y, z));
}


/// Places a CompositQuad part so that Studio, which draws the mesh with its origin (a corner) at the
/// part position, shows the quad centred on `center`, turned by `yaw` degrees from facing -Z.
#[doc(hidden)]
pub fn quad_cframe(center: Vec3, size: f32, yaw: f32) -> glam::Affine3A {
	let rotation = glam::Quat::from_rotation_y(std::f32::consts::PI + yaw.to_radians());
	glam::Affine3A::from_rotation_translation(rotation, center - rotation * Vec3::new(size * 0.5, size * 0.5, 0.0))
}

/// Flat ambient light alone (Ambient 0.7): material colour maps show their albedo (x = 0.98 · albedo).
#[doc(hidden)]
pub fn flat_ambient() -> Environment {
	Environment { ambient: Vec3::splat(0.7), ..dark() }
}

/// Straight down onto a top face from 59 studs (20° field of view: 53.64 px per stud at a 1116 px
/// tall viewport, +Z up and -X right in the image, like material-swatches).
#[doc(hidden)]
pub fn top_view(top_center: Vec3) -> CameraSpec {
	CameraSpec::LookAt { eye: (top_center + Vec3::new(0.0, 59.0, -0.05)).into(), target: top_center.into(), fov: 20.0 }
}

/// Sky images (local files are fine for a Sky): white, and dark blue-gray (45, 47, 49).
#[doc(hidden)]
pub const SKY_WHITE: &str = "rbxasset://textures/AvatarEditorImages/LightPixel.png";
#[doc(hidden)]
pub const SKY_DARK: &str = "rbxasset://textures/AvatarEditorImages/DarkPixel.png";



/// The default sky without sun and moon discs, and a sky that is white straight up (the Up image)
/// and dark everywhere else: sharp edges in the reflected sky.
#[doc(hidden)]
pub fn default_sky() -> scene::environment::Sky {
	scene::environment::Sky { celestial_bodies_shown: false, ..Default::default() }
}
