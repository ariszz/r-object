//! What the crate `scene` has of `render::environment`, which itself is in `draw`

use glam::Vec3;

/// Direction towards the sun for a clock time and latitude, as `Lighting:GetSunDirection()` returns
/// it (fitted to Studio 0.741 samples within 1e-4, notes/sun-samples.txt): the sun circles the Z
/// axis, its circle tilted by `latitude - 23.5` degrees.
// Keep one evaluation path: folding a constant hour's sine at a call site can round
// differently from the same clock time passed to direct_light at run time.
#[inline(never)]
pub fn sun_direction(clock_time: f32, latitude_degrees: f32) -> Vec3 {
	let hour_angle = (clock_time - 12.0) / 24.0 * std::f32::consts::TAU;
	let tilt = (latitude_degrees - 23.5).to_radians();
	Vec3::new(-hour_angle.sin() * tilt.cos(), hour_angle.cos() * tilt.cos(), tilt.sin())
}

/// `Lighting:GetMoonDirection()`: the sun's direction mirrored in X and Y.
pub fn moon_direction(clock_time: f32, latitude_degrees: f32) -> Vec3 {
	moon_from_sun(sun_direction(clock_time, latitude_degrees))
}

#[doc(hidden)]
pub fn moon_from_sun(sun: Vec3) -> Vec3 {
	Vec3::new(-sun.x, -sun.y, sun.z)
}
