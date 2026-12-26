//! SurfaceGuis and BillboardGuis (notes/render.md "GUIs"). r-interface draws their content (render::r_interface)
//! into textures cached by content, canvas size and scale, in memory and on disk
//! (`<state dir>/guis/<r-interface build>-<code>`, render::gui_files; the content store's too, which a state
//! dir lacking one takes it from). A SurfaceGui is a quad on its part's face, a BillboardGui a
//! quad facing the camera at its anchor's depth, sized in whole pixels; both blend with the
//! transparent geometry (`shaders/gui.wgsl`), and AlwaysOnTop ones are a layer laid over the
//! finished image, Highlights included.
//!
//! A SurfaceGui is laid out and its text drawn from glyphs at the view's device scale per canvas pixel,
//! as a Roblox client draws it, into an image of a whole number of texels a canvas pixel by how
//! much the view magnifies it ([`surface_scale`], [`surface_glyph_scale`]). Sizes in GUI pixels follow
//! Studio's capture viewport otherwise: a BillboardGui's pixel offsets, text and lines scale with the
//! image height, `height / 744` device pixels per GUI pixel (744 GUI pixels is the capture viewport's
//! height at DPI 144, so a 1116 px tall render is Studio's 1.5), unless a view sets `guiScale`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use parking_lot::Mutex;
use rayon::prelude::*;
use wgpu::util::DeviceExt;

use super::camera::Camera;
use super::pipelines::{DEPTH_FORMAT, HDR_FORMAT, LIGHTS, Maker, OUTPUT_FORMAT, SAMPLE_COUNTS, SHADOW, VOXEL_READ};
use super::gui_files::GuiImage;
use super::gui_fit::Fit;
use super::resources::{GpuTexture, Weighed};
use super::{ViewRequest, r_interface};
use crate::scene::Scene;
use crate::scene::guis::{GRADIENT_KEYS, Gui, GuiKind, ScreenArea, TextPanel, ViewportKind};


const COMMON: &str = include_str!("../../shaders/common.wgsl");
const GUI: &str = include_str!("../../shaders/gui.wgsl");
const GUI_COMPOSITE: &str = include_str!("../../shaders/gui_composite.wgsl");
const GUI_PREMULTIPLY: &str = include_str!("../../shaders/gui_premultiply.wgsl");

/// Device pixels per canvas pixel of Studio's SurfaceGui images: its edit viewport snaps a SurfaceGui's rects to 1/1.5
/// canvas pixel and rasterises its glyphs at 1.5 x TextSize (gui-surface-basics: magnified, one-pixel frames come out
/// 0.67 or 1.33 canvas pixels). A Roblox client lays a SurfaceGui out at its device scale ([`surface_glyph_scale`]);
/// r-object's images of magnified ones are doublings of this ([`surface_scale`]).
pub const SURFACE_SCALE: f32 = 1.5;

/// The scale a SurfaceGui is laid out and its text rasterised at, whatever its image's scale: the view's device scale
/// (its GUI scale, `view_gui_scale`) to the nearest quarter, at least 1. A Roblox client lays a SurfaceGui out at its
/// device scale per canvas pixel (TextBounds, line breaks, AutomaticSize, TextScaled: those of a ScreenGui at that
/// scale) and draws its text from glyphs of that many texels a canvas pixel, magnified bilinearly with the view, its
/// frames as geometry (fixtures/world-guis.luau "text", 1 to 20 device pixels a canvas pixel at device scale 1: text
/// rows 0.19-0.29 rms of white from a client's when laid out at the image's scale, 0.001-0.032 so; "labels" at device
/// scale 1.5: every label's TextBounds a 1.5 ScreenGui's, the canvases 0.164-0.167 rms from a client's when laid out at
/// 1, 0.013-0.019 at 1.5). Studio's edit viewport at DPI 144 lays it out at 1.5 too ([`SURFACE_SCALE`]). A display's
/// scale comes in quarters (100 %, 125 %...): an image height's own `height / 744` is rounded to one, which keeps the
/// layout's grid in r-interface's atlas a few device pixels (r_interface::layout_step); no client draws below 1.
pub fn surface_glyph_scale(view_gui_scale: f32) -> f32 {
	if !view_gui_scale.is_finite() {
		return 1.0;
	}
	((view_gui_scale * 4.0).round() / 4.0).max(1.0)
}

/// The share of a view `height` pixels tall that its whole GUI pixels fill at `gui_scale`: 1 where the scale divides the
/// height, or none is given (the view is then [`REFERENCE_HEIGHT`] GUI pixels tall). A Roblox client sizes a billboard and
/// puts its corner on a whole pixel on a grid of that many rows, counted from the view's centre, and shows the grid as
/// tall as the view: at 404 pixels and scale 1.5 (269 GUI pixels, 403.5 rows) a panel 330 pixels wide covers a quarter of
/// the pixel beyond it on either side, one 189.68 wide is drawn 189 wide, and one whose corner is at 72.42 starts at 73
/// (the scene board's billboard panels in a 0.751 client, sim/refs-gui sim-53d9d2c: 76 of 78 edges of 23 scenes so, 49 on
/// the view's own pixels).
#[doc(hidden)]
pub fn whole_gui_rows(height: u32, gui_scale: Option<f32>) -> f32 {
	let Some(scale) = gui_scale.filter(|scale| *scale > 0.0) else {
		return 1.0;
	};
	let rows = height as f32 / scale;
	// (a height the scale divides comes out whole but for the division's own rounding)
	let whole = (rows + 1e-3).floor();
	if whole >= 1.0 && rows - whole > 1e-3 { whole / rows } else { 1.0 }
}

/// Device pixels per canvas pixel a SurfaceGui's image is drawn at, from its canvas's corners projected into the view's
/// pixels (top-left, top-right, bottom-left, bottom-right; `None` behind the camera), by the most a canvas pixel covers
/// on screen: its glyph scale (the view's device scale, [`surface_glyph_scale`]: 1 or more) at that many device pixels
/// or less, 2 up to two, else the doubling of SURFACE_SCALE at or past it (3, 6, 12...). At the glyph scale the image
/// holds the layout's pixels and glyphs one texel each, as the client draws them (a 1.5 client snaps a one-pixel frame
/// to 1.33 canvas pixels on that grid and draws its glyphs' texels 1:1 at 1.5 device pixels a canvas pixel;
/// fixtures/world-guis.luau "text" seen at 1.25 and 1.5 by a 1.5 client: rows 0.032-0.061 rms of white from a
/// client's drawn at 2, 0.006-0.036 so). Past it each a whole number, so that the edges of the canvas's pixels are
/// its texels' edges and the four 4x-MSAA reads
/// (gui.wgsl `gui_sample`) show a frame's coverage as a client's geometry does (fixtures/world-guis.luau "sampling": the
/// fine board's one-pixel lines 2 to 5.6 times smaller 67-79 -> 98-100 % within 2 of a client's, and at 1.01 device
/// pixels a canvas pixel 83 -> 99.5 %, where an image at 1.5 put every other edge inside a texel), and a canvas the view
/// magnifies keeps edges a pixel wide (a 32 x 24 canvas at 32 device pixels a canvas pixel: frames as geometry, where
/// an image at 1.5 ramped over 21 pixels). The texture's size limit caps it ([`GuiKey::new`]).
#[doc(hidden)]
pub fn surface_scale(canvas: [f32; 2], corners: [Option<glam::Vec2>; 4], glyph_scale: f32) -> f32 {
	let [Some(a), Some(b), Some(c), Some(d)] = corners else {
		return glyph_scale.max(2.0);
	};
	let across = a.distance(b).max(c.distance(d)) / canvas[0].max(1e-3);
	let down = a.distance(c).max(b.distance(d)) / canvas[1].max(1e-3);
	let shown = across.max(down);
	if shown.is_nan() || shown <= glyph_scale.max(1.0) {
		return glyph_scale.max(1.0);
	}
	if shown <= 2.0 {
		return 2.0;
	}
	// (at most 2^10 times: a canvas pixel over 1,500 device pixels wide)
	SURFACE_SCALE * 2f32.powf((shown / SURFACE_SCALE).log2().ceil().min(10.0))
}

/// The capture viewport's height in GUI pixels (1116 device pixels at DPI 144).
pub const REFERENCE_HEIGHT: f32 = 744.0;
/// The largest GUI texture side (device pixels, margins included); bigger canvases are drawn at a
/// smaller scale.
#[doc(hidden)]
pub const MAX_TEXTURE: f32 = 2048.0;
/// A ScreenGui's, and a SurfaceGui's drawn no finer than its glyph scale ([`GuiKey::largest`]): a whole 4K view at its own pixels, as a client draws it (fixtures/screen-guis.luau
/// "fine" at 3840 x 2160 in a Roblox client: one-pixel lines whole; drawn at 2048 and magnified they
/// were 27 % within 2 of 255), within one of r-interface's atlases (render::r_interface, 4096 a side).
#[doc(hidden)]
pub const MAX_SCREEN_TEXTURE: f32 = 4088.0;
/// Device pixels of GUI content drawn by one r-interface call at most, and how many calls run at once: r-interface
/// draws a call's atlas on the GPU in one frame, kept about the size of a screen (a long GPU
/// submission can make the driver reset the device, every other app's included).
#[doc(hidden)]
pub const BATCH_PIXELS: u64 = 2048 * 2048;
/// r-interface calls one resolution of GUIs makes at once (r-interface's service draws one atlas at a time; the
/// others run their Luau, are written and read meanwhile).
#[doc(hidden)]
pub const R_INTERFACE_WORKERS: usize = 3;
/// r-interface's revision while its native app has no build ([`r_interface::revision`]): nothing is cached on disk.
#[doc(hidden)]
pub const UNBUILT: &str = "unbuilt";
/// How long a GUI whose content could not be drawn is not tried again.
#[doc(hidden)]
pub const FAILURE_TTL: Duration = Duration::from_secs(60);

pub(crate) const R_INTERFACE_NOT_FOUND_PREFIX: &str = "r-interface not found";
/// Why GUIs are not drawn without an r-interface ([`r_interface::locate_from`]), and what to do about it.
#[doc(hidden)]
pub const R_INTERFACE_NOT_FOUND: &str = "r-interface not found (put its release program `r-interface` on PATH, or set R_OBJECT_R_INTERFACE to that program or to a source checkout)";
pub(crate) const R_OBJECT_R_INTERFACE_INVALID_PREFIX: &str = "R_OBJECT_R_INTERFACE points at ";

/// Whether a GUI skip reason is a permanent configuration/environment cause (missing `r-interface` or an
/// explicitly invalid `R_OBJECT_R_INTERFACE`) that cannot recover on a draw-time retry within the same run.
#[doc(hidden)]
pub fn is_unrecoverable_gui_skip(reason: &str) -> bool {
	reason.starts_with(R_INTERFACE_NOT_FOUND_PREFIX) || reason.starts_with(R_OBJECT_R_INTERFACE_INVALID_PREFIX)
}

/// Emits a `crate::say` warning at most once per run per distinct invalid-`R_OBJECT_R_INTERFACE` cause found in
/// `report.skipped` (avoiding per-frame warning spam in multi-frame clips).
#[doc(hidden)]
pub fn warn_invalid_r_interface_once(warned: &mut std::collections::HashSet<String>, report: &crate::scene::guis::GuiReport) {
	for skip in &report.skipped {
		if skip.reason.starts_with(R_OBJECT_R_INTERFACE_INVALID_PREFIX) && warned.insert(skip.reason.clone()) {
			crate::say(&format!("warning: {}", skip.reason));
		}
	}
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[doc(hidden)]
pub struct GuiVertex {
	#[doc(hidden)]
	pub position: [f32; 3],
	#[doc(hidden)]
	pub uv: [f32; 2],
	#[doc(hidden)]
	pub normal: [f32; 3],
	/// x LightInfluence, y Brightness, z overlay transparency (a name tag's fade), w how its letters are read (gui.wgsl
	/// `gui_letters`: 1 on an opaque panel, 2 on nothing, 0 with the rest of the image)
	#[doc(hidden)]
	pub params: [f32; 4],
}

impl GuiVertex {
	const ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x3, 3 => Float32x4];

	fn layout() -> wgpu::VertexBufferLayout<'static> {
		wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<GuiVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &Self::ATTRIBUTES }
	}
}

/// What a GUI's texture holds: its content, canvas size (1/1024 GUI pixel), scale (1/1024) and
/// whether it clips (else the texture keeps margins for what overflows the canvas), where in the
/// canvas the GUI is laid out (a ScreenGui below the top bar or in its band: [`GuiKey::laid_out_in`]),
/// and the scale it is laid out and its text rasterised at ([`GuiKey::with_glyph_scale`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GuiKey {
	#[doc(hidden)]
	pub content: u64,
	#[doc(hidden)]
	pub width: u32,
	#[doc(hidden)]
	pub height: u32,
	#[doc(hidden)]
	pub scale: u32,
	#[doc(hidden)]
	pub clips: bool,
	/// The layout's rect in the canvas (x, y, width, height, 1/1024 GUI pixel); all zero: the canvas.
	#[doc(hidden)]
	pub inner: [u32; 4],
	/// The glyph scale (1/1024); zero: laid out at `scale`.
	#[doc(hidden)]
	pub glyphs: u32,
}

impl GuiKey {
	/// The same view's key of other content.
	pub(super) fn with_content(self, content: u64) -> Self {
		Self { content, ..self }
	}

	#[doc(hidden)]
	pub fn new(content: u64, canvas: [f32; 2], scale: f32, clips: bool) -> Self {
		Self::within(content, canvas, scale, clips, MAX_TEXTURE)
	}

