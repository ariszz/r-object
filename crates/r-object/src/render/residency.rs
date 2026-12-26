//! Texture residency: a material map kept on disk (render::texture_files) goes to the GPU from the
//! finest level a render's views sample, not whole. Before the views draw, a pass of their own draws
//! every surface each view draws (mesh.wgsl `fs_residency`), rasterised as the view's passes that read
//! material maps rasterise them: the main pass's size and samples and, for the parts that write depth
//! by their texels' alpha, the scene depth's single sample and the ambient occlusion's prepass. Each
//! fragment records, per map, the finest whole level the map is read at there; the map then goes up
//! from [`MARGIN`] levels finer than the finest any fragment picked (Vulkan lets the GPU's
//! anisotropic footprint, its axes measured roughly and their ratio rounded up, sample up to 1.5
//! levels finer than the LOD the gradients give). A texture held from level b samples as the full
//! texture does at every level from b on: its sizes halve evenly down to b
//! (`texture_files::max_base`) and the shader picks levels by the full size (mesh.wgsl
//! MaterialInfo). A map no fragment samples goes up from its coarsest allowed level. A map's GPU copy
//! only gains levels: a render that needs more than an earlier one reads the rest, and what was read
//! stays for every later render the texture cache keeps it for.
//!
//! A large place seen whole (1920 x 1080, iso) samples 100 MB of its 1,317 maps' 1.46 GB: peak commit
//! 3.7-3.8 GB -> 1.6 GB, the job 811-927 -> 513-601 ms; a 30-frame orbit of it 4.1 -> 2.05 GB. Views from inside a map sample nearly all of theirs
//! (a map's 32 gameplay views: 181 of 197 MB), where the feedback's wait for the GPU costs
//! more than it saves: an estimate as the parts are prepared ([`worth_feedback`]) sends their maps
//! up whole then, and a feedback that finds less than [`FEEDBACK_FROM`] bytes to save reads them
//! whole too (notes/render.md "Texture residency").

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Result, anyhow};

use super::camera::Camera;
use super::pipelines::DEPTH_FORMAT;
use super::resources::GpuTexture;
use super::{DrawItem, MaterialBinding, Prepared, Renderer, ViewRequest};
use crate::scene::Scene;

#[doc(hidden)]
pub use r_object_draw::render::residency::in_draw;
#[doc(hidden)]
pub use r_object_effects::render::residency::in_effects;
pub(crate) use in_effects::{
    ClipResidency, FEEDBACK_FROM, MARGIN, Raster, Report, ViewGroups, ViewPlan, worth_feedback,
};
use in_effects::{PlannedBases, UNREAD, WholeCache, enabled};

