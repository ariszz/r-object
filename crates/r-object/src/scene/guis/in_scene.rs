//! What the crate `scene` has of `scene::guis`, which itself is in `extract`

use super::*;
use glam::Affine3A;
use glam::Vec3;
use rbx_dom_weak::Instance;
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::WeakDom;
use rbx_dom_weak::types::BrickColor;
use rbx_dom_weak::types::Ref;
use rbx_dom_weak::types::Variant;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Arc;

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
	pub instance: Option<super::super::camera::CameraInstance>,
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
	#[doc(hidden)]
	pub fn of(instance: &Instance) -> Self {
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
	Chrome(super::super::chrome::Chrome),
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

	#[doc(hidden)]
	pub fn of(player: &Instance) -> Side {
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
	#[doc(hidden)]
	pub fn of(bar: bool) -> &'static [TagPart] {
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
#[doc(hidden)]
pub fn name_canvas(name: &str, size: f32) -> [f32; 2] {
	let width = (size * (0.6 * name.chars().count() as f32 + 2.0)).max(4.0 * size + 16.0);
	[(width / 16.0).ceil() * 16.0, 2.0 * (2.0 * size + 10.0)]
}

/// The name's edge: a text stroke at half transparency (fixtures/name-tags.luau). In a 0.747 client one stroke copy
/// over a white wall reads 152 and two overlapping ones 100 (grey 49 at alpha 0.5: 152.0 and 100.5), the light edge
/// over black 114 and 171 (227 at 0.5: 113.5 and 170.3). A joined player's name at 24, 18 and 12 pixels, white and
/// in five TeamColors, before black, white and grey walls (54 cases, two sessions alike to the byte): every pixel of
/// the name within 2 of 255 (0.45, fitted on 18-pixel names before, left up to 12 where the edge meets a wall unlike it).
const NAME_STROKE_TRANSPARENCY: f32 = 0.5;
#[doc(hidden)]
pub const NAME_STROKE_GREY: f32 = 49.0 / 255.0;

/// A name's edge: a dark grey one ([`NAME_STROKE_GREY`]), or a light one (227 of 255) under a dark text, its team's
/// colour: where R + 0.8 G + 0.3 B (0..1) is under 0.794. Weights and bound were fitted on the 128 colours of
/// BrickColor.palette in a 0.747 client and then told the edge of all 80 other BrickColors too; the client's own formula
/// is not known.
#[doc(hidden)]
pub fn name_edge(color: [f32; 3]) -> f32 {
	if color[0] + 0.8 * color[1] + 0.3 * color[2] < 0.794 { NAME_EDGE_LIGHT } else { NAME_STROKE_GREY }
}

#[doc(hidden)]
pub const NAME_EDGE_LIGHT: f32 = 227.0 / 255.0;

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
#[doc(hidden)]
pub fn name_content(name: &str, size: f32, part: TagPart, share: f32, color: [f32; 3], opacity: f32) -> Result<Vec<u8>, rbx_binary::EncodeError> {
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

/// Roblox's own GUI as a GUI the view draws over every other ([`GuiKind::Chrome`]): its content what it shows
/// ([`super::chrome::Chrome::picture`]).
pub fn chrome(chrome: super::super::chrome::Chrome) -> Gui {
	let content = chrome.picture().into_bytes();
	let hash = fnv1a(&content);
	own_gui("CoreGui".into(), Ref::none(), GuiKind::Chrome(chrome), Arc::new(content), hash)
}

/// A GUI with no GUI instance behind it ([`name_tag`], [`chrome`]): its content over everything, plain.
#[doc(hidden)]
pub fn own_gui(path: String, referent: Ref, kind: GuiKind, content: Arc<Vec<u8>>, hash: u64) -> Gui {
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

#[doc(hidden)]
pub fn face_size(size: Vec3, face: u32) -> [f32; 2] {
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

#[doc(hidden)]
pub fn fnv1a(bytes: &[u8]) -> u64 {
	fnv1a_extend(0xcbf29ce484222325u64, bytes)
}

#[doc(hidden)]
pub fn fnv1a_extend(mut hash: u64, bytes: &[u8]) -> u64 {
	for &byte in bytes {
		hash ^= byte as u64;
		hash = hash.wrapping_mul(0x100000001b3);
	}
	hash
}

/// If `uri` names a local file (`file://` or a local filesystem path, with optional `#fragment`),
/// returns that file's path.
#[doc(hidden)]
pub fn local_file_from_uri(uri: &str) -> Option<PathBuf> {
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
