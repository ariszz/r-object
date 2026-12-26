//! Persistent live-frame GPU scene fast path (`LiveGpuCache`), O(dirty) transform-only part
//! patching, incremental bit-exact framing bounds, zero-alloc effect signature check, and
//! conservative frustum pre-filtering for particle simulation.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Result, anyhow};
use glam::{Affine3A, Mat4, Vec3};
use parking_lot::Mutex;

use super::culling::{Bounds, Frustum, hollow_in};
use super::gpu_scene::GpuScene;
use super::{ClipKept, DrawItem, GPU_FULL, InstanceData, MaterialKey, ORGANIC_NOISE, PartContext, PartInput, PartMaterial, PartMesh, Renderer, TEX_ORGANIC, TextureUse, ViewRequest, grid_sun_for, light_box, light_grid_enabled, lightgrid, prepared, residency, resources, reuse, sort_point, surface_groups, transformed_bounds};
use crate::scene::{Highlight, Part, Scene};
use super::RenderStats;

#[doc(hidden)]
pub use r_object_scene::render::live_gpu::in_scene;
#[doc(hidden)]
pub use r_object_effects::render::live_gpu::in_effects;
pub(crate) use in_scene::{PartDiff, classify_part_diff, part_lightgrid_same, part_local_filler_same};
pub(crate) use in_effects::{
    BoundsCache, CachedHighlights, CachedSkin, FastEffectBindings, LiveGpuCache, effect_fast_signature,
    frustum_prepare_particles,
};
use in_effects::{box_strictly_inside, can_fast_patch_tiling, can_fast_patch_transparency_from_old, is_remote_uri_fast, patch_part_transform_in_place, view_frustums};


