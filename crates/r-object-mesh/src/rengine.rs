//! A solid modeling result's mesh as r-engine writes it: the property `REngineMesh` of a UnionOperation, IntersectOperation
//! or MeshPart that GeometryService:UnionAsync, SubtractAsync or IntersectAsync made (a BinaryString of r-engine's own, not
//! Roblox's mesh encoding). Little-endian, no padding: `RENGMESH`, version 1 (u32), the vertex count V and triangle count T
//! (u32 each), V positions and V normals (3 f32 each), V colours (RGBA u8: the source part's Color), V source faces (u8:
//! `Enum.NormalId` value + 1, 0 where the face has none), T triangles (3 u32 each, counter-clockwise seen from outside).
//! Positions are in the part's frame at its `InitialSize`, as a union's are. Version 2 (a MeshPart's result from a main part with
//! a mesh) is version 1 followed by V UVs (2 f32 each, as a mesh file stores them: (0, 0) the texture's top-left pixel); the
//! parts/solid-modeling page: "The UVs of the main part's mesh are used ... the UVs of faces originating from the other parts
//! are given UVs of (0, 0)".

use crate::{Mesh, MeshError, MeshFormat};

pub(crate) const MAGIC: &[u8; 8] = b"RENGMESH";

pub(crate) fn is_rengine_mesh(bytes: &[u8]) -> bool {
	bytes.starts_with(MAGIC)
}

pub(crate) fn decode(bytes: &[u8]) -> Result<Mesh, MeshError> {
	let word = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).ok_or(MeshError::Truncated("REngineMesh header"));
	let version = word(8)?;
	if !(1..=2).contains(&version) {
		return Err(MeshError::UnsupportedVersion(format!("REngineMesh {version}")));
	}
	let (vertices, triangles) = (word(12)? as usize, word(16)? as usize);
	// 20 header bytes, 29 a vertex (position, normal, colour, face), 12 a triangle; version 2 then 8 a vertex (its UV)
	let per_vertex = if version == 2 { 37 } else { 29 };
	let end = vertices.checked_mul(per_vertex).and_then(|size| size.checked_add(20)).and_then(|size| triangles.checked_mul(12).and_then(|more| size.checked_add(more)));
	let end = end.ok_or(MeshError::Invalid("REngineMesh counts".into()))?;
	let positions: usize = 20;
	let normals = positions + vertices * 12;
	let colors = normals + vertices * 12;
	let faces = colors + vertices * 4;
	let indices = faces + vertices;
	let uvs = indices + triangles * 12;
	if bytes.len() < end {
		return Err(MeshError::Truncated("REngineMesh data"));
	}
	let float = |at: usize| f32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
	let vec3 = |at: usize| [float(at), float(at + 4), float(at + 8)];
	let mesh = Mesh {
		format: MeshFormat::REngine { version },
		positions: (0..vertices).map(|v| vec3(positions + v * 12)).collect(),
		normals: (0..vertices).map(|v| vec3(normals + v * 12)).collect(),
		colors: (0..vertices).map(|v| [bytes[colors + v * 4], bytes[colors + v * 4 + 1], bytes[colors + v * 4 + 2], bytes[colors + v * 4 + 3]]).collect(),
		normal_ids: bytes[faces..faces + vertices].to_vec(),
		indices: (0..triangles * 3).map(|k| u32::from_le_bytes([bytes[indices + k * 4], bytes[indices + k * 4 + 1], bytes[indices + k * 4 + 2], bytes[indices + k * 4 + 3]])).collect(),
		uvs: if version == 2 { (0..vertices).map(|v| [float(uvs + v * 8), float(uvs + v * 8 + 4)]).collect() } else { Vec::new() },
		..Mesh::default()
	};
	if let Some(&bad) = mesh.indices.iter().find(|&&index| index as usize >= vertices) {
		return Err(MeshError::Invalid(format!("REngineMesh index {bad} past its {vertices} vertices")));
	}
	let count = mesh.indices.len() as u32;
	Ok(Mesh { lods: crate::single_lod(count), ..mesh })
}

#[cfg(test)]
mod tests {
	use super::*;

	/// What r-engine's `mesh_bytes` writes for triangles, each with its own three vertices
	fn written(triangles: &[([[f32; 3]; 3], [u8; 3], u8)]) -> Vec<u8> {
		written_with(triangles, None)
	}

