// Screen-space ambient occlusion in the manner of the open literature (a spiral of samples against the pixel's plane with
// a range falloff, a depth-aware blur, a joint bilateral upsampling), its figures measured on Roblox's pictures
// (render::ao). The opaque parts' depth, the farthest of a pixel's 4 samples, halved to the farthest of 2 x 2 pixels;
// the occlusion of each half-resolution pixel by a spiral of samples turned per pixel; the results blurred at half
// resolution; then each pixel's of the four round it, by their distance and depth. The surfaces' flat ambient and sky
// light take its square (mesh.wgsl kept_light).

struct AoParams {
	// xyz the camera's forward, w its near plane
	forward: vec4<f32>,
	// xyz what a unit of ndc x adds to the ray through a pixel (one stud deep), w the disk's radius
	// (half-resolution pixels)
	right: vec4<f32>,
	// xyz what a unit of ndc y adds, w the strength
	up: vec4<f32>,
	// x how much lower a sample counts than it is over the pixel's plane (studs a stud of view depth), y the reach (studs),
	// z the power of its place along the spiral that a sample's distance goes by, w the quarter turns each place is seen in
	params: vec4<f32>,
	// x the difference of two pixels' inverse view depths up to which the blur takes them for one surface (1 / stud), y the
	// difference in depth that counts as none (studs), z the fade's view depth and w its width (studs)
	extra: vec4<f32>,
	// x how fast a result fades with the step in depth it comes across (1 / stud); a step in inverse depth is joined where the
	// depth runs on beside it by the step / (y + step / z)
	across: vec4<f32>,
}

// each pixel's surface depth (the prepass's, the farthest covered sample's with several; 0: none)
@group(0) @binding(0) var depths: texture_2d<f32>;
// the half-resolution normals (fs_ao); the surfaces' for the kept occlusion's tiles (cs_ao_changed, cs_ao_keep)
@group(0) @binding(1) var normals: texture_2d<f32>;
@group(0) @binding(2) var<uniform> ao: AoParams;
// the half-resolution results: the disk's (fs_ao_blur), or the blurred ones (fs_ao_up)
@group(0) @binding(3) var occlusion: texture_2d<f32>;
// the multisampled prepass (fs_ao_resolve); its depth read as a float texture, as Mali-G71's Vulkan driver
// fails to make any pipeline that reads a multisampled depth texture
@group(0) @binding(5) var depth_samples: texture_multisampled_2d<f32>;
@group(0) @binding(6) var normal_samples: texture_multisampled_2d<f32>;
// 1 over the half-resolution view depth (0: no surface)
@group(0) @binding(7) var half_depths: texture_2d<f32>;
@group(0) @binding(8) var nearest: sampler;

// how deep a sample's point lies at most (studs): one among pixels no surface covers
const FARTHEST: f32 = 5000.0;

// the view depth of a reversed depth above 0
fn view_depth(depth: f32) -> f32 {
	return ao.forward.w / depth;
}

// the point `depth` deep that shows at `at` (pixels) in a picture of `size`, the eye at the origin
fn point(at: vec2<f32>, size: vec2<f32>, depth: f32) -> vec3<f32> {
	return (ao.forward.xyz + ao.right.xyz * (at.x / size.x * 2.0 - 1.0) + ao.up.xyz * (1.0 - at.y / size.y * 2.0)) * depth;
}

// The planes of the depth the occlusion works on (studs): the documented Camera.NearPlaneZ, and the far one
const NEAR_PLANE: f32 = 0.1;
const FAR_PLANE: f32 = 100000.0;

// An inverse view depth as the occlusion's passes hold it: the reversed depth between those planes cut to a 16-bit float's 10
// bits, 0.05 studs apart at 50 studs and 0.35 at 540 (the stripes on the far floor of the scene board's camera/fov-1).
fn held(inverse: f32) -> f32 {
	let reversed = NEAR_PLANE * inverse - NEAR_PLANE / FAR_PLANE;
	return (bitcast<f32>(bitcast<u32>(reversed) & 0xffffe000u) + NEAR_PLANE / FAR_PLANE) / NEAR_PLANE;
}

