//! Glass (notes/materials.md "Glass"): the sky it reflects by its own Fresnel whatever EnvironmentSpecularScale and tinted
//! by its colour, the light opaque Glass gives up at grazing angles, its Reflectance's mirror image whatever the light, a
//! Glass MeshPart's vertex alpha and colours, the push off the view's axis, and no refraction below graphics quality
//! level 16. Each scene has a uniform white or black Sky of its own (8 x 8 file faces), so nothing waits on Roblox's
//! built-in textures. The refraction is held to recordings maintainers made with our own automation tool
//! (studio-automation) of a Roblox Studio 0.751.0.7511587 client at identity 2, 512 x 348, under a black sky (a built-in
//! black texture of Studio's on every face), at graphics quality levels 21 and 15; two takes in fresh sessions
//! (automation/rules/glass: level 21 2026-12-19-mxu5q3uk and 2026-12-19-mxu6z4jn, level 15 2026-12-19-mxu6zlxi and
//! 2026-12-19-mxu7015n; their largest changes 166 and 164, 182 and 182, 3 and 3).

use super::fixture_state::{FixtureState, file_uri};
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Content, Vector3};

const GLASS: u32 = 1568;
const SMOOTH_PLASTIC: u32 = 272;

struct Bench {
	renderer: Renderer,
	state: FixtureState,
	white: String,
	black: String,
}

impl Bench {
	fn new(name: &str) -> Self {
		let state = FixtureState::new(name);
		direct_light_tests::serve_glass_roughness(state.path());
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(gpu, assets).expect("a renderer");
		let face = |name: &str, level: u8| {
			let path = state.path().join(format!("{name}.png"));
			crate::output::write_png(&path, 8, 8, &[level, level, level, 255].repeat(64), false).unwrap();
			file_uri(&path)
		};
		let (white, black) = (face("white-sky", 255), face("black-sky", 0));
		Self { renderer, state, white, black }
	}

	fn file(&self, name: &str, bytes: &[u8]) -> String {
		let path = self.state.path().join(name);
		std::fs::write(&path, bytes).unwrap();
		file_uri(&path)
	}

	/// The model's scene under the white Sky (`white`, else a black one), in the dark unless `light` changes it
	fn scene(&self, model: ModelBuilder, white: bool, light: impl FnOnce(&mut crate::scene::Environment)) -> Scene {
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let face = if white { &self.white } else { &self.black };
		scene.environment.sky = Some(crate::scene::environment::Sky { skybox: std::array::from_fn(|_| face.clone()), celestial_bodies_shown: false, ..Default::default() });
		let env = &mut scene.environment;
		(env.ambient, env.outdoor_ambient, env.brightness, env.environment_diffuse_scale, env.environment_specular_scale, env.global_shadows) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0, 0.0, false);
		light(env);
		scene
	}

	/// The scene's image (RGBA, `width` x `height`) from `eye` towards `target`
	fn image(&self, scene: &Scene, eye: [f32; 3], target: [f32; 3], fov: f32, width: u32, height: u32, quality: Option<u32>) -> Vec<u8> {
		let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye, target, fov }, background: Background::Color([0.0; 3]), bloom: false, quality, ..Default::default() };
		let (images, _) = self.renderer.render(scene, std::slice::from_ref(&request)).unwrap();
		images.into_iter().next().unwrap().rgba
	}
}

fn pixel(image: &[u8], width: u32, x: u32, y: u32) -> [f32; 3] {
	let index = ((y * width + x) * 4) as usize;
	std::array::from_fn(|c| image[index + c] as f32)
}

fn ball(model: &mut ModelBuilder, name: &str, color: [u8; 3], transparency: f32) {
	model.part(&PartSpec { name: name.into(), size: Vec3::splat(6.0), color, material: GLASS, shape: Some(0), transparency, cast_shadow: false, ..Default::default() });
}

