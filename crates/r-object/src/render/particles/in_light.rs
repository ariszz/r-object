//! What the crate `light` has of `render::particles`, which itself is in `effects`

use glam::Vec3;
use std::sync::Arc;
use super::super::resources::TextureUse;

/// One particle of a snapshot.
#[derive(Clone, Copy, Debug)]
pub struct Particle {
	pub position: Vec3,
	pub velocity: Vec3,
	pub age: f32,
	/// Side of the square, studs, and Squash.
	pub size: f32,
	pub squash: f32,
	/// Degrees, clockwise on screen.
	pub rotation: f32,
	/// sRGB.
	pub color: Vec3,
	pub opacity: f32,
	/// Flipbook frame, the next one and the blend towards it.
	pub frames: (u32, u32, f32),
	/// Emitted by Rate, not by Emit (`quads` thins those far off).
	pub rate: bool,
	/// Its emission's stream (Rate's count up from 1, bursts from 2^40): which particle it is from frame
	/// to frame, whatever dies around it (`quads` thins by it).
	pub stream: u64,
}

/// Precomputed camera-independent per-emitter summaries so `encode` never scans all particles.
#[derive(Clone, Copy, Debug)]
#[doc(hidden)]
pub struct EmitterSummary {
	/// The box a Roblox client's occlusion culling tests the emitter by, where it stands before its ZOffset (as `r-object cost` boxes it):
	/// each particle a square of twice its size round its place (`position +/- size.max(0)`).
	pub occlusion_box: Option<(Vec3, Vec3)>,
	/// Tight AABB of particle center positions alone (before `follow_offset`).
	pub pos_bounds: Option<(Vec3, Vec3)>,
	/// Maximum corner reach `size * (1 + |squash|) * sqrt(2)` across particles.
	pub corner_reach: f32,
	/// Maximum particle `size` across particles.
	pub max_size: f32,
	/// `ParticleEmitter::reach` with these particles alive: what orders emitters at one distance.
	pub reach: (Vec3, Vec3),
	/// Whether any particle is a burst (`!particle.rate`).
	pub has_non_rate: bool,
}

/// Precomputed camera-independent CPU IEEE-754 trig/fade/velocity data per particle so
/// `encode: particles` does zero trig/pow/sqrt while remaining bit-identical to the reference path.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct PrecomputedParticle {
	#[doc(hidden)]
	pub vel_norm: Vec3,
	#[doc(hidden)]
	pub sin_r: f32,
	#[doc(hidden)]
	pub cos_r: f32,
	#[doc(hidden)]
	pub huge_fade: f32,
	#[doc(hidden)]
	pub stretch: f32,
	#[doc(hidden)]
	pub vel_ok: bool,
}

/// Every emitter's particles (camera-independent) and texture bind group.
pub struct PreparedParticles {
	#[doc(hidden)]
	pub particles: Vec<Vec<Particle>>,
	#[doc(hidden)]
	pub pre: Vec<Vec<PrecomputedParticle>>,
	#[doc(hidden)]
	pub groups: Vec<ParticleGroup>,
	#[doc(hidden)]
	pub summaries: Vec<EmitterSummary>,
	#[doc(hidden)]
	pub drawn_count: usize,
}

impl PreparedParticles {
	/// Precomputed summary for one emitter.
	#[doc(hidden)]
	pub fn summary(&self, emitter: usize) -> Option<&EmitterSummary> {
		self.summaries.get(emitter)
	}

	/// Texture bind group for one emitter.
	#[doc(hidden)]
	pub fn group(&self, emitter: usize) -> &wgpu::BindGroup {
		self.groups[emitter].group.as_ref()
	}

	/// How many particles draw (any opacity).
	#[doc(hidden)]
	pub fn drawn(&self) -> usize {
		self.drawn_count
	}

	/// The box the live particles fill at this moment (each a square of its size round its place).
	#[doc(hidden)]
	pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
		self.particles.iter().flatten().filter(|particle| particle.opacity > 0.0).fold(None, |bounds, particle| {
			let half = Vec3::splat(particle.size.max(0.0) * 0.5);
			let (low, high) = (particle.position - half, particle.position + half);
			Some(bounds.map_or((low, high), |(min, max): (Vec3, Vec3)| (min.min(low), max.max(high))))
		})
	}
}

/// An emitter's texture bind group and what of it loaded.
#[derive(Clone)]
#[doc(hidden)]
pub struct ParticleGroup {
	pub group: Arc<wgpu::BindGroup>,
	/// Its texture loaded: one that did not draws no particle.
	pub texture: bool,
	/// Its texture's width and height, none for one that did not load or stands in for another.
	pub texture_size: Option<(u32, u32)>,
	/// Which of its layers draw.
	pub layers: LayersLoaded,
	/// Why its texture or a layer of it is not drawn, or is drawn from a stand-in, each by what it was loaded as: a
	/// render reports each once, with the first emitter it is met on, and keeps them here for every emitter of the
	/// group (the live fast path's cached entries, live_gpu::FastEffectBindings).
	pub reasons: Arc<[(LoadedAs, String)]>,
}

/// What a particle texture was loaded as: an emitter's own by its key (None), a layer's by its key and use.
#[doc(hidden)]
pub type LoadedAs = (Option<TextureUse>, String);

/// Whether an emitter's detail and warp did not fail to load (true where it has none): one that did draws as none, the
/// texture's own colour kept and its reads unmoved.
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct LayersLoaded {
	pub detail: bool,
	pub warp: bool,
}
