//! BlurEffect and SunRaysEffect (notes/render.md "Post effects") against recordings maintainers made with our own automation
//! tool (studio-automation) of Roblox Studio 0.751 at graphics quality level 21, 1644 x 1116. The blur, on a line and a square
//! under a flat Ambient alone (automation/rules/post: 2026-12-18-mxtk53nq, 2026-12-19-mxu3w2tm, 2026-12-19-mxu3yymh): a 4 px
//! line keeps 0.605 of its shown light at Size 24, and 3 px past a white square's edge Size 4 shows 10.8 of 255. The rays of a
//! sun 40 degrees up over a black sky, from views on and off its axis (automation/rules/rays: 2026-12-19-mxu3w2tm,
//! 2026-12-19-mxu3yymh) and past the view's edge (3d-light/lane-rays-low-*).

use super::fixture_state::{FixtureState, file_uri};
use super::*;
use crate::scene::Environment;
use crate::scene::build::{ModelBuilder, PartSpec};
use crate::scene::environment::PostEffect;

struct Post {
	renderer: Renderer,
	state: FixtureState,
}

impl Post {
	fn new() -> Self {
		let state = FixtureState::new("post");
		Self { renderer: state.renderer(), state }
	}

	/// `scene` from `camera` at the fixture's 1644 x 1116, the red channel of every pixel (0-255).
	fn draw(&self, scene: &Scene, camera: CameraSpec) -> (Vec<f32>, camera::Camera) {
		let view = ViewRequest { width: 1644, height: 1116, camera, background: Background::Sky, ..Default::default() };
		let (images, _) = self.renderer.render(scene, std::slice::from_ref(&view)).expect("a render");
		let placed = view.camera.place(None, view.width, view.height);
		(images[0].rgba.iter().step_by(4).map(|&red| red as f32).collect(), placed)
	}
}

const WIDTH: usize = 1644;
const HEIGHT: usize = 1116;

/// Where a world point lands on the view, in pixels.
fn pixel(camera: &camera::Camera, point: Vec3) -> (usize, usize) {
	let clip = camera.view_projection(WIDTH as f32 / HEIGHT as f32) * point.extend(1.0);
	((((clip.x / clip.w) * 0.5 + 0.5) * WIDTH as f32) as usize, ((0.5 - (clip.y / clip.w) * 0.5) * HEIGHT as f32) as usize)
}

/// The fixture's flat light: Ambient alone, no sun, sky light or shadows.
fn flat(ambient: f32) -> Environment {
	Environment { brightness: 0.0, ambient: Vec3::splat(ambient), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Environment::default() }
}

fn sum(image: &[f32], rows: std::ops::Range<usize>, columns: std::ops::Range<usize>) -> f32 {
	rows.flat_map(|y| columns.clone().map(move |x| (y, x))).map(|(y, x)| image[y * WIDTH + x]).sum()
}

/// BlurEffect's width, reach (both in texels of a quarter of the view) and share by Size, in the two views they were read off
/// (post::BLUR_WHOLE_VIEW); the largest of two Sizes counts, and Size 0 is no blur.
#[test]
fn a_blur_is_as_wide_as_its_size_and_the_view_s_area_say() {
	let blur = |sizes: &[f32], view: (u32, u32)| super::post::blur(&sizes.iter().map(|&size| PostEffect::Blur { size }).collect::<Vec<_>>(), view, 21);
	let near = |view: (u32, u32), size: f32, sigma: f32, reach: f32, share: f32| {
		let drawn = blur(&[size], view).expect("a blur");
		assert!((drawn.sigma - sigma).abs() < 0.021 && drawn.reach == reach && (drawn.share - share).abs() < 1e-3, "Size {size} at {view:?}: {drawn:?}");
		assert_eq!(drawn.level, (view.0 / 4, view.1 / 4));
	};
	let small = (1063, 1189);
	near(small, 1.0, 0.78, 6.0, 1.0 / 12.0);
	near(small, 4.0, 0.78, 6.0, 1.0 / 3.0);
	near(small, 8.0, 0.78, 6.0, 2.0 / 3.0);
	near(small, 12.0, 1.16, 6.0, 1.0);
	near(small, 24.0, 2.34, 6.0, 1.0);
	near(small, 30.0, 2.92, 6.0, 1.0);
	near(small, 31.0, 3.03, 10.0, 1.0);
	near(small, 40.0, 3.9, 10.0, 1.0);
	near(small, 51.0, 4.99, 10.0, 1.0);
	near(small, 52.0, 5.08, 14.0, 1.0);
	near(small, 56.0, 5.46, 14.0, 1.0);
	// (0.75 pixels a Size, nothing past about 60 pixels)
	let large = (2880, 1620);
	near(large, 12.0, 2.25, 6.0, 1.0);
	near(large, 24.0, 4.5, 10.0, 1.0);
	near(large, 56.0, 10.5, 14.0, 1.0);
	// the smallest Sizes blur as wide as Size 8, less of it showing
	let [one, eight] = [1.0, 8.0].map(|size| blur(&[size], small).expect("a blur"));
	assert_eq!(one, super::post::Blur { share: 1.0 / 12.0, ..eight });
	assert_eq!(blur(&[8.0, 24.0], small), blur(&[24.0], small));
	assert_eq!(blur(&[0.0], small), None);
}

