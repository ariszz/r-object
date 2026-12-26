//! What the crate `draw` has of `render::skinning`, which itself is in `effects`

use parking_lot::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

/// Pool of reusable `VERTEX | COPY_DST` buffers for single-use posed skinned meshes (avoids
/// per-frame `create_buffer_init` allocations during clip rendering; `queue.write_buffer` is
/// ordered after already-submitted draws and before the next submit).
#[doc(hidden)]
pub struct VertexBufferPool {
	buffers: Mutex<Vec<wgpu::Buffer>>,
	bytes: AtomicU64,
	max_bytes: u64,
}

impl VertexBufferPool {
	#[doc(hidden)]
	pub fn new(max_bytes: u64) -> Self {
		Self { buffers: Mutex::default(), bytes: AtomicU64::new(0), max_bytes }
	}

	#[doc(hidden)]
	pub fn take(&self, device: &wgpu::Device, min_bytes: u64) -> wgpu::Buffer {
		let size = min_bytes.max(4096).next_power_of_two();
		let mut buffers = self.buffers.lock();
		if let Some(index) = buffers.iter().position(|buffer| buffer.size() == size) {
			let buffer = buffers.swap_remove(index);
			self.bytes.fetch_sub(size, Ordering::Relaxed);
			return buffer;
		}
		drop(buffers);
		device.create_buffer(&wgpu::BufferDescriptor {
			label: Some("skinned mesh pool"),
			size,
			usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
			mapped_at_creation: false,
		})
	}

	pub(crate) fn give_back(&self, buffer: wgpu::Buffer) {
		let size = buffer.size();
		if size > self.max_bytes {
			return;
		}
		let mut buffers = self.buffers.lock();
		let current = self.bytes.load(Ordering::Relaxed);
		if current + size <= self.max_bytes {
			buffers.push(buffer);
			self.bytes.store(current + size, Ordering::Relaxed);
		}
	}

	#[doc(hidden)]
	pub fn clear(&self) -> u64 {
		let mut buffers = self.buffers.lock();
		buffers.clear();
		self.bytes.swap(0, Ordering::Relaxed)
	}
}
