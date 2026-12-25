//! BC3 / BC4 / BC5 / BC7 encoding of RGBA8 images: colour with its alpha (BC3 and BC7: 4x smaller than RGBA8), and
//! single- and two-channel data maps (roughness, metalness, normal maps) kept compressed on the GPU:
//! 8x and 4x smaller than RGBA8 at an error of at most (max - min) / 14 per block, which smooth data
//! maps barely show.
//!
//! Sequential on purpose: callers encode many textures in parallel already, often inside a cache's
//! one-time initialiser, where nested work stealing could pick up a task waiting on that same
//! initialiser. The one exception, [`LevelEncoder`]'s BC3 and BC7 batches (a colour fit is ~30 x BC4's
//! work), runs on scoped threads of its own, never the rayon pool.

use std::sync::OnceLock;

use crate::{Image, PixelFormat};

/// Fixed-point reciprocals `((1 << 24) / (2 * r)) + 1` for `r in 1..=255`.
/// For every `1 <= r <= 255` and `0 <= d <= r`, `(d * 14 * RECIP[r] + r * RECIP[r]) >> 24` equals
/// `(((d as f32) / (r as f32)) * 7.0).round() as usize` with zero mismatches across all 32,896 pairs.
const RECIP: [u32; 256] = {
	let mut table = [0u32; 256];
	let mut r = 1usize;
	while r < 256 {
		table[r] = ((1u32 << 24) / (2 * r as u32)) + 1;
		r += 1;
	}
	table
};

/// One BC4 block of a channel's 16 values (row-major 4x4): the 8-value mode with the block's
/// extremes as endpoints, every value at its nearest palette entry.
#[inline]
fn bc4_block(values: &[u8; 16]) -> [u8; 8] {
	let mut low = u8::MAX;
	let mut high = u8::MIN;
	for &value in values {
		low = low.min(value);
		high = high.max(value);
	}
	let mut block = [0u8; 8];
	block[0] = high;
	block[1] = low;
	if high == low {
		return block;
	}
	// palette index for each step from high (0) to low (1), the 8-value mode's order
	const ORDER: [u64; 8] = [0, 2, 3, 4, 5, 6, 7, 1];
	let r = (high - low) as u32;
	let recip = RECIP[r as usize];
	let step_mul = 14 * recip;
	let bias = r * recip;
	let mut indices = 0u64;
	for (texel, &value) in values.iter().enumerate() {
		let d = (high - value) as u32;
		let step = ((d * step_mul + bias) >> 24) as usize;
		indices |= ORDER[step] << (3 * texel);
	}
	block[2..8].copy_from_slice(&indices.to_le_bytes()[..6]);
	block
}

/// One level of RGBA8 texels as BC4 (red channel) blocks.
fn encode_level_bc4(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
	let (w, h) = (width as usize, height as usize);
	let (bw, bh) = (w.div_ceil(4).max(1), h.div_ceil(4).max(1));
	let mut out = vec![0u8; bw * bh * 8];
	let row_stride = w * 4;
	for (by, dst_row) in out.chunks_exact_mut(bw * 8).enumerate() {
		let y0 = by * 4;
		if y0 + 4 <= h && w >= 4 {
			let full_bx = w / 4;
			let r0 = &rgba[y0 * row_stride..(y0 + 1) * row_stride];
			let r1 = &rgba[(y0 + 1) * row_stride..(y0 + 2) * row_stride];
			let r2 = &rgba[(y0 + 2) * row_stride..(y0 + 3) * row_stride];
			let r3 = &rgba[(y0 + 3) * row_stride..(y0 + 4) * row_stride];
			for bx in 0..full_bx {
				let x = bx * 16;
				let p0 = &r0[x..x + 16];
				let p1 = &r1[x..x + 16];
				let p2 = &r2[x..x + 16];
				let p3 = &r3[x..x + 16];
				let values = [p0[0], p0[4], p0[8], p0[12], p1[0], p1[4], p1[8], p1[12], p2[0], p2[4], p2[8], p2[12], p3[0], p3[4], p3[8], p3[12]];
				dst_row[bx * 8..bx * 8 + 8].copy_from_slice(&bc4_block(&values));
			}
			for bx in full_bx..bw {
				let mut values = [0u8; 16];
				for (texel, value) in values.iter_mut().enumerate() {
					let x = (bx * 4 + (texel & 3)).min(w - 1);
					let y = y0 + (texel >> 2);
					*value = rgba[(y * w + x) * 4];
				}
				dst_row[bx * 8..bx * 8 + 8].copy_from_slice(&bc4_block(&values));
			}
		} else {
			for bx in 0..bw {
				let mut values = [0u8; 16];
				for (texel, value) in values.iter_mut().enumerate() {
					let x = (bx * 4 + (texel & 3)).min(w - 1);
					let y = (y0 + (texel >> 2)).min(h - 1);
					*value = rgba[(y * w + x) * 4];
				}
				dst_row[bx * 8..bx * 8 + 8].copy_from_slice(&bc4_block(&values));
			}
		}
	}
	out
}

/// One level of RGBA8 texels as BC5 (red and green channels) blocks.
fn encode_level_bc5(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
	let (w, h) = (width as usize, height as usize);
	let (bw, bh) = (w.div_ceil(4).max(1), h.div_ceil(4).max(1));
	let mut out = vec![0u8; bw * bh * 16];
	let row_stride = w * 4;
	for (by, dst_row) in out.chunks_exact_mut(bw * 16).enumerate() {
		let y0 = by * 4;
		if y0 + 4 <= h && w >= 4 {
			let full_bx = w / 4;
			let r0 = &rgba[y0 * row_stride..(y0 + 1) * row_stride];
			let r1 = &rgba[(y0 + 1) * row_stride..(y0 + 2) * row_stride];
			let r2 = &rgba[(y0 + 2) * row_stride..(y0 + 3) * row_stride];
			let r3 = &rgba[(y0 + 3) * row_stride..(y0 + 4) * row_stride];
			for bx in 0..full_bx {
				let x = bx * 16;
				let p0 = &r0[x..x + 16];
				let p1 = &r1[x..x + 16];
				let p2 = &r2[x..x + 16];
				let p3 = &r3[x..x + 16];
				let red = [p0[0], p0[4], p0[8], p0[12], p1[0], p1[4], p1[8], p1[12], p2[0], p2[4], p2[8], p2[12], p3[0], p3[4], p3[8], p3[12]];
				let green = [p0[1], p0[5], p0[9], p0[13], p1[1], p1[5], p1[9], p1[13], p2[1], p2[5], p2[9], p2[13], p3[1], p3[5], p3[9], p3[13]];
				let offset = bx * 16;
				dst_row[offset..offset + 8].copy_from_slice(&bc4_block(&red));
				dst_row[offset + 8..offset + 16].copy_from_slice(&bc4_block(&green));
			}
			for bx in full_bx..bw {
				let mut red = [0u8; 16];
				let mut green = [0u8; 16];
				for texel in 0..16 {
					let x = (bx * 4 + (texel & 3)).min(w - 1);
					let y = y0 + (texel >> 2);
					let base = (y * w + x) * 4;
					red[texel] = rgba[base];
					green[texel] = rgba[base + 1];
				}
				let offset = bx * 16;
				dst_row[offset..offset + 8].copy_from_slice(&bc4_block(&red));
				dst_row[offset + 8..offset + 16].copy_from_slice(&bc4_block(&green));
			}
		} else {
			for bx in 0..bw {
				let mut red = [0u8; 16];
				let mut green = [0u8; 16];
				for texel in 0..16 {
					let x = (bx * 4 + (texel & 3)).min(w - 1);
					let y = (y0 + (texel >> 2)).min(h - 1);
					let base = (y * w + x) * 4;
					red[texel] = rgba[base];
					green[texel] = rgba[base + 1];
				}
				let offset = bx * 16;
				dst_row[offset..offset + 8].copy_from_slice(&bc4_block(&red));
				dst_row[offset + 8..offset + 16].copy_from_slice(&bc4_block(&green));
			}
		}
	}
	out
}

