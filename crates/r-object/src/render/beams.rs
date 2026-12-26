//! Beams (notes/render.md "Beams"): a ribbon along a cubic Bézier curve between two attachments,
//! built on the CPU for every view (FaceCamera and ZOffset depend on the camera) and drawn with the
//! transparent geometry into the √-space scene target.

use std::ops::Range;

use glam::{Quat, Vec3};
use wgpu::util::DeviceExt;

use super::pipelines::{DEPTH_FORMAT, HDR_FORMAT, Maker, SAMPLE_COUNTS};
use crate::scene::Beam;

#[doc(hidden)]
pub use r_object_draw::render::beams::in_draw;
pub use in_draw::BeamVertex;

const COMMON: &str = include_str!("../../shaders/common.wgsl");
const BEAM: &str = include_str!("../../shaders/beam.wgsl");

/// An unlit beam shows Color² · Brightness at this radiance, like a sky texel (beam-shape: a white
/// Brightness-1 beam displays 223 of 255).
pub const BEAM_RADIANCE: f32 = 1.935;

/// The beam pipelines (per MSAA sample count, each made the first time a beam or a trail draws with
/// it), their texture bind group layout and sampler.
pub struct BeamPipelines {
	maker: Maker,
	layout: wgpu::BindGroupLayout,
	sampler: wgpu::Sampler,
	module: wgpu::ShaderModule,
	pipeline_layout: wgpu::PipelineLayout,
	pipelines: [std::sync::OnceLock<wgpu::RenderPipeline>; SAMPLE_COUNTS.len()],
	strip_ib: std::sync::OnceLock<wgpu::Buffer>,
}

impl BeamPipelines {
	pub fn new(maker: Maker, frame_layout: &wgpu::BindGroupLayout) -> Self {
		let device = &maker.device;
		let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("beam texture"),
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
		// repeats both ways: the image's first row shows along the far edge (beam-texture: stretch-1);
		// trilinear without anisotropy: a texture squeezed across the beam blurs along it too
		// (beam-texture: grid)
		let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
			label: Some("beam"),
			address_mode_u: wgpu::AddressMode::Repeat,
			address_mode_v: wgpu::AddressMode::Repeat,
			mag_filter: wgpu::FilterMode::Linear,
			min_filter: wgpu::FilterMode::Linear,
			mipmap_filter: wgpu::FilterMode::Linear,
			..Default::default()
		});
		let source = format!("{}\n{}\n{}", super::pipelines::shader_source("common.wgsl", COMMON), super::pipelines::shader_source("beam.wgsl", BEAM), super::pipelines::shader_source("voxel_read.wgsl", super::pipelines::VOXEL_READ));
		let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("beam"), source: wgpu::ShaderSource::Wgsl(source.into()) });
		let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("beam"), bind_group_layouts: &[frame_layout, &layout], push_constant_ranges: &[] });
		Self { layout, sampler, module, pipeline_layout, pipelines: Default::default(), strip_ib: std::sync::OnceLock::new(), maker }
	}

	/// Shared static quad-strip `u32` index buffer covering up to 1024 beam segments (`6,144` indices = 24 KB).
	/// Exact triangle vertex order per segment `s`: `(2s, 2s+1, 2s+3)` and `(2s, 2s+3, 2s+2)` matching `[a, b, d, a, d, c]`.
	pub fn strip_ib(&self) -> &wgpu::Buffer {
		self.strip_ib.get_or_init(|| {
			let mut indices = Vec::with_capacity(1024 * 6);
			for s in 0..1024u32 {
				let base = s * 2;
				indices.extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
			}
			self.maker.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
				label: Some("beam strip ib"),
				contents: bytemuck::cast_slice(&indices),
				usage: wgpu::BufferUsages::INDEX,
			})
		})
	}

	pub fn pipeline(&self, samples: u32) -> &wgpu::RenderPipeline {
		// (a sample count the pipelines are not made for draws with the first's)
		let index = SAMPLE_COUNTS.iter().position(|&count| count == samples).unwrap_or(0);
		self.maker.once(&self.pipelines[index], &"beam", || {
			// premultiplied in √x; the alpha written is opacity · (1 - LightEmission): 0 adds the beam
			let blend = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
			self.maker.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some("beam"),
				layout: Some(&self.pipeline_layout),
				vertex: wgpu::VertexState { module: &self.module, entry_point: Some("vs_beam"), buffers: &[BeamVertex::layout()], compilation_options: Default::default() },
				primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
				depth_stencil: Some(wgpu::DepthStencilState {
					format: DEPTH_FORMAT,
					depth_write_enabled: false,
					depth_compare: wgpu::CompareFunction::GreaterEqual,
					stencil: Default::default(),
					bias: Default::default(),
				}),
				multisample: wgpu::MultisampleState { count: SAMPLE_COUNTS[index], mask: !0, alpha_to_coverage_enabled: false },
				fragment: Some(wgpu::FragmentState {
					module: &self.module,
					entry_point: Some("fs_beam"),
					targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(wgpu::BlendState { color: blend, alpha: blend }), write_mask: wgpu::ColorWrites::ALL })],
					compilation_options: Default::default(),
				}),
				multiview: None,
				cache: self.maker.cache.as_ref(),
			})
		})
	}

	/// A texture's bind group for beams and trails.
	pub fn texture_group(&self, device: &wgpu::Device, view: &wgpu::TextureView) -> wgpu::BindGroup {
		device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("beam texture"),
			layout: &self.layout,
			entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) }],
		})
	}
}

