	pub const HEAD: u32 = 0;
	pub const TORSO: u32 = 1;
	pub const WEDGE: u32 = 2;
	pub const SPHERE: u32 = 3;
	pub const CYLINDER: u32 = 4;
	pub const FILE_MESH: u32 = 5;
	pub const BRICK: u32 = 6;
	pub const PRISM: u32 = 7;
	pub const PYRAMID: u32 = 8;
	pub const PARALLEL_RAMP: u32 = 9;
	pub const RIGHT_ANGLE_RAMP: u32 = 10;
	pub const CORNER_WEDGE: u32 = 11;
	/// Not an `Enum.MeshType`: a CylinderMesh, the cylinder of the mesh's box standing along its Y, round at the
	/// smaller of its X and Z, where MeshType Cylinder lies along X (board meshes/cylindermesh: a Roblox client
	/// draws a 2-stud part at Scale (1, 1.5, 1) as a cylinder 3 tall and 2 across)
	pub const CYLINDER_MESH: u32 = 0x100;
	/// Not an `Enum.MeshType`: a BlockMesh, drawn as a SpecialMesh of MeshType Brick is, but without the part's surface types
	/// (studs), which a Brick SpecialMesh shows (automation/3d-surface/audit-special-mesh/2026-12-18-182125-c03890: on Plastic
	/// parts with studs on top, the Brick's top has them, the BlockMesh's none)
	pub const BLOCK_MESH: u32 = 0x101;
	/// Not an `Enum.MeshType` either: a SpecialMesh whose file stores a value the enum has no item for, drawn as its
	/// mesh's box
	pub const UNKNOWN: u32 = u32::MAX;

	/// Whether a SpecialMesh's type draws nothing at all: Prism, Pyramid, ParallelRamp and RightAngleRamp, which the docs list as
	/// deprecated (reference/engine/enums/MeshType), show no mesh and cast no shadow in Studio, where CornerWedge, deprecated too,
	/// still draws its corner wedge (automation/3d-surface/audit-special-mesh/2026-12-18-182125-c03890: grey Plastic parts of
	/// 4 studs; the floor and the shadows of the row behind show where each would stand).
	pub fn draws_nothing(geometry: &crate::scene::Geometry) -> bool {
		matches!(geometry, crate::scene::Geometry::Special { mesh_type: PRISM | PYRAMID | PARALLEL_RAMP | RIGHT_ANGLE_RAMP, .. })
	}