/// An endpoint channel's code (`max` 31 for 5 bits, 63 for 6) as the GPU reads it, on the 0-255
/// scale: `code / max` (UNORM), as r-object's decoder (bcdec) rounds it too.
#[inline]
fn expand(code: u32, max: u32) -> f32 {
	code as f32 * (255.0 / max as f32)
}

/// Per 8-bit value: the 5-bit and the 6-bit code nearest it.
fn nearest_codes() -> &'static ([u8; 256], [u8; 256]) {
	static TABLE: OnceLock<([u8; 256], [u8; 256])> = OnceLock::new();
	TABLE.get_or_init(|| {
		// |code 255 - value max| in steps of 1 / max
		let nearest = |value: u32, max: u32| (0..=max).min_by_key(|&code| (code * 255).abs_diff(value * max)).unwrap() as u8;
		(std::array::from_fn(|v| nearest(v as u32, 31)), std::array::from_fn(|v| nearest(v as u32, 63)))
	})
}

/// An endpoint code pair per 8-bit value.
type PairTable = [[u8; 2]; 256];

/// Per 8-bit value: the 5-bit (and 6-bit) endpoint pair whose one-third point `(2 e0 + e1) / 3`
/// lies nearest it, the closer pair of equally near ones (hardware rounds that interpolant its own
/// way, the less the nearer its endpoints): a block of one colour takes it for every texel.
fn single_colour_pairs() -> &'static (PairTable, PairTable) {
	static TABLE: OnceLock<(PairTable, PairTable)> = OnceLock::new();
	TABLE.get_or_init(|| {
		let best = |value: u32, max: u32| {
			let mut best = (u32::MAX, [0u8; 2]);
			for a in 0..=max {
				for b in 0..=max {
					// |(2 a + b) 255 / (3 max) - value| in steps of 1 / (3 max), then the endpoints' spread
					let cost = ((2 * a + b) * 255).abs_diff(3 * max * value) * 1024 + a.abs_diff(b);
					if cost < best.0 {
						best = (cost, [a as u8, b as u8]);
					}
				}
			}
			best.1
		};
		(std::array::from_fn(|v| best(v as u32, 31)), std::array::from_fn(|v| best(v as u32, 63)))
	})
}

/// Endpoint codes (r5, g6, b5) and indices into a BC1 colour block in four-colour order: `c0 > c1`
/// (swapped, indices with them, where needed; one colour all index 0), so BC1, BC2 and BC3
/// decoders read the same palette.
fn pack_colour(c0: [u32; 3], c1: [u32; 3], indices: &[u8; 16]) -> [u8; 8] {
	let code = |c: [u32; 3]| ((c[0] << 11) | (c[1] << 5) | c[2]) as u16;
	let (mut a, mut b) = (code(c0), code(c1));
	let mut bits = 0u32;
	if a == b {
		// every palette entry is the one colour
	} else {
		let swap = a < b;
		if swap {
			std::mem::swap(&mut a, &mut b);
		}
		for (texel, &index) in indices.iter().enumerate() {
			let index = if swap { [1, 0, 3, 2][index as usize] } else { index as u32 };
			bits |= index << (2 * texel);
		}
	}
	let mut block = [0u8; 8];
	block[0..2].copy_from_slice(&a.to_le_bytes());
	block[2..4].copy_from_slice(&b.to_le_bytes());
	block[4..8].copy_from_slice(&bits.to_le_bytes());
	block
}

/// The palette entry each four-colour index stands at between e0 (0) and e1 (1), in thirds.
const THIRDS: [u8; 4] = [0, 3, 1, 2];
/// The index of the palette entry `k` thirds from e0 to e1.
const INDEX_AT: [u8; 4] = [0, 2, 3, 1];

/// 16 texels' RGB a channel at a time (each channel's 16 values side by side, as [`colour_fit`]
/// reads them a few at once).
type Planes = [[f32; 16]; 3];

/// The squared error of 16 texels drawn from endpoint codes `q0` and `q1`, each at its nearest
/// palette entry (all four lie on the line between the endpoints: the nearest is its projection's,
/// rounded to the nearest third), and those indices.
#[inline]
fn colour_fit(planes: &Planes, q0: [u32; 3], q1: [u32; 3]) -> (f32, [u8; 16]) {
	let e = |q: [u32; 3]| [expand(q[0], 31), expand(q[1], 63), expand(q[2], 31)];
	let (p0, p1) = (e(q0), e(q1));
	let d = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
	let dd = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
	let scale = if dd > 0.0 { 3.0 / dd } else { 0.0 };
	// each texel's projection in thirds of the line, rounded (half up: it is not negative)
	let mut thirds = [0f32; 16];
	for (i, k) in thirds.iter_mut().enumerate() {
		let projection = ((planes[0][i] - p0[0]) * d[0] + (planes[1][i] - p0[1]) * d[1] + (planes[2][i] - p0[2]) * d[2]) * scale;
		*k = ((projection.clamp(0.0, 3.0) + 0.5) as i32) as f32;
	}
	let mut errors = [0f32; 16];
	for (i, error) in errors.iter_mut().enumerate() {
		let t = thirds[i] * (1.0 / 3.0);
		let (r, g, b) = (planes[0][i] - p0[0] - d[0] * t, planes[1][i] - p0[1] - d[1] * t, planes[2][i] - p0[2] - d[2] * t);
		*error = r * r + g * g + b * b;
	}
	(errors.iter().sum(), std::array::from_fn(|i| INDEX_AT[thirds[i] as usize]))
}

/// Endpoint codes nearest the colours `e0` and `e1` (0-255 a channel).
#[inline]
fn quantise(e: [f32; 3]) -> [u32; 3] {
	let (five, six) = nearest_codes();
	let at = |v: f32| (v.clamp(0.0, 255.0) + 0.5) as usize;
	[five[at(e[0])] as u32, six[at(e[1])] as u32, five[at(e[2])] as u32]
}

/// The endpoint codes that draw 16 texels at `indices` with the least squared error: given the
/// indices, a channel's error is a quadratic in its two endpoints (the weights' and the weighted
/// values' sums), least at the least-squares endpoints; of the 3 x 3 code pairs around those, the one
/// whose quadratic is least, a channel at a time. `None` when every texel takes one index.
#[inline]
fn fit_codes(texels: &[[f32; 3]; 16], indices: &[u8; 16]) -> Option<([u32; 3], [u32; 3])> {
	let (mut aa, mut ab, mut bb) = (0.0f32, 0.0f32, 0.0f32);
	let (mut xa, mut xb) = ([0.0f32; 3], [0.0f32; 3]);
	for (texel, &index) in texels.iter().zip(indices) {
		// weight of e1 (a third per step from e0), e0 takes the rest
		let b = THIRDS[index as usize] as f32 / 3.0;
		let a = 1.0 - b;
		aa += a * a;
		ab += a * b;
		bb += b * b;
		for c in 0..3 {
			xa[c] += a * texel[c];
			xb[c] += b * texel[c];
		}
	}
	let det = aa * bb - ab * ab;
	if det.abs() < 1e-3 {
		return None;
	}
	let (mut q0, mut q1) = ([0u32; 3], [0u32; 3]);
	for c in 0..3 {
		let max = if c == 1 { 63 } else { 31 };
		let step = 255.0 / max as f32;
		// the least-squares endpoints, in codes
		let e0 = (bb * xa[c] - ab * xb[c]) / det / step;
		let e1 = (aa * xb[c] - ab * xa[c]) / det / step;
		let mut best = (f32::MAX, 0, 0);
		for d0 in -1..=1 {
			for d1 in -1..=1 {
				let (c0, c1) = ((e0.round() as i32 + d0).clamp(0, max), (e1.round() as i32 + d1).clamp(0, max));
				let (v0, v1) = (c0 as f32 * step, c1 as f32 * step);
				// the squared error less the texels' own sum of squares
				let error = v0 * v0 * aa + 2.0 * v0 * v1 * ab + v1 * v1 * bb - 2.0 * (v0 * xa[c] + v1 * xb[c]);
				if error < best.0 {
					best = (error, c0 as u32, c1 as u32);
				}
			}
		}
		(q0[c], q1[c]) = (best.1, best.2);
	}
	Some((q0, q1))
}

