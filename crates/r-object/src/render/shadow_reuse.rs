//! Shadow maps whose caster buffers and projection inputs have not changed. Maps are published
//! only after all their passes have been submitted, then stay read-only. Entries refer weakly to
//! the immutable geometry so they cannot keep a model alive past its preparation cache.
//!
//! A map let go of goes back to the render targets' pool (reuse) when no frame holds it (a frame
//! that drew with it holds it through its lease until it is submitted): the next map kept takes it.
//! Clips drawing the same moments at once (eight of one map clip) kept a 1080p sun atlas (84 MB) a
//! frame, each made by the driver and dropped again a frame later.

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use glam::Vec3;
use parking_lot::Mutex;

use super::SunCascade;
use super::prepared::PreparedGeometry;
use super::reuse::Reuse;

const KEPT_FOR: Duration = Duration::from_secs(30);
const KEPT_MAPS: usize = 8;

#[derive(Clone)]
#[doc(hidden)]
pub struct Maps {
	/// The sun's atlas, or the local lights' warped moments (`light_point_moments`)
	pub view: wgpu::TextureView,
	/// The sun's atlas: where it holds each cascade (none for a local light's maps)
	pub places: Vec<super::SunPlace>,
	pub bytes: u64,
}

struct Kept {
	geometry: Weak<PreparedGeometry>,
	key: Vec<u8>,
	/// Held too by every frame drawing with them, until it is submitted
	maps: Arc<Maps>,
	/// The textures its maps are views of
	textures: Vec<wgpu::Texture>,
	used: Instant,
}

impl Kept {
	fn live(&self, kept_for: Duration) -> bool {
		self.used.elapsed() < kept_for && self.geometry.strong_count() > 0
	}

	/// Its texture to the pool, unless a frame still holds it (then it goes when that is done).
	fn let_go(self, reuse: &Reuse) {
		if Arc::strong_count(&self.maps) == 1 {
			for texture in self.textures {
				reuse.give_back(texture);
			}
		}
	}
}

struct Seen {
	geometry: Weak<PreparedGeometry>,
	key: Vec<u8>,
	used: Instant,
}

#[doc(hidden)]
pub struct Shadows {
	kept: Mutex<Vec<Kept>>,
	seen: Mutex<Vec<Seen>>,
	budget: u64,
	/// [`KEPT_FOR`]
	kept_for: Duration,
}

impl Shadows {
	pub fn new(budget: u64) -> Self {
		Self { kept: Mutex::default(), seen: Mutex::default(), budget, kept_for: crate::testing::kept_for(KEPT_FOR) }
	}

	/// The maps kept for `key`: the caller holds them until its frame is submitted.
	pub fn get(&self, geometry: &Arc<PreparedGeometry>, key: &[u8], reuse: &Reuse) -> Option<Arc<Maps>> {
		let mut kept = self.kept.lock();
		Self::expire(&mut kept, reuse, self.kept_for);
		let entry = kept.iter_mut().find(|entry| entry.key == key && Weak::ptr_eq(&entry.geometry, &Arc::downgrade(geometry)))?;
		entry.used = Instant::now();
		Some(entry.maps.clone())
	}

	fn expire(kept: &mut Vec<Kept>, reuse: &Reuse, kept_for: Duration) {
		let mut index = 0;
		while index < kept.len() {
			if kept[index].live(kept_for) {
				index += 1;
			} else {
				kept.swap_remove(index).let_go(reuse);
			}
		}
	}

	/// A changing projection (a turntable or the time of day) should keep using the texture pool,
	/// rather than retaining an atlas that will never be sampled again and allocating a new one.
	pub fn repeated(&self, geometry: &Arc<PreparedGeometry>, key: &[u8]) -> bool {
		let geometry = Arc::downgrade(geometry);
		let mut seen = self.seen.lock();
		seen.retain(|entry| entry.used.elapsed() < self.kept_for && entry.geometry.strong_count() > 0);
		if let Some(entry) = seen.iter_mut().find(|entry| entry.key == key && Weak::ptr_eq(&entry.geometry, &geometry)) {
			entry.used = Instant::now();
			return true;
		}
		if seen.len() >= KEPT_MAPS {
			let oldest = seen.iter().enumerate().min_by_key(|(_, entry)| entry.used).map(|(index, _)| index).unwrap();
			seen.swap_remove(oldest);
		}
		seen.push(Seen { geometry, key: key.to_vec(), used: Instant::now() });
		false
	}

	/// Whether the maps were retained: the caller then removes their texture from its lease.
	pub fn insert(&self, geometry: &Arc<PreparedGeometry>, key: Vec<u8>, maps: Maps, textures: Vec<wgpu::Texture>, reuse: &Reuse) -> bool {
		if maps.bytes > self.budget {
			return false;
		}
		let geometry = Arc::downgrade(geometry);
		let mut kept = self.kept.lock();
		Self::expire(&mut kept, reuse, self.kept_for);
		if let Some(index) = kept.iter().position(|entry| entry.key == key && Weak::ptr_eq(&entry.geometry, &geometry)) {
			kept.swap_remove(index).let_go(reuse);
		}
		kept.push(Kept { geometry, key, maps: Arc::new(maps), textures, used: Instant::now() });
		let mut total: u64 = kept.iter().map(|entry| entry.maps.bytes).sum();
		while total > self.budget || kept.len() > KEPT_MAPS {
			let oldest = kept.iter().enumerate().min_by_key(|(_, entry)| entry.used).map(|(index, _)| index).unwrap();
			let entry = kept.swap_remove(oldest);
			total -= entry.maps.bytes;
			entry.let_go(reuse);
		}
		true
	}

