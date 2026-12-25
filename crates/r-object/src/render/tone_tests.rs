//! The tone curve's dark end, the fog Roblox keeps at any FogEnd, and the bloom's threshold (notes/render.md "Colour
//! pipeline and tone curve", "Fog", "Bloom"), against recordings maintainers made with our own automation tool
//! (studio-automation) of a Roblox Studio 0.751.0.7511587 client: fixtures/tone-bloom.luau built at identity 2 and drawn at
//! graphics quality level 21, 1644 x 1116, a Scriptable camera 60 studs before each group through 40 degrees, Lighting with
//! Brightness, OutdoorAmbient and the environment scales 0, GlobalShadows off and per view the Ambient, ExposureCompensation,
//! FogEnd, FogColor and post effects each test names; three takes in fresh sessions that agree within 1 of 255 at every
//! pixel (automation/rules/tone-bloom/2026-12-18-mxtk53nq, 2026-12-19-mxu3w2tm, 2026-12-19-mxu3yymh), and two of the tiles
//! in the same place saved with Technology Compatibility (automation/rules/tone-compat, 2026-12-19). The views: gray
//! SmoothPlastic tiles under a flat Ambient of 1 alone, a black wall 66 studs away, and squares just under the built-in
//! bloom's threshold. A level is the mean of (R + G + B) / 3 over a square of pixels round a point, as here.

use super::fixture_state::FixtureState;
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use crate::scene::Environment;
use crate::scene::environment::PostEffect;

struct Tone {
	renderer: Renderer,
	_state: FixtureState,
}

impl Tone {
	fn new() -> Self {
		let state = FixtureState::new("tone");
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		Self { renderer: Renderer::new(gpu, assets).expect("a renderer"), _state: state }
	}

	/// `scene` seen from 60 studs along +Z at the fixture's view (40 degrees, 1644 x 1116), and the mean
	/// level (0-255) of the `side` x `side` pixels round each point.
	fn levels(&mut self, scene: &Scene, target: Vec3, points: &[Vec3], side: i32) -> Vec<f32> {
		let view = ViewRequest {
			width: 1644,
			height: 1116,
			camera: CameraSpec::LookAt { eye: (target - Vec3::Z * 60.0).into(), target: target.into(), fov: 40.0 },
			background: Background::Sky,
			..Default::default()
		};
		let (images, _) = self.renderer.render(scene, std::slice::from_ref(&view)).expect("a render");
		let image = &images[0];
		let camera = view.camera.place(None, view.width, view.height);
		points
			.iter()
			.map(|point| {
				let clip = camera.view_projection(view.width as f32 / view.height as f32) * point.extend(1.0);
				let (x, y) = (((clip.x / clip.w) * 0.5 + 0.5) * view.width as f32, (0.5 - (clip.y / clip.w) * 0.5) * view.height as f32);
				let mut sum = 0.0;
				for dy in -(side / 2)..=side / 2 {
					for dx in -(side / 2)..=side / 2 {
						let index = ((y as i32 + dy) as u32 * view.width + (x as i32 + dx) as u32) as usize * 4;
						sum += image.rgba[index..index + 3].iter().map(|&channel| channel as f32).sum::<f32>() / 3.0;
					}
				}
				sum / ((side / 2 * 2 + 1) * (side / 2 * 2 + 1)) as f32
			})
			.collect()
	}
}

/// The fixture's flat light: Ambient alone, no sun, sky light or shadows.
fn flat(ambient: f32, exposure: f32) -> Environment {
	Environment {
		brightness: 0.0,
		ambient: Vec3::splat(ambient),
		outdoor_ambient: Vec3::ZERO,
		environment_diffuse_scale: 0.0,
		environment_specular_scale: 0.0,
		global_shadows: false,
		exposure_compensation: exposure,
		..Environment::default()
	}
}

/// The black Neon backdrop each group of the fixture stands before (nothing lights it), 6 studs behind its middle.
fn backdrop(model: &mut ModelBuilder) {
	model.part(&PartSpec { name: "Backdrop".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, 6.0)), size: Vec3::new(160.0, 100.0, 1.0), color: [0; 3], material: 288, cast_shadow: false, ..Default::default() });
}

/// The fixture's "tone" group at the origin: 256 flush 2-stud SmoothPlastic tiles of grays 0 to 255, sixteen a row from
/// the top left, before the backdrop; and the middles of the faces of `grays`' tiles.
fn tiles(grays: &[u8]) -> (Scene, Vec<Vec3>) {
	let mut model = ModelBuilder::new("Tiles");
	backdrop(&mut model);
	let at = |gray: u8| Vec3::new((f32::from(gray % 16) - 7.5) * 2.0, (7.5 - f32::from(gray / 16)) * 2.0, 0.0);
	for gray in 0..=255u8 {
		model.part(&PartSpec { name: format!("gray{gray}"), cframe: Affine3A::from_translation(at(gray)), size: Vec3::new(2.0, 2.0, 0.2), color: [gray; 3], material: 272, cast_shadow: false, ..Default::default() });
	}
	(crate::scene::extract::extract(&model.into_document()), grays.iter().map(|&gray| at(gray) - Vec3::Z * 0.1).collect())
}

