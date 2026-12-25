//! Vertex data: the GPU vertex layout, Roblox's primitive part shapes in unit space, and the
//! conversion of decoded mesh assets.
//!
//! Primitive vertices carry material texture coordinates: `uv` spans each flat face from its
//! top-left corner as seen from outside (0..1 along the face's [`MATERIAL_FACES`] edges) and
//! `color.a` names the face, so the shader can turn them into studs for any part size
//! (notes/materials.md "Mapping").

use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct Vertex {
	pub position: [f32; 3],
	pub normal: [f32; 3],
	pub uv: [f32; 2],
	/// xyz tangent, w handedness
	pub tangent: [f32; 4],
	pub color: [u8; 4],
}

impl Vertex {
	pub const ATTRIBUTES: [wgpu::VertexAttribute; 5] =
		wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Float32x4, 4 => Unorm8x4];

	pub fn layout() -> wgpu::VertexBufferLayout<'static> {
		wgpu::VertexBufferLayout {
			array_stride: std::mem::size_of::<Vertex>() as u64,
			step_mode: wgpu::VertexStepMode::Vertex,
			attributes: &Self::ATTRIBUTES,
		}
	}

	/// A posed skinned mesh's bind pose (`GpuMesh::bind`), its position and normal beside the posed
	/// vertex (mesh.wgsl `vs_decal_bind`).
	pub const BIND_ATTRIBUTES: [wgpu::VertexAttribute; 2] = wgpu::vertex_attr_array![5 => Float32x3, 6 => Float32x3];

	pub fn bind_layout() -> wgpu::VertexBufferLayout<'static> {
		wgpu::VertexBufferLayout {
			array_stride: std::mem::size_of::<Vertex>() as u64,
			step_mode: wgpu::VertexStepMode::Vertex,
			attributes: &Self::BIND_ATTRIBUTES,
		}
	}
}

/// CPU-side geometry before upload.
#[derive(Clone, Debug, Default)]
pub struct CpuMesh {
	pub vertices: Vec<Vertex>,
	pub indices: Vec<u32>,
	/// Index ranges per level of detail (`lods[0]` highest); one range for primitives.
	pub lods: Vec<std::ops::Range<u32>>,
	/// Bounds of the vertices the highest LOD uses.
	pub bounds: (Vec3, Vec3),
	/// The file's count of high-quality levels (its header's; 0 where the format has none): the levels
	/// RenderFidelity Automatic takes (crate::lod)
	pub high_quality: u8,
}

impl CpuMesh {
	fn finish(mut self) -> Self {
		if self.lods.is_empty() {
			self.lods.push(0..self.indices.len() as u32);
		}
		self.bounds = bounds_of(&self.vertices, &self.indices[self.lods[0].start as usize..self.lods[0].end as usize]);
		self
	}
}

fn bounds_of(vertices: &[Vertex], indices: &[u32]) -> (Vec3, Vec3) {
	let mut min = Vec3::splat(f32::INFINITY);
	let mut max = Vec3::splat(f32::NEG_INFINITY);
	for &index in indices {
		if let Some(vertex) = vertices.get(index as usize) {
			let position = Vec3::from(vertex.position);
			min = min.min(position);
			max = max.max(position);
		}
	}
	if min.x > max.x {
		return (Vec3::ZERO, Vec3::ZERO);
	}
	(min, max)
}

/// Meshes with more triangles than this (all their levels together) are not searched for a hollow ([`CpuMesh::hollow`])
/// or split into shadow clusters ([`CpuMesh::shadow_clusters`])
const HOLLOW_MOST_TRIANGLES: usize = 65_536;
/// Meshes with fewer triangles than this keep their single box rather than spatial clusters.
const SHADOW_CLUSTER_MIN_TRIANGLES: usize = 25;
/// Stop splitting a shadow cluster once it holds at most this many triangles.
const SHADOW_CLUSTER_LEAF_TRIANGLES: usize = 4;
/// Maximum split depth for [`CpuMesh::shadow_clusters`] (at most 2^6 = 64 leaf boxes).
const SHADOW_CLUSTER_MAX_DEPTH: u8 = 6;

impl CpuMesh {
	/// A view and its full-detail sun caster share one clip box on the GPU. Keep the finest
	/// level's placement box intact and widen the clip box only if another level needs it.
	pub(super) fn lod_bounds(&self) -> Option<(Vec3, Vec3)> {
		if self.lods.len() < 2 {
			return None;
		}
		let mut bounds = self.bounds;
		for range in self.lods.iter().skip(1).filter(|range| !range.is_empty()) {
			let (low, high) = bounds_of(&self.vertices, &self.indices[range.start as usize..range.end as usize]);
			bounds = (bounds.0.min(low), bounds.1.max(high));
		}
		(bounds != self.bounds).then_some(bounds)
	}

	/// The largest ball about the middle of its box that none of its triangles (of any level) enters: that middle and
	/// the ball's radius, in mesh space. The radius is 0 where a triangle passes within a fiftieth of the box's half
	/// diagonal of the middle (no room worth keeping), where the mesh has more than [`HOLLOW_MOST_TRIANGLES`] triangles,
	/// and where a corner is not a number or not a vertex. A local light whose shadow faces reach no farther than the
	/// ball draws none of the mesh there (render::kept_shadows).
	pub fn hollow(&self) -> (Vec3, f32) {
		let middle = (self.bounds.0 + self.bounds.1) * 0.5;
		let least = ((self.bounds.1 - self.bounds.0) * 0.5).length() as f64 * 0.02;
		if self.indices.len() / 3 > HOLLOW_MOST_TRIANGLES || !middle.is_finite() || !least.is_finite() {
			return (middle, 0.0);
		}
		let from = middle.as_dvec3();
		let mut nearest = f64::INFINITY;
		for triangle in self.indices.chunks_exact(3) {
			let mut corners = [glam::DVec3::ZERO; 3];
			for (corner, &index) in corners.iter_mut().zip(triangle) {
				match self.vertices.get(index as usize).map(|vertex| Vec3::from(vertex.position)) {
					Some(position) if position.is_finite() => *corner = position.as_dvec3(),
					_ => return (middle, 0.0),
				}
			}
			nearest = nearest.min(triangle_distance(from, corners));
			if nearest.is_nan() || nearest <= least {
				return (middle, 0.0);
			}
		}
		let radius = nearest as f32;
		(middle, if radius.is_finite() { radius } else { 0.0 })
	}

	/// Spatial leaf boxes (mesh space) whose union encloses every triangle across all levels of detail.
	/// Empty for tiny meshes, meshes over [`HOLLOW_MOST_TRIANGLES`] triangles, or meshes with invalid/non-finite
	/// vertices. Used by kept local-light shadows to skip distant clusters and bound large casters tightly.
	pub fn shadow_clusters(&self) -> std::sync::Arc<[(Vec3, Vec3)]> {
		let triangles = self.indices.len() / 3;
		if !(SHADOW_CLUSTER_MIN_TRIANGLES..=HOLLOW_MOST_TRIANGLES).contains(&triangles) || !self.bounds.0.is_finite() || !self.bounds.1.is_finite() {
			return std::sync::Arc::from([]);
		}
		let mut boxes: Vec<TriBox> = Vec::with_capacity(triangles);
		for triangle in self.indices.chunks_exact(3) {
			let mut low = Vec3::splat(f32::INFINITY);
			let mut high = Vec3::splat(f32::NEG_INFINITY);
			for &index in triangle {
				let Some(vertex) = self.vertices.get(index as usize) else {
					return std::sync::Arc::from([]);
				};
				let position = Vec3::from(vertex.position);
				if !position.is_finite() {
					return std::sync::Arc::from([]);
				}
				low = low.min(position);
				high = high.max(position);
			}
			boxes.push(TriBox { low, high, mid: (low + high) * 0.5 });
		}
		let mut out = Vec::with_capacity(1 << SHADOW_CLUSTER_MAX_DEPTH);
		split_shadow_clusters(&mut boxes, SHADOW_CLUSTER_MAX_DEPTH, &mut out);
		if out.len() <= 1 {
			return std::sync::Arc::from([]);
		}
		std::sync::Arc::from(out)
	}
}

