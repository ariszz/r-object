//! What Roblox's documentation states about ParticleEmitters, Fire, Smoke, Sparkles, Explosions and ForceFields, one test per statement:
//! each quotes the sentence its expected values follow from. The pages are those of create.roblox.com/docs, from
//! github.com/Roblox/creator-docs at 998990ac.

use glam::{Affine3A, Quat, Vec3};
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Color3, Content, ContentId, Enum, NumberRange, Vector2, Vector3};

use super::camera::{Camera, CameraSpec};
use super::documented_tests::{SIDE, Studio, daylight, lit, turned_clockwise};
use super::particles::{Particle, ParticleVertex, quads, simulate};
use super::recorded_scenes::Shot;
use super::vfx_docs_tests::{at, colors, constant, dark, numbers, play, rgb, tint};
use crate::scene::build::{ModelBuilder, PartSpec, cframe};
use crate::scene::extract::extract;
use crate::scene::playback::{Action, Emit, Motion, MotionKey, Playback};
use crate::scene::{ParticleEmitter, Scene};

fn jet() -> InstanceBuilder {
	InstanceBuilder::new("ParticleEmitter").with_name("Jet")
}

fn both(value: f32) -> NumberRange {
	NumberRange::new(value, value)
}

/// A model with an invisible part "Holder" of `size` at `frame` and the emitter on it; without a size on its attachment "Mouth".
fn held(frame: Affine3A, size: Option<Vec3>, builder: InstanceBuilder) -> ModelBuilder {
	let mut model = ModelBuilder::new("Docs");
	let holder = model.part(&PartSpec { name: "Holder".into(), cframe: frame, size: size.unwrap_or(Vec3::ONE), transparency: 1.0, ..Default::default() });
	let parent = if size.is_some() { holder } else { model.child(holder, InstanceBuilder::new("Attachment").with_name("Mouth")) };
	model.child(parent, builder);
	model
}

fn emitter(size: Option<Vec3>, builder: InstanceBuilder) -> ParticleEmitter {
	extract(&held(Affine3A::IDENTITY, size, builder).into_document()).particles.remove(0)
}

/// `count` particles that left `emitter` at once, `age` seconds ago.
fn burst(mut emitter: ParticleEmitter, age: f32, count: u32) -> Vec<Particle> {
	(emitter.bursts, emitter.enabled) = (vec![(age, count)], false);
	simulate(&emitter)
}

/// The one particle of an emitter on an attachment, 2 seconds into a life of 4.
fn half_way(builder: InstanceBuilder) -> Particle {
	burst(emitter(None, builder.with_property("Lifetime", both(4.0))), 2.0, 1)[0]
}

fn on_jet(at: f32) -> Action {
	Action { at, target: "Docs.Holder.Mouth.Jet".into(), ..Default::default() }
}

/// The emitter on an attachment of a part moving along X at `speed`, at `time` of a playback with `actions`.
fn played(builder: InstanceBuilder, speed: f32, actions: Vec<Action>, time: f32) -> Vec<Particle> {
	let key = |at: f32| MotionKey { at, cframe: vec![at * speed, 0.0, 0.0], easing: Some("Linear".into()), ..Default::default() };
	let motion = if speed == 0.0 { Vec::new() } else { vec![Motion { target: "Docs.Holder".into(), keys: vec![key(0.0), key(10.0)], ..Default::default() }] };
	let mut document = held(Affine3A::IDENTITY, None, builder).into_document();
	simulate(&play(&mut document, Playback { time, motion, actions, ..Default::default() }).particles[0])
}

fn seen_from(eye: Vec3, target: Vec3) -> Camera {
	CameraSpec::LookAt { eye: eye.into(), target: target.into(), fov: 70.0 }.place(None, 512, 512)
}

/// The corners of each particle's quad: top left, bottom left, bottom right, top left, bottom right, top right.
fn drawn(emitter: &ParticleEmitter, particles: &[Particle], camera: &Camera) -> Vec<[ParticleVertex; 6]> {
	let mut vertices = Vec::new();
	quads(emitter, particles, camera, 1.0, None, &mut vertices);
	vertices.chunks_exact(6).map(|quad| quad.try_into().expect("a quad")).collect()
}

/// A quad's right and up edges.
fn edges(quad: &[ParticleVertex; 6]) -> (Vec3, Vec3) {
	let [top_left, bottom_left, top_right] = [0, 1, 5].map(|index| Vec3::from(quad[index].position));
	(top_right - top_left, top_left - bottom_left)
}

/// The scene with one particle, half a second into a life of 1, at the picture's middle.
fn one(builder: InstanceBuilder, light: impl FnOnce(&mut crate::scene::Environment)) -> Scene {
	let mut scene = lit(held(Affine3A::IDENTITY, None, builder.with_property("Rate", 0.0f32).with_property("Speed", both(0.0)).with_property("Lifetime", both(1.0))), light);
	scene.particles[0].bursts = vec![(0.5, 1)];
	scene
}

/// The middle of a particle's picture and, beside it, its background.
fn shown(studio: &Studio, builder: InstanceBuilder, background: f32, light: impl FnOnce(&mut crate::scene::Environment)) -> ([i32; 3], [i32; 3]) {
	let picture = studio.picture(&one(builder, light), background);
	(rgb(&picture, 48, 48), rgb(&picture, 48, 4))
}

/// A white particle tinted `color` at a LightEmission over a background, unlit.
fn blended(studio: &Studio, texture: &ContentId, color: Vec3, emission: f32, background: f32) -> ([i32; 3], [i32; 3]) {
	shown(studio, jet().with_property("Texture", texture.clone()).with_property("Color", tint(color)).with_property("LightEmission", emission).with_property("LightInfluence", 0.0f32), background, dark)
}

/// A picture of an unlit white particle 2 seconds into a life of 4.
fn picture_half_way(studio: &Studio, builder: InstanceBuilder, background: f32) -> Vec<u8> {
	let white = studio.flat("white", [255; 4]);
	let builder = builder.with_property("Texture", white).with_property("LightInfluence", 0.0f32).with_property("Rate", 0.0f32).with_property("Speed", both(0.0)).with_property("Lifetime", both(4.0));
	let mut scene = lit(held(Affine3A::IDENTITY, None, builder), dark);
	scene.particles[0].bursts = vec![(2.0, 1)];
	studio.picture(&scene, background)
}

/// Its middle.
fn seen_half_way(studio: &Studio, builder: InstanceBuilder, background: f32) -> [i32; 3] {
	rgb(&picture_half_way(studio, builder, background), 48, 48)
}

/// Whether two colours of a picture are the same within a level a channel.
fn alike(a: [i32; 3], b: [i32; 3]) -> bool {
	a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1)
}

// How particles look

/// ParticleEmitter.Brightness: "Scales the light emitted from the emitter when LightInfluence is 0."
#[test]
fn brightness_scales_a_particles_light() {
	let studio = Studio::new("particle-brightness");
	let white = studio.flat("white", [255; 4]);
	let of = |brightness: f32| shown(&studio, jet().with_property("Texture", white.clone()).with_property("Color", tint(Vec3::splat(0.3))).with_property("LightInfluence", 0.0f32).with_property("Brightness", brightness), 0.0, dark).0[0];
	let seen = [0.0, 0.5, 1.0, 3.0].map(of);
	assert!(seen[0] == 0 && seen.windows(2).all(|pair| pair[1] > pair[0] + 5), "{seen:?}");
}

/// ParticleEmitter.Color: "Determines the color of all active particles over their individual lifetimes.": two particles of one emitter each
/// have the colour of their own age.
#[test]
fn color_follows_each_particles_own_age() {
	let mut emitter = emitter(None, jet().with_property("Rate", 0.0f32).with_property("Lifetime", both(4.0)).with_property("Color", colors(&[(0.0, Vec3::X), (1.0, Vec3::Z)])));
	emitter.bursts = vec![(3.0, 1), (1.0, 1)];
	let particles = simulate(&emitter);
	assert!(particles[0].color.distance(Vec3::new(0.25, 0.0, 0.75)) < 1e-3 && particles[1].color.distance(Vec3::new(0.75, 0.0, 0.25)) < 1e-3, "{} and {}", particles[0].color, particles[1].color);
}

/// ParticleEmitter.Color: "For example, if a particle spawned 2 seconds ago and has a 4 second lifetime, the color will be whatever is 50% of the way through the
/// ColorSequence."
#[test]
fn a_particle_half_way_has_the_color_half_way() {
	let particle = half_way(jet().with_property("Color", colors(&[(0.0, Vec3::X), (1.0, Vec3::new(0.0, 1.0, 0.5))])));
	assert!(particle.color.distance(Vec3::new(0.5, 0.5, 0.25)) < 1e-3, "{}", particle.color);
	// and it is drawn as one of that colour all its life
	let studio = Studio::new("particle-color-half");
	let of = |color| seen_half_way(&studio, jet().with_property("Color", color), 0.0);
	let (ramp, middle) = (of(colors(&[(0.0, Vec3::X), (1.0, Vec3::new(0.0, 1.0, 0.5))])), of(tint(Vec3::new(0.5, 0.5, 0.25))));
	assert!(alike(ramp, middle) && middle[0] > 20 && middle[1] > 20, "{ramp:?} where the middle colour is {middle:?}");
	assert!(!alike(ramp, of(tint(Vec3::X))) && !alike(ramp, of(tint(Vec3::new(0.0, 1.0, 0.5)))), "neither end's: {ramp:?}");
}

/// "If an emitter has a LightEmission value that's greater than 0, darker colors make particles appear more transparent."
#[test]
fn dark_particles_are_more_transparent_with_light_emission() {
	let studio = Studio::new("particle-dark");
	let white = studio.flat("white", [255; 4]);
	let hides = |color: f32, emission: f32| {
		// what of a brighter background's light a particle keeps from showing
		let (over_dark, over_light) = (blended(&studio, &white, Vec3::splat(color), emission, 0.1), blended(&studio, &white, Vec3::splat(color), emission, 0.5));
		(over_light.1[0] - over_dark.1[0]) - (over_light.0[0] - over_dark.0[0])
	};
	assert!(blended(&studio, &white, Vec3::ZERO, 0.0, 0.5).0[0] <= 1, "black hides all at 0");
	let black = [0.25, 0.5, 1.0].map(|emission| blended(&studio, &white, Vec3::ZERO, emission, 0.5).0[0]);
	assert!(black[0] > 5 && black[1] > black[0] + 5 && black[2] > black[1] + 5, "{black:?}");
	assert!(hides(0.0, 1.0).abs() <= 1);
}

/// Particle emitters guide: "The Color property tints each particle's texture to either a specific hue, or to a color gradient across its
/// lifetime."
#[test]
fn color_tints_a_particles_texture() {
	let studio = Studio::new("particle-tint");
	let yellow = studio.flat("yellow", [255, 255, 0, 255]);
	let of = |color: Vec3| blended(&studio, &yellow, color, 0.0, 0.0).0;
	let (red, blue) = (of(Vec3::X), of(Vec3::Z));
	assert!(red[0] > 100 && red[1] < 10 && blue == [0; 3], "{red:?} and {blue:?}");
	let gradient = |age: f32| {
		let mut scene = one(jet().with_property("Texture", yellow.clone()).with_property("LightInfluence", 0.0f32).with_property("Color", colors(&[(0.0, Vec3::X), (1.0, Vec3::Y)])), dark);
		scene.particles[0].bursts = vec![(age, 1)];
		rgb(&studio.picture(&scene, 0.0), 48, 48)
	};
	let (young, old) = (gradient(0.05), gradient(0.95));
	assert!(young[0] > 2 * young[1] && old[1] > 2 * old[0], "{young:?} then {old:?}");
}

/// ParticleEmitter.LightEmission: "Determines how much particles' colors are blended with the colors behind them."
#[test]
fn a_particle_leaves_more_behind_it_the_higher_its_light_emission() {
	let studio = Studio::new("particle-emission");
	let white = studio.flat("white", [255; 4]);
	let left = [0.0, 0.25, 0.5, 0.75, 1.0].map(|emission| blended(&studio, &white, Vec3::ZERO, emission, 0.6).0[0]);
	assert!(left.windows(2).all(|pair| pair[1] > pair[0] + 5), "{left:?}");
}

/// ParticleEmitter.LightEmission: "A value of 0 uses normal blending mode while a value of 1 uses additive blending."
#[test]
fn a_particle_blends_normally_at_0_and_adds_at_1() {
	let studio = Studio::new("particle-blend");
	let white = studio.flat("white", [255; 4]);
	let grey = Vec3::splat(0.4);
	let (over_dark, over_light) = (blended(&studio, &white, grey, 0.0, 0.1), blended(&studio, &white, grey, 0.0, 0.7));
	assert!((over_dark.0[0] - over_light.0[0]).abs() <= 1 && over_dark.1 != over_light.1, "{over_dark:?} and {over_light:?}");
	for background in [0.1, 0.5] {
		let (black, behind) = blended(&studio, &white, Vec3::ZERO, 1.0, background);
		assert!((black[0] - behind[0]).abs() <= 1, "black adds nothing: {black:?} over {behind:?}");
		let (added, behind) = blended(&studio, &white, grey, 1.0, background);
		assert!(added[0] > behind[0] + 5, "{added:?} over {behind:?}");
	}
}

/// "The LightEmission property determines the blending of the Texture colors with the colors behind them.": by each texel's colour, so a
/// texture's black half shows what is behind it and its grey half does not.
#[test]
fn light_emission_blends_by_the_textures_colors() {
	let studio = Studio::new("particle-texels");
	let halves = halves(&studio, [0, 0, 0, 255], [110, 110, 110, 255]);
	let of = |background: f32| studio.picture(&one(jet().with_property("Texture", halves.clone()).with_property("LightEmission", 1.0f32).with_property("LightInfluence", 0.0f32), dark), background);
	for background in [0.1, 0.4] {
		let picture = of(background);
		let (black, grey, behind) = (rgb(&picture, 48, 40), rgb(&picture, 48, 56), rgb(&picture, 48, 4));
		assert!((black[0] - behind[0]).abs() <= 1 && grey[0] > behind[0] + 5, "{black:?} and {grey:?} over {behind:?}");
	}
}

/// Particle emitters guide: "If your texture is grayscale with no alpha channel, try setting the particle emitter's LightEmission property to
/// 1 to hide the darker regions."
#[test]
fn light_emission_hides_a_gray_textures_dark_regions() {
	let studio = Studio::new("particle-gray");
	let halves = halves(&studio, [0, 0, 0, 255], [200, 200, 200, 255]);
	let dark_region = |emission: f32| {
		let picture = studio.picture(&one(jet().with_property("Texture", halves.clone()).with_property("LightEmission", emission).with_property("LightInfluence", 0.0f32), dark), 0.4);
		rgb(&picture, 48, 40)[0] - rgb(&picture, 48, 4)[0]
	};
	assert!(dark_region(0.0) < -50 && dark_region(1.0).abs() <= 1, "{} then {}", dark_region(0.0), dark_region(1.0));
}

/// Particle emitters guide: "Higher values can make particles glow even in environments with low lighting."
#[test]
fn light_emission_makes_particles_glow_in_low_light() {
	let studio = Studio::new("particle-glow");
	let white = studio.flat("white", [255; 4]);
	let of = |emission: f32| blended(&studio, &white, Vec3::splat(0.5), emission, 0.15).0[0];
	assert!(of(1.0) > of(0.5) && of(0.5) > of(0.0) && of(1.0) > of(0.0) + 5, "{} {} {}", of(0.0), of(0.5), of(1.0));
}

