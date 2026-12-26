	use super::*;
	use crate::render::fixture_state::FixtureState;

	/// The pipelines made count as saved once their cache is written, never before: a write that
	/// fails is tried again once its retry is due, a driver without data is asked again, and a second
	/// ask after a successful write asks the driver nothing.
	#[test]
	fn a_pipeline_cache_counts_as_saved_only_once_written() {
		let saves = CacheSaves::new(0);
		let asked = std::cell::Cell::new(0);
		let data = |bytes: usize| {
			asked.set(asked.get() + 1);
			Some(vec![7u8; bytes])
		};
		// nothing made: nothing asked of the driver
		assert!(!saves.save(0, Duration::ZERO, || data(4096), |_| panic!("nothing to write"), || panic!("not oversized")));
		assert_eq!(asked.get(), 0);
		// a pipeline made, and its write fails: not saved
		assert!(saves.save(1, Duration::ZERO, || data(4096), |_| false, || panic!("not oversized")));
		assert_eq!(asked.get(), 1);
		// within the retry the driver is left alone, and the pipeline still counts as unsaved
		assert!(saves.save(1, Duration::from_secs(3600), || data(4096), |_| panic!("not yet due"), || panic!("not oversized")));
		assert_eq!(asked.get(), 1);
		// once due it is written, with what the driver holds now
		let written = std::cell::Cell::new(0);
		assert!(saves.save(
			1,
			Duration::ZERO,
			|| data(4096),
			|bytes| {
				written.set(bytes.len());
				true
			},
			|| panic!("not oversized"),
		));
		assert_eq!((asked.get(), written.get()), (2, 4096));
		// saved: the same pipelines ask nothing more
		assert!(!saves.save(1, Duration::ZERO, || data(4096), |_| panic!("already written"), || panic!("not oversized")));
		assert_eq!(asked.get(), 2);
		// a driver that gives no data for a new pipeline is asked again
		assert!(saves.save(2, Duration::ZERO, || None, |_| panic!("no data"), || panic!("not oversized")));
		assert!(saves.save(2, Duration::ZERO, || data(4096 + 512), |_| panic!("no more than the file holds"), || panic!("not oversized")), "a cache that grew by under 1 KB is left as written");
		assert!(!saves.save(2, Duration::ZERO, || data(1 << 20), |_| panic!("counted as saved"), || panic!("not oversized")));
		// one that grew is written
		assert!(saves.save(
			3,
			Duration::ZERO,
			|| data(1 << 16),
			|bytes| {
				written.set(bytes.len());
				true
			},
			|| panic!("not oversized"),
		));
		assert_eq!(written.get(), 1 << 16);
		// a device without a cache: whether a pipeline was made since the last ask
		let none = CacheSaves::new(0);
		assert!(none.nothing_to_write(1) && !none.nothing_to_write(1) && none.nothing_to_write(2));
	}

	/// A cache that grows past `MAX_PIPELINE_CACHE` deletes its overgrown file so the next run
	/// builds a fresh compact cache instead of freezing at 64 MiB forever; a driver-rejected cache
	/// (`< written / 2`) overwrites the stale file.
	#[test]
	fn overgrown_pipeline_cache_resets_file_for_fresh_start() {
		let fixture = FixtureState::new("pipeline-cache-reset");
		let folder = fixture.path();
		let file = folder.join("pipelines").join("adapter.bin");
		assert!(write_cache_file(&file, &vec![3u8; 8192]));
		assert!(file.is_file());

		let saves = CacheSaves::new(MAX_PIPELINE_CACHE - 4096);
		let reset_called = std::cell::Cell::new(false);
		assert!(saves.save(
			1,
			Duration::ZERO,
			|| Some(vec![9u8; MAX_PIPELINE_CACHE + 1]),
			|_| panic!("oversized cache must reset, not write"),
			|| {
				reset_called.set(true);
				remove_cache_file(&file)
			},
		));
		assert!(reset_called.get(), "oversized cache triggered reset");
		assert!(!file.exists(), "overgrown cache file removed");

		// Driver rejection (< written / 2) overwrites stale file with fresh compact cache
		let rejected = CacheSaves::new(1 << 20);
		let written = std::cell::Cell::new(0);
		assert!(rejected.save(
			1,
			Duration::ZERO,
			|| Some(vec![5u8; 16 * 1024]),
			|bytes| {
				written.set(bytes.len());
				true
			},
			|| panic!("compact fresh cache must not reset"),
		));
		assert_eq!(written.get(), 16 * 1024);
	}

	/// Uploads past [`MAX_IN_FLIGHT_UPLOAD_BYTES`] wait for the oldest batch, and no more than that is ever in flight.
	#[test]
	fn uploads_past_the_cap_wait_for_the_oldest_batch() {
		let gpu = crate::render::test_gpu();
		for _ in 0..6 {
			gpu.uploaded(UPLOAD_FLUSH_BYTES);
		}
		assert!(gpu.upload_ring.lock().in_flight_bytes <= MAX_IN_FLIGHT_UPLOAD_BYTES);
	}

	/// A run with `R_OBJECT_SHADER_DIR` keeps its pipelines in a file of its own, named by what the folder holds: the
	/// shared `pipelines/<key>` keeps its bytes and its time through a variant's read, save, reset and pruning; a copy of
	/// the folder uses the same file, other contents (the folder edited included) another.
	#[test]
	fn a_shader_dir_run_never_touches_the_shared_cache_file() {
		let fixture = FixtureState::new("shader-dir-cache");
		let root = fixture.path();
		let state = root.join("state");
		let key = "wgpu_pipeline_cache_vulkan_4318_9989";
		let shared = CacheFile::locate(&state, key, None);
		assert_eq!(shared.file, state.join("pipelines").join(key));
		assert!(write_cache_file(&shared.file, &[1u8; 4096]));
		let shared_time = std::fs::metadata(&shared.file).unwrap().modified().unwrap();
		let folder = |name: &str, mesh: &str| {
			let dir = root.join(name);
			std::fs::create_dir_all(&dir).unwrap();
			std::fs::write(dir.join("common.wgsl"), "const A: f32 = 1.0;").unwrap();
			std::fs::write(dir.join("mesh.wgsl"), mesh).unwrap();
			dir
		};
		let stock = folder("stock", "const SOFT_OCCLUSION: f32 = 0.874;");
		let copy = folder("copy", "const SOFT_OCCLUSION: f32 = 0.874;");
		std::fs::write(copy.join("notes.txt"), "not a shader").unwrap();
		let variant = folder("variant", "const SOFT_OCCLUSION: f32 = 0.870;");
		let (a, b, c) = (CacheFile::locate(&state, key, Some(&stock)), CacheFile::locate(&state, key, Some(&copy)), CacheFile::locate(&state, key, Some(&variant)));
		assert_eq!(a.file, b.file, "a copy of a folder uses its file");
		assert_ne!(a.file, c.file, "other shaders keep another file");
		for located in [&a, &c] {
			assert!(located.shared.is_none());
			assert_ne!(located.file, shared.file);
			assert!(located.file.starts_with(&state), "in the state dir, never the content store");
			assert!(is_shader_dir_cache(located.file.file_name().unwrap().to_str().unwrap()));
		}
		std::fs::write(stock.join("mesh.wgsl"), "const SOFT_OCCLUSION: f32 = 0.875;").unwrap();
		assert_ne!(CacheFile::locate(&state, key, Some(&stock)).file, a.file, "an edited folder keeps another file");
		// a variant's whole life: nothing to read, saved, read back, an overgrown one reset, the rest pruned
		assert_eq!(a.read(&state), None);
		assert!(write_cache_file(&a.file, &[2u8; 8192]));
		assert_eq!(a.read(&state).as_deref(), Some(&[2u8; 8192][..]));
		assert!(write_cache_file(&c.file, &[3u8; 8192]));
		assert!(remove_cache_file(&c.file));
		assert!(!c.file.exists());
		assert!(write_cache_file(&c.file, &[3u8; 8192]));
		prune_shader_dir_caches(&a.file, 0);
		assert!(a.file.is_file() && !c.file.exists(), "the file in use is kept, the other pruned");
		assert_eq!(std::fs::read(&shared.file).unwrap(), vec![1u8; 4096], "the shared file keeps its bytes");
		assert_eq!(std::fs::metadata(&shared.file).unwrap().modified().unwrap(), shared_time, "and is never written");
	}

	/// Shader folders' cache files past their budget lose the least recently used first; the one in use counts as just
	/// used and stays, and the shared file and a write's temporary are never counted or deleted.
	#[test]
	fn shader_dir_caches_past_their_budget_lose_the_least_recently_used() {
		let fixture = FixtureState::new("shader-dir-prune");
		let dir = fixture.path().join("pipelines");
		std::fs::create_dir_all(&dir).unwrap();
		let key = "wgpu_pipeline_cache_vulkan_1_2";
		let cache = |tag: &str| dir.join(format!("{key}-shaders-{tag}"));
		let (shared, temporary) = (dir.join(key), dir.join(format!("{key}-shaders-000000000000000f.tmp7-0")));
		let (used, old, recent) = (cache("000000000000000a"), cache("000000000000000b"), cache("000000000000000c"));
		for (path, age) in [(&shared, 400), (&temporary, 300), (&used, 200), (&old, 100), (&recent, 50)] {
			std::fs::write(path, [0u8; 1000]).unwrap();
			let file = std::fs::File::options().write(true).open(path).unwrap();
			file.set_modified(std::time::SystemTime::now() - Duration::from_secs(age)).unwrap();
		}
		prune_shader_dir_caches(&used, 2000);
		assert!(used.is_file() && recent.is_file() && !old.exists(), "the least recently used other file went, down to the budget");
		prune_shader_dir_caches(&used, 0);
		assert!(used.is_file() && !recent.exists());
		assert!(shared.is_file() && temporary.is_file(), "never the shared file or a temporary");
		assert!(!is_shader_dir_cache(key) && !is_shader_dir_cache("-shaders-000000000000000a") && !is_shader_dir_cache(&format!("{key}-shaders-00000000000000zz")));
	}
