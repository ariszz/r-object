//! What the crate `render` has of `render::texels`, which itself is in `draw`

use super::*;
use anyhow::Result;

impl super::super::Renderer {
	/// The image a texture key draws, before [`uploadable`]: its upload with r-object's own mips.
	#[doc(hidden)]
	pub fn texture_image(&self, uri: &str, usage: TextureUse) -> Result<Made> {
		let (raw, uri) = uri.strip_prefix(RAW_PREFIX).map_or((false, uri), |rest| (true, rest));
		// an EmissiveMask image (mask_key): its level 0, its red box-filtered into the smaller levels
		if let Some(mask) = uri.strip_prefix(MASK_PREFIX) {
			let fetched = self.assets.fetch(mask).map_err(|error| anyhow::anyhow!("{error}"))?;
			let image = r_object_image::decode(&fetched.bytes).map_err(|error| anyhow::anyhow!("{mask}: {error}"))?;
			return Ok(Made { image: mask_layer(image, self.gpu.supports_bc() && !raw) });
		}
		let (material, uri) = uri.strip_prefix(MATERIAL_PREFIX).map_or((false, uri), |rest| (true, rest));
		let fetched = self.assets.fetch(uri).map_err(|error| anyhow::anyhow!("{error}"))?;
		let colour = match r_object_assets::ContentId::parse(uri) {
			Ok(r_object_assets::ContentId::Asset { .. }) if material => Colour::Material,
			Ok(r_object_assets::ContentId::Asset { .. }) => Colour::Asset,
			_ => Colour::ImageFile,
		};
		Ok(Made { image: self.upload_levels(uri, &fetched.bytes, usage, colour, raw)? })
	}

	/// An upload's levels ([`Self::chain`]), read a row at a time where its chain takes rows (an 8-bit
	/// PNG, r_object_image::png_rows): neither the upload decoded nor any of its levels uncompressed is then
	/// held whole, only the levels' blocks (a 4096² map's 64 MB of texels, 112 MB while an RGB PNG's
	/// were widened to RGBA8, for each of a variant's maps at once). The same texels as decoding it whole.
	fn upload_levels(&self, uri: &str, bytes: &[u8], usage: TextureUse, colour: Colour, raw: bool) -> Result<r_object_image::Image> {
		if let Some(mut rows) = r_object_image::png_rows(bytes)
			&& let Some(mut chain) = self.plan(usage, colour, raw).rows(rows.width(), rows.height())
		{
			while let Some(row) = rows.next_row().map_err(|error| anyhow::anyhow!("{uri}: {error}"))? {
				chain.push(row);
			}
			return Ok(chain.finish(rows.has_alpha()));
		}
		let image = r_object_image::decode(bytes).map_err(|error| anyhow::anyhow!("{uri}: {error}"))?;
		Ok(self.chain(image, usage, colour, raw))
	}

	/// How an upload drawn as `usage` (its colour by `colour`'s chain) takes its levels, block-compressed
	/// where the device takes it: colour by `colour`, a normal map's renormalised normals as BC5, a single-channel map's
	/// box as BC4, data
	/// a box, RGBA8. A `raw` upload (a Pixelated map, [`raw_key`]) is never block-compressed.
	#[doc(hidden)]
	pub fn plan(&self, usage: TextureUse, colour: Colour, raw: bool) -> Plan {
		use r_object_image::{MipFilter, MipSpace, PixelFormat};
		let bc = self.gpu.supports_bc() && !raw;
		let compressed = |format: PixelFormat| if bc { format } else { PixelFormat::Rgba8 };
		match usage {
			TextureUse::Color => match colour {
				Colour::ImageFile => Plan::Client,
				Colour::Asset => Plan::Chain(MipFilter::Box, MipSpace::Linear, compressed(PixelFormat::Bc7)),
				Colour::Material => Plan::Chain(MipFilter::Triangle, MipSpace::Linear, compressed(PixelFormat::Bc7)),
			},
			TextureUse::Normal => Plan::Normal(bc),
			TextureUse::Scalar => Plan::Chain(MipFilter::Box, MipSpace::Stored, compressed(PixelFormat::Bc4)),
			TextureUse::Data => Plan::Chain(MipFilter::Box, MipSpace::Stored, PixelFormat::Rgba8),
		}
	}

	/// A decoded upload's levels below its first (one RGBA8 level; others as they are) by [`Self::plan`].
	/// Each but an image file's colour is made a few rows at a time (r_object_image::generate_mips_encoded,
	/// [`normal_chain`]): the same texels as their whole chains, without holding those (a 4096² map's
	/// levels and float copies took 200-450 MB a map while its pack was made).
	fn chain(&self, mut image: r_object_image::Image, usage: TextureUse, colour: Colour, raw: bool) -> r_object_image::Image {
		if image.format != r_object_image::PixelFormat::Rgba8 || image.levels.len() > 1 {
			return image;
		}
		match self.plan(usage, colour, raw) {
			Plan::Client => {
				r_object_image::generate_mips_client(&mut image);
				image
			}
			Plan::Chain(filter, space, format) => r_object_image::generate_mips_encoded(image, filter, space, format),
			Plan::Normal(bc) => normal_chain(image, bc),
		}
	}
}
