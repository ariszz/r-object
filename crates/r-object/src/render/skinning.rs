//! CPU skinning: a MeshPart whose Bones pose its skinned mesh away from the bind pose draws a
//! deformed copy of the mesh (notes/mesh.md "Skinning in Studio").
//!
//! Studio skins in the part's space, after the mesh is scaled to the part (skin-pose "nonuniform":
//! a raised arm keeps the shape the scale gave it at rest). A mesh bone's bind CFrame, in the part,
//! sits at Size / InitialSize · (bind position - mesh centre) with the bind rotation; the scope's
//! Bone of the same name gives its CFrame relative to the part, and M = pose · bind⁻¹. A vertex
//! blends its four bones' matrices by weight (linear blend skinning, skin-pose "pose": the forearm
//! twist matches). A bone without a Bone moves with its nearest ancestor that has one ("missing-hand").
//! A Roblox client blends the bones' matrices in world space as stored, so a vertex without any weight
//! lands on the world origin (a client: a skinned mesh with 1,500 vertices' weights zeroed, doctor-unw),
//! posed or not. The result is stored back in mesh space, so the part's mesh transform (and the
//! shader) stay as for the bind mesh.
//!
//! Saved models mostly keep their Bones at the bind pose (the importer and Model:ScaleTo put them
//! there): those draw the cached bind mesh at no cost. Other poses are skinned once per (mesh, part
//! scale, pose) and cached; the copy shares the bind mesh's index buffer. A live scene's parts
//! (`Scene::live`) each keep one buffer instead, written over when their pose changes.
//!
//! A dynamic head's FaceControls ([`crate::scene::bones::face_controls`]) poses the face bones of its
//! mesh's FACS data first, in mesh space ([`facs`]), and its Bones' pose applies over that.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use glam::{Affine3A, Mat3A, Vec3, Vec3A};
use parking_lot::Mutex;
use rayon::prelude::*;

use super::geometry::Vertex;
use super::resources::{Cache, GpuMesh, PooledVertexBuffer, StampProof, Weighed};
use crate::scene::Skeleton;

#[doc(hidden)]
pub use r_object_scene::render::skinning::in_scene;
#[doc(hidden)]
pub use r_object_draw::render::skinning::in_draw;
pub(crate) use in_draw::VertexBufferPool;

#[doc(hidden)]
pub mod facs;

/// A pose closer than this to the bind pose (matrix entries; studs for the translation) draws the
/// bind mesh: saved Bones sit within 1e-4 studs of it.
const BIND_TOLERANCE: f32 = 1e-3;

/// A mesh bone as skinning needs it.
#[doc(hidden)]
pub struct SkinBone {
	#[doc(hidden)]
	pub name: String,
	/// Its bind CFrame (mesh space).
	#[doc(hidden)]
	pub bind: Affine3A,
	/// Precomputed inverse of `bind.matrix3` (bit-identical to `Affine3A::inverse().matrix3`).
	#[doc(hidden)]
	pub bind_rot_inv: Mat3A,
	#[doc(hidden)]
	pub parent: Option<usize>,
}

/// Result of skinning a live cached skinned part directly into a scratch vertex slice.
#[doc(hidden)]
pub enum SkinLiveOutcome {
	/// Pose is at bind pose (or mesh has no bones / non-diagonal local transform): draw bind mesh.
	BindPose,
	/// Pose hash matches the already-uploaded GPU buffer: skip vertex copy and GPU upload.
	Unchanged,
	/// Vertices written into `out`; caller uploads to GPU vertex buffer.
	Updated { pose: u64, drawn: Option<(Vec3, Vec3)>, skin_ns: u64 },
}

