//! What the crate `render` has of `render::trails`, which itself is in `effects`

use super::*;
use crate::scene::Scene;
use glam::Vec3;
use std::collections::HashMap;
use std::sync::Arc;
use super::super::camera::Camera;
use super::super::resources::TextureUse;

impl super::super::Renderer {
	/// Each trail's texture bind group: white without a texture and where it cannot be loaded, as beams.
	pub(crate) fn trail_textures_with(&self, scene: &Scene, preloaded: &HashMap<String, Arc<super::super::resources::GpuTexture>>, missing: &mut Vec<String>) -> Vec<Option<Arc<wgpu::BindGroup>>> {
		let mut groups: HashMap<Option<String>, Option<Arc<wgpu::BindGroup>>> = HashMap::new();
		scene
			.trails
			.iter()
			.map(|trail| {
				groups
					.entry(trail.texture.clone())
					.or_insert_with(|| {
						let texture = match trail.texture.as_ref().map(|uri| {
							let key = uri.to_string();
							match preloaded.get(&key) {
								Some(tex) => Ok(tex.clone()),
								None => self.effect_image(&key, TextureUse::Color),
							}
						}) {
							None => None,
							Some(Ok(texture)) => {
								// one drawn in place of another: drawn, and reported
								missing.extend(texture.stand_in.as_deref().map(|why| format!("{}: {why}", trail.path)));
								Some(texture)
							}
							Some(Err(error)) => {
								if !error.is::<super::super::streaming::Pending>() {
									missing.push(format!("{}: {error:#} (drawn without its texture)", trail.path));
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

	/// The trails' triangles seen from `camera`.
	pub(crate) fn trail_geometry(&self, scene: &Scene, camera: &Camera, aspect: f32, lease: &super::super::reuse::Lease) -> ViewTrails {
		let view_proj = camera.view_projection(aspect);
		let mut vertices = Vec::new();
		let mut draws = Vec::new();
		for (index, trail) in scene.trails.iter().enumerate() {
			let start = vertices.len() as u32;
			if let Some(center) = triangles(trail, camera.eye, &mut vertices)
				&& vertices.len() as u32 > start
			{
				let screen = super::super::particles::clip_box(vertices[start as usize..].iter().map(|vertex| Vec3::from(vertex.position)), &view_proj);
				draws.push(TrailDraw { trail: index, vertices: start..vertices.len() as u32, center, adds: trail.light_emission > 0.0, over: trail.light_emission < 1.0, screen });
			}
		}
		let buffer = (!vertices.is_empty()).then(|| lease.buffer("trails", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&vertices)));
		ViewTrails { buffer, draws, lit: super::super::beams::lit_bounds(&vertices) }
	}

	/// Draws one trail of `view` into the main pass (the frame bind group is set).
	pub(crate) fn draw_trail(&self, pass: &mut wgpu::RenderPass<'_>, view: &ViewTrails, draw: &TrailDraw, groups: &[Option<Arc<wgpu::BindGroup>>], samples: u32) {
		let (Some(buffer), Some(group)) = (&view.buffer, &groups[draw.trail]) else {
			return;
		};
		pass.set_pipeline(self.beams.pipeline(samples));
		pass.set_vertex_buffer(0, buffer.slice(..));
		pass.set_bind_group(1, group.as_ref(), &[]);
		pass.draw(draw.vertices.clone(), 0..1);
	}
}
