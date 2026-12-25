// Local lights per pixel, shared by the part and GUI passes (notes/render.md "Local lights"): how far a light
// reaches, its cone and its shadow, the view's light clusters, and what one light brings to a
// surface point before the surface's own shading (mesh.wgsl `direct_light`, gui.wgsl's Lambert). Needs the frame,
// `lights` and shadow.wgsl declared.

// local lights with Shadows: the view-projections of six depth faces each (+X, -X, +Y, -Y, +Z, -Z)
@group(0) @binding(14) var<storage, read> light_shadow_matrices: array<mat4x4<f32>>;
// the view's lights by cluster (render::light_clusters): a bit per light, frame.light_clusters.w u32s a
// cluster
@group(0) @binding(20) var<storage, read> light_clusters: array<u32>;
// their warped moments (E[w], E[w²], E[v], E[v²]), a layer a face (point_light_shadow)
@group(0) @binding(22) var light_point_moments: texture_2d_array<f32>;

// Local lights (notes/render.md "Local lights"). No inverse square: full strength out to 0.71 ·
// Range, then (1 - smoothstep(0.71 R, R, d)) / (1 + ((d - 0.71 R) / 10.5)²), steeper the longer the
// Range (light-range: Range 4-120 within 0.005 of the plateau).
const LIGHT_FADE_START: f32 = 0.71;
const LIGHT_FADE_LENGTH: f32 = 10.5;

fn light_fade(distance: f32, range: f32) -> f32 {
	let start = LIGHT_FADE_START * range;
	let beyond = max(distance - start, 0.0) / LIGHT_FADE_LENGTH;
	return (1.0 - smoothstep(start, range, distance)) / (1.0 + beyond * beyond);
}

// The narrowest cone of both lights is 0.81 degrees to a side. At Angle 0 a SurfaceLight reaches just past the edges
// of its face (0.01 to 0.04 studs at 6.5 studs, 3d-light/lane-light-sources-mixed, 2026-12-17-231730-cc3054). At 0.81
// degrees the rms there was 0.5 of 255, at 0.75 it was 2.2 and at 0.85 it was 1.2. A SpotLight five studs up lights
// the floor 0.059 studs off axis but not 0.073 (scene board lights/spot-angle-0, Studio 0.751, both takes).
const LIGHT_NARROWEST: f32 = 0.9999;

// SpotLight and SurfaceLight cones: t², t = (cos θ - cos(Angle / 2)) / (1 - cos(Angle / 2)) (light-spot)
fn light_cone(cos_angle: f32, cos_half: f32) -> f32 {
	let edge = min(cos_half, LIGHT_NARROWEST);
	let t = saturate((cos_angle - edge) / (1.0 - edge));
	return t * t;
}

// A SurfaceLight shines from just behind its face. On the scene board's floor, the falloff beyond the edge of a 0.3-stud
// face 4.85 studs up fits a depth of 4.86 (lights/surface-angle-90, Studio 0.751); the same inset fits a 3-stud plate 2.8
// studs up, its lit rim and a side 0.5 studs ahead of its face (lights/surface-face-Top, -Bottom, -Right).
const SURFACE_LIGHT_INSET: f32 = 0.01;

// The share of a shadowed light reaching `world_position`: a warped variance shadow map's (point_light_shadow), its face the one
// aimed down the light (a SpotLight's or SurfaceLight's of Angle up to 120, render::light_data) or the one of six by the major axis
// from the light. A SurfaceLight's is drawn and read from light.shadow.z behind its face.
fn light_shadow(light: Light, world_position: vec3<f32>) -> f32 {
	let from_light = world_position - (light.position.xyz - light.direction.xyz * light.shadow.z);
	if (light.extra.z > 0.0) {
		let ahead = dot(from_light, light.direction.xyz);
		if (ahead <= 1e-3) {
			return 1.0;
		}
		return point_light_shadow(light, world_position, ahead, 0u);
	}
	let a = abs(from_light);
	var face = 4u + select(1u, 0u, from_light.z > 0.0);
	if (a.x >= a.y && a.x >= a.z) {
		face = select(1u, 0u, from_light.x > 0.0);
	} else if (a.y >= a.z) {
		face = 2u + select(1u, 0u, from_light.y > 0.0);
	}
	return point_light_shadow(light, world_position, max(a.x, max(a.y, a.z)), face);
}

