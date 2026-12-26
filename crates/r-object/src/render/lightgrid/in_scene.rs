//! What the crate `scene` has of `render::lightgrid`, which itself is in `light`

use super::*;

/// How a part fills voxels.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub enum Fill {
	/// Horizontal coverage of the part's box inside the voxel's layer.
	Box,
	/// A ball, cylinder or wedge by how near a voxel lies to it ([`Filler::shape_share`]).
	Shape(Shape),
	/// A MeshPart's or union's collision shape: each convex piece by its box ([`Hull`]).
	Hulls,
}

#[derive(Clone, Copy)]
#[doc(hidden)]
pub enum Shape {
	Ball,
	/// A SpecialMesh sphere: the ellipsoid in the part's box.
	Ellipsoid,
	Cylinder,
	Wedge,
	CornerWedge,
	/// A CylinderMesh or SpecialMesh head: the cylinder standing along Y, round at the smaller of X and Z.
	Upright,
}

#[doc(hidden)]
pub fn is_filler(part: &Part) -> bool {
	fill(part).is_some()
}

/// Whether `part` contributes to [`LocalFillers`] (local lights' voxel field).
#[doc(hidden)]
pub fn is_local_filler(part: &Part) -> bool {
	part.cast_shadow
		&& part.transparency < 1.0
		&& part.cframe.is_finite()
		&& part.size.is_finite()
		&& !matches!(&part.geometry, Geometry::Special { scale, offset, .. } if !scale.is_finite() || !offset.is_finite())
		&& !(matches!(part.geometry, Geometry::MeshPart { .. }) && part.collision.as_ref().is_some_and(|collision| collision.box_fidelity))
}

#[doc(hidden)]
pub fn fill(part: &Part) -> Option<Fill> {
	if !part.cast_shadow || part.transparency >= 1.0 {
		return None;
	}
	// A part whose CFrame or size is not a number (a script's look-at along nothing leaves one) fills nothing: its box
	// would make the grid's bounds NaN.
	if !part.cframe.is_finite() || !part.size.is_finite() {
		return None;
	}
	// (a block turned 45 degrees by its horizontal coverage; a head MeshPart 24 x 4 x 24 from a file with neither a collision
	// shape nor a CollisionFidelity not at all, nor do a character's MeshParts darken a character, too small: ao-model)
	match &part.geometry {
		// lg-shapes: a 24 x 4 x 24 block drawn as the head FileMesh leaves the floor open
		Geometry::Special { mesh_type: mesh_type::FILE_MESH, .. } => None,
		// (a type that draws nothing fills nothing)
		geometry if mesh_type::draws_nothing(geometry) => None,
		// (a SpecialMesh fills the mesh's box, the part's size times Scale moved by Offset: those must be numbers too)
		Geometry::Special { scale, offset, .. } if !scale.is_finite() || !offset.is_finite() => None,
		// the light-grid fixture's "shapes" in the engine (0.747): a Wedge, Cylinder and Head SpecialMesh as the shape they
		// draw, a Brick by its mesh's box (Scale 0.5 leaves the floor under a 24-stud part nearly open), Torso and the other
		// types as their box; spheres, cylinders, heads and wedges as the Parts of those shapes (ro-issues-1223/shapes2 mesh-shapes)
		Geometry::Special { mesh_type: mesh_type::SPHERE, .. } => Some(Fill::Shape(Shape::Ellipsoid)),
		Geometry::Special { mesh_type: mesh_type::WEDGE, .. } => Some(Fill::Shape(Shape::Wedge)),
		Geometry::Special { mesh_type: mesh_type::CYLINDER, .. } => Some(Fill::Shape(Shape::Cylinder)),
		// a CylinderMesh stands along Y (board meshes/cylindermesh); as the Part Cylinder, not measured on its own
		Geometry::Special { mesh_type: mesh_type::CYLINDER_MESH | mesh_type::HEAD, .. } => Some(Fill::Shape(Shape::Upright)),
		Geometry::Block | Geometry::Truss { .. } | Geometry::Special { .. } => Some(Fill::Box),
		Geometry::Ball => Some(Fill::Shape(Shape::Ball)),
		Geometry::Cylinder => Some(Fill::Shape(Shape::Cylinder)),
		Geometry::Wedge => Some(Fill::Shape(Shape::Wedge)),
		Geometry::CornerWedge => Some(Fill::Shape(Shape::CornerWedge)),
		// (a NegateOperation cuts, it is not solid)
		Geometry::MeshPart { .. } | Geometry::Union { .. } if part.class != "NegateOperation" => part.collision.as_ref().filter(|collision| collision.is_solid()).map(|_| Fill::Hulls),
		Geometry::MeshPart { .. } | Geometry::Union { .. } | Geometry::Collision { .. } | Geometry::Cone => None,
	}
}
