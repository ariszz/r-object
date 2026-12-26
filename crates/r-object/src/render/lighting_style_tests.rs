	use super::*;
	use crate::render::fixture_state::{mean_level, offline_renderer};
	use crate::scene::build::{ModelBuilder, PartSpec};

	/// A shadowed PointLight (Range 16, Brightness 2) 8 studs over a white floor with an opaque 6 x 0.4
	/// x 6 plate beside and under it, no other light, seen straight down at three points of the floor:
	/// in the plate's shadow, as far from the light on the other side, and 17.5 studs from the light,
	/// past its Range. Under Realistic the shadow is dark and past the Range nothing is lit; under Soft
	/// (the engine's frames, fixtures/lighting-style.luau) the floor takes the lights' voxels: no shadow
	/// map, the shadow lit like the other side, light past the Range, Shadows or not, and a light placed
	/// with a playback lights the floor near the camera too.
	#[test]
	fn soft_lighting_style_lights_surfaces_from_the_voxels() {
		let (_state, renderer) = offline_renderer("lighting-style");
		let scene = |soft: bool, shadows: bool, placed: bool| {
			let mut model = ModelBuilder::new("Style");
			model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(60.0, 1.0, 60.0), color: [255; 3], material: 272, ..Default::default() });
			model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::new(5.0, 4.0, 0.0)), size: Vec3::new(6.0, 0.4, 6.0), color: [255; 3], material: 272, ..Default::default() });
			let carrier = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 8.0, 0.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(carrier, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", shadows).with_property("Range", 16.0f32).with_property("Brightness", 2.0f32));
			let mut scene = crate::scene::extract::extract(&model.into_document());
			for light in &mut scene.lights {
				light.placed = placed;
			}
			let environment = &mut scene.environment;
			(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0, 0.0);
			environment.lighting_style = if soft { crate::scene::environment::LIGHTING_STYLE_SOFT } else { 0 };
			scene
		};
		// the floor straight under each camera: in the plate's shadow, the other side, past the Range
		let view = |x: f32, z: f32| ViewRequest { width: 16, height: 16, camera: CameraSpec::LookAt { eye: [x, 40.0, z - 0.05], target: [x, 0.0, z], fov: 4.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
		let views = [view(10.0, 0.0), view(-10.0, 0.0), view(0.0, 17.5)];
		let draw = |soft: bool, shadows: bool, placed: bool| -> [f32; 3] {
			let (images, _) = renderer.render(&scene(soft, shadows, placed), &views).unwrap();
			[mean_level(&images[0]), mean_level(&images[1]), mean_level(&images[2])]
		};
		let [shade, open, past] = draw(false, true, false);
		assert!(open > 150.0 && shade < 0.15 * open, "Realistic: the plate shadows the floor ({shade} in its shadow, {open} on the other side)");
		assert!(past < 3.0, "Realistic: nothing lit past the Range ({past})");
		let [shade, open, past] = draw(true, false, false);
		assert!(open > 150.0 && shade > 0.9 * open, "Soft: the plate's shadow is lit like the other side ({shade} and {open})");
		assert!(past > 40.0, "Soft: the voxels light the floor past the Range ({past})");
		// with Shadows the plate takes some of the light off the voxels round it (voxel_field::visibility), no
		// shadow map's
		let [dimmed, other, far] = draw(true, true, false);
		assert!(dimmed < shade - 2.0 && dimmed > 0.6 * open, "Soft, Shadows: the plate's voxels a little darker ({dimmed} against {shade})");
		assert!((other - open).abs() < 3.0 && (far - past).abs() < 3.0, "Soft, Shadows: the other side and past the Range as without ({other}, {far})");
		let placed = draw(true, true, true);
		assert!(placed.iter().zip([dimmed, other, far]).all(|(a, b)| (a - b).abs() < 1.0), "Soft, placed with a playback: {placed:?} as {:?}", [dimmed, other, far]);
	}

	/// Under Soft, a shadowed PointLight (Brightness 0.5, Range 16) at the centre of the voxel (0..4, 8..12, 0..4), a
	/// 4-stud block filling the next voxel along -X or +X, a floor that casts nothing; and an unshadowed SurfaceLight
	/// facing +X from a face on the border x = 0 of the voxels' chunks. fixtures/lighting-style.luau "visibility" and "faces" in a
	/// Roblox client: the floor behind the -X block keeps about half the light (0.50-0.59), behind the +X block all of
	/// it; behind the face's plane the floor is dark (0 of 255 4 studs behind it, where the voxels' blur gave 92). Behind a face
	/// in the middle of a chunk the blur's light is on the floor (studio-automation 3d-light/lane-voxel-faces, face4-180).
	#[test]
	fn soft_lighting_style_dims_shadowed_voxels_and_ends_them_at_a_chunk_behind_a_face() {
		let (_state, renderer) = offline_renderer("soft-visibility");
		let floor = |model: &mut ModelBuilder| {
			model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(80.0, 1.0, 80.0), color: [255; 3], material: 272, cast_shadow: false, ..Default::default() });
		};
		let soft = |model: ModelBuilder| {
			let mut scene = crate::scene::extract::extract(&model.into_document());
			let environment = &mut scene.environment;
			(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0, 0.0);
			environment.lighting_style = crate::scene::environment::LIGHTING_STYLE_SOFT;
			scene
		};
		let point = |block: Option<f32>| {
			let mut model = ModelBuilder::new("Visibility");
			floor(&mut model);
			if let Some(x) = block {
				model.part(&PartSpec { name: "Block".into(), cframe: Affine3A::from_translation(Vec3::new(x, 10.0, 2.0)), size: Vec3::splat(4.0), color: [255; 3], ..Default::default() });
			}
			let carrier = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(2.0, 10.0, 2.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(carrier, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 16.0f32).with_property("Brightness", 0.5f32));
			soft(model)
		};
		let view = |x: f32, z: f32| ViewRequest { width: 16, height: 16, camera: CameraSpec::LookAt { eye: [x, 40.0, z - 0.05], target: [x, 0.0, z], fov: 4.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
		// the floor behind each block (8 and 12 studs out from the light)
		let draw = |scene: &crate::scene::Scene| -> [f32; 2] {
			let (images, _) = renderer.render(scene, &[view(-8.0, 2.0), view(12.0, 2.0)]).unwrap();
			[mean_level(&images[0]), mean_level(&images[1])]
		};
		let [minus, plus] = draw(&point(None));
		assert!(minus > 100.0 && (minus - plus).abs() < 2.0, "the open floor either side ({minus}, {plus})");
		let behind = draw(&point(Some(-2.0)))[0];
		assert!(behind < 0.85 * minus, "a block along -X darkens the floor behind it ({behind} against {minus})");
		let beyond = draw(&point(Some(6.0)))[1];
		assert!((beyond - plus).abs() < 1.0, "a block along +X, beside the light's own voxel, darkens nothing ({beyond} against {plus})");
		// the SurfaceLight: its carrier 1 x 4 x 4 behind the face, the floor 4 studs behind the plane and 2 in front
		let mut model = ModelBuilder::new("Face");
		floor(&mut model);
		let carrier = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(-0.5, 4.0, 0.0)), size: Vec3::new(1.0, 4.0, 4.0), transparency: 1.0, cast_shadow: false, ..Default::default() });
		model.child(carrier, rbx_dom_weak::InstanceBuilder::new("SurfaceLight").with_property("Face", rbx_dom_weak::types::Enum::from_u32(0)).with_property("Angle", 90.0f32).with_property("Range", 16.0f32).with_property("Brightness", 2.0f32));
		let (images, _) = renderer.render(&soft(model), &[view(-4.0, 0.0), view(2.0, 0.0)]).unwrap();
		let (back, front) = (mean_level(&images[0]), mean_level(&images[1]));
		assert!(front > 150.0 && back < 3.0, "behind the face's plane dark ({back}), in front lit ({front})");
		// another in the middle of a chunk, 6 studs over a grey floor: 6 studs behind its plane, 2 behind and 2 in front
		let mut model = ModelBuilder::new("Middle");
		model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(34.0, 27.0, 34.0)), size: Vec3::new(60.0, 2.0, 60.0), color: [77; 3], material: 272, cast_shadow: false, ..Default::default() });
		let carrier = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(35.9, 34.0, 34.0)), size: Vec3::new(0.2, 4.0, 4.0), transparency: 1.0, cast_shadow: false, ..Default::default() });
		model.child(carrier, rbx_dom_weak::InstanceBuilder::new("SurfaceLight").with_property("Face", rbx_dom_weak::types::Enum::from_u32(0)).with_property("Angle", 180.0f32).with_property("Range", 16.0f32).with_property("Brightness", 4.5f32));
		let over = |x: f32| ViewRequest { camera: CameraSpec::LookAt { eye: [x, 68.0, 33.95], target: [x, 28.0, 34.0], fov: 0.5 }, ..view(0.0, 0.0) };
		let (images, _) = renderer.render(&soft(model), &[over(30.0), over(34.0), over(38.0)]).unwrap();
		let levels: Vec<f32> = images.iter().map(mean_level).collect();
		// (studio-automation 3d-light/lane-voxel-faces, "face4-180", read where these views look, 0.35 studs wide. At the first the
		// light runs out, 4 levels to a stud)
		assert!(levels.iter().zip([(3.7f32, 3.0f32), (66.9, 1.5), (121.2, 1.5)]).all(|(level, (recorded, within))| (level - recorded).abs() < within), "6 and 2 studs behind a face in the middle of a chunk and 2 in front: {levels:?}, recorded 3.7, 66.9 and 121.2");
	}

	/// Under LightingStyle Soft a floor takes the whole of a lamp's voxel light, whatever EnvironmentSpecularScale is (common.wgsl
	/// VOXEL_LIGHT_SURFACES_SOFT): a grey SmoothPlastic floor 6 studs under a white PointLight (Range 16, Brightness 0.88) with no
	/// other light, below it and 8 and 12 studs beside (studio-automation 3d-light/lane-voxel-colors, "grey1").
	#[test]
	fn a_soft_lamp_lights_a_floor_in_full_whatever_the_environment_scales() {
		let (_state, renderer) = offline_renderer("soft-strength");
		let scene = |color: u8, specular_scale: f32| {
			let mut model = ModelBuilder::new("Strength");
			model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(2.0, 27.0, 2.0)), size: Vec3::new(60.0, 2.0, 60.0), color: [color; 3], material: 272, cast_shadow: false, ..Default::default() });
			let lamp = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(2.0, 34.0, 2.0)), size: Vec3::splat(0.2), transparency: 1.0, ..Default::default() });
			model.child(lamp, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 16.0f32).with_property("Brightness", 0.88f32));
			let mut scene = crate::scene::extract::extract(&model.into_document());
			let environment = &mut scene.environment;
			(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0, specular_scale, 0.0);
			environment.lighting_style = crate::scene::environment::LIGHTING_STYLE_SOFT;
			scene
		};
		let views = |linear_scale: Option<f32>| [2.0f32, 10.0, 14.0].map(|x| ViewRequest { width: 16, height: 16, camera: CameraSpec::LookAt { eye: [x, 60.0, 1.95], target: [x, 28.0, 2.0], fov: 0.5 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, linear_scale, ..Default::default() });
		let level = |image: &ViewImage| image.rgba.chunks(4).map(|pixel| pixel[1] as f32).sum::<f32>() / (image.rgba.len() / 4) as f32;
		let draw = |color: u8, specular_scale: f32, linear_scale: Option<f32>| renderer.render(&scene(color, specular_scale), &views(linear_scale)).unwrap().0.iter().map(level).collect::<Vec<_>>();
		for (found, recorded) in draw(163, 0.0, None).into_iter().zip([160.0f32, 150.9, 115.8]) {
			assert!((found - recorded).abs() < 1.2, "{found}, recorded {recorded}");
		}
		// (without the tone curve a level's square goes with the light; the black floor's is its reflection of the sky alone)
		let light = |specular_scale: f32| (draw(163, specular_scale, Some(1.0))[0].powi(2) - draw(0, specular_scale, Some(1.0))[0].powi(2)).max(0.0);
		let (without, with) = (light(0.0), light(1.0));
		assert!(without > 2500.0 && (with / without - 1.0).abs() < 0.02, "the light at EnvironmentSpecularScale 0 and 1: {without}, {with}");
	}

	/// Under Soft a metal takes the lights' voxels as a surface of its colour that is not metal does (mesh.wgsl
	/// `surface_voxel_weight`; the scene board's technology group in a 0.747 client: a red Metal ball by a PointLight
	/// under Soft reads (217, 44, 12) of 255 at night, where r-object drew it (96, 14, 6) with the voxels' light on its
	/// diffuse alone). An unshadowed PointLight 3 studs over a red Metal floor and over a red SmoothPlastic one, no sun,
	/// ambient or sky light, seen straight down from 10 studs: what the light adds is about the same on both, read in
	/// radiance.
	#[test]
	fn soft_lighting_style_lights_a_metal_from_the_voxels_as_its_colour() {
		let (_state, renderer) = offline_renderer("soft-metal");
		let scene = |material: u32, light: bool| {
			let mut model = ModelBuilder::new("Metal");
			model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(20.0, 1.0, 20.0), color: [230, 77, 51], material, cast_shadow: false, ..Default::default() });
			if light {
				let carrier = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 3.0, 0.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
				model.child(carrier, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", false).with_property("Range", 12.0f32).with_property("Brightness", 3.0f32));
			}
			let mut scene = crate::scene::extract::extract(&model.into_document());
			let environment = &mut scene.environment;
			// (EnvironmentSpecularScale left at 1: it is what makes a metal metallic)
			(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
			environment.lighting_style = crate::scene::environment::LIGHTING_STYLE_SOFT;
			scene
		};
		// without the tone curve the image is the square root of the exposed radiance times the view's scale
		let view = ViewRequest { width: 16, height: 16, camera: CameraSpec::LookAt { eye: [0.0, 10.0, -0.05], target: [0.0; 3], fov: 10.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, linear_scale: Some(0.1), ..Default::default() };
		let radiance = |material: u32, light: bool| -> f32 {
			let (images, _) = renderer.render(&scene(material, light), std::slice::from_ref(&view)).unwrap();
			assert!(images[0].rgba.chunks(4).all(|pixel| pixel[..3].iter().all(|&channel| channel < 250)), "material {material}: read unclipped");
			images[0].rgba.chunks(4).map(|pixel| pixel[..3].iter().map(|&channel| (channel as f32 / 255.0).powi(2)).sum::<f32>()).sum::<f32>() / (images[0].rgba.len() / 4) as f32
		};
		let plastic = radiance(272, true) - radiance(272, false);
		let metal = radiance(1088, true) - radiance(1088, false);
		assert!(plastic > 0.05, "the voxels light the plastic floor ({plastic})");
		assert!(metal > 0.9 * plastic && metal < 1.15 * plastic, "the voxels light the metal floor as the plastic one ({metal} against {plastic})");
	}

	/// A graphics quality level's per-pixel reach for local lights (crate::quality::Quality::light_reach; the
	/// client's `lightline`): the same shadowed PointLight and plate under Realistic, seen from 100 studs up.
	/// Without a level and at 17 (per pixel to 275 studs) the plate's shadow is dark; at 14 (per pixel to ~55)
	/// the floor 100 studs off takes the lights' voxels, the shadow lit like the other side, and at 13 (none
	/// per pixel) every surface does, as under Soft.
	#[test]
	fn a_quality_level_lights_per_pixel_only_to_its_reach() {
		let (_state, renderer) = offline_renderer("quality-lights");
		let mut model = ModelBuilder::new("Reach");
		model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(60.0, 1.0, 60.0), color: [255; 3], material: 272, ..Default::default() });
		model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::new(5.0, 4.0, 0.0)), size: Vec3::new(6.0, 0.4, 6.0), color: [255; 3], material: 272, ..Default::default() });
		let carrier = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 8.0, 0.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
		model.child(carrier, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", true).with_property("Range", 16.0f32).with_property("Brightness", 2.0f32));
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0, 0.0);
		// the floor straight under each camera: in the plate's shadow, the other side
		let view = |x: f32, quality: Option<u32>| ViewRequest { width: 16, height: 16, camera: CameraSpec::LookAt { eye: [x, 100.0, -0.05], target: [x, 0.0, 0.0], fov: 1.6 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, quality, ..Default::default() };
		for (quality, shadowed) in [(None, true), (Some(17), true), (Some(14), false), (Some(13), false)] {
			let (images, _) = renderer.render(&scene, &[view(10.0, quality), view(-10.0, quality)]).unwrap();
			let (shade, open) = (mean_level(&images[0]), mean_level(&images[1]));
			assert!(open > 40.0, "level {quality:?}: the floor beside the light is lit ({open})");
			if shadowed {
				assert!(shade < 0.15 * open, "level {quality:?}: per pixel, the plate shadows the floor ({shade} in its shadow, {open} on the other side)");
			} else {
				assert!(shade > 0.9 * open, "level {quality:?}: from the voxels, the plate's shadow is lit like the other side ({shade} and {open})");
			}
		}
	}

	/// A SurfaceLight lights its own face, as a Roblox client does (lights.wgsl `local_light_share`; the scene board's
	/// lights/surface-face-Top: a grey plate's face 231 under its own light, 3 in r-object before): at night a plate whose top
	/// face carries the light, the same plate lit straight down by a like face a stud above it, and a black plate there, which shows the
	/// highlight alone, each read within 2 of 255 of studio-automation 3d-light/lane-surface-own-face (0.751: 167.5, 168.0 and 9.0, the
	/// camera 12 studs up, 16 back and 9, -9 and 0 studs beside the plate). Its unlit side stays dark.
	#[test]
	fn a_surface_light_lights_its_own_face() {
		let (_state, renderer) = offline_renderer("surface-own-face");
		// NormalId: Top 1, Bottom 4
		let light = |face: u32| rbx_dom_weak::InstanceBuilder::new("SurfaceLight").with_property("Face", rbx_dom_weak::types::Enum::from_u32(face)).with_property("Angle", 90.0f32).with_property("Range", 10.0f32).with_property("Brightness", 1.0f32);
		let scene = |own: bool, color: u8| {
			let mut model = ModelBuilder::new("Own");
			let plate = model.part(&PartSpec { name: "Plate".into(), cframe: Affine3A::from_translation(Vec3::ZERO), size: Vec3::new(4.0, 0.4, 4.0), color: [color; 3], material: 272, cast_shadow: false, ..Default::default() });
			if own {
				model.child(plate, light(1));
			} else {
				let above = model.part(&PartSpec { name: "Above".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 1.3, 0.0)), size: Vec3::new(4.0, 0.2, 4.0), transparency: 1.0, cast_shadow: false, ..Default::default() });
				model.child(above, light(4));
			}
			let mut scene = crate::scene::extract::extract(&model.into_document());
			let environment = &mut scene.environment;
			(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0, 0.0);
			scene
		};
		// the top face's middle and the side facing the camera, from above and in front, the camera `x` studs beside the plate
		let view = |x: f32, target: [f32; 3]| ViewRequest { width: 16, height: 16, camera: CameraSpec::LookAt { eye: [x, 12.0, -16.0], target, fov: 0.5 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
		let (own, _) = renderer.render(&scene(true, 160), &[view(9.0, [0.0, 0.2, 0.0]), view(9.0, [0.0, 0.0, -2.0])]).unwrap();
		let [lit, shine] = [(160, -9.0), (0, 0.0)].map(|(color, x)| mean_level(&renderer.render(&scene(false, color), &[view(x, [0.0, 0.2, 0.0])]).unwrap().0[0]));
		for (found, recorded, what) in [(mean_level(&own[0]), 167.5f32, "the plate's face under its own light"), (lit, 168.0, "the plate lit from a stud above"), (shine, 9.0, "a black plate's highlight there")] {
			assert!((found - recorded).abs() < 2.0, "{what}: {found}, recorded {recorded}");
		}
		let side = mean_level(&own[1]);
		assert!(side < 3.0, "its side, behind the face's plane: {side}");
	}

	/// A white cube on a white floor under Ambient alone, seen straight down. The light-grid
	/// fixture's "contacts" in the engine (0.747): LightingStyle Soft darkens it by 0.874 of Realistic's darkening.
	#[test]
	fn soft_lighting_style_darkens_contacts_less() {
		let (_state, renderer) = offline_renderer("soft-occlusion");
		let scene = |soft: bool, cube: bool| {
			let mut model = ModelBuilder::new("Contact");
			model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(40.0, 1.0, 40.0), color: [255; 3], material: 272, ..Default::default() });
			if cube {
				model.part(&PartSpec { name: "Cube".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 2.0, 0.0)), size: Vec3::splat(4.0), color: [255; 3], material: 272, ..Default::default() });
			}
			let mut scene = crate::scene::extract::extract(&model.into_document());
			let environment = &mut scene.environment;
			(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::splat(0.5), Vec3::ZERO, 0.0, 0.0, 0.0);
			environment.global_shadows = false;
			environment.lighting_style = if soft { crate::scene::environment::LIGHTING_STYLE_SOFT } else { 0 };
			scene
		};
		// straight down over the cube: the floor round it and its top, as lit as the open floor but for the occlusion
		let view = |linear_scale: f32| ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: [0.0, 12.0, -0.05], target: [0.0; 3], fov: 40.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, linear_scale: Some(linear_scale), ..Default::default() };
		// each pixel's radiance (green's): without the tone curve the image is the square root of the exposed radiance
		// times the view's scale
		let draw = |soft: bool, cube: bool, linear_scale: f32| -> Vec<f32> {
			let (images, _) = renderer.render(&scene(soft, cube), &[view(linear_scale)]).unwrap();
			images[0].rgba.chunks(4).map(|pixel| (pixel[1] as f32 / 255.0).powi(2)).collect()
		};
		// read in radiance, the open floor near the top of the 8 bits: through the tone curve the darkening is 1 to 4
		// levels of 255 and Soft's smaller share of it is lost in the rounding (a GPU read 0.82 of Realistic's, the
		// software adapter 0.78, the two a level apart on a tenth of the pixels)
		let floor = draw(false, false, 1.0).iter().sum::<f32>() / (64 * 64) as f32;
		assert!(floor > 0.001 && floor < 1.0, "the open floor's radiance read unclipped ({floor})");
		let linear_scale = 0.8 / floor;
		let (open, realistic, soft) = (draw(false, false, linear_scale), draw(false, true, linear_scale), draw(true, true, linear_scale));
		assert!(open.iter().all(|&open| (0.7..0.9).contains(&open)), "the open floor near the top of the range");
		// over the pixels Realistic's occlusion darkens by 2 % or more
		let (mut darkened, mut by_realistic, mut by_soft) = (0, 0.0, 0.0);
		for ((open, realistic), soft) in open.iter().zip(&realistic).zip(&soft) {
			if open - realistic > 0.02 * open {
				darkened += 1;
				by_realistic += open - realistic;
				by_soft += open - soft;
			}
		}
		assert!(darkened > 20, "Realistic darkens the cube's foot ({darkened} pixels)");
		let ratio = by_soft / by_realistic;
		assert!((0.8..0.95).contains(&ratio), "Soft darkens it {ratio} as much");
	}

	/// A white floor under a 48-stud roof whose bottom is 8 studs up, lit by the sky's specular light alone at EV +2,
	/// seen straight down from under the roof's middle. The light-grid fixture's "sky" in the engine (0.747): it reflects
	/// the closed grid's warm grey ((9.6, 9.6, 8.8) of 255 against the open floor's blue sky (16, 37, 59)).
	#[test]
	fn the_closed_grid_reflects_a_grey_sky() {
		let (_state, renderer) = offline_renderer("closed-specular");
		let mut model = ModelBuilder::new("Roofed");
		model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(64.0, 1.0, 64.0), color: [255; 3], material: 272, ..Default::default() });
		model.part(&PartSpec { name: "Roof".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 10.0, 0.0)), size: Vec3::new(48.0, 4.0, 48.0), color: [255; 3], material: 272, ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness, environment.exposure_compensation) = (Vec3::ZERO, Vec3::ZERO, 0.0, 1.0, 0.0, 2.0);
		let views = [ViewRequest { width: 32, height: 32, camera: CameraSpec::LookAt { eye: [0.0, 7.5, -0.05], target: [0.0; 3], fov: 10.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() }];
		let (images, _) = renderer.render(&scene, &views).unwrap();
		let mean = |channel: usize| images[0].rgba.chunks(4).map(|pixel| pixel[channel] as f32).sum::<f32>() / (images[0].rgba.len() / 4) as f32;
		let [red, green, blue] = [mean(0), mean(1), mean(2)];
		assert!(green > 5.0 && red >= blue - 0.5 && green >= blue - 0.5, "a grey under the roof, not the blue sky: ({red}, {green}, {blue})");
	}
