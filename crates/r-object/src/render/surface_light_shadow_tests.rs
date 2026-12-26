	use super::*;
	use crate::render::fixture_state::{mean_level, offline_renderer};
	use crate::scene::build::{ModelBuilder, PartSpec};
	use rbx_dom_weak::types::Enum;

	/// A shadowed SurfaceLight (Brightness 2) on a carrier, its shadows as a Roblox client draws them in
	/// the dark (notes/render.md "Local lights", fixtures/local-lights.luau).
	struct Lamp {
		/// The carrier's centre and size, opaque or not
		at: Vec3,
		size: Vec3,
		opaque: bool,
		face: u32,
		angle: f32,
		range: f32,
		shadows: bool,
	}

	fn scene(lamp: &Lamp, extra: &[(Vec3, Vec3)], floor: bool) -> Scene {
		let mut model = ModelBuilder::new("SurfaceShadows");
		if floor {
			model.part(&PartSpec { name: "Floor".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)), size: Vec3::new(80.0, 1.0, 80.0), color: [255; 3], material: 272, ..Default::default() });
		}
		for (index, (at, size)) in extra.iter().enumerate() {
			model.part(&PartSpec { name: format!("Block{index}"), cframe: Affine3A::from_translation(*at), size: *size, color: [255; 3], material: 272, ..Default::default() });
		}
		let (transparency, cast_shadow) = if lamp.opaque { (0.0, true) } else { (1.0, false) };
		let carrier = model.part(&PartSpec { name: "Lamp".into(), cframe: Affine3A::from_translation(lamp.at), size: lamp.size, color: [255; 3], material: 272, transparency, cast_shadow, ..Default::default() });
		model.child(
			carrier,
			rbx_dom_weak::InstanceBuilder::new("SurfaceLight")
				.with_property("Face", Enum::from_u32(lamp.face))
				.with_property("Angle", lamp.angle)
				.with_property("Shadows", lamp.shadows)
				.with_property("Range", lamp.range)
				.with_property("Brightness", 2.0f32),
		);
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let environment = &mut scene.environment;
		(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale, environment.brightness) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0, 0.0);
		scene
	}

	/// The mean level of a small view from `eye` at `target`.
	fn level(renderer: &Renderer, scene: &Scene, eye: [f32; 3], target: [f32; 3]) -> f32 {
		let view = ViewRequest { width: 16, height: 16, camera: CameraSpec::LookAt { eye, target, fov: 3.0 }, background: Background::Color([0.0, 0.0, 1.0]), bloom: false, ..Default::default() };
		let (images, _) = renderer.render(scene, &[view]).unwrap();
		mean_level(&images[0])
	}

	#[test]
	fn surface_light_shadows() {
		let (_state, renderer) = offline_renderer("surface-shadow");
		// nothing behind the face casts: a face down from the underside of a carrier 8 studs up (Bottom),
		// opaque or with a plate between the face and its shadow's point (Angle 60: one aimed face, its
		// near plane on the face; 180: six faces, cut at the face), lights the floor under it as an
		// invisible carrier does (the client: 4.02-4.27 against 4.14 in every case; r-object shadowed it whole)
		let under = |angle: f32, opaque: bool, plate: bool| {
			let lamp = Lamp { at: Vec3::new(0.0, 8.5, 0.0), size: Vec3::new(4.0, 1.0, 4.0), opaque, face: 4, angle, range: 16.0, shadows: true };
			let plate = if plate { vec![(Vec3::new(0.0, 9.0, 0.0), Vec3::new(6.0, 0.2, 6.0))] } else { Vec::new() };
			level(&renderer, &scene(&lamp, &plate, true), [0.0, 5.0, -12.0], [0.0, 0.0, 0.0])
		};
		for angle in [60.0, 180.0] {
			let open = under(angle, false, false);
			assert!(open > 100.0, "Angle {angle}: the floor under an invisible carrier is lit ({open})");
			for (opaque, plate) in [(true, false), (false, true)] {
				let shut = under(angle, opaque, plate);
				assert!((shut - open).abs() < 2.0, "Angle {angle}, opaque carrier {opaque}, plate behind the face {plate}: {shut} against {open}");
			}
		}
		// a surface turned away from the face: the far side of a board 1 stud thick 1.4 studs before an
		// 8-stud face of Angle 0 (Back) takes its size term, all of it shadowed by the board (the client:
		// none of it; r-object's lifted lookup crossed the board and kept all of it)
		let back = |shadows: bool| {
			let lamp = Lamp { at: Vec3::new(0.0, 20.0, -0.5), size: Vec3::new(8.0, 8.0, 1.0), opaque: false, face: 2, angle: 0.0, range: 30.0, shadows };
			level(&renderer, &scene(&lamp, &[(Vec3::new(0.0, 20.0, 1.9), Vec3::new(4.0, 4.0, 1.0))], false), [3.0, 22.0, 32.4], [0.0, 20.0, 2.4])
		};
		let (lit, shadowed) = (back(false), back(true));
		assert!(lit > 50.0 && shadowed < 0.1 * lit, "the board's far side: {shadowed} with Shadows, {lit} without");
		// a wide face lets light through what is thin along its shadow's depth (lights.wgsl
		// `POINT_SHADOW_FLOOR`): the far side of a board 0.5 studs thick 10 studs before a 40-stud face
		// of Angle 0 keeps most of the light, one 6 studs thick none (the client: 0.25-21 stud boards before
		// faces of 8-214 studs)
		let wide = |thickness: f32, shadows: bool| {
			let lamp = Lamp { at: Vec3::new(0.0, 20.0, -0.5), size: Vec3::new(40.0, 40.0, 1.0), opaque: false, face: 2, angle: 0.0, range: 100.0, shadows };
			let far = 10.0 + thickness;
			level(&renderer, &scene(&lamp, &[(Vec3::new(0.0, 20.0, 10.0 + thickness * 0.5), Vec3::new(12.0, 12.0, thickness))], false), [3.0, 22.0, far + 30.0], [0.0, 20.0, far])
		};
		let (lit, thin, thick) = (wide(0.5, false), wide(0.5, true), wide(6.0, true));
		assert!(lit > 50.0 && thin > 0.85 * lit && thin < lit && thick < 0.05 * lit, "a wide face's board, 0.5 and 6 studs thick: {thin} and {thick} with Shadows, {lit} without");
		// the variance near what casts (lights.wgsl `point_light_shadow`; the client, 0.748): an 8-stud face
		// of Angle 0 lights the side of a board 1.28 studs thick 2 studs before it whole (r-object's filter had
		// dimmed it to 0.6 at its far edge), and a 25-stud face the side of a 7.5-stud block 6.25 studs before
		// it from the edge facing the light only: 0.3 studs from that edge most of the light, 6 studs in none
		let side = |face: f32, block: f32, out: f32, along: f32, shadows: bool| {
			let lamp = Lamp { at: Vec3::new(0.0, 20.0, -0.5), size: Vec3::new(face, face, 1.0), opaque: false, face: 2, angle: 0.0, range: 60.0, shadows };
			let width = 0.3 * face;
			let at = Vec3::new(0.0, 20.0, out + block * 0.5);
			let seen = [width * 0.5, 20.0, out + along];
			level(&renderer, &scene(&lamp, &[(at, Vec3::new(width, width, block))], false), [seen[0] + 8.0, 20.0, seen[2]], seen)
		};
		let (lit, thin) = (side(8.0, 1.28, 2.0, 0.9, false), side(8.0, 1.28, 2.0, 0.9, true));
		assert!(lit > 50.0 && thin > 0.97 * lit, "a thin board's side by its far edge: {thin} with Shadows, {lit} without");
		let (lit, front, deep) = (side(25.0, 7.5, 6.25, 0.3, false), side(25.0, 7.5, 6.25, 0.3, true), side(25.0, 7.5, 6.25, 6.0, true));
		assert!(lit > 50.0 && front > 0.7 * lit && deep < 0.05 * lit, "a block's side 0.3 and 6 studs from its front edge: {front} and {deep} with Shadows, {lit} without");
		// the floor behind a board 1 stud thick on it, 6.25 studs before a 25-stud face of Angle 0 crossing
		// the floor, lies in its shadow (the client: black; r-object's lookup, pushed towards the light by the
		// floor's slope, rose over the board and lit it)
		let behind = |shadows: bool| {
			let lamp = Lamp { at: Vec3::new(0.0, 3.75, -0.5), size: Vec3::new(25.0, 25.0, 1.0), opaque: false, face: 2, angle: 0.0, range: 60.0, shadows };
			level(&renderer, &scene(&lamp, &[(Vec3::new(0.0, 3.75, 6.75), Vec3::new(7.5, 7.5, 1.0))], true), [0.0, 30.0, 10.5], [0.0, 0.0, 10.0])
		};
		let (lit, shadowed) = (behind(false), behind(true));
		assert!(lit > 50.0 && shadowed < 0.05 * lit, "the floor behind a board: {shadowed} with Shadows, {lit} without");
		// six faces (Angle 180) read a board's far side as one aimed face (Angle 90) does, as in the client
		// (23 of 255 either way behind a board 1 stud thick 25 studs before a 100-stud face): their near
		// plane at 0.05 studs had left its depth 0.007 studs coarse, 31 and flickering by 2 for the aimed 28
		let far_side = |angle: f32| {
			let lamp = Lamp { at: Vec3::new(0.0, 20.0, -0.5), size: Vec3::new(100.0, 100.0, 1.0), opaque: false, face: 2, angle, range: 100.0, shadows: true };
			level(&renderer, &scene(&lamp, &[(Vec3::new(0.0, 20.0, 25.5), Vec3::new(30.0, 30.0, 1.0))], false), [0.0, 20.0, 60.0], [0.0, 20.0, 26.0])
		};
		let (aimed, six) = (far_side(90.0), far_side(180.0));
		assert!(aimed > 5.0 && (six - aimed).abs() < 0.03 * aimed + 0.3, "a board's far side, Angle 90 and 180: {aimed} and {six}");
		// a 2-stud face of Angle 180 along a floor (Front) with its centre 0.5 studs up, so that its
		// shadow's point lies 1 stud behind it at that height: 13 studs out the floor keeps 0.93 of the
		// unshadowed light in Studio (light-graze-kinds), as the grazing rule from that point gives at a
		// quarter of a PointLight's u; r-object had darkened nothing
		let graze = |shadows: bool| {
			let lamp = Lamp { at: Vec3::new(0.0, 0.5, 0.0), size: Vec3::new(2.0, 2.0, 0.2), opaque: false, face: 5, angle: 180.0, range: 16.0, shadows };
			level(&renderer, &scene(&lamp, &[], true), [0.0, 20.0, -13.05], [0.0, 0.0, -13.0])
		};
		let (lit, shadowed) = (graze(false), graze(true));
		assert!(lit > 30.0 && shadowed < 0.985 * lit && shadowed > 0.9 * lit, "the grazed floor 13 studs out: {shadowed} with Shadows, {lit} without");
	}