	/// [`GuiKey::new`] with a texture side of at most `largest` device pixels.
	#[doc(hidden)]
	pub fn within(content: u64, canvas: [f32; 2], scale: f32, clips: bool, largest: f32) -> Self {
		// a canvas bigger than a texture can hold is drawn at a smaller scale (the margins: a quarter of
		// the canvas and 8 GUI pixels on each side, up to a device pixel more each when rounded up)
		let side = canvas[0].max(canvas[1]);
		let extent = if clips { side } else { side * 1.5 + 16.0 };
		let scale = scale.min((largest - 3.0) / extent.max(1.0));
		let quantize = |value: f32, steps: f32| (value * steps).round().clamp(1.0, u32::MAX as f32) as u32;
		// the scale rounded down, so a capped one stays within the limit
		let scale = (scale * 1024.0).floor().max(1.0) as u32;
		Self { content, width: quantize(canvas[0], 1024.0), height: quantize(canvas[1], 1024.0), scale, clips, inner: [0; 4], glyphs: 0 }
	}

	/// The key with its GUI laid out and its text rasterised at `glyph_scale` device pixels per GUI pixel, its
	/// image still drawn at its scale: the text magnified (or minified) from those rasters, the frames sharp at
	/// the scale (r-interface's `--glyph-scale`; a SurfaceGui's [`surface_glyph_scale`]).
	/// A scale capped to the texture ([`GuiKey::within`]) is lowered to the nearest multiple of half the glyph
	/// scale (or, below that, a halving of it), whose device pixels fall on the layout's grid (r_interface::layout_step;
	/// a 64 x 40 canvas that does not clip, seen at 15 device pixels a canvas pixel, was capped to 18.26: its
	/// text off its canvas's grid in r-interface's atlas, rows 0.05 rms from a client's).
	#[doc(hidden)]
	pub fn with_glyph_scale(self, glyph_scale: f32) -> Self {
		let mut key = Self { glyphs: (glyph_scale * 1024.0).round().max(1.0) as u32, ..self };
		let (scale, glyph_scale) = (key.scale(), key.glyphs as f32 / 1024.0);
		if r_interface::layout_step(scale, glyph_scale).is_none() {
			let half = glyph_scale * 0.5;
			let lowered = if scale >= half { (scale / half).floor() * half } else { glyph_scale / 2f32.powf((glyph_scale / scale).log2().ceil()) };
			key.scale = (lowered * 1024.0).floor().max(1.0) as u32;
		}
		key
	}

	/// The key of a SurfaceGui whose image is drawn at `scale`, its text rasterised at `glyph_scale`
	/// ([`GuiKey::with_glyph_scale`]).
	#[doc(hidden)]
	pub fn surface(content: u64, canvas: [f32; 2], scale: f32, glyph_scale: f32, clips: bool) -> Self {
		Self::within(content, canvas, scale, clips, Self::largest_at(scale, glyph_scale)).with_glyph_scale(glyph_scale)
	}

	/// The largest side of a SurfaceGui's texture at `scale`: past MAX_TEXTURE while it holds no more than the texels a
	/// client draws its letters from. At half of them it shows other letters, since a client filters the nearest four texels
	/// however small the panel is on screen (r-object board "world-text/fixed-canvas-1600": 1600 x 900, 2400 texels wide at
	/// 1.5, drawn at 0.75 with 1,017 pixels of its letters more than 2 off).
	fn largest_at(scale: f32, glyph_scale: f32) -> f32 {
		if scale <= glyph_scale { MAX_SCREEN_TEXTURE } else { MAX_TEXTURE }
	}

	/// The largest side of its texture, margins included.
	#[doc(hidden)]
	pub fn largest(&self) -> f32 {
		self.glyph_scale().map_or(MAX_TEXTURE, |glyph_scale| Self::largest_at(self.scale(), glyph_scale))
	}

	/// The scale the GUI is laid out and its text rasterised at, when not its image's ([`GuiKey::with_glyph_scale`]).
	#[doc(hidden)]
	pub fn glyph_scale(&self) -> Option<f32> {
		(self.glyphs != 0).then(|| self.glyphs as f32 / 1024.0)
	}

	/// The key with its GUI laid out in `layout` (x, y, width, height in GUI pixels of the canvas) and
	/// drawn over the whole canvas: a ScreenGui's inset canvas within the view (render::r_interface::inset_content).
	fn laid_out_in(self, layout: [f32; 4]) -> Self {
		let inner = layout.map(|value| (value * 1024.0).round().clamp(0.0, u32::MAX as f32) as u32);
		let whole = inner == [0, 0, self.width, self.height];
		Self { inner: if whole { [0; 4] } else { inner }, ..self }
	}

	#[doc(hidden)]
	pub fn canvas(&self) -> [f32; 2] {
		[self.width as f32 / 1024.0, self.height as f32 / 1024.0]
	}

	/// Where the GUI is laid out in the canvas (x, y, width, height in GUI pixels): the canvas itself, or
	/// the rect [`GuiKey::laid_out_in`] gave.
	#[doc(hidden)]
	pub fn inner(&self) -> [f32; 4] {
		self.inset().unwrap_or_else(|| {
			let [width, height] = self.canvas();
			[0.0, 0.0, width, height]
		})
	}

	/// The rect [`GuiKey::laid_out_in`] gave, when the GUI is not laid out in the whole canvas.
	#[doc(hidden)]
	pub fn inset(&self) -> Option<[f32; 4]> {
		(self.inner != [0; 4]).then(|| self.inner.map(|value| value as f32 / 1024.0))
	}

	#[doc(hidden)]
	pub fn scale(&self) -> f32 {
		self.scale as f32 / 1024.0
	}

	/// Device pixels kept on each side of a canvas that does not clip: Studio draws what overflows it
	/// (gui-surface-misc: overflow), here up to a quarter of the canvas and 8 GUI pixels; with a glyph scale,
	/// whole pixels of its layout (r_interface::alignment, so the canvas starts on its layout's grid in r-interface's atlas)
	/// while that keeps the image within the largest texture.
	#[doc(hidden)]
	pub fn margin(&self) -> [u32; 2] {
		if self.clips {
			return [0, 0];
		}
		let align = r_interface::alignment(self.scale(), self.glyph_scale());
		self.canvas().map(|size| {
			let margin = ((size * 0.25 + 8.0) * self.scale()).ceil() as u32;
			let aligned = margin.div_ceil(align) * align;
			let drawn = r_interface::image_size([size, size], self.scale(), [aligned, aligned]).0;
			if drawn as f32 <= self.largest() { aligned } else { margin }
		})
	}

	/// The fit of its image while nothing reaches past its margins.
	#[doc(hidden)]
	pub fn fit(&self) -> Fit {
		let [x, y] = self.margin();
		Fit { scale: self.scale(), margins: [x, y, x, y] }
	}

	/// The fit of its image with content reaching `reach` GUI pixels past the canvas (left, top, right, bottom).
	#[doc(hidden)]
	pub fn fit_reaching(&self, reach: [f32; 4]) -> Fit {
		if self.clips { self.fit() } else { self.fit().reaching(self.canvas(), self.glyph_scale().unwrap_or(self.scale()), reach, self.largest() as u32) }
	}

	/// The scales r-interface draws `fit` at: the image's, and the one its text is laid out at when another.
	fn drawn_at(&self, fit: &Fit) -> (f32, Option<f32>) {
		(fit.scale, self.glyph_scale().or((fit.scale != self.scale()).then(|| self.scale())))
	}

	/// The image's extent in canvas fractions: (left, top, right, bottom), beyond 0..1 by the margins.
	#[doc(hidden)]
	pub fn extent(&self) -> [f32; 4] {
		self.fit().extent(self.canvas())
	}

	/// Its file in the disk cache ([`GuiImage`]'s `.gui`).
	#[doc(hidden)]
	pub fn file_name(&self) -> String {
		format!("{}.gui", self.stem())
	}

	fn stem(&self) -> String {
		let inset = if self.inner == [0; 4] { String::new() } else { format!("-in{}_{}_{}_{}", self.inner[0], self.inner[1], self.inner[2], self.inner[3]) };
		let glyphs = if self.glyphs == 0 { String::new() } else { format!("-g{}", self.glyphs) };
		format!("{:016x}-{}x{}-{}{}{inset}{glyphs}", self.content, self.width, self.height, self.scale, if self.clips { "" } else { "-overflow" })
	}
}

pub struct GuiTexture {
	#[doc(hidden)]
	pub texture: GpuTexture,
	#[doc(hidden)]
	pub group: wgpu::BindGroup,
	/// The share of the texture the canvas and its margins cover (u, v): the texture is whole device
	/// pixels.
	#[doc(hidden)]
	pub uv: [f32; 2],
	/// How it holds the canvas.
	#[doc(hidden)]
	pub fit: Fit,
	/// Where its texture goes once dropped: a frame's own image's, after that frame is submitted
	/// ([`GuiUploads`])
	#[doc(hidden)]
	pub recycle: Option<Arc<GuiUploads>>,
	/// Where r-interface laid out the GUI's ViewportFrames in it (gui_files::Frames): where their worlds are drawn over it
	/// ([`FramedDraw::place`]).
	#[doc(hidden)]
	pub frames: Option<super::gui_files::Frames>,
	/// Its letters, when its texture is a sheet of them and not the GUI's picture (gui_letters::Sheet).
	#[doc(hidden)]
	pub letters: Option<Arc<super::gui_letters::Letters>>,
}

/// Where r-interface laid out the ViewportFrame of `index` in a GUI's image (its texture's [`GuiTexture::frames`]).
#[doc(hidden)]
pub fn laid(texture: Option<&GuiTexture>, index: usize) -> Option<crate::scene::guis::Laid> {
	texture.and_then(|texture| texture.frames.as_deref()).and_then(|frames| frames.get(index).copied().flatten())
}

impl Drop for GuiTexture {
	fn drop(&mut self) {
		if let Some(uploads) = self.recycle.take()
			&& let Some(held) = self.texture.held()
		{
			uploads.give_back(held.texture, held.view, self.group.clone());
		}
	}
}

/// What a clip's GUI uploads go through again frame after frame ([`Renderer::upload_guis`]): two
/// staging buffers taking turns, each mapped again once its last copies are done, and the textures
/// of images only one frame drew, back from that frame once it is submitted (dropped after its
/// render: a later copy into one queues after the draws that read it), for the next image of their
/// size. An animated GUI is a new image every frame, its size the same: 13 telegraphs made a ~25 MB
/// staging buffer and 13 textures with their bind groups every frame, 1.1 ms of each frame's upload
/// for the buffer alone.
#[derive(Default)]
pub struct GuiUploads {
	#[doc(hidden)]
	pub staging: Mutex<StagingPair>,
	#[doc(hidden)]
	pub textures: Mutex<Vec<Recycled>>,
	/// Recycled `RENDER_ATTACHMENT` GUI textures from GPU premultiply ([`Renderer::encode_atlas_cells`]).
	#[doc(hidden)]
	pub premul_textures: Mutex<Vec<Recycled>>,
	/// Cached single-cell origin `(0, 0)` premultiply bind group for the current source atlas texture.
	#[doc(hidden)]
	pub premul_atlas: Mutex<Option<(wgpu::Texture, wgpu::BindGroup)>>,
}

/// A GUI texture given back ([`GuiUploads`]): its size and levels, its view and bind group, when.
#[doc(hidden)]
pub struct Recycled {
	size: (u32, u32, u32),
	texture: wgpu::Texture,
	view: wgpu::TextureView,
	group: wgpu::BindGroup,
	given: Instant,
}

#[derive(Default)]
#[doc(hidden)]
pub struct StagingPair {
	#[doc(hidden)]
	pub buffers: [Option<(wgpu::Buffer, super::gpu::Submitted)>; 4],
	#[doc(hidden)]
	pub turn: usize,
	#[doc(hidden)]
	pub used: Option<Instant>,
}

/// Recycled GUI textures kept past this go (a clip's frames take theirs back within a frame or two)
const GUI_TEXTURES_KEPT: usize = 64;
/// What the uploads keep goes after this long unused ([`GuiUploads::trim`])
const GUI_UPLOADS_KEPT_FOR: std::time::Duration = std::time::Duration::from_secs(2);

impl GuiUploads {
	fn give_back(&self, texture: wgpu::Texture, view: wgpu::TextureView, group: wgpu::BindGroup) {
		let pool = if texture.usage().contains(wgpu::TextureUsages::RENDER_ATTACHMENT) { &self.premul_textures } else { &self.textures };
		let mut textures = pool.lock();
		if textures.len() >= GUI_TEXTURES_KEPT {
			textures.remove(0);
		}
		textures.push(Recycled { size: (texture.width(), texture.height(), texture.mip_level_count()), texture, view, group, given: Instant::now() });
	}

	#[doc(hidden)]
	pub fn take(&self, width: u32, height: u32, levels: u32) -> Option<(wgpu::Texture, wgpu::TextureView, wgpu::BindGroup)> {
		let mut textures = self.textures.lock();
		let index = textures.iter().rposition(|entry| entry.size == (width, height, levels))?;
		let Recycled { texture, view, group, .. } = textures.remove(index);
		Some((texture, view, group))
	}

	#[doc(hidden)]
	pub fn take_render_target(&self, width: u32, height: u32) -> Option<(wgpu::Texture, wgpu::TextureView, wgpu::BindGroup)> {
		let mut textures = self.premul_textures.lock();
		let index = textures.iter().rposition(|entry| entry.size == (width, height, 1))?;
		let Recycled { texture, view, group, .. } = textures.remove(index);
		Some((texture, view, group))
	}