#[derive(Clone, Copy)]
struct TriBox {
	low: Vec3,
	high: Vec3,
	mid: Vec3,
}

fn split_shadow_clusters(tris: &mut [TriBox], depth: u8, out: &mut Vec<(Vec3, Vec3)>) {
	let mut low = Vec3::splat(f32::INFINITY);
	let mut high = Vec3::splat(f32::NEG_INFINITY);
	let mut mid_low = Vec3::splat(f32::INFINITY);
	let mut mid_high = Vec3::splat(f32::NEG_INFINITY);
	for tri in tris.iter() {
		low = low.min(tri.low);
		high = high.max(tri.high);
		mid_low = mid_low.min(tri.mid);
		mid_high = mid_high.max(tri.mid);
	}
	let span = mid_high - mid_low;
	if depth == 0 || tris.len() <= SHADOW_CLUSTER_LEAF_TRIANGLES || span.max_element() <= 0.0 {
		out.push((low, high));
		return;
	}
	const BINS: usize = 8;
	let box_area = |lo: Vec3, hi: Vec3| -> f32 {
		let d = (hi - lo).max(Vec3::ZERO);
		d.x * d.y + d.y * d.z + d.z * d.x
	};
	let mut best_cost = f32::INFINITY;
	let mut best_axis = 0usize;
	let mut best_split = 0usize;
	for axis in 0..3 {
		if span[axis] <= 0.0 {
			continue;
		}
		let inv_span = BINS as f32 / span[axis];
		let origin = mid_low[axis];
		let mut counts = [0u32; BINS];
		let mut b_low = [Vec3::splat(f32::INFINITY); BINS];
		let mut b_high = [Vec3::splat(f32::NEG_INFINITY); BINS];
		for tri in tris.iter() {
			let bin = (((tri.mid[axis] - origin) * inv_span) as usize).min(BINS - 1);
			counts[bin] += 1;
			b_low[bin] = b_low[bin].min(tri.low);
			b_high[bin] = b_high[bin].max(tri.high);
		}
		let mut left_area = [0.0f32; BINS - 1];
		let mut left_count = [0u32; BINS - 1];
		let (mut acc_lo, mut acc_hi, mut acc_n) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY), 0u32);
		for i in 0..BINS - 1 {
			if counts[i] > 0 {
				acc_lo = acc_lo.min(b_low[i]);
				acc_hi = acc_hi.max(b_high[i]);
				acc_n += counts[i];
			}
			left_count[i] = acc_n;
			left_area[i] = if acc_n > 0 { box_area(acc_lo, acc_hi) } else { 0.0 };
		}
		let (mut acc_lo, mut acc_hi, mut acc_n) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY), 0u32);
		for i in (1..BINS).rev() {
			if counts[i] > 0 {
				acc_lo = acc_lo.min(b_low[i]);
				acc_hi = acc_hi.max(b_high[i]);
				acc_n += counts[i];
			}
			let ln = left_count[i - 1];
			if ln > 0 && acc_n > 0 {
				let cost = ln as f32 * left_area[i - 1] + acc_n as f32 * box_area(acc_lo, acc_hi);
				if cost < best_cost {
					best_cost = cost;
					best_axis = axis;
					best_split = i - 1;
				}
			}
		}
	}
	let split_at = if best_cost.is_finite() {
		let inv_span = BINS as f32 / span[best_axis];
		let origin = mid_low[best_axis];
		let mut left = 0usize;
		let mut right = tris.len();
		while left < right {
			let bin = (((tris[left].mid[best_axis] - origin) * inv_span) as usize).min(BINS - 1);
			if bin <= best_split {
				left += 1;
			} else {
				right -= 1;
				tris.swap(left, right);
			}
		}
		left
	} else {
		let axis = if span.x >= span.y && span.x >= span.z {
			0
		} else if span.y >= span.z {
			1
		} else {
			2
		};
		let half = tris.len() / 2;
		tris.select_nth_unstable_by(half, |a, b| a.mid[axis].total_cmp(&b.mid[axis]));
		half
	};
	if split_at == 0 || split_at == tris.len() {
		out.push((low, high));
		return;
	}
	let (left, right) = tris.split_at_mut(split_at);
	split_shadow_clusters(left, depth - 1, out);
	split_shadow_clusters(right, depth - 1, out);
}

/// The distance from `point` to the nearest point of the triangle `a b c`: to its plane where `point` lies over its
/// inside, else to its nearest edge (a triangle with no area is its edges).
fn triangle_distance(point: glam::DVec3, [a, b, c]: [glam::DVec3; 3]) -> f64 {
	let segment = |from: glam::DVec3, to: glam::DVec3| {
		let along = to - from;
		let length = along.length_squared();
		let t = if length > 0.0 { ((point - from).dot(along) / length).clamp(0.0, 1.0) } else { 0.0 };
		point.distance(from + along * t)
	};
	let normal = (b - a).cross(c - a);
	let area = normal.length_squared();
	if area > 0.0 && [(a, b), (b, c), (c, a)].into_iter().all(|(from, to)| (to - from).cross(point - from).dot(normal) >= 0.0) {
		return (point - a).dot(normal).abs() / area.sqrt();
	}
	segment(a, b).min(segment(b, c)).min(segment(c, a))
}

struct Builder {
	mesh: CpuMesh,
	/// A point strictly inside the (convex) shape; faces are turned away from it.
	interior: Vec3,
}

impl Builder {
	fn new() -> Self {
		Self { mesh: CpuMesh::default(), interior: Vec3::ZERO }
	}

	fn with_interior(interior: Vec3) -> Self {
		Self { mesh: CpuMesh::default(), interior }
	}

	fn vertex(&mut self, position: Vec3, normal: Vec3, uv: Vec2) -> u32 {
		self.mesh.vertices.push(Vertex {
			position: position.into(),
			normal: normal.normalize_or_zero().into(),
			uv: uv.into(),
			tangent: [0.0; 4],
			color: [255; 4],
		});
		self.mesh.vertices.len() as u32 - 1
	}

	fn triangle(&mut self, a: u32, b: u32, c: u32) {
		self.mesh.indices.extend_from_slice(&[a, b, c]);
	}

	/// A flat quad of a convex shape: corners top-left, bottom-left,
	/// bottom-right, top-right (uv (0,0), (0,1), (1,1), (1,0)). Faces are turned outwards.
	fn quad(&mut self, a: Vec3, b: Vec3, c: Vec3, d: Vec3) {
		let mut normal = (b - a).cross(c - a).normalize_or_zero();
		let outward = normal.dot((a + b + c + d) * 0.25 - self.interior) >= 0.0;
		if !outward {
			normal = -normal;
		}
		let ia = self.vertex(a, normal, Vec2::new(0.0, 0.0));
		let ib = self.vertex(b, normal, Vec2::new(0.0, 1.0));
		let ic = self.vertex(c, normal, Vec2::new(1.0, 1.0));
		let id = self.vertex(d, normal, Vec2::new(1.0, 0.0));
		if outward {
			self.triangle(ia, ib, ic);
			self.triangle(ia, ic, id);
		} else {
			self.triangle(ia, ic, ib);
			self.triangle(ia, id, ic);
		}
	}