// The half-resolution depth and normal: the farthest of a half-resolution pixel's 2 x 2 pixels, with its normal
struct AoHalf {
	@location(0) depth: vec4<f32>,
	@location(1) normal: vec4<f32>,
}

// the shorter of the steps along `step` between the point `p` that `pixel` shows and the points its two neighbours show
fn along(pixel: vec2<i32>, step: vec2<i32>, size: vec2<i32>, p: vec3<f32>) -> vec3<f32> {
	var shortest = vec3<f32>(1e9);
	for (var way = -1; way <= 1; way += 2) {
		let q = pixel + step * way;
		if (any(q < vec2<i32>(0)) || any(q >= size)) {
			continue;
		}
		let depth = textureLoad(depths, q, 0).x;
		if (depth <= 0.0) {
			continue;
		}
		let between = (point(vec2<f32>(q) + 0.5, vec2<f32>(size), view_depth(depth)) - p) * f32(way);
		if (dot(between, between) < dot(shortest, shortest)) {
			shortest = between;
		}
	}
	return shortest;
}

@fragment
fn fs_ao_half(input: FullscreenOutput) -> AoHalf {
	let size = vec2<i32>(textureDimensions(depths));
	// (a half-resolution pixel stands for the second and third pixel from its start, not the first two)
	let first = vec2<i32>(input.clip.xy) * 2 + 1;
	// reversed depth: 0 uncovered, smaller further
	var farthest = 2.0;
	var chosen = first;
	for (var y = 0; y < 2; y++) {
		for (var x = 0; x < 2; x++) {
			let q = min(first + vec2<i32>(x, y), size - 1);
			let d = textureLoad(depths, q, 0).x;
			if (d < farthest) {
				farthest = d;
				chosen = q;
			}
		}
	}
	var output: AoHalf;
	output.depth = vec4<f32>(0.0);
	output.normal = vec4<f32>(0.0);
	if (farthest > 0.0) {
		let depth = view_depth(farthest);
		let p = point(vec2<f32>(chosen) + 0.5, vec2<f32>(size), depth);
		let n = cross(along(chosen, vec2<i32>(1, 0), size, p), along(chosen, vec2<i32>(0, -1), size, p));
		output.depth.x = held(1.0 / depth);
		output.normal = vec4<f32>(n / max(length(n), 1e-20), 1.0);
	}
	return output;
}

// Results are held in 8-bit steps: a pixel's own is rounded to the nearest, so the last traces of a halo go.
fn nearest_step(a: f32) -> f32 {
	return floor(a * 255.0 + 0.5) / 255.0;
}
// What a pixel shows is cut and not rounded.
fn cut(a: f32) -> f32 {
	return floor(a * 255.0 + 0.001) / 255.0;
}
// The same for an average: one of equal results below 1 comes out a step lower too (grey walls behind bars and plates).
fn cut_average(a: f32) -> f32 {
	return select(floor(a * 255.0 - 0.002) / 255.0, 1.0, a > 0.99999);
}

const SAMPLES: i32 = 16;
// how close to its own point a pixel samples (half-resolution pixels): never on it, where a sample has no direction
const CLOSEST: f32 = 0.005;
// the order in which 4 x 4 pixels share a sample's step along the spiral (Bayer 1973)
const ORDER: array<f32, 16> = array<f32, 16>(0.0, 8.0, 2.0, 10.0, 12.0, 4.0, 14.0, 6.0, 3.0, 11.0, 1.0, 9.0, 15.0, 7.0, 13.0, 5.0);