	/// Lets go of the staging buffers and textures unused for a while; returns their bytes.
	pub fn trim(&self, all: bool) -> u64 {
		let mut freed = 0;
		{
			let mut staging = self.staging.lock();
			if all || staging.used.is_some_and(|used| used.elapsed() > GUI_UPLOADS_KEPT_FOR) {
				for (buffer, _) in staging.buffers.iter_mut().filter_map(Option::take) {
					freed += buffer.size();
				}
				staging.used = None;
			}
		}
		for pool in [&self.textures, &self.premul_textures] {
			pool.lock().retain(|entry| {
				let keep = !all && entry.given.elapsed() <= GUI_UPLOADS_KEPT_FOR;
				if !keep {
					let (width, height, levels) = entry.size;
					freed += (0..levels).map(|level| ((width >> level).max(1) as u64) * ((height >> level).max(1) as u64) * 4).sum::<u64>();
				}
				keep
			});
		}
		if all {
			*self.premul_atlas.lock() = None;
		}
		freed
	}
}

impl Weighed for GuiTexture {
	fn bytes(&self) -> u64 {
		self.texture.bytes()
	}
}

/// What a ViewportFrame's world adds to a GUI draw (`shaders/gui.wgsl` GuiWindow): the frame's rect in
/// the quad's uv (left, top, right, bottom) and the image's tint (ImageColor3, and its opacity in w; 0:
/// no world); for a framed one (`mode` x 1) its UIGradient: `plane` gives t over the frame, `mode` y
/// and z count `colors` (t, r, g, b) and `transparency` (t, value) keypoints; `corner` xy its UICorner's
/// radius in the quad's uv (0: square corners), z a framed one's Rotation (radians) and w the quad's pixels
/// per uv across over those down.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
#[doc(hidden)]
pub struct WindowUniform {
	#[doc(hidden)]
	pub rect: [f32; 4],
	#[doc(hidden)]
	pub tint: [f32; 4],
	#[doc(hidden)]
	pub mode: [f32; 4],
	/// Its gradient's t over the picture (scene::guis::Gradient::plane) and the steps it is taken in (`Gradient::drawn`).
	#[doc(hidden)]
	pub plane: [f32; 4],
	#[doc(hidden)]
	pub colors: [[f32; 4]; GRADIENT_KEYS],
	#[doc(hidden)]
	pub transparency: [[f32; 4]; GRADIENT_KEYS],
	#[doc(hidden)]
	pub corner: [f32; 4],
	/// An image's coordinates at its rect's corners (scene::guis::ImagePlace::uv), or a shape's [`ShapeEdges`] in uv down.
	#[doc(hidden)]
	pub image: [f32; 4],
	/// The TextStroke of the letters this quad shows (scene::guis::Gui::text_stroke), opacity 0 without one.
	#[doc(hidden)]
	pub text_stroke: [f32; 4],
	/// What the frames that hold an image or a shape leave of the canvas for it (scene::guis::Viewport::clip), in the quad's uv.
	#[doc(hidden)]
	pub clip: [f32; 4],
}

/// The GUI pipelines: in the scene (per MSAA sample count) and over the finished image, each made the
/// first time a GUI draws with it.
pub struct GuiPipelines {
	maker: Maker,
	#[doc(hidden)]
	pub layout: wgpu::BindGroupLayout,
	#[doc(hidden)]
	pub sampler: wgpu::Sampler,
	/// A window's world as the view sees it (group 2), and the group for a GUI without one.
	#[doc(hidden)]
	pub window_layout: wgpu::BindGroupLayout,
	#[doc(hidden)]
	pub window_sampler: wgpu::Sampler,
	/// What an image is read with (scene::guis::Pictured): smooth and pixelated, each cut at its edge or repeated.
	#[doc(hidden)]
	pub image_samplers: [wgpu::Sampler; 4],
	#[doc(hidden)]
	pub no_window: wgpu::BindGroup,
	/// A GUI texture of nothing (group 1): what draws over a framed ViewportFrame when nothing does
	#[doc(hidden)]
	pub no_texture: wgpu::BindGroup,
	/// 1 x 1, zero
	#[doc(hidden)]
	pub blank: wgpu::TextureView,
	module: wgpu::ShaderModule,
	pipeline_layout: wgpu::PipelineLayout,
	scene: [std::sync::OnceLock<wgpu::RenderPipeline>; SAMPLE_COUNTS.len()],
	overlay: std::sync::OnceLock<wgpu::RenderPipeline>,
	#[doc(hidden)]
	pub composite_layout: wgpu::BindGroupLayout,
	composite: std::sync::OnceLock<wgpu::RenderPipeline>,
	/// An in-process r-interface's atlas made GUI texels (shaders/gui_premultiply.wgsl), with its texture's layout and static
	/// zero-origin uniform buffer for single-cell atlases.
	premultiply: std::sync::OnceLock<(wgpu::BindGroupLayout, wgpu::RenderPipeline, wgpu::Buffer)>,
}

impl GuiPipelines {
	pub fn new(maker: Maker, frame_layout: &wgpu::BindGroupLayout) -> Self {
		let device = &maker.device;
		let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("gui texture"),
			entries: &[
				wgpu::BindGroupLayoutEntry {
					binding: 0,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
					count: None,
				},
				wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
			],
		});
		let window_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("gui window"),
			entries: &[
				wgpu::BindGroupLayoutEntry {
					binding: 0,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
					count: None,
				},
				wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
				wgpu::BindGroupLayoutEntry {
					binding: 2,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
					count: None,
				},
				// the share of each pixel an opaque surface of the world covers (ViewImage::opaque_share)
				wgpu::BindGroupLayoutEntry {
					binding: 3,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
					count: None,
				},
			],
		});
		// the world is drawn at the view's size and read pixel for pixel: no mips, no anisotropy
		let window_sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("gui window"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
		let image_samplers = [(false, false), (false, true), (true, false), (true, true)].map(|(pixelated, repeated)| {
			let filter = if pixelated { wgpu::FilterMode::Nearest } else { wgpu::FilterMode::Linear };
			let address = if repeated { wgpu::AddressMode::Repeat } else { wgpu::AddressMode::ClampToEdge };
			device.create_sampler(&wgpu::SamplerDescriptor { label: Some("gui image"), mag_filter: filter, min_filter: filter, mipmap_filter: filter, address_mode_u: address, address_mode_v: address, ..Default::default() })
		});
		// wgpu clears a new texture to zero: transparent, nothing opaque (a window drawn without its share)
		let blank = device
			.create_texture(&wgpu::TextureDescriptor {
				label: Some("gui no window"),
				size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
				mip_level_count: 1,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format: wgpu::TextureFormat::Rgba8Unorm,
				usage: wgpu::TextureUsages::TEXTURE_BINDING,
				view_formats: &[],
			})
			.create_view(&Default::default());
		let no_window = {
			// the uniform's zero opacity draws none
			let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("gui no window"), contents: bytemuck::bytes_of(&WindowUniform::default()), usage: wgpu::BufferUsages::UNIFORM });
			device.create_bind_group(&wgpu::BindGroupDescriptor {
				label: Some("gui no window"),
				layout: &window_layout,
				entries: &[
					wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&blank) },
					wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&window_sampler) },
					wgpu::BindGroupEntry { binding: 2, resource: uniform.as_entire_binding() },
					wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&blank) },
				],
			})
		};
		// Text on a flat panel reads at the pixel centre with a linear filter (gui.wgsl `fs_gui_covered`).
		let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
			label: Some("gui"),
			mag_filter: wgpu::FilterMode::Linear,
			min_filter: wgpu::FilterMode::Linear,
			mipmap_filter: wgpu::FilterMode::Linear,
			anisotropy_clamp: 16,
			..Default::default()
		});
		let no_texture = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("gui no texture"),
			layout: &layout,
			entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&blank) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) }],
		});
		let source = format!("{}\n{}\n{}\n{}\n{}", super::pipelines::shader_source("common.wgsl", COMMON), super::pipelines::shader_source("shadow.wgsl", SHADOW), super::pipelines::shader_source("lights.wgsl", LIGHTS), super::pipelines::shader_source("gui.wgsl", GUI), super::pipelines::shader_source("voxel_read.wgsl", VOXEL_READ));
		let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("gui"), source: wgpu::ShaderSource::Wgsl(source.into()) });
		let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("gui"), bind_group_layouts: &[frame_layout, &layout, &window_layout], push_constant_ranges: &[] });
		let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("gui composite"),
			entries: &[
				wgpu::BindGroupLayoutEntry {
					binding: 0,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
					count: None,
				},
				wgpu::BindGroupLayoutEntry {
					binding: 1,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
					count: None,
				},
			],
		});
		Self { layout, sampler, window_layout, window_sampler, image_samplers, no_window, no_texture, blank, module, pipeline_layout, scene: Default::default(), overlay: std::sync::OnceLock::new(), composite_layout, composite: std::sync::OnceLock::new(), premultiply: std::sync::OnceLock::new(), maker }
	}

	fn pipeline(&self, label: &str, entry: &str, samples: u32, format: wgpu::TextureFormat, depth: Option<wgpu::DepthStencilState>) -> wgpu::RenderPipeline {
		self.maker.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
			label: Some(label),
			layout: Some(&self.pipeline_layout),
			vertex: wgpu::VertexState { module: &self.module, entry_point: Some("vs_gui"), buffers: &[GuiVertex::layout()], compilation_options: Default::default() },
			primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
			depth_stencil: depth,
			multisample: wgpu::MultisampleState { count: samples, mask: !0, alpha_to_coverage_enabled: false },
			fragment: Some(wgpu::FragmentState {
				module: &self.module,
				entry_point: Some(entry),
				targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
				compilation_options: Default::default(),
			}),
			multiview: None,
			cache: self.maker.cache.as_ref(),
		})
	}

	#[doc(hidden)]
	pub fn prewarm_live(&self, samples: u32) {
		let _ = self.scene(samples);
		let _ = self.overlay();
		let _ = self.premultiply();
	}

	#[doc(hidden)]
	pub fn scene(&self, samples: u32) -> &wgpu::RenderPipeline {
		// (a sample count the pipelines are not made for draws with the first's)
		let index = SAMPLE_COUNTS.iter().position(|&count| count == samples).unwrap_or(0);
		self.maker.once(&self.scene[index], &"gui", || {
			// a SurfaceGui lies in its face's plane (gui.wgsl GUI_DEPTH_BIAS draws it over the face), but its quad
			// reaches past the face by its margins, so the two are made of other vertices: thousands of studs from
			// the origin their f32 transforms tilt one against the other by a few ulps, and seen at a grazing angle
			// the face won over a third of the canvas (fixtures/world-guis.luau "sampling" P-fine-a75, a 300 x 300
			// canvas 6,000 studs out at 75 degrees, its margins a thousandth of a stud wider); a pixel's own depth
			// slope more keeps it over its face, and moves what crosses it by at most a pixel
			let depth = wgpu::DepthStencilState {
				format: DEPTH_FORMAT,
				depth_write_enabled: false,
				depth_compare: wgpu::CompareFunction::GreaterEqual,
				stencil: Default::default(),
				bias: wgpu::DepthBiasState { constant: 0, slope_scale: 1.0, clamp: 0.0 },
			};
			// Match the GUI's texel reads and mask to the scene target.
			let entry = match SAMPLE_COUNTS[index] {
				4 => "fs_gui_covered",
				2 => "fs_gui_covered_two",
				_ => "fs_gui",
			};
			self.pipeline("gui", entry, SAMPLE_COUNTS[index], HDR_FORMAT, Some(depth))
		})
	}

	#[doc(hidden)]
	pub fn overlay(&self) -> &wgpu::RenderPipeline {
		self.maker.once(&self.overlay, &"gui overlay", || self.pipeline("gui overlay", "fs_gui_overlay", 1, OUTPUT_FORMAT, None))
	}

	#[doc(hidden)]
	pub fn composite(&self) -> &wgpu::RenderPipeline {
		self.maker.once(&self.composite, &"gui composite", || {
			let source = format!("{}\n{}", super::pipelines::shader_source("fullscreen.wgsl", super::pipelines::FULLSCREEN), super::pipelines::shader_source("gui_composite.wgsl", GUI_COMPOSITE));
			let module = self.maker.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("gui composite"), source: wgpu::ShaderSource::Wgsl(source.into()) });
			let layout = self.maker.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
				label: Some("gui composite"),
				bind_group_layouts: &[&self.composite_layout],
				push_constant_ranges: &[],
			});
			self.maker.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some("gui composite"),
				layout: Some(&layout),
				vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_fullscreen"), buffers: &[], compilation_options: Default::default() },
				primitive: wgpu::PrimitiveState::default(),
				depth_stencil: None,
				multisample: wgpu::MultisampleState::default(),
				fragment: Some(wgpu::FragmentState {
					module: &module,
					entry_point: Some("fs_main"),
					targets: &[Some(wgpu::ColorTargetState { format: OUTPUT_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
					compilation_options: Default::default(),
				}),
				multiview: None,
				cache: self.maker.cache.as_ref(),
			})
		})
	}

	#[doc(hidden)]
	pub fn premultiply(&self) -> &(wgpu::BindGroupLayout, wgpu::RenderPipeline, wgpu::Buffer) {
		self.maker.once(&self.premultiply, &"gui premultiply", || {
			let device = &self.maker.device;
			let source = format!("{}\n{}", super::pipelines::shader_source("fullscreen.wgsl", super::pipelines::FULLSCREEN), super::pipelines::shader_source("gui_premultiply.wgsl", GUI_PREMULTIPLY));
			let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("gui premultiply"), source: wgpu::ShaderSource::Wgsl(source.into()) });
			let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
				label: Some("gui premultiply"),
				entries: &[
					wgpu::BindGroupLayoutEntry {
						binding: 0,
						visibility: wgpu::ShaderStages::FRAGMENT,
						ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
						count: None,
					},
					wgpu::BindGroupLayoutEntry {
						binding: 1,
						visibility: wgpu::ShaderStages::FRAGMENT,
						ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: std::num::NonZeroU64::new(16) },
						count: None,
					},
				],
			});
			let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("gui premultiply"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
			let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some("gui premultiply"),
				layout: Some(&pipeline_layout),
				vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_fullscreen"), buffers: &[], compilation_options: Default::default() },
				primitive: wgpu::PrimitiveState::default(),
				depth_stencil: None,
				multisample: wgpu::MultisampleState::default(),
				fragment: Some(wgpu::FragmentState {
					module: &module,
					entry_point: Some("fs_main"),
					targets: &[Some(wgpu::ColorTargetState { format: wgpu::TextureFormat::Rgba8Unorm, blend: None, write_mask: wgpu::ColorWrites::ALL })],
					compilation_options: Default::default(),
				}),
				multiview: None,
				cache: self.maker.cache.as_ref(),
			});
			let zero_origin = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
				label: Some("gui premultiply origin zero"),
				contents: bytemuck::bytes_of(&[0i32; 4]),
				usage: wgpu::BufferUsages::UNIFORM,
			});
			(layout, pipeline, zero_origin)
		})
	}
}

