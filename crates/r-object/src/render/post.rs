//! Image-space post effects (shaders/post.wgsl, sun_rays.wgsl; notes/render.md "Post effects"):
//! DepthOfFieldEffect blurs the scene's radiance before the bloom, SunRaysEffect adds to it from a quarter of the
//! resolution, and BlurEffect blurs all three together ([`Lit`]). Every blur runs on a level boxed down
//! (DepthOfFieldEffect's until its sigma is at most [`MAX_SIGMA`] texels, BlurEffect's to a quarter of the view) and is read
//! back bilinearly, so no pass takes many taps a pixel however large the render (long passes can reset the driver).

use bytemuck::{Pod, Zeroable};

use super::pipelines::{HDR_FORMAT, Lazy, Maker};
use super::reuse::Lease;
use crate::scene::environment::PostEffect;

/// The most texels a blur's sigma spans on its level: 2 · ceil(3.5 · 4) + 1 = 29 taps a pass.
const MAX_SIGMA: f32 = 4.0;

/// BlurEffect: the picture boxed down to a quarter of the view each way (whole texels, a leftover pixel dropped), blurred there by
/// a Gaussian and read back bilinearly. Its sigma is Size pixels in a view of 3840 x 2160 pixels and goes with the square root of the view's
/// area. The Gaussian has 6, 10 or 14 texels to either side, the fewest that hold two sigmas, and 14 where none does ([`BLUR_REACHES`]:
/// Size 56 in a view of 2880 x 1620 has a sigma of 10.5 and ends at 14). At a graphics quality level under
/// [`BLUR_OWN_REACH_FROM_LEVEL`] it ends no further out than [`BLUR_LOW_REACH_SIZE`]'s, so a large Size blurs less there. Colours are
/// blurred as the scene target has them (√x). Under Size 12 the blurred picture is mixed with the sharp one, as light, by a share of Size / 12, and under
/// Size 8 its width stands still.
///
/// Read off a straight edge between two greys turned by 4 degrees, at 21 Sizes from 2 to 56 in Studio 0.752.400.7521760 (blur-slant-*, 2026-12-22, a
/// view of 1063 x 1189), from the distances at which the picture passes each of its levels: such a kernel gives the edge's course within 0.001 of its
/// height from Size 16 up and 0.0024 at Size 12 (root mean square). The sigmas read there, in texels, are 1.16 at Size 12, 2.34 at 24, 3.12 at 32, 4.68 at 48 and 5.46 at 56 (the rule: 1.17, 2.34,
/// 3.12, 4.68, 5.47); the reach goes from 6 to 10 texels between Sizes 30 and 31 and from 10 to 14 between 51 and 52, where two sigmas pass 6 and 10.
/// The square root of the area is what fits that view and the one of 2880 x 1620 recorded before it (0.751.0.7511587, blur-sizes/*, 2026-12-20: 0.75 pixels
/// a Size, and nothing past 60 pixels up to Size 56, which is 14 texels and the level's own spread); neither the height nor the width alone does.
///
/// The graphics quality levels: six tiles before a wall in flat light in Studio 0.751.0.7511593 on a Mac (studio-public-api
/// effects-by-quality), at Sizes 12 to 56 in views of 1580 x 1186, 1608 x 1238, 2108 x 1186 and 2234 x 1238. Levels 6 to 11 draw one
/// picture and 12 to 17 another. From 12 the blur is the one above, except that every reach is a texel longer on that Mac, at a display
/// scale of 2, and steps up where two sigmas pass 6.6 to 6.9 and 11.0 to 11.3 texels: not followed, as the recording of 2880 x 1620 has
/// 14 texels at Size 56 and not 15. Under 12 the reach is the Size's own or that of Size 24, whichever is shorter: at Size 56 it is
/// the shortest in the first three views and the middle one in the last, where Size 20 keeps the shortest.
const BLUR_WHOLE_VIEW: f32 = 3840.0 * 2160.0;
/// The view's pixels a texel of the blurred level is wide.
const BLUR_LEVEL: u32 = 4;
const BLUR_REACHES: [f32; 3] = [6.0, 10.0, 14.0];
/// The first graphics quality level at which a blur's reach goes by its own Size however large, and the largest Size it goes by below (a new
/// BlurEffect's).
const BLUR_OWN_REACH_FROM_LEVEL: u32 = 12;
const BLUR_LOW_REACH_SIZE: f32 = 24.0;
const BLUR_NARROWEST_SIZE: f32 = 8.0;
const BLUR_WHOLE_SIZE: f32 = 12.0;
/// The largest Size recorded. What a larger one draws is not measured yet.
const BLUR_LARGEST_SIZE: f32 = 56.0;