// The occlusion of a half-resolution pixel C with normal n: each sample's point P counts as if t studs lower than it
// is over the pixel's plane, t growing with the view depth, v = P - n t - C, c the cosine of v with n:
// A = max(0, 1 - strength mean(max(0, c) max(0, 1 - (|v| / reach)^2))), faded out with the view depth. The samples lie at 16
// places along a spiral of 1.8 turns, each seen in 4 quarter turns, the places shifted per pixel; a sample's depth is read between
// the four half-resolution pixels round it, bilinearly in 1 over the depth (as a depth buffer's values lie). One outside the
// picture lies at the nearest place inside, at the depth read there; on the right the inside ends two half-resolution pixels before the
// picture does (measured to a quarter of a pixel; why isn't known).
@fragment
fn fs_ao(input: FullscreenOutput) -> @location(0) vec4<f32> {
	let pixel = vec2<i32>(input.clip.xy);
	let extent = vec2<f32>(textureDimensions(half_depths));
	let inverse = textureLoad(half_depths, pixel, 0).x;
	if (inverse <= 0.0) {
		return vec4<f32>(1.0);
	}
	let depth = 1.0 / inverse;
	let fade = 1.0 / (1.0 + exp(min((depth - ao.extra.z) / ao.extra.w, 80.0)));
	if (fade < 0.002) {
		return vec4<f32>(1.0);
	}
	let middle = vec2<f32>(pixel) + 0.5;
	let n = textureLoad(normals, pixel, 0).xyz;
	let origin = point(middle, extent, depth) + n * (ao.params.x * depth);
	// interleaved gradient noise (Jimenez 2014), over the picture instead of its pixels
	let noise = fract(52.9829189 * fract(dot(0.5 * middle / extent, vec2<f32>(0.06711056, 0.00583715))));
	let phase = (ORDER[(pixel.y & 3) * 4 + (pixel.x & 3)] + 0.5) / 16.0 - 0.5 + noise;
	let turns = i32(ao.params.w);
	let reach = 1.0 / (ao.params.y * ao.params.y);
	var sum = 0.0;
	for (var i = 0; i < SAMPLES; i++) {
		let place = f32(i) + phase;
		let radius = pow(max(place, 0.0) / f32(SAMPLES), ao.params.z) * ao.right.w + CLOSEST;
		let angle = 0.7234 * place - 0.8636;
		var offset = vec2<f32>(cos(angle), sin(angle)) * radius;
		for (var turn = 0; turn < turns; turn++) {
			offset = vec2<f32>(-offset.y, offset.x);
			let at = clamp(middle + offset, vec2<f32>(0.0), max(extent - vec2<f32>(2.0, 0.0), vec2<f32>(0.0)));
			let read = clamp(at, vec2<f32>(0.5), extent - 0.5);
			// the corner the four pixels round it share
			let corner = floor(read - 0.5) + 1.0;
			let part = read + 0.5 - corner;
			let four = textureGather(0, half_depths, nearest, corner / extent);
			let there = 1.0 / max(mix(mix(four.w, four.z, part.x), mix(four.x, four.y, part.x), part.y), 1.0 / FARTHEST);
			let v = point(at, extent, there) - origin;
			let d2 = max(dot(v, v), 1e-12);
			sum += max(0.0, dot(v, n)) * inverseSqrt(d2) * max(0.0, 1.0 - d2 * reach);
		}
	}
	let a = max(0.0, 1.0 - ao.up.w * sum / f32(turns * SAMPLES));
	return vec4<f32>(nearest_step(1.0 - fade * (1.0 - a)), 0.0, 0.0, 1.0);
}

// The studs between two inverse view depths over the farther depth squared
fn apart(a: f32, b: f32) -> f32 {
	return abs(b - a) * min(a, b) / max(a, b);
}

// Whether the blur goes on from a pixel to the next one, `a` and `b` their inverse view depths, `before` and `after` those of
// the pixels on either side of the two: where they are `across.w` `apart` or less, or where the depth runs on the same way beside
// the step. So it stops at a step in depth, but not where a face seen almost edge-on or a round one turns away.
fn joined(before: f32, a: f32, b: f32, after: f32) -> bool {
	if (a <= 0.0 || b <= 0.0) {
		return false;
	}
	let step = b - a;
	let size = abs(step);
	let on = max((a - before) * sign(step), (after - b) * sign(step));
	return apart(a, b) <= ao.across.w || on >= size / (ao.across.y + size / ao.across.z);
}

// Of two small steps in a row (`across.w`) both together have to be within `extra.x`: a floor seen at a low angle is blurred over fewer rows
fn within(a: f32, b: f32, c: f32) -> bool {
	return max(apart(a, b), apart(b, c)) > ao.across.w || abs(c - a) <= ao.extra.x;
}