/// The share of a GUI's texture of `width` x `height` texels its canvas and margins cover (u, v), from its top-left
/// corner: the texture is whole device pixels, rounded up.
#[doc(hidden)]
pub fn texture_uv(key: &GuiKey, fit: &Fit, (width, height): (u32, u32)) -> [f32; 2] {
	let [left, top, right, bottom] = fit.margins;
	let [canvas_width, canvas_height] = key.canvas().map(|size| size * fit.scale);
	[((canvas_width + (left + right) as f32) / width as f32).min(1.0), ((canvas_height + (top + bottom) as f32) / height as f32).min(1.0)]
}

/// How far a GUI's ViewportFrames reach past the canvas, GUI pixels (left, top, right, bottom): r-object draws their worlds
/// itself, r-interface's content does not hold them. One wholly past the canvas is not drawn (notes/render.md "Past the canvas").
/// Each where r-interface laid it out (`frames`, when it said: gui_files::Frames), else where it places itself.
#[doc(hidden)]
pub fn viewport_reach(gui: &Gui, key: &GuiKey, frames: Option<&[Option<crate::scene::guis::Laid>]>) -> [f32; 4] {
	let [width, height] = key.canvas();
	let mut reach = [0.0f32; 4];
	for (index, viewport) in gui.viewports.iter().enumerate() {
		let laid = frames.and_then(|frames| frames.get(index).copied().flatten());
		let [left, top, right, bottom] = viewport.placed(key.inner(), laid).fractions(key.canvas());
		if right > 0.0 && bottom > 0.0 && left < 1.0 && top < 1.0 {
			for (side, past) in reach.iter_mut().zip([-left * width, -top * height, (right - 1.0) * width, (bottom - 1.0) * height]) {
				*side = side.max(past);
			}
		}
	}
	reach
}

/// How far the content of world GUIs whose images needed more than their margins reached when last drawn, by path: the next
/// image of such a GUI (a text changing every frame, a billboard seen from elsewhere) is drawn with that room at once
/// rather than drawn twice. Only a guess: each image is cut to what its own content needs.
#[derive(Default)]
pub struct GuiReaches {
	by_path: Mutex<HashMap<String, [f32; 4]>>,
}

impl GuiReaches {
	/// More than this many GUIs overflowing are forgotten together.
	const MOST: usize = 4096;

	#[doc(hidden)]
	pub fn guess(&self, gui: &Gui, key: &GuiKey) -> Fit {
		let reach = if key.clips { None } else { self.by_path.lock().get(&gui.path).copied() };
		reach.map_or_else(|| key.fit(), |reach| key.fit_reaching(reach))
	}

	/// Notes what `gui`'s content reached; a GUI that fits is not kept.
	#[doc(hidden)]
	pub fn note(&self, gui: &Gui, overflows: bool, reach: [f32; 4]) {
		let mut by_path = self.by_path.lock();
		if !overflows {
			by_path.remove(&gui.path);
			return;
		}
		if by_path.len() >= Self::MOST {
			by_path.clear();
		}
		by_path.insert(gui.path.clone(), reach);
	}
}

/// How far a SurfaceGui's image lies behind its face in the order transparent geometry blends in,
/// studs, before its ZOffset.
pub(crate) const SURFACE_GUI_SORT_BACK: f32 = 0.08;

/// How many studs a SurfaceGui of `z_offset` sorts nearer the camera than its face: ZOffset moves it
/// that many studs towards the camera, as a ParticleEmitter's does, less [`SURFACE_GUI_SORT_BACK`].
/// In a Roblox client (gui-zoffset-order) a particle square or a Beam in front of a half-clear
/// SurfaceGui draws over it once it is nearer than the face by more than ZOffset - 0.08 studs (under
/// it at 0.09 short, over at 0.07 short, alike 20, 40 and 80 studs out and for ZOffset 0, 1, 1.5, 3
/// and 6; behind the face for -2), the face and not the part's centre counting on a 4-stud slab. A
/// see-through part sorts [`super::PART_SORT_BACK`] further than its centre, so it needs ZOffset + 0.02.
pub(crate) fn surface_sort_offset(z_offset: f32) -> f32 {
	z_offset - SURFACE_GUI_SORT_BACK
}

/// GUI textures that could not be drawn recently (not tried again for a while).
#[derive(Default)]
pub struct GuiFailures {
	#[doc(hidden)]
	pub keys: Mutex<HashMap<GuiKey, (Instant, String)>>,
}

/// A GUI as a view draws it.
#[derive(Clone)]
#[doc(hidden)]
pub struct GuiDraw {
	/// The GUI's index in `Scene::guis`.
	#[doc(hidden)]
	pub gui: usize,
	#[doc(hidden)]
	pub key: GuiKey,
	/// Live local-file snapshots taken when `key` was built, verified before keeping r-interface's output.
	#[doc(hidden)]
	pub local_snaps: Arc<[(PathBuf, Option<r_object_assets::FileSnapshot>)]>,
	/// Top-left, top-right, bottom-left, bottom-right.
	#[doc(hidden)]
	pub corners: [Vec3; 4],
	#[doc(hidden)]
	pub normal: Vec3,
	#[doc(hidden)]
	pub params: [f32; 4],
	/// The point it sorts by among transparent geometry, and how many studs its place in that order
	/// moves towards the camera from there (a SurfaceGui's [`surface_sort_offset`]). In the overlay
	/// pass, only the ZOffset itself breaks ties between panels at the same depth.
	pub center: Vec3,
	pub sort_offset: f32,
	/// AlwaysOnTop: in the layer over the finished image.
	pub overlay: bool,
	/// A ScreenGui's DisplayOrder: in that layer over the world's GUIs, by DisplayOrder.
	pub screen: Option<i32>,
	/// Its framed ViewportFrames as this view draws them, in the order the GUI draws them.
	#[doc(hidden)]
	pub framed: Vec<FramedDraw>,
	/// A name tag's content this view draws (scene::guis::NameTag::content: its text size, what of it);
	/// `None`: the GUI's own.
	#[doc(hidden)]
	pub tag: Option<(usize, crate::scene::guis::TagPart)>,
	/// A fading name's opacity and what r-interface draws of it then (scene::guis::NameTag::fading)
	#[doc(hidden)]
	pub fading: Option<(f32, Arc<Vec<u8>>)>,
	/// The number each of the GUI's viewports has in its image (scene::guis::VIEWPORT_ATTRIBUTE), by the viewport's index;
	/// `None`: its index, the image drawn for this reading of the GUI. An older picture kept in view numbers the frames of
	/// the GUI it was drawn for ([`Moment::put_on`]), a frame it does not know none.
	#[doc(hidden)]
	pub numbers: Option<Vec<Option<usize>>>,
}

/// A framed ViewportFrame of a GUI draw (scene::guis::Framed): its world drawn by its own camera at
/// about the size the view shows the frame, laid inside the frame's rect under what the GUI draws over
/// it (`over`'s image; none when nothing does). Its rect is known once the GUI's image is ([`FramedDraw::place`]).
#[derive(Clone)]
#[doc(hidden)]
pub struct FramedDraw {
	/// Its index in the GUI's viewports.
	#[doc(hidden)]
	pub viewport: usize,
	/// How large the view shows it, wherever it is.
	#[doc(hidden)]
	pub shown: Shown,
	#[doc(hidden)]
	pub over: Option<GuiKey>,
	#[doc(hidden)]
	pub over_snaps: Arc<[(PathBuf, Option<r_object_assets::FileSnapshot>)]>,
}

/// How large a view shows a framed ViewportFrame of its GUI: its picture's height in pixels for the frame's rect.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub enum Shown {
	/// A SurfaceGui's: as tall as the view shows the frame's sides (projected); else (a corner behind the camera) as tall as
	/// the GUI's image draws it.
	Surface(SurfaceSeen),
	/// This many pixels a GUI pixel of the frame's height: a BillboardGui's on the screen, a ScreenGui's at its GUI scale.
	Pixels(f32),
}

/// A SurfaceGui's canvas as a view's camera sees it: the canvas's top-left corner and its two sides in the world (a point of
/// the canvas lies at `corner + across · u + down · v` for its fractions u and v), the camera's eye, axes and near plane, its
/// focal length in the pixels the GUI is drawn in, and the scale of the GUI's image.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct SurfaceSeen {
	corner: Vec3,
	across: Vec3,
	down: Vec3,
	eye: Vec3,
	right: Vec3,
	up: Vec3,
	back: Vec3,
	near: f32,
	focal: f32,
	scale: f32,
}

impl Shown {
	/// The picture's height for a frame at `rect` (canvas fractions: left, top, right, bottom) and `pixels` (x, y, width, height
	/// in GUI pixels).
	fn height(&self, rect: [f32; 4], pixels: [f32; 4]) -> f32 {
		match self {
			Shown::Surface(seen) => {
				let project = |(u, v): (f32, f32)| {
					let relative = seen.corner + seen.across * u + seen.down * v - seen.eye;
					let depth = -relative.dot(seen.back);
					(depth > seen.near).then(|| glam::Vec2::new(relative.dot(seen.right) / depth, relative.dot(seen.up) / depth) * seen.focal)
				};
				match [(rect[0], rect[1]), (rect[2], rect[1]), (rect[0], rect[3]), (rect[2], rect[3])].map(project) {
					[Some(a), Some(b), Some(c), Some(d)] => a.distance(c).max(b.distance(d)),
					_ => pixels[3] * seen.scale,
				}
			}
			Shown::Pixels(per) => pixels[3] * per,
		}
	}
}

/// Where a framed ViewportFrame's world is drawn over its GUI's image ([`FramedDraw::place`]).
#[doc(hidden)]
pub struct FramedPlace {
	/// Its rect in canvas fractions (left, top, right, bottom).
	#[doc(hidden)]
	pub rect: [f32; 4],
	/// Its picture's size in pixels, at the frame's own proportions.
	#[doc(hidden)]
	pub size: (u32, u32),
	/// Its UIGradient's t over it (scene::guis::Gradient::plane).
	#[doc(hidden)]
	pub plane: [f32; 3],
	/// Its corners' radius in canvas fractions (scene::guis::Viewport::corner).
	#[doc(hidden)]
	pub corner: [f32; 2],
	/// The picture's coordinates at its rect's corners.
	#[doc(hidden)]
	pub uv: [f32; 4],
}

impl FramedDraw {
	/// Where its world is drawn over the GUI's image `texture` (`draw`'s own): in the rect r-interface drew the frame's
	/// background in, which that image carries ([`GuiTexture::frames`]), so the world lies on its backdrop; without one, where
	/// the frame places itself (scene::guis::Viewport::placed). None when the frame has no size there.
	#[doc(hidden)]
	pub fn place(&self, draw: &GuiDraw, viewport: &crate::scene::guis::Viewport, texture: Option<&GuiTexture>) -> Option<FramedPlace> {
		let canvas = draw.key.canvas();
		let placed = viewport.placed(draw.key.inner(), draw.number(self.viewport).and_then(|number| laid(texture, number)));
		let rect = placed.fractions(canvas);
		let [_, _, width, tall] = placed.rect;
		if !(width > 0.0 && tall > 0.0) {
			return None;
		}
		// at the frame's own proportions (its camera's aspect), as tall as it shows: a smaller picture
		// stretched across a wider frame would show its world squeezed
		let shown = self.shown.height(rect, placed.rect);
		let fit = (MAX_TEXTURE / shown.max(shown * width / tall)).min(1.0);
		let rows = (shown * fit).round().clamp(FRAMED_MIN, MAX_TEXTURE);
		let columns = (rows * width / tall).round().clamp(FRAMED_MIN, MAX_TEXTURE);
		let plane = viewport.gradient().map_or([0.0; 3], |gradient| gradient.plane([width, tall]));
		Some(FramedPlace { rect, size: (columns as u32, rows as u32), plane, corner: viewport.corner(placed, canvas), uv: [0.0, 0.0, 1.0, 1.0] })
	}

