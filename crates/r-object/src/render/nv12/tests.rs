	use super::*;
	use super::super::{gpu::Gpu, reuse::Reuse};

	#[test]
	fn bt709_primary_colours_and_integer_alpha() {
		for (rgba, expected) in [
			([0, 0, 0, 255], [16, 128, 128]),
			([255, 255, 255, 255], [235, 128, 128]),
			([255, 0, 0, 255], [63, 102, 240]),
			([0, 255, 0, 255], [173, 42, 26]),
			([0, 0, 255, 255], [32, 240, 118]),
			([255, 0, 0, 128], [39, 115, 184]),
		] {
			let output = from_rgba(&rgba.repeat(4), 2, 2, true);
			assert_eq!(&output[..4], &[expected[0]; 4]);
			assert_eq!(&output[4..], &expected[1..]);
		}
	}

	#[test]
	fn gpu_conversion_matches_cpu_with_partial_words_and_multiple_dispatch_rows() {
		let gpu = Gpu::new().expect("a GPU (or the software adapter)");
		let conversion = Conversion::new(&gpu.device, None);
		let reuse = Reuse::default();
		for (width, height) in [(2, 2), (6, 2), (258, 258)] {
			for flatten in [false, true] {
				let rgba: Vec<u8> = (0..width * height * 4).map(|index| ((index * 73 + index / 19 * 11) % 256) as u8).collect();
				let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
					label: Some("NV12 test"), size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
					mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
					format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
				});
				gpu.queue.write_texture(wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All }, &rgba,
					wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
					wgpu::Extent3d { width, height, depth_or_array_layers: 1 });
				let lease = reuse.lease(&gpu);
				let mut encoder = gpu.device.create_command_encoder(&Default::default());
				let readback = conversion.encode(&mut encoder, &lease, &texture.create_view(&Default::default()), (width, height), flatten, &Profile::new(&gpu));
				let submission = gpu.queue.submit([encoder.finish()]);
				let (sender, ready) = std::sync::mpsc::channel();
				let slice = readback.buffer.slice(..readback.bytes_per_row as u64);
				slice.map_async(wgpu::MapMode::Read, move |result| { sender.send(result).unwrap(); });
				gpu.device.poll(wgpu::PollType::Wait { submission_index: Some(submission), timeout: Some(std::time::Duration::from_secs(60)) }).unwrap();
				ready.recv().unwrap().unwrap();
				let mapped = slice.get_mapped_range();
				let expected = from_rgba(&rgba, width, height, flatten);
				assert!(mapped[..expected.len()].iter().zip(&expected).all(|(&actual, &expected)| actual.abs_diff(expected) <= 1), "{width}x{height}, flatten={flatten}");
				let gpu_stats = read_gpu_stats(&mapped, width, height).expect("GPU brightness stats tail");
				let cpu_stats = crate::video::nv12_brightness(&mapped[..expected.len()], width as usize, height as usize);
				let gpu_mean = gpu_stats.sum as f64 / (width as f64 * height as f64);
				let gpu_luma = ((gpu_mean - 16.0) / 219.0).clamp(0.0, 1.0);
				assert!((gpu_luma - cpu_stats.luma).abs() <= 1e-6, "luma mismatch {width}x{height} flatten={flatten}: gpu={gpu_luma} cpu={}", cpu_stats.luma);
				assert_eq!(gpu_stats.bright as u64, cpu_stats.bright, "bright mismatch {width}x{height} flatten={flatten}");
				assert_eq!(gpu_stats.near_white as u64, cpu_stats.near_white, "near_white mismatch {width}x{height} flatten={flatten}");
				drop(mapped);
				readback.buffer.unmap();
			}
		}
	}
