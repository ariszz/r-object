	use glam::{Affine3A, Vec3};
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{CFrame, Color3, Matrix3, Vector3};

	use crate::scene::Geometry;
	use crate::scene::build::{ModelBuilder, PartSpec};

	fn cframe(x: f32, y: f32, z: f32) -> CFrame {
		CFrame::new(Vector3::new(x, y, z), Matrix3::identity())
	}

	/// What `adornment` draws about `adornee`
	fn pieces_of(adornee: PartSpec, adornment: InstanceBuilder) -> Vec<std::sync::Arc<crate::scene::Part>> {
		let mut model = ModelBuilder::new("Adorned");
		let target = model.part(&adornee);
		let adornment = model.child(model.model, adornment);
		model.set(adornment, "Adornee", target);
		let scene = crate::scene::extract::extract(&model.into_document());
		scene.parts.iter().filter(|part| super::is_piece(part)).cloned().collect()
	}

	#[test]
	fn an_unlit_sphere_handle_projects_eighteen_sides_about_its_z_axis() {
		let part = &pieces_of(PartSpec::default(), InstanceBuilder::new("SphereHandleAdornment").with_property("Radius", 2.0f32))[0];
		let Geometry::Collision { mesh, .. } = &part.geometry else { panic!("missing sphere handle mesh") };
		// adorn-sphere-front, 720 pixels high at 30 degrees, 12 studs away. Check the corners and the flats.
		let focal = 360.0 / 15.0f32.to_radians().tan();
		for step in 0..36 {
			let (y, x) = (step as f32 * 10.0).to_radians().sin_cos();
			let reach = mesh.positions.iter().map(|&point| {
				let p = Vec3::from(point) * part.size;
				(x * p.x + y * p.y) * focal / (12.0 - p.z)
			}).fold(0.0f32, f32::max);
			let expected = if step % 2 == 0 { 230.81 } else { 227.30 };
			assert!((reach - expected).abs() < 0.05, "step {step}: {reach}");
		}
	}

	#[test]
	fn an_unlit_sphere_handle_is_closed_and_faces_outwards() {
		let Geometry::Collision { mesh, .. } = &*super::SPHERE_HANDLE else { panic!("missing sphere handle mesh") };
		// Each flat face has its own vertices. Match edges by position across faces, including both poles and the seam.
		let mut edges = std::collections::HashSet::new();
		assert_eq!(mesh.indices.len(), 18 * (2 + 7 * 2) * 3);
		for triangle in mesh.indices.as_chunks::<3>().0 {
			let [a, b, c] = triangle.map(|i| Vec3::from(mesh.positions[i as usize]));
			assert!((b - a).cross(c - a).dot(a) > 0.0, "inward or empty triangle {triangle:?}");
			let [a, b, c] = [a, b, c].map(|p| p.to_array().map(f32::to_bits));
			for edge in [(a, b), (b, c), (c, a)] {
				assert!(edges.insert(edge), "duplicate edge at {triangle:?}");
			}
		}
		assert!(edges.iter().all(|&(a, b)| edges.contains(&(b, a))), "open sphere handle");
	}

	#[test]
	fn only_unlit_sphere_handles_share_the_faceted_mesh() {
		use rbx_dom_weak::types::Enum;

		let Geometry::Collision { mesh: shared, key: shared_key, .. } = &*super::SPHERE_HANDLE else { panic!("missing sphere handle mesh") };
		// Default with and without the legacy override, Shaded, XRay, XRayShaded and AlwaysOnTop.
		for (shading, on_top, layer) in [(0, false, None), (0, true, Some(3)), (1, false, None), (2, false, Some(-1)), (3, false, Some(-1)), (4, false, Some(3))] {
			let part = &pieces_of(PartSpec::default(), InstanceBuilder::new("SphereHandleAdornment")
				.with_property("Radius", if on_top { 2.0f32 } else { 1.0 })
				.with_property("AlwaysOnTop", on_top)
				.with_property("ZIndex", 3i32)
				.with_property("Shading", Enum::from_u32(shading)))[0];
			let lit = matches!(shading, 1 | 3);
			let adorned = part.adorned.unwrap();
			assert_eq!((adorned.lit, adorned.on_top), (lit, layer), "Shading {shading}, AlwaysOnTop {on_top}");
			if lit {
				assert!(matches!(part.geometry, Geometry::Ball), "Shading {shading}");
			} else {
				let Geometry::Collision { mesh, key, .. } = &part.geometry else { panic!("missing mesh for Shading {shading}") };
				assert!(std::sync::Arc::ptr_eq(mesh, shared) && key == shared_key, "Shading {shading}");
			}
		}
	}

	#[test]
	fn a_rotated_sphere_handle_covers_the_recorded_rim() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::cframe;
		use glam::Vec2;

		let shift = Affine3A::from_translation(Vec3::Y * 1.5);
		let adornee = PartSpec { size: Vec3::splat(2.0), cframe: shift * Affine3A::from_rotation_y(25f32.to_radians()), ..Default::default() };
		let offset = shift * Affine3A::from_rotation_y(45f32.to_radians()) * Affine3A::from_rotation_z(30f32.to_radians());
		let part = &pieces_of(adornee, InstanceBuilder::new("SphereHandleAdornment").with_property("Radius", 1.5f32).with_property("CFrame", cframe(offset)))[0];
		let Geometry::Collision { mesh, .. } = &part.geometry else { panic!("missing sphere handle mesh") };
		let camera = CameraSpec::LookAt { eye: [5.0, 4.0, 7.0], target: [0.0, 1.5, 0.0], fov: 50.0 }.place(None, 640, 360);
		let projection = camera.view_projection(640.0 / 360.0);
		let screen: Vec<_> = mesh.positions.iter().map(|&point| {
			let p = projection.project_point3(part.cframe.transform_point3(Vec3::from(point) * part.size));
			Vec2::new(320.0 * (1.0 + p.x), 180.0 * (1.0 - p.y))
		}).collect();
		// Screen Y increases downwards, so front faces wind clockwise.
		let covered = |p: Vec2| mesh.indices.as_chunks::<3>().0.iter().any(|triangle| {
			let [a, b, c] = triangle.map(|i| screen[i as usize] - p);
			a.perp_dot(b) <= 0.0 && b.perp_dot(c) <= 0.0 && c.perp_dot(a) <= 0.0
		});
		// SphereHandleAdornment-offset-rotated, both automation takes of Studio 0.751.0.7511587. Above the cube the first pixel is
		// solid (31, 223, 158), the second mixed with sky (91, 212, 185). Check the four sample locations.
		let hits = |x, y| [(3.0, 1.0), (7.0, 3.0), (1.0, 5.0), (5.0, 7.0)].iter()
			.filter(|&&(dx, dy)| covered(Vec2::new(x, y) + Vec2::new(dx, dy) / 8.0)).count();
		assert_eq!(hits(328.0, 43.0), 4);
		assert!((1..4).contains(&hits(353.0, 51.0)));
	}

	#[test]
	fn a_three_quarter_cylinder_handle_keeps_the_spacing_of_both_rims() {
		let part = &pieces_of(PartSpec::default(), InstanceBuilder::new("CylinderHandleAdornment")
			.with_property("Radius", 1.5f32)
			.with_property("Height", 2.0f32)
			.with_property("InnerRadius", 0.8f32)
			.with_property("Angle", 270.0f32))[0];
		let Geometry::Collision { mesh, .. } = &part.geometry else { panic!("missing cylinder mesh") };
		// adorn-cyl-angle: both rims have 18 chords, each spanning 15 degrees.
		for radius in [0.8f32, 1.5] {
			let mut corners = [false; 19];
			for &[x, y, z] in &mesh.positions {
				if z == 0.5 && (x.hypot(y) * part.size.x - radius).abs() < 1e-5 {
					let step = y.atan2(x).to_degrees().rem_euclid(360.0) / 15.0;
					assert!((step - step.round()).abs() < 1e-5, "unexpected rim vertex at {x}, {y}");
					corners[step.round() as usize] = true;
				}
			}
			assert!(corners.iter().all(|&present| present), "rim of radius {radius}: {corners:?}");
		}
	}

	/// Each class's pieces as a client draws them about a 2-stud cube at (0, 1.5, 0): a SelectionBox's twelve edges
	/// 2 x LineThickness square, those along X reaching past the corners and the others stopping against them, and its faces at
	/// SurfaceTransparency; a SelectionSphere's
	/// outline, 1 stud wide; the handles in their CFrame (a cylinder along Z, a cone's base at its origin and its point along -Z, a line
	/// along -Z), AlwaysOnTop ones and the sphere [`super::BRIGHT`] times as bright; nothing invisible or unadorned.
	#[test]
	fn adornments_draw_their_pieces_about_the_adornee() {
		let mut model = ModelBuilder::new("Adorned");
		let root = model.model;
		let target = model.part(&PartSpec { name: "T".into(), size: Vec3::splat(2.0), cframe: Affine3A::from_translation(Vec3::new(0.0, 1.5, 0.0)), ..Default::default() });
		let adorn = |model: &mut ModelBuilder, builder: InstanceBuilder| {
			let instance = model.child(root, builder);
			model.set(instance, "Adornee", target);
			instance
		};
		adorn(&mut model, InstanceBuilder::new("SelectionBox").with_name("Box").with_property("LineThickness", 0.3f32).with_property("SurfaceTransparency", 0.5f32).with_property("Color3", Color3::new(0.1, 0.6, 1.0)));
		adorn(&mut model, InstanceBuilder::new("SelectionSphere").with_name("Sphere").with_property("Color3", Color3::new(0.0, 1.0, 0.0)));
		adorn(&mut model, InstanceBuilder::new("BoxHandleAdornment").with_name("Handle").with_property("Size", Vector3::new(3.0, 1.0, 1.0)).with_property("CFrame", cframe(0.0, 1.0, 0.0)).with_property("AlwaysOnTop", true).with_property("Color3", Color3::new(0.5, 0.5, 0.5)));
		adorn(&mut model, InstanceBuilder::new("CylinderHandleAdornment").with_name("Cylinder").with_property("Radius", 1.0f32).with_property("Height", 4.0f32));
		adorn(&mut model, InstanceBuilder::new("ConeHandleAdornment").with_name("Cone").with_property("Radius", 1.0f32).with_property("Height", 2.0f32));
		adorn(&mut model, InstanceBuilder::new("LineHandleAdornment").with_name("Line").with_property("Length", 4.0f32).with_property("Thickness", 10.0f32));
		adorn(&mut model, InstanceBuilder::new("BoxHandleAdornment").with_name("Hidden").with_property("Visible", false));
		model.child(root, InstanceBuilder::new("BoxHandleAdornment").with_name("Unadorned"));
		let scene = crate::scene::extract::extract(&model.into_document());
		let pieces = |name: &str| scene.parts.iter().filter(|part| part.path.ends_with(name) && super::is_piece(part)).cloned().collect::<Vec<_>>();
		let at = |part: &crate::scene::Part| Vec3::from(part.cframe.translation);

		let selection = pieces("Box");
		assert_eq!(selection.len(), 13, "twelve edges and the faces");
		let faces = selection.iter().find(|part| part.transparency == 0.5).expect("the faces");
		assert!((faces.size - Vec3::splat(2.01)).abs().max_element() < 1e-5);
		let edges: Vec<_> = selection.iter().filter(|part| part.transparency == 0.0).collect();
		assert_eq!(edges.len(), 12);
		assert!(edges.iter().all(|edge| {
			let along = (0..3).find(|&axis| (at(edge) - Vec3::new(0.0, 1.5, 0.0))[axis].abs() < 1e-5).expect("on an edge");
			let mut size = Vec3::splat(0.6);
			size[along] = if along == 0 { 2.6 } else { 1.4 };
			(edge.size - size).abs().max_element() < 1e-5
		}));
		assert!(edges.iter().all(|edge| {
			let mut off = (at(edge) - Vec3::new(0.0, 1.5, 0.0)).abs().to_array();
			off.sort_by(f32::total_cmp);
			off[0].abs() < 1e-5 && (off[1] - 1.0).abs() < 1e-5 && (off[2] - 1.0).abs() < 1e-5
		}), "on the cube's edges");

		let sphere = pieces("Sphere");
		assert!(sphere.len() == 1 && sphere[0].adorned.is_some_and(|adorned| adorned.outline.is_some()), "an outline, its surface unseen");
		assert!((sphere[0].size - Vec3::splat(2.4)).abs().max_element() < 1e-5 && (sphere[0].color.y - super::BRIGHT).abs() < 1e-5);
		// (its radius 1.2: the surface shows from the rim 1 stud in, a hole of 0.2 left in the middle)
		let hole = sphere[0].adorned.and_then(|adorned| adorned.outline).unwrap();
		assert!((hole - 0.2f32 / 1.2).abs() < 1e-6, "the outline's hole: {hole}");
		assert!(sphere[0].geometry == *super::SPHERE_HANDLE, "the sphere handle's mesh round it");

		// its surface is a ball of the adornee's half side, and the outline of a ball up to 1 stud in radius has no hole
		let spheres = pieces_of(PartSpec { size: Vec3::new(1.5, 4.0, 2.0), ..Default::default() }, InstanceBuilder::new("SelectionSphere").with_property("SurfaceTransparency", 0.5f32));
		let (surface, outline): (Vec<_>, Vec<_>) = spheres.iter().partition(|part| part.adorned.is_some_and(|adorned| adorned.outline.is_none()));
		assert!(surface.iter().chain(&outline).all(|part| part.geometry == *super::SPHERE_HANDLE));
		assert!(surface.len() == 1 && outline.len() == 1 && (surface[0].size - Vec3::splat(1.5)).abs().max_element() < 1e-5 && (outline[0].size - Vec3::splat(1.9)).abs().max_element() < 1e-5);
		assert_eq!(outline[0].adorned.and_then(|adorned| adorned.outline), Some(0.0), "the disc is whole");

		// a SurfaceSelection's Transparency does nothing
		for transparency in [0.0f32, 0.5, 1.0] {
			let bars = pieces_of(PartSpec::default(), InstanceBuilder::new("SurfaceSelection").with_property("Transparency", transparency));
			assert!(bars.len() == 4 && bars.iter().all(|bar| bar.transparency == 0.0), "Transparency {transparency}");
		}

		let handle = &pieces("Handle")[0];
		assert!((at(handle) - Vec3::new(0.0, 2.5, 0.0)).length() < 1e-5 && handle.size == Vec3::new(3.0, 1.0, 1.0));
		assert!((handle.color.x - 0.5 * super::BRIGHT).abs() < 1e-5, "AlwaysOnTop draws brighter: {:?}", handle.color);
		let cylinder = &pieces("Cylinder")[0];
		assert!(cylinder.cframe.transform_vector3(Vec3::Z).distance(Vec3::Z) < 1e-5, "along Z");
		assert_eq!(cylinder.size, Vec3::new(2.0, 2.0, 4.0));
		let cone = &pieces("Cone")[0];
		assert_eq!(cone.size, Vec3::splat(2.0));
		for part in [cylinder, cone] {
			let Geometry::Collision { mesh, .. } = &part.geometry else { panic!("missing handle mesh") };
			assert!(mesh.positions.contains(&[0.0, 0.0, -0.5]), "the cylinder's far cap centre or the cone's tip");
			// Viewed along Z, the rim reaches its radius at each corner and falls back between them.
			for step in 0..48 {
				let angle = (step as f32 * 7.5).to_radians();
				let extent = mesh.positions.iter().filter(|p| p[2] == 0.5).map(|p| p[0] * angle.cos() + p[1] * angle.sin()).fold(f32::MIN, f32::max);
				let expected = if step % 2 == 0 { 0.5 } else { 0.5 * 7.5f32.to_radians().cos() };
				assert!((extent - expected).abs() < 1e-5, "{} at {angle}: {extent}", part.class);
			}
		}
		assert!((at(cone) - Vec3::new(0.0, 1.5, -1.0)).length() < 1e-5, "its middle halfway to its point: {:?}", at(cone));
		let line = &pieces("Line")[0];
		let Geometry::Collision { mesh, .. } = &line.geometry else { panic!("missing line tube") };
		assert_eq!(mesh.indices.len(), 24 * 6);
		for face in mesh.indices.chunks_exact(3) {
			let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(mesh.positions[face[i] as usize]));
			let normal = (b - a).cross(c - a);
			assert!(normal.dot(a) > 0.0 && normal.z.abs() < 1e-6, "only outward sides, no caps");
		}
		assert!((at(line) - Vec3::new(0.0, 1.5, -2.0)).length() < 1e-5 && (line.size.z - 4.0).abs() < 1e-5 && line.adorned.is_some_and(|adorned| adorned.pixels == 10.0));
		assert!(pieces("Hidden").is_empty() && pieces("Unadorned").is_empty());
		assert!(scene.parts.iter().chain(&spheres).filter(|part| super::is_piece(part)).all(|part| !part.cast_shadow));
	}
