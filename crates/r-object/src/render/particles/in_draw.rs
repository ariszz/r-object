//! What the crate `draw` has of `render::particles`, which itself is in `effects`

use bytemuck::Pod;
use bytemuck::Zeroable;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct ParticleVertex {
	pub position: [f32; 3],
	/// This corner's texture coordinates in the current flipbook frame (xy) and the next (zw).
	pub uv: [f32; 4],
	/// sRGB Color and opacity (1 - Transparency).
	pub color: [f32; 4],
	/// The depth over which the particle fades in front of what is behind it (studs: soft particles).
	pub soft_depth: f32,
	/// x emission (Brightness · PARTICLE_RADIANCE), y LightInfluence, z LightEmission, w the blend
	/// towards the next flipbook frame.
	pub params: [f32; 4],
	/// x the most light emitted per channel (the emitter's cap), y the share by which the texel's colour
	/// is mixed towards white (Fire's sparks), z and w the width and threshold of the texel alpha that
	/// shows (z 0: the alpha as is).
	pub extra: [f32; 4],
	/// The emitter's ZOffset: how far towards the camera, along its axis, the shader moves this
	/// corner's depth (`vs_particle`), the corner staying where it is on screen.
	pub z_offset: f32,
}

impl ParticleVertex {
	const ATTRIBUTES: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4, 2 => Float32x4, 3 => Float32, 4 => Float32x4, 5 => Float32x4, 6 => Float32];

	#[doc(hidden)]
	pub fn layout() -> wgpu::VertexBufferLayout<'static> {
		wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<ParticleVertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &Self::ATTRIBUTES }
	}
}
