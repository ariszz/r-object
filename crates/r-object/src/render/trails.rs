//! Trails (notes/render.md "Trails"): the ribbon between the points a trail's attachments left,
//! built on the CPU for every view (FaceCamera depends on the camera) and drawn with the beams'
//! pipeline and shading into the √-space scene target.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use glam::Vec3;

use super::beams::{BEAM_RADIANCE, BeamVertex};
use super::camera::Camera;
use super::resources::TextureUse;
use crate::scene::particles::{color_at, number_at};
use crate::scene::{Scene, Trail};

/// How many evenly spaced values a trail's Color, Transparency and WidthScale are sampled into over
/// a point's life, as beams and particles do.
const SEQUENCE_SAMPLES: usize = 32;

/// A view's trail geometry: one vertex buffer, each trail's vertex range and the point it sorts by.
pub struct ViewTrails {
	buffer: Option<wgpu::Buffer>,
	pub draws: Vec<TrailDraw>,
	/// The box where its trails with LightInfluence read the lights' voxels (render::voxel_field).
	pub lit: Option<(Vec3, Vec3)>,
}

pub struct TrailDraw {
	pub trail: usize,
	pub vertices: Range<u32>,
	pub center: Vec3,
	/// As `ParticleDraw`'s: whether it adds light (LightEmission above 0), whether it blends over what is there
	/// (below 1), and the box it covers in clip space, for the scene target's cap
	pub adds: bool,
	pub over: bool,
	pub screen: [f32; 4],
}

