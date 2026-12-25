// The local lights' shadow moments (lights.wgsl `point_light_shadow`), fused into one streaming
// compute pass over all faces in parallel using workgroup shared memory: each workgroup walks down a
// 32x64 moment tile four moment rows at a time, warping each moment texel's depth
// once into a small row buffer, blurring the row with the face's weights into a 24-row ring
// buffer, and blurring finished columns of the ring straight into the output array layer. Matches
// shadow_blur.wgsl's `fs_point_shadow_rows` + `fs_point_shadow_cols` without intermediate row-target VRAM
// traffic or per-face render-pass barriers.

const POINT_SHADOW_WARP: f32 = 5.54;
const TILE_W: u32 = 32u;
const TILE_H: u32 = 64u;
const STEP_Y: u32 = 4u;
// a blur reaches at most 8 moment texels each way (point_shadow_reach): the row buffer's width is TILE_W + 2 x 8,
// the ring's rows at least 2 x 8 + 1 + STEP_Y
const MAX_SRC_W: u32 = 48u;
const RING_H: u32 = 24u;

struct PointShadowFace {
	// near, far, range, the blur's steps (render::ShadowLight `steps`)
	params: vec4<f32>,
	// map_size, moment_size (the moments lie in the depth map's middle, texel on texel), depth_layer, out_layer
	layers: vec4<u32>,
	// xy the tile (TILE_W x TILE_H moment texels) the dispatch's first workgroup takes: a live view's kept face
	// computes again only the tiles its changed depth reaches (render::kept_shadows), each texel as the whole
	// face's dispatch computes it
	tile: vec4<u32>,
}

@group(0) @binding(0) var<storage, read> faces: array<PointShadowFace>;
@group(0) @binding(1) var light_depth_array: texture_depth_2d_array;
@group(0) @binding(2) var point_moments: texture_storage_2d_array<rgba16float, write>;

var<workgroup> row_w: array<vec4<f32>, 192>;  // STEP_Y * MAX_SRC_W (3 KB)
var<workgroup> ring: array<vec4<f32>, 768>;  // RING_H * TILE_W (12 KB; both: gpu.rs POINT_MOMENTS_WORKGROUP_BYTES)

// (These two are shadow_blur.wgsl's.) How far each way a blur of `steps` steps reaches, in moment texels: along a map's rows (`axis` 0; render::blur_reach) and along its columns (1),
// there an even number unless it has fewer than two steps
fn point_shadow_reach(steps: f32, axis: i32) -> i32 {
	let reach = min(i32(round(2.46 * sqrt(0.5 * steps))), 8);
	return select(reach - (reach % 2) * axis, 1, steps < 2.0);
}

// The weight of a texel `offset` texels from the middle against the middle's: row 2 `steps` of Pascal's triangle, or 1/4 with fewer than
// two steps (render::SUN_BLUR_MOST)
fn point_shadow_weight(offset: i32, steps: f32) -> f32 {
	if (steps < 2.0) {
		return select(0.25, 1.0, offset == 0);
	}
	var weight = 1.0;
	for (var at = 1; at <= abs(offset); at++) {
		weight *= (steps - f32(at) + 1.0) / (steps + f32(at));
	}
	return weight;
}

// Two texels of a column read in one step of the card's filter (shadow_blur.wgsl's)
fn column_pair(one: vec4<f32>, two: vec4<f32>, first: f32, second: f32) -> vec4<f32> {
	let part = floor(second / (first + second) * 256.0 + 0.5) / 256.0;
	let value = one * (1.0 - part) + two * part;
	let near = bitcast<vec4<f32>>((bitcast<vec4<u32>>(value) + vec4<u32>(0x1000u)) & vec4<u32>(0xffffe000u));
	return (first + second) * select(near, round(value * 16777216.0) / 16777216.0, abs(value) < vec4<f32>(6.103515625e-5));
}

// The warped moments (w, w², v, v²; shadow_blur.wgsl `point_shadow_warp`) of the depth at moment texel `texel`
fn point_shadow_texel(texel: vec2<i32>, face: PointShadowFace) -> vec4<f32> {
	let margin = (i32(face.layers.x) - i32(face.layers.y)) / 2;
	let near = face.params.x;
	let far = face.params.y;
	let range = face.params.z;
	let stored = textureLoad(light_depth_array, texel + margin, i32(face.layers.z), 0);
	let z = select(min(far * near / (far - stored * (far - near)) / range, 1.0), 1.0, stored >= 1.0);
	let w = -exp(-POINT_SHADOW_WARP * (2.0 * z - 1.0));
	let v = exp(POINT_SHADOW_WARP * (2.0 * z - 1.0));
	return vec4<f32>(w, w * w, v, v * v);
}

