//! Checks of r-object's own drawing against itself: no Roblox recording or docs back them, so they are no parity case (the
//! parity page's Measured rules row leaves them out). They guard the renderer's internals: depth-of-field layers, the sun's
//! cascade atlas, the quality levels' sample counts and switches, and the parts' cluster boxes.

use super::fixture_state::FixtureState;
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};

/// The sun at ClockTime 16.2, GeographicLatitude 38, alone (no ambient or environment light), for the cascade check.
struct Sun {
	renderer: Renderer,
	_state: FixtureState,
}

impl Sun {
	fn new() -> Self {
		let state = FixtureState::new("internal");
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		Self { renderer: Renderer::new(gpu, assets).expect("a renderer"), _state: state }
	}

	fn lit(mut scene: Scene) -> Scene {
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
		(environment.clock_time, environment.geographic_latitude, environment.shadow_softness, environment.brightness) = (16.2, 38.0, 0.2, 2.0);
		scene
	}
}

/// Each depth-of-field layer draws what it did when every layer looked through all that blends for its step: the
/// same draws, in blend order, under any steps, a draw past the steps' end in the layer of step 0, none of a step
/// with no layer.
#[test]
fn depth_of_field_layers_draw_what_each_step_holds() {
	let mut seed = 0x51f1_5eedu32;
	let mut random = move |below: u32| {
		seed ^= seed << 13;
		seed ^= seed >> 17;
		seed ^= seed << 5;
		seed % below
	};
	for round in 0..200 {
		let count = random(60) as usize;
		let far_steps: Vec<u8> = (0..count.saturating_sub(random(4) as usize)).map(|_| random(super::post::FAR_STEPS + 1) as u8).collect();
		let mut steps: Vec<u8> = (0..random(6)).map(|_| random(super::post::FAR_STEPS + 1) as u8).collect();
		steps.sort_unstable_by(|a, b| b.cmp(a));
		steps.dedup();
		let looked: Vec<Vec<usize>> = steps.iter().map(|&step| (0..count).filter(|&index| far_steps.get(index).copied().unwrap_or(0) == step).collect()).collect();
		assert_eq!(super::layer_draws(&far_steps, count, &steps), looked, "round {round}");
	}
}

