	use super::*;
	use crate::render::fixture_state::FixtureState;
	use crate::render::culling::{Bounds, Frustum};
	use wgpu::util::DeviceExt;

	fn read_buffer_u32(gpu: &Gpu, src: &wgpu::Buffer, count: usize) -> Vec<u32> {
		let size = (count * 4) as u64;
		let dst = gpu.device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("test readback"),
			size,
			usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
			mapped_at_creation: false,
		});
		let mut enc = gpu.device.create_command_encoder(&Default::default());
		enc.copy_buffer_to_buffer(src, 0, &dst, 0, size);
		let sub = gpu.submit([enc.finish()]);
		let (tx, rx) = std::sync::mpsc::channel();
		dst.slice(..).map_async(wgpu::MapMode::Read, move |r| {
			let _ = tx.send(r);
		});
		gpu.wait_mapped(sub, &rx).expect("wait").expect("map");
		let view = dst.slice(..).get_mapped_range();
		let out: Vec<u32> = bytemuck::cast_slice(&view).to_vec();
		drop(view);
		dst.unmap();
		out
	}

	/// Verifies `cull_indirect.wgsl` produces identical visible draw lists and exact deterministic
	/// draw order as CPU `Frustum::intersects` and sun-cascade culling across 1,000 randomized draws.
	#[test]
	fn gpu_frustum_and_sun_cull_matches_cpu_bit_for_bit() {
		let gpu = super::super::test_gpu();
		if !gpu.supports_gpu_driven() {
			return;
		}
		let maker = Maker::new(&gpu.device, gpu.pipeline_cache.as_ref(), &gpu.pipelines_made);
		let indirect = IndirectPipelines::new(maker);
		let cull_pl = indirect.cull();

		let eye = Vec3::new(15.0, 12.0, 40.0);
		let world = Affine3A::look_at_rh(eye, Vec3::new(0.0, 4.0, 0.0), Vec3::Y).inverse();
		let camera = Camera { eye, world, fov: 70.0, near: 0.1, pull: 0.0 };
		let view_proj = camera.view_projection(16.0 / 9.0);
		let cpu_frustum = Frustum::new(view_proj);
		let sun_dir = Vec3::new(0.4, 0.85, 0.34).normalize();
		let sun_proj = Mat4::orthographic_rh(-60.0, 60.0, -60.0, 60.0, 0.0, 300.0) * Mat4::look_at_rh(sun_dir * 120.0, Vec3::ZERO, Vec3::Y);
		let sun_frustum = Frustum::new(sun_proj);
		let sun_sphere = (Vec3::ZERO, 60.0f32);

		let mut seed = 0xA5A5_1234_5678_9ABCu64;
		let mut next = || {
			seed ^= seed << 13;
			seed ^= seed >> 7;
			seed ^= seed << 17;
			((seed >> 40) as f32) / ((1u64 << 24) as f32)
		};

		let draw_count = 1000usize;
		let stride = draw_count.next_power_of_two();
		let mut metas = Vec::with_capacity(draw_count);
		let mut cpu_opaque_single = Vec::new();
		let mut cpu_sun0_single = Vec::new();
		for i in 0..draw_count {
			let pos = Vec3::new(next() * 200.0 - 100.0, next() * 60.0 - 10.0, next() * 200.0 - 100.0);
			let half = Vec3::splat(next() * 4.0 + 0.5);
			let bounds = Bounds::new((-half, half), Affine3A::from_translation(pos));
			let (center, radius) = bounds.sphere();
			let extent = bounds.corners()[7] - center;
			let ds = (i % 5 == 0) as u32;
			let view_buckets = (1u32 << (BUCKET_OPAQUE_SINGLE as u32 + ds)) | (1u32 << (BUCKET_AO_SINGLE as u32 + ds));
			let cull_flags = 1u32 | (1u32 << 1) | (ds << 3);
			metas.push(GpuDrawMeta {
				drawn_center_bound_r: [center.x, center.y, center.z, radius],
				drawn_extent_pad: [extent.x, extent.y, extent.z, 0.0],
				bound_center_pad: [center.x, center.y, center.z, 0.0],
				mesh_args: [36, i as u32 * 36, 0, i as u32],
				caster_args: [36, i as u32 * 36, 0, i as u32],
				flags_buckets: [view_buckets, cull_flags, 0, 0],
			});
			if ds == 0 {
				if cpu_frustum.intersects(bounds) {
					cpu_opaque_single.push(i as u32);
				}
				let r2 = radius * 2.0;
				let offset = center - sun_sphere.0;
				let along = offset.dot(sun_dir);
				if along >= -(sun_sphere.1 + r2)
					&& (offset - sun_dir * along).length() <= sun_sphere.1 * std::f32::consts::SQRT_2 + r2
					&& sun_frustum.intersects(bounds)
				{
					cpu_sun0_single.push(i as u32);
				}
			}
		}

		let mut flat_sun_planes = [[0.0f32; 4]; 24];
		flat_sun_planes[0..6].copy_from_slice(&frustum_planes(sun_proj));
		let uniforms = CullUniforms {
			view_planes: frustum_planes(view_proj),
			sun_planes: flat_sun_planes,
			sun_spheres: [[sun_sphere.0.x, sun_sphere.0.y, sun_sphere.0.z, sun_sphere.1], [0.0; 4], [0.0; 4], [0.0; 4]],
			sun_dir_mask: [sun_dir.x, sun_dir.y, sun_dir.z, f32::from_bits(1u32)],
			counts: [draw_count as u32, draw_count.div_ceil(256) as u32, stride as u32, 1u32],
		};

		let draws_buf = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
			label: Some("test draws"),
			contents: bytemuck::cast_slice(&metas),
			usage: wgpu::BufferUsages::STORAGE,
		});
		let num_wgs = stride.div_ceil(256);
		let vis_buf = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (stride * 4) as u64, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false });
		let wgc_buf = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (NUM_BUCKETS * num_wgs * 4) as u64, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false });
		let wgo_buf = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (NUM_BUCKETS * num_wgs * 4) as u64, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false });
		let cnt_buf = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (NUM_BUCKETS * 4) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });
		let arg_buf = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: (NUM_BUCKETS * stride) as u64 * INDIRECT_INDEXED_STRIDE, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC, mapped_at_creation: false });

		let synced = SyncedIndirect {
			draw_count: draw_count as u32,
			bucket_stride: stride as u32,
			// (culling reads no materials)
			instance_materials_buf: draws_buf.clone(),
			cutout_instance_materials_buf: draws_buf.clone(),
			draws_buf,
			vis_masks_buf: vis_buf,
			wg_counts_buf: wgc_buf,
			wg_offsets_buf: wgo_buf,
			draw_counts_buf: cnt_buf.clone(),
			indirect_args_buf: arg_buf.clone(),
			side: Default::default(),
		};
		let mut enc = gpu.device.create_command_encoder(&Default::default());
		IndirectScene::new().encode_cull_cached(&gpu, &mut enc, cull_pl, &synced, &uniforms, &Profile::new(&gpu));
		let sub = gpu.submit([enc.finish()]);
		gpu.wait_for(sub).expect("gpu cull");

		let counts = read_buffer_u32(&gpu, &cnt_buf, NUM_BUCKETS);
		let args = read_buffer_u32(&gpu, &arg_buf, NUM_BUCKETS * stride * 5);
		let read_bucket = |b: usize| -> Vec<u32> {
			let n = counts[b] as usize;
			(0..n).map(|k| args[(b * stride + k) * 5 + 4]).collect()
		};
		let gpu_opaque = read_bucket(BUCKET_OPAQUE_SINGLE);
		let gpu_sun0 = read_bucket(bucket_sun_depth(0, false));
		assert_eq!(gpu_opaque, cpu_opaque_single, "opaque single-sided mismatch");
		assert_eq!(gpu_sun0, cpu_sun0_single, "sun cascade 0 mismatch");
		assert!(!gpu_opaque.is_empty() && gpu_opaque.len() < draw_count, "expected partial cull, got {}", gpu_opaque.len());
	}

	/// Verifies the exact-parity tile-parallel GPU compute rasterizer (`effect_occlude.wgsl`) matches
	/// CPU `cost::cull::Culler` on wall seams (4:3 center diagonal), gaps, and grazing edges.
	#[test]
	fn gpu_effect_occlusion_matches_cpu_culler_on_walls_and_gaps() {
		let gpu = super::super::test_gpu();
		if !gpu.supports_gpu_driven() {
			return;
		}
		let maker = Maker::new(&gpu.device, gpu.pipeline_cache.as_ref(), &gpu.pipelines_made);
		let indirect = IndirectPipelines::new(maker);
		let occ_pl = indirect.occlude();
		let mega = GeometryMegabuffer::new();
		let (mega_vb, mega_ib, cube) = mega.buffers(&gpu);
		let (cube_ic, cube_fi, cube_bv) = cube.draw_args(&(0..cube.index_count));

		let camera = Camera { eye: Vec3::ZERO, world: Affine3A::IDENTITY, fov: 70.0, near: 0.1, pull: 0.0 };
		let aspect = 4.0 / 3.0;
		let walls = [
			(Affine3A::from_translation(Vec3::new(-102.0, 0.0, -20.0)), Vec3::new(200.0, 400.0, 1.0)),
			(Affine3A::from_translation(Vec3::new(102.0, 0.0, -20.0)), Vec3::new(200.0, 400.0, 1.0)),
			// Centered wall inside frustum spanning the exact 4:3 pixel-center diagonal seam
			(Affine3A::from_translation(Vec3::new(0.0, 6.0, -20.0)), Vec3::new(6.0, 6.0, 1.0)),
		];
		let mut cpu_culler = crate::cost::cull::Culler::new(&camera, aspect);
		let mut gpu_occs = Vec::new();
		for (cf, size) in &walls {
			cpu_culler.occlude_as(&crate::cost::cull::block_triangles(cf, *size), 0);
			let (bmin, bmax) = crate::cost::cull::world_box(cf, *size);
			let inv = Mat4::from(cf.inverse());
			let half = *size * 0.5;
			let model = Mat4::from(*cf * Affine3A::from_scale(*size));
			gpu_occs.push(GpuOccluder {
				model: model.to_cols_array_2d(),
				inv_row0: inv.row(0).to_array(),
				inv_row1: inv.row(1).to_array(),
				inv_row2: inv.row(2).to_array(),
				box_min_hx: [bmin.x, bmin.y, bmin.z, half.x],
				box_max_hy: [bmax.x, bmax.y, bmax.z, half.y],
				mesh_pos: [cube_ic, cube_fi, cube_bv as u32, 0],
				half_z_pad: [half.z, 0.0, 0.0, 0.0],
			});
		}

		let probes = [
			(Vec3::new(-1.0, -1.0, -42.0), Vec3::new(1.0, 1.0, -40.0)),      // in gap -> visible
			(Vec3::new(-60.0, -1.0, -42.0), Vec3::new(-58.0, 1.0, -40.0)),   // behind left wall -> hidden
			(Vec3::new(58.0, -1.0, -42.0), Vec3::new(60.0, 1.0, -40.0)),     // behind right wall -> hidden
			(Vec3::new(-60.0, -1.0, -12.0), Vec3::new(-58.0, 1.0, -10.0)),   // in front of wall -> visible
			(Vec3::new(-0.1, 8.9, -31.0), Vec3::new(0.1, 9.1, -30.0)),       // directly behind 4:3 diagonal seam -> hidden
		];
		let effect_boxes: Vec<EffectBox> = probes.iter().map(|&(mn, mx)| EffectBox { box_min: [mn.x, mn.y, mn.z, 0.0], box_max: [mx.x, mx.y, mx.z, 0.0] }).collect();
		let occs = SyncedOccluders {
			occ_buf: gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&gpu_occs), usage: wgpu::BufferUsages::STORAGE }),
			draw_indirect_buf: gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 64 * INDIRECT_INDEXED_STRIDE, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDIRECT, mapped_at_creation: false }),
			draw_count_buf: gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 4, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::INDIRECT, mapped_at_creation: false }),
			meta_buf: gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 32, usage: wgpu::BufferUsages::STORAGE, mapped_at_creation: false }),
			count: gpu_occs.len() as u32,
		};
		let mut enc = gpu.device.create_command_encoder(&Default::default());
		let (vis_buf, _) = IndirectScene::new().encode_effect_occlusion_and_gate_cached(&gpu, &mut enc, occ_pl, &mega_vb, &mega_ib, &occs, &camera, aspect, &effect_boxes, 100.0, &[], &[], 0, &Profile::new(&gpu));
		let sub = gpu.submit([enc.finish()]);
		gpu.wait_for(sub).expect("gpu occ");
		let gpu_vis = read_buffer_u32(&gpu, &vis_buf, probes.len());
		let cpu_vis: Vec<u32> = probes.iter().map(|&b| u32::from(cpu_culler.visible(b))).collect();
		assert_eq!(gpu_vis, cpu_vis, "gpu vs cpu effect visibility mismatch");
		assert_eq!(gpu_vis, vec![1, 0, 0, 1, 0]);
	}

	#[test]
	fn a_decal_without_face_runs_still_has_a_sun_pass() {
		use crate::render::docs_meshes_tests::WHITE;
		use crate::render::docs_parts_tests::{FRONT, body, one, view};
		use crate::render::documented_tests::{Made, Studio, daylight, lit};
		use rbx_dom_weak::types::Enum;

		let studio = Studio::without_an_install("sun-decal-range");
		let mut model = one(|part| {
			part.size = Vec3::new(4.0, 4.0, 0.1);
			part.transparency = 1.0;
		});
		let plate = body(&model);
		let image = studio.flat("face.dds", WHITE);
		model.child(plate, Made::new("Decal").with_property("Texture", image).with_property("Face", Enum::from_u32(5)));
		let scene = lit(model, daylight);
		let ahead = studio.renderer.prepare_views(&scene, &[view(FRONT, 0.0)], None, None, None).unwrap();
		let caster = &ahead.prepared.casters().draws[0];
		assert!(caster.decal && caster.casts_shadow && caster.runs.is_none());
		// Its 40:1 aspect excludes face runs. Model a registered cube, then cull
		// only the view. Neither case sets bit 1 or emits a shader sun command.
		let mut meta = GpuDrawMeta::zeroed();
		meta.caster_args[0] = caster.indices.end - caster.indices.start;
		assert!(meta.caster_args[0] > 0);
		meta.flags_buckets[1] = 1 | (1 << 4);
		for hidden in [false, true] {
			let mut draw = caster.clone();
			if hidden {
				draw.indices = 0..0;
			}
			meta.mesh_args[0] = draw.indices.end - draw.indices.start;
			let side = IndirectScene::build_side_lists(&[meta], &[draw], std::slice::from_ref(caster), false);
			assert_eq!(side.fallback_sun_casters, [0]);
			assert_eq!(side.has_sun_cutout_sided, [false; 2]);
		}
	}

	#[test]
	fn a_kept_posed_mesh_can_start_and_stop_casting_without_changing_ranges() {
		use crate::render::docs_meshes_tests::{WHITE, mesh_file, mesh_part, square, with};
		use crate::render::docs_parts_tests::{FRONT, body, view};
		use crate::render::documented_tests::{Made, Studio, daylight, lit};
		use crate::render::ClipKept;
		use crate::scene::build::cframe;

		let studio = Studio::without_an_install("posed-caster-toggle");
		if !studio.renderer.draws_gpu_driven() {
			return;
		}
		let mesh = studio.file("posed.mesh", &mesh_file(&[vec![square(WHITE)]], true));
		let clip = ClipKept::new();
		for (casts, transparency) in [(false, 0.0f32), (true, 0.0), (true, 0.2), (true, 0.0), (false, 0.0)] {
			let model = with(with(mesh_part(&mesh), "HasSkinnedMesh", true), "CastShadow", casts);
			let mut model = with(model, "Transparency", transparency);
			let part = body(&model);
			let root = model.child(part, Made::new("Bone").with_name("Root"));
			model.child(root, Made::new("Bone").with_name("Tip").with_property("CFrame", cframe(Affine3A::from_translation(Vec3::X))));
			let scene = lit(model, daylight);
			studio.renderer.render_kept(&scene, &[view(FRONT, 0.0)], &clip).unwrap();
			let state = clip.indirect.inner.lock();
			assert_eq!(state.draw_meta.len(), 1);
			let meta = state.draw_meta[0];
			assert_eq!((meta.mesh_args[0], meta.caster_args[0]), (0, 0));
			assert_eq!(state.side_lists.fallback_sun_casters.contains(&0), casts);
			assert_eq!(state.side_lists.all_sun_caster_draws.contains(&0), casts);
			assert_eq!(state.side_lists.fallback_opaque.contains(&0), transparency == 0.0);
			assert_eq!(state.side_lists.transparent_draws.contains(&0), transparency > 0.0);
		}
	}

	#[test]
	fn a_kept_material_slot_restores_zero_after_shrinking_and_growing() {
		use crate::render::docs_meshes_tests::{GREEN, RED, WHITE, hue, mesh_file, square};
		use crate::render::docs_parts_tests::{FRONT, Shot, view};
		use crate::render::documented_tests::{Studio, daylight, lit};
		use crate::render::ClipKept;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::types::Vector3;

		let studio = Studio::without_an_install("material-regrowth");
		if !studio.renderer.draws_gpu_driven() {
			return;
		}
		let mesh = studio.file("panel.mesh", &mesh_file(&[vec![square(WHITE)]], false));
		let red = studio.flat("red.dds", RED);
		let green = studio.flat("green.dds", GREEN);
		let clip = ClipKept::new();
		let frame = |second| {
			let mut model = ModelBuilder::new("Panels");
			for (x, texture) in [(-1.5, Some(red.clone())), (1.5, second)] {
				let Some(texture) = texture else { continue };
				let part = model.part(&PartSpec {
					class: "MeshPart",
					size: Vec3::new(2.0, 2.0, 0.2),
					cframe: Affine3A::from_translation(Vec3::X * x),
					color: [255; 3],
					..Default::default()
				});
				model.set(part, "MeshId", mesh.clone());
				model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.2));
				model.set(part, "TextureID", texture);
			}
			let scene = lit(model, daylight);
			let image = studio.renderer.render_kept(&scene, &[view(FRONT, 0.0)], &clip).unwrap().0.remove(0);
			Shot(image.rgba)
		};
		assert_eq!(hue(frame(Some(green)).at(-1.5, 0.0)), 1);
		assert_eq!(clip.indirect.inner.lock().instance_materials.as_slice(), &[0, 1]);
		assert!(!frame(None).drawn(-1.5, 0.0));
		let again = frame(Some(red.clone()));
		assert_eq!(clip.indirect.inner.lock().instance_materials.as_slice(), &[0, 0]);
		assert_eq!(hue(again.at(-1.5, 0.0)), 0);
	}

	#[test]
	fn an_interrupted_draw_update_requires_a_full_upload_on_retry() {
		for mut state in [UploadedDraws::Shared(1), UploadedDraws::View] {
			assert!(state.begin_update());
			// A material failed before the upload and commit.
			assert!(!state.begin_update());
			state = UploadedDraws::Shared(2);
			assert!(state.begin_update());
		}
	}

	#[test]
	fn kept_view_ranges_follow_both_frames_even_when_their_addresses_repeat() {
		use UploadedDraws::{Shared, View};

		let shared = Shared(1);
		assert!(!shared.check_ranges(shared));
		assert!(View.check_ranges(View));
		assert!(shared.check_ranges(View));
		assert!(View.check_ranges(shared));

		let slice = MeshSlice { vertex_offset: 1, vertex_count: 8, index_offset: 100, index_count: 18, lod0_positions: 4 };
		let args = |range| {
			let (count, first, base) = slice.draw_args(&range);
			[count, first, base as u32, 0]
		};
		let fine = 6..12;
		let coarse = 12..18;
		let mut meta = GpuDrawMeta { caster_args: args(fine.clone()), ..GpuDrawMeta::zeroed() };
		let mut previous = shared;
		meta.mesh_args = args(fine.clone());
		for (next, range) in [(View, coarse.clone()), (View, 0..0), (shared, fine.clone()), (View, coarse), (shared, fine.clone())] {
			assert!(previous.check_ranges(next));
			assert!(!meta.matches_view(&range, false, fine.start));
			meta.mesh_args = args(range.clone());
			assert!(meta.matches_view(&range, false, fine.start));
			previous = next;
		}
		assert_eq!(meta.caster_args, args(fine));
	}

	#[test]
	fn kept_fallback_visibility_is_distinct_from_zero_indirect_indices() {
		let mut meta = GpuDrawMeta::zeroed();
		assert!(meta.matches_view(&(0..0), false, 0));
		assert!(!meta.matches_view(&(0..6), false, 0));
		meta.flags_buckets[1] = VIEW_FALLBACK;
		assert!(!meta.matches_view(&(0..0), false, 0));
		// A decal's runs have no indirect caster offset to compare against.
		meta.flags_buckets[1] = 0;
		meta.mesh_args = [6, 6, 0, 0];
		assert!(!meta.matches_view(&(6..12), false, 0));
	}

	#[test]
	fn a_kept_view_restores_a_distance_culled_draw_on_approach() {
		use crate::render::docs_parts_tests::one;
		use crate::render::documented_tests::{Studio, daylight, lit};
		use crate::render::{Background, CameraSpec, ClipKept, ViewRequest};

		let studio = Studio::without_an_install("lod-return");
		if !studio.renderer.draws_gpu_driven() {
			return;
		}
		let scene = lit(one(|part| part.size = Vec3::new(8.0, 4.0, 1.0)), daylight);
		let request = |distance: f32| ViewRequest {
			width: 96,
			height: 96,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -distance], target: [0.0; 3], fov: 70.0 },
			lod: Some(crate::lod::Lod { quality: 1, cull: true }),
			background: Background::Color([0.0; 3]),
			bloom: false,
			..Default::default()
		};
		let clip = ClipKept::new();
		let kept = |distance, culled| {
			let view = studio.renderer.render_kept(&scene, &[request(distance)], &clip).unwrap().0.remove(0);
			assert_eq!(view.lod.unwrap().culled, usize::from(culled));
			let st = clip.indirect.inner.lock();
			assert_eq!(st.draw_meta.len(), 1);
			let meta = st.draw_meta[0];
			assert_eq!(meta.caster_args[0], 36);
			assert_eq!(meta.mesh_args[0], if culled { 0 } else { 36 });
			assert_eq!(meta.flags_buckets[0] == 0, culled);
			(view.rgba, st.part_ids[0])
		};
		let alone = studio.renderer.render(&scene, &[request(10.0)]).unwrap().0.remove(0).rgba;
		assert!(alone[(48 * 96 + 48) * 4] > 30);
		for _ in 0..2 {
			let (far, old_id) = kept(400.0, true);
			let (near, new_id) = kept(10.0, false);
			assert_eq!(old_id, new_id, "the fixture must reuse the prepared block");
			assert!(far[(48 * 96 + 48) * 4] < 10);
			assert!(near == alone, "the camera came back but the draw did not");
		}
	}

	/// On replay the cached first frame leaves the new clip without a layout to patch.
	/// Sorting the second frame by X swaps the draws, even though only the ball moved.
	#[test]
	fn a_ball_crossing_a_block_keeps_its_mesh_on_replay() {
		use crate::render::{CameraSpec, ClipKept, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};

		let state = FixtureState::new("crossing");
		let renderer = state.renderer();
		let scenes = [-3.0, 3.0].map(|x| {
			let mut model = ModelBuilder::new("Crossing");
			model.part(&PartSpec {
				name: "Ball".into(),
				shape: Some(0),
				size: Vec3::splat(2.0),
				cframe: Affine3A::from_translation(Vec3::X * x),
				..Default::default()
			});
			model.part(&PartSpec { name: "Block".into(), size: Vec3::new(3.0, 1.0, 1.0), ..Default::default() });
			crate::scene::extract::extract(&model.into_document())
		});
		let views = [ViewRequest { width: 192, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -9.0], target: [0.0; 3], fov: 40.0 }, ..Default::default() }];
		let play = || {
			let clip = ClipKept::new();
			scenes.each_ref().map(|scene| renderer.render_kept(scene, &views, &clip).unwrap().0.pop().unwrap().rgba)
		};
		let first = play();
		let repeat = play();
		assert!(first[0] != first[1], "the ball must move");
		assert!(first[0] == repeat[0], "starting frame differs");
		assert!(first[1] == repeat[1], "the ball changed shape on replay");
		let alone = renderer.render(&scenes[1], &views).unwrap().0.pop().unwrap().rgba;
		assert!(repeat[1] == alone, "crossing differs from a standalone frame");
	}

	/// Two invisible panels carry a front decal each, at x = -6 and +6, before a wall. On one frame the right
	/// decal goes to Transparency 1 and the left one from 1 to 0.5: the parts, draws and instances add up as
	/// before, but the left decal now sorts ahead of the wall and moves the wall's draw a slot along. The
	/// wall's old record must not stay in the left decal's slot (a solid box in the decal's place).
	#[test]
	fn a_decal_appearing_as_another_disappears_keeps_its_own_draw() {
		use crate::render::resources::TextureUse;
		use crate::render::{CameraSpec, ClipKept, ViewRequest, content_key, texture_files};
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::ContentId;

		let state = FixtureState::new("decal-swap");
		let renderer = state.renderer();
		// a white disc with see-through corners
		let side = 16u32;
		let rgba: Vec<u8> = (0..side * side)
			.flat_map(|index| {
				let (x, y) = ((index % side) as f32 - 7.5, (index / side) as f32 - 7.5);
				[255, 255, 255, if x * x + y * y < 56.0 { 255 } else { 0 }]
			})
			.collect();
		let mut image = r_object_image::Image::from_rgba8(side, side, rgba);
		r_object_image::generate_mips_with(&mut image, r_object_image::MipFilter::Triangle, true);
		let path = state.path().join("disc.tex");
		assert!(texture_files::write(&path, &image, TextureUse::Color));
		let uri = "rbxassetid://550055";
		let _texture = renderer.textures.get_or_load(&(content_key(uri), TextureUse::Color), || texture_files::open(&path, uri).ok_or_else(|| anyhow::anyhow!("the texture file"))).unwrap();
		// the left and right decals' Transparency
		let scene = |left: f32, right: f32| {
			let mut model = ModelBuilder::new("Decals");
			model.part(&PartSpec { name: "Wall".into(), size: Vec3::new(30.0, 8.0, 1.0), cframe: Affine3A::from_translation(Vec3::Z * 2.0), ..Default::default() });
			for (x, transparency) in [(-6.0, left), (6.0, right)] {
				let panel = model.part(&PartSpec { name: "Panel".into(), size: Vec3::new(4.0, 4.0, 1.0), cframe: Affine3A::from_translation(Vec3::X * x), transparency: 1.0, ..Default::default() });
				model.child(panel, InstanceBuilder::new("Decal").with_property("Texture", ContentId::from(uri)).with_property("Transparency", transparency));
			}
			crate::scene::extract::extract(&model.into_document())
		};
		let (before, swapped) = (scene(1.0, 0.5), scene(0.5, 1.0));
		let views = [ViewRequest { width: 192, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -18.0], target: [0.0; 3], fov: 40.0 }, ..Default::default() }];
		let clip = ClipKept::new();
		let kept = [&before, &swapped, &swapped, &swapped].map(|scene| renderer.render_kept(scene, &views, &clip).unwrap().0.pop().unwrap().rgba);
		let alone = renderer.render(&swapped, &views).unwrap().0.pop().unwrap().rgba;
		assert!(kept[0] != kept[1], "the decals must trade sides");
		for (frame, image) in kept.iter().enumerate().skip(1) {
			let differ = image.chunks(4).zip(alone.chunks(4)).filter(|(a, b)| a != b).count();
			assert!(differ == 0, "frame {frame} differs from a standalone render in {differ} pixels");
		}
	}

	/// Validates naga compilation & Vulkan pipeline creation for all new WGSL modules:
	/// `mesh_bindless.wgsl`, `cull_indirect.wgsl`, `effect_occlude.wgsl`.
	#[test]
	fn all_gpu_driven_and_bindless_pipelines_compile() {
		let gpu = super::super::test_gpu();
		if !gpu.supports_gpu_driven() {
			return;
		}
		let pipelines = super::super::pipelines::Pipelines::new(&gpu.device, gpu.pipeline_cache.as_ref(), gpu.pipelines_made.clone(), gpu.bindless_texture_capacity());
		assert!(pipelines.bindless_material_layout().is_some());
		let _ = pipelines.opaque_bindless(1, false);
		let _ = pipelines.coverage_bindless(4, true);
		let _ = pipelines.ao_prepass_coverage_bindless(false, false);
		let _ = pipelines.ao_prepass_coverage_bindless(true, false);
		let _ = pipelines.scene_depth_cutout_bindless(false, false);
		let _ = pipelines.shadow_cutout_bindless(false);

		let maker = Maker::new(&gpu.device, gpu.pipeline_cache.as_ref(), &gpu.pipelines_made);
		let indirect = IndirectPipelines::new(maker);
		let _ = indirect.cull();
		let _ = indirect.occlude();
	}
