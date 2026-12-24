use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};

fn session(test: &str) -> Session {
	let directory = std::env::temp_dir().join(format!("r-object-scene-{test}-{}", std::process::id()));
	std::fs::create_dir_all(&directory).unwrap();
	Session::new(directory).unwrap()
}

/// What the tests ask of a session
trait Asked {
	fn send(&mut self, request: Value) -> Value;
	fn ok(&mut self, request: Value) -> Value;
	fn reject(&mut self, request: Value);
}

impl Asked for Session {
	fn send(&mut self, request: Value) -> Value {
		let mut output = Vec::new();
		self.run(request.to_string().as_bytes(), &mut output).unwrap();
		serde_json::from_slice(&output).unwrap()
	}

	fn ok(&mut self, request: Value) -> Value {
		let reply = self.send(request);
		assert!(reply.get("ok").is_some(), "{reply}");
		reply["ok"].clone()
	}

	fn reject(&mut self, request: Value) {
		let reply = self.send(request);
		assert!(reply["error"].is_string(), "{reply}");
	}
}

#[test]
fn one_reply_per_line_and_recovery() {
	let mut session = session("lines");
	let mut input = b"{\n\xff\n".to_vec();
	input.extend(vec![b' '; MAX_LINE + 5]);
	input.extend_from_slice(b"{}\n{\"op\":\"create\",\"class\":\"Part\"}\r\n{\"op\":\"find\",\"name\":\"Part\"}");
	let mut output = Vec::new();
	session.run(&input[..], &mut output).unwrap();
	let replies: Vec<Value> = std::str::from_utf8(&output).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
	assert_eq!(replies.len(), 5);
	assert!(replies[..3].iter().all(|reply| reply["error"].is_string()));
	assert_eq!(replies[3], json!({"ok":{"id":1}}));
	assert_eq!(replies[4], json!({"ok":{"ids":[1]}}));
}

#[test]
fn validation_precedes_edits() {
	let mut session = session("edits");
	for bad in [
		json!({"op":"execute"}),
		json!({"op":"create","class":"Script"}),
		json!({"op":"create","class":"Part","parent":1}),
		json!({"op":"create","class":"Part","extra":false}),
		json!({"op":"save","file":"../out.rbxm"}),
		json!({"op":"save","file":"con.rbxm"}),
		json!({"op":"save","file":"a.txt:b.rbxm"}),
		json!({"op":"load","file":"run.luau"}),
		json!({"op":"load","file":"https://example.invalid/x.rbxm"}),
		json!({"op":"render","file":"a.png","width":1,"height":2049}),
		json!({"op":"render","file":"a.png","width":1,"height":1,"view":"turntable:4294967295"}),
	] {
		session.reject(bad);
	}
	assert_eq!(session.ok(json!({"op":"create","class":"Part"})), json!({"id":1}));
	for (property, value) in [
		("Name", json!(1)),
		("Size", json!([1, 2, 3, false])),
		("Size", json!([1, -2, 3])),
		("Color", json!([1, 2, 3])),
		("Position", json!([1, 2, 1e100])),
		("CFrame", json!(vec![0.0; 12])),
		("Material", json!(42)),
		("Transparency", json!("nan")),
		("Enabled", json!(true)),
		("Wrong", json!(0)),
	] {
		session.reject(json!({"op":"set","id":1,"property":property,"value":value}));
	}
	assert_eq!(session.ok(json!({"op":"get","id":1,"property":"Name"}))["value"], "Part");
	assert_eq!(session.ok(json!({"op":"get","id":1,"property":"Transparency"}))["value"], 0.0);
	assert_eq!(session.ok(json!({"op":"get","id":1,"property":"Position"}))["value"], json!([0.0, 0.0, 0.0]));
}

#[test]
fn model_round_trip_and_replacement() {
	for file in ["scene.rbxm", "scene.rbxmx"] {
		let mut session = session(file);
		let parent = session.ok(json!({"op":"create","class":"Model"}))["id"].clone();
		let id = session.ok(json!({"op":"create","class":"Part","parent":parent}))["id"].clone();
		for (property, value) in [
			("Name", json!("left.right")),
			("CFrame", json!([4, 5, 6, 0, 1, 0, -1, 0, 0, 0, 0, 1])),
			("Position", json!([1, 2, 3])),
			("Color", json!([1, 0, 0])),
			("Shape", json!(0)),
			("Material", json!(256)),
			("Size", json!([1, 2, 3])),
			("Anchored", json!(true)),
		] {
			session.ok(json!({"op":"set","id":id,"property":property,"value":value}));
		}
		session.ok(json!({"op":"save","file":file}));
		output::write_atomic(&session.directory.join("broken.rbxm"), b"broken").unwrap();
		session.reject(json!({"op":"load","file":"broken.rbxm"}));
		assert_eq!(session.ok(json!({"op":"find","name":"left.right"})), json!({"ids":[id]}));
		assert_eq!(session.ok(json!({"op":"load","file":file})), json!({"count":2}));
		session.reject(json!({"op":"get","id":id,"property":"Name"}));
		let new = session.ok(json!({"op":"find","name":"left.right"}))["ids"][0].clone();
		for (property, value) in [
			("Parent", json!(3)),
			("ClassName", json!("Part")),
			("CFrame", json!([1.0, 2.0, 3.0, 0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0])),
			("Shape", json!(0)),
			("Color", json!([1.0, 0.0, 0.0])),
			("Material", json!(256)),
			("Size", json!([1.0, 2.0, 3.0])),
			("Anchored", json!(true)),
		] {
			assert_eq!(session.ok(json!({"op":"get","id":new,"property":property}))["value"], value, "{file} {property}");
		}
	}
}

