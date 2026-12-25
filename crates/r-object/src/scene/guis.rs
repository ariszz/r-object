//! SurfaceGuis and BillboardGuis (notes/render.md "GUIs"): where each one draws and how it is lit;
//! and the ScreenGuis of a PlayerGui, drawn over the finished image ("ScreenGuis"). Their 2D content
//! is the GUI's own subtree, which r-interface lays out and rasterises (render::guis).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::{Affine3A, Vec3};
use rbx_dom_weak::types::{BrickColor, ContentType, Ref, Variant};
use rbx_dom_weak::{Instance, InstanceBuilder, WeakDom};
use serde::Serialize;

use super::bones::Skeletons;

/// A GUI skipped during extraction, view planning, or rendering, with the reason why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedGui {
	pub path: String,
	pub reason: String,
}

/// Which GUIs a render or clip drew and which it skipped (recorded in `summary.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GuiReport {
	pub drawn: Vec<String>,
	pub skipped: Vec<SkippedGui>,
}

impl GuiReport {
	/// Marks `path` as drawn; removes any earlier skipped entry for the same path (a GUI drawn in
	/// at least one view or frame is reported under `drawn`).
	pub fn record_drawn(&mut self, path: impl Into<String>) {
		let path = path.into();
		self.skipped.retain(|entry| entry.path != path);
		if !self.drawn.contains(&path) {
			self.drawn.push(path);
		}
	}

	/// Marks `path` as skipped with `reason`, unless it was already drawn or already recorded as skipped.
	pub fn record_skipped(&mut self, path: impl Into<String>, reason: impl Into<String>) {
		let path = path.into();
		if self.drawn.contains(&path) || self.skipped.iter().any(|entry| entry.path == path) {
			return;
		}
		self.skipped.push(SkippedGui { path, reason: reason.into() });
	}

	/// Merges another view's or frame's report into this one (`drawn` takes precedence over `skipped`).
	pub fn merge(&mut self, other: &Self) {
		for path in &other.drawn {
			self.record_drawn(path.clone());
		}
		for entry in &other.skipped {
			self.record_skipped(entry.path.clone(), entry.reason.clone());
		}
	}
}

use super::environment::ViewportLighting;
use super::load::Document;
use super::{Scene, beams, props};

/// Per `Enum.NormalId`: the face's normal and the canvas's right and down directions in the part's
/// space. The side faces run like decals; Top and Bottom are turned a quarter, their canvas's right
/// along -Z (gui-surface-basics: block-face0..5, turned-face1).
pub const FACE_NORMAL: [Vec3; 6] = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z];
pub const FACE_RIGHT: [Vec3; 6] = [Vec3::NEG_Z, Vec3::NEG_Z, Vec3::X, Vec3::Z, Vec3::NEG_Z, Vec3::NEG_X];
pub const FACE_DOWN: [Vec3; 6] = [Vec3::NEG_Y, Vec3::X, Vec3::NEG_Y, Vec3::NEG_Y, Vec3::NEG_X, Vec3::NEG_Y];

/// A GUI's pruned 2D DOM subtree held in memory beside [`Gui::content`]: its `WeakDom` and root GUI
/// referent, so an in-process `r-interface` can assemble its atlas directly from the DOM without decoding
/// [`Gui::content`]'s `.rbxm` bytes back. Transparent to `PartialEq` and `Debug` because [`Gui::content`]
/// already identifies the exact same subtree bytes.
#[derive(Clone)]
pub struct GuiDom {
	pub dom: Arc<WeakDom>,
	pub root: Ref,
}

impl PartialEq for GuiDom {
	fn eq(&self, _other: &Self) -> bool {
		true
	}
}

impl std::fmt::Debug for GuiDom {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.write_str("GuiDom(..)")
	}
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gui {
	pub path: String,
	/// The instance it was read from (a Humanoid for its name tag), `Ref::none()` for Roblox's own GUI: same-named
	/// siblings share a `path`.
	pub referent: Ref,
	pub kind: GuiKind,
	/// The GUI instance and its descendants as a binary model (references outside it cleared): what
	/// r-interface draws.
	pub content: Arc<Vec<u8>>,
	/// The pruned 2D GUI subtree (`subtree_gui_only`) kept in memory beside `content` so an
	/// in-process `r-interface` can assemble its atlas directly from the DOM without decoding `.rbxm` bytes.
	pub dom: Option<GuiDom>,
	/// FNV-1a of `content` alone, before folding local-file stamps.
	pub base_content_hash: u64,
	/// FNV-1a of `content`, folded with the stamps of every local image or font file in `local_files`.
	pub content_hash: u64,
	/// Local files referenced by the GUI's encoded subtree (images, sprite sheets, local fonts),
	/// sorted and deduplicated, so cached scenes re-stamp them live on every draw.
	pub local_files: Vec<PathBuf>,
	pub light_influence: f32,
	pub brightness: f32,
	pub always_on_top: bool,
	/// Not drawn farther than this from the camera (studs); 0 or less: no limit.
	pub max_distance: f32,
	/// `ClipsDescendants`.
	pub clips: bool,
	/// `Enum.ZIndexBehavior`: 0 Global, 1 Sibling.
	pub z_index_behavior: u32,
	/// Its ViewportFrames that draw a world (render::guis draws them with r-interface's image of the rest):
	/// windows first, then the framed ones in the order the GUI draws them.
	pub viewports: Vec<Viewport>,
	/// When the GUI's 2D content (after stripping ViewportFrame worlds) is guaranteed to rasterise
	/// to one uniform straight-alpha RGBA pixel across the whole canvas (e.g. a ViewportFrame-only
	/// portal with `BackgroundTransparency = 1`, or a full-screen solid fade `Frame`), avoiding r-interface,
	/// disk I/O and multi-megabyte GPU staging uploads.
	pub solid: Option<[u8; 4]>,
	/// Whether a clipping `BillboardGui`'s 2D subtree is pure scale-only (no pixel offsets, text,
	/// borders, strokes or rotations) so its texture is scale-invariant and can be bucketed in
	/// resolution instead of re-rasterised on every single camera step.
	pub scale_invariant: bool,
	/// Whether a SurfaceGui shows text and nothing else with an edge inside its canvas, and on what.
	pub text: Option<TextPanel>,
	/// The TextStroke of a GUI's letters (its colour, and its opacity in w) when the image holds them without it: a Roblox client
	/// draws it as four copies of the letters, each read from their texture on its own (gui.wgsl `gui_letters`).
	pub text_stroke: Option<[f32; 4]>,
	/// How many of the first `viewports` lie under everything the GUI's own image holds: they are drawn before it, and have nothing
	/// over them of their own ([`Viewport::over`]).
	pub under: usize,
}

/// What a SurfaceGui that shows only text shows it on ([`text_panel`]). A Roblox client reads a letter's texture
/// filtered at each pixel's centre and draws frames as geometry, so an image of such a GUI can be read as the
/// client reads its letters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextPanel {
	/// Opaque frames that fill the canvas: their edges are the canvas's own.
	Solid,
	/// Nothing: the letters lie on the part itself.
	Clear,
}

/// A GUI's ViewportFrame that draws a world.
#[derive(Clone, Debug, PartialEq)]
pub struct Viewport {
	/// The frame's own place in its GUI: each GuiObject's Size, Position and AnchorPoint from the GUI's child
	/// down to the frame, without the layout objects that move or size it; where its world is drawn when r-interface does
	/// not say where it laid the frame out ([`Viewport::placed`]).
	pub placement: Vec<Placement>,
	/// `ImageColor3` (sRGB 0..1) and the image's opacity, 1 - `ImageTransparency`.
	pub tint: [f32; 4],
	/// Its world as the frame draws it ([`Scene::in_viewport_frame`]: the frame's own light).
	pub scene: Arc<Scene>,
	pub kind: ViewportKind,
	/// Its UICorner's CornerRadius (scale, offset), which rounds its world's corners as it rounds its
	/// background; `None` without one.
	pub corner_radius: Option<[f32; 2]>,
	/// The frames that cut it (`ClipsDescendants`), each by how many of `placement` lead to it ([`Viewport::clip`]).
	pub clips: Vec<usize>,
	/// Its Rotation (degrees, clockwise): a Roblox client turns its picture with its background, as one
	/// layer, about the frame's centre (fixtures/screen-guis.luau "vp-rotation").
	pub rotation: f32,
	/// The ViewportFrame itself: which frame an image drawn for another reading of the GUI numbered so
	/// ([`VIEWPORT_ATTRIBUTE`]; render::guis keeps an older picture in view while the next loads).
	pub frame: Ref,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ViewportKind {
	/// A SurfaceGui's window into another space: a world posed round the part the GUI lies on, whose
	/// camera follows the player's every frame so that the face shows that world as if seen through it
	/// (a rift or a portal; EgoMoose's ViewportWindow is a public example). Drawn so: its world as the view's own camera sees it,
	/// inside the frame's rect, over the GUI's image.
	Window,
	/// What Roblox's ViewportFrame draws: its world through its own camera, fitted to the frame and
	/// clipped to it, at the frame's place among what the GUI draws (an emote's portrait of the player in a
	/// BillboardGui behind them, eyes and smoke over it; a ScreenGui's frame over the whole screen whose
	/// camera follows the player's).
	Framed(Framed),
	/// An ImageLabel's or ImageButton's image on a SurfaceGui or BillboardGui, drawn from its own texture ([`Pictured`]).
	Image(Pictured),
	/// A Frame's or TextLabel's background on a SurfaceGui or BillboardGui, with its border's UIStroke ([`Shaped`]).
	Shape(Shaped),
}

/// A background on a SurfaceGui or BillboardGui that is drawn as the shape it is and not read out of an image of the GUI: its colour and opacity
/// are the [`Viewport::tint`], its corners and turn the Viewport's. A Roblox client draws a GUI in the world by the rules it draws
/// one on the screen by, with the scene's four samples a pixel for what is geometry there and one reading at the pixel's centre for
/// what is shaded: the rect (or a stroke's box and hole) covers samples, and a UICorner's soft edge is one opacity a pixel
/// (r-interface's edges.rs `corner_edge`). On the scene board's panels, head on and turned up to 13 degrees, that leaves no
/// edge pixel more than 2 levels of 255 off (0.751 client, sim/refs-gui frame-corner-*, frame-rotation-45, frame-uistroke-*,
/// fuzz-17, -26 and -27), where an image of the GUI read at the four samples left 400 to 800 of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Shaped {
	pub stroke: Option<Stroke>,
	/// Its UIGradient (never beside a stroke).
	pub gradient: Option<Gradient>,
	/// What the GUI draws over it, as [`Framed::over`].
	pub over: Option<(Arc<Vec<u8>>, u64)>,
	pub over_local_files: Vec<PathBuf>,
	/// Whether that is text alone.
	pub over_text: bool,
}

/// A UIStroke round a square background: outside it, its corners rounded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
	pub color: [f32; 3],
	pub opacity: f32,
	/// GUI pixels.
	pub thickness: f32,
}

/// The image of an ImageLabel or ImageButton on a SurfaceGui or BillboardGui. A Roblox client draws it as geometry with the image's own
/// texture, read once at each pixel's centre with its mips (trilinear, the level by the axis that shrinks most, no
/// anisotropy): on the scene board's head-on panels a client's pixels are that read within one level of 255 (0.751 client,
/// sim/refs-gui image-color-tint, 0.07 rms), where an image of the whole GUI, read again as the view shows it, was up to 20 off.
#[derive(Clone, Debug, PartialEq)]
pub struct Pictured {
	/// Its image's URI.
	pub image: String,
	pub fit: ImageFit,
	/// ImageRectOffset and ImageRectSize (x, y, width, height); `None`: the whole image.
	pub part: Option<[f32; 4]>,
	/// ResampleMode Pixelated.
	pub pixelated: bool,
	/// What the GUI draws over it, as [`Framed::over`].
	pub over: Option<(Arc<Vec<u8>>, u64)>,
	pub over_local_files: Vec<PathBuf>,
	/// Whether that is text alone.
	pub over_text: bool,
	/// Its UIGradient.
	pub gradient: Option<Gradient>,
}

/// How an image lies in its object (`Enum.ScaleType`, but for Slice, which r-interface draws).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ImageFit {
	Stretch,
	/// Repeated at this TileSize (x scale, x offset, y scale, y offset).
	Tile([f32; 4]),
	Fit,
	Crop,
}

/// Where an image is drawn and what of it: [`Pictured::place`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImagePlace {
	/// The rect it covers (x, y, width, height in GUI pixels), its edges on the device's pixels.
	pub rect: [f32; 4],
	/// The image's coordinates at that rect's corners (left, top, right, bottom; past 1: repeated).
	pub uv: [f32; 4],
}

/// A client takes ImageRectOffset and ImageRectSize in the pixels of the image scaled down to this many on its longer side.
const IMAGE_RECT_SIDE: f32 = 1024.0;

impl Pictured {
	/// Where the image, `size` pixels large, lies in its object's rect (x, y, width, height in GUI pixels, drawn under a UIScale
	/// of `under`), its edges on a grid of `grid` pixels a GUI pixel (`None`: a turned one's stay where they are). As r-interface
	/// lays out an image (its images.rs `image_quads`, measured in a client).
	pub fn place(&self, [x, y, width, height]: [f32; 4], under: f32, size: [f32; 2], grid: Option<f32>) -> Option<ImagePlace> {
		if !(width > 0.0 && height > 0.0 && size[0] > 0.0 && size[1] > 0.0) {
			return None;
		}
		let shrink = (IMAGE_RECT_SIDE / size[0].max(size[1])).min(1.0);
		let extent = size.map(|side| side * shrink);
		let axis = |at: usize| {
			let Some((start, length)) = self.part.map(|part| (part[at], part[at + 2])) else {
				return [0.0, 1.0, extent[at]];
			};
			let low = start.min(start + length).clamp(0.0, extent[at]);
			let high = low.max(start.max(start + length).min(extent[at]));
			let [a, b] = if length >= 0.0 { [low, high] } else { [high, low] };
			[a / extent[at], b / extent[at], high - low]
		};
		let ([u0, u1, across], [v0, v1, down]) = (axis(0), axis(1));
		let ratio = if across > 0.0 && down > 0.0 { across / down } else { width / height };
		let (mut rect, mut uv) = ([x, y, width, height], [u0, v0, u1, v1]);
		match self.fit {
			ImageFit::Stretch => {}
			ImageFit::Fit => {
				let [wide, tall] = if width / height > ratio { [height * ratio, height] } else { [width, width / ratio] };
				rect = [x + (width - wide) / 2.0, y + (height - tall) / 2.0, wide, tall];
			}
			ImageFit::Crop => {
				// (the share of the image left out on either side of the longer way)
				let (first, kept) = if width / height > ratio { (1, ratio / (width / height)) } else { (0, width / height / ratio) };
				let cut = (uv[first + 2] - uv[first]) * (1.0 - kept) / 2.0;
				uv[first] += cut;
				uv[first + 2] -= cut;
			}
			ImageFit::Tile(_) if self.part.is_some() => {}
			ImageFit::Tile([x_scale, x_offset, y_scale, y_offset]) => {
				let count = |scale: f32, offset: f32, side: f32| {
					let tile = scale * side + offset * under;
					if tile > 0.0 { side / tile } else { 1.0 }
				};
				uv = [0.0, 0.0, count(x_scale, x_offset, width), count(y_scale, y_offset, height)];
			}
		}
		if let Some(grid) = grid.filter(|grid| *grid > 0.0) {
			let snap = |edge: f32| (edge * grid + 0.5).floor() / grid;
			let [left, top, right, bottom] = [rect[0], rect[1], rect[0] + rect[2], rect[1] + rect[3]].map(snap);
			rect = [left, top, right - left, bottom - top];
		}
		(rect[2] > 0.0 && rect[3] > 0.0).then_some(ImagePlace { rect, uv })
	}
}

#[derive(Clone, Debug, PartialEq)]
pub struct Framed {
	/// Its camera: the CurrentCamera's CFrame (files keep it as CameraCFrame) as components, x y z
	/// R00 R01 R02 ... R22, and its vertical field of view (CameraFieldOfView), degrees.
	pub camera: [f32; 12],
	pub fov: f32,
	/// Its Camera itself, when more than its CFrame and vertical field of view make its view.
	pub instance: Option<super::camera::CameraInstance>,
	/// What the GUI draws over the frame: its content with everything drawn up to and including the
	/// frame drawing none of its own (where each is and what it holds kept), and that content's base
	/// FNV-1a (before local-file stamps); `None` when nothing draws after the frame.
	pub over: Option<(Arc<Vec<u8>>, u64)>,
	/// Local files referenced by `over`'s encoded subtree, sorted and deduplicated.
	pub over_local_files: Vec<PathBuf>,
	/// Its UIGradient, which shades its picture as it shades an image.
	pub gradient: Option<Gradient>,
}

/// A UIGradient: its colour and transparency across the object (r-interface's gradient_plane: `t` 0 to 1 along
/// Rotation's direction over the object's span that way, its middle moved by Offset).
#[derive(Clone, Debug, PartialEq)]
pub struct Gradient {
	pub rotation: f32,
	pub offset: [f32; 2],
	/// Color's keypoints (time, sRGB) and Transparency's (time, value), at most [`GRADIENT_KEYS`] each.
	pub colors: Vec<(f32, [f32; 3])>,
	pub transparency: Vec<(f32, f32)>,
}

/// The keypoints a sequence holds at most (Roblox's limit).
pub const GRADIENT_KEYS: usize = 20;

impl Gradient {
	/// `t` across an object of `size` (any unit) as `a · x + b · y + c`, x and y its fractions right and
	/// down (r-interface's gradient_plane over its rect).
	pub fn plane(&self, size: [f32; 2]) -> [f32; 3] {
		let angle = self.rotation.to_radians();
		let (dx, dy) = (angle.cos(), angle.sin());
		let [width, height] = size.map(|side| side.max(1e-6));
		let span = (if dx.abs() > 1e-9 { width / dx.abs() } else { f32::INFINITY }).min(if dy.abs() > 1e-9 { height / dy.abs() } else { f32::INFINITY });
		let (cx, cy) = ((0.5 + self.offset[0]) * width, (0.5 + self.offset[1]) * height);
		[dx * width / span, dy * height / span, 0.5 - (cx * dx + cy * dy) / span]
	}

	/// Its keypoints as a client draws them: Color's and Transparency's together, the ends among them, each with both values there
	/// (between keypoints of its own a value is their plain mix, a colour's square is held in 8 bits), and the steps `t` takes from
	/// 0 to 1, a pixel's colour being that of the nearest: 256 between two of them when they lie evenly, else 0, no steps
	/// (r-interface's gradients.rs, measured on ScreenGuis; scene board gui frame-gradient-color, in the world, without its dither).
	/// One with a hard stop or more keypoints than [`GRADIENT_KEYS`] stays as it is.
	pub fn drawn(&self) -> (Self, f32) {
		let mut times: Vec<f32> = self.colors.iter().map(|key| key.0).chain(self.transparency.iter().map(|key| key.0)).chain([0.0, 1.0]).filter(|time| (0.0..=1.0).contains(time)).collect();
		times.sort_by(f32::total_cmp);
		times.dedup();
		let stop = self.colors.windows(2).any(|pair| pair[0].0 == pair[1].0) || self.transparency.windows(2).any(|pair| pair[0].0 == pair[1].0);
		if stop || times.len() > GRADIENT_KEYS {
			return (self.clone(), 0.0);
		}
		let square = |value: f32| ((value * value * 255.0 + 0.5).floor() / 255.0).sqrt();
		let colors = times.iter().map(|&time| (time, mixed(&self.colors, time, [1.0; 3]).map(square))).collect();
		let transparency = times.iter().map(|&time| (time, mixed(&self.transparency.iter().map(|key| (key.0, [key.1])).collect::<Vec<_>>(), time, [0.0])[0])).collect();
		let spans = (times.len() - 1) as f32;
		let even = times.iter().enumerate().all(|(at, time)| (time * spans - at as f32).abs() < 1e-4);
		(Self { colors, transparency, ..self.clone() }, if even { 256.0 * spans } else { 0.0 })
	}
}

/// The value of a sequence's keypoints at `time`, a plain mix of the two around it; `none` without any.
fn mixed<const N: usize>(keys: &[(f32, [f32; N])], time: f32, none: [f32; N]) -> [f32; N] {
	let Some(after) = keys.iter().position(|key| key.0 >= time) else {
		return keys.last().map_or(none, |key| key.1);
	};
	let (start, end) = (keys[after.saturating_sub(1)], keys[after]);
	let share = if end.0 > start.0 { (time - start.0) / (end.0 - start.0) } else { 1.0 };
	std::array::from_fn(|channel| start.1[channel] + (end.1[channel] - start.1[channel]) * share)
}

/// The attribute (a number) that numbers a ViewportFrame whose world render::guis draws in its GUI's content, as in
/// [`Gui::viewports`]: r-interface, which draws the frame's background, says where it laid each one out ([`Laid`]).
pub const VIEWPORT_ATTRIBUTE: &str = "RInterfaceViewport";

/// Where r-interface laid out a ViewportFrame whose background it drew ([`VIEWPORT_ATTRIBUTE`]; read with the GUI's image,
/// render::r_interface): the rect that background is drawn in (x, y, width, height in GUI pixels from the canvas's top-left
/// corner) and the UIScale over it. A world drawn there lies on its backdrop wherever its list or grid slot, padding, UIScale,
/// aspect ratio or AutomaticSize holder put the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Laid {
	pub rect: [f32; 4],
	pub scale: f32,
}

impl Laid {
	/// Its rect in fractions of a canvas of `canvas` GUI pixels: left, top, right, bottom.
	pub fn fractions(&self, canvas: [f32; 2]) -> [f32; 4] {
		let [x, y, width, height] = self.rect;
		[x / canvas[0], y / canvas[1], (x + width) / canvas[0], (y + height) / canvas[1]]
	}
}

/// A GuiObject's Size, Position and AnchorPoint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
	pub size: [f32; 4],
	pub position: [f32; 4],
	pub anchor: [f32; 2],
}

impl Placement {
	fn of(instance: &Instance) -> Self {
		// (a GuiObject's default Size is 100 x 100 pixels)
		Self { size: props::udim2(instance, "Size").unwrap_or([0.0, 100.0, 0.0, 100.0]), position: props::udim2(instance, "Position").unwrap_or([0.0; 4]), anchor: props::vec2(instance, "AnchorPoint", [0.0, 0.0]) }
	}

	/// Its rect (x, y, width, height) inside its parent's.
	fn layout(&self, parent: [f32; 4]) -> [f32; 4] {
		let [size_x, offset_x, size_y, offset_y] = self.size;
		let [position_x, position_offset_x, position_y, position_offset_y] = self.position;
		let (width, height) = (size_x * parent[2] + offset_x, size_y * parent[3] + offset_y);
		let x = parent[0] + position_x * parent[2] + position_offset_x - self.anchor[0] * width;
		let y = parent[1] + position_y * parent[3] + position_offset_y - self.anchor[1] * height;
		[x, y, width, height]
	}
}

impl Viewport {
	/// What the GUI draws over it, as content of its own with that content's hash; none over a window.
	pub fn over(&self) -> Option<&(Arc<Vec<u8>>, u64)> {
		match &self.kind {
			ViewportKind::Window => None,
			ViewportKind::Framed(framed) => framed.over.as_ref(),
			ViewportKind::Image(image) => image.over.as_ref(),
			ViewportKind::Shape(shape) => shape.over.as_ref(),
		}
	}

	/// The local files [`Viewport::over`] names.
	pub fn over_local_files(&self) -> &[PathBuf] {
		match &self.kind {
			ViewportKind::Window => &[],
			ViewportKind::Framed(framed) => &framed.over_local_files,
			ViewportKind::Image(image) => &image.over_local_files,
			ViewportKind::Shape(shape) => &shape.over_local_files,
		}
	}

	/// Whether what [`Viewport::over`] holds is text alone, on nothing ([`TextPanel::Clear`]).
	pub fn over_text(&self) -> bool {
		match &self.kind {
			ViewportKind::Window | ViewportKind::Framed(_) => false,
			ViewportKind::Image(image) => image.over_text,
			ViewportKind::Shape(shape) => shape.over_text,
		}
	}

	pub fn gradient(&self) -> Option<&Gradient> {
		match &self.kind {
			ViewportKind::Window => None,
			ViewportKind::Shape(shape) => shape.gradient.as_ref(),
			ViewportKind::Framed(framed) => framed.gradient.as_ref(),
			ViewportKind::Image(image) => image.gradient.as_ref(),
		}
	}

	/// Whether it draws a world: a ViewportFrame's, not an image or a shape.
	pub fn has_world(&self) -> bool {
		!matches!(self.kind, ViewportKind::Image(_) | ViewportKind::Shape(_))
	}

	/// Where its world is drawn when its GUI is laid out in `layout` (x, y, width, height in GUI pixels of the canvas: a
	/// ScreenGui's inset canvas within the view, else the whole canvas): where r-interface laid the frame out (`laid`, read with
	/// the GUI's image, render::guis), so that the world lies on the background r-interface drew for it. Without that (a GUI
	/// drawn without r-interface, a solid one, which holds no layout object; an r-interface that does not say), at its own
	/// Size, Position and AnchorPoint and its ancestors' ([`Viewport::placement`]).
	pub fn placed(&self, layout: [f32; 4], laid: Option<Laid>) -> Laid {
		laid.unwrap_or_else(|| Laid { rect: self.placement.iter().fold(layout, |rect, placement| placement.layout(rect)), scale: 1.0 })
	}

	/// [`Viewport::placed`] on a canvas of `canvas` GUI pixels laid out whole, in canvas fractions: left, top, right, bottom.
	pub fn rect(&self, canvas: [f32; 2], laid: Option<Laid>) -> [f32; 4] {
		self.placed([0.0, 0.0, canvas[0], canvas[1]], laid).fractions(canvas)
	}

	/// What the frames that hold it leave of the canvas for it, as [`Viewport::rect`], where the GUI is laid out in `layout`, with
	/// their edges on a grid of `grid` pixels a GUI pixel as any frame's; the whole of it and more when none cuts it.
	/// A Roblox client cuts with a soft edge: what a frame holds shows by the share of a pixel that lies in the frame, over what the
	/// frame's own background left there (0.751 client, scene board gui frame-clips-True: 0.53 and 0.77 of two edges' pixels, which
	/// the frame covers by 0.53 and 0.77).
	pub fn clip(&self, layout: [f32; 4], canvas: [f32; 2], grid: f32) -> [f32; 4] {
		self.clips.iter().fold([-1e6, -1e6, 1e6, 1e6], |[left, top, right, bottom], &depth| {
			let [x, y, width, height] = self.placement.iter().take(depth).fold(layout, |rect, placement| placement.layout(rect));
			let on = |edge: f32, side: f32| (edge * grid + 0.5).floor() / grid / side;
			[left.max(on(x, canvas[0])), top.max(on(y, canvas[1])), right.min(on(x + width, canvas[0])), bottom.min(on(y + height, canvas[1]))]
		})
	}

	/// Its corners' radius in canvas fractions (across, down) where it is `placed`, as r-interface rounds the background: the
	/// scale of the frame's shorter side plus the offset under its UIScale, at most half that side; zero without a UICorner.
	pub fn corner(&self, placed: Laid, canvas: [f32; 2]) -> [f32; 2] {
		let Some([scale, offset]) = self.corner_radius else {
			return [0.0, 0.0];
		};
		let [_, _, width, height] = placed.rect;
		let shortest = width.min(height).max(0.0);
		let radius = (scale * shortest + offset * placed.scale).clamp(0.0, shortest / 2.0);
		[radius / canvas[0].max(1e-6), radius / canvas[1].max(1e-6)]
	}
}

#[derive(Clone, Debug, PartialEq)]
pub enum GuiKind {
	Surface(SurfaceGui),
	Billboard(BillboardGui),
	Screen(ScreenGui),
	/// A Humanoid's name and health over its head ([`NameTag`]).
	NameTag(NameTag),
	/// Roblox's own GUI over a recording of play (top bar, player list, health bar: [`super::chrome`]), drawn over every
	/// ScreenGui; its content is the fixture r-interface runs to draw it.
	Chrome(super::chrome::Chrome),
}

/// A Humanoid's name, and its health bar, over its head as a Roblox client draws them (0.747,
/// fixtures/name-tags.luau; notes/render.md "Names over heads"): SourceSans in white with a dark edge, 24,
/// 18 or 12 pixels by the camera's distance, its line ending two pixels above a point 1.5 studs over the
/// head's centre, the bar under that point; over the finished image (no light, no post effect, nearer over
/// farther), fading out over the last tenth of its distance from the [`Viewer`], and not at all while a
/// part a ray can hit stands between the camera and the head.
#[derive(Clone, Debug, PartialEq)]
pub struct NameTag {
	/// Its head's centre.
	pub head: Vec3,
	/// Drawn within this distance (studs): its own NameDisplayDistance with DisplayDistanceType Subject,
	/// else the viewer's (without a [`Viewer`], a default Humanoid's 100).
	pub name_distance: f32,
	/// The bar within this distance (HealthDisplayDistance, as `name_distance`).
	pub health_distance: f32,
	/// DisplayDistanceType Subject: shown within its own distances, whatever the viewer's.
	pub subject: bool,
	/// The local player the scene was recorded for ([`viewer`]); `None`: no local player known (a
	/// model, a place, an older recording or a server's), and the camera stands in for one.
	pub viewer: Option<Arc<Viewer>>,
	/// The bar's share, Health / MaxHealth, when its HealthDisplayType shows one (AlwaysOn, or
	/// DisplayWhenDamaged below MaxHealth).
	pub health: Option<f32>,
	/// The model holding the Humanoid: its own parts never hide its name.
	pub model: Ref,
	/// Its canvas at each text size ([`NAME_SIZES`]), GUI pixels; the point over the head is its centre.
	pub canvases: [[f32; 2]; 3],
	/// What r-interface draws at each text size: the name, and (when `health` is some) the other [`TagPart`]s in their order.
	/// Each content and its FNV-1a.
	pub contents: Vec<(Arc<Vec<u8>>, u64)>,
	/// Its text and the colour it is drawn in: white, or a player's TeamColor while on a team ([`tag_team`]).
	pub text: String,
	pub color: [f32; 3],
	/// The parts a ray can hit (CanCollide or CanQuery) in the scene, shared by its name tags.
	pub occluders: Arc<Vec<Occluder>>,
	/// This humanoid's own NameOcclusion, which counts when the local player has no Humanoid
	pub occlusion: Occlusion,
}

