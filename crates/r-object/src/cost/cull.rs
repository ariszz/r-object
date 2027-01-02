//! What a camera skips before drawing, as Roblox's renderer does: what lies outside the view
//! (frustum culling, per instance) and what is hidden behind occluders (occlusion culling).
//!
//! Roblox's occlusion culling (live since December 2024) rasterizes occluders into a depth buffer on
//! a thread of its own and tests each object's screen-space bounding box against it, not its
//! polygons; block parts are its cheapest occluders, low-poly meshes work too and "high detail"
//! meshes are left out (Roblox staff on the DevForum, notes/cost.md "Occlusion"). This is the same
//! scheme in software at a fixed resolution: occluder triangles facing the camera at their nearest
//! depth per pixel, an object hidden when no pixel of its box's screen rectangle lies behind its
//! nearest point.

use glam::{Affine3A, Mat4, Vec3, Vec4};

use crate::render::camera::Camera;

/// Width of the occlusion buffer (its height follows the view's aspect).
pub const BUFFER_WIDTH: u32 = 256;

/// The cells of the grid Roblox tests boxes on, across and down, in a view `aspect` times as wide as it is high ([`Culler::measured`]):
/// a multiple of 32 along the view's short side, and along the long one as many as 512 x 256 cells together leave, a multiple of 16
/// and at most 512 (client 0.751, in windows of thirteen shapes: notes/occlusion.md "The grid").
pub fn grid(aspect: f32) -> (u32, u32) {
	const CELLS: u32 = 512 * 256;
	let aspect = aspect.clamp(0.01, 100.0);
	// (355: any from 352 to 357 gives every shape measured)
	let short = ((355.0 / aspect.max(aspect.recip()).sqrt() / 32.0) as u32).max(1) * 32;
	let long = (CELLS / short / 16 * 16).min(512);
	if aspect < 1.0 { (short, long) } else { (long, short) }
}

/// Depth samples per cell of [`grid`], across and down. Both must be covered to hide the cell.
const POINTS: (u32, u32) = (2, 1);

/// One point in each horizontal half of a cell. Its vertical quarter rotates with the row,
/// in opposite directions in adjacent columns.
/// A slit alone measures the two axes separately. A small hole measures them together
/// (client 0.751, notes/occlusion.md "The grid").
fn sample_point(x: i32, y: i32) -> (f32, f32) {
	const QUARTERS: [i32; 8] = [0, 2, 1, 3, 1, 3, 0, 2];
	let row = if x & 2 == 0 { y } else { -y };
	let phase = (row + QUARTERS[(x & 7) as usize]) & 3;
	(x as f32 + if x & 4 == 0 { 0.25 } else { 0.75 }, y as f32 + 0.125 + phase as f32 * 0.25)
}

/// How far past its edges an occluder covers those points, in cells.
const REACH: f32 = 1.0 / 64.0;

/// How far past the border of the view the cells there still hide a box, in cells: past its right and top one, and its left
/// and bottom one.
const PAST_RIGHT_AND_TOP: f32 = 0.5;
const PAST_LEFT_AND_BOTTOM: f32 = 0.875;

/// How far outside a triangle (in barycentric weight) a pixel centre still counts as inside it.
const EDGE: f32 = 1e-5;

/// The side of the tiles [`Culler::visible`] reads the furthest depth of, in pixels, and the fewest pixels
/// of a box's rectangle it reads by tiles (a smaller one's pixels are read as quickly one by one).
const TILE: u32 = 8;
const TILED_PIXELS: i64 = 4 * (TILE * TILE) as i64;

/// The depth nearer than which an occluder hides a box whose nearest point lies at `nearest`: an occluder at the box's
/// own nearest depth (its front face) does not hide it.
fn hiding_limit(nearest: f32) -> f32 {
	nearest * (1.0 - 1e-4) - 1e-3
}

/// What [`Culler::visible`] reads of a box: its screen rectangle (first and last x, then y, all in) and the depth a
/// pixel there hides it nearer than ([`Culler::tests_only`]).
#[derive(Clone, Copy, Debug)]
pub struct Test {
	pixels: (i64, i64, i64, i64),
	limit: f32,
}

/// Whether a triangle, its corners as the view has them, shows the camera its back.
fn faces_away([a, b, c]: [Vec3; 3]) -> bool {
	(b - a).cross(c - a).dot(a) >= 0.0
}

/// The view as the culling sees it: world-to-view transform, projection and the depth buffer.
#[derive(Clone)]
pub struct Culler {
	view: Affine3A,
	projection: Mat4,
	near: f32,
	width: u32,
	height: u32,
	/// Distance along the view axis of the nearest occluder at each pixel (infinity: none).
	depth: Vec<f32>,
	/// Which occluder wrote each pixel ([`Culler::occlude_as`]; `u16::MAX`: none).
	owner: Vec<u16>,
	/// The occluder [`Culler::occlude`] writes as.
	writer: u16,
	/// A pixel already nearer than anything a triangle can write there is passed over ([`Culler::fill`]; off in a test
	/// comparing the buffers without it)
	skips_nearer: bool,
	/// The pixels passed over so (a test's count that it happens)
	#[cfg(test)]
	passed_over: std::cell::Cell<usize>,
	/// The pixels some box to be tested reads, a bit each, row by row in [`Culler::words`] words a row (x 0 the lowest bit
	/// of a row's first word) ([`Culler::tests_only`]; None: every pixel): [`Culler::occlude`] writes no other.
	reads: Option<Vec<u64>>,
	/// The furthest depth in each tile of TILE x TILE pixels, row by row: made when a box is first tested
	/// after an occluder was drawn ([`Culler::furthest`]).
	tiles: std::sync::OnceLock<Vec<f32>>,
	/// Whether boxes are tested by the cells of [`grid`], [`POINTS`] pixels of the buffer each ([`Culler::measured`]).
	cells: bool,
	/// That grid's cells across and down.
	grid: (u32, u32),
	/// A view [`BUFFER_WIDTH`] pixels wide in its pixels, which extents are given in ([`Culler::screen_extent`]).
	extent: (f32, f32),
	/// Frustum planes (inward normals, w the offset) in world space.
	planes: [Vec4; 6],
	pub eye: Vec3,
	pub forward: Vec3,
}

/// The bits of a 64-pixel word from pixel `first` to `last` of it (either may lie past the word's ends)
fn span_bits(first: i32, last: i32) -> u64 {
	let (first, last) = (first.max(0), last.min(63));
	if first > last {
		return 0;
	}
	(u64::MAX >> (63 - last)) & (u64::MAX << first)
}

/// A world box as [`Culler::visible`] tests it: its nearest depth and its screen rectangle's first and last pixels.
type Tested = (f32, (i64, i64), (i64, i64));

/// A screen triangle's corner: pixel x and y, and depth
type Corner = (f32, f32, f32);

/// The rows of a band [`Culler::occlude_all`] fills: a band stays in the L1 cache (`16 * 256 * (4 + 2) = 24 KiB`).
const SIMD_BAND_ROWS: usize = 16;

/// A screen triangle set up for filling ([`Culler::fill`]): its corners (pixel x and y, and depth), twice its signed
/// area, its pixels' first and last columns and rows, its corners' 1/depth, and the depth no further than which a pixel
/// keeps what it holds without being computed
struct Fill {
	corners: [(f32, f32, f32); 3],
	area: f32,
	columns: (i32, i32),
	rows: (i32, i32),
	inverse: [f32; 3],
	below: f32,
}

impl Fill {
	/// None for a triangle of no area or one off the buffer (`width` by `height` pixels)
	fn new(a: (f32, f32, f32), b: (f32, f32, f32), c: (f32, f32, f32), width: u32, height: u32, skips_nearer: bool) -> Option<Self> {
		let area = (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0);
		if area.abs() < 1e-9 {
			return None;
		}
		let min_x = a.0.min(b.0).min(c.0).floor().max(0.0) as i32;
		let max_x = a.0.max(b.0).max(c.0).ceil().min(width as f32 - 1.0) as i32;
		let min_y = a.1.min(b.1).min(c.1).floor().max(0.0) as i32;
		let max_y = a.1.max(b.1).max(c.1).ceil().min(height as f32 - 1.0) as i32;
		if min_x > max_x || min_y > max_y {
			return None;
		}
		let inverse = [1.0 / a.2.max(1e-6), 1.0 / b.2.max(1e-6), 1.0 / c.2.max(1e-6)];
		// What a pixel within EDGE of the triangle gets is at least its nearest corner's depth over 1 + 2 EDGE (the weights
		// sum to 1, none below -EDGE), less rounding: a pixel holding a depth no further than `below` keeps it, and is not
		// computed. Not when a corner is so much nearer than another that weights within EDGE could take the sum
		// through 0 (a depth below 0 is written over anything).
		let (low, high) = (inverse[0].min(inverse[1]).min(inverse[2]), inverse[0].max(inverse[1]).max(inverse[2]));
		let below = if skips_nearer && high * 4.0 * EDGE <= low { (1.0 / high) * (1.0 - 1e-4) } else { f32::NEG_INFINITY };
		Some(Self { corners: [a, b, c], area, columns: (min_x, max_x), rows: (min_y, max_y), inverse, below })
	}

	/// Fills its pixels in rows `from` to `to` (both in, within its own) as `writer` (keeping the nearest depth,
	/// perspective-correct: 1/depth interpolated), of a band of rows from `first` on of a buffer `width` pixels wide
	/// (`depths` and `owners` the band's), only those `reads` marks if given ([`Culler::reads`], `words` a row): the pixels
	/// passed over as no nearer than it can write ([`Fill::below`])
	#[allow(clippy::too_many_arguments)]
	fn write_rows(&self, (from, to): (i32, i32), first: i32, width: u32, writer: u16, reads: Option<&[u64]>, words: usize, depths: &mut [f32], owners: &mut [u16]) -> usize {
		#[cfg(target_arch = "x86_64")]
		if std::arch::is_x86_feature_detected!("avx2") {
			// SAFETY: `avx2` feature support was checked immediately above; `write_rows_avx2` validates
			// all slice lengths and coordinate ranges before any SIMD load/store.
			return unsafe { write_rows_avx2(self, (from, to), first, width, writer, reads, words, depths, owners) };
		}
		self.write_rows_scalar((from, to), first, width, writer, reads, words, depths, owners)
	}

	#[allow(clippy::too_many_arguments)]
	fn write_pixel_scalar(&self, x: i32, y: i32, py: f32, first: i32, width: u32, writer: u16, depths: &mut [f32], owners: &mut [u16]) -> usize {
		let [a, b, c] = self.corners;
		let index = ((y - first) as u32 * width + x as u32) as usize;
		if depths[index] <= self.below {
			return 1;
		}
		let px = x as f32 + 0.5;
		let w0 = ((b.0 - px) * (c.1 - py) - (b.1 - py) * (c.0 - px)) / self.area;
		let w1 = ((c.0 - px) * (a.1 - py) - (c.1 - py) * (a.0 - px)) / self.area;
		let w2 = 1.0 - w0 - w1;
		// a pixel centre on an edge two triangles share belongs to both: by exact signs a rounding
		// either way left it to neither, a crack the wall's diagonal let a box behind it show through
		// (a 4:3 view's centre column and row run through pixel centres)
		if w0 < -EDGE || w1 < -EDGE || w2 < -EDGE {
			return 0;
		}
		let depth = 1.0 / (w0 * self.inverse[0] + w1 * self.inverse[1] + w2 * self.inverse[2]);
		if depth < depths[index] {
			depths[index] = depth;
			owners[index] = writer;
		}
		0
	}

	#[allow(clippy::too_many_arguments)]
	fn write_rows_scalar(&self, (from, to): (i32, i32), first: i32, width: u32, writer: u16, reads: Option<&[u64]>, words: usize, depths: &mut [f32], owners: &mut [u16]) -> usize {
		let (min_x, max_x) = self.columns;
		let mut passed_over = 0;
		for y in from..=to {
			let py = y as f32 + 0.5;
			match reads {
				// (each pixel of the row's span some test reads, left to right)
				Some(reads) => {
					let row = &reads[y as usize * words..(y as usize + 1) * words];
					let (first_word, last_word) = (min_x as usize / 64, max_x as usize / 64);
					for (word, read) in (first_word..=last_word).zip(&row[first_word..=last_word]) {
						let base = (word * 64) as i32;
						let mut bits = read & span_bits(min_x - base, max_x - base);
						while bits != 0 {
							passed_over += self.write_pixel_scalar(base + bits.trailing_zeros() as i32, y, py, first, width, writer, depths, owners);
							bits &= bits - 1;
						}
					}
				}
				None => {
					for x in min_x..=max_x {
						passed_over += self.write_pixel_scalar(x, y, py, first, width, writer, depths, owners);
					}
				}
			}
		}
		passed_over
	}

