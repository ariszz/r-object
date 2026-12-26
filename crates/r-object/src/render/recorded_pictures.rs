//! The pictures the recorded tests read. Several tests read one picture, so it is drawn once and kept; a picture is 2880 x 1620
//! pixels (18.7 MB) and there are over a hundred, which kept whole for the run's end took 2 GB. Each is packed in bands of rows,
//! a reader unpacks the bands it looks at, and only the last ones read stay ([`MOST`]): the tests of one picture run close
//! together, and one asked for after it has gone is drawn again.

use std::cell::OnceCell;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The rows packed together: a point's 4 x 4 pixels take one band or two.
const BAND: usize = 16;
/// The most bytes of packed pictures kept: about 25 of them, more than any module has.
const MOST: usize = 64 << 20;

/// Held while a picture of the recordings' size is drawn, or a test draws clips that keep their shadows: the GPU draws them one
/// after another whoever asks, and each takes 0.3 GB and more of its own beside the targets renderers share.
#[doc(hidden)]
pub fn one_at_a_time() -> MutexGuard<'static, ()> {
	static DRAWING: Mutex<()> = Mutex::new(());
	DRAWING.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Packed {
	width: usize,
	height: usize,
	bands: Vec<Box<[u8]>>,
	/// The maps it was drawn without, as the render named them
	missing: Vec<String>,
}

impl Packed {
	fn of(rgba: &[u8], width: u32, missing: Vec<String>) -> Self {
		let width = width as usize;
		assert!(width > 0 && rgba.len().is_multiple_of(width * 4));
		let mut compressor = zstd::bulk::Compressor::new(1).expect("a compressor");
		let bands = rgba.chunks(BAND * width * 4).map(|band| compressor.compress(band).expect("a packed band").into_boxed_slice()).collect();
		Self { width, height: rgba.len() / (width * 4), bands, missing }
	}

	fn bytes(&self) -> usize {
		self.bands.iter().map(|band| band.len()).sum()
	}
}

/// A kept picture as one test reads it, its rows unpacked as they are looked at.
#[doc(hidden)]
pub struct Picture {
	packed: Arc<Packed>,
	bands: Vec<OnceCell<Vec<u8>>>,
}

impl Picture {
	/// A picture that one test alone reads, nothing missing.
	#[doc(hidden)]
	pub fn of(rgba: &[u8], width: u32) -> Self {
		let bands = rgba.chunks(BAND * width as usize * 4).map(|band| OnceCell::from(band.to_vec())).collect();
		Self { packed: Arc::new(Packed { width: width as usize, height: rgba.len() / (width as usize * 4), bands: Vec::new(), missing: Vec::new() }), bands }
	}

	fn open(packed: Arc<Packed>) -> Self {
		let bands = packed.bands.iter().map(|_| OnceCell::new()).collect();
		Self { packed, bands }
	}

	pub(super) fn missing(&self) -> &[String] {
		&self.packed.missing
	}

	/// In pixels
	pub(super) fn size(&self) -> (usize, usize) {
		(self.packed.width, self.packed.height)
	}

	/// The pixel at column `x` of row `y`: red, green, blue, alpha.
	#[doc(hidden)]
	pub fn at(&self, x: usize, y: usize) -> [u8; 4] {
		let width = self.packed.width;
		assert!(x < width && y < self.packed.height, "({x}, {y}) of {width} x {}", self.packed.height);
		let band = self.bands[y / BAND].get_or_init(|| zstd::bulk::decompress(&self.packed.bands[y / BAND], BAND * width * 4).expect("a band packed here"));
		let at = (y % BAND * width + x) * 4;
		[band[at], band[at + 1], band[at + 2], band[at + 3]]
	}

	/// The mean of the 4 x 4 pixels round a point, per channel.
	#[doc(hidden)]
	pub fn level(&self, at: [usize; 2]) -> [f32; 3] {
		self.mean(at, 4)
	}

	/// The mean of the `side` x `side` pixels round a point, per channel.
	#[doc(hidden)]
	pub fn mean(&self, [x, y]: [usize; 2], side: usize) -> [f32; 3] {
		let mut sums = [0.0f32; 3];
		for index in 0..side * side {
			let pixel = self.at(x - side / 2 + index % side, y - side / 2 + index / side);
			for (sum, level) in sums.iter_mut().zip(pixel) {
				*sum += level as f32;
			}
		}
		sums.map(|sum| sum / (side * side) as f32)
	}
}

/// The pictures kept, by their place's address, the last read last.
struct Shelf {
	pictures: Mutex<Vec<(usize, Arc<Packed>)>>,
	/// The most bytes of them kept
	most: usize,
}

