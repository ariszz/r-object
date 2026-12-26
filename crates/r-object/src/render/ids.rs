//! Per-part ids drawn into integer targets (`shaders/ids.wgsl`): each instance writes the id a
//! storage buffer gives it. Highlights use 8-bit ids at the output resolution
//! ([`super::highlights`]); `ViewRequest::ids` reads back which part is in front at every pixel.

use wgpu::util::DeviceExt;

use super::geometry::Vertex;
use super::pipelines::DEPTH_FORMAT;

const COMMON: &str = include_str!("../../shaders/common.wgsl");
const IDS: &str = include_str!("../../shaders/ids.wgsl");
pub const MASK_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R8Uint;
pub const PART_ID_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// A pair of id/depth pipelines matching the main pass's culling: back-face culled for single-sided
/// parts, unculled for `DoubleSided` ones (measured on Roblox client 0.748: cameras inside a
/// single-sided part see through its back faces in the main pass, in Highlights, and in Highlight
/// occlusion; `DoubleSided = true` MeshParts draw and occlude from inside).
pub struct CullPair {
	pub single: wgpu::RenderPipeline,
	pub double: wgpu::RenderPipeline,
}

impl CullPair {
	pub fn get(&self, double_sided: bool) -> &wgpu::RenderPipeline {
		if double_sided { &self.double } else { &self.single }
	}
}

pub struct IdPipelines {
	ids_layout: wgpu::BindGroupLayout,
	/// every opaque part's depth (for Highlights' DepthMode Occluded), no ids
	pub highlight_depth: CullPair,
	/// Highlight ids where nothing nearer covers them
	pub highlight_occluded: CullPair,
	/// Highlight ids over everything
	pub highlight_on_top: CullPair,
	/// the frontmost part's id
	pub part_ids: CullPair,
}

impl IdPipelines {
	pub fn new(device: &wgpu::Device, frame_layout: &wgpu::BindGroupLayout, cache: Option<&wgpu::PipelineCache>) -> Self {
		let ids_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("ids"),
			entries: &[wgpu::BindGroupLayoutEntry {
				binding: 0,
				visibility: wgpu::ShaderStages::VERTEX,
				ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
				count: None,
			}],
		});
		let source = format!("{}\n{}", super::pipelines::shader_source("common.wgsl", COMMON), super::pipelines::shader_source("ids.wgsl", IDS));
		let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("ids"), source: wgpu::ShaderSource::Wgsl(source.into()) });
		let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("ids"), bind_group_layouts: &[frame_layout, &ids_layout], push_constant_ranges: &[] });
		let pipeline = |label: &str, format: wgpu::TextureFormat, write_depth: bool, compare: wgpu::CompareFunction, write_ids: bool, cull_mode: Option<wgpu::Face>| {
			device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some(label),
				layout: Some(&layout),
				vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_ids"), buffers: &[Vertex::layout()], compilation_options: Default::default() },
				primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
				depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH_FORMAT, depth_write_enabled: write_depth, depth_compare: compare, stencil: Default::default(), bias: Default::default() }),
				multisample: Default::default(),
				fragment: Some(wgpu::FragmentState {
					module: &module,
					entry_point: Some("fs_ids"),
					targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: if write_ids { wgpu::ColorWrites::ALL } else { wgpu::ColorWrites::empty() } })],
					compilation_options: Default::default(),
				}),
				multiview: None,
				cache,
			})
		};
		let pair = |label: &str, format: wgpu::TextureFormat, write_depth: bool, compare: wgpu::CompareFunction, write_ids: bool| CullPair {
			single: pipeline(label, format, write_depth, compare, write_ids, Some(wgpu::Face::Back)),
			double: pipeline(&format!("{label} double-sided"), format, write_depth, compare, write_ids, None),
		};
		// reversed depth (cleared to 0, nearer is greater), as the main pass
		Self {
			highlight_depth: pair("highlight depth", MASK_FORMAT, true, wgpu::CompareFunction::GreaterEqual, false),
			highlight_occluded: pair("highlight occluded", MASK_FORMAT, false, wgpu::CompareFunction::GreaterEqual, true),
			highlight_on_top: pair("highlight on top", MASK_FORMAT, false, wgpu::CompareFunction::Always, true),
			part_ids: pair("part ids", PART_ID_FORMAT, true, wgpu::CompareFunction::GreaterEqual, true),
			ids_layout,
		}
	}

	/// A bind group of per-instance ids (one or more), and the buffer they are in.
	pub fn bind_group(&self, device: &wgpu::Device, ids: &[u32]) -> (wgpu::BindGroup, wgpu::Buffer) {
		let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some("ids"), contents: bytemuck::cast_slice(ids), usage: wgpu::BufferUsages::STORAGE });
		(device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("ids"), layout: &self.ids_layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }] }), buffer)
	}
}