/// DepthOfFieldEffect behind its sharp band (post.wgsl `dof_far`, fs_post_far, fs_post_far_ring, fs_post_far_gather). What lies `d` studs from the
/// camera (the distance, not the view depth) has the size s = (DOF_FAR_SLOPE (d - FocusDistance - InFocusRadius - DOF_FAR_START) / d)^2.
/// Its light spreads evenly over a disc of radius DOF_FAR_REACH x the view's height x FarIntensity x s, on a level of half the
/// view's pixels, and a little more whatever the height (DOF_FAR_REST): by how that level is made, by its texels' corners before the disc
/// and by 1 2 1 after it; the result shows by the share s, all of it from 1. Under a FarIntensity of DOF_FAR_FINE_BELOW the level is
/// as large as the view, and a second disc as large as the first stands for the rest.
///
/// Measured in Roblox Studio 0.752 at quality level 21, on linear light: grey boards 15 to 350 studs off with an edge and a 4 px line
/// across each, 3 degrees aslant, in a view 1063 x 1189 at FarIntensity 0.25, 0.5, 0.75 and 1, the band ending 14 and 40 studs off
/// (the same picture whatever part of that is InFocusRadius). The rule draws them within 0.8 of 255 (root mean square), white dots
/// show the disc. A line's variance grows as a constant, the small disc's, and FarIntensity squared; at 0.05 to 0.21 as FarIntensity
/// squared alone, twice the disc's; at 0.22 the constant is there. That the reach goes by the height and the constant by nothing:
/// a board in focus before boards 13 to 200 studs off in views 1063 x 1189, 581 x 1163 and 1037 x 580.
///
/// The half-size level's steps are read off white dots, squares and fields of lines a pixel wide, 990 studs off in a view of 644 x 404
/// (simulator recordings, Roblox Studio 0.751): with none of them fitted, dots of 2 and 4 pixels come out within 1 to 8 thousandths of
/// their brightest pixel at FarIntensity 0.25, 0.47, 0.6 and 1, where one box and a second disc were up to 200 off.
///
/// What nearer and farther texels give each other (post.wgsl fs_post_far_focus, fs_post_far_corners) is read off squares of 45 pixels, each a
/// little farther out of focus than the last, before a wall far behind them, bright on dim and dim on bright (the same view and recorder). Beside
/// their edges the rule is 0.2 to 0.8 percent of the step off at FarIntensity 0.25 and 0.5 and 0.4 to 1.5 at 1; squares that start and end on odd
/// pixels come out within 0.2 to 1.3.
#[doc(hidden)]
pub const DOF_FAR_START: f32 = 0.55;
#[doc(hidden)]
pub const DOF_FAR_SLOPE: f32 = 1.5;
const DOF_FAR_REACH: f32 = 1.0 / 64.0 / (DOF_FAR_SLOPE * DOF_FAR_SLOPE);
/// The variance in view pixels squared of all but the disc at half size: 0.95 for how the level is made (1.25 across, 0.65 down), and in its
/// texels squared 0.8 for the corners, a sixth for reading the disc's points between texels and a half for 1 2 1.
const DOF_FAR_REST: f32 = 0.95 + 4.0 * (0.8 + 1.0 / 6.0 + 0.5);
const DOF_FAR_FINE_BELOW: f32 = 0.215;
/// The half-size level's own disc (post.wgsl fs_post_far_ring): the texel and 5, 10, 13 and 17 points at 0.2803, 0.5418, 0.7906 and 1 of its outer
/// radius, which is this share of the level's height for a size of 1 at FarIntensity 1. Read off dots of 2 and 4 pixels before black in a view drawn
/// 1438 x 1107 at FarIntensity 0.5 and 1, where every point leaves its own copy of the dot: all four radii are the same at both within 1 percent, and
/// the picture is 0.28 and 0.37 levels of 255 off, about what rounding leaves.
const DOF_FAR_RIM: f32 = 0.00607;

/// The near layer (post.wgsl fs_dof_near_*), as read off Studio 0.752 through its public API: grey boards 1.5 to 33 studs off before a
/// wall in focus, and boards of two greys side by side for the blur alone, at 15 NearIntensities in a view 1063 x 1189. The
/// level and its own blur are in view pixels; the last spread's reach goes with the view's height: two boards side by side at NearIntensity
/// 0.2, where it is the only blur, have an edge of variance 6.3 px in that view, 6.1 in one of 581 x 1163 and 1.45 in one of 1037 x 580.
///
/// The level's own blur, as variances in square pixels (along the rows, down the columns) on the level of 2 pixels a texel and on the
/// one of 4. The level's boxes, its reading back and fs_dof_near_rows add to it: Studio's whole step is 13 both ways on the first, 65
/// and 29 on the second. The rows of the second are 5 over that here, for four recorded scenes (studio-harness 3d-light/
/// audit-depthoffieldeffect-depthoffieldeffect-{focusdistance-10, focusdistance-40, infocusradius-30, nearintensity-1}, 0.751, 2880 x
/// 1620), whose edges reach a little further.
const DOF_NEAR_OWN_BLUR: [[f32; 2]; 2] = [[13.1, 13.1], [41.0, 28.4]];
/// The last spread's reach a unit of NearIntensity, as a share of the view's height; on the picture's own pixels, where that is the only
/// blur, wider.
const DOF_NEAR_REACH: f32 = 14.1 / 1189.0;
const DOF_NEAR_FINE_REACH: f32 = 21.2 / 1189.0;

/// The tallest view the near layer draws on no coarser a level than 2 pixels a texel: 540 has that one, 541 the one of 4, a view 300 wide
/// and 1163 tall as well.
const DOF_NEAR_SMALL_VIEW: u32 = 540;

/// The pixels a texel of the near layer's level holds in a view `height` pixels tall: 1 to NearIntensity 0.2, 2 to 0.35 (0.22 and 0.36 have
/// the next one, in views 404, 1080 and 1189 tall) and at any in a small view.
fn near_level(near_intensity: f32, height: u32) -> u32 {
	if near_intensity <= 0.2 {
		1
	} else if near_intensity <= 0.35 || height <= DOF_NEAR_SMALL_VIEW {
		2
	} else {
		4
	}
}


/// SunRaysEffect, per unit Intensity: [`SUN_RAYS_DAY`] times the cosine of the sun's angle from the view's axis times the mean of
///
/// (1 - g²) / clamp(1 + g² - 2 g cos θ, 0.01, 1)^1.5, g from SUN_RAYS_G at Spread 0 to SUN_RAYS_G_WIDE at Spread 1 in a straight line,
///
/// over [`sun_rays_steps`] equal steps from the pixel along the straight way on the view towards the sun: half of that way in all, the last
/// step at its middle. θ is the angle between a step's direction and the sun (the Henyey-Greenstein phase function, its denominator held between
/// 0.01 and 1, so that a small Spread's rays level off round the sun).
/// The way to a sun past the view's edge ends where it leaves the view; θ still goes by the sun itself. Each step counts by the open share of
/// the rest of its way ([`SUN_RAYS_COVER_STEPS`]). Several effects: their Intensities add, the strongest one's Spread.
///
/// Recorded with our own automation tool (studio-automation, Roblox Studio 0.751): SunRaysEffect over a black sky at ten Spreads with the sun in
/// the view's middle and 30 to 55 degrees off it (lane-rays-profile-*, automation/obj-light/rays-off), and 2 to 60 degrees past the edges and
/// corners of 30, 50, 60 and 90 degree views (lane-rays-low-*). Fitted to the views with the sun inside: g 0.990 and 0.600, the share of the way 0.500
/// at 12 steps, the denominator's cap 1 at each of Spreads 0.25, 0.5 and 1. All 38 views come out 0.19 of 255 off (root mean square: 8-bit
/// rounding), those past the edge with nothing fitted to them. The denominator's floor: three pairs of Intensity and Spread in views 404 tall
/// (simulator recordings of Roblox Studio 0.751, rays-*), each less the same view without rays, within 110 pixels of the sun: 0.38 to 0.48 of 255 off at
/// Spreads 0 and 0.1, from 0.70 to 1.32 with no floor; 0.0095 fits as well, 0.009 and 0.0105 worse. Spreads from about 0.23 up never reach it.
const SUN_RAYS_G: f32 = 0.99;
const SUN_RAYS_G_WIDE: f32 = 0.6;