// How many pixels the blur goes from `pixel` along `step`, up to 2: x against it, y with it
fn blur_reach(pixel: vec2<i32>, step: vec2<i32>, last: vec2<i32>) -> vec2<i32> {
	var inverse: array<f32, 7>;
	for (var i = 0; i < 7; i++) {
		inverse[i] = textureLoad(half_depths, clamp(pixel + step * (i - 3), vec2<i32>(0), last), 0).x;
	}
	var reach = vec2<i32>(0);
	if (joined(inverse[4], inverse[3], inverse[2], inverse[1])) {
		reach.x = select(1, 2, joined(inverse[3], inverse[2], inverse[1], inverse[0]) && within(inverse[3], inverse[2], inverse[1]));
	}
	if (joined(inverse[2], inverse[3], inverse[4], inverse[5])) {
		reach.y = select(1, 2, joined(inverse[3], inverse[4], inverse[5], inverse[6]) && within(inverse[3], inverse[4], inverse[5]));
	}
	return reach;
}

// The half-resolution results blurred over the 5 x 5 round each, weighted 1 2 2 2 1 each way: along the rows, then the rows'
// means along the columns, each way as far as the pixels are joined
@fragment
fn fs_ao_blur(input: FullscreenOutput) -> @location(0) vec4<f32> {
	let pixel = vec2<i32>(input.clip.xy);
	if (textureLoad(half_depths, pixel, 0).x <= 0.0) {
		return vec4<f32>(1.0);
	}
	let last = vec2<i32>(textureDimensions(half_depths)) - 1;
	let rows = blur_reach(pixel, vec2<i32>(0, 1), last);
	var sum = 0.0;
	var weights = 0.0;
	for (var dy = -rows.x; dy <= rows.y; dy++) {
		let row = clamp(pixel + vec2<i32>(0, dy), vec2<i32>(0), last);
		let columns = blur_reach(row, vec2<i32>(1, 0), last);
		var part = 0.0;
		var parts = 0.0;
		for (var dx = -columns.x; dx <= columns.y; dx++) {
			let q = clamp(row + vec2<i32>(dx, 0), vec2<i32>(0), last);
			let w = select(2.0, 1.0, abs(dx) == 2);
			part += w * textureLoad(occlusion, q, 0).x;
			parts += w;
		}
		let w = select(2.0, 1.0, abs(dy) == 2);
		sum += w * cut_average(part / parts);
		weights += w;
	}
	return vec4<f32>(cut_average(sum / weights), 0.0, 0.0, 1.0);
}

// A pixel's occlusion: of the four half-resolution results round it, bilinearly, each over the difference between its
// depth and the pixel's (joint bilateral upsampling, Kopf et al. 2007), so at a step in depth its own side's; where none is on
// its side, theirs, the fainter the further off they are
@fragment
fn fs_ao_up(input: FullscreenOutput) -> @location(0) vec4<f32> {
	let pixel = vec2<i32>(input.clip.xy);
	let surface = textureLoad(depths, pixel, 0).x;
	if (surface <= 0.0) {
		return vec4<f32>(1.0);
	}
	let depth = 1.0 / held(1.0 / view_depth(surface));
	let last = vec2<i32>(textureDimensions(half_depths)) - 1;
	let texel = pixel / 2;
	let side = (pixel & vec2<i32>(1)) * 2 - 1;
	var sum = 0.0;
	var weights = 0.0;
	var apart = 0.0;
	var widest = 0.0;
	for (var i = 0; i < 4; i++) {
		let step = vec2<i32>(i & 1, i >> 1u);
		let q = clamp(texel + step * side, vec2<i32>(0), last);
		let there = textureLoad(half_depths, q, 0).x;
		if (there <= 0.0) {
			continue;
		}
		let near = vec2<f32>(0.75) - 0.5 * vec2<f32>(step);
		let away = abs(1.0 / there - depth);
		widest = max(widest, away);
		let w = near.x * near.y / (ao.extra.y + away);
		sum += w * textureLoad(occlusion, q, 0).x;
		apart += w * away;
		weights += w;
	}
	if (weights <= 0.0) {
		return vec4<f32>(1.0);
	}
	let a = 1.0 - (1.0 - sum / weights) / (1.0 + ao.across.x * apart / weights);
	// (beside a step in depth the four are averaged, away from one they are as good as equal)
	return vec4<f32>(select(cut(a), cut_average(a), widest > 0.5), 0.0, 0.0, 1.0);
}