/// Glass reflects the sky by its own Fresnel at EnvironmentSpecularScale 0 as at 1, a black Ball less of it than a white one,
/// and from Transparency 0.5 more of it at a lower Transparency, (1 - T); opaque Glass gives up some of the light SmoothPlastic
/// shows from a PointLight where it is seen at a grazing angle; its Reflectance's mirror image reads the same lit by Ambient
/// alone as on a face no light reaches; a black Glass MeshPart before a black wall shows nothing at vertex alpha 1 and 5 of 255
/// at 0, not the sky. Every view is held to the client's own 640 x 640 view of the same scene (studio-automation, level 21, two
/// takes each: automation/rules/rules-packs for the floors, rules-quad and rules-quad1 for the MeshPart, rules-rest for the
/// others, 2026-12-24): the floors, the mirror and the quad at the middle 10 x 10 pixels, the Balls at the mean of a ring 220
/// pixels from their middle. (The client lays Glass's pattern over a part at a random place each time it starts, and the first
/// two takes, read at one place on the Balls, were up to 3.4 apart there: the ring replaced that place after they were seen and
/// before the takes used here.)
#[test]
#[ignore = "known failing: 5 of 10 views differ: a black Ball at Transparency 0.5: [83.5, 83.5, 82.2], the client [85.8, 85.8, 84.6]; the same at EnvironmentSpecularScale 1: [83.5, 83.5, 82.2], the client [85.9, 85.9, 84.6]; the mirror under Ambient and under the sun: [178.0, 178.0, 176.0], the client [180.8, 180.8, 179.0] and [180.5, 180.5, 179.0]; the MeshPart at vertex alpha 0: [223.0, 223.0, 222.0], the client [5.0, 5.0, 5.0]"]
fn glass_reflects_tints_and_gives_up_light_as_a_client_draws_it() {
	const SIZE: u32 = 640;
	let bench = Bench::new("shading");
	// the mean level of the pixels `counts` picks by their place from the middle
	let mean = |image: &[u8], counts: fn(f32, f32) -> bool| -> [f32; 3] {
		let (mut sum, mut count) = ([0.0f32; 3], 0.0f32);
		for (x, y) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y))) {
			if counts(x as f32 - 319.5, y as f32 - 319.5) {
				let shown = pixel(image, SIZE, x, y);
				sum = std::array::from_fn(|channel| sum[channel] + shown[channel]);
				count += 1.0;
			}
		}
		sum.map(|sum| sum / count)
	};
	let middle = |image: &[u8]| mean(image, |x, y| x.abs() < 5.0 && y.abs() < 5.0);
	let ring = |image: &[u8]| mean(image, |x, y| (x.hypot(y) - 220.0).abs() <= 5.0);
	let mut apart = Vec::new();
	let mut hold = |view: String, shown: [f32; 3], client: [f32; 3]| {
		if shown.iter().zip(client).any(|(shown, client): (&f32, f32)| (shown - client).abs() > 2.0) {
			apart.push(format!("{view}: {shown:.1?}, the client {client:?}"));
		}
	};
	let wall = |model: &mut ModelBuilder| {
		model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, 6.0)), size: Vec3::new(30.0, 30.0, 1.0), color: [0, 0, 0], material: SMOOTH_PLASTIC, cast_shadow: false, ..Default::default() });
	};

	// a 6-stud Ball 30 studs off before a black wall, under a white sky
	for (gray, transparency, specular, client) in [
		(0, 0.5, 0.0, [85.8, 85.8, 84.6]),
		(0, 0.5, 1.0, [85.9, 85.9, 84.6]),
		(255, 0.5, 0.0, [135.1, 134.9, 133.6]),
		(255, 0.8, 0.0, [72.5, 72.4, 71.4]),
	] {
		let mut model = ModelBuilder::new("Ball");
		ball(&mut model, "Ball", [gray; 3], transparency);
		wall(&mut model);
		let scene = bench.scene(model, true, |env| (env.environment_specular_scale, env.clock_time) = (specular, 14.0));
		let image = bench.image(&scene, [0.0, 0.0, -30.0], [0.0; 3], 15.0, SIZE, SIZE, None);
		hold(format!("a Ball of gray {gray} at Transparency {transparency} and EnvironmentSpecularScale {specular}"), ring(&image), client);
	}

	// floors of opaque Glass and SmoothPlastic under a PointLight in the dark, seen low over the floor 10 studs past the light, away
	// from its mirror image
	for (name, material, client) in [("Glass", GLASS, [173.7, 173.4, 173.7]), ("SmoothPlastic", SMOOTH_PLASTIC, [231.2, 231.2, 231.2])] {
		let mut model = ModelBuilder::new("Floor");
		model.part(&PartSpec { name: "Floor".into(), size: Vec3::new(60.0, 1.0, 60.0), color: [255, 255, 255], material, cast_shadow: false, ..Default::default() });
		let lamp = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 13.5, 0.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
		model.child(lamp, InstanceBuilder::new("PointLight").with_property("Range", 60.0f32).with_property("Brightness", 1.5f32));
		let scene = bench.scene(model, false, |env| env.clock_time = 0.0);
		let image = bench.image(&scene, [-30.0, 5.0, 0.0], [10.0, 0.5, 0.0], 30.0, SIZE, SIZE, None);
		hold(format!("a {name} floor"), middle(&image), client);
	}

	// a black Glass cube at Reflectance 1 facing the camera, lit by Ambient alone or by a noon sun its face never sees
	for (light, ambient, sun, client) in [("Ambient", 0.7, 0.0, [180.8, 180.8, 179.0]), ("the sun", 0.0, 2.0, [180.5, 180.5, 179.0])] {
		let mut model = ModelBuilder::new("Mirror");
		model.part(&PartSpec { name: "Cube".into(), size: Vec3::splat(6.0), color: [0, 0, 0], material: GLASS, reflectance: 1.0, cast_shadow: false, ..Default::default() });
		let scene = bench.scene(model, true, |env| (env.ambient, env.brightness, env.clock_time) = (Vec3::splat(ambient), sun, 12.0));
		let image = bench.image(&scene, [0.0, 0.0, -30.0], [0.0; 3], 15.0, SIZE, SIZE, None);
		hold(format!("the mirror under {light}"), middle(&image), client);
	}

	// a black Glass quad before a black wall, its vertices at alpha 0 or 1
	for (alpha, client) in [(0, [5.0, 5.0, 5.0]), (255, [0.0, 0.0, 0.0])] {
		let mesh = bench.file(&format!("quad-{alpha}.mesh"), &super::vertex_colour_tests::quad_mesh([255, 255, 255, alpha]));
		let mut model = ModelBuilder::new("Quad");
		let part = model.part(&PartSpec { class: "MeshPart", name: "Quad".into(), size: Vec3::new(4.0, 4.0, 0.05), color: [0, 0, 0], material: GLASS, cast_shadow: false, ..Default::default() });
		model.set(part, "MeshContent", Content::from_uri(mesh.as_str()));
		model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.05));
		wall(&mut model);
		let scene = bench.scene(model, true, |env| (env.ambient, env.clock_time) = (Vec3::splat(0.7), 14.0));
		let image = bench.image(&scene, [0.0, 0.0, -20.0], [0.0; 3], 15.0, SIZE, SIZE, None);
		hold(format!("the quad at vertex alpha {alpha}"), middle(&image), client);
	}
	assert!(apart.is_empty(), "{}", apart.join("; "));
}

