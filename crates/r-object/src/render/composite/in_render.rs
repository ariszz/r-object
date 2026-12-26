//! What the crate `render` has of `render::composite`, which itself is in `effects`

use super::*;
use anyhow::Context;
use super::super::Renderer;
use super::super::resources::GpuTexture;
use super::super::resources::TextureUse;

impl Renderer {
	/// Whether a composited texture is available (built now if needed); a failure (a template that
	/// does not load) is reported in `missing` for the part.
	pub(crate) fn composite_loads(&self, key: &str, path: &str, missing: &mut Vec<String>, stand_ins: Option<&super::super::ClipStandIns>) -> bool {
		match self.load_texture_in(key, TextureUse::Color, stand_ins) {
			Ok(_) => true,
			Err(error) => {
				missing.push(format!("{path}: clothing: {error:#}"));
				false
			}
		}
	}

	/// The composited texture for a [`key`], with local-layer stamp verification. It has its full size alone, as a client's: with
	/// smaller levels 89 % of the clothing pixels that take them on the scene board's R6-shirt-and-pants (studio-automation
	/// sim-53d9d2c) are past 1 level of 255, without them 27 %.
	pub(crate) fn composite_texture_verified(
		&self,
		key: &str,
		stamped_key: &str,
		snapshots: &std::collections::HashMap<String, (std::path::PathBuf, r_object_assets::FileSnapshot)>,
	) -> std::result::Result<super::super::resources::LoadOutcome<GpuTexture>, super::super::resources::LoadError> {
		use super::super::resources::{LoadError, LoadOutcome, StampProof};
		let composite = from_key(key).context("malformed composite key").map_err(LoadError::Cached)?;
		let has_local = has_local_file(key);
		let (canvas, verified) = canvas_checked(&self.assets, &composite, snapshots)?;
		let image = r_object_image::Image::from_rgba8(canvas.width, canvas.height, canvas.to_rgba8());
		let mut texture = GpuTexture::upload(&self.gpu, "composite", &image, TextureUse::Color).map_err(|err| if verified { LoadError::Cached(err) } else { LoadError::Uncached(err) })?;
		texture.proof = if !has_local {
			StampProof::Remote
		} else if verified {
			StampProof::Proven(stamped_key.to_string())
		} else {
			StampProof::Moved
		};
		Ok(LoadOutcome { value: texture, keep: !has_local || verified })
	}
}