impl Renderer {
	/// Fast O(dirty) live geometry preparation backed by [`LiveGpuCache`] and [`GpuScene`].
	/// Handles transform-only updates, tiled-`Texture` offset updates, full per-part re-preparation,
	/// and incremental part-count changes (spawn/despawn) without falling back to whole-scene
	/// preparation. Returns `Ok(None)` only on first frame, offline-mode flip, context change or
	/// new surface-map introduction.
	#[allow(clippy::too_many_arguments)]
	pub(super) fn prepare_live_fast(
		&self,
		scene: &Scene,
		stats: &mut RenderStats,
		neon_share: f32,
		lease: &reuse::Lease,
		views: &[ViewRequest],
		defer_maps: bool,
		clip: &ClipKept,
	) -> Result<Option<Arc<prepared::PreparedGeometry>>> {
		if !clip.live_gpu {
			return Ok(None);
		}
		let Some(mut cache) = clip.live_cache.lock().take() else {
			return Ok(None);
		};
		let offline_view = self.assets.is_offline_view();
		if clip.maps.refresh() {
			if clip.maps.retry_geometry() {
				return Ok(None);
			}
			for (pos, prepared) in cache.geometry.parts.iter().enumerate() {
				if prepared.streaming {
					cache.reusable[pos] = false;
					cache.any_non_reusable = true;
				}
			}
		}
		if cache.offline_view != offline_view {
			return Ok(None);
		}
		let viewport = scene.environment.viewport.is_some();
		let now = Instant::now();
		let dropped_now = self.dropped_failures(offline_view);
		let failures_hold = if !cache.any_missing {
			true
		} else if let Some(retry) = cache.retry {
			retry.holds(now, dropped_now)
		} else if let Some((until, was_dropped)) = cache.live_retry {
			now < until && dropped_now == was_dropped
		} else {
			offline_view
		};

		let live_edits = if let Some(wid) = cache.walk_id {
			let Some(edits) = scene.live_edits.0.as_ref().filter(|e| e.walk_id == wid) else {
				return Ok(None);
			};
			if edits.generation != cache.walk_generation && edits.generation != cache.walk_generation + 1 {
				return Ok(None);
			}
			Some(edits)
		} else {
			None
		};
		let prev_len = if live_edits.is_some() { cache.prev_part_uids.len() } else { cache.prev_parts.len() };
		let same_len = if let Some(edits) = live_edits {
			if edits.generation == cache.walk_generation {
				if prev_len != scene.parts.len() {
					return Ok(None);
				}
				true
			} else {
				!edits.resized && prev_len == scene.parts.len()
			}
		} else {
			prev_len == scene.parts.len()
		};

		// Fast flag check: skip allocating and scanning per-part flag masks when highlights and
		// kept_glass indices are identical to the previous frame.
		let has_flags_now = !scene.highlights.is_empty() || !scene.kept_glass.is_empty();
		let highlight_parts_match = |highlights: &[Highlight], prev: &[usize]| -> bool {
			let mut cursor = 0usize;
			for h in highlights {
				if prev.len().saturating_sub(cursor) < h.parts.len() || &prev[cursor..cursor + h.parts.len()] != h.parts.as_slice() {
					return false;
				}
				cursor += h.parts.len();
			}
			cursor == prev.len()
		};
		let flags_unchanged = same_len
			&& cache.prev_kept_glass == scene.kept_glass
			&& highlight_parts_match(&scene.highlights, &cache.prev_highlight_parts);
		let new_flags: Option<Vec<u8>> = if !flags_unchanged && has_flags_now {
			let mut flags = vec![0u8; scene.parts.len()];
			for highlight in &scene.highlights {
				for &pos in &highlight.parts {
					if let Some(slot) = flags.get_mut(pos) {
						*slot |= 1;
					}
				}
			}
			for &pos in &scene.kept_glass {
				if let Some(slot) = flags.get_mut(pos) {
					*slot |= 2;
				}
			}
			Some(flags)
		} else {
			None
		};
		let check_flags = !flags_unchanged && (has_flags_now || cache.has_flags);
		let flag_at = |prev_flags: &[u8], pos: usize| {
			if flags_unchanged {
				prev_flags[pos]
			} else {
				new_flags.as_ref().map_or(0u8, |f| f[pos])
			}
		};

		let surface_maps_present = cache.geometry.surface_maps.is_some();
		if cache.last_neon_share.to_bits() != neon_share.to_bits()
			|| cache.last_viewport != viewport
			|| cache.last_play != scene.play
			|| cache.last_materials != scene.materials
		{
			return Ok(None);
		}

		let mut dirty_parts: Vec<(usize, PartDiff, Option<crate::scene::LivePartEdit>)> = Vec::new();
		let mut bounds_dirty: Vec<usize> = Vec::new();
		let mut fast_patches: Vec<(usize, bool, bool, bool)> = Vec::new();
		let mut skinned_patches: Vec<(usize, bool)> = Vec::new();
		let mut full_reprepare: Vec<usize> = Vec::new();
		let mut any_new_surface = false;
		let mut filler_touched = false;
		let mut local_filler_touched = false;
		let mut layout_changed = !same_len;

		let explicit_frustums_cell: std::cell::OnceCell<Option<Vec<Frustum>>> = std::cell::OnceCell::new();
		let explicit_frustums = || -> Option<&[Frustum]> {
			explicit_frustums_cell
				.get_or_init(|| {
					if !views.is_empty()
						&& views.iter().all(|v| matches!(v.camera, super::camera::CameraSpec::LookAt { .. } | super::camera::CameraSpec::CFrame { .. }))
					{
						Some(view_frustums(views, None))
					} else {
						None
					}
				})
				.as_deref()
		};
		let skinned_outside_frustums = |part: &Part, draw_bound: (Vec3, f32), frustums: &[Frustum], scene_bounds: Option<(Vec3, Vec3)>| -> bool {
			if (part.cast_shadow && crate::scene::casts_shadow(part.transparency)) || !part.cframe.is_finite() {
				return false;
			}
			let pad = draw_bound.1 * 2.5 + 4.0;
			let mut min_b = draw_bound.0 - Vec3::splat(pad);
			let mut max_b = draw_bound.0 + Vec3::splat(pad);
			if let Some(skel) = &part.skeleton {
				let bone_pad = Vec3::splat(draw_bound.1 * 2.0 + 4.0);
				for world in skel.bones.values() {
					let p = Vec3::from(world.translation);
					min_b = min_b.min(p - bone_pad);
					max_b = max_b.max(p + bone_pad);
				}
			}
			if !min_b.is_finite() || !max_b.is_finite() {
				return false;
			}
			if let Some(outer) = scene_bounds
				&& !box_strictly_inside((min_b, max_b), outer)
			{
				return false;
			}
			!frustums.iter().any(|f| f.intersects(Bounds::new((min_b, max_b), Affine3A::IDENTITY)))
		};

		if same_len {
			if let Some(edits) = live_edits {
				let edit_to_diff = |edit: crate::scene::LivePartEdit, new_part: &Part| -> PartDiff {
					if edit.full {
						PartDiff::Full
					} else if new_part.skeleton.is_some() {
						if edit.transparency || edit.tiling {
							PartDiff::Full
						} else if edit.skeleton || edit.cframe {
							PartDiff::SkinnedPose { cframe: edit.cframe }
						} else {
							PartDiff::Same
						}
					} else if edit.skeleton {
						PartDiff::Full
					} else if edit.cframe || edit.tiling || edit.transparency {
						PartDiff::Fast { cframe: edit.cframe, tiling: edit.tiling, transparency: edit.transparency }
					} else {
						PartDiff::Same
					}
				};
				if !check_flags && failures_hold && !cache.any_non_reusable {
					if edits.generation == cache.walk_generation + 1 {
						for &(pos, edit) in &edits.parts {
							let new_part = &scene.parts[pos];
							let diff = edit_to_diff(edit, new_part);
							cache.prev_part_uids[pos] = edit.new_uid;
							if diff != PartDiff::Same || edit.lightgrid_dirty || edit.local_filler_dirty {
								dirty_parts.push((pos, diff, Some(edit)));
								if surface_groups(new_part) != 0 {
									any_new_surface = true;
								}
							}
						}
					}
				} else {
					let mut edit_map: HashMap<usize, crate::scene::LivePartEdit, foldhash::fast::RandomState> = HashMap::default();
					if edits.generation == cache.walk_generation + 1 {
						edit_map.reserve(edits.parts.len());
						for &(pos, edit) in &edits.parts {
							cache.prev_part_uids[pos] = edit.new_uid;
							edit_map.insert(pos, edit);
						}
					}
					for pos in 0..scene.parts.len() {
						let edit = edit_map.get(&pos).copied();
						let new_part = &scene.parts[pos];
						let diff = edit.map_or(PartDiff::Same, |e| edit_to_diff(e, new_part));
						let flag_changed = check_flags && flag_at(&cache.prev_flags, pos) != cache.prev_flags[pos];
						let must_retry = !cache.reusable[pos] || (!failures_hold && cache.had_failures[pos]);
						if diff != PartDiff::Same || flag_changed || must_retry || edit.is_some_and(|e| e.lightgrid_dirty || e.local_filler_dirty) {
							dirty_parts.push((pos, diff, edit));
							if surface_groups(new_part) != 0 {
								any_new_surface = true;
							}
						}
					}
				}
			} else {
				// Find dirty part indices in one tight Arc::ptr_eq pass (falling back to single-pass
				// classify_part_diff when a caller rebuilt an unchanged Arc<Part>, preserving PreparedPart::id).
				for pos in 0..scene.parts.len() {
					let old_part = &cache.prev_parts[pos];
					let new_part = &scene.parts[pos];
					let diff = if Arc::ptr_eq(old_part, new_part) {
						PartDiff::Same
					} else {
						let d = classify_part_diff(old_part, new_part);
						if d == PartDiff::Same {
							cache.prev_parts[pos] = new_part.clone();
						}
						d
					};
					let flag_changed = check_flags && flag_at(&cache.prev_flags, pos) != cache.prev_flags[pos];
					let must_retry = !cache.reusable[pos] || (!failures_hold && cache.had_failures[pos]);
					if diff != PartDiff::Same || flag_changed || must_retry {
						dirty_parts.push((pos, diff, None));
						if surface_groups(new_part) != 0 {
							any_new_surface = true;
						}
					}
				}
			}
			if any_new_surface && !surface_maps_present {
				return Ok(None);
			}

			// Zero-dirty super fast path!
			stats.any_missing |= cache.any_missing;
			let sun = (scene.environment.global_shadows && light_grid_enabled()).then(|| grid_sun_for(scene, views, cache.geometry.bounds)).flatten();
			if dirty_parts.is_empty()
				&& !cache.any_skin_deferred
				&& cache.last_global_shadows == scene.environment.global_shadows
				&& cache.last_grid_sun == sun
				&& cache.geometry.grid_lies_in(scene, light_box::first(scene, views, cache.geometry.bounds, Some(&clip.light_boxes)), sun.is_some())
				&& (defer_maps || cache.maps_ready)
			{
				if let Some(edits) = live_edits {
					cache.walk_generation = edits.generation;
				}
				let geometry = cache.geometry.clone();
				*clip.live_cache.lock() = Some(cache);
				return Ok(Some(geometry));
			}

			// Partition dirty parts into transform/tiling/transparency fast patches, skinned-pose-only patches, or full-reprepare.
			for &(pos, diff, edit) in &dirty_parts {
				let new_part = &scene.parts[pos];
				if let Some(edit) = edit {
					filler_touched |= edit.lightgrid_dirty;
					local_filler_touched |= edit.local_filler_dirty;
				} else if live_edits.is_none() {
					let old_part = &cache.prev_parts[pos];
					if !filler_touched
						&& (lightgrid::is_filler(old_part) || lightgrid::is_filler(new_part))
						&& !part_lightgrid_same(old_part, new_part)
					{
						filler_touched = true;
					}
					if !local_filler_touched
						&& (lightgrid::is_local_filler(old_part) || lightgrid::is_local_filler(new_part))
						&& !part_local_filler_same(old_part, new_part)
					{
						local_filler_touched = true;
					}
				}
				let can_reuse = cache.reusable[pos]
					&& (failures_hold || !cache.had_failures[pos])
					&& (!check_flags || flag_at(&cache.prev_flags, pos) == cache.prev_flags[pos]);
				let prev_part = &cache.geometry.parts[pos];
				let trans_ok = || {
					if let Some(edit) = edit {
						edit.old_transparency.is_some_and(|old_t| can_fast_patch_transparency_from_old(old_t, new_part, prev_part, viewport, flag_at(&cache.prev_flags, pos)))
					} else if live_edits.is_none() {
						can_fast_patch_transparency_from_old(cache.prev_parts[pos].transparency, new_part, prev_part, viewport, flag_at(&cache.prev_flags, pos))
					} else {
						false
					}
				};
				match diff {
					PartDiff::Same if can_reuse => {}
					PartDiff::Fast { cframe, tiling: false, transparency: false }
						if can_reuse && prev_part.transform_only_ok =>
					{
						fast_patches.push((pos, cframe, false, false));
						if cframe {
							bounds_dirty.push(pos);
						}
					}
					PartDiff::Fast { cframe, tiling: true, transparency: false }
						if can_reuse && prev_part.transform_only_ok && can_fast_patch_tiling(new_part, prev_part) =>
					{
						fast_patches.push((pos, cframe, true, false));
						if cframe {
							bounds_dirty.push(pos);
						}
					}
					PartDiff::Fast { cframe, tiling: false, transparency: true }
						if can_reuse && prev_part.transform_only_ok && trans_ok() =>
					{
						fast_patches.push((pos, cframe, false, true));
						if cframe {
							bounds_dirty.push(pos);
						}
					}
					PartDiff::SkinnedPose { cframe }
						if can_reuse
							&& prev_part.draws.len() == 1
							&& prev_part.instances.len() == 1
							&& !prev_part.draws[0].decal
							&& prev_part.missing.is_empty()
							&& prev_part.material_missing.is_empty() =>
					{
						if !cframe
							&& flag_at(&cache.prev_flags, pos) == 0
							&& let Some(frustums) = explicit_frustums()
							&& skinned_outside_frustums(new_part, prev_part.draws[0].bound, frustums, cache.bounds_cache.bounds)
						{
							cache.skin_deferred[pos] = true;
							cache.any_skin_deferred = true;
							if live_edits.is_none() {
								cache.prev_parts[pos] = new_part.clone();
							}
						} else {
							cache.skin_deferred[pos] = false;
							skinned_patches.push((pos, cframe));
							bounds_dirty.push(pos);
						}
					}
					_ => {
						cache.skin_deferred[pos] = false;
						full_reprepare.push(pos);
						bounds_dirty.push(pos);
					}
				}
			}

			// Wake any previously deferred off-frustum skinned parts that entered a view frustum or became shadow casters.
			if cache.any_skin_deferred {
				let mut still_deferred = false;
				for pos in 0..cache.skin_deferred.len() {
					if !cache.skin_deferred[pos] {
						continue;
					}
					let part = &scene.parts[pos];
					let prev_part = &cache.geometry.parts[pos];
					let keep_deferred = flag_at(&cache.prev_flags, pos) == 0
						&& explicit_frustums()
							.is_some_and(|frustums| skinned_outside_frustums(part, prev_part.draws[0].bound, frustums, cache.bounds_cache.bounds));
					if keep_deferred {
						still_deferred = true;
					} else {
						cache.skin_deferred[pos] = false;
						skinned_patches.push((pos, false));
						bounds_dirty.push(pos);
					}
				}
				cache.any_skin_deferred = still_deferred;
			}
		}
		stats.any_missing |= cache.any_missing;

		// Take ownership of previous geometry vectors with ZERO clones when strong_count == 1.
		let prev_geom = match Arc::try_unwrap(cache.geometry) {
			Ok(geom) => geom,
			Err(arc) => prepared::PreparedGeometry {
				draws: arc.draws.clone(),
				instances: arc.instances.clone(),
				no_lights: arc.no_lights.clone(),
				light_grid: arc.light_grid.clone(),
				light_grid_texture: arc.light_grid_texture.clone(),
				grid_for: arc.grid_for,
				grid_place: arc.grid_place,
				bounds: arc.bounds,
				organic_noise: arc.organic_noise.clone(),
				surface_maps: arc.surface_maps.clone(),
				detail_maps: arc.detail_maps.clone(),
				part_draws: arc.part_draws.clone(),
				parts: arc.parts.clone(),
				draw_parts: arc.draw_parts.clone(),
				instance_count: arc.instance_count,
				bytes: arc.bytes,
				held: arc.held,
				missing: arc.missing.clone(),
				families: std::sync::OnceLock::new(),
				local_fillers: arc.local_fillers.clone(),
				frame_views: arc.frame_views.clone(),
			},
		};
		let mut draws = prev_geom.draws;
		let mut parts = prev_geom.parts;
		let mut part_draws = prev_geom.part_draws;
		let mut draw_parts = prev_geom.draw_parts;
		let prev_had_organic = prev_geom.organic_noise.is_some();
		let mut organic_noise = prev_geom.organic_noise;
		let surface_maps = prev_geom.surface_maps;
		let mut detail_maps = prev_geom.detail_maps;
		let mut light_grid = prev_geom.light_grid;
		let mut light_grid_texture = prev_geom.light_grid_texture;
		let grid_for = prev_geom.grid_for;
		let mut grid_place = prev_geom.grid_place;
		let prev_families = prev_geom.families;
		let prev_local_fillers = prev_geom.local_fillers;
		let prev_frame_views = prev_geom.frame_views;
		let mut dirty_inst_indices: Vec<usize> = Vec::with_capacity(fast_patches.len() * 2 + full_reprepare.len() * 2);

		// When part count changed (spawn/despawn), match unchanged parts by stable UID (or Arc pointer)
		// in O(N) so only truly new/changed parts run `prepare_part` instead of rebuilding all parts.
		let mut resized_parts: Option<Vec<Option<Arc<prepared::PreparedPart>>>> = None;
		if !same_len {
			let mut new_prepared: Vec<Option<Arc<prepared::PreparedPart>>> = vec![None; scene.parts.len()];
			let mut new_reusable = vec![false; scene.parts.len()];
			let mut new_had_failures = vec![false; scene.parts.len()];
			let mut new_flags_vec = vec![0u8; scene.parts.len()];
			let mut new_skinned_cache: Vec<Option<CachedSkin>> = (0..scene.parts.len()).map(|_| None).collect();
			let mut new_skin_deferred = vec![false; scene.parts.len()];
			if let Some(edits) = live_edits {
				if edits.part_uids.len() != scene.parts.len() {
					return Ok(None);
				}
				let mut old_by_uid: HashMap<u64, usize, foldhash::fast::RandomState> = HashMap::with_capacity_and_hasher(cache.prev_part_uids.len(), Default::default());
				for (old_i, &uid) in cache.prev_part_uids.iter().enumerate() {
					old_by_uid.insert(uid, old_i);
				}
				filler_touched |= edits.removed_filler;
				local_filler_touched |= edits.removed_local_filler;
				for new_pos in 0..scene.parts.len() {
					let new_part = &scene.parts[new_pos];
					let flag = flag_at(&cache.prev_flags, new_pos);
					new_flags_vec[new_pos] = flag;
					if let Some(&old_i) = old_by_uid.get(&edits.part_uids[new_pos])
						&& cache.reusable[old_i]
						&& !cache.skin_deferred[old_i]
						&& (new_part.skeleton.is_none() || old_i == new_pos || cache.skinned_cache[old_i].is_some())
						&& (failures_hold || !cache.had_failures[old_i])
						&& (!check_flags || flag == cache.prev_flags[old_i])
					{
						new_prepared[new_pos] = Some(parts[old_i].clone());
						new_reusable[new_pos] = true;
						new_had_failures[new_pos] = cache.had_failures[old_i];
						new_skinned_cache[new_pos] = cache.skinned_cache[old_i].take();
						new_skin_deferred[new_pos] = false;
					} else {
						full_reprepare.push(new_pos);
						if surface_groups(new_part) != 0 {
							any_new_surface = true;
						}
						if !filler_touched && lightgrid::is_filler(new_part) {
							filler_touched = true;
						}
						if !local_filler_touched && lightgrid::is_local_filler(new_part) {
							local_filler_touched = true;
						}
					}
				}
				if any_new_surface && !surface_maps_present {
					return Ok(None);
				}
				cache.prev_part_uids = edits.part_uids.clone();
			} else {
				let mut old_by_ptr: HashMap<usize, usize> = HashMap::with_capacity(cache.prev_parts.len());
				for (old_i, old_part) in cache.prev_parts.iter().enumerate() {
					old_by_ptr.insert(Arc::as_ptr(old_part) as usize, old_i);
				}
				let mut old_used = vec![false; cache.prev_parts.len()];
				for new_pos in 0..scene.parts.len() {
					let new_part = &scene.parts[new_pos];
					let flag = flag_at(&cache.prev_flags, new_pos);
					new_flags_vec[new_pos] = flag;
					if let Some(&old_i) = old_by_ptr.get(&(Arc::as_ptr(new_part) as usize))
						&& cache.reusable[old_i]
						&& !cache.skin_deferred[old_i]
						&& (new_part.skeleton.is_none() || old_i == new_pos || cache.skinned_cache[old_i].is_some())
						&& (failures_hold || !cache.had_failures[old_i])
						&& (!check_flags || flag == cache.prev_flags[old_i])
					{
						old_used[old_i] = true;
						new_prepared[new_pos] = Some(parts[old_i].clone());
						new_reusable[new_pos] = true;
						new_had_failures[new_pos] = cache.had_failures[old_i];
						new_skinned_cache[new_pos] = cache.skinned_cache[old_i].take();
						new_skin_deferred[new_pos] = false;
					} else {
						full_reprepare.push(new_pos);
						if surface_groups(new_part) != 0 {
							any_new_surface = true;
						}
						if !filler_touched && lightgrid::is_filler(new_part) {
							filler_touched = true;
						}
						if !local_filler_touched && lightgrid::is_local_filler(new_part) {
							local_filler_touched = true;
						}
					}
				}
				if any_new_surface && !surface_maps_present {
					return Ok(None);
				}
				for (old_i, &used) in old_used.iter().enumerate() {
					if !used {
						let old_part = &cache.prev_parts[old_i];
						if !filler_touched && lightgrid::is_filler(old_part) {
							filler_touched = true;
						}
						if !local_filler_touched && lightgrid::is_local_filler(old_part) {
							local_filler_touched = true;
						}
					}
				}
				cache.prev_parts = scene.parts.clone();
			}
			cache.prev_flags = new_flags_vec;
			cache.reusable = new_reusable;
			cache.had_failures = new_had_failures;
			cache.skinned_cache = new_skinned_cache;
			cache.skin_deferred = new_skin_deferred;
			cache.any_skin_deferred = false;
			resized_parts = Some(new_prepared);
		}

		// Adjacent parts may cross a cell together. Check only changed keys, once all
		// poses are final, so temporary inversions do not rebuild the whole layout.
		let mut crossings = Vec::new();
		// 1. Apply transform-only, decal-tiling, and in-bucket transparency fast patches in place in O(dirty).
		for &(pos, cframe_changed, tiling_changed, transparency_changed) in &fast_patches {
			let (first_inst, first_draw) = cache.offsets[pos];
			let old_group = cframe_changed.then(|| prepared::draw_group(&parts[pos]));
			patch_part_transform_in_place(
				&scene.parts[pos],
				&mut parts[pos],
				&mut cache.instances,
				&mut draws,
				first_inst as usize,
				first_draw as usize,
				cframe_changed,
				tiling_changed,
				transparency_changed,
				&mut cache.gpu_scene,
				&mut dirty_inst_indices,
			);
			if let Some(group) = old_group
				&& prepared::draw_group(&parts[pos]) != group
			{
				crossings.push((pos, group));
			}
			if live_edits.is_none() {
				cache.prev_parts[pos] = scene.parts[pos].clone();
			}
		}

		// 1b. Apply skinned-pose-only patches (e.g. animated foliage/characters) without re-running
		// material resolution, texture loading, or full prepare_part. Remote live parts use per-part
		// `CachedSkin` with persistent scratch buffers and trimmed LOD0 GPU uploads (zero cache locks,
		// zero heap allocs, zero cross-core scratch bouncing).
		if !skinned_patches.is_empty() {
			let mut cached_jobs: Vec<(usize, bool)> = Vec::new();
			let mut fallback_jobs: Vec<(usize, bool)> = Vec::new();

			for &(pos, cframe_changed) in &skinned_patches {
				let part = &scene.parts[pos];
				let crate::scene::Geometry::MeshPart { mesh: uri, .. } = &part.geometry else {
					fallback_jobs.push((pos, cframe_changed));
					continue;
				};
				if !is_remote_uri_fast(uri) || part.skeleton.is_none() {
					fallback_jobs.push((pos, cframe_changed));
					continue;
				}
				let ready = cache.skinned_cache[pos]
					.as_ref()
					.is_some_and(|c| c.uri == *uri && c.local == parts[pos].local && c.bind.bounds == parts[pos].mesh_bounds);
				if !ready {
					let loaded = self.part_mesh(part).and_then(|(bind, local, _)| {
						let (source, _) = self.load_skin_source(uri)?;
						Ok((bind, local, source))
					});
					match loaded {
						Ok((bind, local, source))
							if source.vertex_count() > 0
								&& local == parts[pos].local
								&& bind.bounds == parts[pos].mesh_bounds
								&& matches!(bind.proof, resources::StampProof::Remote)
								&& matches!(source.proof, resources::StampProof::Remote) =>
						{
							let bind_bytes: &[u8] = bytemuck::cast_slice(source.bind_vertices());
							let vertex_buffer = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
								label: Some("live skinned mesh"),
								size: bind_bytes.len() as u64,
								usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
								mapped_at_creation: false,
							});
							self.gpu.write_buffer(&vertex_buffer, 0, bind_bytes);
							let scratch_verts = source.bind_vertices().to_vec();
							cache.skinned_cache[pos] = Some(CachedSkin { uri: uri.clone(), bind, local, source, vertex_buffer, scratch_verts, pose: None, mesh: None });
						}
						_ => {
							cache.skinned_cache[pos] = None;
							fallback_jobs.push((pos, cframe_changed));
							continue;
						}
					}
				}
				cached_jobs.push((pos, cframe_changed));
			}

