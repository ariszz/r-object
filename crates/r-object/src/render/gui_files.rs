//! What a GUI image kept on disk holds (`<state dir>/guis/<r-interface build>-<code>/<key>.gui`, and the
//! content store's, render::guis): the premultiplied pixels r-interface drew, and the file layout.
//! build.rs hashes this file, r-object-image and their locked dependencies into
//! `R_OBJECT_GUI_CODE`, the folder's second half, so a build whose GUI images could differ never reads
//! another's; render::guis only finds, reads and uploads them.

use std::sync::Arc;

use anyhow::Result;

use super::gui_fit::Fit;
use super::gui_letters::{Letter, Letters};
use crate::scene::guis::Laid;

/// Where r-interface laid out the ViewportFrames whose worlds render::guis draws over a GUI's image, by their place in
/// [`crate::scene::guis::Gui::viewports`] (None: one it did not say of). Only from the image the frames' backgrounds are drawn
/// in, so a world is drawn on its own backdrop.
pub type Frames = Arc<[Option<Laid>]>;

/// Premultiplied, one level: a GUI is read texel by texel at its 4x MSAA sample positions, as a Roblox
/// client rasterises its content (gui.wgsl `gui_sample`, fixtures/world-guis.luau "sampling": no mips),
/// so a mip chain would be made, kept and uploaded for nothing (a third more bytes).
#[doc(hidden)]
pub fn gui_image(width: u32, height: u32, mut rgba: Vec<u8>) -> r_object_image::Image {
	for pixel in rgba.chunks_exact_mut(4) {
		let alpha = pixel[3] as u32;
		for value in &mut pixel[..3] {
			*value = ((*value as u32 * alpha + 127) / 255) as u8;
		}
	}
	r_object_image::Image::from_rgba8(width, height, rgba)
}

/// A GUI's image as the GPU takes it: premultiplied RGBA8 ([`gui_image`]; files of older builds held a
/// mip chain too, each level's rows padded to wgpu's copy alignment one level after another),
/// compressed (zstd) in pieces of [`GUI_CHUNK`] bytes. Kept so in memory and on disk (`<key>.gui`), a
/// frame's images go to the GPU by decompressing every piece on every core straight into one staging
/// buffer, then one copy per level ([`Renderer::upload_guis`]). A GUI clip's frames each draw new
/// images (13 animated telegraphs: 25 MB a frame with their mips): from PNGs, decoding them and making
/// their mips again for every frame took 10 ms of each 15 ms frame, two thirds of it the
/// premultiplying and the mips. Compressed, a frame's images take about what their PNGs did (a clip's
/// GUI stage holds up to 20 frames ahead).
pub struct GuiImage {
	#[doc(hidden)]
	pub width: u32,
	#[doc(hidden)]
	pub height: u32,
	#[doc(hidden)]
	pub levels: u32,
	/// Each piece's end in `compressed` (a piece decompresses to GUI_CHUNK bytes, the last to the rest)
	#[doc(hidden)]
	pub ends: Vec<u32>,
	pub(super) compressed: Vec<u8>,
	/// The fit it was drawn with, when not its key's own (content past the key's margins)
	#[doc(hidden)]
	pub fit: Option<Fit>,
	/// Where r-interface laid out the GUI's ViewportFrames in it ([`Frames`]); None from an r-interface that does not say, and
	/// for an image of nothing that marks them (what draws over a frame, a solid fill)
	#[doc(hidden)]
	pub frames: Option<Frames>,
	/// Its text's letters when it is a sheet of them ([`super::gui_letters::Sheet`]) and not the GUI's picture.
	#[doc(hidden)]
	pub letters: Option<Arc<Letters>>,
}

