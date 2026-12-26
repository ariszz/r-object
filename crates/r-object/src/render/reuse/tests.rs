	use std::time::{Duration, Instant};

	use super::{IN_USE_FOR, KEPT_FOR, Reuse, read_grid};
	use crate::render::gpu::Gpu;

	fn target(width: u32) -> wgpu::TextureDescriptor<'static> {
		wgpu::TextureDescriptor {
			label: Some("target"),
			size: wgpu::Extent3d { width, height: 16, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: wgpu::TextureFormat::Rgba16Float,
			usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
			view_formats: &[],
		}
	}

	#[test]
	fn a_render_takes_what_the_last_gave_back() {
		let gpu = Gpu::new().expect("a GPU (or the software adapter)");
		let reuse = Reuse::default();
		let (texture, buffer, handed) = {
			let lease = reuse.lease(&gpu);
			let handed = lease.texture(&target(32));
			lease.hand_out(&handed);
			(lease.texture(&target(32)), lease.buffer("uniform", wgpu::BufferUsages::UNIFORM, &[7; 80]), handed)
		};
		{
			let lease = reuse.lease(&gpu);
			assert!(lease.texture(&target(32)) == texture, "the same kind: the texture given back");
			assert!(lease.texture(&target(32)) != handed, "a texture handed out stays out");
			assert!(lease.texture(&target(64)) != texture, "another size: a new one");
			// a little larger: the same power of two
			assert!(lease.buffer("uniform", wgpu::BufferUsages::UNIFORM, &[7; 96]) == buffer);
			assert!(lease.buffer("vertices", wgpu::BufferUsages::VERTEX, &[7; 80]) != buffer, "another use: a new one");
		}
		reuse.give_back(handed.clone());
		let lease = reuse.lease(&gpu);
		let (first, second) = (lease.texture(&target(32)), lease.texture(&target(32)));
		assert!(first == handed || second == handed, "given back by its holder");
	}

	/// A scratch target with none of its kind kept takes a texture given back of its kind (a shadow map
	/// the shadow cache let go of) instead of making a new one.
	#[test]
	fn a_new_scratch_target_takes_one_given_back() {
		let gpu = Gpu::new().expect("a GPU (or the software adapter)");
		let reuse = Reuse::default();
		let given = gpu.device.create_texture(&target(48));
		reuse.give_back(given.clone());
		let lease = reuse.lease(&gpu);
		assert!(lease.scratch(&target(32)) != given, "another kind: a new one");
		assert!(lease.scratch(&target(48)) == given, "the one given back");
		assert!(lease.scratch(&target(48)) != given, "a second of the kind in the same render: a new one");
		drop(lease);
		assert!(reuse.lease(&gpu).scratch(&target(48)) == given, "the scratch target it became");
	}

	#[test]
	fn a_released_texture_serves_its_own_render_alone() {
		let gpu = Gpu::new().expect("a GPU (or the software adapter)");
		let reuse = Reuse::default();
		let lease = reuse.lease(&gpu);
		let first = lease.texture(&target(32));
		lease.release(&first);
		let other = reuse.lease(&gpu);
		assert!(other.texture(&target(32)) != first, "another render does not take it");
		assert!(lease.texture(&target(32)) == first, "this render does");
		drop((lease, other));
		assert_eq!(reuse.stats().0, 2, "both given back once");
	}

	/// An adapter that draws on the CPU keeps 48 MiB of targets between renders and lets go of the rest
	/// as the next render starts; a GPU keeps what its budget takes.
	#[test]
	fn a_cpu_adapter_keeps_less_between_renders() {
		let gpu = Gpu::new().expect("a GPU (or the software adapter)");
		// just under 16 MiB each, of five kinds
		let big = |index: u32| wgpu::TextureDescriptor { size: wgpu::Extent3d { width: 1024 - index, height: 2048, depth_or_array_layers: 1 }, ..target(32) };
		for (kind, kept) in [(wgpu::DeviceType::Cpu, 3), (wgpu::DeviceType::DiscreteGpu, 5)] {
			let reuse = Reuse::for_adapter(kind);
			let lease = reuse.lease(&gpu);
			for index in 0..5 {
				lease.texture(&big(index));
			}
			drop(lease);
			assert_eq!(reuse.stats().0, 5, "what a render just gave back stays for the one after it");
			// (a render's start looks at the time itself, however late this thread gets its turn: here it is a given one)
			let given_back = reuse.textures.lock()[0].used;
			reuse.evict(given_back + IN_USE_FOR - Duration::from_millis(1));
			assert_eq!(reuse.stats().0, 5, "{kind:?}: a render right after it finds them");
			std::thread::sleep(IN_USE_FOR + Duration::from_millis(50));
			drop(reuse.lease(&gpu));
			assert_eq!(reuse.stats().0, kept, "{kind:?}");
		}
	}

	/// A target a render draws into stays its place's however far past the budget the pool is, so a render beside it draws into
	/// the same one; once given back it goes as any other. Let go of while drawn into, it freed nothing and the next render of
	/// its size made a second.
	#[test]
	fn a_target_drawn_into_stays_past_the_budget() {
		let gpu = Gpu::new().expect("a GPU (or the software adapter)");
		let reuse = Reuse::for_adapter(wgpu::DeviceType::Cpu);
		// 64 MiB of a budget of 48
		let big = wgpu::TextureDescriptor { size: wgpu::Extent3d { width: 4096, height: 2048, depth_or_array_layers: 1 }, ..target(32) };
		let drawing = reuse.lease(&gpu);
		let held = drawing.scratch(&big);
		drop(reuse.lease(&gpu).texture(&target(32)));
		reuse.evict(Instant::now() + 2 * IN_USE_FOR);
		assert_eq!(reuse.stats().0, 1, "the one drawn into alone");
		assert!(reuse.lease(&gpu).scratch(&big) == held, "a render beside it made a second");
		drop(drawing);
		reuse.evict(Instant::now() + 2 * IN_USE_FOR);
		assert_eq!(reuse.stats().0, 0);
	}

	#[test]
	fn what_goes_unused_is_let_go() {
		let gpu = Gpu::new().expect("a GPU (or the software adapter)");
		let reuse = Reuse::default();
		drop(reuse.lease(&gpu).texture(&target(32)));
		assert_eq!(reuse.stats().0, 1);
		let given_back = reuse.textures.lock()[0].used;
		reuse.evict(given_back + KEPT_FOR - Duration::from_secs(1));
		assert_eq!(reuse.stats().0, 1, "kept a while");
		reuse.evict(given_back + KEPT_FOR + Duration::from_secs(1));
		assert_eq!(reuse.stats().0, 0);
	}

	#[test]
	fn light_grid_voxels_arrive_in_order() {
		let gpu = Gpu::new().expect("a GPU (or the software adapter)");
		let reuse = Reuse::default();
		let lease = reuse.lease(&gpu);
		let dims = [5u32, 3, 4];
		let values: Vec<u8> = (0..60u8).map(|index| index * 4 + 1).collect();
		let sun: Vec<u8> = (0..60u8).map(|index| 255 - index * 3).collect();
		// twice: a kept texture written over
		crate::render::light_grid_texture(&gpu, |desc| lease.texture(desc), dims, &[0; 60], None, None);
		drop(lease);
		let lease = reuse.lease(&gpu);
		let mut taken = None;
		crate::render::light_grid_texture(
			&gpu,
			|desc| {
				let texture = lease.texture(desc);
				taken = Some(texture.clone());
				texture
			},
			dims,
			&values,
			Some(&sun),
			None,
		);
		let texture = taken.expect("the grid's texture");
		assert_eq!(read_grid(&gpu, &texture), values.iter().zip(&sun).flat_map(|(&sky, &sun)| [sky, sun]).collect::<Vec<u8>>());
	}

	/// A grid drawn from the one before it: that one's texture copied, the voxels in the changed box written over it,
	/// gives every voxel's new values, whatever texture the pool hands it.
	#[test]
	fn a_light_grid_from_the_one_before_writes_only_what_changed() {
		let gpu = Gpu::new().expect("a GPU (or the software adapter)");
		let reuse = Reuse::default();
		let dims = [5u32, 3, 4];
		let index = |x: usize, y: usize, z: usize| x + 5 * (y + 3 * z);
		let values: Vec<u8> = (0..60u8).map(|index| index * 4 + 1).collect();
		let sun: Vec<u8> = (0..60u8).map(|index| 255 - index * 3).collect();
		let (mut next, mut next_sun) = (values.clone(), sun.clone());
		let (min, max) = ([1, 0, 2], [4, 2, 4]);
		for z in min[2]..max[2] {
			for y in min[1]..max[1] {
				for x in min[0]..max[0] {
					next[index(x, y, z)] ^= 0x5a;
					next_sun[index(x, y, z)] = next_sun[index(x, y, z)].wrapping_add(17);
				}
			}
		}
		let lease = reuse.lease(&gpu);
		let mut before = None;
		crate::render::light_grid_texture(&gpu, |desc| {
			let texture = lease.texture(desc);
			before = Some(texture.clone());
			texture
		}, dims, &values, Some(&sun), None);
		let before = before.unwrap();
		lease.hand_out(&before);
		// (the pool's other grid texture, holding other values, is what the next one is made in)
		crate::render::light_grid_texture(&gpu, |desc| lease.texture(desc), dims, &[9; 60], None, None);
		drop(lease);
		let lease = reuse.lease(&gpu);
		let mut after = None;
		crate::render::light_grid_texture(&gpu, |desc| {
			let texture = lease.texture(desc);
			after = Some(texture.clone());
			texture
		}, dims, &next, Some(&next_sun), Some((&before, min, max, None)));
		assert_eq!(read_grid(&gpu, &after.unwrap()), next.iter().zip(&next_sun).flat_map(|(&sky, &sun)| [sky, sun]).collect::<Vec<u8>>());
		assert_eq!(read_grid(&gpu, &before), values.iter().zip(&sun).flat_map(|(&sky, &sun)| [sky, sun]).collect::<Vec<u8>>(), "the one before is left as it was");
	}
