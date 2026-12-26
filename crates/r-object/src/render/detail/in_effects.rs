//! What the crate `effects` has of `render::detail`, which itself is in `render`

use super::*;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

/// A layer's side in texels.
#[doc(hidden)]
pub const SIDE: u32 = 512;
/// The levels of a 512 x 512 chain.
#[doc(hidden)]
pub const LEVELS: u32 = 10;
/// How long an array with a layer that did not load stands before it is made again.
#[doc(hidden)]
pub const RETRY: Duration = Duration::from_secs(30);

#[doc(hidden)]
pub struct DetailCache {
	#[doc(hidden)]
	pub maps: Arc<DetailMaps>,
	#[doc(hidden)]
	pub errors: [Option<String>; materials::DETAIL_MAPS.len()],
	/// Why a layer did not load (drawn flat)
	#[doc(hidden)]
	pub missing: Vec<String>,
	#[doc(hidden)]
	pub made: Instant,
	#[doc(hidden)]
	pub uploads: u64,
}

/// A flat layer's levels: (128, 128, 255).
#[doc(hidden)]
pub fn flat_levels() -> Vec<Vec<u8>> {
	(0..LEVELS).map(|level| [128, 128, 255, 255].repeat(((SIDE >> level) * (SIDE >> level)) as usize)).collect()
}
