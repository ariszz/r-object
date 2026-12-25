//! Geometry megabuffer (single vertex + index buffer with coalescing free-list allocation) and
//! bindless texture/material descriptor table for GPU-driven indirect rendering.

use std::sync::{Arc, Weak};

use bytemuck::{Pod, Zeroable};
use foldhash::HashMap;
use parking_lot::Mutex;

use super::geometry::{CpuMesh, Vertex};
use super::gpu::Gpu;
use super::resources::{GpuMesh, GpuTexture};

/// Fixed bindless texture slots for the renderer's default fallback textures.
pub const SLOT_WHITE: u32 = 0;
pub const SLOT_NORMAL: u32 = 1;
pub const SLOT_BLACK: u32 = 2;
const FIRST_DYNAMIC_TEXTURE_SLOT: u32 = 3;

/// Initial megabuffer capacity in elements (vertices and u32 indices); grows dynamically by 2x.
const INITIAL_VERTEX_CAPACITY: u32 = 32_768;
const INITIAL_INDEX_CAPACITY: u32 = 131_072;

/// Coalescing sorted free-list allocator over a contiguous `[0, capacity)` range of elements.
#[derive(Clone, Debug)]
pub struct RangeAllocator {
	capacity: u32,
	/// Sorted, disjoint, non-adjacent `(start, len)` free intervals.
	free: Vec<(u32, u32)>,
	used: u32,
}

impl RangeAllocator {
	pub fn new(capacity: u32) -> Self {
		let free = if capacity > 0 { vec![(0, capacity)] } else { Vec::new() };
		Self { capacity, free, used: 0 }
	}

	pub fn capacity(&self) -> u32 {
		self.capacity
	}

	#[allow(dead_code)]
	pub fn used(&self) -> u32 {
		self.used
	}

	#[cfg(test)]
	pub fn free_blocks(&self) -> usize {
		self.free.len()
	}

	/// Allocates a contiguous range of `len` elements (best-fit to keep fragmentation low).
	pub fn alloc(&mut self, len: u32) -> Option<u32> {
		if len == 0 {
			return Some(0);
		}
		let mut best: Option<(usize, u32)> = None;
		for (index, &(_, block_len)) in self.free.iter().enumerate() {
			if block_len >= len && best.is_none_or(|(_, best_len)| block_len < best_len) {
				best = Some((index, block_len));
				if block_len == len {
					break;
				}
			}
		}
		let (index, block_len) = best?;
		let start = self.free[index].0;
		if block_len == len {
			self.free.remove(index);
		} else {
			self.free[index] = (start + len, block_len - len);
		}
		self.used += len;
		Some(start)
	}

	/// Frees a previously allocated `[start, start + len)` range, coalescing with neighbours.
	pub fn free(&mut self, start: u32, len: u32) {
		if len == 0 {
			return;
		}
		debug_assert!(start.checked_add(len).is_some_and(|end| end <= self.capacity));
		debug_assert!(self.used >= len);
		self.used -= len;
		let end = start + len;
		let pos = self.free.partition_point(|&(s, _)| s < start);
		let merge_prev = pos > 0 && self.free[pos - 1].0 + self.free[pos - 1].1 == start;
		let merge_next = pos < self.free.len() && end == self.free[pos].0;
		match (merge_prev, merge_next) {
			(true, true) => {
				let next_len = self.free.remove(pos).1;
				self.free[pos - 1].1 += len + next_len;
			}
			(true, false) => {
				self.free[pos - 1].1 += len;
			}
			(false, true) => {
				self.free[pos].0 = start;
				self.free[pos].1 += len;
			}
			(false, false) => {
				self.free.insert(pos, (start, len));
			}
		}
	}

	/// Extends capacity to `new_capacity` (`>= self.capacity`), adding the new tail to the free list.
	pub fn grow(&mut self, new_capacity: u32) {
		debug_assert!(new_capacity >= self.capacity);
		let added = new_capacity - self.capacity;
		if added == 0 {
			return;
		}
		let old_cap = self.capacity;
		self.capacity = new_capacity;
		if let Some(last) = self.free.last_mut()
			&& last.0 + last.1 == old_cap
		{
			last.1 += added;
		} else {
			self.free.push((old_cap, added));
		}
	}
}

/// Location of a mesh's vertices and indices inside the shared [`GeometryMegabuffer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshSlice {
	pub vertex_offset: u32,
	pub vertex_count: u32,
	pub index_offset: u32,
	pub index_count: u32,
	/// Number of distinct LOD0 vertex positions (for MeshPart GPU effect occlusion eligibility).
	pub lod0_positions: u32,
}

impl MeshSlice {
	/// Base vertex and first index for a LOD index sub-range within this mesh.
	pub fn draw_args(self, lod_indices: &std::ops::Range<u32>) -> (u32, u32, i32) {
		let count = lod_indices.end.saturating_sub(lod_indices.start);
		let first = self.index_offset + lod_indices.start;
		(count, first, self.vertex_offset as i32)
	}
}

struct MegabufferInner {
	vertex_buffer: wgpu::Buffer,
	index_buffer: wgpu::Buffer,
	vertex_alloc: RangeAllocator,
	index_alloc: RangeAllocator,
	/// Keyed by `Arc::as_ptr(&gpu_mesh) as usize` with a `Weak` guard for automatic reclamation.
	slices: HashMap<usize, (Weak<GpuMesh>, MeshSlice)>,
	/// Unit cube (12 triangles, centered at 0, side 1) for box-based GPU effect occluders.
	occluder_cube: MeshSlice,
	inserts_since_prune: u32,
}

