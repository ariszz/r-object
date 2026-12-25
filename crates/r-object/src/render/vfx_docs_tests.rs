//! What Roblox's documentation states about beams and trails, one test per statement: each quotes the sentence its expected
//! values follow from. The pages are those of create.roblox.com/docs, from github.com/Roblox/creator-docs at 998990ac.

use glam::{Affine3A, Quat, Vec3};
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint, Content, ContentId, Enum, NumberSequence, NumberSequenceKeypoint, Ref};

use super::beams::BeamVertex;
use super::documented_tests::{SIDE, Studio, daylight, lit};
use crate::scene::build::{ModelBuilder, PartSpec, cframe};
use crate::scene::extract::extract;
use crate::scene::load::Document;
use crate::scene::playback::{Action, Motion, MotionKey, Playback};
use crate::scene::trails::TrailPoint;
use crate::scene::{Beam, Geometry, Scene, Trail};

/// Where the pictures are taken from, looking along +Z.
const EYE: Vec3 = Vec3::new(0.0, 0.0, -10.0);
const STRETCH: u32 = 0;
const WRAP: u32 = 1;
const STATIC: u32 = 2;

pub(super) fn at(x: f32, y: f32, z: f32) -> Affine3A {
	Affine3A::from_translation(Vec3::new(x, y, z))
}

pub(super) fn numbers(keys: &[(f32, f32)]) -> NumberSequence {
	NumberSequence { keypoints: keys.iter().map(|&(time, value)| NumberSequenceKeypoint::new(time, value, 0.0)).collect() }
}

pub(super) fn constant(value: f32) -> NumberSequence {
	numbers(&[(0.0, value), (1.0, value)])
}

pub(super) fn colors(keys: &[(f32, Vec3)]) -> ColorSequence {
	ColorSequence { keypoints: keys.iter().map(|&(time, color)| ColorSequenceKeypoint::new(time, Color3::new(color.x, color.y, color.z))).collect() }
}

pub(super) fn tint(color: Vec3) -> ColorSequence {
	colors(&[(0.0, color), (1.0, color)])
}

/// The scene `document` shows at the playback's time.
pub(super) fn play(document: &mut Document, playback: Playback) -> Scene {
	let resolved = playback.resolve(document).expect("a playback");
	let undo = resolved.apply_state(document).expect("its state");
	let mut scene = extract(document);
	resolved.apply_history(document, &mut scene);
	undo.restore(document);
	scene
}

/// A model whose invisible part "Holder" has two attachments at `ends` and a Beam or Trail of that name between them.
fn strung(class: &str, ends: [Affine3A; 2], builder: InstanceBuilder) -> ModelBuilder {
	let mut model = ModelBuilder::new("Docs");
	let holder = model.part(&PartSpec { name: "Holder".into(), transparency: 1.0, ..Default::default() });
	let ends: Vec<Ref> = ends.iter().enumerate().map(|(index, &end)| model.child(holder, InstanceBuilder::new("Attachment").with_name(format!("End{index}")).with_property("CFrame", cframe(end)))).collect();
	let strip = model.child(holder, builder.with_name(class));
	model.set(strip, "Attachment0", ends[0]);
	model.set(strip, "Attachment1", ends[1]);
	model
}

fn beam_between(ends: [Affine3A; 2], builder: InstanceBuilder) -> Beam {
	extract(&strung("Beam", ends, builder).into_document()).beams.remove(0)
}

/// A beam 8 studs long from -4 to 4 on the X axis.
fn beam(builder: InstanceBuilder) -> Beam {
	beam_between([at(-4.0, 0.0, 0.0), at(4.0, 0.0, 0.0)], builder)
}

fn new_beam() -> InstanceBuilder {
	InstanceBuilder::new("Beam")
}

/// The beam 8 studs long at `time` of a playback with `actions` on it ("Docs.Holder.Beam").
fn beam_at(builder: InstanceBuilder, actions: Vec<Action>, time: f32) -> Beam {
	let mut document = strung("Beam", [at(-4.0, 0.0, 0.0), at(4.0, 0.0, 0.0)], builder).into_document();
	play(&mut document, Playback { time, actions, ..Default::default() }).beams.remove(0)
}

fn on_beam(at: f32) -> Action {
	Action { at, target: "Docs.Holder.Beam".into(), ..Default::default() }
}

/// The two sides of a strip at each end of its segments, in order.
type Row = [BeamVertex; 2];

fn rows(vertices: &[BeamVertex]) -> Vec<Row> {
	let mut rows: Vec<Row> = vertices.chunks(6).map(|quad| [quad[0], quad[1]]).collect();
	rows.extend(vertices.chunks(6).next_back().map(|quad| [quad[5], quad[2]]));
	rows
}

fn beam_rows(beam: &Beam) -> Vec<Row> {
	let mut vertices = Vec::new();
	super::beams::triangles(beam, EYE, Vec3::NEG_Z, &mut vertices);
	rows(&vertices)
}

fn middle(row: &Row) -> Vec3 {
	(Vec3::from(row[0].position) + Vec3::from(row[1].position)) * 0.5
}

fn width(row: &Row) -> f32 {
	Vec3::from(row[0].position).distance(Vec3::from(row[1].position))
}

/// How far along the image a row reads it, in images.
fn image(row: &Row) -> f32 {
	row[0].uvq[0] / row[0].uvq[2]
}

fn color(row: &Row) -> Vec3 {
	Vec3::new(row[0].color[0], row[0].color[1], row[0].color[2])
}

/// How many images a strip shows from its first row to its last.
fn repeats(rows: &[Row]) -> f32 {
	(image(rows.last().expect("rows")) - image(&rows[0])).abs()
}

/// Where the strip shows the point `at` (in images) of its texture, by its middle line.
fn shows(rows: &[Row], at: f32) -> Vec3 {
	let pair = rows.windows(2).find(|pair| (image(&pair[0]) - at) * (image(&pair[1]) - at) <= 0.0).expect("the image's point on the strip");
	let share = (at - image(&pair[0])) / (image(&pair[1]) - image(&pair[0]));
	middle(&pair[0]).lerp(middle(&pair[1]), share)
}

/// The area a strip's triangles show an eye, square to the lines of sight.
fn seen(vertices: &[BeamVertex], eye: Vec3) -> f32 {
	vertices
		.chunks(3)
		.map(|corners| {
			let [a, b, c] = [0, 1, 2].map(|index| Vec3::from(corners[index].position));
			((b - a).cross(c - a) * 0.5).dot(((a + b + c) / 3.0 - eye).normalize()).abs()
		})
		.sum()
}

/// The difference between two places in a cycle, the short way round.
fn apart(a: f32, b: f32) -> f32 {
	let gap = (a - b).rem_euclid(1.0);
	gap.min(1.0 - gap)
}

pub(super) fn rgb(picture: &[u8], x: usize, y: usize) -> [i32; 3] {
	[0, 1, 2].map(|channel| picture[(y * SIDE + x) * 4 + channel] as i32)
}

/// A strip across the picture's middle, 2 studs high and opaque unless `builder` says otherwise, lit by `light`.
fn strip(class: &str, builder: InstanceBuilder, light: impl FnOnce(&mut crate::scene::Environment)) -> Scene {
	let mut builder = builder;
	if !builder.has_property("Transparency") {
		builder = builder.with_property("Transparency", constant(0.0));
	}
	if class == "Beam" {
		builder = builder.with_property("Width0", 2.0f32).with_property("Width1", 2.0f32).with_property("TextureSpeed", 0.0f32);
	}
	let mut scene = lit(strung(class, [at(1.5, 0.0, 0.0), at(-1.5, 0.0, 0.0)], builder), light);
	for trail in &mut scene.trails {
		let point = |time: f32, x: f32, starts_strip: bool| TrailPoint { time, position0: Vec3::new(x, 1.0, 0.0), position1: Vec3::new(x, -1.0, 0.0), starts_strip };
		(trail.points, trail.time) = (vec![point(0.0, 1.5, true), point(0.01, -1.5, false)], 0.01);
	}
	scene
}

/// The picture's middle and, beside the strip, its background.
fn shown(studio: &Studio, class: &str, builder: InstanceBuilder, background: f32, light: impl FnOnce(&mut crate::scene::Environment)) -> ([i32; 3], [i32; 3]) {
	let picture = studio.picture(&strip(class, builder, light), background);
	(rgb(&picture, 48, 48), rgb(&picture, 48, 4))
}

pub(super) fn dark(_: &mut crate::scene::Environment) {}

/// A strip of one colour, unlit, at a LightEmission, over a background.
fn blended(studio: &Studio, class: &str, color: Vec3, emission: f32, background: f32) -> ([i32; 3], [i32; 3]) {
	shown(studio, class, InstanceBuilder::new(class).with_property("Color", tint(color)).with_property("LightEmission", emission).with_property("LightInfluence", 0.0f32), background, dark)
}

/// "A value of 0 uses normal blending modes": an opaque strip shows its own colour over any background; "and a value of 1 uses additive
/// blending": black adds nothing, and grey is brighter than what is behind it.
fn blends_normally_at_0_and_adds_at_1(class: &str) {
	let studio = Studio::new(&format!("blend-{class}"));
	let grey = Vec3::splat(0.4);
	let (over_dark, over_light) = (blended(&studio, class, grey, 0.0, 0.1), blended(&studio, class, grey, 0.0, 0.7));
	assert_ne!(over_dark.1, over_light.1, "two backgrounds");
	assert!((over_dark.0[0] - over_light.0[0]).abs() <= 1, "{class} at 0: {over_dark:?} and {over_light:?}");
	for background in [0.1, 0.5] {
		let (black, behind) = blended(&studio, class, Vec3::ZERO, 1.0, background);
		assert!((black[0] - behind[0]).abs() <= 1, "{class} at 1, black: {black:?} over {behind:?}");
		let (added, behind) = blended(&studio, class, grey, 1.0, background);
		assert!(added[0] > behind[0] + 5, "{class} at 1, grey: {added:?} over {behind:?}");
	}
}

/// How much of a light background a black strip leaves at LightEmission 0, 0.25, 0.5, 0.75 and 1.
fn background_left(class: &str) -> Vec<i32> {
	let studio = Studio::new(&format!("degree-{class}"));
	[0.0, 0.25, 0.5, 0.75, 1.0].iter().map(|&emission| blended(&studio, class, Vec3::ZERO, emission, 0.6).0[0]).collect()
}

/// A white strip in the dark and by day at each LightInfluence.
fn influenced(class: &str, influences: &[f32]) -> Vec<(i32, i32)> {
	let studio = Studio::new(&format!("influence-{class}"));
	let builder = |influence: f32| InstanceBuilder::new(class).with_property("LightInfluence", influence).with_property("Color", tint(Vec3::splat(0.5)));
	influences.iter().map(|&influence| (shown(&studio, class, builder(influence), 0.0, dark).0[0], shown(&studio, class, builder(influence), 0.0, daylight).0[0])).collect()
}