/// Glass at Reflectance 1 mirrors the sky blurred by its roughness: on a Ball under a sky white above and black all round, the
/// white face's edge spreads over several pixels. Before, the mirror was sharp and the edge one pixel wide.
#[test]
fn glass_mirrors_the_sky_blurred_by_its_roughness() {
	let bench = Bench::new("mirror-blur");
	let mut model = ModelBuilder::new("Ball");
	model.part(&PartSpec { name: "Ball".into(), size: Vec3::splat(6.0), color: [255, 255, 255], material: GLASS, shape: Some(0), reflectance: 1.0, cast_shadow: false, ..Default::default() });
	let mut scene = bench.scene(model, false, |_| {});
	// (Sky's faces as Roblox lists them: Bk, Dn, Ft, Lf, Rt, Up)
	scene.environment.sky.as_mut().unwrap().skybox[5] = bench.white.clone();
	let size = 256u32;
	let image = bench.image(&scene, [0.0, 0.0, -30.0], [0.0; 3], 15.0, size, size, None);
	let column: Vec<f32> = (0..size / 2).map(|y| pixel(&image, size, size / 2, y)[0]).collect();
	assert!(column.iter().any(|level| *level > 200.0), "the white face shows: {column:?}");
	let between = column.iter().filter(|level| (20.0..200.0).contains(*level)).count();
	assert!(between >= 6, "{between} pixels between the white face and the black ones: {column:?}");
}