/// One BC1 colour block (four-colour mode) of 16 texels' RGB (row-major 4 x 4; alpha ignored): one
/// colour from the endpoint pair whose one-third point is nearest it; otherwise endpoints along the
/// texels' principal axis (the line through their mean, and the two texels furthest along it, the
/// better of the two), then refined while that lowers the squared error: the codes that fit the
/// indices they take best ([`fit_codes`]), then the indices those take.
fn bc1_block(rgba: &[[u8; 4]; 16]) -> [u8; 8] {
	let first = rgba[0];
	if rgba.iter().all(|t| t[..3] == first[..3]) {
		let (five, six) = single_colour_pairs();
		let (r, g, b) = (five[first[0] as usize], six[first[1] as usize], five[first[2] as usize]);
		// every texel at the one-third point: index 2
		return pack_colour([r[0] as u32, g[0] as u32, b[0] as u32], [r[1] as u32, g[1] as u32, b[1] as u32], &[2; 16]);
	}
	let texels: [[f32; 3]; 16] = std::array::from_fn(|i| [rgba[i][0] as f32, rgba[i][1] as f32, rgba[i][2] as f32]);
	let planes: Planes = std::array::from_fn(|c| std::array::from_fn(|i| texels[i][c]));
	let mut mean = [0.0f32; 3];
	for texel in &texels {
		for c in 0..3 {
			mean[c] += texel[c];
		}
	}
	mean = mean.map(|v| v / 16.0);
	// covariance (upper triangle: rr, rg, rb, gg, gb, bb)
	let mut cov = [0.0f32; 6];
	for texel in &texels {
		let (r, g, b) = (texel[0] - mean[0], texel[1] - mean[1], texel[2] - mean[2]);
		cov[0] += r * r;
		cov[1] += r * g;
		cov[2] += r * b;
		cov[3] += g * g;
		cov[4] += g * b;
		cov[5] += b * b;
	}
	// principal axis by power iteration, from the covariance's column of the widest channel
	let columns = [[cov[0], cov[1], cov[2]], [cov[1], cov[3], cov[4]], [cov[2], cov[4], cov[5]]];
	let widest = if cov[0] >= cov[3] && cov[0] >= cov[5] { 0 } else if cov[3] >= cov[5] { 1 } else { 2 };
	let mut axis = columns[widest];
	for _ in 0..8 {
		let next = [
			cov[0] * axis[0] + cov[1] * axis[1] + cov[2] * axis[2],
			cov[1] * axis[0] + cov[3] * axis[1] + cov[4] * axis[2],
			cov[2] * axis[0] + cov[4] * axis[1] + cov[5] * axis[2],
		];
		let largest = next[0].abs().max(next[1].abs()).max(next[2].abs());
		if largest <= f32::MIN_POSITIVE {
			break;
		}
		axis = next.map(|v| v / largest);
	}
	let length = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
	axis = if length > 1e-6 { axis.map(|v| v / length) } else { [0.57735, 0.57735, 0.57735] };
	let (mut low, mut high) = ((f32::MAX, 0), (f32::MIN, 0));
	for (i, texel) in texels.iter().enumerate() {
		let t = (texel[0] - mean[0]) * axis[0] + (texel[1] - mean[1]) * axis[1] + (texel[2] - mean[2]) * axis[2];
		if t < low.0 {
			low = (t, i);
		}
		if t > high.0 {
			high = (t, i);
		}
	}
	let along = |t: f32| std::array::from_fn(|c| mean[c] + axis[c] * t);
	let mut best = {
		let (q0, q1) = (quantise(along(high.0)), quantise(along(low.0)));
		let (error, indices) = colour_fit(&planes, q0, q1);
		(error, q0, q1, indices)
	};
	let (q0, q1) = (quantise(texels[high.1]), quantise(texels[low.1]));
	let (error, indices) = colour_fit(&planes, q0, q1);
	if error < best.0 {
		best = (error, q0, q1, indices);
	}
	for _ in 0..3 {
		let Some((q0, q1)) = fit_codes(&texels, &best.3) else { break };
		if (q0, q1) == (best.1, best.2) {
			break;
		}
		let (error, indices) = colour_fit(&planes, q0, q1);
		if error >= best.0 {
			break;
		}
		best = (error, q0, q1, indices);
	}
	// then each endpoint's channels a code up or down while that lowers the error, the indices chosen
	// anew each time
	for _ in 0..DESCENT_PASSES {
		let mut lowered = false;
		for end in 0..2 {
			for c in 0..3 {
				let max = if c == 1 { 63 } else { 31 };
				for step in [-1i32, 1] {
					let (mut q0, mut q1) = (best.1, best.2);
					let code = if end == 0 { &mut q0[c] } else { &mut q1[c] };
					let moved = *code as i32 + step;
					if !(0..=max).contains(&moved) {
						continue;
					}
					*code = moved as u32;
					let (error, indices) = colour_fit(&planes, q0, q1);
					if error < best.0 {
						best = (error, q0, q1, indices);
						lowered = true;
					}
				}
			}
		}
		if !lowered {
			break;
		}
	}
	pack_colour(best.1, best.2, &best.3)
}

/// How many times [`bc1_block`] tries every endpoint channel a code up and down (stopping at a pass
/// that lowers nothing).
const DESCENT_PASSES: usize = 2;

/// One level of RGBA8 texels as BC3 blocks: the alpha as a BC4 block, the colour as a BC1 one
/// ([`bc1_block`]). Edge blocks repeat the level's last column and row.
fn encode_level_bc3(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
	let (w, h) = (width as usize, height as usize);
	let (bw, bh) = (w.div_ceil(4).max(1), h.div_ceil(4).max(1));
	let mut out = vec![0u8; bw * bh * 16];
	let mut texels = [[0u8; 4]; 16];
	let mut alpha = [0u8; 16];
	for (by, dst_row) in out.chunks_exact_mut(bw * 16).enumerate() {
		for bx in 0..bw {
			for (texel, value) in texels.iter_mut().enumerate() {
				let x = (bx * 4 + (texel & 3)).min(w - 1);
				let y = (by * 4 + (texel >> 2)).min(h - 1);
				let at = (y * w + x) * 4;
				value.copy_from_slice(&rgba[at..at + 4]);
				alpha[texel] = value[3];
			}
			let offset = bx * 16;
			dst_row[offset..offset + 8].copy_from_slice(&bc4_block(&alpha));
			dst_row[offset + 8..offset + 16].copy_from_slice(&bc1_block(&texels));
		}
	}
	out
}