/// A white particle's middle in the dark and by day at a LightInfluence.
fn influenced(studio: &Studio, white: &ContentId, influence: f32) -> (i32, i32) {
	let builder = || jet().with_property("Texture", white.clone()).with_property("Color", tint(Vec3::splat(0.5))).with_property("LightInfluence", influence);
	(shown(studio, builder(), 0.0, dark).0[0], shown(studio, builder(), 0.0, daylight).0[0])
}

/// ParticleEmitter.LightInfluence: "Determines how much particles are influenced by the environmental light."
#[test]
fn light_influence_lights_particles() {
	let studio = Studio::new("particle-influence");
	let white = studio.flat("white", [255; 4]);
	let (none, full) = (influenced(&studio, &white, 0.0), influenced(&studio, &white, 1.0));
	assert!(none.0 == none.1 && none.0 > 50, "the same in the dark and by day: {none:?}");
	assert!(full.0 == 0 && full.1 > 20, "black in complete darkness: {full:?}");
}

/// ParticleEmitter.LightInfluence: "The LightInfluence property determines how much environmental light affects the color of individual particles
/// when they render. It must be in the range of 0–1": the nearer to 1, the darker in the dark.
#[test]
fn light_influence_goes_from_0_to_1() {
	let studio = Studio::new("particle-influences");
	let white = studio.flat("white", [255; 4]);
	let seen = [0.0, 0.25, 0.5, 0.75, 1.0].map(|influence| influenced(&studio, &white, influence).0);
	assert!(seen.windows(2).all(|pair| pair[1] < pair[0] - 5), "{seen:?}");
}

/// The opacity half way along a life whose Transparency goes from 0 to 0.8, at a LocalTransparencyModifier.
fn modified(modifier: Option<f32>) -> f32 {
	let builder = jet().with_property("Transparency", numbers(&[(0.0, 0.0), (1.0, 0.8)]));
	half_way(match modifier {
		Some(modifier) => builder.with_property("LocalTransparencyModifier", modifier),
		None => builder,
	})
	.opacity
}

/// ParticleEmitter.LocalTransparencyModifier: "Determines a multiplier for ParticleEmitter.Transparency", "a multiplier applied to the particle
/// emitter's Transparency" by the formula "1 - ((1 - Transparency) × (1 - LocalTransparencyModifier))": a particle is drawn as one with the
/// Transparency the formula gives.
#[test]
fn a_particles_local_transparency_modifier_multiplies_what_shows() {
	for modifier in [0.25f32, 0.5, 0.9] {
		assert!((modified(Some(modifier)) - 0.6 * (1.0 - modifier)).abs() < 0.005, "{modifier}: {}", modified(Some(modifier)));
	}
	let studio = Studio::new("particle-modifier");
	let of = |transparency: f32, modifier: f32| seen_half_way(&studio, jet().with_property("Transparency", constant(transparency)).with_property("LocalTransparencyModifier", modifier), 0.0);
	for (transparency, modifier) in [(0.0f32, 0.5f32), (0.4, 0.25), (0.4, 0.5), (0.2, 0.8)] {
		let (shown, formula) = (of(transparency, modifier), of(1.0 - (1.0 - transparency) * (1.0 - modifier), 0.0));
		assert!(alike(shown, formula) && of(transparency, 0.0)[0] > shown[0] + 5 && shown[0] > 5, "{transparency} at {modifier}: {shown:?}, {formula:?} by the formula");
	}
}

/// ParticleEmitter.LocalTransparencyModifier: "A value of 0 (default) has no effect on the particle transparency."
#[test]
fn a_particles_local_transparency_modifier_of_0_changes_nothing() {
	assert!(modified(None) == modified(Some(0.0)) && (modified(None) - 0.6).abs() < 0.005, "{}", modified(None));
	let studio = Studio::new("particle-unmodified");
	for transparency in [0.0f32, 0.4, 0.8] {
		let builder = || jet().with_property("Transparency", constant(transparency));
		let (default, zero) = (picture_half_way(&studio, builder(), 0.1), picture_half_way(&studio, builder().with_property("LocalTransparencyModifier", 0.0f32), 0.1));
		assert!(default == zero && rgb(&default, 48, 48)[0] > rgb(&default, 48, 4)[0] + 5, "Transparency {transparency}: {:?} and {:?}", rgb(&default, 48, 48), rgb(&zero, 48, 48));
	}
}

/// ParticleEmitter.LocalTransparencyModifier: "A value of 1 makes all particles completely invisible to the local client regardless of their
/// Transparency value."
#[test]
fn a_particles_local_transparency_modifier_of_1_hides_it() {
	assert_eq!(modified(Some(1.0)), 0.0);
	let studio = Studio::new("particle-hidden");
	let (middle, background) = shown(&studio, jet().with_property("Texture", studio.flat("white", [255; 4])).with_property("LocalTransparencyModifier", 1.0f32), 0.4, dark);
	assert_eq!(middle, background);
	for transparency in [0.0f32, 0.3, 0.9] {
		let picture = picture_half_way(&studio, jet().with_property("Transparency", constant(transparency)).with_property("LocalTransparencyModifier", 1.0f32), 0.4);
		assert!(picture.chunks_exact(4).all(|pixel| pixel == &picture[..4]), "Transparency {transparency}: the background alone");
	}
}

/// ParticleEmitter.Size: "The Size property determines the world size of all active particles", "the dimensions of the square Texture for each
/// particle".
/// Docs conflict: the page gives Size as the square's own dimensions; Studio 0.751 draws the square twice as wide, particles of Size 1, 2
/// and 4 being 1.98, 3.96 and 7.93 studs across, measured off the camera, beside plates 1, 2 and 4 studs wide (studio-automation
/// 3d-draw/particle-size-in-studs/2026-12-18-144153-6890ff, three takes alike). r-object follows Studio.
#[test]
fn a_particle_is_twice_its_size_in_studs_as_studio_draws_it() {
	let studio = Studio::new("particle-size-studs");
	let stud = SIDE as f32 / (2.0 * 10.0 * 15f32.to_radians().tan());
	for size in [0.5f32, 1.0, 2.0] {
		let picture = picture_half_way(&studio, jet().with_property("Size", constant(size)), 0.0);
		let wide = (0..SIDE).filter(|&x| rgb(&picture, x, 48)[0] > 20).count() as f32 / stud;
		assert!((wide - 2.0 * size).abs() < 0.12, "Size {size}: {wide} studs");
	}
}

/// How 4000 particles half way between two keypoints of the same value and envelope spread: their mean, deviation, least and most.
fn spread_half_way(property: &str, value: f32, envelope: f32, read: impl Fn(&Particle) -> f32) -> [f32; 4] {
	use rbx_dom_weak::types::{NumberSequence, NumberSequenceKeypoint};
	let keys = NumberSequence { keypoints: [0.0, 1.0].map(|time| NumberSequenceKeypoint::new(time, value, envelope)).to_vec() };
	let values: Vec<f32> = burst(emitter(None, InstanceBuilder::new("ParticleEmitter").with_property("Lifetime", both(4.0)).with_property(property, keys)), 2.0, 4000).iter().map(read).collect();
	let count = values.len() as f32;
	let mean = values.iter().sum::<f32>() / count;
	let deviation = (values.iter().map(|value| (value - mean).powi(2)).sum::<f32>() / count).sqrt();
	[mean, deviation, values.iter().copied().fold(f32::MAX, f32::min), values.iter().copied().fold(f32::MIN, f32::max)]
}

/// ParticleEmitter.Size: "For any NumberSequenceKeypoint with a non-zero envelope value, a random value in the envelope range is chosen for
/// each keypoint for each particle when it emits."
/// Docs conflict: the page has a value drawn for each keypoint; Studio 0.751 draws one for each particle, which moves all its keypoints
/// alike. Half way between two keypoints of Size 0.5 and envelope 0.4, 576 particles spread evenly over 0.1 to 0.9, their deviation
/// 0.23 to 0.24, where a draw for each keypoint leaves 0.16 (studio-automation
/// 3d-draw/particle-envelope-draws/2026-12-18-144153-52cf90, three takes). r-object follows Studio.
#[test]
fn a_particles_size_takes_one_draw_for_all_its_envelopes_as_studio_does() {
	let [mean, deviation, least, most] = spread_half_way("Size", 0.5, 0.4, |particle| particle.size);
	assert!((mean - 0.5).abs() < 0.02 && (deviation - 0.231).abs() < 0.01, "mean {mean}, deviation {deviation}");
	assert!((0.1 - 1e-4..0.11).contains(&least) && most <= 0.9 + 1e-4 && most > 0.89, "from {least} to {most}");
}

/// ParticleEmitter.Transparency: "For any NumberSequenceKeypoint with a non-zero envelope value, a random value in the envelope range is
/// chosen for each keypoint for each particle when it emits."
/// Docs conflict: as for its Size, Studio 0.751 draws one value for each particle, not for each keypoint: half way between two keypoints of
/// Transparency 0.5 and envelope 0.5 its particles run from unseen to opaque, as many near either end as near the middle (the same
/// recording's right half). r-object follows Studio.
#[test]
fn a_particles_transparency_takes_one_draw_for_all_its_envelopes_as_studio_does() {
	let [mean, deviation, least, most] = spread_half_way("Transparency", 0.5, 0.5, |particle| particle.opacity);
	assert!((mean - 0.5).abs() < 0.02 && (deviation - 0.289).abs() < 0.012, "mean {mean}, deviation {deviation}");
	assert!((0.0..0.01).contains(&least) && most > 0.99 && most <= 1.0, "from {least} to {most}");
}

/// ParticleEmitter.Size: "For example, if a particle spawned 2 seconds ago and has a 4 second lifetime, the size will be whatever is 50% of the way through the
/// NumberSequence."
#[test]
fn a_particle_half_way_has_the_size_half_way() {
	let sized = |builder: InstanceBuilder| {
		let emitter = emitter(None, builder.with_property("Lifetime", both(4.0)));
		let width = |age: f32| edges(&drawn(&emitter, &burst(emitter.clone(), age, 1), &seen_from(Vec3::Z * 20.0, Vec3::ZERO))[0]).0.length();
		width(2.0)
	};
	let ramp = sized(jet().with_property("Speed", both(0.0)).with_property("Size", numbers(&[(0.0, 1.0), (1.0, 4.0)])));
	let constant = sized(jet().with_property("Speed", both(0.0)).with_property("Size", constant(2.5)));
	assert!((ramp - constant).abs() < 1e-3, "{ramp} where a constant 2.5 is {constant}");
	// as many pixels wide as one of that Size all its life, between its ends' (how many studs a Size is does not matter here)
	let studio = Studio::new("particle-size-half");
	let wide = |size| {
		let picture = picture_half_way(&studio, jet().with_property("Size", size), 0.0);
		(0..SIDE).filter(|&x| rgb(&picture, x, 48)[0] > 20).count()
	};
	let sizes = [numbers(&[(0.0, 0.5), (1.0, 2.0)]), numbers(&[(0.0, 1.25), (1.0, 1.25)]), numbers(&[(0.0, 0.5), (1.0, 0.5)]), numbers(&[(0.0, 2.0), (1.0, 2.0)])].map(wide);
	assert!(sizes[0] == sizes[1] && sizes[2] + 5 < sizes[0] && sizes[0] + 5 < sizes[3], "{sizes:?} pixels: the ramp, its middle, its ends");
}

/// The width and height of a particle half way through its life with a Squash.
fn squashed(keys: &[(f32, f32)]) -> (f32, f32) {
	let emitter = emitter(None, jet().with_property("Speed", both(0.0)).with_property("Lifetime", both(4.0)).with_property("Squash", numbers(keys)));
	let (right, up) = edges(&drawn(&emitter, &burst(emitter.clone(), 2.0, 1), &seen_from(Vec3::Z * 20.0, Vec3::ZERO))[0]);
	(right.length(), up.length())
}

/// ParticleEmitter.Squash: "Allows for non-uniform scaling of particles, curve-controlled over their lifetime. Values greater than 0 cause
/// particles to both shrink horizontally and grow vertically, while values less than 0 cause particles to both grow horizontally and shrink
/// vertically."
#[test]
fn squash_stretches_particles() {
	let square = squashed(&[(0.0, 0.0), (1.0, 0.0)]);
	let (tall, wide) = (squashed(&[(0.0, 1.0), (1.0, 1.0)]), squashed(&[(0.0, -1.0), (1.0, -1.0)]));
	assert!((square.0 - square.1).abs() < 1e-4);
	assert!(tall.0 < square.0 - 0.1 && tall.1 > square.1 + 0.1, "{tall:?} of {square:?}");
	assert!(wide.0 > square.0 + 0.1 && wide.1 < square.1 - 0.1, "{wide:?} of {square:?}");
	// half way from -2 to 2 a particle is square again
	let between = squashed(&[(0.0, -2.0), (1.0, 2.0)]);
	assert!((between.0 - square.0).abs() < 1e-3 && (between.1 - square.1).abs() < 1e-3, "{between:?}");
}

/// Particle emitters guide: "Set Squash to a positive value, such as 3, to stretch each particle into a streak. Higher values make particles
/// thinner".
#[test]
fn a_squash_of_3_makes_a_streak() {
	let of = |squash: f32| squashed(&[(0.0, squash), (1.0, squash)]);
	assert!(of(3.0).1 > 5.0 * of(3.0).0, "{:?}", of(3.0));
	assert!(of(6.0).0 < of(3.0).0 && of(3.0).0 < of(1.0).0);
}

/// An image whose top half is one colour and bottom half another.
fn halves(studio: &Studio, top: [u8; 4], bottom: [u8; 4]) -> ContentId {
	let pixels: Vec<[u8; 4]> = (0..256).map(|index| if index < 128 { top } else { bottom }).collect();
	studio.image("halves", 16, &pixels)
}

/// ParticleEmitter.Texture: "Determines the image rendered on particles."; the guide: "The Texture property renders the image that each particle
/// displays." Upright on the screen.
#[test]
fn particles_show_their_texture() {
	let studio = Studio::new("particle-texture");
	let picture = studio.picture(&one(jet().with_property("Texture", halves(&studio, [255, 0, 0, 255], [0, 0, 255, 255])).with_property("LightInfluence", 0.0f32), dark), 0.0);
	let (top, bottom) = (rgb(&picture, 48, 40), rgb(&picture, 48, 56));
	assert!(top[0] > 100 && top[2] < 10 && bottom[2] > 100 && bottom[0] < 10, "{top:?} over {bottom:?}");
}

/// Particle emitters guide: "By default, particle emitters have particles with a white sparkle texture", until it is changed.
#[test]
fn a_new_emitters_particles_are_white_sparkles() {
	let new = emitter(None, jet());
	assert!(new.texture.as_deref().is_some_and(|texture| texture.contains("sparkle")), "{:?}", new.texture);
	assert_eq!(burst(new, 1.0, 1)[0].color, Vec3::ONE);
	let studio = Studio::new("particle-changed");
	let green = shown(&studio, jet().with_property("Texture", studio.flat("green", [0, 255, 0, 255])).with_property("LightInfluence", 0.0f32), 0.0, dark).0;
	assert!(green[1] > 100 && green[0] < 10, "{green:?}");
}

