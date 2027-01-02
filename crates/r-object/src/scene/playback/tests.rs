	use super::*;

	/// A part that only moves keeps its rotation between two keys to the last bit: exact quarter turns, and those off by the rounding of a
	/// sine or cosine.
	#[test]
	fn a_motion_without_a_turn_keeps_its_rotation_exactly() {
		for lean in [0.0f32, -4.371139e-8] {
			let quarter = glam::Mat3A::from_cols_array(&[1.0, 0.0, 0.0, 0.0, lean, 1.0, 0.0, -1.0, lean]);
			let at = |x: f32| Affine3A { matrix3: quarter, translation: glam::Vec3A::new(x, 0.0, 0.0) };
			assert_eq!(between(&at(1.0), &at(3.0), 0.5), at(2.0), "{lean}");
		}
	}

	/// Client 0.751 at level 3, which makes room for 3,600 particles: a crowd of fifty streams beside one, what each asks for and its
	/// distance (notes/cost.md "Effects").
	#[test]
	fn a_full_level_thins_the_far_streams_most() {
		let kept = |streams: [(f64, f32); 2]| {
			let at_camera = StreamShare { room: 3_600.0 }.at_camera(&streams);
			streams.map(|(_, distance)| StreamShare::at(at_camera, distance))
		};
		let near = |found: f64, read: f64| assert!((found / read - 1.0).abs() < 0.03, "{found} against {read}");
		// what one keeps against the crowd at 40 studs
		for (distance, read) in [(5.0, 1.051), (20.0, 1.03), (40.0, 1.0), (60.0, 0.963), (100.0, 0.902), (200.0, 0.609), (260.0, 0.437), (300.0, 0.32), (340.0, 0.206), (380.0, 0.088)] {
			let [crowd, one] = kept([(12_000.0, 40.0), (1_200.0, distance)]);
			near(one / crowd, read);
			near(12_000.0 * crowd + 1_200.0 * one, 3_600.0);
		}
		assert_eq!(kept([(12_000.0, 40.0), (1_200.0, 600.0)])[1], 0.02);
		// all there is room for, and the crowd far off that gets what the near one leaves
		assert_eq!(kept([(2_400.0, 300.0), (1_200.0, 40.0)]), [1.0; 2]);
		for (asked, read) in [(3_000.0, 0.812), (3_600.0, 0.67), (4_800.0, 0.505)] {
			let [crowd, one] = kept([(asked, 300.0), (1_200.0, 40.0)]);
			assert_eq!(one, 1.0);
			near(crowd, read);
		}
		near(kept([(100_000.0, 40.0), (2_000.0, 40.0)])[0], 0.094);
	}

	/// The document that `cost` places its views by and hands to Studio is the one it counts: a part stands where the playback has put it
	/// at its moment, and a recording's SpecialMesh keeps its MeshType.
	#[test]
	fn a_document_at_a_playbacks_moment_is_what_is_drawn() {
		use crate::scene::Geometry;
		use crate::scene::extract::{extract, mesh_type};
		let xml = br#"<roblox version="4"><Item class="Model" referent="M"><Properties><string name="Name">Rig</string></Properties><Item class="Part" referent="P"><Properties><string name="Name">P</string><CoordinateFrame name="CFrame"><X>0</X><Y>0</Y><Z>0</Z><R00>1</R00><R01>0</R01><R02>0</R02><R10>0</R10><R11>1</R11><R12>0</R12><R20>0</R20><R21>0</R21><R22>1</R22></CoordinateFrame></Properties><Item class="SpecialMesh" referent="S"><Properties><token name="MeshType">3</token><Content name="TextureId"><url>rbxassetid://1</url></Content></Properties></Item></Item><Item class="Part" referent="Q"><Properties><string name="Name">Q</string></Properties></Item></Item></roblox>"#;
		let read = |playback: Option<&Playback>, select: Option<&str>| {
			let scene = extract(&Playback::document_at(xml, select, playback).unwrap());
			let Geometry::Special { mesh_type, .. } = scene.parts[0].geometry else { panic!("P has a SpecialMesh") };
			(scene.parts.len(), scene.parts[0].cframe.translation.x, mesh_type)
		};
		assert_eq!(read(None, None), (2, 0.0, mesh_type::FILE_MESH));
		assert_eq!(read(None, Some("Rig.P")), (1, 0.0, mesh_type::FILE_MESH));
		for (time, x) in [(0.5, 0.0), (2.0, 30.0)] {
			for (play, kind) in [(false, mesh_type::FILE_MESH), (true, mesh_type::SPHERE)] {
				let playback: Playback = serde_json::from_value(serde_json::json!({"play": play, "time": time, "actions": [{"at": 1, "target": "Rig.P", "set": {"Position": [30, 0, 0]}}]})).unwrap();
				assert_eq!(read(Some(&playback), None), (2, x, kind), "play {play} at {time}");
			}
		}
	}

	#[test]
	fn easing_matches_tweenservice() {
		assert_eq!(ease(0.5, None, None), 0.5);
		assert!((ease(0.5, Some("Quad"), Some("In")) - 0.25).abs() < 1e-6);
		assert!((ease(0.5, Some("Quad"), Some("Out")) - 0.75).abs() < 1e-6);
		assert!((ease(0.25, Some("Cubic"), Some("InOut")) - 0.0625).abs() < 1e-6);
		assert!((ease(1.0, Some("Elastic"), Some("Out")) - 1.0).abs() < 1e-6);
	}

	/// TweenService:GetValue measured in Studio 0.750 (edit mode).
	#[test]
	fn easing_matches_studio_getvalue() {
		const AT: [f32; 21] = [0.025, 0.05, 0.1, 0.15, 0.2, 0.25, 0.3, 0.35, 0.4, 0.45, 0.5, 0.55, 0.6, 0.65, 0.7, 0.75, 0.8, 0.85, 0.9, 0.95, 0.975];
		let elastic: [(&str, [f32; 21]); 3] = [
			("In", [0.000567, 0.001178, 0.001740, 0.000217, -0.003160, -0.005104, -0.001222, 0.008401, 0.014860, 0.005158, -0.022097, -0.042973, -0.019314, 0.057404, 0.123461, 0.067650, -0.146946, -0.352464, -0.226995, 0.369462, 0.733679]),
			("Out", [0.266321, 0.630538, 1.226995, 1.352463, 1.146946, 0.932351, 0.876539, 0.942596, 1.019314, 1.042973, 1.022097, 0.994842, 0.985140, 0.991599, 1.001222, 1.005104, 1.00316, 0.999783, 0.998260, 0.998822, 0.999433]),
			("InOut", [0.000589, 0.000870, -0.001580, -0.000611, 0.007430, -0.011049, -0.009657, 0.061731, -0.073473, -0.113498, 0.500000, 1.113498, 1.073473, 0.938269, 1.009657, 1.011049, 0.992570, 1.000611, 1.00158, 0.999130, 0.999411]),
		];
		for (direction, values) in elastic {
			for (t, expected) in AT.into_iter().zip(values) {
				let got = ease(t, Some("Elastic"), Some(direction));
				assert!((got - expected).abs() < 1e-5, "Elastic {direction} at {t}: {got}, Studio {expected}");
			}
		}
		// (style, [In, Out, InOut] at 0.3 and 0.7)
		let others: [(&str, [[f32; 2]; 3]); 8] = [
			("Back", [[-0.0802, 0.092868], [0.907132, 1.0802], [-0.014514, 1.014514]]),
			("Bounce", [[0.069375, 0.319375], [0.680625, 0.930625], [0.045, 0.955]]),
			("Sine", [[0.108993, 0.546009], [0.453991, 0.891007], [0.206107, 0.793893]]),
			("Quad", [[0.09, 0.49], [0.51, 0.91], [0.18, 0.82]]),
			("Quart", [[0.0081, 0.2401], [0.7599, 0.9919], [0.0648, 0.9352]]),
			("Quint", [[0.00243, 0.16807], [0.83193, 0.99757], [0.03888, 0.96112]]),
			("Exponential", [[0.0078125, 0.125], [0.875, 0.9921875], [0.03125, 0.96875]]),
			("Circular", [[0.046061, 0.285857], [0.714143, 0.953939], [0.1, 0.9]]),
		];
		for (style, rows) in others {
			for (direction, values) in ["In", "Out", "InOut"].into_iter().zip(rows) {
				for (t, expected) in [0.3, 0.7].into_iter().zip(values) {
					let got = ease(t, Some(style), Some(direction));
					assert!((got - expected).abs() < 1e-5, "{style} {direction} at {t}: {got}, Studio {expected}");
				}
			}
		}
	}

	#[test]
	fn particle_time_follows_timescale() {
		let timeline = Timeline { time_scale: vec![(0.0, 1.0), (1.0, 0.5), (2.0, 0.0)], ..Default::default() };
		assert!((timeline.particle_time(0.0, 0.5) - 0.5).abs() < 1e-6);
		assert!((timeline.particle_time(0.0, 1.5) - 1.25).abs() < 1e-6);
		assert!((timeline.particle_time(0.0, 5.0) - 1.5).abs() < 1e-6);
	}

	#[test]
	fn sequences_and_ranges_play_back() {
		use rbx_dom_weak::types::{ColorSequence, NumberRange, NumberSequence};
		let existing: Variant = NumberSequence { keypoints: vec![] }.into();
		let Variant::NumberSequence(sequence) = variant(&serde_json::json!([[0, 1, 0], [1, 2, 0.5]]), Some(&existing)).unwrap() else {
			panic!("not a NumberSequence");
		};
		assert_eq!(sequence.keypoints.len(), 2);
		assert_eq!(sequence.keypoints[1].envelope, 0.5);
		let existing: Variant = ColorSequence { keypoints: vec![] }.into();
		let Variant::ColorSequence(colors) = variant(&serde_json::json!([[0, 1, 0, 0], [1, 0, 0, 1]]), Some(&existing)).unwrap() else {
			panic!("not a ColorSequence");
		};
		assert_eq!(colors.keypoints[1].color.b, 1.0);
		let existing: Variant = NumberRange::new(0.0, 0.0).into();
		assert_eq!(variant(&serde_json::json!([2, 3]), Some(&existing)).unwrap(), NumberRange::new(2.0, 3.0).into());
		// sequences of one shape tween key by key
		assert_eq!(lerp_value(&serde_json::json!([[0, 1, 0]]), &serde_json::json!([[0, 3, 0]]), 0.5), serde_json::json!([[0.0, 2.0, 0.0]]));
	}

	#[test]
	fn gui_values_play_back() {
		use rbx_dom_weak::types::{Rect, UDim, UDim2, Vector2};
		let existing: Variant = UDim2::new(UDim::new(0.0, 0), UDim::new(0.0, 0)).into();
		assert_eq!(variant(&serde_json::json!([0.5, 10, 1, -4.6]), Some(&existing)).unwrap(), UDim2::new(UDim::new(0.5, 10), UDim::new(1.0, -5)).into());
		let existing: Variant = UDim::new(0.0, 0).into();
		assert_eq!(variant(&serde_json::json!([1, 0]), Some(&existing)).unwrap(), UDim::new(1.0, 0).into());
		let existing: Variant = Rect::new(Vector2::new(0.0, 0.0), Vector2::new(0.0, 0.0)).into();
		assert_eq!(variant(&serde_json::json!([1, 2, 3, 4]), Some(&existing)).unwrap(), Rect::new(Vector2::new(1.0, 2.0), Vector2::new(3.0, 4.0)).into());
		// a UDim2 tweens component by component from its value in the file
		let dom = rbx_dom_weak::WeakDom::new(rbx_dom_weak::InstanceBuilder::new("ImageLabel").with_property("Size", UDim2::new(UDim::new(0.2, 4), UDim::new(0.2, 4))));
		assert_eq!(authored(dom.root(), "Size"), Some(serde_json::json!([0.2f32, 4, 0.2f32, 4])));
		assert_eq!(lerp_value(&serde_json::json!([0.0, 0, 0.0, 0]), &serde_json::json!([1.0, 10, 1.0, 10]), 0.5), serde_json::json!([0.5, 5.0, 0.5, 5.0]));
	}

	/// A recording says the device its client ran on in its summary.json (a client profile's `device.kind`); the playback is
	/// read with it, for the pieces of Roblox's own GUI a touch screen or a gamepad shows.
	#[test]
	fn a_recordings_device_is_read_from_its_summary() {
		use super::super::chrome::Device;
		let folder = std::env::temp_dir().join(format!("r-object-device-{}", std::process::id()));
		std::fs::create_dir_all(&folder).unwrap();
		std::fs::write(folder.join("playback.json"), br#"{"play": true, "actions": []}"#).unwrap();
		for (summary, device) in [
			(None, Device::Desktop),
			(Some(r#"{"clientProfile": {"profile": {"device": {"kind": "touch"}}}}"#), Device::Touch),
			(Some(r#"{"clientProfile": {"profile": {"device": {"kind": "gamepad"}}}}"#), Device::Gamepad),
			(Some(r#"{"frames": 3}"#), Device::Desktop),
			(Some("not json"), Device::Desktop),
		] {
			match summary {
				Some(text) => std::fs::write(folder.join("summary.json"), text).unwrap(),
				None => {
					let _ = std::fs::remove_file(folder.join("summary.json"));
				}
			}
			let playback = Playback::load_file(&folder.join("playback.json")).unwrap();
			assert_eq!(playback.resolve_at(&crate::scene::build::ModelBuilder::new("Scene").into_document(), 0.0).unwrap().device(), device, "{summary:?}");
		}
		let _ = std::fs::remove_dir_all(&folder);
	}

	#[test]
	fn a_property_keeps_its_type() {
		use rbx_dom_weak::types::{CFrame, EnumItem, UDim, UDim2, Vector3};
		// text, a number, three numbers or a bool is no UDim2: an error naming the forms it takes
		let size: Variant = UDim2::new(UDim::new(0.0, 0), UDim::new(0.0, 0)).into();
		let error = |value: serde_json::Value, existing: &Variant| variant(&value, Some(existing)).err().map(|error| error.to_string()).unwrap_or_default();
		assert_eq!(error(serde_json::json!("[0.3,0,0.3"), &size), "\"[0.3,0,0.3\" is not a UDim2 ([xScale, xOffset, yScale, yOffset])");
		assert_eq!(error(serde_json::json!(0.3), &size), "0.3 is not a UDim2 ([xScale, xOffset, yScale, yOffset])");
		assert_eq!(error(serde_json::json!([0.3, 0, 0.3]), &size), "[0.3,0,0.3] is not a UDim2 ([xScale, xOffset, yScale, yOffset])");
		assert_eq!(error(serde_json::json!(true), &Variant::Float32(0.0)), "true is not a number");
		// a team's colour, as a client's recording writes it (its Color3) or a BrickColor's number
		use rbx_dom_weak::types::BrickColor;
		let brick = Variant::BrickColor(BrickColor::MediumStoneGrey);
		let converted = |value: serde_json::Value| match variant(&value, Some(&brick)).unwrap() {
			Variant::BrickColor(color) => color,
			other => panic!("{other:?}"),
		};
		assert_eq!(converted(serde_json::json!([0.76863, 0.15686, 0.1098])), BrickColor::BrightRed);
		assert_eq!(converted(serde_json::json!([0.05098, 0.41176, 0.67451])), BrickColor::BrightBlue);
		assert_eq!(converted(serde_json::json!(23)), BrickColor::BrightBlue);
		assert!(error(serde_json::json!(99999), &brick).contains("not a BrickColor number"), "{}", error(serde_json::json!(99999), &brick));
		assert_eq!(error(serde_json::json!("Neon"), &rbx_dom_weak::types::Enum::from_u32(256).into()), "\"Neon\" is not an enum (its item's number)");
		assert_eq!(error(serde_json::json!(1), &Vector3::new(0.0, 0.0, 0.0).into()), "1 is not a Vector3 ([x, y, z])");
		assert_eq!(error(serde_json::json!([1, 2, 3, 4]), &Vector3::new(0.0, 0.0, 0.0).into()), "[1,2,3,4] is not a Vector3 ([x, y, z])");
		assert_eq!(error(serde_json::json!([1]), &Variant::String(String::new())), "[1] is not text");
		// what each type takes still converts: a number given to text is its digits, as Luau writes
		// it; an enum item keeps its enum; a model's pivot is an optional CFrame
		assert_eq!(variant(&serde_json::json!(5.0), Some(&Variant::String(String::new()))).unwrap(), Variant::String("5".into()));
		assert_eq!(variant(&serde_json::json!(0.25), Some(&Variant::String(String::new()))).unwrap(), Variant::String("0.25".into()));
		let item: Variant = EnumItem { ty: "Material".into(), value: 256 }.into();
		assert_eq!(variant(&serde_json::json!(288), Some(&item)).unwrap(), EnumItem { ty: "Material".into(), value: 288 }.into());
		let pivot = variant(&cframe_json(Affine3A::from_translation(Vec3::new(1.0, 2.0, 3.0))), Some(&Variant::OptionalCFrame(None))).unwrap();
		assert!(matches!(&pivot, Variant::OptionalCFrame(Some(CFrame { position, .. })) if *position == Vector3::new(1.0, 2.0, 3.0)), "{pivot:?}");
		// with nothing to go by (a property no class gives), as before
		assert_eq!(variant(&serde_json::json!("big"), None).unwrap(), Variant::String("big".into()));
	}

	#[test]
	fn a_font_face_set_is_a_font() {
		use rbx_dom_weak::types::{Font, FontStyle, FontWeight};
		// as r-engine records a FontFace change: the family, the Enum.FontWeight and Enum.FontStyle values
		let existing: Variant = Font::new("rbxasset://fonts/families/SourceSansPro.json", FontWeight::Regular, FontStyle::Normal).into();
		let set = serde_json::json!({"family": "rbxasset://fonts/families/PressStart2P.json", "weight": 700, "style": 1});
		let expected = Font { family: "rbxasset://fonts/families/PressStart2P.json".into(), weight: FontWeight::Bold, style: FontStyle::Italic, cached_face_id: None };
		assert_eq!(variant(&set, Some(&existing)).unwrap(), Variant::Font(expected));
		// a weight or style Roblox has not, or no family, names the form a Font takes
		let error = |value: serde_json::Value| variant(&value, Some(&existing)).err().map(|error| error.to_string()).unwrap_or_default();
		let form = "is not a Font ({\"family\": URI, \"weight\": 100 to 900, \"style\": 0 or 1})";
		assert!(error(serde_json::json!({"family": "a.json", "weight": 450, "style": 0})).ends_with(form));
		assert!(error(serde_json::json!({"family": "a.json", "weight": 400, "style": 2})).ends_with(form));
		assert!(error(serde_json::json!({"weight": 400, "style": 0})).ends_with(form));
	}

	/// An effect as effect bundles carry one: a part with a PointLight and an emitter, and a
	/// ColorCorrection its code parents into Lighting; given r-object's default Lighting.
	fn effect() -> Document {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		let mut model = ModelBuilder::new("Hit");
		let core = model.part(&PartSpec { name: "Core".into(), ..PartSpec::default() });
		model.child(core, InstanceBuilder::new("PointLight").with_property("Brightness", 6.0f32));
		let attachment = model.child(core, InstanceBuilder::new("Attachment"));
		model.child(attachment, InstanceBuilder::new("ParticleEmitter").with_name("Burst").with_property("Rate", 20.0f32));
		let root = model.model;
		model.child(root, InstanceBuilder::new("ColorCorrectionEffect").with_name("Impact").with_property("Contrast", 1.0f32));
		let mut document = model.into_document();
		document.give_lighting(None);
		document
	}

	fn number(document: &Document, path: &str, property: &str) -> f32 {
		let referent = resolve(document, path).unwrap()[0];
		props::f32(document.dom.get_by_ref(referent).unwrap(), property, f32::NAN)
	}

	/// `playback`'s state at `time` applied to `document`.
	fn state_at(playback: &Playback, document: &mut Document, time: f32) -> Undo {
		let playback = Playback { time, ..playback.clone() };
		playback.resolve(document).unwrap().apply_state(document).unwrap()
	}

	/// ClockTime and TimeOfDay are one time, and the later write counts. The values are Studio's (0.751): a
	/// ClockTime outside the day becomes 0, on a tween's way too, and a TimeOfDay goes round.
	#[test]
	fn clock_time_and_time_of_day_are_one_time() {
		use rbx_dom_weak::{InstanceBuilder, WeakDom};
		let place = |property: &str, value: Variant| Document::new(WeakDom::new(InstanceBuilder::new("DataModel").with_child(InstanceBuilder::new("Lighting").with_property(property, value))));
		let hours = |document: &mut Document, playback: &Playback, at: f32| {
			let undo = state_at(playback, document, at);
			let hours = crate::scene::extract::environment(document).unwrap().clock_time;
			undo.restore(document);
			hours
		};
		// a set, a tween to it and a key
		let time_forms = |name: &str, value: &str| -> [Playback; 3] {
			[
				format!(r#"{{"actions":[{{"at":0,"target":"Lighting","set":{{"{name}":{value}}}}}]}}"#),
				format!(r#"{{"tweens":[{{"at":0,"target":"Lighting","property":"{name}","to":{value},"duration":1}}]}}"#),
				format!(r#"{{"tweens":[{{"target":"Lighting","property":"{name}","keys":[{{"at":0,"value":{value}}}]}}]}}"#),
			].map(|text| serde_json::from_str(&text).unwrap())
		};
		// a file that holds neither name starts from the hour it is drawn with
		let mut bare = Document::new(WeakDom::new(InstanceBuilder::new("DataModel").with_child(InstanceBuilder::new("Lighting"))));
		for name in ["ClockTime", "TimeOfDay"] {
			let later = Playback { actions: vec![spec::set(&format!("Lighting.{name}+=1")).unwrap()], ..Default::default() };
			assert_eq!(hours(&mut bare, &later, 0.5), 15.0, "{name}");
		}
		for (name, value) in [("TimeOfDay", Variant::String("14:00:00".into())), ("ClockTime", Variant::Float32(14.0))] {
			let mut document = place(name, value);
			let mut check = |sets: &[&str], tweens: &[&str], times: &[(f32, f32)]| {
				let playback = Playback { actions: sets.iter().map(|text| spec::set(text).unwrap()).collect(), tweens: tweens.iter().map(|text| spec::tween(text).unwrap()).collect(), ..Default::default() };
				for &(at, expected) in times {
					let found = hours(&mut document, &playback, at);
					assert!((found - expected).abs() < 1e-4, "{name} {sets:?} {tweens:?} at {at}: {found}, not {expected}");
				}
			};
			// (31 of a second's 60 steps at 0.5 s: a tween takes its first in the frame it is played in)
			check(&["Lighting.TimeOfDay=14:00:00"], &["Lighting.ClockTime=18@0+1:Linear"], &[(0.5, 14.0 + 4.0 * 31.0 / 60.0), (2.0, 18.0)]);
			check(&[], &["Lighting.TimeOfDay=18@0+1:Linear"], &[(0.5, 14.0 + 4.0 * 31.0 / 60.0), (2.0, 18.0)]);
			check(&["Lighting.TimeOfDay+=4@0.1", "Lighting.ClockTime+=1@0.2"], &[], &[(0.0, 14.0), (0.15, 18.0), (0.3, 19.0)]);
			check(&["Lighting.ClockTime=6", "Lighting.TimeOfDay=18:30:00@0.2", "Lighting.ClockTime=7@0.4"], &[], &[(0.1, 6.0), (0.3, 18.5), (0.5, 7.0)]);
			check(&["Lighting.TimeOfDay=18:00:00", "Lighting.TimeOfDay=initial@0.2"], &[], &[(0.1, 18.0), (0.3, 14.0)]);
			check(&["Lighting.TimeOfDay=22:00:00"], &["Lighting.ClockTime=26@0.1+1:Linear"], &[(0.0, 22.0), (0.35, 22.0 + 4.0 * 16.0 / 60.0), (0.9, 0.0), (2.0, 0.0)]);
			for (time, expected) in [("26", 0.0), ("24", 0.0), ("-1", 0.0), ("23.5", 23.5)] {
				check(&[&format!("Lighting.ClockTime={time}")], &[], &[(0.0, expected)]);
			}
			for (time, expected) in [("26:00:00", 2.0), ("24:00:00", 0.0), ("-1:00:00", 23.0), ("6:30", 6.5), ("07:15:30.5", 7.0 + 15.5 / 60.0)] {
				check(&[&format!("Lighting.TimeOfDay={time}")], &[], &[(0.0, expected)]);
			}
			for (written, value, time) in [("ClockTime", "\"nan\"", 20.0 + 2752.0 / 3600.0), ("ClockTime", "\"inf\"", 0.0), ("ClockTime", "1e9", 0.0), ("TimeOfDay", "18", 18.0), ("TimeOfDay", "26", 2.0), ("TimeOfDay", "18.5", 18.0 + 5.0 / 60.0), ("TimeOfDay", "\"25:61:61\"", 2.0 + 121.0 / 3600.0), ("TimeOfDay", "\"18:\"", 18.0)] {
				for playback in time_forms(written, value) {
					let found = hours(&mut document, &playback, 2.0);
					assert!((found - time).abs() < 1e-4, "{written} {value}: {found}");
				}
			}
			for (written, value, message) in [
				("ClockTime", r#""noon""#, "\"noon\" is not a number"),
				("ClockTime", r#""18:00:00""#, "\"18:00:00\" is not a number"),
				("ClockTime", r#""""#, "\"\" is not a number"),
				("ClockTime", "true", "true is not a number"),
				("ClockTime", "[18]", "[18] is not a number"),
				("ClockTime", r#"{"foo":1}"#, "{\"foo\":1} is not a number"),
				("TimeOfDay", r#"{"add":"x"}"#, "{\"add\":\"x\"} is not a number"),
				("ClockTime", r#"{"add":"x"}"#, "{\"add\":\"x\"} is not a number"),
				("TimeOfDay", r#""noon""#, "\"noon\" is not a time (\"18:00:00\")"),
				("TimeOfDay", r#""""#, "\"\" is not a time (\"18:00:00\")"),
				("TimeOfDay", "true", "true is not text"),
				("TimeOfDay", "[18]", "[18] is not text"),
				("TimeOfDay", r#"{"foo":1}"#, "{\"foo\":1} is not text"),
			] {
				for playback in time_forms(written, value) {
					let error = format!("{:#}", playback.resolve_at(&document, 0.5).err().expect(value));
					assert_eq!(error, format!("playback: Lighting.{written}: {message}"));
				}
			}
		}
	}

	/// `{"initial": true}` leaves the picture as it is, whatever the file leaves out: what a playback starts from is what is
	/// drawn, for every property of the classes drawn in the world.
	#[test]
	fn a_property_the_file_leaves_out_starts_from_what_is_drawn() {
		use rbx_dom_weak::{InstanceBuilder, WeakDom};
		let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
		let mut paths: Vec<(String, Ref)> = Vec::new();
		let mut add = |dom: &mut WeakDom, parent: Option<usize>, class: &str| {
			let (path, parent) = parent.map_or((class.to_string(), dom.root_ref()), |parent| (format!("{}.{class}", paths[parent].0), paths[parent].1));
			paths.push((path, dom.insert(parent, InstanceBuilder::new(class).with_name(class))));
			paths.len() - 1
		};
		let lighting = add(&mut dom, None, "Lighting");
		for class in ["Sky", "Atmosphere", "BloomEffect", "BlurEffect", "ColorCorrectionEffect", "ColorGradingEffect", "DepthOfFieldEffect", "SunRaysEffect"] {
			add(&mut dom, Some(lighting), class);
		}
		let materials = add(&mut dom, None, "MaterialService");
		add(&mut dom, Some(materials), "MaterialVariant");
		let workspace = add(&mut dom, None, "Workspace");
		let terrain = add(&mut dom, Some(workspace), "Terrain");
		add(&mut dom, Some(terrain), "Clouds");
		for class in ["Camera", "Explosion", "WedgePart", "TrussPart"] {
			add(&mut dom, Some(workspace), class);
		}
		let mesh = add(&mut dom, Some(workspace), "MeshPart");
		add(&mut dom, Some(mesh), "SurfaceAppearance");
		let part = add(&mut dom, Some(workspace), "Part");
		for class in ["Decal", "Texture", "PointLight", "SpotLight", "SurfaceLight", "ParticleEmitter", "Fire", "Smoke", "Sparkles", "Highlight", "SelectionBox", "SpecialMesh", "Attachment", "Beam", "Trail"] {
			add(&mut dom, Some(part), class);
		}
		// what these need to be drawn at all
		let of = |name: &str| paths.iter().find(|(path, _)| path == &format!("Workspace.Part.{name}")).unwrap().1;
		let end = dom.insert(paths[part].1, InstanceBuilder::new("Attachment").with_name("End").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::X * 5.0))));
		for class in ["Beam", "Trail"] {
			for (name, value) in [("Attachment0", of("Attachment")), ("Attachment1", end)] {
				dom.get_by_ref_mut(of(class)).unwrap().properties.insert(name.into(), Variant::Ref(value));
			}
		}
		dom.get_by_ref_mut(of("SelectionBox")).unwrap().properties.insert("Adornee".into(), Variant::Ref(paths[part].1));
		let mut document = Document::new(dom);
		let drawn = |document: &mut Document, playback: &Playback| {
			let resolved = playback.resolve_at(document, 0.5).unwrap();
			let undo = resolved.apply_state(document).unwrap();
			let mut scene = crate::scene::extract::extract(document);
			resolved.apply_history(document, &mut scene);
			let environment = crate::scene::extract::environment(document);
			undo.restore(document);
			let lineage: std::collections::BTreeMap<_, _> = std::mem::take(&mut scene.lineage).into_iter().collect();
			format!("{scene:?} {lineage:?} {environment:?}")
		};
		let plain = drawn(&mut document, &Playback::default());
		let database = props::database();
		let mut changed = Vec::new();
		for (path, referent) in &paths {
			let class = &database.classes[path.rsplit('.').next().unwrap()];
			for name in database.superclasses_iter(class).flat_map(|class| class.properties.keys()) {
				if props::is_reference(document.dom.get_by_ref(*referent).unwrap(), name) {
					continue;
				}
				let set = [(name.to_string(), serde_json::json!({"initial": true}))].into();
				if drawn(&mut document, &Playback { actions: vec![Action { target: path.clone(), set, ..Default::default() }], ..Default::default() }) != plain {
					changed.push(format!("{path}.{name}"));
				}
			}
		}
		assert!(changed.is_empty(), "{changed:?}");
	}

	/// A recording whose playback writes a BodyColors draws each limb in its own Color, or, in the format before it held those, in the
	/// BodyColors' colour
	#[test]
	fn a_recordings_limbs_are_drawn_by_its_format() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		let mut model = ModelBuilder::new("Rig");
		let root = model.model;
		for name in ["Head", "Torso"] {
			model.part(&PartSpec { name: name.into(), color: [0, 0, 255], ..PartSpec::default() });
		}
		model.child(root, InstanceBuilder::new("Humanoid"));
		model.child(root, InstanceBuilder::new("BodyColors"));
		let document = model.into_document();
		let (blue, red, green, yellow) = (glam::Vec3::Z, glam::Vec3::X, glam::Vec3::Y, glam::Vec3::new(1.0, 1.0, 0.0));
		let shown = |mut recording: serde_json::Value, colors: &[(f32, glam::Vec3, glam::Vec3)]| {
			recording["actions"] = serde_json::json!([
				{"target": "Rig.BodyColors", "at": 1, "set": {"HeadColor3": [1, 0, 0], "TorsoColor3": [1, 0, 0]}},
				{"target": "Rig.Head", "at": 2, "set": {"Color": [0, 1, 0]}},
				{"target": "Rig.BodyColors", "at": 3, "set": {"TorsoColor3": [1, 1, 0]}}
			]);
			let playback: Playback = serde_json::from_value(recording.clone()).unwrap();
			let mut document = document.copy();
			playback.played_on(&mut document);
			for &(time, head, torso) in colors {
				let undo = state_at(&playback, &mut document, time);
				let scene = crate::scene::extract::extract(&document);
				let color = |name: &str| scene.parts.iter().find(|part| part.path.ends_with(name)).unwrap().color;
				assert_eq!((color("Head"), color("Torso")), (head, torso), "{recording} at {time}");
				undo.restore(&mut document);
			}
		};
		shown(serde_json::json!({ "play": true, "playbackVersion": 2 }), &[(0.0, blue, blue), (1.0, blue, blue), (2.0, green, blue), (3.0, green, blue)]);
		shown(serde_json::json!({ "play": true }), &[(1.0, red, red), (2.0, red, red), (3.0, red, yellow)]);
	}

	/// An overlay's format goes over the file's, and one that gives none leaves it
	#[test]
	fn an_overlays_format_goes_over_the_files() {
		let format = |version: Option<u32>| Playback { playback_version: version, ..Default::default() };
		for (file, overlay, resolved) in [(None, Some(2), Some(2)), (Some(2), None, Some(2)), (Some(2), Some(3), Some(3)), (Some(2), Some(1), Some(1)), (None, None, None)] {
			let playback = Playback::resolve_source(Some(&format(file)), None, Some(&format(overlay)), None).unwrap().unwrap();
			assert_eq!(playback.playback_version, resolved, "{file:?} under {overlay:?}");
		}
	}

	/// A recording that holds two colours of a limb at one moment draws the later one, whichever a BodyColors wrote
	#[test]
	fn a_recorded_limb_written_twice_at_once_draws_the_last_colour() {
		let mut model = crate::scene::build::ModelBuilder::new("Rig");
		let root = model.model;
		model.part(&crate::scene::build::PartSpec { name: "Head".into(), color: [0, 0, 255], ..Default::default() });
		model.child(root, rbx_dom_weak::InstanceBuilder::new("Humanoid"));
		model.child(root, rbx_dom_weak::InstanceBuilder::new("BodyColors"));
		let document = model.into_document();
		let head = |color: [i32; 3]| serde_json::json!({ "target": "Rig.Head", "at": 1, "set": { "Color": color } });
		let body = serde_json::json!({ "target": "Rig.BodyColors", "at": 1, "set": { "HeadColor3": [1, 0, 0] } });
		for (actions, last) in [(vec![head([0, 1, 0]), body.clone(), head([1, 0, 0])], glam::Vec3::X), (vec![body, head([1, 0, 0]), head([0, 1, 0])], glam::Vec3::Y)] {
			let playback: Playback = serde_json::from_value(serde_json::json!({ "play": true, "playbackVersion": 2, "actions": actions })).unwrap();
			let mut document = document.copy();
			playback.played_on(&mut document);
			state_at(&playback, &mut document, 1.0);
			assert_eq!(crate::scene::extract::extract(&document).parts[0].color, last);
		}
	}

	#[test]
	fn playback_limits_instance_field_of_view() {
		use crate::scene::build::ModelBuilder;
		use rbx_dom_weak::InstanceBuilder;
		let (class, property) = ("Camera", "FieldOfView");
		let mut model = ModelBuilder::new("Scene");
		model.child(model.model, InstanceBuilder::new(class).with_name("View").with_property(property, 40.0f32));
		let mut document = model.into_document();
		let values = serde_json::json!([130, {"add": -1}, 0.5, 70, "nan", "inf", "-inf"]);
		let actions = values.as_array().unwrap().iter().enumerate().map(|(i, value)| Action {
			at: i as f32,
			target: "Scene.View".into(),
			set: [(property.into(), value.clone())].into(),
			..Default::default()
		}).collect();
		let playback = Playback { actions, ..Default::default() };
		for (i, expected) in [120.0, 119.0, 1.0, 70.0, 70.0, 120.0, 1.0].into_iter().enumerate() {
			let time = i as f32;
			let undo = state_at(&playback, &mut document, time);
			assert_eq!(number(&document, "Scene.View", property), expected);
			undo.restore(&mut document);
		}
	}

	#[test]
	fn zoom_changes_start_at_the_last_written_field_of_view() {
		use crate::scene::build::ModelBuilder;
		use rbx_dom_weak::InstanceBuilder;

		let (class, property) = ("Camera", "FieldOfView");
		let mut model = ModelBuilder::new("Scene");
		model.child(model.model, InstanceBuilder::new(class).with_name("View").with_property(property, 130.0f32));
		let mut document = model.into_document();
		let mut playback: Playback = serde_json::from_value(serde_json::json!({
			"actions": [
				{"target":"Scene.View", "set":{(property):{"add":-20}}},
				{"target":"Scene.View", "at":2, "set":{(property):{"add":-1}}},
				{"target":"Scene.View", "at":4, "set":{(property):{"add":1}}}
			],
			"tweens": [
				{"target":"Scene.View", "property":property, "at":1, "to":130, "easing":"Linear", "duration":0.5},
				{"target":"Scene.View", "property":property, "at":3, "to":-10, "duration":0.5}
			]
		})).unwrap();
		for (time, expected) in [(0.0, 100.0), (1.0 + 14.0 / 60.0, 115.0), (1.4, 120.0), (2.0, 119.0), (3.5, 1.0), (4.0, 2.0)] {
			let undo = state_at(&playback, &mut document, time);
			assert!((number(&document, "Scene.View", property) - expected).abs() < 1e-3, "{property} at {time}");
			undo.restore(&mut document);
		}
		playback.actions.clear();
		playback.tweens = vec![Tween {
			target: "Scene.View".into(), property: property.into(),
			keys: vec![TweenKey { at: 0.0, value: 130.into(), ..Default::default() }, TweenKey { at: 1.0, value: (-10).into(), ..Default::default() }],
			..Default::default()
		}];
		for (time, expected) in [(0.0, 120.0), (0.5, 60.0), (1.0, 1.0)] {
			let undo = state_at(&playback, &mut document, time);
			assert_eq!(number(&document, "Scene.View", property), expected);
			undo.restore(&mut document);
		}
	}

	/// A ViewportFrame's CameraFieldOfView plays in radians, whatever a value is written in: r-engine 0.37.0 writes degrees, and 0 up to the
	/// frame that has its first CurrentCamera.
	#[test]
	fn a_viewport_frames_field_of_view_plays_in_radians() {
		use crate::scene::build::ModelBuilder;
		use rbx_dom_weak::InstanceBuilder;

		let shows = |name: &str, authored: f32, playback: serde_json::Value, degrees: &[(f32, f32)]| {
			let mut model = ModelBuilder::new("Scene");
			model.child(model.model, InstanceBuilder::new("ViewportFrame").with_name("View").with_property("CameraFieldOfView", authored));
			let (mut document, playback) = (model.into_document(), serde_json::from_value::<Playback>(playback).unwrap());
			for &(time, expected) in degrees {
				let undo = state_at(&playback, &mut document, time);
				let drawn = number(&document, "Scene.View", "CameraFieldOfView").to_degrees();
				assert!((drawn - expected).abs() < 1e-3, "{name}, {time} s: {drawn}, not {expected}");
				undo.restore(&mut document);
			}
		};
		let (target, property) = ("Scene.View", "CameraFieldOfView");
		let sets = serde_json::json!([130, {"add": -20}, 0.5, 70, "nan", "inf", "-inf", 0.6981317]);
		let actions: Vec<_> = sets.as_array().unwrap().iter().enumerate().map(|(at, set)| serde_json::json!({"target": target, "at": at, "set": {(property): set}})).collect();
		shows("sets", 40.0, serde_json::json!({"actions": actions}), &[(0.0, 120.0), (1.0, 100.0), (2.0, 0.5f32.to_degrees()), (3.0, 70.0), (4.0, 70.0), (5.0, 120.0), (6.0, 0.0), (7.0, 40.0)]);
		// (at its highest the curve is a tenth past its end)
		let tween = |to: f32| serde_json::json!({"tweens": [{"target": target, "property": property, "to": to, "easing": "Back", "direction": "Out", "duration": 1}]});
		for (name, from, to) in [("past the widest, radians", 0.6981317, 2.0943952), ("past the widest, degrees", 40.0, 120.0), ("past the widest, to degrees", 0.6981317, 120.0)] {
			shows(name, from, tween(to), &[(0.6, 120.0), (0.7, 120.0), (2.0, 120.0)]);
		}
		// below 0 on its way it keeps the least view, where 0 would be none
		let dips = serde_json::json!({"tweens": [{"target": target, "property": property, "to": 100, "easing": "Back", "direction": "In", "duration": 1}]});
		shows("below 0 on its way", 5f32.to_radians(), dips, &[(0.3, 1.0), (0.4, 1.0), (2.0, 100.0)]);
		// a file above the widest, tweens to above it and to below 0 (no view, at the end), and what is added after each
		let mixed = serde_json::json!({
			"actions": [
				{"target": target, "set": {(property): {"add": -20}}},
				{"target": target, "at": 2, "set": {(property): {"add": -3}}},
				{"target": target, "at": 4, "set": {(property): {"add": 5}}},
				{"target": target, "at": 5, "set": {(property): {"add": 1}}},
			],
			"tweens": [
				{"target": target, "property": property, "at": 1, "to": 130, "easing": "Linear", "duration": 0.5},
				{"target": target, "property": property, "at": 3, "to": -10, "duration": 0.5},
			],
		});
		shows("mixed", 130.0, mixed, &[(0.0, 100.0), (1.0 + 14.0 / 60.0, 115.0), (1.4, 120.0), (2.0, 117.0), (3.2, 117.0), (3.5, 0.0), (4.0, 5.0), (5.0, 5.0 + 1f32.to_degrees())]);
		let keys = |keys: serde_json::Value| {
			let keys: Vec<_> = keys.as_array().unwrap().iter().enumerate().map(|(at, value)| serde_json::json!({"at": at, "value": value})).collect();
			serde_json::json!({"tweens": [{"target": target, "property": property, "keys": keys}]})
		};
		shows("degrees to radians", 70.0, keys(serde_json::json!([40, 0.6981317, 60])), &[(0.0, 40.0), (0.5, 40.0), (1.0, 40.0), (1.5, 50.0), (2.0, 60.0)]);
		shows("a first camera", 0.0, keys(serde_json::json!([0, 40, 41, 0])), &[(0.0, 0.0), (0.5, 0.0), (0.9, 0.0), (1.0, 40.0), (1.5, 40.5), (2.5, 41.0), (3.0, 0.0)]);
		shows("a NaN between", 0.0, keys(serde_json::json!([40, "nan", 60])), &[(0.5, 45.0), (1.0, 50.0), (2.0, 60.0)]);
	}

	#[test]
	fn tweens_go_from_where_the_property_is() {
		let mut document = effect();
		// an attack's flash: exposure += 4 at 0.2 s, tweened back to what it was over 0.5 s (Quad, Out)
		let playback = Playback {
			actions: vec![spec::set("Lighting.ExposureCompensation+=4@0.2").unwrap()],
			tweens: vec![spec::tween("Lighting.ExposureCompensation=initial@0.2+0.5").unwrap()],
			..Default::default()
		};
		// (a tween takes its first step, 1/60 s, in the frame it is played in: 0.2 s draws it a step in)
		for (time, expected) in [(0.1, 0.0), (0.2, 4.0 * (1.0 - ease(1.0 / 30.0, Some("Quad"), Some("Out")))), (0.45, 4.0 * (1.0 - ease((0.45 - 11.0 / 60.0) / 0.5, Some("Quad"), Some("Out")))), (1.0, 0.0)] {
			let undo = state_at(&playback, &mut document, time);
			let value = number(&document, "Lighting", "ExposureCompensation");
			assert!((value - expected).abs() < 1e-4, "at {time} s: {value}, not {expected}");
			undo.restore(&mut document);
		}
		assert_eq!(number(&document, "Lighting", "ExposureCompensation"), 0.0, "put back");
		// a later tween takes over from what the one before drew in the frame before; a set while one runs is
		// lost
		let playback = Playback {
			actions: vec![spec::set("Lighting.Brightness=5@0.25").unwrap()],
			tweens: vec![spec::tween("Lighting.Brightness=0@0+1:Linear").unwrap(), spec::tween("Lighting.Brightness=4@0.5+0.5:Linear").unwrap()],
			..Default::default()
		};
		for (time, expected) in [(0.25, 2.0 * (1.0 - 16.0 / 60.0)), (0.5, 1.1), (0.75, 1.0 + 3.0 * (0.75 - 29.0 / 60.0) / 0.5), (2.0, 4.0)] {
			let undo = state_at(&playback, &mut document, time);
			assert!((number(&document, "Lighting", "Brightness") - expected).abs() < 1e-4, "at {time} s");
			undo.restore(&mut document);
		}
		// there and back, twice: the second from the frame the first ended in (59/60 s)
		let playback = Playback { tweens: vec![spec::tween("Lighting.Brightness=4@0+0.5:Linear:reverses:repeat=1").unwrap()], ..Default::default() };
		for (time, expected) in [(0.25, 2.0 + 2.0 * (16.0 / 60.0) / 0.5), (0.5, 2.0 + 2.0 * (2.0 - (31.0 / 60.0) / 0.5)), (0.75, 2.0 + 2.0 * (2.0 - (46.0 / 60.0) / 0.5)), (1.25, 2.0 + 2.0 * (1.25 - 59.0 / 60.0) / 0.5), (2.5, 2.0)] {
			let undo = state_at(&playback, &mut document, time);
			assert!((number(&document, "Lighting", "Brightness") - expected).abs() < 1e-4, "at {time} s");
			undo.restore(&mut document);
		}
	}

	/// A part's and an attachment's Position is their CFrame's place: a set or a tween of it moves them and leaves them turned
	/// as they are.
	#[test]
	fn a_position_moves_a_part_and_an_attachment() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		let turned = |x: f32, y: f32, z: f32| Affine3A::from_rotation_translation(Quat::from_rotation_y(0.7), Vec3::new(x, y, z));
		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Block".into(), cframe: turned(1.0, 2.0, 3.0), ..PartSpec::default() });
		model.child(part, rbx_dom_weak::InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(turned(0.0, 1.0, 0.0))));
		let mut document = model.into_document();
		let mut check = |actions: &[&str], tweens: &[&str], at: f32, path: &str, expected: Affine3A| {
			let playback = Playback { actions: actions.iter().map(|text| spec::set(text).unwrap()).collect(), tweens: tweens.iter().map(|text| spec::tween(text).unwrap()).collect(), ..Default::default() };
			let undo = state_at(&playback, &mut document, at);
			let found = props::cframe(document.dom.get_by_ref(resolve(&document, path).unwrap()[0]).unwrap(), "CFrame").unwrap();
			assert!(found.abs_diff_eq(expected, 1e-4), "{actions:?} {tweens:?} at {at} s: {found:?}, not {expected:?}");
			undo.restore(&mut document);
		};
		check(&["Fx.Block.Position=[5,8,0]"], &[], 0.0, "Fx.Block", turned(5.0, 8.0, 0.0));
		check(&["Fx.Block.Position+=[0,3,0]@0.1", "Fx.Block.Position+=[0,3,0]@0.2"], &[], 0.3, "Fx.Block", turned(1.0, 8.0, 3.0));
		check(&["Fx.Block.Position=[5,8,0]", "Fx.Block.Position=initial@0.2"], &[], 0.3, "Fx.Block", turned(1.0, 2.0, 3.0));
		check(&["Fx.Block.Tip.Position=[0,4,0]"], &[], 0.0, "Fx.Block.Tip", turned(0.0, 4.0, 0.0));
		// 31 of the 60 steps at 0.5 s: a tween takes its first in the frame it is played in
		check(&[], &["Fx.Block.Position=[1,8,3]@0+1:Linear"], 0.5, "Fx.Block", turned(1.0, 2.0 + 6.0 * 31.0 / 60.0, 3.0));
		check(&[], &["Fx.Block.Position=[1,8,3]@0+1:Linear"], 2.0, "Fx.Block", turned(1.0, 8.0, 3.0));
		let wrong = Playback { actions: vec![spec::set("Fx.Block.Position=5").unwrap()], ..Default::default() };
		let error = format!("{:#}", wrong.resolve(&document).err().expect("a refusal"));
		assert!(error.contains("Fx.Block.Position: 5.0 is not a Vector3 ([x, y, z])"), "{error}");
		// how the place gets to the CFrame is not a form a playback can write
		for (property, value) in [("Size", "[1,2,3]"), ("Color", "[1,0,0]"), ("CFrame", "[3,1,0]"), ("Transparency", "0.5"), ("Position", "[3,1,0]")] {
			let written = format!(r#"{{"position":{value}}}"#);
			let expected = if property == "Position" { format!("Fx.Block.Position: {written} is not a Vector3 ([x, y, z])") } else { format!("Fx.Block.{property}: playback: cannot set {written}") };
			for text in [
				format!(r#"{{"actions":[{{"at":0,"target":"Fx.Block","set":{{"{property}":{written}}}}}]}}"#),
				format!(r#"{{"tweens":[{{"at":0,"target":"Fx.Block","property":"{property}","to":{written}}}]}}"#),
				format!(r#"{{"tweens":[{{"target":"Fx.Block","property":"{property}","keys":[{{"at":0,"value":{written}}}]}}]}}"#),
			] {
				let playback: Playback = serde_json::from_str(&text).unwrap();
				let error = playback.resolve_at(&document, 2.0).and_then(|resolved| resolved.apply_state(&mut document).map(|_| ())).expect_err(&text);
				assert!(format!("{error:#}").contains(&expected), "{text}: {error:#}");
			}
		}
	}

	/// A block and its attachment, turned, for the writes of a CFrame's facets.
	fn turned_block() -> Document {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		let at = Affine3A::from_rotation_translation(Quat::from_euler(glam::EulerRot::YXZ, 0.7, 0.2, 0.1), Vec3::new(1.0, 2.0, 3.0));
		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Block".into(), cframe: at, ..PartSpec::default() });
		model.child(part, rbx_dom_weak::InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(at)));
		model.into_document()
	}

	fn pose_at(document: &mut Document, playback: &Playback, path: &str, at: f32) -> Affine3A {
		let undo = state_at(playback, document, at);
		let found = props::cframe(document.dom.get_by_ref(resolve(document, path).unwrap()[0]).unwrap(), "CFrame").unwrap();
		undo.restore(document);
		found
	}

	fn degrees(order: glam::EulerRot, a: f32, b: f32, c: f32) -> Quat {
		Quat::from_euler(order, a.to_radians(), b.to_radians(), c.to_radians())
	}

	/// Orientation is a turn about Y, X, then Z and Rotation one about X, Y, then Z; both leave the place, and a tween goes
	/// through the angles as they are read back (Studio 0.751.0.7511593).
	#[test]
	fn an_orientation_and_a_rotation_turn_a_part_and_an_attachment() {
		use glam::EulerRot::{XYZ, YXZ};
		let mut document = turned_block();
		let place = Vec3::new(1.0, 2.0, 3.0);
		let steps = |seconds: f32| (seconds * 60.0 + 1.0) / 60.0;
		let cases: &[(&[&str], &[&str], f32, Quat)] = &[
			(&["Orientation=[30,50,70]"], &[], 0.0, degrees(YXZ, 50.0, 30.0, 70.0)),
			(&["Rotation=[30,50,70]"], &[], 0.0, degrees(XYZ, 30.0, 50.0, 70.0)),
			(&["Orientation=[30,50,70]", "Orientation=initial@0.2"], &[], 0.3, Quat::from_euler(YXZ, 0.7, 0.2, 0.1)),
			(&["Orientation=[0,40,0]", "Orientation+=[0,20,0]@0.1"], &[], 0.3, degrees(YXZ, 60.0, 0.0, 0.0)),
			// (100, 0, 0) is read as (80, 180, 180)
			(&["Orientation=[100,0,0]", "Orientation+=[5,0,0]@0.1"], &[], 0.3, degrees(YXZ, 180.0, 85.0, 180.0)),
			(&["Rotation=[100,0,0]", "Rotation+=[5,0,0]@0.1"], &[], 0.3, degrees(XYZ, 105.0, 0.0, 0.0)),
			// up on end the last angle is 0
			(&["Orientation=[90,30,40]", "Orientation+=[-90,0,0]@0.1"], &[], 0.3, degrees(YXZ, -10.0, 0.0, 0.0)),
			// from 170 to -170 through 0, not the short way
			(&["Orientation=[0,170,0]"], &["Orientation=[0,-170,0]@0+1:Linear"], 0.5, degrees(YXZ, 170.0 - 340.0 * steps(0.5), 0.0, 0.0)),
			// a whole turn
			(&["Orientation=[0,0,0]"], &["Orientation=[0,360,0]@0+1:Linear"], 0.25, degrees(YXZ, 360.0 * steps(0.25), 0.0, 0.0)),
			// 350 is read as -10
			(&["Orientation=[0,350,0]"], &["Orientation=[0,360,0]@0+1:Linear"], 0.5, degrees(YXZ, -10.0 + 370.0 * steps(0.5), 0.0, 0.0)),
			(&["Rotation=[0,0,0]"], &["Rotation=[90,0,0]@0+1:Linear"], 2.0, degrees(XYZ, 90.0, 0.0, 0.0)),
		];
		for target in ["Fx.Block", "Fx.Block.Tip"] {
			for (actions, tweens, at, turn) in cases {
				let playback = Playback {
					actions: actions.iter().map(|text| spec::set(&format!("{target}.{text}")).unwrap()).collect(),
					tweens: tweens.iter().map(|text| spec::tween(&format!("{target}.{text}")).unwrap()).collect(),
					..Default::default()
				};
				let (found, expected) = (pose_at(&mut document, &playback, target, *at), Affine3A::from_rotation_translation(*turn, place));
				assert!(found.abs_diff_eq(expected, 1e-4), "{target} {actions:?} {tweens:?} at {at} s: {found:?}, not {expected:?}");
			}
		}
		for property in ["Orientation", "Rotation"] {
			let wrong = Playback { actions: vec![spec::set(&format!("Fx.Block.{property}=5")).unwrap()], ..Default::default() };
			let error = format!("{:#}", wrong.resolve(&document).err().expect("a refusal"));
			assert!(error.contains(&format!("Fx.Block.{property}: 5.0 is not a Vector3 ([x, y, z])")), "{error}");
		}
	}

	/// What a part's CFrame reads as Orientation and Rotation in Studio 0.751.0.7511593.
	#[test]
	fn angles_are_read_back_as_studio_reads_them() {
		let held = cframe_json(Affine3A::from_translation(Vec3::new(1.0, 2.0, 3.0)));
		for (written, orientation, rotation) in [
			([100.0, 0.0, 0.0], [80.0, 180.0, 180.0], [100.0, 0.0, 0.0]),
			([90.0, 30.0, 40.0], [90.0, -10.0, 0.0], [90.0, 0.0, 10.0]),
			([0.0, 180.0, 0.0], [0.0, 180.0, 0.0], [180.0, 0.0, 180.0]),
			([0.0, -180.0, 0.0], [0.0, 180.0, 0.0], [180.0, 0.0, 180.0]),
			([0.0, 350.0, 0.0], [0.0, -10.0, 0.0], [0.0, -10.0, 0.0]),
		] {
			let cframe = Facet::Orientation.write(&held, &serde_json::json!(written)).unwrap();
			for (facet, expected) in [(Facet::Orientation, orientation), (Facet::Rotation, rotation)] {
				let read: Vec<f64> = facet.read(&cframe).unwrap().as_array().unwrap().iter().map(|angle| angle.as_f64().unwrap()).collect();
				assert!(read.iter().zip(expected).all(|(read, expected)| (read - expected).abs() < 1e-3), "{written:?} as {facet:?}: {read:?}, not {expected:?}");
			}
		}
	}

	/// Rotations as files hold them: straight up or down but for rounding, some not quite square.
	const ON_END: [[f32; 9]; 10] = [
		[4.4810378e-10, -1.0, 4.9201394e-12, -3.637979e-12, 4.9201394e-12, -0.99999976, 1.0, -4.4810378e-10, 3.637979e-12],
		[3.1950444e-7, -1.7881393e-7, 0.99999964, 8.940699e-8, 1.0000007, -1.7881392e-7, -1.0000007, -8.9406974e-8, -4.0692723e-7],
		[0.9999999, 5.3477663e-8, 6.593764e-7, -5.979091e-7, -7.351362e-8, 0.9999998, -6.127065e-9, -0.9999999, -1.3908952e-8],
		[-0.77060133, 0.63731647, -1.4281291e-8, -5.2866476e-9, -2.4490243e-8, -0.99999976, -0.63731635, -0.7706012, -1.0453973e-8],
		[-9.945542e-9, -0.9999971, -1.3411018e-7, -4.418022e-11, 7.4505664e-8, 0.99999833, -0.99999875, 9.94555e-9, -4.421414e-11],
		[0.83185184, 0.5549974, -2.7939673e-9, -1.2661803e-8, 1.39438e-8, 0.99999905, 0.5549979, -0.831852, -1.8626455e-8],
		[-3.441237e-7, -4.0978193e-8, 0.9999969, 2.30968e-7, -1.0000029, 4.3869147e-8, 1.0000011, -2.30968e-7, -3.9361882e-7],
		[8.4440735e-8, -4.4703285e-8, 0.99999505, 1.0, -0.00017462051, 0.0, 0.00017461965, 0.99999505, 4.4703285e-8],
		[0.0, 3.1974423e-13, 0.999998, 3.5527137e-14, 1.0, 3.1974423e-13, -0.9999981, -3.5527137e-14, 0.0],
		[1.0, -2.1145417e-11, 0.0, 6.5567713e-29, 5.837559e-18, -0.9999995, 0.0, 0.9999995, -3.6403485e-19],
	];

	/// What Studio 0.751.0.7511593 reads of rotations at the edge of straight up and down, those above among them where its
	/// angles give the turn back.
	#[test]
	fn angles_on_end_are_read_back_as_studio_reads_them() {
		let turned = |turn: &[f64]| serde_json::Value::Array([0.0; 3].iter().chain(turn).map(|&number| serde_json::json!(number)).collect());
		let check = |cframe: &serde_json::Value, facet: Facet, expected: [f64; 3]| {
			let read: Vec<f64> = facet.read(cframe).unwrap().as_array().unwrap().iter().map(|angle| angle.as_f64().unwrap()).collect();
			assert!(read.iter().zip(expected).all(|(read, expected)| (read - expected).abs() < 6e-3), "{cframe} as {facet:?}: {read:?}, not {expected:?}");
		};
		for (index, orientation, rotation) in [
			(0, [90.0, -90.0, 0.0], [90.0, 0.0, 90.0]),
			(1, [0.0, 90.0, 0.0], [0.0, 90.0, 0.0]),
			(2, [-90.0, 0.0, 0.0], [-90.0, 0.0, 0.0]),
			(3, [90.0, 140.41, 0.0], [90.0, 0.0, -140.41]),
		] {
			let cframe = turned(&ON_END[index].map(f64::from));
			check(&cframe, Facet::Orientation, orientation);
			check(&cframe, Facet::Rotation, rotation);
		}
		// 0.06 degrees from the end is still turned about all three, 0.05 is on it
		let held = turned(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
		for (facet, written, expected) in [
			(Facet::Orientation, [89.94, 30.0, 40.0], [89.941, 30.0, 40.0]),
			(Facet::Orientation, [89.95, 30.0, 40.0], [90.0, -10.0, 0.0]),
			(Facet::Orientation, [-89.94, 30.0, 40.0], [-89.941, 30.0, 40.0]),
			(Facet::Orientation, [-89.95, 30.0, 40.0], [-90.0, 70.0, 0.0]),
			(Facet::Rotation, [30.0, 89.94, 40.0], [30.0, 89.941, 40.0]),
			(Facet::Rotation, [30.0, 89.95, 40.0], [70.0, 90.0, 0.0]),
			(Facet::Rotation, [30.0, -89.94, 40.0], [30.0, -89.941, 40.0]),
			(Facet::Rotation, [30.0, -89.95, 40.0], [-10.0, -90.0, 0.0]),
		] {
			check(&facet.write(&held, &serde_json::json!(written)).unwrap(), facet, expected);
		}
		// a sine 7 steps of a 32-bit float below 1 is on end, one 8 steps below isn't
		let near = |steps: f64| (1.0 - steps / f64::from(1u32 << 24)).asin().to_degrees();
		for (facet, written, expected) in [
			(Facet::Orientation, [near(7.0), 30.0, 40.0], [90.0, -10.0, 0.0]),
			(Facet::Orientation, [near(8.0), 30.0, 40.0], [89.944, 30.0, 40.0]),
			(Facet::Rotation, [30.0, near(7.0), 40.0], [70.0, 90.0, 0.0]),
			(Facet::Rotation, [30.0, near(8.0), 40.0], [30.0, 89.944, 40.0]),
		] {
			check(&facet.write(&held, &serde_json::json!(written)).unwrap(), facet, expected);
		}
	}

	/// Nothing added to an angle leaves the turn as it was, whatever rounding left of the level axis: for rotations from
	/// files and where a tween of the CFrame turns back from a goal that points straight up.
	#[test]
	fn adding_nothing_to_an_angle_turns_nothing() {
		for turn in ON_END {
			let cframe = serde_json::json!([0.0, 0.0, 0.0, turn[0], turn[1], turn[2], turn[3], turn[4], turn[5], turn[6], turn[7], turn[8]]);
			for facet in [Facet::Orientation, Facet::Rotation] {
				let after = resolved_value(&serde_json::json!({"add": [0, 0, 0]}), Some(facet), Some(&cframe), None).unwrap();
				let off = after.as_array().unwrap()[3..].iter().zip(turn).map(|(after, before)| (after.as_f64().unwrap() as f32 - before).abs()).fold(0.0, f32::max);
				assert!(off < 1e-3, "{facet:?} of {turn:?}: {off}");
			}
		}
		let mut document = turned_block();
		for about in [0.0, 30.0, 77.0, 145.0, -110.0] {
			let goal = serde_json::to_string(&cframe_json(Affine3A::from_quat(degrees(glam::EulerRot::YXZ, about, 90.0, 0.0)))).unwrap();
			let there = spec::tween(&format!("Fx.Block.CFrame={goal}@0+0.5:Linear:reverses")).unwrap();
			for frame in 27..=33 {
				let at = frame as f32 / 60.0;
				let alone = Playback { tweens: vec![there.clone()], ..Default::default() };
				let before = pose_at(&mut document, &alone, "Fx.Block", at - 1.0 / 60.0);
				let with = Playback { tweens: vec![there.clone(), spec::tween(&format!("Fx.Block.Orientation+=[0,0,0]@{at}+2:Linear")).unwrap()], ..Default::default() };
				let after = pose_at(&mut document, &with, "Fx.Block", 1.5);
				assert!(after.matrix3.abs_diff_eq(before.matrix3, 2e-3), "{about} about Y, played in frame {frame}: {after:?}, not {before:?}");
			}
		}
	}

	/// Tweens of a part's CFrame, Position and Orientation run together; where two write the same the first played shows,
	/// whatever their delays and repeats, and the other goes on under it (Studio 0.751.0.7511593, each order taken twice).
	#[test]
	fn tweens_of_a_cframe_and_its_facets_run_together() {
		let mut document = turned_block();
		let origin = "Fx.Block.CFrame=[0,0,0,1,0,0,0,1,0,0,0,1]";
		// to (0, 500, 10) turned 90 degrees about Y; to (10, 500, 0); to 60 degrees about Z
		let (c, p, o) = ("Fx.Block.CFrame=[0,500,10,0,0,1,0,1,0,-1,0,0]", "Fx.Block.Position=[10,500,0]", "Fx.Block.Orientation=[0,0,60]");
		let step = 1.0 / 60.0;
		let mut check = |actions: &[&str], tweens: &[String], cases: &[(f32, [f32; 3], [f32; 2])]| {
			let playback = Playback {
				actions: [origin].iter().chain(actions).map(|text| spec::set(text).unwrap()).collect(),
				tweens: tweens.iter().map(|text| spec::tween(text).unwrap()).collect(),
				..Default::default()
			};
			for &(at, [x, y, z], [about_y, about_z]) in cases {
				let found = pose_at(&mut document, &playback, "Fx.Block", at);
				let expected = Affine3A::from_rotation_translation(degrees(glam::EulerRot::YXZ, about_y, 0.0, about_z), Vec3::new(x, y, z));
				let near = (found.translation - expected.translation).abs().max_element() < 2e-2 && found.matrix3.abs_diff_eq(expected.matrix3, 1e-3);
				assert!(near, "{actions:?} {tweens:?} at {at} s: {found:?}, not {expected:?}");
			}
		};
		let tween = |what: &str, rest: &str| format!("{what}{rest}");
		// both count where they write different things
		check(&[], &[tween(p, "@0+1:Linear"), tween(o, "@0+1:Linear")], &[(0.5, [10.0 * 31.0 * step, 500.0 * 31.0 * step, 0.0], [0.0, 60.0 * 31.0 * step]), (2.0, [10.0, 500.0, 0.0], [0.0, 60.0])]);
		// Position first: its place until it ends, the CFrame's turn meanwhile, then the CFrame's place, which began where
		// the Position had it the frame before
		let from = 10.0 * 24.0 * step;
		let late = |frames: f32| from * (1.0 - frames * step);
		let y = |frames: f32| 500.0 * (24.0 * step + (1.0 - 24.0 * step) * frames * step);
		check(&[], &[tween(p, "@0+1:Linear"), tween(c, "@0.4+1:Linear")], &[
			(0.6, [10.0 * 37.0 * step, 500.0 * 37.0 * step, 0.0], [90.0 * 13.0 * step, 0.0]),
			(1.1, [late(43.0), y(43.0), 10.0 * 43.0 * step], [90.0 * 43.0 * step, 0.0]),
			(2.0, [0.0, 500.0, 10.0], [90.0, 0.0]),
		]);
		// CFrame first: all of it until it ends, then the Position's place
		check(&[], &[tween(c, "@0+1:Linear"), tween(p, "@0.4+1:Linear")], &[
			(0.6, [0.0, 500.0 * 37.0 * step, 10.0 * 37.0 * step], [90.0 * 37.0 * step, 0.0]),
			(1.1, [10.0 * 43.0 * step, y(43.0), late(43.0)], [90.0, 0.0]),
			(2.0, [10.0, 500.0, 0.0], [90.0, 0.0]),
		]);
		// Orientation and CFrame, the same rule for the turn
		check(&[], &[tween(o, "@0+1:Linear"), tween(c, "@0.4+1:Linear")], &[(0.6, [0.0, 500.0 * 13.0 * step, 10.0 * 13.0 * step], [0.0, 60.0 * 37.0 * step])]);
		check(&[], &[tween(c, "@0+1:Linear"), tween(o, "@0.4+1:Linear")], &[(0.6, [0.0, 500.0 * 37.0 * step, 10.0 * 37.0 * step], [90.0 * 37.0 * step, 0.0])]);
		// both in one frame: the first played shows, from what the other wrote in its first step
		check(&[], &[tween(c, "@0+1:Linear"), tween(p, "@0+1:Linear")], &[(0.0, [10.0 * step * (1.0 - step), 500.0 * step * (2.0 - step), 10.0 * step], [90.0 * step, 0.0])]);
		// a delay keeps the place in the order: the CFrame shows while the Position waits, then the Position's place does
		let waiting = |frames: f32| [0.0, 500.0 * frames * step, 10.0 * frames * step];
		// (from where the CFrame had it in the Position's first moving frame, 13 steps in)
		check(&[], &[tween(p, "@0+1:Linear:delay=0.4"), tween(c, "@0.2+1:Linear")], &[
			(0.3, waiting(7.0), [90.0 * 7.0 * step, 0.0]),
			(0.8, [10.0 * 25.0 * step, 500.0 * (13.0 * step + (1.0 - 13.0 * step) * 25.0 * step), 10.0 * 13.0 * step * (1.0 - 25.0 * step)], [90.0 * 37.0 * step, 0.0]),
		]);
		let mut other = turned_block();
		let mut place = |tweens: [String; 2], at: f32| {
			let playback = Playback { actions: vec![spec::set(origin).unwrap()], tweens: tweens.iter().map(|text| spec::tween(text).unwrap()).collect(), ..Default::default() };
			pose_at(&mut other, &playback, "Fx.Block", at).translation
		};
		// so do a repeat and a way back: the Position's place until the last of it, then the CFrame's
		for (rest, inside, past) in [("@0+0.5:Linear:repeat=2", 1.3, 1.7), ("@0+0.5:Linear:reverses", 0.8, 1.2)] {
			let [inside, past] = [inside, past].map(|at| place([tween(p, rest), tween(c, "@0.2+2:Linear")], at));
			assert!(inside.x > 2.0 && inside.z == 0.0, "{rest}: the Position's until it ends: {inside}");
			assert!(past.x < 4.0 && past.z > 3.0, "{rest}: the CFrame's then: {past}");
		}
		// the same property twice: the later one ends the earlier
		check(&[], &[tween(p, "@0+1:Linear"), tween("Fx.Block.Position=[0,0,0]", "@0.5+0.5:Linear")], &[(2.0, [0.0, 0.0, 0.0], [0.0, 0.0])]);
		// sets under a running tween: what it doesn't write stays, what it writes is lost
		check(&["Fx.Block.Orientation=[0,30,0]@0.3"], &[tween(p, "@0+1:Linear")], &[(0.5, [10.0 * 31.0 * step, 500.0 * 31.0 * step, 0.0], [30.0, 0.0])]);
		check(&["Fx.Block.CFrame=[7,8,9,0,0,1,0,1,0,-1,0,0]@0.3"], &[tween(o, "@0+1:Linear")], &[(0.5, [7.0, 8.0, 9.0], [0.0, 60.0 * 31.0 * step])]);
	}

	/// Keys of a Position and of an Orientation play together, and a key back to the file's value counts for its own facet.
	#[test]
	fn keys_of_two_facets_play_together() {
		let mut document = turned_block();
		let playback: Playback = serde_json::from_value(serde_json::json!({"tweens": [
			{"target": "Fx.Block", "property": "Position", "keys": [{"at": 0, "value": {"initial": true}}, {"at": 1, "value": [5, 2, 3], "easing": "Linear"}]},
			{"target": "Fx.Block", "property": "Orientation", "keys": [{"at": 0, "value": [0, 170, 0]}, {"at": 1, "value": [0, -170, 0], "easing": "Linear"}]},
		]})).unwrap();
		let found = pose_at(&mut document, &playback, "Fx.Block", 0.25);
		let expected = Affine3A::from_rotation_translation(degrees(glam::EulerRot::YXZ, 85.0, 0.0, 0.0), Vec3::new(2.0, 2.0, 3.0));
		assert!(found.abs_diff_eq(expected, 1e-3), "{found:?}, not {expected:?}");
		// with keys of the whole CFrame the later one in the file shows where both write
		let whole = serde_json::json!({"target": "Fx.Block", "property": "CFrame", "keys": [{"at": 0, "value": [1, 2, 3, 1, 0, 0, 0, 1, 0, 0, 0, 1]}, {"at": 1, "value": [5, 2, 3, 1, 0, 0, 0, 1, 0, 0, 0, 1], "easing": "Linear"}]});
		let turning = serde_json::json!({"target": "Fx.Block", "property": "Orientation", "keys": [{"at": 0, "value": [0, 0, 0]}, {"at": 1, "value": [0, 80, 0], "easing": "Linear"}]});
		for (tweens, about) in [([&whole, &turning], 20.0), ([&turning, &whole], 0.0)] {
			let playback: Playback = serde_json::from_value(serde_json::json!({"tweens": tweens})).unwrap();
			let found = pose_at(&mut document, &playback, "Fx.Block", 0.25);
			let expected = Affine3A::from_rotation_translation(degrees(glam::EulerRot::YXZ, about, 0.0, 0.0), Vec3::new(2.0, 2.0, 3.0));
			assert!(found.abs_diff_eq(expected, 1e-3), "{tweens:?}: {found:?}, not {expected:?}");
		}
	}

	/// Keys of an Orientation hold the turn and leave the place to the CFrame's and the Position's sets and tweens; keys of a
	/// Position the other way round.
	#[test]
	fn keys_of_a_facet_leave_the_rest_to_sets_and_tweens() {
		let mut document = turned_block();
		let turning = serde_json::json!({"target": "Fx.Block", "property": "Orientation", "keys": [{"at": 0, "value": [0, 0, 0]}, {"at": 1, "value": [0, 80, 0], "easing": "Linear"}]});
		let moving = serde_json::json!({"target": "Fx.Block", "property": "Position", "keys": [{"at": 0, "value": [0, 0, 0]}, {"at": 1, "value": [8, 0, 0], "easing": "Linear"}]});
		let set = |property: &str, value: serde_json::Value| serde_json::json!([{"at": 0.25, "target": "Fx.Block", "set": {property: value}}]);
		let turned = [5, 2, 3, 0, 0, 1, 0, 1, 0, -1, 0, 0];
		let to = |property: &str, to: serde_json::Value| serde_json::json!({"at": 0, "target": "Fx.Block", "property": property, "duration": 1, "easing": "Linear", "to": to});
		let none = serde_json::json!([]);
		let angle = |at: f32| degrees(glam::EulerRot::YXZ, 80.0 * at, 0.0, 0.0);
		let quarter = degrees(glam::EulerRot::YXZ, 90.0, 0.0, 0.0);
		for (actions, tweens, cases) in [
			(set("Position", serde_json::json!([5, 2, 3])), vec![turning.clone()], [(0.125, Vec3::new(1.0, 2.0, 3.0), angle(0.125)), (0.5, Vec3::new(5.0, 2.0, 3.0), angle(0.5))]),
			(set("CFrame", serde_json::json!(turned)), vec![turning.clone()], [(0.125, Vec3::new(1.0, 2.0, 3.0), angle(0.125)), (0.5, Vec3::new(5.0, 2.0, 3.0), angle(0.5))]),
			(none.clone(), vec![turning.clone(), to("Position", serde_json::json!([7, 2, 3]))], [(0.5, Vec3::new(1.0 + 6.0 * 31.0 / 60.0, 2.0, 3.0), angle(0.5)), (2.0, Vec3::new(7.0, 2.0, 3.0), angle(1.0))]),
			// the order in the file doesn't matter, and a CFrame's tween moves it as well
			(none, vec![to("CFrame", serde_json::json!([7, 2, 3, 0, 0, 1, 0, 1, 0, -1, 0, 0])), turning], [(0.5, Vec3::new(1.0 + 6.0 * 31.0 / 60.0, 2.0, 3.0), angle(0.5)), (2.0, Vec3::new(7.0, 2.0, 3.0), angle(1.0))]),
			(set("CFrame", serde_json::json!(turned)), vec![moving], [(0.5, Vec3::new(4.0, 0.0, 0.0), quarter), (2.0, Vec3::new(8.0, 0.0, 0.0), quarter)]),
		] {
			let playback: Playback = serde_json::from_value(serde_json::json!({"actions": actions, "tweens": tweens})).unwrap();
			for (at, place, turn) in cases {
				let (found, expected) = (pose_at(&mut document, &playback, "Fx.Block", at), Affine3A::from_rotation_translation(turn, place));
				assert!(found.abs_diff_eq(expected, 1e-3), "{actions} {tweens:?} at {at} s: {found:?}, not {expected:?}");
			}
		}
	}

	/// A BrickColor written to a part is its Color, the palette's (Studio 0.751.0.7511593); it can't be tweened there.
	#[test]
	fn a_brick_colour_colours_a_part() {
		use rbx_dom_weak::types::BrickColor;
		let mut document = turned_block();
		let bare = document.dom.insert(document.roots[0], rbx_dom_weak::InstanceBuilder::new("Part").with_name("Bare").with_property("BrickColor", BrickColor::BrightBlue));
		assert!(document.dom.get_by_ref(bare).is_some());
		let mut drawn = |target: &str, actions: &[&str], at: f32| {
			let playback = Playback { actions: actions.iter().map(|text| spec::set(&format!("{target}.{text}")).unwrap()).collect(), ..Default::default() };
			let undo = state_at(&playback, &mut document, at);
			let found = props::part_color(document.dom.get_by_ref(resolve(&document, target).unwrap()[0]).unwrap());
			undo.restore(&mut document);
			found
		};
		let red = Vec3::new(196.0, 40.0, 28.0) / 255.0;
		for target in ["Fx.Block", "Fx.Bare"] {
			let held = drawn(target, &[], 0.0);
			assert_eq!(drawn(target, &["BrickColor=21"], 0.0), red, "{target}");
			assert_eq!(drawn(target, &["Color=[0,1,0]", "BrickColor=21@0.1"], 0.2), red, "{target}: the later write counts");
			assert_eq!(drawn(target, &["BrickColor=21", "Color=[0,1,0]@0.1"], 0.2), Vec3::Y, "{target}: the later write counts");
			assert_eq!(drawn(target, &["BrickColor=21", "BrickColor=initial@0.1"], 0.2), held, "{target}: back");
		}
		// a tween of it is refused in Studio (0.751), and left out here; keys are r-object's own
		let held = drawn("Fx.Block", &[], 0.0);
		let mut tweened = |tween: serde_json::Value| {
			let playback: Playback = serde_json::from_value(serde_json::json!({"tweens": [tween]})).unwrap();
			let warnings = left_out(&playback.resolve(&document).unwrap());
			let undo = state_at(&playback, &mut document, 0.3);
			let found = props::part_color(document.dom.get_by_ref(resolve(&document, "Fx.Block").unwrap()[0]).unwrap());
			undo.restore(&mut document);
			(found, warnings)
		};
		let warning = "playback: Fx.Block.BrickColor can't be tweened, so the tween changes nothing: tween its Color";
		assert_eq!(tweened(serde_json::json!({"target": "Fx.Block", "property": "BrickColor", "to": 21, "at": 0, "duration": 0.2})), (held, vec![warning.to_string()]));
		assert_eq!(tweened(serde_json::json!({"target": "Fx.Block", "property": "BrickColor", "keys": [{"at": 0, "value": 21}]})), (red, Vec::new()));
	}

	/// TweenService tweens and sets against a Roblox client (a headless client's frames, deltaTime 1/60 s,
	/// each case its own NumberValue, five sessions alike; rendered sessions draw each frame the value after
	/// its step, a set in Heartbeat never): what each frame drew, frames 9 to 71, plays and sets in a
	/// render-step binding at the case's frames (`hb`: in a Heartbeat handler, after the frame's render).
	/// The client's frame 10 is 0.5 s here.
	#[test]
	fn tweens_step_as_a_roblox_client_steps_them() {
		use crate::scene::build::ModelBuilder;
		use rbx_dom_weak::InstanceBuilder;
		const CLIENT: [(&str, [f32; 63]); 17] = [
			("play-rs", [0.0, 0.1667, 0.3333, 0.5, 0.6667, 0.8333, 1.0, 1.1667, 1.3333, 1.5, 1.6667, 1.8333, 2.0, 2.1667, 2.3333, 2.5, 2.6667, 2.8333, 3.0, 3.1667, 3.3333, 3.5, 3.6667, 3.8333, 4.0, 4.1667, 4.3333, 4.5, 4.6667, 4.8333, 5.0, 5.1667, 5.3333, 5.5, 5.6667, 5.8333, 6.0, 6.1667, 6.3333, 6.5, 6.6667, 6.8333, 7.0, 7.1667, 7.3333, 7.5, 7.6667, 7.8333, 8.0, 8.1667, 8.3333, 8.5, 8.6667, 8.8333, 9.0, 9.1667, 9.3333, 9.5, 9.6667, 9.8333, 10.0, 10.0, 10.0]),
			("play-hb", [0.0, 0.0, 0.1667, 0.3333, 0.5, 0.6667, 0.8333, 1.0, 1.1667, 1.3333, 1.5, 1.6667, 1.8333, 2.0, 2.1667, 2.3333, 2.5, 2.6667, 2.8333, 3.0, 3.1667, 3.3333, 3.5, 3.6667, 3.8333, 4.0, 4.1667, 4.3333, 4.5, 4.6667, 4.8333, 5.0, 5.1667, 5.3333, 5.5, 5.6667, 5.8333, 6.0, 6.1667, 6.3333, 6.5, 6.6667, 6.8333, 7.0, 7.1667, 7.3333, 7.5, 7.6667, 7.8333, 8.0, 8.1667, 8.3333, 8.5, 8.6667, 8.8333, 9.0, 9.1667, 9.3333, 9.5, 9.6667, 9.8333, 10.0, 10.0]),
			("takeover", [0.0, 0.1667, 0.3333, 0.5, 0.6667, 0.8333, 1.0, 1.1667, 1.3333, 1.5, 1.6667, 1.8333, 2.0, 2.1667, 2.3333, 2.5, 2.6667, 2.8333, 3.0, 3.1667, 3.3333, 3.5, 3.6667, 3.8333, 4.0, 4.1667, 4.3333, 4.5, 4.6667, 4.8333, 5.0, 4.75, 4.5, 4.25, 4.0, 3.75, 3.5, 3.25, 3.0, 2.75, 2.5, 2.25, 2.0, 1.75, 1.5, 1.25, 1.0, 0.75, 0.5, 0.25, 0.0, -0.25, -0.5, -0.75, -1.0, -1.25, -1.5, -1.75, -2.0, -2.25, -2.5, -2.75, -3.0]),
			("set-during", [0.0, 0.1667, 0.3333, 0.5, 0.6667, 0.8333, 1.0, 1.1667, 1.3333, 1.5, 1.6667, 1.8333, 2.0, 2.1667, 2.3333, 2.5, 2.6667, 2.8333, 3.0, 3.1667, 3.3333, 3.5, 3.6667, 3.8333, 4.0, 4.1667, 4.3333, 4.5, 4.6667, 4.8333, 5.0, 5.1667, 5.3333, 5.5, 5.6667, 5.8333, 6.0, 6.1667, 6.3333, 6.5, 6.6667, 6.8333, 7.0, 7.1667, 7.3333, 7.5, 7.6667, 7.8333, 8.0, 8.1667, 8.3333, 8.5, 8.6667, 8.8333, 9.0, 9.1667, 9.3333, 9.5, 9.6667, 9.8333, 10.0, 10.0, 10.0]),
			("set-end", [0.0, 0.6667, 1.3333, 2.0, 2.6667, 3.3333, 4.0, 4.6667, 5.3333, 6.0, 6.6667, 7.3333, 8.0, 8.6667, 9.3333, 10.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0, 51.0]),
			("delay", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.2333, 3.4667, 3.7, 3.9333, 4.1667, 4.4, 4.6333, 4.8667, 5.1, 5.3333, 5.5667, 5.8, 6.0333, 6.2667, 6.5, 6.7333, 6.9667, 7.2, 7.4333, 7.6667, 7.9, 8.1333, 8.3667, 8.6, 8.8333, 9.0667, 9.3, 9.5333, 9.7667, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0]),
			("delay-odd", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.3333, 0.6667, 1.0, 1.3333, 1.6667, 2.0, 2.3333, 2.6667, 3.0, 3.3333, 3.6667, 4.0, 4.3333, 4.6667, 5.0, 5.3333, 5.6667, 6.0, 6.3333, 6.6667, 7.0, 7.3333, 7.6667, 8.0, 8.3333, 8.6667, 9.0, 9.3333, 9.6667, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0]),
			("delay-takeover", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -0.3333, -0.6667, -1.0, -1.3333, -1.6667, -2.0, -2.3333, -2.6667, -3.0, -3.3333, -3.6667, -4.0, -4.3333, -4.6667, -5.0, -5.3333, -5.6667, -6.0, -6.3333, -6.6667, -7.0, -7.3333, -7.6667, -8.0, -8.3333, -8.6667, -9.0, -9.3333, -9.6667, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0, -10.0]),
			("delay-under", [0.0, -0.1667, -0.3333, -0.5, -0.6667, -0.8333, -1.0, -1.1667, -1.3333, -1.5, -1.6667, -1.8333, -2.0, -2.1667, -2.3333, -2.5, -2.5, -2.5, -2.5, -2.5, -2.5, -2.5, -2.5, -2.5, -2.5, -2.5, -2.5, -2.5, -2.5, -2.5, -2.5, -2.0833, -1.6667, -1.25, -0.8333, -0.4167, -0.0, 0.4167, 0.8333, 1.25, 1.6667, 2.0833, 2.5, 2.9167, 3.3333, 3.75, 4.1667, 4.5833, 5.0, 5.4167, 5.8333, 6.25, 6.6667, 7.0833, 7.5, 7.9167, 8.3333, 8.75, 9.1667, 9.5833, 10.0, 10.0, 10.0]),
			("reverses", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.6667, 1.3333, 2.0, 2.6667, 3.3333, 4.0, 4.6667, 5.3333, 6.0, 6.6667, 7.3333, 8.0, 8.6667, 9.3333, 10.0, 9.3333, 8.6667, 8.0, 7.3333, 6.6667, 6.0, 5.3333, 4.6667, 4.0, 3.3333, 2.6667, 2.0, 1.3333, 0.6667, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.6667, 1.3333, 2.0, 2.6667, 3.3333, 4.0, 4.6667, 5.3333, 6.0, 6.6667, 7.3333, 8.0, 8.6667, 9.3333, 10.0, 9.3333, 8.6667, 8.0, 7.3333, 6.6667]),
			("repeat-odd", [0.0, 0.0, 0.0, 0.6536, 1.3072, 1.9608, 2.6144, 3.268, 3.9216, 4.5752, 5.2288, 5.8824, 6.5359, 7.1895, 7.8431, 8.4967, 9.1503, 9.8039, 10.0, 10.0, 10.0, 0.6536, 1.3072, 1.9608, 2.6144, 3.268, 3.9216, 4.5752, 5.2288, 5.8824, 6.5359, 7.1895, 7.8431, 8.4967, 9.1503, 9.8039, 10.0, 10.0, 10.0, 0.6536, 1.3072, 1.9608, 2.6144, 3.268, 3.9216, 4.5752, 5.2288, 5.8824, 6.5359, 7.1895, 7.8431, 8.4967, 9.1503, 9.8039, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0]),
			("rev-odd", [0.0, 0.6536, 1.3072, 1.9608, 2.6144, 3.268, 3.9216, 4.5752, 5.2288, 5.8824, 6.5359, 7.1895, 7.8431, 8.4967, 9.1503, 9.8039, 9.5425, 8.8889, 8.2353, 7.5817, 6.9281, 6.2745, 5.6209, 4.9673, 4.3137, 3.6601, 3.0065, 2.3529, 1.6993, 1.0457, 0.3921, 0.0, 0.6536, 1.3072, 1.9608, 2.6144, 3.268, 3.9216, 4.5752, 5.2288, 5.8824, 6.5359, 7.1895, 7.8431, 8.4967, 9.1503, 9.8039, 9.5425, 8.8889, 8.2353, 7.5817, 6.9281, 6.2745, 5.6209, 4.9673, 4.3137, 3.6601, 3.0065, 2.3529, 1.6993, 1.0457, 0.3921, 0.0]),
			("gap-set", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.6667, 1.3333, 2.0, 2.6667, 3.3333, 4.0, 4.6667, 5.3333, 6.0, 6.6667, 7.3333, 8.0, 8.6667, 9.3333, 10.0, 10.0, 10.0, 20.0, 20.0, 20.0, 20.0, 0.6667, 1.3333, 2.0, 2.6667, 3.3333, 4.0, 4.6667, 5.3333, 6.0, 6.6667, 7.3333, 8.0, 8.6667, 9.3333, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0]),
			("takeover-set", [0.0, 0.1667, 0.3333, 0.5, 0.6667, 0.8333, 1.0, 1.1667, 1.3333, 1.5, 1.6667, 1.8333, 2.0, 2.1667, 2.3333, 2.5, 2.6667, 2.8333, 3.0, 3.1667, 3.3333, 3.5, 3.6667, 3.8333, 4.0, 4.1667, 4.3333, 4.5, 4.6667, 4.8333, 5.0, 29.3333, 28.6667, 28.0, 27.3333, 26.6667, 26.0, 25.3333, 24.6667, 24.0, 23.3333, 22.6667, 22.0, 21.3333, 20.6667, 20.0, 19.3333, 18.6667, 18.0, 17.3333, 16.6667, 16.0, 15.3333, 14.6667, 14.0, 13.3333, 12.6667, 12.0, 11.3333, 10.6667, 10.0, 9.3333, 8.6667]),
			("end-takeover", [0.0, 0.6667, 1.3333, 2.0, 2.6667, 3.3333, 4.0, 4.6667, 5.3333, 6.0, 6.6667, 7.3333, 8.0, 8.6667, 9.3333, 9.0111, 8.6889, 8.3667, 8.0444, 7.7222, 7.4, 7.0778, 6.7556, 6.4333, 6.1111, 5.7889, 5.4667, 5.1444, 4.8222, 4.5, 4.1778, 3.8556, 3.5333, 3.2111, 2.8889, 2.5667, 2.2444, 1.9222, 1.6, 1.2778, 0.9556, 0.6333, 0.3111, -0.0111, -0.3333, -0.6556, -0.9778, -1.3, -1.6222, -1.9444, -2.2667, -2.5889, -2.9111, -3.2333, -3.5556, -3.8778, -4.2, -4.5222, -4.8444, -5.1667, -5.4889, -5.8111, -6.1333]),
			("zero", [0.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0, 10.0]),
			("play-then-set", [0.0, 4.1, 4.2, 4.3, 4.4, 4.5, 4.6, 4.7, 4.8, 4.9, 5.0, 5.1, 5.2, 5.3, 5.4, 5.5, 5.6, 5.7, 5.8, 5.9, 6.0, 6.1, 6.2, 6.3, 6.4, 6.5, 6.6, 6.7, 6.8, 6.9, 7.0, 7.1, 7.2, 7.3, 7.4, 7.5, 7.6, 7.7, 7.8, 7.9, 8.0, 8.1, 8.2, 8.3, 8.4, 8.5, 8.6, 8.7, 8.8, 8.9, 9.0, 9.1, 9.2, 9.3, 9.4, 9.5, 9.6, 9.7, 9.8, 9.9, 10.0, 10.0, 10.0]),
		];
		let mut model = ModelBuilder::new("Fx");
		let root = model.model;
		for (name, _) in &CLIENT {
			model.child(root, InstanceBuilder::new("NumberValue").with_name(*name).with_property("Value", 0.0f64));
		}
		let mut document = model.into_document();
		let frame = |f: f32| 0.5 + (f - 10.0) / 60.0;
		// a Heartbeat handler's event: after the frame's render, so in the next frame
		let hb = |f: f32| frame(f) + 0.001;
		let tween = |name: &str, at: f32, to: f32, duration: f32, delay: f32, repeat_count: i32, reverses: bool| Tween {
			target: format!("Fx.{name}"),
			property: "Value".into(),
			to: Some(serde_json::json!(to)),
			at,
			duration,
			easing: Some("Linear".into()),
			direction: Some("Out".into()),
			repeat_count,
			reverses,
			delay,
			..Default::default()
		};
		let set = |name: &str, at: f32, value: f32| Action { at, target: format!("Fx.{name}"), set: [("Value".to_string(), serde_json::json!(value))].into_iter().collect(), ..Default::default() };
		let tweens = vec![
			tween("play-rs", frame(10.0), 10.0, 1.0, 0.0, 0, false),
			tween("play-hb", hb(10.0), 10.0, 1.0, 0.0, 0, false),
			tween("takeover", frame(10.0), 10.0, 1.0, 0.0, 0, false),
			tween("takeover", frame(40.0), -10.0, 1.0, 0.0, 0, false),
			tween("set-during", frame(10.0), 10.0, 1.0, 0.0, 0, false),
			tween("set-end", frame(10.0), 10.0, 0.25, 0.0, 0, false),
			tween("delay", frame(10.0), 10.0, 0.5, 0.25, 0, false),
			tween("delay-odd", frame(10.0), 10.0, 0.5, 0.26, 0, false),
			tween("delay-takeover", frame(10.0), 10.0, 0.5, 0.5, 0, false),
			tween("delay-takeover", frame(25.0), -10.0, 0.5, 0.0, 0, false),
			tween("delay-under", frame(10.0), -10.0, 1.0, 0.0, 0, false),
			tween("delay-under", frame(25.0), 10.0, 0.5, 0.25, 0, false),
			tween("reverses", frame(10.0), 10.0, 0.25, 0.1, 1, true),
			tween("repeat-odd", frame(10.0), 10.0, 0.255, 0.03, 2, false),
			tween("rev-odd", frame(10.0), 10.0, 0.255, 0.0, 1, true),
			tween("gap-set", frame(10.0), 10.0, 0.25, 0.1, 1, false),
			tween("takeover-set", frame(10.0), 10.0, 1.0, 0.0, 0, false),
			tween("takeover-set", frame(40.0), -10.0, 1.0, 0.0, 0, false),
			tween("end-takeover", frame(10.0), 10.0, 0.25, 0.0, 0, false),
			tween("end-takeover", frame(24.0), -10.0, 1.0, 0.0, 0, false),
			tween("zero", frame(10.0), 10.0, 0.0, 0.0, 0, false),
			tween("play-then-set", frame(10.0), 10.0, 1.0, 0.0, 0, false),
		];
		let actions = vec![
			// lost: the tween writes in that frame (in the binding and after the render alike)
			set("set-during", frame(30.0), 50.0),
			set("set-during", hb(40.0), 60.0),
			// the tween's last frame writes its end over a set; the frame after keeps it
			set("set-end", frame(24.0), 50.0),
			set("set-end", frame(25.0), 51.0),
			// a set while the delay counts is the value the tween goes from
			set("delay", frame(15.0), 3.0),
			// between iterations the delay writes nothing; the next iteration goes from the first start
			set("gap-set", frame(33.0), 20.0),
			// a set in the frame a later tween is played in reaches it
			set("takeover-set", frame(40.0), 30.0),
			set("play-then-set", frame(10.0), 4.0),
		];
		let playback = Playback { actions, tweens, ..Default::default() };
		for step in 9..=71 {
			let undo = state_at(&playback, &mut document, frame(step as f32));
			for (name, values) in &CLIENT {
				let value = number(&document, &format!("Fx.{name}"), "Value");
				let client = values[step - 9];
				assert!((value - client).abs() < 2e-3, "{name} at the client's frame {step}: {value}, the client drew {client}");
			}
			undo.restore(&mut document);
		}
	}

	#[test]
	fn post_effects_go_into_the_lighting_and_out() {
		let mut document = effect();
		let lighting = document.lighting.unwrap();
		let children = |document: &Document| document.dom.get_by_ref(document.roots[0]).unwrap().children().to_vec();
		let before = children(&document);
		// an impact frame in the Lighting from 0.3 s, destroyed at 0.5 s; every light fading meanwhile
		let playback = Playback {
			actions: vec![spec::parent("Hit.Impact=Lighting@0.3").unwrap(), spec::parent("Hit.Impact=nil@0.5").unwrap()],
			tweens: vec![spec::tween("Hit.Brightness=0@0+1:Linear:class=Light").unwrap()],
			..Default::default()
		};
		let undo = state_at(&playback, &mut document, 0.4);
		let impact = resolve(&document, "Lighting.Impact").unwrap()[0];
		assert_eq!(document.dom.get_by_ref(impact).unwrap().parent(), lighting);
		let environment = crate::scene::extract::environment(&document).unwrap();
		assert!(environment.effects.iter().any(|effect| matches!(effect, crate::scene::environment::PostEffect::ColorCorrection { contrast, .. } if *contrast == 1.0)));
		// (6 to 0 over 1 s from its first step, in the frame at 0)
		assert!((number(&document, "Hit.Core.PointLight", "Brightness") - 6.0 * (1.0 - (0.4 + 1.0 / 60.0))).abs() < 1e-4);
		undo.restore(&mut document);
		assert_eq!(children(&document), before, "back in its place among its siblings");
		let undo = state_at(&playback, &mut document, 0.6);
		assert!(resolve(&document, "Hit.Impact").is_err() && resolve(&document, "Lighting.Impact").is_err(), "out of the world");
		undo.restore(&mut document);
		assert_eq!(children(&document), before);
		// every child of a Lighting with none is nothing, not a mistake; a name not there is one
		assert!(resolve(&document, "Lighting.*").unwrap().is_empty());
		assert!(resolve(&document, "Lighting.Sky").is_err());
		// only the Lighting and what moves into it changes: a clip reads its Lighting alone each frame
		let resolved = playback.resolve(&document).unwrap();
		assert!(!resolved.changes_only_lighting(&document), "the light fades too");
		let lighting_only = Playback { actions: playback.actions.clone(), tweens: vec![spec::tween("Lighting.Ambient=1,0,0").unwrap()], ..Default::default() };
		assert!(lighting_only.touches_lighting() && lighting_only.resolve(&document).unwrap().changes_only_lighting(&document));
		// (a part kept in the Lighting is drawn once it is put into the world, also in a post effect or a Folder, in it from the start or
		// put into it, while the effect alone draws nothing)
		document.dom.insert(lighting, rbx_dom_weak::InstanceBuilder::new("Part").with_name("Kept"));
		let [glow, _] = ["Glow", "Plain"].map(|name| document.dom.insert(lighting, rbx_dom_weak::InstanceBuilder::new("BloomEffect").with_name(name)));
		document.dom.insert(glow, rbx_dom_weak::InstanceBuilder::new("Part").with_name("Shade"));
		let looks = document.dom.insert(lighting, rbx_dom_weak::InstanceBuilder::new("Folder").with_name("Looks"));
		document.dom.insert(looks, rbx_dom_weak::InstanceBuilder::new("Sky").with_name("Sky"));
		for (moves, only) in [
			(vec!["Lighting.Kept=Hit@0.3"], false),
			(vec!["Lighting.Glow=Hit@0.3"], false),
			(vec!["Lighting.Plain=Hit@0.3"], true),
			(vec!["Lighting.Kept=Lighting.Plain@0.2", "Lighting.Plain=Hit@0.3"], false),
			(vec!["Lighting.Looks=Hit@0.3"], true),
			(vec!["Lighting.Looks.Sky=Lighting@0.3"], true),
			(vec!["Lighting.Kept=Lighting.Looks@0.2", "Lighting.Looks=Hit@0.3"], false),
		] {
			let playback = Playback { actions: moves.iter().map(|text| spec::parent(text).unwrap()).collect(), ..Default::default() };
			assert_eq!(playback.resolve(&document).unwrap().changes_only_lighting(&document), only, "{moves:?}");
			// (what it says by the whole walk: the parts drawn stay the file's)
			let undo = state_at(&playback, &mut document, 0.4);
			let parts = crate::scene::extract::extract(&document).parts.len();
			undo.restore(&mut document);
			assert_eq!(parts == crate::scene::extract::extract(&document).parts.len(), only, "{moves:?}");
		}
		// (a GUI is drawn from all it holds: an effect or a Folder that comes into one, or leaves it, changes it)
		let hit = resolve(&document, "Hit").unwrap()[0];
		let sign = document.dom.insert(hit, rbx_dom_weak::InstanceBuilder::new("SurfaceGui").with_name("Sign"));
		let label = document.dom.insert(sign, rbx_dom_weak::InstanceBuilder::new("TextLabel").with_name("Label"));
		let held = document.dom.insert(label, rbx_dom_weak::InstanceBuilder::new("Folder").with_name("Held"));
		document.dom.insert(held, rbx_dom_weak::InstanceBuilder::new("BlurEffect").with_name("Blur"));
		for (parent, only) in [
			("Lighting.Looks=Lighting", true),
			("Lighting.Looks=Hit.Sign", false),
			("Lighting.Looks.Sky=Hit.Sign.Label", false),
			("Hit.Sign.Label.Held=Lighting", false),
			("Hit.Sign.Label.Held.Blur=Lighting", false),
		] {
			let playback = Playback { actions: vec![spec::parent(&format!("{parent}@0.3")).unwrap()], ..Default::default() };
			assert_eq!(playback.resolve(&document).unwrap().changes_only_lighting(&document), only, "{parent}");
		}
	}

	/// A playback that says it changes only the look leaves the rest of the scene as the file has it, at each moment: random moves of post effects,
	/// Skies, Atmospheres and Folders between GUIs, their frames, a character, cameras, the Terrain, the Lighting and out of the world, and
	/// effects that are switched off.
	#[test]
	fn a_playback_of_the_look_alone_leaves_the_rest_as_the_file_has_it() {
		use crate::scene::extract;
		use rbx_dom_weak::{InstanceBuilder, WeakDom};
		// (each instance with the index of what holds it)
		let instances: [(&str, Option<usize>, &str); 33] = [
			("Workspace", None, "Workspace"),
			("Workspace.Floor", Some(0), "Part"),
			("Workspace.Floor.Sign", Some(1), "SurfaceGui"),
			("Workspace.Floor.Sign.Label", Some(2), "TextLabel"),
			("Workspace.Floor.Sign.Held", Some(2), "Folder"),
			("Workspace.Floor.Sign.Held.Rays", Some(4), "SunRaysEffect"),
			("Workspace.Floor.Tag", Some(1), "BillboardGui"),
			("Workspace.Floor.Tag.Row", Some(6), "Frame"),
			("Workspace.Rig", Some(0), "Model"),
			("Workspace.Rig.Humanoid", Some(8), "Humanoid"),
			("Workspace.Rig.Torso", Some(8), "Part"),
			("Workspace.Rig.Mark", Some(8), "Highlight"),
			("Workspace.Camera", Some(0), "Camera"),
			("Workspace.Side", Some(0), "Camera"),
			("Workspace.Terrain", Some(0), "Terrain"),
			("Workspace.Terrain.Clouds", Some(14), "Clouds"),
			("Workspace.Fx", Some(0), "Folder"),
			("Workspace.Fx.Blur", Some(16), "BlurEffect"),
			("Workspace.Fx.Deep", Some(16), "Folder"),
			("Workspace.Fx.Deep.Glow", Some(18), "BloomEffect"),
			("StarterGui", None, "StarterGui"),
			("StarterGui.Screen", Some(20), "ScreenGui"),
			("StarterGui.Screen.View", Some(21), "ViewportFrame"),
			("StarterGui.Screen.View.Ball", Some(22), "Part"),
			("StarterGui.Screen.View.Stars", Some(22), "Sky"),
			("ReplicatedStorage", None, "ReplicatedStorage"),
			("ReplicatedStorage.Haze", Some(25), "DepthOfFieldEffect"),
			("ReplicatedStorage.Haze.Shade", Some(26), "Part"),
			("Lighting", None, "Lighting"),
			("Lighting.Sky", Some(28), "Sky"),
			("Lighting.Air", Some(28), "Atmosphere"),
			("Lighting.Look", Some(28), "Folder"),
			("Lighting.Look.Tint", Some(31), "ColorCorrectionEffect"),
		];
		let mut place = WeakDom::new(InstanceBuilder::new("DataModel"));
		let mut made: Vec<Ref> = Vec::new();
		for (path, holder, class) in instances {
			let holder = holder.map_or(place.root_ref(), |index| made[index]);
			made.push(place.insert(holder, InstanceBuilder::new(class).with_name(path.rsplit('.').next().unwrap())));
		}
		place.get_by_ref_mut(made[0]).unwrap().properties.insert("CurrentCamera".into(), Variant::Ref(made[12]));
		place.get_by_ref_mut(made[3]).unwrap().properties.insert("BackgroundTransparency".into(), Variant::Float32(1.0));
		let mut bytes = Vec::new();
		rbx_binary::to_writer(&mut bytes, &place, place.root().children()).unwrap();
		let mut document = crate::scene::load::read_bytes(&bytes).unwrap();
		let file = extract::extract(&document);
		assert_eq!((file.guis.len(), file.parts.len()), (3, 2), "the GUIs and the parts of the world");
		let moved: Vec<usize> = (0..instances.len()).filter(|&index| matches!(instances[index].2, "Folder" | "Sky" | "Atmosphere") || instances[index].2.ends_with("Effect")).collect();
		let mut state = 1u64;
		let mut below = |count: usize| {
			state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
			(state >> 33) as usize % count
		};
		let (mut alone, mut more) = (0, 0);
		for case in 0..400 {
			let mut parents = instances.map(|(_, parent, _)| parent);
			let mut actions = Vec::new();
			for at in 1..=1 + below(3) {
				let index = moved[below(moved.len())];
				let (target, _, class) = instances[index];
				if class.ends_with("Effect") && below(3) == 0 {
					actions.push(serde_json::json!({"at": at, "target": target, "set": {"Enabled": false}}));
					continue;
				}
				let to = below(instances.len());
				// (a playback refuses to put anything under what the file has in it, moved out by then or not)
				let mut above = std::iter::successors(Some(to), |&index| parents[index]).chain(std::iter::successors(Some(to), |&index| instances[index].1));
				let out = above.any(|holder| holder == index);
				actions.push(serde_json::json!({"at": at, "target": target, "parent": if out { "" } else { instances[to].0 }}));
				parents[index] = (!out).then_some(to);
			}
			let playback: Playback = serde_json::from_value(serde_json::json!({"actions": actions})).unwrap();
			if !playback.resolve(&document).unwrap().changes_only_lighting(&document) {
				more += 1;
				continue;
			}
			alone += 1;
			for time in [0.5, 1.5, 2.5, 3.5] {
				let undo = state_at(&playback, &mut document, time);
				let mut kept = file.clone();
				kept.set_environment(extract::environment(&document).unwrap_or_default());
				assert!(kept == extract::extract(&document), "case {case} at {time} s: {actions:?}");
				undo.restore(&mut document);
			}
		}
		assert!(alone > 80 && more > 80, "{alone} of the look alone, {more} of more");
	}

	/// `--disable ""` takes every effect out, not the look they play in: a post effect, Sky or Atmosphere
	/// is switched only when its path or class is named (a cutscene's own Sky drew r-object's default one)
	#[test]
	fn a_broad_disable_leaves_the_lighting_alone() {
		let mut document = effect();
		let corrected = |playback: &Playback, document: &mut Document| {
			let undo = state_at(playback, document, 0.4);
			let environment = crate::scene::extract::environment(document).unwrap();
			undo.restore(document);
			environment.effects.iter().any(|effect| matches!(effect, crate::scene::environment::PostEffect::ColorCorrection { .. }))
		};
		let disabled = |target: &str, class: Option<&str>| Playback {
			actions: vec![spec::parent("Hit.Impact=Lighting@0.3").unwrap(), Action { target: target.into(), enabled: Some(false), force: true, class: class.map(str::to_string), ..Default::default() }],
			..Default::default()
		};
		assert!(corrected(&disabled("", None), &mut document), "everything disabled: the impact frame still grades the frame");
		assert!(corrected(&disabled("Hit", None), &mut document), "its effect disabled: the same");
		assert!(!corrected(&disabled("Hit.Impact", None), &mut document), "named, it is switched off");
		assert!(!corrected(&disabled("Hit", Some("ColorCorrectionEffect")), &mut document), "its class named, the same");
	}

	#[test]
	fn command_line_events() {
		let action = spec::set("Lighting.Grade.TintColor=#ff8000@0.5").unwrap();
		assert_eq!((action.at, action.target.as_str()), (0.5, "Lighting.Grade"));
		assert_eq!(action.set["TintColor"], serde_json::json!([1.0, 128.0 / 255.0, 0.0]));
		assert_eq!(spec::set("Lighting.ExposureCompensation-=2").unwrap().set["ExposureCompensation"], serde_json::json!({"add": -2.0}));
		assert_eq!(spec::set("Effect[\"A.B\"].Enabled=false").unwrap().target, "Effect[\"A.B\"]");
		assert!(spec::set("Brightness=2").is_err(), "an instance and its property");
		// JSON arrays as a playback file writes them: a UDim2, a NumberSequence; bare commas as before,
		// and what is no JSON stays text
		assert_eq!(spec::set("Live.FloorRings.Ring1.Size=[0.3,0,0.3,0]").unwrap().set["Size"], serde_json::json!([0.3, 0, 0.3, 0]));
		assert_eq!(spec::value("[[0, 1, 0], [1, 0, 0]]"), serde_json::json!([[0, 1, 0], [1, 0, 0]]));
		assert_eq!(spec::value("0.3,0,0.3,0"), serde_json::json!([0.3, 0.0, 0.3, 0.0]));
		assert_eq!(spec::value("[0.3,0,0.3"), serde_json::json!("[0.3,0,0.3"));
		assert_eq!(spec::set("Ring.Size+=[0.1,0,0.1,0]").unwrap().set["Size"], serde_json::json!({"add": [0.1, 0.0, 0.1, 0.0]}));
		let tween = spec::tween("Lighting.Ambient=0.2,0,0@1+0.25:Exponential:In:reverses:repeat=2:delay=0.1:class=Light").unwrap();
		assert_eq!((tween.at, tween.duration, tween.delay, tween.repeat_count, tween.reverses), (1.0, 0.25, 0.1, 2, true));
		assert_eq!((tween.easing.as_deref(), tween.direction.as_deref(), tween.class.as_deref()), (Some("Exponential"), Some("In"), Some("Light")));
		assert_eq!(tween.to, Some(serde_json::json!([0.2, 0.0, 0.0])));
		let plain = spec::tween("Lighting.Brightness=0").unwrap();
		assert_eq!((plain.at, plain.duration, plain.easing.as_deref()), (0.0, 1.0, None));
		assert!(spec::tween("Lighting.Brightness=0:Wobbly").is_err());
		let parent = spec::parent("Hit.Impact=Lighting@0.3").unwrap();
		assert_eq!((parent.target.as_str(), parent.parent.as_deref(), parent.at), ("Hit.Impact", Some("Lighting"), 0.3));
	}

	/// The command line's --disable / --enable (forced switches) win over what a recording switches,
	/// sets and parents for everything they reach, what it parents under them included; a later
	/// forced switch takes over
	#[test]
	fn forced_switches_win_over_the_playback() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		let mut model = ModelBuilder::new("Sim");
		let streak = model.part(&PartSpec { name: "Streak".into(), transparency: 1.0, ..PartSpec::default() });
		let a0 = model.child(streak, InstanceBuilder::new("Attachment").with_name("A0"));
		let a1 = model.child(streak, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(4.0, 0.0, 0.0)))));
		model.child(streak, InstanceBuilder::new("Beam").with_name("Ray").with_property("Enabled", false).with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1)));
		model.child(a0, InstanceBuilder::new("ParticleEmitter").with_name("Sparks").with_property("Enabled", false).with_property("Rate", 20.0f32));
		let blade = model.part(&PartSpec { name: "Blade".into(), transparency: 1.0, ..PartSpec::default() });
		model.child(blade, InstanceBuilder::new("ParticleEmitter").with_name("Glint").with_property("Rate", 20.0f32));
		let mut document = model.into_document();
		let sparks = resolve(&document, "Sim.Streak.A0.Sparks").unwrap()[0];
		let glint = resolve(&document, "Sim.Blade.Glint").unwrap()[0];
		let switch = |at: f32, target: &str, on: bool, force: bool| Action { at, target: target.into(), enabled: Some(on), force, ..Default::default() };
		// as r-engine records an effect: out of the world at 0, parented in and switched on when it appears
		let recording = Playback {
			actions: vec![
				spec::parent("Sim.Streak=nil@0").unwrap(),
				spec::parent("Sim.Streak=Sim@1").unwrap(),
				switch(1.0, "Sim.Streak.Ray", true, false),
				switch(1.0, "Sim.Streak.A0.Sparks", true, false),
				spec::set("Sim.Streak.Ray.Enabled=true@1.1").unwrap(),
				Action { at: 1.2, target: "Sim.Streak.A0.Sparks".into(), emit: Some(Emit::Count(10)), ..Default::default() },
				spec::parent("Sim.Blade=Sim.Streak@1").unwrap(),
			],
			..Default::default()
		};
		let enabled = |document: &Document, path: &str| props::bool(document.dom.get_by_ref(resolve(document, path).unwrap()[0]).unwrap(), "Enabled", true);
		let at = |playback: &Playback, document: &mut Document, time: f32| -> (bool, bool, bool, usize, usize) {
			let playback = Playback { time, ..playback.clone() };
			let resolved = playback.resolve(document).unwrap();
			let undo = resolved.apply_state(document).unwrap();
			let state = (enabled(document, "Sim.Streak.Ray"), enabled(document, "Sim.Streak.A0.Sparks"), resolved.timelines[&sparks].enabled_at(time) || resolved.timelines[&glint].enabled_at(time), resolved.timelines[&sparks].emits.len(), crate::scene::extract::extract(document).beams.len());
			undo.restore(document);
			state
		};
		assert_eq!(at(&recording, &mut document, 1.5), (true, true, true, 1, 1), "the recording alone");

		let mut disabled = recording.clone();
		disabled.actions.push(switch(0.0, "Sim.Streak", false, true));
		assert_eq!(at(&disabled, &mut document, 1.5), (false, false, false, 0, 0), "disabled from 0: nothing switches it on, sets it or emits");
		assert!(!enabled(&{
			let playback = Playback { time: 1.5, ..disabled.clone() };
			playback.resolve(&document).unwrap().apply_state(&mut document).unwrap();
			document
		}, "Sim.Streak.Blade.Glint"), "what the recording parents under it is disabled too");

		let mut document = {
			let mut model = ModelBuilder::new("Sim");
			let streak = model.part(&PartSpec { name: "Streak".into(), transparency: 1.0, ..PartSpec::default() });
			let a0 = model.child(streak, InstanceBuilder::new("Attachment").with_name("A0"));
			let a1 = model.child(streak, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(4.0, 0.0, 0.0)))));
			model.child(streak, InstanceBuilder::new("Beam").with_name("Ray").with_property("Enabled", false).with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1)));
			model.into_document()
		};
		let mut bisected = Playback { actions: vec![switch(1.0, "Sim.Streak.Ray", true, false), switch(0.0, "Sim.Streak", false, true), switch(1.3, "Sim.Streak.Ray", true, true), switch(2.0, "Sim.Streak.Ray", false, false)], ..Default::default() };
		let ray = |playback: &Playback, document: &mut Document, time: f32| {
			let undo = state_at(playback, document, time);
			let on = crate::scene::extract::extract(document).beams.len() == 1;
			undo.restore(document);
			on
		};
		assert!(!ray(&bisected, &mut document, 1.2), "still forced off");
		assert!(ray(&bisected, &mut document, 1.5) && ray(&bisected, &mut document, 2.5), "forced on from 1.3, whatever the playback switches after");
		bisected.actions.iter_mut().for_each(|action| action.force = false);
		assert!(!ray(&bisected, &mut document, 2.5), "unforced, the last switch wins");
	}

	/// A clock that a script changes from some frame on is, before that, the one the file holds: as ClockTime, as TimeOfDay alone (an
	/// r-engine recording's) or not at all. A key back to a value nothing holds writes nothing.
	#[test]
	fn a_recorded_clock_starts_from_what_the_file_holds() {
		use rbx_dom_weak::{InstanceBuilder, WeakDom};
		use serde_json::json;
		let tween = |property: &str| -> Playback {
			serde_json::from_value(json!({"tweens": [{"target": "Lighting", "property": property, "keys": [{"at": 0.5, "value": {"initial": true}}, {"at": 0.52, "value": 8}]}]})).unwrap()
		};
		// A Lighting with neither property gets the class's TimeOfDay (14:00:00). A scene without a Lighting gets Environment::default().
		for (held, start) in [(Some(("TimeOfDay", Variant::String("06:30:00".into()))), 6.5f32), (Some(("ClockTime", Variant::Float32(7.25))), 7.25), (None, 14.0)] {
			let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
			let root = dom.root_ref();
			let mut lighting = InstanceBuilder::new("Lighting").with_name("Lighting");
			if let Some((name, value)) = held {
				lighting = lighting.with_property(name, value);
			}
			dom.insert(root, lighting);
			let mut document = Document::new(dom);
			assert_eq!(crate::scene::extract::environment(&document).unwrap().clock_time, start, "before playback");
			for (at, hour) in [(0.0f32, start), (1.0, 8.0)] {
				let undo = tween("ClockTime").resolve_at(&document, at).unwrap().apply_state(&mut document).unwrap();
				assert_eq!(crate::scene::extract::extract(&document).environment.clock_time, hour, "at {at} s, from {start}");
				undo.restore(&mut document);
			}
			// a tween without a start and a relative set go from it too
			let mut hour = |playback: serde_json::Value, at: f32| -> f32 {
				let playback: Playback = serde_json::from_value(playback).unwrap();
				let undo = playback.resolve_at(&document, at).unwrap().apply_state(&mut document).unwrap();
				let hour = crate::scene::extract::extract(&document).environment.clock_time;
				undo.restore(&mut document);
				hour
			};
			let later = json!({"tweens": [{"target": "Lighting", "property": "ClockTime", "to": 18, "at": 0.0, "duration": 1.0, "easing": "Linear"}]});
			assert!((hour(later.clone(), 0.5) - (start + 18.0) / 2.0).abs() < 0.5, "half way from {start} to 18: {}", hour(later.clone(), 0.5));
			assert_eq!(hour(later, 1.5), 18.0);
			assert_eq!(hour(json!({"actions": [{"at": 0.0, "target": "Lighting", "set": {"ClockTime": {"add": 4}}}]}), 0.5), start + 4.0);
			for at in [0.0, 0.51, 1.0] {
				tween("NoSuchProperty").resolve_at(&document, at).unwrap().apply_state(&mut document).unwrap().restore(&mut document);
			}
		}
	}

	/// A tween to a value its property can't take is refused with the message a set of it gets, at every moment; what the
	/// property takes plays on.
	#[test]
	fn a_tween_takes_the_values_a_set_takes() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use serde_json::json;
		let mut model = ModelBuilder::new("Fx");
		let block = model.part(&PartSpec { name: "Block".into(), ..PartSpec::default() });
		model.child(block, InstanceBuilder::new("ParticleEmitter").with_name("Dust"));
		model.child(block, InstanceBuilder::new("Decal").with_name("Face"));
		let gui = model.child(block, InstanceBuilder::new("SurfaceGui").with_name("Gui"));
		model.child(gui, InstanceBuilder::new("TextLabel").with_name("Label"));
		let mut document = model.into_document();
		let mut drawn = |playback: &Playback, at: f32| -> Result<()> {
			playback.resolve_at(&document, at)?.apply_state(&mut document)?.restore(&mut document);
			Ok(())
		};
		let tweens = |(target, class): (&str, &str), property: &str, value: &serde_json::Value| {
			let tween = Tween { target: target.into(), property: property.into(), duration: 1.0, ..Default::default() };
			let key = |at: f32, value: &serde_json::Value| TweenKey { at, value: value.clone(), ..Default::default() };
			[
				Tween { to: Some(value.clone()), ..tween.clone() },
				Tween { keys: vec![key(0.0, value), key(1.0, value)], ..tween.clone() },
				Tween { target: "Fx".into(), class: Some(class.into()), to: Some(value.clone()), ..tween },
			]
		};
		let (block, dust, face, label) = (("Fx.Block", "BasePart"), ("Fx.Block.Dust", "ParticleEmitter"), ("Fx.Block.Face", "Decal"), ("Fx.Block.Gui.Label", "TextLabel"));
		for (target, property, value) in [
			(block, "Size", json!(5)),
			(block, "Size", json!("big")),
			(block, "Size", json!([1, 2])),
			(block, "Transparency", json!([1, 2, 3])),
			(block, "Transparency", json!("half")),
			(block, "Color", json!("red")),
			(block, "Color", json!(5)),
			(block, "CFrame", json!([3, 1, 0])),
			(block, "Anchored", json!(5)),
			(block, "Material", json!("Neon")),
			(dust, "Lifetime", json!([1, 2, 3])),
			(face, "Texture", json!(5)),
			(label, "Size", json!([1, 2, 3])),
		] {
			let set = Playback { actions: vec![Action { target: target.0.into(), set: [(property.into(), value.clone())].into(), ..Default::default() }], ..Default::default() };
			let refused = drawn(&set, 0.5).expect_err("a refused set").root_cause().to_string();
			for value in [value.clone(), json!({"add": value})] {
				// (a number is added to every number of a value)
				if value["add"].is_number() && matches!(property, "Size" | "Color") {
					continue;
				}
				for tween in tweens(target, property, &value) {
					let error = drawn(&Playback { tweens: vec![tween], ..Default::default() }, 0.5).expect_err(&format!("{property} {value}"));
					assert_eq!(format!("{error:#}"), format!("playback: {}.{property}: {refused}", target.0));
				}
			}
		}
		for (target, property, value) in [
			(block, "Size", json!([1, 2, 3])),
			(block, "Size", json!({"add": 1})),
			(block, "Size", json!({"add": [0, 1, 0]})),
			(block, "Size", json!(["inf", 1, 1])),
			(block, "Transparency", json!("nan")),
			(block, "Transparency", json!({"add": "inf"})),
			(block, "Anchored", json!(false)),
			(block, "Material", json!(288)),
			(block, "CFrame", json!([0, 1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1])),
			(block, "CFrame", json!({"add": [0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]})),
			(block, "Position", json!({"add": [0, 1, 0]})),
			(block, "Orientation", json!([0, 90, 0])),
			(block, "Rotation", json!({"add": [0, 90, 0]})),
			(block, "Transparancy", json!(5)),
			(dust, "Size", json!(2)),
			(dust, "Size", json!({"add": 1})),
			(dust, "Size", json!([[0, 1, 0], [1, 0, 0]])),
			(dust, "Color", json!([1, 0, 0])),
			(dust, "Color", json!([[0, 1, 0, 0], [1, 0, 0, 1]])),
			(dust, "Lifetime", json!(2)),
			(dust, "Lifetime", json!([1, 2])),
			(face, "Texture", json!("rbxassetid://1")),
			(label, "Size", json!([0, 10, "inf", 10])),
			(label, "Text", json!(5)),
		] {
			for tween in tweens(target, property, &value) {
				drawn(&Playback { tweens: vec![tween], ..Default::default() }, 0.5).unwrap_or_else(|error| panic!("{property} {value}: {error:#}"));
			}
		}
	}

	/// An action's `add` that has no number for each of the property's is refused with the message a tween of it gets, where
	/// it would leave the property as it was.
	#[test]
	fn an_action_adds_only_what_the_property_takes() {
		use serde_json::json;
		let mut document = turned_block();
		let mut drawn = |property: &str, add: serde_json::Value, tween: bool| -> Result<Vec3> {
			let playback = if tween { json!({"tweens": [{"target": "Fx.Block", "property": property, "to": {"add": add}}]}) } else { json!({"actions": [{"at": 0, "target": "Fx.Block", "set": {property: {"add": add}}}]}) };
			let undo = serde_json::from_value::<Playback>(playback).unwrap().resolve_at(&document, 0.5)?.apply_state(&mut document)?;
			let size = props::vec3(document.dom.get_by_ref(resolve(&document, "Fx.Block").unwrap()[0]).unwrap(), "Size", Vec3::ZERO);
			undo.restore(&mut document);
			Ok(size)
		};
		for (property, add) in [("Size", json!([1, 2])), ("Size", json!([1, 2, 3, 4])), ("Size", json!("big")), ("Transparency", json!([1, 2, 3])), ("Color", json!([0.1, 0.1])), ("CFrame", json!([0, 1, 0])), ("Anchored", json!(5))] {
			let [set, tween] = [false, true].map(|tween| format!("{:#}", drawn(property, add.clone(), tween).expect_err(&format!("{property} {add}"))));
			assert_eq!(set, tween, "{property} {add}");
			assert!(set.starts_with(&format!("playback: Fx.Block.{property}: ")), "{set}");
		}
		let held = drawn("Transparency", json!(0.1), false).unwrap();
		assert_eq!(drawn("Size", json!([1, 2, 3]), false).unwrap(), held + Vec3::new(1.0, 2.0, 3.0));
		assert_eq!(drawn("Size", json!(1), false).unwrap(), held + Vec3::ONE);
		for (property, add) in [("Color", json!(0.1)), ("CFrame", json!([0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])), ("Position", json!([0, 1, 0])), ("NoSuchProperty", json!(1))] {
			drawn(property, add.clone(), false).unwrap_or_else(|error| panic!("{property} {add}: {error:#}"));
		}
	}

	#[test]
	fn a_cframe_turns_on_the_way() {
		let quarter = cframe_json(Affine3A::from_rotation_y(std::f32::consts::FRAC_PI_2) * Affine3A::from_translation(Vec3::ZERO));
		let halfway = lerp_value(&cframe_json(Affine3A::IDENTITY), &quarter, 0.5);
		let numbers: Vec<f32> = halfway.as_array().unwrap().iter().map(|value| value.as_f64().unwrap() as f32).collect();
		let turned = affine(&numbers, Affine3A::IDENTITY).unwrap();
		// an eighth of a turn, still a rotation (lerping its numbers would shrink it)
		assert!((Vec3::from(turned.matrix3.x_axis).length() - 1.0).abs() < 1e-4);
		assert!((turned.matrix3.x_axis.x - std::f32::consts::FRAC_PI_4.cos()).abs() < 1e-4);
	}

	#[test]
	#[allow(clippy::excessive_precision)]
	fn a_held_key_stays_put() {
		// one of the rock clip's recorded keys (its rotation as the recording rounds it), held for a
		// second between equal keys, then a rise of a stud
		let key = [198.40267944335938, -3.4036407470703125, 202.14102172851562, -0.9160308837890625, -0.1452178955078125, 0.373870849609375, -0.0574798583984375, 0.970062255859375, 0.2359619140625, -0.3969573974609375, 0.1946563720703125, -0.8969573974609375];
		let key = affine(&key, Affine3A::IDENTITY).unwrap();
		let risen = Affine3A::from_translation(Vec3::Y) * key;
		let track = Track { referent: Ref::none(), rest: key, keys: vec![(0.0, key, None, None), (1.0, key, None, None), (1.5, risen, None, None)].into(), physics_from: None };
		for frame in 0..=60 {
			assert_eq!(track.pose(frame as f32 / 60.0), key, "frame {frame}");
		}
		let halfway = Vec3::from(track.pose(1.25).translation) - Vec3::from(key.translation);
		assert!((halfway - Vec3::Y * 0.5).length() < 1e-4, "rises from it: {halfway}");
	}

	#[test]
	fn a_moving_part_keeps_its_random_draws() {
		// Studio draws a part's material offsets once per part and load, not again as it moves; r-object
		// draws them from the part's seed, which stays the one of where it was loaded whatever a
		// moment's motion, resizing or rounding makes of it. CrackedLava rocks held still between equal
		// keys changed their cracks from frame to frame: the lerp between the keys lands a bit off them
		// at some moments, and the offsets were drawn from that position.
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::extract::extract;
		let held = Vec3::new(198.40268, -3.4036407, 202.14102);
		let mut model = ModelBuilder::new("Rocks");
		model.part(&PartSpec { name: "Rock".into(), cframe: Affine3A::from_translation(held), material: 804, ..PartSpec::default() });
		let mut document = model.into_document();
		let at_rest = extract(&document).parts[0].clone();
		assert_eq!(at_rest.seed, crate::scene::part_seed(held, at_rest.size), "a still part's from where it is");
		// it rises 10 studs, growing, then stays between equal keys
		let key = |at: f32, position: Vec3| MotionKey { at, cframe: position.to_array().to_vec(), easing: None, direction: None };
		let playback = Playback {
			motion: vec![Motion { target: "Rocks.Rock".into(), keys: vec![key(0.0, held - Vec3::Y * 10.0), key(0.5, held), key(2.0, held)], relative: false, tagged: None, physics_from: None }],
			tweens: vec![spec::tween("Rocks.Rock.Size=4,2,2@0+0.5:Linear").unwrap()],
			..Default::default()
		};
		let mut moved = 0;
		for frame in 0..=120 {
			let time = frame as f32 / 60.0;
			let undo = state_at(&playback, &mut document, time);
			let part = extract(&document).parts[0].clone();
			assert_eq!(part.seed, at_rest.seed, "at {time} s");
			moved += (part.cframe != at_rest.cframe || part.size != at_rest.size) as usize;
			undo.restore(&mut document);
		}
		assert!(moved > 30, "it moved ({moved} frames)");
		// and in copies of the document (a clip's threads each change one), made before or while it moves
		let mut before = document.copy();
		let _ = state_at(&playback, &mut before, 0.25);
		assert_eq!(extract(&before).parts[0].seed, at_rest.seed);
		let undo = state_at(&playback, &mut document, 0.25);
		let during = document.copy();
		undo.restore(&mut document);
		assert_eq!(extract(&during).parts[0].seed, at_rest.seed);
	}

	#[test]
	fn a_tagged_motion_moves_only_the_tagged_sibling() {
		// a path names every same-named sibling: a map's "Models.Part" is one CameraFollow
		// mist host and 49 floors, and a clip's follower motion moved the floors to the camera too
		use crate::scene::build::{ModelBuilder, PartSpec};
		let mut model = ModelBuilder::new("Map");
		let host = model.part(&PartSpec { name: "Part".into(), transparency: 1.0, ..PartSpec::default() });
		let floor = model.part(&PartSpec { name: "Part".into(), cframe: Affine3A::from_translation(Vec3::new(50.0, 0.0, 0.0)), ..PartSpec::default() });
		let mut document = model.into_document();
		document.dom.get_by_ref_mut(host).unwrap().properties.insert(rbx_dom_weak::ustr("Tags"), Variant::Tags(rbx_dom_weak::types::Tags::from(vec!["CameraFollow".to_string()])));
		let key = |at: f32| MotionKey { at, cframe: vec![0.0, 100.0, 0.0], easing: None, direction: None };
		let playback = Playback { motion: vec![Motion { target: "Map.Part".into(), keys: vec![key(0.0), key(1.0)], relative: false, tagged: Some(super::super::follow::TAG.to_string()), physics_from: None }], ..Default::default() };
		let undo = state_at(&playback, &mut document, 0.5);
		assert_eq!(rest_cframe(&document, host).unwrap().translation.y, 100.0, "the tagged host moves");
		assert_eq!(Vec3::from(rest_cframe(&document, floor).unwrap().translation), Vec3::new(50.0, 0.0, 0.0), "its untagged sibling stays");
		undo.restore(&mut document);
	}

	/// What every reader of a content value draws (`props::content` over both its names).
	fn drawn(document: &Document, path: &str, property: &str) -> Option<String> {
		let instance = document.dom.get_by_ref(resolve(document, path).unwrap()[0]).unwrap();
		let names = crate::scene::load::content_names(instance.class.as_str(), property).unwrap();
		props::content(instance, &[names.content, names.legacy])
	}

	/// An effect as a file brings it: saved and read back, its images and meshes under their Content
	/// names alone (TextureContent, ImageContent, MeshContent).
	fn saved_effect() -> Document {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Content;
		let uri = |id: u32| Content::from_uri(format!("rbxassetid://{id}"));
		let mut model = ModelBuilder::new("Crater");
		let plane = model.part(&PartSpec { name: "Plane".into(), ..PartSpec::default() });
		model.child(plane, InstanceBuilder::new("Decal").with_name("Veins").with_property("TextureContent", uri(1)));
		model.child(plane, InstanceBuilder::new("Texture").with_name("Cracks").with_property("TextureContent", uri(2)));
		let a0 = model.child(plane, InstanceBuilder::new("Attachment").with_name("A0"));
		let a1 = model.child(plane, InstanceBuilder::new("Attachment").with_name("A1"));
		model.child(a0, InstanceBuilder::new("ParticleEmitter").with_name("Embers").with_property("TextureContent", uri(3)));
		model.child(plane, InstanceBuilder::new("Beam").with_name("Arc").with_property("Attachment0", a0).with_property("Attachment1", a1).with_property("TextureContent", uri(4)));
		model.child(plane, InstanceBuilder::new("Trail").with_name("Streak").with_property("Attachment0", a0).with_property("Attachment1", a1).with_property("TextureContent", uri(5)));
		let rock = model.part(&PartSpec { class: "MeshPart", name: "Rock".into(), ..PartSpec::default() });
		model.set(rock, "MeshContent", uri(6));
		model.set(rock, "TextureContent", uri(7));
		let gui = model.child(plane, InstanceBuilder::new("SurfaceGui").with_name("Sign"));
		model.child(gui, InstanceBuilder::new("ImageLabel").with_name("Icon").with_property("ImageContent", uri(8)));
		crate::scene::load::read_bytes(&model.to_rbxm().unwrap()).unwrap()
	}

	#[test]
	fn a_content_id_sets_the_content_drawn() {
		// a reused crater plane's Decal swapped to ember veins with `set {"Texture": ...}` kept its
		// old image: the set landed on a Texture property beside the TextureContent r-object draws from
		let mut document = saved_effect();
		let swaps = [
			("Crater.Plane.Veins", "Texture", 11),
			("Crater.Plane.Cracks", "Texture", 12),
			("Crater.Plane.A0.Embers", "Texture", 13),
			("Crater.Plane.Arc", "Texture", 14),
			("Crater.Plane.Streak", "Texture", 15),
			("Crater.Rock", "MeshId", 16),
			("Crater.Rock", "TextureID", 17),
			("Crater.Plane.Sign.Icon", "Image", 18),
		];
		let before: Vec<Option<String>> = swaps.iter().map(|(path, property, _)| drawn(&document, path, property)).collect();
		let playback = Playback {
			actions: swaps.iter().map(|(path, property, id)| Action { at: 0.2, target: path.to_string(), set: [(property.to_string(), serde_json::json!(format!("rbxassetid://{id}")))].into(), ..Default::default() }).collect(),
			..Default::default()
		};
		let undo = state_at(&playback, &mut document, 0.3);
		for (path, property, id) in swaps {
			assert_eq!(drawn(&document, path, property), Some(format!("rbxassetid://{id}")), "{path}.{property}");
		}
		// and what the scene takes from them: the emitter's, beam's and trail's textures, the GUI's image, drawn from its own
		let scene = crate::scene::extract::extract(&document);
		assert_eq!(scene.particles.iter().find(|emitter| emitter.path.ends_with("Embers")).unwrap().texture.as_deref(), Some("rbxassetid://13"));
		assert_eq!(scene.beams[0].texture.as_deref(), Some("rbxassetid://14"));
		assert_eq!(scene.trails[0].texture.as_deref(), Some("rbxassetid://15"));
		let crate::scene::guis::ViewportKind::Image(icon) = &scene.guis[0].viewports[0].kind else { panic!("the Sign's image is drawn from its own texture") };
		assert_eq!(icon.image, "rbxassetid://18");
		// the old names stay out of the file's instances, and everything goes back
		let legacy = ["Texture", "TextureID", "MeshId", "Image"].map(rbx_dom_weak::ustr);
		assert!(document.dom.descendants().all(|instance| legacy.iter().all(|name| !instance.properties.contains_key(name))));
		undo.restore(&mut document);
		let after: Vec<Option<String>> = swaps.iter().map(|(path, property, _)| drawn(&document, path, property)).collect();
		assert_eq!(after, before);
	}

	fn character_mesh_rig(ids: bool) -> (Document, Ref) {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Content, Enum};
		let mut model = ModelBuilder::new("Rig");
		let root = model.model;
		model.child(root, InstanceBuilder::new("Humanoid"));
		let mesh = InstanceBuilder::new("CharacterMesh").with_name("Look").with_property("BodyPart", Enum::from_u32(1));
		let mesh = if ids {
			mesh.with_property("MeshId", 11i64).with_property("BaseTextureId", 12i64).with_property("OverlayTextureId", 13i64)
		} else {
			mesh.with_property("MeshContent", Content::from_uri("rbxassetid://11"))
				.with_property("BaseTextureContent", Content::from_uri("rbxassetid://12"))
				.with_property("OverlayTextureContent", Content::from_uri("rbxassetid://13"))
		};
		let look = model.child(root, mesh);
		model.part(&PartSpec { name: "Torso".into(), size: Vec3::new(2.0, 2.0, 1.0), ..Default::default() });
		(model.into_document(), look)
	}

	fn check_character_mesh(document: &Document, mesh_id: i64, texture_id: Option<i64>) {
		let scene = crate::scene::extract::extract(document);
		let torso = scene.parts.iter().find(|part| part.path.ends_with("Torso")).unwrap();
		let uri = |id| format!("rbxassetid://{id}");
		assert!(matches!(&torso.geometry, crate::scene::Geometry::MeshPart { mesh, .. } if mesh == &uri(mesh_id)));
		assert_eq!(torso.texture, texture_id.map(uri));
	}

	/// CharacterMesh.MeshContent and BaseTextureContent: "the two stay in sync." For OverlayTextureContent,
	/// "Setting either OverlayTextureContent or Class.CharacterMesh.OverlayTextureId updates the other".
	/// Source: docs https://create.roblox.com/docs/reference/engine/classes/CharacterMesh
	#[test]
	fn character_mesh_ids_and_content_share_the_r6_limbs_timeline() {
		use serde_json::json;
		let set = |at: f32, property: &str, value| Action { at, target: "Rig.Look".into(), set: [(property.to_string(), value)].into(), ..Default::default() };
		let large = 9_007_199_254_740_993i64;
		let playback = Playback {
			actions: vec![
				set(0.1, "MeshId", json!(large)),
				set(0.1, "BaseTextureId", json!(22)),
				set(0.1, "OverlayTextureId", json!(0)),
				set(0.2, "MeshContent", json!("rbxassetid://31")),
				set(0.2, "OverlayTextureContent", json!("rbxassetid://33")),
				set(0.3, "OverlayTextureContent", json!("")),
				set(0.4, "BaseTextureContent", json!("")),
				set(0.5, "MeshId", json!({"initial": true})),
				set(0.5, "BaseTextureContent", json!({"initial": true})),
			],
			..Default::default()
		};
		for ids in [false, true] {
			let (mut document, look) = character_mesh_rig(ids);
			for (time, mesh, texture) in [(0.15, large, Some(22)), (0.25, 31, Some(33)), (0.35, 31, Some(22)), (0.45, 31, None), (0.55, 11, Some(12))] {
				let undo = state_at(&playback, &mut document, time);
				check_character_mesh(&document, mesh, texture);
				let props = &document.dom.get_by_ref(look).unwrap().properties;
				let Some(Variant::Content(content)) = props.get(&rbx_dom_weak::ustr("MeshContent")) else { panic!("missing MeshContent") };
				assert_eq!(content.as_uri(), Some(format!("rbxassetid://{mesh}").as_str()));
				if ids {
					assert_eq!(props.get(&rbx_dom_weak::ustr("MeshId")), Some(&Variant::Int64(mesh)));
				}
				undo.restore(&mut document);
				check_character_mesh(&document, 11, Some(13));
			}
		}
	}

	#[test]
	fn character_mesh_ids_and_content_keep_their_types() {
		use serde_json::json;
		let (document, _) = character_mesh_rig(false);
		for (name, value) in [("MeshContent", json!(42)), ("MeshId", json!("rbxassetid://42")), ("BaseTextureId", json!(u64::MAX)), ("OverlayTextureId", json!(1.5))] {
			let action = Action { target: "Rig.Look".into(), set: [(name.to_string(), value)].into(), ..Default::default() };
			let playback = Playback { actions: vec![action], ..Default::default() };
			assert!(playback.resolve(&document).is_err(), "{name}");
		}
	}

	#[test]
	fn character_mesh_numeric_keys_step_like_content_and_keep_the_exact_id() {
		use serde_json::json;
		let large = 9_007_199_254_740_993i64;
		let (mut document, look) = character_mesh_rig(true);
		for property in ["MeshId", "MeshContent"] {
			let key = |at, id: i64| TweenKey {
				at,
				value: if property == "MeshId" { json!(id) } else { json!(format!("rbxassetid://{id}")) },
				..Default::default()
			};
			let tween = Tween { target: "Rig.Look".into(), property: property.into(), keys: vec![key(0.0, 11), key(1.0, large)], ..Default::default() };
			let playback = Playback { tweens: vec![tween], ..Default::default() };
			for (time, mesh) in [(0.5, 11), (1.0, large), (1.1, large)] {
				let undo = state_at(&playback, &mut document, time);
				check_character_mesh(&document, mesh, Some(13));
				let props = &document.dom.get_by_ref(look).unwrap().properties;
				assert_eq!(props.get(&rbx_dom_weak::ustr("MeshId")), Some(&Variant::Int64(mesh)));
				undo.restore(&mut document);
			}
		}
	}

	/// CharacterMesh.OverlayTextureContent: "both reflect the same texture."
	/// Source: docs https://create.roblox.com/docs/reference/engine/classes/CharacterMesh
	#[test]
	fn character_mesh_keys_and_live_changes_update_both_names() {
		use serde_json::json;
		let (mut document, look) = character_mesh_rig(true);
		let keys = Playback {
			tweens: vec![Tween {
				target: "Rig.Look".into(),
				property: "OverlayTextureContent".into(),
				keys: vec![TweenKey { at: 0.0, value: json!(""), ..Default::default() }],
				..Default::default()
			}],
			..Default::default()
		};
		let undo = state_at(&keys, &mut document, 0.0);
		check_character_mesh(&document, 11, Some(12));
		undo.restore(&mut document);

		let mut playback = Playback { frames: Some(vec![0.0]), ..Default::default() };
		let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.0, false, false).unwrap();
		for (at, name, value, id) in [(0.1, "OverlayTextureContent", json!("rbxassetid://23"), 23), (0.2, "OverlayTextureId", json!(0), 0)] {
			playback.frames.as_mut().unwrap().push(at);
			playback.actions.push(Action { at, target: "Rig.Look".into(), set: [(name.to_string(), value)].into(), ..Default::default() });
			overlay.switch_to_file(&mut document);
			let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
			assert_eq!(grown.anew, None);
			overlay.switch_to_applied(&mut document);
			live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
			check_character_mesh(&document, 11, Some(if id == 0 { 12 } else { id }));
			let props = &document.dom.get_by_ref(look).unwrap().properties;
			assert_eq!(props.get(&rbx_dom_weak::ustr("OverlayTextureId")), Some(&Variant::Int64(id)));
		}
		overlay.switch_to_file(&mut document);
		check_character_mesh(&document, 11, Some(13));
	}

	#[test]
	fn material_properties_play_back_under_either_name() {
		use rbx_dom_weak::{InstanceBuilder, WeakDom, ustr};
		use serde_json::json;

		let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
		let root = dom.root_ref();
		let block = InstanceBuilder::new("Part").with_name("Block").with_property("CFrame", crate::scene::build::cframe(glam::Affine3A::IDENTITY));
		let part = dom.insert(root, block.with_property("MaterialVariantSerialized", "Saved"));
		let service = dom.insert(root, InstanceBuilder::new("MaterialService").with_name("MaterialService").with_property("Use2022MaterialsXml", true));
		let mut document = Document::new(dom);
		let set = |at, target: &str, property: &str, value| Action { at, target: target.into(), set: [(property.to_owned(), value)].into(), ..Default::default() };
		let playback = Playback {
			actions: vec![
				set(1.0, "Block", "MaterialVariant", json!("Other")),
				set(1.0, "MaterialService", "Use2022Materials", json!(false)),
				set(2.0, "Block", "MaterialVariantSerialized", json!("Third")),
				set(2.0, "MaterialService", "Use2022MaterialsXml", json!(true)),
				set(3.0, "Block", "MaterialVariant", json!("")),
				set(3.0, "MaterialService", "Use2022Materials", json!(false)),
				set(4.0, "Block", "MaterialVariant", json!({"initial": true})),
				set(4.0, "MaterialService", "Use2022Materials", json!({"initial": true})),
			],
			..Default::default()
		};
		for (time, name, modern) in [(0.0, "Saved", true), (1.0, "Other", false), (2.0, "Third", true), (3.0, "", false), (4.0, "Saved", true)] {
			let undo = state_at(&playback, &mut document, time);
			let scene = crate::scene::extract::extract(&document);
			assert_eq!(scene.parts[0].material_variant, name, "at {time} s");
			assert_eq!(scene.materials.use_2022, modern, "at {time} s");
			undo.restore(&mut document);
			assert!(!document.dom.get_by_ref(part).unwrap().properties.contains_key(&ustr("MaterialVariant")));
			assert!(!document.dom.get_by_ref(service).unwrap().properties.contains_key(&ustr("Use2022Materials")));
		}
	}

	#[test]
	fn either_name_of_a_content_value_plays_back() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::ContentId;
		// the Content name on a file's instance; the old name and the Content name are one timeline
		let mut document = saved_effect();
		let set = |at: f32, property: &str, value: serde_json::Value| Action { at, target: "Crater.Plane.Sign.Icon".into(), set: [(property.to_string(), value)].into(), ..Default::default() };
		let playback = Playback {
			actions: vec![
				set(0.2, "ImageContent", serde_json::json!("rbxassetid://21")),
				set(0.4, "Image", serde_json::json!("rbxassetid://22")),
				set(0.6, "ImageContent", serde_json::json!({"initial": true})),
				set(0.8, "Image", serde_json::json!("")),
			],
			..Default::default()
		};
		for (time, expected) in [(0.1, Some("rbxassetid://8")), (0.3, Some("rbxassetid://21")), (0.5, Some("rbxassetid://22")), (0.7, Some("rbxassetid://8")), (0.9, None)] {
			let undo = state_at(&playback, &mut document, time);
			assert_eq!(drawn(&document, "Crater.Plane.Sign.Icon", "Image").as_deref(), expected, "at {time} s");
			undo.restore(&mut document);
		}
		// a flipbook: keys under the old name switch the image at each key
		let flipbook = Playback {
			tweens: vec![Tween {
				target: "Crater.Plane.Veins".into(),
				property: "Texture".into(),
				keys: (0..3).map(|frame| TweenKey { at: frame as f32 * 0.1, value: serde_json::json!(format!("rbxassetid://{}", 30 + frame)), ..Default::default() }).collect(),
				..Default::default()
			}],
			..Default::default()
		};
		for (time, frame) in [(0.0, 30), (0.15, 31), (0.2, 32), (0.5, 32)] {
			let undo = state_at(&flipbook, &mut document, time);
			assert_eq!(drawn(&document, "Crater.Plane.Veins", "Texture"), Some(format!("rbxassetid://{frame}")), "at {time} s");
			undo.restore(&mut document);
		}
		// a model built in code under the old name alone (Lune's way): the Content name sets it, both
		// names hold the new value, and an empty one draws none
		let mut model = ModelBuilder::new("Built");
		let part = model.part(&PartSpec { name: "Plane".into(), ..PartSpec::default() });
		model.child(part, InstanceBuilder::new("Decal").with_name("Veins").with_property("Texture", ContentId::from("rbxassetid://1")));
		let mut built = model.into_document();
		let playback = Playback {
			actions: vec![
				Action { at: 0.1, target: "Built.Plane.Veins".into(), set: [("TextureContent".to_string(), serde_json::json!("rbxassetid://2"))].into(), ..Default::default() },
				Action { at: 0.3, target: "Built.Plane.Veins".into(), set: [("Texture".to_string(), serde_json::json!(""))].into(), ..Default::default() },
			],
			..Default::default()
		};
		assert_eq!(drawn(&built, "Built.Plane.Veins", "Texture").as_deref(), Some("rbxassetid://1"));
		let undo = state_at(&playback, &mut built, 0.2);
		assert_eq!(drawn(&built, "Built.Plane.Veins", "Texture").as_deref(), Some("rbxassetid://2"));
		let decal = built.dom.get_by_ref(resolve(&built, "Built.Plane.Veins").unwrap()[0]).unwrap();
		assert_eq!(decal.properties.get(&rbx_dom_weak::ustr("Texture")), Some(&Variant::ContentId(ContentId::from("rbxassetid://2"))));
		undo.restore(&mut built);
		let undo = state_at(&playback, &mut built, 0.4);
		assert_eq!(drawn(&built, "Built.Plane.Veins", "Texture"), None);
		undo.restore(&mut built);
		assert_eq!(drawn(&built, "Built.Plane.Veins", "Texture").as_deref(), Some("rbxassetid://1"));
	}

	/// A relative local path, the file's or one a playback sets, is read from the folder the document
	/// names ([`Document::read_relative_to`]: a job's caller's working directory), never the
	/// process's (a service's state dir): `file://` and the absolute path, `%` escaped for its readers,
	/// a `#` fragment kept. Assets and absolute paths stay as they are.
	#[test]
	fn relative_local_paths_are_read_from_the_documents_folder() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Content, ContentId};
		let folder = std::env::temp_dir().join(format!("r-object-relative-{}-100%", std::process::id()));
		std::fs::create_dir_all(&folder).unwrap();
		std::fs::write(folder.join("Loose.png"), b"").unwrap();
		let absolute = folder.join("Absolute.png").display().to_string();
		let mut model = ModelBuilder::new("Built");
		let plane = model.part(&PartSpec { name: "Plane".into(), ..PartSpec::default() });
		let decals = [("Path", "output/a.png"), ("Uri", "file://output/b.png"), ("Lod", "./c.mesh#lod=2"), ("Loose", "Loose.png"), ("Asset", "rbxassetid://5"), ("Absolute", absolute.as_str()), ("Unknown", "Nothing.png")];
		for (name, uri) in decals {
			model.child(plane, InstanceBuilder::new("Decal").with_name(name).with_property("TextureContent", Content::from_uri(uri)));
		}
		model.child(plane, InstanceBuilder::new("Decal").with_name("Legacy").with_property("Texture", ContentId::from("output/d.png")));
		let mut document = model.into_document();
		assert_eq!(document.read_relative_to(&folder), 5);
		let file = |relative: &str| format!("file://{}", std::path::absolute(folder.join(relative)).unwrap().display().to_string().replace('%', "%25"));
		for (name, expected) in [
			("Path", file("output/a.png")),
			("Uri", file("output/b.png")),
			("Lod", format!("{}#lod=2", file("c.mesh"))),
			("Loose", file("Loose.png")),
			("Asset", "rbxassetid://5".into()),
			("Absolute", absolute.clone()),
			("Unknown", "Nothing.png".into()),
			("Legacy", file("output/d.png")),
		] {
			assert_eq!(drawn(&document, &format!("Built.Plane.{name}"), "Texture"), Some(expected), "{name}");
		}
		// as the renderers read it back: the folder's own path, `%` and all
		let read = drawn(&document, "Built.Plane.Path", "Texture").unwrap();
		assert_eq!(r_object_assets::ContentId::parse(&read).unwrap(), r_object_assets::ContentId::File(std::path::absolute(folder.join("output/a.png")).unwrap()));
		// a playback's set is read from there too
		let playback = Playback { actions: vec![Action { at: 0.1, target: "Built.Plane.Asset".into(), set: [("TextureContent".to_string(), serde_json::json!("output/later.png"))].into(), ..Default::default() }], ..Default::default() };
		let undo = state_at(&playback, &mut document, 0.2);
		assert_eq!(drawn(&document, "Built.Plane.Asset", "Texture"), Some(file("output/later.png")));
		undo.restore(&mut document);
		assert_eq!(drawn(&document, "Built.Plane.Asset", "Texture").as_deref(), Some("rbxassetid://5"));
		let _ = std::fs::remove_dir_all(&folder);
	}

	/// A mirror effect's floor rings as its recording brings them: a SurfaceGui on the top of a
	/// clear plate it is adorned to, its rings hidden and 0 in size in the file, a pool of light shown
	/// from the start; saved and read back, as a recording tool hands r-object a recording's scene.
	fn floor_rings() -> Document {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Content, Enum, UDim, UDim2, Vector2};
		let square = |scale: f32| UDim2::new(UDim::new(scale, 0), UDim::new(scale, 0));
		let image = |name: &str, visible: bool, size: f32| {
			InstanceBuilder::new("ImageLabel")
				.with_name(name)
				.with_property("Visible", visible)
				.with_property("Size", square(size))
				.with_property("Position", square(0.5))
				.with_property("AnchorPoint", Vector2::new(0.5, 0.5))
				.with_property("BackgroundTransparency", 1.0f32)
				.with_property("ImageContent", Content::from_uri("rbxassetid://123456789"))
		};
		let mut model = ModelBuilder::new("Live");
		let plate = model.part(&PartSpec { name: "HeartFloor".into(), size: Vec3::new(26.0, 0.1, 26.0), transparency: 1.0, ..PartSpec::default() });
		let root = model.model;
		let gui = InstanceBuilder::new("SurfaceGui").with_name("FloorRings").with_property("Adornee", Variant::Ref(plate)).with_property("Face", Enum::from_u32(1)).with_property("SizingMode", Enum::from_u32(1)).with_property("PixelsPerStud", 24.0f32);
		let gui = model.child(root, gui);
		for (name, visible, size) in [("Ring1", false, 0.0), ("Ring2", false, 0.0), ("Pool", true, 0.75)] {
			model.child(gui, image(name, visible, size));
		}
		crate::scene::load::read_bytes(&model.to_rbxm().unwrap()).unwrap()
	}

	#[test]
	fn a_surface_guis_content_follows_the_playback() {
		// the recording's ring: shown and turned at 0.88 s, its Size, ImageTransparency and ImageColor3
		// keyed. Its content is read again at every moment, so r-interface draws a new image whenever the
		// playback changes it
		let mut document = floor_rings();
		let recording: Playback = serde_json::from_value(serde_json::json!({
			"actions": [
				{"at": 0.88333, "target": "Live.FloorRings.Ring1", "set": {"Rotation": 345.0}},
				{"at": 0.88333, "target": "Live.FloorRings.Ring1", "set": {"Visible": true}}
			],
			"tweens": [
				{"target": "Live.FloorRings.Ring1", "property": "Size", "keys": [
					{"at": 0.86667, "value": [0.0, 0, 0.0, 0]}, {"at": 1.16667, "value": [0.17, 0, 0.17, 0]}, {"at": 2.0, "value": [0.33767, 0, 0.33767, 0]}]},
				{"target": "Live.FloorRings.Ring1", "property": "ImageTransparency", "keys": [
					{"at": 0.86667, "value": 0.0}, {"at": 0.88333, "value": 0.15}, {"at": 2.0, "value": 0.56402}]},
				{"target": "Live.FloorRings.Ring1", "property": "ImageColor3", "keys": [
					{"at": 0.86667, "value": [1.0, 1.0, 1.0]}, {"at": 2.0, "value": [1.0, 0.67827, 0.31087]}]}
			]
		}))
		.unwrap();
		// the GUI r-interface draws at a moment (read back as a model of its own), its content hash and the
		// scene's warnings
		let drawn = |playback: &Playback, document: &mut Document, time: f32| -> (Document, u64, Vec<String>) {
			let undo = state_at(playback, document, time);
			let scene = crate::scene::extract::extract(document);
			undo.restore(document);
			assert_eq!(scene.guis.len(), 1, "at {time} s: {:?}", scene.warnings);
			(crate::scene::load::read_bytes(&scene.guis[0].content).unwrap(), scene.guis[0].content_hash, scene.warnings)
		};
		let label = |gui: &Document, name: &str| {
			let instance = gui.dom.get_by_ref(resolve(gui, &format!("FloorRings.{name}")).unwrap()[0]).unwrap();
			(props::bool(instance, "Visible", true), props::udim2(instance, "Size").unwrap(), props::f32(instance, "Rotation", f32::NAN))
		};
		// the colour and the opacity of each image it shows, drawn from their own textures
		let tints = |document: &mut Document, time: f32| -> Vec<[f32; 4]> {
			let undo = state_at(&recording, document, time);
			let scene = crate::scene::extract::extract(document);
			undo.restore(document);
			scene.guis[0].viewports.iter().map(|viewport| viewport.tint).collect()
		};
		let as_authored = crate::scene::extract::extract(&document).guis[0].content_hash;
		let (before, hash_before, _) = drawn(&recording, &mut document, 0.5);
		assert_eq!(label(&before, "Ring1"), (false, [0.0; 4], 0.0), "hidden before 0.88 s");
		assert_eq!(tints(&mut document, 0.5), [[1.0; 4]], "the Pool alone");
		assert!(label(&before, "Pool").0);
		assert_eq!(drawn(&recording, &mut document, 0.2).1, hash_before, "one image while nothing changes");
		let (after, hash_after, warnings) = drawn(&recording, &mut document, 1.2);
		let (visible, size, rotation) = label(&after, "Ring1");
		assert!(visible && rotation == 345.0, "shown and turned at 1.2 s");
		// 0.04 of the way from 0.17 to 0.33767 (4.6 studs of the 26-stud plate)
		assert!((size[0] - 0.176707).abs() < 1e-4 && size[0] == size[2] && size[1] == 0.0 && size[3] == 0.0, "{size:?}");
		// 0.29 of the way from white, 0.28 from 0.15 to 0.56402 see-through, each in 8 bits
		assert_eq!(tints(&mut document, 1.2), [[1.0, 231.0 / 255.0, 204.0 / 255.0, 187.0 / 255.0], [1.0; 4]]);
		assert_ne!(hash_after, hash_before, "a new image for r-interface");
		assert!(warnings.is_empty(), "{warnings:?}");
		assert_eq!(crate::scene::extract::extract(&document).guis[0].content_hash, as_authored, "put back");

		// the command line's JSON arrays, as a playback file writes them
		let mut shown = recording.clone();
		shown.actions.extend([spec::set("Live.FloorRings.Ring2.Visible=true@0.5").unwrap(), spec::set("Live.FloorRings.Ring2.Size=[0.3,0,0.3,0]@0.5").unwrap()]);
		let (gui, _, warnings) = drawn(&shown, &mut document, 1.2);
		let (visible, size, ..) = label(&gui, "Ring2");
		assert!(visible && size == [0.3, 0.0, 0.3, 0.0], "{size:?}");
		assert!(warnings.is_empty(), "{warnings:?}");
		// a value no UDim2 takes is an error naming the property and the forms it takes
		let mut wrong = recording.clone();
		wrong.actions.push(spec::set("Live.FloorRings.Ring2.Size=big@0.5").unwrap());
		let error = Playback { time: 1.2, ..wrong }.resolve(&document).unwrap().apply_state(&mut document).err().map(|error| format!("{error:#}"));
		assert_eq!(error.as_deref(), Some("playback: Live.FloorRings.Ring2.Size: \"big\" is not a UDim2 ([xScale, xOffset, yScale, yOffset])"));
	}

	/// Emitters as effects carry them: EmitCount / EmitDelay / EmitDuration attributes, one
	/// streaming from the file.
	fn attributed_effect() -> Document {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Attributes;
		let mut model = ModelBuilder::new("Hit");
		let core = model.part(&PartSpec { name: "Core".into(), ..PartSpec::default() });
		let emitter = |name: &str, enabled: bool, attributes: &[(&str, f64)]| {
			let attributes = attributes.iter().fold(Attributes::new(), |all, (name, value)| all.with(*name, Variant::Float64(*value)));
			InstanceBuilder::new("ParticleEmitter").with_name(name).with_property("Enabled", enabled).with_property("Rate", 30.0f32).with_property("Attributes", attributes)
		};
		model.child(core, emitter("Both", false, &[("EmitCount", 3.0), ("EmitDelay", 0.2), ("EmitDuration", 0.3)]));
		model.child(core, emitter("Plain", false, &[]));
		model.child(core, emitter("Late", false, &[("EmitDelay", 0.2)]));
		model.child(core, emitter("Held", false, &[("EmitDuration", 0.4)]));
		model.child(core, emitter("Stream", true, &[]));
		model.into_document()
	}

	/// Per emitter, its bursts (time, count) and whether it is enabled at each moment asked.
	type Timing = BTreeMap<String, (Vec<(f32, u32)>, Vec<bool>)>;

	/// Each emitter's [`Timing`] at `moments` for an emit of `mode` at `at`.
	fn emit_timing(document: &Document, mode: &str, at: f32, moments: &[f32]) -> Timing {
		let playback = Playback { time: 1.0, actions: vec![Action { at, target: "Hit".into(), emit: Some(Emit::Mode(mode.into())), ..Default::default() }], ..Default::default() };
		let resolved = playback.resolve(document).unwrap();
		let mut timing = BTreeMap::new();
		for name in ["Both", "Plain", "Late", "Held", "Stream"] {
			let timeline = &resolved.timelines[&resolve(document, &format!("Hit.Core.{name}")).unwrap()[0]];
			let bursts = timeline.emits.iter().map(|burst| ((burst.at * 60.0).round() / 60.0, burst.count)).collect();
			timing.insert(name.to_string(), (bursts, moments.iter().map(|&moment| timeline.enabled_at(moment)).collect()));
		}
		timing
	}

	#[test]
	fn emits_by_attributes_follow_the_games_helpers() {
		let document = attributed_effect();
		let moments = [0.1, 0.25, 0.35, 0.45, 0.6];
		type Row<'a> = (&'a str, Vec<(f32, u32)>, [bool; 5]);
		let expect = |rows: [Row; 5]| -> Timing { rows.into_iter().map(|(name, bursts, enabled)| (name.to_string(), (bursts, enabled.to_vec()))).collect() };
		let (off, on) = (false, true);
		// "attributes": EmitCount after EmitDelay; Enabled from the call
		// until EmitDuration after it, 0 without one, the file's stream too
		assert_eq!(
			emit_timing(&document, "attributes", 0.0, &moments),
			expect([
				("Both", vec![(0.2, 3)], [on, on, off, off, off]),
				("Plain", vec![(0.0, 5)], [off; 5]),
				("Late", vec![(0.2, 5)], [off; 5]),
				("Held", vec![(0.0, 5)], [on, on, on, off, off]),
				("Stream", vec![(0.0, 5)], [off; 5]),
			])
		);
		// "immediate": the same, its EmitDelay not waited for
		assert_eq!(
			emit_timing(&document, "immediate", 0.0, &moments),
			expect([
				("Both", vec![(0.0, 3)], [on, on, off, off, off]),
				("Plain", vec![(0.0, 5)], [off; 5]),
				("Late", vec![(0.0, 5)], [off; 5]),
				("Held", vec![(0.0, 5)], [on, on, on, off, off]),
				("Stream", vec![(0.0, 5)], [off; 5]),
			])
		);
		// the cutscene library: after EmitDelay, enabled for EmitDuration or else emitted (16 without
		// an EmitCount); what streams from the file goes on
		assert_eq!(
			emit_timing(&document, "cutscene", 0.0, &moments),
			expect([
				("Both", vec![], [off, on, on, on, off]),
				("Plain", vec![(0.0, 16)], [off; 5]),
				("Late", vec![(0.2, 16)], [off; 5]),
				("Held", vec![], [on, on, on, off, off]),
				("Stream", vec![(0.0, 16)], [on; 5]),
			])
		);
		// the calibration runs' (r-object's rule before): EmitCount after EmitDelay, enabled from then
		assert_eq!(
			emit_timing(&document, "delayed", 0.0, &moments),
			expect([
				("Both", vec![(0.2, 3)], [off, on, on, on, off]),
				("Plain", vec![(0.0, 5)], [off; 5]),
				("Late", vec![(0.2, 5)], [off; 5]),
				("Held", vec![(0.0, 5)], [on, on, on, off, off]),
				("Stream", vec![(0.0, 5)], [on; 5]),
			])
		);
		// an emit later in the timeline counts from its call
		let later = emit_timing(&document, "attributes", 0.5, &[0.45, 0.55, 0.75, 0.85]);
		assert_eq!(later["Both"], (vec![(0.7, 3)], vec![false, true, true, false]));
		assert!(Playback { actions: vec![Action { target: "Hit".into(), emit: Some(Emit::Mode("sparkle".into())), ..Default::default() }], ..Default::default() }.resolve(&document).is_err());
	}

	/// A burst past what is made of one is cut there, as it is made: in a still, and in a live scene, which goes on from it
	/// with its next frames. What comes after it keeps its place as if all of the burst were there.
	#[test]
	fn a_burst_past_the_most_that_is_made_of_one_is_cut() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;

		assert_eq!([0, 1, 1 << 16, (1 << 16) + 1, u32::MAX].map(|count| made_of_burst(count, None)), [0, 1, 1 << 16, 1 << 16, 1 << 16]);
		assert_eq!([0, 1, 1 << 15, (1 << 15) + 1, u32::MAX].map(|count| made_of_burst(count, Some(2))), [0, 2, 1 << 16, 1 << 16, 1 << 16]);
		assert_eq!((made_of_burst(3, Some(0)), made_of_burst(1 << 31, Some(2)), made_of_burst(u32::MAX, Some(u32::MAX))), (0, 1 << 16, 1 << 16));

		const EMITTED: u32 = 5_000_000;
		let mut model = ModelBuilder::new("Fx");
		let core = model.part(&PartSpec { name: "Core".into(), ..PartSpec::default() });
		model.child(core, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 60.0f32).with_property("Lifetime", NumberRange::new(5.0, 5.0)));
		let mut document = model.into_document();
		let playback = |last: usize| {
			let frame = |index: usize| index as f32 / 60.0;
			let burst = |(index, count)| Action { at: frame(index), target: "Fx.Core.Dust".into(), emit: Some(Emit::Count(count)), ..Default::default() };
			Playback {
				time: frame(last),
				frames: Some((0..=last).map(frame).collect()),
				actions: [(1, 1), (4, EMITTED), (6, 1)].into_iter().filter(|&(index, _)| index <= last).map(burst).collect(),
				..Default::default()
			}
		};
		// each burst's births: how many, and the first's and the last's place among the emitter's spawns
		let bursts = |scene: &Scene| -> Vec<(u64, u64, u64)> {
			let mut bursts: Vec<(u64, u64, u64)> = Vec::new();
			for birth in scene.particles[0].births.as_ref().unwrap().iter().filter(|birth| birth.stream >= 1 << 40) {
				let (burst, index) = (((birth.stream - (1 << 40)) >> 20) as usize, birth.stream & ((1 << 20) - 1));
				if burst == bursts.len() {
					bursts.push((0, birth.index, 0));
				}
				let of = &mut bursts[burst];
				assert_eq!((index, birth.index), (of.0, of.1 + index));
				*of = (of.0 + 1, of.1, birth.index);
			}
			bursts
		};
		let still = bursts(&drawn_scene(&playback(7).resolve(&document).unwrap(), &mut document));
		assert_eq!(still.iter().map(|burst| burst.0).collect::<Vec<_>>(), [1, (1 << 16) - 1]);

		let start = playback(3);
		let (mut live, mut overlay) = LiveState::new_in_place(&start, &mut document, start.time, true, true).unwrap();
		live.resolved().apply_history(&document, &mut crate::scene::extract::extract(&document));
		for last in 4..=7 {
			overlay.switch_to_file(&mut document);
			let grown = live.grow(&playback(last), &document, &[], &[], &[]).unwrap();
			assert_eq!(grown.anew, None);
			overlay.switch_to_applied(&mut document);
			live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
			// (its own frame is not drawn: the next one makes the burst as it goes on)
			if last == 4 {
				continue;
			}
			let mut scene = crate::scene::extract::extract(&document);
			let kept = live.resolved().apply_history_timed(&document, &mut scene).emitters_kept;
			assert_eq!((kept, bursts(&scene).as_slice()), (u64::from(last != 6), &still[..]), "frame {last}");
		}
	}

	/// Bursts that are out together share the most that is made of an emitter's, the first of them first; once their lives are
	/// over there is room again and they are let go of. Each keeps its place among all that were emitted, in a still and in a live
	/// scene alike.
	#[test]
	fn bursts_share_the_most_that_is_made() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;

		let mut model = ModelBuilder::new("Fx");
		let core = model.part(&PartSpec { name: "Core".into(), ..PartSpec::default() });
		model.child(core, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32).with_property("Lifetime", NumberRange::new(20.0, 20.0)));
		let mut document = model.into_document();
		// (two in one frame, and one after all of those are gone)
		let emitted = [(1, 40_000), (1, 20_000), (4, u32::MAX), (5, 7), (28, 50_000), (29, 50_000)];
		let playback = |last: usize| {
			let frame = |index: usize| index as f32;
			let burst = |(index, count)| Action { at: frame(index), target: "Fx.Core.Dust".into(), emit: Some(Emit::Count(count)), ..Default::default() };
			Playback {
				time: frame(last),
				frames: Some((0..=last).map(frame).collect()),
				actions: emitted.into_iter().filter(|&(index, _)| index <= last).map(burst).collect(),
				..Default::default()
			}
		};
		// each burst's number, how many of it are among the births and the first one's place among all that were emitted
		let bursts = |scene: &Scene| {
			let mut bursts: Vec<(u64, u64, u64)> = Vec::new();
			for birth in scene.particles[0].births.as_ref().unwrap().iter() {
				let (burst, index) = ((birth.stream - (1 << 40)) >> 20, birth.stream & ((1 << 20) - 1));
				if index == 0 {
					bursts.push((burst, 0, birth.index));
				}
				let of = bursts.last_mut().unwrap();
				assert_eq!((burst, index, birth.index), (of.0, of.1, of.2 + index));
				of.1 += 1;
			}
			bursts
		};
		let before = 60_000 + u64::from(u32::MAX) + 7;
		let expected = [(0, 40_000, 0), (1, 20_000, 40_000), (2, 5_536, 60_000), (4, 50_000, before), (5, 15_536, before + 50_000)];
		// (those out for more than 20 s, the longest a particle lives, are not among them any more)
		let among = |last: usize| expected.into_iter().filter(|&(burst, ..)| (last.saturating_sub(20)..=last).contains(&emitted[burst as usize].0)).collect::<Vec<_>>();
		for last in [5, 21, 22, 30] {
			assert_eq!(bursts(&drawn_scene(&playback(last).resolve(&document).unwrap(), &mut document)), among(last), "frame {last}");
		}

		let start = playback(0);
		let (mut live, mut overlay) = LiveState::new_in_place(&start, &mut document, start.time, true, true).unwrap();
		live.resolved().apply_history(&document, &mut crate::scene::extract::extract(&document));
		for last in 1..=30 {
			overlay.switch_to_file(&mut document);
			let grown = live.grow(&playback(last), &document, &[], &[], &[]).unwrap();
			assert_eq!(grown.anew, None);
			overlay.switch_to_applied(&mut document);
			live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			live.resolved().apply_history(&document, &mut scene);
			assert_eq!(bursts(&scene), among(last), "frame {last}");
		}
	}

	/// Bursts a live scene comes to late, its Rate particles already out, take the places a still gives them.
	#[test]
	fn late_bursts_go_in_front_of_the_rate_particles() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;

		let mut model = ModelBuilder::new("Fx");
		let core = model.part(&PartSpec { name: "Core".into(), ..PartSpec::default() });
		model.child(core, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 400.0f32).with_property("Lifetime", NumberRange::new(5.0, 5.0)));
		let mut document = model.into_document();
		let playback = |last: usize| {
			let frame = |index: usize| index as f32 / 60.0;
			let burst = |(index, count)| Action { at: frame(index), target: "Fx.Core.Dust".into(), emit: Some(Emit::Count(count)), ..Default::default() };
			Playback {
				time: frame(last),
				frames: Some((0..=last).map(frame).collect()),
				actions: [(2, 3), (32, 70), (32, 5), (33, 40)].into_iter().filter(|&(index, _)| index <= last).map(burst).collect(),
				..Default::default()
			}
		};
		let births = |scene: &Scene| scene.particles[0].births.as_ref().unwrap().iter().map(|birth| (birth.stream, birth.index, birth.at.to_bits(), birth.born.to_bits())).collect::<Vec<_>>();
		let still = births(&drawn_scene(&playback(34).resolve(&document).unwrap(), &mut document));
		assert_eq!(still.iter().filter(|birth| birth.0 >= 1 << 40).count(), 118);
		assert!(still.len() > 118 + 200, "{}", still.len());

		let start = playback(30);
		let (mut live, mut overlay) = LiveState::new_in_place(&start, &mut document, start.time, true, true).unwrap();
		live.resolved().apply_history(&document, &mut crate::scene::extract::extract(&document));
		// (the bursts' own frames are not drawn: the last one goes on from frame 31)
		for last in 31..=34 {
			overlay.switch_to_file(&mut document);
			let grown = live.grow(&playback(last), &document, &[], &[], &[]).unwrap();
			assert_eq!(grown.anew, None);
			overlay.switch_to_applied(&mut document);
			live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
			if last == 31 || last == 34 {
				let mut scene = crate::scene::extract::extract(&document);
				let kept = live.resolved().apply_history_timed(&document, &mut scene).emitters_kept;
				if last == 34 {
					assert_eq!(kept, 1);
					assert_eq!(births(&scene), still);
				}
			}
		}
	}

	#[test]
	fn emitters_stream_through_their_window() {
		// the particles drawn at 0.6 s: the window's Rate stream and the bursts (Lifetime 5-10 s)
		let mut document = attributed_effect();
		let births = |document: &mut Document, mode: &str| -> BTreeMap<String, usize> {
			let playback = Playback { time: 0.6, actions: vec![Action { target: "Hit".into(), emit: Some(Emit::Mode(mode.into())), ..Default::default() }], ..Default::default() };
			let resolved = playback.resolve(document).unwrap();
			let scene = drawn_scene(&resolved, document);
			scene.particles.iter().map(|emitter| (emitter.path.rsplit('.').next().unwrap().to_string(), emitter.births.as_ref().map_or(0, |births| births.len()))).collect()
		};
		let effect_utils = births(&mut document, "attributes");
		// Both: 0.3 s of Rate 30 from the call (9, a frame either way) and its burst of 3; Held 0.4 s
		// and 5; the file's stream switched off at once: its burst alone
		assert!((11..=13).contains(&effect_utils["Both"]), "{effect_utils:?}");
		assert!((16..=18).contains(&effect_utils["Held"]), "{effect_utils:?}");
		assert_eq!((effect_utils["Plain"], effect_utils["Late"], effect_utils["Stream"]), (5, 5, 5));
		let cutscene = births(&mut document, "cutscene");
		// Both: 0.3 s of Rate 30 from its delay, no burst; the stream runs on for 0.6 s
		assert!((8..=10).contains(&cutscene["Both"]), "{cutscene:?}");
		assert!(cutscene["Stream"] >= 16 + 16, "{cutscene:?}");
	}

	/// Particles born while a script or a tween changes their emitter keep what each frame of it gave, and no more is kept than their births.
	#[test]
	fn particles_keep_the_speed_a_tween_had_at_their_birth() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Part".into(), ..PartSpec::default() });
		model.child(part, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 12.0f32).with_property("Lifetime", NumberRange::new(9.0, 9.0)).with_property("Speed", NumberRange::new(1.0, 1.0)));
		let document = model.into_document();
		let playback: Playback = serde_json::from_value(serde_json::json!({
			"time": 3.0,
			"actions": [{"at": 0.5, "target": "Fx.Part.Dust", "set": {"Speed": [3, 3]}}],
			"tweens": [
				{"target": "Fx.Part.Dust", "property": "Speed", "to": [9, 9], "at": 1.0, "duration": 1.0, "easing": "Linear"},
				{"target": "Fx.Part.Dust", "property": "Rotation", "keys": [{"at": 0, "value": [0, 0]}, {"at": 3, "value": [90, 90], "easing": "Linear"}]},
			],
		})).unwrap();
		let mut scene = crate::scene::extract::extract(&document);
		playback.resolve(&document).unwrap().apply_history(&document, &mut scene);
		let emitter = &scene.particles[0];
		let births = emitter.births.as_ref().unwrap();
		assert!(births.len() > 30 && emitter.born_with.as_ref().unwrap().len() <= births.len() + 1);
		for birth in births.iter() {
			let (at, with) = (birth.at, emitter.born_with(birth.at));
			let speed = if at < 0.499 { 1.0 } else if at < 1.0 { 3.0 } else { 3.0 + 6.0 * (at - 1.0).min(1.0) };
			// (within a frame, as a tween starts)
			assert!((with.speed.0 - speed).abs() < 0.11 && (with.rotation.0 - 30.0 * at).abs() < 0.51, "born at {at}: {with:?}, not {speed}");
		}
	}

	#[test]
	fn an_emitter_out_of_the_viewers_view_gives_no_particles() {
		// particle-offscreen: a Rate 10 stream and a burst at 0.2 s while the camera looks away, the
		// camera on them from 1 s: at 1.5 s the stream has emitted for 0.5 s and the burst aged 0.5 s
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Fx");
		let anchor = model.part(&PartSpec { name: "Anchor".into(), size: Vec3::splat(0.2), ..PartSpec::default() });
		let attachment = model.child(anchor, InstanceBuilder::new("Attachment").with_name("At"));
		model.child(attachment, InstanceBuilder::new("ParticleEmitter").with_name("Stream").with_property("Rate", 10.0f32).with_property("Lifetime", NumberRange::new(5.0, 5.0)));
		model.child(attachment, InstanceBuilder::new("ParticleEmitter").with_name("Burst").with_property("Rate", 0.0f32).with_property("Lifetime", NumberRange::new(5.0, 5.0)));
		let document = model.into_document();
		let away = ViewerKey { at: 0.0, cframe: [0.0, 0.0, -30.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 30.0, aspect: 1.5 };
		let watching = ViewerKey { at: 1.0, cframe: [0.0, 0.0, -30.0, -1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -1.0], fov: 30.0, aspect: 1.5 };
		let drawn = |viewer: Vec<ViewerKey>| -> (usize, f32) {
			let playback = Playback { time: 1.5, actions: vec![Action { at: 0.2, target: "Fx.Anchor.At.Burst".into(), emit: Some(Emit::Count(3)), ..Default::default() }], viewer, ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			resolved.apply_history(&document, &mut scene);
			let emitter = |name: &str| scene.particles.iter().find(|emitter| emitter.path.ends_with(name)).unwrap();
			let births = |name: &str| emitter(name).births.clone().unwrap_or_default();
			(births("Stream").len(), births("Burst").front().map_or(-1.0, |birth| emitter("Burst").age(birth)))
		};
		let (stream, burst) = drawn(Vec::new());
		assert!((14..=16).contains(&stream) && (burst - 1.3).abs() < 0.02, "unwatched: {stream} particles, the burst {burst} s old");
		let (stream, burst) = drawn(vec![away.clone(), watching.clone()]);
		assert!((4..=6).contains(&stream) && (burst - 0.5).abs() < 0.02, "watched from 1 s: {stream} particles, the burst {burst} s old");
		// watched all along, nothing changes
		let (stream, burst) = drawn(vec![ViewerKey { at: 0.0, ..watching }]);
		assert!((14..=16).contains(&stream) && (burst - 1.3).abs() < 0.02, "watched: {stream} particles, the burst {burst} s old");
		// a box reaches into the view by its sides
		assert!(!away.sees((Vec3::splat(-1.0), Vec3::splat(1.0))) && away.sees((Vec3::splat(-31.0), Vec3::splat(31.0))));
	}

	/// Client 0.751 as its camera looked away from an emitter for 0.1 to 2 s and back: what it had out went on ageing, Rate gave nothing
	/// meanwhile, and a TimeScale of 0 set as it came back held its particles as they were when it left.
	#[test]
	fn what_an_emitter_has_out_goes_on_ageing_out_of_the_viewers_view() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Fx");
		let anchor = model.part(&PartSpec { name: "Anchor".into(), size: Vec3::splat(0.2), ..PartSpec::default() });
		for (name, rate) in [("Stream", 10.0f32), ("Burst", 0.0), ("Told", 0.0)] {
			model.child(anchor, InstanceBuilder::new("ParticleEmitter").with_name(name).with_property("Rate", rate).with_property("Lifetime", NumberRange::new(3.0, 3.0)).with_property("Speed", NumberRange::new(0.0, 0.0)));
		}
		let document = model.into_document();
		let look = |at: f32, there: bool| {
			let turn = if there { -1.0 } else { 1.0 };
			ViewerKey { at, cframe: [0.0, 0.0, -30.0, turn, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, turn], fov: 30.0, aspect: 1.5 }
		};
		// the ages of what each has out at `time`, the camera away from 0.5 to 1.5 s
		let ages = |time: f32, frozen: bool| {
			let emit = |name: &str, at: f32| Action { at, target: format!("Fx.Anchor.{name}"), emit: Some(Emit::Count(2)), ..Default::default() };
			let mut actions = vec![emit("Burst", 0.25), emit("Told", 1.0)];
			if frozen {
				actions.push(Action { at: 1.5, target: "Fx.Anchor".into(), time_scale: Some(0.0), ..Default::default() });
			}
			let playback = Playback { time, actions, viewer: vec![look(0.0, true), look(0.5, false), look(1.5, true)], ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			resolved.apply_history(&document, &mut scene);
			["Stream", "Burst", "Told"].map(|name| {
				let emitter = scene.particles.iter().find(|emitter| emitter.path.ends_with(name)).unwrap();
				let mut ages: Vec<f32> = crate::render::particles::simulate(emitter).iter().map(|particle| particle.age).collect();
				ages.sort_by(|a, b| b.total_cmp(a));
				ages
			})
		};
		let near = |ages: &[f32], age: f32| ages.iter().all(|&other| (other - age).abs() < 0.02);
		let [stream, burst, told] = ages(2.0, false);
		assert!(burst.len() == 2 && near(&burst, 1.75), "the burst of 0.25 s: {burst:?}");
		assert!(told.len() == 2 && near(&told, 0.5), "told to emit while away, it does as it is back: {told:?}");
		let (old, new): (Vec<f32>, Vec<f32>) = stream.iter().partition(|&&age| age > 0.5);
		assert!((4..=5).contains(&old.len()) && old.iter().all(|&age| age > 1.5), "born before the camera left: {old:?}");
		assert!((4..=5).contains(&new.len()), "born since it is back: {new:?}");
		assert!(ages(3.3, false)[1].is_empty(), "three seconds old, half of a third of them unseen");
		let [stream, burst, _] = ages(2.0, true);
		assert!(burst.len() == 2 && near(&burst, 0.25), "frozen as the camera came back: {burst:?}");
		assert!((4..=5).contains(&stream.len()) && stream.iter().all(|&age| age < 0.5), "{stream:?}");
	}

	// A stationary stream on the recorded 60 Hz grid. Compare equal ages after a
	// camera cut, an Enabled change and an uninterrupted run.
	fn stream_after_gap(rate: f32, life: f32, start: u32, back: u32, end: u32, away: bool, disabled: bool) -> Vec<usize> {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::{InstanceBuilder, types::NumberRange};
		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Anchor".into(), size: Vec3::ONE, transparency: 1.0, ..Default::default() });
		model.child(part, InstanceBuilder::new("ParticleEmitter").with_name("Dust")
			.with_property("Rate", rate).with_property("Lifetime", NumberRange::new(life, life))
			.with_property("Speed", NumberRange::new(0.0, 0.0)));
		let mut document = model.into_document();
		let at = |i: u32| i as f32 / 60.0;
		let look = |i, x| ViewerKey {
			at: at(i), cframe: [x, 0.0, 24.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 70.0, aspect: 16.0 / 9.0,
		};
		let switch = |i, on| Action { at: at(i), target: "Fx.Anchor.Dust".into(), enabled: Some(on), ..Default::default() };
		let playback = Playback {
			viewer: vec![look(0, 0.0), look(start, if away { 200.0 } else { 0.0 }), look(back, 0.0)],
			actions: if disabled { vec![switch(start, false), switch(back, true)] } else { vec![] },
			frames: Some((0..=end).map(at).collect()),
			..Default::default()
		};
		let mut resolved = playback.resolve_at(&document, at(back)).unwrap();
		(back..=end).map(|i| {
			if i != back && !resolved.at(at(i)) {
				resolved = playback.resolve_at(&document, at(i)).unwrap();
			}
			let scene = drawn_scene(&resolved, &mut document);
			crate::render::particles::for_cost(&scene.particles[0]).len()
		}).collect()
	}

	/// Client 0.751, equal 330-frame arms with a 60-frame gap. A four-second
	/// cap separates continued ageing from a freeze even after 105 frames back.
	#[test]
	fn a_gap_costs_a_second_of_births_at_both_long_and_capped_lifetimes() {
		for life in [8.0, 4.0] {
			let tail = |away| stream_after_gap(60.0, life, 165, 225, 329, away, false);
			let (full, cut) = (tail(false), tail(true));
			for (&a, &b) in full.iter().zip(&cut).rev().take(15) {
				assert_eq!(a, b + 60);
				if life == 4.0 {
					assert_eq!((a, b), (240, 180));
				}
			}
		}
	}

	/// Client 0.751, Rate 11. The two returns agreed on 97 of 99 frames,
	/// differing by a single particle on the other two.
	#[test]
	fn a_camera_gap_and_a_disabled_stream_return_within_one_particle() {
		let run = |away, disabled| stream_after_gap(11.0, 30.0 / 11.0, 220, 295, 393, away, disabled);
		let (full, cut, stopped) = (run(false, false), run(true, false), run(false, true));
		assert!(full.iter().all(|&n| (30..=31).contains(&n)));
		assert_eq!(&cut[..6], &[16, 16, 16, 16, 17, 17]);
		assert!(cut.iter().zip(&stopped).all(|(&a, &b)| a.abs_diff(b) <= 1));
		for counts in [cut, stopped] {
			let mut tail = counts[89..].to_vec();
			tail.sort_unstable();
			assert_eq!((tail[4], tail[5]), (17, 17));
		}
	}

	#[test]
	#[ignore = "One 0.751 take matched 97 of 99 frames. Confirm the restart phase before changing Enabled."]
	fn a_disabled_stream_tracks_the_timing_of_a_camera_gap() {
		let run = |away, disabled| stream_after_gap(11.0, 30.0 / 11.0, 220, 295, 393, away, disabled);
		let (cut, stopped) = (run(true, false), run(false, true));
		assert!(cut.iter().zip(&stopped).filter(|(a, b)| a == b).count() >= 97);
	}

	/// Client 0.751 with each frame held to a length: Rate 40 gave 39 a second at frames of 33 and 40 ms, 2.6 to 2.7 a frame at 100, 150
	/// and 250 ms.
	#[test]
	fn a_frame_gives_rate_four_sixtieths_of_a_second_at_most() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Fx");
		let anchor = model.part(&PartSpec { name: "Anchor".into(), ..PartSpec::default() });
		model.child(anchor, InstanceBuilder::new("ParticleEmitter").with_property("Rate", 40.0f32).with_property("Lifetime", NumberRange::new(20.0, 20.0)));
		let document = model.into_document();
		let given = |length: f32| {
			let frames: Vec<f32> = (0..=(3.0 / length).round() as u32).map(|frame| frame as f32 * length).collect();
			let playback = Playback { time: *frames.last().unwrap(), frames: Some(frames.clone()), ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			resolved.apply_history(&document, &mut scene);
			(scene.particles[0].births.as_ref().map_or(0, |births| births.len()) as f32, frames.len() as f32 - 1.0)
		};
		for length in [1.0 / 60.0, 1.0 / 30.0, 0.04, 0.06] {
			let (births, frames) = given(length);
			assert!((births - 40.0 * length * frames).abs() <= 40.0 * length + 1.0, "{length} s a frame: {births} in {frames}");
		}
		for length in [0.1, 0.15, 0.25] {
			let (births, frames) = given(length);
			assert!((births - 40.0 * 4.0 / 60.0 * frames).abs() <= 4.0, "{length} s a frame: {births} in {frames}");
		}
	}

	/// Emitters beside the view for three seconds in client 0.751, by how far they stand past its right side.
	#[test]
	fn an_emitter_runs_while_some_of_its_box_is_in_view() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, NumberRange, Vector2};
		const TOP: u32 = 1;
		const LEFT: u32 = 3;
		let aspect = 1920.0 / 1080.0;
		let side = 35f32.to_radians().tan() * aspect;
		let runs = |beside: f32, direction: u32, speed: f32, drag: f32| {
			let mut model = ModelBuilder::new("Beside");
			let place = Vec3::new(side * 40.0 + beside * side.hypot(1.0), 0.0, -40.0);
			let part = model.part(&PartSpec { cframe: Affine3A::from_translation(place), size: Vec3::splat(0.2), ..Default::default() });
			model.child(
				part,
				InstanceBuilder::new("ParticleEmitter")
					.with_property("Rate", 50.0f32)
					.with_property("Lifetime", NumberRange::new(2.0, 2.0))
					.with_property("Speed", NumberRange::new(speed, speed))
					.with_property("Drag", drag)
					.with_property("SpreadAngle", Vector2::new(0.0, 0.0))
					.with_property("EmissionDirection", Enum::from_u32(direction)),
			);
			let document = model.into_document();
			let viewer = vec![ViewerKey { at: 0.0, cframe: [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 70.0, aspect }];
			let playback = Playback { time: 3.0, viewer, ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			resolved.apply_history(&document, &mut scene);
			scene.particles[0].births.as_ref().is_some_and(|births| !births.is_empty())
		};
		assert!(runs(10.0, LEFT, 20.0, 0.0), "its particles fly into the view");
		assert!(!runs(10.0, TOP, 20.0, 0.0), "they fly 40 studs along its side");
		assert!(!runs(30.0, LEFT, 20.0, 0.0), "they end short of it");
		assert!(runs(70.0, LEFT, 400.0, 12.0), "Drag stops them far short of it, and the box reaches in");
		assert!(!runs(70.0, TOP, 400.0, 12.0), "the same, along its side");
	}

	/// ParticleEmitter.Speed: "Each particle's velocity is chosen upon emission"; Lifetime, Rotation and RotSpeed are for "newly emitted
	/// particles" too. Emitters 10,000 studs off, so out of the view, are brought into it at 0.5 s and
	/// emit with what they were given in that frame, as those in view all along do.
	#[test]
	fn an_emitter_brought_into_view_emits_with_what_it_has_then() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Fx");
		let far = Affine3A::from_translation(Vec3::X * 10_000.0);
		let mut actions = Vec::new();
		let mut paths = Vec::new();
		for case in 0..8 {
			let (moved, on_part, rate) = (case & 4 != 0, case & 2 != 0, case & 1 != 0);
			let name = format!("{}{}{}", if moved { "Moved" } else { "Still" }, if on_part { "Part" } else { "Attachment" }, if rate { "Rate" } else { "Emit" });
			let part = model.part(&PartSpec { name: name.clone(), size: Vec3::splat(0.2), cframe: if moved && on_part { far } else { Affine3A::IDENTITY }, ..PartSpec::default() });
			let (parent, mover) = if on_part {
				(part, format!("Fx.{name}"))
			} else {
				let rest = crate::scene::build::cframe(if moved { far } else { Affine3A::IDENTITY });
				(model.child(part, InstanceBuilder::new("Attachment").with_name("At").with_property("CFrame", rest)), format!("Fx.{name}.At"))
			};
			let range = |value: f32| NumberRange::new(value, value);
			model.child(
				parent,
				InstanceBuilder::new("ParticleEmitter")
					.with_name("Jet")
					.with_property("Enabled", false)
					.with_property("Rate", 20.0f32)
					.with_property("Lifetime", range(4.0))
					.with_property("Speed", range(5.0))
					.with_property("Rotation", range(10.0))
					.with_property("RotSpeed", range(5.0)),
			);
			let path = format!("{mover}.Jet");
			if moved {
				actions.push(Action { at: 0.5, target: mover, set: [("CFrame".into(), cframe_json(Affine3A::IDENTITY))].into(), ..Default::default() });
			}
			let change = |property: &str, value: f32| (property.to_string(), serde_json::json!([value, value]));
			actions.push(Action { at: 0.5, target: path.clone(), set: [change("Lifetime", 2.0), change("Speed", 1.0), change("Rotation", 70.0), change("RotSpeed", 50.0)].into(), ..Default::default() });
			actions.push(if rate { Action { at: 0.5, target: path.clone(), enabled: Some(true), ..Default::default() } } else { Action { at: 0.5, target: path.clone(), emit: Some(Emit::Count(1)), ..Default::default() } });
			paths.push((path, rate));
		}
		let mut document = model.into_document();
		let viewer = vec![ViewerKey { at: 0.0, cframe: transform_cframe(&Affine3A::from_translation(Vec3::Z * 30.0)), fov: 70.0, aspect: 1.0 }];
		let playback = Playback { time: 1.1, actions, viewer, ..Default::default() };
		let resolved = playback.resolve(&document).unwrap();
		let scene = drawn_scene(&resolved, &mut document);
		let mut wrong = Vec::new();
		for (path, rate) in paths {
			let emitter = scene.particles.iter().find(|emitter| emitter.path == path).unwrap();
			let particles = crate::render::particles::simulate(emitter);
			assert!(if rate { (10..=12).contains(&particles.len()) } else { particles.len() == 1 }, "{path}: {} particles", particles.len());
			for particle in particles {
				// turned by the life it has left, of the 2 s it was given
				let turned = 70.0 + 50.0 * (2.0 - particle.age);
				if (particle.velocity.length() - 1.0).abs() > 1e-3 || (particle.rotation - turned).abs() > 0.1 {
					wrong.push(format!("{path}: moves at {}, not 1; turned {}, not {turned}", particle.velocity.length(), particle.rotation));
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// studio-automation ro-issues-1223/loose aside-frozen and aside-on, Roblox 0.751: particles already out when their emitter's
	/// EmissionDirection, SpreadAngle, Shape, ShapePartial, ShapeInOut or VelocityInheritance changes stay and move on as those of an emitter
	/// left alone (ShapeStyle is taken to go with them: not measured); those emitted after it go by the new value.
	#[test]
	fn particles_out_keep_the_way_they_were_sent_out() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, NumberRange, Vector2};
		let changes: [(&str, rbx_dom_weak::types::Variant, serde_json::Value); 7] = [
			("EmissionDirection", Enum::from_u32(1).into(), serde_json::json!(0)),
			("SpreadAngle", Vector2::new(0.0, 0.0).into(), serde_json::json!([60.0, 60.0])),
			("Shape", Enum::from_u32(0).into(), serde_json::json!(1)),
			("ShapeStyle", Enum::from_u32(0).into(), serde_json::json!(1)),
			("ShapePartial", 1.0f32.into(), serde_json::json!(0.0)),
			("ShapeInOut", Enum::from_u32(0).into(), serde_json::json!(1)),
			("VelocityInheritance", 1.0f32.into(), serde_json::json!(0.0)),
		];
		for (property, before, after) in changes {
			let drawn = |changed: Option<f32>| {
				let mut model = ModelBuilder::new("Fx");
				let arm = model.part(&PartSpec { name: "Arm".into(), size: Vec3::splat(4.0), ..PartSpec::default() });
				// (ShapePartial shows on a Disc)
				let shape = Enum::from_u32(if property == "ShapePartial" { 3 } else { 0 });
				let jet = InstanceBuilder::new("ParticleEmitter").with_name("Jet").with_property("Enabled", false).with_property("Shape", shape);
				let jet = jet.with_property("Lifetime", NumberRange::new(4.0, 4.0)).with_property("Speed", NumberRange::new(5.0, 5.0)).with_property("SpreadAngle", Vector2::new(0.0, 0.0));
				model.child(arm, jet.with_property(property, before.clone()));
				let mut document = model.into_document();
				let action = |at: f32| Action { at, target: "Fx.Arm.Jet".into(), ..Default::default() };
				let mut actions = vec![Action { emit: Some(Emit::Count(20)), ..action(0.25) }, Action { emit: Some(Emit::Count(20)), ..action(0.75) }];
				actions.extend(changed.map(|at| Action { set: [(property.to_string(), after.clone())].into(), ..action(at) }));
				actions.sort_by(|a, b| a.at.total_cmp(&b.at));
				// physics carries the part along X while it emits: one moved by its CFrame lends its particles no velocity
				let place = |at: f32| MotionKey { at, cframe: transform_cframe(&Affine3A::from_translation(Vec3::X * 12.0 * at)).to_vec(), easing: None, direction: None };
				let motion = vec![Motion { target: "Fx.Arm".into(), keys: vec![place(0.0), place(1.0)], physics_from: Some(0.0), ..Default::default() }];
				let playback = Playback { time: 1.0, actions, motion, ..Default::default() };
				let resolved = playback.resolve(&document).unwrap();
				let scene = drawn_scene(&resolved, &mut document);
				let mut out: Vec<(f32, Vec3, Vec3)> = crate::render::particles::simulate(&scene.particles[0]).iter().map(|particle| (particle.age, particle.position, particle.velocity)).collect();
				out.sort_by(|a, b| b.0.total_cmp(&a.0));
				assert_eq!(out.len(), 40, "{property}");
				(out.split_off(20), out)
			};
			let same = |a: &[(f32, Vec3, Vec3)], b: &[(f32, Vec3, Vec3)]| a.iter().zip(b).all(|(a, b)| (a.1 - b.1).length() < 1e-3 && (a.2 - b.2).length() < 1e-3);
			let (kept_after, kept) = drawn(None);
			let (born_after, _) = drawn(Some(0.0));
			let (after, out) = drawn(Some(0.5));
			assert!(same(&out, &kept), "{property}: those out move on as they were");
			assert!(same(&after, &born_after), "{property}: those emitted after it go by the new value");
			assert!(!same(&kept_after, &born_after), "{property}: the new value shows");
		}
	}

	/// What VelocityInheritance takes over is the velocity its part has as the particle is born, as a script or the physics set it: the
	/// assembly's linear velocity, and its turning about its centre of mass at the point the particle is born at. An anchored part's
	/// counts as a loose one's, one moved by its CFrame lends none of that motion, and a LockedToPart emitter takes none. Recorded in a
	/// Roblox client (0.751, two takes): offsets over a control's of 2 studs a second, for a velocity of 2 along X unless said.
	#[test]
	fn particles_take_over_the_velocity_their_part_was_given_as_recorded() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{NumberRange, Vector3};
		// the velocity of a particle born at 0.5 s from a part of 0.2 studs, and where it was born
		let born = |share: f32, locked: bool, stored: [f32; 3], sets: &[(f32, &str, [f32; 3])], motion: Vec<Motion>| {
			let mut model = ModelBuilder::new("Fx");
			let arm = model.part(&PartSpec { name: "Arm".into(), size: Vec3::splat(0.2), ..PartSpec::default() });
			let jet = InstanceBuilder::new("ParticleEmitter").with_name("Jet").with_property("Rate", 0.0f32).with_property("Lifetime", NumberRange::new(4.0, 4.0));
			model.child(arm, jet.with_property("Speed", NumberRange::new(0.0, 0.0)).with_property("VelocityInheritance", share).with_property("LockedToPart", locked));
			let mut document = model.into_document();
			document.dom.get_by_ref_mut(arm).unwrap().properties.insert("Velocity".into(), Vector3::new(stored[0], stored[1], stored[2]).into());
			let mut actions: Vec<Action> = sets.iter().map(|&(at, name, value)| Action { at, target: "Fx.Arm".into(), set: [(name.to_string(), serde_json::json!(value))].into(), ..Default::default() }).collect();
			actions.push(Action { at: 0.5, target: "Fx.Arm.Jet".into(), emit: Some(Emit::Count(1)), ..Default::default() });
			let playback = Playback { time: 1.5, actions, motion, ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let scene = drawn_scene(&resolved, &mut document);
			let out = crate::render::particles::simulate(&scene.particles[0]);
			assert_eq!(out.len(), 1);
			(out[0].velocity, out[0].position - out[0].velocity * out[0].age)
		};
		let along = |x: f32| [(0.25, "Velocity", [x, 0.0, 0.0])];
		let sliding = |physics: Option<f32>| {
			let key = |at: f32| MotionKey { at, cframe: vec![2.0 * at, 0.0, 0.0], easing: Some("Linear".into()), direction: None };
			vec![Motion { target: "Fx.Arm".into(), keys: vec![key(0.0), key(2.0)], physics_from: physics, ..Default::default() }]
		};
		let x = Vec3::X * 2.0;
		for (name, (velocity, _), recorded) in [
			("anchored", born(1.0, false, [0.0; 3], &along(2.0), vec![]), x),
			("half", born(0.5, false, [0.0; 3], &along(2.0), vec![]), x * 0.5),
			("negative", born(-1.0, false, [0.0; 3], &along(2.0), vec![]), -x),
			("none", born(0.0, false, [0.0; 3], &along(2.0), vec![]), Vec3::ZERO),
			("stopped after the birth", born(1.0, false, [0.0; 3], &[(0.25, "Velocity", [2.0, 0.0, 0.0]), (0.6, "Velocity", [0.0; 3])], vec![]), x),
			("LockedToPart", born(1.0, true, [0.0; 3], &along(2.0), vec![]), Vec3::ZERO),
			("moved by its CFrame, set to go up", born(1.0, false, [0.0; 3], &[(0.25, "Velocity", [0.0, 2.0, 0.0])], sliding(None)), Vec3::Y * 2.0),
			("moved by the physics and said to", born(1.0, false, [0.0; 3], &along(2.0), sliding(Some(0.0))), x),
			// a recording from before these were in it, and a file's own velocity
			("moved by the physics", born(1.0, false, [0.0; 3], &[], sliding(Some(0.0))), x),
			("as the file has it", born(1.0, false, [2.0, 0.0, 0.0], &[], vec![]), x),
			("as the file has it, moved by the physics", born(1.0, false, [0.0, 9.0, 0.0], &[], sliding(Some(0.0))), x),
		] {
			assert!((velocity - recorded).length() < 1e-3, "{name}: {velocity}, recorded {recorded}");
		}
		// turning 0.5 radians a second about Z: what the part does at the point the particle is born at
		let spin = Vec3::Z * 0.5;
		let (velocity, at) = born(1.0, false, [0.0; 3], &[(0.25, "RotVelocity", spin.to_array())], vec![]);
		assert!(at.length() > 0.01 && (velocity - spin.cross(at)).length() < 1e-5, "born at {at}: {velocity}");
		// and with its centre going -1 along X, as 2 studs above its assembly's centre of mass (recorded: -1.03 and -1.04)
		let (velocity, at) = born(1.0, false, [0.0; 3], &[(0.25, "RotVelocity", spin.to_array()), (0.25, "Velocity", [-1.0, 0.0, 0.0])], vec![]);
		assert!((velocity - spin.cross(at + Vec3::Y * 2.0)).length() < 1e-5, "born at {at}: {velocity}");
	}

	/// An emitter in an Attachment takes over the velocity of its part's centre, wherever the Attachment is and however the part turns.
	/// Recorded as the parts' above: 1 for a velocity of 2 along X, with the Attachment at the centre and 4 studs up, turning too, and for
	/// a part the physics moves; -0.5 for one welded 4 studs above a root that turns, whose centre goes at -1; 0 for one that turns alone.
	#[test]
	fn particles_of_an_attachment_take_over_the_velocity_of_its_parts_centre_as_recorded() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Matrix3, NumberRange, Vector3};
		let (along, turning) = (("Velocity", [2.0f32, 0.0, 0.0]), ("RotVelocity", [0.0f32, 0.0, 0.5]));
		for (up, sets, recorded) in [
			(0.0, vec![along], 2.0),
			(4.0, vec![along], 2.0),
			(4.0, vec![along, turning], 2.0),
			(0.0, vec![("Velocity", [-1.0, 0.0, 0.0]), turning], -1.0),
			(4.0, vec![turning], 0.0),
		] {
			let mut model = ModelBuilder::new("Fx");
			let arm = model.part(&PartSpec { name: "Arm".into(), size: Vec3::splat(0.2), ..PartSpec::default() });
			let jet = InstanceBuilder::new("ParticleEmitter").with_name("Jet").with_property("Rate", 0.0f32).with_property("Lifetime", NumberRange::new(4.0, 4.0));
			let jet = jet.with_property("Speed", NumberRange::new(0.0, 0.0)).with_property("VelocityInheritance", 1.0f32);
			model.child(arm, InstanceBuilder::new("Attachment").with_name("Hand").with_property("CFrame", CFrame::new(Vector3::new(0.0, up, 0.0), Matrix3::identity())).with_child(jet));
			let mut document = model.into_document();
			let mut actions: Vec<Action> = sets.iter().map(|&(name, value)| Action { at: 0.25, target: "Fx.Arm".into(), set: [(name.to_string(), serde_json::json!(value))].into(), ..Default::default() }).collect();
			actions.push(Action { at: 0.5, target: "Fx.Arm.Hand.Jet".into(), emit: Some(Emit::Count(1)), ..Default::default() });
			let playback = Playback { time: 1.5, actions, ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let scene = drawn_scene(&resolved, &mut document);
			let out = crate::render::particles::simulate(&scene.particles[0]);
			assert_eq!(out.len(), 1);
			assert!((out[0].velocity - Vec3::X * recorded).length() < 1e-3, "{up} up, {sets:?}: {}, recorded {recorded}", out[0].velocity);
		}
	}

	/// ParticleEmitter.Speed: "changing Speed does not affect active particles and they retain whatever speed they already have", also
	/// where the emitter's clock stands still in between: TimeScale 0 from the frame it emitted in, a new Speed, then TimeScale 1.
	#[test]
	fn a_particle_keeps_its_speed_when_its_frozen_emitter_gets_another() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..PartSpec::default() });
		model.child(
			arm,
			InstanceBuilder::new("ParticleEmitter")
				.with_name("Jet")
				.with_property("Rate", 0.0f32)
				.with_property("Lifetime", NumberRange::new(4.0, 4.0))
				.with_property("Speed", NumberRange::new(5.0, 5.0)),
		);
		let mut document = model.into_document();
		let action = |at: f32| Action { at, target: "Fx.Arm.Jet".into(), ..Default::default() };
		let actions = vec![
			Action { emit: Some(Emit::Count(1)), ..action(0.5) },
			Action { time_scale: Some(0.0), ..action(0.5) },
			Action { set: [("Speed".into(), serde_json::json!([9.0, 9.0]))].into(), ..action(0.8) },
			Action { time_scale: Some(1.0), ..action(1.0) },
			Action { emit: Some(Emit::Count(1)), ..action(1.25) },
		];
		let playback = Playback { time: 1.5, actions, ..Default::default() };
		let resolved = playback.resolve(&document).unwrap();
		let scene = drawn_scene(&resolved, &mut document);
		let speeds: Vec<i32> = crate::render::particles::simulate(&scene.particles[0]).iter().map(|particle| (particle.velocity.length() * 100.0).round() as i32).collect();
		assert_eq!(speeds, [500, 900]);
	}

	#[test]
	fn a_long_running_stream_keeps_emitting() {
		// Rate 400 (the most) and Lifetime 1 s drawn at 20 s: 400 particles alive, though 8,000 were born
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Map");
		let ground = model.part(&PartSpec { name: "Ground".into(), ..PartSpec::default() });
		model.child(ground, InstanceBuilder::new("ParticleEmitter").with_name("Mist").with_property("Rate", 400.0f32).with_property("Lifetime", NumberRange::new(1.0, 1.0)));
		let document = model.into_document();
		let playback = Playback { time: 20.0, ..Default::default() };
		let resolved = playback.resolve(&document).unwrap();
		let mut scene = crate::scene::extract::extract(&document);
		resolved.apply_history(&document, &mut scene);
		let alive = crate::render::particles::simulate(&scene.particles[0]).len();
		assert!((390..=410).contains(&alive), "{alive}");
	}

	#[test]
	fn bursts_sample_rounded_motion_and_size_keys_on_their_frame() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;

		let mut model = ModelBuilder::new("Fx");
		let plate = model.part(&PartSpec { name: "Plate".into(), ..Default::default() });
		let base = model.part(&PartSpec { name: "Base".into(), ..Default::default() });
		let tip = model.child(base, InstanceBuilder::new("Attachment").with_name("Tip"));
		for parent in [plate, tip] {
			model.child(parent, InstanceBuilder::new("ParticleEmitter").with_name("Burst").with_property("Rate", 0.0f32));
		}
		let mut document = model.into_document();
		// Frames 7, 8 and 9 round up, down and exactly. Large jumps on either side expose even a small blend.
		let times = [0.1, 0.11667, 0.13333, 0.15];
		let positions = [250_000.0, 3.0, 7.0, 125_000.0];
		let mut playback = Playback::default();
		for target in ["Fx.Plate", "Fx.Base.Tip"] {
			let keys = times.into_iter().zip(positions).map(|(at, x)| MotionKey { at, cframe: vec![x, 0.0, 0.0], ..Default::default() }).collect();
			playback.motion.push(Motion { target: target.into(), keys, ..Default::default() });
			for &at in &times[1..] {
				playback.actions.push(Action { at, target: format!("{target}.Burst"), emit: Some(Emit::Count(1)), ..Default::default() });
			}
		}
		let keys = times.into_iter().zip([16, 2, 4, 32]).map(|(at, x)| TweenKey { at, value: serde_json::json!([x, 1, 1]), ..Default::default() }).collect();
		playback.tweens.push(Tween { target: "Fx.Plate".into(), property: "Size".into(), keys, ..Default::default() });
		let mut resolved = playback.resolve(&document).unwrap();
		for count in 1..=3 {
			assert!(resolved.at((6 + count) as f32 / 60.0));
			let scene = drawn_scene(&resolved, &mut document);
			for path in [".Plate.Burst", ".Tip.Burst"] {
				let emitter = scene.particles.iter().find(|e| e.path.ends_with(path)).unwrap();
				let births = emitter.births.as_ref().unwrap();
				assert_eq!(births.iter().map(|b| b.cframe.translation.x).collect::<Vec<_>>(), positions[1..=count], "{}", emitter.path);
				if path == ".Plate.Burst" {
					assert_eq!(births.iter().map(|b| b.size.x).collect::<Vec<_>>(), [2.0, 4.0, 32.0][..count]);
				}
			}
		}
	}

	#[test]
	fn adjacent_fast_frames_keep_their_keys_and_interpolate_between_them() {
		for fps in [120.0_f32, 240.0] {
			let rounded = |frame: f32| (frame / fps * 1e5_f32).round() / 1e5;
			let key = |frame, x: f32| (rounded(frame), Affine3A::from_translation(Vec3::X * x), None, None);
			let track = Track { referent: Ref::none(), rest: Affine3A::IDENTITY, keys: vec![key(1.0, 1.0), key(2.0, 2.0), key(3.0, 3.0)].into(), physics_from: None };
			let mut cursor = 0;
			for frame in [1.0_f32, 1.5, 2.0, 2.5, 3.0] {
				let t = frame / fps;
				let pose = track.pose(t);
				assert_eq!(track.pose_cursor(t, &mut cursor), pose);
				if frame.fract() == 0.0 {
					assert_eq!(pose.translation.x, frame);
				} else {
					assert!((pose.translation.x - frame).abs() < 0.001);
				}
			}
		}
	}

	/// A frame's bursts leave from where their emitter is at the frame's particle step, whatever `cframe`
	/// and `partSize` a recording wrote at each call: an attachment moved to four corners in one frame,
	/// emitting after each move, leaves all four bursts at the last corner, and a part's emitter spawns
	/// over the part as the frame has it (a Roblox client: fixtures/playback-timing.luau "emitmove",
	/// three corners, an attachment, a part and two LockedToPart emitters, four sessions alike).
	#[test]
	fn a_frames_bursts_leave_from_where_the_emitter_is_then() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Fx");
		let plate = model.part(&PartSpec { name: "Plate".into(), size: Vec3::splat(0.2), ..PartSpec::default() });
		let corner = model.child(plate, InstanceBuilder::new("Attachment").with_name("Corner"));
		model.child(corner, InstanceBuilder::new("ParticleEmitter").with_name("Burst").with_property("Rate", 0.0f32).with_property("Lifetime", NumberRange::new(5.0, 5.0)));
		let field = model.part(&PartSpec { name: "Field".into(), size: Vec3::splat(1.0), ..PartSpec::default() });
		model.child(field, InstanceBuilder::new("ParticleEmitter").with_name("Lift").with_property("Rate", 0.0f32).with_property("Lifetime", NumberRange::new(5.0, 5.0)));
		let mut document = model.into_document();
		let corners = [Vec3::new(-6.0, 0.0, -4.0), Vec3::new(6.0, 0.0, -4.0), Vec3::new(6.0, 0.0, 4.0), Vec3::new(-6.0, 0.0, 4.0)];
		let at = |position: Vec3| -> Vec<f32> { cframe_json(Affine3A::from_translation(position)).as_array().unwrap().iter().map(|n| n.as_f64().unwrap() as f32).collect() };
		// the corner's track: still, then at the frame's last corner, then moved on at 0.3 s
		let later = Vec3::new(0.0, 3.0, 0.0);
		let motion = vec![Motion {
			target: "Fx.Plate.Corner".into(),
			keys: vec![
				MotionKey { at: 0.0, cframe: vec![0.0, 0.0, 0.0], ..Default::default() },
				MotionKey { at: 0.1, cframe: corners[3].to_array().to_vec(), ..Default::default() },
				MotionKey { at: 0.3 - 1.0 / 60.0, cframe: corners[3].to_array().to_vec(), ..Default::default() },
				MotionKey { at: 0.3, cframe: later.to_array().to_vec(), ..Default::default() },
			],
			..Default::default()
		}];
		// as a recording writes them: each burst with the place of its call
		let burst = |time: f32, corner: Vec3| Action { at: time, target: "Fx.Plate.Corner.Burst".into(), emit: Some(Emit::Count(8)), cframe: Some(at(corner)), ..Default::default() };
		let lift = |count: u32, position: Vec3, size: [f32; 3]| Action { at: 0.1, target: "Fx.Field.Lift".into(), emit: Some(Emit::Count(count)), cframe: Some(at(position)), part_size: Some(size), ..Default::default() };
		let mut actions: Vec<Action> = corners.iter().map(|&corner| burst(0.1, corner)).collect();
		// an emit at 0.3 s that the recording saw at the corner, before the move of its frame
		actions.push(burst(0.3, corners[3]));
		actions.extend([lift(3, Vec3::new(0.0, 0.2, 0.0), [12.0, 0.1, 8.0]), lift(5, Vec3::new(10.0, 0.2, 0.0), [4.0, 0.1, 4.0])]);
		let playback = Playback { time: 0.5, actions, motion, ..Default::default() };
		let resolved = playback.resolve(&document).unwrap();
		let scene = drawn_scene(&resolved, &mut document);
		let of = |name: &str| scene.particles.iter().find(|emitter| emitter.path.ends_with(name)).and_then(|emitter| emitter.births.clone()).unwrap_or_default();
		let (bursts, lifts) = (of("Burst"), of("Lift"));
		assert_eq!(bursts.len(), 40);
		let near = |birth: &Birth, place: Vec3| (Vec3::from(birth.cframe.translation) - place).length() < 1e-4;
		assert_eq!(bursts.iter().filter(|birth| near(birth, corners[3])).count(), 32, "the frame's four bursts at its last corner");
		assert_eq!(bursts.iter().filter(|birth| near(birth, later)).count(), 8, "the later burst where its frame has the attachment");
		// a part's emitter over the part as the frame has it (unmoved, its own size)
		assert_eq!(lifts.len(), 8);
		assert!(lifts.iter().all(|birth| birth.size == Vec3::splat(1.0) && near(birth, Vec3::ZERO)), "{lifts:?}");
		// a cframe goes with a count, and has twelve numbers
		let mode = Action { emit: Some(Emit::Mode("attributes".into())), ..burst(0.1, corners[0]) };
		assert!(Playback { actions: vec![mode], ..Default::default() }.resolve(&document).is_err());
		let short = Action { cframe: Some(vec![1.0, 2.0, 3.0]), ..burst(0.1, corners[0]) };
		assert!(Playback { actions: vec![short], ..Default::default() }.resolve(&document).is_err());
	}

	#[test]
	fn a_folder_track_does_not_replace_the_part_framing_an_attachment() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let pose = |x: f32| Affine3A::from_translation(Vec3::X * x);
		let key = |at, x| MotionKey { at, cframe: transform_cframe(&pose(x)).to_vec(), ..Default::default() };
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
		let folder = model.child(arm, InstanceBuilder::new("Folder").with_name("Holder"));
		let tip = model.child(folder, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(pose(2.0))));
		model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32));
		let mut document = model.into_document();
		let mut playback = Playback {
			frames: Some(vec![0.0, 0.01, 0.02]),
			actions: [0.01, 0.02].into_iter().map(|at| Action {
				at, target: "Fx.Arm.Holder.Tip.Dust".into(), emit: Some(Emit::Count(1)), ..Default::default()
			}).collect(),
			motion: vec![
				Motion { target: "Fx.Arm".into(), keys: vec![key(0.0, 0.0)], ..Default::default() },
				Motion { target: "Fx.Arm.Holder".into(), keys: vec![key(0.01, 0.0), key(0.02, 100.0)], ..Default::default() },
			],
			..Default::default()
		};
		let read = |r: &Resolved<'_>, document: &Document| {
			let mut scene = crate::scene::extract::extract(document);
			r.apply_history(document, &mut scene);
			scene.particles[0].births.as_ref().unwrap().iter().map(|b| b.cframe.translation.x.round() as i32).collect::<Vec<_>>()
		};
		let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.02, true, true).unwrap();
		assert_eq!(read(live.resolved(), &document), [2, 2]);
		playback.frames.as_mut().unwrap().push(0.03);
		playback.motion[0].keys.push(key(0.03, 30.0));
		overlay.switch_to_file(&mut document);
		let grown = live.grow(&playback, &document, &[], &[], &[0]).unwrap();
		assert_eq!(grown.anew, None);
		let fresh = playback.resolve_at(&document, 0.03).unwrap();
		let undo = fresh.apply_state(&mut document).unwrap();
		assert_eq!(read(&fresh, &document), [12, 22]);
		undo.restore(&mut document);
		overlay.switch_to_applied(&mut document);
		live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
		assert_eq!(read(live.resolved(), &document), [12, 22]);
	}

	#[test]
	fn a_later_parent_keeps_the_tip_offset_at_birth() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;

		let pose = |x: f32, degrees: f32| Affine3A::from_rotation_translation(Quat::from_rotation_z(degrees.to_radians()), Vec3::X * x);
		let far = 134_217_728.0;
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), cframe: pose(far, 0.0), ..Default::default() });
		model.child(model.model, InstanceBuilder::new("Model").with_name("Rig")
			.with_property("WorldPivotData", Variant::OptionalCFrame(Some(cframe(pose(far + 16.0, 0.0))))));
		let folder = model.child(arm, InstanceBuilder::new("Folder").with_name("Holder"));
		let base = model.child(folder, InstanceBuilder::new("Attachment").with_name("Base").with_property("CFrame", cframe(pose(-far, 0.0))));
		let tip = model.child(base, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(pose(1.0, 0.0))));
		model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32)
			.with_property("Speed", NumberRange::new(0.0, 0.0)).with_property("LockedToPart", false));
		let mut file = model.into_document();
		let dt = 1.0 / 64.0;
		let burst = |at| Action { at, target: "Fx.Arm.Holder.Base.Tip.Dust".into(), emit: Some(Emit::Count(1)), ..Default::default() };
		let parent = |at, path: &str| Action { at, target: "Fx.Arm.Holder".into(), parent: Some(path.into()), ..Default::default() };
		let tween = |at, duration, to| Tween {
			at, duration, target: "Fx.Arm.Holder.Base.Tip".into(), property: "CFrame".into(),
			to: Some(cframe_json(to)), easing: Some("Linear".into()), ..Default::default()
		};
		let mut playback = Playback { frames: Some(vec![0.0, dt]), actions: vec![burst(dt)], ..Default::default() };
		let expected = [(1.0, 0.0), (17.0, 0.0), (18.0, 22.5), (3.0, 67.5), (3.0, 67.5), (4.0, 112.5)];
		let check = |r: &Resolved<'_>, document: &Document, count: usize| {
			let mut scene = crate::scene::extract::extract(document);
			r.apply_history(document, &mut scene);
			let dust = &scene.particles[0];
			let births = dust.births.as_ref().unwrap();
			let particles = crate::render::particles::simulate(dust);
			assert_eq!((births.len(), particles.len()), (count, count));
			for ((birth, particle), &(x, angle)) in births.iter().zip(&particles).zip(&expected) {
				let world = pose(x, angle);
				assert!(particle.position.distance(Vec3::X * x) < 1e-4);
				assert!(birth.cframe.abs_diff_eq(world, 1e-4));
			}
			assert!(dust.cframe.abs_diff_eq(births[count - 1].cframe, 1e-4));
		};

		let mut applied = file.copy();
		let mut live = LiveState::new(&playback, &file, dt, true, true, &mut applied).unwrap();
		check(live.resolved(), &applied, 1);
		playback.frames.as_mut().unwrap().push(2.0 * dt);
		playback.actions.extend([burst(2.0 * dt), parent(2.0 * dt, "Fx.Rig")]);
		let grown = live.grow(&playback, &file, &[], &[], &[]).unwrap();
		assert_eq!(grown.anew, None);
		live.apply(&file, &mut applied, &grown, &mut Changes::default()).unwrap();
		check(live.resolved(), &applied, 2);

		playback.frames.as_mut().unwrap().extend([3.0 * dt, 4.0 * dt, 5.0 * dt]);
		playback.tweens.extend([tween(3.0 * dt, 4.0 * dt, pose(5.0, 90.0)), tween(4.0 * dt, 2.0 * dt, pose(4.0, 112.5))]);
		playback.actions.extend([burst(3.0 * dt), burst(4.0 * dt), parent(4.0 * dt, "Fx.Arm"), burst(4.0 * dt), burst(5.0 * dt)]);
		assert_eq!(live.grow(&playback, &file, &[], &[], &[]).unwrap().anew, Some("tweens"));
		let (live, mut overlay) = LiveState::new_in_place(&playback, &mut file, 5.0 * dt, true, true).unwrap();
		check(live.resolved(), &file, 6);
		overlay.switch_to_file(&mut file);
		let mut archived = playback.resolve(&file).unwrap();
		for (step, count) in [(5, 6), (1, 1), (4, 5), (3, 3), (2, 2)] {
			assert!(archived.at(step as f32 * dt));
			let undo = archived.apply_state(&mut file).unwrap();
			check(&archived, &file, count);
			undo.restore(&mut file);
		}
	}

	#[test]
	fn particle_births_cross_folders_during_a_reversing_tween() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let pose = |x: f32| Affine3A::from_translation(Vec3::X * x);
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
		let folder = model.child(arm, InstanceBuilder::new("Folder").with_name("Holder"));
		let tip = model.child(folder, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(pose(2.0))));
		model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32));
		let mut document = model.into_document();
		let frames: Vec<_> = (0..=9).map(|i| i as f32 * 0.01).collect();
		let playback = Playback {
			actions: frames[1..].iter().map(|&at| Action {
				at, target: "Fx.Arm.Holder.Tip.Dust".into(), emit: Some(Emit::Count(1)), ..Default::default()
			}).collect(),
			frames: Some(frames),
			tweens: vec![Tween {
				at: 0.01, target: "Fx.Arm".into(), property: "CFrame".into(), to: Some(cframe_json(pose(8.0))),
				duration: 0.02, easing: Some("Linear".into()), repeat_count: 1, reverses: true, ..Default::default()
			}],
			..Default::default()
		};
		let resolved = playback.resolve_at(&document, 0.09).unwrap();
		let undo = resolved.apply_state(&mut document).unwrap();
		let mut scene = crate::scene::extract::extract(&document);
		resolved.apply_history(&document, &mut scene);
		let births = scene.particles[0].births.as_ref().unwrap();
		let xs = births.iter().map(|b| b.cframe.translation.x.round() as i32).collect::<Vec<_>>();
		assert_eq!(xs, [6, 10, 6, 2, 6, 10, 6, 2, 2]);
		undo.restore(&mut document);
	}

	#[test]
	fn a_burst_keeps_its_point_or_part_bounds_after_reparenting() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, NumberRange};

		let mut model = ModelBuilder::new("Fx");
		let plate = model.part(&PartSpec { name: "Plate".into(), size: Vec3::splat(8.0), ..Default::default() });
		let tip = model.child(plate, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(Affine3A::from_translation(Vec3::Y * 10.0))));
		model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust")
			.with_property("Rate", 0.0f32).with_property("Speed", NumberRange::new(0.0, 0.0))
			.with_property("ShapeStyle", Enum::from_u32(1)).with_property("LockedToPart", false));
		let mut document = model.into_document();
		let target = "Fx.Plate.Tip.Dust";
		let burst = |at| Action { at, target: target.into(), emit: Some(Emit::Count(1)), ..Default::default() };
		let parent = |at, path: &str| Action { at, target: target.into(), parent: Some(path.into()), ..Default::default() };
		let mut playback = Playback { frames: Some(vec![0.0, 0.01]), actions: vec![burst(0.01)], ..Default::default() };
		let check = |r: &Resolved<'_>, document: &Document, expected: &[f32]| {
			let mut scene = crate::scene::extract::extract(document);
			r.apply_history(document, &mut scene);
			let particles = crate::render::particles::simulate(&scene.particles[0]);
			let ys = particles.iter().map(|p| p.position.y).collect::<Vec<_>>();
			assert_eq!(ys, expected);
		};
		let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.01, true, true).unwrap();
		check(live.resolved(), &document, &[10.0]);
		for (at, actions, expected) in [
			(0.02, vec![parent(0.02, "Fx.Plate"), burst(0.02)], &[10.0, 4.0][..]),
			(0.03, vec![Action { at: 0.03, target: "Fx.Plate".into(), set: [("Size".into(), serde_json::json!([12, 12, 12]))].into(), ..Default::default() }, burst(0.03)], &[10.0, 4.0, 6.0]),
			(0.04, vec![parent(0.04, "Fx.Plate.Tip"), burst(0.04)], &[10.0, 4.0, 6.0, 10.0]),
		] {
			playback.frames.as_mut().unwrap().push(at);
			playback.actions.extend(actions);
			overlay.switch_to_file(&mut document);
			let fresh = playback.resolve_at(&document, at).unwrap();
			let undo = fresh.apply_state(&mut document).unwrap();
			check(&fresh, &document, expected);
			undo.restore(&mut document);
			let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
			assert_eq!(grown.anew, None);
			overlay.switch_to_applied(&mut document);
			live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
			check(live.resolved(), &document, expected);
		}
	}

	#[test]
	fn particle_births_use_the_parent_and_local_frame_at_each_step() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;

		let pose = |x: f32| Affine3A::from_translation(Vec3::X * x);
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
		model.part(&PartSpec { name: "Other".into(), cframe: pose(100.0), ..Default::default() });
		let tip = model.child(arm, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(pose(2.0))));
		let end = model.child(tip, InstanceBuilder::new("Attachment").with_name("End").with_property("CFrame", cframe(pose(1.0))));
		model.child(end, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 125.0f32)
			.with_property("Lifetime", NumberRange::new(0.1, 0.1)).with_property("LockedToPart", false));
		let mut document = model.into_document();
		let eye = Affine3A::from_translation(Vec3::Z * 500.0);
		let mut playback = Playback {
			frames: Some(vec![0.0]),
			viewer: vec![ViewerKey { at: 0.0, cframe: transform_cframe(&eye), fov: 90.0, aspect: 1.0 }],
			..Default::default()
		};
		let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.0, true, true).unwrap();
		let mut scene = crate::scene::extract::extract(&document);
		live.resolved().apply_history(&document, &mut scene);
		let mut kept = 0;
		let mut forgotten = 0;
		for i in 1..=256 {
			let time = i as f32 / 100.0;
			playback.frames.as_mut().unwrap().push(time);
			let write = |target: &str, x| Action { at: time, target: target.into(), set: [("CFrame".into(), cframe_json(pose(x)))].into(), ..Default::default() };
			if i == 3 {
				playback.actions.push(write("Fx.Arm.Tip", 9.0));
				playback.actions.push(write("Fx.Arm.Tip", 4.0));
			}
			if i == 5 || i == 9 {
				let parent = if i == 5 { "Fx.Other" } else { "Fx.Arm" };
				playback.actions.push(Action { at: time, target: "Fx.Arm.Tip".into(), parent: Some(parent.into()), ..Default::default() });
			}
			if i == 12 {
				// A correction for the previous frame arrives with a return to the
				// same offset. Comparing the two drawn attachment poses misses it.
				playback.actions.push(Action { at: 0.11, ..write("Fx.Arm.Tip", 7.0) });
				playback.actions.push(write("Fx.Arm.Tip", 4.0));
			}
			if i >= 2 {
				playback.actions.push(write("Fx.Arm", i as f32));
			}
			overlay.switch_to_file(&mut document);
			let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
			assert_eq!(grown.anew, None);
			overlay.switch_to_applied(&mut document);
			live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			kept += live.resolved().apply_history_timed(&document, &mut scene).emitters_kept;
			let births = scene.particles[0].births.as_ref().unwrap();
			assert!(!births.is_empty());
			for birth in births.iter() {
				let step = (birth.born * 100.0).round() as i32;
				let base = match step {
					1 => 0.0,
					5..=8 => 100.0,
					_ => step as f32,
				};
				let expected = base + match step {
					1 | 2 => 3.0,
					11 if i >= 12 => 8.0,
					_ => 5.0,
				};
				assert_eq!(birth.cframe.translation.x, expected, "at {i}, born at {step}");
				assert_eq!(birth.velocity, Vec3::ZERO);
			}
			live.begin_sweep(&document, &playback, time, true, crate::scene::legacy::read_on);
			for index in 0..live.channel_count() {
				forgotten += live.forget_channel(&document, index, time, true);
			}
		}
		assert!(kept > 240 && forgotten > 220, "{kept} kept, {forgotten} forgotten");
		assert!(live.held()[1] < 32);
	}

	#[test]
	fn model_births_follow_primary_switches_and_pivot_fallbacks() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let pose = |x: f32| Affine3A::from_translation(Vec3::X * x);
		let mut model = ModelBuilder::new("Fx");
		let a = model.part(&PartSpec { name: "A".into(), cframe: pose(3.0), ..Default::default() });
		let b = model.part(&PartSpec { name: "B".into(), cframe: pose(30.0), ..Default::default() });
		model.set(model.model, "PrimaryPart", Variant::Ref(a));
		model.set(model.model, "WorldPivotData", Variant::OptionalCFrame(Some(cframe(pose(70.0)))));
		model.set(a, "PivotOffset", cframe(pose(2.0)));
		model.set(b, "PivotOffset", cframe(pose(4.0)));
		let folder = model.child(model.model, InstanceBuilder::new("Folder").with_name("Holder"));
		let tip = model.child(folder, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(pose(1.0))));
		model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32));
		let mut document = model.into_document();
		let burst = |at| Action { at, target: "Fx.Holder.Tip.Dust".into(), emit: Some(Emit::Count(1)), ..Default::default() };
		let primary = |at, path: &str| Action {
			at, target: "Fx".into(), set: [("PrimaryPart".into(), serde_json::json!(path))].into(), ..Default::default()
		};
		let playback = Playback {
			frames: Some(vec![0.0, 0.01, 0.02, 0.03, 0.04, 0.05, 0.06]),
			actions: vec![
				burst(0.01),
				primary(0.02, ""), burst(0.02), primary(0.02, "Fx.B"),
				primary(0.03, "nil"), burst(0.03),
				Action { at: 0.04, target: "Fx".into(), set: [("WorldPivotData".into(), cframe_json(pose(80.0)))].into(), ..Default::default() },
				burst(0.04),
				Action { at: 0.05, target: "Fx.A".into(), set: [("CFrame".into(), cframe_json(pose(8.0))), ("PivotOffset".into(), cframe_json(pose(3.0)))].into(), ..Default::default() },
				primary(0.05, "Fx.A"), burst(0.05),
				// A back link to the mounting attachment isn't a part.
				primary(0.06, "Fx.Holder.Tip"), burst(0.06),
			],
			..Default::default()
		};
		for (time, count) in [(0.06, 6), (0.03, 3), (0.05, 5)] {
			let resolved = playback.resolve_at(&document, time).unwrap();
			let undo = resolved.apply_state(&mut document).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			resolved.apply_history(&document, &mut scene);
			let expected = [6.0, 35.0, 71.0, 81.0, 12.0, 81.0];
			let dust = &scene.particles[0];
			assert_eq!(dust.cframe.translation.x, expected[count - 1]);
			let xs = dust.births.as_ref().unwrap().iter().map(|b| b.cframe.translation.x).collect::<Vec<_>>();
			assert_eq!(xs, &expected[..count]);
			undo.restore(&mut document);
		}
	}

	#[test]
	fn clearing_a_primary_uses_the_parts_inside_at_birth() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let pose = |x: f32| Affine3A::from_translation(Vec3::X * x);
		let mut model = ModelBuilder::new("Fx");
		let a = model.part(&PartSpec { name: "A".into(), size: Vec3::splat(2.0), ..Default::default() });
		let b = model.part(&PartSpec { name: "B".into(), cframe: pose(10.0), size: Vec3::splat(2.0), ..Default::default() });
		let group = model.child(model.model, InstanceBuilder::new("Folder").with_name("Group"));
		model.dom.transfer_within(b, group);
		model.set(model.model, "PrimaryPart", Variant::Ref(a));
		let tip = model.child(model.model, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(pose(1.0))));
		model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32));
		let mut document = model.into_document();
		let burst = |at| Action { at, target: "Fx.Tip.Dust".into(), emit: Some(Emit::Count(1)), ..Default::default() };
		let playback = Playback {
			frames: Some(vec![0.0, 0.01, 0.02, 0.03, 0.04]),
			actions: vec![
				burst(0.01),
				Action { at: 0.02, target: "Fx".into(), set: [("PrimaryPart".into(), serde_json::Value::Null)].into(), ..Default::default() },
				burst(0.02),
				Action {
					at: 0.03, target: "Fx.Group.B".into(),
					set: [("Size".into(), serde_json::json!([6.0, 2.0, 2.0])), ("CFrame".into(), cframe_json(pose(20.0)))].into(),
					..Default::default()
				},
				burst(0.03),
				Action { at: 0.04, target: "Fx.Group".into(), parent: Some(String::new()), ..Default::default() },
				burst(0.04),
			],
			..Default::default()
		};
		let resolved = playback.resolve_at(&document, 0.04).unwrap();
		let undo = resolved.apply_state(&mut document).unwrap();
		let mut scene = crate::scene::extract::extract(&document);
		resolved.apply_history(&document, &mut scene);
		let xs = scene.particles[0].births.as_ref().unwrap().iter().map(|b| b.cframe.translation.x).collect::<Vec<_>>();
		// Bounds at the two middle steps are [-1, 11] and [-1, 23].
		assert_eq!(xs, [1.0, 6.0, 12.0, 1.0]);
		undo.restore(&mut document);
	}

	#[test]
	fn a_former_primary_follows_late_keys_on_its_ancestor() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let pose = |x: f32| Affine3A::from_translation(Vec3::X * x);
		let key = |at, x| MotionKey { at, cframe: transform_cframe(&pose(x)).to_vec(), ..Default::default() };
		let mut model = ModelBuilder::new("Fx");
		let carrier = model.child(model.model, InstanceBuilder::new("Model").with_name("Carrier")
			.with_property("WorldPivotData", Variant::OptionalCFrame(Some(cframe(pose(0.0))))));
		let a = model.part(&PartSpec { name: "A".into(), cframe: pose(3.0), ..Default::default() });
		model.dom.transfer_within(a, carrier);
		model.part(&PartSpec { name: "B".into(), cframe: pose(50.0), ..Default::default() });
		model.set(model.model, "PrimaryPart", Variant::Ref(a));
		let tip = model.child(model.model, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(pose(1.0))));
		model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32));
		let mut document = model.into_document();
		let burst = |at| Action { at, target: "Fx.Tip.Dust".into(), emit: Some(Emit::Count(1)), ..Default::default() };
		let mut playback = Playback {
			frames: Some(vec![0.0, 0.01, 0.02, 0.03]),
			actions: vec![burst(0.01), burst(0.02), Action {
				at: 0.03, target: "Fx".into(), set: [("PrimaryPart".into(), serde_json::json!("Fx.B"))].into(), ..Default::default()
			}, burst(0.03)],
			motion: vec![Motion { target: "Fx.Carrier".into(), keys: vec![key(0.0, 0.0), key(0.01, 10.0)], ..Default::default() }],
			..Default::default()
		};
		let read = |r: &Resolved<'_>, document: &Document| {
			let mut scene = crate::scene::extract::extract(document);
			let stats = r.apply_history_timed(document, &mut scene);
			let xs = scene.particles[0].births.as_ref().unwrap().iter().map(|b| b.cframe.translation.x.round() as i32).collect::<Vec<_>>();
			(xs, stats.emitters_kept)
		};
		let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.03, true, true).unwrap();
		assert_eq!(read(live.resolved(), &document).0, [14, 14, 51]);
		live.begin_sweep(&document, &playback, 0.03, true, crate::scene::legacy::read_on);
		assert!(live.motion_floor(0, 0.03) < 0.01);
		assert_eq!(live.forget_motion(0, 0, 0.03, true), 0);
		playback.frames.as_mut().unwrap().push(0.04);
		playback.motion[0].keys.push(key(0.04, 40.0));
		overlay.switch_to_file(&mut document);
		let grown = live.grow(&playback, &document, &[], &[], &[0]).unwrap();
		assert_eq!(grown.anew, None);
		let fresh = playback.resolve_at(&document, 0.04).unwrap();
		let undo = fresh.apply_state(&mut document).unwrap();
		assert_eq!(read(&fresh, &document).0, [14, 24, 51]);
		undo.restore(&mut document);
		overlay.switch_to_applied(&mut document);
		live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
		assert_eq!(read(live.resolved(), &document), (vec![14, 24, 51], 1));
	}

	/// A recording lists as many frames as hours of play have, and no more: one with more is refused where it is read, alone and live.
	#[test]
	fn a_recording_lists_only_so_many_frames() {
		let read = |count: usize| serde_json::from_str::<Playback>(&format!("{{\"frames\": [{}0]}}", "0,".repeat(count - 1)));
		assert_eq!(read(super::MOST_FRAMES).unwrap().frames.unwrap().len(), super::MOST_FRAMES);
		assert!(read(super::MOST_FRAMES + 1).unwrap_err().to_string().contains("at most"));
		for none in ["{}", r#"{"frames": null}"#] {
			assert_eq!(serde_json::from_str::<Playback>(none).unwrap().frames, None);
		}

		let mut live = crate::scene::live::Live::new();
		let take = format!("{{\"playbackVersion\": 2, \"frames\": [{}0]}}", "0,".repeat(super::MOST_FRAMES));
		assert!(live.push(crate::scene::live::LiveFrame { playback: take.as_bytes(), ..Default::default() }).is_err());
	}

	/// A live scene whose motion lost keys has forgotten some of its past, whether or not a track lost any of its own with them.
	#[test]
	fn a_motion_without_its_first_keys_is_a_forgotten_past() {
		use crate::scene::build::{ModelBuilder, PartSpec};

		let keys: Vec<_> = [0.0, 0.01, 0.02].into_iter().map(|at| MotionKey { at, cframe: transform_cframe(&Affine3A::from_translation(Vec3::X * at)).to_vec(), ..Default::default() }).collect();
		// (there is no motion 7, so no track of it either)
		for (index, count, forgot) in [(0, 0, false), (0, 1, true), (7, 0, false), (7, 1, true)] {
			let mut model = ModelBuilder::new("Fx");
			model.part(&PartSpec { name: "A".into(), ..Default::default() });
			let mut document = model.into_document();
			let playback = Playback { frames: Some(vec![0.0, 0.01, 0.02]), motion: vec![Motion { target: "Fx.A".into(), keys: keys.clone(), ..Default::default() }], ..Default::default() };
			let (mut live, _) = LiveState::new_in_place(&playback, &mut document, 0.02, true, true).unwrap();
			assert!(!live.resolved().forgot());
			assert_eq!(live.forget_motion(index, count, 0.0, false), 0);
			assert_eq!(live.resolved().forgot(), forgot, "motion {index} without {count} of its keys");
		}
	}

	#[test]
	fn a_primary_correction_revises_the_view_even_when_the_pose_returns() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		for fast in [false, true] {
			let mut model = ModelBuilder::new("Fx");
			let a = model.part(&PartSpec { name: "A".into(), ..Default::default() });
			model.part(&PartSpec { name: "B".into(), cframe: Affine3A::from_translation(Vec3::X * 1000.0), ..Default::default() });
			model.set(model.model, "PrimaryPart", Variant::Ref(a));
			let tip = model.child(model.model, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(Affine3A::IDENTITY)));
			model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 125.0f32));
			let mut document = model.into_document();
			let eye = Affine3A::from_translation(Vec3::Z * 10.0);
			let primary = |at, path: &str| Action {
				at, target: "Fx".into(), set: [("PrimaryPart".into(), serde_json::json!(path))].into(), ..Default::default()
			};
			let mut playback = Playback {
				frames: Some(vec![0.0, 0.01, 0.02]),
				viewer: vec![ViewerKey { at: 0.0, cframe: transform_cframe(&eye), fov: 70.0, aspect: 1.0 }],
				actions: vec![primary(0.01, "Fx.A")],
				..Default::default()
			};
			let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.02, true, fast).unwrap();
			let read = |r: &Resolved<'_>, document: &Document| {
				let mut scene = crate::scene::extract::extract(document);
				r.apply_history(document, &mut scene);
				scene.particles[0].births.as_ref().unwrap().iter().map(|b| (b.born * 100.0).round() as i32).collect::<Vec<_>>()
			};
			assert_eq!(read(live.resolved(), &document), [1, 2]);
			playback.frames.as_mut().unwrap().push(0.03);
			playback.actions.extend([primary(0.02, "Fx.B"), primary(0.03, "Fx.A")]);
			overlay.switch_to_file(&mut document);
			let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
			assert_eq!(grown.anew, None);
			overlay.switch_to_applied(&mut document);
			live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
			// Only the first and third steps gave a particle, by a clock that went on through the second.
			assert_eq!(read(live.resolved(), &document), [1, 3]);
		}
	}

	#[test]
	fn carried_model_births_keep_the_file_pivot_without_primary_swaps() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let pose = |x: f32| Affine3A::from_translation(Vec3::X * x);
		let turn = Affine3A::from_mat3_translation(glam::Mat3::from_cols(Vec3::Y, Vec3::NEG_X, Vec3::Z), Vec3::new(10.0, 0.0, 0.0));
		let key = |at, frame| MotionKey { at, cframe: transform_cframe(&frame).to_vec(), ..Default::default() };
		for primary in [false, true] {
			let mut model = ModelBuilder::new("Fx");
			model.set(model.model, "WorldPivotData", Variant::OptionalCFrame(Some(cframe(Affine3A::IDENTITY))));
			let rig = model.child(model.model, InstanceBuilder::new("Model").with_name("Rig")
				.with_property("WorldPivotData", Variant::OptionalCFrame(Some(cframe(pose(3.0))))));
			let arm = model.part(&PartSpec { name: "Arm".into(), cframe: pose(5.0), ..Default::default() });
			model.dom.transfer_within(arm, rig);
			model.set(arm, "PivotOffset", cframe(pose(2.0)));
			let tip = model.child(rig, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(pose(1.0))));
			model.set(rig, "PrimaryPart", Variant::Ref(if primary { arm } else { tip }));
			model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32));
			let mut document = model.into_document();
			let playback = Playback {
				frames: Some(vec![0.0, 0.01, 0.02]),
				actions: vec![
					Action { at: 0.01, target: "Fx.Rig.Tip.Dust".into(), emit: Some(Emit::Count(1)), ..Default::default() },
				],
				motion: vec![Motion { target: "Fx".into(), keys: vec![key(0.01, turn), key(0.02, pose(9e9))], ..Default::default() }],
				..Default::default()
			};
			let check = |r: &Resolved<'_>, document: &Document| {
				let mut scene = crate::scene::extract::extract(document);
				r.apply_history(document, &mut scene);
				let births = scene.particles[0].births.as_ref().unwrap();
				assert_eq!(births.len(), 1);
				let expected = Vec3::new(10.0, if primary { 8.0 } else { 4.0 }, 0.0);
				assert!(Vec3::from(births[0].cframe.translation).distance(expected) < 1e-4);
			};
			let fresh = playback.resolve_at(&document, 0.02).unwrap();
			let undo = fresh.apply_state(&mut document).unwrap();
			check(&fresh, &document);
			undo.restore(&mut document);
			let (live, _) = LiveState::new_in_place(&playback, &mut document, 0.02, true, true).unwrap();
			check(live.resolved(), &document);
		}
	}

	#[test]
	fn a_non_part_cannot_supply_a_motion_rest_frame() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let mut model = ModelBuilder::new("Fx");
		let root = model.model;
		let tip = model.child(root, InstanceBuilder::new("Attachment").with_property("CFrame", cframe(Affine3A::from_translation(Vec3::Y))));
		model.set(root, "PrimaryPart", Variant::Ref(tip));
		model.part(&PartSpec { name: "Body".into(), cframe: Affine3A::from_translation(Vec3::X), ..Default::default() });
		let document = model.into_document();
		assert_eq!(Vec3::from(rest_cframe(&document, root).unwrap().translation), Vec3::X);
	}

	#[test]
	fn a_rejected_frame_leaves_no_motion_or_property_writes_behind() {
		use crate::scene::build::{ModelBuilder, PartSpec};

		let mut model = ModelBuilder::new("Fx");
		let block = model.part(&PartSpec { name: "Block".into(), ..Default::default() });
		let mut document = model.into_document();
		document.attached.insert(block, 0.25);
		let before = document.dom.get_by_ref(block).unwrap().properties.clone();
		let playback: Playback = serde_json::from_value(serde_json::json!({
			"frames": [0.0, 1.0],
			"motion": [{"target": "Fx.Block", "keys": [{"at": 0.0, "cframe": [5, 6, 7]}]}],
			"actions": [
				{"target": "Fx.Block", "set": {"Transparency": 0.5}},
				{"target": "Fx.Block", "at": 1.0, "set": {"Size": "big"}}
			]
		})).unwrap();
		let mut resolved = playback.resolve_at(&document, 1.0).unwrap();
		for _ in 0..2 {
			let error = resolved.apply_state(&mut document).err().expect("bad Size");
			assert!(error.to_string().contains("Fx.Block.Size"));
			assert_eq!(document.dom.get_by_ref(block).unwrap().properties, before);
			assert_eq!(document.attached.get(&block), Some(&0.25));
		}
		assert!(resolved.at(0.0));
		let undo = resolved.apply_state(&mut document).unwrap();
		assert_ne!(document.dom.get_by_ref(block).unwrap().properties, before);
		undo.restore(&mut document);
		assert_eq!(document.dom.get_by_ref(block).unwrap().properties, before);
		assert_eq!(document.attached.get(&block), Some(&0.25));
	}

	#[test]
	fn cyclic_mount_parents_are_rejected_before_application() {
		use crate::scene::build::ModelBuilder;
		use rbx_dom_weak::InstanceBuilder;

		let mut model = ModelBuilder::new("Fx");
		let root = model.model;
		let a = model.child(root, InstanceBuilder::new("Folder").with_name("A"));
		let b = model.child(root, InstanceBuilder::new("Folder").with_name("B"));
		let mut document = model.into_document();
		let link = |child: &str, parent: &str| Action { at: 0.01, target: child.into(), parent: Some(parent.into()), ..Default::default() };
		let mut playback = Playback {
			frames: Some(vec![0.0, 0.01]),
			actions: vec![link("Fx.A", "Fx.B"), link("Fx.B", "Fx.A")],
			..Default::default()
		};
		let resolved = playback.resolve_at(&document, 0.01).unwrap();
		assert!(resolved.apply_state(&mut document).is_err());
		assert_eq!(document.dom.get_by_ref(a).unwrap().parent(), root);
		assert_eq!(document.dom.get_by_ref(b).unwrap().parent(), root);
		let start = Playback { frames: Some(vec![0.0]), ..Default::default() };
		let (mut live, mut overlay) = LiveState::new_in_place(&start, &mut document, 0.0, true, true).unwrap();
		overlay.switch_to_file(&mut document);
		let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
		assert_eq!(grown.anew, None);
		overlay.switch_to_applied(&mut document);
		assert!(live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).is_err());
		assert_eq!(document.dom.get_by_ref(a).unwrap().parent(), root);
		assert_eq!(document.dom.get_by_ref(b).unwrap().parent(), root);

		// The last write on the same step breaks the cycle.
		playback.actions.push(link("Fx.B", "Fx"));
		let resolved = playback.resolve_at(&document, 0.01).unwrap();
		let undo = resolved.apply_state(&mut document).unwrap();
		assert_eq!(document.dom.get_by_ref(a).unwrap().parent(), b);
		undo.restore(&mut document);
	}

	#[test]
	fn model_mount_births_use_the_primary_at_the_step() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::{InstanceBuilder, ustr};

		let pose = |x: f32| Affine3A::from_translation(Vec3::X * x);
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), cframe: pose(3.0), ..Default::default() });
		model.dom.get_by_ref_mut(model.model).unwrap().properties.insert(ustr("PrimaryPart"), Variant::Ref(arm));
		model.dom.get_by_ref_mut(arm).unwrap().properties.insert(ustr("PivotOffset"), Variant::CFrame(cframe(pose(2.0))));
		let tip = model.child(model.model, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(pose(1.0))));
		model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32));
		let mut document = model.into_document();
		let burst = |at| Action { at, target: "Fx.Tip.Dust".into(), emit: Some(Emit::Count(1)), ..Default::default() };
		let playback = Playback {
			frames: Some(vec![0.0, 0.01, 0.02]),
			actions: vec![burst(0.01), Action {
				at: 0.02, target: "Fx.Arm".into(),
				set: [("CFrame".into(), cframe_json(pose(30.0))), ("PivotOffset".into(), cframe_json(pose(4.0)))].into(),
				..Default::default()
			}, burst(0.02)],
			..Default::default()
		};
		let resolved = playback.resolve_at(&document, 0.02).unwrap();
		let undo = resolved.apply_state(&mut document).unwrap();
		let mut scene = crate::scene::extract::extract(&document);
		resolved.apply_history(&document, &mut scene);
		let dust = &scene.particles[0];
		assert_eq!(dust.cframe.translation.x, 35.0);
		let xs = dust.births.as_ref().unwrap().iter().map(|b| b.cframe.translation.x).collect::<Vec<_>>();
		assert_eq!(xs, [6.0, 35.0]);
		undo.restore(&mut document);
	}

	#[test]
	fn moving_a_mount_off_camera_does_not_hide_earlier_rate_births() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;

		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
		model.child(arm, InstanceBuilder::new("ParticleEmitter").with_property("Rate", 125.0f32));
		let mut document = model.into_document();
		let eye = Affine3A::from_translation(Vec3::Z * 10.0);
		let away = Affine3A::from_translation(Vec3::X * 1000.0);
		let playback = Playback {
			frames: Some(vec![0.0, 0.01, 0.02, 0.03]),
			viewer: vec![ViewerKey { at: 0.0, cframe: transform_cframe(&eye), fov: 70.0, aspect: 1.0 }],
			actions: vec![Action { at: 0.02, target: "Fx.Arm".into(), set: [("CFrame".into(), cframe_json(away))].into(), ..Default::default() }],
			..Default::default()
		};
		let resolved = playback.resolve_at(&document, 0.03).unwrap();
		let undo = resolved.apply_state(&mut document).unwrap();
		let mut scene = crate::scene::extract::extract(&document);
		resolved.apply_history(&document, &mut scene);
		let births = scene.particles[0].births.as_ref().unwrap();
		assert_eq!(births.len(), 1);
		assert_eq!(births[0].cframe.translation.x, 0.0);
		undo.restore(&mut document);
	}

	#[test]
	fn a_late_camera_key_changes_an_already_scanned_interval() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;

		let eye = |at, x: f32| ViewerKey {
			at, cframe: transform_cframe(&Affine3A::from_translation(Vec3::new(x, 0.0, 10.0))), fov: 70.0, aspect: 1.0,
		};
		let read = |r: &Resolved<'_>, document: &Document| {
			let mut scene = crate::scene::extract::extract(document);
			r.apply_history(document, &mut scene);
			let dust = &scene.particles[0];
			(dust.clocks, dust.births.as_ref().unwrap().iter().map(|b| (b.stream, b.born, b.spawned)).collect::<Vec<_>>())
		};
		for fast in [false, true] {
			for first in [false, true] {
				let mut model = ModelBuilder::new("Fx");
				let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
				model.child(arm, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 125.0f32));
				let mut document = model.into_document();
				let mut playback = Playback {
					frames: Some(vec![0.0, 0.01, 0.02]),
					viewer: if first { Vec::new() } else { vec![eye(0.0, 0.0), eye(0.02, 0.0)] },
					actions: vec![Action { at: 0.02, target: "Fx.Arm.Dust".into(), emit: Some(Emit::Count(1)), ..Default::default() }],
					..Default::default()
				};
				let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.02, true, fast).unwrap();
				assert_eq!(read(live.resolved(), &document).1.len(), 3);
				// The camera at 20 ms sees nothing. A first key also covers the preceding frames.
				playback.frames.as_mut().unwrap().push(0.03);
				playback.viewer.extend([eye(0.02, 1000.0), eye(0.03, 0.0)]);
				overlay.switch_to_file(&mut document);
				let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
				assert_eq!(grown.anew, None);
				let fresh = playback.resolve_at(&document, 0.03).unwrap();
				let undo = fresh.apply_state(&mut document).unwrap();
				let expected = read(&fresh, &document);
				undo.restore(&mut document);
				assert_eq!(expected.1.len(), if first { 2 } else { 3 });
				overlay.switch_to_applied(&mut document);
				live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
				assert_eq!(read(live.resolved(), &document), expected, "fast={fast}, first={first}");
			}
		}
	}

	#[test]
	fn a_corrected_mount_revises_particle_clocks_and_rate_births() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;

		for (fast, absent) in [(false, false), (true, false), (false, true), (true, true)] {
			let mut model = ModelBuilder::new("Fx");
			let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
			model.child(arm, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 125.0f32));
			let mut document = model.into_document();
			let eye = Affine3A::from_translation(Vec3::Z * 10.0);
			let write = |at, x| Action {
				at, target: "Fx.Arm".into(),
				set: [("CFrame".into(), cframe_json(Affine3A::from_translation(Vec3::X * x)))].into(),
				..Default::default()
			};
			let mut playback = Playback {
				frames: Some(vec![0.0, 0.01, 0.02]),
				viewer: vec![ViewerKey { at: 0.0, cframe: transform_cframe(&eye), fov: 70.0, aspect: 1.0 }],
				actions: vec![write(0.0, 0.0), Action {
					at: 0.02, target: "Fx.Arm.Dust".into(), emit: Some(Emit::Count(1)), ..Default::default()
				}],
				..Default::default()
			};
			let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.02, true, fast).unwrap();
			let read = |r: &Resolved<'_>, document: &Document| {
				let mut scene = crate::scene::extract::extract(document);
				r.apply_history(document, &mut scene);
				let dust = &scene.particles[0];
				dust.births.as_ref().unwrap().iter().map(|b| (b.stream, b.born, b.spawned, b.cframe.translation.x)).collect::<Vec<_>>()
			};
			assert_eq!(read(live.resolved(), &document).len(), 3);
			// Only the already drawn 20 ms frame was out of view. The current pose did not change.
			playback.frames.as_mut().unwrap().push(0.03);
			playback.actions.extend([write(0.02, 1000.0), write(0.03, 0.0)]);
			overlay.switch_to_file(&mut document);
			let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
			assert_eq!(grown.anew, None);
			let fresh = playback.resolve_at(&document, 0.03).unwrap();
			let undo = fresh.apply_state(&mut document).unwrap();
			let expected = read(&fresh, &document);
			undo.restore(&mut document);
			assert_eq!(expected.len(), 3);
			overlay.switch_to_applied(&mut document);
			live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
			if absent {
				// The emitter misses the take carrying the correction, then returns unchanged.
				let mut scene = crate::scene::extract::extract(&document);
				scene.particles.clear();
				live.resolved().apply_history(&document, &mut scene);
				playback.frames.as_mut().unwrap().push(0.04);
				overlay.switch_to_file(&mut document);
				let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
				assert_eq!(grown.anew, None);
				let fresh = playback.resolve_at(&document, 0.04).unwrap();
				let undo = fresh.apply_state(&mut document).unwrap();
				let expected = read(&fresh, &document);
				undo.restore(&mut document);
				overlay.switch_to_applied(&mut document);
				live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
				assert_eq!(read(live.resolved(), &document), expected, "fast={fast}, after absence");
				continue;
			}
			assert_eq!(read(live.resolved(), &document), expected, "fast={fast}");
			let scans = live.into_scans();
			overlay.switch_to_file(&mut document);
			playback.frames.as_mut().unwrap().push(0.04);
			playback.actions.extend([write(0.03, 1000.0), write(0.04, 0.0)]);
			let mut remade = playback.resolve_at(&document, 0.04).unwrap();
			remade.resume(scans, &document, &playback);
			let undo = remade.apply_state(&mut document).unwrap();
			assert_eq!(read(&remade, &document).len(), 3);
			undo.restore(&mut document);
		}
	}

	/// A live scene has drawn the frame that switches an emitter off when a Clear or an Emit of that same frame comes: it goes on as if
	/// it had known, to the particles' own random numbers after the emitter is on again.
	#[test]
	fn a_clear_or_emit_that_comes_after_the_switch_off_was_drawn_counts_in_its_frame() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;

		let act = |at: f32, enabled: Option<bool>, clear: bool, emit: Option<u32>| Action { at, target: "Fx.Arm.Dust".into(), enabled, clear, emit: emit.map(Emit::Count), ..Default::default() };
		let read = |r: &Resolved<'_>, document: &Document| {
			let mut scene = crate::scene::extract::extract(document);
			r.apply_history(document, &mut scene);
			scene.particles[0].births.as_ref().unwrap().iter().map(|birth| (birth.at, birth.stream, birth.index)).collect::<Vec<_>>()
		};
		// (drawn with these, those that come late, how many frames the last picture's particles come from)
		let (off, on) = (|| act(0.02, Some(false), false, None), || act(0.03, Some(true), false, None));
		let cases = [
			(vec![off(), act(0.02, None, true, None)], vec![act(0.02, None, false, Some(1))], 1),
			(vec![off(), act(0.02, None, true, None)], vec![act(0.02, None, false, Some(1)), on()], 2),
			(vec![off()], vec![act(0.02, None, true, None), on()], 1),
			(vec![off(), act(0.02, None, false, Some(1))], vec![act(0.02, None, true, None), on()], 1),
		];
		for (case, (drawn, late, frames)) in cases.into_iter().enumerate() {
			for fast in [false, true] {
				let mut model = ModelBuilder::new("Fx");
				let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
				model.child(arm, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 250.0f32));
				let mut document = model.into_document();
				let mut playback = Playback { frames: Some(vec![0.0, 0.01, 0.02]), actions: drawn.clone(), ..Default::default() };
				let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.02, true, fast).unwrap();
				read(live.resolved(), &document);
				playback.frames.as_mut().unwrap().extend([0.03, 0.04]);
				playback.actions.extend(late.iter().cloned());
				overlay.switch_to_file(&mut document);
				let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
				assert_eq!(grown.anew, None);
				let fresh = playback.resolve_at(&document, 0.04).unwrap();
				let undo = fresh.apply_state(&mut document).unwrap();
				let expected = read(&fresh, &document);
				undo.restore(&mut document);
				let mut from: Vec<f32> = expected.iter().map(|birth| birth.0).collect();
				from.sort_by(f32::total_cmp);
				from.dedup();
				assert_eq!(from.len(), frames, "case {case}: {expected:?}");
				overlay.switch_to_applied(&mut document);
				live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
				assert_eq!(read(live.resolved(), &document), expected, "case {case}, fast={fast}");
			}
		}
	}

	#[test]
	fn an_emit_or_switch_at_the_last_scanned_frame_precedes_the_next_rate_step() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;

		let read = |r: &Resolved<'_>, document: &Document| {
			let mut scene = crate::scene::extract::extract(document);
			r.apply_history(document, &mut scene);
			scene.particles[0].births.as_ref().unwrap().iter().map(|b| (b.index, b.cframe.translation.x)).collect::<Vec<_>>()
		};
		for fast in [false, true] {
			for emit in [false, true] {
				let mut model = ModelBuilder::new("Fx");
				let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
				model.child(arm, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 125.0f32));
				let mut document = model.into_document();
				let mut playback = Playback { frames: Some(vec![0.0, 0.01, 0.02]), ..Default::default() };
				let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.02, true, fast).unwrap();
				assert_eq!(read(live.resolved(), &document), [(0, 0.0), (1, 0.0)]);
				playback.frames.as_mut().unwrap().push(0.03);
				playback.actions.extend([
					Action {
						at: 0.02, target: "Fx.Arm.Dust".into(),
						emit: emit.then_some(Emit::Count(1)), enabled: (!emit).then_some(false), ..Default::default()
					},
					Action {
						at: 0.02, target: "Fx.Arm".into(),
						set: [("CFrame".into(), cframe_json(Affine3A::from_translation(Vec3::X)))].into(), ..Default::default()
					},
				]);
				overlay.switch_to_file(&mut document);
				let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
				assert_eq!(grown.anew, None);
				let fresh = playback.resolve_at(&document, 0.03).unwrap();
				let undo = fresh.apply_state(&mut document).unwrap();
				let expected = read(&fresh, &document);
				undo.restore(&mut document);
				if emit {
					// The burst precedes the second Rate birth even though it arrived later.
					assert_eq!(expected, [(1, 1.0), (0, 0.0), (2, 1.0), (3, 1.0)]);
				} else {
					assert_eq!(expected, [(0, 0.0), (1, 1.0)]);
				}
				overlay.switch_to_applied(&mut document);
				live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
				assert_eq!(read(live.resolved(), &document), expected, "fast={fast}, emit={emit}");
			}
		}
	}

	#[test]
	fn later_motion_keys_update_old_particle_frames_without_backdating_a_local_write() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let pose = |x: f32| Affine3A::from_translation(Vec3::X * x);
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
		let tip = model.child(arm, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(pose(2.0))));
		model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32));
		let mut document = model.into_document();
		let key = |at, x| MotionKey { at, cframe: transform_cframe(&pose(x)).to_vec(), ..Default::default() };
		let burst = |at| Action { at, target: "Fx.Arm.Tip.Dust".into(), emit: Some(Emit::Count(1)), cframe: Some(transform_cframe(&pose(999.0)).to_vec()), ..Default::default() };
		let mut playback = Playback {
			frames: Some(vec![0.0, 0.01, 0.02, 0.03]),
			actions: vec![
				burst(0.01),
				burst(0.02),
				Action { at: 0.02, target: "Fx.Arm.Tip".into(), set: [("CFrame".into(), cframe_json(pose(5.0)))].into(), ..Default::default() },
				burst(0.03),
			],
			motion: vec![Motion { target: "Fx.Arm".into(), keys: vec![key(0.0, 0.0), key(0.02, 20.0)], ..Default::default() }],
			..Default::default()
		};
		let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.03, true, true).unwrap();
		let read = |r: &Resolved<'_>, document: &Document| {
			let mut scene = crate::scene::extract::extract(document);
			let stats = r.apply_history_timed(document, &mut scene);
			let xs = scene.particles[0].births.as_ref().unwrap().iter().map(|b| b.cframe.translation.x.round() as i32).collect::<Vec<_>>();
			(xs, stats.emitters_kept)
		};
		assert_eq!(read(live.resolved(), &document).0, [12, 25, 25]);
		playback.frames.as_mut().unwrap().push(0.04);
		playback.motion[0].keys.push(key(0.04, 40.0));
		overlay.switch_to_file(&mut document);
		let grown = live.grow(&playback, &document, &[], &[], &[0]).unwrap();
		assert_eq!(grown.anew, None);
		overlay.switch_to_applied(&mut document);
		live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
		assert_eq!(read(live.resolved(), &document), (vec![12, 25, 35], 1));

		// An attachment's own track is absolute until a local property overrides it.
		overlay.switch_to_file(&mut document);
		playback.motion.push(Motion { target: "Fx.Arm.Tip".into(), keys: vec![key(0.0, 60.0), key(0.04, 100.0)], ..Default::default() });
		let resolved = playback.resolve_at(&document, 0.04).unwrap();
		let undo = resolved.apply_state(&mut document).unwrap();
		assert_eq!(read(&resolved, &document).0, [70, 25, 35]);
		undo.restore(&mut document);

		// Property keys still interpolate between values. They are local even on a tracked part.
		playback.motion.truncate(1);
		playback.actions.retain(|action| action.emit.is_some());
		let local = |at, x| TweenKey { at, value: cframe_json(pose(x)), ..Default::default() };
		playback.tweens.push(Tween { target: "Fx.Arm.Tip".into(), property: "CFrame".into(),
			keys: vec![local(0.0, 0.0), local(0.02, 6.0), local(0.04, 2.0)], ..Default::default() });
		let resolved = playback.resolve_at(&document, 0.04).unwrap();
		let undo = resolved.apply_state(&mut document).unwrap();
		assert_eq!(read(&resolved, &document).0, [13, 26, 34]);
		undo.restore(&mut document);
	}

	/// A moving Attachment stands where its track puts it whatever its parent: under a Model, whose
	/// pivot is not the frame its attachments are read in, and moved out under a Folder in the same
	/// moment. An attack's arm Models do both: each Attachment goes under the effect's Folder, is
	/// tracked there and emits LockedToPart bursts, which the engine draws on the track and which were
	/// drawn by the world's origin, written against the model's pivot and read against the Folder's frame.
	#[test]
	fn a_moving_attachment_stands_on_its_track_whatever_its_parent() {
		use crate::scene::build::{ModelBuilder, cframe};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{NumberRange, Vector3};
		let mut model = ModelBuilder::new("Fx");
		let root = model.dom.root_ref();
		let visuals = model.child(root, InstanceBuilder::new("Folder").with_name("Visuals"));
		let pivot = Variant::OptionalCFrame(Some(cframe(Affine3A::from_translation(Vec3::new(0.0, 0.0, 20.0)))));
		let arm = model.child(visuals, InstanceBuilder::new("Model").with_name("LHand").with_property("WorldPivotData", pivot));
		model.child(arm, InstanceBuilder::new("Part").with_name("Hand").with_property("CFrame", cframe(Affine3A::from_translation(Vec3::new(0.0, 50.0, 0.0)))).with_property("Size", Vector3::new(1.0, 1.0, 1.0)));
		let attachment = model.child(arm, InstanceBuilder::new("Attachment").with_name("Attachment"));
		let emitter = InstanceBuilder::new("ParticleEmitter").with_name("Burst").with_property("Rate", 0.0f32).with_property("Speed", NumberRange::new(0.0, 0.0)).with_property("Lifetime", NumberRange::new(5.0, 5.0)).with_property("LockedToPart", true);
		model.child(attachment, emitter);
		let mut document = model.into_document();
		document.roots.push(visuals);
		let target = Vec3::new(10.0, 2.0, -3.0);
		let at = |position: Vec3| -> Vec<f32> { cframe_json(Affine3A::from_translation(position)).as_array().unwrap().iter().map(|n| n.as_f64().unwrap() as f32).collect() };
		let drawn = |document: &mut Document, moved_out: bool| -> (Vec3, Vec<Vec3>) {
			let mut actions = vec![Action { at: 0.1, target: "Visuals.LHand.Attachment.Burst".into(), class: Some("ParticleEmitter".into()), emit: Some(Emit::Count(4)), cframe: Some(at(target)), ..Default::default() }];
			if moved_out {
				actions.insert(0, Action { at: 0.1, target: "Visuals.LHand.Attachment".into(), parent: Some("Visuals".into()), ..Default::default() });
			}
			let keys = vec![MotionKey { at: 0.05, cframe: at(target - Vec3::X), ..Default::default() }, MotionKey { at: 0.1, cframe: at(target), ..Default::default() }];
			let playback = Playback { time: 0.5, actions, motion: vec![Motion { target: "Visuals.LHand.Attachment".into(), keys, ..Default::default() }], ..Default::default() };
			let resolved = playback.resolve(document).unwrap();
			let undo = resolved.apply_state(document).unwrap();
			let mut scene = crate::scene::extract::extract(document);
			resolved.apply_history(document, &mut scene);
			let world = Vec3::from(super::super::beams::world_cframe(document, attachment).unwrap().translation);
			let burst = scene.particles.iter().find(|emitter| emitter.path.ends_with("Burst")).expect("the burst's emitter is in the scene");
			let positions = crate::render::particles::simulate(burst).iter().map(|particle| particle.position).collect();
			undo.restore(document);
			(world, positions)
		};
		for moved_out in [false, true] {
			let (world, positions) = drawn(&mut document, moved_out);
			assert!((world - target).length() < 1e-3, "moved out {moved_out}: the attachment at {world}, its track at {target}");
			assert_eq!(positions.len(), 4, "moved out {moved_out}");
			assert!(positions.iter().all(|position| (*position - target).length() < 1e-2), "moved out {moved_out}: {positions:?}");
		}
	}

	/// An instance reference set by a playback names the instance by its path, null for none: a beam
	/// parented without attachments and given them later (a recording of a script that does so: r-engine),
	/// drawn from then on, until one of them is taken away.
	#[test]
	fn references_set_by_path_play_back() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::extract::extract;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Matrix3, Vector3};
		let mut model = ModelBuilder::new("Fx");
		let holder = model.part(&PartSpec { name: "Holder".into(), ..PartSpec::default() });
		let at = |x: f32| CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity());
		model.child(holder, InstanceBuilder::new("Attachment").with_name("A").with_property("CFrame", at(-4.0)));
		model.child(holder, InstanceBuilder::new("Attachment").with_name("B").with_property("CFrame", at(4.0)));
		model.child(holder, InstanceBuilder::new("Beam").with_name("Beam"));
		let mut document = model.into_document();
		let set = |at: f32, property: &str, value: serde_json::Value| Action { at, target: "Fx.Holder.Beam".into(), set: [(property.to_string(), value)].into_iter().collect(), ..Default::default() };
		let playback = Playback {
			actions: vec![
				set(0.1, "Attachment0", serde_json::json!("Fx.Holder.A")),
				set(0.1, "Attachment1", serde_json::json!("Fx.Holder.B")),
				set(0.3, "Attachment1", serde_json::Value::Null),
			],
			..Default::default()
		};
		let beams_at = |document: &mut Document, time: f32| -> Vec<(Vec3, Vec3)> {
			let undo = state_at(&playback, document, time);
			let beams = extract(document).beams.iter().map(|beam| (Vec3::from(beam.attachment0.translation), Vec3::from(beam.attachment1.translation))).collect();
			undo.restore(document);
			beams
		};
		assert!(beams_at(&mut document, 0.05).is_empty(), "no attachments yet");
		assert_eq!(beams_at(&mut document, 0.2), [(Vec3::new(-4.0, 0.0, 0.0), Vec3::new(4.0, 0.0, 0.0))]);
		assert!(beams_at(&mut document, 0.4).is_empty(), "Attachment1 taken away");
		// put back as the file has it
		let beam = resolve(&document, "Fx.Holder.Beam").unwrap()[0];
		assert!(props::reference(document.dom.get_by_ref(beam).unwrap(), "Attachment0").is_none());
		// a reference takes a path or null, and the path names an instance
		assert!(Playback { actions: vec![set(0.1, "Attachment0", serde_json::json!(4))], ..Default::default() }.resolve(&document).is_err());
		assert!(Playback { actions: vec![set(0.1, "Attachment0", serde_json::json!("Fx.Holder.C"))], ..Default::default() }.resolve(&document).is_err());
	}

	/// The Enabled and TimeScale of an effect count for what it emits however a playback writes them: a tween, a set back to
	/// the file's value and an `add` as the plain sets that hold the same values.
	#[test]
	fn an_effect_s_switch_and_time_scale_are_tweened_and_put_back() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		let world = |class: &str, on: bool| {
			let mut model = ModelBuilder::new("Fx");
			let arm = model.part(&PartSpec { name: "Arm".into(), ..PartSpec::default() });
			let a = model.child(arm, InstanceBuilder::new("Attachment").with_name("A"));
			let b = model.child(arm, InstanceBuilder::new("Attachment").with_name("B"));
			let mut effect = InstanceBuilder::new(class).with_name("E").with_property("Enabled", on);
			if matches!(class, "Beam" | "Trail") {
				effect = effect.with_property("Attachment0", Variant::Ref(a)).with_property("Attachment1", Variant::Ref(b));
			}
			model.child(arm, effect);
			model.into_document()
		};
		let tween = |text: &str| Playback { tweens: vec![spec::tween(text).unwrap()], ..Default::default() };
		let sets = |texts: &[String]| Playback { actions: texts.iter().map(|text| spec::set(text).unwrap()).collect(), ..Default::default() };
		let plain = |texts: &[&str]| sets(&texts.iter().map(|text| text.to_string()).collect::<Vec<_>>());
		let keys = |property: &str, keys: serde_json::Value| -> Playback {
			serde_json::from_value(serde_json::json!({"tweens": [{"target": "Fx.Arm.E", "property": property, "keys": keys}]})).unwrap()
		};
		let same = |class: &str, on: bool, playback: &Playback, expected: &Playback, what: &str| {
			let document = world(class, on);
			let effect = resolve(&document, "Fx.Arm.E").unwrap()[0];
			let read = |playback: &Playback| {
				let resolved = playback.resolve_at(&document, 1.5).unwrap();
				let timeline = &resolved.timelines[&effect];
				(0..=90).map(|i| i as f32 / 60.0).map(|t| (timeline.enabled_at(t), timeline.particle_time(0.0, t), timeline.spawn_time(0.0, t))).collect::<Vec<_>>()
			};
			let (found, expected) = (read(playback), read(expected));
			for (i, (found, expected)) in found.iter().zip(&expected).enumerate() {
				assert!(found.0 == expected.0 && (found.1 - expected.1).abs() < 1e-4 && (found.2 - expected.2).abs() < 1e-4, "{class}, {what}, frame {i}: {found:?}, not {expected:?}");
			}
			assert!(what.contains("back") || expected.iter().any(|frame| *frame != expected[0]), "{class}, {what}: nothing happens");
		};
		for class in ["ParticleEmitter", "Trail", "Beam", "Fire", "Smoke", "Sparkles"] {
			// a tween to false is on until its end (30 steps from the frame before 0.5 s), one to true from its first step
			same(class, true, &tween("Fx.Arm.E.Enabled=false@0.5+0.5:Linear"), &plain(&["Fx.Arm.E.Enabled=false@0.98333"]), "tweened off");
			same(class, false, &tween("Fx.Arm.E.Enabled=true@0.5+0.5:Linear"), &plain(&["Fx.Arm.E.Enabled=true@0.5"]), "tweened on");
			same(class, true, &keys("Enabled", serde_json::json!([{"at": 0, "value": true}, {"at": 0.5, "value": false}])), &plain(&["Fx.Arm.E.Enabled=false@0.5"]), "off by keys");
			same(class, true, &plain(&["Fx.Arm.E.Enabled=false@0.2", "Fx.Arm.E.Enabled=initial@0.6"]), &plain(&["Fx.Arm.E.Enabled=false@0.2", "Fx.Arm.E.Enabled=true@0.6"]), "put back");
			if matches!(class, "Trail" | "Beam") {
				continue;
			}
			let steps: Vec<String> = (30..=59).map(|i| format!("Fx.Arm.E.TimeScale={}@{}", 1.0 - (i - 29) as f32 / 30.0, i as f32 / 60.0)).collect();
			same(class, true, &tween("Fx.Arm.E.TimeScale=0@0.5+0.5:Linear"), &sets(&steps), "slowed by a tween");
			same(class, true, &plain(&["Fx.Arm.E.TimeScale=0.25@0.2", "Fx.Arm.E.TimeScale=initial@0.6"]), &plain(&["Fx.Arm.E.TimeScale=0.25@0.2", "Fx.Arm.E.TimeScale=1@0.6"]), "TimeScale put back");
			same(class, true, &plain(&["Fx.Arm.E.TimeScale=0.25@0.2", "Fx.Arm.E.TimeScale+=0.5@0.6"]), &plain(&["Fx.Arm.E.TimeScale=0.25@0.2", "Fx.Arm.E.TimeScale=0.75@0.6"]), "added to");
			// one emitter's timeScale action among a tween's steps stands until the next one
			let mut with = tween("Fx.Arm.E.TimeScale=0@0.5+0.5:Linear");
			with.actions.push(Action { at: 1.2, target: "Fx.Arm.E".into(), time_scale: Some(1.0), ..Default::default() });
			let mut expected = sets(&steps);
			expected.actions.push(Action { at: 1.2, target: "Fx.Arm.E".into(), time_scale: Some(1.0), ..Default::default() });
			same(class, true, &with, &expected, "a timeScale after a tween");
		}
		// what is forced on the command line still wins
		let mut forced = tween("Fx.Arm.E.Enabled=true@0.5+0.5:Linear");
		forced.actions.push(Action { at: 0.8, target: "Fx.Arm.E".into(), enabled: Some(false), force: true, ..Default::default() });
		same("ParticleEmitter", false, &forced, &plain(&["Fx.Arm.E.Enabled=true@0.5", "Fx.Arm.E.Enabled=false@0.8"]), "forced off");
		// and the cost report's reading: an emitter tweened off ends
		let document = world("ParticleEmitter", true);
		assert!(tween("Fx.Arm.E.Enabled=false@0.5+0.5:Linear").natural_end_info(&document).looping_emitters.is_empty());
		// one switched off, or its Rate or TimeScale held at 0, and put back emits on
		for (off, back) in [("Enabled=false", "Enabled=initial"), ("Rate=0", "Rate=initial"), ("TimeScale=0", "TimeScale=initial")] {
			let (off, back) = (format!("Fx.Arm.E.{off}@0.2"), format!("Fx.Arm.E.{back}@0.6"));
			assert!(plain(&[&off]).natural_end_info(&document).looping_emitters.is_empty(), "{off}");
			assert_eq!(plain(&[&off, &back]).natural_end_info(&document).looping_emitters.len(), 1, "{back}");
		}
		// and one tweened on is on from the tween's first step: its particles live 10 s
		let looping = tween("Fx.Arm.E.Enabled=true@0.5+2:Linear").natural_end_info(&world("ParticleEmitter", false)).looping_emitters;
		assert_eq!(looping.iter().map(|emitter| emitter.steady_state_at).collect::<Vec<_>>(), [10.5]);
	}

	/// The end `cost --duration auto` finds: what a stopped effect has out lives on, and an emitter is steady a life after its
	/// Rate last changed.
	#[test]
	fn a_playback_ends_once_what_a_stopped_emitter_left_is_gone() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::{InstanceBuilder, types::NumberRange};
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..PartSpec::default() });
		model.child(arm, InstanceBuilder::new("ParticleEmitter").with_name("E").with_property("Rate", 20.0f32).with_property("Lifetime", NumberRange::new(1.0, 3.0)));
		let document = model.into_document();
		let end = |sets: &[&str], tweens: &[&str]| {
			let playback = Playback {
				actions: sets.iter().map(|text| spec::set(text).unwrap()).collect(),
				tweens: tweens.iter().map(|text| spec::tween(text).unwrap()).collect(),
				..Default::default()
			};
			let end = playback.natural_end_info(&document);
			(end.seconds, end.steady_state_at)
		};
		assert_eq!(end(&["Fx.Arm.E.Rate=0@0.5"], &[]), (3.5, None));
		assert_eq!(end(&["Fx.Arm.E.Enabled=false@0.5"], &[]), (3.5, None));
		assert_eq!(end(&[], &["Fx.Arm.E.Rate=0@0.5+0.5:Linear"]), (4.0, None));
		assert_eq!(end(&[], &["Fx.Arm.E.Enabled=false@0.5+0.5:Linear"]), (4.0, None));
		// another property leaves nothing out
		assert_eq!(end(&["Fx.Arm.E.Enabled=false@0", "Fx.Arm.E.Drag=1@8"], &[]), (8.0, None));
		assert_eq!(end(&[], &[]), (4.0, Some(3.0)));
		assert_eq!(end(&["Fx.Arm.E.Rate=50@2"], &[]), (6.0, Some(5.0)));
		assert_eq!(end(&[], &["Fx.Arm.E.Rate=50@1+1:Linear"]), (6.0, Some(5.0)));
		// a Rate set to what it is doesn't start the climb again
		assert_eq!(end(&["Fx.Arm.E.Rate=20@2"], &[]), (5.0, Some(3.0)));
		// and one switched on later climbs from there
		assert_eq!(end(&["Fx.Arm.E.Enabled=false@0", "Fx.Arm.E.Rate=50@1", "Fx.Arm.E.Enabled=true@2"], &[]), (6.0, Some(5.0)));
	}

	/// A repeating tween waits its delay before every iteration, and the end found counts them all.
	#[test]
	fn a_playback_ends_after_the_delays_of_every_repeat() {
		let mut model = crate::scene::build::ModelBuilder::new("Fx");
		model.part(&crate::scene::build::PartSpec { name: "Arm".into(), ..Default::default() });
		let mut document = model.into_document();
		let tween: Tween = serde_json::from_value(serde_json::json!({"target": "Fx.Arm", "property": "Transparency", "to": 1.0, "delay": 1.0, "duration": 0.5, "repeatCount": 4, "easing": "Linear"})).unwrap();
		let playback = Playback { tweens: vec![tween], ..Default::default() };
		assert_eq!(playback.natural_end_info(&document).seconds, 7.5);
		let mut shown = |time: f32| {
			let resolved = playback.resolve_at(&document, time).unwrap();
			let undo = resolved.apply_state(&mut document).unwrap();
			let transparency = crate::scene::extract::extract(&document).parts.first().map_or(1.0, |part| part.transparency);
			undo.restore(&mut document);
			transparency
		};
		assert!(shown(7.25) < 0.75 && shown(7.6) > 0.99, "the fifth iteration runs from 7 to 7.5 s");
	}

	/// An emitter put into a model that left the world before runs no more, and neither does one whose last key, by time, holds its Rate
	/// at 0, in whatever order the file lists them. Its path is one that `--disable` takes.
	#[test]
	fn emitters_that_stopped_are_not_counted_as_running() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		let mut model = ModelBuilder::new("Fx");
		let store = model.child(model.model, InstanceBuilder::new("Folder").with_name("Store"));
		let arm = model.part(&PartSpec { name: "Arm".into(), ..PartSpec::default() });
		model.child(arm, InstanceBuilder::new("ParticleEmitter").with_name("Exp4 [5]").with_property("Rate", 20.0f32));
		let document = model.into_document();
		let running = |playback: &Playback| playback.natural_end_info(&document).looping_emitters.into_iter().map(|emitter| emitter.path).collect::<Vec<_>>();
		let paths = running(&Playback::default());
		assert_eq!(paths, [r#"Fx.Arm["Exp4 [5]"]"#]);
		assert_eq!(resolve(&document, &paths[0]).unwrap().len(), 1);
		let moved = |texts: &[&str]| Playback { actions: texts.iter().map(|text| spec::parent(text).unwrap()).collect(), ..Default::default() };
		assert!(running(&moved(&["Fx.Store=@0", "Fx.Arm=Fx.Store@1"])).is_empty());
		assert!(running(&moved(&["Fx.Arm=@0"])).is_empty());
		assert_eq!(running(&moved(&["Fx.Store=@0", "Fx.Arm=Fx.Store@1", "Fx.Store=Fx@2"])).len(), 1);
		let keyed = |keys: serde_json::Value| Playback { tweens: vec![serde_json::from_value(serde_json::json!({"target": r#"Fx.Arm["Exp4 [5]"]"#, "property": "Rate", "keys": keys})).unwrap()], ..Default::default() };
		assert!(running(&keyed(serde_json::json!([{"at": 1, "value": 0}, {"at": 0, "value": 50}]))).is_empty());
		assert_eq!(running(&keyed(serde_json::json!([{"at": 1, "value": 50}, {"at": 0, "value": 0}]))).len(), 1);
		assert_eq!(document.path_of(store), "Fx.Store");
	}

	/// A list holding anything but numbers is refused, never read with the numbers after it one place up.
	#[test]
	fn a_list_with_a_gap_is_refused() {
		use rbx_dom_weak::types::{NumberSequence, NumberSequenceKeypoint, Vector3};
		let sequence = Variant::NumberSequence(NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 0.0, 0.0), NumberSequenceKeypoint::new(1.0, 1.0, 0.0)] });
		assert!(variant(&serde_json::json!([[0, 0.25, 0.5], [1, 1, 0]]), Some(&sequence)).is_ok());
		for gap in [serde_json::json!([[0, null, 0.5], [1, 1, 0]]), serde_json::json!([[0, 0.5], [1, "x", 0]]), serde_json::json!([[0, 1], null])] {
			assert!(variant(&gap, Some(&sequence)).is_err(), "{gap}");
		}
		let vector = Variant::Vector3(Vector3::new(0.0, 0.0, 0.0));
		assert!(variant(&serde_json::json!([1, null, 2, 3]), Some(&vector)).is_err());
		assert!(variant(&serde_json::json!([1, 2, 3]), Some(&vector)).is_ok());
	}

	/// `--set` and `--tween` keep a quoted name's edge spaces, and a path from `game`.
	#[test]
	fn a_set_names_an_instance_with_an_edge_space() {
		let target = |text: &str| spec::set(text).unwrap().target;
		assert_eq!(target(r#"Fx["Arm "].Transparency=1"#), r#"Fx["Arm "]"#);
		assert_eq!(target(r#"Fx[""].Transparency=1"#), r#"Fx[""]"#);
		assert_eq!(target("game.Fx.Transparency=1"), "game.Fx");
		assert_eq!(spec::tween(r#"Fx["Arm "].Transparency=1"#).unwrap().target, r#"Fx["Arm "]"#);
		assert!(spec::set("game.Transparency=1").is_err() && spec::set("Transparency=1").is_err());
	}

	/// TweenService on a boolean: true at every step but one that stands at false.
	#[test]
	fn a_boolean_is_true_until_a_tween_stands_at_false() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..PartSpec::default() });
		for (name, on) in [("On", true), ("Off", false)] {
			model.child(arm, rbx_dom_weak::InstanceBuilder::new("PointLight").with_name(name).with_property("Enabled", on));
		}
		let mut document = model.into_document();
		for (text, changes) in [
			("Fx.Arm.On.Enabled=false@0+1:Linear", vec![59]),
			("Fx.Arm.Off.Enabled=true@0+1:Linear", vec![0]),
			("Fx.Arm.On.Enabled=false@0+1:Back:Out", vec![59]),
			("Fx.Arm.Off.Enabled=true@0+0.5:Linear:reverses", vec![0, 59]),
			// a flat end counts from where it rounds to the end
			("Fx.Arm.On.Enabled=false@0+1:Quint:Out", vec![58]),
			// the steps up to the turn add up to a quarter of a second, but to a little more than half of one
			("Fx.Arm.On.Enabled=false@0+0.25:Linear:reverses", vec![14, 15]),
			("Fx.Arm.On.Enabled=false@0+0.5:Linear:reverses", vec![]),
			("Fx.Arm.On.Enabled=false@0+0.5:Quint:Out:reverses", vec![29, 30]),
			// false through the delay before a repeat
			("Fx.Arm.On.Enabled=false@0+0.5:Linear:repeat=1:delay=0.2", vec![41, 54]),
		] {
			let playback = Playback { tweens: vec![spec::tween(text).unwrap()], ..Default::default() };
			let path = &text[..text.find(".Enabled").unwrap()];
			let mut on = path.ends_with(".On");
			let mut found = Vec::new();
			for i in 0..=70 {
				let undo = state_at(&playback, &mut document, i as f32 / 60.0);
				let now = props::bool(document.dom.get_by_ref(resolve(&document, path).unwrap()[0]).unwrap(), "Enabled", true);
				undo.restore(&mut document);
				if now != on {
					found.push(i);
					on = now;
				}
			}
			assert_eq!(found, changes, "{text}");
		}
	}

	/// A part or an attachment moved by sets or tweens of its CFrame or Position leaves its trail and the particles of its
	/// Fire, Smoke, Sparkles and ForceField where it was, as one that a motion takes the same way.
	#[test]
	fn trails_and_legacy_effects_follow_sets_and_tweens_as_a_motion() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let shift = |x: f32, y: f32| Affine3A::from_translation(Vec3::new(x, y, 0.0));
		// (a ForceField is about the Torso of the model it is in)
		let mut model = ModelBuilder::new("Fx");
		let torso = model.part(&PartSpec { name: "Torso".into(), cframe: shift(-6.0, 1.0), ..Default::default() });
		model.child(model.model, InstanceBuilder::new("ForceField").with_name("Shield"));
		let still = model.child(torso, InstanceBuilder::new("Attachment").with_name("Still").with_property("CFrame", cframe(shift(0.0, 2.0))));
		let moved = model.child(torso, InstanceBuilder::new("Attachment").with_name("Moved").with_property("CFrame", cframe(shift(0.0, -1.0))));
		let tip = model.child(moved, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(shift(1.0, 0.0))));
		for (name, end) in [("Ribbon", moved), ("TipRibbon", tip)] {
			model.child(torso, InstanceBuilder::new("Trail").with_name(name).with_property("Attachment0", Variant::Ref(still)).with_property("Attachment1", Variant::Ref(end)).with_property("Lifetime", 0.5f32));
		}
		model.child(torso, InstanceBuilder::new("Fire").with_name("Fire"));
		model.child(moved, InstanceBuilder::new("Smoke").with_name("Smoke"));
		model.child(tip, InstanceBuilder::new("Sparkles").with_name("Sparkles"));
		let mut document = model.into_document();
		type Drawn = (Vec<(f32, Vec3, Vec3)>, Vec<(String, f32, Affine3A)>);
		let read = |scene: &Scene| -> Drawn {
			let points = scene.trails.iter().flat_map(|trail| trail.points.iter().map(|point| (point.time, point.position0, point.position1))).collect();
			let births = scene.particles.iter().flat_map(|emitter| emitter.births.as_ref().unwrap().iter().map(|birth| (emitter.path.clone(), birth.born, birth.cframe))).collect();
			(points, births)
		};
		// the part's own path, and one of an attachment in a part that stands still
		for (target, from, in_world) in [("Fx.Torso", shift(-6.0, 1.0), Affine3A::IDENTITY), ("Fx.Torso.Moved", shift(0.0, -1.0), shift(-6.0, 1.0))] {
			let place = |t: f32| from * shift(11.0 * t, 2.0 * t);
			let steps: Vec<f32> = (0..=20).map(|i| i as f32 / 20.0).collect();
			let turned = |t: f32| place(t) * Affine3A::from_rotation_z(t);
			let tween = |property: &str, value: &dyn Fn(f32) -> serde_json::Value| Playback {
				tweens: vec![Tween { target: target.into(), property: property.into(), keys: steps.iter().map(|&at| TweenKey { at, value: value(at), easing: Some("Linear".into()), ..Default::default() }).collect(), ..Default::default() }],
				..Default::default()
			};
			let motion = |place: &dyn Fn(f32) -> Affine3A| Playback {
				motion: vec![Motion { target: target.into(), keys: steps.iter().map(|&at| MotionKey { at, cframe: transform_cframe(&(in_world * place(at))).to_vec(), easing: Some("Linear".into()), ..Default::default() }).collect(), ..Default::default() }],
				..Default::default()
			};
			let sets = Playback {
				actions: (0..=60).map(|i| i as f32 / 60.0).map(|at| Action { at, target: target.into(), set: [("CFrame".to_string(), cframe_json(turned(at)))].into(), ..Default::default() }).collect(),
				..Default::default()
			};
			let position = |t: f32| serde_json::json!(place(t).translation.to_array());
			for (name, playback, expected) in [
				("Position keys", tween("Position", &position), motion(&place)),
				("CFrame keys", tween("CFrame", &|t| cframe_json(turned(t))), motion(&turned)),
				("sets", sets, motion(&turned)),
			] {
				let mut resolved = playback.resolve_at(&document, 0.2).unwrap();
				for time in [0.2, 0.4, 0.8] {
					assert!(resolved.at(time));
					let found = read(&drawn_scene(&resolved, &mut document));
					let expected = read(&drawn_scene(&expected.resolve_at(&document, time).unwrap(), &mut document));
					assert!(expected.0.len() > 10 && expected.1.len() > 10, "{target}: {} points, {} births", expected.0.len(), expected.1.len());
					assert_eq!((found.0.len(), found.1.len()), (expected.0.len(), expected.1.len()), "{target}, {name}, {time} s");
					for (a, b) in found.0.iter().zip(&expected.0) {
						assert!((a.0 - b.0).abs() < 1e-5 && a.1.distance(b.1) < 2e-3 && a.2.distance(b.2) < 2e-3, "{target}, {name}, {time} s: a trail's point {a:?}, not {b:?}");
					}
					for (a, b) in found.1.iter().zip(&expected.1) {
						assert!(a.0 == b.0 && (a.1 - b.1).abs() < 1e-5 && a.2.abs_diff_eq(b.2, 2e-3), "{target}, {name}, {time} s: born at {a:?}, not {b:?}");
					}
					// a clip's moments, one after the other, are what each is alone
					let alone = read(&drawn_scene(&playback.resolve_at(&document, time).unwrap(), &mut document));
					assert!(found == alone, "{target}, {name}, {time} s: alone and after another moment");
				}
			}
		}
	}

	/// A trail's points kept for a later resolution are worked out again where a tween that came since moves its part at a
	/// frame they already cover.
	#[test]
	fn a_tween_that_comes_late_moves_a_kept_trails_points() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
		let mut end = |name: &str, y: f32| model.child(arm, InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", cframe(Affine3A::from_translation(Vec3::Y * y))));
		let (top, bottom) = (end("Top", 1.0), end("Bottom", -1.0));
		model.child(arm, InstanceBuilder::new("Trail").with_name("Ribbon").with_property("Attachment0", Variant::Ref(top)).with_property("Attachment1", Variant::Ref(bottom)));
		let mut document = model.into_document();
		let points = |scene: &Scene| scene.trails[0].points.iter().map(|point| (point.time, point.position0, point.position1)).collect::<Vec<_>>();
		let slide = |at: f32, x: f32| Tween { target: "Fx.Arm".into(), property: "Position".into(), at, duration: 0.25, easing: Some("Linear".into()), to: Some(serde_json::json!([x, 0, 0])), ..Default::default() };
		let mut playback = Playback { frames: Some((0..=20).map(|i| i as f32 / 64.0).collect()), tweens: vec![slide(0.0, 16.0)], ..Default::default() };
		let kept = playback.resolve_at(&document, 0.3125).unwrap();
		let before = points(&drawn_scene(&kept, &mut document));
		let scans = kept.into_scans(0);
		playback.tweens.push(slide(0.25, 80.0));
		playback.frames.as_mut().unwrap().push(21.0 / 64.0);
		let mut later = playback.resolve_at(&document, 21.0 / 64.0).unwrap();
		later.resume(scans, &document, &playback);
		let found = points(&drawn_scene(&later, &mut document));
		let expected = points(&drawn_scene(&playback.resolve_at(&document, 21.0 / 64.0).unwrap(), &mut document));
		assert!(before.last().unwrap().1.x < 17.0 && expected.iter().any(|point| point.0 <= 0.3125 && point.1.x > 20.0), "{before:?} {expected:?}");
		assert_eq!(found, expected);
	}

	/// A motion of a Model carries the particles of a Fire in an attachment right under it as it carries a ParticleEmitter's
	/// there: each stays where the attachment was when it came.
	#[test]
	fn a_fire_in_an_attachment_under_a_moved_model_leaves_its_particles_behind() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let shift = |x: f32| Affine3A::from_translation(Vec3::X * x);
		for primary in [false, true] {
			let mut model = ModelBuilder::new("Fx");
			let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
			if primary {
				model.set(model.model, "PrimaryPart", Variant::Ref(arm));
			}
			let tip = model.child(model.model, InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", cframe(shift(1.0))));
			model.child(tip, InstanceBuilder::new("Fire").with_name("Fire"));
			model.child(tip, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 60.0f32));
			let mut document = model.into_document();
			let playback = Playback {
				motion: vec![Motion {
					target: "Fx".into(),
					keys: [0.0, 1.0].map(|at| MotionKey { at, cframe: transform_cframe(&shift(20.0 * at)).to_vec(), easing: Some("Linear".into()), ..Default::default() }).into(),
					..Default::default()
				}],
				..Default::default()
			};
			let scene = drawn_scene(&playback.resolve_at(&document, 0.75).unwrap(), &mut document);
			for name in ["Fire", "Dust"] {
				let births: Vec<_> = scene.particles.iter().filter(|emitter| emitter.path.contains(name)).flat_map(|emitter| emitter.births.as_ref().unwrap().iter()).collect();
				assert!(births.len() > 10, "{name}: {}", births.len());
				for birth in births {
					assert!((birth.cframe.translation.x - 1.0 - 20.0 * birth.at).abs() < 0.02, "{name}, PrimaryPart {primary}: born at {} at x {}", birth.at, birth.cframe.translation.x);
				}
			}
		}
	}

	/// Trail.Attachment0 and Attachment1 (create.roblox.com/docs/reference/engine/classes/Trail):
	/// changing either removes the segments already drawn, even if the next view sees the original pair.
	#[test]
	fn interrupted_trail_forgets_segments_when_an_attachment_changes_back() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
		let mut end = |name: &str, y: f32| model.child(arm, InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", cframe(Affine3A::from_translation(Vec3::Y * y))));
		let (a, b) = (end("A", 1.0), end("B", -1.0));
		end("Other", 2.0);
		model.child(arm, InstanceBuilder::new("Trail").with_name("Ribbon").with_property("Attachment0", Variant::Ref(a)).with_property("Attachment1", Variant::Ref(b)).with_property("Enabled", true).with_property("Lifetime", 2.0f32));
		let mut document = model.into_document();
		for (property, original) in [("Attachment0", "Fx.Arm.A"), ("Attachment1", "Fx.Arm.B")] {
			let set = |at, target: &str| Action { at, target: "Fx.Arm.Ribbon".into(), set: [(property.to_string(), serde_json::json!(target))].into(), ..Default::default() };
			let actions = vec![set(0.4, "Fx.Arm.Other"), set(0.6, original), set(0.9, original)];
			let keys = vec![MotionKey { at: 0.0, cframe: vec![0.0; 3], ..Default::default() }, MotionKey { at: 1.0, cframe: vec![20.0, 0.0, 0.0], easing: Some("Linear".into()), ..Default::default() }];
			let playback = Playback { actions, motion: vec![Motion { target: "Fx.Arm".into(), keys, ..Default::default() }], ..Default::default() };
			let mut resolved = playback.resolve_at(&document, 0.25).unwrap();
			for time in [0.25, 1.0] {
				assert!(resolved.at(time));
				let scene = drawn_scene(&resolved, &mut document);
				let points = &scene.trails[0].points;
				assert!(points.len() > 1);
				if time < 0.4 {
					assert!(points[0].time < 0.1);
				} else {
					// The repeated assignment at 0.9 leaves the strip from 0.6 intact.
					assert!((points[0].time - 0.6).abs() < 1e-5, "{property}: {:?}", points[0]);
				}
			}
		}
	}

	/// A clip that goes back to before a Trail's attachments changed, for good or for a while, draws it there as a frame drawn alone does,
	/// and so it does on the way forward again.
	#[test]
	fn a_trail_goes_back_to_before_its_attachments_changed() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		for min_length in [0.0f32, 0.7] {
			let mut model = ModelBuilder::new("Fx");
			let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
			let mut end = |name: &str, y: f32| model.child(arm, InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", cframe(Affine3A::from_translation(Vec3::Y * y))));
			let (a, b) = (end("A", 1.0), end("B", -1.0));
			end("Other", 2.0);
			model.child(arm, InstanceBuilder::new("Trail").with_name("Ribbon").with_property("Attachment0", Variant::Ref(a)).with_property("Attachment1", Variant::Ref(b)).with_property("Enabled", true).with_property("Lifetime", 2.0f32).with_property("MinLength", min_length));
			let mut document = model.into_document();
			for (property, original) in [("Attachment0", "Fx.Arm.A"), ("Attachment1", "Fx.Arm.B")] {
				let set = |at, target: &str| Action { at, target: "Fx.Arm.Ribbon".into(), set: [(property.to_string(), serde_json::json!(target))].into(), ..Default::default() };
				for actions in [vec![set(0.5, "Fx.Arm.Other")], vec![set(0.4, "Fx.Arm.Other"), set(0.6, original)]] {
					let keys = vec![MotionKey { at: 0.0, cframe: vec![0.0; 3], ..Default::default() }, MotionKey { at: 1.0, cframe: vec![20.0, 0.0, 0.0], easing: Some("Linear".into()), ..Default::default() }];
					let playback = Playback { actions, motion: vec![Motion { target: "Fx.Arm".into(), keys, ..Default::default() }], ..Default::default() };
					let mut resolved = playback.resolve_at(&document, 0.8).unwrap();
					for time in [0.8, 0.3, 0.35, 0.45, 0.8, 0.45, 0.3, 0.7, 0.9] {
						assert!(resolved.at(time));
						let moved = drawn_scene(&resolved, &mut document).trails;
						let alone = drawn_scene(&playback.resolve_at(&document, time).unwrap(), &mut document).trails;
						assert!(alone[0].points.len() > 1, "{property}, {time}");
						assert_eq!((&moved[0].points, moved[0].dropped_length), (&alone[0].points, alone[0].dropped_length), "MinLength {min_length}, {property}, {} changes, {time}", playback.actions.len());
					}
				}
			}
		}
	}

	#[test]
	fn a_live_trail_switches_tracked_anchors_on_a_reference_change() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;

		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
		let mut end = |name: &str, y: f32| model.child(arm, InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", cframe(Affine3A::from_translation(Vec3::Y * y))));
		let (a, b) = (end("A", 1.0), end("B", -1.0));
		end("Other", 2.0);
		model.child(arm, InstanceBuilder::new("Trail").with_name("Ribbon").with_property("Attachment0", Variant::Ref(a)).with_property("Attachment1", Variant::Ref(b)).with_property("Enabled", true));
		let mut document = model.into_document();
		let keys = vec![MotionKey { at: 0.0, cframe: vec![0.0; 3], ..Default::default() }];
		let mut playback = Playback { frames: Some(vec![0.0]), motion: vec![Motion { target: "Fx.Arm".into(), keys, ..Default::default() }], ..Default::default() };
		let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.0, true, true).unwrap();
		let mut scene = crate::scene::extract::extract(&document);
		live.resolved().apply_history(&document, &mut scene);
		assert_eq!(scene.trails[0].points[0].position0.y, 1.0);

		playback.frames.as_mut().unwrap().push(0.1);
		playback.actions.push(Action { at: 0.1, target: "Fx.Arm.Ribbon".into(), set: [("Attachment0".into(), serde_json::json!("Fx.Arm.Other"))].into(), ..Default::default() });
		overlay.switch_to_file(&mut document);
		let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
		assert_eq!(grown.anew, None);
		overlay.switch_to_applied(&mut document);
		live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
		let mut scene = crate::scene::extract::extract(&document);
		live.resolved().apply_history(&document, &mut scene);
		assert_eq!(scene.trails[0].points[0].position0.y, 2.0);
	}

	/// With MinLength over 0 a trail's newest point follows its attachments, keeping the time it was made, until
	/// it is MinLength (over the effects' level of detail at its distance from the camera) from the point
	/// before; the next frame makes a new one, checked at once (trail-minlength, trail-lod, and
	/// `fixtures/draw-order.luau` "minlength" in a Roblox client).
	#[test]
	fn trail_points_follow_the_attachments_until_min_length_from_the_last() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Matrix3, Vector3};
		// a trail sliding a stud a frame along X, drawn at 0.5 s; each point's place less where the
		// attachments were at its time, in frames, and the steps between points (first and head left out)
		let read = |min_length: f32, eye: Option<[f32; 3]>| -> (Vec<f32>, Vec<f32>, TrailPoint) {
			let mut model = ModelBuilder::new("Fx");
			let arm = model.part(&PartSpec { name: "Arm".into(), ..PartSpec::default() });
			let a0 = model.child(arm, InstanceBuilder::new("Attachment").with_name("A0").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.5, 0.0), Matrix3::identity())));
			let a1 = model.child(arm, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", CFrame::new(Vector3::new(0.0, -0.5, 0.0), Matrix3::identity())));
			model.child(arm, InstanceBuilder::new("Trail").with_name("Ribbon").with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1)).with_property("Enabled", true).with_property("Lifetime", 5.0f32).with_property("MinLength", min_length));
			let mut document = model.into_document();
			let motion = vec![Motion {
				target: "Fx.Arm".into(),
				keys: vec![MotionKey { at: 0.0, cframe: vec![0.0, 0.0, 0.0], ..Default::default() }, MotionKey { at: 1.0, cframe: vec![60.0, 0.0, 0.0], easing: Some("Linear".into()), ..Default::default() }],
				..Default::default()
			}];
			let playback = Playback { time: 0.5, motion, trail_eye: eye, ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let scene = drawn_scene(&resolved, &mut document);
			let points = &scene.trails[0].points;
			let inner = &points[1..points.len() - 1];
			let lags = inner.iter().map(|point| point.position0.x - point.time * 60.0).collect();
			let steps = inner.windows(2).map(|pair| pair[1].position0.x - pair[0].position0.x).collect();
			(lags, steps, points[points.len() - 1])
		};
		let near = |values: &[f32], expected: f32| values.iter().all(|value| (value - expected).abs() < 1e-3);
		// none, or under a frame's motion: a point each frame, as old as its place
		for min_length in [0.0, 0.5] {
			let (lags, steps, _) = read(min_length, None);
			assert!(near(&lags, 0.0) && near(&steps, 1.0), "MinLength {min_length}: lags {lags:?}, steps {steps:?}");
		}
		// two frames' motion (a hair under): a point every two frames, a frame older than its place; four: three older
		let (lags, steps, _) = read(1.99, None);
		assert!(near(&lags, 1.0) && near(&steps, 2.0), "MinLength 2: lags {lags:?}, steps {steps:?}");
		let (lags, steps, head) = read(3.99, None);
		assert!(near(&lags, 3.0) && near(&steps, 4.0), "MinLength 4: lags {lags:?}, steps {steps:?}");
		// 560 studs from the camera (level of detail 0.55) MinLength 1.99 spaces them as 3.62: every four frames
		let (lags, steps, _) = read(1.99, Some([0.0, 0.0, -560.0]));
		assert!(near(&lags, 3.0) && near(&steps, 4.0), "MinLength 2 at 560 studs: lags {lags:?}, steps {steps:?}");
		// the head is where the attachments are, as old as the frame after the last point was left (28 studs
		// at 28 frames, the head 30 studs at 29 frames)
		assert!((head.position0.x - 30.0).abs() < 1e-3 && (head.time * 60.0 - 29.0).abs() < 1e-3, "head {head:?}");
	}

	#[test]
	fn a_trail_disabled_and_parked_on_the_next_frame_does_not_streak_to_park() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Matrix3, Vector3};
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..PartSpec::default() });
		let a0 = model.child(arm, InstanceBuilder::new("Attachment").with_name("A0").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.5, 0.0), Matrix3::identity())));
		let a1 = model.child(arm, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", CFrame::new(Vector3::new(0.0, -0.5, 0.0), Matrix3::identity())));
		model.child(arm, InstanceBuilder::new("Trail").with_name("Ribbon").with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1)).with_property("Enabled", true).with_property("Lifetime", 0.5f32));
		let mut document = model.into_document();
		let frames = vec![0.0, 1.0 / 60.0, 2.0 / 60.0, 3.0 / 60.0];
		let motion = vec![Motion {
			target: "Fx.Arm".into(),
			keys: vec![
				MotionKey { at: 0.0, cframe: vec![0.0, 20.0, 0.0], ..Default::default() },
				MotionKey { at: 1.0 / 60.0, cframe: vec![2.0, 20.0, 0.0], ..Default::default() },
				MotionKey { at: 2.0 / 60.0, cframe: vec![4.0, 20.0, 0.0], ..Default::default() },
				MotionKey { at: 3.0 / 60.0, cframe: vec![0.0, -100000.0, 0.0], ..Default::default() },
			],
			..Default::default()
		}];
		let actions = vec![
			Action { at: 3.0 / 60.0, target: "Fx.Arm.Ribbon".into(), enabled: Some(false), ..Default::default() },
			Action { at: 3.0 / 60.0, target: "Fx.Arm.Ribbon".into(), clear: true, ..Default::default() },
		];
		// Between frame 2 (2/60) and the disable+park frame 3 (3/60), the trail head must stay near Y = 20
		// rather than interpolating partway down toward Y = -100000.
		let playback = Playback { time: 2.5 / 60.0, frames: Some(frames), actions, motion, ..Default::default() };
		let resolved = playback.resolve(&document).unwrap();
		let scene = drawn_scene(&resolved, &mut document);
		assert_eq!(scene.trails.len(), 1);
		assert!(!scene.trails[0].points.is_empty());
		for point in &scene.trails[0].points {
			assert!(point.position0.y > 15.0 && point.position1.y > 15.0, "trail stretched toward park: {point:?}");
		}
	}

	#[test]
	fn births_on_grid_frame_within_tolerance_are_not_dropped() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Part".into(), ..PartSpec::default() });
		model.child(
			part,
			InstanceBuilder::new("ParticleEmitter")
				.with_name("Stream")
				.with_property("Enabled", true)
				.with_property("Rate", 60.0f32)
				.with_property("Lifetime", NumberRange::new(0.1, 0.1)),
		);
		model.child(
			part,
			InstanceBuilder::new("ParticleEmitter")
				.with_name("Burst")
				.with_property("Enabled", false)
				.with_property("Rate", 0.0f32)
				.with_property("Lifetime", NumberRange::new(0.1, 0.1)),
		);
		let mut document = model.into_document();
		// A 4-decimal rounded clip start (e.g. 5.5833 for 335/60) lands 33 us before the 60 Hz frame,
		// inside self.frames' 1e-4 tolerance; bursts within 1e-6 likewise admit float-rounded times.
		// Neither may be silently dropped by age >= 0.0 after being admitted.
		let tick = 423.0_f32 / 60.0; // 7.05
		let playback = Playback {
			time: tick - 3.3e-5,
			actions: vec![Action { at: tick - 3.25e-5, target: "Fx.Part.Burst".into(), emit: Some(Emit::Count(2)), ..Default::default() }],
			..Default::default()
		};
		let resolved = playback.resolve(&document).unwrap();
		let scene = drawn_scene(&resolved, &mut document);
		let stream = scene.particles.iter().find(|emitter| emitter.path.ends_with(".Stream")).unwrap();
		let stream_births = stream.births.as_ref().unwrap();
		assert!(stream_births.iter().any(|birth| stream.age(birth) == 0.0), "Rate birth on admitted frame was dropped: {stream_births:?}");

		let burst_playback = Playback {
			time: 0.5 - 5e-7,
			actions: vec![Action { at: 0.5, target: "Fx.Part.Burst".into(), emit: Some(Emit::Count(3)), ..Default::default() }],
			..Default::default()
		};
		let resolved = burst_playback.resolve(&document).unwrap();
		let scene = drawn_scene(&resolved, &mut document);
		let burst = scene.particles.iter().find(|emitter| emitter.path.ends_with(".Burst")).unwrap();
		let burst_births = burst.births.as_ref().unwrap();
		assert_eq!(burst_births.len(), 3, "Burst within 1e-6 tolerance was dropped: {burst_births:?}");
		assert!(burst_births.iter().all(|birth| burst.age(birth) == 0.0));
	}

	/// A recording's frames list keeps each frame's time at 5 decimals: frame k of 60 a second at k/60 rounded, 3.3 us
	/// after k/60 where that rounds up (k = 1, 4, 7...). A clip draws its moments at the start and every 1/60 s on
	/// (`r-object video`), so its moment k/60 stands for recorded frame k: an emit and a property set in that frame
	/// show there, as without the frames list, not a frame late beside the next frame's. From the start and from a
	/// start mid-recording, resolved at each moment and moved there from the moment before (a clip's kept resolution).
	#[test]
	fn events_on_recorded_frames_show_on_their_own_clip_frame() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let names = ["A", "B", "C", "D"];
		let mut model = ModelBuilder::new("Fx");
		for name in names {
			let part = model.part(&PartSpec { name: name.into(), ..PartSpec::default() });
			model.child(part, InstanceBuilder::new("ParticleEmitter").with_name("Burst").with_property("Enabled", false).with_property("Rate", 0.0f32).with_property("Lifetime", NumberRange::new(5.0, 5.0)));
		}
		let mut document = model.into_document();
		// a frame's time as a recording writes it
		let recorded = |frame: u32| ((f64::from(frame) / 60.0 * 1e5).round() / 1e5) as f32;
		// whether each part's burst has emitted and its Transparency is set at the moment `resolved` stands at
		let shown = |resolved: &Resolved<'_>, document: &mut Document| -> Vec<(bool, bool)> {
			let undo = resolved.apply_state(document).unwrap();
			let mut scene = crate::scene::extract::extract(document);
			resolved.apply_history(document, &mut scene);
			let out = names
				.iter()
				.map(|name| {
					let burst = scene.particles.iter().find(|emitter| emitter.path.ends_with(&format!(".{name}.Burst"))).unwrap();
					(burst.births.as_ref().is_some_and(|births| !births.is_empty()), number(document, &format!("Fx.{name}"), "Transparency") == 0.5)
				})
				.collect();
			undo.restore(document);
			out
		};
		let (speed, fps) = (1.0f32, 60.0f32);
		// (the clip's start, and the frame of each part's events: rounded up, down, exact; two of them in frames one after
		// the other)
		for (start, frames) in [(0.0f32, [31u32, 32, 30, 34]), (7.2, [460, 463, 466, 461])] {
			let first = (start * 60.0).round() as u32;
			let mut actions = Vec::new();
			for (name, &frame) in names.iter().zip(&frames) {
				actions.push(Action { at: recorded(frame), target: format!("Fx.{name}.Burst"), emit: Some(Emit::Count(1)), ..Default::default() });
				actions.push(Action { at: recorded(frame), target: format!("Fx.{name}"), set: [("Transparency".into(), serde_json::json!(0.5))].into(), ..Default::default() });
			}
			let with = Playback { frames: Some((0..=first + 60).map(recorded).collect()), actions, ..Default::default() };
			let without = Playback { frames: None, ..with.clone() };
			let mut wrong = Vec::new();
			for (label, playback) in [("frames", &with), ("no frames", &without)] {
				let mut kept: Option<Resolved<'_>> = None;
				for index in 0..40u32 {
					// a clip's moment, as `r-object video` works it out
					let time = start + index as f32 * speed / fps;
					let want: Vec<(bool, bool)> = frames.iter().map(|&frame| (first + index >= frame, first + index >= frame)).collect();
					let fresh = shown(&playback.resolve_at(&document, time).unwrap(), &mut document);
					if fresh != want {
						wrong.push(format!("{label}, moment {time} (frame {}): {fresh:?}, not {want:?}", first + index));
					}
					match kept.as_mut() {
						Some(resolved) => assert!(resolved.at(time), "{label}: moves to {time}"),
						None => kept = Some(playback.resolve_at(&document, time).unwrap()),
					}
					if playback.frames.is_some() {
						// (what the world's GUI is read at)
						assert_eq!(kept.as_ref().unwrap().frame_time(), recorded(first + index), "the frame of moment {time}");
					}
					let moved = shown(kept.as_ref().unwrap(), &mut document);
					if moved != want {
						wrong.push(format!("{label}, moved to moment {time} (frame {}): {moved:?}, not {want:?}", first + index));
					}
				}
			}
			assert!(wrong.is_empty(), "from {start} s, (emitted, set) of parts {names:?} with events in frames {frames:?}:\n{}", wrong.join("\n"));
		}
	}

	/// An emitter at Rate 60 stopped in frame 40, two frames later: what client 0.751 showed of forty of them, each stopped alike.
	#[test]
	fn a_clear_takes_the_last_rate_particle_of_an_emitter_switched_off() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let left = |stop: Vec<Action>| {
			let mut model = ModelBuilder::new("Fx");
			let part = model.part(&PartSpec { name: "Part".into(), ..PartSpec::default() });
			model.child(part, InstanceBuilder::new("ParticleEmitter").with_name("Spark").with_property("Enabled", false).with_property("Rate", 60f32).with_property("Lifetime", NumberRange::new(5.0, 5.0)));
			let mut document = model.into_document();
			let at = |frame: f32| frame / 60.0;
			let mut actions = vec![Action { at: at(6.0), target: "Fx.Part.Spark".into(), enabled: Some(true), ..Default::default() }];
			actions.extend(stop.into_iter().map(|action| Action { at: at(40.0), target: "Fx.Part.Spark".into(), ..action }));
			let playback = Playback { time: at(42.0), actions, ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let undo = resolved.apply_state(&mut document).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			resolved.apply_history(&document, &mut scene);
			undo.restore(&mut document);
			scene.particles.iter().filter_map(|emitter| emitter.births.as_ref()).map(|births| births.iter().count()).sum::<usize>()
		};
		let (off, clear) = (|| Action { enabled: Some(false), ..Default::default() }, || Action { clear: true, ..Default::default() });
		assert_eq!(left(vec![off(), clear()]), 0, "off, then cleared");
		assert_eq!(left(vec![clear(), off()]), 0, "cleared, then off");
		assert_eq!(left(vec![clear()]), 3, "cleared alone: its own frame's and two more");
		assert_eq!(left(vec![off()]), 33, "off alone: the frame it is switched off in still emits");
	}

	/// Rate emitters switched on at once, on the frames a Roblox client drew (recording live-1 of 2026-12-24, shot
	/// rate-24-1: studio-automation, Studio 0.751 at its normal pace): in which frame each particle came. The particles
	/// rise at one speed, so a picture gives every one's age, and the ages of all give the frames' times. Rate 12's
	/// fifth came in the last frame there, 0.9 of a frame before it was due; r-object's comes in the next. On an even grid
	/// the same particles come whether the emitters are switched on at 0.2 s or a minute and a half in, where f32
	/// frame times are microseconds off their grid.
	#[test]
	fn rate_emitters_emit_once_their_count_passes_a_whole_particle() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		// the frames' times since the emitters were switched on, in 60ths of a second
		const FRAMES: [f32; 25] =
			[0.0, 0.88, 1.14, 2.06, 3.08, 4.12, 5.11, 6.1, 7.04, 8.03, 9.04, 10.1, 11.05, 12.08, 13.13, 14.07, 15.06, 16.13, 17.09, 18.05, 19.07, 21.19, 22.13, 23.09, 24.07];
		// (Rate, the frames of FRAMES its particles came in)
		let client: Vec<(f32, Vec<usize>)> = vec![
			(1.0, vec![]),
			(2.0, vec![]),
			(3.0, vec![21]),
			(4.0, vec![16]),
			(5.0, vec![13, 24]),
			(6.0, vec![11, 21]),
			(7.0, vec![10, 19]),
			(10.0, vec![7, 13, 19, 24]),
			(12.0, vec![6, 11, 16, 21]),
			(13.0, vec![6, 11, 15, 20, 23]),
			(15.0, vec![5, 9, 13, 17, 21, 24]),
			(16.0, vec![5, 9, 13, 16, 20, 23]),
			(20.0, vec![4, 7, 10, 13, 16, 19, 22, 24]),
			(30.0, vec![3, 5, 7, 9, 11, 13, 15, 17, 19, 21, 22, 24]),
			(60.0, (2..=24).collect()),
		];
		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Part".into(), ..PartSpec::default() });
		for (rate, _) in &client {
			model.child(
				part,
				InstanceBuilder::new("ParticleEmitter")
					.with_name(format!("R{rate}"))
					.with_property("Enabled", false)
					.with_property("Rate", *rate)
					.with_property("Lifetime", NumberRange::new(5.0, 5.0)),
			);
		}
		let mut document = model.into_document();
		// the ages of what each emitter drew at the last of `frames`, switched on at the one numbered `on`
		let mut ages = |frames: Option<Vec<f32>>, on: f32, last: f32| -> Vec<Vec<f32>> {
			let actions = client.iter().map(|(rate, _)| Action { at: on, target: format!("Fx.Part.R{rate}"), enabled: Some(true), ..Default::default() }).collect();
			let playback = Playback { time: last, actions, frames, ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let scene = drawn_scene(&resolved, &mut document);
			let of = |rate: f32| {
				let emitter = scene.particles.iter().find(|emitter| emitter.path.ends_with(&format!(".R{rate}"))).unwrap();
				let mut ages: Vec<f32> = emitter.births.as_ref().unwrap().iter().map(|birth| emitter.age(birth) * 60.0).collect();
				ages.sort_by(|a, b| b.total_cmp(a));
				// (two in one frame lie on each other in a picture)
				ages.dedup_by(|a, b| (*a - *b).abs() < 0.01);
				ages
			};
			client.iter().map(|&(rate, _)| of(rate)).collect()
		};
		let before = 12usize;
		let frames: Vec<f32> = (0..before).map(|index| index as f32).chain(FRAMES.iter().map(|time| before as f32 + time)).map(|time| time / 60.0).collect();
		let last = *frames.last().unwrap();
		for ((rate, came), drawn) in client.iter().zip(ages(Some(frames), before as f32 / 60.0, last)) {
			let want: Vec<f32> = came.iter().map(|&frame| FRAMES[24] - FRAMES[frame]).collect();
			assert!(drawn.len() == want.len() && drawn.iter().zip(&want).all(|(drawn, want)| (drawn - want).abs() < 0.02), "Rate {rate}: {drawn:?}, not {want:?}");
		}
		let even = |ages: Vec<Vec<f32>>| -> Vec<Vec<u32>> { ages.into_iter().map(|ages| ages.into_iter().map(|age| age.round() as u32).collect()).collect() };
		let grid = |on: u32| (None, on as f32 / 60.0, (on + 24) as f32 / 60.0);
		let (early, late) = (grid(12), grid(5700));
		assert_eq!(even(ages(early.0, early.1, early.2)), even(ages(late.0, late.1, late.2)), "switched on early and late");
	}

	/// Each emitter's births after `actions` on one with this Rate, switched on in frame 0: (frame, stream), at the frames
	/// drawn, each worked out alone and again by one resolution that goes from frame to frame, as a clip does.
	fn births_with_rate(rate: f32, actions: Vec<Action>, tweens: Vec<Tween>, drawn: std::ops::Range<u32>) -> Vec<Vec<(u32, u64)>> {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Part".into(), ..PartSpec::default() });
		model.child(part, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", rate).with_property("Lifetime", NumberRange::new(5.0, 5.0)));
		let mut document = model.into_document();
		let playback = Playback { actions, tweens, ..Default::default() };
		let births = |resolved: &Resolved<'_>, document: &mut Document| drawn_scene(resolved, document).particles[0].births.as_deref().cloned().unwrap_or_default();
		let mut clip: Option<Resolved<'_>> = None;
		drawn
			.map(|frame| {
				let time = frame as f32 / 60.0;
				let alone = births(&playback.resolve_at(&document, time).unwrap(), &mut document);
				match clip.as_mut() {
					Some(resolved) => assert!(resolved.at(time)),
					None => clip = Some(playback.resolve_at(&document, time).unwrap()),
				}
				assert_eq!(births(clip.as_ref().unwrap(), &mut document), alone, "frame {frame}: in a clip and alone");
				alone.iter().map(|birth| ((birth.at * 60.0).round() as u32, birth.stream)).collect()
			})
			.collect()
	}

	/// Studio 0.751.0.7511605 (flight rows 1 and 2, quality level 21, two takes): a changed Rate counts from the step after
	/// its frame on, as Enabled does. The particles out stay, with their random numbers, and so does the part of a particle
	/// built up, through a Rate of 0, a Clear and an Emit.
	#[test]
	fn a_changed_rate_counts_from_its_frame_on() {
		let act = |frame: u32| Action { at: frame as f32 / 60.0, target: "Fx.Part.Dust".into(), ..Default::default() };
		let rate = |frame: u32, rate: f32| Action { set: [("Rate".into(), serde_json::json!(rate))].into(), ..act(frame) };
		let enabled = |frame: u32, on: bool| Action { enabled: Some(on), ..act(frame) };
		let run = |first: f32, actions: Vec<Action>| births_with_rate(first, actions, vec![], 25..60);
		let last = |first: f32, actions: Vec<Action>| run(first, actions).pop().unwrap().into_iter().map(|(frame, _)| frame).collect::<Vec<_>>();

		// to 0 as switched off, from 0 as switched on; the births before keep their streams
		assert_eq!(run(60.0, vec![rate(30, 0.0)]), run(60.0, vec![enabled(30, false)]));
		assert_eq!(last(60.0, vec![rate(30, 0.0)]), (2..=30).collect::<Vec<_>>());
		assert_eq!(run(0.0, vec![rate(30, 60.0)]), run(60.0, vec![enabled(0, false), enabled(30, true)]));
		assert_eq!(last(0.0, vec![rate(30, 60.0)]), (32..=59).collect::<Vec<_>>());
		let (kept, raised) = (run(30.0, vec![]).pop().unwrap(), run(30.0, vec![rate(30, 60.0)]).pop().unwrap());
		assert_eq!(kept[..14], raised[..14]);

		// Rate 30 emits in every odd frame from the third and has half a particle built up after each: 60 gives the next one
		// in the first step it counts in, also when Rate was 0 for a while
		let odd = |to: u32| (3..=to).step_by(2);
		assert_eq!(last(30.0, vec![rate(31, 60.0)]), odd(31).chain(32..=59).collect::<Vec<_>>());
		assert_eq!(last(30.0, vec![rate(31, 0.0), rate(40, 60.0)]), odd(31).chain(41..=59).collect::<Vec<_>>());
		// switched on again, an emitter starts from nothing
		assert_eq!(last(30.0, vec![rate(31, 0.0), enabled(35, false), enabled(36, true), rate(40, 60.0)]), odd(31).chain(42..=59).collect::<Vec<_>>());

		// a Clear in the frame of the change leaves that frame's, one later takes what was out; an Emit adds its own
		let clear = |frame: u32| Action { clear: true, ..act(frame) };
		assert_eq!(last(60.0, vec![rate(30, 0.0), clear(30)]), [30]);
		assert_eq!(last(30.0, vec![rate(31, 60.0), clear(40)]), (40..=59).collect::<Vec<_>>());
		assert_eq!(last(30.0, vec![rate(31, 60.0), Action { emit: Some(Emit::Count(1)), ..act(31) }]), [31].into_iter().chain(odd(31)).chain(32..=59).collect::<Vec<_>>());
		// at half the time each step counts half, from the same one on
		assert_eq!(last(60.0, vec![Action { time_scale: Some(0.5), ..rate(30, 27.0) }]), (2..=30).chain([31, 35, 39, 44, 48, 53, 57]).collect::<Vec<_>>());
		// (no more than Studio's most)
		assert_eq!(run(60.0, vec![rate(30, 1000.0)]), run(60.0, vec![rate(30, 400.0)]));
		// a file's Rate that is no finite number is drawn as this one until the change as well
		for (file, drawn) in [(f32::INFINITY, 400.0), (f32::NEG_INFINITY, 0.0), (f32::NAN, 400.0)] {
			assert_eq!(run(file, vec![]), run(drawn, vec![]), "{file}");
			assert_eq!(run(file, vec![rate(30, 60.0)]), run(drawn, vec![rate(30, 60.0)]), "{file}, then 60");
		}
	}

	/// A tweened Rate counts each step with what it was in the frame before.
	#[test]
	fn a_tweened_rate_counts_each_step_with_its_own() {
		let tween = Tween { target: "Fx.Part.Dust".into(), property: "Rate".into(), keys: [(0.0, 7.3), (0.5, 97.9)].map(|(at, value)| TweenKey { at, value: serde_json::json!(value), easing: None, direction: None }).into(), ..Default::default() };
		let drawn = births_with_rate(7.3, vec![], vec![tween], 0..60);
		let (mut built, mut want) = (0.0f64, Vec::new());
		for frame in 1..60u32 {
			built += (7.3 + 90.6 * (f64::from(frame - 1) / 30.0).min(1.0)) / 60.0;
			while built > 1.0 + 1e-6 {
				built -= 1.0;
				want.push((frame, want.len() as u64 + 1));
			}
			assert_eq!(drawn[frame as usize], want, "frame {frame}");
		}
		assert!(want.len() > 50);
	}

	/// A model of one Part "Arm" (of no size, so that all start at its middle) with an emitter "Jet" of these properties, which sends
	/// its particles up at 8 studs a second.
	fn jet(properties: &[(&str, rbx_dom_weak::types::Variant)]) -> Document {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{NumberRange, Vector2};
		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), size: Vec3::ZERO, ..PartSpec::default() });
		let jet = InstanceBuilder::new("ParticleEmitter").with_name("Jet").with_property("Rate", 0.0f32).with_property("Lifetime", NumberRange::new(5.0, 5.0));
		let jet = jet.with_property("Speed", NumberRange::new(8.0, 8.0)).with_property("SpreadAngle", Vector2::new(0.0, 0.0));
		model.child(arm, jet.with_properties(properties.iter().cloned()));
		model.into_document()
	}

	/// Where each of "Jet"'s particles is and how fast it goes at the frames drawn, each frame worked out alone, by one
	/// resolution that goes from frame to frame as a clip does, and with a live view's cache.
	fn flown(document: &mut Document, playback: &Playback, drawn: std::ops::RangeInclusive<u32>) -> Vec<Vec<(Vec3, Vec3)>> {
		use crate::render::particles::{CachedEmitterSlot, simulate};
		let (mut clip, mut cached): (Option<Resolved<'_>>, Option<CachedEmitterSlot>) = (None, None);
		drawn
			.map(|frame| {
				let time = frame as f32 / 60.0;
				let state = |list: Vec<crate::render::particles::Particle>| list.iter().map(|particle| (particle.position, particle.velocity)).collect::<Vec<_>>();
				let alone = drawn_scene(&playback.resolve_at(document, time).unwrap(), document).particles.remove(0);
				match clip.as_mut() {
					Some(resolved) => assert!(resolved.at(time)),
					None => clip = Some(playback.resolve_at(document, time).unwrap()),
				}
				let moved = drawn_scene(clip.as_ref().unwrap(), document).particles.remove(0);
				assert_eq!(moved.flights, alone.flights, "frame {frame}: in a clip and alone");
				let seen = state(simulate(&alone));
				assert_eq!(state(simulate(&moved)), seen, "frame {frame}: in a clip and alone");
				assert_eq!(state(cached.get_or_insert_with(|| CachedEmitterSlot::new(&moved)).simulate_live(&moved)), seen, "frame {frame}: live and alone");
				seen
			})
			.collect()
	}

	/// Studio 0.751.0.7511605 (flight rows 3 to 6, quality level 21, two takes): a particle sent up in frame 3 whose emitter gets
	/// another Acceleration, Drag or LockedToPart in frame 15 goes on by it from where it was in frame 14, with the velocity it had.
	#[test]
	fn a_particle_goes_on_by_what_moves_it_now() {
		use rbx_dom_weak::types::{Variant, Vector3};
		use serde_json::json;
		let act = |frame: u32, target: &str| Action { at: frame as f32 / 60.0, target: target.into(), ..Default::default() };
		let set = |frame: u32, name: &str, value: serde_json::Value| Action { set: [(name.to_string(), value)].into(), ..act(frame, "Fx.Arm.Jet") };
		let place = |frame: u32, x: f32, quarter: bool| Action {
			set: [("CFrame".into(), if quarter { json!([x, 0, 0, 0, -1, 0, 1, 0, 0, 0, 0, 1]) } else { json!([x, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]) })].into(),
			..act(frame, "Fx.Arm")
		};
		// the part goes a tenth of a stud right in each frame
		let going = || (4..=30).map(|frame| place(frame, (frame - 3) as f32 / 10.0, false)).collect::<Vec<_>>();
		let told = || Action { set: [("Velocity".into(), json!([2, 0, 0]))].into(), ..act(1, "Fx.Arm") };
		let (pull, off) = (json!([30, 0, 0]), json!([0, 0, 0]));
		let (pulled, locked, slowed): (Variant, Variant, Variant) = (Vector3::new(30.0, 0.0, 0.0).into(), true.into(), 6.0f32.into());
		let (before, after) = (11.0f32 / 60.0, 16.0f32 / 60.0);
		let k = 6.0 * std::f32::consts::LN_2;
		let kept = |t: f32| (-k * t).exp();
		let slow = |t: f32| 8.0 * (1.0 - kept(t)) / (1.0 - kept(1.0 / 60.0)) / 60.0;
		let up = 8.0 * 27.0 / 60.0;
		let cases = [
			("pulled from 15 on", vec![], 3, vec![set(15, "Acceleration", pull.clone())], vec![], Vec3::new(15.0 * after * after, up, 0.0)),
			("pulled until 15", vec![("Acceleration", pulled.clone())], 3, vec![set(15, "Acceleration", off.clone())], vec![], Vec3::new(15.0 * before * before + 30.0 * before * after, up, 0.0)),
			("pulled for a frame", vec![], 3, vec![set(15, "Acceleration", json!([300, 0, 0])), set(16, "Acceleration", off.clone())], vec![], Vec3::new(5.0 * (0.5 / 60.0 + 15.0 / 60.0), up, 0.0)),
			("slowed from 15 on", vec![], 3, vec![set(15, "Drag", json!(6))], vec![], Vec3::new(0.0, 8.0 * before + slow(after), 0.0)),
			("slowed until 15", vec![("Drag", slowed)], 3, vec![set(15, "Drag", json!(0))], vec![], Vec3::new(0.0, slow(before) + 8.0 * kept(before) * after, 0.0)),
			("locked from 15 on", vec![], 3, [going(), vec![set(15, "LockedToPart", json!(true))]].concat(), vec![], Vec3::new(1.6, up, 0.0)),
			("locked until 15", vec![("LockedToPart", locked.clone())], 3, [going(), vec![set(15, "LockedToPart", json!(false))]].concat(), vec![], Vec3::new(1.1, up, 0.0)),
			("locked for a frame", vec![], 3, [going(), vec![set(15, "LockedToPart", json!(true)), set(16, "LockedToPart", json!(false))]].concat(), vec![], Vec3::new(0.1, up, 0.0)),
			("locked as the part jumps", vec![], 3, vec![place(15, 2.0, false), set(15, "LockedToPart", json!(true))], vec![], Vec3::new(2.0, up, 0.0)),
			("freed as the part jumps", vec![("LockedToPart", locked.clone())], 3, vec![set(15, "LockedToPart", json!(false)), place(15, 2.0, false)], vec![], Vec3::new(0.0, up, 0.0)),
			("locked, then turned", vec![], 3, vec![set(15, "LockedToPart", json!(true)), place(20, 0.0, true)], vec![], Vec3::new(-up, 0.0, 0.0)),
			("turned, then freed", vec![("LockedToPart", locked.clone())], 3, vec![place(10, 0.0, true), set(15, "LockedToPart", json!(false))], vec![], Vec3::new(-up, 0.0, 0.0)),
			// (along the emitter's axes while locked, the world's after)
			("turned and pulled, then freed", vec![("LockedToPart", locked.clone()), ("Acceleration", pulled)], 3, vec![place(2, 0.0, true), set(15, "LockedToPart", json!(false))], vec![], Vec3::new(-up + 15.0 * after * after, 15.0 * before * before + 30.0 * before * after, 0.0)),
			("pulled while frozen", vec![], 3, vec![Action { time_scale: Some(0.0), ..act(12, "Fx.Arm.Jet") }, set(13, "Acceleration", pull.clone()), set(17, "Acceleration", off), Action { time_scale: Some(1.0), ..act(20, "Fx.Arm.Jet") }], vec![], Vec3::new(0.0, 8.0 * 19.0 / 60.0, 0.0)),
			("locked while frozen", vec![], 3, [going(), vec![Action { time_scale: Some(0.0), ..act(12, "Fx.Arm.Jet") }, set(13, "LockedToPart", json!(true)), set(17, "LockedToPart", json!(false)), Action { time_scale: Some(1.0), ..act(20, "Fx.Arm.Jet") }]].concat(), vec![], Vec3::new(0.4, 8.0 * 19.0 / 60.0, 0.0)),
			// (a Drag that is no number slows nothing)
			("pulled, with no Drag", vec![("Drag", f32::NAN.into())], 3, vec![set(15, "Acceleration", pull.clone())], vec![], Vec3::new(15.0 * after * after, up, 0.0)),
			("slowed from none", vec![("Drag", f32::NAN.into())], 3, vec![set(15, "Drag", json!(6))], vec![], Vec3::new(0.0, 8.0 * before + slow(after), 0.0)),
			("sent out as it is pulled", vec![], 15, vec![set(15, "Acceleration", pull)], vec![], Vec3::new(15.0 * 0.0625, 2.0, 0.0)),
			("sent out as it is locked", vec![], 15, vec![place(15, 2.0, false), set(15, "LockedToPart", json!(true))], vec![], Vec3::new(2.0, 2.0, 0.0)),
			// (it takes its part's velocity over if it isn't locked in the frame it is sent out in, and keeps it: recorded in a client)
			("given its part's velocity, then locked", vec![("VelocityInheritance", 1.0f32.into())], 3, vec![told(), set(15, "LockedToPart", json!(true))], vec![], Vec3::new(2.0 * 27.0 / 60.0, up, 0.0)),
			("locked as it is sent out, so given none", vec![("VelocityInheritance", 1.0f32.into())], 15, vec![told(), set(15, "LockedToPart", json!(true))], vec![], Vec3::new(0.0, 2.0, 0.0)),
			("locked, so given none, then freed", vec![("VelocityInheritance", 1.0f32.into()), ("LockedToPart", locked)], 3, vec![told(), set(15, "LockedToPart", json!(false))], vec![], Vec3::new(0.0, up, 0.0)),
			// a part the physics moves from frame 20 on leaves its particles there (Motion::physics_from)
			("locked, then falling", vec![], 3, vec![set(15, "LockedToPart", json!(true))], vec![Motion { target: "Fx.Arm".into(), keys: [(0.0, 0.0), (0.5, 3.0)].map(|(at, x)| MotionKey { at, cframe: vec![x, 0.0, 0.0], easing: None, direction: None }).into(), physics_from: Some(20.0 / 60.0), ..Default::default() }], Vec3::new(0.3 + 0.6, up, 0.0)),
		];
		for (name, properties, sent, actions, motion, want) in cases {
			let mut document = jet(&properties);
			let mut actions = actions;
			actions.push(Action { emit: Some(Emit::Count(1)), ..act(sent, "Fx.Arm.Jet") });
			actions.sort_by(|a, b| a.at.total_cmp(&b.at));
			let playback = Playback { actions, motion, ..Default::default() };
			let last = flown(&mut document, &playback, 0..=30).pop().unwrap();
			assert_eq!(last.len(), 1, "{name}");
			assert!((last[0].0 - want).length() < 2e-3, "{name}: {}, not {want}", last[0].0);
		}
	}

	/// An Acceleration changed along one axis in every frame leaves the way along the others as it was, under a Drag that is
	/// stepped for what a particle left with and smooth for what the Acceleration gave it.
	#[test]
	fn a_change_along_one_axis_leaves_the_others() {
		use rbx_dom_weak::types::Vector3;
		use serde_json::json;
		let mut document = jet(&[("Drag", 60.0f32.into()), ("Acceleration", Vector3::new(60.0, 0.0, 0.0).into())]);
		let act = |frame: u32| Action { at: frame as f32 / 60.0, target: "Fx.Arm.Jet".into(), ..Default::default() };
		let sent = Action { emit: Some(Emit::Count(1)), ..act(3) };
		let set = (4..=63).map(|frame| Action { set: [("Acceleration".into(), json!([60, frame % 7 * 10, 0]))].into(), ..act(frame) });
		let changed = Playback { actions: std::iter::once(sent.clone()).chain(set).collect(), ..Default::default() };
		let last = |document: &mut Document, playback: &Playback| flown(document, playback, 3..=63).pop().unwrap()[0].0;
		let (changed, unchanged) = (last(&mut document, &changed), last(&mut document, &Playback { actions: vec![sent], ..Default::default() }));
		assert!((unchanged.x - 1.408).abs() < 1e-3, "{unchanged}");
		assert!((changed.x - unchanged.x).abs() < 1e-3 && changed.y > unchanged.y + 0.1, "{changed}, not {unchanged}");
	}

	/// A particle LockedToPart stays behind from the moment the physics takes the part it was on, whatever part its emitter
	/// is on by now.
	#[test]
	fn a_flight_goes_by_the_part_it_was_on() {
		use rbx_dom_weak::InstanceBuilder;
		use serde_json::json;
		let mut document = jet(&[("LockedToPart", true.into())]);
		let model = document.dom.root().children()[0];
		document.dom.insert(model, InstanceBuilder::new("Part").with_name("Other"));
		let act = |frame: u32| Action { at: frame as f32 / 60.0, target: "Fx.Arm.Jet".into(), ..Default::default() };
		let actions = vec![
			Action { emit: Some(Emit::Count(1)), ..act(3) },
			Action { set: [("LockedToPart".into(), json!(false))].into(), ..act(15) },
			Action { parent: Some("Fx.Other".into()), ..act(20) },
		];
		// (a tenth of a stud right in each frame)
		let keys = [(0.0, 0.0), (0.5, 3.0)].map(|(at, x)| MotionKey { at, cframe: vec![x, 0.0, 0.0], easing: None, direction: None }).into();
		let motion = vec![Motion { target: "Fx.Arm".into(), keys, physics_from: Some(10.0 / 60.0), ..Default::default() }];
		for (frame, particles) in flown(&mut document, &Playback { actions, motion, ..Default::default() }, 15..=30).iter().enumerate() {
			assert!((particles[0].0.x - 1.0).abs() < 2e-3, "frame {}: {}", frame + 15, particles[0].0);
		}
		// locked all the way, onto a part the physics takes later: a Drag that changes on the first one leaves it where it is without
		let mut document = jet(&[("LockedToPart", true.into())]);
		let model = document.dom.root().children()[0];
		document.dom.insert(model, InstanceBuilder::new("Part").with_name("Other"));
		let keys = [(0.0, 0.0), (0.5, 3.0)].map(|(at, x)| MotionKey { at, cframe: vec![x, 0.0, 0.0], easing: None, direction: None }).into();
		let motion = vec![Motion { target: "Fx.Other".into(), keys, physics_from: Some(25.0 / 60.0), ..Default::default() }];
		let [whole, cut] = [None, Some(Action { set: [("Drag".into(), json!(1))].into(), ..act(10) })].map(|drag| {
			let actions = [Action { emit: Some(Emit::Count(1)), ..act(3) }].into_iter().chain(drag).chain([Action { parent: Some("Fx.Other".into()), ..act(15) }]).collect();
			flown(&mut document, &Playback { actions, motion: motion.clone(), ..Default::default() }, 30..=30)[0][0].0.x
		});
		assert!((whole - 2.5).abs() < 2e-3 && (cut - whole).abs() < 1e-4, "{cut}, and {whole} without the change");
	}

	/// A particle keeps the Speed a tween had ended at when it was emitted, as another property changes later.
	#[test]
	fn a_particle_keeps_what_an_ended_tween_left() {
		use serde_json::json;
		let mut document = jet(&[]);
		let act = |frame: u32| Action { at: frame as f32 / 60.0, target: "Fx.Arm.Jet".into(), ..Default::default() };
		let key = |frame: u32, value: f32| TweenKey { at: frame as f32 / 60.0, value: json!([value, value]), easing: None, direction: None };
		let actions = vec![Action { emit: Some(Emit::Count(1)), ..act(20) }, Action { set: [("Rotation".into(), json!([90, 90]))].into(), ..act(30) }];
		let tweens = vec![Tween { target: "Fx.Arm.Jet".into(), property: "Speed".into(), keys: vec![key(0, 8.0), key(10, 20.0)], ..Default::default() }];
		for (frame, particles) in flown(&mut document, &Playback { actions, tweens, ..Default::default() }, 25..=35).iter().enumerate() {
			assert!((particles[0].1.y - 20.0).abs() < 1e-3, "frame {}: {}", frame + 25, particles[0].1);
		}
	}

	/// Changes in every frame, tweened and set, on a part that moves and turns: each particle where steps of one frame bring it.
	#[test]
	fn a_flight_of_many_changes_is_its_steps() {
		use serde_json::json;
		let mut document = jet(&[("Enabled", true.into())]);
		let frame = |index: u32| index as f32 / 60.0;
		let pose = |index: u32| Affine3A::from_rotation_translation(Quat::from_rotation_z((index as f32 * 0.21).sin()), Vec3::new((index as f32 * 0.4).sin(), 0.0, index as f32 * 0.05));
		let pull = |index: u32| Vec3::new(2.0 * index as f32, 0.0, -10.0);
		let lock = |index: u32| index % 5 < 2;
		let set = |index: u32, target: &str, name: &str, value: serde_json::Value| Action { at: frame(index), target: target.into(), set: [(name.to_string(), value)].into(), ..Default::default() };
		let mut actions = vec![set(0, "Fx.Arm.Jet", "Rate", json!(400))];
		for index in 0..=60 {
			actions.push(set(index, "Fx.Arm", "CFrame", json!(transform_cframe(&pose(index)))));
			actions.push(set(index, "Fx.Arm.Jet", "LockedToPart", json!(lock(index))));
		}
		let key = |index: u32| TweenKey { at: frame(index), value: json!(pull(index).to_array()), easing: None, direction: None };
		let tweens = vec![Tween { target: "Fx.Arm.Jet".into(), property: "Acceleration".into(), keys: vec![key(0), key(60)], ..Default::default() }];
		let playback = Playback { actions, tweens, time: 1.0, ..Default::default() };
		let drawn = flown(&mut document, &playback, 1..=60).pop().unwrap();
		let born: Vec<u32> = drawn_scene(&playback.resolve(&document).unwrap(), &mut document).particles[0].births.as_ref().unwrap().iter().map(|birth| (birth.at * 60.0).round() as u32).collect();
		assert_eq!(drawn.len(), born.len());
		assert!(drawn.len() > 300);
		for (&(position, velocity), born) in drawn.iter().zip(born) {
			let start = pose(born);
			let (mut at, mut speed) = (Vec3::from(start.translation), start.transform_vector3(Vec3::Y * 8.0));
			let step = 1.0 / 60.0;
			for index in born + 1..=60 {
				let pull = if lock(index) { pose(index - 1).transform_vector3(pull(index)) } else { pull(index) };
				at += speed * step + pull * (0.5 * step * step);
				speed += pull * step;
				if lock(index) {
					let moved = pose(index) * pose(index - 1).inverse();
					(at, speed) = (moved.transform_point3(at), moved.transform_vector3(speed));
				}
			}
			assert!((position - at).length() < 0.03 && (velocity - speed).length() < 0.01, "from frame {born}: {position} {velocity}, not {at} {speed}");
		}
	}

	/// Particles that saw no change go as they always did: those of a change before they were emitted, and of a value set to
	/// what it was.
	#[test]
	fn only_the_particles_out_at_a_change_have_a_flight() {
		use serde_json::json;
		let mut document = jet(&[("Drag", 2.0f32.into())]);
		let act = |frame: u32| Action { at: frame as f32 / 60.0, target: "Fx.Arm.Jet".into(), ..Default::default() };
		let set = |frame: u32, name: &str, value: serde_json::Value| Action { set: [(name.to_string(), value)].into(), ..act(frame) };
		let emit = |frame: u32| Action { emit: Some(Emit::Count(1)), ..act(frame) };
		let mut flights = |actions: Vec<Action>, at: u32| {
			let playback = Playback { time: at as f32 / 60.0, actions, ..Default::default() };
			let emitter = drawn_scene(&playback.resolve(&document).unwrap(), &mut document).particles.remove(0);
			emitter.flights.map(|flights| flights.iter().map(|(at, _)| (at * 60.0).round() as u32).collect::<Vec<_>>())
		};
		assert_eq!(flights(vec![emit(3), emit(10)], 30), None);
		assert_eq!(flights(vec![set(3, "Drag", json!(5)), emit(3), emit(10)], 30), None);
		assert_eq!(flights(vec![emit(3), set(9, "Drag", json!(2)), set(9, "LockedToPart", json!(false)), set(9, "Acceleration", json!([0, 0, 0]))], 30), None);
		// (the change of frame 9 counts from frame 8 on)
		assert_eq!(flights(vec![emit(3), emit(8), set(9, "Drag", json!(5)), emit(9), emit(12)], 30), Some(vec![3, 8]));
		// gone after 5 seconds, and with it the flight
		assert_eq!(flights(vec![emit(3), set(9, "Drag", json!(5)), emit(200)], 302), Some(vec![3]));
		assert_eq!(flights(vec![emit(3), set(9, "Drag", json!(5)), emit(200)], 310), None);
		// (by the Lifetime it was emitted with, also where the clock stands still from then on)
		assert_eq!(flights(vec![set(2, "Lifetime", json!([0.1, 0.1])), emit(3), Action { time_scale: Some(0.0), ..act(20) }, set(30, "Drag", json!(5))], 40), None);
		// (one whose Lifetime is no number at one end lasts as long as any)
		let mut document = jet(&[("Lifetime", rbx_dom_weak::types::NumberRange::new(f32::NAN, 1.0).into())]);
		let playback = Playback { actions: vec![emit(3), set(30, "Acceleration", json!([30, 0, 0]))], ..Default::default() };
		let last = flown(&mut document, &playback, 120..=120).pop().unwrap();
		assert!(last.len() == 1 && (last[0].0.x - 15.0 * (91.0f32 / 60.0).powi(2)).abs() < 1e-2, "{last:?}");
	}

	/// Frames far apart, a clock at a TimeScale that is no number and more particles out than an emitter draws: a change counts from
	/// the frame before on, a frozen particle goes along with its part, and one burst is one flight.
	#[test]
	fn a_flight_goes_by_any_frames_clock_and_count() {
		use serde_json::json;
		let act = |at: f32| Action { at, target: "Fx.Arm.Jet".into(), ..Default::default() };
		let set = |at: f32, name: &str, value: serde_json::Value| Action { set: [(name.to_string(), value)].into(), ..act(at) };
		let emit = |at: f32, count: u32| Action { emit: Some(Emit::Count(count)), ..act(at) };
		let mut document = jet(&[]);

		let apart = Playback { frames: Some(vec![0.0, 0.5, 3.0, 1e9, 1e30]), actions: vec![emit(0.5, 1), set(3.0, "Acceleration", json!([2, 0, 0])), set(1e9, "Drag", json!(4))], ..Default::default() };
		let last = flown(&mut document, &apart, 0..=180).pop().unwrap();
		assert!(last.len() == 1 && (last[0].0 - Vec3::new(6.25, 20.0, 0.0)).length() < 1e-3, "{last:?}");
		for time in [1e9, 1e30] {
			let emitter = drawn_scene(&apart.resolve_at(&document, time).unwrap(), &mut document).particles.remove(0);
			assert!(emitter.flights.is_none() && crate::render::particles::simulate(&emitter).is_empty());
		}

		let frozen = |document: &mut Document, scale: f32| {
			let moved = Action { set: [("CFrame".into(), json!([3, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]))].into(), at: 0.3, target: "Fx.Arm".into(), ..Default::default() };
			let actions = vec![Action { time_scale: Some(scale), ..act(0.0) }, emit(0.1, 1), set(0.2, "LockedToPart", json!(true)), moved, set(0.4, "Drag", json!(1))];
			flown(document, &Playback { actions, ..Default::default() }, 0..=30).pop().unwrap()
		};
		let still = frozen(&mut document, f32::NAN);
		assert_eq!(still, frozen(&mut document, 0.0));
		assert!(still.len() == 1 && (still[0].0 - Vec3::new(3.0, 0.0, 0.0)).length() < 1e-4, "{still:?}");

		for (count, drawn) in [(16_000, 4096), (16_001, 0)] {
			let playback = Playback { time: 0.5, actions: vec![emit(0.05, count), set(0.25, "Acceleration", json!([30, 0, 0]))], ..Default::default() };
			assert_eq!(flown(&mut document, &playback, 30..=30)[0].len(), drawn);
			assert_eq!(drawn_scene(&playback.resolve(&document).unwrap(), &mut document).particles[0].flights.as_ref().unwrap().len(), 1);
		}
	}

	/// What a Roblox client runs of emitters parented out of the world and back (fixtures/playback-timing.luau
	/// "parentout", on its exact 60-frames-a-second clock, two sessions): Rate 10 emitters switched on at a
	/// frame and frozen 33 frames later draw these ages in frames. Parented out 9 frames in and back 12
	/// frames later (the emitter itself or a Model above it), one keeps only what it spawned back in, as if
	/// switched on then; three emitted while it was out leave when it is back.
	#[test]
	fn emitters_out_of_the_world_run_nothing() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Part".into(), ..PartSpec::default() });
		let holder = model.child(model.model, InstanceBuilder::new("Model").with_name("Holder"));
		let held = model.part(&PartSpec { name: "HeldPart".into(), ..PartSpec::default() });
		model.dom.transfer_within(held, holder);
		let emitter = |name: &str, rate: f32| InstanceBuilder::new("ParticleEmitter").with_name(name).with_property("Enabled", false).with_property("Rate", rate).with_property("Lifetime", NumberRange::new(5.0, 5.0));
		for (name, rate) in [("Ref", 10.0), ("Back", 10.0), ("Out", 0.0)] {
			model.child(part, emitter(name, rate));
		}
		model.child(held, emitter("Held", 10.0));
		let mut document = model.into_document();
		let on = 120u32;
		let frame = |index: u32| (on + index) as f32 / 60.0;
		let act = |at: u32, target: &str| Action { at: frame(at), target: target.into(), ..Default::default() };
		let actions = vec![
			Action { enabled: Some(true), ..act(0, "Fx.Part.Ref") },
			Action { enabled: Some(true), ..act(0, "Fx.Part.Back") },
			Action { enabled: Some(true), ..act(0, "Fx.Holder.HeldPart.Held") },
			Action { parent: Some(String::new()), ..act(0, "Fx.Part.Out") },
			Action { emit: Some(Emit::Count(3)), ..act(3, "Fx.Part.Out") },
			Action { parent: Some("Fx.Part".into()), ..act(6, "Fx.Part.Out") },
			Action { parent: Some(String::new()), ..act(9, "Fx.Part.Back") },
			Action { parent: Some(String::new()), ..act(9, "Fx.Holder") },
			Action { parent: Some("Fx.Part".into()), ..act(21, "Fx.Part.Back") },
			Action { parent: Some("Fx".into()), ..act(21, "Fx.Holder") },
			Action { time_scale: Some(0.0), class: Some("ParticleEmitter".into()), ..act(33, "Fx") },
		];
		let playback = Playback { time: frame(40), actions, ..Default::default() };
		let resolved = playback.resolve(&document).unwrap();
		let scene = drawn_scene(&resolved, &mut document);
		for (name, ages) in [("Ref", vec![1u32, 7, 13, 19, 25]), ("Back", vec![4]), ("Held", vec![4]), ("Out", vec![26, 26, 26])] {
			let emitter = scene.particles.iter().find(|emitter| emitter.path.ends_with(&format!(".{name}"))).unwrap();
			let mut drawn: Vec<u32> = emitter.births.as_ref().unwrap().iter().map(|birth| (emitter.age(birth) * 60.0).round() as u32).collect();
			drawn.sort_unstable();
			assert_eq!(drawn, ages, "{name}");
		}
	}

	/// Trails, Beams and legacy effects parented out of the world and back run as emitters do (a Roblox client on its
	/// exact 60-frames-a-second clock, fixtures/playback-timing.luau "parentout2"): parts moving along -X at 10
	/// studs a second from frame 0 to 90, drawn at frame 100; the Trail parented out from frame 30 to 60 keeps only
	/// what it left from 60 (its twin all of it), the Beam scrolls from 0 again at 60, and the Fire out from 20 to 50
	/// holds only what it spawned since 50.
	#[test]
	fn trails_beams_and_legacy_effects_out_of_the_world_run_nothing() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Variant;
		let mut model = ModelBuilder::new("Fx");
		for (name, y) in [("Ref", 0.0f32), ("Out", 5.0)] {
			let part = model.part(&PartSpec { name: format!("{name}Part"), cframe: Affine3A::from_translation(Vec3::new(0.0, y, 0.0)), ..PartSpec::default() });
			let a0 = model.child(part, InstanceBuilder::new("Attachment").with_name("A0").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(0.0, 0.5, 0.0)))));
			let a1 = model.child(part, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)))));
			model.child(part, InstanceBuilder::new("Trail").with_name(format!("{name}Trail")).with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1)).with_property("Lifetime", 10.0f32).with_property("Enabled", true));
			model.child(part, InstanceBuilder::new("Beam").with_name(format!("{name}Beam")).with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1)).with_property("TextureSpeed", 0.25f32).with_property("Enabled", true));
			model.child(part, InstanceBuilder::new("Fire").with_name(format!("{name}Fire")).with_property("Enabled", true));
		}
		let mut document = model.into_document();
		let frame = |index: u32| index as f32 / 60.0;
		let act = |at: u32, target: &str, parent: &str| Action { at: frame(at), target: target.into(), parent: Some(parent.into()), ..Default::default() };
		let motion = ["Fx.RefPart", "Fx.OutPart"]
			.iter()
			.zip([0.0f32, 5.0])
			.map(|(target, y)| Motion { target: (*target).into(), keys: vec![MotionKey { at: 0.0, cframe: vec![0.0, y, 0.0], ..Default::default() }, MotionKey { at: frame(90), cframe: vec![-15.0, y, 0.0], ..Default::default() }], ..Default::default() })
			.collect();
		let actions = vec![
			act(30, "Fx.OutPart.OutTrail", ""),
			act(60, "Fx.OutPart.OutTrail", "Fx.OutPart"),
			act(30, "Fx.OutPart.OutBeam", ""),
			act(60, "Fx.OutPart.OutBeam", "Fx.OutPart"),
			act(20, "Fx.OutPart.OutFire", ""),
			act(50, "Fx.OutPart.OutFire", "Fx.OutPart"),
		];
		let playback = Playback { time: frame(100), actions, motion, ..Default::default() };
		let resolved = playback.resolve(&document).unwrap();
		let scene = drawn_scene(&resolved, &mut document);
		// the trails' extent along X: its twin's from 0 to -15, the one taken out from -10 (frame 60) on
		let extent = |name: &str| {
			let trail = scene.trails.iter().find(|trail| trail.path.ends_with(name)).unwrap();
			trail.points.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), point| (low.min(point.position0.x), high.max(point.position0.x)))
		};
		let (low, high) = extent("RefTrail");
		assert!((low + 15.0).abs() < 0.1 && high.abs() < 0.1, "twin: {low}..{high}");
		let (low, high) = extent("OutTrail");
		assert!((low + 15.0).abs() < 0.1 && (high + 10.0).abs() < 0.2, "taken out: {low}..{high}");
		// the beams' scroll: 0.25 · 100 / 60 and 0.25 · 40 / 60
		let offset = |name: &str| scene.beams.iter().find(|beam| beam.path.ends_with(name)).unwrap().texture_offset;
		assert!((offset("RefBeam") - 0.4167).abs() < 0.01 && (offset("OutBeam") - 0.1667).abs() < 0.01, "{} {}", offset("RefBeam"), offset("OutBeam"));
		// the Fire's oldest particle: its twin's from frame 0, the one taken out's from 50
		let oldest = |name: &str| scene.particles.iter().filter(|emitter| emitter.path.contains(name)).flat_map(|emitter| emitter.births.iter().flat_map(|births| births.iter()).map(move |birth| emitter.age(birth))).fold(0.0f32, f32::max);
		assert!(oldest("RefFire") > frame(60), "twin: {}", oldest("RefFire"));
		assert!(oldest("OutFire") <= frame(50) + 1e-3 && oldest("OutFire") > 0.0, "taken out: {}", oldest("OutFire"));
	}

	/// Beam:SetTextureOffset does nothing without a texture, even when a later frame supplies one.
	#[test]
	fn a_beam_offset_uses_the_texture_at_the_call_across_edits_and_rewinds() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;
		use serde_json::json;

		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec::default());
		let mut end = |name: &str, x: f32| model.child(part, InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", cframe(Affine3A::from_translation(Vec3::X * x))));
		let (a, b) = (end("A", 0.0), end("B", 8.0));
		end("C", 12.0);
		model.child(part, InstanceBuilder::new("Beam").with_name("Ray").with_property("Attachment0", Variant::Ref(a)).with_property("Attachment1", Variant::Ref(b))
			.with_property("TextureSpeed", 0.0f32).with_property("Segments", 2i32).with_property("FaceCamera", false)
			.with_property("TextureMode", rbx_dom_weak::types::Enum::from_u32(0)).with_property("Width0", 1.0f32));
		let mut document = model.into_document();
		let action = |at| Action { at, target: "Fx.Part.Ray".into(), ..Default::default() };
		let actions = vec![
			Action { texture_offset: Some(0.25), ..action(0.125) },
			Action { set: [("Texture".into(), json!("rbxassetid://1")), ("TextureMode".into(), json!(1)), ("TextureLength".into(), json!(2)), ("Width1".into(), json!(3))].into(), ..action(0.25) },
			Action { set: [("TextureContent".into(), json!(""))].into(), ..action(0.375) },
			Action { texture_offset: Some(0.5), ..action(0.5) },
			Action { set: [("TextureContent".into(), json!("rbxassetid://2")), ("TextureMode".into(), json!(0)), ("TextureLength".into(), json!(3))].into(), ..action(0.625) },
			Action { texture_offset: Some(0.125), ..action(0.75) },
			Action { texture_offset: Some(0.75), ..action(0.75) },
			Action { set: [("Attachment1".into(), json!(null))].into(), ..action(0.875) },
			Action { set: [("Attachment1".into(), json!("Fx.Part.C")), ("TextureMode".into(), json!(2)), ("Width0".into(), json!(2))].into(), ..action(1.0) },
		];
		let playback = Playback { actions, frames: Some((0..=8).map(|i| i as f32 / 8.0).collect()), ..Default::default() };
		let mut kept = playback.resolve_at(&document, 0.0).unwrap();
		for t in [0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0, 0.25, 0.625, 1.0] {
			assert!(kept.at(t));
			let fresh = playback.resolve_at(&document, t).unwrap();
			for resolved in [&kept, &fresh] {
				let scene = drawn_scene(resolved, &mut document);
				if t == 0.875 {
					assert!(scene.beams.is_empty());
					continue;
				}
				let beam = &scene.beams[0];
				// (another attachment at 1 starts it again)
				let phase = if t == 0.75 { 0.25 } else { 0.0 };
				assert_eq!(beam.texture_offset, phase, "at {t}");
				assert_eq!(beam.texture.is_some(), t == 0.25 || t >= 0.625);
				if beam.texture.is_none() {
					continue;
				}
				let mut vertices = Vec::new();
				crate::render::beams::triangles(beam, Vec3::Z * 10.0, Vec3::Z, &mut vertices);
				assert_eq!(vertices.len(), 12);
				let (length, width, repeats) = if t == 1.0 { (12.0, 2.0, 4.0) } else { (8.0, 1.0, if t == 0.25 { 4.0 } else { 3.0 }) };
				for (i, vertex) in vertices.iter().enumerate() {
					let (end, v) = [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (1.0, 0.0)][i % 6];
					let f = ((i / 6) as f32 + end) * 0.5;
					let q = width + (3.0 - width) * f;
					assert_eq!(vertex.position, [length * f, q * (0.5 - v), 0.0]);
					assert_eq!(vertex.uvq, [(repeats * f - phase) * q, v * q, q]);
				}
			}
		}
	}

	/// A beam's scroll starts again at 0 in the frame it is given another attachment (at the same place, or the two
	/// swapped, as well), gets one back it had not in the frame before, or is cleared; not where an attachment is set
	/// again or none within a frame, moved to another part or out of the world for a while. A Roblox client 0.751, 54
	/// beams at 1.2 cycles a second, a change at step 20 of 40 (r-object#152, two to five takes): 0.37 to 0.40
	/// of a cycle where it starts again, 0.77 to 0.78 where it does not; a SetTextureOffset in the frame of the change
	/// holds, one before it or while an attachment is none is lost. An offset set while the beam is switched off waits
	/// for it to be switched on (the same client, 90 beams, two takes at each of two frame lengths, an offset at step 15 between switches at
	/// steps 10 and 20), unless anything else of the beam changes in the world before or in the offset's own frame; one
	/// set while it is out of the world waits for it to be back.
	#[test]
	fn a_beams_scroll_starts_again_with_another_attachment() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;
		use serde_json::{Value, json};

		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec::default());
		let other = model.part(&PartSpec { name: "Other".into(), ..PartSpec::default() });
		let mut end = |on: Ref, name: &str, x: f32| model.child(on, InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", cframe(Affine3A::from_translation(Vec3::X * x))));
		let (a, b) = (end(part, "A", 0.0), end(other, "B", 8.0));
		end(part, "C", 8.0);
		model.child(part, InstanceBuilder::new("Beam").with_name("Ray").with_property("Attachment0", Variant::Ref(a)).with_property("Attachment1", Variant::Ref(b))
			.with_property("TextureSpeed", 0.5f32).with_property("Texture", rbx_dom_weak::types::ContentId::from("rbxassetid://1")));
		let mut document = model.into_document();

		const RAY: &str = "Fx.Part.Ray";
		let end0 = |at: f32, to: Value| json!({"at": at, "target": RAY, "set": {"Attachment0": to}});
		let end1 = |at: f32, to: Value| json!({"at": at, "target": RAY, "set": {"Attachment1": to}});
		let (a, b, c) = (json!("Fx.Part.A"), json!("Fx.Other.B"), json!("Fx.Part.C"));
		let parent = |at: f32, target: &str, to: &str| json!({"at": at, "target": target, "parent": to});
		let offset = |at: f32| json!({"at": at, "target": RAY, "textureOffset": 0.125});
		let clear = |at: f32, target: &str| json!({"at": at, "target": target, "clear": true});
		let on = |at: f32| json!({"at": at, "target": RAY, "enabled": true});
		let off = |at: f32| json!({"at": at, "target": RAY, "enabled": false});
		let texture = |at: f32, to: &str| json!({"at": at, "target": RAY, "set": {"Texture": to}});
		const IMAGE: &str = "rbxassetid://1";
		// (what happens, its actions, the scroll at frame 8, half a cycle where nothing starts it again)
		let cases = [
			("nothing", vec![], 0.5),
			("another end", vec![end1(0.5, c.clone())], 0.25),
			("the ends swapped", vec![end0(0.5, b.clone()), end1(0.5, a.clone())], 0.25),
			("another end and the first again", vec![end1(0.25, c.clone()), end1(0.5, b.clone())], 0.25),
			("the same end", vec![end1(0.5, b.clone())], 0.5),
			("none and back within a frame", vec![end1(0.5, json!(null)), end1(0.5, b.clone())], 0.5),
			("none for a frame", vec![end0(0.5, json!(null)), end0(0.625, a.clone())], 0.1875),
			("none for longer", vec![end0(0.25, json!(null)), end0(0.5, a.clone())], 0.25),
			("none from the start", vec![end0(0.0, json!(null)), end0(0.5, a.clone())], 0.25),
			("an end moved to another part", vec![parent(0.5, "Fx.Other.B", "Fx.Part")], 0.5),
			("an end out of the world", vec![parent(0.25, "Fx.Other.B", ""), parent(0.5, "Fx.Other.B", "Fx.Other")], 0.5),
			("an end's part out of the world", vec![parent(0.25, "Fx.Other", ""), parent(0.5, "Fx.Other", "Fx")], 0.5),
			("the beam on another part", vec![parent(0.5, RAY, "Fx.Other")], 0.5),
			("the beam out of the world", vec![parent(0.25, RAY, ""), parent(0.5, RAY, "Fx.Part")], 0.25),
			("a clear", vec![clear(0.5, RAY)], 0.25),
			("a clear between two frames", vec![clear(0.45, RAY)], 0.25),
			("a clear of what holds it", vec![clear(0.5, "Fx.Part")], 0.25),
			("another class's clear", vec![json!({"at": 0.5, "target": "Fx.Part", "class": "ParticleEmitter", "clear": true})], 0.5),
			("held, then another end", vec![json!({"at": 0.25, "target": RAY, "set": {"TextureSpeed": 0}}), end1(0.5, c.clone())], 0.0),
			("an offset, then another end", vec![offset(0.25), end1(0.5, c.clone())], 0.25),
			("an offset, then a clear", vec![offset(0.25), clear(0.5, RAY)], 0.25),
			("an offset with another end", vec![offset(0.5), end1(0.5, c.clone())], 0.125),
			("an offset with a clear", vec![offset(0.5), clear(0.5, RAY)], 0.125),
			("an offset while an end is none", vec![end0(0.25, json!(null)), offset(0.375), end0(0.5, a.clone())], 0.25),
			("another end as it is switched off, and on later", vec![json!({"at": 0.5, "target": RAY, "enabled": false}), end1(0.5, c.clone()), json!({"at": 0.625, "target": RAY, "enabled": true})], 0.1875),
			("off and on", vec![off(0.25), on(0.5)], 0.25),
			("an offset while off", vec![off(0.25), offset(0.375), on(0.5)], 0.125),
			("an offset in the frame before it is on", vec![off(0.125), offset(0.375), on(0.5)], 0.125),
			("two offsets while off", vec![off(0.25), json!({"at": 0.375, "target": RAY, "textureOffset": 0.75}), offset(0.5), on(0.625)], 0.0625),
			("off and an offset, on later", vec![off(0.25), offset(0.25), on(0.5)], 0.25),
			("an offset and off, on later", vec![offset(0.25), off(0.25), on(0.5)], 0.25),
			("an offset, then off and on", vec![offset(0.125), off(0.25), on(0.5)], 0.25),
			("off, then an offset and on", vec![off(0.25), offset(0.5), on(0.5)], 0.125),
			("off, then on and an offset", vec![off(0.25), on(0.5), offset(0.5)], 0.125),
			("an offset, off from the start", vec![off(0.0), offset(0.375), on(0.5)], 0.125),
			("an offset while off, then another end", vec![off(0.25), offset(0.375), end1(0.5, c.clone()), on(0.625)], 0.1875),
			("another end while off, then an offset", vec![off(0.25), end1(0.375, c.clone()), offset(0.5), on(0.625)], 0.0625),
			("an offset while off, then a clear", vec![off(0.25), offset(0.375), clear(0.5, RAY), on(0.625)], 0.1875),
			("an offset while off, on with another end", vec![off(0.25), offset(0.375), on(0.5), end1(0.5, c.clone())], 0.125),
			("an offset while off, on with a clear", vec![off(0.25), offset(0.375), on(0.5), clear(0.5, RAY)], 0.125),
			("an offset while off, on and off and on again", vec![off(0.125), offset(0.25), on(0.375), off(0.5), on(0.625)], 0.1875),
			("an offset, later off and on in a frame", vec![offset(0.25), off(0.5), on(0.5)], 0.25),
			("an offset, off and on in a frame", vec![offset(0.5), off(0.5), on(0.5)], 0.125),
			("an offset while off, then no texture for a while", vec![off(0.25), offset(0.375), texture(0.5, ""), texture(0.625, IMAGE), on(0.75)], 0.125),
			("an offset while off without a texture", vec![off(0.125), texture(0.25, ""), offset(0.375), texture(0.5, IMAGE), on(0.625)], 0.1875),
			("an offset while off, then out of the world for a while", vec![off(0.25), offset(0.375), parent(0.5, RAY, ""), parent(0.625, RAY, "Fx.Part"), on(0.75)], 0.125),
			("an offset while off with an end none", vec![off(0.125), end0(0.25, json!(null)), offset(0.375), end0(0.5, a.clone()), on(0.625)], 0.1875),
			("off, no texture and an offset, then both", vec![off(0.125), texture(0.25, ""), offset(0.375), texture(0.5, IMAGE), on(0.5)], 0.125),
			("off, an end none and an offset, then both", vec![off(0.125), end0(0.25, json!(null)), offset(0.375), end0(0.5, a.clone()), on(0.5)], 0.125),
			("an offset while off, then another width", vec![off(0.25), offset(0.375), json!({"at": 0.5, "target": RAY, "set": {"Width0": 2}}), on(0.625)], 0.1875),
			("an offset while off, then the width and the end it has", vec![off(0.25), offset(0.375), json!({"at": 0.5, "target": RAY, "set": {"Width0": 1}}), end1(0.5, b.clone()), on(0.625)], 0.0625),
			("another width with an offset while off", vec![off(0.25), offset(0.375), json!({"at": 0.375, "target": RAY, "set": {"Width0": 2}}), on(0.5)], 0.25),
			("an offset while off, then its attachment moved", vec![off(0.25), offset(0.375), parent(0.5, "Fx.Other.B", "Fx.Part"), on(0.625)], 0.0625),
			("another width while off, then an offset", vec![off(0.25), json!({"at": 0.375, "target": RAY, "set": {"Width0": 2}}), offset(0.5), on(0.625)], 0.0625),
			("an offset out of the world", vec![parent(0.25, RAY, ""), offset(0.375), parent(0.5, RAY, "Fx.Part")], 0.125),
			("an offset as it leaves the world", vec![parent(0.25, RAY, ""), offset(0.25), parent(0.5, RAY, "Fx.Part")], 0.125),
			("an offset with its part out of the world", vec![parent(0.25, "Fx.Part", ""), offset(0.375), parent(0.5, "Fx.Part", "Fx")], 0.125),
			("off, out and an offset, then in and on", vec![off(0.125), parent(0.25, RAY, ""), offset(0.375), parent(0.5, RAY, "Fx.Part"), on(0.5)], 0.125),
			("off, an offset and out, then in and on", vec![off(0.125), offset(0.25), parent(0.375, RAY, ""), parent(0.5, RAY, "Fx.Part"), on(0.5)], 0.125),
			("off, out and an offset, in and on later", vec![off(0.125), parent(0.25, RAY, ""), offset(0.375), parent(0.5, RAY, "Fx.Part"), on(0.625)], 0.1875),
			("an offset while off, then an end none for a while", vec![off(0.25), offset(0.375), end0(0.5, json!(null)), end0(0.625, a.clone()), on(0.75)], 0.125),
		];
		for (what, actions, want) in cases {
			let playback: Playback = serde_json::from_value(json!({"frames": (0..=8).map(|i| i as f32 / 8.0).collect::<Vec<_>>(), "actions": actions})).unwrap();
			let mut kept = playback.resolve_at(&document, 0.0).unwrap();
			// a clip's frames, and back into it
			for t in (0..=8).chain([3, 5, 4, 8]).map(|i| i as f32 / 8.0) {
				assert!(kept.at(t));
				let fresh = playback.resolve_at(&document, t).unwrap();
				let [clip, alone] = [&kept, &fresh].map(|resolved| drawn_scene(resolved, &mut document).beams.first().map(|beam| beam.texture_offset));
				assert_eq!(clip, alone, "{what} at {t}");
				if t == 1.0 {
					assert_eq!(alone, Some(want), "{what}");
				}
			}
		}
	}

	/// A beam held at TextureSpeed 0 keeps the scroll it built up (a Roblox client 0.751, the scene board's
	/// animated-textures beams, a case's script setting TextureSpeed to 0 after k RenderSteppeds: the texture stays
	/// moved by the speed times (k - 1) / 60 s at k = 10, 30 and 45, held and slowed to 0.0001 alike).
	#[test]
	fn a_beam_keeps_its_scroll_when_its_speed_drops_to_zero() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Variant;
		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Ends".into(), ..PartSpec::default() });
		let a0 = model.child(part, InstanceBuilder::new("Attachment").with_name("A0").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(-6.0, 0.0, 0.0)))));
		let a1 = model.child(part, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(6.0, 0.0, 0.0)))));
		for (name, speed) in [("Held", 1.0f32), ("Back", -1.7), ("Fast", 3.3)] {
			model.child(part, InstanceBuilder::new("Beam").with_name(name).with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1)).with_property("TextureSpeed", speed).with_property("Enabled", true));
		}
		let mut document = model.into_document();
		let hold = |name: &str| Action { at: 30.0 / 60.0, target: format!("Fx.Ends.{name}"), set: [("TextureSpeed".to_string(), serde_json::json!(0.0))].into(), ..Default::default() };
		let playback = Playback { time: 1.5, actions: vec![hold("Held"), hold("Back"), hold("Fast")], ..Default::default() };
		let resolved = playback.resolve(&document).unwrap();
		let scene = drawn_scene(&resolved, &mut document);
		for (name, speed) in [("Held", 1.0f64), ("Back", -1.7), ("Fast", 3.3)] {
			let beam = scene.beams.iter().find(|beam| beam.path.ends_with(name)).unwrap();
			assert_eq!(beam.texture_speed, 0.0, "{name}: held");
			let want = (speed * 29.0 / 60.0).rem_euclid(1.0) as f32;
			assert!((beam.texture_offset - want).abs() < 1e-4, "{name}: offset {} where {want}", beam.texture_offset);
		}
	}

	/// A trail goes on from attachments whose part is out of the world (a Roblox client: as its twin's in the
	/// world, still growing; `fixtures/playback-timing.luau` "parentout3")
	#[test]
	fn trails_go_on_from_attachments_out_of_the_world() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Variant;
		let mut model = ModelBuilder::new("Fx");
		let holder = model.child(model.model, InstanceBuilder::new("Model").with_name("Holder"));
		let mover = model.child(holder, InstanceBuilder::new("Part").with_name("Mover").with_property("CFrame", crate::scene::build::cframe(Affine3A::IDENTITY)).with_property("Anchored", true));
		let a0 = model.child(mover, InstanceBuilder::new("Attachment").with_name("A0").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(0.0, 0.5, 0.0)))));
		let a1 = model.child(mover, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(0.0, -0.5, 0.0)))));
		let still = model.part(&PartSpec { name: "Still".into(), cframe: Affine3A::from_translation(Vec3::new(4.0, 0.0, 0.0)), ..PartSpec::default() });
		model.child(still, InstanceBuilder::new("Trail").with_name("Ribbon").with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1)).with_property("Lifetime", 10.0f32).with_property("MinLength", 0.0f32).with_property("Enabled", true));
		let mut document = model.into_document();
		let frame = |index: u32| index as f32 / 60.0;
		let motion = vec![Motion { target: "Fx.Holder.Mover".into(), keys: vec![MotionKey { at: 0.0, cframe: vec![0.0, 0.0, 0.0], ..Default::default() }, MotionKey { at: frame(90), cframe: vec![-15.0, 0.0, 0.0], ..Default::default() }], ..Default::default() }];
		let actions = vec![
			Action { at: frame(30), target: "Fx.Holder.Mover".into(), parent: Some("".into()), ..Default::default() },
			Action { at: frame(60), target: "Fx.Holder.Mover".into(), parent: Some("Fx.Holder".into()), ..Default::default() },
		];
		// out of the world (45 frames: 7.5 studs on) and back (75 frames)
		for (at, reach) in [(45, -7.5f32), (75, -12.5)] {
			let playback = Playback { time: frame(at), actions: actions.clone(), motion: motion.clone(), ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let scene = drawn_scene(&resolved, &mut document);
			let trail = scene.trails.iter().find(|trail| trail.path.ends_with("Ribbon")).unwrap_or_else(|| panic!("frame {at}: no trail"));
			let (low, high) = trail.points.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), point| (low.min(point.position0.x), high.max(point.position0.x)));
			assert!((low - reach).abs() < 0.1 && high.abs() < 0.1 && trail.points.windows(2).all(|pair| !pair[1].starts_strip), "frame {at}: {low}..{high}");
		}
	}

	/// A ForceField shown after the start comes in, its shield over 1.8 s and its rings within half a second of the first,
	/// whether it was parented in or set Visible; an Explosion goes off each time it enters the world and is gone out of
	/// it. Recordings live-1 and live2-1 of 2026-12-24 (studio-automation, Studio 0.751 at its normal pace).
	#[test]
	fn forcefields_fade_in_when_shown_and_explosions_go_off_entering_the_world() {
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Vector3;
		let mut model = crate::scene::build::ModelBuilder::new("Fx");
		for (name, x) in [("Ref", 0.0f32), ("Back", 16.0), ("Vis", 32.0)] {
			let rig = model.child(model.model, InstanceBuilder::new("Model").with_name(format!("{name}Rig")));
			model.child(rig, InstanceBuilder::new("Part").with_name("Torso").with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::new(x, 0.0, 0.0)))).with_property("Size", Vector3::new(2.0, 2.0, 1.0)).with_property("Anchored", true));
			model.child(rig, InstanceBuilder::new("Humanoid"));
			model.child(rig, InstanceBuilder::new("ForceField").with_name(format!("{name}Field")));
		}
		for name in ["Once", "Again"] {
			model.child(model.model, InstanceBuilder::new("Explosion").with_name(name).with_property("Position", Vector3::new(0.0, -20.0, 0.0)));
		}
		let mut document = model.into_document();
		let frame = |index: u32| index as f32 / 60.0;
		let parent = |at: u32, target: &str, to: &str| Action { at: frame(at), target: target.into(), parent: Some(to.into()), ..Default::default() };
		let visible = |at: u32, on: bool| Action { at: frame(at), target: "Fx.VisRig.VisField".into(), set: BTreeMap::from([("Visible".to_string(), serde_json::Value::Bool(on))]), ..Default::default() };
		let actions = vec![
			parent(20, "Fx.BackRig.BackField", ""),
			parent(50, "Fx.BackRig.BackField", "Fx.BackRig"),
			visible(20, false),
			visible(50, true),
			parent(0, "Fx.Once", ""),
			parent(0, "Fx.Again", ""),
			parent(120, "Fx.Once", "Fx"),
			parent(120, "Fx.Again", "Fx"),
			parent(126, "Fx.Again", ""),
			parent(140, "Fx.Again", "Fx"),
		];
		let scene_at = |document: &mut Document, at: u32| {
			let playback = Playback { time: frame(at), actions: actions.clone(), ..Default::default() };
			let resolved = playback.resolve(document).unwrap();
			drawn_scene(&resolved, document)
		};
		// the opacity of a ForceField's shield, or of its rings
		let opacity = |scene: &Scene, field: &str, system: &str| -> Option<f32> {
			let emitter = scene.particles.iter().find(|emitter| emitter.path.ends_with(&format!("{field}#{system}")))?;
			Some(emitter.transparency.iter().map(|key| 1.0 - key.1).fold(0.0f32, f32::max))
		};
		// hidden while out and while not Visible
		let scene = scene_at(&mut document, 30);
		assert!(opacity(&scene, "RefField", "glow").is_some() && opacity(&scene, "BackField", "glow").is_none() && opacity(&scene, "VisField", "glow").is_none());
		// (frames after it was shown, the shield's and the rings' root of light as shares of the other field's)
		let recorded = [
			(13u32, 0.033f32, 0.001f32),
			(21, 0.120, 0.007),
			(26, 0.181, 0.048),
			(29, 0.217, 0.100),
			(32, 0.252, 0.180),
			(35, 0.296, 0.257),
			(38, 0.341, 0.382),
			(41, 0.378, 0.539),
			(45, 0.434, 0.711),
			(51, 0.502, 0.923),
			(57, 0.580, 1.0),
			(68, 0.699, 1.0),
			(71, 0.736, 1.0),
			(87, 0.895, 1.0),
			(112, 1.0, 1.0),
		];
		for (frames, shield, rings) in recorded {
			let scene = scene_at(&mut document, 50 + frames);
			for field in ["BackField", "VisField"] {
				for (system, want, near) in [("glow", shield, 0.036), ("inner", shield, 0.036), ("rings", rings, 0.06), ("pink", rings, 0.06), ("stars", rings, 0.06)] {
					let share = opacity(&scene, field, system).unwrap_or(0.0) / opacity(&scene, "RefField", system).unwrap();
					assert!((share - want).abs() < near, "{field}'s {system} {frames} frames after it was shown: {share}, the client's {want}");
				}
			}
		}
		// the explosions' particles' ages: Once from frame 120, Again from 140 (gone at 130, out)
		let ages = |scene: &Scene, name: &str| -> Vec<f32> { scene.particles.iter().filter(|emitter| emitter.path.contains(&format!("{name}#"))).flat_map(|emitter| emitter.births.iter().flat_map(|births| births.iter()).map(move |birth| emitter.age(birth))).collect() };
		let scene = scene_at(&mut document, 130);
		assert!(ages(&scene, "Once").iter().any(|age| (age - frame(10)).abs() < 1e-3), "{:?}", ages(&scene, "Once"));
		assert!(ages(&scene, "Again").is_empty(), "{:?}", ages(&scene, "Again"));
		let scene = scene_at(&mut document, 150);
		let again = ages(&scene, "Again");
		assert!(!again.is_empty() && again.iter().all(|age| *age <= frame(10) + 1e-3), "{again:?}");
	}

	/// A particle is drawn while its age is under its Lifetime, an age reaching it gone; frozen, a spawning
	/// clock exactly at the Lifetime keeps it (a Roblox client on its exact 60-frames-a-second clock,
	/// fixtures/playback-timing.luau "alive" and "edges": running Rate 60 emitters of 3, 4.002, 6, 2.4, 4.5
	/// and 7.5 frames' Lifetime draw ages 0-2, 0-3, 0-5, 0-2, 0-4 and 0-7; ones emitted and frozen 3 and 6
	/// frames later draw at 2 and 5 frames old, frozen a frame later none)
	#[test]
	fn particles_draw_while_their_age_is_under_their_lifetime() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		// (name, Lifetime, how many ages a client draws: 0 to this less 1)
		let lives: [(&str, f32, u32); 6] = [("3", 0.05, 3), ("4", 0.0667, 4), ("6", 0.1, 6), ("2_4", 0.04, 3), ("4_5", 0.075, 5), ("7_5", 0.125, 8)];
		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Part".into(), ..PartSpec::default() });
		for (name, life, _) in lives {
			model.child(part, InstanceBuilder::new("ParticleEmitter").with_name(format!("Run{name}")).with_property("Rate", 60.0f32).with_property("Lifetime", NumberRange::new(life, life)));
			model.child(part, InstanceBuilder::new("ParticleEmitter").with_name(format!("Burst{name}")).with_property("Rate", 0.0f32).with_property("Lifetime", NumberRange::new(life, life)));
		}
		let mut document = model.into_document();
		let frame = |index: u32| index as f32 / 60.0;
		let drawn = |document: &mut Document, playback: &Playback, name: &str| -> Vec<u32> {
			let resolved = playback.resolve(document).unwrap();
			let scene = drawn_scene(&resolved, document);
			let emitter = scene.particles.iter().find(|emitter| emitter.path.ends_with(&format!(".{name}"))).unwrap();
			let mut ages: Vec<u32> = crate::render::particles::simulate(emitter).iter().map(|particle| (particle.age * 60.0).round() as u32).collect();
			ages.sort_unstable();
			ages
		};
		let running = Playback { time: frame(600), ..Default::default() };
		for (name, life, ages) in lives {
			assert_eq!(drawn(&mut document, &running, &format!("Run{name}")), (0..ages).collect::<Vec<u32>>(), "Rate 60, Lifetime {life}");
		}
		// whole-frame Lifetimes frozen on their last frame and on the one after
		for (name, _, frames) in [lives[0], lives[2]] {
			let target = format!("Fx.Part.Burst{name}");
			for (frozen, ages) in [(frames, vec![frames - 1]), (frames + 1, vec![])] {
				let actions = vec![
					Action { at: frame(120), target: target.clone(), emit: Some(Emit::Count(1)), ..Default::default() },
					Action { at: frame(120 + frozen), target: target.clone(), time_scale: Some(0.0), ..Default::default() },
				];
				let playback = Playback { time: frame(120 + frozen + 10), actions, ..Default::default() };
				assert_eq!(drawn(&mut document, &playback, &format!("Burst{name}")), ages, "{frames} frames' Lifetime frozen {frozen} frames after its emission");
			}
		}
	}

	#[test]
	fn events_wait_for_the_next_frame() {
		let frames = [0.0, 0.016, 0.033, 0.05];
		assert_eq!(quantize(&frames, 0.02), 0.033);
		assert_eq!(quantize(&frames, 0.016), 0.016);
		// a TimeScale set in a frame governs that frame's step, from the frame before
		assert_eq!(quantize_step(&frames, 0.02), 0.016);
		assert_eq!(frame_times(None, 0.05, 0.0).len(), 4);
		assert_eq!(frame_times(None, 0.05, 0.05)[0], -3.0 / 60.0);
	}

	#[test]
	fn a_live_view_taken_on_through_new_turns_is_the_view_made_anew() {
		let base = Timeline {
			time_scale: vec![(-0.1, 0.5), (0.3, 1.0), (1.2, 0.25), (2.5, 2.0)],
			spawn_scale: vec![(0.35, 0.75), (2.0, 1.5)],
			emits: vec![Burst::at(0.5, 3), Burst::at(2.55, 1)],
			..Timeline::default()
		};
		let bare = Timeline::default();
		let grid: Vec<f32> = (0..600).map(|frame| frame as f32 / 60.0).collect();
		// a view's turns as a live scene scans them: the first from the start of time, then where it changed
		let view: Vec<(f32, f32)> = std::iter::once((f32::NEG_INFINITY, 1.0)).chain((1..40).map(|turn| (2.6 + turn as f32 * 0.137, ((turn + 1) % 2) as f32))).collect();
		for base in [&base, &bare] {
			for start in [0.0f32, -0.05, -1.5] {
				for split in [1, 2, 7, 39] {
					let mut timeline = Timeline::watched(base, &view[..split], &grid, None, start);
					let mut at = split;
					// taken on a few turns at a time, as frames come
					for step in [1, 3, 5, 40] {
						let to = (at + step).min(view.len());
						if at == to {
							break;
						}
						assert!(timeline.watch_extends(base, &view[at..to], start));
						timeline.seen.extend(&view[at..to]);
						at = to;
						assert_eq!(format!("{timeline:?}"), format!("{:?}", Timeline::watched(base, &view[..at], &grid, None, start)), "start {start}, split {split}, at {at}");
					}
				}
			}
		}
		// turns not after every time it holds are worked out anew
		let timeline = Timeline::watched(&base, &view[..1], &grid, None, 0.0);
		assert!(!timeline.watch_extends(&base, &[(2.0, 0.0)], 0.0));
		assert!(!timeline.watch_extends(&base, &[(3.0, 0.0), (3.0, 1.0)], 0.0));
		assert!(!timeline.watch_extends(&base, &[(3.0, 0.0)], -0.05));
		assert!(!timeline.watch_extends(&base, &[], 0.0));
		// and those that end a time away in which it was told to emit, or its TimeScale changed
		let away = [(f32::NEG_INFINITY, 1.0), (3.0, 0.0)];
		for changed in [Timeline { emits: vec![Burst::at(3.5, 2)], ..base.clone() }, Timeline { time_scale: vec![(3.5, 0.0)], ..base.clone() }] {
			assert!(!Timeline::watched(&changed, &away, &grid, None, 0.0).watch_extends(&changed, &[(4.0, 1.0)], 0.0));
		}
		assert!(Timeline::watched(&base, &away, &grid, None, 0.0).watch_extends(&base, &[(4.0, 1.0)], 0.0));
	}

	#[test]
	fn a_burst_told_out_of_view_waits_and_a_timescale_set_there_counts_for_all_of_it() {
		let grid: Vec<f32> = (0..=40).map(|frame| frame as f32 * 0.25).collect();
		let base = Timeline { time_scale: vec![(0.0, 1.0), (3.0, 0.5), (6.0, 0.0)], emits: [0.5, 2.5, 6.5, 9.5].map(|at| Burst::at(at, 1)).to_vec(), clears: vec![6.75], ..Timeline::default() };
		// out of view from the frame at 2.25 to the one at 4.25, from 6.25 to 7.25 and from 9.25 on
		let view = [(f32::NEG_INFINITY, 1.0), (2.0, 0.0), (4.0, 1.0), (6.0, 0.0), (7.0, 1.0), (9.0, 0.0)];
		let watched = Timeline::watched(&base, &view, &grid, None, 0.0);
		assert_eq!(watched.emits.iter().map(|burst| (burst.at, burst.count)).collect::<Vec<_>>(), [(0.5, 1), (4.25, 1), (7.25, 0)]);
		assert_eq!(watched.time_scale, [(0.0, 1.0), (2.0, 0.5), (6.0, 0.0)]);
		assert_eq!([0.0, 2.0, 4.0, 5.0, 8.0].map(|at| watched.particle_time(0.0, at)), [0.0, 2.0, 3.0, 3.5, 4.0]);
		assert_eq!([1.9, 2.0, 3.9, 4.0, 6.5, 7.0, 9.5].map(|at| watched.runs(at)), [true, false, false, true, false, true, false]);
	}

	/// What came of an Emit out of the view stays once the turns it waited through are let go of, wherever that cuts them: given as the emitter
	/// came back, taken by a Clear of a later frame, or not there as it still waits; one told in a Clear's own frame after it is given.
	#[test]
	fn a_burst_that_waited_out_of_view_stays_given_without_its_turns() {
		let grid: Vec<f32> = (0..=40).map(|frame| frame as f32 * 0.25).collect();
		let start = -0.5f32;
		let base = Timeline {
			time_scale: vec![(start, 1.0), (2.75, 0.5), (3.25, 0.75), (6.0, 0.25), (6.5, 1.5), (8.0, 0.8)],
			spawn_scale: vec![(start, 1.0), (3.0, 2.0), (6.5, 0.5)],
			emits: [0.5, 2.5, 3.0, 6.5, 6.75, 9.5].iter().zip(1..).map(|(&at, count)| Burst::at(at, count)).collect(),
			clears: vec![2.5, 6.75],
			..Timeline::default()
		}
		.with_curves(start);
		// (out of view from the frame at 2.25 to the one at 4.25, from 6.25 to 7.25 and from 9.25 on)
		let view = [(f32::NEG_INFINITY, 1.0), (2.0, 0.0), (4.0, 1.0), (6.0, 0.0), (7.0, 1.0), (9.0, 0.0)];
		let whole = Timeline::watched(&base, &view, &grid, None, start);
		let emits = |timeline: &Timeline| timeline.emits.iter().map(|burst| (burst.at, burst.count)).collect::<Vec<_>>();
		assert_eq!(emits(&whole), [(0.5, 1), (4.25, 2), (4.25, 3), (7.25, 0), (7.25, 5)]);
		let read = [0.5f32, 1.75, 4.25, 5.0];
		// (cut once, and twice more from there)
		for first in 0..grid.len() {
			for (second, third) in (first..grid.len()).step_by(3).flat_map(|second| (second..grid.len()).step_by(5).map(move |third| (second, third))) {
				let (mut kept, mut seen) = (base.clone(), whole.clone());
				for cut in [grid[first], grid[second], grid[third]] {
					let folded = seen.fold_watched(&kept, cut, &read);
					kept.fold(cut, &read, &base.emits);
					seen = Timeline::watched(&kept, &view, &grid, Some(&folded), start);
					let note = format!("cut at {}, then {} and {}, at {cut}", grid[first], grid[second], grid[third]);
					assert_eq!(emits(&seen), emits(&whole), "{note}");
					for t in read.into_iter().chain(whole.emits.iter().map(|burst| burst.at)).filter(|&t| t < cut).chain((0..80).map(|i| cut + i as f32 * 0.13)) {
						let clocks = |timeline: &Timeline| [timeline.particle_time(start, t), timeline.spawn_time(start, t)].map(f32::to_bits);
						assert_eq!(clocks(&seen), clocks(&whole), "{note}: {t}");
						assert!(t < cut || seen.runs(t) == whole.runs(t), "{note}: {t}");
					}
				}
			}
		}
	}

	#[test]
	fn a_timeline_that_let_go_of_its_past_has_the_clocks_it_had() {
		let start = -0.4f32;
		let scale = |i: usize| (i * 7 % 11) as f32 / 10.0;
		let at = |i: usize| i as f32 * 0.017;
		// (a TimeScale set in a frame counts from the one before)
		let events = |range: std::ops::Range<usize>| {
			let enabled = range.clone().map(|i| (at(i), i % 3 != 0)).collect::<Vec<_>>();
			let time_scale = range.clone().map(|i| (at(i.saturating_sub(1)), scale(i))).collect::<Vec<_>>();
			(enabled, time_scale, range.map(|i| (at(i), scale(i))).collect::<Vec<_>>())
		};
		let of = |end: usize| {
			let (enabled, mut time_scale, mut spawn_scale) = events(0..end);
			time_scale.insert(0, (start, 0.3));
			spawn_scale.insert(0, (start, 0.3));
			Timeline { enabled, time_scale, spawn_scale, ..Default::default() }.with_curves(start)
		};
		let view: Vec<(f32, f32)> = std::iter::once((f32::NEG_INFINITY, 1.0)).chain((1..60).map(|turn| (turn as f32 * 0.151, (turn % 2) as f32))).collect();
		let grid: Vec<f32> = (0..720).map(|frame| frame as f32 / 60.0).collect();
		let read: Vec<f32> = [0, 3, 4, 90, 211, 298].map(at).into_iter().chain([-0.2, 1.2345]).collect();
		let same = |a: &Timeline, b: &Timeline, cut: f32, note: &str| {
			for t in read.iter().copied().chain((0..700).map(|i| cut + i as f32 * 0.013)) {
				assert_eq!([a.particle_time(start, t), a.spawn_time(start, t)].map(f32::to_bits), [b.particle_time(start, t), b.spawn_time(start, t)].map(f32::to_bits), "{note} at {t}");
				assert!(t < cut || a.enabled_at(t) == b.enabled_at(t), "{note} at {t}");
			}
			assert!(a.same_clocks_before(b, 100.0) && b.same_clocks_before(a, 100.0), "{note}");
		};
		let (mut kept, mut seen) = (of(300), Timeline::watched(&of(300), &view, &grid, None, start));
		// twice, the second time from the first, with what comes after put behind it
		for (cut, from, end) in [(at(299), 300, 420), (at(414), 420, 500)] {
			kept.fold(cut, &read, &[]);
			let folded = seen.fold_watched(&kept, cut, &read);
			assert!(kept.time_scale.len() < 12 && kept.time_curve.knots.len() < 20 && kept.enabled.len() < 12, "{kept:?}");
			let (whole, was) = (of(end), kept.lens());
			let (enabled, time_scale, spawn_scale) = events(from..end);
			kept.enabled.extend(enabled);
			kept.time_scale.extend(time_scale);
			kept.spawn_scale.extend(spawn_scale);
			let anew = kept.clone().with_curves(start);
			assert!(kept.extend_curves(was, start));
			assert_eq!(kept, anew);
			same(&kept, &whole, cut, "its own");
			seen = Timeline::watched(&kept, &view, &grid, Some(&folded), start);
			same(&seen, &Timeline::watched(&whole, &view, &grid, None, start), cut, "seen");
		}
	}

	#[test]
	fn fast_curve_channel_and_incremental_scans_match_fresh_resolution() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Matrix3, NumberRange, Vector3};

		// 1) ScaleCurve::at is bit-for-bit identical to Timeline::integral across prewarm, knots, and duplicates.
		let scales = vec![(-1.0, 0.5), (0.0, 1.0), (0.5, 0.25), (0.5, 2.0), (1.25, 0.0), (2.0, 1.5), (3.5, 0.75)];
		for start in [0.0f32, -0.5, -1.5] {
			let curve = ScaleCurve::from_scales(&scales, start);
			for step in -40..=260 {
				let t = step as f32 * 0.02;
				assert_eq!(curve.at(t).to_bits(), Timeline::integral(&scales, start, t).to_bits(), "start={start} t={t}");
			}
		}

		// 2) Pre-resolved keyframe and event channels match naive tween_at and fresh resolution.
		let tween = Tween {
			target: "Fx.Part".into(),
			property: "Transparency".into(),
			keys: vec![
				TweenKey { at: 1.0, value: serde_json::json!(0.8), easing: Some("Quad".into()), direction: Some("Out".into()) },
				TweenKey { at: 0.0, value: serde_json::json!(0.0), easing: None, direction: None },
				TweenKey { at: 0.4, value: serde_json::json!(0.3), easing: Some("Linear".into()), direction: None },
			],
			..Default::default()
		};
		let mut key_channel = Channel { referent: Ref::none(), property: "Transparency", alias: None, integer_id: false, brick_color: false, initial: Some(serde_json::json!(0.0)), events: Vec::new(), keyframes: vec![std::sync::Arc::new(tween.clone())], sorted_keyframes: Vec::new(), states: Vec::new(), done: 0, tweens: false };
		key_channel.finalize(&[]);
		for step in -2..=24 {
			let t = step as f32 * 0.05;
			assert_eq!(key_channel.at(t), tween_at(&tween, t, Some(&serde_json::json!(0.0))), "keyframe channel at t={t}");
		}

		// 3) Incremental RateScan (including disabled-span skipping), TrailScan, BeamScan, and watched_timeline
		//    stepped across sparse moments match fresh single-moment resolution on every birth, trail point, and beam offset.
		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Mover".into(), size: Vec3::splat(2.0), ..PartSpec::default() });
		let a0 = model.child(part, InstanceBuilder::new("Attachment").with_name("A0").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.5, 0.0), Matrix3::identity())));
		let a1 = model.child(part, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", CFrame::new(Vector3::new(0.0, -0.5, 0.0), Matrix3::identity())));
		model.child(part, InstanceBuilder::new("ParticleEmitter").with_name("Stream").with_property("Enabled", false).with_property("Rate", 30.0f32).with_property("Lifetime", NumberRange::new(0.8, 0.8)));
		model.child(part, InstanceBuilder::new("ParticleEmitter").with_name("Idle").with_property("Enabled", false).with_property("Rate", 40.0f32).with_property("Lifetime", NumberRange::new(1.0, 1.0)));
		model.child(part, InstanceBuilder::new("Trail").with_name("Ribbon").with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1)).with_property("Enabled", true).with_property("Lifetime", 0.6f32).with_property("MinLength", 0.1f32));
		model.child(part, InstanceBuilder::new("Beam").with_name("Arc").with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1)).with_property("Enabled", true).with_property("TextureSpeed", 1.5f32));
		let mut doc_inc = model.into_document();
		let mut doc_fresh = doc_inc.copy();

		let keys: Vec<MotionKey> = (0..=240).map(|i| {
			let t = i as f32 / 60.0;
			MotionKey { at: t, cframe: vec![(t * 2.0).sin() * 6.0, 2.0, (t * 1.5).cos() * 4.0], ..Default::default() }
		}).collect();
		let playback = Playback {
			actions: vec![
				Action { at: 0.5, target: "Fx.Mover.Stream".into(), enabled: Some(true), ..Default::default() },
				Action { at: 1.5, target: "Fx.Mover.Stream".into(), enabled: Some(false), ..Default::default() },
				Action { at: 2.8, target: "Fx.Mover.Stream".into(), enabled: Some(true), ..Default::default() },
				Action { at: 1.0, target: "Fx.Mover.Stream".into(), time_scale: Some(0.5), ..Default::default() },
				Action { at: 2.0, target: "Fx.Mover.Stream".into(), time_scale: Some(1.0), ..Default::default() },
				Action { at: 1.2, target: "Fx.Mover.Arc".into(), enabled: Some(false), ..Default::default() },
				Action { at: 2.1, target: "Fx.Mover.Arc".into(), enabled: Some(true), ..Default::default() },
				Action { at: 2.2, target: "Fx.Mover.Arc".into(), set: [("TextureSpeed".into(), serde_json::json!(2.75))].into_iter().collect(), ..Default::default() },
				Action { at: 1.8, target: "Fx.Mover.Ribbon".into(), clear: true, ..Default::default() },
			],
			motion: vec![Motion { target: "Fx.Mover".into(), keys, ..Default::default() }],
			viewer: vec![
				ViewerKey { at: 0.0, cframe: [0.0, 4.0, 25.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 60.0, aspect: 16.0 / 9.0 },
				ViewerKey { at: 1.0, cframe: [0.0, 4.0, 25.0, -1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -1.0], fov: 60.0, aspect: 16.0 / 9.0 },
				ViewerKey { at: 2.0, cframe: [0.0, 4.0, 25.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 60.0, aspect: 16.0 / 9.0 },
			],
			..Default::default()
		};

		let mut resolved = playback.resolve_at(&doc_inc, 0.0).unwrap();
		let mut total_substeps = 0u64;
		for &t in &[0.0f32, 0.4, 1.0, 1.65, 2.5, 3.3, 3.95] {
			assert!(resolved.at(t));
			let undo_inc = resolved.apply_state(&mut doc_inc).unwrap();
			let mut scene_inc = crate::scene::extract::extract(&doc_inc);
			let hstats = resolved.apply_history_timed(&doc_inc, &mut scene_inc);
			total_substeps += hstats.particle_substeps;
			undo_inc.restore(&mut doc_inc);

			let fresh = playback.resolve_at(&doc_fresh, t).unwrap();
			let scene_fresh = drawn_scene(&fresh, &mut doc_fresh);

			assert_eq!(scene_inc.particles.len(), scene_fresh.particles.len(), "t={t}");
			for (a, b) in scene_inc.particles.iter().zip(&scene_fresh.particles) {
				assert_eq!(a.births, b.births, "emitter {} births mismatch at t={t}", a.path);
			}
			assert_eq!(scene_inc.beams.len(), scene_fresh.beams.len());
			for (a, b) in scene_inc.beams.iter().zip(&scene_fresh.beams) {
				assert_eq!(a.texture_offset.to_bits(), b.texture_offset.to_bits(), "beam {} offset mismatch at t={t}", a.path);
			}
			assert_eq!(scene_inc.trails.len(), scene_fresh.trails.len());
			for (a, b) in scene_inc.trails.iter().zip(&scene_fresh.trails) {
				assert_eq!(a.points.len(), b.points.len(), "trail {} point count mismatch at t={t}", a.path);
				assert_eq!(a.dropped_length.to_bits(), b.dropped_length.to_bits(), "trail dropped_length mismatch at t={t}");
				for (pa, pb) in a.points.iter().zip(&b.points) {
					assert_eq!(pa.time.to_bits(), pb.time.to_bits());
					assert_eq!(pa.starts_strip, pb.starts_strip);
					assert_eq!(pa.position0.to_array().map(f32::to_bits), pb.position0.to_array().map(f32::to_bits), "trail point0 mismatch at t={t}: {pa:?} vs {pb:?}");
					assert_eq!(pa.position1.to_array().map(f32::to_bits), pb.position1.to_array().map(f32::to_bits), "trail point1 mismatch at t={t}: {pa:?} vs {pb:?}");
				}
			}
		}
		// Idle emitter is never enabled -> 0 substeps; Stream skips [0, 0.5) and [1.5, 2.8) -> well below 2 * 240.
		assert!(total_substeps > 0 && total_substeps < 200, "disabled spans must be fast-skipped (got {total_substeps} substeps)");
	}

	/// A recording's times are rounded, up for the first frame: what a frame sets changes in it alone.
	#[test]
	fn what_a_recorded_frame_sets_changes_in_that_frame_alone() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;

		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
		let dust = model.child(arm, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 5.0f32));
		let document = model.into_document();
		let set = |at: f32| Action { at, target: "Fx.Arm.Dust".into(), set: [("Rate".into(), serde_json::json!(10.0))].into(), ..Default::default() };
		let playback = Playback { frames: Some(vec![0.0, 0.01667, 0.03333, 0.05]), actions: vec![set(0.01667), set(0.03333)], ..Default::default() };
		for (frame, changed) in [(1.0f32, vec![dust]), (2.0, vec![]), (3.0, vec![])] {
			let resolved = playback.resolve_at(&document, frame / 60.0).unwrap();
			assert_eq!(resolved.changed_since((frame - 1.0) / 60.0).into_iter().collect::<Vec<_>>(), changed, "frame {frame}");
		}
	}

	#[test]
	fn recorded_changes_compare_final_references_and_scale_at_the_drawn_frames() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use serde_json::json;

		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
		let dust = model.child(arm, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("TimeScale", 1.0f32));
		let a = model.child(arm, InstanceBuilder::new("Attachment").with_name("A"));
		let b = model.child(arm, InstanceBuilder::new("Attachment").with_name("B"));
		let beam = model.child(arm, InstanceBuilder::new("Beam").with_name("Beam").with_property("Attachment1", a));
		let gui = model.child(arm, InstanceBuilder::new("BillboardGui").with_name("Label").with_property("Adornee", arm));
		let mut document = model.into_document();
		let frames = [0.0, 0.01667, 0.03333, 0.05, 0.06667];
		let scale = |at, value| Action { at, target: "Fx.Arm.Dust".into(), time_scale: Some(value), ..Default::default() };
		let mut playback = Playback { frames: Some(frames.to_vec()), ..Default::default() };
		for (at, value, tip, adornee) in [
			(frames[1], 0.5, "Fx.Arm.B", json!(null)),
			(frames[2], 0.5, "Fx.Arm.B", json!(null)),
			(frames[3], 1.0, "Fx.Arm.A", json!("Fx.Arm")),
		] {
			playback.actions.extend([
				scale(at, value),
				Action { at, target: "Fx.Arm.Beam".into(), set: [("Attachment1".into(), json!(tip))].into(), ..Default::default() },
				Action { at, target: "Fx.Arm.Label".into(), set: [("Adornee".into(), adornee)].into(), ..Default::default() },
			]);
		}
		playback.actions.extend([scale(frames[4], 0.25), scale(frames[4], 1.0)]);
		let refs = |doc: &Document| (props::reference(doc.dom.get_by_ref(beam).unwrap(), "Attachment1"), props::reference(doc.dom.get_by_ref(gui).unwrap(), "Adornee"));
		let mut resolved = playback.resolve_at(&document, 0.0).unwrap();
		for frame in [1, 2, 3, 4, 1] {
			let time = frame as f32 / 60.0;
			assert!(resolved.at(time));
			let undo = resolved.apply_state(&mut document).unwrap();
			assert_eq!(refs(&document), if frame <= 2 { (Some(b), None) } else { (Some(a), Some(arm)) });
			undo.restore(&mut document);
			assert_eq!(refs(&document), (Some(a), Some(arm)));
			let expected = if matches!(frame, 1 | 3) { [dust, beam, gui].into() } else { Default::default() };
			assert_eq!(resolved.changed_since((frame - 1) as f32 / 60.0), expected, "frame {frame}");
			if frame == 3 {
				assert!(resolved.changed_since(0.0).is_empty());
			}
		}
	}

	#[test]
	fn recorded_changes_use_the_write_clock_even_while_an_emitter_is_detached() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;

		let mut model = ModelBuilder::new("Fx");
		let arm = model.part(&PartSpec { name: "Arm".into(), ..Default::default() });
		let dust = model.child(arm, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("TimeScale", 1.0f32));
		let mut document = model.into_document();
		let action = |at| Action { at, target: "Fx.Arm.Dust".into(), ..Default::default() };
		let mut playback = Playback { frames: Some(vec![0.0]), actions: vec![Action { parent: Some(String::new()), ..action(0.0) }], ..Default::default() };
		let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, 0.0, true, true).unwrap();
		for (from, next, changed) in [
			(0.0, Action { time_scale: Some(0.5), ..action(0.01667) }, true),
			(0.01667, Action { parent: Some("Fx.Arm".into()), ..action(0.03333) }, false),
			(0.03333, Action { time_scale: Some(1.0), ..action(0.05) }, true),
		] {
			let at = next.at;
			playback.frames.as_mut().unwrap().push(at);
			playback.actions.push(next);
			overlay.switch_to_file(&mut document);
			let fresh = playback.resolve_at(&document, at).unwrap();
			let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
			assert_eq!(grown.anew, None);
			overlay.switch_to_applied(&mut document);
			live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
			for resolved in [&fresh, live.resolved()] {
				assert_eq!(resolved.changed_since(from), if changed { [dust].into() } else { Default::default() }, "at {at}");
			}
		}
		overlay.switch_to_file(&mut document);
		assert_eq!(document.dom.get_by_ref(dust).unwrap().parent(), arm);
	}

	#[test]
	fn a_window_of_drawn_frames_keeps_the_past_and_defers_to_a_recording() {
		let mut playback = Playback { prewarm: 0.1, ..Default::default() };
		playback.supply_frames(&[0.03333, 0.03333, 0.2]);
		let expected = [0.0f32, 1.0 / 60.0, 0.03333, 0.2];
		assert_eq!(playback.frames.as_deref(), Some(expected.as_slice()));
		let warmed = frame_times(playback.frames.as_deref(), 0.2, playback.prewarm);
		assert_eq!(warmed[0], -0.1);
		assert_eq!(&warmed[6..], &expected);
		assert_eq!(update_before(playback.frames.as_deref(), 0.1), 0.03333);
		assert_eq!(quantize(&warmed, 0.1), 0.2);
		playback.supply_frames(&[0.0, 0.1]);
		assert_eq!(playback.frames.as_deref(), Some(expected.as_slice()));
	}

	/// `frame_times` sorts unsorted user-provided `Playback::frames` and drops non-finite values so
	/// downstream binary searches (`quantize`, `partition_point`) never see unsorted timestamps.
	#[test]
	fn frame_times_sorts_and_filters_non_finite_recorded_frames() {
		let unsorted = vec![0.5f32, f32::NAN, 0.1, f32::INFINITY, 0.0, f32::NEG_INFINITY, 0.25, 2.0];
		let grid = frame_times(Some(&unsorted), 1.0, 0.0);
		assert_eq!(grid, vec![0.0, 0.1, 0.25, 0.5]);
		assert!(grid.windows(2).all(|w| w[0] <= w[1]));

		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;

		let mut model = ModelBuilder::new("UnsortedFrames");
		let part = model.part(&PartSpec { name: "Part".into(), size: Vec3::splat(2.0), ..Default::default() });
		model.child(part, InstanceBuilder::new("ParticleEmitter").with_name("E").with_property("Enabled", false).with_property("Rate", 30.0f32).with_property("Lifetime", NumberRange::new(1.0, 1.0)));
		let mut doc_a = model.into_document();
		let mut doc_b = doc_a.copy();
		let action = Action { at: 0.12, target: "UnsortedFrames.Part.E".into(), enabled: Some(true), ..Default::default() };
		let pb_unsorted = Playback { time: 0.4, frames: Some(vec![0.5, f32::NAN, 0.25, 0.0, 0.1, f32::INFINITY]), actions: vec![action.clone()], ..Default::default() };
		let pb_sorted = Playback { time: 0.4, frames: Some(vec![0.0, 0.1, 0.25, 0.5]), actions: vec![action], ..Default::default() };

		let ra = pb_unsorted.resolve(&doc_a).unwrap();
		let sa = drawn_scene(&ra, &mut doc_a);

		let rb = pb_sorted.resolve(&doc_b).unwrap();
		let sb = drawn_scene(&rb, &mut doc_b);

		assert_eq!(sa, sb);
	}

	/// Moving trails near `MinLength` must render byte-identical PNGs whether the target moment is
	/// stepped densely (60 fps), sparsely (4 fps), alone, or inside a full `video::run_with` clip.
	#[test]
	fn moving_trail_renders_identical_png_bytes_dense_sparse_alone_and_in_clip() {
		use crate::render::camera::CameraSpec;
		use crate::render::{Background, Renderer, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Variant;

		let dir = std::env::temp_dir().join(format!("r-object-trail-exact-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();

		let mut model = ModelBuilder::new("TrailExact");
		let mover = model.part(&PartSpec { name: "Mover".into(), size: Vec3::splat(0.5), ..Default::default() });
		let a0 = model.child(mover, InstanceBuilder::new("Attachment").with_name("A0").with_property("CFrame", Variant::CFrame(cframe(Affine3A::from_translation(Vec3::new(0.0, -1.0, 0.0))))));
		let a1 = model.child(mover, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", Variant::CFrame(cframe(Affine3A::from_translation(Vec3::new(0.0, 1.0, 0.0))))));
		// MinLength = 0.5 with a speed of 30 studs/s -> ~0.5000 studs per 60 Hz frame, maximizing
		// sensitivity to any ULP drift from reusing an earlier moment's `pose(T1)^-1 * cframe0(T1)`.
		model.child(
			mover,
			InstanceBuilder::new("Trail")
				.with_name("Ribbon")
				.with_property("Attachment0", Variant::Ref(a0))
				.with_property("Attachment1", Variant::Ref(a1))
				.with_property("Enabled", true)
				.with_property("Lifetime", 0.6f32)
				.with_property("MinLength", 0.5f32),
		);
		let rbxm = dir.join("trail.rbxm");
		std::fs::write(&rbxm, model.to_rbxm().unwrap()).unwrap();
		let doc_base = model.into_document();

		// Motion with translation + rotation across 60 Hz steps hovering right at MinLength = 0.5.
		let mut keys = Vec::new();
		for step in 0..=60 {
			let t = step as f32 / 60.0;
			let angle = t * 2.3;
			let rot = glam::Quat::from_euler(glam::EulerRot::YXZ, angle, angle * 0.4, angle * 0.2);
			let cf = Affine3A::from_rotation_translation(rot, Vec3::new(-10.0 + 30.0 * t, (t * 4.0).sin() * 0.5, (t * 3.0).cos() * 0.5));
			let m = cf.matrix3;
			let tr = cf.translation;
			keys.push(MotionKey {
				at: t,
				cframe: vec![tr.x, tr.y, tr.z, m.x_axis.x, m.y_axis.x, m.z_axis.x, m.x_axis.y, m.y_axis.y, m.z_axis.y, m.x_axis.z, m.y_axis.z, m.z_axis.z],
				easing: None,
				direction: None,
			});
		}
		let playback = Playback {
			motion: vec![Motion { target: "TrailExact.Mover".into(), keys, ..Default::default() }],
			..Default::default()
		};

		let target_t = 0.75f32;
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&dir) });
		let renderer = Renderer::new(gpu, assets).expect("a renderer");
		let view = ViewRequest {
			width: 96,
			height: 64,
			msaa: 1,
			bloom: false,
			background: Background::Color([0.05, 0.05, 0.08]),
			camera: CameraSpec::LookAt { eye: [4.0, 2.0, 18.0], target: [4.0, 0.0, 0.0], fov: 50.0 },
			..Default::default()
		};

		let encode_scene_png = |scene: &Scene, name: &str| -> Vec<u8> {
			let (images, _) = renderer.render(scene, std::slice::from_ref(&view)).unwrap();
			let file = dir.join(format!("{name}.png"));
			crate::output::write_png(&file, images[0].width, images[0].height, &images[0].rgba, true).unwrap();
			std::fs::read(&file).unwrap()
		};

		// 1. Alone (fresh resolve at t = 0.75)
		let mut doc_alone = doc_base.copy();
		let r_alone = playback.resolve_at(&doc_alone, target_t).unwrap();
		let s_alone = drawn_scene(&r_alone, &mut doc_alone);
		assert!(s_alone.trails[0].points.len() >= 5, "trail should have multiple active points");
		let png_alone = encode_scene_png(&s_alone, "alone");

		// 2. Dense 60 fps sequential stepping via `at()` — must hit the TrailScan cache on every
		//    subsequent frame (1 full scan from 0 on frame 0, O(N) total grid frames scanned, not O(N^2)).
		let mut doc_dense = doc_base.copy();
		let mut r_dense = playback.resolve_at(&doc_dense, 0.0).unwrap();
		let mut s_dense = Scene::default();
		for frame in 0..=45 {
			let t = frame as f32 / 60.0;
			assert!(r_dense.at(t));
			let s = drawn_scene(&r_dense, &mut doc_dense);
			if frame == 45 {
				s_dense = s;
			}
		}
		let full_scans = r_dense.trail_full_scans.load(std::sync::atomic::Ordering::Relaxed);
		let frames_scanned = r_dense.trail_frames_scanned.load(std::sync::atomic::Ordering::Relaxed);
		assert_eq!(full_scans, 1, "moving trail at 60 fps must hit TrailScan cache on every frame after frame 0 (saw {full_scans} full rescans)");
		assert_eq!(frames_scanned, 46, "moving trail over 46 60-Hz frames must scan each grid frame once (O(N), not O(N^2)); scanned {frames_scanned}");
		assert_eq!(s_dense.trails[0].points.len(), s_alone.trails[0].points.len());
		let png_dense = encode_scene_png(&s_dense, "dense");

		// 3. Sparse 4 fps sequential stepping via `at()`
		let mut doc_sparse = doc_base.copy();
		let mut r_sparse = playback.resolve_at(&doc_sparse, 0.0).unwrap();
		let mut s_sparse = Scene::default();
		for &t in &[0.0f32, 0.25, 0.5, target_t] {
			assert!(r_sparse.at(t));
			let u = r_sparse.apply_state(&mut doc_sparse).unwrap();
			let mut s = crate::scene::extract::extract(&doc_sparse);
			r_sparse.apply_history(&doc_sparse, &mut s);
			u.restore(&mut doc_sparse);
			s_sparse = s;
		}
		let png_sparse = encode_scene_png(&s_sparse, "sparse");

		// 4. Full `video::run_with` clip at 20 fps (frame 15 is t = 0.75)
		let scenes = crate::job::SceneCache::default();
		let clip_out = dir.join("clip");
		let clip_job = crate::video::VideoJob {
			input: rbxm.display().to_string(),
			select: None,
			out: Some(clip_out.clone()),
			view: view.clone(),
			name: "front".into(),
			playback: Some(playback.clone()),
			playback_file: None,
			playback_overlay: None,
			start: 0.0,
			duration: 0.8,
			fps: 20.0,
			speed: 1.0,
			times: None,
			orbit: 0.0,
			format: crate::video::VideoFormat::Png,
			sheet: 0,
			materials_from: None,
			lighting_from: None,
			map: None,
			frame: None,
			focus: None,
			ffmpeg: None,
			camera_track: None,
			keep_default_camera: false,
			sheet_first: false,
			copies: Vec::new(),
			relative_to: None,
			nvenc: None,
		};
		crate::video::run_with(&renderer, &scenes, &clip_job, None, None).unwrap();
		let png_clip = std::fs::read(clip_out.join("frames").join("0015.png")).unwrap();

		assert_eq!(png_dense, png_alone, "dense 60 fps trail PNG must match alone byte-for-byte");
		assert_eq!(png_sparse, png_alone, "sparse 4 fps trail PNG must match alone byte-for-byte");
		assert_eq!(png_clip, png_alone, "full video clip trail PNG must match alone byte-for-byte");

		let _ = std::fs::remove_dir_all(&dir);
	}

	/// A trail's kept history lets go of the points that expired but for the few Roblox still keeps, and its
	/// frames stay the ones a moment resolved alone has: the same points and the same dropped length, bit for
	/// bit, with MinLength and without, while Lifetime shrinks, and once it grows past the one the history was
	/// cut for (the history is then made again from the first frame).
	#[test]
	fn a_trail_s_history_keeps_no_expired_points() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Variant;

		for min_length in [0.0f32, 0.1] {
			let mut model = ModelBuilder::new("TrailHistory");
			let mover = model.part(&PartSpec { name: "Mover".into(), size: Vec3::splat(0.5), ..Default::default() });
			let attachment = |model: &mut ModelBuilder, name: &str, y: f32| model.child(mover, InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", Variant::CFrame(cframe(Affine3A::from_translation(Vec3::new(0.0, y, 0.0))))));
			let (a0, a1) = (attachment(&mut model, "A0", -1.0), attachment(&mut model, "A1", 1.0));
			let trail = model.child(
				mover,
				InstanceBuilder::new("Trail")
					.with_name("Ribbon")
					.with_property("Attachment0", Variant::Ref(a0))
					.with_property("Attachment1", Variant::Ref(a1))
					.with_property("Enabled", true)
					.with_property("Lifetime", 0.2f32)
					.with_property("MinLength", min_length),
			);
			let doc_base = model.into_document();
			// two seconds along a wavy line, 20 studs a second: a point a frame
			let keys = (0..=120)
				.map(|step| {
					let t = step as f32 / 60.0;
					MotionKey { at: t, cframe: vec![-20.0 + 20.0 * t, (t * 4.0).sin(), (t * 3.0).cos(), 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], easing: None, direction: None }
				})
				.collect();
			let playback = Playback { motion: vec![Motion { target: "TrailHistory.Mover".into(), keys, ..Default::default() }], ..Default::default() };
			let with_lifetime = |document: &mut Document, lifetime: f32| {
				document.dom.get_by_ref_mut(trail).unwrap().properties.insert(rbx_dom_weak::ustr("Lifetime"), Variant::Float32(lifetime));
			};
			// the trail at a moment resolved alone
			let alone = |time: f32, lifetime: f32| {
				let mut document = doc_base.copy();
				with_lifetime(&mut document, lifetime);
				let resolved = playback.resolve_at(&document, time).unwrap();
				let undo = resolved.apply_state(&mut document).unwrap();
				let mut scene = crate::scene::extract::extract(&document);
				resolved.apply_history(&document, &mut scene);
				undo.restore(&mut document);
				scene.trails.remove(0)
			};
			let mut document = doc_base.copy();
			let mut resolved = playback.resolve_at(&document, 0.0).unwrap();
			let (mut most_kept, mut most_live, mut made) = (0, 0, 0);
			for frame in 0..=120 {
				let time = frame as f32 / 60.0;
				// Lifetime shrinks, then grows past what the history was cut for
				let lifetime = match frame {
					0..=59 => 0.2,
					60..=89 => 0.1,
					_ => 0.5,
				};
				with_lifetime(&mut document, lifetime);
				assert!(resolved.at(time));
				let undo = resolved.apply_state(&mut document).unwrap();
				let mut scene = crate::scene::extract::extract(&document);
				resolved.apply_history(&document, &mut scene);
				undo.restore(&mut document);
				let (stepped, alone) = (&scene.trails[0], alone(time, lifetime));
				assert_eq!(stepped.points, alone.points, "the trail's points at {time} (Lifetime {lifetime}, MinLength {min_length})");
				assert_eq!(stepped.dropped_length.to_bits(), alone.dropped_length.to_bits(), "the trail's dropped length at {time}: {} and {} alone", stepped.dropped_length, alone.dropped_length);
				// (while Lifetime shrank, one resolved alone had the short one all along)
				if !(60..90).contains(&frame) {
					assert_eq!(stepped.expired, alone.expired, "the expired points still kept at {time}");
				}
				let kept = resolved.trails.lock().get(&trail).map_or(0, |scan| scan.points.len());
				assert!(kept <= stepped.points.len() + TRAIL_HELD, "{kept} points kept at {time} for a trail of {}", stepped.points.len());
				(most_kept, most_live) = (most_kept.max(kept), most_live.max(stepped.points.len()));
				made = made.max(frame + 1);
			}
			assert!(most_live >= 20 && most_kept <= most_live + TRAIL_HELD && most_kept < made / 2, "MinLength {min_length}: {most_kept} points kept at most, {most_live} drawn at most, {made} frames");
			assert!(resolved.trails.lock().get(&trail).is_some_and(|scan| scan.dropped > 0.0 && scan.cut_for == 0.5), "the history was cut for the Lifetime it ended with");
			assert_eq!(resolved.trail_full_scans.load(std::sync::atomic::Ordering::Relaxed), 2, "the history is made once, and once more when Lifetime grew past the one it was cut for");
		}
	}

	/// Flying swords (Lifetime 0.28, MinLength 0, 60 frames a second), 64 trails that client 0.751 drew until the box of their
	/// last 17 to 26 points was out of the view: the expired ones stay until there are ten, then all go. By the 17 drawn alone 7 of
	/// 36 moments a pass had the client's count, so 36 of 36.
	#[test]
	fn a_trail_keeps_its_expired_points_until_there_are_ten() {
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Variant;
		let mut model = ModelBuilder::new("Sword");
		let blade = model.part(&PartSpec { name: "Blade".into(), size: Vec3::splat(0.5), ..Default::default() });
		let ends = [-1.0f32, 1.0].map(|y| model.child(blade, InstanceBuilder::new("Attachment").with_property("CFrame", Variant::CFrame(cframe(Affine3A::from_translation(Vec3::new(0.0, y, 0.0)))))));
		let ribbon = InstanceBuilder::new("Trail").with_property("Attachment0", Variant::Ref(ends[0])).with_property("Attachment1", Variant::Ref(ends[1]));
		model.child(blade, ribbon.with_property("Lifetime", 0.28f32).with_property("MinLength", 0.0f32));
		let mut document = model.into_document();
		// a second along x, a stud a frame
		let key = |at: f32, x: f32| MotionKey { at, cframe: vec![x, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], easing: None, direction: None };
		let playback = Playback { motion: vec![Motion { target: "Sword.Blade".into(), keys: (0..=60).map(|frame| key(frame as f32 / 60.0, frame as f32)).collect(), ..Default::default() }], ..Default::default() };
		for frame in 0..=60usize {
			let resolved = playback.resolve_at(&document, frame as f32 / 60.0).unwrap();
			let scene = drawn_scene(&resolved, &mut document);
			let trail = &scene.trails[0];
			// (what lies up to 16 frames back is 0.267 s old at most; ten more expire in as many frames, then none is left)
			let held = frame.saturating_sub(16) % TRAIL_HELD;
			assert_eq!(trail.points.len(), (frame + 1).min(17), "points drawn at frame {frame}");
			let Some((low, high)) = trail.expired else {
				assert_eq!(held, 0, "none kept at frame {frame}");
				continue;
			};
			let from = (frame - 16 - held) as f32;
			assert!(held > 0 && (low - Vec3::new(from, -1.0, 0.0)).length() < 1e-2 && (high - Vec3::new((frame - 17) as f32, 1.0, 0.0)).length() < 1e-2, "frame {frame}: {held} kept, {low} to {high}");
		}
	}

	/// An emitter is in the view by its settings of each frame, whichever moment is drawn: the effects of a sun in a game's cutscene,
	/// 0.3 of their size when they were first drawn, had grown to 1.5 as the camera turned to them, and client 0.751 drew some 280
	/// triangles more than by the box of the small ones.
	#[test]
	fn an_emitter_is_in_the_view_by_its_size_of_the_frame() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;
		let mut model = ModelBuilder::new("Sun");
		let part = model.part(&PartSpec { name: "Core".into(), size: Vec3::splat(0.2), ..Default::default() });
		let still = NumberRange::new(0.0, 0.0);
		model.child(part, InstanceBuilder::new("ParticleEmitter").with_name("Glow").with_property("Rate", 60.0f32).with_property("Lifetime", NumberRange::new(0.5, 0.5)).with_property("Speed", still));
		let mut document = model.into_document();
		// 30 studs before the camera and 5 to the left of it, whose view reaches 2.6 to that side
		let viewer = vec![ViewerKey { at: 0.0, cframe: [5.0, 0.0, 30.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 10.0, aspect: 1.0 }];
		let mut particles = |sizes: [f32; 2]| -> usize {
			let set = |at: f32, size: f32| Action { at, target: "Sun.Core.Glow".into(), set: [("Size".into(), serde_json::json!([[0.0, size, 0.0], [1.0, size, 0.0]]))].into(), ..Default::default() };
			let playback = Playback { time: 1.2, actions: vec![set(0.0, sizes[0]), set(1.0, sizes[1])], viewer: viewer.clone(), ..Default::default() };
			let resolved = playback.resolve(&document).unwrap();
			let scene = drawn_scene(&resolved, &mut document);
			crate::render::particles::simulate(&scene.particles[0]).len()
		};
		// half a second's particles at 1.2 s: those of 0.7 to 1 s, then those since
		let (shrunk, grown) = (particles([10.0, 0.1]), particles([0.1, 10.0]));
		assert!((16..=20).contains(&shrunk), "large until 1 s: {shrunk}");
		assert!((10..=14).contains(&grown), "large from 1 s on: {grown}");
		assert_eq!(particles([0.1, 0.1]), 0);
		assert!((28..=31).contains(&particles([10.0, 10.0])));
	}

	/// Where a trail's texture lies comes from the recorded changes alone: a moment resolved alone has the same points and places in
	/// the image, bit for bit, as one that a clip comes to frame by frame, or by fewer frames, its history let go of on the way.
	#[test]
	fn a_changed_trail_s_texture_lies_the_same_alone_and_in_a_clip() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Enum;
		use serde_json::json;

		let set = |at: f32, name: &str, value: serde_json::Value| Action { at: at / 60.0, target: "Docs.Mover.Ribbon".into(), set: [(name.to_string(), value)].into_iter().collect(), ..Default::default() };
		let switch = |at: f32, on: bool| Action { at: at / 60.0, target: "Docs.Mover.Ribbon".into(), enabled: Some(on), ..Default::default() };
		// the TextureMode in the file, whether it is laid otherwise than the points say at the end, and what changes at which frame
		let changes: [(u32, bool, Vec<Action>); 9] = [
			(2, false, vec![switch(20.0, false), switch(30.0, true), switch(70.0, false), switch(75.0, true)]),
			(2, false, vec![set(20.0, "TextureLength", json!(1.0)), set(40.0, "TextureMode", json!(2))]),
			(2, true, vec![set(20.0, "TextureLength", json!(0.5)), switch(35.0, false), set(40.0, "TextureLength", json!(2.0)), switch(50.0, true), set(77.0, "TextureLength", json!(0.7))]),
			(0, true, vec![set(33.0, "TextureMode", json!(2)), set(50.0, "TextureMode", json!(1)), switch(60.0, false), set(62.0, "TextureMode", json!(2)), switch(66.0, true)]),
			(1, true, vec![set(10.0, "MaxLength", json!(1.5)), set(30.0, "TextureMode", json!(0)), set(82.0, "TextureMode", json!(2))]),
			// points a short Lifetime or MaxLength let go of are not there again in the Stretch that Static takes over
			(0, true, vec![set(20.0, "Lifetime", json!(0.1)), set(40.0, "Lifetime", json!(0.4)), set(60.0, "TextureMode", json!(2)), set(61.0, "Lifetime", json!(0.1))]),
			(2, false, vec![set(20.0, "TextureLength", json!(0.5)), Action { at: 0.5, target: "Docs.Mover.Ribbon".into(), clear: true, ..Default::default() }]),
			(0, true, vec![set(20.0, "MaxLength", json!(0.8)), set(58.0, "MaxLength", json!(0)), set(60.0, "TextureMode", json!(2)), set(72.0, "TextureLength", json!(0.4))]),
			(2, true, vec![set(15.0, "Lifetime", json!(0.1)), set(17.0, "TextureLength", json!(0)), set(30.0, "Lifetime", json!(2)), set(60.0, "TextureLength", json!(1.3))]),
		];
		for (case, (mode, laid, actions)) in changes.into_iter().enumerate() {
			for min_length in [0.0f32, 0.1, 0.7] {
				let mut model = ModelBuilder::new("Docs");
				let mover = model.part(&PartSpec { name: "Mover".into(), ..Default::default() });
				let ends = ["End0", "End1"].map(|name| model.child(mover, InstanceBuilder::new("Attachment").with_name(name)));
				let builder = InstanceBuilder::new("Trail").with_name("Ribbon").with_property("Lifetime", 0.3f32).with_property("MinLength", min_length);
				let trail = model.child(mover, builder.with_property("TextureLength", 1.0f32).with_property("TextureMode", Enum::from_u32(mode)));
				model.set(trail, "Attachment0", ends[0]);
				model.set(trail, "Attachment1", ends[1]);
				// ends that go different ways, and rest for a while
				let motion = ends.iter().enumerate().map(|(end, _)| {
					let keys = (0..=90).map(|frame| {
						let t = (if frame < 44 { frame } else { frame.max(56) - 12 }) as f32 / 60.0;
						MotionKey { at: frame as f32 / 60.0, cframe: vec![9.0 * t, (t * (4.0 + end as f32)).sin() + end as f32, 0.0], ..Default::default() }
					});
					Motion { target: format!("Docs.Mover.End{end}"), keys: keys.collect(), ..Default::default() }
				});
				let playback = Playback { motion: motion.collect(), actions: actions.clone(), ..Default::default() };
				let mut document = model.into_document();
				let still = document.copy();
				let mut drawn = |resolved: &super::Resolved<'_>| drawn_scene(resolved, &mut document).trails.remove(0);
				// (also halfway between two frames)
				let alone: Vec<_> = (0..=180).map(|moment| drawn(&playback.resolve_at(&still, moment as f32 / 120.0).unwrap())).collect();
				for step in [1, 7, 29] {
					let mut resolved = playback.resolve_at(&still, 0.0).unwrap();
					for moment in (0..=180).step_by(step) {
						assert!(resolved.at(moment as f32 / 120.0));
						assert_eq!(drawn(&resolved), alone[moment], "case {case}, MinLength {min_length}, {moment}/120 s, each {step}. moment");
					}
				}
				assert_eq!(alone[180].laid.places(&alone[180].points).is_some(), laid, "case {case}");
			}
		}
	}

	/// A Trail that goes 8 studs a second, with a Lifetime of 0.5 s, a TextureLength as given and a TextureMode of `mode`, changed by
	/// `changes` (when, what, to what), on `frames`.
	fn changed_ribbon(mode: u32, texture_length: f32, frames: &[f32], changes: &[(f32, &str, f32)]) -> (crate::scene::load::Document, Playback) {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		let mut model = ModelBuilder::new("Docs");
		let mover = model.part(&PartSpec { name: "Mover".into(), ..Default::default() });
		let ends = ["End0", "End1"].map(|name| model.child(mover, InstanceBuilder::new("Attachment").with_name(name)));
		let builder = InstanceBuilder::new("Trail").with_name("Ribbon").with_property("Lifetime", 0.5f32).with_property("MinLength", 0.0f32);
		let trail = model.child(mover, builder.with_property("TextureLength", texture_length).with_property("TextureMode", rbx_dom_weak::types::Enum::from_u32(mode)));
		model.set(trail, "Attachment0", ends[0]);
		model.set(trail, "Attachment1", ends[1]);
		let motion = (0..2).map(|end| {
			let keys = frames.iter().map(|&at| MotionKey { at, cframe: vec![8.0 * at, end as f32, 0.0], easing: Some("Linear".into()), ..Default::default() });
			Motion { target: format!("Docs.Mover.End{end}"), keys: keys.collect(), ..Default::default() }
		});
		let actions = changes.iter().map(|&(at, name, value)| Action { at, target: "Docs.Mover.Ribbon".into(), set: [(name.to_string(), serde_json::json!(value))].into_iter().collect(), ..Default::default() });
		let playback = Playback { motion: motion.collect(), actions: actions.collect(), frames: Some(frames.to_vec()), ..Default::default() };
		(model.into_document(), playback)
	}

	/// What is drawn between two frames that lie further apart than others lets go of no point that a change at the later one still
	/// lays the texture from.
	#[test]
	fn a_changed_trail_s_texture_lies_the_same_alone_and_in_a_clip_on_uneven_frames() {
		let frames = [0.0, 0.125, 0.25, 0.375, 0.6875, 0.75, 1.125, 1.15625];
		for changes in [&[(0.6875, "TextureMode", 2.0)][..], &[(0.6875, "TextureMode", 2.0), (0.75, "TextureMode", 0.0), (1.125, "TextureMode", 2.0)], &[(0.375, "Lifetime", 0.25), (0.6875, "Lifetime", 2.0), (0.75, "TextureMode", 2.0)]] {
			let (mut document, playback) = changed_ribbon(0, 1.0, &frames, changes);
			let still = document.copy();
			let mut drawn = |resolved: &super::Resolved<'_>| drawn_scene(resolved, &mut document).trails.remove(0);
			let alone: Vec<_> = (0..=40).map(|moment| drawn(&playback.resolve_at(&still, moment as f32 / 32.0).unwrap())).collect();
			for step in [1, 3] {
				let mut resolved = playback.resolve_at(&still, 0.0).unwrap();
				for moment in (0..=40).step_by(step) {
					assert!(resolved.at(moment as f32 / 32.0));
					assert_eq!(drawn(&resolved), alone[moment], "{changes:?}, {moment}/32 s, each {step}. moment");
				}
			}
		}
	}

	/// A trail that is Stretch and Static by turns lays it anew at each frame: of a long recording only what is out is kept and read.
	#[test]
	fn a_trail_that_changes_at_each_frame_keeps_only_what_is_out() {
		let frames: Vec<f32> = (0..1200).map(|frame| frame as f32 / 60.0).collect();
		let changes: Vec<_> = frames.iter().enumerate().skip(1).map(|(index, &at)| (at, "TextureMode", (index % 2 * 2) as f32)).collect();
		let (mut document, playback) = changed_ribbon(0, 1.0, &frames, &changes);
		let still = document.copy();
		let resolved = playback.resolve_at(&still, frames[1199]).unwrap();
		let trail = &drawn_scene(&resolved, &mut document).trails[0];
		assert!(trail.laid.places(&trail.points).is_some());
		let kept: Vec<usize> = resolved.trails.lock().values().map(|scan| scan.points.len()).collect();
		assert!(kept.len() == 1 && kept[0] <= 32, "{kept:?} points of 1200 kept, Lifetime 0.5 s");
	}

	/// However close together a recording's frames lie, each goes through [`MOST_POINTS`] of a trail at most for what cuts it, for what
	/// that moves up and for a texture laid anew, before the first change and after it. The oldest points over them go for good, the
	/// same in a moment drawn alone and in a clip.
	#[test]
	fn a_changed_trail_goes_through_so_many_points_a_frame_at_most() {
		use crate::scene::trails::MOST_POINTS;
		for count in [2_000usize, 20_000] {
			let frames: Vec<f32> = (0..count).map(|frame| frame as f32 / count as f32).collect();
			let turns = frames.iter().enumerate().skip(1).map(|(index, &at)| (at, "TextureMode", (index % 2 * 2) as f32)).collect();
			let lives = frames.iter().enumerate().skip(1).map(|(index, &at)| (at, "Lifetime", 0.6 + (index % 2) as f32)).collect();
			// one late change, one early, Stretch and Static by turns, and a Lifetime of 1.6 and 0.6 s by turns: how many times the most points a frame goes through
			for (changes, most) in [(vec![(0.9, "TextureLength", 0.5)], 1.0), (vec![(0.1, "TextureLength", 0.5)], 2.0), (turns, 2.5), (lives, 3.0)] {
				let (mut document, playback) = changed_ribbon(2, 1.0, &frames, &changes);
				let trail = document.dom.descendants().find(|instance| instance.class == "Trail").unwrap().referent();
				// (12,000 of 20,000 points are out at once)
				for (name, value) in [("Lifetime", 0.6f32), ("MaxLength", 1e9)] {
					document.dom.get_by_ref_mut(trail).unwrap().properties.insert(name.into(), rbx_dom_weak::types::Variant::Float32(value));
				}
				let still = document.copy();
				let mut drawn = |resolved: &super::Resolved<'_>| drawn_scene(resolved, &mut document).trails.remove(0);
				let resolved = playback.resolve_at(&still, frames[count - 1]).unwrap();
				let alone = drawn(&resolved);
				let visited = resolved.trail_points_visited.load(std::sync::atomic::Ordering::Relaxed) as f64 / count as f64;
				assert!(visited > 0.0 && visited <= most * MOST_POINTS as f64, "{count} frames, {} changes: {visited} points a frame", changes.len());
				assert_eq!(alone.points.len(), if count > MOST_POINTS { MOST_POINTS + 1 } else { 1_201 }, "{count} frames, {} changes", changes.len());
				let mut clip = playback.resolve_at(&still, 0.0).unwrap();
				for moment in [count / 2, count * 9 / 10, count - 1] {
					assert!(clip.at(frames[moment]));
					let stepped = drawn(&clip);
					assert!(stepped == if moment == count - 1 { alone.clone() } else { drawn(&playback.resolve_at(&still, frames[moment]).unwrap()) }, "{count} frames, {} changes: frame {moment} in a clip", changes.len());
					// (what is drawn before the first change can't depend on whether it comes: all that is out)
					assert!(changes[0].0 < 0.5 || moment != count / 2 || stepped.points.len() > count / 2, "{} points before the change", stepped.points.len());
				}
			}
		}
	}

	/// Whatever Lifetime changes to, and however late some of it comes, a Trail's points have the time left that each of them would have
	/// that kept it for itself. (Changes by chance, in 64ths of a second, which add up without rounding.)
	#[test]
	fn a_trail_s_points_live_as_if_each_kept_the_time_it_has_left() {
		use crate::scene::trails::{Lay, Laying, TrailPoint};
		let mut seed = 1u32;
		let mut chance = |most: usize| {
			seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
			(seed >> 16) as usize % most
		};
		let at = |frame: usize| frame as f32 / 64.0;
		let (mut compared, mut cut) = (0, 0);
		for run in 0..60 {
			let often = 1 + run % 4;
			let mut lifetimes: Vec<f32> = Vec::new();
			let (mut lay, mut points, mut dropped) = (Lay::default(), Vec::new(), 0.0);
			// when the point of each frame came or was last cut, and the Lifetime it goes by since
			let mut own: Vec<(f32, f32)> = Vec::new();
			let step = |own: &mut Vec<(f32, f32)>, time: f32, lifetime: f32| {
				for (since, life) in own.iter_mut().filter(|(since, life)| *life - (time - *since) > lifetime) {
					(*since, *life) = (time, lifetime);
				}
				own.push((time, lifetime));
			};
			for frame in 0..300 {
				let life = if frame == 0 || chance(often) == 0 { at(1 + chance(256)) } else { lifetimes[frame - 1] };
				lifetimes.push(life);
				if frame > 2 && chance(6) == 0 {
					let first = frame - 1 - chance((frame - 1).min(40));
					for (late, lifetime) in lifetimes.iter_mut().enumerate().take(frame).skip(first) {
						if late == first || chance(3) == 0 {
							*lifetime = at(1 + chance(256));
						}
					}
					let frames: Vec<f32> = (first..frame).map(at).collect();
					lay.late(&mut points, None, &mut dropped, &frames, None, (|time| lifetimes[(time * 64.0) as usize], |_| false));
					own.clear();
					(0..frame).for_each(|frame| step(&mut own, at(frame), lifetimes[frame]));
				}
				let now = Laying { mode: 0, texture_length: 1.0, lifetime: life, max_length: 0.0 };
				lay.frame(&mut points, &mut None, &mut dropped, at(frame), now);
				points.push(TrailPoint { time: at(frame), position0: Vec3::ZERO, position1: Vec3::Y, starts_strip: frame == 0 });
				step(&mut own, at(frame), life);
				// (what went by before a longer Lifetime came late stays gone)
				let lives = lay.lives_at(&points, at(frame), now);
				for (index, point) in points.iter().enumerate().skip(lay.released) {
					let (since, left) = own[(point.time * 64.0) as usize];
					let seen = (lives.over(index, point, at(frame), life), lives.drawn(point, at(frame), life));
					assert_eq!(seen, (at(frame) - since > left, (since + left - life).min(at(frame))), "run {run}, frame {frame}, the point of {} s", point.time);
					(compared, cut) = (compared + 1, cut + usize::from(since > point.time));
				}
			}
		}
		assert!(compared > 100_000 && cut > compared / 4, "{compared} compared, {cut} cut");
	}

	/// Where MaxLength cuts a point in the frame that lets go of the ten before it, the last of those is known still: how far the cut one was from
	/// it tells from when on the Trail can be read again.
	#[test]
	fn the_tenth_expired_point_is_known_where_max_length_cuts_the_next_in_its_frame() {
		use crate::scene::trails::{Lay, Laying, TrailPoint};
		let (mut lay, mut points, mut dropped) = (Lay::default(), Vec::new(), 0.0);
		for frame in 0..=20 {
			let now = Laying { mode: 2, texture_length: if frame == 0 { 1.0 } else { 2.0 }, lifetime: 10.5 / 64.0, max_length: if frame == 20 { 8.5 } else { 0.0 } };
			lay.frame(&mut points, &mut None, &mut dropped, frame as f32 / 64.0, now);
			points.push(TrailPoint { time: frame as f32 / 64.0, position0: Vec3::X * frame as f32, position1: Vec3::X * frame as f32, starts_strip: frame == 0 });
		}
		lay.settle(&mut points, &mut dropped);
		assert_eq!((lay.ends(&points)[0].map(|point| point.time * 64.0), lay.held.len(), lay.knows_step(&points)), (Some(10.0), 0, true));
	}

	/// A Trail that rests, or is off, keeps its first point, and with it each change of its TextureLength since: they go with the longest time a
	/// point can live, too.
	#[test]
	fn a_resting_trail_keeps_no_change_of_its_texture_length_for_longer_than_a_point_lives() {
		for (count, off) in [(2_000usize, false), (2_000, true), (20_000, false), (20_000, true)] {
			// (over 40 seconds)
			let frames: Vec<f32> = (0..=count).map(|frame| 40.0 * frame as f32 / count as f32).collect();
			let mut changes: Vec<_> = frames.iter().enumerate().skip(1).map(|(index, &at)| (at, "TextureLength", 1.0 + (index % 2) as f32)).collect();
			if off {
				changes.insert(0, (frames[1], "Enabled", 0.0));
			}
			let (mut document, mut playback) = changed_ribbon(2, 1.0, &frames, &changes);
			for key in playback.motion.iter_mut().flat_map(|motion| &mut motion.keys) {
				key.cframe[0] = 0.0;
			}
			if off {
				let switch = &mut playback.actions[0];
				switch.set.clear();
				switch.enabled = Some(false);
			}
			let mut clip = playback.resolve_at(&document.copy(), 0.0).unwrap();
			for (moment, least) in [(count / 4, count / 4 - 2), (count / 2, count / 2 - 2), (count, count / 2 - 2)] {
				assert!(clip.at(frames[moment]));
				drawn_scene(&clip, &mut document);
				let kept = clip.trail_changes_kept.load(std::sync::atomic::Ordering::Relaxed);
				assert!((least..=count / 2 + 2).contains(&kept), "{count} frames, off {off}: {kept} changes kept at frame {moment}");
			}
		}
	}

	/// A Trail that rests keeps its first point, and with it each change of its Lifetime since. A frame goes through a few of these, however
	/// many there are: where none cuts the point again, where each does, and where one does that stands for all before it. Once the Lifetime
	/// stays as it is, the changes go with the longest time a point can live, 20 seconds.
	#[test]
	fn a_resting_trail_goes_through_few_changes_of_its_lifetime_a_frame() {
		for count in [2_000usize, 20_000] {
			// (the changes within a second, then 25 seconds at 60 frames a second)
			let frames: Vec<f32> = (0..count).map(|frame| frame as f32 / count as f32).chain((0..=1_500).map(|frame| 1.0 + frame as f32 / 60.0)).collect();
			let turns = |frame: usize| 2.0 + (frame % 2) as f32;
			let shorter = |frame: usize| 3.0 - 2.0 * frame as f32 / count as f32;
			let kinds: [(&str, &dyn Fn(usize) -> f32); 3] = [("2 and 3 s by turns", &turns), ("shorter each time", &shorter), ("by turns, then shorter each time", &|frame| if frame < count / 2 { turns(frame) } else { shorter(frame) - 0.5 })];
			for (kind, lifetime) in kinds {
				let mut changes: Vec<_> = frames[..count].iter().enumerate().skip(1).map(|(index, &at)| (at, "Lifetime", lifetime(index))).collect();
				// (a clip steps on to ten seconds after the last action)
				changes.push((26.0, "LightInfluence", 1.0));
				let (mut document, mut playback) = changed_ribbon(2, 1.0, &frames, &changes);
				for key in playback.motion.iter_mut().flat_map(|motion| &mut motion.keys) {
					key.cframe[0] = 0.0;
				}
				let trail = document.dom.descendants().find(|instance| instance.class == "Trail").unwrap().referent();
				document.dom.get_by_ref_mut(trail).unwrap().properties.insert("Lifetime".into(), rbx_dom_weak::types::Variant::Float32(3.0));
				let still = document.copy();
				let mut read = |clip: &super::Resolved<'_>| {
					drawn_scene(clip, &mut document);
					clip.trail_points_visited.load(std::sync::atomic::Ordering::Relaxed)
				};
				let alone = read(&playback.resolve_at(&still, frames[count - 1]).unwrap());
				let mut clip = playback.resolve_at(&still, 0.0).unwrap();
				let stepped = [count / 2, count / 2 + 1, count - 2, count - 1].map(|moment| {
					assert!(clip.at(frames[moment]));
					read(&clip)
				});
				for visited in [alone, stepped[3]] {
					assert!(visited >= 2 * (count - 2) && visited <= 5 * count, "{count} frames, {kind}: {} points and changes a frame", visited as f64 / count as f64);
				}
				assert!(stepped[3] - stepped[2] <= 5, "{count} frames, {kind}: {} points and changes in the last", stepped[3] - stepped[2]);
				let kept = |clip: &super::Resolved<'_>| clip.trail_changes_kept.load(std::sync::atomic::Ordering::Relaxed);
				// (the first may be none)
				assert!(kept(&clip) >= count - 2, "{count} frames, {kind}: {} changes kept", kept(&clip));
				for (seconds, most) in [(10usize, count - 1), (20, 0), (25, 0)] {
					let moment = count + seconds * 60;
					assert!(clip.at(frames[moment]));
					let visited = read(&clip);
					assert!(kept(&clip) <= most && (most == 0 || kept(&clip) > 0), "{count} frames, {kind}: {} changes kept {seconds} seconds after the last", kept(&clip));
					// (each change once more as it goes, and the point)
					assert!(visited - stepped[3] <= 2 * count + 5 * seconds * 60, "{count} frames, {kind}: {} points and changes in the {seconds} seconds after the last", visited - stepped[3]);
				}
				let alone = playback.resolve_at(&still, frames[count + 1_500]).unwrap();
				read(&alone);
				assert_eq!(kept(&alone), 0, "{count} frames, {kind}");
			}
		}
	}

	/// The first change of Lifetime lets go of what is over the most points there can be after it, once: of 12,000 that are out it goes
	/// through the 7,000 that go and, like each change after it, a few times through the ones that stay.
	#[test]
	fn the_first_lifetime_of_a_long_trail_goes_through_its_past_once() {
		use crate::scene::trails::MOST_POINTS;
		let frames: Vec<f32> = (0..20_000).map(|frame| frame as f32 / 20_000.0).collect();
		let changes: Vec<_> = (18_000..18_020).map(|frame| (frames[frame], "Lifetime", 1.6 - (frame % 2) as f32)).collect();
		let (mut document, playback) = changed_ribbon(2, 1.0, &frames, &changes);
		let trail = document.dom.descendants().find(|instance| instance.class == "Trail").unwrap().referent();
		document.dom.get_by_ref_mut(trail).unwrap().properties.insert("Lifetime".into(), rbx_dom_weak::types::Variant::Float32(0.6));
		let still = document.copy();
		let mut clip = playback.resolve_at(&still, frames[17_990]).unwrap();
		let mut drawn = |clip: &super::Resolved<'_>| (drawn_scene(clip, &mut document).trails.remove(0).points.len(), clip.trail_points_visited.load(std::sync::atomic::Ordering::Relaxed));
		let mut last = drawn(&clip);
		assert!(last.0 > 11_990, "{}", last.0);
		let mut pruned = Vec::new();
		for (frame, &time) in frames.iter().enumerate().take(18_020).skip(17_991) {
			assert!(clip.at(time));
			let now = drawn(&clip);
			let visited = now.1 - last.1;
			// (a change counts from a frame or two before it on where they are this close; until then a step of a clip lets go of the ones
			// that expired in it, which moves the others up)
			if now.0 > 11_990 {
				assert!(visited <= last.0 + 10, "frame {frame}: {visited} points gone through of {}", last.0);
			} else {
				assert_eq!(now.0, MOST_POINTS + 1, "frame {frame}");
				let gone = if last.0 > 11_990 { last.0 - now.0 } else { 0 };
				if gone > 0 {
					pruned.push(gone);
				}
				assert!(visited >= gone && visited - gone <= 3 * MOST_POINTS + 10, "frame {frame}: {visited} points gone through, {gone} of them let go");
				// (three times through those that stay leaves no room for the ones let go not to be counted)
				assert!(gone == 0 || visited >= gone + 3 * (MOST_POINTS - 10), "frame {frame}: {visited} points gone through, with the {gone} let go");
			}
			last = now;
		}
		assert!(pruned.len() == 1 && pruned[0] > 6_900, "{pruned:?}");
	}

	/// Which of the steps a point came at are out in each frame of 60 a second, in a clip, where a Trail's Lifetime of 20 s changes so.
	fn steps_out(changes: &[(usize, f32)], moments: std::ops::Range<usize>) -> Vec<Vec<usize>> {
		let frames: Vec<f32> = (0..200).map(|frame| frame as f32 / 60.0).collect();
		let changes: Vec<_> = changes.iter().map(|&(frame, lifetime)| (frames[frame], "Lifetime", lifetime)).collect();
		let (mut document, playback) = changed_ribbon(0, 1.0, &frames, &changes);
		let trail = document.dom.descendants().find(|instance| instance.class == "Trail").unwrap().referent();
		document.dom.get_by_ref_mut(trail).unwrap().properties.insert("Lifetime".into(), rbx_dom_weak::types::Variant::Float32(20.0));
		let still = document.copy();
		let mut clip = playback.resolve_at(&still, 0.0).unwrap();
		moments.map(|moment| {
			assert!(clip.at(frames[moment]));
			let trail = drawn_scene(&clip, &mut document).trails.remove(0);
			// (none that is out looks older than it can be)
			assert!(trail.points.iter().all(|point| (0.0..=trail.lifetime + 1e-5).contains(&(trail.time - point.time))), "frame {moment}");
			trail.points.iter().map(|point| (point.position0.x * 60.0 / 8.0).round() as usize).collect()
		}).collect()
	}

	/// A longer Lifetime leaves the frame alone that a point goes in, also where a shorter one cut it to a whole number of frames before and
	/// it has no time left but for rounding.
	#[test]
	fn a_longer_lifetime_leaves_the_frame_a_point_goes_in() {
		let mut wrong = Vec::new();
		// (cut to 0.4 s at 0.6 s: they are there at 1 s for the last time)
		for (cut, frames_left) in (30..48).flat_map(|cut| [6usize, 9, 24, 31].map(|left| (cut, left))) {
			let lifetime = frames_left as f32 / 60.0;
			let moments = cut + 1..cut + frames_left + 4;
			let old = |out: Vec<Vec<usize>>| -> Vec<usize> { out.into_iter().map(|out| out.into_iter().filter(|&step| step < cut).count()).collect() };
			let left = old(steps_out(&[(cut, lifetime)], moments.clone()));
			assert_eq!((left[0], left[frames_left - 2], left[left.len() - 1]), (cut, cut, 0), "cut to {frames_left} frames at {cut}");
			for longer in [vec![(cut + 4, lifetime + 0.1)], vec![(cut + 1, 20.0)], vec![(cut + 2, lifetime + 0.05), (cut + 3, lifetime + 0.3), (cut + 5, 7.0)]] {
				let raised = old(steps_out(&[&[(cut, lifetime)], &longer[..]].concat(), moments.clone()));
				if raised != left {
					wrong.push(format!("cut to {frames_left} frames at {cut}, then {longer:?}: {raised:?} instead of {left:?}"));
				}
			}
		}
		assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
		let [kept, raised] = [&[(36, 0.4)][..], &[(36, 0.4), (45, 0.5)]].map(|changes| steps_out(changes, 60..62));
		assert!(kept[0].contains(&0) && raised[0].contains(&0), "still there at 1 s");
		assert!(!kept[1].contains(&0) && !raised[1].contains(&0), "and gone a frame later");
	}

	/// Points that a short Lifetime lets go of all at once: those out when it was set have that much left from there on, however old.
	#[test]
	fn a_shorter_lifetime_lets_go_of_what_is_out_after_its_time() {
		let out: Vec<_> = steps_out(&[(19, 0.1)], 18..27).iter().map(Vec::len).collect();
		assert_eq!(out[0], 19);
		// (all 20 are there for a tenth of a second more, and then those of the last tenth are)
		assert_eq!(out[6], 25);
		assert!((6..=8).contains(&out[8]), "{out:?}");
	}

	/// Between two frames a Trail reaches its attachments, also while a tween takes more off its Lifetime than the time that goes by.
	#[test]
	fn a_trail_reaches_its_attachments_while_its_lifetime_shrinks() {
		let frames: Vec<f32> = (0..60).map(|frame| frame as f32 / 60.0).collect();
		let head = |tweened: bool, time: f32| {
			let (mut document, mut playback) = changed_ribbon(0, 1.0, &frames, &[]);
			if tweened {
				playback.tweens = vec![Tween { target: "Docs.Mover.Ribbon".into(), property: "Lifetime".into(), to: Some(serde_json::json!(2.0)), at: 0.1, duration: 0.5, easing: Some("Linear".into()), ..Default::default() }];
			}
			let trail = document.dom.descendants().find(|instance| instance.class == "Trail").unwrap().referent();
			document.dom.get_by_ref_mut(trail).unwrap().properties.insert("Lifetime".into(), rbx_dom_weak::types::Variant::Float32(20.0));
			let still = document.copy();
			drawn_scene(&playback.resolve_at(&still, time).unwrap(), &mut document).trails.remove(0).points.last().unwrap().position0
		};
		for moment in [19.25f32, 19.5, 19.75, 20.0] {
			assert_eq!(head(true, moment / 60.0), head(false, moment / 60.0), "frame {moment}");
		}
	}

	/// A Lifetime that grows by a fifth of a millisecond at each frame has grown by all of it more than an hour after the start too, where
	/// two moments are told apart by half a millisecond.
	#[test]
	fn small_changes_of_a_trail_s_lifetime_add_up_late_in_a_recording() {
		let frames: Vec<f32> = (0..=120).map(|frame| 4_100.0 + frame as f32 / 120.0).collect();
		let changes: Vec<_> = frames.iter().enumerate().skip(1).map(|(index, &at)| (at, "Lifetime", 2.0 + index as f32 * 0.0002)).collect();
		let (mut document, playback) = changed_ribbon(0, 1.0, &frames, &changes);
		let trail = document.dom.descendants().find(|instance| instance.class == "Trail").unwrap().referent();
		document.dom.get_by_ref_mut(trail).unwrap().properties.insert("Lifetime".into(), rbx_dom_weak::types::Variant::Float32(2.0));
		let still = document.copy();
		let trail = drawn_scene(&playback.resolve_at(&still, frames[120]).unwrap(), &mut document).trails.remove(0);
		// (the first came when it was 2 s, so it has 1 s of 2.024 left)
		let left = trail.lifetime - (trail.time - trail.points[0].time);
		assert!((left - 1.0).abs() < 0.0011, "{left} s left");
	}

	/// A Lifetime changed and set back within a frame does nothing: not to a Trail with a MaxLength whose newest point came back either.
	#[test]
	fn a_lifetime_set_back_within_its_frame_changes_nothing_of_a_trail() {
		let frames = [0.0, 0.125, 0.25, 0.375];
		let drawn = |changes: &[(f32, &str, f32)]| {
			let (mut document, mut playback) = changed_ribbon(2, 1.0, &frames, changes);
			for (end, motion) in playback.motion.iter_mut().enumerate() {
				motion.keys = frames.iter().zip([0.0, 1.0, 1.8, 1.1]).map(|(&at, x)| MotionKey { at, cframe: vec![x, end as f32, 0.0], easing: Some("Linear".into()), ..Default::default() }).collect();
			}
			let trail = document.dom.descendants().find(|instance| instance.class == "Trail").unwrap().referent();
			for (name, value) in [("MinLength", 1.0f32), ("MaxLength", 1.25)] {
				document.dom.get_by_ref_mut(trail).unwrap().properties.insert(name.into(), rbx_dom_weak::types::Variant::Float32(value));
			}
			let still = document.copy();
			let trail = drawn_scene(&playback.resolve_at(&still, 0.375).unwrap(), &mut document).trails.remove(0);
			(trail.points, trail.laid, trail.dropped_length, trail.lifetime)
		};
		let unchanged = drawn(&[]);
		assert_eq!(unchanged.0.len(), 3);
		assert_eq!(drawn(&[(0.375, "Lifetime", 0.1), (0.375, "Lifetime", 0.5)]), unchanged);
		assert_eq!(drawn(&[(0.25, "Lifetime", 0.5)]), unchanged, "set to what it is");
		assert_ne!(drawn(&[(0.375, "Lifetime", 0.4)]), unchanged);
	}

	/// The TextureLength the texture lay by before its first change is the file's, not a number too.
	#[test]
	fn a_changed_trail_s_texture_lay_by_the_file_s_length_before() {
		let frames: Vec<f32> = (0..30).map(|frame| frame as f32 / 60.0).collect();
		let laid = [f32::NAN, 0.0, 1.0].map(|length| {
			let (mut document, playback) = changed_ribbon(2, length, &frames, &[(0.25, "TextureLength", 1.5)]);
			let still = document.copy();
			drawn_scene(&playback.resolve_at(&still, frames[29]).unwrap(), &mut document).trails.remove(0).laid
		});
		assert_eq!(laid[0], laid[1]);
		assert_ne!(laid[0], laid[2]);
	}

	/// Legacy `Fire` expands into two `ParticleEmitter` systems (flame + secondary wisps) sharing one
	/// `Ref` with distinct seeds and boxes. Near the viewer frustum edge, per-system viewer
	/// masking keyed by `(referent, emitter.seed)` must produce identical births regardless of
	/// emitter evaluation order or parallel execution.
	#[test]
	fn legacy_fire_viewer_mask_is_deterministic_near_frustum_edge() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rayon::prelude::*;

		let mut model = ModelBuilder::new("LegacyEdge");
		let part = model.part(&PartSpec { name: "Torch".into(), size: Vec3::splat(1.0), ..Default::default() });
		model.child(
			part,
			InstanceBuilder::new("Fire")
				.with_name("Flame")
				.with_property("Enabled", true)
				.with_property("Size", 10.0f32)
				.with_property("Heat", 20.0f32),
		);
		let doc = model.into_document();
		let base_scene = crate::scene::extract::extract(&doc);
		assert!(base_scene.particles.len() >= 2, "Fire must expand into flame + secondary systems");
		let z = 10.0f32;
		let aspect = 16.0 / 9.0;
		let half_width = (35.0f32.to_radians()).tan() * aspect;
		// Where along x the viewer's left side just touches each system's box, and the viewer between the two:
		// strictly outside the smaller one, strictly inside the larger.
		let boxes: Vec<(Vec3, Vec3)> = base_scene.particles.iter().map(|e| e.way().bounds(&e.cframe, e.size)).collect();
		let touches = |&(low, high): &(Vec3, Vec3)| high.x + half_width * (z - low.z);
		let (least, most) = boxes.iter().map(touches).fold((f32::INFINITY, f32::NEG_INFINITY), |(least, most), at| (least.min(at), most.max(at)));
		assert!(most > least + 0.5, "Fire sub-systems must have distinct boxes: {boxes:?}");
		let cam_x = (least + most) * 0.5;
		let viewer_key = ViewerKey {
			at: 0.0,
			cframe: [cam_x, 0.0, z, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
			fov: 70.0,
			aspect,
		};
		assert!(boxes.iter().any(|&bounds| !viewer_key.sees(bounds)) && boxes.iter().any(|&bounds| viewer_key.sees(bounds)), "one box outside the frustum, one overlapping it");
		let playback = Playback {
			time: 0.8,
			viewer: vec![viewer_key],
			..Default::default()
		};

		// Forward order vs reversed emitter order on separate fresh resolutions must yield the
		// exact same births per emitter seed, AND the two systems' masks must actually differ
		// (the smaller-reach system is culled to 0 births while the larger-reach system emits).
		let eval = |reverse: bool| -> Vec<(u64, Option<super::Births>)> {
			let resolved = playback.resolve(&doc).unwrap();
			let mut scene = crate::scene::extract::extract(&doc);
			if reverse {
				scene.particles.reverse();
			}
			resolved.apply_history(&doc, &mut scene);
			let mut out: Vec<(u64, Option<super::Births>)> = scene.particles.into_iter().map(|e| (e.seed, e.births)).collect();
			out.sort_by_key(|(seed, _)| *seed);
			out
		};
		let forward = eval(false);
		let reversed = eval(true);
		assert_eq!(forward, reversed, "legacy Fire viewer mask must not depend on which sub-system evaluates first");
		let counts: Vec<usize> = forward.iter().map(|(_, b)| b.as_ref().map_or(0, |births| births.len())).collect();
		assert!(counts.contains(&0) && counts.iter().any(|&n| n > 0), "Fire sub-systems must have different frustum masks (one culled, one emitting), got birth counts {counts:?}");

		// Parallel evaluation on a shared Resolved across many runs must also match bit-for-bit.
		let resolved = playback.resolve(&doc).unwrap();
		let parallel: Vec<Vec<(u64, Option<super::Births>)>> = (0..16)
			.into_par_iter()
			.map(|i| {
				let mut scene = base_scene.clone();
				if i % 2 == 1 {
					scene.particles.reverse();
				}
				resolved.apply_history(&doc, &mut scene);
				let mut out: Vec<(u64, Option<super::Births>)> = scene.particles.into_iter().map(|e| (e.seed, e.births)).collect();
				out.sort_by_key(|(seed, _)| *seed);
				out
			})
			.collect();
		for run in &parallel {
			assert_eq!(run, &forward, "parallel legacy Fire viewer mask must match serial deterministically");
		}
	}

	/// A legacy effect's systems keep their own frame on the mount in a playback: Sparkles' stars leave
	/// across the effect's up axis (their system is turned for it), as they do without one, not along
	/// the part's X axis' circle (up and down).
	#[test]
	fn a_legacy_systems_frame_keeps_its_turn_in_a_playback() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;

		let mut model = ModelBuilder::new("LegacyFrame");
		let part = model.part(&PartSpec { name: "Holder".into(), size: Vec3::splat(0.2), ..Default::default() });
		model.child(part, InstanceBuilder::new("Sparkles").with_name("Sparkles").with_property("Enabled", true));
		let doc = model.into_document();
		let playback = Playback { time: 1.0, ..Default::default() };
		let resolved = playback.resolve(&doc).unwrap();
		let mut scene = crate::scene::extract::extract(&doc);
		resolved.apply_history(&doc, &mut scene);
		let stars = scene.particles.iter().find(|emitter| emitter.path.ends_with("#stars")).expect("Sparkles' stars");
		let particles: Vec<_> = crate::render::particles::simulate(stars).into_iter().filter(|particle| particle.age > 0.15 && particle.age < 0.4).collect();
		assert!(particles.len() > 4, "{} young stars", particles.len());
		let spread = |axis: fn(Vec3) -> f32| {
			let values: Vec<f32> = particles.iter().map(|particle| axis(particle.position)).collect();
			let mean = values.iter().sum::<f32>() / values.len() as f32;
			(values.iter().map(|value| (value - mean).powi(2)).sum::<f32>() / values.len() as f32).sqrt()
		};
		let (across, up) = (spread(|p| p.x).max(spread(|p| p.z)), spread(|p| p.y));
		assert!(across > 2.0 * up, "stars spread {across} across the up axis and {up} along it");
	}

	/// Bulk reverse-order detaching and forward-order restoration in `Undo::reparent` / `Undo::restore`
	/// must preserve exact original parents and sibling order across mixed detaches and reparents.
	#[test]
	#[allow(clippy::manual_is_multiple_of)]
	fn undo_reparent_restores_exact_child_order() {
		use crate::scene::build::ModelBuilder;
		use rbx_dom_weak::InstanceBuilder;

		let model = ModelBuilder::new("UndoOrder");
		let mut doc = model.into_document();
		let root = doc.dom.root_ref();
		let parent_a = doc.dom.insert(root, InstanceBuilder::new("Folder").with_name("A"));
		let parent_b = doc.dom.insert(root, InstanceBuilder::new("Folder").with_name("B"));
		let children_a: Vec<Ref> = (0..16).map(|i| doc.dom.insert(parent_a, InstanceBuilder::new("Part").with_name(format!("A{i}")))).collect();
		let children_b: Vec<Ref> = (0..6).map(|i| doc.dom.insert(parent_b, InstanceBuilder::new("Part").with_name(format!("B{i}")))).collect();
		let initial_root_children = doc.dom.root().children().to_vec();

		let mut undo = Undo::default();
		// Detach every even child of A in reverse order, move odd children to B, and detach some of B.
		for &child in children_a.iter().rev() {
			let name = doc.dom.get_by_ref(child).unwrap().name.clone();
			let index: usize = name[1..].parse().unwrap();
			if index % 2 == 0 {
				undo.reparent(&mut doc, child, Ref::none());
			}
		}
		for (i, &child) in children_a.iter().enumerate() {
			if i % 2 == 1 {
				undo.reparent(&mut doc, child, parent_b);
			}
		}
		for child in [children_b[4], children_b[1], children_b[0]] {
			undo.reparent(&mut doc, child, Ref::none());
		}
		// Move an already-moved child a second time to verify first-seen parent order is preserved.
		undo.reparent(&mut doc, children_a[3], parent_a);
		undo.reparent(&mut doc, children_a[3], Ref::none());

		undo.restore(&mut doc);

		assert_eq!(doc.dom.get_by_ref(parent_a).unwrap().children(), children_a.as_slice(), "parent A children order must match exactly");
		assert_eq!(doc.dom.get_by_ref(parent_b).unwrap().children(), children_b.as_slice(), "parent B children order must match exactly");
		assert_eq!(doc.dom.root().children(), initial_root_children.as_slice(), "root must have no leftover staging folder");
	}

	/// A TimeScale that is not a number is 0, in the file and in an action: no particles by Rate, and a live scene goes on with it
	/// from frame to frame.
	#[test]
	fn a_time_scale_that_is_not_a_number_is_zero() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;

		let births = |scene: &Scene| scene.particles[0].births.as_ref().unwrap().iter().map(|birth| (birth.stream, birth.index, birth.born.to_bits(), birth.spawned.to_bits())).collect::<Vec<_>>();
		let draw = |in_file: f32, set: Option<f32>| {
			let mut model = ModelBuilder::new("Fx");
			let core = model.part(&PartSpec { name: "Core".into(), ..PartSpec::default() });
			model.child(core, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 60.0f32).with_property("TimeScale", in_file).with_property("Lifetime", NumberRange::new(5.0, 5.0)));
			let mut document = model.into_document();
			let playback = |last: usize| {
				let frame = |index: usize| index as f32 / 60.0;
				Playback {
					time: frame(last),
					frames: Some((0..=last).map(frame).collect()),
					actions: set.map(|scale| Action { at: 0.0, target: "Fx.Core.Dust".into(), time_scale: Some(scale), ..Default::default() }).into_iter().collect(),
					..Default::default()
				}
			};
			let mut drawn = vec![births(&drawn_scene(&playback(33).resolve(&document).unwrap(), &mut document))];
			let start = playback(30);
			let (mut live, mut overlay) = LiveState::new_in_place(&start, &mut document, start.time, true, true).unwrap();
			live.resolved().apply_history(&document, &mut crate::scene::extract::extract(&document));
			for last in 31..=33 {
				overlay.switch_to_file(&mut document);
				let grown = live.grow(&playback(last), &document, &[], &[], &[]).unwrap();
				assert_eq!(grown.anew, None);
				overlay.switch_to_applied(&mut document);
				live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
				let mut scene = crate::scene::extract::extract(&document);
				assert_eq!(live.resolved().apply_history_timed(&document, &mut scene).emitters_kept, 1, "TimeScale {in_file}, set to {set:?}, frame {last}");
				drawn.push(births(&scene));
			}
			drawn
		};
		let one = draw(1.0, None);
		assert!(one[0].len() > 25, "{}", one[0].len());
		assert_eq!(draw(f32::NAN, None), draw(0.0, None));
		assert_eq!(draw(f32::NAN, None), vec![Vec::new(); 4]);
		assert_eq!(draw(1.0, Some(f32::NAN)), draw(1.0, Some(0.0)));
		assert_eq!([f32::NAN, f32::NEG_INFINITY, -1.0, 0.5, 2.0, f32::INFINITY].map(crate::scene::props::time_scale_of), [0.0, 0.0, 0.0, 0.5, 1.0, 1.0]);
	}

	/// Frame times any length of time apart: an emitter draws what its Rate counts up in 4/60 s ([`emission_step`]), the same in a
	/// still, a clip and a live scene.
	#[test]
	fn an_emitter_draws_after_any_gap_between_frames() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::NumberRange;

		let read = |resolved: &Resolved<'_>, document: &Document| {
			let mut scene = crate::scene::extract::extract(document);
			resolved.apply_history(document, &mut scene);
			scene.particles[0].births.as_ref().unwrap().iter().map(|birth| (birth.stream, birth.index, birth.born.to_bits(), birth.spawned.to_bits())).collect::<Vec<_>>()
		};
		// (f32's next number after 1e9 is 64 on)
		for (gap, next) in [(1e9f32, 1e9 + 64.0), (1e30, 2e30)] {
			let mut model = ModelBuilder::new("Fx");
			let part = model.part(&PartSpec { name: "Part".into(), ..PartSpec::default() });
			model.child(part, InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 400.0f32).with_property("Lifetime", NumberRange::new(5.0, 5.0)));
			let mut document = model.into_document();
			let frames = vec![0.0, 0.01, gap, next];
			let whole = Playback { frames: Some(frames.clone()), ..Default::default() };
			let still = |document: &mut Document, time: f32| {
				let resolved = whole.resolve_at(document, time).unwrap();
				let undo = resolved.apply_state(document).unwrap();
				let births = read(&resolved, document);
				undo.restore(document);
				births
			};
			let last = still(&mut document, next);
			assert!((26..=27).contains(&last.len()), "{gap}: {}", last.len());
			assert!(last.windows(2).all(|pair| pair[1].0 == pair[0].0 + 1 && pair[1].1 == pair[0].1 + 1), "{gap}");

			let mut clip = whole.resolve_at(&document, 0.0).unwrap();
			for &time in &frames {
				assert!(clip.at(time));
				let undo = clip.apply_state(&mut document).unwrap();
				let births = read(&clip, &document);
				undo.restore(&mut document);
				assert_eq!(births, still(&mut document, time), "a clip at {time}");
			}

			for fast in [false, true] {
				let mut playback = Playback { frames: Some(frames[..2].to_vec()), ..Default::default() };
				let (mut live, mut overlay) = LiveState::new_in_place(&playback, &mut document, frames[1], true, fast).unwrap();
				read(live.resolved(), &document);
				for &time in &frames[2..] {
					playback.frames.as_mut().unwrap().push(time);
					overlay.switch_to_file(&mut document);
					let grown = live.grow(&playback, &document, &[], &[], &[]).unwrap();
					assert_eq!(grown.anew, None);
					let expected = still(&mut document, time);
					overlay.switch_to_applied(&mut document);
					live.apply_single(&mut document, &mut overlay, &grown, &mut Changes::default()).unwrap();
					assert_eq!(read(live.resolved(), &document), expected, "a live scene at {time}, fast={fast}");
				}
				overlay.switch_to_file(&mut document);
			}
		}
	}

	/// The value `property` of the instance at `path` has at 0.5 s of a playback, as a playback writes one.
	fn at_half(document: &mut Document, path: &str, property: &str, playback: serde_json::Value) -> Option<serde_json::Value> {
		let undo = state_at(&serde_json::from_value(playback).unwrap(), document, 0.5);
		let referent = resolve(document, path).unwrap()[0];
		let value = authored(document.dom.get_by_ref(referent).unwrap(), property);
		undo.restore(document);
		value
	}

	/// What a tween from the file's value, something added to it and `{"initial": true}` read of a property that files don't
	/// keep, or keep under another name.
	#[test]
	fn a_property_files_do_not_keep_starts_at_what_is_drawn() {
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Enum;
		let mut model = crate::scene::build::ModelBuilder::new("Hit");
		let part = model.child(model.model, InstanceBuilder::new("Part"));
		for class in ["Decal", "Beam", "Trail", "ParticleEmitter"] {
			model.child(part, InstanceBuilder::new(class));
		}
		model.child(model.model, InstanceBuilder::new("Humanoid").with_name("Hurt").with_property("Health_XML", 80.0f32).with_property("MaxHealth", 200.0f32));
		model.child(model.model, InstanceBuilder::new("Humanoid").with_name("Well").with_property("MaxHealth", 200.0f32));
		model.child(model.model, InstanceBuilder::new("TrussPart").with_property("style", Enum::from_u32(1)));
		let mut document = model.into_document();
		for (path, property, start, goal) in [
			("Hit.Part", "LocalTransparencyModifier", 0.0, 0.8),
			("Hit.Part.Decal", "LocalTransparencyModifier", 0.0, 0.8),
			("Hit.Part.Beam", "LocalTransparencyModifier", 0.0, 0.8),
			("Hit.Part.Trail", "LocalTransparencyModifier", 0.0, 0.8),
			("Hit.Part.ParticleEmitter", "LocalTransparencyModifier", 0.0, 0.8),
			("Hit.Hurt", "Health", 80.0, 20.0),
			("Hit.Well", "Health", 200.0, 20.0),
		] {
			let mut check = |playback: serde_json::Value, expected: f64| {
				let found = at_half(&mut document, path, property, playback.clone()).unwrap().as_f64().unwrap();
				assert!((found - expected).abs() < 1e-3, "{path}.{property} {playback}: {found}, not {expected}");
			};
			// (31 of a second's 60 steps at 0.5 s)
			check(serde_json::json!({"tweens": [{"target": path, "property": property, "to": goal, "at": 0, "duration": 1, "easing": "Linear"}]}), start + (goal - start) * 31.0 / 60.0);
			check(serde_json::json!({"actions": [{"at": 0, "target": path, "set": {property: {"add": 0.25}}}]}), start + 0.25);
			check(serde_json::json!({"actions": [{"at": 0, "target": path, "set": {property: goal}}, {"at": 0.2, "target": path, "set": {property: {"initial": true}}}]}), start);
		}
		let mut style = |sets: serde_json::Value| {
			let undo = state_at(&serde_json::from_value(serde_json::json!({ "actions": sets })).unwrap(), &mut document, 0.5);
			let style = crate::scene::extract::in_scene::truss_style(document.dom.get_by_ref(resolve(&document, "Hit.TrussPart").unwrap()[0]).unwrap());
			undo.restore(&mut document);
			style
		};
		let set = |at: f64, value: serde_json::Value| serde_json::json!({"at": at, "target": "Hit.TrussPart", "set": {"Style": value}});
		assert_eq!(style(serde_json::json!([set(0.0, 2.into())])), 2);
		assert_eq!(style(serde_json::json!([set(0.0, 2.into()), set(0.2, serde_json::json!({"initial": true}))])), 1);
	}

	/// A property the engine replaced is written where the readers move a file's value of it.
	#[test]
	fn a_replaced_property_is_written_under_its_new_names() {
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Font, UDim};
		const RADII: [&str; 4] = ["TopLeftRadius", "TopRightRadius", "BottomLeftRadius", "BottomRightRadius"];
		let mut model = crate::scene::build::ModelBuilder::new("Hit");
		let corner = RADII.iter().fold(InstanceBuilder::new("UICorner"), |corner, name| corner.with_property(*name, UDim::new(0.0, 4)));
		let arial = "rbxasset://fonts/families/Arial.json";
		model.child(model.model, corner);
		model.child(model.model, InstanceBuilder::new("TextLabel").with_property("FontFace", Font::regular(arial)));
		model.child(model.model, InstanceBuilder::new("ScreenGui"));
		model.child(model.model, InstanceBuilder::new("Part").with_property("Color", rbx_dom_weak::types::Color3uint8::new(0, 255, 0)));
		let mut document = model.into_document();
		let initial = serde_json::json!({"initial": true});
		let set = |path: &str, name: &str, value: &serde_json::Value| serde_json::json!({"actions": [{"at": 0, "target": path, "set": {name: value}}]});
		let back = |path: &str, name: &str, value: &serde_json::Value| serde_json::json!({"actions": [{"at": 0, "target": path, "set": {name: value}}, {"at": 0.2, "target": path, "set": {name: initial}}]});
		let keys = |path: &str, name: &str, value: &serde_json::Value| serde_json::json!({"tweens": [{"target": path, "property": name, "keys": [{"at": 0, "value": value}]}]});
		let font = |family: &str, weight: u16| serde_json::json!({"family": family, "weight": weight, "style": 0});
		let mut check = |path: &str, new: &str, playback: serde_json::Value, expected: serde_json::Value| {
			assert_eq!(at_half(&mut document, path, new, playback.clone()), Some(expected), "{new} {playback}");
		};
		for new in RADII {
			let radius = serde_json::json!([0.5, 0]);
			check("Hit.UICorner", new, set("Hit.UICorner", "CornerRadius", &radius), serde_json::json!([0.5, 0]));
			check("Hit.UICorner", new, keys("Hit.UICorner", "CornerRadius", &radius), serde_json::json!([0.5, 0]));
			check("Hit.UICorner", new, back("Hit.UICorner", "CornerRadius", &radius), serde_json::json!([0.0, 4]));
			check("Hit.UICorner", new, set("Hit.UICorner", "CornerRadius", &serde_json::json!({"add": [0, 6]})), serde_json::json!([0.0, 10]));
			let tween = serde_json::json!({"tweens": [{"target": "Hit.UICorner", "property": "CornerRadius", "to": [0, 64], "at": 0, "duration": 1, "easing": "Linear"}]});
			check("Hit.UICorner", new, tween, serde_json::json!([0.0, 35]));
		}
		// (a corner's own radius, set beside the four, stays its own)
		let both = serde_json::json!({"actions": [{"at": 0, "target": "Hit.UICorner", "set": {"CornerRadius": [0, 9], "TopRightRadius": [0, 1]}}]});
		check("Hit.UICorner", "TopRightRadius", both.clone(), serde_json::json!([0.0, 1]));
		check("Hit.UICorner", "TopLeftRadius", both, serde_json::json!([0.0, 9]));
		// Enum.Font.ArialBold is 2
		check("Hit.TextLabel", "FontFace", set("Hit.TextLabel", "Font", &2.into()), font(arial, 700));
		check("Hit.TextLabel", "FontFace", keys("Hit.TextLabel", "Font", &2.into()), font(arial, 700));
		check("Hit.TextLabel", "FontFace", back("Hit.TextLabel", "Font", &2.into()), font(arial, 400));
		check("Hit.TextLabel", "FontFace", back("Hit.TextLabel", "FontFace", &font("rbxasset://fonts/families/Jura.json", 700)), font(arial, 400));
		for (on, insets) in [(true, 1), (false, 2)] {
			check("Hit.ScreenGui", "ScreenInsets", set("Hit.ScreenGui", "IgnoreGuiInset", &on.into()), insets.into());
			check("Hit.ScreenGui", "ScreenInsets", keys("Hit.ScreenGui", "IgnoreGuiInset", &on.into()), insets.into());
			let tween = serde_json::json!({"tweens": [{"target": "Hit.ScreenGui", "property": "IgnoreGuiInset", "to": on, "at": 0, "duration": 0.2}]});
			check("Hit.ScreenGui", "ScreenInsets", tween, insets.into());
		}
		// (Bright red is 21: 196, 40, 28)
		let red = serde_json::json!([196, 40, 28].map(|channel: u8| channel as f32 / 255.0));
		check("Hit.Part", "Color", set("Hit.Part", "BrickColor", &21.into()), red.clone());
		check("Hit.Part", "Color", keys("Hit.Part", "BrickColor", &21.into()), red);
		check("Hit.Part", "Color", back("Hit.Part", "BrickColor", &21.into()), serde_json::json!([0.0, 1.0, 0.0]));
		// the fonts newer than the database's migration: BuilderSans, its Medium, Bold and ExtraBold, Arimo and its Bold
		for (number, family, weight) in [(45, "Ubuntu", 400), (46, "BuilderSans", 400), (47, "BuilderSans", 500), (48, "BuilderSans", 700), (49, "BuilderSans", 800), (50, "Arimo", 400), (51, "Arimo", 700)] {
			let expected = font(&format!("rbxasset://fonts/families/{family}.json"), weight);
			check("Hit.TextLabel", "FontFace", set("Hit.TextLabel", "Font", &number.into()), expected.clone());
			check("Hit.TextLabel", "FontFace", keys("Hit.TextLabel", "Font", &number.into()), expected);
		}
	}

	/// The old name and the new one of a property are one property over time: the later action counts, and in one action the new
	/// name. Going back to the file's value goes back to each new name's own.
	#[test]
	fn an_old_name_and_its_new_ones_are_one_property() {
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, UDim};
		const RADII: [(&str, i32); 4] = [("TopLeftRadius", 1), ("TopRightRadius", 2), ("BottomLeftRadius", 3), ("BottomRightRadius", 4)];
		let mut model = crate::scene::build::ModelBuilder::new("Hit");
		model.child(model.model, RADII.iter().fold(InstanceBuilder::new("UICorner"), |corner, &(name, radius)| corner.with_property(name, UDim::new(0.0, radius))));
		// CoreUISafeInsets is 2, a ScreenGui's own; None 0, DeviceSafeInsets 1, TopbarSafeInsets 3
		for insets in 0..4 {
			model.child(model.model, InstanceBuilder::new("ScreenGui").with_name(format!("Gui{insets}")).with_property("ScreenInsets", Enum::from_u32(insets)));
		}
		let mut document = model.into_document();
		let mut check = |path: &str, new: &str, sets: &[(&str, serde_json::Value)], expected: serde_json::Value| {
			let actions: Vec<_> = sets.iter().enumerate().map(|(index, (name, value))| serde_json::json!({"at": index as f32 * 0.1, "target": path, "set": {*name: value}})).collect();
			assert_eq!(at_half(&mut document, path, new, serde_json::json!({ "actions": actions })), Some(expected), "{path}.{new} {sets:?}");
		};
		let initial = serde_json::json!({"initial": true});
		for (name, radius) in RADII {
			let (all, one) = (serde_json::json!([0, 9]), serde_json::json!([0, 7]));
			check("Hit.UICorner", name, &[("CornerRadius", all.clone()), ("CornerRadius", initial.clone())], serde_json::json!([0.0, radius]));
			check("Hit.UICorner", name, &[("CornerRadius", all.clone()), (name, one.clone())], serde_json::json!([0.0, 7]));
			check("Hit.UICorner", name, &[(name, one), ("CornerRadius", all)], serde_json::json!([0.0, 9]));
		}
		// true changes CoreUISafeInsets alone, false always goes there
		for (insets, ignoring) in [(0, 0), (1, 1), (2, 1), (3, 3)] {
			let path = format!("Hit.Gui{insets}");
			check(&path, "ScreenInsets", &[("IgnoreGuiInset", true.into())], ignoring.into());
			check(&path, "ScreenInsets", &[("IgnoreGuiInset", false.into())], 2.into());
			check(&path, "ScreenInsets", &[("IgnoreGuiInset", false.into()), ("IgnoreGuiInset", true.into())], 1.into());
			check(&path, "ScreenInsets", &[("IgnoreGuiInset", false.into()), ("IgnoreGuiInset", initial.clone())], insets.into());
			check(&path, "ScreenInsets", &[("ScreenInsets", 3.into()), ("IgnoreGuiInset", true.into())], 3.into());
			check(&path, "ScreenInsets", &[("IgnoreGuiInset", true.into()), ("ScreenInsets", 3.into())], 3.into());
		}
	}

	/// A BrickColor goes back to the file's; between two and a sum away there is none, so a tween is at its goal at once and
	/// something to add changes nothing. A key's holds until the next key.
	#[test]
	fn a_brick_color_has_no_values_in_between() {
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::BrickColor;
		let mut model = crate::scene::build::ModelBuilder::new("Hit");
		model.child(model.model, InstanceBuilder::new("SpawnLocation").with_property("TeamColor", BrickColor::BrightRed));
		let mut document = model.into_document();
		let path = "Hit.SpawnLocation";
		let mut check = |playback: serde_json::Value, expected: u16| assert_eq!(at_half(&mut document, path, "TeamColor", playback.clone()), Some(expected.into()), "{playback}");
		let set = |at: f32, value: serde_json::Value| serde_json::json!({"at": at, "target": path, "set": {"TeamColor": value}});
		let add = serde_json::json!({"add": 4});
		check(serde_json::json!({"actions": [set(0.0, 1.into()), set(0.2, serde_json::json!({"initial": true}))]}), BrickColor::BrightRed as u16);
		check(serde_json::json!({"actions": [set(0.0, add.clone())]}), BrickColor::BrightRed as u16);
		check(serde_json::json!({"actions": [set(0.0, 1.into()), set(0.2, add)]}), 1);
		check(serde_json::json!({"tweens": [{"target": path, "property": "TeamColor", "to": 1, "at": 0, "duration": 1, "easing": "Linear"}]}), 1);
		// (halfway from 21 to 5 is 13, which is no BrickColor)
		let keys = |from: serde_json::Value, end: f32, to: serde_json::Value| serde_json::json!({"tweens": [{"target": path, "property": "TeamColor", "keys": [{"at": 0, "value": from}, {"at": end, "value": to}]}]});
		let initial = serde_json::json!({"initial": true});
		check(keys(initial.clone(), 1.0, 5.into()), BrickColor::BrightRed as u16);
		check(keys(1.into(), 1.0, 21.into()), 1);
		check(keys(initial, 0.5, 5.into()), 5);
		check(keys(serde_json::json!({"add": 4}), 1.0, 5.into()), BrickColor::BrightRed as u16);
		// (nor a tween by a sum, which leaves what was set before)
		check(serde_json::json!({"actions": [set(0.0, 1.into())], "tweens": [{"target": path, "property": "TeamColor", "to": {"add": 4}, "at": 0.2, "duration": 0.1}]}), 1);
	}

	/// A tween of an IgnoreGuiInset turns when TweenService's of a boolean does, one to true with its first step and one to false
	/// at its end, and a key's holds until the next one.
	#[test]
	fn a_tweened_ignore_gui_inset_turns_as_a_boolean_does() {
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Enum;
		let mut model = crate::scene::build::ModelBuilder::new("Hit");
		for insets in 1..4 {
			model.child(model.model, InstanceBuilder::new("ScreenGui").with_name(format!("Gui{insets}")).with_property("ScreenInsets", Enum::from_u32(insets)));
		}
		let mut document = model.into_document();
		let mut insets = |path: &str, at: f32, tween: serde_json::Value| {
			let mut tween = tween;
			tween["target"] = path.into();
			tween["property"] = "IgnoreGuiInset".into();
			let undo = state_at(&serde_json::from_value(serde_json::json!({"tweens": [tween]})).unwrap(), &mut document, at);
			let found = authored(document.dom.get_by_ref(resolve(&document, path).unwrap()[0]).unwrap(), "ScreenInsets").unwrap();
			undo.restore(&mut document);
			found
		};
		// CoreUISafeInsets is 2: off
		for easing in ["Linear", "Quint", "Back"] {
			let tween = |to: bool| serde_json::json!({"to": to, "at": 0, "duration": 1, "easing": easing});
			for (at, on) in [(0.1, 1), (0.5, 1), (1.5, 1)] {
				assert_eq!(insets("Hit.Gui2", at, tween(true)), on, "{easing} to true at {at}");
			}
			for (path, own) in [("Hit.Gui1", 1), ("Hit.Gui3", 3)] {
				for (at, off) in [(0.1, own), (0.5, own), (1.5, 2)] {
					assert_eq!(insets(path, at, tween(false)), off, "{path}, {easing} to false at {at}");
				}
				assert_eq!(insets(path, 0.5, tween(true)), own, "{path}, {easing}: on already");
			}
		}
		let keys = |from: bool, to: bool| serde_json::json!({"keys": [{"at": 0, "value": from}, {"at": 1, "value": to}]});
		assert_eq!([0.5, 0.9, 1.0].map(|at| insets("Hit.Gui2", at, keys(true, false))), [1, 1, 2]);
		assert_eq!([0.5, 0.9, 1.0].map(|at| insets("Hit.Gui2", at, keys(false, true))), [2, 2, 1]);
	}

	/// An instance made in memory can hold a property under its old name alone: what is added to it, a tween from it and going
	/// back to the file's value start there.
	#[test]
	fn a_property_held_under_its_old_name_starts_there() {
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, UDim};
		use serde_json::json;
		let mut model = crate::scene::build::ModelBuilder::new("Hit");
		model.child(model.model, InstanceBuilder::new("UICorner").with_property("CornerRadius", UDim::new(0.0, 10)));
		model.child(model.model, InstanceBuilder::new("TextLabel").with_property("Font", Enum::from_u32(2)));
		model.child(model.model, InstanceBuilder::new("ScreenGui").with_property("IgnoreGuiInset", true));
		let mut document = model.into_document();
		let mut check = |path: &str, property: &str, playback: serde_json::Value, expected: serde_json::Value| {
			assert_eq!(at_half(&mut document, path, property, playback.clone()), Some(expected), "{path}.{property} {playback}");
		};
		let sets = |path: &str, values: &[(&str, serde_json::Value)]| {
			let actions: Vec<_> = values.iter().enumerate().map(|(index, (name, value))| json!({"at": index as f32 * 0.1, "target": path, "set": {*name: value}})).collect();
			json!({ "actions": actions })
		};
		let initial = json!({"initial": true});
		for new in ["TopLeftRadius", "TopRightRadius", "BottomLeftRadius", "BottomRightRadius"] {
			for name in [new, "CornerRadius"] {
				check("Hit.UICorner", new, sets("Hit.UICorner", &[(name, json!({"add": [0, 4]}))]), json!([0.0, 14]));
				check("Hit.UICorner", new, sets("Hit.UICorner", &[(name, json!([0, 4])), (name, initial.clone())]), json!([0.0, 10]));
				check("Hit.UICorner", new, json!({"tweens": [{"target": "Hit.UICorner", "property": name, "to": [0, 70], "at": 0, "duration": 1, "easing": "Linear"}]}), json!([0.0, 41]));
			}
		}
		// Enum.Font.ArialBold is 2, DeviceSafeInsets 1
		let bold = json!({"family": "rbxasset://fonts/families/Arial.json", "weight": 700, "style": 0});
		for name in ["Font", "FontFace"] {
			check("Hit.TextLabel", "FontFace", sets("Hit.TextLabel", &[("Font", 46.into()), (name, initial.clone())]), bold.clone());
		}
		for name in ["IgnoreGuiInset", "ScreenInsets"] {
			check("Hit.ScreenGui", "ScreenInsets", sets("Hit.ScreenGui", &[("IgnoreGuiInset", false.into()), (name, initial.clone())]), 1.into());
		}
	}

	/// A Humanoid's Health starts at what is drawn: in a recording that keeps no live Health (it holds the engine's default, 0) at
	/// its MaxHealth, in one that does (it has a root StarterGui) at the one it holds.
	#[test]
	fn health_starts_at_full_in_a_recording_without_it() {
		use rbx_dom_weak::InstanceBuilder;
		for (live, held, start) in [(false, 0.0f32, 200.0f32), (true, 80.0, 80.0), (true, 0.0, 0.0)] {
			let mut model = crate::scene::build::ModelBuilder::new("Hit");
			model.child(model.model, InstanceBuilder::new("Humanoid").with_property("Health_XML", held).with_property("MaxHealth", 200.0f32));
			let mut document = model.into_document();
			document.play = true;
			if live {
				document.dom.insert(document.dom.root_ref(), InstanceBuilder::new("StarterGui").with_name("~StarterGui"));
			}
			let mut check = |playback: serde_json::Value, expected: f32| {
				let found = at_half(&mut document, "Hit.Humanoid", "Health", playback.clone()).unwrap().as_f64().unwrap();
				assert!((found - f64::from(expected)).abs() < 1e-3, "{held}, live {live}: {found}, not {expected}: {playback}");
			};
			let set = |at: f32, value: serde_json::Value| serde_json::json!({"at": at, "target": "Hit.Humanoid", "set": {"Health": value}});
			check(serde_json::json!({"actions": [set(0.0, serde_json::json!({"add": 5}))]}), start + 5.0);
			check(serde_json::json!({"actions": [set(0.0, 7.into()), set(0.2, serde_json::json!({"initial": true}))]}), start);
			// (31 of a second's 60 steps at 0.5 s)
			check(serde_json::json!({"tweens": [{"target": "Hit.Humanoid", "property": "Health", "to": 20, "at": 0, "duration": 1, "easing": "Linear"}]}), start + (20.0 - start) * 31.0 / 60.0);
		}
	}

	/// What a scene drawn from it says of values that change nothing.
	fn left_out(resolved: &Resolved) -> Vec<String> {
		let mut scene = Scene::default();
		resolved.warn_of_unread(&mut scene);
		scene.warnings
	}

	/// A value of any form that an old name doesn't take, set, tweened to or a key, changes nothing and doesn't end the render, as
	/// before the old names counted.
	#[test]
	fn no_value_of_an_old_name_ends_the_render() {
		use rbx_dom_weak::InstanceBuilder;
		use serde_json::json;
		let mut model = crate::scene::build::ModelBuilder::new("Hit");
		for class in ["UICorner", "TextLabel", "ScreenGui", "Part"] {
			model.child(model.model, InstanceBuilder::new(class));
		}
		model.child(model.model, InstanceBuilder::new("TrussPart").with_property("style", rbx_dom_weak::types::Enum::from_u32(1)));
		let mut document = model.into_document();
		let forms = [json!(null), json!(true), json!(5), json!(-1), json!(2.5), json!("inf"), json!("Bold"), json!([]), json!([0]), json!([0, "x"]), json!([0, 8]), json!([0, 8, 1]), json!([[0, 1]]), json!({}), json!({"add": 1}), json!({"add": "x"}), json!({"add": [0, 1]}), json!({"add": [0, 1, 2]}), json!({"initial": false}), json!({"position": [0, 0, 0]})];
		for (path, name, new) in [("Hit.UICorner", "CornerRadius", "TopLeftRadius"), ("Hit.TextLabel", "Font", "FontFace"), ("Hit.ScreenGui", "IgnoreGuiInset", "ScreenInsets"), ("Hit.Part", "BrickColor", "Color"), ("Hit.TrussPart", "Style", "style")] {
			let before = authored(document.dom.get_by_ref(resolve(&document, path).unwrap()[0]).unwrap(), new);
			for value in &forms {
				for playback in [
					json!({"actions": [{"at": 0, "target": path, "set": {name: value}}]}),
					json!({"tweens": [{"target": path, "property": name, "to": value, "at": 0, "duration": 1}]}),
					json!({"tweens": [{"target": path, "property": name, "keys": [{"at": 0, "value": value}, {"at": 1, "value": value}]}]}),
				] {
					// (a tween to null is one without a goal)
					if playback["tweens"][0].get("to").is_some_and(|to| to.is_null()) {
						continue;
					}
					let resolved = serde_json::from_value::<Playback>(playback.clone()).unwrap().resolve_at(&document, 0.5).map(|resolved| left_out(&resolved).len());
					let warned = resolved.unwrap_or_else(|error| panic!("{playback}: {error:#}"));
					let drawn = at_half(&mut document, path, new, playback.clone());
					assert!(warned <= 1 && (warned == 0 || drawn == before), "{playback}: {warned} warnings, {drawn:?}");
				}
			}
		}
		let five = json!({"actions": [{"at": 0, "target": "Hit.UICorner", "set": {"CornerRadius": 5}}]});
		let resolved = serde_json::from_value::<Playback>(five).unwrap();
		assert_eq!(left_out(&resolved.resolve_at(&document, 0.5).unwrap()), ["playback: Hit.UICorner.CornerRadius: 5 is not one of its values, so it changes nothing"]);
	}

	/// Nor one of an instance made in memory that still has the property under its old name: a value refused doesn't get there
	/// either, one that is taken does.
	#[test]
	fn a_value_refused_does_not_reach_the_old_name_either() {
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{BrickColor, Enum, UDim};
		use serde_json::json;
		let mut model = crate::scene::build::ModelBuilder::new("Hit");
		model.child(model.model, InstanceBuilder::new("UICorner").with_property("CornerRadius", UDim::new(0.0, 3)));
		model.child(model.model, InstanceBuilder::new("TextLabel").with_property("Font", Enum::from_u32(3)));
		model.child(model.model, InstanceBuilder::new("ScreenGui").with_property("IgnoreGuiInset", false));
		model.child(model.model, InstanceBuilder::new("Part").with_property("BrickColor", BrickColor::BrightRed));
		let mut document = model.into_document();
		let forms = [json!(5), json!(-1), json!(2.5), json!("inf"), json!("Bold"), json!(true), json!([]), json!([0]), json!([0, "x"]), json!([0, 1, 0]), json!([[0, 1]]), json!({}), json!({"add": 1}), json!({"add": "x"}), json!({"initial": true}), json!({"initial": false})];
		for (path, name, good) in [("Hit.UICorner", "CornerRadius", json!([0, 8])), ("Hit.TextLabel", "Font", json!(4)), ("Hit.ScreenGui", "IgnoreGuiInset", json!(true)), ("Hit.Part", "BrickColor", json!(23))] {
			let held = |document: &Document| document.dom.get_by_ref(resolve(document, path).unwrap()[0]).unwrap().properties[&rbx_dom_weak::ustr(name)].clone();
			let before = held(&document);
			for value in forms.iter().chain([&good]) {
				for playback in [
					json!({"actions": [{"at": 0, "target": path, "set": {name: value}}]}),
					json!({"tweens": [{"target": path, "property": name, "to": value, "at": 0, "duration": 0.25}]}),
					json!({"tweens": [{"target": path, "property": name, "keys": [{"at": 0, "value": value}, {"at": 1, "value": value}]}]}),
				] {
					let given: Playback = serde_json::from_value(playback.clone()).unwrap();
					let resolved = given.resolve_at(&document, 0.5).unwrap_or_else(|error| panic!("{playback}: {error:#}"));
					let warned = left_out(&resolved).len();
					let undo = resolved.apply_state(&mut document).unwrap_or_else(|error| panic!("{playback}: {error:#}"));
					let after = held(&document);
					undo.restore(&mut document);
					assert!(warned <= 1 && (warned == 0 || after == before), "{playback}: {warned} warnings, {after:?}");
					// (a tween of a part's BrickColor is left out whatever its value)
					let refused = name == "BrickColor" && playback["tweens"][0].get("to").is_some();
					assert!(value != &good || (warned == usize::from(refused) && (after == before) == refused), "{playback}: {after:?}");
				}
			}
		}
	}

	/// A playback of many such values names the first hundred, a long one cut short, and counts the rest.
	#[test]
	fn many_values_left_out_are_counted() {
		use rbx_dom_weak::InstanceBuilder;
		let mut model = crate::scene::build::ModelBuilder::new("Hit");
		model.child(model.model, InstanceBuilder::new("TextLabel"));
		let document = model.into_document();
		let warnings = |values: Vec<serde_json::Value>| {
			let actions: Vec<_> = values.iter().map(|value| serde_json::json!({"at": 0, "target": "Hit.TextLabel", "set": {"Font": value}})).collect();
			left_out(&serde_json::from_value::<Playback>(serde_json::json!({ "actions": actions })).unwrap().resolve_at(&document, 0.5).unwrap())
		};
		let hundred: Vec<serde_json::Value> = (100..200).map(Into::into).collect();
		assert_eq!(warnings(hundred.clone()).len(), 100);
		let more = warnings((100..203).chain(100..203).map(Into::into).collect());
		assert_eq!((more.len(), more[..100] == warnings(hundred)[..]), (101, true));
		assert_eq!(more[100], "playback: 3 more values like these change nothing");
		assert_eq!(warnings((100..201).map(Into::into).collect())[100], "playback: 1 more value like these changes nothing");
		assert_eq!(warnings(vec!["é".repeat(5000).into()]), [format!("playback: Hit.TextLabel.Font: \"{}... is not one of its values, so it changes nothing", "é".repeat(79))]);
	}

	/// A value that is none of an old name's changes nothing and is named in a warning, once; the other changes count.
	#[test]
	fn a_value_an_old_name_does_not_have_is_left_out_with_a_warning() {
		use rbx_dom_weak::InstanceBuilder;
		let mut model = crate::scene::build::ModelBuilder::new("Hit");
		model.child(model.model, InstanceBuilder::new("TextLabel"));
		model.child(model.model, InstanceBuilder::new("ScreenGui"));
		model.child(model.model, InstanceBuilder::new("Part"));
		let mut document = model.into_document();
		let playback: Playback = serde_json::from_value(serde_json::json!({
			"actions": [
				{"at": 0, "target": "Hit.TextLabel", "set": {"Font": 999, "TextSize": 30}},
				{"at": 0.1, "target": "Hit.TextLabel", "set": {"Font": 999}},
				{"at": 0, "target": "Hit.ScreenGui", "set": {"IgnoreGuiInset": 1}},
				{"at": 0, "target": "Hit.Part", "set": {"BrickColor": 7}},
			],
			"tweens": [{"target": "Hit.TextLabel", "property": "Font", "to": 100, "at": 0, "duration": 1}],
		})).unwrap();
		let resolved = playback.resolve_at(&document, 0.5).unwrap();
		let mut scene = Scene::default();
		resolved.apply_history(&document, &mut scene);
		let named = |what: &str| format!("playback: Hit.{what} is not one of its values, so it changes nothing");
		assert_eq!(scene.warnings, [named("TextLabel.Font: 999"), named("ScreenGui.IgnoreGuiInset: 1"), named("Part.BrickColor: 7"), named("TextLabel.Font: 100")]);
		let read = |document: &Document, path: &str, property: &str| authored(document.dom.get_by_ref(resolve(document, path).unwrap()[0]).unwrap(), property);
		let held = |document: &Document| [read(document, "Hit.TextLabel", "FontFace"), read(document, "Hit.ScreenGui", "ScreenInsets"), read(document, "Hit.Part", "Color")];
		let before = held(&document);
		resolved.apply_state(&mut document).unwrap();
		assert_eq!(held(&document), before);
		assert_eq!(read(&document, "Hit.TextLabel", "TextSize"), Some(serde_json::json!(30.0)));
	}
