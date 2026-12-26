//! The letters of a world GUI's text one by one, from what r-interface leaves beside a picture it drew through files: each
//! glyph's bitmap (`glyphs.json`, `glyphs.png`) and where every line puts its glyphs (`scene.json`).
//!
//! A client draws a letter in the world as a quad of its own: its bitmap and a clear texel round it, filtered at the pixel's
//! centre and blended over the letters before it. Read from one flat picture of the text instead, letters that touch or overlap
//! are mixed before the filter: with few texels to a letter, most of their edges are off (0.751 client, scene board world-text
//! ppu-5: 875 pixels more than 0.02 of the letters' opacity off as one picture, none as quads; font-Bangers 11 and 0,
//! font-PermanentMarker 12 and 0). Its strokes (a UIStroke's, a rich `<stroke>`'s) are quads of their bitmaps before all the
//! letters (uistroke-half-transparent 44 and 0), and a `<mark>`, an underline or a strikethrough is a solid quad of its rect,
//! whose edges are geometry (rich-mark 155 and 0, rich-underline-strike 8 and 0).
//!
//! [`Page::sheet`] rebuilds r-interface's picture from the letters it read, and gives them only when that is the picture: text
//! with anything else to it (a gradient, a TextStroke, a turned or cut label, a colour glyph) stays one image.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

/// One letter of a GUI's text: its bitmap's place in the GUI's image and in the sheet of letters, texels. A `solid` one is a rect in
/// the image and one texel of the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub struct Letter {
	pub at: [i32; 2],
	pub size: [u32; 2],
	pub from: [u32; 2],
	pub solid: bool,
}

/// The letters of a GUI's text, in the order they are drawn, and the size of the image they lie in.
#[derive(Clone, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub struct Letters {
	pub image: [u32; 2],
	pub letters: Vec<Letter>,
}

/// A picture of every different letter apart (straight alpha), and where the letters of a GUI are in it.
pub struct Sheet {
	#[doc(hidden)]
	pub width: u32,
	#[doc(hidden)]
	pub height: u32,
	#[doc(hidden)]
	pub rgba: Vec<u8>,
	#[doc(hidden)]
	pub letters: Letters,
}

/// The clear texel round a letter's bitmap that its quad covers.
#[doc(hidden)]
pub const PAD: u32 = 1;
/// The clear texels round each letter of a sheet: the quad's own, and what a pixel reads whose centre lies past the quad.
const GUTTER: u32 = PAD + 2;
/// The sheet's least width: a row of letters of an ordinary size.
const SHEET_WIDTH: u32 = 512;
/// How far apart (of 255) the rebuilt picture and r-interface's may be: each rounds what it blends.
const SAME: i32 = 3;
/// The most a stroke reaches past its glyph, device pixels (r-interface's TEXT_STROKE_REACH).
const STROKE_REACH: f64 = 25.5;