/// ParticleEmitter.TextureContent: "The image rendered on particles. Supports asset URIs. This property is the Content equivalent of Texture."
#[test]
fn particles_show_their_texture_content() {
	let studio = Studio::new("particle-content");
	let green = studio.flat("green", [0, 255, 0, 255]);
	let (content, texture) = (
		shown(&studio, jet().with_property("TextureContent", Content::from_uri(green.as_str())).with_property("LightInfluence", 0.0f32), 0.0, dark).0,
		shown(&studio, jet().with_property("Texture", green).with_property("LightInfluence", 0.0f32), 0.0, dark).0,
	);
	assert!(content == texture && content[1] > 100 && content[0] < 10, "{content:?} and {texture:?}");
}

/// ParticleEmitter.Transparency: "Determines the transparency of particles over their individual lifetimes."
#[test]
fn transparency_follows_each_particles_own_age() {
	let mut emitter = emitter(None, jet().with_property("Rate", 0.0f32).with_property("Lifetime", both(4.0)).with_property("Transparency", numbers(&[(0.0, 0.0), (1.0, 1.0)])));
	emitter.bursts = vec![(3.0, 1), (1.0, 1)];
	let particles = simulate(&emitter);
	assert!((particles[0].opacity - 0.25).abs() < 0.005 && (particles[1].opacity - 0.75).abs() < 0.005, "{} and {}", particles[0].opacity, particles[1].opacity);
}

/// ParticleEmitter.Transparency: "In terms of rendering, a value of 0 is completely visible (opaque)"; at 1 a particle is "not rendered at all".
#[test]
fn a_particle_is_opaque_at_0_and_not_rendered_at_1() {
	let studio = Studio::new("particle-clear");
	let white = studio.flat("white", [255; 4]);
	let over = |transparency: f32, background: f32| shown(&studio, jet().with_property("Texture", white.clone()).with_property("Color", tint(Vec3::splat(0.3))).with_property("LightInfluence", 0.0f32).with_property("Transparency", constant(transparency)), background, dark);
	assert_eq!(over(0.0, 0.1).0, over(0.0, 0.7).0, "nothing behind shows through");
	let (clear, background) = over(1.0, 0.5);
	assert_eq!(clear, background);
	let hidden = emitter(None, jet().with_property("Transparency", constant(1.0)));
	assert!(drawn(&hidden, &burst(hidden.clone(), 1.0, 3), &seen_from(Vec3::Z * 20.0, Vec3::ZERO)).is_empty());
}

/// ParticleEmitter.Transparency: "For example, if a particle spawned 2 seconds ago and has a 4 second lifetime, the transparency will be whatever is 50% of the way through
/// the NumberSequence."
#[test]
fn a_particle_half_way_has_the_transparency_half_way() {
	let particle = half_way(jet().with_property("Transparency", numbers(&[(0.0, 0.2), (1.0, 0.6)])));
	assert!((particle.opacity - 0.6).abs() < 0.005, "{}", particle.opacity);
	let studio = Studio::new("particle-transparency-half");
	let of = |keys: &[(f32, f32)]| seen_half_way(&studio, jet().with_property("Transparency", numbers(keys)), 0.0);
	let [ramp, middle, start, end] = [of(&[(0.0, 0.2), (1.0, 0.6)]), of(&[(0.0, 0.4), (1.0, 0.4)]), of(&[(0.0, 0.2), (1.0, 0.2)]), of(&[(0.0, 0.6), (1.0, 0.6)])];
	assert!(alike(ramp, middle) && start[0] > ramp[0] + 5 && ramp[0] > end[0] + 5, "{ramp:?} where the middle is {middle:?}, the ends {start:?} and {end:?}");
}

/// Particle emitters guide: "The Transparency property sets the opacity of each particle as a consistent value, or as an opacity sequence across
/// its lifetime. Opacity can range from 0 (totally opaque) to 1 (fully clear)."
#[test]
fn a_particles_opacity_falls_as_transparency_rises() {
	let of = |transparency: f32| half_way(jet().with_property("Transparency", constant(transparency))).opacity;
	for transparency in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
		assert!((of(transparency) - (1.0 - transparency)).abs() < 0.005, "{transparency}: {}", of(transparency));
	}
}

/// The red of the picture's middle with a green-less red particle before or behind a black plate `plate_z` studs along the view.
fn by_a_plate(studio: &Studio, z_offset: f32, plate_z: Option<f32>) -> (i32, usize) {
	let red = studio.flat("red", [255, 0, 0, 255]);
	let mut model = held(Affine3A::IDENTITY, None, jet().with_property("Texture", red).with_property("LightInfluence", 0.0f32).with_property("Rate", 0.0f32).with_property("Speed", both(0.0)).with_property("Lifetime", both(1.0)).with_property("ZOffset", z_offset));
	if let Some(z) = plate_z {
		// (one in front covers the particle's middle and not all of it: an emitter wholly hidden where it stands is not
		// drawn at all, docs/particles.md "Occlusion culling")
		model.part(&PartSpec { name: "Plate".into(), size: Vec3::new(if z < 0.0 { 1.0 } else { 6.0 }, 6.0, 0.2), cframe: at(0.0, 0.0, z), color: [0; 3], ..Default::default() });
	}
	let mut scene = lit(model, dark);
	scene.particles[0].bursts = vec![(0.5, 1)];
	let picture = studio.picture(&scene, 0.0);
	(rgb(&picture, 48, 48)[0], (0..SIDE).filter(|&x| rgb(&picture, x, 48)[0] > 20).count())
}

/// ParticleEmitter.ZOffset: "Determines the forward-backward render position of particles; used to control what particles render on top/bottom."
#[test]
fn z_offset_brings_particles_in_front_or_behind() {
	let studio = Studio::new("particle-offset");
	// a plate 2 studs in front of the particle, then 2 studs behind it
	let in_front = [0.0, 4.0].map(|z_offset| by_a_plate(&studio, z_offset, Some(-2.0)).0);
	assert!(in_front[0] == 0 && in_front[1] > 50, "{in_front:?}");
	assert!(by_a_plate(&studio, 0.0, Some(2.0)).0 > 50 && by_a_plate(&studio, -4.0, Some(2.0)).0 == 0);
}

/// "The ZOffset property determines the forward-backward render position of particles, in studs, without changing their size on the screen."
#[test]
fn z_offset_keeps_a_particles_size_on_the_screen() {
	let studio = Studio::new("particle-offset-size");
	let width = |z_offset: f32| by_a_plate(&studio, z_offset, None).1;
	assert!(width(0.0) > 10 && width(0.0) == width(3.0) && width(0.0) == width(-3.0) && width(0.0) == width(0.5), "{} {} {}", width(0.0), width(3.0), width(-3.0));
	// in studs: a plate 2 studs behind is passed between 1 and 3
	assert!(by_a_plate(&studio, -1.0, Some(2.0)).0 > 50 && by_a_plate(&studio, -3.0, Some(2.0)).0 == 0);
}

/// "Positive values move particles closer to the camera and negative values move particles away. Sufficiently negative values can cause particles
/// to render inside or behind the parent part."
#[test]
fn a_negative_z_offset_puts_particles_behind_their_part() {
	let studio = Studio::new("particle-behind");
	let red = studio.flat("red", [255, 0, 0, 255]);
	let of = |z_offset: f32| {
		let mut model = ModelBuilder::new("Docs");
		let holder = model.part(&PartSpec { name: "Holder".into(), size: Vec3::splat(2.0), color: [0; 3], ..Default::default() });
		let mouth = model.child(holder, InstanceBuilder::new("Attachment").with_property("CFrame", cframe(at(0.0, 0.0, -2.0))));
		model.child(mouth, jet().with_property("Texture", red.clone()).with_property("LightInfluence", 0.0f32).with_property("Rate", 0.0f32).with_property("Size", constant(0.3)).with_property("Speed", both(0.0)).with_property("Lifetime", both(1.0)).with_property("ZOffset", z_offset));
		let mut scene = lit(model, dark);
		scene.particles[0].bursts = vec![(0.5, 1)];
		rgb(&studio.picture(&scene, 0.0), 48, 48)[0]
	};
	assert!(of(0.0) > 50 && of(-2.0) == 0 && of(-6.0) == 0, "{} {} {}", of(0.0), of(-2.0), of(-6.0));
}

// How particles turn

/// A particle moving along `velocity` at the origin seen from `eye`, with an Orientation: its quad's right and up edges.
fn oriented(orientation: Option<u32>, velocity: Vec3, eye: Vec3) -> (Vec3, Vec3) {
	let mut builder = jet().with_property("Speed", both(0.0)).with_property("Lifetime", both(4.0));
	if let Some(orientation) = orientation {
		builder = builder.with_property("Orientation", Enum::from_u32(orientation));
	}
	let emitter = emitter(None, builder);
	let mut particles = burst(emitter.clone(), 1.0, 1);
	particles[0].velocity = velocity;
	edges(&drawn(&emitter, &particles, &seen_from(eye, Vec3::ZERO))[0])
}

const EYES: [Vec3; 4] = [Vec3::new(0.0, 0.0, 20.0), Vec3::new(15.0, 8.0, -4.0), Vec3::new(-6.0, -12.0, 3.0), Vec3::new(2.0, 18.0, 9.0)];

fn facing((right, up): (Vec3, Vec3)) -> Vec3 {
	right.cross(up).normalize()
}

/// ParticleOrientation.FacingCamera: "Standard camera-facing billboard quad; default behavior."
#[test]
fn a_particle_faces_the_camera() {
	for eye in EYES {
		for orientation in [None, Some(0)] {
			let quad = oriented(orientation, Vec3::new(1.0, 2.0, 3.0), eye);
			assert!(facing(quad).dot(eye.normalize()) > 0.9999, "{orientation:?} from {eye}: {}", facing(quad));
		}
	}
}

/// ParticleOrientation.FacingCameraWorldUp: "Facing the camera, but rotating only on the vertical upward world Y axis."
#[test]
fn a_world_up_particle_turns_about_the_vertical_alone() {
	for eye in EYES {
		let quad = oriented(Some(1), Vec3::new(1.0, 2.0, 3.0), eye);
		assert!(quad.1.normalize().dot(Vec3::Y) > 0.9999, "upright from {eye}: {}", quad.1);
		let level = Vec3::new(eye.x, 0.0, eye.z).normalize();
		assert!(facing(quad).dot(level) > 0.9999, "facing {eye} on the level: {}", facing(quad));
	}
}

/// ParticleOrientation.VelocityParallel: "Aligned parallel to their direction of movement."
#[test]
fn a_velocity_parallel_particle_lies_along_its_movement() {
	for eye in EYES {
		for velocity in [Vec3::new(1.0, 2.0, 3.0), Vec3::Y, Vec3::new(-4.0, 0.5, 1.0)] {
			let quad = oriented(Some(2), velocity, eye);
			assert!(facing(quad).dot(velocity.normalize()).abs() < 1e-3, "moving along {velocity} from {eye}: faces {}", facing(quad));
		}
	}
}

/// ParticleOrientation.VelocityPerpendicular: "Aligned perpendicular to their direction movement."
#[test]
fn a_velocity_perpendicular_particle_lies_across_its_movement() {
	for eye in EYES {
		for velocity in [Vec3::new(1.0, 2.0, 3.0), Vec3::new(5.0, 0.0, 0.0), Vec3::new(-4.0, 0.5, 1.0)] {
			let quad = oriented(Some(3), velocity, eye);
			assert!(facing(quad).dot(velocity.normalize()).abs() > 0.999, "moving along {velocity} from {eye}: faces {}", facing(quad));
		}
	}
}

