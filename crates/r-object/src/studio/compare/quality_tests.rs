//! Tests of the capture Studio's edit quality (`capture_quality`, `check_quality`).

use super::*;
use crate::render::camera::CameraSpec;

/// `r-object compare` without levels of detail captures at edit quality 21, not at whatever the capture
/// Studio was left at (its default, Automatic, draws no neon glow), and keeps the value before for
/// [`SETTINGS_BACK`].
#[test]
fn compare_captures_at_quality_21() {
	let (code, quality) = capture_quality(None);
	assert_eq!(quality, 21);
	assert!(code.lines().any(|line| line.trim() == "r.EditQualityLevel = 21"), "{code}");
	assert!(code.contains("_G.RObjectQuality = _G.RObjectQuality or r.EditQualityLevel"), "{code}");
	assert!(SETTINGS_BACK.contains("r.EditQualityLevel = _G.RObjectQuality"));
	let lod = crate::lod::Lod { quality: 4, ..Default::default() };
	assert_eq!(capture_quality(Some(lod)), (game_lod_on(4), 4));
}

/// The quality Studio reads back must be the one set: a Studio that ignores it fails the comparison.
#[test]
fn the_capture_quality_is_read_back() {
	assert!(check_quality("Enum.QualityLevel.Level21", 21).is_ok());
	assert!(check_quality("Enum.MeshPartDetailLevel.DistanceBased Enum.QualityLevel.Level04\n", 4).is_ok());
	assert!(check_quality("Enum.QualityLevel.Automatic", 21).is_err());
	assert!(check_quality("Enum.QualityLevel.Level02", 21).is_err());
	assert!(check_quality("Enum.QualityLevel.Level2", 2).is_err());
}

/// Captures are keyed on the quality they were taken at, online and offline alike: one cached at
/// another quality, or before the quality was keyed, is not reused. The same quality finds its own again.
#[cfg(windows)]
#[test]
fn captures_are_keyed_on_their_quality() {
	let camera = CameraSpec::LookAt { eye: [0.0, 5.0, 10.0], target: [0.0; 3], fov: 70.0 }.place(None, 1644, 1116);
	let path = |quality: Option<Option<crate::lod::Lod>>| {
		let mut session = CaptureSession::offline(b"model", "0.750.0.1|2022");
		if let Some(lod) = quality {
			session.key_quality(lod);
		}
		session.set_environment(&Environment::default()).unwrap();
		session.cache_path(&camera)
	};
	let at = |quality| Some(Some(crate::lod::Lod { quality, ..Default::default() }));
	assert_eq!(path(Some(None)), path(Some(None)));
	assert_ne!(path(Some(None)), path(None), "not keyed on the quality");
	assert_ne!(path(Some(None)), path(at(4)));
	assert_ne!(path(Some(None)), path(at(21)), "not keyed on the level of detail");
	assert_ne!(path(at(21)), path(at(4)));
}
