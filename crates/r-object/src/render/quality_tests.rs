//! What a view draws at a graphics quality level beyond the shadows and lights (crate::quality, notes/render.md
//! "Graphics quality levels"): the shading tiers by the camera, the ambient occlusion from 20, the sun's light on faces turned
//! from it, the light grid's voxel sun, the sky's grid and the culling, against recordings maintainers made with our own
//! automation tool (studio-automation) of a Roblox Studio 0.751.0.7511587 client at identity 2, each scene as its test builds
//! it, Camera.Focus on the view's target, the graphics quality level set once per session; the tests' 16 x 16 views at 256 x
//! 256 and read the same way (the mean level of the whole view). Two takes in fresh sessions agree at every pixel
//! (automation/rules/quality, 2026-12-19: one session per level and take).

use super::fixture_state::{FixtureState, file_uri};
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};

/// The sun at ClockTime 16.2, GeographicLatitude 38 (the fixture's)
const SUN: Vec3 = Vec3::new(-0.862626, 0.439530, 0.250380);
/// Where the plate turned from the sun lies ([`Views::back_lit`])
const BACK_PLATE: Vec3 = Vec3::new(64.0, 32.0, 64.0);

struct Views {
	renderer: Renderer,
	state: FixtureState,
}

impl Views {
	fn new() -> Self {
		Self::with(|_| {})
	}

	/// Views whose textures `serve` puts in the asset cache under the state folder before the Assets are made
	fn with(serve: impl FnOnce(&std::path::Path)) -> Self {
		let state = FixtureState::new("quality-shading");
		serve(state.path());
		Self { renderer: state.renderer(), state }
	}

	/// A Sky of one colour of the test's own (no Roblox install needed), no sun or moon drawn
	fn sky(&self, color: [u8; 3]) -> crate::scene::environment::Sky {
		let path = self.state.path().join(format!("sky-{}-{}-{}.png", color[0], color[1], color[2]));
		crate::output::write_png(&path, 8, 8, &[color[0], color[1], color[2], 255].repeat(64), false).unwrap();
		let uri = file_uri(&path);
		crate::scene::environment::Sky { skybox: std::array::from_fn(|_| uri.clone()), celestial_bodies_shown: false, ..Default::default() }
	}

	/// The mean level (0-255) of a view's pixels
	fn level(&self, scene: &Scene, view: ViewRequest) -> f32 {
		self.channels(scene, view).iter().sum::<f32>() / 3.0
	}

	/// The same in red, green and blue
	fn channels(&self, scene: &Scene, view: ViewRequest) -> [f32; 3] {
		let (images, _) = self.renderer.render(scene, &[view]).unwrap();
		let image = &images[0];
		std::array::from_fn(|channel| image.rgba.chunks(4).map(|pixel| pixel[channel] as f32).sum::<f32>() / (image.rgba.len() / 4) as f32)
	}

	/// The level of a white plate at BACK_PLATE whose top faces straight away from the sun, seen from 50 studs off with the
	/// view's target at `focus`, with a block at `other`
	fn back_lit(&self, focus: Vec3, other: Option<Vec3>, quality: Option<u32>, diffuse: f32, soft_false: bool) -> f32 {
		let up = -SUN;
		let side = up.cross(Vec3::Z).normalize();
		let rotation = glam::Mat3::from_cols(side, up, side.cross(up));
		let mut model = ModelBuilder::new("Backs");
		model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_mat3_translation(rotation, BACK_PLATE), size: Vec3::new(8.0, 0.2, 8.0), color: [230; 3], material: 272, ..Default::default() });
		if let Some(at) = other {
			model.part(&PartSpec { name: "Other".into(), cframe: Affine3A::from_translation(at), size: Vec3::ONE, color: [230; 3], material: 272, ..Default::default() });
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, diffuse, 0.0);
		(environment.clock_time, environment.geographic_latitude, environment.brightness, environment.global_shadows) = (16.2, 38.0, 2.0, false);
		environment.sky = Some(self.sky([0, 0, 0]));
		if soft_false {
			(environment.lighting_style, environment.prioritize_lighting_quality) = (crate::scene::environment::LIGHTING_STYLE_SOFT, false);
		}
		self.level(&scene, view(BACK_PLATE + up * 50.0, focus, 2.0 * (3.0f32 / 50.0).atan().to_degrees(), quality))
	}
}