// The multisampled prepass resolved to one sample per pixel: the farthest sample's depth and normal; a
// pixel with a sample no surface covers stays empty (depth 0), the background the farthest of all
struct Resolved {
	@location(0) depth: vec4<f32>,
	@location(1) normal: vec4<f32>,
}

@fragment
fn fs_ao_resolve(input: FullscreenOutput) -> Resolved {
	let pixel = vec2<i32>(input.clip.xy);
	var resolved: Resolved;
	resolved.depth = vec4<f32>(0.0);
	resolved.normal = vec4<f32>(0.0);
	// reversed depth: 0 uncovered, smaller further
	var farthest = 2.0;
	for (var s = 0; s < i32(textureNumSamples(depth_samples)); s++) {
		let d = textureLoad(depth_samples, pixel, s).x;
		if (d < farthest) {
			farthest = d;
			resolved.normal = vec4<f32>(textureLoad(normal_samples, pixel, s).xyz, 1.0);
		}
	}
	if (farthest <= 0.0) {
		resolved.normal = vec4<f32>(0.0);
		return resolved;
	}
	resolved.depth = vec4<f32>(farthest, 0.0, 0.0, 0.0);
	return resolved;
}

// A clip's occlusion kept from frame to frame while its camera holds still (render::ao::AoHistory). A
// pixel's occlusion is a function of the AO's parameters, the surface depths within the disk's reach
// and its own normal, then of the occlusion and view depths within the blur's: where none of those
// changed, the kept occlusion is this frame's. Tiles of 16 x 16 AO pixels whose depths or normals
// changed bit for bit (`cs_ao_changed`, against the copies `cs_ao_keep` keeps) are listed with every
// tile within the blur's reach of them and the disk's reach of those (`cs_ao_tiles`); the disk and the
// blur run on those alone (`vs_ao_tile_half` places `fs_ao`'s and `fs_ao_blur`'s quads, `vs_ao_tile`
// `fs_ao_up`'s), the same arithmetic on the same values.

const HISTORY_TILE: u32 = 16u;
// where the disk's list of tiles starts in `tile_lists` (words)
const DISK_LIST: u32 = 64u;

// the last kept frame's surface depths and normals
@group(0) @binding(9) var kept_depths: texture_2d<f32>;
@group(0) @binding(10) var kept_normals: texture_2d<f32>;
// one word a tile: whether its depths or normals changed
@group(0) @binding(11) var<storage, read_write> tile_changed: array<u32>;
var<workgroup> group_changed: atomic<u32>;

@compute @workgroup_size(16, 16)
fn cs_ao_changed(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_id) local: vec3<u32>, @builtin(local_invocation_index) index: u32, @builtin(num_workgroups) groups: vec3<u32>) {
	if (index == 0u) {
		atomicStore(&group_changed, 0u);
	}
	workgroupBarrier();
	let size = vec2<u32>(textureDimensions(depths));
	let pixel = group.xy * HISTORY_TILE + local.xy;
	if (all(pixel < size)) {
		let at = vec2<i32>(pixel);
		let depth = bitcast<u32>(textureLoad(depths, at, 0).x) != bitcast<u32>(textureLoad(kept_depths, at, 0).x);
		let normal = any(bitcast<vec4<u32>>(textureLoad(normals, at, 0)) != bitcast<vec4<u32>>(textureLoad(kept_normals, at, 0)));
		if (depth || normal) {
			atomicOr(&group_changed, 1u);
		}
	}
	workgroupBarrier();
	if (index == 0u) {
		tile_changed[group.y * groups.x + group.x] = atomicLoad(&group_changed);
	}
}

// this frame's depths and normals kept for the next: the changed tiles' (`keep_all` in `history.x`: all)
struct History {
	// x 1: keep every tile; y the tiles across; z the disk's reach and w the last pass's, in tiles
	params: vec4<u32>,
	// xy the AO targets' size in pixels, zw the half-resolution ones'
	size: vec4<f32>,
	// x where the last pass's list starts in `tile_lists` (a word), y the tiles
	lists: vec4<u32>,
}
@group(0) @binding(12) var<uniform> history: History;
@group(0) @binding(13) var keep_depths: texture_storage_2d<r32float, write>;
@group(0) @binding(14) var keep_normals: texture_storage_2d<rgba16float, write>;
@group(0) @binding(15) var<storage, read> changed_tiles: array<u32>;

