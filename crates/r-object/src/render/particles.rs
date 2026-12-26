//! ParticleEmitters (notes/render.md "Particles"): a deterministic, seeded snapshot of each emitter's
//! steady state (Studio's own particles are random), turned into quads for every view on the CPU
//! (their orientation depends on the camera) and drawn with the transparent geometry into the
//! √-space scene target.

use std::collections::{HashMap, VecDeque};
use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};
use wgpu::util::DeviceExt;

use super::camera::Camera;
use super::pipelines::{DEPTH_FORMAT, HDR_FORMAT, Maker, SAMPLE_COUNTS};
use crate::scene::particles::{BornWith, Launch, ParticleEmitter, color_at, cylinder_beyond, number_at, number_integral};
use crate::scene::Scene;

#[doc(hidden)]
pub use r_object_scene::render::particles::in_scene;
#[doc(hidden)]
pub use r_object_draw::render::particles::in_draw;
#[doc(hidden)]
pub use r_object_light::render::particles::in_light;
pub(crate) use in_scene::{LONGEST_LIFE, NORMALS};
pub use in_scene::PARTICLE_RADIANCE;
pub use in_draw::ParticleVertex;
pub(crate) use in_light::{EmitterSummary, LayersLoaded, LoadedAs, ParticleGroup, PrecomputedParticle};
pub use in_light::{Particle, PreparedParticles};

const COMMON: &str = include_str!("../../shaders/common.wgsl");
const PARTICLE: &str = include_str!("../../shaders/particle.wgsl");
const LEGACY: &str = include_str!("../../shaders/legacy.wgsl");

/// No emitter keeps more particles than this in a snapshot.
#[doc(hidden)]
pub const MAX_PARTICLES: usize = 4096;

/// A VelocityParallel or VelocityPerpendicular particle moving at most this many studs a second draws
/// nothing (particle-slow-orient: at Speed 0 Studio shows nothing, at 0.0635 they turn as faster ones;
/// particle-slow-speeds: arrows at 0.0005 draw; `fixtures/particle-probes.luau` "slow" in a Roblox
/// client, 0.747: none at 1e-4 or below and every one from 1.1e-4, along the world's axes, (1, 1, 1),
/// towards the camera and across it, flying or frozen, parallel and perpendicular alike; along (1, 1, 0)
/// one at 1e-4 a rounding over. By the speed it has then: ones slowed by Drag from 1 stud a second go
/// once under it, Drag 13 kept at 1.06e-4 a second in, 13.3 gone at 8.6e-5). Effects in models scaled
/// down keep their tiny speeds: a game's black hole, at Scale 0.01, has three Brightness-22 flipbooks
/// at 1.8e-5 to 2.8e-5 studs a second that the client never draws, and r-object drew them.
const SLOWEST_ORIENTED: f32 = 1e-4;

/// A Random flipbook's phase for each of an emitter's first 256 particles, in 120ths of a step (its
/// particle `index`: [`flipbook`]): a Roblox client steps particle `index` at floor(age · FlipbookFramerate +
/// phase), the phase the same for that index in every emitter and session (0.747 on the sim's exact
/// 60-frames-a-second clock, `fixtures/playback-timing.luau` "random": 64 emitters at once per index,
/// framerate 1, each index in two sessions alike to the 60th of a step; a held-out session of fresh
/// emitters and other indices alike). The middles of the measured 60ths are kept, and 0 where a particle
/// stepped as if its phase were none (indices 9, 11 and 118: a step at a whole frame shows the step
/// before, as an unblended Loop's does). Indices 128-255 are their own, not 0-127's again (in two
/// sessions, 128 indices alike to the 60th); a particle's other random draws leave its phase as it is
/// (emitters with a random Lifetime, Speed and SpreadAngle step indices 0-3 and 128-131 at these). The
/// phases are not random: consecutive indices lie about 29/60 of a step apart and every other one
/// within a few 60ths, but no generator gives them (xorshift, murmur, Wang, PCG and other hashes of the
/// index with any 17-bit salt, read as top, low or modular bits; xorshift and sine hashes, mt19937,
/// minstd and PCG streams). Past index 255 the phase is the particle's own random draw.
const RANDOM_PHASES: [u8; 256] = [
	51, 97, 35, 13, 71, 117, 53, 17, 75, 0, 57, 0, 57, 115, 51, 3, //
	61, 119, 55, 23, 79, 17, 75, 27, 83, 21, 79, 79, 9, 73, 3, 81, //
	13, 77, 7, 101, 33, 95, 27, 105, 37, 99, 31, 53, 113, 47, 107, 87, //
	27, 81, 21, 1, 61, 117, 55, 37, 95, 31, 89, 9, 67, 3, 61, 43, //
	101, 39, 95, 79, 15, 73, 9, 113, 49, 107, 43, 23, 79, 21, 79, 57, //
	115, 55, 113, 91, 29, 89, 27, 5, 63, 3, 61, 101, 33, 99, 31, 15, //
	67, 13, 65, 49, 101, 47, 99, 83, 15, 81, 13, 9, 69, 113, 51, 21, //
	79, 3, 63, 79, 17, 61, 0, 89, 29, 73, 11, 85, 23, 69, 5, 97, //
	35, 81, 17, 35, 91, 17, 75, 45, 103, 29, 85, 95, 33, 89, 27, 107, //
	43, 101, 39, 43, 101, 39, 95, 55, 113, 49, 107, 53, 105, 47, 99, 65, //
	117, 59, 111, 1, 53, 117, 47, 13, 65, 7, 59, 73, 21, 81, 31, 83, //
	33, 93, 41, 81, 29, 89, 39, 91, 41, 101, 49, 33, 95, 41, 105, 43, //
	107, 53, 117, 41, 103, 49, 113, 51, 115, 61, 3, 105, 47, 119, 61, 117, //
	59, 9, 73, 113, 55, 5, 69, 3, 67, 17, 81, 63, 3, 77, 17, 75, //
	15, 87, 29, 71, 11, 83, 25, 81, 23, 95, 37, 21, 89, 19, 87, 25, //
	93, 23, 91, 29, 97, 27, 95, 33, 101, 31, 99, 101, 43, 99, 41, 105, //
];

/// Marsaglia's xorshift32 (shifts 13, 17, 5): a Random flipbook's frame is this of its particle's key
/// ([`flipbook`]) modulo the frame count.
fn xorshift32(mut x: u32) -> u32 {
	x ^= x << 13;
	x ^= x >> 17;
	x ^= x << 5;
	x
}

/// Seconds within which a particle's age counts as reaching its Lifetime ([`particle`]): f32 frame times
/// land a few microseconds either side of a whole frame, and a client's 0.0667 s Lifetime ends at 4 frames
/// (66.667 ms), as if it counted in coarser steps (whole milliseconds would do).
const AGE_EDGE: f32 = 1e-4;

/// Seconds within which a frozen particle's spawning-clock age still counts as within its Lifetime
/// ([`particle`]).
const LIFE_EDGE: f32 = 1e-5;

/// How far past a whole frame an unblended OneShot, Loop or PingPong flipbook's position must be to show
/// that frame: a Roblox client shows the frame before at a whole one (render::particles::flipbook). The frame it starts
/// at shows from the start: "each particle begins at a random frame" (FlipbookStartRandom), the last one as often as the first.
const FRAME_REACHED: f32 = 1e-4;

/// Soft particles: a particle's opacity fades in over this many times its Size of view depth in front
/// of the surface behind it (particle-soft, particle-soft-size: linear, exactly one Size).
#[doc(hidden)]
pub const SOFT_DEPTH: f32 = 1.0;

/// Only a quad facing the camera fades that way. One of any other Orientation (FacingCameraWorldUp, VelocityParallel,
/// VelocityPerpendicular) does not, or only within this many studs: squares of Size 0.5 to 3 standing 0.05 to 3.6 studs before a wall
/// show all of their light at every gap, still or moving, where FacingCamera ones show gap / Size of it. An attack's
/// ground ring or scorch mark a fraction of a stud over the floor draws plainly in the engine, where fading over its Size
/// left almost nothing (notes/render.md).
#[doc(hidden)]
pub const FLAT_SOFT_DEPTH: f32 = 1e-3;

/// Huge particles fade by their Size alone (vfx-particle-cover, -cover2: a white square covering the
/// view, 6, 60 or 600 studs off, shows 0.99 / 0.94 / 0.83 / 0.65 / 0.50 / 0.30 / 0.11 / 0.01 of itself
/// at Size 1,000 / 3,000 / 10,000 / 20,000 / 30,000 / 45,000 / 60,000 / 70,000 and none beyond;
/// 1 - (Size / 67,441)^0.883 within 0.010 rms).
#[doc(hidden)]
pub fn huge_fade(size: f32) -> f32 {
	(1.0 - (size.max(0.0) / 67_441.0).powf(0.883)).clamp(0.0, 1.0)
}

/// The most a view's particles may cover, in viewports' worth of blended pixels: beyond it every
/// emitter is thinned evenly, so that no render pass runs long (a GPU pass of seconds can reset the
/// driver for every application). Studio thins nothing (particle-overdraw: 50 to 600 faint particles
/// over the whole view add up in full), so the cap only guards the driver: 4,096 views is 0.35 s of
/// blending at 4K on a 16 GB GPU. A character's aura covers about 6, an orb 1.2, a cutscene's
/// explosion 200-280, its steady emitters 730.
pub const MAX_OVERDRAW: f32 = 4096.0;
/// The seeds of each particle's fixed draws against the thinnings' shares (`thinned`), mixed with its
/// emitter's: the overdraw cap's, the far Rate's.
#[doc(hidden)]
pub const OVERDRAW_SEED: u64 = 0x6F76_6572_6472_6177;
#[doc(hidden)]
pub const RATE_SEED: u64 = 0x7261_7465_5F6C_6F64;
/// The share of a thinning's kept particles that fade (`thinned`).
#[doc(hidden)]
pub const THIN_MARGIN: f32 = 0.2;

/// How many evenly spaced values Size, Squash, Transparency and Color are sampled into.
const SEQUENCE_SAMPLES: usize = 32;

/// A VelocityPerpendicular particle moving within this angle (radians) of straight up or down takes
/// its image's turn from its emitter's frame (`quads`): an effect's portal, 4.4e-8 off, draws nothing in
/// Studio, a copy turned 1e-6 off draws as one tilted by that (vfx-tilt).
#[doc(hidden)]
pub const VERTICAL: f32 = 2.5e-7;

/// A [`ParticleVertex`]'s layers ([`QuadLayers`]), in a buffer of their own that only emitters with layers fill, one for
/// one with their particle vertices: where the corner reads the detail (xy) and the warp (zw); the corner in its
/// flipbook frame (xy) and the frame's size in the sheet (zw); the matrices (by columns) from a warp vector to the move
/// of the frame's read and of the detail's; AlphaErosion, and 1 where the detail and the warp draw.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct LayerVertex {
	pub layer_uv: [f32; 4],
	pub local: [f32; 4],
	pub warp_base: [f32; 4],
	pub warp_detail: [f32; 4],
	pub layer: [f32; 4],
}

impl LayerVertex {
	const ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![7 => Float32x4, 8 => Float32x4, 9 => Float32x4, 10 => Float32x4, 11 => Float32x4];

	fn layout() -> wgpu::VertexBufferLayout<'static> {
		wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<LayerVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &Self::ATTRIBUTES }
	}
}

/// A particle's layers at its age (crate::scene::particles::Layers): each drawn layer's pose, the warp's strengths and
/// AlphaErosion ([`particle_layers`]).
#[derive(Clone, Copy, Debug, Default)]
pub struct ParticleLayers {
	pub detail: Option<LayerPose>,
	pub warp: Option<LayerPose>,
	pub base_warp: f32,
	pub detail_warp: f32,
	pub erosion: f32,
}

/// How a layer lies over its particle's quad: its Size and Squash, its clockwise turn in degrees and how far it has
/// scrolled, in its texture's widths.
#[derive(Clone, Copy, Debug, Default)]
pub struct LayerPose {
	pub size: f32,
	pub squash: f32,
	pub turn: f32,
	pub scroll: glam::Vec2,
}

impl LayerPose {
	/// The layer's texture coordinates as a function of a point of the unturned quad (0..1 across, 0..1 down, its middle
	/// at 0.5): its linear part (columns) and where the middle lands. Squashed as a particle is ([`squash_stretch`]),
	/// turned clockwise on screen, scaled about the middle, then scrolled.
	#[doc(hidden)]
	pub fn mapping(&self) -> (glam::Mat2, glam::Vec2) {
		let stretch = squash_stretch(self.squash);
		// Size 0 reads the texture's smallest mip, its mean colour (particle-layers' detail-size0)
		let size = self.size.max(1e-4);
		let (sin, cos) = self.turn.to_radians().sin_cos();
		// the texture point a screen point shows, the image turned clockwise (y down): its transpose turns back
		let unturn = glam::Mat2::from_cols(glam::Vec2::new(cos, -sin), glam::Vec2::new(sin, cos));
		let scale = glam::Mat2::from_diagonal(glam::Vec2::new(stretch / size, 1.0 / (size * stretch)));
		(scale * unturn, glam::Vec2::splat(0.5) + self.scroll)
	}

	/// A vector of the layer's texture turned onto the screen with it (y down).
	#[doc(hidden)]
	pub fn turned(&self) -> glam::Mat2 {
		let (sin, cos) = self.turn.to_radians().sin_cos();
		glam::Mat2::from_cols(glam::Vec2::new(cos, sin), glam::Vec2::new(-sin, cos))
	}
}

/// How much Squash s stretches a quad's height and narrows its width: by 1 + s, or for s < 0 squashed to 1 / (1 - s)
/// (particle-basic: arrow-squash 0.5 is 1.52 tall and 0.65 wide; particle-orient: -0.5 the reverse, 1 and 2 stretch 2
/// and 3 times)
fn squash_stretch(squash: f32) -> f32 {
	if squash >= 0.0 { 1.0 + squash } else { 1.0 / (1.0 - squash) }
}

