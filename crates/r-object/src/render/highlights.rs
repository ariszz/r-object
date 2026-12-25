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

#[cfg(test)]
mod tests {
	use super::*;
	use crate::render::fixture_state::{FixtureState, read_rgba};

	#[test]
	fn fill_inside_and_a_two_pixel_outline_across_the_edge() {
		// a 6 x 6 image; the mask covers pixels 1..=4 in both directions
		let (w, h) = (6usize, 6usize);
		let mut mask = vec![0u8; w * h];
		for y in 1..5 {
			for x in 1..5 {
				mask[y * w + x] = 1;
			}
		}
		let style = Highlight { parts: vec![0], fill_color: glam::Vec3::new(1.0, 0.0, 0.0), fill_transparency: 0.5, outline_color: glam::Vec3::ONE, outline_transparency: 0.0, depth_mode: 0 };
		let mut rgba = vec![100u8; w * h * 4];
		for pixel in rgba.chunks_exact_mut(4) {
			pixel[3] = 255;
		}
		composite(&mut rgba, w as u32, h as u32, &mask, std::slice::from_ref(&style));
		let at = |x: usize, y: usize| &rgba[(y * w + x) * 4..(y * w + x) * 4 + 3];
		// the mask's interior is filled: lerp(100, 255, 0.5) and lerp(100, 0, 0.5)
		assert_eq!(at(2, 2), [178, 50, 50]);
		// its edge pixels and the ones just outside them are the outline
		for (x, y) in [(1, 2), (0, 2), (4, 3), (5, 3), (5, 2), (2, 1), (2, 0), (3, 4), (3, 5)] {
			assert_eq!(at(x, y), [255, 255, 255], "({x}, {y})");
		}
		// a corner's diagonal neighbour is not (a cross kernel)
		assert_eq!(at(0, 0), [100, 100, 100]);
	}

