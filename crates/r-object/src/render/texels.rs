//! What a kept texture file (render::texture_files) holds, byte for byte: which image a texture key
//! draws (its upload with r-object's own mips and compression), how it goes up (as it
//! is, or expanded to RGBA8 where the device takes no block compression or its size is not whole
//! blocks) and the `.tex` layout it is written in.
//!
//! The code deciding a kept file's bytes is this file (with its part in texels/in_render.rs) and r-object-image, with the locked versions of r-object-image's
//! dependencies: build.rs hashes exactly those into `R_OBJECT_TEXTURE_CODE` (tests/texture_code.rs fails
//! when they use code it leaves out), the folder the files are kept under, so a build whose texels could differ
//! never reads another's files, and a rebuild that changed none of them keeps every one (the hash took
//! all of resources.rs, texture_files.rs and Cargo.lock before: each change to the GPU caches, the
//! residency's reads or any dependency made every texture again, a map's first frame 10 s instead of
//! 0.1). Keep anything that changes a texel or the layout here; code elsewhere only finds, reads and
//! uploads the files: only this file makes a [`Kept`], and only of a texture made from the sources
//! its name stands for ([`Made::kept`]).

use anyhow::Result;


/// What a texture is sampled as. All are uploaded raw (UNORM): the shader decodes colour itself (a
/// square, or sRGB for material maps). Normal and single-channel maps from RGBA8 sources are
/// compressed on upload (BC5 / BC4: 4x / 8x smaller, error under one fourteenth of a block's range),
/// so large scenes' textures fit the cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextureUse {
	Color,
	Data,
	/// A normal map (BC5 of X and Y when compressible).
	Normal,
	/// A single-channel map read from red: roughness, metalness (BC4 when compressible).
	Scalar,
}

impl TextureUse {
	pub fn is_normal(self) -> bool {
		self == TextureUse::Normal
	}
}

/// A `.tex` file's bytes, as only [`Made::kept`] gives them: what texture_files keeps.
#[doc(hidden)]
pub struct Kept(Vec<u8>);

impl Kept {
	#[doc(hidden)]
	pub fn bytes(&self) -> &[u8] {
		&self.0
	}

	/// The file of `image` (as uploaded, [`uploadable`]) drawn as `usage`, for tests.
	#[doc(hidden)]
	pub fn of(image: &r_object_image::Image, usage: TextureUse) -> Option<Kept> {
		file_bytes(image, usage).map(Kept)
	}
}

/// A texture as made, before [`uploadable`].
#[doc(hidden)]
pub struct Made {
	#[doc(hidden)]
	pub image: r_object_image::Image,
}

impl Made {
	/// The file to keep of it, drawn as `usage` (`bc`: the device takes block-compressed formats);
	/// `None` when its levels are not whole (it is then made every time).
	#[doc(hidden)]
	pub fn kept(&self, usage: TextureUse, bc: bool) -> Option<Kept> {
		file_bytes(&uploadable(&self.image, bc), usage).map(Kept)
	}

	#[doc(hidden)]
	pub fn into_image(self) -> r_object_image::Image {
		self.image
	}
}

/// A `file://` snapshot written for an `EditableImage` (which the client decodes with the square
/// rather than the sRGB curve on a `SurfaceAppearance` colour map).
#[doc(hidden)]
pub fn is_editable_image_uri(uri: &str) -> bool {
	uri.starts_with("file://") && (uri.contains("/editable-images/") || uri.contains("\\editable-images\\"))
}

/// An EditableImage drawn as a normal map keeps its blue channel as the normal's z: a Roblox client lights such a map
/// by (2 x - 1, 2 y - 1, 2 blue - 1) normalised, whatever its blue (0.747, fixtures/sky-reflections.luau "normal-z":
/// blue 255 to 0 under x 200, 128 and 60), where a BC5 map keeps x and y alone and the shader rebuilds z from them. It stays RGBA8.
#[doc(hidden)]
pub fn keeps_blue(uri: &str, usage: TextureUse) -> bool {
	usage == TextureUse::Normal && is_editable_image_uri(uri)
}

