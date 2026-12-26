//! What the cost model needs of a mesh: its triangles at each level of detail, a hash of its shape
//! (two uploads of one mesh never instance together: notes/cost.md "Instancing"), its triangles
//! facing each face (a Decal on a MeshPart draws those) and, for a cheap one, its triangles as an
//! occluder.

use std::collections::HashMap;
use std::sync::Arc;

use glam::Vec3;
use rayon::prelude::*;

use crate::scene::{Geometry, Part};

/// Meshes of up to this many distinct vertex positions (normals and UVs merged away: a cube's 8) can
/// hide what is behind them, Roblox staff's "about 2000" (notes/occlusion.md "Occluders"; m18, b7:
/// a large place's meshes of 370 to 2,044 positions hid, of 2,429, 2,489 and 2,982 never, whatever their
/// triangles). Under it a mesh must also be large enough on screen for its [`Detail`].
pub const OCCLUDER_POSITIONS: u32 = 2048;

/// Two triangles of a mesh lie in one plane when their normals are no more than this many degrees apart ([`Detail::faces`]).
/// Of 0.02, 0.1, 0.3, 1 and more it left the least spread over 159 meshes (notes/occlusion.md "Occluders").
const FLAT_DEGREES: f64 = 0.1;

/// What decides from which size on screen a mesh hides what is behind it (notes/occlusion.md "Occluders").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Detail {
	/// Its triangles, two that share an edge in one plane and make a convex face counted once.
	pub faces: u32,
	/// How much of its box it fills along X, Y and Z: the area of the triangles facing one way, those in front of one another
	/// added up, over the box's on that side, of the two ways the fuller, at most 1. A box fills all of it, a ball 0.79. A
	/// MeshPart's Size changes none of them.
	pub fill: [f32; 3],
}

impl Detail {
	fn of(triangles: &[[Vec3; 3]], (low, high): (Vec3, Vec3)) -> Self {
		let (mut one_way, mut other) = (glam::DVec3::ZERO, glam::DVec3::ZERO);
		for [a, b, c] in triangles {
			let area = (*b - *a).as_dvec3().cross((*c - *a).as_dvec3()) * 0.5;
			one_way += area.max(glam::DVec3::ZERO);
			other += (-area).max(glam::DVec3::ZERO);
		}
		let size = (high - low).as_dvec3();
		let sides = [size.y * size.z, size.x * size.z, size.x * size.y];
		let facing = one_way.max(other);
		Self { faces: faces(triangles), fill: std::array::from_fn(|axis| if sides[axis] > 0.0 { (facing[axis] / sides[axis]).min(1.0) as f32 } else { 0.0 }) }
	}
}

/// [`Detail::faces`] of a mesh's triangles: as many pairs as can be made, those with one neighbour left to pair with first.
fn faces(triangles: &[[Vec3; 3]]) -> u32 {
	use std::cmp::Reverse;
	use std::collections::{BinaryHeap, HashMap};

	let corner = |p: Vec3| [p.x, p.y, p.z].map(|v| (v + 0.0).to_bits());
	let normals: Vec<glam::DVec3> = triangles.iter().map(|[a, b, c]| (*b - *a).as_dvec3().cross((*c - *a).as_dvec3()).normalize_or_zero()).collect();
	let mut edges: HashMap<_, Vec<(usize, Vec3)>> = HashMap::with_capacity(triangles.len() * 3);
	for (index, t) in triangles.iter().enumerate() {
		for k in 0..3 {
			edges.entry((corner(t[k]), corner(t[(k + 1) % 3]))).or_default().push((index, t[(k + 2) % 3]));
		}
	}
	let flat = FLAT_DEGREES.to_radians().cos();
	let mut mates: Vec<Vec<usize>> = vec![Vec::new(); triangles.len()];
	for (index, t) in triangles.iter().enumerate() {
		for k in 0..3 {
			let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
			for &(other, d) in edges.get(&(corner(b), corner(a))).map(Vec::as_slice).unwrap_or_default() {
				let normal = normals[index];
				let turns = |from: Vec3, over: Vec3, to: Vec3| (from - over).as_dvec3().cross((to - over).as_dvec3()).dot(normal);
				// the face a, d, b, c: flat, and no corner of it turned in where the two meet
				if other > index && normal.dot(normals[other]) >= flat && turns(c, a, d) <= 1e-12 && turns(d, b, c) <= 1e-12 && !mates[index].contains(&other) {
					mates[index].push(other);
					mates[other].push(index);
				}
			}
		}
	}
	let mut open: Vec<usize> = mates.iter().map(Vec::len).collect();
	let mut queue: BinaryHeap<_> = open.iter().enumerate().filter(|(_, count)| **count > 0).map(|(index, &count)| Reverse((count, index))).collect();
	let mut taken = vec![false; triangles.len()];
	let mut pairs = 0;
	while let Some(Reverse((count, index))) = queue.pop() {
		if taken[index] || count != open[index] {
			continue;
		}
		taken[index] = true;
		let Some(&mate) = mates[index].iter().filter(|&&mate| !taken[mate]).min_by_key(|&&mate| (open[mate], mate)) else { continue };
		taken[mate] = true;
		pairs += 1;
		for &near in mates[index].iter().chain(&mates[mate]) {
			if !taken[near] {
				open[near] -= 1;
				queue.push(Reverse((open[near], near)));
			}
		}
	}
	(triangles.len() - pairs) as u32
}