/// A `.gui` file: this, then width, height, levels and the number of pieces (u32, little-endian),
/// each piece's compressed length, then the pieces. Bumped to `RORGUI3` so pre-stamp cached GUI
/// images under older `R_OBJECT_GUI_CODE` folders are never reused for GUIs referencing local files.
const GUI_FILE_MAGIC: &[u8; 8] = b"RORGUI3\0";
const GUI_FILE_HEADER: usize = 24;
/// A file of an image with a fit of its own: after the header its scale (f32) and its margins (left, top, right, bottom: u32),
/// then as the others.
const GUI_FIT_MAGIC: &[u8; 8] = b"RORGUI4\0";
const GUI_FIT_HEADER: usize = GUI_FILE_HEADER + 20;
/// [`GUI_FILE_MAGIC`]'s and [`GUI_FIT_MAGIC`]'s files with where r-interface laid out the GUI's ViewportFrames: after the header
/// (and the fit) their number (u32), then each one's six words: 1 when it is known else 0, then x, y, width, height and
/// UIScale (f32); then as the others.
const GUI_FRAMES_MAGIC: &[u8; 8] = b"RORGUI5\0";
const GUI_FIT_FRAMES_MAGIC: &[u8; 8] = b"RORGUI6\0";
/// The words of one frame in a file.
const FRAME_WORDS: usize = 6;
/// The last byte of the magic of a file that holds a sheet of letters: after the header (the fit and the frames) the size of the
/// GUI's image and how many letters (u32), then each one's seven words (its place in the image as i32, its size, its place in the
/// sheet, 1 when it is solid).
const LETTERS_MAGIC: u8 = 1;
const LETTER_WORDS: usize = 7;
/// The decompressed bytes of a piece: a big image's pieces spread over the cores (one zstd frame each
/// left a frame's upload waiting 3-4 ms on its largest image).
#[doc(hidden)]
pub const GUI_CHUNK: usize = 512 << 10;

/// Rows padded to this for buffer-to-texture copies.
const ROW_ALIGNMENT: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;

impl GuiImage {
	/// Each level's (width, height, padded bytes per row, offset in the decompressed bytes), and their
	/// total size.
	#[doc(hidden)]
	pub fn layout(width: u32, height: u32, levels: u32) -> (Vec<(u32, u32, u32, u64)>, u64) {
		let mut offset = 0u64;
		let mut out = Vec::with_capacity(levels as usize);
		for level in 0..levels {
			let (w, h) = ((width >> level).max(1), (height >> level).max(1));
			let row = (w * 4).next_multiple_of(ROW_ALIGNMENT);
			out.push((w, h, row, offset));
			offset += row as u64 * h as u64;
		}
		(out, offset)
	}

	/// The size of the GUI's image: its own, unless it is a sheet of that image's letters.
	#[doc(hidden)]
	pub fn image_size(&self) -> (u32, u32) {
		self.letters.as_deref().map_or((self.width, self.height), |letters| (letters.image[0], letters.image[1]))
	}

	/// Its decompressed size.
	#[doc(hidden)]
	pub fn size(&self) -> u64 {
		Self::layout(self.width, self.height, self.levels).1
	}

	/// r-interface's straight-alpha pixels made ready for the GPU.
	#[doc(hidden)]
	pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Result<Self> {
		let image = gui_image(width, height, rgba);
		let levels = image.levels.len() as u32;
		let (layout, size) = Self::layout(width, height, levels);
		let mut padded = vec![0u8; size as usize];
		for ((w, h, row, offset), data) in layout.iter().zip(&image.levels) {
			let tight = *w as usize * 4;
			anyhow::ensure!(data.len() >= tight * *h as usize, "GUI image level smaller than {w}x{h}");
			for (y, line) in data.chunks_exact(tight).take(*h as usize).enumerate() {
				let start = *offset as usize + y * *row as usize;
				padded[start..start + tight].copy_from_slice(line);
			}
		}
		drop(image);
		let mut compressor = zstd::bulk::Compressor::new(1)?;
		let mut compressed = Vec::new();
		let mut ends = Vec::new();
		for piece in padded.chunks(GUI_CHUNK) {
			compressed.extend_from_slice(&compressor.compress(piece)?);
			ends.push(compressed.len() as u32);
		}
		Ok(Self { width, height, levels, ends, compressed, fit: None, frames: None, letters: None })
	}

