//! What the crate `test-kit` has of `render::tint_mask_tests`, which itself is in `tests-render`

use super::*;

	/// `Ambient` alone, the same everywhere: no sun, sky or shadows.
	#[doc(hidden)]
	pub fn flat_light(ambient: f32) -> crate::scene::Environment {
		crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(ambient), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() }
	}