/// Shared vertex + index megabuffer holding all static meshes for GPU-driven indirect draws.
pub struct GeometryMegabuffer {
	inner: Mutex<Option<MegabufferInner>>,
}

impl Default for GeometryMegabuffer {
	fn default() -> Self {
		Self::new()
	}
}

impl GeometryMegabuffer {
	pub fn new() -> Self {
		Self { inner: Mutex::new(None) }
	}

	fn ensure_init<'a>(guard: &'a mut Option<MegabufferInner>, gpu: &Gpu) -> &'a mut MegabufferInner {
		guard.get_or_insert_with(|| {
			let vertex_bytes = INITIAL_VERTEX_CAPACITY as u64 * std::mem::size_of::<Vertex>() as u64;
			let index_bytes = INITIAL_INDEX_CAPACITY as u64 * std::mem::size_of::<u32>() as u64;
			let vertex_buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
				label: Some("megabuffer vertices"),
				size: vertex_bytes,
				usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
				mapped_at_creation: false,
			});
			let index_buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
				label: Some("megabuffer indices"),
				size: index_bytes,
				usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
				mapped_at_creation: false,
			});
			if super::gpu::sync_queue_writes_enabled() {
				let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("megabuffer init clear") });
				encoder.clear_buffer(&vertex_buffer, 0, None);
				encoder.clear_buffer(&index_buffer, 0, None);
				gpu.submit([encoder.finish()]);
			}
			let mut inner = MegabufferInner {
				vertex_buffer,
				index_buffer,
				vertex_alloc: RangeAllocator::new(INITIAL_VERTEX_CAPACITY),
				index_alloc: RangeAllocator::new(INITIAL_INDEX_CAPACITY),
				slices: HashMap::default(),
				occluder_cube: MeshSlice { vertex_offset: 0, vertex_count: 0, index_offset: 0, index_count: 0, lod0_positions: 0 },
				inserts_since_prune: 0,
			};
			// Reserve the unit cube (matching cost::cull::block_triangles winding) at offset 0.
			let cube = occluder_unit_cube();
			inner.occluder_cube = Self::upload_raw(&mut inner, gpu, &cube.0, &cube.1, 0).expect("initial megabuffer holds unit cube");
			inner
		})
	}

	fn upload_raw(inner: &mut MegabufferInner, gpu: &Gpu, vertices: &[Vertex], indices: &[u32], lod0_positions: u32) -> Option<MeshSlice> {
		let v_count = u32::try_from(vertices.len()).ok()?;
		let i_count = u32::try_from(indices.len()).ok()?;
		if v_count == 0 || i_count == 0 {
			return None;
		}
		// Keep vertex offsets safely within i32::MAX for DrawIndexedIndirectArgs::base_vertex.
		let max_buffer = gpu.device.limits().max_buffer_size;
		let v_stride = std::mem::size_of::<Vertex>() as u64;
		let max_verts = ((max_buffer / v_stride).min(i32::MAX as u64)) as u32;
		let max_indices = ((max_buffer / 4).min(u32::MAX as u64)) as u32;

		let v_off = match inner.vertex_alloc.alloc(v_count) {
			Some(off) => off,
			None => {
				Self::prune_inner(inner);
				match inner.vertex_alloc.alloc(v_count) {
					Some(off) => off,
					None => {
						let needed = inner.vertex_alloc.capacity().saturating_add(v_count);
						let new_cap = needed.next_power_of_two().min(max_verts);
						if new_cap < needed {
							return None;
						}
						Self::grow_vertices(inner, gpu, new_cap);
						inner.vertex_alloc.alloc(v_count)?
					}
				}
			}
		};
		let i_off = match inner.index_alloc.alloc(i_count) {
			Some(off) => off,
			None => {
				Self::prune_inner(inner);
				match inner.index_alloc.alloc(i_count) {
					Some(off) => off,
					None => {
						let needed = inner.index_alloc.capacity().saturating_add(i_count);
						let new_cap = needed.next_power_of_two().min(max_indices);
						if new_cap < needed {
							inner.vertex_alloc.free(v_off, v_count);
							return None;
						}
						Self::grow_indices(inner, gpu, new_cap);
						match inner.index_alloc.alloc(i_count) {
							Some(off) => off,
							None => {
								inner.vertex_alloc.free(v_off, v_count);
								return None;
							}
						}
					}
				}
			}
		};
		let v_bytes = bytemuck::cast_slice(vertices);
		let i_bytes = bytemuck::cast_slice(indices);
		gpu.write_buffer(&inner.vertex_buffer, v_off as u64 * v_stride, v_bytes);
		gpu.write_buffer(&inner.index_buffer, i_off as u64 * 4, i_bytes);
		gpu.uploaded((v_bytes.len() + i_bytes.len()) as u64);
		Some(MeshSlice { vertex_offset: v_off, vertex_count: v_count, index_offset: i_off, index_count: i_count, lod0_positions })
	}

	fn grow_vertices(inner: &mut MegabufferInner, gpu: &Gpu, new_capacity: u32) {
		let stride = std::mem::size_of::<Vertex>() as u64;
		let old_bytes = inner.vertex_alloc.capacity() as u64 * stride;
		let new_buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("megabuffer vertices"),
			size: new_capacity as u64 * stride,
			usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
			mapped_at_creation: false,
		});
		let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("megabuffer grow vertices") });
		encoder.copy_buffer_to_buffer(&inner.vertex_buffer, 0, &new_buf, 0, old_bytes);
		if super::gpu::sync_queue_writes_enabled() {
			encoder.clear_buffer(&new_buf, old_bytes, None);
		}
		gpu.submit([encoder.finish()]);
		inner.vertex_buffer = new_buf;
		inner.vertex_alloc.grow(new_capacity);
	}

	fn grow_indices(inner: &mut MegabufferInner, gpu: &Gpu, new_capacity: u32) {
		let old_bytes = inner.index_alloc.capacity() as u64 * 4;
		let new_buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("megabuffer indices"),
			size: new_capacity as u64 * 4,
			usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
			mapped_at_creation: false,
		});
		let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("megabuffer grow indices") });
		encoder.copy_buffer_to_buffer(&inner.index_buffer, 0, &new_buf, 0, old_bytes);
		if super::gpu::sync_queue_writes_enabled() {
			encoder.clear_buffer(&new_buf, old_bytes, None);
		}
		gpu.submit([encoder.finish()]);
		inner.index_buffer = new_buf;
		inner.index_alloc.grow(new_capacity);
	}

	fn prune_inner(inner: &mut MegabufferInner) {
		inner.slices.retain(|_, (weak, slice)| {
			if weak.strong_count() > 0 {
				true
			} else {
				inner.vertex_alloc.free(slice.vertex_offset, slice.vertex_count);
				inner.index_alloc.free(slice.index_offset, slice.index_count);
				false
			}
		});
		inner.inserts_since_prune = 0;
	}

	/// Registers `mesh` into the megabuffer alongside its `GpuMesh` handle.
	/// `lod0_positions` is the distinct LOD0 vertex position count (0 for primitives / non-occluders).
	pub fn register(&self, gpu: &Gpu, handle: &Arc<GpuMesh>, cpu: &CpuMesh, lod0_positions: u32) -> Option<MeshSlice> {
		let key = Arc::as_ptr(handle) as usize;
		let mut guard = self.inner.lock();
		let inner = Self::ensure_init(&mut guard, gpu);
		if let Some((weak, slice)) = inner.slices.get(&key)
			&& weak.strong_count() > 0
		{
			return Some(*slice);
		}
		inner.inserts_since_prune += 1;
		if inner.inserts_since_prune >= 64 {
			Self::prune_inner(inner);
		}
		let slice = Self::upload_raw(inner, gpu, &cpu.vertices, &cpu.indices, lod0_positions)?;
		inner.slices.insert(key, (Arc::downgrade(handle), slice));
		Some(slice)
	}

	/// Looks up a registered mesh's megabuffer slice.
	pub fn get(&self, handle: &Arc<GpuMesh>) -> Option<MeshSlice> {
		let key = Arc::as_ptr(handle) as usize;
		let guard = self.inner.lock();
		let inner = guard.as_ref()?;
		let (weak, slice) = inner.slices.get(&key)?;
		(weak.strong_count() > 0).then_some(*slice)
	}

	/// Returns cloned handles to the current vertex buffer, index buffer, and occluder unit-cube slice.
	pub fn buffers(&self, gpu: &Gpu) -> (wgpu::Buffer, wgpu::Buffer, MeshSlice) {
		let mut guard = self.inner.lock();
		let inner = Self::ensure_init(&mut guard, gpu);
		(inner.vertex_buffer.clone(), inner.index_buffer.clone(), inner.occluder_cube)
	}

	/// Reclaims slices whose `GpuMesh` handles have been dropped.
	pub fn prune(&self) {
		let mut guard = self.inner.lock();
		if let Some(inner) = guard.as_mut() {
			Self::prune_inner(inner);
		}
	}

}