/// "See also LightEmission which specifies to what degree the colors of the beam are blended with the colors behind it": what a black strip
/// leaves of the background by day grows with LightEmission and is the same at every LightInfluence, which the blending does not go by.
fn light_influence_leaves_the_blending_to_light_emission(class: &str) {
	let studio = Studio::new(&format!("blending-{class}"));
	let left = |emission: f32, influence: f32| {
		let builder = InstanceBuilder::new(class).with_property("Color", tint(Vec3::ZERO)).with_property("LightEmission", emission).with_property("LightInfluence", influence);
		shown(&studio, class, builder, 0.6, daylight).0[0]
	};
	let degrees = [0.0f32, 0.5, 1.0].map(|emission| [0.0f32, 0.5, 1.0].map(|influence| left(emission, influence)));
	assert!(degrees.iter().all(|row| row.iter().all(|&at| (at - row[0]).abs() <= 1)), "{class}, by LightEmission, then LightInfluence: {degrees:?}");
	assert!(degrees.windows(2).all(|pair| pair[1][0] > pair[0][0] + 5), "{class}, by LightEmission: {degrees:?}");
}

/// A strip with a Transparency and a LocalTransparencyModifier is drawn as one with the Transparency that
/// 1 - ((1 - Transparency) × (1 - LocalTransparencyModifier)) gives.
fn draws_the_modified_transparency(class: &str) {
	let studio = Studio::new(&format!("modifier-{class}"));
	let of = |transparency: f32, modifier: f32| {
		let builder = InstanceBuilder::new(class).with_property("Transparency", constant(transparency)).with_property("LocalTransparencyModifier", modifier).with_property("LightInfluence", 0.0f32);
		shown(&studio, class, builder, 0.0, dark).0[0]
	};
	for (transparency, modifier) in [(0.0f32, 0.5f32), (0.4, 0.25), (0.4, 0.5), (0.2, 0.8)] {
		let (shown, formula) = (of(transparency, modifier), of(1.0 - (1.0 - transparency) * (1.0 - modifier), 0.0));
		assert!((shown - formula).abs() <= 1 && of(transparency, 0.0) > shown + 5 && shown > 5, "{class}, {transparency} at {modifier}: {shown}, {formula} by the formula");
	}
}

// Attachments

/// The spheres a model with one attachment shows, its Visible set or left as it is.
fn attachment_spheres(visible: Option<bool>) -> Vec<(Geometry, Vec3, Vec3, Vec3)> {
	let mut model = ModelBuilder::new("Docs");
	let turned = Affine3A::from_rotation_translation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::new(1.0, 2.0, 3.0));
	let holder = model.part(&PartSpec { name: "Holder".into(), cframe: turned, ..Default::default() });
	let mut attachment = InstanceBuilder::new("Attachment").with_property("CFrame", cframe(at(5.0, 0.0, 0.0)));
	if let Some(visible) = visible {
		attachment = attachment.with_property("Visible", visible);
	}
	model.child(holder, attachment);
	extract(&model.into_document()).parts.iter().filter(|part| part.class == "Attachment").map(|part| (part.geometry.clone(), part.cframe.translation.into(), part.size, part.color)).collect()
}

/// Attachment.Visible: "When set to true, the attachment renders as a small green sphere at its world position during gameplay."
#[test]
fn a_visible_attachment_is_a_small_green_sphere() {
	let spheres = attachment_spheres(Some(true));
	assert_eq!(spheres.len(), 1);
	let (geometry, position, size, color) = &spheres[0];
	assert_eq!(*geometry, Geometry::Ball);
	assert!(position.distance(Vec3::new(1.0, 7.0, 3.0)) < 1e-4, "its world position, not its own: {position}");
	assert!(size.max_element() < 1.0 && size.min_element() == size.max_element(), "small and round: {size}");
	assert!(color.y > 0.5 && color.x < 0.1 && color.z < 0.1, "green: {color}");
}

/// Attachment.Visible: "The default value is false."
#[test]
fn an_attachment_does_not_show_by_default() {
	assert!(attachment_spheres(None).is_empty() && attachment_spheres(Some(false)).is_empty());
}

/// The green sphere follows its part in a playback, and comes and goes as a script sets it.
#[test]
fn a_visible_attachment_moves_with_its_part() {
	let mut model = ModelBuilder::new("Docs");
	let holder = model.part(&PartSpec { name: "Holder".into(), ..Default::default() });
	model.child(holder, InstanceBuilder::new("Attachment").with_name("Mark"));
	let mut document = model.into_document();
	let set = |at: f32, visible: bool| Action { at, target: "Docs.Holder.Mark".into(), set: [("Visible".to_string(), serde_json::json!(visible))].into(), ..Default::default() };
	let mut spheres = |time: f32| {
		let playback = Playback { time, motion: vec![Motion { target: "Docs.Holder".into(), keys: straight(4.0, 2.0), ..Default::default() }], actions: vec![set(0.5, true), set(1.5, false)], ..Default::default() };
		play(&mut document, playback).parts.iter().filter(|part| part.class == "Attachment").map(|part| part.cframe.translation.x).collect::<Vec<_>>()
	};
	assert!(spheres(0.25).is_empty() && spheres(1.75).is_empty());
	let shown = spheres(1.0);
	assert!(shown.len() == 1 && (shown[0] - 4.0).abs() < 1e-3, "{shown:?}");
}

// Beams

/// Beam.Attachment0: "The Attachment the beam originates from. This attachment is the first control point on the beam's cubic Bézier curve"
#[test]
fn a_beam_starts_at_attachment0() {
	let rows = beam_rows(&beam_between([at(-3.0, 1.0, 2.0), at(4.0, 0.0, 0.0)], new_beam()));
	assert!(middle(&rows[0]).distance(Vec3::new(-3.0, 1.0, 2.0)) < 1e-4, "{}", middle(&rows[0]));
}

/// Beam.Attachment1: "The Attachment the beam ends at. This attachment is the fourth and final control point on the beam's cubic Bézier
/// curve"
#[test]
fn a_beam_ends_at_attachment1() {
	let rows = beam_rows(&beam_between([at(-3.0, 1.0, 2.0), at(4.0, -2.0, 1.0)], new_beam()));
	let end = middle(rows.last().expect("rows"));
	assert!(end.distance(Vec3::new(4.0, -2.0, 1.0)) < 1e-4, "{end}");
}

/// Where a cubic Bézier curve of these control points is at `t`.
fn bezier(points: [Vec3; 4], t: f32) -> Vec3 {
	let s = 1.0 - t;
	points[0] * s * s * s + points[1] * 3.0 * s * s * t + points[2] * 3.0 * s * t * t + points[3] * t * t * t
}

/// A beam between two turned attachments, held to the Bézier curve the docs give for its CurveSizes.
fn follows_its_curve(curve0: f32, curve1: f32) {
	let ends = [
		Affine3A::from_rotation_translation(Quat::from_rotation_z(0.9), Vec3::new(-4.0, 0.0, 1.0)),
		Affine3A::from_rotation_translation(Quat::from_rotation_y(-0.6), Vec3::new(4.0, 2.0, 0.0)),
	];
	let beam = beam_between(ends, new_beam().with_property("CurveSize0", curve0).with_property("CurveSize1", curve1).with_property("Segments", 16i32));
	let (start, end) = (Vec3::from(ends[0].translation), Vec3::from(ends[1].translation));
	let points = [start, start + ends[0].transform_vector3(Vec3::X) * curve0, end - ends[1].transform_vector3(Vec3::X) * curve1, end];
	let rows = beam_rows(&beam);
	assert_eq!(rows.len(), 17);
	for (index, row) in rows.iter().enumerate() {
		let on_curve = bezier(points, index as f32 / 16.0);
		assert!(middle(row).distance(on_curve) < 1e-3, "row {index}: {} where the curve is at {on_curve}", middle(row));
	}
}

/// Beam.CurveSize0: "Determines, along with Attachment0, the position of the second control point in the beam's Bézier curve": "P1 —
/// CurveSize0 studs away from Attachment0, in the positive X direction of Attachment0."
#[test]
fn curve_size0_places_the_second_control_point() {
	follows_its_curve(5.0, 0.0);
	follows_its_curve(-3.0, 0.0);
}

/// Beam.CurveSize1: "Determines, along with Attachment1, the position of the third control point in the beam's Bézier curve": "P2 —
/// CurveSize1 studs away from Attachment1, in the negative X direction of Attachment1."
#[test]
fn curve_size1_places_the_third_control_point() {
	follows_its_curve(0.0, 5.0);
	follows_its_curve(2.0, -3.0);
}

/// Beam.Enabled: set to false, "the beam's Segments will not be displayed."
#[test]
fn a_disabled_beam_shows_no_segments() {
	let count = |enabled: bool| extract(&strung("Beam", [at(-4.0, 0.0, 0.0), at(4.0, 0.0, 0.0)], new_beam().with_property("Enabled", enabled)).into_document()).beams.len();
	assert_eq!((count(true), count(false)), (1, 0));
}

/// Beam.Brightness: "Scales the light emitted from the beam when LightInfluence is less than 1", 1 by default; "Increasing the value of
/// LightInfluence decreases the effect of this property's value."
#[test]
fn brightness_scales_a_beams_own_light() {
	let studio = Studio::new("beam-brightness");
	let red = |influence: f32, brightness: Option<f32>| {
		let mut builder = new_beam().with_property("Color", tint(Vec3::splat(0.3))).with_property("LightInfluence", influence);
		if let Some(brightness) = brightness {
			builder = builder.with_property("Brightness", brightness);
		}
		shown(&studio, "Beam", builder, 0.0, daylight).0[0]
	};
	assert!(red(0.0, Some(0.0)) == 0 && red(0.0, Some(0.5)) < red(0.0, Some(1.0)) && red(0.0, Some(1.0)) < red(0.0, Some(3.0)));
	assert_eq!(red(0.0, None), red(0.0, Some(1.0)), "1 by default");
	let effect = |influence: f32| red(influence, Some(3.0)) - red(influence, Some(1.0));
	assert!(effect(0.0) > effect(0.5) && effect(0.5) > effect(1.0) && effect(1.0).abs() <= 1, "{} {} {}", effect(0.0), effect(0.5), effect(1.0));
}

const RED: Vec3 = Vec3::X;
const GREEN: Vec3 = Vec3::Y;
const BLUE: Vec3 = Vec3::Z;

/// Whether a beam's vertex shows `color`: it holds whole 255ths, cut down, so each channel is up to one of them under it and never over it.
fn holds(vertex: Vec3, color: Vec3) -> bool {
	(color - vertex).to_array().iter().all(|under| (-1e-5..1.01 / 255.0).contains(under))
}

