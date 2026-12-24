//! Whether this process runs r-object's unit tests. `cfg(test)` says so of one crate only, and the library is several: what a
//! program does otherwise than its tests asks [`on`] instead.
use std::sync::atomic::{AtomicBool, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

/// Whether this process runs r-object's unit tests ([`mark`]). No program does, nor one built for an integration test.
pub fn on() -> bool {
	ON.load(Ordering::Relaxed)
}

/// A crate's unit-test program calls this before `main`: `unit_test_mark` in the crate's root.
pub fn mark() {
	ON.store(true, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
	#[test]
	fn a_unit_test_process_knows_it_is_one() {
		assert!(super::on());
	}
}