fn view(eye: Vec3, target: Vec3, fov: f32, quality: Option<u32>) -> ViewRequest {
	ViewRequest { width: 16, height: 16, camera: CameraSpec::LookAt { eye: eye.to_array(), target: target.to_array(), fov }, background: Background::Color([0.0, 0.0, 0.0]), bloom: false, quality, ..Default::default() }
}

/// The client's lowest shading has no sun glare on a large floor (lit by vertex, its corners far from the
/// glare), the per-pixel shading does: a white SmoothPlastic floor under the sun alone, seen against the sun
/// where it mirrors it (views glare-*: the floor 175 of 255 at levels 1 and 4, 223.8 at 6 and 21 from 30 studs). At 6 a
/// part within 36 studs of the camera is lit per pixel and one farther by vertex, wherever Camera.Focus is
/// (render::EYE_TIERS): from 30 studs 223.8 with the focus on the floor or 150 studs along the view, from 100 studs 175
/// as at 4, and 223.9 at 21.
#[test]
fn the_sun_glares_where_a_level_lights_per_pixel() {
	let views = Views::new();
	let mut model = ModelBuilder::new("Glare");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(400.0, 1.0, 400.0), color: [255; 3], material: 272, ..Default::default() });
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let environment = &mut scene.environment;
	(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
	(environment.clock_time, environment.geographic_latitude, environment.brightness) = (16.2, 38.0, 2.0);
	environment.sky = Some(views.sky([0, 0, 0]));
	// against the sun, 26 degrees down: the mirror image of the sun on the floor at the origin
	let ahead = Vec3::new(SUN.x, 0.0, SUN.z).normalize();
	let back = -ahead * 26f32.to_radians().cos() + Vec3::Y * 26f32.to_radians().sin();
	// the floor's glare seen from `studs` along `back`, the same spot in view (2 degrees from 30 studs)
	let glare_from = |studs: f32, quality: Option<u32>, focus: Vec3| views.level(&scene, view(back * studs, focus, 60.0 / studs, quality));
	let glare = |quality: Option<u32>, focus: Vec3| glare_from(30.0, quality, focus);
	let top = glare(None, Vec3::ZERO);
	let lowest = glare(Some(4), Vec3::ZERO);
	assert!(top > lowest + 40.0, "the glare at 21 ({top}) over the lowest shading's floor ({lowest})");
	assert!((glare(Some(21), Vec3::ZERO) - top).abs() < 0.5);
	// 6: per pixel 13 studs over the floor, the focus on the floor or 150 studs along the view (52 studs under it)
	let near = glare(Some(6), Vec3::ZERO);
	let focus_far = glare(Some(6), back * 30.0 - back * 150.0);
	assert!(near > lowest + 30.0, "level 6, 13 studs over the floor: per pixel ({near}, lowest {lowest})");
	assert!((focus_far - near).abs() < 0.5, "level 6: the focus 52 studs under the floor changes nothing ({focus_far} against {near})");
	// from 100 studs (44 over the floor) by vertex, the focus on the floor
	let (far, far_lowest) = (glare_from(100.0, Some(6), Vec3::ZERO), glare_from(100.0, Some(4), Vec3::ZERO));
	assert!((far - far_lowest).abs() < 2.0, "level 6, 44 studs over the floor, the focus on it: by vertex ({far}, lowest {far_lowest})");
	assert!(glare_from(100.0, None, Vec3::ZERO) > far_lowest + 40.0, "level 21 from 100 studs: the glare");
	assert!((glare(Some(1), Vec3::ZERO) - lowest).abs() < 0.5, "1 to 4 alike");
}