#[derive(Clone, Debug)]
pub struct MeshStats {
	/// Triangles at each level of detail, full detail first (one entry: the file has no chain).
	pub lods: Vec<u32>,
	/// FNV-1a of the full-detail positions and indices: equal for two uploads of one shape.
	pub shape: u64,
	/// The full-detail box in the mesh's own space (a MeshPart scales it to its Size).
	pub bounds: (Vec3, Vec3),
	/// Full-detail triangles assigned to each dominant box face, `Enum.NormalId` order (Right, Top,
	/// Back, Left, Bottom, Front): what a Decal or Texture on that face of a uniformly scaled MeshPart draws.
	pub facing: [u32; 6],
	/// Full-detail triangles with a positive normal component toward each face (`normal.dot(axis) > min`):
	/// kept for Unions and SpecialMesh FileMeshes, where the renderer does not use dominant-face clipping.
	pub facing_positive: [u32; 6],
	/// Distinct vertex positions at full detail: what Roblox's occlusion counts of a mesh.
	pub positions: u32,
	/// The full-detail triangles of a mesh cheap enough to occlude ([`OCCLUDER_POSITIONS`]).
	pub occluder: Option<Arc<Vec<[Vec3; 3]>>>,
	/// What such a mesh must be large enough on screen for (None: too detailed at any size).
	pub detail: Option<Detail>,
	pub skinned: bool,
	/// The file's count of high-quality levels: what RenderFidelity Automatic takes of the chain
	/// (crate::lod)
	pub high_quality: u8,
	/// Encoded mesh bytes on disk / downloaded asset (inline MeshData length for inline unions).
	pub file_bytes: u64,
	/// Vertex count in the decoded mesh (`mesh.positions.len()`).
	pub vertices: u32,
	/// Index count across all LODs (`mesh.indices.len()`).
	pub indices: u32,
	/// Vertex buffer bytes estimated from Roblox's recorded FileMesh binary layout (`notes/mesh.md`:
	/// 12 B position, 12 B normal, 8 B UV, 4 B packed tangent, 4 B RGBA color; 40 B full vertex).
	pub vertex_bytes: u64,
	/// Assumed index buffer GPU bytes (u16 when `vertices <= 65535`, else u32; FileMesh stores u32).
	pub index_bytes: u64,
	/// Skinning bytes estimated from FileMesh packed envelopes (`4 B` joints + `4 B` weights per
	/// vertex) plus an assumed `64 B` per bone matrix counted once per unique mesh (a client poses
	/// each skinned instance separately).
	pub skinning_bytes: u64,
	/// Upper-bound estimated GPU geometry bytes (`vertex_bytes + index_bytes + skinning_bytes`;
	/// client GPU mesh layout is not recorded in `notes/mesh.md`).
	pub gpu_bytes: u64,
}

/// Every mesh, union and file mesh the scene's parts draw, decoded once (in parallel); failures
/// (refused or missing assets) are left out and listed.
pub struct Meshes {
	pub stats: HashMap<String, Arc<MeshStats>>,
	pub missing: Vec<String>,
}