/// The box the vertices with LightInfluence span (beams and trails read the voxels where they are).
#[doc(hidden)]
pub fn lit_bounds(vertices: &[BeamVertex]) -> Option<(Vec3, Vec3)> {
	super::voxel_field::bounds(vertices.iter().filter(|vertex| vertex.params[1] > 0.0).map(|vertex| Vec3::from(vertex.position)), 0.0)
}

/// A view's beam geometry: one vertex buffer, each beam's vertex range and the point it sorts by.
pub struct ViewBeams {
	#[doc(hidden)]
	pub buffer: Option<wgpu::Buffer>,
	pub draws: Vec<BeamDraw>,
	/// The box where its beams with LightInfluence read the lights' voxels (render::voxel_field).
	pub lit: Option<(Vec3, Vec3)>,
}

pub struct BeamDraw {
	pub beam: usize,
	pub vertices: Range<u32>,
	/// When `indexed`, draw `0..index_count` from `BeamPipelines::strip_ib()` with `base_vertex`.
	pub indexed: bool,
	pub base_vertex: i32,
	pub index_count: u32,
	pub center: Vec3,
	/// As `ParticleDraw`'s: whether it adds light (LightEmission above 0), whether it blends over what is there
	/// (below 1), and the box it covers in clip space, for the scene target's cap
	pub adds: bool,
	pub over: bool,
	pub screen: [f32; 4],
	/// Indirect draw slot in `GatedEffectsGpu::draw_indirect` when GPU occlusion gates this `z_offset > 0` draw.
	pub indirect_slot: Option<u32>,
	/// Indirect cap-quad slot in `GatedEffectsGpu::cap_indirect` when GPU occlusion gates this `adds && z_offset > 0` draw.
	pub cap_slot: Option<u32>,
}

