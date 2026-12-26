//! What the crate `draw` has of `render::residency`, which itself is in `render`

use parking_lot::Mutex;

/// The feedback's slots: the next never taken, and those given back.
static IDS: Mutex<(u32, Vec<u32>)> = Mutex::new((1, Vec::new()));

/// A slot in the residency feedback for a texture whose GPU copy may start below its finest level.
#[doc(hidden)]
pub fn take_id() -> u32 {
	let mut ids = IDS.lock();
	if let Some(id) = ids.1.pop() {
		return id;
	}
	ids.0 += 1;
	ids.0 - 1
}

#[doc(hidden)]
pub fn give_back_id(id: u32) {
	IDS.lock().1.push(id);
}
