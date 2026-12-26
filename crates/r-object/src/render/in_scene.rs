//! What the crate `scene` has of `render`, which itself is in `render`

use super::*;
use serde::Deserialize;
use serde::Serialize;

/// What fills the pixels no part covers.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Background {
	/// The scene's sky (Roblox's default skybox when the scene has no Sky).
	#[default]
	Sky,
	/// Alpha 0: a PNG with straight alpha, over black the image of a black background (light that
	/// covers nothing tints what is behind it; notes/render.md "Transparent backgrounds").
	Transparent,
	/// A flat sRGB colour (0..1).
	Color([f32; 3]),
	/// A ViewportFrame's target: cleared to its background, an sRGB colour (0..1) at an opacity (1 -
	/// BackgroundTransparency), and written as a PNG with straight alpha. Studio averages its samples'
	/// colours as they are, so a part's edge mixes the clear colour in at full strength whatever its
	/// opacity, and clips the mean at 1 (notes/render.md "ViewportFrames").
	Frame { color: [f32; 3], alpha: f32 },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewRequest {
	pub width: u32,
	pub height: u32,
	#[serde(default)]
	pub camera: CameraSpec,
	#[serde(default)]
	pub background: Background,
	/// MSAA samples (1, 2 or 4; a device that draws no 2 draws 4).
	#[serde(default = "default_msaa")]
	pub msaa: u32,
	/// Render at `supersample` times the size and average down (1-4).
	#[serde(default = "default_supersample")]
	pub supersample: u32,
	/// Studio's built-in bloom (the glow around Neon and very bright pixels).
	#[serde(default = "default_bloom")]
	pub bloom: bool,
	/// Also report which part is in front at every pixel ([`ViewImage::ids`]).
	#[serde(default)]
	pub ids: bool,
	/// Also report what lies at every pixel for the cost of drawing it: the frontmost opaque part, its
	/// depth, and the see-through parts' and decals' fragments in front of it ([`ViewImage::layers`]).
	#[serde(default, skip_serializing_if = "std::ops::Not::not")]
	pub layers: bool,
	/// With `layers`: the layers alone. The view draws no image ([`ViewImage::rgba`] stays empty): none of its
	/// shadow maps, occlusion, shading, sky, effects, GUIs, bloom or resolve, and no image read back. The
	/// layers are those the whole view gives, number for number (a cost's counts read nothing else:
	/// crate::cost). Internal to cost passes; ordinary JSON jobs always draw RGBA.
	#[serde(skip)]
	pub layers_only: bool,
	/// Device pixels per GUI pixel for BillboardGuis (their pixel offsets, text, lines); default the
	/// image height / 744, Studio's 1.5 at its 1116 px tall capture viewport (render::guis).
	/// An explicit scale also applies to unlit LineHandleAdornment thickness. Without one,
	/// each thickness pixel is one output pixel before the line's aspect correction.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub gui_scale: Option<f32>,
	/// Calibration: the image is √(exposed radiance · this) without the tone curve, the bloom or
	/// colour correction, what the bloom reads (`R_OBJECT_CALIBRATE_SOURCE`, tools/analysis/bloom_fit.py).
	#[serde(skip)]
	pub linear_scale: Option<f32>,
	/// Keep the image on the GPU ([`ViewImage::texture`]) instead of reading it back: a window draws
	/// it on this device, no copy and no wait. Highlights, AlwaysOnTop GUIs and part ids (composited
	/// after the readback) are left out.
	#[serde(skip)]
	pub texture: bool,
	/// With `texture`: also keep the share of each pixel's samples an opaque surface covers
	/// ([`ViewImage::opaque_share`]; a SurfaceGui window's frame background shows only in the rest,
	/// render::guis). Not with supersampling.
	#[serde(skip)]
	pub opaque_share: bool,
	/// Draw each MeshPart at the level of detail Roblox draws for this view's camera and its
	/// RenderFidelity, and leave out the parts the graphics quality's view distance and size cull leave
	/// out (crate::lod; `"roblox:<quality>"`); `None`: every mesh at full detail, every part drawn.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub lod: Option<crate::lod::Lod>,
	/// Draw what a Roblox client draws at this graphics quality level (1-21, crate::quality, under the
	/// scene's LightingStyle and PrioritizeLightingQuality): the sun's shadow maps to the level's reach and
	/// the light grid's voxel sun past it, the share of the emitters' Rate it makes, and (without `lod`)
	/// each MeshPart at its level of detail and none of the parts the level's view distance and size cull
	/// leave out. `None`: level 21 under the scene's Lighting, every mesh at full detail and every part drawn.
	#[serde(default, skip_serializing_if = "Option::is_none")]
	pub quality: Option<u32>,
}

fn default_bloom() -> bool {
	true
}

fn default_msaa() -> u32 {
	4
}

fn default_supersample() -> u32 {
	1
}