// A light's shadow (a Roblox client, 0.748, quality 21, fixtures/local-lights.luau "extent" and
// "parts", notes/render.md "Local lights"; a SurfaceLight's: render::shadow_width): a variance shadow map of the
// negatively warped depth, w = -e^(-c d), d the planar depth along the face's axis over the light's Range, from -1 at the light to 1 (the longest Range of the
// shadowed lights at its very position, render::shared_graze_ranges; a SurfaceLight's from its point behind the face; what the
// map leaves empty reads 1), its moments blurred as the sun's are, as wide as the light's kind has it (render::shadow_width, shadow_blur.wgsl
// `fs_point_shadow_rows`), read bilinearly:
// whole where their mean lies at or past the point's own w, else Chebyshev's bound σ² / (σ² + (w - μ)²) less
// POINT_SHADOW_BLEED of light bleeding. Across a knife edge (a board's shadow on a floor) that is the blur's
// share of the lit floor less the bleeding, from 0 a little inside the edge's shadow to a tail out over the lit
// side. The bleeding, the least variance (POINT_SHADOW_FLOOR), the blur and the map's texels are measured together from
// boards' shadows on a wall (studio-automation, Studio 0.751; 3d-light/lane-point-shadow-edges, lane-point-shadow-texels-* and
// lane-spot-shadow-texels-*, render::POINT_SHADOW_ACROSS): the light's share along 700 edges comes out within 0.006 rms.
// The same darkens a floor the light grazes: across the blur the floor's warped depth curves below its mean,
// the more the more grazing and the shorter the Range, in squares round the light (by the face's planar depth,
// alike along the diagonals), and only where the floor goes on in the map: near where it ends (a floor 80 across
// under a Range 120 light, a strip 10 studs wide) or after a gap the blur spans, it keeps its light, and what lies
// beyond adds nothing. Where the blur holds two casters one behind the other (a pillar before a wall), w alone gives the
// floor behind both light: the near one's w is so far from the rest that the variance covers the point. The same bound
// over v = e^(c d), which the far caster rules, does not, and the point takes the lesser of the two, as exponential
// variance shadow maps do (Lauritzen and McCool, "Layered Variance Shadow Maps", 2008; the sun's do here: shadow_blur.wgsl).
// Behind one caster both give the lit share alike, so no edge moves.
// The warp is the sun's (render::SUN_WARP), measured under a PointLight of Range 18 among blocks on a floor, against the same
// lamp with Shadows off (studio-automation, Studio 0.751; 3d-light/lane-lamp-block-256): over 129,000 points of the floor, the warp,
// the Range's share, a gain and an offset fitted together give 5.52 +- 0.05 over 1.000 +- 0.007 of the Range.
// point_shadow_moments.wgsl and shadow_blur.wgsl warp the map by the same constant.
const POINT_SHADOW_WARP: f32 = 5.54;
const POINT_SHADOW_BLEED: f32 = 0.2;
// The least deviation, in that depth, the sun's (shadow.wgsl SUN_LEAK): measured by the light in the first 0.12 studs behind boards
// 0.02 and 0.05 studs thick under a PointLight of Range 20 (3d-light/lane-lamp-leak2), 0.0074 and 0.0077. Behind them the light is gone
const POINT_SHADOW_FLOOR: f32 = 0.0075;

fn point_light_shadow(light: Light, world_position: vec3<f32>, planar: f32, face: u32) -> f32 {
	let clip = light_shadow_matrices[u32(light.shadow.x) + face] * vec4<f32>(world_position, 1.0);
	let ndc = clip.xy / clip.w;
	let z = min(planar / max(light.extra.y, 1e-3), 1.0);
	let depth = 2.0 * z - 1.0;
	// (the moments' texels are the depth map's, `shadow.w` a side)
	let size = vec2<f32>(textureDimensions(light_point_moments).xy);
	let at = vec2<f32>(ndc.x, -ndc.y) * 0.5 * light.shadow.w + 0.5 * size - 0.5;
	let first = floor(at);
	let last = size - 1.0;
	let layer = i32(light.extra.w) + i32(face);
	let m00 = textureLoad(light_point_moments, vec2<i32>(clamp(first, vec2<f32>(0.0), last)), layer, 0);
	let m10 = textureLoad(light_point_moments, vec2<i32>(clamp(first + vec2<f32>(1.0, 0.0), vec2<f32>(0.0), last)), layer, 0);
	let m01 = textureLoad(light_point_moments, vec2<i32>(clamp(first + vec2<f32>(0.0, 1.0), vec2<f32>(0.0), last)), layer, 0);
	let m11 = textureLoad(light_point_moments, vec2<i32>(clamp(first + vec2<f32>(1.0, 1.0), vec2<f32>(0.0), last)), layer, 0);
	let moments = filtered_moments(m00, m10, m01, m11, at - first);
	let t = -exp(-POINT_SHADOW_WARP * depth);
	let v = exp(POINT_SHADOW_WARP * depth);
	let p = min(point_shadow_bound(t, moments.xy, POINT_SHADOW_WARP * -t * POINT_SHADOW_FLOOR), point_shadow_bound(v, moments.zw, POINT_SHADOW_WARP * v * POINT_SHADOW_FLOOR));
	return saturate((p - POINT_SHADOW_BLEED) / (1.0 - POINT_SHADOW_BLEED));
}