/// Glass fades into Lighting's fog as any part does: past FogEnd a black Glass Ball reads as the fogged wall beside it, at its middle and
/// near its rim, above and below Transparency 0.5. Before, its tint and reflection stayed clear over the fogged wall behind it.
#[test]
fn glass_fades_into_the_fog() {
	let bench = Bench::new("fog");
	let size = 64u32;
	for transparency in [0.8, 0.3] {
		let mut model = ModelBuilder::new("Ball");
		ball(&mut model, "Ball", [0, 0, 0], transparency);
		model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, 6.0)), size: Vec3::new(30.0, 30.0, 1.0), color: [255, 255, 255], material: SMOOTH_PLASTIC, cast_shadow: false, ..Default::default() });
		let scene = bench.scene(model, true, |env| {
			env.ambient = Vec3::splat(0.7);
			(env.fog_start, env.fog_end, env.fog_color) = (0.0, 20.0, Vec3::new(0.6, 0.65, 0.7));
		});
		let image = bench.image(&scene, [0.0, 0.0, -30.0], [0.0; 3], 15.0, size, size, None);
		let wall = pixel(&image, size, size / 2 + 29, size / 2);
		assert!(wall[0] > 40.0, "the fog shows on the wall: {wall:?}");
		for x in [size / 2, size / 2 + 20] {
			let glass = pixel(&image, size, x, size / 2);
			assert!((0..3).all(|c| (glass[c] - wall[c]).abs() <= 2.0), "Transparency {transparency}, {x} px across: {glass:?} against the fogged wall's {wall:?}");
		}
	}
}

/// How far, in studs at the pane, a Glass pane turned by `turn` degrees moves the edge of a black and white wall behind it, seen from `distance`
/// studs off so that 8 studs at the pane fill the picture's 1,024 pixels.
fn pushed(bench: &Bench, turn: f32, transparency: f32, distance: f32) -> f32 {
	let size = 1024u32;
	let mut model = ModelBuilder::new("Pane");
	for (side, color) in [(-1.0f32, [0u8; 3]), (1.0, [255; 3])] {
		model.part(&PartSpec { name: "Half".into(), cframe: Affine3A::from_translation(Vec3::new(side * 20.0, 0.0, 6.0)), size: Vec3::new(40.0, 40.0, 0.5), color, material: SMOOTH_PLASTIC, cast_shadow: false, ..Default::default() });
	}
	model.part(&PartSpec { name: "Pane".into(), cframe: Affine3A::from_rotation_y(turn.to_radians()), size: Vec3::new(6.0, 6.0, 0.2), color: [255, 255, 255], material: GLASS, transparency, cast_shadow: false, ..Default::default() });
	let scene = bench.scene(model, false, |env| env.ambient = Vec3::splat(0.7));
	let image = bench.image(&scene, [0.0, 0.0, -distance], [0.0; 3], 2.0 * (4.0 / distance).atan().to_degrees(), size, size, None);
	let half = size / 8;
	let white = (size / 2 - half..size / 2 + half).filter(|x| pixel(&image, size, *x, size / 2)[0] > 90.0).count();
	(white as f32 - half as f32).abs() / (size / 8) as f32
}