struct Glyph {
	/// Its bitmap in the page.
	from: [usize; 2],
	size: [usize; 2],
	/// From the pen to the bitmap's left edge, and from the baseline up to its top.
	left: i32,
	top: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Shape {
	Glyph(usize),
	/// A solid rect of this size.
	Solid([usize; 2]),
}

struct Placed {
	shape: Shape,
	/// The line it is in, its left edge, and its top's height over that line's baseline.
	line: usize,
	x: i32,
	rise: i32,
	color: [u8; 3],
	alpha: u8,
}

struct Line {
	/// The row nearest its top.
	top: i32,
	height: i32,
}

/// One label's text: what it is drawn of, in order.
struct Text {
	/// Which of the GUIs in the picture it is in.
	gui: usize,
	lines: Vec<Line>,
	placed: Vec<Placed>,
}

/// The letters of everything r-interface drew in one picture.
pub(super) struct Page {
	width: usize,
	coverage: Vec<u8>,
	/// A row of the widest solid rect.
	solid: Vec<u8>,
	glyphs: Vec<Glyph>,
	texts: Vec<Text>,
}

fn number(value: &Value) -> f64 {
	value.as_f64().unwrap_or(0.0)
}

fn whole(value: f64) -> f64 {
	(value + 0.5).floor()
}

/// A colour's channel or an opacity in 8 bits, as r-interface rounds it (its render/text.rs `byte`).
fn byte(value: f64) -> u8 {
	(value * 256.0).floor().clamp(0.0, 255.0) as u8
}

fn color(value: &Value) -> Option<[u8; 3]> {
	value.is_array().then(|| std::array::from_fn(|channel| byte(number(&value[channel]))))
}

/// How much of `value` shows, 0 to 1.
fn opacity(value: &Value) -> f64 {
	1.0 - number(&value["transparency"])
}

/// The width r-interface draws a stroke's glyphs with (its glyphs.rs `text_stroke_radius`).
fn stroke_width(stroke: &Value, scale: f64) -> f64 {
	let single = |value: f64| value as f32 as f64;
	let tenths = single(single(single(number(&stroke["thickness"])) * 10.0) * single(scale));
	((tenths.floor() / 10.0 * 64.0).floor() / 64.0).min(STROKE_REACH)
}

/// The size in pixels of a font at `ppem`, and its baseline below its line's top (r-interface's render/text.rs `font_size`, `ascent`).
fn metrics(font: &Value, ppem: f64) -> (f64, f64) {
	let (ascender, em) = (number(&font["ascender"]), font["unitsPerEm"].as_f64().unwrap_or(1.0));
	let span = ascender - number(&font["descender"]);
	let units = font["sizeUnits"].as_f64().unwrap_or(span);
	(whole(ppem * units / em) - 1.0, whole(ascender * ppem / em * units / (span + number(&font["lineGap"]))))
}

/// Every glyph's place in [`Page::glyphs`], by its font, size, number and stroke width, and its style.
type Index<'a> = HashMap<([u64; 4], &'a str), usize>;

impl Page {
	/// What r-interface left in `out`; None from one that writes no letters, or of a picture without any.
	pub(super) fn read(out: &Path) -> Option<Self> {
		let json = |name: &str| serde_json::from_slice::<Value>(&std::fs::read(out.join(name)).ok()?).ok();
		let atlas = json("glyphs.json")?;
		let (width, height, rgba) = crate::output::decode_png(&out.join("glyphs.png")).ok()?;
		let coverage = rgba.chunks_exact(4).map(|texel| texel[3]).collect();
		Self::of(&json("scene.json")?, &atlas, [width, height], coverage)
	}

	fn of(scene: &Value, atlas: &Value, [width, height]: [u32; 2], coverage: Vec<u8>) -> Option<Self> {
		let mut glyphs = Vec::new();
		let mut index = Index::new();
		for glyph in atlas["glyphs"].as_array()? {
			let (key, side) = (&glyph["key"], |name: &str| glyph[name].as_u64().unwrap_or(0) as usize);
			let (from, size) = ([side("x"), side("y")], [side("w"), side("h")]);
			if from[0] + size[0] > width as usize || from[1] + size[1] > height as usize {
				continue;
			}
			index.insert(([key[0].as_u64()?, number(&key[1]).to_bits(), key[2].as_u64()?, number(&key[3]).to_bits()], key[4].as_str().unwrap_or("")), glyphs.len());
			glyphs.push(Glyph { from, size, left: number(&glyph["left"]) as i32, top: number(&glyph["top"]) as i32 });
		}
		let viewport = &scene["viewport"];
		let scale = viewport["glyphScale"].as_f64().or_else(|| viewport["scale"].as_f64()).unwrap_or(1.0);
		let labels = scene["nodes"].as_array()?.iter().filter(|node| node["visible"] != false && node["text"].is_object());
		let texts: Vec<Text> = labels.filter_map(|node| Text::of(node, &scene["fonts"], scale, &index, &glyphs)).collect();
		let widths = texts.iter().flat_map(|text| &text.placed).map(|placed| if let Shape::Solid(size) = placed.shape { size[0] } else { 0 });
		let widest = widths.max()?;
		Some(Self { width: width as usize, coverage, solid: vec![255; widest], glyphs, texts })
	}

