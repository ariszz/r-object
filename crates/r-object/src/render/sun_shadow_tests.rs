//! The sun's shadow maps far from the camera and under cut-outs, and their edges by ShadowSoftness (notes/render.md
//! "Shadows"), against recordings maintainers made with our own automation tool (studio-automation) of a Roblox Studio
//! 0.751.0.7511587 client at identity 2 and graphics quality level 21, the sun alone (ClockTime 16.2, GeographicLatitude 38,
//! Brightness 2, no ambient or environment light), two takes in fresh sessions that agree at every pixel
//! (automation/rules/sun, 2026-12-19-mxu70i24 and 2026-12-19-mxu72ucb): how far the shadow maps reach and what leaks under
//! a plate 3 studs over a floor in the last cascade, and how wide a shadow's edge is.

use super::fixture_state::{FixtureState, file_uri};
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use rbx_dom_weak::types::{Content, Vector3};

/// The sun at ClockTime 16.2, GeographicLatitude 38 (the fixture's)
const SUN: Vec3 = Vec3::new(-0.862626, 0.439530, 0.250380);

struct Sun {
	renderer: Renderer,
	state: FixtureState,
}

impl Sun {
	fn new() -> Self {
		let state = FixtureState::new("sun-shadow");
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		Self { renderer: Renderer::new(gpu, assets).expect("a renderer"), state }
	}

	/// The fixture's Lighting: the sun alone (no ambient or environment light).
	fn lit(mut scene: Scene) -> Scene {
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
		(environment.clock_time, environment.geographic_latitude, environment.shadow_softness, environment.brightness) = (16.2, 38.0, 0.2, 2.0);
		scene
	}

	/// A Sky of the test's own black images with no sun or moon drawn. The sky lights nothing under
	/// [`Sun::lit`], and the views draw a background colour.
	fn black_sky(&self) -> crate::scene::environment::Sky {
		let path = self.state.path().join("black-sky.png");
		crate::output::write_png(&path, 8, 8, &[0, 0, 0, 255].repeat(64), false).unwrap();
		crate::scene::environment::Sky { skybox: std::array::from_fn(|_| file_uri(&path)), celestial_bodies_shown: false, ..Default::default() }
	}

	/// The mean level (0-255) of the `side` x `side` pixels round `at` in `image` seen by `view`.
	fn level(image: &ViewImage, view: &ViewRequest, at: Vec3, side: i32) -> f32 {
		let camera = view.camera.place(None, view.width, view.height);
		let clip = camera.view_projection(view.width as f32 / view.height as f32) * at.extend(1.0);
		let (x, y) = (((clip.x / clip.w) * 0.5 + 0.5) * view.width as f32, (0.5 - (clip.y / clip.w) * 0.5) * view.height as f32);
		let mut sum = 0.0;
		for dy in -(side / 2)..=side / 2 {
			for dx in -(side / 2)..=side / 2 {
				let index = ((y as i32 + dy) as u32 * view.width + (x as i32 + dx) as u32) as usize * 4;
				sum += image.rgba[index..index + 3].iter().map(|&channel| channel as f32).sum::<f32>() / 3.0;
			}
		}
		sum / ((side / 2 * 2 + 1) * (side / 2 * 2 + 1)) as f32
	}
}

/// A 2,000-stud floor and, when `height` is given, a 60 x 0.4 x 60 plate that far over it whose shadow
/// falls on `target` in the band it throws beside itself (+X, across the sun), where a camera looking
/// along +Z sees the floor past the plate.
fn far_scene(target: Vec3, height: Option<f32>) -> Scene {
	let mut model = ModelBuilder::new("Far");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(2000.0, 1.0, 2000.0), color: [255; 3], material: 272, ..Default::default() });
	if let Some(height) = height {
		let offset = -SUN * (height / SUN.y);
		// the shadow's band beside the plate (as wide as offset.x) centred on the target
		let middle = target - offset + Vec3::new(offset.x / 2.0 - 30.0, 0.2, 0.0);
		model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(middle), size: Vec3::new(60.0, 0.4, 60.0), color: [40; 3], material: 272, ..Default::default() });
	}
	Sun::lit(crate::scene::extract::extract(&model.into_document()))
}

