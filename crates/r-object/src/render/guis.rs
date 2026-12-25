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

use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use glam::Vec3;
use parking_lot::Mutex;
use rayon::prelude::*;
use wgpu::util::DeviceExt;

use super::camera::Camera;
use super::chrome::{ChromeJob, ChromeState, ClipGuis, ahead, jobs, states};
use super::ids::{Readback, copy_out};
use super::pipelines::{DEPTH_FORMAT, HDR_FORMAT, LIGHTS, Maker, OUTPUT_FORMAT, SAMPLE_COUNTS, SHADOW, VOXEL_READ};
use super::gui_files::{GUI_CHUNK, GuiImage};
use super::gui_fit::Fit;
use super::resources::{GpuTexture, Weighed};
use super::{Prepared, Renderer, ViewRequest, r_interface};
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
fn whole_gui_rows(height: u32, gui_scale: Option<f32>) -> f32 {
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
fn surface_scale(canvas: [f32; 2], corners: [Option<glam::Vec2>; 4], glyph_scale: f32) -> f32 {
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
const MAX_TEXTURE: f32 = 2048.0;
/// A ScreenGui's, and a SurfaceGui's drawn no finer than its glyph scale ([`GuiKey::largest`]): a whole 4K view at its own pixels, as a client draws it (fixtures/screen-guis.luau
/// "fine" at 3840 x 2160 in a Roblox client: one-pixel lines whole; drawn at 2048 and magnified they
/// were 27 % within 2 of 255), within one of r-interface's atlases (render::r_interface, 4096 a side).
const MAX_SCREEN_TEXTURE: f32 = 4088.0;
/// Device pixels of GUI content drawn by one r-interface call at most, and how many calls run at once: r-interface
/// draws a call's atlas on the GPU in one frame, kept about the size of a screen (a long GPU
/// submission can make the driver reset the device, every other app's included).
const BATCH_PIXELS: u64 = 2048 * 2048;
/// r-interface calls one resolution of GUIs makes at once (r-interface's service draws one atlas at a time; the
/// others run their Luau, are written and read meanwhile).
const R_INTERFACE_WORKERS: usize = 3;
/// r-interface's revision while its native app has no build ([`r_interface::revision`]): nothing is cached on disk.
const UNBUILT: &str = "unbuilt";
/// How long a GUI whose content could not be drawn is not tried again.
const FAILURE_TTL: Duration = Duration::from_secs(60);

pub(crate) const R_INTERFACE_NOT_FOUND_PREFIX: &str = "r-interface not found";
/// Why GUIs are not drawn without an r-interface ([`r_interface::locate_from`]), and what to do about it.
const R_INTERFACE_NOT_FOUND: &str = "r-interface not found (put its release program `r-interface` on PATH, or set R_OBJECT_R_INTERFACE to that program or to a source checkout)";
pub(crate) const R_OBJECT_R_INTERFACE_INVALID_PREFIX: &str = "R_OBJECT_R_INTERFACE points at ";

/// Whether a GUI skip reason is a permanent configuration/environment cause (missing `r-interface` or an
/// explicitly invalid `R_OBJECT_R_INTERFACE`) that cannot recover on a draw-time retry within the same run.
pub(crate) fn is_unrecoverable_gui_skip(reason: &str) -> bool {
	reason.starts_with(R_INTERFACE_NOT_FOUND_PREFIX) || reason.starts_with(R_OBJECT_R_INTERFACE_INVALID_PREFIX)
}

/// Emits a `crate::say` warning at most once per run per distinct invalid-`R_OBJECT_R_INTERFACE` cause found in
/// `report.skipped` (avoiding per-frame warning spam in multi-frame clips).
pub(crate) fn warn_invalid_r_interface_once(warned: &mut std::collections::HashSet<String>, report: &crate::scene::guis::GuiReport) {
	for skip in &report.skipped {
		if skip.reason.starts_with(R_OBJECT_R_INTERFACE_INVALID_PREFIX) && warned.insert(skip.reason.clone()) {
			crate::say(&format!("warning: {}", skip.reason));
		}
	}
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct GuiVertex {
	position: [f32; 3],
	uv: [f32; 2],
	normal: [f32; 3],
	/// x LightInfluence, y Brightness, z overlay transparency (a name tag's fade), w how its letters are read (gui.wgsl
	/// `gui_letters`: 1 on an opaque panel, 2 on nothing, 0 with the rest of the image)
	params: [f32; 4],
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
	content: u64,
	width: u32,
	height: u32,
	scale: u32,
	clips: bool,
	/// The layout's rect in the canvas (x, y, width, height, 1/1024 GUI pixel); all zero: the canvas.
	inner: [u32; 4],
	/// The glyph scale (1/1024); zero: laid out at `scale`.
	glyphs: u32,
}

impl GuiKey {
	/// The same view's key of other content.
	pub(super) fn with_content(self, content: u64) -> Self {
		Self { content, ..self }
	}

	fn new(content: u64, canvas: [f32; 2], scale: f32, clips: bool) -> Self {
		Self::within(content, canvas, scale, clips, MAX_TEXTURE)
	}

	/// [`GuiKey::new`] with a texture side of at most `largest` device pixels.
	pub(super) fn within(content: u64, canvas: [f32; 2], scale: f32, clips: bool, largest: f32) -> Self {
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
	fn with_glyph_scale(self, glyph_scale: f32) -> Self {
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
	fn surface(content: u64, canvas: [f32; 2], scale: f32, glyph_scale: f32, clips: bool) -> Self {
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
	fn largest(&self) -> f32 {
		self.glyph_scale().map_or(MAX_TEXTURE, |glyph_scale| Self::largest_at(self.scale(), glyph_scale))
	}

	/// The scale the GUI is laid out and its text rasterised at, when not its image's ([`GuiKey::with_glyph_scale`]).
	fn glyph_scale(&self) -> Option<f32> {
		(self.glyphs != 0).then(|| self.glyphs as f32 / 1024.0)
	}

	/// The key with its GUI laid out in `layout` (x, y, width, height in GUI pixels of the canvas) and
	/// drawn over the whole canvas: a ScreenGui's inset canvas within the view (render::r_interface::inset_content).
	fn laid_out_in(self, layout: [f32; 4]) -> Self {
		let inner = layout.map(|value| (value * 1024.0).round().clamp(0.0, u32::MAX as f32) as u32);
		let whole = inner == [0, 0, self.width, self.height];
		Self { inner: if whole { [0; 4] } else { inner }, ..self }
	}

	pub(super) fn canvas(&self) -> [f32; 2] {
		[self.width as f32 / 1024.0, self.height as f32 / 1024.0]
	}

	/// Where the GUI is laid out in the canvas (x, y, width, height in GUI pixels): the canvas itself, or
	/// the rect [`GuiKey::laid_out_in`] gave.
	fn inner(&self) -> [f32; 4] {
		self.inset().unwrap_or_else(|| {
			let [width, height] = self.canvas();
			[0.0, 0.0, width, height]
		})
	}

	/// The rect [`GuiKey::laid_out_in`] gave, when the GUI is not laid out in the whole canvas.
	fn inset(&self) -> Option<[f32; 4]> {
		(self.inner != [0; 4]).then(|| self.inner.map(|value| value as f32 / 1024.0))
	}

	pub(super) fn scale(&self) -> f32 {
		self.scale as f32 / 1024.0
	}

	/// Device pixels kept on each side of a canvas that does not clip: Studio draws what overflows it
	/// (gui-surface-misc: overflow), here up to a quarter of the canvas and 8 GUI pixels; with a glyph scale,
	/// whole pixels of its layout (r_interface::alignment, so the canvas starts on its layout's grid in r-interface's atlas)
	/// while that keeps the image within the largest texture.
	pub(super) fn margin(&self) -> [u32; 2] {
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
	pub(super) fn fit(&self) -> Fit {
		let [x, y] = self.margin();
		Fit { scale: self.scale(), margins: [x, y, x, y] }
	}

	/// The fit of its image with content reaching `reach` GUI pixels past the canvas (left, top, right, bottom).
	fn fit_reaching(&self, reach: [f32; 4]) -> Fit {
		if self.clips { self.fit() } else { self.fit().reaching(self.canvas(), self.glyph_scale().unwrap_or(self.scale()), reach, self.largest() as u32) }
	}

	/// The scales r-interface draws `fit` at: the image's, and the one its text is laid out at when another.
	fn drawn_at(&self, fit: &Fit) -> (f32, Option<f32>) {
		(fit.scale, self.glyph_scale().or((fit.scale != self.scale()).then(|| self.scale())))
	}

	/// The image's extent in canvas fractions: (left, top, right, bottom), beyond 0..1 by the margins.
	fn extent(&self) -> [f32; 4] {
		self.fit().extent(self.canvas())
	}

	/// Its file in the disk cache ([`GuiImage`]'s `.gui`).
	fn file_name(&self) -> String {
		format!("{}.gui", self.stem())
	}

	fn stem(&self) -> String {
		let inset = if self.inner == [0; 4] { String::new() } else { format!("-in{}_{}_{}_{}", self.inner[0], self.inner[1], self.inner[2], self.inner[3]) };
		let glyphs = if self.glyphs == 0 { String::new() } else { format!("-g{}", self.glyphs) };
		format!("{:016x}-{}x{}-{}{}{inset}{glyphs}", self.content, self.width, self.height, self.scale, if self.clips { "" } else { "-overflow" })
	}
}

pub struct GuiTexture {
	texture: GpuTexture,
	group: wgpu::BindGroup,
	/// The share of the texture the canvas and its margins cover (u, v): the texture is whole device
	/// pixels.
	uv: [f32; 2],
	/// How it holds the canvas.
	fit: Fit,
	/// Where its texture goes once dropped: a frame's own image's, after that frame is submitted
	/// ([`GuiUploads`])
	recycle: Option<Arc<GuiUploads>>,
	/// Where r-interface laid out the GUI's ViewportFrames in it (gui_files::Frames): where their worlds are drawn over it
	/// ([`FramedDraw::place`]).
	frames: Option<super::gui_files::Frames>,
	/// Its letters, when its texture is a sheet of them and not the GUI's picture (gui_letters::Sheet).
	letters: Option<Arc<super::gui_letters::Letters>>,
}

/// Where r-interface laid out the ViewportFrame of `index` in a GUI's image (its texture's [`GuiTexture::frames`]).
fn laid(texture: Option<&GuiTexture>, index: usize) -> Option<crate::scene::guis::Laid> {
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
	staging: Mutex<StagingPair>,
	textures: Mutex<Vec<Recycled>>,
	/// Recycled `RENDER_ATTACHMENT` GUI textures from GPU premultiply ([`Renderer::encode_atlas_cells`]).
	premul_textures: Mutex<Vec<Recycled>>,
	/// Cached single-cell origin `(0, 0)` premultiply bind group for the current source atlas texture.
	premul_atlas: Mutex<Option<(wgpu::Texture, wgpu::BindGroup)>>,
}

/// A GUI texture given back ([`GuiUploads`]): its size and levels, its view and bind group, when.
struct Recycled {
	size: (u32, u32, u32),
	texture: wgpu::Texture,
	view: wgpu::TextureView,
	group: wgpu::BindGroup,
	given: Instant,
}

#[derive(Default)]
struct StagingPair {
	buffers: [Option<(wgpu::Buffer, super::gpu::Submitted)>; 4],
	turn: usize,
	used: Option<Instant>,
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

	fn take(&self, width: u32, height: u32, levels: u32) -> Option<(wgpu::Texture, wgpu::TextureView, wgpu::BindGroup)> {
		let mut textures = self.textures.lock();
		let index = textures.iter().rposition(|entry| entry.size == (width, height, levels))?;
		let Recycled { texture, view, group, .. } = textures.remove(index);
		Some((texture, view, group))
	}

	fn take_render_target(&self, width: u32, height: u32) -> Option<(wgpu::Texture, wgpu::TextureView, wgpu::BindGroup)> {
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
struct WindowUniform {
	rect: [f32; 4],
	tint: [f32; 4],
	mode: [f32; 4],
	/// Its gradient's t over the picture (scene::guis::Gradient::plane) and the steps it is taken in (`Gradient::drawn`).
	plane: [f32; 4],
	colors: [[f32; 4]; GRADIENT_KEYS],
	transparency: [[f32; 4]; GRADIENT_KEYS],
	corner: [f32; 4],
	/// An image's coordinates at its rect's corners (scene::guis::ImagePlace::uv), or a shape's [`ShapeEdges`] in uv down.
	image: [f32; 4],
	/// The TextStroke of the letters this quad shows (scene::guis::Gui::text_stroke), opacity 0 without one.
	text_stroke: [f32; 4],
	/// What the frames that hold an image or a shape leave of the canvas for it (scene::guis::Viewport::clip), in the quad's uv.
	clip: [f32; 4],
}

/// The GUI pipelines: in the scene (per MSAA sample count) and over the finished image, each made the
/// first time a GUI draws with it.
pub struct GuiPipelines {
	maker: Maker,
	layout: wgpu::BindGroupLayout,
	sampler: wgpu::Sampler,
	/// A window's world as the view sees it (group 2), and the group for a GUI without one.
	window_layout: wgpu::BindGroupLayout,
	window_sampler: wgpu::Sampler,
	/// What an image is read with (scene::guis::Pictured): smooth and pixelated, each cut at its edge or repeated.
	image_samplers: [wgpu::Sampler; 4],
	no_window: wgpu::BindGroup,
	/// A GUI texture of nothing (group 1): what draws over a framed ViewportFrame when nothing does
	no_texture: wgpu::BindGroup,
	/// 1 x 1, zero
	blank: wgpu::TextureView,
	module: wgpu::ShaderModule,
	pipeline_layout: wgpu::PipelineLayout,
	scene: [std::sync::OnceLock<wgpu::RenderPipeline>; SAMPLE_COUNTS.len()],
	overlay: std::sync::OnceLock<wgpu::RenderPipeline>,
	composite_layout: wgpu::BindGroupLayout,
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

	pub(super) fn prewarm_live(&self, samples: u32) {
		let _ = self.scene(samples);
		let _ = self.overlay();
		let _ = self.premultiply();
	}

	fn scene(&self, samples: u32) -> &wgpu::RenderPipeline {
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

	fn overlay(&self) -> &wgpu::RenderPipeline {
		self.maker.once(&self.overlay, &"gui overlay", || self.pipeline("gui overlay", "fs_gui_overlay", 1, OUTPUT_FORMAT, None))
	}

	fn composite(&self) -> &wgpu::RenderPipeline {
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

	fn premultiply(&self) -> &(wgpu::BindGroupLayout, wgpu::RenderPipeline, wgpu::Buffer) {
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
fn texture_uv(key: &GuiKey, fit: &Fit, (width, height): (u32, u32)) -> [f32; 2] {
	let [left, top, right, bottom] = fit.margins;
	let [canvas_width, canvas_height] = key.canvas().map(|size| size * fit.scale);
	[((canvas_width + (left + right) as f32) / width as f32).min(1.0), ((canvas_height + (top + bottom) as f32) / height as f32).min(1.0)]
}

/// How far a GUI's ViewportFrames reach past the canvas, GUI pixels (left, top, right, bottom): r-object draws their worlds
/// itself, r-interface's content does not hold them. One wholly past the canvas is not drawn (notes/render.md "Past the canvas").
/// Each where r-interface laid it out (`frames`, when it said: gui_files::Frames), else where it places itself.
fn viewport_reach(gui: &Gui, key: &GuiKey, frames: Option<&[Option<crate::scene::guis::Laid>]>) -> [f32; 4] {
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

	fn guess(&self, gui: &Gui, key: &GuiKey) -> Fit {
		let reach = if key.clips { None } else { self.by_path.lock().get(&gui.path).copied() };
		reach.map_or_else(|| key.fit(), |reach| key.fit_reaching(reach))
	}

	/// Notes what `gui`'s content reached; a GUI that fits is not kept.
	fn note(&self, gui: &Gui, overflows: bool, reach: [f32; 4]) {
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
	keys: Mutex<HashMap<GuiKey, (Instant, String)>>,
}

/// A GUI as a view draws it.
#[derive(Clone)]
pub(super) struct GuiDraw {
	/// The GUI's index in `Scene::guis`.
	pub(super) gui: usize,
	pub(super) key: GuiKey,
	/// Live local-file snapshots taken when `key` was built, verified before keeping r-interface's output.
	local_snaps: Arc<[(PathBuf, Option<r_object_assets::FileSnapshot>)]>,
	/// Top-left, top-right, bottom-left, bottom-right.
	corners: [Vec3; 4],
	normal: Vec3,
	params: [f32; 4],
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
	framed: Vec<FramedDraw>,
	/// A name tag's content this view draws (scene::guis::NameTag::content: its text size, what of it);
	/// `None`: the GUI's own.
	tag: Option<(usize, crate::scene::guis::TagPart)>,
	/// A fading name's opacity and what r-interface draws of it then (scene::guis::NameTag::fading)
	fading: Option<(f32, Arc<Vec<u8>>)>,
	/// The number each of the GUI's viewports has in its image (scene::guis::VIEWPORT_ATTRIBUTE), by the viewport's index;
	/// `None`: its index, the image drawn for this reading of the GUI. An older picture kept in view numbers the frames of
	/// the GUI it was drawn for ([`Moment::put_on`]), a frame it does not know none.
	numbers: Option<Vec<Option<usize>>>,
}

/// A framed ViewportFrame of a GUI draw (scene::guis::Framed): its world drawn by its own camera at
/// about the size the view shows the frame, laid inside the frame's rect under what the GUI draws over
/// it (`over`'s image; none when nothing does). Its rect is known once the GUI's image is ([`FramedDraw::place`]).
#[derive(Clone)]
struct FramedDraw {
	/// Its index in the GUI's viewports.
	viewport: usize,
	/// How large the view shows it, wherever it is.
	shown: Shown,
	over: Option<GuiKey>,
	over_snaps: Arc<[(PathBuf, Option<r_object_assets::FileSnapshot>)]>,
}

/// How large a view shows a framed ViewportFrame of its GUI: its picture's height in pixels for the frame's rect.
#[derive(Clone, Copy)]
enum Shown {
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
struct SurfaceSeen {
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
struct FramedPlace {
	/// Its rect in canvas fractions (left, top, right, bottom).
	rect: [f32; 4],
	/// Its picture's size in pixels, at the frame's own proportions.
	size: (u32, u32),
	/// Its UIGradient's t over it (scene::guis::Gradient::plane).
	plane: [f32; 3],
	/// Its corners' radius in canvas fractions (scene::guis::Viewport::corner).
	corner: [f32; 2],
	/// The picture's coordinates at its rect's corners.
	uv: [f32; 4],
}

impl FramedDraw {
	/// Where its world is drawn over the GUI's image `texture` (`draw`'s own): in the rect r-interface drew the frame's
	/// background in, which that image carries ([`GuiTexture::frames`]), so the world lies on its backdrop; without one, where
	/// the frame places itself (scene::guis::Viewport::placed). None when the frame has no size there.
	fn place(&self, draw: &GuiDraw, viewport: &crate::scene::guis::Viewport, texture: Option<&GuiTexture>) -> Option<FramedPlace> {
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
	fn place_image(&self, draw: &GuiDraw, viewport: &crate::scene::guis::Viewport, image: &crate::scene::guis::Pictured, texture: &GuiTexture, size: [f32; 2]) -> Option<FramedPlace> {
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
	fn place_shape(&self, draw: &GuiDraw, viewport: &crate::scene::guis::Viewport, shape: &crate::scene::guis::Shaped, texture: &GuiTexture) -> Option<(FramedPlace, ShapeEdges)> {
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
struct ShapeEdges {
	/// One device pixel: how far past its sides a turned background fades out.
	rim: f32,
	/// How far past the background its stroke reaches.
	reach: f32,
	/// The radius of the stroke's outer corners: its reach and half a device pixel.
	round: f32,
	/// How far past that reach the box the stroke is drawn in goes (coverage.rs `stroke_margin`).
	margin: f32,
}

impl ShapeEdges {
	/// Those of a shape with a stroke of `thickness` GUI pixels (0: none), its GUI laid out at `grid` device pixels a GUI pixel.
	fn of(thickness: f32, grid: f32) -> Self {
		let rim = 1.0 / grid;
		let margin = if thickness * grid < 2.625 { 0.0 } else { 0.1515 * rim };
		Self { rim, reach: thickness, round: thickness + 0.5 * rim, margin }
	}

	/// How far past the background anything of the shape is drawn.
	fn past(&self) -> f32 {
		if self.reach > 0.0 { self.reach + self.margin } else { self.rim }
	}
}

/// Whether a GUI's own image, drawn with `fit`, is letters that are drawn one by one (gui_letters): a SurfaceGui's text at the scale
/// its glyphs are drawn at, where nothing else reads that image (a world shown through it, or the letters' TextStroke).
fn letters_apart(gui: &Gui, key: &GuiKey, fit: &Fit) -> bool {
	matches!(gui.kind, GuiKind::Surface(_)) && gui.text == Some(TextPanel::Clear) && gui.text_stroke.is_none() && key.glyph_scale() == Some(fit.scale) && !gui.viewports.iter().any(crate::scene::guis::Viewport::has_world)
}

/// A quad for each of a GUI's `letters`, their bitmaps and the clear texel round them, or a rect of one colour, cut where the GUI
/// clips.
fn letter_quads(draw: &GuiDraw, texture: &GuiTexture, letters: &super::gui_letters::Letters, params: [f32; 4], vertices: &mut Vec<GuiVertex>) -> std::ops::Range<u32> {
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
struct QuadPlace {
	extent: [f32; 4],
	uv: [f32; 2],
}

impl QuadPlace {
	fn of(draw: &GuiDraw, texture: &GuiTexture) -> Self {
		Self { extent: texture.fit.extent(draw.key.canvas()), uv: texture.uv }
	}

	fn rect(&self, [x0, y0, x1, y1]: [f32; 4]) -> [f32; 4] {
		let ([left, top, right, bottom], [u, v]) = (self.extent, self.uv);
		let to_u = |fraction: f32| (fraction - left) / (right - left).max(1e-6) * u;
		let to_v = |fraction: f32| (fraction - top) / (bottom - top).max(1e-6) * v;
		[to_u(x0), to_v(y0), to_u(x1), to_v(y1)]
	}

	fn corner(&self, [across, down]: [f32; 2]) -> [f32; 4] {
		let ([left, top, right, bottom], [u, v]) = (self.extent, self.uv);
		[across / (right - left).max(1e-6) * u, down / (bottom - top).max(1e-6) * v, 0.0, 0.0]
	}

	fn pixels_across_over_down(&self, canvas: [f32; 2]) -> f32 {
		let ([left, top, right, bottom], [u, v]) = (self.extent, self.uv);
		((right - left) * canvas[0] / u.max(1e-6)) / ((bottom - top) * canvas[1] / v.max(1e-6)).max(1e-6)
	}
}

/// The box of `rect` (canvas fractions) grown by `past` GUI pixels and turned by `rotation` degrees about its centre, on a canvas of
/// `canvas` GUI pixels.
fn turned_box([left, top, right, bottom]: [f32; 4], rotation: f32, past: f32, canvas: [f32; 2]) -> [f32; 4] {
	let (sin, cos) = rotation.to_radians().sin_cos();
	let half = [(right - left) * canvas[0] * 0.5 + past, (bottom - top) * canvas[1] * 0.5 + past];
	let across = (half[0] * cos.abs() + half[1] * sin.abs()) / canvas[0];
	let down = (half[0] * sin.abs() + half[1] * cos.abs()) / canvas[1];
	let (x, y) = ((left + right) * 0.5, (top + bottom) * 0.5);
	[x - across, y - down, x + across, y + down]
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
	[a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

impl GuiDraw {
	/// The number the GUI's viewport of `index` has in this draw's image ([`GuiDraw::numbers`]).
	fn number(&self, index: usize) -> Option<usize> {
		match &self.numbers {
			None => Some(index),
			Some(numbers) => numbers.get(index).copied().flatten(),
		}
	}

	/// The corners of the quad an image drawn with `fit` covers: as planned for the key's own, else further out in its plane.
	fn corners_for(&self, fit: &Fit) -> [Vec3; 4] {
		if *fit == self.key.fit() {
			return self.corners;
		}
		self.corners_in(fit.extent(self.key.canvas()))
	}

	fn corners_in(&self, extent: [f32; 4]) -> [Vec3; 4] {
		let [left, top, right, bottom] = self.key.extent();
		let [a, b, c, _] = self.corners;
		let (across, down) = ((b - a) / (right - left), (c - a) / (bottom - top));
		let at = |x: f32, y: f32| a + across * (x - left) + down * (y - top);
		let [left, top, right, bottom] = extent;
		[at(left, top), at(right, top), at(left, bottom), at(right, bottom)]
	}

	/// The GUI images it draws with: the GUI's own, and what draws over each framed ViewportFrame.
	pub(super) fn keys(&self) -> impl Iterator<Item = GuiKey> + '_ {
		std::iter::once(self.key).chain(self.framed.iter().filter_map(|framed| framed.over))
	}

	/// Collects distinct local files referenced by this GUI draw that had to be hashed in full
	/// because their volume provided no trusted OS change token.
	pub(super) fn untrusted_paths(&self, out: &mut std::collections::HashSet<PathBuf>) {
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
fn laid_out(key: &GuiKey, content: &Arc<Vec<u8>>) -> Arc<Vec<u8>> {
	match key.inset() {
		Some(layout) => r_interface::inset_content(content, layout, key.canvas()).map(Arc::new).unwrap_or_else(|_| content.clone()),
		None => content.clone(),
	}
}

/// Whether `scene` has GUIs to draw (R_OBJECT_NO_GUIS: the image without them, for before / after
/// comparisons; `R_OBJECT_NO_GUIS=screen`: without the ScreenGuis and Roblox's own GUI alone, the world's as a program that
/// draws the screen's itself over the world has them, r-interface's `play`).
fn drawn(scene: &Scene) -> bool {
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
pub(super) fn plan_with_skips(scene: &Scene, camera: &Camera, request: &ViewRequest) -> (Vec<GuiDraw>, Vec<crate::scene::guis::SkippedGui>) {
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
pub(super) fn plan(scene: &Scene, camera: &Camera, request: &ViewRequest) -> Vec<GuiDraw> {
	plan_with_skips(scene, camera, request).0
}

/// The name tags a view draws: each one's GUI path, what of it is drawn and how opaque. What tests read of a name, whose text
/// their stand-in for r-interface (plain_frames.rs) does not draw.
#[cfg(test)]
pub(super) fn name_tags(scene: &Scene, camera: &Camera, request: &ViewRequest) -> Vec<(String, crate::scene::guis::TagPart, f32)> {
	plan(scene, camera, request).iter().filter_map(|draw| draw.tag.map(|(_, part)| (scene.guis[draw.gui].path.clone(), part, draw.fading.as_ref().map_or(1.0 - draw.params[2], |(opacity, _)| *opacity)))).collect()
}

/// The GUI draws of a view, uploaded: each one's texture and vertex range.
pub(super) struct ViewGuis {
	buffer: Option<wgpu::Buffer>,
	pub draws: Vec<ViewGui>,
}

/// What a GUI draws over one of its framed ViewportFrames, images or shapes (group 1; none: nothing), its picture (group 2), and
/// their quad.
type GuiLayer = (Option<Arc<GuiTexture>>, wgpu::BindGroup, std::ops::Range<u32>);

pub(super) struct ViewGui {
	texture: Arc<GuiTexture>,
	/// Its window's world as this view sees it (group 2), if it is one.
	window: Option<wgpu::BindGroup>,
	/// Its framed ViewportFrames, images and shapes, each drawn over the GUI's image in turn.
	layers: Vec<GuiLayer>,
	/// How many of the first layers are drawn before the GUI's image instead (scene::guis::Gui::under). What a client draws one after
	/// the other is capped one by one ([`gui.wgsl`'s `gui_in_scene`]): under a Brightness past the cap a panel mixed with its letters
	/// before it lets their edges glow (scene board world-text brightness-5: 62 of 255 at an edge a client shows at 34).
	under: usize,
	vertices: std::ops::Range<u32>,
	pub center: Vec3,
	pub sort_offset: f32,
	pub overlay: bool,
	pub screen: Option<i32>,
}

/// A window's world drawn by a view's camera (scene::guis::Viewport): the texture and its opaque share
/// (given back once the view is drawn), and the frame's rect on the canvas and its tint.
pub(super) struct Window {
	pub texture: wgpu::Texture,
	view: wgpu::TextureView,
	pub share: Option<wgpu::Texture>,
	share_view: Option<wgpu::TextureView>,
	rect: [f32; 4],
	tint: [f32; 4],
	/// Its corners' radius in canvas fractions (scene::guis::Viewport::corner).
	corner: [f32; 2],
}

/// A framed ViewportFrame's picture, drawn by its own camera (given back once the view is drawn), and
/// which of its draw's framed ViewportFrames it is.
pub(super) struct Picture {
	pub texture: Option<wgpu::Texture>,
	view: wgpu::TextureView,
	framed: usize,
	/// An image's own texture (scene::guis::Pictured), which stays loaded.
	image: Option<Arc<super::resources::GpuTexture>>,
}

/// The worlds a GUI draw shows: its window's, and its framed ViewportFrames' pictures.
#[derive(Default)]
pub(super) struct Worlds {
	pub window: Option<Window>,
	pub pictures: Vec<Picture>,
}

/// Live local-file snapshots carried with a GUI request.
pub(super) type GuiSnaps = Arc<[(PathBuf, Option<r_object_assets::FileSnapshot>)]>;

/// GUI images a lookup or an r-interface call is about: each one's key, its GUI, the content drawn (the GUI's
/// own, or what draws over one of its framed ViewportFrames), and the local-file snapshots captured
/// when `key` was built.
pub(super) type Members<'a> = Vec<(GuiKey, &'a Gui, &'a Arc<Vec<u8>>, &'a GuiSnaps)>;

/// The GUI images `draws` of `scene` need ([`GuiDraw::keys`]).
fn wanted<'a>(scene: &'a Scene, draws: &[&'a GuiDraw]) -> Members<'a> {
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
fn snaps_still_unchanged(snaps: &[(PathBuf, Option<r_object_assets::FileSnapshot>)]) -> bool {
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

fn mark_used(file: &std::path::Path) {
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
fn images_folder(revision: &str) -> String {
	format!("{revision}-{}", &env!("R_OBJECT_GUI_CODE")[..8])
}

/// A GUI image kept as `name` in `folder` elsewhere: the content store's, else another state dir's that
/// used it, taken whole (a `.gui` file this build reads, all its bytes there) and made this state dir's
/// too at `own` (hard-linked), and the store's.
fn kept_elsewhere(folder: &str, name: &str, own: &std::path::Path) -> Option<GuiImage> {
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
fn publish(folder: &str, file: &std::path::Path) {
	if let Some(root) = crate::output::store_dir()
		&& let Some(name) = file.file_name()
		&& r_object_assets::store::link(file, &root.join("guis").join(folder).join(name)).is_ok()
	{
		r_object_assets::store::maybe_prune(&root);
	}
}

fn prune_disk_cache(directory: &std::path::Path) {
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
fn world_kind(gui: &Gui) -> Option<&'static str> {
	match gui.kind {
		GuiKind::Billboard(_) => Some("BillboardGui"),
		GuiKind::Surface(_) => Some("SurfaceGui"),
		_ => None,
	}
}

/// What one r-interface call draws its whole atlas at: the scale and the glyph scale, if any ([`GuiKey::drawn_at`]).
type BatchScales = (f32, Option<f32>);

/// A GUI image of a frame: the frame, its key, the GUI, its content and its snaps.
type FrameImage<'a> = (usize, GuiKey, &'a Gui, &'a Arc<Vec<u8>>, &'a GuiSnaps);

/// r-interface's batches for GUI images (frame, key, GUI, content) in frame order, made frame by frame as each
/// frame alone would make them: one scale and glyph scale each (a call takes one of each for its whole
/// atlas), at most BATCH_PIXELS of content, an image into the first of its frame's batches it fits
/// (scales, members, device pixels). A GUI's images (its own and what draws over its framed
/// ViewportFrames, nearly the same content) go into one batch while they fit twice that: an r-interface call that
/// finds no warm VM waiting runs in a new one, ~1 s, far more than drawing the second image (an emote's
/// portrait, two images of 2.1 M pixels a frame: a 3 s clip made 63 more calls, 14 -> 65 s). `fits`: the images drawn with
/// another fit than their key's.
fn frame_batches<'a>(guis: Vec<FrameImage<'a>>, fits: &HashMap<GuiKey, Fit>) -> Vec<(BatchScales, Members<'a>, u64)> {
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

pub(super) type ResolvedGuis = (GuiTextures, Vec<String>, HashMap<GuiKey, String>);

/// Only a picture travels between frames. The view always plans the visible
/// quads, their corners, clipping, sort order and ViewportFrames anew.
#[derive(Default)]
pub(super) struct WindowGuis {
	pending: Option<std::sync::mpsc::Receiver<ResolvedGuis>>,
	displays: HashMap<Display, DisplayState>,
	/// Images the GPU cache does not keep (one drawn without some of its fonts),
	/// held while a view still asks for them: drawn anew for every frame, a
	/// window would never be done with them, and a ScreenGui would flicker.
	unkept: GuiTextures,
}

// Paths need not be unique. Count equal names in scene order, before culling.
// Keep views separate and never carry overflowing pixels into a clipped canvas.
#[derive(PartialEq, Eq, Hash)]
struct Display {
	path: String,
	ordinal: usize,
	view: usize,
	surface: bool,
	clips: bool,
}

#[derive(Default)]
struct DisplayState {
	picture: Option<Moment>,
	request: Option<Moment>,
	/// Its last update could not be drawn.
	failed: bool,
}

/// One moment of a display: its image and what it draws over each framed
/// ViewportFrame. They change together, so they are shown together. The worlds
/// in the frames are always the current ones.
struct Moment {
	key: GuiKey,
	/// By the frame's index in the GUI's viewports.
	overs: Vec<(usize, Option<GuiKey>)>,
	/// The frames of the GUI's viewports then, by index: what its image numbers so (scene::guis::VIEWPORT_ATTRIBUTE).
	frames: Vec<rbx_dom_weak::types::Ref>,
	textures: Vec<(GuiKey, Arc<GuiTexture>)>,
	sampled: Instant,
}

impl Moment {
	fn of(draw: &GuiDraw, gui: &Gui, sampled: Instant) -> Self {
		let frames = gui.viewports.iter().map(|viewport| viewport.frame).collect();
		Self { key: draw.key, overs: draw.framed.iter().map(|framed| (framed.viewport, framed.over)).collect(), frames, textures: Vec::new(), sampled }
	}

	/// Takes its images out of `found`; whether its own is there. What draws
	/// over a frame can be missing only where drawing it failed.
	fn fill(&mut self, found: &GuiTextures) -> bool {
		let keys = std::iter::once(self.key).chain(self.overs.iter().filter_map(|(_, over)| *over));
		self.textures = keys.filter_map(|key| Some((key, found.get(&key)?.clone()))).collect();
		found.contains_key(&self.key)
	}

	/// `draw` with these images: on today's quad, over today's worlds. Every
	/// frame's world stays in view: one the picture does not know yet has nothing
	/// drawn over it until the next. Each frame is known by itself, not its
	/// place: the picture's own frames' worlds lie where it drew their
	/// backgrounds, whatever frames came or went since.
	fn put_on(&self, draw: &mut GuiDraw, gui: &Gui, textures: &mut GuiTextures) {
		// A moving billboard can change resolution every frame. Map the
		// picture's margins onto today's canvas.
		if draw.key.extent() != self.key.extent() {
			draw.corners = draw.corners_in(self.key.extent());
		}
		draw.key = self.key;
		draw.numbers = Some(gui.viewports.iter().map(|viewport| self.frames.iter().position(|frame| *frame == viewport.frame)).collect());
		for at in 0..draw.framed.len() {
			let number = draw.number(draw.framed[at].viewport);
			draw.framed[at].over = number.and_then(|number| self.overs.iter().find(|(viewport, _)| *viewport == number)).and_then(|(_, over)| *over);
		}
		textures.extend(self.textures.iter().cloned());
	}
}

// A display keeps its picture for as long as the next one loads. Never leave an
// old one up indefinitely if its update fails or the worker stops.
const MAX_PICTURE_AGE: Duration = Duration::from_secs(1);

impl WindowGuis {
	fn collect(&mut self) -> ResolvedGuis {
		use std::sync::mpsc::TryRecvError;
		let Some(pending) = &self.pending else { return Default::default() };
		let result = match pending.try_recv() {
			Ok(result) => result,
			Err(TryRecvError::Empty) => return Default::default(),
			Err(TryRecvError::Disconnected) => (HashMap::new(), vec!["GUI worker stopped".into()], HashMap::new()),
		};
		self.pending = None;
		for display in self.displays.values_mut() {
			// Publish even if the animation has already moved on. Requiring
			// the current hash here would starve a continuously changing GUI.
			if let Some(mut picture) = display.request.take() {
				display.failed = !picture.fill(&result.0);
				if !display.failed {
					display.picture = Some(picture);
				}
			}
		}
		result
	}

	/// At most one batch per clip. While it runs there is no queue of
	/// intermediate animation frames. Its successor samples the latest scene.
	pub(super) fn resolve(&mut self, renderer: &Renderer, scene: &Scene, plans: &mut [Vec<GuiDraw>], loads: &super::streaming::Loads, now: Instant) -> ResolvedGuis {
		let (mut textures, mut warnings, failures) = self.collect();
		self.unkept.extend(textures.iter().filter(|(key, _)| renderer.gui_textures.get(key).is_none()).map(|(key, texture)| (*key, texture.clone())));
		let wanted: std::collections::HashSet<GuiKey> = plans.iter().flatten().flat_map(GuiDraw::keys).collect();
		self.unkept.retain(|key, _| wanted.contains(key));
		let mut next = HashMap::new();
		let mut counts = HashMap::new();
		let ordinals: Vec<_> = scene.guis.iter().map(|gui| {
			let count = counts.entry(gui.path.as_str()).or_insert(0);
			*count += 1;
			*count
		}).collect();
		let mut missing = Vec::new();
		let mut behind = 0;
		let mut oldest = Duration::ZERO;
		let mut reused = 0;
		let mut shown = Vec::new();
		for (view, draw) in plans.iter_mut().enumerate().flat_map(|(view, draws)| draws.iter_mut().map(move |draw| (view, draw))) {
			let gui = &scene.guis[draw.gui];
			let mut cold = false;
			for key in draw.keys() {
				if let std::collections::hash_map::Entry::Vacant(entry) = textures.entry(key) {
					if let Some(texture) = renderer.gui_textures.get(&key).or_else(|| self.unkept.get(&key).cloned()) {
						entry.insert(texture);
					} else {
						cold = true;
					}
				}
			}
			if cold {
				behind += 1;
				if self.pending.is_none() {
					missing.push(draw.clone());
				}
			}
			let there = |key: &GuiKey| textures.contains_key(key) || failures.contains_key(key);
			shown.push(draw.keys().all(|key| there(&key)));
			if world_kind(gui).is_none() {
				continue;
			}
			let id = Display {
				path: gui.path.clone(),
				ordinal: ordinals[draw.gui],
				view,
				surface: matches!(gui.kind, GuiKind::Surface(_)),
				clips: draw.key.clips,
			};
			let display = next.entry(id).or_insert_with_key(|id| self.displays.remove(id).unwrap_or_default());
			if !cold {
				let mut picture = Moment::of(draw, gui, now);
				if picture.fill(&textures) {
					display.picture = Some(picture);
				}
				display.request = None;
				display.failed = false;
			} else {
				if self.pending.is_none() {
					display.request = Some(Moment::of(draw, gui, now));
				}
				if let Some(picture) = &display.picture {
					let age = now.duration_since(picture.sampled);
					if !display.failed || age <= MAX_PICTURE_AGE {
						reused += 1;
						oldest = oldest.max(age);
						// Two displays asking for the same new content may
						// have different previous pictures. Keep their real keys.
						picture.put_on(draw, gui, &mut textures);
						*shown.last_mut().expect("pushed above") = true;
					} else {
						display.picture = None;
					}
				}
			}
		}
		self.displays = next;
		if behind != 0 {
			// A cold display is not a failed draw. Leave it out of the
			// geometry and fault report until it has an image or an error.
			let mut shown = shown.into_iter();
			for draws in plans {
				draws.retain(|_| shown.next().expect("one for each draw"));
			}
			loads.defer_capture();
		}
		if !missing.is_empty() {
			let worker = renderer.with_assets(renderer.assets.clone());
			let mut guis = Scene { play: scene.play, ..Scene::default() };
			for draw in &mut missing {
				guis.guis.push(scene.guis[draw.gui].clone());
				draw.gui = guis.guis.len() - 1;
			}
			let (send, receive) = std::sync::mpsc::sync_channel(1);
			let run = move || {
				let draws: Vec<_> = missing.iter().collect();
				let mut warnings = Vec::new();
				let mut failures = HashMap::new();
				let textures = worker.gui_textures_reported(&guis, &draws, &mut warnings, &mut failures);
				let _ = send.send((textures, warnings, failures));
			};
			if let Err(error) = super::spawn_gui_work(run) {
				warnings.push(format!("GUI worker: {error}"));
			}
			self.pending = Some(receive);
		}
		if std::env::var_os("R_OBJECT_PROFILE").is_some() {
			eprintln!("profile: GUIs window {behind} updating, {reused} previous, {:.2} ms oldest picture", oldest.as_secs_f64() * 1000.0);
		}
		(textures, warnings, failures)
	}
}

/// One cell to premultiply out of an atlas: its key and fit, pixel size, and top-left origin in the atlas.
type AtlasCellSpec<'a> = ((&'a GuiKey, Fit), (u32, u32), [u32; 2]);

/// Cells grouped by their source atlas texture, keeping each cell's original output index.
type AtlasCellGroup<'a> = (&'a wgpu::Texture, Vec<(usize, AtlasCellSpec<'a>)>);

/// What a frame's GUIs need, found before it draws: the textures the GPU cache already holds (kept
/// here, so the cache may let them go meanwhile) and the images, from disk or r-interface, to upload when it
/// draws, each marked whether the GPU cache keeps it (an image other frames draw too); and what went
/// wrong finding them.
#[derive(Default)]
pub struct FrameGuis {
	textures: GuiTextures,
	images: Vec<(GuiKey, Arc<GuiImage>, bool)>,
	skipped: HashMap<GuiKey, String>,
	pub warnings: Vec<String>,
}

impl Renderer {
	/// A GUI's texture, its levels copied by `encoder` from `staged` (its decompressed bytes at `base`):
	/// one a frame gave back when `recycle` (a frame's own image's, given back in turn).
	fn staged_gui(&self, key: &GuiKey, image: &GuiImage, staged: &wgpu::Buffer, base: u64, encoder: &mut wgpu::CommandEncoder, recycle: Option<&Arc<GuiUploads>>) -> Result<GuiTexture> {
		let (width, height) = (image.width, image.height);
		let max_dimension = self.gpu.device.limits().max_texture_dimension_2d;
		if width > max_dimension || height > max_dimension {
			return Err(anyhow::anyhow!("gui: texture size {width}x{height} unsupported"));
		}
		let reused = recycle.and_then(|uploads| uploads.take(width, height, image.levels));
		let raw = match &reused {
			Some((texture, _, _)) => texture.clone(),
			None => self.gpu.device.create_texture(&wgpu::TextureDescriptor {
				label: Some("gui"),
				size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
				mip_level_count: image.levels,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format: wgpu::TextureFormat::Rgba8Unorm,
				usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
				view_formats: &[],
			}),
		};
		let (layout, size) = GuiImage::layout(width, height, image.levels);
		for (level, (w, h, row, offset)) in layout.into_iter().enumerate() {
			encoder.copy_buffer_to_texture(
				wgpu::TexelCopyBufferInfo { buffer: staged, layout: wgpu::TexelCopyBufferLayout { offset: base + offset, bytes_per_row: Some(row), rows_per_image: Some(h) } },
				wgpu::TexelCopyTextureInfo { texture: &raw, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
				wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
			);
		}
		// what its levels hold, rows unpadded
		let bytes = (0..image.levels).map(|level| ((width >> level).max(1) as u64) * ((height >> level).max(1) as u64) * 4).sum::<u64>().min(size);
		let (texture, group) = match reused {
			Some((_, view, group)) => (GpuTexture::whole(raw, view, width, height, [true, false, false], bytes), group),
			None => {
				let view = raw.create_view(&wgpu::TextureViewDescriptor::default());
				let texture = GpuTexture::whole(raw, view, width, height, [true, false, false], bytes);
				let group = self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
					label: Some("gui"),
					layout: &self.guis.layout,
					entries: &[
						wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture.view()) },
						wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.guis.sampler) },
					],
				});
				(texture, group)
			}
		};
		let fit = image.fit.unwrap_or_else(|| key.fit());
		Ok(GuiTexture { texture, group, uv: texture_uv(key, &fit, image.image_size()), fit, recycle: recycle.cloned(), frames: image.frames.clone(), letters: image.letters.clone() })
	}

	/// Encodes premultiply passes directly from `atlas` into one [`GuiTexture`] per `(key, (w, h), origin)` cell
	/// (shaders/gui_premultiply.wgsl: bit for bit what [`GuiImage::from_rgba`] makes of r-interface's pixels read back),
	/// with no intermediate full-atlas texture allocation or cell-copy pass.
	fn encode_atlas_cells(&self, encoder: &mut wgpu::CommandEncoder, atlas: &wgpu::Texture, cells: &[AtlasCellSpec<'_>]) -> Result<Vec<GuiTexture>> {
		if cells.is_empty() {
			return Ok(Vec::new());
		}
		let device = &self.gpu.device;
		let max_dimension = device.limits().max_texture_dimension_2d;
		let (atlas_w, atlas_h) = (atlas.width(), atlas.height());
		for &(_, (width, height), at) in cells {
			anyhow::ensure!(width > 0 && height > 0 && width <= max_dimension && height <= max_dimension, "gui: texture size {width}x{height} unsupported");
			anyhow::ensure!(
				u64::from(at[0]) + u64::from(width) <= u64::from(atlas_w)
					&& u64::from(at[1]) + u64::from(height) <= u64::from(atlas_h)
					&& at[0] <= i32::MAX as u32
					&& at[1] <= i32::MAX as u32,
				"a GUI's {width}x{height} at {at:?} outside its {atlas_w}x{atlas_h} atlas"
			);
		}
		let stride = device.limits().min_uniform_buffer_offset_alignment.max(16) as usize;
		let (layout, pipeline, zero_origin) = self.guis.premultiply();
		let single_zero = cells.len() == 1 && cells[0].2 == [0, 0];
		let premul_group_of = |origins: &wgpu::Buffer| {
			let atlas_view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
			device.create_bind_group(&wgpu::BindGroupDescriptor {
				label: Some("gui premultiply"),
				layout,
				entries: &[
					wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&atlas_view) },
					wgpu::BindGroupEntry {
						binding: 1,
						resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
							buffer: origins,
							offset: 0,
							size: std::num::NonZeroU64::new(16),
						}),
					},
				],
			})
		};
		let premul_group = if single_zero {
			let mut cached = self.gui_uploads.premul_atlas.lock();
			if let Some((cached_atlas, group)) = cached.as_ref()
				&& cached_atlas == atlas
			{
				group.clone()
			} else {
				let group = premul_group_of(zero_origin);
				*cached = Some((atlas.clone(), group.clone()));
				group
			}
		} else {
			let mut uniforms = vec![0u8; cells.len() * stride];
			for (index, &(_, _, at)) in cells.iter().enumerate() {
				let data: [i32; 4] = [at[0] as i32, at[1] as i32, 0, 0];
				uniforms[index * stride..index * stride + 16].copy_from_slice(bytemuck::bytes_of(&data));
			}
			let uniform_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
				label: Some("gui premultiply cells"),
				contents: &uniforms,
				usage: wgpu::BufferUsages::UNIFORM,
			});
			premul_group_of(&uniform_buf)
		};
		let mut made = Vec::with_capacity(cells.len());
		for (index, &((key, fit), (width, height), _)) in cells.iter().enumerate() {
			let (raw, view, group) = match self.gui_uploads.take_render_target(width, height) {
				Some((raw, view, group)) => (raw, view, group),
				None => {
					let raw = device.create_texture(&wgpu::TextureDescriptor {
						label: Some("gui"),
						size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
						mip_level_count: 1,
						sample_count: 1,
						dimension: wgpu::TextureDimension::D2,
						format: wgpu::TextureFormat::Rgba8Unorm,
						usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
						view_formats: &[],
					});
					let view = raw.create_view(&wgpu::TextureViewDescriptor::default());
					let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
						label: Some("gui"),
						layout: &self.guis.layout,
						entries: &[
							wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
							wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.guis.sampler) },
						],
					});
					(raw, view, group)
				}
			};
			{
				let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
					label: Some("gui premultiply"),
					color_attachments: &[Some(wgpu::RenderPassColorAttachment {
						view: &view,
						depth_slice: None,
						resolve_target: None,
						ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
					})],
					depth_stencil_attachment: None,
					timestamp_writes: None,
					occlusion_query_set: None,
				});
				pass.set_pipeline(pipeline);
				pass.set_bind_group(0, &premul_group, &[if single_zero { 0 } else { (index * stride) as u32 }]);
				pass.draw(0..3, 0..1);
			}
			let texture = GpuTexture::whole(raw, view, width, height, [true, false, false], u64::from(width) * u64::from(height) * 4);
			// (where r-interface laid out its frames: said with its atlas's report, r_interface::render)
			made.push(GuiTexture { texture, group, uv: texture_uv(key, &fit, (width, height)), fit, recycle: Some(self.gui_uploads.clone()), frames: None, letters: None });
		}
		Ok(made)
	}

	/// One [`GuiTexture`] per cell of an atlas, in one queue submission.
	#[cfg(test)]
	fn gui_textures_from_atlas(&self, atlas: &wgpu::Texture, cells: &[AtlasCellSpec<'_>]) -> Result<Vec<GuiTexture>> {
		let mut encoder = self.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("gui premultiply") });
		let made = self.encode_atlas_cells(&mut encoder, atlas, cells)?;
		self.gpu.submit([encoder.finish()]);
		Ok(made)
	}

	/// The GUI textures of images an in-process r-interface left on the GPU ([`r_interface::AtlasCell`]), in their order: each cell
	/// premultiplied directly from its atlas into a texture of its own (shaders/gui_premultiply.wgsl: bit for bit what
	/// [`GuiImage::from_rgba`] makes of its pixels read back), in one submission; nothing comes back to the CPU.
	fn gui_textures_on_gpu<'a>(&self, drawn: impl IntoIterator<Item = ((&'a GuiKey, Fit), &'a r_interface::Image)>) -> Result<Vec<GuiTexture>> {
		let items: Vec<((&'a GuiKey, Fit), &'a r_interface::Image)> = drawn.into_iter().collect();
		if items.is_empty() {
			return Ok(Vec::new());
		}
		// Group cells by their source atlas while preserving the input order in the output.
		let mut groups: Vec<AtlasCellGroup<'a>> = Vec::new();
		for (index, &(key, image)) in items.iter().enumerate() {
			let cell = image.texture.as_ref().ok_or_else(|| anyhow::anyhow!("a GUI image not on the GPU"))?;
			let source = cell.atlas.as_ref();
			let entry = (index, (key, (image.width, image.height), cell.at));
			match groups.iter_mut().find(|(atlas, _)| std::ptr::eq(*atlas, source)) {
				Some((_, list)) => list.push(entry),
				None => groups.push((source, vec![entry])),
			}
		}
		let mut encoder = self.gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("gui premultiply") });
		let mut slots: Vec<Option<GuiTexture>> = (0..items.len()).map(|_| None).collect();
		for (atlas, list) in groups {
			let spec: Vec<AtlasCellSpec<'_>> = list.iter().map(|&(_, cell)| cell).collect();
			let made = self.encode_atlas_cells(&mut encoder, atlas, &spec)?;
			for ((index, _), mut texture) in list.into_iter().zip(made) {
				texture.frames = items[index].1.frames.clone();
				slots[index] = Some(texture);
			}
		}
		self.gpu.submit([encoder.finish()]);
		Ok(slots.into_iter().map(|slot| slot.expect("every cell populated")).collect())
	}

	/// What the GUIs of `frames` (each frame's GUIs in its draws' order) draw with: the textures the GPU
	/// cache holds, else their images from disk (read on every core), else drawn by r-interface. r-interface's batches
	/// are made frame by frame as each frame alone would have made them (one scale each, at most
	/// BATCH_PIXELS; a GUI with the first frame that needs it), so an image comes out of the same atlas
	/// as when every frame asked for its own: r-interface draws a GUI a little differently by what shares its
	/// atlas (render::r_interface). The batches of all the frames are drawn R_INTERFACE_WORKERS at a time, each written
	/// to disk and mip-mapped as it arrives. Roblox's own GUI is drawn in runs of its states, a `clip`'s frames to come with
	/// those missed. An r-interface program is started in `folder` ([`Scene::folder`]). Problems go into `warnings`.
	fn resolve_guis(&self, frames: &[Members], folder: Option<&std::path::Path>, mut clip: Option<&mut ClipGuis>, warnings: &mut Vec<String>, skipped: &mut HashMap<GuiKey, String>) -> (GuiTextures, HashMap<GuiKey, (Arc<GuiImage>, bool)>) {
		let mut textures = HashMap::new();
		let mut images: HashMap<GuiKey, (Arc<GuiImage>, bool)> = HashMap::new();
		let mut seen = std::collections::HashSet::new();
		// (frame, key, GUI, content, snaps) of what the GPU cache misses, in frame order
		let mut missing: Vec<FrameImage> = Vec::new();
		for (frame, members) in frames.iter().enumerate() {
			for &(key, gui, content, snaps) in members {
				if !seen.insert(key) {
					continue;
				}
				match self.gui_textures.get(&key) {
					Some(texture) => {
						textures.insert(key, texture);
					}
					None => match gui.solid.filter(|_| key.inset().is_none() && Arc::ptr_eq(content, &gui.content)) {
						Some(rgba) => {
							if let Ok(mut image) = GuiImage::from_rgba(1, 1, rgba.to_vec()) {
								// (drawn without r-interface: no layout object in it, its frames where they place themselves)
								image.fit = Some(key.fit_reaching(viewport_reach(gui, &key, None))).filter(|fit| *fit != key.fit());
								images.insert(key, (Arc::new(image), true));
							} else {
								missing.push((frame, key, gui, content, snaps));
							}
						}
						None => match clip.as_ref().and_then(|clip| clip.ahead.get(&key)) {
							Some(image) => {
								images.insert(key, (image.clone(), true));
							}
							None => missing.push((frame, key, gui, content, snaps)),
						},
					},
				}
			}
		}
		if missing.is_empty() {
			return (textures, images);
		}
		let r_interface = match r_interface::locate_from(folder) {
			Ok(Some(r_interface)) => r_interface,
			Ok(None) => {
				warnings.push(format!("{} GUIs not drawn: {R_INTERFACE_NOT_FOUND}", missing.len()));
				for (_, key, ..) in &missing {
					skipped.insert(*key, R_INTERFACE_NOT_FOUND.into());
				}
				return (textures, images);
			}
			Err(problem) => {
				warnings.push(format!("GUIs not drawn: {problem}"));
				for (_, key, ..) in &missing {
					skipped.insert(*key, problem.clone());
				}
				return (textures, images);
			}
		};
		let profile = std::env::var_os("R_OBJECT_PROFILE").is_some();
		let started = Instant::now();
		// drawn before, by this or another process, with this r-interface: on disk (marked used, the cache
		// drops the least recently used); not while r-interface is between builds (no fingerprint to file
		// them under)
		let revision = r_interface::revision(&r_interface);
		let folder = images_folder(&revision);
		let guis_dir = crate::output::state_dir().join("guis");
		let directory = guis_dir.join(&folder);
		// (an in-process r-interface's GUIs drawn in memory stay on the GPU: none of them is ever on disk; Roblox's own GUI's and
		// those with local files still go through it)
		let in_memory = r_interface::drawn_in_memory();
		let mut left = if in_memory && missing.iter().all(|(_, _, gui, _, snaps)| snaps.is_empty() && !matches!(gui.kind, GuiKind::Chrome(_))) {
			missing
		} else {
			let from_disk: Vec<Option<GuiImage>> = missing
				.par_iter()
				.map(|(_, key, gui, _, snaps)| {
					if revision == UNBUILT || (in_memory && snaps.is_empty() && !matches!(gui.kind, GuiKind::Chrome(_))) {
						return None;
					}
					let file = directory.join(key.file_name());
					if let Some(image) = std::fs::read(&file).ok().and_then(|bytes| GuiImage::from_file(&bytes)) {
						mark_used(&file);
						return Some(image);
					}
					kept_elsewhere(&folder, &key.file_name(), &file)
				})
				.collect();
			let mut left = Vec::new();
			for ((frame, key, gui, content, snaps), image) in missing.into_iter().zip(from_disk) {
				match image {
					Some(image) => {
						images.insert(key, (Arc::new(image), true));
					}
					None => left.push((frame, key, gui, content, snaps)),
				}
			}
			left
		};
		if profile && !images.is_empty() {
			eprintln!("profile: {} GUI images from disk {:.1} ms", images.len(), started.elapsed().as_secs_f64() * 1000.0);
		}
		// recent failures are not tried again
		{
			let mut failures = self.gui_failures.keys.lock();
			failures.retain(|_, (when, _)| when.elapsed() < FAILURE_TTL);
			left.retain(|(_, key, gui, _, _)| match failures.get(key) {
				Some((_, reason)) => {
					warnings.push(format!("{}: not drawn ({reason})", gui.path));
					skipped.insert(*key, format!("r-interface failed: {reason}"));
					false
				}
				None => true,
			});
		}
		if left.is_empty() {
			return (textures, images);
		}
		let r_interface_start = Instant::now();
		let (chromes, left): (Vec<_>, Vec<_>) = left.into_iter().partition(|(_, _, gui, ..)| matches!(gui.kind, GuiKind::Chrome(_)));
		let missing: std::collections::HashSet<GuiKey> = chromes.iter().map(|&(_, key, ..)| key).collect();
		// (a GUI that needed more room than its margins when last drawn starts with it)
		let guesses: HashMap<GuiKey, Fit> = left.iter().map(|(_, key, gui, ..)| (*key, self.gui_reaches.guess(gui, key))).filter(|(key, fit)| *fit != key.fit()).collect();
		let batches = frame_batches(left, &guesses);
		let offline = self.assets.offline();
		let finished: Mutex<Vec<(GuiKey, GuiImage, bool)>> = Mutex::new(Vec::new());
		// (an in-process r-interface's, made on the GPU)
		let finished_on_gpu: Mutex<Vec<(GuiKey, GuiTexture, bool)>> = Mutex::new(Vec::new());
		let problems: Mutex<Vec<String>> = Mutex::new(Vec::new());
		let key_errors: Mutex<Vec<(GuiKey, String)>> = Mutex::new(Vec::new());
		let failed = |key: GuiKey, gui: &Gui, snaps: &[(PathBuf, Option<r_object_assets::FileSnapshot>)], error: &anyhow::Error| {
			let reason = format!("{error:#}");
			problems.lock().push(format!("{}: not drawn ({reason})", gui.path));
			key_errors.lock().push((key, format!("r-interface failed: {reason}")));
			if !self.assets.is_offline_view() && snaps_still_unchanged(snaps) {
				self.gui_failures.keys.lock().insert(key, (Instant::now(), reason));
			}
		};
		// (a clip whose frames miss Roblox's own GUI has the frames to come drawn with it)
		let ahead = clip.as_deref_mut().filter(|_| !missing.is_empty()).map(|clip| ahead(frames, clip.look())).unwrap_or_default();
		// Roblox's own GUI's runs, for what this r-interface shows when (found once for its build)
		let plan = || match r_interface::chrome_timing(&r_interface, &directory, offline) {
			Ok(Some(timing)) => {
				let states = states(frames, &ahead, &missing, |key| self.gui_textures.get(key).is_some() || (revision != UNBUILT && directory.join(key.file_name()).is_file()));
				(jobs(states, timing), timing)
			}
			// (an r-interface without it: the picture is as without)
			Ok(None) => {
				let reason = r_interface::old_r_interface_chrome(&r_interface);
				key_errors.lock().extend(missing.iter().map(|key| (*key, reason.clone())));
				problems.lock().push(reason);
				Default::default()
			}
			Err(error) => {
				for (_, key, gui, _, snaps) in &chromes {
					failed(*key, gui, snaps, &error);
				}
				Default::default()
			}
		};
		let planned: std::sync::OnceLock<(Vec<ChromeJob>, crate::scene::chrome::Timing)> = std::sync::OnceLock::new();
		let next = [(); 2].map(|_| std::sync::atomic::AtomicUsize::new(0));
		let room = clip.as_deref().map(|clip| &clip.room);
		// images as r-interface drew them, made ready for the GPU and written to the disk cache on every core (an image whose local
		// inputs moved between key-stamp and read is drawn once without writing to disk, store, or the GPU cache); those of
		// Roblox's own GUI while the clip has room for them there
		let finish = |drawn: Vec<(GuiKey, Fit, &Gui, r_interface::Image)>, mut found: Vec<String>, chrome: bool| {
			let finishing = Instant::now();
			// an in-process r-interface's images left on the GPU become textures there (kept on disk by no other process)
			let (on_gpu, drawn): (Vec<_>, Vec<_>) = drawn.into_iter().partition(|(.., piece)| piece.texture.is_some());
			if !on_gpu.is_empty() {
				match self.gui_textures_on_gpu(on_gpu.iter().map(|(key, fit, _, piece)| ((key, *fit), piece))) {
					Ok(textures) => finished_on_gpu.lock().extend(on_gpu.iter().zip(textures).map(|((key, .., piece), texture)| (*key, texture, piece.stable))),
					Err(error) => {
						for (key, _, gui, _) in &on_gpu {
							problems.lock().push(format!("{}: making its GUI texture: {error:#}", gui.path));
							key_errors.lock().push((*key, format!("texture on the GPU failed: {error:#}")));
						}
					}
				}
			}
			let (made_ns, written_ns) = (std::sync::atomic::AtomicU64::new(0), std::sync::atomic::AtomicU64::new(0));
			let count = drawn.len();
			// r-interface may have rebuilt itself for these: its images go with its new build's (a folder that may not be there yet)
			let revision = r_interface::revision(&r_interface);
			let directory = guis_dir.join(images_folder(&revision));
			if !drawn.is_empty() && let Err(error) = std::fs::create_dir_all(&directory) {
				found.push(format!("caching GUI textures in {}: {error}", directory.display()));
			}
			let done: Vec<(GuiKey, GuiImage, bool, Option<String>)> = drawn
				.into_par_iter()
				.filter_map(|(key, fit, gui, piece)| {
					let stable = piece.stable;
					let making = Instant::now();
					let (made, letters) = match piece.letters {
						Some(sheet) => (GuiImage::from_rgba(sheet.width, sheet.height, sheet.rgba), Some(Arc::new(sheet.letters))),
						None => (GuiImage::from_rgba(piece.width, piece.height, piece.rgba), None),
					};
					made_ns.fetch_add(making.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
					match made {
						Ok(mut image) => {
							image.fit = (fit != key.fit()).then_some(fit);
							image.frames = piece.frames;
							image.letters = letters;
							let writing = Instant::now();
							let file = directory.join(key.file_name());
							let bytes = image.file_bytes();
							let room = room.filter(|_| chrome).is_none_or(|room| room.take(bytes.len() as u64));
							let written = if !stable || !room || revision == UNBUILT { Ok(()) } else { crate::output::write_atomic(&file, &bytes).inspect(|_| publish(&images_folder(&revision), &file)) };
							written_ns.fetch_add(writing.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
							let problem = written.err().map(|error| format!("{}: caching its GUI texture: {error:#}", gui.path));
							Some((key, image, stable, problem))
						}
						Err(error) => {
							let reason = format!("texture encode failed: {error:#}");
							problems.lock().push(format!("{}: encoding its GUI texture: {error:#}", gui.path));
							key_errors.lock().push((key, reason));
							None
						}
					}
				})
				.collect();
			let mut finished = finished.lock();
			for (key, image, stable, problem) in done {
				found.extend(problem);
				finished.push((key, image, stable));
			}
			problems.lock().extend(found);
			if profile {
				let ms = |ns: &std::sync::atomic::AtomicU64| ns.load(std::sync::atomic::Ordering::Relaxed) as f64 / 1e6;
				eprintln!("profile: GUI finish of {count} images and {} on the GPU {:.1} ms (made {:.1}, kept on disk {:.1})", on_gpu.len(), finishing.elapsed().as_secs_f64() * 1000.0, ms(&made_ns), ms(&written_ns));
			}
		};
		let draw_chrome = |job: &ChromeJob, timing: crate::scene::chrome::Timing| {
			let chrome = |state: &ChromeState| match &state.gui.kind {
				GuiKind::Chrome(chrome) => (chrome.device.name(), chrome.drawn_by(timing)),
				_ => Default::default(),
			};
			if let Some((fixture, frames)) = &job.run {
				let first = &job.states[0].0;
				let wanted: Vec<u32> = job.states.iter().map(|(_, frame)| *frame).collect();
				let run = r_interface::ChromeRun { fixture: fixture.as_bytes(), canvas: first.key.canvas(), scale: first.key.scale(), device: chrome(first).0, frames: *frames, wanted: &wanted };
				match r_interface::render_chrome_run(&r_interface, &run, &directory, offline) {
					Ok((pieces, report)) => return finish(job.states.iter().zip(pieces).map(|((state, _), piece)| (state.key, state.key.fit(), state.gui, piece)).collect(), report.warnings, true),
					// each state by its own run then, as without runs
					Err(error) if profile => eprintln!("profile: r-interface chrome run failed ({error:#}): its states one by one"),
					Err(_) => {}
				}
			}
			for (state, _) in job.states.iter().filter(|(state, _)| state.wanted) {
				let (device, fixture) = chrome(state);
				let request = r_interface::Chrome { fixture: fixture.as_bytes(), canvas: state.key.canvas(), scale: state.key.scale(), device };
				match r_interface::render_chrome(&r_interface, &request, &directory, offline) {
					Ok((image, report)) => finish(vec![(state.key, state.key.fit(), state.gui, image)], report.warnings, true),
					Err(error) => failed(state.key, state.gui, &[], &error),
				}
			}
		};
		// images drawn, made ready for the GPU
		let keep = |images: Vec<(GuiKey, Fit, &Gui, r_interface::Image)>, warnings: Vec<String>| {
			if !images.is_empty() {
				finish(images, warnings, false);
			} else if !warnings.is_empty() {
				problems.lock().extend(warnings);
			}
		};
		// one atlas, kept; what reached past the room it had comes back, with the fit it needs and the image it has, unless
		// this is its `last` try
		let draw_one = |scales: BatchScales, members: &Members, fits: &HashMap<GuiKey, Fit>, last: bool| -> Result<HashMap<GuiKey, (Fit, r_interface::Image)>> {
			let mut short = HashMap::new();
			if profile {
				let line = format!("profile: GUI atlas of {}", members.iter().map(|(key, gui, ..)| format!("{} {:?} at {}", gui.path, key.canvas(), key.scale())).collect::<Vec<_>>().join(", "));
				eprintln!("{line}");
			}
			let drawn_with: Vec<Fit> = members.iter().map(|(key, ..)| fits.get(key).copied().unwrap_or_else(|| key.fit())).collect();
			let requests: Vec<r_interface::Request> = members
				.iter()
				.zip(&drawn_with)
				.map(|((key, gui, content, snaps), fit)| {
					let dom = (key.inset().is_none() && Arc::ptr_eq(content, &gui.content)).then(|| gui.dom.clone()).flatten();
					// (the GUI's own content numbers its frames; what draws over one numbers none)
					let frames = if Arc::ptr_eq(content, &gui.content) { gui.viewports.len() } else { 0 };
					r_interface::Request { content: laid_out(key, content), dom, canvas: key.canvas(), margins: fit.margins, z_index_behavior: gui.z_index_behavior, local_snaps: (*snaps).clone(), world: world_kind(gui), frames, letters: Arc::ptr_eq(content, &gui.content) && letters_apart(gui, key, fit) }
				})
				.collect();
			let (pieces, report) = r_interface::render(&r_interface, &requests, scales.0, scales.1, &directory, offline)?;
			let mut drawn = Vec::new();
			let reaches = report.reaches.into_iter().chain(std::iter::repeat(None));
			let laid = report.frames.into_iter().chain(std::iter::repeat(None));
			for (((((key, gui, ..), mut piece), fit), reach), frames) in members.iter().zip(pieces).zip(&drawn_with).zip(reaches).zip(laid) {
				// (where r-interface laid out its ViewportFrames goes with the image their backgrounds are in)
				piece.frames = frames.clone();
				// what its content needs: the key's own fit from an r-interface that does not say
				let wanted = reach.map_or_else(
					|| key.fit(),
					|reach| {
						let framed = viewport_reach(gui, key, frames.as_deref());
						let reach: [f32; 4] = std::array::from_fn(|side| reach[side].max(framed[side]));
						let wanted = key.fit_reaching(reach);
						self.gui_reaches.note(gui, wanted != key.fit(), reach);
						wanted
					},
				);
				match piece {
					piece if !last && !fit.holds(&wanted) => {
						short.insert(*key, (wanted, piece));
					}
					// (cut to what it needs: an image's size follows its content, not what was guessed)
					piece if fit.holds(&wanted) && *fit != wanted => drawn.push((*key, wanted, *gui, piece.cut(fit, &wanted, key.canvas()))),
					piece => drawn.push((*key, *fit, *gui, piece)),
				}
			}
			keep(drawn, report.warnings);
			Ok(short)
		};
		let draw_atlas = |(scales, members, _): &(BatchScales, Members, u64)| {
			// (a guess r-interface cannot draw is dropped: each GUI's own fit then)
			let guessed = members.iter().any(|(key, ..)| guesses.contains_key(key));
			let own = HashMap::new();
			let mut first = (&guesses, draw_one(*scales, members, &guesses, false).map(|short| vec![short]));
			if guessed && first.1.is_err() {
				members.iter().for_each(|(_, gui, ..)| self.gui_reaches.note(gui, false, [0.0; 4]));
				let batches = frame_batches(members.iter().map(|&(key, gui, content, snaps)| (0, key, gui, content, snaps)).collect(), &own);
				first = (&own, batches.iter().map(|(scales, members, _)| draw_one(*scales, members, &own, false)).collect());
			}
			let (had, short) = match first {
				(had, Ok(short)) => (had, short),
				(_, Err(error)) => {
					for (key, gui, _, snaps) in members {
						failed(*key, gui, snaps, &error);
					}
					return;
				}
			};
			let mut short: HashMap<GuiKey, (Fit, r_interface::Image)> = short.into_iter().flatten().collect();
			if short.is_empty() {
				return;
			}
			let again = members.iter().filter(|(key, ..)| short.contains_key(key)).map(|&(key, gui, content, snaps)| (0, key, gui, content, snaps)).collect();
			let wanted: HashMap<GuiKey, Fit> = short.iter().map(|(key, (fit, _))| (*key, *fit)).collect();
			for (scales, members, _) in frame_batches(again, &wanted) {
				// (one r-interface cannot draw so keeps the image it has, cut at its margins as before)
				if let Err(error) = draw_one(scales, &members, &wanted, true) {
					let paths = members.iter().map(|(_, gui, ..)| gui.path.as_str()).collect::<Vec<_>>().join(", ");
					members.iter().for_each(|(_, gui, ..)| self.gui_reaches.note(gui, false, [0.0; 4]));
					let first = members.iter().filter_map(|(key, gui, ..)| Some((*key, had.get(key).copied().unwrap_or_else(|| key.fit()), *gui, short.remove(key)?.1))).collect();
					keep(first, vec![format!("{paths}: content far past its GUI's canvas is cut ({error:#})")]);
				}
			}
		};
		let take = |from: usize| next[from].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
		let draw_chromes = || {
			while let Some((jobs, timing)) = planned.get()
				&& let Some(job) = jobs.get(take(0))
			{
				draw_chrome(job, *timing);
			}
		};
		// (one atlas and none of Roblox's own GUI, or an in-process r-interface whose GPU and engine caches
		// are thread-local on this thread: draw all batches on this thread so multi-atlas frames never spin up
		// cold scoped worker threads)
		if missing.is_empty() && (batches.len() == 1 || in_memory) {
			for batch in &batches {
				draw_atlas(batch);
			}
		} else {
			std::thread::scope(|scope| {
				let mut workers = R_INTERFACE_WORKERS;
				if !missing.is_empty() {
					workers -= 1;
					scope.spawn(|| {
						let jobs = planned.get_or_init(plan).0.len();
						for _ in 1..R_INTERFACE_WORKERS.min(jobs) {
							scope.spawn(draw_chromes);
						}
						draw_chromes();
					});
				}
				if in_memory {
					for batch in &batches {
						draw_atlas(batch);
					}
				} else {
					for _ in 0..workers.min(batches.len()) {
						scope.spawn(|| {
							while let Some(batch) = batches.get(take(1)) {
								draw_atlas(batch);
							}
						});
					}
				}
			});
		}
		let chromes = planned.into_inner().unwrap_or_default().0;
		let calls = chromes.len() + batches.len();
		// (what every call reports, such as an r-interface without an option, once)
		for problem in problems.into_inner() {
			if !warnings.contains(&problem) {
				warnings.push(problem);
			}
		}
		for (key, reason) in key_errors.into_inner() {
			skipped.entry(key).or_insert(reason);
		}
		let finished = finished.into_inner();
		let finished_on_gpu = finished_on_gpu.into_inner();
		let drawn = finished.len() + finished_on_gpu.len();
		let to_come: std::collections::HashSet<GuiKey> = chromes.iter().flat_map(|job| &job.states).map(|(state, _)| state.key).collect();
		if let Some(clip) = clip.as_deref_mut().filter(|_| !to_come.is_empty()) {
			clip.ahead.clear();
		}
		for (key, image, stable) in finished {
			let image = Arc::new(image);
			if let Some(clip) = clip.as_deref_mut().filter(|_| to_come.contains(&key)) {
				clip.ahead.insert(key, image.clone());
			}
			images.insert(key, (image, stable));
		}
		// (a stable one kept in the GPU cache, as an image uploaded is)
		for (key, texture, stable) in finished_on_gpu {
			self.keep_made_gui(key, texture, stable, &mut textures, warnings, skipped);
		}
		let pruning = Instant::now();
		if !in_memory {
			prune_disk_cache(&guis_dir.join(images_folder(&r_interface::revision(&r_interface))));
		}
		if profile {
			eprintln!("profile: GUI prune {:.1} ms", pruning.elapsed().as_secs_f64() * 1000.0);
			eprintln!("profile: {drawn} GUI images from r-interface in {calls} calls {:.1} ms", r_interface_start.elapsed().as_secs_f64() * 1000.0);
		}
		(textures, images)
	}

	/// Uploads GUI images, decoded on every core, adding their textures to `textures`: into the GPU
	/// cache those marked so (each once, however many renders ask for it), the rest for the render that
	/// asks alone.
	pub(super) fn upload_guis(&self, images: Vec<(GuiKey, Arc<GuiImage>, bool)>, textures: &mut GuiTextures, warnings: &mut Vec<String>, skipped: &mut HashMap<GuiKey, String>) {
		let mut wanted = Vec::new();
		for (key, image, cached) in images {
			match self.gui_textures.get(&key).filter(|_| cached) {
				Some(texture) => {
					textures.insert(key, texture);
				}
				None => wanted.push((key, image, cached)),
			}
		}
		if wanted.is_empty() {
			return;
		}
		// one staging buffer for them all, every image's pieces decompressed into their places on every
		// core; then one submission copies them into their textures
		let device = &self.gpu.device;
		let mut offsets = Vec::with_capacity(wanted.len());
		let mut total = 0u64;
		for (_, image, _) in &wanted {
			offsets.push(total);
			total += image.size().next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT);
		}
		// Fast path for tiny GUI textures (e.g. 1x1 synthetic solid fills): write straight via
		// queue.write_texture so they never stall waiting for the multi-megabyte staging buffer's
		// previous GPU fence or submit an extra empty command encoder.
		if total <= 65_536 {
			let max_dimension = device.limits().max_texture_dimension_2d;
			let mut made = Vec::with_capacity(wanted.len());
			for (key, image, cached) in wanted {
				let (width, height) = (image.width, image.height);
				if width > max_dimension || height > max_dimension {
					warnings.push(format!("GUI texture: gui: texture size {width}x{height} unsupported"));
					skipped.entry(key).or_insert_with(|| format!("texture upload failed: gui: texture size {width}x{height} unsupported"));
					continue;
				}
				let size = image.size() as usize;
				let mut bytes = vec![0u8; size];
				let mut ok = true;
				for (piece, start) in image.pieces() {
					let length = GUI_CHUNK.min(size - start);
					if let Err(error) = GuiImage::unpack(piece, &mut bytes[start..start + length]) {
						warnings.push(format!("GUI texture: {error:#}"));
						skipped.entry(key).or_insert_with(|| format!("texture upload failed: {error:#}"));
						ok = false;
						break;
					}
				}
				if !ok {
					continue;
				}
				let recycle = (!cached).then_some(&self.gui_uploads);
				let reused = recycle.and_then(|uploads| uploads.take(width, height, image.levels));
				let raw = match &reused {
					Some((texture, _, _)) => texture.clone(),
					None => device.create_texture(&wgpu::TextureDescriptor {
						label: Some("gui"),
						size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
						mip_level_count: image.levels,
						sample_count: 1,
						dimension: wgpu::TextureDimension::D2,
						format: wgpu::TextureFormat::Rgba8Unorm,
						usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
						view_formats: &[],
					}),
				};
				let (layout, layout_size) = GuiImage::layout(width, height, image.levels);
				for (level, (w, h, row, offset)) in layout.into_iter().enumerate() {
					let start = offset as usize;
					let end = (start + row as usize * h as usize).min(bytes.len());
					self.gpu.write_texture(
						wgpu::TexelCopyTextureInfo { texture: &raw, mip_level: level as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
						&bytes[start..end],
						wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
						wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
					);
				}
				let tex_bytes = (0..image.levels).map(|level| ((width >> level).max(1) as u64) * ((height >> level).max(1) as u64) * 4).sum::<u64>().min(layout_size);
				let (texture, group) = match reused {
					Some((_, view, group)) => (GpuTexture::whole(raw, view, width, height, [true, false, false], tex_bytes), group),
					None => {
						let view = raw.create_view(&wgpu::TextureViewDescriptor::default());
						let texture = GpuTexture::whole(raw, view, width, height, [true, false, false], tex_bytes);
						let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
							label: Some("gui"),
							layout: &self.guis.layout,
							entries: &[
								wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture.view()) },
								wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.guis.sampler) },
							],
						});
						(texture, group)
					}
				};
				let fit = image.fit.unwrap_or_else(|| key.fit());
				made.push((key, cached, GuiTexture { texture, group, uv: texture_uv(&key, &fit, image.image_size()), fit, recycle: recycle.cloned(), frames: image.frames.clone(), letters: image.letters.clone() }));
			}
			for (key, cached, texture) in made {
				self.keep_made_gui(key, texture, cached, textures, warnings, skipped);
			}
			return;
		}
		// the next of the two staging buffers kept between frames, mapped again once its last copies are
		// done (made larger when this frame's images need more); another upload using them meanwhile
		// (two clips with GUIs) takes a buffer of its own
		let mut pair = self.gui_uploads.staging.try_lock();
		let mut slot_used = None;
		let staging = match pair.as_deref_mut() {
			Some(pair) => {
				let slot = pair.turn % pair.buffers.len();
				pair.turn = pair.turn.wrapping_add(1);
				slot_used = Some(slot);
				pair.used = Some(Instant::now());
				match pair.buffers[slot].take().filter(|(buffer, _)| buffer.size() >= total.max(4)) {
					Some((buffer, copied)) => {
						let (sender, mapped) = std::sync::mpsc::channel();
						buffer.slice(..).map_async(wgpu::MapMode::Write, move |result| {
							let _ = sender.send(result);
						});
						match self.gpu.wait_mapped(copied, &mapped) {
							Ok(Ok(())) => buffer,
							_ => device.create_buffer(&wgpu::BufferDescriptor { label: Some("gui staging"), size: total.max(4).next_power_of_two(), usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: true }),
						}
					}
					None => device.create_buffer(&wgpu::BufferDescriptor { label: Some("gui staging"), size: total.max(4).next_power_of_two(), usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: true }),
				}
			}
			None => device.create_buffer(&wgpu::BufferDescriptor { label: Some("gui staging"), size: total.max(4), usage: wgpu::BufferUsages::MAP_WRITE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: true }),
		};
		let unpacked: Vec<Result<()>> = {
			let mut mapped = staging.slice(..total.max(4)).get_mapped_range_mut();
			// every piece's place: the mapped bytes split in order
			let mut places: Vec<(usize, &[u8], &mut [u8])> = Vec::new();
			let mut rest: &mut [u8] = &mut mapped[..];
			let mut at = 0u64;
			for (index, ((_, image, _), offset)) in wanted.iter().zip(&offsets).enumerate() {
				let skip = (offset - at) as usize;
				rest = &mut std::mem::take(&mut rest)[skip..];
				at = *offset;
				let size = image.size() as usize;
				let (mut target, after) = std::mem::take(&mut rest).split_at_mut(size);
				rest = after;
				at += size as u64;
				for (piece, start) in image.pieces() {
					let length = GUI_CHUNK.min(size - start);
					let (place, more) = std::mem::take(&mut target).split_at_mut(length);
					target = more;
					places.push((index, piece, place));
				}
			}
			let failed: Vec<(usize, anyhow::Error)> = if crate::par::spread(places.len(), 4) {
				places.into_par_iter().filter_map(|(index, piece, place)| GuiImage::unpack(piece, place).err().map(|error| (index, error))).collect()
			} else {
				places.into_iter().filter_map(|(index, piece, place)| GuiImage::unpack(piece, place).err().map(|error| (index, error))).collect()
			};
			let mut results: Vec<Result<()>> = (0..wanted.len()).map(|_| Ok(())).collect();
			for (index, error) in failed {
				results[index] = Err(error);
			}
			results
		};
		staging.unmap();
		let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("gui uploads") });
		let mut made = Vec::new();
		for (((key, image, cached), offset), unpacked) in wanted.into_iter().zip(offsets).zip(unpacked) {
			// a frame's own image's texture goes back to the uploads after its frame (the GPU cache's stay)
			let recycle = (!cached).then_some(&self.gui_uploads);
			match unpacked.and_then(|()| self.staged_gui(&key, &image, &staging, offset, &mut encoder, recycle)) {
				Ok(texture) => made.push((key, cached, texture)),
				Err(error) => {
					warnings.push(format!("GUI texture: {error:#}"));
					skipped.entry(key).or_insert_with(|| format!("texture upload failed: {error:#}"));
				}
			}
		}
		let copied = self.gpu.submit([encoder.finish()]);
		// the staging buffer back in its place, mapped again once these copies are done
		if let (Some(pair), Some(slot)) = (pair.as_deref_mut(), slot_used) {
			pair.buffers[slot] = Some((staging, copied));
		}
		drop(pair);
		// into the GPU cache only once their copies are submitted: another render may draw with what it
		// finds there (one that got there first is kept)
		for (key, cached, texture) in made {
			self.keep_made_gui(key, texture, cached, textures, warnings, skipped);
		}
	}

	/// Adds a texture made to `textures`: the GPU cache's when `cached`, else this render's alone.
	fn keep_made_gui(&self, key: GuiKey, texture: GuiTexture, cached: bool, textures: &mut GuiTextures, warnings: &mut Vec<String>, skipped: &mut HashMap<GuiKey, String>) {
		match if cached { self.gui_textures.get_or_load(&key, || Ok(texture)) } else { Ok(Arc::new(texture)) } {
			Ok(texture) => {
				textures.insert(key, texture);
			}
			Err(error) => {
				warnings.push(format!("GUI texture: {error:#}"));
				skipped.entry(key).or_insert_with(|| format!("texture upload failed: {error:#}"));
			}
		}
	}

	/// The textures `draws` need: from memory, from disk, else drawn by r-interface. Problems go into
	/// `warnings`, and per-key failure reasons into `skipped`.
	pub(super) fn gui_textures_reported(&self, scene: &Scene, draws: &[&GuiDraw], warnings: &mut Vec<String>, skipped: &mut HashMap<GuiKey, String>) -> GuiTextures {
		let (mut textures, images) = self.resolve_guis(&[wanted(scene, draws)], scene.folder.as_deref(), None, warnings, skipped);
		// a still's stable images are kept: the render after the service's prefetch finds them in the GPU cache
		self.upload_guis(images.into_iter().map(|(key, (image, stable))| (key, image, stable)).collect(), &mut textures, warnings, skipped);
		textures
	}

	/// Loads (or has r-interface draw) every GUI texture `views` of `scene` need, so the render that follows
	/// finds them cached; the render service does this before taking a GPU slot. Returns the warnings.
	pub fn prefetch_guis(&self, scene: &Scene, views: &[ViewRequest]) -> Vec<String> {
		let mut warnings = Vec::new();
		if !drawn(scene) {
			return warnings;
		}
		let bounds = self.framing_bounds(scene);
		let plans: Vec<Vec<GuiDraw>> = views.iter().map(|view| plan(scene, &view.camera.place(bounds, view.width.max(1), view.height.max(1)), view)).collect();
		let draws: Vec<&GuiDraw> = plans.iter().flatten().collect();
		let mut skipped = HashMap::new();
		self.gui_textures_reported(scene, &draws, &mut warnings, &mut skipped);
		warnings
	}

	/// The GUIs of many frames, each a scene and the view drawing it, found together: one set of r-interface
	/// calls for every GUI image they miss (an animated GUI is a new image every frame: 13 telegraphs
	/// cost two r-interface calls a frame), before any of them takes a GPU slot. One [`FrameGuis`] per frame, the problems
	/// in the first's.
	pub fn resolve_frame_guis(&self, frames: &[(&Scene, &ViewRequest)]) -> Vec<FrameGuis> {
		self.resolve_clip_guis(frames, None)
	}

	/// [`Renderer::resolve_frame_guis`] of some of a clip's frames, Roblox's own GUI of the frames to come drawn with
	/// theirs.
	pub(crate) fn resolve_clip_guis(&self, frames: &[(&Scene, &ViewRequest)], clip: Option<&mut ClipGuis>) -> Vec<FrameGuis> {
		let plans: Vec<Vec<GuiDraw>> = frames
			.par_iter()
			.map(|(scene, view)| {
				if !drawn(scene) {
					return Vec::new();
				}
				let (width, height) = (view.width.max(1), view.height.max(1));
				// an orbit with its target and distance fixed (a clip's) is placed without the scene's bounds
				let bounds = match view.camera {
					super::camera::CameraSpec::Orbit { distance: Some(_), target: Some(_), .. } | super::camera::CameraSpec::LookAt { .. } | super::camera::CameraSpec::CFrame { .. } | super::camera::CameraSpec::Instance(_) => None,
					_ => self.framing_bounds(scene),
				};
				plan(scene, &view.camera.place(bounds, width, height), view)
			})
			.collect();
		let wanted: Vec<Members> = frames.iter().zip(&plans).map(|((scene, _), plan)| wanted(scene, &plan.iter().collect::<Vec<_>>())).collect();
		let mut warnings = Vec::new();
		let mut skipped = HashMap::new();
		let (textures, images) = if wanted.iter().all(Vec::is_empty) { Default::default() } else { self.resolve_guis(&wanted, frames.first().and_then(|(scene, _)| scene.folder.as_deref()), clip, &mut warnings, &mut skipped) };
		// the GPU cache keeps an image other frames of these draw too; an animated GUI's image, a
		// frame's own, leaves the GPU once its frame has drawn
		let mut frames_drawing: HashMap<GuiKey, usize> = HashMap::new();
		for plan in &plans {
			let keys: std::collections::HashSet<GuiKey> = plan.iter().flat_map(GuiDraw::keys).collect();
			for key in keys {
				*frames_drawing.entry(key).or_default() += 1;
			}
		}
		let mut resolved: Vec<FrameGuis> = plans
			.iter()
			.map(|plan| {
				let mut frame = FrameGuis::default();
				for key in plan.iter().flat_map(GuiDraw::keys) {
					if let Some(texture) = textures.get(&key) {
						frame.textures.insert(key, texture.clone());
					} else if let Some((image, stable)) = images.get(&key)
						&& !frame.images.iter().any(|(kept, _, _)| *kept == key)
					{
						frame.images.push((key, image.clone(), *stable && frames_drawing.get(&key).is_some_and(|&frames| frames > 1)));
					} else if let Some(reason) = skipped.get(&key) {
						frame.skipped.entry(key).or_insert_with(|| reason.clone());
					}
				}
				frame
			})
			.collect();
		if let Some(first) = resolved.first_mut() {
			first.warnings = warnings;
		}
		resolved
	}

	/// A frame's GUI images uploaded (into the GPU cache, each once), with the textures it already had:
	/// what its render draws with ([`Renderer::submit_video_with`]). Problems go into `warnings`.
	pub fn upload_frame_guis(&self, guis: FrameGuis, warnings: &mut Vec<String>) -> GuiTextures {
		self.upload_frame_guis_reported(guis, warnings).0
	}

	pub(crate) fn upload_frame_guis_reported(&self, guis: FrameGuis, warnings: &mut Vec<String>) -> (GuiTextures, HashMap<GuiKey, String>) {
		let FrameGuis { mut textures, images, mut skipped, warnings: found } = guis;
		warnings.extend(found);
		self.upload_guis(images, &mut textures, warnings, &mut skipped);
		(textures, skipped)
	}

	/// The worlds a view's GUIs show (scene::guis::Viewport), by the draw's index: a window's drawn by
	/// this view's camera, at the view's size, transparent where it draws nothing; each framed
	/// ViewportFrame's by its own camera, at the size the view shows it. Problems go into `warnings`.
	#[allow(clippy::too_many_arguments)]
	pub(super) fn render_worlds(&self, scene: &Scene, draws: &[GuiDraw], textures: &HashMap<GuiKey, Arc<GuiTexture>>, request: &ViewRequest, bounds: Option<(Vec3, Vec3)>, clip: Option<&super::ClipKept>, warnings: &mut Vec<String>) -> HashMap<usize, Worlds> {
		let mut worlds: HashMap<usize, Worlds> = HashMap::new();
		let world_clip = |key: String| clip.map(|clip| self.world_clip(clip, key));
		for (index, draw) in draws.iter().enumerate() {
			let Some(gui) = scene.guis.get(draw.gui) else {
				continue;
			};
			// (the image the frames' backgrounds are drawn in: where r-interface laid them out)
			let texture = textures.get(&draw.key).map(Arc::as_ref);
			for (at, framed) in draw.framed.iter().enumerate() {
				let Some(viewport) = gui.viewports.get(framed.viewport) else {
					continue;
				};
				let frame = match &viewport.kind {
					ViewportKind::Window => continue,
					ViewportKind::Framed(frame) => frame,
					ViewportKind::Shape(_) => {
						worlds.entry(index).or_default().pictures.push(Picture { texture: None, view: self.guis.blank.clone(), framed: at, image: None });
						continue;
					}
					ViewportKind::Image(image) => {
						match self.effect_image(&image.image, super::TextureUse::Color) {
							Ok(image) => worlds.entry(index).or_default().pictures.push(Picture { texture: None, view: image.view(), framed: at, image: Some(image) }),
							// (one a window is still loading comes with a later frame)
							Err(error) if error.is::<super::streaming::Pending>() => {}
							Err(error) => warnings.push(format!("{}: an image not drawn ({error:#})", gui.path)),
						}
						continue;
					}
				};
				let Some(place) = framed.place(draw, viewport, texture) else {
					continue;
				};
				let picture = ViewRequest {
					width: place.size.0,
					height: place.size.1,
					camera: frame.instance.map_or(super::camera::CameraSpec::CFrame { components: frame.camera, fov: frame.fov, near: None }, super::camera::CameraSpec::Instance),
					background: super::Background::Transparent,
					msaa: request.msaa,
					supersample: 1,
					bloom: false,
					ids: false,
					layers: false,
					layers_only: false,
					gui_scale: None,
					linear_scale: None,
					texture: true,
					opaque_share: false,
					// a ViewportFrame's world at full detail (not measured)
					lod: None,
					quality: None,
				};
				let sub_clip = world_clip(format!("{}#f{at}", gui.path));
				match self.render_viewport(&viewport.scene, &picture, sub_clip.as_deref()) {
					Ok((mut images, stats)) => {
						warnings.extend(stats.warnings);
						if let Some(texture) = images.pop().and_then(|image| image.texture) {
							let view = texture.create_view(&Default::default());
							worlds.entry(index).or_default().pictures.push(Picture { texture: Some(texture), view, framed: at, image: None });
						}
					}
					Err(error) => warnings.push(format!("{}: a ViewportFrame's world not drawn ({error:#})", gui.path)),
				}
			}
			let windows = gui.viewports.iter().filter(|viewport| viewport.kind == ViewportKind::Window).count();
			let (Some(at), GuiKind::Surface(_)) = (gui.viewports.iter().position(|viewport| viewport.kind == ViewportKind::Window), &gui.kind) else {
				continue;
			};
			let viewport = &gui.viewports[at];
			if draw.overlay {
				warnings.push(format!("{}: an AlwaysOnTop window (its world not drawn)", gui.path));
				continue;
			}
			if windows > 1 {
				warnings.push(format!("{}: {windows} window ViewportFrames (the first drawn)", gui.path));
			}
			let (width, height) = (request.width.max(1), request.height.max(1));
			let camera = request.camera.place(bounds, width, height);
			let window = ViewRequest {
				width,
				height,
				camera: camera.spec(),
				background: super::Background::Transparent,
				msaa: request.msaa,
				supersample: 1,
				bloom: false,
				ids: false,
				layers: false,
				layers_only: false,
				// A window uses the parent camera and its full output grid. A framed
				// ViewportFrame above has its own grid in logical pixels.
				gui_scale: request.gui_scale,
				linear_scale: None,
				texture: true,
				opaque_share: true,
				// a ViewportFrame's world at full detail (not measured)
				lod: None,
				quality: None,
			};
			// R_OBJECT_WINDOWS_DEBUG=<dir>: each window's world as an image too
			if let Some(directory) = std::env::var_os("R_OBJECT_WINDOWS_DEBUG") {
				let readback = ViewRequest { texture: false, ..window.clone() };
				if let Ok((images, _)) = self.render(&viewport.scene, std::slice::from_ref(&readback))
					&& let Some(image) = images.first()
				{
					let name = gui.path.replace(['.', '/', '\\', ' ', '"', '[', ']'], "_");
					let _ = crate::output::write_png(&std::path::Path::new(&directory).join(format!("{name}.png")), image.width, image.height, &image.rgba, true);
				}
			}
			let sub_clip = world_clip(format!("{}#w", gui.path));
			match self.render_viewport(&viewport.scene, &window, sub_clip.as_deref()) {
				Ok((mut images, stats)) => {
					warnings.extend(stats.warnings);
					if let Some(image) = images.pop()
						&& let Some(texture) = image.texture
					{
						let view = texture.create_view(&Default::default());
						let share_view = image.opaque_share.as_ref().map(|share| share.create_view(&Default::default()));
						// (in the rect r-interface drew the frame's background in, as a framed one)
						let (placed, canvas) = (viewport.placed(draw.key.inner(), draw.number(at).and_then(|number| laid(textures.get(&draw.key).map(Arc::as_ref), number))), draw.key.canvas());
						worlds.entry(index).or_default().window = Some(Window { texture, view, share: image.opaque_share, share_view, rect: placed.fractions(canvas), tint: viewport.tint, corner: viewport.corner(placed, canvas) });
					}
				}
				Err(error) => warnings.push(format!("{}: its window's world not drawn ({error:#})", gui.path)),
			}
		}
		worlds
	}

	/// A view's GUI quads with their textures (draws without a texture are left out), and the worlds they
	/// show ([`Renderer::render_worlds`], by the draw's index).
	pub(super) fn gui_geometry(&self, scene: &Scene, draws: &[GuiDraw], textures: &HashMap<GuiKey, Arc<GuiTexture>>, worlds: &HashMap<usize, Worlds>, lease: &super::reuse::Lease) -> ViewGuis {
		let mut vertices = Vec::new();
		let mut out = Vec::new();
		for (index, draw) in draws.iter().enumerate() {
			let Some(texture) = textures.get(&draw.key) else {
				continue;
			};
			// Only an image at the glyph scale still holds the original glyph texels.
			// A window can be showing a previous image while today's panel is drawn.
			let mut params = draw.params;
			if draw.key.glyph_scale() == Some(texture.fit.scale)
				&& let Some(gui) = scene.guis.get(draw.gui)
				&& draw.key.content == gui.content_hash
			{
				params[3] = match gui.text {
					Some(TextPanel::Solid) => 1.0,
					Some(TextPanel::Clear) => 2.0,
					None => 0.0,
				};
			}
			let quad = |texture: &GuiTexture, vertices: &mut Vec<GuiVertex>| {
				let [u, v] = texture.uv;
				let uvs = [[0.0, 0.0], [u, 0.0], [0.0, v], [u, v]];
				let corners = draw.corners_for(&texture.fit);
				let vertex = |index: usize| GuiVertex { position: corners[index].into(), uv: uvs[index], normal: draw.normal.into(), params };
				let start = vertices.len() as u32;
				vertices.extend_from_slice(&[vertex(0), vertex(2), vertex(1), vertex(1), vertex(2), vertex(3)]);
				start..vertices.len() as u32
			};
			let own = match &texture.letters {
				Some(letters) => letter_quads(draw, texture, letters, params, &mut vertices),
				None => quad(texture, &mut vertices),
			};
			// a quad for an image or a shape drawn apart: over `extent` of the canvas (canvas fractions), what draws over it read as
			// `letters` says (gui.wgsl `gui_letters`)
			let layer = |place: &QuadPlace, extent: [f32; 4], letters: f32, vertices: &mut Vec<GuiVertex>| {
				let [left, top, right, bottom] = place.rect(extent);
				let uvs = [[left, top], [right, top], [left, bottom], [right, bottom]];
				let corners = draw.corners_in(extent);
				let vertex = |index: usize| GuiVertex { position: corners[index].into(), uv: uvs[index], normal: draw.normal.into(), params: [params[0], params[1], params[2], letters] };
				let start = vertices.len() as u32;
				vertices.extend_from_slice(&[vertex(0), vertex(2), vertex(1), vertex(1), vertex(2), vertex(3)]);
				start..vertices.len() as u32
			};
			let place = QuadPlace::of(draw, texture);
			let world_group = |label: &str, uniform: &WindowUniform, view: &wgpu::TextureView, share: Option<&wgpu::TextureView>, sampler: &wgpu::Sampler| {
				let buffer = lease.buffer("gui window", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(uniform));
				self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
					label: Some(label),
					layout: &self.guis.window_layout,
					entries: &[
						wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
						wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
						wgpu::BindGroupEntry { binding: 2, resource: buffer.as_entire_binding() },
						wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(share.unwrap_or(&self.guis.blank)) },
					],
				})
			};
			let shown = worlds.get(&index);
			let text_stroke = scene.guis.get(draw.gui).and_then(|gui| gui.text_stroke);
			let window = shown.and_then(|worlds| worlds.window.as_ref()).map(|window| {
				let uniform = WindowUniform { rect: place.rect(window.rect), tint: window.tint, corner: place.corner(window.corner), ..Default::default() };
				world_group("gui window", &uniform, &window.view, window.share_view.as_ref(), &self.guis.window_sampler)
			});
			// (a GUI with a stroke of its own to draw holds letters alone, no window)
			let window = window.or_else(|| {
				let uniform = WindowUniform { text_stroke: text_stroke?, ..Default::default() };
				Some(world_group("gui letters", &uniform, &self.guis.blank, None, &self.guis.window_sampler))
			});
			// each framed ViewportFrame's picture with what draws over it, in the order the GUI draws them
			let (mut layers, mut under) = (Vec::new(), 0);
			for picture in shown.map(|worlds| worlds.pictures.as_slice()).unwrap_or_default() {
				let framed = &draw.framed[picture.framed];
				let Some((gui, viewport)) = scene.guis.get(draw.gui).and_then(|gui| Some((gui, gui.viewports.get(framed.viewport)?))) else {
					continue;
				};
				// (where render_worlds drew its picture for: the rect of its background in the GUI's image)
				let mut edges = None;
				let (placed, mode, sampler) = match (&viewport.kind, &picture.image) {
					(ViewportKind::Shape(shape), _) => {
						let (placed, of) = framed.place_shape(draw, viewport, shape, texture).unzip();
						edges = of;
						(placed, 3.0, &self.guis.window_sampler)
					}
					(ViewportKind::Image(image), Some(own)) => {
						let repeated = matches!(image.fit, crate::scene::guis::ImageFit::Tile(_)) && image.part.is_none();
						(framed.place_image(draw, viewport, image, texture, [own.width as f32, own.height as f32]), 2.0, &self.guis.image_samplers[usize::from(image.pixelated) * 2 + usize::from(repeated)])
					}
					_ => (framed.place(draw, viewport, Some(texture.as_ref())), 1.0, &self.guis.window_sampler),
				};
				let Some(placed) = placed else {
					continue;
				};
				// what draws over it: its own image (a missing one, r-interface having failed, as nothing), on a quad of its own when
				// that image holds the canvas otherwise than the GUI's
				let over = framed.over.and_then(|key| textures.get(&key)).cloned();
				let (place, range) = match over.as_ref().filter(|over| over.fit != texture.fit) {
					Some(over) => (QuadPlace::of(draw, over), quad(over, &mut vertices)),
					None => (QuadPlace::of(draw, texture), own.clone()),
				};
				// An unturned image, or a background without a stroke, is its rect: a quad of that alone, whose edges the GPU covers samples by
				// as it does the edges of the part it lies on. Tested by the shader instead, one that ends where its part does left some of the
				// part's samples to the part: a dark line along a turned board (scene board world-text board-tilted-60).
				let whole = !viewport.has_world() && viewport.rotation == 0.0 && edges.is_none_or(|edges| edges.reach == 0.0);
				let range = if viewport.has_world() {
					range
				} else {
					// (what it covers may lie past the images' margins, which hold what r-interface draws alone)
					let canvas = draw.key.canvas();
					let extent = if whole {
						let clipped = |edge: f32| if draw.key.clips { edge.clamp(0.0, 1.0) } else { edge };
						placed.rect.map(clipped)
					} else if draw.key.clips {
						place.extent
					} else {
						edges.map_or(place.extent, |edges| union(place.extent, turned_box(placed.rect, viewport.rotation, edges.past(), canvas)))
					};
					let letters = if viewport.over_text() && draw.key.glyph_scale().is_some_and(|scale| over.as_ref().is_some_and(|over| over.fit.scale == scale)) { 2.0 } else { 0.0 };
					layer(&place, extent, letters, &mut vertices)
				};
				let mut corner = place.corner(placed.corner);
				// its Rotation, and the quad's pixels per uv across over down (it turns in the canvas's pixels)
				corner[2] = viewport.rotation.to_radians();
				corner[3] = place.pixels_across_over_down(draw.key.canvas());
				let mut uniform = WindowUniform { rect: place.rect(placed.rect), tint: viewport.tint, plane: [placed.plane[0], placed.plane[1], placed.plane[2], 0.0], mode: [mode, 0.0, 0.0, 0.0], corner, image: placed.uv, ..Default::default() };
				uniform.mode[3] = f32::from(u8::from(whole));
				let grid = draw.key.glyph_scale().unwrap_or(texture.fit.scale);
				uniform.clip = place.rect(viewport.clip(draw.key.inner(), draw.key.canvas(), grid));
				if let Some((gradient, steps)) = viewport.gradient().map(crate::scene::guis::Gradient::drawn) {
					(uniform.mode[1], uniform.mode[2]) = (gradient.colors.len() as f32, gradient.transparency.len() as f32);
					uniform.plane[3] = steps;
					for (slot, (time, color)) in uniform.colors.iter_mut().zip(&gradient.colors) {
						*slot = [*time, color[0], color[1], color[2]];
					}
					for (slot, (time, value)) in uniform.transparency.iter_mut().zip(&gradient.transparency) {
						*slot = [*time, *value, 0.0, 0.0];
					}
				}
				uniform.text_stroke = text_stroke.unwrap_or_default();
				if let (Some(edges), ViewportKind::Shape(shape)) = (edges, &viewport.kind) {
					// (in the quad's uv down, a GUI pixel being `unit` of it)
					let unit = place.rect([0.0, 0.0, 1.0, 1.0 / draw.key.canvas()[1]]);
					let unit = unit[3] - unit[1];
					uniform.image = [edges.rim, edges.reach, edges.round, edges.margin].map(|measure| measure * unit);
					if let Some(stroke) = &shape.stroke {
						uniform.colors[0] = [stroke.opacity, stroke.color[0], stroke.color[1], stroke.color[2]];
					}
				}
				under += usize::from(framed.viewport < gui.under);
				layers.push((over, world_group("gui framed", &uniform, &picture.view, None, sampler), range));
			}
			out.push(ViewGui { texture: texture.clone(), window, layers, under, vertices: own, center: draw.center, sort_offset: draw.sort_offset, overlay: draw.overlay, screen: draw.screen });
		}
		let buffer = (!vertices.is_empty()).then(|| lease.buffer("guis", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&vertices)));
		ViewGuis { buffer, draws: out }
	}

	/// Draws one GUI of `view` into the scene pass (the frame bind group is set).
	pub(super) fn draw_gui(&self, pass: &mut wgpu::RenderPass<'_>, view: &ViewGuis, draw: &ViewGui, samples: u32) {
		let Some(buffer) = &view.buffer else {
			return;
		};
		pass.set_pipeline(self.guis.scene(samples));
		pass.set_vertex_buffer(0, buffer.slice(..));
		self.draw_layers(pass, &draw.layers[..draw.under]);
		pass.set_bind_group(1, &draw.texture.group, &[]);
		pass.set_bind_group(2, draw.window.as_ref().unwrap_or(&self.guis.no_window), &[]);
		pass.draw(draw.vertices.clone(), 0..1);
		self.draw_layers(pass, &draw.layers[draw.under..]);
	}

	/// Layers of a GUI draw, each over what is drawn of it so far.
	fn draw_layers(&self, pass: &mut wgpu::RenderPass<'_>, layers: &[GuiLayer]) {
		for (over, picture, vertices) in layers {
			pass.set_bind_group(1, over.as_ref().map_or(&self.guis.no_texture, |over| &over.group), &[]);
			pass.set_bind_group(2, picture, &[]);
			pass.draw(vertices.clone(), 0..1);
		}
	}

	/// Draws the AlwaysOnTop GUIs and ScreenGuis of `view` into a pooled premultiplied RGBA8 overlay
	/// texture (`None` without such GUIs).
	#[allow(clippy::too_many_arguments)]
	pub(super) fn encode_gui_overlay_texture(&self, encoder: &mut wgpu::CommandEncoder, lease: &super::reuse::Lease, prepared: &Prepared, view: &ViewGuis, camera: &Camera, width: u32, height: u32, profile: &super::profile::Profile) -> Option<wgpu::Texture> {
		let buffer = view.buffer.as_ref()?;
		let mut overlays: Vec<&ViewGui> = view.draws.iter().filter(|draw| draw.overlay).collect();
		if overlays.is_empty() {
			return None;
		}
		overlays.sort_by(|a, b| {
			overlay_order((a.screen, camera.depth(a.center)), (b.screen, camera.depth(b.center)))
				.then_with(|| a.sort_offset.total_cmp(&b.sort_offset))
		});
		let frame = self.frame_uniform(Some(camera), width, height, 0);
		let frame_buffer = lease.buffer("gui overlay frame", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&frame));
		let frame_group = self.frame_bind_group(prepared, &frame_buffer, &self.no_light_bindings(prepared), self.plain_frame_views());
		let texture = lease.scratch(&wgpu::TextureDescriptor {
			label: Some("gui overlay"),
			size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: OUTPUT_FORMAT,
			usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
			view_formats: &[],
		});
		{
			let target = texture.create_view(&Default::default());
			let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
				label: Some("gui overlay"),
				color_attachments: &[Some(wgpu::RenderPassColorAttachment {
					view: &target,
					depth_slice: None,
					resolve_target: None,
					ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
				})],
				depth_stencil_attachment: None,
				timestamp_writes: profile.pass("gui overlay"),
				occlusion_query_set: None,
			});
			pass.set_pipeline(self.guis.overlay());
			pass.set_bind_group(0, &frame_group, &[]);
			pass.set_vertex_buffer(0, buffer.slice(..));
			for draw in overlays {
				self.draw_layers(&mut pass, &draw.layers[..draw.under]);
				pass.set_bind_group(1, &draw.texture.group, &[]);
				pass.set_bind_group(2, draw.window.as_ref().unwrap_or(&self.guis.no_window), &[]);
				pass.draw(draw.vertices.clone(), 0..1);
				self.draw_layers(&mut pass, &draw.layers[draw.under..]);
			}
		}
		Some(texture)
	}

	/// Encodes the AlwaysOnTop GUIs and ScreenGuis of `view` into a layer of their own (premultiplied,
	/// the image's size, [`overlay_order`]) and its copy into a readback buffer: [`composite_overlays`]
	/// lays it over the finished image after the Highlights. `None` without such GUIs.
	#[allow(clippy::too_many_arguments)]
	pub(super) fn encode_gui_overlays(&self, encoder: &mut wgpu::CommandEncoder, lease: &super::reuse::Lease, prepared: &Prepared, view: &ViewGuis, camera: &Camera, width: u32, height: u32, profile: &super::profile::Profile) -> Option<Readback> {
		let texture = self.encode_gui_overlay_texture(encoder, lease, prepared, view, camera, width, height, profile)?;
		let bytes_per_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
		let readback = Readback {
			buffer: self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
				label: Some("gui overlay"),
				size: bytes_per_row as u64 * height as u64,
				usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
				mapped_at_creation: false,
			}),
			bytes_per_row,
		};
		copy_out(encoder, &texture, &readback, width, height);
		Some(readback)
	}

	/// Composites the AlwaysOnTop GUIs and ScreenGuis of `view` directly onto `base_view` on the GPU
	/// into a pooled `OUTPUT_FORMAT` texture (matching [`composite_overlays`] bit for bit), used when
	/// no CPU Highlight composite runs between the scene and the overlay layer. Returns `None` when
	/// `view` has no overlays.
	#[allow(clippy::too_many_arguments)]
	pub(super) fn composite_gui_overlays_gpu(
		&self,
		encoder: &mut wgpu::CommandEncoder,
		lease: &super::reuse::Lease,
		prepared: &Prepared,
		view: &ViewGuis,
		camera: &Camera,
		base_view: &wgpu::TextureView,
		width: u32,
		height: u32,
		profile: &super::profile::Profile,
	) -> Option<(wgpu::Texture, wgpu::TextureView)> {
		let overlay = self.encode_gui_overlay_texture(encoder, lease, prepared, view, camera, width, height, profile)?;
		let out = lease.scratch(&wgpu::TextureDescriptor {
			label: Some("output with gui overlay"),
			size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: OUTPUT_FORMAT,
			usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
			view_formats: &[],
		});
		let out_view = out.create_view(&Default::default());
		self.composite_overlay_layer(encoder, base_view, &overlay, &out_view, profile);
		Some((out, out_view))
	}

	/// Lays `overlay` ([`Renderer::encode_gui_overlay_texture`]'s layer) over the image `base_view` shows into `out_view`, on
	/// the GPU (matching [`composite_overlays`] bit for bit).
	pub(super) fn composite_overlay_layer(&self, encoder: &mut wgpu::CommandEncoder, base_view: &wgpu::TextureView, overlay: &wgpu::Texture, out_view: &wgpu::TextureView, profile: &super::profile::Profile) {
		let overlay_view = overlay.create_view(&Default::default());
		let group = self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("gui composite"),
			layout: &self.guis.composite_layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(base_view) },
				wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&overlay_view) },
			],
		});
		{
			let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
				label: Some("gui composite"),
				color_attachments: &[Some(wgpu::RenderPassColorAttachment {
					view: out_view,
					depth_slice: None,
					resolve_target: None,
					ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
				})],
				depth_stencil_attachment: None,
				timestamp_writes: profile.pass("gui composite"),
				occlusion_query_set: None,
			});
			pass.set_pipeline(self.guis.composite());
			pass.set_bind_group(0, &group, &[]);
			pass.draw(0..3, 0..1);
		}
	}
}