/// The local player a client draws name tags for (a recording's `~Players`: a root Players holding the
/// Player, its Character a reference a playback sets over time; [`viewer`]). A client measures each
/// tag's distances from its character's Head, takes the viewer's NameDisplayDistance and
/// HealthDisplayDistance for DisplayDistanceType Viewer, hides names behind parts as its Humanoid's
/// NameOcclusion says ([`Occlusion`]), and never shows its character's own name (0.747,
/// fixtures/name-tags.luau "viewer"; notes/render.md "Names over heads").
#[derive(Clone, Debug, PartialEq)]
pub struct Viewer {
	/// Its character (`Ref::none()`: no character in the world).
	pub model: Ref,
	/// Its character's Head's centre; `None` (no character, or one without a Head): the client
	/// measures from the camera.
	pub head: Option<Vec3>,
	/// Its Humanoid's NameDisplayDistance and HealthDisplayDistance (a default Humanoid's 100 without one).
	pub name_distance: f32,
	pub health_distance: f32,
	/// Its Humanoid's NameOcclusion (OccludeAll, the default, without one).
	pub occlusion: Occlusion,
	/// Its team ([`Side`]).
	pub side: Side,
	/// The other players' characters in the world and their teams (a recording keeps every player since r-engine R1).
	pub others: Vec<(Ref, Side)>,
}

/// Which names a viewer's NameOcclusion hides behind a part a ray can hit (fixtures/name-tags.luau "viewer").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Occlusion {
	/// NoOcclusion: none.
	None,
	/// EnemyOcclusion: an enemy's character's ([`Side::enemies`]); a rig no player has stands on the Neutral side
	/// ([`Side::NOBODY`]): an enemy of a viewer on a team, not of a Neutral one.
	Enemies,
	/// OccludeAll: every name.
	All,
	/// The local player has no Humanoid: each humanoid's own NameOcclusion counts (Humanoid.NameOcclusion: "In cases where the
	/// LocalPlayer has no Humanoid associated with it, this property instead applies to the subject Humanoid")
	Subject,
}

impl Occlusion {
	/// A Humanoid's NameOcclusion (OccludeAll when it is not set)
	pub fn of(humanoid: &Instance) -> Occlusion {
		match props::enum_value(humanoid, "NameOcclusion", 2) {
			0 => Occlusion::None,
			1 => Occlusion::Enemies,
			_ => Occlusion::All,
		}
	}
}

/// A player's team as a client tells enemies and names' colours by: Neutral, else its TeamColor (a BrickColor number).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Side {
	pub neutral: bool,
	pub team_color: u16,
}

impl Side {
	/// A rig no player has: a 0.747 client hides its name under EnemyOcclusion from a viewer on a team (Bright red,
	/// Bright blue, or a TeamColor no Team has) and shows it to a Neutral one, as a Neutral player's.
	pub const NOBODY: Side = Side { neutral: true, team_color: 194 };

	/// Whether two players are enemies (a 0.747 client, the other player a second client that joined, and one made by a
	/// script alike): TeamColors that differ; or one Neutral and one not; not two Neutral ones, nor two of one TeamColor.
	/// The colours decide, not the Teams: two players whose TeamColors no Team has (Team nil, Neutral false) are enemies
	/// when the colours differ.
	pub fn enemies(self, other: Side) -> bool {
		self.neutral != other.neutral || (!self.neutral && self.team_color != other.team_color)
	}

	/// Its team's colour (0..1 components) in a name; none while Neutral.
	pub fn color(self) -> Option<[f32; 3]> {
		if self.neutral {
			return None;
		}
		let rgb = BrickColor::from_number(self.team_color)?.to_color3uint8();
		Some([rgb.r, rgb.g, rgb.b].map(|value| value as f32 / 255.0))
	}

	fn of(player: &Instance) -> Side {
		let team_color = match player.properties.get(&rbx_dom_weak::ustr("TeamColor")) {
			Some(Variant::BrickColor(color)) => *color as u16,
			Some(Variant::Int32(number)) => *number as u16,
			Some(Variant::Int64(number)) => *number as u16,
			// (a playback sets it as a number)
			Some(Variant::Float32(number)) => *number as u16,
			Some(Variant::Float64(number)) => *number as u16,
			_ => 194,
		};
		Side { neutral: props::bool(player, "Neutral", true), team_color }
	}
}

/// The Players under a root Players (a client's recording: its first the local one).
fn recorded_players(document: &Document) -> Vec<&Instance> {
	let dom = &document.dom;
	let players = dom.root().children().iter().copied().find(|&child| dom.get_by_ref(child).is_some_and(|instance| instance.class == "Players"));
	let children = players.and_then(|players| dom.get_by_ref(players)).map(|players| players.children().to_vec()).unwrap_or_default();
	children.into_iter().filter_map(|child| dom.get_by_ref(child)).filter(|instance| instance.class == "Player").collect()
}

/// The team of the player whose character `model` is.
fn player_side(document: &Document, model: Ref) -> Option<Side> {
	recorded_players(document).into_iter().find(|player| props::reference(player, "Character") == Some(model)).map(Side::of)
}

impl Viewer {
	/// Whether a wall may hide `model`'s name, `subject` being that humanoid's own NameOcclusion
	pub fn occludes_for(&self, model: Ref, subject: Occlusion) -> bool {
		let rule = if self.occlusion == Occlusion::Subject { subject } else { self.occlusion };
		match rule {
			Occlusion::None => false,
			Occlusion::All | Occlusion::Subject => true,
			Occlusion::Enemies => {
				let side = self.others.iter().find(|&&(character, _)| character == model).map_or(Side::NOBODY, |&(_, side)| side);
				side.enemies(self.side)
			}
		}
	}
}

/// The local player's viewer at the document's moment, if the document names one: the first Player in
/// a root Players (a client's recording keeps it as `~Players`), its Character if drawn in the world,
/// and the other Players' characters with their teams.
pub fn viewer(document: &Document) -> Option<Viewer> {
	let dom = &document.dom;
	let mut all = recorded_players(document).into_iter();
	let player = all.next()?;
	let character = props::reference(player, "Character").filter(|&model| beams::drawn(document, model));
	let holder = character.and_then(|model| dom.get_by_ref(model));
	let child = |test: &dyn Fn(&Instance) -> bool| holder.and_then(|holder| holder.children().iter().filter_map(|&child| dom.get_by_ref(child)).find(|child| test(child)));
	let head = child(&|child| child.name == "Head" && props::is_a(child, "BasePart")).and_then(|head| props::cframe(head, "CFrame")).map(|cframe| Vec3::from(cframe.translation));
	let humanoid = child(&|child| child.class == "Humanoid");
	// Enum.NameOcclusion: NoOcclusion 0, EnemyOcclusion 1, OccludeAll 2
	let (name_distance, health_distance, occlusion) = match humanoid {
		Some(humanoid) => (
			props::f32(humanoid, "NameDisplayDistance", 100.0),
			props::f32(humanoid, "HealthDisplayDistance", 100.0),
			Occlusion::of(humanoid),
		),
		None => (100.0, 100.0, Occlusion::Subject),
	};
	let others = all.filter_map(|other| Some((props::reference(other, "Character").filter(|&model| beams::drawn(document, model))?, Side::of(other)))).collect();
	Some(Viewer { model: character.unwrap_or_else(Ref::none), head, name_distance, health_distance, occlusion, side: Side::of(player), others })
}

/// What of a name tag a draw shows ([`NameTag::content`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagPart {
	Name,
	NameAndBar,
	/// The bar alone (a client shows it within HealthDisplayDistance when the name is past its own).
	Bar,
	/// The bar without the strip its health fills, and that strip: what a fading bar is drawn in, one over the other. A client
	/// fades each piece of the bar on its own, so the inside shows through the strip (automation/name-tags/world-name-tags/
	/// 20261220T082631Z, a bar 46 % there over a black wall: (128, 121, 13) where a yellow (250, 235, 0) strip faded with its bar
	/// reads 1 in blue).
	BarFrame,
	BarStrip,
}

impl TagPart {
	/// What a tag with a bar, or without, is made of, in the order its contents are kept ([`NameTag::contents`]).
	fn of(bar: bool) -> &'static [TagPart] {
		if bar { &[TagPart::Name, TagPart::NameAndBar, TagPart::Bar, TagPart::BarFrame, TagPart::BarStrip] } else { &[TagPart::Name] }
	}
}

/// A part a ray can hit, as a box (a ball as a sphere), and the character model it belongs to.
#[derive(Clone, Debug, PartialEq)]
pub struct Occluder {
	pub frame: Affine3A,
	pub half: Vec3,
	pub ball: bool,
	pub owner: Ref,
}

/// A name's text sizes (GUI pixels) nearer than 20 studs, than 50, and farther (the scene board's name-tags, a 0.751 client
/// at 1.5 pixels a GUI pixel: the larger size at 12 and 19 studs, the next at 21, 35 and 48, the smallest at 52 and 75; the
/// bar 153, 117 and 81 pixels wide, 4 times the size plus 6).
pub const NAME_SIZES: [f32; 3] = [24.0, 18.0, 12.0];

/// How far over the head's centre the name's point lies (studs; the board's name-tags: the bar on the client's own rows in
/// each scene with one, from 8 to 52 studs, level, from above and from the side, at scale 3 and on an R15 rig).
pub const NAME_RISE: f32 = 1.5;

impl NameTag {
	/// Its text size ([`NAME_SIZES`]) at a camera `distance` from its point over the head ([`NAME_RISE`]; the board's
	/// name-tags, seen from above: 24 with the head 20.6 studs off and the point 19.1).
	pub fn size(distance: f32) -> usize {
		if distance < 20.0 {
			0
		} else if distance < 50.0 {
			1
		} else {
			2
		}
	}

	/// Its opacity at `distance` from a [`Viewer`]'s Head, or from the camera when the viewer has no character or no local
	/// player is known, within `limit`: whole, then (limit - distance) / (0.1 · limit) (the board's name-tags, the local
	/// player without a character: at a limit of 100 the name's fill at 0.95, 0.8, 0.6, 0.4, 0.2 and 0.05 from 90.5 to 99.5
	/// studs from the camera, whole at 75, gone at 101). From a Viewer's Head the distance runs to the name's point [`NAME_RISE`]
	/// over the other head, not to the head: six rigs whose heads are 57 studs from the viewer's, ahead, beside, above and below
	/// it, show their bars at 0.40 to 0.60 of 60 studs' fade, each within 0.004 of it, where the distance to the head gives 0.5
	/// for all six (automation/name-tags/name-tag-fade/20261220T105722Z).
	pub fn fade(distance: f32, limit: f32) -> f32 {
		if limit <= 0.0 {
			return 0.0;
		}
		((limit - distance) / (0.1 * limit)).clamp(0.0, 1.0)
	}

	/// The name alone at text size `size` while it fades: its text at `opacity` and its edge at `opacity` twice over, as a
	/// TextLabel's is whose TextTransparency and TextStrokeTransparency both fade (the board's name-tags: the edge at 0.92,
	/// 0.68, 0.40, 0.18 and 0.04 of itself where the fill is at 0.95, 0.8, 0.6, 0.4 and 0.2).
	pub fn fading(&self, size: usize, opacity: f32) -> Option<(Arc<Vec<u8>>, u64)> {
		let bytes = name_content(&self.text, NAME_SIZES[size], TagPart::Name, 0.0, self.color, opacity).ok()?;
		let hash = fnv1a(&bytes);
		Some((Arc::new(bytes), hash))
	}

	/// What r-interface draws of `part` at text size `size`; none of a bar it does not have.
	pub fn content(&self, size: usize, part: TagPart) -> Option<&(Arc<Vec<u8>>, u64)> {
		let parts = TagPart::of(self.health.is_some());
		parts.iter().position(|&made| made == part).and_then(|at| self.contents.get(size * parts.len() + at))
	}

	/// Its name's and its health bar's opacity from a camera at `eye`, or why it is not drawn: never the
	/// local character's own; the others' distances from its Head (from the camera without one) to the
	/// name's point over theirs, a Viewer's limits its Humanoid's, the bar fading by its own limit and shown
	/// past the name's (fixtures/name-tags.luau "viewer"). With no local player known, the camera stands
	/// in for one with a default Humanoid's distances and NameOcclusion, the bar with the name.
	pub fn shown(&self, eye: Vec3) -> Result<(f32, f32), &'static str> {
		let (name, bar, occludes) = match self.viewer.as_deref() {
			None => {
				let distance = eye.distance(self.head);
				let name = Self::fade(distance, self.name_distance);
				let bar = if self.health.is_some() && Self::fade(distance, self.health_distance) > 0.0 { name } else { 0.0 };
				(name, bar, matches!(self.occlusion, Occlusion::All | Occlusion::Subject))
			}
			Some(viewer) => {
				if self.model == viewer.model {
					return Err("the local character's own");
				}
				let from = viewer.head.unwrap_or(eye).distance(self.head + Vec3::Y * NAME_RISE);
				let (name_limit, health_limit) = if self.subject { (self.name_distance, self.health_distance) } else { (viewer.name_distance, viewer.health_distance) };
				let bar = if self.health.is_some() { Self::fade(from, health_limit) } else { 0.0 };
				(Self::fade(from, name_limit), bar, viewer.occludes_for(self.model, self.occlusion))
			}
		};
		if name <= 0.0 && bar <= 0.0 {
			return Err("beyond NameDisplayDistance");
		}
		if occludes && self.hidden(eye) {
			return Err("hidden behind a part");
		}
		Ok((name, bar))
	}

	/// Whether a part a ray can hit (not its own model's) stands between `eye` and the head
	/// (fixtures/name-tags.luau: a board over the line to the head hides the name, one over the name
	/// alone does not; half transparent it still hides, CanCollide and CanQuery off it does not).
	pub fn hidden(&self, eye: Vec3) -> bool {
		let span = self.head - eye;
		let length = span.length();
		if length <= 1e-4 {
			return false;
		}
		let direction = span / length;
		self.occluders.iter().filter(|occluder| occluder.owner.is_none()).any(|occluder| {
			let inverse = occluder.frame.inverse();
			let origin = inverse.transform_point3(eye);
			let towards = inverse.transform_vector3(direction);
			let hit = if occluder.ball {
				let radius = occluder.half.min_element();
				let b = origin.dot(towards);
				let c = origin.length_squared() - radius * radius;
				let disc = b * b - c;
				(disc >= 0.0).then(|| -b - disc.sqrt())
			} else {
				let mut near = f32::NEG_INFINITY;
				let mut far = f32::INFINITY;
				let mut missed = false;
				for axis in 0..3 {
					if towards[axis].abs() < 1e-9 {
						missed |= origin[axis].abs() > occluder.half[axis];
						continue;
					}
					let (a, b) = ((-occluder.half[axis] - origin[axis]) / towards[axis], (occluder.half[axis] - origin[axis]) / towards[axis]);
					near = near.max(a.min(b));
					far = far.min(a.max(b));
				}
				(!missed && near <= far && far > 0.0).then_some(near.max(0.0))
			};
			hit.is_some_and(|at| at < length)
		})
	}
}

/// Health's colour on the bar (display values): green over 80 %, red under 10 %, between them Shepard's
/// inverse-square interpolation of red at 10 %, yellow at 50 % and green at 80 % (fixtures/name-tags.luau:
/// (36, 251, 102) at 75 %, (250, 235, 0) at 50 %, (242, 91, 5) at 25 %, (255, 28, 0) at 10 % and 0).
pub fn health_colour(share: f32) -> [f32; 3] {
	const POINTS: [(f32, [f32; 3]); 3] = [(0.1, [255.0, 28.0, 0.0]), (0.5, [250.0, 235.0, 0.0]), (0.8, [27.0, 252.0, 107.0])];
	if share < 0.1 {
		return POINTS[0].1;
	}
	if share > 0.8 {
		return POINTS[2].1;
	}
	let mut sum = [0.0f32; 3];
	let mut weights = 0.0;
	for (at, colour) in POINTS {
		let distance = share - at;
		if distance == 0.0 {
			return colour;
		}
		let weight = 1.0 / (distance * distance);
		for channel in 0..3 {
			sum[channel] += weight * colour[channel];
		}
		weights += weight;
	}
	sum.map(|value| value / weights)
}

/// A name tag's canvas at a text size: wide enough for the name, the point over the head at its centre, and a multiple of
/// 16 wide so that its middle stays on a whole pixel at scales in eighths (the board's name-tags: at 1.5 a client centres
/// the name on the point's own column).
fn name_canvas(name: &str, size: f32) -> [f32; 2] {
	let width = (size * (0.6 * name.chars().count() as f32 + 2.0)).max(4.0 * size + 16.0);
	[(width / 16.0).ceil() * 16.0, 2.0 * (2.0 * size + 10.0)]
}

/// The name's edge: a text stroke at half transparency (fixtures/name-tags.luau). In a 0.747 client one stroke copy
/// over a white wall reads 152 and two overlapping ones 100 (grey 49 at alpha 0.5: 152.0 and 100.5), the light edge
/// over black 114 and 171 (227 at 0.5: 113.5 and 170.3). A joined player's name at 24, 18 and 12 pixels, white and
/// in five TeamColors, before black, white and grey walls (54 cases, two sessions alike to the byte): every pixel of
/// the name within 2 of 255 (0.45, fitted on 18-pixel names before, left up to 12 where the edge meets a wall unlike it).
const NAME_STROKE_TRANSPARENCY: f32 = 0.5;
const NAME_STROKE_GREY: f32 = 49.0 / 255.0;

/// A name's edge: a dark grey one ([`NAME_STROKE_GREY`]), or a light one (227 of 255) under a dark text, its team's
/// colour: where R + 0.8 G + 0.3 B (0..1) is under 0.794. Weights and bound were fitted on the 128 colours of
/// BrickColor.palette in a 0.747 client and then told the edge of all 80 other BrickColors too; the client's own formula
/// is not known.
fn name_edge(color: [f32; 3]) -> f32 {
	if color[0] + 0.8 * color[1] + 0.3 * color[2] < 0.794 { NAME_EDGE_LIGHT } else { NAME_STROKE_GREY }
}

const NAME_EDGE_LIGHT: f32 = 227.0 / 255.0;

/// How far above the point over the head the name's line ends (GUI pixels): its baseline lands 6 / 5 / 4
/// pixels above the point at 24 / 18 / 12 (fixtures/name-tags.luau), the bar's top a pixel above it.
const NAME_LINE_GAP: i32 = 2;

/// What r-interface draws of a name tag at a text size: the name in SourceSans, white with a dark edge, its line
/// ending two pixels above the point over the head, and the health bar from there down (8 pixels: a
/// health-coloured rim with rounded ends, inside it grey 100 half see-through with opaque ends, the health's share of it
/// filled two pixels tall; the board's name-tags, the same at every size but its width, 4 x size + 6: the middle half of
/// the picture under it plus 50 by day, at night, in fog and under a ColorCorrectionEffect);
/// `part` says which of these, each on the same canvas; `share` is the health's share. The name is drawn at `opacity`
/// ([`NameTag::fading`]).
fn name_content(name: &str, size: f32, part: TagPart, share: f32, color: [f32; 3], opacity: f32) -> Result<Vec<u8>, rbx_binary::EncodeError> {
	use rbx_dom_weak::types::{Color3, Enum, Font, FontStyle, FontWeight, UDim, UDim2, Vector2};
	let canvas = name_canvas(name, size);
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	let edge = name_edge(color);
	let gui = dom.insert(root, InstanceBuilder::new("BillboardGui").with_name("NameTag").with_property("Size", UDim2::new(UDim::new(0.0, canvas[0] as i32), UDim::new(0.0, canvas[1] as i32))));
	let middle = (canvas[1] / 2.0) as i32;
	let text = matches!(part, TagPart::Name | TagPart::NameAndBar);
	let frame = matches!(part, TagPart::NameAndBar | TagPart::Bar | TagPart::BarFrame);
	let strip = matches!(part, TagPart::NameAndBar | TagPart::Bar | TagPart::BarStrip);
	if text {
		dom.insert(
			gui,
			InstanceBuilder::new("TextLabel")
				.with_name("Name")
				.with_property("AnchorPoint", Vector2::new(0.5, 1.0))
				.with_property("Position", UDim2::new(UDim::new(0.5, 0), UDim::new(0.0, middle - NAME_LINE_GAP)))
				.with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(0.0, (2.0 * size) as i32)))
				.with_property("BackgroundTransparency", 1.0f32)
				.with_property("Text", name.to_string())
				.with_property("FontFace", Font::new("rbxasset://fonts/families/SourceSansPro.json", FontWeight::Regular, FontStyle::Normal))
				.with_property("TextSize", size)
				.with_property("TextColor3", Color3::new(color[0], color[1], color[2]))
				.with_property("TextStrokeColor3", Color3::new(edge, edge, edge))
				.with_property("TextTransparency", 1.0 - opacity)
				.with_property("TextStrokeTransparency", 1.0 - (1.0 - NAME_STROKE_TRANSPARENCY) * opacity)
				// Enum.TextYAlignment.Bottom
				.with_property("TextYAlignment", Enum::from_u32(2)),
		);
	}
	if frame || strip {
		let width = (4.0 * size + 6.0) as i32;
		let left = canvas[0] as i32 / 2 - width / 2;
		let top = middle - 1;
		let colour = health_colour(share).map(|value| value / 255.0);
		let rim = Color3::new(colour[0], colour[1], colour[2]);
		let grey = Color3::new(100.0 / 255.0, 100.0 / 255.0, 100.0 / 255.0);
		// (x, y, width, height, colour) in the bar's pixels, drawn in this order
		let mut pieces = Vec::new();
		if frame {
			pieces.extend([(3, 0, width - 6, 1, rim), (3, 7, width - 6, 1, rim)]);
			for (x, inner) in [(0, 1), (width - 1, width - 3)] {
				pieces.extend([(x, 1, 1, 6, rim), (inner, 1, 2, 1, rim), (inner, 6, 2, 1, rim), (inner, 2, 2, 4, grey)]);
			}
		}
		// (the strip alone keeps the inside's place, clear)
		let inside = dom.insert(
			gui,
			InstanceBuilder::new("Frame")
				.with_name("Inside")
				.with_property("Position", UDim2::new(UDim::new(0.0, left + 3), UDim::new(0.0, top + 1)))
				.with_property("Size", UDim2::new(UDim::new(0.0, width - 6), UDim::new(0.0, 6)))
				.with_property("BackgroundColor3", grey)
				.with_property("BackgroundTransparency", if frame { 0.5f32 } else { 1.0 })
				.with_property("BorderSizePixel", 0i32)
				.with_property("ZIndex", 1i32),
		);
		// the share of the inside, not of whole GUI pixels (at 1.5 the client fills 130, 115, 43 and 14 pixels of 144 at 0.9,
		// 0.8, 0.3 and 0.1)
		if strip && share > 0.0 {
			dom.insert(
				inside,
				InstanceBuilder::new("Frame")
					.with_name("Filled")
					.with_property("Position", UDim2::new(UDim::new(0.0, 0), UDim::new(0.0, 2)))
					.with_property("Size", UDim2::new(UDim::new(share.min(1.0), 0), UDim::new(0.0, 2)))
					.with_property("BackgroundColor3", rim)
					.with_property("BorderSizePixel", 0i32)
					.with_property("ZIndex", 2i32),
			);
		}
		for (index, (x, y, w, h, colour)) in pieces.into_iter().enumerate() {
			dom.insert(
				gui,
				InstanceBuilder::new("Frame")
					.with_name(format!("Bar{index}"))
					.with_property("Position", UDim2::new(UDim::new(0.0, left + x), UDim::new(0.0, top + y)))
					.with_property("Size", UDim2::new(UDim::new(0.0, w), UDim::new(0.0, h)))
					.with_property("BackgroundColor3", colour)
					.with_property("BorderSizePixel", 0i32)
					.with_property("ZIndex", index as i32 + 1),
			);
		}
	}
	let mut bytes = Vec::new();
	rbx_binary::to_writer(&mut bytes, &dom, &[gui])?;
	Ok(bytes)
}

/// A name tag's contents ([`NameTag::contents`]) at each text size.
fn tag_contents(name: &str, share: Option<f32>, color: [f32; 3]) -> Result<Vec<(Arc<Vec<u8>>, u64)>, rbx_binary::EncodeError> {
	let mut contents = Vec::new();
	for size in NAME_SIZES {
		for &part in TagPart::of(share.is_some()) {
			let bytes = name_content(name, size, part, share.unwrap_or(0.0), color, 1.0)?;
			let hash = fnv1a(&bytes);
			contents.push((Arc::new(bytes), hash));
		}
	}
	Ok(contents)
}

/// Draws a player's name in its team's colour ([`Side::color`]): the tags of the scene's characters whose player the
/// document names, at the document's moment (the players' roots are read apart from the characters': the tags are
/// recoloured once extracted).
pub fn tag_team(document: &Document, gui: &mut Gui, warnings: &mut Vec<String>) {
	let GuiKind::NameTag(tag) = &mut gui.kind else {
		return;
	};
	let color = player_side(document, tag.model).and_then(Side::color).unwrap_or([1.0; 3]);
	if color == tag.color {
		return;
	}
	match tag_contents(&tag.text, tag.health, color) {
		Ok(contents) => {
			(gui.content, gui.base_content_hash) = contents[0].clone();
			gui.content_hash = gui.base_content_hash;
			tag.color = color;
			tag.contents = contents;
		}
		Err(error) => warnings.push(format!("{}: could not make its name tag in its team's colour: {error}", gui.path)),
	}
}

/// A Humanoid's name tag, as a client draws one over its head ([`NameTag`]), or `None` when it shows
/// none: DisplayDistanceType None, no Head part beside it, a model outside the world.
pub fn name_tag(document: &Document, referent: Ref, instance: &Instance, warnings: &mut Vec<String>) -> Option<Gui> {
	// Viewer 0, Subject 1, None 2
	let kind = props::enum_value(instance, "DisplayDistanceType", 0);
	if kind == 2 {
		return None;
	}
	let model = instance.parent();
	let holder = document.dom.get_by_ref(model)?;
	if !beams::drawn(document, model) {
		return None;
	}
	let head = holder.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).find(|child| child.name == "Head" && props::is_a(child, "BasePart"))?;
	let centre = Vec3::from(props::cframe(head, "CFrame")?.translation);
	// a Viewer is shown within the viewer's distances (a default Humanoid's without a local player;
	// render::guis takes the Viewer's own when the scene names one)
	let subject = kind == 1;
	let (name_distance, health_distance) = if subject { (props::f32(instance, "NameDisplayDistance", 100.0), props::f32(instance, "HealthDisplayDistance", 100.0)) } else { (100.0, 100.0) };
	let display = props::string(instance, "DisplayName").filter(|name| !name.is_empty()).unwrap_or_else(|| holder.name.to_string());
	let max_health = props::f32(instance, "MaxHealth", 100.0);
	// Health as the file keeps it (a place or model saved by Studio: Health_XML) or a playback sets it (Health): a
	// client's recording keeps the live Health (Health_XML the Health at its first frame, a set of Health where it
	// changes) since it keeps a root ~StarterGui (r-engine R1); an older one wrote the engine's default 0 whatever a script set,
	// and its Humanoids are drawn at full health
	let held = |name: &str| match instance.properties.get(&rbx_dom_weak::ustr(name)) {
		Some(Variant::Float32(value)) => Some(*value),
		Some(Variant::Float64(value)) => Some(*value as f32),
		_ => None,
	};
	let live = !document.play || super::chrome::keeps_live_health(document);
	let health = if live { held("Health").or_else(|| held("Health_XML")).unwrap_or(max_health) } else { max_health };
	// DisplayWhenDamaged 0, AlwaysOn 1, AlwaysOff 2
	let shown = match props::enum_value(instance, "HealthDisplayType", 0) {
		1 => true,
		2 => false,
		_ => health < max_health,
	};
	let share = shown.then(|| if max_health > 0.0 { (health / max_health).clamp(0.0, 1.0) } else { 0.0 });
	let path = document.path_of(referent);
	// (white; its team's colour once it is known whose it is: [`tag_team`])
	let color = [1.0; 3];
	let contents = match tag_contents(&display, share, color) {
		Ok(contents) => contents,
		Err(error) => {
			warnings.push(format!("{path}: could not make its name tag (not drawn): {error}"));
			return None;
		}
	};
	let canvases = NAME_SIZES.map(|size| name_canvas(&display, size));
	let (content, hash) = contents[0].clone();
	let tag = NameTag { head: centre, name_distance, health_distance, subject, viewer: None, health: share, model, canvases, contents, text: display.clone(), color, occluders: Arc::new(Vec::new()), occlusion: Occlusion::of(instance) };
	Some(own_gui(path, referent, GuiKind::NameTag(tag), content, hash))
}

/// Roblox's own GUI as a GUI the view draws over every other ([`GuiKind::Chrome`]): its content what it shows
/// ([`super::chrome::Chrome::picture`]).
pub fn chrome(chrome: super::chrome::Chrome) -> Gui {
	let content = chrome.picture().into_bytes();
	let hash = fnv1a(&content);
	own_gui("CoreGui".into(), Ref::none(), GuiKind::Chrome(chrome), Arc::new(content), hash)
}

/// A GUI with no GUI instance behind it ([`name_tag`], [`chrome`]): its content over everything, plain.
fn own_gui(path: String, referent: Ref, kind: GuiKind, content: Arc<Vec<u8>>, hash: u64) -> Gui {
	Gui {
		path,
		referent,
		kind,
		content,
		dom: None,
		base_content_hash: hash,
		content_hash: hash,
		local_files: Vec::new(),
		light_influence: 0.0,
		brightness: 1.0,
		always_on_top: true,
		max_distance: 0.0,
		clips: true,
		z_index_behavior: 1,
		viewports: Vec::new(),
		solid: None,
		scale_invariant: false,
		text: None,
		text_stroke: None,
		under: 0,
	}
}

/// The parts a ray can hit at and under `roots` (CanCollide, or CanQuery), for the scene's name tags
/// ([`NameTag::occluders`]), each with the Humanoid's model it belongs to (none: `Ref::none()`).
/// Whether a part can hide the names over humanoids. characters/name-health-display: "Occlusion does not occur if the
/// occluding object's Transparency is higher than 0.99."
pub(crate) fn hides_names(instance: &Instance) -> bool {
	props::is_a(instance, "BasePart")
		&& instance.class != "Terrain"
		&& (props::bool(instance, "CanCollide", true) || props::bool(instance, "CanQuery", true))
		&& props::f32(instance, "Transparency", 0.0) <= 0.99
}

/// What `instance` hides names as, a part that can ([`hides_names`]); `owner`: the Humanoid's model it belongs to.
pub(crate) fn occluder(instance: &Instance, owner: impl FnOnce() -> Ref) -> Option<Occluder> {
	if !hides_names(instance) {
		return None;
	}
	let frame = props::cframe(instance, "CFrame")?;
	let size = props::vec3(instance, "Size", Vec3::new(4.0, 1.0, 2.0)).abs();
	// Enum.PartType.Ball 0
	let ball = instance.class == "Part" && props::enum_value(instance, "Shape", 1) == 0;
	Some(Occluder { frame, half: size * 0.5, ball, owner: owner() })
}