	/// Where its image, `size` pixels large, is drawn over the GUI's image `texture`: as [`FramedDraw::place`], in what of the
	/// object's rect the image fills (scene::guis::Pictured::place).
	#[doc(hidden)]
	pub fn place_image(&self, draw: &GuiDraw, viewport: &crate::scene::guis::Viewport, image: &crate::scene::guis::Pictured, texture: &GuiTexture, size: [f32; 2]) -> Option<FramedPlace> {
		let canvas = draw.key.canvas();
		let placed = viewport.placed(draw.key.inner(), draw.number(self.viewport).and_then(|number| laid(Some(texture), number)));
		// (a client puts an unturned object's edges on the pixels of the scale it lays the GUI out at)
		let grid = (viewport.rotation == 0.0).then(|| draw.key.glyph_scale().unwrap_or(texture.fit.scale));
		let crate::scene::guis::ImagePlace { rect: drawn, uv } = image.place(placed.rect, placed.scale, size, grid)?;
		let [x, y, width, height] = placed.rect;
		// the gradient runs over the object, whatever of it the image fills
		let plane = viewport.gradient().map_or([0.0; 3], |gradient| {
			let [a, b, c] = gradient.plane([width, height]);
			[a * drawn[2] / width, b * drawn[3] / height, c + a * (drawn[0] - x) / width + b * (drawn[1] - y) / height]
		});
		let rect = crate::scene::guis::Laid { rect: drawn, scale: placed.scale }.fractions(canvas);
		Some(FramedPlace { rect, size: (size[0] as u32, size[1] as u32), plane, corner: viewport.corner(placed, canvas), uv })
	}

	/// Where a shape (scene::guis::Shaped) is drawn over the GUI's image `texture`, as [`FramedDraw::place_image`], with its edges'
	/// measures in GUI pixels: [`ShapeEdges`].
	#[doc(hidden)]
	pub fn place_shape(&self, draw: &GuiDraw, viewport: &crate::scene::guis::Viewport, shape: &crate::scene::guis::Shaped, texture: &GuiTexture) -> Option<(FramedPlace, ShapeEdges)> {
		let canvas = draw.key.canvas();
		let placed = viewport.placed(draw.key.inner(), draw.number(self.viewport).and_then(|number| laid(Some(texture), number)));
		let grid = draw.key.glyph_scale().unwrap_or(texture.fit.scale);
		let [x, y, width, height] = placed.rect;
		let [left, top, right, bottom] = [x, y, x + width, y + height].map(|edge| if viewport.rotation == 0.0 { (edge * grid + 0.5).floor() / grid } else { edge });
		let drawn = [left, top, right - left, bottom - top];
		if !(drawn[2] > 0.0 && drawn[3] > 0.0) {
			return None;
		}
		let thickness = shape.stroke.map_or(0.0, |stroke| stroke.thickness * placed.scale);
		let rect = crate::scene::guis::Laid { rect: drawn, scale: placed.scale }.fractions(canvas);
		// (over the object as it is laid out, not as its edges lie on the pixels)
		let plane = viewport.gradient().map_or([0.0; 3], |gradient| {
			let [a, b, c] = gradient.plane([width, height]);
			[a * drawn[2] / width, b * drawn[3] / height, c + a * (drawn[0] - x) / width + b * (drawn[1] - y) / height]
		});
		let place = FramedPlace { rect, size: (0, 0), plane, corner: viewport.corner(placed, canvas), uv: [0.0, 0.0, 1.0, 1.0] };
		Some((place, ShapeEdges::of(thickness, grid)))
	}
}

/// The measures of a shape's edges (GUI pixels), as r-interface's edges.rs and coverage.rs have them, measured on a Roblox
/// client's ScreenGuis: the shader draws them with the scene's samples (gui.wgsl `gui_shape`).
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct ShapeEdges {
	/// One device pixel: how far past its sides a turned background fades out.
	#[doc(hidden)]
	pub rim: f32,
	/// How far past the background its stroke reaches.
	#[doc(hidden)]
	pub reach: f32,
	/// The radius of the stroke's outer corners: its reach and half a device pixel.
	#[doc(hidden)]
	pub round: f32,
	/// How far past that reach the box the stroke is drawn in goes (coverage.rs `stroke_margin`).
	#[doc(hidden)]
	pub margin: f32,
}

impl ShapeEdges {
	/// Those of a shape with a stroke of `thickness` GUI pixels (0: none), its GUI laid out at `grid` device pixels a GUI pixel.
	fn of(thickness: f32, grid: f32) -> Self {
		let rim = 1.0 / grid;
		let margin = if thickness * grid < 2.625 { 0.0 } else { 0.1515 * rim };
		Self { rim, reach: thickness, round: thickness + 0.5 * rim, margin }
	}

	/// How far past the background anything of the shape is drawn.
	#[doc(hidden)]
	pub fn past(&self) -> f32 {
		if self.reach > 0.0 { self.reach + self.margin } else { self.rim }
	}
}

/// Whether a GUI's own image, drawn with `fit`, is letters that are drawn one by one (gui_letters): a SurfaceGui's text at the scale
/// its glyphs are drawn at, where nothing else reads that image (a world shown through it, or the letters' TextStroke).
#[doc(hidden)]
pub fn letters_apart(gui: &Gui, key: &GuiKey, fit: &Fit) -> bool {
	matches!(gui.kind, GuiKind::Surface(_)) && gui.text == Some(TextPanel::Clear) && gui.text_stroke.is_none() && key.glyph_scale() == Some(fit.scale) && !gui.viewports.iter().any(crate::scene::guis::Viewport::has_world)
}

/// A quad for each of a GUI's `letters`, their bitmaps and the clear texel round them, or a rect of one colour, cut where the GUI
/// clips.
#[doc(hidden)]
pub fn letter_quads(draw: &GuiDraw, texture: &GuiTexture, letters: &super::gui_letters::Letters, params: [f32; 4], vertices: &mut Vec<GuiVertex>) -> std::ops::Range<u32> {
	let start = vertices.len() as u32;
	let ([left, top, right, bottom], [u, v]) = (texture.fit.extent(draw.key.canvas()), texture.uv);
	// (canvas fractions per texel of the GUI's image)
	let step = [(right - left) / (u * letters.image[0] as f32), (bottom - top) / (v * letters.image[1] as f32)];
	let sheet = [texture.texture.width as f32, texture.texture.height as f32];
	for letter in &letters.letters {
		// (a solid one ends where its rect does, and reads its one texel)
		let pad = if letter.solid { 0.0 } else { super::gui_letters::PAD as f32 };
		let edge = |far: bool, axis: usize| {
			let (origin, along) = ([left, top][axis], if far { letter.size[axis] as f32 + pad } else { -pad });
			let place = origin + (letter.at[axis] as f32 + along) * step[axis];
			let cut = if draw.key.clips { place.clamp(0.0, 1.0) } else { place };
			let texel = if letter.solid { 0.5 } else { along + (cut - place) / step[axis] };
			(cut, (letter.from[axis] as f32 + texel) / sheet[axis])
		};
		let ((x0, u0), (y0, v0), (x1, u1), (y1, v1)) = (edge(false, 0), edge(false, 1), edge(true, 0), edge(true, 1));
		if x0 >= x1 || y0 >= y1 {
			continue;
		}
		let corners = draw.corners_in([x0, y0, x1, y1]);
		let uvs = [[u0, v0], [u1, v0], [u0, v1], [u1, v1]];
		let vertex = |index: usize| GuiVertex { position: corners[index].into(), uv: uvs[index], normal: draw.normal.into(), params: [params[0], params[1], params[2], 2.0] };
		vertices.extend_from_slice(&[vertex(0), vertex(2), vertex(1), vertex(1), vertex(2), vertex(3)]);
	}
	start..vertices.len() as u32
}

/// Where canvas fractions lie in the uv of a GUI's quad: it spans its texture's extent, margins included, over 0..u and 0..v.
#[doc(hidden)]
pub struct QuadPlace {
	#[doc(hidden)]
	pub extent: [f32; 4],
	#[doc(hidden)]
	pub uv: [f32; 2],
}

impl QuadPlace {
	#[doc(hidden)]
	pub fn of(draw: &GuiDraw, texture: &GuiTexture) -> Self {
		Self { extent: texture.fit.extent(draw.key.canvas()), uv: texture.uv }
	}

	#[doc(hidden)]
	pub fn rect(&self, [x0, y0, x1, y1]: [f32; 4]) -> [f32; 4] {
		let ([left, top, right, bottom], [u, v]) = (self.extent, self.uv);
		let to_u = |fraction: f32| (fraction - left) / (right - left).max(1e-6) * u;
		let to_v = |fraction: f32| (fraction - top) / (bottom - top).max(1e-6) * v;
		[to_u(x0), to_v(y0), to_u(x1), to_v(y1)]
	}

	#[doc(hidden)]
	pub fn corner(&self, [across, down]: [f32; 2]) -> [f32; 4] {
		let ([left, top, right, bottom], [u, v]) = (self.extent, self.uv);
		[across / (right - left).max(1e-6) * u, down / (bottom - top).max(1e-6) * v, 0.0, 0.0]
	}

	#[doc(hidden)]
	pub fn pixels_across_over_down(&self, canvas: [f32; 2]) -> f32 {
		let ([left, top, right, bottom], [u, v]) = (self.extent, self.uv);
		((right - left) * canvas[0] / u.max(1e-6)) / ((bottom - top) * canvas[1] / v.max(1e-6)).max(1e-6)
	}
}

/// The box of `rect` (canvas fractions) grown by `past` GUI pixels and turned by `rotation` degrees about its centre, on a canvas of
/// `canvas` GUI pixels.
#[doc(hidden)]
pub fn turned_box([left, top, right, bottom]: [f32; 4], rotation: f32, past: f32, canvas: [f32; 2]) -> [f32; 4] {
	let (sin, cos) = rotation.to_radians().sin_cos();
	let half = [(right - left) * canvas[0] * 0.5 + past, (bottom - top) * canvas[1] * 0.5 + past];
	let across = (half[0] * cos.abs() + half[1] * sin.abs()) / canvas[0];
	let down = (half[0] * sin.abs() + half[1] * cos.abs()) / canvas[1];
	let (x, y) = ((left + right) * 0.5, (top + bottom) * 0.5);
	[x - across, y - down, x + across, y + down]
}

#[doc(hidden)]
pub fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
	[a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

impl GuiDraw {
	/// The number the GUI's viewport of `index` has in this draw's image ([`GuiDraw::numbers`]).
	#[doc(hidden)]
	pub fn number(&self, index: usize) -> Option<usize> {
		match &self.numbers {
			None => Some(index),
			Some(numbers) => numbers.get(index).copied().flatten(),
		}
	}

	/// The corners of the quad an image drawn with `fit` covers: as planned for the key's own, else further out in its plane.
	#[doc(hidden)]
	pub fn corners_for(&self, fit: &Fit) -> [Vec3; 4] {
		if *fit == self.key.fit() {
			return self.corners;
		}
		self.corners_in(fit.extent(self.key.canvas()))
	}

	#[doc(hidden)]
	pub fn corners_in(&self, extent: [f32; 4]) -> [Vec3; 4] {
		let [left, top, right, bottom] = self.key.extent();
		let [a, b, c, _] = self.corners;
		let (across, down) = ((b - a) / (right - left), (c - a) / (bottom - top));
		let at = |x: f32, y: f32| a + across * (x - left) + down * (y - top);
		let [left, top, right, bottom] = extent;
		[at(left, top), at(right, top), at(left, bottom), at(right, bottom)]
	}

	/// The GUI images it draws with: the GUI's own, and what draws over each framed ViewportFrame.
	#[doc(hidden)]
	pub fn keys(&self) -> impl Iterator<Item = GuiKey> + '_ {
		std::iter::once(self.key).chain(self.framed.iter().filter_map(|framed| framed.over))
	}

	/// Collects distinct local files referenced by this GUI draw that had to be hashed in full
	/// because their volume provided no trusted OS change token.
	#[doc(hidden)]
	pub fn untrusted_paths(&self, out: &mut std::collections::HashSet<PathBuf>) {
		for (path, snap) in self.local_snaps.iter() {
			if snap.is_some_and(|snap| snap.is_untrusted_hash()) {
				out.insert(path.clone());
			}
		}
		for framed in &self.framed {
			for (path, snap) in framed.over_snaps.iter() {
				if snap.is_some_and(|snap| snap.is_untrusted_hash()) {
					out.insert(path.clone());
				}
			}
		}
	}
}

/// A framed ViewportFrame's picture is drawn no smaller than this (pixels), and its longer side no
/// longer than a GUI image's, at the frame's proportions.
const FRAMED_MIN: f32 = 8.0;

/// A GUI's framed ViewportFrames as a draw of it shows them: its image keyed as `key`, the view showing them so large
/// (`shown`). Where each one is drawn is known with the image ([`FramedDraw::place`]).
fn plan_framed(gui: &Gui, key: &GuiKey, shown: Shown) -> Vec<FramedDraw> {
	gui.viewports
		.iter()
		.enumerate()
		.filter_map(|(index, viewport)| {
			if viewport.kind == ViewportKind::Window {
				return None;
			}
			let (over, over_snaps) = match viewport.over() {
				Some((_, base_hash)) => {
					let (stamped, snaps) = crate::scene::guis::stamp_gui_hash(*base_hash, viewport.over_local_files());
					(Some(GuiKey { content: stamped, ..*key }), Arc::from(snaps))
				}
				None => (None, Arc::from([])),
			};
			Some(FramedDraw { viewport: index, shown, over, over_snaps })
		})
		.collect()
}

/// A GUI's content as r-interface draws it for `key`: laid out in the key's inner rect when it has one
/// ([`GuiKey::laid_out_in`], render::r_interface::inset_content), else as it is.
#[doc(hidden)]
pub fn laid_out(key: &GuiKey, content: &Arc<Vec<u8>>) -> Arc<Vec<u8>> {
	match key.inset() {
		Some(layout) => r_interface::inset_content(content, layout, key.canvas()).map(Arc::new).unwrap_or_else(|_| content.clone()),
		None => content.clone(),
	}
}