/// SplitMix64: a small, fast, seedable generator (the snapshot only needs to be repeatable).
#[doc(hidden)]
pub struct Rng(#[doc(hidden)] pub u64);

impl Rng {
	#[doc(hidden)]
	pub fn new(seed: u64, stream: u64) -> Self {
		let mut rng = Rng(seed ^ stream.wrapping_mul(0x9E37_79B9_7F4A_7C15));
		rng.next();
		rng
	}

	fn next(&mut self) -> u64 {
		self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
		let mut z = self.0;
		z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
		z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
		z ^ (z >> 31)
	}

	/// Uniform in [0, 1).
	#[doc(hidden)]
	pub fn unit(&mut self) -> f32 {
		(self.next() >> 40) as f32 / (1u64 << 24) as f32
	}

	#[doc(hidden)]
	pub fn range(&mut self, (min, max): (f32, f32)) -> f32 {
		min + (max - min) * self.unit()
	}
}

/// A Cylinder's and a Disc's frame in the part for each EmissionDirection (`Enum.NormalId` order):
/// its X axis, the Cylinder's (from its full end to the one ShapePartial scales), and its Y axis, the
/// direction itself, across the Disc (particle-shape-partial: cones from each face; Top keeps the
/// part's axes, Bottom turns them about X, the four sides put Z up).
const SHAPE_FRAMES: [[Vec3; 3]; 6] = [
	[Vec3::Z, Vec3::X, Vec3::Y],
	[Vec3::X, Vec3::Y, Vec3::Z],
	[Vec3::NEG_X, Vec3::Z, Vec3::Y],
	[Vec3::NEG_Z, Vec3::NEG_X, Vec3::Y],
	[Vec3::X, Vec3::NEG_Y, Vec3::NEG_Z],
	[Vec3::X, Vec3::NEG_Z, Vec3::Y],
];

/// Where along a Cylinder's axis a particle starts (0 at its full end, 1 at the end ShapePartial
/// scales) and the radius's scale there, for a uniform `u`: the scale runs linearly from 1 to
/// ShapePartial, through 0 and out again for a negative one (particle-shape-taper: -0.5 closes two
/// thirds along and opens to 0.3 of the radius by the end).
///
/// From ShapePartial 0 to 1 Studio does not spread them evenly: it takes a scale σ evenly between
/// ShapePartial and 1 and puts the particle as far along the axis as the share of the volume (the
/// side's area for the surface style) between the narrow end and the scale σ, so
/// t = (σ³ - p³) / (1 - p³), (σ² - p²) / (1 - p²) on the side: a cone (0) crowds its full end as u³
/// (a fifth of its particles in the first 1 % of its length, the rest thinning towards the tip but
/// never gone; particle-cylinder-axis: 2000 faint particles per Cylinder, their light along the axis
/// read as counts, Studio's quantiles of the cone 0.002 / 0.020 / 0.100 / 0.316 / 0.728 at 0.1 / 0.3 /
/// 0.5 / 0.7 / 0.9 where u³ gives 0.001 / 0.027 / 0.125 / 0.343 / 0.729 and an even spread 0.035 /
/// 0.112 / 0.206 / 0.331 / 0.536; the side's u²: 0.013 / 0.085 / 0.239 / 0.470 / 0.811 against
/// 0.01 / 0.09 / 0.25 / 0.49 / 0.81), and near 1 it is all but even (0.75 and 0.9 within 0.02 of an
/// even spread's quantiles). Past 1 and below 0 a client carries the Cylinder on past its wider end,
/// the radius still growing linearly, and crowds particles there, densest at the far side
/// ([`cylinder_beyond`]'s measured quantiles; 14 of one game's Cylinders are above 1, none below
/// 0): ShapePartial 2 puts 39 % of them up to a tenth of the length past its wide end, where an even
/// spread over the volume kept them all inside.
#[doc(hidden)]
pub fn taper(partial: f32, surface: bool, u: f32) -> (f32, f32) {
	if (partial - 1.0).abs() < 1e-3 {
		return (u, 1.0);
	}
	if (0.0..1.0).contains(&partial) {
		let power = if surface { 2 } else { 3 };
		let sigma = partial + (1.0 - partial) * u;
		let along = (sigma.powi(power) - partial.powi(power)) / (1.0 - partial.powi(power));
		return (along, 1.0 + (partial - 1.0) * along);
	}
	let along = cylinder_beyond(partial, surface, u);
	(along, 1.0 + (partial - 1.0) * along)
}

/// Rings and segments of a Sphere shape's polygon ball.
#[doc(hidden)]
pub const SPHERE_STEPS: usize = 15;

/// A Sphere shape's polygon ball in part space, scaled to the part: its vertices ring by ring from the
/// emission direction's pole, and the running area of the one triangle each cell is drawn from.
struct SphereMesh {
	vertices: [[Vec3; SPHERE_STEPS + 1]; SPHERE_STEPS + 1],
	running: [f32; SPHERE_STEPS * SPHERE_STEPS],
}

impl SphereMesh {
	fn new(partial: f32, direction: u32, half: Vec3) -> Self {
		let [x, y, z] = SHAPE_FRAMES[direction.min(5) as usize];
		let mut vertices = [[Vec3::ZERO; SPHERE_STEPS + 1]; SPHERE_STEPS + 1];
		for (ring, row) in vertices.iter_mut().enumerate() {
			let polar = std::f32::consts::PI * partial * ring as f32 / SPHERE_STEPS as f32;
			for (segment, vertex) in row.iter_mut().enumerate() {
				let azimuth = (12.0 + 24.0 * segment as f32).to_radians();
				*vertex = (x * (polar.sin() * azimuth.cos()) + y * polar.cos() + z * (polar.sin() * azimuth.sin())) * half;
			}
		}
		let mut running = [0.0; SPHERE_STEPS * SPHERE_STEPS];
		let mut total = 0.0;
		for (cell, sum) in running.iter_mut().enumerate() {
			let (ring, segment) = (cell / SPHERE_STEPS, cell % SPHERE_STEPS);
			let [a, b, c] = Self::triangle(&vertices, ring, segment);
			total += (b - a).cross(c - a).length();
			*sum = total;
		}
		SphereMesh { vertices, running }
	}

	/// The triangle drawn from in a cell: its first vertex on the ring nearer the pole, the other two on
	/// the next ring, along the azimuth.
	fn triangle(vertices: &[[Vec3; SPHERE_STEPS + 1]; SPHERE_STEPS + 1], ring: usize, segment: usize) -> [Vec3; 3] {
		[vertices[ring][segment], vertices[ring + 1][segment], vertices[ring + 1][segment + 1]]
	}
}

thread_local! {
	/// Sphere shapes' balls by ShapePartial, EmissionDirection and part size (each particle's start is
	/// drawn again every frame), with a 1-slot hot cache so consecutive particles skip hashing.
	static SPHERE_MESHES: std::cell::RefCell<(Option<([u32; 5], std::rc::Rc<SphereMesh>)>, HashMap<[u32; 5], std::rc::Rc<SphereMesh>>)> = Default::default();
}

/// Where a Sphere shape starts a particle in its part (scaled by `half`, the part's half size) and how
/// far out along it the Volume style puts it.
///
/// A Roblox client's Sphere is not a smooth ball but a polygon one (a Roblox client, 0.748,
/// quality 21: single zero-speed particles from 144 emitters at once, each found in two views at 0.02
/// studs, 25,000 of them over every EmissionDirection, ShapePartial 1, 0.5 and 0.25, both styles and a 40
/// x 20 x 10 part): 15 rings from the emission direction's pole to ShapePartial's cap (a ring every 12
/// degrees at 1, 6 at 0.5), each of 15 vertices at 12 + 24·k degrees round the direction's frame
/// ([`SHAPE_FRAMES`], its first axis at 0, its second at 90), and of each cell's two triangles only the
/// one with a vertex on the nearer ring and two on the farther, picked by its area in the part (a flat
/// part's ball crowds its broad faces). The point in it is A + u (B - A) + v (C - A) for even u and v,
/// u cut to 1 - v where they sum past 1: half the particles even over the triangle, half on its edge
/// along the farther ring, thicker towards C, so that the client's spheres show rows of particles along
/// 15 rings, 0.972 of the radius between their vertices. One that would lie on the cap's own rim is
/// drawn again (none there at 0.5 and 0.25). The Volume style takes the point 1 - (1 - u)³ of the way
/// out, not ∛u as an even ball would: a quarter of them within 0.47 of the radius but a third beyond
/// 0.95, a bright centre and a bright rim (Kolmogorov-Smirnov 0.011 over 5,184 particles, an even
/// ball's 0.20). Box, Cylinder and Disc are smooth (no rim polygon in the same probe).
fn sphere_point(partial: f32, direction: u32, half: Vec3, surface: bool, rng: &mut Rng) -> (Vec3, f32) {
	let partial = partial.clamp(0.0, 1.0);
	let key = [partial.to_bits(), direction.min(5), half.x.to_bits(), half.y.to_bits(), half.z.to_bits()];
	SPHERE_MESHES.with(|cell| {
		let mut cache = cell.borrow_mut();
		let mesh = if let Some((last_key, ref last_mesh)) = cache.0
			&& last_key == key
		{
			last_mesh.clone()
		} else {
			if cache.1.len() > 256 {
				cache.1.clear();
			}
			let entry = cache.1.entry(key).or_insert_with(|| std::rc::Rc::new(SphereMesh::new(partial, direction, half))).clone();
			cache.0 = Some((key, entry.clone()));
			entry
		};
		drop(cache);
		let total = mesh.running[SPHERE_STEPS * SPHERE_STEPS - 1];
		let mut point = mesh.vertices[0][0];
		if total > 0.0 {
			for _ in 0..64 {
				let pick = rng.unit() * total;
				let cell = mesh.running.partition_point(|&sum| sum <= pick).min(SPHERE_STEPS * SPHERE_STEPS - 1);
				let (ring, segment) = (cell / SPHERE_STEPS, cell % SPHERE_STEPS);
				let [a, b, c] = SphereMesh::triangle(&mesh.vertices, ring, segment);
				let (mut u, v) = (rng.unit(), rng.unit());
				if u + v > 1.0 {
					if ring == SPHERE_STEPS - 1 {
						continue;
					}
					u = 1.0 - v;
				}
				point = a + (b - a) * u + (c - a) * v;
				break;
			}
		}
		(point, if surface { 1.0 } else { 1.0 - (1.0 - rng.unit()).powi(3) })
	})
}

/// Where a particle starts (emitter space) and the direction it leaves in, before the spread.
/// `launch` is how the emitter sends it out.
#[doc(hidden)]
pub fn spawn(emitter: &ParticleEmitter, launch: &Launch, size: Vec3, rng: &mut Rng) -> (Vec3, Vec3) {
	let normal = NORMALS[launch.emission_direction.min(5) as usize];
	let half = size * 0.5;
	let sign = match launch.shape_in_out {
		1 => -1.0,
		2 if rng.unit() < 0.5 => -1.0,
		_ => 1.0,
	};
	// A recorded emitter can change parents. Its birth size is zero on an attachment,
	// while a part has positive dimensions. Legacy systems supply their own shape.
	let point = if emitter.mount.is_none() && emitter.births.is_some() { size == Vec3::ZERO } else { emitter.attachment };
	if point {
		return (Vec3::ZERO, normal * sign);
	}
	let surface = launch.shape_style == 1;
	match launch.shape {
		// Sphere: a point on the client's polygon ball ([`sphere_point`]), the Volume style's pulled
		// towards the centre; its particles leave along the radius through it (particle-shape-ellipse
		// leaving-sphere: a 2 x 1 x 8 part's ball sends them mostly along its 8-stud axis)
		1 => {
			let (point, radius) = sphere_point(launch.shape_partial, launch.emission_direction, half, surface, rng);
			(point * radius, point.normalize_or(normal) * sign)
		}
		// Cylinder: along its frame's X axis through the part, round across it, emitting away from the
		// axis; ShapePartial scales the radius from 1 at the axis's start to ShapePartial at its end
		// (particle-shape-partial: 0 a cone, 2 twice as wide at the end), even over the volume or the
		// surface style's slanted side. Across a part that is not square the round stretches to the
		// part's extents and "away from the axis" stretches with it: along the stretched radius, so
		// a flat part sends its particles mostly along its wide side (particle-shape-ellipse leaving:
		// a 2 x 1 x 8 part's Cylinder at 10 studs a second for 0.5 s spreads 6.49 / 1.98 studs along
		// its 8 / 1-stud sides in Studio, 6.55 / 1.87 so, 5.47 / 3.77 by the round's own angle)
		2 => {
			let [axis, across, other] = SHAPE_FRAMES[launch.emission_direction.min(5) as usize];
			let (along, scale) = taper(launch.shape_partial, surface, rng.unit());
			let along = along * 2.0 - 1.0;
			let radius = scale.abs() * if surface { 1.0 } else { rng.unit().sqrt() };
			let angle = rng.unit() * std::f32::consts::TAU;
			let stretched = across * (angle.cos() * across.abs().dot(half)) + other * (angle.sin() * other.abs().dot(half));
			let round = stretched.normalize_or(across * angle.cos() + other * angle.sin());
			let point = axis * (along * axis.abs().dot(half)) + stretched * radius;
			(point, round * sign)
		}
		// Disc: round across EmissionDirection, through the part along it, or for the surface style on
		// that face, emitting along it; between |1 - ShapePartial| and 1 of the radius, even over the
		// area (particle-shape-partial: 1 a full disc, 0 and 2 the rim, 0.5 a ring from half the
		// radius, -0.5 one from the radius out to 1.5 times it)
		3 => {
			let [first, across, second] = SHAPE_FRAMES[launch.emission_direction.min(5) as usize];
			let inner = (1.0 - launch.shape_partial).powi(2);
			let radius = (inner + (1.0 - inner) * rng.unit()).sqrt();
			let angle = rng.unit() * std::f32::consts::TAU;
			let height = if surface { 1.0 } else { rng.unit() * 2.0 - 1.0 };
			let point = across * (height * across.abs().dot(half)) + (first * (angle.cos() * first.abs().dot(half)) + second * (angle.sin() * second.abs().dot(half))) * radius;
			(point, normal * sign)
		}
		// Box: its volume, or for Surface the face EmissionDirection names (particle-shapes:
		// box-surface leaves as one sheet)
		_ => {
			let mut point = Vec3::new(rng.unit(), rng.unit(), rng.unit()) * 2.0 - 1.0;
			if surface {
				let axis = launch.emission_direction.min(5) as usize % 3;
				point[axis] = normal[axis];
			}
			(point * half, normal * sign)
		}
	}
}

/// The direction turned by random angles within ±SpreadAngle (degrees): X about the emitter's X axis
/// (its Z for a direction along X), Y about the axis across both (particle-shapes: (30, 0) fans across
/// Z from Top and across Y from Front, (30, 30) fills a square). With both angles set the direction
/// is uniform over the solid angle they bound, the first angle a latitude (its sine uniform, up to
/// 90 degrees) and the second a longitude, where independent angles crowd it towards the poles
/// across both axes (particle-spread-sphere: 300 particles per spread seen from above and the front;
/// Studio's (90, 90) to (360, 360) clouds are even, anisotropy -0.16 to 0 and 13.8-16.8 % of their
/// light within half their radius from the front; a single angle still fans evenly in its plane).
#[doc(hidden)]
pub fn spread(direction: Vec3, angles: glam::Vec2, rng: &mut Rng) -> Vec3 {
	let first = if direction.x.abs() > 0.9 { Vec3::Z } else { Vec3::X };
	let second = direction.cross(first).normalize_or(direction.any_orthonormal_vector());
	let (a, b) = if angles.x != 0.0 && angles.y != 0.0 {
		let limit = angles.x.abs().min(90.0).to_radians().sin();
		(((rng.unit() * 2.0 - 1.0) * limit).asin(), (rng.unit() * 2.0 - 1.0) * angles.y.to_radians())
	} else {
		((rng.unit() * 2.0 - 1.0) * angles.x.to_radians(), (rng.unit() * 2.0 - 1.0) * angles.y.to_radians())
	};
	Quat::from_axis_angle(second, b) * (Quat::from_axis_angle(first, a) * direction)
}

/// Studio's particle step under Drag (seconds): a frame at 60 a second.
const DRAG_STEP: f32 = 1.0 / 60.0;

/// Both ends belong to the leg that leaves them. In particular, the last reverse step
/// blends frame 1 into frame 0 before the next forward leg starts.
fn ping_pong(count: u32, start: f32, elapsed: f32, blend: bool) -> (u32, u32, f32) {
	let period = 2 * (count - 1);
	let position = start + elapsed;
	let reached = if blend { position } else { start + (elapsed - FRAME_REACHED).max(0.0) };
	let step = reached.floor() as u32 % period;
	if step < count - 1 {
		(step, step + 1, position.fract())
	} else {
		let frame = period - step;
		(frame, frame - 1, position.fract())
	}
}

/// The flipbook frame at `age` (of `lifetime`) of an emitter's particle `index` (its place among the
/// emitter's spawns, from 0: a Random sheet's frames follow it), the next one and the blend towards it.
#[doc(hidden)]
pub fn flipbook(emitter: &ParticleEmitter, age: f32, lifetime: f32, index: u64, rng: &mut Rng) -> (u32, u32, f32) {
	let (columns, rows) = emitter.flipbook_grid();
	let count = (columns * rows).max(1);
	let framerate = rng.range(emitter.flipbook_framerate).max(0.0);
	let start = if emitter.flipbook_start_random { (rng.unit() * count as f32).floor() } else { 0.0 };
	if count == 1 {
		return (0, 0, 0.0);
	}
	let (frame, next, blend) = match emitter.flipbook_mode {
		// OneShot: the frames spread evenly over the lifetime; with FlipbookStartRandom from a random
		// one, the rest of the sheet spread over the life, ending on the last frame (particle-startrandom:
		// the swirl sheet's frames at 0.25, 0.5, 0.75 and 0.95 of the life, χ² 17 / 6 / 3 / 0 against 41 /
		// 66 / 188 / 448 for running on round the sheet; particle-flipbook-random: every first frame)
		// Cross-faded, the sheet runs to its last frame at the end of the life, (frames - 1) of them, not
		// frames: a Roblox client shows a 4 x 4 sheet at 15 · age / Lifetime, 2 x 2 at 3 and 8 x 8 at 63,
		// from a random first frame s + (15 - s) · age / Lifetime (fixtures/playback-timing.luau "sheet",
		// "sheet2": frames read from coded test sheets frozen at 1-9 frames of age, Lifetimes 0.03-0.15 s,
		// client / r-object 0.7500, 0.9375, 0.9844 on the sim's exact 60-frames-a-second clock, two sessions);
		// without the cross-fade each frame keeps 1 / frames of the life, and a frame reached exactly
		// still shows the one before (16 · age / Lifetime = 8.0: frame 7 in both sessions, where every
		// reading off a whole frame is floor(16 · age / Lifetime))
		1 => {
			let life = (age / lifetime.max(1e-6)).clamp(0.0, 1.0);
			if emitter.flipbook_blend_frames {
				let position = start + (count as f32 - 1.0 - start).max(0.0) * life;
				let frame = (position.floor() as u32).min(count - 1);
				(frame, (frame + 1).min(count - 1), position.fract())
			} else {
				let position = start + ((count as f32 - start).max(0.0) * life - FRAME_REACHED).max(0.0);
				let frame = (position.floor() as u32).min(count - 1);
				(frame, (frame + 1).min(count - 1), 0.0)
			}
		}
		// PingPong: first to last and back; unblended, a step reached exactly shows the one before, as a
		// OneShot's frame and a Loop's do
		2 => ping_pong(count, start, age * framerate, emitter.flipbook_blend_frames),
		// Random: not random. A client keys particle `index`'s step n = floor(age · framerate + phase)
		// as (index << 16) + n and shows xorshift32(key) mod count (fixtures/playback-timing.luau
		// "random", 0.747 on the sim's exact clock: 4 x 4, 2 x 2 and 8 x 8 sheets at framerates 1 to 120
		// frozen 0-63 frames old, 64 emitters a capture, indices 0-127, 1000-1003; two sessions alike cell
		// for cell, 0 of 1,546 apart; a held-out session of fresh emitters fits as well). Masked to four
		// bits that is (n mod 16) xor (n / 16 mod 16) xor (index / 2 mod 16): an emitter's first particle
		// runs 0, 1, 2, 3... as Studio's swirl frames near 1 s did (particle-random-frames), its later
		// ones another order (the twelfth 0, 1, 3, 2, 6, 7, 5, 4, 12, 12, 15, 15 at 0-11 frames). The
		// phase is the same for an index in every emitter ([`RANDOM_PHASES`]). FlipbookStartRandom adds
		// a whole random step from 0 to count - 1 to each particle's and keeps its phase (8 x 8 sheets
		// at framerates 60, 20 and 7.5 followed frame by frame, 56 particles at each of indices 0-2 in two
		// sessions: every one the sheet's own sequence that many steps on, shifts 0-62). Cross-faded, a
		// particle blends the step's frame into the next one's by the step's fraction, the same phase
		// (2 x 2 red, green, blue and white sheets frozen 0-63 frames old at indices 0 and 3, framerates
		// 1 and 2, two sessions alike: each pixel the stored values' mix within 0.013)
		3 => {
			let phase = match RANDOM_PHASES.get(index as usize) {
				Some(&sixtieths) => sixtieths as f32 / 120.0,
				None => rng.unit(),
			};
			let position = age * framerate + phase;
			// a step reached exactly shows the one before, as a Loop's frame does (phase 0: indices 9 and
			// 11 at 60 frames a second step a frame late), but none before the first (index 118 at age 0)
			let reached = if emitter.flipbook_blend_frames { position } else { (position - FRAME_REACHED).max(0.0) };
			let step = (reached.floor() as i64).wrapping_add(start as i64);
			let key = ((index as u32) << 16).wrapping_add(step as u32);
			let pick = |key: u32| xorshift32(key) % count;
			(pick(key), pick(key.wrapping_add(1)), position.fract())
		}
		// Loop; unblended, a frame reached exactly shows the one before (fixtures/playback-timing.luau
		// "edges", a 0.747 client on its exact 60-frames-a-second clock, two sessions: 4 x 4 sheets at 30,
		// 40, 60 and 120 frames a second frozen 0-11 frames old show floor(position) off whole positions
		// and the frame before at whole ones, 15 at 16.0 and 1 at 18.0 at 120; PingPong alike, 15 at 16.0
		// and 13 at 18.0)
		_ => {
			let position = start + age * framerate;
			let reached = if emitter.flipbook_blend_frames { position } else { start + (age * framerate - FRAME_REACHED).max(0.0) };
			let frame = reached.floor() as u32 % count;
			(frame, (frame + 1) % count, position.fract())
		}
	};
	(frame, next, if emitter.flipbook_blend_frames { blend } else { 0.0 })
}

/// A particle emitted `age` seconds ago by the emitter at `frame` (its part's or attachment's world
/// CFrame then, the part of `size` then) moving at `inherited` (its share of the emitter's velocity),
/// or `None` once its lifetime is over: its age reaching it, or `lived` (the spawning clock's age, longer
/// in the frame a TimeScale changes in) past it.
///
/// A Roblox client draws a particle while its age is under its Lifetime, an age on it gone: on its exact
/// 60-frames-a-second clock running Rate 60 emitters of 2.4, 3, 4.5, 6 and 7.5 frames' Lifetime draw ages
/// 0-2, 0-2, 0-4, 0-5 and 0-7, and one of 0.0667 s (0.03 ms over 4 frames) ages 0-3, so an age within
/// [`AGE_EDGE`] of the Lifetime counts as on it (`fixtures/playback-timing.luau` "alive"; r-object drew the
/// whole-frame ones a frame longer where f32 frame times came out at or under the Lifetime). Frozen, the
/// freezing frame's step counts for dying, not ageing, and a spawning clock exactly at the Lifetime keeps
/// the particle: sheets of 3 and 6 frames' Lifetime frozen 3 and 6 frames after their emission still
/// draw, 2 and 5 frames old ("edges"; r-object dropped the 3-frame one, its lived time a hair over 0.05 s).
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn particle(emitter: &ParticleEmitter, frame: &glam::Affine3A, size: Vec3, inherited: Vec3, age: f32, lived: f32, index: u64, rng: &mut Rng) -> Option<Particle> {
	let sim = EmitterSim::new(emitter, false);
	particle_with(emitter, &sim, SpawnSample { frame, size, inherited, age, lived, index, with: emitter.born_with(f32::MAX) }, rng)
}

/// A particle's Lifetime: the first draw of its stream ([`particle_with`]; [`particle_layers`] draws it again).
fn draw_lifetime(emitter: &ParticleEmitter, rng: &mut Rng) -> f32 {
	rng.range(emitter.lifetime).min(LONGEST_LIFE)
}

/// Where a life (0..1) falls among a sequence's 32 samples (k / 31), which a particle's sequences are read at and
/// interpolated between.
#[derive(Clone, Copy)]
struct SequenceSample {
	index: usize,
	t0: f32,
	t1: f32,
	fraction: f32,
}

impl SequenceSample {
	fn at(life: f32) -> Self {
		let position = life * (SEQUENCE_SAMPLES - 1) as f32;
		let index = (position.floor() as usize).min(SEQUENCE_SAMPLES - 2);
		Self { index, t0: index as f32 / (SEQUENCE_SAMPLES - 1) as f32, t1: (index + 1) as f32 / (SEQUENCE_SAMPLES - 1) as f32, fraction: position - index as f32 }
	}

	/// `keys` here, each keypoint moved by a particle's envelope `share` within (`low`, `high`).
	fn read(self, keys: &[(f32, f32, f32)], low: f32, high: f32, share: f32) -> f32 {
		with_envelope_offsets(keys, low, high, share, |offsets| {
			let (a, b) = (number_at(keys, self.t0, offsets), number_at(keys, self.t1, offsets));
			a + (b - a) * self.fraction
		})
	}
}

/// `read` given each keypoint's move by a particle's envelope share: value ± envelope cut to the property's range
/// (`low`, `high`), at that share of it. Stack-buffered for <= 24 keypoints, so reading a particle's sequence makes no
/// heap allocation.
fn with_envelope_offsets(keys: &[(f32, f32, f32)], low: f32, high: f32, share: f32, read: impl FnOnce(&[f32]) -> f32) -> f32 {
	let offset = |&(_, value, envelope): &(f32, f32, f32)| {
		let envelope = envelope.abs();
		let (from, to) = ((value - envelope).max(low), (value + envelope).min(high));
		from + (to - from) * share - value
	};
	let mut stack = [0.0f32; 24];
	if keys.len() <= stack.len() {
		for (dst, key) in stack.iter_mut().zip(keys) {
			*dst = offset(key);
		}
		read(&stack[..keys.len()])
	} else {
		read(&keys.iter().map(offset).collect::<Vec<_>>())
	}
}

/// The salt of a particle's layers' random stream, apart from its own ([`particle_layers`]).
const LAYER_DRAWS: u64 = 0x4C41_5945_5253;

/// A particle's layers at its age, for an emitter with `layers`, leaving out a layer that did not load (`loaded`).
/// Drawn when its quad is, from a stream of their own keyed by the particle's (`stream`), so they are the same each
/// frame, a plain particle carries none of them and its own draws are as they were. Its Lifetime is drawn again from
/// its own stream ([`draw_lifetime`]).
#[doc(hidden)]
pub fn particle_layers(emitter: &ParticleEmitter, layers: &crate::scene::particles::Layers, particle: &Particle, loaded: LayersLoaded) -> ParticleLayers {
	let lifetime = draw_lifetime(emitter, &mut Rng::new(emitter.seed, particle.stream));
	let life = (particle.age / lifetime).clamp(0.0, 1.0);
	let mut rng = Rng::new(emitter.seed ^ LAYER_DRAWS, particle.stream);
	let at = SequenceSample::at(life);
	let sampled = |keys: &[(f32, f32, f32)], low: f32, high: f32, share: f32| at.read(keys, low, high, share);
	let mut pose = |layer: &crate::scene::particles::Layer| {
		let turn = rng.range(layer.rotation) + rng.range(layer.rot_speed) * particle.age;
		let (size_share, squash_share, x_share, y_share) = (rng.unit(), rng.unit(), rng.unit(), rng.unit());
		// scrolled by the speed's integral over the age, in seconds (lives times the Lifetime)
		let scrolled = |keys: &[(f32, f32, f32)], share: f32| with_envelope_offsets(keys, f32::NEG_INFINITY, f32::INFINITY, share, |offsets| number_integral(keys, life, offsets)) * lifetime;
		LayerPose {
			size: sampled(&layer.size, 0.0, f32::INFINITY, size_share),
			squash: sampled(&layer.squash, f32::NEG_INFINITY, f32::INFINITY, squash_share),
			turn,
			scroll: glam::Vec2::new(scrolled(&layer.scroll_x, x_share), scrolled(&layer.scroll_y, y_share)),
		}
	};
	let detail = layers.detail.as_ref().map(&mut pose);
	let warp = layers.warp.as_ref().map(&mut pose);
	let (base_share, detail_share, erosion_share) = (rng.unit(), rng.unit(), rng.unit());
	ParticleLayers {
		detail: detail.filter(|_| loaded.detail),
		warp: warp.filter(|_| loaded.warp),
		base_warp: sampled(&layers.base_warp, f32::NEG_INFINITY, f32::INFINITY, base_share),
		detail_warp: sampled(&layers.detail_warp, f32::NEG_INFINITY, f32::INFINITY, detail_share),
		erosion: sampled(&layers.erosion, 0.0, 1.0, erosion_share),
	}
}

/// A ParticleEmitter's particle keeps its opacity (1 - Transparency) in whole 255ths, cut down
/// (particle-faint-stack: white additive squares of opacity 0.99 / 1.01 / 1.5 / 1.99 / 2.01 / 3.5
/// 255ths, 40 at one place, show 0 / 24 / 24 / 24 / 73 / 125 over black, nothing below one 255th
/// however many are stacked, where summing them r-object showed 24 / 25 / 47 / 72 / 74 / 149; over a lit gray
/// wall alike).
/// Legacy effects' systems (a `mount`) keep their fitted opacities.
#[doc(hidden)]
pub fn whole_255ths(emitter: &ParticleEmitter, opacity: f32) -> f32 {
	if emitter.mount.is_some() {
		return opacity;
	}
	cut_to_255ths(opacity)
}

/// What a vertex keeps of a beam's colour or of an opacity: whole 255ths, cut down
/// (a hair over, so that an exact 255th computed in floats keeps itself).
pub(super) fn cut_to_255ths(value: f32) -> f32 {
	(value * 255.0 + 1e-3).floor() / 255.0
}

/// Every emitter's particles (`simulate`): each on its own core (each seeded by itself: the same
/// snapshot in any order; one after another, a recorded fight's 368 emitters took 1.6 ms of each
/// frame's draws). A live scene keeps to its thread, as its parts do (render::each_part).
pub fn simulate_all(scene: &Scene) -> Vec<Vec<Particle>> {
	if scene.live || scene.particles.len() < 8 || !crate::par::spread(scene.particles.len(), crate::par::CLIP_EMITTERS) {
		scene.particles.iter().map(simulate).collect()
	} else {
		use rayon::prelude::*;
		scene.particles.par_iter().map(simulate).collect()
	}
}

/// An emitter's particles in the snapshot, oldest first: a playback's (each where and when it was
/// emitted), or its steady state (one particle every 1 / Rate seconds of particle time, at a phase
/// from its seed) and the calibration bursts.
/// Emitter-constant simulation state hoisted out of per-particle loops while keeping bit-identical `f32` results.
#[doc(hidden)]
pub struct EmitterSim {
	k: f32,
	has_drag: bool,
	steps: f32,
	terminal_world: Vec3,
	size_lut: Option<[f32; SEQUENCE_SAMPLES]>,
	squash_lut: Option<[f32; SEQUENCE_SAMPLES]>,
	transparency_lut: Option<[f32; SEQUENCE_SAMPLES]>,
	color_lut: Option<[Vec3; SEQUENCE_SAMPLES]>,
}

impl EmitterSim {
	#[doc(hidden)]
	pub fn new(emitter: &ParticleEmitter, use_luts: bool) -> Self {
		let k = emitter.drag * std::f32::consts::LN_2;
		let has_drag = k.abs() >= 1e-5;
		let steps = if has_drag && emitter.mount.is_none() { k * DRAG_STEP / (1.0 - (-k * DRAG_STEP).exp()) } else { 1.0 };
		let terminal_world = if has_drag && !emitter.locked_to_part { emitter.acceleration / k } else { Vec3::ZERO };
		let make_lut = |keys: &[(f32, f32, f32)], low: f32, high: f32| -> Option<[f32; SEQUENCE_SAMPLES]> {
			if !use_luts || keys.len() > 24 || !keys.iter().all(|&(_, value, envelope)| envelope == 0.0 && value.is_finite() && value >= low && value <= high) {
				return None;
			}
			let zeros = [0.0f32; 24];
			let offsets = &zeros[..keys.len()];
			Some(std::array::from_fn(|index| number_at(keys, index as f32 / (SEQUENCE_SAMPLES - 1) as f32, offsets)))
		};
		let size_lut = if emitter.size_seconds.is_none() { make_lut(&emitter.size_keys, 0.0, f32::INFINITY) } else { None };
		let squash_lut = make_lut(&emitter.squash, f32::NEG_INFINITY, f32::INFINITY);
		let transparency_lut = make_lut(&emitter.transparency, 0.0, 1.0);
		let color_lut = use_luts.then(|| std::array::from_fn(|index| color_at(&emitter.color, index as f32 / (SEQUENCE_SAMPLES - 1) as f32)));
		Self { k, has_drag, steps, terminal_world, size_lut, squash_lut, transparency_lut, color_lut }
	}

	/// Position and velocity after `age` seconds from `start` with velocity `velocity`, under world
	/// acceleration and Drag (the speed halves every 1 / Drag seconds). Studio moves a particle a frame at
	/// its speed before the drag takes that frame's share, so it goes k·dt / (1 - e^(-k·dt)) as far as
	/// the smooth decay would (particle-drag: 300 particles at 20 studs a second in every direction,
	/// frozen 0.4 s after the emit, lie on a shell 0.98, 1.045 and 1.10 times r-object's at Drag 3, 10 and 20,
	/// where these factors are 1.017, 1.059 and 1.120, and 0.96 at Drag 0: the rest is a frame less of
	/// motion in that experiment's protocol; 1.39 and 1.80 times at Drag 60 and 115.2, now 1.005 and
	/// 0.992). The pull towards the terminal velocity keeps the smooth law (particle-drag-accel: particles
	/// at rest pulled up at 40 studs a second² rise 2.467 / 0.953 / 0.361 studs in 0.4 s at Drag 3 / 20 /
	/// 60, the smooth law's 2.470 / 0.947 / 0.362; stepped as their speed, 2.421 / 1.033 / 0.489). A
	/// legacy effect's systems (a `mount`) keep the smooth decay their Drag was fitted with.
	///
	/// With WindAffectsDrag the Drag pulls the velocity towards Workspace.GlobalWind (`wind`) instead of
	/// to rest: the velocity relative to the wind decays as the speed does, stepped alike (in a Roblox
	/// client, GlobalWind 20 studs a second along X: particles at rest drift 2.86 / 5.16 / 8.55 / 13.62
	/// studs in 0.969 s at Drag 0.5 / 1 / 2 / 5 and 10.88 / 17.96 / 25.98 / 33.70 in 1.985 s, this law's
	/// 2.87 / 5.19 / 8.61 / 13.67 and 10.91 / 18.01 / 26.03 / 33.77, the smooth law's 2.92 / 5.28 / 8.73 /
	/// 13.83; none at Drag 0 or without WindAffectsDrag; one leaving upwards at 5 studs a second and one
	/// pulled up at 4 studs a second² rise as without wind and drift as one at rest).
	#[inline]
	#[doc(hidden)]
	pub fn motion(&self, start: Vec3, velocity: Vec3, acceleration: Vec3, wind: Vec3, age: f32, locked_to_part: bool) -> (Vec3, Vec3) {
		if !self.has_drag {
			return (start + velocity * age + acceleration * (0.5 * age * age), velocity + acceleration * age);
		}
		let k = self.k;
		let terminal = if locked_to_part { acceleration / k } else { self.terminal_world };
		let decay = (-k * age).exp();
		let position = start + wind * age + terminal * (age - (1.0 - decay) / k) + (velocity - wind) * ((1.0 - decay) / k * self.steps);
		(position, wind + terminal + (velocity - wind - terminal) * decay)
	}

	#[inline]
	fn motion_with_terminal(&self, start: Vec3, velocity: Vec3, acceleration: Vec3, terminal: Vec3, wind: Vec3, age: f32) -> (Vec3, Vec3) {
		if !self.has_drag {
			return (start + velocity * age + acceleration * (0.5 * age * age), velocity + acceleration * age);
		}
		let k = self.k;
		let decay = (-k * age).exp();
		let position = start + wind * age + terminal * (age - (1.0 - decay) / k) + (velocity - wind) * ((1.0 - decay) / k * self.steps);
		(position, wind + terminal + (velocity - wind - terminal) * decay)
	}
}

#[inline]
fn affine_bits_eq_p(a: glam::Affine3A, b: glam::Affine3A) -> bool {
	let cols = |u: glam::Vec3A, v: glam::Vec3A| u.x.to_bits() == v.x.to_bits() && u.y.to_bits() == v.y.to_bits() && u.z.to_bits() == v.z.to_bits();
	cols(a.matrix3.x_axis, b.matrix3.x_axis)
		&& cols(a.matrix3.y_axis, b.matrix3.y_axis)
		&& cols(a.matrix3.z_axis, b.matrix3.z_axis)
		&& cols(a.translation, b.translation)
}

#[inline]
#[doc(hidden)]
pub fn vec3_bits_eq_p(a: Vec3, b: Vec3) -> bool {
	a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits() && a.z.to_bits() == b.z.to_bits()
}

/// Bit-exact key of every emitter-level property that enters [`EmitterSim`] or birth-time RNG draws.
#[derive(PartialEq, Eq)]
struct EmitterSimKey {
	seed: u64,
	lifetime: [u32; 2],
	speed: [u32; 2],
	spread_angle: [u32; 2],
	acceleration: [u32; 3],
	drag: u32,
	velocity_inheritance: u32,
	wind: [u32; 3],
	locked_to_part: bool,
	emission_direction: u32,
	attachment: bool,
	shape: u32,
	shape_in_out: u32,
	shape_style: u32,
	shape_partial: u32,
	rotation: [u32; 2],
	rot_speed: [u32; 2],
	has_mount: bool,
	flipbook_grid: (u32, u32),
	flipbook_mode: u32,
	flipbook_framerate: [u32; 2],
	flipbook_start_random: bool,
	flipbook_blend_frames: bool,
	size_seconds: Option<u32>,
	size_keys: Vec<[u32; 3]>,
	squash: Vec<[u32; 3]>,
	transparency: Vec<[u32; 3]>,
	color: Vec<[u32; 4]>,
}

impl EmitterSimKey {
	fn of(e: &ParticleEmitter) -> Self {
		Self {
			seed: e.seed,
			lifetime: [e.lifetime.0.to_bits(), e.lifetime.1.to_bits()],
			speed: [e.speed.0.to_bits(), e.speed.1.to_bits()],
			spread_angle: [e.spread_angle.x.to_bits(), e.spread_angle.y.to_bits()],
			acceleration: [e.acceleration.x.to_bits(), e.acceleration.y.to_bits(), e.acceleration.z.to_bits()],
			drag: e.drag.to_bits(),
			velocity_inheritance: e.velocity_inheritance.to_bits(),
			wind: [e.wind.x.to_bits(), e.wind.y.to_bits(), e.wind.z.to_bits()],
			locked_to_part: e.locked_to_part,
			emission_direction: e.emission_direction,
			attachment: e.attachment,
			shape: e.shape,
			shape_in_out: e.shape_in_out,
			shape_style: e.shape_style,
			shape_partial: e.shape_partial.to_bits(),
			rotation: [e.rotation.0.to_bits(), e.rotation.1.to_bits()],
			rot_speed: [e.rot_speed.0.to_bits(), e.rot_speed.1.to_bits()],
			has_mount: e.mount.is_some(),
			flipbook_grid: e.flipbook_grid(),
			flipbook_mode: e.flipbook_mode,
			flipbook_framerate: [e.flipbook_framerate.0.to_bits(), e.flipbook_framerate.1.to_bits()],
			flipbook_start_random: e.flipbook_start_random,
			flipbook_blend_frames: e.flipbook_blend_frames,
			size_seconds: e.size_seconds.map(f32::to_bits),
			size_keys: e.size_keys.iter().map(|&(t, v, env)| [t.to_bits(), v.to_bits(), env.to_bits()]).collect(),
			squash: e.squash.iter().map(|&(t, v, env)| [t.to_bits(), v.to_bits(), env.to_bits()]).collect(),
			transparency: e.transparency.iter().map(|&(t, v, env)| [t.to_bits(), v.to_bits(), env.to_bits()]).collect(),
			color: e.color.iter().map(|&(t, c)| [t.to_bits(), c.x.to_bits(), c.y.to_bits(), c.z.to_bits()]).collect(),
		}
	}

	fn matches(&self, e: &ParticleEmitter) -> bool {
		self.seed == e.seed
			&& self.lifetime == [e.lifetime.0.to_bits(), e.lifetime.1.to_bits()]
			&& self.speed == [e.speed.0.to_bits(), e.speed.1.to_bits()]
			&& self.spread_angle == [e.spread_angle.x.to_bits(), e.spread_angle.y.to_bits()]
			&& self.acceleration == [e.acceleration.x.to_bits(), e.acceleration.y.to_bits(), e.acceleration.z.to_bits()]
			&& self.drag == e.drag.to_bits()
			&& self.velocity_inheritance == e.velocity_inheritance.to_bits()
			&& self.wind == [e.wind.x.to_bits(), e.wind.y.to_bits(), e.wind.z.to_bits()]
			&& self.locked_to_part == e.locked_to_part
			&& self.emission_direction == e.emission_direction
			&& self.attachment == e.attachment
			&& self.shape == e.shape
			&& self.shape_in_out == e.shape_in_out
			&& self.shape_style == e.shape_style
			&& self.shape_partial == e.shape_partial.to_bits()
			&& self.rotation == [e.rotation.0.to_bits(), e.rotation.1.to_bits()]
			&& self.rot_speed == [e.rot_speed.0.to_bits(), e.rot_speed.1.to_bits()]
			&& self.has_mount == e.mount.is_some()
			&& self.flipbook_grid == e.flipbook_grid()
			&& self.flipbook_mode == e.flipbook_mode
			&& self.flipbook_framerate == [e.flipbook_framerate.0.to_bits(), e.flipbook_framerate.1.to_bits()]
			&& self.flipbook_start_random == e.flipbook_start_random
			&& self.flipbook_blend_frames == e.flipbook_blend_frames
			&& self.size_seconds == e.size_seconds.map(f32::to_bits)
			&& self.size_keys.len() == e.size_keys.len()
			&& self.squash.len() == e.squash.len()
			&& self.transparency.len() == e.transparency.len()
			&& self.color.len() == e.color.len()
			&& self.size_keys.iter().zip(&e.size_keys).all(|(a, &(t, v, env))| *a == [t.to_bits(), v.to_bits(), env.to_bits()])
			&& self.squash.iter().zip(&e.squash).all(|(a, &(t, v, env))| *a == [t.to_bits(), v.to_bits(), env.to_bits()])
			&& self.transparency.iter().zip(&e.transparency).all(|(a, &(t, v, env))| *a == [t.to_bits(), v.to_bits(), env.to_bits()])
			&& self.color.iter().zip(&e.color).all(|(a, &(t, c))| *a == [t.to_bits(), c.x.to_bits(), c.y.to_bits(), c.z.to_bits()])
	}
}

/// How far a particle is turned, in degrees anticlockwise on screen. A ParticleEmitter's particle is turned anticlockwise by its
/// Rotation and by its RotSpeed times the life it has left, so a positive RotSpeed turns it clockwise from Rotation + RotSpeed ·
/// Lifetime at birth to its Rotation when it dies (fixtures/particle-angles.luau: see `turned_as_recorded`). A legacy effect's
/// system turns by its age: its Rotation is drawn over the whole turn and its spin both ways alike.
fn turned(emitter: &ParticleEmitter, rotation: f32, rot_speed: f32, lifetime: f32, age: f32) -> f32 {
	if emitter.mount.is_none() { rotation + rot_speed * (lifetime - age) } else { rotation + rot_speed * age }
}

/// The velocity a particle takes over from the part it left; one that moves with the part takes none.
pub(super) fn inherited(emitter: &ParticleEmitter, birth: &crate::scene::playback::Birth) -> Vec3 {
	let share = emitter.born_with(birth.at).launch.velocity_inheritance;
	if emitter.locked_to_part || share == 0.0 { Vec3::ZERO } else { birth.velocity * share }
}

/// Birth-time invariant draws and transforms for one living particle (`Birth`), eliminating
/// per-frame `Rng`, `spawn`, `spread`, `flipbook` birth draws, and `birth.cframe.inverse()`.
struct CachedBirth {
	stream: u64,
	index: u64,
	cframe: glam::Affine3A,
	inherited: Vec3,
	size: Vec3,
	lifetime: f32,
	start: Vec3,
	init_vel: Vec3,
	acceleration: Vec3,
	terminal: Vec3,
	rot_base: f32,
	rot_speed: f32,
	size_share: f32,
	size_add: f32,
	transparency_share: f32,
	squash_share: f32,
	fb_count: u32,
	fb_framerate: f32,
	fb_start: f32,
	fb_phase: f32,
	inv_cframe: glam::Affine3A,
}

impl CachedBirth {
	fn build(emitter: &ParticleEmitter, sim: &EmitterSim, birth: &crate::scene::playback::Birth) -> Self {
		let mut rng = Rng::new(emitter.seed, birth.stream);
		let with = emitter.born_with(birth.at);
		let lifetime = rng.range(with.lifetime).min(LONGEST_LIFE);
		let speed = rng.range(with.speed);
		let (local, direction) = spawn(emitter, &with.launch, birth.size, &mut rng);
		let direction = spread(direction, with.launch.spread_angle, &mut rng);
		let rotation = birth.cframe.matrix3;
		let start = Vec3::from(birth.cframe.translation) + Vec3::from(rotation * glam::Vec3A::from(local));
		let init_vel = Vec3::from(rotation * glam::Vec3A::from(direction)).normalize_or_zero() * speed + inherited(emitter, birth);
		let acceleration = pull(emitter, &birth.cframe);
		let terminal = if sim.has_drag { if emitter.locked_to_part { acceleration / sim.k } else { sim.terminal_world } } else { Vec3::ZERO };
		let rot_base = rng.range(with.rotation);
		let rot_speed = rng.range(with.rot_speed);
		let size_share = rng.unit();
		let transparency_share = rng.unit();
		let squash_share = rng.unit();
		let (columns, rows) = emitter.flipbook_grid();
		let fb_count = (columns * rows).max(1);
		let fb_framerate = rng.range(emitter.flipbook_framerate).max(0.0);
		let fb_start = if emitter.flipbook_start_random { (rng.unit() * fb_count as f32).floor() } else { 0.0 };
		let fb_phase = if fb_count > 1 && emitter.flipbook_mode == 3 {
			match RANDOM_PHASES.get(birth.index as usize) {
				Some(&sixtieths) => sixtieths as f32 / 120.0,
				None => rng.unit(),
			}
		} else {
			0.0
		};
		let inv_cframe = if emitter.locked_to_part { birth.cframe.inverse() } else { glam::Affine3A::IDENTITY };
		Self {
			stream: birth.stream,
			index: birth.index,
			cframe: birth.cframe,
			inherited: inherited(emitter, birth),
			size: birth.size,
			lifetime,
			start,
			init_vel,
			acceleration,
			terminal,
			rot_base,
			rot_speed,
			size_share,
			size_add: with.size_add,
			transparency_share,
			squash_share,
			fb_count,
			fb_framerate,
			fb_start,
			fb_phase,
			inv_cframe,
		}
	}

	#[inline]
	fn matches_birth(&self, emitter: &ParticleEmitter, birth: &crate::scene::playback::Birth) -> bool {
		self.stream == birth.stream
			&& self.index == birth.index
			&& affine_bits_eq_p(self.cframe, birth.cframe)
			&& vec3_bits_eq_p(self.size, birth.size)
			&& vec3_bits_eq_p(self.inherited, inherited(emitter, birth))
	}

	#[inline]
	fn eval(&self, emitter: &ParticleEmitter, sim: &EmitterSim, age: f32, lived: f32) -> Option<Particle> {
		let lifetime = self.lifetime;
		if lifetime <= 0.0 || age >= lifetime - AGE_EDGE || lived > lifetime + LIFE_EDGE {
			return None;
		}
		let (position, velocity) = sim.motion_with_terminal(self.start, self.init_vel, self.acceleration, self.terminal, emitter.wind, age);
		let spin = turned(emitter, self.rot_base, self.rot_speed, lifetime, age);
		let life = (age / lifetime).clamp(0.0, 1.0);
		let frames = eval_flipbook_cached(emitter, age, lifetime, self.index, self.fb_count, self.fb_framerate, self.fb_start, self.fb_phase);
		let position_seq = life * (SEQUENCE_SAMPLES - 1) as f32;
		let seq_index = (position_seq.floor() as usize).min(SEQUENCE_SAMPLES - 2);
		let seq_frac = position_seq - seq_index as f32;
		let t0 = seq_index as f32 / (SEQUENCE_SAMPLES - 1) as f32;
		let t1 = (seq_index + 1) as f32 / (SEQUENCE_SAMPLES - 1) as f32;
		let sample_seq = |keys: &[(f32, f32, f32)], lut: &Option<[f32; SEQUENCE_SAMPLES]>, low: f32, high: f32, share: f32| -> f32 {
			if let Some(table) = lut {
				let a = table[seq_index];
				let b = table[seq_index + 1];
				return a + (b - a) * seq_frac;
			}
			let mut stack = [0.0f32; 24];
			let mut heap = Vec::new();
			let offsets: &[f32] = if keys.len() <= stack.len() {
				for (dst, &(_, value, envelope)) in stack.iter_mut().zip(keys.iter()) {
					let envelope = envelope.abs();
					let (from, to) = ((value - envelope).max(low), (value + envelope).min(high));
					*dst = from + (to - from) * share - value;
				}
				&stack[..keys.len()]
			} else {
				heap.extend(keys.iter().map(|&(_, value, envelope)| {
					let envelope = envelope.abs();
					let (from, to) = ((value - envelope).max(low), (value + envelope).min(high));
					from + (to - from) * share - value
				}));
				&heap
			};
			let a = number_at(keys, t0, offsets);
			let b = number_at(keys, t1, offsets);
			a + (b - a) * seq_frac
		};
		let color = match &sim.color_lut {
			Some(table) => table[seq_index].lerp(table[seq_index + 1], seq_frac),
			None => color_at(&emitter.color, t0).lerp(color_at(&emitter.color, t1), seq_frac),
		};
		Some(Particle {
			position,
			velocity,
			age,
			size: (match emitter.size_seconds {
				Some(span) => number_at(&emitter.size_keys, (age / span).clamp(0.0, 1.0), &[]),
				None => sample_seq(&emitter.size_keys, &sim.size_lut, 0.0, f32::INFINITY, self.size_share),
			} + self.size_add)
			.max(0.0),
			squash: sample_seq(&emitter.squash, &sim.squash_lut, f32::NEG_INFINITY, f32::INFINITY, self.squash_share),
			rotation: spin,
			color,
			opacity: whole_255ths(emitter, 1.0 - sample_seq(&emitter.transparency, &sim.transparency_lut, 0.0, 1.0, self.transparency_share).clamp(0.0, 1.0)),
			frames,
			rate: self.stream < (1 << 40),
			stream: self.stream,
		})
	}
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn eval_flipbook_cached(emitter: &ParticleEmitter, age: f32, lifetime: f32, index: u64, count: u32, framerate: f32, start: f32, phase: f32) -> (u32, u32, f32) {
	if count == 1 {
		return (0, 0, 0.0);
	}
	let (frame, next, blend) = match emitter.flipbook_mode {
		1 => {
			let life = (age / lifetime.max(1e-6)).clamp(0.0, 1.0);
			if emitter.flipbook_blend_frames {
				let position = start + (count as f32 - 1.0 - start).max(0.0) * life;
				let frame = (position.floor() as u32).min(count - 1);
				(frame, (frame + 1).min(count - 1), position.fract())
			} else {
				let position = start + ((count as f32 - start).max(0.0) * life - FRAME_REACHED).max(0.0);
				let frame = (position.floor() as u32).min(count - 1);
				(frame, (frame + 1).min(count - 1), 0.0)
			}
		}
		2 => ping_pong(count, start, age * framerate, emitter.flipbook_blend_frames),
		3 => {
			let position = age * framerate + phase;
			let reached = if emitter.flipbook_blend_frames { position } else { (position - FRAME_REACHED).max(0.0) };
			let step = (reached.floor() as i64).wrapping_add(start as i64);
			let key = ((index as u32) << 16).wrapping_add(step as u32);
			let pick = |key: u32| xorshift32(key) % count;
			(pick(key), pick(key.wrapping_add(1)), position.fract())
		}
		_ => {
			let position = start + age * framerate;
			let reached = if emitter.flipbook_blend_frames { position } else { start + (age * framerate - FRAME_REACHED).max(0.0) };
			let frame = reached.floor() as u32 % count;
			(frame, (frame + 1) % count, position.fract())
		}
	};
	(frame, next, if emitter.flipbook_blend_frames { blend } else { 0.0 })
}

#[doc(hidden)]
pub struct CachedEmitterSlot {
	referent: Option<rbx_dom_weak::types::Ref>,
	seed: u64,
	path: String,
	key: Option<EmitterSimKey>,
	sim: Option<EmitterSim>,
	bursts: Vec<CachedBirth>,
	rate: VecDeque<CachedBirth>,
}

impl CachedEmitterSlot {
	#[doc(hidden)]
	pub fn new(emitter: &ParticleEmitter) -> Self {
		Self {
			referent: emitter.referent,
			seed: emitter.seed,
			path: emitter.path.clone(),
			key: None,
			sim: None,
			bursts: Vec::new(),
			rate: VecDeque::new(),
		}
	}

	fn is(&self, emitter: &ParticleEmitter) -> bool {
		self.referent == emitter.referent && self.seed == emitter.seed && self.path == emitter.path
	}

	#[doc(hidden)]
	pub fn simulate_live(&mut self, emitter: &ParticleEmitter) -> Vec<Particle> {
		let Some(births) = &emitter.births else {
			return simulate(emitter);
		};
		if births.is_empty() {
			self.bursts.clear();
			self.rate.clear();
			return Vec::new();
		}
		if !self.key.as_ref().is_some_and(|k| k.matches(emitter)) {
			self.key = Some(EmitterSimKey::of(emitter));
			self.sim = Some(EmitterSim::new(emitter, true));
			self.bursts.clear();
			self.rate.clear();
		}
		let sim = self.sim.as_ref().expect("populated above");
		let mut particles = Vec::with_capacity(births.len().min(MAX_PARTICLES));
		let mut burst_cursor = 0usize;
		let mut rate_cursor = 0usize;
		let mut hit_cap = false;
		for birth in births.iter() {
			let cached: &CachedBirth = if birth.stream < (1 << 40) {
				if rate_cursor == 0 {
					while self.rate.front().is_some_and(|c| c.stream < birth.stream) {
						self.rate.pop_front();
					}
				}
				if let Some(slot) = self.rate.get_mut(rate_cursor) {
					if slot.stream == birth.stream {
						if !slot.matches_birth(emitter, birth) {
							*slot = CachedBirth::build(emitter, sim, birth);
						}
					} else {
						self.rate.truncate(rate_cursor);
						self.rate.push_back(CachedBirth::build(emitter, sim, birth));
					}
				} else {
					self.rate.push_back(CachedBirth::build(emitter, sim, birth));
				}
				let idx = rate_cursor;
				rate_cursor += 1;
				&self.rate[idx]
			} else {
				if let Some(slot) = self.bursts.get_mut(burst_cursor) {
					if slot.stream == birth.stream {
						if !slot.matches_birth(emitter, birth) {
							*slot = CachedBirth::build(emitter, sim, birth);
						}
					} else {
						self.bursts.truncate(burst_cursor);
						self.bursts.push(CachedBirth::build(emitter, sim, birth));
					}
				} else {
					self.bursts.push(CachedBirth::build(emitter, sim, birth));
				}
				let idx = burst_cursor;
				burst_cursor += 1;
				&self.bursts[idx]
			};
			let Some(mut particle) = cached.eval(emitter, sim, emitter.age(birth), emitter.lived(birth)) else {
				continue;
			};
			if emitter.locked_to_part {
				let moved = birth.follow.unwrap_or(emitter.cframe) * cached.inv_cframe;
				particle.position = moved.transform_point3(particle.position);
				particle.velocity = moved.transform_vector3(particle.velocity);
			}
			particles.push(particle);
			if particles.len() >= MAX_PARTICLES {
				hit_cap = true;
				break;
			}
		}
		if !hit_cap {
			self.bursts.truncate(burst_cursor);
			self.rate.truncate(rate_cursor);
		}
		if !particles.windows(2).all(|pair| pair[0].age.total_cmp(&pair[1].age) != std::cmp::Ordering::Less) {
			particles.sort_by(|a, b| b.age.total_cmp(&a.age));
		}
		particles
	}
}

/// Persistent per-clip live particle simulation cache: caches emitter LUTs and per-birth RNG/spawn/
/// spread/flipbook/inverse invariants across frames for bit-identical `simulate()` output in O(living) FMAs.
#[derive(Default)]
#[doc(hidden)]
pub struct LiveParticleSimCache {
	slots: Vec<CachedEmitterSlot>,
}

impl LiveParticleSimCache {
	fn align(&mut self, emitters: &[ParticleEmitter]) {
		if self.slots.len() == emitters.len() && self.slots.iter().zip(emitters).all(|(slot, emitter)| slot.is(emitter)) {
			return;
		}
		let mut old: HashMap<(Option<rbx_dom_weak::types::Ref>, u64, String), CachedEmitterSlot> = HashMap::with_capacity(self.slots.len());
		for mut slot in self.slots.drain(..) {
			let path = std::mem::take(&mut slot.path);
			old.insert((slot.referent, slot.seed, path), slot);
		}
		self.slots = emitters
			.iter()
			.map(|emitter| match old.remove(&(emitter.referent, emitter.seed, emitter.path.clone())) {
				Some(mut slot) => {
					slot.path.clone_from(&emitter.path);
					slot
				}
				None => CachedEmitterSlot::new(emitter),
			})
			.collect();
	}

	#[doc(hidden)]
	pub fn simulate(&mut self, emitters: &[ParticleEmitter]) -> Vec<Vec<Particle>> {
		self.align(emitters);
		self.slots.iter_mut().zip(emitters).map(|(slot, emitter)| slot.simulate_live(emitter)).collect()
	}

	/// Fused parallel simulation + camera-independent trig/fade/summary precomputation across all
	/// emitters, preserving exact emitter ordering and bit-identical results to `prepare_particles`.
	pub(super) fn prepare_filtered(
		&mut self,
		emitters: &[ParticleEmitter],
		groups: &[ParticleGroup],
		should_simulate: impl Fn(usize, &ParticleEmitter) -> bool + Sync,
	) -> PreparedParticles {
		self.align(emitters);
		let run_one = |(idx, (slot, emitter)): (usize, (&mut CachedEmitterSlot, &ParticleEmitter))| {
			let list = if groups[idx].texture && should_simulate(idx, emitter) {
				slot.simulate_live(emitter)
			} else {
				Vec::new()
			};
			let (pre, summary, drawn) = precompute_emitter(emitter, &list);
			(list, pre, summary, drawn)
		};
		let results: Vec<(Vec<Particle>, Vec<PrecomputedParticle>, EmitterSummary, usize)> = if emitters.len() >= 16 {
			use rayon::prelude::*;
			self.slots.par_iter_mut().zip(emitters.par_iter()).enumerate().map(run_one).collect()
		} else {
			self.slots.iter_mut().zip(emitters.iter()).enumerate().map(run_one).collect()
		};
		let n = results.len();
		let mut particles = Vec::with_capacity(n);
		let mut pre = Vec::with_capacity(n);
		let mut summaries = Vec::with_capacity(n);
		let mut drawn_count = 0usize;
		for (list, p, summary, drawn) in results {
			particles.push(list);
			pre.push(p);
			summaries.push(summary);
			drawn_count += drawn;
		}
		PreparedParticles { particles, pre, groups: groups.to_vec(), summaries, drawn_count }
	}
}

struct SpawnSample<'a> {
	frame: &'a glam::Affine3A,
	size: Vec3,
	inherited: Vec3,
	age: f32,
	lived: f32,
	index: u64,
	with: BornWith,
}

/// An emitter's Acceleration in the world for a particle born at `frame`: along the emitter's own axes there when it is LockedToPart (client
/// 0.751: notes/render.md "Particles"), else as it is.
fn pull(emitter: &ParticleEmitter, frame: &glam::Affine3A) -> Vec3 {
	if emitter.locked_to_part { frame.transform_vector3(emitter.acceleration) } else { emitter.acceleration }
}

fn particle_with(emitter: &ParticleEmitter, sim: &EmitterSim, sample: SpawnSample<'_>, rng: &mut Rng) -> Option<Particle> {
	let SpawnSample { frame, size, inherited, age, lived, index, with } = sample;
	let lifetime = rng.range(with.lifetime).min(LONGEST_LIFE);
	if lifetime <= 0.0 || age >= lifetime - AGE_EDGE || lived > lifetime + LIFE_EDGE {
		return None;
	}
	let speed = rng.range(with.speed);
	let (local, direction) = spawn(emitter, &with.launch, size, rng);
	let direction = spread(direction, with.launch.spread_angle, rng);
	let rotation = frame.matrix3;
	let start = Vec3::from(frame.translation) + Vec3::from(rotation * glam::Vec3A::from(local));
	let velocity = Vec3::from(rotation * glam::Vec3A::from(direction)).normalize_or_zero() * speed + inherited;
	let acceleration = pull(emitter, frame);
	let (position, velocity) = sim.motion(start, velocity, acceleration, emitter.wind, age, emitter.locked_to_part);
	let (rotation, rot_speed) = (rng.range(with.rotation), rng.range(with.rot_speed));
	let spin = turned(emitter, rotation, rot_speed, lifetime, age);
	let size_share = rng.unit();
	let transparency_share = rng.unit();
	let squash_share = rng.unit();
	let life = (age / lifetime).clamp(0.0, 1.0);
	let frames = flipbook(emitter, age, lifetime, index, rng);
	let at = SequenceSample::at(life);
	let sample_seq = |keys: &[(f32, f32, f32)], lut: &Option<[f32; SEQUENCE_SAMPLES]>, low: f32, high: f32, share: f32| -> f32 {
		if let Some(table) = lut {
			let a = table[at.index];
			let b = table[at.index + 1];
			return a + (b - a) * at.fraction;
		}
		at.read(keys, low, high, share)
	};
	let color = match &sim.color_lut {
		Some(table) => table[at.index].lerp(table[at.index + 1], at.fraction),
		None => color_at(&emitter.color, at.t0).lerp(color_at(&emitter.color, at.t1), at.fraction),
	};
	Some(Particle {
		position,
		velocity,
		age,
		size: (match emitter.size_seconds {
			Some(span) => number_at(&emitter.size_keys, (age / span).clamp(0.0, 1.0), &[]),
			None => sample_seq(&emitter.size_keys, &sim.size_lut, 0.0, f32::INFINITY, size_share),
		} + with.size_add)
		.max(0.0),
		squash: sample_seq(&emitter.squash, &sim.squash_lut, f32::NEG_INFINITY, f32::INFINITY, squash_share),
		rotation: spin,
		color,
		opacity: whole_255ths(emitter, 1.0 - sample_seq(&emitter.transparency, &sim.transparency_lut, 0.0, 1.0, transparency_share).clamp(0.0, 1.0)),
		frames,
		rate: false,
		stream: 0,
	})
}

pub fn simulate(emitter: &ParticleEmitter) -> Vec<Particle> {
	let mut particles = Vec::new();
	if let Some(births) = &emitter.births {
		if births.is_empty() {
			return particles;
		}
		let sim = EmitterSim::new(emitter, births.len() >= 4);
		particles.reserve(births.len().min(MAX_PARTICLES));
		for birth in births.iter() {
			let mut rng = Rng::new(emitter.seed, birth.stream);
			// a part moved by its CFrame lends its particles no velocity, whatever VelocityInheritance
			// (particle-moving inherit: the same still line as without it)
			let Some(mut particle) = particle_with(
				emitter,
				&sim,
				SpawnSample { frame: &birth.cframe, size: birth.size, inherited: inherited(emitter, birth), age: emitter.age(birth), lived: emitter.lived(birth), index: birth.index, with: emitter.born_with(birth.at) },
				&mut rng,
			) else {
				continue;
			};
			// a burst's streams start at 2^40 (scene::playback), Rate's count up from 1
			particle.rate = birth.stream < 1 << 40;
			particle.stream = birth.stream;
			// LockedToPart: the particles move with the emitter since their emission (not as physics moves it)
			if emitter.locked_to_part {
				let moved = birth.follow.unwrap_or(emitter.cframe) * birth.cframe.inverse();
				particle.position = moved.transform_point3(particle.position);
				particle.velocity = moved.transform_vector3(particle.velocity);
			}
			particles.push(particle);
			if particles.len() >= MAX_PARTICLES {
				break;
			}
		}
		if !particles.windows(2).all(|pair| pair[0].age.total_cmp(&pair[1].age) != std::cmp::Ordering::Less) {
			particles.sort_by(|a, b| b.age.total_cmp(&a.age));
		}
		return particles;
	}
	let sim = EmitterSim::new(emitter, true);
	// each burst's particles' places among the emitter's spawns, the oldest burst's first
	let mut oldest_first: Vec<usize> = (0..emitter.bursts.len()).collect();
	oldest_first.sort_by(|&a, &b| emitter.bursts[b].0.total_cmp(&emitter.bursts[a].0));
	let mut first_index = vec![0u64; emitter.bursts.len()];
	let mut spawned = 0u64;
	for burst in oldest_first {
		first_index[burst] = spawned;
		spawned += emitter.bursts[burst].1 as u64;
	}
	for (burst, &(age, count)) in emitter.bursts.iter().enumerate() {
		for index in 0..count {
			let stream = (1 << 40) + ((burst as u64) << 20) + index as u64;
			let mut rng = Rng::new(emitter.seed, stream);
			if let Some(particle) = particle_with(
				emitter,
				&sim,
				SpawnSample { frame: &emitter.cframe, size: emitter.size, inherited: Vec3::ZERO, age, lived: age, index: first_index[burst] + index as u64, with: emitter.born_with(f32::MAX) },
				&mut rng,
			) {
				particles.push(Particle { stream, ..particle });
			}
		}
	}
	if emitter.enabled && emitter.rate > 0.0 {
		let longest = emitter.lifetime.0.max(emitter.lifetime.1).min(LONGEST_LIFE);
		let phase = Rng::new(emitter.seed, 0).unit();
		let mut index = 0u64;
		loop {
			let age = (index as f32 + phase) / emitter.rate;
			if age > longest || particles.len() >= MAX_PARTICLES {
				break;
			}
			let mut rng = Rng::new(emitter.seed, index + 1);
			// (a steady emitter's history is not known: its particles counted from the youngest)
			if let Some(particle) = particle_with(
				emitter,
				&sim,
				SpawnSample { frame: &emitter.cframe, size: emitter.size, inherited: Vec3::ZERO, age, lived: age, index, with: emitter.born_with(f32::MAX) },
				&mut rng,
			) {
				particles.push(Particle { rate: true, stream: index + 1, ..particle });
			}
			index += 1;
		}
	}
	if !particles.windows(2).all(|pair| pair[0].age.total_cmp(&pair[1].age) != std::cmp::Ordering::Less) {
		particles.sort_by(|a, b| b.age.total_cmp(&a.age));
	}
	particles
}

/// The particle pipelines (per MSAA sample count, whether the draw's flipbook cross-fades and whether its emitter has
/// layers), their texture bind group layout and samplers (the layers' repeat); the legacy effects' linear-light
/// pipelines, the composite of their layer over the scene and the layer of what blends after them laid over that. Each
/// pipeline is made the first time an emitter draws with it.
pub struct ParticlePipelines {
	maker: Maker,
	#[doc(hidden)]
	pub layout: wgpu::BindGroupLayout,
	#[doc(hidden)]
	pub sampler: wgpu::Sampler,
	#[doc(hidden)]
	pub layer_sampler: wgpu::Sampler,
	module: wgpu::ShaderModule,
	pipeline_layout: wgpu::PipelineLayout,
	/// [into the legacy effects' linear-light layer?][sample count][cross-fades?][layers?]
	pipelines: [[[[std::sync::OnceLock<wgpu::RenderPipeline>; 2]; 2]; SAMPLE_COUNTS.len()]; 2],
	pub composite_layout: wgpu::BindGroupLayout,
	composite_module: wgpu::ShaderModule,
	composite_pipeline_layout: wgpu::PipelineLayout,
	/// `fs_legacy_composite`, `fs_blended_over`
	composites: [std::sync::OnceLock<wgpu::RenderPipeline>; 2],
	/// `fs_target_cap` (the frame's group alone) for each sample count
	cap_layout: wgpu::PipelineLayout,
	caps: [std::sync::OnceLock<wgpu::RenderPipeline>; SAMPLE_COUNTS.len()],
	/// `vs_target_cap_quad` + `fs_target_cap` for GPU-driven indirect cap quads
	cap_quads: [std::sync::OnceLock<wgpu::RenderPipeline>; SAMPLE_COUNTS.len()],
	/// Shared static `u32` quad index buffer covering `MAX_PARTICLES` quads (`[0,2,3, 0,3,1, ...]`).
	quad_ib: std::sync::OnceLock<wgpu::Buffer>,
}

impl ParticlePipelines {
	pub fn new(maker: Maker, frame_layout: &wgpu::BindGroupLayout) -> Self {
		let device = &maker.device;
		let filtered = |binding: u32| wgpu::BindGroupLayoutEntry {
			binding,
			visibility: wgpu::ShaderStages::FRAGMENT,
			ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
			count: None,
		};
		let sampling = |binding: u32| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
		// the particle's texture and sampler, its detail's and warp's textures and their repeating sampler
		let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("particle texture"), entries: &[filtered(0), sampling(1), filtered(2), filtered(3), sampling(4)] });
		let sampler = |label: &str, address_mode: wgpu::AddressMode| {
			device.create_sampler(&wgpu::SamplerDescriptor {
				label: Some(label),
				address_mode_u: address_mode,
				address_mode_v: address_mode,
				mag_filter: wgpu::FilterMode::Linear,
				min_filter: wgpu::FilterMode::Linear,
				mipmap_filter: wgpu::FilterMode::Linear,
				..Default::default()
			})
		};
		let (sampler, layer_sampler) = (sampler("particle", wgpu::AddressMode::ClampToEdge), sampler("particle layers", wgpu::AddressMode::Repeat));
		let particle_source = format!("{}\n{}\n{}", super::pipelines::shader_source("common.wgsl", COMMON), super::pipelines::shader_source("particle.wgsl", PARTICLE), super::pipelines::shader_source("voxel_read.wgsl", super::pipelines::VOXEL_READ));
		let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("particle"), source: wgpu::ShaderSource::Wgsl(particle_source.into()) });
		let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("particle"), bind_group_layouts: &[frame_layout, &layout], push_constant_ranges: &[] });
		let texture = |binding: u32| wgpu::BindGroupLayoutEntry {
			binding,
			visibility: wgpu::ShaderStages::FRAGMENT,
			ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
			count: None,
		};
		let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("legacy composite"), entries: &[texture(0), texture(1)] });
		let composite_source = format!("{}\n{}", super::pipelines::shader_source("fullscreen.wgsl", super::pipelines::FULLSCREEN), super::pipelines::shader_source("legacy.wgsl", LEGACY));
		let composite_module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("legacy composite"), source: wgpu::ShaderSource::Wgsl(composite_source.into()) });
		let composite_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("legacy composite"), bind_group_layouts: &[&composite_layout], push_constant_ranges: &[] });
		let cap_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("target cap"), bind_group_layouts: &[frame_layout], push_constant_ranges: &[] });
		Self { layout, sampler, layer_sampler, module, pipeline_layout, pipelines: Default::default(), composite_layout, composite_module, composite_pipeline_layout, composites: Default::default(), cap_layout, caps: Default::default(), cap_quads: Default::default(), quad_ib: std::sync::OnceLock::new(), maker }
	}

	/// Shared static quad `u32` index buffer covering up to `MAX_PARTICLES` quads per emitter (`24,576` indices = 96 KB).
	/// Exact triangle vertex order for `[tl, tr, bl, br]`: `(0, 2, 3)` and `(0, 3, 1)` matching `[tl, bl, br, tl, br, tr]`.
	pub fn quad_ib(&self) -> &wgpu::Buffer {
		self.quad_ib.get_or_init(|| {
			let mut indices = Vec::with_capacity(MAX_PARTICLES * 6);
			for q in 0..MAX_PARTICLES as u32 {
				let b = q * 4;
				indices.extend_from_slice(&[b, b + 2, b + 3, b, b + 3, b + 1]);
			}
			self.maker.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
				label: Some("particle quad ib"),
				contents: bytemuck::cast_slice(&indices),
				usage: wgpu::BufferUsages::INDEX,
			})
		})
	}

	/// The scene target's cap drawn as an indirect GPU-computed pixel-snapped NDC quad
	/// (`vs_target_cap_quad` + `fs_target_cap`): identical pixel coverage to `target_cap` + scissor,
	/// with 0 vertices drawn when an effect is GPU-occluded or off-view.
	pub fn target_cap_quad(&self, samples: u32) -> &wgpu::RenderPipeline {
		let index = SAMPLE_COUNTS.iter().position(|&count| count == samples).unwrap_or(0);
		self.maker.once(&self.cap_quads[index], &"fs_target_cap_quad", || {
			const ATTRS: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![0 => Float32x2];
			let min = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Min };
			self.maker.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some("fs_target_cap_quad"),
				layout: Some(&self.cap_layout),
				vertex: wgpu::VertexState {
					module: &self.module,
					entry_point: Some("vs_target_cap_quad"),
					buffers: &[wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Vertex, attributes: &ATTRS }],
					compilation_options: Default::default(),
				},
				primitive: Default::default(),
				depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH_FORMAT, depth_write_enabled: false, depth_compare: wgpu::CompareFunction::Always, stencil: Default::default(), bias: Default::default() }),
				multisample: wgpu::MultisampleState { count: SAMPLE_COUNTS[index], mask: !0, alpha_to_coverage_enabled: false },
				fragment: Some(wgpu::FragmentState {
					module: &self.module,
					entry_point: Some("fs_target_cap"),
					targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(wgpu::BlendState { color: min, alpha: min }), write_mask: wgpu::ColorWrites::COLOR })],
					compilation_options: Default::default(),
				}),
				multiview: None,
				cache: self.maker.cache.as_ref(),
			})
		})
	}

	/// The scene target's cap (particle.wgsl `fs_target_cap`): the target's colour down to it, the Min of the
	/// two, over the whole view (the pass's scissor bounds it), what is below it and the depth kept.
	pub fn target_cap(&self, samples: u32) -> &wgpu::RenderPipeline {
		let index = SAMPLE_COUNTS.iter().position(|&count| count == samples).unwrap_or(0);
		self.maker.once(&self.caps[index], &"fs_target_cap", || {
			let min = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Min };
			self.maker.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some("fs_target_cap"),
				layout: Some(&self.cap_layout),
				vertex: wgpu::VertexState { module: &self.module, entry_point: Some("vs_target_cap"), buffers: &[], compilation_options: Default::default() },
				primitive: Default::default(),
				depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH_FORMAT, depth_write_enabled: false, depth_compare: wgpu::CompareFunction::Always, stencil: Default::default(), bias: Default::default() }),
				multisample: wgpu::MultisampleState { count: SAMPLE_COUNTS[index], mask: !0, alpha_to_coverage_enabled: false },
				fragment: Some(wgpu::FragmentState {
					module: &self.module,
					entry_point: Some("fs_target_cap"),
					targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(wgpu::BlendState { color: min, alpha: min }), write_mask: wgpu::ColorWrites::COLOR })],
					compilation_options: Default::default(),
				}),
				multiview: None,
				cache: self.maker.cache.as_ref(),
			})
		})
	}

	pub fn pipeline(&self, samples: u32, cross_fade: bool, layers: bool) -> &wgpu::RenderPipeline {
		self.made(samples, cross_fade, layers, false)
	}

	/// The legacy effects' pipeline into their linear-light layer.
	pub fn linear(&self, samples: u32, cross_fade: bool) -> &wgpu::RenderPipeline {
		self.made(samples, cross_fade, false, true)
	}

	fn made(&self, samples: u32, cross_fade: bool, layers: bool, linear: bool) -> &wgpu::RenderPipeline {
		// (a sample count the pipelines are not made for draws with the first's)
		let index = SAMPLE_COUNTS.iter().position(|&count| count == samples).unwrap_or(0);
		// the fragment entry point, which names the pipeline in profiles too
		let entry = match (linear, layers) {
			(true, _) => "fs_particle_linear",
			(false, false) => "fs_particle",
			(false, true) => "fs_particle_layered",
		};
		self.maker.once(&self.pipelines[linear as usize][index][cross_fade as usize][layers as usize], &entry, || {
			// premultiplied in √x; the alpha written is opacity · (1 - LightEmission)
			let blend = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
			// legacy effects' layer: premultiplied linear light over the layer, its alpha the transmittance
			// of what is behind (cleared to 1)
			let transmittance = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
			let blend = if linear { wgpu::BlendState { color: blend, alpha: transmittance } } else { wgpu::BlendState { color: blend, alpha: blend } };
			let constants = [("CROSS_FADE", if cross_fade { 1.0 } else { 0.0 })];
			// an emitter with layers reads them from a second buffer
			let buffers = [ParticleVertex::layout(), LayerVertex::layout()];
			let (vertex_entry, buffers) = if layers { ("vs_particle_layered", &buffers[..]) } else { ("vs_particle", &buffers[..1]) };
			self.maker.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some(entry),
				layout: Some(&self.pipeline_layout),
				vertex: wgpu::VertexState { module: &self.module, entry_point: Some(vertex_entry), buffers, compilation_options: Default::default() },
				primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
				depth_stencil: Some(wgpu::DepthStencilState {
					format: DEPTH_FORMAT,
					depth_write_enabled: false,
					depth_compare: wgpu::CompareFunction::GreaterEqual,
					stencil: Default::default(),
					bias: Default::default(),
				}),
				multisample: wgpu::MultisampleState { count: SAMPLE_COUNTS[index], mask: !0, alpha_to_coverage_enabled: false },
				fragment: Some(wgpu::FragmentState {
					module: &self.module,
					entry_point: Some(entry),
					targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })],
					compilation_options: wgpu::PipelineCompilationOptions { constants: &constants, ..Default::default() },
				}),
				multiview: None,
				cache: self.maker.cache.as_ref(),
			})
		})
	}

	/// The legacy effects' layer composited over the scene.
	pub fn composite(&self) -> &wgpu::RenderPipeline {
		self.composited(0, "fs_legacy_composite")
	}

	/// The layer of what blends after the legacy effects laid over the scene with theirs.
	pub fn over(&self) -> &wgpu::RenderPipeline {
		self.composited(1, "fs_blended_over")
	}

	fn composited(&self, index: usize, entry: &str) -> &wgpu::RenderPipeline {
		self.maker.once(&self.composites[index], &entry, || {
			self.maker.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some(entry),
				layout: Some(&self.composite_pipeline_layout),
				vertex: wgpu::VertexState { module: &self.composite_module, entry_point: Some("vs_fullscreen"), buffers: &[], compilation_options: Default::default() },
				primitive: Default::default(),
				depth_stencil: None,
				multisample: Default::default(),
				fragment: Some(wgpu::FragmentState {
					module: &self.composite_module,
					entry_point: Some(entry),
					targets: &[Some(wgpu::ColorTargetState { format: HDR_FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })],
					compilation_options: Default::default(),
				}),
				multiview: None,
				cache: self.maker.cache.as_ref(),
			})
		})
	}
}

