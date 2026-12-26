//! Whether this process runs r-object's unit tests. `cfg(test)` says so of one crate only, and the library is several: what a
//! program does otherwise than its tests asks [`on`] instead.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static ON: AtomicBool = AtomicBool::new(false);

/// Whether this process runs r-object's unit tests ([`mark`]). No program does, nor one built for an integration test.
pub fn on() -> bool {
	ON.load(Ordering::Relaxed)
}

/// A crate's unit-test program calls this before `main`: `unit_test_mark` in the crate's root.
pub fn mark() {
	ON.store(true, Ordering::Relaxed);
}

/// How long a renderer's cache keeps what goes unused, or remembers a load that failed: `time`, and in r-object's unit tests a
/// day. A test that expects something kept between two of its renders expects it however long the PC takes for them: on a full
/// one they can come more than 30 s apart. A test of the letting go sets the cache's time itself.
pub fn kept_for(time: Duration) -> Duration {
	if on() { Duration::from_secs(24 * 60 * 60) } else { time }
}

/// The limit a test gives a request of its own: it waits for the answer, which comes unless the service is broken. Never what a
/// test measures.
pub const PATIENCE: Duration = Duration::from_secs(10 * 60);

/// Waits for what the other threads of a test bring about: asks `came` every 5 ms. After 12,000 questions it has failed: a minute,
/// and longer on a full PC, where this thread comes to its next question late as the others come to their work late. (A limit by
/// the clock can end while they still wait for a processor.)
#[track_caller]
pub fn until(what: &str, mut came: impl FnMut() -> bool) {
	for _ in 0..12_000 {
		if came() {
			return;
		}
		std::thread::sleep(Duration::from_millis(5));
	}
	panic!("never came: {what}");
}

#[cfg(test)]
mod tests {
	#[test]
	fn a_unit_test_process_knows_it_is_one() {
		assert!(super::on());
	}
}