/// Under graphics quality level 12 a blur reaches as far as from there on, but no further than Size 24 does in the same view
/// (post::BLUR_OWN_REACH_FROM_LEVEL). The Gaussian is as wide at every level, and as much of it shows. (view, Size, reach below 12, from 12)
#[test]
fn a_blur_reaches_no_further_than_size_24_under_quality_level_12() {
	let blur = |size: f32, view: (u32, u32), quality: u32| super::post::blur(&[PostEffect::Blur { size }], view, quality).expect("a blur");
	for (view, size, low, reach) in [
		((1608, 1238), 4.0, 6.0, 6.0),
		((1608, 1238), 24.0, 6.0, 6.0),
		((1608, 1238), 40.0, 6.0, 10.0),
		((1608, 1238), 56.0, 6.0, 14.0),
		((2234, 1238), 20.0, 6.0, 6.0),
		((2234, 1238), 24.0, 10.0, 10.0),
		((2234, 1238), 56.0, 10.0, 14.0),
		((2880, 1620), 4.0, 6.0, 6.0),
		((2880, 1620), 24.0, 10.0, 10.0),
		((2880, 1620), 56.0, 10.0, 14.0),
	] {
		let whole = blur(size, view, 21);
		assert_eq!(whole.reach, reach, "Size {size} at {view:?}");
		assert_eq!(blur(size, view, 12), whole, "Size {size} at {view:?}");
		for quality in [1, 6, 11] {
			assert_eq!(blur(size, view, quality), super::post::Blur { reach: low, ..whole }, "Size {size} at {view:?}, level {quality}");
		}
	}
}