/// An RGBA8 image (all its levels) as BC3: its colour and alpha, or `None` as for [`encode_bc4`].
/// Keeps whether it is transparent (BC3's alpha keeps an opaque block opaque and a transparent
/// texel transparent: its endpoints are the block's extremes) and its colour space.
pub fn encode_bc3(image: &Image) -> Option<Image> {
	encode(image, PixelFormat::Bc3, encode_level_bc3)
}

/// How far each index of a BC7 block with 4-bit and with 2-bit indices stands from its first endpoint to its second, of 64.
const WEIGHTS16: [u32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];
const WEIGHTS4: [u32; 4] = [0, 21, 43, 64];

/// A BC7 block's bits, written from the lowest up.
#[derive(Default)]
struct BlockBits {
	value: u128,
	at: u32,
}

impl BlockBits {
	fn push(&mut self, value: u32, count: u32) {
		self.value |= (value as u128) << self.at;
		self.at += count;
	}
}

/// 16 texels drawn from a line's two endpoints (0-255 a channel) by the indices of `weights`: each texel's nearest index and the
/// squared error of them all.
fn line_fit<const N: usize>(texels: &[[f32; N]; 16], ends: [[f32; N]; 2], weights: &[u32]) -> (f32, [u8; 16]) {
	let d: [f32; N] = std::array::from_fn(|c| ends[1][c] - ends[0][c]);
	let dd: f32 = d.iter().map(|v| v * v).sum();
	let last = weights.len() as f32 - 1.0;
	let scale = if dd > 0.0 { last / dd } else { 0.0 };
	let mut indices = [0u8; 16];
	let mut error = 0.0;
	for (texel, index) in texels.iter().zip(&mut indices) {
		let along: f32 = (0..N).map(|c| (texel[c] - ends[0][c]) * d[c]).sum::<f32>() * scale;
		// (the weights lie within an eighth of a step of even ones)
		*index = (along.clamp(0.0, last) + 0.5) as u8;
		let t = weights[*index as usize] as f32 / 64.0;
		error += (0..N).map(|c| (texel[c] - ends[0][c] - d[c] * t).powi(2)).sum::<f32>();
	}
	(error, indices)
}

/// The endpoints of the line through 16 texels that `indices` of `weights` draw with the least squared error; `None` when every
/// texel takes one index.
fn best_ends<const N: usize>(texels: &[[f32; N]; 16], indices: &[u8; 16], weights: &[u32]) -> Option<[[f32; N]; 2]> {
	let (mut aa, mut ab, mut bb) = (0.0f32, 0.0f32, 0.0f32);
	let (mut xa, mut xb) = ([0.0f32; N], [0.0f32; N]);
	for (texel, &index) in texels.iter().zip(indices) {
		let b = weights[index as usize] as f32 / 64.0;
		let a = 1.0 - b;
		aa += a * a;
		ab += a * b;
		bb += b * b;
		for ((xa, xb), v) in xa.iter_mut().zip(&mut xb).zip(texel) {
			*xa += a * v;
			*xb += b * v;
		}
	}
	let det = aa * bb - ab * ab;
	(det.abs() >= 1e-3).then(|| [std::array::from_fn(|c| (bb * xa[c] - ab * xb[c]) / det), std::array::from_fn(|c| (aa * xb[c] - ab * xa[c]) / det)])
}

/// The two ends of 16 texels along their principal axis (the line through their mean).
fn line_ends<const N: usize>(texels: &[[f32; N]; 16]) -> [[f32; N]; 2] {
	let mean: [f32; N] = std::array::from_fn(|c| texels.iter().map(|texel| texel[c]).sum::<f32>() / 16.0);
	let mut spread = [[0.0f32; N]; N];
	for texel in texels {
		for (i, row) in spread.iter_mut().enumerate() {
			for (j, sum) in row.iter_mut().enumerate() {
				*sum += (texel[i] - mean[i]) * (texel[j] - mean[j]);
			}
		}
	}
	// by power iteration, from the widest channel's column
	let widest = (0..N).max_by(|&a, &b| spread[a][a].total_cmp(&spread[b][b])).unwrap_or(0);
	let mut axis = spread[widest];
	for _ in 0..8 {
		let next: [f32; N] = std::array::from_fn(|i| (0..N).map(|j| spread[i][j] * axis[j]).sum());
		let largest = next.iter().fold(0.0f32, |most, v| most.max(v.abs()));
		if largest <= f32::MIN_POSITIVE {
			break;
		}
		axis = next.map(|v| v / largest);
	}
	let length = axis.iter().map(|v| v * v).sum::<f32>().sqrt();
	if length <= 1e-6 {
		return [mean; 2];
	}
	let axis = axis.map(|v| v / length);
	let along = texels.map(|texel| (0..N).map(|c| (texel[c] - mean[c]) * axis[c]).sum::<f32>());
	let (low, high) = along.iter().fold((f32::MAX, f32::MIN), |(low, high), &t| (low.min(t), high.max(t)));
	[low, high].map(|t| std::array::from_fn(|c| mean[c] + axis[c] * t))
}

/// A line's endpoints as a mode stores them (`quantise`: the codes of an endpoint and what they draw), its indices and its squared
/// error: from the texels' own ends ([`line_ends`]), then those that fit the indices best, while that lowers the error.
fn fit_line<const N: usize, C: Copy>(texels: &[[f32; N]; 16], weights: &[u32], quantise: impl Fn([f32; N]) -> (C, [f32; N])) -> (f32, [C; 2], [u8; 16]) {
	let draw = |ends: [[f32; N]; 2]| {
		let [(c0, e0), (c1, e1)] = ends.map(&quantise);
		let (error, indices) = line_fit(texels, [e0, e1], weights);
		(error, [c0, c1], indices)
	};
	let mut best = draw(line_ends(texels));
	for _ in 0..4 {
		let Some(ends) = best_ends(texels, &best.2, weights) else { break };
		let next = draw(ends);
		if next.0 >= best.0 {
			break;
		}
		best = next;
	}
	best
}

/// A BC7 block of one line of colour and alpha in 16 steps (mode 6): its two endpoints, 7 bits a channel and the lowest bit their
/// channels share, and the texels' indices.
fn pack_mode6(mut ends: [([u32; 4], u32); 2], mut indices: [u8; 16]) -> [u8; 16] {
	// (the first index's top bit is not stored: 0)
	if indices[0] >= 8 {
		ends.swap(0, 1);
		indices = indices.map(|index| 15 - index);
	}
	let mut bits = BlockBits::default();
	bits.push(1 << 6, 7);
	for channel in 0..4 {
		ends.iter().for_each(|(codes, _)| bits.push(codes[channel], 7));
	}
	ends.iter().for_each(|&(_, bit)| bits.push(bit, 1));
	indices.iter().enumerate().for_each(|(texel, &index)| bits.push(index as u32, if texel == 0 { 3 } else { 4 }));
	bits.value.to_le_bytes()
}

/// A BC7 block of a line of colour and one of alpha in 4 steps each (mode 5): the colour's endpoints, 7 bits a channel, the
/// alpha's, 8 bits, and the texels' indices of each.
fn pack_mode5(mut ends: [[u32; 3]; 2], mut alphas: [u32; 2], mut indices: [u8; 16], mut alpha_indices: [u8; 16]) -> [u8; 16] {
	// (the first indices' top bits are not stored: 0)
	if indices[0] >= 2 {
		ends.swap(0, 1);
		indices = indices.map(|index| 3 - index);
	}
	if alpha_indices[0] >= 2 {
		alphas.swap(0, 1);
		alpha_indices = alpha_indices.map(|index| 3 - index);
	}
	let mut bits = BlockBits::default();
	// (then 2 bits that would swap the alpha with a channel)
	bits.push(1 << 5, 6);
	bits.push(0, 2);
	for channel in 0..3 {
		ends.iter().for_each(|end| bits.push(end[channel], 7));
	}
	alphas.iter().for_each(|&alpha| bits.push(alpha, 8));
	for indices in [indices, alpha_indices] {
		indices.iter().enumerate().for_each(|(texel, &index)| bits.push(index as u32, if texel == 0 { 1 } else { 2 }));
	}
	bits.value.to_le_bytes()
}

