//! What the crate `render` has of `render::kept_shadows`, which itself is in `effects`

use super::*;
use glam::Mat4;

impl super::super::Renderer {
	/// [`super::Renderer::render_light_shadow_maps`] for a live view whose lights keep their static casters apart
	/// ([`SplitLight`]): each light drawn whole where nothing of it is kept, else only its faces' changed texels, then the
	/// moments those reach.
	#[allow(clippy::too_many_arguments)]
	pub(crate) fn render_split_light_shadows(
		&self,
		prepared: &super::super::Prepared,
		lights: &[ShadowLight],
		size: u32,
		groups: &super::super::residency::ViewGroups,
		lease: &super::super::reuse::Lease,
		profile: &super::super::profile::Profile,
		encoder: &mut wgpu::CommandEncoder,
		frame: &Frame<'_>,
	) -> wgpu::TextureView {
		let device = &self.gpu.device;
		let geometry = prepared.casters();
		let matrices: Vec<Mat4> = lights.iter().flat_map(super::super::light_shadow_matrices_at).collect();
		let read: Vec<Mat4> = lights.iter().flat_map(super::super::light_shadow_matrices_read).collect();
		// (as render_light_shadow_maps lays them out)
		let most = device.limits().max_texture_array_layers / 6 * 6;
		let layers = (6 * lights.len().next_power_of_two() as u32).min(most);
		let point_shape = (super::super::point_moment_layers(lights), super::super::point_shadow_side(lights.len()));
		let mut using = frame.split_lights(device, lights, size, layers, point_shape, super::super::SHADOW_FORMAT);
		let array = |texture: &wgpu::Texture, label: &str| texture.create_view(&wgpu::TextureViewDescriptor { label: Some(label), dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
		let layer_view = |texture: &wgpu::Texture, layer: u32| {
			texture.create_view(&wgpu::TextureViewDescriptor { label: Some("light shadow face"), dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: layer, array_layer_count: Some(1), ..Default::default() })
		};
		let depth_array = array(&using.depth, "light shadow maps");
		let statics_array = array(&using.statics, "static light shadows");
		let restore_buffer = lease.buffer("kept light depth", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&<super::super::SunBlurUniform as bytemuck::Zeroable>::zeroed()));
		let restore_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("kept light depth"),
			layout: &self.pipelines.depth_layers_layout,
			entries: &[wgpu::BindGroupEntry { binding: 0, resource: restore_buffer.as_entire_binding() }, wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&statics_array) }],
		});
		let [restore, clear] = self.pipelines.kept_light_depth(device);
		let no_lights = self.no_light_bindings(prepared);
		let cone = super::super::light_face_cone();
		let (ages, fresh) = frame.changes();
		let mut drawn = vec![false; lights.len() * 6];
		let mut moments = vec![FaceMoments::Kept; lights.len() * 6];
		let mut done = Vec::with_capacity(lights.len());
		// the lights drawn whole, the faces drawn again in part, the draws
		let mut counts = [0usize; 5];
		for (light_index, (shadow, face_matrices)) in lights.iter().zip(matrices.chunks(6)).enumerate() {
			let (origin, reach, aimed) = (shadow.origin, shadow.reach, shadow.aim.w > 0.0);
			// an aimed light's one face (the shader reads no other)
			let face_count = if aimed { 1 } else { 6 };
			let read = &read[light_index * 6..light_index * 6 + face_count];
			let frustums: Vec<culling::Frustum> = read.iter().map(|matrix| culling::Frustum::new(*matrix)).collect();
			let farthest = read.iter().map(|matrix| farthest_kept(matrix, origin)).fold(0.0f32, f32::max);
			let farthest_sq = (farthest as f64) * (farthest as f64);
			// a caster of the light's faces as render_light_shadow_maps takes them, with the texels it can cover in each
			let face_of = |draw_idx: usize, draw: &DrawItem| -> Option<[Option<Rect>; 6]> {
				if !draw.shadows_light(origin, reach) {
					return None;
				}
				// one whose triangles all lie past the farthest any face keeps (a shell round the light) draws nothing
				// there: whatever it does it changes no texel
				let (middle, radius) = draw.hollow;
				if radius > 0.0 && middle.distance(origin) + farthest < radius {
					return None;
				}
				let mut face_active = [false; 6];
				let mut any_active = false;
				for (face, frustum) in frustums.iter().enumerate() {
					if draw.in_frustum(frustum) && super::super::light_face_holds(origin, aimed, super::super::LIGHT_FACE_AXES[face], cone, draw) {
						face_active[face] = true;
						any_active = true;
					}
				}
				if !any_active {
					return None;
				}
				// for large meshes or meshes enclosing the light, refine per spatial triangle cluster so distant shells,
				// off-center domes, or rings drop out cleanly and partial overlaps bound only the nearby triangles
				if !draw.mesh.shadow_clusters.is_empty()
					&& draw.bounded()
					&& draw.mesh.bind.is_none()
					&& (draw.drawn_bounds.contains(origin) || draw.bound.1 > reach * 0.5)
					&& let Some(world) = draw_world(geometry, draw_idx, draw)
				{
					let mut rects = [None; 6];
					let mut any = false;
					for &(cmin, cmax) in draw.mesh.shadow_clusters.iter() {
						let cb = culling::OrientedBounds::new((cmin, cmax), world);
						if (cb.distance_squared_to(origin) as f64) > farthest_sq {
							continue;
						}
						for (face, frustum) in frustums.iter().enumerate() {
							if !face_active[face] || !frustum.intersects_oriented(cb) {
								continue;
							}
							let rect = Rect::within(cb.corners(), &face_matrices[face], size, shadow.near);
							if !rect.is_empty() {
								rects[face] = Some(rects[face].map_or(rect, |prev: Rect| prev.union(rect)));
								any = true;
							}
						}
					}
					return any.then_some(rects);
				}
				let mut rects = [None; 6];
				for face in 0..frustums.len() {
					if face_active[face] {
						rects[face] = Some(Rect::of(draw, &face_matrices[face], size, shadow.near));
					}
				}
				Some(rects)
			};
			let (light, changes) = match using.held[light_index].take() {
				Some(mut held) => {
					let changes = held.update(fresh, &geometry.draw_parts, ages, geometry, face_of);
					(held, Some(changes))
				}
				None => {
					counts[0] += 1;
					let mut faces: [Face; 6] = Default::default();
					for (index, draw) in geometry.draws.iter().enumerate() {
						let Some(rects) = face_of(index, draw) else { continue };
						let settled = ages[geometry.draw_parts[index] as usize] >= STATIC_AFTER;
						for (face, rect) in rects.iter().enumerate() {
							if let Some(rect) = rect {
								let member = Member { draw: index as u32, rect: *rect };
								if settled {
									faces[face].statics.push(member);
								} else {
									faces[face].dynamics.push(member);
								}
							}
						}
					}
					(SplitLight::new(shadow, faces, geometry.draws.len(), geometry), None)
				}
			};
			// the bind group a face's casters draw with: its projection about the light's origin, as mesh.wgsl
			// vs_point_shadow draws them, and a SurfaceLight's plane behind which nothing casts
			let origin_matrices = super::super::light_shadow_matrices_about(shadow);
			let face_group = |face: usize| {
				let mut uniform = self.frame_uniform(None, 1, 1, 0);
				uniform.shadow_view_proj = origin_matrices[face].to_cols_array_2d();
				uniform.camera_position = [origin.x, origin.y, origin.z, 1.0];
				uniform.sun_direction = shadow.clip_plane().into();
				let buffer = lease.buffer("light shadow frame", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&uniform));
				self.frame_bind_group(prepared, &buffer, &no_lights, self.plain_frame_views())
			};
			for face in 0..face_count {
				let layer = (light_index * 6 + face) as u32;
				let held = &light.faces[face];
				drawn[layer as usize] = held.drawn();
				let change = changes.as_ref().map(|changes| &changes[face]);
				// a face that holds no caster takes the empty moments, its depth not drawn
				if !held.drawn() {
					if change.is_none_or(|change| change.became_empty) {
						moments[layer as usize] = FaceMoments::Whole;
					}
					continue;
				}
				match change {
					// drawn whole: the static casters' depth, the face's from it and the dynamic casters over it
					None => {
						let group = face_group(face);
						self.split_pass(encoder, &layer_view(&using.statics, layer), wgpu::LoadOp::Clear(1.0), profile, |pass| {
							counts[2] += self.draw_split_casters(pass, geometry, held.statics.iter().map(|member| member.draw), groups, &group);
						});
						if !held.statics.is_empty() {
							let origin = wgpu::Origin3d { x: 0, y: 0, z: layer };
							encoder.copy_texture_to_texture(
								wgpu::TexelCopyTextureInfo { texture: &using.statics, mip_level: 0, origin, aspect: wgpu::TextureAspect::DepthOnly },
								wgpu::TexelCopyTextureInfo { texture: &using.depth, mip_level: 0, origin, aspect: wgpu::TextureAspect::DepthOnly },
								wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
							);
						}
						if held.statics.is_empty() || !held.dynamics.is_empty() {
							let load = if held.statics.is_empty() { wgpu::LoadOp::Clear(1.0) } else { wgpu::LoadOp::Load };
							self.split_pass(encoder, &layer_view(&using.depth, layer), load, profile, |pass| {
								counts[2] += self.draw_split_casters(pass, geometry, sorted(&held.dynamics), groups, &group);
							});
						}
						moments[layer as usize] = FaceMoments::Whole;
					}
					// a face that held no caster: drawn anew (it holds no static caster yet)
					Some(change) if change.became_drawn => {
						counts[1] += 1;
						let group = face_group(face);
						self.split_pass(encoder, &layer_view(&using.statics, layer), wgpu::LoadOp::Clear(1.0), profile, |pass| {
							counts[2] += self.draw_split_casters(pass, geometry, held.statics.iter().map(|member| member.draw), groups, &group);
						});
						self.split_pass(encoder, &layer_view(&using.depth, layer), wgpu::LoadOp::Load, profile, |pass| {
							// (the face's depth put back from the static casters' whole: nothing kept is there)
							pass.set_pipeline(restore);
							pass.set_bind_group(0, &restore_group, &[]);
							pass.draw(0..3, layer..layer + 1);
							counts[2] += self.draw_split_casters(pass, geometry, sorted(&held.dynamics), groups, &group);
						});
						moments[layer as usize] = FaceMoments::Whole;
					}
					Some(change) => {
						if change.statics.is_empty() && change.promoted.is_empty() && change.dynamics.is_empty() {
							continue;
						}
						counts[1] += 1;
						let group = face_group(face);
						if !change.statics.is_empty() || !change.promoted.is_empty() {
							self.split_pass(encoder, &layer_view(&using.statics, layer), wgpu::LoadOp::Load, profile, |pass| {
								// a static caster that changed: its texels cleared and the static casters there drawn again
								if !change.statics.is_empty() {
									let Rect { x0, y0, x1, y1 } = change.statics;
									pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
									pass.set_pipeline(clear);
									pass.draw(0..3, layer..layer + 1);
									let there = held.statics.iter().filter(|member| member.rect.overlaps(&change.statics)).map(|member| member.draw);
									counts[2] += self.draw_split_casters(pass, geometry, there, groups, &group);
									pass.set_scissor_rect(0, 0, size, size);
								}
								// casters that settled, drawn into it whole (the face's depth holds them already)
								let mut promoted = change.promoted.clone();
								promoted.sort_unstable();
								counts[2] += self.draw_split_casters(pass, geometry, promoted.into_iter(), groups, &group);
							});
						}
						if !change.dynamics.is_empty() {
							// each changed rectangle put back and its dynamic casters drawn over it there: a texel the
							// last rectangle holding it put back has every caster that can cover it drawn there after
							self.split_pass(encoder, &layer_view(&using.depth, layer), wgpu::LoadOp::Load, profile, |pass| {
								for rect in change.dynamics.iter() {
									let Rect { x0, y0, x1, y1 } = *rect;
									pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
									pass.set_pipeline(restore);
									pass.set_bind_group(0, &restore_group, &[]);
									pass.draw(0..3, layer..layer + 1);
									let mut there: Vec<u32> = held.dynamics.iter().filter(|member| member.rect.overlaps(rect)).map(|member| member.draw).collect();
									there.sort_unstable();
									counts[2] += self.draw_split_casters(pass, geometry, there.into_iter(), groups, &group);
								}
							});
							counts[3] += change.dynamics.area() as usize;
							counts[4] += (size * size) as usize;
							moments[layer as usize] = FaceMoments::Texels(change.dynamics);
						}
					}
				}
			}
			done.push(light);
		}
		let (point_view, _, _) = self.point_light_moments(lights, &drawn, &depth_array, size, false, lease, profile, encoder, Some((&vec![true; lights.len()], &mut using.points)), Some(&moments));
		frame.drew_shadows(counts[2]);
		frame.split_done(using, done, counts);
		point_view
	}

	/// A depth pass into one face's layer `view` (`load`: kept or cleared), its draws `draw`'s.
	fn split_pass(&self, encoder: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, load: wgpu::LoadOp<f32>, profile: &super::super::profile::Profile, draw: impl FnOnce(&mut wgpu::RenderPass<'_>)) {
		let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("light shadow"),
			color_attachments: &[],
			depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view, depth_ops: Some(wgpu::Operations { load, store: wgpu::StoreOp::Store }), stencil_ops: None }),
			timestamp_writes: profile.pass("light shadow"),
			occlusion_query_set: None,
		});
		draw(&mut pass);
	}

	/// The casters `draws` (by draw, in order) into a face with its bind group `group`, through the pipelines
	/// render_light_shadow_maps draws them with; returns how many.
	fn draw_split_casters(&self, pass: &mut wgpu::RenderPass<'_>, geometry: &PreparedGeometry, draws: impl Iterator<Item = u32>, groups: &super::super::residency::ViewGroups, group: &wgpu::BindGroup) -> usize {
		let mut sides: [Vec<&DrawItem>; 2] = [Vec::new(), Vec::new()];
		let mut cut: [Vec<(&DrawItem, wgpu::BindGroup)>; 2] = [Vec::new(), Vec::new()];
		let mut decals: Vec<&DrawItem> = Vec::new();
		for index in draws {
			let draw = &geometry.draws[index as usize];
			if draw.decal {
				decals.push(draw);
			} else if draw.shadow_cutout {
				cut[draw.double_sided as usize].push((draw, groups.get(&draw.material).cloned().unwrap_or_else(|| self.material_group(&draw.material))));
			} else {
				sides[draw.double_sided as usize].push(draw);
			}
		}
		let count = sides.iter().map(Vec::len).sum::<usize>() + cut.iter().map(Vec::len).sum::<usize>() + decals.len();
		if count == 0 {
			return 0;
		}
		let pipelines = self.pipelines.point_shadow(&self.gpu.device);
		for (double_sided, sided) in sides.iter().enumerate() {
			if sided.is_empty() {
				continue;
			}
			pass.set_pipeline(&pipelines[double_sided]);
			pass.set_bind_group(0, group, &[]);
			let mut runs = super::super::runs::Runs::new(1);
			for draw in sided {
				runs.draw(pass, &draw.mesh.vertex_buffer, &draw.mesh.index_buffer, draw.indices.clone(), draw.instance, None);
			}
			runs.finish(pass);
		}
		for (double_sided, list) in cut.iter().enumerate() {
			if list.is_empty() {
				continue;
			}
			pass.set_pipeline(&pipelines[2 + double_sided]);
			pass.set_bind_group(0, group, &[]);
			let mut runs = super::super::runs::Runs::new(1);
			for (draw, material) in list {
				runs.draw(pass, &draw.mesh.vertex_buffer, &draw.mesh.index_buffer, draw.indices.clone(), draw.instance, Some(material));
			}
			runs.finish(pass);
		}
		if !decals.is_empty() {
			pass.set_bind_group(0, group, &[]);
			self.draw_decal_shadows(pass, groups, decals.into_iter(), super::super::pipelines::DecalShadowPass::Light);
		}
		count
	}
}
