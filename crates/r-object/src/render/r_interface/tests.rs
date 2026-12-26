	use super::*;
	use crate::render::fixture_state::FixtureState;

	/// r-interface reads its fonts from `R_INTERFACE_ROBLOX_CONTENT`: the r-interface r-object starts, through Node,
	/// as the release program or straight through its render service, gets r-object's `R_OBJECT_ROBLOX_CONTENT` as that
	/// when it is not set, and keeps its own when it is (an empty one counts as not set).
	#[test]
	fn the_r_interface_r_object_starts_reads_r_objects_content_folder_unless_given_its_own() {
		let child = |r_interface: Option<&str>, r_object: Option<&str>| {
			let mut command = Command::new("node");
			pass_content(&mut command, r_interface.map(Into::into), r_object.map(Into::into));
			command.get_envs().map(|(name, value)| (name.to_string_lossy().into_owned(), value.map(|value| value.to_string_lossy().into_owned()))).collect::<Vec<_>>()
		};
		let set = |value: &str| vec![("R_INTERFACE_ROBLOX_CONTENT".to_string(), Some(value.to_string()))];
		assert_eq!(child(None, Some("r-object-content")), set("r-object-content"));
		assert_eq!(child(Some(""), Some("r-object-content")), set("r-object-content"));
		assert_eq!(child(Some("r-interface-content"), Some("r-object-content")), vec![], "(r-interface's own is inherited)");
		assert_eq!(child(None, None), vec![]);
		assert_eq!(child(None, Some("")), vec![]);

		let service = |vars: &[(&str, &str)]| {
			let vars: HashMap<String, String> = vars.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
			direct::engine_env_from(|name| vars.get(name).cloned())
		};
		let content = |env: &serde_json::Map<String, serde_json::Value>| env.get("R_INTERFACE_ROBLOX_CONTENT").and_then(|value| value.as_str().map(str::to_string));
		assert_eq!(content(&service(&[("R_OBJECT_ROBLOX_CONTENT", "r-object-content")])).as_deref(), Some("r-object-content"));
		assert_eq!(content(&service(&[("R_OBJECT_ROBLOX_CONTENT", "r-object-content"), ("R_INTERFACE_ROBLOX_CONTENT", "r-interface-content")])).as_deref(), Some("r-interface-content"));
		assert_eq!(service(&[("R_OBJECT_ROBLOX_CONTENT", "r-object-content"), ("R_INTERFACE_VERBOSE", "1")]).len(), 2, "(the other engine variables are sent as before)");
		assert_eq!(content(&service(&[])), None);
	}

	/// What overflows a world GUI: its cell has the room its sides ask for, its canvas is marked, and what r-interface says of
	/// each GUI's reach comes back by the GUI's index, from the service's summary or from the scene; an older one says nothing.
	#[test]
	fn a_world_guis_cell_has_each_sides_room_and_its_reach_comes_back() {
		let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
		let gui = dom.insert(dom.root_ref(), InstanceBuilder::new("BillboardGui"));
		let mut content = Vec::new();
		rbx_binary::to_writer(&mut content, &dom, &[gui]).unwrap();
		let request = |margins: [u32; 4], world| Request { content: Arc::new(content.clone()), dom: None, canvas: [40.0, 20.0], margins, z_index_behavior: 1, local_snaps: Arc::from(Vec::new()), world, frames: 0, letters: false };
		let requests = [request([8, 4, 100, 0], Some("BillboardGui")), request([0; 4], Some("BillboardGui")), request([8, 8, 8, 8], None)];
		assert_eq!(cell_size([40.0, 20.0], 2.0, requests[0].margins), (80 + 108, 40 + 4));
		let (atlas, roots) = atlas_dom(&requests, &[(2, 2), (2, 60), (2, 110)], (256, 256), 2.0, &HashMap::new()).unwrap();
		let child = |parent: rbx_dom_weak::types::Ref| atlas.get_by_ref(parent).and_then(|instance| atlas.get_by_ref(instance.children()[0])).unwrap();
		// a UDim2 of `instance` in device pixels of a parent of the given size
		let pixels = |instance: &rbx_dom_weak::Instance, name: &str, parent: [f32; 2]| match &instance.properties[&rbx_dom_weak::ustr(name)] {
			Variant::UDim2(value) => [(value.x.scale * parent[0] + value.x.offset as f32) * 2.0, (value.y.scale * parent[1] + value.y.offset as f32) * 2.0].map(|value| (value * 100.0).round() / 100.0),
			other => panic!("{name}: {other:?}"),
		};
		let cell = child(roots[0]);
		assert_eq!((pixels(cell, "Position", [128.0; 2]), pixels(cell, "Size", [128.0; 2])), ([2.0, 2.0], [188.0, 44.0]));
		let canvas = atlas.get_by_ref(cell.children()[0]).unwrap();
		assert_eq!((pixels(canvas, "Position", [94.0, 22.0]), pixels(canvas, "Size", [94.0, 22.0])), ([8.0, 4.0], [80.0, 40.0]));
		let marked = |instance: &rbx_dom_weak::Instance| matches!(instance.properties.get(&rbx_dom_weak::ustr("Attributes")), Some(Variant::Attributes(attributes)) if attributes.get(CANVAS_ATTRIBUTE) == Some(&Variant::Bool(true)));
		assert!(marked(canvas) && !marked(cell), "the canvas of a world GUI that does not clip");
		assert!(!marked(child(roots[1])), "none of one that clips");
		assert!(!marked(atlas.get_by_ref(child(roots[2]).children()[0]).unwrap()), "none of another GUI");

		let told = serde_json::json!({"worldReach": [{"displayOrder": 2, "reach": [1.5, 0, 0, 0]}, {"displayOrder": 0, "reach": [0, 2, 3, 4]}, {"displayOrder": 9, "reach": [1, 1, 1, 1]}]});
		assert_eq!(reaches(&told, 3, || panic!("the summary says")), vec![Some([0.0, 2.0, 3.0, 4.0]), None, Some([1.5, 0.0, 0.0, 0.0])]);
		let scene = br#"{"layers":[{"displayOrder":0,"world":"BillboardGui","reach":[5,0,0,0]},{"displayOrder":1,"world":"BillboardGui"}]}"#;
		assert_eq!(reaches(&serde_json::json!({}), 2, || Some(scene.to_vec())), vec![Some([5.0, 0.0, 0.0, 0.0]), None]);
		assert_eq!(reaches(&serde_json::json!({"worldReach": null}), 2, || None), vec![None, None]);
	}

	/// Where r-interface laid out the ViewportFrames an atlas's requests number comes back for each request from its canvas's
	/// corner (the cell and its left and top margins in, at the atlas's scale), each frame by its number: from the summary,
	/// else from the scene's layers; a frame r-interface did not list is unknown; nothing at all from an r-interface that says
	/// nothing of them.
	#[test]
	fn where_r_interface_laid_out_the_viewport_frames_comes_back_for_each_gui() {
		let request = |margins: [u32; 4], frames| Request { content: Arc::new(Vec::new()), dom: None, canvas: [400.0, 300.0], margins, z_index_behavior: 1, local_snaps: Arc::from(Vec::new()), world: None, frames, letters: false };
		let requests = [request([0; 4], 2), request([0; 4], 0), request([8, 4, 8, 4], 3)];
		let cells = [(2, 2), (2, 700), (900, 2)];
		let laid = |x: f32, y: f32, width: f32, height: f32, scale: f32| Some(crate::scene::guis::Laid { rect: [x, y, width, height], scale });
		let told = serde_json::json!({"viewports": [
			{"displayOrder": 2, "viewports": [[2, 470, 31, 120, 120, 0.5], [0, 454, 3, 80, 80, 1]]},
			{"displayOrder": 0, "viewports": [[1, 71, 1, 60, 60, 1], [0, 1, 1, 60, 60, 1]]},
		]});
		let (frames, said) = laid_frames(&told, &requests, &cells, 2.0, || panic!("the summary says"));
		assert!(said);
		assert_eq!(frames[0].as_deref(), Some(&[laid(0.0, 0.0, 60.0, 60.0, 1.0), laid(70.0, 0.0, 60.0, 60.0, 1.0)][..]));
		assert_eq!(frames[1], None, "a GUI that numbers no frame");
		assert_eq!(frames[2].as_deref(), Some(&[laid(0.0, 0.0, 80.0, 80.0, 1.0), None, laid(16.0, 28.0, 120.0, 120.0, 0.5)][..]));
		let scene = br#"{"layers":[{"displayOrder":0,"draw":[],"viewports":[[0,1,1,60,60,1]]},{"displayOrder":1,"draw":[]}]}"#;
		let (frames, said) = laid_frames(&serde_json::json!({}), &requests[..2], &cells[..2], 2.0, || Some(scene.to_vec()));
		assert!(said);
		assert_eq!(frames[0].as_deref(), Some(&[laid(0.0, 0.0, 60.0, 60.0, 1.0), None][..]));
		let (frames, said) = laid_frames(&serde_json::json!({}), &requests, &cells, 2.0, || Some(br#"{"layers":[{"displayOrder":0,"draw":[]}]}"#.to_vec()));
		assert!(!said && frames.iter().all(Option::is_none), "an r-interface without them");
	}

	/// An image drawn with more room than its content needs is cut to what it needs, its canvas where it was.
	#[test]
	fn an_image_is_cut_to_the_margins_it_needs() {
		let (from, to) = (Fit { scale: 1.0, margins: [3, 1, 2, 2] }, Fit { scale: 1.0, margins: [1, 0, 2, 1] });
		let canvas = [2.0, 1.0];
		let (width, height) = from.size(canvas);
		let rgba: Vec<u8> = (0..height).flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, 0, 255])).collect();
		let cut = Image { width, height, rgba, texture: None, stable: true, frames: None, letters: None }.cut(&from, &to, canvas);
		assert_eq!((cut.width, cut.height, cut.stable), (5, 2, true));
		let expected: Vec<u8> = (1..3u8).flat_map(|y| (2..7u8).flat_map(move |x| [x, y, 0, 255])).collect();
		assert_eq!(cut.rgba, expected);
	}

	/// A stand-in r-interface checkout whose `r-interface render` draws the atlas fully transparent and prints a
	/// summary naming `missing_fonts`, as r-interface does when it finds no font for a GUI's text.
	fn stand_in_r_interface(root: &Path, missing_fonts: &[&str]) -> PathBuf {
		let r_interface = root.join(if missing_fonts.is_empty() { "fonts" } else { "no-fonts" });
		std::fs::create_dir_all(r_interface.join("cli")).unwrap();
		let script = r#"import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
const argv = process.argv.slice(2);
const option = (name) => argv[argv.indexOf(name) + 1];
const [w, h] = option("--viewport").split("x").map(Number);
const scale = Number(option("--scale"));
const [width, height] = [Math.round(w * scale), Math.round(h * scale)];
const table = Array.from({ length: 256 }, (_, n) => {
	for (let k = 0; k < 8; k++) n = n & 1 ? 0xedb88320 ^ (n >>> 1) : n >>> 1;
	return n >>> 0;
});
const crc = (bytes) => {
	let c = 0xffffffff;
	for (const b of bytes) c = table[(c ^ b) & 0xff] ^ (c >>> 8);
	return (c ^ 0xffffffff) >>> 0;
};
const chunk = (type, data) => {
	const head = Buffer.alloc(8);
	head.writeUInt32BE(data.length, 0);
	head.write(type, 4, "ascii");
	const sum = Buffer.alloc(4);
	sum.writeUInt32BE(crc(Buffer.concat([head.subarray(4), data])), 0);
	return Buffer.concat([head, data, sum]);
};
const ihdr = Buffer.alloc(13);
ihdr.writeUInt32BE(width, 0);
ihdr.writeUInt32BE(height, 4);
ihdr.set([8, 6, 0, 0, 0], 8);
const rows = Buffer.alloc((width * 4 + 1) * height);
const png = Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk("IHDR", ihdr), chunk("IDAT", zlib.deflateSync(rows)), chunk("IEND", Buffer.alloc(0))]);
const out = option("--out");
fs.mkdirSync(out, { recursive: true });
fs.writeFileSync(path.join(out, "render.png"), png);
fs.writeFileSync(path.join(out, "scene.json"), JSON.stringify({ background: null }));
const missingFonts = JSON.parse(fs.readFileSync(new URL("missing-fonts.json", import.meta.url), "utf8"));
console.log(JSON.stringify({ status: "ok", missingImages: [], missingFonts, scriptErrors: 0, renderErrors: [], glyphScale: null, worldGuis: true }));
"#;
		std::fs::write(r_interface.join("cli").join("r-interface.mjs"), script).unwrap();
		std::fs::write(r_interface.join("cli").join("missing-fonts.json"), serde_json::to_vec(missing_fonts).unwrap()).unwrap();
		r_interface
	}

	/// A GUI drawn while r-interface found no font for its text is drawn without that text, and the key it would be
	/// kept under says nothing of the fonts: it is not kept (`stable` false), so the GUI is drawn again, with its text,
	/// once its fonts are there. Drawn with every font, it is kept as before. (Needs Node; skipped without it.)
	#[test]
	fn a_gui_drawn_without_its_fonts_is_not_kept() {
		if Command::new(node()).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_err() {
			eprintln!("skipped: no Node");
			return;
		}
		let _asks = AsksRInterface::new();
		let fixture = FixtureState::new("r-interface-missing-fonts");
		let root = fixture.path();
		let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
		let gui = dom.insert(dom.root_ref(), InstanceBuilder::new("BillboardGui").with_name("Tag"));
		dom.insert(gui, InstanceBuilder::new("TextLabel").with_name("Label").with_property("Text", "RUNNER").with_property("TextScaled", true));
		let mut content = Vec::new();
		rbx_binary::to_writer(&mut content, &dom, &[gui]).unwrap();
		let request = Request {
			content: Arc::new(content),
			dom: None,
			canvas: [160.0, 50.0],
			margins: [0; 4],
			z_index_behavior: 1,
			local_snaps: Arc::from(Vec::new()),
			world: Some("BillboardGui"),
			frames: 0,
			letters: false,
		};
		let kept = |r_interface: &Path| {
			let (images, report) = render(&Installation::checkout(r_interface.to_path_buf()), std::slice::from_ref(&request), 1.0, None, &root.join("base"), true).unwrap();
			(images.iter().map(|image| (image.width, image.height, image.stable)).collect::<Vec<_>>(), report.warnings)
		};
		let (images, warnings) = kept(&stand_in_r_interface(root, &["rbxasset://fonts/families/LegacyArial.json"]));
		assert_eq!(images, vec![(160, 50, false)]);
		assert!(warnings.iter().any(|warning| warning == "r-interface: missing font: rbxasset://fonts/families/LegacyArial.json"), "{warnings:?}");
		assert_eq!(kept(&stand_in_r_interface(root, &[])).0, vec![(160, 50, true)]);
	}

	/// A ScreenGui laid out in the top bar's band keeps its GUI objects in a Frame of the band that draws
	/// nothing and does not clip (a client draws what lies outside its canvas), its width to the canvas's
	/// right edge by scale; what shapes a GUI root alone stays on the ScreenGui.
	#[test]
	fn a_gui_laid_out_in_an_inset_keeps_its_objects_in_a_frame_of_the_inset() {
		let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
		let root = dom.root_ref();
		let gui = dom.insert(root, InstanceBuilder::new("ScreenGui").with_name("Bar"));
		dom.insert(gui, InstanceBuilder::new("Frame").with_name("Icon"));
		dom.insert(gui, InstanceBuilder::new("UIListLayout"));
		dom.insert(gui, InstanceBuilder::new("UIPadding"));
		let mut content = Vec::new();
		rbx_binary::to_writer(&mut content, &dom, &[gui]).unwrap();
		let inset = inset_content(&content, [164.0, 0.0, 1001.5 - 164.0, 58.0], [1001.5, 700.25]).unwrap();
		let dom = rbx_binary::from_reader(inset.as_slice()).unwrap();
		let gui = dom.get_by_ref(dom.root().children()[0]).unwrap();
		let names = |instance: &rbx_dom_weak::Instance| instance.children().iter().map(|child| dom.get_by_ref(*child).unwrap().class.to_string()).collect::<Vec<_>>();
		assert_eq!(names(gui), ["UIPadding", "Frame"], "the padding stays on the ScreenGui");
		let frame = dom.get_by_ref(gui.children()[1]).unwrap();
		assert_eq!(frame.name.as_str(), "RObjectInset");
		assert_eq!(names(frame), ["Frame", "UIListLayout"], "the GUI's objects and their layout in the inset");
		assert_eq!(frame.properties.get(&rbx_dom_weak::ustr("Position")), Some(&Variant::UDim2(UDim2::new(UDim::new(0.0, 164), UDim::new(0.0, 0)))));
		assert_eq!(frame.properties.get(&rbx_dom_weak::ustr("Size")), Some(&Variant::UDim2(UDim2::new(UDim::new(1.0, -164), UDim::new(0.0, 58)))));
		assert_eq!(frame.properties.get(&rbx_dom_weak::ustr("ClipsDescendants")), Some(&Variant::Bool(false)));
	}

	/// A SurfaceGui atlas asks r-interface for its glyph scale the same way through Node and its service, beside the scale;
	/// other atlases ask for none.
	#[test]
	fn an_atlas_passes_its_glyph_scale_to_r_interface_both_ways() {
		let (model, empty, out) = (Path::new("atlas.rbxm"), Path::new("project"), Path::new("out"));
		let atlas = |glyph_scale: Option<&str>| Atlas { model, viewport: "64x40".into(), scale: "6".into(), glyph_scale: glyph_scale.map(str::to_string), empty, out, offline: false, play: None };
		let pairs = |args: &[String]| args.windows(2).map(|pair| (pair[0].clone(), pair[1].clone())).collect::<Vec<_>>();
		let glyphs = atlas(Some("1"));
		for args in [glyphs.draw_args(), direct::engine_argv(Path::new("r-interface"), &glyphs)] {
			let pairs = pairs(&args);
			assert!(pairs.contains(&("--scale".into(), "6".into())) && pairs.contains(&("--glyph-scale".into(), "1".into())), "{args:?}");
		}
		let plain = atlas(None);
		for args in [plain.draw_args(), direct::engine_argv(Path::new("r-interface"), &plain)] {
			assert!(!args.iter().any(|arg| arg == "--glyph-scale"), "{args:?}");
			assert!(pairs(&args).contains(&("--background".into(), "transparent".into())), "{args:?}");
		}
		assert_eq!(&direct::engine_argv(Path::new("r-interface"), &plain)[..7], ["engine", "--repo", "r-interface", "--roots", "project", "--model", "atlas.rbxm"]);
	}

	/// Roblox's own GUI is a play-mode run of its fixture as the recording's device, at the fixture's frame 60, through Node
	/// and the service alike.
	#[test]
	fn a_play_run_asks_r_interface_for_its_fixture_in_play_mode() {
		let (fixture, empty, out) = (Path::new("chrome.luau"), Path::new("project"), Path::new("out"));
		let run = Atlas { model: fixture, viewport: "1280x720".into(), scale: "1".into(), glyph_scale: None, empty, out, offline: false, play: Some(Play { device: "gamepad", sequence: None }) };
		let pairs = |args: &[String]| args.windows(2).map(|pair| (pair[0].clone(), pair[1].clone())).collect::<Vec<_>>();
		for args in [run.draw_args(), direct::engine_argv(Path::new("r-interface"), &run)] {
			let pairs = pairs(&args);
			for pair in [("--mode", "play"), ("--device", "gamepad"), ("--time", "1"), ("--background", "transparent")] {
				assert!(pairs.contains(&(pair.0.into(), pair.1.into())), "{pair:?} in {args:?}");
			}
		}
		assert_eq!(&direct::engine_argv(Path::new("r-interface"), &run)[5..7], ["--fixture", "chrome.luau"]);
		// a run of frames says its first one apart from the engine's arguments
		let frames = Atlas { play: Some(Play { device: "gamepad", sequence: Some(Sequence { frames: 40, images: true }) }), ..run };
		for args in [frames.draw_args(), direct::engine_argv(Path::new("r-interface"), &frames)] {
			assert!(!args.iter().any(|arg| arg == "--time") && args.iter().any(|arg| arg == "--mode"), "{args:?}");
		}
	}

	/// The frames of the timing run that show the same as the one before them, as r-interface v0.15.0, d828959 (chat late), 301350c
	/// (calls and hits late), 9817fc4 (bursts of hits, calls of chat that add up) and an r-interface with no Roblox GUI drew them.
	#[test]
	fn a_r_interfaces_timing_is_read_from_the_frames_that_change() {
		let repeats = |changes: &[std::ops::RangeInclusive<u32>]| (61..60 + TIMING_FRAMES).filter(|frame| !changes.iter().any(|range| range.contains(frame))).map(|frame| frame - 60).collect::<Vec<_>>();
		let early = [62..=69, 80..=80, 90..=96, 98..=98, 102..=110, 114..=119, 122..=142];
		assert_eq!(timing_of(&repeats(&early)), Some(Timing::default()));
		let chat = [63..=70, 80..=80, 90..=96, 98..=98, 103..=111, 114..=119, 122..=142];
		assert_eq!(timing_of(&repeats(&chat)), Some(Timing { chat: true, ..Timing::default() }));
		let late = [63..=70, 80..=80, 91..=97, 99..=99, 103..=111, 114..=120, 123..=142];
		let calls = Timing { chat: true, calls: true, hits: true, ..Timing::default() };
		assert_eq!(timing_of(&repeats(&late)), Some(calls));
		let client = [63..=70, 80..=80, 91..=97, 99..=99, 103..=106, 108..=109, 114..=120, 123..=140];
		assert_eq!(timing_of(&repeats(&client)), Some(Timing { bursts: true, adds: true, ..calls }));
		// without Roblox's textures there is no flash
		assert_eq!(timing_of(&repeats(&[63..=70, 80..=80, 91..=99, 103..=106, 108..=109])), Some(Timing { chat: true, calls: true, adds: true, ..Timing::default() }));
		assert_eq!(timing_of(&repeats(&[])), None);
	}

	/// A glyph-scaled atlas starts every GUI on a whole pixel of its layout (a SurfaceGui drawn at 6 at glyph scale 1: every
	/// 6 device pixels; at 1.5: every 3); other atlases pack as before.
	#[test]
	fn a_glyph_scaled_atlas_starts_each_gui_on_its_layout_grid() {
		assert_eq!([alignment(1.5, Some(1.0)), alignment(3.0, Some(1.0)), alignment(6.0, Some(1.0)), alignment(48.0, Some(1.0))], [3, 3, 6, 48]);
		assert_eq!(alignment(6.0, None), 1);
		// a scale capped to a texture (in 1/1024 steps) with no whole step up to 1024: as before
		assert_eq!(alignment(1535.0 / 1024.0, Some(1.0)), 1);
		let sizes = [(97, 61), (40, 40), (4000, 10), (13, 70)];
		for align in [3, 6, 48] {
			let (cells, width, height) = pack(&sizes, align);
			assert!(cells.iter().all(|(x, y)| x % align == 0 && y % align == 0), "{align}: {cells:?}");
			// apart by at least GAP, inside the atlas
			for (index, &(x, y)) in cells.iter().enumerate() {
				let (w, h) = sizes[index];
				assert!(x + w <= width && y + h <= height, "{align}: {cells:?} in {width} x {height}");
				for (other, &(ox, oy)) in cells.iter().enumerate().filter(|(other, _)| *other != index) {
					let (ow, oh) = sizes[other];
					assert!(x + w + GAP <= ox || ox + ow + GAP <= x || y + h + GAP <= oy || oy + oh + GAP <= y, "{align}: {cells:?} overlap");
				}
			}
		}
		// unaligned: the shelf packing as it was
		assert_eq!(pack(&sizes, 1), (vec![(17, 2), (116, 2), (2, 74), (2, 2)], 4004, 86));
	}

	/// r-interface with `--glyph-scale` says so in its scene's viewport; an older r-interface skips the option and writes no glyph scale
	/// there (a text's own raster scale is not the option's).
	#[test]
	fn a_render_tells_whether_r_interface_drew_world_guis_as_such() {
		let none = serde_json::json!({"status": "ok"});
		let scene = |bytes: &[u8]| {
			let bytes = bytes.to_vec();
			move || Some(bytes)
		};
		// (the service's summary answers without the scene being read)
		assert!(drew_world_guis(&serde_json::json!({"worldGuis": 2}), || -> Option<Vec<u8>> { panic!("read the scene") }));
		assert!(!drew_world_guis(&serde_json::json!({"worldGuis": 0}), || None));
		assert!(drew_world_guis(&none, scene(br#"{"layers":[{"root":1,"draw":[]},{"root":2,"world":"BillboardGui","draw":[]}]}"#)));
		assert!(!drew_world_guis(&none, scene(br#"{"layers":[{"root":1,"draw":[],"roblox":true}]}"#)));
		assert!(!drew_world_guis(&none, scene(b"not json")));
		assert!(!drew_world_guis(&none, || None));
	}

	/// The atlas holds each world GUI's kind on its ScreenGui, and nothing on a ScreenGui's or a name tag's.
	#[test]
	fn an_atlas_names_each_world_guis_kind() {
		let content = |class: &str| {
			let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
			let root = dom.root_ref();
			let gui = dom.insert(root, InstanceBuilder::new(class));
			dom.insert(gui, InstanceBuilder::new("Frame").with_name("Back"));
			let mut bytes = Vec::new();
			rbx_binary::to_writer(&mut bytes, &dom, &[gui]).unwrap();
			(Arc::new(bytes), crate::scene::guis::GuiDom { dom: Arc::new(dom), root: gui })
		};
		let request = |class: &str, world: Option<&'static str>, keep_dom: bool| {
			let (bytes, gui_dom) = content(class);
			Request { content: bytes, dom: keep_dom.then_some(gui_dom), canvas: [40.0, 20.0], margins: [0; 4], z_index_behavior: 1, local_snaps: Arc::from(Vec::new()), world, frames: 0, letters: false }
		};
		let requests_from_bytes = [request("BillboardGui", Some("BillboardGui"), false), request("SurfaceGui", Some("SurfaceGui"), false), request("ScreenGui", None, false)];
		let requests_from_dom = [request("BillboardGui", Some("BillboardGui"), true), request("SurfaceGui", Some("SurfaceGui"), true), request("ScreenGui", None, true)];
		let cells = [(0, 0), (0, 30), (0, 60)];
		let (dom_from_bytes, roots_from_bytes) = atlas_dom(&requests_from_bytes, &cells, (64, 96), 1.0, &HashMap::new()).unwrap();
		let (dom_from_mem, roots_from_mem) = atlas_dom(&requests_from_dom, &cells, (64, 96), 1.0, &HashMap::new()).unwrap();
		assert_eq!(roots_from_bytes.len(), 3);
		assert_eq!(roots_from_mem.len(), 3);
		let mut encoded_bytes = Vec::new();
		rbx_binary::to_writer(&mut encoded_bytes, &dom_from_bytes, &roots_from_bytes).unwrap();
		let mut encoded_mem = Vec::new();
		rbx_binary::to_writer(&mut encoded_mem, &dom_from_mem, &roots_from_mem).unwrap();
		assert_eq!(encoded_mem, encoded_bytes, "atlas_dom from GuiDom matches decoded rbxm bytes identically");
		let model = atlas_model(&requests_from_bytes, &cells, (64, 96), 1.0, &HashMap::new()).unwrap();
		let atlas = rbx_binary::from_reader(model.as_slice()).unwrap();
		let kinds: Vec<Option<String>> = atlas
			.root()
			.children()
			.iter()
			.map(|&screen| match atlas.get_by_ref(screen).unwrap().properties.get(&rbx_dom_weak::ustr("Attributes")) {
				// (a string attribute reads back as Roblox stores it: bytes)
				Some(Variant::Attributes(attributes)) => match attributes.get(WORLD_ATTRIBUTE) {
					Some(Variant::String(kind)) => Some(kind.clone()),
					Some(Variant::BinaryString(kind)) => Some(String::from_utf8_lossy(kind.as_ref()).into_owned()),
					_ => None,
				},
				_ => None,
			})
			.collect();
		assert_eq!(kinds, [Some("BillboardGui".to_string()), Some("SurfaceGui".to_string()), None]);
	}

	#[test]
	fn a_scene_tells_whether_r_interface_laid_it_out_at_a_glyph_scale() {
		assert!(laid_out_at_glyph_scale(br#"{"background":null,"nodes":[],"viewport":{"glyphScale":1,"height":40,"scale":6,"width":64}}"#));
		assert!(!laid_out_at_glyph_scale(br#"{"background":null,"nodes":[{"text":{"glyphScale":2}}],"viewport":{"height":40,"scale":6,"width":64}}"#));
		assert!(!laid_out_at_glyph_scale(br#"{"viewport":{"glyphScale":0,"scale":6}}"#));
		assert!(!laid_out_at_glyph_scale(b"not json"));
	}

	/// r-object's client of r-interface's render service makes its proof as r-interface's service checks it (native/src/serve.rs:
	/// HMAC-SHA256 of `<port>/<nonce>` keyed with r-interface's token, in `X-R-Interface-Token`). Without a nonce it asks
	/// once without one and learns the service's from the refusal; a service started since on the same
	/// port refuses the old nonce's proof and names its own, which is then used. The token itself is never
	/// sent.
	#[test]
	fn r_object_proves_r_interfaces_token_to_r_interfaces_service() {
		let fixture = FixtureState::new("r-interface-token");
		let r_interface = fixture.path();
		if state_dir(r_interface) != plain(&r_interface.join(".cache")) {
			eprintln!("R_INTERFACE_STATE_DIR or R_INTERFACE_CACHE_DIR is set: skipped");
			return;
		}
		let secret = crate::service::token::ensure(&r_interface.join(".cache").join("services")).unwrap();
		let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
		let port = listener.local_addr().unwrap().port();
		let server = std::thread::spawn(move || {
			let mut seen = Vec::new();
			for index in 0..5 {
				// the service at the port is started again after the third request: another nonce
				let nonce = if index < 3 { "first" } else { "second" };
				let (stream, _) = listener.accept().unwrap();
				let request = crate::service::http::read_request(&stream).unwrap();
				let proof = request.header("X-R-Interface-Token").map(str::to_string);
				let good = request.header("X-R-Interface") == Some("1") && proof.as_deref() == Some(crate::service::token::proof(&secret, port, nonce).as_str());
				let (status, body) = if good { (200, serde_json::json!({ "service": "r-interface-serve" })) } else { (403, serde_json::json!({ "error": "no proof", "nonce": nonce })) };
				let _ = crate::service::http::write_response(&stream, status, "application/json", body.to_string().as_bytes());
				seen.push((proof.is_some(), good));
			}
			(seen, secret)
		});
		let mut nonce = None;
		let (status, _, _) = direct::ask(r_interface, port, &mut nonce, "GET", "/health", b"", crate::testing::PATIENCE).unwrap();
		assert_eq!((status, nonce.as_deref()), (200, Some("first")));
		let (status, _, _) = direct::ask(r_interface, port, &mut nonce, "POST", "/render", b"{}", crate::testing::PATIENCE).unwrap();
		assert_eq!(status, 200);
		let (status, _, _) = direct::ask(r_interface, port, &mut nonce, "POST", "/render", b"{}", crate::testing::PATIENCE).unwrap();
		assert_eq!((status, nonce.as_deref()), (200, Some("second")));
		let (seen, secret) = server.join().unwrap();
		assert_eq!(seen, [(false, false), (true, true), (true, true), (true, false), (true, true)]);
		let header = direct::r_interface_header(r_interface, port, Some("second"));
		assert!(header.starts_with("X-R-Interface: 1\r\nX-R-Interface-Token: ") && !header.contains(&secret), "{header}");
	}

	#[test]
	fn sha256_matches_the_standard() {
		let hex = |digest: [u8; 32]| digest.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
		assert_eq!(hex(crate::service::token::sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
		assert_eq!(hex(crate::service::token::sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
		// two blocks
		assert_eq!(hex(crate::service::token::sha256(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq")), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
	}

	#[test]
	fn slots_are_reused_and_never_shared() {
		let first = Slot::take();
		let second = Slot::take();
		assert_ne!(first.0, second.0);
		let index = first.0;
		drop(first);
		assert_eq!(Slot::take().0, index, "a free slot is taken again");
	}

	/// A checkout is named as r-interface names itself however it was found: the one beside r-object's is found through
	/// `..`, and r-interface's service is looked for by the name (its ports, its `/health` answer), so with the `..`
	/// kept no service was ever found off Windows and every atlas went through Node.
	#[test]
	fn a_located_checkout_is_named_as_r_interface_names_itself() {
		let fixture = FixtureState::new("r-interface-named");
		let root = fixture.path();
		let checkout = root.join("workspace").join("r-object");
		let r_interface = root.join("workspace").join("r-interface");
		std::fs::create_dir_all(&checkout).unwrap();
		std::fs::create_dir_all(r_interface.join("cli")).unwrap();
		std::fs::write(r_interface.join("cli").join("r-interface.mjs"), "").unwrap();
		// built, so the checkout beside r-object counts (an unbuilt one is passed over)
		std::fs::create_dir_all(r_interface.join(".cache").join("native-app")).unwrap();
		std::fs::write(r_interface.join(".cache").join("native-app").join("manifest.json"), "{}").unwrap();
		// Node's name for it: off Windows the real path (the temporary folder is behind a symbolic link on macOS)
		let name = if cfg!(windows) { plain(&r_interface) } else { r_interface.canonicalize().unwrap() };
		let direct = |path: &Path| !path.components().any(|component| matches!(component, std::path::Component::ParentDir | std::path::Component::CurDir));

		// beside r-object's checkout
		let beside = locate_with_diagnosed(None, None, Some(checkout.clone()), None, None).unwrap().unwrap();
		assert!(direct(&beside), "{}", beside.display());
		assert_eq!(beside, Installation::checkout(name.clone()));
		// R_OBJECT_R_INTERFACE and R_INTERFACE_HOME given through `..` and `.`, as a directory or as cli/r-interface.mjs
		let through = checkout.join("..").join(".").join("r-interface");
		assert_eq!(locate_with_diagnosed(Some(through.clone().into_os_string()), None, None, None, None), Ok(Some(Installation::checkout(name.clone()))));
		assert_eq!(locate_with_diagnosed(None, Some(through.join("cli").join("r-interface.mjs").into_os_string()), None, None, None), Ok(Some(Installation::checkout(name.clone()))));
		// through a symbolic link, as Node resolves the path it loads r-interface.mjs from
		#[cfg(unix)]
		{
			let link = root.join("link");
			std::os::unix::fs::symlink(&r_interface, &link).unwrap();
			assert_eq!(locate_with_diagnosed(Some(link.clone().into_os_string()), None, None, None, None), Ok(Some(Installation::checkout(name.clone()))));
			assert_eq!(locate_with_diagnosed(None, Some(link.join("cli").join("r-interface.mjs").into_os_string()), None, None, None), Ok(Some(Installation::checkout(name.clone()))));
		}

	}

	#[test]
	fn locate_checks_r_object_r_interface_r_interface_home_sibling_and_path_in_order() {
		let fixture = FixtureState::new("r-interface-locate");
		let root = fixture.path();
		let make = |name: &str| {
			let dir = root.join(name);
			std::fs::create_dir_all(dir.join("cli")).unwrap();
			std::fs::write(dir.join("cli").join("r-interface.mjs"), "").unwrap();
			// built: a checkout beside r-object or on the PATH counts only with a native build
			std::fs::create_dir_all(dir.join(".cache").join("native-app")).unwrap();
			std::fs::write(dir.join(".cache").join("native-app").join("manifest.json"), "{}").unwrap();
			// (as r-interface names itself: the temporary folder is behind a symbolic link on macOS)
			named(&dir)
		};
		let env_r_object = make("from-r-object-r-interface");
		let env_home = make("from-r-interface-home");
		let parent = root.join("workspace");
		let checkout = parent.join("r-object");
		std::fs::create_dir_all(&checkout).unwrap();
		let sibling = make("workspace/r-interface");
		let on_path = make("from-path");
		let path_env = std::env::join_paths([on_path.join("cli")]).unwrap();

		// R_OBJECT_R_INTERFACE wins over R_INTERFACE_HOME, sibling, and PATH
		assert_eq!(locate_with_diagnosed(Some(env_r_object.as_os_str().to_os_string()), Some(env_home.as_os_str().to_os_string()), Some(checkout.clone()), Some(path_env.clone()), None), Ok(Some(Installation::checkout(env_r_object.clone()))));
		// R_INTERFACE_HOME works when R_OBJECT_R_INTERFACE is unset (directory or direct cli/r-interface.mjs path)
		assert_eq!(locate_with_diagnosed(None, Some(env_home.as_os_str().to_os_string()), Some(checkout.clone()), Some(path_env.clone()), None), Ok(Some(Installation::checkout(env_home.clone()))));
		assert_eq!(locate_with_diagnosed(None, Some(env_home.join("cli").join("r-interface.mjs").into_os_string()), None, None, None), Ok(Some(Installation::checkout(env_home.clone()))));
		// Explicit stale/invalid R_OBJECT_R_INTERFACE must error loudly and NOT silently fall through to R_INTERFACE_HOME, sibling, or PATH
		let missing = root.join("missing");
		let err = locate_with_diagnosed(Some(missing.clone().into_os_string()), Some(env_home.as_os_str().to_os_string()), Some(checkout.clone()), Some(path_env.clone()), None).expect_err("stale R_OBJECT_R_INTERFACE must error");
		assert!(err.contains("R_OBJECT_R_INTERFACE") && err.contains("neither an r-interface program nor an r-interface checkout"), "unexpected stale R_OBJECT_R_INTERFACE error: {err}");
		// Sibling beside checkout wins over PATH when env vars are unset
		let found_sibling = locate_with_diagnosed(None, None, Some(checkout), Some(path_env.clone()), None).unwrap().unwrap();
		assert_eq!(found_sibling.canonicalize().unwrap(), sibling.canonicalize().unwrap());
		// PATH resolves an r-interface checkout when env vars and sibling are absent
		assert_eq!(locate_with_diagnosed(None, None, None, Some(path_env), None).unwrap().unwrap().canonicalize().unwrap(), on_path.canonicalize().unwrap());
		// Empty PATH segments (e.g. a trailing `;` / `:`) must never probe cwd (passed explicitly so parallel tests never mutate process cwd).
		let cli_cwd = on_path.join("cli");
		let sep = if cfg!(windows) { ";" } else { ":" };
		assert_eq!(locate_with_diagnosed(None, None, None, Some(std::ffi::OsString::from(format!("{sep}{sep}"))), Some(&cli_cwd)), Ok(None), "empty PATH segments must not match an r-interface checkout in cwd");
		// Explicit `.` relative segment resolves against the provided cwd (proving empty segments were skipped, not the cwd lookup).
		assert_eq!(
			locate_with_diagnosed(None, None, None, Some(std::ffi::OsString::from(".")), Some(&cli_cwd)).unwrap().unwrap().canonicalize().unwrap(),
			on_path.canonicalize().unwrap()
		);
		// None when nothing provides r-interface
		assert_eq!(locate_with_diagnosed(None, None, None, None, None), Ok(None));

	}

	/// The release program draws where no checkout is found: the one R_OBJECT_R_INTERFACE names (a path, or a name on the PATH),
	/// else the first on the PATH, after every checkout there.
	#[test]
	fn locate_falls_back_to_the_release_program() {
		let fixture = FixtureState::new("r-interface-program");
		let root = fixture.path();
		let file = if cfg!(windows) { "r-interface.exe" } else { "r-interface" };
		let program = |folder: &str| {
			let dir = root.join(folder);
			std::fs::create_dir_all(&dir).unwrap();
			std::fs::write(dir.join(file), "").unwrap();
			plain(&dir.join(file))
		};
		let checkout = |folder: &str| {
			let cli = root.join(folder).join("cli");
			std::fs::create_dir_all(&cli).unwrap();
			std::fs::write(cli.join("r-interface.mjs"), "").unwrap();
			named(&root.join(folder))
		};
		let (installed, first, second) = (program("installed"), program("first"), program("second"));
		// a folder of that name is not the program
		std::fs::create_dir_all(root.join("folder").join(file)).unwrap();
		let path = std::env::join_paths([root.join("folder"), root.join("first"), root.join("second")]).unwrap();
		let found = |path: &Path| Ok(Some(Installation::program(path.to_path_buf(), None)));

		// named: a path before the PATH's, a bare name on the PATH, a relative path from the caller's folder
		assert_eq!(locate_with_diagnosed(Some(installed.clone().into_os_string()), None, None, Some(path.clone()), None), found(&installed));
		assert_eq!(locate_with_diagnosed(Some("r-interface".into()), None, None, Some(path.clone()), None), found(&first));
		let here = locate_with_diagnosed(Some(Path::new("second").join(file).into_os_string()), None, None, None, Some(root)).unwrap().unwrap();
		assert_eq!(here, Installation::program(second, Some(root)));
		// it is started in the folder it was found for, or where this process works when that one is gone
		assert_eq!(here.command().get_current_dir(), Some(plain(root).as_path()));
		assert_eq!(Installation::program(first.clone(), Some(&root.join("gone"))).command().get_current_dir(), None);
		// a script outside a checkout, and a folder without one, are neither
		std::fs::write(root.join("r-interface.mjs"), "").unwrap();
		for neither in [root.join("r-interface.mjs"), root.join("folder"), root.join("missing")] {
			let error = locate_with_diagnosed(Some(neither.into_os_string()), None, None, Some(path.clone()), None).unwrap_err();
			assert!(error.starts_with("R_OBJECT_R_INTERFACE points at ") && error.contains("neither an r-interface program nor an r-interface checkout"), "{error}");
		}

		// nothing named: the first on the PATH
		assert_eq!(locate_with_diagnosed(None, Some(root.join("missing").into_os_string()), Some(root.join("missing")), Some(path.clone()), None), found(&first));
		// a checkout wins: R_INTERFACE_HOME's, the one beside r-object's, and one on the PATH behind the program
		let at_home = checkout("home");
		assert_eq!(locate_with_diagnosed(None, Some(at_home.clone().into_os_string()), None, Some(path.clone()), None), Ok(Some(Installation::checkout(at_home))));
		// a checkout found without being named counts once it has a native build: an unbuilt one beside r-object would
		// build itself on first use, so the program on the PATH draws instead
		let beside = checkout("workspace/r-interface");
		std::fs::create_dir_all(root.join("workspace").join("r-object")).unwrap();
		assert_eq!(locate_with_diagnosed(None, None, Some(root.join("workspace").join("r-object")), Some(path.clone()), None), found(&first));
		let build = |checkout: &Path| {
			std::fs::create_dir_all(checkout.join(".cache").join("native-app")).unwrap();
			std::fs::write(checkout.join(".cache").join("native-app").join("manifest.json"), r#"{"buildFingerprint":"0123456789abcdef"}"#).unwrap();
		};
		build(&beside);
		assert_eq!(locate_with_diagnosed(None, None, Some(root.join("workspace").join("r-object")), Some(path.clone()), None), Ok(Some(Installation::checkout(beside))));
		let on_path = checkout("behind");
		let unbuilt_behind = std::env::join_paths(std::env::split_paths(&path).chain([on_path.join("cli")])).unwrap();
		assert_eq!(locate_with_diagnosed(None, None, None, Some(unbuilt_behind), None), found(&first), "an unbuilt checkout on the PATH is passed over");
		build(&on_path);
		let behind = std::env::join_paths(std::env::split_paths(&path).chain([on_path.join("cli")])).unwrap();
		let wins = locate_with_diagnosed(None, None, None, Some(behind), None).unwrap().unwrap();
		assert!(!wins.is_program() && wins.canonicalize().unwrap() == on_path.canonicalize().unwrap(), "{wins:?}");

	}

	/// The program takes what Node takes but for the name of its output directory, and no option only Node knows.
	#[test]
	fn the_program_is_asked_for_what_node_is() {
		let (model, empty, out) = (Path::new("atlas.rbxm"), Path::new("project"), Path::new("out"));
		let arguments = |atlas: &Atlas| {
			let mut command = Command::new("r-interface");
			draw_arguments(&mut command, atlas);
			command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ")
		};
		let atlas = Atlas { model, viewport: "64x40".into(), scale: "6".into(), glyph_scale: Some("1".into()), empty, out, offline: true, play: None };
		assert_eq!(arguments(&atlas), "render --model atlas.rbxm --viewport 64x40 --scale 6 --glyph-scale 1 --time 0 --background transparent --roots project --no-snapshots --offline");
		let run = Atlas { glyph_scale: None, offline: false, play: Some(Play { device: "desktop", sequence: Some(Sequence { frames: 40, images: false }) }), ..atlas };
		assert_eq!(
			arguments(&run),
			"sequence --fixture atlas.rbxm --viewport 64x40 --scale 6 --background transparent --mode play --device desktop --roots project --no-snapshots --from 1 --fps 60 --no-video --frames 40 --no-png"
		);
	}
