// The sun's shadow, shared by the part and GUI passes: Studio's cascaded exponential variance shadow
// maps (notes/render.md "Shadows"). Each view's cascades are spheres along its axis; their blurred
// warped moments (shadow_blur.wgsl) sit side by side in one atlas. And the light grid's reads (notes/render.md
// "Light grid"): the sky's visibility and the sun past the shadow maps.

@group(0) @binding(2) var sun_moments: texture_2d<f32>;
// the light grid, one texel per 4-stud voxel (render::lightgrid): the sky's visibility in r, the sun's light through
// it in g (needs `linear_sampler` declared)
@group(0) @binding(15) var light_grid: texture_3d<f32>;

// Four texels of 16-bit moments (the sun's, and lights.wgsl's of the local lights) blended for a point `part` of the way from `m00` to the next column and row,
// as the client's card does it: that part goes to the nearest 1/256, the product of its two numbers too, and the result to the nearest 16-bit
// float. (A card's own filter would do it, but cards differ, and the sun's atlas holds only some of a map's texels.)
fn filtered_moments(m00: vec4<f32>, m10: vec4<f32>, m01: vec4<f32>, m11: vec4<f32>, part: vec2<f32>) -> vec4<f32> {
	let f = floor(part * 256.0 + 0.5) / 256.0;
	let both = floor(f.x * f.y * 256.0 + 0.5) / 256.0;
	let moments = (1.0 - f.x - f.y + both) * m00 + (f.x - both) * m10 + (f.y - both) * m01 + both * m11;
	let near = bitcast<vec4<f32>>((bitcast<vec4<u32>>(moments) + vec4<u32>(0x1000u)) & vec4<u32>(0xffffe000u));
	return select(near, round(moments * 16777216.0) / 16777216.0, abs(moments) < vec4<f32>(6.103515625e-5));
}

// A cascade's blurred moments at `uv` (0..1 over its square), bilinear between its texels: those the
// atlas holds (`rect`, frame.shadow_rects), the others as the nearest of them
fn sun_moments_at(region: vec4<f32>, rect: vec4<f32>, uv: vec2<f32>) -> vec4<f32> {
	let side = region.y;
	let position = uv * side - 0.5;
	let base = floor(position);
	let low = vec2<i32>(rect.xy);
	let high = vec2<i32>(rect.zw);
	let column = i32(region.x);
	let x0 = clamp(i32(base.x), low.x, high.x) + column;
	let x1 = clamp(i32(base.x) + 1, low.x, high.x) + column;
	let y0 = clamp(i32(base.y), low.y, high.y) - low.y;
	let y1 = clamp(i32(base.y) + 1, low.y, high.y) - low.y;
	return filtered_moments(textureLoad(sun_moments, vec2<i32>(x0, y0), 0), textureLoad(sun_moments, vec2<i32>(x1, y0), 0), textureLoad(sun_moments, vec2<i32>(x0, y1), 0), textureLoad(sun_moments, vec2<i32>(x1, y1), 0), position - base);
}

// Chebyshev's bound on the lit share of a receiver at warped depth `depth` behind the moments (mean,
// mean square); the variance is at least `least` of the depth squared (Studio's leak near occluders: SUN_LEAK)
fn chebyshev(moments: vec2<f32>, depth: f32, least: f32) -> f32 {
	if (depth <= moments.x) {
		return 1.0;
	}
	let variance = max(moments.y - moments.x * moments.x, least * depth * depth);
	let d = depth - moments.x;
	return variance / (variance + d * d);
}

// A surface turned away from the sun by its true normal still takes it where its normal map faces the sun: this much less per unit of
// |n·l|, none from n·l -0.5. Fitted on Studio Edit's 3d-surface/sun-turned-faces (ClayRoofTiles fronts turned 2 to 25 degrees, 0.2 and 4
// studs thick: summed difference of the fronts' means 117.1 with no sun there, 19.4 with all of it, 8.5 so); fronts not fitted: 55.2,
// 11.7, 4.1 (1 stud thick) and 73.4, 27.9, 16.3 (Brick)
const SUN_TURNED_FALLOFF: f32 = 2.0;

// How far behind an occluder light still leaks, of the studs a depth of 1 is in its map (render::SunCascade::span): d studs behind it a receiver takes
// 1 / (1 + (d / L)^2) before the cut, L being this share of them: 0.39, 0.56, 1.24 and 4.5 studs in the four maps at a field of view of 50. Read from
// the feet of poles' shadows (the recordings render::SUN_WARP names), with the moments stored as the client stores them. Twelve see-through plates in
// front of a floor, seen along the sunlight (studio-automation obj-board/side/shadow-leak), were not fitted and agree.
const SUN_LEAK: f32 = 0.0075;