/// Below the high-quality shading, which draws no sky specular, the sun's diffuse keeps what that specular would reflect,
/// where r-object's had given up the 0.04 a level-21 surface gives the sky specular and read 2 of 255 darker at 1-5. A grey
/// Plastic floor under the sun alone, the sun behind the camera (views diffuse-*): at 4 (by vertex) 77 at
/// EnvironmentSpecularScale 0 and 1 alike, at 5 (per pixel) 77.57 at both; at 21 77.96 at 0 and 75.59 at 1.
#[test]
fn the_lower_shadings_keep_the_diffuse_the_sky_specular_leaves() {
	let views = Views::new();
	let mut model = ModelBuilder::new("Floor");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(64.0, 1.0, 64.0), color: [128; 3], material: 256, ..Default::default() });
	let base = crate::scene::extract::extract(&model.into_document());
	let floor = |specular: f32, quality: Option<u32>| {
		let mut scene = base.clone();
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, specular);
		(environment.clock_time, environment.geographic_latitude, environment.brightness) = (16.2, 38.0, 2.0);
		environment.sky = Some(views.sky([0, 0, 0]));
		// from the sun's side, 50 degrees down: no glare
		let ahead = Vec3::new(SUN.x, 0.0, SUN.z).normalize();
		let eye = (ahead * 50f32.to_radians().cos() + Vec3::Y * 50f32.to_radians().sin()) * 12.0;
		views.level(&scene, view(eye, Vec3::ZERO, 10.0, quality))
	};
	let (plain, specular) = (floor(0.0, None), floor(1.0, None));
	assert!(plain > specular + 1.0, "at 21 the diffuse gives up the sky specular's share ({plain} against {specular})");
	for level in [4, 5] {
		let (plain, specular) = (floor(0.0, Some(level)), floor(1.0, Some(level)));
		assert!((plain - specular).abs() < 0.3, "level {level}: the full diffuse whatever EnvironmentSpecularScale ({plain} against {specular})");
		assert!(plain > 20.0 && plain < 240.0, "level {level}: the floor lit, not clipped ({plain})");
	}
}

/// A Metal plate under a sky of one colour, seen from 20 and from 150 studs over it, the focus on the plate. In the client the
/// level counts at both distances: at 7 the plate reads 127 of 255 from 20 studs where it reads 144 at 21, under a white sky, and
/// 147 against 136 from 150 studs, past that level's 55 studs of high-quality shading. The skies are even pictures the client
/// has itself (white, and a blue of 89, 169, 226), and the levels are the mean of the whole view in two takes
/// (automation/rules/rules-packs and rules-rest, 2026-12-24). Metal's maps aren't there offline, so the plate has their mean
/// levels: they are nearly even (standard deviations 2.4, 0.6, 0 and 1.8 of 255).
#[test]
#[ignore = "known failing: 7 of 12 views differ, 4 of them at level 7: blue sky, 20 studs: [29.0, 82.4, 124.7], the client [23.2, 71.3, 109.3]; blue sky, 150 studs: [31.0, 88.0, 133.0], the client [25.0, 74.0, 114.8]; white sky, 20 studs: [144.0, 142.0, 143.1], the client [127.5, 126.8, 128.7]; and more"]
fn metals_reflect_the_sky_within_the_high_quality_radius() {
	let views = Views::with(|state| super::direct_light_tests::serve_even_maps(state, 1088, [[227; 3], [127, 127, 255], [255; 3], [45; 3]]));
	let mut model = ModelBuilder::new("Metal");
	model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.2, 0.0)), size: Vec3::new(12.0, 0.4, 12.0), color: [163, 162, 165], material: 1088, ..Default::default() });
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let environment = &mut scene.environment;
	(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 1.0, 1.0);
	(environment.brightness, environment.global_shadows) = (0.0, false);
	let mut apart = Vec::new();
	for (sky, height, quality, client) in [
		([89, 169, 226], 20.0, 7, [23.2, 71.3, 109.3]),
		([89, 169, 226], 20.0, 21, [28.8, 83.9, 125.2]),
		([89, 169, 226], 20.0, 18, [28.7, 83.9, 125.0]),
		([89, 169, 226], 150.0, 7, [25.0, 74.0, 114.8]),
		([89, 169, 226], 150.0, 21, [26.3, 77.8, 117.3]),
		([89, 169, 226], 150.0, 18, [26.0, 76.8, 116.0]),
		([255, 255, 255], 20.0, 7, [127.5, 126.8, 128.7]),
		([255, 255, 255], 20.0, 21, [144.3, 143.3, 145.7]),
		([255, 255, 255], 20.0, 18, [144.1, 143.2, 145.6]),
		([255, 255, 255], 150.0, 7, [146.9, 146.3, 148.8]),
		([255, 255, 255], 150.0, 21, [136.0, 135.1, 137.2]),
		([255, 255, 255], 150.0, 18, [134.8, 133.9, 136.3]),
	] {
		scene.environment.sky = Some(views.sky(sky));
		let fov = 2.0 * (4.0f32 / height).atan().to_degrees();
		let shown = views.channels(&scene, view(Vec3::new(0.0, height, 0.05), Vec3::ZERO, fov, Some(quality)));
		if shown.iter().zip(client).any(|(shown, client): (&f32, f32)| (shown - client).abs() > 2.0) {
			apart.push(format!("sky {sky:?}, {height} studs, level {quality}: {shown:.1?}, the client {client:?}"));
		}
	}
	assert!(apart.is_empty(), "{}", apart.join("; "));
}