/// Glass shows what lies 4.5 studs past it on the turned ray, so that a pane drawn equally large moves what is behind it by d / (d + 4.5) of a
/// share from d studs off: 1.36 times as far from 30 studs as from 8. Before, (30 / 8)^0.35 = 1.59 times.
#[test]
fn glass_pushes_what_is_behind_it_farther_from_afar() {
	let bench = Bench::new("push-depth");
	let (near, far) = (pushed(&bench, 30.0, 0.5, 8.0), pushed(&bench, 30.0, 0.5, 30.0));
	assert!((0.2..0.35).contains(&near), "the pane moves the edge from 8 studs: {near} studs");
	assert!((1.28..1.44).contains(&(far / near)), "from 30 studs {far} studs against {near} from 8");
}

/// Glass clears towards its silhouette: a pane turned 75 degrees moves what is behind it less than one turned 45. Before, more.
#[test]
fn glass_clears_towards_its_rim() {
	let bench = Bench::new("push-rim");
	let (turned, steep) = (pushed(&bench, 45.0, 0.8, 20.0), pushed(&bench, 75.0, 0.8, 20.0));
	assert!(steep > 0.1 && steep < 0.93 * turned, "turned 75 degrees {steep} studs, turned 45 {turned}");
}

/// What is close behind Glass moves less: a pane turned 30 degrees moves the edge of a black and white wall less the closer the wall, a wall
/// 2 studs behind it by the whole push. Before, as far at any distance.
#[test]
fn glass_pushes_what_is_close_behind_it_less() {
	let bench = Bench::new("push-gap");
	let size = 512u32;
	// the pane's middle stands at the origin; the wall, turned with it, `gap` studs behind its face; 64 px a stud
	let pushed = |gap: f32| {
		let turn = Affine3A::from_rotation_y(30f32.to_radians());
		let mut model = ModelBuilder::new("Pane");
		for (side, color) in [(-1.0f32, [0u8; 3]), (1.0, [255; 3])] {
			model.part(&PartSpec { name: "Half".into(), cframe: turn * Affine3A::from_translation(Vec3::new(side * 5.0, 0.0, gap + 0.15)), size: Vec3::new(10.0, 10.0, 0.1), color, material: SMOOTH_PLASTIC, cast_shadow: false, ..Default::default() });
		}
		model.part(&PartSpec { name: "Pane".into(), cframe: turn, size: Vec3::new(6.0, 6.0, 0.2), color: [255, 255, 255], material: GLASS, transparency: 0.5, cast_shadow: false, ..Default::default() });
		let scene = bench.scene(model, false, |env| env.ambient = Vec3::splat(0.7));
		let white = |quality: u32| {
			let image = bench.image(&scene, [0.0, 0.0, -20.0], [0.0; 3], 2.0 * (4.0f32 / 20.0).atan().to_degrees(), size, size, Some(quality));
			(size / 2 - 128..size / 2 + 128).filter(|x| pixel(&image, size, *x, size / 2)[0] > 90.0).count() as f32
		};
		// (below quality level 16 nothing moves: where the edge is without the push)
		(white(21) - white(15)).abs()
	};
	let (close, middle, far) = (pushed(0.1), pushed(0.5), pushed(2.0));
	assert!(far > 12.0, "a wall 2 studs behind is pushed: {far} px");
	assert!(close < 0.5 * far, "one 0.3 studs behind the pane's face less than half as far: {close} px against {far}");
	assert!(close < middle && middle < far, "and more the farther it stands: {close}, {middle}, {far} px");
}

