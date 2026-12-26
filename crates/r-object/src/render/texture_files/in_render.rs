//! What the crate `render` has of `render::texture_files`, which itself is in `effects`

use super::*;
use anyhow::Result;
use std::path::PathBuf;

impl super::super::Renderer {
	/// [`Renderer::make_texture_verified`](super::Renderer::make_texture_verified) of a key, its snapshots taken as `load_texture` takes them.
	#[doc(hidden)]
	pub fn make_texture(&self, uri: &str, usage: TextureUse) -> Result<GpuTexture> {
		let local_snap = super::super::local_snapshot_for(uri).map(|(path, snap)| {
			let stamped = snap.stamp.stamp_uri(uri);
			(path, snap, stamped)
		});
		let composite_snaps = uri.starts_with(super::super::composite::KEY_PREFIX).then(|| super::super::composite::snapshot_layers(uri));
		match self.make_texture_verified(uri, usage, local_snap.as_ref(), composite_snaps.as_ref()) {
			Ok(outcome) => Ok(outcome.value),
			Err(super::super::resources::LoadError::Cached(e) | super::super::resources::LoadError::Uncached(e)) => Err(e),
		}
	}

	/// The texture of a texture cache key: a composite's, a local image file's (kept on disk by content hash so unchanged files skip decode
	/// and stream mips through `residency`), or an image's with r-object's own mips. Proves its local-file
	/// [`super::resources::StampProof`] against the snapshot taken before loading (`local_snap` of a local file's key,
	/// `composite_snaps` of a composite's), returning [`super::resources::LoadOutcome`] so moving local
	/// files are never kept under a stale stamp in the texture cache.
	#[allow(clippy::type_complexity)]
	pub(crate) fn make_texture_verified(
		&self,
		uri: &str,
		usage: TextureUse,
		local_snap: Option<&(PathBuf, r_object_assets::FileSnapshot, String)>,
		composite_snaps: Option<&(String, std::collections::HashMap<String, (PathBuf, r_object_assets::FileSnapshot)>)>,
	) -> std::result::Result<super::super::resources::LoadOutcome<GpuTexture>, super::super::resources::LoadError> {
		use super::super::resources::{LoadError, LoadOutcome, StampProof};
		if let Some((stamped_key, snaps)) = composite_snaps {
			return self.composite_texture_verified(uri, stamped_key, snaps);
		}
		let config = self.assets.config();
		let state_dir = &config.state_dir;
		let store_root = config.store.as_deref();
		let dir = directory_for(state_dir);
		if let Some(path) = local_file_path(uri) {
			super::super::run_test_read_hook(&path);
			let bytes = match std::fs::read(&path) {
				Ok(bytes) => bytes,
				Err(error) => {
					let err = match error.kind() {
						std::io::ErrorKind::NotFound => anyhow::anyhow!("{uri} not found"),
						_ => anyhow::anyhow!("{uri}: {error}"),
					};
					let cache_err = local_snap.is_some_and(|(_, snap, _)| snap.still_unchanged(&path));
					return Err(if cache_err { LoadError::Cached(err) } else { LoadError::Uncached(err) });
				}
			};
			let (verified, proof) = match local_snap {
				Some((_, snap, stamped)) if snap.verify_read(&path, &bytes) => (true, StampProof::Proven(stamped.clone())),
				_ => (false, StampProof::Moved),
			};
			let file_name = local_name(uri, &bytes, usage, self.gpu.supports_bc());
			let own = dir.join(&file_name);
			if !config.refresh
				&& let Some(mut texture) = open(&own, uri).or_else(|| take_kept_for(state_dir, store_root, &file_name, &own, uri))
			{
				mark_used_in(&dir);
				texture.proof = proof;
				return Ok(LoadOutcome { value: texture, keep: verified });
			}
			let made = match super::super::texels::local_texture(uri, &bytes, usage, self.gpu.supports_bc()) {
				Ok(made) => made,
				Err(err) => return Err(if verified { LoadError::Cached(err) } else { LoadError::Uncached(err) }),
			};
			if made.kept(usage, self.gpu.supports_bc()).is_some_and(|file| keep(&own, &file))
				&& let Some(mut texture) = open(&own, uri)
			{
				publish_to(&own, store_root);
				mark_used_in(&dir);
				texture.proof = proof;
				return Ok(LoadOutcome { value: texture, keep: verified });
			}
			let image = made.into_image();
			if let Err(err) = self.gpu_room(image.levels.iter().map(|level| level.len() as u64).sum()) {
				return Err(LoadError::Uncached(err));
			}
			let mut texture = match GpuTexture::upload(&self.gpu, uri, &image, usage) {
				Ok(texture) => texture,
				Err(err) => return Err(if verified { LoadError::Cached(err) } else { LoadError::Uncached(err) }),
			};
			texture.proof = proof;
			return Ok(LoadOutcome { value: texture, keep: verified });
		}
		let kept = cacheable(uri).then(|| name(uri, usage, self.gpu.supports_bc()));
		if let Some(name) = kept.as_deref().filter(|_| !config.refresh) {
			let own = dir.join(name);
			if let Some(texture) = open(&own, uri).or_else(|| take_kept_for(state_dir, store_root, name, &own, uri)) {
				mark_used_in(&dir);
				return Ok(LoadOutcome { value: texture, keep: true });
			}
		}
		let made = self.texture_image(uri, usage).map_err(LoadError::Cached)?;
		if let Some(name) = &kept
			&& let Some(file) = made.kept(usage, self.gpu.supports_bc())
		{
			let own = dir.join(name);
			if keep(&own, &file)
				&& let Some(texture) = open(&own, uri)
			{
				publish_to(&own, store_root);
				return Ok(LoadOutcome { value: texture, keep: true });
			}
		}
		let image = made.into_image();
		self.gpu_room(image.levels.iter().map(|level| level.len() as u64).sum()).map_err(LoadError::Cached)?;
		let texture = GpuTexture::upload(&self.gpu, uri, &image, usage).map_err(LoadError::Cached)?;
		Ok(LoadOutcome { value: texture, keep: true })
	}

}