/// An id target being copied out: its buffer and row pitch in bytes.
pub struct Readback {
	pub buffer: wgpu::Buffer,
	pub bytes_per_row: u32,
}

/// An integer target and a depth buffer of the given size (also used as `depth_usage` says), and a readback buffer for the target.
pub fn targets(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat, width: u32, height: u32, depth_usage: wgpu::TextureUsages) -> (wgpu::Texture, wgpu::TextureView, (wgpu::Texture, wgpu::TextureView), Readback) {
	let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
	let texture = device.create_texture(&wgpu::TextureDescriptor {
		label: Some(label),
		size,
		mip_level_count: 1,
		sample_count: 1,
		dimension: wgpu::TextureDimension::D2,
		format,
		usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
		view_formats: &[],
	});
	let depth = device.create_texture(&wgpu::TextureDescriptor {
		label: Some(label),
		size,
		mip_level_count: 1,
		sample_count: 1,
		dimension: wgpu::TextureDimension::D2,
		format: DEPTH_FORMAT,
		usage: wgpu::TextureUsages::RENDER_ATTACHMENT | depth_usage,
		view_formats: &[],
	});
	let bytes_per_texel = format.block_copy_size(None).unwrap_or(4);
	let bytes_per_row = (width * bytes_per_texel).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
	let buffer = device.create_buffer(&wgpu::BufferDescriptor {
		label: Some(label),
		size: bytes_per_row as u64 * height as u64,
		usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
		mapped_at_creation: false,
	});
	let view = texture.create_view(&Default::default());
	let depth_view = depth.create_view(&Default::default());
	(texture, view, (depth, depth_view), Readback { buffer, bytes_per_row })
}

/// Copies an id target into its readback buffer.
pub fn copy_out(encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture, readback: &Readback, width: u32, height: u32) {
	encoder.copy_texture_to_buffer(
		wgpu::TexelCopyTextureInfo { texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
		wgpu::TexelCopyBufferInfo { buffer: &readback.buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(readback.bytes_per_row), rows_per_image: Some(height) } },
		wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
	);
}

const LAYERS: &str = include_str!("../../shaders/layers.wgsl");

/// The see-through layers' pipelines (`shaders/layers.wgsl`), made the first time a view asks for
/// them ([`super::ViewRequest::layers`]).
pub struct LayerPipelines {
	layout: wgpu::BindGroupLayout,
	/// single-sided see-through parts and decals (back faces culled, as the main pass draws them)
	single: wgpu::RenderPipeline,
	/// DoubleSided ones
	double: wgpu::RenderPipeline,
}

impl LayerPipelines {
	pub fn new(device: &wgpu::Device, frame_layout: &wgpu::BindGroupLayout, cache: Option<&wgpu::PipelineCache>) -> Self {
		let storage = |binding: u32, read_only: bool, visibility: wgpu::ShaderStages| wgpu::BindGroupLayoutEntry {
			binding,
			visibility,
			ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only }, has_dynamic_offset: false, min_binding_size: None },
			count: None,
		};
		let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("layers"),
			entries: &[
				storage(0, true, wgpu::ShaderStages::VERTEX),
				storage(1, false, wgpu::ShaderStages::FRAGMENT),
				storage(2, false, wgpu::ShaderStages::FRAGMENT),
				wgpu::BindGroupLayoutEntry {
					binding: 3,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
					count: None,
				},
			],
		});
		let source = format!("{}\n{}", super::pipelines::shader_source("common.wgsl", COMMON), super::pipelines::shader_source("layers.wgsl", LAYERS));
		let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("layers"), source: wgpu::ShaderSource::Wgsl(source.into()) });
		let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("layers"), bind_group_layouts: &[frame_layout, &layout], push_constant_ranges: &[] });
		let pipeline = |label: &str, cull_mode: Option<wgpu::Face>| {
			device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some(label),
				layout: Some(&pipeline_layout),
				vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_layers"), buffers: &[Vertex::layout()], compilation_options: Default::default() },
				primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
				depth_stencil: None,
				multisample: Default::default(),
				// the pass's one attachment, the opaque ids, left as it is: the counts are the output
				fragment: Some(wgpu::FragmentState {
					module: &module,
					entry_point: Some("fs_layers"),
					targets: &[Some(wgpu::ColorTargetState { format: PART_ID_FORMAT, blend: None, write_mask: wgpu::ColorWrites::empty() })],
					compilation_options: Default::default(),
				}),
				multiview: None,
				cache,
			})
		};
		Self { single: pipeline("layers single-sided", Some(wgpu::Face::Back)), double: pipeline("layers double-sided", None), layout }
	}
}

