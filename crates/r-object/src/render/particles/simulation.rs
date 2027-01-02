use std::collections::{HashMap, VecDeque};
use std::ops::Range;

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Quat, Vec3};
use crate::render::camera::Camera;
use crate::scene::particles::{BornWith, Launch, ParticleEmitter, color_at, cylinder_beyond, number_at, number_integral};
use crate::scene::playback::Birth;
use crate::scene::Scene;
use crate::render::particles::in_scene::perpendicular_up;
use super::in_scene;
use crate::render::in_base::distance_lod;
use in_scene::{DRAG_STEP, Flight, LONGEST_LIFE, NORMALS};
use in_scene::{AGE_EDGE, LIFE_EDGE};
pub use in_scene::PARTICLE_RADIANCE;
pub(super) use crate::scene::props::cut_to_255ths;
/// No emitter keeps more particles than this in a snapshot.
#[doc(hidden)]
pub const MAX_PARTICLES: usize = 4096;

/// The most particles a Roblox client draws in one view. An emitter that has no room left is left out whole ([`crowded_out`]), so one
/// with more particles out than this is never drawn, and all of what is left of it once enough of them are gone: 16,000 show and 16,001
/// don't, from one Emit or several (studio-automation inbox-emit, 2026-12-27, two takes).
#[doc(hidden)]
pub const MOST_OUT: usize = 16_000;

/// The `births` whose particles are still out.
fn still_out<'a>(emitter: &'a ParticleEmitter, births: &'a VecDeque<crate::scene::playback::Birth>) -> impl Iterator<Item = &'a crate::scene::playback::Birth> {
	births.iter().filter(|birth| {
		let (age, lived, with) = (emitter.age(birth), emitter.lived(birth), emitter.born_with(birth.at));
		// (a particle's lifetime is the first number its random stream gives: [`particle_with`])
		!in_scene::expired(age, lived, with.lifetime.0.max(with.lifetime.1).min(LONGEST_LIFE))
			&& !in_scene::expired(age, lived, Rng::new(emitter.seed, birth.stream).range(with.lifetime).min(LONGEST_LIFE))
	})
}

/// Whether more of the `births` than are drawn at all are out.
fn too_many_out(emitter: &ParticleEmitter, births: &VecDeque<crate::scene::playback::Birth>) -> bool {
	births.len() > MOST_OUT && still_out(emitter, births).nth(MOST_OUT).is_some()
}

/// How many particles of the emitter are out, its Rate's and its bursts': those of its `list`, and where that is cut at [`MAX_PARTICLES`]
/// all its births' that live yet, or as many as a steady emitter's Rate keeps alive.
fn out_now(emitter: &ParticleEmitter, list: &[Particle]) -> [usize; 2] {
	let rated = list.iter().filter(|particle| particle.rate).count();
	let listed = [rated, list.len() - rated];
	if list.len() < MAX_PARTICLES {
		return listed;
	}
	let Some(births) = &emitter.births else {
		let life = |seconds: f32| seconds.min(LONGEST_LIFE);
		let steady = emitter.rate * 0.5 * (life(emitter.lifetime.0) + life(emitter.lifetime.1));
		return [if rated > 0 { rated.max(steady as usize) } else { 0 }, listed[1]];
	};
	// (a burst's streams start at 2^40: [`simulate`])
	still_out(emitter, births).fold([0, 0], |[rated, sent], birth| if birth.stream < 1 << 40 { [rated + 1, sent] } else { [rated, sent + 1] })
}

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

fn sphere_mesh(partial: f32, direction: u32, half: Vec3) -> std::rc::Rc<SphereMesh> {
	let partial = partial.clamp(0.0, 1.0);
	let key = [partial.to_bits(), direction.min(5), half.x.to_bits(), half.y.to_bits(), half.z.to_bits()];
	SPHERE_MESHES.with(|cell| {
		let mut cache = cell.borrow_mut();
		if let Some((last_key, ref last_mesh)) = cache.0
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
		}
	})
}

