//! A live clip's persistent GPU `InstanceData` buffer, with a dirty bitset and coalesced range upload,
//! and an incremental 128x64x128 cluster-box spatial index matching `culling::cluster_boxes` bit-for-bit.

use std::collections::HashMap;
use std::ops::Range;

use bytemuck::Zeroable;
use glam::{IVec3, Mat4, Vec3};

use super::InstanceData;
use super::culling::CLUSTER_CELL;
use super::gpu::Gpu;

/// Dense bitset tracking dirty instances and coalescing them into contiguous upload ranges.
#[derive(Clone, Debug, Default)]
pub struct DirtyBitset {
	words: Vec<u64>,
	any: bool,
}

impl DirtyBitset {
	pub fn is_empty(&self) -> bool {
		!self.any
	}

	pub fn clear(&mut self) {
		if self.any {
			self.words.fill(0);
			self.any = false;
		}
	}

	#[inline]
	pub fn mark(&mut self, index: usize) {
		let word = index >> 6;
		if word >= self.words.len() {
			self.words.resize(word + 1, 0);
		}
		self.words[word] |= 1u64 << (index & 63);
		self.any = true;
	}

	pub fn mark_range(&mut self, range: Range<usize>) {
		if range.is_empty() {
			return;
		}
		let last_word = (range.end - 1) >> 6;
		if last_word >= self.words.len() {
			self.words.resize(last_word + 1, 0);
		}
		let start_word = range.start >> 6;
		let start_bit = range.start & 63;
		let end_bit = range.end & 63;
		if start_word == last_word {
			let hi_mask = if end_bit == 0 { u64::MAX } else { (1u64 << end_bit) - 1 };
			self.words[start_word] |= hi_mask & (u64::MAX << start_bit);
		} else {
			self.words[start_word] |= u64::MAX << start_bit;
			for word in &mut self.words[(start_word + 1)..last_word] {
				*word = u64::MAX;
			}
			self.words[last_word] |= if end_bit == 0 { u64::MAX } else { (1u64 << end_bit) - 1 };
		}
		self.any = true;
	}

	/// Emits contiguous dirty index ranges within `0..len`, merging ranges separated by at most
	/// `max_gap` clean slots to minimize `queue.write_buffer` overhead.
	pub fn coalesced_ranges(&self, len: usize, max_gap: usize, out: &mut Vec<Range<usize>>) {
		out.clear();
		if !self.any || len == 0 {
			return;
		}
		let max_word = len.div_ceil(64).min(self.words.len());
		for (w_idx, &word_raw) in self.words.iter().enumerate().take(max_word) {
			let mut word = word_raw;
			if word == 0 {
				continue;
			}
			let base = w_idx << 6;
			while word != 0 {
				let tz = word.trailing_zeros() as usize;
				let start = base + tz;
				if start >= len {
					return;
				}
				let shifted = word >> tz;
				let run = shifted.trailing_ones() as usize;
				let end = (start + run).min(len);
				if let Some(prev) = out.last_mut()
					&& start <= prev.end.saturating_add(max_gap)
				{
					prev.end = end;
				} else {
					out.push(start..end);
				}
				if tz + run >= 64 {
					break;
				}
				word &= !(((1u64 << run) - 1) << tz);
			}
		}
	}
}

/// Fallback world-spanning box when an instance's inverse is non-finite (matches `culling::cluster_boxes`).
const WORLD_BOX: (Vec3, Vec3) = (Vec3::splat(-1e30), Vec3::splat(1e30));

#[derive(Clone, Copy)]
struct ClusterEntry {
	cell: Option<IVec3>,
	low: Vec3,
	high: Vec3,
}

#[derive(Default)]
struct ClusterCell {
	members: Vec<u32>,
	low: Vec3,
	high: Vec3,
}

