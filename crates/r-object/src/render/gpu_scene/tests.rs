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