/// In those recordings a white line 4 px wide keeps 0.605 of its shown light at Size 24 (view blur-24), and 3 px past a
/// white square's edge pixel Size 4 shows 10.8 of 255 (view blur-4: 44, 27.4, 16.9, 10.8, 6 and 2 at 0-5 px past it).
#[test]
fn the_blur_keeps_the_light_of_thin_lines_and_haloes_small_sizes_as_the_client_does() {
	let post = Post::new();
	let pixel_stud = 1.0 / 25.55;
	let mut model = ModelBuilder::new("Blur");
	model.part(&PartSpec { name: "Backdrop".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, 6.0)), size: Vec3::new(200.0, 120.0, 1.0), color: [0; 3], material: 288, cast_shadow: false, ..Default::default() });
	model.part(&PartSpec { name: "Line".into(), cframe: Affine3A::from_translation(Vec3::new(-10.0, 0.0, 0.0)), size: Vec3::new(4.0 * pixel_stud, 6.0, 0.2), color: [255; 3], material: 272, cast_shadow: false, ..Default::default() });
	model.part(&PartSpec { name: "Square".into(), cframe: Affine3A::from_translation(Vec3::new(10.0, 0.0, 0.0)), size: Vec3::new(6.0, 6.0, 0.2), color: [255; 3], material: 272, cast_shadow: false, ..Default::default() });
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let camera = CameraSpec::LookAt { eye: [0.0, 0.0, -60.0], target: [0.0, 0.0, 0.0], fov: 40.0 };
	let mut draw = |size: Option<f32>| {
		scene.environment = Environment { effects: size.map(|size| vec![PostEffect::Blur { size }]).unwrap_or_default(), ..flat(1.0) };
		post.draw(&scene, camera.clone())
	};
	let (sharp, placed) = draw(None);
	let (line_x, middle) = pixel(&placed, Vec3::new(-10.0, 0.0, -0.1));
	let around = |image: &[f32]| sum(image, middle - 40..middle + 40, line_x - 90..line_x + 90);
	let (blurred, _) = draw(Some(24.0));
	let kept = around(&blurred) / around(&sharp);
	assert!((0.5..0.75).contains(&kept), "a 4 px line at Size 24 keeps {kept} of its shown light, the client 0.605");
	// the square's edge facing the line (the view's +X lies on its left)
	let (square_x, _) = pixel(&placed, Vec3::new(10.0, 0.0, -0.1));
	let edge = (square_x..WIDTH).find(|&x| sharp[middle * WIDTH + x] < 100.0).expect("the square's edge");
	let (small, _) = draw(Some(4.0));
	let halo = (middle - 20..middle + 20).map(|y| small[y * WIDTH + edge + 3]).sum::<f32>() / 40.0;
	assert!((4.0..20.0).contains(&halo), "3 px past a white square's edge at Size 4: {halo}, the client 10.8");
}

/// Beside a sun off the view's axis the rays are the cosine of its angle from it times an on-axis sun's, whatever the field of
/// view. Recorded with our own automation tool (studio-automation) of Roblox Studio 0.751 at graphics quality level 21,
/// 1644 x 1116: SunRaysEffect at Spread 1 over a black sky, the sun 40 degrees up, read as the Intensity at which a sun on the
/// view's axis shows the same level the same angle away: 0.866-0.872 beside a sun 30 degrees off the axis through 50 and 90
/// degree views alike (automation/rules/rays, OBJ-RULES; r-object's earlier exp(-0.09 r²) of the sun's distance in half
/// heights gave 0.871 and 0.970).
#[test]
fn sun_rays_fade_by_the_sun_s_angle_from_the_view_s_axis() {
	// a sun 40 degrees up (its rays' daytime colour) and a view turned from it by 30 degrees sideways
	let sun = Vec3::new(0.0, 40f32.to_radians().sin(), -40f32.to_radians().cos());
	for fov in [50.0f32, 90.0] {
		let across = sun.cross(Vec3::X).normalize();
		let target = glam::Quat::from_axis_angle(across, 30f32.to_radians()) * sun * 10.0;
		let placed = CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: target.into(), fov }.place(None, 1644, 1116);
		let aspect = 1644.0 / 1116.0;
		let ahead = CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: (sun * 10.0).into(), fov }.place(None, 1644, 1116);
		// the colour's green, after the 16 floats of the rays, the 4 of the sun and the 4 of its place
		let green = |placed: &crate::render::camera::Camera| {
			let uniform = super::post::sun_rays_uniform((0.05, 1.0), sun, placed.view_projection(aspect), placed.ray_unprojection(aspect), 1116, 1).expect("rays");
			bytemuck::cast_slice::<u8, f32>(bytemuck::bytes_of(&uniform))[25]
		};
		let fade = green(&placed) / green(&ahead);
		assert!((fade - 0.869).abs() < 0.005, "the sun 30 degrees off a {fov} degree view's axis: fade {fade}, Studio 0.866-0.872");
	}
}

fn black_sky(post: &Post) -> Environment {
	let image = post.state.path().join("black.png");
	crate::output::write_png(&image, 8, 8, &[0, 0, 0, 255].repeat(64), false).unwrap();
	let face = file_uri(&image);
	let sky = crate::scene::environment::Sky { skybox: std::array::from_fn(|_| face.clone()), celestial_bodies_shown: false, star_count: 0, ..Default::default() };
	// the sun 40 degrees up at noon
	Environment { clock_time: 12.0, geographic_latitude: -26.5, sky: Some(sky), ..flat(0.0) }
}

