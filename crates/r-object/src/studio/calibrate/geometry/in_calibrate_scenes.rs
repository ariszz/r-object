//! What the crate `calibrate-scenes` has of `studio::calibrate::geometry`, which itself is in `calibrate`

use super::*;

/// A builder whose root is a Folder (each case then picks its own container).
#[doc(hidden)]
pub fn folder_root(name: &str) -> ModelBuilder {
	let mut model = ModelBuilder::new(name);
	if let Some(root) = model.dom.get_by_ref_mut(model.model) {
		root.class = rbx_dom_weak::ustr("Folder");
	}
	model
}