fn shadow_factor(world_position: vec3<f32>, normal: vec3<f32>) -> f32 {
	if (frame.sun_direction.w < 0.5) {
		return 1.0;
	}
	// the first cascade whose sphere holds the point; no shadow beyond the last
	var cascade = -1;
	for (var index = 0; index < 4; index++) {
		let candidate = frame.shadow_spheres[index];
		if (candidate.w > 0.0 && distance(world_position, candidate.xyz) < candidate.w) {
			cascade = index;
			break;
		}
	}
	if (cascade < 0) {
		return 1.0;
	}
	let region = frame.shadow_regions[cascade];
	// nothing further from the camera than the shadows' reach (render::SunShadowQuality::reach)
	// (`camera_distance`, but with frame.fog.w on the other side: frame.shadow.z is never below 0, so the answer is the same. Windows' software renderer runs out of
	// stack on a `max(…, 0)` compared with a uniform here, in every scene, whatever the stack's size: tests/software_renderer.rs)
	if (length(world_position - frame.camera_position.xyz) > frame.shadow.z + frame.fog.w) {
		return 1.0;
	}
	let sphere = frame.shadow_spheres[cascade];
	let clip = frame.shadow_cascades[cascade] * vec4<f32>(world_position, 1.0);
	let uv = vec2<f32>(clip.x * 0.5 + 0.5, 0.5 - clip.y * 0.5);
	let moments = sun_moments_at(region, frame.shadow_rects[cascade], uv);
	// the receiver's depth as the moments hold it
	let z = clamp((region.z - dot(world_position - sphere.xyz, frame.sun_direction.xyz)) / region.w, -1.0, 1.0);
	let exponent = frame.shadow.y;
	let least = exponent * exponent * SUN_LEAK * SUN_LEAK;
	let lit = min(chebyshev(moments.xy, exp(exponent * z), least), chebyshev(moments.zw, -exp(-exponent * z), least));
	let turned = clamp(1.0 + SUN_TURNED_FALLOFF * dot(normal, frame.sun_direction.xyz), 0.0, 1.0);
	// Studio darkens what the bound lets through (its leak reduction): lit shares up to frame.shadow.w
	// go black, the rest rescaled
	return clamp((lit - frame.shadow.w) / (1.0 - frame.shadow.w), 0.0, 1.0) * turned;
}

// The share of the sun's light Terrain Clouds leave at `world_position`: their dimming holds within
// 585 studs of the camera across (either way) and fades out by 700, as Studio's light grid carries it
// (notes/render.md "Clouds")
fn cloud_sun(world_position: vec3<f32>) -> f32 {
	let across = max(abs(world_position.x - frame.cloud_sun.y), abs(world_position.z - frame.cloud_sun.z));
	return 1.0 - frame.cloud_sun.x * (1.0 - saturate((across - 585.0) / 115.0));
}

// A Roblox client lights a face turned away from the sun by SUN_BACK_LIGHT · |n·l| of the sun's diffuse light where it does
// not take the sun as round the focus: a GUI everywhere (gui.wgsl `gui_light`; fixtures/world-guis.luau "light": a slab
// turned 120 degrees from the sun 0.40 / 0.41, a billboard seen against it 0.42), a part past its graphics quality level's
// radius of the focus (mesh.wgsl `back_sun`; fixtures/quality-levels.luau `backs` under the sun alone: plates turned to
// n·l -0.25, -0.5, -0.75 and -0.95 read 0.664, 0.657, 0.650 and 0.656 of tone-curve input per unit |n·l|; `bounce` without
// GlobalShadows, a wall 0.404 and balls 0.398 of the sun's diffuse light)
const SUN_BACK_LIGHT: f32 = 0.41;

// The share of the sun's diffuse light a face at `n_dot_l` turned away from it takes (SUN_BACK_LIGHT · |n·l|), giving way
// to the sky's diffuse light as EnvironmentDiffuseScale e rises: times 1 - e (fixtures/quality-levels.luau `kinds` at level
// 4 under the sun: the shapes' far sides keep 0.92, 0.56 and none of it at e 0.1, 0.5 and 1 beside e times the sky's
// light; `guiback`: a white frame on a slab's face turned from the sun alike, at levels 4 and 21); 0 facing the sun
fn sun_back_share(n_dot_l: f32) -> f32 {
	return SUN_BACK_LIGHT * (1.0 - saturate(frame.environment.x)) * max(-n_dot_l, 0.0);
}

