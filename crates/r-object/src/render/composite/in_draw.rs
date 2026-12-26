//! What the crate `draw` has of `render::composite`, which itself is in `effects`

use super::*;

/// A composited texture's URI: the [`Composite`] it is made of, serialised (the material key names
/// it like any texture and [`Renderer::load_texture`] builds it).
pub const KEY_PREFIX: &str = "r-object-composite:";

/// The texture URI standing for a composite.
pub fn key(composite: &Composite) -> String {
	format!("{KEY_PREFIX}{}", serde_json::to_string(composite).unwrap_or_default())
}

#[doc(hidden)]
pub fn from_key(key: &str) -> Option<Composite> {
	serde_json::from_str(key.strip_prefix(KEY_PREFIX)?).ok()
}

/// Whether any clothing template layer in a composite URI names a local file.
#[doc(hidden)]
pub fn has_local_file(uri: &str) -> bool {
	let Some(composite) = from_key(uri) else {
		return false;
	};
	composite.layers().any(|layer| super::super::names_local_file(&layer.image))
}

/// Cache key for a composite URI: unchanged when all layers are remote assets, or with each local
/// template layer's file stamp folded in so a replaced local clothing image invalidates the cache.
/// Also returns how many local clothing layers required a full-file hash because their volume
/// provided no trusted OS change token.
#[doc(hidden)]
pub fn stamped_key_checked(uri: &str) -> (String, usize) {
	let Some(mut composite) = from_key(uri) else {
		return (uri.to_string(), 0);
	};
	let mut stamped = false;
	let mut untrusted = 0usize;
	for layer in composite.layers_mut() {
		if super::super::names_local_file(&layer.image) {
			let (keyed, is_untrusted) = super::super::content_key_checked(&layer.image);
			layer.image = keyed;
			untrusted += usize::from(is_untrusted);
			stamped = true;
		}
	}
	(if stamped { key(&composite) } else { uri.to_string() }, untrusted)
}