/// Ambient occlusion from level 20: the floor 0.25 studs from a box under Ambient alone reads 133.6 of 255 at level 19 and
/// 123.9 at 20 and 21 in the client's 320 x 180 view (views ao-l19, ao-l20, ao-l21; 3 x 3 pixels).
#[test]
fn ambient_occlusion_starts_at_level_20() {
	let views = Views::new();
	let mut model = ModelBuilder::new("Occlusion");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(100.0, 1.0, 100.0), color: [220; 3], material: 272, ..Default::default() });
	model.part(&PartSpec { name: "Box".into(), cframe: Affine3A::from_translation(Vec3::new(-12.0, 4.0, 0.0)), size: Vec3::splat(8.0), color: [220; 3], material: 272, ..Default::default() });
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let environment = &mut scene.environment;
	(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::splat(150.0 / 255.0), Vec3::ZERO, 0.0, 0.0, 0.0);
	environment.sky = Some(views.sky([0, 0, 0]));
	let corner = |quality: Option<u32>| {
		let request = ViewRequest { width: 320, height: 180, camera: CameraSpec::LookAt { eye: [0.0, 20.0, 30.0], target: [0.0, 2.0, 0.0], fov: 50.0 }, background: Background::Color([0.0, 0.0, 0.0]), bloom: false, quality, ..Default::default() };
		let (images, _) = views.renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		// the floor 0.25 studs off the box's +Z face, 3 x 3 pixels
		let camera = request.camera.place(None, request.width, request.height);
		let clip = camera.view_projection(request.width as f32 / request.height as f32) * Vec3::new(-12.0, 0.0, 4.25).extend(1.0);
		let (x, y) = ((((clip.x / clip.w) * 0.5 + 0.5) * request.width as f32) as i32, ((0.5 - (clip.y / clip.w) * 0.5) * request.height as f32) as i32);
		let mut sum = 0.0;
		for (dx, dy) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy))) {
			let index = ((y + dy) as u32 * request.width + (x + dx) as u32) as usize * 4;
			sum += images[0].rgba[index..index + 3].iter().map(|&channel| channel as f32).sum::<f32>() / 27.0;
		}
		sum
	};
	let (open, occluded) = (corner(Some(19)), corner(Some(20)));
	// (the occlusion is sized in pixels: at this small view it darkens 0.25 studs off by ~11 of 255)
	assert!(occluded < open - 6.0, "the floor by the box darkens at 20 ({occluded}) and not at 19 ({open})");
	assert!((corner(None) - occluded).abs() < 0.5);
}

