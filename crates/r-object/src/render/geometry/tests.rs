	use super::*;

	/// A mesh whose file holds tangents keeps them; zero bytes (head.mesh's) are no tangents, and others are made.
	#[test]
	fn made_tangents_are_not_the_file_s_own() {
		let mut bytes = crate::render::vertex_colour_tests::quad_mesh([255; 4]);
		let vertices = 13 + 12;
		for vertex in 0..4 {
			bytes[vertices + vertex * 40 + 32..vertices + vertex * 40 + 36].copy_from_slice(&[254, 127, 127, 254]);
		}
		let own = from_mesh(&r_object_mesh::decode_mesh(&bytes).expect("a mesh"));
		assert_eq!(own.vertices[0].tangent, [1.0, 0.0, 0.0, 1.0]);
		for vertex in 0..4 {
			bytes[vertices + vertex * 40 + 32..vertices + vertex * 40 + 36].fill(0);
		}
		let made = from_mesh(&r_object_mesh::decode_mesh(&bytes).expect("a mesh"));
		assert!((Vec3::from_slice(&made.vertices[0].tangent[..3]).length() - 1.0).abs() < 1e-4);
	}

	/// Where a ray from `origin` along `direction` first meets the mesh (either side of a triangle), if it does.
	fn first_hit(mesh: &CpuMesh, origin: Vec3, direction: Vec3) -> Option<Vec3> {
		let mut nearest: Option<f32> = None;
		for triangle in mesh.indices.chunks_exact(3) {
			let [a, b, c]: [Vec3; 3] = std::array::from_fn(|corner| Vec3::from(mesh.vertices[triangle[corner] as usize].position));
			let (e1, e2) = (b - a, c - a);
			let p = direction.cross(e2);
			let det = e1.dot(p);
			if det.abs() < 1e-9 {
				continue;
			}
			let s = origin - a;
			let u = s.dot(p) / det;
			let q = s.cross(e1);
			let v = direction.dot(q) / det;
			let t = e2.dot(q) / det;
			if u >= 0.0 && v >= 0.0 && u + v <= 1.0 && t > 0.0 && nearest.is_none_or(|n| t < n) {
				nearest = Some(t);
			}
		}
		nearest.map(|t| origin + direction * t)
	}

	/// A TrussPart's lattice ([`truss`]) stays in its unit box, has no diagonals in a single segment, and lays them as a
	/// client does: AlternatingSupports on all four faces, the near face's falling from top left in the first segment
	/// and rising in the next (seen through the opening, the far face's crosses it); BridgeStyleSupports on the faces
	/// across X only; NoSupports none. A 2 x 8 x 2 truss along Y, rays along -Z and -X in studs.
	#[test]
	fn a_truss_lays_its_diagonals_as_a_client_does() {
		let size = Vec3::new(2.0, 8.0, 2.0);
		let hit = |mesh: &CpuMesh, at: Vec3, direction: Vec3| first_hit(mesh, at / size, direction).map(|point| point * size);
		let along_z = |x: f32, y: f32| (Vec3::new(x, y, 2.0), Vec3::NEG_Z);
		let along_x = |z: f32, y: f32| (Vec3::new(2.0, y, z), Vec3::NEG_X);
		for (style, triangles) in [(0, 4 * (144 + 4 * 12)), (1, 4 * (144 + 2 * 12)), (2, 4 * 144)] {
			let mesh = truss(4, 1, style);
			assert_eq!(mesh.indices.len() / 3, triangles, "style {style}");
			assert!(mesh.vertices.iter().all(|vertex| Vec3::from(vertex.position).abs().max_element() <= 0.5 + 1e-6), "style {style}");
			for segment in 0..4 {
				let middle = segment as f32 * 2.0 - 3.0;
				let (at, direction) = along_z(0.0, middle);
				assert_eq!(hit(&mesh, at, direction).is_some(), style == 0, "style {style}, segment {segment} along Z");
				let (at, direction) = along_x(0.0, middle);
				assert_eq!(hit(&mesh, at, direction).is_some(), style != 2, "style {style}, segment {segment} along X");
			}
		}
		// AlternatingSupports: near the top left of each opening the near face's diagonal in even segments, the far
		// face's in odd ones (diagonals half a beam deep in the middle of the beams' depth, TRUSS_DIAGONAL)
		let alternating = truss(4, 1, 0);
		for segment in 0..4 {
			let top = segment as f32 * 2.0 - 4.0 + 1.75;
			let (at, direction) = along_z(-0.55, top - 0.2);
			let point = hit(&alternating, at, direction).expect("a diagonal near the top left");
			let expected = if segment % 2 == 0 { TRUSS_DIAGONAL.0 } else { -TRUSS_DIAGONAL.1 };
			assert!((point.z - expected).abs() < 1e-4, "segment {segment}: {point:?}");
		}
		// BridgeStyleSupports with an odd count: the middle segment's diagonals run as the second half's (the sim's
		// audit-part-shapes 2 x 6 x 2 truss, automation/3d-surface/audit-part-shapes/2026-12-18-182439-d35bd4: the -X face's
		// diagonal meets the front post at the 4-stud ring as at the 6-stud one, a stub r-object lacked there). Seen along
		// -X from outside +X, near the top of each opening on the +Z side: the near face's diagonal in the middle and last
		// segments, nothing in the first (its diagonals pass there near the bottom)
		let odd = truss(3, 1, 1);
		let size3 = Vec3::new(2.0, 6.0, 2.0);
		for segment in 0..3 {
			let top = segment as f32 * 2.0 - 3.0 + 1.75;
			let point = first_hit(&odd, Vec3::new(2.0, top - 0.2, 0.55) / size3, Vec3::NEG_X).map(|point| point * size3);
			if segment == 0 {
				assert!(point.is_none(), "segment 0: {point:?}");
			} else {
				let point = point.expect("the near face's diagonal near the top");
				assert!((point.x - TRUSS_DIAGONAL.0).abs() < 1e-4, "segment {segment}: {point:?}");
			}
		}
		// a single segment: the frame alone
		let cube = truss(1, 1, 0);
		assert_eq!(cube.indices.len() / 3, 144);
		assert!(first_hit(&cube, Vec3::new(0.0, 0.0, 1.0), Vec3::NEG_Z).is_none());
		// along X and Z the same lattice, turned onto the axis
		let along = truss(3, 0, 0);
		assert!(along.vertices.iter().all(|vertex| Vec3::from(vertex.position).abs().max_element() <= 0.5 + 1e-6));
		assert!(first_hit(&along, Vec3::new(0.0, 0.0, 1.0), Vec3::NEG_Z).is_some() && first_hit(&along, Vec3::new(0.0, 1.0, 0.0), Vec3::NEG_Y).is_some());
		assert!(first_hit(&along, Vec3::new(1.0, 0.0, 0.0), Vec3::NEG_X).is_none(), "nothing across a truss's end");
	}

	/// A mesh's hollow ([`CpuMesh::hollow`]) is the distance from its box's middle to its nearest triangle: no point of
	/// a grid over each triangle (16 steps along two edges) lies nearer, and one lies within an eighth of the longest
	/// edge of it. A box's is half its side and a ball's a little under its radius; a triangle through the middle
	/// leaves none.
	#[test]
	fn a_mesh_s_hollow_is_its_nearest_triangle() {
		for (name, mesh) in [("block", block()), ("ball", sphere(8)), ("cylinder", cylinder(6))] {
			let (middle, radius) = mesh.hollow();
			let (mut nearest, mut longest) = (f32::INFINITY, 0.0f32);
			for triangle in mesh.indices.chunks_exact(3) {
				let [a, b, c]: [Vec3; 3] = std::array::from_fn(|corner| Vec3::from(mesh.vertices[triangle[corner] as usize].position));
				longest = longest.max(a.distance(b)).max(b.distance(c)).max(c.distance(a));
				for (i, j) in (0..=16).flat_map(|i| (0..=16 - i).map(move |j| (i, j))) {
					nearest = nearest.min((a + (b - a) * (i as f32 / 16.0) + (c - a) * (j as f32 / 16.0)).distance(middle));
				}
			}
			assert!(radius > 0.0 && radius <= nearest * (1.0 + 1e-6) && nearest <= radius + longest / 8.0, "{name}: hollow {radius}, the grid's nearest {nearest}");
		}
		assert!((block().hollow().1 - 0.5).abs() < 1e-6, "{:?}", block().hollow());
		let ball = sphere(8).hollow().1;
		assert!(ball > 0.45 && ball < 0.5, "{ball}");
		let mut crossed = block();
		let first = crossed.vertices.len() as u32;
		let vertex = crossed.vertices[0];
		crossed.vertices.extend([Vec3::new(-0.4, -0.1, 0.0), Vec3::new(0.4, -0.1, 0.0), Vec3::new(0.0, 0.3, 0.0)].map(|position| Vertex { position: position.into(), ..vertex }));
		crossed.indices.extend([first, first + 1, first + 2]);
		assert_eq!(crossed.hollow().1, 0.0);
	}

	/// A Ball's and a Cylinder's normals are signed bytes too, a flat end's stays exact.
	#[test]
	fn a_ball_s_and_a_cylinder_s_normals_are_stored_in_signed_bytes() {
		for (name, mesh) in [("ball", sphere(6)), ("cylinder", cylinder(6))] {
			for vertex in &mesh.vertices {
				assert_eq!(vertex.normal, stored_normal(vertex.normal), "{name}");
				assert!((Vec3::from(vertex.normal).length() - 1.0).abs() < 0.008, "{name}: {:?}", vertex.normal);
			}
		}
		// (the ring's first corner past the square's own, (1, -2/3) made a unit long: 0.83205 and -0.5547)
		assert!(cylinder(6).vertices.iter().any(|vertex| vertex.normal == [0.0, 106.0 / 127.0, -70.0 / 127.0]));
		assert!(cylinder(6).vertices.iter().filter(|vertex| vertex.normal == [1.0, 0.0, 0.0]).count() > 24);
	}

	/// A mesh's normals are drawn as a client's vertex buffers hold them: signed bytes of 127.
	#[test]
	fn a_mesh_s_normals_are_stored_in_signed_bytes() {
		assert_eq!(stored_normal([0.0, 1.0, 0.0]), [0.0, 1.0, 0.0]);
		assert_eq!(stored_normal([0.6, -0.8, 0.0]), [76.0 / 127.0, -102.0 / 127.0, 0.0]);
		assert_eq!(stored_normal([0.0039, -0.004, -1.0]), [0.0, -1.0 / 127.0, -1.0]);
		let mut mesh = r_object_mesh::decode_mesh(&crate::render::vertex_colour_tests::quad_mesh([255; 4])).expect("a mesh");
		mesh.normals[0] = [0.6, -0.8, 0.0];
		let drawn = from_mesh(&mesh);
		assert_eq!((drawn.vertices[0].normal, drawn.vertices[1].normal), ([76.0 / 127.0, -102.0 / 127.0, 0.0], [0.0, 0.0, -1.0]));
	}

	/// Every triangle vertex of a clustered mesh lies inside at least one cluster box ([`CpuMesh::shadow_clusters`]),
	/// tiny meshes return no clusters, and non-finite vertices fall back to empty.
	#[test]
	fn shadow_clusters_enclose_every_triangle() {
		assert!(block().shadow_clusters().is_empty());
		for (name, mesh) in [("ball", sphere(8)), ("cylinder", cylinder(6))] {
			let clusters = mesh.shadow_clusters();
			assert!(clusters.len() >= 2 && clusters.len() <= 64, "{name}: {} clusters", clusters.len());
			for triangle in mesh.indices.chunks_exact(3) {
				let corners = [triangle[0], triangle[1], triangle[2]].map(|index| Vec3::from(mesh.vertices[index as usize].position));
				let covered = clusters.iter().any(|&(low, high)| {
					corners.iter().all(|c| c.x >= low.x && c.y >= low.y && c.z >= low.z && c.x <= high.x && c.y <= high.y && c.z <= high.z)
				});
				assert!(covered, "{name}: triangle {corners:?} not enclosed by any cluster");
			}
		}
		let mut bad = sphere(6);
		bad.vertices[0].position[0] = f32::NAN;
		assert!(bad.shadow_clusters().is_empty());
	}
