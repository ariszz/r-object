//! What the crate `calibrate-scenes` has of `studio::compare`, which itself is in `compare`

use super::*;
use crate::render::in_scene::Background;

/// The view r-object draws against a capture: at the capture's size, over the sky, and with GUIs at the capture Studio's
/// DPI scale (`studio_gui_scale`) unless the view asks for its own. Studio sizes a BillboardGui's offsets and lays a
/// SurfaceGui out by the DPI scale of the screen its window is on, not by the image's height: r-object's default
/// (`height / 744`, 1.5 at 1116) drew a 200 x 50 BillboardGui 300 pixels wide against a 96 dpi Studio's 200.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
#[doc(hidden)]
pub fn compared_view(view: &ViewRequest, width: u32, height: u32, lod: Option<crate::lod::Lod>, studio_gui_scale: Option<f32>) -> ViewRequest {
	ViewRequest { width, height, background: Background::Sky, lod: lod.or(view.lod), gui_scale: view.gui_scale.or(studio_gui_scale), ..view.clone() }
}
