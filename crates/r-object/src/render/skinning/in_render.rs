//! What the crate `render` has of `render::skinning`, which itself is in `effects`

use super::*;
use anyhow::Result;
use anyhow::anyhow;
use crate::scene::Geometry;
use crate::scene::Part;
use glam::Affine3A;
use glam::Vec3A;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use super::super::geometry;
use super::super::resources::LoadError;
use super::super::resources::LoadOutcome;
use wgpu::util::DeviceExt;

impl Renderer {
	/// The mesh to draw for a part (`drawn` from `part_mesh`): a posed copy when its Bones deform its
	/// skinned mesh, else `drawn` unchanged. `live`: the part's index in a live scene (`Scene::live`).
	#[doc(hidden)]
	pub fn skinned(&self, part: &Part, drawn: (Arc<GpuMesh>, Affine3A, bool), live: Option<usize>) -> (Arc<GpuMesh>, Affine3A, bool) {
		self.skinned_checked(part, drawn, live).0
	}

	#[doc(hidden)]
	pub fn load_skin_source(&self, uri: &str) -> Result<(Arc<SkinSource>, String)> {
		let local_snap = super::super::local_snapshot_for(uri);
		let stamped = match &local_snap {
			Some((_, snap)) => snap.stamp.stamp_uri(uri),
			None => super::super::content_key(uri),
		};
		let source = if let Some(stream) = self.mesh_stream() {
			self.skins.sources.ready(&stamped).unwrap_or_else(|| Err(stream.skin(self, uri)))?
		} else {
			self.skins.sources.get_or_load_checked(&stamped, &self.assets, || self.skin_source(uri, local_snap.as_ref(), &stamped))?
		};
		Ok((source, stamped))
	}

	pub(crate) fn record_live_skin_stats(&self, skin_ns: u64, upload_ns: u64, bytes: u64) {
		let totals = &self.skins.totals;
		totals[0].fetch_add(1, Ordering::Relaxed);
		totals[1].fetch_add(skin_ns, Ordering::Relaxed);
		totals[2].fetch_add(upload_ns, Ordering::Relaxed);
		totals[3].fetch_add(bytes, Ordering::Relaxed);
	}

	/// Like [`Renderer::skinned`], also returning `false` when a local skin source moved while
	/// being read (even if the resulting bone matrices were identity or the mesh had no bones).
	pub(crate) fn skinned_checked(&self, part: &Part, drawn: (Arc<GpuMesh>, Affine3A, bool), live: Option<usize>) -> ((Arc<GpuMesh>, Affine3A, bool), bool) {
		let (Some(skeleton), Geometry::MeshPart { mesh: uri, .. }) = (&part.skeleton, &part.geometry) else {
			return (drawn, true);
		};
		match self.posed_mesh(uri, skeleton, part, &drawn.0, &drawn.1, live) {
			Ok((Some(mesh), stable)) => ((mesh, drawn.1, drawn.2), stable),
			Ok((None, stable)) => (drawn, stable),
			Err(_) => (drawn, !super::super::names_local_file(uri)),
		}
	}