/// A view's particle quads: one vertex buffer, the layers' of the emitters with layers, each emitter's vertex range and
/// the point it sorts by.
pub struct ViewParticles {
	#[doc(hidden)]
	pub buffer: Option<wgpu::Buffer>,
	#[doc(hidden)]
	pub layer_buffer: Option<wgpu::Buffer>,
	pub draws: Vec<ParticleDraw>,
	/// The box where its particles with LightInfluence read the lights' voxels (render::voxel_field).
	pub lit: Option<(Vec3, Vec3)>,
}

pub struct ParticleDraw {
	pub emitter: usize,
	pub vertices: Range<u32>,
	/// When `indexed`, draw `0..index_count` from `ParticlePipelines::quad_ib()` with `base_vertex`.
	pub indexed: bool,
	pub base_vertex: i32,
	pub index_count: u32,
	/// Whether any of its particles shows two flipbook frames cross-faded (the others read one)
	pub cross_fades: bool,
	/// Where its [`LayerVertex`]es start in the view's layer buffer, for an emitter with layers (Detail, Warp or
	/// AlphaErosion): drawn by the pipeline that reads them
	pub layers: Option<u32>,
	pub center: Vec3,
	/// How far the eye is from the box Studio reckons its particles by (`EmitterSummary::reach`), 0 within it: what orders
	/// emitters at one distance.
	pub reach: f32,
	/// Whether it adds light (LightEmission above 0: what it leaves of the target and adds may pass the
	/// target's cap) and whether it blends over what is there (below 1), and the box its quads cover in
	/// clip space (x and y from, x and y to; the whole view where a corner is behind the eye): where the
	/// target's cap goes before what blends over it (`Renderer` transparent draws, particle.wgsl
	/// `fs_target_cap`)
	pub adds: bool,
	pub over: bool,
	pub screen: [f32; 4],
	/// Indirect draw slot in `GatedEffectsGpu::draw_indirect` when GPU occlusion gates this `z_offset > 0` draw.
	pub indirect_slot: Option<u32>,
	/// Indirect cap-quad slot in `GatedEffectsGpu::cap_indirect` when GPU occlusion gates this `adds && z_offset > 0` draw.
	pub cap_slot: Option<u32>,
}