impl super::Renderer {
	/// Each trail's texture bind group: white without a texture and where it cannot be loaded, as beams.
	pub(super) fn trail_textures_with(&self, scene: &Scene, preloaded: &HashMap<String, Arc<super::resources::GpuTexture>>, missing: &mut Vec<String>) -> Vec<Option<Arc<wgpu::BindGroup>>> {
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
								if !error.is::<super::streaming::Pending>() {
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
	pub(super) fn trail_geometry(&self, scene: &Scene, camera: &Camera, aspect: f32, lease: &super::reuse::Lease) -> ViewTrails {
		let view_proj = camera.view_projection(aspect);
		let mut vertices = Vec::new();
		let mut draws = Vec::new();
		for (index, trail) in scene.trails.iter().enumerate() {
			let start = vertices.len() as u32;
			if let Some(center) = triangles(trail, camera.eye, &mut vertices)
				&& vertices.len() as u32 > start
			{
				let screen = super::particles::clip_box(vertices[start as usize..].iter().map(|vertex| Vec3::from(vertex.position)), &view_proj);
				draws.push(TrailDraw { trail: index, vertices: start..vertices.len() as u32, center, adds: trail.light_emission > 0.0, over: trail.light_emission < 1.0, screen });
			}
		}
		let buffer = (!vertices.is_empty()).then(|| lease.buffer("trails", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&vertices)));
		ViewTrails { buffer, draws, lit: super::beams::lit_bounds(&vertices) }
	}

	/// Draws one trail of `view` into the main pass (the frame bind group is set).
	pub(super) fn draw_trail(&self, pass: &mut wgpu::RenderPass<'_>, view: &ViewTrails, draw: &TrailDraw, groups: &[Option<Arc<wgpu::BindGroup>>], samples: u32) {
		let (Some(buffer), Some(group)) = (&view.buffer, &groups[draw.trail]) else {
			return;
		};
		pass.set_pipeline(self.beams.pipeline(samples));
		pass.set_vertex_buffer(0, buffer.slice(..));
		pass.set_bind_group(1, group.as_ref(), &[]);
		pass.draw(draw.vertices.clone(), 0..1);
	}
}

/// A sequence resampled into [`SEQUENCE_SAMPLES`] values, taken at `f` (0..1), linear in between.
fn resampled(at: impl Fn(f32) -> f32, f: f32) -> f32 {
	let position = f.clamp(0.0, 1.0) * (SEQUENCE_SAMPLES - 1) as f32;
	let index = (position.floor() as usize).min(SEQUENCE_SAMPLES - 2);
	let (a, b) = (at(index as f32 / (SEQUENCE_SAMPLES - 1) as f32), at((index + 1) as f32 / (SEQUENCE_SAMPLES - 1) as f32));
	a + (b - a) * (position - index as f32)
}

/// Appends a trail's triangles (a list) seen from `eye`; returns the point it sorts by among the
/// transparent geometry (the middle of its newest point), `None` without at least two points.
pub fn triangles(trail: &Trail, eye: Vec3, out: &mut Vec<BeamVertex>) -> Option<Vec3> {
	let points = &trail.points;
	if points.len() < 2 || !trail.lifetime.is_finite() {
		return None;
	}
	let lifetime = trail.lifetime.max(1e-6);
	let middles: Vec<Vec3> = points.iter().map(|point| (point.position0 + point.position1) * 0.5).collect();
	// As in trail_history, a gap while disabled contributes no length to the ribbon.
	let mut from_head = vec![0.0f32; points.len()];
	for index in (0..points.len() - 1).rev() {
		let step = if points[index + 1].starts_strip { 0.0 } else { middles[index].distance(middles[index + 1]) };
		from_head[index] = from_head[index + 1] + step;
	}
	let length = from_head[0];
	let texture_length = if trail.texture_length.abs() > 1e-6 { trail.texture_length } else { 1e-6 };
	let emission = trail.brightness.max(0.0) * BEAM_RADIANCE;
	let params = [emission, trail.light_influence.clamp(0.0, 1.0), trail.light_emission, 0.0];
	let mut rows = Vec::with_capacity(points.len());
	for (index, point) in points.iter().enumerate() {
		let life = ((trail.time - point.time) / lifetime).clamp(0.0, 1.0);
		let width_scale = resampled(|t| number_at(&trail.width_scale, t, &[]), life);
		let transparency = resampled(|t| number_at(&trail.transparency, t, &[]), life);
		let color = {
			let position = life * (SEQUENCE_SAMPLES - 1) as f32;
			let sample = (position.floor() as usize).min(SEQUENCE_SAMPLES - 2);
			let (a, b) = (color_at(&trail.color, sample as f32 / (SEQUENCE_SAMPLES - 1) as f32), color_at(&trail.color, (sample + 1) as f32 / (SEQUENCE_SAMPLES - 1) as f32));
			a.lerp(b, position - sample as f32)
		};
		let center = middles[index];
		let tangent = {
			// A strip's ends take their direction from their own segment alone.
			let previous = if index == 0 || point.starts_strip { center } else { middles[index - 1] };
			let next = if index + 1 == points.len() || points[index + 1].starts_strip { center } else { middles[index + 1] };
			(next - previous).normalize_or(Vec3::X)
		};
		let across = (point.position0 - point.position1) * 0.5;
		// FaceCamera: the attachments' distance across the view; else between the attachments.
		// WidthScale narrows a trail but never widens it: a Roblox client draws 1.5, 2 and 4 as 1, a
		// FaceCamera trail too, and a ramp from 0 to 4 reaches full width where it passes 1 (clamped
		// after the sequence is read, not per keypoint: a 0.747 client's trails at 0.5-4 and a 0-4 ramp)
		let half = if trail.face_camera {
			(eye - center).cross(tangent).normalize_or(across.normalize_or(Vec3::Y)) * across.length()
		} else {
			across
		} * width_scale.clamp(0.0, 1.0);
		// the image runs from the head towards the tail (trail-texture: the arrow pointer's tiles)
		let u = match trail.texture_mode {
			// Stretch: TextureLength times over the whole trail (stretch-1, stretch-2)
			0 => if length > 1e-6 { from_head[index] / length * trail.texture_length } else { 0.0 },
			// Static: every TextureLength studs, fixed where the trail began (static-3: the tiles
			// start at the tail, a third of a tile on at the head after 8 studs, still and moving)
			2 => (from_head[index] - trail.dropped_length - length) / texture_length,
			// Wrap: every TextureLength studs from the head (wrap-3)
			_ => from_head[index] / texture_length,
		};
		let opacity = 1.0 - transparency.clamp(0.0, 1.0);
		let q = (half.length() * 2.0).max(1e-6);
		let vertex = |position: Vec3, v: f32| BeamVertex { position: position.into(), uvq: [u * q, v * q, q], color: [color.x, color.y, color.z, opacity], params };
		rows.push((vertex(center + half, 0.0), vertex(center - half, 1.0)));
	}
	for (index, pair) in rows.windows(2).enumerate() {
		// a strip begins after the trail was enabled again: no segment joins it to the one before
		if points[index + 1].starts_strip {
			continue;
		}
		let ((a, b), (c, d)) = (pair[0], pair[1]);
		out.extend_from_slice(&[a, b, d, a, d, c]);
	}
	Some(middles[middles.len() - 1])
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::scene::trails::TrailPoint;

	fn trail(points: Vec<TrailPoint>) -> Trail {
		Trail {
			path: "Test.Trail".into(),
			referent: rbx_dom_weak::types::Ref::none(),
			attachment0: rbx_dom_weak::types::Ref::none(),
			attachment1: rbx_dom_weak::types::Ref::none(),
			cframe0: glam::Affine3A::IDENTITY,
			cframe1: glam::Affine3A::IDENTITY,
			color: vec![(0.0, Vec3::ONE)],
			transparency: vec![(0.0, 0.0, 0.0), (1.0, 0.0, 0.0)],
			width_scale: vec![(0.0, 1.0, 0.0), (1.0, 1.0, 0.0)],
			brightness: 1.0,
			light_emission: 0.0,
			light_influence: 0.0,
			lifetime: 10.0,
			min_length: 0.0,
			max_length: 0.0,
			face_camera: false,
			enabled: true,
			texture: None,
			texture_length: 1.0,
			texture_mode: 0,
			points,
			time: 1.0,
			dropped_length: 0.0,
		}
	}

	#[test]
	fn ribbon_spans_the_attachments() {
		let point = |time: f32, x: f32| TrailPoint { time, position0: Vec3::new(x, 0.5, 0.0), position1: Vec3::new(x, -0.5, 0.0), starts_strip: time == 0.0 };
		let trail = trail(vec![point(0.0, 0.0), point(0.5, 4.0), point(1.0, 8.0)]);
		let mut vertices = Vec::new();
		assert!(triangles(&trail, Vec3::new(0.0, 0.0, -20.0), &mut vertices).is_some());
		assert_eq!(vertices.len(), 12);
		let ys: Vec<f32> = vertices.iter().map(|vertex| vertex.position[1]).collect();
		assert!(ys.iter().all(|y| (y.abs() - 0.5).abs() < 1e-5), "{ys:?}");
	}

	/// Two straight strips of 2 and 4 studs, with the trail disabled for 7 studs between them.
	fn interrupted() -> Trail {
		let point = |time, x, y: f32, starts_strip| TrailPoint { time, position0: Vec3::new(x, y + 0.5, 0.0), position1: Vec3::new(x, y - 0.5, 0.0), starts_strip };
		trail(vec![point(0.0, 0.0, 0.0, true), point(0.2, 2.0, 0.0, false), point(0.6, 2.0, 7.0, true), point(1.0, 6.0, 7.0, false)])
	}

	/// Trail.Enabled and TextureMode (create.roblox.com/docs/reference/engine/classes/Trail):
	/// no segments while disabled. Stretch repeats across the overall length, Wrap tiles from the head.
	#[test]
	fn interrupted_trail_textures_span_only_drawn_segments() {
		let mut ribbon = interrupted();
		ribbon.texture_length = 3.0;
		for (mode, repeats) in [(0, 3.0), (1, 2.0)] {
			ribbon.texture_mode = mode;
			let mut vertices = Vec::new();
			assert!(triangles(&ribbon, Vec3::Z * 20.0, &mut vertices).is_some());
			assert_eq!(vertices.len(), 12);
			let u = |i: usize| vertices[i].uvq[0] / vertices[i].uvq[2];
			assert_eq!(u(2), u(6), "no texture between strips, mode {mode}");
			assert!((u(0) - u(2) - repeats / 3.0).abs() < 1e-5, "first strip, mode {mode}");
			assert!((u(6) - 2.0 * repeats / 3.0).abs() < 1e-5 && u(8) == 0.0, "second strip, mode {mode}");
		}
	}

	/// Trail.TextureMode.Static stays stamped in place when the preceding strip expires.
	#[test]
	fn interrupted_trail_keeps_its_static_texture() {
		let mut ribbon = interrupted();
		ribbon.texture_mode = 2;
		ribbon.texture_length = 3.0;
		let mut before = Vec::new();
		assert!(triangles(&ribbon, Vec3::Z * 20.0, &mut before).is_some());
		ribbon.points.drain(..2);
		ribbon.dropped_length = 2.0;
		let mut after = Vec::new();
		assert!(triangles(&ribbon, Vec3::Z * 20.0, &mut after).is_some());
		assert_eq!((before.len(), after.len()), (12, 6));
		for (old, new) in before[6..].iter().zip(after) {
			assert_eq!(old.uvq, new.uvq);
		}
	}

	/// Trail.FaceCamera turns each strip to the camera, including both ends at the break.
	#[test]
	fn interrupted_trail_faces_the_camera_on_each_strip() {
		let mut ribbon = interrupted();
		ribbon.face_camera = true;
		let mut vertices = Vec::new();
		assert!(triangles(&ribbon, Vec3::Z * 20.0, &mut vertices).is_some());
		assert_eq!(vertices.len(), 12);
		// Both strips run along X. Each pair of corners must stay across that axis.
		for (segment, (start, end)) in vertices.chunks_exact(6).zip([(0.0, 2.0), (2.0, 6.0)]) {
			for (vertex, x) in segment.iter().zip([start, start, end, start, end, end]) {
				assert!((vertex.position[0] - x).abs() < 1e-5, "{:?}", vertex.position);
			}
		}
	}

	/// WidthScale above 1 draws the attachments' own width (a client's trails at 1.5, 2 and 4 alike);
	/// a ramp past 1 holds full width from where it passes 1
	#[test]
	fn width_scale_never_widens_a_trail() {
		let point = |time: f32, x: f32| TrailPoint { time, position0: Vec3::new(x, 0.5, 0.0), position1: Vec3::new(x, -0.5, 0.0), starts_strip: time == 0.0 };
		let mut wide = trail(vec![point(0.0, 0.0), point(0.5, 4.0), point(1.0, 8.0)]);
		wide.width_scale = vec![(0.0, 4.0, 0.0), (1.0, 4.0, 0.0)];
		wide.lifetime = 2.0;
		let mut vertices = Vec::new();
		assert!(triangles(&wide, Vec3::new(0.0, 0.0, -20.0), &mut vertices).is_some());
		assert!(vertices.iter().all(|vertex| (vertex.position[1].abs() - 0.5).abs() < 1e-5));
		// 0 at the head to 4 at the end of life: the point 0.5 s old (life 0.25) is at full width, the
		// head at none
		let mut ramp = wide.clone();
		ramp.width_scale = vec![(0.0, 0.0, 0.0), (1.0, 4.0, 0.0)];
		vertices.clear();
		assert!(triangles(&ramp, Vec3::new(0.0, 0.0, -20.0), &mut vertices).is_some());
		let half_at = |x: f32| vertices.iter().filter(|vertex| (vertex.position[0] - x).abs() < 1e-4).map(|vertex| vertex.position[1].abs()).fold(0.0f32, f32::max);
		assert!(half_at(8.0) < 1e-5);
		assert!((half_at(4.0) - 0.5).abs() < 1e-5);
		assert!((half_at(0.0) - 0.5).abs() < 1e-5);
	}
}