/// Beam.Color: "Determines the color of the beam across its Segments": the sequence runs from Attachment0 to Attachment1.
#[test]
fn a_beams_color_runs_from_its_start_to_its_end() {
	let rows = beam_rows(&beam(new_beam().with_property("Color", colors(&[(0.0, RED), (1.0, BLUE)]))));
	for row in &rows {
		let share = (middle(row).x + 4.0) / 8.0;
		assert!(holds(color(row), RED.lerp(BLUE, share)), "{share} along: {}", color(row));
	}
}

/// Beam.Color: "Each segment of the beam can only show a transition between two colors": with one segment, red, green and blue show as red
/// turning blue, no green anywhere.
#[test]
fn a_beams_segment_shows_two_colors() {
	let rows = beam_rows(&beam(new_beam().with_property("Segments", 1i32).with_property("Color", colors(&[(0.0, RED), (0.5, GREEN), (1.0, BLUE)]))));
	assert_eq!(rows.len(), 2);
	assert!(holds(color(&rows[0]), RED) && holds(color(&rows[1]), BLUE), "{} to {}", color(&rows[0]), color(&rows[1]));
}

/// Beam.Color: "a Beam will need to have at least `n-1` segments in order for the color to display correctly, where `n` is the number of
/// ColorSequenceKeypoints in the ColorSequence": three colours over two segments all show.
#[test]
fn a_beam_shows_n_colors_over_n_less_1_segments() {
	let rows = beam_rows(&beam(new_beam().with_property("Segments", 2i32).with_property("Color", colors(&[(0.0, RED), (0.5, GREEN), (1.0, BLUE)]))));
	assert_eq!(rows.len(), 3);
	assert!(color(&rows[1]).distance(GREEN) < 0.06, "{}", color(&rows[1]));
}

/// A beam or trail's strip whose width runs along the view from -Z.
fn edge_on() -> Affine3A {
	Affine3A::from_rotation_x(std::f32::consts::FRAC_PI_2)
}

/// Beam.FaceCamera: "Determines whether the Segments of the beam will always face the camera, regardless of its orientation."
#[test]
fn a_beam_facing_the_camera_shows_its_whole_width_from_everywhere() {
	for turn in [0.0f32, 0.7, 1.5] {
		let turned = Affine3A::from_rotation_x(turn);
		let beam = beam_between([at(-4.0, 0.0, 0.0) * turned, at(4.0, 0.0, 0.0) * turned], new_beam().with_property("FaceCamera", true).with_property("Width0", 1.0f32).with_property("Width1", 1.0f32));
		for eye in [Vec3::new(0.0, 0.0, -30.0), Vec3::new(0.0, 30.0, 0.0), Vec3::new(5.0, -20.0, 18.0)] {
			let mut vertices = Vec::new();
			super::beams::triangles(&beam, eye, eye.normalize(), &mut vertices);
			let side_on = vertices.chunks(6).map(|quad| {
				let along = (Vec3::from(quad[2].position) - Vec3::from(quad[1].position)).normalize();
				let sight = (Vec3::from(quad[0].position) - eye).normalize();
				along.cross(sight).length() / (vertices.len() / 6) as f32
			});
			// 8 studs long and 1 wide, foreshortened along its length alone
			let whole = 8.0 * side_on.sum::<f32>();
			assert!((seen(&vertices, eye) - whole).abs() < 0.1, "turned {turn}, from {eye}: {} of {whole}", seen(&vertices, eye));
		}
	}
}

/// Beam.FaceCamera: "A Beam is a 2D projection existing in 3D space, meaning that it may not be visible from every angle."
#[test]
fn a_flat_beam_does_not_show_from_its_edge() {
	let beam = beam_between([at(-4.0, 0.0, 0.0) * edge_on(), at(4.0, 0.0, 0.0) * edge_on()], new_beam().with_property("FaceCamera", false));
	let mut vertices = Vec::new();
	super::beams::triangles(&beam, EYE, Vec3::NEG_Z, &mut vertices);
	assert!(seen(&vertices, EYE) < 1e-3 && seen(&vertices, Vec3::Y * 30.0) > 7.0, "{} and {}", seen(&vertices, EYE), seen(&vertices, Vec3::Y * 30.0));
}

/// Beam.LightEmission: "Determines to what degree the colors of the beam are blended with the colors behind it. It should be set in the
/// range of 0 to 1."
#[test]
fn a_beam_leaves_more_behind_it_the_higher_its_light_emission() {
	let left = background_left("Beam");
	assert!(left.windows(2).all(|pair| pair[1] > pair[0] + 5), "{left:?}");
}

/// Beam.LightEmission: "A value of 0 uses normal blending modes and a value of 1 uses additive blending."
#[test]
fn a_beam_blends_normally_at_0_and_adds_at_1() {
	blends_normally_at_0_and_adds_at_1("Beam");
}

/// Beam.LightInfluence: "Determines the degree to which the beam is influenced by the environment's lighting, clamped between 0 and 1. When 0,
/// the beam will be unaffected by the environment's lighting."
#[test]
fn light_influence_lights_a_beam() {
	let [none, half, full, over, under] = influenced("Beam", &[0.0, 0.5, 1.0, 4.0, -2.0])[..] else { unreachable!() };
	assert!(none.0 == none.1 && none.0 > 50, "at 0 the same in the dark and by day: {none:?}");
	assert!(full.0 == 0 && full.1 > 20, "at 1 black in the dark: {full:?}");
	assert!(half.0 < none.0 && half.0 > full.0, "{half:?}");
	assert!(over == full && under == none, "clamped: {over:?}, {under:?}");
}

/// Beam.LightInfluence: "See also LightEmission which specifies to what degree the colors of the beam are blended with the colors behind it."
#[test]
fn a_beams_light_influence_leaves_its_blending_alone() {
	light_influence_leaves_the_blending_to_light_emission("Beam");
}

/// The opacities along a beam or trail's strip with a Transparency of 0 to 0.8 at a LocalTransparencyModifier.
fn modified(class: &str, modifier: Option<f32>) -> Vec<f32> {
	let mut builder = InstanceBuilder::new(class).with_property("Transparency", numbers(&[(0.0, 0.0), (1.0, 0.8)]));
	if let Some(modifier) = modifier {
		builder = builder.with_property("LocalTransparencyModifier", modifier);
	}
	let scene = extract(&strung(class, [at(-4.0, 0.0, 0.0), at(4.0, 0.0, 0.0)], builder).into_document());
	let keys = if class == "Beam" { scene.beams[0].transparency.clone() } else { scene.trails[0].transparency.clone() };
	keys.iter().map(|key| 1.0 - key.1).collect()
}

/// Beam.LocalTransparencyModifier: "Determines a multiplier for Beam.Transparency", "a multiplier applied to the beam's Transparency" by the formula
/// 1 - ((1 - Transparency) × (1 - LocalTransparencyModifier)).
#[test]
fn a_beams_local_transparency_modifier_multiplies_what_shows() {
	let shown = modified("Beam", Some(0.25));
	assert!((shown[0] - 0.75).abs() < 1e-5 && (shown[1] - 0.15).abs() < 1e-5, "{shown:?}");
	draws_the_modified_transparency("Beam");
}

/// Beam.LocalTransparencyModifier: "A value of 0 (default) has no effect on the beam's transparency."
#[test]
fn a_beams_local_transparency_modifier_of_0_changes_nothing() {
	assert_eq!(modified("Beam", None), modified("Beam", Some(0.0)));
	assert!((modified("Beam", None)[1] - 0.2).abs() < 1e-5);
}

/// Beam.LocalTransparencyModifier: "A value of 1 makes the beam completely invisible to the local client regardless of its Transparency
/// value."
#[test]
fn a_beams_local_transparency_modifier_of_1_hides_it() {
	assert!(modified("Beam", Some(1.0)).iter().all(|&shown| shown == 0.0));
	let studio = Studio::new("beam-hidden");
	let (middle, background) = shown(&studio, "Beam", new_beam().with_property("LocalTransparencyModifier", 1.0f32), 0.4, dark);
	assert_eq!(middle, background);
}

/// Beam.Segments: "The Segments property sets how many straight segments the beam is made up of, with a default value of 10." (On a curve
/// whose rows all lie more than beams.rs ROW_GAP apart; nearer ones are left out.)
#[test]
fn a_beam_has_10_segments_unless_told() {
	let count = |segments: Option<i32>| {
		let builder = new_beam().with_property("CurveSize0", 4.0f32).with_property("CurveSize1", 4.0f32);
		beam_rows(&beam(match segments {
			Some(segments) => builder.with_property("Segments", segments),
			None => builder,
		}))
		.len() - 1
	};
	assert_eq!([count(None), count(Some(1)), count(Some(3)), count(Some(40))], [10, 1, 3, 40]);
}

/// Beam.Segments: "This is because each segment can only show a transition between two colors or transparencies": half way along one segment
/// the beam is half way between its ends, whatever the sequence says there.
#[test]
fn a_segment_goes_from_one_transparency_to_the_next() {
	let rows = beam_rows(&beam(new_beam().with_property("Segments", 1i32).with_property("Transparency", numbers(&[(0.0, 0.2), (0.5, 1.0), (1.0, 0.4)]))));
	assert_eq!(rows.len(), 2);
	// a vertex holds whole 255ths, cut down
	assert!((rows[0][0].color[3] - 0.8).abs() < 1.01 / 255.0 && (rows[1][0].color[3] - 0.6).abs() < 1.01 / 255.0);
}

/// Beam.Segments: "a Beam requires at least `n-1` segments to display correctly, where `n` is the number of keypoint associated with the
/// beam's Color and Transparency."
#[test]
fn four_transparencies_need_three_segments() {
	let keys = [(0.0f32, 0.0f32), (1.0 / 3.0, 0.9), (2.0 / 3.0, 0.1), (1.0, 1.0)];
	let off = |segments: i32| -> f32 {
		let rows = beam_rows(&beam(new_beam().with_property("Segments", segments).with_property("Transparency", numbers(&keys))));
		// how far the strip is from the sequence at its keypoints, each read between the rows about it
		keys.iter()
			.map(|&(time, value)| {
				let place = time * segments as f32;
				let index = (place.floor() as usize).min(rows.len() - 2);
				let (a, b) = (rows[index][0].color[3], rows[index + 1][0].color[3]);
				((a + (b - a) * (place - index as f32)) - (1.0 - value)).abs()
			})
			.fold(0.0, f32::max)
	};
	assert!(off(3) < 0.06 && off(2) > 0.2 && off(1) > 0.2, "{} {} {}", off(3), off(2), off(1));
}

/// Beam.Transparency: "Determines the transparency of the beam across its segments", in the docs' example opaque, transparent half way and
/// opaque again.
#[test]
fn a_beams_transparency_varies_along_it() {
	let rows = beam_rows(&beam(new_beam().with_property("Segments", 20i32).with_property("Transparency", numbers(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)]))));
	let opacity = |index: usize| rows[index][0].color[3];
	assert!(opacity(0) > 0.99 && opacity(10) < 0.04 && opacity(20) > 0.99 && (opacity(5) - 0.5).abs() < 0.01, "{} {} {}", opacity(0), opacity(5), opacity(10));
}