/// The steps of [`SUN_RAYS_G`]'s mean in a view `height` pixels tall: 12, and 6 in a small one. Recorded: 12 in views 1116 and 1620 tall
/// (post_tests, lane-rays-*), 6 in the scene board's 404 (its 24 SunRays scenes past the board's rule, from 9.01: 0.87 with 6, 8.85 with 12, both before
/// the cover's mask was fitted). Where between 404 and 1116 the number changes is not yet measured: 720 stands in for it until recordings of views in between
/// are in, and no scene or recorded case here lies between.
const SUN_RAYS_FEW_STEPS_BELOW: u32 = 720;

#[doc(hidden)]
pub fn sun_rays_steps(height: u32) -> u32 {
	if height < SUN_RAYS_FEW_STEPS_BELOW { 6 } else { 12 }
}

/// What covers the way to the sun: each step counts by the share of sky among SUN_RAYS_COVER_STEPS points spread evenly over the rest of its way,
/// up to the sun (or to where the way leaves the view). Sky is a half-size mask, open where any of its 2 x 2 pixels is, read linearly and at a
/// pixel's first sample (Direct3D's standard pattern: an eighth of a pixel left of the centre, three eighths up). Studio jitters the points from
/// pixel to pixel (two takes of one scene differ by 0.6 to 1.9 of 255, their means by 0.03); r-object draws what they average to.
///
/// Recorded with our own automation tool (studio-automation): a ceiling with a hole round the sun (audit-sunrayseffect-*, lane-sunrays-ceiling-spread-0-5)
/// and a 3 x 3 plate over it (lane-sunrays-slab-*). Blocks of 20 x 20 pixels are 0.80 of 255 off beside the hole and 0.28 beside the plate (root mean
/// square). Read at the pixels' centres 0.82 and 0.29, at the other three samples 0.84 to 0.95 and 0.30 to 0.35; not linearly 0.89 and 0.32; with no
/// blocks 1.02 and 0.37; with blocks of 4 about half as much again. 24 points in place of 48 draw bands a level wide.
const SUN_RAYS_COVER_STEPS: f32 = 48.0;

/// SunRaysEffect's colour (radiance per unit Intensity where [`SUN_RAYS_G`]'s mean is 1) follows the sun's elevation
/// alone (post-sunrays-clock: the same at 16:00 40 degrees south as at 17:00 on the equator; nothing
/// from Brightness, ColorShift_Top, the Atmosphere, the sky or the sun's texture and size): blue-grey
/// above 23.5 degrees, orange below 14.3, between the two linear in √ space; from 5.75 degrees down to
/// the horizon it fades linearly to nothing; no rays from the moon.
const SUN_RAYS_DAY: [f32; 3] = [0.647, 0.736, 1.136];
const SUN_RAYS_LOW: [f32; 3] = [1.155, 0.444, 0.0];
const SUN_RAYS_LOW_BELOW: f32 = 14.3;
const SUN_RAYS_DAY_ABOVE: f32 = 23.5;
const SUN_RAYS_FADE_BELOW: f32 = 5.75;

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct PostUniform {
	blur: [f32; 4],
	focus: [f32; 4],
	lens: [f32; 4],
	texels: [f32; 4],
	view: [f32; 4],
}

/// shaders/sun_rays.wgsl's uniform: `sun.w` g at its Spread ([`SUN_RAYS_G`]), `place.xy` the sun's place on the view (clip space, past ±1
/// outside it), `place.z` [`sun_rays_steps`], `place.w` SUN_RAYS_COVER_STEPS, `color` times the Intensity and the cosine of the sun's angle from
/// the view's axis in `color.rgb`, and the supersample factor in `color.w`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SunRaysUniform {
	rays: [[f32; 4]; 4],
	sun: [f32; 4],
	place: [f32; 4],
	color: [f32; 4],
}

/// The post effects' passes ([`PostPipelines::pipeline`]).
#[derive(Clone, Copy, Debug)]
enum Pass {
	Down,
	/// BlurEffect: the scene with the bloom and the rays on it
	Lit,
	/// BlurEffect: that boxed down to its level
	BlurDown,
	Blur,
	/// The far blur's level, a disc over it, and at half size how far out of focus its texels are, their mean with their corners
	/// before the disc and the last smoothing after it
	Far,
	FarFocus,
	FarCorners,
	FarRing,
	FarGather,
	FarSmooth,
	Dof,
	/// The depth of field's near layer: the radiance and how near it is on a coarser level, its own blur, the spread by
	/// NearIntensity and the coarsest level's rows
	NearLevel,
	NearBlur,
	NearSpread,
	NearRows,
	/// A premultiplied layer (the level binding) over the source
	Over,
	/// BlurEffect: the blurred level mixed with the scene
	BlurOut,
	/// SunRaysEffect: where the sky shows, how much of each pixel's way to the sun is open sky, then the rays
	SunRaysSky,
	SunRaysOpen,
	SunRays,
}