#[doc(hidden)]
pub fn beam_curve_hash(beam: &Beam, segs: u32) -> u64 {
	#[inline]
	fn mix(h: &mut u64, v: u32) {
		*h ^= v as u64;
		*h = h.wrapping_mul(0x0100_0000_01b3);
	}
	let mut h = 0xcbf2_9ce4_8422_2325u64;
	for cf in [&beam.attachment0, &beam.attachment1] {
		for f in cf.to_cols_array() {
			mix(&mut h, f.to_bits());
		}
	}
	mix(&mut h, segs);
	mix(&mut h, beam.texture_mode);
	mix(&mut h, u32::from(beam.face_camera));
	mix(&mut h, beam.curve_size0.to_bits());
	mix(&mut h, beam.curve_size1.to_bits());
	mix(&mut h, beam.width0.to_bits());
	mix(&mut h, beam.width1.to_bits());
	mix(&mut h, beam.texture_length.to_bits());
	mix(&mut h, beam.brightness.to_bits());
	mix(&mut h, beam.light_influence.to_bits());
	mix(&mut h, beam.light_emission.to_bits());
	mix(&mut h, beam.color.len() as u32);
	for &(t, c) in &beam.color {
		mix(&mut h, t.to_bits());
		mix(&mut h, c.x.to_bits());
		mix(&mut h, c.y.to_bits());
		mix(&mut h, c.z.to_bits());
	}
	mix(&mut h, beam.transparency.len() as u32);
	for &(t, v, e) in &beam.transparency {
		mix(&mut h, t.to_bits());
		mix(&mut h, v.to_bits());
		mix(&mut h, e.to_bits());
	}
	h
}

#[doc(hidden)]
pub fn build_cached_beam_curve(beam: &Beam, segments: usize) -> super::indirect::CachedBeamCurve {
	let (a0, a1) = (&beam.attachment0, &beam.attachment1);
	let ctrl = control(beam);
	let (rotation0, rotation1) = (rotation(a0), rotation(a1));
	let y0 = rotation0 * Vec3::Y;
	let points: Vec<Vec3> = (0..=segments).map(|index| bezier(ctrl, index as f32 / segments as f32)).collect();
	let mut along = Vec::with_capacity(points.len());
	let mut length = 0.0f32;
	for (index, point) in points.iter().enumerate() {
		if index > 0 {
			length += point.distance(points[index - 1]);
		}
		along.push(length);
	}
	let emission = beam.brightness.max(0.0) * BEAM_RADIANCE;
	let params = [emission, beam.light_influence.clamp(0.0, 1.0), beam.light_emission, 0.0];
	if length < 1e-5 {
		return super::indirect::CachedBeamCurve {
			empty: true,
			y0,
			params,
			rows: Vec::new(),
			base_verts: Vec::new(),
			lit_bounds: None,
			screen_cache: None,
		};
	}
	let texture_length = if beam.texture_length.abs() > 1e-6 { beam.texture_length } else { 1e-6 };
	let max_width = beam.width0.max(beam.width1);
	let colors: [Vec3; SEQUENCE_SAMPLES] = std::array::from_fn(|k| beam.color_at(k as f32 / (SEQUENCE_SAMPLES - 1) as f32));
	let transparencies: [f32; SEQUENCE_SAMPLES] = std::array::from_fn(|k| beam.transparency_at(k as f32 / (SEQUENCE_SAMPLES - 1) as f32));
	let mut rows = Vec::with_capacity(points.len());
	let mut base_verts = if beam.face_camera { Vec::new() } else { Vec::with_capacity(points.len() * 2) };
	let mut lit_min = Vec3::splat(f32::INFINITY);
	let mut lit_max = Vec3::splat(f32::NEG_INFINITY);
	for index in kept_rows(&points) {
		let point = points[index];
		let f = along[index] / length;
		let tangent = row_tangent(ctrl, index, segments);
		let half_width = (beam.width0 + (beam.width1 - beam.width0) * f).max(0.0) * 0.5;
		let (pos_a_base, pos_b_base) = if beam.face_camera {
			(Vec3::ZERO, Vec3::ZERO)
		} else {
			let side = twist(rotation0, rotation1, f);
			(point + side * half_width, point - side * half_width)
		};
		let u_base = match beam.texture_mode {
			0 => f * beam.texture_length,
			_ => along[index] / texture_length,
		};
		let color = resampled(&colors, f, |a, b, w| a + (b - a) * w);
		let opacity = 1.0 - resampled(&transparencies, f, |a, b, w| a + (b - a) * w).clamp(0.0, 1.0);
		let q = (half_width * 2.0).max(max_width * 1e-3).max(1e-6);
		let col = vertex_color(color, opacity);
		if !beam.face_camera {
			let uq = u_base * q;
			base_verts.push(BeamVertex { position: pos_a_base.into(), uvq: [uq, 0.0, q], color: col, params });
			base_verts.push(BeamVertex { position: pos_b_base.into(), uvq: [uq, q, q], color: col, params });
			lit_min = lit_min.min(pos_a_base).min(pos_b_base);
			lit_max = lit_max.max(pos_a_base).max(pos_b_base);
		}
		rows.push(super::indirect::CachedBeamRow {
			point,
			tangent,
			half_width,
			u_base,
			color: col,
			q,
		});
	}
	let lit_bounds = (!beam.face_camera && !rows.is_empty()).then_some((lit_min, lit_max));
	super::indirect::CachedBeamCurve { empty: false, y0, params, rows, base_verts, lit_bounds, screen_cache: None }
}