/// Whether `scene` has GUIs to draw (R_OBJECT_NO_GUIS: the image without them, for before / after
/// comparisons; `R_OBJECT_NO_GUIS=screen`: without the ScreenGuis and Roblox's own GUI alone, the world's as a program that
/// draws the screen's itself over the world has them, r-interface's `play`).
#[doc(hidden)]
pub fn drawn(scene: &Scene) -> bool {
	let leaving = LeftOut::now();
	scene.guis.iter().any(|gui| !leaving.leaves(gui))
}

/// What R_OBJECT_NO_GUIS leaves out ([`drawn`]), read once for a scene's GUIs.
#[derive(Clone, Copy, PartialEq)]
enum LeftOut {
	None,
	Screen,
	All,
}

impl LeftOut {
	fn now() -> Self {
		match std::env::var_os("R_OBJECT_NO_GUIS") {
			None => LeftOut::None,
			Some(value) if value == "screen" => LeftOut::Screen,
			Some(_) => LeftOut::All,
		}
	}

	fn leaves(self, gui: &crate::scene::guis::Gui) -> bool {
		match self {
			LeftOut::None => false,
			LeftOut::Screen => matches!(gui.kind, GuiKind::Screen(_) | GuiKind::Chrome(_)),
			LeftOut::All => true,
		}
	}
}

/// Where the scene's GUIs draw in a view and which textures they need, alongside any scene GUIs
/// skipped for this view and why.
#[doc(hidden)]
pub fn plan_with_skips(scene: &Scene, camera: &Camera, request: &ViewRequest) -> (Vec<GuiDraw>, Vec<crate::scene::guis::SkippedGui>) {
	let mut skipped = Vec::new();
	if scene.guis.is_empty() {
		return (Vec::new(), skipped);
	}
	let leaving = LeftOut::now();
	if leaving != LeftOut::None {
		for gui in scene.guis.iter().filter(|gui| leaving.leaves(gui)) {
			skipped.push(crate::scene::guis::SkippedGui { path: gui.path.clone(), reason: "R_OBJECT_NO_GUIS set".into() });
		}
		if leaving == LeftOut::All {
			return (Vec::new(), skipped);
		}
	}
	let supersample = request.supersample.clamp(1, 4);
	let (width, height) = (request.width.max(1), request.height.max(1));
	let right = Vec3::from(camera.world.x_axis).normalize_or(Vec3::X);
	let up = Vec3::from(camera.world.y_axis).normalize_or(Vec3::Y);
	let back = Vec3::from(camera.world.z_axis).normalize_or(Vec3::Z);
	// MaxDistance is measured from the camera's position, even when the projection uses a distant eye.
	let stand = camera.stand();
	let tan = (camera.fov.to_radians() * 0.5).tan().max(1e-9);
	// the view's device scale, GUI pixels to its own (unsupersampled) pixels
	let view_gui_scale = request.gui_scale.filter(|scale| *scale > 0.0).unwrap_or(height as f32 / REFERENCE_HEIGHT);
	// where the top bar's band starts: after Roblox's buttons as the recording's client had them (chat off, a gamepad),
	// else a client's default
	let band = scene.guis.iter().find_map(|gui| match &gui.kind {
		GuiKind::Chrome(chrome) => Some(chrome.band_start()),
		_ => None,
	});
	let mut draws = Vec::new();
	for (index, gui) in scene.guis.iter().enumerate() {
		if leaving.leaves(gui) {
			continue;
		}
		match &gui.kind {
			GuiKind::Surface(surface) => {
				let normal = surface.normal();
				let center = surface.point(0.5, 0.5);
				// one-sided: nothing shows from behind its face
				if (camera.eye - center).dot(normal) <= 0.0 {
					skipped.push(crate::scene::guis::SkippedGui { path: gui.path.clone(), reason: "facing away from camera".into() });
					continue;
				}
				if gui.max_distance > 0.0 && stand.distance(center) > gui.max_distance {
					skipped.push(crate::scene::guis::SkippedGui { path: gui.path.clone(), reason: "beyond MaxDistance".into() });
					continue;
				}
				let (content_hash, local_snaps) = crate::scene::guis::stamp_gui_hash(gui.base_content_hash, &gui.local_files);
				let (across, upward) = (right, up);
				let focal = (height * if gui.always_on_top { 1 } else { supersample }) as f32 * 0.5 / tan;
				let project = |point: Vec3| {
					let relative = point - camera.eye;
					let depth = -relative.dot(back);
					(depth > camera.near).then(|| glam::Vec2::new(relative.dot(across) / depth, relative.dot(upward) / depth) * focal)
				};
				let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(u, v)| project(surface.point(u, v)));
				// Frustum-cull SurfaceGuis whose 4 corners all lie behind the near plane, or (when
				// clipped to the face) all lie strictly outside one viewport edge: skips off-screen
				// ViewportFrame portal renders and GUI texture lookups entirely.
				let half_w = (width * if gui.always_on_top { 1 } else { supersample }) as f32 * 0.5;
				let half_h = (height * if gui.always_on_top { 1 } else { supersample }) as f32 * 0.5;
				let clipped_to_face = gui.clips || (gui.solid == Some([0, 0, 0, 0]) && gui.viewports.iter().all(|v| v.kind == ViewportKind::Window));
				let off_screen = match corners {
					[None, None, None, None] => true,
					[Some(a), Some(b), Some(c), Some(d)] if clipped_to_face => {
						let pts = [a, b, c, d];
						pts.iter().all(|p| p.x < -half_w)
							|| pts.iter().all(|p| p.x > half_w)
							|| pts.iter().all(|p| p.y < -half_h)
							|| pts.iter().all(|p| p.y > half_h)
					}
					_ => false,
				};
				if off_screen {
					skipped.push(crate::scene::guis::SkippedGui { path: gui.path.clone(), reason: "outside view frustum".into() });
					continue;
				}
				let glyph_scale = surface_glyph_scale(view_gui_scale);
				// (letters alone, or on a panel that fills the canvas, need no finer image: the view filters their texels
				// as it magnifies them)
				let scale = if gui.text.is_some() { glyph_scale } else { surface_scale(surface.canvas, corners, glyph_scale) };
				let key = GuiKey::surface(content_hash, surface.canvas, scale, glyph_scale, gui.clips);
				let [left, top, right, bottom] = key.extent();
				// a framed ViewportFrame's picture as tall as the view shows the frame (its sides projected),
				// else as tall as the GUI's image draws it
				let origin = surface.point(0.0, 0.0);
				let seen = SurfaceSeen { corner: origin, across: surface.point(1.0, 0.0) - origin, down: surface.point(0.0, 1.0) - origin, eye: camera.eye, right: across, up: upward, back, near: camera.near, focal, scale: key.scale() };
				let framed = plan_framed(gui, &key, Shown::Surface(seen));
				draws.push(GuiDraw {
					gui: index,
					key,
					local_snaps: Arc::from(local_snaps),
					corners: [surface.point(left, top), surface.point(right, top), surface.point(left, bottom), surface.point(right, bottom)],
					normal,
					params: [gui.light_influence, gui.brightness, 0.0, 0.0],
					center,
					sort_offset: if gui.always_on_top { surface.z_offset } else { surface_sort_offset(surface.z_offset) },
					overlay: gui.always_on_top,
					screen: None,
					framed,
					tag: None,
					fading: None,
					numbers: None,
				});
			}
			GuiKind::Billboard(billboard) => {
				// the pixels it is drawn in: the render target, or the image for AlwaysOnTop
				let overlay = gui.always_on_top;
				let grid = if overlay { 1 } else { supersample };
				let (grid_width, grid_height) = ((width * grid) as f32, (height * grid) as f32);
				// pixels per stud at one stud of depth, on the grid it is sized and placed on ([`whole_gui_rows`])
				let focal = grid_height * 0.5 / tan * whole_gui_rows(height, request.gui_scale);
				// (in the key's 1/1024 steps, so the canvas at this scale is the whole pixels drawn)
				let gui_scale = (request.gui_scale.filter(|scale| *scale > 0.0).unwrap_or(height as f32 / REFERENCE_HEIGHT) * grid as f32 * 1024.0).floor().max(1.0) / 1024.0;
				// StudsOffset and ExtentsOffset in the camera's axes, z towards it (gui-billboard-basics:
				// studsoffset, extents; probes: StudsOffset z 5 sizes it as 5 studs nearer), ExtentsOffset in
				// the adornee's reach along each (BillboardGui::offset)
				let offset = billboard.offset(right, up, back);
				let position = billboard.anchor + billboard.world_offset + right * offset.x + up * offset.y + back * offset.z;
				let relative = position - camera.eye;
				// sized by its view depth, not its distance (probes: 10 studs to the side reads as head-on)
				let depth = -relative.dot(back);
				if depth <= camera.near {
					skipped.push(crate::scene::guis::SkippedGui { path: gui.path.clone(), reason: "behind near plane".into() });
					continue;
				}
				if gui.max_distance > 0.0 && stand.distance(position) > gui.max_distance {
					skipped.push(crate::scene::guis::SkippedGui { path: gui.path.clone(), reason: "beyond MaxDistance".into() });
					continue;
				}
				// whole device pixels: AbsoluteSize is round(1.5 · (studs · pixels per stud + offset)) / 1.5
				// (probes at depths 10-80 and fields of view 40 and 70)
				// (DistanceLowerLimit, DistanceUpperLimit and DistanceStep change nothing drawn: Studio's Edit view and a play
				// test's client draw 2-stud billboards at one depth alike with and without them, 3d-draw/world-billboard-distance)
				let [x_scale, x_offset, y_scale, y_offset] = billboard.size;
				// An orthographic view spans its specified stud size at the camera's stand. Use that
				// scale at every distance, keeping the quad at the projected adornee's depth.
				let size_depth = if camera.pull > 0.0 { camera.pull } else { depth };
				let pixel_width = (x_scale * focal / size_depth + x_offset * gui_scale).round();
				let pixel_height = (y_scale * focal / size_depth + y_offset * gui_scale).round();
				if pixel_width < 1.0 || pixel_height < 1.0 {
					skipped.push(crate::scene::guis::SkippedGui { path: gui.path.clone(), reason: "zero pixel size".into() });
					continue;
				}
				// centred on the projected anchor, SizeOffset moving it right and up by fractions of its
				// size, the corner on a whole pixel (gui-billboard-basics: sizeoffset, studs-12)
				let x = relative.dot(right) / depth * focal + grid_width * 0.5 + billboard.size_offset[0] * pixel_width;
				let y = -relative.dot(up) / depth * focal + grid_height * 0.5 - billboard.size_offset[1] * pixel_height;
				let (content_hash, local_snaps) = crate::scene::guis::stamp_gui_hash(gui.base_content_hash, &gui.local_files);
				let key = if gui.scale_invariant {
					// Pure scale-only clipping BillboardGui (no pixel offsets/text/borders): bucket
					// the texture's longer side up to a power-of-2 size (preserving exact aspect ratio)
					// so moving cameras reuse one GPU texture instead of re-rasterising and uploading
					// a fresh texture on every 1-pixel change. Exact on-screen quad corners stay unchanged.
					let longest = pixel_width.max(pixel_height).min(MAX_TEXTURE);
					let bucket = (longest.ceil() as u32).max(64).next_power_of_two().min(MAX_TEXTURE as u32) as f32;
					let max_scale = x_scale.max(y_scale).max(1e-6);
					let tex_w = (bucket * (x_scale / max_scale)).round().max(1.0);
					let tex_h = (bucket * (y_scale / max_scale)).round().max(1.0);
					GuiKey::new(content_hash, [tex_w, tex_h], 1.0, true)
				} else {
					GuiKey::new(content_hash, [pixel_width / gui_scale, pixel_height / gui_scale], gui_scale, gui.clips)
				};
				// the texture's margins in these pixels (wider than its texels when a big billboard's
				// texture is drawn at a smaller scale)
				let [margin_x, margin_y] = key.margin().map(|margin| margin as f32 * gui_scale / key.scale());
				// a half pixel rounds right and up (gui-billboard-basics: 566.5 -> 567 across, 532.5 -> 532
				// down the image, for stud, pixel and mixed sizes)
				let left = (x - pixel_width * 0.5 + 0.5).floor() - margin_x;
				let top = (y - pixel_height * 0.5 - 0.5).ceil() - margin_y;
				let (right_edge, bottom_edge) = (left + pixel_width + 2.0 * margin_x, top + pixel_height + 2.0 * margin_y);
				let corner = |px: f32, py: f32| camera.eye - back * depth + right * ((px - grid_width * 0.5) * depth / focal) + up * ((grid_height * 0.5 - py) * depth / focal);
				// a framed ViewportFrame's picture as tall as the frame is on the screen
				let framed = plan_framed(gui, &key, Shown::Pixels(pixel_height / key.canvas()[1].max(1e-6)));
				draws.push(GuiDraw {
					gui: index,
					key,
					local_snaps: Arc::from(local_snaps),
					corners: [corner(left, top), corner(right_edge, top), corner(left, bottom_edge), corner(right_edge, bottom_edge)],
					// lit facing the camera (gui-light: bb-front, bb-behind)
					normal: back,
					params: [gui.light_influence, gui.brightness, 0.0, 0.0],
					center: position,
					sort_offset: 0.0,
					overlay,
					screen: None,
					framed,
					tag: None,
					fading: None,
					numbers: None,
				});
			}
			GuiKind::Screen(screen) => {
				// the view in GUI pixels (whole 1/1024 steps of the scale); drawn 1:1 into the image's pixels over
				// everything (screen-gui-post: no post effect touches it)
				let gui_scale = (request.gui_scale.filter(|scale| *scale > 0.0).unwrap_or(height as f32 / REFERENCE_HEIGHT) * 1024.0).floor().max(1.0) / 1024.0;
				let view = [width as f32 / gui_scale, height as f32 / gui_scale];
				// laid out in its canvas: the whole view, below the top bar, or in the top bar's band right of
				// Roblox's buttons (in Studio's edit viewport, which has no top bar, the whole view); drawn over
				// the whole view, as a client clips none of them to their canvas (0.748, fixtures/screen-guis.luau
				// "topbar-overflow", "inset-overflow": frames left of, below and past a TopbarSafeInsets canvas and
				// above a CoreUISafeInsets one draw)
				let bar = crate::scene::guis::top_bar_inset(scene.play).min(view[1]);
				let layout = match screen.area {
					ScreenArea::BelowTopBar if scene.play => [0.0, bar, view[0], view[1] - bar],
					ScreenArea::TopBar if scene.play => {
						let left = band.unwrap_or_else(|| crate::scene::guis::top_bar_buttons_end(scene.play)).min(view[0]);
						[left, 0.0, view[0] - left, bar]
					}
					_ => [0.0, 0.0, view[0], view[1]],
				};
				if layout[2] * gui_scale < 1.0 || layout[3] * gui_scale < 1.0 {
					skipped.push(crate::scene::guis::SkippedGui { path: gui.path.clone(), reason: "zero pixel size".into() });
					continue;
				}
				let (content_hash, local_snaps) = crate::scene::guis::stamp_gui_hash(gui.base_content_hash, &gui.local_files);
				let key = GuiKey::within(content_hash, view, gui_scale, true, MAX_SCREEN_TEXTURE).laid_out_in(layout);
				// the canvas as the texture holds it (a canvas past MAX_SCREEN_TEXTURE is drawn smaller and magnified)
				let [canvas_width, canvas_height] = key.canvas().map(|size| size * gui_scale);
				let focal = height as f32 * 0.5 / tan;
				// (any depth past the near plane: the layer has no depth test; ten studs keep the corners'
				// pixels exact for cameras thousands of studs out)
				let depth = (camera.near * 4.0).max(10.0);
				let corner = |px: f32, py: f32| camera.eye - back * depth + right * ((px - width as f32 * 0.5) * depth / focal) + up * ((height as f32 * 0.5 - py) * depth / focal);
				// a framed ViewportFrame's picture at the frame's size in GUI pixels, stretched over it: Studio
				// draws a ScreenGui's ViewportFrame at its logical size whatever the device scale (r-interface's viewport
				// probes, frames in a ScreenGui in Studio 0.747 at 1.5x: a part's edge ramps over about three
				// device pixels); in an image smaller than Studio's view, at the pixels it covers (a picture
				// minified would alias)
				let framed = plan_framed(gui, &key, Shown::Pixels(gui_scale.min(1.0)));
				draws.push(GuiDraw {
					gui: index,
					key,
					local_snaps: Arc::from(local_snaps),
					corners: [corner(0.0, 0.0), corner(canvas_width, 0.0), corner(0.0, canvas_height), corner(canvas_width, canvas_height)],
					normal: back,
					params: [0.0, 1.0, 0.0, 0.0],
					center: camera.eye - back * depth,
					sort_offset: 0.0,
					overlay: true,
					screen: Some(screen.display_order),
					framed,
					tag: None,
					fading: None,
					numbers: None,
				});
			}

			GuiKind::NameTag(tag) => {
				use crate::scene::guis::{NameTag, TagPart};
				// drawn over the finished image as AlwaysOnTop GUIs are, in the image's pixels, sized as a
				// billboard's pixels are (the view's GUI scale)
				let anchor = tag.head + Vec3::Y * crate::scene::guis::NAME_RISE;
				let relative = anchor - camera.eye;
				let depth = -relative.dot(back);
				if depth <= camera.near {
					skipped.push(crate::scene::guis::SkippedGui { path: gui.path.clone(), reason: "behind near plane".into() });
					continue;
				}
				// (opacity of the name, of the bar alone)
				let (name, bar) = match tag.shown(camera.eye) {
					Ok(shown) => shown,
					Err(reason) => {
						skipped.push(crate::scene::guis::SkippedGui { path: gui.path.clone(), reason: reason.into() });
						continue;
					}
				};
				// (by the camera's distance from the point, whatever the local character's)
				let size = NameTag::size(relative.length());
				// one image while both show whole; else the name and the bar apart, a fading bar in its two layers
				let parts: Vec<(TagPart, f32)> = if name >= 1.0 && bar >= 1.0 {
					vec![(TagPart::NameAndBar, 1.0)]
				} else if bar >= 1.0 {
					[(TagPart::Name, name), (TagPart::Bar, 1.0)].into_iter().filter(|&(_, opacity)| opacity > 0.0).collect()
				} else {
					[(TagPart::Name, name), (TagPart::BarFrame, bar), (TagPart::BarStrip, bar)].into_iter().filter(|&(_, opacity)| opacity > 0.0).collect()
				};
				let gui_scale = (request.gui_scale.filter(|scale| *scale > 0.0).unwrap_or(height as f32 / REFERENCE_HEIGHT) * 1024.0).floor().max(1.0) / 1024.0;
				let (image_width, image_height) = (width as f32, height as f32);
				let focal = image_height * 0.5 / tan;
				// the point over the head on a whole pixel, the canvas's centre on it (fixtures/name-tags.luau:
				// the name's baseline and the bar's top keep their rows as the point moves within a pixel)
				let x = (relative.dot(right) / depth * focal + image_width * 0.5).round();
				let y = (-relative.dot(up) / depth * focal + image_height * 0.5).round();
				let corner = |px: f32, py: f32| camera.eye - back * depth + right * ((px - image_width * 0.5) * depth / focal) + up * ((image_height * 0.5 - py) * depth / focal);
				for (part, opacity) in parts {
					// (a fading name's text and edge fade apart, in its own content, in steps of 1/64 so that a moving
					// camera makes few of them; a fading bar's two layers each at the fade's opacity)
					let step = ((opacity * 64.0).round() / 64.0).max(1.0 / 64.0);
					let fading = if part == TagPart::Name && step < 1.0 { tag.fading(size, step).map(|content| (step, content)) } else { None };
					let Some(base_hash) = fading.as_ref().map(|(_, (_, hash))| *hash).or_else(|| tag.content(size, part).map(|(_, hash)| *hash)) else {
						continue;
					};
					let key = GuiKey::new(base_hash, tag.canvases[size], gui_scale, true);
					let [canvas_width, canvas_height] = key.canvas().map(|side| side * key.scale());
					let (left, top) = ((x - canvas_width * 0.5).round(), (y - canvas_height * 0.5).round());
					draws.push(GuiDraw {
						gui: index,
						key,
						local_snaps: Arc::from([]),
						corners: [corner(left, top), corner(left + canvas_width, top), corner(left, top + canvas_height), corner(left + canvas_width, top + canvas_height)],
						normal: back,
						// (z: its transparency, a bar's fade)
						params: [0.0, 1.0, if part == TagPart::Name { 0.0 } else { 1.0 - opacity }, 0.0],
						center: anchor,
						sort_offset: 0.0,
						overlay: true,
						screen: None,
						framed: Vec::new(),
						tag: Some((size, part)),
						fading: fading.map(|(opacity, (content, _))| (opacity, content)),
						numbers: None,
					});
				}
			}
			GuiKind::Chrome(_) => {
				// Roblox's own GUI: the view in GUI pixels, as a ScreenGui's, drawn 1:1 over every ScreenGui (a client
				// draws it in the CoreGui pass, after the PlayerGui's whatever their DisplayOrder; the scene holds it
				// last, so a ScreenGui of DisplayOrder 2^31 - 1 stays under it too)
				let gui_scale = (request.gui_scale.filter(|scale| *scale > 0.0).unwrap_or(height as f32 / REFERENCE_HEIGHT) * 1024.0).floor().max(1.0) / 1024.0;
				let view = [width as f32 / gui_scale, height as f32 / gui_scale];
				let key = GuiKey::within(gui.base_content_hash, view, gui_scale, true, MAX_SCREEN_TEXTURE);
				let [canvas_width, canvas_height] = key.canvas().map(|size| size * gui_scale);
				let focal = height as f32 * 0.5 / tan;
				let depth = (camera.near * 4.0).max(10.0);
				let corner = |px: f32, py: f32| camera.eye - back * depth + right * ((px - width as f32 * 0.5) * depth / focal) + up * ((height as f32 * 0.5 - py) * depth / focal);
				draws.push(GuiDraw {
					gui: index,
					key,
					local_snaps: Arc::from([]),
					corners: [corner(0.0, 0.0), corner(canvas_width, 0.0), corner(0.0, canvas_height), corner(canvas_width, canvas_height)],
					normal: back,
					params: [0.0, 1.0, 0.0, 0.0],
					center: camera.eye - back * depth,
					sort_offset: 0.0,
					overlay: true,
					screen: Some(i32::MAX),
					framed: Vec::new(),
					tag: None,
					fading: None,
					numbers: None,
				});
			}
		}
	}
	(draws, skipped)
}