pub fn occluders(document: &Document, roots: &[Ref]) -> Vec<Occluder> {
	let mut found = Vec::new();
	let mut stack: Vec<(Ref, Ref)> = roots.iter().map(|&root| (root, Ref::none())).collect();
	while let Some((referent, owner)) = stack.pop() {
		let Some(instance) = document.dom.get_by_ref(referent) else {
			continue;
		};
		let owner = if instance.class == "Model" && instance.children().iter().any(|&child| document.dom.get_by_ref(child).is_some_and(|child| child.class == "Humanoid")) { referent } else { owner };
		found.extend(occluder(instance, || owner));
		stack.extend(instance.children().iter().map(|&child| (child, owner)));
	}
	found
}

/// A ScreenGui of a PlayerGui: drawn over the finished image, post effects included, at the view's
/// size (notes/render.md "ScreenGuis").
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenGui {
	pub display_order: i32,
	/// The part of the view its canvas covers (ScreenInsets).
	pub area: ScreenArea,
}

/// The part of the view a ScreenGui's canvas covers, by its ScreenInsets (a Roblox client, 0.747 and
/// 0.748: fixtures/screen-guis.luau "screen", AbsolutePosition and AbsoluteSize read in the client). The
/// canvas is where the GUI is laid out; what lies outside it still draws, over the whole view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenArea {
	/// None and DeviceSafeInsets (IgnoreGuiInset on): the whole view (a desktop has no device insets).
	Whole,
	/// CoreUISafeInsets (IgnoreGuiInset off, the default): below the top bar.
	BelowTopBar,
	/// TopbarSafeInsets: inside the top bar's free band (GuiService.TopbarInset), right of Roblox's buttons.
	TopBar,
}

/// The top bar's height in GUI pixels a ScreenGui below it leaves free: GuiService:GetGuiInset() in a
/// running game (58 in a Studio 0.751 play test, chat on or off, and a ScreenGui of CoreUISafeInsets 1,022 of 1,080 tall
/// from 0, one of None or DeviceSafeInsets all of it from -58: automation/parity/topbar_inset 2026-12-18-210718,
/// play_gui_inset_button 2026-12-18-061516), 0 in Studio's edit viewport
/// (screen-gui-inset: GetGuiInset 0, 0 and a frame at (0, 0) drawn at the top edge).
pub fn top_bar_inset(play: bool) -> f32 {
	if play { 58.0 } else { 0.0 }
}

/// Where the top bar's free band starts across, in GUI pixels: GuiService.TopbarInset's left edge, the
/// right edge of Roblox's menu button and Unibar. A Studio 0.751 play test (automation/parity/topbar_inset
/// 2026-12-18-210718, two sessions) reads TopbarInset (164, 0) to (the view's width, 58): the menu button
/// 44 wide at 16, the Unibar 96 wide at 68 holding the menu and chat buttons. With chat turned off
/// (SetCoreGuiEnabled Chat or All false) the Unibar holds one button and the band starts at 120; a
/// recording does not say so, and the default is taken. 0 in Studio's edit viewport, which has no top bar.
pub fn top_bar_buttons_end(play: bool) -> f32 {
	if play { 164.0 } else { 0.0 }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceGui {
	/// The part the canvas lies on: its CFrame and size (the canvas covers a face of its box, whatever
	/// the part's shape; gui-surface-basics: shapes).
	pub cframe: Affine3A,
	pub size: Vec3,
	/// `Enum.NormalId`.
	pub face: u32,
	/// Canvas size in GUI pixels: CanvasSize, or the face's size times PixelsPerStud.
	pub canvas: [f32; 2],
	pub z_offset: f32,
}

impl SurfaceGui {
	/// The face's width and height in studs (along the canvas's right and down).
	pub fn face_size(&self) -> [f32; 2] {
		face_size(self.size, self.face)
	}

	/// World position of a canvas point (fractions of the canvas, 0..1 right and down).
	pub fn point(&self, u: f32, v: f32) -> Vec3 {
		let face = self.face.min(5) as usize;
		let [width, height] = self.face_size();
		let center = FACE_NORMAL[face] * (self.size.abs().dot(FACE_NORMAL[face].abs()) * 0.5);
		let local = center + FACE_RIGHT[face] * (u - 0.5) * width + FACE_DOWN[face] * (v - 0.5) * height;
		self.cframe.transform_point3(local)
	}

	pub fn normal(&self) -> Vec3 {
		self.cframe.transform_vector3(FACE_NORMAL[self.face.min(5) as usize]).normalize_or_zero()
	}
}

fn face_size(size: Vec3, face: u32) -> [f32; 2] {
	let face = face.min(5) as usize;
	[size.abs().dot(FACE_RIGHT[face].abs()), size.abs().dot(FACE_DOWN[face].abs())]
}

#[derive(Clone, Debug, PartialEq)]
pub struct BillboardGui {
	/// World position of the adornee: a part's centre, an attachment, a model's box's centre (`model_box`).
	pub anchor: Vec3,
	/// The adornee's box as three half axes in world space: its own axes (a part's, a model's box's) times half
	/// its size; zero for attachments (the ExtentsOffset unit, [`BillboardGui::offset`]).
	pub half_axes: [Vec3; 3],
	/// `Size`: x studs, x pixels, y studs, y pixels.
	pub size: [f32; 4],
	/// `SizeOffset`: the billboard moves by these fractions of its size, right and up.
	pub size_offset: [f32; 2],
	/// `StudsOffset`: in the camera's axes (x right, y up, z towards the camera), studs.
	pub camera_offset: Vec3,
	/// `ExtentsOffset`: in the camera's axes, in units of the adornee's box along each ([`BillboardGui::offset`]).
	pub extents_offset: Vec3,
	/// StudsOffsetWorldSpace plus ExtentsOffsetWorldSpace times the box's half size, both in the adornee's own
	/// axes, turned into the world's (studs).
	pub world_offset: Vec3,
}

impl BillboardGui {
	/// Its offset in studs along the camera's axes: StudsOffset, plus ExtentsOffset times how far the adornee's
	/// box reaches along each axis from its centre (the sum of its half axes' lengths along it). A Roblox 0.747
	/// client places a 10 x 1 x 4 part's billboard so: ExtentsOffset (1, 0, 0) 2 studs right when the camera
	/// looks down the part's x axis, (0, 1, 0) 2.57 studs up with the camera 25 degrees down that axis and 4.15
	/// at 50, (0, 0, 1) 5 studs nearer, the part turned about either axis too (30 billboards, within 1.3 px of
	/// this; half the world box, as r-object used, missed by up to 47 px).
	pub fn offset(&self, right: Vec3, up: Vec3, back: Vec3) -> Vec3 {
		let reach = |axis: Vec3| self.half_axes.iter().map(|half| axis.dot(*half).abs()).sum::<f32>();
		self.camera_offset + self.extents_offset * Vec3::new(reach(right), reach(up), reach(back))
	}
}

pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
	fnv1a_extend(0xcbf29ce484222325u64, bytes)
}

fn fnv1a_extend(mut hash: u64, bytes: &[u8]) -> u64 {
	for &byte in bytes {
		hash ^= byte as u64;
		hash = hash.wrapping_mul(0x100000001b3);
	}
	hash
}

/// If `uri` names a local file (`file://` or a local filesystem path, with optional `#fragment`),
/// returns that file's path.
pub(crate) fn local_file_from_uri(uri: &str) -> Option<PathBuf> {
	let base = uri.trim().split('#').next().unwrap_or("").trim();
	if base.is_empty()
		|| base.starts_with("rbxassetid://")
		|| base.starts_with("rbxasset://")
		|| base.starts_with("http://")
		|| base.starts_with("https://")
	{
		return None;
	}
	match r_object_assets::ContentId::parse(base) {
		Ok(r_object_assets::ContentId::File(path)) => Some(path),
		_ => None,
	}
}

/// Local face files referenced by a local FontFace `.json` (`{"faces":[{"assetId":"..."}]}`).
fn collect_font_json_files(json_path: &Path, out: &mut Vec<PathBuf>) {
	if !json_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")) {
		return;
	}
	let Ok(meta) = std::fs::metadata(json_path) else {
		return;
	};
	if !meta.is_file() || meta.len() > 256 * 1024 {
		return;
	}
	let Ok(bytes) = std::fs::read(json_path) else {
		return;
	};
	let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
		return;
	};
	let parent = json_path.parent();
	for face in value["faces"].as_array().into_iter().flatten() {
		let Some(asset_id) = face["assetId"].as_str() else {
			continue;
		};
		if let Some(path) = local_file_from_uri(asset_id) {
			let resolved = if path.is_relative() {
				parent.map(|dir| dir.join(&path)).unwrap_or(path)
			} else {
				path
			};
			out.push(resolved);
		} else if !asset_id.contains("://")
			&& let Some(dir) = parent
		{
			let candidate = dir.join(asset_id.trim());
			if candidate.is_file() {
				out.push(candidate);
			}
		}
	}
}

/// Adds the local files a property's `value` names to `files`.
fn push_local_files(value: &Variant, files: &mut Vec<PathBuf>) {
	match value {
		Variant::Content(content) => {
			if let ContentType::Uri(uri) = content.value() {
				files.extend(local_file_from_uri(uri));
			}
		}
		Variant::ContentId(id) => files.extend(local_file_from_uri(id.as_str())),
		Variant::Font(font) => {
			for uri in std::iter::once(font.family.as_str()).chain(font.cached_face_id.as_deref()) {
				if let Some(path) = local_file_from_uri(uri) {
					collect_font_json_files(&path, files);
					files.push(path);
				}
			}
		}
		_ => {}
	}
}

/// Walks an already-pruned GUI DOM subtree and returns every local file path referenced by any
/// `Content`, `ContentId`, or `Font` property (images, sprite sheets, local fonts), sorted and
/// deduplicated.
fn collect_local_files(dom: &WeakDom, root: Ref) -> Vec<PathBuf> {
	let mut files = Vec::new();
	let mut stack = vec![root];
	while let Some(current) = stack.pop() {
		let Some(instance) = dom.get_by_ref(current) else {
			continue;
		};
		for value in instance.properties.values() {
			push_local_files(value, &mut files);
		}
		stack.extend(instance.children().iter().copied());
	}
	files.sort();
	files.dedup();
	files
}

/// Folds live [`r_object_assets::FileSnapshot`] stamps for every path in `local_files` into `base_hash`,
/// returning the stamped hash and the snapshots captured for verification before caching r-interface's output.
/// When `local_files` is empty, returns `(base_hash, Vec::new())` without touching the filesystem.
pub fn stamp_gui_hash(base_hash: u64, local_files: &[PathBuf]) -> (u64, Vec<(PathBuf, Option<r_object_assets::FileSnapshot>)>) {
	if local_files.is_empty() {
		return (base_hash, Vec::new());
	}
	let mut hash = fnv1a_extend(base_hash, b"\0gui-local-stamps\0");
	let mut snaps = Vec::with_capacity(local_files.len());
	for path in local_files {
		hash = fnv1a_extend(hash, path.to_string_lossy().as_bytes());
		hash = fnv1a_extend(hash, &[0xff]);
		match r_object_assets::FileStamp::snapshot_file(path) {
			Some(snap) => {
				hash = fnv1a_extend(hash, snap.stamp.key_suffix().as_bytes());
				hash = fnv1a_extend(hash, &[0]);
				snaps.push((path.clone(), Some(snap)));
			}
			None => {
				hash = fnv1a_extend(hash, b"missing\0");
				snaps.push((path.clone(), None));
			}
		}
	}
	(hash, snaps)
}

/// Whether an instance is part of a GUI's 2D content (a GUI object, a UI component, a LayerCollector),
/// not of a ViewportFrame's world.
fn is_gui(instance: &Instance) -> bool {
	props::class_is_a(instance.class.as_str(), "GuiBase") || props::class_is_a(instance.class.as_str(), "UIComponent")
}

fn fills_parent(inst: &Instance) -> bool {
	props::udim2(inst, "Size") == Some([1.0, 0.0, 1.0, 0.0])
		&& props::udim2(inst, "Position").unwrap_or([0.0; 4]) == [0.0; 4]
		&& props::vec2(inst, "AnchorPoint", [0.0, 0.0]) == [0.0, 0.0]
		&& props::f32(inst, "Rotation", 0.0) == 0.0
		&& props::i32(inst, "BorderSizePixel", 1) == 0
		&& props::enum_value(inst, "Style", 0) == 0
		&& props::enum_value(inst, "AutomaticSize", 0) == 0
}

/// What a SurfaceGui's text lies on, when it shows nothing else ([`TextPanel`]). On a flat background, filtering the
/// composed colour is the same as filtering the letter over that colour. None as soon as anything else could have an
/// edge inside the canvas.
fn text_panel(dom: &WeakDom, root: Ref) -> Option<TextPanel> {
	let (mut solid, mut text) = (false, false);
	for inst in dom.descendants_of(root) {
		if inst.referent() == root {
			continue;
		}
		let letters = |id: Ref| dom.get_by_ref(id).is_some_and(|parent| parent.class == "TextLabel");
		match inst.class.as_str() {
			// (a TextLabel's UIStroke in its Contextual mode outlines the letters, and is a letter texture as they are)
			"UIStroke" if letters(inst.parent()) && props::enum_value(inst, "ApplyStrokeMode", 0) == 0 => {}
			"UIStroke" if !props::bool(inst, "Enabled", true) => {}
			// (what only places the others)
			"Folder" | "UIListLayout" | "UIGridLayout" | "UITableLayout" | "UIFlexItem" | "UIPadding" | "UIScale" | "UISizeConstraint" | "UITextSizeConstraint" | "UIAspectRatioConstraint" => {}
			_ if !props::bool(inst, "Visible", true) => return None,
			"Frame" if props::f32(inst, "BackgroundTransparency", 0.0) == 0.0 && fills_parent(inst) && props::enum_value(inst, "SizeConstraint", 0) == 0 => solid = true,
			"TextLabel" if props::f32(inst, "BackgroundTransparency", 0.0) == 1.0 => text = true,
			// (a clear frame draws nothing: an image or a shape drawn apart leaves one, [`picture_out`], [`shape_out`]. One that
			// clips or turns what it holds has an edge, or turns the letters)
			"Frame"
				if props::f32(inst, "BackgroundTransparency", 0.0) >= 1.0
					&& (inst.children().is_empty() || !props::bool(inst, "ClipsDescendants", false) && props::f32(inst, "Rotation", 0.0) == 0.0) => {}
			_ => return None,
		}
	}
	text.then_some(if solid { TextPanel::Solid } else { TextPanel::Clear })
}

/// Inspects a stripped 2D GUI subtree (`subtree_gui_only`, where ViewportFrames are plain Frames
/// without their 3D worlds) for two exact fast paths:
/// 1. `solid`: the entire canvas is guaranteed to rasterise to one uniform straight-alpha RGBA
///    colour (either fully transparent `[0,0,0,0]` or a single full-canvas solid `Frame`).
/// 2. `scale_invariant`: every visible descendant is a pure scale-sized, non-rotated `Frame` or
///    `ImageLabel` with no pixel offsets, borders, strokes, text or layout modifiers.
fn analyze_gui_2d(dom: &WeakDom, root: Ref, allow_solid_fill: bool, allow_scale_invariant: bool) -> (Option<[u8; 4]>, bool) {
	fn has_ui_component(dom: &WeakDom, id: Ref) -> bool {
		dom.get_by_ref(id)
			.is_some_and(|inst| inst.children().iter().any(|&c| dom.get_by_ref(c).is_some_and(|ci| props::class_is_a(ci.class.as_str(), "UIComponent"))))
	}
	// Collect all visible GuiObjects in the subtree (skipping branches with Visible == false).
	let mut visible = Vec::new();
	let mut stack = Vec::new();
	if let Some(root_inst) = dom.get_by_ref(root) {
		stack.extend(root_inst.children().iter().copied());
	}
	let mut root_has_component = false;
	while let Some(id) = stack.pop() {
		let Some(inst) = dom.get_by_ref(id) else {
			continue;
		};
		if props::class_is_a(inst.class.as_str(), "UIComponent") {
			root_has_component = true;
			continue;
		}
		if props::class_is_a(inst.class.as_str(), "GuiObject") {
			if !props::bool(inst, "Visible", true) {
				continue;
			}
			visible.push(id);
			stack.extend(inst.children().iter().copied());
		} else if inst.class == "Folder" {
			stack.extend(inst.children().iter().copied());
		}
	}
	if root_has_component {
		return (None, false);
	}
	// Check if every visible GuiObject draws nothing at all (transparent plain Frame, no border/stroke), and is placed by its
	// Size, Position and AnchorPoint alone (no AutomaticSize, no SizeConstraint), as a ViewportFrame's world is without
	// r-interface (scene::guis::Viewport::placed)
	let all_transparent = visible.iter().all(|&id| {
		let Some(inst) = dom.get_by_ref(id) else {
			return false;
		};
		inst.class == "Frame"
			&& props::f32(inst, "BackgroundTransparency", 0.0) >= 1.0
			&& props::enum_value(inst, "AutomaticSize", 0) == 0
			&& props::enum_value(inst, "SizeConstraint", 0) == 0
			&& !has_ui_component(dom, id)
	});
	if all_transparent {
		return (Some([0, 0, 0, 0]), false);
	}
	// Check for a single full-canvas solid-fill Frame (e.g. fullscreen fade Transition.LOADING).
	if allow_solid_fill && visible.len() == 1 && let Some(inst) = dom.get_by_ref(visible[0]) {
		let bg_t = props::f32(inst, "BackgroundTransparency", 0.0);
		if inst.class == "Frame" && (0.0..1.0).contains(&bg_t) && fills_parent(inst) && !has_ui_component(dom, visible[0]) {
			let c = props::color(inst, "BackgroundColor3", glam::Vec3::new(163.0 / 255.0, 162.0 / 255.0, 165.0 / 255.0));
			let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
			return (Some([byte(c.x), byte(c.y), byte(c.z), byte(1.0 - bg_t)]), false);
		}
	}
	// Check if a clipping BillboardGui is pure scale-only (Frame / Stretch ImageLabel, zero pixel offsets).
	let scale_invariant = allow_scale_invariant
		&& !visible.is_empty()
		&& visible.iter().all(|&id| {
			let Some(inst) = dom.get_by_ref(id) else {
				return false;
			};
			if !matches!(inst.class.as_str(), "Frame" | "ImageLabel") {
				return false;
			}
			let size = props::udim2(inst, "Size").unwrap_or([0.0, 100.0, 0.0, 100.0]);
			let pos = props::udim2(inst, "Position").unwrap_or([0.0; 4]);
			let rot = props::f32(inst, "Rotation", 0.0);
			let border = props::i32(inst, "BorderSizePixel", 1);
			let bg_t = props::f32(inst, "BackgroundTransparency", 0.0);
			let auto_size = props::enum_value(inst, "AutomaticSize", 0);
			let size_constraint = props::enum_value(inst, "SizeConstraint", 0);
			let scale_type_ok = inst.class != "ImageLabel" || props::enum_value(inst, "ScaleType", 0) == 0;
			let border_ok = border == 0 || bg_t >= 1.0;
			size[1] == 0.0
				&& size[3] == 0.0
				&& pos[1] == 0.0
				&& pos[3] == 0.0
				&& rot == 0.0
				&& border_ok
				&& auto_size == 0
				&& size_constraint == 0
				&& scale_type_ok
				&& !has_ui_component(dom, id)
		});
	(None, scale_invariant)
}

/// Incremental in-place property patch state for a plain direct-DOM world GUI (`SurfaceGui` or
/// `BillboardGui` with no `ViewportFrame`s, no local files, no nested `LayerCollector`/3D nodes,
/// and `solid.is_none()`). Lets `KeptWalk` patch changed descendant properties directly in `GuiDom`
/// and recompute the exact FNV-1a `base_content_hash` from the earliest dirty DFS node without
/// cloning `WeakDom` or running `replace()`.
pub(crate) struct GuiPatchCache {
	/// Maps each original document descendant `Ref` to `(cloned_ref_in_gui_dom, dfs_order_index)`.
	pub doc_to_order: std::collections::HashMap<Ref, (Ref, usize), foldhash::fast::RandomState>,
	/// Cloned `Ref`s in canonical DFS order.
	order: Vec<Ref>,
	/// DFS ordinals (1-based) for internal `Variant::Ref` / `ContentType::Object` hashing.
	ordinals: std::collections::HashMap<Ref, u32, foldhash::fast::RandomState>,
	/// Running FNV-1a hash state immediately BEFORE hashing `order[i]`.
	prefix_hashes: Vec<u64>,
	allow_solid_fill: bool,
	allow_scale_invariant: bool,
	allow_text: bool,
}

#[inline]
fn is_patch_unsafe_variant(val: &Variant) -> bool {
	matches!(val, Variant::Ref(_) | Variant::Content(_) | Variant::ContentId(_) | Variant::Font(_))
}

#[inline]
fn prop_affects_analyze_2d(name: &str) -> bool {
	matches!(
		name,
		"Visible"
			| "BackgroundTransparency"
			| "BackgroundColor3"
			| "Size"
			| "Position"
			| "AnchorPoint"
			| "Rotation"
			| "BorderSizePixel"
			| "Style"
			| "AutomaticSize"
			| "SizeConstraint"
			| "ScaleType"
			| "ApplyStrokeMode"
	)
}

#[inline]
fn hash_f32_gui(h: u64, v: f32) -> u64 {
	let bits = if v == 0.0 { 0u32 } else { v.to_bits() };
	fnv1a_extend(h, &bits.to_le_bytes())
}

#[inline]
fn hash_f64_gui(h: u64, v: f64) -> u64 {
	let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
	fnv1a_extend(h, &bits.to_le_bytes())
}

#[inline]
fn hash_str_gui(h: u64, s: &str) -> u64 {
	let h = fnv1a_extend(h, &(s.len() as u32).to_le_bytes());
	fnv1a_extend(h, s.as_bytes())
}

/// Canonical per-instance FNV-1a step shared by [`hash_gui_dom_full`] and
/// [`GuiPatchCache::patch_props`] so incremental hashes are guaranteed bit-identical.
#[allow(clippy::too_many_arguments)]
fn hash_gui_node<'a>(
	mut h: u64,
	inst: &'a Instance,
	ordinals: &std::collections::HashMap<Ref, u32, foldhash::fast::RandomState>,
	props_buf: &mut Vec<(&'a str, &'a Variant)>,
	fmt_buf: &mut String,
	mut local_files: Option<&mut Vec<PathBuf>>,
) -> u64 {
	use std::fmt::Write as _;

	h = hash_str_gui(h, inst.class.as_str());
	h = hash_str_gui(h, inst.name.as_str());
	h = fnv1a_extend(h, &(inst.children().len() as u32).to_le_bytes());
	props_buf.clear();
	props_buf.extend(inst.properties.iter().map(|(k, v)| (k.as_str(), v)));
	props_buf.sort_unstable_by(|a, b| a.0.cmp(b.0));
	h = fnv1a_extend(h, &(props_buf.len() as u32).to_le_bytes());
	for &(k, val) in props_buf.iter() {
		h = hash_str_gui(h, k);
		if let Some(files) = local_files.as_deref_mut() {
			push_local_files(val, files);
		}
		match val {
			Variant::Bool(b) => {
				h = fnv1a_extend(h, &[1, u8::from(*b)]);
			}
			Variant::Int32(n) => {
				h = fnv1a_extend(h, &[2]);
				h = fnv1a_extend(h, &n.to_le_bytes());
			}
			Variant::Int64(n) => {
				h = fnv1a_extend(h, &[3]);
				h = fnv1a_extend(h, &n.to_le_bytes());
			}
			Variant::Float32(v) => {
				h = fnv1a_extend(h, &[4]);
				h = hash_f32_gui(h, *v);
			}
			Variant::Float64(v) => {
				h = fnv1a_extend(h, &[5]);
				h = hash_f64_gui(h, *v);
			}
			Variant::String(s) => {
				h = fnv1a_extend(h, &[6]);
				h = hash_str_gui(h, s.as_str());
			}
			Variant::ContentId(c) => {
				h = fnv1a_extend(h, &[7]);
				h = hash_str_gui(h, c.as_str());
			}
			Variant::Content(c) => {
				h = fnv1a_extend(h, &[8]);
				match c.value() {
					ContentType::None => h = fnv1a_extend(h, &[0]),
					ContentType::Uri(u) => {
						h = fnv1a_extend(h, &[1]);
						h = hash_str_gui(h, u);
					}
					ContentType::Object(r) => {
						h = fnv1a_extend(h, &[2]);
						let ord = ordinals.get(r).copied().unwrap_or(0);
						h = fnv1a_extend(h, &ord.to_le_bytes());
					}
					other => {
						fmt_buf.clear();
						let _ = write!(fmt_buf, "{other:?}");
						h = fnv1a_extend(h, &[3]);
						h = hash_str_gui(h, fmt_buf);
					}
				}
			}
			Variant::Enum(e) => {
				h = fnv1a_extend(h, &[9]);
				h = fnv1a_extend(h, &e.to_u32().to_le_bytes());
			}
			Variant::UDim(u) => {
				h = fnv1a_extend(h, &[10]);
				h = hash_f32_gui(h, u.scale);
				h = fnv1a_extend(h, &u.offset.to_le_bytes());
			}
			Variant::UDim2(u) => {
				h = fnv1a_extend(h, &[11]);
				h = hash_f32_gui(h, u.x.scale);
				h = fnv1a_extend(h, &u.x.offset.to_le_bytes());
				h = hash_f32_gui(h, u.y.scale);
				h = fnv1a_extend(h, &u.y.offset.to_le_bytes());
			}
			Variant::Vector2(v) => {
				h = fnv1a_extend(h, &[12]);
				h = hash_f32_gui(h, v.x);
				h = hash_f32_gui(h, v.y);
			}
			Variant::Vector3(v) => {
				h = fnv1a_extend(h, &[13]);
				h = hash_f32_gui(h, v.x);
				h = hash_f32_gui(h, v.y);
				h = hash_f32_gui(h, v.z);
			}
			Variant::Color3(c) => {
				h = fnv1a_extend(h, &[14]);
				h = hash_f32_gui(h, c.r);
				h = hash_f32_gui(h, c.g);
				h = hash_f32_gui(h, c.b);
			}
			Variant::Color3uint8(c) => {
				h = fnv1a_extend(h, &[15, c.r, c.g, c.b]);
			}
			Variant::Rect(r) => {
				h = fnv1a_extend(h, &[16]);
				h = hash_f32_gui(h, r.min.x);
				h = hash_f32_gui(h, r.min.y);
				h = hash_f32_gui(h, r.max.x);
				h = hash_f32_gui(h, r.max.y);
			}
			Variant::Font(f) => {
				h = fnv1a_extend(h, &[17]);
				h = hash_str_gui(h, &f.family);
				h = fnv1a_extend(h, &(f.weight.as_u16()).to_le_bytes());
				h = fnv1a_extend(h, &[f.style as u8]);
				if let Some(cached) = &f.cached_face_id {
					h = fnv1a_extend(h, &[1]);
					h = hash_str_gui(h, cached);
				} else {
					h = fnv1a_extend(h, &[0]);
				}
			}
			Variant::ColorSequence(seq) => {
				h = fnv1a_extend(h, &[18]);
				h = fnv1a_extend(h, &(seq.keypoints.len() as u32).to_le_bytes());
				for kp in &seq.keypoints {
					h = hash_f32_gui(h, kp.time);
					h = hash_f32_gui(h, kp.color.r);
					h = hash_f32_gui(h, kp.color.g);
					h = hash_f32_gui(h, kp.color.b);
				}
			}
			Variant::NumberSequence(seq) => {
				h = fnv1a_extend(h, &[19]);
				h = fnv1a_extend(h, &(seq.keypoints.len() as u32).to_le_bytes());
				for kp in &seq.keypoints {
					h = hash_f32_gui(h, kp.time);
					h = hash_f32_gui(h, kp.value);
					h = hash_f32_gui(h, kp.envelope);
				}
			}
			Variant::NumberRange(r) => {
				h = fnv1a_extend(h, &[20]);
				h = hash_f32_gui(h, r.min);
				h = hash_f32_gui(h, r.max);
			}
			Variant::Ref(r) => {
				h = fnv1a_extend(h, &[21]);
				let ord = ordinals.get(r).copied().unwrap_or(0);
				h = fnv1a_extend(h, &ord.to_le_bytes());
			}
			Variant::BrickColor(bc) => {
				h = fnv1a_extend(h, &[22]);
				h = fnv1a_extend(h, &(*bc as u16).to_le_bytes());
			}
			Variant::BinaryString(b) => {
				let bytes: &[u8] = b.as_ref();
				h = fnv1a_extend(h, &[23]);
				h = fnv1a_extend(h, &(bytes.len() as u32).to_le_bytes());
				h = fnv1a_extend(h, bytes);
			}
			other => {
				fmt_buf.clear();
				let _ = write!(fmt_buf, "{other:?}");
				h = fnv1a_extend(h, &[255]);
				h = hash_str_gui(h, fmt_buf);
			}
		}
	}
	h
}

impl GuiPatchCache {
	/// Patches changed descendant properties directly in `gui`'s `GuiDom` (in place when uniquely
	/// owned) and incrementally recomputes `base_content_hash`/`content_hash` from the earliest
	/// modified DFS node. Returns `false` if any property requires a full GUI re-extract.
	pub(crate) fn patch_props(&mut self, document: &Document, gui: &mut Gui, props: &[(Ref, rbx_dom_weak::Ustr)]) -> bool {
		if !gui.viewports.is_empty() || gui.solid.is_some() || !gui.local_files.is_empty() {
			return false;
		}
		let Some(gui_dom) = gui.dom.as_mut() else {
			return false;
		};
		// Validate all properties before mutating so fallback leaves no half-patched state.
		let mut min_dirty = usize::MAX;
		let mut need_analyze = false;
		for &(doc_ref, name) in props {
			if name.as_str() == "Name" {
				return false;
			}
			let Some(&(clone_ref, ord_idx)) = self.doc_to_order.get(&doc_ref) else {
				return false;
			};
			if ord_idx == 0 {
				return false;
			}
			let Some(src_inst) = document.dom.get_by_ref(doc_ref) else {
				return false;
			};
			let Some(dst_inst) = gui_dom.dom.get_by_ref(clone_ref) else {
				return false;
			};
			if src_inst.properties.get(&name).is_some_and(|value| super::nonfinite::matters(src_inst.class.as_str(), name.as_str(), value))
				|| src_inst.properties.get(&name).is_some_and(is_patch_unsafe_variant)
				|| dst_inst.properties.get(&name).is_some_and(is_patch_unsafe_variant)
			{
				return false;
			}
			if prop_affects_analyze_2d(name.as_str()) {
				need_analyze = true;
			}
			min_dirty = min_dirty.min(ord_idx);
		}
		if min_dirty == usize::MAX {
			return true;
		}
		let Some(dom) = Arc::get_mut(&mut gui_dom.dom) else {
			return false;
		};
		let mut any_changed = false;
		for &(doc_ref, name) in props {
			let &(clone_ref, _) = self.doc_to_order.get(&doc_ref).expect("validated above");
			let src_val = document.dom.get_by_ref(doc_ref).and_then(|inst| inst.properties.get(&name));
			let dst_inst = dom.get_by_ref_mut(clone_ref).expect("validated above");
			if dst_inst.properties.get(&name) != src_val {
				any_changed = true;
				match src_val {
					Some(val) => {
						dst_inst.properties.insert(name, val.clone());
					}
					None => {
						dst_inst.properties.remove(&name);
					}
				}
			}
		}
		if !any_changed {
			return true;
		}
		if need_analyze {
			let (solid, scale_invariant) = analyze_gui_2d(dom, gui_dom.root, self.allow_solid_fill, self.allow_scale_invariant);
			if solid.is_some() {
				return false;
			}
			gui.scale_invariant = scale_invariant;
			gui.text = self.allow_text.then(|| text_panel(dom, gui_dom.root)).flatten();
		}
		let mut h = self.prefix_hashes[min_dirty];
		let mut props_buf: Vec<(&str, &Variant)> = Vec::with_capacity(32);
		let mut fmt_buf = String::new();
		for idx in min_dirty..self.order.len() {
			self.prefix_hashes[idx] = h;
			if let Some(inst) = dom.get_by_ref(self.order[idx]) {
				h = hash_gui_node(h, inst, &self.ordinals, &mut props_buf, &mut fmt_buf, None);
			}
		}
		gui.base_content_hash = h;
		gui.content_hash = h;
		true
	}
}