			// Helper to commit a posed mesh back onto `parts[pos]`, `draws[fd]`, and `cache.gpu_scene`.
			let keep_prev_parts = live_edits.is_none();
			let mut commit_skinned = |pos: usize,
			                      cframe_changed: bool,
			                      new_mesh: Arc<super::GpuMesh>,
			                      local: Affine3A,
			                      stable: bool,
			                      parts: &mut [Arc<prepared::PreparedPart>],
			                      draws: &mut [DrawItem],
			                      cache_offsets: &[(u32, u32)],
			                      cache_instances: &mut [InstanceData],
			                      cache_drawn: &mut [Option<(Vec3, Vec3)>],
			                      cache_gpu_scene: &mut GpuScene,
			                      cache_reusable: &mut [bool],
			                      cache_prev_parts: &mut [Arc<Part>],
			                      dirty_inst_indices: &mut Vec<usize>| {
				let (first_inst, first_draw) = cache_offsets[pos];
				let (fi, fd) = (first_inst as usize, first_draw as usize);
				let part = &scene.parts[pos];
				let world = part.cframe * local;
				let drawn_box = transformed_bounds(&local, new_mesh.drawn);
				let drawn_bounds = Bounds::new(new_mesh.drawn, world);
				let hollow = hollow_in(new_mesh.hollow, world);
				let sort_center = if new_mesh.bind.is_some() {
					world.transform_point3((new_mesh.drawn.0 + new_mesh.drawn.1) * 0.5)
				} else {
					sort_point(part)
				};
				let prep = Arc::make_mut(&mut parts[pos]);
				let old_group = prepared::draw_group(prep);
				prep.id = prepared::PreparedPart::next_id();
				prep.drawn = Some(drawn_box);
				cache_drawn[pos] = Some(drawn_box);
				if cframe_changed {
					let projection_box = part.cframe * prep.box_local;
					let model = Mat4::from(world).to_cols_array_2d();
					let normal_matrix = Mat4::from_mat3(glam::Mat3::from(world.matrix3).inverse().transpose()).to_cols_array_2d();
					let part_inverse = Mat4::from(projection_box).inverse().to_cols_array_2d();
					let (low, high) = prep.mesh_bounds;
					let scale = world.matrix3.x_axis.length().max(world.matrix3.y_axis.length()).max(world.matrix3.z_axis.length());
					let bound = (world.transform_point3((low + high) * 0.5), (high - low).length() * 0.5 * scale);
					prep.instances[0].model = model;
					prep.instances[0].normal_matrix = normal_matrix;
					prep.instances[0].part_inverse = part_inverse;
					cache_instances[fi].model = model;
					cache_instances[fi].normal_matrix = normal_matrix;
					cache_instances[fi].part_inverse = part_inverse;
					cache_gpu_scene.dirty_instances.mark(fi);
					dirty_inst_indices.push(fi);
					prep.draws[0].bound = bound;
					draws[fd].bound = bound;
				}
				prep.draws[0].mesh = new_mesh.clone();
				prep.draws[0].center = sort_center;
				prep.draws[0].drawn_bounds = drawn_bounds;
				prep.draws[0].hollow = hollow;
				draws[fd].mesh = new_mesh;
				draws[fd].center = sort_center;
				draws[fd].drawn_bounds = drawn_bounds;
				draws[fd].hollow = hollow;
				// The pose can move the drawn centre even when the pivot stays put.
				if prepared::draw_group(prep) != old_group {
					crossings.push((pos, old_group));
				}
				cache_reusable[pos] = stable;
				if keep_prev_parts {
					cache_prev_parts[pos] = scene.parts[pos].clone();
				}
			};

