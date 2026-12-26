	use super::*;

	#[test]
	fn incremental_zoom_limits_match_replaying_the_typed_actions() {
		use crate::scene::typed_delta::{RecordTable, TypedDeltaAction, TypedDeltaFrame, TypedDeltaInstance, TypedDeltaTarget, TypedDeltaValue};
		use rbx_dom_weak::{InstanceBuilder, WeakDom, ustr};
		use serde_json::json;

		let mut document = Document::new(WeakDom::new(InstanceBuilder::new("DataModel")));
		let mut table = RecordTable::new();
		let mut frame = TypedDeltaFrame {
			instances: vec![TypedDeltaInstance {
				record_id: 0, parent_record: None, parent_folder: None, create_folder: None,
				class_name: "Camera".into(), name: "View".into(), path: "View".into(),
				properties: vec![(ustr("FieldOfView"), Variant::Float32(70.0))], inline_refs: Vec::new(),
			}],
			..Default::default()
		};
		table.apply_instances(&mut document, &mut frame, true).unwrap();
		let camera = table.referent(0).unwrap();
		let mut state = StateEvents::default();
		let paths = Paths::new(&document);
		let mut playback = Playback::default();
		let changes = [(json!(70.0), 70.0), (json!({"add":60}), 120.0), (json!({"add":-1}), 119.0), (json!({"add":-130}), 1.0), (json!({"add":1}), 2.0)];
		for (i, (value, expected)) in changes.into_iter().enumerate() {
			let at = i as f32;
			frame.actions = vec![TypedDeltaAction::Set { at: at as f64, target: TypedDeltaTarget::Record(0), property: ustr("FieldOfView"), value: TypedDeltaValue::Json(value) }];
			table.convert_actions(&frame, true, &mut playback.actions);
			let action = playback.actions.last().unwrap();
			state.add(action, &document, &paths, &[], None, None).unwrap();
			let channel = &mut state.channels[0];
			extend(channel, &[], true);
			playback.time = at;
			let serialized: Playback = serde_json::from_slice(&serde_json::to_vec(&playback).unwrap()).unwrap();
			let fresh = serialized.resolve(&document).unwrap();
			assert_eq!(channel.at_f32(at), Some(expected));
			assert_eq!(channel.at(at), fresh.changed_value(camera, "FieldOfView", at));
		}
	}