	fn size(&self, shape: Shape) -> [usize; 2] {
		match shape {
			Shape::Glyph(glyph) => self.glyphs[glyph].size,
			Shape::Solid(size) => size,
		}
	}

	/// The rows of a shape that lie in a picture of `rows` rows with its top at `y`, each with the row it lies in.
	fn rows(&self, shape: Shape, y: i32, rows: i32) -> impl Iterator<Item = (i32, &[u8])> {
		let [across, down] = self.size(shape);
		let start = move |row: usize| match shape {
			Shape::Glyph(glyph) => (self.glyphs[glyph].from[1] + row) * self.width + self.glyphs[glyph].from[0],
			Shape::Solid(_) => 0,
		};
		let texels = if matches!(shape, Shape::Glyph(_)) { &self.coverage } else { &self.solid };
		(0..down).map(move |row| (y + row as i32, row)).filter(move |(at, _)| (0..rows).contains(at)).map(move |(at, row)| (at, &texels[start(row)..][..across]))
	}

	/// The letters in the picture `rgba` (straight alpha) that r-interface drew of its GUI `gui` with its corner at `corner`, if they
	/// are all of it.
	pub(super) fn sheet(&self, gui: usize, corner: [u32; 2], [width, height]: [u32; 2], rgba: &[u8]) -> Option<Sheet> {
		let corner = corner.map(|side| side as i32);
		let size = [width as i32, height as i32];
		let mut found: Vec<(&Placed, [i32; 2])> = Vec::new();
		for text in self.texts.iter().filter(|text| text.gui == gui) {
			let baselines: Vec<Option<i32>> = (0..text.lines.len()).map(|line| self.baseline(text, line, corner, size, rgba)).collect::<Option<_>>()?;
			found.extend(text.placed.iter().filter_map(|placed| Some((placed, [placed.x - corner[0], baselines[placed.line]? - placed.rise]))));
		}
		(!found.is_empty() && self.rebuilds(&found, size, rgba)).then(|| self.pack(&found, [width, height]))
	}

	/// The row of a line's baseline in a picture: of those where the picture shows everything the line is drawn of, the one where it
	/// shows the least else there and the least of the line lies past it. (Its font says it too, by rules that are r-interface's.)
	/// Some(None) for a line wholly past the picture; None when the picture shows the line nowhere.
	fn baseline(&self, text: &Text, line: usize, corner: [i32; 2], [columns, rows]: [i32; 2], rgba: &[u8]) -> Option<Option<i32>> {
		// what the picture shows less twice what is the line's own (what of the line it does not show counts as much as what it shows
		// besides, but for a sum that is the same for every row), and whether any of the line is in it
		let besides = |baseline: i32| -> Option<(i64, bool)> {
			let (mut besides, mut seen) = (0i64, false);
			for placed in text.placed.iter().filter(|placed| placed.line == line) {
				for (at, coverage) in self.rows(placed.shape, baseline - placed.rise, rows) {
					for (across, &coverage) in (placed.x - corner[0]..).zip(coverage).filter(|(across, _)| (0..columns).contains(across)) {
						let own = coverage as i32 * placed.alpha as i32 / 255;
						let shown = rgba[(at * columns + across) as usize * 4 + 3] as i32;
						if own > shown + SAME {
							return None;
						}
						besides += i64::from(shown - 2 * own);
						seen = true;
					}
				}
			}
			Some((besides, seen))
		};
		let Line { top, height } = text.lines[line];
		let first = top - corner[1] - height / 2;
		let shown = (first..=first + height * 5 / 2).filter_map(|baseline| besides(baseline).map(|(besides, seen)| (besides, seen.then_some(baseline))));
		shown.min_by_key(|(besides, _)| *besides).map(|(_, baseline)| baseline)
	}