/// The order of the overlay layer's GUIs (each its ScreenGui DisplayOrder, its depth along the
/// camera's forward axis, Camera::depth), first drawn first: the world's AlwaysOnTop GUIs far to near, then the ScreenGuis by
/// DisplayOrder, the higher over (screen-gui-probes: DisplayOrder 2 over 1). The caller breaks depth ties
/// by SurfaceGui.ZOffset before falling back to scene order.
fn overlay_order(a: (Option<i32>, f32), b: (Option<i32>, f32)) -> std::cmp::Ordering {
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
pub(super) fn composite_overlays(rgba: &mut [u8], layer: &[u8]) {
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

#[cfg(test)]
mod tests {
	use super::*;
	use crate::render::fixture_state::{FixtureState, file_uri, read_rgba};
	use crate::render::gui_files::gui_image;

	/// An image for each GUI the view plans, its texels by `fill(draw, column, row, rows)`.
	fn filled_images(scene: &Scene, request: &ViewRequest, fill: &dyn Fn(&GuiDraw, u32, u32, u32) -> [u8; 4]) -> Vec<(GuiKey, Arc<GuiImage>, bool)> {
		let camera = request.camera.place(None, request.width, request.height);
		let mut images = Vec::new();
		for draw in &plan(scene, &camera, request) {
			let (columns, rows) = r_interface::image_size(draw.key.canvas(), draw.key.scale(), draw.key.margin());
			let rgba: Vec<u8> = (0..rows).flat_map(|row| (0..columns).flat_map(move |column| fill(draw, column, row, rows))).collect();
			images.push((draw.key, Arc::new(GuiImage::from_rgba(columns, rows, rgba).unwrap()), false));
		}
		images
	}

	/// A 4-stud part with an empty SurfaceGui on its front, a view of it and the view's camera. Bound in this order, the renderer
	/// goes before the folder its files are in.
	fn display(name: &str) -> (FixtureState, Renderer, Scene, ViewRequest, Camera) {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::{InstanceBuilder, types::Enum};

		let state = FixtureState::new(name);
		let renderer = state.renderer();
		let mut model = ModelBuilder::new("Displays");
		let part = model.part(&PartSpec { size: Vec3::new(4.0, 4.0, 1.0), ..Default::default() });
		model.child(part, InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(5)));
		let scene = crate::scene::extract::extract(&model.into_document());
		let view = ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 50.0 }, ..Default::default() };
		let camera = view.camera.place(None, 64, 64);
		(state, renderer, scene, view, camera)
	}

	/// The same with a Frame in the SurfaceGui, over black, and its one GUI's key.
	fn sign(name: &str) -> (FixtureState, Renderer, Scene, ViewRequest, GuiKey) {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::{InstanceBuilder, types::Enum};

		let state = FixtureState::new(name);
		let renderer = state.renderer();
		let mut model = ModelBuilder::new(name);
		let part = model.part(&PartSpec { name: "Board".into(), size: Vec3::new(4.0, 4.0, 1.0), ..Default::default() });
		let gui = model.child(part, InstanceBuilder::new("SurfaceGui").with_name("Sign").with_property("Face", Enum::from_u32(5)));
		model.child(gui, InstanceBuilder::new("Frame").with_property("BackgroundTransparency", 0.0f32));
		let scene = crate::scene::extract::extract(&model.into_document());
		let view = ViewRequest { width: 64, height: 64, msaa: 1, bloom: false, background: super::super::Background::Color([0.0; 3]), camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 50.0 }, ..Default::default() };
		let camera = view.camera.place(scene.bounds(), view.width, view.height);
		let draws = plan(&scene, &camera, &view);
		assert_eq!(draws.len(), 1);
		(state, renderer, scene, view, draws[0].key)
	}

	/// The view with its GUIs drawn from `images`.
	fn view_with_images(renderer: &Renderer, scene: &Scene, request: &ViewRequest, images: Vec<(GuiKey, Arc<GuiImage>, bool)>) -> (super::super::ViewImage, super::super::RenderStats) {
		let (mut textures, mut warnings, mut skipped) = (HashMap::new(), Vec::new(), HashMap::new());
		renderer.upload_guis(images, &mut textures, &mut warnings, &mut skipped);
		assert!(warnings.is_empty(), "{warnings:?}");
		let (pending, mut stats) = renderer.submit_views(scene, std::slice::from_ref(request), None, None, Some((textures, skipped)), None, None).unwrap();
		let image = pending.into_iter().next().unwrap().finish(&mut stats).unwrap();
		(image, stats)
	}

	/// A SurfaceGui's ZOffset moves it that many studs towards the camera in the blend order, less 0.08
	/// (surface_sort_offset): in a Roblox client (gui-zoffset-order) yellow particle squares 2.9 studs in
	/// front of a half-clear blue SurfaceGui of ZOffset 3 draw under it and 3.1 studs in front over it,
	/// as do squares on the face whose own ZOffset is 2.9 and 3.1; on a GUI of ZOffset 0 a square 0.07
	/// studs behind the face still draws over it and one 0.09 behind under it.
	#[test]
	fn a_surface_guis_zoffset_moves_it_in_the_blend_order() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use glam::Affine3A;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint, ContentId, Enum, NumberRange, NumberSequence, NumberSequenceKeypoint, Vector2};

		let state = FixtureState::new("gui-zoffset-order");
		let renderer = state.renderer();
		let white = state.path().join("white.png");
		crate::output::write_png(&white, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
		let white = file_uri(&white);
		let yellow = Color3::new(1.0, 1.0, 0.0);
		// squares (studs in front of the face, their ZOffset) across a 0.002-stud plate 40 studs out
		let squares: [(f32, f32); 4] = [(2.9, 0.0), (3.1, 0.0), (0.0, 2.9), (0.0, 3.1)];
		let column = |index: usize| -3.0 + index as f32 * 2.0;
		let scene = |gui_z_offset: f32, squares: &[(f32, f32)]| {
			let mut model = ModelBuilder::new("Order");
			let plate = model.part(&PartSpec { name: "Plate".into(), size: Vec3::new(10.0, 4.0, 0.002), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(
				plate,
				InstanceBuilder::new("SurfaceGui")
					.with_property("Face", Enum::from_u32(5))
					.with_property("CanvasSize", Vector2::new(200.0, 80.0))
					.with_property("LightInfluence", 0.0f32)
					.with_property("Brightness", 1.0f32)
					.with_property("ZOffset", gui_z_offset),
			);
			for (index, (nearer, z_offset)) in squares.iter().enumerate() {
				// kept at one place and size on screen however near
				let scale = (40.0 - nearer) / 40.0;
				let holder = model.part(&PartSpec { name: format!("Holder{index}"), cframe: Affine3A::from_translation(Vec3::new(column(index) * scale, 0.0, -nearer)), size: Vec3::splat(0.01), transparency: 1.0, cast_shadow: false, ..Default::default() });
				model.child(
					holder,
					InstanceBuilder::new("ParticleEmitter")
						.with_property("Texture", ContentId::from(white.clone()))
						.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, yellow), ColorSequenceKeypoint::new(1.0, yellow)] })
						.with_property("Size", NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 0.4 * scale, 0.0), NumberSequenceKeypoint::new(1.0, 0.4 * scale, 0.0)] })
						.with_property("Lifetime", NumberRange::new(5.0, 5.0))
						.with_property("Speed", NumberRange::new(0.0, 0.0))
						.with_property("Rate", 2.0f32)
						.with_property("ZOffset", *z_offset)
						.with_property("LightEmission", 0.0f32)
						.with_property("LightInfluence", 0.0f32),
				);
			}
			crate::scene::extract::extract(&model.into_document())
		};
		let request = ViewRequest { width: 160, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0, 0.0, 0.0], fov: 20.0 }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
		// whether each square shows yellow over the GUI's half-clear blue (else blue over yellow)
		let over = |scene: &Scene, count: usize| -> Vec<bool> {
			let camera = request.camera.place(None, request.width, request.height);
			let images = filled_images(scene, &request, &|_, _, _, _| [0, 0, 255, 128]);
			assert_eq!(images.len(), 1, "the GUI is planned");
			let (image, _) = view_with_images(&renderer, scene, &request, images);
			let project = camera.view_projection(request.width as f32 / request.height as f32);
			(0..count)
				.map(|index| {
					let clip = project * Vec3::new(column(index), 0.0, 0.0).extend(1.0);
					let (x, y) = (((clip.x / clip.w * 0.5 + 0.5) * request.width as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * request.height as f32) as usize);
					let pixel = &image.rgba[(y * request.width as usize + x) * 4..][..3];
					assert!(pixel[0] > 60, "square {index} shows ({pixel:?})");
					pixel[1] > 200 && pixel[2] < 100
				})
				.collect()
		};
		assert_eq!(over(&scene(3.0, &squares), squares.len()), vec![false, true, false, true], "2.9 / 3.1 studs nearer, ZOffset 2.9 / 3.1, against a GUI of ZOffset 3");
		let margin = [(-0.09, 0.0), (-0.07, 0.0), (0.0, 0.0), (0.5, 0.0)];
		assert_eq!(over(&scene(0.0, &margin), margin.len()), vec![false, true, true, true], "0.09 / 0.07 studs behind, on, 0.5 in front of a GUI of ZOffset 0");
	}

	/// Text drawn letter by letter: each one's rect of the GUI's image shows its piece of the sheet, a later one over an earlier one,
	/// nothing between them, and nothing past the canvas of a GUI that clips.
	#[test]
	fn a_surface_guis_letters_are_drawn_one_over_the_other() {
		use super::super::gui_letters::{Letter, Letters};
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, Enum, UDim, UDim2, Vector2};

		let state = FixtureState::new("gui-letters");
		let renderer = state.renderer();
		// a board of 10 by 4 studs whose canvas is 100 by 40 px
		let scene = |clips: bool| {
			let mut model = ModelBuilder::new("Letters");
			let plate = model.part(&PartSpec { name: "Plate".into(), size: Vec3::new(10.0, 4.0, 0.002), transparency: 1.0, cast_shadow: false, ..Default::default() });
			let gui = InstanceBuilder::new("SurfaceGui")
				.with_property("Face", Enum::from_u32(5))
				.with_property("CanvasSize", Vector2::new(100.0, 40.0))
				.with_property("LightInfluence", 0.0f32)
				.with_property("Brightness", 1.0f32)
				.with_property("ClipsDescendants", clips)
				.with_child(
					InstanceBuilder::new("TextLabel")
						.with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)))
						.with_property("BackgroundTransparency", 1.0f32)
						.with_property("TextColor3", Color3::new(1.0, 1.0, 1.0))
						.with_property("Text", "AB"),
				);
			model.child(plate, gui);
			crate::scene::extract::extract(&model.into_document())
		};
		// (12.6 studs across at the board)
		let request = ViewRequest { width: 288, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0, 0.0, 0.0], fov: 6.0 }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
		// the colour at a place of the canvas (in its pixels)
		let look = |clips: bool, places: &[[f32; 2]]| -> Vec<[u8; 3]> {
			let scene = scene(clips);
			let camera = request.camera.place(None, request.width, request.height);
			let mut images = Vec::new();
			for draw in plan(&scene, &camera, &request) {
				let (columns, rows) = r_interface::image_size(draw.key.canvas(), draw.key.scale(), draw.key.margin());
				let margin = draw.key.margin().map(|side| side as i32);
				let at = |pixels: f32| (pixels * draw.key.scale()).round();
				// a sheet of a red texel among red ones, and a half-clear blue square with room round it
				let (side, blue) = (at(20.0) as u32, at(20.0) as u32 + 4);
				let (width, height) = (8 + blue, blue);
				let mut rgba = vec![0u8; (width * height * 4) as usize];
				for y in 0..height {
					for x in 0..width {
						let texel = &mut rgba[((y * width + x) * 4) as usize..][..4];
						if x < 8 {
							texel.copy_from_slice(&[255, 0, 0, 255]);
						} else if (10..10 + side).contains(&x) && (2..2 + side).contains(&y) {
							texel.copy_from_slice(&[0, 0, 255, 128]);
						}
					}
				}
				let square = |x: f32, solid: bool| Letter { at: [margin[0] + at(x) as i32, margin[1] + at(10.0) as i32], size: [side, side], from: if solid { [3, 3] } else { [10, 2] }, solid };
				let mut image = GuiImage::from_rgba(width, height, rgba).unwrap();
				// red from 10 to 30, blue from 20 to 40, another red over the canvas's right edge
				image.letters = Some(Arc::new(Letters { image: [columns, rows], letters: vec![square(10.0, true), square(20.0, false), square(90.0, true)] }));
				images.push((draw.key, Arc::new(image), false));
			}
			assert_eq!(images.len(), 1, "the GUI is planned");
			let (image, _) = view_with_images(&renderer, &scene, &request, images);
			let project = camera.view_projection(request.width as f32 / request.height as f32);
			places
				.iter()
				.map(|[x, y]| {
					// (the Front face's canvas runs from +X to -X for the part, left to right for who looks at it)
					let clip = project * Vec3::new(5.0 - x / 10.0, 2.0 - y / 10.0, 0.0).extend(1.0);
					let (x, y) = (((clip.x / clip.w * 0.5 + 0.5) * request.width as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * request.height as f32) as usize);
					image.rgba[(y * request.width as usize + x) * 4..][..3].try_into().unwrap()
				})
				.collect()
		};
		let [red, both, blue, bare, above, inside, past] = look(true, &[[15.0, 20.0], [25.0, 20.0], [35.0, 20.0], [60.0, 20.0], [25.0, 5.0], [95.0, 20.0], [105.0, 20.0]])[..] else { unreachable!() };
		assert!(red[0] > 200 && red[2] < 40, "red alone ({red:?})");
		assert!(both[2] > 60 && both[0] > 60 && both[0] < red[0], "half-clear blue over red ({both:?})");
		assert!(blue[2] > 60 && blue[0] < 40, "blue alone ({blue:?})");
		assert_eq!((bare, above, inside), ([0; 3], [0; 3], red), "nothing between the letters or over them, red up to the canvas's edge");
		assert_eq!((past, look(false, &[[105.0, 20.0]])[0]), ([0; 3], red), "past the edge only where the GUI doesn't clip");
	}

	/// A see-through part sorts a tenth of a stud further than its centre (render::PART_SORT_BACK): in a
	/// Roblox client (part-sort-back) half-transparent Neon plates 3.01 studs in front of a half-clear
	/// blue SurfaceGui of ZOffset 3 draw under it and 3.03 in front over it, where particle squares
	/// already draw over it from 2.93; and a plate 0.09 studs in front of a red particle square draws under
	/// it, 0.11 in front over it.
	#[test]
	fn a_see_through_part_sorts_a_tenth_of_a_stud_behind_its_centre() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use glam::Affine3A;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint, ContentId, Enum, NumberRange, NumberSequence, NumberSequenceKeypoint, Vector2};

		let state = FixtureState::new("part-sort-back");
		let renderer = state.renderer();
		let white = state.path().join("white.png");
		crate::output::write_png(&white, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
		let white = file_uri(&white);
		let column = |index: usize| -3.0 + index as f32 * 2.0;
		const NEON: u32 = 288;
		// plates (studs in front of the face, colour) before a 0.002-stud plate 40 studs out holding a
		// half-clear SurfaceGui of ZOffset 3 (`gui`) or a red particle square at each plate's spot
		let scene = |gui: bool, plates: &[(f32, [u8; 3])]| {
			let mut model = ModelBuilder::new("Order");
			let face = model.part(&PartSpec { name: "Face".into(), size: Vec3::new(10.0, 4.0, 0.002), transparency: 1.0, cast_shadow: false, ..Default::default() });
			if gui {
				model.child(
					face,
					InstanceBuilder::new("SurfaceGui")
						.with_property("Face", Enum::from_u32(5))
						.with_property("CanvasSize", Vector2::new(200.0, 80.0))
						.with_property("LightInfluence", 0.0f32)
						.with_property("Brightness", 1.0f32)
						.with_property("ZOffset", 3.0f32),
				);
			}
			let red = Color3::new(1.0, 0.0, 0.0);
			for (index, (nearer, color)) in plates.iter().enumerate() {
				// kept at one place and size on screen however near
				let scale = (40.0 - nearer) / 40.0;
				let at = Vec3::new(column(index) * scale, 0.0, -nearer);
				model.part(&PartSpec { name: format!("Plate{index}"), cframe: Affine3A::from_translation(at), size: Vec3::new(0.8 * scale, 0.8 * scale, 0.01), color: *color, material: NEON, transparency: 0.5, cast_shadow: false, ..Default::default() });
				if !gui {
					let holder = model.part(&PartSpec { name: format!("Holder{index}"), cframe: Affine3A::from_translation(Vec3::new(column(index), 0.0, 0.0)), size: Vec3::splat(0.01), transparency: 1.0, cast_shadow: false, ..Default::default() });
					model.child(
						holder,
						InstanceBuilder::new("ParticleEmitter")
							.with_property("Texture", ContentId::from(white.clone()))
							.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, red), ColorSequenceKeypoint::new(1.0, red)] })
							.with_property("Size", NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 0.6, 0.0), NumberSequenceKeypoint::new(1.0, 0.6, 0.0)] })
							.with_property("Lifetime", NumberRange::new(5.0, 5.0))
							.with_property("Speed", NumberRange::new(0.0, 0.0))
							.with_property("Rate", 2.0f32)
							.with_property("LightEmission", 0.0f32)
							.with_property("LightInfluence", 0.0f32),
					);
				}
			}
			crate::scene::extract::extract(&model.into_document())
		};
		let request = ViewRequest { width: 160, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0, 0.0, 0.0], fov: 20.0 }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
		// each plate's pixel
		let pixels = |scene: &Scene, count: usize| -> Vec<[u8; 3]> {
			let camera = request.camera.place(None, request.width, request.height);
			let (image, _) = view_with_images(&renderer, scene, &request, filled_images(scene, &request, &|_, _, _, _| [0, 0, 255, 128]));
			let project = camera.view_projection(request.width as f32 / request.height as f32);
			(0..count)
				.map(|index| {
					let clip = project * Vec3::new(column(index), 0.0, 0.0).extend(1.0);
					let (x, y) = (((clip.x / clip.w * 0.5 + 0.5) * request.width as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * request.height as f32) as usize);
					let pixel = &image.rgba[(y * request.width as usize + x) * 4..][..3];
					[pixel[0], pixel[1], pixel[2]]
				})
				.collect()
		};
		// yellow plates against the GUI: over it, their yellow shows ((223, 223, 49)); under it, its blue
		// over their yellow makes a grey ((131, 131, 131) on a GPU, a level more green on the software
		// adapter), so green over blue is read with a margin
		let plates = [(3.01, [255, 255, 0]), (3.03, [255, 255, 0]), (2.9, [255, 255, 0]), (3.5, [255, 255, 0])];
		let seen = pixels(&scene(true, &plates), plates.len());
		let over: Vec<bool> = seen.iter().map(|pixel| pixel[1] as i32 - pixel[2] as i32 > 80).collect();
		assert_eq!(over, vec![false, true, false, true], "plates 3.01 / 3.03 / 2.9 / 3.5 studs before a GUI of ZOffset 3: {seen:?}");
		// blue plates before red squares: over one, their blue shows
		let plates = [(0.09, [0, 0, 255]), (0.11, [0, 0, 255]), (0.0, [0, 0, 255]), (0.5, [0, 0, 255])];
		let seen = pixels(&scene(false, &plates), plates.len());
		assert!(seen.iter().all(|pixel| pixel[0] > 60), "every square shows: {seen:?}");
		let over: Vec<bool> = seen.iter().map(|pixel| pixel[2] > 60).collect();
		assert_eq!(over, vec![false, true, false, true], "plates 0.09 / 0.11 / 0 / 0.5 studs before particle squares: {seen:?}");
	}

	/// An in-process r-interface's atlas left on the GPU makes GUI textures holding what the CPU makes of its pixels read back:
	/// every premultiplied value at every alpha (and values over their alpha too), in cells anywhere in the atlas.
	#[test]
	fn gui_textures_made_on_the_gpu_hold_what_the_cpu_makes() {
		let state = FixtureState::new("gui-on-gpu");
		let renderer = state.renderer();
		let gpu = renderer.gpu.clone();
		// the atlas as r-interface's frame target holds it: x the value, y the alpha
		let (width, height) = (256u32, 260u32);
		let drawn: Vec<u8> = (0..height).flat_map(|y| (0..width).flat_map(move |x| [x as u8, 255 - x as u8, ((x * 37 + y * 11) % 256) as u8, y.min(255) as u8])).collect();
		let atlas = gpu.device.create_texture(&wgpu::TextureDescriptor {
			label: Some("test atlas"),
			size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: wgpu::TextureFormat::Rgba8Unorm,
			usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
			view_formats: &[],
		});
		gpu.queue.write_texture(atlas.as_image_copy(), &drawn, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) }, wgpu::Extent3d { width, height, depth_or_array_layers: 1 });
		let atlas = Arc::new(atlas);
		let cells: [([u32; 2], (u32, u32)); 3] = [([0, 0], (256, 256)), ([13, 201], (40, 59)), ([255, 0], (1, 260))];
		let keys: Vec<GuiKey> = cells.iter().enumerate().map(|(index, (_, (w, h)))| GuiKey::new(index as u64, [*w as f32, *h as f32], 1.0, true)).collect();
		let images: Vec<r_interface::Image> = cells.iter().map(|(at, (w, h))| r_interface::Image { width: *w, height: *h, rgba: Vec::new(), texture: Some(r_interface::AtlasCell { atlas: atlas.clone(), at: *at }), stable: true, frames: None, letters: None }).collect();
		let textures = renderer.gui_textures_on_gpu(keys.iter().map(|key| (key, key.fit())).zip(&images)).expect("textures made");
		let direct_spec: Vec<AtlasCellSpec> = keys.iter().zip(&cells).map(|(key, (at, size))| ((key, key.fit()), *size, *at)).collect();
		let direct_textures = renderer.gui_textures_from_atlas(atlas.as_ref(), &direct_spec).expect("direct textures made");
		// what the CPU makes: r-interface's readback divides by alpha (its unpremultiply_table), GuiImage multiplies again
		let straight = |value: u8, alpha: u8| if alpha == 0 { value } else { ((value as u32 * 255 + alpha as u32 / 2) / alpha as u32).min(255) as u8 };
		for ((((at, (w, h)), texture), direct_texture), key) in cells.iter().zip(&textures).zip(&direct_textures).zip(&keys) {
			let mut rows = Vec::new();
			for y in at[1]..at[1] + h {
				for x in at[0]..at[0] + w {
					let index = ((y * width + x) * 4) as usize;
					let alpha = drawn[index + 3];
					rows.extend([straight(drawn[index], alpha), straight(drawn[index + 1], alpha), straight(drawn[index + 2], alpha), alpha]);
				}
			}
			let expected = GuiImage::from_rgba(*w, *h, rows).unwrap();
			let size = expected.size() as usize;
			let mut bytes = vec![0u8; size];
			for (piece, start) in expected.pieces() {
				let length = GUI_CHUNK.min(size - start);
				GuiImage::unpack(piece, &mut bytes[start..start + length]).unwrap();
			}
			let (layout, _) = GuiImage::layout(*w, *h, 1);
			let row = layout[0].2 as usize;
			let expected: Vec<u8> = bytes.chunks(row).take(*h as usize).flat_map(|line| line[..*w as usize * 4].to_vec()).collect();
			for (label, candidate) in [("on_gpu", texture), ("direct", direct_texture)] {
				let held = candidate.texture.held().expect("a texture of its own");
				let made = read_rgba(&gpu, &held.texture);
				let first = made.iter().zip(&expected).position(|(made, expected)| made != expected);
				assert!(first.is_none(), "{label} cell at {at:?}: texel {} differs: {:?} on the GPU, {:?} on the CPU", first.unwrap_or(0) / 4, &made[first.unwrap_or(0) / 4 * 4..][..4], &expected[first.unwrap_or(0) / 4 * 4..][..4]);
				assert_eq!(candidate.uv, texture_uv(key, &key.fit(), (*w, *h)), "{label} cell at {at:?}");
			}
		}
		// Single-cell origin (0, 0) from an oversized atlas reuses the cached bind group and recycles its output texture.
		let single_key = GuiKey::new(999, [128.0, 128.0], 1.0, true);
		let single_spec = [((&single_key, single_key.fit()), (128, 128), [0, 0])];
		let first = renderer.gui_textures_from_atlas(atlas.as_ref(), &single_spec).expect("first single cell").pop().unwrap();
		let first_tex = first.texture.held().expect("first held").texture.clone();
		let first_rgba = read_rgba(&gpu, &first_tex);
		drop(first);
		let second = renderer.gui_textures_from_atlas(atlas.as_ref(), &single_spec).expect("second single cell").pop().unwrap();
		let second_tex = second.texture.held().expect("second held").texture.clone();
		assert_eq!(first_tex, second_tex, "dropped premultiply GuiTexture should be recycled for matching size");
		assert_eq!(read_rgba(&gpu, &second_tex), first_rgba, "recycled single-cell output must match bit-for-bit");
		drop(second);
		renderer.release_idle();
		assert!(renderer.gui_uploads.premul_textures.lock().is_empty(), "release_idle must clear recycled premultiply textures");
		assert!(renderer.gui_uploads.premul_atlas.lock().is_none(), "release_idle must drop cached premultiply atlas bind group");
	}

	#[test]
	fn gui_images_keep_their_levels_through_files_and_pieces() {
		// odd sides and several pieces
		let (width, height) = (601u32, 377u32);
		let rgba: Vec<u8> = (0..width * height * 4).map(|index| (index.wrapping_mul(2654435761) >> 13) as u8).collect();
		let expected = gui_image(width, height, rgba.clone());
		assert_eq!(expected.levels.len(), 1, "no mips: a GUI is read at its 4x MSAA sample positions, level 0 alone");
		let image = GuiImage::from_rgba(width, height, rgba).unwrap();
		assert!(image.ends.len() > 1);
		let read = GuiImage::from_file(&image.file_bytes()).unwrap();
		assert!(GuiImage::from_file(&image.file_bytes()[..30]).is_none(), "a cut file is no image");
		let whole = image.file_bytes();
		assert!(GuiImage::from_file(&whole[..whole.len() - 1]).is_none(), "nor one a byte short");
		assert!(GuiImage::from_file(&[&whole[..], &[0]].concat()).is_none(), "nor one a byte long");
		let mut unpacked = vec![0u8; read.size() as usize];
		let mut rest = &mut unpacked[..];
		for (piece, start) in read.pieces() {
			let length = GUI_CHUNK.min(read.size() as usize - start);
			let (place, more) = rest.split_at_mut(length);
			GuiImage::unpack(piece, place).unwrap();
			rest = more;
		}
		let (layout, _) = GuiImage::layout(width, height, read.levels);
		assert_eq!(layout.len(), expected.levels.len());
		for ((w, h, row, offset), level) in layout.into_iter().zip(&expected.levels) {
			for y in 0..h as usize {
				let start = offset as usize + y * row as usize;
				assert_eq!(&unpacked[start..start + w as usize * 4], &level[y * w as usize * 4..(y + 1) * w as usize * 4], "level {w}x{h} row {y}");
			}
		}
	}

	#[test]
	fn keys_quantize_and_cap() {
		let key = GuiKey::new(7, [800.0, 600.0], 1.5, true);
		assert_eq!(key.canvas(), [800.0, 600.0]);
		assert_eq!(key.scale(), 1.5);
		assert_eq!(key.margin(), [0, 0]);
		assert_eq!(key.extent(), [0.0, 0.0, 1.0, 1.0]);
		// big canvases fit the largest texture, margins included
		for (canvas, clips) in [([4000.0, 4000.0], true), ([3000.0, 500.0], false), ([1400.0, 1400.0], false)] {
			let key = GuiKey::new(7, canvas, 1.5, clips);
			let (width, height) = r_interface::image_size(key.canvas(), key.scale(), key.margin());
			assert!(width.max(height) as f32 <= MAX_TEXTURE, "{canvas:?}: {width} x {height}");
		}
		assert_ne!(GuiKey::new(7, [100.0, 50.0], 1.5, true), GuiKey::new(7, [100.5, 50.0], 1.5, true));
		// a ScreenGui over a 4K view at GUI scale 1 keeps its own pixels, within one of r-interface's atlases
		let key = GuiKey::within(7, [3840.0, 2160.0], 1.0, true, MAX_SCREEN_TEXTURE);
		assert_eq!(key.scale(), 1.0);
		let (width, height) = r_interface::image_size(key.canvas(), key.scale(), key.margin());
		assert!(width as f32 <= MAX_SCREEN_TEXTURE && height == 2160, "{width} x {height}");
		// a SurfaceGui keeps every texel of its letters as far as an atlas holds them, and no more than MAX_TEXTURE of a finer image
		assert_eq!(GuiKey::surface(7, [1600.0, 900.0], 1.5, 1.5, true).scale(), 1.5);
		assert_eq!(GuiKey::surface(7, [3200.0, 1800.0], 1.5, 1.5, true).scale(), 0.75);
		let finer = GuiKey::surface(7, [1000.0, 600.0], 3.0, 1.5, true);
		assert!(finer.scale() > 1.5 && r_interface::image_size(finer.canvas(), finer.scale(), finer.margin()).0 as f32 <= MAX_TEXTURE, "{}", finer.scale());
		for (canvas, scale) in [([1600.0, 900.0], 1.5), ([2000.0, 2000.0], 1.5), ([700.0, 400.0], 3.0)] {
			let key = GuiKey::surface(7, canvas, scale, 1.5, false);
			let (width, height) = r_interface::image_size(key.canvas(), key.scale(), key.margin());
			assert!(width.max(height) as f32 <= key.largest(), "{canvas:?}: {width} x {height}");
		}
	}

	/// A GUI with nothing in it.
	fn bare_gui(path: &str, kind: GuiKind) -> Gui {
		Gui {
			path: path.into(),
			referent: rbx_dom_weak::types::Ref::none(),
			kind,
			content: Arc::new(Vec::new()),
			dom: None,
			base_content_hash: 0,
			content_hash: 0,
			local_files: Vec::new(),
			light_influence: 0.0,
			brightness: 1.0,
			always_on_top: false,
			max_distance: 0.0,
			clips: false,
			z_index_behavior: 1,
			viewports: Vec::new(),
			solid: None,
			scale_invariant: false,
			text: None,
			text_stroke: None,
			under: 0,
		}
	}

	#[test]
	fn batches_are_made_frame_by_frame() {
		let billboard = || GuiKind::Billboard(crate::scene::guis::BillboardGui { anchor: Vec3::ZERO, half_axes: [Vec3::ZERO; 3], size: [0.0; 4], size_offset: [0.0; 2], camera_offset: Vec3::ZERO, extents_offset: Vec3::ZERO, world_offset: Vec3::ZERO });
		let gui = |path: &str| Gui { clips: true, ..bare_gui(path, billboard()) };
		let guis: Vec<Gui> = (0..9).map(|index| gui(&format!("Gui{index}"))).collect();
		let content = Arc::new(Vec::new());
		let snaps: GuiSnaps = Arc::from([]);
		// 1000 x 1000 canvases at 1.5: 2.25 M device pixels, one to a batch of BATCH_PIXELS (4.2 M)
		let big = |content| GuiKey::new(content, [1000.0, 1000.0], 1.5, true);
		let small = |content| GuiKey::new(content, [100.0, 100.0], 1.5, true);
		let other_scale = |content| GuiKey::new(content, [100.0, 100.0], 2.0, true);
		let images = vec![
			(0, small(1), &guis[0], &content, &snaps),
			(0, other_scale(2), &guis[1], &content, &snaps),
			(0, small(3), &guis[2], &content, &snaps),
			(1, small(4), &guis[3], &content, &snaps),
			(1, big(5), &guis[4], &content, &snaps),
			(1, big(6), &guis[5], &content, &snaps),
			(3, small(7), &guis[6], &content, &snaps),
			// a GUI's own image and what draws over its ViewportFrame: one batch while they fit two
			(4, big(8), &guis[7], &content, &snaps),
			(4, big(9), &guis[7], &content, &snaps),
			(4, big(10), &guis[8], &content, &snaps),
		];
		let batches = frame_batches(images, &HashMap::new());
		let contents: Vec<Vec<u64>> = batches.iter().map(|(_, members, _)| members.iter().map(|(key, _, _, _)| key.content).collect()).collect();
		// a frame's GUIs never share a batch with another frame's, however much room is left
		assert_eq!(contents, vec![vec![1, 3], vec![2], vec![4, 5], vec![6], vec![7], vec![8, 9], vec![10]]);
		assert!(batches.iter().all(|(_, members, pixels)| *pixels <= BATCH_PIXELS || (*pixels <= 2 * BATCH_PIXELS && members.iter().all(|(_, gui, _, _)| std::ptr::eq(*gui, members[0].1)))));
	}

	#[test]
	fn a_framed_viewport_frame_is_planned_at_its_size_on_the_screen_under_what_draws_over_it() {
		// an emote's portrait: a BillboardGui 8 x 6 studs whose ViewportFrame fills 0.9 x 0.8 of it,
		// centred, a label over it
		use crate::render::camera::CameraSpec;
		use crate::scene::guis::{BillboardGui, Framed, Placement, Viewport};

		let billboard = BillboardGui { anchor: Vec3::ZERO, half_axes: [Vec3::ZERO; 3], size: [8.0, 0.0, 6.0, 0.0], size_offset: [0.0; 2], camera_offset: Vec3::ZERO, extents_offset: Vec3::ZERO, world_offset: Vec3::ZERO };
		let frame = Placement { size: [0.9, 0.0, 0.8, 0.0], position: [0.5, 0.0, 0.5, 0.0], anchor: [0.5, 0.5] };
		let framed = Framed { camera: [0.0, 0.0, 8.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 40.0, instance: None, over: Some((Arc::new(vec![1]), 99)), over_local_files: Vec::new(), gradient: None };
		let gui = Gui {
			base_content_hash: 7,
			content_hash: 7,
			viewports: vec![Viewport { placement: vec![frame], tint: [1.0; 4], scene: Arc::new(Scene::default()), kind: ViewportKind::Framed(framed), corner_radius: None, clips: Vec::new(), rotation: 0.0, frame: rbx_dom_weak::types::Ref::none() }],
			..bare_gui("Billboard", GuiKind::Billboard(billboard))
		};
		let scene = Scene { guis: vec![gui], ..Default::default() };
		let request = ViewRequest { width: 1280, height: 720, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -20.0], target: [0.0; 3], fov: 40.0 }, ..Default::default() };
		let camera = request.camera.place(None, request.width, request.height);
		let draws = plan(&scene, &camera, &request);
		let [framed] = draws[0].framed.as_slice() else {
			panic!("one framed ViewportFrame");
		};
		// (where it places itself: no image of the GUI says otherwise)
		let place = framed.place(&draws[0], &scene.guis[0].viewports[framed.viewport], None).expect("a frame of some size");
		assert!(place.rect.iter().zip([0.05, 0.1, 0.95, 0.9]).all(|(a, b)| (a - b).abs() < 1e-5), "{:?}", place.rect);
		// as tall as the frame shows (0.8 of 6 studs 20 studs off at a 40-degree field: 0.8 of 297 pixels),
		// at its own proportions (0.9 x 8 by 0.8 x 6 studs)
		let tall = 0.8 * (6.0 * 720.0 * 0.5 / 20f32.to_radians().tan() / 20.0).round();
		assert_eq!(place.size, ((tall.round() * 7.2 / 4.8).round() as u32, tall.round() as u32));
		// what draws over it: an image of its own, the GUI's canvas and scale
		assert_eq!(framed.over, Some(GuiKey { content: 99, ..draws[0].key }));
		assert_eq!(draws[0].keys().collect::<Vec<_>>(), [draws[0].key, GuiKey { content: 99, ..draws[0].key }]);
	}

	#[test]
	fn a_screen_guis_viewport_frame_is_planned_at_its_logical_size() {
		// a ScreenGui's ViewportFrame over the whole view and one over its right half, below the top bar in
		// a recording of play: each picture the frame's size in GUI pixels (its logical size, stretched over
		// the frame), at its proportions however wide
		use crate::render::camera::CameraSpec;
		use crate::scene::guis::{Framed, Placement, ScreenGui, Viewport};

		let framed = |size: [f32; 4], position: [f32; 4]| Viewport {
			placement: vec![Placement { size, position, anchor: [0.0, 0.0] }],
			tint: [1.0; 4],
			scene: Arc::new(Scene::default()),
			kind: ViewportKind::Framed(Framed { camera: [0.0, 0.0, 8.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 40.0, instance: None, over: None, over_local_files: Vec::new(), gradient: None }),
			corner_radius: None,
			clips: Vec::new(),
			rotation: 0.0,
			frame: rbx_dom_weak::types::Ref::none(),
		};
		let gui = |inset: bool| Gui {
			base_content_hash: 7,
			content_hash: 7,
			clips: true,
			viewports: vec![framed([1.0, 0.0, 1.0, 0.0], [0.0; 4]), framed([0.5, 0.0, 1.0, 0.0], [0.5, 0.0, 0.0, 0.0])],
			..bare_gui("PlayerGui.View", GuiKind::Screen(ScreenGui { display_order: -5, area: if inset { ScreenArea::BelowTopBar } else { ScreenArea::Whole } }))
		};
		// (744 GUI pixels tall: 1440 device pixels are 1.93 a GUI pixel, 112 of them the top bar's in play)
		for (width, height, inset, whole, half) in [(2560, 1440, false, (1323, 744), (661, 744)), (2560, 1440, true, (1323, 686), (661, 686)), (5120, 1440, false, (2048, 576), (1323, 744))] {
			let scene = Scene { guis: vec![gui(inset)], play: true, ..Default::default() };
			let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -20.0], target: [0.0; 3], fov: 40.0 }, ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			let draws = plan(&scene, &camera, &request);
			let [draw] = draws.as_slice() else {
				panic!("one ScreenGui");
			};
			let place = |framed: &FramedDraw| framed.place(draw, &scene.guis[0].viewports[framed.viewport], None).expect("a frame of some size");
			let sizes: Vec<(u32, u32)> = draw.framed.iter().map(|framed| place(framed).size).collect();
			// (5120 x 1440: the whole frame's 2646 x 744 GUI pixels drawn 2048 x 576, its proportions kept)
			assert_eq!(sizes, [whole, half], "{width} x {height}, inset {inset}");
			// (in the canvas of the whole view its image covers, from the top bar's foot down when inset)
			let top = if inset { 58.0 * draw.key.scale() / height as f32 } else { 0.0 };
			let rect = place(&draw.framed[1]).rect;
			assert!(rect.iter().zip([0.5, top, 1.0, 1.0]).all(|(a, b)| (a - b).abs() < 1e-5), "{rect:?}");
			assert!(draw.overlay && draw.screen == Some(-5));
		}
	}

	#[test]
	fn a_screen_viewport_tints_its_fill_and_world_once_when_the_tint_changes() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use crate::scene::extract::kept::KeptWalk;
		use crate::scene::playback::Changes;
		use rbx_dom_weak::types::{Color3, Enum, UDim, UDim2, Variant};
		use rbx_dom_weak::{InstanceBuilder, ustr};

		// ui-draw/viewportframe-basic, Default and TintOrange. A single full-screen frame
		// takes the solid path, so the renderer needs no external GUI process or seeded atlas.
		let state = FixtureState::new("screen-viewport-tint");
		let renderer = state.renderer();
		let (width, height) = (128u32, 96u32);
		let request = ViewRequest {
			width,
			height,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 },
			background: super::super::Background::Color([0.0, 0.0, 1.0]),
			bloom: false,
			gui_scale: Some(1.0),
			..Default::default()
		};
		let white = Color3::new(1.0, 1.0, 1.0);
		let orange = Color3::new(1.0, 160.0 / 255.0, 0.0);
		let mut model = ModelBuilder::new("View");
		let player = model.child(model.model, InstanceBuilder::new("PlayerGui"));
		let gui = model.child(player, InstanceBuilder::new("ScreenGui").with_property("ScreenInsets", Enum::from_u32(1)));
		let frame = model.child(
			gui,
			InstanceBuilder::new("ViewportFrame")
				.with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)))
				.with_property("BackgroundColor3", Color3::new(40.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0))
				.with_property("BorderSizePixel", 0i32)
				.with_property("BackgroundTransparency", 0.0f32)
				.with_property("ImageColor3", white)
				.with_property("Ambient", white)
				.with_property("LightColor", Color3::new(0.0, 0.0, 0.0))
				.with_property("CameraCFrame", cframe(glam::Affine3A::from_translation(glam::Vec3::Z * 10.0)))
				.with_property("CameraFieldOfView", 40.0f32),
		);
		let part = model.part(&PartSpec { size: glam::Vec3::new(4.0, 4.0, 0.2), color: [160, 190, 210], material: 272, cast_shadow: false, ..Default::default() });
		model.dom.transfer_within(part, frame);
		let mut doc = model.into_document();
		let mut kept = KeptWalk::new(&doc, false);
		let mut draw = |tint, background: f32, fade: f32| {
			let mut changes = Changes::default();
			for (name, value) in [
				("ImageColor3", Variant::Color3(tint)),
				("BackgroundTransparency", Variant::Float32(background)),
				("ImageTransparency", Variant::Float32(fade)),
			] {
				let properties = &mut doc.dom.get_by_ref_mut(frame).unwrap().properties;
				if properties.get(&ustr(name)) != Some(&value) {
					properties.insert(ustr(name), value);
					changes.props.push((frame, ustr(name)));
				}
			}
			kept.update_seen(&doc, &changes, None);
			let scene = kept.scene();
			assert_eq!(scene.guis.len(), 1);
			assert_eq!(scene.guis[0].viewports.len(), 1);
			let (images, stats) = renderer.render(scene, std::slice::from_ref(&request)).unwrap();
			assert!(stats.warnings.iter().all(|w| w.starts_with("nothing to frame")), "{:?}", stats.warnings);
			let rgb = |x: u32, y: u32| -> [u8; 3] {
				let i = ((y * width + x) * 4) as usize;
				images[0].rgba[i..i + 3].try_into().unwrap()
			};
			(rgb(8, 8), rgb(width / 2, height / 2), scene.guis[0].content_hash)
		};
		let plain = draw(white, 0.0, 0.0);
		let tinted = draw(orange, 0.0, 0.0);
		assert_eq!(plain.0, [40; 3]);
		assert_eq!(tinted.0, [40, 25, 0]);
		assert_ne!(plain.2, tinted.2);
		assert!(plain.1.iter().all(|&c| c > 80), "missing plate: {plain:?}");
		let green = (f32::from(plain.1[1]) * 160.0 / 255.0).round() as u8;
		assert!(tinted.1[0].abs_diff(plain.1[0]) <= 1 && tinted.1[1].abs_diff(green) <= 1 && tinted.1[2] == 0, "{plain:?} {tinted:?}");
		assert_eq!(draw(white, 0.0, 0.0), plain);
		let clear = draw(orange, 1.0, 0.0);
		let half = draw(orange, 1.0, 0.5);
		assert_eq!(half.0, clear.0);
		assert_eq!(half.2, clear.2);
		for ((a, b), c) in clear.1.into_iter().zip(clear.0).zip(half.1) {
			assert!((i32::from(a) + i32::from(b) - 2 * i32::from(c)).abs() <= 4, "{clear:?} {half:?}");
		}
	}

	/// A ScreenGui's ViewportFrame over the whole screen, as a portal arm is drawn: its world through its
	/// own camera, laid over the finished image at its ScreenGui's place among the others by DisplayOrder;
	/// a mesh at vertex alpha 0 hides what lies behind it in that world and is a hole through the picture
	/// to what is under the ScreenGui.
	#[test]
	fn a_screen_guis_viewport_frame_draws_its_world_over_the_screen() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Color3, Content, Enum, Matrix3, UDim, UDim2, Variant, Vector3};

		let state = FixtureState::new("screen-viewport");
		let renderer = state.renderer();
		let mask_mesh = state.path().join("mask.mesh");
		std::fs::write(&mask_mesh, super::super::vertex_colour_tests::quad_mesh([0, 0, 0, 0])).unwrap();
		let mask_uri = file_uri(&mask_mesh);
		let whole = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
		let (width, height) = (128u32, 64u32);
		// a cover over the screen's top half in a ScreenGui at `cover_order`; the frame's at -5
		let draw = |cover_order: i32| -> Vec<u8> {
			let mut model = ModelBuilder::new("Scene");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
			let view = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("View").with_property("ScreenInsets", Enum::from_u32(1)).with_property("DisplayOrder", -5i32));
			let frame = model.child(
				view,
				InstanceBuilder::new("ViewportFrame").with_property("Size", whole).with_property("BackgroundTransparency", 1.0f32).with_property("Ambient", Color3::new(1.0, 1.0, 1.0)).with_property("LightColor", Color3::new(0.0, 0.0, 0.0)),
			);
			let world = model.child(frame, InstanceBuilder::new("WorldModel"));
			// a red plate 4 studs square at the origin, the mask's quad over its +X half a stud nearer
			let plate = model.part(&PartSpec { name: "Plate".into(), size: glam::Vec3::new(4.0, 4.0, 0.2), color: [255, 0, 0], material: 272, cast_shadow: false, ..Default::default() });
			let mask = model.part(&PartSpec { class: "MeshPart", name: "Mask".into(), cframe: glam::Affine3A::from_translation(glam::Vec3::new(2.0, 0.0, 1.0)), size: glam::Vec3::new(4.0, 4.0, 0.05), color: [0, 0, 0], material: 272, cast_shadow: false, ..Default::default() });
			model.set(mask, "MeshContent", Content::from_uri(mask_uri.as_str()));
			model.set(mask, "InitialSize", Vector3::new(4.0, 4.0, 0.05));
			for part in [plate, mask] {
				model.dom.transfer_within(part, world);
			}
			let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 10.0), Matrix3::identity())).with_property("FieldOfView", 40.0f32));
			model.set(frame, "CurrentCamera", Variant::Ref(camera));
			model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Cover").with_property("ScreenInsets", Enum::from_u32(1)).with_property("DisplayOrder", cover_order));
			let scene = crate::scene::extract::extract(&model.into_document());
			assert_eq!(scene.guis.len(), 2, "{:?}", scene.warnings);
			// (a GUI pixel a pixel: the frame's picture the view's size)
			let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 }, background: super::super::Background::Color([0.0, 0.0, 1.0]), bloom: false, gui_scale: Some(1.0), ..Default::default() };
			// r-interface's images of the two ScreenGuis: the frame's without a background, transparent; the cover's
			// top half opaque white
			let images = filled_images(&scene, &request, &|draw, _, row, rows| if scene.guis[draw.gui].path.ends_with("Cover") && row < rows / 2 { [255; 4] } else { [0; 4] });
			let (image, stats) = view_with_images(&renderer, &scene, &request, images);
			// (the world itself is empty: the screen is the background's blue)
			assert!(stats.warnings.iter().all(|warning| warning.starts_with("nothing to frame")), "{:?}", stats.warnings);
			image.rgba
		};
		// a point of the frame's world on the screen (its camera is the view's): one stud is 8.8 pixels
		let focal = height as f32 * 0.5 / 20f32.to_radians().tan();
		let at = |image: &[u8], x: f32, y: f32| -> [u8; 3] {
			let (column, row) = ((width as f32 * 0.5 + x * focal / 10.0) as u32, (height as f32 * 0.5 - y * focal / 10.0) as u32);
			let index = ((row * width + column) * 4) as usize;
			[image[index], image[index + 1], image[index + 2]]
		};
		let red = |pixel: [u8; 3]| pixel[0] > 200 && pixel[1] < 40 && pixel[2] < 40;
		// the background's blue through the tone curve (184 of 255)
		let blue = |pixel: [u8; 3]| pixel[0] < 40 && pixel[1] < 40 && pixel[2] > 150;
		let white = |pixel: [u8; 3]| pixel.iter().all(|value| *value > 215);
		for (cover_order, cover_over) in [(0, true), (-10, false)] {
			let image = draw(cover_order);
			let case = format!("cover at DisplayOrder {cover_order}");
			// the plate where no mask hides it, over the screen; beside it and where the mask hides it the
			// screen shows through
			assert!(red(at(&image, -1.0, -1.0)), "{case}: the plate {:?}", at(&image, -1.0, -1.0));
			assert!(blue(at(&image, 1.0, -1.0)), "{case}: the mask's hole {:?}", at(&image, 1.0, -1.0));
			assert!(blue(at(&image, -3.0, -1.0)), "{case}: beside the plate {:?}", at(&image, -3.0, -1.0));
			// the top half: the cover over the picture, or under it and seen through the mask's hole
			let plate = at(&image, -1.0, 1.0);
			assert!(if cover_over { white(plate) } else { red(plate) }, "{case}: the plate under the cover {plate:?}");
			assert!(white(at(&image, 1.0, 1.0)), "{case}: the mask's hole over the cover {:?}", at(&image, 1.0, 1.0));
		}
	}

	/// A ScreenGui's ViewportFrame turned by its Rotation turns its picture with it, about the frame's centre, and
	/// its UIGradient mixes colours in squared values (fixtures/screen-guis.luau "vp-rotation" and "vp-shape" in a
	/// Roblox client: the turned frame 80.0 -> 99.2 % within 2 of 255, the gradient 15.6 -> 99.6 %).
	#[test]
	fn a_screen_guis_viewport_frame_turns_its_picture_and_mixes_its_gradient_as_a_client() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Color3, ColorSequence, ColorSequenceKeypoint, Enum, Matrix3, UDim, UDim2, Variant, Vector3};

		let state = FixtureState::new("screen-viewport-turn");
		let renderer = state.renderer();
		let (width, height) = (160u32, 160u32);
		// a frame 80 x 20 GUI pixels at the view's centre, holding a white plate wider than its picture under white
		// ambient light; turned 90 degrees, or shaded by a red-to-white UIGradient
		let draw = |rotation: f32, gradient: bool| -> Vec<u8> {
			let mut model = ModelBuilder::new("Scene");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
			let view = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("View").with_property("ScreenInsets", Enum::from_u32(1)));
			let frame = model.child(
				view,
				InstanceBuilder::new("ViewportFrame")
					.with_property("AnchorPoint", rbx_dom_weak::types::Vector2::new(0.5, 0.5))
					.with_property("Position", UDim2::new(UDim::new(0.5, 0), UDim::new(0.5, 0)))
					.with_property("Size", UDim2::new(UDim::new(0.0, 80), UDim::new(0.0, 20)))
					.with_property("BackgroundTransparency", 1.0f32)
					.with_property("Rotation", rotation)
					.with_property("Ambient", Color3::new(1.0, 1.0, 1.0))
					.with_property("LightColor", Color3::new(0.0, 0.0, 0.0)),
			);
			if gradient {
				model.child(frame, InstanceBuilder::new("UIGradient").with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, Color3::new(1.0, 0.0, 0.0)), ColorSequenceKeypoint::new(1.0, Color3::new(1.0, 1.0, 1.0))] }));
			}
			let world = model.child(frame, InstanceBuilder::new("WorldModel"));
			let plate = model.part(&PartSpec { name: "Plate".into(), size: glam::Vec3::new(40.0, 40.0, 0.2), color: [255, 255, 255], material: 272, cast_shadow: false, ..Default::default() });
			model.dom.transfer_within(plate, world);
			let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 10.0), Matrix3::identity())).with_property("FieldOfView", 40.0f32));
			model.set(frame, "CurrentCamera", Variant::Ref(camera));
			let scene = crate::scene::extract::extract(&model.into_document());
			assert_eq!(scene.guis.len(), 1, "{:?}", scene.warnings);
			let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 }, background: super::super::Background::Color([0.0, 0.0, 1.0]), bloom: false, gui_scale: Some(1.0), ..Default::default() };
			// r-interface's image of the ScreenGui: nothing of its own (the frame has no background)
			view_with_images(&renderer, &scene, &request, filled_images(&scene, &request, &|_, _, _, _| [0; 4])).0.rgba
		};
		let at = |image: &[u8], x: u32, y: u32| -> [u8; 3] {
			let index = ((y * width + x) * 4) as usize;
			[image[index], image[index + 1], image[index + 2]]
		};
		let white = |pixel: [u8; 3]| pixel.iter().all(|value| *value > 230);
		let blue = |pixel: [u8; 3]| pixel[0] < 40 && pixel[1] < 40 && pixel[2] > 150;
		let upright = draw(0.0, false);
		assert!(white(at(&upright, 110, 80)) && blue(at(&upright, 80, 110)), "upright: {:?} {:?}", at(&upright, 110, 80), at(&upright, 80, 110));
		// turned a quarter: 20 wide and 80 tall about the same centre
		let turned = draw(90.0, false);
		assert!(white(at(&turned, 80, 110)) && blue(at(&turned, 110, 80)), "turned: {:?} {:?}", at(&turned, 80, 110), at(&turned, 110, 80));
		// a quarter of the way across: green sqrt(0.25) of the white, not 0.25
		let shaded = draw(0.0, true);
		let quarter = at(&shaded, 60, 80);
		assert!(quarter[0] > 230 && (110..=145).contains(&quarter[1]), "a quarter across the gradient: {quarter:?}");
	}

	/// A 64 x 64 view filled by a ScreenGui's ViewportFrame (transparent background, over black) whose camera at
	/// (0, 0, 10) looks down -Z with a field of view of 40, of Ambient `ambient` and LightColor `light` (greys,
	/// sRGB 0..1), holding `parts`: the view's picture.
	fn frame_picture(name: &str, ambient: f32, light: f32, parts: &[crate::scene::build::PartSpec]) -> Vec<u8> {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::ModelBuilder;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Color3, Enum, Matrix3, UDim, UDim2, Variant, Vector3};

		let state = FixtureState::new(name);
		let renderer = state.renderer();
		let (width, height) = (64u32, 64u32);
		let mut model = ModelBuilder::new("Scene");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
		let view = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("View").with_property("ScreenInsets", Enum::from_u32(1)));
		let frame = model.child(
			view,
			InstanceBuilder::new("ViewportFrame")
				.with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)))
				.with_property("BackgroundTransparency", 1.0f32)
				.with_property("Ambient", Color3::new(ambient, ambient, ambient))
				.with_property("LightColor", Color3::new(light, light, light)),
		);
		let world = model.child(frame, InstanceBuilder::new("WorldModel"));
		for spec in parts {
			let part = model.part(spec);
			model.dom.transfer_within(part, world);
		}
		let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 10.0), Matrix3::identity())).with_property("FieldOfView", 40.0f32));
		model.set(frame, "CurrentCamera", Variant::Ref(camera));
		let scene = crate::scene::extract::extract(&model.into_document());
		let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, gui_scale: Some(1.0), ..Default::default() };
		view_with_images(&renderer, &scene, &request, filled_images(&scene, &request, &|_, _, _, _| [0; 4])).0.rgba
	}

	/// A part of `size` at `z`, of `color`, `material` and Transparency `transparency`, facing the frame's camera.
	fn frame_part(z: f32, size: f32, color: [u8; 3], material: u32, transparency: f32) -> crate::scene::build::PartSpec {
		crate::scene::build::PartSpec { name: "Plate".into(), cframe: glam::Affine3A::from_translation(glam::Vec3::new(0.0, 0.0, z)), size: glam::Vec3::new(size, size, 0.2), color, material, transparency, cast_shadow: false, ..Default::default() }
	}

	/// The red, green and blue at the middle of a 64 x 64 picture.
	fn middle(picture: &[u8]) -> [u8; 3] {
		let at = ((32 * 64 + 32) * 4) as usize;
		[picture[at], picture[at + 1], picture[at + 2]]
	}

	/// Neon in a ScreenGui's ViewportFrame emits 0.515 of what it emits in the world, and the little light every
	/// surface there shows beside it: a grey 0.5 plate (stored as 127) reads 230 of 255 and an orange one's blue,
	/// at 0, 6, as in a Roblox client (fixtures/screen-guis.luau "vp-neon-ladder", "vp-neon-zero"); half read
	/// 227, and the blue 0 before the floor.
	#[test]
	fn neon_in_a_viewport_frame_glows_as_in_a_client() {
		let grey = middle(&frame_picture("neon", 0.0, 0.0, &[frame_part(0.0, 20.0, [127, 127, 127], 288, 0.0)]));
		assert!((229..=231).contains(&grey[0]), "a grey 0.5 Neon plate in a frame reads {grey:?}, a client 230");
		let orange = middle(&frame_picture("neon-zero", 0.0, 0.0, &[frame_part(0.0, 20.0, [255, 127, 0], 288, 0.0)]));
		assert!((5..=7).contains(&orange[2]), "an orange Neon plate's blue in a frame reads {orange:?}, a client 6");
	}

	/// Every surface in a ViewportFrame's world shows a little light whatever its colour, the larger of it and its
	/// ambient: a black plate unlit reads 6 of 255 where the frame's background stays 0, a grey 0.05 one under an
	/// Ambient of 200 reads 10, not 12 (fixtures/screen-guis.luau "vp-floor" in a Roblox client: 5-6 and 10.2).
	#[test]
	fn a_viewport_frames_surfaces_show_a_little_light_whatever_their_colour() {
		let picture = frame_picture("floor", 0.0, 0.0, &[frame_part(0.0, 2.0, [0, 0, 0], 272, 0.0)]);
		let black = middle(&picture);
		assert!((5..=7).contains(&black[0]), "an unlit black plate in a frame reads {black:?}, a client 6");
		assert_eq!(&picture[..3], &[0, 0, 0], "the frame's background stays as it is");
		let dark = middle(&frame_picture("floor-ambient", 200.0 / 255.0, 0.0, &[frame_part(0.0, 20.0, [13, 13, 13], 272, 0.0)]));
		assert!((9..=11).contains(&dark[0]), "a grey 0.05 plate under an Ambient of 200 in a frame reads {dark:?}, a client 10");
	}

	/// Glass in a ViewportFrame blends as a Roblox client draws it at its lowest quality: in display values its lit
	/// surface at 1 - 2T (premultiplied before the square root) over what is behind at 2T, its Transparency a byte cut
	/// down. White Glass at T 0.25 before a black and a white plate under an Ambient of 200 reads 144 and 242 of 255
	/// in a client, at T 0.5 before the black one 20 (fixtures/screen-guis.luau "vp-glass-grid", "vp-glass-half");
	/// the world's rule read 100, 175 and 0.
	#[test]
	fn glass_in_a_viewport_frame_blends_as_in_a_client() {
		let glass = |name: &str, back: [u8; 3], transparency: f32| middle(&frame_picture(name, 200.0 / 255.0, 0.0, &[frame_part(0.0, 20.0, [255, 255, 255], 1568, transparency), frame_part(-2.0, 30.0, back, 272, 0.0)]))[0];
		for (name, back, transparency, client) in [("glass-black", [0, 0, 0], 0.25, 144u8), ("glass-white", [255, 255, 255], 0.25, 242), ("glass-half", [0, 0, 0], 0.5, 20)] {
			let shown = glass(name, back, transparency);
			assert!(shown.abs_diff(client) <= 4, "white Glass at T {transparency} before {back:?} in a frame reads {shown}, a client {client}");
		}
	}

	/// A Humanoid's name over its head is drawn over the finished image at the text size its distance gives, fading
	/// out over the last tenth of NameDisplayDistance, and not while a part stands between the camera and the head
	/// (the scene board's name-tags in a 0.751 client).
	#[test]
	fn a_humanoids_name_is_planned_as_a_client_draws_it() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::guis::TagPart;
		use rbx_dom_weak::InstanceBuilder;

		// a rig whose head's centre is at the origin, its own torso under it, and a board `blocked` between
		let scene = |blocked: bool| {
			let mut model = ModelBuilder::new("Scene");
			let rig = model.child(model.model, InstanceBuilder::new("Model").with_name("Rig"));
			for (name, at, size) in [("Head", glam::Vec3::ZERO, glam::Vec3::new(2.0, 1.0, 1.0)), ("Torso", glam::Vec3::new(0.0, -1.5, 0.0), glam::Vec3::new(2.0, 2.0, 1.0))] {
				let part = model.part(&PartSpec { name: name.into(), cframe: glam::Affine3A::from_translation(at), size, ..Default::default() });
				model.dom.transfer_within(part, rig);
			}
			model.child(rig, InstanceBuilder::new("Humanoid").with_property("Health_XML", 50.0f32));
			if blocked {
				model.part(&PartSpec { name: "Board".into(), cframe: glam::Affine3A::from_translation(glam::Vec3::new(0.0, 0.0, 5.0)), size: glam::Vec3::new(4.0, 4.0, 0.2), ..Default::default() });
			}
			crate::scene::extract::extract(&model.into_document())
		};
		let open = scene(false);
		let [gui] = open.guis.as_slice() else {
			panic!("one name tag: {:?}", open.guis.iter().map(|gui| &gui.path).collect::<Vec<_>>());
		};
		let GuiKind::NameTag(tag) = &gui.kind else {
			panic!("a name tag");
		};
		assert_eq!((tag.health, tag.contents.len()), (Some(0.5), 15), "half health: at each of three sizes the name, with its bar, the bar alone, its frame, its strip");
		let plan_at = |scene: &Scene, distance: f32| {
			let request = ViewRequest { width: 400, height: 300, camera: CameraSpec::LookAt { eye: [0.0, 0.0, distance], target: [0.0; 3], fov: 70.0 }, gui_scale: Some(1.0), ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			plan_with_skips(scene, &camera, &request)
		};
		for (distance, size, opacity) in [(10.0, 0, 1.0), (30.0, 1, 1.0), (60.0, 2, 1.0)] {
			let (draws, skipped) = plan_at(&open, distance);
			let [draw] = draws.as_slice() else {
				panic!("at {distance}: {skipped:?}");
			};
			assert!(draw.overlay && draw.screen.is_none() && draw.tag == Some((size, TagPart::NameAndBar)), "at {distance}: {:?}", draw.tag);
			assert!((1.0 - draw.params[2] - opacity).abs() < 0.01, "at {distance}: opacity {}", 1.0 - draw.params[2]);
			assert_eq!(draw.key.canvas(), tag.canvases[size]);
		}
		// fading: the name in a content of its own, its text at 0.6 (in 64ths) and its edge at 0.6 twice over, the bar in two layers
		let (draws, skipped) = plan_at(&open, 94.0);
		let parts: Vec<_> = draws.iter().map(|draw| draw.tag.expect("a tag")).collect();
		assert_eq!(parts, [TagPart::Name, TagPart::BarFrame, TagPart::BarStrip].map(|part| (2, part)), "{skipped:?}");
		let [name, frame, strip] = draws.as_slice() else {
			panic!("at 94: {skipped:?}");
		};
		let (opacity, content) = name.fading.as_ref().expect("a fading name");
		assert!((opacity - 0.6).abs() < 0.01 && name.params[2] == 0.0, "{opacity}");
		// (the bar in its two layers, each at the fade's opacity, on the name's canvas)
		for layer in [frame, strip] {
			assert!(layer.fading.is_none() && (layer.params[2] - 0.4).abs() < 0.01 && layer.key.canvas() == tag.canvases[2], "{:?}", layer.params);
		}
		let dom = rbx_binary::from_reader(content.as_slice()).unwrap();
		let label = dom.descendants().find(|instance| instance.class == "TextLabel").expect("its TextLabel");
		let transparency = |name: &str| match label.properties.get(&name.into()) {
			Some(rbx_dom_weak::types::Variant::Float32(value)) => *value,
			other => panic!("{name}: {other:?}"),
		};
		assert!((transparency("TextTransparency") - (1.0 - opacity)).abs() < 1e-5 && (transparency("TextStrokeTransparency") - (1.0 - 0.5 * opacity)).abs() < 1e-5);
		// the size goes by the point over the head: from above, 20.6 studs from the head and 19.1 from the point, the larger
		let above = ViewRequest { width: 400, height: 300, camera: CameraSpec::LookAt { eye: [0.01, 20.5, -2.0], target: [0.0; 3], fov: 45.0 }, gui_scale: Some(1.0), ..Default::default() };
		let (draws, _) = plan_with_skips(&open, &above.camera.place(None, 400, 300), &above);
		assert_eq!(draws.first().and_then(|draw| draw.tag).map(|(size, _)| size), Some(0), "seen from above");
		let (draws, skipped) = plan_at(&open, 101.0);
		assert!(draws.is_empty() && skipped.iter().any(|entry| entry.reason == "beyond NameDisplayDistance"), "{skipped:?}");
		let (draws, skipped) = plan_at(&scene(true), 10.0);
		assert!(draws.is_empty() && skipped.iter().any(|entry| entry.reason == "hidden behind a part"), "{skipped:?}");
	}


	/// With the local player a client recording names (`~Players`), name tags are drawn for its character:
	/// distances from its Head, a Viewer's limits and NameOcclusion its Humanoid's, its own name never, the bar
	/// fading by its own limit and shown past the name's; with no character, from the camera; a playback's
	/// Character sets move the viewer (fixtures/name-tags.luau "viewer" in a Roblox client).
	#[test]
	fn name_tags_are_drawn_for_the_recordings_local_player() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::guis::{SkippedGui, TagPart};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, Variant};

		// a rig whose head's centre is at `at` (a Humanoid with `humanoid`'s properties) in the scene's model
		let rig = |model: &mut ModelBuilder, name: &str, at: glam::Vec3, humanoid: InstanceBuilder| {
			let rig = model.child(model.model, InstanceBuilder::new("Model").with_name(name));
			for (part, offset, size) in [("Head", glam::Vec3::ZERO, glam::Vec3::new(2.0, 1.0, 1.0)), ("Torso", glam::Vec3::new(0.0, -1.5, 0.0), glam::Vec3::new(2.0, 2.0, 1.0))] {
				let part = model.part(&PartSpec { name: part.into(), cframe: glam::Affine3A::from_translation(at + offset), size, ..Default::default() });
				model.dom.transfer_within(part, rig);
			}
			model.child(rig, humanoid);
			rig
		};
		// the rig `Seen` at the origin and the local player's character `Me` with its Humanoid's properties,
		// its Head at `me`, a board between the camera (on +Z) and Seen's head when `blocked`; `local`: the
		// document names the local player (its Character Me, or none)
		let scene = |me: glam::Vec3, mine: InstanceBuilder, seen: InstanceBuilder, blocked: bool, local: Option<bool>| {
			let mut model = ModelBuilder::new("Scene");
			rig(&mut model, "Seen", glam::Vec3::ZERO, seen);
			let character = rig(&mut model, "Me", me, mine);
			if blocked {
				model.part(&PartSpec { name: "Board".into(), cframe: glam::Affine3A::from_translation(glam::Vec3::new(0.0, 0.0, 5.0)), size: glam::Vec3::new(4.0, 4.0, 0.2), ..Default::default() });
			}
			if let Some(with_character) = local {
				let root = model.dom.root_ref();
				let players = model.dom.insert(root, InstanceBuilder::new("Players").with_name("~Players"));
				let character = if with_character { character } else { rbx_dom_weak::types::Ref::none() };
				model.dom.insert(players, InstanceBuilder::new("Player").with_name("Player").with_property("Character", Variant::Ref(character)));
			}
			let mut document = model.into_document();
			document.play = true;
			document
		};
		let humanoid = || InstanceBuilder::new("Humanoid");
		let hurt = || InstanceBuilder::new("Humanoid").with_property("HealthDisplayType", Enum::from_u32(1));
		// the draws of Seen's tag (name and bar parts with their opacities) with the camera `distance` out on +Z
		let plan_seen = |document: &crate::scene::load::Document, distance: f32| -> (Vec<(TagPart, f32)>, Vec<SkippedGui>) {
			let scene = crate::scene::extract::extract(document);
			let request = ViewRequest { width: 400, height: 300, camera: CameraSpec::LookAt { eye: [0.0, 0.0, distance], target: [0.0; 3], fov: 70.0 }, gui_scale: Some(1.0), ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			let (draws, skipped) = plan_with_skips(&scene, &camera, &request);
			let seen = scene.guis.iter().position(|gui| gui.path.ends_with("Seen.Humanoid")).expect("Seen's tag");
			let parts = draws.iter().filter(|draw| draw.gui == seen).map(|draw| (draw.tag.expect("a tag").1, draw.fading.as_ref().map_or(1.0 - draw.params[2], |(opacity, _)| *opacity))).collect();
			(parts, skipped.into_iter().filter(|skip| skip.path.ends_with("Seen.Humanoid")).collect())
		};
		let near = |a: f32, b: f32| (a - b).abs() < 0.01;
		// the camera 15 studs out, the local character's Head 95 studs off: (100 - 95) / 10 = 0.5 (from the
		// camera the old law would draw it whole)
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 95.0), humanoid(), humanoid(), false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, opacity)] if near(*opacity, 0.5)), "{parts:?}");
		// its own name never shows, whatever the distance
		let document = scene(glam::Vec3::new(0.0, 0.0, -6.0), humanoid(), humanoid(), false, Some(true));
		let tags = crate::scene::extract::extract(&document);
		let request = ViewRequest { width: 400, height: 300, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 15.0], target: [0.0; 3], fov: 70.0 }, gui_scale: Some(1.0), ..Default::default() };
		let (_, skipped) = plan_with_skips(&tags, &request.camera.place(None, 400, 300), &request);
		assert!(skipped.iter().any(|skip| skip.path.ends_with("Me.Humanoid") && skip.reason == "the local character's own"), "{skipped:?}");
		// a Viewer's limit is the local character's NameDisplayDistance (50: 47 studs off 0.6); a Subject keeps its own
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 47.0), humanoid().with_property("NameDisplayDistance", 50.0f32), humanoid(), false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, opacity)] if near(*opacity, 0.6)), "{parts:?}");
		let subject = humanoid().with_property("DisplayDistanceType", Enum::from_u32(1)).with_property("NameDisplayDistance", 200.0f32);
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 150.0), humanoid(), subject, false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, opacity)] if near(*opacity, 1.0)), "{parts:?}");
		// the local character's NameOcclusion decides: OccludeAll hides the name behind the board, NoOcclusion and
		// EnemyOcclusion show it (the rig's own ignored)
		for (occlusion, shown) in [(2, false), (0, true), (1, true)] {
			let mine = humanoid().with_property("NameOcclusion", Enum::from_u32(occlusion));
			let seen = humanoid().with_property("NameOcclusion", Enum::from_u32(0));
			let (parts, skipped) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 30.0), mine, seen, true, Some(true)), 28.0);
			assert_eq!(!parts.is_empty(), shown, "NameOcclusion {occlusion}: {parts:?} {skipped:?}");
		}
		// the bar fades by HealthDisplayDistance on its own, and shows past the name's distance
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 47.0), humanoid().with_property("HealthDisplayDistance", 50.0f32), hurt(), false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, name), (TagPart::BarFrame, frame), (TagPart::BarStrip, strip)] if near(*name, 1.0) && near(*frame, 0.6) && near(*strip, 0.6)), "{parts:?}");
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 40.0), humanoid().with_property("NameDisplayDistance", 30.0f32), hurt(), false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Bar, bar)] if near(*bar, 1.0)), "{parts:?}");
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 40.0), humanoid(), hurt(), false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::NameAndBar, opacity)] if near(*opacity, 1.0)), "{parts:?}");
		// no character, and no local player at all: from the camera, (100 - 95) / 10
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 300.0), humanoid(), humanoid(), false, Some(false)), 95.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, opacity)] if near(*opacity, 0.5)), "{parts:?}");
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 300.0), humanoid(), humanoid(), false, None), 95.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, opacity)] if near(*opacity, 0.5)), "{parts:?}");
		// a playback's Character sets: Seen is the local character from 0.3 s (its own tag gone), Me again from 0.6
		let mut document = scene(glam::Vec3::new(0.0, 0.0, 95.0), humanoid(), humanoid(), false, Some(true));
		let playback: crate::scene::playback::Playback = serde_json::from_value(serde_json::json!({
			"actions": [
				{"at": 0.3, "set": {"Character": "Scene.Seen"}, "target": "~Players.Player"},
				{"at": 0.6, "set": {"Character": "Scene.Me"}, "target": "~Players.Player"}
			],
			"play": true
		}))
		.unwrap();
		for (time, shown) in [(0.2, true), (0.45, false), (0.7, true)] {
			let resolved = playback.resolve_at(&document, time).unwrap();
			let undo = resolved.apply_state(&mut document).unwrap();
			let (parts, skipped) = plan_seen(&document, 15.0);
			assert_eq!(!parts.is_empty(), shown, "at {time}: {parts:?} {skipped:?}");
			if !shown {
				assert!(skipped.iter().any(|skip| skip.reason == "the local character's own"), "at {time}: {skipped:?}");
			}
			undo.restore(&mut document);
		}
	}

	#[test]
	fn overflow_margins() {
		// a quarter of the canvas and 8 GUI pixels on each side, in whole device pixels
		let key = GuiKey::new(7, [200.0, 100.0], 1.5, false);
		assert_eq!(key.margin(), [87, 50]);
		let [left, top, right, bottom] = key.extent();
		assert!((left + 87.0 / 300.0).abs() < 1e-6 && (top + 50.0 / 150.0).abs() < 1e-6);
		assert!((right - 1.0 - 87.0 / 300.0).abs() < 1e-6 && (bottom - 1.0 - 50.0 / 150.0).abs() < 1e-6);
		assert_eq!(r_interface::image_size(key.canvas(), key.scale(), key.margin()), (300 + 174, 150 + 100));
	}

	/// Content past the margins: the key and the file's name stay the GUI's own; the image's fit says the rest, and its quad
	/// reaches out on that side alone, the canvas's pixels where they were.
	#[test]
	fn a_reach_moves_one_edge_of_the_quad_and_no_key() {
		for key in [GuiKey::new(7, [120.0, 40.0], 1.5, false), GuiKey::new(7, [66.0, 41.0], 3.0, false).with_glyph_scale(1.5)] {
			let name = key.file_name();
			let [left, top, right, bottom] = key.extent();
			// a canvas of 12 x 4 studs on its plane
			let at = |x: f32, y: f32| Vec3::new(5.0 + x * 12.0, 3.0 - y * 4.0, -2.0);
			let draw = GuiDraw {
				gui: 0,
				key,
				local_snaps: Arc::from([]),
				corners: [at(left, top), at(right, top), at(left, bottom), at(right, bottom)],
				normal: Vec3::Z,
				params: [0.0; 4],
				center: Vec3::ZERO,
				sort_offset: 0.0,
				overlay: false,
				screen: None,
				framed: Vec::new(),
				tag: None,
				fading: None,
				numbers: None,
			};
			assert_eq!(draw.corners_for(&key.fit_reaching([0.0; 4])), draw.corners, "a GUI that fits: the quad as planned");
			for side in 0..4 {
				let mut reach = [0.0; 4];
				reach[side] = 200.0;
				let fit = key.fit_reaching(reach);
				for (other, (margin, own)) in fit.margins.iter().zip(key.fit().margins).enumerate() {
					assert_eq!(*margin > own, other == side, "side {other} for a reach on {side}");
				}
				assert!(fit.margins[side] as f32 >= 200.0 * key.scale());
				let extent = fit.extent(key.canvas());
				let corners = draw.corners_for(&fit);
				for (corner, (x, y)) in corners.iter().zip([(0, 1), (2, 1), (0, 3), (2, 3)]) {
					assert!(corner.distance(at(extent[x], extent[y])) < 1e-4, "side {side}: {corner}");
				}
				// the texture's share of the canvas is the quad's
				let (width, height) = fit.size(key.canvas());
				let [u, v] = texture_uv(&key, &fit, (width, height));
				let across = (corners[1] - corners[0]).length() / 12.0 * key.canvas()[0] * fit.scale;
				let down = (corners[2] - corners[0]).length() / 4.0 * key.canvas()[1] * fit.scale;
				assert!((across - u * width as f32).abs() < 1e-2 && (down - v * height as f32).abs() < 1e-2);
			}
			assert_eq!((key.file_name(), name.contains("-overflow")), (name, true));
		}
		// one that clips has no margins whatever it is told
		let clips = GuiKey::new(7, [120.0, 40.0], 1.5, true);
		assert_eq!(clips.fit_reaching([500.0; 4]), clips.fit());
	}

	/// SurfaceGui.MaxDistance and BillboardGui.MaxDistance measure how far the panel is from the camera.
	/// The board is six studs ahead but eight to the side. Both its centre and its near face are over nine studs away.
	/// https://create.roblox.com/docs/reference/engine/classes/SurfaceGui#MaxDistance
	/// https://create.roblox.com/docs/reference/engine/classes/BillboardGui#MaxDistance
	#[test]
	fn orthographic_world_guis_use_the_camera_position_for_max_distance() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, UDim, UDim2};

		let request = ViewRequest { width: 400, height: 200, ..Default::default() };
		let camera = Camera::orthographic(glam::Affine3A::from_translation(Vec3::new(-8.0, 0.0, 6.0)), 20.0);
		let size = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
		for (limit, hidden) in [(9.0f32, 2), (11.0, 0), (0.0, 0)] {
			let mut model = ModelBuilder::new("Panels");
			let board = model.part(&PartSpec { size: Vec3::ONE, ..Default::default() });
			for gui in [InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(2)), InstanceBuilder::new("BillboardGui").with_property("Size", size)] {
				model.child(board, gui.with_property("MaxDistance", limit).with_child(InstanceBuilder::new("Frame").with_property("Size", size)));
			}
			let scene = crate::scene::extract::extract(&model.into_document());
			let (draws, skipped) = plan_with_skips(&scene, &camera, &request);
			assert_eq!((draws.len(), skipped.len()), (2 - hidden, hidden), "MaxDistance {limit}");
			assert!(skipped.iter().all(|skip| skip.reason == "beyond MaxDistance"));
		}
	}

	/// BillboardGui.Size combines a size in studs with a pixel offset. In an orthographic view
	/// of 20 studs over 200 pixels, four studs always span 40 pixels, even far from the camera.
	/// https://create.roblox.com/docs/reference/engine/classes/Camera#ProjectionType
	/// https://create.roblox.com/docs/reference/engine/classes/BillboardGui#Size
	#[test]
	fn orthographic_billboards_keep_their_stud_size_at_any_distance() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{UDim, UDim2};

		let mut model = ModelBuilder::new("Panels");
		let board = model.part(&PartSpec { size: Vec3::ONE, ..Default::default() });
		let size = UDim2::new(UDim::new(4.0, 6), UDim::new(2.0, 4));
		for overlay in [false, true] {
			model.child(
				board,
				InstanceBuilder::new("BillboardGui")
					.with_property("Size", size)
					.with_property("AlwaysOnTop", overlay)
					.with_property("ClipsDescendants", true)
					.with_child(InstanceBuilder::new("Frame")),
			);
		}
		let scene = crate::scene::extract::extract(&model.into_document());
		let request = ViewRequest { width: 400, height: 200, gui_scale: Some(2.0), supersample: 2, ..Default::default() };
		for away in [6.0, 8192.0] {
			let camera = Camera::orthographic(glam::Affine3A::from_translation(Vec3::Z * away), 20.0);
			let draws = plan(&scene, &camera, &request);
			assert_eq!(draws.len(), 2);
			assert_ne!(draws[0].overlay, draws[1].overlay);
			let projection = camera.view_projection(2.0);
			for draw in draws {
				let [a, _, _, b] = draw.corners.map(|corner| projection.project_point3(corner));
				let pixels = [(b.x - a.x) * 200.0, (a.y - b.y) * 100.0];
				assert_eq!(pixels.map(f32::round), [52.0, 28.0], "{away} studs, overlay {}: {pixels:?}", draw.overlay);
			}
		}
	}

	/// The scene board's billboards as a 0.751 client draws them, 404 pixels tall at GUI scale 1.5: the first and last column and
	/// row of pixels each panel covers, with how many of the pixel's four samples (3 takes alike).
	/// Source: studio-automation sim/refs-gui/sim-53d9d2c world-text/billboard-px-at-5, gui/billboard-frame, world-text/billboard-offset-world
	#[test]
	fn a_billboard_lies_on_a_grid_of_whole_gui_pixels_as_recorded() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{UDim, UDim2, Vector3};

		assert_eq!((whole_gui_rows(1116, Some(1.5)), whole_gui_rows(1620, Some(3.0)), whole_gui_rows(404, None)), (1.0, 1.0, 1.0));
		assert!((whole_gui_rows(404, Some(1.5)) - 403.5 / 404.0).abs() < 1e-6);
		assert_eq!(whole_gui_rows(1, Some(3.0)), 1.0, "a view under a GUI pixel tall");
		let size = |x: (f32, i32), y: (f32, i32)| UDim2::new(UDim::new(x.0, x.1), UDim::new(y.0, y.1));
		type Panel = ([f32; 3], [f32; 3], UDim2, (&'static str, Vector3), [(i32, u32); 4]);
		let panels: [Panel; 3] = [
			([0.0, 3.5, -5.0], [0.0, 3.5, 0.0], size((0.0, 220), (0.0, 50)), ("StudsOffset", Vector3::new(0.0, 3.0, 0.0)), [(156, 1), (487, 1), (164, 4), (238, 4)]),
			([0.0, 3.0, 8.0], [0.0, 2.5, 0.0], size((4.0, 0), (2.0, 0)), ("StudsOffset", Vector3::new(0.0, 3.0, 0.0)), [(228, 4), (416, 4), (107, 4), (201, 4)]),
			([5.0, 3.0, -7.0], [0.0, 2.5, 0.0], size((0.0, 220), (0.0, 50)), ("StudsOffsetWorldSpace", Vector3::new(2.0, 2.5, 0.0)), [(72, 1), (402, 4), (142, 4), (216, 4)]),
		];
		for (eye, target, size, (offset, studs), client) in panels {
			let mut model = ModelBuilder::new("Board");
			let holder = model.part(&PartSpec { cframe: glam::Affine3A::from_translation(Vec3::new(0.0, 0.5, 0.0)), size: Vec3::ONE, ..Default::default() });
			model.child(
				holder,
				InstanceBuilder::new("BillboardGui").with_property("Size", size).with_property(offset, studs).with_property("ClipsDescendants", true).with_child(
					InstanceBuilder::new("Frame").with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0))),
				),
			);
			let scene = crate::scene::extract::extract(&model.into_document());
			let request = ViewRequest { width: 644, height: 404, gui_scale: Some(1.5), camera: CameraSpec::LookAt { eye, target, fov: 55.246_2 }, ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			let draws = plan(&scene, &camera, &request);
			assert_eq!(draws.len(), 1);
			let to_view = camera.world.inverse();
			let focal = 202.0 / (55.246_2f32.to_radians() * 0.5).tan();
			let pixel = |corner: Vec3| {
				let seen = to_view.transform_point3(corner);
				[322.0 + seen.x / -seen.z * focal, 202.0 - seen.y / -seen.z * focal]
			};
			let ([left, top], [right, bottom]) = (pixel(draws[0].corners[0]), pixel(draws[0].corners[3]));
			let samples = |low: f32, high: f32, at: i32| [0.125, 0.375, 0.625, 0.875].iter().filter(|&&sample| (low..high).contains(&(at as f32 + sample))).count() as u32;
			let ends = |low: f32, high: f32| {
				let covered: Vec<(i32, u32)> = (low.floor() as i32 - 1..=high.ceil() as i32).map(|at| (at, samples(low, high, at))).filter(|&(_, count)| count > 0).collect();
				[covered[0], covered[covered.len() - 1]]
			};
			let ([a, b], [c, d]) = (ends(left, right), ends(top, bottom));
			assert_eq!([a, b, c, d], client, "{offset} from {eye:?}: {left} to {right}, {top} to {bottom}");
		}
	}

	#[test]
	fn big_billboards_keep_their_proportions() {
		// a billboard too big for a texture at the image's scale: its texture is drawn at a smaller
		// scale, and the quad still gives the canvas its whole pixels and the margins their share
		use crate::render::camera::CameraSpec;
		use crate::scene::guis::BillboardGui;

		let billboard = BillboardGui { anchor: Vec3::ZERO, half_axes: [Vec3::ZERO; 3], size: [24.0, 0.0, 12.0, 0.0], size_offset: [0.0; 2], camera_offset: Vec3::ZERO, extents_offset: Vec3::ZERO, world_offset: Vec3::ZERO };
		let gui = Gui { base_content_hash: 7, content_hash: 7, ..bare_gui("Billboard", GuiKind::Billboard(billboard)) };
		let scene = Scene { guis: vec![gui], ..Default::default() };
		let request = ViewRequest { width: 1644, height: 1116, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -8.0], target: [0.0; 3], fov: 70.0 }, ..Default::default() };
		let camera = request.camera.place(None, request.width, request.height);
		let draws = plan(&scene, &camera, &request);
		let key = draws[0].key;
		assert!(key.scale() < 1.5, "{}", key.scale());
		let focal = 1116.0 * 0.5 / 35f32.to_radians().tan();
		let quad = (draws[0].corners[1] - draws[0].corners[0]).length() * focal / 8.0;
		let canvas = (24.0 * focal / 8.0).round();
		let texture_canvas = key.canvas()[0] * key.scale();
		let texture = texture_canvas + 2.0 * key.margin()[0] as f32;
		assert!((canvas / quad - texture_canvas / texture).abs() < 1e-3, "{canvas} of {quad} on screen, {texture_canvas} of {texture} in the texture");
	}

	#[test]
	fn screen_guis_cover_the_view_below_the_top_bar() {
		// a fade over the whole view and a HUD laid out below the top bar, in a recording of play (58 GUI
		// pixels) and in Studio's edit viewport (none); each drawn 1:1 into the image's pixels over the whole
		// view (a client clips none to its canvas), in the overlay layer, at the view's GUI scale (744 GUI
		// pixels tall, as billboards)
		use crate::render::camera::CameraSpec;
		use crate::scene::guis::ScreenGui;

		let screen = |name: &str, display_order: i32, area: ScreenArea| Gui {
			base_content_hash: display_order as u64,
			content_hash: display_order as u64,
			..bare_gui(&format!("PlayerGui.{name}"), GuiKind::Screen(ScreenGui { display_order, area }))
		};
		let request = ViewRequest { width: 1572, height: 862, supersample: 2, camera: CameraSpec::LookAt { eye: [2040.0, 2050.0, 2000.0], target: [2048.0; 3], fov: 70.0 }, ..Default::default() };
		let camera = request.camera.place(None, request.width, request.height);
		let pixel = |point: Vec3| {
			let clip = camera.view_projection(request.width as f32 / request.height as f32) * point.extend(1.0);
			((clip.x / clip.w + 1.0) * 0.5 * request.width as f32, (1.0 - clip.y / clip.w) * 0.5 * request.height as f32)
		};
		// and a bar in the top bar's band (TopbarSafeInsets: in a client the top 58 GUI pixels right of
		// Roblox's buttons, from 164; in Studio's edit viewport, which has none, the whole view)
		for play in [true, false] {
			let scene = Scene { guis: vec![screen("Transition", 3, ScreenArea::Whole), screen("Hud", 0, ScreenArea::BelowTopBar), screen("Bar", 1, ScreenArea::TopBar)], play, ..Default::default() };
			let draws = plan(&scene, &camera, &request);
			assert_eq!(draws.len(), 3);
			let scale = draws[0].key.scale();
			assert!((scale - 862.0 / 744.0).abs() < 1e-3 && draws.iter().all(|draw| draw.overlay && draw.key.clips), "the view's scale, whatever the supersampling");
			assert_eq!((draws[0].screen, draws[1].screen, draws[2].screen), (Some(3), Some(0), Some(1)));
			let view = [1572.0 / scale, 862.0 / scale];
			let layouts = if play {
				[None, Some([0.0, 58.0, view[0], view[1] - 58.0]), Some([164.0, 0.0, view[0] - 164.0, 58.0])]
			} else {
				[None, None, None]
			};
			for (draw, layout) in draws.iter().zip(layouts) {
				let [width, height] = draw.key.canvas().map(|size| size * scale);
				assert!((width - 1572.0).abs() < 0.01 && (height - 862.0).abs() < 0.01, "canvas {width} x {height} at play {play}");
				let (left, upper) = pixel(draw.corners[0]);
				let (right, lower) = pixel(draw.corners[3]);
				// Within two steps of a 32-bit place. This camera lies past 2,048 studs along the world's y (2,050) and along two of
				// its own axes (2,143 and -2,222), so both a corner's place in the world and the view matrix's translation (the
				// camera's place turned by its axes) are rounded to 1/4,096 stud. The corners lie ten studs away, where a stud is
				// 61.6 pixels: one step is 0.015 pixels.
				assert!(left.abs() < 0.03 && upper.abs() < 0.03 && (right - 1572.0).abs() < 0.03 && (lower - 862.0).abs() < 0.03, "{left},{upper} - {right},{lower}");
				match (draw.key.inset(), layout) {
					(None, None) => {}
					(Some(found), Some(expected)) => assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-3), "laid out in {found:?}, not {expected:?}"),
					(found, expected) => panic!("laid out in {found:?}, not {expected:?} at play {play}"),
				}
			}
		}
		// the world's AlwaysOnTop GUIs far to near, then the ScreenGuis by DisplayOrder (a tie keeps the scene's order)
		let mut layer = vec![(Some(2), 0.0), (None, 4.0), (Some(1), 0.0), (None, 9.0), (Some(1), 1.0)];
		layer.sort_by(|a, b| overlay_order(*a, *b));
		assert_eq!(layer, vec![(None, 9.0), (None, 4.0), (Some(1), 0.0), (Some(1), 1.0), (Some(2), 0.0)]);
	}

	/// A ScreenGui's ViewportFrame in a recording of play lies where its ScreenGui is laid out: below the top bar
	/// (CoreUISafeInsets) or in its band right of Roblox's buttons (TopbarSafeInsets), in the canvas of the whole
	/// view its image covers.
	#[test]
	fn a_screen_guis_viewport_frame_lies_in_its_inset() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Enum, Matrix3, UDim, UDim2, Variant, Vector3};

		for (insets, origin) in [(2, [0.0, 58.0]), (3, [164.0, 0.0])] {
			let mut model = ModelBuilder::new("Scene");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
			let screen = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Hud").with_property("ScreenInsets", Enum::from_u32(insets)));
			let frame = model.child(
				screen,
				InstanceBuilder::new("ViewportFrame").with_property("Position", UDim2::new(UDim::new(0.0, 10), UDim::new(0.0, 20))).with_property("Size", UDim2::new(UDim::new(0.0, 100), UDim::new(0.0, 50))),
			);
			let world = model.child(frame, InstanceBuilder::new("WorldModel"));
			let part = model.part(&PartSpec { name: "Block".into(), ..Default::default() });
			model.dom.transfer_within(part, world);
			let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 10.0), Matrix3::identity())));
			model.set(frame, "CurrentCamera", Variant::Ref(camera));
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.play = true;
			let request = ViewRequest { width: 800, height: 600, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 }, gui_scale: Some(1.0), ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			let draws = plan(&scene, &camera, &request);
			let [draw] = draws.as_slice() else {
				panic!("one ScreenGui: {:?}", scene.warnings);
			};
			assert_eq!(draw.key.canvas(), [800.0, 600.0], "the whole view");
			let [framed] = draw.framed.as_slice() else {
				panic!("one framed ViewportFrame");
			};
			let expected = [(origin[0] + 10.0) / 800.0, (origin[1] + 20.0) / 600.0, (origin[0] + 110.0) / 800.0, (origin[1] + 70.0) / 600.0];
			let rect = framed.place(draw, &scene.guis[0].viewports[framed.viewport], None).expect("a frame of some size").rect;
			assert!(rect.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5), "ScreenInsets {insets}: {rect:?}, not {expected:?}");
		}
	}

	/// A Scene kept warm in SceneCache is not re-extracted when a local PNG referenced by one of its
	/// SurfaceGuis or BillboardGuis is rewritten on disk: `plan()` must re-stamp local files live so
	/// the GuiKey changes, and `r_interface::stage_local_files` must mark a moving file (A -> B -> A between
	/// plan and read) unstable so it is never kept under A's key.
	#[test]
	fn plan_stamps_local_gui_images_live_and_stage_rejects_moving_file() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Content, Enum, UDim, UDim2};

		let fixture = FixtureState::new("gui-live-plan");
		let dir = fixture.path();
		let sign = dir.join("sign.png");
		let png_a = b"PNG_BYTES_VERSION_A_1234";
		let png_b = b"PNG_BYTES_VERSION_B_9876";
		std::fs::write(&sign, png_a).unwrap();
		let sign_uri = file_uri(&sign);

		let mut model = ModelBuilder::new("SignModel");
		let part = model.part(&PartSpec { size: Vec3::new(4.0, 4.0, 1.0), ..Default::default() });
		let surface = model.child(part, InstanceBuilder::new("SurfaceGui").with_name("FrontSign").with_property("Face", Enum::from_u32(5)));
		model.child(surface, InstanceBuilder::new("ImageLabel").with_property("ImageContent", Content::from_uri(sign_uri.as_str())));
		let billboard = model.child(part, InstanceBuilder::new("BillboardGui").with_name("HeadSign").with_property("Size", UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0))));
		model.child(billboard, InstanceBuilder::new("ImageLabel").with_property("ImageContent", Content::from_uri(sign_uri.as_str())));
		let scene = crate::scene::extract::extract(&model.into_document());
		assert_eq!(scene.guis.len(), 2);

		let request = ViewRequest { width: 512, height: 512, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 40.0 }, ..Default::default() };
		let camera = request.camera.place(None, request.width, request.height);

		let draws_a = plan(&scene, &camera, &request);
		assert_eq!(draws_a.len(), 2);

		// Rewrite sign.png without re-extracting `scene` (as when SceneCache reuses it).
		std::fs::write(&sign, png_b).unwrap();
		let draws_b = plan(&scene, &camera, &request);
		assert_eq!(draws_b.len(), 2);
		for i in 0..2 {
			assert_ne!(draws_a[i].key, draws_b[i].key, "GUI {i} key must change live on same cached Scene");
		}

		// Deterministic A -> B -> A hook during staging: plan sees A, hook writes B before read,
		// so stage_local_files reads B while snapshot expects A -> stable must be false.
		std::fs::write(&sign, png_a).unwrap();
		let draws_for_race = plan(&scene, &camera, &request);
		let sign_for_hook = sign.clone();
		crate::render::set_test_read_hook(sign.clone(), move || {
			let _ = std::fs::write(&sign_for_hook, png_b);
		});
		let work = dir.join("work");
		let reqs: Vec<r_interface::Request> = draws_for_race
			.iter()
			.map(|d| r_interface::Request { content: scene.guis[d.gui].content.clone(), dom: None, canvas: d.key.canvas(), margins: d.key.fit().margins, z_index_behavior: scene.guis[d.gui].z_index_behavior, local_snaps: d.local_snaps.clone(), world: world_kind(&scene.guis[d.gui]), frames: 0, letters: false })
			.collect();
		let (staged_race, stable_race) = r_interface::stage_local_files(&reqs, &work);
		assert_eq!(stable_race, vec![false, false], "moving file between plan() and r-interface staging must be marked unstable");

		// Return to A without hook: now stable must be true, and the staged URI must differ from B's.
		std::fs::write(&sign, png_a).unwrap();
		let draws_settled = plan(&scene, &camera, &request);
		let reqs_settled: Vec<r_interface::Request> = draws_settled
			.iter()
			.map(|d| r_interface::Request { content: scene.guis[d.gui].content.clone(), dom: None, canvas: d.key.canvas(), margins: d.key.fit().margins, z_index_behavior: scene.guis[d.gui].z_index_behavior, local_snaps: d.local_snaps.clone(), world: world_kind(&scene.guis[d.gui]), frames: 0, letters: false })
			.collect();
		let (staged_a, stable_a) = r_interface::stage_local_files(&reqs_settled, &work);
		assert_eq!(stable_a, vec![true, true], "unchanged file must be marked stable");
		assert_ne!(staged_race.get(&sign), staged_a.get(&sign), "staged content-addressed path must change between B and A");

	}

	/// A GUI that failed transiently during video prefetch (reported in `guis.1` without being
	/// pinned in `self.gui_failures`) must still be retried at draw time and clear its stale
	/// skip reason once recovered.
	#[test]
	fn draw_time_retries_gui_that_failed_transiently_during_prefetch() {
		let (_fixture, renderer, scene, view, key) = sign("RetryGui");

		// Populate the renderer's GPU GUI cache as if the transient failure resolved before draw time.
		let image = Arc::new(GuiImage::from_rgba(4, 4, vec![255u8; 4 * 4 * 4]).unwrap());
		let mut textures = GuiTextures::new();
		let mut warn = Vec::new();
		let mut skipped = HashMap::new();
		renderer.upload_guis(vec![(key, image, true)], &mut textures, &mut warn, &mut skipped);
		assert!(renderer.gui_textures.get(&key).is_some());

		// Each render's views are read back before the next and before the device goes: dropped unread, the
		// renders were still running on a slow runner's software adapter when the test ended, and the device
		// gave up waiting for them (wgpu panics after 6.3 s).
		let finish = |(pending, mut stats): (Vec<crate::render::PendingView<'_>>, crate::render::RenderStats)| {
			for view in pending {
				view.finish(&mut stats).expect("the view read back");
			}
			stats
		};
		// Pass an empty ready map + a prefetch failure entry for `key`: draw-time retry must
		// pick up the recovered texture, draw the GUI, and leave `gui_report.skipped` empty.
		let prefetch_failed = (GuiTextures::new(), HashMap::from([(key, "transient prefetch error".to_string())]));
		let stats = finish(renderer.submit_views(&scene, std::slice::from_ref(&view), None, None, Some(prefetch_failed), None, None).expect("render with draw-time GUI retry"));
		assert_eq!(stats.guis, 1, "GUI must be drawn after draw-time retry recovers it");
		assert_eq!(stats.gui_report.drawn.len(), 1, "recovered GUI must appear in gui_report.drawn: {:?}", stats.gui_report);
		assert!(stats.gui_report.skipped.is_empty(), "recovered GUI must not remain in gui_report.skipped: {:?}", stats.gui_report);

		// Permanent/unrecoverable causes (missing r-interface or stale R_OBJECT_R_INTERFACE) must NOT be retried at
		// draw time even if the key is missing from `ready`.
		for cause in [
			R_INTERFACE_NOT_FOUND,
			"R_OBJECT_R_INTERFACE points at /no/such/r-interface, which is neither an r-interface program nor an r-interface checkout (expected cli/r-interface.mjs)",
		] {
			assert!(is_unrecoverable_gui_skip(cause));
			let unrecoverable = (GuiTextures::new(), HashMap::from([(key, cause.to_string())]));
			let stats = finish(renderer.submit_views(&scene, std::slice::from_ref(&view), None, None, Some(unrecoverable), None, None).expect("render skipping unrecoverable GUI retry"));
			assert_eq!(stats.guis, 0, "unrecoverable cause {cause:?} must not retry at draw time");
			assert!(stats.gui_report.drawn.is_empty());
			assert_eq!(stats.gui_report.skipped.len(), 1);
			assert_eq!(stats.gui_report.skipped[0].reason, cause);
		}
	}

	#[test]
	fn a_magnified_surface_gui_is_drawn_at_a_doubling_of_its_scale_past_the_screens() {
		let corners = |width: f32, height: f32| [Some(glam::Vec2::ZERO), Some(glam::Vec2::new(width, 0.0)), Some(glam::Vec2::new(0.0, height)), Some(glam::Vec2::new(width, height))];
		// a 32 x 24 canvas 1,024 pixels across: 32 device pixels a canvas pixel, drawn at 48
		assert_eq!(surface_scale([32.0, 24.0], corners(1024.0, 768.0), 1.0), 48.0);
		// at one device pixel a canvas pixel or smaller, at one texel a canvas pixel
		assert_eq!(surface_scale([32.0, 24.0], corners(32.0, 24.0), 1.0), 1.0);
		assert_eq!(surface_scale([300.0, 300.0], corners(40.0, 40.0), 1.0), 1.0);
		// a hair past it, 2; past 2, 3; past 3, 6; a corner behind the camera, 2
		assert_eq!(surface_scale([100.0, 100.0], corners(101.0, 100.0), 1.0), 2.0);
		assert_eq!(surface_scale([100.0, 100.0], corners(151.0, 100.0), 1.0), 2.0);
		assert_eq!(surface_scale([100.0, 100.0], corners(201.0, 100.0), 1.0), 3.0);
		assert_eq!(surface_scale([100.0, 100.0], corners(301.0, 100.0), 1.0), 6.0);
		assert_eq!(surface_scale([100.0, 100.0], [None, Some(glam::Vec2::ZERO), Some(glam::Vec2::ZERO), Some(glam::Vec2::ZERO)], 1.0), 2.0);
		// at a glyph scale of 1.5: up to 1.5 device pixels a canvas pixel at 1.5, then 2, 3, 6 as before
		assert_eq!(surface_scale([100.0, 100.0], corners(40.0, 40.0), 1.5), 1.5);
		assert_eq!(surface_scale([100.0, 100.0], corners(150.0, 100.0), 1.5), 1.5);
		assert_eq!(surface_scale([100.0, 100.0], corners(151.0, 100.0), 1.5), 2.0);
		assert_eq!(surface_scale([100.0, 100.0], corners(201.0, 100.0), 1.5), 3.0);
		assert_eq!(surface_scale([100.0, 100.0], corners(301.0, 100.0), 2.0), 6.0);
	}

	/// A SurfaceGui is laid out and its text rasterised at the view's device scale per canvas pixel whatever its image's
	/// scale, as a Roblox client draws it (fixtures/world-guis.luau "text" and "labels"), magnified or not; a BillboardGui
	/// is laid out at its image's scale. The glyph scale is part of the image's key and file, and an r-interface call (one glyph
	/// scale for its whole atlas) never mixes images of two glyph scales.
	#[test]
	fn a_surface_gui_is_laid_out_at_the_views_device_scale() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, UDim, UDim2, Vector2};

		let mut model = ModelBuilder::new("Board");
		let part = model.part(&PartSpec { name: "Board".into(), size: Vec3::new(16.0, 10.0, 1.0), ..Default::default() });
		let surface = model.child(part, InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(5)).with_property("CanvasSize", Vector2::new(64.0, 40.0)));
		model.child(surface, InstanceBuilder::new("TextLabel").with_property("Text", "HIl|Ag").with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0))));
		let billboard = model.child(part, InstanceBuilder::new("BillboardGui").with_property("Size", UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0))));
		model.child(billboard, InstanceBuilder::new("TextLabel").with_property("Text", "Name"));
		let scene = crate::scene::extract::extract(&model.into_document());
		let glyph_scales_at = |distance: f32, height: u32, gui_scale: Option<f32>| {
			let request = ViewRequest { width: 1644, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -distance], target: [0.0; 3], fov: 40.0 }, gui_scale, ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			let draws = plan(&scene, &camera, &request);
			let surface = draws.iter().find(|draw| matches!(scene.guis[draw.gui].kind, GuiKind::Surface(_))).expect("the SurfaceGui is drawn").key;
			let billboard = draws.iter().find(|draw| matches!(scene.guis[draw.gui].kind, GuiKind::Billboard(_))).expect("the BillboardGui is drawn").key;
			(surface, billboard)
		};
		let glyph_scales = |distance: f32| glyph_scales_at(distance, 1116, Some(1.0));
		// (the face half a stud nearer) a device pixel a canvas pixel or less: the image at 1; 1.48: at 2; 5.99: at 6
		for (distance, scale) in [(400.0, 1.0), (260.0, 2.0), (64.5, 6.0)] {
			let (surface, billboard) = glyph_scales(distance);
			assert_eq!((surface.scale(), surface.glyph_scale()), (scale, Some(1.0)), "{distance} studs off");
			assert_eq!(billboard.glyph_scale(), None, "a BillboardGui is laid out at its image's scale");
			assert!(surface.file_name().ends_with("-g1024.gui"), "{}", surface.file_name());
			assert!(!billboard.file_name().contains("-g"), "{}", billboard.file_name());
		}
		// the view's device scale: a 1116-pixel tall view's own 1.5 (Studio's DPI 144), `@2`, 1080's 1.45 to the
		// quarter, a small view's at least 1; the image's scale apart from it
		for (height, gui_scale, glyphs) in [(1116, None, 1.5), (1116, Some(2.0), 2.0), (1116, Some(1.25), 1.25), (1080, None, 1.5), (600, None, 1.0), (1116, Some(0.5), 1.0)] {
			let (surface, _) = glyph_scales_at(260.0, height, gui_scale);
			assert_eq!(surface.glyph_scale(), Some(glyphs), "{height} tall at {gui_scale:?}");
			assert!(r_interface::layout_step(surface.scale(), glyphs).is_some_and(|step| step <= 8), "{height} tall at {gui_scale:?}: {}", surface.scale());
		}
		assert!(glyph_scales_at(260.0, 1116, None).0.file_name().ends_with("-g1536.gui"));
		assert_eq!(surface_glyph_scale(f32::NAN), 1.0);

		// a SurfaceGui's image and a BillboardGui's at one scale: never in one r-interface call
		let gui = &scene.guis[0];
		let (content, snaps): (Arc<Vec<u8>>, GuiSnaps) = (Arc::new(Vec::new()), Arc::from([]));
		let plain = |content| GuiKey::new(content, [100.0, 100.0], SURFACE_SCALE, true);
		let images = vec![(0, plain(1), gui, &content, &snaps), (0, plain(2).with_glyph_scale(1.0), gui, &content, &snaps), (0, plain(3), gui, &content, &snaps), (0, plain(4).with_glyph_scale(1.0), gui, &content, &snaps)];
		let batches = frame_batches(images, &HashMap::new());
		let calls: Vec<(Option<f32>, Vec<u64>)> = batches.iter().map(|(_, members, _)| (members[0].0.glyph_scale(), members.iter().map(|(key, ..)| key.content).collect())).collect();
		assert_eq!(calls, vec![(None, vec![1, 3]), (Some(1.0), vec![2, 4])]);
		assert_ne!(plain(1), plain(1).with_glyph_scale(1.0));
		// a scale the texture capped (that canvas at 24, margins and all: 18.26) goes down onto its layout's grid
		let capped = GuiKey::new(7, [64.0, 40.0], 24.0, false);
		assert!(capped.scale() > 18.0 && r_interface::layout_step(capped.scale(), 1.0).is_none(), "{}", capped.scale());
		assert_eq!(capped.with_glyph_scale(1.0).scale(), 18.0);
		// one with a grid step of its own stays (a 3000-pixel canvas at 698/1024: every 349 device pixels)
		let big = GuiKey::new(7, [3000.0, 3000.0], SURFACE_SCALE, true);
		assert_eq!((big.with_glyph_scale(1.0).scale(), r_interface::layout_step(big.scale(), 1.0)), (big.scale(), Some(349)));
		// a SurfaceGui that does not clip: margins of whole canvas pixels (r_interface::alignment), so its canvas starts on its grid
		for scale in [1.5, 6.0] {
			let key = GuiKey::new(7, [66.0, 41.0], scale, false).with_glyph_scale(1.0);
			let align = r_interface::alignment(scale, Some(1.0));
			assert!(key.margin().iter().all(|margin| margin % align == 0), "{scale}: {:?}", key.margin());
			assert!(key.margin().iter().zip(GuiKey::new(7, [66.0, 41.0], scale, false).margin()).all(|(aligned, plain)| *aligned >= plain && *aligned < plain + align));
		}
	}

	#[test]
	fn a_surface_guis_mask_matches_the_depth_samples() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::guis::{Placement, Viewport};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, Vector2};

		let state = FixtureState::new("gui-depth-samples");
		let renderer = state.renderer();
		// At focal length 64 the clear holder fills the view from 8 studs away. A black
		// plate 4 studs away covers [32.5, 95.5) on both axes, in front of the red square.
		let mut model = ModelBuilder::new("Mask");
		let holder = model.part(&PartSpec { size: Vec3::new(16.0, 16.0, 0.5), transparency: 1.0, ..Default::default() });
		model.child(
			holder,
			InstanceBuilder::new("SurfaceGui")
				.with_property("Face", Enum::from_u32(5))
				.with_property("CanvasSize", Vector2::new(256.0, 256.0))
				.with_property("ClipsDescendants", true)
				.with_property("LightInfluence", 0.0f32),
		);
		model.part(&PartSpec { cframe: glam::Affine3A::from_translation(Vec3::new(0.0, 0.0, -4.0)), size: Vec3::new(63.0 / 16.0, 63.0 / 16.0, 0.5), color: [0; 3], ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.environment.global_shadows = false;
		scene.environment.brightness = 0.0;
		scene.environment.environment_specular_scale = 0.0;
		let mut rgba = vec![0; 256 * 256 * 4];
		// A second square in the clear distinguishes the two diagonal taps from four.
		for span in [65usize..191, 17..47] {
			for y in span.clone() {
				for x in span.clone() {
					rgba[(256 * y + x) * 4..][..4].copy_from_slice(&[128, 0, 0, 255]);
				}
			}
		}
		let image = Arc::new(GuiImage::from_rgba(256, 256, rgba).unwrap());
		let base = ViewRequest {
			width: 128,
			height: 128,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -8.25], target: [0.0; 3], fov: 90.0 },
			background: super::super::Background::Transparent,
			bloom: false,
			..Default::default()
		};
		let key = plan(&scene, &base.camera.place(None, 128, 128), &base)[0].key;
		let (mut textures, mut warnings, mut skipped) = (HashMap::new(), Vec::new(), HashMap::new());
		renderer.upload_guis(vec![(key, image, false)], &mut textures, &mut warnings, &mut skipped);
		assert!(warnings.is_empty() && textures.contains_key(&key), "{warnings:?}");

		let check = |scene: &Scene, quality, cap, expected_samples| {
			let window = !scene.guis[0].viewports.is_empty();
			let request = ViewRequest { quality: Some(quality), msaa: cap, ..base.clone() };
			let samples = super::super::view_samples(&request, renderer.two_samples);
			assert_eq!(samples, expected_samples);
			let (pending, mut stats) = renderer.submit_views(scene, std::slice::from_ref(&request), None, None, Some((textures.clone(), skipped.clone())), None, None).unwrap();
			let view = pending.into_iter().next().unwrap().finish(&mut stats).unwrap();
			let red = |x: usize, y: usize| view.rgba[(128 * y + x) * 4];
			let alpha = |x: usize, y: usize| view.rgba[(128 * y + x) * 4 + 3];
			assert!(red(16, 16) > 60 && red(64, 64) < 20, "the plate hides the central square");
			assert_eq!(alpha(64, 8), if window { 255 } else { 0 });
			let corners = [alpha(8, 8), alpha(23, 8)];
			let expected = if samples == 2 { [128, 0] } else { [64, 64] };
			assert!(corners.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 2), "{samples}x exposed corners: {corners:?}");
			if samples > 1 {
				// A reversed bit paints the unoccluded half instead (255); an unmasked average gives 191.
				for (x, y) in [(32, 64), (95, 64), (64, 32), (64, 95)] {
					let a = alpha(x, y);
					assert!(a.abs_diff(128) <= 2, "{samples}x window={window} at ({x}, {y}): alpha {a}");
				}
			}
		};
		let two_or_four = if renderer.two_samples { 2 } else { 4 };
		check(&scene, 16, 4, 1);
		check(&scene, 18, 4, 4);
		check(&scene, 17, 2, two_or_four);

		// A window elsewhere on the GUI must leave the square's mask intact.
		let mut world = ModelBuilder::new("Window");
		world.part(&PartSpec { size: Vec3::new(20.0, 20.0, 0.5), ..Default::default() });
		scene.guis[0].viewports.push(Viewport {
			placement: vec![Placement { size: [0.125, 0.0, 0.125, 0.0], position: [0.4375, 0.0, 0.0, 0.0], anchor: [0.0; 2] }],
			tint: [1.0; 4],
			scene: Arc::new(crate::scene::extract::extract(&world.into_document())),
			kind: ViewportKind::Window,
			corner_radius: None,
			clips: Vec::new(),
			rotation: 0.0,
			frame: rbx_dom_weak::types::Ref::new(),
		});
		check(&scene, 17, 2, two_or_four);
		check(&scene, 18, 4, 4);
	}

	/// What a Roblox client shows of GUIs in the world (fixtures/world-guis.luau; notes/render.md "GUIs"): a SurfaceGui
	/// facing the sun takes it with GlobalShadows on as without them, a PointLight lights a SurfaceGui beside it, a
	/// billboard seen against the sun takes 0.41 of it from behind with GlobalShadows on, and a SurfaceGui seen smaller
	/// than its image shows the coverage of 4x MSAA samples, not filtered texels.
	#[test]
	fn guis_in_the_world_are_lit_and_sampled_as_a_client_draws_them() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec, facing};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, Enum, UDim, UDim2, Vector2};

		let state = FixtureState::new("world-gui");
		let renderer = state.renderer();
		let sun = crate::render::environment::sun_direction(14.5, 0.0);
		// the sun alone (Brightness 2) or nothing at all, no fog
		let lighting = |scene: &mut Scene, brightness: f32, global_shadows: bool| {
			let environment = &mut scene.environment;
			(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
			(environment.clock_time, environment.geographic_latitude, environment.brightness, environment.global_shadows) = (14.5, 0.0, brightness, global_shadows);
			(environment.fog_color, environment.fog_start, environment.fog_end) = (Vec3::ZERO, 0.0, 100000.0);
		};
		// the view of `scene` with each GUI's image filled by `fill(column, row)`
		let draw = |scene: &Scene, request: &ViewRequest, fill: &dyn Fn(u32, u32) -> [u8; 4]| -> super::super::ViewImage {
			let images = filled_images(scene, request, &|_, column, row, _| fill(column, row));
			assert!(!images.is_empty(), "the GUI is planned");
			view_with_images(&renderer, scene, request, images).0
		};
		// the mean red level of the 3 x 3 pixels round where `at` lands in the view
		let level = |image: &super::super::ViewImage, request: &ViewRequest, at: Vec3| -> f32 {
			let camera = request.camera.place(None, request.width, request.height);
			let clip = camera.view_projection(request.width as f32 / request.height as f32) * at.extend(1.0);
			let (x, y) = ((((clip.x / clip.w) * 0.5 + 0.5) * request.width as f32) as i32, ((0.5 - (clip.y / clip.w) * 0.5) * request.height as f32) as i32);
			let mut sum = 0.0;
			for dy in -1..=1 {
				for dx in -1..=1 {
					sum += image.rgba[(((y + dy) as u32 * request.width + (x + dx) as u32) * 4) as usize] as f32;
				}
			}
			sum / 9.0
		};
		let surface = |model: &mut ModelBuilder, part: rbx_dom_weak::types::Ref, canvas: [f32; 2], light_influence: f32| {
			model.child(
				part,
				InstanceBuilder::new("SurfaceGui")
					.with_property("Face", Enum::from_u32(5))
					.with_property("CanvasSize", Vector2::new(canvas[0], canvas[1]))
					.with_property("LightInfluence", light_influence)
					.with_property("Brightness", 1.0f32),
			);
		};
		let white = |_: u32, _: u32| [255u8; 4];
		let view = |eye: Vec3, target: Vec3, fov: f32, width: u32| ViewRequest { width, height: 128, camera: CameraSpec::LookAt { eye: eye.into(), target: target.into(), fov }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };

		// a white SurfaceGui (LightInfluence 1) on a slab facing the sun, seen from near the sun
		let slab = |global_shadows: bool| {
			let mut model = ModelBuilder::new("Sun");
			let part = model.part(&PartSpec { name: "Slab".into(), cframe: facing(Vec3::ZERO, sun), size: Vec3::new(8.0, 8.0, 0.5), color: [0, 0, 0], material: 272, ..Default::default() });
			surface(&mut model, part, [100.0, 100.0], 1.0);
			let mut scene = crate::scene::extract::extract(&model.into_document());
			lighting(&mut scene, 2.0, global_shadows);
			scene
		};
		let request = view(sun * 30.0 + Vec3::new(0.0, 0.0, 0.5), Vec3::ZERO, 30.0, 128);
		let front = |global_shadows: bool| level(&draw(&slab(global_shadows), &request, &white), &request, sun * 0.25);
		let (open, shadows) = (front(false), front(true));
		assert!(open > 150.0, "a SurfaceGui facing the sun is lit ({open})");
		assert!((open - shadows).abs() <= 1.0, "with GlobalShadows a SurfaceGui facing the sun takes it as without them ({shadows} against {open})");

		// in the dark, a PointLight (Brightness 2, Range 16) 3 studs before a white SurfaceGui
		let mut model = ModelBuilder::new("Lamp");
		let part = model.part(&PartSpec { name: "Board".into(), size: Vec3::new(12.0, 6.0, 0.5), color: [0, 0, 0], material: 272, ..Default::default() });
		surface(&mut model, part, [200.0, 100.0], 1.0);
		let lamp = model.part(&PartSpec { name: "Lamp".into(), cframe: glam::Affine3A::from_translation(Vec3::new(0.0, 0.0, -3.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
		model.child(lamp, InstanceBuilder::new("PointLight").with_property("Brightness", 2.0f32).with_property("Range", 16.0f32).with_property("Color", Color3::new(1.0, 1.0, 1.0)));
		let mut scene = crate::scene::extract::extract(&model.into_document());
		lighting(&mut scene, 0.0, true);
		let request = view(Vec3::new(3.0, 2.0, -30.0), Vec3::ZERO, 30.0, 128);
		let lit = level(&draw(&scene, &request, &white), &request, Vec3::new(0.0, 0.0, -0.25));
		assert!(lit > 150.0, "a PointLight before a SurfaceGui lights it ({lit})");

		// a white billboard (LightInfluence 1) seen against the sun: its normal faces the camera, away from the sun
		let across = Vec3::Y.cross(sun).normalize();
		let against_at = |global_shadows: bool, diffuse: f32, brightness: f32| {
			let mut model = ModelBuilder::new("Behind");
			let anchor = model.part(&PartSpec { name: "Anchor".into(), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			let size = UDim2::new(UDim::new(4.0, 0), UDim::new(4.0, 0));
			model.child(anchor, InstanceBuilder::new("BillboardGui").with_property("Size", size).with_property("LightInfluence", 1.0f32).with_property("Brightness", 1.0f32));
			// (a block below it, so that GlobalShadows draw the sun's shadow maps)
			model.part(&PartSpec { name: "Caster".into(), cframe: glam::Affine3A::from_translation(Vec3::new(0.0, -12.0, 0.0)), size: Vec3::splat(4.0), color: [0, 0, 0], material: 272, ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			lighting(&mut scene, brightness, global_shadows);
			scene.environment.environment_diffuse_scale = diffuse;
			let request = view((across - sun * 0.8).normalize() * 25.0, Vec3::ZERO, 30.0, 128);
			level(&draw(&scene, &request, &white), &request, Vec3::ZERO)
		};
		let (open, shadows) = (against_at(false, 0.0, 2.0), against_at(true, 0.0, 2.0));
		assert!(open > 60.0, "a billboard seen against the sun is lit from behind ({open})");
		assert!((open - shadows).abs() <= 1.0, "with GlobalShadows a billboard takes the sun from behind as without them ({shadows} against {open})");
		// the light from behind gives way to the sky's as EnvironmentDiffuseScale rises (fixtures/quality-levels.luau
		// `guiback`: none at 1, the sky's own light all there is)
		let (sun_and_sky, sky_only) = (against_at(false, 1.0, 2.0), against_at(false, 1.0, 0.0));
		assert!((sun_and_sky - sky_only).abs() <= 1.0, "EnvironmentDiffuseScale 1: no light from behind ({sun_and_sky} against the sky's {sky_only})");

		// a white SurfaceGui on the far side of a 6-stud slab turned 150 degrees from the sun: with GlobalShadows it keeps
		// part of its back light, through the light grid's voxel sun (fixtures/world-guis.luau "backlit" in a client: 0.56
		// in squared values); the shadow maps read from behind lit it whole or black in patches
		let normal = (sun * 150f32.to_radians().cos() + across * 150f32.to_radians().sin()).normalize();
		let behind = |global_shadows: bool| {
			let mut model = ModelBuilder::new("Holder");
			let part = model.part(&PartSpec { name: "Slab".into(), cframe: facing(Vec3::ZERO, normal), size: Vec3::new(12.0, 2.0, 6.0), color: [0, 0, 0], material: 272, ..Default::default() });
			surface(&mut model, part, [600.0, 100.0], 1.0);
			let mut scene = crate::scene::extract::extract(&model.into_document());
			lighting(&mut scene, 2.0, global_shadows);
			let request = view((normal + across * 0.3).normalize() * 30.0, Vec3::ZERO, 30.0, 128);
			level(&draw(&scene, &request, &white), &request, normal * 3.0)
		};
		let (open, shadows) = (behind(false), behind(true));
		let kept = (shadows / open.max(1.0)).powi(2);
		assert!(open > 60.0 && (0.4..0.75).contains(&kept), "behind a 6-stud holder: {kept} of the back light ({shadows} against {open})");

		// an unlit SurfaceGui of one-texel black lines every third texel on white, seen 1.8 times smaller than its image (one texel a canvas pixel)
		let mut model = ModelBuilder::new("Lines");
		let part = model.part(&PartSpec { name: "Board".into(), size: Vec3::new(12.0, 4.0, 0.5), color: [0, 0, 0], material: 272, ..Default::default() });
		surface(&mut model, part, [300.0, 100.0], 0.0);
		let mut scene = crate::scene::extract::extract(&model.into_document());
		lighting(&mut scene, 0.0, false);
		// 300 canvas pixels over 12 studs, 1 / 1.8 device pixel each: the camera this far off
		let focal = 64.0 / 20f32.to_radians().tan();
		let request = view(Vec3::new(0.0, 0.0, -focal / (25.0 * 1.5 / 2.7)), Vec3::ZERO, 40.0, 256);
		let image = draw(&scene, &request, &|column, _| if column % 3 == 0 { [0, 0, 0, 255] } else { [255; 4] });
		let mut levels: Vec<u8> = (48..80u32).flat_map(|row| (98..158u32).map(move |column| (row, column))).map(|(row, column)| image.rgba[((row * 256 + column) * 4) as usize]).collect();
		levels.sort_unstable();
		levels.dedup();
		assert!(levels.len() <= 5, "each pixel shows 0-4 quarters of a line, as 4x MSAA samples of geometry do: {levels:?}");
		// (a pixel 1.8 texels wide holds the four samples over two of them: one to three quarters of a line)
		assert!(levels.len() >= 2, "lines of the image show: {levels:?}");

		// Put both edges of the opaque board through pixel centres. A black panel with
		// clear margins must cover the board's samples and leave the other samples clear.
		let mut edge = view(Vec3::new(0.0, 0.0, -0.25 - focal * 6.0 / 83.5), Vec3::ZERO, 40.0, 256);
		edge.quality = Some(17);
		edge.background = super::super::Background::Transparent;
		let camera = edge.camera.place(None, edge.width, edge.height);
		let key = plan(&scene, &camera, &edge)[0].key;
		let margin = key.margin();
		assert!(margin[0] > 0);
		let columns = r_interface::image_size(key.canvas(), key.scale(), margin).0;
		let panel = draw(&scene, &edge, &|column, _| if (margin[0]..columns - margin[0]).contains(&column) { [0, 0, 0, 255] } else { [0; 4] });
		for x in [44, 211] {
			let alpha = panel.rgba[(64 * 256 + x) * 4 + 3];
			assert!(alpha.abs_diff(128) <= 2, "level 17 panel edge at {x} covers half a pixel: {alpha}");
		}

		// The same lines as glyphs on a solid panel.
		// Supply the glyph texels directly so this exercises sampling without a font installation.
		// At 1.4 texels per pixel, x=130.5 lands at 228.5, the middle of a black column.
		// The outer two MSAA samples fall on white. At x=128.5 the centre reads 20% white.
		let mut model = ModelBuilder::new("Letters");
		let part = model.part(&PartSpec { size: Vec3::new(12.0, 4.0, 0.5), ..Default::default() });
		let gui = model.child(
			part,
			InstanceBuilder::new("SurfaceGui")
				.with_property("Face", Enum::from_u32(5))
				.with_property("CanvasSize", Vector2::new(300.0, 100.0))
				.with_property("ClipsDescendants", true)
				.with_property("LightInfluence", 0.0f32),
		);
		let full = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
		model.child(gui, InstanceBuilder::new("Frame").with_property("Size", full).with_property("BorderSizePixel", 0i32));
		model.child(gui, InstanceBuilder::new("TextLabel").with_property("Size", full).with_property("BackgroundTransparency", 1.0f32));
		let mut scene = crate::scene::extract::extract(&model.into_document());
		lighting(&mut scene, 0.0, false);
		let mut request = view(Vec3::new(0.0, 0.0, -0.25 - focal * 1.4 / (25.0 * 1.5)), Vec3::ZERO, 40.0, 256);
		request.gui_scale = Some(1.5);
		let glyphs = |column: u32, row: u32| {
			let value = match row {
				0..50 => 0,
				50..75 => 51,
				_ if column.is_multiple_of(3) => 0,
				_ => 255,
			};
			[value, value, value, 255]
		};
		let letters = draw(&scene, &request, &glyphs);
		let red = |x: usize, y: usize| letters.rgba[(y * 256 + x) * 4];
		let (black, grey) = (red(130, 42), red(128, 58));
		assert!(grey.saturating_sub(black) > 10, "reference bands: {black}, {grey}");
		assert!(red(130, 70).abs_diff(black) <= 2, "black at the glyph centre: {} against {black}", red(130, 70));
		assert!(red(128, 70).abs_diff(grey) <= 2, "a fifth white: {} against {grey}", red(128, 70));
		request.quality = Some(17);
		let at_17 = draw(&scene, &request, &glyphs);
		let red_17 = |x: usize, y: usize| at_17.rgba[(y * 256 + x) * 4];
		assert!(red_17(130, 70).abs_diff(red_17(130, 42)) <= 2, "level 17 black glyph centre");
		assert!(red_17(128, 70).abs_diff(red_17(128, 58)) <= 2, "level 17 filtered glyph centre");

		// a white SurfaceGui that does not clip (its quad reaching past the face by its margins) on a black part 6,000
		// studs out, seen at 75 degrees from near and far: drawn over the whole face (the face won over a third of it,
		// its f32 transforms tilted against the quad's: fixtures/world-guis.luau "sampling" P-fine-a75)
		let mut model = ModelBuilder::new("Far");
		let centre = Vec3::new(100.0, 20.0, 6000.0);
		let part = model.part(&PartSpec { name: "Board".into(), cframe: glam::Affine3A::from_translation(centre), size: Vec3::new(6.0, 6.0, 0.5), color: [0, 0, 0], material: 272, ..Default::default() });
		surface(&mut model, part, [300.0, 300.0], 0.0);
		let mut scene = crate::scene::extract::extract(&model.into_document());
		lighting(&mut scene, 0.0, false);
		let toward = Vec3::new(75f32.to_radians().sin(), 0.0, -75f32.to_radians().cos());
		for distance in [12.5, 18.7, 41.6] {
			let request = ViewRequest { width: 1644, height: 1116, camera: CameraSpec::LookAt { eye: (centre + toward * distance).into(), target: centre.into(), fov: 30.0 }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
			let image = draw(&scene, &request, &white);
			// the face's near side (canvas u from 0.03 to 0.3, its middle row): the canvas runs along -X
			let dark: Vec<f32> = [0.03f32, 0.1, 0.2, 0.3].iter().map(|u| level(&image, &request, centre + Vec3::new((0.5 - u) * 6.0, 0.0, -0.25))).filter(|level| *level < 150.0).collect();
			assert!(dark.is_empty(), "{distance} studs off at 75 degrees: the face shows through the GUI's near side ({dark:?})");
		}
	}

	/// GPU `gui_composite.wgsl` must produce byte-exact RGBA matching CPU `composite_overlays`
	/// across zero overlay alpha, opaque overlay, semi-transparent blending, zero base alpha,
	/// and rounding boundaries.
	#[test]
	fn gpu_gui_composite_matches_cpu_composite_byte_for_byte() {
		let state = FixtureState::new("gui-composite");
		let renderer = state.renderer();
		let device = &renderer.gpu.device;
		let queue = &renderer.gpu.queue;
		let (width, height) = (64u32, 64u32);
		let count = (width * height) as usize;
		let mut base = vec![0u8; count * 4];
		let mut overlay = vec![0u8; count * 4];
		for i in 0..count {
			let x = (i as u32) % width;
			let y = (i as u32) / width;
			let ba = match y % 4 {
				0 => 0u8,
				1 => 255u8,
				2 => ((x * 4) & 0xff) as u8,
				_ => ((x * 7 + y * 3) & 0xff) as u8,
			};
			let br = ((x * 13 + y * 5) & 0xff) as u8;
			let bg = ((x * 3 + y * 17) & 0xff) as u8;
			let bb = ((x * 19 + y * 11) & 0xff) as u8;
			base[i * 4..i * 4 + 4].copy_from_slice(&[br, bg, bb, ba]);

			let oa = match x % 5 {
				0 => 0u8,
				1 => 1u8,
				2 => 255u8,
				3 => 128u8,
				_ => ((y * 9 + x * 5) & 0xff) as u8,
			};
			// Premultiplied RGB <= alpha, as rendered into the overlay target
			let premul = |raw: u8| ((raw as u32 * oa as u32 + 127) / 255) as u8;
			let or = premul(((x * 23 + y * 7) & 0xff) as u8);
			let og = premul(((x * 11 + y * 29) & 0xff) as u8);
			let ob = premul(((x * 31 + y * 13) & 0xff) as u8);
			overlay[i * 4..i * 4 + 4].copy_from_slice(&[or, og, ob, oa]);
		}

		let make_tex = |label: &str, data: &[u8]| {
			let tex = device.create_texture(&wgpu::TextureDescriptor {
				label: Some(label),
				size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
				mip_level_count: 1,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format: OUTPUT_FORMAT,
				usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
				view_formats: &[],
			});
			queue.write_texture(
				wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
				data,
				wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
				wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
			);
			tex
		};
		let base_tex = make_tex("test base", &base);
		let overlay_tex = make_tex("test overlay", &overlay);
		let out_tex = device.create_texture(&wgpu::TextureDescriptor {
			label: Some("test out"),
			size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: OUTPUT_FORMAT,
			usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
			view_formats: &[],
		});
		let base_view = base_tex.create_view(&Default::default());
		let out_view = out_tex.create_view(&Default::default());
		let mut encoder = device.create_command_encoder(&Default::default());
		renderer.composite_overlay_layer(&mut encoder, &base_view, &overlay_tex, &out_view, &super::super::profile::Profile::new(&renderer.gpu));
		queue.submit([encoder.finish()]);
		let gpu_rgba = read_rgba(&renderer.gpu, &out_tex);

		let mut cpu_rgba = base;
		composite_overlays(&mut cpu_rgba, &overlay);
		assert_eq!(gpu_rgba.len(), cpu_rgba.len());
		let first = gpu_rgba.chunks_exact(4).zip(cpu_rgba.chunks_exact(4)).position(|(gpu, cpu)| gpu != cpu);
		assert!(first.is_none(), "texel {} differs: {:?} on the GPU, {:?} on the CPU", first.unwrap_or(0), &gpu_rgba[first.unwrap_or(0) * 4..][..4], &cpu_rgba[first.unwrap_or(0) * 4..][..4]);
	}

	/// Hold a real cache insertion across window draws. The normal resolver joins
	/// that insertion even for a solid fill, so this needs no external GUI service.
	#[test]
	fn window_does_not_wait_for_an_animated_surface() {
		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ClipKept};
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::{InstanceBuilder, types::Enum};
		use std::sync::mpsc;

		let fixture = FixtureState::new("window-guis");
		let renderer = fixture.renderer();
		let mut model = ModelBuilder::new("Displays");
		let part = model.part(&PartSpec { size: Vec3::new(4.0, 4.0, 1.0), transparency: 1.0, ..Default::default() });
		let gui = model.child(part, InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(5)).with_property("AlwaysOnTop", true));
		model.child(gui, InstanceBuilder::new("Frame"));
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let views = [ViewRequest {
			width: 64,
			height: 64,
			msaa: 1,
			bloom: false,
			background: Background::Color([0.0; 3]),
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 50.0 },
			..Default::default()
		}];
		let mut kept = ClipKept::live();
		let complete = |scene: &Scene| renderer.render_kept(scene, &views, &ClipKept::live()).unwrap().0.remove(0).rgba;
		let window = |scene: &Scene, kept: &mut ClipKept| renderer.render_interactive(scene, &views, kept).unwrap().0.remove(0).rgba;
		scene.guis[0].solid = Some([255, 0, 0, 255]);
		let first = complete(&scene);
		assert!(window(&scene, &mut kept) == first);
		let GuiKind::Surface(board) = &mut scene.guis[0].kind else { panic!() };
		board.cframe.translation.x += 1.0;
		board.size.y *= 0.5;
		let moved = complete(&scene);
		assert!(moved != first);
		scene.guis[0].base_content_hash ^= 1;
		let green = [0, 255, 0, 255];
		scene.guis[0].solid = Some(green);
		let camera = views[0].camera.place(None, 64, 64);
		let key = plan(&scene, &camera, &views[0])[0].key;
		let mut textures = GuiTextures::new();
		let image = Arc::new(GuiImage::from_rgba(1, 1, green.to_vec()).unwrap());
		renderer.upload_guis(vec![(key, image, false)], &mut textures, &mut Vec::new(), &mut HashMap::new());
		let texture = Arc::into_inner(textures.remove(&key).unwrap()).unwrap();
		let (started, ready) = mpsc::channel();
		let cache = &renderer.gui_textures;
		std::thread::scope(|scope| {
			// Drop the sender before the scope joins the loader if a draw panics.
			let (release, held) = mpsc::channel();
			let load = scope.spawn(move || {
				cache.get_or_load(&key, || {
					started.send(()).unwrap();
					let _ = held.recv();
					Ok(texture)
				}).unwrap();
			});
			ready.recv().unwrap();
			assert!(window(&scene, &mut kept) == moved);
			assert!(renderer.try_capture_interactive(&scene, views[0].clone(), &mut kept).unwrap().is_none());
			let mut cold = ClipKept::live();
			let blank = window(&scene, &mut cold);
			assert!(blank != moved);
			scene.guis[0].max_distance = 1.0;
			assert!(window(&scene, &mut cold) == blank);
			scene.guis[0].max_distance = 0.0;
			release.send(()).unwrap();
			load.join().unwrap();
		});
		let current = complete(&scene);
		assert!(current != moved);
		assert!(window(&scene, &mut kept) == current);
	}

	/// A display with a ViewportFrame changes its image and what it draws over
	/// the frame on every draw. It must stay in view between two atlases, its
	/// image and overlay of one moment, its world the current one.
	#[test]
	fn window_keeps_a_viewport_display_between_atlases() {
		use crate::scene::guis::{Framed, Placement, Viewport, ViewportKind};
		use std::sync::mpsc;

		let (_fixture, renderer, mut scene, view, camera) = display("viewport-display");
		let image = || Arc::new(GuiImage::from_rgba(1, 1, vec![255; 4]).unwrap());
		// (each frame itself, the same from draw to draw)
		let ids = [rbx_dom_weak::types::Ref::new(), rbx_dom_weak::types::Ref::new()];
		let frames = |count: u64, over: u64| -> Vec<Viewport> {
			(0..count)
				.map(|index| Viewport {
					kind: ViewportKind::Framed(Framed { camera: [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 70.0, instance: None, over: Some((Arc::new(Vec::new()), over)), over_local_files: Vec::new(), gradient: None }),
					placement: vec![Placement { size: [1.0, 0.0, 1.0, 0.0], position: [0.0; 4], anchor: [0.0; 2] }],
					tint: [1.0; 4],
					scene: Arc::new(Scene::default()),
					corner_radius: None,
					clips: Vec::new(),
					rotation: 0.0,
					frame: ids[index as usize],
				})
				.collect()
		};
		let loads = super::super::streaming::Loads::default();
		let mut window = WindowGuis::default();
		let now = Instant::now();
		let keys = |draw: &GuiDraw| draw.keys().collect::<Vec<_>>();
		let mut previous: Option<Vec<GuiKey>> = None;
		for frame in 0..4u64 {
			scene.guis[0].base_content_hash = 100 + frame;
			scene.guis[0].content_hash = 100 + frame;
			// (a second frame joins in the last draw: the first one's picture does not know it)
			scene.guis[0].viewports = frames(if frame == 3 { 2 } else { 1 }, 200 + frame);
			let mut plans = [plan(&scene, &camera, &view)];
			let current = keys(&plans[0][0]);
			assert_eq!(current.len(), if frame == 3 { 3 } else { 2 });
			let (textures, _, _) = window.resolve(&renderer, &scene, &mut plans, &loads, now);
			assert_eq!(plans[0].first().map(keys), previous, "draw {frame}");
			assert!(previous.iter().flatten().all(|key| textures.contains_key(key)));
			assert!(plans[0].iter().all(|draw| draw.framed.len() == scene.guis[0].viewports.len()), "every world stays in view");
			// (the atlas worker's answer: this draw's images)
			window.pending.take().expect("asked for");
			let mut made = GuiTextures::new();
			renderer.upload_guis(current.iter().map(|key| (*key, image(), false)).collect(), &mut made, &mut Vec::new(), &mut HashMap::new());
			let (send, receive) = mpsc::channel();
			send.send((made, Vec::new(), HashMap::new())).unwrap();
			window.pending = Some(receive);
			previous = Some(current);
		}
	}

	/// An image the GPU cache does not keep (drawn without some of its fonts)
	/// stays up in a window, and is not asked for again, until its GUI changes.
	#[test]
	fn window_holds_an_image_the_cache_does_not_keep() {
		use std::sync::mpsc;

		let (_fixture, renderer, mut scene, view, camera) = display("unkept-gui");
		let loads = super::super::streaming::Loads::default();
		let mut window = WindowGuis::default();
		let now = Instant::now();
		scene.guis[0].base_content_hash = 1;
		scene.guis[0].content_hash = 1;
		let key = plan(&scene, &camera, &view)[0].key;
		// (the atlas worker's answer: an image not to be kept)
		let mut made = GuiTextures::new();
		let image = Arc::new(GuiImage::from_rgba(1, 1, vec![255; 4]).unwrap());
		renderer.upload_guis(vec![(key, image, false)], &mut made, &mut Vec::new(), &mut HashMap::new());
		let (send, receive) = mpsc::channel();
		send.send((made, Vec::new(), HashMap::new())).unwrap();
		window.pending = Some(receive);
		for frame in 0..3 {
			let mut plans = [plan(&scene, &camera, &view)];
			let (textures, _, _) = window.resolve(&renderer, &scene, &mut plans, &loads, now);
			assert_eq!(plans[0].first().map(|draw| draw.key), Some(key), "draw {frame}");
			assert!(textures.contains_key(&key), "draw {frame}");
			assert!(window.pending.is_none(), "asked for again in draw {frame}");
		}
		assert!(renderer.gui_textures.get(&key).is_none());
		scene.guis[0].base_content_hash = 2;
		scene.guis[0].content_hash = 2;
		window.resolve(&renderer, &scene, &mut [plan(&scene, &camera, &view)], &loads, now);
		assert!(window.unkept.is_empty() && window.pending.is_some(), "a changed GUI is asked for");
	}

	/// Every update misses. Each completed atlas must still be shown while
	/// the next one is in flight, however long that takes. One whose update
	/// fails stays through the age limit but never beyond it.
	#[test]
	fn window_publishes_intermediate_animation_frames() {
		use std::sync::mpsc;

		let (_fixture, renderer, mut scene, view, camera) = display("gui-animation");
		let loads = super::super::streaming::Loads::default();
		let mut window = WindowGuis::default();
		let mut now = Instant::now();
		let mut previous = None;
		for frame in 0..8 {
			scene.guis[0].base_content_hash = frame;
			scene.guis[0].solid = Some([frame as u8, 0, 0, 255]);
			let mut plans = [plan(&scene, &camera, &view)];
			let current = plans[0][0].key;
			let (textures, warnings, failures) = window.resolve(&renderer, &scene, &mut plans, &loads, now);
			assert!(warnings.is_empty() && failures.is_empty());
			assert_eq!(plans[0].first().map(|draw| draw.key), previous);
			assert!(previous.is_none_or(|key| textures.contains_key(&key)));
			// Complete deterministically between two draws, without a sleep: the worker answers, or its end of the channel goes
			// with it.
			let done = window.pending.take().unwrap().recv().unwrap();
			let (send, receive) = mpsc::channel();
			send.send(done).unwrap();
			window.pending = Some(receive);
			now += if frame == 3 { MAX_PICTURE_AGE * 5 } else { Duration::from_millis(16) };
			previous = Some(current);
		}
		let published = now;
		for (frame, late) in [(100, MAX_PICTURE_AGE), (101, MAX_PICTURE_AGE + Duration::from_nanos(1))] {
			scene.guis[0].base_content_hash = frame;
			scene.guis[0].solid = Some([frame as u8, 0, 0, 255]);
			let mut plans = [plan(&scene, &camera, &view)];
			window.resolve(&renderer, &scene, &mut plans, &loads, published);
			// The worker's answer holds no image for it.
			let (send, receive) = mpsc::channel();
			send.send(Default::default()).unwrap();
			window.pending = Some(receive);
			scene.guis[0].base_content_hash = frame + 100;
			let mut plans = [plan(&scene, &camera, &view)];
			window.resolve(&renderer, &scene, &mut plans, &loads, published + late - Duration::from_millis(16));
			assert_eq!(plans[0].is_empty(), late > MAX_PICTURE_AGE, "{late:?}");
			window.pending = None;
		}
		scene.guis[0].clips = !scene.guis[0].clips;
		let mut plans = [plan(&scene, &camera, &view)];
		window.resolve(&renderer, &scene, &mut plans, &loads, now);
		assert!(plans[0].is_empty(), "a change in clipping needs a new picture");
		window.pending.take().unwrap().recv().unwrap();
	}

	/// `kick_world_guis` + `render_kept_with_guis` must produce byte-exact RGBA matching `render_kept`.
	#[test]
	fn kick_world_guis_matches_render_kept_byte_for_byte() {
		use crate::render::ClipKept;

		let (_fixture, renderer, scene, view, key) = sign("KickGui");
		let renderer = Arc::new(renderer);
		assert!(scene.guis[0].dom.is_some(), "SurfaceGui keeps its pruned GuiDom");
		let image = Arc::new(GuiImage::from_rgba(4, 4, [200u8, 120, 60, 255].repeat(16)).unwrap());
		let (mut textures, mut warn, mut skipped) = (GuiTextures::new(), Vec::new(), HashMap::new());
		renderer.upload_guis(vec![(key, image, true)], &mut textures, &mut warn, &mut skipped);
		assert!(warn.is_empty(), "{warn:?}");

		let kept_a = ClipKept::new();
		let (imgs_a, stats_a) = renderer.render_kept(&scene, std::slice::from_ref(&view), &kept_a).expect("render_kept");
		let kept_b = ClipKept::new();
		let pending = renderer.kick_world_guis(&scene, std::slice::from_ref(&view));
		assert!(pending.is_some(), "LookAt view kicks world GUIs ahead");
		let (imgs_b, stats_b) = renderer.render_kept_with_guis(&scene, std::slice::from_ref(&view), &kept_b, pending).expect("render_kept_with_guis");
		assert_eq!(stats_a.guis, 1);
		assert_eq!(stats_b.guis, 1);
		assert_eq!(imgs_a[0].rgba, imgs_b[0].rgba, "kick_world_guis must match render_kept byte-for-byte");
	}

	/// A kept image (ViewRequest::texture: r-interface play's window draws the world so) shows its AlwaysOnTop SurfaceGui as the
	/// same view read back does, pixel for pixel.
	#[test]
	fn a_kept_image_shows_its_always_on_top_guis_as_a_read_back_one() {
		use std::sync::Arc;

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ClipKept, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Enum;

		let fixture = FixtureState::new("kept-overlay");
		let renderer = fixture.renderer();
		let mut model = ModelBuilder::new("Board");
		let part = model.part(&PartSpec { name: "Hex".into(), size: Vec3::new(4.0, 4.0, 1.0), transparency: 1.0, ..Default::default() });
		let gui = model.child(part, InstanceBuilder::new("SurfaceGui").with_name("Hex").with_property("Face", Enum::from_u32(5)).with_property("AlwaysOnTop", true));
		model.child(gui, InstanceBuilder::new("Frame").with_property("BackgroundTransparency", 0.0f32));
		let scene = crate::scene::extract::extract(&model.into_document());
		let view = |texture: bool| ViewRequest {
			width: 64,
			height: 64,
			msaa: 1,
			bloom: false,
			texture,
			background: Background::Color([0.0, 0.0, 0.0]),
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 50.0 },
			..Default::default()
		};
		let camera = view(false).camera.place(scene.bounds(), 64, 64);
		let draws = plan(&scene, &camera, &view(false));
		assert!(draws.len() == 1 && draws[0].overlay, "one AlwaysOnTop SurfaceGui");
		let image = Arc::new(GuiImage::from_rgba(4, 4, [200u8, 120, 60, 255].repeat(16)).unwrap());
		let (mut textures, mut warn, mut skipped) = (GuiTextures::new(), Vec::new(), HashMap::new());
		renderer.upload_guis(vec![(draws[0].key, image, true)], &mut textures, &mut warn, &mut skipped);
		assert!(warn.is_empty(), "{warn:?}");
		let (read, _) = renderer.render_kept(&scene, &[view(false)], &ClipKept::live()).expect("a view read back");
		let (mut kept, stats) = renderer.render_kept(&scene, &[view(true)], &ClipKept::live()).expect("a kept view");
		assert_eq!(stats.guis, 1);
		let texture = kept.pop().and_then(|image| image.texture).expect("the kept image's texture");
		let shown = read_rgba(&renderer.gpu, &texture);
		assert!(read[0].rgba.chunks_exact(4).any(|pixel| pixel[..3] != [0, 0, 0]), "the GUI is in the read-back image (the part is see-through, the sky black)");
		assert_eq!(shown, read[0].rgba, "the kept image shows what the read-back one does");
		renderer.give_back(texture);
	}

	/// Where a frame of [`laid_out_frames`] has its background drawn (x, y, width, height in GUI pixels), the UIScale over it,
	/// and its part's colour.
	type LaidOutFrame = ([f32; 4], f32, [u8; 3]);

	/// The scenes of ViewportFrames placed by layout objects: a ScreenGui holding grey ViewportFrames, each frame's world a lit
	/// 4-stud part in a colour of its own seen from (0, 0, 10) at a field of 40 degrees, in an 800 x 600 view at a GUI pixel a
	/// pixel. With each one, where its frames' backgrounds are drawn by the documented rules of the layout objects (x, y,
	/// width, height in GUI pixels), the UIScale over each, and each one's part colour. The holders draw nothing.
	fn laid_out_frames(case: &str) -> (Scene, Vec<LaidOutFrame>) {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Color3, Enum, Matrix3, UDim, UDim2, Variant, Vector2, Vector3};

		const RED: [u8; 3] = [255, 0, 0];
		const BLUE: [u8; 3] = [0, 0, 255];
		let mut model = ModelBuilder::new("Scene");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
		let screen = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Slots"));
		let at = |x: i32, y: i32| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		let holder = |model: &mut ModelBuilder, position: UDim2, size: UDim2| {
			model.child(screen, InstanceBuilder::new("Frame").with_property("Position", position).with_property("Size", size).with_property("BackgroundTransparency", 1.0f32).with_property("BorderSizePixel", 0i32))
		};
		let frame = |model: &mut ModelBuilder, parent, name: &str, position: UDim2, size: UDim2, color: [u8; 3]| {
			let frame = model.child(
				parent,
				InstanceBuilder::new("ViewportFrame")
					.with_name(name)
					.with_property("Position", position)
					.with_property("Size", size)
					.with_property("BackgroundColor3", Color3::new(0.5, 0.5, 0.5))
					.with_property("BorderSizePixel", 0i32),
			);
			let part = model.part(&PartSpec { name: "Block".into(), size: glam::Vec3::splat(4.0), color, cast_shadow: false, ..Default::default() });
			model.dom.transfer_within(part, frame);
			let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 10.0), Matrix3::identity())).with_property("FieldOfView", 40.0f32));
			model.set(frame, "CurrentCamera", Variant::Ref(camera));
			frame
		};
		let list = |padding: i32| InstanceBuilder::new("UIListLayout").with_property("FillDirection", Enum::from_u32(0)).with_property("Padding", UDim::new(0.0, padding)).with_property("SortOrder", Enum::from_u32(0));
		let expected = match case {
			// placed by its own Position
			"control" => {
				frame(&mut model, screen, "Control", at(100, 100), at(120, 120), RED);
				vec![([100.0, 100.0, 120.0, 120.0], 1.0, RED)]
			}
			// a horizontal list sorted by name, padding 20: A first
			"list" => {
				let row = holder(&mut model, at(100, 100), at(400, 140));
				model.child(row, list(20));
				frame(&mut model, row, "B", at(0, 0), at(120, 120), RED);
				frame(&mut model, row, "A", at(0, 0), at(120, 120), BLUE);
				vec![([240.0, 100.0, 120.0, 120.0], 1.0, RED), ([100.0, 100.0, 120.0, 120.0], 1.0, BLUE)]
			}
			// two 120 px cells, cell padding 20, whatever the frames' own size
			"grid" => {
				let grid = holder(&mut model, at(100, 100), at(400, 140));
				model.child(grid, InstanceBuilder::new("UIGridLayout").with_property("CellSize", at(120, 120)).with_property("CellPadding", at(20, 20)).with_property("SortOrder", Enum::from_u32(0)));
				frame(&mut model, grid, "G1", at(0, 0), at(60, 60), RED);
				frame(&mut model, grid, "G2", at(0, 0), at(60, 60), BLUE);
				vec![([100.0, 100.0, 120.0, 120.0], 1.0, RED), ([240.0, 100.0, 120.0, 120.0], 1.0, BLUE)]
			}
			// padding left and top 20
			"padding" => {
				let padded = holder(&mut model, at(100, 100), at(200, 200));
				model.child(padded, InstanceBuilder::new("UIPadding").with_property("PaddingLeft", UDim::new(0.0, 20)).with_property("PaddingTop", UDim::new(0.0, 20)));
				frame(&mut model, padded, "Padded", at(0, 0), at(120, 120), RED);
				vec![([120.0, 120.0, 120.0, 120.0], 1.0, RED)]
			}
			// a 240 px frame in a container scaled by half: drawn 120 px, its world too
			"scale" => {
				let scaled = holder(&mut model, at(100, 100), at(240, 240));
				model.child(scaled, InstanceBuilder::new("UIScale").with_property("Scale", 0.5f32));
				frame(&mut model, scaled, "Scaled", at(0, 0), at(240, 240), RED);
				vec![([100.0, 100.0, 120.0, 120.0], 0.5, RED)]
			}
			// 160 x 80 squared by its constraint (FitWithinMaxSize): 80 x 80
			"aspect" => {
				let squared = frame(&mut model, screen, "Squared", at(100, 100), at(160, 80), RED);
				model.child(squared, InstanceBuilder::new("UIAspectRatioConstraint").with_property("AspectRatio", 1.0f32));
				vec![([100.0, 100.0, 80.0, 80.0], 1.0, RED)]
			}
			// a holder of no size of its own grown to its frame (AutomaticSize XY), anchored at its middle
			"automatic" => {
				let grown = holder(&mut model, at(400, 300), at(0, 0));
				model.set(grown, "AnchorPoint", Vector2::new(0.5, 0.5));
				model.set(grown, "AutomaticSize", Enum::from_u32(3));
				frame(&mut model, grown, "Held", at(0, 0), at(120, 120), RED);
				vec![([340.0, 240.0, 120.0, 120.0], 1.0, RED)]
			}
			// a row of slots in such a holder anchored at its bottom middle: 260 x 120 ending at the view's foot
			"row" => {
				let grown = holder(&mut model, at(400, 600), at(0, 0));
				model.set(grown, "AnchorPoint", Vector2::new(0.5, 1.0));
				model.set(grown, "AutomaticSize", Enum::from_u32(3));
				model.child(grown, list(20));
				frame(&mut model, grown, "R1", at(0, 0), at(120, 120), RED);
				frame(&mut model, grown, "R2", at(0, 0), at(120, 120), BLUE);
				vec![([270.0, 480.0, 120.0, 120.0], 1.0, RED), ([410.0, 480.0, 120.0, 120.0], 1.0, BLUE)]
			}
			other => panic!("no case {other}"),
		};
		let scene = crate::scene::extract::extract(&model.into_document());
		assert_eq!((scene.guis.len(), scene.guis[0].viewports.len()), (1, expected.len()), "{case}: {:?}", scene.warnings);
		(scene, expected)
	}

	const LAID_OUT_CASES: [&str; 8] = ["control", "list", "grid", "padding", "scale", "aspect", "automatic", "row"];

	/// The view of [`laid_out_frames`]: 800 x 600 over black, a GUI pixel a pixel.
	fn laid_out_view() -> ViewRequest {
		use crate::render::camera::CameraSpec;
		ViewRequest { width: 800, height: 600, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 }, background: super::super::Background::Color([0.0; 3]), bloom: false, gui_scale: Some(1.0), ..Default::default() }
	}

	/// Which of a [`laid_out_frames`] scene's frames a viewport is: by its part's colour.
	fn laid_out_index(viewport: &crate::scene::guis::Viewport, expected: &[LaidOutFrame]) -> usize {
		let color = viewport.scene.parts[0].color;
		expected.iter().position(|(_, _, own)| (glam::Vec3::new(own[0] as f32, own[1] as f32, own[2] as f32) / 255.0 - color).abs().max_element() < 0.01).expect("a frame of the case")
	}

	/// In an image of a [`laid_out_frames`] scene, each frame's grey background is where `expected` says, and its part's colour
	/// lies inside it alone: centred in it, as tall as the 4-stud face 8 studs off at 40 degrees shows in the frame (0.687 of
	/// it), so a world drawn at another place or size (a list's other slot, a scaled frame's full size) fails.
	fn assert_worlds_on_backdrops(rgba: &[u8], expected: &[LaidOutFrame], case: &str) {
		let width = 800usize;
		let pixel = |x: usize, y: usize| -> [i32; 3] { std::array::from_fn(|channel| rgba[(y * width + x) * 4 + channel] as i32) };
		let grey = |p: [i32; 3]| (p[0] - p[1]).abs() < 10 && (p[1] - p[2]).abs() < 10 && (100..160).contains(&p[0]);
		for ([x, y, w, h], _, color) in expected {
			let (x, y, w, h) = (*x as usize, *y as usize, *w as usize, *h as usize);
			// the background, its corners in and just outside them the view's black
			for (cx, cy) in [(x + 3, y + 3), (x + w - 4, y + 3), (x + 3, y + h - 4), (x + w - 4, y + h - 4)] {
				assert!(grey(pixel(cx, cy)), "{case}: the background of the frame at {x}, {y} at {cx}, {cy}: {:?}", pixel(cx, cy));
			}
			for (cx, cy) in [(x - 3, y + h / 2), (x + w + 2, y + h / 2), (x + w / 2, y.saturating_sub(3)), (x + w / 2, (y + h + 2).min(599))] {
				assert!(!grey(pixel(cx, cy)) || y + h >= 600, "{case}: past the frame at {x}, {y} at {cx}, {cy}: {:?}", pixel(cx, cy));
			}
			// its part: every pixel of its colour inside the frame, centred, at the frame's size
			let own = |p: [i32; 3]| (0..3).all(|channel| if color[channel] > 128 { p[channel] > 150 } else { p[channel] < 90 });
			let (mut low, mut high) = ([usize::MAX; 2], [0usize; 2]);
			for py in 0..600 {
				for px in 0..width {
					if own(pixel(px, py)) {
						(low, high) = ([low[0].min(px), low[1].min(py)], [high[0].max(px), high[1].max(py)]);
					}
				}
			}
			assert!(low[0] <= high[0], "{case}: no part of colour {color:?}");
			assert!(low[0] + 1 >= x && low[1] + 1 >= y && high[0] <= x + w && high[1] <= y + h, "{case}: the part of colour {color:?} at {low:?}..{high:?}, past its frame at {x}, {y}, {w} x {h}");
			let (across, down) = ((low[0] + high[0] + 1) as f32 / 2.0, (low[1] + high[1] + 1) as f32 / 2.0);
			assert!((across - (x as f32 + w as f32 / 2.0)).abs() <= 2.0 && (down - (y as f32 + h as f32 / 2.0)).abs() <= 2.0, "{case}: the part of colour {color:?} centred at {across}, {down}, not its frame's middle");
			let tall = (high[1] + 1 - low[1]) as f32;
			let face = 4.0 / (2.0 * 8.0 * 20f32.to_radians().tan()) * h as f32;
			assert!((tall - face).abs() <= 3.0, "{case}: the part of colour {color:?} {tall} pixels tall, not {face} (its frame's {h})");
		}
	}

	/// A framed ViewportFrame's world is drawn where the GUI's image says r-interface laid the frame out (gui_files::Frames),
	/// which is where its background is in that image: a UIListLayout's or UIGridLayout's slot, inside a UIPadding, at a
	/// UIScale's size, at a UIAspectRatioConstraint's, in an AutomaticSize holder. The
	/// images here are the test's own, with the backgrounds where the layout objects' documented rules put them.
	#[test]
	fn a_framed_world_is_drawn_where_its_guis_image_laid_its_frame_out() {
		let state = FixtureState::new("laid-frames");
		let renderer = state.renderer();
		let request = laid_out_view();
		let camera = request.camera.place(None, request.width, request.height);
		for case in LAID_OUT_CASES {
			let (scene, expected) = laid_out_frames(case);
			let gui = &scene.guis[0];
			let mut images = Vec::new();
			for draw in plan(&scene, &camera, &request) {
				assert_eq!(draw.key.canvas(), [800.0, 600.0], "{case}: the whole view");
				let (columns, rows) = r_interface::image_size(draw.key.canvas(), draw.key.scale(), draw.key.margin());
				for key in draw.keys() {
					// the GUI's own image: the frames' grey backgrounds, and where they are; what draws over a frame: nothing
					let own = key == draw.key;
					let inside = |column: u32, row: u32| expected.iter().any(|([x, y, w, h], ..)| (*x..x + w).contains(&(column as f32 + 0.5)) && (*y..y + h).contains(&(row as f32 + 0.5)));
					let rgba: Vec<u8> = (0..rows).flat_map(|row| (0..columns).flat_map(move |column| if own && inside(column, row) { [128, 128, 128, 255] } else { [0; 4] })).collect();
					let mut image = GuiImage::from_rgba(columns, rows, rgba).unwrap();
					if own {
						let frames: Vec<Option<crate::scene::guis::Laid>> = gui.viewports.iter().map(|viewport| expected.get(laid_out_index(viewport, &expected)).map(|(rect, scale, _)| crate::scene::guis::Laid { rect: *rect, scale: *scale })).collect();
						image.frames = Some(super::super::gui_files::Frames::from(frames));
					}
					images.push((key, Arc::new(image), false));
				}
			}
			let (image, stats) = view_with_images(&renderer, &scene, &request, images);
			assert!(stats.warnings.iter().all(|warning| warning.starts_with("nothing to frame")), "{case}: {:?}", stats.warnings);
			assert_worlds_on_backdrops(&image.rgba, &expected, case);
		}
	}

	/// The same scenes drawn through the r-interface R_OBJECT_R_INTERFACE names: each world's rect is the rect r-interface drew
	/// its frame's background in, found in the picture, and its part lies on that background alone. Skipped unless the variable
	/// names one (not whichever r-interface happens to be beside the checkout or on the PATH), or when this process draws its
	/// GUIs in process (another test's stand-in).
	#[test]
	fn viewport_frame_worlds_lie_on_their_backdrops_through_r_interface() {
		if r_interface::drawn_in_process() {
			eprintln!("skipped: this process draws its GUIs in process (another test's stand-in for r-interface)");
			return;
		}
		let Some(found) = r_interface::locate().filter(|_| std::env::var_os("R_OBJECT_R_INTERFACE").is_some_and(|value| !value.is_empty())) else {
			eprintln!("skipped: R_OBJECT_R_INTERFACE names no r-interface");
			return;
		};
		let state = FixtureState::new("laid-frames-r-interface");
		let renderer = state.renderer();
		let request = laid_out_view();
		let camera = request.camera.place(None, request.width, request.height);
		let grey = |p: &[u8]| (p[0] as i32 - p[1] as i32).abs() < 10 && (p[1] as i32 - p[2] as i32).abs() < 10 && (100..160).contains(&p[0]);
		for case in LAID_OUT_CASES {
			let (scene, expected) = laid_out_frames(case);
			let (images, stats) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			assert!(stats.warnings.iter().all(|warning| warning.starts_with("nothing to frame")), "{case}: r-interface at {}: {:?}", found.display(), stats.warnings);
			let rgba = &images[0].rgba;
			// each world's rect, from the image r-interface drew
			let draws = plan(&scene, &camera, &request);
			let (mut warnings, mut skipped) = (Vec::new(), HashMap::new());
			let textures = renderer.gui_textures_reported(&scene, &draws.iter().collect::<Vec<_>>(), &mut warnings, &mut skipped);
			let draw = &draws[0];
			let texture = textures.get(&draw.key).map(Arc::as_ref);
			assert!(texture.is_some_and(|texture| texture.frames.is_some()), "{case}: r-interface at {} says nothing of where it laid its ViewportFrames out", found.display());
			for framed in &draw.framed {
				let viewport = &scene.guis[0].viewports[framed.viewport];
				let ([x, y, w, h], ..) = expected[laid_out_index(viewport, &expected)];
				let place = framed.place(draw, viewport, texture).expect("a frame of some size");
				let world = [place.rect[0] * 800.0, place.rect[1] * 600.0, (place.rect[2] - place.rect[0]) * 800.0, (place.rect[3] - place.rect[1]) * 600.0];
				// its background in the picture: the grey run through its middle row and column
				let (middle_x, middle_y) = ((world[0] + world[2] / 2.0) as usize, (world[1] + world[3] / 2.0) as usize);
				let run = |along: &dyn Fn(usize) -> usize, from: usize, end: usize| {
					let mut low = from;
					while low > 0 && grey(&rgba[along(low - 1)..along(low - 1) + 3]) {
						low -= 1;
					}
					let mut high = from;
					while high + 1 < end && grey(&rgba[along(high + 1)..along(high + 1) + 3]) {
						high += 1;
					}
					(low as f32, (high + 1) as f32)
				};
				// (from the frame's corner in: its middle holds the part)
				let (left, right) = run(&|column| (middle_y.min(y as usize + 3) * 800 + column) * 4, middle_x, 800);
				let (top, bottom) = run(&|row| (row * 800 + middle_x.min(x as usize + 3)) * 4, middle_y.min(y as usize + 3), 600);
				let backdrop = [left, top, right - left, bottom - top];
				assert!(world.iter().zip(backdrop).all(|(a, b)| (a - b).abs() <= 1.0), "{case}: the world at {world:?}, its background at {backdrop:?}");
				assert!(world.iter().zip([x, y, w, h]).all(|(a, b)| (a - b).abs() <= 0.5), "{case}: the world at {world:?}, not where the layout puts its frame: {:?}", [x, y, w, h]);
			}
			assert_worlds_on_backdrops(rgba, &expected, case);
		}
	}
}
