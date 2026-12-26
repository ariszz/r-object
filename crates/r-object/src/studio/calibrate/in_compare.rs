//! What the crate `compare` has of `studio::calibrate`, which itself is in `calibrate`

use super::*;
use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use crate::render::Renderer;
use crate::render::ViewRequest;
use crate::render::camera::Camera;
use glam::Vec3;
use serde::Serialize;
use std::path::Path;
use super::super::CaptureStudio;
use super::super::compare::CaptureSession;
use super::super::compare::derived_images;
use super::super::evidence::Evidence;
use super::super::evidence::Picture;

#[derive(Serialize)]
struct RunResult {
	label: String,
	capture: Evidence,
	environment: serde_json::Value,
	camera: [f32; 12],
	fov: f32,
	samples: Vec<Sample>,
}

pub(crate) fn project(camera: &Camera, width: u32, height: u32, point: Vec3) -> Option<[f32; 2]> {
	let clip = camera.view_projection(width as f32 / height as f32) * point.extend(1.0);
	if clip.w <= 0.0 {
		return None;
	}
	let ndc = clip.truncate() / clip.w;
	Some([(ndc.x * 0.5 + 0.5) * width as f32, (0.5 - ndc.y * 0.5) * height as f32])
}

/// For live runs, r-object's mean image over its setup's `seeds` snapshots (each emitter's seed varied).
#[cfg(windows)]
fn mean_renders(setup: &particles::Setup, renderer: &Renderer, scene: &scene::Scene, request: &ViewRequest, dir: &Path) -> Result<()> {
	if setup.seeds == 0 {
		return Ok(());
	}
	let mut sum: Vec<f32> = Vec::new();
	let (mut width, mut height) = (0, 0);
	for index in 0..setup.seeds {
		let mut scene = scene.clone();
		for emitter in &mut scene.particles {
			emitter.seed ^= (index as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
		}
		let (images, _) = renderer.render(&scene, std::slice::from_ref(request))?;
		let image = images.into_iter().next().context("no image")?;
		(width, height) = (image.width, image.height);
		if sum.is_empty() {
			sum = vec![0.0; image.rgba.len()];
		}
		for (total, &value) in sum.iter_mut().zip(&image.rgba) {
			*total += value as f32;
		}
	}
	let mean: Vec<u8> = sum.iter().map(|total| (total / setup.seeds as f32).round() as u8).collect();
	output::write_png(&dir.join("r-object-mean.png"), width, height, &mean, true)
}

#[cfg(windows)]
pub fn run(renderer: &Renderer, experiment: Experiment, out: &Path) -> Result<()> {
	// long exposures play and average a whole timeline (exposure.rs)
	if let Some(exposure) = exposure::get(&experiment.name) {
		return exposure::run(renderer, experiment, &exposure, out);
	}
	// effect sweeps play their batches themselves (sweep.rs)
	if let Some(spec) = sweep::get(&experiment.name) {
		return sweep::run(renderer, &spec, out);
	}
	let bytes = experiment.model.to_rbxm()?;
	let setup = setup_script(&experiment.model);
	let document = experiment.model.into_document();
	let mut base_scene = scene::extract::extract(&document);
	let bounds = base_scene.framing_bounds();
	// R_OBJECT_RERENDER=1: r-object's side alone, against each run's studio.png from its last capture
	let rerender = std::env::var_os("R_OBJECT_RERENDER").is_some();
	let write_comparison = if rerender { super::super::compare::write_render } else { super::super::compare::write_comparison };
	let mut studio = match super::super::compare::offline_studio() {
		None if !rerender => Some(CaptureStudio::measured(None)?),
		_ => None,
	};
	// captured at edit quality 21, read back, as `r-object compare` captures; put back when the capture Studio drops
	if let Some(studio) = studio.as_mut() {
		studio.set_capture_quality(None)?;
	}
	let mut session = match studio.as_mut() {
		Some(studio) => CaptureSession::start(studio, &bytes)?,
		None => CaptureSession::offline(&bytes, &super::super::compare::offline_studio().unwrap_or_default()),
	};
	session.key_quality(None);
	if !rerender {
		output::write_atomic(&out.join("model.rbxm"), &bytes)?;
	}
	base_scene.materials.use_2022 = session.materials_2022;
	// offline the setup is part of the model the capture cache keys on
	if let Some(code) = &setup
		&& let Some(studio) = session.studio.as_mut()
	{
		let result = studio.luau(code).context("running the experiment's setup Luau")?;
		eprintln!("r-object: calibrate {}: setup {}", experiment.name, result.trim());
	}
	let (width, height) = (session.width, session.height);
	let mut results = Vec::new();
	// `R_OBJECT_CALIBRATE_FILTER=a,b`: only the runs whose label contains one of these
	let filter: Vec<String> = std::env::var("R_OBJECT_CALIBRATE_FILTER").map(|text| text.split(',').map(str::to_string).filter(|part| !part.is_empty()).collect()).unwrap_or_default();
	for run in &experiment.runs {
		if !filter.is_empty() && !filter.iter().any(|part| run.label.contains(part.as_str())) {
			continue;
		}
		session.set_environment(&run.environment)?;
		let camera = run.camera.place(bounds, width, height);
		let directory = out.join(&run.label);
		// timeline runs play in Studio frame by frame; r-object draws the frame Studio showed
		if let Some(timeline) = timeline::get(&experiment.name, &run.label) {
			let document = scene::load::read_bytes(&bytes)?;
			let key = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ *byte as u64).wrapping_mul(0x100_0000_01b3));
			let Picture { rgba: captured, companion, origin, .. } = timeline::capture(&mut session, &camera, &timeline, &document, key, run.environment.exposure_compensation, rerender.then_some(&directory))?;
			let times = companion.context("missing timeline frame record")?;
			let record: timeline::Captured = serde_json::from_slice(&times)?;
			// R_OBJECT_BASELINE=playback: the model as authored, what r-object drew before playbacks
			let mut scene = if baseline_has("playback") { scene::extract::extract(&scene::load::read_bytes(&bytes)?) } else { timeline::scene(&bytes, &timeline, &record)? };
			// R_OBJECT_BASELINE=scroll: beams at rest, as before they scrolled
			if baseline_has("scroll") {
				for beam in &mut scene.beams {
					beam.texture_offset = 0.0;
				}
			}
			scene.environment = run.environment.clone();
			baseline(&mut scene.environment);
			scene.materials.use_2022 = session.materials_2022;
			let request = captured_view(&camera, width, height, session.gui_scale);
			let (images, stats) = renderer.render(&scene, std::slice::from_ref(&request))?;
			for missing in &stats.missing {
				eprintln!("r-object: calibrate {}/{}: missing {missing}", experiment.name, run.label);
			}
			let mut image = images.into_iter().next().context("no image")?;
			timeline::blank(&mut image.rgba, width, timeline::marker_rect(&camera, width, height));
			if !rerender {
				output::write_atomic(&directory.join("playback.json"), serde_json::to_string_pretty(&timeline.playback)?.as_bytes())?;
				output::write_atomic(&directory.join("studio.json"), &times)?;
			}
			write_comparison(&directory, width, height, &captured, &image.rgba, derived_images())?;
			origin.save(&directory)?;
			// the same without particles, trails and beams: what the effects add (vfx_metrics.py)
			let mut bare = scene.clone();
			bare.particles.clear();
			bare.trails.clear();
			bare.beams.clear();
			let (images, _) = renderer.render(&bare, std::slice::from_ref(&request))?;
			if let Some(mut background) = images.into_iter().next() {
				timeline::blank(&mut background.rgba, width, timeline::marker_rect(&camera, width, height));
				output::write_png(&directory.join("background.png"), width, height, &background.rgba, true)?;
			}
			eprintln!("r-object: calibrate {}/{}: frame at {:.4} s ({} frames)", experiment.name, run.label, record.time, record.frames.len());
			results.push(RunResult {
				label: run.label.clone(),
				capture: origin.report(renderer, &request)?,
				environment: environment_json(&run.environment),
				camera: camera.cframe_components(),
				fov: camera.fov,
				samples: Vec::new(),
			});
			continue;
		}
		// particle runs emit and freeze their particles first (r-object gets the same as bursts), with the
		// camera already on them: Studio does not age particles it does not see
		let setup = particles::setup(&experiment.name, &run.label);
		if let Some(setup) = &setup {
			session.key_setup(&setup.luau);
		}
		let Picture { rgba: captured, attempts, origin, .. } = if rerender {
			session.rerender(&directory, &camera, false)?
		} else {
			session.capture(&camera, setup.as_ref().map(|setup| setup.luau.as_str()), burst(&experiment.name).is_some())?
		};
		let mut scene = base_scene.clone();
		scene.materials.use_2022 = session.materials_2022;
		scene.environment = run.environment.clone();
		baseline(&mut scene.environment);
		if let Some(setup) = &setup {
			setup.apply(&mut scene);
		}
		// the camera Studio captured from, exactly (r-object's own framing widens the bounds by what
		// meshes draw)
		let request = captured_view(&camera, width, height, session.gui_scale);
		let (images, stats) = renderer.render(&scene, std::slice::from_ref(&request))?;
		for missing in &stats.missing {
			eprintln!("r-object: calibrate {}/{}: missing {missing}", experiment.name, run.label);
		}
		for warning in &stats.warnings {
			eprintln!("r-object: calibrate {}/{}: {warning}", experiment.name, run.label);
		}
		let image = images.into_iter().next().context("no image")?;
		write_comparison(&directory, width, height, &captured, &image.rgba, derived_images())?;
		origin.save(&directory)?;
		// `R_OBJECT_CALIBRATE_SOURCE=1`: what r-object's bloom reads, the exposed radiance x without the tone
		// curve, as √(x / 16) and √(x / 2) (`linear16.png`, `linear2.png`; tools/analysis/bloom_fit.py)
		if std::env::var_os("R_OBJECT_CALIBRATE_SOURCE").is_some() {
			for scale in [16u32, 2] {
				let request = ViewRequest { linear_scale: Some(1.0 / scale as f32), ..request.clone() };
				let (images, _) = renderer.render(&scene, std::slice::from_ref(&request))?;
				let image = images.into_iter().next().context("no image")?;
				output::write_png(&out.join(&run.label).join(format!("linear{scale}.png")), width, height, &image.rgba, true)?;
			}
		}
		// random particles: r-object's mean over several snapshots, against Studio's burst of frames
		if let Some(setup) = &setup {
			mean_renders(setup, renderer, &scene, &request, &out.join(&run.label))?;
		}
		// offline the frames of the last run with a Studio stay
		if let Some((count, interval)) = burst(&experiment.name)
			&& session.studio.is_some()
		{
			let frames = session.capture_frames(&camera, count, interval)?;
			let mut pixels = blake3::Hasher::new();
			for (index, (_, frame)) in frames.iter().enumerate() {
				pixels.update(frame);
				output::write_png(&directory.join(format!("frame{index}.png")), width, height, frame, true)?;
			}
			let times: Vec<f64> = frames.iter().map(|(time, _)| *time).collect();
			let times = serde_json::to_vec(&times)?;
			let burst = session.new_origin(&camera, pixels.finalize().as_bytes(), Some(&times))?;
			output::write_atomic(&directory.join("frames.json"), &times)?;
			output::write_json_atomic(&directory.join("frames.capture.json"), &burst.report(renderer, &request)?, true)?;
		}
		let mut samples = Vec::new();
		for probe in &experiment.probes {
			let Some(pixel) = project(&camera, width, height, Vec3::from(probe.position)) else {
				continue;
			};
			samples.push(Sample {
				probe: probe.label.clone(),
				pixel,
				studio: sample(&captured, width, height, pixel[0], pixel[1], 3),
				r_object: sample(&image.rgba, width, height, pixel[0], pixel[1], 3),
				inputs: probe.inputs.clone(),
			});
		}
		eprintln!("r-object: calibrate {}/{}: {} captures, {} samples", experiment.name, run.label, attempts, samples.len());
		results.push(RunResult {
			label: run.label.clone(),
			capture: origin.report(renderer, &request)?,
			environment: environment_json(&run.environment),
			camera: camera.cframe_components(),
			fov: camera.fov,
			samples,
		});
	}
	output::write_atomic(&out.join("samples.json"), serde_json::to_string_pretty(&results)?.as_bytes())?;
	Ok(())
}

