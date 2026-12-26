	use super::*;
	use crate::render::fixture_state::offline_renderer;

	/// A second of `input` as ten PNG frames, without a sheet or a playback.
	fn clip(input: &str) -> VideoJob {
		VideoJob {
			input: input.into(),
			select: None,
			out: None,
			view: ViewRequest::default(),
			name: default_name(),
			playback: None,
			playback_file: None,
			playback_overlay: None,
			start: 0.0,
			duration: 1.0,
			fps: 10.0,
			speed: 1.0,
			times: None,
			orbit: 0.0,
			format: VideoFormat::Png,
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
		}
	}

	/// A clip's early helpers wait for memory only where free memory is known: where it is not (off
	/// Windows) the frames' times and the other clips decide, so a clip there gets its helpers too.
	#[test]
	fn early_helpers_start_where_free_memory_is_not_known() {
		// known: more than the room they want, and no other clip making scenes
		assert!(early_helpers_roomy(Some(EARLY_HELPERS_FREE + 1), 0));
		assert!(!early_helpers_roomy(Some(EARLY_HELPERS_FREE), 0));
		assert!(!early_helpers_roomy(Some(0), 0));
		assert!(!early_helpers_roomy(Some(u64::MAX), 1));
		// not known: memory holds nothing back, another clip still does
		assert!(early_helpers_roomy(None, 0));
		assert!(!early_helpers_roomy(None, 1));
	}

	#[test]
	fn a_clip_whose_lighting_alone_changes_still_emits() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		let mut model = ModelBuilder::new("Glow");
		let part = model.part(&PartSpec::default());
		let attachment = model.child(part, InstanceBuilder::new("Attachment"));
		model.child(attachment, InstanceBuilder::new("ParticleEmitter").with_property("Rate", 30.0f32));
		let bytes = model.to_rbxm().unwrap();
		let playback = crate::scene::Playback { tweens: vec![crate::scene::playback::spec::tween("Lighting.ExposureCompensation=-2@0+1").unwrap()], ..Default::default() };
		let job = VideoJob { playback: Some(playback), ..clip("glow.rbxm") };
		let scenes = SceneCache::default();
		let builder = Builder::new(|| Ok(bytes.clone()), &job, &scenes).unwrap();
		assert!(builder.lit.is_some(), "only the Lighting changes: one scene for the clip");
		let emits = |scene: &Scene| scene.particles[0].births.as_ref().is_some_and(|births| !births.is_empty());
		let early = builder.scene_at(0.5).unwrap();
		assert!(emits(&early) && early.environment.exposure_compensation < 0.0);
		// a thread's own document is a copy of the scene's, whose emitters it names (a file read
		// again names them anew, and its frames drew no particle)
		let held = builder.documents.lock().pop();
		let late = builder.scene_at(0.9).unwrap();
		assert!(held.is_some() && emits(&late));
		assert!(late.environment.exposure_compensation < early.environment.exposure_compensation);
	}

	/// A recording's writes to the Terrain's Clouds (target `Workspace.Terrain.Clouds`) play on the
	/// clouds r-object draws, frame by frame: the stage's (`--lighting-from`) when there is one, else none
	/// until the playback switches them on. A playback that changes only the Lighting keeps the stage's.
	#[test]
	fn a_clip_plays_the_terrain_clouds_on_the_stages() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::{InstanceBuilder, WeakDom, types::Color3};
		let folder = std::env::temp_dir().join(format!("r-object-terrain-clouds-{}", std::process::id()));
		std::fs::create_dir_all(&folder).unwrap();
		let mut place = WeakDom::new(InstanceBuilder::new("DataModel"));
		let root = place.root_ref();
		let workspace = place.insert(root, InstanceBuilder::new("Workspace").with_name("Workspace"));
		let terrain = place.insert(workspace, InstanceBuilder::new("Terrain").with_name("Terrain"));
		let stage_clouds = InstanceBuilder::new("Clouds").with_name("Clouds").with_property("Cover", 0.84f32).with_property("Density", 0.03f32).with_property("Color", Color3::new(2.5, 3.49, 4.98)).with_property("Enabled", true);
		place.insert(terrain, stage_clouds);
		let lighting = place.insert(root, InstanceBuilder::new("Lighting").with_name("Lighting"));
		let stage = folder.join("stage.rbxl");
		let mut bytes = Vec::new();
		rbx_binary::to_writer(&mut bytes, &place, &[workspace, lighting]).unwrap();
		std::fs::write(&stage, bytes).unwrap();
		let stage = stage.display().to_string();
		let mut model = ModelBuilder::new("Model");
		model.part(&PartSpec::default());
		let bytes = model.to_rbxm().unwrap();
		let job = |playback: serde_json::Value, lighting_from: Option<&str>| VideoJob {
			playback: Some(serde_json::from_value(playback).unwrap()),
			lighting_from: lighting_from.map(str::to_string),
			..clip("model.rbxm")
		};
		let scenes = SceneCache::default();
		let clouds_at = |job: &VideoJob, times: &[f32]| -> Vec<Option<crate::scene::environment::Clouds>> {
			let builder = Builder::new(|| Ok(bytes.clone()), job, &scenes).unwrap();
			assert!(builder.lit.is_some(), "only the look changes: one scene for the clip");
			times.iter().map(|&time| builder.scene_at(time).unwrap().environment.clouds).collect()
		};
		let storm = serde_json::json!({
			"play": true,
			"actions": [{"at": 0, "target": "Workspace.Terrain.Clouds", "set": {"Color": [0.27451, 0.2902, 0.3451]}}],
			"tweens": [{"target": "Workspace.Terrain.Clouds", "property": "Cover", "keys": [{"at": 0, "value": 0.95}, {"at": 1, "value": 0.84}]}],
		});
		let storm = clouds_at(&job(storm, Some(&stage)), &[0.0, 0.5, 1.0]);
		let [start, middle, end] = [storm[0].unwrap(), storm[1].unwrap(), storm[2].unwrap()];
		assert!((start.cover - 0.95).abs() < 1e-4 && (end.cover - 0.84).abs() < 1e-4 && middle.cover < start.cover && middle.cover > end.cover, "{storm:?}");
		assert!(start.color.abs_diff_eq(Vec3::new(0.27451, 0.2902, 0.3451), 1e-4) && end.color == start.color, "{storm:?}");
		assert!((start.density - 0.03).abs() < 1e-6, "the stage's own Density stays: {storm:?}");
		// the Lighting alone: the stage's clouds as they are
		let dim = serde_json::json!({"tweens": [{"target": "Lighting", "property": "ExposureCompensation", "keys": [{"at": 0, "value": 0}, {"at": 1, "value": -1}]}]});
		let dim = clouds_at(&job(dim, Some(&stage)), &[0.5]);
		assert_eq!(dim[0].map(|clouds| (clouds.cover, clouds.density, clouds.color)), Some((0.84, 0.03, Vec3::new(2.5, 3.49, 4.98))));
		// no stage: r-object's default environment draws none until the playback switches them on
		let own = serde_json::json!({"actions": [{"at": 0, "target": "Workspace.Terrain.Clouds", "set": {"Cover": 0.9}}, {"at": 0.5, "target": "Workspace.Terrain.Clouds", "set": {"Enabled": true}}]});
		let own = clouds_at(&job(own, None), &[0.2, 0.7]);
		assert!(own[0].is_none(), "{own:?}");
		assert_eq!(own[1].map(|clouds| (clouds.cover, clouds.density, clouds.color)), Some((0.9, 0.7, Vec3::ONE)));
		let _ = std::fs::remove_dir_all(&folder);
	}

	#[test]
	fn a_clip_counts_what_any_frame_holds() {
		// an effect the playback parents in after the first frame, as a game clones its effects in
		// (a mode's telegraph effect: the summary counted its first frame's 4 emitters and no beam, of
		// the 101 emitters and 15 beams the clip draws)
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Variant;
		let mut model = ModelBuilder::new("Link");
		let effect = model.child(model.model, InstanceBuilder::new("Folder").with_name("Effect"));
		let holder = model.child(effect, InstanceBuilder::new("Part").with_name("Holder").with_property("Transparency", 0.5f32));
		let a0 = model.child(holder, InstanceBuilder::new("Attachment").with_name("A0"));
		let a1 = model.child(holder, InstanceBuilder::new("Attachment").with_name("A1").with_property("CFrame", crate::scene::build::cframe(glam::Affine3A::from_translation(Vec3::new(6.0, 0.0, 0.0)))));
		model.child(holder, InstanceBuilder::new("Beam").with_name("Link").with_property("Attachment0", Variant::Ref(a0)).with_property("Attachment1", Variant::Ref(a1)));
		// two copies of one emitter (same-named siblings) and one more
		for name in ["Sparks", "Sparks", "Glow"] {
			model.child(a0, InstanceBuilder::new("ParticleEmitter").with_name(name).with_property("Rate", 20.0f32));
		}
		model.part(&PartSpec { name: "Floor".into(), ..Default::default() });
		let bytes = model.to_rbxm().unwrap();
		let playback = crate::scene::Playback {
			actions: vec![crate::scene::playback::spec::parent("Link.Effect=@0").unwrap(), crate::scene::playback::spec::parent("Link.Effect=Link@0.5").unwrap()],
			..Default::default()
		};
		let job = VideoJob { playback: Some(playback), ..clip("link.rbxm") };
		let scenes = SceneCache::default();
		let builder = Builder::new(|| Ok(bytes.clone()), &job, &scenes).unwrap();
		let first = builder.scene_at(0.0).unwrap();
		assert_eq!((first.parts.len(), first.particles.len(), first.beams.len()), (1, 0, 0), "the effect is out of the world at first");
		let mut census = Census::default();
		// each frame after the last, as a clip counts them: the same counts
		let (mut after, mut last) = (Census::default(), None);
		let mut effects = crate::lint::Effects::default();
		for time in [0.0, 0.3, 0.6, 0.9, 0.95] {
			let scene = builder.scene_at(time).unwrap();
			census.add(&scene);
			after.add_after(&scene, last.as_ref());
			effects.add(&scene);
			last = Some(scene);
		}
		assert_eq!(census.counts(), (2, 3, 1, 0), "the floor and the holder, the three emitters (copies apart), the beam; each once");
		assert_eq!(after.counts(), census.counts());
		// the effect's own counts alike (the floor holds none)
		let counts = effects.counts(&builder.roots);
		assert_eq!(counts.effects.iter().map(|effect| (effect.root.as_str(), effect.emitters, effect.beams)).collect::<Vec<_>>(), [("Link.Effect", 3, 1)]);
	}

	#[test]
	fn a_sheet_first_clip_answers_with_its_sheet_and_draws_the_same_files() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		let (fixture, renderer) = offline_renderer("sheet-first");
		let state = fixture.path();
		let mut model = ModelBuilder::new("Glow");
		let part = model.part(&PartSpec::default());
		let attachment = model.child(part, InstanceBuilder::new("Attachment"));
		model.child(attachment, InstanceBuilder::new("ParticleEmitter").with_property("Rate", 30.0f32));
		let input = state.join("glow.rbxm");
		std::fs::write(&input, model.to_rbxm().unwrap()).unwrap();
		let job = |out: &str, sheet_first: bool| VideoJob {
			out: Some(state.join(out)),
			view: ViewRequest { width: 96, height: 64, ..Default::default() },
			fps: 8.0,
			orbit: 90.0,
			sheet: 4,
			sheet_first,
			..clip(&input.display().to_string())
		};
		let scenes = SceneCache::default();
		let plain = run(&renderer, &scenes, &job("plain", true), None).unwrap();
		assert!(plain.pending.is_none(), "without an early answer the job is plain");
		let mut answered = None;
		let mut early = |result: &VideoResult| {
			let pending = result.pending.clone().expect("the marker");
			assert!(pending.is_file() && result.sheet.as_ref().is_some_and(|sheet| sheet.is_file()) && result.frame_stats.is_empty());
			answered = Some(result.clone());
		};
		let first = run_with(&renderer, &scenes, &job("first", true), None, Some(&mut early)).unwrap();
		let answered = answered.expect("answered with the sheet");
		assert!(!answered.pending.as_ref().unwrap().exists(), "the marker goes with the clip");
		assert_eq!(answered.moments.iter().map(|moment| (moment.frame, moment.particles)).collect::<Vec<_>>(), first.moments.iter().map(|moment| (moment.frame, moment.particles)).collect::<Vec<_>>());
		let read = |dir: &str, name: &str| std::fs::read(state.join(dir).join(name)).unwrap();
		assert!(read("plain", "sheet.png") == read("first", "sheet.png"));
		for frame in 0..plain.frames {
			let name = format!("frames/{frame:04}.png");
			assert!(read("plain", &name) == read("first", &name), "{name}");
		}
		assert_eq!(plain.frame_stats, first.frame_stats);
	}

	#[test]
	fn a_copy_takes_every_frame_and_one_that_fails_leaves_the_clip_alone() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let Some(ffmpeg) = find_ffmpeg() else {
			eprintln!("skipped: no ffmpeg");
			return;
		};
		let (fixture, renderer) = offline_renderer("copy");
		let state = fixture.path();
		let mut model = ModelBuilder::new("Block");
		model.part(&PartSpec::default());
		let input = state.join("block.rbxm");
		std::fs::write(&input, model.to_rbxm().unwrap()).unwrap();
		let (good, bad) = (state.join("copy").join("small.mp4"), state.join("bad.mp4"));
		let job = VideoJob {
			out: Some(state.join("clip")),
			view: ViewRequest { width: 96, height: 64, ..Default::default() },
			fps: 9.0,
			orbit: 90.0,
			format: VideoFormat::Mp4,
			ffmpeg: Some(ffmpeg.clone()),
			copies: vec![
				VideoCopy { file: good.clone(), args: ["-vf", "scale=48:32", "-c:v", "mpeg4", "-q:v", "5"].map(String::from).to_vec() },
				VideoCopy { file: bad.clone(), args: ["-c:v", "no_such_encoder"].map(String::from).to_vec() },
			],
			..clip(&input.display().to_string())
		};
		let result = run(&renderer, &SceneCache::default(), &job, None).unwrap();
		assert!(result.video.is_file(), "the clip is written whatever its copies do");
		assert_eq!(result.copies.len(), 2);
		assert!(result.copies[0].written && good.is_file(), "{:?}", result.copies[0]);
		assert!(!result.copies[1].written && !bad.exists() && result.copies[1].error.as_deref().is_some_and(|error| error.contains("no_such_encoder")), "{:?}", result.copies[1]);
		assert!(result.warnings.iter().any(|warning| warning.contains("bad.mp4 not written")));
		let leftovers: Vec<_> = std::fs::read_dir(state).unwrap().chain(std::fs::read_dir(state.join("copy")).unwrap()).flatten().filter(|entry| entry.file_name().to_string_lossy().contains(".tmp")).collect();
		assert!(leftovers.is_empty(), "no partial file left: {leftovers:?}");
		let probe = ffmpeg.with_file_name(if cfg!(windows) { "ffprobe.exe" } else { "ffprobe" });
		if probe.is_file() {
			let output = Command::new(&probe).args(["-v", "error", "-count_frames", "-select_streams", "v", "-show_entries", "stream=nb_read_frames,width,height", "-of", "csv=p=0"]).arg(&good).output().unwrap();
			assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), format!("48,32,{}", result.frames));
		}
	}

	/// A ForceField's texture moves with the moment alone: no frame of one is the frame before again.
	#[test]
	fn a_textured_forcefield_is_drawn_anew_at_every_moment() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::types::ContentId;
		let scene = |material: u32, texture: &str| {
			let mut model = ModelBuilder::new("Shield");
			let part = model.part(&PartSpec { class: "MeshPart", material, ..Default::default() });
			model.set(part, "MeshId", ContentId::from("rbxassetid://1"));
			model.set(part, "TextureID", ContentId::from(texture));
			crate::scene::extract::extract(&model.into_document())
		};
		for (material, texture, repeats) in [(1584, "rbxassetid://2", false), (1584, "", true), (272, "rbxassetid://2", true)] {
			let first = scene(material, texture);
			let next = Scene { time: 0.5, ..first.clone() };
			assert!(same_scene(&first, &first), "{material} {texture:?}");
			assert_eq!(same_scene(&first, &next), repeats, "{material} {texture:?}");
		}
	}

	#[test]
	fn a_still_frame_is_the_one_before_again_and_a_changing_one_is_drawn() {
		// a still part under a still camera: every frame the first's image (each after the first taken
		// again from the kept staging buffer, its rows packed at this width; sheet frames drawn); with an
		// emitter, each frame its own
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::{InstanceBuilder, types::Content};
		let (fixture, renderer) = offline_renderer("frame-reuse");
		let state = fixture.path();
		// the emitter's own texture: the default one is Studio's, which a machine without Studio lacks
		let sprite = state.join("sprite.png");
		crate::output::write_png(&sprite, 4, 4, &[255; 64], true).unwrap();
		let sprite = format!("file://{}", sprite.display());
		let write = |name: &str, emits: bool| {
			let mut model = ModelBuilder::new("Still");
			let part = model.part(&PartSpec::default());
			if emits {
				let attachment = model.child(part, InstanceBuilder::new("Attachment"));
				model.child(attachment, InstanceBuilder::new("ParticleEmitter").with_property("Rate", 30.0f32).with_property("TextureContent", Content::from_uri(sprite.as_str())));
			}
			let input = state.join(name);
			std::fs::write(&input, model.to_rbxm().unwrap()).unwrap();
			input
		};
		let job = |input: &Path, out: &str| VideoJob {
			out: Some(state.join(out)),
			view: ViewRequest { width: 128, height: 64, ..Default::default() },
			fps: 12.0,
			sheet: 3,
			..clip(&input.display().to_string())
		};
		let scenes = SceneCache::default();
		let read = |dir: &str, frame: usize| std::fs::read(state.join(dir).join(format!("frames/{frame:04}.png"))).unwrap();
		let still = run(&renderer, &scenes, &job(&write("still.rbxm", false), "still"), None).unwrap();
		assert_eq!(still.frames, 12);
		for frame in 1..still.frames {
			assert!(read("still", frame) == read("still", 0), "frame {frame} of a still clip");
		}
		assert!(still.frame_stats.windows(2).all(|pair| (pair[0].near_white, pair[0].bright, pair[0].luma) == (pair[1].near_white, pair[1].bright, pair[1].luma)));
		let glowing = run(&renderer, &scenes, &job(&write("glow.rbxm", true), "glow"), None).unwrap();
		let distinct: std::collections::HashSet<Vec<u8>> = (0..glowing.frames).map(|frame| read("glow", frame)).collect();
		assert!(distinct.len() > glowing.frames / 2, "an emitting clip's frames are drawn: {} distinct of {}", distinct.len(), glowing.frames);
	}

	/// A terrain's water and grass move with no playback: a clip draws them anew in every frame, and land alone but once.
	#[test]
	fn a_terrains_water_and_grass_move_in_a_clip() {
		use crate::scene::terrain::{Cell, VOXELS, Voxels};
		use rbx_dom_weak::{InstanceBuilder, WeakDom, types::Variant};
		let state = std::env::temp_dir().join(format!("r-object-terrain-clip-test-{}", std::process::id()));
		std::fs::create_dir_all(&state).unwrap();
		let gpu = crate::render::test_gpu();
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&state) });
		let renderer = Renderer::new(gpu, assets).expect("a renderer");
		// (slot 1 is Water, 2 Grass)
		for (name, cell, moves) in [("water", Cell { slot: 1, solid: 0, liquid: 255 }, true), ("grass", Cell { slot: 2, solid: 255, liquid: 0 }, true), ("land", Cell { slot: 2, solid: 255, liquid: 0 }, false)] {
			let mut voxels = Voxels::default();
			for (x, z) in (-4..4).flat_map(|x| (-4..4).map(move |z| (x, z))) {
				voxels.set(glam::IVec3::new(x, 0, z), cell);
			}
			let mut model = WeakDom::new(InstanceBuilder::new("DataModel"));
			let root = model.root_ref();
			let terrain = InstanceBuilder::new("Terrain")
				.with_name("Terrain")
				.with_property(VOXELS, Variant::BinaryString(voxels.encode().into()))
				.with_property("Decoration", name == "grass")
				.with_property("WaterWaveSize", 1.0f32)
				.with_property("WaterWaveSpeed", 60.0f32);
			let terrain = model.insert(root, terrain);
			let mut bytes = Vec::new();
			rbx_binary::to_writer(&mut bytes, &model, &[terrain]).unwrap();
			let input = state.join(format!("{name}.rbxm"));
			std::fs::write(&input, bytes).unwrap();
			let job = VideoJob {
				input: input.display().to_string(),
				select: None,
				out: Some(state.join(name)),
				view: ViewRequest { width: 128, height: 64, camera: CameraSpec::LookAt { eye: [0.0, 10.0, 20.0], target: [0.0, 2.0, 0.0], fov: 60.0 }, ..Default::default() },
				name: default_name(),
				playback: None,
				playback_file: None,
				playback_overlay: None,
				start: 0.0,
				duration: 0.5,
				fps: 8.0,
				speed: 1.0,
				times: None,
				orbit: 0.0,
				format: VideoFormat::Png,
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
			let result = run(&renderer, &SceneCache::default(), &job, None).unwrap();
			assert_eq!(result.frames, 4);
			let distinct: std::collections::HashSet<Vec<u8>> = (0..result.frames).map(|frame| std::fs::read(state.join(name).join(format!("frames/{frame:04}.png"))).unwrap()).collect();
			assert_eq!(distinct.len(), if moves { result.frames } else { 1 }, "{name}: pictures that differ");
		}
		drop(renderer);
		let _ = std::fs::remove_dir_all(&state);
	}

	#[test]
	fn helpers_make_frames_ahead_each_once_and_in_order() {
		use std::sync::atomic::{AtomicUsize, Ordering};
		let count = 200;
		let ahead = super::Ahead::new(count);
		let built: Vec<AtomicUsize> = (0..count).map(|_| AtomicUsize::new(0)).collect();
		let build = |index: usize| {
			built[index].fetch_add(1, Ordering::Relaxed);
			std::thread::sleep(std::time::Duration::from_micros(200));
			index * 10
		};
		let furthest = AtomicUsize::new(0);
		let taken: Vec<usize> = std::thread::scope(|scope| {
			for _ in 0..3 {
				scope.spawn(|| ahead.help(&build));
			}
			let taken = (0..count)
				.map(|index| {
					let value = ahead.take(index, &build);
					ahead.sent(index);
					// helpers stay within twice the queue's length of what was sent
					furthest.fetch_max(ahead.state.lock().next, Ordering::Relaxed);
					assert!(ahead.state.lock().next <= index + 1 + 2 * super::SCENES_AHEAD);
					value
				})
				.collect();
			ahead.stop();
			taken
		});
		assert_eq!(taken, (0..count).map(|index| index * 10).collect::<Vec<_>>(), "every frame, in order");
		assert!(built.iter().all(|times| times.load(Ordering::Relaxed) == 1), "each made once");
		assert!(ahead.state.lock().made.is_empty());
	}

	#[test]
	fn a_stopped_producer_lets_its_helpers_go() {
		let ahead = super::Ahead::new(1000);
		std::thread::scope(|scope| {
			let helper = scope.spawn(|| ahead.help(&|index: usize| index));
			assert_eq!(ahead.take(0, &|index: usize| index), 0);
			ahead.stop();
			helper.join().unwrap();
		});
	}

	#[test]
	fn frames_spread_over_the_clip() {
		assert_eq!(spread(60, 12).first(), Some(&0));
		assert_eq!(spread(60, 12).last(), Some(&59));
		assert_eq!(spread(60, 12).len(), 12);
		assert_eq!(spread(3, 12), vec![0, 1, 2]);
		assert_eq!(spread(1, 12), vec![0]);
		assert!(spread(10, 0).is_empty());
	}

	#[test]
	fn a_camera_track_holds_each_key_until_the_update_before_the_next() {
		// a recording keys the game camera whenever it moves; r-engine writes them in time order but a
		// track read from anywhere may not be
		let key = |at: f32, x: f32| CameraKey { at, cframe: [x, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 70.0 };
		let x = |track: &[CameraKey], time: f32, frames: Option<&[f32]>| match track_camera(track, time, frames) {
			(CameraSpec::CFrame { components, .. }, moment) => ((components[0] * 1e4).round() / 1e4, (moment * 1e4).round() / 1e4),
			other => panic!("a track draws CFrame cameras, not {other:?}"),
		};
		let track = vec![key(0.5, 1.5), key(0.0, 1.0), key(1.0, 2.0)];
		// held until the 1/60 s update before the next key (0.4833 s), then on to it over that update
		let at = |times: [f32; 7], frames: Option<&[f32]>| times.map(|time| x(&track, time, frames).0);
		assert_eq!(at([0.0, 0.48, 0.49, 0.5, 0.99, 1.0, 4.0], None), [1.0, 1.0, 1.2, 1.5, 1.7, 2.0, 2.0]);
		// a recording's own frames (one made at 20 a second) set the update
		let frames: Vec<f32> = (0..=20).map(|frame| frame as f32 / 20.0).collect();
		assert_eq!(at([0.0, 0.44, 0.475, 0.5, 0.9, 0.975, 1.0], Some(&frames)), [1.0, 1.0, 1.25, 1.5, 1.5, 1.75, 2.0]);
		assert_eq!(x(&track, 0.49, None).1, 0.49, "the world is drawn at the moment itself");
		let late = vec![key(0.3, 5.0)];
		assert!(matches!(track_camera(&late, 0.0, None), (CameraSpec::CFrame { components, fov, near: None }, moment) if components == late[0].cframe && fov == 70.0 && moment == 0.0), "before its first key a track holds that key");
		// the rotation slerped and the field of view lerped with it: turning 30 degrees an update
		let turning: Vec<CameraKey> = (0..3)
			.map(|frame| {
				let (sin, cos) = (frame as f32 * 30.0).to_radians().sin_cos();
				CameraKey { at: frame as f32 / 60.0, cframe: [0.0, 0.0, 0.0, cos, 0.0, sin, 0.0, 1.0, 0.0, -sin, 0.0, cos], fov: 70.0 - 20.0 * frame as f32 }
			})
			.collect();
		let (CameraSpec::CFrame { components, fov, .. }, _) = track_camera(&turning, 1.5 / 60.0, None) else { panic!() };
		let (sin, cos) = 45f32.to_radians().sin_cos();
		assert!((fov - 40.0).abs() < 1e-3 && (components[3] - cos).abs() < 1e-4 && (components[5] - sin).abs() < 1e-4 && (components[9] + sin).abs() < 1e-4, "{components:?} {fov}");
		// a cut is not lerped through: over the update before it the camera and the world are that update's
		let cut = vec![key(0.0, 0.0), key(0.5, 40.0), key(0.55, 40.0)];
		let before_cut = 0.5f32 - 1.0 / 60.0;
		assert_eq!(x(&cut, 0.49, None), (0.0, (before_cut * 1e4).round() / 1e4));
		assert_eq!(x(&cut, 0.5, None), (40.0, 0.5));
		// 3 studs an update all along is no cut, nor 12 among them; 13 is
		let moving = |jump: f32| -> Vec<CameraKey> { (0..=6).map(|frame| key(frame as f32 / 60.0, 3.0 * frame as f32 + if frame >= 4 { jump - 3.0 } else { 0.0 })).collect() };
		assert_eq!(x(&moving(3.0), 2.5 / 60.0, None).0, 7.5);
		assert_eq!(x(&moving(12.0), 3.5 / 60.0, None), (15.0, (3.5f32 / 60.0 * 1e4).round() / 1e4));
		assert_eq!(x(&moving(13.0), 3.5 / 60.0, None), (9.0, (3.0f32 / 60.0 * 1e4).round() / 1e4));
		let parsed: Vec<CameraKey> = serde_json::from_str(r#"[{"at": 0.25, "cframe": [0,20,20,1,0,0,0,0.7,0.7,0,-0.7,0.7]}]"#).unwrap();
		assert_eq!(parsed[0].fov, 70.0, "fov defaults as a camera's does");
	}

	/// A camera a script puts at a moving part every frame (a cutscene's camera rig:
	/// `CurrentCamera.CFrame = Rig.Camera.CFrame` each RenderStep) is inside that part at every moment
	/// a clip draws, between two recorded frames too, so none of the part shows: in Roblox (the engine
	/// 0.747, a rendered client at 1920x1080) a camera at the centre of an opaque 1 x 1 x 1
	/// SmoothPlastic part with a Decal on its front draws the frame the scene draws without the part, to
	/// the pixel, and 3.17 studs behind it the part's back face as a grey square. A clip whose frames
	/// fell 0.33 ms before the recording's drew the held camera a frame behind the part, which moved on
	/// with its motion: the square over a third of the view. At a cut (here 18 studs ahead in one update)
	/// the update before is drawn as recorded, the part and all, never a view between the two shots.
	#[test]
	fn a_camera_riding_a_moving_part_draws_none_of_it_between_recorded_frames() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use glam::{Affine3A, Quat};
		let (fixture, renderer) = offline_renderer("camera-rides-part");
		let state = fixture.path();
		let mut model = ModelBuilder::new("Scene");
		// the rig's camera part, and a wall of tiles ahead of where it goes
		model.part(&PartSpec { name: "Rig".into(), size: Vec3::ONE, cast_shadow: false, ..Default::default() });
		for (index, color) in [[40, 160, 70], [230, 200, 60], [60, 90, 220]].into_iter().enumerate() {
			let x = index as f32 * 8.0 - 8.0;
			model.part(&PartSpec { name: format!("Tile{index}"), size: Vec3::new(8.0, 30.0, 1.0), cframe: Affine3A::from_translation(Vec3::new(x, 0.0, -80.0)), color, ..Default::default() });
		}
		let input = state.join("scene.rbxm");
		std::fs::write(&input, model.to_rbxm().unwrap()).unwrap();
		// the part goes 3 studs a frame towards the wall, turning a little, and jumps 15 studs more (a cut)
		// at frame 13; the camera is put at it every frame: one key each for both, as a recording keys them
		let pose = |frame: usize| Affine3A::from_rotation_translation(Quat::from_rotation_y(frame as f32 * 0.02), Vec3::new(0.0, 0.0, 20.0 - 3.0 * frame as f32 - if frame >= 13 { 15.0 } else { 0.0 }));
		let keys: Vec<(f32, [f32; 12])> = (0..=16).map(|frame| ((frame as f32 / 60.0 * 1e5).round() / 1e5, scene::playback::transform_cframe(&pose(frame)))).collect();
		let motion = serde_json::json!([{ "target": "Scene.Rig", "keys": keys.iter().map(|(at, cframe)| serde_json::json!({ "at": at, "cframe": cframe })).collect::<Vec<_>>() }]);
		let track: Vec<CameraKey> = keys.iter().map(|&(at, cframe)| CameraKey { at, cframe, fov: 30.45 }).collect();
		let job = |out: &str, hidden: bool| VideoJob {
			out: Some(state.join(out)),
			view: ViewRequest { width: 96, height: 64, ..Default::default() },
			playback: Some(serde_json::from_value(serde_json::json!({
				"motion": motion,
				"actions": if hidden { serde_json::json!([{ "at": 0, "target": "Scene.Rig", "set": { "Transparency": 1 } }]) } else { serde_json::json!([]) },
			})).unwrap()),
			duration: 0.0,
			fps: 60.0,
			// a recorded frame, moments 0.33 ms and half a frame before the next ones, 0.33 ms before the cut
			// and the recorded frame before it
			times: Some(vec![5.0 / 60.0, 7.0 / 60.0 - 0.00033, 9.5 / 60.0, 13.0 / 60.0 - 0.00033, 12.0 / 60.0]),
			camera_track: Some(track.clone()),
			..clip(&input.display().to_string())
		};
		let scenes = SceneCache::default();
		let (with, without) = (run(&renderer, &scenes, &job("with", false), None).unwrap(), run(&renderer, &scenes, &job("without", true), None).unwrap());
		assert_eq!((with.frames, without.frames), (5, 5));
		let read = |dir: &str, frame: usize| output::decode_png(&state.join(dir).join(format!("frames/{frame:04}.png"))).unwrap().2;
		let differ = |a: &[u8], b: &[u8]| (0..a.len().min(b.len()) / 4).filter(|pixel| (pixel * 4..pixel * 4 + 4).any(|byte| a[byte].abs_diff(b[byte]) > 2)).count();
		for frame in 0..5 {
			let (shown, bare) = (read("with", frame), read("without", frame));
			assert_eq!(differ(&shown, &bare), 0, "frame {frame}: {} of {} pixels show the part the camera is in", differ(&shown, &bare), shown.len() / 4);
		}
		assert_eq!(differ(&read("with", 3), &read("with", 4)), 0, "just before the cut: the frame before it as recorded");
	}

	/// A camera track key's `fov` is the vertical field of view, Roblox's Camera.FieldOfView, which r-engine's camera.json records
	/// and its WorldToViewportPoint projects with: a 1-stud cube 4 studs above the view's axis and 20 ahead is drawn centred
	/// within a pixel of `(0.5 - 0.2 / (2 tan(fov / 2)))` of the way down, 0.2586 of the frame at 45 degrees and 0.3572 at 70, the rows r-engine's
	/// camera gives the cube's centre (0.2586 and 0.3572 of a 1920 x 1080 view). Read as a horizontal angle over a 16:9 frame,
	/// 45 degrees would put it at 0.0709 and 70 at 0.2462. A fixed camera with the same `fov` draws it on the same rows.
	#[test]
	fn a_camera_tracks_field_of_view_is_vertical() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use glam::Affine3A;
		let (fixture, renderer) = offline_renderer("track-fov");
		let state = fixture.path();
		let mut model = ModelBuilder::new("Scene");
		model.part(&PartSpec { name: "Marker".into(), size: Vec3::ONE, cframe: Affine3A::from_translation(Vec3::new(0.0, 4.0, -20.0)), color: [255, 0, 0], material: 288, cast_shadow: false, ..Default::default() });
		let input = state.join("scene.rbxm");
		std::fs::write(&input, model.to_rbxm().unwrap()).unwrap();
		let level = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
		let (width, height) = (320u32, 180u32);
		let job = |out: &str, camera: CameraSpec, track: Option<Vec<CameraKey>>, times: Vec<f32>| VideoJob {
			out: Some(state.join(out)),
			view: ViewRequest { width, height, camera, background: crate::render::Background::Color([0.0; 3]), bloom: false, ..Default::default() },
			duration: 0.0,
			fps: 60.0,
			times: Some(times),
			camera_track: track,
			..clip(&input.display().to_string())
		};
		let scenes = SceneCache::default();
		let centre = |dir: &str, frame: usize| {
			let (w, _, rgba) = output::decode_png(&state.join(dir).join(format!("frames/{frame:04}.png"))).unwrap();
			let red: Vec<(f32, f32)> = rgba.chunks_exact(4).enumerate().filter(|(_, p)| p[0] > 128 && p[1] < 64 && p[2] < 64).map(|(i, _)| ((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5)).collect();
			assert!(!red.is_empty(), "{dir} frame {frame}: the marker is drawn");
			let n = red.len() as f32;
			(red.iter().map(|p| p.0).sum::<f32>() / n / width as f32, red.iter().map(|p| p.1).sum::<f32>() / n / height as f32)
		};
		let expected = |fov: f32| 0.5 - 0.2 / (2.0 * (fov.to_radians() * 0.5).tan());
		let track = vec![CameraKey { at: 0.0, cframe: level, fov: 45.0 }, CameraKey { at: 1.0, cframe: level, fov: 70.0 }];
		run(&renderer, &scenes, &job("track", CameraSpec::default(), Some(track), vec![0.5, 1.5]), None).unwrap();
		for (frame, fov) in [(0, 45.0f32), (1, 70.0)] {
			let (x, y) = centre("track", frame);
			assert!((x - 0.5).abs() < 1.0 / width as f32, "track at {fov} degrees: across {x}");
			assert!((y - expected(fov)).abs() < 1.0 / height as f32, "track at {fov} degrees: down {y:.4}, the vertical angle puts it at {:.4}", expected(fov));
			run(&renderer, &scenes, &job(&format!("fixed{fov}"), CameraSpec::CFrame { components: level, fov, near: None }, None, vec![0.0]), None).unwrap();
			let fixed = centre(&format!("fixed{fov}"), 0);
			assert!((fixed.1 - y).abs() < 0.25 / height as f32, "a fixed camera at {fov} degrees: down {:.4}, the track {y:.4}", fixed.1);
		}
	}

	#[test]
	fn camera_track_skips_leading_engine_default_unless_kept_or_authored() {
		let default_cf = default_camera_cframe();
		assert!((default_cf[0] - 0.0).abs() < 1e-4 && (default_cf[1] - 20.0).abs() < 1e-4 && (default_cf[2] - 20.0).abs() < 1e-4, "Roblox default Camera.CFrame is at (0, 20, 20): {default_cf:?}");
		// Rounded as r-engine's camera.json writes it (5 decimal places)
		let rounded_default = default_cf.map(|v| (v * 1e5).round() / 1e5);
		let default_key = CameraKey { at: 0.0, cframe: rounded_default, fov: 70.0 };
		let real_key = CameraKey { at: 0.01667, cframe: [10.0, 12.0, -30.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 65.0 };
		let later_key = CameraKey { at: 1.0, cframe: [25.0, 12.0, -30.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 65.0 };

		// 1) Recorded track: engine default at t=0 followed by a later key -> default skipped so frame 0 uses real_key.
		let (normalized, skipped) = normalize_camera_track(vec![real_key.clone(), default_key.clone(), later_key.clone()], false);
		assert!(skipped, "leading engine-default key at t=0 must be skipped when a later key exists");
		assert_eq!(normalized.len(), 2);
		assert_eq!(normalized[0], real_key);
		assert!(matches!(track_camera(&normalized, 0.0, None).0, CameraSpec::CFrame { components, fov, .. } if components == real_key.cframe && fov == real_key.fov));
		// Idempotent: normalizing the already-normalized track does not strip again.
		let (again, skipped_again) = normalize_camera_track(normalized.clone(), false);
		assert!(!skipped_again);
		assert_eq!(again, normalized);

		// 2) keep_default = true preserves the t=0 engine-default key.
		let (kept, skipped_kept) = normalize_camera_track(vec![default_key.clone(), real_key.clone()], true);
		assert!(!skipped_kept);
		assert_eq!(kept.len(), 2);
		assert_eq!(kept[0], default_key);

		// 3) Single-key track stays unchanged even if it is the engine default.
		let (single, skipped_single) = normalize_camera_track(vec![default_key.clone()], false);
		assert!(!skipped_single);
		assert_eq!(single, vec![default_key.clone()]);

		// 4) Explicitly authored key at t=0 (different pose or different FOV) stays unchanged.
		let authored_pose = CameraKey { at: 0.0, cframe: [0.0, 20.0, 20.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 70.0 };
		let (kept_pose, skipped_pose) = normalize_camera_track(vec![authored_pose.clone(), real_key.clone()], false);
		assert!(!skipped_pose);
		assert_eq!(kept_pose.len(), 2);
		assert_eq!(kept_pose[0], authored_pose);

		let authored_fov = CameraKey { at: 0.0, cframe: rounded_default, fov: 50.0 };
		let (kept_fov, skipped_fov) = normalize_camera_track(vec![authored_fov.clone(), real_key.clone()], false);
		assert!(!skipped_fov);
		assert_eq!(kept_fov.len(), 2);
		assert_eq!(kept_fov[0], authored_fov);

		// 5) Default key placed after t=0 stays unchanged.
		let delayed_default = CameraKey { at: 0.5, ..default_key.clone() };
		let (kept_delayed, skipped_delayed) = normalize_camera_track(vec![delayed_default.clone(), later_key.clone()], false);
		assert!(!skipped_delayed);
		assert_eq!(kept_delayed.len(), 2);
		assert_eq!(kept_delayed[0], delayed_default);

		// 5b) Leading default key at t=0 followed by a late scripted switch (e.g. t=0.1s or t=3s,
		//     well past the opening frame) MUST be kept so the opening shot is not erased.
		for late_at in [0.1f32, 3.0f32] {
			let scripted = CameraKey { at: late_at, ..real_key.clone() };
			let (kept_late, skipped_late) = normalize_camera_track(vec![default_key.clone(), scripted.clone()], false);
			assert!(!skipped_late, "leading default key before a late switch at t={late_at}s must not be dropped");
			assert_eq!(kept_late, vec![default_key.clone(), scripted]);
		}

		// 6) VideoJob's watched() viewer uses the normalized track (respects keep_default_camera and the 1-frame window).
		let make_job = |track: Vec<CameraKey>, keep_default_camera: bool| VideoJob { camera_track: Some(track), keep_default_camera, ..clip("x.rbxm") };
		let pb_stripped = watched(&make_job(vec![default_key.clone(), real_key.clone()], false)).unwrap();
		assert_eq!(pb_stripped.viewer.len(), 1);
		assert_eq!(pb_stripped.viewer[0].cframe, real_key.cframe);
		let pb_kept = watched(&make_job(vec![default_key.clone(), real_key.clone()], true)).unwrap();
		assert_eq!(pb_kept.viewer.len(), 2);
		assert_eq!(pb_kept.viewer[0].cframe, default_key.cframe);
		let late_switch = CameraKey { at: 3.0, ..real_key.clone() };
		let pb_late = watched(&make_job(vec![default_key.clone(), late_switch.clone()], false)).unwrap();
		assert_eq!(pb_late.viewer.len(), 2, "watched() viewer must keep default@0 when next key is at 3.0s");
		assert_eq!(pb_late.viewer[0].cframe, default_key.cframe);

		// 7) JSON/service VideoJob running through run_with logs via crate::say when it drops a
		//    frame-0 engine-default key, and does NOT log when the next key is late.
		let (fixture, renderer) = offline_renderer("cam-track-say");
		let dir = fixture.path();
		let mut model = crate::scene::build::ModelBuilder::new("CamBox");
		model.part(&crate::scene::build::PartSpec { name: "Box".into(), size: Vec3::splat(2.0), ..Default::default() });
		let rbxm = dir.join("box.rbxm");
		std::fs::write(&rbxm, model.to_rbxm().unwrap()).unwrap();
		let scenes = crate::job::SceneCache::default();

		let mut job_short = make_job(vec![default_key.clone(), real_key.clone()], false);
		job_short.input = rbxm.display().to_string();
		job_short.out = Some(dir.join("short"));
		job_short.view = ViewRequest { width: 32, height: 32, msaa: 1, bloom: false, ..Default::default() };
		job_short.times = Some(vec![0.0]);
		let sink = std::rc::Rc::new(crate::NoteSink::default());
		let res = crate::for_caller(sink.clone(), || run_with(&renderer, &scenes, &job_short, None, None)).unwrap();
		assert_eq!(res.views[0].camera, real_key.cframe, "frame 0 must use the frame-1 scripted camera");
		let notes = sink.0.lock().clone();
		assert_eq!(notes.iter().filter(|n| n.contains("skipped leading engine-default camera key")).count(), 1, "JSON/service video job must log the skip once via crate::say, got: {notes:?}");

		let mut job_late = make_job(vec![default_key.clone(), late_switch], false);
		job_late.input = rbxm.display().to_string();
		job_late.out = Some(dir.join("late"));
		job_late.view = ViewRequest { width: 32, height: 32, msaa: 1, bloom: false, ..Default::default() };
		job_late.times = Some(vec![0.0]);
		let sink_late = std::rc::Rc::new(crate::NoteSink::default());
		let res_late = crate::for_caller(sink_late.clone(), || run_with(&renderer, &scenes, &job_late, None, None)).unwrap();
		assert_eq!(res_late.views[0].camera, default_key.cframe, "frame 0 must keep the default camera when scripted key is at 3.0s");
		assert!(sink_late.0.lock().iter().all(|n| !n.contains("skipped leading engine-default")), "late switch must not log a skip");
	}

	#[test]
	fn stray_particles_do_not_frame() {
		// a hundred particles round the origin and one spark 500 studs off
		let mut particles: Vec<(Vec3, f32)> = (0..100).map(|index| (Vec3::new((index % 10) as f32 - 4.5, (index / 10) as f32 - 4.5, 0.0), 1.0)).collect();
		particles.push((Vec3::new(500.0, 0.0, 0.0), 1.0));
		let (low, high) = robust_box(&particles);
		assert!(high.x < 10.0 && low.x > -10.0, "{low} {high}");
	}

	#[test]
	fn formats_and_encoders() {
		assert_eq!(VideoFormat::parse("MP4").unwrap(), VideoFormat::Mp4);
		assert!(VideoFormat::parse("avi").is_err());
		let listed = " V....D libx264              libx264 H.264\n V....D libvpx-vp9           libvpx VP9\n V....D gif                  GIF";
		assert_eq!(pick_encoder(VideoFormat::Mp4, listed), Some("libx264"));
		assert_eq!(pick_encoder(VideoFormat::Webm, listed), Some("libvpx-vp9"));
		assert_eq!(pick_encoder(VideoFormat::Gif, listed), Some("gif"));
		assert_eq!(pick_encoder(VideoFormat::Mp4, " V....D h264_nvenc  NVIDIA"), Some("h264_nvenc"));
	}

	#[test]
	fn unavailable_hardware_falls_back_before_the_clip_starts() {
		let listed = " V....D libx264 H.264\n V....D h264_nvenc NVIDIA";
		let missing = Path::new("missing-ffmpeg-for-video-output-test.exe");
		assert_eq!(video_encoder(VideoFormat::Mp4, missing, listed, 3840, 2160, "h264_nvenc").unwrap(), "libx264");
		assert_eq!(video_encoder(VideoFormat::Mp4, missing, listed, 1920, 1080, "auto").unwrap(), "libx264");
		assert!(video_encoder(VideoFormat::Mp4, missing, listed, 1920, 1080, "unknown").is_err());
	}

	#[test]
	fn x264_threads_follow_the_frame_size() {
		let threads = |width, height| x264_arguments(width, height).windows(2).find(|pair| pair[0] == "-threads").map(|pair| pair[1].clone());
		assert_eq!(threads(1920, 1080).as_deref(), Some("6"));
		assert_eq!(threads(2560, 1440).as_deref(), Some("6"));
		assert_eq!(threads(3840, 2160).as_deref(), Some("8"));
	}

	/// A frame with known near-white and bright pixels.
	fn known_frame() -> (Vec<u8>, u32, u32) {
		let (width, height) = (64u32, 32u32);
		let mut rgba = [100u8, 100, 100, 255].repeat((width * height) as usize);
		// blocks on even rows and columns, so every 2 x 2 chroma block is one colour
		let mut fill = |left: u32, top: u32, columns: u32, rows: u32, pixel: [u8; 4]| {
			for y in top..top + rows {
				for x in left..left + columns {
					let index = ((y * width + x) * 4) as usize;
					rgba[index..index + 4].copy_from_slice(&pixel);
				}
			}
		};
		fill(0, 0, 10, 8, [255, 255, 255, 255]); // 80 white
		fill(20, 0, 6, 4, [235, 240, 232, 255]); // 24 near white
		fill(30, 0, 4, 6, [200, 255, 255, 255]); // 24 bright, red too low for near white
		fill(40, 0, 8, 2, [255, 255, 0, 255]); // 16 bright yellow
		fill(0, 10, 8, 8, [255, 255, 255, 128]); // 64 white at half alpha: grey over black
		(rgba, width, height)
	}

	#[test]
	fn frame_brightness_counts_known_pixels() {
		let (rgba, width, height) = known_frame();
		let measured = rgba_brightness(&rgba);
		assert_eq!((measured.near_white, measured.bright), (80 + 24, 80 + 24 + 24 + 16));
		let luma = |[r, g, b]: [f64; 3]| (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255.0;
		let expected = (80.0 * luma([255.0; 3]) + 24.0 * luma([235.0, 240.0, 232.0]) + 24.0 * luma([200.0, 255.0, 255.0]) + 16.0 * luma([255.0, 255.0, 0.0]) + 64.0 * luma([128.0; 3]) + 1840.0 * luma([100.0; 3])) / 2048.0;
		assert!((measured.luma - expected).abs() < 1e-9, "{} {expected}", measured.luma);

		// the MP4's frame (r-object's own conversion, a transparent background flattened over black)
		let nv12 = crate::render::nv12::from_rgba(&rgba, width, height, true);
		let decoded = nv12_brightness(&nv12, width as usize, height as usize);
		assert_eq!((decoded.near_white, decoded.bright), (measured.near_white, measured.bright));
		assert!((decoded.luma - measured.luma).abs() < 0.003, "{} {}", decoded.luma, measured.luma);

		// a level below near white on any channel is not near white (greys alike as NV12)
		for pixel in [[229, 255, 255, 255], [255, 229, 255, 255], [255, 255, 229, 255], [229, 229, 229, 255]] {
			let frame = pixel.repeat(16);
			assert_eq!(rgba_brightness(&frame).near_white, 0, "{pixel:?}");
		}
		let grey = |level: u8| nv12_brightness(&crate::render::nv12::from_rgba(&[level, level, level, 255].repeat(16), 4, 4, true), 4, 4).near_white;
		assert_eq!((grey(229), grey(230)), (0, 16));
		assert_eq!(nv12_brightness(&[0; 5], 2, 2), Brightness::default(), "a short buffer measures nothing");
		// sixteen at a time counts what one at a time does, at every level and with a row's odd end
		let mut state = 0x9e3779b97f4a7c15u64;
		let mut next = || {
			state ^= state << 13;
			state ^= state >> 7;
			state ^= state << 17;
			(state >> 32) as u8
		};
		for width in [2usize, 16, 30, 50, 258] {
			let line: Vec<u8> = (0..width).map(|index| if index % 7 == 0 { 255 - (next() % 48) } else { next() }).collect();
			let pairs: Vec<u8> = (0..width).map(|_| 96 + next() % 64).collect();
			assert_eq!(row_levels(&line, &pairs), row_levels_plain(&line, &pairs, 0), "a row {width} wide");
		}
	}

	#[test]
	fn the_frames_line_names_the_peaks() {
		let frame = |index: usize, near_white: u64, luma: f64| FrameStats {
			time: index as f64 / 30.0,
			frame: index,
			near_white,
			bright: near_white * 2,
			luma,
			playback_ms: None,
			particle_ms: None,
			particle_substeps: None,
			prepare_ms: None,
			draw_ms: None,
			readback_ms: None,
			repeated: false,
		};
		let frames = vec![frame(0, 0, 0.2), frame(1, 50, 0.4), frame(2, 100, 0.35), frame(3, 0, 0.1)];
		assert_eq!(frames_line(&frames, 1000).unwrap(), "frames: near white peaks at 0.07 s (frame 2, 10.00 % of pixels), mean luma peaks at 0.03 s (frame 1, 0.400, 10.00 % bright)");
		let dark = vec![frame(0, 0, 0.2), frame(1, 0, 0.2)];
		assert_eq!(frames_line(&dark, 1000).unwrap(), "frames: no near-white pixel in any frame, mean luma peaks at 0.00 s (frame 0, 0.200, 0.00 % bright)");
		assert!(frames_line(&[], 1000).is_none());
	}

	#[test]
	fn sparse_times_matches_dense_pixels_and_records_per_frame_timings() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::{InstanceBuilder, types::NumberRange};
		let (fixture, renderer) = offline_renderer("sparse-frame-stats");
		let state = fixture.path();

		let mut model = ModelBuilder::new("Fx");
		let part = model.part(&PartSpec { name: "Mover".into(), ..Default::default() });
		model.child(part, InstanceBuilder::new("ParticleEmitter").with_name("Stream").with_property("Enabled", false).with_property("Rate", 30.0f32).with_property("Lifetime", NumberRange::new(0.6, 0.6)));
		let input = state.join("fx.rbxm");
		std::fs::write(&input, model.to_rbxm().unwrap()).unwrap();

		let playback = crate::scene::Playback {
			actions: vec![
				crate::scene::playback::Action { at: 0.2, target: "Fx.Mover.Stream".into(), enabled: Some(true), ..Default::default() },
				crate::scene::playback::Action { at: 0.8, target: "Fx.Mover.Stream".into(), enabled: Some(false), ..Default::default() },
			],
			motion: vec![crate::scene::playback::Motion {
				target: "Fx.Mover".into(),
				keys: vec![
					crate::scene::playback::MotionKey { at: 0.0, cframe: vec![-2.0, 0.0, 0.0], ..Default::default() },
					crate::scene::playback::MotionKey { at: 1.0, cframe: vec![2.0, 0.0, 0.0], ..Default::default() },
				],
				..Default::default()
			}],
			..Default::default()
		};
		let fixed_cam = CameraSpec::LookAt { eye: [0.0, 4.0, 12.0], target: [0.0, 0.0, 0.0], fov: 60.0 };
		let make_job = |out: &str, times: Option<Vec<f32>>| VideoJob {
			out: Some(state.join(out)),
			view: ViewRequest { width: 96, height: 64, camera: fixed_cam.clone(), msaa: 1, bloom: false, ..Default::default() },
			playback: Some(playback.clone()),
			times,
			..clip(&input.display().to_string())
		};

		let scenes = SceneCache::default();
		let _dense = run_admitted(&renderer, &scenes, &make_job("dense", None), None, None, false, None).unwrap();
		let _sparse_a = run_admitted(&renderer, &scenes, &make_job("sparse-a", Some(vec![0.0, 0.5, 0.9])), None, None, false, None).unwrap();
		let _sparse_b = run_admitted(&renderer, &scenes, &make_job("sparse-b", Some(vec![0.0, 0.5, 0.9])), None, None, false, None).unwrap();
		let _profiled = run_admitted(&renderer, &scenes, &make_job("profiled", Some(vec![0.0, 0.5, 0.9])), None, None, true, None).unwrap();

		// Sparse --times frames must be byte-for-byte identical to the matching dense frames.
		for (sparse_i, dense_i) in [(0usize, 0usize), (1, 5), (2, 9)] {
			let a = std::fs::read(state.join("sparse-a").join(format!("frames/{sparse_i:04}.png"))).unwrap();
			let b = std::fs::read(state.join("dense").join(format!("frames/{dense_i:04}.png"))).unwrap();
			assert_eq!(a, b, "sparse frame {sparse_i} must match dense frame {dense_i}");
		}

		// Default summary.json omits noisy per-frame timing keys so frameStats is deterministic across runs.
		let summary_a: serde_json::Value = serde_json::from_slice(&std::fs::read(state.join("sparse-a/summary.json")).unwrap()).unwrap();
		let summary_b: serde_json::Value = serde_json::from_slice(&std::fs::read(state.join("sparse-b/summary.json")).unwrap()).unwrap();
		assert_eq!(summary_a["frameStats"], summary_b["frameStats"], "default frameStats must be deterministic across runs");
		let default_stats = summary_a["frameStats"].as_array().unwrap();
		assert_eq!(default_stats.len(), 3);
		for entry in default_stats {
			for key in ["playbackMs", "particleMs", "particleSubsteps", "prepareMs", "drawMs", "readbackMs", "repeated"] {
				assert!(entry.get(key).is_none(), "default frameStats should omit {key}: {entry}");
			}
		}

		// With profiling enabled (R_OBJECT_PROFILE), summary.json records the full per-frame timing breakdown.
		let summary_prof: serde_json::Value = serde_json::from_slice(&std::fs::read(state.join("profiled/summary.json")).unwrap()).unwrap();
		let prof_stats = summary_prof["frameStats"].as_array().unwrap();
		assert_eq!(prof_stats.len(), 3);
		for entry in prof_stats {
			for key in ["playbackMs", "particleMs", "particleSubsteps", "prepareMs", "drawMs", "readbackMs"] {
				assert!(entry.get(key).is_some(), "profiled frameStats missing {key}: {entry}");
			}
		}
		assert_eq!(prof_stats[0]["particleSubsteps"].as_u64().unwrap(), 0, "emitter disabled at t=0 -> 0 substeps");
		assert!(prof_stats[1]["particleSubsteps"].as_u64().unwrap() > 0, "emitter active between t=0.2 and t=0.5 -> >0 substeps");
	}

	#[test]
	fn sheet_lays_out_and_labels() {
		let frame = vec![255u8; 64 * 36 * 4];
		let tiles = vec![("t 0.00 s".to_string(), frame.as_slice()); 5];
		let (rgba, width, height) = contact_sheet(&tiles, 64, 36, false);
		assert_eq!(rgba.len(), (width * height * 4) as usize);
		assert_eq!(sheet_columns(5), 3);
		for character in "t 0.40 s · 128 particles".chars() {
			assert!(glyph(character).is_some(), "{character:?}");
		}
	}
