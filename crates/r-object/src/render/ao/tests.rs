	use crate::render::fixture_state::offline_renderer;
	use glam::{Affine3A, Vec3};

	use super::super::ViewRequest;
	use super::super::camera::CameraSpec;

	/// An open floor under flat ambient alone has nothing to occlude it. Move the floor and camera
	/// together, keeping the view oblique so the perspective interpolation varies across the floor.
	#[test]
	fn an_open_floor_does_not_occlude_itself_far_from_the_origin() {
		let (_state, renderer) = offline_renderer("ao-open-floor");
		let level = |offset: Vec3| {
			let mut model = crate::scene::build::ModelBuilder::new("OpenFloor");
			model.part(&crate::scene::build::PartSpec {
				name: "Floor".into(),
				cframe: Affine3A::from_translation(offset - Vec3::Y * 0.5),
				size: Vec3::new(64.0, 1.0, 64.0),
				color: [200, 200, 200],
				smooth: true,
				..Default::default()
			});
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(0.5), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
			let camera = CameraSpec::LookAt { eye: (offset + Vec3::new(6.0, 4.0, 8.0)).to_array(), target: (offset + Vec3::Y * 1.25).to_array(), fov: 55.0 };
			let request = ViewRequest { width: 640, height: 400, camera, bloom: false, ..Default::default() };
			let (images, _) = renderer.render(&scene, &[request]).unwrap();
			// A strip well inside the floor, clear of the horizon and the screen edges.
			let rows = images[0].rgba.chunks_exact(640 * 4).skip(260).take(100);
			let sum: u32 = rows.flat_map(|row| row[40 * 4..600 * 4].chunks_exact(4)).map(|pixel| u32::from(pixel[0])).sum();
			sum as f32 / (560 * 100) as f32
		};
		let open = level(Vec3::ZERO);
		assert!(open > 80.0 && open < 240.0, "open floor level {open}");
		for offset in [Vec3::Y * 100_000.0, Vec3::Y * 1_000_000.0, Vec3::new(100_000.0, 0.0, -100_000.0)] {
			let far = level(offset);
			assert!((far - open).abs() < 1.0, "open floor at {offset:?}: {far} against {open}");
		}
	}

	/// A clip's kept occlusion is its frames drawn whole, as those of an adapter that keeps none.
	#[test]
	fn a_clip_s_kept_occlusion_is_its_frames_drawn_whole() {
		use std::sync::atomic::Ordering;
		assert!(!super::keeps(wgpu::DeviceType::Cpu) && super::keeps(wgpu::DeviceType::DiscreteGpu) && super::keeps(wgpu::DeviceType::IntegratedGpu));
		let (_state, renderer) = offline_renderer("ao-history");
		// kept, whatever the adapter the tests draw on (a runner's draws on the CPU)
		renderer.ao_keeps.store(true, Ordering::Relaxed);
		// a floor and a wall, and a block moving along the crease between them, from a still camera
		let scene_at = |x: f32| {
			let mut model = crate::scene::build::ModelBuilder::new("Crease");
			let part = |name: &str, at: Vec3, size: Vec3| crate::scene::build::PartSpec { name: name.into(), cframe: Affine3A::from_translation(at), size, smooth: true, ..Default::default() };
			model.part(&part("Floor", Vec3::new(0.0, -0.5, 0.0), Vec3::new(40.0, 1.0, 40.0)));
			model.part(&part("Wall", Vec3::new(0.0, 5.0, 4.5), Vec3::new(40.0, 10.0, 1.0)));
			model.part(&part("Block", Vec3::new(x, 1.0, 2.0), Vec3::new(2.0, 2.0, 2.0)));
			crate::scene::extract::extract(&model.into_document())
		};
		let request = ViewRequest { width: 320, height: 180, camera: CameraSpec::LookAt { eye: [0.0, 6.0, -14.0], target: [0.0, 1.0, 2.0], fov: 70.0 }, ..Default::default() };
		let history = crate::render::ClipKept::new();
		let frame = |x: f32, kept: Option<&crate::render::ClipKept>| {
			let scene = scene_at(x);
			let sky = renderer.prepare_environment(&scene);
			let (mut views, mut stats) = renderer.submit_frame(&scene, std::slice::from_ref(&request), sky, None, Default::default(), None, kept.map(|history| (history, true))).unwrap();
			views.pop().unwrap().finish(&mut stats).unwrap().rgba
		};
		let mut last = None;
		for x in [-6.0, -6.0, -3.5, 0.0, 0.0, 4.0] {
			let kept = frame(x, Some(&history));
			assert!(kept == frame(x, None), "the kept occlusion's frame at {x} is the one drawn whole");
			if let Some(last) = last.replace(kept.clone())
				&& x != -6.0
				&& x != 0.0
			{
				assert!(last != kept, "the block moved");
			}
		}
		assert!(history.ao.kept.lock().as_ref().is_some_and(|kept| kept.uniform.is_some() && kept.inputs.is_some()), "frames were made from the kept occlusion");
		// the same frame, whole or as a clip's (which then keeps nothing)
		renderer.ao_keeps.store(false, Ordering::Relaxed);
		let unkept = crate::render::ClipKept::new();
		assert!(Some(frame(4.0, Some(&unkept))) == last, "a clip's frame without keeping is the kept one's");
		assert!(unkept.ao.kept.lock().is_none(), "an occlusion was kept");
	}

	/// A wall well behind a part still darkens a little beside the part's edge, less the farther it is: between the part's depth and
	/// the wall's lie the points the samples on the edge itself give. Roblox's own (the plates of this module's head, 12 studs from
	/// the camera): 219 of 224 beside the edge 4 studs before the wall, 222 at 9. At 160 next to none of those points lie within the
	/// reach of the wall.
	/// A black block before a white wall under the flat ambient alone, the wall 1 to 3 pixels off the block's edge against the
	/// open wall.
	#[test]
	fn a_wall_far_behind_a_part_darkens_beside_its_edge_less_with_the_gap() {
		let (_state, renderer) = offline_renderer("ao-tail");
		let (width, height) = (320u32, 200u32);
		// the block 4 studs across, 10 studs from the camera, filling the same pixels whatever the gap
		let darkening = |gap: f32| {
			let mut model = crate::scene::build::ModelBuilder::new("Tail");
			let part = |name: &str, at: Vec3, size: Vec3, color: [u8; 3]| crate::scene::build::PartSpec { name: name.into(), cframe: Affine3A::from_translation(at), size, color, cast_shadow: false, ..Default::default() };
			model.part(&part("Block", Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 4.0, 1.0), [0, 0, 0]));
			model.part(&part("Wall", Vec3::new(0.0, 0.0, -0.5 - gap - 0.5), Vec3::new(4000.0, 4000.0, 1.0), [255, 255, 255]));
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(0.5), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
			let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.5], target: [0.0, 0.0, 0.0], fov: 40.0 }, bloom: false, ..Default::default() };
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			let rgba = &images[0].rgba;
			let at = |x: u32, y: u32| rgba[((y * width + x) * 4) as usize] as f32;
			// the block's right edge along the middle row, then the wall 1-3 pixels past it and 60 past it
			let row = height / 2;
			let edge = (width / 2..width).find(|&x| at(x, row) > 40.0).expect("the wall right of the block");
			let beside = (edge + 1..edge + 4).map(|x| at(x, row)).sum::<f32>() / 3.0;
			at(edge + 60, row) - beside
		};
		let (near, far, beyond) = (darkening(4.0), darkening(9.0), darkening(160.0));
		assert!(near > 4.0, "a wall 4 studs behind darkens beside the block ({near} of 255)");
		assert!(far > 1.0 && far < near, "less 9 studs behind ({far} against {near})");
		assert!(beyond.abs() < 0.5, "none 160 studs behind ({beyond})");
	}

	/// A grey bar before a white wall under flat white light, one long face of it seen almost edge-on. 12 studs from the camera, 0.4 before
	/// the wall, its upper face seen at 2 degrees: along the bar's upper edge, which leans 1 in 40, Roblox's blur takes in the wall's
	/// occlusion over about half of each half-resolution step and stops at the edge over the rest. 36 studs from the camera, along the lower
	/// edge of a larger bar 2.5 studs before the wall, the blur goes on all the way (`STEP`; in 1 / depth that step is larger than those it
	/// stops at 12 studs away), and with it the bar is 11 levels darker there than it would be. Its green in recordings of 2026-12-23
	/// and 24, two rows by four columns each.
	#[test]
	fn the_blur_goes_on_past_a_face_seen_edge_on() {
		let (_state, renderer) = offline_renderer("ao-edge-on");
		let (width, height) = (644u32, 404u32);
		let check = |scale: f32, lean: f32, at: Vec3, row: u32, most: f32, recorded: &[(u32, f32)]| {
			let mut model = crate::scene::build::ModelBuilder::new("Edge on");
			let part = |name: &str, cframe: Affine3A, size: Vec3, color: [u8; 3]| crate::scene::build::PartSpec { name: name.into(), cframe, size: size * scale, color, ..Default::default() };
			model.part(&part("Wall", Affine3A::from_translation(Vec3::new(0.0, 0.0, -0.5) * scale), Vec3::new(80.0, 60.0, 1.0), [255, 255, 255]));
			let turn = glam::Quat::from_euler(glam::EulerRot::XYZ, lean.to_radians(), 0.0, 1.432_096_f32.to_radians());
			model.part(&part("Bar", Affine3A::from_rotation_translation(turn, at), Vec3::new(40.0, 0.7, 0.8), [153, 153, 153]));
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::ONE, outdoor_ambient: Vec3::ONE, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, ..Default::default() };
			// (the recording's 40 degrees span the middle 360 of the picture's 404 rows)
			let fov = 2.0 * (404.0 / 360.0 * 20f32.to_radians().tan()).atan().to_degrees();
			let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 12.0 * scale], target: [0.0, 0.0, 0.0], fov }, bloom: false, ..Default::default() };
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			let rgba = &images[0].rgba;
			let green = |x: u32| (0..8).map(|i| rgba[(((row + i / 4) * width + x + i % 4) * 4 + 1) as usize] as f32).sum::<f32>() / 8.0;
			let drawn: Vec<f32> = recorded.iter().map(|(x, _)| green(*x)).collect();
			for ((x, roblox), ours) in recorded.iter().zip(&drawn) {
				assert!((ours - roblox).abs() < most, "{scale} times as far, at x {x} {ours} of 255, in Roblox {roblox} (all: {drawn:?})");
			}
		};
		check(1.0, -11.033_356, Vec3::new(0.0, -2.920_082_8, 0.859_589_5), 314, 2.0, &[(366, 154.8), (374, 156.0), (382, 157.0), (390, 157.6), (406, 143.2), (414, 144.6), (422, 145.6), (438, 157.8), (446, 159.5)]);
		check(3.0, 24.504_36, Vec3::new(0.0, 9.142_289, 1.856_415), 84, 5.0, &[(330, 147.9), (342, 148.1), (354, 147.5), (366, 147.5), (378, 147.9)]);
	}

	/// The deepest crease keeps some of its ambient light (what a sample counts falls off with its distance): the darkest
	/// pixel at the bottom of a slot 3 studs wide and 6 deep, in white under the flat ambient alone, against the open face beside it.
	#[test]
	fn the_deepest_crease_keeps_some_of_its_light() {
		let (_state, renderer) = offline_renderer("ao-knee");
		let (width, height) = (320u32, 200u32);
		let mut model = crate::scene::build::ModelBuilder::new("Slot");
		let part = |name: &str, at: Vec3, size: Vec3| crate::scene::build::PartSpec { name: name.into(), cframe: Affine3A::from_translation(at), size, color: [255, 255, 255], cast_shadow: false, ..Default::default() };
		model.part(&part("Left", Vec3::new(-11.5, 0.0, -3.0), Vec3::new(20.0, 40.0, 6.0)));
		model.part(&part("Right", Vec3::new(11.5, 0.0, -3.0), Vec3::new(20.0, 40.0, 6.0)));
		model.part(&part("Bottom", Vec3::new(0.0, 0.0, -6.5), Vec3::new(43.0, 40.0, 1.0)));
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(0.5), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 12.0], target: [0.0, 0.0, 0.0], fov: 40.0 }, bloom: false, ..Default::default() };
		let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		let at = |x: u32| images[0].rgba[((height / 2 * width + x) * 4) as usize] as f32;
		let (open, darkest) = (at(20), (width / 2 - 40..width / 2 + 40).map(at).fold(255.0, f32::min));
		assert!(darkest < 0.9 * open, "the slot darkens ({darkest} against {open})");
		assert!(darkest > 0.52 * open, "and keeps some of its light ({darkest} against {open})");
	}

	/// The same plane, z = x/2, in local or world offsets with the same view. Inspect the prepass itself:
	/// a singular model has no inverse for lighting, but still has a well-defined face.
	#[test]
	fn ao_face_normals_survive_large_offsets_and_a_flattened_axis() {
		use crate::render::{GpuTexture, InstanceData, MaterialKey, TEX_COLOR, TextureUse, geometry::Vertex, half, profile::Profile};
		use bytemuck::Zeroable;
		use glam::{Mat4, Vec4};
		use wgpu::BufferUsages;

		let gpu = crate::render::test_gpu();
		let (_state, renderer) = offline_renderer("ao-face");
		let lease = renderer.reuse.lease(&gpu);
		// Prepare one ordinary part for the frame and material bindings. Supply the vertices
		// and its instance directly, so no asset fitting or culling can re-centre the plane.
		let mut model = crate::scene::build::ModelBuilder::new("Plane");
		model.part(&crate::scene::build::PartSpec { size: Vec3::ONE, smooth: true, ..Default::default() });
		let scene = crate::scene::extract::extract(&model.into_document());
		let camera_at = |world: Vec3| CameraSpec::LookAt { eye: (world + Vec3::Z * 8.0).to_array(), target: world.to_array(), fov: 55.0 };
		let view = ViewRequest { width: 320, height: 200, camera: camera_at(Vec3::ZERO), ..Default::default() };
		let prepared = renderer.prepare(&scene, &mut Default::default(), &lease, None, std::slice::from_ref(&view), false, None).unwrap();
		let material = renderer.material_group(&prepared.draws[0].material);
		// Our coverage_samples rounds 223/255 to three samples and 224/255 to four.
		let image = r_object_image::Image::from_rgba8(2, 1, vec![255, 255, 255, 223, 255, 255, 255, 224]);
		let texture = GpuTexture::upload(&gpu, "coverage", &image, TextureUse::Color).unwrap();
		let key = MaterialKey { color: Some("ao-mask".into()), clamped: true, ..Default::default() };
		let mask = renderer.material_group(&renderer.bind_material(&key, &mut Vec::new(), None, Some(texture.into())));
		let equal = std::cell::LazyCell::new(|| renderer.pipelines.ao_depth_check());
		let indices = lease.buffer("plane indices", BufferUsages::INDEX, bytemuck::cast_slice(&[0u32, 1, 2, 0, 2, 3]));
		let read = gpu.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 512, usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST, mapped_at_creation: false });
		let expected = Vec3::new(-0.5, 0.0, 1.0).normalize();

		for (offset, flat, world) in [
			(0.0, false, Vec3::ZERO),
			(1_000_000.0, false, Vec3::ZERO),
			(0.0, true, Vec3::ZERO),
			(0.0, false, Vec3::Z * 1_000_000.0),
			(0.0, false, Vec3::new(100_000.0, -100_000.0, 0.0)),
		] {
			let camera = camera_at(world).place(None, view.width, view.height);
			let frame = renderer.frame_uniform(Some(&camera), view.width, view.height, 0);
			let uniform = lease.buffer("frame", BufferUsages::UNIFORM, bytemuck::bytes_of(&frame));
			let group = renderer.frame_bind_group(&prepared, &uniform, &renderer.no_light_bindings(&prepared), renderer.plain_frame_views());
			let vertices = [(-12.0, -12.0), (12.0, -12.0), (12.0, 12.0), (-12.0, 12.0)].map(|(x, y)| Vertex {
				position: [x, y, if flat { 0.0 } else { offset + 0.5 * x }],
				uv: [0.5 + x, 0.5],
				normal: Vec3::Z.to_array(),
				tangent: Vec4::X.to_array(),
				..Default::default()
			});
			let buffer = lease.buffer("plane vertices", BufferUsages::VERTEX, bytemuck::cast_slice(&vertices));
			let mut transform = Mat4::from_translation(world - offset * Vec3::Z);
			if flat {
				transform.z_axis = Vec4::ZERO;
				transform.x_axis.z = 0.5;
			}
			// Identity deliberately leaves the flat case's local normal facing +Z.
			let mut instance = InstanceData { model: transform.to_cols_array_2d(), normal_matrix: Mat4::IDENTITY.to_cols_array_2d(), color: [1.0; 4], ..InstanceData::zeroed() };
			for mobile in [false, true] {
				let targets = super::AoTargets::new(&lease, view.width, view.height, None, false, mobile);
				let normals = targets.textures.iter().find(|t| t.format() == super::AO_NORMAL_FORMAT && t.sample_count() == 1 && t.width() == view.width).unwrap();
				for (coverage, masked) in [(false, false), (true, false), (true, true)] {
					instance.flags[1] = if masked { TEX_COLOR } else { 0 };
					gpu.write_buffer(&prepared.instances, 0, bytemuck::bytes_of(&instance));
					let binding = if masked { &mask } else { &material };
					let mut encoder = gpu.device.create_command_encoder(&Default::default());
					let opaque = (!coverage).then_some((&buffer, &indices, 0..6, 0, true));
					let covered = coverage.then_some((&buffer, &indices, 0..6, 0, true, binding));
					targets.encode(&lease, &mut encoder, &renderer.pipelines, &group, &camera, opaque.into_iter(), covered.into_iter(), &Profile::new(&gpu));
					// Keep the original strip, or straddle the mask well outside its filtered transition.
					let copy = |encoder: &mut wgpu::CommandEncoder, base: u64| {
						let spans = if masked { [128, 176] } else { [144, 160] };
						for (i, x) in spans.into_iter().enumerate() {
							let mut source = normals.as_image_copy();
							source.origin = wgpu::Origin3d { x, y: 80, z: 0 };
							let layout = wgpu::TexelCopyBufferLayout { offset: base + i as u64 * 128, ..Default::default() };
							encoder.copy_texture_to_buffer(source, wgpu::TexelCopyBufferInfo { buffer: &read, layout }, wgpu::Extent3d { width: 16, height: 1, depth_or_array_layers: 1 });
						}
					};
					copy(&mut encoder, 0);
					if let Some((samples, depth)) = &targets.samples {
						// Both texels pass fs_cutout_depth. Only exact depth matches with vs_main
						// turn white samples black, so even one mismatched sample affects the resolve.
						let mut color = super::white(samples).unwrap();
						color.resolve_target = Some(&targets.normals);
						let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
							color_attachments: &[Some(color)],
							depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: depth, depth_ops: None, stencil_ops: None }),
							..Default::default()
						});
						pass.set_pipeline(&equal);
						pass.set_bind_group(0, &group, &[]);
						pass.set_bind_group(1, binding, &[]);
						pass.set_vertex_buffer(0, buffer.slice(..));
						pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
						pass.draw_indexed(0..6, 0, 0..1);
						drop(pass);
						copy(&mut encoder, 256);
					}
					let submission = gpu.submit([encoder.finish()]);
					let (tx, rx) = std::sync::mpsc::channel();
					read.slice(..).map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
					gpu.wait_mapped(submission, &rx).unwrap().unwrap();
					{
						let mapped = read.slice(..).get_mapped_range();
						let pixels = bytemuck::cast_slice::<u8, [u16; 4]>(&mapped);
						for (i, &[x, y, z, a]) in pixels[..32].iter().enumerate() {
							let rejected = masked && i < 16;
							if targets.samples.is_some() {
								assert_eq!(pixels[32 + i][3], half(if rejected { 1.0 } else { 0.0 }), "depth at {world:?}, coverage {coverage}, masked {masked}, pixel {i}");
							}
							if rejected {
								assert_eq!([x, y, z, a], [0; 4], "223 at {world:?}, mobile {mobile}, pixel {i}");
								continue;
							}
							assert!(x.abs_diff(half(expected.x)) <= 8 && (y & 0x7fff) <= half(0.005) && z.abs_diff(half(expected.z)) <= 8 && a == half(1.0),
								"offset {offset}, world {world:?}, flat {flat}, mobile {mobile}, coverage {coverage}, masked {masked}, pixel {i}: {x:x} {y:x} {z:x} {a:x}");
						}
					}
					read.unmap();
				}
				targets.release(&lease);
			}
		}
	}