impl Default for ViewRequest {
	fn default() -> Self {
		Self { width: 1024, height: 1024, camera: CameraSpec::default(), background: Background::Sky, msaa: 4, supersample: 1, bloom: true, ids: false, layers: false, layers_only: false, gui_scale: None, linear_scale: None, texture: false, opaque_share: false, lod: None, quality: None }
	}
}

/// A [`ViewRequest`] as a key: every field that decides what the view draws, its numbers by their
/// bits ([`camera::CameraKey`]). Two requests with one key ask for the same image.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[doc(hidden)]
pub struct ViewKey {
	width: u32,
	height: u32,
	camera: camera::CameraKey,
	/// The kind of background and its numbers
	background: (u8, [u32; 4]),
	msaa: u32,
	supersample: u32,
	bloom: bool,
	ids: bool,
	layers: bool,
	layers_only: bool,
	gui_scale: Option<u32>,
	linear_scale: Option<u32>,
	texture: bool,
	opaque_share: bool,
	lod: Option<crate::lod::Lod>,
	quality: Option<u32>,
}

impl ViewRequest {
	/// Whether the view draws its layers and nothing else ([`ViewRequest::layers_only`]): not when it also
	/// asks for what an image's passes give (part ids, a texture kept on the GPU).
	#[doc(hidden)]
	pub fn layers_alone(&self) -> bool {
		self.layers && self.layers_only && !self.ids && !self.texture
	}

	#[doc(hidden)]
	pub fn key(&self) -> ViewKey {
		// every field is named: a new one does not compile until it has its place in the key
		let ViewRequest { width, height, camera, background, msaa, supersample, bloom, ids, layers, layers_only, gui_scale, linear_scale, texture, opaque_share, lod, quality } = self;
		let background = match *background {
			Background::Sky => (0, [0; 4]),
			Background::Transparent => (1, [0; 4]),
			Background::Color([r, g, b]) => (2, [r.to_bits(), g.to_bits(), b.to_bits(), 0]),
			Background::Frame { color: [r, g, b], alpha } => (3, [r.to_bits(), g.to_bits(), b.to_bits(), alpha.to_bits()]),
		};
		ViewKey {
			width: *width,
			height: *height,
			camera: camera.key(),
			background,
			msaa: *msaa,
			supersample: *supersample,
			bloom: *bloom,
			ids: *ids,
			layers: *layers,
			layers_only: *layers_only,
			gui_scale: gui_scale.map(f32::to_bits),
			linear_scale: linear_scale.map(f32::to_bits),
			texture: *texture,
			opaque_share: *opaque_share,
			lod: *lod,
			quality: *quality,
		}
	}
}

/// How the sun's shadow maps are drawn at a graphics quality (notes/render.md "Shadows"): what of them
/// changes with the level. `SUN_SHADOWS` is quality 21's; a view at a lower level (`ViewRequest::quality`)
/// draws 21's cascades to its own reach (crate::quality::Quality::sun_shadows: [`view_sun_cascades`]).
#[derive(Clone, Copy, Debug)]
#[doc(hidden)]
pub struct SunShadowQuality<'a> {
	/// Slices of the view's depth ending at these distances (studs), one cascade each: each covered by
	/// a sphere centred on the view axis at the slice's far end, through its far corners or its near
	/// ones (whichever are further); a point takes the first sphere holding it, and has no shadow beyond
	/// the last
	pub splits: &'static [f32],
	/// Texels along a side of each cascade's map, which covers SUN_SQUARE of its sphere's diameter
	pub texels: &'a [u32],
	/// How far from the camera a surface takes the sun's shadow maps at all (studs); past it the light
	/// grid's voxel sun (lightgrid::propagate_sun)
	pub reach: f32,
}

/// Quality 21's sun shadows. Splits and texels are read together from where the shadows of poles 60, 150 and 330 studs under
/// the camera end (studio-automation 3d-light/lane-sun-map-2-hard, -3-hard and -4-hard, Studio 0.751, ShadowSoftness 0, a field of view of
/// 50): the maps' texels come out at 0.1115, 0.2601 and 0.5573 studs, which are 45, 131.25 and 562.5 studs over 1,024, 1,280 and
/// 2,560 texels, each map SUN_SQUARE wide; the first's 5/48 of a stud are 20 studs over 512. For the last, 281.25 studs over 1,280
/// texels would lie alike; that it goes to 562.5 shows in the depth it holds (SUN_WARP) and in how far from the view's axis it still
/// shadows. Reach: the Roblox
/// client (0.747, quality 21, fixtures/sun-shadows.luau "plates") shadows the floor under 6-stud plates
/// to 587.4 studs from the camera and none from 587.7, the same in every view (fields of view 40-70,
/// 1600 x 900, 900 x 1600 and 1644 x 1116, the camera 120-600 studs up): a distance from the camera,
/// not a depth along its axis or a cascade's sphere. r-object's spheres shadowed to 700-1,000 studs.
#[doc(hidden)]
pub const SUN_SHADOWS: SunShadowQuality<'static> = SunShadowQuality {
	splits: &[20.0, 45.0, 131.25, 562.5],
	texels: &[512, 1024, 1280, 2560],
	reach: 587.5,
};