	fn posed_mesh(&self, uri: &str, skeleton: &Skeleton, part: &Part, bind: &Arc<GpuMesh>, local: &Affine3A, live: Option<usize>) -> Result<(Option<Arc<GpuMesh>>, bool)> {
		let (source, stamped) = self.load_skin_source(uri)?;
		// Only cache a posed/live mesh when both the skin source and bind mesh are proven to match
		// the same local-file stamp (or are both remote).
		let proof = match (&source.proof, &bind.proof) {
			(StampProof::Remote, StampProof::Remote) => StampProof::Remote,
			(StampProof::Proven(a), StampProof::Proven(b)) if a == b && *a == stamped => StampProof::Proven(stamped.clone()),
			_ => StampProof::Moved,
		};
		let stable = !matches!(proof, StampProof::Moved);
		let Some(mesh_scale) = MeshScale::of(local).filter(|_| !source.bones.is_empty()) else {
			return Ok((None, stable));
		};
		let mut matrices = bone_matrices(&source.bones, skeleton, &part.cframe, mesh_scale);
		if let (Some(facs), Some(face)) = (&source.facs, &skeleton.face) {
			face_matrices(&mut matrices, facs, face, &source.bones, mesh_scale);
		}
		if matrices.iter().all(is_identity) && !source.unweighted {
			return Ok((None, stable));
		}
		// where the world origin is in the part (unweighted vertices land there)
		let origin = part.cframe.inverse().translation;
		let mut hash = 0xcbf29ce484222325u64;
		let quantized = live.is_some() || skin_cache_quantized();
		let mix = |hash: &mut u64, values: &[f32]| {
			if quantized {
				hash_values(hash, values.iter().copied());
			} else {
				hash_values_exact(hash, values.iter().copied());
			}
		};
		mix(&mut hash, &mesh_scale.scale.to_array());
		mix(&mut hash, &mesh_scale.centre.to_array());
		if source.unweighted {
			mix(&mut hash, &origin.to_array());
		}
		for matrix in &matrices {
			mix(&mut hash, &matrix.to_cols_array());
		}
		if let Some(index) = live {
			return Ok((Some(self.live_mesh(&stamped, index, hash, &source, &matrices, mesh_scale, origin, bind, proof)), stable));
		}
		let key = format!("{stamped}#{hash:016x}");
		let pose = |pooled: bool| {
			let start = std::time::Instant::now();
			// A kept copy (not `pooled`) is made while other parts wait for it, so on this thread alone. A
			// worker waiting for its own par_iter can run its pool's queued work meanwhile, here another
			// clip's part, which may ask for the copy this thread is making or for one whose maker does
			// the same: two clips of a character standing still hung so.
			let (vertices, drawn) = skin_with_bounds(&source, &matrices, mesh_scale, origin, pooled);
			let skinned = start.elapsed();
			let bytes: &[u8] = bytemuck::cast_slice(&vertices);
			let (vertex_buffer, guard) = if pooled {
				let buffer = self.skins.scratch.take(&self.gpu.device, bytes.len() as u64);
				self.gpu.write_buffer(&buffer, 0, bytes);
				let guard = PooledVertexBuffer::new(self.skins.scratch.clone(), buffer.clone());
				(buffer, Some(guard))
			} else {
				let buffer = self.gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
					label: Some("skinned mesh"),
					contents: bytes,
					usage: wgpu::BufferUsages::VERTEX,
				});
				(buffer, None)
			};
			self.record_live_skin_stats(skinned.as_nanos() as u64, (start.elapsed() - skinned).as_nanos() as u64, bytes.len() as u64);
			Ok(posed_copy(bind, vertex_buffer, bytes.len() as u64, drawn, proof.clone(), guard))
		};
		if !stable {
			self.skins.posed.misses.fetch_add(1, Ordering::Relaxed);
			return Ok((Some(Arc::new(pose(true)?)), false));
		}
		if let Some(mesh) = self.skins.posed.get(&key) {
			return Ok((Some(mesh), true));
		}
		if let Some(mesh) = self.skins.in_flight.lock().get(&key).and_then(std::sync::Weak::upgrade) {
			self.skins.posed.hits.fetch_add(1, Ordering::Relaxed);
			return Ok((Some(mesh), true));
		}
		let first = {
			let mut seen = self.skins.seen.lock();
			if seen.len() >= SEEN_POSES {
				seen.clear();
			}
			seen.insert(key.clone())
		};
		let mesh = if first {
			self.skins.posed.misses.fetch_add(1, Ordering::Relaxed);
			let mesh = Arc::new(pose(true)?);
			let mut in_flight = self.skins.in_flight.lock();
			if in_flight.len() >= 256 {
				in_flight.retain(|_, weak| weak.strong_count() > 0);
			}
			in_flight.insert(key, Arc::downgrade(&mesh));
			mesh
		} else {
			self.skins.posed.get_or_load(&key, || pose(false))?
		};
		Ok((Some(mesh), true))
	}

	/// A live scene's skinned part: its one buffer, written over when the pose is not the one in it.
	/// A new buffer is allocated and uploaded through a staging copy at the next submit: for one character
	/// (Ruler) scrubbing its idle (two skinned parts, 1.17 MB a pose) the submit took 1.40 ms a frame
	/// against 0.34 with the camera turning; written over, the vertices are the only upload.
	#[allow(clippy::too_many_arguments)]
	fn live_mesh(&self, uri: &str, index: usize, pose: u64, source: &SkinSource, matrices: &[Affine3A], mesh_scale: MeshScale, origin: Vec3A, bind: &Arc<GpuMesh>, proof: StampProof) -> Arc<GpuMesh> {
		let stable = !matches!(proof, StampProof::Moved);
		let slot = (uri.to_string(), index);
		if stable
			&& let Some(part) = self.skins.live.lock().get(&slot)
			&& part.pose == pose
		{
			return part.mesh.clone();
		}
		let start = std::time::Instant::now();
		let (vertices, drawn) = skin_with_bounds(source, matrices, mesh_scale, origin, true);
		let skinned = start.elapsed();
		let bytes: &[u8] = bytemuck::cast_slice(&vertices);
		let existing = stable
			.then(|| {
				self.skins
					.live
					.lock()
					.get(&slot)
					.filter(|part| part.mesh.vertex_buffer.size() == bytes.len() as u64)
					.map(|part| part.mesh.vertex_buffer.clone())
			})
			.flatten();
		let vertex_buffer = match existing {
			Some(buffer) => buffer,
			None => self.gpu.device.create_buffer(&wgpu::BufferDescriptor { label: Some("live skinned mesh"), size: bytes.len() as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
		};
		// ordered after the draws already submitted with it, before the next submit's
		self.gpu.write_buffer(&vertex_buffer, 0, bytes);
		// the part's one buffer, with this pose's box
		let mesh = Arc::new(posed_copy(bind, vertex_buffer, bytes.len() as u64, drawn, proof, None));
		if stable {
			let mut live = self.skins.live.lock();
			if live.len() >= LIVE_KEPT && !live.contains_key(&slot) {
				live.clear();
			}
			live.insert(slot, LivePart { pose, mesh: mesh.clone() });
		}
		self.record_live_skin_stats(skinned.as_nanos() as u64, (start.elapsed() - skinned).as_nanos() as u64, bytes.len() as u64);
		mesh
	}

	fn skin_source(&self, uri: &str, local_snap: Option<&(std::path::PathBuf, r_object_assets::FileSnapshot)>, stamped: &str) -> std::result::Result<LoadOutcome<SkinSource>, LoadError> {
		let (fetched, proof, keep) = match local_snap {
			Some((path, snap)) => {
				super::super::run_test_read_hook(path);
				match self.assets.fetch_local_with_snapshot(uri, path, *snap) {
					Ok((fetched, verified)) => (fetched, if verified { StampProof::Proven(stamped.to_string()) } else { StampProof::Moved }, verified),
					Err(error) => {
						return Err(if snap.still_unchanged(path) { LoadError::Cached(anyhow!("{error}")) } else { LoadError::Uncached(anyhow!("{error}")) });
					}
				}
			}
			// the file Renderer::load_mesh draws, whose vertices these weights follow
			None => match self.assets.fetch(uri) {
				Ok(fetched) => (fetched, StampProof::Remote, true),
				Err(error) => return Err(LoadError::Cached(anyhow!("{error}"))),
			},
		};
		let mesh = match r_object_mesh::decode_mesh(&fetched.bytes) {
			Ok(mesh) => mesh,
			Err(error) => {
				let err = anyhow!("{uri}: {error}");
				return Err(if keep { LoadError::Cached(err) } else { LoadError::Uncached(err) });
			}
		};
		let Some(skinning) = mesh.skinning.as_ref().filter(|skinning| !skinning.bones.is_empty() && skinning.joints.len() == mesh.vertex_count()) else {
			return Ok(LoadOutcome {
				value: SkinSource { vertices: Vec::new(), joints: Vec::new(), weights: Vec::new(), bones: Vec::new(), used: Vec::new(), used_bits: Vec::new(), unweighted: false, facs: None, bytes: 64, proof },
				keep,
			});
		};
		let cpu = geometry::from_mesh(&mesh);
		let lod0 = cpu.lods.first().cloned().unwrap_or(0..cpu.indices.len() as u32);
		let mut used: Vec<u32> = cpu.indices[lod0.start as usize..lod0.end as usize].to_vec();
		used.sort_unstable();
		used.dedup();
		let used_bits = if used.len() == cpu.vertices.len() {
			Vec::new()
		} else {
			let mut bits = vec![0u64; cpu.vertices.len().div_ceil(64)];
			for &index in &used {
				let idx = index as usize;
				bits[idx >> 6] |= 1u64 << (idx & 63);
			}
			bits
		};
		let count = skinning.bones.len();
		let bones: Vec<SkinBone> = skinning
			.bones
			.iter()
			.map(|bone| {
				let bind = bind_cframe(bone);
				SkinBone { name: bone.name.clone(), bind, bind_rot_inv: bind.matrix3.inverse(), parent: bone.parent.map(usize::from).filter(|&parent| parent < count) }
			})
			.collect();
		let facs = mesh.facs.as_deref().and_then(|blob| facs::Facs::parse(blob, bones.iter().map(|bone| bone.name.as_str())));
		let bytes = (std::mem::size_of_val(cpu.vertices.as_slice()) + skinning.joints.len() * 24 + used.len() * 4 + used_bits.len() * 8) as u64 + facs.as_ref().map_or(0, facs::Facs::bytes);
		let unweighted = used.iter().any(|&index| skinning.weights.get(index as usize).is_some_and(|weights| weights.iter().sum::<f32>() <= 0.0));
		Ok(LoadOutcome {
			value: SkinSource { vertices: cpu.vertices, joints: skinning.joints.clone(), weights: skinning.weights.clone(), bones, used, used_bits, unweighted, facs, bytes, proof },
			keep,
		})
	}
}
