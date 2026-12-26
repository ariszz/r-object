//! Highlights (notes/render.md "Highlights"): a fill and an outline over the adornee's parts, blended
//! into the finished (display-space) image. The parts' ids are drawn at the output resolution, one
//! sample per pixel, [`MASK_OFFSET`] off the picture's own pixel grid; a pixel belongs to a Highlight
//! when its mask texel does, the outline is the two-pixel band across that mask's edge (a cross
//! dilation minus a cross erosion), the fill the mask inside it.

use super::ids::{self, IdPipelines, MASK_FORMAT, Readback};
use crate::scene::Highlight;

/// Where a Roblox client draws a Highlight's silhouette, in output pixels right and down of the part's own
/// silhouette in the picture: its fill and outline sit 1/8 px right and 3/8 px down, as if each pixel took the
/// mask at one point (1/2 - 1/8, 1/2 - 3/8) into it. On 85 Highlight scenes of the scene board in a 0.751 client
/// (cubes, a ball, a cylinder, a wedge and a model under every fill and outline transparency, AlwaysOnTop and Occluded,
/// before and behind a wall) the client's highlight edges lie a median 0.000 px right and 0.001 px up of r-object's, half
/// of the scenes within 0.01.
pub const MASK_OFFSET: [f32; 2] = [0.125, 0.375];

/// What one view needs to draw the scene's Highlights.
pub struct PreparedHighlights {
	pub styles: Vec<Highlight>,
	ids: wgpu::BindGroup,
	/// (draw index, Highlight index) of every highlighted part's draw
	draws: Vec<(usize, usize)>,
}

impl PreparedHighlights {
	/// `part_draws`: each part's (instance, draw index), `None` for parts not drawn.
	pub fn new(device: &wgpu::Device, pipelines: &IdPipelines, highlights: &[Highlight], part_draws: &[Option<(u32, usize)>], instance_count: usize) -> Option<Self> {
		// ids are 8-bit; the scene keeps at most 255 anyway (scene::extract, as Studio draws)
		let highlights = &highlights[..highlights.len().min(255)];
		let mut ids = vec![0u32; instance_count.max(1)];
		let mut draws = Vec::new();
		for (index, highlight) in highlights.iter().enumerate() {
			for &part in &highlight.parts {
				if let Some(Some((instance, draw))) = part_draws.get(part) {
					ids[*instance as usize] = index as u32 + 1;
					draws.push((*draw, index));
				}
			}
		}
		if draws.is_empty() {
			return None;
		}
		let (ids, _) = pipelines.bind_group(device, &ids);
		Some(Self { styles: highlights.to_vec(), ids, draws })
	}
}

/// Encodes the id mask (`width` x `height`) and its copy into a readback buffer. `draws` are the
/// scene's draws: the opaque ones and Glass give the depth that Occluded Highlights test against.
#[allow(clippy::too_many_arguments)]
pub fn encode_mask(
	device: &wgpu::Device,
	encoder: &mut wgpu::CommandEncoder,
	pipelines: &IdPipelines,
	prepared: &PreparedHighlights,
	frame_group: &wgpu::BindGroup,
	draws: &[super::DrawItem],
	width: u32,
	height: u32,
	profile: &super::profile::Profile,
) -> Readback {
	let (mask, mask_view, (_, depth_view), readback) = ids::targets(device, "highlight mask", MASK_FORMAT, width, height, wgpu::TextureUsages::empty());
	draw_mask(encoder, pipelines, prepared, frame_group, draws, (&mask_view, &depth_view), (width, height), profile);
	ids::copy_out(encoder, &mask, &readback, width, height);
	readback
}