	/// Fills the points of Roblox's grid the triangle covers ([`POINTS`], [`REACH`]), a pixel each of a buffer `width` wide, as
	/// `writer`.
	fn write_points(&self, width: u32, writer: u16, depths: &mut [f32], owners: &mut [u16]) {
		let [a, b, c] = self.corners;
		let (across, down) = (REACH * POINTS.0 as f32, REACH * POINTS.1 as f32);
		// the least weight a corner may have: a point as far as that past the edge across from it
		let least = |p: Corner, q: Corner| -EDGE - (across * (p.1 - q.1).abs() + down * (p.0 - q.0).abs()) / self.area.abs();
		let least = [least(b, c), least(c, a), least(a, b)];
		// (and no point further out than the triangle's rectangle: a sharp corner's edges meet far past it)
		let (left, right) = (a.0.min(b.0).min(c.0) - across, a.0.max(b.0).max(c.0) + across);
		let (top, bottom) = (a.1.min(b.1).min(c.1) - down, a.1.max(b.1).max(c.1) + down);
		let (low, high) = (self.inverse[0].min(self.inverse[1]).min(self.inverse[2]), self.inverse[0].max(self.inverse[1]).max(self.inverse[2]));
		// Coverage rotates with the row, but depth uses the same vertical offset in
		// each column. Move along the reciprocal depth plane after testing coverage.
		let [za, zb, zc] = self.inverse;
		let slope = ((b.0 - a.0) * (zc - za) - (c.0 - a.0) * (zb - za)) / self.area;
		for y in self.rows.0..=self.rows.1 {
			for x in self.columns.0..=self.columns.1 {
				let index = (y as u32 * width + x as u32) as usize;
				let (px, py) = sample_point(x, y);
				if depths[index] <= self.below || px < left || px > right || py < top || py > bottom {
					continue;
				}
				let w0 = ((b.0 - px) * (c.1 - py) - (b.1 - py) * (c.0 - px)) / self.area;
				let w1 = ((c.0 - px) * (a.1 - py) - (c.1 - py) * (a.0 - px)) / self.area;
				let w2 = 1.0 - w0 - w1;
				if w0 < least[0] || w1 < least[1] || w2 < least[2] {
					continue;
				}
				let depth_y = y as f32 + (sample_point(x, -1).1 + 1.0);
				let inverse = w0 * za + w1 * zb + w2 * zc + (depth_y - py) * slope;
				let depth = 1.0 / inverse.clamp(low, high);
				if depth < depths[index] {
					depths[index] = depth;
					owners[index] = writer;
				}
			}
		}
	}
}

/// Zero-Rayon 8-wide AVX2 SIMD rasterizer with bit-exact IEEE-754 parity against `Fill::write_rows_scalar`
/// (no FMA, no approximate reciprocals, exact NaN semantics via `_CMP_NLE_UQ` / `_CMP_NLT_UQ` / `_CMP_LT_OQ`).
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[allow(clippy::too_many_arguments)]
unsafe fn write_rows_avx2(
	fill: &Fill,
	(from, to): (i32, i32),
	first: i32,
	width: u32,
	writer: u16,
	reads: Option<&[u64]>,
	words: usize,
	depths: &mut [f32],
	owners: &mut [u16],
) -> usize {
	use std::arch::x86_64::*;

	if from < 0 || from > to || from < first {
		return 0;
	}
	let [a, b, c] = fill.corners;
	let (min_x, max_x) = fill.columns;
	if min_x < 0 || max_x < min_x || max_x >= width as i32 {
		return 0;
	}
	let width_usize = width as usize;
	let needed = ((to - first) as usize + 1).saturating_mul(width_usize);
	if needed > depths.len() || needed > owners.len() {
		return fill.write_rows_scalar((from, to), first, width, writer, reads, words, depths, owners);
	}
	if let Some(r) = reads {
		let read_needed = (to as usize + 1).saturating_mul(words);
		if read_needed > r.len() || words.saturating_mul(64) < width_usize {
			return fill.write_rows_scalar((from, to), first, width, writer, reads, words, depths, owners);
		}
	}

	let v_ax = _mm256_set1_ps(a.0);
	let v_bx = _mm256_set1_ps(b.0);
	let v_cx = _mm256_set1_ps(c.0);
	let v_area = _mm256_set1_ps(fill.area);
	let v_neg_edge = _mm256_set1_ps(-EDGE);
	let v_one = _mm256_set1_ps(1.0);
	let v_inv0 = _mm256_set1_ps(fill.inverse[0]);
	let v_inv1 = _mm256_set1_ps(fill.inverse[1]);
	let v_inv2 = _mm256_set1_ps(fill.inverse[2]);
	let v_below = _mm256_set1_ps(fill.below);
	let v_offsets = _mm256_setr_ps(0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5);
	let v_writer = _mm_set1_epi16(writer as i16);

	let mut passed_over = 0usize;
	let first_block = (min_x as usize) / 8;
	let last_block = (max_x as usize) / 8;
	let first_word = first_block / 8;
	let last_word = last_block / 8;

	for y in from..=to {
		let read_row = reads.map(|r| &r[y as usize * words..(y as usize + 1) * words]);
		if let Some(rr) = read_row {
			let mut any = 0u64;
			for &w in &rr[first_word..=last_word] {
				any |= w;
			}
			if any == 0 {
				continue;
			}
		}
		let py = y as f32 + 0.5;
		let v_cy_py = _mm256_set1_ps(c.1 - py);
		let v_by_py = _mm256_set1_ps(b.1 - py);
		let v_ay_py = _mm256_set1_ps(a.1 - py);
		let row_off = (y - first) as usize * width_usize;

		for block in first_block..=last_block {
			let x0 = block * 8;
			let x0_i32 = x0 as i32;
			if x0 + 8 > width_usize {
				let hi = max_x.min(width as i32 - 1);
				for x in x0_i32.max(min_x)..=hi {
					if let Some(rr) = read_row
						&& (rr[x as usize / 64] >> (x as usize & 63)) & 1 == 0
					{
						continue;
					}
					passed_over += fill.write_pixel_scalar(x, y, py, first, width, writer, depths, owners);
				}
				continue;
			}
			let lo_lane = (min_x - x0_i32).max(0) as u32;
			let hi_lane = (max_x - x0_i32).min(7) as u32;
			let span_mask: u32 = ((0xFFu32 >> (7 - hi_lane)) & (0xFFu32 << lo_lane)) & 0xFF;
			let lane_mask: u32 = match read_row {
				Some(rr) => {
					let word = rr[block / 8];
					let byte = ((word >> ((block & 7) * 8)) & 0xFF) as u32;
					byte & span_mask
				}
				None => span_mask,
			};
			if lane_mask == 0 {
				continue;
			}

			let idx = row_off + x0;
			// SAFETY: Verified above: `row_off + width_usize <= depths.len()` and `x0 + 8 <= width_usize`.
			let d_cur = unsafe { _mm256_loadu_ps(depths.as_ptr().add(idx)) };
			// `_CMP_NLE_UQ` is true iff `!(d_cur <= below)` (exact NaN parity with scalar `<=`).
			let keep_going = _mm256_cmp_ps::<_CMP_NLE_UQ>(d_cur, v_below);
			let keep_mask = (_mm256_movemask_ps(keep_going) as u32) & lane_mask;
			passed_over += (lane_mask & !keep_mask).count_ones() as usize;
			if keep_mask == 0 {
				continue;
			}

			let v_px = _mm256_add_ps(_mm256_set1_ps(x0_i32 as f32), v_offsets);
			let bx_px = _mm256_sub_ps(v_bx, v_px);
			let cx_px = _mm256_sub_ps(v_cx, v_px);
			let ax_px = _mm256_sub_ps(v_ax, v_px);

			let w0_num = _mm256_sub_ps(_mm256_mul_ps(bx_px, v_cy_py), _mm256_mul_ps(v_by_py, cx_px));
			let w0 = _mm256_div_ps(w0_num, v_area);

			let w1_num = _mm256_sub_ps(_mm256_mul_ps(cx_px, v_ay_py), _mm256_mul_ps(v_cy_py, ax_px));
			let w1 = _mm256_div_ps(w1_num, v_area);

			let w2 = _mm256_sub_ps(_mm256_sub_ps(v_one, w0), w1);

			// `_CMP_NLT_UQ` is true iff `!(w < -EDGE)` (exact NaN parity with scalar `<`).
			let in0 = _mm256_cmp_ps::<_CMP_NLT_UQ>(w0, v_neg_edge);
			let in1 = _mm256_cmp_ps::<_CMP_NLT_UQ>(w1, v_neg_edge);
			let in2 = _mm256_cmp_ps::<_CMP_NLT_UQ>(w2, v_neg_edge);
			let inside = _mm256_and_ps(_mm256_and_ps(in0, in1), in2);
			let inside_mask = (_mm256_movemask_ps(inside) as u32) & keep_mask;
			if inside_mask == 0 {
				continue;
			}

			let denom = _mm256_add_ps(_mm256_add_ps(_mm256_mul_ps(w0, v_inv0), _mm256_mul_ps(w1, v_inv1)), _mm256_mul_ps(w2, v_inv2));
			let depth = _mm256_div_ps(v_one, denom);

			// `_CMP_LT_OQ` is true iff `depth < d_cur` (false if either operand is NaN).
			let nearer = _mm256_cmp_ps::<_CMP_LT_OQ>(depth, d_cur);
			let write_mask = (_mm256_movemask_ps(nearer) as u32) & inside_mask;
			if write_mask == 0 {
				continue;
			}

			if write_mask == 0xFF {
				// SAFETY: `idx + 8 <= depths.len()` and `idx + 8 <= owners.len()`.
				unsafe {
					_mm256_storeu_ps(depths.as_mut_ptr().add(idx), depth);
					_mm_storeu_si128(owners.as_mut_ptr().add(idx) as *mut __m128i, v_writer);
				}
			} else {
				let bits = _mm256_set1_epi32(write_mask as i32);
				let bit_pos = _mm256_setr_epi32(1, 2, 4, 8, 16, 32, 64, 128);
				let mask_i32 = _mm256_cmpeq_epi32(_mm256_and_si256(bits, bit_pos), bit_pos);
				let d_out = _mm256_blendv_ps(d_cur, depth, _mm256_castsi256_ps(mask_i32));
				let lo128 = _mm256_castsi256_si128(mask_i32);
				let hi128 = _mm256_extracti128_si256::<1>(mask_i32);
				let mask_i16 = _mm_packs_epi32(lo128, hi128);
				// SAFETY: `idx + 8 <= depths.len()` and `idx + 8 <= owners.len()`.
				unsafe {
					_mm256_storeu_ps(depths.as_mut_ptr().add(idx), d_out);
					let o_ptr = owners.as_mut_ptr().add(idx) as *mut __m128i;
					let o_cur = _mm_loadu_si128(o_ptr);
					let o_out = _mm_blendv_epi8(o_cur, v_writer, mask_i16);
					_mm_storeu_si128(o_ptr, o_out);
				}
			}
		}
	}
	passed_over
}

impl Culler {
	pub fn new(camera: &Camera, aspect: f32) -> Self {
		let height = ((BUFFER_WIDTH as f32 / aspect.max(0.01)).round() as u32).clamp(16, 4096);
		Self::sized(camera, aspect, (BUFFER_WIDTH, height), height, false)
	}

	/// A culler that hides what client 0.751 does (notes/occlusion.md "The grid"): a grid of 512 x 256 cells in a view of 16:9
	/// ([`grid`]), a cell hiding when both points are covered ([`POINTS`]), and a box tested by every cell within half a
	/// cell of its rectangle.
	pub fn measured(camera: &Camera, aspect: f32) -> Self {
		let height = ((BUFFER_WIDTH as f32 / aspect.max(0.01)).round() as u32).clamp(16, 4096);
		let (across, down) = grid(aspect);
		Self::sized(camera, aspect, (across * POINTS.0, down * POINTS.1), height, true)
	}