/// The two 7-bit endpoints between which index 1 of 4 draws a value exactly: the value itself, or its neighbours.
fn exact_ends(value: u8) -> [u32; 2] {
	let low = (value as u32 - (value > 127) as u32) >> 1;
	match value {
		_ if (low << 1) | (low >> 6) == value as u32 => [low, low],
		128 => [64, 63],
		_ => [low, low + 1],
	}
}

/// One BC7 block of 16 RGBA8 texels (row-major 4 x 4): one line of colour and alpha together in 16 steps (mode 6), or a line of
/// each in 4 (mode 5), whichever is nearer. One colour is drawn exactly, and so are an alpha the whole block
/// shares and the ends of a block that are clear or opaque.
fn bc7_block(rgba: &[[u8; 4]; 16]) -> [u8; 16] {
	if rgba.iter().all(|texel| texel == &rgba[0]) {
		let [r, g, b, alpha] = rgba[0];
		let [r, g, b] = [r, g, b].map(exact_ends);
		return pack_mode5([[r[0], g[0], b[0]], [r[1], g[1], b[1]]], [alpha as u32; 2], [1; 16], [0; 16]);
	}
	let texels: [[f32; 4]; 16] = rgba.map(|texel| texel.map(|v| v as f32));
	let (low, high) = rgba.iter().fold((u8::MAX, u8::MIN), |(low, high), texel| (low.min(texel[3]), high.max(texel[3])));
	// (the lowest bit: the alpha's where the block shares one, or this end is clear or opaque; else the nearer)
	let seven_and_one = |end: [f32; 4]| {
		let coded = |bit: u32| {
			let codes = end.map(|v| (((v - bit as f32) * 0.5 + 0.5).max(0.0) as u32).min(127));
			(codes, codes.map(|code| ((code << 1) | bit) as f32))
		};
		let off = |drawn: &[f32; 4]| drawn.iter().zip(end).map(|(v, e)| (v - e).powi(2)).sum::<f32>();
		let (even, odd) = (coded(0), coded(1));
		let alpha = end[3].clamp(0.0, 255.0);
		let kept = low == high || alpha <= 0.5 || alpha >= 254.5;
		let bit = if kept { (alpha + 0.5) as u32 & 1 } else { (off(&odd.1) < off(&even.1)) as u32 };
		let (codes, drawn) = if bit == 1 { odd } else { even };
		((codes, bit), drawn)
	};
	let seven = |end: [f32; 3]| {
		let codes = end.map(|v| ((v.clamp(0.0, 255.0) * (127.0 / 255.0) + 0.5) as u32).min(127));
		(codes, codes.map(|code| ((code << 1) | (code >> 6)) as f32))
	};
	let (error, ends, indices) = fit_line(&texels, &WEIGHTS16, seven_and_one);
	let (colour_error, colour_ends, colour_indices) = fit_line(&texels.map(|[r, g, b, _]| [r, g, b]), &WEIGHTS4, seven);
	let (alpha_error, alpha_indices) = line_fit(&texels.map(|[_, _, _, a]| [a]), [[low as f32], [high as f32]], &WEIGHTS4);
	if colour_error + alpha_error < error {
		pack_mode5(colour_ends, [low as u32, high as u32], colour_indices, alpha_indices)
	} else {
		pack_mode6(ends, indices)
	}
}