/// The box `positions` cover in clip space (x and y from, x and y to), the whole view where one is behind
/// the eye: where what adds light takes the target down to its cap (`ParticleDraw::screen`).
#[doc(hidden)]
pub fn clip_box(positions: impl Iterator<Item = Vec3>, view_proj: &glam::Mat4) -> [f32; 4] {
	positions
		.into_iter()
		.try_fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |[x0, y0, x1, y1], position| {
			let clip = *view_proj * position.extend(1.0);
			(clip.w > 1e-4).then(|| [x0.min(clip.x / clip.w), y0.min(clip.y / clip.w), x1.max(clip.x / clip.w), y1.max(clip.y / clip.w)])
		})
		.unwrap_or([-1.0, -1.0, 1.0, 1.0])
}

/// FlipbookIncompatible's message for an emitter whose texture does not fit its flipbook, none for one that fits: "The flipbook
/// texture size must be an exact multiple of the flipbook layout size"
/// (create.roblox.com/docs/reference/engine/classes/ParticleEmitter#FlipbookIncompatible). It is of the emitter's own layout,
/// so it is asked for each scene and not kept with the textures' bind groups, which emitters of other layouts share.
#[doc(hidden)]
pub fn flipbook_incompatible(emitter: &ParticleEmitter, group: &ParticleGroup) -> Option<String> {
	let (width, height) = group.texture_size?;
	let (columns, rows) = emitter.flipbook_grid();
	(width % columns.max(1) != 0 || height % rows.max(1) != 0)
		.then(|| format!("{}: its {width} x {height} texture is incompatible with a {columns} x {rows} flipbook: the texture's size must be an exact multiple of the layout's", emitter.path))
}

