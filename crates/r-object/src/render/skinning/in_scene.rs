//! What the crate `scene` has of `render::skinning`, which itself is in `effects`

use glam::Affine3A;
use glam::Mat3A;
use glam::Vec3;
use glam::Vec3A;

/// A mesh bone's bind CFrame (mesh space): columns right, up, back (notes/mesh.md "Bones").
#[doc(hidden)]
pub fn bind_cframe(bone: &r_object_mesh::Bone) -> Affine3A {
	let r = bone.rotation;
	let matrix = Mat3A::from_cols(Vec3A::new(r[0][0], r[1][0], r[2][0]), Vec3A::new(r[0][1], r[1][1], r[2][1]), Vec3A::new(r[0][2], r[1][2], r[2][2]));
	Affine3A::from_mat3_translation(matrix.into(), Vec3::from(bone.position))
}