/// Faces turned away from the sun take 0.41 · |n·l| of its light where a part's cluster lies past the level's radius of
/// the camera (crate::quality::Quality::back_light_radius, render::EYE_TIERS; `backs`, `chunk`, `cluster` measured it
/// from the focus before 2026-12-01): a white plate whose face looks straight away from the sun, 50 studs from the
/// camera, without GlobalShadows (no light grid). Lit at level 4 (every part), not at 21 (599.5 studs); at 7 (19.5
/// studs) lit alone in its 128 x 64 x 128-stud cell, not with a block 13 studs from the camera in the cell, lit again
/// with that block across the cell's edge. Half as lit at EnvironmentDiffuseScale 0.5, not at all at 1 (the sky black:
/// its own light nothing). In the client (views backs-*): 153 of 255 at level 4, 0 at 21; at 7 153 alone in its cell, 0 with
/// the block 13 studs from the camera in it, 153 with the block across the cell's edge; at 4 101 at EnvironmentDiffuseScale
/// 0.5 and 0 at 1. Under Soft with PrioritizeLightingQuality false, with the block 13 studs from the camera, 153 at levels 14
/// and 21, as at level 4 (views backs-near-soft-false-*, in a place file that holds both settings, since a script at identity 2
/// can set neither; automation/rules/quality-soft-false, 2026-12-21, two takes the same at every pixel).
#[test]
fn faces_turned_from_the_sun_take_its_back_light_past_the_level_radius() {
	let views = Views::new();
	let focus = BACK_PLATE - SUN * 40.0;
	let draw_lit = |other: Option<Vec3>, quality: Option<u32>, diffuse: f32, soft_false: bool| views.back_lit(focus, other, quality, diffuse, soft_false);
	let draw_at = |other: Option<Vec3>, quality: Option<u32>, diffuse: f32| draw_lit(other, quality, diffuse, false);
	let draw = |other: Option<Vec3>, quality: Option<u32>| draw_at(other, quality, 0.0);
	let lit = draw(None, Some(4));
	assert!(lit > 60.0, "level 4: the face turned from the sun takes its back light ({lit})");
	assert!(draw(None, None) < 1.0 && draw(None, Some(21)) < 1.0, "level 21: none within 599.5 studs of the focus");
	assert!((draw(None, Some(7)) - lit).abs() < 1.0, "level 7: alone in its cell, 40 studs out ({} against {lit})", draw(None, Some(7)));
	// a block 13 studs from the camera, off the view, in the plate's cell; then across the cell's edge at X = 128
	let near = focus + Vec3::new(0.0, 0.0, 8.0);
	assert!(near.x < 128.0 && near.y < 64.0 && near.z < 128.0 && near.min_element() >= 0.0);
	assert!(draw(Some(near), Some(7)) < 1.0, "level 7: its cluster reaches within 19.5 studs of the camera");
	assert!((draw(Some(near), Some(4)) - lit).abs() < 1.0, "level 4: every cluster");
	assert!((draw(Some(Vec3::new(130.0, near.y, near.z)), Some(7)) - lit).abs() < 1.0, "level 7: a block in the next cell leaves it out");
	let half = draw_at(None, Some(4), 0.5);
	assert!(half > 10.0 && half < lit - 15.0, "EnvironmentDiffuseScale 0.5: about half the light ({half} against {lit})");
	assert!(draw_at(None, Some(4), 1.0) < 1.0, "EnvironmentDiffuseScale 1: none");
	// under Soft with PrioritizeLightingQuality false every part at 21, without a level too (a client's `chunk` and `kinds`)
	for quality in [None, Some(21), Some(14)] {
		let soft = draw_lit(Some(near), quality, 0.0, true);
		assert!((soft - lit).abs() < 1.0, "Soft with PrioritizeLightingQuality false, level {quality:?}: lit within the radius ({soft} against {lit})");
	}
}

/// The tiers follow the camera, not Camera.Focus (render::EYE_TIERS): at level 7 the face turned from the sun stays dark
/// with a block 13 studs from the camera in its cell, the view's focus (its target) 10, 50 or 350 studs out along the
/// view (views tiers-*: 0 of 255 at each focus, 153 alone in its cell); measured from the focus
/// the cell is 300 studs from the last and the face would be lit.
#[test]
fn the_shading_tiers_follow_the_camera_not_the_focus() {
	assert_ne!(shading_terms() & EYE_TIERS, 0, "on by default");
	let views = Views::new();
	let (plate, away) = (BACK_PLATE, -SUN);
	let eye = plate + away * 50.0;
	let block = plate + away * 40.0 + Vec3::new(0.0, 0.0, 8.0);
	let draw = |focus: Vec3, with_block: bool| views.back_lit(focus, with_block.then_some(block), Some(7), 0.0, false);
	let lit = draw(plate, false);
	assert!(lit > 60.0, "alone in its cell, 50 studs from the camera: lit ({lit})");
	for focus in [plate + away * 40.0, plate, plate - away * 300.0] {
		let dark = draw(focus, true);
		assert!(dark < 1.0, "the block 13 studs from the camera, the focus {} studs out: dark ({dark})", (focus - eye).length());
	}
}

