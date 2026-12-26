//! What the crate `render` has of `render::beams`, which itself is in `effects`

use super::*;
use crate::scene::Scene;
use glam::Vec3;
use std::collections::HashMap;
use std::sync::Arc;
use super::super::camera::Camera;
use super::super::resources::TextureUse;

impl super::super::Renderer {
	/// Each beam's texture bind group: white without a texture and where it cannot be loaded (a solid ribbon).
	pub(crate) fn beam_textures_with(&self, scene: &Scene, preloaded: &HashMap<String, Arc<super::super::resources::GpuTexture>>, missing: &mut Vec<String>) -> Vec<Option<Arc<wgpu::BindGroup>>> {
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
								if !error.is::<super::super::streaming::Pending>() {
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
	pub(crate) fn beam_geometry_fast(&self, scene: &Scene, indirect_scene: &super::super::indirect::IndirectScene, camera: &Camera, aspect: f32) -> ViewBeams {
		if scene.beams.is_empty() {
			return ViewBeams { buffer: None, draws: Vec::new(), lit: None };
		}
		let view_proj = camera.view_projection(aspect);
		let vp_bits: [u32; 16] = bytemuck::cast(view_proj.to_cols_array());
		let back = Vec3::from(camera.world.z_axis).normalize_or(Vec3::Z);
		let planes: [(Vec3, Vec3, f32); 6] = super::super::indirect::frustum_planes(view_proj).map(|p| {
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