/// What is close behind Glass shows once: a white ball at the middle of a Glass one, under a black sky, leaves no light past its own edge.
#[test]
fn what_is_close_behind_glass_leaves_no_ring() {
	let bench = Bench::new("ring");
	let size = 256u32;
	let mut model = ModelBuilder::new("Balls");
	model.part(&PartSpec { name: "White".into(), size: Vec3::splat(0.8), color: [255; 3], material: SMOOTH_PLASTIC, shape: Some(0), cast_shadow: false, ..Default::default() });
	model.part(&PartSpec { name: "Glass".into(), size: Vec3::splat(2.0), color: [255; 3], material: GLASS, shape: Some(0), transparency: 0.6, cast_shadow: false, ..Default::default() });
	let scene = bench.scene(model, false, |env| env.ambient = Vec3::splat(0.7));
	let image = bench.image(&scene, [0.0, 0.0, -8.0], [0.0; 3], 18.0, size, size, None);
	let light = |x: u32, y: u32| pixel(&image, size, x, y)[0];
	let edge = (size / 2..size).find(|x| light(*x, size / 2) < 20.0).expect("the ball has an edge") - size / 2;
	assert!((40..75).contains(&edge), "the white ball shows through the Glass, {edge} px to its edge");
	let middle = size as f32 / 2.0 - 0.5;
	let past = (0..size * size).filter(|at| light(at % size, at / size) > 20.0 && Vec2::new((at % size) as f32 - middle, (at / size) as f32 - middle).length() > edge as f32 + 3.0).count();
	assert!(past < 60, "{past} lit pixels past the ball's edge at {edge} px");
}

/// What Glass shows behind it moves off the view's axis (a pane facing the camera 10 studs aside moves the
/// stripes behind it, where before nothing moved), and nothing moves below graphics quality level 16 (a Ball
/// over stripes shows them as they are beside it). The client under a black sky (views pane-aside-10, ball-stripes-l21,
/// ball-stripes-l15): the largest change 164-166 of 255 through the off-axis pane, 182 through the Ball at level 21,
/// 3 at level 15.
#[test]
fn glass_moves_what_is_behind_it_off_axis_and_only_from_quality_16() {
	let bench = Bench::new("refraction");
	let (width, height) = (512u32, 348u32);
	// vertical stripes 2 studs wide, 4 studs behind the glass, black and white SmoothPlastic under Ambient alone
	let stripes = |model: &mut ModelBuilder, x: f32| {
		for index in -12..=12 {
			let color = if index % 2 == 0 { [255u8; 3] } else { [0; 3] };
			model.part(&PartSpec { name: format!("Stripe{index}"), cframe: Affine3A::from_translation(Vec3::new(x + index as f32 * 2.0, 0.0, 4.0)), size: Vec3::new(2.0, 40.0, 0.5), color, material: SMOOTH_PLASTIC, cast_shadow: false, ..Default::default() });
		}
	};
	// the largest change along a row through the glass against the row through the stripes alone, over columns x0..x1
	let moved = |image: &[u8], y_glass: u32, y_bare: u32, x0: u32, x1: u32| (x0..x1).map(|x| (pixel(image, width, x, y_glass)[0] - pixel(image, width, x, y_bare)[0]).abs()).fold(0.0f32, f32::max);
	let camera = |aside: f32| ([aside, 0.0, -30.0], [aside, 0.0, 0.0]);

	// a 3 x 3 pane at Transparency 0.7 facing the camera, 10 studs off the view's axis
	let mut model = ModelBuilder::new("Pane");
	stripes(&mut model, 0.0);
	model.part(&PartSpec { name: "Pane".into(), size: Vec3::new(3.0, 3.0, 0.2), color: [255, 255, 255], material: GLASS, transparency: 0.7, cast_shadow: false, ..Default::default() });
	let scene = bench.scene(model, false, |env| env.ambient = Vec3::splat(0.7));
	let (eye, target) = camera(10.0);
	let image = bench.image(&scene, eye, target, 40.0, width, height, None);
	// the pane spans 48 px round 160 px from the middle (either side is looked at); its rows through the
	// middle against rows above it
	let side = |middle: u32| moved(&image, height / 2, height / 2 - 40, middle - 18, middle + 18);
	let off_axis = side(256 + 160).max(side(256 - 160));
	assert!(off_axis > 60.0, "the stripes behind an off-axis pane move: the largest change {off_axis}, the client 164-166");

	// a 6-stud Ball at Transparency 0.7 on the view's axis at quality levels 15 and 21
	let mut model = ModelBuilder::new("Ball");
	stripes(&mut model, 0.0);
	ball(&mut model, "Ball", [255, 255, 255], 0.7);
	let scene = bench.scene(model, false, |env| env.ambient = Vec3::splat(0.7));
	let (eye, target) = camera(0.0);
	let low = bench.image(&scene, eye, target, 40.0, width, height, Some(15));
	let top = bench.image(&scene, eye, target, 40.0, width, height, Some(21));
	// the Ball is 96 px across: the middle half of its row against the row 70 px above it
	let still = moved(&low, height / 2, height / 2 - 70, 256 - 24, 256 + 24);
	let bent = moved(&top, height / 2, height / 2 - 70, 256 - 24, 256 + 24);
	assert!(still < 30.0, "below level 16 the Ball shows the stripes as they are: the largest change {still}, the client 3");
	assert!(bent > 60.0, "from level 16 it bends them: the largest change {bent}, the client 182");
}