/// The light grid's voxel sun where a level draws no shadow maps (level 4, the sun 26 degrees up), read 6 studs along the
/// normal: a 4-stud block on a floor leaves the floor beside it in the sun where a 16-stud block shades it (views voxel-*:
/// 2 studs past the 4-stud block 138 of 255, 4 studs past the 16-stud block 14.25). The client shades it so with Camera.Focus
/// on that floor or 1,000 studs further along the view alike (14.25 both; 138 both beside the low block): the grid's
/// sun is kept round the camera as well as round the focus.
#[test]
fn the_voxel_sun_reads_six_studs_out_wherever_the_focus_is() {
	let views = Views::new();
	let mut model = ModelBuilder::new("VoxelSun");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(240.0, 1.0, 240.0), color: [200; 3], material: 272, ..Default::default() });
	model.part(&PartSpec { name: "Tall".into(), cframe: Affine3A::from_translation(Vec3::new(8.0, 8.0, 8.0)), size: Vec3::splat(16.0), color: [200; 3], material: 272, ..Default::default() });
	model.part(&PartSpec { name: "Low".into(), cframe: Affine3A::from_translation(Vec3::new(-38.0, 2.0, -38.0)), size: Vec3::splat(4.0), color: [200; 3], material: 272, ..Default::default() });
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let environment = &mut scene.environment;
	(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
	(environment.clock_time, environment.geographic_latitude, environment.brightness) = (16.2, 38.0, 2.0);
	environment.sky = Some(views.sky([0, 0, 0]));
	// the floor seen from 40 studs straight up, a stud across, the focus on it or 1,000 studs on along the view
	let floor = |point: Vec3, far: bool| {
		let eye = point + Vec3::new(0.0, 40.0, 0.05);
		let target = if far { point + (point - eye).normalize() * 1000.0 } else { point };
		views.level(&scene, view(eye, target, 2.0 * (0.5f32 / 40.0).atan().to_degrees(), Some(4)))
	};
	// along the sun's bearing past each block's far side
	let bearing = Vec3::new(-SUN.x, 0.0, -SUN.z).normalize();
	let past = |middle: Vec3, half: f32, distance: f32| middle + bearing * (half * (bearing.x.abs() + bearing.z.abs()) + distance);
	let (tall, low) = (past(Vec3::new(8.0, 0.0, 8.0), 8.0, 4.0), past(Vec3::new(-38.0, 0.0, -38.0), 2.0, 2.0));
	let (shaded, shaded_far, beside, beside_far) = (floor(tall, false), floor(tall, true), floor(low, false), floor(low, true));
	assert!(shaded < beside * 0.6, "4 studs past the 16-stud block: {shaded}, 2 studs past the 4-stud block {beside} (the client 14.25 and 138)");
	assert!((shaded_far - shaded).abs() < 1.5 && (beside_far - beside).abs() < 1.5, "the focus 1,000 studs on changes nothing: past the 16-stud block {shaded_far} against {shaded}, past the 4-stud block {beside_far} against {beside} (the client 14.25 and 138 with either focus)");
}

/// A Roblox client keeps the sky's grid only in the square 512 studs either side of the multiple of 128 nearest the camera
/// along X and Z: a plate's underside under OutdoorAmbient alone reads closed from a camera under it (views region-*: 0 of
/// 255), and open from one 800 studs off along X looking at the same spot (194.6), and closed again at a spot 700 studs
/// along from that camera (1).
#[test]
fn the_sky_grid_holds_only_round_the_camera() {
	let views = Views::new();
	let mut model = ModelBuilder::new("Region");
	model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(2000.0, 1.0, 600.0), color: [200; 3], material: 272, ..Default::default() });
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let environment = &mut scene.environment;
	(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ONE, 0.0, 0.0);
	(environment.brightness, environment.global_shadows) = (0.0, true);
	environment.sky = Some(views.sky([0, 0, 0]));
	let under = |eye: Vec3, spot: Vec3| views.level(&scene, view(eye, spot, 2.0, None));
	let near = under(Vec3::new(20.0, -30.0, 0.05), Vec3::new(20.0, -1.0, 0.0));
	assert!(near < 5.0, "the underside from a camera under it: {near} (closed)");
	// from 800 studs along X the camera's square runs from 256 to 1,280: the spot past it reads open, one within it closed
	let far = under(Vec3::new(800.0, -30.0, 0.05), Vec3::new(20.0, -1.0, 0.0));
	assert!(far > 100.0, "the same spot from a camera 800 studs off along X: {far} (open)");
	let within = under(Vec3::new(800.0, -30.0, 0.05), Vec3::new(700.0, -1.0, 0.0));
	assert!(within < 5.0, "a spot 700 studs along from that camera: {within} (closed)");
}

