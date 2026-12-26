	use glam::{Affine3A, Vec3};
	use rbx_dom_weak::types::Vector3;

	use crate::render::docs_meshes_tests::{GREEN, RED, hue, mesh_file, mesh_part, square, union, union_data, with};
	use crate::render::docs_parts_tests::{FRONT, Shot, view};
	use crate::render::documented_tests::{Studio, daylight, lit};
	use crate::render::{CameraSpec, ViewRequest};
	use crate::scene::build::cframe;
	use super::Lod;

	#[test]
	fn lower_level_clip_bounds_hold_transformed_vertices_across_the_near_and_side_planes() {
		use crate::render::culling::{Bounds, Frustum};

		let mut wide = square(GREEN);
		for corner in &mut wide.corners {
			corner.x *= 2.0;
		}
		let levels = [vec![square(RED)], vec![wide]];
		let camera = CameraSpec::CFrame {
			components: [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 90.0, near: Some(0.1),
		}.place(None, 96, 96);
		let vp = camera.view_projection(1.0);
		let frustum = Frustum::new(vp);
		for decoded in [r_object_mesh::decode_mesh(&mesh_file(&levels, false)).unwrap(), r_object_mesh::decode_union(union_data(&levels).as_ref()).unwrap()] {
			let mesh = crate::render::geometry::from_mesh(&decoded);
			assert_eq!(mesh.bounds.1.x, 2.0);
			assert_eq!(mesh.lods, [0..6, 6..12]);
			let envelope = mesh.lod_bounds().unwrap();
			for sign in [-1.0, 1.0] {
				for turn in [0.0, 0.2, 1.6, 3.2, 4.8] {
					let rotation = Affine3A::from_rotation_z(turn);
					let side = Affine3A::from_translation(Vec3::new(1.3, 0.0, -1.0));
					let near = Affine3A::from_translation(Vec3::new(0.025, 0.0, -0.07)) * Affine3A::from_rotation_y(std::f32::consts::FRAC_PI_2);
					for (pose, scale) in [(side, 0.1), (near, 0.01)] {
						let world = rotation * pose * Affine3A::from_scale(Vec3::new(sign * scale, 0.005, 0.5));
						let bounds = Bounds::new(envelope, world);
						let mut visible = false;
						for &index in &mesh.indices {
							let point = world.transform_point3(Vec3::from(mesh.vertices[index as usize].position));
							assert!(bounds.contains(point));
							let p = vp * point.extend(1.0);
							visible |= p.z > 0.0 && p.z < p.w && p.x.abs().max(p.y.abs()) < p.w;
						}
						assert!(visible && frustum.intersects(bounds));
						assert!(!frustum.intersects(Bounds::new(mesh.bounds, world)));
					}
				}
			}
		}
	}

	/// The coarser face stretches into the view while the fine one lies completely outside.
	/// The same part placement must work for both the mesh file and the solid model.
	#[test]
	fn a_lower_level_can_reach_into_the_view_past_the_finest_level() {
		let studio = Studio::without_an_install("lod-side");
		let mut wide = square(GREEN);
		for corner in &mut wide.corners {
			corner.x *= 2.0;
		}
		// Offset the solid model in mesh space. Its centering translation must be included exactly once.
		let levels = [vec![square(RED)], vec![wide.clone()]];
		let mut offset = levels.clone();
		for face in offset.iter_mut().flatten() {
			for corner in &mut face.corners {
				corner.x += 8.0;
			}
		}
		let file = studio.file("wide.mesh", &mesh_file(&levels, false));
		let size = Vec3::new(4.0, 4.0, 0.2);
		let turn = Affine3A::from_translation(Vec3::X * 280.0) * Affine3A::from_rotation_z(0.2);
		let request = ViewRequest {
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -300.0], target: [0.0; 3], fov: 70.0 },
			lod: Some(Lod { quality: 21, cull: false }),
			..view(FRONT, 0.0)
		};
		let world = turn * Affine3A::from_scale(Vec3::new(25.0, 10.0, 1.0));
		let clip = request.camera.place(None, 96, 96).view_projection(1.0);
		let project = |point| clip.project_point3(world.transform_point3(point));
		assert!(square(RED).corners.into_iter().all(|v| project(v).x < -1.0));
		assert!(wide.corners.into_iter().any(|v| project(v).abs().max_element() < 1.0));
		for model in [mesh_part(&file), union(&offset, size)] {
			let model = with(with(model, "Size", Vector3::new(100.0, 40.0, 0.2)), "CFrame", cframe(turn));
			let (mut views, _) = studio.renderer.render(&lit(model, daylight), std::slice::from_ref(&request)).unwrap();
			let shown = views.remove(0);
			assert_eq!(shown.lod.unwrap().levels, [0, 1, 0, 0, 0]);
			assert_eq!(hue(Shot(shown.rgba).pixel(3, 52)), 1);
		}
	}

	#[test]
	fn an_unreferenced_vertex_or_an_empty_level_does_not_widen_a_draw() {
		let levels = [vec![square(RED)], vec![], vec![square(GREEN)]];
		let decoded = r_object_mesh::decode_mesh(&mesh_file(&levels, false)).unwrap();
		let mut mesh = crate::render::geometry::from_mesh(&decoded);
		mesh.vertices.push(crate::render::geometry::Vertex { position: [1e6; 3], ..Default::default() });
		assert_eq!(mesh.lod_bounds(), None);
		mesh.vertices[4].position[0] = -9.0;
		let (low, high) = mesh.lod_bounds().unwrap();
		assert_eq!(low.x, -9.0);
		assert_eq!(high, mesh.bounds.1);
		assert_eq!(mesh.bounds.0.x, -2.0);
	}
