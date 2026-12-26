//! What the crate `render` has of `video`, which itself is in `video`

use super::*;
use glam::Vec3;
use rayon::prelude::*;

/// What a moment draws, for framing a clip: the box of its parts as they draw and of its beams' and
/// trails' ends and points, and its live particles (centre, side).
#[doc(hidden)]
pub struct Drawn {
	#[doc(hidden)]
	pub solid: Option<(Vec3, Vec3)>,
	#[doc(hidden)]
	pub particles: Vec<(Vec3, f32)>,
}

#[doc(hidden)]
pub fn drawn(renderer: &Renderer, scene: &Scene) -> Drawn {
	let mut boxes: Vec<(Vec3, Vec3)> = Vec::new();
	if !scene.parts.is_empty()
		&& let Some(parts) = scene.framing_bounds_drawn(&renderer.drawn_boxes(scene))
	{
		boxes.push(parts);
	}
	let mut points: Vec<Vec3> = scene.beams.iter().flat_map(|beam| [Vec3::from(beam.attachment0.translation), Vec3::from(beam.attachment1.translation)]).collect();
	points.extend(scene.trails.iter().flat_map(|trail| trail.points.iter().flat_map(|point| [point.position0, point.position1])));
	if let Some(first) = points.first() {
		boxes.push(points.iter().fold((*first, *first), |(low, high), point| (low.min(*point), high.max(*point))));
	}
	let particles = scene.particles.par_iter().flat_map_iter(|emitter| crate::render::particles::simulate(emitter).into_iter().filter(|particle| particle.opacity > 0.0).map(|particle| (particle.position, particle.size))).collect();
	Drawn { solid: boxes.into_iter().reduce(|(low, high), (min, max)| (low.min(min), high.max(max))), particles }
}

/// The box an orbit frames for one scene, as a clip's moment frames it ([`drawn`]): `render --map`
/// frames the model alone this way.
#[doc(hidden)]
pub fn subject_box(renderer: &Renderer, scene: &Scene) -> Option<(Vec3, Vec3)> {
	clip_box(vec![drawn(renderer, scene)])
}

/// The box a clip's moments draw: their parts, beams and trails, and their particles pooled, the
/// farthest few each way left out as stray sparks would shrink the rest (the few drifting off a burst
/// late are a few of the clip's particles, where one moment's own would count them all).
#[doc(hidden)]
pub fn clip_box(moments: Vec<Drawn>) -> Option<(Vec3, Vec3)> {
	let mut boxes: Vec<(Vec3, Vec3)> = moments.iter().filter_map(|moment| moment.solid).collect();
	let particles: Vec<(Vec3, f32)> = moments.into_iter().flat_map(|moment| moment.particles).collect();
	if !particles.is_empty() {
		boxes.push(robust_box(&particles));
	}
	boxes.into_iter().reduce(|(low, high), (min, max)| (low.min(min), high.max(max)))
}

/// The box of particles (centre, side) without the farthest 3 % each way, padded by half the median
/// particle's side: their images' soft edges and empty margins leave most of a square clear.
#[doc(hidden)]
pub fn robust_box(particles: &[(Vec3, f32)]) -> (Vec3, Vec3) {
	let trim = if particles.len() >= 30 { particles.len() * 3 / 100 } else { 0 };
	let mut low = Vec3::ZERO;
	let mut high = Vec3::ZERO;
	for axis in 0..3 {
		let mut values: Vec<f32> = particles.iter().map(|(position, _)| position[axis]).collect();
		values.sort_by(f32::total_cmp);
		low[axis] = values[trim];
		high[axis] = values[values.len() - 1 - trim];
	}
	let mut sizes: Vec<f32> = particles.iter().map(|(_, size)| size.max(0.0)).collect();
	sizes.sort_by(f32::total_cmp);
	let half = sizes[sizes.len() / 2] * 0.5;
	(low - Vec3::splat(half), high + Vec3::splat(half))
}
