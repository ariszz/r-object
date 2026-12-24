//! The surface types' art, drawn where there is no Roblox install to read theirs from (own_art): made here from what the documentation says of each
//! (reference/engine/enums/SurfaceType): Studs "Adds square studs across the surface", Inlet "Adds square holes across the surface
//! where studs would be", Universal "Adds a checker pattern to the surface using studs and inlets", Glue and Weld "Adds an "X" pattern
//! across the surface". How large, bright and steep the marks are is r-object's own choice.

use r_object_image::{Image, generate_mips};

/// Texels a stud
const STUD: usize = 32;
/// Tiles of 2 x 2 studs under one another, four to a group (Studs, Glue / Weld, Inlet, Universal), as mesh.wgsl reads them: a
/// group's mips take from its neighbours at its two ends alone
const TILES: usize = 16;
/// How far a stud's or a hole's side is from its cell's edge, in texels
const MARGIN: usize = 7;
/// How wide the slope round a stud or a hole is, in texels
const SLOPE: usize = 2;
/// The slope's lean out of the face
const LEAN: f32 = 0.45;

#[derive(Clone, Copy, PartialEq)]
enum Mark {
	Stud,
	Hole,
	Cross,
}

/// A texel of a mark's 1-stud cell: its shade, 128 where the part's own colour shows, and its normal's lean right and up. Each mark
/// averages about 128: a surface type leaves a far part's brightness as it is.
fn texel(mark: Mark, x: usize, y: usize) -> (u8, [f32; 2]) {
	let edge = x.min(y).min(STUD - 1 - x).min(STUD - 1 - y);
	if mark == Mark::Cross {
		let off = (x as i32 - y as i32).abs().min((x as i32 + y as i32 - (STUD as i32 - 1)).abs());
		return (if edge >= 4 && off <= 3 { 106 } else { 134 }, [0.0; 2]);
	}
	let (top, round) = if mark == Mark::Stud { (142, 122) } else { (112, 135) };
	let shade = if edge >= MARGIN { top } else { round };
	if !(MARGIN..MARGIN + SLOPE).contains(&edge) {
		return (shade, [0.0; 2]);
	}
	// a stud's sides lean outward, a hole's inward
	let out = if mark == Mark::Stud { LEAN } else { -LEAN };
	let lean = if edge == x {
		[-out, 0.0]
	} else if edge == STUD - 1 - x {
		[out, 0.0]
	} else if edge == y {
		[0.0, out]
	} else {
		[0.0, -out]
	};
	(shade, lean)
}

/// The shades and the normals (x in alpha, y in green, as mesh.wgsl reads a two-channel normal map).
pub(super) fn images() -> [Image; 2] {
	let (width, height) = (STUD * 2, STUD * 2 * TILES);
	let (mut shades, mut normals) = (Vec::with_capacity(width * height * 4), Vec::with_capacity(width * height * 4));
	for y in 0..height {
		let group = y / (STUD * 2 * 4);
		for x in 0..width {
			let mark = match group {
				0 => Mark::Stud,
				1 => Mark::Cross,
				2 => Mark::Hole,
				_ if (x / STUD + y / STUD).is_multiple_of(2) => Mark::Stud,
				_ => Mark::Hole,
			};
			let (shade, lean) = texel(mark, x % STUD, y % STUD);
			let stored = lean.map(|value| ((value * 0.5 + 0.5) * 255.0).round() as u8);
			shades.extend_from_slice(&[shade, shade, shade, 255]);
			normals.extend_from_slice(&[255, stored[1], 255, stored[0]]);
		}
	}
	[shades, normals].map(|pixels| {
		let mut image = Image::from_rgba8(width as u32, height as u32, pixels);
		generate_mips(&mut image);
		image
	})
}