// what the sky's diffuse light falls to where the grid is closed: a fixed warm grey whatever the sky
// (lg-sky: on a white floor under a 48-stud roof the same for skies dark, white, default, white in
// the Up or the Dn image only and at midnight, half at EnvironmentDiffuseScale 0.5)
const LIGHT_GRID_SKY_CLOSED: vec3<f32> = vec3<f32>(0.104, 0.100, 0.092);
// the same by where a surface faces, +X, -X, +Y, -Y, +Z and -Z, blended by its normal's squares: white walls, floor, ceiling
// and a ball in a closed box read these at noon and at midnight alike, the ball within 0.6 % (rms; studio-automation
// recordings of Studio 0.751, 3d-light/lane-night-faces-closed-*). A joint keeps the one grey above (not measured by face); what a
// surface reflects indoors is mesh.wgsl's `closed_room`
const LIGHT_GRID_SKY_CLOSED_XPOS: vec3<f32> = vec3<f32>(0.0851, 0.0769, 0.0729);
const LIGHT_GRID_SKY_CLOSED_XNEG: vec3<f32> = vec3<f32>(0.0757, 0.0700, 0.0643);
const LIGHT_GRID_SKY_CLOSED_YPOS: vec3<f32> = vec3<f32>(0.1069, 0.1034, 0.0948);
const LIGHT_GRID_SKY_CLOSED_YNEG: vec3<f32> = vec3<f32>(0.0569, 0.0492, 0.0444);
const LIGHT_GRID_SKY_CLOSED_ZPOS: vec3<f32> = vec3<f32>(0.0845, 0.0759, 0.0720);
const LIGHT_GRID_SKY_CLOSED_ZNEG: vec3<f32> = vec3<f32>(0.1114, 0.1068, 0.0973);

fn light_grid_sky_closed(n: vec3<f32>) -> vec3<f32> {
	let n2 = n * n;
	let x = select(LIGHT_GRID_SKY_CLOSED_XNEG, LIGHT_GRID_SKY_CLOSED_XPOS, n.x > 0.0);
	let y = select(LIGHT_GRID_SKY_CLOSED_YNEG, LIGHT_GRID_SKY_CLOSED_YPOS, n.y > 0.0);
	let z = select(LIGHT_GRID_SKY_CLOSED_ZNEG, LIGHT_GRID_SKY_CLOSED_ZPOS, n.z > 0.0);
	return (n2.x * x + n2.y * y + n2.z * z) / max(n2.x + n2.y + n2.z, 1e-8);
}

// The sky's light on a surface facing `n` where the grid sees `open` of it, `seen` in the open: towards the closed grid's grey
// linearly in the grid's visibility (lg-edge: Studio's light across a roof's edge is grey + (sky - grey) v, rms 0.002-0.005)
fn light_grid_sky_light(n: vec3<f32>, seen: vec3<f32>, open: f32) -> vec3<f32> {
	return mix(light_grid_sky_closed(n), seen, open);
}
// how far along the normal a surface reads the grid (lg-height, lg-walls: 6 studs)
const LIGHT_GRID_OFFSET: f32 = 6.0;

// A Roblox client keeps the sky's grid in a box of 8 x 4 x 8 chunks near the camera (render::light_box, which the grid's
// texture is cut to), read 504 studs either side of its middle along X and Z and 126 along Y. Past it a surface reads the open sky.
fn light_grid_kept(point: vec3<f32>) -> bool {
	return all(point >= frame.light_box_low.xyz) && all(point < frame.light_box_high.xyz);
}

// the light grid at a surface: trilinear between voxel centres, 6 studs along the normal; 1 without
// a grid and past the client's box. Returns (sky_open, open_share) so the box
// test runs once per shaded pixel for both sky visibility and flat_ambient_light.
fn light_grid_sky(position: vec3<f32>, normal: vec3<f32>) -> vec2<f32> {
	if (frame.light_grid.w < 0.5 && frame.light_grid_scale.w == 1.0) {
		return vec2<f32>(1.0, 1.0);
	}
	let point = position + normal * LIGHT_GRID_OFFSET;
	if (!light_grid_kept(point)) {
		return vec2<f32>(1.0, 1.0);
	}
	var sky_open = 1.0;
	if (frame.light_grid.w >= 0.5) {
		let uvw = (point - frame.light_grid.xyz) * frame.light_grid_scale.xyz;
		sky_open = textureSampleLevel(light_grid, linear_sampler, uvw, 0.0).r;
	}
	return vec2<f32>(sky_open, frame.light_grid_scale.w);
}