/// A cascade's blurs drawn over its casters' texels alone, into an atlas of those places ([`SunPlace`]),
/// shade every pixel as its whole square drawn does: casters near and far, turned and round, a view whose
/// first cascades hold none of them, one in a scene with no caster at all.
#[test]
fn cascades_drawn_by_their_casters_texels_shade_as_their_whole_squares() {
	use std::sync::atomic::Ordering;
	struct Whole;
	impl Drop for Whole {
		fn drop(&mut self) {
			SUN_ATLAS_WHOLE.store(false, Ordering::Relaxed);
		}
	}
	let sun = Sun::new();
	let scene = |casters: usize, maps: bool| {
		let mut model = ModelBuilder::new("Casters");
		model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(700.0, 1.0, 700.0), color: [255; 3], cast_shadow: false, ..Default::default() });
		let mut seed = 0x2b5e_91d3u32;
		let mut random = move || {
			seed ^= seed << 13;
			seed ^= seed >> 17;
			seed ^= seed << 5;
			seed as f32 / u32::MAX as f32
		};
		for index in 0..casters {
			// most of them within 60 studs of the middle, the rest out to 300
			let spread = if index % 4 == 3 { 300.0 } else { 60.0 };
			let size = Vec3::new(1.0 + random() * 9.0, 1.0 + random() * 14.0, 1.0 + random() * 9.0);
			let at = Vec3::new((random() * 2.0 - 1.0) * spread, size.y / 2.0 + random() * 6.0, (random() * 2.0 - 1.0) * spread);
			let turn = glam::Quat::from_euler(glam::EulerRot::YXZ, random() * 6.0, random() * 0.8, random() * 0.8);
			model.part(&PartSpec { name: format!("Caster{index}"), cframe: Affine3A::from_rotation_translation(turn, at), size, color: [90, 120, 200], shape: (index % 5 == 0).then_some(0), ..Default::default() });
		}
		let mut scene = Sun::lit(crate::scene::extract::extract(&model.into_document()));
		scene.environment.sun_shadow_maps = maps;
		scene
	};
	let look = |eye: [f32; 3], target: [f32; 3], width: u32, height: u32| ViewRequest { width, height, camera: CameraSpec::LookAt { eye, target, fov: 70.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
	let views = [
		look([20.0, 12.0, -30.0], [0.0, 2.0, 0.0], 640, 360),
		look([0.0, 320.0, -10.0], [0.0, 0.0, 0.0], 512, 512),
		// (the casters far behind it or far ahead: none in its first cascades)
		look([-330.0, 6.0, -330.0], [-345.0, 2.0, -345.0], 480, 270),
		look([250.0, 40.0, 250.0], [0.0, 0.0, 0.0], 640, 360),
		ViewRequest { msaa: 1, supersample: 2, ..look([-40.0, 5.0, 10.0], [60.0, 3.0, -20.0], 320, 240) },
	];
	let draw = |scene: &Scene| -> Vec<Vec<u8>> { sun.renderer.render(scene, &views).unwrap().0.into_iter().map(|image| image.rgba).collect() };
	let (some, none) = (scene(48, true), scene(0, true));
	let by_texels = [draw(&some), draw(&none)];
	let whole = {
		let _whole = Whole;
		SUN_ATLAS_WHOLE.store(true, Ordering::Relaxed);
		[draw(&some), draw(&none)]
	};
	for (casters, (texels, whole)) in ["48 casters", "no caster"].into_iter().zip(by_texels.iter().zip(&whole)) {
		for (view, (texels, whole)) in texels.iter().zip(whole).enumerate() {
			let apart = texels.as_chunks::<4>().0.iter().zip(whole.as_chunks::<4>().0).filter(|(a, b)| a != b).count();
			assert_eq!(apart, 0, "{casters}, view {view}: {apart} pixels are not those of the whole squares");
		}
	}
	// (and the maps shade what is seen: without them the views differ)
	let unshaded = draw(&scene(48, false));
	for view in [0, 1, 3, 4] {
		let apart = by_texels[0][view].as_chunks::<4>().0.iter().zip(unshaded[view].as_chunks::<4>().0).filter(|(a, b)| a != b).count();
		assert!(apart > 200, "view {view}: the sun's maps shade {apart} pixels");
	}
}

/// The recorded bars have solid edges at level 16, half coverage at 17 and quarters at 18.
#[test]
fn a_level_draws_its_samples() {
	let at = |quality: Option<u32>, msaa: u32, two: bool| view_samples(&ViewRequest { quality, msaa, ..Default::default() }, two);
	assert_eq!([None, Some(21), Some(18), Some(17), Some(16), Some(1)].map(|quality| at(quality, 4, true)), [4, 4, 4, 2, 1, 1]);
	assert_eq!([1, 2, 3, 4].map(|cap| at(Some(17), cap, true)), [1, 2, 2, 2]);
	assert_eq!([1, 2, 3, 4].map(|cap| at(Some(17), cap, false)), [1, 4, 4, 4]);
	assert_eq!((at(Some(21), 1, true), at(Some(17), 1, true)), (1, 1));
	// a view that asks for 2 itself (a ViewportFrame's picture at level 17)
	assert_eq!((at(None, 2, true), at(None, 2, false), at(Some(16), 2, true)), (2, 4, 1));
}

/// A view without a level draws level 21 under its scene's LightingStyle and PrioritizeLightingQuality, as a Roblox client
/// at 21 does, which is what `--quality 21` draws: with PrioritizeLightingQuality true as before (Realistic's switches are
/// [`Quality::top`]'s); under Realistic with it false local lights per pixel only to 284 studs; under Soft with it false no
/// sun shadow maps.
#[test]
fn a_view_without_a_level_draws_21_under_its_scenes_lighting() {
	use crate::quality::Quality;
	for (soft, prioritize) in [(false, true), (true, true), (false, false), (true, false)] {
		let environment = crate::scene::Environment { lighting_style: if soft { crate::scene::environment::LIGHTING_STYLE_SOFT } else { 0 }, prioritize_lighting_quality: prioritize, ..Default::default() };
		let without = view_quality(&ViewRequest::default(), &environment);
		assert_eq!(without, view_quality(&ViewRequest { quality: Some(21), ..Default::default() }, &environment), "soft {soft}, prioritize {prioritize}");
		assert_eq!(without, Quality::new(21, soft, prioritize));
	}
	let realistic = |prioritize: bool| crate::scene::Environment { prioritize_lighting_quality: prioritize, ..Default::default() };
	assert_eq!(view_quality(&ViewRequest::default(), &realistic(true)), Quality::top());
	assert_eq!(view_quality(&ViewRequest::default(), &realistic(false)).light_reach, 284.0);
}

/// A part's cluster: the box round every part whose middle shares its 128 x 64 x 128-stud cell (`cluster`: a ball's far
/// side follows a part 68 studs off in its cell, of any material, and a bar whose middle is in the cell while it reaches
/// past it; not a part across X = 128 or Y = 64).
#[test]
fn parts_share_the_box_of_their_cell() {
	let instance = |middle: Vec3, size: Vec3| {
		let mut data = InstanceData::zeroed();
		data.part_inverse = Mat4::from(Affine3A::from_scale_rotation_translation(size, glam::Quat::IDENTITY, middle)).inverse().to_cols_array_2d();
		data
	};
	let mut instances = vec![
		instance(Vec3::new(32.0, 32.0, 32.0), Vec3::splat(4.0)),
		instance(Vec3::new(100.0, 32.0, 100.0), Vec3::splat(4.0)),
		// its middle in the cell, reaching past X = 128
		instance(Vec3::new(120.0, 32.0, 32.0), Vec3::new(40.0, 4.0, 4.0)),
		// across X = 128, over Y = 64
		instance(Vec3::new(140.0, 32.0, 32.0), Vec3::splat(4.0)),
		instance(Vec3::new(32.0, 70.0, 32.0), Vec3::splat(4.0)),
	];
	cluster_boxes(&mut instances);
	let cluster = |index: usize| (Vec3::from_slice(&instances[index].cluster_low[..3]), Vec3::from_slice(&instances[index].cluster_high[..3]));
	let shared = (Vec3::new(30.0, 30.0, 30.0), Vec3::new(140.0, 34.0, 102.0));
	for index in 0..3 {
		let (low, high) = cluster(index);
		assert!(low.abs_diff_eq(shared.0, 1e-3) && high.abs_diff_eq(shared.1, 1e-3), "part {index}: {low} {high}");
	}
	assert!(cluster(3).0.abs_diff_eq(Vec3::new(138.0, 30.0, 30.0), 1e-3));
	assert!(cluster(4).1.abs_diff_eq(Vec3::new(34.0, 72.0, 34.0), 1e-3));
}

mod sun_shadow_tests {
	use super::*;

	/// A malformed Lighting can still turn on the sun maps at dusk through EnvironmentDiffuseScale alone.
	#[test]
	fn non_finite_lighting_angles_keep_the_shadow_matrices_finite() {
		let camera = CameraSpec::LookAt { eye: [0.0, 0.0, 24.0], target: [0.0; 3], fov: 45.0 }.place(None, 640, 360);
		let receiver = culling::Bounds::new((Vec3::splat(-2.0), Vec3::splat(2.0)), Affine3A::IDENTITY);
		let fallback = crate::scene::Environment::default();
		for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
			for (clock, latitude, time, lat) in [
				(19.0, bad, 19.0, fallback.geographic_latitude),
				(bad, 38.0, fallback.clock_time, 38.0),
				(bad, bad, fallback.clock_time, fallback.geographic_latitude),
			] {
				let properties = [("ClockTime", clock.into()), ("GeographicLatitude", latitude.into()), ("EnvironmentDiffuseScale", 1.0f32.into()), ("GlobalShadows", true.into())];
				let part = PartSpec { size: Vec3::splat(4.0), ..Default::default() };
				let lighting = crate::render::docs_light_tests::scene(&[part], &properties, vec![]).environment;
				let light = environment::direct_light(lighting.clock_time, lighting.geographic_latitude, lighting.environment_diffuse_scale);
				assert!(lighting.global_shadows && lighting.sun_shadow_maps && light.strength.max_element() > 0.0);
				let maps = sun_cascades(&camera, 640.0 / 360.0, light.direction, [receiver].into_iter(), lighting.shadow_softness, &SUN_SHADOWS);
				assert!(!maps.is_empty() && maps.iter().all(|map| map.view_proj.is_finite()), "clock {clock}, latitude {latitude}");
				let expected = environment::direct_light(time, lat, 1.0);
				assert_eq!(light.direction, expected.direction);
				assert_eq!(light.strength, expected.strength);
			}
		}
	}

	/// A 256-stud floor with a 4-stud block on it, `posts` 1-stud posts in a ring 40 studs round it, and `far` 1-stud parts
	/// parked (count, height, CastShadow) 2 studs apart along x, as a game parks pooled parts out of sight
	/// (the recorded far-parts places, under the sun alone).
	fn parked_scene(posts: u32, far: Option<(u32, f32, bool)>, block_casts: bool) -> Scene {
		let mut model = ModelBuilder::new("FarParts");
		let block = |name: &str, size: Vec3, at: Vec3, cast_shadow: bool| PartSpec { name: name.into(), cframe: Affine3A::from_translation(at), size, color: [163, 162, 165], material: 272, cast_shadow, ..Default::default() };
		model.part(&block("Floor", Vec3::new(256.0, 2.0, 256.0), Vec3::new(0.0, -1.0, 0.0), true));
		model.part(&block("Block", Vec3::splat(4.0), Vec3::new(0.0, 2.0, 0.0), block_casts));
		for index in 1..=posts {
			let angle = index as f32 / posts as f32 * std::f32::consts::TAU;
			model.part(&block("Post", Vec3::ONE, Vec3::new(angle.cos() * 40.0, 0.5, angle.sin() * 40.0), true));
		}
		if let Some((count, height, cast_shadow)) = far {
			for index in 1..=count {
				model.part(&block("Far", Vec3::ONE, Vec3::new(index as f32 * 2.0, height, 0.0), cast_shadow));
			}
		}
		Sun::lit(crate::scene::extract::extract(&model.into_document()))
	}

	/// A single parked part can stay in a small scene's bounds. So can three parked among twenty posts.
	/// Neither should darken the block or cast bands across the floor, with or without CastShadow.
	#[test]
	fn parked_parts_leave_the_suns_shadows_unchanged() {
		let sun = Sun::new();
		let view = ViewRequest { width: 480, height: 270, camera: CameraSpec::LookAt { eye: [0.0, 14.0, -30.0], target: [0.0; 3], fov: 50.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
		let draw = |scene: &Scene| sun.renderer.render(scene, std::slice::from_ref(&view)).unwrap().0.remove(0);
		for posts in [0, 20] {
			let plain = draw(&parked_scene(posts, None, true));
			let unshadowed = draw(&parked_scene(posts, None, false));
			assert!(plain.rgba != unshadowed.rgba, "the block must cast a visible shadow");
			for far in [(1, 1e9, true), (1, 1e9, false), (3, 1e9, true), (3, 1e9, false), (1, 1e8, true), (1, 1e7, true), (1, 1e6, true)] {
				let parked = draw(&parked_scene(posts, Some(far), true));
				let apart = plain.rgba.as_chunks::<4>().0.iter().zip(parked.rgba.as_chunks::<4>().0).filter(|(a, b)| a.iter().zip(b.iter()).any(|(a, b)| a.abs_diff(*b) > 1)).count();
				assert_eq!(apart, 0, "{posts} posts and {far:?} parked (count, height, CastShadow): {apart} pixels differ from the scene without them by more than 1");
			}
		}
	}

	/// The sun's blur as read from the client's shadows (SUN_BLUR_MOST): in the first map ShadowSoftness 0.2 is row 16 of Pascal's triangle, five
	/// texels along the map's rows and four along its columns; from 1 on it is row 48, and eight texels both ways; and in the last map 0.2 draws as 0 does.
	#[test]
	fn the_suns_blur_is_as_wide_along_each_axis_as_measured() {
		let (first, last) = (5.0 / 48.0, 0.5573);
		let (weights, taps) = SunCascade::kernel(first, 0.2);
		let row = [12870.0, 11440.0, 8008.0, 4368.0, 1820.0, 560.0f32];
		assert_eq!(taps, 5);
		for (weights, reach) in weights.iter().zip([5, 4]) {
			for (offset, weight) in weights.iter().enumerate() {
				let expected = if offset <= reach { row[offset] / row[0] } else { 0.0 };
				assert!((weight / weights[0] - expected).abs() < 1e-5, "{offset} texels out: {weight}, {expected} expected");
			}
		}
		let reach = |softness: f32| SunCascade::kernel(first, softness).0.map(|weights| weights.iter().rposition(|weight| *weight > 0.0).unwrap());
		assert_eq!((reach(0.0), reach(0.05), reach(1.0)), ([1, 1], [3, 2], [8, 8]));
		assert_eq!(SunCascade::kernel(first, 1.0), SunCascade::kernel(first, 4.0));
		assert_eq!(SunCascade::kernel(last, 0.2), SunCascade::kernel(last, 0.0));
	}

	/// The sun's maps lie side by side in one texture, so four full ones have to fit in the widest the device takes: where that is 4,096
	/// texels the fourth is half as fine, from 8,192 on every map keeps its size.
	#[test]
	fn four_full_sun_maps_fit_the_widest_texture_a_device_takes() {
		let camera = CameraSpec::LookAt { eye: [0.0, 14.0, -30.0], target: [0.0; 3], fov: 50.0 }.place(None, 480, 270);
		let floor = culling::Bounds::new((Vec3::new(-2000.0, -2.0, -2000.0), Vec3::new(2000.0, 0.0, 2000.0)), Affine3A::IDENTITY);
		let sun = environment::sun_direction(16.2, 38.0);
		let atlas = |limit: u32| {
			let texels = sun_texels_within(SUN_SHADOWS.texels, limit);
			let maps = SunShadowQuality { texels: &texels, ..SUN_SHADOWS };
			let cascades = sun_cascades(&camera, 480.0 / 270.0, sun, [floor].into_iter(), 0.2, &maps);
			let mut places: Vec<SunPlace> = cascades.iter().map(|cascade| SunPlace::whole(cascade.texels)).collect();
			let size = lay_out_sun(&mut places);
			assert!(places.windows(2).all(|pair| pair[1].column == pair[0].column + pair[0].size()[0]), "{places:?}");
			(cascades.iter().map(|cascade| cascade.texels).collect::<Vec<_>>(), size)
		};
		assert_eq!(atlas(4096), (vec![512, 1024, 1280, 1280], (4096, 1280)));
		for limit in [8192, 16384] {
			assert_eq!(atlas(limit), (SUN_SHADOWS.texels.to_vec(), (5376, 2560)));
		}
		let (texels, (width, _)) = atlas(2048);
		assert!(texels.len() == 4 && width <= 2048, "{texels:?} in {width}");
	}

	/// The sun's maps stand and hold depth where the client's do: (the camera's height, looking straight down, its field of view and ShadowSoftness; the map,
	/// its sphere's radius, the studs its depth runs over to either side of 0, and how far towards the sun its sphere's middle lies from the world's origin). Read from the
	/// last bits of the shadows in studio-automation 3d-light/lane-sun-map-1-s020, -1-s100, -2-hard, -3-hard, -4-hard and lane-sun-map-end (its last two).
	#[test]
	fn the_suns_maps_stand_and_hold_depth_as_the_clients() {
		const MAPS: [([f32; 3], usize, [f32; 3]); 7] = [
			([14.0, 50.0, 0.2], 0, [20.0, 52.0, -2.0741]),
			([14.0, 50.0, 1.0], 0, [20.0, 52.0, -1.5682]),
			([60.0, 50.0, 0.0], 1, [42.8014, 74.8014, 10.7003]),
			([150.0, 50.0, 0.0], 2, [124.8373, 165.1598, 0.0]),
			([330.0, 50.0, 0.0], 3, [535.0169, 602.6847, -142.6712]),
			([85.0, 70.0, 0.0], 1, [64.2705, 96.2705, 16.0676]),
			([85.0, 70.0, 0.0], 2, [187.4557, 231.9527, 0.0]),
		];
		let sun = environment::sun_direction(16.5, 38.0);
		let floor = culling::Bounds::new((Vec3::new(-2000.0, -2.0, -2000.0), Vec3::new(2000.0, 0.0, 2000.0)), Affine3A::IDENTITY);
		for ([height, fov, softness], index, [radius, span, along]) in MAPS {
			let camera = CameraSpec::LookAt { eye: [0.01, height, 0.0], target: [0.0; 3], fov }.place(None, 2880, 1620);
			let cascades = sun_cascades(&camera, 16.0 / 9.0, sun, [floor].into_iter(), softness, &SUN_SHADOWS);
			let map = cascades.iter().find(|cascade| cascade.index == index).unwrap();
			let found = [map.radius, map.span(), map.center.dot(sun)];
			let near = [2e-4 * radius, 2e-4 * span, 4e-3];
			assert!(found.iter().zip([radius, span, along]).zip(near).all(|((found, expected), near)| (found - expected).abs() <= near), "map {index} from {height} studs up at a field of view of {fov}: {found:?}, {radius}, {span}, {along} expected");
		}
	}

	/// The first map's last 0.3 to 0.4 studs are read from the second one, at ShadowSoftness 0.2: on the floor of studio-automation board/neon-fuzz-00,
	/// -09, -11, -17 and -18 (ClockTime 6.5) the client's step between the two lies there, 30,071 pixels by how far inside the first sphere they are.
	/// The others are read up to their rims, as the third's end on the same floors shows.
	#[test]
	fn the_suns_first_map_gives_way_just_inside_its_sphere() {
		let floor = culling::Bounds::new((Vec3::new(-2000.0, -2.0, -2000.0), Vec3::new(2000.0, 0.0, 2000.0)), Affine3A::IDENTITY);
		let camera = CameraSpec::LookAt { eye: [14.0, 9.0, 18.0], target: [0.0, 3.0, 0.0], fov: 50.0 }.place(None, 640, 360);
		let cascades = sun_cascades(&camera, 16.0 / 9.0, environment::sun_direction(6.5, 38.0), [floor].into_iter(), 0.2, &SUN_SHADOWS);
		assert_eq!(cascades.iter().map(|cascade| cascade.index).collect::<Vec<_>>(), [0, 1, 2, 3]);
		let inside = cascades[0].radius - cascades[0].holds;
		assert!((0.3..0.4).contains(&inside), "{inside}");
		assert!(cascades[1..].iter().all(|cascade| cascade.holds == cascade.radius));
		// (so the sphere it is read in goes through the camera)
		assert!((camera.stand().distance(cascades[0].center) - cascades[0].holds).abs() < 1e-4);
	}

	/// The largest atlas a view can take: what surfaces read of four maps wholly covered by casters is 4352 x 2048 at most, looking along
	/// the sun's rays near the floor, which the shadow cache's room holds. Across them the reach cuts the last map's rows, by more or less
	/// as the camera moves within that map's step of 256 texels, 115 studs at this field of view: its middle, 562.5 studs ahead, goes to
	/// 577 studs ahead of an eye at 0 and to 511 ahead of one at 50.
	#[test]
	fn the_shadow_caches_room_holds_the_largest_sun_atlas() {
		let floor = culling::Bounds::new((Vec3::new(-2000.0, -2.0, -2000.0), Vec3::new(2000.0, 0.0, 2000.0)), Affine3A::IDENTITY);
		let atlas = |back: f32, forward: Vec3, sun: Vec3| {
			let eye = Vec3::new(0.0, 5.0, back);
			let camera = CameraSpec::LookAt { eye: eye.to_array(), target: (eye + forward * 10.0).to_array(), fov: 20.0 }.place(None, 512, 512);
			let cascades = sun_cascades(&camera, 1.0, sun, [floor].into_iter(), 0.2, &SUN_SHADOWS);
			assert_eq!(cascades.len(), 4);
			lay_out_sun(&mut cascades.iter().map(|cascade| SunPlace::whole(cascade.texels).within(cascade.read)).collect::<Vec<_>>())
		};
		assert_eq!(atlas(0.0, Vec3::NEG_Z, Vec3::Y), (4352, 1024));
		assert_eq!(atlas(50.0, Vec3::NEG_Z, Vec3::Y), (4352, 1280));
		let sun = environment::sun_direction(16.2, 38.0);
		let (width, height) = atlas(0.0, -sun, sun);
		assert_eq!((width, height), (4352, 2048));
		assert!(u64::from(width) * u64::from(height) * 8 <= 144 << 20);
	}

	/// Even a part in the sun's column cannot stretch its depth range past where a shadow reaches the floor.
	/// Check the matrices themselves so a scene that happens to round to the same colours still exercises the fit.
	#[test]
	fn distant_parts_cannot_move_the_suns_depth_passes() {
		let camera = CameraSpec::LookAt { eye: [0.0, 14.0, -30.0], target: [0.0; 3], fov: 50.0 }.place(None, 480, 270);
		let (low, high) = (Vec3::new(-128.0, -2.0, -128.0), Vec3::new(128.0, 4.0, 128.0));
		let floor = culling::Bounds::new((low, high), Affine3A::IDENTITY);
		let sun = environment::sun_direction(16.2, 38.0);
		let fit = |boxes: &[culling::Bounds]| sun_cascades(&camera, 480.0 / 270.0, sun, boxes.iter().copied(), 0.2, &SUN_SHADOWS);
		let plain = fit(&[floor]);
		assert!(!plain.is_empty());
		for point in [Vec3::Y * 1e9, sun * 1e9] {
			let far = culling::Bounds::new((Vec3::splat(-0.5), Vec3::splat(0.5)), Affine3A::from_translation(point));
			let parked = fit(&[far, floor]);
			assert_eq!(parked.len(), plain.len());
			for cascade in &plain {
				let other = parked.iter().find(|other| other.index == cascade.index).unwrap();
				assert_eq!(cascade.view_proj, other.view_proj);
				assert_eq!((cascade.reach, cascade.far), (other.reach, other.far));
			}
		}
	}
}

/// The moon's weight follows the clock and EnvironmentDiffuseScale, as recorded in a session the rule was not made from.
mod moon_weight_tests {
	use super::*;

	/// (ClockTime, the disc's weight at EnvironmentDiffuseScale 1, and at 0) over a black sky, a Roblox 0.751 client recorded with
	/// our own automation tool (studio-automation ro-sky-1224/takeC), read after the rule was written.
	const RECORDED: [(f32, f32, f32); 18] = [
		(5.6, 1.1838, 1.323), (6.0, 1.1838, 1.323), (6.1, 0.9742, 1.086), (6.2, 0.765, 0.8485), (6.3, 0.557, 0.6124), (6.4, 0.347, 0.3748),
		(6.45, 0.2465, 0.2586), (6.5, 0.1405, 0.1405), (7.0, 0.1405, 0.1405), (10.567, 0.1405, 0.1405), (12.0, 0.1405, 0.1405), (17.4, 0.1405, 0.1405),
		(17.5, 0.1405, 0.1405), (17.55, 0.2394, 0.2522), (17.65, 0.4307, 0.4727), (17.75, 0.6264, 0.6958), (18.0, 1.114, 1.2534), (18.1, 1.1977, 1.3369),
	];

	fn lighting(clock_time: f32, geographic_latitude: f32, environment_diffuse_scale: f32) -> crate::scene::Environment {
		crate::scene::Environment { clock_time, geographic_latitude, environment_diffuse_scale, ..Default::default() }
	}

	#[test]
	fn the_moon_weighs_what_an_unseen_session_recorded() {
		for (clock, whole, none) in RECORDED {
			for (scale, recorded) in [(1.0, whole), (0.0, none)] {
				let weight = moon_weight(&lighting(clock, 41.733, scale));
				assert!((weight - recorded).abs() < 0.0035, "{clock} o'clock at EnvironmentDiffuseScale {scale}: {weight}, recorded {recorded}");
			}
		}
	}

	/// At 17:00 the sun is up just short of latitude -66.5 and down past it, where the hour read off its direction is 12 hours
	/// out; the moon's weight is the day's on both sides.
	#[test]
	fn the_moons_hour_is_the_clocks_at_every_latitude() {
		let up = |latitude| environment::sun_direction(17.0, latitude).y > 0.0;
		assert!(up(-66.0) && !up(-90.0));
		for scale in [1.0, 0.5, 0.0] {
			for clock in [17.0, 5.0, 0.0] {
				let north = moon_weight(&lighting(clock, 41.733, scale));
				for latitude in [-66.0, -90.0] {
					assert_eq!(moon_weight(&lighting(clock, latitude, scale)), north, "{clock} o'clock at latitude {latitude}");
				}
			}
			assert!((moon_weight(&lighting(17.0, -90.0, scale)) - 0.1392).abs() < 1e-4);
		}
	}
}