	/// A `.gui` file's bytes, if it is one this build reads.
	#[doc(hidden)]
	pub fn from_file(bytes: &[u8]) -> Option<Self> {
		let mut magic: [u8; 8] = bytes.get(..8)?.try_into().ok()?;
		let lettered = magic[7] == LETTERS_MAGIC;
		if lettered {
			magic[7] = 0;
		}
		let (own_fit, laid) = match &magic {
			GUI_FILE_MAGIC => (false, false),
			GUI_FIT_MAGIC => (true, false),
			GUI_FRAMES_MAGIC => (false, true),
			GUI_FIT_FRAMES_MAGIC => (true, true),
			_ => return None,
		};
		let mut header = if own_fit { GUI_FIT_HEADER } else { GUI_FILE_HEADER };
		if bytes.len() < header {
			return None;
		}
		let word = |at: usize| bytes.get(at..at + 4).map(|word| u32::from_le_bytes(word.try_into().unwrap()));
		let frames = if laid {
			let count = word(header)? as usize;
			let start = header + 4;
			header = start.checked_add(count.checked_mul(FRAME_WORDS * 4)?)?;
			if bytes.len() < header {
				return None;
			}
			let frames: Vec<Option<Laid>> = (0..count)
				.map(|index| {
					let at = start + index * FRAME_WORDS * 4;
					let value = |slot: usize| f32::from_bits(word(at + slot * 4).unwrap_or(0));
					(word(at) == Some(1)).then(|| Laid { rect: [value(1), value(2), value(3), value(4)], scale: value(5) })
				})
				.collect();
			if frames.iter().flatten().any(|laid| !(laid.rect.iter().all(|side| side.is_finite()) && laid.scale.is_finite())) {
				return None;
			}
			Some(Frames::from(frames))
		} else {
			None
		};
		let letters = if lettered {
			let (image, count) = ([word(header)?, word(header + 4)?], word(header + 8)? as usize);
			let start = header + 12;
			header = start.checked_add(count.checked_mul(LETTER_WORDS * 4)?)?;
			if bytes.len() < header || image.contains(&0) {
				return None;
			}
			let letter = |index: usize| {
				let value = |slot: usize| word(start + (index * LETTER_WORDS + slot) * 4);
				Some(Letter { at: [value(0)? as i32, value(1)? as i32], size: [value(2)?, value(3)?], from: [value(4)?, value(5)?], solid: value(6)? == 1 })
			};
			Some(Arc::new(Letters { image, letters: (0..count).map(letter).collect::<Option<_>>()? }))
		} else {
			None
		};
		let (width, height, levels, pieces) = (word(8)?, word(12)?, word(16)?, word(20)? as usize);
		if width == 0 || height == 0 || levels == 0 || levels > 32 {
			return None;
		}
		let size = Self::layout(width, height, levels).1 as usize;
		if pieces != size.div_ceil(GUI_CHUNK) {
			return None;
		}
		let data = header + pieces * 4;
		let mut ends = Vec::with_capacity(pieces);
		let mut end = 0u32;
		for piece in 0..pieces {
			end = end.checked_add(word(header + piece * 4)?)?;
			ends.push(end);
		}
		// all of it: a file cut short, or longer than its pieces, is not one
		if bytes.len() != data + end as usize {
			return None;
		}
		let fit = if own_fit { Some(Fit { scale: f32::from_bits(word(24)?), margins: [word(28)?, word(32)?, word(36)?, word(40)?] }) } else { None };
		if fit.is_some_and(|fit| !(fit.scale.is_finite() && fit.scale > 0.0)) {
			return None;
		}
		let compressed = bytes[data..].to_vec();
		Some(Self { width, height, levels, ends, compressed, fit, frames, letters })
	}