@compute @workgroup_size(16, 16)
fn cs_ao_keep(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_id) local: vec3<u32>) {
	if (history.params.x == 0u && changed_tiles[group.y * history.params.y + group.x] == 0u) {
		return;
	}
	let size = vec2<u32>(textureDimensions(depths));
	let pixel = group.xy * HISTORY_TILE + local.xy;
	if (any(pixel >= size)) {
		return;
	}
	let at = vec2<i32>(pixel);
	textureStore(keep_depths, at, textureLoad(depths, at, 0));
	textureStore(keep_normals, at, textureLoad(normals, at, 0));
}

// the indirect arguments ([0, 4) the disk's and the blur's quads, [4, 8) the last pass's) and the lists of
// tiles (x | y << 16): the disk's and the blur's from word 64, the last pass's from `history.lists.x`
@group(0) @binding(16) var<storage, read_write> tile_lists: array<atomic<u32>>;

@compute @workgroup_size(64)
fn cs_ao_tiles(@builtin(global_invocation_id) id: vec3<u32>) {
	let across = history.params.y;
	let count = history.lists.y;
	let down = count / across;
	if (id.x == 0u) {
		atomicStore(&tile_lists[0], 6u);
		atomicStore(&tile_lists[2], 0u);
		atomicStore(&tile_lists[3], 0u);
		atomicStore(&tile_lists[4], 6u);
		atomicStore(&tile_lists[6], 0u);
		atomicStore(&tile_lists[7], 0u);
	}
	if (id.x >= count) {
		return;
	}
	let tile = vec2<i32>(i32(id.x % across), i32(id.x / across));
	let disk = i32(history.params.z);
	let up = i32(history.params.w);
	// the nearest changed tile, in tiles each way (the larger of the two), up to the disk's reach
	var nearest = disk + 1;
	for (var dy = -disk; dy <= disk; dy++) {
		for (var dx = -disk; dx <= disk; dx++) {
			let other = tile + vec2<i32>(dx, dy);
			if (any(other < vec2<i32>(0)) || other.x >= i32(across) || other.y >= i32(down)) {
				continue;
			}
			if (changed_tiles[u32(other.y) * across + u32(other.x)] != 0u) {
				nearest = min(nearest, max(abs(dx), abs(dy)));
			}
		}
	}
	let packed = u32(tile.x) | (u32(tile.y) << 16u);
	if (nearest <= disk) {
		let slot = atomicAdd(&tile_lists[1], 1u);
		atomicStore(&tile_lists[DISK_LIST + slot], packed);
	}
	if (nearest <= up) {
		let slot = atomicAdd(&tile_lists[5], 1u);
		atomicStore(&tile_lists[history.lists.x + slot], packed);
	}
}

// a tile's quad (two triangles over its 16 x 16 pixels, or its 8 x 8 half-resolution ones; the target's
// edge clips the last row and column)
fn tile_quad(index: u32, tile: u32, side: u32, size: vec2<f32>) -> FullscreenOutput {
	let corner = vec2<u32>(select(0u, 1u, index == 1u || index == 4u || index == 5u), select(0u, 1u, index == 2u || index == 3u || index == 5u));
	let pixel = vec2<f32>((vec2<u32>(tile & 0xffffu, tile >> 16u) + corner) * side);
	let x = pixel.x / size.x * 2.0 - 1.0;
	let y = 1.0 - pixel.y / size.y * 2.0;
	var output: FullscreenOutput;
	output.clip = vec4<f32>(x, y, 0.0, 1.0);
	output.ndc = vec2<f32>(x, y);
	return output;
}

@vertex
fn vs_ao_tile(@builtin(vertex_index) index: u32, @location(0) tile: u32) -> FullscreenOutput {
	return tile_quad(index, tile, HISTORY_TILE, history.size.xy);
}

@vertex
fn vs_ao_tile_half(@builtin(vertex_index) index: u32, @location(0) tile: u32) -> FullscreenOutput {
	return tile_quad(index, tile, HISTORY_TILE / 2u, history.size.zw);
}
