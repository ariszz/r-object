//! Beams (notes/render.md "Beams"): a ribbon along a cubic Bézier curve between two attachments,
//! built on the CPU for every view (FaceCamera and ZOffset depend on the camera) and drawn with the
//! transparent geometry into the √-space scene target.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{Quat, Vec3};
use wgpu::util::DeviceExt;

use super::camera::Camera;
use super::pipelines::{DEPTH_FORMAT, HDR_FORMAT, Maker, SAMPLE_COUNTS};
use super::resources::TextureUse;
use crate::scene::{Beam, Scene};

const COMMON: &str = include_str!("../../shaders/common.wgsl");
const BEAM: &str = include_str!("../../shaders/beam.wgsl");

/// An unlit beam shows Color² · Brightness at this radiance, like a sky texel (beam-shape: a white
/// Brightness-1 beam displays 223 of 255).
pub const BEAM_RADIANCE: f32 = 1.935;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct BeamVertex {
	pub position: [f32; 3],
	/// (u, v) times q, and q (the local width): u runs along the beam (the image's y), v across it
	/// (the image's x), projectively over each segment's trapezoid (beam-texture: taper)
	pub uvq: [f32; 3],
	/// sRGB Color and opacity (1 - Transparency) here
	pub color: [f32; 4],
	/// x emission (Brightness · BEAM_RADIANCE), y LightInfluence, z LightEmission, w unused
	pub params: [f32; 4],
}

impl BeamVertex {
	const ATTRIBUTES: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x4];

	fn layout() -> wgpu::VertexBufferLayout<'static> {
		wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<BeamVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &Self::ATTRIBUTES }
	}
}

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
pub(super) fn lit_bounds(vertices: &[BeamVertex]) -> Option<(Vec3, Vec3)> {
	super::voxel_field::bounds(vertices.iter().filter(|vertex| vertex.params[1] > 0.0).map(|vertex| Vec3::from(vertex.position)), 0.0)
}

/// A view's beam geometry: one vertex buffer, each beam's vertex range and the point it sorts by.
pub struct ViewBeams {
	pub(super) buffer: Option<wgpu::Buffer>,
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

impl super::Renderer {
	/// Each beam's texture bind group: white without a texture and where it cannot be loaded (a solid ribbon).
	pub(super) fn beam_textures_with(&self, scene: &Scene, preloaded: &HashMap<String, Arc<super::resources::GpuTexture>>, missing: &mut Vec<String>) -> Vec<Option<Arc<wgpu::BindGroup>>> {
		let mut groups: HashMap<Option<String>, Option<Arc<wgpu::BindGroup>>> = HashMap::new();
		scene
			.beams
			.iter()
			.map(|beam| {
				groups
					.entry(beam.texture.clone())
					.or_insert_with(|| {
						let texture = match beam.texture.as_ref().map(|uri| {
							let key = uri.to_string();
							match preloaded.get(&key) {
								Some(tex) => Ok(tex.clone()),
								None => self.effect_image(&key, TextureUse::Color),
							}
						}) {
							None => None,
							Some(Ok(texture)) => {
								// one drawn in place of another: drawn, and reported
								missing.extend(texture.stand_in.as_deref().map(|why| format!("{}: {why}", beam.path)));
								Some(texture)
							}
							Some(Err(error)) => {
								if !error.is::<super::streaming::Pending>() {
									missing.push(format!("{}: {error:#} (drawn without its texture)", beam.path));
								}
								None
							}
						};
						let view = texture.as_ref().map_or_else(|| self.defaults.white.view.clone(), |texture| texture.view());
						Some(Arc::new(self.beams.texture_group(&self.gpu.device, &view)))
					})
					.clone()
			})
			.collect()
	}