	/// A flat triangle of a convex shape, turned outwards.
	fn flat_triangle(&mut self, a: Vec3, b: Vec3, c: Vec3) {
		let mut normal = (b - a).cross(c - a).normalize_or_zero();
		let outward = normal.dot((a + b + c) / 3.0 - self.interior) >= 0.0;
		if !outward {
			normal = -normal;
		}
		let ia = self.vertex(a, normal, Vec2::new(0.0, 0.0));
		let ib = self.vertex(b, normal, Vec2::new(0.0, 1.0));
		let ic = self.vertex(c, normal, Vec2::new(1.0, 1.0));
		if outward {
			self.triangle(ia, ib, ic);
		} else {
			self.triangle(ia, ic, ib);
		}
	}

	/// Material coordinates for the flat face made of the vertices from `first` on.
	fn material_face(&mut self, first: usize, code: u8) {
		let positions: Vec<Vec3> = self.mesh.vertices[first..].iter().map(|vertex| Vec3::from(vertex.position)).collect();
		material_face(&mut self.mesh.vertices[first..], &positions, code);
	}

	fn finish(mut self) -> CpuMesh {
		generate_tangents(&mut self.mesh.vertices, &self.mesh.indices);
		self.mesh.finish()
	}

	/// [`Self::finish`] with the normals as a client stores them ([`stored_normal`]).
	fn finish_round(mut self) -> CpuMesh {
		for vertex in &mut self.mesh.vertices {
			vertex.normal = stored_normal(vertex.normal);
		}
		self.finish()
	}
}

