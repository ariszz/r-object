//! What the crate `base` has of `render`, which itself is in `render`

use parking_lot::Mutex;
use std::collections::HashMap;

/// Studio's level of detail for effects far from the camera: 1 within 200 studs, falling linearly to
/// 0 at 1,000. A beam keeps that share of its segments (at least a tenth; `beams::lod_segments`), an
/// emitter that share of what it emits by Rate (`particles::quads`; bursts keep all).
#[doc(hidden)]
pub fn distance_lod(distance: f32) -> f32 {
	((1000.0 - distance) / 800.0).clamp(0.0, 1.0)
}

#[doc(hidden)]
pub static INNER_POOL: std::sync::OnceLock<rayon::ThreadPool> = std::sync::OnceLock::new();

/// [`inner_pool`] if work has started it, never starting it.
#[doc(hidden)]
pub fn inner_pool_if_started() -> Option<&'static rayon::ThreadPool> {
	INNER_POOL.get()
}

#[doc(hidden)]
pub type ReadHook = Box<dyn FnMut() + Send>;

#[doc(hidden)]
pub static TEST_READ_HOOKS: std::sync::OnceLock<Mutex<HashMap<std::path::PathBuf, ReadHook>>> = std::sync::OnceLock::new();

#[doc(hidden)]
pub fn run_test_read_hook(path: &std::path::Path) {
	if !crate::testing::on() {
		return;
	}
	let Some(hooks) = TEST_READ_HOOKS.get() else {
		return;
	};
	let hook = hooks.lock().remove(path);
	if let Some(mut f) = hook {
		f();
	}
}