/// A view's layers being copied out ([`encode_layers`]).
pub struct LayersReadback {
	pub opaque: Readback,
	pub depth: Readback,
	pub pixels: Readback,
	pub parts: Readback,
	pub part_count: u32,
}

/// What lies at every pixel of a view, for the cost of drawing it ([`super::ViewRequest::layers`]).
#[derive(Clone, Debug, Default)]
pub struct Layers {
	pub width: u32,
	pub height: u32,
	/// Per pixel, row by row: the frontmost opaque part's index in `Scene::parts` + 1 (0: none, the sky).
	pub opaque: Vec<u32>,
	/// Per pixel: that surface's depth as drawn, reversed infinite Z (`near / distance along the view`,
	/// 1 at the near plane; 0 where no opaque part is).
	pub depth: Vec<f32>,
	/// Per pixel: fragments of see-through parts and of decals in front of the opaque surface (or of
	/// the sky), each shaded and blended once.
	pub blended: Vec<u32>,
	/// Per part (index in `Scene::parts`): the fragments counted in `blended` that it and its decals
	/// shade.
	pub part_blended: Vec<u32>,
}

/// Encodes a view's [`Layers`]: the opaque parts' ids and depth (decals and see-through parts left
/// out), then every see-through part and decal counted where it lies in front of them. `owners`
/// gives each instance's part index + 1 (0: none).
#[allow(clippy::too_many_arguments)]
pub fn encode_layers(
	device: &wgpu::Device,
	encoder: &mut wgpu::CommandEncoder,
	ids: &IdPipelines,
	layers: &LayerPipelines,
	owners: &[u32],
	part_count: usize,
	frame_group: &wgpu::BindGroup,
	draws: &[super::DrawItem],
	width: u32,
	height: u32,
	profile: &super::profile::Profile,
) -> LayersReadback {
	let (ids_texture, ids_view, (depth, depth_view), opaque) = targets(device, "layers opaque ids", PART_ID_FORMAT, width, height, wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC);
	let (owners_group, owners_buffer) = ids.bind_group(device, owners);
	{
		let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("layers opaque"),
			color_attachments: &[Some(wgpu::RenderPassColorAttachment {
				view: &ids_view,
				depth_slice: None,
				resolve_target: None,
				ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
			})],
			depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
				view: &depth_view,
				depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
				stencil_ops: None,
			}),
			timestamp_writes: profile.pass("layers opaque"),
			occlusion_query_set: None,
		});
		pass.set_bind_group(0, frame_group, &[]);
		pass.set_bind_group(1, &owners_group, &[]);
		for item in draws.iter().filter(|item| !item.decal && !item.highlight_only && !item.transparent) {
			pass.set_pipeline(ids.part_ids.get(item.double_sided));
			pass.set_vertex_buffer(0, item.mesh.vertex_buffer.slice(..));
			pass.set_index_buffer(item.mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
			pass.draw_indexed(item.indices.clone(), 0, item.instance..item.instance + 1);
		}
	}
	let counts = |label: &str, count: u64| {
		device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: count.max(1) * 4, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false })
	};
	let parts = counts("layers parts", part_count as u64);
	let pixels = counts("layers pixels", width as u64 * height as u64);
	encoder.clear_buffer(&parts, 0, None);
	encoder.clear_buffer(&pixels, 0, None);
	let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
		label: Some("layers"),
		layout: &layers.layout,
		entries: &[
			wgpu::BindGroupEntry { binding: 0, resource: owners_buffer.as_entire_binding() },
			wgpu::BindGroupEntry { binding: 1, resource: parts.as_entire_binding() },
			wgpu::BindGroupEntry { binding: 2, resource: pixels.as_entire_binding() },
			wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&depth_view) },
		],
	});
	{
		let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("layers see-through"),
			color_attachments: &[Some(wgpu::RenderPassColorAttachment {
				view: &ids_view,
				depth_slice: None,
				resolve_target: None,
				ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
			})],
			depth_stencil_attachment: None,
			timestamp_writes: profile.pass("layers see-through"),
			occlusion_query_set: None,
		});
		pass.set_bind_group(0, frame_group, &[]);
		pass.set_bind_group(1, &group, &[]);
		for item in draws.iter().filter(|item| !item.highlight_only && (item.transparent || item.decal)) {
			pass.set_pipeline(if item.double_sided { &layers.double } else { &layers.single });
			pass.set_vertex_buffer(0, item.mesh.vertex_buffer.slice(..));
			pass.set_index_buffer(item.mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
			match &item.runs {
				Some(runs) => {
					for run in runs.iter() {
						pass.draw_indexed(run.clone(), 0, item.instance..item.instance + 1);
					}
				}
				None => pass.draw_indexed(item.indices.clone(), 0, item.instance..item.instance + 1),
			}
		}
	}
	copy_out(encoder, &ids_texture, &opaque, width, height);
	let depth = copy_depth_out(device, encoder, "layers depth", &depth, width, height);
	let read = |label: &str, source: &wgpu::Buffer, bytes: u64, encoder: &mut wgpu::CommandEncoder| {
		let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		encoder.copy_buffer_to_buffer(source, 0, &buffer, 0, bytes);
		buffer
	};
	let pixel_bytes = width as u64 * height as u64 * 4;
	let part_bytes = part_count.max(1) as u64 * 4;
	let pixels = Readback { buffer: read("layers pixels readback", &pixels, pixel_bytes, encoder), bytes_per_row: width * 4 };
	let parts = Readback { buffer: read("layers parts readback", &parts, part_bytes, encoder), bytes_per_row: part_bytes as u32 };
	LayersReadback { opaque, depth, pixels, parts, part_count: part_count as u32 }
}