#[test]
fn new_place_parts_draw_under_workspace_and_keep_the_services() {
	let mut session = session("place");
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	dom.insert(dom.root_ref(), InstanceBuilder::new("Workspace"));
	dom.insert(dom.root_ref(), InstanceBuilder::new("Lighting"));
	let mut bytes = Vec::new();
	rbx_binary::to_writer(&mut bytes, &dom, dom.root().children()).unwrap();
	output::write_atomic(&session.directory.join("input.rbxl"), &bytes).unwrap();
	session.ok(json!({"op":"load","file":"input.rbxl"}));
	let part = session.ok(json!({"op":"create","class":"Part"}))["id"].clone();
	let light = session.ok(json!({"op":"create","class":"PointLight","parent":part}))["id"].clone();
	session.ok(json!({"op":"set","id":light,"property":"Brightness","value":2}));
	let scene = extract::extract(&session.objects.document);
	assert_eq!(scene.parts.len(), 1);
	assert_eq!(scene.lights.len(), 1);
	assert_eq!(scene.lights[0].brightness, 2.0);
	session.ok(json!({"op":"save","file":"edited.rbxl"}));
	let document = load::read_file(&session.directory.join("edited.rbxl")).unwrap();
	assert!(document.is_place && document.lighting.is_some());
	assert_eq!(extract::extract(&document).parts.len(), 1);
}

#[test]
fn depth_limit_rejects_only_the_new_child() {
	let mut session = session("depth");
	let mut parent = Value::Null;
	for _ in 0..MAX_DEPTH {
		parent = session.ok(json!({"op":"create","class":"Folder","parent":parent}))["id"].clone();
	}
	session.reject(json!({"op":"create","class":"Part","parent":parent}));
	assert_eq!(session.ok(json!({"op":"find","name":"Part"})), json!({"ids":[]}));
	assert_eq!(session.ok(json!({"op":"create","class":"Part"}))["id"], MAX_DEPTH + 1);
}

// A different renderer on the very same device. Each reference is an ordinary
// offline file job, independently authored, with no ids and no session save.
#[test]
fn pixels_match_offline_jobs_before_and_after_edit() {
	let mut session = session("pixels");
	let dir = session.directory.clone();
	let renderer = |cache: &str| {
		let config = r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(dir.join(cache)) };
		Renderer::new(crate::render::test_gpu(), r_object_assets::Assets::new(config)).unwrap()
	};
	session.renderer = Some(renderer("session"));
	let mut previous = None;
	for (stage, color) in [("before", [255, 0, 0]), ("after", [0, 0, 255])] {
		let mut model = ModelBuilder::new("Blocks");
		model.part(&PartSpec { name: "Twin".into(), cframe: glam::Affine3A::from_translation(glam::Vec3::Z * 4.0), size: glam::Vec3::splat(2.0), ..Default::default() });
		model.part(&PartSpec { name: "Twin".into(), color, size: glam::Vec3::splat(2.0), ..Default::default() });
		let file = format!("{stage}.rbxm");
		let path = dir.join(&file);
		output::write_atomic(&path, &model.to_rbxm().unwrap()).unwrap();
		let mut job: job::Job = serde_json::from_value(json!({"input":path, "out":dir.join(stage)})).unwrap();
		job.views = job::preset_views("front", 96, 80, Background::Sky, None).unwrap();
		let ordinary = job::run(&renderer(stage), &job::SceneCache::default(), &job).unwrap();
		let reference = output::decode_png(ordinary.views[0].file.as_ref().unwrap()).unwrap();
		let pick = json!({"op":"pick","x":48,"y":40});
		if stage == "before" {
			session.ok(json!({"op":"load","file":file}));
			assert_eq!(session.ok(json!({"op":"find","name":"Twin"})), json!({"ids":[2,3]}));
		} else {
			session.ok(json!({"op":"set","id":3,"property":"Color","value":[0,0,1]}));
		}
		session.reject(pick.clone());
		session.ok(json!({"op":"render","file":"test.png","width":96,"height":80,"view":"front"}));
		let actual = output::decode_png(&dir.join("test.png")).unwrap();
		assert_eq!((actual.0, actual.1), (96, 80));
		assert!(actual == reference, "{stage}: offline and session pixels differ");
		assert!(previous.as_ref() != Some(&actual), "the edit must change the picture");
		previous = Some(actual);
		session.reject(json!({"op":"set","id":3,"property":"Color","value":false}));
		session.reject(json!({"op":"load","file":"unknown.rbxm"}));
		session.reject(json!({"op":"pick","x":96,"y":0}));
		assert_eq!(session.ok(pick), json!({"id":3}));
		assert_eq!(session.ok(json!({"op":"pick","x":0,"y":0})), json!({"id":null}));
	}
}