/// Fast canonical 64-bit FNV-1a hash of a pruned GUI [`WeakDom`] subtree rooted at `root`,
/// simultaneously collecting all referenced local file paths (avoiding a separate DOM traversal).
/// Independent of arbitrary `Ref` IDs (internal `Ref` targets are hashed by DFS ordinal),
/// matching identical GUI trees deterministically without running `rbx_binary::to_writer` LZ4
/// compression.
#[allow(clippy::type_complexity)]
fn hash_gui_dom_full(
	dom: &WeakDom,
	root: Ref,
	keep_prefix: bool,
) -> (u64, Vec<PathBuf>, Vec<Ref>, std::collections::HashMap<Ref, u32, foldhash::fast::RandomState>, Vec<u64>) {
	// First assign stable DFS ordinals so internal Ref properties hash identically across clones.
	let mut order: Vec<Ref> = Vec::with_capacity(64);
	let mut ordinals: std::collections::HashMap<Ref, u32, foldhash::fast::RandomState> = std::collections::HashMap::with_capacity_and_hasher(64, Default::default());
	let mut stack = Vec::with_capacity(64);
	stack.push(root);
	while let Some(id) = stack.pop() {
		let Some(inst) = dom.get_by_ref(id) else {
			continue;
		};
		let ord = (order.len() as u32) + 1;
		ordinals.insert(id, ord);
		order.push(id);
		for &child in inst.children().iter().rev() {
			stack.push(child);
		}
	}

	// Domain tag so direct-DOM hashes never collide with `.rbxm` byte hashes.
	let mut h = fnv1a_extend(0xcbf29ce484222325u64, b"R_OBJECT_GUI_DOM_V1\0");
	let mut props_buf: Vec<(&str, &Variant)> = Vec::with_capacity(32);
	let mut fmt_buf = String::new();
	let mut local_files: Vec<PathBuf> = Vec::new();
	let mut prefix_hashes = if keep_prefix { Vec::with_capacity(order.len()) } else { Vec::new() };

	for &id in &order {
		if keep_prefix {
			prefix_hashes.push(h);
		}
		let Some(inst) = dom.get_by_ref(id) else {
			continue;
		};
		h = hash_gui_node(h, inst, &ordinals, &mut props_buf, &mut fmt_buf, Some(&mut local_files));
	}
	if local_files.len() > 1 {
		local_files.sort();
		local_files.dedup();
	}
	(h, local_files, order, ordinals, prefix_hashes)
}

struct GuiContent {
	bytes: Vec<u8>,
	base_hash: u64,
	dom: Option<GuiDom>,
	local_files: Vec<PathBuf>,
	solid: Option<[u8; 4]>,
	scale_invariant: bool,
	text: Option<TextPanel>,
	patch: Option<GuiPatchCache>,
}

/// The GUI's subtree as a binary model of its own (references to instances outside it cleared) and
/// the local files referenced inside it: what r-interface draws. A ViewportFrame's world is left out: r-interface
/// draws a ViewportFrame's background alone (render::guis draws the world), and a world that moves
/// would otherwise make a new image (a new r-interface call) every frame. Each frame of `drawn` (the frames whose worlds
/// render::guis draws, in [`Gui::viewports`]' order) is numbered so in [`VIEWPORT_ATTRIBUTE`], for r-interface to say where it
/// laid it out; the backgrounds of `shapes` are left out too ([`shape_out`]), and with `strokes_apart` the letters' TextStroke ([`text_stroke`]). When `direct_dom_only` is true, skips `rbx_binary::to_writer` LZ4 serialization and hashes the pruned
/// [`WeakDom`] directly.
#[allow(clippy::too_many_arguments)]
fn content(
	document: &Document,
	referent: Ref,
	drawn: &[Ref],
	shapes: &[Ref],
	strokes_apart: bool,
	allow_solid_fill: bool,
	allow_scale_invariant: bool,
	allow_text: bool,
	direct_dom_only: bool,
	build_patch: bool,
) -> Result<GuiContent, rbx_binary::EncodeError> {
	let (mut dom, clone, doc_map, patch_safe_tree) = subtree_gui_only_mapped(document, referent, build_patch);
	for (index, frame) in drawn.iter().enumerate() {
		if let Some(copy) = doc_map.get(frame).and_then(|&copy| dom.get_by_ref_mut(copy)) {
			let attributes = match copy.properties.remove(&rbx_dom_weak::ustr("Attributes")) {
				Some(Variant::Attributes(attributes)) => attributes,
				_ => rbx_dom_weak::types::Attributes::new(),
			};
			copy.properties.insert(rbx_dom_weak::ustr("Attributes"), Variant::Attributes(attributes.with(VIEWPORT_ATTRIBUTE, Variant::Float64(index as f64))));
			if is_image(copy) {
				picture_out(copy);
			}
		}
	}
	for &shape in shapes.iter().filter_map(|shape| doc_map.get(shape)) {
		shape_out(&mut dom, shape);
	}
	if strokes_apart {
		text_strokes_out(&mut dom, clone);
	}
	let (solid, scale_invariant) = analyze_gui_2d(&dom, clone, allow_solid_fill, allow_scale_invariant);
	let text = allow_text.then(|| text_panel(&dom, clone)).flatten();
	let want_patch = build_patch && direct_dom_only && solid.is_none() && patch_safe_tree;
	let (bytes, base_hash, local_files, patch) = if direct_dom_only {
		let (hash, local_files, order, ordinals, prefix_hashes) = hash_gui_dom_full(&dom, clone, want_patch);
		let patch = if want_patch && local_files.is_empty() {
			let mut doc_to_order = std::collections::HashMap::with_capacity_and_hasher(doc_map.len(), Default::default());
			for (doc_ref, clone_ref) in doc_map {
				if let Some(&ord) = ordinals.get(&clone_ref) {
					doc_to_order.insert(doc_ref, (clone_ref, (ord - 1) as usize));
				}
			}
			Some(GuiPatchCache { doc_to_order, order, ordinals, prefix_hashes, allow_solid_fill, allow_scale_invariant, allow_text })
		} else {
			None
		};
		(Vec::new(), hash, local_files, patch)
	} else {
		let local_files = collect_local_files(&dom, clone);
		let mut bytes = Vec::new();
		rbx_binary::to_writer(&mut bytes, &dom, &[clone])?;
		let hash = fnv1a(&bytes);
		(bytes, hash, local_files, None)
	};
	let gui_dom = solid.is_none().then(|| GuiDom { dom: Arc::new(dom), root: clone });
	Ok(GuiContent { bytes, base_hash, dom: gui_dom, local_files, solid, scale_invariant, text, patch })
}

/// A world GUI in the form a kept scene holds it, for comparing a kept scene with one read anew: a SurfaceGui or
/// BillboardGui with no ViewportFrame is kept by its pruned DOM's hash, without serialised bytes ([`content`]'s
/// `direct_dom_only`), where a scene read anew serialises it. A GUI drawn as a solid fill has no DOM to hash and is
/// compared by its fill alone.
pub(crate) fn kept_world_form(gui: &mut Gui) {
	if !gui.viewports.is_empty() || !matches!(gui.kind, GuiKind::Surface(_) | GuiKind::Billboard(_)) {
		return;
	}
	let base = gui.dom.as_ref().map_or(0, |dom| hash_gui_dom_full(&dom.dom, dom.root, false).0);
	gui.base_content_hash = base;
	gui.content_hash = if gui.dom.is_some() { stamp_gui_hash(base, &gui.local_files).0 } else { 0 };
	gui.content = Arc::new(Vec::new());
}

/// Copies a GUI subtree directly without ViewportFrame worlds and with ViewportFrames rewritten to
/// plain Frames (omitting [`VIEWPORT_ONLY`] properties), matching [`subtree`] + [`encode`] without
/// cloning and immediately destroying potentially large 3D worlds on every frame. Also returns the
/// `doc_ref -> clone_ref` map and whether every descendant is pure 2D (no nested `LayerCollector`,
/// `ViewportFrame`, `BasePart`, `Model`, `Light`, `Bone`, `Decal`, `Texture`, `DataModelMesh`, or
/// `SurfaceAppearance`) so incremental GUI property patching is 100% sound.
#[allow(clippy::type_complexity)]
fn subtree_gui_only_mapped(
	document: &Document,
	referent: Ref,
	check_patch_safe: bool,
) -> (WeakDom, Ref, std::collections::HashMap<Ref, Ref, foldhash::fast::RandomState>, bool) {
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let mut map: std::collections::HashMap<Ref, Ref, foldhash::fast::RandomState> = std::collections::HashMap::with_capacity_and_hasher(64, Default::default());
	let mut patch_safe = check_patch_safe;
	if patch_safe {
		// Ensure no ancestor above the GUI root is another LayerCollector or Lighting/MaterialService.
		let mut anc = document.dom.get_by_ref(referent).map_or(Ref::none(), |i| i.parent());
		while let Some(inst) = document.dom.get_by_ref(anc) {
			if props::class_is_a(inst.class.as_str(), "LayerCollector")
				|| Some(anc) == document.lighting
				|| Some(anc) == document.material_service
			{
				patch_safe = false;
				break;
			}
			anc = inst.parent();
		}
	}
	fn copy(
		src: &WeakDom,
		dst: &mut WeakDom,
		id: Ref,
		parent: Ref,
		is_root: bool,
		map: &mut std::collections::HashMap<Ref, Ref, foldhash::fast::RandomState>,
		patch_safe: &mut bool,
	) -> Option<Ref> {
		let inst = src.get_by_ref(id)?;
		let class = inst.class.as_str();
		let viewport = class == "ViewportFrame";
		if *patch_safe
			&& !is_root
			&& (viewport
				|| props::class_is_a(class, "LayerCollector")
				|| props::is_a(inst, "BasePart")
				|| props::is_a(inst, "Model")
				|| props::is_a(inst, "Light")
				|| props::is_a(inst, "DataModelMesh")
				|| matches!(class, "Bone" | "Attachment" | "Decal" | "Texture" | "SurfaceAppearance" | "Humanoid" | "Clouds" | "Highlight" | "Beam" | "Trail" | "ParticleEmitter"))
		{
			*patch_safe = false;
		}
		let mut builder = InstanceBuilder::new(if viewport { "Frame" } else { class }).with_name(inst.name.as_str());
		for (&k, v) in &inst.properties {
			if viewport && VIEWPORT_ONLY.contains(&k.as_str()) {
				continue;
			}
			builder = builder.with_property(k, v.clone());
		}
		let cloned = dst.insert(parent, builder);
		if viewport && let Some(color) = viewport_background(inst) && let Some(copy) = dst.get_by_ref_mut(cloned) {
			copy.properties.insert(rbx_dom_weak::ustr("BackgroundColor3"), color);
		}
		map.insert(id, cloned);
		for &child in inst.children() {
			if viewport && src.get_by_ref(child).is_some_and(|c| !is_gui(c)) {
				continue;
			}
			copy(src, dst, child, cloned, false, map, patch_safe);
		}
		Some(cloned)
	}
	let root = dom.root_ref();
	let clone = copy(&document.dom, &mut dom, referent, root, true, &mut map, &mut patch_safe).expect("GUI referent exists in document");
	let mut stack = vec![clone];
	while let Some(id) = stack.pop() {
		let Some(inst) = dom.get_by_ref_mut(id) else {
			continue;
		};
		for value in inst.properties.values_mut() {
			if let Variant::Ref(target) = value {
				*target = map.get(target).copied().unwrap_or_else(Ref::none);
			}
		}
		stack.extend_from_slice(inst.children());
	}
	// (what a NaN or an infinity rewrote cannot be patched one property at a time)
	if super::nonfinite::sanitize_gui(&mut dom, clone) {
		patch_safe = false;
	}
	(dom, clone, map, patch_safe)
}

/// A copy of the GUI's subtree in a model of its own, and the copy's referent.
fn subtree(document: &Document, referent: Ref) -> (WeakDom, Ref) {
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let clone = document.dom.clone_into_external(referent, &mut dom);
	let root = dom.root_ref();
	dom.transfer_within(clone, root);
	super::nonfinite::sanitize_gui(&mut dom, clone);
	(dom, clone)
}

/// What only a ViewportFrame has: its world's light and camera, and its image's tint.
const VIEWPORT_ONLY: [&str; 8] = ["Ambient", "LightColor", "LightDirection", "ImageColor3", "ImageTransparency", "CurrentCamera", "CameraCFrame", "CameraFieldOfView"];

/// What only an ImageLabel or ImageButton has.
const IMAGE_ONLY: [&str; 18] = [
	"Image",
	"ImageContent",
	"ImageColor3",
	"ImageTransparency",
	"ImageRectOffset",
	"ImageRectSize",
	"ScaleType",
	"SliceCenter",
	"SliceScale",
	"TileSize",
	"ResampleMode",
	"HoverImage",
	"HoverImageContent",
	"PressedImage",
	"PressedImageContent",
	"AutoButtonColor",
	"Modal",
	"Selected",
];

fn is_image(instance: &Instance) -> bool {
	matches!(instance.class.as_str(), "ImageLabel" | "ImageButton")
}

/// Makes an ImageLabel or ImageButton the Frame it is without its image: its background, place and what it holds.
fn picture_out(instance: &mut Instance) {
	instance.class = rbx_dom_weak::ustr("Frame");
	for name in IMAGE_ONLY {
		instance.properties.remove(&rbx_dom_weak::ustr(name));
	}
}

/// Takes the background, its corners and its border's stroke from a Frame or TextLabel, which are drawn apart ([`Shaped`]): its
/// place, its text and what it holds stay.
fn shape_out(dom: &mut WeakDom, referent: Ref) {
	// (a label's UIGradient colours its letters too)
	let frame = dom.get_by_ref(referent).is_some_and(|instance| instance.class == "Frame");
	let own = |child: &Instance| child.class == "UICorner" || frame && child.class == "UIGradient" || is_border(dom, child);
	let edges: Vec<Ref> = dom.get_by_ref(referent).map(Instance::children).unwrap_or_default().iter().copied().filter(|&child| dom.get_by_ref(child).is_some_and(own)).collect();
	for edge in edges {
		dom.destroy(edge);
	}
	if let Some(instance) = dom.get_by_ref_mut(referent) {
		instance.properties.insert(rbx_dom_weak::ustr("BackgroundTransparency"), Variant::Float32(1.0));
	}
}

/// The one TextStroke round every letter of a GUI (its colour, and its opacity in w); `None` where some have none or another, or are
/// not opaque: those r-interface draws with the letters.
fn text_stroke(dom: &WeakDom, gui: Ref, global: bool) -> Option<[f32; 4]> {
	let mut found = None;
	for label in draw_order(dom, gui, global).into_iter().filter_map(|referent| dom.get_by_ref(referent)).filter(|instance| instance.class == "TextLabel") {
		let text = match props::get(label, "Text") {
			Some(Variant::String(text)) => text.as_str(),
			_ => "Label",
		};
		if text.is_empty() {
			continue;
		}
		// (the stroke of letters seen through is as strong as any, scene board world-text fuzz-17, and a mark has none)
		if props::bool(label, "RichText", false) && ["transparency", "<mark", "<stroke"].iter().any(|tag| text.contains(tag)) {
			return None;
		}
		let opacity = 1.0 - props::f32(label, "TextStrokeTransparency", 1.0).clamp(0.0, 1.0);
		let color = props::color(label, "TextStrokeColor3", Vec3::ZERO);
		let stroke = [color.x, color.y, color.z, opacity];
		if opacity <= 0.0 || props::f32(label, "TextTransparency", 0.0) > 0.0 || found.is_some_and(|found| found != stroke) {
			return None;
		}
		found = Some(stroke);
	}
	found
}

/// Takes the TextStroke from the letters of a GUI, which is drawn apart ([`text_stroke`]).
fn text_strokes_out(dom: &mut WeakDom, gui: Ref) {
	let mut stack = vec![gui];
	while let Some(instance) = stack.pop().and_then(|referent| dom.get_by_ref_mut(referent)) {
		if instance.class == "TextLabel" {
			instance.properties.insert(rbx_dom_weak::ustr("TextStrokeTransparency"), Variant::Float32(1.0));
		}
		stack.extend_from_slice(instance.children());
	}
}

/// A colour channel or an opacity of an object as a client draws it: 8 bits, `floor(256 x)` of them (r-interface's geometry.rs
/// `quantize`, measured on ScreenGuis; scene board world-text brightness-5: a panel of 0.08, 0.1, 0.16 is 20, 25, 40 of 255).
fn eight_bits(x: f32) -> f32 {
	(x * 256.0).floor().clamp(0.0, 255.0) / 255.0
}

/// Whether `stroke` is a UIStroke round its parent's background, not round a TextLabel's letters.
fn is_border(dom: &WeakDom, stroke: &Instance) -> bool {
	let letters = dom.get_by_ref(stroke.parent()).is_some_and(|parent| parent.class == "TextLabel");
	stroke.class == "UIStroke" && !(letters && props::enum_value(stroke, "ApplyStrokeMode", 0) == 0)
}

/// ImageColor3 tints the background in the rendered image as well as the world. The shader
/// tints the world, so apply the same colour to the fill we hand off to r-interface.
fn viewport_background(frame: &Instance) -> Option<Variant> {
	let [r, g, b, opacity] = frame_tint(frame);
	let tint = Vec3::new(r, g, b);
	if tint == Vec3::ONE || opacity == 0.0 || props::f32(frame, "BackgroundTransparency", 0.0) >= 1.0 {
		return None;
	}
	props::get(frame, "BackgroundColor3")?;
	let color = props::color(frame, "BackgroundColor3", Vec3::ZERO) * tint;
	Some(Variant::Color3(rbx_dom_weak::types::Color3::new(color.x, color.y, color.z)))
}

/// [`subtree`]'s model as rbx_binary writes it, its ViewportFrames as plain Frames without their
/// worlds: what r-interface draws of them is their background (and what they hold of GUI), the same pixels as
/// a ViewportFrame's, and render::guis draws their worlds. Given a ViewportFrame, r-interface can ask an r-object
/// worker for a picture of each new state of it (its `r-interface-viewport://` images), which nothing here uses.
fn encode(mut dom: WeakDom, clone: Ref) -> Result<(Vec<u8>, Vec<PathBuf>), rbx_binary::EncodeError> {
	let mut worlds = Vec::new();
	let mut frames = Vec::new();
	let mut stack = vec![clone];
	while let Some(current) = stack.pop() {
		let Some(instance) = dom.get_by_ref(current) else {
			continue;
		};
		let viewport = instance.class == "ViewportFrame";
		if viewport {
			frames.push(current);
		}
		for &child in instance.children() {
			if viewport && dom.get_by_ref(child).is_some_and(|child| !is_gui(child)) {
				worlds.push(child);
			} else {
				stack.push(child);
			}
		}
	}
	for world in worlds {
		dom.destroy(world);
	}
	for frame in frames {
		if let Some(instance) = dom.get_by_ref_mut(frame) {
			if let Some(color) = viewport_background(instance) {
				instance.properties.insert(rbx_dom_weak::ustr("BackgroundColor3"), color);
			}
			instance.class = rbx_dom_weak::ustr("Frame");
			for name in VIEWPORT_ONLY {
				instance.properties.remove(&rbx_dom_weak::ustr(name));
			}
		}
	}
	let local_files = collect_local_files(&dom, clone);
	let mut bytes = Vec::new();
	rbx_binary::to_writer(&mut bytes, &dom, &[clone])?;
	Ok((bytes, local_files))
}

/// The GuiObjects under a GUI in the order it draws them, as r-interface draws them (its export's walk): with
/// Sibling ZIndexBehavior each object and then what it holds, siblings by ZIndex then child order;
/// with Global all of them by ZIndex, then that order. A Folder holds its objects where it stands; a
/// hidden object (Visible off) draws nothing of itself or what it holds and is left out.
fn draw_order(dom: &WeakDom, gui: Ref, global: bool) -> Vec<Ref> {
	fn children(dom: &WeakDom, referent: Ref, out: &mut Vec<Ref>) {
		for &child in dom.get_by_ref(referent).map(Instance::children).unwrap_or_default() {
			match dom.get_by_ref(child) {
				Some(instance) if props::class_is_a(instance.class.as_str(), "GuiObject") => out.push(child),
				Some(instance) if instance.class == "Folder" => children(dom, child, out),
				_ => {}
			}
		}
	}
	let z_index = |referent: &Ref| dom.get_by_ref(*referent).map_or(1, |instance| props::i32(instance, "ZIndex", 1));
	fn walk(dom: &WeakDom, referent: Ref, global: bool, z_index: &dyn Fn(&Ref) -> i32, out: &mut Vec<Ref>) {
		let mut list = Vec::new();
		children(dom, referent, &mut list);
		list.retain(|child| dom.get_by_ref(*child).is_some_and(|instance| props::bool(instance, "Visible", true)));
		if !global {
			list.sort_by_key(|child| z_index(child));
		}
		for child in list {
			out.push(child);
			walk(dom, child, global, z_index, out);
		}
	}
	let mut order = Vec::new();
	walk(dom, gui, global, &z_index, &mut order);
	if global {
		order.sort_by_key(|referent| z_index(referent));
	}
	order
}

/// Has a GuiObject draw none of its own, its place and what it holds kept (no layout moves): its
/// background and border, image, text, scroll bars, strokes and shadows. A ViewportFrame draws only its
/// background in r-interface, so what draws over two frames with nothing shown between them (an emote
/// portrait's rim and bust) is one content, one image. A shadow kept would be drawn a second time, over
/// the world: with the background gone, one shown behind its parent (ShowBehindParent, the default)
/// fills the parent's shape.
fn clear_own(dom: &mut WeakDom, referent: Ref) {
	let decorations: Vec<Ref> = dom.get_by_ref(referent).map(Instance::children).unwrap_or_default().iter().copied().filter(|&child| dom.get_by_ref(child).is_some_and(|child| matches!(child.class.as_str(), "UIStroke" | "UIShadow"))).collect();
	for decoration in decorations {
		if let Some(decoration) = dom.get_by_ref_mut(decoration) {
			decoration.properties.insert(rbx_dom_weak::ustr("Enabled"), Variant::Bool(false));
		}
	}
	let Some(instance) = dom.get_by_ref_mut(referent) else {
		return;
	};
	let clear: &[&str] = match instance.class.as_str() {
		"ImageLabel" | "ImageButton" => &["BackgroundTransparency", "ImageTransparency"],
		"TextLabel" | "TextButton" | "TextBox" => &["BackgroundTransparency", "TextTransparency", "TextStrokeTransparency"],
		"ScrollingFrame" => &["BackgroundTransparency", "ScrollBarImageTransparency"],
		_ => &["BackgroundTransparency"],
	};
	for name in clear {
		instance.properties.insert(rbx_dom_weak::ustr(name), Variant::Float32(1.0));
	}
}

/// What a GUI draws over one of its ViewportFrames (`frame`), as content of its own ([`Framed::over`]):
/// what the GUI draws up to and including the frame draws none of its own. `None` when nothing draws
/// after the frame. The images of `pictures` and the backgrounds of `shapes` are drawn apart from the content ([`pictures`]) and
/// left out of it; over a background lies its own object's text too. With it, whether it is text alone.
#[allow(clippy::type_complexity)]
fn over_content(document: &Document, gui: Ref, frame: Ref, pictures: &[Ref], shapes: &[Ref], strokes_apart: bool, global: bool) -> Option<Result<(Vec<u8>, Vec<PathBuf>, bool), rbx_binary::EncodeError>> {
	let (mut dom, clone) = subtree(document, gui);
	// an object's copy, found by its child indices from the GUI
	let copy_of = |dom: &WeakDom, object: Ref| {
		let mut path = Vec::new();
		let mut current = object;
		while current != gui {
			let parent = document.dom.get_by_ref(current)?.parent();
			path.push(document.dom.get_by_ref(parent)?.children().iter().position(|&child| child == current)?);
			current = parent;
		}
		path.iter().rev().try_fold(clone, |at, &index| dom.get_by_ref(at)?.children().get(index).copied())
	};
	let copy = copy_of(&dom, frame)?;
	// (found before any is changed: a border's stroke taken out moves the ones after it)
	let shaped: Vec<Ref> = shapes.iter().filter_map(|&shape| copy_of(&dom, shape)).collect();
	for &picture in pictures {
		if let Some(picture) = copy_of(&dom, picture).and_then(|picture| dom.get_by_ref_mut(picture)) {
			picture_out(picture);
		}
	}
	for &shape in &shaped {
		shape_out(&mut dom, shape);
	}
	let order = draw_order(&dom, clone, global);
	let under = order.iter().position(|&referent| referent == copy)? + usize::from(!shapes.contains(&frame));
	if under == order.len() {
		return None;
	}
	for &referent in &order[..under] {
		clear_own(&mut dom, referent);
	}
	if strokes_apart {
		text_strokes_out(&mut dom, clone);
	}
	let text = text_panel(&dom, clone) == Some(TextPanel::Clear);
	Some(encode(dom, clone).map(|(bytes, files)| (bytes, files, text)))
}

/// Whether an object's UIGradients are linear, end where they end and fill it, as [`Gradient`] has them.
fn plain_gradients(document: &Document, object: &Instance) -> bool {
	object.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).filter(|child| child.class == "UIGradient").all(|gradient| {
		props::enum_value(gradient, "Type", 0) == 0 && props::enum_value(gradient, "TileMode", 0) == 0 && props::f32(gradient, "Scale", 1.0) == 1.0
	})
}

/// A ViewportFrame's UIGradient (an enabled one), as it shades the frame's picture.
fn gradient(document: &Document, frame: &Instance) -> Option<Gradient> {
	let gradient = frame.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).find(|child| child.class == "UIGradient" && props::bool(child, "Enabled", true))?;
	let colors = super::particles::color_keys(gradient, "Color").into_iter().take(GRADIENT_KEYS).map(|(time, color)| (time, color.to_array())).collect();
	let transparency = match props::get(gradient, "Transparency") {
		Some(Variant::NumberSequence(sequence)) => sequence.keypoints.iter().take(GRADIENT_KEYS).map(|key| (key.time, key.value)).collect(),
		_ => vec![(0.0, 0.0)],
	};
	Some(Gradient { rotation: props::f32(gradient, "Rotation", 0.0), offset: props::vec2(gradient, "Offset", [0.0, 0.0]), colors, transparency })
}

type FrameCamera = ([f32; 12], f32, Option<super::camera::CameraInstance>);

/// A ViewportFrame's own camera: its CurrentCamera's CFrame and FieldOfView when the file keeps the
/// reference, else CameraCFrame and CameraFieldOfView, as Roblox files keep the CurrentCamera's (a
/// recording's follow it as the camera moves). `None` without either: Roblox draws a ViewportFrame's
/// world only through a camera.
fn frame_camera(document: &Document, frame: &Instance) -> Option<FrameCamera> {
	let camera = props::reference(frame, "CurrentCamera").and_then(|camera| document.dom.get_by_ref(camera)).filter(|camera| camera.class == "Camera");
	let instance = camera.and_then(super::camera::CameraInstance::read).filter(|camera| !camera.is_plain());
	let (cframe, fov) = match camera {
		Some(camera) => (props::cframe(camera, "CFrame")?, props::f32(camera, "FieldOfView", 70.0)),
		None => (props::cframe(frame, "CameraCFrame")?, props::f32(frame, "CameraFieldOfView", 70.0)),
	};
	let fov = super::nonfinite::instance_field_of_view(fov);
	let m = cframe.matrix3;
	let p = cframe.translation;
	Some(([p.x, p.y, p.z, m.x_axis.x, m.y_axis.x, m.z_axis.x, m.x_axis.y, m.y_axis.y, m.z_axis.y, m.x_axis.z, m.y_axis.z, m.z_axis.z], fov, instance))
}


/// Whether a ViewportFrame's world is a window's: a portal window built the common way (EgoMoose's
/// ViewportWindow) gives its camera a skewed CFrame each frame (its CameraCFrame), whose axes are no
/// longer unit and square, so that the frame shows its world as the player's camera would see it
/// through the face.
fn is_window(document: &Document, frame: Ref) -> bool {
	if skewed_camera(document, frame) {
		return true;
	}
	false
}

/// Whether a ViewportFrame's camera has a skewed CFrame (axes off unit length or square): its
/// CameraCFrame, as files keep the CurrentCamera's (the reference itself is not saved).
fn skewed_camera(document: &Document, frame: Ref) -> bool {
	document.dom.get_by_ref(frame).and_then(|frame| props::cframe(frame, "CameraCFrame")).is_some_and(|cframe| super::playback::skewed(&cframe))
}