/// The part ids pass being copied out ([`encode_part_ids`]): its ids, and the depth they were kept by.
pub struct PartIdsReadback {
	pub ids: Readback,
	pub depth: Readback,
}

/// Copies a depth buffer into a readback buffer of its own, 4 bytes a texel.
fn copy_depth_out(device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, label: &str, depth: &wgpu::Texture, width: u32, height: u32) -> Readback {
	let bytes_per_row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
	let buffer = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: bytes_per_row as u64 * height as u64, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
	encoder.copy_texture_to_buffer(
		wgpu::TexelCopyTextureInfo { texture: depth, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::DepthOnly },
		wgpu::TexelCopyBufferInfo { buffer: &buffer, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(bytes_per_row), rows_per_image: Some(height) } },
		wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
	);
	Readback { buffer, bytes_per_row }
}

/// Encodes which part is in front at every pixel (`part ids`: each drawn part's index + 1, 0 for none)
/// at `width` x `height`, opaque and transparent parts alike, decals not, and that surface's depth
/// (reversed infinite Z as [`Layers::depth`]; 0 where the pass drew nothing).
pub fn encode_part_ids(
	device: &wgpu::Device,
	encoder: &mut wgpu::CommandEncoder,
	pipelines: &IdPipelines,
	(frame_group, ids): (&wgpu::BindGroup, &wgpu::BindGroup),
	draws: &[super::DrawItem],
	(width, height): (u32, u32),
	profile: &super::profile::Profile,
) -> PartIdsReadback {
	let (texture, view, (depth, depth_view), readback) = targets(device, "part ids", PART_ID_FORMAT, width, height, wgpu::TextureUsages::COPY_SRC);
	{
		let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("part ids"),
			color_attachments: &[Some(wgpu::RenderPassColorAttachment {
				view: &view,
				depth_slice: None,
				resolve_target: None,
				ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
			})],
			depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
				view: &depth_view,
				depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Store }),
				stencil_ops: None,
			}),
			timestamp_writes: profile.pass("part ids"),
			occlusion_query_set: None,
		});
		pass.set_bind_group(0, frame_group, &[]);
		pass.set_bind_group(1, ids, &[]);
		for item in draws.iter().filter(|item| !item.decal && !item.highlight_only) {
			pass.set_pipeline(pipelines.part_ids.get(item.double_sided));
			pass.set_vertex_buffer(0, item.mesh.vertex_buffer.slice(..));
			pass.set_index_buffer(item.mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
			pass.draw_indexed(item.indices.clone(), 0, item.instance..item.instance + 1);
		}
	}
	copy_out(encoder, &texture, &readback, width, height);
	PartIdsReadback { ids: readback, depth: copy_depth_out(device, encoder, "part ids depth", &depth, width, height) }
}


