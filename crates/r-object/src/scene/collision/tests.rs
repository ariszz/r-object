	use super::*;


	fn part(geometry: Geometry, collision: PartCollision) -> Part {
		let mut model = crate::scene::build::ModelBuilder::new("Model");
		model.part(&crate::scene::build::PartSpec { class: "Part", name: "P".into(), size: Vec3::splat(2.0), ..Default::default() });
		let mut part = Part::clone(&crate::scene::extract::extract(&model.into_document()).parts[0]);
		part.geometry = geometry;
		part.collision = Some(Arc::new(collision));
		part
	}


	#[test]
	fn special_meshes_collide_as_their_part() {
		let special = part(
			Geometry::Special { mesh_type: 5, mesh: Some("rbxassetid://1".into()), scale: Vec3::ONE, offset: Vec3::ZERO },
			PartCollision { data: None, shape: Some(Geometry::Cylinder), can_collide: true, can_query: true, can_touch: true, box_fidelity: false, told_solid: false },
		);
		let (view, _) = view(&Scene { parts: vec![Arc::new(special)], ..Default::default() }, Filter::Collide);
		assert!(matches!(view.parts[0].geometry, Geometry::Cylinder));
	}