/// A GUI's visible ViewportFrames that draw a world ([`Viewport`]), each with its world extracted and
/// lit as the frame lights it (Roblox's defaults: Ambient 200, LightColor 140, LightDirection (-1, -1,
/// -1)): windows (a SurfaceGui's alone, `windows`; another GUI's window is left to r-interface), then the
/// framed ones in the order the GUI draws them, each with what the GUI draws over it. A framed one
/// drawing nothing (no camera, no parts, its image transparent) is left to r-interface, which draws its
/// background.
fn viewports(document: &Document, gui: Ref, windows: bool, global: bool, skeletons: &mut Skeletons, warnings: &mut Vec<String>) -> (Vec<Viewport>, Frames) {
	let mut frames = Frames::default();
	let mut found = Vec::new();
	let mut framed = Vec::new();
	let mut stack = vec![(gui, Vec::new())];
	while let Some((referent, placement)) = stack.pop() {
		let Some(instance) = document.dom.get_by_ref(referent) else {
			continue;
		};
		for &child in instance.children() {
			let Some(item) = document.dom.get_by_ref(child) else {
				continue;
			};
			// GUI objects lay out inside their parent's rect; a Folder holds them where it is
			if item.class == "Folder" {
				stack.push((child, placement.clone()));
				continue;
			}
			if !props::class_is_a(item.class.as_str(), "GuiObject") || !props::bool(item, "Visible", true) {
				continue;
			}
			let mut own = placement.clone();
			own.push(Placement::of(item));
			if item.class != "ViewportFrame" {
				stack.push((child, own));
				continue;
			}
			frames.reached.push(child);
			let Some((scene, camera)) = frame_world(document, child, item, windows, skeletons, false, warnings) else {
				continue;
			};
			let (placement, tint) = (own, frame_tint(item));
			let corner_radius = corner_radius(document, item);
			let rotation = props::f32(item, "Rotation", 0.0);
			let Some((camera, fov, instance)) = camera else {
				found.push(Viewport { placement, tint, scene, kind: ViewportKind::Window, corner_radius, clips: Vec::new(), rotation, frame: child });
				frames.drawn.push(child);
				continue;
			};
			let (over, over_local_files) = match over_content(document, gui, child, &[], &[], false, global) {
				Some(Ok((bytes, local_files, _))) => (Some((Arc::new(bytes.clone()), fnv1a(&bytes))), local_files),
				Some(Err(error)) => {
					warnings.push(format!("{}: could not serialise what draws over its ViewportFrame (drawn under its world): {error}", document.path_of(child)));
					(None, Vec::new())
				}
				None => (None, Vec::new()),
			};
			let kind = ViewportKind::Framed(Framed { camera, fov, instance, over, over_local_files, gradient: gradient(document, item) });
			framed.push((child, Viewport { placement, tint, scene, kind, corner_radius, clips: Vec::new(), rotation, frame: child }));
		}
	}
	if !framed.is_empty() {
		let order = draw_order(&document.dom, gui, global);
		framed.sort_by_key(|(frame, _)| order.iter().position(|referent| referent == frame));
		for (frame, viewport) in framed {
			frames.drawn.push(frame);
			found.push(viewport);
		}
	}
	(found, frames)
}

/// How many more images of a SurfaceGui its images and shapes drawn apart may take, of what the GUI draws over them: those with
/// nothing else between them share one. Past that r-interface draws them all with the rest, in one image.
const PICTURES_UNDER_CONTENT: usize = 4;

/// How many images and shapes of one SurfaceGui are drawn apart, each a quad over the GUI's.
const PICTURES: usize = 64;

/// The images of a SurfaceGui or BillboardGui without ViewportFrames that are drawn from their own textures ([`Pictured`]) and its backgrounds that
/// are drawn as shapes ([`Shaped`]), in the order the GUI draws them. r-interface keeps the ones whose shape is not a rect of the
/// canvas or not theirs alone: 9-slices, and what a CanvasGroup, a ScrollingFrame or a turned object holds, or beside
/// text or a layout object a clipping one.
/// With `strokes_apart` what lies over them is without its TextStroke ([`text_stroke`]). Also how many of the first have everything
/// else the GUI draws over them, which its own image holds ([`Gui::under`]).
fn pictures(document: &Document, gui: Ref, global: bool, strokes_apart: bool, warnings: &mut Vec<String>) -> (Vec<Viewport>, usize) {
	static NO_WORLD: std::sync::LazyLock<Arc<Scene>> = std::sync::LazyLock::new(|| Arc::new(Scene::default()));
	let order = draw_order(&document.dom, gui, global);
	let class = |referent: &Ref| document.dom.get_by_ref(*referent).map_or("", |instance| instance.class.as_str());
	// Beside letters a plain background is a shape too, the whole canvas's as well: with it gone the letters are read as a client's
	// ([`text_panel`]), those past the canvas too. A client also caps the light of each thing it draws before it blends it: an image
	// holding both caps their mix, and the edges of letters at a Brightness past the cap glow too much (scene board brightness-5).
	let letters = order.iter().any(|referent| class(referent) == "TextLabel") && order.iter().all(|referent| matches!(class(referent), "Frame" | "TextLabel" | "ImageLabel" | "ImageButton"));
	// What a frame cuts is drawn as it is where its own Size and Position say where that frame lies: with no layout object in the GUI,
	// and no text, which is read best on its panel. The frame is then a shape too, for the cut's edge lies over the frame's.
	let clipping = |instance: &Instance| instance.class == "Frame" && props::bool(instance, "ClipsDescendants", false);
	let cut = order.iter().any(|&referent| document.dom.get_by_ref(referent).is_some_and(clipping))
		&& document.dom.descendants_of(gui).filter(|instance| instance.referent() != gui).all(|instance| match instance.class.as_str() {
			"Frame" | "ImageLabel" | "ImageButton" => props::enum_value(instance, "AutomaticSize", 0) == 0 && props::enum_value(instance, "SizeConstraint", 0) == 0,
			class => matches!(class, "Folder" | "UICorner" | "UIStroke" | "UIGradient"),
		});
	let mut found = Vec::new();
	let mut stack = vec![(gui, Vec::new(), Vec::new())];
	while let Some((referent, placement, clips)) = stack.pop() {
		for &child in document.dom.get_by_ref(referent).map(Instance::children).unwrap_or_default() {
			let Some(item) = document.dom.get_by_ref(child) else {
				continue;
			};
			if item.class == "Folder" {
				stack.push((child, placement.clone(), clips.clone()));
				continue;
			}
			if !props::class_is_a(item.class.as_str(), "GuiObject") || !props::bool(item, "Visible", true) {
				continue;
			}
			let mut own = placement.clone();
			own.push(Placement::of(item));
			if let Some(picture) = pictured(document, item) {
				found.push(Viewport {
					placement: own.clone(),
					tint: frame_tint(item).map(eight_bits),
					scene: NO_WORLD.clone(),
					kind: ViewportKind::Image(picture),
					corner_radius: corner_radius(document, item),
					clips: clips.clone(),
					rotation: props::f32(item, "Rotation", 0.0),
					frame: child,
				});
			} else if let Some((shape, tint)) = shaped(document, item, letters || cut, cut) {
				found.push(Viewport {
					placement: own.clone(),
					tint,
					scene: NO_WORLD.clone(),
					kind: ViewportKind::Shape(shape),
					corner_radius: corner_radius(document, item),
					clips: clips.clone(),
					rotation: props::f32(item, "Rotation", 0.0),
					frame: child,
				});
			}
			let clips_own = props::bool(item, "ClipsDescendants", false);
			let plain = !matches!(item.class.as_str(), "CanvasGroup" | "ScrollingFrame") && (!clips_own || cut && clipping(item)) && props::f32(item, "Rotation", 0.0) == 0.0;
			if plain {
				let mut clips = clips.clone();
				clips.extend(clips_own.then_some(own.len()));
				stack.push((child, own, clips));
			}
		}
	}
	if found.is_empty() || found.len() > PICTURES {
		return (Vec::new(), 0);
	}
	let (images, shapes): (Vec<Viewport>, Vec<Viewport>) = found.iter().cloned().partition(|picture| matches!(picture.kind, ViewportKind::Image(_)));
	let [images, shapes] = [images, shapes].map(|pictures| pictures.iter().map(|picture| picture.frame).collect::<Vec<Ref>>());
	let at = |frame: Ref| order.iter().position(|&referent| referent == frame);
	found.sort_by_key(|picture| at(picture.frame));
	// how much the GUI draws after each besides the images and the shapes (after a background, its own object's text first)
	let others = |drawn: &[Ref]| {
		drawn.iter().filter(|&referent| if shapes.contains(referent) { class(referent) == "TextLabel" } else { draws_own(&document.dom, *referent, images.contains(referent)) }).count()
	};
	let after = |frame: Ref| others(&order[at(frame).map_or(order.len(), |at| at + usize::from(!shapes.contains(&frame)))..]);
	let mut contents: Vec<usize> = found.iter().map(|picture| after(picture.frame)).filter(|&count| count > 0).collect();
	contents.sort_unstable();
	contents.dedup();
	if contents.len() > PICTURES_UNDER_CONTENT {
		return (Vec::new(), 0);
	}
	let all = others(&order);
	let under = if all > 0 { found.iter().take_while(|picture| after(picture.frame) == all).count() } else { 0 };
	for picture in &mut found[under..] {
		if after(picture.frame) == 0 {
			continue;
		}
		let (content, files, text) = match over_content(document, gui, picture.frame, &images, &shapes, strokes_apart, global) {
			Some(Ok((bytes, files, text))) => {
				let hash = fnv1a(&bytes);
				((Arc::new(bytes), hash), files, text)
			}
			Some(Err(error)) => {
				warnings.push(format!("{}: could not serialise what draws over it (drawn with the GUI's own): {error}", document.path_of(picture.frame)));
				return (Vec::new(), 0);
			}
			None => continue,
		};
		match &mut picture.kind {
			ViewportKind::Image(image) => (image.over, image.over_local_files, image.over_text) = (Some(content), files, text),
			ViewportKind::Shape(shape) => (shape.over, shape.over_local_files, shape.over_text) = (Some(content), files, text),
			ViewportKind::Window | ViewportKind::Framed(_) => {}
		}
	}
	(found, under)
}

/// A Frame's or TextLabel's background when it is drawn as a shape of its own, with its colour and opacity: a rounded or a turned
/// one, one with a stroke round it, and with `plain` a square one; one that clips what it holds only with
/// `clipping`. `None` when it draws none or r-interface draws it: one with a
/// gradient of another kind than a plain linear one or with a stroke, a shadow, a BorderSizePixel, corners of more than one radius, or a stroke of another kind than Roblox's default round
/// a square one.
fn shaped(document: &Document, item: &Instance, plain: bool, clipping: bool) -> Option<(Shaped, [f32; 4])> {
	if !matches!(item.class.as_str(), "Frame" | "TextLabel") || props::enum_value(item, "Style", 0) != 0 || props::bool(item, "ClipsDescendants", false) && !clipping {
		return None;
	}
	let opacity = 1.0 - props::f32(item, "BackgroundTransparency", 0.0).clamp(0.0, 1.0);
	let (mut stroke, mut rounded, mut holds) = (None, false, false);
	for child in item.children().iter().filter_map(|&child| document.dom.get_by_ref(child)) {
		match child.class.as_str() {
			"UICorner" => {
				let radii = ["TopLeftRadius", "TopRightRadius", "BottomLeftRadius", "BottomRightRadius"].map(|name| child.properties.get(&rbx_dom_weak::ustr(name)));
				if rounded || radii.iter().any(|radius| *radius != radii[0]) {
					return None;
				}
				rounded = true;
			}
			"UIShadow" => return None,
			"UIStroke" if is_border(&document.dom, child) && props::bool(child, "Enabled", true) && props::f32(child, "Transparency", 0.0) < 1.0 => {
				let usual = ["BorderStrokePosition", "LineJoinMode", "StrokeSizingMode"].iter().all(|name| props::enum_value(child, name, 0) == 0);
				if stroke.is_some() || !usual || !child.children().is_empty() {
					return None;
				}
				let color = props::color(child, "Color", Vec3::ZERO);
				stroke = Some(Stroke { color: color.to_array().map(eight_bits), opacity: eight_bits(1.0 - props::f32(child, "Transparency", 0.0).max(0.0)), thickness: props::f32(child, "Thickness", 1.0) });
			}
			class => holds |= props::class_is_a(class, "GuiObject") || class == "Folder",
		}
	}
	let rotation = props::f32(item, "Rotation", 0.0);
	let stroke = stroke.filter(|stroke| stroke.thickness > 0.0);
	let gradient = gradient(document, item);
	if gradient.is_some() && (stroke.is_some() || !plain_gradients(document, item)) {
		return None;
	}
	// (a client gives a quarter turn no soft edge; a stroke goes over what its object holds)
	if rotation != 0.0 && rotation % 90.0 == 0.0 || stroke.is_some() && (rounded || rotation != 0.0 || holds) || opacity > 0.0 && props::i32(item, "BorderSizePixel", 1) > 0 {
		return None;
	}
	if !(plain || rounded || rotation != 0.0 || stroke.is_some() || gradient.is_some()) || opacity <= 0.0 && stroke.is_none() {
		return None;
	}
	let color = props::color(item, "BackgroundColor3", Vec3::new(163.0, 162.0, 165.0) / 255.0);
	Some((Shaped { stroke, gradient, over: None, over_local_files: Vec::new(), over_text: false }, [color.x, color.y, color.z, opacity].map(eight_bits)))
}

/// What an ImageLabel or ImageButton draws from its own texture; `None` when it draws no image or r-interface draws it
/// ([`pictures`]).
fn pictured(document: &Document, item: &Instance) -> Option<Pictured> {
	if !is_image(item) || props::f32(item, "ImageTransparency", 0.0) >= 1.0 || !plain_gradients(document, item) {
		return None;
	}
	let image = props::content(item, &["ImageContent", "Image"]).filter(|image| !image.trim().is_empty())?;
	let fit = match props::enum_value(item, "ScaleType", 0) {
		0 => ImageFit::Stretch,
		2 => ImageFit::Tile(props::udim2(item, "TileSize").unwrap_or([1.0, 0.0, 1.0, 0.0])),
		3 => ImageFit::Fit,
		4 => ImageFit::Crop,
		_ => return None,
	};
	// (a stroke or a shadow is drawn round the image, over its edge)
	if item.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).any(|child| matches!(child.class.as_str(), "UIStroke" | "UIShadow")) {
		return None;
	}
	let ([x, y], [width, height]) = (props::vec2(item, "ImageRectOffset", [0.0; 2]), props::vec2(item, "ImageRectSize", [0.0; 2]));
	let part = (width != 0.0 && height != 0.0).then_some([x, y, width, height]);
	let pixelated = props::enum_value(item, "ResampleMode", 0) == 1;
	Some(Pictured { image, fit, part, pixelated, over: None, over_local_files: Vec::new(), over_text: false, gradient: gradient(document, item) })
}

/// Whether a GuiObject may draw something of its own besides its image when that one is drawn apart (`apart`).
fn draws_own(dom: &WeakDom, referent: Ref, apart: bool) -> bool {
	dom.get_by_ref(referent).is_some_and(|instance| {
		!(apart || instance.class == "Frame")
			|| props::f32(instance, "BackgroundTransparency", 0.0) < 1.0
			|| instance.children().iter().filter_map(|&child| dom.get_by_ref(child)).any(|child| matches!(child.class.as_str(), "UIStroke" | "UIShadow"))
	})
}

/// The ViewportFrames [`viewports`] met: the ones it read a viewport from, in their order, and every one its place in the
/// GUI shows.
#[derive(Default)]
struct Frames {
	drawn: Vec<Ref>,
	reached: Vec<Ref>,
}

/// A ViewportFrame's `ImageColor3` and its image's opacity.
fn frame_tint(frame: &Instance) -> [f32; 4] {
	let color = props::color(frame, "ImageColor3", Vec3::ONE);
	[color.x, color.y, color.z, 1.0 - props::f32(frame, "ImageTransparency", 0.0).clamp(0.0, 1.0)]
}

/// A ViewportFrame's world as it draws it, and the camera it shows it by (its place and field of view; none for a window, in
/// a GUI that draws `windows`). `None` when the frame draws no world.
#[allow(clippy::type_complexity)]
/// `parts_only`: as [`super::extract::extract_roots_with`] (the world as drawn, without what its emitters would warn of).
#[allow(clippy::too_many_arguments)]
fn frame_world(document: &Document, frame: Ref, item: &Instance, windows: bool, skeletons: &mut Skeletons, parts_only: bool, warnings: &mut Vec<String>) -> Option<(Arc<Scene>, Option<FrameCamera>)> {
	// a window, else the frame's own camera (what draws over it is found once its world draws)
	let camera = if is_window(document, frame) {
		if !windows {
			return None;
		}
		None
	} else {
		Some(frame_camera(document, item).filter(|_| frame_tint(item)[3] > 0.0)?)
	};
	let lighting = ViewportLighting {
		ambient: props::color(item, "Ambient", Vec3::splat(200.0 / 255.0)),
		light_color: props::color(item, "LightColor", Vec3::splat(140.0 / 255.0)),
		light_direction: props::vec3(item, "LightDirection", Vec3::NEG_ONE),
		// a Sky child: the sky's light and reflections in its world, at full strength
		// (environment::VIEWPORT_SKY, docs https://create.roblox.com/docs/ui/viewport-frames)
		sky: super::environment::Environment::viewport_sky(document, item),
	};
	let roots: Vec<Ref> = item.children().iter().copied().filter(|&root| document.dom.get_by_ref(root).is_some_and(|root| !is_gui(root))).collect();
	let mut scene = super::extract::extract_roots_with(document, &roots, skeletons, parts_only);
	scene.in_viewport_frame(lighting);
	// (the emitters' names and families, which a ViewportFrame draws none of)
	scene.lineage.clear();
	warnings.append(&mut scene.warnings);
	// Glass draws as in the world, opaque at Transparency 0 (Studio captures: Glass, Plastic,
	// Neon and five more materials alike in a window). What hides the walls of an
	// effect's rift and crater is their meshes' vertex alpha 0: a hole through the frame's
	// background that still hides what is behind it, their decals drawn over it (render::guis)
	scene.parts.retain(|part| part.transparency < 1.0 || !part.decals.is_empty());
	if camera.is_some() && scene.parts.is_empty() {
		return None;
	}
	Some((Arc::new(scene), camera))
}

/// Whether a live scene keeps its GUIs' ViewportFrame worlds apart ([`GuiWorlds`]) and reads them with its own joints.
/// `R_OBJECT_GUI_WORLDS=0`: a change in one reads its whole GUI again, and the joints of the whole place for each.
pub(crate) fn worlds_kept() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("R_OBJECT_GUI_WORLDS").map_or(true, |value| value != "0"))
}

/// What a GUI's ViewportFrames were read from, so that a change in one's world reads that world again and nothing else of
/// the GUI: the GUI's own content leaves every world out ([`content`]), and a world changes nothing else of its frame but the
/// camera in it.
pub(crate) struct GuiWorlds {
	frames: Frames,
	/// What is in a ViewportFrame's world, and the frame
	pub(crate) inside: std::collections::HashMap<Ref, Ref, foldhash::fast::RandomState>,
}

impl GuiWorlds {
	fn new(document: &Document, gui: Ref, frames: Frames) -> Self {
		let mut inside: std::collections::HashMap<Ref, Ref, foldhash::fast::RandomState> = Default::default();
		// (each instance with the frame whose world it is in)
		let mut stack = vec![(gui, None)];
		while let Some((referent, world)) = stack.pop() {
			let Some(instance) = document.dom.get_by_ref(referent) else {
				continue;
			};
			if let Some(frame) = world {
				inside.insert(referent, frame);
			}
			for &child in instance.children() {
				let entered = instance.class == "ViewportFrame" && document.dom.get_by_ref(child).is_some_and(|child| !is_gui(child));
				stack.push((child, world.or(entered.then_some(referent))));
			}
		}
		Self { frames, inside }
	}

	/// `gui` with the world of `frame` read again. False when that changes more than the frame's world and its camera (what
	/// the GUI draws of it comes or goes, a problem to report): the GUI is to be read whole.
	pub(crate) fn update(&self, document: &Document, gui: &mut Gui, frame: Ref, skeletons: &mut Skeletons) -> bool {
		// (a frame its GUI hides: what shows it again reads the GUI)
		if !self.frames.reached.contains(&frame) {
			return true;
		}
		let Some(item) = document.dom.get_by_ref(frame) else {
			return false;
		};
		let mut warnings = Vec::new();
		// (its emitters unread: what they warn of was said when the GUI was read whole)
		let world = frame_world(document, frame, item, matches!(gui.kind, GuiKind::Surface(_)), skeletons, true, &mut warnings);
		if !warnings.is_empty() {
			return false;
		}
		match (self.frames.drawn.iter().position(|&drawn| drawn == frame), world) {
			(None, None) => true,
			(Some(at), Some((scene, camera))) => {
				let viewport = &mut gui.viewports[at];
				match (&mut viewport.kind, camera) {
					(ViewportKind::Window, None) => {}
					(ViewportKind::Framed(framed), Some((camera, fov, instance))) => (framed.camera, framed.fov, framed.instance) = (camera, fov, instance),
					_ => return false,
				}
				viewport.scene = scene;
				true
			}
			_ => false,
		}
	}
}

/// What a frame's camera may show, wider than any view of it: its eye, the way it looks and the half angle of a cone round
/// that holding the whole view at any window shape up to 3:1, and a margin. A GUI wholly outside it draws nothing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ViewCone {
	eye: Vec3,
	forward: Vec3,
	cos: f32,
}

impl ViewCone {
	/// The cone of a camera at `cframe` (a CFrame's 12 components) and vertical field of view `fov` (degrees); `None` for
	/// one that is not a camera.
	pub(crate) fn of(cframe: [f32; 12], fov: f32) -> Option<Self> {
		let c = cframe;
		let eye = Vec3::new(c[0], c[1], c[2]);
		// (looks down -Z)
		let forward = -Vec3::new(c[5], c[8], c[11]);
		let half = ((fov.to_radians() * 0.5).tan() * (1.0f32 + 9.0).sqrt()).atan() + 10f32.to_radians();
		(eye.is_finite() && forward.is_finite() && forward.length() > 0.5 && half.is_finite()).then(|| Self { eye, forward: forward.normalize(), cos: half.min(std::f32::consts::FRAC_PI_2).cos() })
	}

	/// Whether a sphere at `center` of `radius` may be in view.
	fn sees(&self, center: Vec3, radius: f32) -> bool {
		let to = center - self.eye;
		let distance = to.length();
		// (inside the sphere, or a distance or radius that is no number: it may show)
		if distance <= radius || !distance.is_finite() || !radius.is_finite() {
			return true;
		}
		// (the angle to the centre less the sphere's angular radius, within the cone's half angle)
		let angle = (to.dot(self.forward) / distance).clamp(-1.0, 1.0).acos() - (radius / distance).asin();
		angle <= self.cos.acos()
	}

	/// Whether `gui` may show in this frame: a SurfaceGui by its face, a BillboardGui by its adornee and a box as large as it
	/// may be drawn; anything else (a ScreenGui) always.
	pub(crate) fn shows(&self, gui: &Gui) -> bool {
		match &gui.kind {
			GuiKind::Surface(surface) => {
				let center = surface.point(0.5, 0.5);
				self.sees(center, surface.point(0.0, 0.0).distance(center) + 1.0)
			}
			GuiKind::Billboard(billboard) => {
				let adornee: f32 = billboard.half_axes.iter().map(|axis| axis.length()).sum();
				let [x_studs, _, y_studs, _] = billboard.size;
				// (pixel sizes and offsets grow as the camera nears: the cone's margin and the near side, where it shows anyway)
				let radius = adornee + (x_studs.abs() + y_studs.abs()) + billboard.camera_offset.length() + billboard.extents_offset.length() * adornee.max(1.0) + billboard.world_offset.length() + 8.0;
				self.sees(billboard.anchor, radius)
			}
			_ => true,
		}
	}
}

/// Whether a live scene leaves the worlds of GUIs out of view as they were until they come into view (`R_OBJECT_GUI_WORLDS_LAZY=0`:
/// read in every frame they change).
pub(crate) fn worlds_lazy() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("R_OBJECT_GUI_WORLDS_LAZY").map_or(true, |value| value != "0"))
}

/// Whether a ViewportFrame in `gui` holds a skinned part, which reads the joints.
pub(crate) fn reads_joints(document: &Document, gui: Ref) -> bool {
	let mut stack = vec![(gui, false)];
	while let Some((referent, in_frame)) = stack.pop() {
		let Some(instance) = document.dom.get_by_ref(referent) else {
			continue;
		};
		if in_frame && instance.class == "MeshPart" && props::bool(instance, "HasSkinnedMesh", false) {
			return true;
		}
		let in_frame = in_frame || instance.class == "ViewportFrame";
		stack.extend(instance.children().iter().map(|&child| (child, in_frame)));
	}
	false
}

/// A ViewportFrame's first UICorner's radius (scale, offset): its TopLeftRadius, which files from a
/// current engine keep the radius in (r-interface reads the four corners), else its CornerRadius, else Roblox's
/// default (0, 8).
fn corner_radius(document: &Document, frame: &Instance) -> Option<[f32; 2]> {
	let corner = frame.children().iter().filter_map(|&child| document.dom.get_by_ref(child)).find(|child| child.class == "UICorner")?;
	// what the file holds (props::udim falls back to the reflection database's default)
	let held = |name: &str| match corner.properties.get(&rbx_dom_weak::ustr(name)) {
		Some(rbx_dom_weak::types::Variant::UDim(value)) => Some([value.scale, value.offset as f32]),
		_ => None,
	};
	Some(held("TopLeftRadius").or_else(|| held("CornerRadius")).unwrap_or([0.0, 8.0]))
}

/// A Model's box as a Roblox client's `Model:GetBoundingBox()` gives it: turned as the model's pivot
/// ([`beams::model_pivot`]), centred on the box its parts' Size boxes fill in those axes; and its half
/// size. Without parts, the pivot and no size.
fn model_box(document: &Document, referent: Ref) -> (Affine3A, Vec3) {
	let pivot = beams::model_pivot(document, referent);
	let to_pivot = pivot.matrix3.transpose();
	let (mut low, mut high) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
	let mut stack = vec![referent];
	while let Some(current) = stack.pop() {
		let Some(instance) = document.dom.get_by_ref(current) else {
			continue;
		};
		stack.extend(instance.children().iter().copied());
		if !props::is_a(instance, "BasePart") {
			continue;
		}
		let Some(cframe) = props::cframe(instance, "CFrame") else {
			continue;
		};
		// the part's centre in the pivot's axes and how far its box reaches along each
		let half = glam::Vec3A::from(props::vec3(instance, "Size", Vec3::new(4.0, 1.0, 2.0)) * 0.5);
		let centre = Vec3::from(to_pivot * cframe.translation);
		let reach = Vec3::from((to_pivot * cframe.matrix3).abs() * half);
		low = low.min(centre - reach);
		high = high.max(centre + reach);
	}
	if low.x > high.x {
		return (pivot, Vec3::ZERO);
	}
	(Affine3A { matrix3: pivot.matrix3, translation: pivot.matrix3 * glam::Vec3A::from((low + high) * 0.5) }, (high - low) * 0.5)
}

/// Where a BillboardGui sits: its Adornee, else its parent: a part (its CFrame and half its Size), an
/// attachment (its world CFrame, no size) or a model (its box, [`model_box`]). Returns that frame and
/// half size, its offsets' axes and units ([`BillboardGui`]). A Roblox 0.747 client places a billboard
/// on a Model whether the Model is its Adornee or its parent (Adornee nil): at the centre of the box
/// `GetBoundingBox` gives, turned as the pivot (the PrimaryPart's CFrame times its PivotOffset, else
/// WorldPivot), not at the pivot, the PrimaryPart or the parts' world box; at the pivot when the model
/// has no parts; nested models' and Folders' parts count; it follows the parts as they move. Its
/// StudsOffsetWorldSpace and ExtentsOffsetWorldSpace (times half the size) are in the adornee's own
/// axes, a part's, an attachment's or the box's, not the world's; ExtentsOffset counts the box's half
/// axes. Sim probes, two takes each to the pixel: 17 models (turned by their WorldPivot, a PrimaryPart
/// or a turned PivotOffset, pivots moved off the parts, nested, in a Folder, empty, moved by a part, by
/// PivotTo and by WorldPivot) seen from two sides, the anchor within 0.02 studs of the box's centre (the
/// world box missed a turned model's by up to 1.6); offsets on three turned models, a turned part and an
/// attachment within 0.7 px (in world axes, off by 27 to 151 px).
fn billboard_anchor(document: &Document, instance: &Instance) -> Option<(Affine3A, Vec3)> {
	let target = props::reference(instance, "Adornee").unwrap_or_else(|| instance.parent());
	let adornee = document.dom.get_by_ref(target)?;
	if props::is_a(adornee, "BasePart") {
		return Some((props::cframe(adornee, "CFrame")?, props::vec3(adornee, "Size", Vec3::new(4.0, 1.0, 2.0)) * 0.5));
	}
	if props::is_a(adornee, "Attachment") {
		return beams::world_cframe(document, target).map(|cframe| (cframe, Vec3::ZERO));
	}
	// Workspace is a Model by class (unmeasured: not drawn)
	if props::is_a(adornee, "Model") && adornee.class != "Workspace" {
		return Some(model_box(document, target));
	}
	None
}

/// A BillboardGui following `frame`, a box of half size `half` (zero for an attachment).
fn billboard(instance: &Instance, frame: Affine3A, half: Vec3) -> BillboardGui {
	// both turn with the adornee, though their page says "relative to the global axes" (recorded: [`billboard_anchor`])
	let offset = props::vec3(instance, "StudsOffsetWorldSpace", Vec3::ZERO) + props::vec3(instance, "ExtentsOffsetWorldSpace", Vec3::ZERO) * half;
	BillboardGui {
		anchor: Vec3::from(frame.translation),
		half_axes: [Vec3::from(frame.matrix3.x_axis) * half.x, Vec3::from(frame.matrix3.y_axis) * half.y, Vec3::from(frame.matrix3.z_axis) * half.z],
		size: props::udim2(instance, "Size").unwrap_or([0.0; 4]),
		size_offset: props::vec2(instance, "SizeOffset", [0.0; 2]),
		camera_offset: props::vec3(instance, "StudsOffset", Vec3::ZERO),
		extents_offset: props::vec3(instance, "ExtentsOffset", Vec3::ZERO),
		world_offset: frame.transform_vector3(offset),
	}
}

/// BillboardGui.PlayerToHideFrom: "Used by scripts to hide the BillboardGui from a specific player". The picture is the
/// local player's: the first recorded Player, as for name tags.
fn hidden_from_local_player(document: &Document, instance: &Instance) -> bool {
	props::reference(instance, "PlayerToHideFrom").is_some_and(|player| recorded_players(document).first().is_some_and(|local| local.referent() == player))
}