	/// Whether `letters` one over the other are the picture `rgba`, every texel of it.
	fn rebuilds(&self, letters: &[(&Placed, [i32; 2])], [columns, rows]: [i32; 2], rgba: &[u8]) -> bool {
		// (premultiplied)
		let mut built = vec![[0u8; 4]; (columns * rows) as usize];
		for (placed, [x, y]) in letters {
			for (at, coverage) in self.rows(placed.shape, *y, rows) {
				for (across, &coverage) in (*x..).zip(coverage).filter(|(across, _)| (0..columns).contains(across)) {
					let own = coverage as u32 * placed.alpha as u32;
					let texel = &mut built[(at * columns + across) as usize];
					for (channel, value) in texel.iter_mut().enumerate() {
						let color = placed.color.get(channel).map_or(255, |&color| color as u32);
						*value = ((color * own + *value as u32 * (255 * 255 - own) + 32_512) / (255 * 255)) as u8;
					}
				}
			}
		}
		built.iter().zip(rgba.chunks_exact(4)).all(|(built, shown)| {
			let alpha = shown[3] as i32;
			(built[3] as i32 - alpha).abs() <= SAME && (0..3).all(|channel| (built[channel] as i32 - (shown[channel] as i32 * alpha + 127) / 255).abs() <= SAME)
		})
	}

	/// Every different letter once in a picture of its own, in rows.
	fn pack(&self, found: &[(&Placed, [i32; 2])], image: [u32; 2]) -> Sheet {
		// (a rect of a colour is one texel of it, whatever its size)
		let held = |shape: Shape| if matches!(shape, Shape::Solid(_)) { Shape::Solid([1, 1]) } else { shape };
		let room = |shape: Shape| self.size(held(shape)).map(|side| side as u32 + 2 * GUTTER);
		let width = found.iter().map(|(placed, _)| room(placed.shape)[0]).max().unwrap_or(0).max(SHEET_WIDTH);
		let mut kept: HashMap<(Shape, [u8; 3], u8), [u32; 2]> = HashMap::new();
		let (mut next, mut tallest) = ([0u32; 2], 0u32);
		let mut letters = Vec::with_capacity(found.len());
		let mut different = Vec::new();
		for &(placed, at) in found {
			let [w, h] = room(placed.shape);
			let from = *kept.entry((held(placed.shape), placed.color, placed.alpha)).or_insert_with(|| {
				if next[0] + w > width {
					next = [0, next[1] + tallest];
					tallest = 0;
				}
				let from = next.map(|side| side + GUTTER);
				next[0] += w;
				tallest = tallest.max(h);
				different.push((placed, from));
				from
			});
			letters.push(Letter { at, size: self.size(placed.shape).map(|side| side as u32), from, solid: matches!(placed.shape, Shape::Solid(_)) });
		}
		let height = next[1] + tallest;
		let mut rgba = vec![0u8; (width * height * 4) as usize];
		for (placed, [x, y]) in different {
			for (at, coverage) in self.rows(held(placed.shape), y as i32, height as i32) {
				let start = (at as usize * width as usize + x as usize) * 4;
				for (texel, &coverage) in rgba[start..].chunks_exact_mut(4).zip(coverage) {
					texel[..3].copy_from_slice(&placed.color);
					texel[3] = ((coverage as u32 * placed.alpha as u32 + 127) / 255) as u8;
				}
			}
		}
		Sheet { width, height, rgba, letters: Letters { image, letters } }
	}
}