// The right half of the sky is blocked all the way to the sun. At 2x and above, sampling only
// the upper left of the depth buffer used to leave both sides equally bright.
#[test]
fn supersampling_keeps_the_wall_in_the_way_of_sun_rays() {
	let post = Post::new();
	let mut model = ModelBuilder::new("Rays");
	model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(50.0, 0.0, -10.0)), size: Vec3::new(100.0, 100.0, 0.2), color: [0; 3], material: 272, cast_shadow: false, ..Default::default() });
	let mut scene = crate::scene::extract::extract(&model.into_document());
	scene.environment = Environment { effects: vec![PostEffect::SunRays { intensity: 0.1, spread: 1.0 }], ..black_sky(&post) };
	let target = super::environment::sun_direction(scene.environment.clock_time, scene.environment.geographic_latitude).to_array();
	let green = |width, height, supersample| {
		let camera = CameraSpec::LookAt { eye: [0.0; 3], target, fov: 60.0 };
		let view = ViewRequest { width, height, supersample, camera, background: Background::Sky, bloom: false, ..Default::default() };
		let image = post.renderer.render(&scene, &[view]).expect("a render").0.remove(0).rgba;
		[width / 4, 3 * width / 4].map(|x| image[((height / 2 * width + x) * 4 + 1) as usize])
	};
	// The odd view at 2x and 4x can reuse the 190 x 110 view's depth at 1x and 2x.
	// Its split column shares a mask texel with a fully open column.
	for (width, height) in [(192, 108), (190, 110), (95, 55)] {
		let [sky, wall] = green(width, height, 1);
		assert!(sky.saturating_sub(wall) > 50, "{width}x{height}: sky {sky}, wall {wall}");
		for scale in 2..=4 {
			let [open, blocked] = green(width, height, scale);
			assert!(open.abs_diff(sky) <= 2 && blocked.abs_diff(wall) <= 2, "{width}x{height} at {scale}x: {open}, {blocked} vs {sky}, {wall}");
		}
	}
}

/// Near the sun a small Spread's rays level off. Simulator recordings (Roblox Studio 0.751, graphics quality level 21, 644 x 404,
/// views rays-0_1-0_1 and rays-0_5-0, the same view without rays taken off): the red level those rays alone show, pixels right of and below the sun.
/// Every point lies within 1.5 of Studio's; r-object had drawn 3 to 5 more.
#[test]
fn the_rays_of_a_small_spread_level_off_round_the_sun() {
	let post = Post::new();
	let mut scene = crate::scene::extract::extract(&ModelBuilder::new("Rays").into_document());
	let environment = Environment { clock_time: 14.5, geographic_latitude: 41.7333, ..black_sky(&post) };
	let views = [
		((0.1, 0.1), [(-35, 0, 251.3), (-50, 0, 248.4), (-80, 0, 223.0), (0, 40, 251.2), (60, 40, 234.7), (0, 150, 101.8)]),
		((0.5, 0.0), [(-35, 0, 251.3), (-50, 0, 250.3), (-80, 0, 230.3), (0, 40, 251.7), (60, 40, 240.1), (0, 150, 105.1)]),
	];
	let mut off = Vec::new();
	for ((intensity, spread), points) in views {
		scene.environment = Environment { effects: vec![PostEffect::SunRays { intensity, spread }], ..environment.clone() };
		let camera = CameraSpec::LookAt { eye: [0.0; 3], target: [-20.0, 22.0, 25.0], fov: 60.0 };
		let view = ViewRequest { width: 644, height: 404, camera, background: Background::Sky, bloom: false, ..Default::default() };
		let image = post.renderer.render(&scene, std::slice::from_ref(&view)).expect("a render").0.remove(0).rgba;
		for (right, down, studio) in points {
			let level = image[((96 + down) * 644 + 418 + right) as usize * 4] as f32;
			if (level - studio).abs() > 1.5 {
				off.push(format!("Intensity {intensity}, Spread {spread}, {right} right and {down} down: {level}, Studio {studio}"));
			}
		}
	}
	assert!(off.is_empty(), "{off:#?}");
}

