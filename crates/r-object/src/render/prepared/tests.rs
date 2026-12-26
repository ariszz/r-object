	use super::*;
	use crate::render::fixture_state::{FixtureState, file_uri};
	use crate::scene::{Decal, Highlight, Skeleton};
	use std::time::Duration;

	fn key(scene: &Scene, neon_share: f32, light_grid: bool) -> Vec<u8> {
		super::key(scene, neon_share, light_grid).flat()
	}

	fn scene() -> Scene {
		let document =
			crate::scene::load::read_bytes(br#"<roblox version="4"><Item class="Part" referent="RBX0"><Properties><string name="Name">Box</string></Properties></Item></roblox>"#)
				.unwrap();
		crate::scene::extract::extract(&document)
	}

	fn changed(base: &Scene, change: impl FnOnce(&mut Scene)) {
		let mut other = base.clone();
		change(&mut other);
		assert_ne!(key(base, 1.0, true), key(&other, 1.0, true));
	}

	#[test]
	fn edits_to_parts_and_materials_invalidate_preparation() {
		let base = scene();
		assert_eq!(base.parts.len(), 1);
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).cframe.translation.x += 1.0);
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).size.y += 1.0);
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).transparency = 0.6);
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).cast_shadow = false);
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).geometry = Geometry::Ball);
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).color.x = 0.2);
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).texture = Some("texture".into()));
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).surfaces[0] = 3);
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).seed ^= 1);
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).own_material = Some(1088));
		let decal = Decal { surface: Default::default(), face: 0, texture: "decal".into(), color: Vec3::ONE, transparency: 0.5, z_index: 1, tiling: None, uv_offset: [0.0; 2], uv_scale: [1.0; 2] };
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).decals.push(decal.clone()));
		let mut with_decal = base.clone();
		Arc::make_mut(&mut with_decal.parts[0]).decals.push(decal);
		changed(&with_decal, |scene| Arc::make_mut(&mut scene.parts[0]).decals[0].uv_offset[1] = 0.5);
		changed(&with_decal, |scene| Arc::make_mut(&mut scene.parts[0]).decals[0].uv_scale[1] = 0.75);
		changed(&base, |scene| scene.materials.use_2022 = false);
		changed(&base, |scene| scene.materials.overrides.push((256, "Variant".into())));
		changed(&base, |scene| scene.kept_glass.push(0));
		// a ViewportFrame's MeshParts draw their vertex alpha
		changed(&base, |scene| scene.in_viewport_frame(crate::scene::environment::ViewportLighting { ambient: Vec3::ONE, light_color: Vec3::ZERO, light_direction: Vec3::NEG_Y, sky: None }));
		changed(&base, |scene| {
			scene.highlights.push(Highlight { parts: vec![0], fill_color: Vec3::ONE, fill_transparency: 0.0, outline_color: Vec3::ONE, outline_transparency: 0.0, depth_mode: 0 })
		});
		assert_ne!(key(&base, 1.0, true), key(&base, 0.5, true));
		assert_ne!(key(&base, 1.0, true), key(&base, 1.0, false));
	}

	#[test]
	fn key_preserves_float_bits_and_skeleton_content() {
		let mut base = scene();
		Arc::make_mut(&mut base.parts[0]).reflectance = 0.0;
		changed(&base, |scene| Arc::make_mut(&mut scene.parts[0]).reflectance = -0.0);
		Arc::make_mut(&mut base.parts[0]).skeleton = Some(Arc::new(Skeleton { bones: [(Arc::from("Bone"), Affine3A::IDENTITY)].into_iter().collect(), face: None }));
		changed(&base, |scene| Arc::make_mut(Arc::make_mut(&mut scene.parts[0]).skeleton.as_mut().unwrap()).bones.get_mut("Bone").unwrap().translation.x += 1.0);
		changed(&base, |scene| Arc::make_mut(Arc::make_mut(&mut scene.parts[0]).skeleton.as_mut().unwrap()).face = Some([0.5; crate::scene::bones::FACE_CONTROLS.len()]));
		assert_eq!(key(&base, 1.0, true), key(&base.clone(), 1.0, true));
	}

	/// A preparation made under failures stands for a fresh one until the first of them is retried
	/// (the earlier of before and after it), while the caches let go of none; none when they remember
	/// none after it, let go of one during it, or the first is due already.
	#[test]
	fn a_retry_holds_until_the_first_failure_is_retried() {
		let now = Instant::now();
		let at = |seconds: u64| Some(now + Duration::from_secs(seconds));
		let retry = Retry::of(Failures { retried: None, dropped: 3 }, Failures { retried: at(20), dropped: 3 }).unwrap();
		assert!(retry.holds(now, 3));
		assert!(!retry.holds(now, 4), "a failure let go of");
		assert!(!retry.holds(now + Duration::from_secs(21), 3), "the first failure retried");
		let earlier = Retry::of(Failures { retried: at(5), dropped: 0 }, Failures { retried: at(20), dropped: 0 }).unwrap();
		assert!(earlier.holds(now + Duration::from_secs(4), 0) && !earlier.holds(now + Duration::from_secs(6), 0), "a failure met before the preparation");
		assert!(Retry::of(Failures { retried: at(5), dropped: 0 }, Failures { retried: None, dropped: 0 }).is_none(), "no failure remembered after it");
		assert!(Retry::of(Failures { retried: None, dropped: 0 }, Failures { retried: at(20), dropped: 1 }).is_none(), "one let go of during it");
		assert!(Retry::of(Failures { retried: Some(now), dropped: 0 }, Failures { retried: at(20), dropped: 0 }).is_none(), "due already");
		let both = Failures::default().and((at(9), 1)).and((None, 2)).and((at(4), 0));
		assert_eq!((both.retried, both.dropped), (at(4), 3));
	}

	/// A scene prepared twice in a row without being kept is repeated the second time; a third is noted
	/// anew.
	#[test]
	fn a_scene_prepared_again_is_repeated() {
		let preparations = Preparations::new(1 << 20);
		let first = super::key(&scene(), 1.0, true);
		let mut other = scene();
		Arc::make_mut(&mut other.parts[0]).size.x += 1.0;
		let other = super::key(&other, 1.0, true);
		assert!(!preparations.repeated(&first));
		assert!(!preparations.repeated(&other));
		assert!(preparations.repeated(&first));
		assert!(!preparations.repeated(&first), "noted again after it repeated");
		assert!(preparations.repeated(&other));
	}

	/// A key reads each local file's stamp once for all the parts naming it, and the next key reads it
	/// again: a file rewritten between them changes the key.
	#[test]
	fn a_keys_local_files_are_stamped_for_that_key_alone() {
		let state = FixtureState::new("key-stamps");
		let path = state.path().join("sign.png");
		std::fs::write(&path, [1u8; 16]).unwrap();
		let uri = file_uri(&path);
		let mut base = scene();
		let decal = Decal { surface: Default::default(), face: 5, texture: uri.clone(), color: Vec3::ONE, transparency: 0.0, z_index: 1, tiling: None, uv_offset: [0.0; 2], uv_scale: [1.0; 2] };
		Arc::make_mut(&mut base.parts[0]).decals.push(decal);
		base.parts.push(base.parts[0].clone());
		let before = super::key(&base, 1.0, true);
		assert!(before.parts[0][..] == before.parts[1][..], "both parts stamped alike");
		assert!(STAMPED.with_borrow(Option::is_none), "no stamps kept past the key");
		std::fs::write(&path, [2u8; 32]).unwrap();
		let after = super::key(&base, 1.0, true);
		assert!(before.parts[0][..] != after.parts[0][..], "the rewritten file's new stamp");
	}

	#[test]
	fn lighting_and_highlight_style_are_prepared_per_frame() {
		let mut base = scene();
		base.highlights.push(Highlight { parts: vec![0], fill_color: Vec3::ONE, fill_transparency: 0.0, outline_color: Vec3::ONE, outline_transparency: 0.0, depth_mode: 0 });
		let mut other = base.clone();
		other.environment.clock_time = 18.0;
		other.highlights[0].fill_color = Vec3::ZERO;
		assert_eq!(key(&base, 1.0, true), key(&other, 1.0, true));
	}