#[doc(hidden)]
pub fn precompute_emitter(emitter: &ParticleEmitter, list: &[Particle]) -> (Vec<PrecomputedParticle>, EmitterSummary, usize) {
	if list.is_empty() {
		return (
			Vec::new(),
			EmitterSummary {
				occlusion_box: None,
				pos_bounds: None,
				corner_reach: 0.0,
				max_size: 0.0,
				reach: emitter.reach([]),
				has_non_rate: false,
			},
			0,
		);
	}
	let mut occ_min = Vec3::splat(f32::INFINITY);
	let mut occ_max = Vec3::splat(f32::NEG_INFINITY);
	let mut pos_min = Vec3::splat(f32::INFINITY);
	let mut pos_max = Vec3::splat(f32::NEG_INFINITY);
	let mut max_size = 0.0f32;
	let mut corner_reach = 0.0f32;
	let mut has_non_rate = false;
	let mut drawn_count = 0usize;
	let mut emitter_pre = Vec::with_capacity(list.len());
	let slow_sq = SLOWEST_ORIENTED * SLOWEST_ORIENTED;
	let needs_vel = matches!(emitter.orientation, 2 | 3);
	let mut last_rot_bits = 0u32;
	let mut last_sin_cos = (0.0f32, 1.0f32);
	for p in list {
		if p.opacity > 0.0 {
			drawn_count += 1;
		}
		let sz = p.size.max(0.0);
		let half = Vec3::splat(sz);
		occ_min = occ_min.min(p.position - half);
		occ_max = occ_max.max(p.position + half);
		pos_min = pos_min.min(p.position);
		pos_max = pos_max.max(p.position);
		max_size = max_size.max(sz);
		let stretch = squash_stretch(p.squash);
		corner_reach = corner_reach.max(sz * stretch.max(1.0 / stretch) * std::f32::consts::SQRT_2);
		has_non_rate |= !p.rate;
		let pre_p = if p.opacity <= 0.0 || p.size <= 0.0 {
			PrecomputedParticle {
				vel_norm: Vec3::ZERO,
				sin_r: 0.0,
				cos_r: 1.0,
				huge_fade: 0.0,
				stretch,
				vel_ok: false,
			}
		} else {
			let rot_bits = p.rotation.to_bits();
			let (sin_r, cos_r) = if rot_bits == 0 {
				(0.0, 1.0)
			} else if rot_bits == last_rot_bits {
				last_sin_cos
			} else {
				let sc = p.rotation.to_radians().sin_cos();
				last_rot_bits = rot_bits;
				last_sin_cos = sc;
				sc
			};
			let (vel_norm, vel_ok) = if needs_vel {
				let len_sq = p.velocity.length_squared();
				if len_sq > slow_sq { (p.velocity.normalize_or_zero(), true) } else { (Vec3::ZERO, false) }
			} else {
				(Vec3::ZERO, false)
			};
			PrecomputedParticle {
				vel_norm,
				sin_r,
				cos_r,
				huge_fade: huge_fade(p.size),
				stretch,
				vel_ok,
			}
		};
		emitter_pre.push(pre_p);
	}
	(
		emitter_pre,
		EmitterSummary {
			occlusion_box: Some((occ_min, occ_max)),
			pos_bounds: Some((pos_min, pos_max)),
			corner_reach,
			max_size,
			reach: emitter.reach([pos_min, pos_max]),
			has_non_rate,
		},
		drawn_count,
	)
}