pub fn experiment(name: &str) -> Result<Experiment> {
	Ok(match name {
		"atmosphere-sky" => environment::atmosphere_sky(),
		"atmosphere-haze" => environment::atmosphere_haze(),
		"atmosphere-glare" => environment::atmosphere_glare(),
		"atmosphere-altitude" => environment::atmosphere_altitude(),
		"atmosphere-objects" => environment::atmosphere_objects(),
		"atmosphere-objects2" => environment::atmosphere_objects2(),
		"atmosphere-mips" => environment::atmosphere_mips(),
		"atmosphere-night-glare" => environment::atmosphere_night_glare(),
		"fog" => environment::fog(),
		"fog-near" => environment::fog_near(),
		"tone-toe" => environment::tone_toe(),
		"dawn-tint" => environment::dawn_tint(),
		"shift-diffuse" => environment::shift_diffuse(),
		"atmosphere-shift" => environment::atmosphere_shift(),
		"sun-shift" => environment::sun_shift(),
		"sky-elements" => environment::sky_elements(),
		"sky-time" => environment::sky_time(),
		"sky-night" => environment::sky_night(),
		"post-color" => post::post_color(),
		"post-color-extreme" => post::post_color_extreme(),
		"post-color-order" => post::post_color_order(),
		"tone-retro" => post::tone_retro(),
		"post-blur" => post::post_blur(),
		"post-depth" => post::post_depth(),
		"post-depth-effects" => post::post_depth_effects(),
		"post-depth-grid" => post::post_depth_grid(),
		"post-depth-halo" => post::post_depth_halo(),
		"post-depth-blended" => post::post_depth_blended(),
		"post-sunrays" => post::post_sunrays(),
		"post-sunrays-time" => post::post_sunrays_time(),
		"post-sunrays-clock" => post::post_sunrays_clock(),
		"post-sunrays-depth" => post::post_sunrays_depth(),
		"particle-basic" => particles::particle_basic(),
		"particle-orient" => particles::particle_orient(),
		"particle-age" => particles::particle_age(),
		"particle-layers" => particles::particle_layers(),
		"particle-layers-absent" => particles::particle_layers_absent(),
		"particle-order" => particles::particle_order(),
		"particle-motion" => particles::particle_motion(),
		"particle-spread" => particles::particle_spread(),
		"particle-shapes" => particles::particle_shapes(),
		"particle-shape-partial" => particles::particle_shape_partial(),
		"particle-shape-taper" => particles::particle_shape_taper(),
		"particle-shape-ellipse" => particles::particle_shape_ellipse(),
		"particle-cylinder-axis" => particles::particle_cylinder_axis(),
		"particle-overlap" => particles::particle_overlap(),
		"particle-drag" => particles::particle_drag(),
		"particle-spread-frames" => particles::particle_spread_frames(),
		"particle-locked-accel" => particles::particle_locked_accel(),
		"particle-copies" => particles::particle_copies(),
		"particle-drag-accel" => particles::particle_drag_accel(),
		"particle-soft" => particles::particle_soft(),
		"particle-soft-size" => particles::particle_soft_size(),
		"particle-bright" => particles::particle_bright(),
		"particle-bright-gray" => particles::particle_bright_gray(),
		"particle-influence" => particles::particle_influence(),
		"particle-zoffset-near" => particles::particle_zoffset_near(),
		"particle-zoffset-close" => particles::particle_zoffset_close(),
		"particle-faint-stack" => particles::particle_faint_stack(),
		"particle-offscreen" => particles::particle_offscreen(),
		"particle-drag-negative" => particles::particle_drag_negative(),
		"particle-near" => particles::particle_near(),
		"particle-offscreen-reach" => particles::particle_offscreen_reach(),
		"particle-soft-big" => particles::particle_soft_big(),
		"particle-timescale" => particles::particle_timescale(),
		"particle-held-live" => particles::particle_held(false),
		"particle-held-frozen" => particles::particle_held(true),
		"particle-overdraw" => particles::particle_overdraw(),
		"particle-quantize" => particles::particle_quantize(),
		"particle-budget" => particles::particle_budget(),
		"trail-shape" => trails::trail_shape(),
		"trail-shading" => trails::trail_shading(),
		"beam-scroll" => scroll::beam_scroll(),
		"trail-texture" => trails::trail_texture(),
		"trail-life" => trails::trail_life(),
		"legacy-survey" => legacy::legacy_survey(),
		"legacy-far" => legacy::legacy_far(),
		"legacy-far-fire" => legacy::legacy_far_fire(),
		"legacy-fire-look" => legacy::legacy_fire_look(),
		"legacy-sparkles-look" => legacy::legacy_sparkles_look(),
		"legacy-smoke-look" => legacy::legacy_smoke_look(),
		"legacy-forcefield-look" => legacy::legacy_forcefield_look()?,
		"legacy-forcefield-where" => legacy::legacy_forcefield_where()?,
		"legacy-fire-cohort" => legacy::legacy_fire_cohort(),
		"legacy-fire-parts" => legacy::legacy_fire_parts(),
		"legacy-fire-cohort-long" => legacy::legacy_fire_cohort_long(),
		"legacy-fire-flame" => legacy::legacy_fire_flame(),
		"legacy-fire-secondary" => legacy::legacy_fire_secondary(),
		"legacy-fire-steady" => legacy::legacy_fire_steady(),
		"legacy-fire-growth" => legacy::legacy_fire_growth(),
		"legacy-fire-after" => legacy::legacy_fire_after(),
		"legacy-fire-moving" => legacy::legacy_fire_moving(),
		"legacy-fire-blend" => legacy::legacy_fire_blend(),
		"legacy-fire-grid" => legacy::legacy_fire_grid(),
		"legacy-fire-cover" => legacy::legacy_fire_cover(),
		"legacy-fire-pair" => legacy::legacy_fire_pair(),
		"legacy-fire-mean" => legacy::legacy_fire_mean(),
		"legacy-fire-life" => legacy::legacy_fire_life(),
		"legacy-fire-hide" => legacy::legacy_fire_hide(),
		"legacy-sparkles-mean" => legacy::legacy_sparkles_mean(),
		"legacy-sparkles-panel" => legacy::legacy_sparkles_panel(),
		"legacy-smoke-mean" => legacy::legacy_smoke_mean(),
		"legacy-smoke-cohort" => legacy::legacy_smoke_cohort(),
		"legacy-smoke-single" => legacy::legacy_smoke_single(),
		"legacy-smoke-cover" => legacy::legacy_smoke_cover(),
		"legacy-smoke-late" => legacy::legacy_smoke_late(),
		"legacy-smoke-white" => legacy::legacy_smoke_white(),
		"legacy-explosion-ages" => legacy::legacy_explosion_ages(),
		"legacy-explosion-end" => legacy::legacy_explosion_end(),
		"legacy-explosion-live" => legacy::legacy_explosion_live(),
		"legacy-explosion-panel" => legacy::legacy_explosion_panel(),
		"legacy-forcefield-panel" => legacy::legacy_forcefield_panel(),
		other if other.starts_with("legacy-explosion-") && legacy::legacy_explosion_radius(&other["legacy-explosion-".len()..]).is_some() => legacy::legacy_explosion_radius(&other["legacy-explosion-".len()..]).context("legacy-explosion radius")?,
		"legacy-forcefield-mean" => legacy::legacy_forcefield_mean()?,
		"legacy-smoke-stack" => legacy::legacy_stack("smoke").context("legacy stack")?,
		"legacy-sparkles-stack" => legacy::legacy_stack("sparkles").context("legacy stack")?,
		other if other.starts_with("legacy-fire-") && legacy::legacy_fire_scale(&other["legacy-fire-".len()..]).is_some() => legacy::legacy_fire_scale(&other["legacy-fire-".len()..]).context("legacy-fire scale")?,
		other if other.starts_with("vfx-attack:") => attacks::vfx_attack(&other["vfx-attack:".len()..])?,
		other if other.starts_with("vfx-emitter:") => attacks::vfx_emitter(&other["vfx-emitter:".len()..])?,
		other if other.starts_with("exposure:") || other.starts_with("exposure(") => exposure::experiment(other)?,
		other if other.starts_with("vfx-sweep:") => sweep::experiment(&other["vfx-sweep:".len()..])?,
		other if other.starts_with("particle-model:") => particles::particle_model(&other["particle-model:".len()..])?,
		other if other.starts_with("particle-view:") => particles::particle_view(&other["particle-view:".len()..])?,
		"forcefield-levels" => forcefield_levels(),
		"forcefield-blend" => forcefield_blend(),
		"forcefield-angles" => forcefield_angles(),
		"forcefield-shadow" => forcefield_shadow(),
		"forcefield-depth" => forcefield_depth(),
		"forcefield-contact" => forcefield_contact(),
		"forcefield-neon" => forcefield_neon(),
		"forcefield-basics" => forcefield_basics(),
		"forcefield-pattern" => forcefield_pattern(),
		"beam-shape" => beam_shape(),
		"beam-texture" => beam_texture(),
		"beam-color" => beam_color(),
		"beam-brightness" => beam_brightness(),
		"beam-influence" => beam_influence(),
		"beam-ties" => beam_ties(),
		"beam-sequence" => beam_sequence(),
		"beam-order" => beam_order(),
		"beam-sort" => beam_sort(),
		"beam-misc" => beam_misc(),
		"ibl-ground" => ibl_ground(),
		"reflectance" => reflectance(),
		"reflectance-meshes" => reflectance_meshes(),
		"specular-spheres" => specular_spheres(),
		"material-swatches" => material_swatches(),
		"surfaces" => surfaces(),
		"surfaces-shapes" => surfaces_shapes(),
		"highlights" => highlights(),
		"neon-slabs" => neon_slabs(),
		"neon-angles" => neon_angles(),
		"neon-slabs-bloom" => neon_slabs_bloom(),
		"neon-tone" => neon_tone(),
		"tone-top" => tone_top(),
		"bloom-wide" => bloom_wide(),
		"aa-edges-far" => aa_edges(),
		"lightgrid" => lightgrid(),
		"humanoid-phase" => humanoid_phase(),
		"lg-height" => lightgrid::lg_height(),
		"lg-size" => lightgrid::lg_size(),
		"lg-edge" => lightgrid::lg_edge(),
		"lg-specular" => lightgrid::lg_specular(),
		"lg-occupancy" => lightgrid::lg_occupancy(),
		"lg-layer" => lightgrid::lg_layer(),
		"lg-terms" => lightgrid::lg_terms(),
		"lg-sky" => lightgrid::lg_sky(),
		"lg-walls" => lightgrid::lg_walls(),
		"lg-shapes" => lightgrid::lg_shapes(),
		"lg-steps" => lightgrid::lg_steps(),
		"ao-distance" => lightgrid::ao_distance(),
		"ao-far" => lightgrid::ao_far(),
		"ao-fade" => lightgrid::ao_fade(),
		"ao-gap" => lightgrid::ao_gap(),
		"ao-corner" => lightgrid::ao_corner(),
		"ao-scale" => lightgrid::ao_scale(),
		"ao-depth" => lightgrid::ao_depth(),
		"ao-dolly" => lightgrid::ao_dolly(),
		"ao-size" => lightgrid::ao_size(),
		"ao-layers" => lightgrid::ao_layers(),
		"ao-ramps" => lightgrid::ao_ramps(),
		"ao-relief" => lightgrid::ao_relief(),
		"ao-thin" => lightgrid::ao_thin(),
		"ao-sees" => lightgrid::ao_sees(),
		"ao-transparency" => lightgrid::ao_transparency(),
		"material-mapping" => material_mapping(),
		"neon-discs" => neon_discs(),
		"metal-diffuse" => metal_diffuse(),
		"sky-reflection" => sky_reflection(),
		"material-offsets" => material_offsets(),
		"organic-anchor" => organic_anchor(),
		"organic-variant" => organic_variant(),
		"organic-maps" => organic_maps(),
		"organic-slopes" => organic_slopes(),
		"organic-sun" => organic_sun(),
		"tintmask-ramp" => tintmask_ramp()?,
		"tintmask-emission" => tintmask_emission()?,
		"organic-reset" => organic_reset(),
		"organic-uniqueid" => organic_uniqueid(),
		"organic-builtin" => organic_builtin(),
		"meshpart-materials" => meshpart_materials(),
		"material-placement" => material_placement(),
		"material-distance" => material_distance(),
		"material-far" => material_far(),
		"material-depths" => material_depths(),
		"material-tint" => material_tint(),
		"material-zoom" => material_zoom(),
		"material-phase" => material_phase(),
		"material-glass" => material_glass(),
		"sky-faces" => sky_faces(),
		"sky-light" => sky_light(),
		"sky-kernel" => sky_kernel(),
		"shadow-contact" => shadow_contact(),
		"shadow-cascades" => shadows::shadow_cascades(),
		"shadow-cascade-map" => shadows::shadow_cascade_map(),
		"shadow-softness" => shadows::shadow_softness(),
		"shadow-cascade-down" => shadows::shadow_cascade_down(),
		"shadow-texels" => shadows::shadow_texels(),
		"shadow-gap" => shadows::shadow_gap(),
		"sun-sky-mix" => sun_sky_mix(),
		"neon-transparency" => neon_transparency(),
		"neon-colors" => neon_colors(),
		"shadow-steps" => shadow_steps(),
		"bloom-probe" => bloom_probe(),
		"shapes-close" => shapes_close(),
		"specialmesh-sizes" => specialmesh_sizes(),
		"tessellation-ball" => tessellation(0),
		"tessellation-cylinder" => tessellation(2),
		"shadow-edge" => shadow_edge(),
		"sun-board" => sun_board(&[
			(0.25, 0.0),
			(0.5, 0.0),
			(0.75, 0.0),
			(1.0, 0.0),
			(1.5, 0.0),
			(2.0, 0.0),
			(2.5, 0.0),
			(3.0, 0.0),
			(5.0, 0.0),
			(8.0, 0.0),
			(1.0, -2.0),
			(1.0, -1.0),
			(1.0, 1.0),
			(1.0, 2.0),
			(1.0, 3.0),
		]),
		"ambient-cubes" => ambient_cubes(),
		"neon-rows" => neon_rows(),
		"bloom-threshold" => bloom::bloom_threshold(),
		"bloom-size" => bloom::bloom_size(),
		"bloom-colors" => bloom::bloom_colors(),
		"bloom-kernel" => bloom::bloom_kernel(),
		"bloom-effect" => bloom::bloom_effect(),
		"bloom-lines" => bloom::bloom_lines(),
		"bloom-phase" => bloom::bloom_phase(),
		"bloom-dots" => bloom::bloom_dots(),
		"bloom-pairs" => bloom::bloom_pairs(),
		"bloom-shape" => bloom::bloom_shape(),
		"bloom-hue" => bloom::bloom_hue(),
		"neon-cap" => bloom::neon_cap(),
		"bloom-effect-size" => bloom::bloom_effect_size(),
		"light-falloff" => lights::light_falloff(),
		"light-range" => lights::light_range(),
		"light-spot" => lights::light_spot(),
		"light-surface" => lights::light_surface(),
		"light-surface-floor" => lights::light_surface_floor(),
		"light-angle-small" => lights::light_angle_small(),
		"light-surface-apex-small" => lights::light_surface_apex_small(),
		"light-surface-back" => lights::light_surface_back(),
		"light-shadows" => lights::light_shadows(),
		"light-materials" => lights::light_materials(),
		"light-surface-rect" => lights::light_surface_rect(),
		"light-brightness" => lights::light_brightness(),
		"light-particles" => lights::light_particles(),
		"light-transparency" => lights::light_transparency(),
		"light-many" => lights::light_many(),
		"light-near" => lights::light_near(),
		"light-surface-apex" => lights::light_surface_apex(),
		"light-particle-field" => lights::light_particle_field(),
		"light-particle-voxels" => lights::light_particle_voxels(),
		"light-night" => lights::light_night(),
		"light-graze" => lights::light_graze(),
		"light-parents" => lights::light_parents(),
		"light-particle-reach" => lights::light_particle_reach(),
		"light-reach" => lights::light_reach(),
		"light-far" => lights::light_far(),
		"light-far-transparent" => lights::light_far_transparent(),
		"light-far-range" => lights::light_far_range(),
		"light-latency" => lights::light_latency(),
		"light-night-sky" => lights::light_night_sky(),
		"light-night-terms" => lights::light_night_terms(),
		"light-night-twilight" => lights::light_night_twilight(),
		"light-night-sky2" => lights::light_night_sky2(),
		"light-graze-kinds" => lights::light_graze_kinds(),
		"light-graze-pairs" => lights::light_graze_pairs(),
		"light-particle-cones" => lights::light_particle_cones(),
		"light-particle-narrow" => lights::light_particle_narrow(),
		"light-particle-cut" => lights::light_particle_cut(),
		"light-graze-more" => lights::light_graze_more(),
		"light-knife-edge" => lights::light_knife_edge(),
		"gui-surface-basics" => guis::gui_surface_basics(),
		"gui-billboard-basics" => guis::gui_billboard_basics(),
		"gui-light" => guis::gui_light(),
		"gui-highlight" => guis::gui_highlight(),
		"gui-billboard-limits" => guis::gui_billboard_limits(),
		"gui-brightness" => guis::gui_brightness(),
		"gui-brightness-alpha" => guis::gui_brightness_alpha(),
		"gui-bloom-layers" => guis::gui_bloom_layers(),
		"mesh-origin" => geometry::mesh_origin()?,
		"specialmesh-placement" => geometry::specialmesh_placement()?,
		"mesh-lod-hq" => geometry::mesh_lod_hq()?,
		"character-anchor" => characters::character_anchor()?,
		"character-single" => characters::character_single()?,
		other if other.starts_with("decompose:") => decompose(std::path::Path::new(&other["decompose:".len()..]))?,
		other if other.starts_with("shadow-view:") => {
			let (eye, look, fov, path) = view_spec(other, "shadow-view")?;
			shadows::shadow_view(path, eye, look, fov)?
		}
		other if other.starts_with("decompose-view:") => {
			let (eye, look, fov, path) = view_spec(other, "decompose-view")?;
			decompose_view(path, eye, look, fov)?
		}
		other if other.starts_with("sky-context:") => {
			let (eye, look, fov, path) = view_spec(other, "sky-context")?;
			sky_context(path, eye, look, fov)?
		}
		other if other.starts_with("cap-terms:") => cap_terms(std::path::Path::new(&other["cap-terms:".len()..]))?,
		other if other.starts_with("fresh-view:") => {
			let (eye, look, fov, path) = view_spec(other, "fresh-view")?;
			fresh_view(path, eye, look, fov)?
		}
		other if other.starts_with("fresh-decompose:") => {
			let (eye, look, fov, path) = view_spec(other, "fresh-decompose")?;
			fresh_decompose(path, eye, look, fov)?
		}
		other if other.starts_with("ao-model:") => lightgrid::ao_model(std::path::Path::new(&other["ao-model:".len()..]))?,
		// a parity close-up's camera
		other if other.starts_with("ao-view:") => lightgrid::ao_view(std::path::Path::new(&other["ao-view:".len()..]), Vec3::new(150.0, 70.0, -412.0), Vec3::new(-0.633, -0.416, 0.653), 40.0)?,
		// from ao-model's default camera on a character
		other if other.starts_with("ao-fov:") => lightgrid::ao_fov(std::path::Path::new(&other["ao-fov:".len()..]), Vec3::new(56.38277, 5.810_473, 37.54002), Vec3::new(-0.469_846_6, -0.342_020_06, 0.813_797_5), 70.0)?,
		other => bail!("unknown experiment {other:?} (the names are in crates/r-object/src/studio/calibrate.rs, experiment())"),
	})
}