// The share of the light a point at warped depth `t` keeps under moments (mean, mean of squares): all at or before the mean,
// past it Chebyshev's bound, the deviation no smaller than `least`
fn point_shadow_bound(t: f32, moments: vec2<f32>, least: f32) -> f32 {
	if (t <= moments.x) {
		return 1.0;
	}
	let variance = max(moments.y - moments.x * moments.x, least * least);
	return variance / (variance + (t - moments.x) * (t - moments.x));
}

// render::light_clusters' depth slices (SLICES, FIRST_DEPTH 1 stud)
const LIGHT_CLUSTER_SLICES: f32 = 32.0;

// The cluster of the view's pixel `pixel` (in the target's pixels) at `world_position`: its tile, and
// its slice by the logarithm of its view depth, as render::light_clusters finds it (that marks a light
// one cluster further each way, for the rounding)
fn light_cluster(world_position: vec3<f32>, pixel: vec2<f32>) -> u32 {
	let grid = frame.light_clusters;
	let depth = dot(world_position - frame.camera_position.xyz, frame.light_cluster_view.xyz);
	let slice = u32(clamp(floor(log(max(depth, 1e-6)) * frame.light_cluster_view.w), 0.0, LIGHT_CLUSTER_SLICES - 1.0));
	let tile = vec2<u32>(min(floor(pixel / grid.x), grid.yz - 1.0));
	return (slice * u32(grid.z) + tile.y) * u32(grid.y) + tile.x;
}

// Whether every surface takes its local light from the lights' voxels, near and far (LightingStyle
// Soft, a graphics quality level lighting none per pixel; render::lights_from_voxels decides it,
// frame.counts.w bit 1)
fn lights_from_voxels() -> bool {
	return (frame.counts.w & 1u) != 0u;
}

// Whether the view's LightingStyle is Soft (frame.counts.w bit 2): the chunks of voxels behind a SurfaceLight's face hold
// none of it (`voxel_light`)
fn soft_style() -> bool {
	return (frame.counts.w & 2u) != 0u;
}

// How near its face's plane, in studs, a point inside the face takes a SurfaceLight as its own face does
// (`local_light_share`): the face's own pixels, whose positions come back within a few millionths of a stud of it
// (that a face takes its own light so: the scene board's surface-face-* scenes in a 0.751 client, the six faces within 30 of
// 255 everywhere but at the night sky's stars)
const SURFACE_LIGHT_ON_FACE: f32 = 1e-3;

// What one light brings to a surface point before the surface's own shading: `voxels`, what its voxels give the
// far surfaces (the reader scales it, VOXEL_LIGHT_SURFACES); per pixel the direction `l` to it, its colour times its
// strength (`radiance`: fade, cone and shadow; 0 beyond its Range, or where its voxels alone light
// the point) and `wrap`, how far a SurfaceLight's size raises the diffuse n·l. `far`: how far the surface is into the
// voxels' handover, `distant`: into 580-600 studs (`local_light_reach`)
struct LightShare {
	voxels: vec3<f32>,
	l: vec3<f32>,
	radiance: vec3<f32>,
	wrap: f32,
	// the channels this light blacks out at the point (`Light.blackout`): where it reaches a surface facing it
	blackout: vec3<f32>,
	// a SurfaceLight's own face, lit from straight behind
	behind: bool,
}