/// The engine: a plate 3 studs over the floor (Δ 6.8 studs along the sun) takes 0.85 of the level a plate 30 studs up takes
/// in the last cascade, 443 studs from the camera (the client: open floor 176 of 255, under the 30-stud plate 3, in the
/// 3-stud plate's band 29; views far-near-*), and none 670 studs away, beyond the shadow maps' reach of 587.5 (a field of
/// view of 70, its last sphere reaching 796 studs), where only the light grid's sun shades the floor: there the client reads
/// the band beside the 3-stud plate as open floor (176) and the 30-stud plate's as 0.545 of it (96; views far-far-*). What
/// the 30-stud plate leaves out there is the light grid's sun alone:
/// [`the_light_grids_sun_alone_shades_the_floor_beyond_the_shadow_maps_reach_as_the_clients`].
#[test]
fn the_suns_shadow_ends_at_its_reach_and_leaks_nothing_far_out() {
	let sun = Sun::new();
	let mut wrong = Vec::new();
	// what a plate 30 studs up takes off, and one 3 studs up
	let ((open, distance), (deep, _), (near, _)) = (far_level(&sun, Vec3::ZERO, 395.0, None), far_level(&sun, Vec3::ZERO, 395.0, Some(30.0)), far_level(&sun, Vec3::ZERO, 395.0, Some(3.0)));
	let share = (open - near) / (open - deep);
	if open - deep <= 0.5 * open || (share - 0.85).abs() >= 0.05 {
		wrong.push(format!("{distance:.0} studs out: open {open}, under the 30-stud plate {deep}, the 3-stud plate takes {share} of its level; the client 176, 3, 0.85"));
	}
	let far = Vec3::new(0.0, 0.0, 300.0);
	let ((open, distance), (near, _)) = (far_level(&sun, far, 640.0, None), far_level(&sun, far, 640.0, Some(3.0)));
	if (near / open - 1.0).abs() >= 0.03 {
		wrong.push(format!("{distance:.0} studs out: open {open}, under the plate 3 studs up {} of it; the client 1.0", near / open));
	}
	assert!(wrong.is_empty(), "{wrong:?}");
}

/// The engine (views far-far-*, as above): 670 studs out, beyond the sun shadow maps' reach, the light grid's sun alone
/// leaves the band beside a plate 30 studs up 0.545 of the open floor's level (96 of 176).
#[test]
fn the_light_grids_sun_alone_shades_the_floor_beyond_the_shadow_maps_reach_as_the_clients() {
	let sun = Sun::new();
	let far = Vec3::new(0.0, 0.0, 300.0);
	let ((open, distance), (deep, _)) = (far_level(&sun, far, 640.0, None), far_level(&sun, far, 640.0, Some(30.0)));
	assert!((deep / open - 0.545).abs() < 0.03, "{distance:.0} studs out: open {open}, beside the plate 30 studs up {} of it; the client 0.545", deep / open);
}

