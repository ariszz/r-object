//! What the crate `render` has of `render::particles`, which itself is in `effects`

use super::*;
use crate::scene::particles::from_box;
use glam::Vec3;
use std::collections::HashMap;
use std::sync::Arc;
use super::super::resources::TextureUse;

impl super::super::Renderer {
	/// Each emitter's texture bind group and what of it loaded. One without a texture draws no particles, as
	/// Studio's (particle-orient-texture: TextureContent none or an empty URI, or the old Texture empty,
	/// in every Orientation, where r-object drew solid quads), nor one whose texture cannot be loaded
	/// (an attack run: an emitter whose flipbook the account may not download).
	/// `preloaded`: the colour textures loaded ahead (the particles' own, their details); `warps`: the warps, loaded as data.
	pub(crate) fn particle_groups_with(&self, scene: &Scene, preloaded: &HashMap<String, Arc<super::super::resources::GpuTexture>>, warps: &HashMap<String, Arc<super::super::resources::GpuTexture>>, missing: &mut Vec<String>) -> Vec<ParticleGroup> {
		type Texture = Arc<super::super::resources::GpuTexture>;
		// a texture (which says why it stands in, if it does), or why it is not drawn
		type Load = Result<Texture, String>;
		let reason = |load: &Load| match load {
			Ok(texture) => texture.stand_in.as_deref().map(str::to_string),
			Err(why) => Some(why.clone()),
		};
		// each texture loaded once and its failure or stand-in reported once, with the first emitter it is met on
		let mut loads: HashMap<LoadedAs, Load> = HashMap::new();
		let mut load = |loaded_as: LoadedAs, ahead: &HashMap<String, Texture>, emitter: &ParticleEmitter, not_drawn: &str| -> Load {
			loads
				.entry(loaded_as)
				.or_insert_with_key(|(usage, key)| {
					let loaded = match ahead.get(key) {
						Some(texture) => Ok(texture.clone()),
						None => self.effect_image(key, usage.unwrap_or(TextureUse::Color)),
					};
					if loaded.as_ref().is_err_and(|error| error.is::<super::super::streaming::Pending>()) {
						return Err(String::new());
					}
					let load: Load = loaded.map_err(|error| format!("{error:#} ({not_drawn} not drawn)"));
					missing.extend(reason(&load).map(|why| format!("{}: {why}", emitter.path)));
					load
				})
				.clone()
		};
		// the groups, by the emitter's texture, its detail's and its warp's
		type Key = (Option<String>, Option<String>, Option<String>);
		let mut cache: HashMap<Key, ParticleGroup> = HashMap::new();
		let layer_key = |emitter: &ParticleEmitter, detail: bool| {
			let (detail_texture, warp_texture) = emitter.layer_textures();
			Some((if detail { detail_texture } else { warp_texture }?).to_string())
		};
		let mut groups = Vec::with_capacity(scene.particles.len());
		for emitter in &scene.particles {
			let texture_key = emitter.texture.clone();
			// one drawn in place of another is drawn, and reported
			let texture = texture_key.clone().map(|key| ((None, key.clone()), load((None, key), preloaded, emitter, "its particles are")));
			let (detail_key, warp_key) = (layer_key(emitter, true), layer_key(emitter, false));
			let mut layer = |key: &Option<String>, usage: TextureUse| {
				let loaded_as = (Some(usage), key.clone()?);
				let ahead = if usage == TextureUse::Color { preloaded } else { warps };
				Some((loaded_as.clone(), load(loaded_as, ahead, emitter, "its layer is")))
			};
			let (detail, warp) = (layer(&detail_key, TextureUse::Color), layer(&warp_key, TextureUse::Data));
			let group = cache.entry((texture_key, detail_key, warp_key)).or_insert_with(|| {
				// a layer whose texture does not load draws as none (white for a detail its particles then leave out, a
				// flat warp)
				let view = |layer: &Option<(LoadedAs, Load)>, none: &wgpu::TextureView| match layer {
					Some((_, Ok(texture))) => texture.view(),
					_ => none.clone(),
				};
				let (detail_view, warp_view) = (view(&detail, &self.defaults.white.view), view(&warp, &self.defaults.normal.view));
				let texture_view = view(&texture, &self.defaults.white.view);
				let group = Arc::new(self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
					label: Some("particle texture"),
					layout: &self.particles.layout,
					entries: &[
						wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture_view) },
						wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.particles.sampler) },
						wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&detail_view) },
						wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&warp_view) },
						wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&self.particles.layer_sampler) },
					],
				}));
				let failed = |layer: &Option<(LoadedAs, Load)>| matches!(layer, Some((_, Err(_))));
				ParticleGroup {
					group,
					texture: matches!(texture, Some((_, Ok(_)))),
					texture_size: texture.as_ref().and_then(|(_, load)| load.as_ref().ok()).filter(|texture| texture.stand_in.is_none()).map(|texture| (texture.width, texture.height)),
					layers: LayersLoaded { detail: !failed(&detail), warp: !failed(&warp) },
					reasons: [&texture, &detail, &warp].into_iter().flatten().filter_map(|(loaded_as, load)| Some((loaded_as.clone(), reason(load)?))).collect(),
				}
			});
			groups.push(group.clone());
		}
		groups
	}

	/// The particles of every emitter (made ahead, a clip's frames on its producer's threads: `ahead`;
	/// else here) with their bind groups (`particle_groups_with`): none for an emitter whose texture did not
	/// load.
	pub(crate) fn prepare_particles(&self, scene: &Scene, groups: &[ParticleGroup], ahead: Option<Vec<Vec<Particle>>>, live_serial: bool) -> PreparedParticles {
		let particles: Vec<Vec<Particle>> = match ahead {
			Some(ahead) if ahead.len() == groups.len() => ahead.into_iter().zip(groups).map(|(particles, group)| if group.texture { particles } else { Vec::new() }).collect(),
			_ => {
				let simulated = |(emitter, group): (&ParticleEmitter, &ParticleGroup)| if group.texture { simulate(emitter) } else { Vec::new() };
				if live_serial || scene.live || scene.particles.len() < 8 || !crate::par::spread(scene.particles.len(), crate::par::CLIP_EMITTERS) {
					scene.particles.iter().zip(groups).map(simulated).collect()
				} else {
					use rayon::prelude::*;
					scene.particles.par_iter().zip(groups.par_iter()).map(simulated).collect()
				}
			}
		};
		let mut pre: Vec<Vec<PrecomputedParticle>> = Vec::with_capacity(particles.len());
		let mut drawn_count = 0usize;
		let summaries = scene
			.particles
			.iter()
			.zip(&particles)
			.map(|(emitter, list): (&ParticleEmitter, &Vec<Particle>)| {
				let (emitter_pre, summary, drawn) = precompute_emitter(emitter, list);
				drawn_count += drawn;
				pre.push(emitter_pre);
				summary
			})
			.collect();
		PreparedParticles { particles, pre, groups: groups.to_vec(), summaries, drawn_count }
	}

	/// The particles' quads seen from `camera` (a view of `aspect` width / height), the emitters making `rate`
	/// of what their Rate emits (the view's graphics quality). Particles that would cover more than
	/// [`MAX_OVERDRAW`] viewports are thinned evenly, noted in `missing`. Emitters whose box is off the view are left out
	/// whole; each particle's trigonometry, fade, stretch and velocity come from `prepare_particles`.
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn particle_geometry_fast(
		&self,
		scene: &Scene,
		prepared: &PreparedParticles,
		indirect_scene: &super::super::indirect::IndirectScene,
		camera: &Camera,
		aspect: f32,
		rate: f32,
		missing: &mut Vec<String>,
		lease: &super::super::reuse::Lease,
	) -> ViewParticles {
		if scene.particles.is_empty() {
			return ViewParticles { buffer: None, layer_buffer: None, draws: Vec::new(), lit: None };
		}
		let m = camera.world.matrix3;
		let (camera_right, camera_up, camera_back) = (Vec3::from(m.x_axis), Vec3::from(m.y_axis), Vec3::from(m.z_axis));
		let forward = -camera_back;
		let tan = (camera.fov.to_radians() * 0.5).tan();
		let aspect_safe = aspect.max(1e-3);
		let view_proj = camera.view_projection(aspect);
		let side_planes = super::super::indirect::frustum_planes(view_proj);

		// O(emitters) mathematically conservative upper bound on total viewport coverage + frustum cull.
		let mut upper_cov = 0.0f32;
		let mut visible: Vec<(usize, Vec3, f32)> = Vec::with_capacity(scene.particles.len().min(64));
		let mut est_particles = 0usize;
		for (index, emitter) in scene.particles.iter().enumerate() {
			let list = &prepared.particles[index];
			if list.is_empty() {
				continue;
			}
			let summary = &prepared.summaries[index];
			let Some((pmin, pmax)) = summary.pos_bounds else { continue };
			let follow_off = emitter.follow.filter(|_| emitter.births.is_none()).map_or(Vec3::ZERO, |f| f.offset(camera.eye, forward));
			let (pmin, pmax) = (pmin + follow_off, pmax + follow_off);
			let em_center = Vec3::from(emitter.cframe.translation) + follow_off;
			let rate_share = super::super::distance_lod(camera.distance(em_center)) * rate;
			if rate_share <= 0.0 && !summary.has_non_rate {
				continue;
			}
			let near_c = Vec3::new(
				if forward.x >= 0.0 { pmin.x } else { pmax.x },
				if forward.y >= 0.0 { pmin.y } else { pmax.y },
				if forward.z >= 0.0 { pmin.z } else { pmax.z },
			);
			let far_c = Vec3::new(
				if forward.x >= 0.0 { pmax.x } else { pmin.x },
				if forward.y >= 0.0 { pmax.y } else { pmin.y },
				if forward.z >= 0.0 { pmax.z } else { pmin.z },
			);
			let min_depth = (near_c - camera.eye).dot(forward);
			let max_depth = (far_c - camera.eye).dot(forward);

			if summary.max_size > 0.0 && max_depth > -2.0 * summary.max_size
				&& let Some(near) = coverage_depth(emitter, camera, min_depth, max_depth)
			{
				// A box crossing the eye can contain a visible square arbitrarily close to it.
				let per_p = if near > 0.0 {
					let height = near * tan;
					let ratio = summary.max_size / if offset_billboard(emitter) { height } else { height.max(1e-6) };
					(ratio * ratio / aspect_safe).min(1.0)
				} else {
					1.0
				};
				upper_cov += list.len() as f32 * per_p;
			}

			if max_depth <= 0.0 {
				continue;
			}
			let reach = Vec3::splat(summary.corner_reach);
			let (bmin, bmax) = (pmin - reach, pmax + reach);
			let mut outside = false;
			for p in &side_planes[0..4] {
				let corner = Vec3::new(if p[0] >= 0.0 { bmax.x } else { bmin.x }, if p[1] >= 0.0 { bmax.y } else { bmin.y }, if p[2] >= 0.0 { bmax.z } else { bmin.z });
				if p[0] * corner.x + p[1] * corner.y + p[2] * corner.z + p[3] < -1e-3 {
					outside = true;
					break;
				}
			}
			if !outside {
				// An arbitrarily large offset burst may clip in full. Grow retained scratch
				// for those quads only as they are written.
				if !offset_billboard(emitter) {
					est_particles += list.len();
				}
				visible.push((index, follow_off, rate_share));
			}
		}

		let keep = if upper_cov > MAX_OVERDRAW {
			let covered: f32 = scene
				.particles
				.iter()
				.zip(&prepared.particles)
				.map(|(emitter, list)| {
					let follow_off = emitter.follow.filter(|_| emitter.births.is_none()).map_or(Vec3::ZERO, |f| f.offset(camera.eye, forward));
					coverage_at(emitter, list, camera, aspect, rate, follow_off)
				})
				.sum();
			if covered > MAX_OVERDRAW {
				let k = MAX_OVERDRAW / covered;
				missing.push(format!("particles: they would cover the view {covered:.0} times over; drawing {:.1} % of each emitter's", k * 100.0));
				k
			} else {
				1.0
			}
		} else {
			1.0
		};

		if visible.is_empty() {
			return ViewParticles { buffer: None, layer_buffer: None, draws: Vec::new(), lit: None };
		}

		let mut draws: Vec<ParticleDraw> = Vec::with_capacity(visible.len());
		let mut lit_min = Vec3::splat(f32::INFINITY);
		let mut lit_max = Vec3::splat(f32::NEG_INFINITY);
		let mut any_lit = false;
		let need_keep_rng = keep < 1.0;
		let mut layer_vertices = Vec::new();

		let (_, buffer) = indirect_scene.build_particles(&self.gpu, |vertices| {
			vertices.reserve(est_particles * 4);
			for (index, follow_off, rate_share) in visible {
				let emitter = &scene.particles[index];
				let list = &prepared.particles[index];
				let summary = &prepared.summaries[index];
				let em_center = Vec3::from(emitter.cframe.translation) + follow_off;
				let light_influence = emitter.light_influence.clamp(0.0, 1.0);
				let light_emission = emitter.light_emission;
				let start = vertices.len() as u32;

				// Legacy mounted effects sort per-particle back to front, and an emitter's layers have vertices of their
				// own: use exact `quads_at` (non-indexed).
				let layer_start = layer_vertices.len() as u32;
				if (emitter.mount.is_some() && list.len() > 1) || emitter.layers.is_some() {
					let layers = emitter.layers.is_some().then_some((&mut layer_vertices, prepared.groups[index].layers));
					if let Some((em, moved_list)) = followed(emitter, list, camera) {
						quads_at(&em, &moved_list, camera, rate, keep, Some(&view_proj), true, vertices, layers);
					} else {
						quads_at(emitter, list, camera, rate, keep, Some(&view_proj), true, vertices, layers);
					}
					if vertices.len() as u32 > start {
						let slice = &vertices[start as usize..];
						let cross_fades = slice.iter().any(|v| v.params[3] != 0.0);
						let screen = clip_box(slice.iter().map(|v| Vec3::from(v.position)), &view_proj);
						if light_influence > 0.0 {
							for v in slice {
								let p = Vec3::from(v.position);
								lit_min = lit_min.min(p);
								lit_max = lit_max.max(p);
							}
							any_lit = true;
						}
						draws.push(ParticleDraw {
							emitter: index,
							vertices: start..vertices.len() as u32,
							indexed: false,
							base_vertex: 0,
							index_count: 0,
							cross_fades,
							layers: emitter.layers.is_some().then_some(layer_start),
							center: em_center,
							reach: from_box(summary.reach, camera.eye - em_center),
							adds: light_emission > 0.0,
							over: light_emission < 1.0,
							screen,
							indirect_slot: None,
							cap_slot: None,
						});
					}
					continue;
				}

				let pre_list = &prepared.pre[index];
				let grid = emitter.flipbook_grid();
				let params3 = [emitter.brightness.max(0.0) * PARTICLE_RADIANCE, light_influence, light_emission];
				let extra = [emitter.cap, emitter.white_share, emitter.alpha_ramp.1, emitter.alpha_ramp.0];
				let z_offset = emitter.z_offset;
				let orient = emitter.orientation;
				let spin_texture = emitter.spin_texture;
				let is_flat = matches!(orient, 2 | 3);
				let need_rate_rng = rate_share < 1.0;
				let use_indexed = list.len() <= MAX_PARTICLES;
				let mut cross_fades = false;
				let mut screen = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
				let mut screen_behind = false;
				let mut quad_count = 0u32;

				let em_m = emitter.cframe.matrix3;
				let (em_x, em_z, em_dir) = if orient == 3 {
					(
						Vec3::from(em_m.x_axis).normalize_or(Vec3::X),
						Vec3::from(em_m.z_axis).normalize_or(Vec3::Z),
						glam::Mat3::from(em_m) * NORMALS[emitter.emission_direction.min(5) as usize],
					)
				} else {
					(Vec3::X, Vec3::Z, Vec3::ZERO)
				};

				for (particle, pre) in list.iter().zip(pre_list) {
					let rate_val = if particle.rate && need_rate_rng { thinned(rate_share, draw(emitter, RATE_SEED, particle)) } else { 1.0 };
					let keep_val = if need_keep_rng { thinned(keep, draw(emitter, OVERDRAW_SEED, particle)) } else { 1.0 };
					let fade = pre.huge_fade * rate_val * keep_val;
					if particle.size <= 0.0 || particle.opacity <= 0.0 || fade <= 0.0 {
						continue;
					}
					let center = particle.position + follow_off;
					let size = particle.size;
					let depth = (center - camera.eye).dot(forward);
					if depth <= 0.0 {
						continue;
					}
					if is_flat && !pre.vel_ok {
						continue;
					}
					let velocity = pre.vel_norm;
					let (right, up) = match orient {
						1 => (Vec3::Y.cross(camera.eye - center).normalize_or(camera_right), Vec3::Y),
						2 => {
							let up = velocity.cross(camera_back);
							(velocity, if up.length_squared() > 1e-8 { up.normalize() } else { camera_right })
						}
						3 => {
							let residue = Vec3::Y - velocity * velocity.y;
							let residue = residue - velocity * velocity.dot(residue);
							let up = if residue.length_squared() > VERTICAL * VERTICAL {
								residue.normalize()
							} else {
								let emitted = em_dir.normalize_or(velocity);
								let across = |axis: Vec3| axis - velocity * velocity.dot(axis);
								let tilt = if across(em_z).length_squared() > 1e-6 {
									across(em_z)
								} else if emitted.dot(em_z) > 0.0 {
									across(-em_x)
								} else {
									continue;
								};
								(tilt * -emitted.y.signum()).normalize()
							};
							(velocity.cross(up), up)
						}
						_ => (camera_right, camera_up),
					};
					let (sin, cos) = (pre.sin_r, pre.cos_r);
					let (corners, _) = quad_corners(center, (right, up), size, pre.stretch, (sin, cos), spin_texture);

					// Single projection shared by off_view cull and clip_box!
					let clips = [
						view_proj * corners[0].extend(1.0),
						view_proj * corners[1].extend(1.0),
						view_proj * corners[2].extend(1.0),
						view_proj * corners[3].extend(1.0),
					];
					let mut all_px = true;
					let mut all_nx = true;
					let mut all_py = true;
					let mut all_ny = true;
					for clip in &clips {
						let eps = 1e-4 * (clip.x.abs() + clip.y.abs() + clip.w.abs()) + 1e-6;
						all_px &= clip.x - clip.w > eps;
						all_nx &= -clip.x - clip.w > eps;
						all_py &= clip.y - clip.w > eps;
						all_ny &= -clip.y - clip.w > eps;
					}
					if all_px || all_nx || all_py || all_ny {
						continue;
					}
					if depth_clipped(camera, emitter, Some(&view_proj), &corners) {
						continue;
					}

					if !screen_behind {
						for clip in &clips {
							if clip.w <= 1e-4 {
								screen_behind = true;
								break;
							}
							let nx = clip.x / clip.w;
							let ny = clip.y / clip.w;
							screen[0] = screen[0].min(nx);
							screen[1] = screen[1].min(ny);
							screen[2] = screen[2].max(nx);
							screen[3] = screen[3].max(ny);
						}
					}
					if light_influence > 0.0 {
						for c in &corners {
							lit_min = lit_min.min(*c);
							lit_max = lit_max.max(*c);
						}
						any_lit = true;
					}

					let soft_depth = if orient != 0 { FLAT_SOFT_DEPTH } else { size * SOFT_DEPTH };
					let (frame, next, blend) = particle.frames;
					cross_fades |= blend != 0.0;
					let (a, b) = (cell(frame, grid), cell(next, grid));
					let color = [particle.color.x, particle.color.y, particle.color.z, particle.opacity * fade];
					let params = [params3[0], params3[1], params3[2], blend];
					let mk = |position: Vec3, u: f32, v: f32| {
						let (u, v) = if spin_texture { (0.5 + (u - 0.5) * cos - (v - 0.5) * sin, 0.5 + (u - 0.5) * sin + (v - 0.5) * cos) } else { (u, v) };
						ParticleVertex {
							position: position.into(),
							uv: [a[0] + (a[2] - a[0]) * u, a[1] + (a[3] - a[1]) * v, b[0] + (b[2] - b[0]) * u, b[1] + (b[3] - b[1]) * v],
							color,
							soft_depth,
							params,
							extra,
							z_offset,
						}
					};
					let tl = mk(corners[0], 0.0, 0.0);
					let tr = mk(corners[1], 1.0, 0.0);
					let bl = mk(corners[2], 0.0, 1.0);
					let br = mk(corners[3], 1.0, 1.0);
					if use_indexed {
						vertices.extend_from_slice(&[tl, tr, bl, br]);
					} else {
						vertices.extend_from_slice(&[tl, bl, br, tl, br, tr]);
					}
					quad_count += 1;
				}

				if quad_count > 0 {
					draws.push(ParticleDraw {
						emitter: index,
						vertices: start..vertices.len() as u32,
						indexed: use_indexed,
						base_vertex: start as i32,
						index_count: quad_count * 6,
						cross_fades,
						layers: None,
						center: em_center,
						reach: from_box(summary.reach, camera.eye - em_center),
						adds: light_emission > 0.0,
						over: light_emission < 1.0,
						screen: if screen_behind { [-1.0, -1.0, 1.0, 1.0] } else { screen },
						indirect_slot: None,
						cap_slot: None,
					});
				}
			}
		});

		let lit = any_lit.then(|| {
			let margin = Vec3::splat(super::super::voxel_field::PARTICLE_READ);
			(lit_min - margin, lit_max + margin)
		});
		let layer_buffer = (!layer_vertices.is_empty()).then(|| lease.buffer("particle layers", wgpu::BufferUsages::VERTEX, bytemuck::cast_slice(&layer_vertices)));
		ViewParticles { buffer, layer_buffer, draws, lit }
	}

	/// Draws one emitter of `view` into the main pass, or a legacy effect's into its linear-light layer
	/// (the frame bind group is set).
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn draw_particles(
		&self,
		pass: &mut wgpu::RenderPass<'_>,
		view: &ViewParticles,
		draw: &ParticleDraw,
		prepared: &PreparedParticles,
		samples: u32,
		linear: bool,
		gated: Option<&super::super::indirect::GatedEffectsGpu>,
	) {
		let Some(buffer) = &view.buffer else {
			return;
		};
		pass.set_bind_group(1, prepared.groups[draw.emitter].group.as_ref(), &[]);
		if let (Some(layer_start), Some(layer_buffer), false) = (draw.layers, &view.layer_buffer, linear) {
			// both buffers from the emitter's first vertex, drawn from 0 (its gate counts from 0 too)
			let stride = |size: usize, start: u32| start as u64 * size as u64;
			pass.set_pipeline(self.particles.pipeline(samples, draw.cross_fades, true));
			pass.set_vertex_buffer(0, buffer.slice(stride(std::mem::size_of::<ParticleVertex>(), draw.vertices.start)..));
			pass.set_vertex_buffer(1, layer_buffer.slice(stride(std::mem::size_of::<LayerVertex>(), layer_start)..));
			match (gated, draw.indirect_slot) {
				(Some(g), Some(slot)) => pass.draw_indirect(&g.draw_indirect, slot as u64 * super::super::indirect::GATE_STRIDE),
				_ => pass.draw(0..draw.vertices.len() as u32, 0..1),
			}
			return;
		}
		pass.set_pipeline(if linear { self.particles.linear(samples, draw.cross_fades) } else { self.particles.pipeline(samples, draw.cross_fades, false) });
		pass.set_vertex_buffer(0, buffer.slice(..));
		if draw.indexed {
			pass.set_index_buffer(self.particles.quad_ib().slice(..), wgpu::IndexFormat::Uint32);
			if let (Some(g), Some(slot)) = (gated, draw.indirect_slot) {
				pass.draw_indexed_indirect(&g.draw_indirect, slot as u64 * super::super::indirect::GATE_STRIDE);
			} else {
				pass.draw_indexed(0..draw.index_count, draw.base_vertex, 0..1);
			}
		} else if let (Some(g), Some(slot)) = (gated, draw.indirect_slot) {
			pass.draw_indirect(&g.draw_indirect, slot as u64 * super::super::indirect::GATE_STRIDE);
		} else {
			pass.draw(draw.vertices.clone(), 0..1);
		}
	}
}