	/// The transform, projection and inward planes shared by CPU and GPU effect occlusion.
	#[doc(hidden)]
	pub fn frustum(camera: &Camera, aspect: f32) -> (Affine3A, Mat4, [Vec4; 6]) {
		let view = camera.world.inverse();
		// (as far as 100,000 studs from where the camera stands, which an orthographic one's eye is behind)
		let far = camera.pull + 100_000.0;
		let projection = Mat4::perspective_rh(camera.fov.to_radians(), aspect, camera.near.max(0.01), far);
		let clip = projection * Mat4::from(view);
		let rows = [clip.row(0), clip.row(1), clip.row(2), clip.row(3)];
		// Subtracting the clip rows loses the far plane to cancellation at this near/far ratio.
		// In view space the inside half-space is simply z + far >= 0.
		let far_plane = Mat4::from(view).row(2) + Vec4::W * far;
		let planes = [rows[3] + rows[0], rows[3] - rows[0], rows[3] + rows[1], rows[3] - rows[1], rows[2], far_plane].map(|plane| plane / plane.truncate().length().max(1e-12));
		(view, projection, planes)
	}

	fn sized(camera: &Camera, aspect: f32, (width, height): (u32, u32), extent_height: u32, cells: bool) -> Self {
		let (view, projection, planes) = Self::frustum(camera, aspect);
		Self {
			view,
			projection,
			near: camera.near.max(0.01),
			width,
			height,
			depth: vec![f32::INFINITY; (width * height) as usize],
			owner: vec![u16::MAX; (width * height) as usize],
			writer: u16::MAX,
			skips_nearer: true,
			#[cfg(test)]
			passed_over: Default::default(),
			reads: None,
			tiles: std::sync::OnceLock::new(),
			cells,
			grid: grid(aspect),
			extent: (BUFFER_WIDTH as f32, extent_height as f32),
			planes,
			eye: camera.eye,
			forward: -Vec3::from(camera.world.matrix3.z_axis),
		}
	}

	/// Whether a world box touches the view frustum.
	pub fn in_frustum(&self, (min, max): (Vec3, Vec3)) -> bool {
		self.planes.iter().all(|plane| {
			let normal = plane.truncate();
			// the box corner furthest along the plane's normal
			let corner = Vec3::new(if normal.x >= 0.0 { max.x } else { min.x }, if normal.y >= 0.0 { max.y } else { min.y }, if normal.z >= 0.0 { max.z } else { min.z });
			normal.dot(corner) + plane.w >= 0.0
		})
	}

	/// Distance of a world point along the view axis.
	pub fn depth_of(&self, point: Vec3) -> f32 {
		(point - self.eye).dot(self.forward)
	}

	/// Pixel coordinates (x right, y down) and depth of a view-space point in front of the near plane.
	fn project(&self, view_point: Vec3) -> (f32, f32, f32) {
		let clip = self.projection * view_point.extend(1.0);
		let ndc = clip.truncate() / clip.w;
		((ndc.x * 0.5 + 0.5) * self.width as f32, (0.5 - ndc.y * 0.5) * self.height as f32, -view_point.z)
	}

	/// Rasterizes an occluder's triangles, its pixels marked as written by `owner`.
	pub fn occlude_as(&mut self, triangles: &[[Vec3; 3]], owner: u16) {
		self.writer = owner;
		for triangle in triangles {
			self.occlude(*triangle);
		}
		self.writer = u16::MAX;
	}

	/// Rasterizes one occluder triangle (world space) at its nearest depth per pixel, unless it faces
	/// away: Roblox's occluders are one-sided (a map's ceiling mesh under the camera hid only
	/// what its upward faces cover; notes/cost.md "Occlusion").
	pub fn occlude(&mut self, triangle: [Vec3; 3]) {
		let (screen, count) = self.screen(triangle);
		for [a, b, c] in screen.into_iter().take(count) {
			self.fill(a, b, c);
		}
	}