/// The mesh `bind` posed: its indices over the posed vertices (`bytes` of them), whose box is `drawn` (none: the bind pose's).
#[doc(hidden)]
pub fn posed_copy(bind: &GpuMesh, vertex_buffer: wgpu::Buffer, bytes: u64, drawn: Option<(Vec3, Vec3)>, proof: StampProof, pooled: Option<PooledVertexBuffer>) -> GpuMesh {
	GpuMesh {
		vertex_buffer,
		index_buffer: bind.index_buffer.clone(),
		lods: bind.lods.clone(),
		high_quality: bind.high_quality,
		// the bind pose's bounds: the part's mesh transform stays the bind mesh's
		bounds: bind.bounds,
		drawn: drawn.unwrap_or(bind.drawn),
		lod_bounds: None,
		hollow: (Vec3::ZERO, 0.0),
		shadow_clusters: Arc::from([]),
		bind: Some(bind.vertex_buffer.clone()),
		decal_faces: None,
		vertex_alpha: bind.vertex_alpha,
		bytes,
		proof,
		_pooled: pooled,
	}
}

/// A skinned mesh's bind-pose vertices (as `geometry::from_mesh` uploads them) and skinning data.
pub struct SkinSource {
	#[doc(hidden)]
	pub vertices: Vec<Vertex>,
	#[doc(hidden)]
	pub joints: Vec<[u16; 4]>,
	#[doc(hidden)]
	pub weights: Vec<[f32; 4]>,
	#[doc(hidden)]
	pub bones: Vec<SkinBone>,
	/// The vertices LOD0 draws (the only ones skinned).
	#[doc(hidden)]
	pub used: Vec<u32>,
	/// Bitmask over `vertices` when `used.len() < vertices.len()` (empty when every vertex is used).
	#[doc(hidden)]
	pub used_bits: Vec<u64>,
	/// Whether any of them has no weight (it lands on the world origin, even in the bind pose).
	#[doc(hidden)]
	pub unweighted: bool,
	/// The mesh's FACS data (a dynamic head), when it has some this reads.
	#[doc(hidden)]
	pub facs: Option<facs::Facs>,
	#[doc(hidden)]
	pub bytes: u64,
	#[doc(hidden)]
	pub proof: StampProof,
}

impl SkinSource {
	#[doc(hidden)]
	pub fn vertex_count(&self) -> usize {
		self.vertices.len()
	}

	#[doc(hidden)]
	pub fn used_vertex_count(&self) -> usize {
		self.used.len()
	}

	/// Exclusive upper vertex index covering every LOD0 `used` vertex (`0..upload_vertex_end()`),
	/// so live GPU uploads skip trailing unused LOD vertices.
	#[doc(hidden)]
	pub fn upload_vertex_end(&self) -> usize {
		self.used.last().map_or(0, |&max| max as usize + 1).min(self.vertices.len())
	}

	#[doc(hidden)]
	pub fn bind_vertices(&self) -> &[Vertex] {
		&self.vertices
	}
}

impl Weighed for SkinSource {
	fn bytes(&self) -> u64 {
		self.bytes
	}
}

/// Live scenes' skinned parts kept at once (enough for animated foliage and characters
/// without per-frame buffer thrashing; more empties them all).
#[doc(hidden)]
pub const LIVE_KEPT: usize = 512;

/// A live scene's skinned part (`Scene::live`): the pose last written and the buffer it is in.
#[doc(hidden)]
pub struct LivePart {
	#[doc(hidden)]
	pub pose: u64,
	#[doc(hidden)]
	pub mesh: Arc<GpuMesh>,
}

/// Poses met once that [`Skins::posed`] remembers, to keep the next copy of one: past this many it
/// forgets them all.
#[doc(hidden)]
pub const SEEN_POSES: usize = 1 << 16;

/// Skinning data per mesh and skinned copies per (mesh, scale, pose).
pub struct Skins {
	#[doc(hidden)]
	pub sources: Cache<String, SkinSource>,
	/// Posed copies drawn more than once: a still's pose drawn again, a clip's character standing still.
	/// An animation's poses are each a frame's own (a clip of a unit's idle filled the cache's 1 GB
	/// of GPU memory with copies never drawn again; 2,484 of them in an aged service, hit 39 % of the
	/// time): the first copy of a pose is drawn and let go, the second kept.
	#[doc(hidden)]
	pub posed: Cache<String, GpuMesh>,
	#[doc(hidden)]
	pub seen: Mutex<std::collections::HashSet<String>>,
	/// Weak references to single-use posed copies currently alive on a frame (e.g. a skinned model
	/// shared by the main scene and a ViewportFrame on the same frame): lets the second consumer reuse
	/// the live GPU vertex buffer without re-skinning or promoting one-frame poses into `posed`.
	#[doc(hidden)]
	pub in_flight: Mutex<HashMap<String, std::sync::Weak<GpuMesh>>>,
	/// By mesh and part index.
	#[doc(hidden)]
	pub live: Mutex<HashMap<(String, usize), LivePart>>,
	/// Reusable vertex buffers for single-use posed copies.
	#[doc(hidden)]
	pub scratch: Arc<VertexBufferPool>,
	/// Since the start: meshes skinned, their CPU skinning and vertex upload (ns), the bytes uploaded
	/// (RenderStats takes each render's share).
	#[doc(hidden)]
	pub totals: [AtomicU64; 4],
}

