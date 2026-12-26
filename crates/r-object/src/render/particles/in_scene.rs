//! What the crate `scene` has of `render::particles`, which itself is in `effects`

use glam::Vec3;

/// Unlit particles emit Color² · Brightness at this radiance, like beams and sky texels.
pub const PARTICLE_RADIANCE: f32 = 1.935;

/// The longest a particle lives, whatever its emitter's Lifetime (seconds): a Roblox client draws a particle
/// of a longer Lifetime as one of 20 s, its sequences over life, its OneShot sheet and its end alike, though
/// the property keeps its value (fixtures/particle-probes.luau "life20" in a 0.747 client on its exact frame
/// clock: sheets of Lifetime 20.5, 21, 25, 30 and 1000 show Lifetime 20's frame at 3 s, 19.5 its own;
/// Transparency 0 -> 1 over a Lifetime of 1000 half faded at 10 s, as over 20; Lifetimes 30 and 1000 drawn at
/// 19.8 s and gone at 20.2; a Lifetime read back as the file or a script set it, 1000 or 30-40).
#[doc(hidden)]
pub const LONGEST_LIFE: f32 = 20.0;

/// Seconds within which a particle's age counts as reaching its Lifetime ([`expired`]): f32 frame times
/// land a few microseconds either side of a whole frame, and a client's 0.0667 s Lifetime ends at 4 frames
/// (66.667 ms), as if it counted in coarser steps (whole milliseconds would do).
const AGE_EDGE: f32 = 1e-4;

/// Seconds within which a frozen particle's spawning-clock age still counts as within its Lifetime
/// ([`expired`]).
const LIFE_EDGE: f32 = 1e-5;

/// Whether a particle of this `lifetime` is gone, at its `age` in particle time and by the spawning clock (`lived`).
#[doc(hidden)]
pub fn expired(age: f32, lived: f32, lifetime: f32) -> bool {
	lifetime <= 0.0 || age >= lifetime - AGE_EDGE || lived > lifetime + LIFE_EDGE
}

/// The face normals of `Enum.NormalId`.
#[doc(hidden)]
pub const NORMALS: [Vec3; 6] = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z];

/// The direction of a face (`Enum.NormalId`) in the emitter's space.
#[doc(hidden)]
pub fn emission_normal(face: u32) -> Vec3 {
	NORMALS[face.min(5) as usize]
}