/// The key a part's mesh has in [`Meshes::stats`]: its content id, or a union's asset or data hash.
pub fn mesh_key(geometry: &Geometry) -> Option<String> {
	match geometry {
		Geometry::MeshPart { mesh, .. } => Some(canonical(mesh)),
		Geometry::Special { mesh: Some(mesh), mesh_type, .. } if *mesh_type == crate::scene::extract::mesh_type::FILE_MESH => Some(canonical(mesh)),
		Geometry::Union { asset: Some(asset), mesh_data: None, .. } => Some(canonical(asset)),
		Geometry::Union { mesh_data: Some(data), .. } => Some(format!("union#{:016x}", fnv(data))),
		_ => None,
	}
}

/// One spelling per asset (`rbxassetid://1`, `http://www.roblox.com/asset/?id=1` and `1` are one
/// mesh to Roblox).
pub fn canonical(uri: &str) -> String {
	match r_object_assets::ContentId::parse(uri) {
		Ok(id) => id.canonical(),
		Err(_) => uri.trim().to_string(),
	}
}

pub fn fnv(bytes: &[u8]) -> u64 {
	let mut hash = 0xcbf29ce484222325u64;
	for &byte in bytes {
		hash ^= byte as u64;
		hash = hash.wrapping_mul(0x100000001b3);
	}
	hash
}

impl Meshes {
	pub fn load(parts: &[Arc<Part>], assets: &r_object_assets::Assets) -> Self {
		let mut cache = HashMap::new();
		Self::load_cached(parts, assets, &mut cache)
	}

	/// Loads every distinct mesh referenced by `parts`, reusing any previously decoded entries in
	/// `cache` (used by multi-frame timeline costing to decode each mesh asset once).
	pub fn load_cached(parts: &[Arc<Part>], assets: &r_object_assets::Assets, cache: &mut HashMap<String, Result<Arc<MeshStats>, String>>) -> Self {
		r_object_assets::set_stand_ins(crate::render::own_art::file);
		let mut wanted: HashMap<String, &Geometry> = HashMap::new();
		for part in parts {
			if let Some(key) = mesh_key(&part.geometry) {
				wanted.entry(key).or_insert(&part.geometry);
			}
		}
		let uncached: Vec<(String, &Geometry)> = wanted.iter().filter(|(key, _)| !cache.contains_key(*key)).map(|(key, geometry)| (key.clone(), *geometry)).collect();
		if !uncached.is_empty() {
			let decoded: Vec<(String, Result<Arc<MeshStats>, String>)> = uncached
				.into_par_iter()
				.map(|(key, geometry)| {
					let result = match geometry {
						Geometry::Union { mesh_data: Some(data), .. } => r_object_mesh::decode_union(data).map(|mesh| (mesh, data.len() as u64)).map_err(|error| error.to_string()),
						Geometry::Union { asset: Some(asset), .. } => assets.fetch(asset).map_err(|error| error.to_string()).and_then(|fetched| {
							let len = fetched.bytes.len() as u64;
							r_object_mesh::decode_union(&fetched.bytes).map(|mesh| (mesh, len)).map_err(|error| error.to_string())
						}),
						// the file Roblox clients draw, with the levels Roblox made for it
						Geometry::MeshPart { mesh, .. } | Geometry::Special { mesh: Some(mesh), .. } => assets.fetch(mesh).map_err(|error| error.to_string()).and_then(|fetched| {
							let len = fetched.bytes.len() as u64;
							r_object_mesh::decode_mesh(&fetched.bytes).map(|mesh| (mesh, len)).map_err(|error| error.to_string())
						}),
						_ => unreachable!("mesh_key gives a key to the geometry above alone"),
					};
					(key, result.map(|(mesh, file_bytes)| Arc::new(stats_of(&mesh, file_bytes))))
				})
				.collect();
			for (key, result) in decoded {
				cache.insert(key, result);
			}
		}
		let mut stats = HashMap::new();
		let mut missing = Vec::new();
		for key in wanted.into_keys() {
			match &cache[&key] {
				Ok(entry) => {
					stats.insert(key, entry.clone());
				}
				Err(error) => {
					missing.push(format!("{key}: {error}"));
				}
			}
		}
		missing.sort();
		Self { stats, missing }
	}