	/// The outline band is one layer of the fill and the outline (a Roblox client's cubes before walls
	/// of their own colour: red fill, green outline; vfx-highlight-edges: red fill, white outline).
	#[test]
	fn an_almost_transparent_outline_shows_the_fill_under_its_band() {
		let (w, h) = (6usize, 6usize);
		let mut mask = vec![0u8; w * h];
		for y in 1..5 {
			for x in 1..5 {
				mask[y * w + x] = 1;
			}
		}
		let run = |background: u8, fill: [f32; 3], fill_transparency: f32, outline: [f32; 3], outline_transparency: f32| {
			let style = Highlight { parts: vec![0], fill_color: glam::Vec3::from(fill), fill_transparency, outline_color: glam::Vec3::from(outline), outline_transparency, depth_mode: 0 };
			let mut rgba = vec![background; w * h * 4];
			for alpha in rgba.iter_mut().skip(3).step_by(4) {
				*alpha = 255;
			}
			composite(&mut rgba, w as u32, h as u32, &mask, std::slice::from_ref(&style));
			let at = |x: usize, y: usize| [rgba[(y * w + x) * 4], rgba[(y * w + x) * 4 + 1], rgba[(y * w + x) * 4 + 2]];
			// the band's pixel inside the edge and the one past it alike; the interior is the fill alone
			assert_eq!(at(1, 2), at(0, 2));
			(at(0, 2), at(2, 2))
		};
		let (red, green, white) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]);
		// a white outline at 0.9 and 0.99 over an opaque red fill: the outline's opacity's square root
		assert_eq!(run(0, red, 0.0, white, 0.9).0, [255, 81, 81]);
		assert_eq!(run(0, red, 0.0, white, 0.99).0, [255, 25, 25]);
		// the client's values over black, gray 70 and white 168 (within 1)
		let near = |got: [u8; 3], want: [u8; 3]| got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1);
		assert!(near(run(0, red, 0.25, green, 0.5).0, [110, 156, 0]), "{:?}", run(0, red, 0.25, green, 0.5).0);
		assert!(near(run(0, red, 0.5, green, 0.75).0, [90, 90, 0]));
		assert!(near(run(70, red, 0.5, green, 0.9).0, [149, 92, 35]), "{:?}", run(70, red, 0.5, green, 0.9).0);
		assert!(near(run(168, red, 0.75, green, 0.9).0, [176, 167, 127]), "{:?}", run(168, red, 0.75, green, 0.9).0);
		// a half-transparent fill under a half-transparent outline shows the outline alone, and no
		// outline leaves the fill on the band (and the interior to the fill)
		assert!(near(run(77, red, 0.5, green, 0.5).0, [38, 166, 38]));
		let (band, inside) = run(57, red, 0.5, green, 1.0);
		assert!(near(band, [156, 28, 28]) && band == inside, "{band:?} {inside:?}");
	}

	/// A Highlight's silhouette sits MASK_OFFSET (1/8 px right, 3/8 px down) off the part's own, as a Roblox client
	/// 0.747 draws it (the scene board's Highlight cases): a block's top and left edges are moved across one pixel in
	/// 16 steps, and each step's first row and column of the Highlight's mask (an opaque fill, no outline: its band is the
	/// fill, one pixel past the mask) are set against the part's own in the id output. The mask's top edge is a row
	/// behind the part's for 3/8 of the steps and its left edge a column behind for 1/8, and never ahead. Before, two
	/// of four samples at twice the resolution put the mask a row and a column ahead for a quarter of the steps.
	#[test]
	fn a_highlights_silhouette_sits_an_eighth_right_and_three_eighths_down() {
		use glam::{Affine3A, Vec3};

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};

		let state = FixtureState::new("highlight-offset");
		let renderer = state.renderer();
		let size = 64u32;
		let (eye, fov) = (20.0f32, 30.0f32);
		// a pixel's size at the block's front face (z = 0.5)
		let pixel = 2.0 * (eye - 0.5) * (fov.to_radians() * 0.5).tan() / size as f32;
		let view = ViewRequest { width: size, height: size, msaa: 1, bloom: false, ids: true, background: Background::Color([0.0; 3]), camera: CameraSpec::LookAt { eye: [0.0, 0.0, eye], target: [0.0; 3], fov }, ..Default::default() };
		let (mut behind, mut ahead) = ([0; 2], [0; 2]);
		for step in 0..16 {
			// its top-left corner at pixel (20, 20), moved right and down by (step + 1/2) / 16 px
			let shift = (step as f32 + 0.5) / 16.0 * pixel;
			let mut model = ModelBuilder::new("Offset");
			model.part(&PartSpec { name: "Block".into(), size: Vec3::new(40.0 * pixel, 40.0 * pixel, 1.0), cframe: Affine3A::from_translation(Vec3::new(8.0 * pixel + shift, -8.0 * pixel - shift, 0.0)), color: [40, 40, 40], ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.highlights = vec![Highlight { parts: vec![0], fill_color: Vec3::new(1.0, 0.0, 0.0), fill_transparency: 0.0, outline_color: Vec3::ONE, outline_transparency: 1.0, depth_mode: 0 }];
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&view)).expect("a render");
			let (rgba, ids) = (&images[0].rgba, images[0].ids.as_ref().expect("the id output"));
			let red = |x: usize, y: usize| rgba[(y * size as usize + x) * 4..][..3] == [255, 0, 0];
			let part = |x: usize, y: usize| ids[y * size as usize + x] != 0;
			let first = |at: &dyn Fn(usize) -> bool| (0..size as usize).find(|&i| at(i)).expect("the block in view") as i32;
			// down column 40 and along row 40, away from the corner; the band reaches one pixel past the mask
			let mask = [first(&|x| red(x, 40)) + 1, first(&|y| red(40, y)) + 1];
			let own = [first(&|x| part(x, 40)), first(&|y| part(40, y))];
			for axis in 0..2 {
				behind[axis] += (mask[axis] == own[axis] + 1) as u32;
				ahead[axis] += (mask[axis] < own[axis]) as u32;
				assert!(mask[axis] - own[axis] <= 1, "step {step}: the mask's edge {} px behind on axis {axis}", mask[axis] - own[axis]);
			}
		}
		assert_eq!(ahead, [0, 0], "the mask's edge ahead of the part's");
		assert_eq!(behind, [2, 6], "steps whose mask edge is a pixel behind the part's, left edge and top edge (of 16)");
	}

	/// A kept image (ViewRequest::texture: r-interface play's window draws the world so) shows its Highlights as the same view
	/// read back does, pixel for pixel: their fill, their outline band over the part and the pixel past its edge, over an
	/// opaque background and over a clear one whose edge pixels are see-through.
	#[test]
	fn a_kept_image_shows_its_highlights_as_a_read_back_one() {
		use glam::Vec3;

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ClipKept, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};

		let state = FixtureState::new("kept-highlight");
		let renderer = state.renderer();
		let mut model = ModelBuilder::new("KeptHighlight");
		model.part(&PartSpec { name: "Box".into(), size: Vec3::new(4.0, 3.0, 2.0), color: [40, 90, 200], ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let plain = scene.clone();
		scene.highlights = vec![Highlight { parts: vec![0], fill_color: Vec3::new(0.1, 0.9, 0.3), fill_transparency: 0.55, outline_color: Vec3::new(1.0, 0.95, 0.2), outline_transparency: 0.3, depth_mode: 0 }];
		let read = |rgba: &[u8], texture: &wgpu::Texture| {
			let shown = read_rgba(&renderer.gpu, texture);
			assert_eq!(shown.len(), rgba.len());
			shown.iter().zip(rgba).filter(|(a, b)| a != b).count()
		};
		for (background, msaa) in [(Background::Color([0.0, 0.0, 0.0]), 1), (Background::Transparent, 4)] {
			let view = |texture: bool| ViewRequest {
				width: 64,
				height: 64,
				msaa,
				bloom: false,
				texture,
				background,
				camera: CameraSpec::LookAt { eye: [3.0, 2.0, -8.0], target: [0.0; 3], fov: 50.0 },
				..Default::default()
			};
			let (unlit, _) = renderer.render_kept(&plain, &[view(false)], &ClipKept::live()).expect("a view without the Highlight");
			let (read_back, _) = renderer.render_kept(&scene, &[view(false)], &ClipKept::live()).expect("a view read back");
			let changed = unlit[0].rgba.chunks_exact(4).zip(read_back[0].rgba.chunks_exact(4)).filter(|(a, b)| a != b).count();
			assert!(changed > 200, "{background:?}: the Highlight is in the read-back image ({changed} pixels)");
			if msaa > 1 {
				let see_through = read_back[0].rgba.chunks_exact(4).filter(|pixel| pixel[3] > 0 && pixel[3] < 255).count();
				assert!(see_through > 0, "the clear background's edge pixels are see-through");
			}
			let (mut kept, _) = renderer.render_kept(&scene, &[view(true)], &ClipKept::live()).expect("a kept view");
			let texture = kept.pop().and_then(|image| image.texture).expect("the kept image's texture");
			assert_eq!(read(&read_back[0].rgba, &texture), 0, "{background:?}: the kept image shows what the read-back one does");
			renderer.give_back(texture);
		}
	}

	/// Measured on Roblox client 0.748: a camera inside a single-sided Part sees neither that part's
	/// Highlight (AlwaysOnTop or Occluded) nor Highlight occlusion from its back faces; a
	/// DoubleSided part draws its Highlight and occludes Highlights behind it from inside.
	#[test]
	fn camera_inside_single_sided_part_culls_highlight_and_highlight_occlusion() {
		use std::sync::Arc;

		use glam::{Affine3A, Vec3};

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};

		let state = FixtureState::new("inside-highlight");
		let renderer = state.renderer();

		let mut model = ModelBuilder::new("InsideHighlight");
		model.part(&PartSpec { name: "Enclosure".into(), size: Vec3::splat(4.0), color: [0, 0, 255], ..Default::default() });
		model.part(&PartSpec { name: "Backdrop".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -10.0)), size: Vec3::new(40.0, 40.0, 1.0), color: [255, 0, 0], ..Default::default() });
		let base = crate::scene::extract::extract(&model.into_document());
		let enclosure = base.parts.iter().position(|part| part.path.ends_with("Enclosure")).unwrap();
		let backdrop = base.parts.iter().position(|part| part.path.ends_with("Backdrop")).unwrap();

		let view = ViewRequest {
			width: 64,
			height: 64,
			msaa: 1,
			bloom: false,
			background: Background::Sky,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: [0.0, 0.0, -10.0], fov: 70.0 },
			..Default::default()
		};
		let center = (32 * 64 + 32) * 4;
		let blue_highlight = |depth_mode: u32| Highlight {
			parts: vec![enclosure],
			fill_color: Vec3::new(0.0, 0.0, 1.0),
			fill_transparency: 0.0,
			outline_color: Vec3::new(0.0, 0.0, 1.0),
			outline_transparency: 1.0,
			depth_mode,
		};
		let cyan_occluded = Highlight {
			parts: vec![backdrop],
			fill_color: Vec3::new(0.0, 1.0, 1.0),
			fill_transparency: 0.0,
			outline_color: Vec3::new(0.0, 1.0, 1.0),
			outline_transparency: 1.0,
			depth_mode: 1,
		};

		// 1. Single-sided enclosure with AlwaysOnTop blue Highlight + Backdrop with Occluded cyan Highlight:
		//    enclosure's back faces must draw no blue Highlight and must NOT occlude Backdrop's Highlight.
		for depth_mode in [0u32, 1u32] {
			let mut scene = base.clone();
			scene.highlights = vec![blue_highlight(depth_mode), cyan_occluded.clone()];
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&view)).expect("single-sided highlight render");
			let rgb = &images[0].rgba[center..center + 3];
			assert_eq!(rgb, [0, 255, 255], "depth_mode={depth_mode}: expected unoccluded cyan backdrop, got {rgb:?}");
		}

		// 2. DoubleSided enclosure with AlwaysOnTop blue Highlight: back faces DO draw pure blue.
		let mut double_hl = base.clone();
		Arc::make_mut(&mut double_hl.parts[enclosure]).double_sided = true;
		double_hl.highlights = vec![blue_highlight(0)];
		let (images, _) = renderer.render(&double_hl, std::slice::from_ref(&view)).expect("double-sided highlight render");
		assert_eq!(&images[0].rgba[center..center + 3], [0, 0, 255]);

		// 3. DoubleSided enclosure without Highlight in front of Backdrop with Occluded cyan Highlight:
		//    DoubleSided back faces DO occlude Backdrop's Highlight.
		let mut double_occ = base.clone();
		Arc::make_mut(&mut double_occ.parts[enclosure]).double_sided = true;
		double_occ.highlights = vec![cyan_occluded];
		let (images, _) = renderer.render(&double_occ, std::slice::from_ref(&view)).expect("double-sided occlusion render");
		let rgb = &images[0].rgba[center..center + 3];
		assert!(rgb[2] > 100 && rgb[1] < 80, "expected DoubleSided enclosure to occlude cyan backdrop highlight, got {rgb:?}");

	}

	/// Measured on Roblox client 0.748.0.7481526:
	/// - Built-in primitive `SpecialMesh`es (`Brick`, `Wedge`, `Sphere`, `Cylinder`, `Head`) apply
	///   `abs(Scale)`: negative axes never mirror them or turn them inside-out in main, Highlight,
	///   or `--ids` passes (an inner box stays hidden from outside, back faces stay culled inside).
	/// - `SpecialMesh` `FileMesh` applies signed `Scale` with standard back-face culling: odd
	///   negative axes invert triangle winding across main, Highlight, and `--ids` passes (front
	///   culled, back drawn).
	#[test]
	fn negative_scale_special_mesh_matches_roblox_culling() {
		use glam::{Affine3A, Vec3};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{ContentId, Enum, Vector3};

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};

		let state = FixtureState::new("neg-scale-special");
		let renderer = state.renderer();

		let outside_view = ViewRequest {
			width: 64,
			height: 64,
			msaa: 1,
			bloom: false,
			ids: true,
			background: Background::Sky,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0, 0.0, 0.0], fov: 60.0 },
			..Default::default()
		};
		let inside_view = ViewRequest {
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: [0.0, 0.0, -10.0], fov: 60.0 },
			..outside_view.clone()
		};
		let center = 32 * 64 + 32;

		// 1. Primitive SpecialMesh Brick with Scale = (-1, 1, 1) around a yellow inner box:
		//    must stay right-side-out (outer blue face hides inner yellow box in RGBA, Highlight,
		//    and part_ids; from inside, back faces cull to show red wall).
		let mut model = ModelBuilder::new("NegPrimitive");
		let outer = model.part(&PartSpec { name: "Outer".into(), size: Vec3::splat(4.0), color: [0, 0, 255], ..Default::default() });
		model.child(
			outer,
			InstanceBuilder::new("SpecialMesh")
				.with_property("MeshType", Enum::from_u32(crate::scene::extract::mesh_type::BRICK))
				.with_property("Scale", Vector3::new(-1.0, 1.0, 1.0)),
		);
		model.part(&PartSpec { name: "Inner".into(), size: Vec3::splat(1.5), color: [255, 255, 0], ..Default::default() });
		model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -15.0)), size: Vec3::new(60.0, 60.0, 1.0), color: [255, 0, 0], ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let outer_idx = scene.parts.iter().position(|p| p.path.ends_with("Outer")).unwrap();
		let wall_idx = scene.parts.iter().position(|p| p.path.ends_with("Wall")).unwrap();
		scene.highlights = vec![Highlight {
			parts: vec![outer_idx],
			fill_color: Vec3::new(0.0, 1.0, 0.0),
			fill_transparency: 0.0,
			outline_color: Vec3::new(0.0, 1.0, 0.0),
			outline_transparency: 1.0,
			depth_mode: 1, // Occluded
		}];
		let (images, _) = renderer.render(&scene, &[outside_view.clone(), inside_view]).expect("primitive render");
		assert_eq!(images[0].ids.as_ref().unwrap()[center], outer_idx as u32 + 1, "negative-scale primitive Brick must not cull its front face in part_ids");
		assert_eq!(&images[0].rgba[center * 4..center * 4 + 3], [0, 255, 0], "Occluded Highlight must cover Outer's front face (not Inner behind it)");
		assert_eq!(images[1].ids.as_ref().unwrap()[center], wall_idx as u32 + 1, "negative-scale primitive Brick must still cull back faces from inside");
		let in_rgb = &images[1].rgba[center * 4..center * 4 + 3];
		assert!(in_rgb[0] > 120 && in_rgb[1] < 40, "from inside, red wall should show through culled back faces, got {in_rgb:?}");

		// 2. Single-sided FileMesh quad (CCW facing +Z) with Scale = (-4, 4, 4) vs (4, 4, 4):
		//    signed Scale mirrors vertices and flips winding, so (-4, 4, 4) is culled from +Z
		//    in RGBA, Highlight, and part_ids, and visible from -Z.
		let quad_mesh = state.path().join("quad.mesh");
		let v = |x: i32, y: i32| format!("[{x},{y},0][0,0,1][0,0,0]");
		let faces = [(-1, -1), (1, -1), (1, 1), (-1, -1), (1, 1), (-1, 1)].map(|(x, y)| v(x, y)).concat();
		std::fs::write(&quad_mesh, format!("version 1.01\n2\n{faces}\n")).unwrap();
		let back_view = ViewRequest {
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0, 0.0, 0.0], fov: 60.0 },
			..outside_view.clone()
		};
		let mut fm = ModelBuilder::new("NegFileMesh");
		let q = fm.part(&PartSpec { name: "Quad".into(), size: Vec3::splat(4.0), color: [0, 0, 255], ..Default::default() });
		fm.child(
			q,
			InstanceBuilder::new("SpecialMesh")
				.with_property("MeshType", Enum::from_u32(crate::scene::extract::mesh_type::FILE_MESH))
				.with_property("MeshId", ContentId::from(quad_mesh.display().to_string()))
				.with_property("Scale", Vector3::new(-4.0, 4.0, 4.0)),
		);
		let mut fm_scene = crate::scene::extract::extract(&fm.into_document());
		let q_idx = fm_scene.parts.iter().position(|p| p.path.ends_with("Quad")).unwrap();
		fm_scene.highlights = vec![Highlight {
			parts: vec![q_idx],
			fill_color: Vec3::new(0.0, 1.0, 0.0),
			fill_transparency: 0.0,
			outline_color: Vec3::new(0.0, 1.0, 0.0),
			outline_transparency: 1.0,
			depth_mode: 0, // AlwaysOnTop
		}];
		let (images, _) = renderer.render(&fm_scene, &[outside_view, back_view]).expect("filemesh render");
		assert_eq!(images[0].ids.as_ref().unwrap()[center], 0, "FileMesh with odd negative scale must flip winding (culled from +Z)");
		assert_ne!(&images[0].rgba[center * 4..center * 4 + 3], [0, 255, 0], "culled front of negative-scale FileMesh must draw no Highlight");
		assert_eq!(images[1].ids.as_ref().unwrap()[center], q_idx as u32 + 1, "FileMesh with odd negative scale must draw from -Z in part_ids");
		assert_eq!(&images[1].rgba[center * 4..center * 4 + 3], [0, 255, 0], "FileMesh with odd negative scale must draw Highlight from -Z");

	}

	/// A part of a Humanoid's model takes a Highlight at any Transparency under 1 and none at 1, Glass too; a part
	/// alone none past scene::OPAQUE_TRANSPARENCY, an invisible Glass one at 1 (fixtures/character-transparency.luau
	/// "hl" in a Roblox 0.747 client: a character's cards filled from 0.015 to 0.999, the HumanoidRootPart itself
	/// too; its Glass card at 1 not, where a Glass part alone is).
	#[test]
	fn a_characters_parts_take_a_highlight_under_transparency_1() {
		use glam::{Affine3A, Vec3};

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;

		let state = FixtureState::new("character-highlight");
		let renderer = state.renderer();
		// a card 3 studs across before a green wall, alone or in a character, under a Highlight filled blue: whether the
		// card's middle is the fill
		let filled = |name: &str, held: bool, transparency: f32, glass: bool| {
			let mut model = ModelBuilder::new("Highlighted");
			let part = model.part(&PartSpec { name: name.into(), size: Vec3::new(3.0, 3.0, 0.5), color: [220, 40, 40], material: if glass { crate::scene::extract::GLASS } else { 256 }, transparency, ..Default::default() });
			// the Highlight's Model holds the card (in its character) and not the wall
			let lit = model.child(model.model, InstanceBuilder::new("Model").with_name("Lit"));
			model.child(lit, InstanceBuilder::new("Highlight").with_property("FillColor", rbx_dom_weak::types::Color3::new(0.0, 0.0, 1.0)).with_property("FillTransparency", 0.0f32).with_property("OutlineTransparency", 1.0f32).with_property("DepthMode", rbx_dom_weak::types::Enum::from_u32(1)));
			let holder = if held {
				let character = model.child(lit, InstanceBuilder::new("Model").with_name("Avatar"));
				model.child(character, InstanceBuilder::new("Humanoid"));
				character
			} else {
				lit
			};
			model.dom.transfer_within(part, holder);
			model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -5.0)), size: Vec3::new(20.0, 20.0, 1.0), color: [40, 150, 40], material: 272, ..Default::default() });
			let scene = crate::scene::extract::extract(&model.into_document());
			let size = 32u32;
			let view = ViewRequest { width: size, height: size, msaa: 1, bloom: false, background: Background::Color([0.0; 3]), camera: CameraSpec::LookAt { eye: [0.0, 0.0, 20.0], target: [0.0; 3], fov: 20.0 }, ..Default::default() };
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&view)).expect("a render");
			let at = ((size / 2 * size + size / 2) * 4) as usize;
			images[0].rgba[at..at + 3] == [0, 0, 255]
		};
		// (name, in a character, Transparency, Glass, filled)
		let cards = [
			("Card", false, 0.5, false, false),
			("Card", true, 0.5, false, true),
			("Card", true, 0.999, false, true),
			("HumanoidRootPart", true, 0.75, false, true),
			("Card", true, 1.0, false, false),
			("Card", true, 1.0, true, false),
			("Card", false, 1.0, true, true),
		];
		for (name, held, transparency, glass, expected) in cards {
			assert_eq!(filled(name, held, transparency, glass), expected, "{name} {} at Transparency {transparency}{}", if held { "in a character" } else { "alone" }, if glass { " of Glass" } else { "" });
		}
	}
}