// Ambient and OutdoorAmbient where the grid sees `sky.x` of the sky: OutdoorAmbient over Ambient by as much as the grid
// lets through, A + v max(O - A, 0) per channel (fixtures/light-grid.luau "edge": a floor across a roof's edge under
// Ambient 100 or 60 with OutdoorAmbient 178 reads that within 0.003 of its open radiance at every point, the largest of the
// two terms up to 0.18 under it; where the grid is open or closed alike), OutdoorAmbient at the open grid's share
// (`sky.y`: frame.light_grid_scale.w, 0.986 with GlobalShadows on, within the client's box and 1 past it;
// "region": a plate's top 0.985 of itself within it, 1.0 past it)
fn flat_ambient_light(sky: vec2<f32>) -> vec3<f32> {
	// (A + v max(O - A, 0) as max(A, O v + A (1 - v)): with Ambient black, or the grid open or closed, max(A, O v) to the bit)
	return max(frame.ambient.rgb, frame.outdoor_ambient.rgb * (sky.x * sky.y) + frame.ambient.rgb * (1.0 - sky.x));
}

// A Roblox client has the grid's sun round the camera and round Camera.Focus alike: a floor in a block's shade 40 studs under
// the camera stays in it, 14.25 of 255, with the focus 1,000 studs on (automation/rules/quality voxel-*), and panels 600
// studs off with the focus on them take it too (the scene board's coplanar gap-*-d600). Here that is chunks of 128 x 64 x
// 128 studs, the four along each axis from two below the chunk of either; their size, and whether there is an end to it at all,
// is not recorded yet. Past them it takes the sun unshadowed.
const LIGHT_GRID_SUN_CHUNK: vec3<f32> = vec3<f32>(128.0, 64.0, 128.0);

// Whether `point` lies in the chunks round `middle`
fn sun_chunks_hold(point: vec3<f32>, middle: vec3<f32>) -> bool {
	let chunk = floor(middle / LIGHT_GRID_SUN_CHUNK);
	return all(point >= (chunk - 2.0) * LIGHT_GRID_SUN_CHUNK) && all(point < (chunk + 2.0) * LIGHT_GRID_SUN_CHUNK);
}

// the sun's light through the grid (frame.light_grid.w 2; render::lightgrid propagate_sun), trilinear between voxel
// centres 6 studs along the normal, as the sky's (fixtures/quality-levels.luau `sunfield`: a block one layer tall on a
// floor leaves the floor open, thin plates on it their own tops lit, a block two layers tall shades the floor beside
// it; faces turned from the sun read 6 studs out, the bounce walls' backs 35 / 65 / 103 of 255 1 / 4 / 7 studs up),
// within the client's chunks round the camera and the view's focus (LIGHT_GRID_SUN_CHUNK); 1 without a grid or its sun channel and
// past those chunks
fn light_grid_sun(position: vec3<f32>, normal: vec3<f32>) -> f32 {
	if (frame.light_grid.w < 1.5) {
		return 1.0;
	}
	let point = position + normal * LIGHT_GRID_OFFSET;
	if (!(sun_chunks_hold(point, frame.camera_position.xyz) || sun_chunks_hold(point, frame.quality_focus.xyz)) || (frame.light_box_low.w > 0.5 && !light_grid_kept(point))) {
		return 1.0;
	}
	let uvw = (point - frame.light_grid.xyz) * frame.light_grid_scale.xyz;
	return textureSampleLevel(light_grid, linear_sampler, uvw, 0.0).g;
}

// what of the sun reaches a surface: the shadow maps within the view's graphics quality's reach of the camera,
// the grid's voxel sun past it, the one fading into the other between frame.shadow.x and frame.shadow.z studs
// from the camera (crate::quality::SunReach; both 0 at a level without the maps: the voxels everywhere). The
// client's rails 6 studs up cast their strips to 587.5 studs at level 21 and none past, fading out over the last
// ~14 studs below 19; past them its floors take the voxel sun at every level (notes/render.md "Graphics quality
// levels")
fn sun_shade(position: vec3<f32>, normal: vec3<f32>) -> f32 {
	let from_camera = camera_distance(frame, position);
	if (from_camera <= frame.shadow.x) {
		return shadow_factor(position, normal);
	}
	let voxels = light_grid_sun(position, normal);
	if (from_camera >= frame.shadow.z) {
		return voxels;
	}
	return mix(shadow_factor(position, normal), voxels, (from_camera - frame.shadow.x) / (frame.shadow.z - frame.shadow.x));
}