/// Where the grid lets through part of the sky a Roblox client adds OutdoorAmbient over Ambient by that part,
/// A + v max(O - A, 0): a floor under a row of sheets lit by both reads brighter than by either alone, and an open floor as
/// the brighter of the two (views mix-*: under the sheets Ambient 0.4 68.4 of 255, OutdoorAmbient 0.7 123.9, both 131; in
/// the open 68.4, 145 and 145).
#[test]
fn ambient_and_outdoor_ambient_mix_by_the_grid() {
	let views = Views::new();
	let mut model = ModelBuilder::new("Mix");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(200.0, 1.0, 48.0), color: [200; 3], material: 272, ..Default::default() });
	for i in -3..3 {
		model.part(&PartSpec { name: format!("Sheet{i}"), cframe: Affine3A::from_translation(Vec3::new(4.0 * i as f32 + 2.0, 10.0, 0.0)), size: Vec3::new(0.5, 4.0, 24.0), color: [200; 3], material: 272, ..Default::default() });
	}
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let environment = &mut scene.environment;
	(environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness, environment.global_shadows) = (0.0, 0.0, 0.0, true);
	environment.sky = Some(views.sky([0, 0, 0]));
	let floor = |scene: &Scene, x: f32| views.level(scene, view(Vec3::new(x, 7.0, 0.05), Vec3::new(x, 0.0, 0.0), 20.0, None));
	let lit = |ambient: f32, outdoor: f32, x: f32| {
		let mut scene = scene.clone();
		(scene.environment.ambient, scene.environment.outdoor_ambient) = (Vec3::splat(ambient), Vec3::splat(outdoor));
		floor(&scene, x)
	};
	let (a, o, both) = (lit(0.4, 0.0, 0.0), lit(0.0, 0.7, 0.0), lit(0.4, 0.7, 0.0));
	assert!(both > a.max(o) + 4.0, "under the sheets: Ambient {a}, OutdoorAmbient {o}, both {both}");
	let (a, o, both) = (lit(0.4, 0.0, 60.0), lit(0.0, 0.7, 60.0), lit(0.4, 0.7, 60.0));
	assert!((both - a.max(o)).abs() < 0.5, "open: Ambient {a}, OutdoorAmbient {o}, both {both}");
}

/// The same in the picture: the floor 2 studs past a 4-stud block on the side away from the sun (26 degrees up) lies in
/// the block's sharp shadow where the sun's shadow maps are drawn; under Soft with PrioritizeLightingQuality false a view
/// without a level draws none, and the voxel sun leaves that floor as lit as open floor
/// (`the_voxel_sun_reads_six_studs_out_wherever_the_focus_is`). Under Realistic with it false a shadowed PointLight
/// 400 studs from the camera lights the floor from its voxels, where with it true its shadow map darkens the floor under a
/// plate (`a_quality_level_lights_per_pixel_only_to_its_reach`). In the client (views plq-*, those under Soft and with it
/// false from place files, as a script can't set either): open floor 139.25 of 255 and the block's shadow 0 under Realistic
/// and under Soft with it true, 139.25 at both under Soft with it false; the floor under the plate 400 studs below the
/// camera 42.34 against 181.92 on the other side, and with it false 225.47 against 231.19. Two takes of each are the same at
/// every pixel (automation/rules/quality, quality-soft-true, quality-soft-false and rules-lamps), and the views here are held
/// within 2 of them.
#[test]
#[ignore = "known failing: 4 of 7 levels differ: under the plate: 2.00, the client 42.34; beside the plate: 216.22, the client 181.92; under the plate with it false: 235.00, the client 225.47; and more"]
fn a_view_without_a_level_follows_prioritize_lighting_quality() {
	let views = Views::new();
	let mut model = ModelBuilder::new("DefaultLevel");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(240.0, 1.0, 240.0), color: [200; 3], material: 272, ..Default::default() });
	model.part(&PartSpec { name: "Low".into(), cframe: Affine3A::from_translation(Vec3::new(-38.0, 2.0, -38.0)), size: Vec3::splat(4.0), color: [200; 3], material: 272, ..Default::default() });
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let environment = &mut scene.environment;
	(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
	(environment.clock_time, environment.geographic_latitude, environment.brightness) = (16.2, 38.0, 2.0);
	environment.sky = Some(views.sky([0, 0, 0]));
	let bearing = Vec3::new(-SUN.x, 0.0, -SUN.z).normalize();
	let behind = Vec3::new(-38.0, 0.0, -38.0) + bearing * (2.0 * (bearing.x.abs() + bearing.z.abs()) + 2.0);
	let open = Vec3::new(40.0, 0.0, 40.0);
	let floor = |scene: &Scene, point: Vec3, quality: Option<u32>| views.level(scene, view(point + Vec3::new(0.0, 40.0, 0.05), point, 2.0 * (0.5f32 / 40.0).atan().to_degrees(), quality));
	let lit = floor(&scene, open, None);
	assert!(lit > 60.0, "open floor in the sun ({lit})");
	let mut apart = Vec::new();
	let mut near = |place: &str, level: f32, client: f32| {
		if (level - client).abs() > 2.0 {
			apart.push(format!("{place}: {level:.2}, the client {client}"));
		}
	};
	near("open floor", lit, 139.25);
	let shaded = floor(&scene, behind, None);
	near("the block's shadow", shaded, 0.0);
	assert!(shaded < 0.3 * lit, "Realistic with PrioritizeLightingQuality true: the block's shadow ({shaded} against {lit})");
	scene.environment.lighting_style = crate::scene::environment::LIGHTING_STYLE_SOFT;
	assert!((floor(&scene, behind, None) - shaded).abs() < 1.0, "Soft with it true: the shadow maps as under Realistic");
	scene.environment.prioritize_lighting_quality = false;
	let soft = floor(&scene, behind, None);
	assert!((soft - lit).abs() < 1.5, "Soft with it false: no shadow maps, the voxel sun alone ({soft} against {lit})");
	assert!((soft - floor(&scene, behind, Some(21))).abs() < 0.01, "as at --quality 21");
	near("the block's shadow under Soft with it false", soft, 139.25);

	let mut model = ModelBuilder::new("DefaultLights");
	model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(60.0, 1.0, 60.0), color: [255; 3], material: 272, ..Default::default() });
	model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::new(5.0, 4.0, 0.0)), size: Vec3::new(6.0, 0.4, 6.0), color: [255; 3], material: 272, ..Default::default() });
	let carrier = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 8.0, 0.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
	model.child(carrier, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 16.0f32).with_property("Brightness", 2.0f32));
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let environment = &mut scene.environment;
	(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0, 0.0);
	environment.sky = Some(views.sky([0, 0, 0]));
	// the floor 400 studs straight under the camera: in the plate's shadow, the other side
	let under = |scene: &Scene, x: f32| views.level(scene, view(Vec3::new(x, 400.0, -0.05), Vec3::new(x, 0.0, 0.0), 0.4, None));
	let (shade, open) = (under(&scene, 10.0), under(&scene, -10.0));
	assert!(open > 40.0 && shade < 0.15 * open, "PrioritizeLightingQuality true: per pixel, the plate's shadow ({shade} against {open})");
	near("under the plate", shade, 42.34);
	near("beside the plate", open, 181.92);
	scene.environment.prioritize_lighting_quality = false;
	let (shade, open) = (under(&scene, 10.0), under(&scene, -10.0));
	assert!(open > 40.0 && shade > 0.9 * open, "false: from the voxels past 284 studs, the shadow lit like the other side ({shade} and {open})");
	near("under the plate with it false", shade, 225.47);
	near("beside the plate with it false", open, 231.19);
	assert!(apart.is_empty(), "{} of 7 levels differ: {}", apart.len(), apart.join("; "));
}

