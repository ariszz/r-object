	use super::*;
	use crate::render::guis::GuiSnaps;
	use crate::scene::chrome::tests::{frames, recording};

	/// A clip's frames with their keys in a view of `width` x 720 (at `scale` device pixels a GUI pixel).
	fn clip(width: f32, scale: f32, hit: f32) -> Vec<(GuiKey, Gui)> {
		let (mut document, playback) = recording(100.0, serde_json::json!([{"at": hit, "set": {"Health": 60}, "target": "Scene.Me.Humanoid"}]));
		frames(&mut document, &playback, 90)
			.into_iter()
			.map(|chrome| {
				let gui = crate::scene::guis::chrome(chrome);
				(GuiKey::within(gui.base_content_hash, [width / scale, 720.0 / scale], scale, true, 4088.0), gui)
			})
			.collect()
	}

	fn members<'a>(clip: &'a [(GuiKey, Gui)], snaps: &'a GuiSnaps) -> Vec<Members<'a>> {
		clip.iter().map(|(key, gui)| vec![(*key, gui, &gui.content, snaps)]).collect()
	}

	/// The jobs of a clip whose first `resolving` frames are resolved, with none of its images drawn yet but those `have`.
	fn planned(clip: &[(GuiKey, Gui)], resolving: usize, have: impl Fn(&GuiKey) -> bool) -> Vec<(usize, usize, Option<u32>)> {
		let snaps: GuiSnaps = Arc::from([]);
		let batch = members(&clip[..resolving], &snaps);
		let times: Vec<f32> = (resolving..clip.len()).map(|frame| frame as f32 / 60.0).collect();
		let to_come = ahead(&batch, &times);
		// (what the frames to come show is told by the frames there are)
		assert!(to_come.iter().zip(&clip[resolving..]).all(|((told, _), (key, _))| told == key));
		let missing: HashSet<GuiKey> = clip[..resolving].iter().map(|(key, _)| *key).filter(|key| !have(key)).collect();
		let jobs = jobs(states(&batch, &to_come, &missing, have), Timing::default());
		jobs.iter().map(|job| (job.states.len(), job.states.iter().filter(|(state, _)| state.wanted).count(), job.run.as_ref().map(|(_, frames)| *frames))).collect()
	}

	#[test]
	fn a_clips_states_are_drawn_in_one_run_with_the_first_it_misses() {
		// full health for 31 frames (the hit's own frame shows as the one before: neither the session's first flash nor the bar
		// draws there yet), the flash without the bar, then with it (34 of its 37 frames differ), then settled: 36 states, drawn
		// from the frame before the hit's (the run makes the hit in the hit's own frame, which an r-interface flashes)
		let hits = clip(1280.0, 1.0, 0.5);
		assert_eq!(planned(&hits, 4, |_| false), [(36, 1, Some(39))]);
		assert_eq!(planned(&hits, 40, |_| false), [(36, 8, Some(39))]);
		// the clip's later states are drawn already, or those before: what is left
		assert_eq!(planned(&hits, 4, |key| *key != hits[0].0), [(1, 1, None)]);
		let first = hits[0].0;
		assert_eq!(planned(&hits, 31, |key| *key == first), [(35, 0, Some(37))]);
		// a phone's frames are bigger: fewer in a run
		let phone = clip(2532.0, 3.0, 0.5);
		assert_eq!(planned(&phone, 4, |_| false), [(36, 1, Some(39))]);
		let huge = clip(4080.0, 3.0, 0.5);
		assert_eq!(planned(&huge, 4, |_| false), [(36, 1, Some(39))]);
	}

	#[test]
	fn a_view_of_odd_size_is_drawn_state_by_state() {
		let odd = clip(1365.0, 1.5, 0.5);
		assert_eq!(planned(&odd, 34, |_| false), vec![(1, 1, None); 4]);
	}

	#[test]
	fn a_clip_looks_less_far_ahead_when_it_was_told_wrong() {
		let times: Vec<f32> = (0..1000).map(|frame| frame as f32 / 60.0).collect();
		let mut clip = ClipGuis::new(&times);
		clip.resolving(4);
		assert_eq!(clip.look().len(), LOOK_AHEAD);
		// a frame past those looked through
		clip.resolving(4 + LOOK_AHEAD + 4);
		assert_eq!(clip.look().len(), LOOK_AHEAD);
		// frames among them
		for (frame, reach) in [(300, 60), (304, 15), (308, 3)] {
			clip.resolving(frame);
			assert_eq!(clip.look().len(), reach);
		}
		clip.resolving(310);
		assert!(clip.look().is_empty());
		clip.resolving(1000);
		assert!(clip.look().is_empty());
	}

	#[test]
	fn a_clip_puts_so_much_in_the_disk_cache() {
		let room = ClipGuis::new(&[]).room;
		assert!(room.take(CLIP_BYTES - 10) && !room.take(11) && room.take(10) && !room.take(1));
	}