/// Draws the id mask (`width` x `height`, moved by [`MASK_OFFSET`]) into `mask_view` (cleared first; its depth into
/// `depth_view`).
#[allow(clippy::too_many_arguments)]
fn draw_mask(encoder: &mut wgpu::CommandEncoder, pipelines: &IdPipelines, prepared: &PreparedHighlights, frame_group: &wgpu::BindGroup, draws: &[super::DrawItem], (mask_view, depth_view): (&wgpu::TextureView, &wgpu::TextureView), (width, height): (u32, u32), profile: &super::profile::Profile) {
	let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
		label: Some("highlight mask"),
		color_attachments: &[Some(wgpu::RenderPassColorAttachment {
			view: mask_view,
			depth_slice: None,
			resolve_target: None,
			ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
		})],
		depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
			view: depth_view,
			depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
			stencil_ops: None,
		}),
		timestamp_writes: profile.pass("highlight mask"),
		occlusion_query_set: None,
	});
	// (a viewport may reach past its target: only the target's own pixels are drawn)
	pass.set_viewport(MASK_OFFSET[0], MASK_OFFSET[1], width as f32, height as f32, 0.0, 1.0);
	pass.set_bind_group(0, frame_group, &[]);
	pass.set_bind_group(1, &prepared.ids, &[]);
	let draw = |pass: &mut wgpu::RenderPass, item: &super::DrawItem| {
		pass.set_vertex_buffer(0, item.mesh.vertex_buffer.slice(..));
		pass.set_index_buffer(item.mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
		pass.draw_indexed(item.indices.clone(), 0, item.instance..item.instance + 1);
	};
	let occluded = prepared.draws.iter().any(|&(_, highlight)| prepared.styles[highlight].depth_mode == 1);
	if occluded {
		// (see-through Glass hides an Occluded Highlight, see-through SmoothPlastic doesn't: an unmodified Studio, a box behind a
		// pane of each at Transparency 0.5; other Transparencies are not measured)
		for item in draws.iter().filter(|item| (!item.transparent || (item.glass && !item.highlight_only)) && !item.decal) {
			pass.set_pipeline(pipelines.highlight_depth.get(item.double_sided));
			draw(&mut pass, item);
		}
		for &(index, highlight) in &prepared.draws {
			if prepared.styles[highlight].depth_mode == 1 {
				let item = &draws[index];
				pass.set_pipeline(pipelines.highlight_occluded.get(item.double_sided));
				draw(&mut pass, item);
			}
		}
	}
	for &(index, highlight) in &prepared.draws {
		if prepared.styles[highlight].depth_mode != 1 {
			let item = &draws[index];
			pass.set_pipeline(pipelines.highlight_on_top.get(item.double_sided));
			draw(&mut pass, item);
		}
	}
}

/// The u32s of one Highlight's fill or band in [`GpuComposite`]'s table: [`blend`]'s result for each of 256 opaque
/// pixels (a channel's value at its own index), for a clear one, then the colour and opacity (f32 bits).
const REGION: usize = 261;

/// Lays a view's Highlights over its finished image on the GPU, as [`composite`] does after a readback, pixel for pixel
/// (`shaders/highlight_composite.wgsl`): a view kept on the GPU (ViewRequest::texture, r-interface play's window) is never
/// read back.
pub struct GpuComposite {
	layout: wgpu::BindGroupLayout,
	pipeline: wgpu::RenderPipeline,
}

