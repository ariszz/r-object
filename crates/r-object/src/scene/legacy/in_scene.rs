//! What the crate `scene` has of `scene::legacy`, which itself is in `extract`



/// How long a puff of a Smoke lives, in seconds.
#[doc(hidden)]
pub const SMOKE_LIFE: f32 = 5.0;

/// Half the side a puff of a Smoke of this Size starts at. Below 0.32 it is negative: such a puff shows nothing until it has grown past 0.
/// Every Size grows alike.
#[doc(hidden)]
pub fn smoke_start(size: f32) -> f32 {
	size - 0.32
}
