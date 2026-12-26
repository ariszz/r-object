//! What the crate `test-kit` has of `render::recorded_mesh_sort_tests`, which itself is in `tests-docs`

use super::*;

/// A FileMesh 2.00 of squares facing both ways along Z, each a middle and half its side.
#[doc(hidden)]
pub fn squares(squares: &[(Vec3, f32)]) -> Vec<u8> {
	let mut bytes = b"version 2.00\n".to_vec();
	bytes.extend_from_slice(&12u16.to_le_bytes());
	bytes.extend_from_slice(&[40, 12]);
	bytes.extend_from_slice(&(squares.len() as u32 * 8).to_le_bytes());
	bytes.extend_from_slice(&(squares.len() as u32 * 4).to_le_bytes());
	for &(middle, half) in squares {
		for facing in [1.0, -1.0] {
			for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
				let at = middle + Vec3::new(x * facing, y, 0.0) * half;
				for value in [at.x, at.y, at.z, 0.0, 0.0, facing, 0.5, 0.5] {
					bytes.extend_from_slice(&value.to_le_bytes());
				}
				bytes.extend_from_slice(&[255, 127, 127, 127]);
				bytes.extend_from_slice(&[255; 4]);
			}
		}
	}
	for first in (0..squares.len() as u32 * 8).step_by(4) {
		for index in [0, 1, 2, 0, 2, 3] {
			bytes.extend_from_slice(&(first + index).to_le_bytes());
		}
	}
	bytes
}
