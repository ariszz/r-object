	use glam::{Affine3A, Vec3};
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{BrickColor, Variant};

	use super::{rope, spring};
	use crate::scene::Geometry;
	use crate::scene::build::{ModelBuilder, PartSpec, cframe};

	fn close(a: Vec3, b: Vec3) -> bool {
		(a - b).length() < 2e-3
	}

	/// Over a gentle bend two rods' end faces meet at the bend's outside (a thick rope showed the wall through
	/// a hairline wedge there when they ended flush at the bend)
	#[test]
	fn a_tube_has_no_gap_outside_a_gentle_bend() {
		let turn = 0.08f32;
		let points = [Vec3::new(-1.0, 0.0, 0.0), Vec3::ZERO, Vec3::new(turn.cos(), -turn.sin(), 0.0)];
		let path = String::new();
		let mut pieces = super::Pieces { path: &path, class: "RopeConstraint", color: Vec3::ONE, parts: Vec::new() };
		pieces.tube(&points, 0.3);
		assert_eq!(pieces.parts.len(), 2, "no ball at a turn under BEND_BALL");
		// the outer edge (+Y, the bend turns down) of the first rod's far face and of the second's near face
		let edge = |part: &crate::scene::Part, end: f32| part.cframe.transform_point3(Vec3::new(end * 0.5 * part.size.x, 0.5 * part.size.y, 0.0));
		let (first, second) = (&pieces.parts[0], &pieces.parts[1]);
		let (a, b) = (edge(first, 1.0), edge(second, -1.0));
		assert!((a - b).length() < 1e-5, "{a} {b}");
		// and the inner edge of each longer end stays inside the other rod
		let inner = first.cframe.transform_point3(Vec3::new(0.5 * first.size.x, -0.5 * first.size.y, 0.0));
		let axis = Vec3::new(turn.cos(), -turn.sin(), 0.0);
		assert!(inner.cross(axis).length() < 0.15, "{inner}");
	}

	/// constraint-visuals ms-rope: 3 apart, Length 5: sags 1.811 at its middle (the catenary's 1.813)
	#[test]
	fn ropes_hang_as_catenaries() {
		let points = rope(Vec3::new(-1.5, 0.0, 0.0), Vec3::new(1.5, 0.0, 0.0), 5.0);
		assert!(close(points[0], Vec3::new(-1.5, 0.0, 0.0)) && close(*points.last().unwrap(), Vec3::new(1.5, 0.0, 0.0)));
		let lowest = points.iter().map(|p| p.y).fold(f32::MAX, f32::min);
		assert!((lowest + 1.813).abs() < 0.01, "{lowest}");
		let length: f32 = points.windows(2).map(|pair| (pair[1] - pair[0]).length()).sum();
		assert!((length - 5.0).abs() < 0.01, "{length}");
		// ms-rope-rise: the far end 1.5 higher, lowest 1.04 below the near one, nearer it
		let points = rope(Vec3::new(-1.5, 0.0, 0.0), Vec3::new(1.5, 1.5, 0.0), 5.0);
		assert!(close(*points.last().unwrap(), Vec3::new(1.5, 1.5, 0.0)));
		let low = points.iter().copied().min_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
		assert!((low.y + 1.048).abs() < 0.02 && low.x < 0.0, "{low}");
		// no longer than the distance (ms-rope-taut, ms-rope-short): straight
		assert_eq!(rope(Vec3::ZERO, Vec3::X * 3.0, 3.0), [Vec3::ZERO, Vec3::X * 3.0]);
		assert_eq!(rope(Vec3::ZERO, Vec3::X * 3.0, 2.0), [Vec3::ZERO, Vec3::X * 3.0]);
		// straight up and down: folded below the lower end
		assert_eq!(rope(Vec3::ZERO, Vec3::Y * 2.0, 4.0), [Vec3::ZERO, Vec3::new(0.0, -1.0, 0.0), Vec3::Y * 2.0]);
	}

	/// ms-spring, ms-spring-turned, ms-spring-a0up: the coil starts on attachment 0's up side (its X axis when up
	/// lies along the spring) and turns toward up × along
	#[test]
	fn springs_coil_from_attachment_zero() {
		let coil = spring(Affine3A::from_translation(Vec3::new(-1.5, 0.0, 0.0)), Vec3::new(1.5, 0.0, 0.0), 0.4, 3.0);
		assert!(close(coil[0], Vec3::new(-1.5, 0.4, 0.0)));
		assert!(close(*coil.last().unwrap(), Vec3::new(1.5, 0.4, 0.0)));
		// a quarter turn in: toward -Z
		assert!(close(coil[coil.len() / 12], Vec3::new(-1.25, 0.0, -0.4)), "{}", coil[coil.len() / 12]);
		let turned = Affine3A::from_rotation_translation(glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2), Vec3::new(-1.5, 0.0, 0.0));
		assert!(close(spring(turned, Vec3::new(1.5, 0.0, 0.0), 1.0, 2.5)[0], Vec3::new(-1.5, 0.0, 1.0)));
		let up = Affine3A::from_rotation_translation(glam::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2), Vec3::new(-1.5, 0.0, 0.0));
		assert!(close(spring(up, Vec3::new(1.5, 0.0, 0.0), 0.8, 2.0)[0], Vec3::new(-1.5, 0.8, 0.0)));
	}

	fn scene_of(class: &str, properties: &[(&str, Variant)], a1_turn: Affine3A) -> crate::scene::Scene {
		let mut model = ModelBuilder::new("Rig");
		let a = model.part(&PartSpec { name: "A".into(), cframe: Affine3A::from_translation(Vec3::new(-2.0, 0.0, 0.0)), size: Vec3::ONE, ..Default::default() });
		let b = model.part(&PartSpec { name: "B".into(), cframe: Affine3A::from_translation(Vec3::new(2.0, 0.0, 0.0)), size: Vec3::ONE, ..Default::default() });
		let at = |x: f32, turn: Affine3A| cframe(Affine3A::from_translation(Vec3::new(x, 0.0, 0.0)) * turn);
		let a0 = model.child(a, InstanceBuilder::new("Attachment").with_name("A0").with_property("CFrame", at(0.5, Affine3A::IDENTITY)));
		let a1 = model.child(b, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", at(-0.5, a1_turn)));
		let mut constraint = InstanceBuilder::new(class).with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1));
		for (name, value) in properties {
			constraint = constraint.with_property(*name, value.clone());
		}
		model.child(a, constraint);
		crate::scene::extract::extract(&model.into_document())
	}

	fn pieces(scene: &crate::scene::Scene) -> Vec<&crate::scene::Part> {
		scene.parts.iter().map(|part| part.as_ref()).filter(|part| part.referent.is_none()).collect()
	}

	#[test]
	fn hinges_draw_a_cylinder_on_each_attachment() {
		let visible = ("Visible", Variant::Bool(true));
		let scene = scene_of("HingeConstraint", &[visible.clone(), ("Radius", Variant::Float32(0.5))], Affine3A::IDENTITY);
		let drawn = pieces(&scene);
		assert_eq!(drawn.len(), 2);
		assert_eq!((&drawn[0].geometry, drawn[0].size, Vec3::from(drawn[0].cframe.translation)), (&Geometry::Cylinder, Vec3::new(2.0, 1.0, 1.0), Vec3::new(-1.5, 0.0, 0.0)));
		assert!(close(drawn[1].size, Vec3::new(1.6, 0.8, 0.8)) && close(drawn[1].cframe.translation.into(), Vec3::new(1.5, 0.0, 0.0)));
		// New Yeller, no shadow
		assert!(close(drawn[0].color, Vec3::new(1.0, 1.0, 0.0)) && !drawn[0].cast_shadow);
		// not Visible, disabled, or without an attachment: nothing
		assert!(pieces(&scene_of("HingeConstraint", &[], Affine3A::IDENTITY)).is_empty());
		assert!(pieces(&scene_of("HingeConstraint", &[visible.clone(), ("Enabled", Variant::Bool(false))], Affine3A::IDENTITY)).is_empty());
		assert!(pieces(&scene_of("HingeConstraint", &[visible.clone(), ("Attachment1", Variant::Ref(rbx_dom_weak::types::Ref::none()))], Affine3A::IDENTITY)).is_empty());
		// classes a client draws nothing of
		for class in ["UniversalConstraint", "TorsionSpringConstraint", "PlaneConstraint", "AlignPosition"] {
			assert!(pieces(&scene_of(class, std::slice::from_ref(&visible), Affine3A::IDENTITY)).is_empty(), "{class}");
		}
	}

	#[test]
	fn ropes_rods_and_springs_draw_tubes_in_their_colour() {
		let visible = ("Visible", Variant::Bool(true));
		let red = ("Color", Variant::BrickColor(BrickColor::ReallyRed));
		let rod = scene_of("RodConstraint", &[visible.clone(), red.clone(), ("Thickness", Variant::Float32(0.3))], Affine3A::IDENTITY);
		let drawn = pieces(&rod);
		assert_eq!(drawn.len(), 1);
		assert!(close(drawn[0].size, Vec3::new(3.0, 0.3, 0.3)) && close(drawn[0].color, Vec3::new(1.0, 0.0, 0.0)));
		let rope = scene_of("RopeConstraint", &[visible.clone(), ("Length", Variant::Float32(5.0))], Affine3A::IDENTITY);
		let drawn = pieces(&rope);
		assert!(drawn.len() >= 40 && drawn.iter().all(|part| part.size.y == 0.1 && !part.cast_shadow));
		// Earth orange
		assert!(close(drawn[0].color, Vec3::new(98.0, 71.0, 50.0) / 255.0));
		let coil = scene_of("SpringConstraint", std::slice::from_ref(&visible), Affine3A::IDENTITY);
		assert!(pieces(&coil).len() > 72);
		// the cylindrical's rod runs along attachment 0's X axis as far as attachment 1 lies along it
		let cylindrical = scene_of("CylindricalConstraint", std::slice::from_ref(&visible), Affine3A::IDENTITY);
		assert!(close(pieces(&cylindrical)[0].size, Vec3::new(3.0, 0.15, 0.15)));
	}