impl GpuComposite {
	pub fn new(device: &wgpu::Device, cache: Option<&wgpu::PipelineCache>) -> Self {
		let texture = |binding: u32, sample_type: wgpu::TextureSampleType| wgpu::BindGroupLayoutEntry {
			binding,
			visibility: wgpu::ShaderStages::FRAGMENT,
			ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
			count: None,
		};
		let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("highlight composite"),
			entries: &[
				texture(0, wgpu::TextureSampleType::Float { filterable: false }),
				texture(1, wgpu::TextureSampleType::Uint),
				wgpu::BindGroupLayoutEntry {
					binding: 2,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
					count: None,
				},
			],
		});
		let source = format!("{}\n{}", super::pipelines::shader_source("fullscreen.wgsl", super::pipelines::FULLSCREEN), super::pipelines::shader_source("highlight_composite.wgsl", include_str!("../../shaders/highlight_composite.wgsl")));
		let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("highlight composite"), source: wgpu::ShaderSource::Wgsl(source.into()) });
		let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("highlight composite"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
		let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
			label: Some("highlight composite"),
			layout: Some(&pipeline_layout),
			vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_fullscreen"), buffers: &[], compilation_options: Default::default() },
			primitive: wgpu::PrimitiveState::default(),
			depth_stencil: None,
			multisample: wgpu::MultisampleState::default(),
			fragment: Some(wgpu::FragmentState {
				module: &module,
				entry_point: Some("fs_main"),
				targets: &[Some(wgpu::ColorTargetState { format: super::pipelines::OUTPUT_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
				compilation_options: Default::default(),
			}),
			multiview: None,
			cache,
		});
		Self { layout, pipeline }
	}

	/// Draws `prepared`'s mask and lays the Highlights over the finished image `image` (`width` x `height`, straight
	/// alpha, display values) into `out`.
	#[allow(clippy::too_many_arguments)]
	pub fn encode(
		&self,
		lease: &super::reuse::Lease,
		encoder: &mut wgpu::CommandEncoder,
		pipelines: &IdPipelines,
		prepared: &PreparedHighlights,
		frame_group: &wgpu::BindGroup,
		draws: &[super::DrawItem],
		(image, out): (&wgpu::TextureView, &wgpu::TextureView),
		(width, height): (u32, u32),
		profile: &super::profile::Profile,
	) {
		let target = |format: wgpu::TextureFormat, usage: wgpu::TextureUsages| {
			lease.scratch_view(&wgpu::TextureDescriptor {
				label: Some("highlight mask"),
				size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
				mip_level_count: 1,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format,
				usage,
				view_formats: &[],
			})
		};
		let mask = target(MASK_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING);
		let depth = target(super::pipelines::DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
		draw_mask(encoder, pipelines, prepared, frame_group, draws, (&mask, &depth), (width, height), profile);
		let table = lease.buffer("highlight styles", wgpu::BufferUsages::STORAGE, bytemuck::cast_slice(&style_table(&prepared.styles)));
		let group = lease.device().create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("highlight composite"),
			layout: &self.layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(image) },
				wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&mask) },
				wgpu::BindGroupEntry { binding: 2, resource: table.as_entire_binding() },
			],
		});
		let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("highlight composite"),
			color_attachments: &[Some(wgpu::RenderPassColorAttachment {
				view: out,
				depth_slice: None,
				resolve_target: None,
				ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
			})],
			depth_stencil_attachment: None,
			timestamp_writes: profile.pass("highlight composite"),
			occlusion_query_set: None,
		});
		pass.set_pipeline(&self.pipeline);
		pass.set_bind_group(0, &group, &[]);
		pass.draw(0..3, 0..1);
	}
}

/// [`GpuComposite`]'s table: per Highlight its fill, then its band, [`REGION`] u32s each, made with [`blend`] itself so
/// the GPU's opaque and clear pixels are [`composite`]'s bit for bit (a see-through pixel's blend is worked out there
/// from the colour and opacity).
fn style_table(styles: &[Highlight]) -> Vec<u32> {
	let mut table = Vec::with_capacity(styles.len() * 2 * REGION);
	for style in styles {
		for (color, opacity) in [(style.fill_color, 1.0 - style.fill_transparency), band(style)] {
			for value in 0..=255u8 {
				let mut pixel = [value, value, value, 255];
				blend(&mut pixel, color, opacity);
				table.push(u32::from_le_bytes(pixel));
			}
			let mut clear = [0u8; 4];
			blend(&mut clear, color, opacity);
			table.push(u32::from_le_bytes(clear));
			table.extend([color.x, color.y, color.z, opacity].map(f32::to_bits));
		}
	}
	table
}