	/// With the levels of detail Roblox was seen to draw meshes at (triangles by asset id, full detail first), which
	/// RenderFidelity Automatic then takes all of. Roblox makes levels for some old meshes whose file holds none, and says
	/// nowhere for which.
	pub fn with_levels(mut self, levels: &std::collections::BTreeMap<String, Vec<u32>>) -> Self {
		for (id, seen) in levels {
			let mut seen: Vec<u32> = seen.iter().copied().take_while(|&triangles| triangles > 0).collect();
			// (a level that repeats the last one is the same mesh)
			while seen.len() > 1 && seen[seen.len() - 1] == seen[seen.len() - 2] {
				seen.pop();
			}
			if let Some(stats) = self.stats.get_mut(&canonical(&format!("rbxassetid://{id}"))).filter(|_| !seen.is_empty()) {
				let high_quality = seen.len() as u8;
				*stats = Arc::new(MeshStats { lods: seen, high_quality, ..(**stats).clone() });
			}
		}
		self
	}

	pub fn of(&self, geometry: &Geometry) -> Option<&Arc<MeshStats>> {
		self.stats.get(&mesh_key(geometry)?)
	}
}

#[doc(hidden)]
pub fn stats_of(mesh: &r_object_mesh::Mesh, file_bytes: u64) -> MeshStats {
	let lods: Vec<u32> = mesh.lods.iter().map(|range| (range.end - range.start) / 3).filter(|&count| count > 0).collect();
	let lods = if lods.is_empty() { vec![(mesh.indices.len() / 3) as u32] } else { lods };
	let indices = mesh.lod0();
	let position = |index: u32| -> Vec3 { Vec3::from(mesh.positions.get(index as usize).copied().unwrap_or_default()) };
	let mut hash = 0xcbf29ce484222325u64;
	let mut mix = |bits: u32| {
		for byte in bits.to_le_bytes() {
			hash ^= byte as u64;
			hash = hash.wrapping_mul(0x100000001b3);
		}
	};
	for &index in indices {
		let p = position(index);
		mix(p.x.to_bits());
		mix(p.y.to_bits());
		mix(p.z.to_bits());
	}
	let bounds = mesh.lod0_bounds().map(|(min, max)| (Vec3::from(min), Vec3::from(max))).unwrap_or((Vec3::ZERO, Vec3::ZERO));
	const AXES: [Vec3; 6] = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z];
	let mut facing = [0u32; 6];
	let mut facing_positive = [0u32; 6];
	// Default: assign each MeshPart triangle to its single dominant box face (matching mesh.wgsl's
	// `box_face` for uniformly scaled MeshPart decals), so the six faces partition the mesh (~1x total,
	// ~1/6 per face on an isotropic mesh) and faces with no matching triangles stay at 0. Setting
	// `R_OBJECT_COST_FACING_MIN` overrides this with the legacy cosine threshold (`normal.dot(axis) > min`).
	// `facing_positive` keeps the positive-component rule for Unions.
	let facing_min: Option<f32> = std::env::var("R_OBJECT_COST_FACING_MIN").ok().and_then(|value| value.parse().ok());
	let pos_min = facing_min.unwrap_or(0.0);
	let positions = indices
		.iter()
		.map(|&index| {
			let p = position(index);
			(p.x.to_bits(), p.y.to_bits(), p.z.to_bits())
		})
		.collect::<std::collections::HashSet<_>>()
		.len() as u32;
	let full = positions <= OCCLUDER_POSITIONS;
	let mut triangles = Vec::with_capacity(if full { indices.len() / 3 } else { 0 });
	for triangle in indices.chunks_exact(3) {
		let [a, b, c] = [position(triangle[0]), position(triangle[1]), position(triangle[2])];
		let normal = (b - a).cross(c - a);
		if normal.length_squared() > 0.0 {
			// NormalId order: Right +X, Top +Y, Back +Z, Left -X, Bottom -Y, Front -Z
			let normal = normal.normalize();
			for (face, axis) in AXES.iter().enumerate() {
				if normal.dot(*axis) > pos_min {
					facing_positive[face] += 1;
				}
			}
			if let Some(min) = facing_min {
				for (face, axis) in AXES.iter().enumerate() {
					if normal.dot(*axis) > min {
						facing[face] += 1;
					}
				}
			} else {
				facing[box_face(normal)] += 1;
			}
		}
		if full {
			triangles.push([a, b, c]);
		}
	}
	let vertices = mesh.positions.len() as u32;
	let indices_count = mesh.indices.len() as u32;
	// Roblox FileMesh binary vertex layout (notes/mesh.md): 12 B pos, 12 B normal, 8 B UV,
	// 4 B packed tangent, 4 B RGBA color (40 B full vertex). Client GPU layout is unrecorded.
	let mut stride = 12u64;
	if !mesh.normals.is_empty() {
		stride += 12;
	}
	if !mesh.uvs.is_empty() {
		stride += 8;
	}
	if !mesh.tangents.is_empty() {
		stride += 4;
	}
	if !mesh.colors.is_empty() {
		stride += 4;
	}
	let vertex_bytes = u64::from(vertices) * stride;
	let index_bytes = u64::from(indices_count) * if vertices > 65_535 { 4 } else { 2 };
	let skinning_bytes = mesh.skinning.as_ref().map_or(0, |skin| skin.joints.len() as u64 * 4 + skin.weights.len() as u64 * 4 + skin.bones.len() as u64 * 64);
	let gpu_bytes = vertex_bytes + index_bytes + skinning_bytes;
	MeshStats {
		lods,
		shape: hash,
		bounds,
		facing,
		facing_positive,
		positions,
		detail: full.then(|| Detail::of(&triangles, bounds)),
		occluder: full.then(|| Arc::new(triangles)),
		skinned: mesh.skinning.is_some(),
		high_quality: mesh.high_quality_lods,
		file_bytes,
		vertices,
		indices: indices_count,
		vertex_bytes,
		index_bytes,
		skinning_bytes,
		gpu_bytes,
	}
}