/// ParticleEmitter.Orientation: "The Orientation property determines which orientation mode to use for an emitter's particle geometry.": seen
/// down its movement, a particle shows its whole square, its edge, or itself standing upright.
#[test]
fn orientation_picks_how_particles_stand() {
	let (velocity, eye) = (Vec3::new(0.0, 1.0, 1.0), Vec3::new(0.0, 14.0, 14.0));
	let share = |orientation: u32| facing(oriented(Some(orientation), velocity, eye)).dot(eye.normalize()).abs();
	assert!(share(0) > 0.999 && (share(1) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3 && share(2) < 1e-3 && share(3) > 0.999, "{} {} {} {}", share(0), share(1), share(2), share(3));
}

/// "By default, particles face the camera, but the Orientation can be modified to respect the particle velocity instead."
#[test]
fn only_a_velocity_orientation_follows_the_velocity() {
	let eye = EYES[1];
	let turns = |orientation: Option<u32>| facing(oriented(orientation, Vec3::new(1.0, 0.2, 0.0), eye)).dot(facing(oriented(orientation, Vec3::new(0.0, 0.2, 1.0), eye))).abs() < 0.9;
	assert!(!turns(None) && turns(Some(2)) && turns(Some(3)));
}

/// How far a particle `age` seconds into a life of 10 is turned clockwise on the screen, by a Rotation `rotation` and a RotSpeed `speed`.
fn turned(rotation: f32, speed: f32, age: f32) -> f32 {
	let mut emitter = emitter(None, jet().with_property("Rate", 0.0f32).with_property("Speed", both(0.0)).with_property("Lifetime", both(10.0)).with_property("Rotation", both(rotation)).with_property("RotSpeed", both(speed)));
	emitter.bursts = vec![(age, 1)];
	turned_clockwise(&emitter)
}

/// How far apart two turns are, in degrees.
fn between(a: f32, b: f32) -> f32 {
	let gap = (a - b).rem_euclid(360.0);
	gap.min(360.0 - gap)
}

// Read the turn of each card of the same stationary burst, clockwise on screen.
fn burst_turns(emitter: &ParticleEmitter, age: f32) -> Vec<f32> {
	let cards = drawn(emitter, &burst(emitter.clone(), age, 256), &seen_from(Vec3::Z * 20.0, Vec3::ZERO));
	assert_eq!(cards.len(), 256);
	cards.iter().map(|card| {
		let up = edges(card).1;
		up.x.atan2(up.y).to_degrees()
	}).collect()
}

/// ParticleEmitter.Rotation: "Determines the range of rotations in degrees for newly emitted particles."
/// A fixed range gives the whole burst the same turn. For the sign see a_new_particle_is_turned_as_recorded.
/// https://create.roblox.com/docs/reference/engine/classes/ParticleEmitter#Rotation
#[test]
fn a_fixed_rotation_turns_every_new_particle_by_that_many_degrees() {
	for rotation in [-60.0, 0.0, 30.0] {
		let jet = emitter(None, jet().with_property("Rotation", both(rotation)).with_property("RotSpeed", both(0.0)));
		assert!(burst_turns(&jet, 0.0).iter().all(|&angle| between(angle, -rotation) < 0.1), "{rotation}");
	}
}

/// ParticleEmitter.Rotation: "The Rotation property determines the range of rotations in degrees for newly emitted particles,
/// measured in degrees." https://create.roblox.com/docs/reference/engine/classes/ParticleEmitter#Rotation
#[test]
fn new_particles_turn_across_the_rotation_range() {
	let jet = emitter(None, jet().with_property("Rotation", NumberRange::new(-30.0, 90.0)).with_property("RotSpeed", both(0.0)));
	let turns = burst_turns(&jet, 0.0);
	assert!(turns.iter().all(|angle| (-90.01..=30.01).contains(angle)));
	for centre in [-75.0, -45.0, -15.0, 15.0] {
		assert!(turns.iter().any(|&angle| (angle - centre).abs() < 15.0), "no turn near {centre}");
	}
}

/// ParticleEmitter.RotSpeed: "Determines the range of angular speeds of emitted particles, measured in degrees per second."
/// https://create.roblox.com/docs/reference/engine/classes/ParticleEmitter#RotSpeed
#[test]
fn a_fixed_rot_speed_turns_a_particle_by_degrees_per_second() {
	for speed in [-90.0, 0.0, 45.0] {
		let start = turned(30.0, speed, 0.0);
		for age in [0.25, 1.0, 2.5] {
			assert!(between(turned(30.0, speed, age), start + speed * age) < 0.1, "{speed} degrees per second for {age} s");
		}
	}
}

/// ParticleEmitter.RotSpeed: "The RotSpeed property determines a random range of angular speeds for newly emitted particles,
/// measured in degrees per second." https://create.roblox.com/docs/reference/engine/classes/ParticleEmitter#RotSpeed
#[test]
fn each_particle_turns_at_its_own_speed_in_the_range() {
	let jet = emitter(None, jet().with_property("Lifetime", both(2.0)).with_property("Speed", both(0.0)).with_property("Rotation", both(0.0)).with_property("RotSpeed", NumberRange::new(-60.0, 30.0)));
	let start = burst_turns(&jet, 0.0);
	let half = burst_turns(&jet, 0.5);
	let end = burst_turns(&jet, 1.0);
	let mut speeds = Vec::new();
	for ((a, b), c) in start.into_iter().zip(half).zip(end) {
		let speed = c - a;
		assert!((-60.01..=30.01).contains(&speed), "{speed}");
		assert!((b - a - speed * 0.5).abs() < 0.1, "turns of {a}, {b}, {c}");
		speeds.push(speed);
	}
	for centre in [-45.0, -15.0, 15.0] {
		assert!(speeds.iter().any(|&speed| (speed - centre).abs() < 15.0), "no speed near {centre}");
	}
}

/// "This property, along with Rotation, affects the angle of the rendered particle image.", RotSpeed's page. How they add up is
/// Studio's (documented_tests.rs, a_new_particle_is_turned_as_recorded): anticlockwise, RotSpeed by the life left.
#[test]
fn rotation_and_rot_speed_add_up() {
	for (rotation, speed, age) in [(20.0f32, 30.0f32, 2.0f32), (-45.0, 90.0, 1.5), (0.0, -50.0, 1.0), (170.0, 40.0, 3.0)] {
		assert!(between(turned(rotation, speed, age), -(rotation + speed * (10.0 - age))) < 0.1, "{rotation} at {speed} for {age} s: {}", turned(rotation, speed, age));
	}
}

/// "Particles with very high angular speeds can appear to rotate slower or not at all, since the angle of rotation is synchronized with the
/// software render speed.": 350 degrees a frame looks like 10 a frame the other way.
#[test]
fn a_very_fast_turn_looks_slower() {
	let step = |speed: f32, frame: f32| between(turned(0.0, speed, (frame + 1.0) / 60.0), turned(0.0, speed, frame / 60.0));
	for frame in [3.0, 4.0, 5.0] {
		assert!((step(350.0 * 60.0, frame) - 10.0).abs() < 0.2 && (step(60.0 * 60.0, frame) - 60.0).abs() < 0.2, "{} and {}", step(350.0 * 60.0, frame), step(60.0 * 60.0, frame));
	}
}

/// "For example, if particles rotate at exactly 360 degrees every frame, there will be no apparent change in rotation."
#[test]
fn a_whole_turn_a_frame_does_not_show() {
	let first = turned(25.0, 360.0 * 60.0, 1.0 / 60.0);
	for frame in 2..12 {
		assert!(between(turned(25.0, 360.0 * 60.0, frame as f32 / 60.0), first) < 0.2, "frame {frame}");
	}
	// a Rotation of 25 turns it anticlockwise
	assert!(between(first, -25.0) < 0.2, "{first}");
}

// How particles move

/// ParticleEmitter.Drag: "Determines the rate at which particles will lose half their speed through exponential decay." At 1 they lose half every
/// second.
#[test]
fn drag_halves_a_particles_speed() {
	let speed = |drag: f32, age: f32| burst(emitter(None, jet().with_property("Speed", both(8.0)).with_property("Lifetime", both(10.0)).with_property("Drag", drag)), age, 1)[0].velocity.length();
	for (age, left) in [(1.0f32, 4.0f32), (2.0, 2.0), (3.0, 1.0)] {
		assert!((speed(1.0, age) / left - 1.0).abs() < 0.02, "after {age} s: {}", speed(1.0, age));
	}
	assert!((speed(0.0, 3.0) - 8.0).abs() < 1e-3);
}

/// Particles of an emitter on a turned part: their directions are all along its `normal`, and with the surface style they leave from that
/// face.
fn leaves_by(face: u32, normal: Vec3) {
	let turn = Affine3A::from_rotation_translation(Quat::from_rotation_z(0.8) * Quat::from_rotation_x(0.5), Vec3::new(3.0, -2.0, 1.0));
	let size = Vec3::new(2.0, 4.0, 6.0);
	for style in [0u32, 1] {
		let builder = jet().with_property("Speed", both(5.0)).with_property("Lifetime", both(4.0)).with_property("EmissionDirection", Enum::from_u32(face)).with_property("ShapeStyle", Enum::from_u32(style));
		let emitter = extract(&held(turn, Some(size), builder).into_document()).particles.remove(0);
		for particle in burst(emitter, 0.0, 50) {
			let direction = turn.inverse().transform_vector3(particle.velocity).normalize();
			assert!(direction.distance(normal) < 1e-3, "face {face}: leaves along {direction}");
			let place = turn.inverse().transform_point3(particle.position);
			assert!((place.abs() - size * 0.5).max_element() < 1e-3, "in the part: {place}");
			if style == 1 {
				assert!((place.dot(normal) - size.dot(normal.abs()) * 0.5).abs() < 1e-3, "on the face: {place}");
			}
		}
	}
}

/// NormalId.Right as ParticleEmitter.EmissionDirection: particles leave by the right face (+X).
#[test]
fn particles_leave_by_the_right_face() {
	leaves_by(0, Vec3::X);
}

/// NormalId.Top as ParticleEmitter.EmissionDirection: particles leave by the top face (+Y).
#[test]
fn particles_leave_by_the_top_face() {
	leaves_by(1, Vec3::Y);
}

/// NormalId.Back as ParticleEmitter.EmissionDirection: particles leave by the back face (+Z).
#[test]
fn particles_leave_by_the_back_face() {
	leaves_by(2, Vec3::Z);
}

/// NormalId.Left as ParticleEmitter.EmissionDirection: particles leave by the left face (-X).
#[test]
fn particles_leave_by_the_left_face() {
	leaves_by(3, Vec3::NEG_X);
}

/// NormalId.Bottom as ParticleEmitter.EmissionDirection: particles leave by the bottom face (-Y).
#[test]
fn particles_leave_by_the_bottom_face() {
	leaves_by(4, Vec3::NEG_Y);
}

/// NormalId.Front as ParticleEmitter.EmissionDirection: particles leave by the front face (-Z).
#[test]
fn particles_leave_by_the_front_face() {
	leaves_by(5, Vec3::NEG_Z);
}

/// ParticleEmitter.EmissionDirection: "determines the face of the parent object that particles emit from. A negative Speed means particles emit
/// in the opposite direction."
#[test]
fn a_negative_speed_leaves_the_other_way() {
	for (face, normal) in [(0u32, Vec3::X), (1, Vec3::Y), (5, Vec3::NEG_Z)] {
		let moved = |speed: f32| burst(emitter(None, jet().with_property("Speed", both(speed)).with_property("Lifetime", both(4.0)).with_property("EmissionDirection", Enum::from_u32(face))), 1.0, 1)[0].position;
		assert!(moved(3.0).distance(normal * 3.0) < 1e-3 && moved(-3.0).distance(normal * -3.0) < 1e-3, "face {face}: {} and {}", moved(3.0), moved(-3.0));
	}
}

/// ParticleEmitter.LockedToPart: "Determines whether the particles rigidly move with the part they're being emitted from. [...] If true, active
/// particles will move in lock step if the parent object moves."
#[test]
fn locked_particles_move_with_their_part() {
	let x = |locked: bool| {
		let builder = jet().with_property("Rate", 0.0f32).with_property("Speed", both(0.0)).with_property("Lifetime", both(5.0)).with_property("LockedToPart", locked);
		let particles = played(builder, 4.0, vec![Action { emit: Some(Emit::Count(1)), ..on_jet(0.5) }], 2.0);
		assert_eq!(particles.len(), 1);
		particles[0].position.x
	};
	assert!((x(true) - 8.0).abs() < 1e-2, "with the part: {}", x(true));
	assert!((x(false) - 2.0).abs() < 0.1, "where it left: {}", x(false));
}

/// Where an unlit red burst from the picture's middle has come to on the screen a second after it left, upwards at a Speed: how many studs up
/// its lowest and its highest lit row are. The view is square to it, 10 studs off with a field of view of 30 degrees.
fn climbed(studio: &Studio, speed: NumberRange) -> (f32, f32) {
	let red = studio.flat("red", [255, 0, 0, 255]);
	let builder = jet().with_property("Texture", red).with_property("LightInfluence", 0.0f32).with_property("Rate", 0.0f32).with_property("Size", constant(0.05)).with_property("Lifetime", both(4.0)).with_property("Speed", speed);
	let mut scene = lit(held(Affine3A::IDENTITY, None, builder), dark);
	scene.particles[0].bursts = vec![(1.0, 400)];
	let picture = studio.picture(&scene, 0.0);
	let rows: Vec<usize> = (0..SIDE).filter(|&y| (0..SIDE).any(|x| rgb(&picture, x, y)[0] > 40)).collect();
	let stud = SIDE as f32 / (2.0 * 10.0 * 15f32.to_radians().tan());
	let up = |row: usize| (SIDE as f32 / 2.0 - (row as f32 + 0.5)) / stud;
	(up(*rows.last().expect("lit rows")), up(rows[0]))
}

/// ParticleEmitter.Speed: "Determines a random range of velocities (minimum to maximum) at which new particles will emit, measured in studs per
/// second." A second on, the picture shows them from the one end in studs to the other.
#[test]
fn a_bursts_particles_are_seen_as_far_as_their_speeds() {
	let studio = Studio::new("particle-speeds");
	// (two pixels of 18 to the stud: a particle's own size and the row's)
	for (min, max) in [(0.5f32, 2.0f32), (1.0, 1.5), (1.0, 1.0)] {
		let (lowest, highest) = climbed(&studio, NumberRange::new(min, max));
		assert!((lowest - min).abs() < 0.12 && (highest - max).abs() < 0.12, "Speed {min} to {max}: from {lowest} to {highest} studs");
	}
}

/// ParticleEmitter.Speed: "The Speed property determines a random range of velocities (minimum to maximum) at which new particles will emit,
/// measured in studs per second."
#[test]
fn speed_is_drawn_between_its_ends() {
	let particles = burst(emitter(None, jet().with_property("Speed", NumberRange::new(2.0, 6.0)).with_property("Lifetime", both(4.0))), 1.0, 500);
	let gone: Vec<f32> = particles.iter().map(|particle| particle.position.length()).collect();
	assert!(gone.iter().all(|&studs| (2.0 - 1e-3..=6.0 + 1e-3).contains(&studs)));
	let mean = gone.iter().sum::<f32>() / 500.0;
	assert!(gone.iter().any(|&studs| studs < 2.2) && gone.iter().any(|&studs| studs > 5.8) && (mean - 4.0).abs() < 0.2, "mean {mean}");
}

/// The directions 500 particles leave in from Top, SpreadAngle given.
fn directions(x: f32, y: f32) -> Vec<Vec3> {
	burst(emitter(None, jet().with_property("Speed", both(5.0)).with_property("Lifetime", both(4.0)).with_property("SpreadAngle", Vector2::new(x, y))), 0.5, 500).iter().map(|particle| particle.velocity.normalize()).collect()
}

fn from_up(direction: &Vec3) -> f32 {
	direction.y.clamp(-1.0, 1.0).acos().to_degrees()
}

/// ParticleEmitter.SpreadAngle: "Determines the angles at which particles may be randomly emit, measured in degrees."
#[test]
fn spread_angle_is_in_degrees() {
	assert!(directions(0.0, 0.0).iter().all(|direction| direction.distance(Vec3::Y) < 1e-3));
	for angle in [10.0f32, 35.0, 80.0] {
		let widest = directions(angle, 0.0).iter().map(from_up).fold(0.0, f32::max);
		assert!(widest <= angle + 0.1 && widest > 0.95 * angle, "{angle}: {widest}");
	}
}

/// "For example, if the EmissionDirection is Top (+Y), this Vector2 describes the size of the random angle spread on the X/Z axes, in degrees."
#[test]
fn a_tops_spread_is_on_the_x_and_z_axes() {
	let reach = |x: f32, y: f32| directions(x, y).iter().fold(Vec3::ZERO, |reach, direction| reach.max(direction.abs()));
	let (one, other, both) = (reach(30.0, 0.0), reach(0.0, 30.0), reach(30.0, 30.0));
	let along = |reach: Vec3| (reach.x > 0.45, reach.z > 0.45);
	assert!(along(one).0 != along(one).1 && along(other) == (along(one).1, along(one).0) && along(both) == (true, true), "{one} {other} {both}");
	assert!(one.x.min(one.z) < 1e-3 && other.x.min(other.z) < 1e-3);
}

/// Particle emitters guide: "The SpreadAngle property has an X and a Y value which determine the range of angles from which a particle can emit."
#[test]
fn both_spread_angles_fan_their_own_way() {
	// each in degrees to its own side of up
	let tilt = |directions: Vec<Vec3>| directions.iter().fold((0.0f32, 0.0f32), |(x, z), direction| (x.max(direction.x.atan2(direction.y).to_degrees().abs()), z.max(direction.z.atan2(direction.y).to_degrees().abs())));
	let (x, z) = tilt(directions(15.0, 40.0));
	let (small, large) = (x.min(z), x.max(z));
	assert!((14.0..21.0).contains(&small) && (38.0..41.0).contains(&large), "{x} and {z}");
}

/// Particle emitters guide: "The range is calculated from both sides around the axes; for example, a value of (45, 0) emits particles in a range
/// of 0° to 45° away from the EmissionDirection across the X axis."
#[test]
fn a_spread_goes_to_both_sides() {
	let directions = directions(45.0, 0.0);
	let side: Vec<f32> = directions.iter().map(|direction| if direction.x.abs() > direction.z.abs() { direction.x } else { direction.z }).collect();
	let (left, right) = (side.iter().filter(|&&side| side < 0.0).count(), side.iter().filter(|&&side| side > 0.0).count());
	assert!(left > 200 && right > 200, "{left} and {right}");
	let angles: Vec<f32> = directions.iter().map(from_up).collect();
	assert!(angles.iter().all(|&angle| angle <= 45.1) && angles.iter().any(|&angle| angle < 2.0) && angles.iter().any(|&angle| angle > 43.0));
}

// How many there are

/// The ages of an emitter's particles after `time` seconds.
fn ages(builder: InstanceBuilder, actions: Vec<Action>, time: f32) -> Vec<f32> {
	played(builder, 0.0, actions, time).iter().map(|particle| particle.age).collect()
}

fn steady() -> InstanceBuilder {
	jet().with_property("Rate", 20.0f32).with_property("Lifetime", both(1.0))
}

/// ParticleEmitter.Enabled: "Setting this to false stops further particles from spawning, but any existing particles remain active until they
/// expire."
#[test]
fn a_disabled_emitter_keeps_its_particles_until_they_expire() {
	let of = |time: f32| ages(steady(), vec![Action { enabled: Some(false), ..on_jet(1.5) }], time);
	let left = of(2.0);
	assert!((8..=12).contains(&left.len()) && left.iter().all(|&age| age > 0.47), "{left:?}");
	assert!(of(2.6).is_empty());
	assert!(ages(steady().with_property("Enabled", false), Vec::new(), 1.0).is_empty());
}

/// "If you want to clear all particles from a disabled emitter, call Clear(). Then, if desired, call Emit() on the emitter to emit and render
/// particles."
#[test]
fn a_cleared_and_disabled_emitter_still_emits_on_call() {
	let actions = || vec![Action { enabled: Some(false), clear: true, ..on_jet(1.5) }, Action { emit: Some(Emit::Count(6)), ..on_jet(1.8) }];
	assert!(ages(steady(), actions(), 1.7).is_empty());
	let emitted = ages(steady(), actions(), 2.0);
	assert!(emitted.len() == 6 && emitted.iter().all(|age| (age - 0.2).abs() < 0.04), "{emitted:?}");
}

/// ParticleEmitter:Clear(): "This method instantly clears all existing particles that have been emitted by the ParticleEmitter through its natural
/// emission or via Emit()."
#[test]
fn clear_removes_every_particle() {
	let actions = |clear: bool| {
		let mut actions = vec![Action { emit: Some(Emit::Count(9)), ..on_jet(1.2) }];
		actions.extend(clear.then(|| Action { clear: true, ..on_jet(1.5) }));
		actions
	};
	let (kept, cleared) = (ages(steady(), actions(false), 1.6), ages(steady(), actions(true), 1.6));
	assert!(kept.len() > 25 && cleared.len() <= 3 && cleared.iter().all(|&age| age < 0.12), "{} and {cleared:?}", kept.len());
	// calls of one frame count in their order: a burst just emitted is cleared, one emitted after the clear stays
	let burst = || Action { emit: Some(Emit::Count(9)), ..on_jet(1.2) };
	let clear = || Action { clear: true, ..on_jet(1.2) };
	let still = || steady().with_property("Enabled", false);
	assert!(ages(still(), vec![burst(), clear()], 1.4).is_empty());
	assert_eq!(ages(still(), vec![clear(), burst()], 1.4).len(), 9);
	assert_eq!(ages(still(), vec![burst(), clear(), burst()], 1.4).len(), 9);
}

// The place holds the emitters frozen at TimeScale 0. Replay all eighteen bursts at birth,
// including the eight shape cells and the smaller Squash burst, then clear only the last cell.
pub(super) fn particle_audit(clear: bool) -> Playback {
	let mut actions = Vec::new();
	for cell in 1..=18 {
		let part = if cell == 1 { "Part".to_owned() } else { format!("Part~{cell}") };
		let count = match cell {
			5..=12 => 200,
			13 => 10,
			_ => 20,
		};
		let target = format!("Workspace.StudioHarnessScene.{part}.ParticleEmitter");
		actions.push(Action { target, emit: Some(Emit::Count(count)), ..Default::default() });
	}
	if clear {
		let target = actions.last().unwrap().target.clone();
		actions.push(Action { target, clear: true, ..Default::default() });
	}
	Playback { actions, ..Default::default() }
}

/// Decides "ParticleEmitter:Clear() after Emit". Points at the last burst's centre, left, right and above it.
/// Studio 0.751.0.7511587, studio-automation 3d-draw/audit-particles/2026-12-18-144153-0c6a17, three takes alike.
/// Needs Roblox's default sky from an install.
#[test]
fn clear_removes_the_burst_in_the_recorded_picture() {
	static CLEARED: Shot = Shot::installed("audit-particles", [0.0, 44.386, 52.898], [0.0; 3], 50.0).with_playback(|| particle_audit(true));
	let points = [
		([1440, 1039], [35.625, 44.25, 63.75]),
		([1415, 1039], [36.1875, 45.0, 64.0]),
		([1465, 1039], [34.9375, 43.8125, 62.625]),
		([1440, 1022], [35.0, 44.0, 63.5]),
	];
	static CONTROL: Shot = Shot::installed("audit-particles", [0.0, 44.386, 52.898], [0.0; 3], 50.0).with_playback(|| particle_audit(false));
	CONTROL.check_control(&points);
	CLEARED.shows(&points);
}

/// ParticleEmitter:Emit(): "This method will cause the ParticleEmitter to instantly emit the given number of particles."
#[test]
fn emit_sends_the_given_number_at_once() {
	for count in [1u32, 16, 150] {
		let emitted = ages(steady().with_property("Enabled", false), vec![Action { emit: Some(Emit::Count(count)), ..on_jet(0.5) }], 0.7);
		assert!(emitted.len() == count as usize && emitted.iter().all(|&age| age == emitted[0]), "{count}: {emitted:?}");
	}
}

/// ParticleEmitter.Rate: "Determines the number of particles emitted per second."; the guide: "The Rate property sets the number of particles that
/// emit per second."
#[test]
fn rate_is_particles_a_second() {
	for rate in [4.0f32, 20.0, 110.0] {
		let count = ages(jet().with_property("Rate", rate).with_property("Lifetime", both(10.0)), Vec::new(), 3.0).len() as f32;
		assert!((count - 3.0 * rate).abs() <= 0.03 * rate + 1.5, "Rate {rate} for 3 s: {count}");
	}
}

/// "The Rate property determines how many particles are emitted per second while the emitter is Enabled."
#[test]
fn rate_counts_only_while_enabled() {
	let switch = |at: f32, enabled: bool| Action { enabled: Some(enabled), ..on_jet(at) };
	let count = ages(jet().with_property("Rate", 30.0f32).with_property("Lifetime", both(10.0)), vec![switch(1.0, false), switch(2.0, true)], 3.0).len();
	assert!((57..=61).contains(&count), "1 s on, 1 s off, 1 s on: {count}");
}

/// Particle emitters guide: "A single particle emitter can create up to 400 particles per second (100 per second on mobile)."
#[test]
fn an_emitter_makes_at_most_400_a_second() {
	let count = |rate: f32| ages(jet().with_property("Rate", rate).with_property("Lifetime", both(5.0)), Vec::new(), 1.0).len();
	assert!((390..=402).contains(&count(400.0)) && count(400.0) == count(1000.0) && count(400.0) == count(5000.0), "{} and {}", count(400.0), count(5000.0));
}

/// Particle emitters guide: "A single emitter can create a limited number of particles per second (see Rate), so heavier rain or a larger area
/// requires many parts with emitters arranged in a grid over the desired area."
#[test]
fn more_emitters_make_more_than_one_can() {
	let made = |count: usize| {
		let mut model = ModelBuilder::new("Docs");
		for index in 0..count {
			let holder = model.part(&PartSpec { name: format!("Holder{index}"), cframe: at(5.0 * index as f32, 0.0, 0.0), ..Default::default() });
			model.child(holder, jet().with_property("Rate", 900.0f32).with_property("Lifetime", both(1.0)));
		}
		all(&extract(&model.into_document()).particles).len()
	};
	let (one, two) = (made(1), made(2));
	assert!((399..=401).contains(&one) && (798..=802).contains(&two), "{one} and {two}");
}

/// The share of 1000 particles still there after `age` seconds.
fn alive(min: f32, max: f32, age: f32) -> f32 {
	burst(emitter(None, jet().with_property("Lifetime", NumberRange::new(min, max))), age, 1000).len() as f32 / 1000.0
}

/// ParticleEmitter.Lifetime: "The Lifetime property defines the maximum and minimum ages for newly emitted particles."
#[test]
fn lifetime_is_between_its_ends() {
	assert!(alive(1.0, 3.0, 0.99) == 1.0 && alive(1.0, 3.0, 3.01) == 0.0);
}

/// "Defines a random range of ages for newly emitted particles.", the Lifetime property's: as many die in each part of the range.
#[test]
fn lifetimes_are_spread_over_their_range() {
	for (age, left) in [(1.5f32, 0.75f32), (2.0, 0.5), (2.5, 0.25)] {
		assert!((alive(1.0, 3.0, age) - left).abs() < 0.05, "{age} s: {}", alive(1.0, 3.0, age));
	}
}

/// Particle emitters guide: "You can set this property either as a consistent value, or provide a Min and Max range from which a random lifetime
/// will be chosen for each particle."
#[test]
fn one_lifetime_is_every_particles() {
	assert!(alive(2.0, 2.0, 1.98) == 1.0 && alive(2.0, 2.0, 2.02) == 0.0);
	assert!(alive(1.0, 2.0, 1.98) < 0.1);
}

/// Particle emitters guide: "Particles have a maximum lifetime of 20 seconds."
#[test]
fn no_particle_lives_past_20_seconds() {
	assert!(alive(60.0, 60.0, 19.9) == 1.0 && alive(60.0, 60.0, 20.1) == 0.0);
}

/// Particle emitters guide: "Lifetime values higher than this will be internally capped at 20.": half way through a capped life is 10 seconds.
#[test]
fn a_longer_lifetime_counts_as_20() {
	let opacity = |lifetime: f32, age: f32| burst(emitter(None, jet().with_property("Lifetime", both(lifetime)).with_property("Transparency", numbers(&[(0.0, 0.0), (1.0, 1.0)]))), age, 1)[0].opacity;
	for age in [5.0f32, 10.0, 15.0] {
		assert!((opacity(50.0, age) - (1.0 - age / 20.0)).abs() < 0.005 && opacity(50.0, age) == opacity(20.0, age), "{age} s: {}", opacity(50.0, age));
	}
}

// Flipbooks

/// A still particle's flipbook cell (left, top, width, height in its texture) `age` seconds into a life of 20, at 10 frames a second.
fn cell_at(builder: InstanceBuilder, age: f32) -> [f32; 4] {
	let emitter = emitter(None, builder.with_property("Speed", both(0.0)).with_property("Lifetime", both(20.0)).with_property("FlipbookFramerate", both(10.0)).with_property("FlipbookBlendFrames", false));
	let quad = drawn(&emitter, &burst(emitter.clone(), age, 1), &seen_from(Vec3::Z * 20.0, Vec3::ZERO))[0];
	let (top_left, bottom_right) = (quad[0].uv, quad[2].uv);
	[top_left[0], top_left[1], bottom_right[0] - top_left[0], bottom_right[1] - top_left[1]]
}

/// Every frame of a layout of `columns` by `rows` shows its own cell once, and then the first one again.
fn plays_a_grid(builder: impl Fn() -> InstanceBuilder, columns: u32, rows: u32) {
	let count = columns * rows;
	let mut seen = std::collections::BTreeSet::new();
	for frame in 0..count {
		let [left, top, width, height] = cell_at(builder(), (frame as f32 + 0.5) / 10.0);
		assert!((width - 1.0 / columns as f32).abs() < 1e-5 && (height - 1.0 / rows as f32).abs() < 1e-5, "frame {frame}: {width} x {height}");
		seen.insert(((left * columns as f32).round() as u32, (top * rows as f32).round() as u32));
	}
	assert_eq!(seen.len(), count as usize, "each cell once");
	assert!(seen.iter().all(|&(column, row)| column < columns && row < rows));
	assert_eq!(cell_at(builder(), (count as f32 + 0.5) / 10.0), cell_at(builder(), 0.05), "then the first again");
}

fn layout(layout: u32) -> InstanceBuilder {
	jet().with_property("FlipbookLayout", Enum::from_u32(layout))
}

/// ParticleFlipbookLayout.None: "Disable flipbook features and use the texture as a single static texture over the particle's lifetime."
#[test]
fn without_a_layout_the_texture_is_whole() {
	for age in [0.05f32, 1.0, 7.3, 19.0] {
		assert_eq!(cell_at(layout(0), age), [0.0, 0.0, 1.0, 1.0]);
	}
}

/// ParticleFlipbookLayout.Grid2x2: "2×2 frames for a 4-frame animation."
#[test]
fn a_2x2_layout_has_4_frames() {
	plays_a_grid(|| layout(1), 2, 2);
}

/// ParticleFlipbookLayout.Grid4x4: "4×4 frames for a 16-frame animation."
#[test]
fn a_4x4_layout_has_16_frames() {
	plays_a_grid(|| layout(2), 4, 4);
}

/// ParticleFlipbookLayout.Grid8x8: "8×8 frames for a 64-frame animation."
#[test]
fn an_8x8_layout_has_64_frames() {
	plays_a_grid(|| layout(3), 8, 8);
}

/// ParticleFlipbookLayout.Custom: "A custom grid size defined by FlipbookSizeX and FlipbookSizeY."
#[test]
fn a_custom_layout_has_its_own_grid() {
	plays_a_grid(|| layout(4).with_property("FlipbookSizeX", 5i32).with_property("FlipbookSizeY", 3i32), 5, 3);
}

/// ParticleEmitter.FlipbookLayout: "Determines the layout of the flipbook texture.": one texture's pieces by its layout.
#[test]
fn the_layout_divides_the_texture() {
	let studio = Studio::new("flipbook-layout");
	let (whole, first) = (sheet_picture(&studio, 0, &[]), sheet_picture(&studio, 1, &[]));
	let corners = [(40, 40), (56, 40), (40, 56), (56, 56)];
	let colors = |picture: &[u8]| corners.map(|(x, y)| rgb(picture, x, y).map(|channel| channel > 100));
	assert_eq!(colors(&whole), [[true, false, false], [false, true, false], [false, false, true], [true, true, true]]);
	assert_eq!(colors(&first), [[true, false, false]; 4]);
}

/// ParticleEmitter.FlipbookSizeX: "Defines the number of horizontal frames in a custom flipbook layout."
#[test]
fn flipbook_size_x_is_the_columns() {
	for columns in [1i32, 3, 7] {
		let [_, _, width, height] = cell_at(layout(4).with_property("FlipbookSizeX", columns).with_property("FlipbookSizeY", 2i32), 0.05);
		assert!((width - 1.0 / columns as f32).abs() < 1e-5 && (height - 0.5).abs() < 1e-5, "{columns}: {width} x {height}");
	}
}

/// Pictures of a particle with a 2 x 2 sheet of red, green, blue and white, its first frame still, for a layout and the custom sizes set on it.
fn sheet_picture(studio: &Studio, grid: u32, sizes: &[(&str, i32)]) -> Vec<u8> {
	let sheet: Vec<[u8; 4]> = (0..256).map(|index| [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255; 4]][(index % 16) / 8 + 2 * (index / 128)]).collect();
	let mut builder = layout(grid).with_property("Texture", studio.image("sheet", 16, &sheet)).with_property("LightInfluence", 0.0f32).with_property("FlipbookFramerate", both(0.0));
	for &(property, size) in sizes {
		builder = builder.with_property(property, size);
	}
	studio.picture(&one(builder, dark), 0.0)
}

