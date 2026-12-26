	use super::*;

	fn chrome() -> Chrome {
		Chrome { device: Device::Desktop, name: "Player".into(), stats: Vec::new(), switches: [true; 4], turns: Vec::new(), humanoid: None, origin: Origin::default() }
	}

	#[test]
	fn the_band_follows_chat_and_the_device() {
		let mut chrome = chrome();
		assert_eq!(chrome.band_start(), 164.0);
		// (a frame after the Unibar)
		for (before, off, on) in [(0, 164.0, 120.0), (1, 164.0, 120.0), (2, 138.0, 145.0), (4, 128.0, 155.0), (9, 120.0, 163.0)] {
			chrome.turns = vec![(before, Switch::Chat, false)];
			chrome.switches[0] = true;
			assert_eq!(chrome.band_start(), off, "{before} frames after chat is turned off");
			chrome.turns = vec![(before, Switch::Chat, true)];
			chrome.switches[0] = false;
			assert_eq!(chrome.band_start(), on, "{before} frames after chat is turned on");
		}
		chrome.turns = vec![(9, Switch::Chat, false)];
		chrome.device = Device::Gamepad;
		assert_eq!(chrome.band_start(), 0.0);
	}

	/// The r-interfaces there are: v0.15.0, d828959 (chat late), 301350c (calls and hits late) and 9817fc4 (all as a client).
	const R_INTERFACES: [Timing; 4] = [
		Timing { chat: false, calls: false, hits: false, bursts: false, adds: false },
		Timing { chat: true, calls: false, hits: false, bursts: false, adds: false },
		Timing { chat: true, calls: true, hits: true, bursts: false, adds: false },
		CLIENT,
	];
	const CLIENT: Timing = Timing { chat: true, calls: true, hits: true, bursts: true, adds: true };

	#[test]
	fn the_fixture_puts_the_state_then_each_frames_changes() {
		let mut chrome = chrome();
		chrome.name = "The \"Rival\"".into();
		chrome.switches = [false, true, true, false];
		chrome.stats = vec![
			Stat { class: "IntValue", name: "Coins".into(), value: StatValue::Number(1234.0) },
			Stat { class: "NumberValue", name: "Time".into(), value: StatValue::Number(0.5) },
			Stat { class: "StringValue", name: "Rank".into(), value: StatValue::Text("Gold".into()) },
			Stat { class: "BoolValue", name: "Ready".into(), value: StatValue::Flag(true) },
		];
		chrome.humanoid = Some(Humanoid { health: 75.0, max: 100.0, flashes: vec![Flash { before: 21, from: 1.0 }] });
		chrome.turns = vec![(10, Switch::PlayerList, false)];
		let fixture = chrome.drawn_by(Timing::default());
		assert!(fixture.contains("-- device desktop\n") && fixture.contains("\tPlayer.DisplayName = \"The \\\"Rival\\\"\"\n"), "{fixture}");
		assert!(fixture.contains("StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Chat, false)"), "{fixture}");
		assert!(fixture.contains("StarterGui:SetCore(\"TopbarEnabled\", false)"), "{fixture}");
		assert!(!fixture.contains("CoreGuiType.Health, false"), "{fixture}");
		assert!(fixture.contains("Stat.Name = \"Coins\" Stat.Value = 1234.0"), "{fixture}");
		assert!(fixture.contains("Stat.Name = \"Ready\" Stat.Value = true"), "{fixture}");
		assert!(fixture.contains("\tHumanoid.MaxHealth = 100.0\n\tHumanoid.Health = 37.5\n\tHumanoid.Health = 75.0\n\tPlayer.Character = Character\n"), "{fixture}");
		assert!(fixture.contains("[40] = function() Flash() end,"), "{fixture}");
		assert!(fixture.contains("[50] = function() StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.PlayerList, false) end,"), "{fixture}");
	}

	/// The flash of trains of hits, frame by frame, as a 0.747 client has it (hits in the Heartbeats of these frames, an earlier
	/// flash over; its ImageTransparency in 180ths, cut down, from the first hit's frame on; r-interface's data/studio/
	/// topbar-motion.json): while it comes up further hits change nothing, at its fullest they hold it, in its fade they start it
	/// again from where it is.
	#[test]
	fn flashes_follow_a_client_through_trains_of_hits() {
		let trains: [(&[u32], &[u16]); 8] = [
			(&[0, 6], &[180, 149, 120, 90, 59, 30, 0, 0, 0, 5, 12, 18, 23]),
			(&[0, 7], &[180, 149, 120, 90, 59, 30, 0, 0, 0, 5, 12, 18, 23]),
			(&[0, 8], &[180, 149, 120, 90, 59, 30, 0, 0, 0, 0, 5, 12, 18]),
			(&[0, 9], &[180, 149, 120, 90, 59, 30, 0, 0, 0, 0, 0, 5, 12]),
			(&[0, 10], &[180, 149, 120, 90, 59, 30, 0, 0, 0, 5, 5, 5, 4, 3, 2, 1, 0, 0, 0, 5, 12, 18]),
			(&[0, 1, 8, 14, 15, 18], &[180, 149, 120, 90, 59, 30, 0, 0, 0, 0, 5, 12, 18, 23, 23, 20, 16, 12, 7, 4, 0, 0, 0, 5, 12]),
			(&[0, 7, 8, 9, 10, 11], &[180, 149, 120, 90, 59, 30, 0, 0, 0, 0, 0, 0, 0, 5, 12, 18]),
			(
				&[0, 22, 23, 28, 30, 32, 54, 55],
				&[
					180, 149, 120, 90, 59, 30, 0, 0, 0, 5, 12, 18, 23, 30, 36, 41, 48, 54, 59, 66, 72, 77, 77, 65, 52, 39, 25, 13, 0, 0, 0, 0, 0, 0, 5, 12, 18, 23, 30, 36, 41, 48, 54, 59, 66, 72, 77, 84, 90, 95, 102, 108, 113, 120, 120, 100, 79, 59, 40, 20, 0, 0, 0, 5,
				],
			),
		];
		for (hits, shown) in trains {
			let mut health = 450.0;
			// (one long before them, the session's first)
			let mut changes: Vec<(f32, Option<(f64, f64)>)> = vec![(0.0, Some((health, 500.0)))];
			for hit in hits {
				health -= 30.0;
				changes.push(((100 + hit) as f32 / 60.0, Some((health, 500.0))));
			}
			let flashes = flashes(&Steps { file: true, changes: Vec::new() }, &Steps { file: Some((500.0, 500.0)), changes });
			for (frame, shown) in shown.iter().enumerate() {
				let now = 100.0 + frame as f64;
				let &(_, start, from) = flashes.iter().rev().find(|(at, ..)| frames_between(*at as f64 * 60.0, now) >= 0).expect("a flash");
				let flash = Flash { before: frames_between(start, now), from };
				assert!((flash.shown().transparency() * 180.0 - *shown as f64).abs() < 1.01, "{hits:?} frame {frame}: {flash:?}, {shown} of 180");
			}
		}
	}

	/// The Unibar after trains of calls turning chat off and on, frame by frame, as a 0.747 client has it (calls in the Heartbeats
	/// of these frames; its width from the frame after the first one's on; r-interface's data/studio/topbar-motion.json).
	#[test]
	fn the_unibar_follows_a_client_through_trains_of_calls() {
		let trains: [(bool, &[u32], &[i32]); 3] = [
			(false, &[0, 12, 15, 21], &[52, 77, 80, 87, 90, 92, 93, 94, 95, 95, 95, 95, 95, 70, 67, 60, 83, 84, 89, 91, 93, 94, 69, 66, 60, 57, 55, 54, 53, 52]),
			(true, &[0, 3, 4], &[96, 70, 67, 60, 83, 59, 60, 56, 55, 53, 53, 52]),
			(false, &[0, 7, 9, 10, 11, 18], &[52, 77, 80, 87, 90, 92, 93, 94, 69, 66, 85, 61, 87, 85, 91, 92, 93, 94, 95, 70, 66, 60, 57, 55, 54, 53, 52]),
		];
		for (first, calls, widths) in trains {
			for (frame, width) in widths.iter().enumerate() {
				let mut chrome = chrome();
				chrome.switches[0] = first;
				let mut on = first;
				for call in calls {
					on = !on;
					chrome.turns.extend((frame as u32).checked_sub(*call).map(|before| (before, Switch::Chat, on)));
				}
				assert_eq!(chrome.unibar(0).edge() - 68, *width, "{calls:?} frame {frame}");
			}
		}
	}

	/// A client's recording: the local player (DisplayName by a playback's set) with stats, a character whose Humanoid
	/// holds `health`, the switches all on; what `actions` then change.
	pub(crate) fn recording(health: f32, actions: serde_json::Value) -> (Document, super::super::playback::Playback) {
		use crate::scene::build::ModelBuilder;
		use crate::scene::build::PartSpec;
		use rbx_dom_weak::InstanceBuilder;
		let mut model = ModelBuilder::new("Scene");
		let me = model.child(model.model, InstanceBuilder::new("Model").with_name("Me"));
		let head = model.part(&PartSpec { name: "Head".into(), ..Default::default() });
		model.dom.transfer_within(head, me);
		model.child(me, InstanceBuilder::new("Humanoid").with_property("Health_XML", health));
		let root = model.dom.root_ref();
		let players = model.dom.insert(root, InstanceBuilder::new("Players").with_name("~Players"));
		let player = model.dom.insert(players, InstanceBuilder::new("Player").with_name("Player").with_property("Character", Variant::Ref(me)));
		let stats = model.dom.insert(player, InstanceBuilder::new("Folder").with_name("leaderstats"));
		model.dom.insert(stats, InstanceBuilder::new("IntValue").with_name("Coins").with_property("Value", 120i64));
		model.dom.insert(stats, InstanceBuilder::new("StringValue").with_name("Rank").with_property("Value", "Gold".to_string()));
		model.dom.insert(root, InstanceBuilder::new("StarterGui").with_name("~StarterGui").with_property("Chat", true).with_property("PlayerList", true).with_property("Health", true).with_property("TopbarEnabled", true));
		let mut document = model.into_document();
		document.play = true;
		let playback: super::super::playback::Playback = serde_json::from_value(serde_json::json!({ "actions": actions, "play": true })).unwrap();
		(document, playback)
	}

	/// The chrome of a moment, from the document at it.
	fn at(document: &mut Document, playback: &super::super::playback::Playback, time: f32) -> Chrome {
		let resolved = playback.resolve_at(document, time).unwrap();
		let undo = resolved.apply_state(document).unwrap();
		let chrome = read(document, &resolved, Device::Desktop).expect("a recording of play");
		undo.restore(document);
		chrome
	}

	#[test]
	fn a_recording_becomes_the_chrome_at_a_moment() {
		let (mut document, playback) = recording(
			100.0,
			serde_json::json!([
				{"at": 0, "set": {"DisplayName": "The Player"}, "target": "~Players.Player"},
				{"at": 0.2, "set": {"Health": 60}, "target": "Scene.Me.Humanoid"},
				{"at": 0.5, "set": {"Chat": false}, "target": "~StarterGui"},
				{"at": 0.6, "set": {"Health": 40}, "target": "Scene.Me.Humanoid"},
				{"at": 0.6, "set": {"Value": 135}, "target": "~Players.Player.leaderstats.Coins"}
			]),
		);
		let chrome = at(&mut document, &playback, 0.7);
		assert_eq!(chrome.name, "The Player");
		assert_eq!(chrome.stats, [Stat { class: "IntValue", name: "Coins".into(), value: StatValue::Number(135.0) }, Stat { class: "StringValue", name: "Rank".into(), value: StatValue::Text("Gold".into()) }]);
		assert_eq!(chrome.turns, [(12, Switch::Chat, false)]);
		assert!(!chrome.on(Switch::Chat) && chrome.on(Switch::PlayerList) && chrome.band_start() == 120.0);
		let humanoid = chrome.humanoid.expect("its character's Humanoid");
		// (the first hit's a frame ahead, the second's from where its fade is)
		assert_eq!(humanoid, Humanoid { health: 40.0, max: 100.0, flashes: vec![Flash { before: 31, from: 1.0 }, Flash { before: 6, from: faded(16) }] });
		// before the moment's window nothing is the recording's: the file's state
		let early = at(&mut document, &playback, 0.05);
		assert!(early.turns.is_empty() && early.humanoid.as_ref().expect("its Humanoid").flashes.is_empty() && early.on(Switch::Chat));
		// 2 s on, the flashes are long over
		let late = at(&mut document, &playback, 2.0);
		assert!(late.turns.is_empty() && !late.on(Switch::Chat));
		assert_eq!(late.humanoid, Some(Humanoid { health: 40.0, max: 100.0, flashes: Vec::new() }));
	}

	/// The GUI is the frame's the world shows: a moment rounded to just before a frame shows the frame before, for both.
	#[test]
	fn the_chrome_is_the_frames_the_world_shows() {
		// (a first hit long before, whose bar and flash have loaded)
		let (mut document, playback) = recording(
			100.0,
			serde_json::json!([
				{"at": 0.1, "set": {"Health": 90}, "target": "Scene.Me.Humanoid"},
				{"at": 0.2, "set": {"Health": 100}, "target": "Scene.Me.Humanoid"},
				{"at": 1.53333, "set": {"Health": 60}, "target": "Scene.Me.Humanoid"}
			]),
		);
		for (time, hurt) in [(1.53333f32, false), (92.0 / 60.0, true), (1.54, true)] {
			let resolved = playback.resolve_at(&document, time).unwrap();
			let undo = resolved.apply_state(&mut document).unwrap();
			let humanoid = document.dom.descendants().find(|instance| instance.class == "Humanoid").unwrap();
			let world = props::f32(humanoid, "Health", 100.0) < 100.0;
			let chrome = read(&document, &resolved, Device::Desktop).unwrap().humanoid.unwrap();
			undo.restore(&mut document);
			assert_eq!((world, chrome.health < 100.0, !chrome.flashes.is_empty()), (hurt, hurt, hurt), "at {time}");
		}
		// far into a recording, where two f32 times a frame apart no longer differ by a frame to the microsecond
		let (mut document, playback) = recording(100.0, serde_json::json!([{"at": 600.0, "set": {"Health": 60}, "target": "Scene.Me.Humanoid"}]));
		let chrome = at(&mut document, &playback, 600.0 + 20.0 / 60.0);
		assert_eq!(chrome.humanoid.unwrap().flashes, [Flash { before: 21, from: 1.0 }]);
	}

	#[test]
	fn a_drop_while_health_is_off_is_seen_when_it_returns() {
		let (mut document, playback) = recording(
			100.0,
			serde_json::json!([
				{"at": 0.2, "set": {"Health": false}, "target": "~StarterGui"},
				{"at": 0.3, "set": {"Health": 30}, "target": "Scene.Me.Humanoid"},
				{"at": 0.5, "set": {"Health": true}, "target": "~StarterGui"}
			]),
		);
		let flashes = |chrome: &Chrome| chrome.humanoid.as_ref().expect("its character's Humanoid").flashes.clone();
		// the drop itself flashes nothing, and the frame of the call that turns Health on shows neither bar nor flash
		assert_eq!(flashes(&at(&mut document, &playback, 29.0 / 60.0)), []);
		let call = at(&mut document, &playback, 0.5);
		assert_eq!((call.shown().health, call.shown().flash), (None, FlashShown::None));
		// (the recording's first, and so a frame ahead of one found later)
		let chrome = at(&mut document, &playback, 0.6);
		assert_eq!(flashes(&chrome), [Flash { before: 6, from: 1.0 }]);
		assert_eq!(chrome.shown().health, Some((30.0, 100.0)));
		let fixture = chrome.drawn_by(Timing::default());
		assert!(fixture.contains("[55] = function() Flash() end,") && !fixture.contains("CoreGuiType.Health"), "{fixture}");
		let off = at(&mut document, &playback, 0.45).drawn_by(Timing::default());
		assert!(off.contains("StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Health, false)") && !off.contains("Flash"), "{off}");
	}

	/// The local player's health is its character's, whichever it has then: a new character with that much less health
	/// flashes, and its first hit is not the recording's first.
	#[test]
	fn the_health_is_that_of_the_character_the_player_has() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		let mut model = ModelBuilder::new("Scene");
		let [me, _] = [("Me", 100.0f32), ("Again", 90.0)].map(|(name, health)| {
			let rig = model.child(model.model, InstanceBuilder::new("Model").with_name(name));
			let head = model.part(&PartSpec { name: "Head".into(), ..Default::default() });
			model.dom.transfer_within(head, rig);
			model.child(rig, InstanceBuilder::new("Humanoid").with_property("Health_XML", health));
			rig
		});
		let root = model.dom.root_ref();
		let players = model.dom.insert(root, InstanceBuilder::new("Players").with_name("~Players"));
		model.dom.insert(players, InstanceBuilder::new("Player").with_name("Player").with_property("Character", Variant::Ref(me)));
		model.dom.insert(root, InstanceBuilder::new("StarterGui").with_name("~StarterGui"));
		let mut document = model.into_document();
		document.play = true;
		let playback: super::super::playback::Playback = serde_json::from_value(serde_json::json!({ "play": true, "actions": [
			// (as a recording has it: a Humanoid out of the world until its character comes)
			{"at": 0.0, "parent": "", "target": "Scene.Again.Humanoid"},
			{"at": 0.5, "set": {"Health": 60}, "target": "Scene.Me.Humanoid"},
			{"at": 1.5, "parent": "", "target": "Scene.Me.Humanoid"},
			{"at": 1.5, "parent": "Scene.Again", "target": "Scene.Again.Humanoid"},
			{"at": 1.5, "set": {"Character": "Scene.Again"}, "target": "~Players.Player"},
			{"at": 2.0, "set": {"Health": 80}, "target": "Scene.Again.Humanoid"},
			{"at": 2.2, "parent": "Scene.Me", "target": "Scene.Me.Humanoid"},
			{"at": 2.2, "set": {"Character": "Scene.Me"}, "target": "~Players.Player"}
		] }))
		.unwrap();
		let mut humanoid = |time: f32| at(&mut document, &playback, time).humanoid.expect("a Humanoid");
		let is = |health: f64, flashes: &[(i64, f64)]| Humanoid { health, max: 100.0, flashes: flashes.iter().map(|&(before, from)| Flash { before, from }).collect() };
		// read from the end of the recording as from its start; the last character 20 lower than the one before, in its flash's fade
		assert_eq!(humanoid(2.2 + 4.0 / 60.0), is(60.0, &[(16, 1.0), (4, faded(3))]));
		assert_eq!(humanoid(0.55), is(60.0, &[(4, 1.0)]));
		// a rise flashes nothing; its first hit does, with no frame sooner
		assert_eq!(humanoid(1.6), is(90.0, &[]));
		assert_eq!(humanoid(2.05), is(80.0, &[(3, 1.0)]));
	}

	/// A client's first hit, frame by frame, against a later one (R15, 0.747 clients, presented frames, kit probe/r-object-R15): the
	/// bar's health and the ImageTransparency drawn from the hit's own frame on (100 and 1: nothing drawn). The first flash comes
	/// up a frame sooner and draws nothing in its own frame, and the bar shows from the third, their images loading; a later
	/// hit's bar shows in its own frame and its flash starts from 1.
	#[test]
	fn the_clients_first_flash_is_a_frame_sooner_and_loads_in_its_first() {
		let (mut document, playback) = recording(
			100.0,
			serde_json::json!([
				{"at": 3.0, "set": {"Health": 60}, "target": "Scene.Me.Humanoid"},
				{"at": 4.5, "set": {"Health": 100}, "target": "Scene.Me.Humanoid"},
				{"at": 5.5, "set": {"Health": 60}, "target": "Scene.Me.Humanoid"}
			]),
		);
		let drawn = |document: &mut Document, frame: i64| {
			let chrome = at(document, &playback, frame as f32 / 60.0);
			(chrome.shown().health.map(|(health, _)| health), chrome.shown().flash.transparency())
		};
		// (the client's rows: first 1, 4/6, 3/6, 2/6, 1/6, 0, 0, 0, then its fade, the bar from the third; later 1, 5/6, 4/6, ...)
		let first = [1.0, 4.0 / 6.0, 3.0 / 6.0, 2.0 / 6.0, 1.0 / 6.0, 0.0, 0.0, 0.0, 1.0 / 30.0];
		let later = [1.0, 5.0 / 6.0, 4.0 / 6.0, 3.0 / 6.0, 2.0 / 6.0, 1.0 / 6.0, 0.0, 0.0, 0.0, 1.0 / 30.0];
		assert_eq!(drawn(&mut document, 179), (Some(100.0), 1.0));
		for (hit, rows, bar) in [(180, first.as_slice(), 2), (330, later.as_slice(), 0)] {
			for (k, transparency) in rows.iter().enumerate() {
				let (health, shown) = drawn(&mut document, hit + k as i64);
				let bar_health = if k < bar { 100.0 } else { 60.0 };
				assert!(health == Some(bar_health) && (shown - transparency).abs() < 1e-6, "hit at {hit}, frame {k}: {health:?} {shown}, the client {bar_health} {transparency}");
			}
		}
	}

	/// What makes a client's flashes (R15, 0.747 clients): its bar holds 100 of 100 before the player's first character and
	/// keeps the last one's while it has none, and a drop counts against the MaxHealth the bar held.
	#[test]
	fn the_bar_starts_at_100_and_keeps_a_gone_characters_health() {
		let health = |file: Option<(f64, f64)>, changes: &[(f32, Option<(f64, f64)>)]| Steps { file, changes: changes.to_vec() };
		let on = Steps { file: true, changes: Vec::new() };
		let starts = |flashes: Vec<(f32, f64, f64)>| flashes.iter().map(|&(_, start, _)| (start * 1000.0).round() / 1000.0).collect::<Vec<_>>();
		// a character at 50 of 100 coming to none flashes, the first (a frame sooner); a hit later counts from its own frame
		assert_eq!(starts(flashes(&on, &health(None, &[(0.5, Some((50.0, 100.0))), (1.5, Some((30.0, 100.0)))]))), [29.0, 90.0]);
		// one at 96 does not; one at 90 of 1000 does (10 of the bar's 100); one the recording starts with at 50 does, in its first frame
		assert_eq!(starts(flashes(&on, &health(None, &[(0.5, Some((96.0, 100.0)))]))), [] as [f64; 0]);
		assert_eq!(starts(flashes(&on, &health(None, &[(0.5, Some((90.0, 1000.0))), (1.5, Some((900.0, 1000.0))), (2.5, Some((850.0, 1000.0)))]))), [29.0, 150.0]);
		assert_eq!(starts(flashes(&on, &health(Some((50.0, 100.0)), &[]))), [-1.0]);
		// at 40, then none, then a character at 60: nothing (the bar kept 40)
		assert_eq!(starts(flashes(&on, &health(Some((100.0, 100.0)), &[(0.2, Some((40.0, 100.0))), (0.5, None), (1.0, Some((60.0, 100.0)))]))), [11.0]);
		// a drop found as Health is turned on, the first: from the frame of the call (a later one's a frame after)
		let off_on = Steps { file: false, changes: vec![(0.5, true)] };
		assert_eq!(starts(flashes(&off_on, &health(Some((100.0, 100.0)), &[(0.3, Some((60.0, 100.0)))]))), [30.0]);
	}

	/// The recording's chrome at each of its first frames.
	pub(crate) fn frames(document: &mut Document, playback: &super::super::playback::Playback, count: u32) -> Vec<Chrome> {
		(0..count).map(|frame| at(document, playback, frame as f32 / 60.0)).collect()
	}

	/// The frames' states as a clip asks for them: each once, in the frames that show it.
	fn stretches(frames: &[Chrome]) -> Vec<Stretch<'_>> {
		let mut stretches: Vec<(String, Stretch)> = Vec::new();
		for chrome in frames {
			let frame = chrome.frame().expect("a frame of a recording");
			let picture = chrome.picture();
			match stretches.iter().position(|(drawn, _)| *drawn == picture) {
				Some(index) if index + 1 == stretches.len() => stretches[index].1.last = frame,
				Some(_) => {}
				None => stretches.push((picture, Stretch { first: frame, last: frame, chrome })),
			}
		}
		stretches.into_iter().map(|(_, stretch)| stretch).collect()
	}

	#[test]
	fn a_moments_chrome_tells_the_frames_after_it() {
		let (mut document, playback) = recording(
			100.0,
			serde_json::json!([
				{"at": 0, "set": {"DisplayName": "The Player"}, "target": "~Players.Player"},
				{"at": 0.2, "set": {"Health": 60}, "target": "Scene.Me.Humanoid"},
				{"at": 0.5, "set": {"Chat": false}, "target": "~StarterGui"},
				{"at": 0.6, "set": {"Health": 40}, "target": "Scene.Me.Humanoid"},
				{"at": 0.7, "set": {"Health": 41}, "target": "Scene.Me.Humanoid"},
				{"at": 0.9, "set": {"Value": 135}, "target": "~Players.Player.leaderstats.Coins"}
			]),
		);
		let frames = frames(&mut document, &playback, 80);
		for (frame, chrome) in frames.iter().enumerate() {
			let later = frames[0].later(frame as f32 / 60.0).expect("the recording says");
			assert_eq!(later, *chrome, "frame {frame}");
			assert_eq!(later.frame(), Some(frame as i64));
			assert_eq!(later.picture(), chrome.picture(), "frame {frame}");
		}
		// a moment between two frames shows the first of them
		assert_eq!(frames[0].later(0.21), Some(frames[12].clone()));
	}

	/// r-engine writes a property that changes every frame as a tween's keys (their times to five decimals, those on a line left
	/// out): a frame's health is the one at that frame, not a part of the way to the next one's.
	#[test]
	fn health_that_changes_every_frame_is_each_frames_own() {
		let (mut document, mut playback) = recording(100.0, serde_json::json!([]));
		playback.tweens = serde_json::from_value(serde_json::json!([{"target": "Scene.Me.Humanoid", "property": "Health", "keys": [
			{"at": 0.68333, "value": 100.0}, {"at": 0.7, "value": 60.0}, {"at": 0.73333, "value": 60.0}, {"at": 0.75, "value": 58.0}, {"at": 0.85, "value": 70.0}, {"at": 0.86667, "value": 40.0}
		]}])).unwrap();
		let shown = |chrome: &Chrome| chrome.humanoid.clone().map(|humanoid| (humanoid.health, humanoid.flashes)).expect("its Humanoid");
		let flash = |before: i64, from: f64| Flash { before, from };
		// the frame before the hit (41) shows none of it; the hit is the recording's first, whose own frame draws neither the
		// flash nor the bar, and the next the flash alone
		assert_eq!(shown(&at(&mut document, &playback, 41.0 / 60.0)), (100.0, vec![]));
		assert_eq!(shown(&at(&mut document, &playback, 42.0 / 60.0)), (100.0, vec![]));
		assert_eq!(shown(&at(&mut document, &playback, 43.0 / 60.0)), (100.0, vec![flash(2, 1.0)]));
		assert_eq!(shown(&at(&mut document, &playback, 44.0 / 60.0)), (60.0, vec![flash(3, 1.0)]));
		// it rises 2 a frame, and a drop of 30 in the flash's fade starts it again
		for frame in 45..52 {
			let (health, flashes) = shown(&at(&mut document, &playback, frame as f32 / 60.0));
			assert!((health - (58.0 + 2.0 * (frame - 45) as f64)).abs() < 0.01 && flashes == [flash(frame - 41, 1.0)], "frame {frame}: {health}, {flashes:?}");
		}
		let late = at(&mut document, &playback, 52.0 / 60.0);
		assert_eq!(shown(&late), (40.0, vec![flash(11, 1.0), flash(0, faded(2))]));
		assert_eq!(at(&mut document, &playback, 0.0).later(52.0 / 60.0), Some(late));
	}

	#[test]
	fn a_hits_frames_are_one_run() {
		let (mut document, playback) = recording(
			100.0,
			serde_json::json!([
				{"at": 0.5, "set": {"Health": 60}, "target": "Scene.Me.Humanoid"},
				{"at": 0.6, "set": {"Value": 135}, "target": "~Players.Player.leaderstats.Coins"},
				{"at": 2.0, "set": {"Health": 40}, "target": "Scene.Me.Humanoid"}
			]),
		);
		let frames = frames(&mut document, &playback, 200);
		let stretches = stretches(&frames);
		// full health, the first hit's own frame too (neither its flash nor the bar draws yet); its flash without the bar, three
		// shades coming up with it, its fullest, with the stat's new value its fullest, 29 shades of its fade; settled. The
		// second's none yet, five coming up, its fullest, its fade's 29; settled as it began
		assert_eq!(stretches.len(), 1 + 1 + 3 + 1 + 1 + 29 + 1 + 1 + 5 + 1 + 29);
		for timing in R_INTERFACES {
			let runs = super::runs(&stretches, 120, timing);
			assert_eq!(runs.iter().map(|run| (run.drawn.len(), run.frames)).collect::<Vec<_>>(), [(37, 39), (36, 38)], "{timing:?}");
			// full health in the frame before the hit, and every state in a frame after the one before it
			assert!(runs[0].drawn.iter().enumerate().all(|(place, (index, _))| place == *index) && runs[0].drawn.windows(2).all(|pair| pair[0].1 < pair[1].1));
			// hit in the hit's own frame (the run's frame 60 is the recording's 29), which it does not draw, the bar from the hit's
			// third frame, and the stat's new value in the frame that shows it (36 is 0.6 s)
			let fixture = &runs[0].fixture;
			assert!(fixture.contains("[61] = function() Flash() end,") && runs[0].drawn[1].1 == 2, "{fixture}");
			assert!(fixture.contains("[63] = function() for V = Humanoid.Health, 60.0, -4.0 do Humanoid.Health = V end Humanoid.Health = 60.0 end,"), "{fixture}");
			assert!(fixture.contains("[67] = function() Stats:GetChildren()[1].Value = 135.0 end,"), "{fixture}");
		}
		// a run draws so many frames at most
		let short = super::runs(&stretches, 16, Timing::default());
		assert!(short.iter().all(|run| run.frames <= 16) && short.iter().map(|run| run.drawn.len()).sum::<usize>() == stretches.len());
	}

	/// With an r-interface that shows a call made in a Heartbeat a frame later itself, the fixture makes each when it was made; with
	/// one that does not, it makes what a client shows late a frame later. Its flashes alike.
	#[test]
	fn the_fixture_is_written_for_the_r_interface_that_draws_it() {
		let mut chrome = chrome();
		chrome.turns = vec![(20, Switch::Chat, false), (15, Switch::PlayerList, false), (10, Switch::PlayerList, true), (5, Switch::Health, false), (0, Switch::Health, true)];
		let has = |fixture: &str, lines: &[&str]| {
			for line in lines {
				assert!(fixture.contains(line), "{line} in {fixture}");
			}
		};
		let call = |frame: u32, call: &str| format!("[{frame}] = function() StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.{call}) end,");
		let early = chrome.drawn_by(R_INTERFACES[0]);
		has(&early, &[&call(41, "Chat, false"), &call(45, "PlayerList, false"), &call(51, "PlayerList, true"), "\tStarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Health, false)\n"]);
		assert!(!early.contains("Health, true"), "not shown yet: {early}");
		has(&chrome.drawn_by(R_INTERFACES[1]), &[&call(40, "Chat, false"), &call(51, "PlayerList, true")]);
		for late in [R_INTERFACES[2], CLIENT] {
			has(&chrome.drawn_by(late), &[&call(40, "Chat, false"), &call(45, "PlayerList, false"), &call(50, "PlayerList, true"), &call(60, "Health, true")]);
		}
		// a flash: a run's first hit counts from the frame before its Heartbeat's, with each of them
		chrome.turns.clear();
		let flash = |before: i64, from: f64| Some(Humanoid { health: 60.0, max: 100.0, flashes: vec![Flash { before, from }] });
		let hit = |frame: u32| format!("[{frame}] = function() Flash() end,");
		chrome.humanoid = flash(10, 1.0);
		R_INTERFACES.iter().for_each(|r_interface| has(&chrome.drawn_by(*r_interface), &[&hit(51)]));
		// one started again in a fade: the flash that fades and it, the second a frame sooner with an r-interface whose hits are late, which
		// looks at the fade a frame sooner too
		chrome.humanoid = flash(3, faded(10));
		R_INTERFACES[..2].iter().for_each(|r_interface| has(&chrome.drawn_by(*r_interface), &[&hit(40), &hit(58)]));
		R_INTERFACES[2..].iter().for_each(|r_interface| has(&chrome.drawn_by(*r_interface), &[&hit(39), &hit(57)]));
		// in the frame it counts from it shows where the fade was: no hit yet, with an r-interface whose hits are not late
		chrome.humanoid = flash(0, faded(10));
		R_INTERFACES[..2].iter().for_each(|r_interface| has(&chrome.drawn_by(*r_interface), &[&hit(43)]));
		R_INTERFACES[2..].iter().for_each(|r_interface| has(&chrome.drawn_by(*r_interface), &[&hit(42), &hit(60)]));
		// one held: with an r-interface that holds none, that of a hit whose fade starts when its does
		chrome.humanoid = flash(3, 0.0);
		R_INTERFACES[..3].iter().for_each(|r_interface| has(&chrome.drawn_by(*r_interface), &[&hit(51)]));
		has(&chrome.drawn_by(CLIENT), &[&hit(51), &hit(57)]);
		// while Health is off there is none, and the character has its health, and is followed, before Health goes off
		chrome.switches[2] = false;
		for r_interface in R_INTERFACES {
			let fixture = chrome.drawn_by(r_interface);
			assert!(!fixture.contains("Flash") && fixture.find("Player.Character = Character").unwrap() < fixture.find("Health, false)").unwrap(), "{fixture}");
		}
	}

	/// After several calls of chat an r-interface that takes each call's steps anew is given the one call that leaves the Unibar nearest
	/// to where a client has it, with chat's glyph as there.
	#[test]
	fn an_older_r_interfaces_unibar_is_near_a_clients() {
		let mut chrome = chrome();
		// off and, a frame later, on again: in the frame after, at 160 on its way to 164
		chrome.turns = vec![(2, Switch::Chat, false), (1, Switch::Chat, true)];
		assert_eq!(chrome.unibar(0).shown(), UnibarShown::At(160, true));
		let calls = |timing: Timing| chrome.drawn_by(timing).lines().filter(|line| line.contains("] = function() StarterGui")).map(|line| line.trim().to_string()).collect::<Vec<_>>();
		let call = |frame: u32, on: bool| format!("[{frame}] = function() StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Chat, {on}) end,");
		assert_eq!(calls(R_INTERFACES[0]), [call(56, true)]);
		assert_eq!(calls(R_INTERFACES[1]), [call(55, true)]);
		assert_eq!(calls(R_INTERFACES[2]), [call(55, true)]);
		assert!(chrome.drawn_by(R_INTERFACES[2]).contains("\tStarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Chat, false)\n"));
		assert_eq!(calls(CLIENT), [call(58, false), call(59, true)]);
	}

	/// The ImageTransparency so many frames into a fade.
	fn faded(frames: i64) -> f64 {
		FlashShown::Fading(frames, false).transparency()
	}

	/// Whatever a recording does, every state is drawn once, by a run that shows in that frame what the state's own fixture
	/// does, and few runs do it.
	#[test]
	fn runs_show_what_each_states_own_fixture_does() {
		let mut seed = 7u64;
		let mut random = move |below: u64| {
			seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
			(seed >> 33) % below
		};
		for case in 0..12 {
			let mut actions = vec![serde_json::json!({"at": 0, "set": {"DisplayName": "The Player"}, "target": "~Players.Player"})];
			let mut health = 100.0f64;
			let mut frame = 0;
			while frame < 220 {
				frame += 1 + random(if case % 2 == 0 { 4 } else { 30 });
				let at = frame as f64 / 60.0;
				let action = match random(6) {
					0 | 1 => {
						health = (health - 1.0 - random(30) as f64).max(0.0);
						serde_json::json!({"at": at, "set": {"Health": health}, "target": "Scene.Me.Humanoid"})
					}
					2 => {
						health = (health + random(40) as f64).min(100.0);
						serde_json::json!({"at": at, "set": {"Health": health}, "target": "Scene.Me.Humanoid"})
					}
					3 => serde_json::json!({"at": at, "set": {"Value": random(900)}, "target": "~Players.Player.leaderstats.Coins"}),
					4 => serde_json::json!({"at": at, "set": {"Value": format!("Rank {}", random(9))}, "target": "~Players.Player.leaderstats.Rank"}),
					_ => {
						let switch = Switch::ALL[random(4) as usize].property();
						serde_json::json!({"at": at, "set": {switch: random(2) == 0}, "target": "~StarterGui"})
					}
				};
				actions.push(action);
			}
			let (mut document, playback) = recording(100.0, serde_json::json!(actions));
			let frames = frames(&mut document, &playback, 240);
			let stretches = stretches(&frames);
			for timing in R_INTERFACES {
				// each state's own fixture has the flash, the health and the list as a client, and with an r-interface that does all as one
				// the Unibar too
				for chrome in &frames {
					let (mut shown, client) = (Script::of(chrome, timing).shown(HEARTBEATS), chrome.shown());
					if timing != CLIENT {
						assert!((shown.flash.transparency() - client.flash.transparency()).abs() < 1e-9, "case {case} {timing:?}: {shown:?}, {client:?}");
						(shown.unibar, shown.flash) = (client.unibar, client.flash);
					}
					assert_eq!(shown, client, "case {case} {timing:?}");
				}
				let runs = super::runs(&stretches, 120, timing);
				let mut drawn = vec![0; stretches.len()];
				for run in &runs {
					assert!(run.frames <= 120 && run.drawn.iter().all(|(_, frame)| *frame < run.frames));
					for (index, _) in &run.drawn {
						drawn[*index] += 1;
					}
				}
				assert!(drawn.iter().all(|&times| times == 1), "case {case} {timing:?}");
				// (an older r-interface's runs end where a hit holds a flash, starts it again or chat is turned half way)
				let most = stretches.len() / if timing == CLIENT { 8 } else { 3 } + 4;
				assert!(runs.len() <= most, "case {case} {timing:?}: {} runs for {} states", runs.len(), stretches.len());
			}
		}
	}

	#[test]
	fn a_still_of_a_place_shows_no_chrome() {
		let (mut document, playback) = recording(100.0, serde_json::json!([]));
		document.play = false;
		let resolved = playback.resolve_at(&document, 0.0).unwrap();
		assert_eq!(read(&document, &resolved, Device::Desktop), None);
	}

	#[test]
	fn luau_literals_read_back() {
		assert_eq!(luau_string("a\"b\\c\n"), "\"a\\\"b\\\\c\\n\"");
		assert_eq!(luau_number(1e21), "1e21");
		assert_eq!(luau_number(f64::NAN), "(0 / 0)");
		assert_eq!(luau_number(-f64::INFINITY), "-math.huge");
	}