impl Default for Skins {
	fn default() -> Self {
		Self {
			sources: Cache::new(512 << 20),
			posed: Cache::new(1 << 30),
			seen: Mutex::default(),
			in_flight: Mutex::default(),
			live: Mutex::default(),
			scratch: Arc::new(VertexBufferPool::new(64 << 20)),
			totals: Default::default(),
		}
	}
}

impl Skins {
	/// [`Skins::totals`] now.
	#[doc(hidden)]
	pub fn totals(&self) -> [u64; 4] {
		self.totals.each_ref().map(|total| total.load(Ordering::Relaxed))
	}

	/// Lets go of every posed copy; returns their bytes.
	#[doc(hidden)]
	pub fn release_posed(&self) -> u64 {
		self.seen.lock().clear();
		self.in_flight.lock().clear();
		self.posed.shrink_to(0) + self.scratch.clear()
	}

	pub fn stats(&self) -> serde_json::Value {
		serde_json::json!({
			"sources": {"entries": self.sources.len(), "bytes": self.sources.bytes()},
			"posed": {"entries": self.posed.len(), "bytes": self.posed.bytes(), "hits": self.posed.hits.load(Ordering::Relaxed), "misses": self.posed.misses.load(Ordering::Relaxed)},
		})
	}
}

#[doc(hidden)]
pub fn is_identity(matrix: &Affine3A) -> bool {
	let rotation = matrix.matrix3 - Mat3A::IDENTITY;
	let largest = rotation.x_axis.abs().max(rotation.y_axis.abs()).max(rotation.z_axis.abs()).max(matrix.translation.abs()).max_element();
	largest < BIND_TOLERANCE
}

/// `R_OBJECT_SKIN_CACHE_QUANTIZED=1`: restore 1/65536 quantization of `SkinCache` keys
/// (instead of exact IEEE-754 bits, which prevents order-dependent cache reuse across near-equal poses).
#[doc(hidden)]
pub fn skin_cache_quantized() -> bool {
	std::env::var("R_OBJECT_SKIN_CACHE_QUANTIZED").as_deref() == Ok("1")
}

#[doc(hidden)]
pub fn hash_values(hash: &mut u64, values: impl IntoIterator<Item = f32>) {
	for value in values {
		// 1/65536 resolution: finer than any visible difference
		for byte in ((value as f64 * 65536.0).round() as i64).to_le_bytes() {
			*hash ^= byte as u64;
			*hash = hash.wrapping_mul(0x100000001b3);
		}
	}
}

#[doc(hidden)]
pub fn hash_values_exact(hash: &mut u64, values: impl IntoIterator<Item = f32>) {
	for value in values {
		// Exact IEEE-754 bits (with -0.0 canonicalized to +0.0) so parallel renders never collide
		// on a sibling pose whose bone matrices differ by less than 1/65536.
		let bits = if value == 0.0 { 0u32 } else { value.to_bits() };
		for byte in bits.to_le_bytes() {
			*hash ^= byte as u64;
			*hash = hash.wrapping_mul(0x100000001b3);
		}
	}
}

#[inline]
fn hash_values_fast(hash: &mut u64, values: impl IntoIterator<Item = f32>) {
	for value in values {
		// Exact 1/65536 quantization matching `hash_values`, mixing 64 bits per float.
		let q = ((value as f64 * 65536.0).round() as i64) as u64;
		*hash = hash.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ q;
		*hash ^= *hash >> 33;
	}
}

