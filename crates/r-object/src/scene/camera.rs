//! Roblox Camera instances: the place's own (Workspace.CurrentCamera) and a ViewportFrame's, as the docs describe their
//! properties (reference/engine/classes/Camera, enums/FieldOfViewMode, enums/ProjectionType, enums/OrthographicMode).

use rbx_dom_weak::Instance;
use serde::{Deserialize, Serialize};

use super::load::Document;
use super::props;

/// Which angle of view holds when the viewport's shape changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldOfViewMode {
	#[default]
	Vertical,
	Diagonal,
	/// Along the viewport's longer axis.
	MaxAxis,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProjectionType {
	#[default]
	Perspective,
	/// Parallel lines stay parallel, and things are the same size at any distance.
	Orthographic,
}

/// Which of the viewport's dimensions spans OrthographicSize studs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OrthographicMode {
	#[default]
	Vertical,
	Horizontal,
	Diagonal,
	/// The longer one.
	MaxAxis,
}

/// What a Camera that keeps no OrthographicSize spans, studs (the docs give no default).
const ORTHOGRAPHIC_SIZE: f32 = 50.0;

fn default_size() -> f32 {
	ORTHOGRAPHIC_SIZE
}

/// A Camera as its properties place it, whatever the viewport.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CameraInstance {
	/// Its CFrame: x y z R00 R01 R02 R10 ... R22.
	pub components: [f32; 12],
	/// The angle `field_of_view_mode` holds, degrees: FieldOfView, DiagonalFieldOfView or MaxAxisFieldOfView.
	#[serde(default = "crate::render::camera::default_fov")]
	pub field_of_view: f32,
	#[serde(default)]
	pub field_of_view_mode: FieldOfViewMode,
	#[serde(default)]
	pub projection_type: ProjectionType,
	#[serde(default)]
	pub orthographic_mode: OrthographicMode,
	#[serde(default = "default_size")]
	pub orthographic_size: f32,
	/// Where its Focus is, which the lighting of a graphics quality level follows; the camera itself without one.
	#[serde(default)]
	pub focus: Option<[f32; 3]>,
}

impl CameraInstance {
	/// A Camera of the file; `None` for one without a CFrame.
	#[doc(hidden)]
	pub fn read(camera: &Instance) -> Option<CameraInstance> {
		let cframe = props::cframe(camera, "CFrame")?;
		let vertical = super::nonfinite::instance_field_of_view(props::f32(camera, "FieldOfView", 70.0));
		let mode = match props::enum_value(camera, "FieldOfViewMode", 0) {
			1 => FieldOfViewMode::Diagonal,
			2 => FieldOfViewMode::MaxAxis,
			_ => FieldOfViewMode::Vertical,
		};
		// Roblox saves FieldOfView alone, and the viewport it was the vertical angle of: the angle the mode holds is
		// that viewport's
		let given = match mode {
			FieldOfViewMode::Vertical => 0.0,
			FieldOfViewMode::Diagonal => props::f32(camera, "DiagonalFieldOfView", 0.0),
			FieldOfViewMode::MaxAxis => props::f32(camera, "MaxAxisFieldOfView", 0.0),
		};
		let [width, height] = props::vec2(camera, "ViewportSize", [0.0; 2]);
		let (field_of_view_mode, field_of_view) = if mode == FieldOfViewMode::Vertical {
			(mode, vertical)
		} else if given > 0.0 {
			(mode, given)
		} else if width > 0.0 && height > 0.0 {
			(mode, angle_over(vertical, held(mode, width, height) / height))
		} else {
			(FieldOfViewMode::Vertical, vertical)
		};
		let matrix = cframe.matrix3;
		let position = cframe.translation;
		Some(CameraInstance {
			components: [
				position.x, position.y, position.z, matrix.x_axis.x, matrix.y_axis.x, matrix.z_axis.x, matrix.x_axis.y, matrix.y_axis.y, matrix.z_axis.y, matrix.x_axis.z, matrix.y_axis.z, matrix.z_axis.z,
			],
			field_of_view,
			field_of_view_mode,
			projection_type: if props::enum_value(camera, "ProjectionType", 0) == 1 { ProjectionType::Orthographic } else { ProjectionType::Perspective },
			orthographic_mode: match props::enum_value(camera, "OrthographicMode", 0) {
				1 => OrthographicMode::Horizontal,
				2 => OrthographicMode::Diagonal,
				3 => OrthographicMode::MaxAxis,
				_ => OrthographicMode::Vertical,
			},
			orthographic_size: props::f32(camera, "OrthographicSize", ORTHOGRAPHIC_SIZE),
			focus: props::cframe(camera, "Focus").map(|focus| focus.translation.to_array()),
		})
	}

	/// The vertical field of view in a viewport of this shape, degrees.
	pub fn vertical_field_of_view(&self, width: f32, height: f32) -> f32 {
		match self.field_of_view_mode {
			FieldOfViewMode::Vertical => super::nonfinite::instance_field_of_view(self.field_of_view),
			mode => angle_over(self.field_of_view, height / held(mode, width, height)),
		}
	}

	/// How many studs an orthographic camera shows from the bottom to the top of a viewport of this shape.
	pub fn vertical_studs(&self, width: f32, height: f32) -> f32 {
		let across = match self.orthographic_mode {
			OrthographicMode::Vertical => height,
			OrthographicMode::Horizontal => width,
			OrthographicMode::Diagonal => width.hypot(height),
			OrthographicMode::MaxAxis => width.max(height),
		};
		self.orthographic_size * height / across
	}

	/// Whether a vertical field of view is all it is.
	#[doc(hidden)]
	pub fn is_plain(&self) -> bool {
		self.field_of_view_mode == FieldOfViewMode::Vertical && self.projection_type == ProjectionType::Perspective
	}
}

/// The length of the viewport's axis that `mode` holds the angle of.
fn held(mode: FieldOfViewMode, width: f32, height: f32) -> f32 {
	match mode {
		FieldOfViewMode::Vertical => height,
		FieldOfViewMode::Diagonal => width.hypot(height),
		FieldOfViewMode::MaxAxis => width.max(height),
	}
}

/// The angle of view over an axis `times` as long as the one that `angle` is over, degrees.
fn angle_over(angle: f32, times: f32) -> f32 {
	2.0 * ((angle.to_radians() * 0.5).tan() * times).atan().to_degrees()
}

/// The place's own camera: its Workspace's CurrentCamera.
#[doc(hidden)]
pub fn current(document: &Document) -> Option<CameraInstance> {
	document.current_camera().and_then(|camera| document.dom.get_by_ref(camera)).and_then(CameraInstance::read)
}