/// A 4 x 4 stud MeshPart facing the camera at `z`.
fn sheet(name: &str, z: f32, material: u32, color: [u8; 3], transparency: f32) -> PartSpec {
	PartSpec { class: "MeshPart", name: name.into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, z)), size: Vec3::new(4.0, 4.0, 0.05), color, material, transparency, cast_shadow: false, ..Default::default() }
}

/// Give the quad one vertex colour and optionally an empty SurfaceAppearance.
fn add_sheet(bench: &Bench, model: &mut ModelBuilder, spec: &PartSpec, vertex: [u8; 4], appearance: bool) {
	let mesh = bench.file(&format!("sheet-{vertex:?}.mesh").replace([' ', ',', '[', ']'], "-"), &super::vertex_colour_tests::quad_mesh(vertex));
	let part = model.part(spec);
	model.set(part, "MeshContent", Content::from_uri(mesh.as_str()));
	model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.05));
	if appearance {
		model.child(part, InstanceBuilder::new("SurfaceAppearance"));
	}
}

/// The middle of what `build` makes before a red wall, seen head-on under flat Ambient.
fn before_a_wall(bench: &Bench, build: impl FnOnce(&mut ModelBuilder)) -> [f32; 3] {
	let mut model = ModelBuilder::new("Sheets");
	build(&mut model);
	model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, 6.0)), size: Vec3::new(30.0, 30.0, 1.0), color: [200, 60, 40], material: SMOOTH_PLASTIC, cast_shadow: false, ..Default::default() });
	let scene = bench.scene(model, true, |env| env.ambient = Vec3::splat(0.7));
	pixel(&bench.image(&scene, [0.0, 0.0, -20.0], [0.0; 3], 15.0, 64, 64, None), 64, 32, 32)
}

/// Under a SurfaceAppearance, an empty one too, Glass fades as SmoothPlastic does, by its Transparency and its mesh's vertex
/// alpha. Before, it kept Glass's look: at Transparency 0.3 a dark tint of the wall, and the sky where the vertex alpha was low.
#[test]
fn glass_under_a_surface_appearance_fades_as_plastic_does() {
	let bench = Bench::new("appearance");
	for transparency in [0.05, 0.3, 0.7] {
		for alpha in [255, 128] {
			let drawn = |material: u32, appearance: bool| {
				before_a_wall(&bench, |model| add_sheet(&bench, model, &sheet("Sheet", 0.0, material, [170, 220, 150], transparency), [255, 255, 255, alpha], appearance))
			};
			let (glass, plastic) = (drawn(GLASS, true), drawn(SMOOTH_PLASTIC, true));
			assert!((0..3).all(|c| (glass[c] - plastic[c]).abs() <= 1.0), "Transparency {transparency}, vertex alpha {alpha}: Glass {glass:?}, SmoothPlastic {plastic:?}");
			let bare = drawn(GLASS, false);
			assert!((0..3).any(|c| (bare[c] - plastic[c]).abs() > 10.0), "Glass without an appearance keeps its own look: {bare:?} against {plastic:?}");
		}
	}
}

