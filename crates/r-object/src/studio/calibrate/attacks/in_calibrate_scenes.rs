//! What the crate `calibrate-scenes` has of `studio::calibrate::attacks`, which itself is in `compare`

use anyhow::Context;
use anyhow::Result;
use rbx_dom_weak::WeakDom;
use rbx_dom_weak::types::Ref;

/// The first instance at a dotted path from the DOM's root.
#[doc(hidden)]
pub fn find(dom: &WeakDom, path: &str) -> Result<Ref> {
	let mut current = dom.root_ref();
	for segment in crate::scene::load::split_path(path)? {
		let instance = dom.get_by_ref(current).context("broken DOM")?;
		current = instance.children().iter().copied().find(|&child| dom.get_by_ref(child).is_some_and(|child| child.name == segment)).with_context(|| format!("no {segment:?} in {path}"))?;
	}
	Ok(current)
}