impl Text {
	/// What a label's text is drawn of, in r-interface's order (its render/text.rs `quads_memo`): the marks, the strokes round every
	/// letter, those of rich `<stroke>`s, the letters, then the lines under and through them. What this leaves out, the picture says
	/// ([`Page::sheet`]).
	fn of(node: &Value, fonts: &Value, scale: f64, index: &Index, glyphs: &[Glyph]) -> Option<Self> {
		// (RObjectGui<number>, r_interface.rs `atlas_dom`)
		let gui: usize = node["path"].as_str()?.split('.').find_map(|name| name.strip_prefix("RObjectGui")?.parse().ok())?;
		let text = &node["text"];
		let quarters = text["subpixel"].as_f64() == Some(4.0);
		let around: Vec<&Value> = node["strokes"].as_array().into_iter().flatten().filter(|stroke| stroke["mode"] == "Contextual").collect();
		let own = color(&text["color"]).unwrap_or([255; 3]);
		let paint = |run: &Value| (color(&run["color"]).unwrap_or(own), byte(opacity(run) * opacity(text)));
		let mut lines = Vec::new();
		let mut strokes: Vec<Vec<Placed>> = around.iter().map(|_| Vec::new()).collect();
		let (mut marks, mut tagged, mut letters, mut over) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
		let run_of = |glyph: &Value| glyph[4].as_u64().map_or(usize::MAX, |run| run as usize);
		for (at, line) in text["lines"].as_array()?.iter().enumerate() {
			let pen = line["px"].as_f64().unwrap_or_else(|| whole(number(&line["x"])));
			lines.push(Line { top: whole(number(&line["top"])) as i32, height: number(&line["height"]).ceil() as i32 });
			let entries = line["glyphs"].as_array()?;
			for glyph in entries {
				let x = number(&glyph[2]);
				// (quarter-pixel text: the whole pixel under the pen, its bitmap drawn at the quarter)
				let (x, quarter) = if quarters { ((x + 0.125).floor(), ["q0", "q1", "q2", "q3"][(((x - x.floor()) * 4.0 + 0.5).floor() as usize) & 3]) } else { (whole(x), "") };
				let run = &text["runs"][run_of(glyph)];
				let (font, id) = (glyph[0].as_u64()?, glyph[1].as_u64()?);
				// (a space has no bitmap; one missing for another reason leaves the picture not rebuilt)
				let place = |out: &mut Vec<Placed>, width: f64, join: &str, (color, alpha): ([u8; 3], u8)| {
					let style = if join.is_empty() || quarter.is_empty() { format!("{join}{quarter}") } else { format!("{join}+{quarter}") };
					let found = index.get(&([font, number(&glyph[3]).to_bits(), id, width.to_bits()], style.as_str()));
					if let Some(&found) = found.filter(|&&found| alpha > 0 && !glyphs[found].size.contains(&0)) {
						out.push(Placed { shape: Shape::Glyph(found), line: at, x: (pen + x) as i32 + glyphs[found].left, rise: glyphs[found].top, color, alpha });
					}
				};
				let stroke = |out: &mut Vec<Placed>, stroke: &Value| {
					let join = match stroke["joins"].as_str().unwrap_or("").to_ascii_lowercase().as_str() {
						"miter" => "miter",
						"bevel" => "bevel",
						_ => "",
					};
					let width = stroke_width(stroke, scale);
					if width > 0.0 {
						place(out, width, join, (color(&stroke["color"]).unwrap_or([0; 3]), byte(opacity(stroke))));
					}
				};
				if run["stroke"].is_object() {
					stroke(&mut tagged, &run["stroke"]);
				} else {
					strokes.iter_mut().zip(&around).for_each(|(out, around)| stroke(out, around));
				}
				place(&mut letters, 0.0, "", paint(run));
			}
			for segment in line["runs"].as_array().into_iter().flatten() {
				let (number_of, left, right) = (segment[0].as_u64()? as usize, number(&segment[1]), number(&segment[2]));
				let run = &text["runs"][number_of];
				let Some(glyph) = entries.iter().find(|&glyph| run_of(glyph) == number_of).or(entries.first()) else {
					continue;
				};
				let (size, ascent) = metrics(&fonts[glyph[0].as_u64()? as usize], number(&glyph[3]));
				let thickness = (size / scale / 20.0 - 1e-9).ceil() * scale;
				// (`down` from the line's top)
				let solid = |down: f64, height: f64, (color, alpha): ([u8; 3], u8)| {
					let shape = Shape::Solid([(right - left).max(0.0) as usize, height as usize]);
					(right > left && alpha > 0).then_some(Placed { shape, line: at, x: (pen + left) as i32, rise: (ascent - down) as i32, color, alpha })
				};
				if run["mark"].is_object() {
					marks.extend(solid(0.0, size, (color(&run["mark"]["color"]).unwrap_or([0; 3]), byte(opacity(&run["mark"])))));
				}
				if run["underline"] == true {
					let height = thickness.floor().max(1.0);
					over.extend(solid(size - height, height, paint(run)));
				}
				if run["strike"] == true {
					over.extend(solid((size / 2.0).ceil() + 1.0, thickness.ceil().max(1.0), paint(run)));
				}
			}
		}
		let placed: Vec<Placed> = marks.into_iter().chain(strokes.into_iter().flatten()).chain(tagged).chain(letters).chain(over).collect();
		(!placed.is_empty()).then_some(Self { gui, lines, placed })
	}
}