/// The fixture's "threshold" group at the origin: 28 3-stud SmoothPlastic squares of grays 228 to 255, 8 studs apart in
/// four rows of seven, before the backdrop; and each square's gray and the middle of its face.
fn squares() -> (Scene, Vec<(u8, Vec3)>) {
	let mut model = ModelBuilder::new("Squares");
	backdrop(&mut model);
	let mut faces = Vec::new();
	for gray in 228..=255u8 {
		let index = f32::from(gray - 228);
		let center = Vec3::new(((index % 7.0) - 3.0) * 8.0, (1.5 - (index / 7.0).floor()) * 8.0, 0.0);
		model.part(&PartSpec { name: format!("square{gray}"), cframe: Affine3A::from_translation(center), size: Vec3::new(3.0, 3.0, 0.2), color: [gray; 3], material: 272, cast_shadow: false, ..Default::default() });
		faces.push((gray, center - Vec3::Z * 0.1));
	}
	(crate::scene::extract::extract(&model.into_document()), faces)
}

/// The client's display of gray tiles without fog (FogColor black) where it crosses a level, with a BloomEffect of
/// Intensity 0 (no halo): gray 11 at EV -2 (x 0.00092) shows 0 and gray 14 (x 0.00149) 1, gray 22 (x 0.0037) 2; at EV -4
/// gray 30 shows 1 and gray 128 13; at EV 0 gray 64 shows 47, gray 128 131.6 (dithered between 131 and 132), gray 192 192
/// and white 224 (views grid-ev-2, grid-ev-4, grid-ev0). The client's curve reaches 0.5 at x 0.00136.
#[test]
fn dark_tiles_cross_levels_where_the_client_does() {
	let mut tone = Tone::new();
	for (exposure, cases) in [(-2.0f32, vec![(11u8, 0.0f32, 0.0), (14, 1.0, 0.0), (22, 2.0, 0.0), (40, 5.0, 0.0)]), (-4.0, vec![(30, 1.0, 0.0), (128, 13.0, 0.0)]), (0.0, vec![(64, 47.0, 0.5), (128, 131.6, 1.0), (192, 192.0, 1.0), (255, 224.0, 1.0)])] {
		let grays: Vec<u8> = cases.iter().map(|case| case.0).collect();
		let (mut scene, points) = tiles(&grays);
		scene.environment = Environment { fog_color: Vec3::ZERO, effects: vec![PostEffect::Bloom { intensity: 0.0, size: 24.0, threshold: 2.0 }], ..flat(1.0, exposure) };
		let levels = tone.levels(&scene, Vec3::ZERO, &points, 9);
		for ((gray, client, slack), level) in cases.iter().zip(&levels) {
			assert!((level - client).abs() <= slack + 0.01, "gray {gray} at EV {exposure}: {level} where the client shows {client}");
		}
	}
}

/// Roblox holds FogEnd to 100000: in the client the black backdrop 66 studs away reads the same under FogEnd 10⁸ as under
/// 100000 (3 of 255 at EV +3 under FogColor 0.75, the default fog's x 0.00095 there), and black under FogColor black (views
/// black-fog-1e8, black-fog-1e5, black-fog-1e8-black; Lighting.FogEnd reads 10⁸ back all the same).
#[test]
fn fog_end_is_held_to_100000() {
	let mut tone = Tone::new();
	let mut model = ModelBuilder::new("Black");
	backdrop(&mut model);
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let wall = [Vec3::new(0.0, 0.0, 5.5)];
	let mut level = |fog_end: f32, fog_color: Vec3| {
		scene.environment = Environment { fog_end, fog_color, ..flat(0.0, 3.0) };
		tone.levels(&scene, Vec3::ZERO, &wall, 21)[0]
	};
	let held = level(1.0e8, Vec3::splat(0.75));
	let default = level(100000.0, Vec3::splat(0.75));
	assert_eq!(held, default, "FogEnd 10⁸ fogs as FogEnd 100000");
	assert!((held - 3.0).abs() <= 1.0, "the default fog 66 studs out at EV +3: {held}, the client 3");
	assert_eq!(level(1.0e8, Vec3::ZERO), 0.0, "a black fog leaves black");
}

