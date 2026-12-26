//! MP4's compact readback: finished display RGB to BT.709 NV12, after all GPU post effects.
//! CPU overlays keep their RGBA readback and use the same matrix after their composition.

use super::{ids, profile::Profile, reuse::Lease};

#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct VideoReadback {
	/// Contact sheets retain the exact lossless image, rather than reconstructing it from YUV.
	pub rgba: bool,
	pub flatten: bool,
}

/// Brightness counts accumulated on the GPU during the NV12 compute pass and appended as a 16-byte
/// tail to the NV12 readback buffer, avoiding a full-frame CPU read over the mapped staging buffer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[doc(hidden)]
pub struct Nv12Stats {
	pub sum: u32,
	pub bright: u32,
	pub near_white: u32,
}

/// Above this pixel count `sum` (`pixels * 235`) could approach `u32::MAX`, so the CPU fallback measures instead.
pub(crate) const MAX_GPU_STATS_PIXELS: u64 = 16_000_000;
pub(crate) const GPU_STATS_BYTES: u64 = 16;

#[doc(hidden)]
pub fn read_gpu_stats(mapped: &[u8], width: u32, height: u32) -> Option<Nv12Stats> {
	let pixels = width as usize * height as usize;
	let aligned = (pixels * 3 / 2).next_multiple_of(4);
	let tail = mapped.get(aligned..aligned + GPU_STATS_BYTES as usize)?;
	Some(Nv12Stats {
		sum: u32::from_le_bytes(tail[0..4].try_into().ok()?),
		bright: u32::from_le_bytes(tail[4..8].try_into().ok()?),
		near_white: u32::from_le_bytes(tail[8..12].try_into().ok()?),
	})
}

#[doc(hidden)]
pub struct Conversion {
	layout: wgpu::BindGroupLayout,
	pipeline: wgpu::ComputePipeline,
}

impl Conversion {
	pub fn new(device: &wgpu::Device, cache: Option<&wgpu::PipelineCache>) -> Self {
		let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
			label: Some("video NV12"),
			entries: &[
				wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: false }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None },
				wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None }, count: None },
				wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
				wgpu::BindGroupLayoutEntry { binding: 3, visibility: wgpu::ShaderStages::COMPUTE, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: false }, has_dynamic_offset: false, min_binding_size: None }, count: None },
			],
		});
		let module = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("video NV12"), source: wgpu::ShaderSource::Wgsl(super::pipelines::shader_source("nv12.wgsl", include_str!("../../shaders/nv12.wgsl"))) });
		let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("video NV12"), bind_group_layouts: &[&layout], push_constant_ranges: &[] });
		let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor { label: Some("video NV12"), layout: Some(&pipeline_layout), module: &module, entry_point: Some("convert"), compilation_options: Default::default(), cache });
		Self { layout, pipeline }
	}

	pub fn encode(&self, encoder: &mut wgpu::CommandEncoder, lease: &Lease, image: &wgpu::TextureView, (width, height): (u32, u32), flatten: bool, profile: &Profile) -> ids::Readback {
		let pixels = width as u64 * height as u64;
		let measure = pixels <= MAX_GPU_STATS_PIXELS;
		let size = (pixels * 3 / 2).next_multiple_of(4);
		let total_size = if measure { size + GPU_STATS_BYTES } else { size };
		let packed = lease.empty_buffer("video NV12", wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC, size);
		let stats = lease.empty_buffer("video NV12 stats", wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST, GPU_STATS_BYTES);
		if measure {
			encoder.clear_buffer(&stats, 0, None);
		}
		let readback = lease.empty_buffer("video NV12 readback", wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, total_size);
		let settings = lease.buffer("video NV12 settings", wgpu::BufferUsages::UNIFORM, bytemuck::cast_slice(&[width, height, u32::from(flatten), u32::from(measure)]));
		let group = lease.device().create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("video NV12"), layout: &self.layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(image) },
				wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &packed, offset: 0, size: std::num::NonZeroU64::new(size) }) },
				wgpu::BindGroupEntry { binding: 2, resource: settings.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &stats, offset: 0, size: std::num::NonZeroU64::new(GPU_STATS_BYTES) }) },
			],
		});
		{
			let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: Some("video NV12"), timestamp_writes: profile.compute_pass("video NV12") });
			pass.set_pipeline(&self.pipeline);
			pass.set_bind_group(0, &group, &[]);
			let groups = (size / 4).div_ceil(64) as u32;
			pass.dispatch_workgroups(groups.min(256), groups.div_ceil(256), 1);
		}
		encoder.copy_buffer_to_buffer(&packed, 0, &readback, 0, size);
		if measure {
			encoder.copy_buffer_to_buffer(&stats, 0, &readback, size, GPU_STATS_BYTES);
		}
		ids::Readback { buffer: readback, bytes_per_row: total_size as u32 }
	}
}

/// The fallback for frames with CPU-composited Highlights or AlwaysOnTop GUIs. The matrix,
/// 2x2 chroma average and alpha rounding match the compute pass; no transfer curve is applied.
#[doc(hidden)]
pub fn from_rgba(rgba: &[u8], width: u32, height: u32, flatten: bool) -> Vec<u8> {
	let pixels = width as usize * height as usize;
	let mut output = vec![0u8; pixels * 3 / 2];
	let rgb = |index: usize| -> [f32; 3] {
		let pixel = &rgba[index * 4..index * 4 + 4];
		std::array::from_fn(|channel| if flatten { ((pixel[channel] as u32 * pixel[3] as u32 + 127) / 255) as f32 } else { pixel[channel] as f32 })
	};
	let luma = |value: [f32; 3]| value[0] * 0.2126 + value[1] * 0.7152 + value[2] * 0.0722;
	let byte = |value: f32| value.round().clamp(0.0, 255.0) as u8;
	// rows on every core (a 1080p frame took ~3 ms on one)
	use rayon::prelude::*;
	let width_px = width as usize;
	let (luma_plane, chroma_plane) = output.split_at_mut(pixels);
	luma_plane.par_chunks_mut(width_px.max(1)).enumerate().for_each(|(row, line)| {
		for (column, output) in line.iter_mut().enumerate() {
			*output = byte(16.0 + luma(rgb(row * width_px + column)) * (219.0 / 255.0));
		}
	});
	chroma_plane.par_chunks_mut(width_px.max(1)).enumerate().for_each(|(pair, line)| {
		let row = pair * 2;
		for column in (0..width_px).step_by(2) {
			let index = row * width_px + column;
			let values = [rgb(index), rgb(index + 1), rgb(index + width_px), rgb(index + width_px + 1)];
			let average: [f32; 3] = std::array::from_fn(|channel| values.iter().map(|value| value[channel]).sum::<f32>() * 0.25);
			let y = luma(average);
			line[column] = byte(128.0 + (average[2] - y) * (224.0 / (255.0 * 1.8556)));
			line[column + 1] = byte(128.0 + (average[0] - y) * (224.0 / (255.0 * 1.5748)));
		}
	});
	output
}