#[inline]
fn vec3_bits(v: Vec3) -> [u32; 3] {
	[v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}

#[inline]
fn strictly_inside(entry: ClusterEntry, low: Vec3, high: Vec3) -> bool {
	entry.low.x > low.x && entry.low.y > low.y && entry.low.z > low.z && entry.high.x < high.x && entry.high.y < high.y && entry.high.z < high.z
}

#[inline]
fn within(entry: ClusterEntry, low: Vec3, high: Vec3) -> bool {
	entry.low.x >= low.x && entry.low.y >= low.y && entry.low.z >= low.z && entry.high.x <= high.x && entry.high.y <= high.y && entry.high.z <= high.z
}

/// Incremental 128x64x128 spatial cluster grid producing bit-identical `cluster_low`/`cluster_high`
/// values to `culling::cluster_boxes`, updating only cells touched by dirty instances.
#[derive(Default)]
pub struct ClusterGrid {
	entries: Vec<ClusterEntry>,
	cells: HashMap<IVec3, ClusterCell, foldhash::fast::RandomState>,
}

impl ClusterGrid {
	/// Computes `(cell, low, high)` for one `InstanceData` using the exact formula of `culling::cluster_boxes`.
	#[inline]
	fn box_of(instance: &InstanceData) -> ClusterEntry {
		let projection = Mat4::from_cols_array_2d(&instance.part_inverse).inverse();
		let center = projection.w_axis.truncate();
		let half = (projection.x_axis.truncate().abs() + projection.y_axis.truncate().abs() + projection.z_axis.truncate().abs()) * 0.5;
		let low = center - half;
		let high = center + half;
		if !center.is_finite() || !low.is_finite() || !high.is_finite() {
			return ClusterEntry { cell: None, low: WORLD_BOX.0, high: WORLD_BOX.1 };
		}
		let cell = (center / CLUSTER_CELL).floor().as_ivec3();
		ClusterEntry { cell: Some(cell), low, high }
	}

	/// Rebuilds the entire grid from `instances` and writes `cluster_low`/`cluster_high` into every instance.
	pub(super) fn rebuild(&mut self, instances: &mut [InstanceData]) {
		self.entries.clear();
		self.entries.reserve(instances.len());
		self.cells.clear();
		for (index, instance) in instances.iter().enumerate() {
			let entry = Self::box_of(instance);
			self.entries.push(entry);
			if let Some(cell) = entry.cell {
				self.cells
					.entry(cell)
					.and_modify(|bucket| {
						bucket.members.push(index as u32);
						bucket.low = bucket.low.min(entry.low);
						bucket.high = bucket.high.max(entry.high);
					})
					.or_insert_with(|| ClusterCell { members: vec![index as u32], low: entry.low, high: entry.high });
			}
		}
		for (instance, entry) in instances.iter_mut().zip(&self.entries) {
			let (low, high) = entry.cell.map_or(WORLD_BOX, |cell| {
				let bucket = &self.cells[&cell];
				(bucket.low, bucket.high)
			});
			instance.cluster_low = [low.x, low.y, low.z, 0.0];
			instance.cluster_high = [high.x, high.y, high.z, 0.0];
		}
	}

	/// Incrementally updates only `dirty` instance indices, updating `cluster_low`/`cluster_high`
	/// on affected instances and marking any extra cell peers whose cluster box changed in
	/// `dirty_bits`. Order-independent and bit-for-bit identical to `culling::cluster_boxes`.
	pub(super) fn update_dirty(&mut self, instances: &mut [InstanceData], dirty: &[usize], dirty_bits: &mut DirtyBitset) {
		if self.entries.len() != instances.len() {
			self.rebuild(instances);
			dirty_bits.mark_range(0..instances.len());
			return;
		}
		if dirty.is_empty() {
			return;
		}
		let mut recompute: Vec<IVec3> = Vec::new();
		for &index in dirty {
			let old = self.entries[index];
			let new = Self::box_of(&instances[index]);
			self.entries[index] = new;
			if old.cell == new.cell {
				if let Some(cell) = new.cell {
					let bucket = &self.cells[&cell];
					if (vec3_bits(old.low) == vec3_bits(new.low) && vec3_bits(old.high) == vec3_bits(new.high))
						|| (strictly_inside(old, bucket.low, bucket.high) && within(new, bucket.low, bucket.high))
					{
						instances[index].cluster_low = [bucket.low.x, bucket.low.y, bucket.low.z, 0.0];
						instances[index].cluster_high = [bucket.high.x, bucket.high.y, bucket.high.z, 0.0];
					} else {
						recompute.push(cell);
					}
				} else {
					instances[index].cluster_low = [WORLD_BOX.0.x, WORLD_BOX.0.y, WORLD_BOX.0.z, 0.0];
					instances[index].cluster_high = [WORLD_BOX.1.x, WORLD_BOX.1.y, WORLD_BOX.1.z, 0.0];
				}
			} else {
				if let Some(old_cell) = old.cell
					&& let Some(bucket) = self.cells.get_mut(&old_cell)
				{
					if let Some(pos) = bucket.members.iter().position(|&m| m == index as u32) {
						bucket.members.swap_remove(pos);
					}
					if bucket.members.is_empty() {
						self.cells.remove(&old_cell);
					} else if !strictly_inside(old, bucket.low, bucket.high) {
						recompute.push(old_cell);
					}
				}
				if let Some(new_cell) = new.cell {
					match self.cells.get_mut(&new_cell) {
						Some(bucket) => {
							bucket.members.push(index as u32);
							if within(new, bucket.low, bucket.high) {
								instances[index].cluster_low = [bucket.low.x, bucket.low.y, bucket.low.z, 0.0];
								instances[index].cluster_high = [bucket.high.x, bucket.high.y, bucket.high.z, 0.0];
							} else {
								recompute.push(new_cell);
							}
						}
						None => {
							self.cells.insert(new_cell, ClusterCell { members: vec![index as u32], low: new.low, high: new.high });
							instances[index].cluster_low = [new.low.x, new.low.y, new.low.z, 0.0];
							instances[index].cluster_high = [new.high.x, new.high.y, new.high.z, 0.0];
						}
					}
				} else {
					instances[index].cluster_low = [WORLD_BOX.0.x, WORLD_BOX.0.y, WORLD_BOX.0.z, 0.0];
					instances[index].cluster_high = [WORLD_BOX.1.x, WORLD_BOX.1.y, WORLD_BOX.1.z, 0.0];
				}
			}
		}
		if recompute.is_empty() {
			return;
		}
		recompute.sort_unstable_by_key(|c| (c.x, c.y, c.z));
		recompute.dedup();
		for cell in recompute {
			let Some(bucket) = self.cells.get_mut(&cell) else { continue };
			let old_low = bucket.low;
			let old_high = bucket.high;
			let mut iter = bucket.members.iter();
			let Some(&first) = iter.next() else { continue };
			let mut low = self.entries[first as usize].low;
			let mut high = self.entries[first as usize].high;
			for &member in iter {
				let e = self.entries[member as usize];
				low = low.min(e.low);
				high = high.max(e.high);
			}
			bucket.low = low;
			bucket.high = high;
			let changed = vec3_bits(old_low) != vec3_bits(low) || vec3_bits(old_high) != vec3_bits(high);
			let low_arr = [low.x, low.y, low.z, 0.0];
			let high_arr = [high.x, high.y, high.z, 0.0];
			if changed {
				for &member in &bucket.members {
					let idx = member as usize;
					instances[idx].cluster_low = low_arr;
					instances[idx].cluster_high = high_arr;
					dirty_bits.mark(idx);
				}
			} else {
				for &index in dirty {
					if self.entries[index].cell == Some(cell) {
						instances[index].cluster_low = low_arr;
						instances[index].cluster_high = high_arr;
					}
				}
			}
		}
	}
}

/// Persistent GPU instance buffer and dirty-instance tracker owned by a live `ClipKept`.
#[derive(Default)]
pub struct GpuScene {
	/// Dirty bits for full `InstanceData` buffer.
	pub dirty_instances: DirtyBitset,
	/// Incremental 128x64x128 cluster-box spatial index.
	pub clusters: ClusterGrid,
	/// Persistent GPU buffer holding full [`InstanceData`] array (`STORAGE | COPY_DST`).
	instance_buffer: Option<wgpu::Buffer>,
	instance_capacity: usize,
	/// Reusable scratch buffer for coalesced dirty ranges.
	ranges_scratch: Vec<Range<usize>>,
}

/// Maximum clean gap (in slots) coalesced into one `queue.write_buffer` call.
/// Each `InstanceData` is 384 bytes, so a gap of 8 slots caps wasted staging copy at ~3 KB per range
/// instead of merging scattered moving parts across the entire 1.4+ MB scene buffer.
const COALESCE_GAP_SLOTS: usize = 8;

impl GpuScene {
	pub fn new() -> Self {
		Self::default()
	}

	/// Ensures the persistent `InstanceData` GPU buffer holds `instances` (uploading only dirty
	/// ranges when capacity holds, or reallocating at 2x capacity on growth) and returns a cheap
	/// `wgpu::Buffer` handle clone for the frame bind group.
	pub(super) fn sync_instances(&mut self, gpu: &Gpu, instances: &[InstanceData]) -> wgpu::Buffer {
		let count = instances.len().max(1);
		let stride = std::mem::size_of::<InstanceData>() as u64;
		let reallocated = self.instance_buffer.is_none() || count > self.instance_capacity;
		if reallocated {
			let cap = count.next_power_of_two().max(256);
			let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
				label: Some("gpu_scene instances"),
				size: cap as u64 * stride,
				usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
				mapped_at_creation: false,
			});
			self.instance_buffer = Some(buffer);
			self.instance_capacity = cap;
		}
		let buffer = self.instance_buffer.as_ref().expect("allocated above");
		if instances.is_empty() {
			let zero = InstanceData::zeroed();
			gpu.write_buffer(buffer, 0, bytemuck::bytes_of(&zero));
			self.dirty_instances.clear();
			return buffer.clone();
		}
		if reallocated {
			gpu.write_buffer(buffer, 0, bytemuck::cast_slice(instances));
		} else if !self.dirty_instances.is_empty() {
			self.dirty_instances.coalesced_ranges(instances.len(), COALESCE_GAP_SLOTS, &mut self.ranges_scratch);
			for range in &self.ranges_scratch {
				let offset = range.start as u64 * stride;
				gpu.write_buffer(buffer, offset, bytemuck::cast_slice(&instances[range.clone()]));
			}
		}
		self.dirty_instances.clear();
		buffer.clone()
	}
}