/// An emitter on a part a game keeps under the camera (scene::follow), as seen from `camera`: its
/// steady state moved to where the part stands for it. None for any other emitter, and for one a
/// playback emitted (its births were made where the part moved, frame by frame).
#[doc(hidden)]
pub fn followed(emitter: &ParticleEmitter, particles: &[Particle], camera: &Camera) -> Option<(ParticleEmitter, Vec<Particle>)> {
	let follow = emitter.follow.filter(|_| emitter.births.is_none())?;
	let offset = follow.offset(camera.eye, -Vec3::from(camera.world.matrix3.z_axis));
	let mut moved = emitter.clone();
	moved.cframe.translation += glam::Vec3A::from(offset);
	let particles = particles.iter().map(|particle| Particle { position: particle.position + offset, ..*particle }).collect();
	Some((moved, particles))
}

/// The corners of a frame's cell in the flipbook grid (left-to-right, top-to-bottom).
#[doc(hidden)]
pub fn cell(frame: u32, (columns, rows): (u32, u32)) -> [f32; 4] {
	let (column, row) = (frame % columns, (frame / columns) % rows);
	[column as f32 / columns as f32, row as f32 / rows as f32, (column + 1) as f32 / columns as f32, (row + 1) as f32 / rows as f32]
}

#[doc(hidden)]
pub fn offset_billboard(emitter: &ParticleEmitter) -> bool {
	emitter.orientation == 0 && emitter.z_offset != 0.0
}