/// The catalog cap's dark crown reads 0.4-1.1 of 255 brighter in r-object in green and blue (its sky
/// specular 2-3 % over Studio's, the sun's term 1-2 %): the cap (its asset file, a Plastic block with
/// a textured FileMesh) in tools/parity.py's iso view, with a dark and a white Plastic ball and a dark
/// SmoothPlastic one beside it as far from the camera; under the sky specular alone at 0 and +2 EV
/// (the tone curve's toe against the reflection), the sun alone and the default lighting.
pub fn cap_terms(path: &std::path::Path) -> Result<Experiment> {
	let document = crate::scene::load::read_file(path)?;
	let center = crate::scene::extract::extract(&document).parts.first().map(|part| Vec3::from(part.cframe.translation)).unwrap_or(Vec3::ZERO);
	let mut experiment = decompose(path)?;
	experiment.name = "cap-terms".into();
	// tools/parity.py's catalog-cap iso view (its report's camera)
	let eye = Vec3::new(1.627_135_3, 7.053_428, -1.192_503);
	let look = Vec3::new(-0.577_353, -0.577_344_7, 0.577_353);
	let right = look.cross(Vec3::Y).normalize();
	let up = right.cross(look).normalize();
	let distance = (center - eye).length();
	for (name, offset, color, material) in [("dark-plastic", right * 2.4, 70u8, 256u32), ("white-plastic", -right * 2.4, 255, 256), ("dark-smooth", -up * 2.2, 70, 272)] {
		// as far from the eye as the cap
		let position = eye + (center + offset - eye).normalize() * distance;
		experiment.model.part(&PartSpec { name: name.into(), cframe: glam::Affine3A::from_translation(position), size: Vec3::splat(1.6), color: [color; 3], material, shape: Some(0), cast_shadow: false, ..Default::default() });
	}
	let camera = CameraSpec::LookAt { eye: eye.into(), target: (eye + look * 10.0).into(), fov: 70.0 };
	let off = Environment { brightness: 0.0, ambient: Vec3::ZERO, outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, ..Environment::default() };
	let sky = Environment { environment_specular_scale: 1.0, ..off.clone() };
	experiment.runs = vec![
		Run { label: "sky-ev0".into(), environment: sky.clone(), camera: camera.clone() },
		Run { label: "sky-ev2".into(), environment: Environment { exposure_compensation: 2.0, ..sky }, camera: camera.clone() },
		Run { label: "sun-ev0".into(), environment: Environment { brightness: 2.0, ..off }, camera: camera.clone() },
		Run { label: "all-ev0".into(), environment: Environment::default(), camera },
	];
	Ok(experiment)
}