/// See-through Glass under a SurfaceAppearance draws before the other see-through parts and hides none of them: a half-transparent
/// sheet behind it shows over it exactly as one in front does. SmoothPlastic under the same appearance draws in its turn.
#[test]
fn glass_under_a_surface_appearance_draws_before_what_else_is_see_through() {
	let bench = Bench::new("appearance-order");
	let pair = |material: u32, other_material: u32, other: f32, appearance: bool| {
		before_a_wall(&bench, |model| {
			add_sheet(&bench, model, &sheet("Sheet", 0.0, material, [170, 220, 150], 0.3), [255; 4], true);
			add_sheet(&bench, model, &sheet("Other", other, other_material, [60, 90, 230], 0.5), [255; 4], appearance);
		})
	};
	let drawn = |material: u32, other_material: u32, other: f32| pair(material, other_material, other, false);
	// among themselves the nearer draws first: the blue sheet shows over the green one from behind, under it from in front
	let (behind, before) = (pair(GLASS, GLASS, 2.0, true), pair(GLASS, GLASS, -2.0, true));
	assert!(behind[0] + 10.0 < before[0] && behind[1] + 10.0 < before[1], "a blue one behind {behind:?}, in front {before:?}");
	for other in [SMOOTH_PLASTIC, GLASS] {
		let (behind, before) = (drawn(GLASS, other, 2.0), drawn(GLASS, other, -2.0));
		assert!((0..3).all(|c| (behind[c] - before[c]).abs() <= 1.0), "a sheet of material {other} behind {behind:?}, in front {before:?}");
	}
	let (behind, before) = (drawn(SMOOTH_PLASTIC, SMOOTH_PLASTIC, 2.0), drawn(SMOOTH_PLASTIC, SMOOTH_PLASTIC, -2.0));
	assert!((0..3).any(|c| (behind[c] - before[c]).abs() > 10.0), "SmoothPlastic sorts with the sheet: behind {behind:?}, in front {before:?}");
}

/// A Glass MeshPart's vertex alpha a scales its opacity: at Transparency T it draws as at 1 - (1 - T) a, at alpha 0 not at all.
#[test]
fn glass_fades_by_its_vertex_alpha() {
	let bench = Bench::new("vertex-alpha");
	let drawn = |transparency: f32, alpha: u8| {
		before_a_wall(&bench, |model| add_sheet(&bench, model, &sheet("Sheet", 0.0, GLASS, [170, 220, 150], transparency), [255, 255, 255, alpha], false))
	};
	let wall = before_a_wall(&bench, |_| {});
	for transparency in [0.05, 0.3, 0.7] {
		let clear = drawn(transparency, 0);
		assert!((0..3).all(|c| (clear[c] - wall[c]).abs() <= 1.0), "Transparency {transparency}, alpha 0: {clear:?} against the wall's {wall:?}");
		for alpha in [64u8, 128, 230] {
			let (faded, as_clear) = (drawn(transparency, alpha), drawn(1.0 - (1.0 - transparency) * alpha as f32 / 255.0, 255));
			assert!((0..3).all(|c| (faded[c] - as_clear[c]).abs() <= 1.0), "Transparency {transparency}, alpha {alpha}: {faded:?} against {as_clear:?}");
		}
	}
	// at Transparency 0 it has only its own last picture behind it, and a coloured one goes dark
	let settled = drawn(0.0, 100);
	assert!(settled.iter().all(|level| *level < 60.0), "Transparency 0, alpha 100: {settled:?}");
}

/// A Glass MeshPart's vertex colours tint what shows through it, as stored. Before, they tinted its own light alone.
#[test]
fn glass_tints_by_its_vertex_colours() {
	let bench = Bench::new("vertex-tint");
	let drawn = |vertex: [u8; 4]| {
		before_a_wall(&bench, |model| add_sheet(&bench, model, &sheet("Sheet", 0.0, GLASS, [255, 255, 255], 0.5), vertex, false))
	};
	let (white, red) = (drawn([255; 4]), drawn([255, 128, 0, 255]));
	assert!((red[0] - white[0]).abs() <= 1.0, "the full channel passes: {red:?} against {white:?}");
	assert!(red[1] < 0.9 * white[1] && red[1] > 5.0, "the half one dims: {red:?} against {white:?}");
	assert!(red[2] < 0.5 * white[2], "the empty one stops: {red:?} against {white:?}");
}
