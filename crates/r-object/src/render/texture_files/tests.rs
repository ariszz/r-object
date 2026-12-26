	use super::*;
	use crate::render::fixture_state::{FixtureState, file_uri};

	#[test]
	fn only_downloaded_assets_are_kept() {
		assert!(cacheable("rbxassetid://123"));
		assert!(cacheable("http://www.roblox.com/asset/?id=12224218"));
		assert!(cacheable(&super::super::texels::mask_key("rbxassetid://5")));
		assert!(!cacheable("rbxasset://textures/face.png"));
		assert!(!cacheable("C:/models/skin.png"));
		assert!(!cacheable("rbxassetid://123#lod=1"));
	}

	#[test]
	fn an_editable_images_normal_map_keeps_its_blue() {
		// (200, 128, 64): x 0.57 over z 2 · 64 / 255 - 1 = -0.5, a normal a client lights as it is (fixtures/sky-reflections.luau
		// "normal-z"); a BC5 map would keep x and y alone and the shader rebuild z = 0.82 from them
		let bytes = crate::output::encode_png(8, 8, &[200u8, 128, 64, 255].repeat(64), true).unwrap();
		let editable = "file:///C:/state/editable-images/a/normal.png";
		let image = local_image(editable, &bytes, TextureUse::Normal, true).unwrap();
		assert_eq!(image.format, r_object_image::PixelFormat::Rgba8);
		assert_eq!(image.levels.len(), 4, "box mips down to 1 x 1");
		for level in &image.levels {
			assert_eq!(&level[..4], &[200, 128, 64, 255], "every level keeps the stored texel");
		}
		// neither DXT5nm nor BC5 (TEX_NORMAL_RG): the shader reads z from blue
		assert!(!image.dxt5nm);
		// any other local file stays a BC5 normal map, and the two are kept under different names
		let other = "file:///C:/models/normal.png";
		assert_eq!(local_image(other, &bytes, TextureUse::Normal, true).unwrap().format, r_object_image::PixelFormat::Bc5);
		assert_ne!(local_name(editable, &bytes, TextureUse::Normal, true), local_name(other, &bytes, TextureUse::Normal, true));
		assert_eq!(local_name(editable, &bytes, TextureUse::Color, true), local_name(other, &bytes, TextureUse::Color, true));
	}

	/// The decoded local image, without its [`super::super::texels::Made`].
	fn local_image(uri: &str, bytes: &[u8], usage: TextureUse, bc: bool) -> Result<r_object_image::Image> {
		super::super::texels::local_texture(uri, bytes, usage, bc).map(|made| made.into_image())
	}

	#[test]
	fn a_kept_texture_reads_back_as_written() {
		let gpu = Gpu::new().expect("a GPU (or the software adapter)");
		let fixture = FixtureState::new("texture-files");
		let directory = fixture.path();
		let path = directory.join("a.tex");
		let rgba: Vec<u8> = (0..37 * 21 * 4).map(|index| (index * 7 % 251) as u8).collect();
		let mut image = r_object_image::Image::from_rgba8(37, 21, rgba);
		r_object_image::generate_mips(&mut image);
		let texture = GpuTexture::upload(&gpu, "test", &image, TextureUse::Data).unwrap();
		assert!(write(&path, &image, TextureUse::Data));
		let bytes = std::fs::read(&path).unwrap();
		let read = header(bytes[..HEADER].try_into().unwrap()).unwrap();
		assert_eq!((read.width, read.height, read.levels as usize, read.bytes), (37, 21, image.levels.len(), texture.bytes()));
		let (levels, _) = layout(read.format, read.width, read.height, read.levels);
		for (level, data) in levels.iter().zip(&image.levels) {
			for row in 0..level.rows {
				let at = HEADER + (level.offset + row * level.padded) as usize;
				assert_eq!(&bytes[at..at + level.row as usize], &data[(row * level.row) as usize..((row + 1) * level.row) as usize]);
			}
		}
		let loaded = open(&path, "test").unwrap();
		// nothing on the GPU until asked for; 37 x 21 halves evenly nowhere
		assert!(loaded.held().is_none());
		assert_eq!((loaded.width, loaded.height, loaded.full_bytes, loaded.has_alpha, loaded.max_base()), (37, 21, texture.bytes(), texture.has_alpha, 0));
		let held = loaded.levels_from(&gpu, 3, &|_| Ok(())).unwrap();
		assert_eq!((held.base, held.bytes, held.texture.mip_level_count()), (0, texture.bytes(), image.levels.len() as u32));
	}

	#[test]
	fn a_kept_texture_goes_up_from_the_level_asked_for() {
		let gpu = Gpu::new().expect("a GPU (or the software adapter)");
		let fixture = FixtureState::new("texture-levels");
		let directory = fixture.path();
		let path = directory.join("b.tex");
		// 96 x 64 halves evenly 5 times (3 x 2), its RGBA8 levels down to 1 x 1
		let rgba: Vec<u8> = (0..96 * 64 * 4).map(|index| (index * 13 % 253) as u8).collect();
		let mut image = r_object_image::Image::from_rgba8(96, 64, rgba);
		r_object_image::generate_mips(&mut image);
		assert!(write(&path, &image, TextureUse::Data));
		let loaded = open(&path, "test").unwrap();
		assert_eq!(loaded.max_base(), 5);
		let level_bytes = |level: usize| image.levels[level].len() as u64;
		let held = loaded.levels_from(&gpu, 2, &|_| Ok(())).unwrap();
		assert_eq!((held.base, held.texture.width(), held.texture.height(), held.texture.mip_level_count()), (2, 24, 16, image.levels.len() as u32 - 2));
		assert_eq!(held.bytes, (2..image.levels.len()).map(level_bytes).sum::<u64>());
		// what it holds serves any coarser level; a finer one is read
		assert_eq!(loaded.levels_from(&gpu, 4, &|_| Ok(())).unwrap().base, 2);
		assert_eq!(loaded.levels_from(&gpu, 1, &|_| Ok(())).unwrap().base, 1);
		assert_eq!(loaded.bytes(), (1..image.levels.len()).map(level_bytes).sum::<u64>());
		// past its coarsest allowed level, from that one
		let again = open(&path, "test").unwrap();
		assert_eq!(again.levels_from(&gpu, 9, &|_| Ok(())).unwrap().base, 5);
		// block-compressed: whole 4 x 4 blocks at the base
		assert_eq!(max_base(r_object_image::PixelFormat::Bc1, 1024, 512, 11), 7);
		assert_eq!(max_base(r_object_image::PixelFormat::Bc1, 1000, 512, 10), 1);
		assert_eq!(max_base(r_object_image::PixelFormat::Rgba8, 1024, 1024, 1), 0);
	}

	/// A clip's effects load their textures together on rayon's threads, each waiting for its file while
	/// another clip's maps are read: that read must not need one of those threads.
	#[test]
	fn a_batch_is_read_while_every_worker_waits_for_a_file() {
		let gpu = crate::render::test_gpu();
		let fixture = FixtureState::new("texture-batch");
		let mut image = r_object_image::Image::from_rgba8(16, 8, vec![90; 16 * 8 * 4]);
		r_object_image::generate_mips(&mut image);
		let kept = |name: &str| {
			let path = fixture.path().join(name);
			assert!(write(&path, &image, TextureUse::Data));
			std::sync::Arc::new(open(&path, "test").unwrap())
		};
		let (awaited, maps) = (kept("awaited.tex"), [kept("a.tex"), kept("b.tex"), kept("c.tex")]);
		let file = awaited.source().unwrap().lock();
		let waiting = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
		rayon::spawn_broadcast({
			let (awaited, waiting) = (awaited.clone(), waiting.clone());
			move |_| {
				waiting.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
				drop(awaited.source().unwrap().lock());
			}
		});
		let started = std::time::Instant::now();
		while waiting.load(std::sync::atomic::Ordering::SeqCst) < rayon::current_num_threads() {
			assert!(started.elapsed().as_secs() < 60, "a worker is still busy with another test");
			std::thread::sleep(std::time::Duration::from_millis(1));
		}
		std::thread::scope(|scope| {
			let (sender, receiver) = std::sync::mpsc::channel();
			let (gpu, maps) = (&gpu, &maps);
			scope.spawn(move || sender.send(Staging::new().read(gpu, &maps.each_ref().map(|map| (map, 0)), &|_| Ok(()))));
			let read = receiver.recv_timeout(std::time::Duration::from_secs(20));
			// the workers go on, whatever came of it
			drop(file);
			read.expect("the batch waited for a worker").unwrap();
		});
		assert!(maps.iter().all(|map| map.held().is_some_and(|held| held.base == 0)));
	}

	#[test]
	fn a_texture_kept_elsewhere_is_taken_whole_or_not_at_all() {
		let fixture = FixtureState::new("texture-take");
		let directory = fixture.path();
		let (store, other, own) = (directory.join("store"), directory.join("other"), directory.join("own"));
		for dir in [&store, &other, &own] {
			std::fs::create_dir_all(dir).unwrap();
		}
		let rgba: Vec<u8> = (0..16 * 8 * 4).map(|index| (index * 5 % 251) as u8).collect();
		let mut image = r_object_image::Image::from_rgba8(16, 8, rgba);
		r_object_image::generate_mips(&mut image);
		assert!(write(&other.join("a.tex"), &image, TextureUse::Data));
		// a store file cut short is not taken, and goes; another state dir's whole one is
		let bytes = std::fs::read(other.join("a.tex")).unwrap();
		std::fs::write(store.join("a.tex"), &bytes[..bytes.len() - 1]).unwrap();
		let candidates = || vec![(store.join("a.tex"), true), (other.join("a.tex"), false)].into_iter();
		let taken = take_from(candidates(), &own.join("a.tex"), "test", None).expect("the other state dir's");
		assert_eq!((taken.width, taken.height), (16, 8));
		assert!(!store.join("a.tex").exists());
		assert_eq!(std::fs::read(own.join("a.tex")).unwrap(), bytes, "a name of the same file");
		assert!(take_from(vec![(store.join("b.tex"), true)].into_iter(), &own.join("b.tex"), "test", None).is_none());
	}

	#[test]
	fn local_files_are_cached_by_content_and_streamed_from_disk() {
		let state = FixtureState::new("local-tex-cache");
		let gpu = std::sync::Arc::new(Gpu::new().expect("a GPU (or the software adapter)"));
		let assets = r_object_assets::Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(state.path()) });
		let renderer = super::super::Renderer::new(gpu, assets).expect("a renderer");
		let png_a = state.path().join("a.png");
		let png_b = state.path().join("b.png");
		let red = [240u8, 30, 20, 255].repeat(32 * 32);
		crate::output::write_png(&png_a, 32, 32, &red, true).unwrap();
		std::fs::copy(&png_a, &png_b).unwrap();
		// First load writes a content-addressed .tex file and returns an on-disk GpuTexture for residency
		let tex_a = renderer.make_texture(&file_uri(&png_a), TextureUse::Color).unwrap();
		assert!(tex_a.held().is_none(), "kept on disk until residency or load_whole asks for levels");
		assert!(tex_a.max_base() > 0, "32x32 halves evenly for mip streaming");
		let tex_dir = directory_for(state.path());
		let tex_count = || std::fs::read_dir(&tex_dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|ext| ext == "tex")).count();
		assert_eq!(tex_count(), 1, "one .tex written for png_a");
		// Identical bytes at another path reuse the exact same .tex file
		let tex_b = renderer.make_texture(&file_uri(&png_b), TextureUse::Color).unwrap();
		assert!(tex_b.held().is_none());
		assert_eq!(tex_count(), 1, "identical bytes at png_b share the same .tex");
		// Rewriting png_a in place with different pixels (same 32x32 size) writes a new .tex
		let green = [20u8, 220, 40, 255].repeat(32 * 32);
		crate::output::write_png(&png_a, 32, 32, &green, true).unwrap();
		let tex_a2 = renderer.make_texture(&file_uri(&png_a), TextureUse::Color).unwrap();
		assert!(tex_a2.held().is_none());
		assert_eq!(tex_count(), 2, "rewritten local file gets a new content-addressed .tex");
		// A truncated/corrupted .tex (simulated dying writer) is rejected by open() and recreated cleanly
		let raw_green = std::fs::read(&png_a).unwrap();
		let green_tex = tex_dir.join(local_name(&file_uri(&png_a), &raw_green, TextureUse::Color, renderer.gpu.supports_bc()));
		let whole = std::fs::read(&green_tex).unwrap();
		std::fs::write(&green_tex, &whole[..HEADER - 4]).unwrap();
		assert!(open(&green_tex, "corrupt").is_none(), "truncated header rejected");
		std::fs::write(&green_tex, &whole[..whole.len() - 1]).unwrap();
		assert!(open(&green_tex, "truncated").is_none(), "truncated payload rejected");
		let mut wrong_magic = whole.clone();
		wrong_magic[..8].copy_from_slice(b"RORTEX0\0");
		std::fs::write(&green_tex, &wrong_magic).unwrap();
		assert!(open(&green_tex, "old-version").is_none(), "older layout magic rejected");
		let healed = renderer.make_texture(&file_uri(&png_a), TextureUse::Color).unwrap();
		assert!(healed.held().is_none());
		assert_eq!(std::fs::read(&green_tex).unwrap(), whole, "corrupt .tex replaced cleanly on next load");
		drop((tex_a, tex_b, tex_a2, healed, renderer));
	}

	#[test]
	fn concurrent_writers_of_one_texture_file_succeed_cleanly() {
		let fixture = FixtureState::new("texture-race");
		let directory = fixture.path();
		let path = directory.join("shared.tex");
		let rgba: Vec<u8> = (0..32 * 32 * 4).map(|index| (index * 11 % 251) as u8).collect();
		let mut image = r_object_image::Image::from_rgba8(32, 32, rgba);
		r_object_image::generate_mips(&mut image);
		let expected = super::super::texels::Kept::of(&image, TextureUse::Color).unwrap().bytes().to_vec();
		std::thread::scope(|scope| {
			let handles: Vec<_> = (0..6)
				.map(|_| {
					let path = &path;
					let image = &image;
					scope.spawn(move || {
						for _ in 0..8 {
							assert!(write(path, image, TextureUse::Color));
						}
					})
				})
				.collect();
			for handle in handles {
				handle.join().unwrap();
			}
		});
		assert_eq!(std::fs::read(&path).unwrap(), expected);
		assert!(open(&path, "shared").is_some());
	}