/// A local image file's texture: its bytes decoded, with its mips and block compression. An EditableImage has no mips, as in
/// Studio, so a fine pattern stays one seen small (render::recorded_editable_image_tests).
#[doc(hidden)]
pub fn local_texture(uri: &str, bytes: &[u8], usage: TextureUse, supports_bc: bool) -> Result<Made> {
	let mut image = r_object_image::decode(bytes).map_err(|error| anyhow::anyhow!("{uri}: {error}"))?;
	if image.format == r_object_image::PixelFormat::Rgba8 && image.levels.len() <= 1 {
		let blue = keeps_blue(uri, usage);
		match usage {
			_ if is_editable_image_uri(uri) => {}
			TextureUse::Color => r_object_image::generate_mips_client(&mut image),
			TextureUse::Normal => normal_mips(&mut image),
			TextureUse::Data | TextureUse::Scalar => r_object_image::generate_mips(&mut image),
		}
		let compressed = match usage {
			TextureUse::Normal if blue => None,
			TextureUse::Normal if !image.dxt5nm => r_object_image::encode_bc5(&image),
			TextureUse::Scalar => r_object_image::encode_bc4(&image),
			_ => None,
		};
		if let Some(compressed) = compressed.filter(|_| supports_bc) {
			image = compressed;
		}
	}
	Ok(Made { image })
}

/// A `.tex` file: this, then format, width, height, levels and flags (u32, little-endian), the bytes
/// its levels hold unpadded and the bytes that follow (u64), then the levels.
pub(super) const MAGIC: &[u8; 8] = b"RORTEX1\0";
#[doc(hidden)]
pub const HEADER: usize = 48;
/// Rows padded to this for buffer-to-texture copies.
const ROW_ALIGNMENT: u64 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64;

#[doc(hidden)]
pub const FLAG_ALPHA: u32 = 1;
#[doc(hidden)]
pub const FLAG_DXT5NM: u32 = 2;
#[doc(hidden)]
pub const FLAG_NORMAL_RG: u32 = 4;

fn format_code(format: r_object_image::PixelFormat) -> u32 {
	use r_object_image::PixelFormat;
	match format {
		PixelFormat::Rgba8 => 1,
		PixelFormat::Bc1 => 2,
		PixelFormat::Bc2 => 3,
		PixelFormat::Bc3 => 4,
		PixelFormat::Bc4 => 5,
		PixelFormat::Bc5 => 6,
		PixelFormat::Bc7 => 7,
	}
}

fn format_of(code: u32) -> Option<r_object_image::PixelFormat> {
	use r_object_image::PixelFormat;
	Some(match code {
		1 => PixelFormat::Rgba8,
		2 => PixelFormat::Bc1,
		3 => PixelFormat::Bc2,
		4 => PixelFormat::Bc3,
		5 => PixelFormat::Bc4,
		6 => PixelFormat::Bc5,
		7 => PixelFormat::Bc7,
		_ => return None,
	})
}

/// A level as it is copied: its copy extent, its rows' bytes unpadded and padded, its rows and its
/// offset in the file's levels.
#[doc(hidden)]
pub struct Level {
	pub extent: wgpu::Extent3d,
	pub row: u64,
	pub padded: u64,
	pub rows: u64,
	pub offset: u64,
}

/// Every level's layout and their total size, as [`super::resources::GpuTexture::upload`] copies them.
#[doc(hidden)]
pub fn layout(format: r_object_image::PixelFormat, width: u32, height: u32, levels: u32) -> (Vec<Level>, u64) {
	let mut offset = 0;
	let mut out = Vec::with_capacity(levels as usize);
	for level in 0..levels {
		let (w, h) = ((width >> level).max(1), (height >> level).max(1));
		let (row, rows, extent) = match format.block_bytes() {
			Some(block) => (w.div_ceil(4) as u64 * block as u64, h.div_ceil(4) as u64, wgpu::Extent3d { width: w.div_ceil(4) * 4, height: h.div_ceil(4) * 4, depth_or_array_layers: 1 }),
			None => (w as u64 * 4, h as u64, wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }),
		};
		let padded = row.next_multiple_of(ROW_ALIGNMENT);
		out.push(Level { extent, row, padded, rows, offset });
		offset += padded * rows;
	}
	(out, offset)
}

/// The flags a texture made from `image` (as uploaded, [`uploadable`]) for `usage` takes:
/// `[has_alpha, dxt5nm, normal_rg]`, as [`super::resources::GpuTexture::upload`] sets them.
fn image_flags(image: &r_object_image::Image, usage: TextureUse) -> [bool; 3] {
	[image.has_alpha, image.dxt5nm, usage.is_normal() && image.format == r_object_image::PixelFormat::Bc5]
}