#[cfg(test)]
mod tests {
	use serde_json::json;

	use super::*;

	/// Two letters of 3 x 4 texels whose edge columns are half covered in a line of `runs`, the first of 6 px and at the pen, `second`
	/// after it; `segments` says where in the line each run is.
	fn page(runs: Value, second: Value, segments: Value) -> Page {
		let bitmap = [128, 255, 128].repeat(4);
		let glyph = |width: f64, style: &str| json!({ "key": [0, 6.0, 7, width, style], "x": 0, "y": 0, "w": 3, "h": 4, "left": 1, "top": 4 });
		let text = json!({ "color": [1, 1, 1], "transparency": 0, "subpixel": 4, "runs": runs, "lines": [{ "px": 10, "top": 20.5, "height": 8, "runs": segments, "glyphs": [[0, 7, 0, 6.0], second] }] });
		let fonts = json!([{ "ascender": 750, "descender": -250, "unitsPerEm": 1000 }]);
		let nodes = json!([{ "path": "CoreGui.RObjectGui2.Cell" }, { "path": "CoreGui.RObjectGui2.Cell.Canvas.Label", "text": text }]);
		Page::of(&json!({ "nodes": nodes, "fonts": fonts, "viewport": { "scale": 1 } }), &json!({ "glyphs": [glyph(0.0, "q0"), glyph(2.0, "miter+q0")] }), [3, 4], bitmap).unwrap()
	}

	/// r-interface's picture of `letters` (their columns), its corner at (8, 16) of what it drew: 12 x 12, the letters' tops in row 7.
	fn picture(letters: &[(i32, [u8; 3])]) -> Vec<u8> {
		let mut premultiplied = vec![[0.0f64; 4]; 144];
		for (x, color) in letters {
			for row in 7..11 {
				for (column, coverage) in [128.0, 255.0, 128.0].into_iter().enumerate() {
					let texel = &mut premultiplied[row * 12 + *x as usize + column];
					for (channel, value) in texel.iter_mut().enumerate() {
						let own = color.get(channel).map_or(1.0, |&color| color as f64 / 255.0);
						*value = own * coverage / 255.0 + *value * (1.0 - coverage / 255.0);
					}
				}
			}
		}
		let straight = |texel: &[f64; 4]| -> [u8; 4] { std::array::from_fn(|channel| (if channel < 3 { texel[channel] / texel[3].max(1e-9) } else { texel[3] } * 255.0).round() as u8) };
		premultiplied.iter().flat_map(straight).collect()
	}

	/// The texel of a sheet `across` from a letter's corner.
	fn texel(sheet: &Sheet, letter: &Letter, across: u32) -> [u8; 4] {
		sheet.rgba[((letter.from[1] * sheet.width + letter.from[0] + across) * 4) as usize..][..4].try_into().unwrap()
	}

	const WHITE: [u8; 3] = [255; 3];

	/// Letters that overlap in the picture come apart, each at its place in it, the same letter once in the sheet with clear texels
	/// round it.
	#[test]
	fn letters_come_apart_where_they_overlap() {
		let page = page(json!([]), json!([0, 7, 2, 6.0]), json!([]));
		let sheet = page.sheet(2, [8, 16], [12, 12], &picture(&[(3, WHITE), (5, WHITE)])).unwrap();
		let letter = |x| Letter { at: [x, 7], size: [3, 4], from: [GUTTER, GUTTER], solid: false };
		assert_eq!(sheet.letters, Letters { image: [12, 12], letters: vec![letter(3), letter(5)] });
		assert_eq!((sheet.width, sheet.height), (SHEET_WIDTH, 4 + 2 * GUTTER));
		let alpha = |x: u32, y: u32| sheet.rgba[((y * sheet.width + x) * 4 + 3) as usize];
		assert_eq!([2, 3, 4, 5, 6].map(|x| alpha(x, 4)), [0, 128, 255, 128, 0]);
		assert_eq!([2, 3, 6, 7].map(|y| alpha(4, y)), [0, 255, 255, 0]);
	}