	/// What a `.gui` file holds.
	#[doc(hidden)]
	pub fn file_bytes(&self) -> Vec<u8> {
		let frames = self.frames.as_deref().map_or(0, |frames| 4 + frames.len() * FRAME_WORDS * 4);
		let letters = self.letters.as_deref().map_or(0, |letters| 12 + letters.letters.len() * LETTER_WORDS * 4);
		let mut bytes = Vec::with_capacity(GUI_FIT_HEADER + frames + letters + self.ends.len() * 4 + self.compressed.len());
		bytes.extend_from_slice(match (self.fit.is_some(), self.frames.is_some()) {
			(false, false) => GUI_FILE_MAGIC,
			(true, false) => GUI_FIT_MAGIC,
			(false, true) => GUI_FRAMES_MAGIC,
			(true, true) => GUI_FIT_FRAMES_MAGIC,
		});
		if self.letters.is_some() {
			bytes[7] = LETTERS_MAGIC;
		}
		for word in [self.width, self.height, self.levels, self.ends.len() as u32] {
			bytes.extend_from_slice(&word.to_le_bytes());
		}
		if let Some(fit) = &self.fit {
			for word in std::iter::once(fit.scale.to_bits()).chain(fit.margins) {
				bytes.extend_from_slice(&word.to_le_bytes());
			}
		}
		if let Some(frames) = self.frames.as_deref() {
			bytes.extend_from_slice(&(frames.len() as u32).to_le_bytes());
			for laid in frames {
				let words = match laid {
					Some(Laid { rect: [x, y, width, height], scale }) => [1, x.to_bits(), y.to_bits(), width.to_bits(), height.to_bits(), scale.to_bits()],
					None => [0; FRAME_WORDS],
				};
				for word in words {
					bytes.extend_from_slice(&word.to_le_bytes());
				}
			}
		}
		if let Some(Letters { image, letters }) = self.letters.as_deref() {
			let words = letters.iter().flat_map(|letter| [letter.at[0] as u32, letter.at[1] as u32, letter.size[0], letter.size[1], letter.from[0], letter.from[1], u32::from(letter.solid)]);
			for word in image.iter().copied().chain([letters.len() as u32]).chain(words) {
				bytes.extend_from_slice(&word.to_le_bytes());
			}
		}
		let mut start = 0;
		for &end in &self.ends {
			bytes.extend_from_slice(&(end - start).to_le_bytes());
			start = end;
		}
		bytes.extend_from_slice(&self.compressed);
		bytes
	}

	/// Its pieces: (compressed bytes, where they go in its decompressed bytes).
	#[doc(hidden)]
	pub fn pieces(&self) -> impl Iterator<Item = (&[u8], usize)> {
		let starts = std::iter::once(0).chain(self.ends.iter().copied());
		starts.zip(self.ends.iter().copied()).enumerate().map(|(index, (start, end))| (&self.compressed[start as usize..end as usize], index * GUI_CHUNK))
	}