/// Only the rounded world corners can settle shifted clipping. The box counts every possible
/// front-facing centre at its original projection depth, even inside the near plane.
#[doc(hidden)]
pub fn coverage_depth(emitter: &ParticleEmitter, camera: &Camera, min_depth: f32, max_depth: f32) -> Option<f32> {
	if emitter.orientation != 0 {
		return Some(min_depth.max(camera.near));
	}
	if emitter.z_offset == 0.0 {
		return (max_depth >= camera.near).then_some(min_depth.max(camera.near));
	}
	(max_depth > 0.0).then_some(min_depth.max(0.0))
}

/// Both builders and the budget must project exactly the same four rounded positions.
#[doc(hidden)]
pub fn quad_corners(center: Vec3, axes: (Vec3, Vec3), size: f32, stretch: f32, turn: (f32, f32), spin_texture: bool) -> ([Vec3; 4], (f32, f32)) {
	let (right, up) = axes;
	let (sin, cos) = turn;
	// A legacy effect can spin the texture within the upright quad instead.
	let (right, up) = if spin_texture { axes } else { (right * cos + up * sin, up * cos - right * sin) };
	let (width, height) = (2.0 * size / stretch, 2.0 * size * stretch);
	let (half_right, half_up) = (right * (width * 0.5), up * (height * 0.5));
	let corners = [center - half_right + half_up, center + half_right + half_up, center - half_right - half_up, center + half_right - half_up];
	(corners, (width, height))
}

/// particle_vertex produces z = near * w / (w - ZOffset), substituting a negative divisor
/// around zero. Reject only beyond a shared homogeneous plane. Opposite signs of the
/// divisor can leave a visible strip between corners which individually all fail.
#[doc(hidden)]
pub fn offset_clipped(view: &Mat4, z_offset: f32, corners: &[Vec3; 4]) -> bool {
	let row = view.row(3);
	let near = view.w_axis.z;
	// Keep exceptional ranges. Within these bounds the product and division stay normal,
	// and flushing subnormal inputs to zero is negligible compared with the margin.
	if view.row(2) != glam::Vec4::W * near || !(1e-6..=1e12).contains(&near) || row.abs().max_element() > 1e12 {
		return false;
	}
	// A signed coordinate needs no arithmetic. In particular w == ZOffset then
	// gives the negative substitute exactly, even for a large burst at the eye.
	let axis = row.abs();
	let exact = axis == glam::Vec4::X || axis == glam::Vec4::Y || axis == glam::Vec4::Z;
	let mut below = true;
	let mut above = true;
	for corner in corners {
		let p = corner.extend(1.0);
		let w = row.dot(p);
		// Bound dot-product cancellation by the sum of absolute terms, allowing for
		// different evaluation orders, subtraction and the shader's multiply/divide.
		let scale = row.abs().dot(p.abs()) + z_offset.abs() + near;
		let margin = 16.0 * f32::EPSILON * scale;
		if !(scale <= 1e12 && p.abs().max_element() <= 1e12 && w > margin) {
			return false;
		}
		let moved = w - z_offset;
		below &= (exact && w <= z_offset) || moved + margin < 1e-6; // z < 0
		above &= moved - margin > 1e-6 && moved + margin < near; // z > w
		if !below && !above {
			return false;
		}
	}
	true
}

/// How many viewports' worth of pixels an emitter's `particles` cover seen from `camera` (each quad at
/// most one): the size of the blended work they make. A quad counts the part of it on screen (a map's
/// mist, beside and behind a first-person camera as much as before it, counted 160-345 views where
/// the view showed a fraction of that), less what the far Rate thins.
/// The emitter makes `rate` of what its Rate emits (a graphics quality level's share,
/// crate::quality::Quality::particle_rate). Its particles stand `follow_off` from where they are, following the camera
/// (moved here rather than in a copy of an entire burst).
#[doc(hidden)]
pub fn coverage_at(emitter: &ParticleEmitter, particles: &[Particle], camera: &Camera, aspect: f32, rate: f32, follow_off: Vec3) -> f32 {
	let view = offset_billboard(emitter).then(|| camera.view_projection(aspect));
	let m = camera.world.matrix3;
	let (right, up, forward) = (Vec3::from(m.x_axis), Vec3::from(m.y_axis), -Vec3::from(m.z_axis));
	let tan = (camera.fov.to_radians() * 0.5).tan();
	let aspect = aspect.max(1e-3);
	let rate_share = super::distance_lod(camera.distance(Vec3::from(emitter.cframe.translation) + follow_off)) * rate;
	particles
		.iter()
		.map(|particle| {
			let drawn = if particle.rate { thinned(rate_share, draw(emitter, RATE_SEED, particle)) } else { 1.0 };
			let center = particle.position + follow_off;
			let offset = center - camera.eye;
			let depth = offset.dot(forward);
			let size = particle.size;
			if drawn <= 0.0 || depth <= -2.0 * size {
				return 0.0;
			}
			let Some(near) = coverage_depth(emitter, camera, depth, depth) else { return 0.0 };
			if let Some(view) = &view {
				let turn = particle.rotation.to_radians().sin_cos();
				let (corners, _) = quad_corners(center, (right, up), size, squash_stretch(particle.squash), turn, emitter.spin_texture);
				if offset_clipped(view, emitter.z_offset, &corners) {
					return 0.0;
				}
			}
			// turned otherwise, a quad reaching past the eye may cover the view from beside it
			if emitter.orientation != 0 && depth < size {
				let view_height = 2.0 * near * tan;
				return drawn * (4.0 * size * size / (view_height * view_height * aspect)).min(1.0);
			}
			// its square on screen (half extents in the view's -1..1), clipped to the view
			let (scale_x, scale_y) = (1.0 / (near * tan * aspect), 1.0 / (near * tan));
			let (x, y, half_x, half_y) = (offset.dot(right) * scale_x, offset.dot(up) * scale_y, size * scale_x, size * scale_y);
			let across = ((x + half_x).min(1.0) - (x - half_x).max(-1.0)).max(0.0);
			let tall = ((y + half_y).min(1.0) - (y - half_y).max(-1.0)).max(0.0);
			drawn * across * tall * 0.25
		})
		.sum()
}

/// How many viewports' worth of pixels `triangles` shade from `view`, overlaps counted each time: each
/// one clipped to the view and measured as it lands on screen. [`coverage_at`] takes a particle for a
/// square facing the camera, which is cheap and enough to bound a render; a ring lying flat or a quad
/// seen edge-on shades a fraction of that (one effect's peak: 101 viewports by the square, 24 by
/// the engine's pixel-shader count), so what the GPU really does is priced here.
#[doc(hidden)]
pub fn shaded_area(view: &Mat4, triangles: impl Iterator<Item = [Vec3; 3]>) -> f32 {
	let inside: [fn(glam::Vec4) -> f32; 5] = [|c| c.w + c.x, |c| c.w - c.x, |c| c.w + c.y, |c| c.w - c.y, |c| c.w - 1e-4];
	let mut area = 0.0;
	let (mut polygon, mut next): (Vec<glam::Vec4>, Vec<glam::Vec4>) = (Vec::with_capacity(9), Vec::with_capacity(9));
	for triangle in triangles {
		polygon.clear();
		polygon.extend(triangle.iter().map(|corner| *view * corner.extend(1.0)));
		for side in inside {
			next.clear();
			for (index, &a) in polygon.iter().enumerate() {
				let b = polygon[(index + 1) % polygon.len()];
				let (from, to) = (side(a), side(b));
				if from >= 0.0 {
					next.push(a);
				}
				if (from >= 0.0) != (to >= 0.0) {
					next.push(a + (b - a) * (from / (from - to)));
				}
			}
			std::mem::swap(&mut polygon, &mut next);
			if polygon.is_empty() {
				break;
			}
		}
		if polygon.len() < 3 {
			continue;
		}
		let (mut twice, first) = (0.0, polygon[0]);
		let first = (first.x / first.w, first.y / first.w);
		for pair in polygon[1..].windows(2) {
			let (a, b) = ((pair[0].x / pair[0].w - first.0, pair[0].y / pair[0].w - first.1), (pair[1].x / pair[1].w - first.0, pair[1].y / pair[1].w - first.1));
			twice += a.0 * b.1 - a.1 * b.0;
		}
		// the view is 2 by 2 in these units
		area += twice.abs() * 0.125;
	}
	area
}

/// The pixels an emitter's particles really shade, in viewports: their quads as drawn.
#[doc(hidden)]
pub fn shaded(emitter: &ParticleEmitter, particles: &[Particle], camera: &Camera, aspect: f32) -> f32 {
	let view = camera.view_projection(aspect);
	let mut vertices = Vec::new();
	quads(emitter, particles, camera, 1.0, Some(&view), &mut vertices);
	shaded_area(&view, vertices.chunks_exact(3).map(|t| [Vec3::from(t[0].position), Vec3::from(t[1].position), Vec3::from(t[2].position)]))
}

/// A particle's fixed draw in [0, 1) against a thinning's share, by its emission (`stream`): which
/// particle it is whatever dies around it, from frame to frame.
#[doc(hidden)]
pub fn draw(emitter: &ParticleEmitter, seed: u64, particle: &Particle) -> f32 {
	Rng::new(emitter.seed ^ seed, particle.stream).unit()
}

/// How much of a particle a thinning to `share` draws (its opacity scaled), by its `draw`: all of
/// those well below the share, none above, and a margin of THIN_MARGIN of the share between fading
/// out, placed so that the share's worth is drawn (and at most 1.1 times the share's quads). As the
/// share moves with the view, a particle at the margin fades over frames instead of popping in and
/// out (a map's mist, cut to 37-79 % of its particles by the overdraw cap as a camera turned, its
/// clouds popping in a frame and out the next).
#[doc(hidden)]
pub fn thinned(share: f32, draw: f32) -> f32 {
	if share >= 1.0 {
		return 1.0;
	}
	if share <= 0.0 {
		return 0.0;
	}
	let margin = THIN_MARGIN * share;
	// the ramp's top: the share drawn is the area under clamp((top - draw) / margin, 0, 1) over [0, 1)
	let top = if 1.0 - share <= margin * 0.5 { 1.0 + margin - (2.0 * margin * (1.0 - share)).sqrt() } else { share + margin * 0.5 };
	((top - draw) / margin).clamp(0.0, 1.0)
}

/// Appends the particles' quads seen from `camera`, as two triangles each, in their order; `keep` below 1 draws that
/// share of them (`thinned`); with `view` (the frame's view-projection) leaving out those no pixel of the view can show
/// ([`off_view`]).
pub fn quads(emitter: &ParticleEmitter, particles: &[Particle], camera: &Camera, keep: f32, view: Option<&Mat4>, out: &mut Vec<ParticleVertex>) {
	// Cost and inspection callers retain their original unshifted triangles.
	quads_at(emitter, particles, camera, 1.0, keep, view, false, out, None);
}

