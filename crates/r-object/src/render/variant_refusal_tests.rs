	use super::*;
	use crate::render::fixture_state::{FixtureState, cached_file};

	const ID: &str = "rbxassetid://999999999999999";

	/// Remembers the refusal the asset store keeps for `uri` after Roblox answered that it does not exist, and checks that the
	/// store answers with it.
	fn remember_not_found(state: &std::path::Path, uri: &str) {
		std::fs::write(cached_file(state, uri, "refused"), br#"{"status":404,"until":4102444800}"#).unwrap();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig::new(state));
		assert!(matches!(assets.local_only().fetch(uri), Err(r_object_assets::AssetError::NotFound(_))), "the store answers with the remembered refusal");
	}

	/// A white Plastic block whose MaterialVariant's ColorMap is `ID`, drawn by `renderer`: its material, what it reported
	/// missing.
	fn variant_block(renderer: &Renderer) -> (PartMaterial, Vec<String>) {
		let part = crate::scene::Part { path: "Block".into(), material_variant: "Bad".into(), ..super::lightgrid::tests::block(Vec3::splat(-2.0), Vec3::splat(2.0)) };
		let variant = crate::scene::MaterialVariant {
			name: "Bad".into(),
			base_material: 256,
			color_map: Some(ID.into()),
			normal_map: None,
			metalness_map: None,
			roughness_map: None,
			emissive_mask: None,
			texture_pack: None,
			studs_per_tile: 4.0,
			pattern: 0,
			alpha_mode: 3,
			emissive_strength: 0.0,
			emissive_tint: Vec3::ONE,
		};
		let materials = Materials { variants: vec![variant], ..Materials::default() };
		let mut missing = Vec::new();
		let material = renderer.part_material(&part, &materials, &mut missing, None, None);
		(material, missing)
	}

	fn renderer(state: &std::path::Path, offline: bool) -> Renderer {
		Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(r_object_assets::AssetConfig { offline, ..r_object_assets::AssetConfig::new(state) })).expect("a renderer")
	}

	/// A variant whose map id Roblox said does not exist draws without its maps at half its colour, as one with a local map
	/// does (materials::VARIANT_UNLOADED_ALBEDO), and is reported missing.
	#[test]
	fn a_variant_whose_map_id_does_not_exist_draws_at_half() {
		let state = FixtureState::new("variant-refused");
		remember_not_found(state.path(), ID);
		let (material, missing) = variant_block(&renderer(state.path(), false));
		assert_eq!(material.albedo, materials::VARIANT_UNLOADED_ALBEDO);
		assert!(material.key == MaterialKey::default(), "no maps");
		assert!(missing.iter().any(|line| line.contains("999999999999999")), "reported missing: {missing:?}");
	}

	/// One whose map the store has not downloaded yet, asked by a load that may not wait for it (as a live window's), keeps
	/// its whole colour and its map.
	#[test]
	fn a_variant_whose_map_is_not_fetched_yet_keeps_its_colour() {
		let state = FixtureState::new("variant-unfetched");
		let online = renderer(state.path(), false);
		let (material, _) = variant_block(&online.with_assets(online.assets.local_only()));
		assert_eq!(material.albedo, 1.0);
		assert_eq!(material.key.color, Some(texels::material_key(ID)));
	}

	/// Offline, it keeps its whole colour and its map, even where the store remembers that Roblox said the id does not
	/// exist: an offline render halves no variant.
	#[test]
	fn a_variant_drawn_offline_keeps_its_colour() {
		let state = FixtureState::new("variant-offline");
		remember_not_found(state.path(), ID);
		let (material, _) = variant_block(&renderer(state.path(), true));
		assert_eq!(material.albedo, 1.0);
		assert_eq!(material.key.color, Some(texels::material_key(ID)));
	}

	/// Not found and refusals are Roblox's answer for good; offline, a timeout, a rate limit (429) or a server error are
	/// not.
	#[test]
	fn only_not_found_and_refusals_are_for_good() {
		use r_object_assets::AssetError;
		let http = |status| AssetError::Http { uri: ID.into(), status, reason: None };
		assert!(refused_for_good(&AssetError::NotFound(ID.into())));
		for status in [401, 403, 409] {
			assert!(refused_for_good(&http(status)), "{status}");
		}
		for status in [429, 500, 503] {
			assert!(!refused_for_good(&http(status)), "{status}");
		}
		assert!(!refused_for_good(&AssetError::Offline { uri: ID.into() }));
		assert!(!refused_for_good(&AssetError::Network { uri: ID.into(), detail: "timed out".into() }));
	}