/// How a MeshPart maps its mesh into the part: scale per axis about the mesh's centre.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct MeshScale {
	#[doc(hidden)]
	pub scale: Vec3A,
	#[doc(hidden)]
	pub centre: Vec3A,
}

impl MeshScale {
	/// From `part_mesh`'s transform (`scale(Size / InitialSize) · translate(-centre)`); `None` for
	/// anything else.
	#[doc(hidden)]
	pub fn of(local: &Affine3A) -> Option<Self> {
		let m = local.matrix3;
		let scale = Vec3A::new(m.x_axis.x, m.y_axis.y, m.z_axis.z);
		let off_diagonal = Vec3A::new(m.x_axis.y, m.x_axis.z, m.y_axis.x).abs().max(Vec3A::new(m.y_axis.z, m.z_axis.x, m.z_axis.y).abs()).max_element();
		if off_diagonal > 1e-6 || scale.abs().min_element() < 1e-9 || !scale.is_finite() {
			return None;
		}
		Some(Self { scale, centre: -local.translation / scale })
	}
}

/// Each mesh bone's skinning matrix in the part's space: the pose of the skeleton's Bone of its name
/// (relative to the part) times the inverse of its bind CFrame in the part. A bone without a Bone
/// moves with its nearest ancestor that has one; a root without one keeps its bind pose (skin-pose
/// "missing-hand"). `found` and `out` are the caller's buffers, reused so that a part allocates nothing.
fn fill_bone_matrices(bones: &[SkinBone], skeleton: &Skeleton, part: &Affine3A, mesh_scale: MeshScale, found: &mut Vec<Option<Affine3A>>, out: &mut Vec<Affine3A>) {
	let to_part = part.inverse();
	found.clear();
	found.reserve(bones.len());
	for bone in bones {
		let m = skeleton.bones.get(bone.name.as_str()).map(|world| {
			// the bind CFrame in the part: scaled position, bind rotation; inverse via precomputed R^-1
			let position = mesh_scale.scale * (bone.bind.translation - mesh_scale.centre);
			let bind_inv = Affine3A { matrix3: bone.bind_rot_inv, translation: -(bone.bind_rot_inv * position) };
			to_part * *world * bind_inv
		});
		found.push(m);
	}
	out.clear();
	out.reserve(bones.len());
	for index in 0..bones.len() {
		let mut current = Some(index);
		let mut resolved = Affine3A::IDENTITY;
		// bounded: a malformed parent cycle ends in the bind pose
		for _ in 0..=bones.len() {
			let Some(bone) = current else {
				break;
			};
			if let Some(matrix) = found[bone] {
				resolved = matrix;
				break;
			}
			current = bones[bone].parent;
		}
		out.push(resolved);
	}
}

#[doc(hidden)]
pub fn bone_matrices(bones: &[SkinBone], skeleton: &Skeleton, part: &Affine3A, mesh_scale: MeshScale) -> Vec<Affine3A> {
	let mut found = Vec::with_capacity(bones.len());
	let mut out = Vec::with_capacity(bones.len());
	fill_bone_matrices(bones, skeleton, part, mesh_scale, &mut found, &mut out);
	out
}

