# Where the files of r-object's library are now

The library was one crate, `crates/r-object`, and is several now ([layout.md](layout.md)). Its files stayed in `crates/r-object/src`, and every public path `r_object::...` is as it was. Two things changed: a file belongs to one of the crates now, and some files gave a part of themselves to a file beside them, because another crate needs that part.

A patch from before the change mostly still applies to the files in the second table. For a file in the first table, look for the function in the file itself, then in its parts. Paths are under `crates/r-object/src`; the crate `-draw` is `crates/r-object-draw`.

## Files with a part elsewhere

| File before | Where it is now | Its parts |
| --- | --- | --- |
| `audio_tests.rs` | `audio/tests.rs`, `-tests-parts` |  |
| `cost/memory.rs` | `-cost` | `cost/memory/tests.rs` (`-tests-parts`) |
| `cost/mod.rs` | `-cost` | `cost/in_draw.rs` (`-draw`), `cost/in_scene.rs` (`-scene`) |
| `job.rs` | `-video` | `job/in_scene.rs` (`-scene`) |
| `lib.rs` | `r-object` | `in_base.rs` (`-base`), `in_top.rs` (`r-object`) |
| `mp4.rs` | `-base` | `mp4/tests.rs` (`-tests-scene`) |
| `render/ao.rs` | `-light` | `render/ao/tests.rs` (`-tests-parts`) |
| `render/beams.rs` | `-effects` | `render/beams/in_draw.rs` (`-draw`), `render/beams/in_render.rs` (`-render`), `render/beams/tests.rs` (`-tests-parts`) |
| `render/bloom.rs` | `-light` | `render/bloom/tests.rs` (`-tests-parts`) |
| `render/chrome.rs` | `-effects` | `render/chrome/tests.rs` (`-tests-scene`) |
| `render/composite.rs` | `-effects` | `render/composite/in_draw.rs` (`-draw`), `render/composite/in_render.rs` (`-render`), `render/composite/tests.rs` (`-tests-parts`) |
| `render/detail.rs` | `-render` | `render/detail/in_draw.rs` (`-draw`), `render/detail/in_effects.rs` (`-effects`), `render/detail/tests.rs` (`-tests-parts`) |
| `render/environment.rs` | `-draw` | `render/environment/in_scene.rs` (`-scene`) |
| `render/geometry.rs` | `-draw` | `render/geometry/tests.rs` (`-tests-parts`) |
| `render/gpu.rs` | `-draw` | `render/gpu/cache_tests.rs` (`-tests-parts`) |
| `render/gpu_scene.rs` | `-draw` | `render/gpu_scene/tests.rs` (`-tests-parts`) |
| `render/guis.rs` | `-effects` | `render/guis/in_render.rs` (`-render`), `render/guis/tests.rs` (`-tests-parts`) |
| `render/highlights.rs` | `-light` | `render/highlights/tests.rs` (`-tests-parts`) |
| `render/ids.rs` | `-draw` | `render/ids/tests.rs` (`-tests-parts`) |
| `render/indirect.rs` | `-light` | `render/indirect/tests.rs` (`-tests-parts`) |
| `render/kept_shadows.rs` | `-effects` | `render/kept_shadows/in_render.rs` (`-render`), `render/kept_shadows/tests.rs` (`-tests-parts`) |
| `render/levels.rs` | `-light` | `render/levels/tests.rs` (`-tests-parts`) |
| `render/light_box.rs` | `-draw` | `render/light_box/tests.rs` (`-tests-parts`) |
| `render/lightgrid.rs` | `-light` | `render/lightgrid/in_scene.rs` (`-scene`), `render/lightgrid/tests.rs` (`-tests-parts`) |
| `render/live_gpu.rs` | `-render` | `render/live_gpu/in_effects.rs` (`-effects`), `render/live_gpu/in_scene.rs` (`-scene`), `render/live_gpu/tests.rs` (`-tests-parts`) |
| `render/megabuffer.rs` | `-draw` | `render/megabuffer/tests.rs` (`-tests-parts`) |
| `render/mod.rs` | `-render` | `render/adornment_tests.rs` (`-tests-render`), `render/blend_order_tests.rs` (`-tests-render`), `render/camera_reuse_tests.rs` (`-tests-render`), `render/composited_body_part_tests.rs` (`-tests-render`), `render/coplanar_tests.rs` (`-tests-render`), `render/decal_uv_tests.rs` (`-tests-render`), `render/gate_tests.rs` (`-tests-render`), `render/in_base.rs` (`-base`), `render/in_draw.rs` (`-draw`), `render/in_light.rs` (`-light`), `render/in_scene.rs` (`-scene`), `render/joint_and_fallback_tests.rs` (`-tests-render`), `render/lighting_style_tests.rs` (`-tests-render`), `render/offset_tests.rs` (`-tests-render`), `render/pipeline_tests.rs` (`-tests-render`), `render/point_light_shadow_tests.rs` (`-tests-render`), `render/reflectance_tests.rs` (`-tests-render`), `render/shadow_caster_tests.rs` (`-tests-render`), `render/shadow_cutout_tests.rs` (`-tests-render`), `render/sky_tests.rs` (`-tests-render`), `render/star_tests.rs` (`-tests-render`), `render/surface_light_shadow_tests.rs` (`-tests-render`), `render/surface_tests.rs` (`-tests-render`), `render/tint_mask_tests.rs` (`-tests-render`), `render/ungenerated_appearance_tests.rs` (`-tests-render`), `render/variant_refusal_tests.rs` (`-tests-render`), `render/vertex_colour_tests.rs` (`-test-kit`), `render/viewport_frame_tests.rs` (`-tests-render`) |
| `render/nv12.rs` | `-light` | `render/nv12/tests.rs` (`-tests-parts`) |
| `render/particles.rs` | `-effects` | `render/particles/in_draw.rs` (`-draw`), `render/particles/in_light.rs` (`-light`), `render/particles/in_render.rs` (`-render`), `render/particles/in_scene.rs` (`-scene`), `render/particles/tests.rs` (`-tests-parts`) |
| `render/pipelines.rs` | `-draw` | `render/pipelines/tests.rs` (`-tests-parts`) |
| `render/post.rs` | `-light` | `render/post/tests.rs` (`-tests-parts`) |
| `render/prepared.rs` | `-light` | `render/prepared/clip_tests.rs` (`-tests-parts`), `render/prepared/retry_tests.rs` (`-tests-parts`), `render/prepared/tests.rs` (`-tests-parts`) |
| `render/prewarm.rs` | `-effects` | `render/prewarm/tests.rs` (`-tests-parts`) |
| `render/r_interface.rs` | `-gui` | `render/r_interface/tests.rs` (`-tests-parts`) |
| `render/recorded_mesh_sort_tests.rs` | `-tests-docs` | `render/recorded_mesh_sort_tests/in_test_kit.rs` (`-test-kit`) |
| `render/residency.rs` | `-render` | `render/residency/in_draw.rs` (`-draw`), `render/residency/in_effects.rs` (`-effects`), `render/residency/tests.rs` (`-tests-parts`) |
| `render/reuse.rs` | `-draw` | `render/reuse/tests.rs` (`-tests-parts`) |
| `render/shader_dir.rs` | `-draw` | `render/shader_dir/tests.rs` (`-tests-parts`) |
| `render/skinning.rs` | `-effects` | `render/skinning/in_draw.rs` (`-draw`), `render/skinning/in_render.rs` (`-render`), `render/skinning/in_scene.rs` (`-scene`), `render/skinning/tests.rs` (`-tests-parts`) |
| `render/streaming.rs` | `-render` | `render/streaming/tests.rs` (`-tests-render`) |
| `render/texels.rs` | `-draw` | `render/texels/in_render.rs` (`-render`), `render/texels/tests.rs` (`-tests-parts`) |
| `render/texture_files.rs` | `-effects` | `render/texture_files/in_draw.rs` (`-draw`), `render/texture_files/in_render.rs` (`-render`), `render/texture_files/tests.rs` (`-tests-parts`) |
| `render/trails.rs` | `-effects` | `render/trails/in_render.rs` (`-render`) |
| `render/vfx_docs_tests.rs` | `-tests-docs` | `render/vfx_docs_tests/in_test_kit.rs` (`-test-kit`) |
| `render/voxel_field.rs` | `-light` | `render/voxel_field/tests.rs` (`-tests-parts`) |
| `scene/adornments.rs` | `-scene` | `scene/adornments/tests.rs` (`-tests-scene`) |
| `scene/bones.rs` | `-scene` | `scene/bones/tests.rs` (`-tests-scene`) |
| `scene/chrome.rs` | `-scene` | `scene/chrome/in_playback.rs` (`-playback`), `scene/chrome/tests.rs` (`-tests-scene`) |
| `scene/collision.rs` | `-scene` | `scene/collision/tests.rs` (`-tests-scene`) |
| `scene/constraints.rs` | `-scene` | `scene/constraints/tests.rs` (`-tests-scene`) |
| `scene/extract.rs` | `-extract` | `scene/extract/in_scene.rs` (`-scene`), `scene/extract/mesh_type.rs` (`-scene`) |
| `scene/guis.rs` | `-extract` | `scene/guis/in_scene.rs` (`-scene`) |
| `scene/legacy.rs` | `-extract` | `scene/legacy/in_scene.rs` (`-scene`) |
| `scene/live.rs` | `-extract` | `scene/live/tests.rs` (`-tests-scene`) |
| `scene/live_terrain_tests.rs` | `scene/live/terrain_tests.rs`, `-tests-scene` |  |
| `scene/load.rs` | `-scene` | `scene/load/tests.rs` (`-tests-scene`) |
| `scene/playback.rs` | `-playback` | `scene/playback/in_scene.rs` (`-scene`), `scene/playback/in_tests_scene.rs` (`-tests-scene`), `scene/playback/moments.rs` (`-tests-scene`), `scene/playback/tests.rs` (`-tests-scene`) |
| `scene/playback/live.rs` | `-playback` | `scene/playback/live/zoom_tests.rs` (`-tests-scene`) |
| `scene/terrain_own_tests.rs` | `scene/terrain/tests/own.rs`, `-tests-scene` |  |
| `scene/terrain_tests.rs` | `scene/terrain/tests.rs`, `-tests-scene` |  |
| `service/mod.rs` | `-service` | `service/in_base.rs` (`-base`), `service/in_draw.rs` (`-draw`) |
| `studio/calibrate.rs` | `-calibrate` | `studio/calibrate/in_calibrate_scenes.rs` (`-calibrate-scenes`), `studio/calibrate/in_compare.rs` (`-compare`) |
| `studio/calibrate/attacks.rs` | `-compare` | `studio/calibrate/attacks/in_calibrate_scenes.rs` (`-calibrate-scenes`) |
| `studio/calibrate/geometry.rs` | `-calibrate` | `studio/calibrate/geometry/in_calibrate_scenes.rs` (`-calibrate-scenes`) |
| `studio/calibrate/guis.rs` | `-calibrate` | `studio/calibrate/guis/in_compare.rs` (`-compare`) |
| `studio/calibrate/particles.rs` | `-calibrate-scenes` | `studio/calibrate/particles/in_compare.rs` (`-compare`) |
| `studio/calibrate/timeline.rs` | `-calibrate-scenes` | `studio/calibrate/timeline/in_compare.rs` (`-compare`) |
| `studio/compare.rs` | `-compare` | `studio/compare/in_calibrate_scenes.rs` (`-calibrate-scenes`) |
| `video.rs` | `-video` | `video/in_playback.rs` (`-playback`), `video/in_render.rs` (`-render`), `video/tests.rs` (`-tests-parts`) |