/// One custom size changes a Custom layout's picture and none of the other layouts'.
fn applies_to_custom_alone(property: &'static str, other: &'static str) {
	let studio = Studio::new(&format!("particle-{property}"));
	for grid in 0..4 {
		assert!(sheet_picture(&studio, grid, &[]) == sheet_picture(&studio, grid, &[(property, 4)]), "{property} at layout {grid}");
	}
	let custom = |size: i32| sheet_picture(&studio, 4, &[(other, 2), (property, size)]);
	assert!(custom(1) != custom(2), "{property} at layout Custom");
}

/// ParticleEmitter.FlipbookSizeX: "This property only applies when FlipbookLayout is set to Custom."
#[test]
fn flipbook_size_x_needs_the_custom_layout() {
	applies_to_custom_alone("FlipbookSizeX", "FlipbookSizeY");
}

/// ParticleEmitter.FlipbookSizeY: "This property only applies when FlipbookLayout is set to Custom."
#[test]
fn flipbook_size_y_needs_the_custom_layout() {
	applies_to_custom_alone("FlipbookSizeY", "FlipbookSizeX");
}

/// "This property only applies when FlipbookLayout is set to Custom", the custom grid's columns and rows both.
#[test]
fn a_custom_size_needs_the_custom_layout() {
	for (grid, size) in [(0u32, 1.0f32), (1, 0.5), (2, 0.25), (3, 0.125)] {
		let [_, _, width, height] = cell_at(layout(grid).with_property("FlipbookSizeX", 5i32).with_property("FlipbookSizeY", 3i32), 0.05);
		assert!((width - size).abs() < 1e-5 && (height - size).abs() < 1e-5, "layout {grid}: {width} x {height}");
	}
}