/// Where the scene's GUIs draw in a view and which textures they need: SurfaceGuis on their part's
/// face; BillboardGuis sized for this camera and image.
#[doc(hidden)]
pub fn plan(scene: &Scene, camera: &Camera, request: &ViewRequest) -> Vec<GuiDraw> {
	plan_with_skips(scene, camera, request).0
}

/// The name tags a view draws: each one's GUI path, what of it is drawn and how opaque. What tests read of a name, whose text
/// their stand-in for r-interface (plain_frames.rs) does not draw.
#[doc(hidden)]
pub fn name_tags(scene: &Scene, camera: &Camera, request: &ViewRequest) -> Vec<(String, crate::scene::guis::TagPart, f32)> {
	plan(scene, camera, request).iter().filter_map(|draw| draw.tag.map(|(_, part)| (scene.guis[draw.gui].path.clone(), part, draw.fading.as_ref().map_or(1.0 - draw.params[2], |(opacity, _)| *opacity)))).collect()
}

/// The GUI draws of a view, uploaded: each one's texture and vertex range.
#[doc(hidden)]
pub struct ViewGuis {
	#[doc(hidden)]
	pub buffer: Option<wgpu::Buffer>,
	pub draws: Vec<ViewGui>,
}

/// What a GUI draws over one of its framed ViewportFrames, images or shapes (group 1; none: nothing), its picture (group 2), and
/// their quad.
#[doc(hidden)]
pub type GuiLayer = (Option<Arc<GuiTexture>>, wgpu::BindGroup, std::ops::Range<u32>);

#[doc(hidden)]
pub struct ViewGui {
	#[doc(hidden)]
	pub texture: Arc<GuiTexture>,
	/// Its window's world as this view sees it (group 2), if it is one.
	#[doc(hidden)]
	pub window: Option<wgpu::BindGroup>,
	/// Its framed ViewportFrames, images and shapes, each drawn over the GUI's image in turn.
	#[doc(hidden)]
	pub layers: Vec<GuiLayer>,
	/// How many of the first layers are drawn before the GUI's image instead (scene::guis::Gui::under). What a client draws one after
	/// the other is capped one by one ([`gui.wgsl`'s `gui_in_scene`]): under a Brightness past the cap a panel mixed with its letters
	/// before it lets their edges glow (scene board world-text brightness-5: 62 of 255 at an edge a client shows at 34).
	#[doc(hidden)]
	pub under: usize,
	#[doc(hidden)]
	pub vertices: std::ops::Range<u32>,
	pub center: Vec3,
	pub sort_offset: f32,
	pub overlay: bool,
	pub screen: Option<i32>,
}

/// A window's world drawn by a view's camera (scene::guis::Viewport): the texture and its opaque share
/// (given back once the view is drawn), and the frame's rect on the canvas and its tint.
#[doc(hidden)]
pub struct Window {
	pub texture: wgpu::Texture,
	#[doc(hidden)]
	pub view: wgpu::TextureView,
	pub share: Option<wgpu::Texture>,
	#[doc(hidden)]
	pub share_view: Option<wgpu::TextureView>,
	#[doc(hidden)]
	pub rect: [f32; 4],
	#[doc(hidden)]
	pub tint: [f32; 4],
	/// Its corners' radius in canvas fractions (scene::guis::Viewport::corner).
	#[doc(hidden)]
	pub corner: [f32; 2],
}

/// A framed ViewportFrame's picture, drawn by its own camera (given back once the view is drawn), and
/// which of its draw's framed ViewportFrames it is.
#[doc(hidden)]
pub struct Picture {
	pub texture: Option<wgpu::Texture>,
	#[doc(hidden)]
	pub view: wgpu::TextureView,
	#[doc(hidden)]
	pub framed: usize,
	/// An image's own texture (scene::guis::Pictured), which stays loaded.
	#[doc(hidden)]
	pub image: Option<Arc<super::resources::GpuTexture>>,
}

/// The worlds a GUI draw shows: its window's, and its framed ViewportFrames' pictures.
#[derive(Default)]
#[doc(hidden)]
pub struct Worlds {
	pub window: Option<Window>,
	pub pictures: Vec<Picture>,
}

/// Live local-file snapshots carried with a GUI request.
#[doc(hidden)]
pub type GuiSnaps = Arc<[(PathBuf, Option<r_object_assets::FileSnapshot>)]>;

/// GUI images a lookup or an r-interface call is about: each one's key, its GUI, the content drawn (the GUI's
/// own, or what draws over one of its framed ViewportFrames), and the local-file snapshots captured
/// when `key` was built.
#[doc(hidden)]
pub type Members<'a> = Vec<(GuiKey, &'a Gui, &'a Arc<Vec<u8>>, &'a GuiSnaps)>;