	/// The beams seen from `camera`, of those the view holds where they stand ([`extent`]), as indexed ribbons of `2*(segs+1)` vertices. `indirect_scene` keeps between frames each curve's rows, the vertices
	/// and screen rectangle of a ribbon that does not turn to the camera, and the vertex buffer.
	pub(super) fn beam_geometry_fast(&self, scene: &Scene, indirect_scene: &super::indirect::IndirectScene, camera: &Camera, aspect: f32) -> ViewBeams {
		if scene.beams.is_empty() {
			return ViewBeams { buffer: None, draws: Vec::new(), lit: None };
		}
		let view_proj = camera.view_projection(aspect);
		let vp_bits: [u32; 16] = bytemuck::cast(view_proj.to_cols_array());
		let back = Vec3::from(camera.world.z_axis).normalize_or(Vec3::Z);
		let planes: [(Vec3, Vec3, f32); 6] = super::indirect::frustum_planes(view_proj).map(|p| {
			let n = Vec3::new(p[0], p[1], p[2]);
			(n, n.abs(), p[3])
		});
		let mut draws: Vec<BeamDraw> = Vec::with_capacity(scene.beams.len());
		let mut lit_min = Vec3::splat(f32::INFINITY);
		let mut lit_max = Vec3::splat(f32::NEG_INFINITY);
		let mut any_lit = false;

		let (_, buffer) = indirect_scene.build_beams(&self.gpu, |curves, vertices| {
			for (index, beam) in scene.beams.iter().enumerate() {
				// a Roblox client tests a beam against the view where it stands, before its ZOffset moves it: one off the
				// view's side or behind the eye that a negative ZOffset would bring into view is not drawn
				// (`fixtures/draw-order.luau` "zoff", "zedge" in a client: beams 1 wide 8 studs out at ZOffset -24 whose
				// near end lies 0.2, 0.4 and 0.6 studs past the view's side draw 32 out, one 1 past does not, as the box
				// round its ends and half its width puts them against the view's tilted side, which it leaves at 0.84)
				let (low, high) = extent(beam);
				let center = (low + high) * 0.5;
				let half = (high - low) * 0.5;
				let margin = 1e-4 + (center.abs().max_element() + half.max_element()) * 2e-6;
				let ext = half + Vec3::splat(margin);
				if planes.iter().any(|&(n, abs_n, w)| n.dot(center) + w + abs_n.dot(ext) < 0.0) {
					continue;
				}
				let start_pt = Vec3::from(beam.attachment0.translation);
				let end_pt = Vec3::from(beam.attachment1.translation);
				let segs = lod_segments(beam.segments, start_pt, end_pt, camera.stand());
				let key = beam_curve_hash(beam, segs as u32);
				let curve = curves.entry(key).or_insert_with(|| build_cached_beam_curve(beam, segs));
				if curve.empty {
					continue;
				}
				let v_start = vertices.len() as u32;
				let z_shift = back * beam.z_offset;
				let z_zero = beam.z_offset == 0.0;
				let tex_off = beam.texture_offset;
				let params = curve.params;
				let has_lit = params[1] > 0.0;
				let seg_count = (curve.rows.len() - 1) as u32;

				let (screen, screen_behind) = if !beam.face_camera {
					// Pre-built static ribbon: copy `base_verts` and patch only `position` (if z_offset != 0) & `uvq[0]` (if tex_off != 0).
					let base_len = curve.base_verts.len();
					vertices.extend_from_slice(&curve.base_verts);
					let dst = &mut vertices[v_start as usize..v_start as usize + base_len];
					if !z_zero {
						for v in dst.iter_mut() {
							v.position[0] += z_shift.x;
							v.position[1] += z_shift.y;
							v.position[2] += z_shift.z;
						}
					}
					if tex_off != 0.0 {
						for (ri, row) in curve.rows.iter().enumerate() {
							let uq = (row.u_base - tex_off) * row.q;
							dst[ri * 2].uvq[0] = uq;
							dst[ri * 2 + 1].uvq[0] = uq;
						}
					}
					if has_lit && let Some((lmin, lmax)) = curve.lit_bounds {
						if z_zero {
							lit_min = lit_min.min(lmin);
							lit_max = lit_max.max(lmax);
						} else {
							for v in dst.iter() {
								let p = Vec3::from(v.position);
								lit_min = lit_min.min(p);
								lit_max = lit_max.max(p);
							}
						}
						any_lit = true;
					}
					let z_bits = beam.z_offset.to_bits();
					if let Some((c_vp, c_z, c_scr, c_beh)) = curve.screen_cache
						&& c_vp == vp_bits
						&& c_z == z_bits
					{
						(c_scr, c_beh)
					} else {
						let mut scr = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
						let mut beh = false;
						for v in dst.iter() {
							let clip = view_proj * Vec3::from(v.position).extend(1.0);
							if clip.w <= 1e-4 {
								beh = true;
								break;
							}
							let inv_w = 1.0 / clip.w;
							let nx = clip.x * inv_w;
							let ny = clip.y * inv_w;
							scr[0] = scr[0].min(nx);
							scr[1] = scr[1].min(ny);
							scr[2] = scr[2].max(nx);
							scr[3] = scr[3].max(ny);
						}
						curve.screen_cache = Some((vp_bits, z_bits, scr, beh));
						(scr, beh)
					}
				} else {
					// FaceCamera ribbon: emit 2*(segs+1) indexed vertices directly.
					let mut scr = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
					let mut beh = false;
					let mut camera_side = face_camera_side(beam, camera.eye, curve.y0);
					for row in &curve.rows {
						let side = camera_side(row.point, row.tangent);
						let half = side * row.half_width;
						let pos_a = (row.point + half) + z_shift;
						let pos_b = (row.point - half) + z_shift;
						if has_lit {
							lit_min = lit_min.min(pos_a).min(pos_b);
							lit_max = lit_max.max(pos_a).max(pos_b);
							any_lit = true;
						}
						if !beh {
							let ca = view_proj * pos_a.extend(1.0);
							let cb = view_proj * pos_b.extend(1.0);
							if ca.w <= 1e-4 || cb.w <= 1e-4 {
								beh = true;
							} else {
								let ax = ca.x / ca.w;
								let ay = ca.y / ca.w;
								let bx = cb.x / cb.w;
								let by = cb.y / cb.w;
								scr[0] = scr[0].min(ax).min(bx);
								scr[1] = scr[1].min(ay).min(by);
								scr[2] = scr[2].max(ax).max(bx);
								scr[3] = scr[3].max(ay).max(by);
							}
						}
						let uq = (row.u_base - tex_off) * row.q;
						let q = row.q;
						vertices.push(BeamVertex { position: pos_a.into(), uvq: [uq, 0.0, q], color: row.color, params });
						vertices.push(BeamVertex { position: pos_b.into(), uvq: [uq, q, q], color: row.color, params });
					}
					(scr, beh)
				};

				let center = (start_pt + end_pt) * 0.5 + z_shift;
				draws.push(BeamDraw {
					beam: index,
					vertices: v_start..vertices.len() as u32,
					indexed: true,
					base_vertex: v_start as i32,
					index_count: seg_count * 6,
					center,
					adds: beam.light_emission > 0.0,
					over: beam.light_emission < 1.0,
					screen: if screen_behind { [-1.0, -1.0, 1.0, 1.0] } else { screen },
					indirect_slot: None,
					cap_slot: None,
				});
			}
		});
		let lit = any_lit.then_some((lit_min, lit_max));
		ViewBeams { buffer, draws, lit }
	}
}

fn beam_curve_hash(beam: &Beam, segs: u32) -> u64 {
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

fn build_cached_beam_curve(beam: &Beam, segments: usize) -> super::indirect::CachedBeamCurve {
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
pub(super) fn bounds(beam: &Beam) -> (Vec3, Vec3) {
	let (a, b) = (Vec3::from(beam.attachment0.translation), Vec3::from(beam.attachment1.translation));
	let reach = (beam.width0.abs().max(beam.width1.abs()) + beam.curve_size0.abs().max(beam.curve_size1.abs())) * 0.5;
	(a.min(b) - Vec3::splat(reach), a.max(b) + Vec3::splat(reach))
}

/// The box holding every point of a beam where it stands, before its ZOffset: its curve's control points (the curve
/// stays within them), widened by half its width; for a straight beam its ends and half its width.
fn extent(beam: &Beam) -> (Vec3, Vec3) {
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
fn face_camera_side(beam: &Beam, eye: Vec3, y0: Vec3) -> impl FnMut(Vec3, Vec3) -> Vec3 {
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

fn row_tangent(p: [Vec3; 4], index: usize, segments: usize) -> Vec3 {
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
const SEQUENCE_SAMPLES: usize = 32;

/// A resampled sequence at `f` (0..1), linear between its samples.
fn resampled<T: Copy>(samples: &[T], f: f32, lerp: impl Fn(T, T, f32) -> T) -> T {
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

#[cfg(test)]
mod tests {
	use super::*;
	use crate::render::fixture_state::offline_renderer;

	fn curved_beam() -> Beam {
		let at = |x: f32| glam::Affine3A::from_translation(Vec3::new(x, 8.2, 0.0));
		Beam {
			path: "Beam".into(),
			referent: rbx_dom_weak::types::Ref::none(),
			attachment0: at(-12.0),
			attachment1: at(-2.0),
			color: vec![(0.0, Vec3::new(1.0, 0.78, 0.24)), (1.0, Vec3::new(1.0, 0.78, 0.24))],
			transparency: vec![(0.0, 0.5, 0.0), (1.0, 0.5, 0.0)],
			brightness: 1.0,
			light_emission: 0.0,
			light_influence: 0.0,
			texture: None,
			texture_length: 1.0,
			texture_mode: 0,
			texture_speed: 0.0,
			texture_offset: 0.0,
			width0: 1.0,
			width1: 1.0,
			curve_size0: 3.0,
			curve_size1: -3.0,
			segments: 20,
			face_camera: true,
			z_offset: 0.0,
		}
	}

	#[test]
	fn curved_face_camera_rows_share_one_width_direction() {
		let mut beam = curved_beam();
		beam.attachment0 = glam::Affine3A::from_translation(Vec3::new(-1.0, 0.0, 0.0));
		beam.attachment1 = glam::Affine3A::from_translation(Vec3::new(1.0, 2.0, 0.0));
		beam.width1 = 2.0;
		for z in [-6.0f32, 6.0] {
			let eye = Vec3::new(0.0, 1.0, z);
			let expected = Vec3::new(-z, z, 0.0).normalize();
			let mut vertices = Vec::new();
			triangles(&beam, eye, Vec3::Z, &mut vertices);
			assert_eq!(vertices.len(), beam.segments as usize * 6);
			for quad in vertices.chunks_exact(6) {
				for (a, b) in [(0, 1), (5, 2)] {
					let across = Vec3::from(quad[a].position) - Vec3::from(quad[b].position);
					assert!(across.normalize().distance(expected) < 1e-5);
				}
			}
		}
	}

	#[test]
	fn an_end_on_face_camera_curve_uses_the_local_side_even_after_cancellation() {
		let mut beam = curved_beam();
		let eye = Vec3::new(3.0, 5.0, 7.0);
		let start = -eye / 4_194_304.0;
		beam.attachment0 = glam::Affine3A::from_translation(start);
		beam.attachment1 = glam::Affine3A::from_translation(eye * 0.25);
		let mut vertices = Vec::new();
		triangles(&beam, eye, Vec3::Z, &mut vertices);
		let across = Vec3::from(vertices[0].position) - Vec3::from(vertices[1].position);
		assert!(across.distance((eye - start).cross(Vec3::X).normalize()) < 1e-5);
	}

	#[test]
	fn cached_face_camera_rows_follow_the_eye_and_scroll_across_frames() {
		let mut beam = curved_beam();
		beam.attachment0 = glam::Affine3A::from_rotation_z(std::f32::consts::FRAC_PI_2);
		beam.attachment1 = glam::Affine3A::from_translation(Vec3::X * 4.0);
		beam.width1 = 2.0;
		beam.z_offset = 0.25;
		let key = beam_curve_hash(&beam, beam.segments);
		let curve = build_cached_beam_curve(&beam, beam.segments as usize);
		for (eye, offset) in [(Vec3::Z * 8.0, 0.0), (Vec3::NEG_Z * 8.0, 0.25), (Vec3::Y * 8.0, 0.75)] {
			beam.texture_offset = offset;
			assert_eq!(beam_curve_hash(&beam, beam.segments), key);
			let back = eye.normalize();
			let mut vertices = Vec::new();
			triangles(&beam, eye, back, &mut vertices);
			let mut side = face_camera_side(&beam, eye, curve.y0);
			assert_eq!(curve.rows.len(), vertices.len() / 6 + 1);
			for (i, row) in curve.rows.iter().enumerate() {
				let dir = side(row.point, row.tangent);
				assert!(dir.distance(back.cross(Vec3::X)) < 1e-5);
				let [a, b] = if i == 0 { [0, 1] } else { [i * 6 - 1, i * 6 - 4] };
				for (index, sign, v) in [(a, 1.0, 0.0), (b, -1.0, row.q)] {
					let vertex = vertices[index];
					let pos = row.point + dir * (sign * row.half_width) + back * beam.z_offset;
					assert_eq!(Vec3::from(vertex.position), pos);
					assert_eq!(vertex.uvq, [(row.u_base - offset) * row.q, v, row.q]);
				}
			}
		}
		beam.attachment1.translation.y = 1.0;
		assert_ne!(beam_curve_hash(&beam, beam.segments), key);
	}

	#[test]
	fn face_camera_texture_side_is_continuous_through_zero_curvature() {
		let mut beam = curved_beam();
		beam.attachment0 = glam::Affine3A::IDENTITY;
		beam.attachment1 = glam::Affine3A::from_translation(Vec3::Y * 3.0);
		beam.curve_size1 = 0.0;
		for bend in [-0.0001, 0.0, 0.0001] {
			beam.curve_size0 = bend;
			let mut vertices = Vec::new();
			triangles(&beam, Vec3::Z * 6.0, Vec3::Z, &mut vertices);
			for quad in vertices.chunks_exact(6) {
				let across = Vec3::from(quad[0].position) - Vec3::from(quad[1].position);
				assert!(across.distance(Vec3::NEG_X) < 1e-5);
				assert_eq!(quad[0].uvq[1], 0.0);
			}
		}
	}

	#[test]
	fn folded_and_stationary_beam_rows_keep_their_axis_after_translation() {
		for start in [Vec3::new(-12.0, 8.2, 0.0), Vec3::splat(1_000_000.0)] {
			let end = start + 3.0 * Vec3::Y;
			let fold = [start, end, end, start];
			let flat_ends = [start, start, end, end];
			assert_eq!(row_tangent(fold, 10, 20), Vec3::NEG_Y);
			assert_eq!(row_tangent(flat_ends, 0, 20), Vec3::Y);
			assert_eq!(row_tangent(flat_ends, 20, 20), Vec3::Y);
			let mut beam = curved_beam();
			beam.attachment0.translation = start.into();
			beam.attachment1 = beam.attachment0;
			let cached = build_cached_beam_curve(&beam, 20);
			// the curve goes out along X and back; the rows nearest its turn are left out (ROW_GAP), those that stay keep the axis
			assert_eq!(row_tangent([start, start + 3.0 * Vec3::X, start + 3.0 * Vec3::X, start], 10, 20), Vec3::NEG_X);
			assert!(cached.rows.len() > 10 && cached.rows.iter().all(|row| row.tangent.abs().distance(Vec3::X) < 1e-6));
		}
	}

	#[test]
	fn a_closed_face_camera_curve_keeps_its_local_width() {
		let mut beam = curved_beam();
		beam.attachment1 = beam.attachment0;
		let eye = Vec3::new(0.0, 6.0, 18.0);
		let mut vertices = Vec::new();
		triangles(&beam, eye, Vec3::Z, &mut vertices);
		// two of the 20 segments' rows lie nearer than ROW_GAP to the row before the turn
		assert_eq!(vertices.len(), (beam.segments as usize - 2) * 6);
		let start = Vec3::from(beam.attachment0.translation);
		let expected = (eye - start).cross(Vec3::X).normalize();
		for quad in vertices.chunks_exact(6) {
			let side = Vec3::from(quad[0].position) - Vec3::from(quad[1].position);
			assert!(side.distance(expected) < 1e-5);
		}
	}

	/// A FaceCamera beam whose curve doubles back past Attachment1 (CurveSize0 3, CurveSize1 -3: the second
	/// control point a stud past the end) keeps each row's sides where the row before had them, so no quad
	/// twists at the fold (studio-public-api 3d-draw/beams-particles/2026-12-16-175757-c46e4e: Studio's fold
	/// is a clean edge, where r-object's bow tie left a 3-layer sliver at its top and a notch at its bottom).
	#[test]
	fn face_camera_beams_do_not_twist_where_the_curve_doubles_back() {
		let beam = curved_beam();
		let mut out = Vec::new();
		triangles(&beam, Vec3::new(0.0, 6.0, 18.0), Vec3::Z, &mut out);
		// one of the 20 segments' rows lies nearer than ROW_GAP to the row before the turn
		assert_eq!(out.len(), 19 * 6);
		let position = |vertex: &BeamVertex| Vec3::from(vertex.position);
		let middles: Vec<f32> = out.chunks(6).map(|quad| (position(&quad[0]) + position(&quad[1])).x * 0.5).collect();
		// the curve does turn back before its end
		assert!(middles.windows(2).any(|pair| pair[1] < pair[0]), "{middles:?}");
		for (index, quad) in out.chunks(6).enumerate() {
			// [a, b, d, a, d, c]: a and b one row's sides, c and d the next row's
			let (a, b, d, c) = (position(&quad[0]), position(&quad[1]), position(&quad[2]), position(&quad[5]));
			assert!((a - b).dot(c - d) > 0.0, "quad {index} twists: {a} {b} / {c} {d}");
		}
	}

	#[test]
	fn sequences_lose_corners_between_samples() {
		// a transparency spike down to 0 at 0.5 (1 at 0.45 and 0.55), between the samples at 15 / 31
		// and 16 / 31: Studio tops out at 0.318 (beam-sequence)
		let spike = |t: f32| ((t - 0.5).abs() * 20.0).min(1.0);
		let samples: Vec<f32> = (0..SEQUENCE_SAMPLES).map(|k| spike(k as f32 / (SEQUENCE_SAMPLES - 1) as f32)).collect();
		let lerp = |a: f32, b: f32, w: f32| a + (b - a) * w;
		let tip = resampled(&samples, 0.5, lerp);
		assert!((tip - 0.3226).abs() < 1e-3, "{tip}");
		assert_eq!(resampled(&samples, 0.0, lerp), 1.0);
		assert_eq!(resampled(&samples, 1.0, lerp), 1.0);
	}

	/// Where the ribbon of a beam that turns back on itself ends (the effects probe's folds): a line of 20 segments from -3 to 3
	/// studs, CurveSize -4 and 1, or 0 and -2, at several scales. Its fifth row, or its nineteenth, is the furthest out.
	#[test]
	fn a_beam_leaves_out_rows_nearer_than_a_twentieth_of_a_stud() {
		let furthest = |curve: [f32; 2], scale: f32, face_camera: bool| {
			let at = |x: f32| glam::Affine3A::from_translation(Vec3::new(x * scale, 0.0, 0.0));
			let beam = Beam { attachment0: at(-3.0), attachment1: at(3.0), curve_size0: curve[0] * scale, curve_size1: curve[1] * scale, segments: 20, width0: 0.4, width1: 0.4, face_camera, ..curved_beam() };
			let cached = build_cached_beam_curve(&beam, 20);
			let mut out = Vec::new();
			triangles(&beam, Vec3::new(0.0, 0.0, 30.0), Vec3::Z, &mut out);
			let reach = |values: &mut dyn Iterator<Item = f32>| values.fold(0.0f32, |far, x| if x.abs() > far.abs() { x } else { far });
			let drawn = reach(&mut out.iter().map(|vertex| vertex.position[0]));
			assert!((drawn - reach(&mut cached.rows.iter().map(|row| row.point.x))).abs() < 1e-3, "both ways of building it have the same rows");
			drawn / scale
		};
		for face_camera in [false, true] {
			for scale in [1.0, 2.0, 3.0] {
				assert!((furthest([-4.0, 1.0], scale, face_camera) + 3.9934).abs() < 1e-3, "{scale}: the row before the turn");
			}
			for scale in [4.0, 6.0, 16.0] {
				assert!((furthest([-4.0, 1.0], scale, face_camera) + 4.008).abs() < 1e-3, "{scale}: the turn");
			}
			for scale in [0.5, 1.0, 1.5] {
				assert!((furthest([0.0, -2.0], scale, face_camera) - 3.2858).abs() < 1e-3, "{scale}: the row before the turn");
			}
			for scale in [2.0, 4.0, 8.0] {
				assert!((furthest([0.0, -2.0], scale, face_camera) - 3.318).abs() < 1e-3, "{scale}: the turn");
			}
		}
	}

	/// beams/color-gradient on the board: red to green to blue over ten segments. What Roblox's pixels ask of each vertex, in 255ths.
	#[test]
	fn a_beams_colours_are_cut_to_whole_255ths() {
		let color = vec![(0.0, Vec3::X), (0.5, Vec3::Y), (1.0, Vec3::Z)];
		let levels = |beam: &Beam| -> Vec<[u32; 4]> {
			let curve = build_cached_beam_curve(beam, 10);
			curve.rows.iter().map(|row| row.color.map(|channel| (channel * 255.0).round() as u32)).collect()
		};
		let shown = levels(&Beam { color, transparency: vec![(0.0, 0.0, 0.0), (1.0, 0.0, 0.0)], curve_size0: 0.0, curve_size1: 0.0, ..curved_beam() });
		let red = [255, 204, 153, 102, 51, 4, 0, 0, 0, 0, 0];
		let green = [0, 50, 101, 152, 203, 246, 204, 153, 102, 51, 0];
		let blue = [0, 0, 0, 0, 0, 4, 50, 101, 152, 203, 254];
		for (index, vertex) in shown.iter().enumerate() {
			assert_eq!(*vertex, [red[index], green[index], blue[index], 255], "vertex {index}");
		}
		// one colour all along keeps itself where it is a whole 255th
		let flat = Beam { color: vec![(0.0, Vec3::new(0.2, 0.6, 128.0 / 255.0)), (1.0, Vec3::new(0.2, 0.6, 128.0 / 255.0))], transparency: vec![(0.0, 0.52, 0.0), (1.0, 0.52, 0.0)], curve_size0: 0.0, curve_size1: 0.0, ..curved_beam() };
		assert!(levels(&flat).iter().all(|vertex| *vertex == [51, 153, 128, 122]), "{:?}", levels(&flat));
	}

	/// A Roblox client tests a beam against the view where it stands, before its ZOffset (`fixtures/draw-order.luau`
	/// "zoff" in a client: of three red beams 1.5 long at ZOffset -24 and -20, the one in view 8 studs out draws 32 out,
	/// one past the view's side 8 out and one 4 studs behind the eye, which the offset would bring into view, draw
	/// nothing).
	#[test]
	fn a_beam_out_of_view_where_it_stands_is_not_drawn_for_its_zoffset() {
		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint};
		let (_state, renderer) = offline_renderer("beam-view");
		const SIZE: (u32, u32) = (160, 120);
		let spec = CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: [0.0, 0.0, 1.0], fov: 50.0 };
		let project = spec.place(None, SIZE.0, SIZE.1).view_projection(SIZE.0 as f32 / SIZE.1 as f32);
		// (where the beam's middle stands, its ZOffset)
		let beams = [(Vec3::new(3.0, 1.0, 8.0), -24.0), (Vec3::new(7.25, -1.0, 8.0), -24.0), (Vec3::new(0.0, -1.0, -4.0), -20.0)];
		let mut model = ModelBuilder::new("Beams");
		let red = Color3::new(1.0, 0.0, 0.0);
		for (middle, z_offset) in beams {
			let holder = model.part(&PartSpec { name: "Holder".into(), cframe: glam::Affine3A::from_translation(middle), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			let end = |x: f32| InstanceBuilder::new("Attachment").with_property("CFrame", crate::scene::build::cframe(glam::Affine3A::from_translation(Vec3::new(x, 0.0, 0.0))));
			let (a, b) = (model.child(holder, end(-0.75)), model.child(holder, end(0.75)));
			model.child(
				holder,
				InstanceBuilder::new("Beam")
					.with_property("Attachment0", a)
					.with_property("Attachment1", b)
					.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, red), ColorSequenceKeypoint::new(1.0, red)] })
					.with_property("FaceCamera", true)
					.with_property("Segments", 1i32)
					.with_property("LightInfluence", 0.0f32)
					.with_property("ZOffset", z_offset),
			);
		}
		let scene = crate::scene::extract::extract(&model.into_document());
		let view = ViewRequest { width: SIZE.0, height: SIZE.1, camera: spec.clone(), background: Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
		let (images, _) = renderer.render(&scene, &[view]).unwrap();
		// each beam's middle where its offset puts it: 24 or 20 studs further along the view
		let red_at = |(middle, z_offset): (Vec3, f32)| {
			let clip = project * (middle - Vec3::Z * z_offset).extend(1.0);
			let (column, row) = (((clip.x / clip.w * 0.5 + 0.5) * SIZE.0 as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * SIZE.1 as f32) as usize);
			let pixel = &images[0].rgba[(row * SIZE.0 as usize + column) * 4..][..3];
			pixel[0] > 120 && pixel[1] < 60
		};
		assert!(red_at(beams[0]), "the beam in view, drawn where its offset puts it");
		assert!(!red_at(beams[1]), "the beam past the view's side where it stands");
		assert!(!red_at(beams[2]), "the beam behind the eye where it stands");
	}

	#[test]
	fn far_beams_lose_segments() {
		// beam-lod-edges: the last distance each count kept 2 segments at and the first it had one
		let eye = Vec3::ZERO;
		let at = |distance: f32| Vec3::new(0.0, 0.0, distance);
		for (segments, kept, lost) in [(2, 199.2, 202.1), (3, 465.0, 470.0), (4, 596.7, 603.3), (5, 676.7, 683.3)] {
			assert_eq!(lod_segments(segments, at(kept), at(10.0), eye), 2, "Segments {segments} at {kept}");
			assert_eq!(lod_segments(segments, at(10.0), at(lost), eye), 1, "Segments {segments} at {lost}");
		}
		// a tenth of them however far
		assert_eq!(lod_segments(20, at(2000.0), at(2000.0), eye), 2);
		assert_eq!(lod_segments(18, at(2000.0), at(2000.0), eye), 1);
		assert_eq!(lod_segments(10, at(150.0), at(190.0), eye), 10);
	}
}