/// A client culls by the distance from the camera alone, wherever Camera.Focus is: at level 1 (500 studs) a cube 200 studs
/// ahead is drawn with the focus 900 studs out (its box 680 from the focus), as from a CFrame camera, whose focus is the
/// camera itself (the board's view-distance scenes: a client at level 1 with its Focus held 1,020 studs ahead draws the floor
/// and the pillars near its camera). Past the level's distance from the camera it is left out.
#[test]
fn a_level_culls_round_the_camera_alone() {
	let views = Views::new();
	let mut model = ModelBuilder::new("Far");
	model.part(&PartSpec { name: "Cube".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -210.0)), size: Vec3::splat(20.0), color: [255; 3], material: 288, ..Default::default() });
	let mut scene = crate::scene::extract::extract(&model.into_document());
	scene.environment.sky = Some(views.sky([0, 0, 0]));
	let looking = |eye: f32, target: f32, quality: Option<u32>| views.level(&scene, view(Vec3::new(0.0, 0.0, eye), Vec3::new(0.0, 0.0, -target), 10.0, quality));
	assert!(looking(0.0, 900.0, None) > 60.0, "the cube fills the view at 21");
	// (a level shades the Neon its own way: drawn is most of the view lit)
	for (target, quality) in [(900.0, 1), (600.0, 1), (900.0, 13)] {
		let level = looking(0.0, target, Some(quality));
		assert!(level > 60.0, "level {quality}, the focus {target} studs out: drawn ({level})");
	}
	assert!(looking(400.0, 900.0, Some(1)) < 5.0, "level 1, the cube's box 600 studs from the camera: left out");
	let from_camera = ViewRequest { camera: CameraSpec::CFrame { components: [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 10.0, near: None }, ..view(Vec3::ZERO, Vec3::NEG_Z, 10.0, Some(1)) };
	let level = views.level(&scene, from_camera);
	assert!(level > 60.0, "a CFrame camera at level 1: drawn ({level})");
}