	/// [`Culler::occlude_as`] of the triangles of each of `occluders` in turn (its shape and owner), the buffer filled in
	/// bands of [`SIMD_BAND_ROWS`] rows, one band after another: a pixel is written by the triangles covering it in the same
	/// order with the same numbers, so the buffer is the same. A corner that triangles share is brought to the screen once.
	pub fn occlude_all<'t>(&mut self, occluders: impl IntoIterator<Item = (&'t Shape, u16)>) {
		if self.cells {
			let mut placed = Vec::new();
			for (shape, owner) in occluders {
				self.place(shape, &mut placed);
				self.writer = owner;
				for triangle in shape.indices() {
					let (screen, count) = self.placed_screen(&placed, *triangle);
					for &[a, b, c] in screen.iter().take(count) {
						self.fill(a, b, c);
					}
				}
			}
			self.writer = u16::MAX;
			return;
		}
		let words = self.words();
		let (reads_min_y, reads_max_y) = if let Some(reads) = self.reads.as_deref() {
			let mut min_y = i32::MAX;
			let mut max_y = -1i32;
			for y in 0..self.height as usize {
				let row = &reads[y * words..(y + 1) * words];
				if row.iter().any(|&w| w != 0) {
					let yi = y as i32;
					min_y = min_y.min(yi);
					max_y = max_y.max(yi);
				}
			}
			if min_y > max_y {
				return;
			}
			(min_y, max_y)
		} else {
			(0, self.height as i32 - 1)
		};

		let mut fills = Vec::new();
		let rows = SIMD_BAND_ROWS;
		let band_count = (self.height as usize).div_ceil(rows);
		let band_reads: Vec<u64> = if let Some(reads) = self.reads.as_deref() {
			let mut br = vec![0u64; band_count * words];
			for b in 0..band_count {
				let y_start = b * rows;
				let y_end = ((b + 1) * rows).min(self.height as usize);
				let dst = &mut br[b * words..(b + 1) * words];
				for y in y_start..y_end {
					let src = &reads[y * words..(y + 1) * words];
					for k in 0..words {
						dst[k] |= src[k];
					}
				}
			}
			br
		} else {
			Vec::new()
		};
		let mut band_bins: Vec<Vec<u32>> = (0..band_count).map(|_| Vec::new()).collect();
		let mut placed = Vec::new();
		for (shape, owner) in occluders {
			self.place(shape, &mut placed);
			for triangle in shape.indices() {
				let (screen, count) = self.placed_screen(&placed, *triangle);
				for &[a, b, c] in screen.iter().take(count) {
					let Some(fill) = Fill::new(a, b, c, self.width, self.height, self.skips_nearer) else {
						continue;
					};
					if fill.rows.1 < reads_min_y || fill.rows.0 > reads_max_y {
						continue;
					}
					let b0 = (fill.rows.0.max(reads_min_y) as usize) / rows;
					let b1 = (fill.rows.1.min(reads_max_y) as usize) / rows;
					let idx = fills.len() as u32;
					let mut pushed = false;
					if !band_reads.is_empty() {
						let (min_x, max_x) = fill.columns;
						let w0 = (min_x as usize) / 64;
						let w1 = (max_x as usize) / 64;
						for (b, bin) in band_bins.iter_mut().enumerate().take(b1 + 1).skip(b0) {
							let br = &band_reads[b * words..(b + 1) * words];
							let hit = br[w0..=w1].iter().enumerate().any(|(off, &word)| {
								let base = ((w0 + off) * 64) as i32;
								(word & span_bits(min_x - base, max_x - base)) != 0
							});
							if hit {
								bin.push(idx);
								pushed = true;
							}
						}
					} else {
						for bin in &mut band_bins[b0..=b1] {
							bin.push(idx);
						}
						pushed = true;
					}
					if pushed {
						fills.push((fill, owner));
					}
				}
			}
		}
		if fills.is_empty() {
			return;
		}
		// (the tiles' furthest depths are of the buffer before these triangles)
		self.tiles = std::sync::OnceLock::new();
		let (width, reads) = (self.width, self.reads.as_deref());
		let pixels = width as usize * rows;
		let mut passed_over = 0usize;
		for (index, (depths, owners)) in self.depth.chunks_mut(pixels).zip(self.owner.chunks_mut(pixels)).enumerate() {
			let bin = &band_bins[index];
			if bin.is_empty() {
				continue;
			}
			let first = (index * rows) as i32;
			let last = first + (depths.len() / width as usize) as i32 - 1;
			for &fi in bin {
				let (fill, owner) = &fills[fi as usize];
				passed_over += fill.write_rows((fill.rows.0.max(first), fill.rows.1.min(last)), first, width, *owner, reads, words, depths, owners);
			}
		}
		#[cfg(test)]
		self.passed_over.set(self.passed_over.get() + passed_over);
		#[cfg(not(test))]
		let _ = passed_over;
	}

	/// Each corner of an occluder as the view has it, and on the screen (read only of those before the near plane)
	fn place(&self, shape: &Shape, placed: &mut Vec<(Vec3, Corner)>) {
		placed.clear();
		shape.corners(|point| {
			let point = self.view.transform_point3(point);
			placed.push((point, self.project(point)));
		});
	}

	/// [`Culler::screen`] of a triangle between corners already [placed](Culler::place)
	fn placed_screen(&self, placed: &[(Vec3, Corner)], triangle: [u16; 3]) -> ([[Corner; 3]; 2], usize) {
		let corners = triangle.map(|corner| placed[corner as usize]);
		let points = corners.map(|(point, _)| point);
		if faces_away(points) {
			([[(0.0, 0.0, 0.0); 3]; 2], 0)
		} else if points.iter().all(|point| point.z <= -self.near) {
			([corners.map(|(_, corner)| corner), [(0.0, 0.0, 0.0); 3]], 1)
		} else {
			self.clipped(points)
		}
	}

	/// The screen triangles of an occluder triangle (world space), pixel x and y and depth at each corner, and how many
	/// there are: none when it faces away or lies before the near plane, two when the near plane cuts a corner off
	fn screen(&self, triangle: [Vec3; 3]) -> ([[Corner; 3]; 2], usize) {
		let points = triangle.map(|point| self.view.transform_point3(point));
		if faces_away(points) { ([[(0.0, 0.0, 0.0); 3]; 2], 0) } else { self.clipped(points) }
	}

	/// [`Culler::screen`] of a triangle that faces the camera, its corners as the view has them
	fn clipped(&self, points: [Vec3; 3]) -> ([[Corner; 3]; 2], usize) {
		let mut screen = [[(0.0, 0.0, 0.0); 3]; 2];
		// clip against the near plane (view space looks down -Z)
		let near = -self.near;
		// at most 4 corners left (one plane cuts one corner off), on the stack: two allocations a
		// triangle were a grid view's most frequent ones
		let (mut polygon, mut corners) = ([Vec3::ZERO; 4], 0);
		for index in 0..3 {
			let (a, b) = (points[index], points[(index + 1) % 3]);
			let (a_in, b_in) = (a.z <= near, b.z <= near);
			if a_in {
				polygon[corners] = a;
				corners += 1;
			}
			if a_in != b_in {
				let t = (near - a.z) / (b.z - a.z);
				polygon[corners] = a + (b - a) * t;
				corners += 1;
			}
		}
		if corners < 3 {
			return (screen, 0);
		}
		let mut projected = [(0.0, 0.0, 0.0); 4];
		for (index, point) in polygon[..corners].iter().enumerate() {
			projected[index] = self.project(*point);
		}
		for index in 1..corners - 1 {
			screen[index - 1] = [projected[0], projected[index], projected[index + 1]];
		}
		(screen, corners - 2)
	}

	/// Fills a screen triangle, keeping the nearest depth (perspective-correct: 1/depth interpolated).
	fn fill(&mut self, a: (f32, f32, f32), b: (f32, f32, f32), c: (f32, f32, f32)) {
		let Some(fill) = Fill::new(a, b, c, self.width, self.height, self.skips_nearer) else {
			return;
		};
		// (the tiles' furthest depths are of the buffer before this triangle)
		if self.tiles.get().is_some() {
			self.tiles = std::sync::OnceLock::new();
		}
		if self.cells {
			fill.write_points(self.width, self.writer, &mut self.depth, &mut self.owner);
			return;
		}
		let words = self.words();
		let passed_over = fill.write_rows(fill.rows, 0, self.width, self.writer, self.reads.as_deref(), words, &mut self.depth, &mut self.owner);
		#[cfg(test)]
		self.passed_over.set(self.passed_over.get() + passed_over);
		#[cfg(not(test))]
		let _ = passed_over;
	}

	/// The words of a row of [`Culler::reads`]
	fn words(&self) -> usize {
		self.width.div_ceil(64) as usize
	}

	/// The pixels a world box covers on screen (its projected rectangle, clipped to the view), its
	/// rectangle's longer side in pixels, and the whole rectangle's pixels, those outside the view too: all as
	/// on a view [`BUFFER_WIDTH`] pixels wide; a box reaching the near plane covers the whole view.
	pub fn screen_extent(&self, bounds: (Vec3, Vec3)) -> (f32, f32, f32) {
		let (across, down) = (self.extent.0 / self.width as f32, self.extent.1 / self.height as f32);
		let Some((low, high)) = self.rectangle(bounds) else {
			let view = self.extent.0 * self.extent.1;
			return (view, self.extent.0.max(self.extent.1), view);
		};
		let width = (high.0.min(self.width as f32) - low.0.max(0.0)) * across;
		let height = (high.1.min(self.height as f32) - low.1.max(0.0)) * down;
		let (wide, tall) = ((high.0 - low.0) * across, (high.1 - low.1) * down);
		(width.max(0.0) * height.max(0.0), wide.max(tall), wide * tall)
	}

	/// The cells of [`grid`] the rectangle on screen around a box's `corners` takes inside the view, half a one more each way
	/// than it measures (it takes whole cells); all of them for a box reaching the near plane.
	pub fn cells(&self, corners: [Vec3; 8]) -> f32 {
		self.cell_area(corners, false)
	}

	/// Number of whole cells in a block's projected rectangle. An edge has to reach
	/// the first sample (one eighth of a cell in) to include a new row or column.
	#[doc(hidden)]
	pub fn block_cells(&self, corners: [Vec3; 8]) -> f32 {
		self.cell_area(corners, true)
	}

	fn cell_area(&self, corners: [Vec3; 8], block: bool) -> f32 {
		let (across, down) = (self.grid.0 as f32 / self.width as f32, self.grid.1 as f32 / self.height as f32);
		let Some((low, high)) = self.around(corners) else { return (self.grid.0 * self.grid.1) as f32 };
		let span = |lo: f32, hi: f32, limit: u32, scale: f32| {
			let (lo, hi) = (lo.max(0.0), hi.min(limit as f32));
			if block {
				((hi * scale - 0.125).ceil() - (lo * scale + 0.125).floor()).max(0.0)
			} else {
				(hi - lo).max(0.0) * scale + 0.5
			}
		};
		span(low.0, high.0, self.width, across) * span(low.1, high.1, self.height, down)
	}

	/// A world box's rectangle on screen in the buffer's pixels, its low and high corner; None for a box reaching the near plane.
	fn rectangle(&self, bounds: (Vec3, Vec3)) -> Option<((f32, f32), (f32, f32))> {
		self.around(corners(bounds))
	}

	/// The rectangle on screen around `corners`, as [`Culler::rectangle`] of a box's.
	fn around(&self, corners: [Vec3; 8]) -> Option<((f32, f32), (f32, f32))> {
		let (mut low, mut high) = ((f32::INFINITY, f32::INFINITY), (f32::NEG_INFINITY, f32::NEG_INFINITY));
		for point in corners {
			let view_point = self.view.transform_point3(point);
			if -view_point.z <= self.near {
				return None;
			}
			let (x, y, _) = self.project(view_point);
			low = (low.0.min(x), low.1.min(y));
			high = (high.0.max(x), high.1.max(y));
		}
		Some((low, high))
	}

	/// The occluder that hides most of a hidden box ([`Culler::visible_box`]): the owner of most pixels in its screen
	/// rectangle (None when nothing marked hides it).
	pub fn hidden_by(&self, corners: [Vec3; 8]) -> Option<u16> {
		let (_, (x0, y0), (x1, y1)) = self.tested(corners)?;
		// pixels per owner: a rectangle holds a few, in runs (a map per box, one insert a pixel, was
		// a grid view's second most frequent allocation)
		let mut counts: Vec<(u16, u32)> = Vec::new();
		let mut last = usize::MAX;
		for y in y0..=y1 {
			for x in x0..=x1 {
				let owner = self.owner[(y as u32 * self.width + x as u32) as usize];
				if owner == u16::MAX {
					continue;
				}
				if counts.get(last).is_none_or(|(known, _)| *known != owner) {
					last = counts.iter().position(|(known, _)| *known == owner).unwrap_or_else(|| {
						counts.push((owner, 0));
						counts.len() - 1
					});
				}
				counts[last].1 += 1;
			}
		}
		counts.into_iter().max_by_key(|(owner, count)| (*count, u16::MAX - *owner)).map(|(owner, _)| owner)
	}

	/// The pixels [`Culler::visible`] reads for a world box: its screen rectangle (first and last, both in),
	/// with the box's nearest depth; None for a box reaching the near plane, which shows without reading any.
	fn tested(&self, corners: [Vec3; 8]) -> Option<Tested> {
		let mut nearest = f32::INFINITY;
		let (mut low_x, mut low_y, mut high_x, mut high_y) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
		for point in corners {
			let view_point = self.view.transform_point3(point);
			if -view_point.z <= self.near {
				return None;
			}
			let (x, y, depth) = self.project(view_point);
			nearest = nearest.min(depth);
			low_x = low_x.min(x);
			low_y = low_y.min(y);
			high_x = high_x.max(x);
			high_y = high_y.max(y);
		}
		if self.cells {
			let (left, right) = (low_x / POINTS.0 as f32, high_x / POINTS.0 as f32);
			let (top, bottom) = (low_y / POINTS.1 as f32, high_y / POINTS.1 as f32);
			// (one just beside the view is hidden by the cells at its border, one further out has none that could hide it)
			if right <= -PAST_LEFT_AND_BOTTOM || bottom <= -PAST_RIGHT_AND_TOP || left >= self.grid.0 as f32 + PAST_RIGHT_AND_TOP || top >= self.grid.1 as f32 + PAST_LEFT_AND_BOTTOM {
				return None;
			}
			let pixels = |low: f32, high: f32, cells: u32, points: u32| {
				let last = (cells - 1) as f32;
				let (first, end) = ((low - 0.5).floor().clamp(0.0, last), (high + 0.5).floor().clamp(0.0, last));
				(first as i64 * i64::from(points), (end as i64 + 1) * i64::from(points) - 1)
			};
			let ((x0, x1), (y0, y1)) = (pixels(left, right, self.grid.0, POINTS.0), pixels(top, bottom, self.grid.1, POINTS.1));
			return Some((nearest, (x0, y0), (x1, y1)));
		}
		let x0 = (low_x.floor().max(0.0) as i64).min(self.width as i64 - 1);
		let x1 = (high_x.ceil() as i64).saturating_sub(1).clamp(0, self.width as i64 - 1);
		let y0 = (low_y.floor().max(0.0) as i64).min(self.height as i64 - 1);
		let y1 = (high_y.ceil() as i64).saturating_sub(1).clamp(0, self.height as i64 - 1);
		// boxes thinner than a pixel still cover the one they fall in
		let (x1, y1) = (x1.max(x0), y1.max(y0));
		Some((nearest, (x0, y0), (x1, y1)))
	}

	/// Has the buffer hold what [`Culler::visible`] reads of `boxes` alone, the only boxes to be tested: a pixel none of
	/// them reads is not written ([`Culler::occlude`]), the depth of every one they read is as before. Their tests, for
	/// [`Culler::may_hide_bounded`] (none of a box reaching the near plane: it shows without reading a pixel).
	pub fn tests_only(&mut self, boxes: impl IntoIterator<Item = (Vec3, Vec3)>) -> Vec<Test> {
		let tests: Vec<Test> = boxes.into_iter().filter_map(|bounds| self.tested(corners(bounds))).map(|(nearest, (x0, y0), (x1, y1))| Test { pixels: (x0, y0, x1, y1), limit: hiding_limit(nearest) }).collect();
		let words = self.words();
		let mut reads = vec![0u64; words * self.height as usize];
		for test in &tests {
			let (x0, y0, x1, y1) = test.pixels;
			for y in y0 as usize..=y1 as usize {
				let row = &mut reads[y * words..(y + 1) * words];
				let (first, last) = (x0 as usize / 64, x1 as usize / 64);
				for (word, read) in (first..=last).zip(&mut row[first..=last]) {
					let base = (word * 64) as i32;
					*read |= span_bits(x0 as i32 - base, x1 as i32 - base);
				}
			}
		}
		self.reads = Some(reads);
		tests
	}

	/// Aggregate screen-space rectangle and furthest limit across `tests`, for O(1) rejection in
	/// [`Culler::may_hide_bounded`].
	pub fn tests_envelope(tests: &[Test]) -> Option<(i64, i64, i64, i64, f32)> {
		let mut iter = tests.iter();
		let first = iter.next()?;
		let (mut x0, mut y0, mut x1, mut y1) = first.pixels;
		let mut max_limit = first.limit;
		for test in iter {
			x0 = x0.min(test.pixels.0);
			y0 = y0.min(test.pixels.1);
			x1 = x1.max(test.pixels.2);
			y1 = y1.max(test.pixels.3);
			max_limit = max_limit.max(test.limit);
		}
		Some((x0, y0, x1, y1, max_limit))
	}

	/// Whether triangles within a world box may change what `tests` find ([`Culler::tests_only`]): write a pixel of a
	/// test's rectangle (their box's rectangle on screen a pixel wider on each side crosses it) nearer than its limit
	/// (their box's nearest corner is: what a triangle writes is no nearer than its nearest corner, 1/depth taken
	/// within EDGE of the triangle, nor than the box's by the view transform's rounding at the box's and the eye's
	/// distance from the origin). Writing no nearer than a test's limit, a pixel's depth stays on the same side of it.
	/// A box reaching the near plane, or one that does not project to a rectangle, may; an empty one never does.
	/// An optional precomputed [`Culler::tests_envelope`] gives O(1) rejection.
	pub fn may_hide_bounded(&self, (min, max): (Vec3, Vec3), tests: &[Test], envelope: Option<(i64, i64, i64, i64, f32)>) -> bool {
		if min.cmpgt(max).any() {
			return false;
		}
		let mut nearest = f32::INFINITY;
		let (mut low_x, mut low_y, mut high_x, mut high_y) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
		for corner in 0..8 {
			let point = Vec3::new(if corner & 1 == 0 { min.x } else { max.x }, if corner & 2 == 0 { min.y } else { max.y }, if corner & 4 == 0 { min.z } else { max.z });
			let view_point = self.view.transform_point3(point);
			if -view_point.z <= self.near {
				return true;
			}
			let (x, y, depth) = self.project(view_point);
			nearest = nearest.min(depth);
			low_x = low_x.min(x);
			low_y = low_y.min(y);
			high_x = high_x.max(x);
			high_y = high_y.max(y);
		}
		if ![low_x, low_y, high_x, high_y, nearest].iter().all(|value| value.is_finite()) {
			return true;
		}
		// (a pixel is written when its centre lies in a triangle: within its rectangle's whole pixels)
		let (left, right) = (low_x.floor() as i64 - 1, high_x.ceil() as i64 + 1);
		let (top, bottom) = (low_y.floor() as i64 - 1, high_y.ceil() as i64 + 1);
		let slack = 1e-5 * (self.eye.abs().max_element() + min.abs().max(max.abs()).max_element()) + 1e-3;
		let floor = nearest * (1.0 - 1e-4) - slack;
		if let Some((ax0, ay0, ax1, ay1, max_limit)) = envelope
			&& (left > ax1 || right < ax0 || top > ay1 || bottom < ay0 || floor >= max_limit)
		{
			return false;
		}
		tests.iter().any(|test| {
			let (x0, y0, x1, y1) = test.pixels;
			left <= x1 && right >= x0 && top <= y1 && bottom >= y0 && floor < test.limit
		})
	}

	/// Whether a world box shows past the occluders: some pixel of its screen rectangle has nothing
	/// in front of the box's nearest point. A box reaching the near plane always shows.
	pub fn visible(&self, bounds: (Vec3, Vec3)) -> bool {
		self.visible_box(corners(bounds))
	}

	/// [`Culler::visible`] of a box given by its corners, turned as it may be. On Roblox's grid ([`Culler::measured`]) one that
	/// lies beside the view, a cell or more past its border, always shows: Roblox takes parts out of the view by the box around
	/// them in the world, which may still touch it, and tests what is hidden by their own (client 0.751).
	pub fn visible_box(&self, corners: [Vec3; 8]) -> bool {
		let Some((nearest, (x0, y0), (x1, y1))) = self.tested(corners) else {
			return true;
		};
		let limit = hiding_limit(nearest);
		if (x1 - x0 + 1) * (y1 - y0 + 1) < TILED_PIXELS {
			return self.shows((x0, y0), (x1, y1), limit);
		}
		// a wide rectangle by tiles: one whose furthest depth is nearer than the limit holds no pixel that
		// shows, one wholly inside the rectangle whose furthest is not holds one, and of the rest (those the
		// rectangle's edges cross) the pixels inside it are read. A hidden box read every pixel of its
		// rectangle: a wall across the view all of the buffer's, for each box behind it.
		let furthest = self.furthest();
		let (tile, across) = (TILE as i64, self.width.div_ceil(TILE) as i64);
		for ty in y0 / tile..=y1 / tile {
			for tx in x0 / tile..=x1 / tile {
				if furthest[(ty * across + tx) as usize] >= limit {
					let (left, top) = (tx * tile, ty * tile);
					let (right, bottom) = ((left + tile - 1).min(self.width as i64 - 1), (top + tile - 1).min(self.height as i64 - 1));
					let whole = left >= x0 && right <= x1 && top >= y0 && bottom <= y1;
					if whole || self.shows((left.max(x0), top.max(y0)), (right.min(x1), bottom.min(y1)), limit) {
						return true;
					}
				}
			}
		}
		false
	}

	/// [`Culler::visible`] reading every pixel of the box's rectangle, as it did before the tiles.
	#[cfg(test)]
	fn visible_by_pixels(&self, (min, max): (Vec3, Vec3)) -> bool {
		let mut nearest = f32::INFINITY;
		let (mut low_x, mut low_y, mut high_x, mut high_y) = (f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY);
		for corner in 0..8 {
			let point = Vec3::new(if corner & 1 == 0 { min.x } else { max.x }, if corner & 2 == 0 { min.y } else { max.y }, if corner & 4 == 0 { min.z } else { max.z });
			let view_point = self.view.transform_point3(point);
			if -view_point.z <= self.near {
				return true;
			}
			let (x, y, depth) = self.project(view_point);
			nearest = nearest.min(depth);
			low_x = low_x.min(x);
			low_y = low_y.min(y);
			high_x = high_x.max(x);
			high_y = high_y.max(y);
		}
		let x0 = (low_x.floor().max(0.0) as i64).min(self.width as i64 - 1);
		let x1 = (high_x.ceil() as i64).saturating_sub(1).clamp(0, self.width as i64 - 1);
		let y0 = (low_y.floor().max(0.0) as i64).min(self.height as i64 - 1);
		let y1 = (high_y.ceil() as i64).saturating_sub(1).clamp(0, self.height as i64 - 1);
		let (x1, y1) = (x1.max(x0), y1.max(y0));
		let limit = hiding_limit(nearest);
		for y in y0..=y1 {
			let row = (y as u32 * self.width) as usize;
			for x in x0..=x1 {
				if self.depth[row + x as usize] >= limit {
					return true;
				}
			}
		}
		false
	}

	/// Whether a pixel of the rectangle (first and last, both in) has nothing nearer than `limit`.
	fn shows(&self, (x0, y0): (i64, i64), (x1, y1): (i64, i64), limit: f32) -> bool {
		for y in y0..=y1 {
			let row = (y as u32 * self.width) as usize;
			for x in x0..=x1 {
				if self.depth[row + x as usize] >= limit {
					return true;
				}
			}
		}
		false
	}

	/// The furthest depth in each tile, as the buffer is now.
	fn furthest(&self) -> &[f32] {
		self.tiles.get_or_init(|| {
			let (across, down) = (self.width.div_ceil(TILE), self.height.div_ceil(TILE));
			let mut tiles = vec![f32::NEG_INFINITY; (across * down) as usize];
			for y in 0..self.height {
				let row = &self.depth[(y * self.width) as usize..((y + 1) * self.width) as usize];
				let tile_row = &mut tiles[(y / TILE * across) as usize..((y / TILE + 1) * across) as usize];
				for (tile, pixels) in tile_row.iter_mut().zip(row.chunks(TILE as usize)) {
					for depth in pixels {
						if *depth > *tile {
							*tile = *depth;
						}
					}
				}
			}
			tiles
		})
	}
}