/// Beam.Transparency: "Each segment of the beam can only show a transition between two transparencies": opaque, transparent and opaque over
/// one segment is opaque all along.
#[test]
fn a_beams_segment_shows_two_transparencies() {
	let rows = beam_rows(&beam(new_beam().with_property("Segments", 1i32).with_property("Transparency", numbers(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)]))));
	assert!(rows.len() == 2 && rows.iter().all(|row| row[0].color[3] > 0.99));
}

/// Beam.Transparency: "a beam will need to have at least `n-1` segments in order to display correctly, where `n` is the number of
/// NumberSequenceKeypoints in the NumberSequence."
#[test]
fn a_beam_shows_n_transparencies_over_n_less_1_segments() {
	let rows = beam_rows(&beam(new_beam().with_property("Segments", 2i32).with_property("Transparency", numbers(&[(0.0, 0.0), (0.5, 1.0), (1.0, 0.0)]))));
	assert!(rows.len() == 3 && rows[1][0].color[3] < 0.06, "{}", rows[1][0].color[3]);
}

/// Beams guide: "The Transparency property sets the transparency of the beam as a consistent value or as a NumberSequence with ranges from 0
/// (totally opaque) to 1 (fully clear)."
#[test]
fn a_beam_is_opaque_at_0_and_clear_at_1() {
	let studio = Studio::new("beam-clear");
	let over = |transparency: f32, background: f32| shown(&studio, "Beam", new_beam().with_property("Transparency", constant(transparency)), background, dark);
	assert_eq!(over(0.0, 0.1).0, over(0.0, 0.7).0, "nothing behind shows through");
	let (clear, background) = over(1.0, 0.5);
	assert_eq!(clear, background);
}

/// Beams guide: "By default, the graph defaults to a straight line and the beam is of consistent opacity."
#[test]
fn a_new_beam_is_as_opaque_all_along() {
	let rows = beam_rows(&beam(new_beam()));
	assert!(rows.iter().all(|row| row[0].color[3] == rows[0][0].color[3] && row[0].color[3] > 0.0));
}

/// Beams guide: "Modify a beam's transparency so that it fades over time."
#[test]
fn a_beams_transparency_can_fade_over_time() {
	let fade = |at: f32, value: f32| Action { set: [("Transparency".to_string(), serde_json::json!([[0.0, value, 0.0], [1.0, value, 0.0]]))].into(), ..on_beam(at) };
	let opacity = |time: f32| beam_rows(&beam_at(new_beam().with_property("Transparency", constant(0.0)), (1..=10).map(|step| fade(step as f32 * 0.1, step as f32 * 0.1)).collect(), time))[0][0].color[3];
	let seen: Vec<f32> = [0.05, 0.35, 0.65, 0.95].iter().map(|&time| opacity(time)).collect();
	// a vertex holds whole 255ths, cut down
	assert!(seen.iter().zip([1.0, 0.7, 0.4, 0.1]).all(|(seen, set)| (seen - set).abs() < 1.01 / 255.0), "{seen:?}");
}

/// Beam.Width0: "The width of the beam at its origin (Attachment0), in studs."
#[test]
fn width0_is_the_width_at_the_start() {
	let rows = beam_rows(&beam(new_beam().with_property("Width0", 3.0f32).with_property("Width1", 1.0f32)));
	assert!((width(&rows[0]) - 3.0).abs() < 1e-4);
}

/// Beam.Width0: "The beam's width will change linearly to Width1 studs at its end (Attachment1)."
#[test]
fn a_beams_width_goes_linearly_to_width1() {
	for row in beam_rows(&beam(new_beam().with_property("Width0", 0.5f32).with_property("Width1", 3.0f32))) {
		let share = (middle(&row).x + 4.0) / 8.0;
		assert!((width(&row) - (0.5 + 2.5 * share)).abs() < 1e-4, "{share} along: {}", width(&row));
	}
}

/// Beam.Width1: "The width of the beam at its end (Attachment1), in studs."
#[test]
fn width1_is_the_width_at_the_end() {
	let rows = beam_rows(&beam(new_beam().with_property("Width0", 3.0f32).with_property("Width1", 1.25f32)));
	assert!((width(rows.last().expect("rows")) - 1.25).abs() < 1e-4);
}

/// Beam.Width1: "The beam's width will change linearly from Width0 studs at its origin (Attachment0)": along a curved beam too, by the
/// distance along it. (On a curve that never turns back, its rows 0.14 to 0.37 studs apart: none is left out, so they give its length.)
#[test]
fn a_curved_beams_width_goes_linearly_from_width0() {
	let rows = beam_rows(&beam(new_beam().with_property("Width0", 2.0f32).with_property("Width1", 0.0f32).with_property("CurveSize0", 5.0f32).with_property("CurveSize1", 3.0f32).with_property("Segments", 40i32)));
	let mut along = vec![0.0f32];
	for pair in rows.windows(2) {
		along.push(along[along.len() - 1] + middle(&pair[0]).distance(middle(&pair[1])));
	}
	let length = along[along.len() - 1];
	for (row, along) in rows.iter().zip(&along) {
		assert!((width(row) - 2.0 * (1.0 - along / length)).abs() < 1e-3);
	}
}

/// Beams guide: "You can set the beam's width in studs at each endpoint by configuring the Width0 and Width1 properties. [...] If you set
/// either value to smaller than 0, Studio sets it back to 0."
#[test]
fn a_beams_ends_have_their_own_widths_and_none_below_0() {
	let widths = |width0: f32, width1: f32| {
		let rows = beam_rows(&beam(new_beam().with_property("Width0", width0).with_property("Width1", width1)));
		(width(&rows[0]), width(rows.last().expect("rows")))
	};
	assert_eq!(widths(0.5, 3.0), (0.5, 3.0));
	assert_eq!(widths(-2.0, 1.0), (0.0, 1.0));
}

/// Beam.ZOffset: "The distance, in studs, the beam display is offset relative to the CurrentCamera. When 0, the beam will be displayed in its
/// standard position between Attachment0 and Attachment1. ZOffset can be either positive or negative."
#[test]
fn z_offset_moves_a_beam_along_the_view() {
	let depth = |z_offset: f32| middle(&beam_rows(&beam(new_beam().with_property("ZOffset", z_offset)))[3]).distance(Vec3::new(middle(&beam_rows(&beam(new_beam()))[3]).x, 0.0, -10.0));
	assert!((depth(0.0) - 10.0).abs() < 1e-3 && ((depth(0.0) - depth(2.0)).abs() - 2.0).abs() < 1e-3 && ((depth(-2.0) - depth(0.0)).abs() - 2.0).abs() < 1e-3);
	assert!((depth(2.0) - depth(0.0)) * (depth(-2.0) - depth(0.0)) < 0.0, "the two signs go opposite ways");
}

/// Beams guide: "A beam renders its texture using two triangles drawn between Segments, and the segments are laid out between the two
/// attachment points' orientation. When you rotate attachment points in different directions, segments also rotate."
#[test]
fn a_segment_is_two_triangles_turned_with_the_attachments() {
	let twisted = [at(-4.0, 0.0, 0.0), at(4.0, 0.0, 0.0) * Affine3A::from_rotation_x(std::f32::consts::FRAC_PI_2)];
	let beam = beam_between(twisted, new_beam().with_property("Segments", 4i32));
	let mut vertices = Vec::new();
	super::beams::triangles(&beam, EYE, Vec3::NEG_Z, &mut vertices);
	assert_eq!(vertices.len(), 4 * 2 * 3);
	let across = |row: &Row| (Vec3::from(row[0].position) - Vec3::from(row[1].position)).normalize();
	let rows = rows(&vertices);
	assert!(across(&rows[0]).distance(Vec3::Y) < 1e-4 && across(&rows[4]).distance(Vec3::Z) < 1e-4, "{} and {}", across(&rows[0]), across(&rows[4]));
	assert!(across(&rows[2]).distance((Vec3::Y + Vec3::Z).normalize()) < 1e-3, "half turned half way: {}", across(&rows[2]));
}

