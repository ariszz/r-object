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