	pub fn trim(&self, reuse: &Reuse) {
		Self::expire(&mut self.kept.lock(), reuse, self.kept_for);
		self.seen.lock().retain(|entry| entry.used.elapsed() < self.kept_for && entry.geometry.strong_count() > 0);
	}

	/// Lets go of every kept map (not to the pool); returns their bytes.
	pub fn clear(&self) -> u64 {
		self.seen.lock().clear();
		std::mem::take(&mut *self.kept.lock()).iter().map(|entry| entry.maps.bytes).sum()
	}

	pub fn stats(&self) -> (usize, u64) {
		let kept = self.kept.lock();
		(kept.len(), kept.iter().map(|entry| entry.maps.bytes).sum())
	}
}

#[doc(hidden)]
pub fn local_key(lights: &[super::ShadowLight], size: u32) -> Vec<u8> {
	let mut key = vec![0];
	key.extend_from_slice(&size.to_le_bytes());
	for light in lights {
		let (origin, aim) = (light.origin, light.aim);
		key.extend_from_slice(bytemuck::cast_slice(&[origin.x, origin.y, origin.z, light.reach, aim.x, aim.y, aim.z, aim.w, light.near, light.face, light.range, light.side as f32, light.blur, light.across]));
	}
	key
}

#[doc(hidden)]
pub fn sun_key(cascades: &[SunCascade], direction: Vec3) -> Vec<u8> {
	let mut key = vec![1];
	key.extend_from_slice(bytemuck::cast_slice(&direction.to_array()));
	for cascade in cascades {
		// (`holds` only picks the map a point reads)
		let SunCascade { index, center, radius, holds: _, texels, view_proj, far, reach, weights, taps, half, read } = cascade;
		key.extend_from_slice(&(*index as u64).to_le_bytes());
		key.extend_from_slice(&texels.to_le_bytes());
		key.extend_from_slice(bytemuck::cast_slice(&[center.x, center.y, center.z, *radius, *far, *reach, *half]));
		key.extend_from_slice(bytemuck::cast_slice(weights));
		key.extend_from_slice(&taps.to_le_bytes());
		key.extend_from_slice(bytemuck::cast_slice(read.as_flattened()));
		key.extend_from_slice(bytemuck::cast_slice(&view_proj.to_cols_array()));
	}
	key
}

#[cfg(test)]
mod tests {
	use super::*;
	use glam::Mat4;

	#[test]
	fn local_maps_follow_order_origin_reach_aim_range_and_resolution() {
		let light = |origin: Vec3, reach: f32| super::super::ShadowLight { origin, reach, aim: glam::Vec4::ZERO, near: 0.05, face: 0.0, range: reach, side: 384, blur: 0.0823, across: 1.0 };
		let lights = [light(Vec3::ZERO, 10.0), light(Vec3::X, 20.0)];
		let key = local_key(&lights, 128);
		assert_ne!(key, local_key(&[lights[1], lights[0]], 128));
		assert_ne!(key, local_key(&[light(Vec3::Y, 10.0), lights[1]], 128));
		assert_ne!(key, local_key(&[light(Vec3::ZERO, 11.0), lights[1]], 128));
		assert_ne!(key, local_key(&[super::super::ShadowLight { aim: glam::Vec4::new(0.0, 0.0, 1.0, 0.1), ..lights[0] }, lights[1]], 128));
		// the Range a point light's moments go over: two lights at one place share the longest (shared_graze_ranges)
		assert_ne!(key, local_key(&[super::super::ShadowLight { range: 40.0, ..lights[0] }, lights[1]], 128));
		assert_ne!(key, local_key(&[super::super::ShadowLight { side: 256, ..lights[0] }, lights[1]], 128));
		assert_ne!(key, local_key(&lights, 256));
	}

	#[test]
	fn sun_maps_follow_projection_culling_and_blur_inputs() {
		let mut cascades = [SunCascade { index: 0, center: Vec3::ZERO, radius: 10.0, holds: 10.0, texels: 128, view_proj: Mat4::IDENTITY, far: 100.0, reach: 50.0, weights: [[1.0; 16]; 2], taps: 1, half: 10.0, read: [[0; 2], [127; 2]] }];
		let key = sun_key(&cascades, Vec3::Y);
		assert_ne!(key, sun_key(&cascades, Vec3::X));
		cascades[0].center.x += 1.0;
		assert_ne!(key, sun_key(&cascades, Vec3::Y));
		cascades[0].center.x -= 1.0;
		cascades[0].weights[1][1] = 0.5;
		assert_ne!(key, sun_key(&cascades, Vec3::Y));
		cascades[0].weights[1][1] = 1.0;
		cascades[0].view_proj = Mat4::from_translation(Vec3::Z);
		assert_ne!(key, sun_key(&cascades, Vec3::Y));
		cascades[0].view_proj = Mat4::IDENTITY;
		cascades[0].read[1][0] = 95;
		assert_ne!(key, sun_key(&cascades, Vec3::Y));
	}
}