/// Roblox Studio (0.751.0.7511593 on macOS, graphics quality level 21; studio-public-api voxel-sun/*, two takes that agree):
/// how much of the light grid's sun the floor 670 studs out keeps under and beside a 60 x 0.4 x 60 plate 30 or 60 studs up,
/// with the sun in five directions. When r-object weighted a voxel's neighbours by the sun's components to the power 1.5 and didn't
/// round the light up to 1/255, it left 4 where the client leaves 45 under a noon sun, and 116.6 for 132.9 under a low one.
#[test]
fn the_light_grids_sun_shades_the_far_floor_as_the_clients_from_every_side() {
	let sun = Sun::new();
	let mut wrong = Vec::new();
	// ClockTime, GeographicLatitude, the plate's height, and the client's level at each (x, z) on the floor
	let views: [(f32, f32, f32, [[f32; 3]; 3]); 5] = [
		(12.0, 38.0, 60.0, [[6.0, 310.0, 44.9], [24.0, 300.0, 44.9], [30.0, 260.0, 224.0]]),
		(17.0, 38.0, 60.0, [[90.0, 330.0, 132.9], [84.0, 310.0, 128.5], [90.0, 290.0, 130.5]]),
		(15.0, 60.0, 30.0, [[0.0, 300.0, 42.5], [30.0, 300.0, 166.7], [36.0, 280.0, 180.0]]),
		(9.5, 10.0, 60.0, [[6.0, 290.0, 58.9], [-30.0, 300.0, 196.8], [-48.0, 310.0, 211.0]]),
		(16.2, 23.5, 60.0, [[18.0, 280.0, 144.7], [12.0, 300.0, 148.0], [36.0, 290.0, 139.0]]),
	];
	for (clock, latitude, height, points) in views {
		let (hour, tilt) = ((clock - 12.0) / 24.0 * std::f32::consts::TAU, (latitude - 23.5_f32).to_radians());
		let towards = Vec3::new(-hour.sin() * tilt.cos(), hour.cos() * tilt.cos(), tilt.sin());
		let mut model = ModelBuilder::new("Far");
		model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(2000.0, 1.0, 2000.0), color: [255; 3], material: 272, ..Default::default() });
		let middle = Vec3::new(0.0, 0.2, 300.0) + towards * (height / towards.y);
		model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(middle), size: Vec3::new(60.0, 0.4, 60.0), color: [40; 3], material: 272, ..Default::default() });
		let mut scene = Sun::lit(crate::scene::extract::extract(&model.into_document()));
		(scene.environment.clock_time, scene.environment.geographic_latitude) = (clock, latitude);
		let view = ViewRequest { width: 804, height: 619, camera: CameraSpec::LookAt { eye: [0.0, 200.0, -340.0], target: [0.0, 0.0, 300.0], fov: 15.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
		let (images, _) = sun.renderer.render(&scene, std::slice::from_ref(&view)).unwrap();
		for [x, z, client] in points {
			let level = Sun::level(&images[0], &view, Vec3::new(x, 0.0, z), 3);
			if (level - client).abs() > 3.0 {
				wrong.push(format!("ClockTime {clock}, latitude {latitude}, at ({x}, {z}): {level:.1}; the client {client}"));
			}
		}
	}
	assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The floor's level at `target` from a camera `back` studs behind it and 200 up (a field of view of 70) with a plate
/// `height` studs up beside it ([`far_scene`]; none: open floor), and the camera's distance.
fn far_level(sun: &Sun, target: Vec3, back: f32, height: Option<f32>) -> (f32, f32) {
	let eye = target + Vec3::new(0.0, 200.0, -back);
	let view = ViewRequest { width: 512, height: 512, camera: CameraSpec::LookAt { eye: eye.into(), target: target.into(), fov: 70.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
	let (images, _) = sun.renderer.render(&far_scene(target, height), std::slice::from_ref(&view)).unwrap();
	// (the band beside a plate 3 studs up is 5.9 studs wide: 5 pixels here 443 studs out, 3 at 670)
	(Sun::level(&images[0], &view, target, 1), eye.distance(target))
}

/// A card cut into squares by its colour map's alpha shadows a floor as the same squares built from parts do, and both as in the client:
/// boards of 4 x 4 and 8 x 8 squares on 6 studs, every other one open, 3 studs over the floor under the sun alone, each at three
/// places on the third map's texels (0.2 studs), seen from 150 studs up. (whether a card, squares a side, then in shares of the open floor's level the
/// mean of the lighter half of the squares' shadows, which are the holes', and of the darker half), read at the pixel over the middle of each.
/// Recording: studio-automation 3d-light/lane-sun-checker, Studio 0.751, quality 21, its picture halved to this view's size. The
/// maps worked out apart from r-object (SUN_WARP) come to within 0.010 of all eight with the card's full-size map cut at SHADOW_CUT_OPACITY;
/// cut at 0.5 the card of 8 x 8 would be 0.070 and 0.095 too light. So the limit is 0.02 either way.
const CHECKERBOARDS: [(bool, u32, f32, f32); 4] = [(false, 4, 0.851, 0.023), (false, 8, 0.604, 0.358), (true, 4, 0.859, 0.037), (true, 8, 0.634, 0.394)];

#[test]
fn a_cut_out_checkerboard_shadows_as_one_built_from_parts() {
	const SIDE: f32 = 6.0;
	let sun = Sun::new();
	let mesh_path = sun.state.path().join("card.mesh");
	std::fs::write(&mesh_path, super::vertex_colour_tests::quad_mesh([255; 4])).unwrap();
	let mesh = file_uri(&mesh_path);
	// the middle of a board, and of one of its squares (the opaque ones where column + row is even)
	let middle = |row: usize, copy: usize| Vec3::new(-45.0 + copy as f32 * 30.0 + (copy + 1) as f32 * 0.043, 3.0, -33.0 + row as f32 * 22.0 + (copy + 1) as f32 * 0.061);
	let square = |board: Vec3, count: u32, index: u32| board + (Vec3::new((index % count) as f32 + 0.5, 0.0, (index / count) as f32 + 0.5) / count as f32 - Vec3::new(0.5, 0.0, 0.5)) * SIDE;
	let mut model = ModelBuilder::new("Checker");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(300.0, 1.0, 300.0), color: [200; 3], material: 272, ..Default::default() });
	for (row, (card, count, ..)) in CHECKERBOARDS.into_iter().enumerate() {
		for board in (0..3).map(|copy| middle(row, copy)) {
			if card {
				let cframe = Affine3A::from_translation(board) * Affine3A::from_rotation_x(-std::f32::consts::FRAC_PI_2);
				let part = model.part(&PartSpec { class: "MeshPart", name: format!("Card{count}"), cframe, size: Vec3::new(SIDE, SIDE, 0.001), material: 272, ..Default::default() });
				model.set(part, "MeshContent", Content::from_uri(mesh.as_str()));
				model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.05));
				continue;
			}
			let side = SIDE / count as f32;
			for index in (0..count * count).filter(|index| (index % count + index / count).is_multiple_of(2)) {
				model.part(&PartSpec { name: "Square".into(), cframe: Affine3A::from_translation(square(board, count, index)), size: Vec3::new(side, 0.05, side), color: [200; 3], material: 272, ..Default::default() });
			}
		}
	}
	let mut scene = crate::scene::extract::extract(&model.into_document());
	for part in scene.parts.iter_mut().filter(|part| matches!(part.geometry, crate::scene::Geometry::MeshPart { .. })) {
		let count: u32 = if part.path.ends_with("Card4") { 4 } else { 8 };
		let map_path = sun.state.path().join(format!("checker-{count}.png"));
		let cell = 64 / count;
		// (the card's texture runs towards -Z)
		let rgba: Vec<u8> = (0..64u32 * 64).flat_map(|index| [60, 140, 60, if (index % 64 / cell + (63 - index / 64) / cell).is_multiple_of(2) { 255 } else { 0 }]).collect();
		crate::output::write_png(&map_path, 64, 64, &rgba, false).unwrap();
		Arc::make_mut(part).surface_appearance = Some(crate::scene::SurfaceAppearance {
			pixelated: false,
			color_map: Some(file_uri(&map_path)),
			normal_map: None,
			metalness_map: None,
			roughness_map: None,
			texture_pack: None,
			alpha_mode: 1,
			color: Vec3::ONE,
			emissive_mask: None,
			emissive_strength: 1.0,
			emissive_tint: Vec3::ONE,
		});
	}
	let mut scene = Sun::lit(scene);
	scene.environment.sky = Some(sun.black_sky());
	let view = ViewRequest { width: 1440, height: 810, camera: CameraSpec::LookAt { eye: [0.0, 150.0, -0.05], target: [0.0; 3], fov: 40.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
	let (images, stats) = sun.renderer.render(&scene, std::slice::from_ref(&view)).unwrap();
	assert!(stats.missing.is_empty(), "missing {:?}", stats.missing);
	let shares = |(row, &(_, count, ..)): (usize, &(bool, u32, f32, f32))| {
		let mut shares = [0.0; 2];
		for board in (0..3).map(|copy| middle(row, copy)) {
			let shadow = |at: Vec3| at - SUN * (at.y / SUN.y);
			let open = Sun::level(&images[0], &view, shadow(board) + Vec3::Z * 9.0, 3);
			let mut levels: Vec<f32> = (0..count * count).map(|index| Sun::level(&images[0], &view, shadow(square(board, count, index)), 1) / open).collect();
			levels.sort_by(|a, b| b.total_cmp(a));
			for (share, half) in shares.iter_mut().zip(levels.chunks(levels.len() / 2)) {
				*share += half.iter().sum::<f32>() / half.len() as f32 / 3.0;
			}
		}
		shares
	};
	let found: Vec<[f32; 2]> = CHECKERBOARDS.iter().enumerate().map(shares).collect();
	let near = CHECKERBOARDS.iter().zip(&found).all(|(&(_, _, holes, squares), found)| (found[0] - holes).abs() <= 0.02 && (found[1] - squares).abs() <= 0.02);
	assert!(near, "the holes' and the squares' shares of the open floor's level: {found:.3?}, in the client {CHECKERBOARDS:.3?}");
}

/// A map's blur widens with ShadowSoftness and stops at SUN_BLUR_MOST's steps, as the client's edges do: the 10-90 % width
/// of the edge of a 20-stud plate's shadow, the plate 3 studs up, seen straight down from 40 studs, is 0.45, 0.60, 0.825 and
/// 0.85 studs at ShadowSoftness 0.1, 0.2, 0.4 and 0.8 in the client (views edge-soft-*).
#[test]
fn the_blur_widens_past_softness_0_2_as_studios_edges_do() {
	let sun = Sun::new();
	let mut model = ModelBuilder::new("Edge");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(200.0, 1.0, 200.0), color: [255; 3], material: 272, ..Default::default() });
	model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 3.2, 0.0)), size: Vec3::new(20.0, 0.4, 20.0), color: [40; 3], material: 272, ..Default::default() });
	let base = Sun::lit(crate::scene::extract::extract(&model.into_document()));
	// the shadow's +X edge: the plate's underside middle 3 studs along -SUN, 10 studs on along X
	let edge = -SUN * (3.0 / SUN.y) * Vec3::new(1.0, 0.0, 1.0) + Vec3::X * 10.0;
	let view = ViewRequest { width: 512, height: 512, camera: CameraSpec::LookAt { eye: [edge.x, 40.0, edge.z - 0.05], target: edge.into(), fov: 10.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
	let width = |softness: f32| {
		let mut scene = base.clone();
		scene.environment.shadow_softness = softness;
		let (images, _) = sun.renderer.render(&scene, std::slice::from_ref(&view)).unwrap();
		let profile: Vec<(f32, f32)> = (0..241).map(|step| edge.x - 3.0 + step as f32 * 0.025).map(|x| (x, Sun::level(&images[0], &view, Vec3::new(x, 0.0, edge.z), 1))).collect();
		let (low, high) = profile.iter().fold((f32::MAX, f32::MIN), |(low, high), &(_, level)| (low.min(level), high.max(level)));
		let at = |share: f32| profile.iter().find(|&&(_, level)| (level - low) / (high - low) > share).map(|&(x, _)| x).unwrap();
		(at(0.9) - at(0.1)).abs()
	};
	let widths: Vec<(f32, f32, f32)> = [(0.1f32, 0.45f32), (0.2, 0.6), (0.4, 0.825), (0.8, 0.85)].into_iter().map(|(softness, client)| (softness, width(softness), client)).collect();
	assert!(widths.iter().all(|&(_, ours, client)| (ours - client).abs() <= 0.1), "the edge's 10-90 % width by ShadowSoftness (softness, ours, the client's): {widths:?}");
}

/// The client draws the sun's first map one sample a texel along the world's Z here (SUN_SQUARE), so a shadow's edge steps
/// over the floor as that grid's texels fall: 6 x 0.2 x 6 plates 6 studs over a floor, turned 0, 30 and 45 degrees, ClockTime
/// 14.5, Brightness 2, the sun alone. (turn, x, z, the client's level) at 1/4, 1/2 and 3/4 along each edge of the shadow, 0.1
/// studs inside and outside where the geometry puts it, the mean of 3 x 3 pixels; the points were set by that rule alone.
/// Recording: studio-automation obj-board/side/shadow-probe, plate-h6-yaw0, -yaw30 and -yaw45. With four samples a texel along
/// another axis r-object was 4.2 levels off on average and 19 at most, with the client's grid 0.7 and 6.2.
#[test]
fn a_plates_shadow_edges_lie_where_the_clients_first_map_puts_them() {
	const EDGES: [(f32, f32, f32, f32); 72] = [
		(0.0, 1.704, -0.456, 47.7), (0.0, 1.504, -0.456, 127.3), (0.0, 1.704, -1.956, 54.3), (0.0, 1.504, -1.956, 128.3),
		(0.0, 1.704, -3.456, 48.3), (0.0, 1.504, -3.456, 131.0), (0.0, 3.257, -4.921, 58.9), (0.0, 3.257, -5.121, 144.1),
		(0.0, 4.757, -4.921, 70.1), (0.0, 4.757, -5.121, 144.2), (0.0, 6.257, -4.921, 55.7), (0.0, 6.257, -5.121, 138.1),
		(0.0, 7.657, -3.521, 70.3), (0.0, 7.857, -3.521, 143.7), (0.0, 7.657, -2.021, 70.1), (0.0, 7.857, -2.021, 140.4),
		(0.0, 7.657, -0.521, 82.7), (0.0, 7.857, -0.521, 140.6), (0.0, 6.104, 0.944, 52.0), (0.0, 6.104, 1.144, 141.9),
		(0.0, 4.604, 0.944, 38.0), (0.0, 4.604, 1.144, 133.4), (0.0, 3.104, 0.944, 54.3), (0.0, 3.104, 1.144, 136.6),
		(30.0, 6.519, -4.77, 76.6), (30.0, 6.692, -4.87, 142.1), (30.0, 7.269, -3.471, 75.8), (30.0, 7.442, -3.571, 136.6),
		(30.0, 8.019, -2.172, 75.6), (30.0, 8.192, -2.272, 138.9), (30.0, 7.506, -0.26, 75.3), (30.0, 7.606, -0.086, 150.1),
		(30.0, 6.207, 0.49, 55.2), (30.0, 6.307, 0.664, 139.9), (30.0, 4.908, 1.24, 59.0), (30.0, 5.008, 1.414, 143.8),
		(30.0, 2.842, 0.793, 62.8), (30.0, 2.669, 0.893, 133.4), (30.0, 2.092, -0.506, 64.1), (30.0, 1.919, -0.406, 131.7),
		(30.0, 1.342, -1.805, 63.8), (30.0, 1.169, -1.705, 140.4), (30.0, 1.855, -3.717, 35.1), (30.0, 1.755, -3.891, 136.4),
		(30.0, 3.154, -4.467, 51.0), (30.0, 3.054, -4.641, 142.4), (30.0, 4.453, -5.217, 65.0), (30.0, 4.353, -5.391, 147.2),
		(45.0, 5.747, -5.132, 63.9), (45.0, 5.889, -5.274, 139.0), (45.0, 6.808, -4.072, 75.8), (45.0, 6.949, -4.213, 137.0),
		(45.0, 7.869, -3.011, 68.7), (45.0, 8.01, -3.152, 139.3), (45.0, 7.869, -1.031, 45.4), (45.0, 8.01, -0.89, 133.4),
		(45.0, 6.808, 0.03, 64.0), (45.0, 6.949, 0.171, 147.4), (45.0, 5.747, 1.09, 66.6), (45.0, 5.889, 1.232, 149.2),
		(45.0, 3.614, 1.155, 65.8), (45.0, 3.473, 1.297, 132.2), (45.0, 2.553, 0.095, 63.6), (45.0, 2.412, 0.236, 128.6),
		(45.0, 1.493, -0.966, 50.6), (45.0, 1.351, -0.825, 134.4), (45.0, 1.493, -2.946, 31.3), (45.0, 1.351, -3.087, 139.7),
		(45.0, 2.553, -4.006, 39.2), (45.0, 2.412, -4.148, 141.8), (45.0, 3.614, -5.067, 62.0), (45.0, 3.473, -5.209, 146.9),
	];
	let sun = Sun::new();
	let view = ViewRequest { width: 640, height: 360, camera: CameraSpec::LookAt { eye: [-0.088_096_43, 13.0, -13.000_545], target: [4.603_962, 0.0, -1.955_882], fov: 40.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
	let mut off = Vec::new();
	for turn in [0.0f32, 30.0, 45.0] {
		let mut model = ModelBuilder::new("Plate");
		model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(300.0, 1.0, 300.0), color: [204; 3], material: 272, ..Default::default() });
		model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 6.1, 0.0)) * Affine3A::from_rotation_y(turn.to_radians()), size: Vec3::new(6.0, 0.2, 6.0), color: [128; 3], material: 272, ..Default::default() });
		let mut scene = Sun::lit(crate::scene::extract::extract(&model.into_document()));
		scene.environment.clock_time = 14.5;
		let (images, _) = sun.renderer.render(&scene, std::slice::from_ref(&view)).unwrap();
		off.extend(EDGES.iter().filter(|edge| edge.0 == turn).map(|&(_, x, z, client)| (turn, x, z, Sun::level(&images[0], &view, Vec3::new(x, 0.0, z), 3) - client)));
	}
	let mean = off.iter().map(|edge| edge.3.abs()).sum::<f32>() / off.len() as f32;
	let worst: Vec<_> = off.iter().filter(|edge| edge.3.abs() > 8.0).collect();
	assert!(off.len() == 72 && mean <= 1.5 && worst.is_empty(), "{mean:.2} levels off the client's on average; over 8 (turn, x, z, levels): {worst:?}");
}