/// Unit cube `[-0.5, 0.5]^3` with the exact same 12 triangles and outward CCW winding as
/// `crate::cost::cull::block_triangles`.
fn occluder_unit_cube() -> (Vec<Vertex>, Vec<u32>) {
	use crate::cost::cull::{FACES, box_corners};
	let vertices: Vec<Vertex> = box_corners(&glam::Affine3A::IDENTITY, glam::Vec3::ONE).iter().map(|corner| Vertex { position: corner.to_array(), normal: [0.0, 1.0, 0.0], uv: [0.0; 2], tangent: [1.0, 0.0, 0.0, 1.0], color: [255; 4] }).collect();
	let mut indices = Vec::with_capacity(36);
	for face in FACES.map(|face| face.map(|corner| corner as u32)) {
		indices.extend_from_slice(&[face[0], face[1], face[2], face[0], face[2], face[3]]);
	}
	(vertices, indices)
}

/// GPU storage-buffer representation of one material for bindless shading (`mesh.wgsl`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable, PartialEq, Eq)]
pub struct BindlessMaterial {
	/// Texture array indices: color, normal, metalness, roughness.
	pub tex0: [u32; 4],
	/// x: emissive texture array index, y: clamped sampler (0 repeat, 1 clamp), z/w: unused.
	pub tex1: [u32; 4],
	/// Full map dimensions as f32 bits: xy color, zw normal; xy metalness, zw roughness; xy emissive.
	pub sizes: [[u32; 4]; 3],
	/// Residency feedback slots: color, normal, metalness, roughness; emissive.
	pub ids: [[u32; 4]; 2],
}

/// `R_OBJECT_BINDLESS_PRUNE=0` disables pruning dead texture views and material slots from
/// `BindlessTable` on `Renderer::trim`, `release_idle`, and `release_assets` (kill switch).
pub(super) fn bindless_prune_enabled() -> bool {
	static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ENABLED.get_or_init(|| std::env::var("R_OBJECT_BINDLESS_PRUNE").as_deref() != Ok("0"))
}

