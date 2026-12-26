	use crate::render::fixture_state::{FixtureState, file_uri};
	use glam::{Affine3A, Quat, Vec3, Vec3A};

	use super::{MeshScale, SkinBone, SkinSource, Vertex, bone_matrices, face_matrices, facs, is_identity, skin};
	use crate::scene::Skeleton;
	use crate::scene::bones::FACE_CONTROLS;

	fn vertex(position: [f32; 3], normal: [f32; 3]) -> Vertex {
		Vertex { position, normal, uv: [0.0; 2], tangent: [1.0, 0.0, 0.0, 1.0], color: [255; 4] }
	}

	/// A two-bone chain up +Y in mesh space (a root at the origin, a tip at y = 1) and vertices on
	/// the root, on the tip, half on each, and on none.
	fn chain(vertices: Vec<Vertex>, joints: Vec<[u16; 4]>, weights: Vec<[f32; 4]>) -> SkinSource {
		let used = (0..vertices.len() as u32).collect();
		SkinSource {
			vertices,
			joints,
			weights,
			bones: vec![
				SkinBone { name: "Root".into(), bind: Affine3A::IDENTITY, bind_rot_inv: glam::Mat3A::IDENTITY, parent: None },
				SkinBone { name: "Tip".into(), bind: Affine3A::from_translation(Vec3::Y), bind_rot_inv: glam::Mat3A::IDENTITY, parent: Some(0) },
			],
			used,
			used_bits: Vec::new(),
			unweighted: false,
			facs: None,
			bytes: 0,
			proof: super::StampProof::Remote,
		}
	}

	fn skeleton(bones: &[(&str, Affine3A)]) -> Skeleton {
		Skeleton { bones: bones.iter().map(|(name, world)| (std::sync::Arc::from(*name), *world)).collect(), face: None }
	}

	fn close(a: [f32; 3], b: [f32; 3]) -> bool {
		(Vec3::from(a) - Vec3::from(b)).length() < 1e-5
	}

	const UNSCALED: MeshScale = MeshScale { scale: Vec3A::ONE, centre: Vec3A::ZERO };

	/// [`chain`] whose Tip is a face bone: JawDrop moves it 0.5 down, Pucker turns it a quarter about Z.
	fn face_chain(vertices: Vec<Vertex>) -> SkinSource {
		let count = vertices.len();
		let mut source = chain(vertices, vec![[1, 0, 0, 0]; count], vec![[1.0, 0.0, 0.0, 0.0]; count]);
		let values = [[0.0, -0.5, 0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0, 0.0, 90.0]];
		source.facs = facs::Facs::parse(&facs::blob(&["Tip"], &["c_JD", "c_PK"], &[], &[], &values, true), ["Root", "Tip"].into_iter());
		source
	}

	fn face(name: &str) -> [f32; FACE_CONTROLS.len()] {
		let mut face = [0.0; FACE_CONTROLS.len()];
		face[FACE_CONTROLS.iter().position(|(known, _)| *known == name).unwrap()] = 1.0;
		face
	}

	/// A FaceControls poses its mesh's face bones in the part's space, the move scaled with the mesh (a
	/// client: a head 3 times its size opens its mouth 3 times as far), and a face bone takes that pose
	/// alone: its Bone, moved, no longer moves it (a client: a jaw Bone moved and turned changes nothing
	/// under JawDrop 1); a bone the face does not name keeps its Bone's pose.
	#[test]
	fn a_face_poses_its_face_bones_and_not_their_bones() {
		let part = Affine3A::from_translation(Vec3::new(5.0, 0.0, 0.0));
		let scale = MeshScale { scale: Vec3A::splat(2.0), centre: Vec3A::ZERO };
		let mut source = face_chain(vec![vertex([0.0, 2.0, 0.0], [1.0, 0.0, 0.0]), vertex([0.0, 0.5, 0.0], [1.0, 0.0, 0.0])]);
		source.joints[1] = [0, 0, 0, 0];
		// the Root's Bone raised 1 stud, the Tip's moved 3 studs along X
		let bones = skeleton(&[("Root", part * Affine3A::from_translation(Vec3::Y)), ("Tip", part * Affine3A::from_translation(Vec3::new(3.0, 2.0, 0.0)))]);
		let mut matrices = bone_matrices(&source.bones, &bones, &part, scale);
		face_matrices(&mut matrices, source.facs.as_ref().unwrap(), &face("JawDrop"), &source.bones, scale);
		let skinned = skin(&source, &matrices, scale, Vec3A::ZERO);
		// the tip's vertex: 4 studs up in the part, 1 down (0.5 scaled by 2); stored back in mesh space
		assert!(close(skinned[0].position, [0.0, 1.5, 0.0]), "{:?}", skinned[0].position);
		// the root's vertex goes with the root's Bone: 1 stud up in the part
		assert!(close(skinned[1].position, [0.0, 1.0, 0.0]), "{:?}", skinned[1].position);
	}

	/// On a mesh stretched to its part the face's turns stay turns, as its Bones' do (a client: a head
	/// stretched 1.6, 1, 1.3 keeps a lip corner's curl).
	#[test]
	fn a_stretched_face_keeps_its_turns() {
		let part = Affine3A::IDENTITY;
		let scale = MeshScale { scale: Vec3A::new(2.0, 1.0, 1.0), centre: Vec3A::ZERO };
		let source = face_chain(vec![vertex([1.0, 1.0, 0.0], [1.0, 0.0, 0.0])]);
		let mut matrices = bone_matrices(&source.bones, &skeleton(&[]), &part, scale);
		face_matrices(&mut matrices, source.facs.as_ref().unwrap(), &face("Pucker"), &source.bones, scale);
		let skinned = skin(&source, &matrices, scale, Vec3A::ZERO);
		// 2 studs right of the tip in the part, turned a quarter: 2 studs above it (stretched with the
		// mesh it would be 1)
		assert!(close(skinned[0].position, [0.0, 3.0, 0.0]), "{:?}", skinned[0].position);
	}

	#[test]
	fn bind_pose_is_identity() {
		let part = Affine3A::from_rotation_translation(Quat::from_rotation_y(0.7), Vec3::new(10.0, 2.0, -3.0));
		let source = chain(Vec::new(), Vec::new(), Vec::new());
		let bones = skeleton(&[("Root", part), ("Tip", part * Affine3A::from_translation(Vec3::Y))]);
		assert!(bone_matrices(&source.bones, &bones, &part, UNSCALED).iter().all(is_identity));
	}

	#[test]
	fn rotated_tip_bends_its_vertices_about_the_joint() {
		let part = Affine3A::from_translation(Vec3::new(5.0, 0.0, 0.0));
		let source = chain(
			vec![vertex([0.0, 0.5, 0.0], [1.0, 0.0, 0.0]), vertex([0.0, 2.0, 0.0], [1.0, 0.0, 0.0]), vertex([0.0, 1.0, 0.0], [1.0, 0.0, 0.0]), vertex([1.0, 1.0, 0.0], [0.0, 0.0, 1.0])],
			vec![[0, 0, 0, 0], [1, 0, 0, 0], [0, 1, 0, 0], [0; 4]],
			vec![[1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [0.5, 0.5, 0.0, 0.0], [0.0; 4]],
		);
		let tip = part * Affine3A::from_translation(Vec3::Y) * Affine3A::from_rotation_z(std::f32::consts::FRAC_PI_2);
		let matrices = bone_matrices(&source.bones, &skeleton(&[("Root", part), ("Tip", tip)]), &part, UNSCALED);
		let skinned = skin(&source, &matrices, UNSCALED, Vec3A::new(-5.0, 0.0, 0.0));
		assert!(close(skinned[0].position, [0.0, 0.5, 0.0]));
		// one stud above the joint, turned a quarter about Z
		assert!(close(skinned[1].position, [-1.0, 1.0, 0.0]));
		assert!(close(skinned[1].normal, [0.0, 1.0, 0.0]));
		// the joint itself stays put whatever the blend
		assert!(close(skinned[2].position, [0.0, 1.0, 0.0]));
		// unweighted: on the world origin (doctor-unw), five studs left of the part
		assert!(close(skinned[3].position, [-5.0, 0.0, 0.0]));
	}

	#[test]
	fn missing_bone_follows_its_parent() {
		let part = Affine3A::IDENTITY;
		let source = chain(vec![vertex([0.0, 2.0, 0.0], [1.0, 0.0, 0.0])], vec![[1, 0, 0, 0]], vec![[1.0, 0.0, 0.0, 0.0]]);
		let root = Affine3A::from_rotation_z(std::f32::consts::FRAC_PI_2);
		let matrices = bone_matrices(&source.bones, &skeleton(&[("Root", root)]), &part, UNSCALED);
		assert!(close(skin(&source, &matrices, UNSCALED, Vec3A::ZERO)[0].position, [-2.0, 0.0, 0.0]));
		// nothing found: the bind pose
		assert!(bone_matrices(&source.bones, &skeleton(&[]), &part, UNSCALED).iter().all(is_identity));
	}

	#[test]
	fn skins_after_a_non_uniform_scale() {
		// Size / InitialSize (2, 1, 1): the tip's bind sits at (0, 1, 0) in the part, and a vertex one
		// mesh unit to its right two studs to its right; a quarter turn puts it two studs above
		let scale = MeshScale { scale: Vec3A::new(2.0, 1.0, 1.0), centre: Vec3A::ZERO };
		let part = Affine3A::IDENTITY;
		let source = chain(vec![vertex([1.0, 1.0, 0.0], [1.0, 0.0, 0.0])], vec![[1, 0, 0, 0]], vec![[1.0, 0.0, 0.0, 0.0]]);
		let tip = Affine3A::from_translation(Vec3::Y) * Affine3A::from_rotation_z(std::f32::consts::FRAC_PI_2);
		let matrices = bone_matrices(&source.bones, &skeleton(&[("Root", part), ("Tip", tip)]), &part, scale);
		let skinned = skin(&source, &matrices, scale, Vec3A::ZERO);
		// part space (0, 3, 0), stored in mesh space
		assert!(close(skinned[0].position, [0.0, 3.0, 0.0]));
		// the part's normal (1, 0, 0) turned to +Y; in mesh space a normal scales by S (still +Y)
		assert!(close(skinned[0].normal, [0.0, 1.0, 0.0]));
	}

	/// Guards stamping the local mesh URI in `Renderer::posed_mesh` (`self.skins.sources`): rewriting a
	/// local skinned `.mesh` file under the same path must reload its `SkinSource` instead of reusing
	/// the cached bind vertices / bone weights from the earlier version.
	#[test]
	fn rewriting_local_skinned_mesh_reloads_skin_source() {
		use std::sync::Arc;
		use super::Renderer;
		use crate::render::docs_meshes_tests::{WHITE, mesh_file, square};
		use crate::scene::Geometry;

		// a square `stretch` times as wide, its upper corners on the bone Tip
		let skinned = |stretch: f32| {
			let mut face = square(WHITE);
			for corner in &mut face.corners {
				corner.x *= stretch;
			}
			mesh_file(&[vec![face]], true)
		};

		let state = FixtureState::new("skin-source-stamp");
		let mesh_path = state.path().join("rig.mesh");
		let uri = file_uri(&mesh_path);

		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = Renderer::new(gpu, assets).expect("renderer");

		let mut model = crate::scene::build::ModelBuilder::new("Rig");
		model.part(&crate::scene::build::PartSpec { name: "Body".into(), class: "MeshPart", size: Vec3::splat(2.0), ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let part = Arc::make_mut(&mut scene.parts[0]);
		part.geometry = Geometry::MeshPart { mesh: uri.clone(), initial_size: Vec3::splat(2.0), fidelity: 0 };
		// Rotate the Tip bone 90 degrees about Z (moves vertex (x, 2, 0) to (-2, 1 + x, 0)).
		part.skeleton = Some(Arc::new(skeleton(&[
			("Root", Affine3A::IDENTITY),
			("Tip", Affine3A::from_translation(Vec3::Y) * Affine3A::from_rotation_z(std::f32::consts::FRAC_PI_2)),
		])));

		std::fs::write(&mesh_path, skinned(1.0)).unwrap();
		let bind_a = renderer.load_mesh(&uri).unwrap();
		let (posed_a, _, _) = renderer.skinned(part, (bind_a, Affine3A::IDENTITY, false), None);

		std::fs::write(&mesh_path, skinned(5.0)).unwrap();
		let bind_b = renderer.load_mesh(&uri).unwrap();
		let (posed_b, _, _) = renderer.skinned(part, (bind_b, Affine3A::IDENTITY, false), None);

		assert!(
			(posed_b.drawn.1.y - posed_a.drawn.1.y).abs() > 2.0,
			"rewriting local skinned mesh must reload SkinSource (drawn_a={:?}, drawn_b={:?})",
			posed_a.drawn,
			posed_b.drawn
		);
	}

	/// Clips' frames ask for their characters' posed meshes on rayon's threads (each clip's producer; a
	/// service draws several clips at once). A pose met before is kept, made once: the thread making it
	/// must not take on another clip's part that waits for it (skinned on the pool, the first rounds hung).
	/// On a pool of the test's own, so a hang leaves the other tests theirs.
	#[test]
	fn clips_posing_one_large_mesh_share_its_kept_copies() {
		use rayon::prelude::*;
		use std::sync::Arc;

		let state = FixtureState::new("posed-mesh-clips");
		let renderer = state.renderer();
		// a mesh large enough to be skinned on the pool
		let uri = "rbxassetid://1";
		let count = 1 << 14;
		let vertices = (0..count).map(|index| vertex([index as f32 / count as f32, 1.0, 0.0], [0.0, 1.0, 0.0])).collect();
		renderer.skins.sources.insert_cached(crate::render::content_key(uri), chain(vertices, vec![[1, 0, 0, 0]; count], vec![[1.0, 0.0, 0.0, 0.0]; count]));
		let bind = Arc::new(crate::render::resources::GpuMesh::upload(&renderer.gpu, "bind", &crate::render::geometry::block()));
		// one part in four poses, each met once before
		let mut model = crate::scene::build::ModelBuilder::new("Rig");
		model.part(&crate::scene::build::PartSpec { name: "Body".into(), class: "MeshPart", size: Vec3::ONE, ..Default::default() });
		let body = crate::scene::extract::extract(&model.into_document()).parts[0].clone();
		let poses: Vec<_> = (1..=4)
			.map(|lift| {
				let mut part = (*body).clone();
				part.geometry = crate::scene::Geometry::MeshPart { mesh: uri.into(), initial_size: Vec3::ONE, fidelity: 0 };
				part.skeleton = Some(Arc::new(skeleton(&[("Root", part.cframe), ("Tip", part.cframe * Affine3A::from_translation(Vec3::Y * (1.0 + lift as f32)))])));
				part
			})
			.collect();
		let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
		let (sender, receiver) = std::sync::mpsc::channel();
		let rounds = 200;
		std::thread::spawn(move || {
			let lift = |part: &crate::scene::Part| (renderer.skinned(part, (bind.clone(), Affine3A::IDENTITY, false), None).0.drawn.0.y - 1.0).round() as usize;
			// how far the poses lifted the mesh in all, and the copies made so far
			let mut lifts: usize = poses.iter().map(lift).sum();
			for _ in 0..rounds {
				let _ = sender.send((lifts, renderer.skins.totals()[0]));
				// the kept copies made again each round, asked for by several clips' producers at once
				renderer.skins.posed.shrink_to(0);
				lifts = std::thread::scope(|scope| {
					let clips: Vec<_> = (0..8).map(|_| scope.spawn(|| pool.install(|| poses.par_iter().map(lift).sum::<usize>()))).collect();
					clips.into_iter().map(|clip| clip.join().unwrap_or(0)).sum()
				});
			}
			let _ = sender.send((lifts, renderer.skins.totals()[0]));
		});
		for round in 0..=rounds {
			let drawn = receiver.recv_timeout(std::time::Duration::from_secs(60)).unwrap_or_else(|error| panic!("round {round}: {error}, the clips waited on each other for a posed mesh"));
			assert_eq!(drawn, (if round == 0 { 10 } else { 80 }, 4 * (round + 1)), "round {round}: every clip's poses, each made once");
		}
	}

	#[test]
	fn skin_live_pose_into_matches_skin_with_bounds_and_skips_unchanged() {
		let part = Affine3A::from_rotation_translation(Quat::from_rotation_y(0.45), Vec3::new(3.0, -2.0, 5.0));
		let local = Affine3A::from_scale_rotation_translation(Vec3::new(2.0, 1.5, 0.75), Quat::IDENTITY, Vec3::new(0.2, -0.3, 0.1));
		let mesh_scale = MeshScale::of(&local).expect("diagonal local");
		let source = chain(
			vec![
				vertex([0.0, 0.5, 0.0], [1.0, 0.0, 0.0]),
				vertex([0.5, 2.0, 0.25], [0.0, 1.0, 0.0]),
				vertex([0.25, 1.0, -0.5], [0.0, 0.0, 1.0]),
				vertex([1.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
			],
			vec![[0, 0, 0, 0], [1, 0, 0, 0], [0, 1, 0, 0], [0; 4]],
			vec![[1.0, 0.0, 0.0, 0.0], [0.25, 0.75, 0.0, 0.0], [0.6, 0.4, 0.0, 0.0], [0.0; 4]],
		);
		let tip = part * Affine3A::from_translation(Vec3::Y) * Affine3A::from_rotation_z(0.6);
		let skel = skeleton(&[("Root", part), ("Tip", tip)]);
		let matrices = bone_matrices(&source.bones, &skel, &part, mesh_scale);
		let origin = part.inverse().translation;
		let (expected_verts, expected_drawn) = super::skin_with_bounds(&source, &matrices, mesh_scale, origin, true);

		let mut out = vec![bytemuck::Zeroable::zeroed(); source.vertices.len()];
		let first = super::skin_live_pose_into(&source, &skel, &part, &local, None, false, &mut out);
		let pose = match first {
			super::SkinLiveOutcome::Updated { pose, drawn, .. } => {
				assert_eq!(drawn, expected_drawn);
				assert_eq!(bytemuck::cast_slice::<_, u8>(&out), bytemuck::cast_slice::<_, u8>(&expected_verts));
				pose
			}
			_ => panic!("expected Updated"),
		};
		// Same pose hash -> must return Unchanged without touching `out`.
		let second = super::skin_live_pose_into(&source, &skel, &part, &local, Some(pose), false, &mut out);
		assert!(matches!(second, super::SkinLiveOutcome::Unchanged));

		// Empty skeleton (bind pose) -> must return BindPose.
		let empty_skel = skeleton(&[]);
		let third = super::skin_live_pose_into(&source, &empty_skel, &part, &local, Some(pose), false, &mut out);
		assert!(matches!(third, super::SkinLiveOutcome::BindPose));
	}

	#[test]
	fn skin_cache_keys_distinguish_sub_quantization_poses() {
		let mut h_a = 0xcbf29ce484222325u64;
		let mut h_b = 0xcbf29ce484222325u64;
		let mut h_neg0 = 0xcbf29ce484222325u64;
		let mut h_pos0 = 0xcbf29ce484222325u64;
		super::hash_values_exact(&mut h_a, [1.0f32, 0.0, 0.5]);
		super::hash_values_exact(&mut h_b, [1.0f32, 1e-6, 0.5]);
		super::hash_values_exact(&mut h_neg0, [-0.0f32, 1.0]);
		super::hash_values_exact(&mut h_pos0, [0.0f32, 1.0]);
		assert_ne!(h_a, h_b, "exact keys must not collide across poses differing by < 1/65536");
		assert_eq!(h_neg0, h_pos0, "-0.0 and +0.0 must canonicalize to the same key");

		let mut q_a = 0xcbf29ce484222325u64;
		let mut q_b = 0xcbf29ce484222325u64;
		super::hash_values(&mut q_a, [1.0f32, 0.0, 0.5]);
		super::hash_values(&mut q_b, [1.0f32, 1e-6, 0.5]);
		assert_eq!(q_a, q_b, "legacy quantized keys collide on 1e-6 delta");
	}