impl Renderer {
	/// How `request` draws `prepared` (as render_view does: its camera, frustum, size and samples).
	#[doc(hidden)]
	pub fn residency_plan<'a>(&self, scene: &Scene, prepared: &'a Prepared, request: &ViewRequest) -> ViewPlan<'a> {
		let supersample = request.supersample.clamp(1, 4);
		let samples = super::view_samples(request, self.two_samples);
		let (width, height) = (request.width.max(1), request.height.max(1));
		let render = (width * supersample, height * supersample);
		let camera = request.camera.place(prepared.bounds, width, height);
		let frustum = super::culling::Frustum::new(camera.view_projection(width as f32 / height as f32));
		// The draws still have their full-detail ranges here. A lower level can bring a
		// material (including a decal's) into view or into another sun cascade.
		let levels = camera.pull == 0.0 && (request.lod.is_some() || request.quality.is_some());
		let planned = prepared.draws.iter().enumerate().map(|(index, draw)| {
			let bounds = if levels { super::levels::clip_bounds(scene, prepared, index) } else { draw.drawn_bounds };
			(draw, bounds)
		});
		let draws: Vec<&DrawItem> = planned.clone().filter_map(|(draw, bounds)| {
			(draw.in_frustum(&frustum) || (levels && draw.mesh.lod_bounds.is_some() && frustum.intersects(bounds))).then_some(draw)
		}).collect();
		let mut rasters = Vec::new();
		// multisampled, the parts drawn by their texels' alpha also go into the single-sampled scene
		// depth and the occlusion's prepass
		let by_texels: Vec<&DrawItem> = draws.iter().copied().filter(|draw| draw.write_depth).collect();
		if samples > 1 && !by_texels.is_empty() {
			if super::ambient_occlusion_enabled() && super::view_quality(request, &scene.environment).ambient_occlusion && scene.environment.viewport.is_none() {
				let ((width, height), samples) = super::ao::AoTargets::size(render.0, render.1, self.mobile_fast);
				rasters.push(Raster { width, height, samples, draws: by_texels.iter().copied().filter(|draw| !draw.highlight_only).collect() });
			}
			rasters.push(Raster { width: render.0, height: render.1, samples: 1, draws: by_texels });
		}
		rasters.push(Raster { width: render.0, height: render.1, samples, draws });
		let shadows = self.shadow_texels(scene, prepared, &camera, width as f32 / height as f32, &super::view_quality(request, &scene.environment), planned.map(|(_, bounds)| bounds));
		ViewPlan { camera, render, rasters, shadows }
	}

	/// The parts whose colour map's alpha cuts their shadow (`DrawItem::shadow_cutout`) that a shadow map
	/// of a view from `camera` may draw, each with the finest texel (studs) one draws it at: the finest
	/// of the sun's cascades reaching it, a shadowed light's face at its near side. Their colour maps are
	/// read for those maps whether the view shows them or not, from the level those texels pick (a
	/// part out of view still shadows what it does).
	fn shadow_texels<'a>(&self, scene: &Scene, prepared: &'a Prepared, camera: &Camera, aspect: f32, quality: &crate::quality::Quality, receivers: impl Iterator<Item = super::culling::Bounds> + Clone) -> Vec<(&'a DrawItem, f32)> {
		// (decals among them: those that cast the sun's shadow on a part that casts none itself, DrawItem::decal)
		let cutouts: Vec<&DrawItem> = prepared.casters().draws.iter().filter(|draw| draw.shadow_cutout).collect();
		if cutouts.is_empty() {
			return Vec::new();
		}
		let sun = prepared.sun_direction;
		let cascades = super::view_sun_cascades(camera, aspect, prepared, &scene.environment, quality, receivers, self.gpu.device.limits().max_texture_dimension_2d);
		let lights: Vec<super::ShadowLight> = prepared.lights.iter().filter(|light| light.shadow[1] > 0.0).map(super::shadow_light).collect();
		let mut texels = Vec::new();
		for draw in cutouts {
			let mut texel = f32::INFINITY;
			if draw.casts_shadow {
				for cascade in cascades.iter().filter(|cascade| cascade.reaches(draw, sun)) {
					texel = texel.min(cascade.texel());
				}
			}
			if draw.casts_light_shadow {
				let (center, radius) = draw.shadow_bound();
				for light in &lights {
					let distance = center.distance(light.origin);
					if distance <= light.reach + radius * 2.0 {
						texel = texel.min((distance - radius).max(radius).max(light.near) * light.texel());
					}
				}
			}
			if texel.is_finite() {
				texels.push((draw, texel));
			}
		}
		texels
	}

	/// Computes the materials drawn by `plans` and the `(map, base)` levels that need reading
	/// (running `fs_residency` feedback when enough bytes can be saved).
	fn plan_bases<'a>(
		&self,
		prepared: &'a Prepared,
		plans: &[ViewPlan<'a>],
		report: &mut Report,
		clip: Option<(&ClipResidency, bool)>,
		whole: bool,
	) -> Result<PlannedBases<'a>> {
		let mut materials: Vec<&MaterialBinding> = Vec::new();
		let mut seen = std::collections::HashSet::new();
		for draw in plans.iter().flat_map(|plan| plan.rasters.iter().flat_map(|raster| &raster.draws)) {
			if seen.insert(Arc::as_ptr(&draw.material) as usize) {
				materials.push(&draw.material);
			}
		}
		let viewed = materials.len();
		// the colour maps the shadow maps cut casters by: from the level their texels pick, [`MARGIN`]
		// levels finer (a map spread once across the part's sphere, as `worth_feedback` takes it); a
		// caster the views do not draw binds its other maps' fallbacks
		let mut shadow_bases: HashMap<u32, u32> = HashMap::new();
		let mut shadow_maps: Vec<&Arc<GpuTexture>> = Vec::new();
		for &(draw, texel) in plans.iter().flat_map(|plan| &plan.shadows) {
			let Some(map) = draw.material.maps[0].as_ref().filter(|map| map.id != 0) else { continue };
			let texels = map.width.max(map.height) as f32 * texel / (2.0 * draw.shadow_bound().1).max(1e-3);
			let level = if texels > 1.0 { texels.log2().floor() as u32 } else { 0 };
			let base = level.saturating_sub(MARGIN).min(map.max_base());
			let entry = shadow_bases.entry(map.id).or_insert_with(|| {
				shadow_maps.push(map);
				u32::MAX
			});
			*entry = (*entry).min(base);
			if seen.insert(Arc::as_ptr(&draw.material) as usize) {
				materials.push(&draw.material);
			}
		}
		// each map that may still read levels once: held from past its finest, or not yet; the views'
		// maps, then the colour maps the shadows read
		let mut maps: Vec<&Arc<GpuTexture>> = Vec::new();
		let mut ids = std::collections::HashSet::new();
		let mut slots = 0;
		for map in materials[..viewed].iter().flat_map(|material| material.maps.iter().flatten()).filter(|map| map.id != 0 && !shadow_bases.contains_key(&map.id)).chain(shadow_maps) {
			slots = slots.max(map.id + 1);
			if map.held().is_none_or(|held| held.base > 0) && ids.insert(map.id) {
				maps.push(map);
			}
		}
		let mut wanted = Vec::new();
		if !maps.is_empty() {
			// the maps a view's own passes sample
			let sampled: std::collections::HashSet<u32> = plans.iter().flat_map(|plan| plan.rasters.iter().flat_map(|raster| &raster.draws)).flat_map(|draw| draw.material.maps.iter().flatten()).map(|map| map.id).collect();
			// at most the shadows' level of a map they cut casters by
			let with_shadow = |map: &Arc<GpuTexture>, base: u32| shadow_bases.get(&map.id).map_or(base, |&shadow| base.min(shadow));
			// where the views' maps go up whole: a map only the shadows read still from their level (unless
			// residency is off)
			let whole_but_shadows = |maps: &[&Arc<GpuTexture>]| -> Vec<u32> { maps.iter().map(|map| if enabled() && !sampled.contains(&map.id) { with_shadow(map, map.max_base()) } else { 0 }).collect() };
			let from = self.residency_from.load(std::sync::atomic::Ordering::Relaxed);
			let open: u64 = maps.iter().map(|map| map.full_bytes.saturating_sub(map.bytes())).sum();
			// a clip's frame under the view of an earlier one's feedback: the parts it saw need nothing more
			// (ClipResidency), the others' maps go up whole
			let unseen = clip.filter(|_| enabled() && !whole && open >= from).and_then(|(clip, _)| clip.unseen_maps(prepared, plans));
			let bases: Vec<u32> = if let Some(unseen) = unseen {
				// a map only the shadows read: from their level
				maps.iter().map(|map| if unseen.contains(&map.id) { 0 } else { with_shadow(map, map.held().map_or(if sampled.contains(&map.id) { 0 } else { map.max_base() }, |held| held.base)) }).collect()
			} else if enabled() && !whole && open >= from {
				let start = Instant::now();
				let codes = self.residency_feedback(prepared, plans, slots)?;
				report.feedback_ms += start.elapsed().as_secs_f64() * 1000.0;
				if let Some((clip, keep)) = clip {
					clip.saw(prepared, plans, keep);
				}
				let bases: Vec<u32> = maps
					.iter()
					.map(|map| match codes.get(map.id as usize).copied().unwrap_or(0) {
						// sampled by no fragment: from its coarsest
						0 => with_shadow(map, map.max_base()),
						code => with_shadow(map, (32 - code).saturating_sub(MARGIN).min(map.max_base())),
					})
					.collect();
				// what the levels from those leave out, about (a level a quarter of the one before)
				let saved: u64 = maps.iter().zip(&bases).map(|(map, &base)| map.full_bytes - (map.full_bytes >> (2 * base.min(16)))).sum();
				// little to save: whole, at once (read a second time later, a map's finer levels took GPU
				// memory blocks of their own, which stay: a map's frames, 64 MB more)
				if saved < from { whole_but_shadows(&maps) } else { bases }
			} else {
				whole_but_shadows(&maps)
			};
			wanted = maps.into_iter().zip(bases).filter(|(map, base)| map.held().is_none_or(|held| held.base > *base)).collect();
		}
		Ok((materials, wanted))
	}

	/// The bind groups of the materials `plans` draw, their maps' levels read first: from [`MARGIN`]
	/// levels finer than the finest any fragment of the views picks, or whole where that would save
	/// little.
	#[doc(hidden)]
	pub fn view_groups(&self, prepared: &Prepared, plans: &[ViewPlan], report: &mut Report, clip: Option<(&ClipResidency, bool)>, whole: bool, degrade: bool) -> Result<ViewGroups> {
		let start = Instant::now();
		let (materials, wanted) = self.plan_bases(prepared, plans, report, clip, whole)?;
		if !wanted.is_empty() {
			// (left short, the next frame's feedback asks for them again)
			self.read_levels(&wanted, report, degrade)?;
		}
		let groups = materials.into_iter().map(|material| (std::ptr::from_ref(material) as usize, self.material_group(material))).collect();
		report.ms += start.elapsed().as_secs_f64() * 1000.0;
		Ok(ViewGroups { groups: Arc::new(groups) })
	}

	/// Fast path for live views (`whole == true`) keeping a `ClipResidency`: checks only parts whose
	/// `PreparedPart::id` changed, loads any unloaded maps to base 0, and reuses the cached `ViewGroups`
	/// with zero per-frame frustum cull or HashMap rebuild when steady-state materials are unchanged.
	pub(super) fn view_groups_whole(&self, prepared: &Prepared, clip: &ClipResidency, report: &mut Report, degrade: bool) -> Result<ViewGroups> {
		let start = Instant::now();
		let mut cache = clip.whole.lock();
		if let Some(whole) = cache.as_mut()
			&& whole.part_ids.len() == prepared.parts.len()
		{
			let mut changed_materials: Vec<&Arc<MaterialBinding>> = Vec::new();
			let mut changed_parts: Vec<usize> = Vec::new();
			let mut seen = std::collections::HashSet::new();
			for (i, part) in prepared.parts.iter().enumerate() {
				if whole.part_ids[i] != part.id {
					whole.part_ids[i] = part.id;
					changed_parts.push(i);
					for draw in &part.draws {
						let ptr = Arc::as_ptr(&draw.material) as usize;
						if seen.insert(ptr) {
							let cached_ok = whole.guards.get(&ptr).is_some_and(|w| w.strong_count() > 0)
								&& draw.material.maps.iter().flatten().all(|m| m.id == 0 || m.held().is_some_and(|h| h.base == 0));
							if !cached_ok {
								changed_materials.push(&draw.material);
							}
						}
					}
				}
			}
			if changed_materials.is_empty() {
				report.ms += start.elapsed().as_secs_f64() * 1000.0;
				return Ok(ViewGroups { groups: whole.groups.clone() });
			}
			let mut maps: Vec<(&Arc<GpuTexture>, u32)> = Vec::new();
			let mut ids = std::collections::HashSet::new();
			for mat in &changed_materials {
				for map in mat.maps.iter().flatten() {
					if map.id != 0 && map.held().is_none_or(|h| h.base > 0) && ids.insert(map.id) {
						maps.push((map, 0));
					}
				}
			}
			if !maps.is_empty() && !self.read_levels(&maps, report, degrade)? {
				// (a full GPU left them short: these parts' maps looked at again next frame)
				for i in changed_parts {
					whole.part_ids[i] = UNREAD;
				}
			}
			let mut next_groups = (*whole.groups).clone();
			for mat in changed_materials {
				let ptr = Arc::as_ptr(mat) as usize;
				whole.guards.insert(ptr, Arc::downgrade(mat));
				next_groups.insert(ptr, self.material_group(mat));
			}
			let arc = Arc::new(next_groups);
			whole.groups = arc.clone();
			report.ms += start.elapsed().as_secs_f64() * 1000.0;
			return Ok(ViewGroups { groups: arc });
		}

		// Initial build (or part count changed): ensure every draw's maps are at base 0.
		let mut materials: Vec<&Arc<MaterialBinding>> = Vec::new();
		let mut seen = std::collections::HashSet::new();
		for draw in prepared.draws.iter().chain(prepared.casters().draws.iter()) {
			if seen.insert(Arc::as_ptr(&draw.material) as usize) {
				materials.push(&draw.material);
			}
		}
		let mut maps: Vec<(&Arc<GpuTexture>, u32)> = Vec::new();
		let mut ids = std::collections::HashSet::new();
		for mat in &materials {
			for map in mat.maps.iter().flatten() {
				if map.id != 0 && map.held().is_none_or(|h| h.base > 0) && ids.insert(map.id) {
					maps.push((map, 0));
				}
			}
		}
		// (a full GPU left them short: every part's maps looked at again next frame)
		let short = !maps.is_empty() && !self.read_levels(&maps, report, degrade)?;
		let mut guards = HashMap::with_capacity(materials.len());
		let mut groups = HashMap::with_capacity(materials.len());
		for mat in materials {
			let ptr = Arc::as_ptr(mat) as usize;
			guards.insert(ptr, Arc::downgrade(mat));
			groups.insert(ptr, self.material_group(mat));
		}
		let arc = Arc::new(groups);
		*cache = Some(WholeCache {
			part_ids: prepared.parts.iter().map(|p| if short { UNREAD } else { p.id }).collect(),
			guards,
			groups: arc.clone(),
		});
		report.ms += start.elapsed().as_secs_f64() * 1000.0;
		Ok(ViewGroups { groups: arc })
	}

	/// `wanted`'s maps' levels put on the GPU (texture_files::Staging), counted in `report`: whether all went up. A
	/// refusal for room in a live view's frame (`degrade`, [`super::ClipKept::live`]) leaves them at the levels they
	/// hold, its reason in `report`; any other failure, or any other render's, fails.
	fn read_levels(&self, wanted: &[(&Arc<GpuTexture>, u32)], report: &mut Report, degrade: bool) -> Result<bool> {
		let room = |bytes: u64| self.gpu_room(bytes);
		let before: u64 = wanted.iter().map(|(map, _)| map.bytes()).sum();
		match self.staging.read(&self.gpu, wanted, &room) {
			Ok(()) => {
				report.read += wanted.len();
				report.read_bytes += wanted.iter().map(|(map, _)| map.bytes()).sum::<u64>().saturating_sub(before);
				Ok(true)
			}
			Err(error) if degrade && super::gpu_full(&error) => {
				report.refused.push(format!("{error:#}"));
				Ok(false)
			}
			Err(error) => Err(error),
		}
	}

	/// Draws every view's rasters through the residency feedback and reads back each slot's code
	/// (mesh.wgsl `fs_residency`: 32 minus the finest level a fragment picks, 0 for none).
	fn residency_feedback(&self, prepared: &Prepared, plans: &[ViewPlan], slots: u32) -> Result<Vec<u32>> {
		let device = &self.gpu.device;
		let size = slots.max(1) as u64 * 4;
		let buffer = device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("residency"),
			size,
			usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
			mapped_at_creation: false,
		});
		let readback = device.create_buffer(&wgpu::BufferDescriptor { label: Some("residency readback"), size, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("residency"),
			layout: &self.pipelines.residency_layout,
			entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
		});
		// its depth targets of the kinds the views' passes take next: given back once it is done (the
		// lease's drop, after the wait below)
		let lease = self.reuse.lease(&self.gpu);
		let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("residency") });
		encoder.clear_buffer(&buffer, 0, None);
		for plan in plans {
			let frame = self.frame_uniform(Some(&plan.camera), plan.render.0, plan.render.1, 0);
			let frame_buffer = lease.buffer("frame", wgpu::BufferUsages::UNIFORM, bytemuck::bytes_of(&frame));
			let frame_group = self.frame_bind_group(prepared, &frame_buffer, &self.no_light_bindings(prepared), self.plain_frame_views());
			for raster in plan.rasters.iter().filter(|raster| !raster.draws.is_empty()) {
				let depth = lease.scratch(&wgpu::TextureDescriptor {
					label: Some("depth"),
					size: wgpu::Extent3d { width: raster.width, height: raster.height, depth_or_array_layers: 1 },
					mip_level_count: 1,
					sample_count: raster.samples,
					dimension: wgpu::TextureDimension::D2,
					format: DEPTH_FORMAT,
					usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
					view_formats: &[],
				});
				let view = depth.create_view(&Default::default());
				let pipelines = self.pipelines.residency(device, raster.samples);
				{
					let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
						label: Some("residency"),
						color_attachments: &[],
						depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
						timestamp_writes: None,
						occlusion_query_set: None,
					});
					pass.set_bind_group(0, &frame_group, &[]);
					pass.set_bind_group(2, &group, &[]);
					pass.set_pipeline(&pipelines[0]);
					let mut runs = super::runs::Runs::new(1);
					for draw in raster.draws.iter().filter(|draw| !draw.decal) {
						runs.draw(&mut pass, &draw.mesh.vertex_buffer, &draw.mesh.index_buffer, draw.indices.clone(), draw.instance, Some(&draw.material.feedback));
					}
					runs.finish(&mut pass);
					let mut set = None;
					for draw in raster.draws.iter().filter(|draw| draw.decal) {
						let bind_pose = draw.mesh.bind.is_some();
						if set != Some(bind_pose) {
							pass.set_pipeline(&pipelines[if bind_pose { 2 } else { 1 }]);
							set = Some(bind_pose);
						}
						pass.set_bind_group(1, &draw.material.feedback, &[]);
						pass.set_vertex_buffer(0, draw.mesh.vertex_buffer.slice(..));
						if let Some(bind) = &draw.mesh.bind {
							pass.set_vertex_buffer(1, bind.slice(..));
						}
						pass.set_index_buffer(draw.mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
						draw.draw_indexed(&mut pass);
					}
				}
				// the next raster of its kind draws into it (one encoder: wgpu orders them)
				lease.release(&depth);
			}
		}
		encoder.copy_buffer_to_buffer(&buffer, 0, &readback, 0, size);
		let submission = self.gpu.submit([encoder.finish()]);
		let (sender, ready) = std::sync::mpsc::channel();
		readback.slice(..).map_async(wgpu::MapMode::Read, move |result| {
			let _ = sender.send(result);
		});
		self.gpu.wait_mapped(submission, &ready)?.map_err(|error| anyhow!("residency readback: {error}"))?;
		let codes = bytemuck::cast_slice::<u8, u32>(&readback.slice(..).get_mapped_range()).to_vec();
		readback.unmap();
		drop(lease);
		Ok(codes)
	}
}