pub struct PostPipelines {
	maker: Maker,
	layout: wgpu::BindGroupLayout,
	pipeline_layout: wgpu::PipelineLayout,
	/// The effects' module (post.wgsl) and SunRaysEffect's (sun_rays.wgsl), each read the first time a
	/// pass of its is made
	modules: [std::sync::OnceLock<wgpu::ShaderModule>; 2],
	/// Each [`Pass`]'s pipeline, made the first time an effect draws with it
	pipelines: [std::sync::OnceLock<wgpu::RenderPipeline>; Pass::SunRays as usize + 1],
	sampler: wgpu::Sampler,
}

impl PostPipelines {
	/// The layout the effects' passes bind by and their sampler: no pipeline yet
	/// ([`PostPipelines::pipeline`]).
	pub fn new(maker: Maker) -> Self {
		let device = &maker.device;
		let float = wgpu::TextureSampleType::Float { filterable: true };
		let texture = |binding: u32, sample_type: wgpu::TextureSampleType| wgpu::BindGroupLayoutEntry {
			binding,
			visibility: wgpu::ShaderStages::FRAGMENT,
			ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
			count: None,
		};
		let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("post"),
			entries: &[
				texture(0, float),
				wgpu::BindGroupLayoutEntry {
					binding: 1,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
					count: None,
				},
				wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
				texture(3, float),
				texture(4, float),
				texture(5, wgpu::TextureSampleType::Depth),
			],
		});
		let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("post"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
		let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
			label: Some("post"),
			mag_filter: wgpu::FilterMode::Linear,
			min_filter: wgpu::FilterMode::Linear,
			..Default::default()
		});
		Self { layout, pipeline_layout, modules: Default::default(), pipelines: Default::default(), sampler, maker }
	}

	/// Pre-compiles the blur pipelines commonly needed on the first live frame.
	#[doc(hidden)]
	pub fn prewarm_live(&self) {
		for pass in [Pass::Lit, Pass::BlurDown, Pass::Blur, Pass::BlurOut] {
			let _ = self.pipeline(pass);
		}
	}

	fn pipeline(&self, pass: Pass) -> &wgpu::RenderPipeline {
		self.maker.once(&self.pipelines[pass as usize], &pass, || {
			let device = &self.maker.device;
			let rays = matches!(pass, Pass::SunRaysSky | Pass::SunRaysOpen | Pass::SunRays);
			let module = self.modules[rays as usize].get_or_init(|| {
				let (label, source) = if rays {
					("sun rays", format!("{}\n{}", super::pipelines::shader_source("fullscreen.wgsl", super::pipelines::FULLSCREEN), super::pipelines::shader_source("sun_rays.wgsl", include_str!("../../shaders/sun_rays.wgsl"))))
				} else {
					("post", format!("{}\n{}\n{}", super::pipelines::shader_source("common.wgsl", super::pipelines::COMMON), super::pipelines::shader_source("fullscreen.wgsl", super::pipelines::FULLSCREEN), super::pipelines::shader_source("post.wgsl", include_str!("../../shaders/post.wgsl"))))
				};
				device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(source.into()) })
			});
			let entry = match pass {
				Pass::Down => "fs_post_down",
				Pass::Lit => "fs_post_lit",
				Pass::BlurDown => "fs_post_blur_down",
				Pass::Blur => "fs_post_blur",
				Pass::Far => "fs_post_far",
				Pass::FarFocus => "fs_post_far_focus",
				Pass::FarCorners => "fs_post_far_corners",
				Pass::FarRing => "fs_post_far_ring",
				Pass::FarGather => "fs_post_far_gather",
				Pass::FarSmooth => "fs_post_far_smooth",
				Pass::Dof => "fs_post_dof",
				Pass::NearLevel => "fs_dof_near_level",
				Pass::NearBlur => "fs_dof_near_blur",
				Pass::NearSpread => "fs_dof_near_spread",
				Pass::NearRows => "fs_dof_near_rows",
				Pass::Over => "fs_post_over",
				Pass::BlurOut => "fs_post_blur_out",
				Pass::SunRaysSky => "fs_sun_rays_sky",
				Pass::SunRaysOpen => "fs_sun_rays_open",
				Pass::SunRays => "fs_sun_rays",
			};
			device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some(entry),
				layout: Some(&self.pipeline_layout),
				vertex: wgpu::VertexState { module, entry_point: Some("vs_fullscreen"), buffers: &[], compilation_options: Default::default() },
				primitive: Default::default(),
				depth_stencil: None,
				multisample: Default::default(),
				fragment: Some(wgpu::FragmentState {
					module,
					entry_point: Some(entry),
					targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
					compilation_options: Default::default(),
				}),
				multiview: None,
				cache: self.maker.cache.as_ref(),
			})
		})
	}
}

/// The scene's SunRaysEffects as one: (Intensity, Spread), None without any.
pub fn sun_rays(effects: &[PostEffect]) -> Option<(f32, f32)> {
	let mut intensity = 0.0f32;
	let mut strongest = (0.0f32, 1.0f32);
	for effect in effects {
		if let PostEffect::SunRays { intensity: own, spread } = effect {
			intensity += own.max(0.0);
			if *own > strongest.0 {
				strongest = (*own, *spread);
			}
		}
	}
	(intensity > 0.0).then_some((intensity, strongest.1.clamp(0.0, 1.0)))
}

/// The rays' colour per unit Intensity with the sun `elevation` degrees up.
fn sun_rays_color(elevation: f32) -> glam::Vec3 {
	if elevation <= 0.0 {
		return glam::Vec3::ZERO;
	}
	let day = glam::Vec3::from(SUN_RAYS_DAY).map(f32::sqrt);
	let low = glam::Vec3::from(SUN_RAYS_LOW).map(f32::sqrt);
	let shown = low.lerp(day, ((elevation - SUN_RAYS_LOW_BELOW) / (SUN_RAYS_DAY_ABOVE - SUN_RAYS_LOW_BELOW)).clamp(0.0, 1.0));
	shown * shown * (elevation / SUN_RAYS_FADE_BELOW).min(1.0)
}