/// The eight corners of a box: a part's (its CFrame and Size) or any oriented box.
pub fn box_corners(cframe: &Affine3A, size: Vec3) -> [Vec3; 8] {
	let half = size * 0.5;
	std::array::from_fn(|corner| {
		let local = Vec3::new(if corner & 1 == 0 { -half.x } else { half.x }, if corner & 2 == 0 { -half.y } else { half.y }, if corner & 4 == 0 { -half.z } else { half.z });
		cframe.transform_point3(local)
	})
}

/// The corners of a world-aligned box.
pub fn corners((min, max): (Vec3, Vec3)) -> [Vec3; 8] {
	std::array::from_fn(|corner| Vec3::new(if corner & 1 == 0 { min.x } else { max.x }, if corner & 2 == 0 { min.y } else { max.y }, if corner & 4 == 0 { min.z } else { max.z }))
}

/// The world-aligned box around an oriented one.
pub fn world_box(cframe: &Affine3A, size: Vec3) -> (Vec3, Vec3) {
	let extent = Vec3::from(cframe.matrix3.abs() * glam::Vec3A::from(size * 0.5));
	let center = Vec3::from(cframe.translation);
	(center - extent, center + extent)
}

/// A box's faces as indices of [`box_corners`] (bit 0 x, bit 1 y, bit 2 z).
#[doc(hidden)]
pub const FACES: [[usize; 4]; 6] = [[1, 3, 7, 5], [0, 4, 6, 2], [2, 6, 7, 3], [0, 1, 5, 4], [4, 5, 7, 6], [0, 2, 3, 1]];

/// A block's twelve triangles, as indices of [`box_corners`].
const BLOCK: [[u16; 3]; 12] = {
	let mut out = [[0; 3]; 12];
	let mut face = 0;
	while face < 6 {
		let [a, b, c, d] = FACES[face];
		out[face * 2] = [a as u16, b as u16, c as u16];
		out[face * 2 + 1] = [a as u16, c as u16, d as u16];
		face += 1;
	}
	out
};

/// A block's twelve triangles.
pub fn block_triangles(cframe: &Affine3A, size: Vec3) -> [[Vec3; 3]; 12] {
	let corners = box_corners(cframe, size);
	BLOCK.map(|triangle| triangle.map(|corner| corners[corner as usize]))
}

/// The triangles of a mesh cheap enough to occlude, each distinct position once.
#[derive(Clone, Debug, PartialEq)]
pub struct Hull {
	positions: Vec<Vec3>,
	triangles: Vec<[u16; 3]>,
}

impl Hull {
	/// None when they have more positions than 16 bits count.
	pub fn new(triangles: &[[Vec3; 3]]) -> Option<Self> {
		let mut places = std::collections::HashMap::new();
		let mut positions = Vec::new();
		let mut indices = Vec::with_capacity(triangles.len());
		for triangle in triangles {
			let mut corners = [0u16; 3];
			for (corner, point) in corners.iter_mut().zip(triangle) {
				*corner = match places.entry(point.to_array().map(f32::to_bits)) {
					std::collections::hash_map::Entry::Occupied(place) => *place.get(),
					std::collections::hash_map::Entry::Vacant(place) => {
						positions.push(*point);
						*place.insert(u16::try_from(positions.len() - 1).ok()?)
					}
				};
			}
			indices.push(corners);
		}
		positions.shrink_to_fit();
		Some(Self { positions, triangles: indices })
	}

	/// Furthest vertex along a direction in the mesh's own coordinates.
	#[doc(hidden)]
	pub fn support(&self, direction: Vec3) -> Option<f32> {
		self.positions.iter().map(|point| point.dot(direction)).reduce(f32::max)
	}

	pub fn bytes(&self) -> usize {
		std::mem::size_of_val(&self.positions[..]) + std::mem::size_of_val(&self.triangles[..])
	}
}

/// What an occluder rasterizes, in the world.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
	/// A box, by its corners ([`box_corners`]).
	Block([Vec3; 8]),
	/// A mesh's triangles, which every part showing it shares, as one part places them: `middle` of the mesh at the middle of
	/// `cframe`, `scale` times as large.
	Mesh { hull: std::sync::Arc<Hull>, cframe: Affine3A, middle: Vec3, scale: Vec3 },
}

impl Shape {
	pub fn block(cframe: &Affine3A, size: Vec3) -> Self {
		Self::Block(box_corners(cframe, size))
	}

	/// How many triangles it has.
	pub fn count(&self) -> usize {
		self.indices().len()
	}

	/// Its triangles, as places in what [`Shape::corners`] goes through.
	fn indices(&self) -> &[[u16; 3]] {
		match self {
			Self::Block(_) => &BLOCK,
			Self::Mesh { hull, .. } => &hull.triangles,
		}
	}

	/// Each of its corners in the world, once.
	fn corners(&self, mut each: impl FnMut(Vec3)) {
		match self {
			Self::Block(corners) => corners.iter().copied().for_each(each),
			Self::Mesh { hull, cframe, middle, scale } => {
				for &point in &hull.positions {
					each(cframe.transform_point3((point - *middle) * *scale));
				}
			}
		}
	}

	/// The box it lies in (an empty one when it has no triangle: min above max).
	pub fn bounds(&self) -> (Vec3, Vec3) {
		let (mut min, mut max) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
		self.corners(|point| (min, max) = (min.min(point), max.max(point)));
		(min, max)
	}