/// The `.tex` file of `image` (as uploaded, [`uploadable`]) drawn as `usage`; `None` when its levels
/// are not whole (it is then made every time).
fn file_bytes(image: &r_object_image::Image, usage: TextureUse) -> Option<Vec<u8>> {
	if image.depth > 1 || image.layers > 1 || image.levels.is_empty() || image.width == 0 || image.height == 0 || image.format.block_bytes().is_none() && image.format != r_object_image::PixelFormat::Rgba8 {
		return None;
	}
	let (levels, size) = layout(image.format, image.width, image.height, image.levels.len() as u32);
	if levels.iter().zip(&image.levels).any(|(level, data)| (data.len() as u64) < level.row * level.rows) {
		return None;
	}
	let [has_alpha, dxt5nm, normal_rg] = image_flags(image, usage);
	let flags = if has_alpha { FLAG_ALPHA } else { 0 } | if dxt5nm { FLAG_DXT5NM } else { 0 } | if normal_rg { FLAG_NORMAL_RG } else { 0 };
	// what GpuTexture::upload counts: every level's bytes as decoded
	let unpadded: u64 = image.levels.iter().map(|level| level.len() as u64).sum();
	let mut bytes = Vec::with_capacity(HEADER + size as usize);
	bytes.extend_from_slice(MAGIC);
	for word in [format_code(image.format), image.width, image.height, image.levels.len() as u32, flags] {
		bytes.extend_from_slice(&word.to_le_bytes());
	}
	bytes.extend_from_slice(&unpadded.to_le_bytes());
	bytes.extend_from_slice(&size.to_le_bytes());
	bytes.resize(HEADER, 0);
	for (level, data) in levels.iter().zip(&image.levels) {
		for row in 0..level.rows {
			let start = (row * level.row) as usize;
			bytes.extend_from_slice(&data[start..start + level.row as usize]);
			bytes.resize(bytes.len() + (level.padded - level.row) as usize, 0);
		}
	}
	Some(bytes)
}

/// What a `.tex` file's header says: format, width, height, levels, flags, unpadded bytes, size.
#[doc(hidden)]
pub struct Header {
	pub format: r_object_image::PixelFormat,
	pub width: u32,
	pub height: u32,
	pub levels: u32,
	pub flags: u32,
	pub bytes: u64,
	pub size: u64,
}

#[doc(hidden)]
pub fn header(bytes: &[u8; HEADER]) -> Option<Header> {
	if &bytes[..8] != MAGIC {
		return None;
	}
	let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
	let long = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
	let header = Header { format: format_of(word(8))?, width: word(12), height: word(16), levels: word(20), flags: word(24), bytes: long(28), size: long(36) };
	(header.width > 0 && header.height > 0 && header.levels > 0 && header.levels <= 32 && layout(header.format, header.width, header.height, header.levels).1 == header.size).then_some(header)
}

/// `image` as [`super::resources::GpuTexture::upload`] puts it on the GPU (`bc`: the device takes
/// block-compressed formats): block-compressed as it is where the device takes BC and its size is
/// whole blocks, else expanded to RGBA8.
pub(super) fn uploadable(image: &r_object_image::Image, bc: bool) -> std::borrow::Cow<'_, r_object_image::Image> {
	use r_object_image::PixelFormat;
	let block_aligned = image.width % 4 == 0 && image.height % 4 == 0;
	if image.format != PixelFormat::Rgba8 && (!bc || !block_aligned) { std::borrow::Cow::Owned(r_object_image::to_rgba8(image)) } else { std::borrow::Cow::Borrowed(image) }
}

