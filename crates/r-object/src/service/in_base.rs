//! What the crate `base` has of `service`, which itself is in `service`

use std::time::UNIX_EPOCH;

/// The header of a job naming the service its client means to send it to ([`generation_of`]): the
/// build, process and start a state dir's record gave it. A service that is not that one answers 409
/// with `"stale": true` before it runs anything of the job, and the client finds or starts the
/// service of its build. A record outlives its service when the process is killed, and its port is the
/// next listener's: another build's service, or another state dir's, then drew the job with its own
/// rules and caches.
#[doc(hidden)]
pub const GENERATION: &str = "X-R-Object-Generation";

/// Identifies the running binary: version, size and modification time of the executable.
pub fn build_id() -> String {
	let exe = std::env::current_exe().ok();
	let meta = exe.as_ref().and_then(|exe| std::fs::metadata(exe).ok());
	let modified = meta.as_ref().and_then(|meta| meta.modified().ok()).and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map(|time| time.as_millis()).unwrap_or(0);
	format!("{}-{}-{}", env!("CARGO_PKG_VERSION"), meta.map(|meta| meta.len()).unwrap_or(0), modified)
}