/// Computes pose hash and (when changed) skins `source`'s LOD0 vertices directly from
/// `source.vertices` into `out` in a single pass (caller initializes `out` once from
/// `source.bind_vertices()` so unused LOD vertices keep their bind pose without per-frame copies).
#[doc(hidden)]
pub fn skin_live_pose_into(
	source: &SkinSource,
	skeleton: &Skeleton,
	part_cframe: &Affine3A,
	local: &Affine3A,
	prev_pose: Option<u64>,
	allow_par_verts: bool,
	out: &mut [Vertex],
) -> SkinLiveOutcome {
	type BoneScratch = (Vec<Option<Affine3A>>, Vec<Affine3A>, Vec<Affine3A>);
	thread_local! {
		static SCRATCH: std::cell::RefCell<BoneScratch> =
			const { std::cell::RefCell::new((Vec::new(), Vec::new(), Vec::new())) };
	}
	let Some(mesh_scale) = MeshScale::of(local).filter(|_| !source.bones.is_empty()) else {
		return SkinLiveOutcome::BindPose;
	};
	SCRATCH.with(|cell| {
		let (found, matrices, folded) = &mut *cell.borrow_mut();
		fill_bone_matrices(&source.bones, skeleton, part_cframe, mesh_scale, found, matrices);
		if let (Some(facs), Some(face)) = (&source.facs, &skeleton.face) {
			face_matrices(matrices, facs, face, &source.bones, mesh_scale);
		}
		if matrices.iter().all(is_identity) && !source.unweighted {
			return SkinLiveOutcome::BindPose;
		}
		let origin = part_cframe.inverse().translation;
		let mut hash = 0xcbf29ce484222325u64;
		hash_values_fast(&mut hash, mesh_scale.scale.to_array().into_iter().chain(mesh_scale.centre.to_array()));
		if source.unweighted {
			hash_values_fast(&mut hash, origin.to_array());
		}
		for matrix in matrices.iter() {
			hash_values_fast(&mut hash, matrix.to_cols_array());
		}
		if prev_pose == Some(hash) {
			return SkinLiveOutcome::Unchanged;
		}
		let start = std::time::Instant::now();
		let drawn = skin_slice_from_bind_with_bounds(source, matrices, mesh_scale, origin, allow_par_verts, folded, out);
		let skin_ns = start.elapsed().as_nanos() as u64;
		SkinLiveOutcome::Updated { pose: hash, drawn, skin_ns }
	})
}

/// Folds the face a FaceControls asks for into the bones' `matrices` ([`bone_matrices`]): the mesh's
/// skeleton in the part's space, as its Bones pose it (each bind position scaled to the part, its
/// rotation kept), each face bone moved by its FACS pose ([`facs::deformations`]), the pose's move
/// scaled to the part per axis and its turn kept. A face bone takes that pose alone: its Bones (its
/// own, and those above it) no longer move it; a bone the FACS data does not name keeps its Bones'
/// pose over the face's. A Roblox client (0.747, E18): a head 3 times its size opens its mouth 3
/// times as far; on one stretched 1.6, 1, 1.3 a lip corner keeps the curl it has unstretched; a jaw
/// Bone moved and turned 18 degrees, or a DynamicHead Bone moved, changes nothing while JawDrop is 1
/// (and moves the jaw while every value is 0).
#[doc(hidden)]
pub fn face_matrices(matrices: &mut [Affine3A], facs: &facs::Facs, face: &[f32; crate::scene::bones::FACE_CONTROLS.len()], bones: &[SkinBone], mesh_scale: MeshScale) {
	let mut poses = facs.poses(face, bones.len());
	for pose in poses.iter_mut().flatten() {
		pose.translation *= mesh_scale.scale;
	}
	let binds: Vec<Affine3A> = bones.iter().map(|bone| Affine3A::from_mat3_translation(bone.bind.matrix3.into(), (mesh_scale.scale * (bone.bind.translation - mesh_scale.centre)).into())).collect();
	let parents: Vec<Option<usize>> = bones.iter().map(|bone| bone.parent).collect();
	for (index, (matrix, deformation)) in matrices.iter_mut().zip(facs::deformations(&binds, &parents, &poses)).enumerate() {
		if facs.names(index) {
			*matrix = deformation;
		} else if deformation != Affine3A::IDENTITY {
			*matrix *= deformation;
		}
	}
}

/// Bone matrix pre-folded into mesh space (`L_pos = S^-1 * L * S`, `t_pos = S^-1 * (t - L * (S * c))`)
/// so the per-vertex skinning loop needs zero divisions by `scale` and handles uniform-scale normals
/// and tangents with the exact same blended matrix.
#[inline(always)]
fn fold_bone(matrix: &Affine3A, scale: Vec3A, inv_scale: Vec3A, scaled_centre: Vec3A) -> Affine3A {
	let l = matrix.matrix3;
	let linear = Mat3A::from_cols(
		l.x_axis * scale.x * inv_scale,
		l.y_axis * scale.y * inv_scale,
		l.z_axis * scale.z * inv_scale,
	);
	let translation = (matrix.translation - l * scaled_centre) * inv_scale;
	Affine3A { matrix3: linear, translation }
}