/// `color` at `opacity` over a straight-alpha RGBA8 pixel (display values).
fn blend(pixel: &mut [u8], color: glam::Vec3, opacity: f32) {
	if opacity <= 0.0 {
		return;
	}
	let alpha = pixel[3] as f32 / 255.0;
	let total = opacity + alpha * (1.0 - opacity);
	for channel in 0..3 {
		let over = color[channel] * 255.0 * opacity + pixel[channel] as f32 * alpha * (1.0 - opacity);
		pixel[channel] = (over / total.max(1e-6)).round().clamp(0.0, 255.0) as u8;
	}
	pixel[3] = (total * 255.0).round().clamp(0.0, 255.0) as u8;
}

/// What a Highlight draws on its outline band (the silhouette's rim and the pixel past it): one layer
/// of its fill and its outline, as opaque as the more opaque of the two, in their colours mixed in
/// linear light by the outline's share of that opacity (a Roblox client 0.747: cubes over black, gray
/// and white walls of their own colour, a red fill at FillTransparency 0-0.75 and a green outline at
/// OutlineTransparency 0-1, every band pixel within 1 of 255: fill 0.5 and outline 0.9 over 70 read
/// (149, 92, 35); vfx-highlight-edges, Studio and the client alike: a red fill under a white outline
/// at 0.9 / 0.99 shows (255, 81, 81) / (255, 25, 25), the outline's opacity's square root). Without
/// an outline (Transparency 1) the fill covers the band (vfx-highlight-many, highlights fill-blue); a
/// half-transparent fill under a half-transparent outline shows the outline alone (highlights half).
fn band(style: &Highlight) -> (glam::Vec3, f32) {
	let fill = 1.0 - style.fill_transparency;
	let line = (1.0 - style.outline_transparency).max(0.0);
	let opacity = fill.max(line);
	if opacity <= 0.0 {
		return (style.fill_color, 0.0);
	}
	let share = (line / opacity).clamp(0.0, 1.0);
	let mixed = (style.fill_color * style.fill_color).lerp(style.outline_color * style.outline_color, share);
	(glam::Vec3::new(mixed.x.sqrt(), mixed.y.sqrt(), mixed.z.sqrt()), opacity)
}

/// Blends the Highlights into the finished straight-alpha RGBA8 image (display values, as Studio:
/// highlights, fill-blue, half: a lerp toward the colour by 1 - Transparency inside, [`band`] on the
/// outline).
pub fn composite(rgba: &mut [u8], width: u32, height: u32, mask: &[u8], styles: &[Highlight]) {
	let (w, h) = (width as usize, height as usize);
	use rayon::prelude::*;
	// the Highlight owning each output pixel: its mask texel's (one sample, [`MASK_OFFSET`] off the pixel grid)
	let owner = &mask[..w * h];
	let at = |x: isize, y: isize| -> u8 {
		if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
			return 0;
		}
		owner[y as usize * w + x as usize]
	};
	rgba.par_chunks_mut((w * 4).max(4)).take(h).enumerate().for_each(|(y, rgba_row)| {
		let y = y as isize;
		for x in 0..w as isize {
			let own = at(x, y);
			let neighbours = [at(x - 1, y), at(x + 1, y), at(x, y - 1), at(x, y + 1)];
			// the outline: the mask's edge pixels and the ones just outside them
			let outline = if own != 0 && neighbours.iter().any(|&other| other != own) {
				own
			} else {
				neighbours.iter().copied().find(|&other| other != 0 && other != own).unwrap_or(0)
			};
			let index = x as usize * 4;
			let pixel = &mut rgba_row[index..index + 4];
			if outline != 0 {
				let style = &styles[outline as usize - 1];
				let (color, opacity) = band(style);
				blend(pixel, color, opacity);
			} else if own != 0 {
				let style = &styles[own as usize - 1];
				blend(pixel, style.fill_color, 1.0 - style.fill_transparency);
			}
		}
	});
}

