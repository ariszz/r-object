	use super::*;
	use crate::render::fixture_state::{file_uri, offline_renderer};
	use crate::render::resources::TextureUse;
	use crate::render::texture_alpha_tests::split;
	use crate::render::{content_key, texture_files};
	use crate::scene::build::{ModelBuilder, PartSpec};
	use rbx_dom_weak::types::{Content, Vector3};

	/// A card's colour map: its left half (u < 0.5) at alpha `left`, its right half at `right`.
	fn halves(side: u32, left: u8, right: u8) -> Vec<u8> {
		(0..side * side).flat_map(|index| [60, 140, 60, if index % side < side / 2 { left } else { right }]).collect()
	}

	/// A 4 x 4 stud card (the quad of vertex_colour_tests, both faces) lying flat `height` studs over a
	/// white floor, under a SurfaceAppearance (its ColorMap, AlphaMode) or none, at `transparency`; the
	/// sun overhead, or (`lamp`) a shadowed PointLight 4 studs over the card and no sun. No other light.
	fn scene(mesh: &str, card: Option<(Option<(String, u32)>, f32)>, height: f32, at: Vec3, lamp: bool) -> Scene {
		let mut model = ModelBuilder::new("Leaves");
		model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(200.0, 1.0, 200.0), color: [255; 3], material: 272, ..Default::default() });
		if let Some((_, transparency)) = &card {
			let cframe = Affine3A::from_translation(at + Vec3::new(0.0, height, 0.0)) * Affine3A::from_rotation_x(-std::f32::consts::FRAC_PI_2);
			let part = model.part(&PartSpec { class: "MeshPart", name: "Card".into(), cframe, size: Vec3::new(4.0, 4.0, 0.05), material: 272, transparency: *transparency, ..Default::default() });
			model.set(part, "MeshContent", Content::from_uri(mesh));
			model.set(part, "InitialSize", Vector3::new(4.0, 4.0, 0.05));
		}
		if lamp {
			let carrier = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(at + Vec3::new(0.0, height + 4.0, 0.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(carrier, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 30.0f32).with_property("Brightness", 3.0f32));
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		if let Some((Some((map, alpha_mode)), _)) = card {
			let part = scene.parts.iter_mut().find(|part| matches!(part.geometry, crate::scene::Geometry::MeshPart { .. })).unwrap();
			Arc::make_mut(part).surface_appearance = Some(crate::scene::SurfaceAppearance { color_map: Some(map), alpha_mode, ..Default::default() });
		}
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
		// the sun 6.5 degrees from overhead (`view`)
		(environment.clock_time, environment.geographic_latitude) = (12.0, 30.0);
		if lamp {
			environment.brightness = 0.0;
		}
		scene
	}

	/// The floor where the sun puts the shadow of a card `height` studs over `at`, from between them (the
	/// card out of view, above the camera).
	pub(super) fn view(at: Vec3, height: f32) -> ViewRequest {
		let sun = environment::sun_direction(12.0, 30.0);
		let target = at - Vec3::new(sun.x, 0.0, sun.z) * (height / sun.y);
		ViewRequest { width: 96, height: 96, camera: CameraSpec::LookAt { eye: (target + Vec3::new(0.0, 2.5, -0.5)).into(), target: target.into(), fov: 110.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() }
	}

	fn levels(images: &[ViewImage]) -> Vec<f32> {
		images[0].rgba.chunks(4).flat_map(|pixel| [pixel[0] as f32, pixel[1] as f32, pixel[2] as f32]).collect()
	}

	/// A SurfaceAppearance in AlphaMode Transparency casts the sun's and a shadowed light's shadow where its
	/// colour map's alpha times 1 - Transparency is over 0.252, its full shadow there and none elsewhere
	/// (fixtures/leaf-shadows.luau in a Roblox 0.747 client): a card opaque on one half shades the floor
	/// under that half alone, at alpha 40 of 255 on the other half and at Transparency 0.7 with alpha 200
	/// there (0.235: alpha alone would cast); in AlphaMode Overlay alpha cuts nothing. r-object cast no sun
	/// shadow from such a card and a light's over the whole card. A card out of view whose shadow the view
	/// shows: its colour map, read for nothing else, is held for the shadow map from the level the shadow
	/// map's texels pick (render::residency), not whole, and cuts the shadow as the whole map does.
	#[test]
	fn a_surface_appearances_alpha_cuts_its_shadow_in_view_and_out() {
		let (state, renderer) = offline_renderer("shadow-cutout");
		let mesh_path = state.path().join("card.mesh");
		std::fs::write(&mesh_path, super::vertex_colour_tests::quad_mesh([255; 4])).unwrap();
		let mesh = file_uri(&mesh_path);
		let map = |left: u8, right: u8| {
			let path = state.path().join(format!("halves-{left}-{right}.png"));
			crate::output::write_png(&path, 64, 64, &halves(64, left, right), false).unwrap();
			file_uri(&path)
		};
		const TRANSPARENCY: u32 = 1;
		const OVERLAY: u32 = 0;
		let draw = |card: Option<(Option<(String, u32)>, f32)>, height: f32, at: Vec3, lamp: bool| {
			let (images, stats) = renderer.render(&scene(&mesh, card, height, at, lamp), &[view(at, if lamp { 0.0 } else { height })]).unwrap();
			assert!(stats.missing.iter().all(|reason| reason.contains("rbxasset://")), "missing {:?}", stats.missing);
			levels(&images)
		};
		for lamp in [false, true] {
			let by = if lamp { "a PointLight" } else { "the sun" };
			let none = draw(None, 6.0, Vec3::ZERO, lamp);
			let opaque = draw(Some((None, 0.0)), 6.0, Vec3::ZERO, lamp);
			let cases = [
				("alpha 255 | 40", Some((map(255, 40), TRANSPARENCY)), 0.0, true),
				("alpha 255 | 200 at Transparency 0.7", Some((map(255, 200), TRANSPARENCY)), 0.7, true),
				("Overlay, alpha 255 | 0", Some((map(255, 0), OVERLAY)), 0.0, false),
			];
			for (label, appearance, transparency, cut) in cases {
				let (dark, lit) = split(&none, &opaque, &draw(Some((appearance, transparency)), 6.0, Vec3::ZERO, lamp));
				if cut {
					assert!((0.35..0.65).contains(&dark) && (0.35..0.65).contains(&lit), "{by}, {label}: {dark} of the card's shadow dark, {lit} lit; half of it each expected");
				} else {
					assert!(dark > 0.95, "{by}, {label}: {dark} of the card's shadow dark; all of it expected");
				}
			}
		}

		// out of view, its map's levels through the feedback (every render's, however few maps)
		renderer.residency_from.store(0, std::sync::atomic::Ordering::Relaxed);
		// a 1024 x 1024 map with its mips, as a kept texture file the cache finds for the card's ColorMap
		let mut image = r_object_image::Image::from_rgba8(1024, 1024, halves(1024, 255, 0));
		r_object_image::generate_mips_with(&mut image, r_object_image::MipFilter::Triangle, true);
		let path = state.path().join("halves.tex");
		assert!(texture_files::write(&path, &image, TextureUse::Color));
		let map_uri = "rbxassetid://454545";
		let key = map_uri.to_string();
		let texture = renderer.textures.get_or_load(&(content_key(&key), TextureUse::Color), || texture_files::open(&path, &key).ok_or_else(|| anyhow::anyhow!("the texture file"))).unwrap();
		assert!(texture.held().is_none());
		let at = Vec3::new(0.0, 0.0, 30.0);
		let none = draw(None, 20.0, at, false);
		let opaque = draw(Some((None, 0.0)), 20.0, at, false);
		let (dark, lit) = split(&none, &opaque, &draw(Some((Some((map_uri.to_string(), TRANSPARENCY)), 0.0)), 20.0, at, false));
		let held = texture.held().expect("its levels read for the shadow");
		assert!(held.base > 0 && held.base <= texture.max_base(), "held from level {} of {}", held.base, texture.max_base());
		assert!((0.35..0.65).contains(&dark) && (0.35..0.65).contains(&lit), "out of view: {dark} of the card's shadow dark, {lit} lit; half of it each expected");
	}

	/// A 4 x 4 stud plate `height` studs over a white floor at `transparency`, with a Top Decal of `image` at
	/// `decal_transparency` or none; the sun as in `scene`, or a shadowed `lamp` (its class) 8 studs over the plate alone.
	fn plate_scene(transparency: f32, decal: Option<(&str, f32)>, height: f32, lamp: Option<&str>) -> Scene {
		let mut model = ModelBuilder::new("Plate");
		model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(200.0, 1.0, 200.0), color: [255; 3], material: 272, ..Default::default() });
		let plate = model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, height, 0.0)), size: Vec3::new(4.0, 0.2, 4.0), material: 272, transparency, ..Default::default() });
		if let Some((image, decal_transparency)) = decal {
			use rbx_dom_weak::types::{ContentId, Enum};
			model.child(plate, rbx_dom_weak::InstanceBuilder::new("Decal").with_property("Texture", ContentId::from(image)).with_property("Face", Enum::from_u32(1)).with_property("Transparency", decal_transparency));
		}
		if let Some(class) = lamp {
			use rbx_dom_weak::types::Enum;
			let holder = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, height + 8.0, 0.0)), size: Vec3::splat(1.0), transparency: 1.0, cast_shadow: false, ..Default::default() });
			let light = rbx_dom_weak::InstanceBuilder::new(class).with_property("Brightness", 4.0f32).with_property("Range", 40.0f32).with_property("Shadows", true);
			model.child(holder, if class == "PointLight" { light } else { light.with_property("Face", Enum::from_u32(4)).with_property("Angle", 90.0f32) });
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let environment = &mut scene.environment;
		if lamp.is_some() {
			environment.brightness = 0.0;
		}
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
		(environment.clock_time, environment.geographic_latitude) = (12.0, 30.0);
		scene
	}

	/// A part at Transparency 1 casts the sun's shadow through its Decal where the image's alpha is over the cut
	/// (`fs_decal_shadow`; Studio Edit takes of the tricks board's caster-t-1-with-texture and -decal: a floating
	/// block at Transparency 1 casts a full square under a Top Texture of an opaque image, a face Decal's strokes),
	/// and nothing through a Decal at Transparency 1 (caster-t-1-with-decal-t-1). A shadowed PointLight's and
	/// SurfaceLight's the same (the scene board's pairs/row09 and row25: a face Decal's eyes and mouth on the floor).
	#[test]
	fn a_hidden_parts_decal_casts_shadows_through_its_alpha() {
		let (state, renderer) = offline_renderer("decal-shadow");
		let image = |left: u8, right: u8| {
			let path = state.path().join(format!("decal-{left}-{right}.png"));
			crate::output::write_png(&path, 64, 64, &halves(64, left, right), false).unwrap();
			file_uri(&path)
		};
		let height = 6.0;
		let (whole, half) = (image(255, 255), image(255, 0));
		// the floor under the plate, from between them
		let under = ViewRequest { width: 96, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 5.0, -0.5], target: [0.0, 0.0, 0.0], fov: 100.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
		for lamp in [None, Some("PointLight"), Some("SurfaceLight")] {
			let draw = |transparency: f32, decal: Option<(&str, f32)>| {
				let (images, stats) = renderer.render(&plate_scene(transparency, decal, height, lamp), &[if lamp.is_none() { view(Vec3::ZERO, height) } else { under.clone() }]).unwrap();
				assert!(stats.missing.iter().all(|reason| reason.contains("rbxasset://")), "missing {:?}", stats.missing);
				levels(&images)
			};
			let none = draw(1.0, None);
			let opaque = draw(0.0, None);
			// (the footprint's rim differs: 0.937 of it dark in the first run, most likely the plate's side turned a little to the
			// sun, which its own shadow takes and the decal's top face does not)
			let (dark, lit) = split(&none, &opaque, &draw(1.0, Some((whole.as_str(), 0.0))));
			assert!(dark > 0.9 && lit < 0.02, "{lamp:?}, an opaque image: {dark} of the plate's shadow dark, {lit} lit; all of it dark expected");
			let (dark, lit) = split(&none, &opaque, &draw(1.0, Some((half.as_str(), 0.0))));
			assert!((0.35..0.65).contains(&dark) && (0.35..0.65).contains(&lit), "{lamp:?}, alpha 255 | 0: {dark} of the plate's shadow dark, {lit} lit; half of it each expected");
			let (_, lit) = split(&none, &opaque, &draw(1.0, Some((whole.as_str(), 1.0))));
			assert!(lit > 0.95, "{lamp:?}, a Decal at Transparency 1: {lit} of the plate's shadow lit; all of it expected");
		}
	}