/// SunRaysEffect's uniform for a view `height` pixels tall, None when it adds nothing (the sun down or behind the camera).
/// `view_proj` is the camera's, `rays` its [`crate::render::camera::Camera::ray_unprojection`].
pub fn sun_rays_uniform((intensity, spread): (f32, f32), sun: glam::Vec3, view_proj: glam::Mat4, rays: glam::Mat4, height: u32, supersample: u32) -> Option<SunRaysUniform> {
	let color = sun_rays_color(sun.y.clamp(-1.0, 1.0).asin().to_degrees()) * intensity;
	let clip = view_proj * sun.extend(0.0);
	if color.max_element() <= 0.0 || clip.w <= 1e-6 {
		return None;
	}
	Some(SunRaysUniform {
		rays: rays.to_cols_array_2d(),
		sun: sun.extend(SUN_RAYS_G + (SUN_RAYS_G_WIDE - SUN_RAYS_G) * spread).to_array(),
		place: [clip.x / clip.w, clip.y / clip.w, sun_rays_steps(height) as f32, SUN_RAYS_COVER_STEPS],
		// clip.w is the sun's share along the view's axis: the cosine of its angle from it
		color: (color * clip.w.min(1.0)).extend(supersample as f32).to_array(),
	})
}

/// What a BlurEffect does to a view ([`BLUR_WHOLE_VIEW`]): a Gaussian of `sigma` texels with `reach` texels to either side on a level of `level`
/// texels, mixed with the sharp image by `share`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blur {
	pub sigma: f32,
	pub reach: f32,
	pub share: f32,
	pub level: (u32, u32),
}

/// The scene's BlurEffect for a view of `width` x `height` pixels at graphics quality level `quality`, None without one. Of
/// several the one with the greatest Size takes priority (docs, classes/BlurEffect).
pub fn blur(effects: &[PostEffect], (width, height): (u32, u32), quality: u32) -> Option<Blur> {
	let size = effects.iter().filter_map(|effect| if let PostEffect::Blur { size } = effect { Some(*size) } else { None }).reduce(f32::max)?;
	let size = size.clamp(0.0, BLUR_LARGEST_SIZE);
	(size > 0.0).then(|| {
		let sigma = |size: f32| size.max(BLUR_NARROWEST_SIZE) * (width as f32 * height as f32 / BLUR_WHOLE_VIEW).sqrt() / BLUR_LEVEL as f32;
		let held = 2.0 * sigma(if quality < BLUR_OWN_REACH_FROM_LEVEL { size.min(BLUR_LOW_REACH_SIZE) } else { size });
		Blur {
			sigma: sigma(size),
			reach: BLUR_REACHES.into_iter().find(|reach| *reach >= held).unwrap_or(BLUR_REACHES[2]),
			share: (size / BLUR_WHOLE_SIZE).min(1.0),
			level: ((width / BLUR_LEVEL).max(1), (height / BLUR_LEVEL).max(1)),
		}
	})
}

/// The steps what blends takes its far blur in (render::mod: one layer each that a frame uses).
pub const FAR_STEPS: u32 = 6;

/// How wide the far blur draws what lies `distance` studs from the camera in a view `height` pixels tall (focus: FocusDistance,
/// InFocusRadius, FarIntensity, NearIntensity): the root mean square across a line of all its steps, by how much of it shows.
fn far_sigma(focus: [f32; 4], distance: f32, height: f32) -> f32 {
	let past = DOF_FAR_SLOPE * (1.0 - (focus[0] + focus[1] + DOF_FAR_START) / distance.max(1e-3)).clamp(0.0, 1.0);
	let size = past * past;
	let radius = DOF_FAR_REACH * height * focus[2] * size;
	// (a disc's variance across a line is a quarter of its radius squared)
	let disc = 0.25 * radius * radius;
	let rest = if focus[2] < DOF_FAR_FINE_BELOW { disc } else { DOF_FAR_REST };
	(size.min(1.0) * (disc + rest)).sqrt()
}

/// The widest [`far_sigma`] in a view `height` pixels tall.
fn far_sigma_widest(height: f32) -> f32 {
	far_sigma([0.0, 0.0, 1.0, 0.0], f32::INFINITY, height)
}

/// [`far_sigma`] as a share of the widest, for what blends (by its depth, which it is ordered by: the shares then only fall from
/// back to front).
pub fn far_blur_share(focus: [f32; 4], distance: f32, height: u32) -> f32 {
	(far_sigma(focus, distance, height as f32) / far_sigma_widest(height as f32)).min(1.0)
}

/// What a DepthOfFieldEffect needs of the view: the camera's near plane, how far its eye is behind where it stands ([`super::camera::PULL`]
/// for an orthographic one), the tangents of half its angles (across, up) and how many
/// render pixels a side make a pixel of the view.
///
/// Before an orthographic camera (Studio 0.752.400.7521760 with its beta feature Orthographic Camera, a view 1063 x 1189) the effect does not
/// go by the depth of what is opaque: two-tone boards 4 to 400 studs off blur alike, by how far they are from the view's axis. At OrthographicSize
/// 20 and FocusDistance 1 what is 6.7 studs from it takes the whole far blur, 4 studs less, 1.3 none; with the band's near edge 3 studs off the
/// near blur has what is 1.3 studs from the axis and not what is 4. Taking all of it to be 1 stud deep draws that, and fits best of 0 to
/// 2.5 studs in the scene board's scenes at OrthographicSize 8 and 45. What blends keeps its own distance: before the sky half-transparent boards 4 and 13
/// studs off stay sharp behind a band that ends at 14, those 30 to 400 off do not; before a wall Studio blurs them as the wall, which is
/// not drawn here.
#[derive(Clone, Copy, Debug)]
pub struct FieldView {
	pub near_plane: f32,
	pub pull: f32,
	pub tangents: [f32; 2],
	pub supersample: u32,
}

/// The scene's DepthOfFieldEffect (the first one). A scene can hold any float: a NaN counts as 0, and a band past
/// [`DOF_FOCUS_MAX`] ends there, so that the shaders only ever get numbers they can add.
pub fn depth_of_field(effects: &[PostEffect]) -> Option<[f32; 4]> {
	effects.iter().find_map(|effect| match effect {
		PostEffect::DepthOfField { far_intensity, focus_distance, in_focus_radius, near_intensity } => {
			let within = |value: f32, low: f32, high: f32| if value.is_nan() { 0.0 } else { value.clamp(low, high) };
			Some([within(*focus_distance, -DOF_FOCUS_MAX, DOF_FOCUS_MAX), within(*in_focus_radius, 0.0, DOF_FOCUS_MAX), within(*far_intensity, 0.0, 1.0), within(*near_intensity, 0.0, 1.0)])
		}
		_ => None,
	})
}