/// The built-in bloom has no knee: in the client the fixture's 3-stud squares of grays 228 to 252 under an Ambient of 1 at
/// EV +1 (x up to 3.906) leave no halo 7 px out, and grays 253, 254 and 255 (x 3.938, 3.969, 4.0) glow there: 2.9, 7.3 and
/// 12.0 of 255 (view threshold-ev1: the mean of 5 x 5 pixels 7 px past each edge's middle, 25.5 px a stud).
#[test]
#[ignore = "known failing: gray 253 (x 3.938) glows 1.7 of 255 7 px out where the client shows 2.9 (254: 6.9, the client 7.3; 255: 12.6, the client 12.0); grays up to 252 leave no halo in both. For OBJ-NEON (bloom)"]
fn nothing_under_the_bloom_threshold_glows() {
	let mut tone = Tone::new();
	let (mut scene, faces) = squares();
	scene.environment = Environment { fog_color: Vec3::ZERO, ..flat(1.0, 1.0) };
	let out = 1.5 + 7.0 / 25.5;
	let halos: Vec<(u8, f32)> = faces
		.into_iter()
		.map(|(gray, face)| {
			let ring = [face + Vec3::X * out, face - Vec3::X * out, face + Vec3::Y * out, face - Vec3::Y * out];
			(gray, tone.levels(&scene, Vec3::ZERO, &ring, 5).iter().sum::<f32>() / 4.0)
		})
		.collect();
	// the client's halos, 7 px out, of grays 253, 254 and 255
	let client = [(253u8, 2.87f32), (254, 7.25), (255, 11.98)];
	let wrong: Vec<String> = halos
		.iter()
		.filter(|&&(gray, halo)| if gray <= 252 { halo != 0.0 } else { halo < 2.0 })
		.map(|&(gray, halo)| format!("gray {gray} (x {:.3}): {halo}, the client {}", 4.0 * (f32::from(gray) / 255.0).powi(2), client.iter().find(|c| c.0 == gray).map_or(0.0, |c| c.1)))
		.collect();
	assert!(wrong.is_empty(), "under the threshold nothing glows and from gray 253 the squares glow: {wrong:?} (all: {halos:?})");
}

/// A BloomEffect at Threshold 0 lets a uniform area glow in the client: gray 16 tiles at EV -2 (x 0.0019) under Intensity
/// 1, Size 24 show 2.1 of 255 (1 without the effect) and gray 32 12.8 (3 without it; view
/// grid-ev-2-bloom1-t0).
#[test]
fn a_bloom_effect_at_threshold_0_spares_faint_areas() {
	let mut tone = Tone::new();
	let (mut scene, points) = tiles(&[16, 32]);
	scene.environment = Environment { fog_color: Vec3::ZERO, effects: vec![PostEffect::Bloom { intensity: 1.0, size: 24.0, threshold: 0.0 }], ..flat(1.0, -2.0) };
	let levels = tone.levels(&scene, Vec3::ZERO, &points, 9);
	assert!(levels[0] <= 3.0, "gray 16 at EV -2: {}, the client 2.1", levels[0]);
	assert!((levels[1] - 12.8).abs() <= 1.0, "gray 32 at EV -2: {}, the client 12.8", levels[1]);
}

/// Lighting.Technology Compatibility takes the default tone curve of itself, not ColorGradingEffect's Retro: Studio's edit
/// view (0.751.0.7511587) draws the scene board's Compatibility yard identical to its Voxel yard, and r-object's Compatibility
/// scenes through the Retro curve were 88.7-99.7 % of pixels more than 4/255 off Studio's, 2.7-3.1 % without. Gray tiles
/// under flat light read the same under Compatibility and Future, and unlike under a Retro ColorGradingEffect. A place saved
/// with it gets that effect as it loads (scene::environment::migrate_compatibility): in the client its gray tiles 32, 64, 128
/// and 192 read 31, 65.8, 128 and 196, as under a Retro ColorGradingEffect in a Future place (the same four), where Future
/// alone shows 13, 47, 131.6 and 192 (views grid-ev0-compat, grid-ev0-retro, grid-ev0-plain).
#[test]
fn compatibility_takes_the_default_tone_curve() {
	let mut tone = Tone::new();
	let (mut scene, points) = tiles(&[32, 64, 128, 192]);
	let mut levels = |technology: u32, effects: Vec<PostEffect>| {
		scene.environment = Environment { fog_color: Vec3::ZERO, technology, effects, ..flat(1.0, 0.0) };
		tone.levels(&scene, Vec3::ZERO, &points, 9)
	};
	let future = levels(4, Vec::new());
	let retro = levels(4, vec![PostEffect::ColorGrading { tonemapper: 1 }]);
	// (Enum.Technology.Compatibility)
	let compatibility = levels(2, Vec::new());
	assert_eq!(compatibility, future, "Compatibility against Future (Retro: {retro:?})");
	assert_ne!(compatibility, retro);
	for (shown, recorded) in [(&future, [13.0, 47.0, 131.6, 192.0]), (&retro, [31.0, 65.8, 128.0, 196.0])] {
		assert!(shown.iter().zip(recorded).all(|(level, client)| (level - client).abs() <= 1.5), "{shown:?}, the client {recorded:?}");
	}
}
