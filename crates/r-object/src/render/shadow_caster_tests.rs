	use super::*;
	use crate::render::fixture_state::{mean_level, offline_renderer};
	use crate::scene::build::{ModelBuilder, PartSpec};
	use rbx_dom_weak::types::{Attributes, Variant};

	/// The cut itself (the engine, 0.747: plates in steps of 0.00005 cast the sun's full shadow up to
	/// Transparency 0.74795 and none from 0.748, whatever their Material).
	#[test]
	fn a_light_voids_the_channels_its_colour_cannot_light_with() {
		let void = |c: [f32; 3], b: f32| light_void(Vec3::from(c), b).to_array();
		assert_eq!(void([1.0, 0.5, 0.0], 5.0), [0.0; 3]);
		assert_eq!(void([-1.0, -1.0, -1.0], 5.0), [1.0; 3]);
		assert_eq!(void([1e30, 1e30, 1e30], 5.0), [1.0; 3]);
		assert_eq!(void([1.0, -1.0, f32::NAN], 5.0), [0.0, 1.0, 1.0]);
		// a light that is off voids nothing
		assert_eq!(void([-1.0, -1.0, -1.0], 0.0), [0.0; 3]);
		// past the cap a light lights as at it, and nothing it gives the shader is infinite
		let spot = |brightness: f32| crate::scene::Light { path: "SpotLight".into(), kind: LightKind::Spot, cframe: Affine3A::IDENTITY, part_size: Vec3::ONE, color: Vec3::ONE, brightness, range: 14.0, angle: 60.0, face: 4, shadows: false, placed: false };
		let capped = light_data(&spot(f32::INFINITY));
		let cap = light_data(&spot(LIGHT_BRIGHTNESS_CAP));
		assert_eq!(capped.color, cap.color);
		// a Brightness below 0 or of NaN lights nothing, whatever the colour, and blacks nothing out
		for brightness in [-5.0, f32::NEG_INFINITY, f32::NAN] {
			let off = light_data(&crate::scene::Light { color: Vec3::new(1.0, -1.0, 1e30), ..spot(brightness) });
			assert_eq!((&off.color[..3], &off.voxel_color[..3], off.blackout), (&[0.0; 3][..], &[0.0; 3][..], [0.0; 4]), "Brightness {brightness}");
		}
		assert!(capped.color.iter().all(|c| c.is_finite()));
	}

	#[test]
	fn a_part_casts_shadows_below_the_cut_in_its_transparency() {
		for (transparency, casts) in [(-1.0, true), (0.0, true), (0.5, true), (0.747, true), (0.74795, true), (0.748, false), (0.75, false), (0.999, false), (1.0, false)] {
			assert_eq!(crate::scene::casts_shadow(transparency), casts, "Transparency {transparency}");
		}
	}

	/// A roof over a floor, lit by the sun alone and then by one shadowed PointLight above the roof
	/// alone, no sky light either time: the floor under it is as dark as under an opaque roof or as
	/// lit as without one, by the roof's Transparency and not its Material (ForceField at 0.9 cast a full
	/// shadow before). A roof with the shadow-only attribute shades the floor at any Transparency and is
	/// not in the picture from below; without CastShadow it does nothing.
	#[test]
	fn transparency_cuts_a_parts_shadows_and_a_shadow_only_part_casts_unseen() {
		let (_state, renderer) = offline_renderer("shadow-caster");
		// (Material, Transparency, CastShadow, the shadow-only attribute)
		type Roof = (u32, f32, bool, bool);
		let scene = |roof: Option<Roof>, lamp: bool| {
			let mut model = ModelBuilder::new("Shade");
			model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(160.0, 1.0, 160.0), color: [255; 3], ..Default::default() });
			if let Some((material, transparency, cast_shadow, shadow_only)) = roof {
				let part = model.part(&PartSpec { name: "Roof".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 20.0, 0.0)), size: Vec3::new(100.0, 1.0, 100.0), material, transparency, cast_shadow, ..Default::default() });
				if shadow_only {
					model.set(part, "Attributes", Attributes::new().with(crate::scene::SHADOW_ONLY, Variant::Bool(true)));
				}
			}
			if lamp {
				let carrier = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 30.0, 0.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
				model.child(carrier, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 60.0f32).with_property("Brightness", 5.0f32));
			}
			let mut scene = crate::scene::extract::extract(&model.into_document());
			let environment = &mut scene.environment;
			(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
			if lamp {
				environment.brightness = 0.0;
			}
			scene
		};
		// the floor under the roof's middle from below the roof, and the roof's underside from the floor
		let view = |eye: [f32; 3], target: [f32; 3]| ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye, target, fov: 40.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
		let views = [view([0.0, 12.0, -3.0], [0.0; 3]), view([0.0, 2.0, -1.0], [0.0, 20.0, 0.0])];
		let draw = |roof: Option<Roof>, lamp: bool| {
			let (images, _) = renderer.render(&scene(roof, lamp), &views).unwrap();
			(mean_level(&images[0]), images[1].rgba.clone())
		};
		const SMOOTH_PLASTIC: u32 = 272;
		const GLASS: u32 = 1568;
		const FORCEFIELD: u32 = 1584;
		for lamp in [false, true] {
			let by = if lamp { "a PointLight" } else { "the sun" };
			let (lit, sky) = draw(None, lamp);
			let (dark, roofed) = draw(Some((SMOOTH_PLASTIC, 0.0, true, false)), lamp);
			assert!(lit - dark > 40.0, "{by}: an opaque roof takes the light off the floor ({lit} lit, {dark} under it)");
			assert!(roofed != sky, "{by}: an opaque roof is in the picture from below");
			// (the roof, whether it shades the floor, whether it is in the picture from below: a ForceField one
			// seen head-on shows nothing either way)
			let cases: [(Roof, bool, Option<bool>); 9] = [
				((SMOOTH_PLASTIC, 0.74, true, false), true, Some(true)),
				((SMOOTH_PLASTIC, 0.75, true, false), false, Some(true)),
				((GLASS, 0.74, true, false), true, Some(true)),
				((GLASS, 0.9, true, false), false, Some(true)),
				((FORCEFIELD, 0.5, true, false), true, None),
				((FORCEFIELD, 0.9, true, false), false, None),
				((FORCEFIELD, 0.999, true, true), true, Some(false)),
				((SMOOTH_PLASTIC, 1.0, true, true), true, Some(false)),
				((SMOOTH_PLASTIC, 0.0, false, true), false, Some(false)),
			];
			for (roof, shades, seen) in cases {
				let (level, below) = draw(Some(roof), lamp);
				let share = (lit - level) / (lit - dark);
				assert!(if shades { share > 0.9 } else { share < 0.1 }, "{by}, roof {roof:?}: {share} of an opaque roof's shadow on the floor");
				assert!(seen.is_none_or(|seen| seen == (below != sky)), "{by}, roof {roof:?}: in the picture from below, {}", below != sky);
			}
		}
	}

	/// A floor lit by the sun alone under a roof of blocks. With the sun's shadow maps (the default) any
	/// roof shades it. Without them (the Lighting attribute scene::NO_SUN_SHADOW_MAPS) only the light grid
	/// stops the sun: a roof 20 studs up closes the grid over the floor and still shades it, a roof 3 studs
	/// up lies under the voxel the floor reads and leaves it lit, and an open floor is lit as before.
	#[test]
	fn without_the_suns_shadow_maps_only_the_light_grid_stops_the_sun() {
		let (_state, renderer) = offline_renderer("no-sun-shadow-maps");
		let scene = |roof: Option<f32>, maps: bool| {
			let mut model = ModelBuilder::new("Shade");
			model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(160.0, 1.0, 160.0), color: [255; 3], ..Default::default() });
			if let Some(height) = roof {
				model.part(&PartSpec { name: "Roof".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, height, 0.0)), size: Vec3::new(100.0, 1.0, 100.0), ..Default::default() });
			}
			let mut document = model.into_document();
			if !maps {
				let root = document.dom.root_ref();
				let lighting = document.dom.insert(root, rbx_dom_weak::InstanceBuilder::new("Lighting").with_property("Attributes", Attributes::new().with(crate::scene::NO_SUN_SHADOW_MAPS, Variant::Bool(true))));
				assert!(!crate::scene::Environment::from_lighting(&document.dom, document.dom.get_by_ref(lighting).unwrap()).sun_shadow_maps, "the attribute on Lighting turns the maps off");
			}
			let mut scene = crate::scene::extract::extract(&document);
			let environment = &mut scene.environment;
			(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
			environment.sun_shadow_maps = maps;
			scene
		};
		// the floor under the roof's middle, from under the lower roof
		let views = [ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: [0.0, 2.0, -3.0], target: [0.0; 3], fov: 40.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() }];
		let draw = |roof: Option<f32>, maps: bool| {
			let (images, _) = renderer.render(&scene(roof, maps), &views).unwrap();
			mean_level(&images[0])
		};
		// (the high roof within one layer of the grid, 21.5-22.5: one across a grid line fills each layer by its share)
		let (lit, dark) = (draw(None, true), draw(Some(22.0), true));
		assert!(lit - dark > 40.0, "with the maps a roof takes the sun off the floor ({lit} lit, {dark} under it)");
		// (the roof's height, the maps, whether the floor under it is shaded)
		for (roof, maps, shades) in [(Some(3.0), true, true), (None, false, false), (Some(22.0), false, true), (Some(3.0), false, false)] {
			let share = (lit - draw(roof, maps)) / (lit - dark);
			assert!(if shades { share > 0.9 } else { share < 0.1 }, "roof {roof:?}, shadow maps {maps}: {share} of a roof's shadow on the floor");
		}
	}