/// The world placement (`GuiKind::Surface` or `GuiKind::Billboard`) of a SurfaceGui or BillboardGui by its adornee's
/// transform now; else why nothing is drawn of it, and what warns of that.
pub(super) fn world_gui_kind(document: &Document, instance: &Instance) -> Result<GuiKind, (&'static str, Option<&'static str>)> {
	if !props::bool(instance, "Enabled", true) {
		return Err(("disabled", None));
	}
	match instance.class.as_str() {
		"SurfaceGui" => {
			let target = props::reference(instance, "Adornee").unwrap_or_else(|| instance.parent());
			let Some(part) = document.dom.get_by_ref(target).filter(|part| props::is_a(part, "BasePart")) else {
				return Err(("no BasePart adornee", Some("SurfaceGui without a part to draw on (not drawn)")));
			};
			if !beams::drawn(document, target) {
				return Err(("adornee not in world", None));
			}
			let Some(cframe) = props::cframe(part, "CFrame") else {
				return Err(("adornee has no CFrame", None));
			};
			let size = props::vec3(part, "Size", Vec3::new(4.0, 1.0, 2.0));
			let face = props::enum_value(instance, "Face", 5).min(5);
			// FixedSize: CanvasSize; PixelsPerStud: the face's size in studs times PixelsPerStud
			// (a 5.3 x 3.7 face at 50 reads AbsoluteSize 265, 185)
			let canvas = if props::enum_value(instance, "SizingMode", 0) == 1 {
				let pixels_per_stud = props::f32(instance, "PixelsPerStud", 50.0);
				face_size(size, face).map(|studs| studs * pixels_per_stud)
			} else {
				props::vec2(instance, "CanvasSize", [800.0, 600.0])
			};
			if canvas[0] <= 0.0 || canvas[1] <= 0.0 {
				return Err(("zero canvas size", None));
			}
			Ok(GuiKind::Surface(SurfaceGui { cframe, size, face, canvas, z_offset: props::f32(instance, "ZOffset", 0.0) }))
		}
		"BillboardGui" => {
			if hidden_from_local_player(document, instance) {
				return Err(("hidden from the local player (PlayerToHideFrom)", None));
			}
			let Some((frame, half)) = billboard_anchor(document, instance) else {
				return Err(("no part, attachment or model adornee", Some("BillboardGui without a part, attachment or model to follow (not drawn)")));
			};
			Ok(GuiKind::Billboard(billboard(instance, frame, half)))
		}
		_ => Err(("not a world GUI", None)),
	}
}

/// A SurfaceGui, BillboardGui or ScreenGui as drawn, or `None` when Studio draws nothing for it
/// (recording why in `skipped`).
pub fn read(document: &Document, referent: Ref, instance: &Instance, warnings: &mut Vec<String>, skipped: &mut Vec<SkippedGui>) -> Option<Gui> {
	read_with(document, referent, instance, &mut Skeletons::default(), warnings, skipped)
}

/// [`read`], its ViewportFrames' worlds read with the `skeletons` a walk shares.
pub(crate) fn read_with(document: &Document, referent: Ref, instance: &Instance, skeletons: &mut Skeletons, warnings: &mut Vec<String>, skipped: &mut Vec<SkippedGui>) -> Option<Gui> {
	read_inner(document, referent, instance, skeletons, warnings, skipped, false, false).map(|read| read.gui)
}

/// A GUI read, with what a kept walk keeps of it to take its changes in place.
pub(crate) struct ReadGui {
	pub(crate) gui: Gui,
	/// Of a GUI without ViewportFrames that r-interface draws in process
	pub(crate) patch: Option<GuiPatchCache>,
	/// Of a GUI with ViewportFrames
	pub(crate) worlds: Option<GuiWorlds>,
}


/// Like [`read`], with `keep` also returning an incremental [`GuiPatchCache`] for pure 2D world GUIs
/// so subsequent descendant property changes patch `GuiDom` and `base_content_hash` in place, and the [`GuiWorlds`] of one
/// with `ViewportFrame`s. `direct_world`: a world GUI without ViewportFrames is kept as its pruned DOM's hash, without its
/// serialised bytes, for an in-process `r-interface` that draws it from [`GuiDom`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn read_inner(
	document: &Document,
	referent: Ref,
	instance: &Instance,
	skeletons: &mut Skeletons,
	warnings: &mut Vec<String>,
	skipped: &mut Vec<SkippedGui>,
	direct_world: bool,
	keep: bool,
) -> Option<ReadGui> {
	let path = document.path_of(referent);
	if !props::bool(instance, "Enabled", true) {
		skipped.push(SkippedGui { path, reason: "disabled".into() });
		return None;
	}
	let kind = match instance.class.as_str() {
		// only a PlayerGui's (a place's StarterGui's are its copies there): a ScreenGui anywhere else (the
		// Workspace, a model) draws nothing
		"ScreenGui" => {
			if !document.dom.get_by_ref(instance.parent()).is_some_and(|parent| parent.class == "PlayerGui" || (parent.class == "StarterGui" && document.starter_guis().contains(&referent))) {
				skipped.push(SkippedGui { path, reason: "ScreenGui outside PlayerGui".into() });
				return None;
			}
			// IgnoreGuiInset is a view of ScreenInsets: off is CoreUISafeInsets (2), on DeviceSafeInsets (1)
			// (a file without ScreenInsets, an older one, keeps IgnoreGuiInset alone)
			let fallback = if props::bool(instance, "IgnoreGuiInset", false) { 1 } else { 2 };
			let insets = match instance.properties.get(&rbx_dom_weak::ustr("ScreenInsets")) {
				Some(Variant::Enum(value)) => value.to_u32(),
				_ => fallback,
			};
			let area = match insets {
				2 => ScreenArea::BelowTopBar,
				3 => ScreenArea::TopBar,
				_ => ScreenArea::Whole,
			};
			GuiKind::Screen(ScreenGui { display_order: props::i32(instance, "DisplayOrder", 0), area })
		}
		_ => match world_gui_kind(document, instance) {
			Ok(kind) => kind,
			Err((reason, warning)) => {
				warnings.extend(warning.map(|warning| format!("{path}: {warning}")));
				skipped.push(SkippedGui { path, reason: reason.into() });
				return None;
			}
		},
	};
	let clips = props::bool(instance, "ClipsDescendants", false);
	let allow_solid_fill = match &kind {
		GuiKind::Screen(screen) => screen.area == ScreenArea::Whole,
		GuiKind::Surface(_) | GuiKind::Billboard(_) => clips,
		_ => false,
	};
	let z_index_behavior = props::enum_value(instance, "ZIndexBehavior", 0);
	// windows are a SurfaceGui's alone; a ScreenGui's frames are framed as a billboard's are, its world
	// through the frame's own camera (a portal arm drawn over the screen by a camera that follows the
	// player's)
	let (mut viewports, frames) = viewports(document, referent, matches!(kind, GuiKind::Surface(_)), z_index_behavior == 0, skeletons, warnings);
	// (a BillboardGui whose image is kept as it changes size, [`Gui::scale_invariant`], stays one image)
	let panel = frames.reached.is_empty()
		&& match &kind {
			GuiKind::Surface(_) => true,
			GuiKind::Billboard(billboard) => !(clips && billboard.size[1] == 0.0 && billboard.size[3] == 0.0 && analyze_gui_2d(&document.dom, referent, false, true).1),
			_ => false,
		};
	let worlds = (keep && worlds_kept() && !frames.reached.is_empty()).then(|| GuiWorlds::new(document, referent, frames));
	let mut under = 0;
	let mut text_stroke = (panel && matches!(kind, GuiKind::Surface(_))).then(|| text_stroke(&document.dom, referent, z_index_behavior == 0)).flatten();
	let read = loop {
		if panel {
			(viewports, under) = pictures(document, referent, z_index_behavior == 0, text_stroke.is_some(), warnings);
		}
		// (the frames whose worlds or images are drawn, numbered in the content as in `viewports`)
		let drawn: Vec<Ref> = viewports.iter().map(|viewport| viewport.frame).collect();
		let shapes: Vec<Ref> = viewports.iter().filter(|viewport| matches!(viewport.kind, ViewportKind::Shape(_))).map(|viewport| viewport.frame).collect();
		let allow_scale_invariant = viewports.is_empty() && clips && matches!(&kind, GuiKind::Billboard(bb) if bb.size[1] == 0.0 && bb.size[3] == 0.0);
		let allow_text = !viewports.iter().any(Viewport::has_world) && matches!(kind, GuiKind::Surface(_));
		let direct_dom_only = direct_world && viewports.is_empty() && matches!(kind, GuiKind::Surface(_) | GuiKind::Billboard(_));
		// (a patch would write a changed TextStroke into the image's own content)
		let build_patch = keep && direct_world && text_stroke.is_none();
		let read = content(document, referent, &drawn, &shapes, text_stroke.is_some(), allow_solid_fill, allow_scale_invariant, allow_text, direct_dom_only, build_patch);
		// a stroke is drawn apart where every image of the GUI holds letters and nothing else
		let letters = |content: &GuiContent| content.text == Some(TextPanel::Clear) && viewports.iter().all(|viewport| viewport.over().is_none() || viewport.over_text());
		if text_stroke.is_some() && !read.as_ref().is_ok_and(letters) {
			text_stroke = None;
			continue;
		}
		break read;
	};
	let GuiContent { bytes: content, base_hash: base_content_hash, dom, mut local_files, solid, scale_invariant, text, patch } = match read {
		Ok(result) => result,
		Err(error) => {
			warnings.push(format!("{path}: could not serialise the GUI (not drawn): {error}"));
			skipped.push(SkippedGui { path, reason: format!("serialization failed: {error}") });
			return None;
		}
	};
	// (a local image drawn from its own texture is one of the GUI's files as much as one r-interface draws)
	let pictured = viewports.iter().filter_map(|viewport| match &viewport.kind {
		ViewportKind::Image(image) => local_file_from_uri(&image.image),
		_ => None,
	});
	local_files.extend(pictured);
	local_files.sort();
	local_files.dedup();
	let (content_hash, _) = stamp_gui_hash(base_content_hash, &local_files);
	Some(ReadGui {
		gui: Gui {
			viewports,
			path,
			referent,
			kind,
			base_content_hash,
			content_hash,
			local_files,
			content: Arc::new(content),
			dom,
			light_influence: props::f32(instance, "LightInfluence", 0.0).clamp(0.0, 1.0),
			brightness: props::f32(instance, "Brightness", 1.0).max(0.0),
			always_on_top: props::bool(instance, "AlwaysOnTop", false),
			max_distance: props::f32(instance, "MaxDistance", 0.0),
			clips,
			z_index_behavior,
			solid,
			scale_invariant,
			text,
			text_stroke,
			under,
		},
		patch,
		worlds,
	})
}

#[cfg(test)]
mod tests {
	use glam::{Affine3A, Vec3};
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{Enum, UDim, UDim2, Vector2, Vector3};

	use super::{GuiKind, NAME_EDGE_LIGHT, NAME_STROKE_GREY, Occlusion, Side, TextPanel, Viewer, name_edge};
	use crate::scene::build::{ModelBuilder, PartSpec, cframe};
	use std::sync::Arc;

	fn extract(model: ModelBuilder) -> crate::scene::Scene {
		crate::scene::extract::extract(&model.into_document())
	}

	#[test]
	fn only_text_on_a_solid_background_or_none_can_be_filtered_as_one_image() {
		let panel = |kind: &str, width: f32, extra: Option<&str>| {
			let mut model = ModelBuilder::new("Sign");
			let part = model.part(&PartSpec::default());
			let gui = model.child(part, InstanceBuilder::new(kind));
			let size = UDim2::new(UDim::new(width, 0), UDim::new(1.0, 0));
			let back = model.child(gui, InstanceBuilder::new("Frame").with_property("Size", size).with_property("BorderSizePixel", 0i32));
			model.child(back, InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32));
			if let Some(class) = extra {
				model.child(back, InstanceBuilder::new(class));
			}
			extract(model).guis[0].text
		};
		// (a background is drawn apart, [`super::Shaped`], and leaves the letters alone)
		assert_eq!(panel("SurfaceGui", 1.0, None), Some(TextPanel::Clear));
		assert_eq!(panel("SurfaceGui", 0.5, None), Some(TextPanel::Clear));
		assert_eq!(panel("BillboardGui", 1.0, None), None);
		for class in ["Frame", "ImageLabel", "UIStroke", "TextButton", "CanvasGroup"] {
			assert_eq!(panel("SurfaceGui", 1.0, Some(class)), None, "{class}");
		}
		// (a background's gradient goes with it)
		assert_eq!(panel("SurfaceGui", 1.0, Some("UIGradient")), Some(TextPanel::Clear));
		assert_eq!(panel("SurfaceGui", 1.0, Some("UIListLayout")), Some(TextPanel::Clear));
		// a label straight on the part, with a stroke round its letters, one round its box (drawn apart), and with a background
		let label = |background: f32, mode: Option<u32>| {
			let mut model = ModelBuilder::new("Sign");
			let part = model.part(&PartSpec::default());
			let gui = model.child(part, InstanceBuilder::new("SurfaceGui"));
			let label = model.child(gui, InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", background));
			if let Some(mode) = mode {
				model.child(label, InstanceBuilder::new("UIStroke").with_property("ApplyStrokeMode", Enum::from_u32(mode)));
			}
			extract(model).guis[0].text
		};
		assert_eq!(label(1.0, None), Some(TextPanel::Clear));
		assert_eq!(label(1.0, Some(0)), Some(TextPanel::Clear));
		assert_eq!(label(1.0, Some(1)), Some(TextPanel::Clear));
		assert_eq!(label(0.0, None), None);
	}

	/// The images of a GUI of class `kind` that are drawn from their own textures, when `fill` puts its objects in.
	fn pictured(kind: &str, fill: impl FnOnce(&mut ModelBuilder, rbx_dom_weak::types::Ref)) -> Vec<super::Pictured> {
		let mut model = ModelBuilder::new("Sign");
		let part = model.part(&PartSpec::default());
		let gui = model.child(part, InstanceBuilder::new(kind).with_property("Size", UDim2::new(UDim::new(4.0, 0), UDim::new(4.0, 0))));
		fill(&mut model, gui);
		let scene = extract(model);
		let pictures: Vec<_> = scene.guis[0]
			.viewports
			.iter()
			.filter_map(|viewport| match &viewport.kind {
				super::ViewportKind::Image(image) => Some(image.clone()),
				_ => None,
			})
			.collect();
		assert_eq!(pictures.len(), scene.guis[0].viewports.len());
		pictures
	}

	fn image_label(uri: &str) -> InstanceBuilder {
		InstanceBuilder::new("ImageLabel").with_property("ImageContent", rbx_dom_weak::types::Content::from_uri(uri))
	}

	#[test]
	fn a_surface_guis_images_are_drawn_from_their_own_textures() {
		let one = |kind: &str, label: InstanceBuilder| {
			pictured(kind, |model, gui| {
				model.child(gui, label);
			})
		};
		let a = || image_label("rbxasset://textures/a.png");
		let found = one("SurfaceGui", a());
		assert_eq!(found.len(), 1);
		assert_eq!((found[0].image.as_str(), found[0].fit, found[0].part, found[0].pixelated), ("rbxasset://textures/a.png", super::ImageFit::Stretch, None, false));
		assert!(found[0].over.is_none());
		assert_eq!(one("BillboardGui", a()).len(), 1);
		// what r-interface keeps: a 9-slice, no image, one that shows nothing
		assert!(one("SurfaceGui", a().with_property("ScaleType", Enum::from_u32(1))).is_empty());
		assert!(one("SurfaceGui", InstanceBuilder::new("ImageLabel")).is_empty());
		assert!(one("SurfaceGui", a().with_property("ImageTransparency", 1.0f32)).is_empty());
		assert!(one("SurfaceGui", a().with_property("Visible", false)).is_empty());
		// and one inside an object that turns or fades what it holds (one in a frame that clips is cut at its edges)
		let held = |holder: InstanceBuilder| {
			pictured("SurfaceGui", |model, gui| {
				let holder = model.child(gui, holder);
				model.child(holder, image_label("rbxasset://textures/a.png"));
			})
			.len()
		};
		assert_eq!(held(InstanceBuilder::new("Frame")), 1);
		assert_eq!(held(InstanceBuilder::new("Frame").with_property("ClipsDescendants", true)), 1);
		assert_eq!(held(InstanceBuilder::new("Frame").with_property("Rotation", 10.0f32)), 0);
		assert_eq!(held(InstanceBuilder::new("CanvasGroup")), 0);
	}

	#[test]
	fn what_a_surface_gui_draws_over_an_image_is_an_image_of_its_own() {
		let clear = |label: InstanceBuilder| label.with_property("BackgroundTransparency", 1.0f32);
		let a = || clear(image_label("rbxasset://textures/a.png"));
		let text = || clear(InstanceBuilder::new("TextLabel"));
		// two images with a label between them: the first lies under it, the GUI's own image, and the second has nothing over it
		let (under, over) = overs(|model, gui| {
			for object in [a(), text(), a()] {
				model.child(gui, object);
			}
		});
		assert_eq!((under, over), (1, vec![None, None]));
		// (the second one's background is over the first)
		assert_eq!(overs(|model, gui| {
			model.child(gui, a());
			model.child(gui, image_label("rbxasset://textures/b.png"));
		}), (1, vec![None, None]));
		// one between two labels: the second label is drawn over it once more
		let (under, over) = overs(|model, gui| {
			for object in [text(), a(), text()] {
				model.child(gui, object);
			}
		});
		assert_eq!((under, over.len(), over[0].is_some()), (0, 1, true));
		// ZIndex orders them
		let found = pictured("SurfaceGui", |model, gui| {
			model.child(gui, clear(image_label("rbxasset://textures/a.png")).with_property("ZIndex", 3i32));
			model.child(gui, clear(image_label("rbxasset://textures/b.png")));
		});
		assert_eq!(found[0].image, "rbxasset://textures/b.png");
		// more of them with a label of their own over each than the GUI has images for: r-interface draws all
		let many = |count: usize| {
			pictured("SurfaceGui", |model, gui| {
				for _ in 0..count {
					model.child(gui, clear(image_label("rbxasset://textures/a.png")));
					model.child(gui, clear(InstanceBuilder::new("TextLabel")));
				}
			})
			.len()
		};
		assert_eq!(many(super::PICTURES_UNDER_CONTENT), super::PICTURES_UNDER_CONTENT);
		assert_eq!(many(super::PICTURES_UNDER_CONTENT + 1), 0);
	}

	/// Of a SurfaceGui that `fill` puts its objects in: how many of what is drawn apart lie under its own image, and the content over
	/// each ([`super::Viewport::over`]).
	fn overs(fill: impl FnOnce(&mut ModelBuilder, rbx_dom_weak::types::Ref)) -> (usize, Vec<Option<u64>>) {
		let mut model = ModelBuilder::new("Sign");
		let part = model.part(&PartSpec::default());
		let gui = model.child(part, InstanceBuilder::new("SurfaceGui"));
		fill(&mut model, gui);
		let scene = extract(model);
		(scene.guis[0].under, scene.guis[0].viewports.iter().map(|viewport| viewport.over().map(|over| over.1)).collect())
	}