#[inline(always)]
fn apply_skin(vertex: &mut Vertex, linear: Mat3A, translation: Vec3A, centre: Vec3A, uniform_scale: bool, scale2: Vec3A, inv_scale2: Vec3A) {
	vertex.position = (linear * Vec3A::from(vertex.position) + translation + centre).to_array();
	let n = Vec3A::from(vertex.normal);
	let normal = if uniform_scale { linear * n } else { scale2 * (linear * (n * inv_scale2)) };
	vertex.normal = normal.normalize_or_zero().to_array();
	let tangent = (linear * Vec3A::new(vertex.tangent[0], vertex.tangent[1], vertex.tangent[2])).normalize_or_zero();
	vertex.tangent = [tangent.x, tangent.y, tangent.z, vertex.tangent[3]];
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn skin_vertex(vertex: &mut Vertex, weights: [f32; 4], joints: [u16; 4], folded: &[Affine3A], centre: Vec3A, unweighted_pos: [f32; 3], uniform_scale: bool, scale2: Vec3A, inv_scale2: Vec3A) {
	let w0 = weights[0];
	let w1 = weights[1];
	let w2 = weights[2];
	let w3 = weights[3];
	// Fast path for rigid single-bone vertices (very common on armor/claws/scales): skip scaling & summing.
	if w0 == 1.0 && w1 == 0.0 && w2 == 0.0 && w3 == 0.0 {
		let m = &folded[joints[0] as usize];
		apply_skin(vertex, m.matrix3, m.translation, centre, uniform_scale, scale2, inv_scale2);
		return;
	}
	// Fast path for 2-bone blend vertices (very common on swaying foliage and limbs).
	if w2 == 0.0 && w3 == 0.0 && w0 > 0.0 && w1 > 0.0 {
		let m0 = &folded[joints[0] as usize];
		let m1 = &folded[joints[1] as usize];
		let linear = m0.matrix3 * w0 + m1.matrix3 * w1;
		let translation = m0.translation * w0 + m1.translation * w1;
		apply_skin(vertex, linear, translation, centre, uniform_scale, scale2, inv_scale2);
		return;
	}
	let mut linear = Mat3A::ZERO;
	let mut translation = Vec3A::ZERO;
	let mut total = 0.0;
	for slot in 0..4 {
		let weight = weights[slot];
		if weight > 0.0 {
			let matrix = &folded[joints[slot] as usize];
			linear += matrix.matrix3 * weight;
			translation += matrix.translation * weight;
			total += weight;
		}
	}
	// unweighted: a client blends in world space, so nothing moves the vertex off the world origin
	if total <= 0.0 {
		vertex.position = unweighted_pos;
		return;
	}
	apply_skin(vertex, linear, translation, centre, uniform_scale, scale2, inv_scale2);
}

/// Linear blend skinning in place on `vertices`, returning the posed LOD0 bounds.
fn skin_slice_with_bounds(
	source: &SkinSource,
	matrices: &[Affine3A],
	mesh_scale: MeshScale,
	origin: Vec3A,
	allow_par: bool,
	folded: &mut Vec<Affine3A>,
	vertices: &mut [Vertex],
) -> Option<(Vec3, Vec3)> {
	let MeshScale { scale, centre } = mesh_scale;
	let inv_scale = Vec3A::ONE / scale;
	let scaled_centre = scale * centre;
	let uniform_scale = (scale.x - scale.y).abs() <= 1e-6 && (scale.y - scale.z).abs() <= 1e-6;
	let scale2 = scale * scale;
	let inv_scale2 = inv_scale * inv_scale;
	let unweighted_pos = (origin * inv_scale + centre).to_array();
	folded.clear();
	folded.extend(matrices.iter().map(|m| fold_bone(m, scale, inv_scale, scaled_centre)));
	let folded_slice = folded.as_slice();
	let all_used = source.used_bits.is_empty();
	let (low, high) = if allow_par && source.used.len() >= 4096 {
		vertices
			.par_chunks_mut(1024)
			.enumerate()
			.map(|(chunk, slice)| {
				let base = chunk * 1024;
				let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
				for (offset, vertex) in slice.iter_mut().enumerate() {
					let index = base + offset;
					if all_used || ((source.used_bits[index >> 6] >> (index & 63)) & 1) != 0 {
						skin_vertex(vertex, source.weights[index], source.joints[index], folded_slice, centre, unweighted_pos, uniform_scale, scale2, inv_scale2);
						let pos = Vec3::from(vertex.position);
						low = low.min(pos);
						high = high.max(pos);
					}
				}
				(low, high)
			})
			.reduce(|| (Vec3::INFINITY, Vec3::NEG_INFINITY), |(a_l, a_h), (b_l, b_h)| (a_l.min(b_l), a_h.max(b_h)))
	} else if all_used {
		let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
		for ((vertex, &weights), &joints) in vertices.iter_mut().zip(&source.weights).zip(&source.joints) {
			skin_vertex(vertex, weights, joints, folded_slice, centre, unweighted_pos, uniform_scale, scale2, inv_scale2);
			let pos = Vec3::from(vertex.position);
			low = low.min(pos);
			high = high.max(pos);
		}
		(low, high)
	} else {
		let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
		for &index in &source.used {
			let index = index as usize;
			let vertex = &mut vertices[index];
			skin_vertex(vertex, source.weights[index], source.joints[index], folded_slice, centre, unweighted_pos, uniform_scale, scale2, inv_scale2);
			let pos = Vec3::from(vertex.position);
			low = low.min(pos);
			high = high.max(pos);
		}
		(low, high)
	};
	(low.x <= high.x).then_some((low, high))
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn apply_skin_from(src: &Vertex, dst: &mut Vertex, linear: Mat3A, translation: Vec3A, centre: Vec3A, uniform_scale: bool, scale2: Vec3A, inv_scale2: Vec3A) {
	dst.position = (linear * Vec3A::from(src.position) + translation + centre).to_array();
	let n = Vec3A::from(src.normal);
	let normal = if uniform_scale { linear * n } else { scale2 * (linear * (n * inv_scale2)) };
	dst.normal = normal.normalize_or_zero().to_array();
	dst.uv = src.uv;
	let tangent = (linear * Vec3A::new(src.tangent[0], src.tangent[1], src.tangent[2])).normalize_or_zero();
	dst.tangent = [tangent.x, tangent.y, tangent.z, src.tangent[3]];
	dst.color = src.color;
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn skin_vertex_from(src: &Vertex, dst: &mut Vertex, weights: [f32; 4], joints: [u16; 4], folded: &[Affine3A], centre: Vec3A, unweighted_pos: [f32; 3], uniform_scale: bool, scale2: Vec3A, inv_scale2: Vec3A) {
	let w0 = weights[0];
	let w1 = weights[1];
	let w2 = weights[2];
	let w3 = weights[3];
	if w0 == 1.0 && w1 == 0.0 && w2 == 0.0 && w3 == 0.0 {
		let m = &folded[joints[0] as usize];
		apply_skin_from(src, dst, m.matrix3, m.translation, centre, uniform_scale, scale2, inv_scale2);
		return;
	}
	if w2 == 0.0 && w3 == 0.0 && w0 > 0.0 && w1 > 0.0 {
		let m0 = &folded[joints[0] as usize];
		let m1 = &folded[joints[1] as usize];
		let linear = m0.matrix3 * w0 + m1.matrix3 * w1;
		let translation = m0.translation * w0 + m1.translation * w1;
		apply_skin_from(src, dst, linear, translation, centre, uniform_scale, scale2, inv_scale2);
		return;
	}
	let mut linear = Mat3A::ZERO;
	let mut translation = Vec3A::ZERO;
	let mut total = 0.0;
	for slot in 0..4 {
		let weight = weights[slot];
		if weight > 0.0 {
			let matrix = &folded[joints[slot] as usize];
			linear += matrix.matrix3 * weight;
			translation += matrix.translation * weight;
			total += weight;
		}
	}
	if total <= 0.0 {
		*dst = *src;
		dst.position = unweighted_pos;
		return;
	}
	apply_skin_from(src, dst, linear, translation, centre, uniform_scale, scale2, inv_scale2);
}

/// Single-pass linear blend skinning directly from `source.vertices` into `vertices` (which keeps
/// unused LOD vertices permanently at bind pose), returning the posed LOD0 bounds.
fn skin_slice_from_bind_with_bounds(
	source: &SkinSource,
	matrices: &[Affine3A],
	mesh_scale: MeshScale,
	origin: Vec3A,
	allow_par: bool,
	folded: &mut Vec<Affine3A>,
	vertices: &mut [Vertex],
) -> Option<(Vec3, Vec3)> {
	let MeshScale { scale, centre } = mesh_scale;
	let inv_scale = Vec3A::ONE / scale;
	let scaled_centre = scale * centre;
	let uniform_scale = (scale.x - scale.y).abs() <= 1e-6 && (scale.y - scale.z).abs() <= 1e-6;
	let scale2 = scale * scale;
	let inv_scale2 = inv_scale * inv_scale;
	let unweighted_pos = (origin * inv_scale + centre).to_array();
	folded.clear();
	folded.extend(matrices.iter().map(|m| fold_bone(m, scale, inv_scale, scaled_centre)));
	let folded_slice = folded.as_slice();
	let all_used = source.used_bits.is_empty();
	let (low, high) = if allow_par && source.used.len() >= 4096 {
		vertices
			.par_chunks_mut(1024)
			.enumerate()
			.map(|(chunk, slice)| {
				let base = chunk * 1024;
				let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
				for (offset, dst) in slice.iter_mut().enumerate() {
					let index = base + offset;
					if all_used || ((source.used_bits[index >> 6] >> (index & 63)) & 1) != 0 {
						skin_vertex_from(&source.vertices[index], dst, source.weights[index], source.joints[index], folded_slice, centre, unweighted_pos, uniform_scale, scale2, inv_scale2);
						let pos = Vec3::from(dst.position);
						low = low.min(pos);
						high = high.max(pos);
					}
				}
				(low, high)
			})
			.reduce(|| (Vec3::INFINITY, Vec3::NEG_INFINITY), |(a_l, a_h), (b_l, b_h)| (a_l.min(b_l), a_h.max(b_h)))
	} else if all_used {
		let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
		for (((src, dst), &weights), &joints) in source.vertices.iter().zip(vertices.iter_mut()).zip(&source.weights).zip(&source.joints) {
			skin_vertex_from(src, dst, weights, joints, folded_slice, centre, unweighted_pos, uniform_scale, scale2, inv_scale2);
			let pos = Vec3::from(dst.position);
			low = low.min(pos);
			high = high.max(pos);
		}
		(low, high)
	} else {
		let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
		for &index in &source.used {
			let index = index as usize;
			let dst = &mut vertices[index];
			skin_vertex_from(&source.vertices[index], dst, source.weights[index], source.joints[index], folded_slice, centre, unweighted_pos, uniform_scale, scale2, inv_scale2);
			let pos = Vec3::from(dst.position);
			low = low.min(pos);
			high = high.max(pos);
		}
		(low, high)
	};
	(low.x <= high.x).then_some((low, high))
}

/// Linear blend skinning in the part's space of the vertices LOD0 draws (the rest keep their bind
/// pose), stored back in mesh space, computing the posed LOD0 bounds in the same pass (avoiding a
/// second scan over the vertex buffer). `allow_par`: a large mesh on the thread pool, never for a copy
/// other threads wait for (a cache's initialiser).
#[doc(hidden)]
pub fn skin_with_bounds(source: &SkinSource, matrices: &[Affine3A], mesh_scale: MeshScale, origin: Vec3A, allow_par: bool) -> (Vec<Vertex>, Option<(Vec3, Vec3)>) {
	let mut vertices = source.vertices.clone();
	let mut folded = Vec::with_capacity(matrices.len());
	let drawn = skin_slice_with_bounds(source, matrices, mesh_scale, origin, allow_par, &mut folded, &mut vertices);
	(vertices, drawn)
}

#[doc(hidden)]
pub fn skin(source: &SkinSource, matrices: &[Affine3A], mesh_scale: MeshScale, origin: Vec3A) -> Vec<Vertex> {
	skin_with_bounds(source, matrices, mesh_scale, origin, true).0
}