/// The GUI images `draws` of `scene` need ([`GuiDraw::keys`]).
#[doc(hidden)]
pub fn wanted<'a>(scene: &'a Scene, draws: &[&'a GuiDraw]) -> Members<'a> {
	let mut wanted = Vec::new();
	for draw in draws {
		let Some(gui) = scene.guis.get(draw.gui) else {
			continue;
		};
		let content = match (&gui.kind, draw.tag) {
			(GuiKind::NameTag(_), Some(_)) if draw.fading.is_some() => draw.fading.as_ref().map_or(&gui.content, |(_, content)| content),
			(GuiKind::NameTag(tag), Some((size, part))) => tag.content(size, part).map_or(&gui.content, |(content, _)| content),
			_ => &gui.content,
		};
		wanted.push((draw.key, gui, content, &draw.local_snaps));
		for framed in &draw.framed {
			if let (Some(key), Some((content, _))) = (framed.over, gui.viewports.get(framed.viewport).and_then(crate::scene::guis::Viewport::over)) {
				wanted.push((key, gui, content, &framed.over_snaps));
			}
		}
	}
	wanted
}

/// Whether every local-file snapshot in `snaps` still reflects the file on disk (used to avoid
/// caching transient failures when a local file moved).
#[doc(hidden)]
pub fn snaps_still_unchanged(snaps: &[(PathBuf, Option<r_object_assets::FileSnapshot>)]) -> bool {
	snaps.iter().all(|(path, snap)| match snap {
		Some(snap) => snap.still_unchanged(path),
		None => !path.exists(),
	})
}

/// GUI images kept on disk; past that the least recently used go (a billboard has an image per size,
/// so per camera distance).
const DISK_IMAGES: usize = 8192;
/// How long the images of another r-interface build are kept after it last drew.
const OLD_BUILDS: Duration = Duration::from_secs(24 * 3600);
/// The disk cache is pruned at most this often: its listing (thousands of files) was taken after
/// every r-interface call, every frame of an animated GUI.
const PRUNE_EVERY: Duration = Duration::from_secs(60);
/// Other processes' r-interface work directories (render::r_interface keeps its own between calls) left this long go.
const OLD_WORK: Duration = Duration::from_secs(3600);

static LAST_PRUNE: Mutex<Option<Instant>> = Mutex::new(None);

/// The cache files this process marked used lately (their modification time, which the pruning goes
/// by), and when: marked again only after [`MARK_EVERY`]. Opening each file a second time to mark it
/// on every read (13 images a frame: two opens, a metadata write and a close each, scanned by the
/// antivirus) took a fifth of a GUI clip's CPU.
static MARKED: Mutex<Option<HashMap<PathBuf, Instant>>> = Mutex::new(None);
const MARK_EVERY: std::time::Duration = std::time::Duration::from_secs(600);

#[doc(hidden)]
pub fn mark_used(file: &std::path::Path) {
	{
		let mut marked = MARKED.lock();
		let marked = marked.get_or_insert_with(HashMap::new);
		if marked.get(file).is_some_and(|when| when.elapsed() < MARK_EVERY) {
			return;
		}
		if marked.len() > 65_536 {
			marked.retain(|_, when| when.elapsed() < MARK_EVERY);
		}
		marked.insert(file.to_path_buf(), Instant::now());
	}
	let _ = std::fs::File::options().write(true).open(file).and_then(|handle| handle.set_modified(std::time::SystemTime::now()));
}

/// The folder of `revision`'s GUI images under `guis/`: r-interface's build and the code that makes the files
/// (render::gui_files, `R_OBJECT_GUI_CODE`), so no build reads images another build's code made otherwise.
#[doc(hidden)]
pub fn images_folder(revision: &str) -> String {
	format!("{revision}-{}", &env!("R_OBJECT_GUI_CODE")[..8])
}

/// A GUI image kept as `name` in `folder` elsewhere: the content store's, else another state dir's that
/// used it, taken whole (a `.gui` file this build reads, all its bytes there) and made this state dir's
/// too at `own` (hard-linked), and the store's.
#[doc(hidden)]
pub fn kept_elsewhere(folder: &str, name: &str, own: &std::path::Path) -> Option<GuiImage> {
	let store = crate::output::store_dir().map(|store| (store.join("guis").join(folder).join(name), true));
	let others = crate::output::other_state_dirs().iter().map(|dir| (dir.join("guis").join(folder).join(name), false));
	for (candidate, in_store) in store.into_iter().chain(others) {
		let Ok(bytes) = std::fs::read(&candidate) else { continue };
		let Some(image) = GuiImage::from_file(&bytes) else {
			if in_store {
				let _ = std::fs::remove_file(&candidate);
			}
			continue;
		};
		if r_object_assets::store::link(&candidate, own).is_ok() {
			mark_used(own);
			if !in_store {
				publish(folder, own);
			}
		}
		return Some(image);
	}
	None
}

/// Gives the content store the GUI image kept at `file` (a name of the same file).
#[doc(hidden)]
pub fn publish(folder: &str, file: &std::path::Path) {
	if let Some(root) = crate::output::store_dir()
		&& let Some(name) = file.file_name()
		&& r_object_assets::store::link(file, &root.join("guis").join(folder).join(name)).is_ok()
	{
		r_object_assets::store::maybe_prune(&root);
	}
}

#[doc(hidden)]
pub fn prune_disk_cache(directory: &std::path::Path) {
	{
		let mut last = LAST_PRUNE.lock();
		if last.is_some_and(|when| when.elapsed() < PRUNE_EVERY) {
			return;
		}
		*last = Some(Instant::now());
	}
	let idle = |entry: &std::fs::DirEntry| entry.metadata().and_then(|metadata| metadata.modified()).ok().and_then(|modified| modified.elapsed().ok());
	// other builds' images (r-interface's project directory stays)
	if let Some(parent) = directory.parent()
		&& let Ok(entries) = std::fs::read_dir(parent)
	{
		for entry in entries.flatten() {
			let path = entry.path();
			if path == directory || entry.file_name() == "project" || !path.is_dir() {
				continue;
			}
			if idle(&entry).is_some_and(|idle| idle > OLD_BUILDS) {
				let _ = std::fs::remove_dir_all(&path);
			}
		}
	}
	// work directories of processes gone (a running one draws into its own every call)
	let own = format!("{}-", std::process::id());
	if let Ok(entries) = std::fs::read_dir(directory.join("work")) {
		for entry in entries.flatten() {
			if !entry.file_name().to_string_lossy().starts_with(&own) && idle(&entry).is_some_and(|idle| idle > OLD_WORK) {
				let _ = std::fs::remove_dir_all(entry.path());
			}
		}
	}
	let Ok(entries) = std::fs::read_dir(directory) else {
		return;
	};
	let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
		.flatten()
		.filter(|entry| entry.path().extension().is_some_and(|extension| extension == "gui" || extension == "png"))
		.filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
		.collect();
	if files.len() <= DISK_IMAGES {
		return;
	}
	files.sort();
	let excess = files.len() - DISK_IMAGES * 3 / 4;
	for (_, path) in files.into_iter().take(excess) {
		let _ = std::fs::remove_file(path);
	}
}


/// The world GUI a GUI's content stands for, as r-interface takes it (render::r_interface::WORLD_ATTRIBUTE): a BillboardGui's and a
/// SurfaceGui's; none for ScreenGuis and name tags (drawn as ScreenGuis). The kind goes with each GUI in r-interface's atlas,
/// so one batch may hold several kinds (a SurfaceGui's and a BillboardGui's never share one: their glyph scales differ).
#[doc(hidden)]
pub fn world_kind(gui: &Gui) -> Option<&'static str> {
	match gui.kind {
		GuiKind::Billboard(_) => Some("BillboardGui"),
		GuiKind::Surface(_) => Some("SurfaceGui"),
		_ => None,
	}
}

/// What one r-interface call draws its whole atlas at: the scale and the glyph scale, if any ([`GuiKey::drawn_at`]).
#[doc(hidden)]
pub type BatchScales = (f32, Option<f32>);

/// A GUI image of a frame: the frame, its key, the GUI, its content and its snaps.
#[doc(hidden)]
pub type FrameImage<'a> = (usize, GuiKey, &'a Gui, &'a Arc<Vec<u8>>, &'a GuiSnaps);

/// r-interface's batches for GUI images (frame, key, GUI, content) in frame order, made frame by frame as each
/// frame alone would make them: one scale and glyph scale each (a call takes one of each for its whole
/// atlas), at most BATCH_PIXELS of content, an image into the first of its frame's batches it fits
/// (scales, members, device pixels). A GUI's images (its own and what draws over its framed
/// ViewportFrames, nearly the same content) go into one batch while they fit twice that: an r-interface call that
/// finds no warm VM waiting runs in a new one, ~1 s, far more than drawing the second image (an emote's
/// portrait, two images of 2.1 M pixels a frame: a 3 s clip made 63 more calls, 14 -> 65 s). `fits`: the images drawn with
/// another fit than their key's.
#[doc(hidden)]
pub fn frame_batches<'a>(guis: Vec<FrameImage<'a>>, fits: &HashMap<GuiKey, Fit>) -> Vec<(BatchScales, Members<'a>, u64)> {
	let mut batches: Vec<(BatchScales, Members, u64)> = Vec::new();
	// the frame being batched and where its batches start
	let mut current = (usize::MAX, 0);
	for (frame, key, gui, content, snaps) in guis {
		if frame != current.0 {
			current = (frame, batches.len());
		}
		let fit = fits.get(&key).copied().unwrap_or_else(|| key.fit());
		let (width, height) = fit.size(key.canvas());
		let pixels = width as u64 * height as u64;
		let scales = key.drawn_at(&fit);
		let fits = |batch: &BatchScales, members: &Members, total: &u64| {
			*batch == scales && (*total + pixels <= BATCH_PIXELS || (*total + pixels <= 2 * BATCH_PIXELS && members.iter().all(|(_, other, _, _)| std::ptr::eq(*other, gui))))
		};
		match batches[current.1..].iter_mut().find(|(batch, members, total)| fits(batch, members, total)) {
			Some((_, members, total)) => {
				members.push((key, gui, content, snaps));
				*total += pixels;
			}
			None => batches.push((scales, vec![(key, gui, content, snaps)], pixels)),
		}
	}
	batches
}

/// The GUI textures a render draws with, by key: resolved ahead of it so that its GPU slot never
/// waits on r-interface ([`Renderer::resolve_frame_guis`], [`Renderer::upload_frame_guis`]).
pub type GuiTextures = HashMap<GuiKey, Arc<GuiTexture>>;

#[doc(hidden)]
pub type ResolvedGuis = (GuiTextures, Vec<String>, HashMap<GuiKey, String>);

// A display keeps its picture for as long as the next one loads. Never leave an
// old one up indefinitely if its update fails or the worker stops.
#[doc(hidden)]
pub const MAX_PICTURE_AGE: Duration = Duration::from_secs(1);

/// One cell to premultiply out of an atlas: its key and fit, pixel size, and top-left origin in the atlas.
#[doc(hidden)]
pub type AtlasCellSpec<'a> = ((&'a GuiKey, Fit), (u32, u32), [u32; 2]);

/// Cells grouped by their source atlas texture, keeping each cell's original output index.
#[doc(hidden)]
pub type AtlasCellGroup<'a> = (&'a wgpu::Texture, Vec<(usize, AtlasCellSpec<'a>)>);

/// The order of the overlay layer's GUIs (each its ScreenGui DisplayOrder, its depth along the
/// camera's forward axis, Camera::depth), first drawn first: the world's AlwaysOnTop GUIs far to near, then the ScreenGuis by
/// DisplayOrder, the higher over (screen-gui-probes: DisplayOrder 2 over 1). The caller breaks depth ties
/// by SurfaceGui.ZOffset before falling back to scene order.
#[doc(hidden)]
pub fn overlay_order(a: (Option<i32>, f32), b: (Option<i32>, f32)) -> std::cmp::Ordering {
	match (a.0, b.0) {
		(None, None) => b.1.total_cmp(&a.1),
		(None, Some(_)) => std::cmp::Ordering::Less,
		(Some(_), None) => std::cmp::Ordering::Greater,
		(Some(a), Some(b)) => a.cmp(&b),
	}
}

/// Lays the AlwaysOnTop GUIs' and ScreenGuis' layer (premultiplied RGBA8) over the finished
/// straight-alpha image, in display values as the GPU would blend them (screen-gui-probes: black at
/// BackgroundTransparency 0.5 over 255 / 200, 100, 50 / 128 reads 127 / 100, 50, 25 / 64, over the post
/// effects).
#[doc(hidden)]
pub fn composite_overlays(rgba: &mut [u8], layer: &[u8]) {
	// in pieces on every core (each pixel its own)
	const PIECE: usize = 64 << 10;
	rgba.par_chunks_mut(PIECE).zip(layer.par_chunks(PIECE)).for_each(|(rgba, layer)| composite_overlay_piece(rgba, layer));
}

fn composite_overlay_piece(rgba: &mut [u8], layer: &[u8]) {
	for (pixel, over) in rgba.chunks_exact_mut(4).zip(layer.chunks_exact(4)) {
		let oa = over[3] as u32;
		if oa == 0 {
			continue;
		}
		let below = pixel[3] as u32 * (255 - oa);
		let den = oa * 255 + below;
		let half = den >> 1;
		for channel in 0..3 {
			let num = over[channel] as u32 * 65025 + pixel[channel] as u32 * below;
			pixel[channel] = ((num + half) / den).min(255) as u8;
		}
		pixel[3] = ((den + 127) / 255).min(255) as u8;
	}
}