fn local_light_share(index: u32, world_position: vec3<f32>, geometric_normal: vec3<f32>, far: f32, distant: f32, read_at: vec3<f32>) -> LightShare {
	var share = LightShare(vec3<f32>(0.0), vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0), 0.0, vec3<f32>(0.0), false);
	let light = lights[index];
	if (lights_from_voxels()) {
		// LightingStyle Soft, a level lighting none per pixel: the voxels alone, near and far; a light
		// placed with a playback lights the near surfaces only, as it lights particles near the camera at
		// once (light-latency)
		share.voxels = voxel_light(light, read_at, soft_style()) * select(1.0 - distant, 1.0, light.extra.x > 0.0);
		return share;
	}
	if (far > 0.0) {
		if (light.extra.x > 0.0) {
			share.voxels = voxel_light(light, read_at, soft_style());
		} else if (frame.local_light_far.y > 0.0 && distant < 1.0) {
			// past a lower level's per-pixel reach a placed light's voxels light what is short of 580-600
			// studs (the client's `lightline` at levels 13-18: a script's lamps lit along the whole rail)
			share.voxels = voxel_light(light, read_at, soft_style()) * (1.0 - distant);
		}
	}
	if (far >= 1.0) {
		return share;
	}
	let kind = u32(light.position.w);
	var source = light.position.xyz;
	var straight = false;
	var own_face = false;
	// how far behind its face the light starts, which its Range leaves out
	var inset = vec3<f32>(0.0);
	if (kind == 2u) {
		// a SurfaceLight shines from the point of its face nearest the surface (light-surface)
		let offset = world_position - light.position.xyz;
		let across = vec2<f32>(dot(offset, light.right.xyz), dot(offset, light.up.xyz));
		source += light.right.xyz * clamp(across.x, -light.right.w, light.right.w);
		source += light.up.xyz * clamp(across.y, -light.up.w, light.up.w);
		// from just behind the face, so the face takes its own light, as in a Roblox client (0.747, the scene board's
		// lights/surface-face-*: a grey plate's face 226 to 231 of 255 under its own light of Brightness 3), whatever the Angle and
		// Shadows, and so do the first 0.01 studs of the sides round it. The light comes straight from behind there, for its highlight
		// (mesh.wgsl `behind_lobe`) and for what its diffuse part loses to Fresnel (notes/render.md "Local lights")
		inset = light.direction.xyz * SURFACE_LIGHT_INSET;
		source -= inset;
		let ahead = dot(offset, light.direction.xyz) + SURFACE_LIGHT_INSET;
		if (ahead <= 0.0) {
			return share;
		}
		own_face = ahead <= SURFACE_LIGHT_INSET + SURFACE_LIGHT_ON_FACE && abs(across.x) <= light.right.w + SURFACE_LIGHT_ON_FACE && abs(across.y) <= light.up.w + SURFACE_LIGHT_ON_FACE;
		straight = abs(across.x) <= light.right.w && abs(across.y) <= light.up.w;
	}
	let to_light = source - world_position;
	let distance = length(to_light);
	let reached = length(to_light + inset);
	let range = light.color.w;
	if (reached >= range || distance < 1e-4) {
		return share;
	}
	let l = to_light / distance;
	var strength = light_fade(reached, range);
	// Straight ahead of the face the cone is whole at any Angle, 0 included (light-angle-small).
	if (kind != 0u && !straight && !own_face) {
		strength *= light_cone(dot(-l, light.direction.xyz), light.direction.w);
	}
	// (a shadow, cast from behind the face, never reaches the face itself)
	if (light.shadow.x >= 0.0 && strength > 0.0 && !own_face) {
		strength *= light_shadow(light, world_position);
	}
	// a SurfaceLight's diffuse n·l (to the nearest point) is raised by the face's size over the
	// distance, at most 1: r / d, r half the square root of its area (light-surface, -floor,
	// -rect: per case r 1.02-1.07 times that for faces of 1, 6 and 12 studs, 2.50-2.53 for 12 x 2
	// faces whichever way round, against 2.45; walls parallel to large faces show no n·l, small
	// ones far away nearly all of it, a floor at right angles reads n·l times the face centre's
	// height over the nearest edge's, and Angle 180 falls off beyond 55 degrees)
	var wrap = 0.0;
	if (kind == 2u) {
		wrap = sqrt(light.right.w * light.up.w) / distance;
	}
	// a channel of its Color it cannot light with is black, with a hard edge, wherever the light adds any: where its fade, cone
	// and shadow leave some of it and the surface takes it, a SurfaceLight's as far round as its size lights (render::light_void)
	if (strength > 0.0 && dot(geometric_normal, l) + wrap > 0.0) {
		share.blackout = light.blackout.xyz;
	}
	share.l = l;
	share.behind = own_face;
	share.radiance = light.color.xyz * strength;
	share.wrap = wrap;
	return share;
}

// How far a surface point is into the local lights' handover to their voxels: x `far`, from 580 to 600 studs from
// the camera (a graphics quality level lighting them per pixel nearer: its own, render::local_light_far), y
// `distant`, from 580 to 600 studs, past which a light placed with a playback lights nothing (light-latency)
fn local_light_reach(world_position: vec3<f32>) -> vec2<f32> {
	let distant = saturate((camera_distance(frame, world_position) - LOCAL_LIGHT_FAR_START) / (LOCAL_LIGHT_FAR_END - LOCAL_LIGHT_FAR_START));
	var far = distant;
	if (frame.local_light_far.y > 0.0) {
		// a graphics quality level lighting them per pixel nearer (render::local_light_far)
		far = saturate((camera_distance(frame, world_position) - frame.local_light_far.x) / (frame.local_light_far.y - frame.local_light_far.x));
	}
	return vec2<f32>(far, distant);
}