/// Bindless texture descriptor array + material table, cached across frames when unchanged.
pub struct BindlessTable {
	pub capacity: u32,
	pub partially_bound: bool,
	color_only: bool,
	inner: Mutex<BindlessInner>,
}

struct BindlessInner {
	/// Slot 0..3 are white/normal/black fallbacks; dynamic slots hold active TextureViews.
	views: Vec<wgpu::TextureView>,
	/// Map from `Arc::as_ptr(tex) as usize` to `(slot, base)` so mip promotions update in place.
	tex_slots: HashMap<usize, (u32, u32)>,
	/// Weak guards for dynamic texture slots (`slot - FIRST_DYNAMIC_TEXTURE_SLOT`).
	tex_guards: Vec<Option<(Weak<GpuTexture>, usize)>>,
	free_tex_slots: Vec<u32>,
	/// Material descriptors indexed by `material_id`.
	materials: Vec<BindlessMaterial>,
	/// Map from `Arc::as_ptr(material) as usize` to `(Weak<MaterialBinding>, material_id, [base; 5])`.
	mat_slots: HashMap<usize, (Weak<super::MaterialBinding>, u32, [u32; 5])>,
	free_mat_slots: Vec<u32>,
	materials_buffer: Option<wgpu::Buffer>,
	materials_capacity: usize,
	materials_dirty: bool,
	views_dirty: bool,
	cached_group: Option<(wgpu::Buffer, wgpu::Buffer, wgpu::BindGroup)>,
}

impl BindlessTable {
	pub fn new(capacity: u32, partially_bound: bool, color_only: bool, white: wgpu::TextureView, normal: wgpu::TextureView, black: wgpu::TextureView) -> Self {
		let views = vec![white, normal, black];
		Self {
			capacity: capacity.max(FIRST_DYNAMIC_TEXTURE_SLOT + 1),
			partially_bound,
			color_only,
			inner: Mutex::new(BindlessInner {
				views,
				tex_slots: HashMap::default(),
				tex_guards: Vec::new(),
				free_tex_slots: Vec::new(),
				materials: Vec::new(),
				mat_slots: HashMap::default(),
				free_mat_slots: Vec::new(),
				materials_buffer: None,
				materials_capacity: 0,
				materials_dirty: true,
				views_dirty: true,
				cached_group: None,
			}),
		}
	}

	fn alloc_texture_slot(inner: &mut BindlessInner, capacity: u32, tex: &Arc<GpuTexture>, base: u32, view: wgpu::TextureView) -> Option<u32> {
		let ptr = Arc::as_ptr(tex) as usize;
		// (the slot's guard keeps the address taken: this entry is this texture's)
		if let Some(&(slot, old_base)) = inner.tex_slots.get(&ptr) {
			if old_base != base {
				inner.views[slot as usize] = view;
				inner.tex_slots.insert(ptr, (slot, base));
				inner.views_dirty = true;
			}
			return Some(slot);
		}
		if let Some(slot) = inner.free_tex_slots.pop() {
			let dyn_idx = (slot - FIRST_DYNAMIC_TEXTURE_SLOT) as usize;
			inner.views[slot as usize] = view;
			inner.tex_guards[dyn_idx] = Some((Arc::downgrade(tex), ptr));
			inner.tex_slots.insert(ptr, (slot, base));
			inner.views_dirty = true;
			return Some(slot);
		}
		if (inner.views.len() as u32) < capacity {
			let slot = inner.views.len() as u32;
			inner.views.push(view);
			inner.tex_guards.push(Some((Arc::downgrade(tex), ptr)));
			inner.tex_slots.insert(ptr, (slot, base));
			inner.views_dirty = true;
			return Some(slot);
		}
		// Reclaim dead texture slots before giving up.
		let fallback = inner.views[SLOT_WHITE as usize].clone();
		for (dyn_idx, guard) in inner.tex_guards.iter_mut().enumerate() {
			if let Some((weak, old_ptr)) = guard.as_ref()
				&& weak.strong_count() == 0
			{
				let slot = FIRST_DYNAMIC_TEXTURE_SLOT + dyn_idx as u32;
				inner.tex_slots.remove(old_ptr);
				inner.views[slot as usize] = fallback.clone();
				*guard = None;
				inner.free_tex_slots.push(slot);
			}
		}
		let slot = inner.free_tex_slots.pop()?;
		let dyn_idx = (slot - FIRST_DYNAMIC_TEXTURE_SLOT) as usize;
		inner.views[slot as usize] = view;
		inner.tex_guards[dyn_idx] = Some((Arc::downgrade(tex), ptr));
		inner.tex_slots.insert(ptr, (slot, base));
		inner.views_dirty = true;
		Some(slot)
	}