/// ParticleEmitter.FlipbookSizeY: "Defines the number of vertical frames in a custom flipbook layout."
#[test]
fn flipbook_size_y_is_the_rows() {
	for rows in [1i32, 3, 7] {
		let [_, _, width, height] = cell_at(layout(4).with_property("FlipbookSizeX", 2i32).with_property("FlipbookSizeY", rows), 0.05);
		assert!((width - 0.5).abs() < 1e-5 && (height - 1.0 / rows as f32).abs() < 1e-5, "{rows}: {width} x {height}");
	}
}

/// The frames `count` particles of a 4 x 4 sheet show `age` seconds into a life of `lifetime`: frame, next and the blend towards it.
fn frames(builder: InstanceBuilder, lifetime: f32, age: f32, count: u32) -> Vec<(u32, u32, f32)> {
	burst(emitter(None, builder.with_property("FlipbookLayout", Enum::from_u32(2)).with_property("Lifetime", both(lifetime))), age, count).iter().map(|particle| particle.frames).collect()
}

fn mode(mode: u32) -> InstanceBuilder {
	jet().with_property("FlipbookMode", Enum::from_u32(mode)).with_property("FlipbookFramerate", both(10.0)).with_property("FlipbookBlendFrames", false)
}

/// The frame showing during each tenth of a second.
fn run(builder: impl Fn() -> InstanceBuilder, lifetime: f32, steps: u32) -> Vec<u32> {
	(0..steps).map(|step| frames(builder(), lifetime, (step as f32 + 0.5) / 10.0, 1)[0].0).collect()
}

/// ParticleFlipbookMode.Loop: "Continuously play through all frames, starting back at the first frame after playing the last."
#[test]
fn loop_starts_over_after_the_last_frame() {
	assert_eq!(run(|| mode(0), 10.0, 40), (0..40).map(|step| step % 16).collect::<Vec<_>>());
}

/// ParticleFlipbookMode.OneShot: "Play through the animation only once across the particle's lifetime. With this setting, the FlipbookFramerate
/// property doesn't apply; instead, the framerate is determined by the particle's Lifetime divided evenly by the number of frames in the
/// animation."
#[test]
fn one_shot_spreads_the_frames_over_the_life() {
	for lifetime in [1.6f32, 8.0] {
		let seen: Vec<u32> = (0..16).map(|frame| frames(mode(1), lifetime, (frame as f32 + 0.5) / 16.0 * lifetime, 1)[0].0).collect();
		assert_eq!(seen, (0..16).collect::<Vec<_>>(), "a life of {lifetime} s");
	}
}

/// "OneShot animations are useful for clear non-repeating animations, such as an explosion that creates a puff of smoke and then fades out.": no
/// frame comes back, however long the life.
#[test]
fn one_shot_never_repeats() {
	let seen: Vec<u32> = (0..200).map(|step| frames(mode(1), 20.0, (step as f32 + 0.5) / 10.0, 1)[0].0).collect();
	assert!(seen.windows(2).all(|pair| pair[1] >= pair[0]) && seen[0] == 0 && seen[199] == 15);
}

/// ParticleFlipbookMode.PingPong: "Play from the first to the last frame, then in reverse from the last to the first, repeating throughout the
/// Lifetime of the particle."
#[test]
fn ping_pong_plays_there_and_back() {
	let seen = run(|| mode(2), 15.0, 90);
	assert_eq!(seen[..16], (0..16).collect::<Vec<_>>());
	assert!(seen.windows(2).all(|pair| pair[0].abs_diff(pair[1]) <= 1), "a frame at a time");
	let turns: Vec<u32> = seen.windows(3).filter(|three| three[0] == three[2] || three[1] == three[2]).map(|three| three[1]).collect();
	assert!(turns.len() >= 4 && turns.iter().all(|&frame| frame == 0 || frame == 15), "turning at the ends alone: {turns:?}");
}

/// ParticleFlipbookMode.Random: the frames come in no set order, and each particle has its own.
#[test]
fn random_plays_each_particle_its_own_way() {
	let particles = 40;
	let steps: Vec<Vec<(u32, u32, f32)>> = (0..32).map(|step| frames(mode(3), 10.0, (step as f32 + 0.5) / 10.0, particles)).collect();
	let order = |particle: usize| steps.iter().map(|step| step[particle].0).collect::<Vec<_>>();
	let in_order = (0..particles as usize).filter(|&particle| order(particle).windows(2).all(|pair| pair[1] == (pair[0] + 1) % 16)).count();
	assert!(in_order <= 2, "{in_order} play the sheet in order");
	let distinct: std::collections::BTreeSet<Vec<u32>> = (0..particles as usize).map(order).collect();
	assert!(distinct.len() > 20, "{} orders", distinct.len());
	let seen: std::collections::BTreeSet<u32> = (0..particles as usize).flat_map(order).collect();
	assert_eq!(seen.len(), 16, "every frame comes up");
}

/// "Random — Play the frames in a random order, blending/crossfading from one frame to the next."
#[test]
fn random_crossfades_to_the_next_frame() {
	let at = |age: f32| frames(mode(3).with_property("FlipbookBlendFrames", true), 10.0, age, 30);
	let (early, later) = (at(1.02), at(1.06));
	for (early, later) in early.iter().zip(&later) {
		let grown = later.2 - early.2;
		// on towards the same next frame, or already fading from it to the one after
		assert!((early.0, early.1) == (later.0, later.1) && (grown - 0.4).abs() < 1e-3 || later.0 == early.1 && (grown + 0.6).abs() < 1e-3, "{early:?} then {later:?}");
	}
}

/// ParticleEmitter.FlipbookMode: "Determines the type of the flipbook animation."
#[test]
fn the_mode_sets_what_follows_the_last_frame() {
	let after = |kind: u32| run(|| mode(kind), 10.0, 18)[17];
	assert_eq!((after(0), after(2)), (1, 13));
	assert!(after(1) < 16 && run(|| mode(1), 1.8, 18)[17] == 15);
}

/// "The FlipbookFramerate property determines how fast the flipbook texture animates in frames per second."
#[test]
fn flipbook_framerate_is_frames_a_second() {
	for framerate in [2.0f32, 7.0, 24.0] {
		for step in 0..12 {
			let age = (step as f32 + 0.5) / framerate;
			assert_eq!(frames(mode(0).with_property("FlipbookFramerate", both(framerate)), 10.0, age, 1)[0].0, step, "{framerate} a second, {age} s");
		}
	}
}

/// ParticleEmitter.FlipbookBlendFrames: "Determines whether the flipbook frames are blended between."
#[test]
fn flipbook_frames_blend_or_not() {
	let studio = Studio::new("flipbook-blend");
	let sheet: Vec<[u8; 4]> = (0..256).map(|index| if index % 16 < 8 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
	let sheet = studio.image("sheet", 16, &sheet);
	// (two columns, half way from the first frame to the second)
	let of = |blend: bool| {
		let builder = layout(4).with_property("FlipbookSizeX", 2i32).with_property("FlipbookSizeY", 1i32).with_property("Texture", sheet.clone()).with_property("LightInfluence", 0.0f32).with_property("FlipbookFramerate", both(1.0)).with_property("FlipbookBlendFrames", blend);
		shown(&studio, builder, 0.0, dark).0
	};
	let (blended, swapped) = (of(true), of(false));
	assert!(blended[0] > 50 && blended[2] > 50 && swapped[0] > 100 && swapped[2] < 10, "{blended:?} and {swapped:?}");
}

/// "The FlipbookBlendFrames property determines whether the frames in the flipbook texture are blended between using a linear crossfade, or
/// swapped instantly."
#[test]
fn flipbook_frames_crossfade_linearly() {
	for (age, frame, blend) in [(0.3f32, 3u32, 0.0f32), (0.325, 3, 0.25), (0.35, 3, 0.5), (0.375, 3, 0.75)] {
		let (first, next, share) = frames(mode(0).with_property("FlipbookBlendFrames", true), 10.0, age + 1e-5, 1)[0];
		assert!(first == frame && next == frame + 1 && (share - blend).abs() < 2e-3, "{age} s: {first} to {next} by {share}");
		assert_eq!(frames(mode(0), 10.0, age + 1e-3, 1)[0].2, 0.0);
	}
}

/// ParticleEmitter.FlipbookStartRandom: "determines whether each particle begins at a random frame of the animation instead of always starting at
/// the first frame. One use case is to enable this property and also set FlipbookFramerate to zero, causing each emitted particle to be a static
/// frame chosen randomly from the flipbook texture."
#[test]
fn a_random_start_without_a_framerate_is_a_random_still() {
	let of = |random: bool, age: f32| frames(mode(0).with_property("FlipbookFramerate", both(0.0)).with_property("FlipbookStartRandom", random), 10.0, age, 400).iter().map(|frame| frame.0).collect::<Vec<_>>();
	assert!(of(false, 0.1).iter().all(|&frame| frame == 0));
	let stills = of(true, 0.1);
	assert_eq!(stills, of(true, 8.0), "still");
	for frame in 0..16 {
		let share = stills.iter().filter(|&&still| still == frame).count();
		assert!((8..=48).contains(&share), "frame {frame}: {share} of 400: {stills:?}");
	}
}

/// ParticleEmitter.FlipbookIncompatible: "The error message to display if the Texture is incompatible for a flipbook. The flipbook texture size
/// must be an exact multiple of the flipbook layout size."
#[test]
fn a_texture_that_does_not_fit_its_flipbook_is_reported() {
	let studio = Studio::new("flipbook-unfit");
	// 16 x 16 pixels
	let texture = studio.flat("white", [255; 4]);
	let messages = |columns: i32, rows: i32| {
		let scene = one(layout(4).with_property("FlipbookSizeX", columns).with_property("FlipbookSizeY", rows).with_property("Texture", texture.clone()), dark);
		studio.missing(&scene).into_iter().filter(|message| message.contains("flipbook")).collect::<Vec<_>>()
	};
	for (columns, rows) in [(1, 1), (2, 2), (4, 4), (8, 2), (16, 16)] {
		assert!(messages(columns, rows).is_empty(), "{columns} x {rows}");
	}
	for (columns, rows) in [(3, 2), (2, 5), (7, 7)] {
		let messages = messages(columns, rows);
		assert!(messages.len() == 1 && messages[0].contains("Jet") && messages[0].contains("multiple"), "{columns} x {rows}: {messages:?}");
	}
}

// Shapes

/// Where 2000 particles leave a 4-stud cube with a shape and which way, in studs from its middle.
fn starts(builder: InstanceBuilder) -> Vec<(Vec3, Vec3)> {
	burst(emitter(Some(Vec3::splat(4.0)), builder.with_property("Speed", both(5.0)).with_property("Lifetime", both(4.0))), 0.0, 2000).iter().map(|particle| (particle.position, particle.velocity.normalize())).collect()
}

fn shape(shape: u32) -> InstanceBuilder {
	jet().with_property("Shape", Enum::from_u32(shape))
}

/// How far from the axis along `axis` a point is.
fn off(axis: Vec3, point: Vec3) -> f32 {
	(point - axis * point.dot(axis)).length()
}

fn farthest(starts: &[(Vec3, Vec3)], measure: impl Fn(Vec3) -> f32) -> f32 {
	starts.iter().map(|&(point, _)| measure(point)).fold(f32::MIN, f32::max)
}

/// The axis a cylinder of these starts runs along: the one nothing is farther from than its radius.
fn cylinder_axis(starts: &[(Vec3, Vec3)]) -> Vec3 {
	let axes: Vec<Vec3> = Vec3::AXES.into_iter().filter(|&axis| farthest(starts, |point| off(axis, point)) < 2.001).collect();
	assert_eq!(axes.len(), 1, "round about one axis: {axes:?}");
	axes[0]
}

/// ParticleEmitterShape.Box: particles leave from all of a box, its corners too.
#[test]
fn a_box_emits_from_its_corners() {
	let starts = starts(shape(0));
	assert!(farthest(&starts, |point| point.abs().max_element()) <= 2.001);
	for corner in 0..8 {
		let corner = Vec3::new(if corner & 1 == 0 { -2.0 } else { 2.0 }, if corner & 2 == 0 { -2.0 } else { 2.0 }, if corner & 4 == 0 { -2.0 } else { 2.0 });
		assert!(starts.iter().any(|(point, _)| point.distance(corner) < 0.9), "near {corner}");
	}
}

/// ParticleEmitterShape.Sphere: particles leave from a ball as wide as the part, every way.
#[test]
fn a_sphere_emits_from_a_ball() {
	let starts = starts(shape(1));
	let reach = farthest(&starts, Vec3::length);
	assert!(reach <= 2.001 && reach > 1.9, "{reach}");
	for side in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z] {
		assert!(starts.iter().any(|&(point, way)| point.dot(side) > 1.7 && way.dot(side) > 0.8), "out to {side}");
	}
}

/// ParticleEmitterShape.Cylinder: particles leave from a cylinder as wide and long as the part.
#[test]
fn a_cylinder_emits_from_a_round_one() {
	let starts = starts(shape(2));
	let axis = cylinder_axis(&starts);
	assert!(farthest(&starts, |point| point.dot(axis)) > 1.9 && farthest(&starts, |point| -point.dot(axis)) > 1.9 && farthest(&starts, |point| off(axis, point)) > 1.9);
	// as wide at both ends
	for end in [-1.0f32, 1.0] {
		let there: Vec<(Vec3, Vec3)> = starts.iter().copied().filter(|(point, _)| point.dot(axis) * end > 1.5).collect();
		assert!(farthest(&there, |point| off(axis, point)) > 1.85);
	}
}

/// ParticleEmitterShape.Disc: particles leave from a round across the EmissionDirection, along it.
#[test]
fn a_disc_emits_from_a_round() {
	for (face, normal) in [(0u32, Vec3::X), (1, Vec3::Y), (5, Vec3::NEG_Z)] {
		let starts = starts(shape(3).with_property("EmissionDirection", Enum::from_u32(face)).with_property("ShapeStyle", Enum::from_u32(1)));
		let reach = farthest(&starts, |point| off(normal, point));
		assert!(reach <= 2.001 && reach > 1.9, "{reach}");
		assert!(starts.iter().all(|(point, way)| (point.dot(normal) - starts[0].0.dot(normal)).abs() < 1e-3 && way.distance(normal) < 1e-3), "flat, along {normal}");
		assert!(starts.iter().any(|&(point, _)| off(normal, point) < 0.3), "closed");
	}
}