	/// Its triangles in the world, one by one (tests).
	#[doc(hidden)]
	pub fn triangles(&self) -> Vec<[Vec3; 3]> {
		let mut corners = Vec::new();
		self.corners(|point| corners.push(point));
		self.indices().iter().map(|triangle| triangle.map(|corner| corners[corner as usize])).collect()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_hidden_box_credits_the_owner_of_most_tested_samples() {
		let camera = Camera::perspective(Vec3::ZERO, Affine3A::IDENTITY, 70.0, 0.1);
		let mut culler = Culler::measured(&camera, 16.0 / 9.0);
		let point = Vec3::new(0.0, 0.0, -10.0);
		let target = [point; 8];
		// At the intersection of four cells, the test reads both samples of each.
		culler.depth.fill(1.0);
		culler.owner.fill(7);
		let center = (culler.height / 2 * culler.width + culler.width / 2) as usize;
		culler.owner[center] = 3;
		assert!(!culler.visible_box(target));
		assert_eq!(culler.hidden_by(target), Some(7));
	}

	#[test]
	fn a_pixel_nearer_than_a_triangle_can_write_is_passed_over_with_the_same_buffer() {
		let mut seed = 0x2545_f491_4f6c_dd1du64;
		let mut random = move || {
			seed ^= seed << 13;
			seed ^= seed >> 7;
			seed ^= seed << 17;
			(seed >> 40) as f32 / (1u64 << 24) as f32
		};
		let (mut views, mut written, mut passed) = (0, 0usize, 0usize);
		for view in 0..120 {
			let eye = Vec3::new(random() * 60.0 - 30.0, random() * 20.0 + 1.0, random() * 60.0 - 30.0);
			let world = Affine3A::look_at_rh(eye, Vec3::new(0.0, 1.0, 0.0), Vec3::Y).inverse();
			let camera = Camera { eye, world, fov: 30.0 + random() * 70.0, near: 0.1, pull: 0.0 };
			let (mut skipping, mut plain) = (Culler::new(&camera, 16.0 / 9.0), Culler::new(&camera, 16.0 / 9.0));
			plain.skips_nearer = false;
			if view % 2 == 1 {
				// (half the views read a few boxes' pixels alone)
				let boxes: Vec<(Vec3, Vec3)> = (0..1 + (random() * 8.0) as usize).map(|_| {
					let centre = Vec3::new(random() * 40.0 - 20.0, random() * 8.0, random() * 40.0 - 20.0);
					let half = Vec3::splat(random() * 3.0 + 0.1);
					(centre - half, centre + half)
				}).collect();
				skipping.tests_only(boxes.iter().copied());
				plain.tests_only(boxes.iter().copied());
			}
			for rank in 0..60u16 {
				// blocks, thin walls, and corners near the eye (depths far apart within a triangle)
				let place = Vec3::new(random() * 50.0 - 25.0, random() * 10.0, random() * 50.0 - 25.0);
				let near_eye = rank % 7 == 0;
				let place = if near_eye { eye + (place - eye).normalize_or_zero() * (random() * 2.0 + 0.02) } else { place };
				let rotation = glam::Quat::from_euler(glam::EulerRot::XYZ, random() * 6.3, random() * 6.3, random() * 6.3);
				let size = Vec3::new(random() * 15.0 + 0.05, random() * 15.0 + 0.05, if rank % 3 == 0 { 0.05 } else { random() * 15.0 + 0.05 });
				let triangles = block_triangles(&Affine3A::from_rotation_translation(rotation, place), size);
				skipping.occlude_as(&triangles, rank);
				plain.occlude_as(&triangles, rank);
			}
			let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits());
			assert!(same(&skipping.depth, &plain.depth) && skipping.owner == plain.owner, "view {view} from {eye:?}");
			(written, passed) = (written + plain.depth.iter().filter(|depth| depth.is_finite()).count(), passed + skipping.passed_over.get());
			assert_eq!(plain.passed_over.get(), 0);
			views += 1;
		}
		assert!(views == 120 && written > 100_000 && passed > 100_000, "{views} views, {written} pixels written, {passed} passed over");
	}