/// [`quads`] where the emitter makes `rate` of what its Rate emits: a graphics quality level's share
/// (crate::quality::Quality::particle_rate: the client's Rate 300 emitter made 0.100 of level 21's at levels 1
/// and 2, 0.240 at 5, 0.480 at 10, 0.765 at 16, within 1 % of max(level, 2) / 21, and `Emit(300)` 300 at every
/// level), thinned as the far Rate is (by each particle's fixed draw, bursts kept whole). With `layers`, for an emitter
/// with layers, each particle also writes its vertices' [`LayerVertex`] there, one for one with `out`'s, but for
/// a layer that did not load ([`particle_layers`]).
#[allow(clippy::too_many_arguments)]
#[doc(hidden)]
pub fn quads_at(emitter: &ParticleEmitter, particles: &[Particle], camera: &Camera, rate: f32, keep: f32, view: Option<&Mat4>, clip_offset: bool, out: &mut Vec<ParticleVertex>, mut layers: Option<(&mut Vec<LayerVertex>, LayersLoaded)>) {
	let m = camera.world.matrix3;
	let (camera_right, camera_up, camera_back) = (Vec3::from(m.x_axis), Vec3::from(m.y_axis), Vec3::from(m.z_axis));
	let grid = emitter.flipbook_grid();
	let params3 = [emitter.brightness.max(0.0) * PARTICLE_RADIANCE, emitter.light_influence.clamp(0.0, 1.0), emitter.light_emission];
	// far off, an emitter shows that share of what its Rate emits, evenly over its particles' ages, by
	// the camera's distance to its centre (super::distance_lod), and all of a burst (particle-far-rate:
	// squares over boxes 50 to 2,000 studs off, the same size on screen, Rate 40 for 1 s against 40
	// emitted at once: Studio's Rate light 0.88 / 0.64 / 0.38 of the near boxes' at 300 / 500 / 700
	// studs, nothing from 1,000, its bursts alike at every distance; an effect's cloud anchor 1,100 studs
	// off; particle-far-box: 600-stud boxes reaching from 800 and 1,000 studs to 1,400 and 1,600 show
	// nothing, the one centred at 700 its share all along, so neither the nearest point nor each
	// particle's own distance). Legacy effects alike (legacy-far: Size 25 Fires 100 to 1,300 studs
	// off, Studio's light 0.98 / 0.82 / 0.59 / 0.22 of r-object's unthinned at 300 / 500 / 700 / 900 studs
	// and none from 1,100; legacy-far-fire: Size 8 ones dim more, by their size, from 200 studs, open)
	// Both thinnings pick particles by a fixed draw of their emission's (`thinned`), not by their place
	// among the living: as the oldest die each frame that place shifts, and picking by it swapped which
	// particles showed from frame to frame (a turning video's mist, vapor and far emitters flickering);
	// nor every 1 / share-th emitted, which swaps neighbours as the share moves with the camera
	let rate_share = super::distance_lod(camera.distance(Vec3::from(emitter.cframe.translation))) * rate;
	// a legacy effect's system draws its particles back to front from the camera (a Roblox client's steady
	// Fire with ring-coded textures: each flame's rings show at its own height, as sorting gives; oldest
	// first, the newest flames' rings stack at the base and the light by height reads 0.75-1.56 of the
	// client's band by band, sorted 0.77-1.22); a ParticleEmitter's oldest first
	let mut sorted = Vec::new();
	let ordered: &[Particle] = if emitter.mount.is_some() && particles.len() > 1 {
		sorted.extend_from_slice(particles);
		sorted.sort_by(|a: &Particle, b: &Particle| (b.position - camera.eye).length_squared().total_cmp(&(a.position - camera.eye).length_squared()));
		&sorted
	} else {
		particles
	};
	for particle in ordered {
		let rate = if particle.rate { thinned(rate_share, draw(emitter, RATE_SEED, particle)) } else { 1.0 };
		let fade = huge_fade(particle.size) * rate * thinned(keep, draw(emitter, OVERDRAW_SEED, particle));
		if particle.size <= 0.0 || particle.opacity <= 0.0 || fade <= 0.0 {
			continue;
		}
		// ZOffset leaves the quad where it is (the same size and place on screen) and moves each corner's depth
		// along the camera's axis from z to z - ZOffset, the GPU clipping what that brings to the near plane or
		// past it (`vs_particle`; the corners are dropped below once all of them are behind the eye or past the
		// near plane), a negative one as a positive one (`fixtures/draw-order.luau` "zstrip" in a Roblox
		// client: 30-stud VelocityParallel strips from 3 to 33 studs out crossing a wall 14 out show up to 12.67,
		// 11.43 and 9.48 studs out at ZOffset -0.5, -1 and -2 and nothing at -3, where the corners' depths put
		// the cut at 12.57, 11.36, 9.43 and in front of the strip, and a move of the particle along its view ray
		// at 13.62, 13.26, 12.6 and 12.0; "zsq": squares facing the camera keep their size on screen and go
		// behind a wall 2 studs back from ZOffset -2.1; "znear": also where a corner behind the eye turns
		// depth - ZOffset negative, the client drawing a strip's near part over a wall at ZOffset -1 and -3 and
		// nothing at -6, as `vs_particle` does). A particle whose middle is behind the eye draws nothing.
		let center = particle.position;
		let size = particle.size;
		let depth = (center - camera.eye).dot(-camera_back);
		if depth <= 0.0 {
			continue;
		}
		let z_offset = emitter.z_offset;
		let velocity = particle.velocity.normalize_or_zero();
		// a velocity-oriented particle at rest has no orientation and draws nothing, nor one slower than
		// SLOWEST_ORIENTED
		if matches!(emitter.orientation, 2 | 3) && particle.velocity.length_squared() <= SLOWEST_ORIENTED * SLOWEST_ORIENTED {
			continue;
		}
		// the image's right (u) and up (-v) axes before the rotation
		let (right, up) = match emitter.orientation {
			// about the world's up axis only
			1 => {
				let right = Vec3::Y.cross(camera.eye - center).normalize_or(camera_right);
				(right, Vec3::Y)
			}
			// the image's u along the motion itself (particle-basic: parallel shows the arrow's right
			// edge pointing up the motion), its v across the motion and the camera's view axis: a flat quad
			// seen in perspective, edge-on where the motion and the view axis share a plane with the eye,
			// not turned to face the ray to the particle; moving along the view axis, it lies across the
			// camera's right (fixtures/particle-probes.luau "vp" in a 0.747 client on its exact frame
			// clock: 16 squares 2.7-8.0 studs off the screen's middle, leaving in the horizontal and the
			// vertical plane at 0-90 degrees from the view axis, at 1 and 1.5e-4 studs a second; their
			// areas 3 / 116 / 234 / 459 / 688 / 989 px where facing the ray drew 688 / 358 / 1034 / 569 /
			// 1218 / 1202, and within 1 % of the client's at every angle so)
			2 => {
				let up = velocity.cross(camera_back);
				(velocity, if up.length_squared() > 1e-8 { up.normalize() } else { camera_right })
			}
			// facing along the motion, up as near the world's up as it can be (particle-basic:
			// perpendicular, moving at the camera, shows the image mirrored). Moving straight up or down
			// (within VERTICAL), as if tilted towards its emitter's Z axis: up against that when emitted
			// upwards and along it when emitted downwards, by the face it leaves from whatever the sign of
			// its Speed (vfx-perpendicular-reversed: the thirteen frames at Speed -0.5, every image as its
			// face puts it; an effect's aura discs, Top at a negative Speed, keep -Z: the black hole's run at
			// 0.55 s 7.6 of 255 from Studio over the pixels taking the velocity's sign moved, 20.1 with it);
			// along the motion that axis gives way to -X for an emitter moving along its +Z, and one moving
			// along its look vector (-Z) draws nothing (vfx-perpendicular-frames:
			// arrows moving up and down off attachments in thirteen exact frames, every image turned as
			// this puts it, the two emitting Front missing; vfx-tilt: an effect's portal, on a part turned so
			// its Front is the world's up, 4.4e-8 off, draws nothing, 1e-6 off it does). Unturned that is
			// up along -Z either way (vfx-perpendicular-top: seen from above Studio's images point as when
			// tilted towards +Z going up and towards -Z going down), and the residue left along the motion
			// where its length rounds off 1 is taken out (an effect's Burn at 0.112 studs a second drew a
			// quad of no width; 5,984 of one game's emitters move straight up or down)
			3 => {
				let residue = Vec3::Y - velocity * velocity.y;
				let residue = residue - velocity * velocity.dot(residue);
				let up = if residue.length_squared() > VERTICAL * VERTICAL {
					residue.normalize()
				} else {
					// by the face it is emitted from, whichever way its Speed sends it
					let m = emitter.cframe.matrix3;
					let (x, z) = (Vec3::from(m.x_axis).normalize_or(Vec3::X), Vec3::from(m.z_axis).normalize_or(Vec3::Z));
					let emitted = (glam::Mat3::from(m) * NORMALS[emitter.emission_direction.min(5) as usize]).normalize_or(velocity);
					let across = |axis: Vec3| axis - velocity * velocity.dot(axis);
					let tilt = if across(z).length_squared() > 1e-6 {
						across(z)
					} else if emitted.dot(z) > 0.0 {
						across(-x)
					} else {
						continue;
					};
					(tilt * -emitted.y.signum()).normalize()
				};
				(velocity.cross(up), up)
			}
			_ => (camera_right, camera_up),
		};
		// anticlockwise on the screen ([`turned`])
		let (sin, cos) = particle.rotation.to_radians().sin_cos();
		// Keep the upright axes for the layers.
		let (corners, dimensions) = quad_corners(center, (right, up), size, squash_stretch(particle.squash), (sin, cos), emitter.spin_texture);
		let (frame, next, blend) = particle.frames;
		let (a, b) = (cell(frame, grid), cell(next, grid));
		let corner = |position: Vec3, u: f32, v: f32| ParticleVertex {
			position: position.into(),
			uv: {
				let (u, v) = if emitter.spin_texture { (0.5 + (u - 0.5) * cos - (v - 0.5) * sin, 0.5 + (u - 0.5) * sin + (v - 0.5) * cos) } else { (u, v) };
				[a[0] + (a[2] - a[0]) * u, a[1] + (a[3] - a[1]) * v, b[0] + (b[2] - b[0]) * u, b[1] + (b[3] - b[1]) * v]
			},
			color: [particle.color.x, particle.color.y, particle.color.z, particle.opacity * fade],
			// its Size before ZOffset's scaling (particle-soft zoffset-gap0.5 fades like gap0.5)
			soft_depth: if emitter.orientation != 0 { FLAT_SOFT_DEPTH } else { particle.size * SOFT_DEPTH },
			params: [params3[0], params3[1], params3[2], blend],
			extra: [emitter.cap, emitter.white_share, emitter.alpha_ramp.1, emitter.alpha_ramp.0],
			z_offset,
		};
		if view.is_some_and(|view| off_view(view, &corners)) {
			continue;
		}
		if depth_clipped(camera, emitter, view.filter(|_| clip_offset), &corners) {
			continue;
		}
		let top_left = corner(corners[0], 0.0, 0.0);
		let top_right = corner(corners[1], 1.0, 0.0);
		let bottom_left = corner(corners[2], 0.0, 1.0);
		let bottom_right = corner(corners[3], 1.0, 1.0);
		out.extend_from_slice(&[top_left, bottom_left, bottom_right, top_left, bottom_right, top_right]);
		if let (Some((layers, loaded)), Some(spec)) = (layers.as_mut(), emitter.layers.as_deref()) {
			let pose = particle_layers(emitter, spec, particle, *loaded);
			let quad = quad_layers(&pose, &corners, center, (right, up), dimensions, [a[2] - a[0], a[3] - a[1]]);
			let corner = |index: usize, u: f32, v: f32| quad.vertex(corners[index], u, v);
			let (top_left, top_right, bottom_left, bottom_right) = (corner(0, 0.0, 0.0), corner(1, 1.0, 0.0), corner(2, 0.0, 1.0), corner(3, 1.0, 1.0));
			layers.extend_from_slice(&[top_left, bottom_left, bottom_right, top_left, bottom_right, top_right]);
		}
	}
}

/// How far a warp vector of length 1 moves where a particle reads its texture, in its quads (`particle-layers` warp, the
/// arrow as its own warp: 0.12 / 0.12 of its pixels within 8/255 of Studio 0.749's without the warp, 0.99 / 0.98 with
/// this reach; warp-flipbook, BaseWarpStrength 3 in a Grid2x2 frame: 0.01 / 0.12 → 0.97 / 1.00).
const WARP_REACH: f32 = 0.1;

/// A particle's layers over its quad, as its corners carry them to particle.wgsl `layered_texel`: where each corner
/// reads the detail and the warp, how a warp vector moves where the particle reads its frame (in the frame's 0..1) and
/// where the detail reads its texture, its AlphaErosion and which layers draw.
#[doc(hidden)]
pub struct QuadLayers {
	center: Vec3,
	/// The quad's right and up before its turn, and its width and height.
	axes: (Vec3, Vec3),
	size: (f32, f32),
	/// Each layer's mapping of the unturned quad's middle-relative point ([`LayerPose::mapping`]).
	detail: (glam::Mat2, glam::Vec2),
	warp: (glam::Mat2, glam::Vec2),
	/// The flipbook frame's width and height in the sheet.
	cell: [f32; 2],
	/// The 2 x 2 matrices (by columns) from a warp vector to the move of the frame's read and of the detail's.
	#[doc(hidden)]
	pub warp_base: [f32; 4],
	#[doc(hidden)]
	pub warp_detail: [f32; 4],
	/// AlphaErosion, whether the detail draws, whether the warp does.
	layer: [f32; 4],
}

impl QuadLayers {
	/// A point of the quad on the unturned quad: 0..1 across its right, 0..1 down its up.
	fn upright(&self, position: Vec3) -> glam::Vec2 {
		let offset = position - self.center;
		glam::Vec2::new(offset.dot(self.axes.0) / self.size.0 + 0.5, 0.5 - offset.dot(self.axes.1) / self.size.1)
	}

	/// A corner's layer vertex: the corner at `position`, `u` and `v` in its frame.
	#[doc(hidden)]
	pub fn vertex(&self, position: Vec3, u: f32, v: f32) -> LayerVertex {
		let point = self.upright(position) - 0.5;
		let (detail, warp) = (self.detail.0 * point + self.detail.1, self.warp.0 * point + self.warp.1);
		LayerVertex { layer_uv: [detail.x, detail.y, warp.x, warp.y], local: [u, v, self.cell[0], self.cell[1]], warp_base: self.warp_base, warp_detail: self.warp_detail, layer: self.layer }
	}
}

/// A particle's [`QuadLayers`] for its quad: its corners (top left, top right, bottom left, bottom right), middle, axes
/// before its turn, width and height, and its flipbook frame's size in the sheet.
#[doc(hidden)]
pub fn quad_layers(layers: &ParticleLayers, corners: &[Vec3; 4], center: Vec3, axes: (Vec3, Vec3), size: (f32, f32), cell: [f32; 2]) -> QuadLayers {
	let off = (glam::Mat2::ZERO, glam::Vec2::ZERO);
	let detail = layers.detail.map_or(off, |pose| pose.mapping());
	let warp = layers.warp.map_or(off, |pose| pose.mapping());
	let drawn = |layer: Option<LayerPose>| if layer.is_some() { 1.0 } else { 0.0 };
	let mut quad = QuadLayers { center, axes, size, detail, warp, cell, warp_base: [0.0; 4], warp_detail: [0.0; 4], layer: [layers.erosion.clamp(0.0, 1.0), drawn(layers.detail), drawn(layers.warp), 0.0] };
	if let Some(pose) = layers.warp {
		let moved = pose.turned() * WARP_REACH;
		// the frame's 0..1 as a function of the unturned quad's, from three corners: the particle's turn and its Squash
		let (origin, across, down) = (quad.upright(corners[0]), quad.upright(corners[1]), quad.upright(corners[2]));
		let to_frame = glam::Mat2::from_cols(across - origin, down - origin).inverse();
		let columns = |m: glam::Mat2| [m.x_axis.x, m.x_axis.y, m.y_axis.x, m.y_axis.y];
		quad.warp_base = columns(to_frame * moved * layers.base_warp);
		if layers.detail.is_some() {
			quad.warp_detail = columns(detail.0 * moved * layers.detail_warp);
		}
	}
	quad
}

/// Only rendering with a known projection changes how we reject offset billboards.
/// Otherwise keep the original eye-plane checks, including for tilted quads.
#[doc(hidden)]
pub fn depth_clipped(camera: &Camera, emitter: &ParticleEmitter, view: Option<&Mat4>, corners: &[Vec3; 4]) -> bool {
	if let Some(view) = view
		&& offset_billboard(emitter)
	{
		return offset_clipped(view, emitter.z_offset, corners);
	}
	let z_offset = emitter.z_offset;
	let forward = -Vec3::from(camera.world.matrix3.z_axis);
	let depths = corners.map(|corner| (corner - camera.eye).dot(forward));
	depths.iter().all(|&depth| depth <= 0.0) || depths.iter().all(|&depth| depth - z_offset <= 0.0)
}

/// Whether a quad's corners all lie beyond one side of the view's clip volume (left, right, bottom or
/// top; in clip space, so corners behind the eye count too), by a margin far past the GPU's own
/// rounding of the same projection: its triangles then cover no pixel, and drawing it changes
/// nothing. SV's views drew all of its 4,800 particles each, 2.6 MB of vertices a view.
fn off_view(view: &Mat4, corners: &[Vec3; 4]) -> bool {
	let clips = corners.map(|corner| *view * corner.extend(1.0));
	let beyond = |side: &dyn Fn(glam::Vec4) -> f32| clips.iter().all(|clip| side(*clip) > 1e-4 * (clip.x.abs() + clip.y.abs() + clip.w.abs()) + 1e-6);
	beyond(&|clip| clip.x - clip.w) || beyond(&|clip| -clip.x - clip.w) || beyond(&|clip| clip.y - clip.w) || beyond(&|clip| -clip.y - clip.w)
}

