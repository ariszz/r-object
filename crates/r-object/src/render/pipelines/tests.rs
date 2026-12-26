	use super::*;

	#[test]
	fn mobile_opaque_resolve_leaves_other_display_transforms_on_the_full_pipeline() {
		use super::super::ResolveUniform;
		let plain = ResolveUniform { params: [0.5, 1.0, 1.0, 0.0], correction: [0.0; 4], tint: [1.0; 4], bloom: [1.0; 4], rays: [0.0, 0.0, 0.0, 0.9] };
		assert_eq!(plain.pipeline(true), Key::ResolveOpaque);
		assert_eq!(plain.pipeline(false), Key::Resolve);
		for (curve, supersample, alpha) in [(0.0, 1.0, 0.0), (2.0, 1.0, 0.0), (1.0, 2.0, 0.0), (1.0, 1.0, 1.0), (1.0, 1.0, 2.0)] {
			assert_eq!(ResolveUniform { params: [0.5, curve, supersample, alpha], ..plain }.pipeline(true), Key::Resolve);
		}
		assert_eq!(ResolveUniform { correction: [0.0, 0.0, 0.0, 1.0], ..plain }.pipeline(true), Key::Resolve);
		for i in 0..3 {
			let mut effects = plain;
			effects.rays[i] = 1.0;
			assert_eq!(effects.pipeline(true), Key::Resolve);
		}
	}

	/// Every key has a place of its own among the pipelines kept, and a sample count the pipelines are
	/// not made for draws with the first's.
	#[test]
	fn every_key_has_its_own_place() {
		let keys = Key::all();
		assert_eq!(keys.len(), Key::COUNT);
		let mut places: Vec<usize> = keys.iter().map(|key| key.index()).collect();
		places.sort_unstable();
		assert_eq!(places, (0..Key::COUNT).collect::<Vec<_>>());
		assert!(keys.iter().all(|key| key.listed() == *key));
		assert_eq!(Key::Opaque(8, true).listed(), Key::Opaque(SAMPLE_COUNTS[0], true));
		assert_eq!(Key::Sky(3).listed().index(), Key::Sky(SAMPLE_COUNTS[0]).index());
	}

	/// A point or spot light's moments (shadow_blur.wgsl, point_shadow_moments.wgsl) and the lookup that
	/// reads them (lights.wgsl) warp the depth by one exponent.
	#[test]
	fn point_shadow_moments_and_lookup_share_their_warp() {
		let warp = |source: &str| source.lines().find_map(|line| line.strip_prefix("const POINT_SHADOW_WARP: f32 = ")).map(|value| value.trim_end_matches(';').to_string());
		let (moments, compute, lookup) = (warp(SHADOW_BLUR), warp(POINT_SHADOW_MOMENTS), warp(LIGHTS));
		assert!(moments.is_some() && moments == lookup && compute == lookup, "shadow_blur.wgsl warps by {moments:?}, point_shadow_moments.wgsl by {compute:?}, lights.wgsl by {lookup:?}");
	}

	/// The compute pass and the two fragment passes blur and store a light's moments by the same functions.
	#[test]
	fn point_shadow_passes_share_their_blur() {
		for name in ["point_shadow_reach", "point_shadow_weight", "stored_moments", "column_pair"] {
			let body = |source: &str| {
				let source = source.replace('\r', "");
				let from = source.find(&format!("fn {name}(")).expect(name);
				source[from..from + source[from..].find("\n}\n").expect(name)].to_string()
			};
			let without_comments = |text: String| text.lines().filter(|line| !line.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
			assert_eq!(without_comments(body(SHADOW_BLUR)), without_comments(body(POINT_SHADOW_MOMENTS)), "{name}");
		}
	}