/// ParticleEmitter.Shape: "Sets the shape of the emitter to either a box, sphere, cylinder, or disc.": the share of the cube's starts outside the
/// ball that fits it tells them apart.
#[test]
fn the_shape_sets_where_particles_leave() {
	let outside = |kind: u32| starts(shape(kind)).iter().filter(|(point, _)| point.length() > 2.001).count() as f32 / 2000.0;
	// a box leaves 1 - pi/6 of itself outside its ball, a cylinder 1/3, a sphere none
	assert!((outside(0) - 0.476).abs() < 0.04 && outside(1) == 0.0 && (outside(2) - 1.0 / 3.0).abs() < 0.04, "{} {} {}", outside(0), outside(1), outside(2));
}

/// How many of a sphere's particles leave away from its middle.
fn outwards(in_out: u32) -> f32 {
	let starts = starts(shape(1).with_property("ShapeStyle", Enum::from_u32(1)).with_property("ShapeInOut", Enum::from_u32(in_out)));
	assert!(starts.iter().all(|(point, way)| point.normalize().dot(*way).abs() > 0.9), "along the radius");
	starts.iter().filter(|(point, way)| point.dot(*way) > 0.0).count() as f32 / 2000.0
}

/// ParticleEmitterShapeInOut.Outward: "Particles emit away from the shape."
#[test]
fn outward_particles_leave_the_shape() {
	assert_eq!(outwards(0), 1.0);
}

/// ParticleEmitterShapeInOut.Inward: "Particles emit toward the shape."
#[test]
fn inward_particles_go_into_the_shape() {
	assert_eq!(outwards(1), 0.0);
}

/// ParticleEmitterShapeInOut.InAndOut: particles randomly behave as both.
#[test]
fn in_and_out_particles_go_both_ways() {
	assert!((outwards(2) - 0.5).abs() < 0.05, "{}", outwards(2));
}

/// ParticleEmitter.ShapeInOut: "Sets whether particles emit outward only, inward only, or in both directions.": a cylinder's too, about its axis.
#[test]
fn shape_in_out_turns_a_cylinders_particles() {
	let share = |in_out: u32| {
		let starts = starts(shape(2).with_property("ShapeInOut", Enum::from_u32(in_out)));
		let axis = cylinder_axis(&starts);
		starts.iter().filter(|(point, way)| (*point - axis * point.dot(axis)).dot(*way) > 0.0).count() as f32 / 2000.0
	};
	assert!(share(0) > 0.999 && share(1) < 0.001 && (share(2) - 0.5).abs() < 0.05, "{} {} {}", share(0), share(1), share(2));
}

/// ParticleEmitterShapeStyle.Volume: "Particles emit anywhere within the shape."
#[test]
fn a_volume_emits_from_its_inside() {
	for kind in [0, 1, 2] {
		let starts = starts(shape(kind).with_property("ShapeStyle", Enum::from_u32(0)));
		let (inner, outer) = (starts.iter().filter(|(point, _)| point.length() < 1.0).count(), starts.iter().filter(|(point, _)| point.length() > 1.5).count());
		assert!(inner > 50 && outer > 500, "shape {kind}: {inner} and {outer}");
	}
}

/// ParticleEmitterShapeStyle.Surface: "Particles only emit from the outside of the shape."; ParticleEmitter.ShapeStyle: "Sets particle emission
/// to either volumetric or surface-only emission."
#[test]
fn a_surface_emits_from_its_outside() {
	let style = |kind: u32| starts(shape(kind).with_property("ShapeStyle", Enum::from_u32(1)));
	assert!(style(0).iter().all(|(point, _)| (point.abs().max_element() - 2.0).abs() < 1e-3), "a box's");
	assert!(style(1).iter().all(|(point, _)| point.length() > 1.9), "a sphere's");
	let cylinder = style(2);
	let axis = cylinder_axis(&cylinder);
	assert!(cylinder.iter().all(|(point, _)| (off(axis, *point) - 2.0).abs() < 1e-3), "a cylinder's");
}

/// ParticleEmitter.ShapePartial: "For cylinders, it specifies the top radius proportion. A value of 0 means the top of the cylinder has zero
/// radius, making it a cone. A value of 1 means the cylinder has no deformation." And "For spheres, [...] a value of 0.5 means particles emit from
/// a half-dome; a value of 0 means particles only emit from a single point at the north pole."
#[test]
fn shape_partial_makes_cones_and_domes() {
	let surface = |kind: u32, partial: f32| starts(shape(kind).with_property("ShapeStyle", Enum::from_u32(1)).with_property("ShapePartial", partial));
	let axis = cylinder_axis(&surface(2, 1.0));
	for partial in [0.0f32, 0.5] {
		let cone = surface(2, partial);
		// the end its radius shrinks to ShapePartial of
		let top = if farthest(&cone.iter().copied().filter(|(point, _)| point.dot(axis) > 1.5).collect::<Vec<_>>(), |point| off(axis, point)) < 1.5 { axis } else { -axis };
		for (point, _) in &cone {
			let along = (point.dot(top) + 2.0) / 4.0;
			assert!((off(axis, *point) - 2.0 * (1.0 + (partial - 1.0) * along)).abs() < 1e-2, "ShapePartial {partial}, {along} along: {}", off(axis, *point));
		}
	}
	let dome = surface(1, 0.5);
	let pole = Vec3::AXES.into_iter().flat_map(|axis| [axis, -axis]).find(|&side| dome.iter().all(|(point, _)| point.dot(side) > -1e-3)).expect("a half of the sphere");
	assert!(farthest(&dome, |point| point.dot(pole)) > 1.9 && farthest(&dome, |point| off(pole, point)) > 1.9);
	let point = surface(1, 0.0);
	assert!(point.iter().all(|(at, _)| at.distance(pole * 2.0) < 1e-2), "a point at the pole: {}", point[0].0);
}

/// "Values between 0 and 1 emit from an annulus with a certain thickness.", a disc's. The guide's pictures show 0.5 as a ring from half the radius
/// out and 0.1 as a thin one, as "ShapePartial inversely multiplies the inner radius of the disc"; the class's page has 0 and 1 the other way
/// round.
#[test]
fn a_partial_disc_is_a_ring() {
	let rim = |partial: f32| {
		let starts = starts(shape(3).with_property("ShapePartial", partial));
		(-farthest(&starts, |point| -off(Vec3::Y, point)), farthest(&starts, |point| off(Vec3::Y, point)))
	};
	let (half, thin) = (rim(0.5), rim(0.1));
	assert!((half.0 - 1.0).abs() < 0.05 && half.1 > 1.95 && half.1 <= 2.001, "{half:?}");
	assert!(thin.0 > 1.6 && thin.1 <= 2.001, "{thin:?}");
}

// Fire, smoke, sparkles, explosions and force fields

/// An effect "Effect" in a part at the origin: its emitters as the scene has them.
fn effect(builder: InstanceBuilder) -> Vec<ParticleEmitter> {
	effect_at(builder, Vec::new(), None)
}

/// The effect's emitters at `time` of a playback with `actions` on it.
fn effect_at(builder: InstanceBuilder, actions: Vec<Action>, time: Option<f32>) -> Vec<ParticleEmitter> {
	let mut document = held(Affine3A::IDENTITY, Some(Vec3::ONE), builder.with_name("Effect")).into_document();
	match time {
		Some(time) => play(&mut document, Playback { time, actions, ..Default::default() }).particles,
		None => extract(&document).particles,
	}
}

fn on_effect(at: f32) -> Action {
	Action { at, target: "Docs.Holder.Effect".into(), ..Default::default() }
}

fn set_effect(at: f32, property: &str, value: serde_json::Value) -> Action {
	Action { set: [(property.to_string(), value)].into(), ..on_effect(at) }
}

fn all(emitters: &[ParticleEmitter]) -> Vec<Particle> {
	emitters.iter().flat_map(simulate).collect()
}

/// A new effect's particles 2 s in, and those of one whose Enabled is false from the start.
fn enabled_and_not(class: &str) -> (usize, usize) {
	let of = |enabled: bool| all(&effect_at(InstanceBuilder::new(class).with_property("Enabled", enabled), Vec::new(), Some(2.0))).len();
	(of(true), of(false))
}

/// The ages of an effect's particles `after` seconds after it was switched off at 3 s.
fn left(class: &str, after: f32) -> Vec<f32> {
	all(&effect_at(InstanceBuilder::new(class), vec![set_effect(3.0, "Enabled", serde_json::json!(false))], Some(3.0 + after))).iter().map(|particle| particle.age).collect()
}

/// The longest life of an effect's particles.
fn longest(class: &str) -> f32 {
	effect(InstanceBuilder::new(class)).iter().map(|emitter| emitter.lifetime.1).fold(0.0, f32::max)
}

/// A fire's outer emitter, the one of the larger particles, and its inner one.
fn fire(builder: InstanceBuilder) -> (ParticleEmitter, ParticleEmitter) {
	let mut emitters = effect(builder);
	assert_eq!(emitters.len(), 2);
	emitters.sort_by(|a, b| widest(b).total_cmp(&widest(a)));
	let inner = emitters.pop().expect("the inner");
	(emitters.pop().expect("the outer"), inner)
}

/// How wide an emitter's largest particle is drawn, in studs.
fn widest(emitter: &ParticleEmitter) -> f32 {
	let particles = simulate(emitter);
	let eye = Vec3::Z * 900.0;
	drawn_near(emitter, &particles, eye).iter().map(|quad| edges(quad).0.length().max(edges(quad).1.length())).fold(0.0, f32::max)
}

/// Every particle's quad, none thinned for being far off.
fn drawn_near(emitter: &ParticleEmitter, particles: &[Particle], eye: Vec3) -> Vec<[ParticleVertex; 6]> {
	let mut particles = particles.to_vec();
	particles.iter_mut().for_each(|particle| particle.rate = false);
	drawn(emitter, &particles, &seen_from(eye, Vec3::ZERO))
}

fn mean(particles: &[Particle], of: impl Fn(&Particle) -> f32) -> f32 {
	particles.iter().map(of).sum::<f32>() / particles.len() as f32
}

/// Fire.Color: "Determines the color of the primary (outer) flame particles. This property determines the color of the larger particles emitted by
/// a Fire object."
#[test]
fn a_fires_color_is_its_larger_particles() {
	let of = |color: [f32; 3]| fire(InstanceBuilder::new("Fire").with_property("Color", Color3::new(color[0], color[1], color[2])));
	let (red, blue) = (of([1.0, 0.0, 0.0]), of([0.0, 0.0, 1.0]));
	assert!(simulate(&red.0).iter().all(|particle| particle.color == Vec3::X) && simulate(&blue.0).iter().all(|particle| particle.color == Vec3::Z));
	assert!(simulate(&red.1).iter().zip(simulate(&blue.1)).all(|(a, b)| a.color == b.color), "not the inner ones'");
}

/// Fire.SecondaryColor: "Determines the color of the secondary (inner) flame particles. This property determines the color of the smaller
/// particles".
#[test]
fn a_fires_secondary_color_is_its_smaller_particles() {
	let of = |color: [f32; 3]| fire(InstanceBuilder::new("Fire").with_property("SecondaryColor", Color3::new(color[0], color[1], color[2])));
	let (red, blue) = (of([1.0, 0.0, 0.0]), of([0.0, 0.0, 1.0]));
	assert!(simulate(&red.1).iter().all(|particle| particle.color.x > 0.5 && particle.color.y == 0.0 && particle.color.z == 0.0));
	assert!(simulate(&blue.1).iter().all(|particle| particle.color.z > 0.5 && particle.color.x == 0.0 && particle.color.y == 0.0));
	assert!(simulate(&red.0).iter().zip(simulate(&blue.0)).all(|(a, b)| a.color == b.color), "not the outer ones'");
}

/// Fire.SecondaryColor: the inner particles have a LightEmission of 1, "so darker colors will instead cause the particles to appear transparent,
/// and black will stop rendering inner particles altogether."
#[test]
fn a_black_secondary_color_hides_a_fires_inner_particles() {
	let studio = Studio::new("fire-inner");
	let white = studio.flat("white", [255; 4]);
	let of = |level: Option<f32>| {
		let color = level.unwrap_or(0.0);
		let mut model = ModelBuilder::new("Docs");
		let holder = model.part(&PartSpec { name: "Holder".into(), transparency: 1.0, ..Default::default() });
		model.child(holder, InstanceBuilder::new("Fire").with_property("SecondaryColor", Color3::new(color, color, color)));
		let mut scene = lit(model, dark);
		scene.particles.sort_by(|a, b| widest(b).total_cmp(&widest(a)));
		scene.particles.remove(0);
		if level.is_none() {
			scene.particles.clear();
		}
		for emitter in &mut scene.particles {
			emitter.texture = Some(white.as_str().to_string());
		}
		studio.picture(&scene, 0.3)
	};
	let light = |picture: &[u8]| picture.iter().map(|&value| value as u64).sum::<u64>();
	let (none, black, dim, bright) = (of(None), of(Some(0.0)), of(Some(0.1)), of(Some(0.6)));
	assert!(none.iter().zip(&black).all(|(a, b)| a.abs_diff(*b) <= 1), "black renders nothing");
	assert!(light(&dim) > light(&none) && light(&bright) > light(&dim), "{} {} {}", light(&none), light(&dim), light(&bright));
}

/// Fire.Enabled: "Determines whether flame particles are emit."
#[test]
fn a_fire_burns_while_enabled() {
	let (on, off) = enabled_and_not("Fire");
	assert!(on > 20 && off == 0, "{on} and {off}");
}

/// Fire.Enabled: "Any particles already emitted will continue to render until their lifetime expires."
#[test]
fn a_put_out_fires_particles_burn_on() {
	let ages = left("Fire", 0.5);
	assert!(ages.len() > 20 && ages.iter().all(|&age| age > 0.47), "{} left, the youngest {:?}", ages.len(), ages.iter().copied().reduce(f32::min));
}

/// Fire.Enabled, on the class's page: "When Enabled is off, existing particles continue to render until they expire."
#[test]
fn a_put_out_fire_is_gone_after_its_particles_lives() {
	let longest = longest("Fire");
	assert!(!left("Fire", longest * 0.6).is_empty() && left("Fire", longest + 0.05).is_empty());
}

/// How fast a fire's particles leave along its part's up axis: the outer ones' and the inner ones' mean.
fn fire_speed(heat: f32) -> (f32, f32) {
	let (outer, inner) = fire(InstanceBuilder::new("Fire").with_property("Heat", heat));
	let up = |emitter: ParticleEmitter| mean(&burst(emitter, 0.0, 200), |particle| particle.velocity.y);
	(up(outer), up(inner))
}

/// Fire.Heat: "Determines the velocity at which particles are emit. [...] Positive values are in the top (+Y) direction of the parent, while negative
/// values are in the downward (-Y) direction."
#[test]
fn heat_is_how_fast_a_fire_rises() {
	let speeds = [-20.0, -5.0, 5.0, 20.0].map(fire_speed);
	assert!(speeds.windows(2).all(|pair| pair[1].0 > pair[0].0 + 0.1 && pair[1].1 > pair[0].1 + 0.1), "{speeds:?}");
	assert!(speeds[1].0 < 0.0 && speeds[1].1 < 0.0 && speeds[2].0 > 0.0 && speeds[2].1 > 0.0, "{speeds:?}");
}

/// Fire.Heat: "It is limited to the range of -25 to 25 inclusive."
#[test]
fn heat_stops_at_25() {
	assert_eq!(fire_speed(60.0), fire_speed(25.0));
	assert_eq!(fire_speed(-60.0), fire_speed(-25.0));
	assert!(fire_speed(25.0).0 > fire_speed(24.0).0);
}

