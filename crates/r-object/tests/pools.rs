//! Thread pools start with the work that needs them. The tests of this file start none of the
//! renderer's pools (a batch's helpers are plain threads), so that the process stays as a program on
//! the library is before any work.

/// Giving free memory back asks each pool's threads to collect their own; a pool no work has
/// started stays unstarted (it took its threads and their heaps to free nothing).
#[test]
fn releasing_free_memory_starts_no_thread_pool() {
	r_object::release_free_memory();
	assert!(!r_object::render::inner_pool_started(), "the renderer's inner pool was started");
	// rayon's global pool can be built once: still to be built means nothing started it
	assert!(rayon::ThreadPoolBuilder::new().num_threads(1).build_global().is_ok(), "rayon's global pool was started");
}

/// A `/batch` request's jobs run on its own thread and on plain helper threads, never on the renderer's pool.
#[test]
fn a_batchs_helpers_are_not_the_renderers_pool() {
	assert!(r_object::service::side_by_side(10, |index| index).iter().all(Option::is_some));
	assert!(!r_object::render::inner_pool_started(), "a batch's helpers are not the renderer's pool");
}