/// The rays of a sun past the view's edge, as Studio shows them. Recorded with our own automation tool (studio-automation) of
/// Roblox Studio 0.751 (3d-light/lane-rays-low-*, two takes each): SunRaysEffect at Intensity 0.1 over a black sky, the sun 40
/// degrees up, 2880 x 1620, the green level of 13 x 13 pixels. Every point lies within 1 of Studio's. r-object had drawn
/// nothing from 52 degrees past the edge and half of Studio's rays at 38.
#[test]
fn the_rays_of_a_sun_past_the_view_s_edge_are_as_strong_as_studio_s() {
	let post = Post::new();
	let black = black_sky(&post);
	let mut scene = crate::scene::extract::extract(&ModelBuilder::new("Rays").into_document());
	// (target, field of view, Spread, Studio's level across and down the view)
	type View = ([f32; 3], f32, f32, [(f32, f32, f32); 5]);
	let views: [View; 7] = [
		// spread-1-top-10
		([0.0, 0.0, -100.0], 60.0, 1.0, [(0.5, 0.05, 124.6), (0.5, 0.3, 93.5), (0.5, 0.95, 31.2), (0.1, 0.1, 54.0), (0.9, 0.5, 41.0)]),
		// spread-1-top-29
		([0.0, -32.5568, -94.5519], 60.0, 1.0, [(0.5, 0.05, 48.0), (0.5, 0.3, 32.0), (0.5, 0.95, 12.0), (0.1, 0.1, 25.0), (0.9, 0.5, 16.0)]),
		// spread-1-foot-10
		([0.0, 98.4808, -17.3648], 60.0, 1.0, [(0.5, 0.05, 31.3), (0.5, 0.3, 47.8), (0.5, 0.95, 124.7), (0.1, 0.1, 26.0), (0.9, 0.5, 41.0)]),
		// spread-1-side-21-fov-30
		([33.9857, 93.3305, -11.5926], 30.0, 1.0, [(0.5, 0.05, 42.0), (0.5, 0.3, 44.0), (0.5, 0.95, 42.0), (0.1, 0.1, 73.2), (0.9, 0.5, 25.0)]),
		// spread-0-4-top-38
		([0.0, -46.9472, -88.2948], 60.0, 0.4, [(0.5, 0.05, 13.0), (0.5, 0.3, 7.0), (0.5, 0.95, 4.0), (0.1, 0.1, 6.0), (0.9, 0.5, 4.0)]),
		// spread-0-25-top-21 and spread-0-1-top-21
		([0.0, -19.0809, -98.1627], 60.0, 0.25, [(0.5, 0.05, 58.0), (0.5, 0.3, 24.0), (0.5, 0.95, 5.0), (0.1, 0.1, 12.0), (0.9, 0.5, 7.0)]),
		([0.0, -19.0809, -98.1627], 60.0, 0.1, [(0.5, 0.05, 30.0), (0.5, 0.3, 11.0), (0.5, 0.95, 2.0), (0.1, 0.1, 5.4), (0.9, 0.5, 3.0)]),
	];
	let mut off = Vec::new();
	for (target, fov, spread, points) in views {
		scene.environment = Environment { effects: vec![PostEffect::SunRays { intensity: 0.1, spread }], ..black.clone() };
		let view = ViewRequest { width: 1440, height: 810, camera: CameraSpec::LookAt { eye: [0.0; 3], target, fov }, background: Background::Sky, bloom: false, ..Default::default() };
		let image = post.renderer.render(&scene, std::slice::from_ref(&view)).expect("a render").0.remove(0).rgba;
		for (x, y, studio) in points {
			let level = image[((y * 810.0) as usize * 1440 + (x * 1440.0) as usize) * 4 + 1] as f32;
			if (level - studio).abs() > 1.0 {
				off.push(format!("Spread {spread}, {fov} degree view towards {target:?}, at ({x}, {y}): {level}, Studio {studio}"));
			}
		}
	}
	assert!(off.is_empty(), "{off:#?}");
}
