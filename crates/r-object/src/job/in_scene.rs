//! What the crate `scene` has of `job`, which itself is in `video`

use super::*;
use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use crate::render::camera::default_fov;
use serde::Deserialize;
use serde::Serialize;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NamedView {
	pub name: String,
	#[serde(flatten)]
	pub view: ViewRequest,
}

/// Named camera presets: `front`, `back`, `left`, `right`, `top`, `bottom`, `iso`, `default`,
/// and `turntable:N` (N views around the model).
pub fn preset_views(spec: &str, width: u32, height: u32, background: Background, fov: Option<f32>) -> Result<Vec<NamedView>> {
	let mut views = Vec::new();
	let orbit = |yaw: f32, pitch: f32| CameraSpec::Orbit { yaw, pitch, distance: None, padding: 0.08, target: None, fov: fov.unwrap_or_else(default_fov) };
	for name in spec.split(',').map(str::trim).filter(|name| !name.is_empty()) {
		let mut push = |name: String, camera: CameraSpec| {
			views.push(NamedView { name, view: ViewRequest { width, height, camera, background, ..Default::default() } });
		};
		match name {
			"front" => push(name.into(), orbit(0.0, 0.0)),
			"back" => push(name.into(), orbit(180.0, 0.0)),
			"right" => push(name.into(), orbit(90.0, 0.0)),
			"left" => push(name.into(), orbit(-90.0, 0.0)),
			"top" => push(name.into(), orbit(0.0, 89.9)),
			"bottom" => push(name.into(), orbit(0.0, -89.9)),
			"iso" => push(name.into(), orbit(45.0, 35.264)),
			"default" | "render" => push(name.into(), orbit(30.0, 20.0)),
			"current" => push(name.into(), CameraSpec::Current),
			other => {
				if let Some(count) = other.strip_prefix("turntable:").or_else(|| other.strip_prefix("turntable")) {
					let count: u32 = if count.is_empty() { 8 } else { count.parse().context("turntable:N")? };
					for index in 0..count.max(1) {
						let yaw = index as f32 * 360.0 / count.max(1) as f32;
						push(format!("turntable-{index:02}"), orbit(yaw, 20.0));
					}
				} else {
					bail!("unknown view {other:?} (front, back, left, right, top, bottom, iso, default, current, turntable:N)");
				}
			}
		}
	}
	Ok(views)
}