/// A beam's box for the occlusion culling, where it stands before its ZOffset: its ends, widened by half its width
/// and half its CurveSize either way (cost::Analysis's).
#[doc(hidden)]
pub fn bounds(beam: &Beam) -> (Vec3, Vec3) {
	let (a, b) = (Vec3::from(beam.attachment0.translation), Vec3::from(beam.attachment1.translation));
	let reach = (beam.width0.abs().max(beam.width1.abs()) + beam.curve_size0.abs().max(beam.curve_size1.abs())) * 0.5;
	(a.min(b) - Vec3::splat(reach), a.max(b) + Vec3::splat(reach))
}

/// The box holding every point of a beam where it stands, before its ZOffset: its curve's control points (the curve
/// stays within them), widened by half its width; for a straight beam its ends and half its width.
#[doc(hidden)]
pub fn extent(beam: &Beam) -> (Vec3, Vec3) {
	let points = control(beam);
	let reach = Vec3::splat(beam.width0.abs().max(beam.width1.abs()) * 0.5);
	let (low, high) = points.iter().fold((points[0], points[0]), |(low, high), point| (low.min(*point), high.max(*point)));
	(low - reach, high + reach)
}

/// A beam's cubic Bézier: P1 CurveSize0 along Attachment0's X axis, P2 CurveSize1 against Attachment1's (beam-shape:
/// curve); a straight beam is cut evenly (beam-color: gradient3-s10 keeps a vertex at 0.3).
fn control(beam: &Beam) -> [Vec3; 4] {
	let (a0, a1) = (&beam.attachment0, &beam.attachment1);
	let (start, end) = (Vec3::from(a0.translation), Vec3::from(a1.translation));
	if beam.curve_size0 == 0.0 && beam.curve_size1 == 0.0 {
		[start, start.lerp(end, 1.0 / 3.0), start.lerp(end, 2.0 / 3.0), end]
	} else {
		[start, start + Vec3::from(a0.matrix3.x_axis).normalize_or_zero() * beam.curve_size0, end - Vec3::from(a1.matrix3.x_axis).normalize_or_zero() * beam.curve_size1, end]
	}
}

/// A curved FaceCamera beam has one width direction across the plane of the eye and the two
/// attachments. Only the row centres trace the curve. Turning the width with each tangent instead
/// swings the ends and changes which parts of the ribbon pass through the floor.
#[doc(hidden)]
pub fn face_camera_side(beam: &Beam, eye: Vec3, y0: Vec3) -> impl FnMut(Vec3, Vec3) -> Vec3 {
	let fixed = if beam.face_camera && (beam.curve_size0 != 0.0 || beam.curve_size1 != 0.0) {
		// Subtract in double precision too. Rounding the two vectors separately can give an
		// exactly end-on view a spurious width direction when the cross product cancels.
		let start = Vec3::from(beam.attachment0.translation).as_dvec3();
		let end = Vec3::from(beam.attachment1.translation).as_dvec3();
		(eye.as_dvec3() - start).cross(end - start).try_normalize().map(|side| side.as_vec3())
	} else {
		None
	};
	let mut previous = None;
	move |point: Vec3, tangent: Vec3| {
		if let Some(side) = fixed {
			return side;
		}
		// Keep the straight path, also used where the attachments and eye define no plane.
		// Where a loop doubles back, keep successive sides aligned so the strip never twists.
		let side = (eye - point).cross(tangent).normalize_or(y0);
		let side = match previous {
			Some(last) if side.dot(last) < 0.0 => -side,
			_ => side,
		};
		previous = Some(side);
		side
	}
}