/// Fire.LocalTransparencyModifier: "This property is a multiplier for the Fire object's transparency".
#[test]
fn a_fires_local_transparency_modifier_fades_it() {
	let opacity = |modifier: f32| mean(&all(&effect(InstanceBuilder::new("Fire").with_property("LocalTransparencyModifier", modifier))), |particle| particle.opacity);
	let whole = opacity(0.0);
	assert!(whole > 0.3 && (opacity(0.5) / whole - 0.5).abs() < 0.02 && opacity(1.0) == 0.0, "{whole} {} {}", opacity(0.5), opacity(1.0));
}

/// How wide a fire's flames are drawn at a Size.
fn flame(size: f32) -> f32 {
	widest(&fire(InstanceBuilder::new("Fire").with_property("Size", size)).0)
}

/// Fire.Size: "Determines the size of the flame particles."
#[test]
fn a_fires_size_is_its_flames() {
	assert!(flame(10.0) > 1.5 * flame(5.0) && flame(20.0) > 1.5 * flame(10.0), "{} {} {}", flame(5.0), flame(10.0), flame(20.0));
}

/// Fire.Size: "It must be in the range of 2 to 30."
#[test]
fn a_fires_size_stays_from_2_to_30() {
	assert!(flame(0.5) == flame(2.0) && flame(90.0) == flame(30.0) && flame(29.0) < flame(30.0) && flame(3.0) > flame(2.0));
}

/// Fire.Size: unlike a ParticleEmitter's, "the actual size of the flames will not match 1:1 with the equivalent size in studs; it is somewhat smaller."
#[test]
fn a_fires_flames_are_smaller_than_its_size() {
	for size in [2.0f32, 5.0, 12.0, 30.0] {
		let share = flame(size) / size;
		assert!(share < 0.95 && share > 0.4, "Size {size}: {share}");
	}
}

/// Smoke.Enabled: "Determines whether smoke particles emit."
#[test]
fn a_smoke_emits_while_enabled() {
	let (on, off) = enabled_and_not("Smoke");
	assert!(on > 5 && off == 0, "{on} and {off}");
}

/// Smoke.Enabled: "Any particles already emit will continue to render until their lifetime expires."
#[test]
fn a_switched_off_smokes_puffs_stay() {
	let ages = left("Smoke", 1.0);
	assert!(ages.len() > 10 && ages.iter().all(|&age| age > 0.97), "{ages:?}");
}

/// "When Smoke.Enabled is toggled off, particles emit by this object will continue to render until their lifetime expires."
#[test]
fn a_switched_off_smoke_is_gone_after_its_puffs_lives() {
	let longest = longest("Smoke");
	assert!(!left("Smoke", longest - 1.0).is_empty() && left("Smoke", longest + 0.1).is_empty());
}

/// The most opaque a smoke's puffs get at an Opacity.
fn puff_opacity(opacity: f32) -> f32 {
	all(&effect(InstanceBuilder::new("Smoke").with_property("Opacity", opacity))).iter().map(|particle| particle.opacity).fold(0.0, f32::max)
}

/// Smoke.Opacity: "Determines how opaque smoke particles render."
#[test]
fn opacity_is_how_opaque_smoke_is() {
	let seen = [0.1, 0.3, 0.6, 0.9].map(puff_opacity);
	assert!(seen.windows(2).all(|pair| pair[1] > pair[0] + 0.1), "{seen:?}");
}

/// Smoke.Opacity: "This property works inversely in comparison to a part's" transparency or a particle's: 0 is completely invisible, 1 completely
/// visible.
#[test]
fn a_smokes_opacity_is_no_transparency() {
	assert!(puff_opacity(0.0) == 0.0 && puff_opacity(1.0) > 0.99, "{} and {}", puff_opacity(0.0), puff_opacity(1.0));
}

/// Smoke.Opacity: "The texture that Roblox uses for Smoke particles is partially transparent, so setting this property to 1 still yields
/// transparency in rendered smoke.": one black puff at Opacity 1 darkens a white background and lets some of it through everywhere (the
/// first puffs of 40 Smokes hide at most a third of the wall behind them: simulator recordings, Roblox Studio 0.751).
#[test]
fn smoke_at_an_opacity_of_1_still_lets_light_through() {
	check_puff(Studio::new("smoke-opaque"));
	check_puff(Studio::without_an_install("smoke-opaque-own"));
}

fn check_puff(studio: Studio) {
	let mut scene = lit(held(Affine3A::IDENTITY, None, InstanceBuilder::new("Smoke").with_property("Opacity", 1.0f32).with_property("RiseVelocity", 0.0f32).with_property("Color", Color3::new(0.0, 0.0, 0.0))), dark);
	(scene.particles[0].bursts, scene.particles[0].enabled) = (vec![(2.0, 1)], false);
	assert!(simulate(&scene.particles[0])[0].opacity > 0.99, "the puff itself is opaque");
	let reds = |scene: &Scene| -> Vec<u8> { studio.picture(scene, 1.0).iter().step_by(4).copied().collect() };
	let drawn = reds(&scene);
	scene.particles.clear();
	let wall = reds(&scene)[0];
	// the share of the wall's level that the puff takes, where it takes the most
	let hidden = 1.0 - f32::from(*drawn.iter().min().expect("pixels")) / f32::from(wall);
	assert!((0.2..0.35).contains(&hidden), "{hidden} of the wall's {wall} hidden");
	assert_eq!(drawn.iter().max(), Some(&wall), "nothing is brighter than the wall, which shows beside the puff");
}

/// Smoke.RiseVelocity: "determines how fast the smoke particles move during their lifetime. [...] Negative values will cause particles to emit in the
/// bottom (-Y) direction of the parent BasePart."
#[test]
fn rise_velocity_is_how_fast_smoke_rises() {
	let height = |velocity: f32, age: f32| mean(&burst(effect(InstanceBuilder::new("Smoke").with_property("RiseVelocity", velocity)).remove(0), age, 200), |particle| particle.position.y);
	// (from where the same puffs were born, all over the part)
	let seen = [-10.0, -2.0, 0.0, 2.0, 10.0].map(|velocity| height(velocity, 1.0) - height(velocity, 0.0));
	assert!(seen[2].abs() < 1e-3 && seen[3] > 1.0 && seen[4] > 4.0 * seen[3] && (seen[1] + seen[3]).abs() < 0.05 && seen[0] < 4.0 * seen[1], "{seen:?}");
}

/// How wide a smoke's puffs get at a Size, in studs: a particle's square is twice its Size wide (studio-automation
/// 3d-draw/particle-size-in-studs/2026-12-18-144153-6890ff).
fn puff(size: f32) -> f32 {
	widest(&effect(InstanceBuilder::new("Smoke").with_property("Size", size))[0])
}

/// Smoke.Size: "Also note also that the size of the particles is not 1-to-1 with studs; in fact, the size of the smoke particle is more than twice
/// as large."
#[test]
fn smoke_is_more_than_twice_its_size() {
	for size in [1.0f32, 5.0, 25.0, 60.0] {
		assert!(puff(size) > 2.0 * size, "Size {size}: {}", puff(size));
	}
}

/// Smoke.Size: "At the largest size, smoke particles can render larger than 200 studs wide!"
#[test]
fn the_largest_smoke_is_over_200_studs_wide() {
	assert!(puff(100.0) > 200.0 && puff(400.0) == puff(100.0), "{}", puff(100.0));
}

/// An effect's particles at `time` at a TimeScale, and once its TimeScale was set to 0 at 2 s.
fn at_time_scale(class: &str, scale: f32, time: f32) -> Vec<Particle> {
	all(&effect_at(InstanceBuilder::new(class).with_property("TimeScale", scale), Vec::new(), Some(time)))
}

fn runs_at_its_time_scale(class: &str) {
	let oldest = |particles: &[Particle]| particles.iter().map(|particle| particle.age).fold(0.0, f32::max);
	let (half, whole) = (at_time_scale(class, 0.5, 1.8), at_time_scale(class, 1.0, 0.9));
	assert!(whole.len() > 3 && half.len().abs_diff(whole.len()) <= 1 && (oldest(&half) - oldest(&whole)).abs() < 0.05, "half as fast: {} and {}, {} and {}", half.len(), whole.len(), oldest(&half), oldest(&whole));
	let frozen = |time: f32| all(&effect_at(InstanceBuilder::new(class), vec![set_effect(2.0, "TimeScale", serde_json::json!(0.0))], Some(time)));
	let (first, later) = (frozen(2.3), frozen(4.0));
	assert!(!first.is_empty() && first.len() == later.len() && first.iter().zip(&later).all(|(a, b)| a.position.distance(b.position) < 1e-4 && a.age == b.age), "frozen at 0");
}

/// Smoke.TimeScale: "A value between 0-1 than controls the speed of the particle effect. At 1 it runs at normal speed, at 0.5 it runs at half speed,
/// and at 0 it freezes time."
#[test]
fn time_scale_slows_smoke() {
	runs_at_its_time_scale("Smoke");
}

/// Sparkles.TimeScale: "A value of 1 runs the effect at normal speed, 0.5 runs it at half speed, and 0 freezes the effect."
#[test]
fn time_scale_slows_sparkles() {
	runs_at_its_time_scale("Sparkles");
}

/// Sparkles.Enabled: "Determines whether sparkles are emit."
#[test]
fn sparkles_emit_while_enabled() {
	let (on, off) = enabled_and_not("Sparkles");
	assert!(on > 20 && off == 0, "{on} and {off}");
}

/// Sparkles.Enabled: "Any particles already emit will continue to render until their lifetime expires."
#[test]
fn switched_off_sparkles_fly_on() {
	let ages = left("Sparkles", 0.5);
	assert!(ages.len() > 10 && ages.iter().all(|&age| age > 0.47), "{ages:?}");
}

/// "When Sparkles.Enabled is toggled off, particles emit by this object will continue to render until their lifetime expires."
#[test]
fn switched_off_sparkles_are_gone_after_their_lives() {
	let longest = longest("Sparkles");
	assert!(!left("Sparkles", longest * 0.6).is_empty() && left("Sparkles", longest + 0.05).is_empty());
}

/// Sparkles.SparkleColor: "It should be noted that sparkles have a partial ParticleEmitter.LightEmission effect, so dark colors tend to
/// render more transparent and white colors look very bright": black ones darken what is behind them, by less than they would without
/// LightEmission, and white ones only brighten it, as in Studio (studio-automation 3d-draw/sparkles-partial-light-emission/2026-12-18-144153-25d990).
#[test]
fn sparkles_emit_part_of_their_light() {
	let studio = Studio::new("sparkles-emission");
	// the sum of what a picture's red darkens and of what it brightens a gray background by
	let over_gray = |level: f32, emission: Option<f32>| {
		let sparkles = InstanceBuilder::new("Sparkles").with_property("SparkleColor", Color3::new(level, level, level));
		let mut scene = lit(held(Affine3A::IDENTITY, None, sparkles), dark);
		if let Some(emission) = emission {
			scene.particles.iter_mut().for_each(|emitter| emitter.light_emission = emission);
		}
		let picture = studio.picture(&scene, 0.5);
		let gray = studio.picture(&lit(held(Affine3A::IDENTITY, None, InstanceBuilder::new("Attachment")), dark), 0.5);
		picture.iter().zip(&gray).step_by(4).map(|(&shown, &gray)| shown as i32 - gray as i32).fold((0, 0), |(darker, brighter), off| (darker - off.min(0), brighter + off.max(0)))
	};
	let (black, opaque, adding, white) = (over_gray(0.0, None), over_gray(0.0, Some(0.0)), over_gray(0.0, Some(1.0)), over_gray(1.0, None));
	assert!(black.0 > 500 && black.0 * 2 < opaque.0 && adding.0 == 0, "darker by {} (without LightEmission {}, with all of it {})", black.0, opaque.0, adding.0);
	assert!(white.1 > 4 * black.1 && white.0 * 20 < white.1, "white: brighter by {}, darker by {}", white.1, white.0);
}

/// Sparkles.SparkleColor: "Determines the color of the sparkle particles."
#[test]
fn sparkle_color_tints_the_sparkles() {
	let of = |color: [f32; 3]| effect(InstanceBuilder::new("Sparkles").with_property("SparkleColor", Color3::new(color[0], color[1], color[2])));
	let (red, blue) = (of([1.0, 0.0, 0.0]), of([0.0, 0.0, 1.0]));
	let largest = |emitters: &[ParticleEmitter]| simulate(emitters.iter().max_by(|a, b| widest(a).total_cmp(&widest(b))).expect("sparkles"));
	assert!(largest(&red).iter().all(|particle| particle.color.x > 0.5 && particle.color.y == 0.0 && particle.color.z == 0.0));
	assert!(largest(&blue).iter().all(|particle| particle.color.z > 0.5 && particle.color.x == 0.0 && particle.color.y == 0.0));
}

/// An Explosion's particles a tenth of a second after it went off, its Holder moved to `holder`.
fn blast(builder: InstanceBuilder, holder: Vec3) -> Vec<Particle> {
	let mut document = held(Affine3A::from_translation(holder), Some(Vec3::ONE), builder.with_name("Effect")).into_document();
	all(&play(&mut document, Playback { time: 0.1, ..Default::default() }).particles)
}

fn same(a: &[Particle], b: &[Particle]) -> bool {
	!a.is_empty() && a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.position == b.position && a.size == b.size && a.opacity == b.opacity && a.color == b.color)
}

/// Explosion.BlastRadius: "The size of the Explosion's visual effect is the same regardless of BlastRadius (even if BlastRadius is 0).",
/// and "This property accepts any value between 0 and 100."
#[test]
fn an_explosion_takes_any_radius_to_100() {
	let of = |radius: f32| blast(InstanceBuilder::new("Explosion").with_property("BlastRadius", radius), Vec3::ZERO);
	let first = of(0.0);
	for radius in [0.5f32, 1.0, 16.0, 63.0, 100.0] {
		assert!(same(&first, &of(radius)), "{radius}");
	}
}

/// Explosion.Position: "This property is the position of the center of the Explosion. It is defined in world-space and not influenced by the Explosion
/// parent."
#[test]
fn an_explosion_is_at_its_position_in_the_world() {
	let place = Vec3::new(12.0, 3.0, -7.0);
	let middle = |holder: Vec3| {
		let particles = blast(InstanceBuilder::new("Explosion").with_property("Position", Vector3::new(place.x, place.y, place.z)), holder);
		particles.iter().map(|particle| particle.position).sum::<Vec3>() / particles.len() as f32
	};
	assert!(middle(Vec3::ZERO).distance(place) < 1.0, "{}", middle(Vec3::ZERO));
	assert_eq!(middle(Vec3::ZERO), middle(Vec3::new(100.0, 50.0, 20.0)));
}

/// Explosion.Visible: "This property determines whether or not the visual effect of an Explosion is shown or not."
#[test]
fn an_invisible_explosion_shows_nothing() {
	let of = |visible: bool| blast(InstanceBuilder::new("Explosion").with_property("Visible", visible), Vec3::ZERO).len();
	assert!(of(true) > 10 && of(false) == 0);
}

/// ForceField.Visible: "Determines whether or not the ForceField particle effect is visible."
#[test]
fn an_invisible_force_field_shows_nothing() {
	let of = |visible: bool| all(&effect(InstanceBuilder::new("ForceField").with_property("Visible", visible))).len();
	assert!(of(true) > 10 && of(false) == 0, "{} and {}", of(true), of(false));
}