/// With the sun low the client's map turns to the world's Y (SUN_AXIS_TURN): the plate of the test above 2 studs over the floor at
/// ClockTime 16.5, (x, z, the client's level) by the same rule, from the recording plate-h2-yaw0-clock16.5. The client's
/// sunlit floor is a few levels darker than r-object's at that hour, so the points' common difference is taken out.
#[test]
fn a_low_suns_shadow_edges_lie_where_the_clients_turned_map_puts_them() {
	const EDGES: [(f32, f32, f32); 24] = [
		(1.928, 0.148, 79.3), (1.728, 0.148, 140.6), (1.928, -1.352, 90.4), (1.728, -1.352, 142.1),
		(1.928, -2.852, 52.1), (1.728, -2.852, 86.7), (3.811, -4.387, 42.6), (3.811, -4.587, 98.0),
		(5.311, -4.387, 48.7), (5.311, -4.587, 100.2), (6.811, -4.387, 48.3), (6.811, -4.587, 99.4),
		(8.211, -2.987, 77.6), (8.411, -2.987, 101.9), (8.211, -1.487, 70.8), (8.411, -1.487, 95.7),
		(8.211, 0.013, 67.7), (8.411, 0.013, 91.1), (6.328, 1.548, 27.1), (6.328, 1.748, 90.4),
		(4.828, 1.548, 33.3), (4.828, 1.748, 94.9), (3.328, 1.548, 33.6), (3.328, 1.748, 101.8),
	];
	let sun = Sun::new();
	let view = ViewRequest { width: 640, height: 360, camera: CameraSpec::LookAt { eye: [13.495_271, 5.0, -3.777_672_5], target: [4.828_427_3, 0.0, -1.351_600_6], fov: 40.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
	let mut model = ModelBuilder::new("Plate");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(300.0, 1.0, 300.0), color: [204; 3], material: 272, ..Default::default() });
	model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 2.1, 0.0)), size: Vec3::new(6.0, 0.2, 6.0), color: [128; 3], material: 272, ..Default::default() });
	let mut scene = Sun::lit(crate::scene::extract::extract(&model.into_document()));
	scene.environment.clock_time = 16.5;
	let (images, _) = sun.renderer.render(&scene, std::slice::from_ref(&view)).unwrap();
	let off: Vec<f32> = EDGES.iter().map(|&(x, z, client)| Sun::level(&images[0], &view, Vec3::new(x, 0.0, z), 3) - client).collect();
	let common = off.iter().sum::<f32>() / off.len() as f32;
	let spread = off.iter().map(|level| (level - common).abs()).sum::<f32>() / off.len() as f32;
	assert!(common.abs() <= 8.0 && spread <= 4.3, "{spread:.2} levels off the client's on average beside the {common:.2} they share: {off:.1?}");
}

