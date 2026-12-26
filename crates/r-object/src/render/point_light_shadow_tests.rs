	use super::*;
	use crate::render::fixture_state::offline_renderer;
	use crate::scene::build::{ModelBuilder, PartSpec};

	/// One setup: a PointLight (Range 120, Brightness 8) on an invisible carrier 3 studs over a white floor
	/// `half` studs each way (none at 0) round `origin`, the floor casting shadows or not, the light shadowed or not
	struct Setup {
		origin: Vec3,
		half: f32,
		floor_casts: bool,
		shadows: bool,
	}

	fn scene(setups: &[Setup], blocks: &[(Vec3, Vec3)]) -> Scene {
		let mut model = ModelBuilder::new("PointShadows");
		for (index, setup) in setups.iter().enumerate() {
			if setup.half > 0.0 {
				let cframe = Affine3A::from_translation(setup.origin + Vec3::new(0.0, -0.5, 0.0));
				model.part(&PartSpec { name: format!("Floor{index}"), cframe, size: Vec3::new(setup.half * 2.0, 1.0, setup.half * 2.0), color: [255; 3], material: 272, cast_shadow: setup.floor_casts, ..Default::default() });
			}
			let cframe = Affine3A::from_translation(setup.origin + Vec3::new(0.0, 3.0, 0.0));
			let carrier = model.part(&PartSpec { name: format!("Lamp{index}"), cframe, size: Vec3::ONE, color: [255; 3], material: 272, transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(carrier, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", setup.shadows).with_property("Range", 120.0f32).with_property("Brightness", 8.0f32));
		}
		for (index, (at, size)) in blocks.iter().enumerate() {
			model.part(&PartSpec { name: format!("Block{index}"), cframe: Affine3A::from_translation(*at), size: *size, color: [255; 3], material: 272, ..Default::default() });
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0, 0.0);
		scene
	}

	/// The mean radiance of small views (a 3-degree field) from each eye at its target, read without the tone
	/// curve: the image is the square root of the exposed radiance times `scale`
	fn radiances(renderer: &Renderer, scene: &Scene, looks: &[([f32; 3], [f32; 3])], scale: f32) -> Vec<f32> {
		let views: Vec<ViewRequest> = looks.iter().map(|&(eye, target)| ViewRequest { width: 16, height: 16, camera: CameraSpec::LookAt { eye, target, fov: 3.0 }, background: Background::Color([0.0; 3]), bloom: false, linear_scale: Some(scale), ..Default::default() }).collect();
		let (images, _) = renderer.render(scene, &views).unwrap();
		images.iter().map(|image| image.rgba.chunks(4).map(|pixel| (pixel[1] as f32 / 255.0).powi(2)).sum::<f32>() / (image.rgba.len() / 4) as f32 / scale).collect()
	}

	/// A shadowed PointLight darkens the floor it grazes by its own shadow, a variance shadow map of warped depth,
	/// as a Roblox client draws it (lights.wgsl `point_light_shadow`, fixtures/local-lights.luau "extent" and
	/// "parts"): by the shadow face's planar depth, alike along an axis and a diagonal; not near where the floor
	/// ends in the map; not at all where the floor casts no shadow; the same thousands of studs from the origin;
	/// and nothing passes a board 0.02 studs thick
	#[test]
	fn point_light_shadows() {
		let (_state, renderer) = offline_renderer("point-shadow");
		let at = |x: f32| Vec3::new(x, 0.0, 0.0);
		let setup = |origin: Vec3, half: f32, floor_casts: bool, shadows: bool| Setup { origin, half, floor_casts, shadows };
		let setups = [
			setup(at(0.0), 90.0, true, false),
			setup(at(500.0), 90.0, true, true),
			setup(at(1000.0), 40.0, true, true),
			setup(at(1500.0), 40.0, true, false),
			setup(at(2000.0), 90.0, false, true),
			setup(at(20000.0), 90.0, true, true),
			setup(at(20500.0), 90.0, true, false),
			// a board 0.02 thick between a light and a wall, without and with Shadows
			setup(at(3000.0), 0.0, true, false),
			setup(at(3500.0), 0.0, true, true),
		];
		let blocks: Vec<(Vec3, Vec3)> = [3000.0, 3500.0].iter().flat_map(|&x| [(Vec3::new(x + 5.0, 3.0, 0.0), Vec3::new(0.02, 4.0, 4.0)), (Vec3::new(x + 10.5, 3.0, 0.0), Vec3::new(1.0, 8.0, 8.0))]).collect();
		let scene = scene(&setups, &blocks);
		// straight down onto a floor point `offset` from a setup's light, and onto the wall behind the board
		let down = |origin: f32, offset: [f32; 2]| ([origin + offset[0], 40.0, offset[1] + 0.001], [origin + offset[0], 0.0, offset[1]]);
		let wall = |origin: f32| ([origin + 8.0, 3.0, 0.01], [origin + 10.0, 3.0, 0.0]);
		let looks = [
			down(0.0, [50.0, 0.0]),
			down(0.0, [50.0, 50.0]),
			down(500.0, [50.0, 0.0]),
			down(500.0, [50.0, 50.0]),
			down(1000.0, [38.0, 0.0]),
			down(1500.0, [38.0, 0.0]),
			down(2000.0, [50.0, 0.0]),
			down(20000.0, [50.0, 0.0]),
			down(20500.0, [50.0, 0.0]),
			wall(3000.0),
			wall(3500.0),
		];
		// the open floor 50 studs out near the top of the range
		let open = radiances(&renderer, &scene, &looks[..1], 1.0)[0];
		assert!(open > 1e-4 && open < 1.0, "the open floor's radiance read unclipped ({open})");
		let lit = radiances(&renderer, &scene, &looks, 0.7 / open);
		let (axis, diagonal) = (lit[2] / lit[0], lit[3] / lit[1]);
		// 0.93 with the warp and the blur by size fitted to Studio 0.751's recordings of lights of Range 5 to 20 (lights.wgsl
		// POINT_SHADOW_WARP); a 0.748 client capture, which is no source now, read 0.918 and 0.917 here, and no Studio
		// recording of a Range 120 light exists yet, so this holds the darkening's presence and its squares, not its depth
		assert!((0.8..0.95).contains(&axis) && (axis - diagonal).abs() < 0.02, "a floor 50 studs out keeps {axis} along an axis, {diagonal} diagonally");
		// the client: 1.000 (the rule: 0.981)
		let edge = lit[4] / lit[5];
		assert!(edge > 0.99, "a floor 80 across keeps {edge} 38 studs out");
		let uncast = lit[6] / lit[0];
		assert!(uncast > 0.995, "a floor casting no shadow keeps {uncast}");
		let far = lit[7] / lit[8];
		assert!((far - axis).abs() < 0.01, "20,000 studs out the floor keeps {far}, at the origin {axis}");
		assert!(lit[9] > 0.05 && lit[10] < 0.02 * lit[9], "behind the board the wall keeps {} of {}", lit[10], lit[9]);
	}

	/// Across a knife edge a point or spot light's shadow goes as Studio draws it (0.750, quality 21, the
	/// light-knife-edge experiment; render::shadow_width): a light of Range 30 8 studs over a floor, a board's
	/// edge 4 studs up casting its shadow 4 studs out; what the floor keeps of the unshadowed light a little inside
	/// the edge's shadow, at the edge and out over the lit side. A PointLight over the origin: Studio 0.20, 0.39,
	/// 0.77 and 0.95 at 3.95, 4.0, 4.1 and 4.2 (the box filter before: 0.23, 0.46, 0.94 and 1.00); SpotLights over
	/// the edge facing down, Angle 30: 0.00 and 0.89 at 3.95 and 4.05 (before 0.24 and 0.75), Angle 120: 0.15 and 0.80
	/// at 3.9 and 4.2 (before 0.02 and 1.00)
	#[test]
	fn point_light_knife_edges() {
		let (_state, renderer) = offline_renderer("point-knife");
		// (the light: a SpotLight's Angle or none, over x = 0 or over the edge), each shadowed and not
		let lamps: [(Option<f32>, f32); 3] = [(None, 0.0), (Some(30.0), 4.0), (Some(120.0), 4.0)];
		let mut model = ModelBuilder::new("PointKnifeEdges");
		let origin = |lamp: usize, shadows: bool| Vec3::new(lamp as f32 * 200.0, 0.0, if shadows { 0.0 } else { 200.0 });
		for (index, &(angle, lamp_x)) in lamps.iter().enumerate() {
			for shadows in [true, false] {
				let at = origin(index, shadows);
				model.part(&PartSpec { name: format!("Floor{index}{shadows}"), cframe: Affine3A::from_translation(at + Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(40.0, 1.0, 40.0), color: [255; 3], material: 272, ..Default::default() });
				// the board's edge where the line from the light to x = 4 on the floor crosses 4 studs up
				let edge = lamp_x + (4.0 - lamp_x) * 0.5;
				model.part(&PartSpec { name: format!("Board{index}{shadows}"), cframe: Affine3A::from_translation(at + Vec3::new(edge - 6.0, 3.9, 0.0)), size: Vec3::new(12.0, 0.2, 20.0), color: [255; 3], material: 272, ..Default::default() });
				let carrier = model.part(&PartSpec { name: format!("Lamp{index}{shadows}"), cframe: Affine3A::from_translation(at + Vec3::new(lamp_x, 8.0, 0.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
				let light = match angle {
					None => rbx_dom_weak::InstanceBuilder::new("PointLight"),
					Some(angle) => rbx_dom_weak::InstanceBuilder::new("SpotLight").with_property("Angle", angle).with_property("Face", rbx_dom_weak::types::Enum::from_u32(4)),
				};
				model.child(carrier, light.with_property("Shadows", shadows).with_property("Range", 30.0f32).with_property("Brightness", 0.5f32));
			}
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0, 0.0);
		// what the floor keeps x studs out under a light, straight down from half a stud over the floor (under the board)
		let keeps = |lamp: usize, xs: &[f32]| -> Vec<f32> {
			let looks: Vec<([f32; 3], [f32; 3])> = [true, false].iter().flat_map(|&shadows| xs.iter().map(move |&x| (origin(lamp, shadows) + Vec3::new(x, 0.5, 0.001), origin(lamp, shadows) + Vec3::new(x, 0.0, 0.0)))).map(|(eye, target)| (eye.to_array(), target.to_array())).collect();
			let open = radiances(&renderer, &scene, &looks[xs.len()..xs.len() + 1], 1.0)[0];
			let read = radiances(&renderer, &scene, &looks, 0.7 / open);
			(0..xs.len()).map(|index| read[index] / read[xs.len() + index]).collect()
		};
		let point = keeps(0, &[3.95, 4.0, 4.1, 4.2]);
		assert!((0.1..0.3).contains(&point[0]) && (0.3..0.5).contains(&point[1]), "a PointLight's edge keeps {point:?}");
		assert!((0.68..0.86).contains(&point[2]) && (0.9..0.985).contains(&point[3]), "a PointLight's lit side keeps {point:?}");
		let narrow = keeps(1, &[3.95, 4.05]);
		assert!(narrow[0] < 0.08 && narrow[1] > 0.8, "a SpotLight of Angle 30 keeps {narrow:?}");
		let wide = keeps(2, &[3.9, 4.2]);
		assert!((0.07..0.25).contains(&wide[0]) && (0.7..0.9).contains(&wide[1]), "a SpotLight of Angle 120 keeps {wide:?}");
	}

	/// The floor behind a wall stays dark beside the shadow of a pillar between the light and the wall too (lights.wgsl
	/// `point_light_shadow`'s second warp; the scene board's lights/point-shadows-True, Studio 0.751): 20-21 degrees round the
	/// light the floor sees the wall alone, the pillar's edge at 22.
	#[test]
	fn no_light_leaks_behind_two_casters() {
		let (_state, renderer) = offline_renderer("two-casters");
		let mut model = ModelBuilder::new("TwoCasters");
		let origin = |shadows: bool| Vec3::new(if shadows { 0.0 } else { 200.0 }, 0.0, 0.0);
		for shadows in [true, false] {
			let at = origin(shadows);
			for (name, centre, size) in [("Floor", Vec3::new(0.0, -0.5, 0.0), Vec3::new(64.0, 1.0, 64.0)), ("Pillar", Vec3::new(1.5, 1.5, -1.0), Vec3::new(1.0, 3.0, 1.0)), ("Wall", Vec3::new(0.0, 2.0, -4.0), Vec3::new(8.0, 4.0, 0.5))] {
				model.part(&PartSpec { name: format!("{name}{shadows}"), cframe: Affine3A::from_translation(at + centre), size, color: [255; 3], material: 272, ..Default::default() });
			}
			let carrier = model.part(&PartSpec { name: format!("Lamp{shadows}"), cframe: Affine3A::from_translation(at + Vec3::new(0.0, 1.5, 1.0)), size: Vec3::splat(0.3), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(carrier, rbx_dom_weak::InstanceBuilder::new("PointLight").with_property("Shadows", shadows).with_property("Range", 12.0f32).with_property("Brightness", 2.0f32));
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0, 0.0);
		// on the floor: behind the wall by the pillar's shadow, and in the open before the light
		let spots = [(3.25, -7.77), (3.4, -8.23), (3.56, -8.35), (0.0, 3.0)];
		let looks: Vec<([f32; 3], [f32; 3])> =
			[true, false].iter().flat_map(|&shadows| spots.iter().map(move |&(x, z)| ((origin(shadows) + Vec3::new(x, 0.5, z + 0.001)).to_array(), (origin(shadows) + Vec3::new(x, 0.0, z)).to_array()))).collect();
		let open = radiances(&renderer, &scene, &looks[7..], 1.0)[0];
		let read = radiances(&renderer, &scene, &looks, 0.7 / open);
		let keeps: Vec<f32> = (0..4).map(|index| read[index] / read[4 + index]).collect();
		assert!(keeps[..3].iter().all(|&share| share < 0.01), "behind the wall the floor keeps {keeps:?} of the light");
		assert!(keeps[3] > 0.95, "the open floor keeps {keeps:?}");
	}
