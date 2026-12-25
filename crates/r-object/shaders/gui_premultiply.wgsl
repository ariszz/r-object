// The GUIs an in-process r-interface drew, as its frame target holds them (premultiplied RGBA8), made what r-object's GUI textures
// hold, bit for bit as the CPU makes them of r-interface's pixels read back (render::guis `gui_textures_on_gpu`): r-interface's readback
// divides each value by its alpha, rounded and at most 255, keeping it where alpha is 0 (its gpu.rs
// `unpremultiply_table`), and gui_files::gui_image multiplies it by its alpha again, rounded.
struct Cell {
	origin: vec2<i32>,
	_pad: vec2<i32>,
}

@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var<uniform> cell: Cell;

@fragment
fn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
	let texel = vec4<u32>(floor(textureLoad(atlas, vec2<i32>(pos.xy) + cell.origin, 0) * 255.0 + 0.5));
	let alpha = texel.a;
	if alpha == 0u {
		return vec4<f32>(0.0);
	}
	let straight = min((texel.rgb * 255u + vec3<u32>(alpha / 2u)) / alpha, vec3<u32>(255u));
	let premultiplied = (straight * alpha + vec3<u32>(127u)) / 255u;
	return vec4<f32>(vec3<f32>(premultiplied), f32(alpha)) / 255.0;
}