/// The box face (`Enum.NormalId` order: Right +X, Top +Y, Back +Z, Left -X, Bottom -Y, Front -Z)
/// that `direction` points most nearly toward, matching `mesh.wgsl`'s `box_face`.
fn box_face(direction: Vec3) -> usize {
	let a = direction.abs();
	if a.x >= a.y && a.x >= a.z {
		if direction.x > 0.0 { 0 } else { 3 }
	} else if a.y >= a.z {
		if direction.y > 0.0 { 1 } else { 4 }
	} else if direction.z > 0.0 {
		2
	} else {
		5
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn mesh_from_tris(tris: &[[[f32; 3]; 3]]) -> r_object_mesh::Mesh {
		let mut mesh = r_object_mesh::Mesh::default();
		for tri in tris {
			let base = mesh.positions.len() as u32;
			mesh.positions.extend_from_slice(tri);
			mesh.indices.extend_from_slice(&[base, base + 1, base + 2]);
		}
		mesh
	}

	fn tri_facing(dir: Vec3) -> [[f32; 3]; 3] {
		let n = dir.normalize();
		let ref_up = if n.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
		let u = ref_up.cross(n).normalize();
		let v = n.cross(u);
		[Vec3::ZERO.into(), u.into(), v.into()]
	}

	#[test]
	fn measured_levels_take_the_place_of_the_files() {
		let triangle = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
		let mesh = Arc::new(stats_of(&mesh_from_tris(&[triangle; 8]), 0));
		let of = |levels: &[(&str, &[u32])]| {
			let meshes = Meshes { stats: [(canonical("rbxassetid://123"), mesh.clone())].into(), missing: Vec::new() };
			let levels = levels.iter().map(|(id, seen)| (id.to_string(), seen.to_vec())).collect();
			let stats = meshes.with_levels(&levels).stats.remove(&canonical("rbxassetid://123")).unwrap();
			(stats.lods.clone(), stats.high_quality)
		};
		assert_eq!(of(&[("123", &[8, 4, 2, 2, 2])]), (vec![8, 4, 2], 3), "it steps to the last level that differs");
		assert_eq!(of(&[("123", &[8, 8, 8, 8, 8])]), (vec![8], 1), "full detail at every distance");
		assert_eq!(of(&[("124", &[8, 4, 2, 2, 2]), ("123", &[0])]), (vec![8], 0), "another mesh, and one that was not seen");
	}

	#[test]
	fn dominant_axis_assigns_each_triangle_to_one_face() {
		// Flat +Y quad (2 triangles strictly facing Top / +Y)
		let flat = mesh_from_tris(&[
			[[-1.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 0.0, -1.0]],
			[[-1.0, 0.0, 1.0], [1.0, 0.0, -1.0], [-1.0, 0.0, -1.0]],
		]);
		let stats = stats_of(&flat, 0);
		assert_eq!(stats.facing, [0, 2, 0, 0, 0, 0]);
		assert_eq!(stats.facing_positive, [0, 2, 0, 0, 0, 0]);
		assert_eq!((stats.vertices, stats.indices, stats.vertex_bytes, stats.index_bytes, stats.gpu_bytes), (6, 6, 72, 12, 84));

		// Asymmetric tilted mesh: distinct triangle count per NormalId face (Right=1, Top=2, Back=3,
		// Left=4, Bottom=5, Front=6) so swapping any two faces fails, and tilted normals ensure
		// facing_positive exceeds facing.
		let dirs = [
			(Vec3::new(1.0, 0.25, 0.1), 1usize),  // Right (+X)
			(Vec3::new(0.1, 1.0, 0.25), 2),       // Top (+Y)
			(Vec3::new(0.25, 0.1, 1.0), 3),       // Back (+Z)
			(Vec3::new(-1.0, 0.25, -0.1), 4),     // Left (-X)
			(Vec3::new(-0.1, -1.0, 0.25), 5),     // Bottom (-Y)
			(Vec3::new(0.25, -0.1, -1.0), 6),     // Front (-Z)
		];
		let mut tris = Vec::new();
		for (dir, count) in dirs {
			for _ in 0..count {
				tris.push(tri_facing(dir));
			}
		}
		let asym = mesh_from_tris(&tris);
		let asym_stats = stats_of(&asym, 0);
		assert_eq!(asym_stats.facing, [1, 2, 3, 4, 5, 6]);
		assert_eq!(asym_stats.facing.iter().sum::<u32>(), 21);
		assert!(asym_stats.facing_positive.iter().sum::<u32>() > 21, "tilted faces have positive dot on multiple axes: {:?}", asym_stats.facing_positive);

		// Octahedron (8 tilted faces, none axis-aligned): dominant axis partitions all 8 triangles
		let (px, nx) = ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0]);
		let (py, ny) = ([0.0, 1.0, 0.0], [0.0, -1.0, 0.0]);
		let (pz, nz) = ([0.0, 0.0, 1.0], [0.0, 0.0, -1.0]);
		let oct = mesh_from_tris(&[
			[py, pz, px], [py, px, nz], [py, nz, nx], [py, nx, pz],
			[ny, px, pz], [ny, nz, px], [ny, nx, nz], [ny, pz, nx],
		]);
		let oct_stats = stats_of(&oct, 0);
		assert_eq!(oct_stats.facing.iter().sum::<u32>(), 8);
	}

	/// What a mesh must be large enough on screen for: two triangles in one plane are one face where they make a convex one, and
	/// its box is as full along each axis as the triangles facing one way make it.
	#[test]
	fn a_mesh_counts_two_triangles_in_one_plane_as_one_face() {
		let detail = |triangles: &[[[f32; 3]; 3]]| stats_of(&mesh_from_tris(triangles), 0).detail.unwrap();
		// a box, each side `split` by `split` squares
		let boxed = |split: usize| {
			let mut triangles = Vec::new();
			for side in 0..6 {
				let (axis, far) = (side % 3, side < 3);
				let at = |i: usize, j: usize| {
					let (u, v) = (i as f32 / split as f32, j as f32 / split as f32);
					let mut point = [0.0; 3];
					point[axis] = if far { 1.0 } else { 0.0 };
					(point[(axis + 1) % 3], point[(axis + 2) % 3]) = if far { (u, v) } else { (v, u) };
					point
				};
				for i in 0..split {
					for j in 0..split {
						triangles.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
						triangles.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
					}
				}
			}
			triangles
		};
		for split in [1, 3, 8] {
			let found = detail(&boxed(split));
			assert_eq!(found.faces, 6 * (split * split) as u32, "{split}");
			assert!(found.fill.iter().all(|fill| (fill - 1.0).abs() < 1e-4), "{:?}", found.fill);
		}
		// a ball of bands: every four corners between two rings lie in one plane, the caps are triangles
		let (around, down) = (24, 12);
		let at = |i: usize, j: usize| {
			let (turn, fall) = (std::f32::consts::TAU * (i % around) as f32 / around as f32, std::f32::consts::PI * j as f32 / down as f32);
			if j == 0 || j == down { [0.0, fall.cos().round(), 0.0] } else { [fall.sin() * turn.cos(), fall.cos(), fall.sin() * -turn.sin()] }
		};
		let mut ball = Vec::new();
		for i in 0..around {
			for j in 0..down {
				if j > 0 {
					ball.push([at(i, j), at(i + 1, j + 1), at(i + 1, j)]);
				}
				if j + 1 < down {
					ball.push([at(i, j), at(i, j + 1), at(i + 1, j + 1)]);
				}
			}
		}
		let found = detail(&ball);
		assert_eq!((ball.len(), found.faces), (2 * around * (down - 1), (around * down) as u32));
		assert!(found.fill.iter().all(|fill| (fill - std::f32::consts::FRAC_PI_4).abs() < 0.03), "{:?}", found.fill);
		// a sheet: its half turned a degree is a face of its own, turned a twentieth not
		let sheet = |bend: f32| {
			let (sin, cos) = bend.to_radians().sin_cos();
			vec![[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]], [[0.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.5 - 0.5 * cos, 0.5 + 0.5 * cos, sin * 0.5f32.sqrt()]]]
		};
		assert_eq!((detail(&sheet(0.0)).faces, detail(&sheet(0.05)).faces, detail(&sheet(1.0)).faces), (1, 1, 2));
		assert_eq!(detail(&sheet(0.0)).fill, [0.0, 0.0, 1.0]);
		// two that make an arrowhead stay two
		let arrow = [[[0.0, 0.0, 0.0], [1.0, -1.0, 0.0], [0.0, 2.0, 0.0]], [[0.0, 0.0, 0.0], [0.0, 2.0, 0.0], [-1.0, -1.0, 0.0]]];
		assert_eq!(detail(&arrow).faces, 2);
	}

	#[test]
	fn full_vertex_layout_matches_recorded_40_byte_filemesh_stride() {
		let mut mesh = mesh_from_tris(&[[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]]);
		mesh.normals = vec![[0.0, 0.0, 1.0]; 3];
		mesh.uvs = vec![[0.0, 0.0]; 3];
		mesh.tangents = vec![[1.0, 0.0, 0.0, 1.0]; 3];
		mesh.colors = vec![[255, 255, 255, 255]; 3];
		let stats = stats_of(&mesh, 200);
		// 12 + 12 + 8 + 4 + 4 = 40 B/vertex (FileMesh packed tangent), 3*2 = 6 B u16 indices
		assert_eq!(stats.vertex_bytes, 3 * 40);
		assert_eq!(stats.index_bytes, 6);
		assert_eq!(stats.gpu_bytes, 126);
	}

	#[test]
	fn skinned_mesh_and_large_index_buffer_bytes_follow_recorded_layout() {
		let mut skinned = mesh_from_tris(&[
			[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
			[[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
		]);
		let verts = skinned.positions.len();
		skinned.normals = vec![[0.0, 0.0, 1.0]; verts];
		skinned.uvs = vec![[0.0, 0.0]; verts];
		skinned.skinning = Some(r_object_mesh::Skinning {
			bones: vec![r_object_mesh::Bone::default(); 5],
			joints: vec![[0, 0, 0, 0]; verts],
			weights: vec![[1.0, 0.0, 0.0, 0.0]; verts],
			subsets: Vec::new(),
		});
		let stats = stats_of(&skinned, 512);
		assert!(stats.skinned);
		// 6 verts * (12+12+8 = 32 B) = 192 B; 6 indices * 2 B = 12 B;
		// skinning: 6*4 B joints + 6*4 B weights + 5*64 B bone matrices = 368 B.
		assert_eq!(stats.vertex_bytes, 192);
		assert_eq!(stats.index_bytes, 12);
		assert_eq!(stats.skinning_bytes, 6 * 4 + 6 * 4 + 5 * 64);
		assert_eq!(stats.gpu_bytes, 192 + 12 + 368);

		// Meshes over 65,535 vertices use 4-byte u32 indices.
		let mut large = r_object_mesh::Mesh::default();
		large.positions = vec![[0.0, 0.0, 0.0]; 65_536];
		large.positions[1] = [1.0, 0.0, 0.0];
		large.positions[2] = [0.0, 1.0, 0.0];
		large.indices = vec![0, 1, 2];
		let large_stats = stats_of(&large, 1024);
		assert_eq!(large_stats.vertices, 65_536);
		assert_eq!(large_stats.index_bytes, 3 * 4);
		assert_eq!(large_stats.gpu_bytes, 65_536 * 12 + 12);
	}
}