	/// Registers or updates a material's textures and info, returning its `material_id` in `bindless_materials`.
	pub fn register_material(
		&self,
		material: &Arc<super::MaterialBinding>,
	) -> Option<u32> {
		let material_ptr = Arc::as_ptr(material) as usize;
		let maps = &material.maps;
		let clamped = material.clamped;
		let fallbacks = [SLOT_WHITE, SLOT_NORMAL, SLOT_BLACK, SLOT_WHITE, SLOT_BLACK];
		let map_limit = if self.color_only { 1 } else { 5 };
		let held: [Option<super::resources::Held>; 5] = std::array::from_fn(|i| if i < map_limit { maps[i].as_ref().and_then(|m| m.held()) } else { None });
		let bases = held.each_ref().map(|h| h.as_ref().map_or(u32::MAX, |h| h.base));
		let mut inner = self.inner.lock();
		if let Some((weak, id, prev_bases)) = inner.mat_slots.get(&material_ptr)
			&& weak.strong_count() > 0
			&& *prev_bases == bases
		{
			return Some(*id);
		}
		let mut tex_indices = fallbacks;
		for i in 0..map_limit {
			tex_indices[i] = match (&maps[i], &held[i]) {
				(Some(tex), Some(h)) => Self::alloc_texture_slot(&mut inner, self.capacity, tex, h.base, h.view.clone())?,
				_ => fallbacks[i],
			};
		}
		let mut sizes = [[0u32; 4]; 3];
		let mut ids = [[0u32; 4]; 2];
		for (i, map) in maps.iter().enumerate() {
			let (w, h, id) = map.as_ref().map_or((1.0f32, 1.0f32, 0), |m| (m.width as f32, m.height as f32, m.id));
			let word = i * 2;
			sizes[word / 4][word % 4] = w.to_bits();
			sizes[(word + 1) / 4][(word + 1) % 4] = h.to_bits();
			ids[i / 4][i % 4] = id;
		}
		let desc = BindlessMaterial {
			tex0: [tex_indices[0], tex_indices[1], tex_indices[2], tex_indices[3]],
			tex1: [tex_indices[4], u32::from(clamped), 0, 0],
			sizes,
			ids,
		};
		let id = if let Some((weak, id, prev_bases)) = inner.mat_slots.get_mut(&material_ptr) {
			*weak = Arc::downgrade(material);
			*prev_bases = bases;
			let id = *id;
			inner.materials[id as usize] = desc;
			id
		} else {
			if inner.mat_slots.len() > 2048 && inner.free_mat_slots.is_empty() {
				let mut dead = Vec::new();
				inner.mat_slots.retain(|_, (weak, slot, _)| {
					if weak.strong_count() > 0 {
						true
					} else {
						dead.push(*slot);
						false
					}
				});
				inner.free_mat_slots.extend(dead);
			}
			let id = if let Some(reused) = inner.free_mat_slots.pop() {
				inner.materials[reused as usize] = desc;
				reused
			} else {
				let id = inner.materials.len() as u32;
				inner.materials.push(desc);
				id
			};
			inner.mat_slots.insert(material_ptr, (Arc::downgrade(material), id, bases));
			id
		};
		inner.materials_dirty = true;
		Some(id)
	}

	/// Releases `wgpu::TextureView` handles and material slots whose owning `GpuTexture` /
	/// `MaterialBinding` have been dropped, dropping `cached_group` so evicted textures actually
	/// free VRAM instead of staying pinned until all `capacity` bindless slots fill up.
	pub fn prune(&self) -> usize {
		let mut guard = self.inner.lock();
		let inner = &mut *guard;
		let fallback = inner.views[SLOT_WHITE as usize].clone();
		let mut reclaimed = 0usize;
		for (dyn_idx, slot_guard) in inner.tex_guards.iter_mut().enumerate() {
			if let Some((weak, old_ptr)) = slot_guard.as_ref()
				&& weak.strong_count() == 0
			{
				let slot = FIRST_DYNAMIC_TEXTURE_SLOT + dyn_idx as u32;
				inner.tex_slots.remove(old_ptr);
				inner.views[slot as usize] = fallback.clone();
				*slot_guard = None;
				inner.free_tex_slots.push(slot);
				reclaimed += 1;
			}
		}
		let mut dead_mats = Vec::new();
		inner.mat_slots.retain(|_, (weak, id, _)| {
			if weak.strong_count() == 0 {
				dead_mats.push(*id);
				false
			} else {
				true
			}
		});
		if !dead_mats.is_empty() {
			inner.free_mat_slots.extend(dead_mats);
		}
		if reclaimed > 0 {
			inner.views_dirty = true;
			inner.cached_group = None;
		}
		reclaimed
	}

	/// Re-checks live registered materials when residency promotes texture mip levels.
	/// Returns `false` only if texture slots overflow `self.capacity`.
	pub fn refresh_materials(&self) -> bool {
		let mut inner = self.inner.lock();
		let fallbacks = [SLOT_WHITE, SLOT_NORMAL, SLOT_BLACK, SLOT_WHITE, SLOT_BLACK];
		let live: Vec<(usize, Arc<super::MaterialBinding>, u32, [u32; 5])> = inner
			.mat_slots
			.iter()
			.filter_map(|(&ptr, (weak, id, bases))| weak.upgrade().map(|m| (ptr, m, *id, *bases)))
			.collect();
		let map_limit = if self.color_only { 1 } else { 5 };
		for (ptr, mat, id, prev_bases) in live {
			let held: [Option<super::resources::Held>; 5] = std::array::from_fn(|i| if i < map_limit { mat.maps[i].as_ref().and_then(|m| m.held()) } else { None });
			let bases = held.each_ref().map(|h| h.as_ref().map_or(u32::MAX, |h| h.base));
			if bases == prev_bases {
				continue;
			}
			let mut tex_indices = fallbacks;
			for i in 0..map_limit {
				tex_indices[i] = match (&mat.maps[i], &held[i]) {
					(Some(tex), Some(h)) => match Self::alloc_texture_slot(&mut inner, self.capacity, tex, h.base, h.view.clone()) {
						Some(slot) => slot,
						None => return false,
					},
					_ => fallbacks[i],
				};
			}
			inner.materials[id as usize].tex0 = [tex_indices[0], tex_indices[1], tex_indices[2], tex_indices[3]];
			inner.materials[id as usize].tex1[0] = tex_indices[4];
			if let Some((_, _, slot_bases)) = inner.mat_slots.get_mut(&ptr) {
				*slot_bases = bases;
			}
			inner.materials_dirty = true;
		}
		true
	}