	#[test]
	fn a_billboard_guis_images_are_drawn_from_their_own_textures_unless_it_keeps_one_image_at_any_size() {
		let read = |clips: bool, size: UDim2, label: InstanceBuilder| {
			let mut model = ModelBuilder::new("Sign");
			let part = model.part(&PartSpec::default());
			let gui = model.child(part, InstanceBuilder::new("BillboardGui").with_property("Size", size).with_property("ClipsDescendants", clips));
			let label = label.with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0))).with_property("BackgroundTransparency", 1.0f32);
			model.child(gui, label);
			let scene = extract(model);
			(scene.guis[0].viewports.len(), scene.guis[0].scale_invariant)
		};
		let studs = UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0));
		let a = || image_label("rbxasset://textures/a.png");
		assert_eq!(read(false, studs, a()), (1, false));
		// clipped and sized in studs alone, its image is reused as it comes nearer
		assert_eq!(read(true, studs, a()), (0, true));
		assert_eq!(read(true, UDim2::new(UDim::new(4.0, 10), UDim::new(2.0, 0)), a()), (1, false));
	}

	/// The shapes of a SurfaceGui that `fill` puts its objects in ([`super::Shaped`]), with the text its own image holds.
	fn shapes(fill: impl FnOnce(&mut ModelBuilder, rbx_dom_weak::types::Ref)) -> (Vec<(super::Shaped, [f32; 4])>, Option<TextPanel>) {
		let mut model = ModelBuilder::new("Sign");
		let part = model.part(&PartSpec::default());
		let gui = model.child(part, InstanceBuilder::new("SurfaceGui"));
		fill(&mut model, gui);
		let scene = extract(model);
		let shapes = scene.guis[0].viewports.iter().filter_map(|viewport| match &viewport.kind {
			super::ViewportKind::Shape(shape) => Some((shape.clone(), viewport.tint)),
			_ => None,
		});
		(shapes.collect(), scene.guis[0].text)
	}

	#[test]
	fn a_surface_guis_rounded_turned_and_stroked_backgrounds_are_shapes() {
		let frame = || InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("BackgroundTransparency", 0.25f32);
		let one = |frame: InstanceBuilder, held: Vec<InstanceBuilder>| {
			let (found, _) = shapes(|model, gui| {
				let frame = model.child(gui, frame);
				for child in held {
					model.child(frame, child);
				}
			});
			assert!(found.len() < 2);
			found.into_iter().next()
		};
		let (corner, stroke) = (|| InstanceBuilder::new("UICorner"), || InstanceBuilder::new("UIStroke").with_property("Thickness", 3.0f32));
		assert!(one(frame(), vec![]).is_none());
		let (shape, tint) = one(frame(), vec![corner()]).unwrap();
		assert_eq!((shape.stroke, shape.over.is_none(), tint[3]), (None, true, 192.0 / 255.0));
		assert!(one(frame().with_property("Rotation", 10.0f32), vec![]).is_some());
		// with a gradient, which a client draws in steps of its own and r-interface keeps when it is not a plain one
		let gradient = || InstanceBuilder::new("UIGradient");
		let (shape, _) = one(frame(), vec![gradient()]).unwrap();
		assert!(shape.gradient.is_some());
		assert!(one(frame(), vec![corner(), gradient()]).is_some_and(|(shape, _)| shape.gradient.is_some()));
		assert!(one(frame(), vec![gradient().with_property("TileMode", Enum::from_u32(1))]).is_none());
		assert!(one(frame(), vec![gradient(), stroke()]).is_none());
		let (shape, _) = one(frame().with_property("BackgroundTransparency", 1.0f32), vec![stroke()]).unwrap();
		assert_eq!(shape.stroke, Some(super::Stroke { color: [0.0; 3], opacity: 1.0, thickness: 3.0 }));
		// what r-interface keeps
		assert!(one(frame().with_property("Rotation", 90.0f32), vec![]).is_none());
		assert!(one(frame().with_property("BackgroundTransparency", 1.0f32), vec![corner()]).is_none());
		assert!(one(frame().with_property("BorderSizePixel", 1i32), vec![corner()]).is_none());
		assert!(one(frame(), vec![corner(), stroke()]).is_none());
		assert!(one(frame(), vec![stroke().with_property("LineJoinMode", Enum::from_u32(2))]).is_none());
		assert!(one(frame(), vec![stroke().with_property("Enabled", false)]).is_none());
	}

	#[test]
	fn what_a_frame_clips_is_cut_at_its_edges_when_that_frame_places_itself() {
		let square = |scale: f32, at: f32| {
			let sides = |scale: f32| UDim2::new(UDim::new(scale, 0), UDim::new(scale, 0));
			InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32).with_property("Size", sides(scale)).with_property("Position", sides(at))
		};
		let read = |more: Option<InstanceBuilder>| {
			let mut model = ModelBuilder::new("Sign");
			let part = model.part(&PartSpec::default());
			let gui = model.child(part, InstanceBuilder::new("SurfaceGui"));
			let holder = model.child(gui, square(0.5, 0.25).with_property("ClipsDescendants", true));
			model.child(holder, square(1.0, 0.5));
			if let Some(more) = more {
				model.child(gui, more);
			}
			extract(model).guis[0].viewports.clone()
		};
		let found = read(None);
		assert_eq!(found.iter().map(|viewport| viewport.clips.clone()).collect::<Vec<_>>(), [vec![], vec![1]]);
		let whole = [0.0, 0.0, 400.0, 200.0];
		assert_eq!(found[1].clip(whole, [400.0, 200.0], 1.5), [0.25, 0.25, 0.75, 0.75]);
		assert!(found[0].clip(whole, [400.0, 200.0], 1.5)[0] < -1.0);
		// (its edges on the device's pixels: 25.25 of 101 GUI pixels)
		assert_eq!(found[1].clip([0.0, 0.0, 101.0, 101.0], [101.0, 101.0], 1.0)[0], 25.0 / 101.0);
		// a layout object or text beside it: r-interface draws them
		assert!(read(Some(InstanceBuilder::new("UIPadding"))).is_empty());
		assert!(read(Some(InstanceBuilder::new("TextLabel").with_property("BackgroundTransparency", 1.0f32))).iter().all(|viewport| viewport.clips.is_empty()));
	}

	#[test]
	fn a_gradient_is_drawn_from_both_its_sequences_keypoints_in_steps() {
		let gradient = |colors: &[(f32, f32)], transparency: &[(f32, f32)]| super::Gradient {
			rotation: 0.0,
			offset: [0.0; 2],
			colors: colors.iter().map(|&(time, value)| (time, [value, 0.0, 1.0])).collect(),
			transparency: transparency.to_vec(),
		};
		// two ends: 256 steps between them
		let (drawn, steps) = gradient(&[(0.0, 1.0), (1.0, 0.0)], &[(0.0, 0.0)]).drawn();
		assert_eq!((steps, drawn.colors.as_slice(), drawn.transparency.as_slice()), (256.0, &[(0.0, [1.0, 0.0, 1.0]), (1.0, [0.0, 0.0, 1.0])][..], &[(0.0, 0.0), (1.0, 0.0)][..]));
		// a keypoint of one in the middle of the other: the other's value there is a plain mix, its square in 8 bits
		let (drawn, steps) = gradient(&[(0.0, 1.0), (1.0, 0.0)], &[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)]).drawn();
		assert_eq!((steps, drawn.colors.len(), drawn.transparency[1]), (512.0, 3, (0.5, 1.0)));
		assert_eq!(drawn.colors[1].1[0], (64.0f32 / 255.0).sqrt());
		// uneven ones have no steps, and a hard stop stays as it is
		assert_eq!(gradient(&[(0.0, 1.0), (0.3, 0.5), (1.0, 0.0)], &[(0.0, 0.0)]).drawn().1, 0.0);
		let stop = gradient(&[(0.0, 1.0), (0.5, 1.0), (0.5, 0.0), (1.0, 0.0)], &[(0.0, 0.0)]);
		assert_eq!(stop.drawn(), (stop.clone(), 0.0));
	}

	#[test]
	fn a_text_stroke_is_drawn_apart_from_the_letters_it_goes_round() {
		let read = |clips: bool, labels: Vec<InstanceBuilder>| {
			let mut model = ModelBuilder::new("Sign");
			let part = model.part(&PartSpec::default());
			let gui = model.child(part, InstanceBuilder::new("SurfaceGui"));
			let whole = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
			let back = InstanceBuilder::new("Frame").with_property("Size", whole).with_property("BorderSizePixel", 0i32);
			let back = model.child(gui, back.with_property("ClipsDescendants", clips));
			for label in labels {
				model.child(back, label.with_property("BackgroundTransparency", 1.0f32));
			}
			let scene = extract(model);
			(scene.guis[0].text_stroke, scene.guis[0].text, scene.guis[0].viewports.len())
		};
		let label = || InstanceBuilder::new("TextLabel");
		let red = || label().with_property("TextStrokeTransparency", 0.5f32).with_property("TextStrokeColor3", rbx_dom_weak::types::Color3::new(1.0, 0.0, 0.0));
		assert_eq!(read(false, vec![label()]), (None, Some(TextPanel::Clear), 1));
		assert_eq!(read(false, vec![red(), red()]), (Some([1.0, 0.0, 0.0, 0.5]), Some(TextPanel::Clear), 1));
		// (what r-interface keeps: letters with two strokes or seen through, and any on a panel that is not drawn apart)
		assert_eq!(read(false, vec![red(), label()]), (None, Some(TextPanel::Clear), 1));
		assert_eq!(read(false, vec![red().with_property("TextTransparency", 0.5f32)]), (None, Some(TextPanel::Clear), 1));
		assert_eq!(read(true, vec![red()]), (None, Some(TextPanel::Solid), 0));
		assert_eq!(read(false, vec![red(), InstanceBuilder::new("TextButton")]).0, None);
		let rich = |text: &str| red().with_property("RichText", true).with_property("Text", text);
		assert!(read(false, vec![rich("<b>bold</b>")]).0.is_some());
		assert_eq!(read(false, vec![rich("<font transparency=\"0.6\">faint</font>")]).0, None);
	}

	#[test]
	fn the_backgrounds_beside_letters_are_shapes_and_leave_the_letters_alone() {
		let label = || InstanceBuilder::new("TextLabel").with_property("BorderSizePixel", 0i32);
		// a label's own background lies under its text, which the GUI's own image holds
		let one = |model: &mut ModelBuilder, gui| {
			model.child(gui, label());
		};
		let (found, text) = shapes(one);
		assert_eq!((found.len(), text), (1, Some(TextPanel::Clear)));
		assert_eq!(overs(one), (1, vec![None]));
		// two rows of a list: the text of both is over the first, the second's over the second
		let rows = |model: &mut ModelBuilder, gui| {
			model.child(gui, InstanceBuilder::new("UIListLayout"));
			model.child(gui, label());
			model.child(gui, label());
		};
		let (found, text) = shapes(rows);
		assert_eq!((found.len(), found[1].0.over_text, text), (2, true, Some(TextPanel::Clear)));
		let (under, over) = overs(rows);
		assert_eq!((under, over[0].is_none(), over[1].is_some()), (1, true, true));
		// two frames under one label are both under the GUI's own image; two over one label and under another share what is over them
		let plain = || InstanceBuilder::new("Frame").with_property("BorderSizePixel", 0i32);
		let letters = || label().with_property("BackgroundTransparency", 1.0f32);
		assert_eq!(overs(|model, gui| {
			for object in [plain(), plain(), letters()] {
				model.child(gui, object);
			}
		}), (2, vec![None, None]));
		let (under, over) = overs(|model, gui| {
			for object in [letters(), plain(), plain(), letters()] {
				model.child(gui, object);
			}
		});
		assert_eq!((under, over.len()), (0, 2));
		assert!(over[0].is_some() && over[0] == over[1]);
	}

	#[test]
	fn an_image_lies_in_its_object_as_its_scale_type_says() {
		use super::{ImageFit, ImagePlace, Pictured};
		let image = |fit: ImageFit, part: Option<[f32; 4]>| Pictured { image: String::new(), fit, part, pixelated: false, over: None, over_local_files: Vec::new(), over_text: false, gradient: None };
		// a wide object and a square image
		let object = [10.0, 20.0, 200.0, 100.0];
		let place = |fit, part, size: f32| image(fit, part).place(object, 1.0, [size, size], None).unwrap();
		assert_eq!(place(ImageFit::Stretch, None, 64.0), ImagePlace { rect: object, uv: [0.0, 0.0, 1.0, 1.0] });
		assert_eq!(place(ImageFit::Fit, None, 64.0), ImagePlace { rect: [60.0, 20.0, 100.0, 100.0], uv: [0.0, 0.0, 1.0, 1.0] });
		assert_eq!(place(ImageFit::Crop, None, 64.0), ImagePlace { rect: object, uv: [0.0, 0.25, 1.0, 0.75] });
		assert_eq!(place(ImageFit::Tile([0.0, 50.0, 0.5, 0.0]), None, 64.0), ImagePlace { rect: object, uv: [0.0, 0.0, 4.0, 2.0] });
		// the right half; of an image over 1024 pixels, in the pixels of the one scaled down to that
		assert_eq!(place(ImageFit::Stretch, Some([32.0, 0.0, 32.0, 64.0]), 64.0).uv, [0.5, 0.0, 1.0, 1.0]);
		assert_eq!(place(ImageFit::Stretch, Some([512.0, 0.0, 512.0, 1024.0]), 2048.0).uv, [0.5, 0.0, 1.0, 1.0]);
		// (no tiles of a part; a negative size turns it round)
		assert_eq!(place(ImageFit::Tile([0.0, 50.0, 0.5, 0.0]), Some([32.0, 0.0, 32.0, 64.0]), 64.0).uv, [0.5, 0.0, 1.0, 1.0]);
		assert_eq!(place(ImageFit::Stretch, Some([64.0, 0.0, -64.0, 64.0]), 64.0).uv, [1.0, 0.0, 0.0, 1.0]);
		// its edges on the grid, a half up: (10.3, 20) to (110.3, 70) at 1.5 pixels a GUI pixel
		let snapped = image(ImageFit::Stretch, None).place([10.3, 20.0, 100.0, 50.0], 1.0, [64.0, 64.0], Some(1.5)).unwrap().rect;
		for (edge, pixel) in [(snapped[0], 15.0), (snapped[1], 30.0), (snapped[0] + snapped[2], 165.0), (snapped[1] + snapped[3], 105.0)] {
			assert!((edge * 1.5 - pixel).abs() < 1e-3, "{snapped:?}");
		}
		assert_eq!(image(ImageFit::Stretch, None).place([0.0, 0.0, 0.0, 10.0], 1.0, [64.0, 64.0], None), None);
	}

	#[test]
	fn surface_canvas_and_basis() {
		let mut model = ModelBuilder::new("Gui");
		let part = model.part(&PartSpec { size: Vec3::new(8.0, 6.0, 4.0), transparency: 1.0, ..Default::default() });
		model.child(part, InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(1)).with_property("SizingMode", Enum::from_u32(1)).with_property("PixelsPerStud", 50.0f32));
		model.child(part, InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(5)).with_property("CanvasSize", Vector2::new(320.0, 240.0)));
		let scene = extract(model);
		// an invisible part still holds its GUIs
		assert!(scene.parts.is_empty());
		assert_eq!(scene.guis.len(), 2);
		let GuiKind::Surface(top) = &scene.guis[0].kind else {
			panic!("not a SurfaceGui");
		};
		// Top: the canvas runs along -Z (4 studs) and down along +X (8 studs)
		assert_eq!(top.canvas, [200.0, 400.0]);
		assert!(top.point(0.0, 0.0).distance(Vec3::new(-4.0, 3.0, 2.0)) < 1e-5);
		assert!(top.point(1.0, 1.0).distance(Vec3::new(4.0, 3.0, -2.0)) < 1e-5);
		assert!(top.normal().distance(Vec3::Y) < 1e-5);
		let GuiKind::Surface(front) = &scene.guis[1].kind else {
			panic!("not a SurfaceGui");
		};
		// Front: right is -X, down is -Y, as for decals
		assert_eq!(front.canvas, [320.0, 240.0]);
		assert!(front.point(0.0, 0.0).distance(Vec3::new(4.0, 3.0, -2.0)) < 1e-5);
	}

	#[test]
	fn billboard_anchors_and_offsets() {
		let mut model = ModelBuilder::new("Gui");
		let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(10.0, 0.0, 0.0)), size: Vec3::new(2.0, 4.0, 6.0), ..Default::default() });
		let attachment = model.child(part, InstanceBuilder::new("Attachment").with_property("CFrame", cframe(Affine3A::from_translation(Vec3::new(0.0, 3.0, 0.0)))));
		let size = UDim2::new(UDim::new(4.0, 10), UDim::new(1.0, 0));
		model.child(attachment, InstanceBuilder::new("BillboardGui").with_property("Size", size));
		model.child(
			part,
			InstanceBuilder::new("BillboardGui")
				.with_property("Size", size)
				.with_property("StudsOffset", Vector3::new(0.0, 2.0, 0.0))
				.with_property("ExtentsOffset", Vector3::new(0.0, 1.0, 0.0))
				.with_property("ExtentsOffsetWorldSpace", Vector3::new(1.0, 0.0, 0.0)),
		);
		// a disabled one draws nothing
		model.child(part, InstanceBuilder::new("BillboardGui").with_property("Enabled", false));
		let mut scene = extract(model);
		assert_eq!(scene.guis.len(), 2);
		let GuiKind::Billboard(on_attachment) = scene.guis.remove(0).kind else {
			panic!("not a BillboardGui");
		};
		assert_eq!(on_attachment.anchor, Vec3::new(10.0, 3.0, 0.0));
		assert_eq!(on_attachment.half_axes, [Vec3::ZERO; 3]);
		assert_eq!(on_attachment.size, [4.0, 10.0, 1.0, 0.0]);
		let GuiKind::Billboard(on_part) = scene.guis.remove(0).kind else {
			panic!("not a BillboardGui");
		};
		// StudsOffset y 2 plus ExtentsOffset y times the part's reach along the camera's up: 2 seen level, 1 with
		// its x axis up; ExtentsOffsetWorldSpace in halves of its own size (x 1)
		assert_eq!(on_part.offset(Vec3::X, Vec3::Y, Vec3::Z), Vec3::new(0.0, 4.0, 0.0));
		assert_eq!(on_part.offset(Vec3::Y, -Vec3::X, Vec3::Z), Vec3::new(0.0, 3.0, 0.0));
		assert_eq!(on_part.world_offset, Vec3::new(1.0, 0.0, 0.0));
	}

	/// A BillboardGui on a Model, its parent with Adornee nil or its Adornee, sits where a 0.747 client draws it
	/// (sim probes, two takes; [`super::billboard_anchor`]): at the centre of the model's box turned as its pivot,
	/// at the pivot without parts; its world-space offsets turn with the adornee, a part's too.
	#[test]
	fn billboards_on_models_sit_on_the_box_turned_as_the_pivot() {
		use glam::{EulerRot, Quat};
		use rbx_dom_weak::types::Variant;

		// the probe's turns: CFrame.fromEulerAnglesYXZ(20, 35, -25) and (-30, 50, 15) degrees
		let turn = |x: f32, y: f32, z: f32| Affine3A::from_quat(Quat::from_euler(EulerRot::YXZ, y.to_radians(), x.to_radians(), z.to_radians()));
		let (r, q) = (turn(20.0, 35.0, -25.0), turn(-30.0, 50.0, 15.0));
		let mut model = ModelBuilder::new("Scene");
		let probes = model.child(model.model, InstanceBuilder::new("Folder").with_name("Adorned"));
		// a 2-stud cube A at `origin` and a 2 x 6 x 2 block B at origin + r(8, 2, 0), both turned by r
		let group = |model: &mut ModelBuilder, name: &str, origin: Vec3| {
			let group = model.child(model.model, InstanceBuilder::new("Model").with_name(name));
			let at = Affine3A::from_translation(origin) * r;
			let a = model.child(group, InstanceBuilder::new("Part").with_name("A").with_property("CFrame", cframe(at)).with_property("Size", Vector3::new(2.0, 2.0, 2.0)));
			let b = model.child(group, InstanceBuilder::new("Part").with_name("B").with_property("CFrame", cframe(at * Affine3A::from_translation(Vec3::new(8.0, 2.0, 0.0)))).with_property("Size", Vector3::new(2.0, 6.0, 2.0)));
			model.child(group, InstanceBuilder::new("BillboardGui").with_name("Bar").with_property("StudsOffsetWorldSpace", Vector3::new(0.0, 3.0, 0.0)).with_property("ExtentsOffsetWorldSpace", Vector3::new(1.0, 0.0, 0.0)));
			(group, a, b)
		};
		let pivot = |at: Affine3A| Variant::OptionalCFrame(Some(cframe(at)));
		let (turned, _, _) = group(&mut model, "Turned", Vec3::new(2800.0, 60.0, 0.0));
		model.set(turned, "WorldPivotData", pivot(Affine3A::from_translation(Vec3::new(2800.0, 60.0, 0.0)) * r));
		model.child(probes, InstanceBuilder::new("BillboardGui").with_name("OnTurned").with_property("Adornee", Variant::Ref(turned)));
		let (offset, a, _) = group(&mut model, "PivotOffset", Vec3::new(5600.0, 60.0, 0.0));
		model.set(offset, "PrimaryPart", Variant::Ref(a));
		model.set(a, "PivotOffset", cframe(Affine3A::from_translation(Vec3::new(1.0, -2.0, 3.0)) * q));
		let (off_parts, _, _) = group(&mut model, "PivotOff", Vec3::new(6000.0, 60.0, 0.0));
		model.set(off_parts, "WorldPivotData", pivot(Affine3A::from_translation(Vec3::new(5997.0, 61.0, 2.0)) * q));
		let empty = model.child(model.model, InstanceBuilder::new("Model").with_name("Empty").with_property("WorldPivotData", pivot(Affine3A::from_translation(Vec3::new(5200.0, 63.0, 0.0)))));
		model.child(empty, InstanceBuilder::new("BillboardGui").with_name("Bar"));
		let part = model.part(&PartSpec { cframe: Affine3A::from_translation(Vec3::new(9600.0, 60.0, 0.0)) * r, size: Vec3::new(10.0, 1.0, 4.0), ..Default::default() });
		model.child(part, InstanceBuilder::new("BillboardGui").with_name("Bar").with_property("StudsOffsetWorldSpace", Vector3::new(0.0, 3.0, 0.0)));
		let scene = extract(model);
		assert!(scene.skipped_guis.is_empty(), "{:?}", scene.skipped_guis);
		let billboard = |path: &str| {
			let gui = scene.guis.iter().find(|gui| gui.path.ends_with(path)).unwrap_or_else(|| panic!("{path} is drawn"));
			let GuiKind::Billboard(billboard) = &gui.kind else {
				panic!("{path} is not a BillboardGui");
			};
			billboard.clone()
		};
		// the anchors the client's billboards were triangulated at from two views, within 0.02 studs of its
		// GetBoundingBox (the world box: 1.59, 0.66 and 0.44 studs off)
		for (path, client) in [
			("Turned.Bar", Vec3::new(2803.684, 60.116, -2.538)),
			("Adorned.OnTurned", Vec3::new(2803.684, 60.116, -2.538)),
			("PivotOffset.Bar", Vec3::new(5603.649, 58.511, -2.991)),
			("PivotOff.Bar", Vec3::new(6003.84, 59.145, -2.704)),
			("Empty.Bar", Vec3::new(5199.997, 62.991, -0.002)),
		] {
			let anchor = billboard(path).anchor;
			assert!(anchor.distance(client) < 0.03, "{path}: {anchor} against the client's {client}");
		}
		// the box's half axes: the pivot's axes times half its size (5, 3, 1); the world-space offsets in them
		let turned = billboard("Turned.Bar");
		let axes = [Vec3::from(r.matrix3.x_axis) * 5.0, Vec3::from(r.matrix3.y_axis) * 3.0, Vec3::from(r.matrix3.z_axis)];
		assert!(turned.half_axes.iter().zip(axes).all(|(got, want)| got.distance(want) < 1e-4), "{:?}", turned.half_axes);
		assert!(turned.world_offset.distance(r.transform_vector3(Vec3::new(5.0, 3.0, 0.0))) < 1e-4, "{}", turned.world_offset);
		assert!(billboard("Part.Bar").world_offset.distance(r.transform_vector3(Vec3::new(0.0, 3.0, 0.0))) < 1e-4);
	}

	#[test]
	fn screen_guis_draw_from_a_player_gui_alone() {
		// a recording's PlayerGui (r-engine keeps the ScreenGuis the player's PlayerGui shows in one): a
		// cutscene's fade over the whole view, a HUD below the top bar; a ScreenGui elsewhere draws nothing
		let mut model = ModelBuilder::new("Scene");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
		let fade = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Transition").with_property("DisplayOrder", 3i32).with_property("ScreenInsets", Enum::from_u32(1)));
		model.child(fade, InstanceBuilder::new("Frame").with_name("LOADING").with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0))));
		model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Hud").with_property("IgnoreGuiInset", false));
		model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Off").with_property("Enabled", false));
		model.child(model.model, InstanceBuilder::new("ScreenGui").with_name("Stray"));
		let scene = extract(model);
		let screens: Vec<(&str, &super::ScreenGui)> = scene
			.guis
			.iter()
			.filter_map(|gui| match &gui.kind {
				GuiKind::Screen(screen) => Some((gui.path.as_str(), screen)),
				_ => None,
			})
			.collect();
		assert_eq!(screens.len(), 2, "{:?}", scene.guis.iter().map(|gui| &gui.path).collect::<Vec<_>>());
		assert!(screens[0].0.ends_with("PlayerGui.Transition") && screens[0].1 == &super::ScreenGui { display_order: 3, area: super::ScreenArea::Whole });
		assert!(screens[1].0.ends_with("PlayerGui.Hud") && screens[1].1 == &super::ScreenGui { display_order: 0, area: super::ScreenArea::BelowTopBar });
		assert!(scene.skipped_guis.iter().any(|entry| entry.path.ends_with("PlayerGui.Off") && entry.reason == "disabled"), "{:?}", scene.skipped_guis);
		assert!(scene.skipped_guis.iter().any(|entry| entry.path.ends_with("Stray") && entry.reason == "ScreenGui outside PlayerGui"), "{:?}", scene.skipped_guis);
		assert!(scene.warnings.is_empty(), "{:?}", scene.warnings);
		assert_eq!((super::top_bar_inset(true), super::top_bar_inset(false)), (58.0, 0.0));
	}

	/// A player's name is in its team's colour, white while Neutral and for a rig no player has; its edge is light for a
	/// dark colour, dark else; and which names EnemyOcclusion hides is told by the teams (0.747 client).
	#[test]
	fn a_players_name_takes_its_teams_colour() {
		use rbx_dom_weak::types::Variant;
		// the two palette colours nearest the bound on either side
		assert_eq!(name_edge([108.0, 88.0, 75.0].map(|value| value / 255.0)), NAME_EDGE_LIGHT);
		assert_eq!(name_edge([136.0, 62.0, 62.0].map(|value| value / 255.0)), NAME_STROKE_GREY);
		assert_eq!(name_edge([13.0, 105.0, 172.0].map(|value| value / 255.0)), NAME_EDGE_LIGHT);
		assert_eq!(name_edge([1.0; 3]), NAME_STROKE_GREY);
		let mut model = ModelBuilder::new("Scene");
		let rig = model.child(model.model, InstanceBuilder::new("Model").with_name("Seen"));
		let head = model.part(&PartSpec { name: "Head".into(), ..Default::default() });
		model.dom.transfer_within(head, rig);
		model.child(rig, InstanceBuilder::new("Humanoid"));
		let root = model.dom.root_ref();
		let players = model.dom.insert(root, InstanceBuilder::new("Players").with_name("~Players"));
		model.dom.insert(players, InstanceBuilder::new("Player").with_name("Me"));
		let team = |neutral: bool, color: u16| InstanceBuilder::new("Player").with_name("Rival").with_property("Character", Variant::Ref(rig)).with_property("Neutral", neutral).with_property("TeamColor", Variant::BrickColor(rbx_dom_weak::types::BrickColor::from_number(color).unwrap()));
		let rival = model.dom.insert(players, team(false, 23));
		let mut document = model.into_document();
		document.play = true;
		let color_of = |document: &crate::scene::load::Document| -> [f32; 3] {
			let scene = crate::scene::extract::extract(document);
			let tag = scene.guis.iter().find_map(|gui| match &gui.kind {
				GuiKind::NameTag(tag) => Some(tag),
				_ => None,
			});
			tag.expect("its tag").color
		};
		assert_eq!(color_of(&document), [13.0 / 255.0, 105.0 / 255.0, 172.0 / 255.0], "the team's Bright blue");
		document.dom.get_by_ref_mut(rival).unwrap().properties.insert(rbx_dom_weak::ustr("Neutral"), Variant::Bool(true));
		assert_eq!(color_of(&document), [1.0; 3], "white while Neutral");
		// the enemy rule: teams of different colours, or one Neutral; not two Neutral ones, nor two of one colour
		let side = |neutral: bool, team_color: u16| Side { neutral, team_color };
		assert!(side(false, 21).enemies(side(false, 23)) && side(true, 21).enemies(side(false, 23)) && side(false, 21).enemies(side(true, 23)));
		assert!(!side(true, 21).enemies(side(true, 23)) && !side(false, 21).enemies(side(false, 21)));
		let viewer = |occlusion: Occlusion, other: Side| Viewer { model: rbx_dom_weak::types::Ref::none(), head: None, name_distance: 100.0, health_distance: 100.0, occlusion, side: side(false, 21), others: vec![(rig, other)] };
		assert!(viewer(Occlusion::Enemies, side(false, 23)).occludes_for(rig, Occlusion::All) && !viewer(Occlusion::Enemies, side(false, 21)).occludes_for(rig, Occlusion::All));
		assert!(!viewer(Occlusion::None, side(false, 23)).occludes_for(rig, Occlusion::All) && viewer(Occlusion::All, side(false, 21)).occludes_for(rig, Occlusion::All));
		// a rig no player has stands on the Neutral side: hidden from a viewer on a team, shown to a Neutral one (a 0.747
		// client with a second client joined, two sessions alike)
		let nobody = rbx_dom_weak::types::Ref::none();
		assert!(viewer(Occlusion::Enemies, side(false, 23)).occludes_for(nobody, Occlusion::All), "a rig no player has, seen from a team");
		let neutral = Viewer { side: side(true, 21), ..viewer(Occlusion::Enemies, side(false, 23)) };
		assert!(!neutral.occludes_for(nobody, Occlusion::All), "a rig no player has, seen by a Neutral viewer");
		// the colours decide: off every team (Team nil, Neutral false) two TeamColors that differ are enemies
		assert!(side(false, 37).enemies(side(false, 9)) && !side(false, 37).enemies(side(false, 37)));
	}

	/// The name's edge as r-interface gets it, composited one and two copies deep over a wall in display values, within a level:
	/// the dark edge over white 152 and 100 (grey 49 at half opacity, as the scene board's name-tags show it by day and by night in a
	/// 0.751 client: 48.2 to 49.4 under two copies), the light one over black 114 and 171 (not recorded again yet).
	#[test]
	fn a_names_edge_is_as_strong_as_a_clients() {
		use rbx_dom_weak::types::Variant;
		for (color, wall, one, two) in [([1.0f32; 3], 255.0f32, 152.0f32, 100.0f32), ([13.0 / 255.0, 105.0 / 255.0, 172.0 / 255.0], 0.0, 114.0, 171.0)] {
			for size in super::NAME_SIZES {
				let bytes = super::name_content("Alpha", size, super::TagPart::Name, 0.0, color, 1.0).unwrap();
				let dom = rbx_binary::from_reader(bytes.as_slice()).unwrap();
				let label = dom.descendants().find(|instance| instance.class == "TextLabel").expect("the name");
				let transparency = match label.properties.get(&rbx_dom_weak::ustr("TextStrokeTransparency")) {
					Some(Variant::Float32(value)) => *value,
					other => panic!("{other:?}"),
				};
				let edge = match label.properties.get(&rbx_dom_weak::ustr("TextStrokeColor3")) {
					Some(Variant::Color3(value)) => value.r * 255.0,
					other => panic!("{other:?}"),
				};
				let alpha = 1.0 - transparency;
				let over = |coverage: f32| wall + coverage * (edge - wall);
				let (read_one, read_two) = (over(alpha), over(1.0 - (1.0 - alpha) * (1.0 - alpha)));
				assert!((read_one - one).abs() <= 1.0 && (read_two - two).abs() <= 1.0, "{size} px over {wall}: {read_one}, {read_two} against {one}, {two}");
			}
		}
	}

	#[test]
	fn humanoids_show_their_names_as_a_client_does() {
		// rigs with a Head beside their Humanoid: a default one (a Viewer's distance, 100), one at DisplayDistanceType
		// None, a Subject at NameDisplayDistance 20 with a DisplayName, one at half health (DisplayWhenDamaged: a
		// bar), one AlwaysOff at half health, and a Humanoid without a Head (fixtures/name-tags.luau in a client)
		let mut model = ModelBuilder::new("Scene");
		let rig = |model: &mut ModelBuilder, name: &str, x: f32, humanoid: InstanceBuilder, head: bool| {
			let holder = model.child(model.model, InstanceBuilder::new("Model").with_name(name));
			if head {
				let part = model.part(&PartSpec { name: "Head".into(), cframe: Affine3A::from_translation(Vec3::new(x, 4.5, 0.0)), size: Vec3::new(2.0, 1.0, 1.0), ..Default::default() });
				model.dom.transfer_within(part, holder);
			}
			model.child(holder, humanoid);
		};
		let enum_of = |value: u32| Enum::from_u32(value);
		rig(&mut model, "Plain", 0.0, InstanceBuilder::new("Humanoid"), true);
		rig(&mut model, "Hidden", 5.0, InstanceBuilder::new("Humanoid").with_property("DisplayDistanceType", enum_of(2)), true);
		rig(&mut model, "Own", 10.0, InstanceBuilder::new("Humanoid").with_property("DisplayDistanceType", enum_of(1)).with_property("NameDisplayDistance", 20.0f32).with_property("DisplayName", "Shown Name"), true);
		rig(&mut model, "Hurt", 15.0, InstanceBuilder::new("Humanoid").with_property("Health_XML", 50.0f32), true);
		rig(&mut model, "Quiet", 20.0, InstanceBuilder::new("Humanoid").with_property("Health_XML", 50.0f32).with_property("HealthDisplayType", enum_of(2)), true);
		rig(&mut model, "Headless", 25.0, InstanceBuilder::new("Humanoid"), false);
		let scene = extract(model);
		let tags: Vec<(&str, &super::NameTag)> = scene
			.guis
			.iter()
			.filter_map(|gui| match &gui.kind {
				GuiKind::NameTag(tag) => Some((gui.path.as_str(), tag)),
				_ => None,
			})
			.collect();
		let names: Vec<&str> = tags.iter().map(|(path, _)| *path).collect();
		assert_eq!(tags.len(), 4, "{names:?}");
		let tag = |name: &str| tags.iter().find(|(path, _)| path.contains(&format!("{name}."))).map(|(_, tag)| *tag).unwrap_or_else(|| panic!("{name} in {names:?}"));
		assert!((tag("Plain").head - Vec3::new(0.0, 4.5, 0.0)).length() < 1e-4 && tag("Plain").name_distance == 100.0 && tag("Plain").health.is_none() && tag("Plain").contents.len() == 3);
		assert_eq!(tag("Own").name_distance, 20.0);
		assert!(tag("Own").canvases[0][0] > tag("Plain").canvases[0][0], "a longer name, a wider canvas");
		assert_eq!((tag("Hurt").health, tag("Hurt").contents.len()), (Some(0.5), 15));
		assert!(tag("Quiet").health.is_none());
		// text sizes and the fade (24 nearer than 20 studs, 18 nearer than 50, then 12; whole to the last tenth)
		assert_eq!([19.9, 20.0, 49.9, 50.0].map(super::NameTag::size), [0, 1, 1, 2]);
		for (distance, limit, opacity) in [(75.0, 100.0, 1.0), (90.5, 100.0, 0.95), (94.0, 100.0, 0.6), (98.0, 100.0, 0.2), (101.0, 100.0, 0.0)] {
			assert!((super::NameTag::fade(distance, limit) - opacity).abs() < 0.005, "{distance} of {limit}");
		}
		// the bar's colours (the client's, within a level)
		for (share, colour) in [(1.0, [27.0, 252.0, 107.0]), (0.75, [36.0, 251.0, 102.0]), (0.5, [250.0, 235.0, 0.0]), (0.25, [242.0, 91.0, 5.0]), (0.1, [255.0, 28.0, 0.0]), (0.0, [255.0, 28.0, 0.0])] {
			let found = super::health_colour(share);
			assert!(found.iter().zip(colour).all(|(a, b)| (a - b).abs() <= 1.0), "{share}: {found:?}");
		}
		// what hides it: a part a ray hits between the camera and the head, not its own model's; a ball as a ball
		let mut hidden = tag("Plain").clone();
		let board = |at: Vec3, ball: bool, owner: rbx_dom_weak::types::Ref| super::Occluder { frame: Affine3A::from_translation(at), half: Vec3::new(1.0, 1.0, 0.1), ball, owner };
		hidden.occluders = Arc::new(vec![board(Vec3::new(0.0, 4.5, 5.0), false, rbx_dom_weak::types::Ref::none())]);
		assert!(hidden.hidden(Vec3::new(0.0, 4.5, 10.0)) && !hidden.hidden(Vec3::new(0.0, 4.5, -10.0)), "before the head, not behind it");
		hidden.occluders = Arc::new(vec![board(Vec3::new(0.0, 4.5, 5.0), false, hidden.model)]);
		assert!(!hidden.hidden(Vec3::new(0.0, 4.5, 10.0)), "its own model's part");
		hidden.occluders = Arc::new(vec![board(Vec3::new(0.95, 5.45, 5.0), true, rbx_dom_weak::types::Ref::none())]);
		assert!(!hidden.hidden(Vec3::new(0.0, 4.5, 10.0)), "a ball's corner of its box is open");
	}

	#[test]
	fn a_places_starter_gui_draws_as_a_clients_player_gui() {
		// a place's StarterGui, which a client copies into its PlayerGui once its character spawns
		// (fixtures/screen-guis.luau's places in a client): its enabled ScreenGuis draw, a disabled one and a
		// loose Frame not; with CharacterAutoLoads off, or the place's Workspace part selected, none
		let place = |loads: bool| {
			let mut dom = rbx_dom_weak::WeakDom::new(InstanceBuilder::new("DataModel"));
			let root = dom.root_ref();
			let workspace = dom.insert(root, InstanceBuilder::new("Workspace").with_name("Workspace"));
			dom.insert(workspace, InstanceBuilder::new("Part").with_name("Floor").with_property("Anchored", true));
			dom.insert(root, InstanceBuilder::new("Players").with_name("Players").with_property("CharacterAutoLoads", loads));
			let starter = dom.insert(root, InstanceBuilder::new("StarterGui").with_name("StarterGui").with_property("ShowDevelopmentGui", false));
			let hud = dom.insert(starter, InstanceBuilder::new("ScreenGui").with_name("Hud"));
			dom.insert(hud, InstanceBuilder::new("Frame").with_name("Bar"));
			dom.insert(starter, InstanceBuilder::new("ScreenGui").with_name("Fade").with_property("IgnoreGuiInset", true).with_property("DisplayOrder", 2i32));
			dom.insert(starter, InstanceBuilder::new("ScreenGui").with_name("Off").with_property("Enabled", false));
			dom.insert(starter, InstanceBuilder::new("Frame").with_name("Loose"));
			crate::scene::load::Document::new(dom)
		};
		let screens = |document: &crate::scene::load::Document| -> Vec<(String, super::ScreenGui)> {
			crate::scene::extract::extract(document)
				.guis
				.into_iter()
				.filter_map(|gui| match gui.kind {
					GuiKind::Screen(screen) => Some((gui.path, screen)),
					_ => None,
				})
				.collect()
		};
		let drawn = screens(&place(true));
		assert_eq!(drawn.len(), 2, "{drawn:?}");
		assert!(drawn[0].0.ends_with("StarterGui.Hud") && drawn[0].1 == super::ScreenGui { display_order: 0, area: super::ScreenArea::BelowTopBar }, "{drawn:?}");
		assert!(drawn[1].0.ends_with("StarterGui.Fade") && drawn[1].1 == super::ScreenGui { display_order: 2, area: super::ScreenArea::Whole }, "{drawn:?}");
		assert!(screens(&place(false)).is_empty());
		let mut selected = place(true);
		selected.select("Workspace.Floor").unwrap();
		assert!(screens(&selected).is_empty());
	}

	/// A BillboardGui as an emote builds its portrait: a backdrop, a ViewportFrame holding a
	/// WorldModel and a camera, its UIGradient, a label over it.
	fn portrait(frame_transparency: f32, label: bool) -> crate::scene::Scene {
		use rbx_dom_weak::types::{CFrame, Color3, Matrix3, NumberSequence, NumberSequenceKeypoint, Vector2};
		let mut model = ModelBuilder::new("Portrait");
		let holder = model.part(&PartSpec { transparency: 1.0, ..Default::default() });
		let gui = model.child(holder, InstanceBuilder::new("BillboardGui").with_name("Billboard").with_property("Size", UDim2::new(UDim::new(8.0, 0), UDim::new(6.0, 0))).with_property("ZIndexBehavior", Enum::from_u32(1)));
		model.child(gui, InstanceBuilder::new("Frame").with_name("Backdrop").with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0))).with_property("BackgroundTransparency", 0.0f32).with_property("ZIndex", 1i32));
		let camera = CFrame::new(Vector3::new(0.0, 1.0, 8.0), Matrix3::identity());
		let frame = model.child(
			gui,
			InstanceBuilder::new("ViewportFrame")
				.with_name("Portrait")
				.with_property("AnchorPoint", Vector2::new(0.5, 0.5))
				.with_property("Position", UDim2::new(UDim::new(0.5, 0), UDim::new(0.5, 0)))
				.with_property("Size", UDim2::new(UDim::new(0.9, 0), UDim::new(0.8, 0)))
				.with_property("BackgroundTransparency", 1.0f32)
				.with_property("ImageColor3", Color3::new(1.0, 0.5, 0.25))
				.with_property("ImageTransparency", frame_transparency)
				.with_property("Ambient", Color3::new(0.5, 0.5, 0.5))
				.with_property("CameraCFrame", camera)
				.with_property("CameraFieldOfView", 40.0f32)
				.with_property("ZIndex", 2i32),
		);
		model.child(
			frame,
			InstanceBuilder::new("UIGradient").with_property("Rotation", 90.0f32).with_property("Transparency", NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 0.0, 0.0), NumberSequenceKeypoint::new(1.0, 1.0, 0.0)] }),
		);
		let world = model.child(frame, InstanceBuilder::new("WorldModel"));
		model.child(world, InstanceBuilder::new("Part").with_name("Head").with_property("Size", Vector3::new(2.0, 2.0, 2.0)).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity())));
		if label {
			model.child(gui, InstanceBuilder::new("ImageLabel").with_name("Eye").with_property("ZIndex", 6i32));
		}
		extract(model)
	}

	#[test]
	fn a_billboards_viewport_frame_draws_its_world_through_its_own_camera() {
		let scene = portrait(0.25, true);
		assert!(scene.parts.is_empty(), "the world is the frame's, not the Workspace's");
		let [viewport] = scene.guis[0].viewports.as_slice() else {
			panic!("one ViewportFrame: {:?}", scene.guis[0].viewports.len());
		};
		let super::ViewportKind::Framed(framed) = &viewport.kind else {
			panic!("not framed");
		};
		assert_eq!(framed.camera, [0.0, 1.0, 8.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
		assert_eq!(framed.fov, 40.0);
		assert_eq!(viewport.tint, [1.0, 0.5, 0.25, 0.75]);
		assert!(viewport.rect([800.0, 600.0], None).iter().zip([0.05, 0.1, 0.95, 0.9]).all(|(a, b)| (a - b).abs() < 1e-6));
		// lit by the frame's own light, its one part
		assert_eq!(viewport.scene.parts.len(), 1);
		assert!(viewport.scene.environment.viewport.is_some());
		let gradient = framed.gradient.as_ref().expect("its UIGradient");
		assert_eq!((gradient.rotation, gradient.transparency.as_slice()), (90.0, &[(0.0, 0.0), (1.0, 1.0)][..]));
		// r-interface draws the frame as a plain Frame without its world (its background alone), and what draws
		// over it is the GUI with the backdrop and the frame drawing none of their own, the label as it is
		let names = |bytes: &[u8]| -> Vec<(String, String, Option<f32>)> {
			let dom = rbx_binary::from_reader(bytes).unwrap();
			dom.descendants()
				.filter(|instance| instance.class != "DataModel")
				.map(|instance| {
					let background = match instance.properties.get(&rbx_dom_weak::ustr("BackgroundTransparency")) {
						Some(rbx_dom_weak::types::Variant::Float32(value)) => Some(*value),
						_ => None,
					};
					(instance.class.to_string(), instance.name.clone(), background)
				})
				.collect()
		};
		let content = names(&scene.guis[0].content);
		assert!(content.iter().any(|(class, name, _)| class == "Frame" && name == "Portrait"), "{content:?}");
		assert!(content.iter().all(|(class, _, _)| !matches!(class.as_str(), "ViewportFrame" | "WorldModel" | "Part" | "Camera")), "{content:?}");
		assert!(content.iter().any(|(_, name, background)| name == "Backdrop" && *background == Some(0.0)));
		let (over, hash) = framed.over.as_ref().expect("the label draws over it");
		assert_eq!(*hash, super::fnv1a(over));
		let over = names(over);
		assert!(over.iter().any(|(_, name, background)| name == "Backdrop" && *background == Some(1.0)), "{over:?}");
		assert!(over.iter().any(|(class, name, _)| class == "ImageLabel" && name == "Eye"));
	}

	#[test]
	fn viewport_image_color_tints_the_fill_in_both_gui_layers() {
		// Studio ui-draw/viewportframe-basic, TintOrange and Default. The same grey behind
		// the models is orange in the first. Keep the border and the world's own tint separate.
		use rbx_dom_weak::types::Color3;
		let grey = Color3::new(40.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0);
		let orange = Color3::new(1.0, 160.0 / 255.0, 0.0);
		let read = |class: &str, paired: bool| {
			let mut model = ModelBuilder::new("Preview");
			let holder = model.part(&PartSpec::default());
			let gui = model.child(holder, InstanceBuilder::new(class).with_property("ClipsDescendants", true).with_property("ZIndexBehavior", Enum::from_u32(1)));
			if class == "BillboardGui" {
				model.set(gui, "Size", UDim2::new(UDim::new(0.0, 180), UDim::new(0.0, 140)));
			}
			let names: &[&str] = if paired { &["Default", "TintOrange"] } else { &["TintOrange"] };
			for &name in names {
				let frame = model.child(
					gui,
					InstanceBuilder::new("ViewportFrame")
						.with_name(name)
						.with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)))
						.with_property("BackgroundColor3", grey)
						.with_property("BackgroundTransparency", 0.0f32)
						.with_property("BorderSizePixel", 0i32)
						.with_property("BorderColor3", grey)
						.with_property("CameraCFrame", cframe(Affine3A::from_translation(Vec3::Z * 8.0))),
				);
				if name == "TintOrange" {
					model.set(frame, "ImageColor3", orange);
				}
				model.child(frame, InstanceBuilder::new("Part").with_property("Size", Vector3::new(2.0, 2.0, 2.0)));
			}
			extract(model).guis[0].clone()
		};
		let rgb = |value: Vec3| value.to_array().map(|channel| (channel * 255.0).round() as u8);
		for class in ["SurfaceGui", "BillboardGui"] {
			assert_eq!(read(class, false).solid, Some([40, 25, 0, 255]), "{class}");
			let gui = read(class, true);
			assert_eq!(gui.viewports[1].tint, [1.0, 160.0 / 255.0, 0.0, 1.0]);
			let super::ViewportKind::Framed(first) = &gui.viewports[0].kind else {
				panic!("expected own camera");
			};
			let (over, _) = first.over.as_ref().unwrap();
			for bytes in [gui.content.as_slice(), over.as_slice()] {
				let dom = rbx_binary::from_reader(bytes).unwrap();
				let frame = dom.descendants().find(|item| item.name == "TintOrange").unwrap();
				assert_eq!(rgb(super::props::color(frame, "BackgroundColor3", Vec3::ZERO)), [40, 25, 0]);
				assert_eq!(rgb(super::props::color(frame, "BorderColor3", Vec3::ZERO)), [40; 3]);
				let plain = dom.descendants().find(|item| item.name == "Default").unwrap();
				assert_eq!(rgb(super::props::color(plain, "BackgroundColor3", Vec3::ZERO)), [40; 3]);
			}
		}
	}

	#[test]
	fn viewport_field_of_view_is_limited_with_or_without_a_current_camera() {
		use rbx_dom_weak::types::Variant;
		for current in [false, true] {
			let read = |fov: f32| {
				let mut model = ModelBuilder::new("Scene");
				let pose = cframe(Affine3A::from_translation(Vec3::Z));
				let frame = model.child(model.model, InstanceBuilder::new("ViewportFrame").with_property("CameraCFrame", pose).with_property("CameraFieldOfView", if current { 40.0 } else { fov }));
				if current {
					let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", pose).with_property("FieldOfView", fov));
					model.set(frame, "CurrentCamera", Variant::Ref(camera));
				}
				let document = model.into_document();
				super::frame_camera(&document, document.dom.get_by_ref(frame).unwrap()).unwrap()
			};
			assert_eq!(read(130.0), read(120.0));
			assert_eq!(read(0.5), read(1.0));
			assert_eq!(read(70.0).1, 70.0);
		}
	}

	#[test]
	fn a_screen_guis_viewport_frame_draws_its_world_through_its_current_camera() {
		// a portal arm in a ScreenGui ViewportFrame: the whole screen, no background, its own light, a
		// Camera child as its CurrentCamera (followed by a script every frame); a part and a mask in its
		// WorldModel
		use rbx_dom_weak::types::{CFrame, Color3, Matrix3, Variant};
		let mut model = ModelBuilder::new("Scene");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
		let gui = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("ArmView").with_property("ScreenInsets", Enum::from_u32(1)).with_property("DisplayOrder", -5i32));
		let frame = model.child(
			gui,
			InstanceBuilder::new("ViewportFrame")
				.with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)))
				.with_property("BackgroundTransparency", 1.0f32)
				.with_property("Ambient", Color3::new(0.25, 0.5, 0.75))
				.with_property("LightColor", Color3::new(1.0, 1.0, 1.0))
				.with_property("LightDirection", Vector3::new(0.0, -1.0, 0.0))
				// what a file without the reference keeps; the CurrentCamera wins where it is kept
				.with_property("CameraCFrame", CFrame::new(Vector3::new(0.0, 20.0, 20.0), Matrix3::identity()))
				.with_property("CameraFieldOfView", 70.0f32),
		);
		let world = model.child(frame, InstanceBuilder::new("WorldModel"));
		model.child(world, InstanceBuilder::new("Part").with_name("Arm").with_property("Size", Vector3::new(2.0, 2.0, 6.0)));
		model.child(world, InstanceBuilder::new("Part").with_name("Mask").with_property("Size", Vector3::new(8.0, 8.0, 0.1)).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, -1.0), Matrix3::identity())));
		let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(1.0, 2.0, 12.0), Matrix3::identity())).with_property("FieldOfView", 35.0f32));
		model.set(frame, "CurrentCamera", Variant::Ref(camera));
		let scene = extract(model);
		assert!(scene.parts.is_empty(), "the world is the frame's, not the Workspace's");
		let [gui] = scene.guis.as_slice() else {
			panic!("one GUI: {:?}", scene.guis.iter().map(|gui| &gui.path).collect::<Vec<_>>());
		};
		assert_eq!(gui.kind, GuiKind::Screen(super::ScreenGui { display_order: -5, area: super::ScreenArea::Whole }));
		let [viewport] = gui.viewports.as_slice() else {
			panic!("one ViewportFrame: {}", gui.viewports.len());
		};
		let super::ViewportKind::Framed(framed) = &viewport.kind else {
			panic!("not framed");
		};
		assert_eq!((framed.camera, framed.fov), ([1.0, 2.0, 12.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], 35.0));
		assert_eq!(viewport.rect([1323.0, 744.0], None), [0.0, 0.0, 1.0, 1.0]);
		assert_eq!(viewport.tint, [1.0; 4]);
		assert!(framed.over.is_none() && framed.gradient.is_none());
		assert_eq!(viewport.scene.parts.len(), 2);
		let lighting = viewport.scene.environment.viewport.as_ref().expect("lit by the frame");
		assert_eq!((lighting.ambient, lighting.light_color, lighting.light_direction), (Vec3::new(0.25, 0.5, 0.75), Vec3::ONE, Vec3::NEG_Y));
		// r-interface draws the ScreenGui with the frame as a plain Frame, its world left out
		let content = rbx_binary::from_reader(gui.content.as_slice()).unwrap();
		assert!(content.descendants().all(|instance| !matches!(instance.class.as_str(), "ViewportFrame" | "WorldModel" | "Part" | "Camera")));
	}

	/// The ViewportFrames whose worlds r-object draws are numbered in the GUI's content as in its viewports (RInterfaceViewport),
	/// for r-interface to say where it laid each one out; nothing else is. A GUI of transparent frames is drawn without
	/// r-interface (solid) only while nothing but their own Size, Position and AnchorPoint places them: an AutomaticSize
	/// holder or a SizeConstraint goes through r-interface, which lays it out.
	#[test]
	fn the_frames_whose_worlds_are_drawn_are_numbered_for_r_interface() {
		use rbx_dom_weak::types::{CFrame, Matrix3, Variant};
		let gui_of = |automatic: u32, constraint: u32| {
			let mut model = ModelBuilder::new("Scene");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
			let gui = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Slots"));
			let holder = model.child(
				gui,
				InstanceBuilder::new("Frame")
					.with_property("BackgroundTransparency", 1.0f32)
					.with_property("Size", UDim2::new(UDim::new(0.0, 0), UDim::new(0.0, 0)))
					.with_property("AutomaticSize", Enum::from_u32(automatic))
					.with_property("SizeConstraint", Enum::from_u32(constraint)),
			);
			for (name, x, color) in [("Left", 0, [255, 0, 0]), ("Right", 140, [0, 0, 255])] {
				let frame = model.child(
					holder,
					InstanceBuilder::new("ViewportFrame")
						.with_name(name)
						.with_property("Position", UDim2::new(UDim::new(0.0, x), UDim::new(0.0, 0)))
						.with_property("Size", UDim2::new(UDim::new(0.0, 120), UDim::new(0.0, 120)))
						.with_property("BackgroundTransparency", 1.0f32),
				);
				let part = model.part(&PartSpec { name: "Block".into(), size: Vec3::splat(4.0), color, ..Default::default() });
				model.dom.transfer_within(part, frame);
				let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 10.0), Matrix3::identity())));
				model.set(frame, "CurrentCamera", Variant::Ref(camera));
			}
			// an unseen frame of no world: not numbered
			model.child(holder, InstanceBuilder::new("Frame").with_name("Plain").with_property("BackgroundTransparency", 1.0f32));
			let scene = extract(model);
			assert_eq!(scene.guis.len(), 1, "{:?}", scene.warnings);
			scene.guis[0].clone()
		};
		let gui = gui_of(3, 0);
		assert_eq!(gui.viewports.len(), 2);
		assert_eq!(gui.solid, None, "an AutomaticSize holder goes through r-interface");
		let content = rbx_binary::from_reader(gui.content.as_slice()).unwrap();
		let mut numbered = Vec::new();
		for instance in content.descendants() {
			if let Some(Variant::Attributes(attributes)) = instance.properties.get(&rbx_dom_weak::ustr("Attributes"))
				&& let Some(value) = attributes.get(super::VIEWPORT_ATTRIBUTE)
			{
				numbered.push((instance.name.to_string(), value.clone()));
			}
		}
		numbered.sort_by(|a, b| a.0.cmp(&b.0));
		let number = |name: &str| match numbered.iter().find(|(found, _)| found == name) {
			Some((_, Variant::Float64(number))) => *number as usize,
			other => panic!("{name}: {other:?} in {numbered:?}"),
		};
		assert_eq!(numbered.len(), 2, "the frames with worlds alone: {numbered:?}");
		// each number the frame's place in the GUI's viewports: its world's part
		assert_eq!(gui.viewports[number("Left")].scene.parts[0].color, Vec3::new(1.0, 0.0, 0.0));
		assert_eq!(gui.viewports[number("Right")].scene.parts[0].color, Vec3::new(0.0, 0.0, 1.0));
		// placed by their own Size and Position alone: drawn without r-interface; a SizeConstraint: through it
		assert_eq!(gui_of(0, 0).solid, Some([0, 0, 0, 0]));
		assert_eq!(gui_of(0, 2).solid, None);
	}

	#[test]
	fn a_viewport_frames_ui_corner_rounds_its_world() {
		let corner = |radius: Option<UDim>, top_left: Option<UDim>| {
			let mut model = ModelBuilder::new("Rounded");
			let holder = model.part(&PartSpec { transparency: 1.0, ..Default::default() });
			let gui = model.child(holder, InstanceBuilder::new("BillboardGui").with_property("Size", UDim2::new(UDim::new(8.0, 0), UDim::new(6.0, 0))));
			let frame = model.child(
				gui,
				InstanceBuilder::new("ViewportFrame")
					.with_property("Size", UDim2::new(UDim::new(0.5, 0), UDim::new(0.5, 0)))
					.with_property("CameraCFrame", rbx_dom_weak::types::CFrame::new(Vector3::new(0.0, 0.0, 8.0), rbx_dom_weak::types::Matrix3::identity())),
			);
			let mut builder = InstanceBuilder::new("UICorner");
			if let Some(radius) = radius {
				builder = builder.with_property("CornerRadius", radius);
			}
			if let Some(radius) = top_left {
				builder = builder.with_property("TopLeftRadius", radius);
			}
			model.child(frame, builder);
			model.child(frame, InstanceBuilder::new("Part").with_property("Size", Vector3::new(2.0, 2.0, 2.0)));
			extract(model).guis[0].viewports[0].clone()
		};
		// r-interface's radius: the scale of the shorter side plus the offset, at most half that side; 400 x 300
		// in an 800 x 600 canvas
		let own = |viewport: &super::Viewport| viewport.corner(viewport.placed([0.0, 0.0, 800.0, 600.0], None), [800.0, 600.0]);
		let circle = corner(Some(UDim::new(0.5, 0)), None);
		assert_eq!(circle.corner_radius, Some([0.5, 0.0]));
		assert_eq!(own(&circle), [150.0 / 800.0, 150.0 / 600.0]);
		assert_eq!(own(&corner(Some(UDim::new(0.1, 20)), None)), [50.0 / 800.0, 50.0 / 600.0]);
		assert_eq!(own(&corner(Some(UDim::new(1.0, 0)), None)), [150.0 / 800.0, 150.0 / 600.0]);
		// a UICorner the file leaves at its default: 8 pixels
		assert_eq!(own(&corner(None, None)), [8.0 / 800.0, 8.0 / 600.0]);
		// laid out by r-interface: its rect, and the offset under its UIScale (a 240 x 160 frame at half scale)
		let half = super::Laid { rect: [10.0, 20.0, 120.0, 80.0], scale: 0.5 };
		assert_eq!(corner(Some(UDim::new(0.1, 20)), None).corner(half, [800.0, 600.0]), [18.0 / 800.0, 18.0 / 600.0]);
		// a current engine's file: the radius in the corners, CornerRadius left at its default
		assert_eq!(corner(Some(UDim::new(0.0, 8)), Some(UDim::new(0.5, 0))).corner_radius, Some([0.5, 0.0]));
	}

	#[test]
	fn a_viewport_frame_drawing_nothing_is_left_to_r_interface() {
		// nothing drawn after it: no image of what draws over it
		let scene = portrait(0.0, false);
		let super::ViewportKind::Framed(framed) = &scene.guis[0].viewports[0].kind else {
			panic!("not framed");
		};
		assert!(framed.over.is_none());
		// its image transparent: no world to draw
		assert!(portrait(1.0, true).guis[0].viewports.is_empty());
	}

	/// An item's preview in a ScreenGui: a backdrop, a ViewportFrame of background transparency `background` holding a
	/// part, and a caption drawn after it with a UIShadow of its own; the backdrop and the frame have one when asked.
	fn shadowed_preview(backdrop_shadow: bool, frame_shadow: bool, background: f32) -> crate::scene::Scene {
		use rbx_dom_weak::types::{CFrame, Matrix3};
		let mut model = ModelBuilder::new("Scene");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
		let gui = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Shop"));
		let backdrop = model.child(gui, InstanceBuilder::new("Frame").with_name("Backdrop").with_property("Size", UDim2::new(UDim::new(0.0, 200), UDim::new(0.0, 240))));
		let frame = model.child(
			gui,
			InstanceBuilder::new("ViewportFrame")
				.with_name("Preview")
				.with_property("Position", UDim2::new(UDim::new(0.0, 20), UDim::new(0.0, 20)))
				.with_property("Size", UDim2::new(UDim::new(0.0, 160), UDim::new(0.0, 160)))
				.with_property("BackgroundTransparency", background)
				.with_property("CameraCFrame", CFrame::new(Vector3::new(0.0, 0.0, 8.0), Matrix3::identity())),
		);
		let world = model.child(frame, InstanceBuilder::new("WorldModel"));
		model.child(world, InstanceBuilder::new("Part").with_name("Item").with_property("Size", Vector3::new(2.0, 2.0, 2.0)));
		let caption = model.child(
			gui,
			InstanceBuilder::new("TextLabel").with_name("Caption").with_property("Position", UDim2::new(UDim::new(0.0, 20), UDim::new(0.0, 190))).with_property("Size", UDim2::new(UDim::new(0.0, 160), UDim::new(0.0, 30))).with_property("Text", "Item"),
		);
		for (parent, shadowed) in [(backdrop, backdrop_shadow), (frame, frame_shadow), (caption, true)] {
			if shadowed {
				model.child(parent, InstanceBuilder::new("UIShadow"));
			}
		}
		extract(model)
	}

	/// What draws over a ViewportFrame's world (a caption after an item's preview) draws no shadow of what lies under
	/// the world: the GUI's own image draws each shadow once, beneath what it belongs to (classes/UIShadow: "all shadows
	/// are rendered below the parent instance"), as when nothing follows the frame.
	#[test]
	fn shadows_beneath_a_viewport_frames_world_are_not_drawn_over_it() {
		use rbx_dom_weak::types::Variant;
		// each UIShadow's parent's name, and whether it draws
		let shadows = |bytes: &[u8]| -> Vec<(String, bool)> {
			let dom = rbx_binary::from_reader(bytes).unwrap();
			dom.descendants()
				.filter(|instance| instance.class == "UIShadow")
				.map(|shadow| (dom.get_by_ref(shadow.parent()).map_or(String::new(), |parent| parent.name.clone()), !matches!(shadow.properties.get(&rbx_dom_weak::ustr("Enabled")), Some(Variant::Bool(false)))))
				.collect()
		};
		for (case, backdrop, frame, background) in [("the frame's shadow", false, true, 0.0), ("the frame's shadow over its transparent background", false, true, 1.0), ("an earlier backdrop's shadow", true, false, 0.0)] {
			let scene = shadowed_preview(backdrop, frame, background);
			let gui = &scene.guis[0];
			let [viewport] = gui.viewports.as_slice() else {
				panic!("{case}: one ViewportFrame: {}", gui.viewports.len());
			};
			let super::ViewportKind::Framed(framed) = &viewport.kind else {
				panic!("{case}: not framed");
			};
			// beneath the world, in the GUI's own image: the shadow under it and the caption's
			let owner = if backdrop { "Backdrop" } else { "Preview" };
			let under = shadows(&gui.content);
			assert!(under.len() == 2 && under.iter().all(|(_, on)| *on) && under.iter().any(|(name, _)| name == owner), "{case}: {under:?}");
			// over the world: the caption's alone
			let (over, _) = framed.over.as_ref().expect("the caption draws over it");
			let over = shadows(over);
			let shown: Vec<&str> = over.iter().filter(|(_, on)| *on).map(|(name, _)| name.as_str()).collect();
			assert_eq!(shown, ["Caption"], "{case}: {over:?}");
		}
	}

	#[test]
	fn guis_draw_their_objects_in_r_interfaces_order() {
		// A (ZIndex 2) holding A1 (1), B (1), a Folder holding C (3), D hidden holding D1
		let mut model = ModelBuilder::new("Order");
		let gui = model.child(model.model, InstanceBuilder::new("ScreenGui").with_name("Gui"));
		let frame = |name: &str, z: i32| InstanceBuilder::new("Frame").with_name(name).with_property("ZIndex", z);
		let a = model.child(gui, frame("A", 2));
		model.child(a, frame("A1", 1));
		model.child(gui, frame("B", 1));
		let folder = model.child(gui, InstanceBuilder::new("Folder"));
		model.child(folder, frame("C", 3));
		let d = model.child(gui, frame("D", 1).with_property("Visible", false));
		model.child(d, frame("D1", 1));
		let document = model.into_document();
		let gui = document.dom.descendants().find(|instance| instance.name == "Gui").unwrap().referent();
		let names = |global: bool| -> Vec<String> { super::draw_order(&document.dom, gui, global).iter().map(|&referent| document.dom.get_by_ref(referent).unwrap().name.clone()).collect() };
		// Sibling: siblings by ZIndex, each followed by what it holds
		assert_eq!(names(false), ["B", "A", "A1", "C"]);
		// Global: everything by ZIndex, ties in tree order
		assert_eq!(names(true), ["A1", "B", "A", "C"]);
	}

	#[test]
	fn a_gradient_runs_across_its_object_as_r_interfaces() {
		// r-interface's gradient_plane: t at a point of a rect (x, y, width, height) in pixels
		let r_interface = |rotation: f32, offset: [f32; 2], rect: [f32; 4], point: [f32; 2]| {
			let angle = rotation.to_radians();
			let (dx, dy) = (angle.cos(), angle.sin());
			let span = (rect[2] / dx.abs().max(1e-12)).min(rect[3] / dy.abs().max(1e-12));
			let (cx, cy) = (rect[0] + rect[2] / 2.0 + offset[0] * rect[2], rect[1] + rect[3] / 2.0 + offset[1] * rect[3]);
			(dx * point[0] + dy * point[1]) / span - (cx * dx + cy * dy) / span + 0.5
		};
		for (rotation, offset) in [(0.0, [0.0, 0.0]), (90.0, [0.0, 0.0]), (45.0, [0.1, -0.2]), (200.0, [0.0, 0.3])] {
			let gradient = super::Gradient { rotation, offset, colors: Vec::new(), transparency: Vec::new() };
			let rect = [30.0, 40.0, 300.0, 120.0];
			let [a, b, c] = gradient.plane([rect[2], rect[3]]);
			for (x, y) in [(0.0, 0.0), (1.0, 0.0), (0.25, 0.75), (1.0, 1.0)] {
				let ours = a * x + b * y + c;
				let theirs = r_interface(rotation, offset, rect, [rect[0] + x * rect[2], rect[1] + y * rect[3]]);
				assert!((ours - theirs).abs() < 1e-4, "{rotation} {offset:?} ({x}, {y}): {ours} against {theirs}");
			}
		}
	}

	#[test]
	fn a_gui_that_cannot_be_written_says_why() {
		// a property holding a value of another type than its class gives it (text in a UDim2 Size, as
		// --set's "[0.3,0,0.3,0]" left one): rbx_binary refuses the GUI's model, r-interface cannot draw it,
		// and the warning names the property
		let mut model = ModelBuilder::new("Gui");
		let part = model.part(&PartSpec { transparency: 1.0, ..Default::default() });
		let gui = model.child(part, InstanceBuilder::new("SurfaceGui").with_name("Sign"));
		model.child(gui, InstanceBuilder::new("ImageLabel").with_name("Ring").with_property("Size", rbx_dom_weak::types::Variant::String("[0.3,0,0.3,0]".into())));
		let scene = extract(model);
		assert!(scene.guis.is_empty());
		assert_eq!(scene.warnings.len(), 1, "{:?}", scene.warnings);
		let warning = &scene.warnings[0];
		assert!(warning.contains("Sign: could not serialise the GUI (not drawn): ") && warning.contains("ImageLabel.Size to be of type UDim2"), "{warning}");
	}

	#[test]
	fn local_gui_images_spritesheets_fonts_and_map_guis_fold_stamps_into_content_hash() {
		use rbx_dom_weak::types::{Content, Font, FontStyle, FontWeight, Vector2};

		let dir = std::env::temp_dir().join(format!("r-object-gui-local-stamp-test-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();

		let sign = dir.join("sign.png");
		let sprite = dir.join("sheet.png");
		let font_ttf = dir.join("custom.ttf");
		let font_json = dir.join("custom_font.json");
		let map_sign = dir.join("map_sign.png");
		std::fs::write(&sign, b"PNG_RED_A_123456").unwrap();
		std::fs::write(&sprite, b"SPRITE_SHEET_V1_").unwrap();
		std::fs::write(&font_ttf, b"TTF_FONT_DATA_V1").unwrap();
		let font_ttf_uri = format!("file:///{}", font_ttf.display().to_string().replace('\\', "/"));
		std::fs::write(&font_json, format!("{{\"name\":\"Custom\",\"faces\":[{{\"name\":\"Regular\",\"weight\":400,\"style\":\"normal\",\"assetId\":\"{font_ttf_uri}\"}}]}}")).unwrap();
		std::fs::write(&map_sign, b"MAP_SIGN_IMG_V1_").unwrap();

		let uri = |p: &std::path::Path| format!("file:///{}", p.display().to_string().replace('\\', "/"));

		// 1. SurfaceGui + BillboardGui + ImageRectOffset sprite sheet + local FontFace JSON (relative path)
		let build_scene = || {
			let mut model = ModelBuilder::new("GuiStamps");
			let part = model.part(&PartSpec::default());
			let surface = model.child(part, InstanceBuilder::new("SurfaceGui").with_name("SurfaceSign"));
			model.child(surface, InstanceBuilder::new("ImageLabel").with_property("ImageContent", Content::from_uri(uri(&sign))));

			let billboard = model.child(part, InstanceBuilder::new("BillboardGui").with_name("BillboardSign").with_property("Size", UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0))));
			model.child(
				billboard,
				InstanceBuilder::new("ImageLabel")
					.with_property("ImageContent", Content::from_uri(uri(&sprite)))
					.with_property("ImageRectOffset", Vector2::new(64.0, 0.0))
					.with_property("ImageRectSize", Vector2::new(64.0, 64.0)),
			);

			let text_gui = model.child(part, InstanceBuilder::new("SurfaceGui").with_name("FontSign"));
			let font = Font { family: "custom_font.json".into(), weight: FontWeight::Regular, style: FontStyle::Normal, cached_face_id: None };
			model.child(text_gui, InstanceBuilder::new("TextLabel").with_property("FontFace", font));

			let mut document = model.into_document();
			document.read_relative_to(&dir);

			// Also attach a lending map (--map) carrying its own SurfaceGui with a local image.
			let mut map = ModelBuilder::new("Setting");
			let map_part = map.part(&PartSpec::default());
			let map_gui = map.child(map_part, InstanceBuilder::new("SurfaceGui").with_name("MapSign"));
			map.child(map_gui, InstanceBuilder::new("ImageLabel").with_property("ImageContent", Content::from_uri(uri(&map_sign))));
			document.add_setting(&map.into_document(), None);
			crate::scene::extract::extract(&document)
		};

		let first = build_scene();
		assert_eq!(first.guis.len(), 4);
		let hash_of = |scene: &crate::scene::Scene, suffix: &str| scene.guis.iter().find(|gui| gui.path.ends_with(suffix)).unwrap().content_hash;

		// Same files -> identical hashes.
		let same = build_scene();
		for name in ["SurfaceSign", "BillboardSign", "FontSign", "MapSign"] {
			assert_eq!(hash_of(&first, name), hash_of(&same, name), "{name} unchanged");
		}

		// Rewrite each file with same length, different bytes -> only that GUI's hash changes.
		std::fs::write(&sign, b"PNG_BLUE_B_12345").unwrap();
		let after_sign = build_scene();
		assert_ne!(hash_of(&first, "SurfaceSign"), hash_of(&after_sign, "SurfaceSign"), "SurfaceGui local image must change hash");
		assert_eq!(hash_of(&first, "BillboardSign"), hash_of(&after_sign, "BillboardSign"));

		std::fs::write(&sprite, b"SPRITE_SHEET_V2_").unwrap();
		let after_sprite = build_scene();
		assert_ne!(hash_of(&first, "BillboardSign"), hash_of(&after_sprite, "BillboardSign"), "BillboardGui ImageRectOffset sheet must change hash");

		// Rewrite the local .ttf referenced inside custom_font.json (without changing the JSON itself).
		std::fs::write(&font_ttf, b"TTF_FONT_DATA_V2").unwrap();
		let after_ttf = build_scene();
		assert_ne!(hash_of(&first, "FontSign"), hash_of(&after_ttf, "FontSign"), "local FontFace .ttf referenced by font JSON must change hash");

		// Rewrite the local image in the --map GUI.
		std::fs::write(&map_sign, b"MAP_SIGN_IMG_V2_").unwrap();
		let after_map = build_scene();
		assert_ne!(hash_of(&first, "MapSign"), hash_of(&after_map, "MapSign"), "GUI under --map must change hash");

		let _ = std::fs::remove_dir_all(&dir);
	}
}