// `moments` as a 16-bit float holds them, cut off (shadow_blur.wgsl's)
const SUN_MOMENTS_SLACK: f32 = 1.5e-6;
fn stored_moments(moments: vec4<f32>) -> vec4<f32> {
	let value = moments * (1.0 + SUN_MOMENTS_SLACK);
	let cut = bitcast<vec4<f32>>(bitcast<vec4<u32>>(value) & vec4<u32>(0xffffe000u));
	return select(cut, trunc(value * 16777216.0) / 16777216.0, abs(value) < vec4<f32>(6.103515625e-5));
}

@compute @workgroup_size(32, 4, 1)
fn cs_point_shadow_moments(
	@builtin(workgroup_id) wg_id: vec3<u32>,
	@builtin(local_invocation_id) lid: vec3<u32>,
) {
	let face = faces[wg_id.z];
	let moment_size_i = i32(face.layers.y);
	let out_layer = i32(face.layers.w);
	let reach = point_shadow_reach(face.params.w, 0);
	let reach_down = point_shadow_reach(face.params.w, 1);
	var weights: array<f32, 9>;
	var norm = 0.0;
	var norm_down = 0.0;
	for (var d = 0; d <= reach; d++) {
		let weight = point_shadow_weight(d, face.params.w);
		weights[d] = weight;
		norm += select(2.0, 1.0, d == 0) * weight;
		norm_down += select(select(2.0, 1.0, d == 0) * weight, 0.0, d > reach_down);
	}

	let mx0 = i32((wg_id.x + face.tile.x) * TILE_W);
	let my0 = i32((wg_id.y + face.tile.y) * TILE_H);
	let my_end = min(my0 + i32(TILE_H), moment_size_i);
	let x_base = mx0 - reach;
	let y_base = my0 - reach;
	let src_w = TILE_W + u32(2 * reach);
	let src_h = u32(my_end - my0 + 2 * reach);

	let mx = mx0 + i32(lid.x);
	let mx_valid = mx < moment_size_i;
	let row_off = lid.y * MAX_SRC_W;
	let steps = (src_h + STEP_Y - 1u) / STEP_Y;
	var next_my = my0;

	for (var step = 0u; step < steps; step++) {
		let sy_base = step * STEP_Y;
		let sy = sy_base + lid.y;
		if (sy < src_h) {
			let py = clamp(y_base + i32(sy), 0, moment_size_i - 1);
			for (var sx = lid.x; sx < src_w; sx += TILE_W) {
				let px = clamp(x_base + i32(sx), 0, moment_size_i - 1);
				row_w[row_off + sx] = point_shadow_texel(vec2<i32>(px, py), face);
			}
		}
		workgroupBarrier();

		if (sy < src_h && mx_valid) {
			var sum = vec4<f32>(0.0);
			for (var d = -reach; d <= reach; d++) {
				sum += weights[abs(d)] * row_w[row_off + u32(i32(lid.x) + reach + d)];
			}
			ring[(sy % RING_H) * TILE_W + lid.x] = stored_moments(sum / norm);
		}
		workgroupBarrier();

		let y_hi_done = y_base + i32(min(sy_base + STEP_Y, src_h)) - 1;
		let my = next_my + i32(lid.y);
		if (my < my_end && my + reach <= y_hi_done && mx_valid) {
			let middle = u32(my - y_base);
			var sum = ring[(middle % RING_H) * TILE_W + lid.x];
			for (var d = 1; d <= reach_down; d += 2) {
				let further = min(d + 1, reach_down);
				let second = select(0.0, weights[further], d < reach_down);
				for (var side = -1; side <= 1; side += 2) {
					let one = ring[(u32(i32(middle) + side * d) % RING_H) * TILE_W + lid.x];
					let two = ring[(u32(i32(middle) + side * further) % RING_H) * TILE_W + lid.x];
					sum += column_pair(one, two, weights[d], second);
				}
			}
			textureStore(point_moments, vec2<i32>(mx, my), out_layer, stored_moments(sum / norm_down));
		}
		for (var r = 0; r < 4; r++) {
			if (next_my < my_end && next_my + reach <= y_hi_done) {
				next_my += 1;
			}
		}
	}
}

@compute @workgroup_size(16, 8, 1)
fn cs_point_shadow_empty(@builtin(global_invocation_id) gid: vec3<u32>) {
	let face = faces[gid.z];
	if (gid.x < face.layers.y && gid.y < face.layers.y) {
		let w = -exp(-POINT_SHADOW_WARP);
		let v = exp(POINT_SHADOW_WARP);
		textureStore(point_moments, vec2<i32>(gid.xy), i32(face.layers.w), stored_moments(vec4<f32>(w, w * w, v, v * v)));
	}
}