/// Material texture faces of the primitives: the unit-space edges along which u and v grow across
/// the whole face (u to the right, v down, as seen from outside; up is world +Y projected onto the
/// face, +Z on the top face and -Z on the bottom). Indexed by the code in a vertex's `color.a`;
/// mirrored by `MATERIAL_FACE_U` / `MATERIAL_FACE_V` in shaders/common.wgsl.
pub const MATERIAL_FACES: [[[f32; 3]; 2]; 9] = [
	// box faces in Enum.NormalId order: Right, Top, Back, Left, Bottom, Front
	[[0.0, 0.0, -1.0], [0.0, -1.0, 0.0]],
	[[-1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
	[[1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
	[[0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
	[[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
	[[-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
	// the wedge's slope (facing up and to the front)
	[[-1.0, 0.0, 0.0], [0.0, -1.0, -1.0]],
	// the corner wedge's slopes: facing up and back, facing up and left
	[[1.0, 0.0, 0.0], [0.0, -1.0, 1.0]],
	[[0.0, 0.0, 1.0], [-1.0, -1.0, 0.0]],
];

/// Gives the vertices `from..` (one flat face) material coordinates on face `code`: 0..1 along the
/// face's edges from its top-left corner, measured on `positions` (the vertices' own positions, or
/// the pre-push box positions of a cylinder's side).
fn material_face(vertices: &mut [Vertex], positions: &[Vec3], code: u8) {
	let [u, v] = MATERIAL_FACES[code as usize].map(Vec3::from);
	let (u_axis, v_axis) = (u.normalize(), v.normalize());
	let u_min = positions.iter().map(|p| p.dot(u_axis)).fold(f32::INFINITY, f32::min);
	let v_min = positions.iter().map(|p| p.dot(v_axis)).fold(f32::INFINITY, f32::min);
	for (vertex, position) in vertices.iter_mut().zip(positions) {
		vertex.uv = [(position.dot(u_axis) - u_min) / u.length(), (position.dot(v_axis) - v_min) / v.length()];
		vertex.color[3] = code;
	}
}

/// The eight corners of the unit box, `corner(x, y, z)` with each sign ±1.
fn corner(x: f32, y: f32, z: f32) -> Vec3 {
	Vec3::new(x, y, z) * 0.5
}

/// Per `Enum.NormalId` (Right, Top, Back, Left, Bottom, Front): the face normal, and the right and
/// down directions (as seen from outside) along which the box's and the Ball's face grids are laid
/// out. A decal's +u (right) and +v (down), the decal shader's `FACE_RIGHT` / `FACE_DOWN`
/// (shaders/common.wgsl), are these on the four sides and turned half round on Top and Bottom, where
/// a client puts a Decal's or Texture's top towards +Z and its right towards -X on Top, +X on Bottom
/// (fixtures/decal-faces.luau); the grids keep this order, so the shapes' triangles stay as they were.
pub const FACE_BASIS: [[[f32; 3]; 3]; 6] = [
	[[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, -1.0, 0.0]],
	[[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
	[[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
	[[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]],
	[[0.0, -1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
	[[0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
];

/// A unit cube centred on the origin (Part / Block), with material coordinates per face.
pub fn block() -> CpuMesh {
	let mut builder = Builder::new();
	for (code, [normal, right, down]) in FACE_BASIS.into_iter().enumerate() {
		let (normal, right, down) = (Vec3::from(normal), Vec3::from(right), Vec3::from(down));
		let first = builder.mesh.vertices.len();
		builder.quad(
			(normal - right - down) * 0.5,
			(normal - right + down) * 0.5,
			(normal + right + down) * 0.5,
			(normal + right - down) * 0.5,
		);
		builder.material_face(first, code as u8);
	}
	builder.finish()
}

/// A unit wedge: full bottom and back faces, the slope rising from the bottom-front edge to the
/// top-back edge (WedgePart, Part with Shape = Wedge).
pub fn wedge() -> CpuMesh {
	// the slope plane (y = z) passes through the origin; this point is below it
	let mut builder = Builder::with_interior(Vec3::new(0.0, -0.25, 0.25));
	let bfl = corner(-1.0, -1.0, -1.0);
	let bfr = corner(1.0, -1.0, -1.0);
	let bbl = corner(-1.0, -1.0, 1.0);
	let bbr = corner(1.0, -1.0, 1.0);
	let tbl = corner(-1.0, 1.0, 1.0);
	let tbr = corner(1.0, 1.0, 1.0);
	let faces: [(u8, &[Vec3]); 5] = [
		// bottom, back, slope, right and left sides
		(4, &[bbl, bfl, bfr, bbr]),
		(2, &[tbr, bbr, bbl, tbl]),
		(6, &[tbl, bfl, bfr, tbr]),
		(0, &[tbr, bfr, bbr]),
		(3, &[tbl, bbl, bfl]),
	];
	for (code, corners) in faces {
		let first = builder.mesh.vertices.len();
		match corners {
			[a, b, c, d] => builder.quad(*a, *b, *c, *d),
			[a, b, c] => builder.flat_triangle(*a, *b, *c),
			_ => unreachable!(),
		}
		builder.material_face(first, code);
	}
	builder.finish()
}

/// A unit corner wedge: a square bottom and the apex above the front-right corner.
pub fn corner_wedge() -> CpuMesh {
	// the centroid of the five vertices
	let mut builder = Builder::with_interior(Vec3::new(0.1, -0.3, -0.1));
	let bfl = corner(-1.0, -1.0, -1.0);
	let bfr = corner(1.0, -1.0, -1.0);
	let bbl = corner(-1.0, -1.0, 1.0);
	let bbr = corner(1.0, -1.0, 1.0);
	let apex = corner(1.0, 1.0, -1.0);
	let first = builder.mesh.vertices.len();
	builder.quad(bbl, bfl, bfr, bbr);
	builder.material_face(first, 4);
	// right (+X) and front (-Z) vertical triangles, then the two slopes (up-back, up-left)
	for (code, [a, b, c]) in [(0, [apex, bfr, bbr]), (5, [apex, bfl, bfr]), (7, [apex, bbr, bbl]), (8, [apex, bbl, bfl])] {
		let first = builder.mesh.vertices.len();
		builder.flat_triangle(a, b, c);
		builder.material_face(first, code);
	}
	builder.finish()
}

/// SpecialMesh MeshType Prism: a triangle standing on its base, its ridge along Z.
pub fn prism() -> CpuMesh {
	let mut builder = Builder::with_interior(Vec3::new(0.0, -0.2, 0.0));
	let at = corner;
	let (front, back) = ([at(-1.0, -1.0, -1.0), at(1.0, -1.0, -1.0), at(0.0, 1.0, -1.0)], [at(-1.0, -1.0, 1.0), at(1.0, -1.0, 1.0), at(0.0, 1.0, 1.0)]);
	for [a, b, c] in [front, back] {
		builder.flat_triangle(a, b, c);
	}
	for (a, b) in [(0, 1), (1, 2), (2, 0)] {
		builder.quad(front[a], front[b], back[b], back[a]);
	}
	builder.finish()
}

/// SpecialMesh MeshType Pyramid: a square base with its point above the middle.
pub fn pyramid() -> CpuMesh {
	let mut builder = Builder::with_interior(Vec3::new(0.0, -0.25, 0.0));
	let point = Vec3::new(0.0, 0.5, 0.0);
	let base = [corner(-1.0, -1.0, -1.0), corner(1.0, -1.0, -1.0), corner(1.0, -1.0, 1.0), corner(-1.0, -1.0, 1.0)];
	builder.quad(base[0], base[1], base[2], base[3]);
	for side in 0..4 {
		builder.flat_triangle(base[side], base[(side + 1) % 4], point);
	}
	builder.finish()
}

/// SpecialMesh MeshType ParallelRamp: a block whose front and back lean the same way, its top half a depth behind its bottom.
pub fn parallel_ramp() -> CpuMesh {
	let mut builder = Builder::new();
	let at = |x: f32, y: f32, z: f32| corner(x, y, z);
	let (bottom, top) = ([at(-1.0, -1.0, -1.0), at(1.0, -1.0, -1.0), at(1.0, -1.0, 0.0), at(-1.0, -1.0, 0.0)], [at(-1.0, 1.0, 0.0), at(1.0, 1.0, 0.0), at(1.0, 1.0, 1.0), at(-1.0, 1.0, 1.0)]);
	builder.quad(bottom[0], bottom[1], bottom[2], bottom[3]);
	builder.quad(top[0], top[1], top[2], top[3]);
	for side in 0..4 {
		let next = (side + 1) % 4;
		builder.quad(bottom[side], bottom[next], top[next], top[side]);
	}
	builder.finish()
}

/// Roblox's Ball: a cube whose faces are `subdivisions` x `subdivisions` grids, every vertex pushed
/// onto the unit-diameter sphere (Studio's silhouettes have their corners at the directions of
/// (3, k), k = -3..3: 6 subdivisions; notes/render.md "Part geometry"). The material's coordinates
/// are the cube face's before the push, even over each flat triangle.
pub fn sphere(subdivisions: u32) -> CpuMesh {
	let mut builder = Builder::new();
	let n = subdivisions;
	for (code, [normal, right, down]) in FACE_BASIS.into_iter().enumerate() {
		let (normal, right, down) = (Vec3::from(normal), Vec3::from(right), Vec3::from(down));
		let first = builder.mesh.vertices.len() as u32;
		let mut cube = Vec::new();
		for j in 0..=n {
			for i in 0..=n {
				let u = i as f32 / n as f32;
				let v = j as f32 / n as f32;
				let point = normal + right * (u * 2.0 - 1.0) + down * (v * 2.0 - 1.0);
				let direction = point.normalize();
				builder.vertex(direction * 0.5, direction, Vec2::new(u, v));
				cube.push(point * 0.5);
			}
		}
		material_face(&mut builder.mesh.vertices[first as usize..], &cube, code as u8);
		let stride = n + 1;
		for j in 0..n {
			for i in 0..n {
				let a = first + j * stride + i;
				// top-left, bottom-left, bottom-right / top-left, bottom-right, top-right (outward, as the box)
				builder.triangle(a, a + stride, a + stride + 1);
				builder.triangle(a, a + stride + 1, a + 1);
			}
		}
	}
	builder.finish_round()
}

/// The ring of Roblox's cylinders: a square with `per_side` segments per side, pushed onto the
/// unit circle (24 points for 6; the same corner directions as the Ball's silhouette).
fn circle_ring(per_side: u32) -> Vec<Vec2> {
	let mut ring = Vec::new();
	let corners = [Vec2::new(1.0, -1.0), Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0), Vec2::new(-1.0, -1.0)];
	for side in 0..4 {
		let (from, to) = (corners[side], corners[(side + 1) % 4]);
		for step in 0..per_side {
			ring.push(from.lerp(to, step as f32 / per_side as f32).normalize());
		}
	}
	ring
}

/// How far in from a TrussPart's faces its beams reach, and how wide its diagonals are, in studs, each 2-stud segment's own
/// (the scene board's trusses in a 0.751 client: their edges a mean 0.02 to 0.04 pixels from r-object's over 3,600 to 13,500
/// edge pixels a scene, a block's 0.01)
const TRUSS_BEAM: f32 = 0.25;
/// Where a truss's diagonal lies in depth, from the middle of the truss (the face at 1): half a beam deep, in the middle
/// of the beams' depth (a client, 0.747: a 2 x 8 x 2 truss from two angles and the board's `shapes` trusses against
/// r-object's frames for diagonals 0.1-0.25 deep at 0.85-0.9: pixels past the client's floor 0.105 / 0.096 flush and
/// a beam deep, 0.055 / 0.038 so, the next best 0.051 / 0.035 at 0.15 deep; the board's truss 0.068 -> 0.047)
const TRUSS_DIAGONAL: (f32, f32) = (1.0 - TRUSS_BEAM * 0.25, 1.0 - TRUSS_BEAM * 0.75);

/// A TrussPart's lattice, in the unit box of its drawn size (`scene::truss_box`: 2 x 2 across, `segments` times 2
/// along `axis`, 0 X, 1 Y, 2 Z): each 2-stud segment a cube frame of [`TRUSS_BEAM`]-square beams flush with its faces,
/// the frames of neighbouring segments side by side, and, with two segments or more, diagonals as wide, half as deep
/// and set in ([`TRUSS_DIAGONAL`]) across the faces' openings, corner to corner, as `style` lays them (`Enum.Style`):
/// - AlternatingSupports (0): every face, the same seen from outside each: from its top left to its bottom right in
///   the first segment (from the axis's negative end, up the axis), the other way in the next, and so on;
/// - BridgeStyleSupports (1): the two faces across the truss's first cross axis (X for a Y truss), from bottom left to
///   top right in the first half and the other way in the second, the middle segment of an odd count with the second
///   half, the two faces' diagonals over each other seen along that axis;
/// - NoSupports (2): none.
///
/// A single segment has no diagonals in any style (a client, 0.747: ten trusses 0.5 to 7 studs long, and the board's
/// `shapes` trusses). Material coordinates are the box's, each face by its normal's main axis, so a material lies on
/// the beams as on the part's box.
pub fn truss(segments: u32, axis: usize, style: u32) -> CpuMesh {
	let segments = segments.max(1);
	let half = segments as f32;
	// the truss's own frame: `up` along it, `across` and `side` round it, right-handed (across x up = side)
	let (across, up, side) = match axis {
		0 => (Vec3::Z, Vec3::X, Vec3::Y),
		2 => (Vec3::X, Vec3::Z, Vec3::NEG_Y),
		_ => (Vec3::X, Vec3::Y, Vec3::Z),
	};
	let world = |p: Vec3| across * p.x + up * p.y + side * p.z;
	let size = world(Vec3::new(2.0, 2.0 * half, 2.0)).abs();
	let mut builder = Builder::new();
	let boxed = |builder: &mut Builder, min: Vec3, max: Vec3| {
		let (a, b) = (world(min), world(max));
		let (min, max) = (a.min(b) / size, a.max(b) / size);
		let (centre, extent) = ((min + max) * 0.5, (max - min) * 0.5);
		builder.interior = centre;
		for (code, [normal, right, down]) in FACE_BASIS.into_iter().enumerate() {
			let (normal, right, down) = (Vec3::from(normal), Vec3::from(right), Vec3::from(down));
			let at = |r: f32, d: f32| centre + (normal + right * r + down * d) * extent;
			let first = builder.mesh.vertices.len();
			builder.quad(at(-1.0, -1.0), at(-1.0, 1.0), at(1.0, 1.0), at(1.0, -1.0));
			box_coordinates(&mut builder.mesh.vertices[first..], code as u8);
		}
	};
	let (inner, beam) = (1.0 - TRUSS_BEAM, TRUSS_BEAM);
	for segment in 0..segments {
		let y0 = segment as f32 * 2.0 - half;
		// four posts, then the rings at each end between them
		for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
			boxed(&mut builder, Vec3::new(x, y0, z), Vec3::new(x * inner, y0 + 2.0, z * inner));
		}
		for y in [y0, y0 + 2.0 - beam] {
			for (min, max) in [
				(Vec3::new(-inner, y, -1.0), Vec3::new(inner, y + beam, -inner)),
				(Vec3::new(-inner, y, inner), Vec3::new(inner, y + beam, 1.0)),
				(Vec3::new(-1.0, y, -inner), Vec3::new(-inner, y + beam, inner)),
				(Vec3::new(inner, y, -inner), Vec3::new(1.0, y + beam, inner)),
			] {
				boxed(&mut builder, min, max);
			}
		}
		if segments < 2 {
			continue;
		}
		// whether a face (by its outward normal in the truss's frame) takes a diagonal, and whether it falls from
		// top left to bottom right seen from outside
		let falling = |normal: Vec3| match style {
			0 => Some(segment % 2 == 0),
			1 if normal.x != 0.0 => Some((2 * segment + 1 >= segments) == (normal.x > 0.0)),
			_ => None,
		};
		for normal in [Vec3::X, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Z] {
			let Some(falls) = falling(normal) else {
				continue;
			};
			// seen from outside with the axis up, right is up x normal
			let right = Vec3::Y.cross(normal);
			let (bottom, top) = (y0 + beam, y0 + 2.0 - beam);
			let (from, to) = if falls { (Vec2::new(-inner, top), Vec2::new(inner, bottom)) } else { (Vec2::new(-inner, bottom), Vec2::new(inner, top)) };
			let place = |p: Vec2, depth: f32| world(right * p.x + Vec3::Y * p.y + normal * depth) / size;
			diagonal(&mut builder, &place, from, to, (bottom, top));
		}
	}
	builder.finish()
}

/// One of a truss's diagonals ([`truss`]): a [`TRUSS_BEAM`]-wide band along the line `from` -> `to` (across the face,
/// up the axis) cut to the face's opening (`1 - TRUSS_BEAM` either side of the middle across, `span` up), at
/// [`TRUSS_DIAGONAL`]'s depth; `place` puts a point of the face at a depth (1 the face) in the unit box.
fn diagonal(builder: &mut Builder, place: &impl Fn(Vec2, f32) -> Vec3, from: Vec2, to: Vec2, span: (f32, f32)) {
	let inner = 1.0 - TRUSS_BEAM;
	let along = (to - from).normalize();
	let across = Vec2::new(-along.y, along.x) * (TRUSS_BEAM * 0.5);
	// the band, long enough to cross the opening, then cut to it
	let mut polygon = vec![from - along * 4.0 - across, to + along * 4.0 - across, to + along * 4.0 + across, from - along * 4.0 + across];
	for (axis, bound, keep_below) in [(0, -inner, false), (0, inner, true), (1, span.0, false), (1, span.1, true)] {
		polygon = clip(&polygon, axis, bound, keep_below);
	}
	if polygon.len() < 3 {
		return;
	}
	let centre = polygon.iter().copied().sum::<Vec2>() / polygon.len() as f32;
	let (outer, deep) = TRUSS_DIAGONAL;
	builder.interior = place(centre, (outer + deep) * 0.5);
	let first = builder.mesh.vertices.len();
	for depth in [outer, deep] {
		for index in 1..polygon.len() - 1 {
			builder.flat_triangle(place(polygon[0], depth), place(polygon[index], depth), place(polygon[index + 1], depth));
		}
	}
	// the band's two long sides (its cut ends lie against the frame's beams)
	for index in 0..polygon.len() {
		let (p, q) = (polygon[index], polygon[(index + 1) % polygon.len()]);
		let middle = (p + q) * 0.5;
		if middle.x.abs() < inner - 1e-4 && middle.y > span.0 + 1e-4 && middle.y < span.1 - 1e-4 {
			builder.quad(place(p, outer), place(p, deep), place(q, deep), place(q, outer));
		}
	}
	for vertex in &mut builder.mesh.vertices[first..] {
		let code = box_face(Vec3::from(vertex.normal));
		box_coordinates(std::slice::from_mut(vertex), code);
	}
}

/// The polygon's part on one side of `p[axis] = bound` (below it when `keep_below`).
fn clip(polygon: &[Vec2], axis: usize, bound: f32, keep_below: bool) -> Vec<Vec2> {
	let inside = |p: Vec2| if keep_below { p[axis] <= bound } else { p[axis] >= bound };
	let mut out = Vec::new();
	for index in 0..polygon.len() {
		let (p, q) = (polygon[index], polygon[(index + 1) % polygon.len()]);
		if inside(p) {
			out.push(p);
		}
		if inside(p) != inside(q) {
			out.push(p + (q - p) * ((bound - p[axis]) / (q[axis] - p[axis])));
		}
	}
	out
}

/// The box face (`Enum.NormalId` order) of a direction's main axis, as shaders/mesh.wgsl's `box_face` takes it.
fn box_face(direction: Vec3) -> u8 {
	let a = direction.abs();
	if a.x >= a.y && a.x >= a.z {
		return if direction.x > 0.0 { 0 } else { 3 };
	}
	if a.y >= a.z {
		return if direction.y > 0.0 { 1 } else { 4 };
	}
	if direction.z > 0.0 { 2 } else { 5 }
}

/// Material coordinates of points in the unit box on box face `code`: the face's own (0..1 from its top-left corner),
/// wherever in the box they lie.
fn box_coordinates(vertices: &mut [Vertex], code: u8) {
	let [u, v] = MATERIAL_FACES[code as usize].map(Vec3::from);
	for vertex in vertices {
		let position = Vec3::from(vertex.position);
		vertex.uv = [position.dot(u) + 0.5, position.dot(v) + 0.5];
		vertex.color[3] = code;
	}
}

/// A unit cylinder along X (diameter 1, length 1), as Roblox orients Cylinder parts, with Studio's
/// 24-point ring. Each side of the pushed square keeps its own vertices, whose material coordinates
/// are those of the square (the cylinder's box) before the push (material-mapping: 0.9475 of the
/// box scale across the middle facet, as linear interpolation over the facets gives).
pub fn cylinder(per_side: u32) -> CpuMesh {
	let mut builder = Builder::new();
	let ring = circle_ring(per_side);
	let count = ring.len() as u32;
	let direction = |index: u32| {
		let point = ring[(index % count) as usize];
		Vec3::new(0.0, point.x, point.y)
	};
	// the square sides in ring order: +Y (top), +Z (back), -Y (bottom), -Z (front)
	let corners = [Vec2::new(1.0, -1.0), Vec2::new(1.0, 1.0), Vec2::new(-1.0, 1.0), Vec2::new(-1.0, -1.0)];
	for (side, code) in [(0u32, 1u8), (1, 2), (2, 4), (3, 5)] {
		let first = builder.mesh.vertices.len() as u32;
		let mut square = Vec::new();
		for step in 0..=per_side {
			let index = side * per_side + step;
			let radial = direction(index);
			let flat = corners[side as usize].lerp(corners[((side + 1) % 4) as usize], step as f32 / per_side as f32) * 0.5;
			for x in [-0.5, 0.5] {
				builder.vertex(Vec3::new(x, 0.0, 0.0) + radial * 0.5, radial, Vec2::ZERO);
				square.push(Vec3::new(x, flat.x, flat.y));
			}
		}
		for step in 0..per_side {
			let a = first + step * 2;
			builder.triangle(a, a + 2, a + 1);
			builder.triangle(a + 1, a + 2, a + 3);
		}
		material_face(&mut builder.mesh.vertices[first as usize..], &square, code);
	}
	for side in [-1.0f32, 1.0] {
		let normal = Vec3::new(side, 0.0, 0.0);
		let cap = builder.mesh.vertices.len();
		let center = builder.vertex(normal * 0.5, normal, Vec2::splat(0.5));
		let first = builder.mesh.vertices.len() as u32;
		for index in 0..=count {
			let radial = direction(index);
			builder.vertex(normal * 0.5 + radial * 0.5, normal, Vec2::new(0.5 + radial.z * 0.5, 0.5 - radial.y * 0.5));
		}
		for index in 0..count {
			if side > 0.0 {
				builder.triangle(center, first + index, first + index + 1);
			} else {
				builder.triangle(center, first + index + 1, first + index);
			}
		}
		// flat caps: the box face's coordinates of the actual (disk) positions, from the face's corner
		let code = if side > 0.0 { 0 } else { 3 };
		box_coordinates(&mut builder.mesh.vertices[cap..], code);
	}
	builder.finish_round()
}

/// A unit cylinder along X (diameter 1, length 1) on a regular 24-sided ring with a corner every 15 degrees from +Y,
/// smooth along its side, flat at its ends: the pin and the disc of a Hinge or Motor surface (Renderer::push_joints).
/// A Roblox client lights them by vertex, and where the sun's light turns onto their back between two corners only
/// such a ring's corners give its pixels (fixtures/joint-surfaces.luau "east4": across a pin 0.4 wide the client's
/// 21, 10, 3, 9, 26, 50 of 255 round the turn; these corners lit by vertex 20.5, 9.2, 2.2, 9.7, 27.6, 51.7, the
/// Cylinder part's pushed square 20.2, 8.8, 11.9, 21.1, 32.2, 44.9).
pub fn joint_cylinder() -> CpuMesh {
	const SIDES: u32 = 24;
	let mut builder = Builder::new();
	let radial = |index: u32| {
		let angle = (index % SIDES) as f32 * std::f32::consts::TAU / SIDES as f32;
		Vec3::new(0.0, angle.cos(), angle.sin())
	};
	let first = builder.mesh.vertices.len() as u32;
	for index in 0..=SIDES {
		for x in [-0.5, 0.5] {
			builder.vertex(Vec3::new(x, 0.0, 0.0) + radial(index) * 0.5, radial(index), Vec2::ZERO);
		}
	}
	for index in 0..SIDES {
		let a = first + index * 2;
		builder.triangle(a, a + 2, a + 1);
		builder.triangle(a + 1, a + 2, a + 3);
	}
	for side in [-1.0f32, 1.0] {
		let normal = Vec3::new(side, 0.0, 0.0);
		let center = builder.vertex(normal * 0.5, normal, Vec2::ZERO);
		let ring = builder.mesh.vertices.len() as u32;
		for index in 0..=SIDES {
			builder.vertex(normal * 0.5 + radial(index) * 0.5, normal, Vec2::ZERO);
		}
		for index in 0..SIDES {
			if side > 0.0 {
				builder.triangle(center, ring + index, ring + index + 1);
			} else {
				builder.triangle(center, ring + index + 1, ring + index);
			}
		}
	}
	builder.finish()
}

/// A unit cone (a ConeHandleAdornment's piece): its base the disc of diameter 1 on z = 0.5, its point at (0, 0, -0.5), a
/// regular ring of `sides` corners, smooth along its side and flat on its base.
pub fn cone(sides: u32) -> CpuMesh {
	let mut builder = Builder::new();
	let point = Vec3::new(0.0, 0.0, -0.5);
	let ring = |index: u32| {
		let angle = (index % sides) as f32 * std::f32::consts::TAU / sides as f32;
		Vec3::new(angle.cos() * 0.5, angle.sin() * 0.5, 0.5)
	};
	// the side's normal leans toward the point by the slope (radius 0.5 over height 1)
	let normal = |index: u32| {
		let out = ring(index) - Vec3::new(0.0, 0.0, 0.5);
		(out.normalize() - Vec3::new(0.0, 0.0, 0.5)).normalize()
	};
	for index in 0..sides {
		let (a, b) = (index, index + 1);
		let tip = builder.vertex(point, (normal(a) + normal(b)).normalize(), Vec2::ZERO);
		let ia = builder.vertex(ring(a), normal(a), Vec2::ZERO);
		let ib = builder.vertex(ring(b), normal(b), Vec2::ZERO);
		builder.triangle(tip, ib, ia);
	}
	let centre = builder.vertex(Vec3::new(0.0, 0.0, 0.5), Vec3::Z, Vec2::ZERO);
	let first = builder.mesh.vertices.len() as u32;
	for index in 0..=sides {
		builder.vertex(ring(index), Vec3::Z, Vec2::ZERO);
	}
	for index in 0..sides {
		builder.triangle(centre, first + index, first + index + 1);
	}
	builder.finish()
}

/// Gives vertices without a usable normal the area-weighted normal of their faces.
fn repair_normals(vertices: &mut [Vertex], indices: &[u32]) {
	let broken: Vec<bool> = vertices.iter().map(|vertex| !(Vec3::from(vertex.normal).length_squared() > 1e-8)).collect();
	if !broken.iter().any(|&broken| broken) {
		return;
	}
	let mut sums = vec![Vec3::ZERO; vertices.len()];
	for triangle in indices.chunks_exact(3) {
		let [a, b, c] = [triangle[0] as usize, triangle[1] as usize, triangle[2] as usize];
		if a >= vertices.len() || b >= vertices.len() || c >= vertices.len() {
			continue;
		}
		let normal = (Vec3::from(vertices[b].position) - Vec3::from(vertices[a].position)).cross(Vec3::from(vertices[c].position) - Vec3::from(vertices[a].position));
		for index in [a, b, c] {
			sums[index] += normal;
		}
	}
	for (index, vertex) in vertices.iter_mut().enumerate() {
		if broken[index] {
			vertex.normal = sums[index].normalize_or(Vec3::Y).into();
		}
	}
}

/// Per-vertex tangents from UV derivatives (accumulated per triangle, orthonormalised), in Roblox's
/// convention: the tangent follows +u, and `w · cross(n, t)` points up the image (-dP/dv, as v grows
/// down the image), so normal maps are green-up (notes/mesh.md "Tangents").
pub fn generate_tangents(vertices: &mut [Vertex], indices: &[u32]) {
	let mut tangents = vec![Vec3::ZERO; vertices.len()];
	let mut bitangents = vec![Vec3::ZERO; vertices.len()];
	for triangle in indices.chunks_exact(3) {
		let [a, b, c] = [triangle[0] as usize, triangle[1] as usize, triangle[2] as usize];
		if a >= vertices.len() || b >= vertices.len() || c >= vertices.len() {
			continue;
		}
		let (pa, pb, pc) = (Vec3::from(vertices[a].position), Vec3::from(vertices[b].position), Vec3::from(vertices[c].position));
		let (ua, ub, uc) = (Vec2::from(vertices[a].uv), Vec2::from(vertices[b].uv), Vec2::from(vertices[c].uv));
		let (e1, e2) = (pb - pa, pc - pa);
		let (d1, d2) = (ub - ua, uc - ua);
		let determinant = d1.x * d2.y - d2.x * d1.y;
		if determinant.abs() < 1e-12 {
			continue;
		}
		let r = 1.0 / determinant;
		let tangent = (e1 * d2.y - e2 * d1.y) * r;
		let bitangent = (e2 * d1.x - e1 * d2.x) * r;
		for index in [a, b, c] {
			tangents[index] += tangent;
			bitangents[index] += bitangent;
		}
	}
	for (index, vertex) in vertices.iter_mut().enumerate() {
		let normal = Vec3::from(vertex.normal);
		let mut tangent = tangents[index] - normal * normal.dot(tangents[index]);
		if tangent.length_squared() < 1e-12 {
			tangent = normal.any_orthonormal_vector();
		}
		let tangent = tangent.normalize();
		let sign = if normal.cross(tangent).dot(-bitangents[index]) < 0.0 { -1.0 } else { 1.0 };
		vertex.tangent = [tangent.x, tangent.y, tangent.z, sign];
	}
}

/// A vertex normal as a Roblox client's vertex buffers hold it: signed bytes, 127 to 1, each component to the
/// nearest (0.747: 1,440 quads of one mesh with normals of their own under the sun alone, its scene target's
/// light 0.0006 of the light's cosine off these, 0.0020 off the file's). A Ball's and a Cylinder's go the same way, in the
/// part's own axes: on the scene board (Studio 0.752) the sun's highlight lies off the one exact normals give by 1.06 (a ball)
/// and 0.97 (a turned cylinder) times what this rounding makes of it, and rounded in the world's axes the turned one's doesn't fit.
fn stored_normal(normal: [f32; 3]) -> [f32; 3] {
	normal.map(|component| (component * 127.0).round().clamp(-127.0, 127.0) / 127.0)
}

/// Converts a decoded mesh asset: UVs to a top-left origin (1.x meshes store them bottom-up), zero
/// normals replaced by the adjacent faces' normal, normals as a client stores them, tangents generated when
/// the file's are unusable.
pub fn from_mesh(mesh: &r_object_mesh::Mesh) -> CpuMesh {
	let count = mesh.vertex_count();
	let flip_v = mesh.uv_v_flipped();
	let mut vertices = Vec::with_capacity(count);
	for index in 0..count {
		let mut uv = mesh.uvs.get(index).copied().unwrap_or([0.0, 0.0]);
		if flip_v {
			uv[1] = 1.0 - uv[1];
		}
		vertices.push(Vertex {
			position: mesh.positions[index],
			normal: mesh.normals.get(index).copied().unwrap_or([0.0; 3]),
			uv,
			tangent: mesh.tangents.get(index).copied().unwrap_or([0.0; 4]),
			color: mesh.colors.get(index).copied().unwrap_or([255; 4]),
		});
	}
	let indices: Vec<u32> = mesh.indices.iter().map(|&index| index.min(count.saturating_sub(1) as u32)).collect();
	repair_normals(&mut vertices, &indices);
	for vertex in &mut vertices {
		vertex.normal = stored_normal(vertex.normal);
	}
	if mesh.tangents.len() != count || !r_object_mesh::validate::tangents_usable(mesh) || flip_v {
		generate_tangents(&mut vertices, &indices);
	}
	let lods = if mesh.lods.is_empty() { vec![0..indices.len() as u32] } else { mesh.lods.clone() };
	CpuMesh { vertices, indices, lods, bounds: (Vec3::ZERO, Vec3::ZERO), high_quality: mesh.high_quality_lods }.finish()
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A mesh whose file holds tangents keeps them; zero bytes (head.mesh's) are no tangents, and others are made.
	#[test]
	fn made_tangents_are_not_the_file_s_own() {
		let mut bytes = crate::render::vertex_colour_tests::quad_mesh([255; 4]);
		let vertices = 13 + 12;
		for vertex in 0..4 {
			bytes[vertices + vertex * 40 + 32..vertices + vertex * 40 + 36].copy_from_slice(&[254, 127, 127, 254]);
		}
		let own = from_mesh(&r_object_mesh::decode_mesh(&bytes).expect("a mesh"));
		assert_eq!(own.vertices[0].tangent, [1.0, 0.0, 0.0, 1.0]);
		for vertex in 0..4 {
			bytes[vertices + vertex * 40 + 32..vertices + vertex * 40 + 36].fill(0);
		}
		let made = from_mesh(&r_object_mesh::decode_mesh(&bytes).expect("a mesh"));
		assert!((Vec3::from_slice(&made.vertices[0].tangent[..3]).length() - 1.0).abs() < 1e-4);
	}

	/// Where a ray from `origin` along `direction` first meets the mesh (either side of a triangle), if it does.
	fn first_hit(mesh: &CpuMesh, origin: Vec3, direction: Vec3) -> Option<Vec3> {
		let mut nearest: Option<f32> = None;
		for triangle in mesh.indices.chunks_exact(3) {
			let [a, b, c]: [Vec3; 3] = std::array::from_fn(|corner| Vec3::from(mesh.vertices[triangle[corner] as usize].position));
			let (e1, e2) = (b - a, c - a);
			let p = direction.cross(e2);
			let det = e1.dot(p);
			if det.abs() < 1e-9 {
				continue;
			}
			let s = origin - a;
			let u = s.dot(p) / det;
			let q = s.cross(e1);
			let v = direction.dot(q) / det;
			let t = e2.dot(q) / det;
			if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0 && nearest.is_none_or(|n| t < n) {
				nearest = Some(t);
			}
		}
		nearest.map(|t| origin + direction * t)
	}

	/// A TrussPart's lattice ([`truss`]) stays in its unit box, has no diagonals in a single segment, and lays them as a
	/// client does: AlternatingSupports on all four faces, the near face's falling from top left in the first segment
	/// and rising in the next (seen through the opening, the far face's crosses it); BridgeStyleSupports on the faces
	/// across X only; NoSupports none. A 2 x 8 x 2 truss along Y, rays along -Z and -X in studs.
	#[test]
	fn a_truss_lays_its_diagonals_as_a_client_does() {
		let size = Vec3::new(2.0, 8.0, 2.0);
		let hit = |mesh: &CpuMesh, at: Vec3, direction: Vec3| first_hit(mesh, at / size, direction).map(|point| point * size);
		let along_z = |x: f32, y: f32| (Vec3::new(x, y, 2.0), Vec3::NEG_Z);
		let along_x = |z: f32, y: f32| (Vec3::new(2.0, y, z), Vec3::NEG_X);
		for (style, triangles) in [(0, 4 * (144 + 4 * 12)), (1, 4 * (144 + 2 * 12)), (2, 4 * 144)] {
			let mesh = truss(4, 1, style);
			assert_eq!(mesh.indices.len() / 3, triangles, "style {style}");
			assert!(mesh.vertices.iter().all(|vertex| Vec3::from(vertex.position).abs().max_element() <= 0.5 + 1e-6), "style {style}");
			for segment in 0..4 {
				let middle = segment as f32 * 2.0 - 3.0;
				let (at, direction) = along_z(0.0, middle);
				assert_eq!(hit(&mesh, at, direction).is_some(), style == 0, "style {style}, segment {segment} along Z");
				let (at, direction) = along_x(0.0, middle);
				assert_eq!(hit(&mesh, at, direction).is_some(), style != 2, "style {style}, segment {segment} along X");
			}
		}
		// AlternatingSupports: near the top left of each opening the near face's diagonal in even segments, the far
		// face's in odd ones (diagonals half a beam deep in the middle of the beams' depth, TRUSS_DIAGONAL)
		let alternating = truss(4, 1, 0);
		for segment in 0..4 {
			let top = segment as f32 * 2.0 - 4.0 + 1.75;
			let (at, direction) = along_z(-0.55, top - 0.2);
			let point = hit(&alternating, at, direction).expect("a diagonal near the top left");
			let expected = if segment % 2 == 0 { TRUSS_DIAGONAL.0 } else { -TRUSS_DIAGONAL.1 };
			assert!((point.z - expected).abs() < 1e-4, "segment {segment}: {point:?}");
		}
		// BridgeStyleSupports with an odd count: the middle segment's diagonals run as the second half's (the sim's
		// audit-part-shapes 2 x 6 x 2 truss, automation/3d-surface/audit-part-shapes/2026-12-18-182439-d35bd4: the -X face's
		// diagonal meets the front post at the 4-stud ring as at the 6-stud one, a stub r-object lacked there). Seen along
		// -X from outside +X, near the top of each opening on the +Z side: the near face's diagonal in the middle and last
		// segments, nothing in the first (its diagonals pass there near the bottom)
		let odd = truss(3, 1, 1);
		let size3 = Vec3::new(2.0, 6.0, 2.0);
		for segment in 0..3 {
			let top = segment as f32 * 2.0 - 3.0 + 1.75;
			let point = first_hit(&odd, Vec3::new(2.0, top - 0.2, 0.55) / size3, Vec3::NEG_X).map(|point| point * size3);
			if segment == 0 {
				assert!(point.is_none(), "segment 0: {point:?}");
			} else {
				let point = point.expect("the near face's diagonal near the top");
				assert!((point.x - TRUSS_DIAGONAL.0).abs() < 1e-4, "segment {segment}: {point:?}");
			}
		}
		// a single segment: the frame alone
		let cube = truss(1, 1, 0);
		assert_eq!(cube.indices.len() / 3, 144);
		assert!(first_hit(&cube, Vec3::new(0.0, 0.0, 1.0), Vec3::NEG_Z).is_none());
		// along X and Z the same lattice, turned onto the axis
		let along = truss(3, 0, 0);
		assert!(along.vertices.iter().all(|vertex| Vec3::from(vertex.position).abs().max_element() <= 0.5 + 1e-6));
		assert!(first_hit(&along, Vec3::new(0.0, 0.0, 1.0), Vec3::NEG_Z).is_some() && first_hit(&along, Vec3::new(0.0, 1.0, 0.0), Vec3::NEG_Y).is_some());
		assert!(first_hit(&along, Vec3::new(1.0, 0.0, 0.0), Vec3::NEG_X).is_none(), "nothing across a truss's end");
	}

	/// A mesh's hollow ([`CpuMesh::hollow`]) is the distance from its box's middle to its nearest triangle: no point of
	/// a grid over each triangle (16 steps along two edges) lies nearer, and one lies within an eighth of the longest
	/// edge of it. A box's is half its side and a ball's a little under its radius; a triangle through the middle
	/// leaves none.
	#[test]
	fn a_mesh_s_hollow_is_its_nearest_triangle() {
		for (name, mesh) in [("block", block()), ("ball", sphere(8)), ("cylinder", cylinder(6))] {
			let (middle, radius) = mesh.hollow();
			let (mut nearest, mut longest) = (f32::INFINITY, 0.0f32);
			for triangle in mesh.indices.chunks_exact(3) {
				let [a, b, c]: [Vec3; 3] = std::array::from_fn(|corner| Vec3::from(mesh.vertices[triangle[corner] as usize].position));
				longest = longest.max(a.distance(b)).max(b.distance(c)).max(c.distance(a));
				for (i, j) in (0..=16).flat_map(|i| (0..=16 - i).map(move |j| (i, j))) {
					nearest = nearest.min((a + (b - a) * (i as f32 / 16.0) + (c - a) * (j as f32 / 16.0)).distance(middle));
				}
			}
			assert!(radius > 0.0 && radius <= nearest * (1.0 + 1e-6) && nearest <= radius + longest / 8.0, "{name}: hollow {radius}, the grid's nearest {nearest}");
		}
		assert!((block().hollow().1 - 0.5).abs() < 1e-6, "{:?}", block().hollow());
		let ball = sphere(8).hollow().1;
		assert!(ball > 0.45 && ball < 0.5, "{ball}");
		let mut crossed = block();
		let first = crossed.vertices.len() as u32;
		let vertex = crossed.vertices[0];
		crossed.vertices.extend([Vec3::new(-0.4, -0.1, 0.0), Vec3::new(0.4, -0.1, 0.0), Vec3::new(0.0, 0.3, 0.0)].map(|position| Vertex { position: position.into(), ..vertex }));
		crossed.indices.extend([first, first + 1, first + 2]);
		assert_eq!(crossed.hollow().1, 0.0);
	}

	/// A Ball's and a Cylinder's normals are signed bytes too, a flat end's stays exact.
	#[test]
	fn a_ball_s_and_a_cylinder_s_normals_are_stored_in_signed_bytes() {
		for (name, mesh) in [("ball", sphere(6)), ("cylinder", cylinder(6))] {
			for vertex in &mesh.vertices {
				assert_eq!(vertex.normal, stored_normal(vertex.normal), "{name}");
				assert!((Vec3::from(vertex.normal).length() - 1.0).abs() < 0.008, "{name}: {:?}", vertex.normal);
			}
		}
		// (the ring's first corner past the square's own, (1, -2/3) made a unit long: 0.83205 and -0.5547)
		assert!(cylinder(6).vertices.iter().any(|vertex| vertex.normal == [0.0, 106.0 / 127.0, -70.0 / 127.0]));
		assert!(cylinder(6).vertices.iter().filter(|vertex| vertex.normal == [1.0, 0.0, 0.0]).count() > 24);
	}

	/// A mesh's normals are drawn as a client's vertex buffers hold them: signed bytes of 127.
	#[test]
	fn a_mesh_s_normals_are_stored_in_signed_bytes() {
		assert_eq!(stored_normal([0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]);
		assert_eq!(stored_normal([0.6, -0.8, 0.0]), [76.0 / 127.0, -102.0 / 127.0, 0.0]);
		assert_eq!(stored_normal([0.0039, -0.004, -1.0]), [0.0, -1.0 / 127.0, -1.0]);
		let mut mesh = r_object_mesh::decode_mesh(&crate::render::vertex_colour_tests::quad_mesh([255; 4])).expect("a mesh");
		mesh.normals[0] = [0.6, -0.8, 0.0];
		let drawn = from_mesh(&mesh);
		assert_eq!((drawn.vertices[0].normal, drawn.vertices[1].normal), ([76.0 / 127.0, -102.0 / 127.0, 0.0], [0.0, 0.0, -1.0]));
	}

	/// Every triangle vertex of a clustered mesh lies inside at least one cluster box ([`CpuMesh::shadow_clusters`]),
	/// tiny meshes return no clusters, and non-finite vertices fall back to empty.
	#[test]
	fn shadow_clusters_enclose_every_triangle() {
		assert!(block().shadow_clusters().is_empty());
		for (name, mesh) in [("ball", sphere(8)), ("cylinder", cylinder(6))] {
			let clusters = mesh.shadow_clusters();
			assert!(clusters.len() >= 2 && clusters.len() <= 64, "{name}: {} clusters", clusters.len());
			for triangle in mesh.indices.chunks_exact(3) {
				let corners = [triangle[0], triangle[1], triangle[2]].map(|index| Vec3::from(mesh.vertices[index as usize].position));
				let covered = clusters.iter().any(|&(low, high)| {
					corners.iter().all(|c| c.x >= low.x && c.y >= low.y && c.z >= low.z && c.x <= high.x && c.y <= high.y && c.z <= high.z)
				});
				assert!(covered, "{name}: triangle {corners:?} not enclosed by any cluster");
			}
		}
		let mut bad = sphere(6);
		bad.vertices[0].position[0] = f32::NAN;
		assert!(bad.shadow_clusters().is_empty());
	}
}