/// The farthest a [`depth_of_field`]'s band is told apart, studs: past all that is drawn.
const DOF_FOCUS_MAX: f32 = 1e8;

/// Whether a [`depth_of_field`] blurs what lies before its band: with a band that reaches the camera nothing does.
pub fn has_near_layer(focus: [f32; 4]) -> bool {
	focus[3] > 0.0 && focus[0] > focus[1]
}

/// What a BlurEffect finds on the scene. Roblox makes the quarter-size picture it blurs of the scene without the bloom (each texel the mean √x
/// of its 16 pixels), adds the bloom (of the scene the depth of field has blurred) and the sun's rays to that, each read once at the texel's
/// middle, and stores the sum as its scene target holds light, at most `cap`. The share of the sharp picture a Size under 12 keeps
/// ([`BLUR_WHOLE_SIZE`]) has the bloom and the rays on every pixel and no cap. Read off a bright bar's profile under BlurEffects of Size 6,
/// 12, 24 and 56 with the built-in bloom, with a BloomEffect of Intensity 0 and of 4 and with a DepthOfFieldEffect (18 views,
/// simulator recordings, Roblox Studio 0.751, `studio-automation`): drawn so, it is within 0.5 of a level of 255 (rms) and at most 1 beside the bar
/// under the built-in bloom; with the bloom laid over the blurred scene 2 to 12 off, up to 45 beside the bar, and with a bloom of the blurred
/// scene 3 to 23. The bars' edges lie on the texels' own, where the bloom may as well be on every pixel before the mean (at most 2 off). The
/// scene board's glowing block, whose edges cross texels, tells the two apart: worked out from Roblox's sharp picture of it, 1215, 1288
/// and 2255 pixels are more than a level off at Size 12, 24 and 56 with the bloom on every pixel and 25, 1 and none this way.
/// That the rays go with the bloom is read off two scenes of the board (post/fuzz-29 and fuzz-02), white at 253 where the sun's glow is blurred.
pub struct Lit<'v> {
	/// The bloom's first level (exposed light) and its weight
	pub glow: Option<(&'v wgpu::TextureView, f32)>,
	pub rays: Option<&'v wgpu::TextureView>,
	pub exposure: f32,
	/// The most exposed light a channel of the scene target holds
	pub cap: f32,
}

/// Render targets and passes of the post effects, encoded in order.
pub struct PostPasses<'a> {
	/// Made by the first effect a view draws ([`Lazy`])
	pipelines: &'a Lazy<PostPipelines>,
	views: Vec<wgpu::TextureView>,
	passes: Vec<(wgpu::BindGroup, &'a wgpu::RenderPipeline, usize)>,
}

impl<'a> PostPasses<'a> {
	pub fn new(pipelines: &'a Lazy<PostPipelines>) -> Self {
		Self { pipelines, views: Vec::new(), passes: Vec::new() }
	}

	fn target(&mut self, lease: &Lease, label: &str, (width, height): (u32, u32), format: wgpu::TextureFormat) -> usize {
		let view = lease.scratch_view(&wgpu::TextureDescriptor {
			label: Some(label),
			size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format,
			usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
			view_formats: &[],
		});
		self.views.push(view);
		self.views.len() - 1
	}

	pub fn view(&self, index: usize) -> &wgpu::TextureView {
		&self.views[index]
	}