	/// Decompresses a piece into `target` (its place in a staging buffer), through ordinary memory:
	/// staging memory is write-combined, and zstd reads back what it wrote (each match copies earlier
	/// output), which straight into it took 9 s for a clip's GUIs.
	#[doc(hidden)]
	pub fn unpack(piece: &[u8], target: &mut [u8]) -> Result<()> {
		thread_local! {
			static SCRATCH: std::cell::RefCell<(Vec<u8>, Option<zstd::bulk::Decompressor<'static>>)> = const { std::cell::RefCell::new((Vec::new(), None)) };
		}
		SCRATCH.with_borrow_mut(|(scratch, decompressor)| {
			scratch.resize(GUI_CHUNK, 0);
			if decompressor.is_none() {
				*decompressor = Some(zstd::bulk::Decompressor::new()?);
			}
			let written = decompressor.as_mut().unwrap().decompress_to_buffer(piece, &mut scratch[..])?;
			anyhow::ensure!(written == target.len(), "GUI image piece of {written} bytes, expected {}", target.len());
			target.copy_from_slice(&scratch[..written]);
			Ok(())
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// An image of its key's own fit has the file it always had; one drawn with room of its own says so in its file.
	#[test]
	fn a_file_holds_the_fit_only_of_an_image_with_its_own() {
		let pixels: Vec<u8> = (0..6 * 4 * 4).map(|value| value as u8).collect();
		let mut image = GuiImage::from_rgba(6, 4, pixels).unwrap();
		let plain = image.file_bytes();
		assert!(plain.starts_with(b"RORGUI3\0"));
		assert_eq!(plain.len(), 24 + image.ends.len() * 4 + image.compressed.len());
		let read = GuiImage::from_file(&plain).unwrap();
		assert_eq!((read.fit, read.file_bytes() == plain), (None, true));

		image.fit = Some(Fit { scale: 0.75, margins: [1, 0, 3, 2] });
		let own = image.file_bytes();
		assert!(own.starts_with(b"RORGUI4\0"));
		let read = GuiImage::from_file(&own).unwrap();
		assert_eq!((read.width, read.height, read.fit), (6, 4, image.fit));
		assert_eq!((&read.ends, &read.compressed), (&image.ends, &image.compressed));
		// cut short anywhere, or with a scale that is none: not a file
		assert!((0..own.len()).all(|length| GuiImage::from_file(&own[..length]).is_none()));
		let mut broken = own.clone();
		broken[24..28].copy_from_slice(&f32::NAN.to_le_bytes());
		assert!(GuiImage::from_file(&broken).is_none());
	}

	/// An image that says where r-interface laid out its GUI's ViewportFrames keeps that in its file, the frames it did not
	/// say of as unknown, with or without a fit of its own.
	#[test]
	fn a_file_keeps_where_its_viewport_frames_were_laid_out() {
		let pixels: Vec<u8> = (0..6 * 4 * 4).map(|value| value as u8).collect();
		let mut image = GuiImage::from_rgba(6, 4, pixels).unwrap();
		image.frames = Some(Frames::from(vec![Some(Laid { rect: [140.0, 0.0, 120.0, 120.0], scale: 1.0 }), None, Some(Laid { rect: [420.5, 220.0, 120.0, 120.0], scale: 0.5 })]));
		for fit in [None, Some(Fit { scale: 0.75, margins: [1, 0, 3, 2] })] {
			image.fit = fit;
			let bytes = image.file_bytes();
			assert!(bytes.starts_with(if fit.is_some() { b"RORGUI6\0" } else { b"RORGUI5\0" }));
			let read = GuiImage::from_file(&bytes).unwrap();
			assert_eq!((read.fit, read.frames.as_deref(), read.file_bytes() == bytes), (fit, image.frames.as_deref(), true));
			assert_eq!((&read.ends, &read.compressed), (&image.ends, &image.compressed));
			assert!((0..bytes.len()).all(|length| GuiImage::from_file(&bytes[..length]).is_none()));
		}
		// a sheet of the GUI's letters: they and the size of its image, beside whatever else it keeps
		let letter = |x: i32, from: u32| Letter { at: [x, 7], size: [3, 4], from: [from, 3], solid: x < 0 };
		for fit in [None, image.fit] {
			let laid = image.frames.clone();
			for frames in [None, laid.clone()] {
				(image.fit, image.frames, image.letters) = (fit, frames, Some(Arc::new(Letters { image: [40, 30], letters: vec![letter(-2, 3), letter(5, 12)] })));
				let bytes = image.file_bytes();
				let read = GuiImage::from_file(&bytes).unwrap();
				assert_eq!((read.fit, read.frames.as_deref(), read.letters.as_deref(), read.image_size()), (fit, image.frames.as_deref(), image.letters.as_deref(), (40, 30)));
				assert_eq!((&read.ends, &read.compressed), (&image.ends, &image.compressed));
				assert!((0..bytes.len()).all(|length| GuiImage::from_file(&bytes[..length]).is_none()));
			}
			(image.frames, image.letters) = (laid, None);
		}
		// none of its frames laid out: still an image that says so
		image.frames = Some(Frames::from(vec![None]));
		assert_eq!(GuiImage::from_file(&image.file_bytes()).unwrap().frames.as_deref(), Some(&[None][..]));
	}
}
