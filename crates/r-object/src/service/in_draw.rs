//! What the crate `draw` has of `service`, which itself is in `service`

use super::*;
use serde::Deserialize;
use serde::Serialize;
use std::path::Path;

/// The GPU a service of this state dir started on (`<state dir>/gpu.json`): its Vulkan adapter and the
/// Vulkan loader's driver manifests of its vendor. The next service is started with only those
/// drivers loaded (`VK_LOADER_DRIVERS_SELECT`, [`client`]): the loader otherwise starts every GPU's
/// driver to list its devices, an integrated GPU's for 1.4-2.1 s of a 2.3-3.1 s start beside a
/// discrete one (`examples/gpu_start.rs`, 2026-10-10; 0.5-1.1 s with the discrete GPU's alone).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[doc(hidden)]
pub struct RememberedGpu {
	pub adapter: String,
	pub drivers: String,
	#[serde(default)]
	pub fallback: bool,
}

/// Its file in a state dir (and the content store's, which a state dir without one starts from:
/// output::read_state_file).
#[doc(hidden)]
pub const REMEMBERED_GPU: &str = "gpu.json";

/// The GPU remembered for `state_dir` (else the content store's), if any.
#[doc(hidden)]
pub fn remembered_gpu(state_dir: &Path) -> Option<RememberedGpu> {
	serde_json::from_slice(&output::read_state_file(state_dir, REMEMBERED_GPU)?).ok()
}

/// Remembers `gpu` for `state_dir` and the content store.
#[doc(hidden)]
pub fn write_remembered_gpu(state_dir: &Path, gpu: &RememberedGpu) {
	if let Ok(text) = serde_json::to_string_pretty(gpu) {
		let _ = output::write_state_file(state_dir, REMEMBERED_GPU, text.as_bytes());
	}
}

/// The driver manifests of a vendor's Vulkan driver on Windows (NVIDIA's nv-vk64.json, AMD's
/// amd-vulkan64.json, Intel's igvk64.json), as the loader's globs take them: a `*` only at the ends
/// ("nv-vk*.json" matched nothing, "*nv-vk*" NVIDIA's alone).
pub(crate) fn vendor_drivers(vendor: u32) -> Option<&'static str> {
	match vendor {
		0x10de => Some("*nv-vk*"),
		0x1002 => Some("*amd-vulkan*"),
		0x8086 => Some("*igvk*"),
		_ => None,
	}
}

/// Remembers a discrete Vulkan adapter for `state_dir` so future processes load only its driver
/// manifest. Repairs legacy entries that recorded an empty `drivers` string without marking
/// `fallback = true`, while respecting explicit filter-mismatch tombstones (`fallback = true`).
#[doc(hidden)]
pub fn remember_discrete_gpu(state_dir: &Path, adapter: &wgpu::AdapterInfo) {
	if remembered_gpu(state_dir).is_some_and(|known| known.adapter == adapter.name && (!known.drivers.is_empty() || known.fallback)) {
		return;
	}
	if adapter.backend == wgpu::Backend::Vulkan
		&& adapter.device_type == wgpu::DeviceType::DiscreteGpu
		&& let Some(drivers) = vendor_drivers(adapter.vendor)
	{
		write_remembered_gpu(
			state_dir,
			&RememberedGpu {
				adapter: adapter.name.clone(),
				drivers: drivers.into(),
				fallback: false,
			},
		);
	}
}