			if !cached_jobs.is_empty() {
				// Pure-CPU skinning into each `CachedSkin`'s persistent `scratch_verts` (single-pass
				// write over LOD0 `used` vertices, zero unused-LOD copies), followed by serial
				// `queue.write_buffer` of ONLY `0..source.upload_vertex_end()` on the main thread.
				let mut total_used_verts = 0usize;
				let mut job_skins: Vec<(usize, bool, CachedSkin)> = Vec::with_capacity(cached_jobs.len());
				for &(pos, cframe_changed) in &cached_jobs {
					let cached = cache.skinned_cache[pos].take().expect("populated above");
					total_used_verts += cached.source.used_vertex_count();
					job_skins.push((pos, cframe_changed, cached));
				}
				let skin_job = |(pos, _cframe_changed, cached): &mut (usize, bool, CachedSkin)| {
					let part = &scene.parts[*pos];
					let skel = part.skeleton.as_ref().expect("checked above");
					super::skinning::skin_live_pose_into(&cached.source, skel, &part.cframe, &cached.local, cached.pose, false, &mut cached.scratch_verts)
				};
				let outcomes: Vec<super::skinning::SkinLiveOutcome> = if job_skins.len() >= 4 && total_used_verts >= 4_096 {
					use rayon::prelude::*;
					job_skins.par_iter_mut().map(skin_job).collect()
				} else {
					job_skins.iter_mut().map(skin_job).collect()
				};
				for ((pos, cframe_changed, mut cached), outcome) in job_skins.into_iter().zip(outcomes) {
					let local = cached.local;
					let new_mesh = match outcome {
						super::skinning::SkinLiveOutcome::BindPose => {
							cached.pose = None;
							Some(cached.bind.clone())
						}
						super::skinning::SkinLiveOutcome::Unchanged => match &cached.mesh {
							Some(existing) => Some(existing.clone()),
							None => {
								cached.pose = None;
								fallback_jobs.push((pos, cframe_changed));
								None
							}
						},
						super::skinning::SkinLiveOutcome::Updated { pose, drawn, skin_ns } => {
							let upload_end = cached.source.upload_vertex_end();
							let bytes: &[u8] = bytemuck::cast_slice(&cached.scratch_verts[..upload_end]);
							let bytes_len = bytes.len() as u64;
							let t_up = Instant::now();
							if !bytes.is_empty() {
								self.gpu.write_buffer(&cached.vertex_buffer, 0, bytes);
							}
							let up_ns = t_up.elapsed().as_nanos() as u64;
							self.record_live_skin_stats(skin_ns, up_ns, bytes_len);
							let posed_bytes = (cached.scratch_verts.len() * std::mem::size_of::<super::geometry::Vertex>()) as u64;
							let mesh = Arc::new(super::skinning::posed_copy(&cached.bind, cached.vertex_buffer.clone(), posed_bytes, drawn, resources::StampProof::Remote, None));
							cached.pose = Some(pose);
							cached.mesh = Some(mesh.clone());
							Some(mesh)
						}
					};
					cache.skinned_cache[pos] = Some(cached);
					if let Some(new_mesh) = new_mesh {
						commit_skinned(
							pos,
							cframe_changed,
							new_mesh,
							local,
							true,
							&mut parts,
							&mut draws,
							&cache.offsets,
							&mut cache.instances,
							&mut cache.drawn,
							&mut cache.gpu_scene,
							&mut cache.reusable,
							&mut cache.prev_parts,
							&mut dirty_inst_indices,
						);
					}
				}
			}

