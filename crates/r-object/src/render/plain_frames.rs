//! A stand-in for r-interface in tests. It fills Frames and ViewportFrames with their BackgroundColor3 at their
//! BackgroundTransparency, each over what is under it. It reports the bounds of each numbered ViewportFrame so
//! r-object can draw its world there. It ignores ClipsDescendants, so any cut at a canvas is r-object's doing.
//! This lets tests show where a SurfaceGui or BillboardGui lies, how large it is, how it is lit and what covers it
//! on a machine without r-interface. What r-interface draws inside a surface is tested there.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use rbx_dom_weak::WeakDom;
use rbx_dom_weak::types::{Color3, Ref, UDim, UDim2, Variant};

use super::r_interface::{InProcess, draw_in_process};

struct PlainFrames;

/// Has the GUIs of this process drawn as plain Frames.
#[doc(hidden)]
pub fn draw() {
	draw_in_process(Arc::new(PlainFrames));
}

/// Left, top, right and bottom, in pixels.
type Rect = [f64; 4];

struct Sheet {
	width: usize,
	rows: Vec<u8>,
	scale: f64,
	/// How far past its canvas the GUI being drawn reaches, in GUI pixels (left, top, right, bottom); r-object makes room for it
	reach: [f64; 4],
	/// Where it drew the numbered ViewportFrames of the GUI being drawn (scene::guis::VIEWPORT_ATTRIBUTE), as r-interface says
	/// it: the number, x, y, width and height in GUI pixels of the atlas, and the UIScale (none here)
	viewports: Vec<[f64; 6]>,
}

impl Sheet {
	/// Fills the pixels whose middles are in `rect` with `color` at `alpha`, over what they hold (straight alpha, as the rows are).
	fn fill(&mut self, rect: Rect, color: Color3, alpha: f32) {
		let height = self.rows.len() / 4 / self.width;
		let first = |low: f64, size: usize| ((low - 0.5).ceil().max(0.0) as usize).min(size);
		let [left, top] = [first(rect[0], self.width), first(rect[1], height)];
		let [right, bottom] = [first(rect[2], self.width), first(rect[3], height)];
		for y in top..bottom {
			for x in left..right {
				let at = (y * self.width + x) * 4;
				let under = self.rows[at + 3] as f32 / 255.0;
				let out = alpha + under * (1.0 - alpha);
				let mut pixel = [color.r, color.g, color.b].map(|channel| channel * alpha);
				for (channel, below) in pixel.iter_mut().zip(&self.rows[at..at + 3]) {
					*channel = if out > 0.0 { (*channel + *below as f32 / 255.0 * under * (1.0 - alpha)) / out } else { 0.0 };
				}
				self.rows[at..at + 4].copy_from_slice(&[pixel[0], pixel[1], pixel[2], out].map(|channel| (channel * 255.0).round() as u8));
			}
		}
	}

	/// Draws what `parent`, at `within`, holds, on a canvas at `canvas`.
	fn children(&mut self, dom: &WeakDom, parent: Ref, within: Rect, canvas: Rect) {
		for &child in dom.get_by_ref(parent).map_or(&[][..], |parent| parent.children()) {
			let Some(frame) = dom.get_by_ref(child).filter(|child| child.class == "Frame" || child.class == "ViewportFrame") else {
				continue;
			};
			let udim2 = |name: &str| match frame.properties.get(&name.into()) {
				Some(Variant::UDim2(value)) => *value,
				_ => UDim2::new(UDim::new(0.0, 0), UDim::new(0.0, 0)),
			};
			let along = |of: UDim, size: f64| f64::from(of.scale) * size + f64::from(of.offset) * self.scale;
			let (position, size) = (udim2("Position"), udim2("Size"));
			let (width, height) = (within[2] - within[0], within[3] - within[1]);
			let (left, top) = (within[0] + along(position.x, width), within[1] + along(position.y, height));
			let rect = [left, top, left + along(size.x, width), top + along(size.y, height)];
			if let Some(Variant::Attributes(attributes)) = frame.properties.get(&"Attributes".into())
				&& let Some(Variant::Float64(number)) = attributes.get(crate::scene::guis::VIEWPORT_ATTRIBUTE)
			{
				self.viewports.push([*number, rect[0] / self.scale, rect[1] / self.scale, (rect[2] - rect[0]) / self.scale, (rect[3] - rect[1]) / self.scale, 1.0]);
			}
			let alpha = match frame.properties.get(&"BackgroundTransparency".into()) {
				Some(Variant::Float32(transparency)) => (1.0 - transparency).clamp(0.0, 1.0),
				_ => 1.0,
			};
			if alpha > 0.0 {
				let color = match frame.properties.get(&"BackgroundColor3".into()) {
					Some(Variant::Color3(color)) => *color,
					Some(Variant::Color3uint8(color)) => Color3::from(*color),
					_ => Color3::new(1.0, 1.0, 1.0),
				};
				self.fill(rect, color, alpha);
				let past = [canvas[0] - rect[0], canvas[1] - rect[1], rect[2] - canvas[2], rect[3] - canvas[3]];
				for (reach, past) in self.reach.iter_mut().zip(past) {
					*reach = reach.max(past / self.scale);
				}
			}
			self.children(dom, child, rect, if frame.name == "Canvas" { rect } else { canvas });
		}
	}
}

impl InProcess for PlainFrames {
	fn name(&self) -> String {
		"plain frames".into()
	}

	// (nothing it draws is kept on disk)
	fn revision(&self) -> String {
		"unbuilt".into()
	}

	fn render(&self, argv: &[String], _out: &Path, _offline: bool) -> Result<(serde_json::Value, Vec<u8>)> {
		let option = |name: &str| argv.iter().position(|arg| arg == name).and_then(|at| argv.get(at + 1)).with_context(|| format!("no {name} in {argv:?}"));
		let scale: f64 = option("--scale")?.parse()?;
		let (width, height) = option("--viewport")?.split_once('x').context("the viewport")?;
		let [width, height] = [width, height].map(|side| side.parse::<f64>().map(|side| (side * scale).round()));
		let (width, height) = (width?, height?);
		let dom = rbx_binary::from_reader(std::fs::read(option("--model")?)?.as_slice())?;
		let mut sheet = Sheet { width: width as usize, rows: vec![0; width as usize * height as usize * 4], scale, reach: [0.0; 4], viewports: Vec::new() };
		let (mut reaches, mut viewports) = (Vec::new(), Vec::new());
		let all = [0.0, 0.0, width, height];
		for (index, &screen) in dom.root().children().iter().enumerate() {
			sheet.reach = [0.0; 4];
			sheet.children(&dom, screen, all, all);
			reaches.push(serde_json::json!({ "displayOrder": index, "reach": sheet.reach }));
			viewports.push(serde_json::json!({ "displayOrder": index, "viewports": std::mem::take(&mut sheet.viewports) }));
		}
		Ok((serde_json::json!({ "width": width as u64, "height": height as u64, "renderErrors": [], "summary": { "status": "ok", "transparent": true, "worldReach": reaches, "viewports": viewports } }), sheet.rows))
	}
}
