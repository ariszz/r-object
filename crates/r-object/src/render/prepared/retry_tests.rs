	use crate::render::fixture_state::{FixtureState, file_uri};
	use std::sync::Arc;
	use std::time::Instant;

	use glam::{Affine3A, Vec3};
	use rbx_dom_weak::types::{Content, Vector3};

	use super::super::camera::CameraSpec;
	use super::super::{Renderer, ViewRequest};

	/// A floor and a MeshPart drawing `mesh`
	fn yard(mesh: &str) -> crate::scene::Scene {
		let mut model = crate::scene::build::ModelBuilder::new("Yard");
		model.part(&crate::scene::build::PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(20.0, 1.0, 20.0), ..Default::default() });
		let broken = model.part(&crate::scene::build::PartSpec { class: "MeshPart", name: "Broken".into(), size: Vec3::splat(2.0), ..Default::default() });
		model.set(broken, "MeshContent", Content::from_uri(mesh));
		model.set(broken, "InitialSize", Vector3::new(2.0, 2.0, 2.0));
		crate::scene::extract::extract(&model.into_document())
	}

	/// A scene kept with failed loads is prepared again once the first failure it met is due to be
	/// retried, or once the caches let go of a failure, and drawn as before (its loads failing again
	/// offline).
	#[test]
	fn a_scene_kept_with_failed_loads_is_prepared_again_when_they_are_retried() {
		let state = FixtureState::new("retry");
		let renderer = state.renderer();
		let scene = yard("rbxassetid://6060606");
		let request = ViewRequest { width: 96, height: 64, camera: CameraSpec::LookAt { eye: [8.0, 6.0, -10.0], target: [0.0; 3], fov: 70.0 }, ..Default::default() };
		let (first, stats) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		assert!(!stats.geometry_reused && !stats.missing.is_empty());
		assert!(renderer.preparations.kept.lock().iter().all(|kept| kept.retry.is_some()), "kept until its failure is retried");
		assert!(renderer.render(&scene, std::slice::from_ref(&request)).unwrap().1.geometry_reused);
		// the failure due now
		for kept in renderer.preparations.kept.lock().iter_mut() {
			if let Some(retry) = &mut kept.retry {
				retry.until = Instant::now();
			}
		}
		let (again, stats) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
		assert!(!stats.geometry_reused, "prepared again once its failure is due");
		assert!(first[0].rgba == again[0].rgba);
		// (its failed part prepared anew beside the kept floor: kept from its second preparation on,
		// Preparations::repeated)
		assert!(!renderer.render(&scene, std::slice::from_ref(&request)).unwrap().1.geometry_reused);
		assert!(renderer.render(&scene, std::slice::from_ref(&request)).unwrap().1.geometry_reused, "kept again");
		// a failure the caches let go of meanwhile (Cache::shrink_to): the next request retries it
		let key = super::super::scene_key(&scene).unwrap();
		assert!(renderer.preparations.get(&key, renderer.dropped_failures(false), false).is_some());
		assert!(renderer.preparations.get(&key, renderer.dropped_failures(false) + 1, false).is_none(), "not kept past a failure let go of");
		assert!(!renderer.render(&scene, std::slice::from_ref(&request)).unwrap().1.geometry_reused);
	}

	#[test]
	fn offline_view_reuses_preparation_with_missing_assets_without_poisoning_online() {
		let state = FixtureState::new("prepared-offline-isolation");
		let gpu = crate::render::test_gpu();
		let online_assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: false, ..r_object_assets::AssetConfig::new(state.path()) });
		let online = Renderer::new(gpu, online_assets.clone()).expect("a renderer");
		let offline = online.with_assets(online_assets.with_offline(true));
		let scene = yard("rbxassetid://6060607");
		let request = ViewRequest { width: 96, height: 64, camera: CameraSpec::LookAt { eye: [8.0, 6.0, -10.0], target: [0.0; 3], fov: 70.0 }, ..Default::default() };
		let (_, first) = offline.render(&scene, std::slice::from_ref(&request)).unwrap();
		assert!(!first.geometry_reused && !first.missing.is_empty());
		let (_, second) = offline.render(&scene, std::slice::from_ref(&request)).unwrap();
		assert!(second.geometry_reused, "offline view must reuse kept preparation across repeated frames");
		let key = super::super::scene_key(&scene).unwrap();
		assert!(online.preparations.get(&key, online.dropped_failures(false), false).is_none(), "online view must not receive offline-only preparation");
		assert!(online.preparations.get(&key, online.dropped_failures(true), true).is_some(), "offline view still hits its kept preparation");
	}

	/// Guards `key.content(image)` for character composite clothing layers in `Key::part`: rewriting a
	/// local clothing image must invalidate the prepared `SceneKey` even when the URI string is unchanged.
	#[test]
	fn rewriting_local_composite_layer_changes_prepared_scene_key() {
		use crate::scene::character::{Composite, Layer, Layout};

		let fixture = FixtureState::new("prepared-composite-key");
		let dir = fixture.path();
		let shirt = dir.join("shirt.png");
		std::fs::write(&shirt, b"SHIRT_TEMPLATE_V1").unwrap();
		let uri = file_uri(&shirt);

		let mut model = crate::scene::build::ModelBuilder::new("Rig");
		model.part(&crate::scene::build::PartSpec { name: "Torso".into(), ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		Arc::make_mut(&mut scene.parts[0]).composite = Some(Composite {
			layout: Layout::R6,
			colors: vec![[1.0, 0.8, 0.7]; 6],
			pants: None,
			shirt: Some(Layer { image: uri, tint: [1.0, 1.0, 1.0] }),
			graphic: None,
			overlay: None,
		});

		let key_a = super::key(&scene, 0.0, false);
		std::fs::write(&shirt, b"SHIRT_TEMPLATE_V2").unwrap();
		let key_b = super::key(&scene, 0.0, false);
		assert!(!key_a.same(&key_b), "rewriting a local composite layer image must change the prepared SceneKey");
	}