	#[allow(clippy::too_many_arguments)]
	fn pass(&mut self, lease: &Lease, pipeline: &'a wgpu::RenderPipeline, source: &wgpu::TextureView, uniform: PostUniform, mid: &wgpu::TextureView, near: &wgpu::TextureView, depth: &wgpu::TextureView, target: usize) {
		let buffer = lease.buffer("post params", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&uniform));
		let group = lease.device().create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("post"),
			layout: &self.pipelines.layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) },
				wgpu::BindGroupEntry { binding: 1, resource: buffer.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.pipelines.sampler) },
				wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(mid) },
				wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(near) },
				wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(depth) },
			],
		});
		self.passes.push((group, pipeline, target));
	}

	/// A Gaussian of `sigma` texels of `source` (`size` texels), boxed down while sigma exceeds
	/// MAX_SIGMA; returns the blurred level and its texel size in source texels.
	#[allow(clippy::too_many_arguments)]
	fn gaussian(&mut self, lease: &Lease, source: &wgpu::TextureView, size: (u32, u32), sigma: f32, filler: &wgpu::TextureView, depth: &wgpu::TextureView, label: &str) -> (usize, f32) {
		let mut level = source.clone();
		let mut level_size = size;
		let mut texels = 1.0f32;
		while sigma / texels > MAX_SIGMA && level_size.0.min(level_size.1) > 8 {
			let next = (level_size.0.div_ceil(2), level_size.1.div_ceil(2));
			let target = self.target(lease, label, next, HDR_FORMAT);
			self.pass(lease, self.pipelines.pipeline(Pass::Down), &level, PostUniform::default(), filler, filler, depth, target);
			level = self.views[target].clone();
			level_size = next;
			texels *= 2.0;
		}
		// the boxes and the bilinear read back of a coarser level blur already: their variance comes off
		let upsampling = if texels > 1.0 { texels * texels / 6.0 } else { 0.0 };
		let remaining = ((sigma * sigma - (texels * texels - 1.0) / 12.0 - upsampling).max(0.0)).sqrt() / texels;
		(self.gaussian_passes(lease, &level, level_size, remaining.max(0.3), (remaining * 3.5).ceil(), filler, depth, label), texels)
	}

	/// The two passes of a Gaussian of `sigma` texels with `reach` texels to either side, both in texels of `level`; returns
	/// the blurred level.
	#[allow(clippy::too_many_arguments)]
	fn gaussian_passes(&mut self, lease: &Lease, level: &wgpu::TextureView, size: (u32, u32), sigma: f32, reach: f32, filler: &wgpu::TextureView, depth: &wgpu::TextureView, label: &str) -> usize {
		let uniform = |direction: f32| PostUniform { blur: [sigma, direction, reach, 0.0], ..Default::default() };
		let horizontal = self.target(lease, label, size, HDR_FORMAT);
		self.pass(lease, self.pipelines.pipeline(Pass::Blur), level, uniform(0.0), filler, filler, depth, horizontal);
		let vertical = self.target(lease, label, size, HDR_FORMAT);
		let input = self.views[horizontal].clone();
		self.pass(lease, self.pipelines.pipeline(Pass::Blur), &input, uniform(1.0), filler, filler, depth, vertical);
		vertical
	}

	/// BlurEffect on `color` (the scene's premultiplied √x, `size` render pixels) with `lit` on it, into a new target of the same
	/// kind; returns its index.
	#[allow(clippy::too_many_arguments)]
	pub fn blur(&mut self, lease: &Lease, color: &wgpu::TextureView, size: (u32, u32), blur: Blur, lit: &Lit, filler: &wgpu::TextureView, depth: &wgpu::TextureView) -> usize {
		let (glow, weight) = lit.glow.unwrap_or((filler, 0.0));
		let rays = lit.rays.unwrap_or(filler);
		let on_scene = [weight, lit.exposure, f32::from(lit.rays.is_some()), 0.0];
		// the sharp picture shows only under a share of 1
		let sharp = (blur.share < 1.0 && (lit.glow.is_some() || lit.rays.is_some())).then(|| {
			let target = self.target(lease, "blur scene", size, HDR_FORMAT);
			self.pass(lease, self.pipelines.pipeline(Pass::Lit), color, PostUniform { blur: on_scene, ..Default::default() }, glow, rays, depth, target);
			self.views[target].clone()
		});
		let most = (lit.cap / lit.exposure).sqrt();
		let boxed = self.target(lease, "blur level", blur.level, HDR_FORMAT);
		let texels = [size.0 as f32 / blur.level.0 as f32, size.1 as f32 / blur.level.1 as f32, most, 0.0];
		self.pass(lease, self.pipelines.pipeline(Pass::BlurDown), color, PostUniform { blur: on_scene, texels, ..Default::default() }, glow, rays, depth, boxed);
		let boxed = self.views[boxed].clone();
		let blurred = self.gaussian_passes(lease, &boxed, blur.level, blur.sigma, blur.reach, filler, depth, "blur level");
		let level = self.views[blurred].clone();
		let output = self.target(lease, "blurred", size, HDR_FORMAT);
		self.pass(lease, self.pipelines.pipeline(Pass::BlurOut), sharp.as_ref().unwrap_or(color), PostUniform { blur: [blur.share, 0.0, 0.0, 0.0], ..Default::default() }, &level, filler, depth, output);
		output
	}

	/// The far blur's level ([`DOF_FAR_REACH`]) of the scene target `color`, by its `depth`; read back over the whole view. `field` is
	/// what [`Self::field`]'s passes share.
	fn far_level(&mut self, lease: &Lease, color: &wgpu::TextureView, depth: &wgpu::TextureView, size: (u32, u32), field: PostUniform, filler: &wgpu::TextureView) -> wgpu::TextureView {
		let intensity = field.focus[2];
		let fine = intensity < DOF_FAR_FINE_BELOW;
		let cell = if fine { 1 } else { 2 };
		let supersample = field.view[3];
		let level = (size.0.div_ceil(cell * supersample as u32), size.1.div_ceil(cell * supersample as u32));
		let reduce = PostUniform { texels: [size.0 as f32 / level.0 as f32, size.1 as f32 / level.1 as f32, cell as f32, supersample], ..field };
		let mut target = self.target(lease, "dof far", level, HDR_FORMAT);
		self.pass(lease, self.pipelines.pipeline(Pass::Far), color, reduce, filler, filler, depth, target);
		// the fine level has its texels' sizes in its alpha
		let mut focus = filler.clone();
		if !fine {
			let values = self.target(lease, "dof far", level, HDR_FORMAT);
			self.pass(lease, self.pipelines.pipeline(Pass::FarFocus), color, reduce, filler, filler, depth, values);
			focus = self.views[values].clone();
		}
		let (reach, steps): (f32, &[Pass]) =
			if fine { (DOF_FAR_REACH, &[Pass::FarGather, Pass::FarGather]) } else { (DOF_FAR_RIM, &[Pass::FarCorners, Pass::FarRing, Pass::FarSmooth]) };
		for &step in steps {
			let source = self.views[target].clone();
			target = self.target(lease, "dof far", level, HDR_FORMAT);
			self.pass(lease, self.pipelines.pipeline(step), &source, PostUniform { blur: [reach * level.1 as f32 * intensity, intensity, 0.0, 0.0], ..Default::default() }, &focus, filler, depth, target);
		}
		self.views[target].clone()
	}

	/// The field alone: the scene target `color` (premultiplied √x, `size` render pixels) blurred by its
	/// `depth`, into a new target of the same kind; returns its index.
	#[allow(clippy::too_many_arguments)]
	fn field(&mut self, lease: &Lease, color: &wgpu::TextureView, depth: &wgpu::TextureView, size: (u32, u32), focus: [f32; 4], view: FieldView, filler: &wgpu::TextureView) -> usize {
		let focus = [focus[0], focus[1], focus[2], if has_near_layer(focus) { focus[3] } else { 0.0 }];
		let uniform = PostUniform { focus, lens: [view.near_plane, view.pull, 0.0, 0.0], view: [view.tangents[0], view.tangents[1], near_level(focus[3], size.1 / view.supersample) as f32, view.supersample as f32], ..Default::default() };
		let far = if focus[2] > 0.0 { self.far_level(lease, color, depth, size, uniform, filler) } else { filler.clone() };
		let near = if focus[3] > 0.0 { self.near_layer(lease, color, depth, size, uniform, filler) } else { filler.clone() };
		let output = self.target(lease, "dof", size, HDR_FORMAT);
		self.pass(lease, self.pipelines.pipeline(Pass::Dof), color, uniform, &far, &near, depth, output);
		output
	}

	/// The field's near layer (post.wgsl fs_dof_near_*): the radiance of `color` blurred on a level as coarse as NearIntensity says,
	/// with how near it is.
	fn near_layer(&mut self, lease: &Lease, color: &wgpu::TextureView, depth: &wgpu::TextureView, size: (u32, u32), field: PostUniform, filler: &wgpu::TextureView) -> wgpu::TextureView {
		let intensity = field.focus[3];
		let level = field.view[2] as u32;
		let texel = level * field.view[3] as u32;
		let working = (size.0.div_ceil(texel), size.1.div_ceil(texel));
		let reach = if level > 1 { DOF_NEAR_REACH } else { DOF_NEAR_FINE_REACH } * size.1 as f32 / field.view[3];
		let mut steps = vec![(Pass::NearLevel, [0.0; 4])];
		if level > 1 {
			steps.extend([0, 1].map(|direction| (Pass::NearBlur, [DOF_NEAR_OWN_BLUR[level as usize / 4][direction].sqrt() / level as f32, direction as f32, 0.0, 0.0])));
		}
		let spread = |direction: f32| (Pass::NearSpread, [reach * intensity / level as f32, direction, 0.0, 0.0]);
		steps.push(spread(1.0));
		if level == 4 {
			steps.push((Pass::NearRows, [0.0; 4]));
		}
		steps.push(spread(0.0));
		let mut source = color.clone();
		for (pass, blur) in steps {
			let target = self.target(lease, "dof near", working, HDR_FORMAT);
			self.pass(lease, self.pipelines.pipeline(pass), &source, PostUniform { blur, ..field }, filler, filler, depth, target);
			source = self.views[target].clone();
		}
		source
	}

	/// DepthOfFieldEffect on `color` (the scene's premultiplied √x, opaque) by the opaque scene's
	/// `depth` (its near blur by `near_depth`; field_depth.wgsl), into a new target of the same kind; `late` (what blends: layers of the same kind over
	/// transparent black, each with its far blur as a share of the largest, farthest first) is blurred
	/// by that share and laid over the field's far image in turn, the field's near blur taken after over
	/// all of it; returns its index.
	#[allow(clippy::too_many_arguments)]
	pub fn depth_of_field(&mut self, lease: &Lease, color: &wgpu::TextureView, depth: &wgpu::TextureView, near_depth: &wgpu::TextureView, size: (u32, u32), focus: [f32; 4], view: FieldView, filler: &wgpu::TextureView, late: &[(f32, &wgpu::TextureView)]) -> usize {
		let widest = far_sigma_widest((size.1 / view.supersample) as f32) * view.supersample as f32;
		let mut current = self.field(lease, color, depth, size, [focus[0], focus[1], focus[2], 0.0], view, filler);
		for (share, layer) in late {
			let (level, texels) = if *share > 0.0 {
				let (index, texels) = self.gaussian(lease, layer, size, share * widest, filler, depth, "late level");
				(self.views[index].clone(), texels)
			} else {
				((*layer).clone(), 1.0)
			};
			let below = self.views[current].clone();
			let over = self.target(lease, "dof and what blends", size, HDR_FORMAT);
			self.pass(lease, self.pipelines.pipeline(Pass::Over), &below, PostUniform { texels: [texels, 0.0, 0.0, 0.0], ..Default::default() }, &level, filler, depth, over);
			current = over;
		}
		if has_near_layer(focus) {
			let combined = self.views[current].clone();
			current = self.field(lease, &combined, near_depth, size, [focus[0], focus[1], 0.0, focus[3]], view, filler);
		}
		current
	}

	/// SunRaysEffect: what the rays add to the scene's radiance, at a quarter of the view's `size`
	/// (`depth`: the opaque parts', single-sampled); returns its index.
	pub fn sun_rays(&mut self, lease: &Lease, uniform: &SunRaysUniform, depth: &wgpu::TextureView, size: (u32, u32), filler: &wgpu::TextureView) -> usize {
		let quarter = (size.0.div_ceil(4), size.1.div_ceil(4));
		let sky = self.target(lease, "sun rays' sky", (size.0.div_ceil(2), size.1.div_ceil(2)), HDR_FORMAT);
		let open = self.target(lease, "sun rays' open way", quarter, HDR_FORMAT);
		let rays = self.target(lease, "sun rays", quarter, HDR_FORMAT);
		let buffer = lease.buffer("sun rays params", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(uniform));
		let (skies, ways) = (self.views[sky].clone(), self.views[open].clone());
		for (pass, source, target) in [(Pass::SunRaysSky, filler, sky), (Pass::SunRaysOpen, &skies, open), (Pass::SunRays, &ways, rays)] {
			let group = lease.device().create_bind_group(&wgpu::BindGroupDescriptor {
				label: Some("sun rays"),
				layout: &self.pipelines.layout,
				entries: &[
					wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) },
					wgpu::BindGroupEntry { binding: 1, resource: buffer.as_entire_binding() },
					wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.pipelines.sampler) },
					wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(filler) },
					wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(filler) },
					wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(depth) },
				],
			});
			self.passes.push((group, self.pipelines.pipeline(pass), target));
		}
		rays
	}

	/// Encodes every pass in order.
	pub fn encode(&self, encoder: &mut wgpu::CommandEncoder, profile: &super::profile::Profile) {
		for (group, pipeline, target) in &self.passes {
			let view = &self.views[*target];
			let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
				label: Some("post"),
				color_attachments: &[Some(wgpu::RenderPassColorAttachment {
					view,
					depth_slice: None,
					resolve_target: None,
					ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
				})],
				depth_stencil_attachment: None,
				timestamp_writes: profile.pass("post"),
				occlusion_query_set: None,
			});
			pass.set_pipeline(pipeline);
			pass.set_bind_group(0, group, &[]);
			pass.draw(0..3, 0..1);
		}
	}
}