/// The mip chain of an RGBA8 tangent-space normal map (x in red, y in green, levels 1.. replaced): each texel the
/// renormalised average of the 2 x 2 unit normals below it (z rebuilt from x and y), alpha averaged. A box filter of the
/// stored values would flatten the slopes level by level. Sizes that do not halve evenly fall back to that box filter.
pub fn normal_mips(image: &mut r_object_image::Image) {
	use r_object_image::PixelFormat;
	let (mut width, mut height) = (image.width as usize, image.height as usize);
	if image.format != PixelFormat::Rgba8 || image.levels.len() != 1 || image.depth > 1 || image.layers > 1 || image.levels[0].len() != width * height * 4 {
		r_object_image::generate_mips(image);
		return;
	}
	let mut dims = (width, height);
	while dims != (1, 1) {
		if (dims.0 > 1 && dims.0 % 2 == 1) || (dims.1 > 1 && dims.1 % 2 == 1) {
			r_object_image::generate_mips(image);
			return;
		}
		dims = ((dims.0 / 2).max(1), (dims.1 / 2).max(1));
	}
	// unit normals and alpha in floats, so levels do not drift through rounding
	let mut texels: Vec<[f32; 4]> = image.levels[0]
		.chunks_exact(4)
		.map(|p| {
			let x = p[0] as f32 / 127.5 - 1.0;
			let y = p[1] as f32 / 127.5 - 1.0;
			let z = (1.0 - x * x - y * y).max(0.0).sqrt();
			[x, y, z, p[3] as f32 / 255.0]
		})
		.collect();
	let encode = |value: f32| ((value * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
	while (width, height) != (1, 1) {
		let (next_width, next_height) = ((width / 2).max(1), (height / 2).max(1));
		let (step_x, step_y) = (width / next_width, height / next_height);
		let mut next = Vec::with_capacity(next_width * next_height);
		for y in 0..next_height {
			for x in 0..next_width {
				let mut sum = [0.0f32; 4];
				for dy in 0..step_y {
					for dx in 0..step_x {
						let texel = texels[(y * step_y + dy) * width + x * step_x + dx];
						for (total, value) in sum.iter_mut().zip(texel) {
							*total += value;
						}
					}
				}
				let length = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt().max(1e-6);
				let count = (step_x * step_y) as f32;
				next.push([sum[0] / length, sum[1] / length, sum[2] / length, sum[3] / count]);
			}
		}
		image.levels.push(next.iter().flat_map(|n| [encode(n[0]), encode(n[1]), encode(n[2]), (n[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8]).collect());
		texels = next;
		(width, height) = (next_width, next_height);
	}
}

/// [`normal_mips`] of `image`'s first level, then BC5 of it (`bc`, a size of whole blocks, not DXT5nm)
/// as [`r_object_image::encode_bc5`] makes it, bit for bit, made a row at a time ([`NormalChain`]): neither
/// the levels nor the unit normals of the first one (a 4096² map's 256 MB of floats) are held whole.
/// Chains normal_mips makes otherwise (sides that do not halve evenly, not one RGBA8 level) are made
/// whole as before.
pub fn normal_chain(mut image: r_object_image::Image, bc: bool) -> r_object_image::Image {
	use r_object_image::PixelFormat;
	let single = image.format == PixelFormat::Rgba8 && image.levels.len() == 1 && image.depth <= 1 && image.layers <= 1 && image.levels[0].len() == image.width as usize * image.height as usize * 4;
	let Some(mut chain) = single.then(|| NormalChain::new(image.width, image.height, bc && !image.dxt5nm, false)).flatten() else {
		normal_mips(&mut image);
		return r_object_image::encode_bc5(&image).filter(|_| bc && !image.dxt5nm).unwrap_or(image);
	};
	let base = std::mem::take(&mut image.levels[0]);
	for row in base.chunks_exact(image.width as usize * 4) {
		chain.push(row);
	}
	chain.finish_like(image, base)
}

/// [`normal_chain`] of a first level that comes a row at a time: each level made from two rows of the
/// one above as normal_mips sums them (the unit normals of the first level's texels, renormalised
/// sums, alpha averaged), encoded as its rows come.
pub struct NormalChain {
	levels: Vec<r_object_image::LevelEncoder>,
	/// A row of the level above each level's next row reads with it, where it halves down
	pending: Vec<Option<Vec<[f32; 4]>>>,
	format: r_object_image::PixelFormat,
	keep_first: bool,
	width: u32,
	height: u32,
}

impl NormalChain {
	/// The chain of a `width` x `height` normal map, BC5 where `compress` and the size is whole blocks;
	/// `None` where normal_mips makes it otherwise (a side that does not halve evenly at some level).
	/// `keep_first`: the first level's rows are kept too (else the caller has them).
	pub fn new(width: u32, height: u32, compress: bool, keep_first: bool) -> Option<NormalChain> {
		use r_object_image::PixelFormat;
		let count = u32::BITS - width.max(height).max(1).leading_zeros();
		let dims = |level: u32| ((width >> level).max(1), (height >> level).max(1));
		let halves = (0..count).all(|level| {
			let (w, h) = dims(level);
			(w == 1 || w.is_multiple_of(2)) && (h == 1 || h.is_multiple_of(2))
		});
		if !halves {
			return None;
		}
		let format = if compress && width.is_multiple_of(4) && height.is_multiple_of(4) { PixelFormat::Bc5 } else { PixelFormat::Rgba8 };
		let levels = (0..count).map(|level| r_object_image::LevelEncoder::new(format, dims(level).0, dims(level).1)).collect();
		Some(NormalChain { levels, pending: vec![None; count as usize], format, keep_first: keep_first || format != PixelFormat::Rgba8, width, height })
	}

	/// Takes the first level's next row (`width` RGBA8 texels).
	pub fn push(&mut self, row: &[u8]) {
		if self.keep_first {
			self.levels[0].push(row);
		}
		let dims = |level: usize| (((self.width >> level).max(1)) as usize, ((self.height >> level).max(1)) as usize);
		let encode = |value: f32| ((value * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
		// unit normals and alpha in floats, as normal_mips reads the first level
		let mut row: Vec<[f32; 4]> = row
			.chunks_exact(4)
			.map(|p| {
				let x = p[0] as f32 / 127.5 - 1.0;
				let y = p[1] as f32 / 127.5 - 1.0;
				let z = (1.0 - x * x - y * y).max(0.0).sqrt();
				[x, y, z, p[3] as f32 / 255.0]
			})
			.collect();
		for level in 0..self.levels.len() - 1 {
			let ((w, h), (next_width, next_height)) = (dims(level), dims(level + 1));
			let (step_x, step_y) = (w / next_width, h / next_height);
			let rows = if step_y == 2 {
				match self.pending[level].take() {
					Some(first) => [first, row],
					None => {
						self.pending[level] = Some(row);
						return;
					}
				}
			} else {
				[row, Vec::new()]
			};
			// each texel the renormalised sum of the unit normals below it, alpha averaged: normal_mips' sums
			let next: Vec<[f32; 4]> = (0..next_width)
				.map(|x| {
					let mut sum = [0.0f32; 4];
					for below in &rows[..step_y] {
						for dx in 0..step_x {
							for (total, value) in sum.iter_mut().zip(below[x * step_x + dx]) {
								*total += value;
							}
						}
					}
					let length = (sum[0] * sum[0] + sum[1] * sum[1] + sum[2] * sum[2]).sqrt().max(1e-6);
					let count = (step_x * step_y) as f32;
					[sum[0] / length, sum[1] / length, sum[2] / length, sum[3] / count]
				})
				.collect();
			let bytes: Vec<u8> = next.iter().flat_map(|n| [encode(n[0]), encode(n[1]), encode(n[2]), (n[3].clamp(0.0, 1.0) * 255.0 + 0.5) as u8]).collect();
			self.levels[level + 1].push(&bytes);
			row = next;
		}
	}

	/// The image, once every row came: a decoded PNG's (`has_alpha`: r_object_image::PngRows::has_alpha).
	pub fn finish(self, has_alpha: bool) -> r_object_image::Image {
		let like = r_object_image::Image { has_alpha, ..r_object_image::Image::from_rgba8(1, 1, vec![0; 4]) };
		let like = r_object_image::Image { width: self.width, height: self.height, levels: Vec::new(), ..like };
		self.finish_like(like, Vec::new())
	}

	/// The image `like` describes with the levels made (`first`: its first level, where it was not kept).
	fn finish_like(self, mut like: r_object_image::Image, first: Vec<u8>) -> r_object_image::Image {
		let format = self.format;
		let mut made: Vec<Vec<u8>> = self.levels.into_iter().map(r_object_image::LevelEncoder::finish).collect();
		if format == r_object_image::PixelFormat::Rgba8 && !first.is_empty() {
			made[0] = first;
		}
		like.levels = made;
		if format == r_object_image::PixelFormat::Rgba8 {
			return like;
		}
		// as encode_bc5 marks a normal map's blocks
		r_object_image::Image { format, has_alpha: false, srgb: Some(false), dxt5nm: false, ..like }
	}
}

/// Which chain a texture's colour takes ([`super::Renderer::chain`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[doc(hidden)]
pub enum Colour {
	/// An image file's (`r_object_image::generate_mips_client`)
	ImageFile,
	/// A downloaded asset's: a box in linear light, stored as sRGB, BC7 where the device takes it (BC3's few steps left a material's
	/// colour up to 2 levels of 255 off)
	Asset,
	/// A material's downloaded colour map ([`material_key`]), built in or a MaterialVariant's: as an asset's, but each level the 1-3-3-1
	/// average of the one before, as a client's pictures show it (notes/materials.md "Sharpness and relief"). The same image on a
	/// Texture doesn't show it
	Material,
}

/// What [`mask_key`] puts before an EmissiveMask image's URI.
#[doc(hidden)]
pub const MASK_PREFIX: &str = "r-object-mask:";

/// What [`material_key`] puts before a material's colour map's URI.
#[doc(hidden)]
pub const MATERIAL_PREFIX: &str = "r-object-material:";

/// The texture key of a material's colour map (an asset; other content by its own URI): the image with a material's smaller levels
/// ([`Colour::Material`]), apart from the same image on a Decal or a mesh.
#[doc(hidden)]
pub fn material_key(uri: &str) -> String {
	let asset = matches!(r_object_assets::ContentId::parse(uri), Ok(r_object_assets::ContentId::Asset { .. }));
	if asset { format!("{MATERIAL_PREFIX}{uri}") } else { uri.to_string() }
}

/// What [`raw_key`] puts before the key of a map that is read uncompressed.
#[doc(hidden)]
pub const RAW_PREFIX: &str = "r-object-raw:";

/// The key of a map of a Decal, Texture or SurfaceAppearance whose ResampleMode is Pixelated: Decal.ResampleMode, "Pixelated mode uses
/// uncompressed texture assets to avoid compression artifacts." Only an asset's levels are block-compressed, so other keys stay as they are.
#[doc(hidden)]
pub fn raw_key(key: &str) -> String {
	let asset = matches!(r_object_assets::ContentId::parse(super::downloads::key_source(key)), Ok(r_object_assets::ContentId::Asset { .. }));
	if asset { format!("{RAW_PREFIX}{key}") } else { key.to_string() }
}

/// The texture key of a SurfaceAppearance's EmissiveMask image (an asset; other content by its own URI): the image
/// read as a single-channel map, its red box-filtered on the stored values into the smaller levels (BC4 where the device
/// takes it).
#[doc(hidden)]
pub fn mask_key(uri: &str) -> String {
	let asset = matches!(r_object_assets::ContentId::parse(uri), Ok(r_object_assets::ContentId::Asset { .. }));
	if asset { format!("{MASK_PREFIX}{uri}") } else { uri.to_string() }
}

/// `image`'s level 0 as an EmissiveMask's layer ([`mask_key`]): RGBA8, every smaller level box-filtered on the
/// stored values, BC4 of its red where the device takes block compression.
#[doc(hidden)]
pub fn mask_layer(mut image: r_object_image::Image, bc: bool) -> r_object_image::Image {
	image.levels.truncate(1);
	let mut layer = if image.format == r_object_image::PixelFormat::Rgba8 { image } else { r_object_image::to_rgba8(&image) };
	r_object_image::generate_mips(&mut layer);
	if bc { r_object_image::encode_bc4(&layer).unwrap_or(layer) } else { layer }
}

/// How an upload takes its levels ([`super::Renderer::plan`]).
#[derive(Clone, Copy, Debug)]
#[doc(hidden)]
pub enum Plan {
	/// An image file's colour, as a Roblox client builds it (made whole)
	Client,
	/// r_object_image::generate_mips_encoded's chain: its filter, space and format
	Chain(r_object_image::MipFilter, r_object_image::MipSpace, r_object_image::PixelFormat),
	/// [`normal_chain`], BC5 where the device takes it
	Normal(bool),
}

/// A chain made from its first level's rows as they are decoded.
#[doc(hidden)]
pub enum Rows {
	Chain(r_object_image::ChainEncoder),
	Normal(NormalChain),
}

impl Plan {
	/// The chain of a `width` x `height` first level coming a row at a time, where one takes rows.
	#[doc(hidden)]
	pub fn rows(self, width: u32, height: u32) -> Option<Rows> {
		match self {
			Plan::Client => None,
			Plan::Chain(filter, space, format) => r_object_image::ChainEncoder::new(width, height, filter, space, format, true).map(Rows::Chain),
			Plan::Normal(bc) => NormalChain::new(width, height, bc, true).map(Rows::Normal),
		}
	}
}

impl Rows {
	#[doc(hidden)]
	pub fn push(&mut self, row: &[u8]) {
		match self {
			Rows::Chain(chain) => chain.push(row),
			Rows::Normal(chain) => chain.push(row),
		}
	}

	#[doc(hidden)]
	pub fn finish(self, has_alpha: bool) -> r_object_image::Image {
		match self {
			Rows::Chain(chain) => chain.finish(has_alpha),
			Rows::Normal(chain) => chain.finish(has_alpha),
		}
	}
}

