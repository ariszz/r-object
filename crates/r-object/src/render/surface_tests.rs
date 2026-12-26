	use super::*;
	use crate::render::fixture_state::{FixtureState, file_uri};

	/// A local mesh rewritten under the same path gets a new cache key (the render service lives on
	/// between jobs: a map tool may rewrite its planned meshes in place); asset ids keep theirs.
	#[test]
	fn a_rewritten_local_file_gets_a_new_cache_key() {
		let fixture = FixtureState::new("content-key");
		let file = fixture.path().join("content-key.mesh");
		std::fs::write(&file, b"one").unwrap();
		let uri = file_uri(&file);
		let first = content_key(&uri);
		std::fs::write(&file, b"three").unwrap();
		assert_ne!(first, content_key(&uri));
		assert_eq!(content_key(&format!("{uri}#lod=1")), format!("{}#lod=1", uri) + &content_key(&uri)[uri.len()..]);
		// a path without a scheme, and a drive's, are local files too
		let plain = file.display().to_string();
		std::fs::write(&file, b"one").unwrap();
		assert_ne!(content_key(&plain), plain);
		assert_ne!(content_key(&plain.replace('\\', "/")), plain.replace('\\', "/"));
		// A time-preserving copy whose mtime is older than 2 s and whose size stays equal still gets a new key.
		let old_mtime = std::time::SystemTime::now() - std::time::Duration::from_secs(10);
		std::fs::write(&file, b"alpha").unwrap();
		std::fs::File::options().write(true).open(&file).unwrap().set_modified(old_mtime).unwrap();
		let old_before = content_key(&uri);
		std::fs::write(&file, b"bravo").unwrap();
		std::fs::File::options().write(true).open(&file).unwrap().set_modified(old_mtime).unwrap();
		assert_ne!(old_before, content_key(&uri), "same-size time-preserving copy with >2 s old mtime must change cache key");
		std::fs::remove_file(&file).unwrap();
		assert_eq!(content_key("rbxassetid://123"), "rbxassetid://123");
	}

	/// A character composite whose clothing template is a local file gets a stamped cache key (both
	/// in `content_key` and in prepared geometry keys) so replacing that local template redraws it.
	#[test]
	fn a_rewritten_local_clothing_template_changes_composite_key() {
		let fixture = FixtureState::new("composite-stamp");
		let file = fixture.path().join("composite-stamp.png");
		let old_mtime = std::time::SystemTime::now() - std::time::Duration::from_secs(10);
		std::fs::write(&file, b"shirt-a").unwrap();
		std::fs::File::options().write(true).open(&file).unwrap().set_modified(old_mtime).unwrap();
		let uri = file_uri(&file);
		let local_comp = crate::scene::character::Composite {
			layout: crate::scene::character::Layout::R6,
			colors: vec![[1.0, 1.0, 1.0]; 5],
			pants: None,
			shirt: Some(crate::scene::character::Layer { image: uri.clone(), tint: [1.0, 1.0, 1.0] }),
			graphic: None,
			overlay: None,
		};
		let local_key = composite::key(&local_comp);
		assert!(names_local_file(&local_key));
		let before = content_key(&local_key);
		std::fs::write(&file, b"shirt-b").unwrap();
		std::fs::File::options().write(true).open(&file).unwrap().set_modified(old_mtime).unwrap();
		assert_ne!(before, content_key(&local_key), "replaced local clothing template must invalidate composite key");

		let remote_comp = crate::scene::character::Composite {
			layout: crate::scene::character::Layout::R6,
			colors: vec![[1.0, 1.0, 1.0]; 5],
			pants: None,
			shirt: Some(crate::scene::character::Layer { image: "rbxassetid://123".into(), tint: [1.0, 1.0, 1.0] }),
			graphic: None,
			overlay: None,
		};
		let remote_key = composite::key(&remote_comp);
		assert!(!names_local_file(&remote_key));
		assert_eq!(content_key(&remote_key), remote_key);
	}

	/// An unchanged local file keeps its key once its times pass the 2 s it is read and hashed in: a scene
	/// drawn from a file written just before was prepared again when drawn after that. A file first seen
	/// old is keyed by its stamp alone, unread.
	#[test]
	fn a_local_file_keeps_its_key_as_it_ages() {
		let fixture = FixtureState::new("aging-key");
		let dir = fixture.path();
		let (seen, unseen) = (dir.join("seen.png"), dir.join("unseen.png"));
		std::fs::write(&seen, b"paint").unwrap();
		std::fs::write(&unseen, b"paint").unwrap();
		let fresh = content_key(&file_uri(&seen));
		let fresh_stamp = r_object_assets::FileStamp::of(&seen).unwrap();
		assert!(fresh_stamp.is_content_hashed(), "fresh file should be content-hashed: {fresh}");
		assert_eq!(fresh, fresh_stamp.stamp_uri(&file_uri(&seen)));
		let age = |file: &std::path::Path| {
			let meta = std::fs::metadata(file).unwrap();
			let since = |time: Option<std::time::SystemTime>| time.and_then(|time| time.elapsed().ok()).unwrap_or_default();
			let changed = r_object_assets::FileStamp::os_stamp(file).ok().map(|os| std::time::UNIX_EPOCH + std::time::Duration::from_nanos(os.change_nanos as u64));
			since(meta.modified().ok()).min(since(changed))
		};
		while age(&seen).min(age(&unseen)) < std::time::Duration::from_millis(2100) {
			std::thread::sleep(std::time::Duration::from_millis(100));
		}
		assert_eq!(content_key(&file_uri(&seen)), fresh, "the file's key changed as it aged");
		// Rewriting the same bytes keeps the exact same content key (zero reload on no-op rebuilds).
		std::fs::write(&seen, b"paint").unwrap();
		assert_eq!(content_key(&file_uri(&seen)), fresh, "identical-byte rewrite changed content key");
		let unseen_stamp = r_object_assets::FileStamp::of(&unseen).unwrap();
		let unseen_os = r_object_assets::FileStamp::os_stamp(&unseen).unwrap();
		if unseen_os.trusted {
			assert!(!unseen_stamp.is_content_hashed(), "file first seen old on a trusted filesystem should not be hashed");
		}
		assert_eq!(content_key(&file_uri(&unseen)), unseen_stamp.stamp_uri(&file_uri(&unseen)));
	}

	/// A local image rewritten under its path is drawn anew while geometry prepared with its first
	/// version still holds that version's material: the service drew a repainted sheet's old paint for as
	/// long as renders followed one another.
	#[test]
	fn a_rewritten_local_image_gets_a_new_material() {
		let state = FixtureState::new("material-stamp");
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(gpu, assets).expect("a renderer");
		let file = state.path().join("paint.png");
		let paint = |side: u32, rgba: [u8; 4]| crate::output::write_png(&file, side, side, &rgba.repeat((side * side) as usize), true).unwrap();
		let set_mtime = |time: std::time::SystemTime| {
			std::fs::File::options().write(true).open(&file).unwrap().set_modified(time).unwrap();
		};
		paint(4, [255, 0, 0, 255]);
		let key = MaterialKey { color: Some(file_uri(&file)), ..MaterialKey::default() };
		let mut missing = Vec::new();
		let first = renderer.material_bind_group(&key, &mut missing);
		assert!(Arc::ptr_eq(&first, &renderer.material_bind_group(&key, &mut missing)), "an unchanged image keeps its material");
		paint(8, [0, 255, 0, 255]);
		let meta_second = std::fs::metadata(&file).unwrap();
		let mtime_second = meta_second.modified().unwrap();
		// `first` is still held, as the geometry prepared with it holds it
		let second = renderer.material_bind_group(&key, &mut missing);
		assert!(missing.is_empty(), "{missing:?}");
		assert!(!Arc::ptr_eq(&first, &second), "the rewritten image drew with its first version's material");
		assert_eq!(second.maps[0].as_ref().map(|map| map.width), Some(8));
		assert_eq!(first.maps[0].as_ref().map(|map| map.width), Some(4));
		// Rewriting again at the exact same dimensions, byte length, and mtime (and even when OS
		// timestamp ticks collide so len/mtime/ctime are all identical) still gets a new key & material.
		paint(8, [0, 0, 255, 255]);
		set_mtime(mtime_second);
		let meta_third = std::fs::metadata(&file).unwrap();
		assert_eq!(meta_third.len(), meta_second.len(), "test setup needs identical byte length");
		assert_eq!(meta_third.modified().unwrap(), mtime_second, "test setup needs identical mtime");
		let third = renderer.material_bind_group(&key, &mut missing);
		assert!(missing.is_empty(), "{missing:?}");
		assert!(!Arc::ptr_eq(&second, &third), "same-size same-mtime rewrite kept its previous material");
		// A time-preserving copy whose mtime is older than the 2 s recent window still gets a new material
		// because NTFS ChangeTime / Unix ctime advances on the overwrite.
		let old_mtime = std::time::SystemTime::now() - std::time::Duration::from_secs(10);
		set_mtime(old_mtime);
		let meta_old_before = std::fs::metadata(&file).unwrap();
		let fourth = renderer.material_bind_group(&key, &mut missing);
		paint(8, [255, 0, 0, 255]);
		set_mtime(old_mtime);
		let meta_old_after = std::fs::metadata(&file).unwrap();
		assert_eq!(meta_old_after.len(), meta_old_before.len(), "old-mtime rewrite needs identical byte length");
		assert_eq!(meta_old_after.modified().unwrap(), meta_old_before.modified().unwrap(), "old-mtime rewrite needs identical mtime");
		let fifth = renderer.material_bind_group(&key, &mut missing);
		assert!(missing.is_empty(), "{missing:?}");
		assert!(!Arc::ptr_eq(&fourth, &fifth), "same-size time-preserving copy with >2 s old mtime kept its previous material");
		// an asset id's key is kept as it is
		let asset = MaterialKey { color: Some("rbxassetid://123".into()), ..MaterialKey::default() };
		assert!(matches!(asset.stamped(), std::borrow::Cow::Borrowed(_)));
		drop((first, second, third, fourth, fifth, renderer));
	}

	#[test]
	fn surface_groups_pack_per_face() {
		let block = |material: u32, geometry: Geometry| crate::scene::Part {
			cframe: Affine3A::IDENTITY,
			geometry,
			material,
			// Right Weld, Top Studs, Back Glue, Left Inlet, Bottom Universal, Front Hinge
			surfaces: [2, 3, 1, 4, 5, 6],
			..lightgrid::tests::block(Vec3::ZERO, Vec3::ONE)
		};
		assert_eq!(surface_groups(&block(256, Geometry::Block)), 2 | 1 << 4 | 2 << 8 | 3 << 12 | 4 << 16);
		// other materials and meshes draw none; a cylinder's caps (Right, Left) none
		assert_eq!(surface_groups(&block(272, Geometry::Block)), 0);
		assert_eq!(surface_groups(&block(256, Geometry::MeshPart { mesh: String::new(), initial_size: Vec3::ONE, fidelity: 0 })), 0);
		assert_eq!(surface_groups(&block(256, Geometry::Cylinder)), 1 << 4 | 2 << 8 | 4 << 16);
		// a SpecialMesh Sphere, Cylinder or Brick as its primitive; other types, a BlockMesh and a CylinderMesh none
		use crate::scene::extract::mesh_type as kind;
		let special = |mesh_type: u32| block(256, Geometry::Special { mesh_type, mesh: None, scale: Vec3::ONE, offset: Vec3::ZERO });
		assert_eq!(surface_groups(&special(kind::BRICK)), surface_groups(&block(256, Geometry::Block)));
		assert_eq!(surface_groups(&special(kind::SPHERE)), surface_groups(&block(256, Geometry::Ball)));
		assert_eq!(surface_groups(&special(kind::CYLINDER)), surface_groups(&block(256, Geometry::Cylinder)));
		for mesh_type in [kind::HEAD, kind::TORSO, kind::WEDGE, kind::CORNER_WEDGE, kind::BLOCK_MESH, kind::CYLINDER_MESH, kind::FILE_MESH] {
			assert_eq!(surface_groups(&special(mesh_type)), 0, "MeshType {mesh_type}");
		}
	}
