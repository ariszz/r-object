//! What the crate `draw` has of `render::detail`, which itself is in `render`



#[doc(hidden)]
pub struct DetailMaps {
	#[doc(hidden)]
	pub texture: wgpu::Texture,
	pub view: wgpu::TextureView,
}
