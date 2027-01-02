	/// The live check compares at the recording's precision: a frame worked out from five-decimal values and the recorded
	/// one are the same; a sixth of a stud is not (000923's NPC torso: -0.05610001 kept, -0.0561 resolved anew).
	#[test]
	fn the_live_check_compares_at_the_recordings_precision() {
		use super::same_at_recording_precision;
		let kept = "Part { cframe: Affine3A { x_axis: Vec3A(-0.05610001, -0.008889962, -0.9983858) }, size: Vec3(2.0, 2.0, 1.000002) }";
		let anew = "Part { cframe: Affine3A { x_axis: Vec3A(-0.0561, -0.00889, -0.99839) }, size: Vec3(2.0, 2.0, 1.000002) }";
		assert!(same_at_recording_precision(kept, anew));
		assert!(!same_at_recording_precision(kept, &anew.replace("-0.0561,", "-0.0571,")));
		assert!(!same_at_recording_precision(kept, &anew.replace("size", "scale")));
		assert!(same_at_recording_precision("path: \"Part2\", 1e-6", "path: \"Part2\", 0.0"));
		assert!(!same_at_recording_precision("path: \"Part2\"", "path: \"Part3\""));
	}

	/// A property whose value has a NaN in it is the same as itself: the check reported a CFrame with a NaN position as
	/// different in every frame (a lobby model's ModelMeshCFrame).
	#[test]
	fn a_nan_property_is_the_same_as_itself() {
		use super::same_variant;
		use rbx_dom_weak::types::{CFrame, Matrix3, Variant, Vector3};
		let nan = Variant::CFrame(CFrame::new(Vector3::new(f32::NAN, f32::NAN, f32::NAN), Matrix3::identity()));
		assert!(nan != nan.clone(), "(as == has it)");
		assert!(same_variant(&nan, &nan.clone()));
		assert!(!same_variant(&nan, &Variant::CFrame(CFrame::new(Vector3::new(0.0, f32::NAN, 0.0), Matrix3::identity()))));
		// and a frame worked out through joints is the recorded one at the recording's five decimals (000923's NPC torso)
		let at = |x: f32| Variant::CFrame(CFrame::new(Vector3::new(216.93982, -126.84431, -34.42862), Matrix3::new(Vector3::new(x, 0.05101, 0.99712), Vector3::new(0.0, 1.0, 0.0), Vector3::new(0.0, 0.0, 1.0))));
		assert!(same_variant(&at(-0.05610001), &at(-0.0561)));
		assert!(!same_variant(&at(-0.0571), &at(-0.0561)));
	}

	use rbx_dom_weak::types::{CFrame, Matrix3, Vector3};
	use rbx_dom_weak::{InstanceBuilder, WeakDom};

	use super::{Live, LiveFrame};
	use crate::scene::{Playback, Scene, load};

	/// An rbxm of `roots` (built under a model's root, in order).
	pub(super) fn model(roots: Vec<InstanceBuilder>) -> Vec<u8> {
		let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
		let root = dom.root_ref();
		let refs: Vec<_> = roots.into_iter().map(|builder| dom.insert(root, builder)).collect();
		let mut bytes = Vec::new();
		rbx_binary::to_writer(&mut bytes, &dom, &refs).unwrap();
		bytes
	}

	fn mover() -> InstanceBuilder {
		let emitter = InstanceBuilder::new("ParticleEmitter").with_name("Sparks").with_property("Enabled", false).with_property("Rate", 30.0f32);
		InstanceBuilder::new("Part")
			.with_name("Mover")
			.with_property("Anchored", true)
			.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 5.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("Attachment").with_name("Tip"))
			.with_child(emitter)
	}

	fn late() -> InstanceBuilder {
		InstanceBuilder::new("Part").with_name("Late").with_property("Anchored", true).with_property("Transparency", 1.0f32).with_property("CFrame", CFrame::new(Vector3::new(4.0, 2.0, 0.0), Matrix3::identity()))
	}

	/// The moment of frame `n` as a recording writes it.
	fn at(frame: u32) -> f64 {
		((frame as f64 / 60.0) * 1e5).round() / 1e5
	}

	/// What each take of the stream adds: (new roots, actions, motion), frame by frame.
	fn take(frame: u32) -> (Vec<InstanceBuilder>, Vec<serde_json::Value>, Vec<serde_json::Value>) {
		let t = at(frame);
		let mut roots = Vec::new();
		let mut actions = Vec::new();
		let mut motion = Vec::new();
		if frame == 0 {
			roots.push(mover());
		}
		if frame >= 1 {
			let x = frame as f64 * 0.5;
			motion.push(serde_json::json!({"keys": [{"at": t, "cframe": [x, 5.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]}], "target": "Mover"}));
		}
		if frame == 3 {
			actions.push(serde_json::json!({"at": t, "class": "ParticleEmitter", "enabled": true, "target": "Mover.Sparks"}));
		}
		if frame == 5 {
			roots.push(late());
			actions.push(serde_json::json!({"at": t, "set": {"Transparency": 0.0}, "target": "Late"}));
		}
		(roots, actions, motion)
	}

	/// A Trail "Ribbon" between "End0" and "End1", beside "End2" and "Beside", in a file.
	fn ribbon(lifetime: f32, min_length: f32, mode: u32) -> Vec<u8> {
		ribbon_of(lifetime, min_length, mode, 0.0)
	}

	fn ribbon_of(lifetime: f32, min_length: f32, mode: u32, max_length: f32) -> Vec<u8> {
		let trail = InstanceBuilder::new("Trail").with_name("Ribbon").with_property("Lifetime", lifetime).with_property("MinLength", min_length).with_property("MaxLength", max_length);
		model(vec![InstanceBuilder::new("Folder").with_name("World").with_child(InstanceBuilder::new("Part").with_name("Holder").with_property("Transparency", 1.0f32).with_children([
			InstanceBuilder::new("Attachment").with_name("End0"),
			InstanceBuilder::new("Attachment").with_name("End1"),
			InstanceBuilder::new("Attachment").with_name("End2"),
			InstanceBuilder::new("Attachment").with_name("Beside"),
			trail.with_property("TextureMode", rbx_dom_weak::types::Enum::from_u32(mode)),
		]))])
	}

	/// A take at frame `i` of it: how far along it is, and what a script sets on it (at which frame, what, to what; "Enabled" too).
	fn ribbon_take(i: u32, x: f64, sets: &[(u32, &str, f64)]) -> serde_json::Value {
		let end = |name: &str, y: f64| serde_json::json!({"target": format!("World.Holder.{name}"), "keys": [{"at": at(i), "cframe": [x, y, 0]}]});
		let actions = sets.iter().map(|&(when, name, value)| match name {
			"Enabled" => serde_json::json!({"at": at(when), "target": "World.Holder.Ribbon", "enabled": value > 0.0}),
			"Clear" => serde_json::json!({"at": at(when), "target": "World.Holder.Ribbon", "clear": true}),
			"End1" => serde_json::json!({"at": at(when), "target": "World.Holder.End1", "set": {"Position": [f64::from(when) * 0.13, value, 0]}}),
			_ => serde_json::json!({"at": at(when), "target": "World.Holder.Ribbon", "set": {name: value}}),
		});
		serde_json::json!({"frames": [at(i)], "motion": [end("End0", 1.0 + (x * 2.0).sin()), end("End1", -1.0)], "actions": actions.collect::<Vec<_>>()})
	}

	/// The same with the ends set, not in motion, and the second out of the world for the frames `out`.
	fn ribbon_set(i: u32, mut take: serde_json::Value, out: std::ops::Range<u32>) -> serde_json::Value {
		let target = "World.Holder.End1";
		let mut actions: Vec<_> = [(out.start, ""), (out.end, "World.Holder")].into_iter().filter(|&(when, _)| when == i && !out.is_empty())
			.map(|(_, parent)| serde_json::json!({"at": at(i), "target": target, "parent": parent})).collect();
		for motion in take["motion"].as_array().unwrap().iter().filter(|motion| motion["target"] != target || !out.contains(&i)) {
			actions.push(serde_json::json!({"at": at(i), "target": motion["target"], "set": {"Position": motion["keys"][0]["cframe"]}}));
		}
		actions.extend(take["actions"].as_array().unwrap().iter().cloned());
		(take["motion"], take["actions"]) = (serde_json::json!([]), actions.into());
		take
	}

	/// Pushes a take of it, with an Attachment in motion that the Trail never has: a scene can let go of that one's past, whatever it keeps
	/// of the Trail's.
	fn push_ribbon(live: &mut Live, file: &[u8], take: &serde_json::Value) {
		let mut take = take.clone();
		let keys: Vec<_> = take["frames"].as_array().unwrap().iter().map(|at| serde_json::json!({"at": at, "cframe": [at.as_f64().unwrap() * 6.0, 3, 0]})).collect();
		take["motion"].as_array_mut().unwrap().push(serde_json::json!({"target": "World.Holder.Beside", "keys": keys}));
		let refs = ["0", "1"].map(|end| ("World.Holder.Ribbon".to_string(), format!("Attachment{end}"), format!("World.Holder.End{end}")));
		let first = take["frames"][0] == 0.0;
		let (scene, parents, refs): (_, &[String], &[_]) = if first { (Some(file), &[String::new()], &refs) } else { (None, &[], &[]) };
		live.push(LiveFrame { scene, parents, refs, playback: &serde_json::to_vec(&take).unwrap(), camera: b"[]" }).unwrap();
	}

	/// How many keys a live scene keeps of the motion of the Trail's own ends.
	fn end_keys(live: &Live) -> [usize; 2] {
		["End0", "End1"].map(|end| live.playback.motion.iter().filter(|motion| motion.target.ends_with(end)).map(|motion| motion.keys.len()).sum())
	}

	/// The takes as one recording, with the file it is of.
	fn recorded_ribbon(file: &[u8], takes: &[serde_json::Value]) -> (load::Document, Playback) {
		let mut document = load::read_bytes(file).unwrap();
		let find = |name: &str| document.dom.descendants().find(|instance| instance.name == name).unwrap().referent();
		let (trail, ends) = (find("Ribbon"), ["End0", "End1"].map(find));
		for (index, end) in ends.into_iter().enumerate() {
			document.dom.get_by_ref_mut(trail).unwrap().properties.insert(format!("Attachment{index}").as_str().into(), rbx_dom_weak::types::Variant::Ref(end));
		}
		let all = |name: &str| takes.iter().flat_map(|take| take[name].as_array().unwrap().clone()).collect::<Vec<_>>();
		let motion: Vec<_> = (0..takes[0]["motion"].as_array().unwrap().len()).map(|end| {
			let keys = takes.iter().flat_map(|take| take["motion"][end]["keys"].as_array().unwrap().clone()).collect::<Vec<_>>();
			serde_json::json!({"target": takes[0]["motion"][end]["target"], "keys": keys})
		}).collect();
		(document, serde_json::from_value(serde_json::json!({"frames": all("frames"), "motion": motion, "actions": all("actions"), "play": true})).unwrap())
	}

	/// A Trail's points, how its texture lies on them, the length MaxLength cut off and the box of its expired points
	type LaidTrail = (Vec<crate::scene::trails::TrailPoint>, crate::scene::trails::Laid, f32, Option<(glam::Vec3, glam::Vec3)>);

	/// (none while an end is out of the world)
	fn laid(scene: &Scene) -> Option<LaidTrail> {
		assert!(scene.trails.iter().all(|trail| trail.laid == Default::default() || trail.laid.places(&trail.points).is_some()), "a place for each point");
		scene.trails.first().map(|trail| (trail.points.clone(), trail.laid.clone(), trail.dropped_length, trail.expired))
	}

	/// A Trail that is switched off and on and whose TextureLength, TextureMode, Lifetime and MaxLength change lies the same, bit for
	/// bit, in a frame of the recording drawn alone, in a clip of it and in a live view, also in one that forgets behind the frame drawn.
	/// So does one whose ends are set and leave the world for a while.
	#[test]
	fn a_changed_trail_s_texture_lies_the_same_alone_in_a_clip_and_live() {
		let changes: [(u32, &str, f64); 18] = [
			(15, "TextureMode", 2.0), (25, "TextureLength", 0.5), (32, "Enabled", 0.0), (36, "TextureLength", 1.5), (40, "Enabled", 1.0), (50, "Enabled", 0.0), (51, "Enabled", 1.0), (63, "TextureLength", 0.5),
			(80, "TextureMode", 1.0), (80, "TextureLength", 0.8), (90, "Enabled", 0.0), (94, "Enabled", 1.0), (100, "TextureMode", 2.0), (106, "MaxLength", 1.0), (112, "MaxLength", 0.0), (116, "Lifetime", 0.1), (120, "Lifetime", 1.0),
			(124, "TextureLength", 0.0),
		];
		for (min_length, set) in [(0.0f32, false), (0.1, false), (0.7, false), (0.0, true), (0.1, true), (0.7, true)] {
			let file = ribbon(0.4, min_length, 0);
			let takes: Vec<_> = (0..140).map(|i| {
				let sets: Vec<_> = changes.into_iter().filter(|change| change.0 == i).collect();
				// (rests for a while)
				let take = ribbon_take(i, f64::from(if i < 60 { i } else { i.max(72) - 12 }) * 0.13, &sets);
				if set { ribbon_set(i, take, 43..47) } else { take }
			}).collect();
			let live = |fast: bool| Live::new().with_mode(super::Mode::Kept).with_history_fast(fast);
			let (mut kept, mut slow, mut forgetting, mut anew) = (live(true), live(false), live(true), Live::new().with_mode(super::Mode::Anew));
			let (mut document, recording) = recorded_ribbon(&file, &takes);
			let still = document.copy();
			let mut drawn = |resolved: &crate::scene::playback::Resolved<'_>| {
				let undo = resolved.apply_state(&mut document).unwrap();
				let mut scene = crate::scene::extract::extract(&document);
				resolved.apply_history(&document, &mut scene);
				undo.restore(&mut document);
				laid(&scene)
			};
			let mut clip = recording.resolve_at(&still, 0.0).unwrap();
			let mut changed = 0;
			for (i, take) in takes.iter().enumerate() {
				for live in [&mut kept, &mut slow, &mut forgetting, &mut anew] {
					push_ribbon(live, &file, take);
				}
				forgetting.forget_before(forgetting.time());
				let trail = laid(kept.frame().unwrap());
				assert_eq!(laid(slow.frame().unwrap()), trail, "MinLength {min_length}, set: {set}, frame {i}: without the fast history");
				assert_eq!(laid(forgetting.frame().unwrap()), trail, "MinLength {min_length}, set: {set}, frame {i}: forgetting");
				assert_eq!(laid(anew.frame().unwrap()), trail, "MinLength {min_length}, set: {set}, frame {i}: each frame anew");
				let time = at(i as u32) as f32;
				assert!(clip.at(time));
				assert_eq!(drawn(&clip), trail, "MinLength {min_length}, set: {set}, frame {i}: in a clip");
				assert_eq!(trail.is_none(), set && (43..47).contains(&i), "set: {set}, frame {i}");
				changed += usize::from(trail.as_ref().is_some_and(|trail| trail.1.places(&trail.0).is_some()));
				if i % 7 == 3 {
					assert_eq!(drawn(&recording.resolve_at(&still, time).unwrap()), trail, "MinLength {min_length}, set: {set}, frame {i}: alone");
					let mut once = live(true);
					takes[..=i].iter().for_each(|take| push_ribbon(&mut once, &file, take));
					assert_eq!(laid(once.frame().unwrap()), trail, "MinLength {min_length}, set: {set}, frame {i}: read at once");
				}
			}
			assert!((60..120).contains(&changed), "{changed} of 140 frames laid");
		}
	}

	/// A change that comes with a later take than the one of its frame lays the texture as if it had come in time, where the scene
	/// goes on from the frame before and where it is resolved anew.
	#[test]
	fn a_late_change_lays_a_live_trail_s_texture_as_one_in_time() {
		for (first, late) in [(None, [(15, "TextureLength", 0.5)]), (Some((5, "TextureLength", 0.8)), [(15, "TextureLength", 0.5)]), (Some((5, "TextureMode", 1.0)), [(17, "TextureMode", 2.0)]), (Some((5, "TextureLength", 0.8)), [(15, "MaxLength", 0.6)]), (Some((5, "TextureLength", 0.8)), [(15, "Enabled", 0.0)]), (Some((5, "TextureLength", 0.8)), [(15, "End1", -3.0)])] {
			for (min_length, rebuilt, set) in [(0.0f32, false), (0.7, false), (0.0, true), (0.7, true)].into_iter().flat_map(|(min_length, rebuilt)| [false, true].map(|set| (min_length, rebuilt, set))) {
				// (a place can come late only for ends that are set)
				if late[0].1 == "End1" && !set {
					continue;
				}
				let file = ribbon(0.4, min_length, 2);
				let part = model(vec![InstanceBuilder::new("Part").with_name("Late")]);
				let run = |when: u32, each: bool| {
					let mut live = Live::new().with_mode(super::Mode::Kept);
					for i in 0..30 {
						let sets: Vec<_> = first.into_iter().filter(|change| change.0 == i).chain(late.into_iter().filter(|_| i == when)).collect();
						let take = ribbon_take(i, f64::from(i) * 0.13, &sets);
						push_ribbon(&mut live, &file, &if set { ribbon_set(i, take, 0..0) } else { take });
						if rebuilt && i == 21 {
							live.push(LiveFrame { scene: Some(&part), parents: &[String::new()], playback: b"{}", ..Default::default() }).unwrap();
						}
						if each {
							live.frame().unwrap();
						}
					}
					laid(live.frame().unwrap())
				};
				let in_time = run(late[0].0, false);
				assert_eq!(run(21, true), in_time, "{first:?}, {late:?}, MinLength {min_length}, rebuilt: {rebuilt}, set: {set}");
				assert_eq!(run(21, false), in_time, "{first:?}, {late:?}, MinLength {min_length}, rebuilt: {rebuilt}, set: {set}: drawn once");
			}
		}
	}

	/// Whatever a changed trail's texture and points go by does the same in a live scene, whether it comes with the take of its frame or
	/// with a later one, and whether the scene goes on or is resolved anew then, as where all of it is read at once.
	#[test]
	fn what_a_changed_live_trail_goes_by_counts_the_same_late_and_in_time() {
		let act = |when: f64, target: &str, what: serde_json::Value| {
			let mut action = serde_json::json!({"at": when, "target": format!("World.Holder.{target}")});
			action.as_object_mut().unwrap().extend(what.as_object().unwrap().clone());
			action
		};
		let set = |name: &str, value: serde_json::Value| act(at(15), "Ribbon", serde_json::json!({"set": {name: value}}));
		let away = |target: &str| [(15, ""), (17, "World.Holder")].map(|(when, parent)| act(at(when), target, serde_json::json!({"parent": parent}))).to_vec();
		let tween = |name: &str, what: serde_json::Value| {
			let mut tween = serde_json::json!({"target": "World.Holder.Ribbon", "property": name, "at": at(15), "duration": 0.2});
			tween.as_object_mut().unwrap().extend(what.as_object().unwrap().clone());
			(Vec::new(), Some(tween), 21)
		};
		// what comes: actions or a tween, and the take it comes with when it is late
		let cases: [(Vec<serde_json::Value>, Option<serde_json::Value>, u32); 13] = [
			(vec![set("Lifetime", 0.15.into())], None, 21),
			(vec![set("MinLength", 0.3.into())], None, 21),
			(vec![act(at(15), "Ribbon", serde_json::json!({"clear": true}))], None, 21),
			// (a hair after its frame, as a recording has it where something leaves the world)
			(vec![act(at(15) + 1.2e-5, "Ribbon", serde_json::json!({"clear": true}))], None, 16),
			(vec![set("Attachment0", "World.Holder.End2".into())], None, 21),
			(vec![set("Attachment1", "World.Holder.End2".into())], None, 21),
			(away("End1"), None, 21),
			(away("Ribbon"), None, 21),
			tween("TextureLength", serde_json::json!({"to": 0.3})),
			tween("Lifetime", serde_json::json!({"to": 0.15})),
			tween("MinLength", serde_json::json!({"to": 0.3})),
			tween("MaxLength", serde_json::json!({"to": 0.6})),
			tween("TextureLength", serde_json::json!({"keys": [{"at": at(12), "value": 0.8}, {"at": at(24), "value": 0.3}]})),
		];
		let mut wrong = Vec::new();
		for (case, (actions, tween, late_take)) in cases.iter().enumerate() {
			for (min_length, set) in [(0.0f32, false), (0.1, false), (0.0, true), (0.1, true)] {
				let file = ribbon(0.4, min_length, 2);
				let run = |mode: super::Mode, late: bool, rebuilt: bool, each: bool| {
					let mut live = Live::new().with_mode(mode);
					if rebuilt {
						// (beside a tween each frame is resolved anew)
						live.playback.tweens = serde_json::from_value(serde_json::json!([{"target": "World.Holder", "property": "Reflectance", "to": 0.5, "at": 0.0, "duration": 0.5}])).unwrap();
					}
					for i in 0..30 {
						let mut take = ribbon_take(i, f64::from(i) * 0.13, if i == 5 { &[(5, "TextureLength", 0.8)] } else { &[] });
						if set {
							take = ribbon_set(i, take, 0..0);
						}
						let comes = |what: &&serde_json::Value| if late { i == *late_take } else { (what["at"].as_f64().unwrap() * 60.0).round() == f64::from(i) };
						take["actions"].as_array_mut().unwrap().extend(actions.iter().filter(comes).cloned());
						if let Some(tween) = tween.as_ref().filter(comes) {
							live.playback.tweens.push(serde_json::from_value(tween.clone()).unwrap());
						}
						push_ribbon(&mut live, &file, &take);
						if each {
							live.frame().unwrap();
						}
					}
					let trail = laid(live.frame().unwrap());
					assert!(!(rebuilt && each) || live.remade() >= 29, "each after the first is resolved anew");
					trail
				};
				let whole = run(super::Mode::Anew, false, false, false);
				assert!(whole.is_some());
				for (late, rebuilt, each) in [(false, false, true), (false, true, true), (true, false, true), (true, true, true), (true, false, false), (true, true, false)] {
					if run(super::Mode::Kept, late, rebuilt, each) != whole {
						wrong.push(format!("case {case}, MinLength {min_length}, set: {set}, late: {late}, resolved anew: {rebuilt}, each frame drawn: {each}"));
					}
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// What comes late and changes only a changed trail's look leaves what was read of it: the next frame reads itself alone.
	#[test]
	fn a_late_look_of_a_changed_live_trail_reads_nothing_again() {
		for (name, value, expected) in [("Brightness", 2.0, 1), ("LightEmission", 0.5, 1), ("TextureLength", 0.5, 22), ("MinLength", 0.3, 22)] {
			let file = ribbon(0.4, 0.0, 2);
			let mut live = Live::new().with_mode(super::Mode::Kept);
			let mut before = 0;
			for i in 0..=21 {
				let sets = match i {
					5 => vec![(5, "TextureLength", 0.8)],
					21 => vec![(15, name, value)],
					_ => Vec::new(),
				};
				push_ribbon(&mut live, &file, &ribbon_take(i, f64::from(i) * 0.13, &sets));
				live.frame().unwrap();
				let read = live.kept.as_ref().unwrap().0.resolved().trail_frames_scanned.load(std::sync::atomic::Ordering::Relaxed);
				if i == 21 {
					assert_eq!(read - before, expected, "{name}");
				}
				before = read;
			}
		}
	}

	/// A live scene with a tween anywhere is resolved anew at each frame. It goes on from what it read of a changed trail, and reads
	/// it again only where something came late for a frame it had read.
	#[test]
	fn a_changed_live_trail_beside_a_tween_reads_each_frame_once() {
		let changes = [(5, "TextureLength", 0.5), (12, "TextureMode", 1.0), (20, "TextureMode", 2.0), (20, "Enabled", 0.0), (24, "Enabled", 1.0), (40, "MaxLength", 0.6), (50, "TextureLength", 1.5)];
		for (min_length, set) in [(0.0f32, false), (0.7, false), (0.0, true)] {
			let file = ribbon(0.4, min_length, 2);
			let [mut plain, mut tweened] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
			tweened.playback.tweens = serde_json::from_value(serde_json::json!([{"target": "World.Holder", "property": "Reflectance", "to": 0.5, "at": 0.0, "duration": 0.5}])).unwrap();
			let mut read = Vec::new();
			for i in 0..80 {
				// (one comes ten frames late)
				let sets: Vec<_> = changes.iter().copied().filter(|change| change.0 == i).chain((i == 70).then_some((60, "TextureLength", 0.8))).collect();
				let mut take = ribbon_take(i, f64::from(i) * 0.13, &sets);
				if set {
					take = ribbon_set(i, take, 0..0);
				}
				push_ribbon(&mut plain, &file, &take);
				push_ribbon(&mut tweened, &file, &take);
				assert_eq!(laid(tweened.frame().unwrap()), laid(plain.frame().unwrap()), "MinLength {min_length}, set: {set}, frame {i}");
				read.push(tweened.kept.as_ref().unwrap().0.resolved().trail_frames_scanned.load(std::sync::atomic::Ordering::Relaxed));
			}
			// (all of them at the first change and at the late one, but for the three it leaves out while the trail is off)
			let expected: Vec<_> = (0..80).map(|i| match i { 5 => 6, 70 => 68, _ => 1 }).collect();
			assert_eq!(read, expected, "MinLength {min_length}, set: {set}");
			assert_eq!(tweened.remade(), 79, "each after the first is resolved anew");
		}
	}

	/// A trail with more points than a changed one keeps loses the oldest at its first change, the same in a live scene, in one that
	/// forgot its past and in a frame drawn alone.
	#[test]
	fn a_live_trail_keeps_the_most_points_as_a_recording_does() {
		use crate::scene::trails::MOST_POINTS;
		let count = MOST_POINTS + 1_000;
		let file = ribbon(20.0, 0.0, 0);
		let at = |i: usize| i as f64 / 8192.0;
		let take = |range: std::ops::Range<usize>, sets: serde_json::Value| {
			let motion = [("End0", 1.0), ("End1", -1.0)].map(|(name, y)| {
				let keys: Vec<_> = range.clone().map(|i| serde_json::json!({"at": at(i), "cframe": [at(i) * 8.0, y, 0]})).collect();
				serde_json::json!({"target": format!("World.Holder.{name}"), "keys": keys})
			});
			let actions: Vec<_> = sets.as_object().unwrap().iter().map(|(name, value)| serde_json::json!({"at": at(range.start), "target": "World.Holder.Ribbon", "set": {name: value}})).collect();
			serde_json::json!({"frames": range.clone().map(at).collect::<Vec<_>>(), "motion": motion, "actions": actions})
		};
		let none = serde_json::json!({});
		let takes = [take(0..count, none.clone()), take(count..count + 1, serde_json::json!({"TextureMode": 2})), take(count + 1..count + 2, none.clone()), take(count + 2..count + 50, none)];
		let [mut kept, mut forgetting] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
		let (mut document, recording) = recorded_ribbon(&file, &takes);
		let still = document.copy();
		for (index, take) in takes.iter().enumerate() {
			push_ribbon(&mut kept, &file, take);
			push_ribbon(&mut forgetting, &file, take);
			let trail = laid(kept.frame().unwrap());
			assert_eq!(trail.as_ref().unwrap().0.len(), if index == 0 { count } else { MOST_POINTS + 1 });
			assert!(laid(forgetting.frame().unwrap()) == trail, "take {index}: forgetting");
			let gone = forgetting.forget_before_all(forgetting.time());
			// (at first only of the Attachment beside it: all of the Trail's own points have time left)
			assert!(index > 0 || gone.track_keys > 0);
			assert!(index == 0 || end_keys(&forgetting).iter().all(|&keys| keys <= MOST_POINTS + 100), "take {index}: {:?} keys of its ends kept", end_keys(&forgetting));
			let resolved = recording.resolve_at(&still, take["frames"].as_array().unwrap().last().unwrap().as_f64().unwrap() as f32).unwrap();
			let undo = resolved.apply_state(&mut document).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			resolved.apply_history(&document, &mut scene);
			undo.restore(&mut document);
			assert!(laid(&scene) == trail, "take {index}: alone");
		}
	}

	/// A Lifetime that grows once the scene let go of its past brings no point back, and leaves the texture where it lay. Nor does the
	/// first change cut another number of points then.
	#[test]
	fn a_longer_lifetime_leaves_a_live_trail_s_texture_that_forgot_its_past() {
		for (mode, max_length, changes) in [
			(2, 0.0, &[(10, "TextureLength", 0.5), (15, "TextureLength", 1.5), (31, "Lifetime", 1.0)][..]),
			(2, 0.0, &[(31, "Lifetime", 1.0), (35, "TextureMode", 1.0), (38, "TextureMode", 2.0)]),
			(2, 0.0, &[(31, "TextureMode", 0.0), (32, "Lifetime", 1.0), (33, "TextureMode", 2.0)]),
			// (what the last frame before the first change made isn't cut by it)
			(2, 0.45, &[(31, "MaxLength", 0.0)]),
			(0, 0.45, &[(31, "TextureMode", 2.0)]),
			(0, 0.45, &[(33, "TextureMode", 2.0), (33, "MaxLength", 0.0)]),
		] {
			for min_length in [0.0f32, 0.1, 0.7] {
				let file = ribbon_of(0.1, min_length, mode, max_length);
				let [mut kept, mut forgetting] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
				for i in 0..50 {
					let sets: Vec<_> = changes.iter().copied().filter(|change| change.0 == i).collect();
					let take = ribbon_take(i, f64::from(i) * 0.13, &sets);
					push_ribbon(&mut kept, &file, &take);
					push_ribbon(&mut forgetting, &file, &take);
					let trail = laid(kept.frame().unwrap());
					assert_eq!(laid(forgetting.frame().unwrap()), trail, "{changes:?}, MaxLength {max_length}, MinLength {min_length}, frame {i}");
					forgetting.forget_before_all(forgetting.time());
					assert!(i != 30 || end_keys(&forgetting).iter().all(|&keys| keys < 31), "it lets go of none of its ends' keys: {:?}", end_keys(&forgetting));
				}
			}
		}
	}

	/// A scene as text without what differs between two loads of the same file (referents) or between runs (map order), and
	/// without where a chrome was read (its `Origin`, which compares equal to any other: a live scene's holds the frames so
	/// far, the written recording's all of them).
	fn text(mut scene: Scene) -> String {
		scene.lineage.clear();
		let mut out = without_referents(&format!("{scene:?}"));
		while let Some(found) = out.find("origin: Origin(") {
			let open = found + "origin: Origin".len();
			let mut depth = 0;
			let close = out[open..]
				.char_indices()
				.find(|&(_, c)| {
					depth += match c {
						'(' | '[' | '{' => 1,
						')' | ']' | '}' => -1,
						_ => 0,
					};
					depth == 0
				})
				.map_or(out.len(), |(at, _)| open + at + 1);
			out.replace_range(found..close, "origin");
		}
		out
	}

	#[test]
	fn a_live_scene_without_the_screen_leaves_the_player_gui_out() {
		let mut live = Live::new().without_screen();
		let gui = InstanceBuilder::new("PlayerGui").with_name("PlayerGui").with_child(InstanceBuilder::new("ScreenGui").with_name("Hud"));
		let scene = model(vec![mover(), gui]);
		let parents = [String::new(), String::new()];
		let playback = serde_json::to_vec(&serde_json::json!({
			"actions": [{"at": 0.0, "set": {"Enabled": false}, "target": "PlayerGui.Hud"}, {"at": 0.0, "set": {"Transparency": 0.5}, "target": "Mover"}],
			"motion": [],
			"frames": [0.0]
		}))
		.unwrap();
		live.push(LiveFrame { scene: Some(&scene), parents: &parents, refs: &[], playback: &playback, camera: b"[]" }).unwrap();
		// a ScreenGui that comes later, under the PlayerGui already handed over
		let later = model(vec![InstanceBuilder::new("ScreenGui").with_name("Later")]);
		live.push(LiveFrame { scene: Some(&later), parents: &["PlayerGui".to_string()], refs: &[], playback: b"{\"frames\":[0.01667]}", camera: b"[]" }).unwrap();
		let (document, playback) = live.recording();
		assert!(document.dom.descendants().all(|instance| instance.class != "PlayerGui" && instance.class != "ScreenGui"));
		assert_eq!(playback.actions.len(), 1);
		assert_eq!(playback.actions[0].target, "Mover");
		assert!(live.scene().is_ok());
	}

	/// A rig moving in a ViewportFrame of a ScreenGui: its motion is left out with the PlayerGui it moves in, as its
	/// actions are (a track kept would move an instance the scene does not hold).
	#[test]
	fn a_live_scene_without_the_screen_leaves_a_rig_moving_in_the_player_gui_out() {
		let mut live = Live::new().without_screen();
		let rig = InstanceBuilder::new("Model").with_name("Rig").with_child(InstanceBuilder::new("Part").with_name("Torso").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity())));
		let world_model = InstanceBuilder::new("WorldModel").with_name("WorldModel").with_child(rig);
		let viewport = InstanceBuilder::new("ViewportFrame").with_name("ViewportFrame").with_child(world_model);
		let gui = InstanceBuilder::new("PlayerGui").with_name("PlayerGui").with_child(InstanceBuilder::new("ScreenGui").with_name("Rewards").with_child(viewport));
		let scene = model(vec![mover(), gui]);
		let parents = [String::new(), String::new()];
		let key = |x: f64| serde_json::json!([x, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
		let playback = serde_json::to_vec(&serde_json::json!({
			"motion": [{"keys": [{"at": 0.0, "cframe": key(0.0)}], "target": "PlayerGui.Rewards.ViewportFrame.WorldModel.Rig.Torso"}, {"keys": [{"at": 0.0, "cframe": key(1.0)}], "target": "Mover"}],
			"frames": [0.0]
		}))
		.unwrap();
		live.push(LiveFrame { scene: Some(&scene), parents: &parents, refs: &[], playback: &playback, camera: b"[]" }).unwrap();
		let more = serde_json::to_vec(&serde_json::json!({"motion": [{"keys": [{"at": 0.01667, "cframe": key(2.0)}], "target": "PlayerGui.Rewards.ViewportFrame.WorldModel.Rig.Torso"}], "frames": [0.01667]})).unwrap();
		live.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &more, camera: b"[]" }).unwrap();
		let (_, playback) = live.recording();
		assert_eq!(playback.motion.len(), 1);
		assert_eq!(playback.motion[0].target, "Mover");
		assert!(live.scene().is_ok());
	}

	#[test]
	fn a_live_frame_reaches_decal_actions_received_in_advance() {
		use rbx_dom_weak::types::Content;
		let badge = InstanceBuilder::new("Decal").with_name("Badge").with_property("TextureContent", Content::from_uri("rbxassetid://1")).with_property("ZIndex", 2i32);
		let grid = InstanceBuilder::new("Texture").with_name("Grid").with_property("TextureContent", Content::from_uri("rbxassetid://2")).with_property("ZIndex", -2i32);
		let plate = InstanceBuilder::new("Part")
			.with_name("Plate")
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_children([badge, grid]);
		let panels = InstanceBuilder::new("Folder").with_name("Panels").with_child(plate);
		let scene = model(vec![InstanceBuilder::new("Model").with_name("Rack").with_child(panels)]);
		let first = br#"{"frames":[0.0],"actions":[
			{"at":0.03,"target":"Rack","class":"Decal","set":{"Transparency":0.25}},
			{"at":0.03,"target":"Rack.Panels","class":"Texture","set":{"ZIndex":4,"Transparency":0}},
			{"at":0.05,"target":"Rack.Panels.Plate.Grid","set":{"Transparency":1}},
			{"at":0.07,"target":"Rack.Panels.Plate.Grid","parent":"Rack.Panels","set":{"Transparency":0}},
			{"at":0.09,"target":"Rack.Panels.Plate.Grid","parent":"Rack.Panels.Plate"}
		]}"#;
		for single in [true, false] {
			let mut live = Live::new().with_mode(super::Mode::Check).with_single_doc(single);
			live.push(LiveFrame { scene: Some(&scene), parents: &[String::new()], playback: first, ..Default::default() }).unwrap();
			// Only the frame times arrive now. On the shared face the higher visible ZIndex wins.
			for (time, expected_grid, top) in [
				(0.0, Some((-2, 0.0)), 2),
				(0.02, Some((-2, 0.0)), 2),
				(0.04, Some((4, 0.0)), 4),
				(0.06, Some((4, 1.0)), 2),
				(0.08, None, 2),
				(0.10, Some((4, 0.0)), 4),
				(0.12, Some((4, 0.0)), 4),
			] {
				if time > 0.0 {
					let playback = serde_json::to_vec(&serde_json::json!({"frames": [time]})).unwrap();
					live.push(LiveFrame { playback: &playback, ..Default::default() }).unwrap();
				}
				let decals = &live.frame().unwrap().parts[0].decals;
				let grid = decals.iter().find(|d| d.tiling.is_some());
				assert_eq!(grid.map(|d| (d.z_index, d.transparency)), expected_grid, "single={single} at {time}");
				let badge = decals.iter().find(|d| d.tiling.is_none()).unwrap();
				assert_eq!(badge.transparency, if time < 0.03 { 0.0 } else { 0.25 });
				assert_eq!(decals.iter().filter(|d| d.transparency < 1.0).map(|d| d.z_index).max(), Some(top));
			}
			assert_eq!(live.documents_differed(), 0);
			assert_eq!(live.differed(), 0);
			assert!(live.remade() <= 4, "keep the frames between and after the actions incremental");
		}
	}

	/// A set takes the file's value of its target where it needs one, whatever the document drawn holds of it then: a part a motion
	/// has moved, set back to where the file has it or by so much from there, and one a set has coloured, alone and beside others'.
	#[test]
	fn a_live_set_goes_by_its_targets_file_value() {
		use serde_json::json;
		let other = || InstanceBuilder::new("Part").with_name("Other").with_property("Anchored", true).with_property("CFrame", CFrame::new(Vector3::new(-6.0, 1.0, 0.0), Matrix3::identity()));
		for single in [true, false] {
			let mut live = Live::new().with_mode(super::Mode::Check).with_single_doc(single);
			live.push(LiveFrame { scene: Some(&model(vec![mover(), other()])), parents: &[String::new(), String::new()], playback: br#"{"frames":[0.0]}"#, ..Default::default() }).unwrap();
			live.frame().unwrap();
			let moved = |frame: u32, name: &str, x: f64| json!({"target": name, "keys": [{"at": at(frame), "cframe": [x, 5, 0]}]});
			let set = |frame: u32, name: &str, set: serde_json::Value| json!({"at": at(frame), "target": name, "set": set});
			let takes = [
				(json!([set(1, "Mover", json!({"Transparency": 0.25})), set(1, "Other", json!({"Transparency": 0.5}))]), json!([moved(1, "Mover", 3.0), moved(1, "Other", 4.0)])),
				(json!([set(2, "Mover", json!({"Transparency": 0.75}))]), json!([moved(2, "Mover", 7.0), moved(2, "Other", 8.0)])),
				// (each part's path is known by now, its CFrame has no channel yet)
				(json!([set(3, "Mover", json!({"CFrame": {"initial": true}})), set(3, "Mover", json!({"Transparency": {"initial": true}}))]), json!([])),
				(json!([set(4, "Other", json!({"Position": {"add": [1, 0, 0]}, "Transparency": {"initial": true}})), set(4, "Mover", json!({"Transparency": 0.5}))]), json!([])),
				(json!([set(5, "Other", json!({"Transparency": 0.1})), {"at": at(5), "target": "Mover", "class": "ParticleEmitter", "enabled": true}]), json!([moved(5, "Mover", 2.0)])),
				(json!([{"at": at(6), "target": "Mover.Sparks", "set": {"Rate": 90}}, {"at": at(6), "target": "Mover", "class": "ParticleEmitter", "emit": 4}]), json!([moved(6, "Mover", 1.0)])),
				// (what is under it is elsewhere than in the file, and back)
				(json!([{"at": at(7), "target": "Mover.Sparks", "parent": "Other"}]), json!([])),
				(json!([{"at": at(8), "target": "Mover", "class": "ParticleEmitter", "enabled": true}, {"at": at(8), "target": "Other", "class": "ParticleEmitter", "set": {"Rate": {"initial": true}}}]), json!([moved(8, "Other", 3.0)])),
				(json!([{"at": at(9), "target": "Mover.Sparks", "parent": "Mover"}]), json!([])),
				(json!([{"at": at(10), "target": "Mover", "class": "ParticleEmitter", "enabled": false}]), json!([moved(10, "Mover", 4.0)])),
			];
			for (index, (actions, motion)) in takes.into_iter().enumerate() {
				let frame = index as u32 + 1;
				let playback = serde_json::to_vec(&json!({"frames": [at(frame)], "actions": actions, "motion": motion})).unwrap();
				live.push(LiveFrame { playback: &playback, ..Default::default() }).unwrap();
				live.frame().unwrap();
			}
			assert_eq!((live.differed(), live.documents_differed()), (0, 0), "single {single}");
			assert_eq!(live.remade(), 0, "single {single}: each take goes on from the one before");
		}
	}

	/// A Humanoid's first set of Health goes on from the Health the file draws it at, which is the recorded one where the file has a
	/// StarterGui at its root: also once the playback has taken that away, and for the sets after it.
	#[test]
	fn a_live_health_goes_on_from_the_files_whatever_became_of_its_root() {
		use serde_json::json;
		let figure = || InstanceBuilder::new("Model").with_name("Figure").with_child(InstanceBuilder::new("Humanoid").with_name("Humanoid").with_property("Health_XML", 40.0f32).with_property("MaxHealth", 100.0f32));
		for single in [true, false] {
			let mut live = Live::new().with_mode(super::Mode::Check).with_single_doc(single);
			live.push(LiveFrame { scene: Some(&model(vec![figure(), InstanceBuilder::new("StarterGui").with_name("~StarterGui")])), parents: &[String::new(), String::new()], playback: br#"{"playbackVersion":2,"frames":[0.0]}"#, ..Default::default() }).unwrap();
			live.frame().unwrap();
			let set = |set: serde_json::Value| json!({"target": "Figure.Humanoid", "set": set});
			let mut health = Vec::new();
			// (the first finds the Humanoid, so that the later takes know where it is)
			for (index, action) in [set(json!({"DisplayName": "Walker"})), json!({"target": "~StarterGui", "parent": "Figure"}), set(json!({"Health": {"add": -10}})), set(json!({"Health": {"add": -15}}))].into_iter().enumerate() {
				let (t, mut action) = (at(index as u32 + 1), action);
				action["at"] = json!(t);
				let playback = serde_json::to_vec(&json!({"frames": [t], "actions": [action]})).unwrap();
				live.push(LiveFrame { playback: &playback, ..Default::default() }).unwrap();
				live.frame().unwrap();
				let drawn = match &live.kept.as_ref().unwrap().1 {
					super::KeptDoc::Dual(applied) => applied,
					super::KeptDoc::Single(_) => &live.document,
				};
				let humanoid = drawn.dom.descendants().find(|instance| instance.class == "Humanoid").unwrap();
				health.push(humanoid.properties.get(&rbx_dom_weak::ustr("Health")).cloned());
			}
			use rbx_dom_weak::types::Variant::Float32;
			assert_eq!(health, [None, None, Some(Float32(30.0)), Some(Float32(15.0))], "single {single}");
			assert_eq!((live.differed(), live.documents_differed()), (0, 0), "single {single}");
		}
	}

	#[test]
	fn a_live_scene_is_the_written_recording_at_each_frame() {
		const FRAMES: u32 = 40;
		let mut live = Live::new();
		let (mut all_actions, mut keys) = (Vec::new(), Vec::new());
		for frame in 0..FRAMES {
			let (roots, actions, motion) = take(frame);
			let scene = (!roots.is_empty()).then(|| model(roots));
			let parents: Vec<String> = scene.iter().map(|_| String::new()).collect();
			let playback = serde_json::to_vec(&serde_json::json!({"actions": actions, "motion": motion, "frames": [at(frame)]})).unwrap();
			all_actions.extend(actions);
			keys.extend(motion.iter().flat_map(|entry| entry["keys"].as_array().unwrap().clone()));
			live.push(LiveFrame { scene: scene.as_deref(), parents: &parents, refs: &[], playback: &playback, camera: b"[]" }).unwrap();
			let drawn = live.scene().unwrap();
			// the written recording: every instance in one file, the playback whole, resolved at this frame
			let mut document = load::read_bytes(&model(vec![mover(), late()])).unwrap();
			document.play = true;
			let written = serde_json::json!({"actions": all_actions, "motion": [{"keys": keys, "target": "Mover"}], "frames": (0..FRAMES).map(at).collect::<Vec<_>>(), "play": true});
			let playback: Playback = serde_json::from_value(written).unwrap();
			// (the written file holds the late part from the start, hidden: a live scene before it came draws it nowhere either)
			let time = at(frame) as f32;
			let resolved = playback.resolve_at(&document, time).unwrap();
			let undo = resolved.apply_state(&mut document).unwrap();
			let mut whole = crate::scene::extract::extract(&document);
			resolved.apply_history(&document, &mut whole);
			undo.restore(&mut document);
			if frame >= 5 {
				assert_eq!(text(drawn), text(whole), "frame {frame}");
			} else {
				// (before it came, the written file's late part is a hidden part the live scene does not have)
				let mut whole = whole;
				whole.parts.retain(|part| part.transparency < 1.0);
				let mut drawn = drawn;
				drawn.parts.retain(|part| part.transparency < 1.0);
				assert_eq!(text(drawn), text(whole), "frame {frame}");
			}
		}
	}

	#[test]
	fn a_late_emit_moves_the_new_quads_but_preserves_the_previous_snapshot() {
		use crate::render::{camera::CameraSpec, particles};
		use rbx_dom_weak::types::NumberRange;

		let dust = InstanceBuilder::new("ParticleEmitter").with_name("Dust")
			.with_property("Rate", 125.0f32)
			.with_property("Speed", NumberRange::new(0.0, 0.0))
			.with_property("Lifetime", NumberRange::new(1.0, 1.0))
			.with_property("LockedToPart", false);
		let arm = InstanceBuilder::new("Part").with_name("Arm")
			.with_property("Transparency", 1.0f32)
			.with_property("CFrame", CFrame::new(Vector3::new(-3.0, 0.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("Attachment").with_name("Tip").with_child(dust));
		let bytes = model(vec![arm]);
		let camera = CameraSpec::LookAt { eye: [0.0, 0.0, 16.0], target: [0.0; 3], fov: 60.0 }.place(None, 64, 64);
		let view = camera.view_projection(1.0);
		let corners = |scene: &Scene| {
			let emitter = &scene.particles[0];
			let mut vertices = Vec::new();
			particles::quads(emitter, &particles::simulate(emitter), &camera, 1.0, Some(&view), &mut vertices);
			vertices.into_iter().map(|v| {
				let at = view.project_point3(glam::Vec3::from(v.position));
				assert!(at.x.abs() < 1.0 && at.y.abs() < 1.0 && (0.0..1.0).contains(&at.z) && v.color[3] > 0.0);
				at.x
			}).collect::<Vec<_>>()
		};
		let mut live = Live::new().without_screen().with_mode(super::Mode::Check).with_single_doc(true).with_history_fast(true);
		live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], playback: br#"{"frames":[0,0.01,0.02]}"#, ..Default::default() }).unwrap();
		let before = live.scene().unwrap();
		let left = corners(&before);
		assert_eq!(left.len(), 12);
		assert!(left.iter().all(|&x| x < 0.0));

		// The edit and burst arrive one take late, at the same time as the second Rate birth.
		let playback = br#"{"frames":[0.03],"actions":[
			{"at":0.02,"target":"Arm.Tip.Dust","class":"ParticleEmitter","emit":1},
			{"at":0.02,"target":"Arm","set":{"CFrame":[3,0,0,1,0,0,0,1,0,0,0,1]}}
		]}"#;
		live.push(LiveFrame { playback, ..Default::default() }).unwrap();
		let after = live.frame().unwrap();
		let births = after.particles[0].births.as_ref().unwrap();
		assert_eq!(births.iter().map(|b| (b.index, b.cframe.translation.x)).collect::<Vec<_>>(), [(1, 3.0), (0, -3.0), (2, 3.0), (3, 3.0)]);
		let moved = corners(after);
		assert_eq!(moved.len(), 24);
		assert!(moved[..6].iter().all(|&x| x < 0.0));
		assert!(moved[6..].iter().all(|&x| x > 0.0));
		assert_eq!(corners(&before), left);
		assert_eq!((live.differed(), live.documents_differed(), live.remade()), (0, 0, 0));
	}

	#[test]
	fn a_queued_burst_keeps_the_older_live_birth_across_a_sweep() {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm")
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust")
				.with_property("Rate", 0.0f32)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(1.0, 1.0)))]);
		let first = br#"{"frames":[0,0.01,0.02],"actions":[
			{"at":0.01,"target":"Arm.Dust","emit":1},
			{"at":0.035,"target":"Arm.Dust","emit":1},
			{"at":0.035,"target":"Arm","set":{"CFrame":[4,0,0,1,0,0,0,1,0,0,0,1]}}
		]}"#;
		let positions = |scene: &Scene| scene.particles[0].births.as_ref().unwrap().iter().map(|b| b.cframe.translation.x).collect::<Vec<_>>();
		for fast in [true, false] {
			let mut live = Live::new().with_mode(super::Mode::Kept).with_history_fast(fast);
			live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], playback: first, ..Default::default() }).unwrap();
			let before = live.scene().unwrap();
			assert_eq!(positions(&before), [0.0]);
			live.push(LiveFrame { playback: br#"{"frames":[0.03]}"#, ..Default::default() }).unwrap();
			assert_eq!(positions(live.frame().unwrap()), [0.0]);
			live.push(LiveFrame { playback: br#"{"frames":[0.04]}"#, ..Default::default() }).unwrap();
			live.forget_before_all(0.04);
			assert_eq!(positions(live.frame().unwrap()), [0.0, 4.0]);
			assert_eq!(positions(&before), [0.0]);
			assert_eq!(live.remade(), 1);
		}
	}


	#[test]
	fn queued_endpoints_survive_a_sweep_and_a_later_file_reference() {
		let end = |name: &str, x| InstanceBuilder::new("Attachment").with_name(name)
			.with_property("CFrame", CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity()));
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm")
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_children([end("A", 1.0), end("B", 2.0), end("C", 3.0), InstanceBuilder::new("Beam").with_name("Ray")])]);
		let reference = |name: &str, target: &str| ("Arm.Ray".to_string(), name.to_string(), target.to_string());
		for single in [true, false] {
			for mode in [super::Mode::Check, super::Mode::Kept] {
				let mut live = Live::new().with_mode(mode).with_single_doc(single);
				let first = br#"{"frames":[0,0.02],"actions":[
					{"at":0.055,"target":"Arm.Ray","set":{"Attachment0":"Arm.B"}},
					{"at":0,"target":"Arm.Ray","set":{"Attachment0":"Arm.A"}},
					{"at":0.095,"target":"Arm.Ray","set":{"Attachment0":null}},
					{"at":0.12,"target":"Arm.Ray","set":{"Attachment0":"Arm.B"}},
					{"at":0.14,"target":"Arm.Ray","set":{"Attachment0":null}}
				]}"#;
				live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], refs: &[reference("Attachment1", "Arm.C")], playback: first, ..Default::default() }).unwrap();
				let x = |scene: &Scene| scene.beams.first().map(|beam| beam.attachment0.translation.x);
				let before = live.scene().unwrap();
				assert_eq!(x(&before), Some(1.0));
				live.forget_before_all(0.02);
				live.push(LiveFrame { refs: &[reference("Attachment0", "Arm.C")], playback: br#"{"frames":[0.04]}"#, ..Default::default() }).unwrap();
				assert_eq!(x(live.frame().unwrap()), Some(1.0));
				live.push(LiveFrame { playback: br#"{"frames":[0.06,0.08]}"#, ..Default::default() }).unwrap();
				let middle = live.scene().unwrap();
				assert_eq!(x(&middle), Some(2.0));
				let swept = live.forget_before_all(0.08);
				assert_eq!(swept.actions, usize::from(mode == super::Mode::Kept));
				// Both calls land in the same frame. The later call wins despite its earlier raw time.
				live.push(LiveFrame { playback: br#"{"actions":[{"at":0.09,"target":"Arm.Ray","set":{"Attachment0":"Arm.A"}}]}"#, ..Default::default() }).unwrap();
				live.push(LiveFrame { playback: br#"{"frames":[0.10]}"#, ..Default::default() }).unwrap();
				assert_eq!(x(live.frame().unwrap()), Some(1.0));
				assert_eq!(x(live.frame().unwrap()), Some(1.0));
				live.push(LiveFrame { playback: br#"{"frames":[0.12]}"#, ..Default::default() }).unwrap();
				assert_eq!(x(live.frame().unwrap()), Some(2.0));
				live.push(LiveFrame { playback: br#"{"frames":[0.14]}"#, ..Default::default() }).unwrap();
				assert_eq!(x(live.frame().unwrap()), None);
				assert_eq!(x(&middle), Some(2.0));
				assert_eq!(x(&before), Some(1.0));
				assert_eq!((live.differed(), live.documents_differed(), live.remade()), (0, 0, 2));
			}
		}
	}

	#[test]
	fn exact_frame_sets_already_received_stay_incremental() {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Pad")
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))]);
		let actions: Vec<_> = (1..=12).rev().map(|i| serde_json::json!({"at": at(i), "target":"Pad", "set":{"Transparency": i as f32 / 16.0}})).collect();
		let first = serde_json::to_vec(&serde_json::json!({"frames":[0], "actions":actions})).unwrap();
		for single in [true, false] {
			let mut live = Live::new().with_mode(super::Mode::Check).with_single_doc(single);
			live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], playback: &first, ..Default::default() }).unwrap();
			let before = live.scene().unwrap();
			for i in 1..=14 {
				let playback = serde_json::to_vec(&serde_json::json!({"frames":[at(i)]})).unwrap();
				live.push(LiveFrame { playback: &playback, ..Default::default() }).unwrap();
				assert_eq!(live.frame().unwrap().parts[0].transparency, i.min(12) as f32 / 16.0);
			}
			assert_eq!(before.parts[0].transparency, 0.0);
			assert_eq!((live.differed(), live.documents_differed(), live.remade()), (0, 0, 0));
		}
	}

	#[test]
	fn tracked_endpoints_follow_world_keys_across_folder_moves() {
		let frame = |x| CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity());
		let tip = InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", frame(2.0))
			.with_child(InstanceBuilder::new("Attachment").with_name("Child").with_property("CFrame", frame(1.0)));
		let mount = InstanceBuilder::new("Folder").with_name("Mount").with_child(InstanceBuilder::new("Folder").with_name("Inner").with_child(tip));
		let world = InstanceBuilder::new("Folder").with_name("World").with_children([
			InstanceBuilder::new("Part").with_name("A").with_property("CFrame", frame(10.0)).with_child(mount),
			InstanceBuilder::new("Part").with_name("B").with_property("CFrame", frame(30.0))
				.with_child(InstanceBuilder::new("Attachment").with_name("Anchor").with_property("CFrame", frame(5.0))),
			InstanceBuilder::new("Attachment").with_name("Fixed"),
			InstanceBuilder::new("Beam").with_name("Ray").with_property("TextureSpeed", 1.0f32),
			InstanceBuilder::new("Trail").with_name("Ribbon").with_property("MinLength", 0.0f32).with_property("Enabled", true),
		]);
		let bytes = model(vec![world]);
		let tip = "World.A.Mount.Inner.Tip";
		let anchor = "World.B.Anchor";
		let pair = |name: &str, target: &str| ["World.Ray", "World.Ribbon"].map(|of| (of.to_string(), name.to_string(), target.to_string()));
		let fixed = pair("Attachment1", "World.Fixed");
		let ends = pair("Attachment0", tip);
		let children = pair("Attachment0", &format!("{tip}.Child"));
		let parents = [String::new()];
		for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
			let mut live = Live::new().with_mode(super::Mode::Check).with_single_doc(single).with_history_fast(fast);
			let mut offset = 0.0;
			for i in 0..=13 {
				let t = at(i);
				let motion = |target: &str, x: f32| serde_json::json!({"target": target, "keys": [{"at": t, "cframe": [x, 0, 0]}]});
				let parent = |target: &str| serde_json::json!({"at": t, "target": "World.A.Mount", "parent": target});
				let local = |target: &str, x: f32| serde_json::json!({"at": t, "target": target, "set": {"CFrame": [x, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}});
				let keys = match i {
					0 => vec![motion(tip, 12.0), motion("World.B", 30.0), motion(anchor, 35.0)],
					3 => vec![motion("World.B", 40.0)],
					4 => vec![motion(tip, 14.0), motion(anchor, 46.0)],
					5 => vec![motion(anchor, 60.0)],
					9 => vec![motion(tip, 99.0)],
					10 => vec![motion("World.B", 50.0)],
					_ => vec![],
				};
				let actions = match i {
					2 => vec![parent("World.B")],
					4 | 7 => vec![parent(anchor)],
					6 => vec![parent("")],
					8 => vec![local(anchor, 3.0)],
					9 => vec![local(tip, 4.0)],
					12 => vec![serde_json::json!({"at": t, "target": tip, "parent": ""})],
					13 => vec![serde_json::json!({"at": t, "target": tip, "parent": "World.A.Mount.Inner"})],
					_ => vec![],
				};
				let refs: &[_] = match i {
					0 => &fixed,
					1 => &ends,
					11 => &children,
					_ => &[],
				};
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [t], "motion": keys, "actions": actions})).unwrap();
				live.push(LiveFrame {
					scene: (i == 0).then_some(bytes.as_slice()),
					parents: if i == 0 { &parents } else { &[] },
					refs,
					playback: &playback,
					camera: b"[]",
				}).unwrap();
				let scene = live.frame().unwrap();
				if i == 0 || i == 12 {
					assert!(scene.beams.is_empty() && scene.trails.is_empty(), "frame {i}");
					continue;
				}
				let x = match i {
					1..=3 => 12.0,
					4..=8 => 14.0,
					9 => 47.0,
					10 => 57.0,
					_ => 58.0,
				};
				let trail = &scene.trails[0];
				assert_eq!(trail.cframe0.translation.x, x, "frame {i}");
				if (4..=7).contains(&i) {
					assert_eq!(trail.points.last().unwrap().position0.x, x);
				}
				if i == 6 {
					// A detached Folder still supplies a frame for the Trail. The Beam needs a drawn endpoint.
					assert!(scene.beams.is_empty());
				} else {
					let beam = &scene.beams[0];
					assert_eq!(beam.attachment0.translation.x, x, "frame {i}");
					assert!(i == 1 || beam.texture_offset > offset, "scroll stalled or restarted at frame {i}");
					offset = beam.texture_offset;
				}
			}
			assert_eq!((live.differed(), live.documents_differed(), live.remade()), (0, 0, 0), "single={single} fast={fast}");
		}
	}

	#[test]
	fn tracked_endpoints_use_the_applied_model_pivot() {
		let frame = |x| CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity());
		let part = |name: &str, x: f32| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", frame(x));
		let rig = InstanceBuilder::new("Model").with_name("Rig").with_property("WorldPivotData", rbx_dom_weak::types::Variant::OptionalCFrame(None)).with_children([
			part("Left", 10.0),
			part("Right", 30.0).with_property("PivotOffset", frame(2.0)),
			InstanceBuilder::new("Folder").with_name("Mount").with_child(InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", frame(1.0))),
			InstanceBuilder::new("Folder").with_name("Parts"),
			InstanceBuilder::new("Attachment").with_name("Fixed"),
			InstanceBuilder::new("Beam").with_name("Ray"),
		]);
		let bytes = model(vec![rig]);
		let extra = model(vec![part("Extra", 90.0)]);
		let refs = [
			("Rig.Ray".to_string(), "Attachment0".to_string(), "Rig.Mount.Tip".to_string()),
			("Rig.Ray".to_string(), "Attachment1".to_string(), "Rig.Fixed".to_string()),
		];
		let primary = [("Rig".to_string(), "PrimaryPart".to_string(), "Rig.Left".to_string())];
		let root = [String::new()];
		let parts = ["Rig.Parts".to_string()];
		for single in [true, false] {
			let mut live = Live::new().with_mode(super::Mode::Check).with_single_doc(single);
			for (i, pivot) in [20.0, 50.0, 55.0, 20.0, 32.0, 42.0, 55.0, 65.0, 70.0, 70.0].into_iter().enumerate() {
				let t = at(i as u32);
				let key = |target: &str, x: f32| serde_json::json!({"target": target, "keys": [{"at": t, "cframe": [x, 0, 0]}]});
				let motion = match i {
					0 => vec![key("Rig.Mount.Tip", 21.0), key("Rig.Left", 10.0), key("Rig.Right", 30.0)],
					2 => vec![key("Rig.Left", 20.0)],
					5 => vec![key("Rig.Right", 40.0)],
					7 => vec![key("Rig.Left", 30.0), key("Rig.Right", 100.0)],
					_ => vec![],
				};
				let actions = match i {
					4 => vec![serde_json::json!({"at": t, "target": "Rig", "set": {"PrimaryPart": "Rig.Right"}})],
					6 => vec![serde_json::json!({"at": t, "target": "Rig", "set": {"PrimaryPart": null}})],
					8 => vec![
						serde_json::json!({"at": t, "target": "Rig", "set": {"PrimaryPart": "Rig.Right"}}),
						serde_json::json!({"at": t, "target": "Rig.Right", "set": {"CFrame": [70, -2, 0, 0, -1, 0, 1, 0, 0, 0, 0, 1]}}),
					],
					9 => vec![serde_json::json!({"at": t, "target": "Rig.Right", "set": {"PivotOffset": [5, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}})],
					_ => vec![],
				};
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [t], "actions": actions, "motion": motion})).unwrap();
				live.push(LiveFrame {
					scene: match i {
						0 => Some(bytes.as_slice()),
						1 => Some(extra.as_slice()),
						_ => None,
					},
					parents: match i {
						0 => &root,
						1 => &parts,
						_ => &[],
					},
					refs: match i {
						0 => &refs,
						3 => &primary,
						_ => &[],
					},
					playback: &playback,
					camera: b"[]",
				}).unwrap();
				let beam = &live.frame().unwrap().beams[0];
				assert_eq!(beam.attachment0, glam::Affine3A::from_translation(glam::Vec3::X * 21.0), "frame {i}");
				assert_eq!(beam.attachment1.translation.y, if i == 9 { 3.0 } else { 0.0 }, "frame {i}");
				assert_eq!(beam.attachment1.translation.x, pivot, "frame {i}");
			}
			assert_eq!((live.differed(), live.documents_differed(), live.remade()), (0, 0, 0));
		}
	}

	#[test]
	fn an_attachment_track_under_a_folder_does_not_repeat_the_primary_parts_motion() {
		let frame = |x| CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity());
		let scene = model(vec![
			InstanceBuilder::new("Model").with_name("Rig").with_children([
				InstanceBuilder::new("Part").with_name("Body").with_property("CFrame", frame(10.0)),
				InstanceBuilder::new("Folder").with_name("Mount").with_child(InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", frame(2.0))),
			]),
			InstanceBuilder::new("Attachment").with_name("Fixed"),
			InstanceBuilder::new("Beam").with_name("Ray"),
		]);
		let refs = [
			("Rig".to_string(), "PrimaryPart".to_string(), "Rig.Body".to_string()),
			("Ray".to_string(), "Attachment0".to_string(), "Rig.Mount.Tip".to_string()),
			("Ray".to_string(), "Attachment1".to_string(), "Fixed".to_string()),
		];
		let parents = [String::new(), String::new(), String::new()];
		for single in [true, false] {
			let mut live = Live::new().with_mode(super::Mode::Check).with_single_doc(single);
			for (i, body) in [10.0, 30.0, 40.0].into_iter().enumerate() {
				let t = at(i as u32);
				let tip = if i == 0 { 12.0 } else { 32.0 };
				let motion = |target: &str, x: f32| serde_json::json!({"target": target, "keys": [{"at": t, "cframe": [x, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}]});
				let mut keys = vec![motion("Rig.Body", body)];
				if i < 2 {
					keys.push(motion("Rig.Mount.Tip", tip));
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [t], "motion": keys})).unwrap();
				live.push(LiveFrame {
					scene: (i == 0).then_some(scene.as_slice()),
					parents: if i == 0 { &parents } else { &[] },
					refs: if i == 0 { &refs } else { &[] },
					playback: &playback,
					camera: b"[]",
				}).unwrap();
				assert_eq!(live.frame().unwrap().beams[0].attachment0.translation.x, tip);
			}
			assert_eq!(live.differed(), 0);
			assert_eq!(live.documents_differed(), 0);
			assert_eq!(live.remade(), 0);
		}
	}

	/// A small random stream, the same for a seed: a rig walking and holding still, a trail and an emitter on it, effects
	/// switched under a model that new parts keep coming into, a model parented out of the world and back and into a
	/// folder, parts parented into a folder in another order than they first moved, beams given their attachments later
	/// by reference, Explosions, two frames in a take at times.
	struct Stream {
		random: Random,
		frame: u32,
		parts: u32,
		beams: u32,
	}

	/// A take: new roots (with their parents' paths), references, playback entries, camera keys
	type Take = (Vec<(InstanceBuilder, String)>, Vec<(String, String, String)>, serde_json::Value, serde_json::Value);

	/// Hands a take to each of `lives`.
	fn push_take(lives: &mut [&mut Live], (roots, refs, playback, camera): Take) {
		let parents: Vec<String> = roots.iter().map(|(_, parent)| parent.clone()).collect();
		let scene = (!roots.is_empty()).then(|| model(roots.into_iter().map(|(root, _)| root).collect()));
		let playback = serde_json::to_vec(&playback).unwrap();
		let camera = serde_json::to_vec(&camera).unwrap();
		for live in lives {
			live.push(LiveFrame { scene: scene.as_deref(), parents: &parents, refs: &refs, playback: &playback, camera: &camera }).unwrap();
		}
	}

	/// The tests' random numbers, the same for a seed.
	struct Random(u64);

	impl Random {
		fn next(&mut self) -> u64 {
			self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
			self.0 >> 33
		}

		fn chance(&mut self, percent: u64) -> bool {
			self.next() % 100 < percent
		}
	}

	impl Stream {
		fn world() -> InstanceBuilder {
			let body = InstanceBuilder::new("Part")
				.with_name("Body")
				.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
				.with_property("CFrame", CFrame::new(Vector3::new(0.0, 3.0, 0.0), Matrix3::identity()))
				.with_child(InstanceBuilder::new("Attachment").with_name("A0").with_property("CFrame", CFrame::new(Vector3::new(0.0, 1.0, 0.0), Matrix3::identity())))
				.with_child(InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", CFrame::new(Vector3::new(0.0, -1.0, 0.0), Matrix3::identity())))
				.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Sparks").with_property("Enabled", false).with_property("Rate", 40.0f32))
				.with_child(InstanceBuilder::new("PointLight").with_name("Lamp").with_property("Enabled", false));
			let rig = InstanceBuilder::new("Model").with_name("Rig").with_child(body);
			let core = InstanceBuilder::new("Part")
				.with_name("Core")
				.with_property("CFrame", CFrame::new(Vector3::new(6.0, 2.0, 0.0), Matrix3::identity()))
				.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Glow").with_property("Rate", 15.0f32))
				.with_child(InstanceBuilder::new("Fire").with_name("Flame").with_property("Enabled", false));
			let fx = InstanceBuilder::new("Model").with_name("Fx").with_child(core);
			let pad = InstanceBuilder::new("Part").with_name("Pad").with_property("Size", Vector3::new(8.0, 1.0, 8.0)).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
			let crates = (0..3).map(|index| InstanceBuilder::new("Part").with_name(format!("Crate{index}")).with_property("CFrame", CFrame::new(Vector3::new(-4.0 - index as f32 * 2.0, 1.0, 3.0), Matrix3::identity())));
			InstanceBuilder::new("Folder").with_name("World").with_child(rig).with_child(fx).with_child(pad).with_children(crates).with_child(InstanceBuilder::new("Folder").with_name("Store"))
		}

		/// The next take: new roots (with their parents' paths), references, playback entries, camera keys.
		fn take(&mut self) -> Take {
			let mut roots = Vec::new();
			let mut refs = Vec::new();
			let mut actions = Vec::new();
			let mut motion = Vec::new();
			let mut frames = Vec::new();
			let mut camera = Vec::new();
			if self.frame == 0 {
				roots.push((Self::world(), String::new()));
			}
			let count = if self.frame > 0 && self.random.chance(20) { 2 } else { 1 };
			for _ in 0..count {
				let frame = self.frame;
				self.frame += 1;
				let t = at(frame);
				frames.push(t);
				let x = (frame as f64 * 0.3).sin() * 4.0;
				camera.push(serde_json::json!({"at": t, "cframe": [x, 6.0, 14.0, 1.0, 0.0, 0.0, 0.0, 0.94, 0.33, 0.0, -0.33, 0.94], "fov": 70.0}));
				// the rig walks, or holds still (no key) for a while
				if frame == 0 || self.random.chance(70) {
					let y = 3.0 + (frame % 7) as f64 * 0.1;
					motion.push(serde_json::json!({"keys": [{"at": t, "cframe": [x, y, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]}], "target": "World.Rig.Body"}));
				}
				if self.random.chance(30) {
					actions.push(serde_json::json!({"at": t, "set": {"Transparency": (self.random.next() % 10) as f64 / 10.0}, "target": "World.Pad"}));
				}
				if self.random.chance(15) {
					actions.push(serde_json::json!({"at": t, "enabled": self.random.chance(50), "target": "World.Fx"}));
				}
				if self.random.chance(15) {
					actions.push(serde_json::json!({"at": t, "class": "ParticleEmitter", "enabled": self.random.chance(60), "target": "World.Rig.Body.Sparks"}));
				}
				if self.random.chance(10) {
					actions.push(serde_json::json!({"at": t, "emit": 1 + self.random.next() % 5, "target": "World.Rig.Body.Sparks"}));
				}
				if self.random.chance(8) {
					actions.push(serde_json::json!({"at": t, "set": {"Enabled": self.random.chance(50)}, "target": "World.Rig.Body.Lamp"}));
				}
				if self.random.chance(6) {
					let to = ["", "World", "World.Store"][(self.random.next() % 3) as usize];
					actions.push(serde_json::json!({"at": t, "parent": to, "target": "World.Fx"}));
				}
				if self.random.chance(6) {
					let index = self.random.next() % 3;
					let to = ["World.Store", "World", ""][(self.random.next() % 3) as usize];
					actions.push(serde_json::json!({"at": t, "parent": to, "target": format!("World.Crate{index}")}));
				}
				if self.random.chance(10) {
					// a new part with its emitter under the switched model, after its switches
					let name = format!("P{}", self.parts);
					self.parts += 1;
					let part = InstanceBuilder::new("Part")
						.with_name(name.clone())
						.with_property("CFrame", CFrame::new(Vector3::new(6.0, 4.0 + self.parts as f32, 0.0), Matrix3::identity()))
						.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Puff").with_property("Rate", 8.0f32));
					roots.push((part, "World.Fx".into()));
					if self.random.chance(50) {
						actions.push(serde_json::json!({"at": t, "set": {"Color": [0.2, 0.4, 0.9]}, "target": format!("World.Fx.{name}")}));
					}
				}
				if self.random.chance(5) {
					let name = format!("Boom{}", self.parts);
					self.parts += 1;
					roots.push((InstanceBuilder::new("Explosion").with_name(name), "World".into()));
				}
				if self.random.chance(6) {
					// a model with an emitter that appears now: the recorder hides it from the start (out of the world at 0)
					// and shows it at its frame, in one take
					let name = format!("Prop{}", self.parts);
					self.parts += 1;
					let base = InstanceBuilder::new("Part")
						.with_name("Base")
						.with_property("CFrame", CFrame::new(Vector3::new(-6.0, 1.0 + self.parts as f32, -3.0), Matrix3::identity()))
						.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 12.0f32));
					roots.push((InstanceBuilder::new("Model").with_name(name.clone()).with_child(base), "World".into()));
					actions.push(serde_json::json!({"at": 0.0, "parent": "", "target": format!("World.{name}")}));
					actions.push(serde_json::json!({"at": t, "parent": "World", "target": format!("World.{name}")}));
				}
				if self.random.chance(6) {
					let name = format!("Beam{}", self.beams);
					self.beams += 1;
					roots.push((InstanceBuilder::new("Beam").with_name(name.clone()).with_property("Width0", 0.5f32).with_property("Width1", 0.5f32), "World.Rig.Body".into()));
					refs.push((format!("World.Rig.Body.{name}"), "Attachment0".into(), "World.Rig.Body.A0".into()));
					refs.push((format!("World.Rig.Body.{name}"), "Attachment1".into(), "World.Fx.Core".into()));
				}
			}
			// (the recorder hands over a take's actions record by record, not in time order)
			if actions.len() > 1 && self.random.chance(50) {
				actions.reverse();
			}
			let playback = serde_json::json!({"actions": actions, "motion": motion, "frames": frames});
			(roots, refs, playback, serde_json::Value::Array(camera))
		}
	}

	/// What a recorder hides from the start as it appears later (parented out of the world at 0 and back at its frame, in
	/// the take it came in) extends the kept resolution, after other actions and parentings, and draws what resolving anew
	/// draws.
	#[test]
	fn what_came_hidden_from_the_start_extends_the_kept_resolution() {
		let mut live = Live::new().with_mode(super::Mode::Check);
		let mut frame = 0;
		for index in 0..12 {
			let t = at(frame);
			let mut roots = Vec::new();
			let mut actions = vec![
				serde_json::json!({"at": t, "set": {"Transparency": (index % 3) as f64 / 4.0}, "target": "World.Pad"}),
				serde_json::json!({"at": t, "parent": (["World.Store", "World"][index % 2]), "target": "World.Crate1"}),
			];
			if index == 0 {
				roots.push((Stream::world(), String::new()));
			} else if index % 3 == 0 {
				let name = format!("Prop{index}");
				let base = InstanceBuilder::new("Part")
					.with_name("Base")
					.with_property("CFrame", CFrame::new(Vector3::new(-6.0, 1.0, -3.0), Matrix3::identity()))
					.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 12.0f32));
				roots.push((InstanceBuilder::new("Model").with_name(name.clone()).with_child(base), "World".into()));
				actions.push(serde_json::json!({"at": 0.0, "parent": "", "target": format!("World.{name}")}));
				actions.push(serde_json::json!({"at": t, "parent": "World", "target": format!("World.{name}")}));
			}
			frame += 1;
			push_take(&mut [&mut live], (roots, Vec::new(), serde_json::json!({"actions": actions, "frames": [t]}), serde_json::json!([])));
			live.scene().unwrap();
		}
		assert_eq!((live.differed(), live.documents_differed(), live.remade()), (0, 0, 0));
		// (an earlier action on what was there before is still made anew)
		let t = at(frame);
		let actions = serde_json::json!([{"at": 0.0, "parent": "", "target": "World.Crate2"}]);
		let playback = serde_json::to_vec(&serde_json::json!({"actions": actions, "frames": [t]})).unwrap();
		live.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &playback, camera: b"[]" }).unwrap();
		live.scene().unwrap();
		assert_eq!((live.differed(), live.documents_differed(), live.remade()), (0, 0, 1));
	}

	#[test]
	fn live_viewport_zoom_starts_from_the_limit_when_the_camera_returns() {
		use crate::render::camera::CameraSpec;
		use crate::scene::guis::ViewportKind;
		use glam::{Vec3, Vec4};
		use serde_json::json;

		let view = "PlayerGui.Menu.View";
		let lens = "PlayerGui.Menu.View.Lens";
		let other = "PlayerGui.Menu.View.Other";
		let yaw = Matrix3::new(Vector3::new(0.0, 0.0, 1.0), Vector3::new(0.0, 1.0, 0.0), Vector3::new(-1.0, 0.0, 0.0));
		let camera = |name: &str, fov: f32| InstanceBuilder::new("Camera").with_name(name).with_property("FieldOfView", fov)
			.with_property("CFrame", CFrame::new(Vector3::new(10.0, 0.0, 0.0), yaw));
		let frame = InstanceBuilder::new("ViewportFrame").with_name("View")
			.with_child(camera("Lens", 70.0)).with_child(camera("Other", 40.0))
			.with_child(InstanceBuilder::new("WorldModel").with_child(InstanceBuilder::new("Part")));
		let menu = InstanceBuilder::new("ScreenGui").with_name("Menu").with_child(frame);
		let bytes = model(vec![InstanceBuilder::new("PlayerGui").with_name("PlayerGui").with_child(menu)]);
		let mut live = Live::new().with_mode(super::Mode::Kept);
		live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], refs: &[(view.into(), "CurrentCamera".into(), lens.into())], ..Default::default() }).unwrap();
		let steps = [
			(lens, json!({"FieldOfView":70}), 70.0f32),
			(lens, json!({"FieldOfView":{"add":60}}), 120.0),
			(view, json!({"CurrentCamera":other}), 40.0),
			(lens, json!({"FieldOfView":{"add":-1}}), 40.0),
			(view, json!({"CurrentCamera":lens}), 119.0),
			(lens, json!({"FieldOfView":{"add":-130}}), 1.0),
			(lens, json!({"FieldOfView":{"add":1}}), 2.0),
		];
		for (i, (target, set, expected)) in steps.into_iter().enumerate() {
			let t = at(i as u32);
			let playback = serde_json::to_vec(&json!({"frames":[t], "actions":[{"at":t, "target":target, "set":set}]})).unwrap();
			live.push(LiveFrame { playback: &playback, ..Default::default() }).unwrap();
			let scene = live.frame().unwrap();
			let viewport = scene.guis.iter().flat_map(|gui| &gui.viewports).next().unwrap();
			let ViewportKind::Framed(camera) = &viewport.kind else { panic!("expected a framed world") };
			assert_eq!(camera.fov, expected, "frame {i}");
			let spec = CameraSpec::CFrame { components: camera.camera, fov: camera.fov, near: None };
			for (w, h) in [(400, 200), (200, 400)] {
				let placed = spec.place(None, w, h);
				let aspect = w as f32 / h as f32;
				let up = (expected.to_radians() * 0.5).tan();
				// Looking down -X with -Z to the right.
				let point = Vec3::new(0.0, 2.5 * up, -5.0 * aspect * up);
				let ndc = placed.view_projection(aspect).project_point3(point);
				assert!((ndc.x - 0.5).abs() < 1e-5 && (ndc.y - 0.25).abs() < 1e-5);
				let ray = placed.ray_unprojection(aspect) * Vec4::new(0.5, 0.25, 1.0, 1.0);
				assert!(ray.truncate().normalize().distance((point - placed.eye).normalize()) < 1e-5);
			}
			assert_eq!(live.remade(), 0);
		}
	}

	#[test]
	fn live_is_still_since_draw_tracks_camera_actions_and_effects() {
		let mut live = Live::new().without_screen();
		assert!(!live.is_still_since_draw(), "not still before the first draw");
		let cam = |x: f64, at: f64| serde_json::to_vec(&serde_json::json!([{"at": at, "cframe": [x, 5.0, 12.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "fov": 70.0}])).unwrap();
		let scene_bytes = model(vec![mover()]);
		let pb0 = serde_json::to_vec(&serde_json::json!({"frames": [0.0]})).unwrap();
		live.push(LiveFrame { scene: Some(&scene_bytes), parents: &[String::new()], refs: &[], playback: &pb0, camera: &cam(0.0, 0.0) }).unwrap();
		assert!(!live.is_still_since_draw());
		live.frame().unwrap();
		assert!(live.is_still_since_draw(), "still right after drawing a static scene");

		// Advancing frame with identical camera and no world deltas stays still.
		let pb1 = serde_json::to_vec(&serde_json::json!({"frames": [at(1)]})).unwrap();
		live.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &pb1, camera: &cam(0.0, at(1)) }).unwrap();
		assert!(live.is_still_since_draw(), "identical camera key and empty delta stays still");

		// PlayerGui-only actions are filtered out by `without_screen`, so the 3D world remains still.
		let pb_gui = serde_json::to_vec(&serde_json::json!({"actions": [{"at": at(2), "set": {"Visible": false}, "target": "PlayerGui.Hud"}], "frames": [at(2)]})).unwrap();
		live.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &pb_gui, camera: &cam(0.0, at(2)) }).unwrap();
		assert!(live.is_still_since_draw(), "PlayerGui-only action does not dirty the 3D world");

		// Moving the camera breaks stillness until redrawn.
		let pb3 = serde_json::to_vec(&serde_json::json!({"frames": [at(3)]})).unwrap();
		live.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &pb3, camera: &cam(1.0, at(3)) }).unwrap();
		assert!(!live.is_still_since_draw(), "camera move breaks stillness");
		live.frame().unwrap();
		assert!(live.is_still_since_draw(), "still again after redrawing");

		// Enabling a particle emitter via timeline action breaks stillness on subsequent frames even with empty takes.
		let pb4 = serde_json::to_vec(&serde_json::json!({"actions": [{"at": at(4), "class": "ParticleEmitter", "enabled": true, "target": "Mover.Sparks"}], "frames": [at(4)]})).unwrap();
		live.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &pb4, camera: &cam(1.0, at(4)) }).unwrap();
		assert!(!live.is_still_since_draw());
		live.frame().unwrap();
		let pb5 = serde_json::to_vec(&serde_json::json!({"frames": [at(5)]})).unwrap();
		live.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &pb5, camera: &cam(1.0, at(5)) }).unwrap();
		assert!(!live.is_still_since_draw(), "active ParticleEmitter is never still when time advances");
	}

	#[test]
	fn a_kept_live_scene_is_the_scene_resolved_anew_at_each_frame() {
		for seed in [1u64, 7, 42, 1234] {
			let mut live = Live::new().with_mode(super::Mode::Check);
			let mut stream = Stream { random: Random(seed), frame: 0, parts: 0, beams: 0 };
			while stream.frame < 150 {
				push_take(&mut [&mut live], stream.take());
				live.scene().unwrap();
			}
			assert_eq!((live.differed(), live.documents_differed()), (0, 0), "seed {seed}");
		}
	}

	/// A top-level part parked out of the world and brought back starts its effects afresh, live as in a clip.
	#[test]
	fn a_top_level_part_out_of_the_world_and_back_starts_its_effects_afresh() {
		let mut live = Live::new().with_mode(super::Mode::Check);
		for frame in 0..60 {
			let mut roots = Vec::new();
			if frame == 0 {
				let sparks = InstanceBuilder::new("ParticleEmitter").with_name("Sparks").with_property("Rate", 30.0f32);
				roots.push((InstanceBuilder::new("Part").with_name("Fx").with_child(sparks), String::new()));
				roots.push((InstanceBuilder::new("Folder").with_name("World"), String::new()));
			}
			let actions = match frame {
				20 => serde_json::json!([{"at": at(frame), "parent": "", "target": "Fx"}]),
				40 => serde_json::json!([{"at": at(frame), "parent": "World", "target": "Fx"}]),
				_ => serde_json::json!([]),
			};
			let camera = serde_json::json!([{"at": at(frame), "cframe": [0.0, 0.0, 14.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "fov": 70.0}]);
			push_take(&mut [&mut live], (roots, Vec::new(), serde_json::json!({"actions": actions, "motion": [], "frames": [at(frame)]}), camera));
			let scene = live.scene().unwrap();
			let births = scene.particles.first().and_then(|emitter| emitter.births.as_ref()).map_or(0, |births| births.len());
			assert!(frame < 40 || births <= (frame as usize - 40) / 2 + 1, "{births} particles at frame {frame}: some were born while it was away");
		}
		assert_eq!((live.differed(), live.documents_differed()), (0, 0));
	}

	/// A board of ViewportFrames on a part in the world, as a shop's billboard shows its units: a skinned rig whose Bones and
	/// parts move, one in a frame the GUI hides, one that fades away whole, a camera in a frame's world, a joint that takes
	/// another part, parts that come into a world and leave it for the place's; and a label beside them.
	struct Board {
		random: Random,
		frame: u32,
		/// What the next takes may change besides the rigs' motion
		events: bool,
		added: u32,
		out: bool,
		/// Where the camera looks in each frame: at the board, or away from it (none: no camera keys)
		look: Option<fn(u32) -> bool>,
	}

	impl Board {
		fn chance(&mut self, percent: u64) -> bool {
			self.events && self.random.chance(percent)
		}

		fn frame(name: &str, class: &str) -> InstanceBuilder {
			let place = CFrame::new(Vector3::new(0.0, 1.0, 12.0), Matrix3::identity());
			let body = InstanceBuilder::new("MeshPart").with_name("Body").with_property("MeshId", rbx_dom_weak::types::ContentId::from("rbxassetid://1")).with_property("HasSkinnedMesh", true).with_property("Size", Vector3::new(2.0, 3.0, 1.0)).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
			let hip = InstanceBuilder::new("Bone").with_name("Hip").with_child(InstanceBuilder::new("Bone").with_name("Knee"));
			let root = InstanceBuilder::new("Part").with_name("Root").with_property("Size", Vector3::new(1.0, 1.0, 1.0)).with_child(hip);
			let spare = InstanceBuilder::new("Part").with_name("Spare").with_property("CFrame", CFrame::new(Vector3::new(3.0, 0.0, 0.0), Matrix3::identity())).with_child(InstanceBuilder::new("Bone").with_name("Wing"));
			let joint = InstanceBuilder::new("Motor6D").with_name("Joint").with_property("Part0", root.referent()).with_property("Part1", body.referent());
			// (an emitter on the rig: a ViewportFrame draws none)
			let aura = InstanceBuilder::new("ParticleEmitter").with_name("Aura").with_property("Rate", 20.0f32);
			let root = root.with_child(aura);
			let rig = InstanceBuilder::new("Model").with_name("Rig").with_child(body).with_child(root).with_child(spare).with_child(joint);
			InstanceBuilder::new(class)
				.with_name(name)
				.with_property("CameraCFrame", place)
				.with_property("CameraFieldOfView", 50.0f32)
				.with_child(InstanceBuilder::new("WorldModel").with_name("World").with_child(rig))
				.with_child(InstanceBuilder::new("UICorner").with_name("Corner"))
		}

		fn take(&mut self) -> Take {
			let frame = self.frame;
			self.frame += 1;
			let t = at(frame);
			let (mut roots, mut actions, mut motion) = (Vec::new(), Vec::new(), Vec::new());
			if frame == 0 {
				let hidden = InstanceBuilder::new("Frame").with_name("Panel").with_property("Visible", false).with_child(Self::frame("Hidden", "ViewportFrame"));
				let label = InstanceBuilder::new("TextLabel").with_name("Label").with_property("Text", "Units").with_property("ZIndex", 3i32);
				// (as r-engine records a PlayerGui's GUIs, in the Adornee they name; the last one is the part's own, whose frames a client leaves
				// empty)
				let post = InstanceBuilder::new("Part").with_name("Post").with_property("Size", Vector3::new(8.0, 6.0, 1.0));
				let adornee = rbx_dom_weak::types::Variant::Ref(post.referent());
				let board = InstanceBuilder::new("SurfaceGui").with_name("Board").with_property("Adornee", adornee.clone()).with_child(Self::frame("Shown", "ViewportFrame")).with_child(Self::frame("Fading", "ViewportFrame")).with_child(hidden).with_child(label);
				let sign = InstanceBuilder::new("BillboardGui").with_name("Sign").with_property("Adornee", adornee).with_child(Self::frame("Shown", "ViewportFrame"));
				let bare = InstanceBuilder::new("SurfaceGui").with_name("Bare").with_child(Self::frame("Shown", "ViewportFrame"));
				let post = post.with_child(board).with_child(sign).with_child(bare);
				roots.push((InstanceBuilder::new("Folder").with_name("World").with_child(post), String::new()));
				// a menu's, on the screen (a live scene without its screen leaves it out)
				let menu = InstanceBuilder::new("ScreenGui").with_name("Menu").with_child(Self::frame("Shown", "ViewportFrame")).with_child(InstanceBuilder::new("TextLabel").with_name("Label"));
				roots.push((InstanceBuilder::new("PlayerGui").with_name("PlayerGui").with_child(menu), String::new()));
			}
			// (moved, not turned: a turn's keys rounded to f32 are not quite a rotation, which a kept and a fresh document
			// round apart)
			let (sin, cos) = (frame as f64 * 0.07).sin_cos();
			let turned = |x: f64| serde_json::json!([x + sin, cos, 0.25 * sin, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
			for (at_frame, x) in [("World.Post.Board.Shown", 0.0), ("World.Post.Board.Fading", 0.5), ("World.Post.Board.Panel.Hidden", 1.0), ("World.Post.Sign.Shown", 1.5), ("World.Post.Bare.Shown", 1.8), ("PlayerGui.Menu.Shown", 2.0)] {
				for (what, x) in [("Root", x), ("Root.Hip", x + 0.1), ("Root.Hip.Knee", x + 0.2), ("Body", x + 0.3)] {
					if !self.events || self.random.next() % 100 < 70 {
						motion.push(serde_json::json!({"keys": [{"at": t, "cframe": turned(x)}], "target": format!("{at_frame}.World.Rig.{what}")}));
					}
				}
			}
			if self.chance(10) {
				let visible = self.random.next().is_multiple_of(2);
				actions.push(serde_json::json!({"at": t, "set": {"Visible": visible}, "target": "World.Post.Board.Panel"}));
			}
			if self.chance(12) {
				let gone = if self.random.next().is_multiple_of(2) { 1.0 } else { 0.0 };
				for part in ["Body", "Root", "Spare"] {
					actions.push(serde_json::json!({"at": t, "set": {"Transparency": gone}, "target": format!("World.Post.Board.Fading.World.Rig.{part}")}));
				}
			}
			if self.chance(10) {
				let text = format!("Units {frame}");
				actions.push(serde_json::json!({"at": t, "set": {"Text": text}, "target": "World.Post.Board.Label"}));
			}
			if self.chance(10) {
				let opacity = (self.random.next() % 3) as f64 * 0.5;
				actions.push(serde_json::json!({"at": t, "set": {"ImageTransparency": opacity}, "target": "World.Post.Board.Shown"}));
			}
			if self.chance(10) {
				actions.push(serde_json::json!({"at": t, "set": {"Enabled": !self.random.next().is_multiple_of(3)}, "target": "World.Post.Sign"}));
			}
			if self.chance(10) {
				let text = format!("Menu {frame}");
				actions.push(serde_json::json!({"at": t, "set": {"Text": text}, "target": "PlayerGui.Menu.Label"}));
			}
			// the joint takes another part, whose Bones are others
			if self.chance(10) {
				let part = if self.random.next().is_multiple_of(2) { "Root" } else { "Spare" };
				actions.push(serde_json::json!({"at": t, "set": {"Part0": format!("World.Post.Board.Shown.World.Rig.{part}")}, "target": "World.Post.Board.Shown.World.Rig.Joint"}));
			}
			// a part that comes: into a frame's world, or into the place (which changes nothing in the GUIs)
			if self.chance(12) {
				self.added += 1;
				let part = InstanceBuilder::new("Part").with_name(format!("Extra{}", self.added)).with_property("CFrame", CFrame::new(Vector3::new(1.0, 2.0, 0.0), Matrix3::identity()));
				roots.push((part, if self.random.next().is_multiple_of(2) { "World.Post.Board.Shown.World.Rig".to_string() } else { "World".to_string() }));
			}
			// the spare part leaves its rig for the place and comes back, moving all the while (not with a camera: a scene
			// resolved anew, which that test compares with, walks a moved stretch where the file has it)
			if self.look.is_none() && self.chance(10) {
				self.out = !self.out;
				actions.push(serde_json::json!({"at": t, "parent": if self.out { "World" } else { "World.Post.Sign.Shown.World.Rig" }, "target": "World.Post.Sign.Shown.World.Rig.Spare"}));
			}
			let playback = serde_json::json!({"actions": actions, "motion": motion, "frames": [t]});
			// the board (the post at the origin) seen from 30 studs in front, or the camera turned round
			let camera = match self.look {
				Some(look) => {
					let turn = if look(frame) { 1.0 } else { -1.0 };
					serde_json::json!([{"at": t, "cframe": [0.0, 3.0, -30.0, -turn, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -turn], "fov": 70.0}])
				}
				None => serde_json::json!([]),
			};
			(roots, Vec::new(), playback, camera)
		}

		fn run(seed: u64, events: bool, screen: bool, frames: u32, each: impl FnMut(u32, &Scene)) {
			Self::run_with(seed, events, screen, frames, super::Mode::Check, None, each);
		}

		#[allow(clippy::too_many_arguments)]
		fn run_with(seed: u64, events: bool, screen: bool, frames: u32, mode: super::Mode, look: Option<fn(u32) -> bool>, mut each: impl FnMut(u32, &Scene)) {
			let live = Live::new().with_mode(mode);
			let mut live = if screen { live } else { live.without_screen() };
			let mut board = Board { random: Random(seed), frame: 0, events, added: 0, out: false, look };
			while board.frame < frames {
				push_take(&mut [&mut live], board.take());
				each(board.frame, &live.scene().unwrap());
			}
			assert_eq!((live.differed(), live.documents_differed()), (0, 0), "seed {seed}, screen {screen}");
		}
	}

	/// What a GUI's ViewportFrames show is, whatever changes in and around them, what a GUI read anew shows.
	#[test]
	fn a_guis_viewport_worlds_kept_are_the_worlds_read_anew() {
		for seed in [3u64, 11, 77, 2026] {
			for screen in [false, true] {
				Board::run(seed, true, screen, 150, |_, _| {});
			}
		}
	}

	/// While only what is in its ViewportFrames moves, a GUI is not read again: its content stays the one it had.
	#[test]
	fn a_rig_moving_in_a_viewport_frame_leaves_its_guis_content_alone() {
		// (the world's two; and the screen's, in a live scene that keeps its screen)
		for (screen, guis) in [(false, 2), (true, 3)] {
			let mut first: Vec<std::sync::Arc<Vec<u8>>> = Vec::new();
			let mut bones = vec![std::collections::BTreeSet::new(); guis];
			Board::run(5, false, screen, 40, |frame, scene| {
				// (the GUIs with ViewportFrames: a scene with its screen holds Roblox's own too)
				let shown: Vec<_> = scene.guis.iter().filter(|gui| !gui.viewports.is_empty()).collect();
				let content: Vec<_> = shown.iter().map(|gui| gui.content.clone()).collect();
				assert_eq!(content.len(), guis);
				if frame == 2 {
					first = content;
				} else if frame > 2 {
					assert!(content.iter().zip(&first).all(|(now, then)| std::sync::Arc::ptr_eq(now, then)), "frame {frame}, screen {screen}");
				}
				for (gui, places) in shown.iter().zip(&mut bones) {
					// (a bone of the part joined to the skinned one: the joints are found)
					let skeleton = gui.viewports[0].scene.parts.iter().find_map(|part| part.skeleton.as_ref()).expect("a skinned part");
					places.insert(format!("{:?}", skeleton.bones.get("Hip").expect("the joined part's bone")));
				}
			});
			assert!(bones.iter().all(|bones| bones.len() == 40), "and the rigs moved in every frame");
		}
	}

	/// While the camera looks away from a board its ViewportFrames keep what they showed, however their rigs move; when it
	/// turns back they show at once what a GUI read anew shows.
	#[test]
	fn a_guis_viewport_worlds_out_of_view_wait_until_it_comes_into_view() {
		fn look(frame: u32) -> bool {
			!(10..30).contains(&frame) && !(45..47).contains(&frame)
		}
		// (two loads of the file: their referents differ)
		let compared = |scene: &Scene| without_referents(&super::compared(scene));
		let mut anew = Vec::new();
		// (as a checked live scene compares it: without the screen's GUIs, which a scene without its screen leaves out)
		Board::run_with(9, true, false, 60, super::Mode::Anew, Some(look), |_, scene| {
			let mut scene = scene.clone();
			scene.guis.retain(|gui| !matches!(gui.kind, crate::scene::guis::GuiKind::Screen(_) | crate::scene::guis::GuiKind::Chrome(_)));
			anew.push(compared(&scene));
		});
		let mut held = None;
		Board::run_with(9, true, false, 60, super::Mode::Kept, Some(look), |frame, scene| {
			// (a GUI read whole, as a change in its own content reads it, shows its worlds as they are: what is held starts again)
			let worlds: Vec<_> = scene.guis.iter().flat_map(|gui| gui.viewports.iter().map(move |viewport| (gui.content.clone(), viewport.scene.clone()))).collect();
			if look(frame - 1) {
				let (kept, fresh) = (compared(scene), &anew[frame as usize - 1]);
				if &kept != fresh {
					let at = kept.bytes().zip(fresh.bytes()).take_while(|(x, y)| x == y).count();
					panic!("frame {frame}, in view, at byte {at}:\n  kept: {}\n  anew: {}", &kept[at.saturating_sub(200)..(at + 300).min(kept.len())], &fresh[at.saturating_sub(200)..(at + 300).min(fresh.len())]);
				}
				held = None;
			} else if let Some(held) = &held {
				type Held = Vec<(std::sync::Arc<Vec<u8>>, std::sync::Arc<Scene>)>;
				let read_whole = |a: &Held, b: &Held| a.len() != b.len() || a.iter().zip(b).any(|(a, b)| !std::sync::Arc::ptr_eq(&a.0, &b.0));
				let same = |a: &Held, b: &Held| a.iter().zip(b).all(|(a, b)| std::sync::Arc::ptr_eq(&a.1, &b.1));
				if !read_whole(&worlds, held) {
					assert!(same(&worlds, held), "frame {frame}, out of view");
				}
			}
			if !look(frame - 1) && held.as_ref().is_none_or(|held| held.len() != worlds.len() || held.iter().zip(&worlds).any(|(a, b)| !std::sync::Arc::ptr_eq(&a.0, &b.0))) {
				held = Some(worlds);
			}
		});
	}

	/// What a script sets inside a sign (its text, a picture's colour, a stroke under it) waits while the sign is out of view, and is all
	/// there in the first frame it shows again; what it sets on the sign itself doesn't wait, and can bring it into view.
	#[test]
	fn what_changes_inside_a_sign_out_of_view_waits_until_it_shows() {
		use rbx_dom_weak::types::{Color3, Content, UDim, UDim2};
		use serde_json::json;
		let sign = |name: &str, picture: bool| {
			let pixels = |x: i32, y: i32| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
			let mut gui = InstanceBuilder::new("BillboardGui").with_name("Sign").with_property("Size", UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0))).with_child(
				InstanceBuilder::new("Frame").with_name("Board").with_property("Size", pixels(80, 40)).with_child(
					InstanceBuilder::new("TextLabel").with_name("Words").with_property("Text", "0").with_property("Size", pixels(80, 20)).with_child(InstanceBuilder::new("UIStroke").with_name("Edge")),
				),
			);
			if picture {
				gui = gui.with_child(InstanceBuilder::new("ImageLabel").with_name("Mark").with_property("ImageContent", Content::from_uri("rbxassetid://7")).with_property("ImageColor3", Color3::new(1.0, 1.0, 1.0)).with_property("Size", pixels(10, 10)));
			}
			InstanceBuilder::new("Part").with_name(name).with_property("Anchored", true).with_property("CFrame", CFrame::new(Vector3::new(0.0, 5.0, 0.0), Matrix3::identity())).with_child(gui)
		};
		let first = model(vec![sign("Plain", false), sign("Pictured", true)]);
		// (past the sign, looking on; then at it)
		let away = |frame: u32| (4..14).contains(&frame) || (18..26).contains(&frame);
		let camera = |frame: u32| json!([{"at": at(frame), "cframe": [0, 5, if away(frame) { -40 } else { 30 }, 1, 0, 0, 0, 1, 0, 0, 0, 1], "fov": 70}]);
		let run = |mode: super::Mode| {
			let mut live = Live::new().without_screen().with_mode(mode).with_single_doc(true);
			let mut drawn = Vec::new();
			for frame in 0..30u32 {
				let mut actions = Vec::new();
				for name in ["Plain", "Pictured"].into_iter().filter(|_| frame > 0) {
					actions.push(json!({"at": at(frame), "target": format!("{name}.Sign.Board.Words"), "set": {"Text": frame.to_string()}}));
					actions.push(json!({"at": at(frame), "target": format!("{name}.Sign.Board.Words.Edge"), "set": {"Thickness": 1 + frame % 3}}));
					// (so far from its part while that is out of view that it comes into it)
					if frame == 22 {
						actions.push(json!({"at": at(frame), "target": format!("{name}.Sign"), "set": {"StudsOffsetWorldSpace": [0, 0, -60]}}));
					}
				}
				if frame > 0 {
					actions.push(json!({"at": at(frame), "target": "Pictured.Sign.Mark", "set": {"ImageColor3": [1.0, f64::from(frame % 5) / 5.0, 0.0]}}));
				}
				let playback = serde_json::to_vec(&json!({"frames": [at(frame)], "actions": actions})).unwrap();
				let camera = serde_json::to_vec(&camera(frame)).unwrap();
				let scene = (frame == 0).then_some(&first[..]);
				let parents = vec![String::new(); if frame == 0 { 2 } else { 0 }];
				live.push(LiveFrame { scene, parents: &parents, refs: &[], playback: &playback, camera: &camera }).unwrap();
				let mut scene = live.frame().unwrap().clone();
				// (the one resolved anew has Roblox's own GUI too)
				scene.guis.retain(|gui| !matches!(gui.kind, crate::scene::guis::GuiKind::Screen(_) | crate::scene::guis::GuiKind::Chrome(_)));
				assert_eq!(scene.guis.len(), 2, "frame {frame}");
				if let super::Mode::Kept = mode {
					unwritten(&scene.guis, frame);
				}
				drawn.push((scene.guis.iter().map(|gui| gui.content_hash).collect::<Vec<_>>(), without_referents(&super::compared(&scene))));
			}
			drawn
		};
		let (kept, anew) = (run(super::Mode::Kept), run(super::Mode::Anew));
		for frame in 0..30u32 {
			let (now, before) = (&kept[frame as usize], &kept[(frame as usize).saturating_sub(1)]);
			if !away(frame) || frame >= 22 {
				assert_eq!(now.1, anew[frame as usize].1, "frame {frame}: in view");
				assert!(frame == 0 || now.0.iter().zip(&before.0).all(|(a, b)| a != b), "frame {frame}: its words changed");
			} else if away(frame - 1) {
				assert_eq!(now.0, before.0, "frame {frame}: out of view");
			}
		}
	}

	/// A live scene's world GUIs are kept as what r-interface draws them from in its own process, and not written out, also with pictures and
	/// ViewportFrames drawn apart.
	fn unwritten(guis: &[crate::scene::guis::Gui], frame: impl std::fmt::Display) {
		for gui in guis {
			assert!(gui.content.is_empty() && gui.dom.is_some(), "frame {frame}: {} is written out, {} bytes", gui.path, gui.content.len());
		}
	}

	/// What a frame sets: targets, and the properties of each.
	type Sets = Vec<(&'static str, serde_json::Value)>;

	/// A camera at 5 studs up that looks down -z.
	const LEVEL: [f32; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

	/// Two parts, `Board` and `Wall`, with a sign each (`signs`), and a third one, `Stand`, with a Camera, `Lens`; then a frame for each of
	/// `frames`: where the camera stands along z (turned as `turn` has it, with a field of view of `fov`) and what is set (target, properties).
	/// Each frame's signs as the kept scene has them and as one resolved anew does: the hashes of their contents, and the whole scene as text.
	fn signs_over(signs: [InstanceBuilder; 2], (turn, fov): ([f32; 9], u32), frames: &[(f32, Sets)]) -> [Vec<(Vec<u64>, String)>; 2] {
		use rbx_dom_weak::types::{UDim, UDim2};
		use serde_json::json;
		let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("Anchored", true).with_property("CFrame", CFrame::new(Vector3::new(0.0, 5.0, 0.0), Matrix3::identity()));
		let words = || InstanceBuilder::new("TextLabel").with_name("Words").with_property("Text", "first").with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)));
		let [board, wall] = signs.map(|sign| sign.with_name("Sign").with_child(words()));
		let first = model(vec![part("Board").with_child(board), part("Wall").with_child(wall), part("Stand").with_child(InstanceBuilder::new("Camera").with_name("Lens"))]);
		[super::Mode::Kept, super::Mode::Anew].map(|mode| {
			let mut live = Live::new().without_screen().with_mode(mode).with_single_doc(true);
			let frame_of = |(frame, (z, set)): (usize, &(f32, Sets))| {
				let time = at(frame as u32);
				let actions: Vec<_> = set.iter().map(|(target, set)| json!({"at": time, "target": target, "set": set})).collect();
				let playback = serde_json::to_vec(&json!({"frames": [time], "actions": actions})).unwrap();
				let cframe = [&[0.0, 5.0, *z][..], &turn].concat();
				let camera = serde_json::to_vec(&json!([{"at": time, "cframe": cframe, "fov": fov}])).unwrap();
				let parents = vec![String::new(); if frame == 0 { 3 } else { 0 }];
				live.push(LiveFrame { scene: (frame == 0).then_some(&first[..]), parents: &parents, refs: &[], playback: &playback, camera: &camera }).unwrap();
				let mut scene = live.frame().unwrap().clone();
				// (the one resolved anew has Roblox's own GUI too)
				scene.guis.retain(|gui| !matches!(gui.kind, crate::scene::guis::GuiKind::Screen(_) | crate::scene::guis::GuiKind::Chrome(_)));
				assert_eq!(scene.guis.len(), 2, "frame {frame}: both signs");
				if let super::Mode::Kept = mode {
					unwritten(&scene.guis, frame);
				}
				(scene.guis.iter().map(|gui| gui.content_hash).collect(), without_referents(&super::compared(&scene)))
			};
			frames.iter().enumerate().map(frame_of).collect()
		})
	}

	/// What was set inside a sign while it was out of view is there in the first frame it may be in view, whatever brings it there (the
	/// camera, its part, the part it is on by name, its being put on another), and whether or not something in it is set in that frame too.
	#[test]
	fn a_sign_that_comes_into_view_shows_what_was_set_in_it_before() {
		use rbx_dom_weak::types::{UDim, UDim2};
		use serde_json::json;
		let moved = |z: f32| json!({"CFrame": [0, 5, z, 1, 0, 0, 0, 1, 0, 0, 0, 1]});
		let signs = ["Board.Sign", "Wall.Sign"];
		// (behind the camera at z 30, and before it)
		let (behind, before) = (60.0, 0.0);
		let parts = |z: f32| vec![("Board", moved(z)), ("Wall", moved(z))];
		let on = |part: &str| -> Sets { signs.map(|sign| (sign, json!({"Adornee": part}))).to_vec() };
		// (what puts the signs out of view, where the camera then stands, and what brings them back)
		let cases: [(&str, f32, Sets, Sets); 4] = [
			("the camera", -40.0, Vec::new(), Vec::new()),
			("their parts", 30.0, parts(behind), parts(before)),
			("the part they are on", 30.0, [on("Stand"), vec![("Stand", moved(behind))]].concat(), vec![("Stand", moved(before))]),
			("another part", 30.0, parts(behind), on("Stand")),
		];
		let words = |text: &str| ["Board.Sign.Words", "Wall.Sign.Words"].map(|words| (words, json!({"Text": text}))).to_vec();
		for clips in [false, true] {
			for (name, away, hide, show) in &cases {
				for late in [false, true] {
					let back = if late { [words("as it comes"), show.clone()].concat() } else { show.clone() };
					let frames = [(30.0, Vec::new()), (*away, hide.clone()), (*away, words("unseen")), (*away, Vec::new()), (30.0, back), (30.0, Vec::new())];
					let board = InstanceBuilder::new("BillboardGui").with_property("Size", UDim2::new(UDim::new(4.0, 20), UDim::new(2.0, 10)));
					let wall = InstanceBuilder::new("SurfaceGui");
					let [kept, anew] = signs_over([board, wall].map(|sign| sign.with_property("ClipsDescendants", clips)), (LEVEL, 70), &frames);
					let said = format!("{name}, set as it comes: {late}, clips: {clips}");
					assert_eq!(kept[3].0, kept[1].0, "{said}: what is set out of view waits");
					for frame in [4, 5] {
						assert_eq!(kept[frame].1, anew[frame].1, "{said}: frame {frame}");
						assert!(kept[frame].0.iter().zip(&kept[1].0).all(|(now, before)| now != before), "{said}: frame {frame} has the new words");
					}
				}
			}
		}
	}

	/// A sign whose part is far to the side of the view may show in it all the same, and then nothing set in it waits: a billboard as wide as its
	/// pixels make it, one moved by its size (SizeOffset), a SurfaceGui with something far past its face, one seen in a very wide window.
	#[test]
	fn a_sign_that_reaches_into_view_from_out_of_it_is_kept_up_to_date() {
		use rbx_dom_weak::types::{Enum, UDim, UDim2, Vector2};
		use serde_json::json;
		let pixels = |x: i32, y: i32| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		let board = || InstanceBuilder::new("BillboardGui").with_property("Size", UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0)));
		// (on the side that looks back at the camera)
		let wall = || InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(2));
		let far = InstanceBuilder::new("Frame").with_name("Far").with_property("Position", pixels(70_000, 0)).with_property("Size", pixels(8_000, 600));
		// (which sign it is about, both, how the camera is turned, its field of view, how far its part is to the left of it and how far before it)
		let cases = [
			// (80 degrees to the side: 4,370 pixels from the middle of a view of 1920x1080. This one is 4,500 wide on each side of its anchor)
			("a billboard wide in pixels", 0, [board().with_property("Size", pixels(9_000, 200)), wall()], (LEVEL, 70), [394.0, 69.5]),
			// (to 34 studs from the middle)
			("a billboard moved by its size", 0, [board().with_property("SizeOffset", Vector2::new(90.0, 0.0)), wall()], (LEVEL, 70), [394.0, 69.5]),
			("a face with something far past it", 1, [board(), wall().with_child(far)], (LEVEL, 70), [394.0, 69.5]),
			// (at 0.97 of the half width of a window five times as wide as high)
			("a face in a wide window", 1, [board(), wall().with_property("ClipsDescendants", true)], (LEVEL, 30), [130.0, 100.0]),
			// (behind the camera, whose right is no right angle to the way it looks: 15 studs to its left and 20 from it, that puts the board 2 before it)
			("a billboard of a skewed camera", 0, [board().with_property("StudsOffset", Vector3::new(-15.0, 0.0, -20.0)), wall()], ([0.8, 0.0, 0.0, 0.0, 1.0, 0.0, 0.6, 0.0, 1.0], 70), [-13.5, -27.0]),
			// (2.4 studs before one whose right is too long to have a length in 32 bits: a view takes the world's for it)
			("a billboard of a camera with an endless axis", 0, [board().with_property("StudsOffset", Vector3::new(-15.0, 0.0, 0.0)), wall()], ([1e20, 0.0, 0.6, 0.0, 1.0, 0.0, 0.0, 0.0, 0.8], 70), [-15.0, 3.0]),
		];
		for (name, about, signs, camera, [left, before]) in cases {
			let there = json!({"CFrame": [-left, 5, 30.0 - before, 1, 0, 0, 0, 1, 0, 0, 0, 1]});
			let words = |text: &str| vec![(["Board.Sign.Words", "Wall.Sign.Words"][about], json!({"Text": text}))];
			let frames = [(30.0, ["Board", "Wall"].map(|part| (part, there.clone())).to_vec()), (30.0, words("a")), (30.0, words("b")), (30.0, Vec::new())];
			let [kept, anew] = signs_over(signs, camera, &frames);
			for frame in [1, 2] {
				assert_ne!(kept[frame].0[about], kept[frame - 1].0[about], "{name}, frame {frame}: its words changed");
			}
			for (frame, (kept, anew)) in kept.iter().zip(&anew).enumerate() {
				assert_eq!(kept.1, anew.1, "{name}, frame {frame}");
			}
		}
	}

	/// A ViewportFrame given another Camera while its sign is out of view goes by that one from then on: in the frame it comes into view, and in
	/// the next, in which nothing changes but the Camera, which is in no sign.
	#[test]
	fn a_sign_out_of_view_notes_the_camera_its_frame_is_given() {
		use rbx_dom_weak::types::{UDim, UDim2};
		use serde_json::json;
		let size = |x: f32, y: f32| UDim2::new(UDim::new(x, 0), UDim::new(y, 0));
		let frame = || InstanceBuilder::new("ViewportFrame").with_name("Frame").with_property("Size", size(1.0, 1.0)).with_child(InstanceBuilder::new("Part").with_name("Shown"));
		let signs = [InstanceBuilder::new("BillboardGui").with_property("Size", size(4.0, 2.0)).with_child(frame()), InstanceBuilder::new("SurfaceGui").with_child(frame())];
		let lens = |fov: u32| vec![("Stand.Lens", json!({"FieldOfView": fov}))];
		let named = ["Board.Sign.Frame", "Wall.Sign.Frame"].map(|frame| (frame, json!({"CurrentCamera": "Stand.Lens"}))).to_vec();
		// (as r-engine records a PlayerGui's signs: a client draws no ViewportFrame of others)
		let own = [("Board.Sign", json!({"Adornee": "Board"})), ("Wall.Sign", json!({"Adornee": "Wall"}))].to_vec();
		let frames = [(30.0, [own, lens(61)].concat()), (-40.0, Vec::new()), (-40.0, named), (30.0, Vec::new()), (30.0, lens(21)), (30.0, lens(41))];
		let [kept, anew] = signs_over(signs, (LEVEL, 70), &frames);
		for (frame, fov) in [(3, 61), (4, 21), (5, 41)] {
			assert_eq!(anew[frame].1.matches(&format!("fov: {fov}")).count(), 2, "frame {frame}: both are seen through it");
			assert_eq!(kept[frame].1, anew[frame].1, "frame {frame}");
		}
	}

	/// A long session of moving emitters ([`fast_live_history_draws_what_the_forms_before_draw_across_moving_emitters_bursts_and_long_sessions`]): a
	/// part's and an attachment's on a rig that walks round and turns (and holds still a while), a still one's, a burst-only
	/// one's; bursts, Rate switched off and on, Clears, lifetimes short enough that births die all along, and a camera that
	/// cuts away from them and back.
	struct Session {
		random: Random,
		frame: u32,
		away: bool,
		smoke_out: bool,
	}

	impl Session {
		fn world() -> InstanceBuilder {
			let emitter = |name: &str, rate: f32, life: (f32, f32)| {
				InstanceBuilder::new("ParticleEmitter").with_name(name).with_property("Rate", rate).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(life.0, life.1)).with_property("Speed", rbx_dom_weak::types::NumberRange::new(2.0, 4.0))
			};
			let body = InstanceBuilder::new("Part")
				.with_name("Body")
				.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
				.with_property("CFrame", CFrame::new(Vector3::new(0.0, 3.0, 4.0), Matrix3::identity()))
				.with_child(InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", CFrame::new(Vector3::new(0.5, 1.0, 0.0), Matrix3::identity())).with_child(emitter("Wisp", 30.0, (0.4, 0.8))))
				.with_child(emitter("Sparks", 25.0, (0.5, 1.0)));
			let post = InstanceBuilder::new("Part").with_name("Post").with_property("CFrame", CFrame::new(Vector3::new(5.0, 2.0, 0.0), Matrix3::identity())).with_child(emitter("Smoke", 12.0, (1.0, 2.0)));
			let ground = InstanceBuilder::new("Part").with_name("Ground").with_property("CFrame", CFrame::new(Vector3::new(-5.0, 1.0, 0.0), Matrix3::identity())).with_child(emitter("Dust", 0.0, (0.3, 0.6)));
			InstanceBuilder::new("Folder").with_name("World").with_child(InstanceBuilder::new("Model").with_name("Rig").with_child(body)).with_child(post).with_child(ground)
		}

		fn take(&mut self) -> Take {
			let mut actions = Vec::new();
			let mut motion = Vec::new();
			let roots = if self.frame == 0 { vec![(Self::world(), String::new())] } else { Vec::new() };
			let frame = self.frame;
			self.frame += 1;
			let t = at(frame);
			// the camera looks at the emitters, or cuts away from them for a while
			if self.random.chance(3) {
				self.away = !self.away;
			}
			let x = if self.away { 400.0 } else { (frame as f64 * 0.02).sin() * 2.0 };
			let camera = serde_json::json!([{"at": t, "cframe": [x, 6.0, 16.0, 1.0, 0.0, 0.0, 0.0, 0.94, 0.33, 0.0, -0.33, 0.94], "fov": 70.0}]);
			// the rig walks round, turning, or holds still (no key) for a while
			if frame == 0 || self.random.chance(80) {
				let angle = frame as f64 * 0.05;
				let (sin, cos) = angle.sin_cos();
				motion.push(serde_json::json!({"keys": [{"at": t, "cframe": [4.0 * sin, 3.0, 4.0 * cos, cos, 0.0, sin, 0.0, 1.0, 0.0, -sin, 0.0, cos]}], "target": "World.Rig.Body"}));
			}
			if self.random.chance(6) {
				actions.push(serde_json::json!({"at": t, "emit": 1 + self.random.next() % 6, "target": "World.Rig.Body.Sparks"}));
			}
			if self.random.chance(8) {
				actions.push(serde_json::json!({"at": t, "emit": 1 + self.random.next() % 6, "target": "World.Ground.Dust"}));
			}
			if self.random.chance(4) {
				actions.push(serde_json::json!({"at": t, "enabled": self.random.chance(50), "target": "World.Rig.Body.Sparks"}));
			}
			if self.random.chance(4) {
				actions.push(serde_json::json!({"at": t, "enabled": self.random.chance(60), "target": "World.Rig.Body.Tip.Wisp"}));
			}
			if self.random.chance(2) {
				actions.push(serde_json::json!({"at": t, "clear": true, "target": "World.Post.Smoke"}));
			}
			// Smoke leaves the world and comes back: it goes on from the scans it left
			if self.random.chance(3) {
				self.smoke_out = !self.smoke_out;
				actions.push(serde_json::json!({"at": t, "parent": if self.smoke_out { "" } else { "World.Post" }, "target": "World.Post.Smoke"}));
			}
			if self.random.chance(2) {
				actions.push(serde_json::json!({"at": t, "clear": true, "target": "World.Rig.Body.Sparks"}));
			}
			let playback = serde_json::json!({"actions": actions, "motion": motion, "frames": [t]});
			(roots, Vec::new(), playback, camera)
		}
	}

	#[test]
	fn fast_live_history_draws_what_the_forms_before_draw_across_moving_emitters_bursts_and_long_sessions() {
		for seed in [3u64, 11] {
			// a live scene with the fast forms against one with the forms before (`R_OBJECT_LIVE_HISTORY_FAST=0`, what a live scene
			// drew before them), each frame: the whole scene (`compared`) and its history bit for bit
			let mut fast = Live::new().with_mode(super::Mode::Kept).with_history_fast(true);
			let mut before = Live::new().with_mode(super::Mode::Kept).with_history_fast(false);
			let mut session = Session { random: Random(seed), frame: 0, away: false, smoke_out: false };
			while session.frame < 500 {
				push_take(&mut [&mut fast, &mut before], session.take());
				assert_same_scene(fast.frame().unwrap(), before.frame().unwrap(), format_args!("seed {seed}: frame {}", session.frame));
			}
			// (the still emitters went on from the frame before, not worked out again but for the clears, switches and
			// bursts; the two on the moving rig are worked out again each frame, as the forms before work out every one)
			assert!(fast.emitters_kept * 10 >= fast.emitters_drawn * 3, "seed {seed}: {} of {} emitters went on", fast.emitters_kept, fast.emitters_drawn);
			assert_eq!(before.emitters_kept, 0, "seed {seed}");
		}
	}

	/// A live scene that forgets its history behind a window draws every frame as one that keeps it all (the whole scene and
	/// its history bit for bit: moving emitters, bursts, switches, clears, an emitter leaving the world and coming back, a
	/// part's Transparency set every frame and its Color now and then), and holds at most a third of the other's keys and
	/// states and half its actions, which grow with the frames.
	#[test]
	fn a_live_scene_forgetting_behind_a_window_draws_every_frame_as_before() {
		for seed in [5u64, 17] {
			let mut forgetting = Live::new().with_mode(super::Mode::Kept).with_history_fast(true);
			let mut keeping = Live::new().with_mode(super::Mode::Kept).with_history_fast(true);
			let mut session = Session { random: Random(seed), frame: 0, away: false, smoke_out: false };
			let mut forgot = super::Forgot::default();
			while session.frame < 1200 {
				let frame = session.frame;
				let (roots, refs, mut playback, camera) = session.take();
				let t = at(frame);
				let actions = playback["actions"].as_array_mut().unwrap();
				actions.push(serde_json::json!({"at": t, "set": {"Transparency": (frame % 7) as f64 * 0.1}, "target": "World.Post"}));
				if frame.is_multiple_of(10) {
					actions.push(serde_json::json!({"at": t, "set": {"Color": [(frame % 3) as f64 * 0.3, 0.5, 0.2]}, "target": "World.Ground"}));
				}
				push_take(&mut [&mut forgetting, &mut keeping], (roots, refs, playback, camera));
				let time = forgetting.time();
				// (cut at the latest frame: every list keeps only what the frame reads, a track back to its emitters' oldest
				// live birth)
				let gone = forgetting.forget_before(time);
				forgot = super::Forgot { keys: forgot.keys + gone.keys, track_keys: forgot.track_keys + gone.track_keys, states: forgot.states + gone.states, actions: forgot.actions + gone.actions };
				assert_same_scene(forgetting.frame().unwrap(), keeping.frame().unwrap(), format_args!("seed {seed}: frame {frame}"));
			}
			assert!(forgot.keys > 0 && forgot.track_keys > 0 && forgot.states > 0 && forgot.actions > 0, "seed {seed}: {forgot:?}");
			let keys = |live: &Live| live.playback.motion.iter().map(|motion| motion.keys.len()).sum::<usize>();
			let held = |live: &Live| live.kept.as_ref().unwrap().0.held();
			// (what the live births read back to, half again: the rig's emitters' particles live up to 2 s, longer while the
			// camera looks away)
			assert!(keys(&forgetting) * 3 <= keys(&keeping), "seed {seed}: {} of {} motion keys held", keys(&forgetting), keys(&keeping));
			assert!(held(&forgetting)[0] * 3 <= held(&keeping)[0], "seed {seed}: {:?} / {:?}", held(&forgetting), held(&keeping));
			assert!(held(&forgetting)[1] * 3 <= held(&keeping)[1], "seed {seed}: {:?} / {:?}", held(&forgetting), held(&keeping));
			// (actions: forgotten once a sweep)
			let actions = forgetting.playback.actions.len();
			assert!(actions * 2 <= keeping.playback.actions.len(), "seed {seed}: {actions} actions held");
			assert!(keys(&keeping) >= 800 && keeping.playback.actions.len() >= 1200, "seed {seed}: the other keeps every key and action");
		}
	}

	/// A scene's [`super::compared`] text with each referent put as the order it first comes in: two live scenes load a
	/// recording each, with referents of their own.
	fn without_referents(text: &str) -> String {
		use std::fmt::Write;
		const REF: &str = "Ref(Some(";
		let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
		let mut out = String::with_capacity(text.len());
		let mut rest = text;
		while let Some(at) = rest.find(REF) {
			let start = at + REF.len();
			let len = rest[start..].find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len() - start);
			let count = seen.len();
			let index = *seen.entry(&rest[start..start + len]).or_insert(count);
			out.push_str(&rest[..start]);
			let _ = write!(out, "#{index}");
			rest = &rest[start + len..];
		}
		out.push_str(rest);
		out
	}

	/// Panics, `label` said, where two scenes ([`super::compared`], [`without_referents`]) first differ.
	fn assert_same_scene(a: &Scene, b: &Scene, label: std::fmt::Arguments<'_>) {
		let (a, b) = (without_referents(&super::compared(a)), without_referents(&super::compared(b)));
		if a != b {
			let at = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
			let near = |text: &str| String::from_utf8_lossy(&text.as_bytes()[at.saturating_sub(200)..(at + 200).min(text.len())]).into_owned();
			panic!("{label}: the scenes differ at byte {at}: {} / {}", near(&a), near(&b));
		}
	}

	/// An explicit BodyColors value matching its class default still wins over a conflicting
	/// BrickColor. The binary writer omits the palette property, but a typed take can hold both. A recorder whose parts hold what the
	/// BodyColors wrote gives the format's number: the limb draws in its own colour, whichever way the take comes.
	#[test]
	fn clothing_body_color_precedence_survives_live_default_stripping() {
		use crate::scene::typed_delta::{TypedDeltaFrame, TypedDeltaInstance};
		use rbx_dom_weak::types::{BrickColor, Content, Enum, Variant};
		use rbx_dom_weak::{Ustr, ustr};

		let precise = crate::scene::props::default(ustr("BodyColors"), ustr("TorsoColor3")).unwrap();
		let Variant::Color3(rgb) = precise else { panic!("expected TorsoColor3") };
		// (whole 255ths, which the file and the default hold a last digit apart)
		let expected = (glam::Vec3::new(rgb.r, rgb.g, rgb.b) * 255.0).round() / 255.0;
		let blue = BrickColor::ReallyBlue.to_color3uint8();
		let own = glam::Vec3::new(f32::from(blue.r), f32::from(blue.g), f32::from(blue.b)) / 255.0;
		assert!(expected != glam::Vec3::X && expected != own);

		for (rig, class, torso, version) in [(0, "Part", "Torso", None), (1, "MeshPart", "UpperTorso", None), (0, "Part", "Torso", Some(2)), (1, "MeshPart", "UpperTorso", Some(2))] {
			let playback = serde_json::to_vec(&serde_json::json!({ "playbackVersion": version, "frames": [0] })).unwrap();
			let mut instances = Vec::new();
			let mut root = InstanceBuilder::new("Model").with_name("Rig");
			let mut add = |class: &str, name: &str, properties: Vec<(Ustr, Variant)>| {
				let record_id = instances.len() as u32;
				if record_id != 0 {
					root.add_child(InstanceBuilder::new(class).with_name(name).with_properties(properties.clone()));
				}
				instances.push(TypedDeltaInstance {
					record_id,
					parent_record: (record_id != 0).then_some(0),
					parent_folder: None,
					create_folder: None,
					class_name: class.into(),
					name: name.into(),
					path: if record_id == 0 { name.into() } else { format!("Rig.{name}") },
					properties,
					inline_refs: Vec::new(),
				});
			};
			add("Model", "Rig", vec![]);
			add("Humanoid", "Humanoid", vec![(ustr("RigType"), Enum::from_u32(rig).into())]);
			add(class, torso, vec![(ustr("BrickColor"), BrickColor::ReallyBlue.into())]);
			add("Pants", "Pants", vec![(ustr("PantsTemplateContent"), Content::from_uri("rbxassetid://2").into())]);
			add("BodyColors", "BodyColors", vec![(ustr("TorsoColor3"), precise.clone()), (ustr("TorsoColor"), BrickColor::ReallyRed.into())]);

			let bytes = model(vec![root]);
			let offline = crate::scene::extract::extract(&load::read_bytes(&bytes).unwrap());
			let mut binary = Live::new();
			binary.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], playback: &playback, ..Default::default() }).unwrap();
			let mut typed = Live::new();
			typed.push_typed(TypedDeltaFrame { instances, frames: vec![0.0], playback_version: version, ..Default::default() }).unwrap();
			let live = if version.is_some() { own } else { expected };
			for (source, scene, expected) in [("offline", offline, expected), ("binary", binary.scene().unwrap(), live), ("typed", typed.scene().unwrap(), live)] {
				let part = scene.parts.iter().find(|part| part.path.ends_with(torso)).expect(torso);
				assert_eq!(part.color, expected, "{source} {torso}");
				let composite = part.composite.as_ref().unwrap();
				assert_eq!(composite.pants.as_ref().unwrap().image, "rbxassetid://2");
				assert_eq!(composite.colors[0], expected.to_array(), "{source} {torso}");
			}
		}
	}

	/// The recorder's format is the whole recording's, whichever take gives it: the first, or one after frames were drawn, whose limbs then
	/// draw in their own colours too; the takes after it needn't, and one that can't be read gives none. However the frames are resolved,
	/// and in a new recording not before it gives its own
	#[test]
	fn the_recorders_format_holds_from_the_take_that_gives_it() {
		use super::Mode;
		use crate::scene::typed_delta::TypedDeltaFrame;
		let rig = InstanceBuilder::new("Model").with_name("Rig").with_children([
			InstanceBuilder::new("Humanoid"),
			InstanceBuilder::new("Part").with_name("Head").with_property("Color", rbx_dom_weak::types::Color3uint8::new(0, 0, 255)),
			InstanceBuilder::new("BodyColors").with_property("HeadColor3", rbx_dom_weak::types::Color3::new(1.0, 0.0, 0.0)),
		]);
		let bytes = model(vec![rig]);
		for mode in [Mode::Kept, Mode::Anew, Mode::Check] {
			for single_doc in [false, true] {
				for typed in [false, true] {
					for given in [0, 2] {
						let mut live = Live::new().with_mode(mode).with_single_doc(single_doc).without_screen();
						assert!(live.push(LiveFrame { scene: Some(b"no scene"), parents: &[String::new()], playback: br#"{"playbackVersion": 99}"#, ..Default::default() }).is_err());
						assert!(live.push(LiveFrame { camera: b"no camera", playback: br#"{"playbackVersion": 99}"#, ..Default::default() }).is_err());
						assert!(live.push_typed(TypedDeltaFrame { terrain: Some(vec![255]), playback_version: Some(99), ..Default::default() }).is_err());
						for frame in 0..4u32 {
							let (version, time) = ((frame == given).then_some(2), frame as f32 / 60.0);
							let json = |version: Option<u32>| serde_json::to_vec(&serde_json::json!({ "playbackVersion": version, "frames": [time] })).unwrap();
							let scene = (frame == 0).then_some(&bytes[..]);
							if typed {
								if scene.is_some() {
									live.push(LiveFrame { scene, parents: &[String::new()], ..Default::default() }).unwrap();
								}
								live.push_typed(TypedDeltaFrame { frames: vec![f64::from(time)], playback_version: version, ..Default::default() }).unwrap();
							} else {
								live.push(LiveFrame { scene, parents: &[String::new()], playback: &json(version), ..Default::default() }).unwrap();
							}
							let color = live.frame().unwrap().parts[0].color;
							assert_eq!(color, if frame < given { glam::Vec3::X } else { glam::Vec3::Z }, "{mode:?}, single: {single_doc}, typed: {typed}, given at {given}, frame {frame}");
						}
						assert_eq!(live.differed, 0);
						assert!(live.scene().unwrap().warnings.is_empty());
					}
				}
			}
		}
	}

	/// A Humanoid's Health of 100 is the class's default, but at a MaxHealth of 200 its name tag shows half a bar. (A live scene keeps
	/// its Humanoids' Health where it keeps a StarterGui: see `chrome::keeps_live_health`.)
	#[test]
	fn a_health_of_100_survives_live_default_stripping() {
		use crate::scene::guis::GuiKind;
		use crate::scene::typed_delta::{TypedDeltaFrame, TypedDeltaInstance};
		use rbx_dom_weak::types::Variant;
		use rbx_dom_weak::{Ustr, ustr};

		type Properties = Vec<(Ustr, Variant)>;
		let health = |scene: &Scene| scene.guis.iter().find_map(|gui| if let GuiKind::NameTag(tag) = &gui.kind { Some(tag.health) } else { None });
		for (max, share) in [(200.0f32, Some(0.5)), (100.0, None)] {
			let rig: [(&str, &str, Properties); 3] = [
				("Model", "Rig", Vec::new()),
				("Part", "Head", vec![(ustr("Size"), Vector3::new(2.0, 1.0, 1.0).into()), (ustr("CFrame"), CFrame::new(Vector3::new(0.0, 4.5, 0.0), Matrix3::identity()).into())]),
				("Humanoid", "Humanoid", vec![(ustr("MaxHealth"), max.into()), (ustr("Health_XML"), 100.0f32.into())]),
			];
			let mut root = InstanceBuilder::new("Model").with_name("Rig");
			let mut instances = Vec::new();
			for (record_id, (class, name, properties)) in (0u32..).zip(rig) {
				if record_id != 0 {
					root.add_child(InstanceBuilder::new(class).with_name(name).with_properties(properties.clone()));
				}
				instances.push(TypedDeltaInstance {
					record_id,
					parent_record: (record_id != 0).then_some(0),
					parent_folder: None,
					create_folder: None,
					class_name: class.into(),
					name: name.into(),
					path: if record_id == 0 { name.into() } else { format!("Rig.{name}") },
					properties,
					inline_refs: Vec::new(),
				});
			}
			let starter_gui = || InstanceBuilder::new("StarterGui").with_name("~StarterGui");
			let bytes = model(vec![root, starter_gui()]);
			let offline = crate::scene::extract::extract(&load::read_bytes(&bytes).unwrap());
			let mut binary = Live::new();
			binary.push(LiveFrame { scene: Some(&bytes), parents: &[String::new(), String::new()], playback: br#"{"frames":[0]}"#, ..Default::default() }).unwrap();
			let mut typed = Live::new();
			typed.push_typed(TypedDeltaFrame { instances, file_roots: vec![starter_gui()], frames: vec![0.0], ..Default::default() }).unwrap();
			for (source, scene) in [("offline", offline), ("binary", binary.scene().unwrap()), ("typed", typed.scene().unwrap())] {
				assert_eq!(health(&scene), Some(share), "{source}, 100 of {max}");
			}
		}
	}

	/// Differential proof: identical multi-frame streams fed through `Live::push` (.rbxm + JSON)
	/// and `Live::push_typed` (`TypedDeltaFrame`) must yield identical scenes, histories, and cameras
	/// on every single frame (including multi-root folders, ContentId folding, inline/cross-take refs,
	/// `Set`/`SetRef`/`Enabled`/`TimeScale`/`Emit`/`Clear`/`Parent`/`Stage`, `Lighting`, `PlayerGui`
	/// filtering, and moving/reparented attachments).
	#[test]
	fn typed_delta_matches_rbxm_live_scene_every_frame() {
		use crate::scene::typed_delta::{
			TypedDeltaAction, TypedDeltaCameraKey, TypedDeltaFolder, TypedDeltaFrame, TypedDeltaInstance, TypedDeltaMotion, TypedDeltaMotionKey, TypedDeltaRef, TypedDeltaTarget, TypedDeltaValue,
		};
		use rbx_dom_weak::types::{ContentId, Variant};
		use rbx_dom_weak::ustr;

		for screen in [false, true] {
			let mut rbxm_live = if screen { Live::new() } else { Live::new().without_screen() };
			let mut typed_live = if screen { Live::new() } else { Live::new().without_screen() };
			rbxm_live.set_aspect(16.0 / 9.0);
			typed_live.set_aspect(16.0 / 9.0);

			for frame in 0u32..16 {
				let t = at(frame);
				let cam_cf = [frame as f64 * 0.25, 6.0, 14.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
				let mut typed = TypedDeltaFrame {
					frame,
					time: t,
					frames: vec![t],
					camera: vec![TypedDeltaCameraKey { at: t, cframe: cam_cf, fov: 70.0 }],
					..Default::default()
				};
				let mut rbxm_roots: Vec<(InstanceBuilder, String)> = Vec::new();
				let mut rbxm_refs: Vec<(String, String, String)> = Vec::new();
				let mut rbxm_actions: Vec<serde_json::Value> = Vec::new();
				let mut rbxm_motion: Vec<serde_json::Value> = Vec::new();

				if frame == 0 {
					let part_cf = CFrame::new(Vector3::new(0.0, 3.0, 0.0), Matrix3::identity());
					let part2_cf = CFrame::new(Vector3::new(5.0, 3.0, 0.0), Matrix3::identity());
					let att_cf = CFrame::new(Vector3::new(0.0, 1.0, 0.0), Matrix3::identity());

					// World (0) -> Body (1) -> Tip (2, Attachment), Sparks (3, ParticleEmitter with legacy ContentId Texture);
					// World (0) -> TargetPart (4); ~Lighting -> SkyA (5) + BloomA (6) (two instances in one new folder);
					// PlayerGui -> Hud (7) (filtered when !screen).
					let leaf_color = rbx_dom_weak::types::Color3::new(0.23333, 0.40555, 0.21444);
					let body = InstanceBuilder::new("Part")
						.with_name("Body")
						.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
						.with_property("Color", leaf_color)
						.with_property("CFrame", part_cf)
						.with_child(InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", att_cf))
						.with_child(
							InstanceBuilder::new("ParticleEmitter")
								.with_name("Sparks")
								.with_property("Enabled", false)
								.with_property("Rate", 20.0f32)
								.with_property("Texture", Variant::ContentId(ContentId::from("rbxasset://textures/particles/sparkles_main.dds"))),
						);
					let target_part = InstanceBuilder::new("Part")
						.with_name("TargetPart")
						.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
						.with_property("CFrame", part2_cf);
					let world = InstanceBuilder::new("Folder").with_name("World").with_child(body).with_child(target_part);
					let lighting_folder = InstanceBuilder::new("Folder")
						.with_name("~Lighting")
						.with_child(InstanceBuilder::new("BloomEffect").with_name("BloomA").with_property("Enabled", true))
						.with_child(InstanceBuilder::new("BlurEffect").with_name("BlurA").with_property("Enabled", false));
					let player_gui = InstanceBuilder::new("PlayerGui").with_name("PlayerGui").with_child(InstanceBuilder::new("ScreenGui").with_name("Hud"));
					let starter_gui = InstanceBuilder::new("StarterGui").with_name("~StarterGui").with_property("TopbarEnabled", true);
					rbxm_roots.push((world, String::new()));
					rbxm_roots.push((lighting_folder, String::new()));
					rbxm_roots.push((player_gui, String::new()));
					rbxm_roots.push((starter_gui, String::new()));

					typed.instances = vec![
						TypedDeltaInstance {
							record_id: 0,
							parent_record: None,
							parent_folder: None,
							create_folder: None,
							class_name: "Folder".into(),
							name: "World".into(),
							path: "World".into(),
							properties: Vec::new(),
							inline_refs: Vec::new(),
						},
						TypedDeltaInstance {
							record_id: 1,
							parent_record: Some(0),
							parent_folder: None,
							create_folder: None,
							class_name: "Part".into(),
							name: "Body".into(),
							path: "World.Body".into(),
							properties: vec![(ustr("Size"), Vector3::new(2.0, 2.0, 2.0).into()), (ustr("Color"), leaf_color.into()), (ustr("CFrame"), part_cf.into())],
							inline_refs: Vec::new(),
						},
						TypedDeltaInstance {
							record_id: 2,
							parent_record: Some(1),
							parent_folder: None,
							create_folder: None,
							class_name: "Attachment".into(),
							name: "Tip".into(),
							path: "World.Body.Tip".into(),
							properties: vec![(ustr("CFrame"), att_cf.into())],
							inline_refs: Vec::new(),
						},
						TypedDeltaInstance {
							record_id: 3,
							parent_record: Some(1),
							parent_folder: None,
							create_folder: None,
							class_name: "ParticleEmitter".into(),
							name: "Sparks".into(),
							path: "World.Body.Sparks".into(),
							properties: vec![
								(ustr("Enabled"), false.into()),
								(ustr("Rate"), 20.0f32.into()),
								(ustr("Texture"), Variant::ContentId(ContentId::from("rbxasset://textures/particles/sparkles_main.dds"))),
							],
							inline_refs: Vec::new(),
						},
						TypedDeltaInstance {
							record_id: 4,
							parent_record: Some(0),
							parent_folder: None,
							create_folder: None,
							class_name: "Part".into(),
							name: "TargetPart".into(),
							path: "World.TargetPart".into(),
							properties: vec![(ustr("Size"), Vector3::new(2.0, 2.0, 2.0).into()), (ustr("CFrame"), part2_cf.into())],
							inline_refs: Vec::new(),
						},
						TypedDeltaInstance {
							record_id: 5,
							parent_record: None,
							parent_folder: Some("~Lighting"),
							create_folder: Some(TypedDeltaFolder { class_name: "Folder", name: "~Lighting" }),
							class_name: "BloomEffect".into(),
							name: "BloomA".into(),
							path: "~Lighting.BloomA".into(),
							properties: vec![(ustr("Enabled"), true.into())],
							inline_refs: Vec::new(),
						},
						TypedDeltaInstance {
							record_id: 6,
							parent_record: None,
							parent_folder: Some("~Lighting"),
							create_folder: None,
							class_name: "BlurEffect".into(),
							name: "BlurA".into(),
							path: "~Lighting.BlurA".into(),
							properties: vec![(ustr("Enabled"), false.into())],
							inline_refs: Vec::new(),
						},
						TypedDeltaInstance {
							record_id: 7,
							parent_record: None,
							parent_folder: Some("PlayerGui"),
							create_folder: Some(TypedDeltaFolder { class_name: "PlayerGui", name: "PlayerGui" }),
							class_name: "ScreenGui".into(),
							name: "Hud".into(),
							path: "PlayerGui.Hud".into(),
							properties: Vec::new(),
							inline_refs: Vec::new(),
						},
					];
					typed.file_roots = vec![InstanceBuilder::new("StarterGui").with_name("~StarterGui").with_property("TopbarEnabled", true)];
				}

				// Frame 1+: move Body and its Attachment Tip; verify the local pose updates when either Body or Tip moves.
				if (1..=10).contains(&frame) {
					let x = frame as f64 * 0.4;
					let body_cf = [x, 3.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
					let start = typed.motion_keys.len() as u32;
					typed.motion_keys.push(TypedDeltaMotionKey { at: t, cframe: body_cf });
					typed.motion.push(TypedDeltaMotion { record_id: 1, physics_from: None, keys_start: start, keys_len: 1 });
					rbxm_motion.push(serde_json::json!({"keys": [{"at": t, "cframe": body_cf}], "target": "World.Body"}));
				}
				if frame == 1 || frame == 4 || frame == 9 {
					let tip_cf = [frame as f64 * 0.5, 4.5, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
					let start = typed.motion_keys.len() as u32;
					typed.motion_keys.push(TypedDeltaMotionKey { at: t, cframe: tip_cf });
					typed.motion.push(TypedDeltaMotion { record_id: 2, physics_from: None, keys_start: start, keys_len: 1 });
					rbxm_motion.push(serde_json::json!({"keys": [{"at": t, "cframe": tip_cf}], "target": "World.Body.Tip"}));
				}
				// Frame 2: enable emitter, burst, PlayerGui action (filtered when !screen), and Lighting change.
				if frame == 2 {
					typed.actions.push(TypedDeltaAction::Enabled { at: t, record_id: 3, class: ustr("ParticleEmitter"), enabled: true });
					typed.actions.push(TypedDeltaAction::Emit { at: t, record_id: 3, class: ustr("ParticleEmitter"), emit: 3, cframe: None, part_size: None });
					typed.actions.push(TypedDeltaAction::Set { at: t, target: TypedDeltaTarget::Record(7), property: ustr("Enabled"), value: TypedDeltaValue::Bool(false) });
					typed.actions.push(TypedDeltaAction::Set { at: t, target: TypedDeltaTarget::Lighting, property: ustr("Brightness"), value: TypedDeltaValue::Float(2.5) });
					rbxm_actions.push(serde_json::json!({"at": t, "class": "ParticleEmitter", "enabled": true, "target": "World.Body.Sparks"}));
					rbxm_actions.push(serde_json::json!({"at": t, "class": "ParticleEmitter", "emit": 3, "target": "World.Body.Sparks"}));
					rbxm_actions.push(serde_json::json!({"at": t, "set": {"Enabled": false}, "target": "PlayerGui.Hud"}));
					rbxm_actions.push(serde_json::json!({"at": t, "set": {"Brightness": 2.5}, "target": "Lighting"}));
				}
				// Frame 5: graft a Beam with a cross-take ref and a SetRef, plus TimeScale.
				if frame == 5 {
					rbxm_roots.push((InstanceBuilder::new("Beam").with_name("Ray").with_property("Width0", 0.5f32).with_property("Width1", 0.5f32), "World.Body".into()));
					rbxm_refs.push(("World.Body.Ray".into(), "Attachment0".into(), "World.Body.Tip".into()));
					rbxm_actions.push(serde_json::json!({"at": t, "set": {"Attachment1": "World.TargetPart"}, "target": "World.Body.Ray"}));
					rbxm_actions.push(serde_json::json!({"at": t, "class": "ParticleEmitter", "timeScale": 0.5, "target": "World.Body.Sparks"}));

					typed.instances.push(TypedDeltaInstance {
						record_id: 8,
						parent_record: Some(1),
						parent_folder: None,
						create_folder: None,
						class_name: "Beam".into(),
						name: "Ray".into(),
						path: "World.Body.Ray".into(),
						properties: vec![(ustr("Width0"), 0.5f32.into()), (ustr("Width1"), 0.5f32.into())],
						inline_refs: Vec::new(),
					});
					typed.refs.push(TypedDeltaRef { source_record: 8, property: ustr("Attachment0"), target_record: 2 });
					typed.actions.push(TypedDeltaAction::SetRef { at: t, record_id: 8, property: ustr("Attachment1"), target_record: Some(4) });
					typed.actions.push(TypedDeltaAction::TimeScale { at: t, record_id: 3, class: ustr("ParticleEmitter"), time_scale: 0.5 });
				}
				// Frame 7: reparent moving Attachment Tip onto TargetPart, then move TargetPart on frame 8+!
				if frame == 7 {
					typed.actions.push(TypedDeltaAction::Parent { at: t, record_id: 2, parent_record: Some(4), parent_path: "World.TargetPart".into() });
					typed.actions.push(TypedDeltaAction::Clear { at: t, record_id: 3, class: ustr("ParticleEmitter") });
					typed.actions.push(TypedDeltaAction::Set { at: t, target: TypedDeltaTarget::Clouds, property: ustr("Cover"), value: TypedDeltaValue::Float(0.4) });
					rbxm_actions.push(serde_json::json!({"at": t, "parent": "World.TargetPart", "target": "World.Body.Tip"}));
					rbxm_actions.push(serde_json::json!({"at": t, "class": "ParticleEmitter", "clear": true, "target": "World.Body.Sparks"}));
					rbxm_actions.push(serde_json::json!({"at": t, "set": {"Cover": 0.4}, "target": "Workspace.Terrain.Clouds"}));
				}
				if (8..=12).contains(&frame) {
					let tcf = [5.0, 3.0 + (frame - 7) as f64 * 0.3, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
					let start = typed.motion_keys.len() as u32;
					typed.motion_keys.push(TypedDeltaMotionKey { at: t, cframe: tcf });
					typed.motion.push(TypedDeltaMotion { record_id: 4, physics_from: None, keys_start: start, keys_len: 1 });
					rbxm_motion.push(serde_json::json!({"keys": [{"at": t, "cframe": tcf}], "target": "World.TargetPart"}));
				}

				// After the motion keys stop, a discrete write must leave the preceding burst in place.
				if frame == 13 {
					typed.actions.push(TypedDeltaAction::Emit { at: t, record_id: 3, class: ustr("ParticleEmitter"), emit: 1, cframe: None, part_size: None });
					rbxm_actions.push(serde_json::json!({"at": t, "class": "ParticleEmitter", "emit": 1, "target": "World.Body.Sparks"}));
				}
				if frame == 14 {
					let value = serde_json::json!([30.0, 3.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
					rbxm_actions.push(serde_json::json!({"at": t, "set": {"CFrame": value}, "target": "World.Body"}));
					typed.actions.push(TypedDeltaAction::Set { at: t, target: TypedDeltaTarget::Record(1), property: ustr("CFrame"), value: TypedDeltaValue::Json(value) });
				}

				let parents: Vec<String> = rbxm_roots.iter().map(|(_, parent)| parent.clone()).collect();
				let scene_bytes = (!rbxm_roots.is_empty()).then(|| model(rbxm_roots.into_iter().map(|(root, _)| root).collect()));
				let playback_bytes = serde_json::to_vec(&serde_json::json!({"actions": rbxm_actions, "motion": rbxm_motion, "frames": [t]})).unwrap();
				let camera_bytes = serde_json::to_vec(&serde_json::json!([{"at": t, "cframe": cam_cf, "fov": 70.0}])).unwrap();

				rbxm_live
					.push(LiveFrame { scene: scene_bytes.as_deref(), parents: &parents, refs: &rbxm_refs, playback: &playback_bytes, camera: &camera_bytes })
					.unwrap();
				typed_live.push_typed(typed).unwrap();

				let a_cam = rbxm_live.camera();
				let b_cam = typed_live.camera();
				assert_eq!(format!("{a_cam:?}"), format!("{b_cam:?}"), "screen={screen} frame={frame}: camera mismatch");

				let a_scene = rbxm_live.frame().unwrap();
				let b_scene = typed_live.frame().unwrap();
				if frame == 14 {
					let sparks = &a_scene.particles[0];
					assert_eq!(sparks.cframe.translation.x, 30.0);
					let births = sparks.births.as_ref().unwrap();
					let burst = births.iter().find(|birth| birth.stream >= 1 << 40).unwrap();
					assert_eq!(burst.cframe.translation.x, 4.0);
				}
				assert_same_scene(a_scene, b_scene, format_args!("screen={screen} frame={frame}, rbxm / typed"));
			}
		}
	}

	/// A track whose last key lands on frame `k` leaves `between(..., 1.0)` for its raw last key on frame `k + 1`
	/// even when it receives no new keys: tracked attachments (including those under moving parents) must
	/// settle identically to a fresh `Resolved::apply_state`, and `fast=true` must match `fast=false` bit-for-bit
	/// across both `BasePart` and `Attachment` movers.
	#[test]
	fn live_settles_part_and_attachment_tracks_when_keys_stop() {
		let mut fast = Live::new().with_mode(super::Mode::Kept).with_history_fast(true);
		let mut before = Live::new().with_mode(super::Mode::Kept).with_history_fast(false);
		let mut att_check = Live::new().with_mode(super::Mode::Check).with_history_fast(true);
		// Rounded 5-decimal rotation where `between(..., 1.0)` re-normalizes by ~1e-6 vs the raw key.
		let rot_a = [-0.38766f32, 0.0, 0.9218, 0.0, 1.0, 0.0, -0.9218, 0.0, -0.38766];
		let rot_b = [-0.29059f32, 0.15142, -0.94479, 0.46211, 0.88682, 0.0, 0.83786, -0.4366, -0.32767];
		let cf = |x: f32, y: f32, z: f32, r: [f32; 9]| [x, y, z, r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7], r[8]];
		let id_cf = CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity());

		let cam = serde_json::to_vec(&serde_json::json!([{"at": 0.0, "cframe": [0.0, 5.0, 20.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "fov": 70.0}])).unwrap();
		let scene0 = model(vec![
			InstanceBuilder::new("Folder").with_name("World").with_children([
				InstanceBuilder::new("Part")
					.with_name("Eyes")
					.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
					.with_property("CFrame", id_cf),
				InstanceBuilder::new("Part")
					.with_name("Core")
					.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
					.with_property("CFrame", id_cf)
					.with_children([
						InstanceBuilder::new("Attachment")
							.with_name("Arc")
							.with_property("CFrame", id_cf)
							.with_children([
								InstanceBuilder::new("ParticleEmitter")
									.with_name("Spark")
									.with_property("Rate", 20.0f32)
									.with_property("Enabled", true)
									.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.5, 0.8))
									.with_property("Speed", rbx_dom_weak::types::NumberRange::new(2.0, 4.0)),
							]),
					]),
			]),
		]);
		let pb0 = serde_json::to_vec(&serde_json::json!({
			"frames": [0.0],
			"motion": [
				{"target": "World.Eyes", "keys": [{"at": 0.0, "cframe": cf(1.0, 2.0, 3.0, rot_a)}]},
				{"target": "World.Core", "keys": [{"at": 0.0, "cframe": cf(0.0, 0.0, 0.0, rot_a)}]},
				{"target": "World.Core.Arc", "keys": [{"at": 0.0, "cframe": cf(0.0, 1.0, 0.0, rot_b)}]},
			]
		}))
		.unwrap();
		let att_pb0 = serde_json::to_vec(&serde_json::json!({
			"frames": [0.0],
			"motion": [
				{"target": "World.Core.Arc", "keys": [{"at": 0.0, "cframe": cf(0.0, 1.0, 0.0, rot_b)}]},
			]
		}))
		.unwrap();
		for live in [&mut fast, &mut before] {
			live.push(LiveFrame { scene: Some(&scene0), parents: &[String::new()], refs: &[], playback: &pb0, camera: &cam }).unwrap();
			let _ = live.frame().unwrap();
		}
		att_check.push(LiveFrame { scene: Some(&scene0), parents: &[String::new()], refs: &[], playback: &att_pb0, camera: &cam }).unwrap();
		let _ = att_check.frame().unwrap();

		for frame in 1..=8 {
			let t = frame as f32 * 0.1;
			let mut motion = Vec::new();
			let mut att_motion = Vec::new();
			if frame <= 2 {
				motion.push(serde_json::json!({"target": "World.Eyes", "keys": [{"at": t, "cframe": cf(1.0, 2.0 - frame as f32 * 5.0, 3.0, rot_a)}]}));
			}
			if frame <= 4 {
				motion.push(serde_json::json!({"target": "World.Core", "keys": [{"at": t, "cframe": cf(frame as f32 * 0.5, 0.0, 0.0, rot_a)}]}));
			}
			if frame <= 3 || frame == 6 {
				let entry = serde_json::json!({"target": "World.Core.Arc", "keys": [{"at": t, "cframe": cf(frame as f32 * 0.5, 1.0 + frame as f32 * 0.25, 0.0, rot_b)}]});
				motion.push(entry.clone());
				att_motion.push(entry);
			}
			let pb = serde_json::to_vec(&serde_json::json!({"frames": [t], "motion": motion})).unwrap();
			let att_pb = serde_json::to_vec(&serde_json::json!({"frames": [t], "motion": att_motion})).unwrap();
			let cam_k = serde_json::to_vec(&serde_json::json!([{"at": t, "cframe": [0.0, 5.0, 20.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "fov": 70.0}])).unwrap();
			fast.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &pb, camera: &cam_k }).unwrap();
			before.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &pb, camera: &cam_k }).unwrap();
			att_check.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &att_pb, camera: &cam_k }).unwrap();
			let a = fast.frame().unwrap();
			let b = before.frame().unwrap();
			assert_eq!(without_referents(&super::compared(a)), without_referents(&super::compared(b)), "frame {frame}: scene mismatch");
			let _ = att_check.frame().unwrap();
		}
		assert_eq!(att_check.documents_differed, 0, "attachment document drifted after track stopped receiving keys");
		assert_eq!(att_check.differed, 0, "attachment scene drifted after track stopped receiving keys");
	}

	#[test]
	fn a_live_beam_keeps_its_scroll_when_held_after_forgetting_speed_edits() {
		use glam::Vec3;
		use serde_json::json;

		let panels = |beam: &crate::scene::Beam| {
			let mut vertices = Vec::new();
			crate::render::beams::triangles(beam, Vec3::Z * 10.0, Vec3::Z, &mut vertices);
			assert!(!vertices.is_empty());
			vertices.into_iter().map(|vertex| (vertex.position, vertex.uvq)).collect::<Vec<_>>()
		};
		for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
			let mut live = ray_stream(Live::new().with_mode(super::Mode::Kept).with_single_doc(single).with_history_fast(fast));
			let mut whole = ray_stream(Live::new().with_mode(super::Mode::Anew));
			// First draw at 1/8. The next take revises the first step from three cycles/s to two.
			for (t, speed, phase) in [(0.25, 3.0, 0.375), (0.375, -0.5, 0.1875), (0.5, -0.5, 0.125), (0.625, 0.0, 0.125), (0.75, -2.0, 0.875)] {
				let set = if t == 0.625 {
					json!({"TextureSpeed": speed, "Width1": 3, "TextureLength": 2, "TextureMode": 1})
				} else if t == 0.75 {
					json!({"TextureSpeed": speed, "Width0": 2, "TextureLength": 3, "TextureMode": 0})
				} else {
					json!({"TextureSpeed": speed})
				};
				let mut actions = Vec::new();
				if t == 0.375 {
					actions.push(json!({"at": 0.25, "target": "World.Ray", "set": {"TextureSpeed": 2}}));
				}
				actions.push(json!({"at": t, "target": "World.Ray", "set": set}));
				let playback = serde_json::to_vec(&json!({"frames": [t], "actions": actions})).unwrap();
				let frame = LiveFrame { playback: &playback, camera: b"[]", ..Default::default() };
				live.push(frame).unwrap();
				whole.push(frame).unwrap();
				whole.scans = None;
				let fresh = &whole.frame().unwrap().beams[0];
				let beam = &live.frame().unwrap().beams[0];
				assert_eq!(beam.texture_speed, fresh.texture_speed);
				assert_eq!(beam.texture_offset, fresh.texture_offset, "time {t}, single {single}, fast {fast}");
				assert_eq!(beam.texture_offset, phase);
				assert_eq!(panels(beam), panels(fresh));
				if t == 0.5 {
					assert_eq!(live.forget_before_all(0.45).states, 1);
				}
			}
			// A missing endpoint starts the scroll again.
			for stream in [&mut live, &mut whole] {
				let hide = br#"{"frames":[0.875],"actions":[{"at":0.875,"target":"World.Ray","set":{"Attachment1":null}}]}"#;
				stream.push(LiveFrame { playback: hide, ..Default::default() }).unwrap();
				assert!(stream.frame().unwrap().beams.is_empty());
				let show = br#"{"frames":[1],"actions":[{"at":1,"target":"World.Ray","set":{"Attachment1":"World.End","TextureSpeed":0}}]}"#;
				stream.push(LiveFrame { playback: show, ..Default::default() }).unwrap();
				assert_eq!(stream.frame().unwrap().beams[0].texture_offset, 0.0);
			}
			assert_eq!(live.remade(), 0);
		}
	}

	#[test]
	fn a_kept_beam_gains_and_switches_an_endpoint_on_a_reference_only_frame() {
		let end = |name: &str, x: f32| InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity()));
		let world = InstanceBuilder::new("Folder").with_name("World").with_children([
			end("Start", 0.0),
			end("Left", -5.0),
			end("Right", 8.0),
			InstanceBuilder::new("Beam").with_name("Ray"),
		]);
		let bytes = model(vec![world]);
		for single in [true, false] {
			let mut live = Live::new().with_mode(super::Mode::Check).with_single_doc(single);
			let start = [("World.Ray".to_string(), "Attachment0".to_string(), "World.Start".to_string())];
			live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], refs: &start, playback: br#"{"frames":[0.0]}"#, camera: b"[]" }).unwrap();
			assert!(live.frame().unwrap().beams.is_empty());
			for (frame, (target, x)) in [("Left", -5.0), ("Right", 8.0)].into_iter().enumerate() {
				let refs = [("World.Ray".to_string(), "Attachment1".to_string(), format!("World.{target}"))];
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [at(frame as u32 + 1)]})).unwrap();
				live.push(LiveFrame { refs: &refs, playback: &playback, camera: b"[]", ..Default::default() }).unwrap();
				let scene = live.frame().unwrap();
				assert_eq!(scene.beams.len(), 1);
				assert_eq!(scene.beams[0].attachment1.translation.x, x);
			}
			assert_eq!(live.differed(), 0);
			assert_eq!(live.documents_differed(), 0);
			assert_eq!(live.remade(), 0);
		}
	}

	/// A beam whose end is written before that end is in the scene: r-engine's stream sets it to none, and to the end in the take
	/// that brings it. The beam is drawn from that frame on, in a scene that is kept and in one resolved anew, from written and typed
	/// takes.
	#[test]
	fn a_beam_is_drawn_from_the_take_that_brings_its_late_end() {
		use crate::scene::typed_delta::{TypedDeltaAction, TypedDeltaFrame, TypedDeltaInstance, TypedDeltaRef};
		use rbx_dom_weak::types::Variant;
		use rbx_dom_weak::ustr;

		let place = |x: f32| CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity());
		let end = |name: &str, x: f32| InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", place(x));
		let world = model(vec![InstanceBuilder::new("Folder").with_name("World").with_children([end("Near", -5.0), end("Here", 3.0), InstanceBuilder::new("Beam").with_name("Ray")])]);
		let late = model(vec![InstanceBuilder::new("Folder").with_name("Late").with_children([end("There", 8.0)])]);
		let refs = [("Attachment0", "Here"), ("Attachment1", "Near")].map(|(property, name)| ("World.Ray".to_string(), property.to_string(), format!("World.{name}")));
		let typed_instance = |record_id: u32, parent_record: Option<u32>, class: &str, path: &str, x: Option<f32>| TypedDeltaInstance {
			record_id,
			parent_record,
			parent_folder: None,
			create_folder: None,
			class_name: class.into(),
			name: path.rsplit('.').next().unwrap().into(),
			path: path.into(),
			properties: x.map(|x| (ustr("CFrame"), Variant::CFrame(place(x)))).into_iter().collect(),
			inline_refs: Vec::new(),
		};
		let set = |frame: u32, target_record: Option<u32>| TypedDeltaAction::SetRef { at: at(frame), record_id: 3, property: ustr("Attachment0"), target_record };
		let completed = |property: &str, target_record: u32| TypedDeltaRef { source_record: 3, property: ustr(property), target_record };

		for mode in [super::Mode::Kept, super::Mode::Anew, super::Mode::Check] {
			let (mut written, mut typed) = (Live::new().with_mode(mode), Live::new().with_mode(mode));
			// Per frame: where the beam's first end is, None while it is not drawn
			for (frame, drawn) in [Some(3.0), None, None, Some(8.0), Some(8.0)].into_iter().enumerate() {
				let frame = frame as u32;
				let mut take = LiveFrame { camera: b"[]", ..Default::default() };
				let mut typed_take = TypedDeltaFrame { frame, time: at(frame), frames: vec![at(frame)], ..Default::default() };
				let mut actions = Vec::new();
				let parents = [String::new()];
				match frame {
					0 => {
						take.scene = Some(&world);
						take.parents = &parents;
						take.refs = &refs;
						typed_take.instances = vec![
							typed_instance(0, None, "Folder", "World", None),
							typed_instance(1, Some(0), "Attachment", "World.Near", Some(-5.0)),
							typed_instance(2, Some(0), "Attachment", "World.Here", Some(3.0)),
							typed_instance(3, Some(0), "Beam", "World.Ray", None),
						];
						typed_take.refs = vec![completed("Attachment0", 2), completed("Attachment1", 1)];
					}
					1 => {
						actions.push(serde_json::json!({"at": at(frame), "set": {"Attachment0": null}, "target": "World.Ray"}));
						typed_take.actions.push(set(frame, None));
					}
					3 => {
						take.scene = Some(&late);
						take.parents = &parents;
						actions.push(serde_json::json!({"at": at(frame), "set": {"Attachment0": "Late.There"}, "target": "World.Ray"}));
						typed_take.instances = vec![typed_instance(4, None, "Folder", "Late", None), typed_instance(5, Some(4), "Attachment", "Late.There", Some(8.0))];
						typed_take.actions.push(set(frame, Some(5)));
					}
					_ => {}
				}
				let playback = serde_json::to_vec(&serde_json::json!({"actions": actions, "frames": [at(frame)]})).unwrap();
				take.playback = &playback;
				written.push(take).unwrap();
				typed.push_typed(typed_take).unwrap();
				for (form, live) in [("written", &mut written), ("typed", &mut typed)] {
					let beams: Vec<f32> = live.frame().unwrap().beams.iter().map(|beam| beam.attachment0.translation.x).collect();
					assert_eq!(beams, Vec::from_iter(drawn), "frame {frame}, {form} takes, {mode:?}");
				}
			}
			assert_eq!((written.differed(), typed.differed()), (0, 0), "{mode:?}");
		}
	}

	fn scrolling_ray(fast: bool) -> Live {
		ray_stream(Live::new().with_mode(super::Mode::Kept).with_history_fast(fast))
	}

	/// A beam at 1 texture length a second, drawn first at 1/8 s: the stream begins there, so its texture has not moved yet.
	fn ray_stream(live: Live) -> Live {
		ray_stream_of(live, br#"{"frames":[0.125]}"#, 0.0)
	}

	fn ray_stream_of(mut live: Live, playback: &[u8], offset: f32) -> Live {
		let end = |name: &str, x: f32| InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity()));
		let bytes = model(vec![InstanceBuilder::new("Folder").with_name("World").with_children([
			end("Start", 0.0),
			end("End", 8.0),
			InstanceBuilder::new("Beam").with_name("Ray").with_property("TextureSpeed", 1.0f32)
				.with_property("Texture", rbx_dom_weak::types::ContentId::from("rbxassetid://1")),
		])]);
		let refs = [("Attachment0", "Start"), ("Attachment1", "End")].map(|(property, name)| ("World.Ray".to_string(), property.to_string(), format!("World.{name}")));
		live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], refs: &refs, playback, camera: b"[]" }).unwrap();
		assert_eq!(live.frame().unwrap().beams[0].texture_offset, offset);
		live
	}

	/// Roblox moves the texture from the moment the beam is made (simulator recordings, Roblox Studio 0.751: a speed set
	/// after k steps finds it moved by k - 1 sixtieths of a second), so a stream's first step counts like any later one.
	#[test]
	fn a_beam_scrolls_from_the_first_frame_of_its_stream() {
		for mode in [super::Mode::Kept, super::Mode::Anew] {
			let mut live = ray_stream_of(Live::new().with_mode(mode), br#"{"frames":[0,0.125]}"#, 0.125);
			assert_eq!(ray_phase(&mut live, br#"{"frames":[0.25]}"#), Some(0.25));
		}
	}

	/// A stream's Lighting as the same playback drawn at once has it, under either name of its time and for what the file
	/// leaves out, with the moves before the window forgotten.
	#[test]
	fn a_live_time_of_day_is_the_one_drawn_at_once() {
		let bytes = model(vec![InstanceBuilder::new("Lighting").with_property("TimeOfDay", "14:00:00")]);
		let parents = [String::new()];
		let actions = [
			serde_json::json!({"at": 0.125, "target": "Lighting", "set": {"TimeOfDay": {"add": 2}, "Ambient": {"add": 0.25}}}),
			serde_json::json!({"at": 0.25, "target": "Lighting", "set": {"TimeOfDay": "18:30:00"}}),
			serde_json::json!({"at": 0.375, "target": "Lighting", "set": {"ClockTime": 7, "GlobalShadows": {"initial": true}}}),
			serde_json::json!({"at": 0.5, "target": "Lighting", "set": {"TimeOfDay": "26:00:00"}}),
			serde_json::json!({"at": 0.625, "target": "Lighting", "set": {"ClockTime": {"add": 1}}}),
			serde_json::json!({"at": 0.75, "target": "Lighting", "set": {"ClockTime": 24}}),
			serde_json::json!({"at": 0.875, "target": "Lighting", "set": {"ClockTime": {"initial": true}, "Ambient": {"initial": true}}}),
		];
		for mode in [super::Mode::Kept, super::Mode::Anew] {
			let mut live = Live::new().without_screen().with_mode(mode);
			for (i, time) in [14.0, 16.0, 18.5, 7.0, 2.0, 3.0, 0.0, 14.0].into_iter().enumerate() {
				let at = i as f32 * 0.125;
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [at], "actions": actions.get(i.wrapping_sub(1)).into_iter().collect::<Vec<_>>()})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				let mut document = crate::scene::load::read_bytes(&bytes).unwrap();
				let whole: crate::scene::Playback = serde_json::from_value(serde_json::json!({"frames": (0..=i).map(|i| i as f32 * 0.125).collect::<Vec<_>>(), "actions": &actions[..i]})).unwrap();
				let undo = whole.resolve_at(&document, at).unwrap().apply_state(&mut document).unwrap();
				let whole = crate::scene::extract::environment(&document).unwrap();
				undo.restore(&mut document);
				assert_eq!(whole.clock_time, time, "at {at}");
				assert_eq!(live.frame().unwrap().environment, whole, "at {at}");
				live.forget_before_all(at);
			}
			for (set, message) in [(r#"{"ClockTime":"noon"}"#, "ClockTime: \"noon\" is not a number"), (r#"{"TimeOfDay":true}"#, "TimeOfDay: true is not text")] {
				let mut live = Live::new().without_screen().with_mode(mode);
				live.push(LiveFrame { scene: Some(&bytes), parents: &parents, playback: br#"{"frames":[0]}"#, ..Default::default() }).unwrap();
				live.frame().unwrap();
				let playback = format!(r#"{{"frames":[0.02],"actions":[{{"at":0.02,"target":"Lighting","set":{set}}}]}}"#);
				let error = live.push(LiveFrame { playback: playback.as_bytes(), ..Default::default() }).and_then(|_| live.frame().map(|_| ())).unwrap_err();
				assert!(format!("{error:#}").ends_with(message), "{error:#}");
			}
		}
	}

	fn ray_phase(live: &mut Live, playback: &[u8]) -> Option<f32> {
		live.push(LiveFrame { playback, ..Default::default() }).unwrap();
		live.frame().unwrap().beams.first().map(|beam| beam.texture_offset)
	}

	fn captioned_arm() -> Vec<u8> {
		let caption = InstanceBuilder::new("TextLabel").with_name("Caption").with_property("Text", "start");
		let board = InstanceBuilder::new("SurfaceGui").with_name("Board").with_child(caption);
		let dust = InstanceBuilder::new("ParticleEmitter").with_name("Dust")
			.with_property("Rate", 0.0f32)
			.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(2.0, 2.0));
		model(vec![InstanceBuilder::new("Part").with_name("Arm")
			.with_property("Size", Vector3::new(4.0, 4.0, 1.0))
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_children([board, dust])])
	}

	fn check_caption(scene: &Scene, text: &str) {
		let gui = scene.guis.iter().find(|gui| gui.path.ends_with("Board")).unwrap();
		let dom = &gui.dom.as_ref().unwrap().dom;
		let label = dom.descendants().find(|instance| instance.name == "Caption").unwrap();
		assert_eq!(label.properties.get(&rbx_dom_weak::ustr("Text")), Some(&rbx_dom_weak::types::Variant::String(text.to_owned())));
	}

	#[test]
	fn an_empty_grid_retimes_the_initial_emit_to_the_first_recorded_pose() {
		let bytes = captioned_arm();
		for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
			let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_single_doc(single).with_history_fast(fast);
			let playback = br#"{"frames":[],"actions":[{"at":0,"target":"Arm.Dust","emit":1}]}"#;
			live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], playback, ..Default::default() }).unwrap();
			let before = live.scene().unwrap();
			live.push(LiveFrame::default()).unwrap();
			assert_eq!(live.forget_before_all(1.0).actions, 0);
			check_caption(live.frame().unwrap(), "start");
			let playback = br#"{"frames":[0.25],"actions":[
				{"at":0.25,"target":"Arm","set":{"CFrame":[4,0,0,1,0,0,0,1,0,0,0,1]}},
				{"at":0.25,"target":"Arm.Board.Caption","set":{"Text":"first"}}
			]}"#;
			live.push(LiveFrame { playback, ..Default::default() }).unwrap();
			assert_eq!(live.forget_before_all(0.25).actions, 0);
			let frame = live.frame().unwrap();
			check_caption(frame, "first");
			let births = frame.particles[0].births.as_ref().unwrap();
			assert_eq!(births.len(), 1);
			assert_eq!((births[0].index, births[0].born, births[0].cframe.translation.x), (0, 0.25, 4.0));
			check_caption(&before, "start");
			assert_eq!(before.particles[0].births.as_ref().unwrap()[0].born, 0.0);
		}
	}

	#[test]
	fn a_drained_queue_keeps_burst_indices_across_a_later_caption_and_beam_revision() {
		let bytes = captioned_arm();
		let first = br#"{"frames":[0.25,0.375,0.5],"actions":[
			{"at":0.25,"target":"Arm.Dust","emit":2},
			{"at":0.25,"target":"World.Ray","textureOffset":0.25},
			{"at":0.375,"target":"Arm.Dust","emit":3},
			{"at":0.375,"target":"Arm.Dust","clear":true},
			{"at":0.375,"target":"Arm.Board.Caption","set":{"Text":"old"}},
			{"at":0.375,"target":"Arm.Board.Caption","set":{"Text":"cleared"}},
			{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":2}},
			{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":0}}
		]}"#;
		for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
			for eager in [true, false] {
				let mut live = ray_stream(Live::new().without_screen().with_mode(super::Mode::Kept).with_single_doc(single).with_history_fast(fast));
				live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], playback: first, ..Default::default() }).unwrap();
				let before = live.scene().unwrap();
				check_caption(&before, "cleared");
				assert_eq!(before.beams[0].texture_offset, 0.75);
				assert!(before.particles[0].births.as_ref().unwrap().is_empty());
				let dropped = if eager {
					live.forget_before_all(0.5).actions
				} else {
					(0..super::FORGET_SWEEP).map(|_| live.forget_before(0.5).actions).sum()
				};
				assert_eq!(dropped, 6);
				let next = br#"{"actions":[
					{"at":0.625,"target":"Arm.Dust","emit":1},
					{"at":0.625,"target":"Arm.Board.Caption","set":{"Text":"queued"}},
					{"at":0.625,"target":"World.Ray","set":{"TextureSpeed":3}}
				]}"#;
				assert_eq!(ray_phase(&mut live, next), Some(0.75));
				check_caption(live.frame().unwrap(), "cleared");
				let due = br#"{"frames":[0.625],"actions":[
					{"at":0.625,"target":"Arm.Board.Caption","set":{"Text":"now"}},
					{"at":0.625,"target":"World.Ray","set":{"TextureSpeed":1}},
					{"at":0.625,"target":"Arm","set":{"CFrame":[5,0,0,1,0,0,0,1,0,0,0,1]}}
				]}"#;
				live.push(LiveFrame { playback: due, ..Default::default() }).unwrap();
				assert_eq!(live.forget_before_all(0.625).actions, 0);
				let scene = live.frame().unwrap();
				check_caption(scene, "now");
				assert_eq!(scene.beams[0].texture_offset, 0.875);
				let births = scene.particles[0].births.as_ref().unwrap();
				assert_eq!(births.len(), 1);
				assert_eq!((births[0].index, births[0].stream, births[0].cframe.translation.x), (2, (1 << 40) + (2 << 20), 5.0));
				check_caption(&before, "cleared");
			}
		}
	}

	#[test]
	fn an_old_burst_does_not_pin_an_unrelated_parts_poses() {
		let bytes = captioned_arm();
		let pad = model(vec![InstanceBuilder::new("Part").with_name("Pad")
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))]);
		let playback = br#"{"frames":[0,0.125,0.25,0.375,0.5],"actions":[
			{"at":0,"target":"Arm.Dust","emit":1},
			{"at":0.125,"target":"Pad","set":{"CFrame":[1,0,0,1,0,0,0,1,0,0,0,1]}},
			{"at":0.25,"target":"Pad","set":{"CFrame":[2,0,0,1,0,0,0,1,0,0,0,1]}},
			{"at":0.375,"target":"Pad","set":{"CFrame":[3,0,0,1,0,0,0,1,0,0,0,1]}}
		]}"#;
		for fast in [true, false] {
			let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_history_fast(fast);
			live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], ..Default::default() }).unwrap();
			live.push(LiveFrame { scene: Some(&pad), parents: &[String::new()], playback, ..Default::default() }).unwrap();
			assert_eq!(live.frame().unwrap().particles[0].births.as_ref().unwrap().len(), 1);
			let swept = live.forget_before_all(0.5);
			assert_eq!((swept.actions, swept.states), (2, 2));
			assert_eq!(live.playback.actions.len(), 2);
			assert_eq!(live.forget_before_all(0.5).actions, 0);
		}
	}

	/// A burst long gone no longer holds its part's sets, and the next one is numbered as if nothing was forgotten.
	#[test]
	fn a_burst_long_gone_lets_its_parts_sets_go() {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm")
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(1.0, 1.0)))]);
		let parents = [String::new()];
		let run = |mode: super::Mode, fast: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let (mut seen, mut held) = (Vec::new(), Vec::new());
			for i in 0..=512 {
				let time = i as f32 / 8.0;
				let mut actions = vec![serde_json::json!({"at": time, "target": "Arm", "set": {"CFrame": [i, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}})];
				// the second burst comes a frame ahead, so its scene is resolved anew from the actions kept
				if i == 0 || i == 479 {
					actions.push(serde_json::json!({"at": if i == 0 { 0.0 } else { 60.0 }, "target": "Arm.Dust", "emit": 2}));
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				// (births long gone may stand elsewhere: nothing draws them)
				let emitter = &live.frame().unwrap().particles[0];
				seen.push(emitter.births.as_ref().unwrap().iter().filter(|birth| emitter.lived(birth) <= 20.0)
					.map(|birth| (birth.index, birth.stream, birth.born, birth.cframe)).collect::<Vec<_>>());
				live.forget_before_all(time - 0.5);
				held.push(live.playback.actions.len());
			}
			(seen, held)
		};
		let (whole, _) = run(super::Mode::Anew, true);
		assert!(whole[8].len() == 2 && whole[400].is_empty() && whole[500].len() == 2);
		for fast in [true, false] {
			let (seen, held) = run(super::Mode::Kept, fast);
			assert!(seen == whole, "fast {fast}");
			assert!(held.iter().all(|&held| held < 180) && held[470] < 20, "fast {fast}: {held:?}");
		}
	}

	/// Out of view an effect gives nothing and its particles go on: back after a short time they are where they were, back after a long one
	/// they are gone, with the sets that had its part there long forgotten and the scene resolved anew in between.
	#[test]
	fn an_effect_out_of_view_keeps_its_particles_without_its_parts_sets() {
		let tip = InstanceBuilder::new("Attachment").with_name("Tip").with_child(InstanceBuilder::new("Fire").with_name("Flame"));
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity())).with_child(tip)]);
		let parents = [String::new()];
		let run = |mode: super::Mode, fast: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let (mut seen, mut held) = (Vec::new(), Vec::new());
			for i in 0..=500 {
				let time = |i: i32| i as f32 / 8.0;
				let moved = |frame: i32, x: f32| serde_json::json!({"at": time(frame), "target": "Arm", "set": {"CFrame": [x, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}});
				let mut actions = vec![moved(i, (i % 5) as f32 * 0.5)];
				// (a move that comes a frame late: the scene is resolved anew from the actions kept)
				if [21, 300, 482].contains(&i) {
					actions.insert(0, moved(i - 1, 3.0));
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time(i)], "actions": actions})).unwrap();
				let x = if (16..20).contains(&i) || (40..480).contains(&i) { 4000.0 } else { 0.0 };
				let camera = serde_json::to_vec(&serde_json::json!([{"at": time(i), "cframe": [x, 0.0, 40.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "fov": 70.0}])).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, camera: &camera, ..Default::default() }).unwrap();
				seen.push(live.frame().unwrap().particles.iter().flat_map(|emitter| {
					emitter.births.as_ref().unwrap().iter().map(|birth| (birth.at, birth.stream, birth.born, birth.cframe, birth.velocity, birth.size)).collect::<Vec<_>>()
				}).collect::<Vec<_>>());
				live.forget_before_all(time(i) - 0.5);
				held.push(live.playback.actions.len());
			}
			(seen, held)
		};
		let (whole, _) = run(super::Mode::Anew, true);
		let before = |i: usize, at: f32| whole[i].iter().filter(|birth| birth.0 < at).map(|birth| birth.3.translation.x.to_bits()).collect::<std::collections::HashSet<_>>().len();
		assert!(before(21, 2.0) > 1 && before(481, 59.0) == 0, "{:?} {:?}", whole[21], whole[481]);
		for fast in [true, false] {
			let (seen, held) = run(super::Mode::Kept, fast);
			for (i, (seen, whole)) in seen.iter().zip(&whole).enumerate() {
				assert_eq!(seen, whole, "fast {fast}, frame {i}");
			}
			// (the longest life is 160 frames. Those out when it left the view at frame 40 can still be by the TimeScale it comes back with, so the
			// sets of the frames they are from stay, and no more however long it is away)
			assert!(!fast || held.iter().all(|&held| held < 180 + 40) && held[479] <= held[300], "{} at 300, {} at 479, {:?} at most", held[300], held[479], held.iter().max());
		}
	}

	/// Particles out of view keep what they were emitted with, whatever their emitter is set to in every frame since, and in a long time there
	/// neither the sets nor what each draw reads pile up, the scene resolved anew in between.
	#[test]
	fn an_emitter_out_of_view_forgets_what_it_was_set_to_between_births() {
		let dust = InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 8.0f32);
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_child(dust)]);
		let parents = [String::new()];
		let run = |mode: super::Mode| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(true);
			let (mut seen, mut held) = (Vec::new(), Vec::new());
			for i in 0..=500 {
				let time = |i: i32| i as f32 / 8.0;
				let value = |frame: i32| (frame % 7) as f32 * 0.5;
				let set = |frame: i32, value: f32| serde_json::json!({"at": time(frame), "target": "Arm.Dust", "set": {
					"Lifetime": [6.0 + value, 9.0], "Speed": [value, 5.0], "Rotation": [value, value], "RotSpeed": [value, value], "SpreadAngle": [value, value],
					"Shape": frame % 4, "ShapePartial": value * 0.25, "VelocityInheritance": value,
				}});
				let mut actions = vec![set(i, value(i))];
				// (a set that comes a frame late: the scene is resolved anew from the actions kept)
				if [50, 300, 482].contains(&i) {
					actions.insert(0, set(i - 1, 3.25));
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time(i)], "actions": actions})).unwrap();
				let x = if (16..48).contains(&i) || (100..480).contains(&i) { 4000.0 } else { 0.0 };
				let camera = serde_json::to_vec(&serde_json::json!([{"at": time(i), "cframe": [x, 0.0, 40.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "fov": 70.0}])).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, camera: &camera, ..Default::default() }).unwrap();
				let emitter = &live.frame().unwrap().particles[0];
				let births = emitter.births.as_ref().unwrap();
				assert!(emitter.born_with.as_ref().is_none_or(|changes| changes.len() <= births.len() + 1), "frame {i}: {} for {} births", emitter.born_with.as_ref().unwrap().len(), births.len());
				seen.push(births.iter().map(|birth| (birth.at, birth.stream, emitter.born_with(birth.at))).collect::<Vec<_>>());
				live.forget_before_all(time(i) - 0.5);
				held.push((live.playback.actions.len(), live.kept.as_ref().map_or(0, |(state, ..)| state.held()[1])));
			}
			(seen, held)
		};
		let (whole, _) = run(super::Mode::Anew);
		let before = |i: usize, at: f32| whole[i].iter().filter(|birth| birth.0 < at).map(|birth| birth.2.speed.0.to_bits()).collect::<std::collections::HashSet<_>>().len();
		assert!(before(50, 2.0) > 3 && before(482, 59.0) == 0, "{:?} {:?}", whole[50], whole[482]);
		let (seen, held) = run(super::Mode::Kept);
		for (i, (seen, whole)) in seen.iter().zip(&whole).enumerate() {
			assert_eq!(seen, whole, "frame {i}");
		}
		// (the longest life is 160 frames, and eight properties are set. Those out when it left the view, of a Lifetime of 9 seconds, can still be by the
		// TimeScale it comes back with)
		assert!(held.iter().all(|&(actions, states)| actions < 180 + 72 && states < 8 * (180 + 72)) && held[479].0 <= held[300].0 && held[479].1 <= held[300].1, "{:?} at 300, {:?} at 479, {:?} at most", held[300], held[479], held.iter().max());
	}

	/// Emitters switched and given another TimeScale in every frame, out of view for most of them or in and out of it all the time, keep few of those
	/// sets, whether they are drawn, were taken out of the world or never were in it: a ParticleEmitter, a Fire, a Smoke and a Sparkles. Their
	/// particles are the whole recording's, bit for bit, the scene resolved anew in between too, and what they are told to emit out of the view
	/// waits for their return.
	#[test]
	fn an_emitter_switched_in_every_frame_keeps_few_of_its_switches() {
		let part = |name: &str, others: bool| {
			let part = InstanceBuilder::new("Part").with_name(name).with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 20.0f32));
			["Fire", "Smoke", "Sparkles"].into_iter().filter(|_| others).fold(part, |part, class| part.with_child(InstanceBuilder::new(class)))
		};
		let one = model(vec![InstanceBuilder::new("Model").with_name("World").with_child(part("Drawn", false))]);
		let all = model(vec![InstanceBuilder::new("Model").with_name("World").with_children(["Drawn", "Parked", "Never"].map(|name| part(name, true)))]);
		let parents = [String::new()];
		let time = |i: i32| i as f32 * 0.11;
		// by the emitter's own properties, or by actions that reach what is under each part
		let set = |under: bool, frame: i32, scale: f32| {
			let on = frame % 5 != 0;
			if under {
				["Drawn", "Parked", "Never"].map(|name| serde_json::json!({"at": time(frame), "target": format!("World.{name}"), "enabled": on, "timeScale": scale})).to_vec()
			} else {
				vec![serde_json::json!({"at": time(frame), "target": "World.Drawn.Dust", "set": {"Enabled": on, "TimeScale": scale}})]
			}
		};
		// (in the view until frame 60 but for ten, and from 1150 on, and with `turns` in every other frame between 300 and 1140)
		let run = |mode: super::Mode, under: bool, seen_from: bool, turns: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(true);
			let (mut seen, mut held) = (Vec::new(), Vec::new());
			for i in 0..=1200 {
				let mut actions = set(under, i, (i % 7) as f32 / 7.0 + 0.1);
				// (a set that comes a frame late, and the scene resolved anew from the actions kept)
				if [350, 351, 352, 900, 1162].contains(&i) {
					actions.splice(0..0, set(under, i - 1, 0.77));
				}
				live.anew |= [56, 351, 700, 900, 1156, 1163, 1180].contains(&i);
				if [30, 501, 1155].contains(&i) {
					actions.push(serde_json::json!({"at": time(i), "target": "World.Drawn.Dust", "emit": 3}));
				}
				if under {
					let moved = [(0, "Never", ""), (1170, "Never", "World"), (100, "Parked", ""), (1160, "Parked", "World")];
					actions.extend(moved.iter().filter(|(at, ..)| *at == i).map(|(_, name, parent)| serde_json::json!({"at": time(i), "target": format!("World.{name}"), "parent": parent})));
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time(i)], "actions": actions})).unwrap();
				let away = (45..55).contains(&i) || (60..1150).contains(&i) && !(turns && (300..1140).contains(&i) && i % 2 == 0);
				let x = if away { 4000.0 } else { 0.0 };
				let camera = serde_json::to_vec(&serde_json::json!([{"at": time(i), "cframe": [x, 0.0, 40.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "fov": 70.0}])).unwrap();
				live.push(LiveFrame {
					scene: (i == 0).then_some(if under { all.as_slice() } else { one.as_slice() }),
					parents: if i == 0 { &parents } else { &[] },
					playback: &playback,
					camera: if seen_from { &camera } else { b"[]" },
					..Default::default()
				}).unwrap();
				seen.push(live.frame().unwrap().particles.iter().map(|emitter| {
					let births = emitter.births.as_ref().unwrap().iter().map(|birth| (birth.at, birth.stream, birth.index, birth.born.to_bits(), birth.spawned.to_bits())).collect::<Vec<_>>();
					(births, emitter.clocks.0.to_bits(), emitter.clocks.1.to_bits())
				}).collect::<Vec<_>>());
				live.forget_before_all(time(i) - 0.6);
				held.push((live.playback.actions.len(), live.kept.as_ref().map_or([0; 2], |(state, ..)| [state.held()[1], state.clock_events()])));
			}
			(seen, held, live.remade())
		};
		let mut wrong = Vec::new();
		for (under, seen_from, turns) in [(false, true, false), (true, true, false), (true, true, true), (false, false, false), (true, false, false)] {
			let (whole, ..) = run(super::Mode::Anew, under, seen_from, turns);
			let case = format!("under {under}, seen from {seen_from}, turns {turns}");
			let (soon, last) = (&whole[55][0].0, &whole[1150][0].0);
			// Frame 44's excess takes the saved fraction past one on frame 45.
			// No time out of view contributes to Rate, through frame 54 inclusive.
			let during = soon.iter().filter(|birth| birth.0 >= time(45) && birth.0 < time(55))
				.map(|birth| (birth.0, birth.1, birth.2));
			if soon.len() < 12 || soon[0].0 >= time(45) || seen_from && !during.eq([(time(45), 24, 26)]) {
				wrong.push(format!("{case}, back soon: {soon:?}"));
			}
			// (what was told at frame 501)
			let away = seen_from && !turns;
			if last.len() < if away { 3 } else { 12 } || away && last.iter().any(|birth| birth.0 < time(1149) - 1e-3) {
				wrong.push(format!("{case}: {last:?}"));
			}
			// (six systems a part)
			let drawn = [50, 500, 1165, 1200].map(|i| whole[i].len());
			let emitted = whole[1200].iter().map(|(births, ..)| births.len()).collect::<Vec<_>>();
			if under && (drawn != [12, 6, 12, 18] || emitted.contains(&0)) {
				wrong.push(format!("{case}: {drawn:?} emitters, with {emitted:?} particles"));
			}
			let (seen, held, remade) = run(super::Mode::Kept, under, seen_from, turns);
			if let Some(i) = (0..whole.len()).find(|&i| seen[i] != whole[i]) {
				wrong.push(format!("{case}, frame {i}: {:?}, not {:?}", seen[i], whole[i]));
			}
			let most = |of: fn(&(usize, [usize; 2])) -> usize| held.iter().map(of).max().unwrap();
			let (actions, states, switches) = (most(|held| held.0), most(|held| held.1[0]), most(|held| held.1[1]));
			if remade < 4 || actions >= 24 * if under { 3 } else { 1 } || states >= 24 * if under { 24 } else { 1 } || switches >= 600 {
				wrong.push(format!("{case}: resolved anew {remade} times, {actions} actions, {states} states and {switches} switches held"));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// An emitter behind the camera is in the view or out of it by the Size it has in each frame, however often it was set to something: one that
	/// grows into it for a while shows what it emitted then, one that shrinks out of it keeps its particles until they are old, and so do the
	/// flames of two Fires, whose sparks don't get that large. A Size that comes a frame late counts from its frame.
	#[test]
	fn an_emitter_is_seen_by_the_size_it_had_in_each_frame() {
		let sequence = |value: f32| rbx_dom_weak::types::NumberSequence { keypoints: [0.0, 1.0].map(|time| rbx_dom_weak::types::NumberSequenceKeypoint::new(time, value, 0.0)).to_vec() };
		let part = |name: &str, dust: f32, fire: f32| InstanceBuilder::new("Part").with_name(name)
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 48.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust")
				.with_property("Rate", 20.0f32)
				.with_property("Speed", rbx_dom_weak::types::NumberRange::new(1.0, 1.0))
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(15.0, 15.0))
				.with_property("Size", sequence(dust)))
			.with_child(InstanceBuilder::new("Fire").with_property("Size", fire));
		let bytes = model(vec![part("Grows", 0.4, 2.0), part("Shrinks", 20.0, 30.0)]);
		let parents = [String::new(), String::new()];
		let time = |i: i32| i as f32 / 64.0;
		let run = |mode: super::Mode, every: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(true);
			(0..=700).map(|i| {
				let size = |at: i32, target: &str, large: bool| {
					let (dust, fire) = if large { (20.0, 30.0) } else { (0.4, 2.0) };
					[("Dust", dust), ("Fire", fire)].map(|(name, size)| serde_json::json!({"at": time(at), "target": format!("{target}.{name}"), "set": {"Size": size}}))
				};
				let mut actions = Vec::new();
				match i {
					400 => actions.extend(size(400, "Grows", true).into_iter().chain(size(400, "Shrinks", false))),
					// (what frame 464 sets)
					465 => actions.extend(size(464, "Grows", false)),
					_ => {}
				}
				if every {
					actions.extend(["Grows", "Shrinks"].map(|target| serde_json::json!({"at": time(i), "target": target, "timeScale": if i % 2 == 0 { 1.0 } else { 0.75 }})));
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time(i)], "actions": actions})).unwrap();
				live.push(LiveFrame {
					scene: (i == 0).then_some(bytes.as_slice()),
					parents: if i == 0 { &parents } else { &[] },
					playback: &playback,
					camera: if i == 0 { br#"[{"at":0,"cframe":[0,0,40,1,0,0,0,1,0,0,0,1],"fov":70}]"# } else { b"[]" },
					..Default::default()
				}).unwrap();
				let seen = live.frame().unwrap().particles.iter().map(|emitter| {
					let births = emitter.births.as_ref().unwrap().iter().map(|birth| (birth.at, birth.stream, birth.born.to_bits(), birth.spawned.to_bits()));
					(emitter.path.clone(), births.collect::<Vec<_>>())
				}).collect::<Vec<_>>();
				live.forget_before_all(time(i) - 0.5);
				seen
			}).collect::<Vec<_>>()
		};
		let mut wrong = Vec::new();
		for every in [false, true] {
			let whole = run(super::Mode::Anew, every);
			assert_eq!(whole[700].len(), 6);
			for (index, (path, births)) in whole[700].iter().enumerate() {
				// (a flame is gone by then, though the emitter stands out of the view: looked at right after it left)
				let flame = path.ends_with("#flame");
				let births = match path.contains("Grows") {
					true if flame => &whole[466][index].1,
					false if flame => &whole[402][index].1,
					_ => births,
				};
				let (first, last) = births.first().zip(births.last()).map_or((f32::NAN, f32::NAN), |(first, last)| (first.0, last.0));
				let right = if path.ends_with("#sparks") {
					births.is_empty()
				} else if path.contains("Grows") {
					first >= time(400) && (flame || first < time(420)) && last <= time(464)
				} else {
					last <= time(400) && births.len() > if flame { 10 } else { 90 }
				};
				if !right {
					wrong.push(format!("{path}, every {every}: {} from {first} to {last}", births.len()));
				}
			}
			let seen = run(super::Mode::Kept, every);
			if let Some(i) = (0..whole.len()).find(|&i| seen[i] != whole[i]) {
				wrong.push(format!("every {every}, frame {i}: {:?}, not {:?}", seen[i], whole[i]));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	#[test]
	fn a_sweep_before_a_queued_emit_keeps_the_first_rate_pose() {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm")
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust")
				.with_property("Rate", 80.0f32)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(1.0, 1.0)))]);
		let playback = br#"{"frames":[0,0.015625,0.03125,0.046875],"actions":[
			{"at":0.015625,"target":"Arm","set":{"CFrame":[1,0,0,1,0,0,0,1,0,0,0,1]}},
			{"at":0.03125,"target":"Arm","set":{"CFrame":[2,0,0,1,0,0,0,1,0,0,0,1]}},
			{"at":0.0625,"target":"Arm.Dust","emit":1}
		]}"#;
		let births = |scene: &Scene| scene.particles[0].births.as_ref().unwrap().iter().map(|b| (b.index, b.cframe.translation.x)).collect::<Vec<_>>();
		for fast in [true, false] {
			let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_history_fast(fast);
			live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], playback, ..Default::default() }).unwrap();
			assert_eq!(births(live.frame().unwrap()), [(0, 1.0), (1, 2.0), (2, 2.0)]);
			let swept = live.forget_before_all(0.046875);
			assert_eq!((swept.states, swept.actions), (0, 0));
			live.push(LiveFrame { playback: br#"{"frames":[0.0625]}"#, ..Default::default() }).unwrap();
			// Rate adds 1.25 per step. At exactly five it has crossed four whole counts.
			assert_eq!(births(live.frame().unwrap()), [(3, 2.0), (0, 1.0), (1, 2.0), (2, 2.0), (4, 2.0)]);
		}
	}

	/// Rate set every few frames, to 0 now and then, once a frame late, with what is behind the window forgotten: a live
	/// scene has the births a playback of the whole recording has, and those of a Rate that never changed until it does.
	#[test]
	fn a_live_rate_counts_from_its_frame_on() {
		let dust = |rate: f32| InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", rate)
			.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.4, 0.4));
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_child(dust(50.0))]);
		let births = |scene: &Scene| scene.particles[0].births.as_deref().map_or(vec![], |births| births.iter().map(|b| (b.index, b.stream, b.at, b.born)).collect::<Vec<_>>());
		let parents = [String::new()];
		let rate = |i: usize, rate: f64| serde_json::json!({"at": i as f64 / 64.0, "target": "Arm.Dust", "set": {"Rate": rate}});
		let writes = [(20, 0.0), (31, 90.0), (32, 13.0), (50, 0.0), (90, 0.0), (95, 70.0), (110, 25.0)];
		let run = |mode: super::Mode, fast: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			(0..=130usize).map(|i| {
				// (what frame 110 sets arrives with frame 111)
				let actions: Vec<_> = writes.iter().filter(|(at, _)| if *at == 110 { i == 111 } else { *at == i }).map(|&(at, value)| rate(at, value)).collect();
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f64 / 64.0], "actions": actions})).unwrap();
				live.push(LiveFrame {
					scene: (i == 0).then_some(bytes.as_slice()),
					parents: if i == 0 { &parents } else { &[] },
					playback: &playback,
					..Default::default()
				}).unwrap();
				let seen = births(live.frame().unwrap());
				live.forget_before_all(i as f32 / 64.0);
				assert_eq!(live.differed(), 0);
				seen
			}).collect::<Vec<_>>()
		};
		let mut document = load::read_bytes(&bytes).unwrap();
		let playback = Playback {
			frames: Some((0..=130).map(|i| i as f32 / 64.0).collect()),
			actions: writes.iter().map(|&(at, value)| serde_json::from_value(rate(at, value)).unwrap()).collect(),
			..Default::default()
		};
		let whole: Vec<_> = (0..=130).map(|i| births(&crate::scene::playback::drawn_scene(&playback.resolve_at(&document, i as f32 / 64.0).unwrap(), &mut document))).collect();
		assert!(!whole[20].is_empty() && !whole[30].is_empty() && whole[89].is_empty() && !whole[130].is_empty());
		for (name, mode, fast) in [("anew", super::Mode::Anew, true), ("both", super::Mode::Check, true), ("kept", super::Mode::Kept, true), ("kept", super::Mode::Kept, false)] {
			for (i, (seen, whole)) in run(mode, fast).iter().zip(&whole).enumerate() {
				// (the frame the late write is not there yet in goes by the Rate before it, which gives it the same births)
				assert_eq!(seen, whole, "{name}, fast {fast}, frame {i}");
			}
		}
	}

	/// A live emitter of Rate 60, and `others` beside it, `takes` their actions by the frame they come with and `camera` the
	/// viewer's keys, each frame's births held to those of the same recording resolved with nothing kept; after each, what is
	/// behind `cut` is forgotten.
	fn rate_as_resolved_anew(mode: super::Mode, fast: bool, count: usize, others: Vec<InstanceBuilder>, takes: impl Fn(usize) -> Vec<serde_json::Value>, camera: impl Fn(usize) -> Vec<serde_json::Value>, cut: impl Fn(usize) -> Option<f32>) -> Live {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 60.0f32).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.4, 0.4)))
			.with_children(others)]);
		let births = |scene: &Scene| scene.particles.iter().map(|emitter| emitter.births.as_deref().map_or(vec![], |births| births.iter().map(|b| (b.index, b.stream, b.at, b.born)).collect::<Vec<_>>())).collect::<Vec<_>>();
		let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
		let mut whole = Live::new().without_screen().with_mode(super::Mode::Anew);
		let parents = [String::new()];
		for i in 0..count {
			let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f64 / 64.0], "actions": takes(i)})).unwrap();
			let camera = serde_json::to_vec(&camera(i)).unwrap();
			let frame = LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, camera: &camera, ..Default::default() };
			whole.push(frame).unwrap();
			live.push(frame).unwrap();
			whole.scans = None;
			assert_eq!(births(live.frame().unwrap()), births(whole.frame().unwrap()), "{mode:?}, fast {fast}, frame {i}");
			if let Some(cut) = cut(i) {
				live.forget_before_all(cut);
			}
		}
		assert_eq!(live.differed(), 0);
		live
	}

	fn dust(i: usize, name: &str, value: impl Into<serde_json::Value>) -> serde_json::Value {
		serde_json::json!({"at": i as f64 / 64.0, "target": "Arm.Dust", "set": {name: value.into()}})
	}

	const RATE_MODES: [(super::Mode, bool); 4] = [(super::Mode::Kept, true), (super::Mode::Kept, false), (super::Mode::Anew, true), (super::Mode::Check, true)];

	/// A Rate that comes late for a frame already counted is counted there, also when the last one is as it was: where the kept
	/// resolution takes it up, and where it is resolved anew (an action after it came before it).
	#[test]
	fn a_late_live_rate_counts_where_it_belongs() {
		for (mode, fast) in RATE_MODES {
			for after in [false, true] {
				let takes = |i| match i {
					8 if after => vec![dust(8, "Speed", 3)],
					11 => vec![dust(5, "Rate", 0), dust(10, "Rate", 60)],
					// (for the last frame drawn, whose Rate the next step counts)
					21 => vec![dust(20, "Rate", 200)],
					31 => vec![dust(25, "Rate", 0), dust(28, "Rate", 13), dust(30, "Rate", 200)],
					_ => vec![],
				};
				let live = rate_as_resolved_anew(mode, fast, 60, vec![], takes, |_| vec![], |_| None);
				if mode == super::Mode::Kept {
					assert_eq!(live.remade(), u64::from(after));
				}
			}
		}
	}

	/// Behind the window the emitter's scan stands for its Rates and switches: resolved anew once they are gone and with a scan
	/// to count again after that, it has the births of the whole recording, also where a camera looked away for a while.
	#[test]
	fn a_forgotten_live_rate_stays_counted() {
		let look = |i: usize, z: f64| vec![serde_json::json!({"at": i as f64 / 64.0, "cframe": [0, 0, z, 1, 0, 0, 0, 1, 0, 0, 0, 1], "fov": 70})];
		for fast in [true, false] {
			for watched in [false, true] {
				let takes = |i: usize| match i {
					// a burst ahead of its frame: that one is resolved anew, from the actions kept
					90 => vec![serde_json::json!({"at": 91.0 / 64.0, "target": "Arm.Dust", "emit": 2})],
					100 => vec![dust(97, "Rate", 10), dust(99, "Rate", 50)],
					40 | 44 => vec![serde_json::json!({"at": i as f64 / 64.0, "target": "Arm.Dust", "enabled": i == 44})],
					_ if i % 7 == 3 && i < 80 => vec![dust(i, "Rate", (i * 37 % 200) as u64)],
					_ => vec![],
				};
				let camera = |i: usize| match i {
					0 | 50 if watched => look(i, 30.0),
					30 if watched => look(i, -30.0),
					_ => vec![],
				};
				let live = rate_as_resolved_anew(super::Mode::Kept, fast, 140, vec![], takes, camera, |i| (i > 20).then(|| (i - 20) as f32 / 64.0));
				assert!(live.remade() > 0);
				assert!(live.recording().1.actions.len() < 8, "{} actions kept", live.recording().1.actions.len());
			}
		}
	}

	/// An emitter saved with a TimeScale of NaN, whose Rate gives no births, and a Rate written on it: what is behind the window
	/// is forgotten all the same.
	#[test]
	fn a_live_rate_without_a_clock_is_forgotten() {
		for fast in [true, false] {
			for watched in [false, true] {
				let still = InstanceBuilder::new("ParticleEmitter").with_name("Still").with_property("TimeScale", f32::NAN);
				let takes = |i: usize| {
					let still = (i == 3).then(|| serde_json::json!({"at": 3.0 / 64.0, "target": "Arm.Still", "set": {"Rate": 90}}));
					still.into_iter().chain([dust(i, "Rate", (40 + i % 50) as u64)]).collect()
				};
				let camera = |i: usize| if watched && i == 0 { vec![serde_json::json!({"at": 0, "cframe": [0, 0, 30, 1, 0, 0, 0, 1, 0, 0, 0, 1], "fov": 70})] } else { vec![] };
				let mut live = rate_as_resolved_anew(super::Mode::Kept, fast, 140, vec![still], takes, camera, |i| (i > 20).then(|| (i - 20) as f32 / 64.0));
				let still = live.frame().unwrap().particles.iter().find(|emitter| emitter.path.ends_with("Still")).unwrap();
				assert!(still.births.as_deref().is_none_or(|births| births.is_empty()));
				assert!(live.recording().1.actions.len() < 60, "{} actions kept", live.recording().1.actions.len());
			}
		}
	}

	/// Once a TimeScale is forgotten the emitter's clock is worked out anew, and the scan kept for its forgotten Rates goes by
	/// that one: a TimeScale that comes late has it counted from there, and the frame it is switched off in still counts its
	/// Rate, as the last particle before the cut lives on.
	#[test]
	fn a_forgotten_live_rate_goes_by_the_clock_worked_out_anew() {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 60.0f32).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.4, 0.4)))]);
		let takes = |i: usize| match i {
			2 => vec![dust(2, "TimeScale", 0.2)],
			5 => vec![dust(5, "Rate", 120)],
			30 => vec![dust(30, "TimeScale", 1)],
			40 => vec![dust(40, "Rate", 0)],
			52 => vec![dust(52, "Speed", 3)],
			// (behind an action that came before it: resolved anew, from what is kept)
			53 => vec![dust(51, "TimeScale", 0.9)],
			54 => vec![dust(54, "Rate", 400)],
			55 => vec![dust(55, "Enabled", false)],
			_ => vec![],
		};
		// (a forgotten TimeScale moves the clock's zero, so the ages are compared)
		let births = |scene: &Scene| {
			let emitter = &scene.particles[0];
			emitter.births.as_deref().map_or(vec![], |births| births.iter().map(|b| ((b.index, b.stream, b.at), emitter.age(b), emitter.lived(b))).collect::<Vec<_>>())
		};
		let parents = [String::new()];
		for (fast, watched) in [(true, false), (true, true), (false, false), (false, true)] {
			let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_history_fast(fast);
			let mut whole = Live::new().without_screen().with_mode(super::Mode::Anew);
			for i in 0..=80usize {
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f64 / 64.0], "actions": takes(i)})).unwrap();
				let camera: &[u8] = if watched && i == 0 { br#"[{"at":0,"cframe":[0,0,30,1,0,0,0,1,0,0,0,1],"fov":70}]"# } else { b"[]" };
				let frame = LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, camera, ..Default::default() };
				whole.push(frame).unwrap();
				live.push(frame).unwrap();
				whole.scans = None;
				let (seen, expected) = (births(live.frame().unwrap()), births(whole.frame().unwrap()));
				let same = seen.len() == expected.len() && seen.iter().zip(&expected).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() < 1e-4 && (a.2 - b.2).abs() < 1e-4);
				assert!(same, "fast {fast}, watched {watched}, frame {i}: {seen:?}, not {expected:?}");
				if i == 55 {
					assert_eq!(expected.iter().filter(|birth| birth.0.2 == 55.0 / 64.0).count(), 6);
				}
				if i >= 10 {
					live.forget_before_all((i - 10) as f32 / 64.0);
				}
			}
			assert!(live.remade() > 0);
			let kept = &live.recording().1.actions;
			assert!(!kept.iter().any(|action| action.at < 0.1 && action.set.contains_key("TimeScale")), "the TimeScale of frame 2 is still there");
		}
	}

	/// A Rate that comes late gives a particle's number to one of another frame: it is drawn with the Speed of that frame, not
	/// with that of the particle drawn before.
	#[test]
	fn a_late_live_rate_draws_its_particles_anew() {
		use crate::render::particles;
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 60.0f32).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.4, 0.4)))]);
		let parents = [String::new()];
		for (mode, fast) in RATE_MODES {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let mut drawn: Option<particles::CachedEmitterSlot> = None;
			let mut before: Vec<(u64, f32)> = Vec::new();
			for i in 0..=30usize {
				let actions = match i {
					10 => vec![dust(10, "Speed", 20)],
					16 => vec![dust(4, "Rate", 0), dust(8, "Rate", 60)],
					_ => vec![],
				};
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f64 / 64.0], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				let emitter = &live.frame().unwrap().particles[0];
				let slot = drawn.get_or_insert_with(|| particles::CachedEmitterSlot::new(emitter));
				let (seen, expected) = (slot.simulate_live(emitter), particles::simulate(emitter));
				assert_eq!(seen.len(), expected.len(), "{mode:?}, fast {fast}, frame {i}");
				for particle in &seen {
					let want = expected.iter().find(|want| want.stream == particle.stream).unwrap();
					let same = particle.position.distance(want.position) < 1e-4 && particle.velocity.distance(want.velocity) < 1e-3;
					assert!(same, "{mode:?}, fast {fast}, frame {i}, particle {}: {}, not {}", particle.stream, particle.position, want.position);
				}
				let born: Vec<_> = emitter.births.as_deref().map_or(vec![], |births| births.iter().map(|birth| (birth.stream, birth.at)).collect());
				if i == 16 {
					// (one of before the new Speed has its number taken by one of after it)
					let taken = |stream: u64, at: f32| at > 10.0 / 64.0 && before.iter().any(|&(number, frame)| number == stream && frame < 10.0 / 64.0);
					assert!(born.iter().any(|&(stream, at)| taken(stream, at)), "{born:?} after {before:?}");
				}
				before = born;
			}
		}
	}

	/// With a camera, an emitter that leaves the world between two sweeps: the others' forgotten Rates are counted with their
	/// own view, not with that of the emitter that stood in their place before.
	#[test]
	fn a_forgotten_live_rate_keeps_its_own_view_when_another_emitter_leaves() {
		for fast in [true, false] {
			let hand = |name: &str, emitter: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
				.with_child(InstanceBuilder::new("ParticleEmitter").with_name(emitter).with_property("Rate", 60.0f32).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.4, 0.4)));
			let rate = |i: usize, target: &str, rate: usize| serde_json::json!({"at": i as f64 / 64.0, "target": target, "set": {"Rate": rate}});
			let takes = |i: usize| match i {
				45 => vec![serde_json::json!({"at": 45.0 / 64.0, "target": "Arm.Near", "parent": ""})],
				90 => vec![rate(90, "Arm.Far.Grit", 80)],
				// (behind an action that came before it: resolved anew)
				91 => vec![rate(88, "Arm.Far.Grit", 30)],
				_ if i % 7 == 3 && i < 80 => {
					let near = (i < 45).then(|| rate(i, "Arm.Near.Sand", i * 31 % 200));
					near.into_iter().chain([rate(i, "Arm.Far.Grit", i * 37 % 200)]).collect()
				}
				_ => vec![],
			};
			let camera = |i: usize| if i == 0 { vec![serde_json::json!({"at": 0, "cframe": [0, 0, 30, 1, 0, 0, 0, 1, 0, 0, 0, 1], "fov": 70})] } else { vec![] };
			let mut live = rate_as_resolved_anew(super::Mode::Kept, fast, 130, vec![hand("Near", "Sand"), hand("Far", "Grit")], takes, camera, |i| (i > 20).then(|| (i - 20) as f32 / 64.0));
			assert!(live.remade() > 0);
			assert_eq!(live.frame().unwrap().particles.len(), 2);
		}
	}

	/// A script that sets another Rate in every frame, each a frame late: a step a frame, and what is kept stays bounded.
	#[test]
	fn a_live_rate_set_in_every_frame_stays_cheap() {
		let takes = |i: usize| if i == 0 { vec![] } else { vec![dust(i - 1, "Rate", (40 + i % 50) as u64)] };
		for fast in [true, false] {
			for sweep in [false, true] {
				let live = rate_as_resolved_anew(super::Mode::Kept, fast, 500, vec![], takes, |_| vec![], |i| (sweep && i > 40).then(|| (i - 40) as f32 / 64.0));
				assert_eq!(live.remade(), 0);
				assert!(live.emission_steps <= 1000, "{} steps", live.emission_steps);
				if sweep {
					let [_, states, events] = live.kept.as_ref().unwrap().0.held();
					assert!(states < 60 && events < 60 && live.recording().1.actions.len() < 60, "{states} states, {events} events");
				}
			}
		}
	}

	/// Acceleration, Drag, LockedToPart and Rate set again and again on an emitter whose part moves, at times in a frame that comes
	/// late, with what is behind the window forgotten: a live scene's particles fly as those of a playback of the whole recording.
	#[test]
	fn live_particles_go_on_by_what_moves_them_now() {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust")
				.with_property("Rate", 80.0f32)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.4, 0.4)))]);
		let seen = |scene: &Scene| {
			let emitter = &scene.particles[0];
			let flying: Vec<_> = crate::render::particles::simulate(emitter).iter().map(|particle| (particle.stream, particle.position, particle.velocity)).collect();
			(emitter.flights.as_deref().map_or(0, |flights| flights.len()), flying)
		};
		let t = |i: usize| i as f64 / 64.0;
		let set = |i: usize, name: &str, value: serde_json::Value| serde_json::json!({"at": t(i), "target": "Arm.Dust", "set": {name: value}});
		let mut random = Random(4);
		let mut all: Vec<(usize, serde_json::Value)> = Vec::new();
		// (nothing changes for a while from frame 100 on)
		for i in (0..=200usize).filter(|i| !(100..150).contains(i)) {
			// (a write for the frame before)
			let late = usize::from(i > 0 && random.chance(10));
			if random.chance(12) {
				all.push((i, set(i - late, "Acceleration", serde_json::json!([random.chance(50) as u8 * 40, 0, 25]))));
			}
			if random.chance(8) {
				all.push((i, set(i - late, "Drag", serde_json::json!(random.next() % 4))));
			}
			if random.chance(12) {
				all.push((i, set(i, "LockedToPart", serde_json::json!(random.chance(50)))));
			}
			if random.chance(12) {
				all.push((i, set(i - late, "Rate", serde_json::json!(40 + random.next() % 80))));
			}
		}
		let place = |i: usize| serde_json::json!({"at": t(i), "target": "Arm", "set": {"CFrame": [(i as f64 * 0.3).sin(), i as f64 * 0.1, 0, 0, 0, 1, 0, 1, 0, -1, 0, 0]}});
		let parents = [String::new()];
		let run = |mode: super::Mode, fast: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			(0..=200usize).map(|i| {
				let actions: Vec<_> = all.iter().filter(|(at, _)| *at == i).map(|(_, action)| action.clone()).chain([place(i)]).collect();
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [t(i)], "actions": actions})).unwrap();
				live.push(LiveFrame {
					scene: (i == 0).then_some(bytes.as_slice()),
					parents: if i == 0 { &parents } else { &[] },
					playback: &playback,
					..Default::default()
				}).unwrap();
				let seen = seen(live.frame().unwrap());
				live.forget_before_all(i as f32 / 64.0);
				assert_eq!(live.differed(), 0);
				seen
			}).collect::<Vec<_>>()
		};
		let mut document = load::read_bytes(&bytes).unwrap();
		let whole: Vec<_> = (0..=200usize).map(|i| {
			// (what has come by then)
			let playback = Playback {
				frames: Some((0..=200).map(|i| i as f32 / 64.0).collect()),
				actions: (0..=i).map(place).chain(all.iter().filter(|(at, _)| *at <= i).map(|(_, action)| action.clone())).map(|action| serde_json::from_value(action).unwrap()).collect(),
				..Default::default()
			};
			seen(&crate::scene::playback::drawn_scene(&playback.resolve_at(&document, i as f32 / 64.0).unwrap(), &mut document))
		}).collect();
		assert!(whole.iter().filter(|(flights, _)| *flights > 0).count() > 100 && whole[149].0 == 0);
		for (name, mode, fast) in [("anew", super::Mode::Anew, true), ("both", super::Mode::Check, true), ("kept", super::Mode::Kept, true), ("kept", super::Mode::Kept, false)] {
			for (i, (seen, whole)) in run(mode, fast).iter().zip(&whole).enumerate() {
				assert_eq!(seen, whole, "{name}, fast {fast}, frame {i}");
			}
		}
	}

	/// Sent out on one part, carried along by a second for a while and let go, the emitter back on the first: a live scene keeps
	/// where the second was then, though nothing was born on it.
	#[test]
	fn a_live_flight_keeps_the_part_it_was_locked_to() {
		let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
		let bytes = model(vec![
			part("Arm").with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(5.0, 5.0))),
			part("Cart"),
		]);
		let parents = [String::new(), String::new()];
		let run = |mode: super::Mode, fast: bool, forget: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			(0..=90usize).map(|i| {
				let at = i as f64 / 64.0;
				let mut actions = vec![serde_json::json!({"at": at, "target": "Cart", "set": {"CFrame": [(i as f64 * 0.2).sin() * 5.0, i as f64 * 0.1, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}})];
				match i {
					3 => actions.push(serde_json::json!({"at": at, "target": "Arm.Dust", "emit": 3})),
					10 => actions.push(serde_json::json!({"at": at, "target": "Arm.Dust", "parent": "Cart"})),
					14 | 24 => actions.push(dust(i, "LockedToPart", i == 14)),
					30 => actions.push(serde_json::json!({"at": at, "target": "Arm.Dust", "parent": "Arm"})),
					_ => {}
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [at], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				let seen: Vec<_> = crate::render::particles::simulate(&live.frame().unwrap().particles[0]).iter().map(|particle| (particle.stream, particle.position, particle.velocity)).collect();
				if forget {
					live.forget_before_all(i as f32 / 64.0);
				}
				seen
			}).collect::<Vec<_>>()
		};
		let whole = run(super::Mode::Anew, true, false);
		assert!(whole[90].len() == 3 && whole[90].iter().all(|particle| particle.1.x.abs() > 0.5));
		for (mode, fast) in [(super::Mode::Kept, true), (super::Mode::Kept, false), (super::Mode::Check, true)] {
			for (i, (seen, whole)) in run(mode, fast, true).iter().zip(&whole).enumerate() {
				assert_eq!(seen, whole, "{mode:?}, fast {fast}, frame {i}");
			}
		}
	}

	/// Out of view an emitter's particles still go along with their part while LockedToPart is on, and from when it is off they stay
	/// behind: they have flown on (at a tenth of the time here) when the camera is back, with the sets that moved the part then long
	/// forgotten and the scene resolved anew in between.
	#[test]
	fn a_flight_out_of_view_keeps_its_places_without_its_parts_sets() {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32).with_property("LockedToPart", true)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(20.0, 20.0)))]);
		let parents = [String::new()];
		let time = |i: usize| i as f64 / 8.0;
		let set = |i: usize, name: &str, value: serde_json::Value| serde_json::json!({"at": time(i), "target": "Arm.Dust", "set": {name: value}});
		let moved = |i: usize, x: f64| serde_json::json!({"at": time(i), "target": "Arm", "set": {"CFrame": [x, i as f64 * 0.01, 0, 0, -1, 0, 1, 0, 0, 0, 0, 1]}});
		let run = |mode: super::Mode, fast: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let (mut seen, mut held) = (Vec::new(), Vec::new());
			for i in 0..=500usize {
				let mut actions = vec![moved(i, (i % 5) as f64 * 0.5)];
				match i {
					8 | 10 => actions.push(serde_json::json!({"at": time(i), "target": "Arm.Dust", "emit": 2})),
					12 | 31 => actions.push(set(i, "LockedToPart", false.into())),
					14 => actions.push(set(i, "Acceleration", serde_json::json!([0, 0, 9]))),
					15 => actions.push(serde_json::json!({"at": time(i), "target": "Arm.Dust", "timeScale": 0.1})),
					22 => actions.push(set(i, "LockedToPart", true.into())),
					// (a move that comes a frame late: the scene is resolved anew from the actions kept)
					300 | 482 => actions.insert(0, moved(i - 1, 3.0)),
					_ => {}
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time(i)], "actions": actions})).unwrap();
				let x = if (16..480).contains(&i) { 4000.0 } else { 0.0 };
				let camera = serde_json::to_vec(&serde_json::json!([{"at": time(i), "cframe": [x, 0.0, 40.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "fov": 70.0}])).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, camera: &camera, ..Default::default() }).unwrap();
				let emitter = &live.frame().unwrap().particles[0];
				seen.push(crate::render::particles::simulate(emitter).iter().map(|particle| (particle.stream, particle.age, particle.position, particle.velocity)).collect::<Vec<_>>());
				live.forget_before_all(time(i) as f32 - 0.5);
				held.push(live.playback.actions.len());
			}
			(seen, held)
		};
		let (whole, _) = run(super::Mode::Anew, true);
		assert!(whole[482].len() == 4 && whole[482].iter().all(|particle| (6.0..7.0).contains(&particle.1)), "{:?}", whole[482]);
		for fast in [true, false] {
			let (seen, held) = run(super::Mode::Kept, fast);
			for (i, (seen, whole)) in seen.iter().zip(&whole).enumerate() {
				assert_eq!(seen, whole, "fast {fast}, frame {i}");
			}
			assert!(!fast || held.iter().all(|&held| held < 200) && levels_off(&held, 200..280, 400..480), "{held:?}");
		}
	}

	/// An emitter on a part that moves in every frame, its Acceleration set in every frame and its LockedToPart now and then, with
	/// four particles out as its clock stops at 2 s and goes on at 85 s: `still` with a TimeScale of 0 ("frozen"), or that with the
	/// emitter in a Folder from 5 to 80 s ("gone"). Or it goes on at a tenth ("slow"), with a Drag set now and then, or so with the
	/// camera away ("unseen"), or with the emitter in the Folder ("away") and its Acceleration set to the same again and again. Its
	/// particles in the frames drawn (all, or a few resolved anew), and how many actions, states and events each frame held.
	#[allow(clippy::type_complexity)]
	fn long_still(still: &str, mode: super::Mode, fast: bool) -> (Vec<(usize, Vec<(u64, f32, glam::Vec3, glam::Vec3)>)>, Vec<usize>) {
		let (away, slow) = (still == "away", ["slow", "away", "unseen"].contains(&still));
		let life = if slow { 20.0 } else { 5.0 };
		let bytes = model(vec![
			InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
				.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32).with_property("LockedToPart", true)
					.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(life, life))),
			InstanceBuilder::new("Folder").with_name("Bin"),
		]);
		let parents = [String::new(), String::new()];
		let time = |i: usize| i as f64 / 8.0;
		let set = |i: usize, name: &str, value: serde_json::Value| serde_json::json!({"at": time(i), "target": "Arm.Dust", "set": {name: value}});
		let moved = |i: usize, x: f64| serde_json::json!({"at": time(i), "target": "Arm", "set": {"CFrame": [x, i as f64 * 0.01, 0, 0, -1, 0, 1, 0, 0, 0, 0, 1]}});
		let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
		let (mut seen, mut held) = (Vec::new(), Vec::new());
		for i in 0..=700usize {
			let pull = if away && i >= 30 { [3.0, 0.0, 0.0] } else { [(i % 7) as f64 - 2.0, 0.0, (i % 4) as f64] };
			let mut actions = vec![moved(i, (i % 5) as f64 * 0.5), set(i, "Acceleration", serde_json::json!(pull))];
			match i {
				8 | 10 => actions.push(serde_json::json!({"at": time(i), "target": "Arm.Dust", "emit": 2})),
				// (moves and a set that come a frame late: the first and the last have the scene resolved anew)
				350 | 670 => actions.insert(0, moved(i - 1, 3.0)),
				355 if !away => actions.insert(0, set(i - 1, "Acceleration", serde_json::json!([9, 9, 9]))),
				100 | 300 | 500 | 655 if still == "slow" => actions.push(set(i, "Drag", (i as f64 / 1000.0).into())),
				450 if away => actions.push(set(i, "Drag", 0.2.into())),
				40 if still == "gone" || away => actions.push(serde_json::json!({"at": time(i), "target": "Arm.Dust", "parent": "Bin"})),
				640 if still == "gone" || away => actions.push(serde_json::json!({"at": time(i), "target": "Arm.Dust", "parent": "Arm"})),
				_ => {}
			}
			if [12, 22, 31, 35, 660].contains(&i) || !away && [120, 230, 400, 410].contains(&i) {
				actions.push(set(i, "LockedToPart", [22, 35, 230, 410].contains(&i).into()));
			}
			// (out of view it goes on by the TimeScale it comes back with)
			let back = if still == "unseen" { 685 } else { 680 };
			if i == 16 || i == back {
				actions.push(serde_json::json!({"at": time(i), "target": "Arm.Dust", "timeScale": if i == back { 1.0 } else if slow { 0.1 } else { 0.0 }}));
			}
			let playback = serde_json::to_vec(&serde_json::json!({"frames": [time(i)], "actions": actions})).unwrap();
			let x = if still == "unseen" && (16..680).contains(&i) { 4000.0 } else { 0.0 };
			let camera = serde_json::to_vec(&serde_json::json!([{"at": time(i), "cframe": [x, 0.0, 40.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "fov": 70.0}])).unwrap();
			live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, camera: &camera, ..Default::default() }).unwrap();
			if mode != super::Mode::Anew || [15, 17, 39, 60, 180, 352, 500, 639, 641, 671, 679, 681, 690, 700].contains(&i) {
				let particles = live.frame().unwrap().particles.first().map_or(Vec::new(), |emitter| crate::render::particles::simulate(emitter).iter().map(|particle| (particle.stream, particle.age, particle.position, particle.velocity)).collect());
				seen.push((i, particles));
			}
			live.forget_before_all(time(i) as f32 - 0.5);
			held.push(live.playback.actions.len() + live.kept.as_ref().map_or(0, |(state, ..)| state.held().iter().sum()));
		}
		assert_eq!(live.differed(), 0);
		(seen, held)
	}

	/// [`long_still`]: what a live scene holds stays under a limit, and the particles go on from where the whole recording has them.
	fn long_still_is_kept(still: &str) {
		let (whole, _) = long_still(still, super::Mode::Anew, true);
		assert!(whole.iter().rev().take(4).all(|(_, particles)| particles.len() == 4) && whole[13].1[0].1 > 3.0, "{whole:?}");
		for fast in [true, false] {
			let (seen, held) = long_still(still, super::Mode::Kept, fast);
			for (i, whole) in &whole {
				let seen = &seen[*i].1;
				assert_eq!(seen.len(), whole.len(), "fast {fast}, frame {i}");
				for (seen, whole) in seen.iter().zip(whole) {
					assert!((seen.0, seen.1) == (whole.0, whole.1) && seen.2.distance(whole.2) < 2e-4 && seen.3.distance(whole.3) < 2e-4, "fast {fast}, frame {i}: {seen:?} and not {whole:?}");
				}
			}
			// (256 changes of the two sets, as an action, a state and an event each, and what comes late; without the fast forms every set stays, as ever)
			assert!(!fast || held.iter().all(|&held| held < 1650), "{:?}", held.iter().step_by(50).collect::<Vec<_>>());
		}
	}

	/// Out of view a flight takes no more room however long it lasts and however often what moves it changes.
	#[test]
	fn a_flight_out_of_view_takes_a_limited_room() {
		long_still_is_kept("unseen");
		long_still("unseen", super::Mode::Check, true);
	}

	/// The same at TimeScale 0.
	#[test]
	fn a_frozen_flight_takes_a_limited_room() {
		long_still_is_kept("frozen");
	}

	/// The same at a TimeScale of 0.1, where a particle is out for longer than the longest life of the recording's time.
	#[test]
	fn a_slow_flight_takes_a_limited_room() {
		long_still_is_kept("slow");
	}

	/// The same for an emitter that leaves the scene and comes back after longer than any particle lives.
	#[test]
	fn a_flight_goes_on_when_its_emitter_is_back() {
		long_still_is_kept("gone");
	}

	/// The same with its clock running: a property whose sets from a moment are forgotten has what it had as the emitter left.
	#[test]
	fn a_slow_flight_goes_on_when_its_emitter_is_back() {
		long_still_is_kept("away");
	}

	/// The particles of the first emitter drawn: which each is, its age, place and velocity.
	fn flying(live: &mut Live) -> Vec<(u64, f32, glam::Vec3, glam::Vec3)> {
		live.frame().unwrap().particles.first().map_or(Vec::new(), |emitter| crate::render::particles::simulate(emitter).iter().map(|particle| (particle.stream, particle.age, particle.position, particle.velocity)).collect())
	}

	fn fly_alike(case: &str, seen: &[(u64, f32, glam::Vec3, glam::Vec3)], whole: &[(u64, f32, glam::Vec3, glam::Vec3)]) {
		assert_eq!(seen.len(), whole.len(), "{case}");
		for (seen, whole) in seen.iter().zip(whole) {
			assert!((seen.0, seen.1) == (whole.0, whole.1) && seen.2.distance(whole.2) < 2e-4 && seen.3.distance(whole.3) < 2e-4, "{case}: {seen:?} and not {whole:?}");
		}
	}

	/// An emitter on a still part, and a Folder.
	fn arm_and_bin(life: f32) -> Vec<u8> {
		model(vec![
			InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
				.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32)
					.with_property("Speed", rbx_dom_weak::types::NumberRange::new(10.0, 10.0)).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(life, life))),
			InstanceBuilder::new("Folder").with_name("Bin"),
		])
	}

	/// What moves a particle acts for as long as its emitter's clock ran by each, with hundreds of TimeScales between two changes and
	/// all that is behind forgotten: drawn throughout, in a Folder for a while with changes meanwhile, and with the camera turned away
	/// in every other frame.
	#[test]
	fn a_flight_goes_by_its_clock_however_often_that_changes() {
		let bytes = arm_and_bin(20.0);
		let parents = [String::new(), String::new()];
		let time = |i: usize| i as f64 / 60.0;
		let samples = [200, 251, 300, 400, 551, 553, 600, 640];
		let run = |form: &str, mode: super::Mode, fast: bool| -> Vec<Vec<_>> {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			(0..=640usize).filter_map(|i| {
				let dust = |what: serde_json::Value| {
					let mut action = serde_json::json!({"at": time(i), "target": "Arm.Dust"});
					action.as_object_mut().unwrap().extend(what.as_object().unwrap().clone());
					action
				};
				let mut actions = vec![dust(serde_json::json!({"timeScale": if i % 2 == 0 { 1.0 } else { 0.2 }}))];
				match i {
					60 => actions.push(dust(serde_json::json!({"emit": 2}))),
					240 => actions.push(dust(serde_json::json!({"set": {"Acceleration": [0, 0, 6]}}))),
					288 => actions.push(dust(serde_json::json!({"set": {"Acceleration": [5, 0, 0]}}))),
					420 => actions.push(dust(serde_json::json!({"set": {"Drag": 0.25}}))),
					252 if form == "away" => actions.push(dust(serde_json::json!({"parent": "Bin"}))),
					552 if form == "away" => actions.push(dust(serde_json::json!({"parent": "Arm"}))),
					_ => {}
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time(i)], "actions": actions})).unwrap();
				let x = if form == "turns" && i % 2 == 1 { 4000.0 } else { 0.0 };
				let camera = serde_json::to_vec(&serde_json::json!([{"at": time(i), "cframe": [x, 0.0, 40.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "fov": 70.0}])).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, camera: &camera, ..Default::default() }).unwrap();
				let drawn = (mode != super::Mode::Anew || samples.contains(&i)).then(|| flying(&mut live));
				live.forget_before_all(time(i) as f32 - 0.05);
				drawn.filter(|_| samples.contains(&i))
			}).collect()
		};
		let mut wrong = Vec::new();
		for form in ["drawn", "away", "turns"] {
			let whole = run(form, super::Mode::Anew, true);
			assert_eq!(whole.iter().map(Vec::len).collect::<Vec<_>>(), if form == "away" { [2, 2, 0, 0, 0, 2, 2, 2] } else { [2; 8] }, "{form}");
			for fast in [true, false] {
				for ((seen, whole), i) in run(form, super::Mode::Kept, fast).iter().zip(&whole).zip(samples) {
					let case = format!("{form}, fast {fast}, frame {i}");
					if let Err(error) = std::panic::catch_unwind(|| fly_alike(&case, seen, whole)) {
						wrong.push(error.downcast_ref::<String>().cloned().unwrap_or_default());
					}
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// Out of the view with a negative Drag, by which a velocity grows without end: 300 changes of the Acceleration are forgotten there in one sweep, which
	/// has to do for any TimeScale the emitter comes back with. By most of them a particle would be farther off than any number tells, and by a small one
	/// it is where it is in a scene that forgets nothing.
	#[test]
	fn a_flight_that_grows_goes_by_the_time_scale_its_emitter_comes_back_with() {
		use serde_json::json;
		let does = |at: usize, what: serde_json::Value| set_at(at, at, 8, "Arm.Dust", what);
		// (with a viewer: without one the clock of an emitter in a Folder goes on as it is set there)
		let viewed = [false; 660];
		let mut wrong = Vec::new();
		// (over the 79 s away a velocity grows by up to 2^14 with the first, and 2^28 with the second)
		for (drag, scales) in [(-60.0, [0.0, 0.0005, 0.001, 0.003]), (-7.0, [0.0, 0.001, 0.01, 0.05])] {
			for scale in scales {
				let mut said = vec![does(4, json!({"emit": 3})), does(5, json!({"timeScale": 0.001, "set": {"Drag": drag}})), does(10, json!({"parent": "Bin"})), does(640, json!({"parent": "Arm"}))];
				said.extend((41..=340).map(|i| does(i, json!({"set": {"Acceleration": [(i % 7) * 10, (i % 3) as i32 * 20 - 30, i % 5]}}))));
				said.push(does(640, json!({"timeScale": scale})));
				let whole = particles_of(&arm_and_bin(20.0), 2, (660, 8), &said, &viewed, &[], (super::Mode::Anew, true));
				assert!(whole[639].is_empty() && whole[640..].iter().all(|particles| particles.len() == 3 && particles.iter().all(|particle| particle.position.is_finite())), "{drag}, {scale}: {:?}", whole[640]);
				let seen = particles_of(&arm_and_bin(20.0), 2, (660, 8), &said, &viewed, &[(600, 600, true)], (super::Mode::Kept, true));
				let near = |a: glam::Vec3, b: glam::Vec3| a.distance(b) <= 3e-4 + 3e-5 * b.length();
				let apart = seen.iter().zip(&whole).position(|(seen, whole)| seen.len() != whole.len() || !seen.iter().zip(whole).all(|(a, b)| a.age == b.age && near(a.position, b.position) && near(a.velocity, b.velocity)));
				wrong.extend(apart.map(|i| (drag, scale, i, seen[i].clone(), whole[i].clone())));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// Once 65,536 particles are out no Emit gives any more, and what the emitter had in the frames of those is not kept: with its clock standing still, a
	/// Speed and an Emit in every frame take no more room after 2,000 frames than after 1,000, in the view and in a Folder, with a viewer and without. The
	/// six there was still room for are drawn with their Speeds, and so are those that a Clear leaves room for, though it comes late.
	#[test]
	fn emits_there_is_no_room_for_leave_nothing_behind() {
		use serde_json::json;
		let run = |form: &str, still: usize, back: bool, mode: super::Mode| {
			let does = |at: usize, what: serde_json::Value| set_at(at, at, 16, "Arm.Dust", what);
			let mut said = vec![does(0, json!({"set": {"Lifetime": [1, 3]}})), does(1, json!({"emit": 65_530})), does(3, json!({"timeScale": 0})), does(5, json!({"set": {"Lifetime": [18, 18]}}))];
			if form != "in the view" {
				said.push(does(6, json!({"parent": "Bin"})));
			}
			let end = 10 + still;
			said.extend((10..end).flat_map(|i| [does(i, json!({"set": {"Speed": [i % 7 + 1, i % 7 + 1]}})), does(i, json!({"emit": 1}))]));
			if form == "a late Clear" {
				said.push(set_at(end - 20, end - 24, 16, "Arm.Dust", json!({"clear": true})));
			}
			if back {
				said.extend([does(end, json!({"parent": "Arm"})), does(end + 2, json!({"timeScale": 1})), does(end + 2 + 16 * 21, json!({"emit": 2}))]);
				said.sort_by_key(|said| said.comes);
			}
			let count = if back { end + 2 + 16 * 21 + 5 } else { end };
			let turned = vec![false; if ["with a viewer", "in the view"].contains(&form) { count } else { 0 }];
			let sweeps: Vec<_> = (8..count).map(|i| (i, i - 8, true)).collect();
			let (seen, live) = scene_told(&arm_and_bin(20.0), 2, (count, 16), &said, &turned, &sweeps, (mode, true));
			// (the calls themselves are kept, as something late can make room for them)
			let sets = live.playback.actions.iter().filter(|action| action.emit.is_none()).count();
			(seen, sets + live.kept.as_ref().map_or(0, |(state, ..)| state.held().iter().sum::<usize>()))
		};
		let mut wrong = Vec::new();
		for form in ["in a Folder", "with a viewer", "in the view"] {
			let held = [1000, 2000].map(|still| run(form, still, false, super::Mode::Kept).1);
			if held[1] > held[0] + 50 || held[1] > 1500 {
				wrong.push(format!("{form} holds {held:?}"));
			}
		}
		for form in ["in a Folder", "with a viewer", "a late Clear"] {
			let (seen, whole) = (run(form, 350, true, super::Mode::Kept).0, run(form, 350, true, super::Mode::Anew).0);
			let drawn = [362 + 16 * 4, 362 + 16 * 21 + 3].map(|i| whole[i].len());
			assert_eq!(drawn, if form == "a late Clear" { [23, 2] } else { [6, 2] }, "{form}");
			wrong.extend(first_apart(&seen, &whole).map(|apart| format!("{form}: {apart:?}")));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A frame from before the change up to which an emitter's flights are folded: its particles are where they were then, and where
	/// they were going once the recording is there again.
	#[test]
	fn a_flight_goes_back_with_the_recording() {
		let bytes = arm_and_bin(20.0);
		let parents = [String::new(), String::new()];
		let time = |i: usize| i as f64 / 8.0;
		let run = |mode: super::Mode| -> Vec<Vec<_>> {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(true);
			(0..=70usize).map(|i| {
				let at = if i == 60 { time(30) + 0.03 } else { time(i) };
				let mut actions = Vec::new();
				if i < 58 {
					actions.push(serde_json::json!({"at": at, "target": "Arm.Dust", "set": {"Acceleration": [(i % 7) as f64 - 2.0, 0, (i % 4) as f64]}}));
				}
				if [8, 20].contains(&i) {
					actions.push(serde_json::json!({"at": at, "target": "Arm.Dust", "emit": 2}));
				}
				if [40, 48].contains(&i) {
					actions.push(serde_json::json!({"at": at, "target": "Arm.Dust", "parent": if i == 40 { "Bin" } else { "Arm" }}));
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [at], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				flying(&mut live)
			}).collect()
		};
		let (whole, seen) = (run(super::Mode::Anew), run(super::Mode::Kept));
		assert_eq!([39, 45, 59, 60, 61, 70].map(|i| whole[i].len()), [4, 0, 4, 4, 4, 4]);
		assert!((whole[60][0].1 - whole[30][0].1 - 0.03).abs() < 1e-4, "{:?} after {:?}", whole[60][0], whole[30][0]);
		for (i, (seen, whole)) in seen.iter().zip(&whole).enumerate() {
			fly_alike(&format!("frame {i}"), seen, whole);
		}
	}

	/// What a live scene keeps of an emitter that isn't drawn, it keeps for as long as its particles can be there again: one in a
	/// Folder's stays, one out of the world's doesn't, whatever of it was kept.
	#[test]
	fn an_emitter_out_of_the_world_leaves_no_births_behind() {
		let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32)
			.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(5.0, 5.0)));
		let names = ["Pulled", "Aged", "Moved", "Binned"];
		let bytes = model(vec![InstanceBuilder::new("Model").with_name("World").with_children(names.map(part)), InstanceBuilder::new("Folder").with_name("Bin")]);
		let parents = [String::new(), String::new()];
		let time = |i: usize| i as f64 / 16.0;
		let run = |mode: super::Mode, fast: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			(0..=360usize).map(|i| {
				let mut actions = Vec::new();
				let mut act = |target: String, what: serde_json::Value| {
					let mut action = serde_json::json!({"at": time(i), "target": target});
					action.as_object_mut().unwrap().extend(what.as_object().unwrap().clone());
					actions.push(action);
				};
				for name in names {
					let (part, dust) = (format!("World.{name}"), format!("World.{name}.Dust"));
					if i < 12 {
						match name {
							"Aged" => act(dust.clone(), serde_json::json!({"set": {"Speed": [i, i]}})),
							"Moved" => act(part.clone(), serde_json::json!({"set": {"CFrame": [i, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}})),
							_ => act(dust.clone(), serde_json::json!({"set": {"Acceleration": [i, 0, 0]}})),
						}
					}
					if [4, 8, 40].contains(&i) {
						act(dust.clone(), serde_json::json!({"emit": 2}));
					}
					match (i, name) {
						(14, "Binned") => act(dust, serde_json::json!({"parent": "Bin"})),
						(14, _) => act(part, serde_json::json!({"parent": ""})),
						(30, "Pulled") => act(part, serde_json::json!({"parent": "World"})),
						_ => {}
					}
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time(i)], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				let births: Vec<_> = live.frame().unwrap().particles.iter().map(|emitter| emitter.births.as_ref().map_or(0, |births| births.len())).collect();
				(births, live.kept.as_ref().map_or(0, |(state, ..)| state.parked()))
			}).collect::<Vec<_>>()
		};
		let whole = run(super::Mode::Anew, true);
		for fast in [true, false] {
			let seen = run(super::Mode::Kept, fast);
			for (i, (seen, whole)) in seen.iter().zip(&whole).enumerate() {
				assert_eq!(seen.0, whole.0, "fast {fast}, frame {i}");
			}
			let parked = seen.iter().map(|seen| seen.1).collect::<Vec<_>>();
			// (nothing is set aside where each frame's history is worked out again)
			// (and nothing once they are older than any particle gets)
			assert_eq!([13, 16, 29, 50, 360].map(|i| parked[i]), if fast { [0, 1, 1, 1, 0] } else { [0; 5] }, "fast {fast}: {parked:?}");
		}
	}

	/// The same for one that is back after a second, its clock running and what moves its particles changing all along: those out from
	/// several frames, the last of them the one before its last change drawn, are where the whole recording has them in every frame
	/// until they are gone, and so are those emitted after it is back. On a part that moves and turns all the time, and with all that
	/// is behind forgotten on one that stands.
	#[test]
	fn a_flight_goes_on_when_its_emitter_is_back_at_once() {
		let turned = Matrix3::new(Vector3::new(0.0, -1.0, 0.0), Vector3::new(1.0, 0.0, 0.0), Vector3::new(0.0, 0.0, 1.0));
		let bytes = model(vec![
			InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), turned)).with_property("Velocity", Vector3::new(0.0, 0.0, 2.0))
				.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32).with_property("LockedToPart", true).with_property("VelocityInheritance", 1.0f32)
					.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(5.0, 5.0)).with_property("Speed", rbx_dom_weak::types::NumberRange::new(3.0, 3.0))),
			InstanceBuilder::new("Folder").with_name("Bin"),
		]);
		let parents = [String::new(), String::new()];
		let time = |i: usize| i as f64 / 16.0;
		let run = |mode: super::Mode, fast: bool, moves: bool, forgets: bool| -> Vec<Vec<_>> {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let seen = (0..=140usize).map(|i| {
				let set = |name: &str, value: serde_json::Value| serde_json::json!({"at": time(i), "target": "Arm.Dust", "set": {name: value}});
				let mut actions = vec![set("Acceleration", serde_json::json!([(i % 7) as f64 - 2.0, 0, (i % 4) as f64]))];
				if moves {
					let (sin, cos) = (i as f64 * 0.1).sin_cos();
					actions.push(serde_json::json!({"at": time(i), "target": "Arm", "set": {"CFrame": [(i % 5) as f64 * 0.5, i as f64 * 0.01, 0, cos, -sin, 0, sin, cos, 0, 0, 0, 1]}}));
				}
				if [4, 6, 9, 13, 18, 40].contains(&i) {
					actions.push(serde_json::json!({"at": time(i), "target": "Arm.Dust", "emit": 2}));
				}
				if [11, 14, 19, 28, 60].contains(&i) {
					actions.push(set("LockedToPart", [14, 28].contains(&i).into()));
				}
				if i == 20 || i == 36 {
					actions.push(serde_json::json!({"at": time(i), "target": "Arm.Dust", "parent": if i == 20 { "Bin" } else { "Arm" }}));
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time(i)], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				let seen = live.frame().unwrap().particles.first().map_or(Vec::new(), |emitter| crate::render::particles::simulate(emitter).iter().map(|particle| (particle.stream, particle.age, particle.position, particle.velocity)).collect());
				if forgets {
					live.forget_before_all(time(i) as f32);
				}
				seen
			}).collect();
			assert_eq!(live.differed(), 0);
			seen
		};
		for (moves, forgets) in [(true, false), (false, true)] {
			let whole = run(super::Mode::Anew, true, moves, false);
			assert_eq!([19, 20, 36, 45, 97, 110, 122].map(|i| whole[i].len()), [10, 0, 10, 12, 4, 2, 0]);
			for (mode, fast) in [(super::Mode::Kept, true), (super::Mode::Kept, false), (super::Mode::Check, true)] {
				for (i, (seen, whole)) in run(mode, fast, moves, forgets).iter().zip(&whole).enumerate() {
					assert_eq!(seen.len(), whole.len(), "{mode:?}, fast {fast}, moves {moves}, frame {i}");
					for (seen, whole) in seen.iter().zip(whole) {
						assert!((seen.0, seen.1) == (whole.0, whole.1) && seen.2.distance(whole.2) < 2e-4 && seen.3.distance(whole.3) < 2e-4, "{mode:?}, fast {fast}, moves {moves}, frame {i}: {seen:?} and not {whole:?}");
					}
				}
			}
		}
	}

	/// Particles whose emitter is in a Folder for a while leave from where they were born, at the Speed they were emitted with, once it is
	/// back, though all that is behind is forgotten in every frame, at once or a slice of it: on a part that sets or Motion move, on an attachment of it, and
	/// after longer than any particle lives with their clock standing still; by Emits and by Rate alone, the Speed set in every frame or once
	/// while they are away; with the resolution made anew in the frame it leaves in ("anew"), and with an Emit in the Folder after a Clear
	/// there ("clear") or none before ("empty"), both with another EmissionDirection just for that one. A key moves them that comes long after
	/// them: while they are away ("late") or once they are back ("after", with the resolution made anew before it), and there the Rotation is
	/// set in every frame too. So it does where its LockedToPart changes ("held"), and where all that was forgotten is what nothing out was
	/// emitted with ("late", "held" and "after" "once": one sweep in frame 2, and a Speed that comes late for frame 4). In "held" the Speed for
	/// frame 4 and the last LockedToPart come late too, while they are away. Also particles
	/// never drawn before it is back: of a Rate first set in the Folder ("later"), of one that goes on there until the clock stops ("stops") and
	/// of an emitter that was in it from the start ("new"). And with the Acceleration set twice there before the clock stops ("pulled"), and
	/// with a viewer ("viewer"). A sweep in slices works out what they read only every sixteenth frame.
	#[test]
	fn particles_keep_their_places_while_their_emitter_is_in_a_folder() {
		let dust = || InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 12.0f32).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(3.0, 3.0));
		let run = |form: &str, back: usize, mode: super::Mode, fast: bool, slices: bool| -> Vec<Vec<_>> {
			let arm = InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
			let bin = InstanceBuilder::new("Folder").with_name("Bin");
			let (arm, bin, home) = match form {
				"tip" => (arm.with_child(InstanceBuilder::new("Attachment").with_name("Tip").with_child(dust())), bin, "Arm.Tip"),
				"later" => (arm.with_child(dust().with_property("Rate", 0.0f32)), bin, "Arm"),
				"new" => (arm, bin.with_child(dust()), "Arm"),
				_ => (arm.with_child(dust()), bin, "Arm"),
			};
			let target = if form == "new" { "Bin.Dust".into() } else { format!("{home}.Dust") };
			let bytes = model(vec![arm, bin]);
			let parents = [String::new(), String::new()];
			let time = |i: usize| i as f64 / 16.0;
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let (mut remade, mut sweeps) = (0, 0);
			let (form, once) = form.strip_suffix(" once").map_or((form, false), |form| (form, true));
			let seen = (0..=back + 60).map(|i| {
				let act = |what: serde_json::Value| {
					let mut action = serde_json::json!({"at": time(i), "target": target});
					action.as_object_mut().unwrap().extend(what.as_object().unwrap().clone());
					action
				};
				let place = serde_json::json!([i, i % 5, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]);
				// ("speed": set once, while its emitter is away)
				let speed = match form {
					"speed" => (i == 25).then_some(9),
					"clear" | "empty" => [(24, 9), (26, 12)].into_iter().find(|&(at, _)| at == i).map(|(_, speed)| speed),
					_ if (once || form == "held") && i == 4 => None,
					_ => Some(i % 7 + 1),
				};
				let mut actions: Vec<_> = speed.into_iter().map(|speed| act(serde_json::json!({"set": {"Speed": [speed, speed]}}))).collect();
				let mut motion = Vec::new();
				if ["late", "held", "after"].contains(&form) {
					actions.push(act(serde_json::json!({"set": {"Rotation": [i % 9, i % 9]}})));
					if form == "held" && let Some(&(_, from)) = [(0, 0), (10, 10), (25, 16)].iter().find(|&&(at, _)| at == i) {
						actions.push(serde_json::json!({"at": time(from), "target": target, "set": {"LockedToPart": from != 10}}));
					}
					if (once || form == "held") && i == 25 {
						actions.push(serde_json::json!({"at": time(4), "target": target, "set": {"Speed": [15, 15]}}));
					}
					if form == "after" && i == back + 4 {
						actions.push(serde_json::json!({"at": time(i), "target": "Lighting", "set": {"Brightness": 1.5}}));
					}
					let late = if form == "after" { back + 8 } else { 40 };
					let x = if i == 0 { Some(0) } else { (i == late).then_some(late) };
					motion.extend(x.map(|x| serde_json::json!({"target": "Arm", "keys": [{"at": time(i), "cframe": [x, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}]})));
				} else if form == "keys" {
					motion.push(serde_json::json!({"target": "Arm", "keys": [{"at": time(i), "cframe": place}]}));
				} else {
					actions.push(serde_json::json!({"at": time(i), "target": "Arm", "set": {"CFrame": place}}));
				}
				if form == "anew" {
					actions.push(act(serde_json::json!({"set": {"Acceleration": [i % 3, 0, i % 4]}})));
					if i == 20 {
						actions.push(serde_json::json!({"at": time(i), "target": "Lighting", "set": {"Brightness": 1.5}}));
					}
				}
				if ["clear", "empty"].contains(&form) {
					match i {
						0 => actions.push(act(serde_json::json!({"set": {"Rate": 0, "EmissionDirection": 1}}))),
						22 if form == "clear" => actions.push(act(serde_json::json!({"clear": true}))),
						24 => actions.push(act(serde_json::json!({"emit": 8, "set": {"EmissionDirection": 0}}))),
						26 => actions.push(act(serde_json::json!({"set": {"EmissionDirection": 1}}))),
						_ => {}
					}
				}
				if form == "later" && i == 24 {
					actions.push(act(serde_json::json!({"set": {"Rate": 40}})));
				}
				if form == "pulled" && [22, 25].contains(&i) {
					actions.push(act(serde_json::json!({"set": {"Acceleration": if i == 22 { [40, 0, 0] } else { [0, 8, 0] }}})));
				}
				match i {
					4 | 13 if !["rate", "empty", "later", "stops", "new", "viewer"].contains(&form) => actions.push(act(serde_json::json!({"emit": 2}))),
					_ if back > 100 && i == if ["later", "stops", "new", "pulled"].contains(&form) { 30 } else { 18 } => actions.push(act(serde_json::json!({"timeScale": 0.0}))),
					20 if form != "new" => actions.push(act(serde_json::json!({"parent": "Bin"}))),
					_ if i == back => actions.push(act(serde_json::json!({"parent": home}))),
					_ if i == back + 2 && back > 100 => actions.push(act(serde_json::json!({"timeScale": 1.0}))),
					_ => {}
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time(i)], "motion": motion, "actions": actions})).unwrap();
				let camera = if form == "viewer" { serde_json::to_vec(&serde_json::json!([{"at": time(i), "cframe": [0, 0, 400, 1, 0, 0, 0, 1, 0, 0, 0, 1], "fov": 70.0}])).unwrap() } else { Vec::new() };
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, camera: &camera, ..Default::default() }).unwrap();
				let seen = flying(&mut live);
				if mode != super::Mode::Anew && once {
					if i == 2 {
						let forgot = live.forget_before_all(time(i) as f32);
						assert!(forgot.states > 0 && forgot.keys == 0 && forgot.track_keys == 0, "{forgot:?}");
					}
				} else if mode != super::Mode::Anew {
					if slices {
						live.forget_before(time(i) as f32);
					} else {
						live.forget_before_all(time(i) as f32);
					}
					let begun = live.kept.as_ref().unwrap().0.sweeps();
					// (from after what comes late in "held", which has the scene resolved anew)
					if i == 26 {
						sweeps = begun;
					} else if i == back - 1 {
						let frames = back - 1 - 26;
						assert!(if slices { (frames / 16..=frames / 16 + 1).contains(&(begun - sweeps)) } else { begun - sweeps == frames }, "{form}, back at {back}: {} sweeps in {frames} frames", begun - sweeps);
					}
				}
				if i == 19 {
					remade = live.remade();
				} else if (i == 20 && form == "anew" || i == back + 4 && form == "after") && mode != super::Mode::Anew {
					assert!(live.remade() > remade, "resolved anew");
				}
				seen
			}).collect();
			assert_eq!(live.differed(), 0);
			seen
		};
		let mut wrong = Vec::new();
		for (form, back) in [("sets", 36), ("keys", 36), ("tip", 36), ("rate", 36), ("speed", 36), ("clear", 36), ("empty", 36), ("anew", 36), ("rate", 90), ("sets", 370), ("keys", 370), ("rate", 370), ("anew", 370),
			("late", 370), ("late once", 370), ("held", 36), ("held", 370), ("held once", 36), ("held once", 370), ("after", 36), ("after", 370), ("after once", 370),
			("empty", 370), ("clear", 370), ("later", 36), ("later", 370), ("stops", 370), ("new", 36), ("new", 370), ("pulled", 36), ("pulled", 370), ("viewer", 36), ("viewer", 370)] {
			let whole = run(form, back, super::Mode::Anew, true, false);
			assert!((whole[19].len() >= 8 || ["clear", "empty", "later", "new"].contains(&form)) && whole[back].len() >= 8, "{form}, back at {back}: {} and {}", whole[19].len(), whole[back].len());
			for (fast, slices) in [(true, false), (false, false), (true, true), (false, true)] {
				for (i, (seen, whole)) in run(form, back, super::Mode::Kept, fast, slices).iter().zip(&whole).enumerate() {
					let case = format!("{form}, back at {back}, fast {fast}, in slices {slices}, frame {i}");
					if let Err(error) = std::panic::catch_unwind(|| fly_alike(&case, seen, whole)) {
						wrong.push(error.downcast_ref::<String>().cloned().unwrap_or_default());
						break;
					}
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// An emitter that waits in a Folder for a thousand frames or for two thousand, with something of it set in each: what a live scene holds in the end is
	/// no more after two thousand, and back under its part its particles are where a scene that forgets nothing has them. In "locked" its clock stands
	/// still and its LockedToPart goes on and off while the part over the Folder moves. In "slow" the clock goes on at a fiftieth and the Drag changes too,
	/// with the file's Acceleration. In "stops" the file's Rate goes on for ten frames in the Folder until the clock stops, and the Speed changes; in "full" too, after 390
	/// frames at the highest Rate there is, with as many particles out as there can be: none lives longer than 20 seconds. Of those it draws the oldest 4,096
	/// and has the sets of the others as well, and its LockedToPart changes too. In "waits"
	/// there is a viewer, so an Emit() of each frame waits until the emitter is back and has the Speed of then, whatever it was at the call.
	#[test]
	fn an_emitter_waits_in_a_folder_in_a_limited_room() {
		use serde_json::json;
		let run = |form: &str, away: usize, mode: super::Mode, slices: bool| -> (Vec<Vec<_>>, usize) {
			let (stops, life, leaves) = (["stops", "full"].contains(&form), if form == "full" { 30.0 } else { 5.0 }, if form == "full" { 390 } else { 20 });
			let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
			let bytes = model(vec![
				part("Arm").with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", match form { "stops" => 12.0f32, "full" => 400.0, _ => 0.0 })
					.with_property("Acceleration", Vector3::new(0.0, -4.0, 0.0)).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(life, life))),
				part("Cart").with_child(InstanceBuilder::new("Folder").with_name("Bin")),
			]);
			let parents = [String::new(), String::new()];
			let time = |i: usize| i as f64 / 16.0;
			let back = leaves + away;
			let samples = [leaves - 1, back, back + 1, back + 5, back + 14, back + 20];
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(true);
			let (mut seen, mut most) = (Vec::new(), 0);
			for i in 0..=back + 20 {
				let camera = if form == "waits" { serde_json::to_vec(&json!([{"at": time(i), "cframe": [0, 0, 60, 1, 0, 0, 0, 1, 0, 0, 0, 1], "fov": 70}])).unwrap() } else { Vec::new() };
				let act = |what: serde_json::Value| {
					let mut action = json!({"at": time(i), "target": "Arm.Dust"});
					action.as_object_mut().unwrap().extend(what.as_object().unwrap().clone());
					action
				};
				let mut actions = vec![json!({"at": time(i), "target": "Cart", "set": {"CFrame": [i % 7, i as f64 * 0.001, 0, 0, -1, 0, 1, 0, 0, 0, 0, 1]}})];
				match form {
					_ if stops => {
						actions.push(act(json!({"set": {"Speed": [i % 7 + 1, i % 7 + 1]}})));
						if form == "full" && (leaves + 1..back).contains(&i) {
							actions.push(act(json!({"set": {"LockedToPart": i % 2 == 0}})));
						}
					}
					"waits" if (leaves + 1..back).contains(&i) => actions.extend([act(json!({"set": {"Speed": [i % 7 + 1, i % 7 + 1]}})), act(json!({"emit": 1}))]),
					_ if (leaves + 1..back).contains(&i) => {
						actions.push(act(json!({"set": {"LockedToPart": i % 2 == 0}})));
						if form == "slow" {
							actions.push(act(json!({"set": {"Drag": (i % 4) as f64 * 0.5}})));
						}
					}
					_ => {}
				}
				match i {
					4 | 13 if !stops => actions.push(act(json!({"emit": 2}))),
					_ if i == if stops { leaves + 10 } else { 18 } => actions.push(act(json!({"timeScale": if ["slow", "waits"].contains(&form) { 0.02 } else { 0.0 }}))),
					_ if i == leaves => actions.push(act(json!({"parent": "Cart.Bin"}))),
					_ if i == back => actions.push(act(json!({"parent": "Arm"}))),
					_ if i == back + 2 => actions.push(act(json!({"timeScale": 1.0}))),
					_ => {}
				}
				let playback = serde_json::to_vec(&json!({"frames": [time(i)], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, camera: &camera, ..Default::default() }).unwrap();
				if mode == super::Mode::Anew {
					seen.extend(samples.contains(&i).then(|| flying(&mut live)));
					continue;
				}
				let drawn = flying(&mut live);
				seen.extend(samples.contains(&i).then_some(drawn));
				if slices { live.forget_before(time(i) as f32) } else { live.forget_before_all(time(i) as f32) };
				if (back - 400..back).contains(&i) {
					most = most.max(live.playback.actions.len() + live.kept.as_ref().unwrap().0.held().iter().sum::<usize>());
				}
			}
			assert_eq!(live.differed(), 0);
			(seen, most)
		};
		let mut wrong = Vec::new();
		for form in ["locked", "slow", "stops", "full", "waits"] {
			let mut held = Vec::new();
			for away in [1000, 2000] {
				let (whole, _) = run(form, away, super::Mode::Anew, false);
				assert!(whole.len() == 6 && whole.iter().all(|particles| particles.len() >= if form == "stops" { 12 } else { 4 }), "{form}: {whole:?}");
				for slices in [false, true] {
					let (seen, most) = run(form, away, super::Mode::Kept, slices);
					held.push(most);
					for (at, (seen, whole)) in seen.iter().zip(&whole).enumerate() {
						let case = format!("{form}, {away} frames away, in slices {slices}, sample {at}");
						if let Err(error) = std::panic::catch_unwind(|| fly_alike(&case, seen, whole)) {
							wrong.push(error.downcast_ref::<String>().cloned().unwrap_or_default());
						}
					}
				}
			}
			// (what the last 20 seconds take, and what a sweep in slices leaves for later)
			if held[2] > held[0] + 50 || held[3] * 5 > held[1] * 6 {
				wrong.push(format!("{form} holds {held:?}"));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// An emitter draws its oldest 4,096 particles, and those after them once others are gone. The Accelerations since they were emitted count for
	/// them then, also where a scene has forgotten its old steps: with none of the ones it draws alive any more ("short lived"), or only a later one
	/// of an Emit ("an Emit"), and with it in a Folder for longer than those can live ("away"), where the changes of the time before were summed up,
	/// also as another Emit comes late in the step it goes there in ("a late Emit"), with all it draws almost as old as a particle can get and
	/// slices of a sweep that go by an answer of before ("an old Emit").
	#[test]
	fn particles_there_is_no_room_for_yet_keep_what_moves_them() {
		use serde_json::json;
		let does = |at: usize, what: serde_json::Value| set_at(at, at, 16, "Arm.Dust", what);
		let short = vec![does(172, json!({"set": {"Lifetime": [20, 20]}})), does(190, json!({"enabled": false})), does(200, json!({"set": {"Acceleration": [40, 0, 0]}})),
			does(210, json!({"set": {"Acceleration": [0, 0, 40]}})), does(220, json!({"set": {"Acceleration": [0, 9, 0]}})), does(230, json!({"timeScale": 0})), does(700, json!({"timeScale": 1}))];
		let mut away = vec![does(200, json!({"enabled": false, "timeScale": 0.5})), does(470, json!({"timeScale": 0})), does(810, json!({"parent": "Bin"})), does(812, json!({"timeScale": 1})), does(985, json!({"parent": "Arm"}))];
		away.extend((202..470).map(|i| does(i, json!({"set": {"Acceleration": [if i < 216 { 400 } else { 10 } + i % 2 * 10, 0, 0]}}))));
		let mut wrong = Vec::new();
		let more = |said: &[_], one| {
			let mut said = said.to_vec();
			said.push(one);
			said.sort_by_key(|said: &Said| said.comes);
			said
		};
		let emit = |comes: usize, at: usize| set_at(comes, at, 16, "Arm.Dust", json!({"emit": 1}));
		let (burst, late) = (more(&short, emit(225, 225)), more(&away, emit(810, 480)));
		let mut cases = vec![("short lived".to_owned(), 0.2, 870, short, true), ("an Emit".to_owned(), 0.2, 870, burst, true), ("away".to_owned(), 20.0, 990, away, true), ("a late Emit".to_owned(), 20.0, 990, late, true)];
		// (an Emit takes room for good: of the Rate only the few oldest are drawn)
		for leaves in 1080..1096 {
			let mut old = vec![does(1, json!({"emit": 3950})), does(200, json!({"enabled": false, "timeScale": 0.25})), does(740, json!({"timeScale": 0})), does(leaves, json!({"parent": "Bin"})),
				does(leaves + 2, json!({"timeScale": 1})), does(leaves + 175, json!({"parent": "Arm"}))];
			old.extend((202..740).map(|i| does(i, json!({"set": {"Acceleration": [if i < 216 { 400 } else { 10 } + i % 2 * 10, 0, 0]}}))));
			cases.push((format!("an old Emit, away from {leaves} on"), 20.0, leaves + 180, more(&old, emit(leaves, 750)), false));
		}
		for (case, life, count, said, eager) in cases {
			let bytes = arm_with_rate(400.0, life);
			let whole = particles_of(&bytes, 3, (count, 16), &said, &[], &[], (super::Mode::Anew, true));
			assert!(whole[count - 4].len() > 100, "{case}: {}", whole[count - 4].len());
			let sweeps: Vec<_> = (0..count).map(|i| (i, i, eager)).collect();
			let apart = first_apart(&particles_of(&bytes, 3, (count, 16), &said, &[], &sweeps, (super::Mode::Kept, true)), &whole);
			wrong.extend(apart.map(|apart| (case, apart)));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// What is kept of an emitter that isn't drawn goes with the last particle that can be there again: once they have grown old, and where what ended
	/// them comes late, in the step it leaves in: a Clear for five frames before that step, and its own leaving of the world, two frames before.
	#[test]
	fn an_emitter_that_left_keeps_nothing_once_its_particles_are_gone() {
		use serde_json::json;
		let does = |at: usize, what: serde_json::Value| set_at(at, at, 16, "Arm.Dust", what);
		let still = vec![does(40, json!({"enabled": false})), does(50, json!({"timeScale": 0})), does(60, json!({"parent": "Bin"}))];
		let mut cleared = still.clone();
		cleared.push(set_at(60, 55, 16, "Arm.Dust", json!({"clear": true})));
		let old = vec![does(40, json!({"enabled": false})), does(60, json!({"parent": "Bin"}))];
		let gone = vec![does(50, json!({"timeScale": 0.5})), set_at(62, 60, 16, "Arm.Dust", json!({"parent": ""}))];
		let mut stopped = gone.clone();
		stopped.push(does(62, json!({"timeScale": 0})));
		let bytes = arm_with_rate(40.0, 5.0);
		let mut held = Vec::new();
		for (case, said, kept) in [("away", still, 1), ("grown old", old, 0), ("a late Clear", cleared, 0), ("out of the world", gone, 0), ("out of the world, its clock still", stopped, 0)] {
			let whole = particles_of(&bytes, 3, (150, 16), &said, &[], &[], (super::Mode::Anew, true));
			assert!(whole[59].len() > 50 && whole[149].is_empty(), "{case}: {} and {}", whole[59].len(), whole[149].len());
			for eager in [true, false] {
				let sweeps: Vec<_> = (8..150).map(|i| (i, i - 8, eager)).collect();
				let (seen, live) = scene_told(&bytes, 3, (150, 16), &said, &[], &sweeps, (super::Mode::Kept, true));
				assert_eq!(first_apart(&seen, &whole), None, "{case}");
				held.push((case, eager, live.kept.as_ref().unwrap().0.parked(), kept));
			}
		}
		assert!(held.iter().all(|held| held.2 == held.3), "{held:?}");
	}

	/// What a playback says, and the frame it comes in: a key of a target's Motion, an action or a late key of the camera ([`camera_at`]).
	#[derive(Clone, Debug)]
	struct Said {
		comes: usize,
		key: bool,
		what: serde_json::Value,
	}

	/// The particles of the first emitter of `bytes` in each of `count` frames, `rate` a second, of a scene that is told `said` and forgets by `sweeps`:
	/// in which frame, all before which one, and whether at once. In the frames `turned` marks the camera is farther off than any particle can fly.
	fn particles_of(bytes: &[u8], roots: usize, times: (usize, usize), said: &[Said], turned: &[bool], sweeps: &[(usize, usize, bool)], how: (super::Mode, bool)) -> Vec<Vec<crate::render::particles::Particle>> {
		scene_told(bytes, roots, times, said, turned, sweeps, how).0
	}

	/// [`particles_of`], and the scene at the end.
	fn scene_told(bytes: &[u8], roots: usize, times: (usize, usize), said: &[Said], turned: &[bool], sweeps: &[(usize, usize, bool)], (mode, fast): (super::Mode, bool)) -> (Vec<Vec<crate::render::particles::Particle>>, Live) {
		scene_told_in(Live::new().without_screen().with_mode(mode).with_history_fast(fast), bytes, roots, times, said, turned, sweeps)
	}

	/// [`scene_told`], of a `live` scene that was told nothing yet.
	fn scene_told_in(mut live: Live, bytes: &[u8], roots: usize, (count, rate): (usize, usize), said: &[Said], turned: &[bool], sweeps: &[(usize, usize, bool)]) -> (Vec<Vec<crate::render::particles::Particle>>, Live) {
		let (mode, parents) = (live.mode, vec![String::new(); roots]);
		let seen = (0..count).map(|i| {
			let now = |key: bool| said.iter().filter(move |said| said.comes == i && said.key == key).map(|said| &said.what).collect::<Vec<_>>();
			let (late, actions): (Vec<_>, Vec<_>) = now(false).into_iter().partition(|what| what.get("cframe").is_some());
			let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f64 / rate as f64], "motion": now(true), "actions": actions})).unwrap();
			let camera = turned.get(i).map_or(Vec::new(), |&turned| {
				let now = camera_at(i, i, rate, turned).what;
				serde_json::to_vec(&late.into_iter().chain([&now]).collect::<Vec<_>>()).unwrap()
			});
			live.push(LiveFrame { scene: (i == 0).then_some(bytes), parents: if i == 0 { &parents } else { &[] }, playback: &playback, camera: &camera, ..Default::default() }).unwrap();
			if mode == super::Mode::Anew {
				// (each frame from the first one on, with nothing worked out before)
				live.scans = None;
			}
			// (the whole walk: an instance is taken as it was once it is under another part than the file has it under, and set again there)
			live.reuse = None;
			let seen = live.frame().unwrap().particles.first().map_or(Vec::new(), crate::render::particles::simulate);
			for &(_, cut, eager) in sweeps.iter().filter(|sweep| sweep.0 == i && mode != super::Mode::Anew) {
				let cut = cut as f32 / rate as f32;
				if eager { live.forget_before_all(cut) } else { live.forget_before(cut) };
			}
			seen
		}).collect();
		assert_eq!(live.differed(), 0);
		(seen, live)
	}

	/// The first frame `seen` differs from `whole` in, and how.
	fn first_apart(seen: &[Vec<crate::render::particles::Particle>], whole: &[Vec<crate::render::particles::Particle>]) -> Option<(usize, String)> {
		seen.iter().zip(whole).enumerate().find_map(|(i, (seen, whole))| {
			if seen.len() != whole.len() {
				return Some((i, format!("{} particles and not {}", seen.len(), whole.len())));
			}
			let near = |a: glam::Vec3, b: glam::Vec3| a.distance(b) <= 3e-4 + 3e-6 * b.length();
			seen.iter().zip(whole).find(|(a, b)| (a.stream, a.age, a.lifetime, a.size) != (b.stream, b.age, b.lifetime, b.size) || !near(a.position, b.position) || !near(a.velocity, b.velocity) || (a.rotation - b.rotation).abs() > 1e-2)
				.map(|(a, b)| (i, format!("{a:?} and not {b:?}")))
		})
	}

	/// A part, its emitter on an attachment (`tip`) or on itself, another part and a Folder.
	fn arm_leg_and_bin(tip: bool, life: f32) -> (Vec<u8>, &'static str) {
		arm_leg_and_bin_with_rate(tip, life, 0.0)
	}

	fn arm_leg_and_bin_with_rate(tip: bool, life: f32, rate: f32) -> (Vec<u8>, &'static str) {
		let part = |name: &str, x: f32| InstanceBuilder::new("Part").with_name(name).with_property("Size", Vector3::new(1.0, 1.0, 1.0)).with_property("CFrame", CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity()));
		let dust = InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", rate)
			.with_property("Speed", rbx_dom_weak::types::NumberRange::new(5.0, 5.0)).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(life, life));
		let arm = part("Arm", 0.0);
		let (arm, home) = if tip { (arm.with_child(InstanceBuilder::new("Attachment").with_name("Tip").with_child(dust)), "Arm.Tip") } else { (arm.with_child(dust), "Arm") };
		(model(vec![arm, part("Leg", 30.0), InstanceBuilder::new("Folder").with_name("Bin")]), home)
	}

	fn set_at(comes: usize, at: usize, rate: usize, target: &str, what: serde_json::Value) -> Said {
		let mut action = serde_json::json!({"at": at as f64 / rate as f64, "target": target});
		action.as_object_mut().unwrap().extend(what.as_object().unwrap().clone());
		Said { comes, key: false, what: action }
	}

	/// The camera's key for the frame `at`: `turned`, it is farther off than any particle can fly.
	fn camera_at(comes: usize, at: usize, rate: usize, turned: bool) -> Said {
		let x = if turned { 100_000.0 } else { 0.0 };
		Said { comes, key: false, what: serde_json::json!({"at": at as f64 / rate as f64, "cframe": [x, 0.0, 60.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], "fov": 70.0}) }
	}

	fn key_at(comes: usize, at: usize, rate: usize, target: &str, x: f64) -> Said {
		Said { comes, key: true, what: serde_json::json!({"target": target, "keys": [{"at": at as f64 / rate as f64, "cframe": [x, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}]}) }
	}

	/// An emitter that comes back after longer than any particle lives, its clock standing still, reads all of them came from anew: what
	/// comes late meanwhile for a moment after all that was forgotten counts as in a scene that forgets nothing, whatever else of the
	/// past went. In each scene a sweep forgets sets from around the first burst, in frame 4, once, and what comes late then changes
	/// where that burst was ("size", "tip"), what the second one, in frame 13, was sent out with ("speed", "went") or how both flew
	/// ("pulled", "dragged"). In "locked" particles went along with their emitter to a Folder for three frames, and the scene forgets
	/// all it can in every frame.
	#[test]
	fn what_comes_late_counts_for_particles_from_before_what_was_forgotten() {
		use serde_json::json;
		let mut wrong = Vec::new();
		for form in ["size", "tip", "speed", "went", "pulled", "dragged", "locked"] {
			let (bytes, home) = arm_leg_and_bin(form == "tip", 20.0);
			let dust = format!("{home}.Dust");
			let set = |comes: usize, at: usize, target: &str, what: serde_json::Value| set_at(comes, at, 16, target, json!({"set": what}));
			let does = |at: usize, what: serde_json::Value| set_at(at, at, 16, &dust, what);
			let mut said = vec![key_at(0, 0, 16, "Arm", if form == "locked" { 10.0 } else { 0.0 }), does(4, json!({"emit": 2})), does(18, json!({"timeScale": 0.0})), does(20, json!({"parent": "Bin"})), does(370, json!({"parent": home})), does(372, json!({"timeScale": 1.0}))];
			if form != "locked" {
				said.push(does(13, json!({"emit": 2})));
			}
			said.extend(match form {
				"size" => vec![set(4, 4, "Arm", json!({"Size": [9, 1, 1]})), set(6, 6, "Arm", json!({"Size": [1, 1, 1]})), key_at(350, 350, 16, "Arm", 350.0)],
				"tip" => vec![set(4, 4, "Arm.Tip", json!({"CFrame": [0, 9, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]})), set(6, 6, "Arm.Tip", json!({"CFrame": [0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]})), key_at(350, 350, 16, "Arm", 350.0)],
				"speed" => vec![set(4, 4, &dust, json!({"Rotation": [40, 40]})), set(6, 6, &dust, json!({"Rotation": [0, 0]})), set(16, 16, &dust, json!({"Speed": [9, 9]})), set(331, 13, &dust, json!({"Speed": [15, 15]}))],
				"went" => vec![set(0, 0, &dust, json!({"VelocityInheritance": 1})), set(4, 4, "Arm", json!({"Velocity": [0, 0, 7]})), set(6, 6, "Arm", json!({"Velocity": [0, 0, 0]})), set(331, 12, "Arm", json!({"Velocity": [0, 0, 9]}))],
				"pulled" => vec![set(4, 4, &dust, json!({"Acceleration": [40, 0, 0]})), set(6, 6, &dust, json!({"Acceleration": [0, 0, 40]})), set(9, 9, &dust, json!({"Acceleration": [0, 9, 0]})), set(331, 14, &dust, json!({"Acceleration": [0, 0, -60]}))],
				"dragged" => vec![set(4, 4, &dust, json!({"Drag": 4})), set(6, 6, &dust, json!({"Drag": 0})), set(9, 9, &dust, json!({"Drag": 1})), set(331, 14, &dust, json!({"Drag": 9}))],
				_ => vec![set(20, 20, &dust, json!({"LockedToPart": true})), set(22, 22, &dust, json!({"LockedToPart": false}))],
			});
			let whole = particles_of(&bytes, 3, (380, 16), &said, &[], &[], (super::Mode::Anew, true));
			let out = if form == "locked" { 2 } else { 4 };
			assert!((whole[17].len(), whole[370].len()) == (out, out), "{form}: {} and {}", whole[17].len(), whole[370].len());
			for (way, sweeps) in [("once", vec![(330, 10, true)]), ("always", (0..380).map(|i| (i, i.min(if form == "locked" { i } else { 10 }), true)).collect()), ("in slices", (0..380).map(|i| (i, i.min(if form == "locked" { i } else { 10 }), false)).collect::<Vec<_>>())] {
				for fast in [true, false] {
					if let Some((i, how)) = first_apart(&particles_of(&bytes, 3, (380, 16), &said, &[], &sweeps, (super::Mode::Kept, fast)), &whole) {
						wrong.push(format!("{form}, forgetting {way}, fast {fast}, frame {i}: {how}"));
					}
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A way to forget: its name and its sweeps, each in which frame, all before which one, and whether at once.
	type Way<'a> = (&'a str, Vec<(usize, usize, bool)>);

	/// With the fast forms or not, and in one document or two.
	const WAYS_KEPT: [(bool, bool); 3] = [(true, true), (false, true), (true, false)];

	/// What a scene that is told `said` shows in `count` frames, `rate` a second, by each of the `sweeps`, with and without the fast forms, and with a second
	/// document for what is drawn: where it differs from `whole`, if anywhere.
	fn all_apart(case: &str, bytes: &[u8], (count, rate): (usize, usize), said: &[Said], turned: &[bool], sweeps: &[Way], whole: &[Vec<crate::render::particles::Particle>]) -> Vec<String> {
		sweeps.iter().flat_map(|(way, sweeps)| WAYS_KEPT.map(|kept| (way, sweeps, kept))).filter_map(|(way, sweeps, (fast, single))| {
			let live = Live::new().without_screen().with_mode(super::Mode::Kept).with_history_fast(fast).with_single_doc(single);
			let (i, how) = first_apart(&scene_told_in(live, bytes, 3, (count, rate), said, turned, sweeps).0, whole)?;
			Some(format!("{case}, forgetting {way}, fast {fast}, one document {single}, frame {i}: {how}"))
		}).collect()
	}

	/// Two parts, one with an emitter whose Rate is the file's, and a Folder.
	fn arm_with_rate(rate: f32, life: f32) -> Vec<u8> {
		let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
		let dust = InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", rate).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(life, life));
		model(vec![part("Arm").with_child(dust), part("Leg"), InstanceBuilder::new("Folder").with_name("Bin")])
	}

	/// Something comes two frames late in every frame, by which the scene is resolved anew in each, and an emitter's particles are those of a scene
	/// that works each frame out anew. A step a frame does where it changes nothing about the emitter: another part's parent ("another") or an
	/// Enabled it has already ("again"). Where it switches the emitter ("switched"), what is behind the scene's last sweep isn't gone through again.
	#[test]
	fn what_always_comes_late_has_only_its_own_emitter_stepped_again() {
		use serde_json::json;
		let bytes = arm_with_rate(40.0, 0.4);
		for form in ["another", "again", "switched"] {
			let mut said: Vec<Said> = (0..500).map(|i| set_at(i, i, 64, "Leg", json!({"set": {"CFrame": [i, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}}))).collect();
			said.extend((3..500).map(|i| match form {
				"another" => set_at(i, i - 2, 64, "Leg", json!({"parent": if i % 2 == 0 { "Bin" } else { "" }})),
				"again" => set_at(i, i - 2, 64, "Arm.Dust", json!({"enabled": true})),
				_ => set_at(i, i - 2, 64, "Arm.Dust", json!({"enabled": i % 8 < 4})),
			}));
			let sweeps: Vec<_> = if form == "switched" { (40..500).map(|i| (i, i - 40, true)).collect() } else { Vec::new() };
			let whole = particles_of(&bytes, 3, (500, 64), &said, &[], &[], (super::Mode::Anew, true));
			assert!(whole[100..].iter().all(|particles| particles.len() > 4), "{form}");
			for fast in [true, false] {
				let (seen, live) = scene_told(&bytes, 3, (500, 64), &said, &[], &sweeps, (super::Mode::Kept, fast));
				assert_eq!(first_apart(&seen, &whole), None, "{form}, fast {fast}");
				assert!(live.remade() > 400, "{form}, fast {fast}: {} times anew", live.remade());
				assert!(live.emission_steps <= if form == "switched" { 500 * 90 } else { 1000 }, "{form}, fast {fast}: {} steps", live.emission_steps);
			}
		}
	}

	/// The frame an emitter is switched off in gives its Rate's particle while another one is out. Until something first changes the Lifetime that
	/// goes by the file's, and from then on by the longest there is, 20 seconds: a change
	/// counts for that frame if it comes late for a moment before it, but not if it is for a later one, and counts on once the scene has
	/// forgotten it. In each scene the particle before that frame is out only by the changed Lifetime.
	#[test]
	fn a_changed_lifetime_counts_for_the_switches_after_it() {
		use serde_json::json;
		let bytes = arm_with_rate(2.0, 0.3);
		let lives = |comes: usize, at: usize| set_at(comes, at, 16, "Arm.Dust", json!({"set": {"Lifetime": [1.0, 1.0]}}));
		let mut wrong = Vec::new();
		// (the number of its Rate's last particle: the 8th comes out in the last frame if the one it is switched off in counts, else it would in the next)
		for (form, last, said) in [
			("changed after it", 7, vec![lives(50, 50)]),
			("changed after it, an Emit before it", 7, vec![lives(50, 50), set_at(2, 2, 16, "Arm.Dust", json!({"emit": 1}))]),
			("changed before it", 8, vec![lives(5, 5)]),
			("changed before it and again", 8, vec![lives(5, 5), lives(30, 30)]),
			("changed before it and again, an Emit before it", 8, vec![lives(5, 5), lives(30, 30), set_at(2, 2, 16, "Arm.Dust", json!({"emit": 1}))]),
			("changed late for before it", 8, vec![lives(20, 14)]),
			("changed late for after it", 7, vec![lives(20, 19)]),
		] {
			// (switched on again right after, it gives three more)
			for (off, more) in [(vec![(17, false), (42, true)], 0), (vec![(17, false), (18, true), (19, true), (42, true)], 3)] {
				for late in [false, true] {
					let mut said = said.clone();
					let last = last + more;
					said.extend((0..91).map(|i| set_at(i, i, 16, "Leg", json!({"set": {"CFrame": [i, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}}))));
					said.extend(off.iter().map(|&(at, on)| set_at(at, at, 16, "Arm.Dust", json!({"enabled": on}))));
					if late {
						said.push(set_at(60, 58, 16, "Leg", json!({"parent": "Bin"})));
					}
					said.sort_by_key(|said| said.comes);
					let whole = particles_of(&bytes, 3, (91, 16), &said, &[], &[], (super::Mode::Anew, true));
					let given = whole.iter().flatten().map(|particle| particle.stream).filter(|&stream| stream < crate::scene::playback::Birth::BURST_STREAM).max();
					if given != Some(last) {
						wrong.push(format!("{form}, off {off:?}, late {late}: the last particle is {given:?}, not {last}"));
					}
					for (sweeps, fast) in [vec![], vec![(35, 35, true)], (20..91).map(|i| (i, i - 8, true)).collect()].into_iter().flat_map(|sweeps: Vec<(usize, usize, bool)>| [(sweeps.clone(), true), (sweeps, false)]) {
						let (seen, _) = scene_told(&bytes, 3, (91, 16), &said, &[], &sweeps, (super::Mode::Kept, fast));
						if let Some((frame, how)) = first_apart(&seen, &whole) {
							wrong.push(format!("{form}, off {off:?}, late {late}, {} sweeps, fast {fast}, frame {frame}: {how}", sweeps.len()));
						}
					}
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// An emitter that was switched off and cleared in one frame, twice, before what a scene forgot goes on with the particles it had, by their
	/// numbers, though something comes late for it after that: an Emit, a switch, or another part's parent.
	#[test]
	fn a_rate_goes_on_past_forgotten_clears_whatever_comes_late() {
		use serde_json::json;
		let bytes = arm_with_rate(40.0, 1.0);
		let mut wrong = Vec::new();
		for (form, target, late) in [("a parent", "Leg", json!({"parent": "Bin"})), ("an Emit", "Arm.Dust", json!({"emit": 3})), ("a switch", "Arm.Dust", json!({"enabled": false}))] {
			let mut said: Vec<Said> = (0..70).map(|i| set_at(i, i, 16, "Leg", json!({"set": {"CFrame": [i, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}}))).collect();
			let does = |at: usize, what: serde_json::Value| set_at(at, at, 16, "Arm.Dust", what);
			said.push(does(0, json!({"enabled": false})));
			for (on, off) in [(10, 14), (20, 24)] {
				said.extend([does(on, json!({"enabled": true})), does(off, json!({"enabled": false, "clear": true}))]);
			}
			said.extend([does(40, json!({"enabled": true})), set_at(50, 47, 16, target, late)]);
			let whole = particles_of(&bytes, 3, (70, 16), &said, &[], &[], (super::Mode::Anew, true));
			assert!(whole[46].len() > 8 && whole[52].len() > 8);
			wrong.extend(all_apart(form, &bytes, (70, 16), &said, &[], &[("never", vec![]), ("once", vec![(35, 35, true)]), ("in every frame", (25..50).map(|i| (i, i - 5, true)).collect())], &whole));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// Out of a viewer's view, in a Folder or with the camera turned away, particles go by the TimeScale their emitter comes back with. What moved them there
	/// counts by it once the emitter is back, also where there was so much of it that it is summed up before. In each scene the Acceleration changes in 300
	/// frames and goes off again more than 20 seconds before the scene forgets, with a Drag in "dragged". The TimeScale becomes another one before it is
	/// summed up in "sped", after that in "later", and after that a lower one in "slowed", by which particles are out that wouldn't be by the first.
	#[test]
	fn what_moves_particles_out_of_the_view_counts_once_their_emitter_is_back() {
		use serde_json::json;
		let mut wrong = Vec::new();
		for form in ["steady", "dragged", "sped", "later", "dragged, later", "slowed", "dragged, slowed"] {
			for turns in [false, true] {
				let (bytes, home) = arm_leg_and_bin(false, 20.0);
				let dust = format!("{home}.Dust");
				let does = |at: usize, what: serde_json::Value| set_at(at, at, 8, &dust, what);
				let mut said = vec![does(8, json!({"emit": 2, "timeScale": if form.ends_with("slowed") { 0.4 } else { 0.1 }})), does(341, json!({"set": {"Acceleration": [0, 0, 0]}}))];
				said.extend((41..=340).map(|i| does(i, json!({"set": {"Acceleration": [if i % 2 == 0 { 10 } else { 20 }, 0, 0]}}))));
				if !turns {
					said.extend([does(40, json!({"parent": "Bin"})), does(640, json!({"parent": home}))]);
				}
				if form.starts_with("dragged") {
					said.push(does(100, json!({"set": {"Drag": 0.5}})));
				}
				match form.rsplit(' ').next().unwrap() {
					"sped" => said.push(does(200, json!({"timeScale": 0.2}))),
					"later" => said.push(does(610, json!({"timeScale": 0.2}))),
					"slowed" => said.push(does(610, json!({"timeScale": 0.1}))),
					_ => {}
				}
				let turned: Vec<bool> = (0..660).map(|i| turns && (40..640).contains(&i)).collect();
				let whole = particles_of(&bytes, 3, (660, 8), &said, &turned, &[], (super::Mode::Anew, true));
				assert!(whole[640].len() == 2 && whole[640].iter().all(|particle| particle.velocity.x > 1.0), "{form}, turned {turns}: {:?}", whole[640]);
				// (the emitter is out of the view: none in the Folder, and with the camera turned away its particles' time goes by the last TimeScale)
				let ages = |frames: &[Vec<crate::render::particles::Particle>]| frames[640].iter().map(|particle| particle.age).collect::<Vec<_>>();
				let away = if turns { ages(&whole) != ages(&particles_of(&bytes, 3, (660, 8), &said, &[false; 660], &[], (super::Mode::Anew, true))) } else { whole[639].is_empty() };
				assert!(away != matches!((turns, form), (true, "steady" | "dragged")), "{form}, turned {turns}: {:?}", whole[639]);
				let sweeps = [("once", vec![(600, 600, true)]), ("always", (0..660).map(|i| (i, i, true)).collect()), ("in slices", (0..660).map(|i| (i, i, false)).collect::<Vec<_>>())];
				wrong.extend(all_apart(&format!("{form}, turned {turns}"), &bytes, (660, 8), &said, &turned, &sweeps, &whole));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A wind on what a part takes along: `LockedToPart`, with a Drag, on a part that turns all the time. What it gives a particle turns with the part since the
	/// change before, also where the emitter leaves the view in between, by the camera or for a Folder, and the 300 changes of its Acceleration after that
	/// are summed up before it is back. In "late" the wind turns only then, and blows on all of the way as in a scene made anew; in "taken over" physics
	/// has the part from a frame between those the two particles were emitted in, before the emitter leaves, or after.
	#[test]
	fn a_wind_turns_with_the_part_past_what_is_summed_up() {
		use serde_json::json;
		let mut wrong = Vec::new();
		for (form, physics) in [("steady", 0), ("unlocked", 0), ("late", 0), ("late, unlocked", 0), ("taken over", 5), ("taken over", 10), ("taken over", 14)] {
			for away in ["the camera", "a Folder", "a Folder, no viewer", "nowhere"] {
				if form != "steady" && away.starts_with("a Folder") && !(form == "taken over" && physics == 10 && away == "a Folder") {
					continue;
				}
				let bytes = arm_in_wind(Vector3::new(9.0, 0.0, 0.0), false);
				let does = |at: usize, what: serde_json::Value| set_at(at, at, 8, "Arm.Dust", what);
				let mut said = vec![does(0, json!({"set": {"Drag": 1, "Acceleration": [30, -20, 10], "LockedToPart": !form.ends_with("unlocked")}})), does(4, json!({"emit": 1})), does(7, json!({"emit": 1})), does(9, json!({"timeScale": 0.01}))];
				said.extend((0..560).map(|i| turned_at(i, 8, "Arm", (i as f64 * 0.1).sin() * 3.0, i as f64 * 0.05)));
				if physics > 0 {
					said.iter_mut().filter(|said| said.key).for_each(|said| said.what["physicsFrom"] = json!(physics as f64 / 8.0));
				}
				said.extend((41..=340).map(|i| does(i, json!({"set": {"Acceleration": [(i % 7) * 2, (i % 3) as i32 * 2 - 3, i % 5]}}))));
				if away.starts_with("a Folder") {
					said.extend([does(12, json!({"parent": "Bin"})), does(530, json!({"parent": "Arm"}))]);
				}
				if form.starts_with("late") {
					said.push(set_at(540, 540, 8, "Terrain", json!({"set": {"GlobalWind": [0, 0, 50]}})));
				}
				let turned: Vec<bool> = (0..if away.ends_with("no viewer") { 0 } else { 560 }).map(|i| away == "the camera" && (12..530).contains(&i)).collect();
				let whole = particles_of(&bytes, 3, (560, 8), &said, &turned, &[], (super::Mode::Anew, true));
				let case = format!("{form} {physics}, away in {away}");
				assert!(whole[530..].iter().all(|particles| particles.len() == 2), "{case}");
				let sweeps = [("once", vec![(520, 520, true)]), ("always", (4..560).map(|i| (i, i - 4, true)).collect()), ("in slices", (4..560).map(|i| (i, i - 4, false)).collect::<Vec<_>>())];
				wrong.extend(all_apart(&case, &bytes, (560, 8), &said, &turned, &sweeps, &whole));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A part whose emitter, on an Attachment (`tip`) or on itself, the wind drags along, a Folder with another part and a Folder in it, and the Terrain that tells the wind.
	fn arm_in_wind(wind: Vector3, tip: bool) -> Vec<u8> {
		let part = |name: &str, x: f32| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity()));
		let range = |of: f32| rbx_dom_weak::types::NumberRange::new(of, of);
		let dust = InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32).with_property("WindAffectsDrag", true).with_property("Speed", range(5.0)).with_property("Lifetime", range(20.0));
		model(vec![
			InstanceBuilder::new("Terrain").with_name("Terrain").with_property("GlobalWind", wind),
			part("Arm", 0.0).with_child(if tip { InstanceBuilder::new("Attachment").with_name("Tip").with_child(dust) } else { dust }),
			InstanceBuilder::new("Folder").with_name("Bin").with_child(part("Leg", 30.0)).with_child(InstanceBuilder::new("Folder").with_name("In")),
		])
	}

	/// A key that has `target` at `x`, turned `by` around the Y axis.
	fn turned_at(at: usize, rate: usize, target: &str, x: f64, by: f64) -> Said {
		let (sin, cos) = by.sin_cos();
		let mut said = key_at(at, at, rate, target, x);
		said.what["keys"][0]["cframe"] = serde_json::json!([x, 0, 0, cos, 0, sin, 0, 1, 0, -sin, 0, cos]);
		said
	}

	/// What the scene's host can still correct is not summed up: after a sweep that asked to forget what lies before frame 10, or 99, an Acceleration or a Drag
	/// for frame 100 comes 501 frames late. That is long after the longest life by then, and the particles are still out, as their clock goes at a tenth. The
	/// emitter waits in a Folder ("folder") or is drawn all the time.
	#[test]
	fn what_comes_after_the_cut_counts_however_late_it_comes() {
		use serde_json::json;
		let mut wrong = Vec::new();
		for form in ["Acceleration", "Drag"] {
			for (place, viewed) in [("folder", false), ("folder", true), ("part", false), ("part", true)] {
				let (bytes, home) = arm_leg_and_bin(false, 20.0);
				let dust = format!("{home}.Dust");
				let does = |at: usize, what: serde_json::Value| set_at(at, at, 8, &dust, what);
				let mut said = vec![does(8, json!({"emit": 2, "timeScale": 0.1})), does(341, json!({"set": {"Acceleration": [0, 0, 0]}}))];
				said.extend((41..=340).filter(|&i| i != 100).map(|i| does(i, json!({"set": {"Acceleration": [if i % 2 == 0 { 10 } else { 20 }, 0, 0]}}))));
				if place == "folder" {
					said.extend([does(40, json!({"parent": "Bin"})), does(640, json!({"parent": home}))]);
				}
				let without = particles_of(&bytes, 3, (660, 8), &said, &[false; 660][..if viewed { 660 } else { 0 }], &[], (super::Mode::Anew, true));
				said.push(set_at(601, 100, 8, &dust, if form == "Drag" { json!({"set": {"Drag": 2}}) } else { json!({"set": {"Acceleration": [0, 300, 0]}}) }));
				let whole = particles_of(&bytes, 3, (660, 8), &said, &[false; 660][..if viewed { 660 } else { 0 }], &[], (super::Mode::Anew, true));
				assert!(whole[640].len() == 2 && whole[640][0].velocity.distance(without[640][0].velocity) > 1.0, "{form}, {place}, viewed {viewed}: {:?}", whole[640]);
				let sweeps = [10, 99].map(|cut| [("once", vec![(600, cut, true)]), ("always", (0..660).map(|i| (i, i.min(cut), true)).collect()), ("in slices", (0..660).map(|i| (i, i.min(cut), false)).collect::<Vec<_>>())]);
				for sweeps in sweeps {
					wrong.extend(all_apart(&format!("{form}, {place}, viewed {viewed}, cut {}", sweeps[0].1[0].1), &bytes, (660, 8), &said, &[false; 660][..if viewed { 660 } else { 0 }], &sweeps, &whole));
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A sweep goes by what is settled, the past before its cut. In each scene a particle dies between the cut, 16 frames back, and the sweep, and what comes
	/// late for a frame after the cut has it out again: a TimeScale of 0 or, where its emitter left the world, a parent ("gone"). It has the Speed it was sent out
	/// with then. It is of an Emit or of a Rate, as old as a particle gets or of a short Lifetime, and with 300 Accelerations summed up before
	/// ("pulled"). Its emitter waits in a Folder since long, or since just before the sweep ("just left"), or is under its part all along
	/// ("part").
	#[test]
	fn what_comes_late_brings_back_a_particle_that_was_over() {
		use serde_json::json;
		let mut wrong = Vec::new();
		for (form, life, from, end) in [("an Emit", 20.0, 8, 156), ("a Rate", 20.0, 8, 156), ("an Emit", 3.0, 146, 156), ("a Rate", 3.0, 146, 156), ("gone", 20.0, 8, 156), ("pulled", 20.0, 8, 590)] {
			for (place, viewed) in [("long", false), ("long", true), ("just left", false), ("just left", true), ("part", false), ("part", true)] {
				let (count, back) = (end + 50, end + 20);
				let does = |at: usize, what: serde_json::Value| set_at(at, at, 8, "Arm.Dust", what);
				let mut said: Vec<Said> = (from - 2..from + 8).map(|i| does(i, json!({"set": {"Speed": [i + 3 - from, i + 3 - from]}}))).collect();
				if form == "a Rate" {
					said.extend([does(0, json!({"enabled": false})), does(from - 1, json!({"enabled": true})), does(from + 4, json!({"enabled": false}))]);
				} else {
					said.push(does(from, json!({"emit": 2})));
				}
				if form == "pulled" {
					said.extend([does(8, json!({"timeScale": 0.1})), does(480, json!({"timeScale": 1}))]);
					said.extend((41..=340).map(|i| does(i, json!({"set": {"Acceleration": [if i % 2 == 0 { 10 } else { 20 }, 0, 0]}}))));
				}
				let leaves = if place == "just left" { end + 14 } else { from + 8 };
				if place != "part" {
					said.extend([does(leaves, json!({"parent": "Bin"})), does(back, json!({"parent": "Arm"}))]);
				}
				if form == "gone" {
					let stays = if place == "part" { "Arm" } else { "Bin" };
					said.extend([does(end + 4, json!({"parent": ""})), does(end + 6, json!({"parent": stays})), set_at(end + 17, end + 4, 8, "Arm.Dust", json!({"parent": stays}))]);
				}
				said.push(set_at(end + 17, end + 1 + 3 * usize::from(form != "pulled"), 8, "Arm.Dust", json!({"timeScale": 0})));
				said.push(does(back + 8, json!({"timeScale": 1})));
				said.sort_by_key(|said| said.comes);
				let bytes = arm_with_rate(if form == "a Rate" { 40.0 } else { 0.0 }, life);
				let turned = vec![false; if viewed { count } else { 0 }];
				let whole = particles_of(&bytes, 3, (count, 8), &said, &turned, &[], (super::Mode::Anew, true));
				let case = format!("{form} that lives {life}, {place}, viewed {viewed}");
				assert!(whole[back].len() >= 2 && whole[back].iter().all(|particle| form == "pulled" || particle.velocity.length() < 9.0), "{case}: {:?}", whole[back]);
				let window = |since: usize, eager: bool| (since..count).map(|i| (i, i - 16, eager)).collect::<Vec<_>>();
				let sweeps = [("once", vec![(end + 16, end, true)]), ("twice", vec![(end, end - 6, true), (end + 16, end, true)]), ("always", window(end + 15, true)), ("in slices", window(end + 15, false)), ("all along", window(16, true))];
				wrong.extend(all_apart(&case, &bytes, (count, 8), &said, &turned, &sweeps, &whole));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A Clear comes late in the very step its emitter leaves for a Folder in, for a moment before a call that waited out of the view was given: the
	/// particles are gone once it is back, also where one sweep goes past all of that.
	#[test]
	fn a_clear_that_comes_late_as_its_emitter_leaves_takes_a_call_that_waited_out_of_the_view() {
		use serde_json::json;
		let does = |comes: usize, at: usize, what: serde_json::Value| set_at(comes, at, 8, "Arm.Dust", what);
		let said = vec![does(12, 12, json!({"emit": 3})), does(22, 15, json!({"clear": true})), does(22, 22, json!({"parent": "Bin"})), does(50, 50, json!({"parent": "Arm"}))];
		let turned: Vec<bool> = (0..60).map(|i| (10..18).contains(&i)).collect();
		let bytes = arm_with_rate(0.0, 20.0);
		let whole = particles_of(&bytes, 3, (60, 8), &said, &turned, &[], (super::Mode::Anew, true));
		assert!(whole[20].len() == 3 && whole[50].is_empty(), "{} and {}", whole[20].len(), whole[50].len());
		let sweeps = [("never", vec![]), ("once", vec![(40, 30, true)]), ("twice", vec![(30, 14, true), (40, 30, true)]), ("always", (17..60).map(|i| (i, i - 16, true)).collect())];
		let wrong = all_apart("a late Clear", &bytes, (60, 8), &said, &turned, &sweeps, &whole);
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A particle from the first frame a sweep leaves takes along the velocity its part had from before that frame, 1/120 s on both sides, at 240 frames
	/// a second: its emitter waits in a Folder, or stays, or the Emit comes late.
	#[test]
	fn a_particle_from_the_first_frame_left_has_the_velocity_of_its_part() {
		use serde_json::json;
		let bytes = arm_with_rate(0.0, 5.0);
		let mut wrong = Vec::new();
		// (at 60 frames a second the part has keys between them)
		for (place, comes, fps) in [("folder", 20, 240), ("folder", 34, 240), ("part", 20, 240), ("part", 34, 240), ("folder", 34, 60), ("part", 20, 60), ("part", 34, 60)] {
			let does = |comes: usize, at: usize, what: serde_json::Value| set_at(comes, at, fps, "Arm.Dust", what);
			let keys = 240 / fps;
			let mut said: Vec<Said> = (0..60 * keys).map(|i| key_at(i.div_ceil(keys), i, 240, "Arm", (i * i) as f64 / 400.0)).filter(|said| said.comes < 60).collect();
			// (the physics moves it: a part moved by its CFrame has no velocity)
			said.iter_mut().for_each(|said| said.what["physicsFrom"] = json!(0));
			said.extend([does(0, 0, json!({"set": {"VelocityInheritance": 1}})), does(comes, 20, json!({"emit": 2}))]);
			if place == "folder" {
				said.extend([does(24, 24, json!({"parent": "Bin"})), does(44, 44, json!({"parent": "Arm"}))]);
			}
			let whole = particles_of(&bytes, 3, (60, fps), &said, &[], &[], (super::Mode::Anew, true));
			assert!(whole[50].len() == 2 && whole[50].iter().all(|particle| particle.velocity.x > 20.0), "{place}, {comes}, {fps}: {:?}", whole[50]);
			let sweeps = [("once", vec![(30, 20, true)]), ("always", (20..60).map(|i| (i, i - 14, true)).collect())];
			wrong.extend(all_apart(&format!("{place}, comes in {comes}, {fps} a second"), &bytes, (60, fps), &said, &[], &sweeps, &whole));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// What a live scene goes through of an emitter that waits doesn't grow with how long it does: over the last 200 of 700 frames and of 1,720 (or 1,200 and 2,160), the same
	/// number of its calls, switches, sets and frames in each, copies of them too, whichever of them there is another one of in every frame. It waits in a
	/// Folder, with a viewer and without, or is in the view, and the scene forgets its past in every frame, at once or a slice of it. In "past the room" there
	/// are as many particles out as there can be before those Emits, its clock standing still. In "late" a switch comes two frames late in every frame.
	/// Nor is any of it left once nothing comes any more, its clock goes on and it has been back in the view.
	#[test]
	fn a_frame_goes_through_as_much_however_long_an_emitter_waits() {
		goes_through_as_much(None);
	}

	/// The same with an Emit in every frame too.
	#[test]
	fn a_frame_goes_through_as_much_however_often_an_emitter_that_waits_is_called_too() {
		goes_through_as_much(Some("Emit"));
	}

	/// The same with a TimeScale in every frame too.
	#[test]
	fn a_frame_goes_through_as_much_however_often_an_emitter_that_waits_gets_a_time_scale_too() {
		goes_through_as_much(Some("TimeScale"));
	}

	/// Nor with how long one of its particles stays out, its clock standing still ("frozen") or nearly so ("slowed"), nor with an Emit that waits for its
	/// emitter to be in the view: whatever carried the emitter then, and could since, becomes something else in each of 1,000 frames and of 2,000, 500
	/// quiet ones after them. In the last 200 of the moves and of the quiet ones a frame goes through as much in both, and the scene holds as much.
	#[test]
	fn a_frame_goes_through_as_much_however_often_what_carries_a_particle_that_stays_out_changes() {
		use serde_json::json;
		let to = |i: usize, target: &str, a: &str, b: &str| set_at(i, i, 16, target, json!({"parent": if i.is_multiple_of(2) { a } else { b }}));
		let place = |i: usize| json!([i % 7, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]);
		let mut wrong = Vec::new();
		for (kind, home) in [
			("the emitter between Folders", "Bin.One"), ("the emitter between parts", "Arm"), ("the emitter between its part and a Folder", "Arm"), ("its Folder", "Bin.One"), ("its Folder's Folder", "Bin.One.In"),
			("its Attachment between parts", "Arm.Tip"), ("its Attachment between a part and a Model", "Arm.Tip"), ("its Model's PrimaryPart", "Bin.Rig.Tip"), ("its Model's pivot", "Bin.Rig.Tip"), ("its Model's part", "Bin.Rig.Tip"),
			("its part", "Arm.Tip"), ("its part's keys", "Arm.Tip"), ("its part's parent", "Arm.Tip"), ("another part's parent", "Arm.Tip"), ("its Brightness", "Arm.Tip"), ("the emitter between Folders, late", "Bin.One"),
			("parts that physics takes", "Arm.Tip"), ("parts that physics takes, LockedToPart", "Arm.Tip"),
		] {
			let taken = kind.starts_with("parts that");
			let moves = |i: usize| match kind {
				"the emitter between Folders" => to(i, "Arm.Tip.Dust", "Bin.One", "Bin.Two"),
				"the emitter between parts" => to(i, "Arm.Tip.Dust", "Arm", "Leg"),
				"the emitter between its part and a Folder" => to(i, "Arm.Tip.Dust", "Arm", "Bin.One"),
				"its Folder" => to(i, "Bin.One", "Bin.Two", "Bin"),
				"its Folder's Folder" => to(i, "Bin.One", "Bin.Two", "Bin"),
				"its Attachment between parts" => to(i, "Arm.Tip", "Arm", "Leg"),
				"its Attachment between a part and a Model" => to(i, "Arm.Tip", "Arm", "Bin.Rig"),
				"its Model's PrimaryPart" => set_at(i, i, 16, "Bin.Rig", json!({"set": {"PrimaryPart": if i.is_multiple_of(2) { "Bin.Rig.A" } else { "Bin.Rig.B" }}})),
				"its Model's pivot" => set_at(i, i, 16, "Bin.Rig", json!({"set": {"WorldPivotData": place(i)}})),
				"its Model's part" => set_at(i, i, 16, "Bin.Rig.A", json!({"set": {"CFrame": place(i)}})),
				"its part" => set_at(i, i, 16, "Arm", json!({"set": {"CFrame": place(i)}})),
				_ if taken => taken_at(i, 16, i),
				"its part's keys" => key_at(i, i, 16, "Arm", (i % 7) as f64),
				"its part's parent" => to(i, "Arm", "Bin.One", "Bin.Two"),
				"another part's parent" => to(i, "Leg", "Bin.One", "Bin.Two"),
				"its Brightness" => set_at(i, i, 16, "Arm.Tip.Dust", json!({"set": {"Brightness": i % 7}})),
				_ => set_at(i, i - 2, 16, "Arm.Tip.Dust", json!({"parent": if i.is_multiple_of(2) { "Bin.One" } else { "Bin.Two" }})),
			};
			for (holds, viewed) in [("frozen", false), ("frozen", true), ("slowed", false), ("slowed", true), ("an Emit waits", true)] {
				let went = [1000, 2000].map(|count: usize| {
					let does = |i: usize, what: serde_json::Value| set_at(i, i, 16, "Arm.Tip.Dust", what);
					let mut said = vec![does(5, json!({"emit": 1}))];
					if home.starts_with("Bin.Rig") {
						said.push(set_at(3, 3, 16, "Arm.Tip", json!({"parent": "Bin.Rig"})));
					}
					if holds != "an Emit waits" {
						said.push(does(6, json!({"timeScale": if holds == "frozen" { 0.0 } else { 0.002 }})));
					}
					if home.starts_with("Bin.One") || holds == "an Emit waits" {
						said.push(does(8, json!({"parent": if home.ends_with("In") { home } else { "Bin.One" }})));
					}
					if holds == "an Emit waits" {
						said.push(does(12, json!({"emit": 1})));
					}
					said.extend((20..count).map(moves));
					if taken {
						said.extend((0..count).map(|i| key_at(i, i, 16, "Arm", (i % 7) as f64)));
					}
					if kind.ends_with("LockedToPart") {
						said.push(does(0, json!({"set": {"LockedToPart": true}})));
					}
					let (went, live) = goes_through(&arm_leg_and_rig(if taken { count } else { 0 }), (count, count + 500), &said, viewed, true);
					(went, live.kept.as_ref().map_or(0, |(state, ..)| state.held().iter().sum()) + live.playback.actions.len())
				});
				let [(less, held), (more, held_more)] = went;
				// (each part that physics takes has a key itself, and each of the 200 sweeps looks at its track once, as `forget_before_all` works out anew what
				// is needed; the frames, 0 and 2, don't)
				let parts = if taken { 1000 } else { 0 };
				if held_more > held + 200 + parts || (0..4).any(|at| more[at] > less[at] + less[at] / 10 + 200 + at % 2 * 200 * parts) {
					wrong.push(format!("{kind}, {holds}, viewed {viewed}: {less:?} and {more:?}, held {held} and {held_more}"));
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A part with an emitter of Rate 0 on its Attachment, another part, and a Folder with two more, a Model of two parts and `more` parts ([`taken_at`]).
	fn arm_leg_and_rig(more: usize) -> Vec<u8> {
		let part = |name: &str, x: f32| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity()));
		let folder = |name: &str| InstanceBuilder::new("Folder").with_name(name);
		let life = rbx_dom_weak::types::NumberRange::new(20.0, 20.0);
		let dust = InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32).with_property("Lifetime", life);
		let rig = InstanceBuilder::new("Model").with_name("Rig").with_child(part("A", 3.0)).with_child(part("B", 9.0));
		model(vec![
			part("Arm", 0.0).with_child(InstanceBuilder::new("Attachment").with_name("Tip").with_child(dust)),
			part("Leg", 30.0),
			(0..more).fold(folder("Bin").with_child(folder("One").with_child(folder("In"))).with_child(folder("Two")).with_child(rig), |bin, i| bin.with_child(part(&format!("Part{i}"), 50.0))),
		])
	}

	/// What another one comes of in every frame, with the emitter's Rate.
	type Kind = (&'static str, f32, fn(usize) -> Said);

	fn kinds() -> [Kind; 15] {
		use serde_json::json;
		fn dust(i: usize, what: serde_json::Value) -> Said {
			set_at(i, i, 16, "Arm.Dust", what)
		}
		[
			("Emit", 0.0, |i| dust(i, json!({"emit": 1}))),
			("Emit past the room", 0.0, |i| dust(i, json!({"emit": 1}))),
			("Enabled", 4.0, |i| dust(i, json!({"enabled": i % 2 == 0}))),
			("TimeScale", 4.0, |i| dust(i, json!({"timeScale": if i % 2 == 0 { 1.0 } else { 0.5 }}))),
			("Speed", 4.0, |i| dust(i, json!({"set": {"Speed": [i % 7, i % 7]}}))),
			("Acceleration", 4.0, |i| dust(i, json!({"set": {"Acceleration": [i % 7, 0, 0]}}))),
			("Acceleration, its clock still", 16.0, |i| dust(i, json!({"set": {"Acceleration": [i % 7, 0, 0]}}))),
			("Parent of another part", 4.0, |i| set_at(i, i, 16, "Leg", json!({"parent": if i % 2 == 0 { "Bin" } else { "" }}))),
			("late", 4.0, |i| set_at(i, i - 2, 16, "Arm.Dust", json!({"enabled": i % 2 == 0}))),
			("Clear", 4.0, |i| dust(i, json!({"clear": true}))),
			("Rate", 4.0, |i| dust(i, json!({"set": {"Rate": 4 + i % 2}}))),
			("Motion of its part", 4.0, |i| key_at(i, i, 16, "Arm", (i % 7) as f64)),
			("out of the world and back", 4.0, |i| dust(i, json!({"parent": if i % 2 == 0 { "" } else { "Arm" }}))),
			// (each time with something left over of the step before: whether that gives a particle is known once it is back)
			("switched off as it leaves", 40.0, |i| dust(i, [json!({"parent": "Bin", "enabled": false}), json!({"set": {"Speed": [i % 7, i % 7]}}), json!({"parent": "Arm"}), json!({"enabled": true})][i % 4].clone())),
			("Speed, switched off as it left", 40.0, |i| dust(i, json!({"set": {"Speed": [i % 7, i % 7]}}))),
		]
	}

	/// Each of the [`kinds`], and the one `too` in the same frames.
	fn goes_through_as_much(too: Option<&str>) {
		use serde_json::json;
		let does = |i: usize, what: serde_json::Value| set_at(i, i, 16, "Arm.Dust", what);
		let too = too.map(|too| kinds().into_iter().find(|kind| kind.0 == too).unwrap());
		let mut wrong = Vec::new();
		for (kind, rate, said_at) in kinds() {
			// (what is there already, or would set the clock that stands still)
			if too.is_some_and(|too| too.0 == kind || too.0 == "TimeScale" && (kind.starts_with("Emit") || kind.ends_with("still"))) {
				continue;
			}
			let called = kind.starts_with("Emit") || too.is_some_and(|too| too.0 == "Emit");
			// (there are as many particles out as there can be: too many to draw them in every frame)
			let full = kind.ends_with("the room") || called && kind.ends_with("still");
			for (place, viewed) in ["in a Folder", "in the view", "in a Folder, out of the world once", "never in the world"].into_iter().flat_map(|place| [(place, false), (place, true)]) {
				let (folder, worlds) = (place.starts_with("in a Folder"), place.contains("world"));
				if !folder && (full || kind.ends_with("left")) || folder && kind.ends_with("leaves") || worlds && (full || kind.ends_with("leaves") || kind.starts_with("out of") || too.is_some_and(|too| too.0 != "Emit")) {
					continue;
				}
				for eager in [true, false] {
					if worlds && !eager {
						continue;
					}
					// (what is folded once there are 256 is so every 255 frames, or every second time that 240 slices are through; of the turns every third)
					let went = [0, if eager { 4 * 255 } else if kind.ends_with("leaves") { 6 * 240 } else { 4 * 240 }].map(|more: usize| {
						let count = more + if eager { 700 } else { 1200 };
						let mut said: Vec<Said> = (10..count).map(said_at).chain(too.into_iter().flat_map(|too| (10..count).map(too.2))).collect();
						if full {
							said.push(does(1, json!({"emit": 65_536})));
						}
						if kind.ends_with("the room") || kind.ends_with("still") {
							said.push(does(3, json!({"timeScale": 0})));
						}
						if worlds {
							said.push(does(if folder { 3 } else { 0 }, json!({"parent": ""})));
						}
						if worlds && folder {
							said.push(does(5, json!({"parent": "Arm"})));
						}
						if folder {
							said.push(does(6, if kind.ends_with("left") { json!({"parent": "Bin", "enabled": false}) } else { json!({"parent": "Bin"}) }));
						}
						// (with a viewer its clock goes on once it is back)
						said.push(does(count, if viewed && !full && place != "never in the world" { json!({"timeScale": 1, "parent": "Arm"}) } else { json!({"timeScale": 1}) }));
						if folder && !full {
							said.push(does(count + 340, json!({"parent": "Bin"})));
						}
						goes_through(&arm_with_rate(rate, 2.0), (count, count + if eager { 580 } else { 580 + 2 * 240 }), &said, viewed, eager).0
					});
					for (index, when) in ["the frames as they come", "the sweeps as they come", "the frames after them", "the sweeps after them"].into_iter().enumerate() {
						let [less, more] = went.map(|went| went[index]);
						// (in a frame an Emit has the history of an emitter in the view worked out from all of its Emits. Each parenting into or out of the world has its timeline
						// worked out from all of its calls, of which a sweep takes what was seen, and so has each thing it is told once it was out of it)
						if index == 0 && called && (place == "in the view" || kind.contains("as it leaves")) || index == 0 && worlds && folder && (called || kind == "Clear") || index < 2 && kind.starts_with("out of the world") {
							continue;
						}
						// (what isn't folded yet is not quite as much at both, in slices still less so with the many turns; and the Rate of one that was out of the world is gone through once from the start, as the
						// first of what it was told is forgotten)
						if more > less + less / if !eager && kind.ends_with("leaves") { 4 } else { 10 } + if worlds && index == 3 { 200 + 4 * 255 } else { 200 } {
							wrong.push(format!("{kind}, {place}, viewed {viewed}, eager {eager}, {when}: {less} and {more}"));
						}
					}
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// How many calls, switches, sets and frames of its emitter a scene of `count` frames goes through in the last 200, and in those before `end`, each in its
	/// frames and in its sweeps, where it forgets what is 16 frames back; and that scene.
	fn goes_through(bytes: &[u8], (count, end): (usize, usize), said: &[Said], viewed: bool, eager: bool) -> ([usize; 4], Live) {
		let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_history_fast(true);
		let parents = [const { String::new() }; 3];
		let mut went = [0; 4];
		for i in 0..end {
			let now = |key: bool| said.iter().filter(move |said| said.comes == i && said.key == key).map(|said| &said.what).collect::<Vec<_>>();
			let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f64 / 16.0], "motion": now(true), "actions": now(false)})).unwrap();
			let camera = if viewed { serde_json::to_vec(&serde_json::json!([{"at": i as f64 / 16.0, "cframe": [0, 0, 60, 1, 0, 0, 0, 1, 0, 0, 0, 1], "fov": 70}])).unwrap() } else { Vec::new() };
			let before = crate::scene::playback::visits();
			live.push(LiveFrame { scene: (i == 0).then_some(bytes), parents: if i == 0 { &parents } else { &[] }, playback: &playback, camera: &camera, ..Default::default() }).unwrap();
			live.frame().unwrap();
			let drawn = crate::scene::playback::visits();
			let cut = i.saturating_sub(16) as f32 / 16.0;
			if eager { live.forget_before_all(cut) } else { live.forget_before(cut) };
			let counted = [drawn - before, crate::scene::playback::visits() - drawn];
			for (from, last) in [(0, count), (2, end)] {
				if (last - 200..last).contains(&i) {
					went[from] += counted[0];
					went[from + 1] += counted[1];
				}
			}
		}
		(went, live)
	}

	/// Whether what is `held` is no more in the `later` frames than in the `earlier` ones, but for one thing that came late between.
	fn levels_off(held: &[usize], earlier: std::ops::Range<usize>, later: std::ops::Range<usize>) -> bool {
		held[later].iter().max().unwrap() <= &(held[earlier].iter().max().unwrap() + 1)
	}

	/// A step at 16 frames a second is longer than what a Rate gives particles for at once, and the rest counts with the next one. So an emitter switched on in the
	/// last frame before a viewer loses sight of it gives a particle in the frame after, with the Speed of that one, 9, and not of a later one, 12. It is
	/// in a Folder then ("folder"), or the camera is turned away.
	#[test]
	fn a_particle_from_what_was_left_of_the_last_step_in_the_view_keeps_what_it_was_sent_out_with() {
		use serde_json::json;
		let speed = rbx_dom_weak::types::NumberRange::new(5.0, 5.0);
		let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
		let bytes = model(vec![part("Arm").with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Enabled", false).with_property("Rate", 40.0f32).with_property("Speed", speed).with_property("Lifetime", speed)), part("Leg"), InstanceBuilder::new("Folder").with_name("Bin")]);
		let does = |at: usize, what: serde_json::Value| set_at(at, at, 16, "Arm.Dust", what);
		let mut wrong = Vec::new();
		for turns in [false, true] {
			let mut said = vec![does(19, json!({"enabled": true})), does(20, json!({"set": {"Speed": [9, 9]}})), does(22, json!({"set": {"Speed": [12, 12]}}))];
			if !turns {
				said.extend([does(20, json!({"parent": "Bin"})), does(36, json!({"parent": "Arm"}))]);
			}
			let turned: Vec<bool> = (0..50).map(|i| turns && (20..36).contains(&i)).collect();
			let whole = particles_of(&bytes, 3, (50, 16), &said, &turned, &[], (super::Mode::Anew, true));
			assert!(whole[36].iter().any(|particle| (particle.velocity.length() - 9.0).abs() < 1e-3), "turned {turns}: {:?}", whole[36]);
			let sweeps = [("once", vec![(35, 35, true)]), ("always", (0..50).map(|i| (i, i, true)).collect()), ("in slices", (0..50).map(|i| (i, i, false)).collect::<Vec<_>>())];
			wrong.extend(all_apart(&format!("turned {turns}"), &bytes, (50, 16), &said, &turned, &sweeps, &whole));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// While an emitter waits out of the view, in a Folder or with the camera turned away, an Enabled, a Rate or a longer Lifetime comes late for a frame it was in
	/// the view in: in "covered" the Enabled, before one that was there in time and switched it off. The particles it gives from there on have the Speeds of their frames, each another one, also where the scene forgets those before the emitter is back: a
	/// second later, or without a viewer after longer than any particle lives, its clock standing still. (With one, particles age by the time they were out of
	/// its view, whatever their clock does.)
	#[test]
	fn particles_that_come_late_to_a_waiting_emitter_have_the_speeds_of_their_frames() {
		use serde_json::json;
		let speed = rbx_dom_weak::types::NumberRange::new(5.0, 5.0);
		let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
		let mut wrong = Vec::new();
		for form in ["enabled", "covered", "rate", "lifetime"] {
			let life = if form == "lifetime" { rbx_dom_weak::types::NumberRange::new(0.3, 0.3) } else { speed };
			let dust = InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Enabled", ["rate", "lifetime"].contains(&form)).with_property("Rate", if form == "rate" { 0.0f32 } else { 40.0 }).with_property("Speed", speed).with_property("Lifetime", life);
			let bytes = model(vec![part("Arm").with_child(dust), part("Leg"), InstanceBuilder::new("Folder").with_name("Bin")]);
			let does = |at: usize, what: serde_json::Value| set_at(at, at, 16, "Arm.Dust", what);
			for (place, back) in [("folder", 36), ("folder, viewed", 36), ("turned", 36), ("folder", 400)] {
				let count = back + 14;
				let mut said: Vec<Said> = (0..=30).map(|i| does(i, json!({"set": {"Speed": [5 + i, 5 + i]}}))).collect();
				if back == 400 {
					said.extend([does(20, json!({"timeScale": 0})), does(back, json!({"timeScale": 1}))]);
				}
				if form == "covered" {
					said.push(does(17, json!({"enabled": false})));
				}
				if place != "turned" {
					said.extend([does(20, json!({"parent": "Bin"})), does(back, json!({"parent": "Arm"}))]);
				}
				let turned: Vec<bool> = (0..if place == "folder" { 0 } else { count }).map(|i| place == "turned" && (20..back).contains(&i)).collect();
				let show = |said: &[Said]| particles_of(&bytes, 3, (count, 16), said, &turned, &[], (super::Mode::Anew, true));
				let before = show(&said)[back].len();
				said.push(match form {
					"rate" => set_at(25, 11, 16, "Arm.Dust", json!({"set": {"Rate": 40}})),
					"lifetime" => set_at(25, 9, 16, "Arm.Dust", json!({"set": {"Lifetime": [5, 5]}})),
					_ => set_at(25, if form == "covered" { 12 } else { 15 }, 16, "Arm.Dust", json!({"enabled": true})),
				});
				let whole = show(&said);
				assert!(whole[back].len() > before + 8 && (before == 0 || form == "lifetime"), "{form}, {place}, back at {back}: {before} and {}", whole[back].len());
				let mut speeds: Vec<i32> = whole[back].iter().map(|particle| particle.velocity.length().round() as i32).collect();
				speeds.sort_unstable();
				speeds.dedup();
				assert!(speeds.len() > 3, "{form}, {place}, back at {back}: {speeds:?}");
				let sweeps = [("once", vec![(27, 27, true)]), ("always", (26..count).map(|i| (i, i, true)).collect()), ("in slices", (26..count).map(|i| (i, i, false)).collect::<Vec<_>>())];
				wrong.extend(all_apart(&format!("{form}, {place}, back at {back}"), &bytes, (count, 16), &said, &turned, &sweeps, &whole));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// What an emitter's clock did out of the view is known once the first frame it is back in is swept: a TimeScale that comes late for that one is the one of
	/// all the time away. So a sweep up to that frame keeps what its particles were sent out with.
	#[test]
	fn a_time_scale_that_comes_late_for_the_frame_an_emitter_is_back_in_counts_for_all_the_time_away() {
		use serde_json::json;
		let does = |comes: usize, at: usize, what: serde_json::Value| set_at(comes, at, 8, "Arm.Dust", what);
		let speed = |at: usize, speed: i32| does(at, at, json!({"set": {"Speed": [speed, speed]}}));
		let turned: Vec<bool> = (0..200).map(|i| (16..176).contains(&i)).collect();
		let bytes = arm_with_rate(0.0, 20.0);
		let mut wrong = Vec::new();
		for folder in [false, true] {
			let mut said = vec![speed(6, 4), does(8, 8, json!({"emit": 3})), speed(12, 9), does(30, 30, json!({"timeScale": 0})), does(176, 176, json!({"timeScale": 1})), does(193, 176, json!({"timeScale": 0}))];
			let turned = if folder { vec![false; 200] } else { turned.clone() };
			if folder {
				said.extend([does(16, 16, json!({"parent": "Bin"})), does(176, 176, json!({"parent": "Arm"}))]);
			}
			let whole = particles_of(&bytes, 3, (200, 8), &said, &turned, &[], (super::Mode::Anew, true));
			assert!(whole[192].is_empty() && whole[193].len() == 3 && whole[193].iter().all(|particle| (particle.velocity.length() - 4.0).abs() < 1e-3), "{:?}", whole[193]);
			let sweeps = [("once", vec![(192, 176, true)]), ("twice", vec![(177, 176, true), (192, 176, true)]), ("always", (0..200_usize).map(|i| (i, i.saturating_sub(17), true)).collect()), ("in slices", (0..200_usize).map(|i| (i, i.saturating_sub(17), false)).collect())];
			wrong.extend(all_apart(&format!("folder {folder}"), &bytes, (200, 8), &said, &turned, &sweeps, &whole));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// An emitter that is switched off in the first frame out of the view gives what its Rate had left over of the step before while a particle is still out
	/// there, and whether one is goes by the TimeScale it comes back with: known only then, though the scene has forgotten the switches. What it had left over
	/// of a particle counts once it is switched on again, in the time away or after, if no Clear came between.
	#[test]
	fn a_switch_as_the_emitter_leaves_the_view_goes_by_the_time_scale_it_comes_back_with() {
		use serde_json::json;
		let does = |at: usize, what: serde_json::Value| set_at(at, at, 16, "Arm.Dust", what);
		let bytes = arm_with_rate(40.0, 0.1);
		let mut wrong = Vec::new();
		let mut given = Vec::new();
		for folder in [false, true] {
			for (form, more) in [
				("off", vec![]), ("on again", vec![does(40, json!({"enabled": true}))]), ("on there", vec![does(28, json!({"enabled": true}))]),
				("on and off there", vec![does(23, json!({"enabled": true})), does(26, json!({"enabled": false})), does(40, json!({"enabled": true}))]),
				("cleared there", vec![does(23, json!({"clear": true})), does(40, json!({"enabled": true}))]), ("a Clear before", vec![does(17, json!({"clear": true}))]),
			] {
				for scale in [0.0, 0.5, 1.0] {
					let mut said = vec![does(0, json!({"enabled": false})), does(18, json!({"emit": 2})), does(19, json!({"enabled": true})), does(20, json!({"enabled": false})), does(30, json!({"timeScale": scale}))];
					said.extend(more.clone());
					said.extend((0..50).map(|i| does(i, json!({"set": {"Speed": [i + 1, i + 1]}}))));
					if folder {
						said.extend([does(20, json!({"parent": "Bin"})), does(36, json!({"parent": "Arm"}))]);
					}
					said.sort_by_key(|said| said.comes);
					let turned: Vec<bool> = (0..50).map(|i| !folder && (20..36).contains(&i)).collect();
					let whole = particles_of(&bytes, 3, (50, 16), &said, &turned, &[], (super::Mode::Anew, true));
					given.push((form, scale, whole[36].len()));
					let sweeps = [("once", vec![(25, 25, true)]), ("twice", vec![(25, 25, true), (33, 33, true)]), ("as it is back", vec![(25, 21, true), (36, 36, true)]), ("always", (0..50).map(|i| (i, i, true)).collect()), ("in slices", (0..50).map(|i| (i, i, false)).collect())];
					wrong.extend(all_apart(&format!("{form}, folder {folder}, by {scale}"), &bytes, (50, 16), &said, &turned, &sweeps, &whole));
				}
			}
		}
		assert!(given.contains(&("off", 0.0, 3)) && given.contains(&("off", 1.0, 0)), "{given:?}");
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// The same where the emitter is drawn as it is back, by a TimeScale that a late one takes back: its Rate then went by a clock that wasn't settled, and a
	/// sweep doesn't go by that. By its longest Lifetime, as that is changed later, the burst's particles could still be out, and it was away for longer than any
	/// lives, so that only what held in the frames they can be from is kept.
	#[test]
	fn a_switch_as_the_emitter_leaves_the_view_goes_by_a_time_scale_that_comes_late_for_the_frame_it_is_back_in() {
		use serde_json::json;
		let bytes = arm_with_rate(40.0, 0.2);
		let mut wrong = Vec::new();
		for folder in [false, true] {
			for (first, late) in [(1.0, 0.0), (0.0, 1.0)] {
				let does = |at: usize, what: serde_json::Value| set_at(at, at, 8, "Arm.Dust", what);
				let mut said = vec![does(0, json!({"enabled": false})), does(14, json!({"emit": 2})), does(15, json!({"enabled": true})), does(16, json!({"enabled": false})), does(30, json!({"timeScale": 0})), does(33, json!({"set": {"Lifetime": [0.3, 0.3]}}))];
				said.extend([does(190, json!({"timeScale": first})), set_at(192, 190, 8, "Arm.Dust", json!({"timeScale": late}))]);
				said.extend((0..200).map(|i| does(i, json!({"set": {"Speed": [i + 1, i + 1]}}))));
				if folder {
					said.extend([does(16, json!({"parent": "Bin"})), does(190, json!({"parent": "Arm"}))]);
				}
				said.sort_by_key(|said| said.comes);
				let turned: Vec<bool> = (0..200).map(|i| !folder && (16..190).contains(&i)).collect();
				let whole = particles_of(&bytes, 3, (200, 8), &said, &turned, &[], (super::Mode::Anew, true));
				assert_eq!([191, 192].map(|i: usize| whole[i].len()), if late == 0.0 { [0, 3] } else { [3, 0] }, "folder {folder}, {first} and {late}");
				let sweeps = [("once", vec![(190, 190, true)]), ("later", vec![(191, 190, true)]), ("twice", vec![(25, 25, true), (191, 190, true)]), ("always", (0..200_usize).map(|i| (i, i.saturating_sub(2), true)).collect()), ("in slices", (0..200_usize).map(|i| (i, i.saturating_sub(2), false)).collect())];
				wrong.extend(all_apart(&format!("folder {folder}, {first} and {late}"), &bytes, (200, 8), &said, &turned, &sweeps, &whole));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// The flights of particles out of the view, through 300 changes of the Acceleration that are forgotten, go by the TimeScale for the frame their emitter is
	/// back in, also by one that comes late for it: once they are drawn by another one, and where by that none was left.
	#[test]
	fn a_flight_goes_by_a_time_scale_that_comes_late_for_the_frame_its_emitter_is_back_in() {
		use serde_json::json;
		let does = |comes: usize, at: usize, what: serde_json::Value| set_at(comes, at, 8, "Arm.Dust", what);
		let viewed = [false; 670];
		let mut wrong = Vec::new();
		for (first, late) in [(1.0, 0.1), (0.1, 0.0), (0.0, 0.2), (0.2, 0.05)] {
			// (the clock its Lifetime is also held to goes on as it was before it left)
			let mut said = vec![does(4, 4, json!({"emit": 3})), does(5, 5, json!({"timeScale": 0.001})), does(10, 10, json!({"parent": "Bin"}))];
			said.extend((41..=340).map(|i| does(i, i, json!({"set": {"Acceleration": [(i % 7) as i32 - 3, (i % 3) as i32 - 1, i % 5]}}))));
			said.extend([does(640, 640, json!({"parent": "Arm"})), does(640, 640, json!({"timeScale": first})), does(646, 640, json!({"timeScale": late}))]);
			let whole = particles_of(&arm_and_bin(20.0), 2, (670, 8), &said, &viewed, &[], (super::Mode::Anew, true));
			assert!(whole[645].len() == if first == 1.0 { 0 } else { 3 } && whole[646].len() == 3, "{first}, {late}: {} and {}", whole[645].len(), whole[646].len());
			let sweeps = [("once", vec![(600, 600, true)]), ("as it is back", vec![(600, 600, true), (642, 640, true)]), ("always", (10..670).map(|i| (i, i - 7, true)).collect::<Vec<_>>())];
			for (way, sweeps) in sweeps {
				let seen = particles_of(&arm_and_bin(20.0), 2, (670, 8), &said, &viewed, &sweeps, (super::Mode::Kept, true));
				wrong.extend(first_apart(&seen, &whole).map(|apart| format!("{first}, {late}, {way}: {apart:?}")));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// Random scenes around the two ends of the times an emitter is out of the view, in a Folder or with the camera turned away: switches, calls, TimeScales and
	/// sets right before, in and after the frames it leaves in and is back in, in time and late, and for the last of them a late key of the camera; with lives
	/// shorter and longer than these times; and sweeps up to these very frames and one beside them.
	#[test]
	fn a_scene_that_forgets_up_to_the_ends_of_the_time_away_draws_particles_as_one_made_anew() {
		let mut wrong = Vec::new();
		let mut most = 0;
		for seed in (0..24_u64).chain([29, 41, 45, 47, 56, 106]) {
			let (bytes, said, turned, sweeps) = around_the_ends(seed);
			let times = (turned.len(), if seed.is_multiple_of(2) { 16 } else { 8 });
			let whole = particles_of(&bytes, 3, times, &said, &turned, &[], (super::Mode::Anew, true));
			most = most.max(whole.iter().map(Vec::len).max().unwrap());
			wrong.extend(all_apart(&format!("seed {seed}"), &bytes, times, &said, &turned, &[sweeps], &whole));
		}
		assert!(most > 4, "{most}");
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// One of those scenes: its file, what it is told, where the camera is turned away and its sweeps.
	fn around_the_ends(seed: u64) -> (Vec<u8>, Vec<Said>, Vec<bool>, Way<'static>) {
		use serde_json::json;
		let (count, fps) = (110, if seed.is_multiple_of(2) { 16 } else { 8 });
		let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x6A09_E667);
		for _ in 0..4 {
			random.next();
		}
		let life = [0.1, 0.1, 0.15, 0.2, 0.3, 0.5, 3.0, 20.0][(random.next() % 8) as usize];
		let bytes = arm_with_rate([40.0, 40.0, 13.0, 0.0][(random.next() % 4) as usize], life);
		let does = |comes: usize, at: usize, what: serde_json::Value| set_at(comes, at, fps, "Arm.Dust", what);
		let (mut said, mut sweeps, mut cut) = (Vec::new(), Vec::new(), 0usize);
		if random.chance(50) {
			said.push(does(0, 0, json!({"enabled": false})));
		}
		// (the frames it leaves in and is back in, and what is told and swept around them: it gives some and is switched off as it leaves, or its clock is set
		// late for the frame it is back in)
		let (mut ends, mut folders, mut turned, mut at) = (Vec::new(), Vec::new(), vec![false; count], 0);
		let (mut told, mut forgets) = (Vec::new(), vec![None; count]);
		let scale = |random: &mut Random| {
			let scale = [0.0, 0.0, 0.1, 0.25, 1.0][(random.next() % 5) as usize];
			json!({"timeScale": scale})
		};
		loop {
			let leaves = at + 3 + random.next() as usize % 12;
			let back = leaves + 1 + random.next() as usize % if random.chance(30) { 40 } else { 10 };
			if back + 4 >= count {
				break;
			}
			if random.chance(40) {
				folders.extend([(leaves, "Bin"), (back, "Arm")]);
			} else {
				turned[leaves..back].fill(true);
			}
			let within = |random: &mut Random, from: usize, to: usize| from + random.next() as usize % (to - from).max(1);
			// (an Emit as long before it leaves as its particles live, and it is on for the frame before only: a slower clock decides after the sweep)
			let calls = leaves.saturating_sub((life * fps as f32).ceil() as usize);
			if random.chance(60) && calls > at {
				told.extend([(calls, json!({"enabled": false})), (calls, json!({"emit": 1 + random.next() % 3})), (leaves - 1, json!({"enabled": true})), (leaves, json!({"enabled": false}))].map(|(at, what)| (at, at, what)));
				let sweeps = within(&mut random, leaves, back);
				forgets[sweeps] = Some((leaves + random.next() as usize % 2).min(sweeps));
				let comes = within(&mut random, sweeps + 1, back);
				told.push((comes, comes, scale(&mut random)));
			}
			// (its clock slow as it leaves and not as it is back, which a late one takes back after the sweep)
			if random.chance(60) {
				let sweeps = back + random.next() as usize % 3;
				forgets[sweeps] = Some((back - 1 + random.next() as usize % 3).min(sweeps));
				told.extend([(leaves, leaves, scale(&mut random)), (back, back, json!({"timeScale": 1})), (sweeps + 1, back, scale(&mut random))]);
			}
			ends.extend([leaves, back]);
			at = back;
		}
		let what = |random: &mut Random| match random.next() % 13 {
			0..=2 => json!({"enabled": true}),
			12 => {
				let life = [0.1, 0.2, 0.4][(random.next() % 3) as usize];
				json!({"set": {"Lifetime": [life, life]}})
			}
			3..=5 => json!({"enabled": false}),
			6 | 7 => json!({"emit": 1 + random.next() % 3}),
			8 => json!({"clear": true}),
			_ => scale(random),
		};
		let always = random.chance(15);
		for i in 0..count {
			for &(_, to) in folders.iter().filter(|&&(at, _)| at == i) {
				said.push(does(i, i, json!({"parent": to})));
			}
			if random.chance(60) {
				let v = random.next() % 30;
				said.push(does(i, i, if random.chance(70) { json!({"set": {"Speed": [v, v]}}) } else { json!({"set": {"Acceleration": [v, 0, 0]}}) }));
			}
			let near = |at: usize, by: usize| ends.iter().any(|&end| end.abs_diff(at) <= by);
			if random.chance(if near(i, 2) { 20 } else { 3 }) {
				said.push(does(i, i, what(&mut random)));
			}
			// (what comes late is for no frame before the last cut)
			said.extend(told.iter().filter(|&&(comes, at, _)| comes == i && at >= cut).map(|(_, at, what)| does(i, *at, what.clone())));
			let open: Vec<usize> = (cut.max(i.saturating_sub(24))..i).filter(|&at| near(at, 1)).collect();
			if !open.is_empty() && random.chance(15) {
				let at = open[random.next() as usize % open.len()];
				said.push(does(i, at, what(&mut random)));
			}
			// (nor is the camera's key for the frame before it goes to the Folder: it isn't looked for again then)
			if i > cut && near(i - 1, 1) && !folders.contains(&(i, "Bin")) && random.chance(6) {
				said.push(camera_at(i, i - 1, fps, !turned[i - 1]));
			}
			let to = if always { i.checked_sub(1) } else { forgets[i].or_else(|| (cut + 1..=i).filter(|&to| near(to, 1)).nth(random.next() as usize % 4).filter(|_| random.chance(5))) };
			if let Some(to) = to.filter(|&to| to > cut) {
				cut = to;
				sweeps.push((i, cut, random.chance(80)));
			}
		}
		(bytes, said, turned, ("", sweeps))
	}

	/// Random scenes with one emitter: sets of all that places, launches or moves its particles, its part moved by sets or by Motion, its
	/// parent changed, its clock slowed and stopped for longer than any particle lives, and things that come late for moments after what was forgotten:
	/// those sets, and an Enabled, a Rate, a Lifetime, a Clear or a TimeScale, which others that come in time can cover. In one scene of three nothing sets
	/// the Rate, so what is left over of a particle when the emitter is switched off counts once it is on again.
	#[test]
	fn a_scene_that_forgets_draws_particles_as_one_made_anew() {
		use serde_json::json;
		let count = 230;
		let mut wrong = Vec::new();
		let mut most = 0;
		// (in 222 and 313 an emitter waits in the Folder, out of the view, and its TimeScale is set to 0 there: its particles don't age all that time)
		for seed in (0..24_u64).chain([222, 313, 472, 535, 540, 629, 776]) {
			let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x5851_F42D);
			for _ in 0..4 {
				random.next();
			}
			let (tip, keys, busy) = (random.chance(40), random.chance(40), random.chance(50));
			let life = [3.0, 8.0, 20.0][(random.next() % 3) as usize];
			let constant = seed % 3 == 2;
			let (bytes, home) = arm_leg_and_bin_with_rate(tip, life, if constant { 3.0 } else { 0.0 });
			let dust = format!("{home}.Dust");
			let way = random.next() % 4;
			let window = (random.next() % 24) as usize;
			let lates = random.chance(70);
			let (mut said, mut sweeps, mut cut) = (Vec::new(), Vec::new(), 0);
			let (mut away, mut slow) = (false, false);
			// (what switches it: by a chance of its own)
			let mut switches = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x2545_F491);
			for _ in 0..4 {
				switches.next();
			}
			// (and what slows its clock late)
			let mut clocks = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1234_5678);
			for _ in 0..4 {
				clocks.next();
			}
			let jumps = seed >= 400;
			let mut leaves = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x0F0F_A5A5);
			for _ in 0..4 {
				leaves.next();
			}
			let mut gone = None;
			for i in 0..count {
				let say = |said: &mut Vec<Said>, random: &mut Random, comes: usize, at: usize| {
					let n = |random: &mut Random, most: u64| (random.next() % most) as i64;
					let place = |random: &mut Random| json!([n(random, 12), n(random, 5), n(random, 5), 1, 0, 0, 0, 1, 0, 0, 0, 1]);
					match random.next() % if tip { 13 } else { 12 } {
						0 => { let v = n(random, 12); said.push(set_at(comes, at, 8, &dust, json!({"set": {"Speed": [v, v]}}))) }
						1 => { let v = n(random, 90); said.push(set_at(comes, at, 8, &dust, json!({"set": {"Rotation": [v, v]}}))) }
						2 => { let v = [n(random, 9) - 4, n(random, 9) - 4, n(random, 9) - 4]; said.push(set_at(comes, at, 8, &dust, json!({"set": {"Acceleration": v}}))) }
						3 => { let v = [0, 1, 2, -1, -2, 1][n(random, 6) as usize]; said.push(set_at(comes, at, 8, &dust, json!({"set": {"Drag": v}}))) }
						4 => { let v = random.chance(50); said.push(set_at(comes, at, 8, &dust, json!({"set": {"LockedToPart": v}}))) }
						5 => { let v = n(random, 6); said.push(set_at(comes, at, 8, &dust, json!({"set": {"EmissionDirection": v}}))) }
						6 => { let v = n(random, 2); said.push(set_at(comes, at, 8, &dust, json!({"set": {"VelocityInheritance": v}}))) }
						7 => { let v = [1 + n(random, 8), 1, 1 + n(random, 3)]; said.push(set_at(comes, at, 8, "Arm", json!({"set": {"Size": v}}))) }
						8 | 9 if keys => {
							let x = n(random, 12);
							// (one Motion a target in a frame, as recordings have it)
							said.retain(|said| comes > 0 || !said.key);
							said.push(key_at(comes, at, 8, "Arm", x as f64));
						}
						8 | 9 => { let v = place(random); said.push(set_at(comes, at, 8, "Arm", json!({"set": {"CFrame": v}}))) }
						10 => { let v = place(random); said.push(set_at(comes, at, 8, "Leg", json!({"set": {"CFrame": v}}))) }
						11 => { let v = 1 + n(random, 2); said.push(set_at(comes, at, 8, &dust, json!({"emit": v}))) }
						_ => { let v = place(random); said.push(set_at(comes, at, 8, "Arm.Tip", json!({"set": {"CFrame": v}}))) }
					}
				};
				if i == 0 && random.chance(40) {
					let rate = 1 + random.next() % 4;
					if !constant {
						said.push(set_at(0, 0, 8, &dust, json!({"set": {"Rate": rate}})));
					}
				}
				if i == 0 && keys {
					said.push(key_at(0, 0, 8, "Arm", 0.0));
				}
				if [2, 5, 9].contains(&i) {
					said.push(set_at(i, i, 8, &dust, json!({"emit": 2})));
				}
				if random.chance(if busy { 60 } else { 15 }) {
					say(&mut said, &mut random, i, i);
				}
				if lates && i > cut + 1 && random.chance(8) {
					let back = 1 + random.next() as usize % (i - cut - 1).min(if random.chance(30) { 400 } else { 20 });
					say(&mut said, &mut random, i, i - back);
				}
				if lates && i > cut + 1 && switches.chance(8) {
					let at = if switches.chance(35) { i } else { i - 1 - switches.next() as usize % (i - cut - 1).min(12) };
					let what = match switches.next() % 6 {
						0 => json!({"enabled": true}),
						1 => json!({"enabled": false}),
						kind @ (2 | 3) if constant => json!({"enabled": kind == 2}),
						2 | 3 => json!({"set": {"Rate": switches.next() % 5}}),
						4 => json!({"set": {"Lifetime": vec![[1, 3, 8, 20][(switches.next() % 4) as usize]; 2]}}),
						_ => json!({"clear": true}),
					};
					said.push(set_at(i, at, 8, &dust, what));
				}
				if lates && i > cut + 1 && clocks.chance(4) {
					let back = clocks.next() as usize % (i - cut - 1).min(24);
					let scale = [0.0, 0.0, 0.25, 1.0][(clocks.next() % 4) as usize];
					said.push(set_at(i, i - back, 8, &dust, json!({"timeScale": scale})));
				}
				// (in a scene for that: what is for a moment before it leaves comes late in that very step, calls have waited out of the view, and one sweep
				// goes past all of it)
				if jumps {
					if i % 23 > 15 && !away && leaves.chance(30) {
						said.push(set_at(i, i, 8, &dust, json!({"emit": 2})));
					}
					if gone.is_some_and(|gone| i > gone) && leaves.chance(20) {
						cut = cut.max(i - leaves.next() as usize % 4);
						sweeps.push((i, cut, true));
						gone = None;
					}
				}
				if random.chance(if slow { 1 } else { 6 }) {
					let scale = if slow { 1.0 } else { [0.0, 0.0, 0.5][(random.next() % 3) as usize] };
					slow = !slow;
					said.push(set_at(i, i, 8, &dust, json!({"timeScale": scale})));
				}
				if random.chance(if away { 2 } else { 6 }) {
					let to = if away { [home, "Leg"][(random.next() % 2) as usize] } else { ["Bin", "Bin", "Leg", home][(random.next() % 4) as usize] };
					// (its path in the file stays its target)
					said.push(set_at(i, i, 8, &dust, json!({"parent": to})));
					if jumps && to == "Bin" && !away && i > cut + 1 {
						let at = i - 1 - leaves.next() as usize % (i - cut - 1).min(16);
						let scale = [0.0, 0.5, 1.0][(leaves.next() % 3) as usize];
						said.push(set_at(i, at, 8, &dust, match leaves.next() % 4 {
							0 | 1 => json!({"clear": true}),
							2 => json!({"timeScale": scale}),
							_ => json!({"enabled": leaves.chance(50)}),
						}));
						gone = Some(i);
					}
					away = to == "Bin";
				}
				if random.chance(1) && random.chance(30) {
					said.push(set_at(i, i, 8, &dust, json!({"clear": true})));
				}
				let sweep = match way {
					_ if jumps => None,
					0 => random.chance(3).then(|| cut + random.next() as usize % (i + 1 - cut)),
					1 => Some(i),
					_ => Some(i.saturating_sub(window)),
				};
				if let Some(to) = sweep.filter(|&to| to > 0) {
					cut = cut.max(to);
					sweeps.push((i, cut, way != 3));
				}
			}
			// (a camera, turned away for a while now and then)
			let mut turned = Vec::new();
			if jumps {
				turned.extend((0..count).map(|i| i % 23 > 15));
			} else if random.chance(40) {
				let mut away = false;
				turned.extend((0..count).map(|_| { away ^= random.chance(if away { 12 } else { 4 }); away }));
			}
			let whole = particles_of(&bytes, 3, (count, 8), &said, &turned, &[], (super::Mode::Anew, true));
			most = most.max(whole.iter().map(Vec::len).max().unwrap());
			wrong.extend(all_apart(&format!("seed {seed}"), &bytes, (count, 8), &said, &turned, &[("", sweeps)], &whole));
		}
		assert!(most > 4, "{most}");
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A particle goes by the part its Attachment is on now, as a scene made anew has it: with the Velocity that one was said to have as the particle was emitted
	/// from the other. The Attachment gets there before what is that long ago is forgotten, or after, its clock standing still, and both parts had that Velocity
	/// then ("both") or only the other one.
	#[test]
	fn a_told_velocity_stays_once_the_attachment_is_on_another_part() {
		use serde_json::json;
		let (bytes, _) = arm_leg_and_bin(true, 20.0);
		let does = |at: usize, target: &str, what: serde_json::Value| set_at(at, at, 16, target, what);
		let mut wrong = Vec::new();
		for (goes, both) in [(10, false), (405, false), (10, true), (405, true)] {
			let mut said = vec![
				does(0, "Arm.Tip.Dust", json!({"set": {"VelocityInheritance": 1}})),
				does(4, "Leg", json!({"set": {"Velocity": [0, 0, 7]}})),
				does(5, "Arm.Tip.Dust", json!({"emit": 1})),
				does(6, "Arm.Tip.Dust", json!({"timeScale": 0.0})),
				does(8, "Leg", json!({"set": {"Velocity": [0, 0, 0]}})),
				does(goes, "Arm.Tip", json!({"parent": "Leg"})),
			];
			if both {
				said.push(does(4, "Arm", json!({"set": {"Velocity": [0, 0, 7]}})));
			}
			let whole = particles_of(&bytes, 3, (410, 16), &said, &[], &[], (super::Mode::Anew, true));
			assert!(whole[409].len() == 1 && whole[409][0].velocity.z > 6.9, "{:?}", whole[409]);
			wrong.extend(all_apart(&format!("gets there in {goes}, both {both}"), &bytes, (410, 16), &said, &[], &[("once", vec![(400, 396, true)])], &whole));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// The same where it gets there between two slices of what is forgotten, which go by one answer.
	#[test]
	fn a_told_velocity_stays_as_the_attachment_moves_between_two_slices() {
		use serde_json::json;
		let (bytes, _) = arm_leg_and_bin(true, 20.0);
		let does = |at: usize, target: &str, what: serde_json::Value| set_at(at, at, 16, target, what);
		let mut said = vec![
			does(0, "Arm.Tip.Dust", json!({"set": {"VelocityInheritance": 1}})),
			does(4, "Leg", json!({"set": {"Velocity": [0, 0, 7]}})),
			does(5, "Arm.Tip.Dust", json!({"emit": 1})),
			does(8, "Leg", json!({"set": {"Velocity": [0, 0, 0]}})),
			does(99, "Arm.Tip", json!({"parent": "Leg"})),
		];
		said.extend((0..110).map(|i| key_at(i, i, 16, "Leg", 30.0)));
		let whole = particles_of(&bytes, 3, (110, 16), &said, &[], &[], (super::Mode::Anew, true));
		assert_eq!(whole[109].len(), 1);
		let wrong = all_apart("between slices", &bytes, (110, 16), &said, &[], &[("in slices", (98..110).map(|i| (i, i - 4, false)).collect())], &whole);
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// One that is LockedToPart stays where it was as physics took the part its emitter is on now, long ago. The emitter got to it after that, before what is
	/// that long ago is forgotten or after, or stays on its own, which physics took before 300 others; and it is LockedToPart all along, or only at the end.
	#[test]
	fn a_locked_particle_stays_where_physics_took_the_part_its_emitter_went_to() {
		use serde_json::json;
		let bytes = arm_leg_and_rig(600);
		let does = |at: usize, what: serde_json::Value| set_at(at, at, 16, "Arm.Tip.Dust", what);
		let mut wrong = Vec::new();
		for (goes, locked) in [(Some(60), 0), (Some(405), 0), (None, 0), (Some(60), 406), (Some(405), 406), (None, 406)] {
			let mut said = vec![does(locked, json!({"set": {"LockedToPart": true}})), does(5, json!({"emit": 1})), does(8, json!({"timeScale": 0.0}))];
			said.extend(goes.map(|goes| does(goes, json!({"parent": "Leg"}))));
			for i in 0..410 {
				let (mut arm, mut leg) = (key_at(i, i, 16, "Arm", (i * i % 11) as f64), key_at(i, i, 16, "Leg", 30.0));
				(if goes.is_some() { &mut leg } else { &mut arm }).what["physicsFrom"] = json!(20.0 / 16.0);
				said.extend([arm, leg]);
			}
			if goes.is_none() {
				// (each at a moment of its own after the part the emitter is on, far more than 256 of them over 20 s ago)
				said.extend((0..600).map(|i| {
					let mut said = taken_at(21 + i / 8, 16, i);
					said.what["physicsFrom"] = json!((21.0 + i as f64 / 8.0) / 16.0);
					said
				}));
			}
			let whole = particles_of(&bytes, 3, (410, 16), &said, &[], &[], (super::Mode::Anew, true));
			assert_eq!(whole[409].len(), 1);
			let sweeps = [("once", vec![(400, 396, true)]), ("in slices", (396..410).map(|i| (i, i - 4, false)).collect())];
			wrong.extend(all_apart(&format!("gets there in {goes:?}, locked in {locked}"), &bytes, (410, 16), &said, &[], &sweeps, &whole));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// Physics takes the part `Bin.Part<index>` in the frame `at`.
	fn taken_at(at: usize, rate: usize, index: usize) -> Said {
		let mut said = key_at(at, at, rate, &format!("Bin.Part{index}"), 50.0);
		said.what["physicsFrom"] = serde_json::json!(at as f64 / rate as f64);
		said
	}

	/// A ForceField gets to a character between two slices that go by one answer: back from a Folder, as its torso is, with its character from out of the
	/// world, from another one, or Visible again. The torso's past is kept from then on, as the places of all its particles go by it. Another emitter makes
	/// the answer stand.
	#[test]
	fn a_force_field_back_in_its_character_between_two_slices_keeps_its_places() {
		use serde_json::json;
		let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
		let folder = |name: &str| InstanceBuilder::new("Folder").with_name(name);
		let body = InstanceBuilder::new("Model").with_name("Body").with_child(part("Torso")).with_child(InstanceBuilder::new("ForceField").with_name("Shield"));
		let bytes = model(vec![
			part("Arm").with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 4.0f32)),
			folder("Set").with_child(body).with_child(InstanceBuilder::new("Model").with_name("Other").with_child(part("Torso"))),
			folder("Bin"),
		]);
		let mut wrong = Vec::new();
		let to = |parent: &str| json!({"parent": parent});
		for (case, target, away, home) in [
			("itself", "Set.Body.Shield", to("Bin"), to("Set.Body")), ("its character", "Set.Body", to(""), to("Set")), ("its torso", "Set.Body.Torso", to("Bin"), to("Set.Body")),
			("from another character", "Set.Body.Shield", to("Set.Other"), to("Set.Body")), ("Visible", "Set.Body.Shield", json!({"set": {"Visible": false}}), json!({"set": {"Visible": true}})),
		] {
			let shown = |mode: super::Mode, (fast, single): (bool, bool), sweeps: std::ops::Range<usize>| {
				let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast).with_single_doc(single);
				let parents = [const { String::new() }; 3];
				(0..110).map(|i| {
					let moves = [key_at(i, i, 16, "Arm", 0.0), key_at(i, i, 16, "Set.Body.Torso", i as f64), key_at(i, i, 16, "Set.Other.Torso", 50.0)];
					let actions: Vec<_> = [(40, &away), (99, &home)].into_iter().filter(|goes| goes.0 == i).map(|(at, what)| set_at(at, at, 16, target, what.clone()).what).collect();
					let playback = serde_json::to_vec(&json!({"frames": [i as f64 / 16.0], "motion": moves.iter().map(|said| &said.what).collect::<Vec<_>>(), "actions": actions})).unwrap();
					live.push(LiveFrame { scene: (i == 0).then_some(&bytes[..]), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
					if mode == super::Mode::Anew {
						live.scans = None;
					}
					live.reuse = None;
					let seen: Vec<_> = live.frame().unwrap().particles.iter().flat_map(crate::render::particles::simulate).collect();
					if sweeps.contains(&i) {
						live.forget_before((i - 4) as f32 / 16.0);
					}
					seen
				}).collect::<Vec<_>>()
			};
			let whole = shown(super::Mode::Anew, (true, true), 0..0);
			assert!(whole[100].len() > 15, "{case}: {}", whole[100].len());
			for kept in WAYS_KEPT {
				// (the torso's slice is the second one: in the frame it is back in, or the next)
				for first in 98..100 {
					if let Some((i, how)) = first_apart(&shown(super::Mode::Kept, kept, first..110), &whole) {
						wrong.push(format!("{case}, kept {kept:?}, slices from {first} on, frame {i}: {how}"));
					}
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// Whether an emitter with particles from long ago reads what was set is looked up once for each set, however many such emitters there are: a parent, what is
	/// set by class, or their own part's CFrame.
	#[test]
	fn a_set_is_looked_up_once_however_many_emitters_wait() {
		use serde_json::json;
		for kind in ["a parent", "by class", "their part"] {
			let looked = [10, 200].map(|emitters: usize| {
				let life = rbx_dom_weak::types::NumberRange::new(20.0, 20.0);
				let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
				let dust = |i: usize| InstanceBuilder::new("ParticleEmitter").with_name(format!("Dust{i}")).with_property("Rate", 0.0f32).with_property("Lifetime", life);
				let bytes = model(vec![(0..emitters).fold(part("Arm"), |arm, i| arm.with_child(dust(i))), part("Leg"), InstanceBuilder::new("Folder").with_name("Bin")]);
				// (what is the same with any sets, like the frames an emitter's Rate is gone through, is in both)
				let went = [300, 600].map(|sets: usize| {
					let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_history_fast(true);
					for i in 0..1000 {
						let mut actions: Vec<Said> = (0..emitters).filter(|emitter| i == 2 + emitter % 8).map(|emitter| set_at(i, i, 16, &format!("Arm.Dust{emitter}"), json!({"emit": 1}))).collect();
						match i {
							12 => actions.push(set_at(i, i, 16, "Arm", json!({"class": "ParticleEmitter", "timeScale": 0}))),
							_ if i < 20 || i >= 20 + sets => {}
							_ => actions.push(match kind {
								"a parent" => set_at(i, i, 16, "Leg", json!({"parent": if i % 2 == 0 { "Bin" } else { "" }})),
								"by class" => set_at(i, i, 16, "Leg", json!({"class": "ParticleEmitter", "set": {"Brightness": i % 7}})),
								_ => set_at(i, i, 16, "Arm", json!({"set": {"CFrame": [i % 7, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}})),
							}),
						}
						let playback = serde_json::to_vec(&json!({"frames": [i as f64 / 16.0], "motion": [], "actions": actions.iter().map(|said| &said.what).collect::<Vec<_>>()})).unwrap();
						let parents = [const { String::new() }; 3];
						live.push(LiveFrame { scene: (i == 0).then_some(&bytes[..]), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
					}
					assert_eq!(live.frame().unwrap().particles.len(), emitters);
					let before = crate::scene::playback::visits();
					live.forget_before_all(61.0);
					crate::scene::playback::visits() - before
				});
				went[1] - went[0]
			});
			assert!(looked[0] >= 300 && looked[1] < looked[0] + 300, "{kind}: {looked:?}");
		}
	}

	/// Random scenes with a wind on an emitter whose clock stands still, or nearly so, for most of 70 seconds: what moves its particles is set in hundreds of
	/// frames, its part turns by keys, by sets or by physics, and it is out of the view for a while, by the camera or in a Folder, or is moved to another part, or
	/// to a Folder and back, in every frame. The wind turns now and then, also late. From seed 2000 on its Attachment gets to another part that goes by keys or
	/// physics, which lets go of them again in 8 of the 24, and in 13 the particles take over the Velocity that the parts are said to have.
	#[test]
	fn a_scene_that_forgets_draws_what_the_wind_blows_on_as_one_made_anew() {
		use serde_json::json;
		let count = 560;
		let mut wrong = Vec::new();
		let (mut most, mut back) = (0, 0);
		// (in 1015 and 1223 physics has the part as the emitter goes to a Folder, its clock standing still)
		for seed in (0..24_u64).chain([1015, 1223]).chain(2000..2024) {
			let two = seed >= 2000;
			let (home, dust) = if two { ("Arm.Tip", "Arm.Tip.Dust") } else { ("Arm", "Arm.Dust") };
			let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x3C6E_F372);
			for _ in 0..4 {
				random.next();
			}
			let bytes = arm_in_wind(Vector3::new((random.next() % 20) as f32 - 9.0, 0.0, (random.next() % 5) as f32), two);
			let does = |at: usize, what: serde_json::Value| set_at(at, at, 8, dust, what);
			let pick = |random: &mut Random, from: &[f64]| from[random.next() as usize % from.len()];
			let locked = random.chance(70);
			let mut said = vec![does(0, json!({"set": {"Drag": pick(&mut random, &[0.3, 1.0, 1.0, 4.0, 0.0, -0.1]), "LockedToPart": locked}}))];
			for _ in 0..3 {
				said.push(does(2 + random.next() as usize % 20, json!({"emit": 1})));
			}
			let scales = [0.0, 0.002, 0.01, 0.02];
			let slow = 8 + random.next() as usize % 12;
			said.push(does(slow, json!({"timeScale": pick(&mut random, &scales)})));
			// (how its part goes: still, by keys or sets in every frame, and when physics takes it)
			let (moves, by, physics) = (random.next() % 4, 0.01 * (random.next() % 12) as f64, random.chance(25).then(|| random.next() % 60));
			for i in 0..count {
				let mut pose = turned_at(i, 8, "Arm", (i as f64 * 0.1).sin() * 3.0, i as f64 * by);
				match moves {
					0 => break,
					1 => said.push(set_at(i, i, 8, "Arm", json!({"set": {"CFrame": pose.what["keys"][0]["cframe"]}}))),
					_ => {
						if let Some(from) = physics {
							pose.what["physicsFrom"] = json!(from as f64 / 8.0);
						}
						said.push(pose);
					}
				}
			}
			let (from, often) = (10 + random.next() as usize % 40, 50 + random.next() % 51);
			for i in from..from + 330 {
				if random.chance(often) {
					let n = |random: &mut Random| (random.next() % 9) as i64 - 4;
					let pull = [n(&mut random), n(&mut random), n(&mut random)];
					said.push(does(i, json!({"set": {"Acceleration": pull}})));
				}
			}
			for _ in 0..random.next() % 4 {
				let at = random.next() as usize % 500;
				said.push(does(at, [json!({"set": {"Drag": pick(&mut random, &[0.5, 2.0, 0.0])}}), json!({"set": {"LockedToPart": random.chance(60)}}), json!({"emit": 1})][random.next() as usize % 3].clone()));
			}
			let (leaves, returns) = (slow + random.next() as usize % 30, 480 + random.next() as usize % 60);
			let stays = if two { leaves + 20 } else { returns };
			let mut turned = vec![false; if random.chance(80) { count } else { 0 }];
			match random.next() % 6 {
				0 | 1 if !turned.is_empty() => turned[leaves..returns].fill(true),
				0..=2 => said.extend([does(leaves, json!({"parent": "Bin"})), does(returns, json!({"parent": home}))]),
				3 | 4 => {
					let other = ["Bin", "Bin.In", "Bin.Leg"][random.next() as usize % 3];
					let one = if random.chance(50) { home } else { "Bin" };
					said.extend((leaves..stays).map(|i| does(i, json!({"parent": if i.is_multiple_of(2) { one } else { other }}))));
					said.push(does(stays, json!({"parent": home})));
				}
				_ => {}
			}
			if random.chance(50) {
				said.push(does(returns, json!({"timeScale": pick(&mut random, &scales)})));
			}
			for _ in 0..random.next() % 3 {
				let at = random.next() as usize % count;
				said.push(set_at(at, at, 8, "Terrain", json!({"set": {"GlobalWind": [random.next() % 9, 0, random.next() % 30]}})));
			}
			let window = 1 + random.next() as usize % 24;
			let sweeps = match random.next() % 3 {
				0 => vec![(returns - 5, returns - 5, true)],
				way => (window..count).map(|i| (i, i - window, way == 1)).collect(),
			};
			if two {
				let (physics, told) = (random.chance(60).then(|| random.next() % 90), random.chance(50));
				for i in 0..count {
					let mut pose = turned_at(i, 8, "Bin.Leg", 30.0 + (i as f64 * 0.17).sin() * 4.0, i as f64 * 0.03);
					if let Some(from) = physics {
						pose.what["physicsFrom"] = json!(from as f64 / 8.0);
					}
					said.push(pose);
				}
				for part in ["Arm", "Bin.Leg", "Arm", "Bin.Leg", "Arm", "Bin.Leg"].into_iter().filter(|_| told) {
					let at = random.next() as usize % 30;
					said.push(set_at(at, at, 8, part, json!({"set": {"Velocity": [random.next() % 9, 0, random.next() % 9], "RotVelocity": [0, random.next() % 3, 0]}})));
				}
				for _ in 0..=random.next() % 3 {
					let at = random.next() as usize % count;
					said.push(set_at(at, at, 8, "Arm.Tip", json!({"parent": if random.chance(70) { "Bin.Leg" } else { "Arm" }})));
				}
				if told {
					said.push(does(0, json!({"set": {"VelocityInheritance": 1}})));
				}
				// (physics lets go of the parts again, where so little moved the particles that it isn't summed up)
				let lets_go = 60 + random.next() as usize % 500;
				if said.iter().filter(|said| said.what["set"].get("Acceleration").is_some()).count() < 250 {
					said.iter_mut().filter(|said| said.key && said.comes >= lets_go).for_each(|said| _ = said.what.as_object_mut().unwrap().remove("physicsFrom"));
				}
			}
			let whole = particles_of(&bytes, 3, (count, 8), &said, &turned, &[], (super::Mode::Anew, true));
			most = most.max(whole.iter().map(Vec::len).max().unwrap());
			back += usize::from(!whole[returns + 2].is_empty());
			wrong.extend(all_apart(&format!("seed {seed}"), &bytes, (count, 8), &said, &turned, &[("", sweeps)], &whole));
		}
		assert!(most > 3 && back > 12, "{most}, {back}");
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// Random scenes with an emitter, a Fire, a Smoke or Sparkles that waits in a Folder, out of the world or out of a camera's view now and then: switches, TimeScales,
	/// Emits, Rates, Clears of its own and of its part, in time and late, Clears told one to three frames late for the frame of an Emit, Lifetimes, sets of another
	/// part alone, and a parenting of that one that comes late, by which all is worked out anew.
	#[test]
	fn a_scene_that_forgets_draws_what_left_the_world_or_was_cleared_late_as_one_made_anew() {
		let (mut wrong, mut shown) = (Vec::new(), [0; 4]);
		for seed in 0..32_u64 {
			let (bytes, said, turned, sweeps) = out_or_cleared_late(seed);
			let times = (120, if seed.is_multiple_of(2) { 16 } else { 8 });
			let whole = particles_of(&bytes, 3, times, &said, &turned, &[], (super::Mode::Anew, true));
			shown[(seed % 6).saturating_sub(2) as usize] += whole.iter().filter(|particles| !particles.is_empty()).count();
			wrong.extend(all_apart(&format!("seed {seed}"), &bytes, times, &said, &turned, &[sweeps], &whole));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
		assert!(shown.iter().all(|&frames| frames > 100), "{shown:?}");
	}

	/// One of those scenes, as [`around_the_ends`] gives them. Left out is what goes wrong in other ways, mostly without forgetting too: a Rate that is first set later
	/// than in the first frame, a Clear that comes late for an Emit in the last frame an emitter with a Rate was drawn in, and an emitter that isn't in the world in the first frame.
	fn out_or_cleared_late(seed: u64) -> (Vec<u8>, Vec<Said>, Vec<bool>, Way<'static>) {
		use serde_json::json;
		let (count, fps) = (120, if seed.is_multiple_of(2) { 16 } else { 8 });
		let mut random = Random(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x3C6E_F372);
		for _ in 0..4 {
			random.next();
		}
		let class = ["ParticleEmitter", "ParticleEmitter", "ParticleEmitter", "Fire", "Smoke", "Sparkles"][(seed % 6) as usize];
		let emitter = class == "ParticleEmitter";
		let mut dust = InstanceBuilder::new(class).with_name("Dust");
		let (rate, rates) = ([0.0f32, 0.0, 4.0, 20.0][(random.next() % 4) as usize], random.chance(50));
		if emitter {
			let life = [0.3, 1.0, 5.0, 20.0][(random.next() % 4) as usize];
			dust = dust.with_property("Rate", rate).with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(life, life));
		}
		let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
		let bytes = model(vec![part("Arm").with_child(dust), part("Leg"), InstanceBuilder::new("Folder").with_name("Bin")]);
		let what = |random: &mut Random| match random.next() % if emitter { 10 } else { 6 } {
			0 => json!({"enabled": false}),
			1 | 2 => json!({"enabled": true}),
			3 => json!({"clear": true}),
			4 | 5 => { let scale = [0.0, 0.25, 0.5, 1.0, 1.0][(random.next() % 5) as usize]; json!({"timeScale": scale}) }
			6 => { let v = random.next() % 20; json!({"set": {"Speed": [v, v]}}) }
			7 if rates => json!({"set": {"Rate": random.next() % 20}}),
			_ => json!({"emit": random.next() % 4}),
		};
		let (way, window) = (random.next() % 4, random.next() as usize % 20);
		let (busy, lates) = (random.chance(50), random.chance(75));
		let (mut said, mut sweeps, mut cut, mut out, mut leg) = (Vec::<Said>::new(), Vec::new(), 0usize, false, false);
		if emitter && rates {
			said.push(set_at(0, 0, fps, "Arm.Dust", json!({"set": {"Rate": rate}})));
		}
		for i in 0..count {
			if random.chance(if out { 12 } else { 6 }) && i > 0 {
				let to = if out { "Arm" } else { ["", "", "Bin"][(random.next() % 3) as usize] };
				out = !out;
				said.push(set_at(i, i, fps, "Arm.Dust", json!({"parent": to})));
			}
			for _ in 0..2 {
				if random.chance(if busy { 35 } else { 8 }) {
					let what = what(&mut random);
					let target = if what.get("clear").is_some() && random.chance(40) { "Arm" } else { "Arm.Dust" };
					let emits = what.get("emit").is_some();
					said.push(set_at(i, i, fps, target, what));
					let comes = i + 1 + random.next() as usize % 3;
					if lates && emits && comes < count && random.chance(40) {
						said.push(set_at(comes, i, fps, "Arm.Dust", json!({"clear": true})));
					}
				}
			}
			if emitter && random.chance(3) {
				let life = [0.3, 2.0, 20.0][(random.next() % 3) as usize];
				said.push(set_at(i, i, fps, "Arm.Dust", json!({"set": {"Lifetime": [life, life]}})));
			}
			if random.chance(25) {
				said.push(set_at(i, i, fps, "Leg", json!({"set": {"Transparency": (i % 5) as f64 / 8.0}})));
			}
			if lates && i > cut + 1 {
				let at = i - 1 - random.next() as usize % (i - cut - 1).min(12);
				if random.chance(8) {
					said.push(set_at(i, at, fps, "Arm.Dust", what(&mut random)));
				}
				if random.chance(8) {
					leg = !leg;
					said.push(set_at(i, at, fps, "Leg", json!({"parent": if leg { "Bin" } else { "" }})));
				}
			}
			let to = match way {
				0 => random.chance(5).then(|| cut + random.next() as usize % (i + 1 - cut)),
				_ => Some(i.saturating_sub(window)),
			};
			if let Some(to) = to.filter(|&to| to > 0) {
				cut = cut.max(to);
				sweeps.push((i, cut, way != 3));
			}
		}
		let frame_of = |said: &Said| (said.what["at"].as_f64().unwrap() * fps as f64) as usize;
		let frames_of = |does: &str| said.iter().filter(|said| said.what.get(does).is_some()).map(frame_of).collect::<Vec<_>>();
		let (emits, parents) = (frames_of("emit"), frames_of("parent"));
		// (what comes late is for no moment before the last cut)
		said.retain(|said| {
			let at = frame_of(said);
			let counted = emitter && (rates || rate > 0.0) && said.what.get("clear").is_some() && emits.contains(&at) && (at + 1 == said.comes || parents.iter().any(|&moved| (at + 1..=said.comes).contains(&moved)));
			!counted && (at == said.comes || sweeps.iter().all(|&(frame, cut, _)| frame >= said.comes || cut <= at))
		});
		let mut turned = Vec::new();
		if random.chance(60) {
			let (turns, mut away) = (random.chance(50), false);
			turned.extend((0..count).map(|_| { away ^= turns && random.chance(if away { 12 } else { 4 }); away }));
		}
		(bytes, said, turned, ("", sweeps))
	}

	/// The particles alive are born where the part was, whichever of the two moved it: with a move arriving a frame late,
	/// and with the moves before the window forgotten.
	#[test]
	fn a_live_part_moved_by_position_bears_its_particles_as_one_moved_by_cframe() {
		let at = |x: f32, z: f32| CFrame::new(Vector3::new(x, 0.0, z), Matrix3::identity());
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", at(0.0, 0.0))
			.with_child(InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", at(0.0, 2.0))
				.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust")
					.with_property("Rate", 80.0f32)
					.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.1, 0.1))))]);
		let births = |scene: &Scene| scene.particles[0].births.as_ref().unwrap().iter()
			.map(|birth| (birth.index, birth.born, birth.cframe)).collect::<Vec<_>>();
		let parents = [String::new()];
		let run = |property: &str, mode: super::Mode, fast: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			// a quarter turn about Y: the Tip, 2 studs along the part's Z, is 2 studs along X from it
			let turned = |x: f32| serde_json::json!([x, 0, 0, 0, 0, 1, 0, 1, 0, -1, 0, 0]);
			let moved = |i: usize, x: f32| {
				let value = if property == "CFrame" { turned(x) } else { serde_json::json!([x, 0, 0]) };
				serde_json::json!({"at": i as f32 / 64.0, "target": "Arm", "set": {property: value}})
			};
			let (mut seen, mut forgotten) = (Vec::new(), 0);
			for i in 0..=40 {
				let actions = match i {
					0 => vec![serde_json::json!({"at": 0, "target": "Arm", "set": {"CFrame": turned(0.0)}})],
					// the move of the frame before comes late, with one back to where the part is
					12 => vec![moved(11, 50.0), moved(12, 10.0)],
					11 => vec![],
					// a burst ahead of its frame: that frame is resolved anew, from the actions kept
					29 => vec![moved(29, 29.0), serde_json::json!({"at": 30.0 / 64.0, "target": "Arm.Tip.Dust", "emit": 1})],
					_ => vec![moved(i, i as f32)],
				};
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f32 / 64.0], "actions": actions})).unwrap();
				live.push(LiveFrame {
					scene: (i == 0).then_some(bytes.as_slice()),
					parents: if i == 0 { &parents } else { &[] },
					playback: &playback,
					..Default::default()
				}).unwrap();
				seen.push(births(live.frame().unwrap()));
				forgotten += live.forget_before_all(i as f32 / 64.0).actions;
			}
			assert_eq!(live.differed(), 0);
			(seen, forgotten, live.remade())
		};
		let (whole, ..) = run("CFrame", super::Mode::Anew, true);
		assert!(whole[12].iter().any(|(_, _, cframe)| cframe.translation.x == 52.0) && whole[40].len() > 4);
		for property in ["CFrame", "Position"] {
			assert_eq!(run(property, super::Mode::Anew, true).0, whole, "{property}, anew");
			for fast in [true, false] {
				assert_eq!(run(property, super::Mode::Check, fast).0, whole, "{property}, both, fast {fast}");
				let (seen, forgotten, remade) = run(property, super::Mode::Kept, fast);
				for (i, (seen, whole)) in seen.iter().zip(&whole).enumerate() {
					assert_eq!(seen, whole, "{property}, kept, fast {fast}, frame {i}");
				}
				assert!(forgotten > 25, "{property}: {forgotten} forgotten");
				assert_eq!(remade, 2, "{property}");
			}
		}
	}

	/// A particle takes over the velocity the recording says its part had at its birth: the same whether the frame is drawn alone, in a
	/// clip or live, and where the first velocity comes after particles that took none.
	#[test]
	fn a_live_particle_takes_over_the_velocity_its_part_is_said_to_have() {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm")
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust")
				.with_property("Rate", 80.0f32)
				.with_property("VelocityInheritance", 1.0f32)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.2, 0.2)))
			.with_child(InstanceBuilder::new("Attachment").with_name("Hand").with_child(InstanceBuilder::new("ParticleEmitter").with_name("Spark")
				.with_property("Rate", 80.0f32)
				.with_property("VelocityInheritance", 1.0f32)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.2, 0.2))))]);
		let births = |scene: &Scene| {
			assert_eq!(scene.particles.len(), 2);
			scene.particles.iter().flat_map(|emitter| emitter.births.as_ref().unwrap().iter())
				.map(|birth| (birth.index, birth.born, birth.cframe, birth.velocity, birth.spin)).collect::<Vec<_>>()
		};
		let actions = |i: usize| match i {
			0 => ["Arm.Dust", "Arm.Hand.Spark"].map(|target| serde_json::json!({"at": 0, "target": target, "enabled": true})).to_vec(),
			10..=20 | 30 => vec![serde_json::json!({"at": i as f32 / 64.0, "target": "Arm", "set": {"Velocity": [i, 0, 0], "RotVelocity": [0, 0, i as f32 / 4.0]}})],
			_ => vec![],
		};
		let parents = [String::new()];
		let live = |mode: super::Mode, fast: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let mut forgotten = 0;
			let seen: Vec<_> = (0..=40).map(|i| {
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f32 / 64.0], "actions": actions(i)})).unwrap();
				live.push(LiveFrame {
					scene: (i == 0).then_some(bytes.as_slice()),
					parents: if i == 0 { &parents } else { &[] },
					playback: &playback,
					..Default::default()
				}).unwrap();
				let seen = births(live.frame().unwrap());
				let forgot = live.forget_before_all(i as f32 / 64.0);
				forgotten += forgot.states + forgot.actions;
				seen
			}).collect();
			assert_eq!(live.differed(), 0);
			// (the velocities no particle is left from go all the same)
			assert_eq!(forgotten > 10, mode == super::Mode::Kept, "fast {fast}: {forgotten} forgotten");
			seen
		};
		let written = serde_json::json!({"frames": (0..=40).map(|i| i as f32 / 64.0).collect::<Vec<_>>(), "actions": (0..=40).flat_map(actions).collect::<Vec<_>>()});
		let playback: Playback = serde_json::from_value(written).unwrap();
		let mut document = load::read_bytes(&bytes).unwrap();
		let drawn = |document: &mut load::Document, resolved: &crate::scene::playback::Resolved<'_>| {
			let undo = resolved.apply_state(document).unwrap();
			let mut scene = crate::scene::extract::extract(document);
			resolved.apply_history(document, &mut scene);
			undo.restore(document);
			births(&scene)
		};
		let alone: Vec<_> = (0..=40).map(|i| {
			let resolved = playback.resolve_at(&document, i as f32 / 64.0).unwrap();
			drawn(&mut document, &resolved)
		}).collect();
		let mut clip = playback.resolve_at(&document, 0.0).unwrap();
		for (i, alone) in alone.iter().enumerate() {
			let time = i as f32 / 64.0;
			if !clip.at(time) {
				clip = playback.resolve_at(&document, time).unwrap();
			}
			assert_eq!(&drawn(&mut document, &clip), alone, "in a clip, frame {i}");
		}
		// (those of the frames before the first took none; after it each has its own frame's)
		let velocities: Vec<f32> = alone[14].iter().map(|birth| birth.3.x).collect();
		assert!(velocities.contains(&0.0) && velocities.contains(&14.0) && velocities.contains(&11.0), "{velocities:?}");
		let late: Vec<_> = alone[40].iter().filter(|birth| birth.1 >= 30.0 / 64.0).collect();
		assert!(late.iter().all(|birth| birth.3.x == 30.0));
		// (the part's turning counts for its own emitter, not for the Attachment's)
		assert!([7.5, 0.0].iter().all(|spin| late.iter().any(|birth| birth.4.z == *spin)));
		for mode in [super::Mode::Anew, super::Mode::Check, super::Mode::Kept] {
			for fast in [true, false] {
				for (i, (seen, alone)) in live(mode, fast).iter().zip(&alone).enumerate() {
					assert_eq!(seen, alone, "live, fast {fast}, frame {i}");
				}
			}
		}
	}

	/// Particles of an emitter whose clock stands still keep the velocity their part was said to have at their birth, with the sets
	/// that said it long forgotten and the scene resolved anew in between: of a part that stands still and of one that sets move.
	#[test]
	fn a_particle_that_does_not_age_keeps_its_velocity_without_its_parts_sets() {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 8.0f32).with_property("VelocityInheritance", 1.0f32)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(2.0, 2.0)))]);
		let parents = [String::new()];
		let run = |mode: super::Mode, fast: bool, moves: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let (mut seen, mut held) = (Vec::new(), Vec::new());
			for i in 0..=400 {
				let time = |i: i32| i as f32 / 8.0;
				let set = |frame: i32, speed: i32| {
					let mut set = serde_json::json!({"Velocity": [speed, 0, 0], "RotVelocity": [0, 0, speed]});
					if moves {
						set["CFrame"] = serde_json::json!([frame % 5, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]);
					}
					serde_json::json!({"at": time(frame), "target": "Arm", "set": set})
				};
				let mut actions = vec![set(i, 1 + i % 7)];
				// (a set that comes a frame late: the scene is resolved anew from the actions kept)
				if i == 300 {
					actions.insert(0, set(i - 1, 9));
				}
				// the clock stands still from 2 s to 45 s
				if i == 16 || i == 360 {
					actions.push(serde_json::json!({"at": time(i), "target": "Arm.Dust", "timeScale": if i == 16 { 0.0 } else { 1.0 }}));
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time(i)], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				seen.push(live.frame().unwrap().particles[0].births.as_ref().unwrap().iter().map(|birth| (birth.at, birth.stream, birth.cframe, birth.velocity, birth.spin)).collect::<Vec<_>>());
				live.forget_before_all(time(i) - 0.5);
				held.push(live.playback.actions.len());
			}
			(seen, held)
		};
		for moves in [false, true] {
			let (whole, _) = run(super::Mode::Anew, true, moves);
			let speeds: std::collections::HashSet<_> = whole[359].iter().map(|birth| birth.3.x.to_bits()).collect();
			assert!(speeds.len() > 3 && whole[359].iter().all(|birth| birth.0 <= 2.0 && birth.3.x > 0.0 && birth.4.z == birth.3.x), "{:?}", whole[359]);
			for fast in [true, false] {
				let (seen, held) = run(super::Mode::Kept, fast, moves);
				for (i, (seen, whole)) in seen.iter().zip(&whole).enumerate() {
					assert_eq!(seen, whole, "moves {moves}, fast {fast}, frame {i}");
				}
				assert!(!fast || held.iter().all(|&held| held < 200) && levels_off(&held, 200..250, 310..360), "moves {moves}: {held:?}");
			}
		}
	}

	/// A part turned by its Orientation or Rotation a frame at a time bears the particles of its attachment where one turned
	/// by its CFrame does, a turn that comes a frame late too; a BrickColor is its Color.
	#[test]
	fn a_live_part_turned_by_its_angles_bears_its_particles_as_one_turned_by_cframe() {
		let at = |x: f32, z: f32| CFrame::new(Vector3::new(x, 0.0, z), Matrix3::identity());
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", at(3.0, 0.0))
			.with_child(InstanceBuilder::new("Attachment").with_name("Tip").with_property("CFrame", at(0.0, 2.0))
				.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust")
					.with_property("Rate", 80.0f32)
					.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(0.1, 0.1))))]);
		let parents = [String::new()];
		let run = |property: &str, mode: super::Mode, fast: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let turned = |i: usize| {
				let angle = i as f64 * 4.0;
				let (sin, cos) = angle.to_radians().sin_cos();
				let value = if property == "CFrame" { serde_json::json!([3, 0, 0, cos, 0, sin, 0, 1, 0, -sin, 0, cos]) } else { serde_json::json!([0, angle, 0]) };
				serde_json::json!({"at": i as f32 / 64.0, "target": "Arm", "set": {property: value}})
			};
			let (mut seen, mut colour) = (Vec::new(), None);
			for i in 0..=40 {
				let mut actions = match i {
					11 => vec![],
					// the turn of the frame before comes late
					12 => vec![turned(11), turned(12)],
					_ => vec![turned(i)],
				};
				if i == 20 {
					actions.push(serde_json::json!({"at": i as f32 / 64.0, "target": "Arm", "set": {"BrickColor": 21}}));
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f32 / 64.0], "actions": actions})).unwrap();
				live.push(LiveFrame {
					scene: (i == 0).then_some(bytes.as_slice()),
					parents: if i == 0 { &parents } else { &[] },
					playback: &playback,
					..Default::default()
				}).unwrap();
				let scene = live.frame().unwrap();
				seen.push(scene.particles[0].births.as_ref().unwrap().iter().map(|birth| (birth.index, birth.cframe)).collect::<Vec<_>>());
				colour = Some(scene.parts[0].color);
				live.forget_before_all(i as f32 / 64.0);
			}
			assert_eq!(live.differed(), 0);
			assert!((colour.unwrap() - glam::Vec3::new(196.0, 40.0, 28.0) / 255.0).abs().max_element() < 1e-3, "{property}: {colour:?}");
			seen
		};
		let whole = run("CFrame", super::Mode::Anew, true);
		assert!(whole[40].len() > 4 && whole[40].iter().any(|(_, cframe)| cframe.translation.x > 3.5), "{:?}", whole[40]);
		for property in ["Orientation", "Rotation"] {
			for (mode, fast) in [(super::Mode::Anew, true), (super::Mode::Check, true), (super::Mode::Check, false), (super::Mode::Kept, true), (super::Mode::Kept, false)] {
				for (i, (seen, whole)) in run(property, mode, fast).iter().zip(&whole).enumerate() {
					assert_eq!(seen.len(), whole.len(), "{property}, fast {fast}, frame {i}");
					assert!(seen.iter().zip(whole).all(|(a, b)| a.0 == b.0 && a.1.abs_diff_eq(b.1, 1e-4)), "{property}, fast {fast}, frame {i}: {seen:?}, not {whole:?}");
				}
			}
		}
	}

	/// A trail and the legacy effects on a part and an attachment set frame by frame: kept as resolved anew, with a move
	/// arriving a frame late and the moves before the window forgotten.
	#[test]
	fn a_live_trail_and_fire_follow_what_is_set() {
		let at = |x: f32, y: f32| CFrame::new(Vector3::new(x, y, 0.0), Matrix3::identity());
		let end = |name: &str, y: f32| InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", at(0.0, y));
		let world = |effects: bool| {
			let (a, b) = (end("A", 1.0), end("B", -1.0));
			let b = if effects { b.with_child(InstanceBuilder::new("Smoke")) } else { b };
			let trail = InstanceBuilder::new("Trail").with_property("Attachment0", a.referent()).with_property("Attachment1", b.referent())
				.with_property("Lifetime", 0.2f32).with_property("Enabled", true);
			let arm = InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", at(0.0, 0.0)).with_children([a, b, trail]);
			model(vec![if effects { arm.with_children([InstanceBuilder::new("Fire"), InstanceBuilder::new("Sparkles")]) } else { arm }])
		};
		let read = |scene: &Scene| {
			let points = scene.trails[0].points.iter().map(|point| (point.time, point.position0, point.position1)).collect::<Vec<_>>();
			let births = scene.particles.iter().flat_map(|emitter| emitter.births.as_ref().unwrap().iter().map(|birth| (birth.index, birth.born, birth.cframe))).collect::<Vec<_>>();
			(points, births)
		};
		let parents = [String::new()];
		let run = |target: &str, effects: bool, mode: super::Mode, fast: bool| {
			let bytes = world(effects);
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let moved = |i: usize, x: f32| serde_json::json!({"at": i as f32 / 64.0, "target": target, "set": {"Position": [x, 0, 0]}});
			let (mut seen, mut forgotten) = (Vec::new(), 0);
			for i in 0..=60 {
				let actions = match i {
					22 | 45 => vec![],
					23 | 46 => vec![moved(i - 1, 90.0), moved(i, i as f32)],
					_ => vec![moved(i, i as f32)],
				};
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f32 / 64.0], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				seen.push(read(live.frame().unwrap()));
				forgotten += live.forget_before_all(i as f32 / 64.0 - 0.1).states;
			}
			assert_eq!(live.differed(), 0);
			(seen, forgotten)
		};
		for (target, effects) in [("Arm", false), ("Arm.B", false), ("Arm", true), ("Arm.B", true)] {
			let (whole, _) = run(target, effects, super::Mode::Anew, true);
			let (points, births) = whole.last().unwrap();
			assert!(points.len() > 10 && points[0].2.x + 8.0 < points[points.len() - 1].2.x, "{target}: {points:?}");
			assert_eq!(births.iter().any(|(_, _, cframe)| cframe.translation.x < 40.0), effects, "{target}");
			assert!([23, 46].iter().all(|&i| whole[i].0.iter().any(|point| point.2.x == 90.0)), "{target}: the late moves");
			for fast in [true, false] {
				assert!(run(target, effects, super::Mode::Check, fast).0 == whole, "{target}, both, fast {fast}");
				let (seen, forgotten) = run(target, effects, super::Mode::Kept, fast);
				for (i, (seen, whole)) in seen.iter().zip(&whole).enumerate() {
					assert_eq!(seen, whole, "{target}, kept, fast {fast}, frame {i}");
				}
				// (the particles live longer than this, and read where they were born)
				assert!(effects || forgotten > 25, "{target}: {forgotten} forgotten");
			}
		}
	}

	/// A move that comes a frame late has a trail's points worked out again: its own switches, Clears and MinLength of that
	/// while count there, and so does a part that carried an end of it only in between. While an attachment is out of the
	/// world the trail takes no point.
	#[test]
	fn a_late_move_finds_a_live_trails_switches_and_parents() {
		let at = |x: f32, y: f32| CFrame::new(Vector3::new(x, y, 0.0), Matrix3::identity());
		let end = |name: &str, y: f32| InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", at(0.0, y));
		let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", at(0.0, 0.0));
		let (a, b) = (end("A", 1.0), end("B", -1.0));
		let trail = InstanceBuilder::new("Trail").with_property("Attachment0", a.referent()).with_property("Attachment1", b.referent())
			.with_property("Lifetime", 0.5f32).with_property("Enabled", true);
		let bytes = model(vec![InstanceBuilder::new("Folder").with_name("Set").with_children([part("Arm").with_children([a, b, trail]), part("Left"), part("Right")])]);
		let parents = [String::new()];
		let act = |frame: usize, target: &str, what: serde_json::Value| {
			let mut action = serde_json::json!({"at": frame as f32 / 64.0, "target": target});
			action.as_object_mut().unwrap().extend(what.as_object().unwrap().clone());
			(frame, action)
		};
		let moves = |frame: usize, x: f32| {
			["Set.Arm", "Set.Left", "Set.Right"].into_iter().enumerate()
				.map(|(i, name)| act(frame, name, serde_json::json!({"set": {"Position": [x * (i + 1) as f32, 20 * i, 0]}})).1).collect::<Vec<_>>()
		};
		let read = |scene: &Scene| scene.trails.iter().flat_map(|trail| trail.points.iter().map(|point| (point.time, point.position0, point.position1, point.starts_strip))).collect::<Vec<_>>();
		let run = |own: &[(usize, serde_json::Value)], mode: super::Mode, fast: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let (mut seen, mut forgotten) = (Vec::new(), 0);
			for i in 0..=60 {
				let mut actions = match i {
					44 => vec![],
					45 => [moves(44, 90.0), moves(45, 45.0)].concat(),
					_ => moves(i, i as f32),
				};
				actions.extend(own.iter().filter(|(frame, _)| *frame == i).map(|(_, action)| action.clone()));
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f32 / 64.0], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				seen.push(read(live.frame().unwrap()));
				forgotten += live.forget_before_all(i as f32 / 64.0 - 0.1).states;
			}
			assert_eq!(live.differed(), 0);
			(seen, forgotten)
		};
		let (trail, tip) = ("Set.Arm.Trail", "Set.Arm.B");
		let on = |on: bool| serde_json::json!({"enabled": on});
		let min_length = |length: f32| serde_json::json!({"set": {"MinLength": length}});
		let under = |parent: &str| serde_json::json!({"parent": parent});
		let clear = || serde_json::json!({"clear": true});
		let plain = run(&[], super::Mode::Anew, true).0;
		for (name, own) in [
			("off and on", vec![act(15, trail, on(false)), act(20, trail, on(true))]),
			("cleared", vec![act(20, trail, clear())]),
			("cleared and off", vec![act(20, trail, clear()), act(20, trail, on(false))]),
			("a longer MinLength", vec![act(15, trail, min_length(3.0)), act(25, trail, min_length(0.0))]),
			("a parent in between", vec![act(16, tip, under("Set.Left")), act(22, tip, under("Set.Right"))]),
			("an attachment out of the world", vec![act(20, tip, under("")), act(30, tip, under("Set.Arm"))]),
		] {
			let whole = run(&own, super::Mode::Anew, true).0;
			assert!(whole[45] != plain[45] && whole[14] == plain[14], "{name}");
			if name.ends_with("world") {
				assert!(whole[20..30].iter().all(Vec::is_empty), "{:?}", whole[25]);
				let back: Vec<_> = whole[40].iter().map(|point| ((point.0 * 64.0).round(), point.3)).collect();
				assert!(back.contains(&(19.0, false)) && back.contains(&(30.0, true)) && !back.iter().any(|point| (20.0..30.0).contains(&point.0)), "{back:?}");
			}
			for fast in [true, false] {
				assert!(run(&own, super::Mode::Check, fast).0 == whole, "{name}, both, fast {fast}");
				let (seen, forgotten) = run(&own, super::Mode::Kept, fast);
				for (i, (seen, whole)) in seen.iter().zip(&whole).enumerate() {
					assert_eq!(seen, whole, "{name}, kept, fast {fast}, frame {i}");
				}
				assert!(forgotten > 25, "{name}: {forgotten} forgotten");
			}
		}
	}

	/// A live effect's switch and TimeScale put back to the file's value, or added to, count for its particles as the plain values do.
	#[test]
	fn a_live_effect_s_switch_and_time_scale_are_put_back() {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_child(InstanceBuilder::new("Fire").with_name("E").with_property("Enabled", true))]);
		let parents = [String::new()];
		let run = |sets: &[(usize, &str, serde_json::Value)], mode: super::Mode| {
			let mut live = Live::new().without_screen().with_mode(mode);
			let seen = (0..=60).map(|i| {
				let actions: Vec<_> = sets.iter().filter(|(at, ..)| *at == i).map(|(_, name, value)| serde_json::json!({"at": i as f32 / 64.0, "target": "Arm.E", "set": {*name: value}})).collect();
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [i as f32 / 64.0], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				live.frame().unwrap().particles.iter().flat_map(|emitter| emitter.births.as_ref().unwrap().iter().map(|birth| (birth.index, birth.born))).collect::<Vec<_>>()
			}).collect::<Vec<_>>();
			assert_eq!(live.differed(), 0);
			seen
		};
		let back = || serde_json::json!({"initial": true});
		for (relative, plain) in [
			([(10, "Enabled", false.into()), (30, "Enabled", back())], [(10, "Enabled", false.into()), (30, "Enabled", true.into())]),
			([(10, "TimeScale", 0.25.into()), (30, "TimeScale", back())], [(10, "TimeScale", 0.25.into()), (30, "TimeScale", 1.into())]),
			([(10, "TimeScale", 0.25.into()), (30, "TimeScale", serde_json::json!({"add": 0.5}))], [(10, "TimeScale", 0.25.into()), (30, "TimeScale", 0.75.into())]),
		] {
			let expected = run(&plain, super::Mode::Anew);
			assert_ne!(expected, run(&plain[..1], super::Mode::Anew), "{plain:?}");
			for mode in [super::Mode::Anew, super::Mode::Kept, super::Mode::Check] {
				assert!(run(&relative, mode) == expected, "{relative:?}");
			}
		}
	}

	/// An effect that joins a live scene takes the sets its class got before, those back to the file's value or added to it too.
	#[test]
	fn an_effect_that_joins_takes_the_switch_and_time_scale_put_back_before() {
		let rack = model(vec![InstanceBuilder::new("Folder").with_name("Rack")]);
		let fire = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_child(InstanceBuilder::new("Fire").with_name("E").with_property("Enabled", true))]);
		let (top, under) = ([String::new()], ["Rack".to_string()]);
		for (property, first, then, plain) in [
			("Enabled", serde_json::json!(false), serde_json::json!({"initial": true}), serde_json::json!(true)),
			("TimeScale", serde_json::json!(0.25), serde_json::json!({"add": 0.5}), serde_json::json!(0.75)),
		] {
			let run = |then: Option<&serde_json::Value>, mode: super::Mode| {
				let mut live = Live::new().without_screen().with_mode(mode);
				let seen: Vec<_> = (0..=60)
					.map(|i| {
						let at = i as f32 / 64.0;
						let value = match i {
							5 => Some(&first),
							10 => then,
							_ => None,
						};
						let actions: Vec<_> = value.iter().map(|value| serde_json::json!({"at": at, "target": "Rack", "class": "Fire", "set": {property: value}})).collect();
						let playback = serde_json::to_vec(&serde_json::json!({"frames": [at], "actions": actions})).unwrap();
						let (scene, parents): (Option<&[u8]>, &[String]) = match i {
							0 => (Some(&rack), &top),
							20 => (Some(&fire), &under),
							_ => (None, &[]),
						};
						live.push(LiveFrame { scene, parents, playback: &playback, ..Default::default() }).unwrap();
						live.frame().unwrap().particles.iter().flat_map(|emitter| emitter.births.as_ref().unwrap().iter().map(|birth| (birth.index, birth.born))).collect::<Vec<_>>()
					})
					.collect();
				assert_eq!(live.differed(), 0);
				seen
			};
			let expected = run(Some(&plain), super::Mode::Anew);
			assert_ne!(expected, run(None, super::Mode::Anew), "{property}");
			for mode in [super::Mode::Anew, super::Mode::Kept, super::Mode::Check] {
				assert!(run(Some(&then), mode) == expected, "{property} {then}");
			}
		}
	}

	/// A trail whose oldest point stays (switched off, or standing still) reads its part back to the longest Lifetime and no
	/// further: the actions kept stay few however long the part is set, and it draws on as resolved anew.
	#[test]
	fn a_live_trail_that_makes_no_new_points_keeps_few_sets() {
		let at = |x: f32, y: f32| CFrame::new(Vector3::new(x, y, 0.0), Matrix3::identity());
		let end = |name: &str, y: f32| InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", at(0.0, y));
		let (a, b) = (end("A", 1.0), end("B", -1.0));
		let trail = InstanceBuilder::new("Trail").with_name("Slash").with_property("Attachment0", a.referent()).with_property("Attachment1", b.referent())
			.with_property("Lifetime", 1.0f32).with_property("Enabled", true);
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm").with_property("CFrame", at(0.0, 0.0)).with_children([a, b, trail])]);
		let parents = [String::new()];
		// 8 frames a second for 64 seconds: the trail stops after 2, and goes on for the last 4
		let run = |off: bool, mode: super::Mode, fast: bool| {
			let mut live = Live::new().without_screen().with_mode(mode).with_history_fast(fast);
			let (mut seen, mut held) = (Vec::new(), Vec::new());
			for i in 0..=512 {
				let time = i as f32 / 8.0;
				let x = if !off && (16..480).contains(&i) { 16 } else { i };
				let mut actions = vec![serde_json::json!({"at": time, "target": "Arm", "set": {"CFrame": [x, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]}})];
				if off && (i == 16 || i == 480) {
					actions.push(serde_json::json!({"at": time, "target": "Arm.Slash", "enabled": i == 480}));
				}
				let playback = serde_json::to_vec(&serde_json::json!({"frames": [time], "actions": actions})).unwrap();
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: &playback, ..Default::default() }).unwrap();
				seen.push(live.frame().unwrap().trails[0].points.iter().map(|point| (point.time, point.position0, point.position1)).collect::<Vec<_>>());
				live.forget_before_all(time - 0.5);
				held.push(live.playback.actions.len());
			}
			(seen, held)
		};
		for off in [true, false] {
			let (whole, _) = run(off, super::Mode::Anew, true);
			assert!(whole[8].len() > 4 && whole[40].is_empty() && whole[500].len() > 4, "off {off}");
			for fast in [true, false] {
				let (seen, held) = run(off, super::Mode::Kept, fast);
				assert!(seen == whole, "off {off}, fast {fast}");
				// (20 seconds of sets, and those before the window)
				assert!(held.iter().all(|&held| held < 180) && held[479] <= held[240], "off {off}, fast {fast}: {held:?}");
			}
		}
	}

	/// The points past Lifetime that Roblox still keeps, up to ten, are the same before a Lifetime changes, at that frame and after it: in
	/// a frame drawn alone, in a clip and in a live view, also in one that forgets its past. They are those that have no time left,
	/// each going by the Lifetimes since it came.
	#[test]
	fn a_trail_keeps_the_same_expired_points_when_its_lifetime_changes() {
		use crate::scene::playback::TRAIL_HELD;
		// (half a frame off the frames, which lie a 60th of a second apart)
		let changes = [(50u32, "Lifetime", 1.008), (70, "Lifetime", 0.258), (75, "Lifetime", 0.508), (120, "Lifetime", 0.125)];
		let file = ribbon(0.508, 0.0, 0);
		let place = |x: f32| (x * 8.0).round() as usize;
		let takes: Vec<_> = (0..160).map(|i| ribbon_take(i, f64::from(i) * 0.125, &changes.into_iter().filter(|change| change.0 == i).collect::<Vec<_>>())).collect();
		let (mut document, recording) = recorded_ribbon(&file, &takes);
		let still = document.copy();
		let mut drawn = |resolved: &crate::scene::playback::Resolved<'_>| {
			let undo = resolved.apply_state(&mut document).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			resolved.apply_history(&document, &mut scene);
			undo.restore(&mut document);
			laid(&scene).unwrap()
		};
		let mut clip = recording.resolve_at(&still, 0.0).unwrap();
		let [mut kept, mut forgetting] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
		// (each point and the time it has left)
		let (mut out, mut held, mut lifetime, mut most): (Vec<(usize, f64)>, Vec<usize>, f64, usize) = (Vec::new(), Vec::new(), 0.508, 0);
		for (i, take) in takes.iter().enumerate() {
			lifetime = changes.iter().find(|change| change.0 as usize == i).map_or(lifetime, |change| change.2);
			out.iter_mut().for_each(|(_, left)| *left = (*left - 1.0 / 60.0).min(lifetime));
			held.extend(out.iter().filter(|(_, left)| *left < 0.0).map(|(point, _)| point));
			out.retain(|(_, left)| *left >= 0.0);
			out.push((i, lifetime));
			if held.len() >= TRAIL_HELD {
				held.clear();
			}
			most = most.max(held.len());
			let alone = drawn(&recording.resolve_at(&still, at(i as u32) as f32).unwrap());
			assert_eq!(alone.0.iter().map(|point| place(point.position0.x)).collect::<Vec<_>>(), out.iter().map(|&(point, _)| point).collect::<Vec<_>>(), "frame {i}");
			assert_eq!(alone.3.map(|(low, high)| [low.x, high.x].map(place)), held.first().zip(held.last()).map(|(&first, &last)| [first, last]), "the expired at frame {i}");
			assert!(clip.at(at(i as u32) as f32));
			assert_eq!(drawn(&clip), alone, "frame {i}: in a clip");
			push_ribbon(&mut kept, &file, take);
			push_ribbon(&mut forgetting, &file, take);
			assert_eq!(laid(kept.frame().unwrap()).unwrap(), alone, "frame {i}: live");
			assert_eq!(laid(forgetting.frame().unwrap()).unwrap(), alone, "frame {i}: forgetting");
			forgetting.forget_before_all(forgetting.time());
		}
		assert_eq!(most, TRAIL_HELD - 1);
	}

	/// A Lifetime that shrinks lets a point stand later than the frame it came at. A live scene that forgets its past still keeps the
	/// places it came from: a place that comes late lays the trail anew from them, as in one that forgets nothing.
	#[test]
	fn a_live_trail_whose_lifetime_shrank_keeps_what_its_points_came_from() {
		for (changes, late) in [(&[(30u32, "Lifetime", 0.5)][..], 50u32), (&[(30, "Lifetime", 0.5), (34, "Lifetime", 1.5), (40, "Lifetime", 0.6)], 60)] {
			for min_length in [0.0f32, 0.1, 0.7] {
				let file = ribbon(2.0, min_length, 2);
				let [mut kept, mut forgetting] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
				for i in 0..80 {
					let mut sets: Vec<_> = changes.iter().copied().filter(|change| change.0 == i).collect();
					if i == late {
						sets.push((late - 2, "End1", -3.0));
					}
					let take = ribbon_set(i, ribbon_take(i, f64::from(i) * 0.13, &sets), 0..0);
					push_ribbon(&mut kept, &file, &take);
					push_ribbon(&mut forgetting, &file, &take);
					let trail = laid(kept.frame().unwrap());
					assert_eq!(laid(forgetting.frame().unwrap()), trail, "{changes:?}, MinLength {min_length}, frame {i}");
					forgetting.forget_before_all(forgetting.time());
				}
			}
		}
	}

	/// The points past Lifetime that Roblox still keeps are not in a changed trail's own any more. A live scene that forgets its past keeps
	/// what they came from too, and lets go of them when one that forgets nothing does: a place that comes late leaves them.
	#[test]
	fn a_place_that_comes_late_leaves_the_expired_points_of_a_live_trail_that_changed() {
		let file = ribbon(0.5, 0.0, 2);
		let mut wide = 0;
		for changes in [&[(30u32, "Lifetime", 0.3)][..], &[(12, "Lifetime", 0.1), (20, "Lifetime", 0.4)], &[(30, "Lifetime", 0.3), (36, "Lifetime", 1.0), (44, "Lifetime", 0.2)]] {
			for late in (32..70).step_by(3) {
				let [mut kept, mut forgetting] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
				for i in 0..late + 4 {
					let mut sets: Vec<_> = changes.iter().copied().filter(|change| change.0 == i).collect();
					if i == late {
						sets.push((late - 1, "End1", -1.5));
					}
					let take = ribbon_set(i, ribbon_take(i, f64::from(i) * 0.13, &sets), 0..0);
					let [all, left] = [&mut kept, &mut forgetting].map(|live| {
						push_ribbon(live, &file, &take);
						laid(live.frame().unwrap()).map(|trail| (trail.0, trail.3))
					});
					assert_eq!(left, all, "{changes:?}, a place late at frame {late}: frame {i}");
					forgetting.forget_before_all(forgetting.time());
					wide += usize::from(i >= late && all.and_then(|trail| trail.1).is_some_and(|(low, high)| high.x - low.x > 0.5));
				}
			}
		}
		assert!(wide > 10, "{wide}");
	}

	/// The same once the 20 seconds that a live scene keeps at most have moved on, with one point expiring in each frame: Roblox lets go of
	/// ten at a time, and which ten goes on over what is forgotten. No more is kept than those points came from.
	#[test]
	fn a_place_that_comes_late_after_twenty_seconds_leaves_the_expired_points_of_a_live_trail() {
		let file = ribbon(0.5, 0.0, 2);
		let [mut kept, mut forgetting] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
		let mut wrong = Vec::new();
		for i in 0..=1240 {
			// (late in each of the ten frames that a turn of it takes)
			let sets: Vec<_> = match i {
				1 => vec![(1u32, "Lifetime", 0.258)],
				1206.. if i % 3 == 0 => vec![(i - 1, "End1", -1.5)],
				_ => Vec::new(),
			};
			let take = ribbon_set(i, ribbon_take(i, f64::from(i) * 0.13, &sets), 0..0);
			let [all, left] = [&mut kept, &mut forgetting].map(|live| {
				push_ribbon(live, &file, &take);
				laid(live.frame().unwrap()).unwrap()
			});
			if i >= 1205 {
				assert_eq!(left.0, all.0, "frame {i}");
				if left.3 != all.3 {
					wrong.push(format!("{i}: {:?} instead of {:?}", left.3, all.3));
				}
				// (at first only what is older than 20 s goes, then all that can)
				forgetting.forget_before_all(if i < 1220 { 20.0 } else { forgetting.time() });
			}
		}
		// (each of the two ends has a state for each frame since the oldest point: 16 that are out and up to 10 expired)
		let states = forgetting.kept.as_ref().unwrap().0.held()[1];
		assert!(states < 80, "{states}");
		assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
	}

	/// A Lifetime that comes late for a frame which a live scene that let go of its past still has cuts what is out from that frame on, as
	/// if it had come in time.
	#[test]
	fn a_lifetime_that_comes_late_counts_from_its_frame_on_where_the_past_before_it_is_gone() {
		type Sets<'a> = &'a [(u32, &'a str, f64)];
		// Lifetime at the start, when the Trail is switched on, what is set in time, and what comes late for which frame
		let cases: [(f32, u32, Sets, (u32, f64)); 8] = [
			(2.0, 10, &[], (15, 0.125)),
			(2.0, 0, &[], (15, 0.125)),
			(2.0, 0, &[(12, "Lifetime", 1.0)], (15, 0.125)),
			// (the point that was cut again since was cut before)
			(2.0, 0, &[(18, "Lifetime", 0.5)], (15, 0.52)),
			(2.0, 0, &[(18, "Lifetime", 0.5)], (15, 0.6)),
			(2.0, 10, &[(13, "Lifetime", 0.3), (17, "Lifetime", 0.2)], (15, 1.0)),
			(2.0, 0, &[(15, "Lifetime", 0.2)], (15, 1.5)),
			(0.2, 0, &[], (15, 0.1)),
		];
		let mut wrong = Vec::new();
		for ((lifetime, on, sets, late), min_length) in cases.into_iter().flat_map(|case| [0.0f32, 0.3].map(|min_length| (case, min_length))) {
			for set_places in [false, true] {
				let file = ribbon(lifetime, min_length, 2);
				let [mut in_time, mut told_late] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
				for i in 0..60 {
					let take = |sets: Vec<(u32, &str, f64)>| {
						let take = ribbon_take(i, f64::from(i) * 0.13, &sets);
						if set_places { ribbon_set(i, take, 0..0) } else { take }
					};
					let mut now: Vec<_> = sets.iter().copied().filter(|set| set.0 == i).collect();
					if on > 0 && (i == 0 || i == on) {
						now.push((i, "Enabled", if i == on { 1.0 } else { 0.0 }));
					}
					let mut before = now.clone();
					if i == late.0 {
						before.retain(|set| set.1 != "Lifetime");
						before.push((i, "Lifetime", late.1));
					} else if i == 21 {
						now.push((late.0, "Lifetime", late.1));
					}
					push_ribbon(&mut in_time, &file, &take(before));
					push_ribbon(&mut told_late, &file, &take(now));
					let [whole, left] = [&mut in_time, &mut told_late].map(|live| laid(live.frame().unwrap()).map(|trail| (trail.0, trail.3)));
					if i >= 21 && whole != left {
						let out = |trail: &Option<(Vec<_>, Option<(glam::Vec3, glam::Vec3)>)>| trail.as_ref().map(|trail| (trail.0.iter().map(|point: &crate::scene::trails::TrailPoint| ((point.position0.x / 0.13).round(), point.time)).collect::<Vec<_>>(), trail.1));
						wrong.push(format!("{lifetime} on from {on}, {sets:?}, late {late:?}, MinLength {min_length}, places set: {set_places}, frame {i}: {:?} instead of {:?}", out(&left), out(&whole)));
						break;
					}
					if i == 20 {
						told_late.forget_before_all(0.1);
					}
				}
			}
		}
		assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
	}

	/// The points that Roblox let go of stay gone where a live scene that let go of its past hears late of a longer Lifetime. What is out
	/// and what is still kept of the expired is the same in a scene that read the Trail's changes from the start, as another came before.
	/// (One that still has all of its past reads it again, and goes by the late Lifetime from its own frame on.)
	#[test]
	fn a_longer_lifetime_that_comes_late_brings_back_no_point_that_was_let_go_of() {
		// The Trail moves on up to frame `rest` and again from `on` on. The scene lets go of its past after frame `forgets`, and the frame
		// after brings the Lifetime of an earlier one, in some with a place for it that comes late too.
		struct Case {
			rest: u32,
			on: u32,
			forgets: u32,
			late: (u32, f64),
			gone: u32,
		}
		let moving = |forgets, late| Case { rest: 60, on: 60, forgets, late, gone: if forgets >= 17 { 9 } else { 0 } };
		// (all have expired by then, the last too, which the next one is laid from)
		let resting = |rest, late| Case { rest, on: 30, forgets: 24, late, gone: rest };
		let mut cases = vec![resting(9, (9, 1.5)), resting(9, (9, 0.3)), resting(12, (12, 1.5)), resting(12, (11, 0.3))];
		// (at a Lifetime of an eighth of a second the first ten points go in frame 17, the next ten in frame 27)
		for forgets in 14..=26 {
			cases.extend([1.5, 0.2, 0.05].into_iter().flat_map(|life| [2, 5, 8].map(|before| moving(forgets, (forgets - before, life)))));
		}
		type Seen = (Vec<(u32, f32)>, Option<(glam::Vec3, glam::Vec3)>);
		let (mut wrong, mut compared) = (Vec::new(), 0);
		for Case { rest, on, forgets, late, gone } in cases {
			// (what is forgotten: all that can be before the second frame, or before the last one)
			for ((min_length, set_places, late_place), recent) in [(0.0f32, false, false), (0.0, true, false), (0.0, true, true), (0.1, false, false)].into_iter().flat_map(|kind| [false, true].map(|recent| (kind, recent))) {
				if late_place && rest < 50 {
					continue;
				}
				let file = ribbon(0.125, min_length, 2);
				let mut scenes = [(); 2].map(|()| Live::new().with_mode(super::Mode::Kept));
				for i in 0..50 {
					let along = |frame: u32| if frame <= rest { frame } else { rest + frame.saturating_sub(on - 1) };
					let seen: Vec<Option<Seen>> = scenes.iter_mut().enumerate().map(|(changed, live)| {
						let mut sets = Vec::new();
						if changed == 1 && (i == 2 || i == 4) {
							sets.push((i, "TextureLength", if i == 2 { 0.5 } else { 1.0 }));
						}
						if i == forgets + 1 {
							if late_place {
								sets.push((late.0 + 1, "End1", -0.9));
							}
							sets.push((late.0, "Lifetime", late.1));
						}
						let take = ribbon_take(i, f64::from(along(i)) * 0.13, &sets);
						push_ribbon(live, &file, &if set_places { ribbon_set(i, take, 0..0) } else { take });
						let seen = laid(live.frame().unwrap()).map(|trail| (trail.0.iter().map(|point| ((point.position0.x / 0.13).round() as u32, point.time)).collect(), trail.3));
						if i == forgets {
							live.forget_before_all(if recent { at(i) as f32 } else { 0.1 });
						}
						seen
					}).collect();
					let case = format!("resting from {rest} to {on}, the past gone after {forgets}, late {late:?}, with a place: {late_place}, MinLength {min_length}, places set: {set_places}, a recent past: {recent}, frame {i}");
					if i > forgets && let Some(back) = seen.iter().flatten().map(|seen| seen.0.iter().filter(|point| point.0 <= gone).count()).find(|&back| back > 0) {
						wrong.push(format!("{case}: {back} of the points let go of are back"));
						break;
					}
					// (so no segment goes from where it rested to the first point after)
					if i == on && rest < on {
						assert!(seen.iter().flatten().all(|seen| seen.0.len() < 2), "{case}: {seen:?}");
					}
					let forgot = i <= forgets || scenes.iter().all(|live| live.kept.as_ref().unwrap().0.resolved().forgot());
					assert!(forgot || forgets < 17, "{case}: it has all of its past");
					compared += usize::from(forgot && i > forgets);
					if forgot && seen[0] != seen[1] {
						wrong.push(format!("{case}: {:?} without a change before, {:?} with one", seen[0], seen[1]));
						break;
					}
					if (i, forgets, late, min_length, late_place) == (18, 17, (9, 1.5), 0.0, false) {
						let steps: Vec<u32> = seen[0].iter().flat_map(|seen| &seen.0).map(|point| point.0).collect();
						assert_eq!((steps, seen[0].as_ref().and_then(|seen| seen.1)), ((10..=18).collect(), None), "{case}");
					}
				}
			}
		}
		assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
		assert!(compared > 10_000, "{compared} frames of scenes that let go of their past");
	}

	/// The points that had expired stay so too, though a longer Lifetime comes late for a frame they were out at: a place that comes late with
	/// it or after it has the Trail read again, and what is out and what is still kept of the expired is as where the place came in time.
	#[test]
	fn a_place_that_comes_late_after_a_longer_lifetime_brings_back_no_expired_point() {
		type Seen = (Vec<(u32, f32)>, Option<[u32; 2]>);
		let step = |x: f32| (x / 0.13).round() as u32;
		let (mut wrong, mut compared) = (Vec::new(), 0);
		// (the texture is laid frame by frame from its first change on)
		for (textures, min_length, max_length) in [(false, 0.0f32, 0.0f32), (true, 0.0, 0.0), (false, 0.1, 0.0), (true, 0.1, 0.0), (false, 0.0, 1.0), (true, 0.0, 1.0)] {
			let file = ribbon_of(0.125, min_length, 2, max_length);
			// The Lifetime that comes with frame 20, for which frame, and when the place of an earlier frame comes. (What comes later than
			// frame 29 comes after the next ten points have gone.)
			for (late, life) in [(10u32, 1.5), (10, 0.2), (14, 1.5), (14, 0.3), (18, 1.5), (15, 0.05)] {
				let places = [20u32, 21, 23, 28, 34].into_iter().flat_map(|again| [-1.0, -0.9].map(|place| (again, place)));
				for ((again, place), recent) in places.flat_map(|place| [false, true].map(|recent| (place, recent))) {
					let mut scenes = [(); 2].map(|()| Live::new().with_mode(super::Mode::Kept));
					// What MaxLength cut before the first change can still expire. A place that comes with that change has the frames from it on read
					// again, where it can't: the box of the expired is another then, but none of the ten let go of by frame 17 is in it.
					let cut = !textures && max_length > 0.0 && again == 20;
					for i in 0..48 {
						let [mut once, twice]: [Seen; 2] = std::array::from_fn(|corrected| {
							let live = &mut scenes[corrected];
							let mut sets = Vec::new();
							if textures && (i == 8 || i == 12) {
								sets.push((i, "TextureLength", if i == 8 { 0.5 } else { 1.0 }));
							}
							if i == if corrected == 1 { again } else { again - 2 } {
								sets.push((again - 2, "End1", place));
							}
							if i == 20 {
								sets.push((late, "Lifetime", life));
							}
							push_ribbon(live, &file, &ribbon_set(i, ribbon_take(i, f64::from(i) * 0.13, &sets), 0..0));
							let trail = laid(live.frame().unwrap()).unwrap();
							if i == 19 {
								live.forget_before_all(if recent { at(i) as f32 } else { 0.1 });
							}
							(trail.0.iter().map(|point| (step(point.position0.x), point.time)).collect(), trail.3.map(|(low, high)| [low.x, high.x].map(step)))
						});
						compared += usize::from(i >= again);
						let case = format!("texture changed: {textures}, MinLength {min_length}, MaxLength {max_length}, Lifetime {life} for frame {late}, a place at {place} for frame {} with frame {again}, a recent past: {recent}, frame {i}", again - 2);
						if cut && i >= 20 {
							assert!(twice.1.is_none_or(|[low, _]| low >= 10), "{case}: {twice:?}");
							once.1 = twice.1;
						}
						if once != twice && !(again - 2..again).contains(&i) {
							wrong.push(format!("{case}: {twice:?} instead of {once:?}"));
							break;
						}
						// (what had expired by frame 19 stays so, and what a Lifetime of 1.5 for frame 14 found then keeps the time it had left)
						let expected = match (i, late, life, min_length, max_length) {
							(21, 10, 1.5, 0.0, 0.0) => Some((12..=21, Some([10, 11]))),
							(23, 10, 1.5, 0.0, 0.0) => Some((12..=23, Some([10, 11]))),
							(23, 14, 1.5, 0.0, 0.0) => Some((14..=23, Some([10, 13]))),
							_ => None,
						};
						if let Some((steps, expired)) = expected {
							assert_eq!((twice.0.iter().map(|point| point.0).collect(), twice.1), (steps.collect::<Vec<u32>>(), expired), "{case}");
						}
					}
				}
			}
		}
		assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n"));
		assert!(compared > 6_000, "{compared} frames after a place that came late");
	}

	/// A Lifetime that is set back late to what it was, for the only frame that changed it, brings back nothing that had gone by it: neither
	/// the Trail that goes on from where it rested nor one that is read again for a place that comes late draws from the last point there.
	#[test]
	fn a_shorter_lifetime_taken_back_late_brings_back_no_expired_point() {
		let resumes = 30;
		// (it rests from frame 6 on. A place comes two frames late, for a frame of its rest or one after it, the same place or another)
		for (set_places, late_place) in [(false, None), (true, None), (true, Some((27u32, -1.0))), (true, Some((27, -0.9))), (true, Some((31, -1.0))), (true, Some((31, -0.9)))] {
			for (min_length, recent) in [(0.0f32, false), (0.0, true), (0.1, false), (0.1, true)] {
				let file = ribbon(1.5, min_length, 2);
				let mut live = Live::new().with_mode(super::Mode::Kept);
				for i in 0..40u32 {
					let mut sets = Vec::new();
					match i {
						9 => sets.push((9, "Lifetime", 0.125)),
						25 => sets.push((9, "Lifetime", 1.5)),
						_ => {}
					}
					if let Some((frame, place)) = late_place.filter(|&(frame, _)| i == frame + 2) {
						sets.push((frame, "End1", place));
					}
					let along = if i <= 6 { i } else { 6 + i.saturating_sub(resumes - 1) };
					let take = ribbon_take(i, f64::from(along) * 0.13, &sets);
					let mut take = if set_places { ribbon_set(i, take, 0..0) } else { take };
					// (another one's place, whose past goes also where the trail still needs all of its own)
					take["actions"].as_array_mut().unwrap().push(serde_json::json!({"at": at(i), "target": "World.Holder.End2", "set": {"Position": [i, 0, 0]}}));
					push_ribbon(&mut live, &file, &take);
					let points = laid(live.frame().unwrap()).map_or(Vec::new(), |trail| trail.0);
					if i == 24 {
						live.forget_before_all(if recent { at(24) as f32 } else { 0.1 });
					}
					let case = format!("MinLength {min_length}, places set: {set_places}, a late place: {late_place:?}, a recent past: {recent}, frame {i}");
					if i == 8 {
						assert!(points.len() >= 5, "{case}: {points:?}");
					}
					// (with a MinLength one more point came in frame 7, which goes on with the attachments)
					if i >= 24 {
						assert!(i == 24 || live.kept.as_ref().unwrap().0.resolved().forgot(), "{case}: it has all of its past");
						assert!(points.iter().all(|point| point.time > at(8) as f32), "{case}: {points:?}");
					}
					if i == resumes && late_place.is_none_or(|(frame, _)| frame > i) {
						assert!(points.len() < 2, "{case}: a piece from where it rested, {points:?}");
					}
					if i == 39 {
						assert!(points.len() >= 8, "{case}: {points:?}");
					}
				}
			}
		}
	}

	/// What a Trail goes by in one test of what comes late.
	#[derive(Default)]
	struct LateCase<'a> {
		file: Vec<u8>,
		frames: u32,
		/// How far along it is at each frame
		place: Option<&'a dyn Fn(u32) -> f64>,
		/// Its ends are set, not in motion
		set_places: bool,
		/// (at which frame, what, to what)
		sets: Vec<(u32, &'a str, f64)>,
		/// The same after the frame that brings it
		late: Vec<(u32, (u32, &'a str, f64))>,
		/// A frame, where the Trail was at it as it was told first, and the frame that brings its right place
		wrong: Vec<(u32, f64, u32)>,
	}

	/// A Trail's points and the box of its expired ones
	type SeenTrail = (Vec<crate::scene::trails::TrailPoint>, Option<(glam::Vec3, glam::Vec3)>);

	/// A live scene that is told some of it late and lets go of its past after each frame, beside one that is told all of it in time and
	/// lets go of nothing: `seen` gets each frame, the first's Trail and the second's, and whether all has come by then.
	fn beside_in_time(case: &LateCase, mut seen: impl FnMut(u32, Option<SeenTrail>, Option<SeenTrail>, bool)) {
		let place = case.place.unwrap_or(&|i| f64::from(i) * 0.13);
		let told = case.late.iter().map(|late| late.0).chain(case.wrong.iter().map(|wrong| wrong.2)).max().unwrap_or(0);
		let [mut late, mut in_time] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
		for i in 0..case.frames {
			let take = |x: f64, sets: &[(u32, &str, f64)]| {
				let take = ribbon_take(i, x, sets);
				if case.set_places { ribbon_set(i, take, 0..0) } else { take }
			};
			let mut sets: Vec<_> = case.sets.iter().copied().filter(|set| set.0 == i).collect();
			let right = sets.iter().copied().chain(case.late.iter().map(|late| late.1).filter(|set| set.0 == i)).collect::<Vec<_>>();
			push_ribbon(&mut in_time, &case.file, &take(place(i), &right));
			sets.extend(case.late.iter().filter(|late| late.0 == i).map(|late| late.1));
			let first = case.wrong.iter().find(|wrong| wrong.0 == i).map_or(place(i), |wrong| wrong.1);
			let mut take = take(first, &sets);
			for &(frame, ..) in case.wrong.iter().filter(|wrong| wrong.2 == i) {
				let right = ribbon_set(frame, ribbon_take(frame, place(frame), &[]), 0..0);
				take["actions"].as_array_mut().unwrap().extend(right["actions"].as_array().unwrap().iter().cloned());
			}
			push_ribbon(&mut late, &case.file, &take);
			let [then, whole] = [&mut late, &mut in_time].map(|live| laid(live.frame().unwrap()).map(|trail| (trail.0, trail.3)));
			seen(i, then, whole, i >= told);
			late.forget_before_all(late.time());
		}
	}

	/// A Lifetime comes late for a frame before two others of a Trail, which the scene let go of its past after: those cut its points as
	/// they did, also of one whose ends are in motion, which doesn't need the rest of its past.
	#[test]
	fn a_lifetime_that_comes_late_leaves_those_set_after_it() {
		for (min_length, set_places) in [(0.0f32, false), (0.0, true), (0.3, false), (0.3, true)] {
			let case = LateCase { file: ribbon(2.0, min_length, 0), frames: 170, set_places, sets: vec![(5, "Lifetime", 0.5), (10, "Lifetime", 2.0)], late: vec![(21, (3, "Lifetime", 1.5))], ..Default::default() };
			let mut last = 0;
			beside_in_time(&case, |i, late, in_time, told| {
				if told {
					assert_eq!(late, in_time, "MinLength {min_length}, places set: {set_places}, frame {i}");
				}
				if late.is_some_and(|late| late.0.iter().any(|point| point.position0.x == 0.0)) {
					last = i;
				}
			});
			// (half a second from frame 5 on)
			assert_eq!(last, 35, "MinLength {min_length}, places set: {set_places}");
		}
	}

	/// A Trail that rests was told to be elsewhere for one frame. The right place comes once that point has expired and a Lifetime has come
	/// late: there was no such point, and the box of the expired ones doesn't have it. Also where the Trail had come from elsewhere, whose
	/// points are let go of, so that the scene has not all of its past any more.
	#[test]
	fn a_place_that_comes_late_takes_a_point_back_that_had_expired() {
		for (min_length, moved, late) in [0.0f32, 0.3].into_iter().flat_map(|length| [0u32, 30].map(|moved| (length, moved))).flat_map(|(length, moved)| [false, true].map(|late| (length, moved, late))) {
			let rests = f64::from(moved) * 0.13;
			let place = |i: u32| if i < moved { f64::from(i) * 0.13 } else { rests + f64::from(i.max(moved + 43) - moved - 43) * 0.13 };
			let sets = vec![(2, "Lifetime", 0.25)];
			let lifetimes = if late { vec![(moved + 30, (moved + 28, "Lifetime", 0.15))] } else { Vec::new() };
			let wrong = vec![(moved + 11, rests + 1.0, moved + 36)];
			let case = LateCase { file: ribbon(0.5, min_length, 0), frames: moved + 70, set_places: true, place: Some(&place), sets, late: lifetimes, wrong };
			let (mut wide, mut boxes) = (0, 0);
			beside_in_time(&case, |i, then, in_time, told| {
				let most = then.iter().flat_map(|then| then.1).map(|(_, high)| high.x).fold(0.0, f32::max);
				if told {
					assert_eq!(then, in_time, "MinLength {min_length}, {moved} frames in motion before, a Lifetime late: {late}, frame {i}");
					boxes += usize::from(then.is_some_and(|then| then.1.is_some()));
				} else {
					wide += usize::from(most == (rests + 1.0) as f32);
				}
			});
			assert!(boxes > 5 && (wide > 5 || min_length > 0.0), "MinLength {min_length}, {moved} frames in motion before: {boxes} boxes, {wide} with the point that was told wrong");
		}
	}

	/// The expired points that Roblox still keeps stay where they were when a place comes late, however long ago they came: also those of a
	/// Trail that has rested for longer than the 20 seconds that a live scene keeps of its past.
	#[test]
	fn a_place_that_comes_late_after_a_long_rest_leaves_the_expired_points() {
		let place = |i: u32| match i { 0..3 => 0.0, 3..6 => 100.0, 6..1510 => 2.0, _ => 2.0 + f64::from(i - 1509) * 0.13 };
		for (min_length, wrong) in [(0.0f32, vec![(1508, 2.0, 1510)]), (0.0, vec![(1512, 2.4, 1514)]), (0.0, vec![(8, 2.0, 1512)]), (0.3, vec![(1512, 2.4, 1514)])] {
			let sets = vec![(10, "Lifetime", 0.125)];
			let case = LateCase { file: ribbon(5.0, min_length, 0), frames: 1530, set_places: true, place: Some(&place), sets, wrong, ..Default::default() };
			let mut wide = 0;
			beside_in_time(&case, |i, late, in_time, told| {
				if told {
					assert_eq!(late, in_time, "MinLength {min_length}, {:?}, frame {i}", case.wrong);
					wide += usize::from(late.is_some_and(|late| late.1.is_some_and(|(_, high)| high.x == 100.0)));
				}
			});
			assert!(wide > 5, "MinLength {min_length}, {:?}: {wide} boxes with the point at 100", case.wrong);
		}
	}

	/// One end of a Trail is in motion and the other is set, at each frame or for the first time in the one that comes late, which can be the
	/// first change of the Trail too. A place of that end and a Lifetime come late for frames before others that the scene let go of its past after: the Trail is read again from
	/// there on by both ends, as where all of it came in time. No more of the motion is kept than its points need.
	#[test]
	fn a_trail_with_one_end_in_motion_is_read_again_by_both() {
		let place = |frame: u32, x: f64| serde_json::json!({"at": at(frame), "target": "World.Holder.End1", "set": {"Position": [x, -1.0, 0.0]}});
		let along = |frame: u32| f64::from(frame) * 0.13;
		// (what the second end is told at frame 19, before the right place comes for it at 21: that, another one or none at all; and whether
		// something had changed the Trail by then)
		let cases = [0.0f32, 0.3].into_iter().flat_map(|length| [(Some(0.0), true), (Some(1.0), true), (None, true), (None, false)].map(|(told, changed)| (length, told, changed)));
		for (min_length, told, changed) in cases {
			let file = ribbon(2.0, min_length, 0);
			let [mut late, mut in_time] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
			let mut boxes = 0;
			for i in 0..170 {
				let take = |sets: &[(u32, &str, f64)], places: Vec<serde_json::Value>| {
					let mut take = ribbon_take(i, along(i), sets);
					take["motion"].as_array_mut().unwrap().truncate(1);
					take["actions"].as_array_mut().unwrap().extend(places);
					take
				};
				let sets: Vec<_> = [(5, "Lifetime", 0.5), (10, "Lifetime", 2.0)].into_iter().filter(|set| changed && set.0 == i).collect();
				// (one that is set for the first time stays there)
				let each = told.is_some() || i == 19;
				let right = sets.iter().copied().chain((i == 3).then_some((3, "Lifetime", 1.5))).collect::<Vec<_>>();
				push_ribbon(&mut in_time, &file, &take(&right, each.then(|| place(i, along(i))).into_iter().collect()));
				let mut places: Vec<_> = (told.is_some() && i != 19).then(|| place(i, along(i))).into_iter().collect();
				places.extend(told.filter(|_| i == 19).map(|beside| place(19, along(19) + beside)));
				places.extend((i == 21).then(|| place(19, along(19))));
				push_ribbon(&mut late, &file, &take(&sets.iter().copied().chain((i == 21).then_some((3, "Lifetime", 1.5))).collect::<Vec<_>>(), places));
				let [then, whole] = [&mut late, &mut in_time].map(|live| laid(live.frame().unwrap()));
				if i >= 21 {
					assert_eq!(then, whole, "MinLength {min_length}, told {told:?} at first, changed before: {changed}, frame {i}");
					boxes += usize::from(whole.is_some_and(|trail| trail.3.is_some()));
				}
				late.forget_before_all(late.time());
			}
			let [kept, _] = end_keys(&late);
			// (the 120 frames of its longest Lifetime, up to ten expired points and what is read beside them)
			assert!(boxes > 5 && kept < 140, "MinLength {min_length}, told {told:?} at first, changed before: {changed}: {boxes} boxes, {kept} of 170 keys kept");
		}
	}

	/// A Trail's first frame changes it where it gives it another Lifetime than the file does, not where it takes that back at once: from
	/// then on it keeps the most points a changed one does, or all of them. The same where that comes only once the points are out and the
	/// scene let go of its past, and in the frame drawn alone. A Trail that is given another Attachment begins again there: what was
	/// changed before is what it begins with.
	#[test]
	fn a_trail_s_first_frame_changes_what_the_file_gives_it() {
		use crate::scene::trails::MOST_POINTS;
		let frames = 12_000u32;
		let time = |i: u32| f64::from(i) / 1200.0;
		let file = ribbon(20.0, 0.0, 0);
		let set = |frame: u32, name: &str, value: serde_json::Value| serde_json::json!({"at": time(frame), "target": "World.Holder.Ribbon", "set": {name: value}});
		let lifetime = |frame: u32, value: f64| set(frame, "Lifetime", value.into());
		let other = || vec![set(10, "Attachment1", "World.Holder.End2".into())];
		// what comes in time in any case, the Lifetimes that can come late, and how many points are out at the end
		let cases = [
			(Vec::new(), vec![lifetime(0, 19.0)], MOST_POINTS + 1),
			(Vec::new(), vec![lifetime(0, 19.0), lifetime(0, 20.0)], frames as usize + 1),
			(Vec::new(), vec![lifetime(0, 19.0), lifetime(1, 20.0)], MOST_POINTS + 1),
			(other(), vec![lifetime(3, 19.0)], frames as usize - 9),
			(other(), vec![lifetime(10, 19.0)], MOST_POINTS + 1),
			(other(), vec![lifetime(3, 19.0), lifetime(12, 18.0)], MOST_POINTS + 1),
		];
		for (case, (always, lifetimes, most)) in cases.into_iter().enumerate() {
			let take = |range: std::ops::Range<u32>, actions: Vec<serde_json::Value>| {
				let motion: Vec<_> = [("End0", 1.0), ("End1", -1.0)].into_iter().map(|(name, y)| {
					let keys: Vec<_> = range.clone().map(|i| serde_json::json!({"at": time(i), "cframe": [f64::from(i) * 0.01, y, 0]})).collect();
					serde_json::json!({"target": format!("World.Holder.{name}"), "keys": keys})
				}).collect();
				serde_json::json!({"frames": range.map(time).collect::<Vec<_>>(), "motion": motion, "actions": actions})
			};
			let all = always.iter().chain(&lifetimes).cloned().collect::<Vec<_>>();
			let in_time = [take(0..frames, all), take(frames..frames + 1, Vec::new())];
			let late = [take(0..frames, always), take(frames..frames + 1, lifetimes)];
			let ends = [&in_time, &late].map(|takes| {
				let mut live = Live::new().with_mode(super::Mode::Kept);
				push_ribbon(&mut live, &file, &takes[0]);
				live.frame().unwrap();
				live.forget_before_all(live.time());
				assert!(live.kept.as_ref().unwrap().0.resolved().forgot());
				push_ribbon(&mut live, &file, &takes[1]);
				laid(live.frame().unwrap()).unwrap()
			});
			let (mut document, recording) = recorded_ribbon(&file, &in_time);
			let still = document.copy();
			let resolved = recording.resolve_at(&still, time(frames) as f32).unwrap();
			let undo = resolved.apply_state(&mut document).unwrap();
			let mut scene = crate::scene::extract::extract(&document);
			resolved.apply_history(&document, &mut scene);
			undo.restore(&mut document);
			let alone = laid(&scene).unwrap();
			let counts = [&ends[0], &ends[1], &alone].map(|trail| trail.0.len());
			assert_eq!(counts, [most; 3], "case {case}: in time, late and alone");
			assert!(ends[0] == alone && ends[1] == alone, "case {case}");
		}
	}

	/// A Clear comes late, alone or with a Lifetime for the same frame, in either order, the first that change a Trail in motion: no point from
	/// before that frame is left, as where they came in time. In a scene that let go of what came before then, and in one that let go of all it can.
	#[test]
	fn a_clear_that_comes_late_leaves_nothing_from_before_it() {
		for (min_length, set_places, window) in [0.0f32, 0.3].into_iter().flat_map(|length| [(false, 15), (false, 0), (true, 0)].map(|(set, window)| (length, set, window))) {
			for told in [&[(15, "Clear", 1.0), (15, "Lifetime", 0.125)][..], &[(15, "Lifetime", 0.125), (15, "Clear", 1.0)], &[(15, "Clear", 1.0)]] {
				let file = ribbon(2.0, min_length, 0);
				let [mut late, mut in_time] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
				for i in 0..60u32 {
					let take = |frame: u32| {
						let take = ribbon_take(i, f64::from(i) * 0.13, if i == frame { told } else { &[] });
						if set_places { ribbon_set(i, take, 0..0) } else { take }
					};
					push_ribbon(&mut in_time, &file, &take(15));
					push_ribbon(&mut late, &file, &take(21));
					let [then, whole] = [&mut late, &mut in_time].map(|live| laid(live.frame().unwrap()));
					if i >= 21 {
						assert_eq!(then, whole, "MinLength {min_length}, places set: {set_places}, window {window}, {told:?}, frame {i}");
						assert!(whole.unwrap().0.iter().all(|point| f64::from(point.position0.x) > 14.5 * 0.13));
					}
					late.forget_before_all(late.time() - at(window) as f32);
					assert!(i < 20 || late.kept.as_ref().unwrap().0.resolved().forgot());
				}
			}
		}
	}

	/// A long Trail whose first frame changes its Lifetime for good, once its points are out: that comes late together with the right place of
	/// a later frame, so that all is read again from the first frame on. It keeps the most points a changed one does, as in time.
	#[test]
	fn a_late_place_and_the_first_frame_s_lifetime_leave_the_most_points() {
		use crate::scene::trails::MOST_POINTS;
		let frames = 12_000u32;
		let time = |i: u32| f64::from(i) / 1200.0;
		let file = ribbon(20.0, 0.0, 0);
		let set = |i: u32, target: &str, name: &str, value: serde_json::Value| serde_json::json!({"at": time(i), "target": format!("World.Holder.{target}"), "set": {name: value}});
		let place = |i: u32, y: f64| set(i, "End1", "Position", serde_json::json!([f64::from(i) * 0.01, y, 0]));
		for moved in [0, 6_000, 11_990] {
			let lifetime = set(0, "Ribbon", "Lifetime", 19.0.into());
			let first = |in_time: bool| {
				let places = (0..frames).map(|i| place(i, if i == moved && !in_time { -2.0 } else { -1.0 }));
				let actions = in_time.then(|| lifetime.clone()).into_iter().chain(places).collect::<Vec<_>>();
				serde_json::json!({"frames": (0..frames).map(time).collect::<Vec<_>>(), "motion": [], "actions": actions})
			};
			let ends = [true, false].map(|in_time| {
				let mut live = Live::new().with_mode(super::Mode::Kept);
				push_ribbon(&mut live, &file, &first(in_time));
				live.frame().unwrap();
				live.forget_before_all(live.time());
				assert!(live.kept.as_ref().unwrap().0.resolved().forgot());
				let late = if in_time { Vec::new() } else { vec![lifetime.clone(), place(moved, -1.0)] };
				let actions = late.into_iter().chain([place(frames, -1.0)]).collect::<Vec<_>>();
				push_ribbon(&mut live, &file, &serde_json::json!({"frames": [time(frames)], "motion": [], "actions": actions}));
				laid(live.frame().unwrap()).unwrap()
			});
			assert_eq!(ends.each_ref().map(|trail| trail.0.len()), [MOST_POINTS + 1; 2], "the place of frame {moved}: in time and late");
			assert!(ends[0] == ends[1], "the place of frame {moved}");
		}
	}

	/// Places and Lifetimes that come late, by chance, for frames whose points no other scene could have lost by then: the Trail is the
	/// same as where all of it came in time, with the expired points that Roblox still keeps.
	#[test]
	fn what_comes_late_leaves_a_trail_as_in_time() {
		let (mut compared, mut boxes, mut wrong) = (0, 0, Vec::new());
		for run in 0..160u32 {
			let mut seed = run.wrapping_mul(2_654_435_761) + 1;
			let mut chance = |most: u32| {
				seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
				(seed >> 16) % most
			};
			// (every other one moves on in each frame, the rest stand still now and then)
			let (rests, min_length) = (run % 2 == 1, [0.0f32, 0.0, 0.1, 0.4][run as usize / 2 % 4]);
			let mut along = vec![0.0f64];
			for _ in 1..90 {
				let step = if rests && chance(3) > 0 { 0.0 } else { f64::from(1 + chance(4)) / 16.0 };
				along.push(along.last().unwrap() + step);
			}
			let place = |i: u32| along[i as usize];
			let mut case = LateCase { file: ribbon(0.7, min_length, 0), frames: 90, set_places: true, place: Some(&place), sets: vec![(1, "Lifetime", 0.6)], ..Default::default() };
			for frame in (4..76).step_by(9) {
				let (at, lifetime) = (frame + chance(6), f64::from(16 + chance(20)) / 64.0);
				if chance(2) == 0 {
					// (a shorter one than any before it, so that it leaves nothing that had gone by those)
					case.late.push((at + 1 + chance(5), (at, "Lifetime", 0.25 - f64::from(frame) / 1024.0)));
				} else if case.late.is_empty() {
					case.sets.push((at, "Lifetime", lifetime));
				}
				let at = frame + chance(6);
				case.wrong.push((at, along[at as usize] + f64::from(chance(9)) / 8.0 - 0.5, at + 1 + chance(5)));
			}
			let (mut due, late) = (vec![false; 90], case.late.iter().map(|late| (late.1.0, late.0)).chain(case.wrong.iter().map(|wrong| (wrong.0, wrong.2))));
			late.for_each(|(from, to)| due[from as usize..to as usize].fill(true));
			beside_in_time(&case, |i, late, in_time, _| {
				if due[i as usize] {
					return;
				}
				compared += 1;
				let (Some(late), Some(in_time)) = (late, in_time) else { panic!("run {run}, frame {i}") };
				// (which ten go at a time depends on how many there were, so on the points that were told wrong)
				let same = late.0 == in_time.0 && (rests || min_length > 0.0 || late.1 == in_time.1);
				boxes += usize::from(!rests && min_length == 0.0 && in_time.1.is_some());
				if !same && wrong.last().is_none_or(|&(last, _)| last != run) {
					wrong.push((run, format!("run {run}, MinLength {min_length}, rests: {rests}, frame {i}, sets {:?}, late {:?}, told wrong {:?}:\n{late:?} instead of\n{in_time:?}", case.sets, case.late, case.wrong)));
				}
			});
		}
		assert!(wrong.is_empty(), "{} runs wrong:\n{}", wrong.len(), wrong[0].1);
		assert!(compared > 4_000 && boxes > 400, "{compared} compared, {boxes} boxes");
	}

	/// The second change of a Trail comes late, for a frame it has expired points from: it kept nothing of where its ends were since those,
	/// only since the oldest that had time left. So it is read again from there on, and what is drawn is as in time.
	#[test]
	fn a_second_change_that_comes_late_reads_no_motion_that_is_gone() {
		for (min_length, what, value) in [0.0f32, 0.4].into_iter().flat_map(|length| [("Clear", 1.0), ("Enabled", 1.0), ("TextureLength", 0.5)].map(|(what, value)| (length, what, value))) {
			let file = ribbon(0.1, min_length, 0);
			let [mut late, mut in_time] = [(), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
			for i in 0..60u32 {
				let take = |frame: u32| {
					let sets: Vec<_> = [(38, (38, "Lifetime", 0.2)), (frame, (25, what, value))].into_iter().filter(|set| set.0 == i).map(|set| set.1).collect();
					// (straight on, so that a few frames in one place leave it without a ribbon where it has a MinLength)
					let mut take = ribbon_take(i, f64::from(i) * 0.13, &sets);
					take["motion"][0]["keys"][0]["cframe"][1] = 1.0.into();
					take
				};
				push_ribbon(&mut in_time, &file, &take(25));
				push_ribbon(&mut late, &file, &take(39));
				let [then, whole] = [&mut late, &mut in_time].map(|live| laid(live.frame().unwrap()).unwrap());
				if i >= 39 {
					if min_length == 0.0 {
						assert!(whole.0.len() > 1);
						assert_eq!(then.0, whole.0, "{what}, frame {i}");
					} else {
						// (which frames have a point goes by the first it is read from)
						let stood = |point: &crate::scene::trails::TrailPoint| (0..=i).any(|frame| (point.position0.x - frame as f32 * 0.13).abs() < 1e-4) && point.position1.x == point.position0.x;
						assert!(then.0.len().abs_diff(whole.0.len()) <= 1 && then.0.iter().all(stood), "{what}, frame {i}: {then:?} for {whole:?}");
						assert_eq!(then.0.last().unwrap().position0, whole.0.last().unwrap().position0, "{what}, frame {i}");
						// (it is drawn at once: a ribbon has two)
						assert!(i > 39 || then.0.len() > 1 && whole.0.len() > 1, "{what}: {then:?} for {whole:?}");
					}
				}
				late.forget_before_all(late.time());
			}
		}
	}

	/// Something a Trail is told: for which frame, in which it comes, and what: one of its own sets, "Enabled" or "Clear" ([`ribbon_take`]),
	/// how far along an end is, or which End its second attachment is. A switch can also be "Initial" (back to the file's), "Force" (it wins over
	/// the plain ones from then on) or "Tween" (by keys that switch it from the first frame on). Or it is of an instance that isn't the Trail's:
	/// "Beside", a Clear or a switch, and "Elsewhere", a place.
	#[derive(Clone, Debug)]
	struct Told {
		at: u32,
		comes: u32,
		what: &'static str,
		value: f64,
	}

	impl Told {
		/// The first frame that it can change
		fn from(&self) -> u32 {
			// (off for up to three frames before, or from there on)
			if self.what == "Tween" && self.value > 0.0 { self.at.saturating_sub(3).max(1) } else { self.at }
		}

		fn switches(&self) -> bool {
			matches!(self.what, "Enabled" | "Initial" | "Force" | "Tween")
		}
	}

	/// How an end of a Trail moves in [`apart_from_in_time`]
	#[derive(Clone, Copy, Debug, PartialEq)]
	enum Moves {
		Keys,
		Sets,
		/// It stays where it is, or where it was told once, on its part
		Not,
	}

	#[derive(Clone, Debug)]
	struct Order {
		lifetime: f32,
		min_length: f32,
		max_length: f32,
		ends: [Moves; 2],
		/// Its part is in motion
		carried: bool,
		along: Vec<f64>,
		/// The scene lets go of what came so many frames before, after each it draws
		window: u32,
		/// It draws one frame in so many
		draws: u32,
		/// What is in motion was still until the second of these frames came, with the keys since the first
		starts: Option<(u32, u32)>,
		told: Vec<Told>,
	}

	impl Order {
		/// The take of the frames from `first` to `last` for one that knows by then what came until frame `last`: what is for those frames,
		/// and what is `late` for the ones before.
		fn take(&self, first: u32, last: u32, late: bool) -> serde_json::Value {
			let spot = |end: usize, i: u32, x: f64| [x, if end == 0 { 1.0 + (f64::from(i) * 0.3).sin() } else { -(end as f64) }, 0.0];
			let set = |end: usize, i: u32, x: f64| serde_json::json!({"at": at(i), "target": format!("World.Holder.End{end}"), "set": {"Position": spot(end, i, x)}});
			let (mut keys, mut actions) = ([const { Vec::new() }; 4], Vec::new());
			let tweens = std::cell::RefCell::new(Vec::new());
			let say = |i: u32, actions: &mut Vec<serde_json::Value>, told: &Told| match (["End0", "End1"].iter().position(|end| *end == told.what), told.what) {
				(Some(end), _) => match self.ends[end] {
					Moves::Keys => {}
					Moves::Sets if i == told.at && told.comes <= told.at => {}
					Moves::Sets => actions.push(set(end, told.at, self.along[told.at as usize])),
					Moves::Not => actions.push(set(end, told.at, told.value)),
				},
				(_, "Beside") if told.value > 0.0 => actions.push(serde_json::json!({"at": at(told.at), "target": "World.Holder.Beside", "clear": true})),
				(_, "Beside") => actions.push(serde_json::json!({"at": at(told.at), "target": "World.Holder.Beside", "enabled": false})),
				(_, "Elsewhere") => actions.push(serde_json::json!({"at": at(told.at), "target": "World.Holder.Beside", "set": {"Position": [told.value, 3, 0]}})),
				(_, "Initial") => actions.push(serde_json::json!({"at": at(told.at), "target": "World.Holder.Ribbon", "set": {"Enabled": {"initial": true}}})),
				(_, "Force") => actions.push(serde_json::json!({"at": at(told.at), "target": "World.Holder.Ribbon", "enabled": told.value > 0.0, "force": true})),
				(_, "Tween") => {
					let switches = if told.value > 0.0 { vec![(0, true), (told.from(), false), (told.at, true)] } else { vec![(0, true), (told.at, false)] };
					let keys: Vec<_> = switches.iter().map(|&(i, on)| serde_json::json!({"at": at(i), "value": on})).collect();
					tweens.borrow_mut().push(serde_json::json!({"target": "World.Holder.Ribbon", "property": "Enabled", "keys": keys}));
				}
				(_, "Attachment1") => actions.push(serde_json::json!({"at": at(told.at), "target": "World.Holder.Ribbon", "set": {"Attachment1": format!("World.Holder.End{}", told.value)}})),
				_ => actions.extend(ribbon_take(0, 0.0, &[(told.at, told.what, told.value)])["actions"].as_array().unwrap().iter().cloned()),
			};
			let (from, comes) = self.starts.unwrap_or_default();
			let first_keys = if late && last == comes { from.min(first) } else { first };
			for i in first_keys..=last {
				let x = self.along[i as usize];
				let moving = last >= comes && i >= from;
				if self.carried && moving {
					keys[3].push(serde_json::json!({"at": at(i), "cframe": [x * 2.0, x, 0]}));
				}
				for (end, moves) in self.ends.into_iter().chain([Moves::Keys]).enumerate() {
					match moves {
						Moves::Keys if moving => keys[end].push(serde_json::json!({"at": at(i), "cframe": spot(end, i, x)})),
						Moves::Sets if i >= first => {
							// (first told where it wasn't, where its right place comes later)
							let wrong = self.told.iter().find(|told| told.at == i && told.what == ["End0", "End1"][end]).filter(|told| told.comes > last);
							actions.push(set(end, i, x + wrong.map_or(0.0, |told| told.value)));
						}
						_ => {}
					}
				}
				self.told.iter().filter(|told| i >= first && told.comes <= last && told.at == i).for_each(|told| say(i, &mut actions, told));
			}
			self.told.iter().filter(|told| late && told.comes == last && told.at < first).for_each(|told| say(last, &mut actions, told));
			let motion: Vec<_> = keys.into_iter().enumerate().filter(|(_, keys)| !keys.is_empty())
				.map(|(end, keys)| serde_json::json!({"target": if end == 3 { "World.Holder".to_string() } else { format!("World.Holder.End{end}") }, "keys": keys})).collect();
			serde_json::json!({"frames": (first..=last).map(at).collect::<Vec<_>>(), "motion": motion, "actions": actions, "tweens": tweens.into_inner()})
		}

		/// `live`, which is told in time all that comes and lets go of nothing, on to frame `i`: begun again where something comes late.
		fn whole(&self, live: &mut Live, i: u32) -> LaidTrail {
			let late = self.starts.is_some_and(|(_, comes)| comes == i) || self.told.iter().any(|told| told.comes == i && told.from() < i);
			if late {
				*live = Live::new().with_mode(super::Mode::Kept);
			}
			push_ribbon(live, &ribbon_of(self.lifetime, self.min_length, 2, self.max_length), &self.take(if late { 0 } else { i }, i, false));
			laid(live.frame().unwrap()).unwrap_or_default()
		}

		/// Whether something that is told makes the Trail another one than it is by all that came until then.
		fn changes(&self, told: &Told) -> bool {
			match told.what {
				"Beside" | "Elsewhere" => false,
				"End0" | "End1" => match self.ends[usize::from(told.what == "End1")] {
					Moves::Keys => false,
					Moves::Sets => told.value != 0.0 && !self.told.iter().any(|other| other.what == told.what && other.at == told.at && other.comes < told.comes),
					Moves::Not => true,
				},
				"Enabled" if !self.told.iter().any(|other| other.switches() && other.what != "Enabled") => {
					let switches = |at: std::ops::RangeInclusive<u32>| self.told.iter().filter(move |other| other.what == "Enabled" && other.comes <= told.comes && at.contains(&other.at));
					let before = switches(0..=told.at.saturating_sub(1)).max_by_key(|other| (other.at, other.comes)).map_or(1.0, |other| other.value);
					before != told.value || switches(told.at..=told.at).any(|other| other.value != told.value)
				}
				_ => true,
			}
		}

		/// The same without anything that takes a point of it but a Clear: when each was made
		fn all_points(&self) -> Self {
			let mut all = self.clone();
			all.told.retain(|told| !matches!(told.what, "Lifetime" | "MaxLength"));
			Self { lifetime: 20.0, max_length: 0.0, ..all }
		}
	}

	/// What [`apart_from_in_time`] went through
	#[derive(Clone, Copy, Debug, Default)]
	struct Went {
		/// Frames drawn, and those of them with a box of expired points that was compared too
		frames: usize,
		boxes: usize,
		/// Frames without some of the points that had gone, those with another box, with another length behind or whose texture lies elsewhere, those of
		/// a Trail that began late, those with points more, and those after its first motion
		fewer: usize,
		more: usize,
		box_apart: usize,
		length_apart: usize,
		texture_apart: usize,
		began: usize,
		started: usize,
		/// It ended before the last frame
		ended: bool,
	}

	/// The first frame that a live Trail which is told some of it late, in a scene that lets go of its past, is not the same in as one that is
	/// told in time all that came until then and keeps its whole past. What it can't have as that one is left out as long as it lasts:
	/// - A point that was gone in the other by what had come until some frame before, and one that something late gives it from before the newest of
	///   those. The rest are compared.
	/// - The box of the expired, once one of those points is missing, or a MaxLength comes late for a frame before one that let go of a point, or a
	///   Lifetime for one before ten expired were let go of: those aren't counted again, so the next ten can be others.
	///   Of a Trail with a MaxLength it can with anything that comes late for such a frame, and once its first Lifetime, MaxLength, TextureLength or
	///   TextureMode comes late. The texture can once something
	///   comes late for the frame of a TextureMode that ended Stretch or Wrap, or for one before it, and a point went since that one.
	///   So can that of the only point it has, with a TextureLength for a frame since the one before it is missing: in the other that lays it from there.
	/// - Once something comes late for the time before the oldest point left: that box, and what goes by such points. That is the length behind the Trail
	///   for a place, a switch, a Clear, a MinLength, another attachment or, with a MinLength, all but a Lifetime, and where its texture begins for those and for a TextureLength or TextureMode.
	///   All that until a Clear or another attachment takes all points. (A Trail at rest goes on from its last point, also once that is past its time
	///   and nothing of it shows.)
	/// - Where a Trail has no point as something comes late for it, what comes before the first frame since the one it drew last. With a MinLength, or after a rest,
	///   its next points can be others too, and so can those with a MinLength, or for a place after a rest, where none is as old as what comes late: until two of them are the
	///   same they only have to be where its ends were.
	/// - Where the first Lifetime, MaxLength, TextureLength or TextureMode of a Trail with a MaxLength comes late: points MaxLength had cut for a while between
	///   that one's frame and now, until they are cut again.
	/// - Where the first motion of its ends comes, the point of the time before that: only those since the first key are compared.
	///
	/// A switch, Clear or MinLength that comes late while the scene still has its whole past counts from the next frame on until something
	/// changes another of the Trail's settings, so there it ends.
	fn apart_from_in_time(order: &Order) -> (Option<String>, Went) {
		let file = ribbon_of(order.lifetime, order.min_length, 2, order.max_length);
		let all = order.all_points();
		let [mut late, mut whole, mut whole_all] = [(), (), ()].map(|()| Live::new().with_mode(super::Mode::Kept));
		let rests = order.along.windows(2).any(|pair| pair[0] == pair[1]);
		let mut went = Went::default();
		// (when the newest point that was gone by some frame was made, and the frames in which one more was)
		let (mut gone, mut let_go) = (f32::NEG_INFINITY, Vec::new());
		// (the newest of the last ten expired that were let go of together, and the frames in which ten were)
		let (mut ten, mut tens) = (f32::NEG_INFINITY, Vec::new());
		// (when all that there ever were came, those that were gone, and until when there can't be any)
		let (mut known, mut were_gone, mut none_until) = (std::collections::HashSet::new(), std::collections::HashSet::new(), f32::NEG_INFINITY);
		// (the frame drawn last, and when its oldest point was made)
		let (mut drawn, mut oldest): (Option<u32>, Option<f32>) = (None, None);
		// (what can differ: the box, the length behind and the texture)
		let (mut can_differ, mut began, mut first) = ([false; 3], false, None);
		// (since when the only point it has is without the one before it)
		let mut alone: Option<u32> = None;
		// (it can have points that a MaxLength cut for a while before its first change came)
		let mut uncut = false;
		for i in 0..order.along.len() as u32 {
			let forgot = late.kept.as_ref().is_some_and(|kept| kept.0.resolved().forgot());
			let told = |what: &[&str]| order.told.iter().any(|told| told.comes <= i && what.contains(&told.what));
			if !forgot && !told(&["Lifetime", "MaxLength", "TextureLength", "TextureMode"]) && order.told.iter().any(|told| told.comes == i && told.from() < i && (told.switches() || matches!(told.what, "Clear" | "MinLength"))) {
				went.ended = true;
				return (None, went);
			}
			push_ribbon(&mut late, &file, &order.take(i, i, true));
			let (then, made) = (order.whole(&mut whole, i), all.whole(&mut whole_all, i).0);
			// (what was gone, and when, by what it knew in the frame before)
			let (gone_then, let_go_then, tens_then) = (gone, let_go.len(), tens.len());
			let first_left = oldest.map_or(gone, |oldest| gone.max(oldest - 1e-4));
			were_gone.extend(made.iter().map(|point| point.time).filter(|time| *time <= first_left && !known.contains(&time.to_bits())).map(f32::to_bits));
			known.extend(made.iter().map(|point| point.time.to_bits()));
			// (it has the newest of them)
			let hidden = made.len() - then.0.len();
			were_gone.extend(made[..hidden].iter().map(|point| point.time.to_bits()));
			if let Some(point) = made[..hidden].last().filter(|point| point.time > gone) {
				gone = point.time;
				let_go.push(i);
			}
			if made.iter().filter(|point| ten < point.time && point.time <= gone).count() >= crate::scene::playback::TRAIL_HELD {
				ten = gone;
				tens.push(i);
			}
			let begins = made.first().map(|point| point.time);
			if begins > first && !order.told.iter().any(|told| told.comes == i && told.from() < i) {
				can_differ = [false; 3];
			}
			first = begins;
			let (spaced, cut) = (order.min_length > 0.0 || told(&["MinLength"]), order.max_length > 0.0 || told(&["MaxLength"]));
			for told in order.told.iter().filter(|told| told.comes == i && told.from() < i && order.changes(told)) {
				// (after a rest, or with a MinLength, the last of them went on until the next one came)
				let before_gone = at(told.from()) as f32 <= gone_then.max(first_left) + 1e-4;
				let lives = ["Lifetime", "MaxLength"].contains(&told.what);
				can_differ[0] |= before_gone || (told.what == "MaxLength" || cut) && let_go[..let_go_then].iter().any(|&frame| told.from() <= frame);
				can_differ[0] |= told.what == "Lifetime" && tens[..tens_then].iter().any(|&frame| told.from() <= frame);
				can_differ[1] |= before_gone && if spaced { told.what != "Lifetime" } else { !lives && !["TextureLength", "TextureMode"].contains(&told.what) };
				can_differ[2] |= can_differ[1] || before_gone && !lives;
				// (the places that a TextureMode left go by all the points there were at its frame, which is read again)
				let modes = || order.told.iter().filter(|mode| mode.what == "TextureMode" && mode.comes <= i);
				let before = |mode: &Told| modes().filter(|other| (other.at, other.comes) < (mode.at, mode.comes)).max_by_key(|other| (other.at, other.comes)).map_or(2.0, |other| other.value);
				let modes = modes().filter(|mode| told.what != "Lifetime" && mode.at >= told.from() && mode.value == 2.0 && before(mode) != 2.0);
				can_differ[2] |= modes.map(|mode| mode.at).any(|mode| let_go[..let_go_then].iter().any(|&frame| mode <= frame + 1));
				if cut {
					// (what MaxLength cut in the last frame it drew goes as the next begins)
					were_gone.extend(oldest.map(f32::to_bits));
				}
			}
			// (its first change, of what one had to come late for: from that frame on MaxLength's points aren't among the expired, and how many of those went at a
			// time by then goes by the points alone)
			let lays = |told: &&Told| ["Lifetime", "MaxLength", "TextureLength"].contains(&told.what) || told.what == "TextureMode" && order.told.iter().any(|told| told.what == "TextureMode" && told.value != 2.0);
			let first_change = |by: u32| order.told.iter().filter(lays).filter(|told| told.comes <= by).map(|told| told.at).min().unwrap_or(u32::MAX);
			let (was, now) = (i.checked_sub(1).map_or(u32::MAX, &first_change), first_change(i));
			if forgot && now < was {
				can_differ[0] |= cut && now < i;
				uncut |= cut && now < i;
			}
			if (i + 1) % order.draws != 0 {
				continue;
			}
			let mut now = laid(late.frame().unwrap()).unwrap_or_default();
			let since = drawn.map_or(0, |drawn| drawn + 1);
			let came = || order.told.iter().filter(|told| (since..=i).contains(&told.comes) && told.from() < told.comes && told.from() < since && order.changes(told));
			if forgot && came().any(|told| told.what != "Lifetime") {
				if let Some(oldest) = oldest {
					// (one at rest stays where it was by then, and the place it should have had by now lays another)
					let places = |told: &Told| ["End0", "End1", "Attachment1"].contains(&told.what);
					began |= came().any(|told| (spaced || rests && places(told)) && at(told.from()) < f64::from(oldest) - 1e-4);
				} else {
					began |= spaced || rests;
					none_until = at(since) as f32 - 1e-4;
					can_differ = [true; 3];
				}
			}
			// (what lies behind the first point is summed up again from another one: the same but for rounding, and so is the texture)
			let near = |a: f32, b: f32| (a - b).abs() <= b.abs() * 2e-6;
			if near(now.2, then.2) {
				now.2 = then.2;
			}
			let missing = then.0.len().saturating_sub(now.0.len());
			let fewer = missing > 0 && made[hidden..hidden + missing].iter().all(|point| point.time <= none_until || were_gone.contains(&point.time.to_bits()));
			// (that of the points it has)
			let texture = match (now.1.places(&now.0), then.1.places(&then.0)) {
				(None, None) => true,
				(None, _) if fewer && now.0.is_empty() => true,
				(Some(now), Some(then)) => now.iter().zip(&then[if fewer { missing } else { 0 }..]).all(|(now, then)| near(now[0], then[0]) && near(now[1], then[1])),
				_ => false,
			};
			// (the first of those left begins the ribbon there, and what lies behind it is another length)
			let mut left = then.0[if fewer { missing } else { 0 }..].to_vec();
			left.iter_mut().take(1).for_each(|point| point.starts_strip = true);
			// (nor are they among the expired later)
			can_differ[0] |= fewer;
			alone = (fewer && now.0.len() == 1).then_some(alone.unwrap_or_else(|| came().map(|told| told.from()).min().unwrap_or(since)));
			can_differ[2] |= !texture && alone.is_some_and(|alone| order.told.iter().any(|told| told.what == "TextureLength" && told.comes <= i && told.at >= alone));
			let same = now.0 == left;
			let more = now.0.len().saturating_sub(then.0.len());
			uncut &= more > 0 && !then.0.is_empty() && now.0[more..].iter().zip(&then.0).enumerate().all(|(index, (now, then))| (now.time, now.position0, now.position1) == (then.time, then.position0, then.position1) && (index == 0 || now.starts_strip == then.starts_strip));
			let empty = [&now, &then].iter().all(|trail| trail.0.is_empty() && trail.3.is_none());
			// (where the point is that a Trail at rest keeps past its time shows only once it goes on)
			began &= !(same && now.0.len() > 1);
			went.frames += 1;
			if let Some((from, _)) = order.starts.filter(|&(_, comes)| comes <= i) {
				let [now_since, then_since] = [&now.0, &then.0].map(|points| {
					let mut since: Vec<_> = points.iter().copied().filter(|point| point.time > at(from) as f32 + 1e-4).collect();
					since.iter_mut().take(1).for_each(|point| point.starts_strip = true);
					since
				});
				went.started += usize::from(then_since.len() > 1);
				if now_since != then_since {
					return (Some(format!("frame {i}, in motion since {from}:\n{now:?} instead of\n{then:?}")), went);
				}
			} else if began {
				went.began += 1;
				let mut places = order.all_points();
				places.told.retain(|told| ["End0", "End1", "Attachment1"].contains(&told.what));
				places.min_length = 0.0;
				let mut live = Live::new().with_mode(super::Mode::Kept);
				push_ribbon(&mut live, &ribbon(20.0, 0.0, 2), &places.take(0, i, false));
				let places = laid(live.frame().unwrap()).unwrap_or_default().0;
				if let Some(wrong) = now.0.iter().find(|point| !places.iter().any(|place| (place.position0, place.position1) == (point.position0, point.position1))) {
					return (Some(format!("frame {i}, begun late:\n{now:?} instead of\n{then:?}\nlast {wrong:?}, where the ends never were")), went);
				}
				can_differ = [true; 3];
			} else if uncut {
				went.more += 1;
			} else if !same {
				return (Some(format!("frame {i}, {missing} fewer:\n{now:?} instead of\n{then:?}\nlast {oldest:?}, gone {gone}")), went);
			} else {
				let apart = [!fewer && !empty && now.3 != then.3, !fewer && !empty && now.2 != then.2, !texture];
				if let Some(which) = (0..3).find(|&which| apart[which] && !can_differ[which]) {
					return (Some(format!("frame {i}, the {}:\n{now:?} instead of\n{then:?}\nlast {oldest:?}, gone {gone}", ["box", "length behind", "texture"][which])), went);
				}
				for (went, apart) in [&mut went.box_apart, &mut went.length_apart, &mut went.texture_apart].into_iter().zip(apart) {
					*went += usize::from(apart);
				}
				went.fewer += usize::from(fewer);
				went.boxes += usize::from(!fewer && !apart[0] && then.3.is_some());
			}
			(drawn, oldest) = (Some(i), made.len().checked_sub(now.0.len()).and_then(|first| made.get(first)).map(|point| point.time));
			late.forget_before_all(late.time() - at(order.window) as f32);
		}
		(None, went)
	}

	/// A MaxLength, TextureLength or place that comes late for a Trail with a MaxLength or TextureLength: what MaxLength had cut by then stays
	/// gone, what TextureLength was set to since still counts, what is out keeps its place in the image, and the point that followed the
	/// ends is where they were.
	#[test]
	fn what_comes_late_leaves_what_a_trail_was_cut_to_and_laid_by() {
		let set = |at, comes, what, value| Told { at, comes, what, value };
		let order = |min_length, max_length, ends, rests: std::ops::Range<u32>, told| Order {
			lifetime: 0.7, min_length, max_length, ends, carried: false, window: 0, draws: 1, starts: None, told,
			along: (0..80u32).map(|i| f64::from(i - i.saturating_sub(rests.start).min(rests.end - rests.start)) / 8.0).collect(),
		};
		let (keys, sets, not) = (Moves::Keys, Moves::Sets, Moves::Not);
		let mut orders = vec![
			("MaxLength of the file", order(0.0, 1.0, [keys, keys], 0..0, vec![set(50, 53, "MaxLength", 4.0)])),
			("MaxLength before other ends", order(0.0, 0.0, [keys, keys], 0..0, vec![set(22, 22, "MaxLength", 1.0), set(48, 48, "Attachment1", 2.0), set(59, 63, "MaxLength", 0.0)])),
			("TextureLength twice", order(0.0, 0.0, [not, sets], 0..0, vec![set(29, 31, "TextureLength", 1.35), set(31, 31, "TextureLength", 1.1), set(28, 37, "TextureLength", 0.85)])),
			("TextureLength while off", order(0.0, 0.0, [keys, not], 0..0, vec![set(24, 24, "Attachment1", 2.0), set(26, 42, "Enabled", 0.0), set(45, 45, "TextureLength", 0.35), set(41, 60, "Enabled", 1.0)])),
			("TextureLength before a rest", order(0.4, 0.0, [not, sets], 42..50, vec![set(9, 17, "Lifetime", 0.3), set(13, 22, "TextureLength", 0.35), set(49, 52, "MinLength", 0.125)])),
			("a place", order(0.4, 1.0, [sets, keys], 0..0, vec![set(1, 1, "Lifetime", 0.6), set(33, 39, "End0", 0.3), set(43, 50, "End0", 0.3)])),
		];
		// something from long before the first point that MaxLength left, by which nothing is another, and a Lifetime by which nothing goes
		for (what, value) in [("Enabled", 1.0), ("End0", 0.0), ("Beside", 1.0), ("Lifetime", 1.8)] {
			let told = vec![set(5, 5, "Lifetime", 1.9), set(20, 40, what, value)];
			orders.push((what, Order { lifetime: 2.0, ..order(0.0, 1.5, [sets, sets], 0..0, told.clone()) }));
			orders.push((what, Order { lifetime: 2.0, ..order(0.3, 1.5, [sets, sets], 0..0, told) }));
		}
		// a TextureLength in time, and then a switch or a place for the frame before it, while expired points from before and after it are kept
		for comes in 34..=44 {
			for (what, value) in [("Enabled", 1.0), ("Enabled", 0.0), ("End0", 0.0), ("End0", 0.3)] {
				orders.push((what, Order { lifetime: 0.1, ..order(0.0, 0.0, [sets, sets], 0..0, vec![set(30, 30, "TextureLength", 2.0), set(29, comes, what, value)]) }));
			}
		}
		// a place for the frame of a TextureLength, twice, so that the point before the oldest is laid again by the length until then
		orders.push(("a place twice", Order { lifetime: 0.1, ..order(0.0, 0.0, [sets, sets], 0..0, vec![set(31, 31, "TextureLength", 0.35), set(31, 35, "End1", -0.2), set(31, 39, "End1", -0.2)]) }));
		// a TextureLength for a Trail that is off, once the point its last one was laid from is let go of
		for comes in 70..80 {
			let told = vec![set(1, 1, "Lifetime", 0.6), set(44, 46, "Enabled", 0.0), set(59, comes, "TextureLength", 0.35)];
			orders.push(("TextureLength of the last point", Order { window: 20, ..order(0.4, 0.0, [keys, keys], 0..0, told) }));
		}
		// a TextureLength once the last point of a Trail that is off is its only one, and then something that has it laid again
		orders.push(("TextureLength of the only point", Order { lifetime: 0.1, ..order(0.1, 0.0, [not, keys], 0..0, vec![set(1, 1, "Lifetime", 0.6), set(3, 3, "Enabled", 0.0), set(18, 18, "TextureLength", 1.6), set(13, 19, "TextureMode", 2.0)]) }));
		// a TextureLength for the last frame of a rest and then a place for the next one, once the point before the one it rested at has expired
		for comes in [70, 71] {
			let told = vec![set(1, 1, "Lifetime", 0.6), set(50, 67, "TextureLength", 0.6), set(51, comes, "End1", 0.425)];
			orders.push(("TextureLength of a rest", Order { lifetime: 0.1, window: 6, ..order(0.1, 0.0, [not, sets], 33..50, told) }));
		}
		// a Static that comes late for its own frame, after points went that its first places go by
		orders.push(("TextureMode", Order { lifetime: 0.3, ..order(0.0, 0.0, [keys, keys], 0..0, vec![set(20, 20, "TextureMode", 0.0), set(40, 44, "TextureMode", 2.0)]) }));
		// a tween in time that switches it off, once the points that were laid by another TextureLength are gone
		orders.push(("a tween in time", Order { lifetime: 0.1, ..order(0.0, 0.0, [keys, keys], 0..0, vec![set(5, 5, "TextureLength", 2.0), set(20, 20, "TextureLength", 0.35), set(30, 30, "Tween", 0.0)]) }));
		// a point that followed the ends through a rest and comes as the tenth, past its time already, after a first change that comes late
		orders.push(("the tenth after a rest", Order { lifetime: 0.1, ..order(0.1, 0.0, [not, sets], 28..40, vec![set(15, 16, "MinLength", 0.11)]) }));
		// a Lifetime that comes late for the rest that such a point followed the ends through: it is none of the ten it lets go of then
		orders.push(("the eleventh after a rest", Order { lifetime: 2.0, ..order(0.1, 0.0, [not, sets], 10..34, vec![set(20, 36, "Lifetime", 0.1)]) }));
		// a switch for the frame of another, which was off, after one to the file's
		orders.push(("switched on where it was off", Order { window: 20, draws: 3, ..order(0.0, 0.0, [sets, keys], 0..0, vec![set(1, 1, "Lifetime", 0.6), set(15, 39, "Initial", 1.0), set(43, 48, "Enabled", 0.0), set(43, 75, "Enabled", 1.0)]) }));
		// a forced switch, drawn in the frame it comes in, and a plain one later than its frame
		orders.push(("forced off", order(0.0, 0.0, [not, keys], 0..0, vec![set(1, 1, "Lifetime", 0.6), set(8, 12, "Enabled", 1.0), set(3, 12, "Force", 0.0)])));
		// the first motion of its ends, or of its part, with the keys of the ten frames before
		for (ends, carried) in [([keys, keys], false), ([keys, not], false), ([not, not], true)] {
			orders.push(("the first motion", Order { lifetime: 2.0, carried, starts: Some((20, 30)), ..order(0.0, 0.0, ends, 0..0, vec![]) }));
		}
		// the attachment it has already, once more, and later its first Lifetime, by which the scene is resolved anew from what is left of it
		orders.push(("the same attachment", Order { lifetime: 0.1, ..order(0.0, 0.0, [sets, sets], 0..0, vec![set(39, 39, "Attachment1", 2.0), set(47, 47, "Attachment1", 2.0), set(68, 68, "Lifetime", 0.5)]) }));
		// a switch that isn't a plain on or off, for a Trail that is off, and that is on again some frames before
		for (what, from) in [("Initial", 33), ("Force", 20), ("Tween", 33)] {
			for window in [0, 6, 1000] {
				let told = vec![set(5, 5, "Lifetime", 1.9), set(30, 30, "Enabled", 0.0), set(from, 41, what, 1.0)];
				orders.push((what, Order { lifetime: 2.0, window, ..order(0.0, 0.0, [keys, keys], 0..0, told) }));
			}
		}
		let wrong: Vec<_> = orders.iter().filter_map(|(what, order)| Some(format!("{what}: {}", apart_from_in_time(order).0?))).collect();
		assert!(wrong.is_empty(), "{} wrong:\n{}", wrong.len(), wrong.join("\n\n"));
	}

	/// A Trail at rest whose last point is the tenth to expire: Roblox lets go of that one with the others, so none is among the expired once
	/// it goes on, also where the frame less a Lifetime rounds to when the point was made.
	#[test]
	fn a_trail_at_rest_lets_go_of_its_last_point_as_the_tenth() {
		// (the first point, and one in each of the frames 33 to 41)
		let along: Vec<_> = (0..=50u32).map(|i| f64::from(i.clamp(32, 41) + u32::from(i == 50)) / 8.0).collect();
		let order = Order { lifetime: 0.1, min_length: 0.0, max_length: 0.0, ends: [Moves::Not; 2], carried: true, along, window: 0, draws: 1, starts: None, told: Vec::new() };
		let mut live = Live::new().with_mode(super::Mode::Kept);
		let expired: Vec<_> = (0..=50).map(|i| order.whole(&mut live, i).3).collect();
		assert!(expired[46].is_some(), "nine of them are kept");
		assert_eq!(expired[50], None);
	}

	/// What comes late, by chance and in any order, for a Trail whose ends are in motion, set, or one of each, and that is given another
	/// attachment now and then: it is the same as where all of it came in time, with the expired points that Roblox still keeps. So is one whose ends
	/// begin to move late.
	#[test]
	fn any_order_of_what_comes_late_leaves_a_trail_as_in_time() {
		let runs = 0..240u32;
		let (mut all, mut ended, mut wrong) = (Went::default(), 0, Vec::new());
		for run in runs.clone() {
			let mut seed = run.wrapping_mul(2_654_435_761) + 1;
			let mut chance = |most: u32| {
				seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
				(seed >> 16) % most
			};
			let kinds = [Moves::Keys, Moves::Sets, Moves::Not];
			let mut order = Order {
				lifetime: [0.7, 0.7, 0.3, 0.1][chance(4) as usize],
				min_length: [0.0, 0.0, 0.1, 0.4][chance(4) as usize],
				max_length: [0.0, 0.0, 0.0, 1.5][chance(4) as usize],
				ends: [kinds[chance(3) as usize], kinds[chance(3) as usize]],
				carried: chance(3) == 0,
				along: vec![0.0],
				window: [0, 0, 6, 20][chance(4) as usize],
				draws: [1, 1, 1, 3][chance(4) as usize],
				starts: None,
				told: Vec::new(),
			};
			order.carried |= order.ends == [Moves::Not; 2];
			if chance(8) == 0 {
				let from = 2 + chance(50);
				order.starts = Some((from, from + chance(20)));
				order.ends = order.ends.map(|moves| if moves == Moves::Sets { Moves::Keys } else { moves });
			}
			let rests = chance(3) == 0;
			for _ in 1..80 {
				let step = if rests && chance(3) > 0 { 0.0 } else { f64::from(1 + chance(4)) / 16.0 };
				order.along.push(order.along.last().unwrap() + step);
			}
			let longest = [9, 9, 9, 40][chance(4) as usize];
			// (nothing else changes one that begins to move late)
			let changed = order.starts.is_none();
			// (nothing changes some of them until something comes late: a Lifetime, or anything once the scene let go of its past)
			let mut first = 3 + chance(30);
			match chance(3) {
				_ if !changed => {}
				0 => {
					first = 2;
					order.told.push(Told { at: 1, comes: 1, what: "Lifetime", value: 0.6 });
				}
				1 => order.told.push(Told { at: first, comes: first + 1 + chance(8), what: "Lifetime", value: f64::from(8 + chance(30)) / 64.0 }),
				_ => first = first.max(order.window + 4),
			}
			for _ in 0..if changed { 2 + chance(6) } else { 0 } {
				let what = ["Lifetime", "Lifetime", "Lifetime", "End0", "End0", "End1", "End1", "Clear", "Clear", "Enabled", "Enabled", "TextureLength", "TextureMode", "MaxLength", "MinLength", "Attachment1", "Beside", "Elsewhere", "Initial"][chance(19) as usize];
				// (now and then for a frame that something was told for already)
				let same = order.told.iter().map(|told| told.at).find(|at| *at >= first).filter(|_| chance(6) == 0);
				let at = same.unwrap_or(first + chance(60 - first));
				let value = match what {
					"Lifetime" => f64::from(4 + chance(34)) / 64.0,
					"Enabled" | "Beside" => f64::from(chance(2)),
					"TextureMode" => f64::from(chance(3)),
					"Clear" => 1.0,
					"TextureLength" => f64::from(1 + chance(6)) / 4.0 + 0.1,
					"MaxLength" => f64::from(chance(5)),
					"MinLength" => f64::from(chance(4)) / 8.0,
					"Attachment1" => f64::from(1 + chance(2)),
					_ => f64::from(1 + chance(9)) / 8.0 - 0.7,
				};
				order.told.push(Told { at, comes: at + if chance(3) == 0 || what == "Attachment1" { 0 } else { 1 + chance(longest) }, what, value });
			}
			// (after one of these a scene lets go of no more, so it comes near the end)
			if changed && chance(4) == 0 {
				let comes = order.told.iter().map(|told| told.comes).max().unwrap_or(first).min(70) + chance(9);
				let at = comes.saturating_sub(if chance(3) == 0 { 0 } else { 1 + chance(longest) }).max(first);
				order.told.push(Told { at, comes, what: ["Force", "Tween"][chance(2) as usize], value: f64::from(chance(2)) });
			}
			// (of two for one frame the one that comes last counts)
			order.told.sort_by_key(|told| told.comes);
			let (how, went) = apart_from_in_time(&order);
			for (all, went) in [(&mut all.frames, went.frames), (&mut all.boxes, went.boxes), (&mut all.fewer, went.fewer), (&mut all.more, went.more), (&mut all.box_apart, went.box_apart), (&mut all.length_apart, went.length_apart), (&mut all.texture_apart, went.texture_apart), (&mut all.began, went.began), (&mut all.started, went.started), (&mut ended, usize::from(went.ended))] {
				*all += went;
			}
			if how.is_some() {
				// (without what it doesn't need to go wrong, which can be for another reason then)
				let told = format!("{:?}", order.told);
				let mut index = 0;
				while index < order.told.len() {
					let mut fewer = order.clone();
					fewer.told.remove(index);
					if apart_from_in_time(&fewer).0.is_some() { order = fewer } else { index += 1 }
				}
				let how = apart_from_in_time(&order).0.unwrap();
				wrong.push((order.told.len(), format!("run {run}, Lifetime {}, {:?}, MinLength {}, MaxLength {}, carried {}, rests {rests}, window {}, one frame in {}, starts {:?}, told {:?}\nof {told}\n{how}", order.lifetime, order.ends, order.min_length, order.max_length, order.carried, order.window, order.draws, order.starts, order.told)));
			}
		}
		wrong.sort_by_key(|wrong| wrong.0);
		assert!(wrong.is_empty(), "{} of the orders {runs:?} wrong, {all:?}:\n{}", wrong.len(), wrong[0].1);
		assert!(all.frames > runs.len() * 50 && all.boxes > runs.len() * 10 && ended <= runs.len() / 50, "{ended} ended early, {all:?}");
		assert!(all.began + all.fewer + all.box_apart <= all.frames / 14 && all.more <= all.frames / 1000 && all.length_apart <= all.frames / 50 && all.texture_apart <= all.frames / 50 && all.started > runs.len(), "{all:?}");
	}

	/// The first Lifetimes of a long Trail that come late, many at once and each longer than the last, so that none cuts a point, go through
	/// the most points there can be after a change, not through all that were out.
	#[test]
	fn the_first_lifetimes_that_come_late_go_through_the_most_points_there_can_be() {
		use crate::scene::trails::MOST_POINTS;
		let frames = 12_000u32;
		let file = ribbon(20.0, 0.0, 0);
		let mut live = Live::new().with_mode(super::Mode::Kept);
		let time = |i: u32| f64::from(i) / 1200.0;
		let mut take = ribbon_take(0, 0.0, &[]);
		let end = |target: &serde_json::Value, y: f64| serde_json::json!({"target": target, "keys": (0..frames).map(|i| serde_json::json!({"at": time(i), "cframe": [f64::from(i) * 0.01, y, 0]})).collect::<Vec<_>>()});
		take["motion"] = serde_json::json!([end(&take["motion"][0]["target"], 1.0), end(&take["motion"][1]["target"], -1.0)]);
		take["frames"] = (0..frames).map(time).collect::<Vec<_>>().into();
		push_ribbon(&mut live, &file, &take);
		assert_eq!(live.frame().unwrap().trails[0].points.len(), frames as usize);
		live.forget_before_all(live.time());
		let changes = 20u32;
		let actions: Vec<_> = (0..changes).map(|change| serde_json::json!({"at": time(frames - 100 + change), "target": "World.Holder.Ribbon", "set": {"Lifetime": 17.0 + 0.1 * f64::from(change)}})).collect();
		let mut take = ribbon_take(1, 0.0, &[]);
		(take["frames"], take["motion"], take["actions"]) = (serde_json::json!([time(frames)]), serde_json::json!([]), actions.into());
		let visited = |live: &Live| live.kept.as_ref().unwrap().0.resolved().trail_points_visited.load(std::sync::atomic::Ordering::Relaxed);
		let before = visited(&live);
		push_ribbon(&mut live, &file, &take);
		let left = live.frame().unwrap().trails[0].points.len();
		assert!(live.kept.as_ref().unwrap().0.resolved().forgot() && left <= MOST_POINTS + 1, "{left} points left");
		let (visited, gone) = (visited(&live) - before, frames as usize - MOST_POINTS);
		assert!(visited > changes as usize * (MOST_POINTS - 200) && visited <= gone + (changes as usize + 3) * (MOST_POINTS + 10), "{visited} points and changes for {changes} that came late");
	}

	/// A resting Trail whose Lifetime changes in each frame, and comes a frame late each time, goes through a few of the changes a frame,
	/// however many there were.
	#[test]
	fn a_lifetime_that_comes_late_each_frame_goes_through_few_of_those_before() {
		// 19 and 20 s by turns, and shorter each time, where each change cuts the point again and stands for all before it
		// (what a frame is told at first, and what in the next one). The last cuts the point in each frame until that is taken back: then all the
		// changes before count again
		type Lifetime = fn(u32) -> f64;
		let kinds: [[Lifetime; 2]; 3] = [
			[|frame| 20.0 - f64::from(frame % 2), |frame| 19.999 - f64::from(frame % 2)],
			[|frame| 20.0 - 0.02 * f64::from(frame), |frame| 19.999 - 0.02 * f64::from(frame)],
			[|_| 0.125, |frame| 20.0 - f64::from(frame % 2)],
		];
		for (kind, [first, then]) in kinds.into_iter().enumerate() {
			let file = ribbon(20.0, 0.0, 2);
			let mut live = Live::new().with_mode(super::Mode::Kept);
			let mut visited = Vec::new();
			for i in 0..900 {
				// (the frame before had another one until then)
				let sets = if i > 1 { vec![(i - 1, "Lifetime", then(i - 1)), (i, "Lifetime", first(i))] } else { Vec::new() };
				push_ribbon(&mut live, &file, &ribbon_take(i, 0.0, &sets));
				live.frame().unwrap();
				visited.push(live.kept.as_ref().unwrap().0.resolved().trail_points_visited.load(std::sync::atomic::Ordering::Relaxed));
				if i == 20 {
					live.forget_before_all(0.1);
					assert!(live.kept.as_ref().unwrap().0.resolved().forgot());
				}
			}
			let most = |frames: std::ops::Range<usize>| visited[frames].windows(2).map(|pair| pair[1] - pair[0]).max().unwrap();
			// (the last has to find the change its point goes by again: in a few more steps the more changes there are, not in one for each)
			let few = if kind == 2 { 40 } else { 12 };
			assert!(most(30..100) > 0 && most(30..100) <= few && most(800..900) <= few, "kind {kind}: {} points and changes a frame at first, {} later", most(30..100), most(800..900));
		}
	}

	/// The same where each take sets the Lifetime of the frame before alone, so no frame finds another one than the last had: a Trail keeps
	/// the changes of the longest time a point lives, 20 seconds, and no more however long it goes on.
	#[test]
	fn a_lifetime_that_only_comes_late_leaves_no_more_changes_than_a_point_can_live_through() {
		for (what, off) in [("Lifetime", false), ("TextureLength", false), ("TextureLength", true)] {
			let file = ribbon(2.0, 0.0, 2);
			let mut live = Live::new().with_mode(super::Mode::Kept);
			let (mut kept, mut visited) = (Vec::new(), Vec::new());
			for i in 0..1500 {
				let mut sets = if i > 1 { vec![(i - 1, what, f64::from(2 + i % 2))] } else { Vec::new() };
				sets.extend((off && i == 1).then_some((1, "Enabled", 0.0)));
				push_ribbon(&mut live, &file, &ribbon_take(i, 0.0, &sets));
				live.frame().unwrap();
				let resolved = live.kept.as_ref().unwrap().0.resolved();
				kept.push(resolved.trail_changes_kept.load(std::sync::atomic::Ordering::Relaxed));
				visited.push(resolved.trail_points_visited.load(std::sync::atomic::Ordering::Relaxed));
				if i == 20 {
					live.forget_before_all(0.1);
					assert!(live.kept.as_ref().unwrap().0.resolved().forgot());
				}
			}
			let most = |frames: std::ops::Range<usize>| visited[frames].windows(2).map(|pair| pair[1] - pair[0]).max().unwrap();
			assert!(most(30..100) > 0 && most(30..100) <= 12 && most(1400..1500) <= 12, "{what}, off {off}: {} points and changes a frame at first, {} later", most(30..100), most(1400..1500));
			assert!(kept[600] > 500 && kept[1250..].iter().all(|&changes| changes <= 1201), "{what}, off {off}: {} changes kept after 10 seconds, {} after 25", kept[600], kept[1499]);
		}
	}

	/// A value that an old name doesn't have is left out of a live scene, which goes on.
	#[test]
	fn a_live_scene_goes_on_after_a_font_that_is_none() {
		let bytes = model(vec![InstanceBuilder::new("TextLabel").with_name("Text").with_property("TextSize", 14.0f32)]);
		for mode in [super::Mode::Kept, super::Mode::Anew, super::Mode::Check] {
			let mut live = Live::new().without_screen().with_mode(mode);
			for (i, set) in ["{}", r#"{"Font":999}"#, r#"{"Font":46}"#, r#"{"TextSize":30}"#].iter().enumerate() {
				let playback = format!(r#"{{"frames":[{i}],"actions":[{{"at":{i},"target":"Text","set":{set}}}]}}"#);
				let parents = [String::new()];
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: playback.as_bytes(), ..Default::default() }).unwrap();
				let warned = live.frame().unwrap().warnings.iter().filter(|warning| warning.contains("Text.Font: 999 is not one of its values")).count();
				assert_eq!(warned, usize::from(i > 0), "frame {i}");
			}
			assert_eq!(live.differed(), 0);
		}
	}

	/// A live scene that forgets keeps what a recording resolved anew needs: the last value an old name took, not one it didn't, and
	/// the insets a true of IgnoreGuiInset met, without the ones before.
	#[test]
	fn a_live_scene_that_forgets_keeps_what_an_old_name_took() {
		use rbx_dom_weak::types::Enum;
		// (TopbarSafeInsets, which a true leaves as they are)
		let bytes = model(vec![
			InstanceBuilder::new("ScreenGui").with_name("Gui").with_property("ScreenInsets", Enum::from_u32(3)),
			InstanceBuilder::new("TextLabel").with_name("Text"),
			InstanceBuilder::new("UICorner").with_name("Corner"),
		]);
		let builder_sans = serde_json::json!({"family": "rbxasset://fonts/families/BuilderSans.json", "weight": 400, "style": 0});
		// (the target, its property, the sets of an old name, those held, the value at the end)
		type Case<'a> = (&'a str, &'a str, &'a [&'a str], &'a [usize], serde_json::Value);
		let cases: [Case; 6] = [
			("Text", "FontFace", &[r#"{"Font":3}"#, r#"{"Font":46}"#, r#"{"Font":999}"#, r#"{"Font":{"add":1}}"#], &[1], builder_sans.clone()),
			("Text", "FontFace", &[r#"{"Font":999}"#, r#"{"Font":3}"#, r#"{"Font":46}"#], &[2], builder_sans),
			("Corner", "TopLeftRadius", &[r#"{"CornerRadius":[0,3]}"#, r#"{"CornerRadius":5}"#], &[0], serde_json::json!([0.0, 3])),
			("Gui", "ScreenInsets", &[r#"{"IgnoreGuiInset":false}"#, r#"{"IgnoreGuiInset":true}"#], &[0, 1], 1.into()),
			("Gui", "ScreenInsets", &[r#"{"IgnoreGuiInset":true}"#, r#"{"IgnoreGuiInset":false}"#, r#"{"IgnoreGuiInset":true}"#, r#"{"IgnoreGuiInset":true}"#], &[1, 3], 1.into()),
			("Gui", "ScreenInsets", &[r#"{"IgnoreGuiInset":true}"#, r#"{"IgnoreGuiInset":false}"#], &[1], 2.into()),
		];
		for (target, property, sets, held, expected) in cases {
			let mut live = Live::new().without_screen().with_mode(super::Mode::Kept);
			let parents = [const { String::new() }; 3];
			for i in 0..=sets.len() + 1 {
				let set = i.checked_sub(1).and_then(|set| sets.get(set)).map(|set| format!(r#"{{"at":{i},"target":"{target}","set":{set}}}"#)).unwrap_or_default();
				let playback = format!(r#"{{"frames":[{i}],"actions":[{set}]}}"#);
				live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: playback.as_bytes(), ..Default::default() }).unwrap();
				live.frame().unwrap();
			}
			let end = sets.len() as f32 + 1.0;
			live.forget_before_all(end);
			let (document, playback) = live.recording();
			assert_eq!(playback.actions.iter().map(|action| action.at as usize - 1).collect::<Vec<_>>(), held, "{sets:?}");
			let mut document = document.copy();
			playback.resolve_at(&document, end).unwrap().apply_state(&mut document).unwrap();
			let instance = document.dom.descendants().find(|instance| instance.name == target).unwrap();
			assert_eq!(crate::scene::playback::authored(instance, property), Some(expected), "{sets:?}");
		}
	}

	/// A set of an old name by class reaches an instance that joins later, a value that is none of its with its warning.
	#[test]
	fn an_old_name_set_by_class_reaches_an_instance_that_joins() {
		let label = |name: &str| InstanceBuilder::new("TextLabel").with_name(name);
		let (first, second) = (model(vec![InstanceBuilder::new("Folder").with_name("Rack").with_child(label("First"))]), model(vec![label("Second")]));
		for mode in [super::Mode::Kept, super::Mode::Anew, super::Mode::Check] {
			let mut live = Live::new().without_screen().with_mode(mode);
			let set = |at: usize, font: u32| format!(r#"{{"at":{at},"target":"Rack","class":"TextLabel","set":{{"Font":{font}}}}}"#);
			type Pushed<'a> = (Option<&'a [u8]>, &'a [String], String);
			let frames: [Pushed; 4] = [(Some(&first), &[String::new()], String::new()), (None, &[], set(1, 46)), (None, &[], set(2, 999)), (Some(&second), &["Rack".to_string()], String::new())];
			for (i, (scene, parents, action)) in frames.into_iter().enumerate() {
				let playback = format!(r#"{{"frames":[{i}],"actions":[{action}]}}"#);
				live.push(LiveFrame { scene, parents, playback: playback.as_bytes(), ..Default::default() }).unwrap();
				let warned = live.frame().unwrap().warnings.iter().filter(|warning| warning.contains(".Font: 999 is not one of its values")).count();
				assert_eq!(warned, [0, 0, 1, 2][i], "frame {i}");
			}
			assert_eq!(live.differed(), 0);
			let (document, playback) = live.recording();
			let mut document = document.copy();
			playback.resolve_at(&document, 3.0).unwrap().apply_state(&mut document).unwrap();
			let fonts: Vec<_> = document.dom.descendants().filter(|instance| instance.class == "TextLabel").map(|instance| crate::scene::playback::authored(instance, "FontFace").unwrap()["family"].clone()).collect();
			assert_eq!(fonts, ["rbxasset://fonts/families/BuilderSans.json"; 2]);
		}
	}

	/// The warning of a bad value stays one while frames bring only a new time, and in a scene that forgets it goes with the last
	/// action that gives it.
	#[test]
	fn a_live_scenes_playback_warnings_stay_those_of_its_recording() {
		let bytes = model(vec![InstanceBuilder::new("TextLabel").with_name("Text").with_property("TextSize", 14.0f32), InstanceBuilder::new("UICorner").with_name("Corner")]);
		let push = |live: &mut Live, i: usize, actions: &str| {
			let parents = [String::new(), String::new()];
			let playback = format!(r#"{{"frames":[{}],"actions":[{actions}]}}"#, i as f32 * 0.02);
			live.push(LiveFrame { scene: (i == 0).then_some(bytes.as_slice()), parents: if i == 0 { &parents } else { &[] }, playback: playback.as_bytes(), ..Default::default() }).unwrap();
			live.frame().unwrap().warnings.clone()
		};
		let warned = |warnings: &[String]| warnings.iter().filter(|warning| warning.starts_with("playback: ")).count();
		for mode in [super::Mode::Kept, super::Mode::Anew, super::Mode::Check] {
			let mut live = Live::new().without_screen().with_mode(mode);
			assert_eq!(warned(&push(&mut live, 0, "")), 0);
			assert_eq!(warned(&push(&mut live, 1, r#"{"at":0.02,"target":"Text","set":{"Font":999}}"#)), 1);
			for i in 2..6 {
				assert_eq!(warned(&push(&mut live, i, "")), 1, "frame {i}");
			}
			assert_eq!(warned(&push(&mut live, 6, r#"{"at":0.12,"target":"Corner","set":{"CornerRadius":5}}"#)), 2);
			assert_eq!(warned(&push(&mut live, 7, "")), 2);
			assert_eq!(live.differed(), 0);
		}
		// a different one each frame, every fourth in an action that also holds something else
		let mut live = Live::new().without_screen().with_mode(super::Mode::Kept);
		push(&mut live, 0, "");
		let mut most = 0;
		for i in 1..60 {
			let other = if i % 4 == 0 { format!(r#","TextSize":{i}"#) } else { String::new() };
			let warnings = push(&mut live, i, &format!(r#"{{"at":{},"target":"Text","set":{{"Font":{}{other}}}}}"#, i as f32 * 0.02, 900 + i));
			let (document, playback) = live.recording();
			let mut anew = Scene::default();
			playback.resolve_at(document, i as f32 * 0.02).unwrap().apply_history(document, &mut anew);
			let kept: Vec<_> = warnings.into_iter().filter(|warning| warning.starts_with("playback: ")).collect();
			assert_eq!(kept, anew.warnings, "frame {i}");
			most = most.max(kept.len());
			live.forget_before_all(i as f32 * 0.02 - 0.1);
		}
		assert!((2..12).contains(&most), "{most} warnings");
	}

	/// How a Position gets to the CFrame is not a form a live frame can write either.
	#[test]
	fn a_live_frame_cannot_write_a_place_into_another_property() {
		let bytes = model(vec![InstanceBuilder::new("Part").with_name("Arm")]);
		for (property, value) in [("Size", "[1,2,3]"), ("CFrame", "[3,1,0]"), ("Transparency", "0.5")] {
			for mode in [super::Mode::Kept, super::Mode::Anew] {
				let mut live = Live::new().without_screen().with_mode(mode);
				live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], playback: br#"{"frames":[0]}"#, ..Default::default() }).unwrap();
				live.frame().unwrap();
				let written = format!(r#"{{"position":{value}}}"#);
				let playback = format!(r#"{{"frames":[0.02],"actions":[{{"at":0.02,"target":"Arm","set":{{"{property}":{written}}}}}]}}"#);
				let error = live.push(LiveFrame { playback: playback.as_bytes(), ..Default::default() }).and_then(|_| live.frame().map(|_| ())).unwrap_err();
				assert!(format!("{error:#}").ends_with(&format!("cannot set {written}")), "{property}: {error:#}");
			}
		}
	}

	/// As scene::playback's an_emitter_brought_into_view_emits_with_what_it_has_then, one frame at a time.
	#[test]
	fn a_live_emitter_brought_into_view_emits_with_what_it_has_then() {
		let range = |value: f32| rbx_dom_weak::types::NumberRange::new(value, value);
		let at = |x: f32| CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity());
		let jet = || {
			InstanceBuilder::new("ParticleEmitter")
				.with_name("Jet")
				.with_property("Enabled", false)
				.with_property("Rate", 20.0f32)
				.with_property("Lifetime", range(4.0))
				.with_property("Speed", range(5.0))
				.with_property("Rotation", range(10.0))
				.with_property("RotSpeed", range(5.0))
		};
		let part = |name: &str, x: f32| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", at(x));
		let names = ["Still", "Moved", "Board", "Stream"];
		let bytes = model(vec![
			part("Still", 0.0).with_child(jet()),
			part("Moved", 10_000.0).with_child(jet()),
			part("Board", 0.0).with_child(InstanceBuilder::new("Attachment").with_name("At").with_property("CFrame", at(10_000.0)).with_child(jet())),
			part("Stream", 10_000.0).with_child(jet()),
		]);
		let mut actions = Vec::new();
		for (mover, target, starts) in [("", "Still.Jet", r#""emit":1"#), ("Moved", "Moved.Jet", r#""emit":1"#), ("Board.At", "Board.At.Jet", r#""emit":1"#), ("Stream", "Stream.Jet", r#""enabled":true"#)] {
			if !mover.is_empty() {
				actions.push(format!(r#"{{"at":0.5,"target":"{mover}","set":{{"CFrame":[0,0,0,1,0,0,0,1,0,0,0,1]}}}}"#));
			}
			actions.push(format!(r#"{{"at":0.5,"target":"{target}","set":{{"Lifetime":[2,2],"Speed":[1,1],"Rotation":[70,70],"RotSpeed":[50,50]}}}}"#));
			actions.push(format!(r#"{{"at":0.5,"target":"{target}",{starts}}}"#));
		}
		let actions = actions.join(",");
		let roots = names.map(|_| String::new());
		let mut wrong = Vec::new();
		for fast in [true, false] {
			let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_history_fast(fast);
			for step in 0..=20 {
				let playback = format!(r#"{{"frames":[{}],"actions":[{}]}}"#, step as f32 * 0.0625, if step == 8 { actions.as_str() } else { "" });
				let first = step == 0;
				live.push(LiveFrame {
					scene: first.then_some(&bytes[..]),
					parents: if first { &roots } else { &[] },
					playback: playback.as_bytes(),
					camera: if first { br#"[{"at":0,"cframe":[0,0,30,1,0,0,0,1,0,0,0,1],"fov":70}]"# } else { b"" },
					..Default::default()
				})
				.unwrap();
				let scene = live.frame().unwrap();
				for name in names {
					let emitter = scene.particles.iter().find(|emitter| emitter.path.starts_with(name)).unwrap();
					let particles = crate::render::particles::simulate(emitter);
					assert!(step < 10 || !particles.is_empty(), "{name}, fast={fast}, step {step}: no particles");
					for particle in particles {
						let turned = 70.0 + 50.0 * (2.0 - particle.age);
						if (particle.velocity.length() - 1.0).abs() > 1e-3 || (particle.rotation - turned).abs() > 0.1 {
							wrong.push(format!("{name}, fast={fast}, step {step}: moves at {}, not 1; turned {}, not {turned}", particle.velocity.length(), particle.rotation));
						}
					}
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	#[test]
	fn an_unapplied_correction_excludes_its_whole_frame_from_the_beam_checkpoint() {
		let bytes = captioned_arm();
		let first = br#"{"frames":[0.25,0.375,0.5],"actions":[
			{"at":0.25,"target":"World.Ray","textureOffset":0.125},
			{"at":0.25,"target":"World.Ray","textureOffset":0.875},
			{"at":0.25,"target":"World.Ray","textureOffset":0.5},
			{"at":0.25,"target":"World.Ray","textureOffset":0.25},
			{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":2}},
			{"at":0.375,"target":"Arm.Board.Caption","set":{"Text":"old"}},
			{"at":0.375,"target":"Arm.Dust","emit":3},
			{"at":0.5,"target":"World.Ray","set":{"TextureSpeed":0}}
		]}"#;
		let revision = br#"{"frames":[0.625],"actions":[
			{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":1}},
			{"at":0.375,"target":"Arm.Board.Caption","set":{"Text":"revised"}},
			{"at":0.375,"target":"Arm.Dust","clear":true},
			{"at":0.375,"target":"Arm.Dust","emit":1}
		]}"#;
		for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
			for eager in [true, false] {
				let mut live = ray_stream(Live::new().without_screen().with_mode(super::Mode::Kept).with_single_doc(single).with_history_fast(fast));
				live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], playback: first, ..Default::default() }).unwrap();
				let earlier = live.scene().unwrap();
				assert_eq!(earlier.beams[0].texture_offset, 0.0);
				live.push(LiveFrame { playback: revision, ..Default::default() }).unwrap();
				// Four disposable offsets also meet the sliced sweep's admission threshold.
				let dropped = if eager {
					live.forget_before_all(0.5).actions
				} else {
					(0..super::FORGET_SWEEP).map(|_| live.forget_before(0.5).actions).sum()
				};
				assert_eq!(dropped, 4);
				let scene = live.frame().unwrap();
				assert_eq!(scene.beams[0].texture_offset, 0.875);
				check_caption(scene, "revised");
				let births = scene.particles[0].births.as_ref().unwrap();
				assert_eq!(births.len(), 1);
				assert_eq!((births[0].index, births[0].stream), (0, (1 << 40) + (1 << 20)));
				check_caption(&earlier, "old");
				assert_eq!(earlier.particles[0].births.as_ref().unwrap().len(), 3);
			}
		}
	}

	#[test]
	fn queued_beam_steps_cross_a_rolling_sweep_then_resume_from_the_checkpoint() {
		for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
			let mut live = ray_stream(Live::new().without_screen().with_mode(super::Mode::Kept).with_single_doc(single).with_history_fast(fast));
			let first = br#"{"frames":[0.25,0.375,0.5],"actions":[
				{"at":0.875,"target":"World.Ray","set":{"TextureSpeed":0}},
				{"at":0.25,"target":"World.Ray","set":{"TextureSpeed":2}},
				{"at":0.25,"target":"World.Ray","textureOffset":0.25},
				{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":3}},
				{"at":0.375,"target":"World.Ray","textureOffset":0.5},
				{"at":0.5,"target":"World.Ray","set":{"TextureSpeed":1}},
				{"at":0.5,"target":"World.Ray","textureOffset":0.125},
				{"at":0.75,"target":"World.Ray","set":{"TextureSpeed":2}},
				{"at":0.79,"target":"World.Ray","set":{"TextureSpeed":3}},
				{"at":0.9,"target":"World.Ray","textureOffset":0.25}
			]}"#;
			assert_eq!(ray_phase(&mut live, first), Some(0.875));
			let mut dropped = 0;
			for i in 1..=super::FORGET_SWEEP {
				let t = 0.5 + i as f32 / 1024.0;
				let playback = serde_json::to_vec(&serde_json::json!({"frames":[t]})).unwrap();
				live.push(LiveFrame { playback: &playback, ..Default::default() }).unwrap();
				dropped += live.forget_before(t - 0.03125).actions;
				assert!(!live.is_still_since_draw());
				assert_eq!(live.frame().unwrap().beams[0].texture_offset, (0.875 + (t - 0.5)) % 1.0);
			}
			assert_eq!(dropped, 5);
			assert_eq!(live.kept.as_ref().unwrap().0.beam_prefix_count(), 1);
			assert_eq!(ray_phase(&mut live, br#"{"frames":[0.75]}"#), Some(0.140625));
			assert_eq!(live.remade(), 1);
			live.push(LiveFrame { playback: br#"{"frames":[0.8125,0.875]}"#, ..Default::default() }).unwrap();
			live.forget_before_all(0.875);
			// Rebuild on the off-grid speed. The checkpoint must still include the old offset.
			assert_eq!(live.frame().unwrap().beams[0].texture_offset, 0.328125);
			assert_eq!(live.remade(), 2);
			assert_eq!(ray_phase(&mut live, br#"{"frames":[1]}"#), Some(0.75));
			assert_eq!(live.remade(), 3);
		}
	}

	#[test]
	fn delayed_bursts_and_clear_keep_recording_order_after_a_beam_cut() {
		let arm = InstanceBuilder::new("Part").with_name("Arm")
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_child(InstanceBuilder::new("ParticleEmitter").with_name("Dust")
				.with_property("Rate", 0.0f32)
				.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(2.0, 2.0)));
		let bytes = model(vec![arm]);
		let first = br#"{"frames":[0.25,0.375,0.5],"actions":[
			{"at":0.25,"target":"Arm","set":{"CFrame":[1,0,0,1,0,0,0,1,0,0,0,1]}},
			{"at":0.25,"target":"Arm.Dust","emit":1},
			{"at":0.25,"target":"World.Ray","set":{"TextureSpeed":2}},
			{"at":0.25,"target":"World.Ray","textureOffset":0.5},
			{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":1}},
			{"at":0.375,"target":"Arm","set":{"CFrame":[2,0,0,1,0,0,0,1,0,0,0,1]}}
		]}"#;
		let later = br#"{"actions":[
			{"at":0.6,"target":"Arm.Dust","emit":1},
			{"at":0.72,"target":"Arm.Dust","emit":3},
			{"at":0.7,"target":"Arm.Dust","clear":true},
			{"at":0.68,"target":"Arm.Dust","emit":1},
			{"at":0.925,"target":"Arm.Dust","emit":1},
			{"at":0.7,"target":"Arm","set":{"CFrame":[4,0,0,1,0,0,0,1,0,0,0,1]}}
		]}"#;
		let births = |scene: &Scene| scene.particles[0].births.as_ref().unwrap().iter().map(|b| (b.index, b.cframe.translation.x)).collect::<Vec<_>>();
		for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
			for cut_first in [true, false] {
				let mut live = ray_stream(Live::new().with_mode(super::Mode::Kept).with_single_doc(single).with_history_fast(fast));
				live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], playback: first, ..Default::default() }).unwrap();
				let before = live.scene().unwrap();
				assert_eq!(births(&before), [(0, 1.0)]);
				if !cut_first {
					live.push(LiveFrame { playback: later, ..Default::default() }).unwrap();
				}
				let swept = live.forget_before_all(0.5);
				assert_eq!((swept.states, swept.actions), (1, 2));
				assert_eq!(live.kept.as_ref().unwrap().0.beam_prefix_count(), 1);
				if cut_first {
					live.push(LiveFrame { playback: later, ..Default::default() }).unwrap();
				}
				assert_eq!(births(live.frame().unwrap()), [(0, 1.0)]);
				assert_eq!(ray_phase(&mut live, br#"{"frames":[0.625]}"#), Some(0.875));
				assert_eq!(births(live.frame().unwrap()), [(0, 1.0), (1, 2.0)]);
				live.push(LiveFrame { playback: br#"{"frames":[0.75]}"#, ..Default::default() }).unwrap();
				live.forget_before_all(0.75);
				// The three calls share a frame. Clear cancels the first, despite its later raw time.
				assert_eq!(births(live.frame().unwrap()), [(2, 4.0)]);
				assert_eq!(live.frame().unwrap().beams[0].texture_offset, 0.0);
				assert_eq!(ray_phase(&mut live, br#"{"frames":[0.875]}"#), Some(0.125));
				// The old poses can now go. The cleared bursts still number the next one.
				assert_eq!(live.forget_before_all(0.875).actions, 1);
				assert_eq!(ray_phase(&mut live, br#"{"frames":[1]}"#), Some(0.25));
				assert_eq!(births(live.frame().unwrap()), [(2, 4.0), (3, 4.0)]);
				assert_eq!(births(&before), [(0, 1.0)]);
			}
		}
	}

	#[test]
	fn a_swept_exit_still_clears_the_raw_calls_when_the_emitter_returns() {
		let bytes = captioned_arm();
		let first = br#"{"frames":[0,0.015625,0.03125,0.046875],"actions":[
			{"at":0,"target":"Arm.Dust","emit":2},
			{"at":0.015625,"target":"Arm.Dust","parent":""},
			{"at":0.03125,"target":"Arm.Dust","parent":"Arm"}
		]}"#;
		for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
			let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_single_doc(single).with_history_fast(fast);
			live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], playback: first, ..Default::default() }).unwrap();
			let before = live.scene().unwrap();
			assert!(before.particles[0].births.as_ref().unwrap().is_empty());
			assert!(live.forget_before_all(0.046875).actions > 0);
			let queued = br#"{"actions":[{"at":0.0625,"target":"Arm.Dust","emit":1}]}"#;
			live.push(LiveFrame { playback: queued, ..Default::default() }).unwrap();
			assert!(live.frame().unwrap().particles[0].births.as_ref().unwrap().is_empty());
			live.push(LiveFrame { playback: br#"{"frames":[0.0625]}"#, ..Default::default() }).unwrap();
			let frame = live.frame().unwrap();
			assert_eq!(frame.particles[0].seed, before.particles[0].seed);
			let births = frame.particles[0].births.as_ref().unwrap();
			assert_eq!(births.len(), 1);
			assert_eq!((births[0].index, births[0].stream), (2, (1 << 40) + (1 << 20)));
			assert!(before.particles[0].births.as_ref().unwrap().is_empty());
		}
	}

	#[test]
	fn a_new_path_after_a_sweep_counts_the_switches_before_the_last_clear() {
		let part = |name: &str, x| InstanceBuilder::new("Part").with_name(name)
			.with_property("CFrame", CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity()));
		let jet = InstanceBuilder::new("ParticleEmitter").with_name("Jet").with_property("Rate", 128.0f32)
			.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(1.0, 1.0));
		let dust = InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", 0.0f32);
		let bytes = model(vec![part("Arm", 1.0).with_child(jet), part("Pad", 9.0).with_child(dust)]);
		let first = br#"{"frames":[0,0.015625,0.03125,0.046875,0.0625],"actions":[
			{"at":0,"target":"Pad.Dust","emit":1},
			{"at":0,"target":"Arm.Jet","enabled":false},
			{"at":0.015625,"target":"Arm.Jet","enabled":true},
			{"at":0.03125,"target":"Arm.Jet","emit":2},
			{"at":0.046875,"target":"Arm.Jet","clear":true}
		]}"#;
		let queued = br#"{"actions":[
			{"at":0.078125,"target":"Arm.Jet","parent":"Pad"},
			{"at":0.078125,"target":"Arm.Jet","emit":1}
		]}"#;
		for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
			let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_single_doc(single).with_history_fast(fast);
			live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new(), String::new()], playback: first, ..Default::default() }).unwrap();
			let before = live.scene().unwrap();
			let original = before.particles.iter().find(|e| e.path == "Arm.Jet").unwrap();
			assert_eq!(original.births.as_ref().unwrap().front().unwrap().stream, 2);
			assert!(live.forget_before_all(0.0625).actions > 0);
			live.push(LiveFrame { playback: queued, ..Default::default() }).unwrap();
			live.frame().unwrap();
			live.push(LiveFrame { playback: br#"{"frames":[0.078125]}"#, ..Default::default() }).unwrap();
			let frame = live.frame().unwrap();
			let jet = frame.particles.iter().find(|e| e.path == "Pad.Jet").unwrap();
			assert_eq!(jet.seed, original.seed);
			let births = jet.births.as_ref().unwrap();
			// Five Rate spawns and the cleared pair precede this frame's burst.
			assert_eq!(births.iter().map(|b| (b.index, b.stream, b.cframe.translation.x)).collect::<Vec<_>>(), [
				(7, (1 << 40) + (1 << 20), 9.0),
				(3, 2, 1.0), (4, 3, 1.0), (5, 4, 1.0), (6, 5, 1.0),
				(8, 6, 9.0), (9, 7, 9.0),
			]);
		}
	}

	/// A Fire's two systems go on from their own Rate counts where its new parent changes both their paths, as in a scene
	/// that kept every action.
	#[test]
	fn a_fire_moved_after_a_sweep_goes_on_as_if_nothing_was_swept() {
		let part = |name: &str, x| InstanceBuilder::new("Part").with_name(name)
			.with_property("CFrame", CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity()));
		let bytes = model(vec![part("Arm", 1.0).with_child(InstanceBuilder::new("Fire").with_name("Flame")), part("Pad", 9.0)]);
		let first = br#"{"frames":[0,0.25,0.5,0.75,1],"actions":[
			{"at":0,"target":"Arm.Flame","enabled":false},
			{"at":0.5,"target":"Arm.Flame","enabled":true}
		]}"#;
		let moved = br#"{"actions":[{"at":1.25,"target":"Arm.Flame","parent":"Pad"}]}"#;
		for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
			let run = |sweep: bool| {
				let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_single_doc(single).with_history_fast(fast);
				live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new(), String::new()], playback: first, ..Default::default() }).unwrap();
				live.scene().unwrap();
				if sweep {
					assert!(live.forget_before_all(1.0).actions > 0);
				}
				live.push(LiveFrame { playback: moved, ..Default::default() }).unwrap();
				live.frame().unwrap();
				live.push(LiveFrame { playback: br#"{"frames":[1.25,1.5]}"#, ..Default::default() }).unwrap();
				let systems = &live.frame().unwrap().particles;
				systems.iter().map(|e| (e.path.clone(), e.births.as_ref().unwrap().iter().map(|b| (b.index, b.stream, b.born, b.cframe.translation.x)).collect::<Vec<_>>())).collect::<Vec<_>>()
			};
			let whole = run(false);
			assert_eq!(whole.len(), 2);
			assert!(whole.iter().all(|(path, births)| path.starts_with("Pad.Flame#") && !births.is_empty()), "{whole:?}");
			assert_eq!(run(true), whole, "single={single}, fast={fast}");
		}
	}

	#[test]
	fn an_emitter_grafted_after_a_move_keeps_its_file_seed_through_a_sweep_and_rebuild() {
		let root = model(vec![InstanceBuilder::new("Model").with_name("Fx")
			.with_child(mover()).with_child(InstanceBuilder::new("Folder").with_name("Rack"))]);
		let dust = |rate: f32| model(vec![InstanceBuilder::new("ParticleEmitter").with_name("Dust").with_property("Rate", rate)]);
		let seeds = |scene: &Scene| {
			let mut rows: Vec<_> = scene.particles.iter().map(|e| (e.rate as u32, e.seed)).collect();
			rows.sort_unstable();
			rows
		};
		let parents = ["Fx.Mover".to_string()];
		let first = br#"{"frames":[0,0.01,0.02],"actions":[
			{"at":0,"target":"Fx.Mover.Sparks","set":{"Name":"Old"}},
			{"at":0.01,"target":"Fx.Mover.Sparks","set":{"Name":"Dust"}}
		]}"#;
		for single in [true, false] {
			for fast in [true, false] {
				let mut file = load::read_bytes(&root).unwrap();
				let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_single_doc(single).with_history_fast(fast);
				live.push(LiveFrame { scene: Some(&root), parents: &[String::new()], playback: first, ..Default::default() }).unwrap();
				let original = seeds(&crate::scene::extract::extract(&file));
				assert_eq!(seeds(live.frame().unwrap()), original);
				let moved = br#"{"frames":[0.03],"actions":[{"at":0.03,"target":"Fx.Mover","parent":"Fx.Rack"}]}"#;
				live.push(LiveFrame { playback: moved, ..Default::default() }).unwrap();
				assert_eq!(seeds(live.frame().unwrap()), original);
				assert_eq!(live.forget_before_all(0.03).actions, 1);
				// The first graft extends the resolution. A same-named sibling forces a rebuild.
				for (rate, at, remade) in [(20.0, 0.04, 0), (40.0, 0.05, 1)] {
					let bytes = dust(rate);
					file.graft(load::read_bytes(&bytes).unwrap(), &parents).unwrap();
					let expected = seeds(&crate::scene::extract::extract(&file));
					let playback = serde_json::to_vec(&serde_json::json!({"frames":[at]})).unwrap();
					live.push(LiveFrame { scene: Some(&bytes), parents: &parents, playback: &playback, ..Default::default() }).unwrap();
					let frame = live.frame().unwrap();
					assert!(frame.particles.iter().any(|e| e.path == "Fx.Rack.Mover.Dust"));
					assert_eq!(seeds(frame), expected);
					assert_eq!(live.remade(), remade);
				}
			}
		}
	}

	#[test]
	fn queued_class_sets_on_a_graft_share_the_next_frame_in_recording_order() {
		let root = model(vec![InstanceBuilder::new("Folder").with_name("Rack")]);
		let pad = model(vec![InstanceBuilder::new("Part").with_name("Pad")
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))]);
		let first = br#"{"frames":[0],"actions":[
			{"at":0.055,"target":"Rack","class":"Part","set":{"Transparency":0.75}},
			{"at":0.035,"target":"Rack","class":"Part","set":{"Transparency":0.25}},
			{"at":0.08,"target":"Rack","class":"Part","set":{"Transparency":0.5}}
		]}"#;
		for single in [true, false] {
			let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_single_doc(single);
			live.push(LiveFrame { scene: Some(&root), parents: &[String::new()], playback: first, ..Default::default() }).unwrap();
			assert!(live.frame().unwrap().parts.is_empty());
			live.push(LiveFrame { scene: Some(&pad), parents: &["Rack".to_string()], playback: br#"{"frames":[0.02]}"#, ..Default::default() }).unwrap();
			assert_eq!(live.frame().unwrap().parts[0].transparency, 0.0);
			live.push(LiveFrame { playback: br#"{"frames":[0.06]}"#, ..Default::default() }).unwrap();
			// The take has arrived but the grid used by the sweep still ends at 0.02.
			assert_eq!(live.forget_before_all(0.06).actions, 0);
			assert_eq!(live.frame().unwrap().parts[0].transparency, 0.25);
			live.push(LiveFrame { playback: br#"{"frames":[0.08]}"#, ..Default::default() }).unwrap();
			assert!(!live.is_still_since_draw());
			assert_eq!(live.frame().unwrap().parts[0].transparency, 0.5);
			assert_eq!(live.forget_before_all(0.08).actions, 1);
		}
	}

	#[test]
	fn a_typed_beam_keeps_the_latest_hold_after_a_late_correction_and_rebuild() {
		use crate::scene::typed_delta::{TypedDeltaAction, TypedDeltaFrame, TypedDeltaInstance, TypedDeltaTarget, TypedDeltaValue};
		use rbx_dom_weak::{types::Variant, ustr};

		let set = |at, property: &str, value| TypedDeltaAction::Set {
			at, target: TypedDeltaTarget::Record(3), property: ustr(property), value: TypedDeltaValue::Float(value),
		};
		let instance = |record_id, class: &str, name: &str| TypedDeltaInstance {
			record_id, parent_record: (record_id != 0).then_some(0), parent_folder: None, create_folder: None,
			class_name: class.into(), name: name.into(), path: if record_id == 0 { name.into() } else { format!("World.{name}") },
			properties: Vec::new(), inline_refs: Vec::new(),
		};
		for fast in [true, false] {
			let mut live = Live::new().without_screen().with_mode(super::Mode::Kept).with_history_fast(fast);
			let mut end = instance(2, "Attachment", "End");
			end.properties.push((ustr("CFrame"), Variant::CFrame(CFrame::new(Vector3::new(8.0, 0.0, 0.0), Matrix3::identity()))));
			let mut ray = instance(3, "Beam", "Ray");
			ray.properties.push((ustr("TextureSpeed"), Variant::Float32(1.0)));
			ray.properties.push((ustr("Texture"), Variant::ContentId(rbx_dom_weak::types::ContentId::from("rbxassetid://1"))));
			ray.inline_refs = vec![(ustr("Attachment0"), 1), (ustr("Attachment1"), 2)];
			let mut frame = TypedDeltaFrame {
				instances: vec![instance(0, "Folder", "World"), instance(1, "Attachment", "Start"), end, ray],
				frames: vec![0.125], time: 0.125, ..Default::default()
			};
			live.push_typed_reuse(&mut frame).unwrap();
			assert_eq!(live.frame().unwrap().beams[0].texture_offset, 0.0);
			for (i, (time, actions, expected)) in [
				(0.25, vec![set(0.25, "TextureSpeed", 3.0)], 0.375),
				(0.25, vec![set(0.25, "TextureSpeed", 2.0)], 0.25),
				(0.375, vec![], 0.5),
				(0.5, vec![set(0.5, "TextureSpeed", 0.0)], 0.5),
				(0.625, vec![set(0.375, "TextureSpeed", 1.0), set(0.625, "Width1", 2.0)], 0.375),
				(0.75, vec![set(0.5, "Width0", 3.0)], 0.375),
				(0.875, vec![], 0.375),
			].into_iter().enumerate() {
				let mut frame = TypedDeltaFrame { frame: i as u32 + 1, time, frames: vec![time], actions, ..Default::default() };
				live.push_typed_reuse(&mut frame).unwrap();
				let beam = &live.frame().unwrap().beams[0];
				assert_eq!(beam.texture_offset, expected, "frame {i}, fast {fast}");
				if time >= 0.5 {
					assert_eq!(beam.texture_speed, 0.0);
				}
				if time == 0.625 {
					assert_eq!(live.forget_before_all(0.55).actions, 3);
				}
				assert_eq!(live.remade(), u64::from(i >= 4) + u64::from(i >= 5));
			}
		}
	}

	#[test]
	fn a_beam_checkpoint_follows_the_removed_actions_file_targets() {
		let end = |name: &str, x: f32| InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity()));
		let bytes = model(vec![InstanceBuilder::new("Folder").with_name("World").with_children([
			end("Start", 0.0), end("End", 8.0),
			InstanceBuilder::new("Folder").with_name("Holder").with_child(InstanceBuilder::new("Beam").with_name("Ray")
				.with_property("TextureSpeed", 1.0f32).with_property("Texture", rbx_dom_weak::types::ContentId::from("rbxassetid://1"))),
			InstanceBuilder::new("Beam").with_name("Idle"),
			InstanceBuilder::new("PointLight").with_name("Lamp"),
		])]);
		for single in [true, false] {
			let mut live = Live::new().with_mode(super::Mode::Kept).with_single_doc(single);
			// its end is out of the world: not drawn, its scroll goes on
			let playback = br#"{"frames":[0,0.125,0.25,0.375],"actions":[
				{"at":0,"target":"World.End","parent":""},
				{"at":0.125,"target":"World.Lamp","enabled":false},
				{"at":0.25,"target":"World.Lamp","enabled":true}
			]}"#;
			let refs = [("Attachment0", "Start"), ("Attachment1", "End")].map(|(property, name)| ("World.Holder.Ray".to_string(), property.to_string(), format!("World.{name}")));
			live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], refs: &refs, playback, ..Default::default() }).unwrap();
			assert!(live.frame().unwrap().beams.is_empty());
			assert_eq!(live.forget_before_all(0.3).actions, 1);
			assert_eq!(live.kept.as_ref().unwrap().0.beam_prefix_count(), 0);
			let park = br#"{"frames":[0.5,0.5625,0.625],"actions":[
				{"at":0.5,"target":"World.Holder","class":"Beam","textureOffset":0.125},
				{"at":0.625,"target":"World.Holder.Ray","parent":"World"}
			]}"#;
			assert_eq!(ray_phase(&mut live, park), None);
			assert_eq!(live.forget_before_all(0.55).actions, 1);
			assert_eq!(live.kept.as_ref().unwrap().0.beam_prefix_count(), 1);
			let show = br#"{"frames":[0.75],"actions":[
				{"at":0.5625,"target":"World.Holder.Ray","set":{"Width0":2}},
				{"at":0.75,"target":"World.End","parent":"World"}
			]}"#;
			assert_eq!(ray_phase(&mut live, show), Some(0.125));
			assert_eq!(live.remade(), 1);
		}
	}

	#[test]
	fn a_beam_skipped_by_a_sliced_cut_needs_no_checkpoint() {
		let mut live = scrolling_ray(true);
		let steps = br#"{"frames":[0.25,0.375,0.5,0.625],"actions":[
			{"at":0.25,"target":"World.Ray","set":{"TextureSpeed":2}},
			{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":1}},
			{"at":0.5,"target":"World.Ray","set":{"TextureSpeed":2}},
			{"at":0.625,"target":"World.Ray","set":{"TextureSpeed":0}}
		]}"#;
		assert_eq!(ray_phase(&mut live, steps), Some(0.625));
		assert_eq!(live.forget_before(0.45).states, 0);
		assert_eq!(live.kept.as_ref().unwrap().0.beam_prefix_count(), 0);
		assert_eq!(live.forget_before(0.55).states, 2);
		assert_eq!(live.kept.as_ref().unwrap().0.beam_prefix_count(), 1);
	}

	#[test]
	fn a_beam_replays_the_waiting_step_after_a_take_ends_on_an_earlier_frame() {
		for fast in [true, false] {
			let mut live = scrolling_ray(fast);
			let rewind = br#"{"frames":[0.375,0.25],"actions":[{"at":0.25,"target":"World.Ray","set":{"TextureSpeed":2}}]}"#;
			assert_eq!(ray_phase(&mut live, rewind), Some(0.25));
			let hold = br#"{"frames":[0.5],"actions":[{"at":0.5,"target":"World.Ray","set":{"TextureSpeed":0}}]}"#;
			assert_eq!(ray_phase(&mut live, hold), Some(0.5));
			assert_eq!(ray_phase(&mut live, br#"{"frames":[0.625]}"#), Some(0.5));
			assert_eq!(live.remade(), 2);
		}
	}

	#[test]
	fn a_beam_revision_can_end_at_the_same_speed() {
		// Anew takes scans from the preceding resolution even when frame times have not changed.
		for mut live in [scrolling_ray(true), scrolling_ray(false), ray_stream(Live::new().with_mode(super::Mode::Anew))] {
			assert_eq!(ray_phase(&mut live, br#"{"frames":[0.25],"actions":[{"at":0.25,"target":"World.Ray","set":{"TextureSpeed":3}}]}"#), Some(0.375));
			let revised = ray_phase(&mut live, br#"{"frames":[0.375],"actions":[
				{"at":0.25,"target":"World.Ray","set":{"TextureSpeed":2}},
				{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":3}}
			]}"#);
			let held = ray_phase(&mut live, br#"{"frames":[0.5],"actions":[{"at":0.5,"target":"World.Ray","set":{"TextureSpeed":0}}]}"#);
			// Two eighth-second steps at 2 and 3 cycles/s. The hold contributes zero.
			assert_eq!((revised, held), (Some(0.625), Some(0.625)));
		}
	}

	#[test]
	fn a_beam_width_edit_cannot_erase_trimmed_scroll() {
		for fast in [true, false] {
			let mut live = scrolling_ray(fast);
			let steps = br#"{"frames":[0.25,0.375,0.5],"actions":[
				{"at":0.25,"target":"World.Ray","set":{"TextureSpeed":2}},
				{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":-0.5}}
			]}"#;
			assert_eq!(ray_phase(&mut live, steps), Some(0.125));
			live.forget_before_all(0.45);
			let hold = br#"{"frames":[0.625],"actions":[
				{"at":0.5,"target":"World.Ray","set":{"Width0":2}},
				{"at":0.625,"target":"World.Ray","set":{"TextureSpeed":0}}
			]}"#;
			assert_eq!(ray_phase(&mut live, hold), Some(0.125), "fast {fast}");
		}
	}

	#[test]
	fn a_beam_with_an_endpoint_out_of_the_world_keeps_the_texture_at_an_offset_through_trimming() {
		for fast in [true, false] {
			for trim in [false, true] {
				let mut live = scrolling_ray(fast);
				assert_eq!(ray_phase(&mut live, br#"{"frames":[0.1875]}"#), Some(0.0625));
				let gap = br#"{"frames":[0.25,0.375,0.5],"actions":[
					{"at":0.25,"target":"World.End","parent":""},
					{"at":0.25,"target":"World.Ray","set":{"TextureSpeed":0,"Texture":""}},
					{"at":0.375,"target":"World.Ray","textureOffset":0.25},
					{"at":0.5,"target":"World.Ray","set":{"TextureContent":"rbxassetid://2"}}
				]}"#;
				assert_eq!(ray_phase(&mut live, gap), None);
				let next = br#"{"frames":[0.625]}"#;
				assert_eq!(ray_phase(&mut live, next), None);
				if trim {
					live.forget_before_all(0.55);
				}
				let show = br#"{"frames":[0.75],"actions":[{"at":0.75,"target":"World.End","parent":"World"}]}"#;
				assert_eq!(ray_phase(&mut live, show), Some(0.0625), "fast {fast}, trim {trim}");
			}
		}
	}

	#[test]
	fn a_beam_offset_added_at_the_last_draw_replaces_its_phase() {
		for fast in [true, false] {
			let mut live = scrolling_ray(fast);
			assert_eq!(ray_phase(&mut live, br#"{"frames":[0.25]}"#), Some(0.125));
			let revised = br#"{"frames":[0.375],"actions":[{"at":0.25,"target":"World.Ray","textureOffset":0.25}]}"#;
			assert_eq!(ray_phase(&mut live, revised), Some(0.875), "fast {fast}");
		}
	}

	#[test]
	fn a_beam_replays_only_the_retained_steps_after_a_speed_correction() {
		for fast in [true, false] {
			for rebuild in [true, false] {
				let mut live = scrolling_ray(fast);
				let steps = br#"{"frames":[0.25,0.375,0.5],"actions":[
					{"at":0.25,"target":"World.Ray","set":{"TextureSpeed":2}},
					{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":-0.5}},
					{"at":0.5,"target":"World.Ray","set":{"TextureSpeed":3}}
				]}"#;
				assert_eq!(ray_phase(&mut live, steps), Some(0.5625));
				if rebuild {
					// An unrelated later edit forces the correction below through resume.
					let width = br#"{"frames":[0.625],"actions":[{"at":0.625,"target":"World.Ray","set":{"Width0":2}}]}"#;
					assert_eq!(ray_phase(&mut live, width), Some(0.9375));
					assert_eq!(live.forget_before_all(0.45).actions, 1);
				} else {
					// One sliced sweep cuts the speed channel before the actions are cut.
					assert_eq!(live.forget_before(0.45).states, 1);
				}
				let fix = br#"{"frames":[0.75],"actions":[
					{"at":0.5,"target":"World.Ray","set":{"TextureSpeed":1}},
					{"at":0.75,"target":"World.Ray","set":{"TextureSpeed":0}}
				]}"#;
				// The longer recording has one extra eighth at the corrected speed.
				assert_eq!(ray_phase(&mut live, fix), Some(if rebuild { 0.4375 } else { 0.3125 }));
				assert_eq!(live.remade(), u64::from(rebuild));
			}
		}
	}

	#[test]
	fn a_parked_beam_integrates_speed_changes_across_successive_cuts() {
		for fast in [true, false] {
			let mut live = scrolling_ray(fast);
			let leave = br#"{"frames":[0.25,0.375,0.5],"actions":[
				{"at":0.25,"target":"World.End","parent":""},
				{"at":0.25,"target":"World.Ray","set":{"TextureSpeed":2}},
				{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":-0.5}},
				{"at":0.5,"target":"World.Ray","set":{"TextureSpeed":3}}
			]}"#;
			assert_eq!(ray_phase(&mut live, leave), None);
			assert_eq!(live.forget_before_all(0.45).states, 1);
			let revise = br#"{"frames":[0.625,0.75],"actions":[
				{"at":0.5,"target":"World.Ray","set":{"TextureSpeed":1}},
				{"at":0.625,"target":"World.Ray","set":{"TextureSpeed":-2}},
				{"at":0.75,"target":"World.Ray","set":{"TextureSpeed":0}}
			]}"#;
			assert_eq!(ray_phase(&mut live, revise), None);
			assert_eq!(live.forget_before_all(0.7).states, 2);
			let show = br#"{"frames":[0.875],"actions":[{"at":0.875,"target":"World.End","parent":"World"}]}"#;
			// (2 - 0.5 + 1 - 2) / 8, held until its end is back in the world.
			assert_eq!(ray_phase(&mut live, show), Some(0.0625));
		}
	}

	/// Another attachment, or a clear, starts the scroll again in its own frame, whether it comes with that frame or late,
	/// and still does once what came before is forgotten and the resolution made anew.
	#[test]
	fn a_live_beam_starts_its_scroll_again_with_another_endpoint_or_a_clear() {
		let swapped = |at: f32| serde_json::json!({"at": at, "target": "World.Ray", "set": {"Attachment0": "World.End", "Attachment1": "World.Start"}});
		let back = |at: f32| serde_json::json!({"at": at, "target": "World.Ray", "set": {"Attachment0": "World.Start", "Attachment1": "World.End"}});
		let clear = |at: f32| serde_json::json!({"at": at, "target": "World", "class": "Beam", "clear": true});
		// (either kind first, so that forgetting one alone shows)
		let ends = vec![
			(0.25, vec![], 0.125),
			(0.375, vec![swapped(0.375)], 0.0),
			(0.5, vec![back(0.5)], 0.0),
			(0.625, vec![], 0.125),
			(0.75, vec![], 0.25),
			(0.875, vec![clear(0.75)], 0.125),
			(1.0, vec![clear(0.95)], 0.0),
			(1.125, vec![], 0.125),
			(1.25, vec![swapped(1.125)], 0.125),
			(1.375, vec![swapped(1.375)], 0.25),
			(1.5, vec![back(1.5)], 0.0),
			(1.625, vec![], 0.125),
		];
		let clears = vec![
			(0.25, vec![clear(0.25)], 0.0),
			(0.375, vec![], 0.125),
			(0.5, vec![], 0.25),
			(0.625, vec![clear(0.625)], 0.0),
			(0.75, vec![], 0.125),
		];
		// (speeds from before the last start are forgotten with the scroll they gave)
		let speed = |at: f32, to: f32| serde_json::json!({"at": at, "target": "World.Ray", "set": {"TextureSpeed": to}});
		let speeds = vec![
			(0.25, vec![swapped(0.25)], 0.0),
			(0.375, vec![speed(0.375, 2.0)], 0.25),
			(0.5, vec![speed(0.5, 1.0)], 0.375),
			(0.625, vec![], 0.5),
			(0.75, vec![speed(0.75, 0.0)], 0.5),
			(0.875, vec![], 0.5),
		];
		// none for two takes, in which it is not drawn (NaN), and an offset set meanwhile
		let none = vec![
			(0.25, vec![], 0.125),
			(0.375, vec![serde_json::json!({"at": 0.375, "target": "World.Ray", "set": {"Attachment0": null}})], f32::NAN),
			(0.5, vec![serde_json::json!({"at": 0.5, "target": "World.Ray", "textureOffset": 0.25})], f32::NAN),
			(0.625, vec![back(0.625)], 0.0),
			(0.75, vec![], 0.125),
		];
		// switched off, and an offset set meanwhile: it waits, unless the scroll starts again before the beam is on
		let switch = |at: f32, on: bool| serde_json::json!({"at": at, "target": "World.Ray", "enabled": on});
		let put = |at: f32| serde_json::json!({"at": at, "target": "World.Ray", "textureOffset": 0.25});
		let off = vec![
			(0.25, vec![switch(0.25, false)], f32::NAN),
			(0.375, vec![put(0.375)], f32::NAN),
			(0.5, vec![], f32::NAN),
			(0.625, vec![switch(0.625, true)], 0.75),
			(0.75, vec![], 0.875),
			(0.875, vec![switch(0.875, false), put(0.875)], f32::NAN),
			(1.0, vec![switch(1.0, true)], 0.0),
			(1.125, vec![switch(1.125, false)], f32::NAN),
			(1.25, vec![put(1.25)], f32::NAN),
			(1.375, vec![swapped(1.375)], f32::NAN),
			(1.5, vec![switch(1.5, true)], 0.0),
			(1.625, vec![switch(1.625, false)], f32::NAN),
			(1.75, vec![put(1.75)], f32::NAN),
			(1.875, vec![switch(1.875, true), clear(1.875)], 0.75),
			(2.0, vec![switch(2.0, false)], f32::NAN),
			(2.125, vec![put(2.125)], f32::NAN),
			(2.25, vec![serde_json::json!({"at": 2.25, "target": "World.Ray", "set": {"Width0": 2}})], f32::NAN),
			(2.375, vec![], f32::NAN),
			(2.5, vec![switch(2.5, true)], 0.0),
			(2.625, vec![], 0.125),
		];
		for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
			for takes in [&ends, &clears, &speeds, &none, &off] {
				// after which take all before its frame is forgotten, and whether the next is resolved anew
				for (cut, anew) in (0..=takes.len()).flat_map(|cut| [(cut, false), (cut, true)]) {
					let mut live = ray_stream(Live::new().with_mode(super::Mode::Kept).with_single_doc(single).with_history_fast(fast));
					let mut whole = ray_stream(Live::new().with_mode(super::Mode::Anew));
					for (index, &(t, ref actions, phase)) in takes.iter().enumerate() {
						let playback = serde_json::to_vec(&serde_json::json!({"frames": [t], "actions": actions})).unwrap();
						whole.scans = None;
						let label = format!("time {t} of {}, single {single}, fast {fast}, cut {cut}, anew {anew}", takes.len());
						let drawn = (!phase.is_nan()).then_some(phase);
						assert_eq!(ray_phase(&mut whole, &playback), drawn, "whole: {label}");
						assert_eq!(ray_phase(&mut live, &playback), drawn, "{label}");
						if index == cut {
							live.forget_before_all(t);
							live.anew = anew;
						}
					}
				}
			}
		}
	}

	/// An attachment the file names only after the playback's first set of it changes what the frames before that set had.
	#[test]
	fn a_live_beams_scroll_follows_an_attachment_the_file_names_late() {
		let named = |end: &str| vec![("World.Ray".to_string(), "Attachment1".to_string(), format!("World.{end}"))];
		// (what the file has first, the scroll as the End is set at 1/4, and at 3/8 once the file has the End too; the stream begins at 1/8)
		for (first, before, after) in [(None, 0.0, 0.25), (Some("Other"), 0.0, 0.25), (Some("End"), 0.125, 0.25)] {
			for (single, fast) in [(true, true), (true, false), (false, true), (false, false)] {
				for late in [false, true] {
					let [kept, whole] = [super::Mode::Kept, super::Mode::Anew].map(|mode| {
						let end = |name: &str, x: f32| InstanceBuilder::new("Attachment").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(x, 0.0, 0.0), Matrix3::identity()));
						let bytes = model(vec![InstanceBuilder::new("Folder").with_name("World").with_children([
							end("Start", 0.0),
							end("End", 8.0),
							end("Other", 8.0),
							InstanceBuilder::new("Beam").with_name("Ray").with_property("TextureSpeed", 1.0f32)
								.with_property("Texture", rbx_dom_weak::types::ContentId::from("rbxassetid://1")),
						])]);
						let mut refs = vec![("World.Ray".to_string(), "Attachment0".to_string(), "World.Start".to_string())];
						refs.extend(first.into_iter().flat_map(named));
						let mut live = Live::new().with_mode(mode).with_single_doc(single).with_history_fast(fast);
						live.push(LiveFrame { scene: Some(&bytes), parents: &[String::new()], refs: &refs, playback: br#"{"frames":[0.125]}"#, camera: b"[]" }).unwrap();
						live.frame().unwrap();
						let mut phases = vec![ray_phase(&mut live, br#"{"frames":[0.25],"actions":[{"at":0.25,"target":"World.Ray","set":{"Attachment1":"World.End"}}]}"#)];
						if late {
							phases.push(ray_phase(&mut live, br#"{"frames":[0.375]}"#));
						}
						let next: &[u8] = if late { br#"{"frames":[0.5]}"# } else { br#"{"frames":[0.375]}"# };
						live.push(LiveFrame { refs: &named("End"), playback: next, ..Default::default() }).unwrap();
						phases.push(live.frame().unwrap().beams.first().map(|beam| beam.texture_offset));
						phases
					});
					let label = format!("{first:?} first, single {single}, fast {fast}, late {late}");
					let step = if late { 0.125 } else { 0.0 };
					assert_eq!(whole.first(), Some(&Some(before)), "{label}");
					assert_eq!(whole.last(), Some(&Some(after + step)), "{label}");
					assert_eq!(kept, whole, "{label}");
				}
			}
		}
	}

	#[test]
	fn a_beam_offset_survives_action_only_trimming_and_resume() {
		for fast in [true, false] {
			let mut live = scrolling_ray(fast);
			let set = br#"{"frames":[0.25,0.375,0.5],"actions":[
				{"at":0.25,"target":"World.Ray","textureOffset":0.5},
				{"at":0.5,"target":"World.Ray","set":{"Width1":2}}
			]}"#;
			assert_eq!(ray_phase(&mut live, set), Some(0.75));
			let gone = live.forget_before_all(0.35);
			assert_eq!((gone.states, gone.actions), (0, 1));
			let fix = br#"{"frames":[0.625],"actions":[{"at":0.375,"target":"World.Ray","set":{"TextureSpeed":0}}]}"#;
			assert_eq!(ray_phase(&mut live, fix), Some(0.5));
			assert_eq!(live.remade(), 1);
		}
	}

	/// A clear in the newest frame starts the scroll there, also once a cut later than that frame has forgotten what it can.
	#[test]
	fn a_beams_clear_in_the_newest_frame_survives_a_later_cut() {
		for fast in [true, false] {
			let mut live = scrolling_ray(fast);
			let clear = br#"{"frames":[0.25,0.375],"actions":[{"at":0.375,"target":"World.Ray","clear":true}]}"#;
			assert_eq!(ray_phase(&mut live, clear), Some(0.0));
			assert_eq!(live.forget_before_all(1.0).actions, 0);
			live.anew = true;
			assert_eq!(ray_phase(&mut live, br#"{"frames":[0.5]}"#), Some(0.125), "fast {fast}");
			assert_eq!(live.remade(), 1);
			// once there is a newer one, its checkpoint has it
			assert_eq!(live.forget_before_all(0.45).actions, 1);
			live.anew = true;
			assert_eq!(ray_phase(&mut live, br#"{"frames":[0.625]}"#), Some(0.25), "fast {fast}");
		}
	}

	#[test]
	fn a_beam_texture_correction_can_cancel_a_scanned_offset() {
		for fast in [true, false] {
			let mut live = scrolling_ray(fast);
			let set = br#"{"frames":[0.25],"actions":[{"at":0.25,"target":"World.Ray","textureOffset":0.25}]}"#;
			assert_eq!(ray_phase(&mut live, set), Some(0.75));
			let fix = br#"{"frames":[0.375],"actions":[
				{"at":0.25,"target":"World.Ray","set":{"Texture":""}},
				{"at":0.375,"target":"World.Ray","set":{"TextureContent":"rbxassetid://2"}}
			]}"#;
			assert_eq!(ray_phase(&mut live, fix), Some(0.25));
		}
	}

	#[test]
	fn a_beam_offset_waiting_for_a_retained_frame_survives_resume() {
		let mut live = scrolling_ray(true);
		let set = br#"{"frames":[0.25,0.5],"actions":[
			{"at":0.3,"target":"World.Ray","textureOffset":0.25},
			{"at":0.5,"target":"World.Ray","set":{"Width0":2}}
		]}"#;
		assert_eq!(ray_phase(&mut live, set), Some(0.75));
		assert_eq!(live.forget_before_all(0.4).actions, 0);
		live.anew = true;
		assert_eq!(ray_phase(&mut live, br#"{"frames":[0.625]}"#), Some(0.875));
		assert_eq!(live.remade(), 1);
	}

	/// Single-document overlay mode (`R_OBJECT_LIVE_SINGLE_DOC`) must produce bit-identical
	/// documents and scenes to `Mode::Anew` across grafts, reparents, child-order updates,
	/// property overrides, pure-motion frames, and `anew` rebuilds.
	#[test]
	fn single_doc_overlay_matches_anew_across_reparents_grafts_and_motion() {
		for single in [true, false] {
			let mut live = Live::new().with_mode(super::Mode::Check).with_single_doc(single);
			let cf = |x: f64| serde_json::json!([x, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
			let box_a = InstanceBuilder::new("Folder")
				.with_name("BoxA")
				.with_children([
					InstanceBuilder::new("Part")
						.with_name("First")
						.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
						.with_property("CFrame", CFrame::new(Vector3::new(0.0, 1.0, 0.0), Matrix3::identity())),
					InstanceBuilder::new("Part")
						.with_name("Second")
						.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
						.with_property("CFrame", CFrame::new(Vector3::new(4.0, 1.0, 0.0), Matrix3::identity())),
				]);
			let box_b = InstanceBuilder::new("Folder").with_name("BoxB").with_child(
				InstanceBuilder::new("Part")
					.with_name("MovedIn")
					.with_property("Size", Vector3::new(1.0, 1.0, 1.0))
					.with_property("CFrame", CFrame::new(Vector3::new(-4.0, 1.0, 0.0), Matrix3::identity())),
			);
			let scene0 = model(vec![box_a, box_b]);
			let pb0 = serde_json::to_vec(&serde_json::json!({
				"frames": [0.0],
				"actions": [
					{"at": 0.0, "target": "BoxA.First", "set": {"Transparency": 0.25}},
					{"at": 0.0, "target": "BoxB.MovedIn", "parent": "BoxA"},
					{"at": 0.0, "target": "BoxA.First", "parent": ""},
				],
				"motion": [
					{"target": "BoxA.Second", "keys": [{"at": 0.0, "cframe": cf(4.0)}]}
				]
			}))
			.unwrap();
			live.push(LiveFrame { scene: Some(&scene0), parents: &[String::new(), String::new()], refs: &[], playback: &pb0, camera: b"[]" }).unwrap();
			let _ = live.frame().unwrap();

			// Pure-motion frame (zero file-state swap in single-doc mode).
			let pb1 = serde_json::to_vec(&serde_json::json!({
				"frames": [0.1],
				"motion": [{"target": "BoxA.Second", "keys": [{"at": 0.1, "cframe": cf(6.0)}]}]
			}))
			.unwrap();
			live.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &pb1, camera: b"[]" }).unwrap();
			let _ = live.frame().unwrap();

			// Graft a new child under BoxA while BoxA has both a detached file child and a moved-in child.
			let grafted = model(vec![
				InstanceBuilder::new("Part")
					.with_name("Third")
					.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
					.with_property("CFrame", CFrame::new(Vector3::new(8.0, 1.0, 0.0), Matrix3::identity())),
			]);
			let pb2 = serde_json::to_vec(&serde_json::json!({
				"frames": [0.2],
				"actions": [
					{"at": 0.2, "target": "BoxA.First", "parent": "BoxA"},
					{"at": 0.2, "target": "BoxA.Second", "set": {"Transparency": 0.5}},
				],
				"motion": [{"target": "BoxA.Second", "keys": [{"at": 0.2, "cframe": cf(8.0)}]}]
			}))
			.unwrap();
			live.push(LiveFrame { scene: Some(&grafted), parents: &["BoxA".to_string()], refs: &[], playback: &pb2, camera: b"[]" }).unwrap();
			let _ = live.frame().unwrap();

			// Trigger an `anew` rebuild via a Lighting action.
			let pb3 = serde_json::to_vec(&serde_json::json!({
				"frames": [0.3],
				"actions": [{"at": 0.3, "target": "Lighting", "set": {"Brightness": 3.0}}]
			}))
			.unwrap();
			live.push(LiveFrame { scene: None, parents: &[], refs: &[], playback: &pb3, camera: b"[]" }).unwrap();
			let _ = live.frame().unwrap();

			assert_eq!(live.documents_differed(), 0, "single={single}: document differed from anew");
			assert_eq!(live.differed(), 0, "single={single}: scene differed from anew");
		}
	}

	#[test]
	fn typed_parts_keep_the_velocity_their_particles_inherit() {
		let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
		let arm = dom.insert(dom.root_ref(), InstanceBuilder::new("Part").with_name("Arm")
			.with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()))
			.with_property("Size", Vector3::new(1.0, 1.0, 1.0))
			.with_property("Velocity", Vector3::new(2.0, 0.0, 0.0))
			.with_property("RotVelocity", Vector3::new(0.0, 0.0, 0.5)));
		dom.insert(arm, InstanceBuilder::new("ParticleEmitter").with_name("Jet")
			.with_property("Rate", 0.0f32)
			.with_property("Lifetime", rbx_dom_weak::types::NumberRange::new(4.0, 4.0))
			.with_property("VelocityInheritance", 1.0f32));
		let part = dom.get_by_ref_mut(arm).unwrap();
		load::normalize_typed_instance(part);
		super::super::typed_delta::strip_default_properties(part);
		let mut document = load::Document::new(dom);
		let playback: Playback = serde_json::from_value(serde_json::json!({
			"time": 1.0, "actions": [{"at": 0.5, "target": "Arm.Jet", "emit": 1}]
		})).unwrap();
		let resolved = playback.resolve(&document).unwrap();
		let scene = crate::scene::playback::drawn_scene(&resolved, &mut document);
		let births = scene.particles[0].births.as_ref().unwrap();
		assert_eq!(births.len(), 1);
		assert_eq!(births[0].velocity.to_array(), [2.0, 0.0, 0.0]);
		assert_eq!(births[0].spin.to_array(), [0.0, 0.0, 0.5]);
	}

	/// Stripping reflection-default properties from non-GUI visual instances (`strip_default_properties`)
	/// must produce an identical extracted `Scene` while dropping redundant default `Variant`s.
	#[test]
	fn strip_default_properties_preserves_extracted_scene_identically() {
		use rbx_dom_weak::types::{Color3, Enum};

		let make_dom = || {
			rbx_dom_weak::WeakDom::new(
				InstanceBuilder::new("DataModel").with_child(
					InstanceBuilder::new("Part")
						.with_name("Block")
						.with_property("Size", Vector3::new(4.0, 2.0, 4.0))
						.with_property("CFrame", CFrame::new(Vector3::new(0.0, 1.0, 0.0), Matrix3::identity()))
						.with_property("Transparency", 0.0f32)
						.with_property("Reflectance", 0.0f32)
						.with_property("CastShadow", true)
						.with_property("Anchored", false)
						.with_property("Material", Enum::from_u32(256))
						.with_property("Color", Color3::new(0.5, 0.25, 0.75))
						.with_child(
							InstanceBuilder::new("PointLight")
								.with_name("Lamp")
								.with_property("Enabled", true)
								.with_property("Shadows", false)
								.with_property("Brightness", 1.0f32)
								.with_property("Range", 8.0f32),
						),
				),
			)
		};
		let mut kept_props = make_dom();
		let mut stripped_dom = make_dom();
		let mut stack = vec![stripped_dom.root_ref()];
		let mut before_count = 0usize;
		let mut after_count = 0usize;
		while let Some(r) = stack.pop() {
			if let Some(inst) = stripped_dom.get_by_ref(r) {
				stack.extend_from_slice(inst.children());
			}
			if let Some(inst) = stripped_dom.get_by_ref_mut(r) {
				super::super::load::normalize_typed_instance(inst);
				before_count += inst.properties.len();
				super::super::typed_delta::strip_default_properties(inst);
				after_count += inst.properties.len();
			}
		}
		let mut kept_stack = vec![kept_props.root_ref()];
		while let Some(r) = kept_stack.pop() {
			if let Some(inst) = kept_props.get_by_ref(r) {
				kept_stack.extend_from_slice(inst.children());
			}
			if let Some(inst) = kept_props.get_by_ref_mut(r) {
				super::super::load::normalize_typed_instance(inst);
			}
		}
		assert!(after_count < before_count, "expected default properties to be stripped ({before_count} -> {after_count})");

		let doc_kept = super::super::load::Document::new(kept_props);
		let doc_stripped = super::super::load::Document::new(stripped_dom);
		let scene_kept = super::super::extract::extract(&doc_kept);
		let scene_stripped = super::super::extract::extract(&doc_stripped);
		assert_eq!(without_referents(&super::compared(&scene_kept)), without_referents(&super::compared(&scene_stripped)));
	}

	/// An emitter was given a number of Emits in a Folder, its clock standing still ("still"), or its Rate gave as many particles ("a Rate"), or it got the Emits
	/// under its part, with a viewer, and a TimeScale in each frame, also while it waits since ("slowed"). Those that are over as its clock goes on are let go of,
	/// though none comes after them: a sweep goes through no more after nearly twice as many.
	#[test]
	fn what_an_emitter_was_called_for_is_let_go_of_without_another_call() {
		use serde_json::json;
		let does = |i: usize, what: serde_json::Value| set_at(i, i, 16, "Arm.Dust", what);
		let mut wrong = Vec::new();
		for form in ["still", "a Rate", "slowed"] {
			for eager in [true, false] {
				// (what is folded once there are 256 is so every 255 frames, or every second time that 240 slices are through)
				let went = [1000, if eager { 1000 + 4 * 255 } else { 1000 + 4 * 240 }].map(|many: usize| {
					let (count, rate) = if form == "a Rate" { (170, many as f32 / 5.0) } else { (10 + many, 0.0) };
					let mut said = vec![does(if form == "slowed" { count } else { 6 }, json!({"parent": "Bin"}))];
					if form == "a Rate" {
						said.push(does(count, json!({"enabled": false})));
					} else {
						said.extend((10..count).map(|i| does(i, json!({"emit": 1}))));
					}
					if form == "still" {
						said.extend([does(3, json!({"timeScale": 0})), does(count, json!({"timeScale": 1}))]);
					}
					let more = if form == "slowed" { 1080 } else { 820 };
					if form == "slowed" {
						said.extend((10..count + more).map(|i| does(i, json!({"timeScale": if i % 2 == 0 { 1.0 } else { 0.5 }}))));
					}
					let ([.., after], live) = goes_through(&arm_with_rate(rate, 2.0), (count.max(200), count + more), &said, form == "slowed", eager);
					(after, live.kept.as_ref().unwrap().0.calls_held())
				});
				if went[1].0 > went[0].0 + went[0].0 / 100 + 300 || went[0].1 != went[1].1 || form != "slowed" && went[1].1 != 0 {
					wrong.push(format!("{form}, eager {eager}: {went:?}"));
				}
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A scene is made anew in every frame, something coming late in each, while an emitter waits in a Folder, its clock standing still and little room left
	/// for more particles: which of its Emits gave some is counted on from what was counted before, whatever Clears came between them, also in the frame of
	/// some. Those that did have the Speed of their frame, longer ago than any particle lives, once it is back and the many that took the room are gone.
	#[test]
	fn what_an_emitter_that_waits_was_called_for_counts_on_in_a_scene_made_anew() {
		use serde_json::json;
		let mut random = 0x9E37_79B9_7F4A_7C15_u64;
		let mut next = |most: u64| {
			random ^= random << 13;
			random ^= random >> 7;
			random ^= random << 17;
			random % most
		};
		let (mut wrong, mut full) = (Vec::new(), 0);
		for scene in 0..40 {
			let does = |i: usize, what: serde_json::Value| set_at(i, i, 2, "Arm.Dust", what);
			let mut said = vec![does(2, json!({"timeScale": 0})), does(4, json!({"parent": "Bin"})), does(90, json!({"parent": "Arm"})), does(90, json!({"timeScale": 1}))];
			let mut few = 0;
			for i in 5..90 {
				said.push(set_at(i, i - 2, 2, "Arm.Dust", json!({"enabled": i % 2 == 0})));
				if i >= 46 {
					said.push(does(i, json!({"set": {"Speed": [i, i]}})));
					continue;
				}
				let many = next(8) == 0;
				let life = if many { 1 } else { 18 };
				said.push(does(i, json!({"set": {"Speed": [i, i], "Lifetime": [life, life]}})));
				said.extend((0..1 + next(3)).map(|_| does(i, json!({"emit": if many { 20_000 } else { 1 }}))));
				few += if many { 0 } else { 1 };
				if next(24) == 0 {
					said.extend([does(i, json!({"clear": true})), does(i, json!({"emit": 1}))]);
					few = 0;
				}
			}
			let bytes = arm_with_rate(0.0, 5.0);
			let whole = particles_of(&bytes, 3, (98, 2), &said, &[], &[], (super::Mode::Anew, true));
			full += usize::from((1..few).contains(&whole[96].len()));
			let sweeps = [("always", (8..98).map(|i| (i, i - 5, true)).collect::<Vec<_>>())];
			wrong.extend(all_apart(&format!("scene {scene}"), &bytes, (98, 2), &said, &[], &sweeps, &whole));
		}
		assert!(wrong.is_empty() && full > 3, "{full} full, {wrong:#?}");
	}

	/// Two Emits told in one frame out of the view, and a Clear between them, give as many particles as the emitter is back as in a scene made anew, also once the
	/// turns they waited through are summed up: a Clear takes what was told before it only, and one of nothing takes none from the other.
	#[test]
	fn emits_of_one_frame_out_of_the_view_stay_apart_once_their_turns_are_gone() {
		use serde_json::json;
		let does = |i: usize, what: serde_json::Value| set_at(i, i, 16, "Arm.Dust", what);
		let count = 320;
		let (bytes, turned) = (arm_with_rate(0.0, 5.0), vec![false; count]);
		let (emit, clear) = (|count: u32| json!({"emit": count}), || json!({"clear": true}));
		let mut wrong = Vec::new();
		for (form, told, given) in [
			("cleared, then five", vec![emit(3), clear(), emit(5)], 5), ("none, then five", vec![emit(0), emit(5)], 5), ("five, then none", vec![emit(5), emit(0)], 5),
			("five, then cleared", vec![emit(5), clear()], 0), ("three, then five", vec![emit(3), emit(5)], 8), ("none, cleared, then five", vec![emit(0), clear(), emit(5)], 5),
			("three and five, cleared, then two", vec![emit(3), emit(5), clear(), emit(2)], 2),
		] {
			for later in [false, true] {
				let mut said = vec![does(6, json!({"parent": "Bin"})), does(12, json!({"parent": "Arm"}))];
				said.extend(told.iter().map(|what| does(8, what.clone())));
				if later {
					said.push(does(10, clear()));
				}
				said.extend((13..count).map(|i| does(i, json!({"timeScale": if i % 2 == 0 { 0.02 } else { 0.03 }}))));
				said.push(set_at(300, 298, 16, "Leg", json!({"parent": "Bin"})));
				let whole = particles_of(&bytes, 3, (count, 16), &said, &turned, &[], (super::Mode::Anew, true));
				assert_eq!(whole[310].len(), if later { 0 } else { given }, "{form}, cleared later {later}");
				let sweeps = [("always", (17..count).map(|i| (i, i - 16, true)).collect::<Vec<_>>()), ("in slices", (17..count).map(|i| (i, i - 16, false)).collect())];
				wrong.extend(all_apart(&format!("{form}, cleared later {later}"), &bytes, (count, 16), &said, &turned, &sweeps, &whole));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// Clears of a Fire, its own or of its part, are forgotten, and later TimeScales and something late for another part come: with a viewer the Fire is as in a scene
	/// that forgets nothing.
	#[test]
	fn clears_of_a_fire_that_were_forgotten_leave_its_view_usable_in_a_scene_made_anew() {
		use serde_json::json;
		let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
		let bytes = model(vec![part("Arm").with_child(InstanceBuilder::new("Fire").with_name("Flame")), part("Leg"), InstanceBuilder::new("Folder").with_name("Bin")]);
		let count = 60;
		let mut wrong = Vec::new();
		for target in ["Arm.Flame", "Arm"] {
			let mut said: Vec<Said> = [5, 8, 11, 14].map(|i| set_at(i, i, 16, target, json!({"clear": true}))).into();
			said.extend([set_at(30, 30, 16, "Arm.Flame", json!({"timeScale": 0.5})), set_at(39, 39, 16, "Arm.Flame", json!({"timeScale": 1}))]);
			// (the second time it is made anew without the Clears that the first one let go of)
			said.extend([set_at(40, 38, 16, "Leg", json!({"parent": "Bin"})), set_at(42, 42, 16, "Arm.Flame", json!({"timeScale": 0.5})), set_at(45, 43, 16, "Leg", json!({"parent": ""}))]);
			let turned = vec![false; count];
			let whole = particles_of(&bytes, 3, (count, 16), &said, &turned, &[], (super::Mode::Anew, true));
			let sweeps = [("always", (17..count).map(|i| (i, i - 16, true)).collect::<Vec<_>>())];
			wrong.extend(all_apart(target, &bytes, (count, 16), &said, &turned, &sweeps, &whole));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A Fire, Smoke or Sparkles is switched off and cleared, so what was left over of a particle is gone. It gives the same particles once it is switched on again
	/// where the scene has forgotten the Clear, is made anew for something late of another part, and a late switch has the Rate counted again.
	#[test]
	fn a_forgotten_clear_of_a_fire_counts_on_in_a_scene_made_anew() {
		use serde_json::json;
		let part = |name: &str| InstanceBuilder::new("Part").with_name(name).with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 0.0), Matrix3::identity()));
		let mut wrong = Vec::new();
		for class in ["Fire", "Smoke", "Sparkles"] {
			let bytes = model(vec![part("Arm").with_child(InstanceBuilder::new(class).with_name("Flame")), part("Leg"), InstanceBuilder::new("Folder").with_name("Bin")]);
			for (fps, last) in [8, 16].into_iter().flat_map(|fps| (40..48).map(move |last| (fps, last))) {
				let does = |i: usize, what: serde_json::Value| set_at(i, i, fps, "Arm.Flame", what);
				let mut said = vec![does(13, json!({"enabled": false})), does(18, json!({"clear": true})), does(30, json!({"enabled": true}))];
				said.extend([set_at(32, 25, fps, "Leg", json!({"parent": "Bin"})), set_at(52, last, fps, "Arm.Flame", json!({"enabled": false}))]);
				let whole = particles_of(&bytes, 3, (70, fps), &said, &[], &[], (super::Mode::Anew, true));
				assert!(whole[29].is_empty() && !whole[50].is_empty(), "{class}, {fps} a second");
				let sweeps = [("once", vec![(31, 20, true)]), ("always", (17..70).map(|i| (i, i - 11, true)).collect::<Vec<_>>())];
				wrong.extend(all_apart(&format!("{class}, {fps} a second, off in {last}"), &bytes, (70, fps), &said, &[], &sweeps, &whole));
			}
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// A Clear that is told a frame late for the frame of an Emit takes its particles, also those of an emitter that was out of the world before.
	#[test]
	fn a_clear_that_comes_late_takes_the_emit_of_its_frame_from_one_that_was_out_of_the_world() {
		use serde_json::json;
		let does = |i: usize, what: serde_json::Value| set_at(i, i, 16, "Arm.Dust", what);
		let (bytes, count) = (arm_with_rate(0.0, 5.0), 40);
		let said = vec![does(5, json!({"parent": ""})), does(8, json!({"parent": "Arm"})), does(20, json!({"emit": 3})), set_at(21, 20, 16, "Arm.Dust", json!({"clear": true}))];
		let mut wrong = Vec::new();
		for turned in [vec![], vec![false; count]] {
			let whole = particles_of(&bytes, 3, (count, 16), &said, &turned, &[], (super::Mode::Anew, true));
			assert!(whole[20].len() == 3 && whole[21].is_empty());
			wrong.extend(all_apart(&format!("viewed {}", !turned.is_empty()), &bytes, (count, 16), &said, &turned, &[("never", vec![])], &whole));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}

	/// An emitter is given an Emit and another TimeScale in every frame, in a Folder and back from it, in the view throughout, or with the camera turned away.
	/// Its particles are those of a scene that works each frame out anew, however much is forgotten.
	#[test]
	fn an_emitter_called_and_slowed_in_every_frame_is_as_in_a_scene_made_anew() {
		use serde_json::json;
		let does = |i: usize, what: serde_json::Value| set_at(i, i, 16, "Arm.Dust", what);
		let count = 700;
		let mut wrong = Vec::new();
		for (place, viewed) in [("folder", false), ("folder", true), ("part", false), ("part", true), ("turned", true)] {
			let mut said: Vec<Said> = (4..count - 20).flat_map(|i| {
				let scale = [1.0, 0.5, 0.0][i % 3];
				[does(i, json!({"emit": 1 + i % 2})), does(i, json!({"timeScale": scale}))]
			}).collect();
			if place == "folder" {
				for (leaves, back) in [(6, 300), (302, 660)] {
					said.extend([does(leaves, json!({"parent": "Bin"})), does(back, json!({"parent": "Arm"}))]);
				}
			}
			let turned: Vec<bool> = (0..if viewed { count } else { 0 }).map(|i| place == "turned" && (6..660).contains(&i) && i != 300).collect();
			let bytes = arm_with_rate(3.0, 4.0);
			let whole = particles_of(&bytes, 3, (count, 16), &said, &turned, &[], (super::Mode::Anew, true));
			assert!(whole[661].len() > 40, "{place}, viewed {viewed}: {}", whole[661].len());
			let sweeps = [("always", (16..count).map(|i| (i, i - 16, true)).collect()), ("in slices", (16..count).map(|i| (i, i - 16, false)).collect::<Vec<_>>())];
			wrong.extend(all_apart(&format!("{place}, viewed {viewed}"), &bytes, (count, 16), &said, &turned, &sweeps, &whole));
		}
		assert!(wrong.is_empty(), "{wrong:#?}");
	}