	#[test]
	fn occluders_filled_in_bands_make_the_buffer_they_make_one_by_one() {
		let mut seed = 0x9e37_79b9_7f4a_7c15u64;
		let mut random = move || {
			seed ^= seed << 13;
			seed ^= seed >> 7;
			seed ^= seed << 17;
			(seed >> 40) as f32 / (1u64 << 24) as f32
		};
		let (mut written, mut passed, mut banded) = (0usize, 0usize, 0);
		for view in 0..120 {
			let eye = Vec3::new(random() * 60.0 - 30.0, random() * 20.0 + 1.0, random() * 60.0 - 30.0);
			let world = Affine3A::look_at_rh(eye, Vec3::new(random() * 4.0 - 2.0, random() * 2.0, random() * 4.0 - 2.0), Vec3::Y).inverse();
			let camera = Camera { eye, world, fov: 30.0 + random() * 70.0, near: 0.1, pull: 0.0 };
			let aspect = [16.0 / 9.0, 4.0 / 3.0, 21.0 / 9.0, 1.0][view % 4];
			let (mut bands, mut one_by_one) = (Culler::new(&camera, aspect), Culler::new(&camera, aspect));
			if view % 2 == 1 {
				// (half the views read a few boxes' pixels alone)
				let boxes: Vec<(Vec3, Vec3)> = (0..1 + (random() * 8.0) as usize).map(|_| {
					let centre = Vec3::new(random() * 40.0 - 20.0, random() * 8.0, random() * 40.0 - 20.0);
					let half = Vec3::splat(random() * 3.0 + 0.1);
					(centre - half, centre + half)
				}).collect();
				bands.tests_only(boxes.iter().copied());
				one_by_one.tests_only(boxes.iter().copied());
			}
			let blocks = if view % 10 == 0 { 1 } else { 60 };
			let occluders: Vec<(Shape, u16)> = (0..blocks as u16).map(|rank| {
				// blocks, thin walls, and corners near the eye (depths far apart within a triangle)
				let place = Vec3::new(random() * 50.0 - 25.0, random() * 10.0, random() * 50.0 - 25.0);
				let place = if rank % 7 == 0 { eye + (place - eye).normalize_or_zero() * (random() * 2.0 + 0.02) } else { place };
				let rotation = glam::Quat::from_euler(glam::EulerRot::XYZ, random() * 6.3, random() * 6.3, random() * 6.3);
				let size = Vec3::new(random() * 15.0 + 0.05, random() * 15.0 + 0.05, if rank % 3 == 0 { 0.05 } else { random() * 15.0 + 0.05 });
				let cframe = Affine3A::from_rotation_translation(rotation, place);
				let shape = if rank % 2 == 0 {
					Shape::block(&cframe, size)
				} else {
					// a mesh of a few triangles between a few points, some of them twice
					let points: Vec<Vec3> = (0..12).map(|_| Vec3::new(random() - 0.5, random() - 0.5, random() - 0.5)).collect();
					let mesh: Vec<[Vec3; 3]> = (0..20).map(|_| std::array::from_fn(|_| points[(random() * 12.0) as usize])).collect();
					let (middle, scale) = (Vec3::new(random(), random(), random()) * 0.2, size / 0.9);
					let shape = Shape::Mesh { hull: std::sync::Arc::new(Hull::new(&mesh).unwrap()), cframe, middle, scale };
					// (as each triangle placed by itself)
					let alone: Vec<[Vec3; 3]> = mesh.iter().map(|triangle| triangle.map(|point| cframe.transform_point3((point - middle) * scale))).collect();
					assert_eq!(shape.triangles(), alone);
					shape
				};
				(shape, rank % 5)
			}).collect();
			// (the tiles read before the occluders, made again after)
			let probe = (Vec3::new(-1.0, 0.0, -1.0), Vec3::new(1.0, 2.0, 1.0));
			assert_eq!(bands.visible(probe), one_by_one.visible(probe));
			for (shape, owner) in &occluders {
				one_by_one.occlude_as(&shape.triangles(), *owner);
			}
			bands.occlude_all(occluders.iter().map(|(shape, owner)| (shape, *owner)));
			let same = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| a.to_bits() == b.to_bits());
			assert!(same(&bands.depth, &one_by_one.depth) && bands.owner == one_by_one.owner, "view {view} from {eye:?}");
			assert_eq!(bands.passed_over.get(), one_by_one.passed_over.get(), "view {view}");
			assert_eq!(bands.furthest(), one_by_one.furthest(), "view {view}");
			assert_eq!(bands.visible(probe), one_by_one.visible(probe), "view {view}");
			// (and on the grid Roblox tests boxes on, some occluders drawn after the others)
			let (mut grid, mut apart) = (Culler::measured(&camera, aspect), Culler::measured(&camera, aspect));
			for (shape, owner) in &occluders {
				apart.occlude_as(&shape.triangles(), *owner);
			}
			let (first, late) = occluders.split_at(occluders.len() / 2);
			for some in [first, late] {
				grid.occlude_all(some.iter().map(|(shape, owner)| (shape, *owner)));
			}
			assert!(same(&grid.depth, &apart.depth) && grid.owner == apart.owner && grid.writer == apart.writer, "view {view} from {eye:?} on the grid");
			assert_eq!(grid.visible(probe), apart.visible(probe), "view {view} on the grid");
			(written, passed) = (written + bands.depth.iter().filter(|depth| depth.is_finite()).count(), passed + bands.passed_over.get());
			banded += usize::from(blocks > 1);
		}
		assert!(banded > 100 && written > 100_000 && passed > 10_000, "{banded} views in bands, {written} pixels written, {passed} passed over");
	}

	fn camera() -> Camera {
		// at the origin looking down -Z
		Camera { eye: Vec3::ZERO, world: Affine3A::IDENTITY, fov: 70.0, near: 0.1, pull: 0.0 }
	}

	// Looking straight down, move a roof and wall seam by whole rows of the grid.
	// Each bit records whether a small box behind the seam shows, from left to right.
	fn seam(row: f32, reflected: bool, shallow: bool) -> [bool; 4] {
		let mut culler = Culler::measured(&camera(), 16.0 / 9.0);
		let sign = if reflected { -1.0 } else { 1.0 };
		let roof = Vec3::new(-3.562, sign * (121.341 - row * 41.87645), -7688.586);
		let wall = Vec3::new(0.618, sign * (449.455 - row * 42.85432), -7839.967);
		for (center, size) in [(roof, Vec3::new(417.726, 556.41, 66.895)), (wall, Vec3::new(333.715, 73.965, 373.33))] {
			culler.occlude_as(&block_triangles(&Affine3A::from_translation(center), size), 1);
		}
		let (step, height, depth) = if shallow { (37.83065, 340.476, 7780.0) } else { (38.7851, 392.6992 - row * 43.63324, 7976.285) };
		[-3.0, -1.0, 1.0, 3.0].map(|x| {
			let center = Vec3::new(x * step, sign * height, -depth);
			culler.visible_box(box_corners(&Affine3A::from_translation(center), Vec3::new(14.456, 7.49, 11.422)))
		})
	}

	#[test]
	fn a_reflected_seam_shows_all_four_boxes() {
		assert_eq!(seam(0.0, true, false), [true; 4]);
		assert_eq!(seam(0.0, false, false), [false, true, false, true]);
	}

	#[test]
	fn seam_depth_follows_the_column_as_coverage_rotates() {
		let pairs = [-2.0, -1.0, 0.0, 1.0].map(|row| {
			let [left, right, ..] = seam(row, false, false);
			[left, right]
		});
		assert_eq!(pairs, [[true, false], [true, true], [false, true], [false, false]]);
		assert_eq!(&seam(1.0, false, true)[..2], &[true, true]);
	}

	// Five walls leave a hole an eighth of a cell wide and high. The same 12 triangles
	// behind it appeared or disappeared in Studio as the hole moved (notes/occlusion.md).
	#[test]
	fn an_opening_must_meet_both_coordinates_of_one_sample() {
		let camera = Camera { fov: 90.0, ..camera() };
		let wall = |x0: f32, x1: f32, y0: f32, y1: f32, d: f32| {
			let scale = Vec3::new(d / 144.0, d / 128.0, 1.0);
			let center = Vec3::new((x0 + x1) * 0.5 - 256.0, 128.0 - (y0 + y1) * 0.5, -d - 0.05);
			block_triangles(&Affine3A::from_translation(center * scale), Vec3::new(x1 - x0, y1 - y0, 0.1) * scale)
		};
		let shows = |x: f32, y: f32| {
			let mut c = Culler::measured(&camera, 16.0 / 9.0);
			let half = 0.0625;
			// A second, fixed opening between sample columns.
			let spare = 272.375;
			for (left, right) in [(192.0, x - half), (x + half, spare - half), (spare + half, 320.0)] {
				c.occlude_as(&wall(left, right, 64.0, 192.0, 72.0), 0);
			}
			for (top, bottom) in [(64.0, y - half), (y + half, 192.0)] {
				c.occlude_as(&wall(192.0, 320.0, top, bottom, 74.0), 0);
			}
			c.visible((Vec3::new(-24.0, -18.0, -144.1), Vec3::new(24.0, 18.0, -144.0)))
		};
		for (x, y, expected) in [
			(248.125, 128.125, true), (248.125, 128.375, false), (248.375, 128.125, false),
			(248.625, 128.625, true), (250.375, 128.125, false), (250.375, 128.375, true),
			(248.125, 129.375, true), (257.125, 121.125, true), (257.125, 121.625, false),
			(259.375, 121.875, true), (259.375, 121.375, false), (259.875, 121.375, true),
		] {
			assert_eq!(shows(x, y), expected, "hole at {x}, {y}");
		}
	}

	#[test]
	fn a_wall_hides_what_is_behind_it() {
		let mut culler = Culler::new(&camera(), 1.5);
		for triangle in block_triangles(&Affine3A::from_translation(Vec3::new(0.0, 0.0, -20.0)), Vec3::new(400.0, 400.0, 1.0)) {
			culler.occlude(triangle);
		}
		let behind = (Vec3::new(-1.0, -1.0, -42.0), Vec3::new(1.0, 1.0, -40.0));
		let in_front = (Vec3::new(-1.0, -1.0, -12.0), Vec3::new(1.0, 1.0, -10.0));
		assert!(culler.in_frustum(behind));
		assert!(!culler.visible(behind));
		assert!(culler.visible(in_front));
		// the wall's own box shows
		assert!(culler.visible(world_box(&Affine3A::from_translation(Vec3::new(0.0, 0.0, -20.0)), Vec3::new(400.0, 400.0, 1.0))));
	}

	#[test]
	fn a_face_turned_away_hides_nothing() {
		let wall = block_triangles(&Affine3A::from_translation(Vec3::new(0.0, 0.0, -20.0)), Vec3::new(400.0, 400.0, 1.0));
		let normal = |triangle: &[Vec3; 3]| (triangle[1] - triangle[0]).cross(triangle[2] - triangle[0]);
		let behind = (Vec3::new(-1.0, -1.0, -42.0), Vec3::new(1.0, 1.0, -40.0));
		// the wall's far face alone, its back to the camera
		let mut culler = Culler::new(&camera(), 1.5);
		for triangle in wall.iter().filter(|triangle| normal(triangle).z < 0.0) {
			culler.occlude(*triangle);
		}
		assert!(culler.visible(behind));
		// its near face
		for triangle in wall.iter().filter(|triangle| normal(triangle).z > 0.0) {
			culler.occlude(*triangle);
		}
		assert!(!culler.visible(behind));
	}

	#[test]
	fn the_frustum_leaves_out_what_is_behind_the_camera() {
		let culler = Culler::new(&camera(), 1.5);
		assert!(!culler.in_frustum((Vec3::new(-1.0, -1.0, 10.0), Vec3::new(1.0, 1.0, 12.0))));
		assert!(culler.in_frustum((Vec3::new(-1.0, -1.0, -12.0), Vec3::new(1.0, 1.0, -10.0))));
		// far off to the side
		assert!(!culler.in_frustum((Vec3::new(200.0, -1.0, -12.0), Vec3::new(202.0, 1.0, -10.0))));
	}

	#[test]
	fn a_distant_camera_keeps_the_full_view_distance() {
		for pull in [0.0, 5_000.0] {
			let eye = Vec3::Y * (95_000.0 + pull);
			let world = Affine3A::from_translation(eye) * Affine3A::from_rotation_x(-std::f32::consts::FRAC_PI_2);
			let view = Culler::measured(&Camera { eye, world, pull, ..camera() }, 16.0 / 9.0);
			let sees = |height| view.in_frustum(world_box(&Affine3A::from_translation(Vec3::Y * height), Vec3::splat(2.0)));
			assert!(sees(-100.0));
			assert!(sees(-5_000.0));
			assert!(!sees(-5_002.0));
		}
	}

	#[test]
	fn a_walls_diagonal_hides_what_is_behind_it() {
		// a 4:3 view, the wall's two triangles meeting on a diagonal through the buffer's pixel centres
		let mut culler = Culler::new(&camera(), 4.0 / 3.0);
		culler.occlude_as(&block_triangles(&Affine3A::from_translation(Vec3::new(0.0, 0.0, -30.0)), Vec3::new(10.0, 10.0, 1.0)), 0);
		assert!(!culler.visible((Vec3::new(-1.1, -1.1, -37.1), Vec3::new(1.1, 1.1, -34.9))));
	}

	/// Boxes of every size among random occluders, tested between the occluders' draws too: by tiles a box
	/// shows exactly when one of its rectangle's pixels does.
	#[test]
	fn boxes_show_by_tiles_as_by_their_pixels() {
		let mut seed = 0x51ed_270bu32;
		let mut random = move || {
			seed ^= seed << 13;
			seed ^= seed >> 17;
			seed ^= seed << 5;
			seed as f32 / u32::MAX as f32
		};
		let (mut shown, mut hidden, mut wide) = (0, 0, 0);
		for (view, aspect) in [1.0f32, 16.0 / 9.0, 0.6, 4.0 / 3.0].into_iter().enumerate() {
			let mut culler = Culler::new(&camera(), aspect);
			for round in 0..40 {
				// walls, pillars and slabs at random depths, some turned, some with gaps between them
				for _ in 0..3 {
					let center = Vec3::new(random() * 120.0 - 60.0, random() * 80.0 - 40.0, -(8.0 + random() * 150.0));
					let size = match (random() * 4.0) as u32 {
						0 => Vec3::new(20.0 + random() * 200.0, 20.0 + random() * 200.0, 1.0),
						1 => Vec3::new(1.0 + random() * 6.0, 30.0 + random() * 100.0, 1.0 + random() * 6.0),
						2 => Vec3::new(30.0 + random() * 100.0, 1.0 + random() * 4.0, 30.0 + random() * 100.0),
						_ => Vec3::splat(2.0 + random() * 25.0),
					};
					let turn = glam::Quat::from_euler(glam::EulerRot::YXZ, random() * 6.0 * (view % 2) as f32, random() * 0.6, 0.0);
					culler.occlude_as(&block_triangles(&Affine3A::from_rotation_translation(turn, center), size), round as u16);
				}
				for _ in 0..400 {
					let center = Vec3::new(random() * 300.0 - 150.0, random() * 200.0 - 100.0, -(1.0 + random() * 260.0));
					let half = Vec3::new(random(), random(), random()) * if random() < 0.3 { 60.0 } else { 6.0 } + Vec3::splat(0.05);
					let bounds = (center - half, center + half);
					let (by_tiles, by_pixels) = (culler.visible(bounds), culler.visible_by_pixels(bounds));
					assert_eq!(by_tiles, by_pixels, "view {view} round {round}: the box {bounds:?}");
					shown += usize::from(by_tiles);
					hidden += usize::from(!by_tiles);
					wide += usize::from(culler.screen_extent(bounds).0 >= TILED_PIXELS as f32);
				}
			}
		}
		assert!(shown > 5000 && hidden > 5000 && wide > 5000, "{shown} boxes shown, {hidden} hidden, {wide} wide enough for the tiles");
	}

	/// The grid's cells in windows of these pixels, as client 0.751 spaced the places a wall hides to.
	#[test]
	fn the_grid_follows_the_windows_shape() {
		for ((wide, high), cells) in [
			((540, 960), (256, 512)),
			((720, 720), (368, 352)),
			((900, 720), (448, 288)),
			((960, 720), (448, 288)),
			((1030, 720), (448, 288)),
			((1152, 720), (512, 256)),
			((1600, 900), (512, 256)),
			((1920, 1080), (512, 256)),
			((1688, 780), (512, 224)),
			((1600, 720), (512, 224)),
			((1706, 720), (512, 224)),
			((1800, 600), (512, 192)),
			((1800, 540), (512, 192)),
		] {
			assert_eq!(grid(wide as f32 / high as f32), cells, "{wide} x {high}");
		}
	}

	/// A block 60 studs away behind walls at 10, as client 0.751 showed and hid it in a 1920 x 1080 view (pixels from the
	/// view's left and bottom).
	#[test]
	fn boxes_show_past_a_walls_edges_and_through_gaps_where_they_do_in_roblox() {
		let ty = 35f32.to_radians().tan();
		let tx = ty * 1920.0 / 1080.0;
		// a block whose near face covers these pixels of the view at `depth`
		let block = |(x0, x1): (f32, f32), (y0, y1): (f32, f32), depth: f32, thick: f32| {
			let (x0, x1, y0, y1) = ((x0 / 960.0 - 1.0) * tx * depth, (x1 / 960.0 - 1.0) * tx * depth, (y0 / 540.0 - 1.0) * ty * depth, (y1 / 540.0 - 1.0) * ty * depth);
			(Affine3A::from_translation(Vec3::new((x0 + x1) * 0.5, (y0 + y1) * 0.5, -depth - thick * 0.5)), Vec3::new(x1 - x0, y1 - y0, thick))
		};
		let shows = |walls: &[(Affine3A, Vec3)], (cframe, size): (Affine3A, Vec3)| {
			let mut culler = Culler::measured(&camera(), 1920.0 / 1080.0);
			for (wall, size) in walls {
				culler.occlude_as(&block_triangles(wall, *size), 0);
			}
			culler.visible(world_box(&cframe, size))
		};
		// a wall's right edge, and how far to the right the block reaches before it shows
		for (edge, reach) in [(1248.0, 1246.9), (1249.25, 1246.9), (1250.5, 1246.9), (1251.75, 1250.7), (1253.0, 1250.7), (1254.25, 1250.6), (1256.75, 1254.4), (1258.0, 1254.3), (1260.5, 1258.2), (1261.75, 1258.1), (1263.0, 1262.0), (1264.25, 1262.0)] {
			let wall = [block((480.0, edge), (270.0, 810.0), 10.0, 0.2)];
			for (past, expected) in [(-0.5, false), (0.5, true)] {
				assert_eq!(shows(&wall, block((1056.0, reach + past), (486.0, 594.0), 60.0, 0.05)), expected, "the wall to {edge}, the block to {reach} {past:+}");
			}
		}
		// its top edge
		for (edge, reach) in [(702.0, 698.2), (703.25, 698.2), (704.5, 702.3), (705.75, 702.4), (707.0, 702.4), (708.25, 706.7), (709.5, 706.6), (710.75, 706.7), (713.25, 710.9), (714.5, 710.8), (715.75, 710.7), (717.0, 715.0), (718.25, 715.1)] {
			let wall = [block((480.0, 1440.0), (270.0, edge), 10.0, 0.2)];
			for (past, expected) in [(-0.5, false), (0.5, true)] {
				assert_eq!(shows(&wall, block((864.0, 1056.0), (594.0, reach + past), 60.0, 0.05)), expected, "the wall up to {edge}, the block to {reach} {past:+}");
			}
		}
		// two walls side by side, `gap` pixels between them from `from` on (the second one's side, 0.2 studs deep, stands in
		// the first two pixels of it)
		for (from, gap, expected) in [(1056.0, 0.0, false), (1056.0, 2.0, false), (1056.0, 3.0, true), (1056.0, 4.0, true), (1057.25, 2.0, false), (1057.25, 3.0, false), (1057.25, 4.0, true), (1058.5, 2.0, false), (1058.5, 4.0, true)] {
			let walls = [block((480.0, from), (270.0, 810.0), 10.0, 0.2), block((from + gap, 1440.0), (270.0, 810.0), 10.0, 0.2)];
			assert_eq!(shows(&walls, block((864.0, 1248.0), (486.0, 702.0), 60.0, 0.05)), expected, "a gap of {gap} from {from}");
		}
		// a block reaching past the view's right side behind a wall that ends just past it
		for reach in [0.1, 0.5, 6.0] {
			let wall = [block((480.0, 1920.0 + reach * 960.0), (270.0, 810.0), 10.0, 0.2)];
			for sliver in [2.0, 16.0, 200.0] {
				assert!(!shows(&wall, block((1920.0 - sliver, 2112.0), (486.0, 594.0), 60.0, 0.05)), "{sliver} pixels of a block in view, the wall {reach} past it");
			}
		}
	}

	/// Walls of a hundredth of a stud at 10 studs in client 0.751, 1280 x 720, a bar behind them at 60: how far into a cell the
	/// left one must reach for the bar to hide while a second one stands from .6 of the cell or from its end on, and how far in
	/// the second may begin while the first ends at the cell or at .6 of it. The same down the picture (camera rolled a quarter).
	#[test]
	fn long_slits_measure_the_sample_positions_along_each_axis() {
		let ty = 35f32.to_radians().tan();
		let hides = |down: bool, cell: f32, first: f32, second: f32| {
			let (half, tan) = if down { (128.0, ty) } else { (256.0, ty * 16.0 / 9.0) };
			let slab = |from: f32, to: f32, long: f32, depth: f32| {
				let (from, to) = ((from / half - 1.0) * tan * depth, (to / half - 1.0) * tan * depth);
				let (middle, across, long) = ((from + to) * 0.5, to - from, long * depth);
				let (center, size) = if down { (Vec3::new(0.0, -middle, -depth - 0.005), Vec3::new(long, across, 0.01)) } else { (Vec3::new(middle, 0.0, -depth - 0.005), Vec3::new(across, long, 0.01)) };
				(Affine3A::from_translation(center), size)
			};
			let mut culler = Culler::measured(&camera(), 16.0 / 9.0);
			for (wall, size) in [slab(cell - 60.0, cell + first, 0.6, 10.0), slab(cell + second, cell + 61.0, 0.6, 10.0)] {
				culler.occlude_as(&block_triangles(&wall, size), 0);
			}
			let (bar, size) = slab(cell - 6.0, cell + 7.0, 0.2, 60.0);
			!culler.visible(world_box(&bar, size))
		};
		// (down?, the cell, the first wall's end with the second's at .6 and at 1, the second's with the first's at 0 and at .6)
		for (down, cell, to_six, to_end, from_start, from_six) in [
			(false, 70.0, 0.173, 0.68, 0.383, 0.893),
			(false, 200.0, 0.07, 0.555, 0.133, f32::NAN),
			(false, 254.0, 0.361, 0.852, 0.383, 0.893),
			(false, 255.0, 0.361, 0.852, 0.398, 0.877),
			(false, 256.0, 0.127, 0.617, 0.148, 0.643),
			(false, 335.0, 0.361, 0.867, 0.477, 0.955),
			(false, 336.0, 0.127, 0.617, 0.227, 0.721),
			(true, 61.0, 0.295, 0.789, 0.133, 0.893),
			(true, 126.0, 0.361, 0.852, 0.133, 0.643),
			(true, 200.0, 0.361, 0.867, 0.211, 0.713),
		] {
			for (end, second) in [(to_six, 0.6), (to_end, 1.0)] {
				assert_eq!([-0.03, 0.03].map(|past| hides(down, cell, end + past, second)), [false, true], "cell {cell}, down {down}, a wall to {end}, one from {second}");
			}
			for (first, start) in [(0.0, from_start), (0.6, from_six)].into_iter().filter(|(_, start)| start.is_finite()) {
				assert_eq!([-0.03, 0.03].map(|past| hides(down, cell, first, start + past)), [true, false], "cell {cell}, down {down}, a wall to {first}, one from {start}");
			}
		}
	}

	/// A bar just past the picture's border in client 0.751, everything in the picture behind a wall: hidden to half a cell past
	/// its right and top side, to 7/8 of one past its left and bottom (2.5 x 2.81 pixels each at 1280 x 720).
	#[test]
	fn the_borders_cells_hide_a_box_just_beside_the_view() {
		let mut culler = Culler::measured(&camera(), 16.0 / 9.0);
		culler.occlude_as(&block_triangles(&Affine3A::from_translation(Vec3::new(0.0, 0.0, -10.0)), Vec3::new(80.0, 80.0, 0.2)), 0);
		let ty = 35f32.to_radians().tan();
		for (way, tan, pixels, limit) in [(Vec3::X, ty * 16.0 / 9.0, 640.0, 1.26), (Vec3::NEG_X, ty * 16.0 / 9.0, 640.0, 2.19), (Vec3::Y, ty, 360.0, 1.4), (Vec3::NEG_Y, ty, 360.0, 2.46)] {
			// (thin along the view, so that its near side is the one nearest to the border)
			let shows = |past: f32| {
				let edge = way * (1.0 + past / pixels) * tan * 40.0 - Vec3::Z * 40.0;
				let far = edge + way * 2.0;
				let aside = Vec3::new(way.y.abs(), way.x.abs(), 0.0);
				culler.visible((edge.min(far) - aside, edge.max(far) + aside))
			};
			assert_eq!([-1.0, limit - 0.1, limit + 0.1, 12.0].map(shows), [false, false, true, true], "{way}, {limit} pixels past the border");
		}
	}

	#[test]
	fn a_gap_in_a_wall_shows_what_is_behind_it() {
		let mut culler = Culler::new(&camera(), 1.0);
		// two halves of a wall with a gap at x in -2..2
		for (center, size) in [(Vec3::new(-102.0, 0.0, -20.0), Vec3::new(200.0, 400.0, 1.0)), (Vec3::new(102.0, 0.0, -20.0), Vec3::new(200.0, 400.0, 1.0))] {
			for triangle in block_triangles(&Affine3A::from_translation(center), size) {
				culler.occlude(triangle);
			}
		}
		assert!(culler.visible((Vec3::new(-1.0, -1.0, -42.0), Vec3::new(1.0, 1.0, -40.0))));
		assert!(!culler.visible((Vec3::new(-60.0, -1.0, -42.0), Vec3::new(-58.0, 1.0, -40.0))));
	}

	/// Verifies the AVX2 8-wide rasterizer matches `write_rows_scalar` bit-for-bit across extreme
	/// inputs: NaN, +/-Inf, subnormals, huge/negative coordinates, degenerate/zero-area triangles,
	/// 4:3 exact pixel-center diagonals, non-multiple-of-8 widths, and 2,000
	/// randomized fuzz triangles with and without `reads` bitmasks.
	#[cfg(target_arch = "x86_64")]
	#[test]
	fn avx2_rasterizer_extreme_input_fuzz_matches_scalar_bit_for_bit() {
		if !std::arch::is_x86_feature_detected!("avx2") {
			return;
		}
		let check_fill = |fill: &Fill, width: u32, height: u32, first: i32, reads: Option<&[u64]>, words: usize, init_depths: &[f32], writer: u16| {
			let mut d_scalar = init_depths.to_vec();
			let mut o_scalar = vec![u16::MAX; init_depths.len()];
			let mut d_avx = init_depths.to_vec();
			let mut o_avx = vec![u16::MAX; init_depths.len()];
			let rows = (fill.rows.0.max(first), fill.rows.1.min(height as i32 - 1));
			let p_scalar = fill.write_rows_scalar(rows, first, width, writer, reads, words, &mut d_scalar, &mut o_scalar);
			// SAFETY: checked `avx2` above.
			let p_avx = unsafe { write_rows_avx2(fill, rows, first, width, writer, reads, words, &mut d_avx, &mut o_avx) };
			assert_eq!(p_avx, p_scalar, "passed_over mismatch (width={width})");
			for i in 0..d_scalar.len() {
				assert_eq!(d_avx[i].to_bits(), d_scalar[i].to_bits(), "depth bits mismatch at {i} (width={width}): avx={} scalar={}", d_avx[i], d_scalar[i]);
				assert_eq!(o_avx[i], o_scalar[i], "owner mismatch at {i} (width={width})");
			}
		};

		// 1. Extreme synthetic Fill structs (NaN, +/-Inf, subnormals, negative depths, huge coords).
		let extreme_fills = [
			Fill { corners: [(f32::NAN, 1.0, 2.0), (10.0, 1.0, 2.0), (5.0, 10.0, 2.0)], area: 45.0, columns: (0, 20), rows: (0, 15), inverse: [0.5; 3], below: f32::NEG_INFINITY },
			Fill { corners: [(0.0, 0.0, 1.0), (30.0, 0.0, 1.0), (0.0, 30.0, 1.0)], area: f32::NAN, columns: (0, 29), rows: (0, 29), inverse: [1.0; 3], below: f32::NAN },
			Fill { corners: [(-1e30, -1e30, 1e-38), (1e30, -1e30, 1e38), (0.0, 1e30, f32::INFINITY)], area: 1e30, columns: (0, 31), rows: (0, 31), inverse: [f32::INFINITY, 1e-38, 0.0], below: f32::NEG_INFINITY },
			Fill { corners: [(0.5, 0.5, 10.0), (20.5, 0.5, 10.0), (0.5, 20.5, 10.0)], area: 400.0, columns: (0, 20), rows: (0, 20), inverse: [0.1; 3], below: 9.999 },
			Fill { corners: [(0.5, 0.5, -5.0), (25.5, 0.5, 5.0), (12.5, 25.5, 0.0)], area: 625.0, columns: (0, 25), rows: (0, 25), inverse: [-0.2, 0.2, f32::INFINITY], below: f32::NEG_INFINITY },
			Fill { corners: [(1.0, 1.0, 1.0), (1.0 + 1e-6, 1.0, 1.0), (1.0, 1.0 + 1e-6, 1.0)], area: 1e-12, columns: (0, 5), rows: (0, 5), inverse: [1.0; 3], below: 0.999 },
			// Inverted/out-of-range columns and rows (must safely return 0 without UB).
			Fill { corners: [(0.0, 0.0, 1.0), (10.0, 0.0, 1.0), (0.0, 10.0, 1.0)], area: 100.0, columns: (-5, 10), rows: (0, 10), inverse: [1.0; 3], below: f32::NEG_INFINITY },
			Fill { corners: [(0.0, 0.0, 1.0), (10.0, 0.0, 1.0), (0.0, 10.0, 1.0)], area: 100.0, columns: (0, 999), rows: (0, 10), inverse: [1.0; 3], below: f32::NEG_INFINITY },
		];
		for width in [17u32, 32, 63, 64, 255, 256] {
			let height = 32u32;
			let mut init = vec![f32::INFINITY; (width * height) as usize];
			init[0] = f32::NAN;
			init[7] = 5.0;
			init[13] = 10.0;
			init[width as usize + 3] = f32::NEG_INFINITY;
			for (i, fill) in extreme_fills.iter().enumerate() {
				if fill.columns.0 >= 0 && fill.columns.1 < width as i32 {
					check_fill(fill, width, height, 0, None, width.div_ceil(64) as usize, &init, i as u16);
				} else {
					// Out-of-range column bounds must safely return 0 without touching memory.
					let mut d = init.clone();
					let mut o = vec![u16::MAX; init.len()];
					// SAFETY: checked `avx2` above.
					assert_eq!(unsafe { write_rows_avx2(fill, fill.rows, 0, width, i as u16, None, 1, &mut d, &mut o) }, 0);
				}
			}
		}

		// 2. 2,000 randomized fuzz triangles across non-multiple-of-8 widths + `reads` bitmasks.
		let mut seed = 0xD1B5_4A32_D192_ED03u64;
		fn next_u64(seed: &mut u64) -> u64 {
			*seed ^= *seed << 13;
			*seed ^= *seed >> 7;
			*seed ^= *seed << 17;
			*seed
		}
		fn next_f32(seed: &mut u64) -> f32 {
			((next_u64(seed) >> 40) as f32) / ((1u64 << 24) as f32)
		}
		for (case_idx, width) in [256u32, 137, 255, 65].into_iter().enumerate() {
			let height = 64u32;
			let words = width.div_ceil(64) as usize;
			let mut reads = vec![0u64; words * height as usize];
			for w in &mut reads {
				*w = next_u64(&mut seed);
			}
			let mut d_scalar = vec![f32::INFINITY; (width * height) as usize];
			let mut o_scalar = vec![u16::MAX; (width * height) as usize];
			let mut d_avx = d_scalar.clone();
			let mut o_avx = o_scalar.clone();
			for tri in 0..500u16 {
				let a = (next_f32(&mut seed) * (width as f32 + 20.0) - 10.0, next_f32(&mut seed) * (height as f32 + 20.0) - 10.0, next_f32(&mut seed) * 100.0 + 0.01);
				let b = (next_f32(&mut seed) * (width as f32 + 20.0) - 10.0, next_f32(&mut seed) * (height as f32 + 20.0) - 10.0, next_f32(&mut seed) * 100.0 + 0.01);
				let c = (next_f32(&mut seed) * (width as f32 + 20.0) - 10.0, next_f32(&mut seed) * (height as f32 + 20.0) - 10.0, next_f32(&mut seed) * 100.0 + 0.01);
				let Some(fill) = Fill::new(a, b, c, width, height, tri % 3 != 0) else {
					continue;
				};
				let mask = (case_idx % 2 == 1).then_some(reads.as_slice());
				let ps = fill.write_rows_scalar(fill.rows, 0, width, tri, mask, words, &mut d_scalar, &mut o_scalar);
				// SAFETY: checked `avx2` above.
				let pa = unsafe { write_rows_avx2(&fill, fill.rows, 0, width, tri, mask, words, &mut d_avx, &mut o_avx) };
				assert_eq!(pa, ps, "case {case_idx} tri {tri} passed_over mismatch");
			}
			for i in 0..d_scalar.len() {
				assert_eq!(d_avx[i].to_bits(), d_scalar[i].to_bits(), "case {case_idx} depth mismatch at {i}");
				assert_eq!(o_avx[i], o_scalar[i], "case {case_idx} owner mismatch at {i}");
			}
		}
	}
}