/// Chance that a stationary Volume particle of a full Sphere crosses the eye plane. The centre
/// is `behind` studs behind the eye, and `look` is the view direction in the part's axes.
/// Each cell contributes half its area at its centroid and half at the mean of the edge samples
/// (`sphere_point` clamps u to 1 - v with probability v). Integrate the radius exactly there.
#[doc(hidden)]
pub fn sphere_front_share(half: Vec3, look: Vec3, behind: f32) -> f64 {
	let mesh = sphere_mesh(1.0, 1, half);
	let (mut previous, mut sum) = (0.0, 0.0);
	let share = |d: f32| if d > behind { f64::from(1.0 - behind / d).cbrt() } else { 0.0 };
	for (i, &area) in mesh.running.iter().enumerate() {
		let [a, b, c] = SphereMesh::triangle(&mesh.vertices, i / SPHERE_STEPS, i % SPHERE_STEPS);
		let middle = look.dot((a + b + c) / 3.0);
		let edge = look.dot((b + 2.0 * c) / 3.0);
		sum += f64::from(area - previous) * 0.5 * (share(middle) + share(edge));
		previous = area;
	}
	if previous > 0.0 { (sum / f64::from(previous)).clamp(0.0, 1.0) } else { 0.0 }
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
	let mesh = sphere_mesh(partial, direction, half);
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
/// [`in_scene::expired`]'s edge of the Lifetime counts as on it (`fixtures/playback-timing.luau` "alive"; r-object drew the
/// whole-frame ones a frame longer where f32 frame times came out at or under the Lifetime). Frozen, the
/// freezing frame's step counts for dying, not ageing, and a spawning clock exactly at the Lifetime keeps
/// the particle: sheets of 3 and 6 frames' Lifetime frozen 3 and 6 frames after their emission still
/// draw, 2 and 5 frames old ("edges"; r-object dropped the 3-frame one, its lived time a hair over 0.05 s).
#[doc(hidden)]
#[allow(clippy::too_many_arguments)]
pub fn particle(emitter: &ParticleEmitter, frame: &glam::Affine3A, size: Vec3, inherited: Vec3, age: f32, lived: f32, index: u64, rng: &mut Rng) -> Option<Particle> {
	let sim = EmitterSim::new(emitter, false);
	particle_with(emitter, &sim, SpawnSample { frame, size, inherited, spin: Vec3::ZERO, age, lived, index, with: emitter.born_with(f32::MAX), flight: None }, rng)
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
/// frame, a plain particle carries none of them and its own draws are as they were.
#[doc(hidden)]
pub fn particle_layers(emitter: &ParticleEmitter, layers: &crate::scene::particles::Layers, particle: &Particle, loaded: LayersLoaded) -> ParticleLayers {
	let lifetime = particle.lifetime;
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

/// A ParticleEmitter's particle keeps its Color in whole 255ths as its opacity: in a sweep of grey by tenths of a 255th, stacks of
/// 30 faint squares brighten at 129.0 and at 61.0 exactly, where 128.5 and 60.9 would do for a colour kept as it is (studio-automation
/// beamedge, two takes).
fn whole_255ths_of(emitter: &ParticleEmitter, color: Vec3) -> Vec3 {
	if emitter.mount.is_some() {
		return color;
	}
	Vec3::from(color.to_array().map(cut_to_255ths))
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

/// Under this Drag, either way from 0, a particle's motion is worked out in double precision ([`Flight::under`]): in single
/// precision its terms grow as 1 / Drag² and nothing is left of their difference, hundreds of studs off at a Drag of 0.0001. From
/// here up, and down from -0.1, they keep it to a 15,000th of the way a particle goes in its longest life. Particles sent out at
/// 40 to 200 studs a second against an Acceleration that brings them back lie in Studio 0.751 within 0.08 studs of the exact law
/// from Drag 0.000001 to 0.03 (`particles_under_a_slight_drag_lie_as_studio_has_them`).
const SLIGHT_DRAG: f32 = 0.1;

/// An emitter's particles in the snapshot, oldest first: a playback's (each where and when it was
/// emitted), or its steady state (one particle every 1 / Rate seconds of particle time, at a phase
/// from its seed) and the calibration bursts.
/// Emitter-constant simulation state hoisted out of per-particle loops while keeping bit-identical `f32` results.
#[doc(hidden)]
pub struct EmitterSim {
	k: f32,
	has_drag: bool,
	/// Its Drag, where that is a slight one ([`SLIGHT_DRAG`])
	slight: Option<f32>,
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
		let slight = (has_drag && emitter.mount.is_none() && emitter.drag.abs() < SLIGHT_DRAG).then_some(emitter.drag);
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
		Self { k, has_drag, slight, steps, terminal_world, size_lut, squash_lut, transparency_lut, color_lut }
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
		if let Some(drag) = self.slight {
			return Flight::under(acceleration, drag, f64::from(age)).in_wind(wind).of(start, velocity);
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
		if let Some(drag) = self.slight {
			return Flight::under(acceleration, drag, f64::from(age)).in_wind(wind).of(start, velocity);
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
#[doc(hidden)]
pub fn inherited(emitter: &ParticleEmitter, birth: &crate::scene::playback::Birth) -> Vec3 {
	share_of(emitter, birth, birth.velocity)
}

/// The turning a particle takes over from its part: it goes as fast as the part does where it is born ([`taken_over`]).
#[doc(hidden)]
pub fn inherited_spin(emitter: &ParticleEmitter, birth: &crate::scene::playback::Birth) -> Vec3 {
	share_of(emitter, birth, birth.spin)
}

fn share_of(emitter: &ParticleEmitter, birth: &crate::scene::playback::Birth, of: Vec3) -> Vec3 {
	let share = emitter.born_with(birth.at).launch.velocity_inheritance;
	let locked = || emitter.flight(birth.at).map_or(emitter.locked_to_part, |flight| flight.locked);
	if share == 0.0 || locked() { Vec3::ZERO } else { of * share }
}

/// What a particle born `away` from its part's centre takes over.
fn taken_over(inherited: Vec3, spin: Vec3, away: Vec3) -> Vec3 {
	if spin == Vec3::ZERO { inherited } else { inherited + spin.cross(away) }
}

/// Birth-time invariant draws and transforms for one living particle (`Birth`), eliminating
/// per-frame `Rng`, `spawn`, `spread`, `flipbook` birth draws, and `birth.cframe.inverse()`.
struct CachedBirth {
	stream: u64,
	index: u64,
	/// Its frame: once a Rate that came late is counted, the same number can be of another one, with another Speed or Lifetime.
	at: f32,
	cframe: glam::Affine3A,
	inherited: Vec3,
	inherited_spin: Vec3,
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
		let init_vel = Vec3::from(rotation * glam::Vec3A::from(direction)).normalize_or_zero() * speed
			+ taken_over(inherited(emitter, birth), inherited_spin(emitter, birth), start - Vec3::from(birth.cframe.translation));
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
			at: birth.at,
			cframe: birth.cframe,
			inherited: inherited(emitter, birth),
			inherited_spin: inherited_spin(emitter, birth),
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
			&& self.at.to_bits() == birth.at.to_bits()
			&& affine_bits_eq_p(self.cframe, birth.cframe)
			&& vec3_bits_eq_p(self.size, birth.size)
			&& vec3_bits_eq_p(self.inherited, inherited(emitter, birth))
			&& vec3_bits_eq_p(self.inherited_spin, inherited_spin(emitter, birth))
	}

	#[inline]
	fn eval(&self, emitter: &ParticleEmitter, sim: &EmitterSim, age: f32, lived: f32, flight: Option<&Flight>) -> Option<Particle> {
		let lifetime = self.lifetime;
		if in_scene::expired(age, lived, lifetime) {
			return None;
		}
		let (position, velocity) = match flight {
			Some(flight) => flight.of(self.start, self.init_vel),
			None => sim.motion_with_terminal(self.start, self.init_vel, self.acceleration, self.terminal, emitter.wind, age),
		};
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
			lifetime,
			size: (match emitter.size_seconds {
				Some(span) => number_at(&emitter.size_keys, (age / span).clamp(0.0, 1.0), &[]),
				None => sample_seq(&emitter.size_keys, &sim.size_lut, 0.0, f32::INFINITY, self.size_share),
			} + self.size_add)
			.max(0.0),
			squash: sample_seq(&emitter.squash, &sim.squash_lut, f32::NEG_INFINITY, f32::INFINITY, self.squash_share),
			rotation: spin,
			color: whole_255ths_of(emitter, color),
			opacity: whole_255ths(emitter, 1.0 - sample_seq(&emitter.transparency, &sim.transparency_lut, 0.0, 1.0, self.transparency_share).clamp(0.0, 1.0)),
			frames,
			rate: self.stream < Birth::BURST_STREAM,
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
		if births.is_empty() || too_many_out(emitter, births) {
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
			let cached: &CachedBirth = if birth.stream < Birth::BURST_STREAM {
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
			let flight = emitter.flight(birth.at);
			let Some(mut particle) = cached.eval(emitter, sim, emitter.age(birth), emitter.lived(birth), flight) else {
				continue;
			};
			if flight.is_none() && emitter.locked_to_part {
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
}

#[doc(hidden)]
pub struct Simulated {
	pub particles: Vec<Vec<Particle>>,
	pub pre: Vec<Vec<PrecomputedParticle>>,
	pub summaries: Vec<EmitterSummary>,
	pub drawn_count: usize,
}

impl LiveParticleSimCache {
	/// Fused parallel simulation + camera-independent trig/fade/summary precomputation across all
	/// emitters, preserving exact emitter ordering and bit-identical results to `prepare_particles`.
	#[doc(hidden)]
	pub fn prepare_filtered(
		&mut self,
		emitters: &[ParticleEmitter],
		should_simulate: impl Fn(usize, &ParticleEmitter) -> bool + Sync,
	) -> Simulated {
		self.align(emitters);
		let run_one = |(idx, (slot, emitter)): (usize, (&mut CachedEmitterSlot, &ParticleEmitter))| {
			let list = if should_simulate(idx, emitter) {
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
		Simulated { particles, pre, summaries, drawn_count }
	}
}


struct SpawnSample<'a> {
	frame: &'a glam::Affine3A,
	size: Vec3,
	inherited: Vec3,
	spin: Vec3,
	age: f32,
	lived: f32,
	index: u64,
	with: BornWith,
	flight: Option<&'a Flight>,
}

/// An emitter's Acceleration in the world for a particle born at `frame`: along the emitter's own axes there when it is LockedToPart (client
/// 0.751: notes/render.md "Particles"), else as it is.
fn pull(emitter: &ParticleEmitter, frame: &glam::Affine3A) -> Vec3 {
	if emitter.locked_to_part { frame.transform_vector3(emitter.acceleration) } else { emitter.acceleration }
}

fn particle_with(emitter: &ParticleEmitter, sim: &EmitterSim, sample: SpawnSample<'_>, rng: &mut Rng) -> Option<Particle> {
	particle_at(emitter, sim, sample, rng, None)
}

fn particle_at(emitter: &ParticleEmitter, sim: &EmitterSim, sample: SpawnSample<'_>, rng: &mut Rng, site: Option<Vec3>) -> Option<Particle> {
	let SpawnSample { frame, size, inherited, spin: turning, age, lived, index, with, flight } = sample;
	let lifetime = rng.range(with.lifetime).min(LONGEST_LIFE);
	if in_scene::expired(age, lived, lifetime) {
		return None;
	}
	let speed = rng.range(with.speed);
	let (local, direction) = spawn(emitter, &with.launch, size, rng);
	let local = site.unwrap_or(local);
	let direction = spread(direction, with.launch.spread_angle, rng);
	let rotation = frame.matrix3;
	let start = Vec3::from(frame.translation) + Vec3::from(rotation * glam::Vec3A::from(local));
	let velocity = Vec3::from(rotation * glam::Vec3A::from(direction)).normalize_or_zero() * speed + taken_over(inherited, turning, start - Vec3::from(frame.translation));
	let (position, velocity) = match flight {
		Some(flight) => flight.of(start, velocity),
		None => sim.motion(start, velocity, pull(emitter, frame), emitter.wind, age, emitter.locked_to_part),
	};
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
		lifetime,
		size: (match emitter.size_seconds {
			Some(span) => number_at(&emitter.size_keys, (age / span).clamp(0.0, 1.0), &[]),
			None => sample_seq(&emitter.size_keys, &sim.size_lut, 0.0, f32::INFINITY, size_share),
		} + with.size_add)
		.max(0.0),
		squash: sample_seq(&emitter.squash, &sim.squash_lut, f32::NEG_INFINITY, f32::INFINITY, squash_share),
		rotation: spin,
		color: whole_255ths_of(emitter, color),
		opacity: whole_255ths(emitter, 1.0 - sample_seq(&emitter.transparency, &sim.transparency_lut, 0.0, 1.0, transparency_share).clamp(0.0, 1.0)),
		frames,
		rate: false,
		stream: 0,
	})
}

// A phase for a fractional count and a shift for the three coordinates of a box.
fn count_sample(seed: u64, stream: u64) -> (f32, Vec3) {
	let mut rng = Rng::new(seed, stream);
	(rng.unit(), Vec3::new(rng.unit(), rng.unit(), rng.unit()))
}

fn box_site(shift: Vec3, index: u64, size: Vec3) -> Vec3 {
	// The first three inverse powers of the positive root of x^4 = x + 1.
	let p = shift + Vec3::new(0.819_172_5, 0.671_043_63, 0.549_700_5) * index as f32;
	(p - p.floor() - Vec3::splat(0.5)) * size
}

/// Expected survivors in front of the camera and the two terms in their variance.
/// First draw a lifetime, then a point and direction for a particle that survives.
#[derive(Default)]
#[doc(hidden)]
pub struct FrontPopulation {
	pub mean: f64,
	pub by_life: f64,
	pub by_position: f64,
	pub clipped_volume: bool,
}

impl FrontPopulation {
	pub fn add(&mut self, count: f64, alive: f64, front: f64) {
		self.mean += count * alive * front;
		self.by_life += count * front * front * alive * (1.0 - alive);
		self.by_position += count * alive * front * (1.0 - front);
	}
}

/// Fraction of an axis-aligned box ahead of a plane. Its projected position is a
/// sum of up to three uniform coordinates. Integrate the triangular density of
/// the two longest across the shortest. Work on the nearer half by symmetry.
#[doc(hidden)]
pub fn box_front(depth: f64, widths: [f64; 3]) -> f64 {
	let [a, b, c] = widths;
	let half = (a + b + c) * 0.5;
	if depth <= -half {
		return 0.0;
	}
	if depth >= half {
		return 1.0;
	}
	let x = half - depth.abs();
	let share = if b <= a * 1e-8 {
		x / a
	} else if x >= b + c {
		// The long flat middle is linear. Avoid subtracting nearly equal cubes.
		(x - (b + c) * 0.5) / a
	} else if c <= a * 1e-8 {
		(x * x - (x - b).max(0.0).powi(2) - (x - a).max(0.0).powi(2)) / (2.0 * a * b)
	} else {
		let integral = |x: f64| x.max(0.0).powi(3) - (x - a).max(0.0).powi(3) - (x - b).max(0.0).powi(3);
		(integral(x) - integral(x - c)) / (6.0 * a * b * c)
	};
	if depth > 0.0 { 1.0 - share } else { share }
}

/// Over a full sphere the component of a unit direction on any axis is uniform
/// on [-1, 1]. Average over it and the launch speed with Gauss-Legendre quadrature.
#[doc(hidden)]
pub fn spread_front(depth: f64, widths: [f64; 3], least: f64, most: f64) -> f64 {
	if most == 0.0 {
		return box_front(depth, widths);
	}
	if widths[0] == 0.0 {
		if depth == 0.0 {
			return 0.5;
		}
		let d = depth.abs();
		let low = least.max(d);
		let share = if d >= most { 1.0 } else if most == least { d / most } else { (low - least + d * (most / low).ln()) / (most - least) };
		return 0.5 + 0.5 * share.copysign(depth);
	}
	const SPEED: [(f64, f64); 2] = [(0.339_981_043_584_856_3, 0.652_145_154_862_546_1), (0.861_136_311_594_052_6, 0.347_854_845_137_453_9)];
	const AXIS: [(f64, f64); 4] = [
		(0.183_434_642_495_649_8, 0.362_683_783_378_362),
		(0.525_532_409_916_329, 0.313_706_645_877_887_3),
		(0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
		(0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
	];
	let mut sum = 0.0;
	for (s, weight) in SPEED {
		for sign in [-1.0, 1.0] {
			let travel = 0.5 * (least + most + sign * s * (most - least));
			for (u, w) in AXIS {
				let d = u * travel;
				sum += 0.25 * weight * w * (box_front(depth - d, widths) + box_front(depth + d, widths));
			}
		}
	}
	sum.clamp(0.0, 1.0)
}

/// Recorded boxes and point sources without inherited motion. A launch that cannot
/// cross the eye plane needs no angular integration. Decline any other partial spread.
#[doc(hidden)]
pub fn front_population(e: &ParticleEmitter, eye: Vec3, look: Vec3) -> Option<FrontPopulation> {
	let births = e.births.as_ref()?;
	if births.is_empty() || births.len() > MAX_PARTICLES || e.mount.is_some() || e.follow.is_some()
		|| e.acceleration != Vec3::ZERO || e.wind != Vec3::ZERO || e.drag < 0.0 || e.time_scale != 1.0
	{
		return None;
	}
	let sim = EmitterSim::new(e, false);
	let mut total = FrontPopulation::default();
	let mut start = 0;
	while let Some(birth) = births.get(start) {
		// All particles of an Emit at one pose share the integral.
		let mut end_index = start + 1;
		while births.get(end_index).is_some_and(|b| b.at == birth.at && b.born == birth.born && b.spawned == birth.spawned
			&& b.size == birth.size && b.cframe == birth.cframe && b.follow.is_none())
		{
			end_index += 1;
		}
		let count = (end_index - start) as f64;
		start = end_index;
		let with = e.born_with(birth.at);
		let launch = &with.launch;
		let (low, high) = with.lifetime;
		let (slow, fast) = with.speed;
		if launch.shape != 0 || launch.shape_style != 0 || launch.velocity_inheritance != 0.0 || birth.follow.is_some()
			|| low < 0.0 || high < low || high > LONGEST_LIFE || slow < 0.0 || fast < slow
		{
			return None;
		}
		let age = e.age(birth);
		let end = (age + AGE_EDGE).max(e.lived(birth) - LIFE_EDGE);
		if high <= end {
			continue;
		}
		let alive = if end <= low { 1.0 } else { f64::from((high - end) / (high - low)) };
		let frame = if e.locked_to_part { &e.cframe } else { &birth.cframe };
		let depth = f64::from((Vec3::from(frame.translation) - eye).dot(look));
		let axis = Vec3::from(frame.matrix3.transpose() * glam::Vec3A::from(look));
		let mut widths = (axis * birth.size).abs().to_array().map(f64::from);
		widths.sort_unstable_by(|a, b| b.total_cmp(a));
		let travel = sim.motion(Vec3::ZERO, Vec3::X, Vec3::ZERO, Vec3::ZERO, age, e.locked_to_part).0.x;
		let most = f64::from(travel * fast);
		let reach = 0.5 * widths.iter().sum::<f64>() + most;
		if !reach.is_finite() || !depth.is_finite() {
			return None;
		}
		if depth.abs() >= reach {
			total.add(count, alive, if depth > 0.0 { 1.0 } else { 0.0 });
			continue;
		}
		let spread = launch.spread_angle.abs();
		if spread.x < 90.0 || spread.y < 180.0 || spread.y % 180.0 != 0.0 {
			return None;
		}
		total.clipped_volume |= widths[0] > 0.0;
		total.add(count, alive, spread_front(depth, widths, f64::from(travel * slow), most));
	}
	Some(total)
}

/// A recording keeps its births. A still view samples a steady state for points and box volumes.
#[doc(hidden)]
pub fn for_cost(emitter: &ParticleEmitter) -> Vec<Particle> {
	if emitter.births.is_some() {
		return simulate_with(emitter, emitter.mount.is_none());
	}
	let (low, high) = emitter.lifetime;
	if !emitter.bursts.is_empty() || emitter.mount.is_some() || emitter.born_with.is_some()
		|| !emitter.enabled || emitter.rate <= 0.0 || emitter.time_scale <= 0.0 || low < 0.0 || high < low || !high.is_finite()
		|| (!emitter.attachment && (emitter.shape != 0 || emitter.shape_style != 0))
	{
		return simulate(emitter);
	}

	// At age a the density is Rate times the chance of living past a: level through the
	// shortest Lifetime, then falling linearly to zero. Integrate only as far as the life cap.
	let end = high.min(LONGEST_LIFE);
	let ramp = (end - low).max(0.0);
	let mean = if ramp > 0.0 { end - 0.5 * ramp * ramp / (high - low) } else { end };
	let stock = mean * emitter.rate;
	if stock < 0.5 {
		return Vec::new();
	}
	let (phase, offset) = count_sample(emitter.seed, 0);
	let shift = if !emitter.attachment && emitter.rate * low.min(end) >= 16.0 {
		// Two sites per octant on average before spreading them across the box.
		Some(offset)
	} else {
		None
	};
	let sim = EmitterSim::new(emitter, true);
	let mut particles = Vec::new();
	for index in 0..MAX_PARTICLES {
		// Below one particle use the nearer whole count. Otherwise retain the emitter's phase
		// so fractional counts need not all round in the same direction.
		let u = if stock < 1.0 && index == 0 { mean * 0.5 } else { (index as f32 + phase) / emitter.rate };
		if u >= mean {
			break;
		}
		let mut with = emitter.born_with(f32::MAX);
		let age = if u <= low {
			u
		} else {
			// Invert the area under the ramp, then draw Lifetime conditional on survival.
			let past = u - low;
			let age = low + 2.0 * past / (1.0 + (1.0 - 2.0 * past / (high - low)).max(0.0).sqrt());
			with.lifetime.0 = (age + AGE_EDGE).min(high);
			age
		};
		let stream = index as u64 + 1;
		let site = shift.map(|shift| box_site(shift, stream, emitter.size));
		let sample = SpawnSample { frame: &emitter.cframe, size: emitter.size, inherited: Vec3::ZERO, spin: Vec3::ZERO, age, lived: age, index: index as u64, with, flight: None };
		if let Some(particle) = particle_at(emitter, &sim, sample, &mut Rng::new(emitter.seed, stream), site) {
			particles.push(Particle { rate: true, stream, ..particle });
		}
	}
	particles.reverse();
	particles
}

/// The particles of a recorded emitter's Rate for cost: as many live as do on average, to the nearest one, where one draw of their
/// Lifetimes would be off by a tenth of 30 as often as not, and a client's own draws are no nearer to it than to the average.
/// Each birth adds its chance to be alive still, and one is kept as the sum passes each half. A kept one's Lifetime is drawn from
/// what is left of the range past its age.
#[derive(Default)]
struct CostStream {
	stock: f64,
}

impl CostStream {
	fn keeps(&mut self, age: f32, with: &mut BornWith) -> bool {
		let (low, high) = with.lifetime;
		if !(high > low && low.is_finite() && high.is_finite()) {
			// (one Lifetime for all: the death test decides)
			return true;
		}
		let before = (self.stock + 0.5).floor();
		self.stock += f64::from(((high - age) / (high - low)).clamp(0.0, 1.0));
		let kept = (self.stock + 0.5).floor() > before;
		if kept {
			with.lifetime.0 = low.max(age + AGE_EDGE).min(high);
		}
		kept
	}
}

/// A recording keeps every birth on its own frame. For cost, spread simultaneous burst
/// particles over their Lifetime range. Only one stratum can straddle the death test, so
/// the population before clipping is within one of its mean. Keep each particle in its
/// stratum and at its own site as the clock advances. Pictures keep their draws.
#[derive(Default)]
struct CostBurst {
	slots: Range<usize>,
	shift: Vec3,
}

impl CostBurst {
	fn sample(&mut self, seed: u64, births: &crate::scene::playback::Births, i: usize, with: &mut BornWith) -> Option<Vec3> {
		let birth = &births[i];
		if i >= self.slots.end {
			self.slots = i..i + 1;
			while births.get(self.slots.end).is_some_and(|next| next.at == birth.at && next.stream >= Birth::BURST_STREAM) {
				self.slots.end += 1;
			}
			if self.slots.len() >= 16 {
				self.shift = count_sample(seed, birth.index).1;
			}
		}
		let count = self.slots.len();
		let rank = i - self.slots.start;
		let (low, high) = with.lifetime;
		if count > 1 && high > low && low.is_finite() && high.is_finite() {
			let step = (high - low) / count as f32;
			with.lifetime = (low + rank as f32 * step, low + (rank + 1) as f32 * step);
		}
		// Two sites per octant on average. A point or a surface keeps its usual launch.
		if count >= 16 && birth.size != Vec3::ZERO && with.launch.shape == 0 && with.launch.shape_style == 0 {
			Some(box_site(self.shift, (rank + 1) as u64, birth.size))
		} else {
			None
		}
	}
}

pub fn simulate(emitter: &ParticleEmitter) -> Vec<Particle> {
	simulate_with(emitter, false)
}

/// `for_cost`: the population of a recorded emitter is about its mean ([`CostStream`], [`CostBurst`]), not one draw of it.
fn simulate_with(emitter: &ParticleEmitter, for_cost: bool) -> Vec<Particle> {
	let mut particles = Vec::new();
	if let Some(births) = &emitter.births {
		if births.is_empty() || too_many_out(emitter, births) {
			return particles;
		}
		let sim = EmitterSim::new(emitter, births.len() >= 4);
		particles.reserve(births.len().min(MAX_PARTICLES));
		let (mut burst, mut stream) = (CostBurst::default(), CostStream::default());
		for (i, birth) in births.iter().enumerate() {
			let mut rng = Rng::new(emitter.seed, birth.stream);
			let mut with = emitter.born_with(birth.at);
			let site = if !for_cost {
				None
			} else if birth.stream >= Birth::BURST_STREAM {
				burst.sample(emitter.seed, births, i, &mut with)
			} else if stream.keeps(emitter.age(birth).max(emitter.lived(birth)), &mut with) {
				None
			} else {
				continue;
			};
			let flight = emitter.flight(birth.at);
			// a part moved by its CFrame lends its particles no velocity, whatever VelocityInheritance
			// (particle-moving inherit: the same still line as without it)
			let Some(mut particle) = particle_at(
				emitter,
				&sim,
				SpawnSample { frame: &birth.cframe, size: birth.size, inherited: inherited(emitter, birth), spin: inherited_spin(emitter, birth), age: emitter.age(birth), lived: emitter.lived(birth), index: birth.index, with, flight },
				&mut rng,
				site,
			) else {
				continue;
			};
			// a burst's streams start at 2^40 (scene::playback), Rate's count up from 1
			particle.rate = birth.stream < Birth::BURST_STREAM;
			particle.stream = birth.stream;
			// LockedToPart: the particles move with the emitter since their emission (not as physics moves it)
			if flight.is_none() && emitter.locked_to_part {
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
			let stream = Birth::BURST_STREAM + ((burst as u64) << 20) + index as u64;
			let mut rng = Rng::new(emitter.seed, stream);
			if let Some(particle) = particle_with(
				emitter,
				&sim,
				SpawnSample { frame: &emitter.cframe, size: emitter.size, inherited: Vec3::ZERO, spin: Vec3::ZERO, age, lived: age, index: first_index[burst] + index as u64, with: emitter.born_with(f32::MAX), flight: None },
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
				SpawnSample { frame: &emitter.cframe, size: emitter.size, inherited: Vec3::ZERO, spin: Vec3::ZERO, age, lived: age, index, with: emitter.born_with(f32::MAX), flight: None },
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
#[doc(hidden)]
pub fn precompute_emitter(emitter: &ParticleEmitter, list: &[Particle]) -> (Vec<PrecomputedParticle>, EmitterSummary, usize) {
	if list.is_empty() {
		return (
			Vec::new(),
			EmitterSummary {
				pos_bounds: None,
				corner_reach: 0.0,
				max_size: 0.0,
				reach: emitter.reach([]),
				has_non_rate: false,
				out: [0, 0],
			},
			0,
		);
	}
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
		pos_min = pos_min.min(p.position);
		pos_max = pos_max.max(p.position);
		max_size = max_size.max(sz);
		let stretch = squash_stretch(p.squash);
		// (a FacingCameraWorldUp quad's axes can lie on one another: a corner is then as far off as both together)
		let corner = if emitter.orientation == 1 { 2.0 } else { std::f32::consts::SQRT_2 };
		corner_reach = corner_reach.max(sz * stretch.max(1.0 / stretch) * corner);
		has_non_rate |= !p.rate;
		let pre_p = if p.opacity <= 0.0 || p.size <= 0.0 {
			PrecomputedParticle {
				vel_norm: Vec3::ZERO,
				sin_r: 0.0,
				cos_r: 1.0,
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
				stretch,
				vel_ok,
			}
		};
		emitter_pre.push(pre_p);
	}
	(
		emitter_pre,
		EmitterSummary {
			pos_bounds: Some((pos_min, pos_max)),
			corner_reach,
			max_size,
			reach: emitter.reach([pos_min, pos_max]),
			has_non_rate,
			out: out_now(emitter, list),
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
	let offset = follow.offset(camera.stand(), -Vec3::from(camera.world.matrix3.z_axis));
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
		// (a FacingCameraWorldUp quad with a ZOffset can show from before the near plane on: [`world_up_covers`])
		return Some(min_depth.max(if emitter.orientation == 1 && emitter.z_offset != 0.0 { 0.0 } else { camera.near }));
	}
	if emitter.z_offset == 0.0 {
		return (max_depth >= camera.near).then_some(min_depth.max(camera.near));
	}
	(max_depth > 0.0).then_some(min_depth.max(0.0))
}

/// The most of the view one particle of an emitter can cover (1: all of it) where the nearest is `near` ahead ([`coverage_depth`]).
#[doc(hidden)]
pub fn covers_at_most(emitter: &ParticleEmitter, summary: &EmitterSummary, camera: &Camera, aspect: f32, near: f32) -> f32 {
	let (tan, aspect) = ((camera.fov.to_radians() * 0.5).tan(), aspect.max(1e-3));
	// A FacingCameraWorldUp quad lies back from a camera that looks up or down: some of it is nearer than its middle, and seen from
	// aside, at the view's corners at most, it shows more of itself by as much as those are farther off than what is straight ahead.
	// (and by the shader's rounding its corners can lie nearer than its middle is from the eye)
	let (near, more) = if emitter.orientation == 1 {
		let forward = Vec3::from(camera.world.matrix3.z_axis).abs();
		let rounding = 8.0 * f32::EPSILON * forward.dot(camera.eye.abs());
		(near - forward.y * summary.corner_reach - rounding, (1.0 + tan * tan * (1.0 + aspect * aspect)).sqrt())
	} else {
		(near, 1.0)
	};
	// A box crossing the eye can contain a visible square arbitrarily close to it.
	if near <= 0.0 {
		return 1.0;
	}
	let height = near * tan;
	let ratio = summary.max_size / height;
	(ratio * ratio * more / aspect).min(1.0)
}

/// Both builders and the budget must project exactly the same four rounded positions.
/// The quad reaches one Size to each side of its middle, so its corners lie √2 Size away (those of a leaning FacingCameraWorldUp one up to
/// 2), and there Lighting's fog takes it (particle.wgsl).
/// That is all that fades a huge particle: FogEnd is 100,000 studs at most, so one of a Size over 70,711 shows nothing
/// (documented_tests `a_huge_particle_fades_by_the_fog_at_its_corners_alone`).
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

/// The corners of a FacingCameraWorldUp particle's quad with its middle at `center`: along the camera's right and the world's up, so that it
/// leans to a rolled camera and lies back from one that looks up or down.
fn world_up_corners(particle: &Particle, center: Vec3, camera: &Camera, spin_texture: bool) -> [Vec3; 4] {
	let axes = (Vec3::from(camera.world.matrix3.x_axis), Vec3::Y);
	quad_corners(center, axes, particle.size, squash_stretch(particle.squash), particle.rotation.to_radians().sin_cos(), spin_texture).0
}

/// A place in clip space as the shader works it out (common.wgsl `clip_position`), each product and its sum rounded once (in 64 bits a
/// product is exact): in separate steps a corner can come out on the other side of the near plane.
fn clip_position(view: &Mat4, at: Vec3) -> glam::Vec4 {
	let step = |column: glam::Vec4, by: f32, sum: glam::Vec4| (column.as_dvec4() * f64::from(by) + sum.as_dvec4()).as_vec4();
	step(view.z_axis, at.z, step(view.y_axis, at.y, view.x_axis * at.x)) + view.w_axis
}

/// How much of the view (1: all of it) a FacingCameraWorldUp particle's quad covers with its middle at `center`: nothing where [`quads_at`]
/// leaves it out, and of the others what the card's clipping leaves, at the depth the emitter's ZOffset gives each corner (particle.wgsl
/// `particle_vertex`).
fn world_up_covers(emitter: &ParticleEmitter, particle: &Particle, center: Vec3, camera: &Camera, view: &Mat4, clipping: &mut (Vec<glam::DVec4>, Vec<glam::DVec4>)) -> f32 {
	if camera.depth(center) <= 0.0 {
		return 0.0;
	}
	let corners = world_up_corners(particle, center, camera, emitter.spin_texture);
	if off_view(view, &corners) || depth_clipped(camera, emitter, Some(view), &corners) {
		return 0.0;
	}
	let share = camera.far_share();
	let [top_left, top_right, bottom_left, bottom_right] = corners.map(|corner| {
		let mut clip = clip_position(view, corner);
		if emitter.z_offset != 0.0 {
			let moved = clip.w - emitter.z_offset;
			clip.z = clip.w * (camera.near / if moved.abs() < 1e-6 { -1e-6 } else { moved } - share) / (1.0 - share);
		}
		// (a card draws a square however near to the eye it is. 64 bits cut it right down to about 1e-12 of its Size: nearer than that it
		// counts as that near, where nearly every one covers the same)
		let (clip, least) = (clip.as_dvec4(), f64::from(particle.size) * 1e-12);
		if clip.w > 0.0 && clip.w < least { glam::DVec4::new(clip.x, clip.y, clip.z / clip.w * least, least) } else { clip }
	});
	shaded_part([top_left, bottom_left, bottom_right], clipping) + shaded_part([top_left, bottom_right, top_right], clipping)
}

/// Whether any of a FacingCameraWorldUp emitter's `particles` shows in the view, over more than a millionth of it (8 pixels of 3840 x
/// 2160): with `rate` of what its Rate emits, `follow_off` from where they are.
#[doc(hidden)]
pub fn world_up_shows(emitter: &ParticleEmitter, particles: &[Particle], camera: &Camera, view: &Mat4, rate: f32, follow_off: Vec3) -> bool {
	let mut clipping = (Vec::new(), Vec::new());
	particles.iter().any(|particle| {
		particle.size > 0.0
			&& particle.opacity > 0.0
			&& world_up_covers(emitter, particle, particle.position + follow_off, camera, view, &mut clipping) > 1e-6
			&& (!particle.rate || rate >= 1.0 || thinned(rate, draw(emitter, RATE_SEED, particle)) > 0.0)
	})
}

/// particle_vertex produces the depth of w - ZOffset along the view, near / (w - ZOffset) less what the
/// far plane takes off it, substituting a negative divisor around zero. Reject only beyond a shared homogeneous plane. Opposite signs of the
/// divisor can leave a visible strip between corners which individually all fail.
#[doc(hidden)]
pub fn offset_clipped(view: &Mat4, z_offset: f32, corners: &[Vec3; 4]) -> bool {
	let (depth, row) = (view.row(2), view.row(3));
	// The depth row is near * W without a far plane. With one (Camera::projection) it is less a share of the w row, and
	// what is left after that share, over 1 more than it, is near.
	let along = row.truncate().length_squared();
	let share = if along > 0.0 { -depth.truncate().dot(row.truncate()) / along } else { 0.0 };
	let rest = depth + row * share;
	let near = rest.w / (1.0 + share);
	let rounding = 8.0 * f32::EPSILON * (depth.abs() + (row * share).abs());
	// Keep exceptional ranges. Within these bounds the product and division stay normal,
	// and flushing subnormal inputs to zero is negligible compared with the margin.
	if !rest.truncate().abs().cmple(rounding.truncate()).all() || !(1e-6..=1e12).contains(&near) || row.abs().max_element() > 1e12 {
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
/// the view showed a fraction of that), less what the far Rate thins. A FacingCameraWorldUp quad, which can lean and lie back, counts
/// the part of the view its two triangles cover once clipped ([`world_up_covers`]).
/// The emitter makes `rate` of what its Rate emits (a graphics quality level's share,
/// crate::quality::Quality::particle_share). Its particles stand `follow_off` from where they are, following the camera
/// (moved here rather than in a copy of an entire burst).
#[doc(hidden)]
pub fn coverage_at(emitter: &ParticleEmitter, particles: &[Particle], camera: &Camera, aspect: f32, rate: f32, follow_off: Vec3) -> f32 {
	let world_up = emitter.orientation == 1;
	let view = (world_up || offset_billboard(emitter)).then(|| camera.view_projection(aspect));
	let mut clipping = (Vec::new(), Vec::new());
	let m = camera.world.matrix3;
	let (right, up, forward) = (Vec3::from(m.x_axis), Vec3::from(m.y_axis), -Vec3::from(m.z_axis));
	let tan = (camera.fov.to_radians() * 0.5).tan();
	let aspect = aspect.max(1e-3);
	let rate_share = distance_lod(camera.distance(Vec3::from(emitter.cframe.translation) + follow_off)) * rate;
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
			if let Some(view) = view.as_ref().filter(|_| world_up) {
				return drawn * world_up_covers(emitter, particle, center, camera, view, &mut clipping);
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
	let mut clipping = (Vec::with_capacity(9), Vec::with_capacity(9));
	// (clipped right before the eye, whatever the near plane)
	triangles.map(|triangle| shaded_part(triangle.map(|corner| (*view * corner.extend(1.0)).with_z(1e-4).as_dvec4()), &mut clipping)).sum()
}

/// Where a clipped corner lands on the view, -1..1 both ways: right before the eye rounding can have left it outside.
fn on_view(corner: glam::DVec4) -> glam::DVec2 {
	(glam::DVec2::new(corner.x, corner.y) / corner.w).clamp(glam::DVec2::NEG_ONE, glam::DVec2::ONE)
}

/// The part of the view (1: all of it) one triangle covers, from its corners in clip space, clipped as the card does. That is done in
/// `polygon` and `next`, kept from one triangle to the other, and in 64 bits: beside a large square's corners 32 round away the little that
/// lies right before the eye and can still fill the view.
fn shaded_part(triangle: [glam::DVec4; 3], (polygon, next): &mut (Vec<glam::DVec4>, Vec<glam::DVec4>)) -> f32 {
	// (the near and the far plane leave nothing behind the eye: z from 0 to w)
	let inside: [fn(glam::DVec4) -> f64; 6] = [|c| c.w - c.z, |c| c.z, |c| c.w + c.x, |c| c.w - c.x, |c| c.w + c.y, |c| c.w - c.y];
	polygon.clear();
	polygon.extend(triangle);
	// (one that is all in view stays as it is, and a plane that cuts nothing off is passed over)
	let whole = triangle.iter().all(|&corner| inside.iter().all(|side| side(corner) >= 0.0));
	for side in inside.into_iter().filter(|_| !whole) {
		if polygon.iter().all(|&corner| side(corner) >= 0.0) {
			continue;
		}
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
		std::mem::swap(polygon, next);
		if polygon.is_empty() {
			break;
		}
	}
	// (a corner in the eye has no place on the view: without it only a triangle that passes within rounding of the eye counts for less than it
	// shows)
	polygon.retain(|corner| corner.w > 0.0 && corner.is_finite());
	if polygon.len() < 3 {
		return 0.0;
	}
	let (mut twice, first) = (0.0, on_view(polygon[0]));
	for pair in polygon[1..].windows(2) {
		let (a, b) = (on_view(pair[0]) - first, on_view(pair[1]) - first);
		twice += a.perp_dot(b);
	}
	// the view is 2 by 2 in these units
	(twice.abs() * 0.125) as f32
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

/// How many particles an emitter's Rate keeps alive once it has run for their Lifetime: what a graphics quality level's budget counts
/// (crate::quality::Quality::particle_share). Counted from the two properties, so nothing thins as a scene starts. Recorded with every
/// emitter in view and within 130 studs: that one out of view or farther off counts whole too is assumed.
#[doc(hidden)]
pub fn kept_alive(emitter: &ParticleEmitter) -> f32 {
	if emitter.enabled { emitter.rate.max(0.0) * (emitter.lifetime.0 + emitter.lifetime.1).max(0.0) / 2.0 } else { 0.0 }
}

/// Appends the particles' quads seen from `camera`, as two triangles each, in their order; `keep` below 1 draws that
/// share of them (`thinned`); with `view` (the frame's view-projection) leaving out those no pixel of the view can show
/// ([`off_view`]).
pub fn quads(emitter: &ParticleEmitter, particles: &[Particle], camera: &Camera, keep: f32, view: Option<&Mat4>, out: &mut Vec<ParticleVertex>) {
	// Cost and inspection callers retain their original unshifted triangles.
	quads_at(emitter, particles, camera, 1.0, keep, view, false, out, None);
}

/// [`quads`] where the emitter makes `rate` of what its Rate emits: a graphics quality level's share
/// (crate::quality::Quality::particle_share, by what the scene's emitters keep alive together, [`kept_alive`]),
/// thinned as the far Rate is (by each particle's fixed draw, bursts kept whole). With `layers`, for an emitter
/// with layers, each particle also writes its vertices' [`LayerVertex`] there, one for one with `out`'s, but for
/// a layer that did not load ([`particle_layers`]).
#[allow(clippy::too_many_arguments)]
#[doc(hidden)]
pub fn quads_at<V: Copy + From<ParticleVertex>>(emitter: &ParticleEmitter, particles: &[Particle], camera: &Camera, rate: f32, keep: f32, view: Option<&Mat4>, clip_offset: bool, out: &mut Vec<V>, mut layers: Option<(&mut Vec<LayerVertex>, LayersLoaded)>) {
	let m = camera.world.matrix3;
	let (camera_right, camera_up, camera_back) = (Vec3::from(m.x_axis), Vec3::from(m.y_axis), Vec3::from(m.z_axis));
	let grid = emitter.flipbook_grid();
	let params3 = [emitter.brightness.max(0.0) * PARTICLE_RADIANCE, emitter.light_influence.clamp(0.0, 1.0), emitter.light_emission];
	// far off, an emitter shows that share of what its Rate emits, evenly over its particles' ages, by
	// the camera's distance to its centre (distance_lod), and all of a burst (particle-far-rate:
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
	let rate_share = distance_lod(camera.distance(Vec3::from(emitter.cframe.translation))) * rate;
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
		let fade = rate * thinned(keep, draw(emitter, OVERDRAW_SEED, particle));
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
			// the same for all of them, wherever they are: right along the camera's, up along the world's
			// (recorded_world_up_tests)
			1 => (camera_right, Vec3::Y),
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
			// perpendicular, moving at the camera, shows the image mirrored)
			3 => {
				let Some(up) = perpendicular_up(velocity) else { continue };
				(velocity.cross(up), up)
			}
			_ => (camera_right, camera_up),
		};
		// anticlockwise on the screen ([`turned`]), the other way where it is seen from the back
		let (sin, cos) = particle.rotation.to_radians().sin_cos();
		let stretch = squash_stretch(particle.squash);
		let (corners, _) = quad_corners(center, (right, up), size, stretch, (sin, cos), emitter.spin_texture);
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
			lit: [0.0; 4],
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
		out.extend([top_left, bottom_left, bottom_right, top_left, bottom_right, top_right].map(V::from));
		if let (Some((layers, loaded)), Some(spec)) = (layers.as_mut(), emitter.layers.as_deref()) {
			let pose = particle_layers(emitter, spec, particle, *loaded);
			// The layers keep upright on the quad, whichever way its axes point: they go by the same quad laid flat.
			let (flat, dimensions) = quad_corners(Vec3::ZERO, (Vec3::X, Vec3::Y), 1.0, stretch, (sin, cos), emitter.spin_texture);
			let quad = quad_layers(&pose, &flat, dimensions, [a[2] - a[0], a[3] - a[1]]);
			let corner = |index: usize, u: f32, v: f32| quad.vertex(index, u, v);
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
	/// Where the corners lie on the unturned quad: 0..1 across its right, 0..1 down its up.
	corners: [glam::Vec2; 4],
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
	/// A corner's layer vertex: the corner's index, `u` and `v` in its frame.
	#[doc(hidden)]
	pub fn vertex(&self, corner: usize, u: f32, v: f32) -> LayerVertex {
		let point = self.corners[corner] - 0.5;
		let (detail, warp) = (self.detail.0 * point + self.detail.1, self.warp.0 * point + self.warp.1);
		LayerVertex { layer_uv: [detail.x, detail.y, warp.x, warp.y], local: [u, v, self.cell[0], self.cell[1]], warp_base: self.warp_base, warp_detail: self.warp_detail, layer: self.layer }
	}
}

/// A particle's [`QuadLayers`] for its quad: its corners (top left, top right, bottom left, bottom right) round its middle with
/// the unturned quad's right along X and its up along Y, its width and height, and its flipbook frame's size in the sheet.
#[doc(hidden)]
pub fn quad_layers(layers: &ParticleLayers, corners: &[Vec3; 4], size: (f32, f32), cell: [f32; 2]) -> QuadLayers {
	let off = (glam::Mat2::ZERO, glam::Vec2::ZERO);
	let detail = layers.detail.map_or(off, |pose| pose.mapping());
	let warp = layers.warp.map_or(off, |pose| pose.mapping());
	let drawn = |layer: Option<LayerPose>| if layer.is_some() { 1.0 } else { 0.0 };
	let corners = corners.map(|corner| glam::Vec2::new(corner.x / size.0 + 0.5, 0.5 - corner.y / size.1));
	let mut quad = QuadLayers { corners, detail, warp, cell, warp_base: [0.0; 4], warp_detail: [0.0; 4], layer: [layers.erosion.clamp(0.0, 1.0), drawn(layers.detail), drawn(layers.warp), 0.0] };
	if let Some(pose) = layers.warp {
		let moved = pose.turned() * WARP_REACH;
		// the frame's 0..1 as a function of the unturned quad's, from three corners: the particle's turn and its Squash
		let [origin, across, down, _] = corners;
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

/// One particle of a snapshot.
#[derive(Clone, Copy, Debug)]
pub struct Particle {
	pub position: Vec3,
	pub velocity: Vec3,
	pub age: f32,
	/// The Lifetime it was born with.
	pub lifetime: f32,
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

/// Precomputed camera-independent per-emitter summaries, so that `encode` scans an emitter's particles where these can't tell: how much of
/// the view they cover where `MAX_OVERDRAW` could be passed (`coverage_at`), and whether a FacingCameraWorldUp emitter beside the view
/// shows while more than `MOST_OUT` are out (`crowded_out`).
#[derive(Clone, Copy, Debug)]
#[doc(hidden)]
pub struct EmitterSummary {
	/// Tight AABB of particle center positions alone (before `follow_offset`).
	pub pos_bounds: Option<(Vec3, Vec3)>,
	/// Maximum corner reach across particles: `size * (1 + |squash|) * sqrt(2)`, for `FacingCameraWorldUp` `* 2`.
	pub corner_reach: f32,
	/// Maximum particle `size` across particles.
	pub max_size: f32,
	/// `ParticleEmitter::reach` with these particles alive: what orders emitters at one distance, and what must lie behind opaque parts
	/// for one with a ZOffset not to be drawn.
	pub reach: (Vec3, Vec3),
	/// Whether any particle is a burst (`!particle.rate`).
	pub has_non_rate: bool,
	/// How many are out, Rate's and bursts', also past what an emitter draws (`particles::out_now`).
	pub out: [usize; 2],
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
	pub stretch: f32,
	#[doc(hidden)]
	pub vel_ok: bool,
}
/// Whether an emitter's detail and warp did not fail to load (true where it has none): one that did draws as none, the
/// texture's own colour kept and its reads unmoved.
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct LayersLoaded {
	pub detail: bool,
	pub warp: bool,
}

include!("vertex.rs");
