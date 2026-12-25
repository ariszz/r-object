//! The index of the pre-2022 materials' tile maps, for a machine without a Roblox install to read theirs from (own_art).
//!
//! The pre-2022 maps the Materials guide lists for Brick, Cobblestone, Grass, Marble and WoodPlanks (parts/materials) each hold 4 x 4
//! tiles. Put side by side, two tiles join without a seam only where the edges that meet are of one kind, and there are two kinds
//! each way: a tile's column in the map says which its left and right edges are, its row which its top and bottom are ([`NEAR`],
//! [`FAR`]; tools/analysis/tile_edges.py measures it on those maps). Such tiles are Wang tiles (Cohen, Shade, Hiller and Deussen,
//! "Wang Tiles for Image and Texture Generation", SIGGRAPH 2003): give every line between two cells of a surface a kind, show in
//! each cell the one tile with those four edges, and the surface has no seam and no tile map repeating across it.
//!
//! Which kind a line gets is r-object's own choice: either, as likely as not, the same on every machine. mesh.wgsl reads the index a
//! texel a cell and wraps it past its edges (wang_uv).

use r_object_image::Image;

/// Cells a side. mesh.wgsl wraps the index every 128 cells: 32 tile maps' width.
pub(super) const SIDE: usize = 128;

/// The kind of a tile's left edge by its column in the map, and of its top edge by its row.
const NEAR: [u8; 4] = [0, 0, 1, 1];
/// The kind of a tile's right edge by its column in the map, and of its bottom edge by its row.
const FAR: [u8; 4] = [0, 1, 1, 0];

/// The column (or row) of the tiles whose left (top) edge is of kind `near` and right (bottom) edge of kind `far`.
fn place(near: u8, far: u8) -> u8 {
	(0..4).find(|&at| NEAR[at as usize] == near && FAR[at as usize] == far).expect("a column and a row for every two kinds")
}

/// Every cell's tile, row by row: its column and its row in the map.
fn tiles() -> Vec<[u8; 2]> {
	// the kind of the line left of every cell, then of the line above every cell: the top bit of each step of a 32-bit xorshift
	// generator (Marsaglia, "Xorshift RNGs", Journal of Statistical Software 8 (14), 2003, with its shifts of 13, 17 and 5)
	let mut state = 0x9e37_79b9_u32;
	let kinds: Vec<u8> = (0..2 * SIDE * SIDE)
		.map(|_| {
			state ^= state << 13;
			state ^= state >> 17;
			state ^= state << 5;
			(state >> 31) as u8
		})
		.collect();
	let (left, above) = kinds.split_at(SIDE * SIDE);
	(0..SIDE * SIDE)
		.map(|cell| {
			let (x, y) = (cell % SIDE, cell / SIDE);
			// (the line right of a cell is the line left of the next, the line under it the line above the one below: past the last
			// cell, the first's)
			let right = left[y * SIDE + (x + 1) % SIDE];
			let below = above[(y + 1) % SIDE * SIDE + x];
			[place(left[cell], right), place(above[cell], below)]
		})
		.collect()
}

/// The index as an image, as an install's file holds it: a cell's column in red and its row in alpha, 0 to 3 in steps of 64.
pub(super) fn image() -> Image {
	Image::from_rgba8(SIDE as u32, SIDE as u32, tiles().into_iter().flat_map(|[column, row]| [column * 64, 0, 0, row * 64]).collect())
}

#[cfg(test)]
mod tests {
	use super::*;

	/// No seam: every cell's tile meets the tile right of it and the tile under it with edges of one kind, past the index's edges
	/// too, where mesh.wgsl wraps it.
	#[test]
	fn every_tile_joins_its_neighbours() {
		let tiles = tiles();
		for (cell, [column, row]) in tiles.iter().enumerate() {
			let (x, y) = (cell % SIDE, cell / SIDE);
			let [next_column, _] = tiles[y * SIDE + (x + 1) % SIDE];
			let [_, next_row] = tiles[(y + 1) % SIDE * SIDE + x];
			assert_eq!(FAR[*column as usize], NEAR[next_column as usize], "cell {x}, {y} and the one right of it");
			assert_eq!(FAR[*row as usize], NEAR[next_row as usize], "cell {x}, {y} and the one under it");
		}
	}

	/// Every one of the map's 16 tiles shows about as often as any other.
	#[test]
	fn every_tile_is_about_as_likely() {
		let mut counts = [0usize; 16];
		for [column, row] in tiles() {
			counts[row as usize * 4 + column as usize] += 1;
		}
		let even = SIDE * SIDE / 16;
		assert!(counts.iter().all(|count| count.abs_diff(even) < even / 8), "{counts:?}");
	}

	/// The map does not repeat across a surface: a cell's tile is seldom the tile 1 to 32 cells right of it or under it (one time in
	/// 16, as two tiles picked apart are alike; never more than one in 12).
	#[test]
	fn the_tiles_do_not_repeat() {
		let tiles = tiles();
		for shift in 1..=32 {
			for (right, down) in [(shift, 0), (0, shift)] {
				let alike = (0..SIDE * SIDE).filter(|cell| tiles[*cell] == tiles[(cell / SIDE + down) % SIDE * SIDE + (cell % SIDE + right) % SIDE]).count();
				assert!(alike < SIDE * SIDE / 12, "{right} right, {down} down: {alike}");
			}
		}
	}

	/// The same on every machine: it is worked out, not read.
	#[test]
	fn the_index_is_worked_out_the_same_every_time() {
		let image = image();
		assert_eq!((image.width as usize, image.height as usize), (SIDE, SIDE));
		assert_eq!(&tiles()[..4], [[1, 0], [3, 2], [0, 2], [1, 0]]);
		// (as an install's file holds them: the column in red and the row in alpha, in steps of 64)
		assert_eq!(&image.levels[0][..8], [64, 0, 0, 0, 192, 0, 0, 128]);
	}
}