impl Shelf {
	const fn new(most: usize) -> Self {
		Self { pictures: Mutex::new(Vec::new()), most }
	}

	/// The picture of `place`, if it is kept still.
	fn find(&self, place: usize) -> Option<Arc<Packed>> {
		let mut pictures = self.pictures.lock().unwrap_or_else(PoisonError::into_inner);
		let index = pictures.iter().position(|(at, _)| *at == place)?;
		let found = pictures.remove(index);
		pictures.push(found);
		pictures.last().map(|(_, packed)| packed.clone())
	}

	/// Keeps `packed`, and lets go of those read longest ago past the budget.
	fn keep(&self, place: usize, packed: Arc<Packed>) {
		let mut pictures = self.pictures.lock().unwrap_or_else(PoisonError::into_inner);
		pictures.push((place, packed));
		while pictures.len() > 1 && pictures.iter().map(|(_, packed)| packed.bytes()).sum::<usize>() > self.most {
			pictures.remove(0);
		}
	}
}

/// A picture's place among the kept ones: a static's, so its address is its own for the whole run.
#[doc(hidden)]
pub struct Place {
	/// Held while it is drawn: tests that ask for it together draw it once
	drawing: Mutex<()>,
}

impl Place {
	#[doc(hidden)]
	pub const fn new() -> Self {
		Self { drawing: Mutex::new(()) }
	}

	/// The picture kept here, or drawn now by `draw` (its RGBA pixels, their width and what was missing).
	#[doc(hidden)]
	pub fn picture(&'static self, draw: impl FnOnce() -> (Vec<u8>, u32, Vec<String>)) -> Picture {
		static KEPT: Shelf = Shelf::new(MOST);
		self.picture_on(&KEPT, draw)
	}

	fn picture_on(&'static self, shelf: &Shelf, draw: impl FnOnce() -> (Vec<u8>, u32, Vec<String>)) -> Picture {
		let place = std::ptr::from_ref(self) as usize;
		// (a test that failed while it drew has kept nothing: the next one draws)
		let _one = self.drawing.lock().unwrap_or_else(PoisonError::into_inner);
		let packed = shelf.find(place).unwrap_or_else(|| {
			let (rgba, width, missing) = draw();
			let packed = Arc::new(Packed::of(&rgba, width, missing));
			shelf.keep(place, packed.clone());
			packed
		});
		Picture::open(packed)
	}
}

/// Every pixel of a kept picture is the one drawn, its last band shorter than the others; it is drawn once while it is kept,
/// and again once later ones have taken its room.
#[test]
fn a_kept_picture_holds_every_pixel_drawn() {
	static PLACES: [Place; 3] = [const { Place::new() }; 3];
	let (width, height) = (61u32, BAND * 3 + 5);
	// (noise, which does not pack: two of them are over the shelf's budget)
	let mut seed = 0x9e37_79b9u32;
	let drawn: Vec<u8> = std::iter::repeat_with(|| {
		seed ^= seed << 13;
		seed ^= seed >> 17;
		seed ^= seed << 5;
		(seed >> 11) as u8
	})
	.take(width as usize * height * 4)
	.collect();
	let shelf = Shelf::new(drawn.len() * 5 / 2);
	let draws = std::cell::Cell::new([0; 3]);
	let ask = |index: usize| {
		PLACES[index].picture_on(&shelf, || {
			let mut counted = draws.get();
			counted[index] += 1;
			draws.set(counted);
			(drawn.clone(), width, vec![format!("map {index}")])
		})
	};
	for _ in 0..2 {
		let picture = ask(0);
		assert_eq!((picture.size(), picture.missing()), ((width as usize, height), &["map 0".to_owned()][..]));
		for (index, want) in drawn.chunks(4).enumerate() {
			assert_eq!(picture.at(index % width as usize, index / width as usize), want, "pixel {index}");
		}
		let mean = |channel: usize| (0..16).map(|index| drawn[((20 + index / 4) * width as usize + 30 + index % 4) * 4 + channel] as f32).sum::<f32>() / 16.0;
		assert_eq!(picture.level([32, 22]), [mean(0), mean(1), mean(2)]);
	}
	assert_eq!(draws.get(), [1, 0, 0]);
	// two fit; the third takes the room of the one read longest ago, which is then drawn again
	for index in [1, 0, 2, 0, 1] {
		assert_eq!(ask(index).missing(), [format!("map {index}")]);
	}
	assert_eq!(draws.get(), [1, 2, 1]);
}