	/// [`written`], version 2 with each triangle's corners' UVs
	fn written_with(triangles: &[([[f32; 3]; 3], [u8; 3], u8)], uvs: Option<&[[[f32; 2]; 3]]>) -> Vec<u8> {
		let count = triangles.len() as u32;
		let mut out = MAGIC.to_vec();
		for word in [if uvs.is_some() { 2 } else { 1 }, count * 3, count] {
			out.extend_from_slice(&word.to_le_bytes());
		}
		for (corners, _, _) in triangles {
			for corner in corners {
				for value in corner {
					out.extend_from_slice(&value.to_le_bytes());
				}
			}
		}
		for (corners, _, _) in triangles {
			let [a, b, c] = corners;
			let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
			let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
			let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
			let normal = if length > 0.0 { n.map(|x| x / length) } else { [0.0; 3] };
			for _ in 0..3 {
				for value in normal {
					out.extend_from_slice(&value.to_le_bytes());
				}
			}
		}
		for (_, color, _) in triangles {
			for _ in 0..3 {
				out.extend_from_slice(&[color[0], color[1], color[2], 255]);
			}
		}
		for (_, _, face) in triangles {
			out.extend_from_slice(&[*face; 3]);
		}
		for index in 0..count * 3 {
			out.extend_from_slice(&index.to_le_bytes());
		}
		for corners in uvs.unwrap_or_default() {
			for corner in corners {
				for value in corner {
					out.extend_from_slice(&value.to_le_bytes());
				}
			}
		}
		out
	}

	#[test]
	fn a_result_reads_back_with_its_parts_colours_and_faces() {
		let bytes = written(&[([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], [255, 0, 0], 3), ([[0.0, 0.0, 1.0], [0.0, 1.0, 1.0], [1.0, 0.0, 1.0]], [0, 0, 255], 6)]);
		let mesh = crate::decode_union(&bytes).unwrap();
		assert_eq!(mesh.format, MeshFormat::REngine { version: 1 });
		assert_eq!(mesh.vertex_count(), 6);
		assert_eq!(mesh.lod0(), &[0, 1, 2, 3, 4, 5]);
		assert_eq!(mesh.positions[1], [1.0, 0.0, 0.0]);
		assert_eq!(mesh.normals[0], [0.0, 0.0, 1.0]);
		assert_eq!(mesh.normals[3], [0.0, 0.0, -1.0]);
		assert_eq!((mesh.colors[0], mesh.colors[5]), ([255, 0, 0, 255], [0, 0, 255, 255]));
		assert_eq!(mesh.normal_ids, [3, 3, 3, 6, 6, 6]);
		assert_eq!(crate::sniff(&bytes), crate::Kind::Union);
	}

	#[test]
	fn a_short_or_wrong_result_is_refused() {
		let bytes = written(&[([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], [255, 0, 0], 3)]);
		assert!(matches!(decode(&bytes[..bytes.len() - 1]), Err(MeshError::Truncated(_))));
		let mut later = bytes.clone();
		later[8] = 3;
		assert!(matches!(decode(&later), Err(MeshError::UnsupportedVersion(_))));
		// (version 2 without its UVs)
		let mut short = bytes.clone();
		short[8] = 2;
		assert!(matches!(decode(&short), Err(MeshError::Truncated(_))));
		let mut past = bytes.clone();
		let at = past.len() - 4;
		past[at..].copy_from_slice(&9u32.to_le_bytes());
		assert!(matches!(decode(&past), Err(MeshError::Invalid(_))));
	}

	/// A MeshPart's result keeps its main mesh's UVs at each corner (version 2); version 1 has none
	#[test]
	fn a_mesh_parts_result_reads_back_with_its_uvs() {
		let triangle = ([[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], [255, 255, 255], 0);
		let mesh = crate::decode_union(&written_with(&[triangle], Some(&[[[0.25, 0.75], [0.75, 0.75], [0.0, 0.0]]]))).unwrap();
		assert_eq!(mesh.format, MeshFormat::REngine { version: 2 });
		assert_eq!(mesh.uvs, [[0.25, 0.75], [0.75, 0.75], [0.0, 0.0]]);
		assert!(!mesh.uv_v_flipped());
		assert!(crate::decode_union(&written(&[triangle])).unwrap().uvs.is_empty());
	}
}