/// How much sunlight the client's shadow maps let through behind a caster (shadow.wgsl SUN_LEAK): twelve black plates at Transparency 0.5,
/// which cast a full shadow, float 0.2 to 5 times `reach` studs in front of a white floor along the sunlight, and the camera looks along
/// it, so the middle of each shadow shows through its own plate. (the camera's distance, its field of view, the plates' side, `reach`, the
/// client's level at each plate by its distance, the mean of 3 x 3 pixels; NAN where the shadow falls beside its plate), ClockTime
/// 14.5, the sun alone. Recording: studio-automation obj-board/side/shadow-leak, leak-c0, -c0-fov70, -c1, -c2, -c3-fov20 and -c3.
const LEAK_VIEWS: [(f32, f32, f32, f32, [f32; 12]); 6] = [
	(20.0, 50.0, 2.4, 0.45, [112.2, 102.4, 90.6, 76.9, 64.0, 47.1, 28.9, 12.0, 1.0, 1.0, 1.0, 1.0]),
	(16.0, 70.0, 2.4, 0.6, [111.4, 99.2, 84.8, 69.7, 56.7, 39.3, 20.4, 2.9, 1.0, 1.0, 1.0, f32::NAN]),
	(62.0, 50.0, 4.0, 1.0, [107.4, 89.3, 69.7, 48.6, 30.3, 10.3, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
	(160.0, 50.0, 9.0, 2.5, [107.8, 86.1, 63.4, 41.2, 22.4, 2.2, 2.0, 2.0, 2.0, 2.0, 2.0, 2.0]),
	(420.0, 20.0, 18.0, 3.5, [121.0, 114.4, 106.1, 96.9, 85.3, 70.2, 54.8, 38.0, 22.7, 3.7, 3.4, 3.4]),
	(420.0, 50.0, 18.0, 4.0, [121.7, 116.8, 109.6, 100.9, 90.9, 77.4, 63.8, 47.2, 29.7, 6.7, 3.4, 3.6]),
];

/// LEAK_VIEWS' first map, at two fields of view (leak-c0 and -c0-fov70).
#[test]
fn the_first_map_lets_through_as_much_light_behind_a_plate_as_the_clients() {
	leak_plates_match(&LEAK_VIEWS[..2]);
}

/// LEAK_VIEWS' second and third maps (leak-c1 and -c2).
#[test]
fn the_far_maps_let_through_as_much_light_behind_a_plate_as_the_clients() {
	leak_plates_match(&LEAK_VIEWS[2..4]);
}

/// LEAK_VIEWS' last map (leak-c3-fov20 and -c3, the camera 420 studs from the plates).
#[test]
fn the_last_map_lets_through_as_much_light_behind_a_plate_as_the_clients() {
	leak_plates_match(&LEAK_VIEWS[4..]);
}

/// Draws `views`' plates (LEAK_VIEWS) and holds them to the client's levels: at most 1.5 off on average, none over 5.
fn leak_plates_match(views: &[(f32, f32, f32, f32, [f32; 12])]) {
	const STEPS: [f32; 12] = [0.2, 0.35, 0.5, 0.65, 0.8, 1.0, 1.2, 1.45, 1.75, 2.2, 3.0, 5.0];
	// near and far plates side by side
	const ORDER: [usize; 12] = [0, 6, 1, 7, 2, 8, 3, 9, 4, 10, 5, 11];
	let renderer = Sun::new();
	let (hour, tilt) = (2.5f32 / 24.0 * std::f32::consts::TAU, (38.0f32 - 23.5).to_radians());
	let sun = Vec3::new(-hour.sin() * tilt.cos(), hour.cos() * tilt.cos(), tilt.sin());
	let flat = Vec3::new(sun.x, 0.0, sun.z).normalize();
	let across = Vec3::new(flat.z, 0.0, -flat.x);
	let mut off = Vec::new();
	for &(distance, fov, side, reach, client) in views {
		let mut model = ModelBuilder::new("Leak");
		model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(2000.0, 1.0, 2000.0), color: [255; 3], material: 272, ..Default::default() });
		let spots: Vec<Vec3> = (0..12).map(|spot| across * ((spot % 4) as f32 - 1.5) * 1.5 * side + flat * ((spot / 4) as f32 - 1.0) * 1.5 * side / sun.y).collect();
		for (&spot, step) in spots.iter().zip(ORDER) {
			let middle = spot + sun * STEPS[step] * reach + Vec3::Y * 0.01;
			let cframe = Affine3A::from_translation(middle) * Affine3A::from_rotation_y(sun.x.atan2(sun.z));
			model.part(&PartSpec { name: "Plate".into(), cframe, size: Vec3::new(side, 0.02, side), color: [0; 3], material: 272, transparency: 0.5, ..Default::default() });
		}
		let mut scene = Sun::lit(crate::scene::extract::extract(&model.into_document()));
		scene.environment.clock_time = 14.5;
		let view = ViewRequest { width: 640, height: 360, camera: CameraSpec::LookAt { eye: (sun * distance).into(), target: [0.0; 3], fov }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
		let (images, _) = renderer.renderer.render(&scene, std::slice::from_ref(&view)).unwrap();
		off.extend(spots.iter().zip(ORDER).filter(|&(_, step)| !client[step].is_nan()).map(|(&spot, step)| (distance, STEPS[step] * reach, Sun::level(&images[0], &view, spot, 3) - client[step])));
	}
	let mean = off.iter().map(|plate| plate.2.abs()).sum::<f32>() / off.len() as f32;
	let worst: Vec<_> = off.iter().filter(|plate| plate.2.abs() > 5.0).collect();
	let plates = views.iter().flat_map(|view| view.4).filter(|level| !level.is_nan()).count();
	assert!(off.len() == plates && mean <= 1.5 && worst.is_empty(), "{mean:.2} levels off the client's on average; over 5 (camera's distance, plate's distance, levels): {worst:?}; all: {off:.2?}");
}