	/// Ensures the GPU material buffer and texture-array bind group are up to date, returning the
	/// cached bind group (rebuilt only when texture slots, materials buffer, or `instance_materials` change).
	/// `samplers` holds `[material_repeat, material_clamped, own_repeat, own_clamped]`.
	pub fn bind_group(&self, gpu: &Gpu, layout: &wgpu::BindGroupLayout, instance_materials: &wgpu::Buffer, samplers: [&wgpu::Sampler; 4]) -> wgpu::BindGroup {
		let mut inner = self.inner.lock();
		let needed = inner.materials.len().max(1);
		if inner.materials_buffer.is_none() || needed > inner.materials_capacity {
			let cap = needed.next_power_of_two().max(64);
			inner.materials_buffer = Some(gpu.device.create_buffer(&wgpu::BufferDescriptor {
				label: Some("bindless materials"),
				size: (cap * std::mem::size_of::<BindlessMaterial>()) as u64,
				usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
				mapped_at_creation: false,
			}));
			inner.materials_capacity = cap;
			inner.materials_dirty = true;
			inner.cached_group = None;
		}
		if inner.materials_dirty {
			let buf = inner.materials_buffer.as_ref().expect("materials buffer");
			if !inner.materials.is_empty() {
				gpu.write_buffer(buf, 0, bytemuck::cast_slice(&inner.materials));
			}
			inner.materials_dirty = false;
		}
		if inner.views_dirty {
			inner.views_dirty = false;
			inner.cached_group = None;
		}
		let mats_buf = inner.materials_buffer.as_ref().expect("materials buffer");
		if let Some((c_mats, c_inst, bg)) = &inner.cached_group
			&& c_mats == mats_buf
			&& c_inst == instance_materials
		{
			return bg.clone();
		}
		let views_len = if self.partially_bound { inner.views.len() } else { self.capacity as usize };
		let mut refs: Vec<&wgpu::TextureView> = Vec::with_capacity(views_len);
		for v in &inner.views {
			refs.push(v);
		}
		while refs.len() < views_len {
			refs.push(&inner.views[SLOT_WHITE as usize]);
		}
		let bg = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("bindless material table"),
			layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureViewArray(&refs) },
				wgpu::BindGroupEntry { binding: 1, resource: mats_buf.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 2, resource: instance_materials.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(samplers[0]) },
				wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(samplers[1]) },
				wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::Sampler(samplers[2]) },
				wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(samplers[3]) },
			],
		});
		let mats_clone = mats_buf.clone();
		inner.cached_group = Some((mats_clone, instance_materials.clone(), bg.clone()));
		bg
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// 10,000 randomized alloc/free churn cycles verifying zero overlaps, coalescing, bounded
	/// fragmentation, and complete reclaim when everything is freed.
	#[test]
	fn range_allocator_10k_churn_cycles() {
		let mut alloc = RangeAllocator::new(65_536);
		let mut live: Vec<(u32, u32)> = Vec::new();
		let mut seed = 0x9E37_79B9_7F4A_7C15u64;
		let mut next = || {
			seed ^= seed << 13;
			seed ^= seed >> 7;
			seed ^= seed << 17;
			seed
		};
		let mut max_blocks = 0usize;
		let mut peak_used = 0u32;
		for _ in 0..10_000 {
			let do_alloc = live.is_empty() || (next() % 100 < 55 && alloc.used() < alloc.capacity() * 3 / 4);
			if do_alloc {
				let len = ((next() % 512) + 1) as u32;
				let off = match alloc.alloc(len) {
					Some(off) => off,
					None => {
						let new_cap = (alloc.capacity() + len).next_power_of_two();
						alloc.grow(new_cap);
						alloc.alloc(len).expect("fits after grow")
					}
				};
				// Verify no overlap with any live allocation.
				for &(ls, ll) in &live {
					assert!(off + len <= ls || ls + ll <= off, "overlap [{off}, {}) vs [{ls}, {})", off + len, ls + ll);
				}
				live.push((off, len));
				peak_used = peak_used.max(alloc.used());
			} else {
				let idx = (next() as usize) % live.len();
				let (off, len) = live.swap_remove(idx);
				alloc.free(off, len);
			}
			max_blocks = max_blocks.max(alloc.free_blocks());
		}
		// Free everything and confirm complete coalescing into a single free block.
		for (off, len) in live.drain(..) {
			alloc.free(off, len);
		}
		assert_eq!(alloc.used(), 0);
		assert_eq!(alloc.free_blocks(), 1);
		assert_eq!(alloc.free[0], (0, alloc.capacity()));
		assert!(peak_used > 10_000 && max_blocks < 2000, "peak_used={peak_used}, max_blocks={max_blocks}");
	}

	#[test]
	fn bindless_table_prune_reclaims_dead_and_preserves_live_slots() {
		let gpu = super::super::test_gpu();
		let dummy = || {
			let tex = gpu.device.create_texture(&wgpu::TextureDescriptor {
				label: Some("bindless-prune-test"),
				size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
				mip_level_count: 1,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format: wgpu::TextureFormat::Rgba8Unorm,
				usage: wgpu::TextureUsages::TEXTURE_BINDING,
				view_formats: &[],
			});
			tex.create_view(&wgpu::TextureViewDescriptor::default())
		};
		let empty_layout = gpu.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &[] });
		let make_mat = |tex: Arc<GpuTexture>| {
			let info = gpu.device.create_buffer(&wgpu::BufferDescriptor {
				label: None,
				size: 64,
				usage: wgpu::BufferUsages::UNIFORM,
				mapped_at_creation: false,
			});
			let feedback = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &empty_layout, entries: &[] });
			Arc::new(super::super::MaterialBinding {
				maps: [Some(tex), None, None, None, None],
				clamped: false,
				info,
				feedback,
				group: parking_lot::Mutex::new(None),
			})
		};
		let table = BindlessTable::new(16, true, false, dummy(), dummy(), dummy());
		let image = r_object_image::Image::from_rgba8(4, 4, vec![255; 4 * 4 * 4]);
		let tex_live = Arc::new(GpuTexture::upload(&gpu, "live", &image, super::super::texels::TextureUse::Color).unwrap());
		let tex_dead = Arc::new(GpuTexture::upload(&gpu, "dead", &image, super::super::texels::TextureUse::Color).unwrap());
		let mat_live = make_mat(tex_live.clone());
		let mat_dead = make_mat(tex_dead.clone());
		let live_id = table.register_material(&mat_live).expect("live material");
		let dead_id = table.register_material(&mat_dead).expect("dead material");
		let live_tex_slot = table.inner.lock().materials[live_id as usize].tex0[0];
		let dead_tex_slot = table.inner.lock().materials[dead_id as usize].tex0[0];
		assert_ne!(live_id, dead_id);
		assert_ne!(live_tex_slot, dead_tex_slot);

		assert_eq!(table.prune(), 0, "live texture and material slots stay pinned");
		drop(mat_dead);
		drop(tex_dead);
		assert_eq!(table.prune(), 1, "dropped texture slot is reclaimed and its TextureView released");
		{
			let inner = table.inner.lock();
			assert_eq!(inner.tex_slots.len(), 1, "live texture stays registered");
			assert_eq!(inner.tex_slots.get(&(Arc::as_ptr(&tex_live) as usize)).map(|&(slot, _)| slot), Some(live_tex_slot));
			assert_eq!(inner.free_tex_slots, vec![dead_tex_slot]);
			assert_eq!(inner.free_mat_slots, vec![dead_id]);
			assert!(inner.cached_group.is_none());
		}
		// Live material keeps its exact ID and texture slot across prune.
		assert_eq!(table.register_material(&mat_live), Some(live_id));
		assert_eq!(table.inner.lock().materials[live_id as usize].tex0[0], live_tex_slot);

		// A new material reuses both reclaimed slots cleanly.
		let tex_reused = Arc::new(GpuTexture::upload(&gpu, "reused", &image, super::super::texels::TextureUse::Color).unwrap());
		let mat_reused = make_mat(tex_reused.clone());
		let reused_id = table.register_material(&mat_reused).expect("reused material");
		assert_eq!(reused_id, dead_id);
		assert_eq!(table.inner.lock().materials[reused_id as usize].tex0[0], dead_tex_slot);
	}

	/// Concurrent `GeometryMegabuffer::register` (background prefetch/streaming calling
	/// `queue.write_buffer` on a freshly grown megabuffer) and `Gpu::submit` (render thread
	/// binding the full megabuffer slice) must never lose or zero out uploaded mesh vertices/indices.
	#[test]
	fn concurrent_register_and_submit_preserves_mesh_data() {
		use std::sync::atomic::{AtomicBool, Ordering};
		let gpu = super::super::test_gpu();

		// Build 512 distinct static meshes (~600 verts, 1800 indices each) so total vertices exceed
		// 300k and indices exceed 900k (triggering 4+ grow_vertices and 3+ grow_indices doublings).
		let meshes: Vec<(Arc<GpuMesh>, CpuMesh)> = (1u32..=512)
			.map(|id| {
				let v_count = 600usize;
				let i_count = 1800usize;
				let vertices: Vec<Vertex> = (0..v_count)
					.map(|v| Vertex {
						position: [id as f32, (v + 1) as f32, 42.5],
						normal: [0.0, 1.0, 0.0],
						uv: [0.25, 0.75],
						tangent: [1.0, 0.0, 0.0, 1.0],
						color: [255, 128, 64, 255],
					})
					.collect();
				let indices: Vec<u32> = (0..i_count).map(|i| ((i as u32) % (v_count as u32)) + 1).collect();
				let cpu = CpuMesh {
					vertices,
					indices,
					lods: std::iter::once(0..i_count as u32).collect(),
					high_quality: 0,
					bounds: (glam::Vec3::ZERO, glam::Vec3::ONE),
				};
				let gpu_mesh = Arc::new(GpuMesh::upload(&gpu, "repro", &cpu));
				(gpu_mesh, cpu)
			})
			.collect();

		for round in 0..5 {
			let mega = Arc::new(GeometryMegabuffer::new());
			let _ = mega.buffers(&gpu);
			let done = Arc::new(AtomicBool::new(false));
			let slices: Arc<Mutex<Vec<(u32, MeshSlice)>>> = Arc::new(Mutex::new(Vec::with_capacity(meshes.len())));

			std::thread::scope(|outer| {
				let gpu_ref = &gpu;
				let mega_ref = &mega;
				let done_ref = &done;
				let submitter = outer.spawn(move || {
					let dummy_textures: Vec<wgpu::Texture> = (0..16)
						.map(|_| {
							gpu_ref.device.create_texture(&wgpu::TextureDescriptor {
								label: Some("repro-dummy"),
								size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
								mip_level_count: 1,
								sample_count: 1,
								dimension: wgpu::TextureDimension::D2,
								format: wgpu::TextureFormat::Rgba8Unorm,
								usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
								view_formats: &[],
							})
						})
						.collect();
					let mut sink_v = gpu_ref.device.create_buffer(&wgpu::BufferDescriptor {
						label: Some("repro-sink-v"),
						size: 4,
						usage: wgpu::BufferUsages::COPY_DST,
						mapped_at_creation: false,
					});
					let mut sink_i = gpu_ref.device.create_buffer(&wgpu::BufferDescriptor {
						label: Some("repro-sink-i"),
						size: 4,
						usage: wgpu::BufferUsages::COPY_DST,
						mapped_at_creation: false,
					});
					let mut iter = 0usize;
					while !done_ref.load(Ordering::Relaxed) {
						let (vb, ib, _) = mega_ref.buffers(gpu_ref);
						if sink_v.size() < vb.size() {
							sink_v = gpu_ref.device.create_buffer(&wgpu::BufferDescriptor {
								label: Some("repro-sink-v"),
								size: vb.size(),
								usage: wgpu::BufferUsages::COPY_DST,
								mapped_at_creation: false,
							});
						}
						if sink_i.size() < ib.size() {
							sink_i = gpu_ref.device.create_buffer(&wgpu::BufferDescriptor {
								label: Some("repro-sink-i"),
								size: ib.size(),
								usage: wgpu::BufferUsages::COPY_DST,
								mapped_at_creation: false,
							});
						}
						let mut enc = gpu_ref.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("repro-view") });
						enc.copy_buffer_to_buffer(&vb, 0, &sink_v, 0, vb.size());
						enc.copy_buffer_to_buffer(&ib, 0, &sink_i, 0, ib.size());
						let tex = &dummy_textures[iter % dummy_textures.len()];
						let view = tex.create_view(&Default::default());
						{
							let _pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
								label: Some("repro-pass"),
								color_attachments: &[Some(wgpu::RenderPassColorAttachment {
									view: &view,
									depth_slice: None,
									resolve_target: None,
									ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
								})],
								depth_stencil_attachment: None,
								timestamp_writes: None,
								occlusion_query_set: None,
							});
						}
						let sub = gpu_ref.submit([enc.finish()]);
						if iter.is_multiple_of(16) {
							let _ = gpu_ref.wait_for(sub);
						}
						iter += 1;
					}
					iter
				});

				std::thread::scope(|loaders| {
					for chunk in meshes.chunks(128) {
						let gpu_ref = &gpu;
						let mega_ref = &mega;
						let slices_ref = &slices;
						loaders.spawn(move || {
							for (handle, cpu) in chunk {
								let id = cpu.vertices[0].position[0] as u32;
								let slice = mega_ref.register(gpu_ref, handle, cpu, 0).expect("register");
								slices_ref.lock().push((id, slice));
							}
						});
					}
				});
				done.store(true, Ordering::Relaxed);
				let _submits = submitter.join().expect("submitter");
			});

			let (vb, ib, _) = mega.buffers(&gpu);
			let read_v = gpu.device.create_buffer(&wgpu::BufferDescriptor {
				label: Some("repro-read-v"),
				size: vb.size(),
				usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
				mapped_at_creation: false,
			});
			let read_i = gpu.device.create_buffer(&wgpu::BufferDescriptor {
				label: Some("repro-read-i"),
				size: ib.size(),
				usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
				mapped_at_creation: false,
			});
			let mut enc = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("repro-readback") });
			enc.copy_buffer_to_buffer(&vb, 0, &read_v, 0, vb.size());
			enc.copy_buffer_to_buffer(&ib, 0, &read_i, 0, ib.size());
			let sub = gpu.submit([enc.finish()]);
			let (tx_v, rx_v) = std::sync::mpsc::channel();
			let (tx_i, rx_i) = std::sync::mpsc::channel();
			read_v.slice(..).map_async(wgpu::MapMode::Read, move |r| { let _ = tx_v.send(r); });
			read_i.slice(..).map_async(wgpu::MapMode::Read, move |r| { let _ = tx_i.send(r); });
			gpu.wait_mapped(sub, &rx_v).unwrap().unwrap();
			gpu.wait_mapped(sub, &rx_i).unwrap().unwrap();
			let v_mapped = read_v.slice(..).get_mapped_range();
			let i_mapped = read_i.slice(..).get_mapped_range();
			let all_verts: &[Vertex] = bytemuck::cast_slice(&v_mapped);
			let all_indices: &[u32] = bytemuck::cast_slice(&i_mapped);

			let mut zeroed_verts = 0usize;
			let mut zeroed_indices = 0usize;
			let mut bad_examples = Vec::new();
			for &(id, slice) in slices.lock().iter() {
				let v0 = all_verts[slice.vertex_offset as usize];
				let i0 = all_indices[slice.index_offset as usize];
				if v0.position != [id as f32, 1.0, 42.5] {
					zeroed_verts += 1;
					if bad_examples.len() < 10 {
						bad_examples.push(format!("round {round} mesh {id} v_off={} got pos={:?}", slice.vertex_offset, v0.position));
					}
				}
				if i0 != 1 {
					zeroed_indices += 1;
					if bad_examples.len() < 10 {
						bad_examples.push(format!("round {round} mesh {id} i_off={} got idx0={i0}", slice.index_offset));
					}
				}
			}
			drop(v_mapped);
			drop(i_mapped);
			read_v.unmap();
			read_i.unmap();
			assert_eq!(
				(zeroed_verts, zeroed_indices),
				(0, 0),
				"round {round}: megabuffer lost data under concurrent register+submit: zeroed_verts={zeroed_verts}, zeroed_indices={zeroed_indices}, examples={bad_examples:?}"
			);
		}
	}
}