/// One level of RGBA8 texels as BC7 blocks ([`bc7_block`]). Edge blocks repeat the level's last column and row.
fn encode_level_bc7(rgba: &[u8], width: u32, height: u32) -> Vec<u8> {
	let (w, h) = (width as usize, height as usize);
	let (bw, bh) = (w.div_ceil(4).max(1), h.div_ceil(4).max(1));
	let mut out = Vec::with_capacity(bw * bh * 16);
	for by in 0..bh {
		for bx in 0..bw {
			let texels: [[u8; 4]; 16] = std::array::from_fn(|texel| {
				let at = ((by * 4 + texel / 4).min(h - 1) * w + (bx * 4 + texel % 4).min(w - 1)) * 4;
				[rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
			});
			out.extend_from_slice(&bc7_block(&texels));
		}
	}
	out
}

/// An RGBA8 image (all its levels) as BC7: its colour and alpha in the memory BC3 takes and several times nearer, or `None` as
/// for [`encode_bc4`]. Keeps whether it is transparent and its colour space.
pub fn encode_bc7(image: &Image) -> Option<Image> {
	encode(image, PixelFormat::Bc7, encode_level_bc7)
}

/// One level encoded as its rows come: the blocks [`encode_bc3`], [`encode_bc4`], [`encode_bc5`] or [`encode_bc7`]
/// make of the whole level, bit for bit (an edge block repeats the level's last row and column either
/// way); RGBA8 as the rows come. BC4 and BC5 take four rows at a time; BC3 and BC7 [`COLOUR_BATCH_ROWS`] at a
/// time, their blocks made on up to [`COLOUR_THREADS`] threads (a 4096² colour map's first level in
/// 0.4 s instead of 1.7).
pub struct LevelEncoder {
	format: PixelFormat,
	width: u32,
	height: u32,
	rows: Vec<u8>,
	held: u32,
	received: u32,
	out: Vec<u8>,
}

/// Whether a format's blocks are a colour fit, made in batches on threads.
fn fits_colour(format: PixelFormat) -> bool {
	matches!(format, PixelFormat::Bc3 | PixelFormat::Bc7)
}

/// Rows of a BC3 or BC7 level held before their blocks are made (64 rows of blocks: 4 MB of a 4096-wide
/// level).
const COLOUR_BATCH_ROWS: u32 = 256;
/// The most threads such a batch's blocks are made on.
const COLOUR_THREADS: usize = 4;

impl LevelEncoder {
	/// A `width` x `height` level in `format` (RGBA8, BC3, BC4, BC5 or BC7).
	pub fn new(format: PixelFormat, width: u32, height: u32) -> LevelEncoder {
		let size = crate::layout::surface_bytes(format, width, height).unwrap_or(0);
		let held = match format {
			PixelFormat::Rgba8 => 0,
			_ if fits_colour(format) => width as usize * 4 * COLOUR_BATCH_ROWS.min(height) as usize,
			_ => width as usize * 16,
		};
		LevelEncoder { format, width, height, rows: Vec::with_capacity(held), held: 0, received: 0, out: Vec::with_capacity(size) }
	}

	/// Takes the level's next row (`width` RGBA8 texels).
	pub fn push(&mut self, row: &[u8]) {
		debug_assert_eq!(row.len(), self.width as usize * 4);
		self.received += 1;
		if self.format == PixelFormat::Rgba8 {
			self.out.extend_from_slice(row);
			return;
		}
		self.rows.extend_from_slice(row);
		self.held += 1;
		let batch = if fits_colour(self.format) { COLOUR_BATCH_ROWS } else { 4 };
		if self.held == batch || self.received == self.height {
			self.flush();
		}
	}

	/// The blocks of the rows held, in order: a BC3 or BC7 batch of 16 rows of blocks or more split by rows
	/// of blocks over scoped threads (each block depends on its own texels alone: the same bytes).
	fn flush(&mut self) {
		let row_bytes = self.width as usize * 4;
		let block_rows = self.held.div_ceil(4) as usize;
		let threads = if fits_colour(self.format) { COLOUR_THREADS.min(std::thread::available_parallelism().map_or(1, |n| n.get())).min(block_rows / 4).max(1) } else { 1 };
		if threads == 1 {
			self.out.extend(encode_rows(self.format, &self.rows, self.width, self.held));
		} else {
			let (format, width) = (self.format, self.width);
			let per = block_rows.div_ceil(threads) * 4 * row_bytes;
			let parts: Vec<Vec<u8>> = std::thread::scope(|scope| {
				let handles: Vec<_> = self.rows.chunks(per).map(|chunk| scope.spawn(move || encode_rows(format, chunk, width, (chunk.len() / row_bytes) as u32))).collect();
				handles.into_iter().map(|handle| handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
			});
			for part in parts {
				self.out.extend_from_slice(&part);
			}
		}
		self.rows.clear();
		self.held = 0;
	}

	/// The level's bytes (whole once every row came).
	pub fn finish(self) -> Vec<u8> {
		self.out
	}
}

/// What `source` (RGBA8) encoded as `format` with `levels` is: BC4 and BC5 hold data (linear, no
/// alpha), BC3 and BC7 keep the source's transparency and colour space, RGBA8 is the source.
pub(crate) fn encoded_image(source: &Image, format: PixelFormat, levels: Vec<Vec<u8>>) -> Image {
	let image = Image { format, levels, ..source.clone_without_levels() };
	match format {
		PixelFormat::Bc3 | PixelFormat::Bc7 => Image { dxt5nm: false, ..image },
		PixelFormat::Rgba8 => image,
		_ => Image { has_alpha: false, srgb: Some(false), dxt5nm: false, ..image },
	}
}

/// An RGBA8 image (all its levels) as BC4 of its red channel, or `None` when the image is not
/// RGBA8 or its size is not a multiple of 4 (GPUs need whole blocks at level 0).
pub fn encode_bc4(image: &Image) -> Option<Image> {
	encode(image, PixelFormat::Bc4, encode_level_bc4)
}

/// An RGBA8 image (all its levels) as BC5 of its red and green channels (a normal map's X and Y;
/// Z is reconstructed when sampling), or `None` as for [`encode_bc4`].
pub fn encode_bc5(image: &Image) -> Option<Image> {
	encode(image, PixelFormat::Bc5, encode_level_bc5)
}

/// Whether [`encode_bc3`] (and BC4, BC5, BC7) take an image of this size: whole blocks at level 0.
pub(crate) fn encodable(width: u32, height: u32) -> bool {
	width.is_multiple_of(4) && height.is_multiple_of(4)
}

/// One level's rows of RGBA8 texels in `format`'s blocks (as [`encode_bc3`] and the others encode
/// a level); RGBA8 as it is.
pub(crate) fn encode_rows(format: PixelFormat, rgba: &[u8], width: u32, rows: u32) -> Vec<u8> {
	match format {
		PixelFormat::Bc3 => encode_level_bc3(rgba, width, rows),
		PixelFormat::Bc4 => encode_level_bc4(rgba, width, rows),
		PixelFormat::Bc5 => encode_level_bc5(rgba, width, rows),
		PixelFormat::Bc7 => encode_level_bc7(rgba, width, rows),
		_ => rgba.to_vec(),
	}
}

fn encode(image: &Image, format: PixelFormat, encode_level: fn(&[u8], u32, u32) -> Vec<u8>) -> Option<Image> {
	if image.format != PixelFormat::Rgba8 || !encodable(image.width, image.height) || image.layers != 1 || image.depth > 1 {
		return None;
	}
	let levels = image
		.levels
		.iter()
		.enumerate()
		.map(|(level, data)| {
			let (width, height) = ((image.width >> level).max(1), (image.height >> level).max(1));
			encode_level(data, width, height)
		})
		.collect();
	Some(encoded_image(image, format, levels))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn bc4_block_ref(values: &[u8; 16]) -> [u8; 8] {
		let (low, high) = values.iter().fold((u8::MAX, u8::MIN), |(low, high), &value| (low.min(value), high.max(value)));
		let mut block = [0u8; 8];
		block[0] = high;
		block[1] = low;
		if high == low {
			return block;
		}
		const ORDER: [u64; 8] = [0, 2, 3, 4, 5, 6, 7, 1];
		let range = (high - low) as f32;
		let mut indices = 0u64;
		for (texel, &value) in values.iter().enumerate() {
			let step = (((high - value) as f32 / range) * 7.0).round() as usize;
			indices |= ORDER[step.min(7)] << (3 * texel);
		}
		block[2..8].copy_from_slice(&indices.to_le_bytes()[..6]);
		block
	}

	fn encode_level_ref(rgba: &[u8], width: u32, height: u32, channels: &[usize]) -> Vec<u8> {
		let (w, h) = (width as usize, height as usize);
		let (bw, bh) = (w.div_ceil(4).max(1), h.div_ceil(4).max(1));
		let block_bytes = 8 * channels.len();
		let mut out = vec![0u8; bw * bh * block_bytes];
		out.chunks_mut(bw * block_bytes).enumerate().for_each(|(by, row)| {
			for bx in 0..bw {
				for (slot, &channel) in channels.iter().enumerate() {
					let mut values = [0u8; 16];
					for (texel, value) in values.iter_mut().enumerate() {
						let x = (bx * 4 + texel % 4).min(w - 1);
						let y = (by * 4 + texel / 4).min(h - 1);
						*value = rgba[(y * w + x) * 4 + channel];
					}
					let offset = bx * block_bytes + slot * 8;
					row[offset..offset + 8].copy_from_slice(&bc4_block_ref(&values));
				}
			}
		});
		out
	}

	#[test]
	fn bc4_recip_matches_float_round_exhaustively() {
		for r in 1u32..=255 {
			let recip = RECIP[r as usize];
			let step_mul = 14 * recip;
			let bias = r * recip;
			let rf = r as f32;
			for d in 0..=r {
				let expected = (((d as f32) / rf) * 7.0).round() as usize;
				let got = ((d * step_mul + bias) >> 24) as usize;
				assert_eq!(got, expected, "r={r} d={d}");
			}
		}
		// Full mip-chain bit-for-bit comparison (including non-multiple-of-4 mip levels down to 1x1)
		for (width, height) in [(16, 8), (12, 12), (20, 12), (4, 4)] {
			let seed = (width * 0x9e37_79b9) ^ (height * 0x85eb_ca6b);
			let mut img = Image::from_rgba8(width, height, noise((width * height * 4) as usize, seed));
			crate::generate_mips(&mut img);
			let bc4 = encode_bc4(&img).unwrap();
			let bc5 = encode_bc5(&img).unwrap();
			for (level, rgba) in img.levels.iter().enumerate() {
				let (w, h) = ((width >> level).max(1), (height >> level).max(1));
				assert_eq!(bc4.levels[level], encode_level_ref(rgba, w, h, &[0]), "bc4 {width}x{height} level {level}");
				assert_eq!(bc5.levels[level], encode_level_ref(rgba, w, h, &[0, 1]), "bc5 {width}x{height} level {level}");
			}
		}
	}

	fn noise(count: usize, mut seed: u32) -> Vec<u8> {
		(0..count)
			.map(|_| {
				seed ^= seed << 13;
				seed ^= seed >> 17;
				seed ^= seed << 5;
				(seed >> 24) as u8
			})
			.collect()
	}

	/// BC3 keeps a block of one colour at the colour (its one-third point within a third of a step
	/// as r-object's decoder rounds it), alpha exactly where a block's alpha is one value, every colour
	/// block in four-colour order (c0 > c1, or one colour), and a smooth gradient and noise within
	/// what BC1's four entries a block allow.
	#[test]
	fn bc3_keeps_colour_and_alpha() {
		// every grey and a few colours, one a block, with alpha one value a block
		let colours: Vec<[u8; 4]> = (0..=255u8).map(|v| [v, v.wrapping_mul(7), 255 - v, v.wrapping_mul(3)]).collect();
		let (width, height) = (16 * 4, 16 * 4);
		let mut pixels = vec![0u8; width * height * 4];
		for y in 0..height {
			for x in 0..width {
				let colour = colours[(y / 4) * 16 + x / 4];
				pixels[(y * width + x) * 4..][..4].copy_from_slice(&colour);
			}
		}
		let image = Image::from_rgba8(width as u32, height as u32, pixels.clone());
		let encoded = encode_bc3(&image).unwrap();
		assert_eq!((encoded.format, encoded.has_alpha, encoded.srgb), (PixelFormat::Bc3, image.has_alpha, image.srgb));
		let decoded = crate::to_rgba8(&encoded);
		for (got, want) in decoded.levels[0].chunks_exact(4).zip(pixels.chunks_exact(4)) {
			assert_eq!(got[3], want[3]);
			// thirds of a 5-bit step lie 2.74 apart (within 1.37 of a value), of a 6-bit one 1.35, then
			// the decoder rounds
			for (c, within) in [(0, 2), (1, 1), (2, 2)] {
				assert!((got[c] as i32 - want[c] as i32).abs() <= within, "{want:?} decoded {got:?}");
			}
		}
		for block in encoded.levels[0].chunks_exact(16) {
			let (c0, c1) = (u16::from_le_bytes([block[8], block[9]]), u16::from_le_bytes([block[10], block[11]]));
			assert!(c0 > c1 || (c0 == c1 && block[12..16] == [0; 4]), "{block:?}");
		}

		// a ramp of colours on a line (as a block's four entries are; its constant blue on a 5-bit level,
		// 65.8): within the steps of 5- and 6-bit endpoints' thirds; noise: within BC1's reach
		let rms = |a: &[u8], b: &[u8]| (a.iter().zip(b).enumerate().filter(|(i, _)| i % 4 != 3).map(|(_, (&x, &y))| (x as f64 - y as f64).powi(2)).sum::<f64>() / (a.len() as f64 * 0.75)).sqrt();
		let gradient: Vec<u8> = (0..64 * 64).flat_map(|i| [((i % 64 + i / 64) * 2) as u8, (i % 64 + i / 64 + 40) as u8, 66, 255]).collect();
		let decoded = crate::to_rgba8(&encode_bc3(&Image::from_rgba8(64, 64, gradient.clone())).unwrap());
		assert!(rms(&decoded.levels[0], &gradient) < 1.6, "gradient rms {}", rms(&decoded.levels[0], &gradient));
		let random = noise(64 * 64 * 4, 99);
		let decoded = crate::to_rgba8(&encode_bc3(&Image::from_rgba8(64, 64, random.clone())).unwrap());
		// independent channels of uniform noise (73.9 rms about their mean): a line through 16 random
		// colours leaves most of it
		let error = rms(&decoded.levels[0], &random);
		assert!(error < 65.0, "noise rms {error}");
		// the alpha a BC4 block of it: within (max - min) / 14 + 1
		for (got, want) in decoded.levels[0].chunks_exact(4).zip(random.chunks_exact(4)) {
			assert!((got[3] as i32 - want[3] as i32).abs() <= 255 / 14 + 1);
		}
		assert!(encode_bc3(&Image::from_rgba8(6, 4, vec![0; 6 * 4 * 4])).is_none());
	}

	/// BC7 keeps what BC3 keeps (whether a block is opaque, one alpha a block shares) and draws a texture nearer: one
	/// colour a block exactly, a line of colours within a level, a real-looking texture with half BC3's error at most, and noise in
	/// all four channels about as far off as BC3.
	#[test]
	fn bc7_keeps_colour_and_alpha_nearer_than_bc3() {
		let rms = |a: &[u8], b: &[u8]| (a.iter().zip(b).map(|(&x, &y)| (x as f64 - y as f64).powi(2)).sum::<f64>() / a.len() as f64).sqrt();
		let drawn = |encoded: Option<Image>| crate::to_rgba8(&encoded.unwrap()).levels.remove(0);
		// (every grey and a few colours, one a block, with one alpha a block)
		let blocks: Vec<u8> = (0..64 * 64).flat_map(|i| {
			let v = (i / 64 / 4 * 16 + i % 64 / 4) as u8;
			[v, v.wrapping_mul(7), 255 - v, v.wrapping_mul(3)]
		}).collect();
		let image = Image::from_rgba8(64, 64, blocks.clone());
		let encoded = encode_bc7(&image).unwrap();
		assert_eq!((encoded.format, encoded.has_alpha, encoded.srgb), (PixelFormat::Bc7, image.has_alpha, image.srgb));
		for (got, want) in crate::to_rgba8(&encoded).levels[0].chunks_exact(4).zip(blocks.chunks_exact(4)) {
			assert_eq!(got, want);
		}
		let gradient: Vec<u8> = (0..64 * 64).flat_map(|i| [((i % 64 + i / 64) * 2) as u8, (i % 64 + i / 64 + 40) as u8, 66, 255]).collect();
		let got = drawn(encode_bc7(&Image::from_rgba8(64, 64, gradient.clone())));
		assert!(rms(&got, &gradient) < 0.7 && got.chunks_exact(4).all(|texel| texel[3] == 255), "gradient rms {}", rms(&got, &gradient));
		let grain = noise(128 * 128, 5);
		let texture: Vec<u8> = (0..128 * 128).flat_map(|i| {
			let base = 120.0 + 60.0 * ((i % 128) as f32 * 0.11).sin() * ((i / 128) as f32 * 0.07).cos() + (grain[i] as f32 - 128.0) * 0.2;
			[base as u8, (base * 0.8 + 20.0) as u8, (base * 0.55 + 30.0) as u8, 255]
		}).collect();
		let image = Image::from_rgba8(128, 128, texture.clone());
		let (seven, three) = (rms(&drawn(encode_bc7(&image)), &texture), rms(&drawn(encode_bc3(&image)), &texture));
		assert!(seven < three * 0.5, "texture rms {seven}, BC3's {three}");
		// (a cut-out: opaque and clear texels of two colours side by side)
		let cut: Vec<u8> = (0..64 * 64).flat_map(|i| if grain[i] > 128 { [200, 60, 40, 255] } else { [30, 90, 160, 0] }).collect();
		let got = drawn(encode_bc7(&Image::from_rgba8(64, 64, cut.clone())));
		assert!(rms(&got, &cut) < 1.0 && got.chunks_exact(4).zip(cut.chunks_exact(4)).all(|(got, want)| got[3] == want[3]), "cut-out rms {}", rms(&got, &cut));
		let random = noise(64 * 64 * 4, 99);
		let image = Image::from_rgba8(64, 64, random.clone());
		let (seven, three) = (rms(&drawn(encode_bc7(&image)), &random), rms(&drawn(encode_bc3(&image)), &random));
		assert!(seven < three * 1.15, "noise rms {seven}, BC3's {three}");
		assert!(encode_bc7(&Image::from_rgba8(6, 4, vec![0; 6 * 4 * 4])).is_none());
	}

	/// The encoder beats a plain fit of the block's extremes (min / max a channel) on real-looking
	/// texture: correlated colour with fine noise.
	#[test]
	fn bc1_beats_the_bounding_box() {
		let (width, height) = (128usize, 128usize);
		let grain = noise(width * height, 5);
		let pixels: Vec<u8> = (0..width * height)
			.flat_map(|i| {
				let (x, y) = ((i % width) as f32, (i / width) as f32);
				let base = 120.0 + 60.0 * (x * 0.11).sin() * (y * 0.07).cos() + (grain[i] as f32 - 128.0) * 0.2;
				[base.clamp(0.0, 255.0) as u8, (base * 0.8 + 20.0).clamp(0.0, 255.0) as u8, (base * 0.55 + 30.0).clamp(0.0, 255.0) as u8, 255]
			})
			.collect();
		let image = Image::from_rgba8(width as u32, height as u32, pixels.clone());
		let ours = crate::to_rgba8(&encode_bc3(&image).unwrap());
		let error = |decoded: &[u8]| decoded.iter().zip(&pixels).enumerate().filter(|(i, _)| i % 4 != 3).map(|(_, (&a, &b))| (a as f64 - b as f64).powi(2)).sum::<f64>();
		// the box: each channel's extremes as the endpoints, texels at the nearest entry
		let mut boxed = pixels.clone();
		for by in 0..height / 4 {
			for bx in 0..width / 4 {
				let at = |t: usize| ((by * 4 + t / 4) * width + bx * 4 + t % 4) * 4;
				let texels: [[u8; 4]; 16] = std::array::from_fn(|t| pixels[at(t)..at(t) + 4].try_into().unwrap());
				let low: [f32; 3] = std::array::from_fn(|c| texels.iter().map(|t| t[c]).min().unwrap() as f32);
				let high: [f32; 3] = std::array::from_fn(|c| texels.iter().map(|t| t[c]).max().unwrap() as f32);
				let (q0, q1) = (quantise(high), quantise(low));
				let (_, indices) = colour_fit(&std::array::from_fn(|c| std::array::from_fn(|t| texels[t][c] as f32)), q0, q1);
				let block = pack_colour(q0, q1, &indices);
				let mut decoded = [[0u8; 4]; 16];
				crate::bc::decode_block(PixelFormat::Bc1, &block, &mut decoded, false);
				for t in 0..16 {
					boxed[at(t)..at(t) + 3].copy_from_slice(&decoded[t][..3]);
				}
			}
		}
		let (ours, boxed) = (error(&ours.levels[0]), error(&boxed));
		assert!(ours < boxed * 0.9, "ours {ours} box {boxed}");
	}

	/// A level encoded as its rows come is the level encoded whole, every format, even and odd row
	/// counts (an edge block repeats the last row either way), BC3 levels taller than a batch (made on
	/// several threads) too.
	#[test]
	fn level_encoders_match_whole_levels() {
		for (width, height) in [(16u32, 16u32), (8, 6), (4, 1), (2, 2), (1, 1), (12, 9), (24, 700), (8, 256), (8, 64), (36, 518)] {
			let pixels = noise((width * height * 4) as usize, width * 31 + height);
			for (format, level) in [(PixelFormat::Bc3, encode_level_bc3 as fn(&[u8], u32, u32) -> Vec<u8>), (PixelFormat::Bc4, encode_level_bc4), (PixelFormat::Bc5, encode_level_bc5), (PixelFormat::Bc7, encode_level_bc7)] {
				let mut encoder = LevelEncoder::new(format, width, height);
				for row in pixels.chunks_exact(width as usize * 4) {
					encoder.push(row);
				}
				assert_eq!(encoder.finish(), level(&pixels, width, height), "{format:?} {width} x {height}");
			}
			let mut encoder = LevelEncoder::new(PixelFormat::Rgba8, width, height);
			for row in pixels.chunks_exact(width as usize * 4) {
				encoder.push(row);
			}
			assert_eq!(encoder.finish(), pixels);
		}
	}

	/// generate_mips_encoded makes what generate_mips_with then the encoder make, bit for bit and
	/// with the same flags: streamed (triangle; box on even sides) and not (box in linear light, odd
	/// sides), every format, sizes BC takes and not.
	#[test]
	fn encoded_chains_match_whole_chains() {
		for (width, height) in [(64u32, 32u32), (40, 24), (12, 20), (16, 4), (6, 6), (4, 4)] {
			let mut pixels = noise((width * height * 4) as usize, width + height * 7);
			pixels[3] = 100;
			use crate::MipSpace;
			for (filter, space) in [(crate::MipFilter::Triangle, MipSpace::Linear), (crate::MipFilter::Triangle, MipSpace::Gamma2), (crate::MipFilter::Triangle, MipSpace::Stored), (crate::MipFilter::Box, MipSpace::Stored), (crate::MipFilter::Box, MipSpace::Linear), (crate::MipFilter::Box, MipSpace::Gamma2)] {
				for format in [PixelFormat::Rgba8, PixelFormat::Bc3, PixelFormat::Bc4, PixelFormat::Bc5, PixelFormat::Bc7] {
					let mut whole = Image::from_rgba8(width, height, pixels.clone());
					crate::mips::generate(&mut whole, filter, space);
					let expected = match format {
						PixelFormat::Bc3 => encode_bc3(&whole),
						PixelFormat::Bc4 => encode_bc4(&whole),
						PixelFormat::Bc5 => encode_bc5(&whole),
						PixelFormat::Bc7 => encode_bc7(&whole),
						_ => None,
					}
					.unwrap_or(whole);
					let got = crate::generate_mips_encoded(Image::from_rgba8(width, height, pixels.clone()), filter, space, format);
					assert_eq!((got.format, got.has_alpha, got.srgb, got.dxt5nm), (expected.format, expected.has_alpha, expected.srgb, expected.dxt5nm), "{width} x {height} {filter:?} {space:?} {format:?}");
					assert!(got.levels == expected.levels, "{width} x {height} {filter:?} {space:?} {format:?}");
				}
			}
		}
	}

	#[test]
	fn bc4_round_trips_within_a_step() {
		let width = 16;
		let height = 8;
		let pixels: Vec<u8> = (0..width * height).flat_map(|index| [(index * 7 % 251) as u8, (index * 3 % 200) as u8, 0, 255]).collect();
		let image = Image::from_rgba8(width, height, pixels.clone());
		for (encoded, channels) in [(encode_bc4(&image).unwrap(), vec![0]), (encode_bc5(&image).unwrap(), vec![0, 1])] {
			let decoded = crate::to_rgba8(&encoded);
			for (index, texel) in decoded.levels[0].chunks_exact(4).enumerate() {
				for &channel in &channels {
					let x = (index as u32 % width) / 4 * 4;
					let y = (index as u32 / width) / 4 * 4;
					// the block's range bounds the error: (max - min) / 14
					let block: Vec<u8> = (0..16).map(|t| pixels[(((y + t / 4) * width + x + t % 4) * 4) as usize + channel]).collect();
					let range = (*block.iter().max().unwrap() - *block.iter().min().unwrap()) as i32;
					let error = (texel[channel] as i32 - pixels[index * 4 + channel] as i32).abs();
					assert!(error <= range / 14 + 1, "texel {index} channel {channel}: error {error}, range {range}");
				}
			}
		}
		assert!(encode_bc4(&Image::from_rgba8(6, 4, vec![0; 6 * 4 * 4])).is_none());
	}
}

