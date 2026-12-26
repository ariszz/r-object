//! What the crate `test-kit` has of `render::vfx_docs_tests`, which itself is in `tests-docs`

use super::*;
use crate::scene::load::Document;
use rbx_dom_weak::types::NumberSequence;
use rbx_dom_weak::types::NumberSequenceKeypoint;

#[doc(hidden)]
pub fn numbers(keys: &[(f32, f32)]) -> NumberSequence {
	NumberSequence { keypoints: keys.iter().map(|&(time, value)| NumberSequenceKeypoint::new(time, value, 0.0)).collect() }
}

#[doc(hidden)]
pub fn constant(value: f32) -> NumberSequence {
	numbers(&[(0.0, value), (1.0, value)])
}

/// The scene `document` shows at the playback's time.
#[doc(hidden)]
pub fn play(document: &mut Document, playback: Playback) -> Scene {
	let resolved = playback.resolve(document).expect("a playback");
	let undo = resolved.apply_state(document).expect("its state");
	let mut scene = extract(document);
	resolved.apply_history(document, &mut scene);
	undo.restore(document);
	scene
}
