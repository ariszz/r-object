	use glam::{Affine3A, Vec3};
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{ContentId, Ref, Variant, Vector3};

	use crate::scene::build::{ModelBuilder, cframe};
	use crate::scene::{Geometry, Scene, extract};

	fn mesh_part(model: &mut ModelBuilder, parent: Ref, at: Vec3, skinned: bool) -> Ref {
		let part = model.child(parent, InstanceBuilder::new("MeshPart").with_name("Body").with_property("CFrame", cframe(Affine3A::from_translation(at))).with_property("Size", Vector3::new(2.0, 2.0, 2.0)));
		model.set(part, "MeshId", ContentId::from("rbxassetid://1"));
		if skinned {
			model.set(part, "HasSkinnedMesh", true);
		}
		part
	}

	fn rig(model: &mut ModelBuilder, parent: Ref, at: Vec3) -> Ref {
		model.child(parent, InstanceBuilder::new("Part").with_name("Rig").with_property("CFrame", cframe(Affine3A::from_translation(at))))
	}

	fn bone(model: &mut ModelBuilder, parent: Ref, name: &str, offset: Vec3) -> Ref {
		model.child(parent, InstanceBuilder::new("Bone").with_name(name).with_property("CFrame", cframe(Affine3A::from_translation(offset))))
	}

	fn joint(model: &mut ModelBuilder, class: &str, part0: Ref, part1: Ref) {
		model.child(part1, InstanceBuilder::new(class).with_property("Part0", Variant::Ref(part0)).with_property("Part1", Variant::Ref(part1)));
	}

	fn body_bones(scene: &Scene) -> Vec<(String, Vec3)> {
		let part = scene.parts.iter().find(|part| part.path.ends_with("Body") && matches!(part.geometry, Geometry::MeshPart { .. })).expect("Body");
		let mut bones: Vec<(String, Vec3)> = part.skeleton.as_ref().map(|skeleton| skeleton.bones.iter().map(|(name, world)| (name.to_string(), Vec3::from(world.translation))).collect()).unwrap_or_default();
		bones.sort_by(|a, b| a.0.cmp(&b.0));
		bones
	}

	/// A clip's moments read the joints its document had found once while a moment changes none of them
	/// (super::Joints): a joined part changed otherwise, a joint's Part0 set to another part, the joint taken out
	/// of the world and put back. Every moment's skeleton is the one the document walked whole gives.
	#[test]
	fn a_clips_moments_read_the_joints_they_have() {
		use crate::scene::playback::{Action, Playback};
		let mut model = ModelBuilder::new("Test");
		let root = model.model;
		let part = mesh_part(&mut model, root, Vec3::ZERO, true);
		bone(&mut model, part, "Shared", Vec3::Y);
		let rig = |model: &mut ModelBuilder, name: &str, x: f32| model.child(root, InstanceBuilder::new("Part").with_name(name).with_property("CFrame", cframe(Affine3A::from_translation(Vec3::new(x, 0.0, 0.0)))));
		let (a, b) = (rig(&mut model, "RigA", 1.0), rig(&mut model, "RigB", 2.0));
		bone(&mut model, a, "Shared", Vec3::ZERO);
		bone(&mut model, b, "Shared", Vec3::ZERO);
		model.child(part, InstanceBuilder::new("Weld").with_name("Weld").with_property("Part0", Variant::Ref(a)).with_property("Part1", Variant::Ref(part)));
		let mut document = model.into_document();
		let action = |at: f32, target: &str| Action { at, target: target.into(), ..Default::default() };
		let playback = Playback {
			actions: vec![
				Action { set: [("Transparency".to_string(), serde_json::json!(0.5))].into(), ..action(0.5, "Test.RigA") },
				Action { set: [("Part0".to_string(), serde_json::json!("Test.RigB"))].into(), ..action(1.0, "Test.Body.Weld") },
				Action { parent: Some(String::new()), ..action(2.0, "Test.Body.Weld") },
				Action { parent: Some("Test.Body".into()), ..action(3.0, "Test.Body.Weld") },
			],
			..Default::default()
		};
		let mut reuse = None;
		let mut held = 0;
		for time in [0.0f32, 0.75, 1.5, 0.25, 2.5, 3.5, 0.75, 1.25, 2.25, 0.6] {
			let resolved = playback.resolve_at(&document, time).unwrap();
			// (found on the document before the moment changes it, as a clip's producer does)
			let reuse = reuse.get_or_insert_with(|| extract::RootReuse::new(&document, &resolved.touched()));
			let undo = resolved.apply_state(&mut document).unwrap();
			held += usize::from(reuse.joints().hold(undo.changes()));
			let reused = extract::extract_reusing(&document, reuse, &undo);
			let whole = extract::extract(&document);
			assert!(reused == whole, "at {time} s");
			let expected = match time {
				t if t < 1.0 => Vec3::new(1.0, 0.0, 0.0),
				t if t < 2.0 => Vec3::new(2.0, 0.0, 0.0),
				t if t < 3.0 => Vec3::Y,
				_ => Vec3::new(2.0, 0.0, 0.0),
			};
			assert_eq!(body_bones(&reused), vec![("Shared".to_string(), expected)], "at {time} s");
			undo.restore(&mut document);
		}
		assert!(held >= 4, "only {held} moments kept the joints");
	}

	/// A skinned part's face (super::face_controls) is its first FaceControls child's, whatever its name,
	/// each value held in 0 to 1 (a client reads back 1 after JawDrop = 2); a second one, one under the
	/// part's Model and one with every value 0 give none (a client: the neutral face). Files keep no
	/// values: a clip's moments read what its playback sets, its reused walks too.
	#[test]
	fn a_skinned_parts_first_face_controls_is_its_face() {
		use crate::scene::playback::{Action, Playback};
		let mut model = ModelBuilder::new("Test");
		let root = model.model;
		let part = mesh_part(&mut model, root, Vec3::ZERO, true);
		model.child(root, InstanceBuilder::new("FaceControls").with_name("FaceControls"));
		model.child(part, InstanceBuilder::new("FaceControls").with_name("Face"));
		model.child(part, InstanceBuilder::new("FaceControls").with_name("FaceControls"));
		let mut document = model.into_document();
		let index = |name: &str| super::FACE_CONTROLS.iter().position(|(known, _)| *known == name).unwrap();
		let face = |scene: &Scene| scene.parts.iter().find(|part| part.path.ends_with("Body")).and_then(|part| part.skeleton.as_ref()).and_then(|skeleton| skeleton.face);
		assert_eq!(face(&extract::extract(&document)), None);
		let set = |at: f32, target: &str, name: &str, value: f32| Action { at, target: target.into(), set: [(name.to_string(), serde_json::json!(value))].into(), ..Default::default() };
		let playback = Playback {
			actions: vec![
				set(0.5, "Test.Body.Face", "JawDrop", 2.0),
				set(0.5, "Test.Body.FaceControls", "LeftEyeClosed", 1.0),
				set(0.5, "Test.FaceControls", "Pucker", 1.0),
				set(1.0, "Test.Body.Face", "Pucker", 0.25),
				set(2.0, "Test.Body.Face", "JawDrop", 0.0),
				set(2.0, "Test.Body.Face", "Pucker", -1.0),
			],
			..Default::default()
		};
		let mut reuse = None;
		for time in [0.0f32, 0.75, 1.5, 0.25, 2.5, 1.25, 0.6] {
			let resolved = playback.resolve_at(&document, time).unwrap();
			let reuse = reuse.get_or_insert_with(|| extract::RootReuse::new(&document, &resolved.touched()));
			let undo = resolved.apply_state(&mut document).unwrap();
			let reused = extract::extract_reusing(&document, reuse, &undo);
			assert!(reused == extract::extract(&document), "at {time} s");
			let expected = match time {
				t if t < 0.5 => None,
				t if t >= 2.0 => None,
				t => {
					let mut values = [0.0; super::FACE_CONTROLS.len()];
					values[index("JawDrop")] = 1.0;
					values[index("Pucker")] = if t >= 1.0 { 0.25 } else { 0.0 };
					Some(values)
				}
			};
			assert_eq!(face(&reused), expected, "at {time} s");
			undo.restore(&mut document);
		}
	}

	/// What changes the joints found ([`super::Joints::hold`]): a joint's Part0 or Part1, a joint or an instance above
	/// one moved; not a joint's other properties, nor a part with no joint in it moved.
	#[test]
	fn joints_hold_unless_a_joint_or_what_holds_one_changes() {
		use crate::scene::playback::Change;
		let mut model = ModelBuilder::new("Test");
		let root = model.model;
		let part = mesh_part(&mut model, root, Vec3::ZERO, true);
		let other = rig(&mut model, root, Vec3::X);
		let weld = model.child(part, InstanceBuilder::new("Weld").with_property("Part0", Variant::Ref(other)).with_property("Part1", Variant::Ref(part)));
		let joints = super::Joints::new(&model.into_document());
		let name = rbx_dom_weak::ustr;
		assert!(joints.hold([Change::Property(weld, name("C0")), Change::Property(other, name("CFrame")), Change::Parent(other, root)].into_iter()));
		for change in [Change::Property(weld, name("Part0")), Change::Property(weld, name("Part1")), Change::Parent(weld, part), Change::Parent(part, root)] {
			assert!(!joints.hold(std::iter::once(change)));
		}
	}

	#[test]
	fn own_bones_chain_through_parent_bones() {
		let mut model = ModelBuilder::new("Test");
		let root = model.model;
		let part = mesh_part(&mut model, root, Vec3::new(10.0, 0.0, 0.0), true);
		let upper = bone(&mut model, part, "Upper", Vec3::new(0.0, 1.0, 0.0));
		bone(&mut model, upper, "Lower", Vec3::new(0.0, 0.5, 0.0));
		let bones = body_bones(&extract::extract(&model.into_document()));
		assert_eq!(bones, vec![("Lower".to_string(), Vec3::new(10.0, 1.5, 0.0)), ("Upper".to_string(), Vec3::new(10.0, 1.0, 0.0))]);
	}

	#[test]
	fn needs_has_skinned_mesh() {
		let mut model = ModelBuilder::new("Test");
		let root = model.model;
		let part = mesh_part(&mut model, root, Vec3::ZERO, false);
		bone(&mut model, part, "Upper", Vec3::Y);
		assert!(body_bones(&extract::extract(&model.into_document())).is_empty());
	}

	#[test]
	fn joined_parts_bones_win_and_merge() {
		let mut model = ModelBuilder::new("Test");
		let root = model.model;
		let part = mesh_part(&mut model, root, Vec3::ZERO, true);
		bone(&mut model, part, "Own", Vec3::Y);
		bone(&mut model, part, "Shared", Vec3::Y);
		let rig = rig(&mut model, root, Vec3::new(0.0, 0.0, 5.0));
		bone(&mut model, rig, "Shared", Vec3::X);
		joint(&mut model, "Motor6D", rig, part);
		let bones = body_bones(&extract::extract(&model.into_document()));
		assert_eq!(bones, vec![("Own".to_string(), Vec3::Y), ("Shared".to_string(), Vec3::new(1.0, 0.0, 5.0))]);
	}

	#[test]
	fn welds_win_over_motors_and_later_joints_over_earlier() {
		// skin-partners2: two-partners, weld-then-motor, two-motors, two-welds; a Roblox client: a
		// WeldConstraint's Bones over a Weld's in either order (kweld1, kweld2)
		for (first, second, winner) in [
			("Motor6D", "Weld", 2.0),
			("Weld", "Motor6D", 1.0),
			("Motor6D", "Motor6D", 2.0),
			("Weld", "Weld", 2.0),
			("Weld", "WeldConstraint", 2.0),
			("WeldConstraint", "Weld", 1.0),
		] {
			let mut model = ModelBuilder::new("Test");
			let root = model.model;
			let part = mesh_part(&mut model, root, Vec3::ZERO, true);
			let a = rig(&mut model, root, Vec3::new(1.0, 0.0, 0.0));
			let b = rig(&mut model, root, Vec3::new(2.0, 0.0, 0.0));
			bone(&mut model, a, "Shared", Vec3::ZERO);
			bone(&mut model, b, "Shared", Vec3::ZERO);
			joint(&mut model, first, a, part);
			joint(&mut model, second, b, part);
			let bones = body_bones(&extract::extract(&model.into_document()));
			assert_eq!(bones, vec![("Shared".to_string(), Vec3::new(winner, 0.0, 0.0))], "{first} then {second}");
		}
	}

	#[test]
	fn ignores_unjoined_parts_far_joints_and_other_models() {
		let mut model = ModelBuilder::new("Test");
		let root = model.model;
		let part = mesh_part(&mut model, root, Vec3::ZERO, true);
		// a sibling part with Bones but no joint
		let sibling = rig(&mut model, root, Vec3::ZERO);
		bone(&mut model, sibling, "Sibling", Vec3::ZERO);
		// two joints away
		let middle = rig(&mut model, root, Vec3::ZERO);
		let far = rig(&mut model, root, Vec3::ZERO);
		bone(&mut model, far, "Far", Vec3::ZERO);
		joint(&mut model, "Motor6D", middle, part);
		joint(&mut model, "Motor6D", far, middle);
		// joined, but in another Model
		let other = model.child(root, InstanceBuilder::new("Model").with_name("Other"));
		let elsewhere = rig(&mut model, other, Vec3::ZERO);
		bone(&mut model, elsewhere, "Elsewhere", Vec3::ZERO);
		joint(&mut model, "Weld", elsewhere, part);
		assert!(body_bones(&extract::extract(&model.into_document())).is_empty());
	}

	#[test]
	fn ignores_bones_under_nested_parts_and_attachments() {
		// a Roblox client uses no Bones under a part nested in the MeshPart or in a joined part
		// (kownnested, knested), and refuses a file with a Bone under an Attachment
		let mut model = ModelBuilder::new("Test");
		let root = model.model;
		let part = mesh_part(&mut model, root, Vec3::ZERO, true);
		let nested = model.child(part, InstanceBuilder::new("Part").with_name("Inner").with_property("CFrame", cframe(Affine3A::from_translation(Vec3::X))));
		bone(&mut model, nested, "OwnNested", Vec3::ZERO);
		let holder = model.child(part, InstanceBuilder::new("Attachment").with_name("Holder"));
		bone(&mut model, holder, "UnderAttachment", Vec3::ZERO);
		let rig = rig(&mut model, root, Vec3::new(0.0, 0.0, 5.0));
		let inner = model.child(rig, InstanceBuilder::new("Part").with_name("Inner").with_property("CFrame", cframe(Affine3A::from_translation(Vec3::Z))));
		bone(&mut model, inner, "JoinedNested", Vec3::ZERO);
		joint(&mut model, "Motor6D", rig, part);
		assert!(body_bones(&extract::extract(&model.into_document())).is_empty());
	}