	/// A run's colour is its letters' own: the same letter in another colour is another in the sheet.
	#[test]
	fn a_runs_letters_have_its_colour() {
		let page = page(json!([{ "color": [1, 0, 0] }]), json!([0, 7, 2, 6.0, 0]), json!([]));
		let sheet = page.sheet(2, [8, 16], [12, 12], &picture(&[(3, WHITE), (5, [255, 0, 0])])).unwrap();
		let colors: Vec<_> = sheet.letters.letters.iter().map(|letter| texel(&sheet, letter, 1)).collect();
		assert_eq!(colors, [[255; 4], [255, 0, 0, 255]]);
	}

	/// A rich stroke is letters of its own under all the others.
	#[test]
	fn a_stroke_is_under_every_letter() {
		let page = page(json!([{ "stroke": { "color": [0, 0, 1], "joins": "miter", "thickness": 2, "transparency": 0 } }]), json!([0, 7, 2, 6.0, 0]), json!([]));
		let sheet = page.sheet(2, [8, 16], [12, 12], &picture(&[(5, [0, 0, 255]), (3, WHITE), (5, WHITE)])).unwrap();
		let drawn: Vec<_> = sheet.letters.letters.iter().map(|letter| (letter.at[0], texel(&sheet, letter, 1))).collect();
		assert_eq!(drawn, [(5, [0, 0, 255, 255]), (3, [255; 4]), (5, [255; 4])]);
	}

	/// A mark is a solid rect under the letters: a texel of its colour in the sheet, its rect in the image. Its run's font is 7 px high
	/// with its baseline 6 px below its top (8 px to the em, three quarters of it over the baseline).
	#[test]
	fn a_mark_is_a_rect_under_the_letters() {
		// (the font has no bitmap of the run's own letter)
		let page = page(json!([{ "mark": { "color": [1, 1, 0], "transparency": 0 } }]), json!([0, 7, 2, 8.0, 0]), json!([[0, 1, 4]]));
		let letter = picture(&[(3, WHITE)]);
		let marked: Vec<u8> = letter.chunks_exact(4).enumerate().flat_map(|(at, texel)| if (5..12).contains(&(at / 12)) && (3..6).contains(&(at % 12)) { [255, 255, texel[3], 255] } else { [texel[0], texel[1], texel[2], texel[3]] }).collect();
		let sheet = page.sheet(2, [8, 16], [12, 12], &marked).unwrap();
		assert_eq!(sheet.letters.letters[0], Letter { at: [3, 5], size: [3, 7], from: [GUTTER, GUTTER], solid: true });
		assert_eq!((sheet.letters.letters.len(), texel(&sheet, &sheet.letters.letters[0], 0)), (2, [255, 255, 0, 255]));
	}

	/// A picture that holds anything else than the letters stays one image, and so does another GUI's.
	#[test]
	fn text_with_anything_else_to_it_stays_one_image() {
		let page = page(json!([]), json!([0, 7, 2, 6.0]), json!([]));
		let letters = picture(&[(3, WHITE), (5, WHITE)]);
		let mut underlined = letters.clone();
		underlined[(11 * 12 + 4) * 4..][..4].fill(255);
		assert!(page.sheet(2, [8, 16], [12, 12], &underlined).is_none());
		assert!(page.sheet(2, [8, 16], [12, 12], &picture(&[(3, [0, 0, 255]), (5, [0, 0, 255])])).is_none());
		assert!(page.sheet(1, [8, 16], [12, 12], &letters).is_none());
		assert!(page.sheet(2, [80, 16], [12, 12], &[0; 144 * 4]).is_none());
	}
}