/// A texture red at its top half and blue at its bottom half.
fn two_halves(studio: &Studio) -> ContentId {
	let pixels: Vec<[u8; 4]> = (0..256).map(|index| if index < 128 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
	studio.image("halves", 16, &pixels)
}

/// Beams guide: "A Beam is an object that renders a Texture between two Attachment objects."
#[test]
fn a_beam_renders_its_texture_between_its_attachments() {
	let studio = Studio::new("beam-texture");
	let texture = two_halves(&studio);
	let picture = studio.picture(&strip("Beam", new_beam().with_property("Texture", texture), dark), 0.0);
	assert!((0..SIDE).any(|x| rgb(&picture, x, 48)[0] > 100) && (0..SIDE).any(|x| rgb(&picture, x, 48)[2] > 100));
	// the attachments stand 1.5 studs either side of the middle, 27 pixels
	assert_eq!((rgb(&picture, 10, 48), rgb(&picture, 86, 48)), ([0; 3], [0; 3]), "nothing beyond the attachments");
}

/// Beams guide: "The Texture property renders that texture across the length of the beam": stretched once over it, its first half shows on
/// one half of the beam and its other half on the other.
#[test]
fn a_beams_texture_runs_along_its_length() {
	let studio = Studio::new("beam-length");
	let texture = two_halves(&studio);
	let picture = studio.picture(&strip("Beam", new_beam().with_property("Texture", texture), dark), 0.0);
	let (one, other) = (rgb(&picture, 32, 48), rgb(&picture, 64, 48));
	assert!(one[0] > 100 && one[2] < 10 && other[2] > 100 && other[0] < 10 || one[2] > 100 && one[0] < 10 && other[0] > 100 && other[2] < 10, "{one:?} and {other:?}");
	// as wide as the beam all along
	assert!(rgb(&picture, 32, 34) == one && rgb(&picture, 32, 62) == one);
}

/// Beam.TextureContent: "The texture displayed on the beam. [...] If this property is set to Content.none, the beam displays as a solid line
/// colored by its Color property."
#[test]
fn a_beam_shows_its_texture_content() {
	let studio = Studio::new("beam-content");
	let green = studio.flat("green", [0, 255, 0, 255]);
	let of = |content: Content| shown(&studio, "Beam", new_beam().with_property("TextureContent", content), 0.0, dark).0;
	let drawn = of(Content::from_uri(green.as_str()));
	assert!(drawn[1] > 100 && drawn[0] < 10, "{drawn:?}");
	let solid = of(Content::none());
	assert!(solid[0] > 100 && solid[1] > 100 && solid[2] > 100, "{solid:?}");
}

/// Beams guide: "The Color property tints the beam's texture to either a specific hue, or to a gradient ColorSequence across its entire span."
#[test]
fn color_tints_a_beams_texture() {
	let studio = Studio::new("beam-tint");
	let yellow = studio.flat("yellow", [255, 255, 0, 255]);
	let picture = studio.picture(&strip("Beam", new_beam().with_property("Texture", yellow).with_property("Color", colors(&[(0.0, RED), (1.0, GREEN)])), dark), 0.0);
	// (Attachment0 is at +X, the picture's left)
	let (start, end) = (rgb(&picture, 24, 48), rgb(&picture, 72, 48));
	assert!(start[0] > 100 && start[1] < start[0] / 2 && end[1] > 100 && end[0] < end[1] / 2, "{start:?} to {end:?}");
	let blue = shown(&studio, "Beam", new_beam().with_property("Texture", studio.flat("yellow2", [255, 255, 0, 255])).with_property("Color", tint(BLUE)), 0.0, dark).0;
	assert_eq!(blue, [0; 3], "a yellow texture has no blue to show");
}

/// Beams guide: "If you remove either attachment object from step 4, the beam stops rendering its texture."
#[test]
fn a_beam_without_either_attachment_does_not_render() {
	for missing in ["Attachment0", "Attachment1"] {
		let mut model = strung("Beam", [at(-4.0, 0.0, 0.0), at(4.0, 0.0, 0.0)], new_beam());
		let holder = model.dom.get_by_ref(model.model).unwrap().children()[0];
		let strip = model.dom.get_by_ref(holder).unwrap().children().iter().copied().find(|&child| model.dom.get_by_ref(child).unwrap().class == "Beam").unwrap();
		let attachment = model.dom.get_by_ref(holder).unwrap().children()[if missing == "Attachment0" { 0 } else { 1 }];
		assert_ne!(strip, attachment);
		model.dom.destroy(attachment);
		assert!(extract(&model.into_document()).beams.is_empty(), "{missing}");
	}
}

/// A beam `length` studs long with a texture of `texture_length` in `mode`: how many images it shows.
fn beam_repeats(mode: u32, length: f32, texture_length: f32) -> f32 {
	let builder = new_beam().with_property("TextureMode", Enum::from_u32(mode)).with_property("TextureLength", texture_length);
	repeats(&beam_rows(&beam_between([at(0.0, 0.0, 0.0), at(length, 0.0, 0.0)], builder)))
}

fn near(a: f32, b: f32) -> bool {
	(a - b).abs() < 2e-3
}

/// Beam.TextureLength: "Sets the length of the beam's texture, dependent on TextureMode": studs for Wrap, how many times for Stretch.
#[test]
fn a_beams_texture_length_depends_on_its_mode() {
	assert!(near(beam_repeats(WRAP, 12.0, 4.0), 3.0) && near(beam_repeats(STRETCH, 12.0, 4.0), 4.0));
}

/// Beam.TextureMode: "Determines the manner in which the Texture scales and repeats."
#[test]
fn a_beams_texture_mode_sets_how_its_texture_scales() {
	// twice as long: Stretch makes the same images twice as long, Wrap shows twice as many
	assert!(near(beam_repeats(STRETCH, 16.0, 2.0), beam_repeats(STRETCH, 8.0, 2.0)));
	assert!(near(beam_repeats(WRAP, 16.0, 2.0), 2.0 * beam_repeats(WRAP, 8.0, 2.0)));
}

/// Beam.TextureMode: "This property, alongside TextureLength, determines how a beam's Texture repeats."; the guide: "A beam's TextureLength and
/// TextureMode determine how its texture repeats across its length."
#[test]
fn a_beams_texture_repeats_by_its_mode_and_length() {
	for (mode, texture_length, images) in [(STRETCH, 0.5, 0.5), (STRETCH, 3.0, 3.0), (WRAP, 0.5, 16.0), (WRAP, 3.0, 8.0 / 3.0), (STATIC, 3.0, 8.0 / 3.0)] {
		assert!(near(beam_repeats(mode, 8.0, texture_length), images), "mode {mode}, TextureLength {texture_length}");
	}
}

/// Beam.TextureMode: "When set to Enum.TextureMode.Wrap or Enum.TextureMode.Static, the texture repetitions will equal the beam's overall
/// length (in studs) divided by its TextureLength", along a curve too.
#[test]
fn wrap_and_static_repeat_a_beams_texture_every_texture_length() {
	for mode in [WRAP, STATIC] {
		for (length, texture_length) in [(8.0f32, 2.0f32), (9.0, 4.0), (3.0, 7.0)] {
			assert!(near(beam_repeats(mode, length, texture_length), length / texture_length), "{length} studs by {texture_length}");
		}
		let curved = beam_rows(&beam(new_beam().with_property("CurveSize0", 8.0f32).with_property("CurveSize1", 8.0f32).with_property("TextureMode", Enum::from_u32(mode)).with_property("TextureLength", 2.0f32)));
		let length: f32 = curved.windows(2).map(|pair| middle(&pair[0]).distance(middle(&pair[1]))).sum();
		assert!(near(repeats(&curved), length / 2.0));
	}
}

/// Beam.TextureMode: "When set to Enum.TextureMode.Stretch, the texture will repeat TextureLength times across the beam's overall length."
#[test]
fn stretch_repeats_a_beams_texture_texture_length_times() {
	for length in [2.0f32, 8.0, 31.0] {
		assert!(near(beam_repeats(STRETCH, length, 1.0), 1.0) && near(beam_repeats(STRETCH, length, 3.5), 3.5), "{length} studs");
	}
}

/// Beams guide: "Specify the texture's length and mode to affect how it repeats across the beam's length."
#[test]
fn a_beams_texture_repeats_evenly_along_it() {
	for (mode, texture_length, studs) in [(WRAP, 2.0f32, 2.0f32), (STATIC, 2.0, 2.0), (STRETCH, 4.0, 2.0)] {
		let rows = beam_rows(&beam(new_beam().with_property("TextureMode", Enum::from_u32(mode)).with_property("TextureLength", texture_length)));
		let first = image(&rows[0]).min(image(&rows[10]));
		let places: Vec<Vec3> = (0..=4).map(|index| shows(&rows, first + index as f32)).collect();
		assert!(places.windows(2).all(|pair| (pair[0].distance(pair[1]) - studs).abs() < 1e-2), "mode {mode}: {places:?}");
	}
}

/// How far, in images, a texture has moved along a beam towards Attachment1 after `time` seconds at a TextureSpeed.
fn scrolled(speed: Option<f32>, time: f32) -> f32 {
	let texture = ContentId::from("rbxassetid://1");
	let builder = || {
		let builder = new_beam().with_property("Texture", texture.clone());
		match speed {
			Some(speed) => builder.with_property("TextureSpeed", speed),
			None => builder,
		}
	};
	let at = |time: f32| image(&beam_rows(&beam_at(builder(), Vec::new(), time))[0]);
	// (a point of the image moves towards the end as the rows read ever earlier ones)
	at(0.0) - at(time)
}

/// Beam.TextureSpeed: "Sets the number of texture cycles per second at which the Texture image moves along the beam, where one cycle is a full
/// traversal of the texture's UV range."
#[test]
fn texture_speed_is_in_cycles_a_second() {
	for (speed, time) in [(0.5f32, 1.0f32), (0.5, 0.3), (3.0, 0.2), (0.0, 1.3)] {
		assert!(apart(scrolled(Some(speed), time), speed * time) < 1e-3, "{speed} for {time} s: {}", scrolled(Some(speed), time));
	}
	assert!(apart(scrolled(Some(3.0), 1.0), 0.0) < 1e-3, "after whole cycles the image is where it began");
}

/// Beam.TextureSpeed: "How far one cycle travels along the beam in studs depends on TextureMode and TextureLength."
#[test]
fn a_cycle_travels_one_image_along_a_beam() {
	// a quarter of a cycle: of a 2-stud image, and of one of two images over 8 studs
	for (mode, texture_length, studs) in [(WRAP, 2.0f32, 0.5f32), (WRAP, 4.0, 1.0), (STRETCH, 2.0, 1.0), (STRETCH, 1.0, 2.0)] {
		let of = |time: f32| {
			let builder = new_beam().with_property("Texture", ContentId::from("rbxassetid://1")).with_property("TextureMode", Enum::from_u32(mode)).with_property("TextureLength", texture_length);
			beam_rows(&beam_at(builder, Vec::new(), time))
		};
		let (before, after) = (of(0.0), of(0.25));
		let point = image(&before[3]);
		let moved = (shows(&after, point) - shows(&before, point)).dot(Vec3::X);
		assert!((moved - studs).abs() < 1e-2, "mode {mode}, TextureLength {texture_length}: {moved}");
	}
}

/// Beam.TextureSpeed: "`-2` — Texture scrolls from Attachment1 toward Attachment0, completing two cycles per second."
#[test]
fn a_texture_speed_of_minus_2_scrolls_back_twice_a_second() {
	assert!(apart(scrolled(Some(-2.0), 0.1), -0.2) < 1e-3 && apart(scrolled(Some(-2.0), 0.5), 0.0) < 1e-3, "{}", scrolled(Some(-2.0), 0.1));
}

/// Beam.TextureSpeed: "`1` — Texture scrolls from Attachment0 toward Attachment1, completing one cycle per second (default)."
#[test]
fn a_texture_scrolls_once_a_second_by_default() {
	for speed in [None, Some(1.0)] {
		assert!(apart(scrolled(speed, 0.25), 0.25) < 1e-3 && apart(scrolled(speed, 1.0), 0.0) < 1e-3, "{speed:?}: {}", scrolled(speed, 0.25));
	}
}

/// Beam.TextureSpeed: "`2` — Texture scrolls from Attachment0 toward Attachment1, completing two cycles per second."
#[test]
fn a_texture_speed_of_2_scrolls_twice_a_second() {
	assert!(apart(scrolled(Some(2.0), 0.1), 0.2) < 1e-3 && apart(scrolled(Some(2.0), 0.5), 0.0) < 1e-3, "{}", scrolled(Some(2.0), 0.1));
}

/// What the start of a textured beam reads of its image at `time`, with SetTextureOffset called at 0.5 s.
fn offset_to(speed: f32, offset: Option<f32>, time: f32) -> f32 {
	let builder = new_beam().with_property("Texture", ContentId::from("rbxassetid://1")).with_property("TextureSpeed", speed);
	image(&beam_rows(&beam_at(builder, vec![Action { texture_offset: offset, ..on_beam(0.5) }], time))[0])
}

/// Beam:SetTextureOffset(): "This method sets the current offset of the beam's texture cycle; hence, it can be used to reset the cycle by
/// passing `0` as the `offset` parameter."
#[test]
fn set_texture_offset_resets_the_cycle() {
	let rest = offset_to(0.0, None, 0.0);
	assert!(apart(offset_to(0.7, Some(0.0), 0.5), rest) < 1e-3, "back where it began");
	// and goes on from there
	assert!(apart(offset_to(0.7, Some(0.0), 0.8), rest - 0.7 * 0.3) < 1e-3);
	assert!(apart(offset_to(0.7, None, 0.8), rest - 0.7 * 0.8) < 1e-3, "not reset");
}

/// Beam:SetTextureOffset(): "The given `offset` parameter is expected to be [...] between 0 and 1, but greater values can be used. The
/// texture cycle wraps at 0 and 1, meaning the texture is in the same position when the offset is at 0 or 1."
#[test]
fn a_texture_offset_wraps_at_whole_cycles() {
	let of = |offset: f32| offset_to(0.0, Some(offset), 0.6);
	assert!(apart(of(0.0), of(1.0)) < 1e-3 && apart(of(0.25), of(3.25)) < 1e-3 && apart(of(0.25), of(0.75)) > 0.4);
}

/// Beam:SetTextureOffset(): "Increasing the offset will act in the inverse direction to the TextureSpeed property, meaning it will move the
/// texture in the opposite direction to the direction the texture animates when TextureSpeed is greater than 0."
#[test]
fn a_texture_offset_moves_the_image_against_its_speed() {
	let rest = offset_to(0.0, Some(0.0), 0.6);
	let (offset, animated) = (offset_to(0.0, Some(0.2), 0.6) - rest, offset_to(2.0, Some(0.0), 0.6) - rest);
	assert!(apart(offset, 0.2) < 1e-3 && apart(animated, -0.2) < 1e-3, "{offset} and {animated}");
}

/// Beam:SetTextureOffset(): "If the Texture property is not set, this method does nothing."
#[test]
fn a_texture_offset_does_nothing_without_a_texture() {
	let of = |offset: Option<f32>| beam_rows(&beam_at(new_beam(), vec![Action { texture_offset: offset, ..on_beam(0.5) }], 0.8)).iter().map(image).collect::<Vec<_>>();
	assert_eq!(of(Some(0.4)), of(None));
}

// Trails

fn new_trail() -> InstanceBuilder {
	InstanceBuilder::new("Trail")
}

/// Keys moving a part along X at `speed` studs a second from 0 to `until` seconds, where it then stays.
fn straight(speed: f32, until: f32) -> Vec<MotionKey> {
	let key = |at: f32| MotionKey { at, cframe: vec![speed * at, 0.0, 0.0], easing: Some("Linear".into()), ..Default::default() };
	vec![key(0.0), key(until)]
}

fn on_trail(at: f32) -> Action {
	Action { at, target: "Docs.Holder.Trail".into(), ..Default::default() }
}

fn set_trail(at: f32, property: &str, value: serde_json::Value) -> Action {
	Action { set: [(property.to_string(), value)].into(), ..on_trail(at) }
}

/// The trail between two attachments a stud above and below a part moved along `keys`, at `time`.
fn trail_at(builder: InstanceBuilder, keys: Vec<MotionKey>, actions: Vec<Action>, time: f32) -> Trail {
	let mut document = strung("Trail", [at(0.0, 1.0, 0.0), at(0.0, -1.0, 0.0)], builder).into_document();
	play(&mut document, Playback { time, actions, motion: vec![Motion { target: "Docs.Holder".into(), keys, ..Default::default() }], ..Default::default() }).trails.remove(0)
}

fn trail_vertices(trail: &Trail, eye: Vec3) -> Vec<BeamVertex> {
	let mut vertices = Vec::new();
	super::trails::triangles(trail, eye, &mut vertices);
	vertices
}

fn trail_rows(trail: &Trail) -> Vec<Row> {
	rows(&trail_vertices(trail, EYE))
}

fn trail_length(trail: &Trail) -> f32 {
	let middle = |point: &TrailPoint| (point.position0 + point.position1) * 0.5;
	trail.points.windows(2).filter(|pair| !pair[1].starts_strip).map(|pair| middle(&pair[0]).distance(middle(&pair[1]))).sum()
}

/// Trail.Attachment1: "Changing the attachments of a trail while a trail is drawing will remove all of the segments the trail has already
/// drawn."
#[test]
fn changing_attachment1_removes_a_trails_segments() {
	let whole = trail_at(new_trail(), straight(20.0, 1.0), Vec::new(), 1.0);
	assert!(whole.points.iter().any(|point| point.time < 0.3));
	let changed = trail_at(new_trail(), straight(20.0, 1.0), vec![set_trail(0.6, "Attachment1", serde_json::json!("Docs.Holder.End0"))], 1.0);
	assert!(changed.points.len() > 10 && changed.points.iter().all(|point| point.time > 0.55), "{:?}", changed.points.first());
}

/// Trail.Color: "Determines the color of the trail throughout its lifetime": a segment has the colour the sequence gives its age.
#[test]
fn a_trails_color_follows_its_segments_ages() {
	let trail = trail_at(new_trail().with_property("Lifetime", 2.0f32).with_property("Color", colors(&[(0.0, RED), (1.0, BLUE)])), straight(8.0, 1.0), Vec::new(), 1.0);
	let rows = trail_rows(&trail);
	// 1 second after the start the oldest end is half way through its life, the newest at its start
	assert!(color(&rows[0]).distance(RED.lerp(BLUE, 0.5)) < 0.03, "{}", color(&rows[0]));
	assert!(color(rows.last().expect("rows")).distance(RED) < 0.03);
}

/// Trail.Color: "If Texture is set, this color will tint the texture."
#[test]
fn color_tints_a_trails_texture() {
	let studio = Studio::new("trail-tint");
	let texture = studio.flat("yellow", [255, 255, 0, 255]);
	let tinted = |color: Vec3| shown(&studio, "Trail", new_trail().with_property("Texture", texture.clone()).with_property("Color", tint(color)).with_property("LightInfluence", 0.0f32), 0.0, dark).0;
	let (red, blue, white) = (tinted(RED), tinted(BLUE), tinted(Vec3::ONE));
	assert!(red[0] > 100 && red[1] < 10 && blue == [0; 3] && white[0] > 100 && white[1] > 100 && white[2] < 10, "{red:?} {blue:?} {white:?}");
}

/// Trails guide: "The Color property tints the trail's texture to either a specific hue or a ColorSequence."
#[test]
fn a_color_sequence_tints_a_trail_along_its_length() {
	let studio = Studio::new("trail-gradient");
	let white = studio.flat("white", [255; 4]);
	let mut scene = strip("Trail", new_trail().with_property("Texture", white).with_property("Color", colors(&[(0.0, RED), (1.0, GREEN)])).with_property("LightInfluence", 0.0f32), dark);
	// its older end at the end of its life
	(scene.trails[0].lifetime, scene.trails[0].time) = (0.011, 0.01);
	let picture = studio.picture(&scene, 0.0);
	let (old, new) = (rgb(&picture, 24, 48), rgb(&picture, 72, 48));
	assert!(new[0] > new[1] * 2 && old[1] > old[0], "{new:?} at the head, {old:?} at the tail");
}

/// Trail.Enabled: "If set to false while a trail is drawing, no new segments will be drawn, but any existing segments will be cleaned up
/// naturally when they reach the end of their Lifetime."
#[test]
fn a_disabled_trail_keeps_its_segments_until_they_expire() {
	let at = |time: f32| trail_at(new_trail().with_property("Lifetime", 1.0f32), straight(10.0, 3.0), vec![Action { enabled: Some(false), ..on_trail(1.0) }], time);
	let kept = at(1.5);
	assert!(kept.points.iter().all(|point| point.time <= 1.02) && trail_length(&kept) > 4.0 && trail_length(&kept) < 6.0, "{} studs", trail_length(&kept));
	assert!(trail_vertices(&at(2.2), EYE).is_empty(), "every segment is older than its Lifetime");
}

/// Trail.FaceCamera: "Determines whether the trail will always face the camera, regardless of its orientation."
#[test]
fn a_trail_facing_the_camera_shows_its_whole_width() {
	let of = |face: bool| {
		let mut document = strung("Trail", [at(0.0, 0.0, 1.0), at(0.0, 0.0, -1.0)], new_trail().with_property("FaceCamera", face)).into_document();
		play(&mut document, Playback { time: 1.0, motion: vec![Motion { target: "Docs.Holder".into(), keys: straight(0.5, 1.0), ..Default::default() }], ..Default::default() }).trails.remove(0)
	};
	// 2 studs between its attachments, half a stud long, seen along their line and from elsewhere
	for eye in [Vec3::new(0.25, 0.0, -40.0), Vec3::new(0.25, 40.0, 0.0), Vec3::new(0.25, -30.0, 30.0)] {
		let area = seen(&trail_vertices(&of(true), eye), eye);
		assert!((area - 1.0).abs() < 0.02, "from {eye}: {area}");
	}
}

/// Trail.FaceCamera: "A Trail is a 2D projection existing in 3D space, meaning that it may not be visible from every angle."
#[test]
fn a_flat_trail_does_not_show_from_its_edge() {
	let trail = trail_at(new_trail().with_property("FaceCamera", false), straight(4.0, 1.0), Vec::new(), 1.0);
	let (from_above, from_front) = (Vec3::new(2.0, 40.0, 0.0), Vec3::new(2.0, 0.0, -40.0));
	assert!(seen(&trail_vertices(&trail, from_above), from_above) < 1e-3 && seen(&trail_vertices(&trail, from_front), from_front) > 7.5);
}

/// Trail.LightEmission: "Determines to what degree the colors of the trail are blended with the colors behind it. It should be set in the
/// range of 0 to 1."
#[test]
fn a_trail_leaves_more_behind_it_the_higher_its_light_emission() {
	let left = background_left("Trail");
	assert!(left.windows(2).all(|pair| pair[1] > pair[0] + 5), "{left:?}");
}

/// Trail.LightEmission: "A value of 0 uses normal blending modes and a value of 1 uses additive blending."
#[test]
fn a_trail_blends_normally_at_0_and_adds_at_1() {
	blends_normally_at_0_and_adds_at_1("Trail");
}

/// Trail.LightInfluence: "Determines the degree to which the trail is influenced by the environment's lighting, clamped between 0 and 1. When
/// 0, the trail will be unaffected by the environment's lighting."
#[test]
fn light_influence_lights_a_trail() {
	let [none, half, full, over, under] = influenced("Trail", &[0.0, 0.5, 1.0, 4.0, -2.0])[..] else { unreachable!() };
	assert!(none.0 == none.1 && none.0 > 50, "at 0 the same in the dark and by day: {none:?}");
	assert!(full.0 == 0 && full.1 > 20, "at 1 black in the dark: {full:?}");
	assert!(half.0 < none.0 && half.0 > full.0, "{half:?}");
	assert!(over == full && under == none, "clamped: {over:?}, {under:?}");
}

/// Trail.LightInfluence: "See also LightEmission which specifies to what degree the colors of the trail are blended with the colors behind it."
#[test]
fn a_trails_light_influence_leaves_its_blending_alone() {
	light_influence_leaves_the_blending_to_light_emission("Trail");
}

/// Trail.LocalTransparencyModifier: "a multiplier applied to the trail's Transparency" by the formula
/// 1 - ((1 - Transparency) × (1 - LocalTransparencyModifier)).
#[test]
fn a_trails_local_transparency_modifier_multiplies_what_shows() {
	draws_the_modified_transparency("Trail");
}

/// Trail.LocalTransparencyModifier: "A value of 0 (default) has no effect on the trail's transparency."
#[test]
fn a_trails_local_transparency_modifier_of_0_changes_nothing() {
	assert_eq!(modified("Trail", None), modified("Trail", Some(0.0)));
	assert!((modified("Trail", None)[1] - 0.2).abs() < 1e-5);
}

/// Trail.LocalTransparencyModifier: "A value of 1 makes the trail completely invisible to the local client regardless of its Transparency
/// value."
#[test]
fn a_trails_local_transparency_modifier_of_1_hides_it() {
	assert!(modified("Trail", Some(1.0)).iter().all(|&shown| shown == 0.0));
	let studio = Studio::new("trail-hidden");
	let (middle, background) = shown(&studio, "Trail", new_trail().with_property("LocalTransparencyModifier", 1.0f32), 0.4, dark);
	assert_eq!(middle, background);
}

fn long_trail(max_length: Option<f32>, time: f32) -> Trail {
	let builder = new_trail().with_property("Lifetime", 5.0f32);
	trail_at(
		match max_length {
			Some(max_length) => builder.with_property("MaxLength", max_length),
			None => builder,
		},
		straight(12.0, 3.0),
		Vec::new(),
		time,
	)
}

/// Trail.MaxLength: "Sets the maximum length of the trail."
#[test]
fn a_trail_is_no_longer_than_its_max_length() {
	for max_length in [3.0f32, 7.5, 20.0] {
		for time in [0.1, 1.0, 2.5] {
			let length = trail_length(&long_trail(Some(max_length), time));
			assert!(length <= max_length + 1e-3 && length > max_length.min(12.0 * time) - 0.5, "MaxLength {max_length} at {time} s: {length}");
		}
	}
}

/// Trail.MaxLength: "This property determines the maximum length of the trail, in studs": its end stays that many studs behind the head.
#[test]
fn max_length_is_in_studs_behind_the_head() {
	let rows = trail_rows(&long_trail(Some(6.0), 2.0));
	let (tail, head) = (middle(&rows[0]).x, middle(rows.last().expect("rows")).x);
	assert!((head - 24.0).abs() < 1e-2 && head - tail <= 6.001 && head - tail > 5.6, "{tail} to {head}");
}

/// Trail.MaxLength: "Its value defaults to 0, meaning that the trail will not have a maximum length and trail segments will expire in their
/// Lifetime."
#[test]
fn a_max_length_of_0_is_no_limit() {
	for max_length in [None, Some(0.0)] {
		assert!((trail_length(&long_trail(max_length, 2.5)) - 30.0).abs() < 0.1);
	}
	let expiring = trail_at(new_trail().with_property("Lifetime", 1.0f32).with_property("MaxLength", 0.0f32), straight(12.0, 3.0), Vec::new(), 2.5);
	assert!((trail_length(&expiring) - 12.0).abs() < 0.4, "{}", trail_length(&expiring));
}

/// The distances between a trail's points, but for the one its head is still drawing.
fn steps(trail: &Trail) -> Vec<(f32, f32)> {
	let points = &trail.points[..trail.points.len() - 1];
	points.windows(2).map(|pair| (pair[1].time, pair[0].position0.distance(pair[1].position0))).collect()
}

/// Trail.MaxLength: "This property can be used alongside the MinLength property which determines the minimum length a trail must be before
/// it's drawn."
#[test]
fn a_trail_takes_a_min_and_a_max_length() {
	let of = |time: f32| trail_at(new_trail().with_property("Lifetime", 5.0f32).with_property("MinLength", 2.0f32).with_property("MaxLength", 9.0f32), straight(12.0, 3.0), Vec::new(), time);
	let long = of(2.0);
	assert!(trail_length(&long) <= 9.001 && trail_length(&long) > 6.0 && steps(&long).iter().all(|step| step.1 >= 2.0 - 1e-3), "{} studs, {:?}", trail_length(&long), steps(&long));
}

/// Trail.MinLength: "Sets the minimum length of the trail": of each of its segments, as "no new segments will be created" before its
/// attachments moved that far.
#[test]
fn a_trails_segments_are_at_least_min_length() {
	for min_length in [0.5f32, 2.0, 5.0] {
		let trail = trail_at(new_trail().with_property("Lifetime", 5.0f32).with_property("MinLength", min_length), straight(12.0, 3.0), Vec::new(), 2.9);
		assert!(steps(&trail).len() > 3 && steps(&trail).iter().all(|step| step.1 >= min_length - 1e-3 && step.1 < min_length + 0.41), "MinLength {min_length}: {:?}", steps(&trail));
	}
}

/// Trail.MinLength: "This property determines the minimum length of the trail, in studs. If neither of the trail's attachments have moved at
/// least this value, no new segments will be created and the endpoints of the current segment will be moved to the current position of the
/// attachments."
#[test]
fn a_trail_shorter_than_min_length_is_one_segment_to_its_attachments() {
	let of = |time: f32| trail_at(new_trail().with_property("MinLength", 10.0f32), straight(4.0, 3.0), Vec::new(), time);
	for time in [0.5f32, 1.0, 2.0] {
		let rows = trail_rows(&of(time));
		assert_eq!(rows.len(), 2, "one segment at {time} s");
		assert!((middle(&rows[1]).x - middle(&rows[0]).x - 4.0 * time).abs() < 1e-2, "its end at the attachments: {} to {}", middle(&rows[0]), middle(&rows[1]));
	}
}

/// Trail.MinLength: "Note that changing this property will only affect new segments that are drawn; any old segments that have already been
/// drawn will maintain their current length."
#[test]
fn a_changed_min_length_leaves_the_old_segments() {
	let before = 1.0;
	let trail = trail_at(new_trail().with_property("Lifetime", 5.0f32).with_property("MinLength", 0.5f32), straight(12.0, 3.0), vec![set_trail(before, "MinLength", serde_json::json!(4.0))], 2.9);
	// (a step of 0.6 studs takes 0.05 s: the one still growing at the change is not drawn yet)
	let (old, new): (Vec<_>, Vec<_>) = steps(&trail).into_iter().partition(|step| step.0 < before - 0.05);
	assert!(old.len() > 10 && old.iter().all(|step| step.1 >= 0.5 - 1e-3 && step.1 < 1.0), "the old ones: {old:?}");
	assert!(new.len() > 3 && new.iter().skip(1).all(|step| step.1 >= 4.0 - 1e-3 && step.1 < 4.5), "the new ones: {new:?}");
}

/// Trail.MinLength: "This property can be used alongside the MaxLength property which determines the maximum trail length before its oldest
/// segments are erased."
#[test]
fn max_length_erases_a_trails_oldest_segments() {
	let (all, kept) = (long_trail(None, 2.0), long_trail(Some(6.0), 2.0));
	assert!(kept.points.len() > 5 && kept.points.len() < all.points.len());
	let newest = &all.points[all.points.len() - kept.points.len()..];
	assert!(newest.iter().zip(&kept.points).all(|(a, b)| a.position0 == b.position0 && a.time == b.time), "the newest ones stay");
}

/// Trail.TextureContent: "The texture displayed on the trail. [...] If this property is set to Content.none, the trail displays as a solid
/// plane colored by its Color property."
#[test]
fn a_trail_shows_its_texture_content() {
	let studio = Studio::new("trail-content");
	let green = studio.flat("green", [0, 255, 0, 255]);
	let of = |content: Content| shown(&studio, "Trail", new_trail().with_property("TextureContent", content).with_property("LightInfluence", 0.0f32), 0.0, dark).0;
	let drawn = of(Content::from_uri(green.as_str()));
	assert!(drawn[1] > 100 && drawn[0] < 10, "{drawn:?}");
	let solid = of(Content::none());
	assert!(solid[0] > 100 && solid[1] > 100 && solid[2] > 100, "{solid:?}");
}

/// A trail `studs` long drawn at 8 studs a second, with a texture of `texture_length` in `mode`.
fn textured_trail(mode: u32, texture_length: f32, studs: f32) -> Trail {
	let builder = new_trail().with_property("Lifetime", 20.0f32).with_property("TextureMode", Enum::from_u32(mode)).with_property("TextureLength", texture_length);
	trail_at(builder, straight(8.0, 10.0), Vec::new(), studs / 8.0)
}

/// Trail.TextureLength: "Sets the length of the trail's texture, dependent on TextureMode. Changing this property immediately affects all
/// existing and future trail segments."
#[test]
fn a_trails_texture_length_depends_on_its_mode() {
	assert!(near(repeats(&trail_rows(&textured_trail(WRAP, 4.0, 12.0))), 3.0) && near(repeats(&trail_rows(&textured_trail(STRETCH, 4.0, 12.0))), 4.0));
	let changed = trail_at(new_trail().with_property("Lifetime", 20.0f32).with_property("TextureMode", Enum::from_u32(WRAP)).with_property("TextureLength", 4.0f32), straight(8.0, 10.0), vec![set_trail(1.4, "TextureLength", serde_json::json!(2.0))], 1.5);
	assert!(near(repeats(&trail_rows(&changed)), 6.0), "all of it, not its new end alone");
}

/// Trail.TextureMode: "Determines the manner in which the Texture scales, repeats, and moves along with the trail's attachments."
#[test]
fn a_trails_texture_mode_sets_how_its_texture_scales() {
	let count = |mode: u32, studs: f32| repeats(&trail_rows(&textured_trail(mode, 2.0, studs)));
	assert!(near(count(STRETCH, 16.0), count(STRETCH, 8.0)) && near(count(WRAP, 16.0), 2.0 * count(WRAP, 8.0)) && near(count(STATIC, 16.0), 2.0 * count(STATIC, 8.0)));
}

/// Trail.TextureMode: "This property, alongside TextureLength, determines how a trail's Texture scales, repeats, and moves along with the
/// trail's attachments. Changing this property immediately affects all existing and future trail segments."
#[test]
fn a_changed_texture_mode_takes_the_whole_trail() {
	let builder = || new_trail().with_property("Lifetime", 20.0f32).with_property("TextureMode", Enum::from_u32(STRETCH)).with_property("TextureLength", 2.0f32);
	let at = |time: f32| repeats(&trail_rows(&trail_at(builder(), straight(8.0, 10.0), vec![set_trail(1.45, "TextureMode", serde_json::json!(WRAP))], time)));
	assert!(near(at(1.4), 2.0) && near(at(1.5), 6.0), "{} then {}", at(1.4), at(1.5));
}

/// Trail.TextureMode: "When TextureMode is set to Enum.TextureMode.Wrap or Enum.TextureMode.Static, the TextureLength property sets the length
/// of the texture as it repeats across the trail's length."
#[test]
fn wrap_and_static_repeat_a_trails_texture_every_texture_length() {
	for mode in [WRAP, STATIC] {
		for (studs, texture_length) in [(8.0f32, 2.0f32), (12.0, 5.0), (4.0, 16.0)] {
			assert!(near(repeats(&trail_rows(&textured_trail(mode, texture_length, studs))), studs / texture_length), "mode {mode}: {studs} studs by {texture_length}");
		}
	}
}

/// Trail.TextureMode: "When TextureMode is set to Enum.TextureMode.Stretch, the texture will repeat TextureLength times across the trail's
/// overall length."
#[test]
fn stretch_repeats_a_trails_texture_texture_length_times() {
	for studs in [2.0f32, 8.0, 20.0] {
		assert!(near(repeats(&trail_rows(&textured_trail(STRETCH, 1.0, studs))), 1.0) && near(repeats(&trail_rows(&textured_trail(STRETCH, 2.5, studs))), 2.5), "{studs} studs");
	}
}

/// Trail.TextureMode: "If set to Enum.TextureMode.Stretch, the texture will stretch out based on the lifetime of the trail, and shrink inwards
/// if the trail's attachments stop moving."
#[test]
fn a_stretched_trail_texture_shrinks_when_the_trail_stops() {
	let of = |lifetime: f32, time: f32| {
		let rows = trail_rows(&trail_at(new_trail().with_property("Lifetime", lifetime).with_property("TextureMode", Enum::from_u32(STRETCH)).with_property("TextureLength", 2.0f32), straight(10.0, 2.0), Vec::new(), time));
		assert!(near(repeats(&rows), 2.0), "always two images");
		middle(&rows[0]).distance(middle(rows.last().expect("rows"))) / 2.0
	};
	// each image's length: longer with a longer Lifetime, and ever shorter once the part stands at 2 s
	assert!(of(1.8, 2.0) > 1.7 * of(1.0, 2.0), "{} and {}", of(1.8, 2.0), of(1.0, 2.0));
	let shrinking: Vec<f32> = [2.0, 2.25, 2.5, 2.75].iter().map(|&time| of(1.0, time)).collect();
	assert!(shrinking.windows(2).all(|pair| pair[1] < pair[0] - 0.8), "{shrinking:?}");
}

/// Where the trail shows the same point of its image at two moments, and where its head is then.
fn image_moves(mode: u32) -> [(f32, f32); 2] {
	let of = |time: f32| trail_rows(&trail_at(new_trail().with_property("Lifetime", 20.0f32).with_property("TextureMode", Enum::from_u32(mode)).with_property("TextureLength", 5.0f32), straight(8.0, 10.0), Vec::new(), time));
	let (before, after) = (of(1.0), of(1.5));
	let point = image(&before[before.len() / 2]);
	[(shows(&before, point).x, middle(before.last().unwrap()).x), (shows(&after, point).x, middle(after.last().unwrap()).x)]
}

/// Trail.TextureMode: "If set to Enum.TextureMode.Wrap, the texture will be tiled as the length of the trail changes, but the textures will
/// remain stationary relative to their attachments."
#[test]
fn a_wrapped_trail_texture_moves_with_the_attachments() {
	let [before, after] = image_moves(WRAP);
	assert!((after.1 - before.1 - 4.0).abs() < 1e-2 && ((after.1 - after.0) - (before.1 - before.0)).abs() < 1e-2, "{before:?} then {after:?}");
}

/// Trail.TextureMode: "If set to Enum.TextureMode.Static, the texture will be rolled out as the attachments move, and they will remain in place
/// until their lifetime is met. This setting is ideal for trail textures that should appear \"stamped\" where rendered, such as paw prints or
/// tire tracks."
#[test]
fn a_static_trail_texture_stays_where_it_was_stamped() {
	let [before, after] = image_moves(STATIC);
	assert!((after.1 - before.1 - 4.0).abs() < 1e-2 && (after.0 - before.0).abs() < 1e-2, "{before:?} then {after:?}");
	// and still once the trail's start has expired
	let of = |time: f32| trail_rows(&trail_at(new_trail().with_property("Lifetime", 1.0f32).with_property("TextureMode", Enum::from_u32(STATIC)).with_property("TextureLength", 5.0f32), straight(8.0, 10.0), Vec::new(), time));
	let (before, after) = (of(2.0), of(2.4));
	let point = image(&before[before.len() * 3 / 4]);
	assert!((shows(&before, point).x - shows(&after, point).x).abs() < 1e-2);
}

/// Trail.Transparency: "Sets the transparency of the trail's segments over its Lifetime. This value is a NumberSequence, meaning it can be a
/// static value or can change throughout the lifetime of the trail segments."
#[test]
fn a_trails_transparency_follows_its_segments_ages() {
	let trail = trail_at(new_trail().with_property("Lifetime", 2.0f32).with_property("Transparency", numbers(&[(0.0, 0.0), (1.0, 1.0)])), straight(8.0, 1.0), Vec::new(), 1.0);
	let rows = trail_rows(&trail);
	assert!((rows[0][0].color[3] - 0.5).abs() < 0.03 && rows[rows.len() - 1][0].color[3] > 0.97);
}

/// Trails guide: "It can be a consistent value or a NumberSequence with ranges from 0 (totally opaque) to 1 (fully clear)."
#[test]
fn a_trail_is_opaque_at_0_and_clear_at_1() {
	let studio = Studio::new("trail-clear");
	let over = |transparency: f32, background: f32| shown(&studio, "Trail", new_trail().with_property("Transparency", constant(transparency)).with_property("LightInfluence", 0.0f32), background, dark);
	assert_eq!(over(0.0, 0.1).0, over(0.0, 0.7).0, "nothing behind shows through");
	let (clear, background) = over(1.0, 0.5);
	assert_eq!(clear, background);
}

/// Trails guide: "By default, the graph defaults to a straight line and the trail is of consistent opacity."
#[test]
fn a_new_trail_is_as_opaque_all_along() {
	let rows = trail_rows(&trail_at(new_trail(), straight(8.0, 1.0), Vec::new(), 1.0));
	assert!(rows.len() > 5 && rows.iter().all(|row| row[0].color[3] == rows[0][0].color[3] && row[0].color[3] > 0.0));
}

/// Trail.WidthScale: "scales the width of the trail over the course of its lifetime": from its whole width at the head to none at the end of a
/// segment's life.
#[test]
fn width_scale_narrows_a_trail_with_age() {
	let rows = trail_rows(&trail_at(new_trail().with_property("Lifetime", 2.0f32).with_property("WidthScale", numbers(&[(0.0, 1.0), (1.0, 0.0)])), straight(8.0, 1.0), Vec::new(), 1.0));
	assert!((width(&rows[0]) - 1.0).abs() < 0.06 && (width(rows.last().expect("rows")) - 2.0).abs() < 0.06, "{} to {}", width(&rows[0]), width(rows.last().unwrap()));
}

/// Trail.WidthScale: "Values can range between 0 and 1, acting as a multiplier on the distance between the trail's attachments. For example, if
/// the trail's attachments are 2 stud's apart and the value of this property is 0.5, the trail's width will be 1 stud and the trail will be
/// centered between the two attachments."
#[test]
fn a_width_scale_of_a_half_is_half_the_attachments_distance() {
	let rows = trail_rows(&trail_at(new_trail().with_property("WidthScale", constant(0.5)), straight(8.0, 1.0), Vec::new(), 1.0));
	assert!(rows.iter().all(|row| (width(row) - 1.0).abs() < 1e-4 && middle(row).y.abs() < 1e-4));
}

/// Trail:Clear(): "This method immediately clears all segments of the trail".
#[test]
fn clear_removes_a_trails_segments() {
	let of = |actions: Vec<Action>| trail_at(new_trail(), straight(8.0, 1.0), actions, 1.5);
	assert!(trail_length(&of(Vec::new())) > 3.0);
	// (standing still since 1 s, what it has made since has no length)
	assert_eq!(trail_length(&of(vec![Action { clear: true, ..on_trail(1.2) }])), 0.0);
}

/// Trail:Clear(): "Calling this method only affects existing segments. To clear existing trail segments and temporarily prevent new segments
/// from being drawn, toggle the trail's Enabled property to false at the same time."
#[test]
fn a_cleared_trail_draws_new_segments_unless_disabled() {
	let of = |enabled: Option<bool>| trail_at(new_trail(), straight(8.0, 2.0), vec![Action { clear: true, enabled, ..on_trail(1.0) }], 1.5);
	let going_on = of(None);
	assert!((trail_length(&going_on) - 4.0).abs() < 0.3 && going_on.points.iter().all(|point| point.time > 0.95), "{} studs", trail_length(&going_on));
	assert!(trail_vertices(&of(Some(false)), EYE).is_empty());
}

/// Trails guide: "The Texture property renders a texture across the length of the trail."
#[test]
fn a_trails_texture_runs_along_its_length() {
	let studio = Studio::new("trail-length");
	let texture = two_halves(&studio);
	let picture = studio.picture(&strip("Trail", new_trail().with_property("Texture", texture).with_property("LightInfluence", 0.0f32), dark), 0.0);
	let (one, other) = (rgb(&picture, 32, 48), rgb(&picture, 64, 48));
	assert!(one[0] > 100 && one[2] < 10 && other[2] > 100 && other[0] < 10 || one[2] > 100 && one[0] < 10 && other[0] > 100 && other[2] < 10, "{one:?} and {other:?}");
}

/// Trails guide: "If you remove either Attachment object from step 2, the trail stops rendering its texture."
#[test]
fn a_trail_without_either_attachment_does_not_render() {
	for index in [0, 1] {
		let mut model = strung("Trail", [at(0.0, 1.0, 0.0), at(0.0, -1.0, 0.0)], new_trail());
		let holder = model.dom.get_by_ref(model.model).unwrap().children()[0];
		let attachment = model.dom.get_by_ref(holder).unwrap().children()[index];
		model.dom.destroy(attachment);
		assert!(extract(&model.into_document()).trails.is_empty(), "Attachment{index}");
	}
}

/// Trails guide: "Specify the texture's length and mode to affect how it scales, repeats, and moves along with the trail's attachments."
#[test]
fn a_trails_texture_repeats_evenly_along_it() {
	for (mode, texture_length) in [(WRAP, 2.0f32), (STATIC, 2.0), (STRETCH, 4.0)] {
		let rows = trail_rows(&textured_trail(mode, texture_length, 8.0));
		let first = image(&rows[0]).min(image(rows.last().unwrap()));
		let places: Vec<Vec3> = (0..=4).map(|index| shows(&rows, (first + index as f32).min(image(&rows[0]).max(image(rows.last().unwrap()))))).collect();
		assert!(places.windows(2).all(|pair| (pair[0].distance(pair[1]) - 2.0).abs() < 1e-2), "mode {mode}: {places:?}");
	}
}