/// The width direction a fraction `f` of the way from Attachment0 to Attachment1: the Y axis of
/// their rotations slerped, not a normalised lerp of the axes (beam-shape: twist), nor a slerp of
/// the Y axes alone (beam-misc: twist-diagonal, Attachment1 turned about the diagonal).
fn twist(rotation0: Quat, rotation1: Quat, f: f32) -> Vec3 {
	rotation0.slerp(rotation1, f) * Vec3::Y
}

/// An attachment's rotation (its CFrame may carry scale from an odd parent; only the axes count).
fn rotation(cframe: &glam::Affine3A) -> Quat {
	let m = cframe.matrix3;
	let x = Vec3::from(m.x_axis).normalize_or(Vec3::X);
	let y = Vec3::from(m.y_axis);
	let z = x.cross(y).normalize_or(Vec3::Z);
	Quat::from_mat3(&glam::Mat3::from_cols(x, z.cross(x), z))
}

fn bezier(p: [Vec3; 4], t: f32) -> Vec3 {
	let u = 1.0 - t;
	p[0] * (u * u * u) + p[1] * (3.0 * u * u * t) + p[2] * (3.0 * u * t * t) + p[3] * (t * t * t)
}

#[doc(hidden)]
pub fn row_tangent(p: [Vec3; 4], index: usize, segments: usize) -> Vec3 {
	let t = index as f32 / segments as f32;
	let u = 1.0 - t;
	let tangent = (p[1] - p[0]) * (3.0 * u * u) + (p[2] - p[1]) * (6.0 * u * t) + (p[3] - p[2]) * (3.0 * t * t);
	if tangent.length_squared() >= 1e-10 {
		return tangent.normalize_or(Vec3::X);
	}

	// At a fold or a zero CurveSize end, use the neighbouring segment. Subtracting two
	// rounded world positions can tilt a very short segment even on a single axis.
	let first = index.min(segments - 1);
	let [_, a, b, c] = p.map(|v| v.as_dvec3() - p[0].as_dvec3());
	let local = |row: usize| {
		let t = row as f64 / segments as f64;
		let u = 1.0 - t;
		a * (3.0 * u * u * t) + b * (3.0 * u * t * t) + c * (t * t * t)
	};
	(local(first + 1) - local(first)).normalize_or(glam::DVec3::X).as_vec3()
}

/// A vertex reads the beam's sequences this far (of the beam's length) before its place: a channel rising through a whole
/// 255th shows the one below it, a falling one keeps it, and the last vertex of a channel that ends at 1 shows 254
/// (beams/color-gradient on the board, red to green to blue over ten segments: its vertices ask for 0, 50, 101, 152, 203 on
/// the way up, 255, 204, 153, 102, 51 on the way down and 254 at the end, each within 0.15).
const READ_BEFORE: f32 = 1e-5;

/// A beam's vertex holds its colour and opacity (1 - Transparency) in whole 255ths, cut down, as a particle does
/// ([`super::particles::cut_to_255ths`]): seven flat beams on the board of colours and transparencies between them (fuzz-00, -03,
/// -06, -08, -18, -19, -22) are 0.39 levels of 255 off Roblox's with both cut, 0.55 with neither, 0.64 rounded.
fn vertex_color(color: Vec3, opacity: f32) -> [f32; 4] {
	let cut = super::particles::cut_to_255ths;
	[cut(color.x), cut(color.y), cut(color.z), cut(opacity)]
}