## Files as they were

| Crate | Files |
| --- | --- |
| `r-object` | `main.rs` |
| `r-object-base` | `apng.rs`, `budget.rs`, `clean.rs`, `lod.rs`, `mixer_rules.rs`, `nvenc.rs`, `output.rs`, `par.rs`, `script.rs`, `x264.rs`; `service/`: `http.rs`, `token.rs` |
| `r-object-calibrate` | `studio/calibrate/`: `bloom.rs`, `legacy.rs`, `lightgrid.rs`, `post.rs`, `scroll.rs`, `shadows.rs`, `trails.rs` |
| `r-object-calibrate-scenes` | `studio/calibrate/`: `characters.rs`, `environment.rs`, `lights.rs` |
| `r-object-compare` | `scene/`: `session.rs`; `scene/session/`: `property.rs`; `studio/calibrate/`: `exposure.rs`, `sweep.rs`; `studio/`: `capture.rs`, `control.rs`, `evidence.rs`, `export.rs`, `mcp.rs`, `mod.rs`, `place.rs`; `studio/compare/`: `camera_readback_tests.rs`, `quality_tests.rs`; `studio/control/`: `tests.rs`; `studio/evidence/`: `tests.rs` |
| `r-object-cost` | `cost/`: `agent.rs`, `attribute.rs`, `canvas.rs`, `edits.rs`, `findings.rs`, `grid.rs`, `ids.rs`, `images.rs`, `pixels.rs`, `prices.rs`, `report.rs`, `studio.rs`, `timeline.rs`; `inspect.rs` |
| `r-object-draw` | `cost/`: `cull.rs`, `meshes.rs`; `render/`: `clouds.rs`, `culling.rs`, `downloads.rs`, `gpu_lost.rs`, `light_clusters.rs`, `materials.rs`, `organic_noise.rs`, `own_art.rs`, `own_sky.rs`, `plastic_grain.rs`, `profile.rs`, `renderdoc.rs`, `resources.rs`, `runs.rs`, `surface_atlas.rs`, `texture_pack.rs`, `wang_index.rs`; `render/clouds/`: `generic.rs`, `own.rs` |
| `r-object-effects` | `render/skinning/`: `facs.rs` |
| `r-object-extract` | `scene/extract/`: `kept.rs`; `scene/`: `typed_delta.rs` |
| `r-object-gui` | `render/`: `gui_files.rs`, `gui_fit.rs`, `gui_letters.rs` |
| `r-object-light` | `render/`: `kept_skies.rs`, `shadow_reuse.rs` |
| `r-object-playback` | `scene/playback/`: `live_emitters.rs`; `scene/terrain/`: `live.rs` |
| `r-object-render` | `render/`: `readback.rs` |
| `r-object-scene` | `quality.rs`; `render/`: `camera.rs`; `scene/`: `beams.rs`, `build.rs`, `camera.rs`, `character.rs`, `environment.rs`, `follow.rs`, `mod.rs`, `nonfinite.rs`, `particles.rs`, `props.rs`, `terrain.rs`, `trails.rs`; `scene/terrain/`: `old_materials.rs` |
| `r-object-service` | `service/`: `client.rs`, `warm.rs` |
| `r-object-test-kit` | `render/`: `docs_light_tests.rs`, `docs_meshes_tests.rs`, `docs_parts_tests.rs`, `documented_tests.rs`, `fixture_state.rs`, `plain_frames.rs`, `recorded_pictures.rs`, `recorded_scenes.rs` |
| `r-object-tests-docs` | `render/`: `camera_docs_tests.rs`, `docs_light_source_tests.rs`, `docs_lighting_tests.rs`, `docs_material_tests.rs`, `docs_post_tests.rs`, `docs_sky_tests.rs`, `docs_surfaces_tests.rs`, `gaps_tests.rs`, `particle_docs_tests.rs`, `recorded_cells.rs`, `recorded_cells_tests.rs`, `recorded_effect_cells_tests.rs`, `surface_rule_tests.rs`, `terrain_docs_tests.rs`, `world_docs_tests.rs`; `render/docs_material_tests/`: `base_materials.rs`, `mapped_reflections.rs`, `mirror_scope.rs`, `newer_materials.rs`; `render/docs_surfaces_tests/`: `mapped_reflections.rs`; `render/terrain_docs_tests/`: `mapped_reflections.rs`, `projection.rs` |
| `r-object-tests-recorded` | `render/`: `recorded_adornments_tests.rs`, `recorded_beams_tests.rs`, `recorded_blur_tests.rs`, `recorded_camera_tests.rs`, `recorded_clothing_tests.rs`, `recorded_decals_tests.rs`, `recorded_effects_tests.rs`, `recorded_faces.rs`, `recorded_far_tile_tests.rs`, `recorded_finish_tests.rs`, `recorded_forcefield_depth_tests.rs`, `recorded_gui_tests.rs`, `recorded_light_sources_tests.rs`, `recorded_light_tests.rs`, `recorded_lighting_tests.rs`, `recorded_materials_tests.rs`, `recorded_mesh_cull_tests.rs`, `recorded_mesh_uv_tests.rs`, `recorded_meshes_tests.rs`, `recorded_mirror_tests.rs`, `recorded_mixed_lights_tests.rs`, `recorded_name_tag_tests.rs`, `recorded_parts_tests.rs`, `recorded_post_tests.rs`, `recorded_sky_tests.rs`, `recorded_statement_tests.rs`, `recorded_sun_tests.rs`, `recorded_terrain_tests.rs`, `recorded_tricks_faces_tests.rs`, `recorded_tricks_tests.rs`, `recorded_truss_tests.rs`, `recorded_water_tests.rs`, `recorded_world_tests.rs` |
| `r-object-tests-render` | `render/`: `cutout_depth_tests.rs`, `direct_light_tests.rs`, `glass_highlight_tests.rs`, `glass_tests.rs`, `internal_tests.rs`, `local_light_tests.rs`, `mobile_tests.rs`, `neon_mesh_tests.rs`, `post_tests.rs`, `quality_tests.rs`, `recorded_decal_material_tests.rs`, `recorded_decal_order_tests.rs`, `recorded_emitter_order_tests.rs`, `recorded_forcefield_decal_tests.rs`, `scene_step_tests.rs`, `sky_image_tests.rs`, `sun_shadow_tests.rs`, `texture_alpha_tests.rs`, `tone_tests.rs` |
| `r-object-tests-scene` | `scene/`: `docs_light_tests.rs`, `documented_tests.rs`; `scene/session/`: `tests.rs` |
| `r-object-video` | `audio.rs`, `lint.rs`, `viewport.rs` |