#[cfg(test)]
mod tests {
	use glam::Affine3A;

	use super::*;
	use crate::render::cluster_boxes;

	#[test]
	fn dirty_bitset_coalesces_nearby_ranges_and_splits_wide_gaps() {
		let mut bits = DirtyBitset::default();
		bits.mark(2);
		bits.mark(5);
		bits.mark(63);
		bits.mark(64);
		bits.mark(100);
		let mut ranges = Vec::new();
		bits.coalesced_ranges(200, 4, &mut ranges);
		assert_eq!(ranges, vec![2..6, 63..65, 100..101]);
		bits.clear();
		assert!(bits.is_empty());
		bits.mark_range(60..130);
		bits.coalesced_ranges(120, 0, &mut ranges);
		assert_eq!(ranges, vec![60..120]);
	}

	/// Differential fuzz: incremental `ClusterGrid::update_dirty` matches full `cluster_boxes`
	/// bit-for-bit across random interior moves, boundary moves, cell crossings, and non-finite inputs.
	#[test]
	fn cluster_grid_matches_full_cluster_boxes_bit_for_bit() {
		let make_inst = |pos: Vec3, size: Vec3| {
			let mut inst = InstanceData::zeroed();
			let proj = Affine3A::from_translation(pos) * Affine3A::from_scale(size);
			inst.part_inverse = Mat4::from(proj).inverse().to_cols_array_2d();
			inst
		};
		let mut rng = 0x1234_5678_9abc_def0u64;
		fn next_u64(rng: &mut u64) -> u64 {
			*rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
			*rng
		}
		fn rand_f32(rng: &mut u64, lo: f32, hi: f32) -> f32 {
			let u = ((next_u64(rng) >> 40) as f32) / ((1u32 << 24) as f32);
			lo + (hi - lo) * u
		}

		let n = 120usize;
		let mut instances: Vec<InstanceData> = (0..n)
			.map(|_| {
				make_inst(
					Vec3::new(rand_f32(&mut rng, -260.0, 260.0), rand_f32(&mut rng, -100.0, 100.0), rand_f32(&mut rng, -260.0, 260.0)),
					Vec3::new(rand_f32(&mut rng, 1.0, 20.0), rand_f32(&mut rng, 1.0, 20.0), rand_f32(&mut rng, 1.0, 20.0)),
				)
			})
			.collect();
		let mut grid = ClusterGrid::default();
		grid.rebuild(&mut instances);

		let assert_matches = |instances: &[InstanceData], step: usize| {
			let mut reference = instances.to_vec();
			for inst in &mut reference {
				inst.cluster_low = [0.0; 4];
				inst.cluster_high = [0.0; 4];
			}
			cluster_boxes(&mut reference);
			for (i, (got, want)) in instances.iter().zip(&reference).enumerate() {
				assert_eq!(got.cluster_low.map(f32::to_bits), want.cluster_low.map(f32::to_bits), "step {step} slot {i} cluster_low");
				assert_eq!(got.cluster_high.map(f32::to_bits), want.cluster_high.map(f32::to_bits), "step {step} slot {i} cluster_high");
			}
		};
		assert_matches(&instances, 0);

		let mut dirty_bits = DirtyBitset::default();
		for step in 1..=200 {
			dirty_bits.clear();
			let count = 1 + (next_u64(&mut rng) as usize % 15);
			let mut dirty = Vec::with_capacity(count);
			for _ in 0..count {
				let idx = next_u64(&mut rng) as usize % n;
				if !dirty.contains(&idx) {
					dirty.push(idx);
				}
			}
			for &idx in &dirty {
				let kind = next_u64(&mut rng) % 10;
				instances[idx] = if kind == 0 {
					make_inst(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::ONE)
				} else if kind == 1 {
					let p = Mat4::from_cols_array_2d(&instances[idx].part_inverse).inverse().w_axis.truncate();
					let base = if p.is_finite() { p } else { Vec3::ZERO };
					make_inst(base + Vec3::new(0.25, -0.1, 0.25), Vec3::splat(2.0))
				} else {
					make_inst(
						Vec3::new(rand_f32(&mut rng, -300.0, 300.0), rand_f32(&mut rng, -130.0, 130.0), rand_f32(&mut rng, -300.0, 300.0)),
						Vec3::new(rand_f32(&mut rng, 0.5, 40.0), rand_f32(&mut rng, 0.5, 40.0), rand_f32(&mut rng, 0.5, 40.0)),
					)
				};
				dirty_bits.mark(idx);
			}
			grid.update_dirty(&mut instances, &dirty, &mut dirty_bits);
			assert_matches(&instances, step);
		}
	}
}