			if !fallback_jobs.is_empty() {
				let skin_one = |&(pos, cframe_changed): &(usize, bool)| {
					let res = self
						.part_mesh(&scene.parts[pos])
						.map(|drawn| self.skinned_checked(&scene.parts[pos], drawn, Some(pos)));
					(pos, cframe_changed, res)
				};
				let skinned_results: Vec<_> = if fallback_jobs.len() >= 16 {
					use rayon::prelude::*;
					fallback_jobs.par_iter().map(skin_one).collect()
				} else {
					fallback_jobs.iter().map(skin_one).collect()
				};
				for (pos, cframe_changed, res) in skinned_results {
					let Ok(((new_mesh, local, _), stable)) = res else {
						full_reprepare.push(pos);
						continue;
					};
					if local != parts[pos].local || new_mesh.bounds != parts[pos].mesh_bounds {
						full_reprepare.push(pos);
						continue;
					}
					commit_skinned(
						pos,
						cframe_changed,
						new_mesh,
						local,
						stable,
						&mut parts,
						&mut draws,
						&cache.offsets,
						&mut cache.instances,
						&mut cache.drawn,
						&mut cache.gpu_scene,
						&mut cache.reusable,
						&mut cache.prev_parts,
						&mut dirty_inst_indices,
					);
				}
			}
		}

		// 2. Apply full-reprepare ONLY on parts that changed beyond CFrame/tiling (or are skinned/new).
		let mut new_draw_indices: Vec<usize> = Vec::new();
		if !full_reprepare.is_empty() {
			let stand_ins = Some(&clip.stand_ins);
			let offline_errors_before = offline_view.then(|| self.offline_errors());
			let dropped_before = dropped_now;
			let context = PartContext { neon_share, use_2022: scene.materials.use_2022, viewport, surface_maps: surface_maps.is_some(), play: scene.play, stand_ins, local_keys: None };
			let preloaded: Mutex<Vec<Arc<resources::GpuTexture>>> = Mutex::default();
			let meshes: Vec<PartMesh> = if full_reprepare.len() >= 16 {
				use rayon::prelude::*;
				full_reprepare
					.par_iter()
					.map(|&index| self.part_mesh(&scene.parts[index]).map(|drawn| self.skinned_checked(&scene.parts[index], drawn, Some(index))))
					.collect()
			} else {
				full_reprepare
					.iter()
					.map(|&index| self.part_mesh(&scene.parts[index]).map(|drawn| self.skinned_checked(&scene.parts[index], drawn, Some(index))))
					.collect()
			};
			type ResolvedMaterial = (PartMaterial, Vec<String>, Option<(Part, String)>);
			let mut resolved: Vec<ResolvedMaterial> = full_reprepare
				.iter()
				.map(|&index| {
					let mut missing = Vec::new();
					let material = self.part_material(&scene.parts[index], &scene.materials, &mut missing, stand_ins, Some((&clip.maps, &preloaded)));
					(material, missing, None)
				})
				.collect();
			if scene.play {
				let mut unique_keys: Vec<&MaterialKey> = Vec::new();
				let mut key_index: HashMap<&MaterialKey, usize> = HashMap::new();
				let mut part_key: Vec<Option<usize>> = Vec::with_capacity(resolved.len());
				for (&pos, (material, ..)) in full_reprepare.iter().zip(&resolved) {
					if scene.parts[pos].surface_appearance.is_some() {
						let idx = *key_index.entry(&material.key).or_insert_with(|| {
							let idx = unique_keys.len();
							unique_keys.push(&material.key);
							idx
						});
						part_key.push(Some(idx));
					} else {
						part_key.push(None);
					}
				}
				if !unique_keys.is_empty() {
					let mut checked: HashMap<(String, TextureUse), Result<Arc<resources::GpuTexture>, String>> = HashMap::new();
					let key_errors: Vec<Option<String>> = unique_keys
						.iter()
						.map(|key| {
							key.textures().find_map(|(uri, usage)| {
								let k = (uri.to_string(), usage);
								if let Some(prev) = checked.get(&k) {
									return prev.as_ref().err().cloned();
								}
								let res = self.load_texture_in(uri, usage, stand_ins).map_err(|e| format!("{e:#}"));
								if let Ok(tex) = &res {
									preloaded.lock().push(tex.clone());
								}
								let err = res.as_ref().err().cloned();
								checked.insert(k, res);
								err
							})
						})
						.collect();
					for ((&pos, key_idx), (material, missing, without)) in full_reprepare.iter().zip(part_key).zip(&mut resolved) {
						if let Some(idx) = key_idx
							&& let Some(error) = &key_errors[idx]
						{
							let part = &scene.parts[pos];
							let appearance = part.surface_appearance.as_ref().expect("key_idx set only with surface_appearance");
							let (plain, reason) = Self::unplayable_part(part, appearance, error);
							*material = self.part_material(&plain, &scene.materials, missing, stand_ins, Some((&clip.maps, &preloaded)));
							*without = Some((plain, reason));
						}
					}
				}
			}
			let mut keys = Vec::with_capacity(resolved.len());
			let mut complete = Vec::with_capacity(resolved.len());
			let mut material_missing: Vec<Vec<String>> = Vec::with_capacity(resolved.len());
			let mut plain: Vec<Option<Part>> = Vec::with_capacity(resolved.len());
			for (material, mut missing, without) in resolved {
				complete.push(missing.is_empty());
				stats.missing.extend(missing.iter().cloned());
				keys.push(material);
				plain.push(without.map(|(part, reason)| {
					stats.missing.push(reason.clone());
					missing.push(reason);
					part
				}));
				material_missing.push(missing);
			}
			// (asked for here: prepare_part asks for a decal's image only once the part's mesh and the decal's own maps are in)
			for &pos in &full_reprepare {
				let part = &scene.parts[pos];
				if !part.shadow_only {
					for decal in part.decals.iter().filter(|decal| decal.transparency < 1.0) {
						let uri = decal.texture.to_string();
						if let Ok(tex) = self.decal_texture(&uri, stand_ins) {
							preloaded.lock().push(tex);
						}
					}
				}
			}
			if !cache.any_organic && keys.iter().any(|m| m.flags & TEX_ORGANIC != 0) {
				cache.any_organic = true;
				organic_noise = self.surface_image(ORGANIC_NOISE).map_err(|error| stats.missing.push(format!("Organic pattern noise: {error:#}"))).ok();
			}
			let inputs: Vec<PartInput> = full_reprepare.iter().copied().zip(meshes).zip(keys).zip(material_missing).zip(plain).map(|((((pos, mesh), mat), mat_missing), plain)| (pos, mesh, mat, mat_missing, plain)).collect();
			let mut reported_guard = clip.reported_parts.lock();
			let offline_fallback = offline_errors_before.is_some_and(|before| self.offline_errors() > before);
			let mut any_new_failure = false;
			for ((pos, mesh, material, mat_missing, plain), comp) in inputs.into_iter().zip(complete) {
				let flag = flag_at(&cache.prev_flags, pos);
				let (part_prep, stable) = self.prepare_part(plain.as_ref().unwrap_or(&scene.parts[pos]), mesh, material, mat_missing, flag, &context);
				if !part_prep.material_missing.is_empty() || !part_prep.missing.is_empty() {
					stats.any_missing = true;
					reported_guard.insert(part_prep.id);
				}
				stats.missing.extend(part_prep.missing.iter().cloned());
				let new_part = Arc::new(part_prep);
				if !layout_changed {
					let old_part = &parts[pos];
					let same_counts = new_part.instances.len() == old_part.instances.len() && new_part.draws.len() == old_part.draws.len();
					// (nor may it keep its slots when it comes to lie under the others or over them: one that became Neon shows over
					// SmoothPlastic. One that only moves into another cell is checked against its neighbours below)
					if !same_counts || prepared::lies_under(&new_part) != prepared::lies_under(old_part) {
						layout_changed = true;
					}
				}
				let material_offline_fallback = offline_fallback && !comp;
				cache.reusable[pos] = !material_offline_fallback && stable;
				cache.had_failures[pos] = !comp || !new_part.missing.is_empty() || !new_part.material_missing.is_empty() || offline_fallback;
				if cache.had_failures[pos] {
					cache.any_missing = true;
					any_new_failure = true;
				}
				if !layout_changed {
					let (first_inst, first_draw) = cache.offsets[pos];
					let (fi, fd) = (first_inst as usize, first_draw as usize);
					cache.instances[fi..fi + new_part.instances.len()].copy_from_slice(&new_part.instances);
					for local_i in 0..new_part.instances.len() {
						let gi = fi + local_i;
						cache.gpu_scene.dirty_instances.mark(gi);
						dirty_inst_indices.push(gi);
					}
					for (local_d, item) in new_part.draws.iter().enumerate() {
						let gd = fd + local_d;
						draws[gd] = prepared::placed(item, first_inst, fd);
						new_draw_indices.push(gd);
					}
					part_draws[pos] = new_part.main.map(|(main, idx)| (main + first_inst, idx + fd));
					cache.drawn[pos] = new_part.drawn;
				}
				if let Some(resized) = resized_parts.as_mut() {
					resized[pos] = Some(new_part);
				} else {
					let old = std::mem::replace(&mut parts[pos], new_part);
					if !layout_changed && prepared::draw_group(&old) != prepared::draw_group(&parts[pos]) {
						crossings.push((pos, prepared::draw_group(&old)));
					}
					if live_edits.is_none() {
						cache.prev_parts[pos] = scene.parts[pos].clone();
					}
					cache.skinned_cache[pos] = None;
					if check_flags {
						cache.prev_flags[pos] = flag;
					}
				}
			}
			drop(reported_guard);
			drop(preloaded);
			if any_new_failure {
				let after = self.failures(offline_view);
				let before = prepared::Failures { retried: None, dropped: dropped_before };
				cache.retry = prepared::Retry::of(before, after);
				cache.live_retry = (cache.retry.is_none() && !offline_view).then(|| (Instant::now() + crate::testing::kept_for(resources::FAILURE_TTL), after.dropped));
			}
			// (a live frame draws what fit: ClipKept::live)
			if !clip.room_degrades
				&& let Some(full) = stats.missing.iter().find(|reason| reason.contains(GPU_FULL))
			{
				return Err(anyhow!("{} parts: {full}", scene.parts.len()));
			}
		}
		if let Some(resized) = resized_parts {
			parts = resized.into_iter().map(|part| part.expect("every part slot filled")).collect();
			cache.any_missing = cache.had_failures.iter().any(|&f| f);
		}
		if let Some(edits) = live_edits {
			cache.walk_generation = edits.generation;
		}
		if !full_reprepare.is_empty() || !same_len || !skinned_patches.is_empty() {
			cache.any_non_reusable = cache.reusable.iter().any(|&r| !r);
		}
		if !flags_unchanged {
			cache.prev_kept_glass.clear();
			cache.prev_kept_glass.extend_from_slice(&scene.kept_glass);
			cache.prev_highlight_parts.clear();
			for h in &scene.highlights {
				cache.prev_highlight_parts.extend_from_slice(&h.parts);
			}
		}
		cache.has_flags = has_flags_now;

		// 3. Rebuild the flat layout when counts or draw order changed.
		layout_changed = layout_changed || crossings.into_iter().any(|(pos, old)| !prepared::fits_draw_slot(&parts, &draw_parts, pos, cache.offsets[pos].1, old));
		if layout_changed {
			let laid = prepared::Layout::of(&parts);
			cache.instances = laid.instances;
			draws = laid.draws;
			part_draws = laid.part_draws;
			draw_parts = laid.draw_parts;
			cache.drawn = laid.drawn;
			cache.offsets = laid.offsets;
			cache.gpu_scene.clusters.rebuild(&mut cache.instances);
			cache.gpu_scene.dirty_instances.mark_range(0..cache.instances.len());
			if cache.maps_ready {
				// Reused parts already have resident base-0 maps (immutable once held); only check newly prepared parts' draws.
				new_draw_indices.clear();
				for &pos in &full_reprepare {
					let first_draw = cache.offsets[pos].1 as usize;
					let count = parts[pos].draws.len();
					new_draw_indices.extend(first_draw..first_draw + count);
				}
			}
		} else if !dirty_inst_indices.is_empty() {
			cache.gpu_scene.clusters.update_dirty(&mut cache.instances, &dirty_inst_indices, &mut cache.gpu_scene.dirty_instances);
		}

		// 4. Detail normal maps check (only when pre-2022 materials).
		if !scene.materials.use_2022 && !cache.any_detail_lobe && (layout_changed || !full_reprepare.is_empty()) && cache.instances.iter().any(|inst| inst.lobe[2] > 0.0) {
			cache.any_detail_lobe = true;
			detail_maps = self.draw_detail_maps(&mut stats.missing);
		}

		// 5. Incremental bit-exact framing bounds + resident material maps check.
		let bounds = if !same_len {
			cache.bounds_cache = BoundsCache::from_scene(scene, &cache.drawn);
			cache.bounds_cache.bounds
		} else {
			cache.bounds_cache.update_dirty(scene, &cache.drawn, &bounds_dirty)
		};
		if !defer_maps {
			if !cache.maps_ready {
				// `ClipKept::live()` (`whole_maps == true`) always loads textures whole and never uses
				// feedback residency, so skip the expensive `worth_feedback` scan and mark ready once loaded.
				let load_whole = clip.whole_maps
					|| !residency::worth_feedback(&draws, &cache.instances, views, bounds, self.residency_from.load(std::sync::atomic::Ordering::Relaxed));
				if load_whole {
					let mut seen = std::collections::HashSet::new();
					let whole: Vec<(&Arc<resources::GpuTexture>, u32)> = draws
						.iter()
						.flat_map(|draw| draw.material.maps.iter().flatten())
						.filter(|map| map.id != 0 && map.held().is_none_or(|held| held.base > 0) && seen.insert(map.id))
						.map(|map| (map, 0))
						.collect();
					// (a frame the GPU has no room for leaves them at the levels they hold, read again next frame)
					if whole.is_empty() || self.read_maps(&whole, scene, stats, clip.room_degrades)? {
						cache.maps_ready = true;
					}
				}
			} else if !new_draw_indices.is_empty() {
				let mut seen = std::collections::HashSet::new();
				let whole: Vec<(&Arc<resources::GpuTexture>, u32)> = new_draw_indices
					.iter()
					.flat_map(|&idx| draws[idx].material.maps.iter().flatten())
					.filter(|map| map.id != 0 && map.held().is_none_or(|held| held.base > 0) && seen.insert(map.id))
					.map(|map| (map, 0))
					.collect();
				if !whole.is_empty() && !self.read_maps(&whole, scene, stats, clip.room_degrades)? {
					// (every map not whole read again next frame)
					cache.maps_ready = false;
				}
			}
		}

		// 6. Sync dirty ranges to the persistent `InstanceData` GPU storage buffer.
		let instance_buffer = cache.gpu_scene.sync_instances(&self.gpu, &cache.instances);

		// 7. Light grid: skip completely when no dirty part is a lightgrid filler and sun/global_shadows unchanged.
		let light_grid_start = Instant::now();
		let grid_sun = (scene.environment.global_shadows && light_grid_enabled()).then(|| grid_sun_for(scene, views, bounds)).flatten();
		let light_box = light_box::first(scene, views, bounds, Some(&clip.light_boxes));
		let lit = scene.environment.global_shadows && light_grid_enabled();
		let wanted = lit.then_some((light_box, grid_sun.is_some()));
		let place = || wanted.and_then(|(light_box, sun)| lightgrid::place_in(scene, light_box, sun));
		let moved = light_box.is_some() && !filler_touched && grid_for != wanted && place() != grid_place;
		let need_grid = scene.environment.global_shadows != cache.last_global_shadows || grid_sun != cache.last_grid_sun || filler_touched || moved;
		if need_grid {
			let grid = if !scene.environment.global_shadows || !light_grid_enabled() {
				cache.grid = None;
				grid_place = None;
				None
			} else if super::resident_grid_enabled() {
				cache.grid = super::resident_grid_with_prewarm(&self.gpu, lease, Some(&self.prewarm), scene, grid_sun, light_box, cache.grid.take());
				grid_place = cache.grid.as_ref().map(|grid| grid.state.place());
				cache.grid.as_ref().map(|grid| grid.drawn.clone())
			} else {
				grid_place = place();
				self.light_grid(scene, lease, grid_sun, light_box, true)
			};
			light_grid = grid.as_ref().map(|g| (g.view.clone(), g.origin, g.size, g.sun));
			light_grid_texture = grid.as_ref().map(|g| g.texture.clone());
			if let Some(texture) = &light_grid_texture {
				lease.hand_out(texture);
			}
			cache.last_grid_sun = grid_sun;
			cache.last_global_shadows = scene.environment.global_shadows;
		}
		stats.light_grid_ms = light_grid_start.elapsed().as_secs_f64() * 1000.0;

		let instance_count = cache.instances.len().max(1);
		let no_lights = cache.no_lights.clone();
		let organic_changed = organic_noise.is_some() != prev_had_organic;
		let prepared_geom = Arc::new(prepared::PreparedGeometry {
			draws,
			instances: instance_buffer,
			no_lights,
			light_grid,
			light_grid_texture,
			grid_for: wanted,
			grid_place,
			bounds,
			organic_noise,
			surface_maps,
			detail_maps,
			part_draws,
			parts,
			draw_parts,
			instance_count,
			bytes: 0,
			held: 0,
			missing: Vec::new(),
			families: if full_reprepare.is_empty() && !layout_changed { prev_families } else { std::sync::OnceLock::new() },
			local_fillers: if local_filler_touched { Arc::new(std::sync::OnceLock::new()) } else { prev_local_fillers },
			frame_views: if organic_changed { Arc::new(std::sync::OnceLock::new()) } else { prev_frame_views },
		});
		cache.geometry = prepared_geom.clone();
		*clip.live_cache.lock() = Some(cache);
		Ok(Some(prepared_geom))
	}
}