/// A row of a beam's curve nearer than this to the row before it (studs) is left out: 19 beams that turn back on themselves,
/// recorded from 30 and from 120 studs with FaceCamera on and off, end at the row before the turn while that is 0.0146 to 0.0484
/// studs short of it and at the turn from 0.0585 on, whatever that is in pixels.
const ROW_GAP: f32 = 0.05;

/// Which rows of a beam's curve its ribbon has: its first, its last and between them each at least [`ROW_GAP`] from the last one kept.
/// (Measured from the last one kept: straight beams of rows 0.02 and 0.03 studs apart, coloured row by row, show the colours of every
/// third and every second row, within 2 levels of 255.)
fn kept_rows(points: &[Vec3]) -> impl Iterator<Item = usize> + '_ {
	let mut last = points[0];
	(0..points.len()).filter(move |&index| {
		let keep = index == 0 || index + 1 == points.len() || points[index].distance(last) >= ROW_GAP;
		if keep {
			last = points[index];
		}
		keep
	})
}

/// How many evenly spaced values a beam's Color and Transparency sequences are sampled into.
#[doc(hidden)]
pub const SEQUENCE_SAMPLES: usize = 32;

/// A resampled sequence at `f` (0..1), linear between its samples.
#[doc(hidden)]
pub fn resampled<T: Copy>(samples: &[T], f: f32, lerp: impl Fn(T, T, f32) -> T) -> T {
	let position = (f - READ_BEFORE).clamp(0.0, 1.0) * (samples.len() - 1) as f32;
	let index = (position.floor() as usize).min(samples.len() - 2);
	lerp(samples[index], samples[index + 1], position - index as f32)
}

/// The segments a beam is drawn with from `eye`: all of them while its farther attachment is within
/// 200 studs, then Segments · (1000 - d) / 800 rounded down (`super::distance_lod`), d that
/// attachment's distance, at least a tenth of them and at least one. Its Color and Transparency are
/// taken at those vertices only, so a beam transparent at both ends vanishes once it is down to one
/// segment (an effect's sky beams).
/// beam-lod-grid (faded beams, Segments 2 to 12, 40 to 2,350 studs; a beam's middle shows its count,
/// opaque for an even one, 1 - 1 / n for an odd one): every count, odd and even, where the rule puts
/// it, FaceCamera on or off, and a curved beam's polyline loses its corners alike; beam-lod-edges:
/// Segments 2, 3, 4 and 5 vanish between 199 and 202, 465 and 470, 597 and 603, 677 and 683 studs
/// (200, 467, 600 and 680 by the rule), at 2,000 studs Segments 18 is gone and 20 shows (the tenth),
/// beams reaching from 300 to 900 studs vanish whichever end is Attachment0 (the midpoint, 600, would
/// keep 2), and the same with the camera turned 25 degrees (the distance, not the depth);
/// beam-lod-few: a beam four times as wide alike.
pub fn lod_segments(segments: u32, start: Vec3, end: Vec3, eye: Vec3) -> usize {
	let distance = eye.distance(start).max(eye.distance(end));
	let factor = super::distance_lod(distance).max(0.1);
	((segments.clamp(1, 1024) as f32 * factor).floor() as usize).max(1)
}

/// Appends a beam's triangles (a list) seen from `eye` (`back`: the camera's backward axis); returns
/// the point it sorts by among transparent geometry: midway between its attachments, not the curve's
/// middle (beam-sort: a U-shaped beam sorts behind glass in front of its bulge), moved by ZOffset.
pub fn triangles(beam: &Beam, eye: Vec3, back: Vec3, out: &mut Vec<BeamVertex>) -> Vec3 {
	let (a0, a1) = (&beam.attachment0, &beam.attachment1);
	let start = Vec3::from(a0.translation);
	let end = Vec3::from(a1.translation);
	let control = control(beam);
	let (rotation0, rotation1) = (rotation(a0), rotation(a1));
	let y0 = rotation0 * Vec3::Y;
	let segments = lod_segments(beam.segments, start, end, eye);
	let points: Vec<Vec3> = (0..=segments).map(|index| bezier(control, index as f32 / segments as f32)).collect();
	// distance along the polyline from Attachment0
	let mut along = Vec::with_capacity(points.len());
	let mut length = 0.0;
	for (index, point) in points.iter().enumerate() {
		if index > 0 {
			length += point.distance(points[index - 1]);
		}
		along.push(length);
	}
	// a beam with both attachments on one point and no curve draws nothing (vfx-beam-zero: facing the
	// camera, flat and with its second attachment turned, where r-object's rows took their directions from
	// rounding and drew a diamond or a pinwheel; an effect's chain; 0.001 studs apart Studio draws
	// a speck, a curved one its loop)
	if length < 1e-5 {
		return (start + end) * 0.5 + back * beam.z_offset;
	}
	let emission = beam.brightness.max(0.0) * BEAM_RADIANCE;
	let params = [emission, beam.light_influence.clamp(0.0, 1.0), beam.light_emission, 0.0];
	let texture_length = if beam.texture_length.abs() > 1e-6 { beam.texture_length } else { 1e-6 };
	let max_width = beam.width0.max(beam.width1);
	// Color and Transparency as Studio samples them: 32 values at k / 31, linear in between
	// (beam-sequence: keypoints between those times lose their corners)
	let colors: Vec<Vec3> = (0..SEQUENCE_SAMPLES).map(|k| beam.color_at(k as f32 / (SEQUENCE_SAMPLES - 1) as f32)).collect();
	let transparencies: Vec<f32> = (0..SEQUENCE_SAMPLES).map(|k| beam.transparency_at(k as f32 / (SEQUENCE_SAMPLES - 1) as f32)).collect();
	let mut rows = Vec::with_capacity(points.len());
	let mut camera_side = face_camera_side(beam, eye, y0);
	for index in kept_rows(&points) {
		let point = points[index];
		let t = index as f32 / segments as f32;
		// width, twist, Color and Transparency follow the distance along the beam, not the curve's
		// parameter (beam-shape: pitch's twist; beam-color: curve-gradient)
		let f = if length > 1e-6 { along[index] / length } else { t };
		let tangent = row_tangent(control, index, segments);
		// Without FaceCamera the width follows the attachments' slerped Y axes (beam-shape: pitch, twist).
		let side = if beam.face_camera { camera_side(point, tangent) } else { twist(rotation0, rotation1, f) };
		let half_width = (beam.width0 + (beam.width1 - beam.width0) * f).max(0.0) * 0.5;
		// ZOffset moves the whole beam towards the camera along its view axis, so it also grows on
		// screen (beam-order: zoffset-oblique, 3 studs at 42 studs is 7.5 % larger)
		let toward = |position: Vec3| position + back * beam.z_offset;
		// along the beam from Attachment0: Stretch repeats the image TextureLength times over the whole
		// length, Wrap and Static every TextureLength studs (beam-texture: stretch-3, wrap-3; Static
		// equals Wrap at rest, also when the beam is moved along its line); TextureSpeed moves the
		// image towards Attachment1 by its offset in repeats
		let u = match beam.texture_mode {
			0 => f * beam.texture_length,
			_ => along[index] / texture_length,
		} - beam.texture_offset;
		let color = resampled(&colors, f, |a, b, w| a + (b - a) * w);
		let opacity = 1.0 - resampled(&transparencies, f, |a, b, w| a + (b - a) * w).clamp(0.0, 1.0);
		let q = (half_width * 2.0).max(max_width * 1e-3).max(1e-6);
		let vertex = |position: Vec3, v: f32| BeamVertex { position: toward(position).into(), uvq: [u * q, v * q, q], color: vertex_color(color, opacity), params };
		rows.push((vertex(point + side * half_width, 0.0), vertex(point - side * half_width, 1.0)));
	}
	for pair in rows.windows(2) {
		let ((a, b), (c, d)) = (pair[0], pair[1]);
		out.extend_from_slice(&[a, b, d, a, d, c]);
	}
	(start + end) * 0.5 + back * beam.z_offset
}

