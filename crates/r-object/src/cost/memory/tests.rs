	use super::*;
	use crate::scene::build::{ModelBuilder, PartSpec};
	use glam::{Affine3A, Vec3};
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{ContentId, Enum, Vector3};

	fn write_png(path: &std::path::Path, width: u32, height: u32, rgba: bool) -> u64 {
		let file = std::fs::File::create(path).unwrap();
		let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
		encoder.set_color(if rgba { png::ColorType::Rgba } else { png::ColorType::Rgb });
		encoder.set_depth(png::BitDepth::Eight);
		let mut writer = encoder.write_header().unwrap();
		let pixel: &[u8] = if rgba { &[180, 90, 220, 128] } else { &[180, 90, 220] };
		let mut data = Vec::with_capacity(width as usize * height as usize * pixel.len());
		for _ in 0..(width * height) {
			data.extend_from_slice(pixel);
		}
		writer.write_image_data(&data).unwrap();
		drop(writer);
		std::fs::metadata(path).unwrap().len()
	}

	fn write_dds_dxt1(path: &std::path::Path, width: u32, height: u32) -> u64 {
		let mut header = vec![0u8; 128];
		header[0..4].copy_from_slice(b"DDS ");
		let put = |buf: &mut [u8], off: usize, v: u32| buf[4 + off..8 + off].copy_from_slice(&v.to_le_bytes());
		put(&mut header, 0, 124);
		put(&mut header, 4, 0x000A_1007);
		put(&mut header, 8, height);
		put(&mut header, 12, width);
		let blocks = width.div_ceil(4) * height.div_ceil(4);
		put(&mut header, 16, blocks * 8);
		put(&mut header, 24, 1);
		put(&mut header, 72, 32);
		put(&mut header, 76, 0x4);
		header[4 + 80..4 + 84].copy_from_slice(b"DXT1");
		put(&mut header, 104, 0x1000);
		header.extend(std::iter::repeat_n(0u8, (blocks * 8) as usize));
		std::fs::write(path, &header).unwrap();
		header.len() as u64
	}

	#[test]
	fn deduplicates_meshes_and_textures_and_matches_closed_form_bytes() {
		let dir = std::env::temp_dir().join(format!("r-object-memory-test-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();

		let mesh_path = dir.join("quad4.mesh");
		let mesh_text = concat!(
			"version 1.01\n4\n",
			"[-1,0,-1][0,1,0][0,0,0][1,0,-1][0,1,0][1,0,0][1,0,1][0,1,0][0,1,0]",
			"[-1,0,-1][0,1,0][0,0,0][1,0,1][0,1,0][1,0,0][-1,0,1][0,1,0][0,1,0]",
			"[-1,1,-1][0,1,0][0,0,0][1,1,-1][0,1,0][1,0,0][1,1,1][0,1,0][0,1,0]",
			"[-1,1,-1][0,1,0][0,0,0][1,1,1][0,1,0][1,0,0][-1,1,1][0,1,0][0,1,0]\n"
		);
		std::fs::write(&mesh_path, mesh_text).unwrap();
		let mesh_file_bytes = mesh_text.len() as u64;

		let tex_rgb = dir.join("rgb64.png");
		let tex_rgba = dir.join("rgba128x64.png");
		let tex_dds = dir.join("dxt32.dds");
		let rgb_bytes = write_png(&tex_rgb, 64, 64, false);
		let rgba_bytes = write_png(&tex_rgba, 128, 64, true);
		let dds_bytes = write_dds_dxt1(&tex_dds, 32, 32);

		let uri = |p: &std::path::Path| format!("file://{}", p.to_string_lossy().replace('\\', "/"));
		let mut model = ModelBuilder::new("Mem");
		let mp1 = model.child(
			model.model,
			InstanceBuilder::new("MeshPart")
				.with_name("A")
				.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
				.with_property("InitialSize", Vector3::new(2.0, 1.0, 2.0))
				.with_property("MeshId", ContentId::from(uri(&mesh_path)))
				.with_property("TextureID", ContentId::from(uri(&tex_rgb)))
				.with_property("CFrame", crate::scene::build::cframe(Affine3A::IDENTITY)),
		);
		let mp2 = model.child(
			model.model,
			InstanceBuilder::new("MeshPart")
				.with_name("B")
				.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
				.with_property("InitialSize", Vector3::new(2.0, 1.0, 2.0))
				.with_property("MeshId", ContentId::from(uri(&mesh_path)))
				.with_property("CFrame", crate::scene::build::cframe(Affine3A::from_translation(Vec3::X * 4.0))),
		);
		model.child(mp2, InstanceBuilder::new("Decal").with_property("Texture", ContentId::from(uri(&tex_rgb))).with_property("Face", Enum::from_u32(1)));
		model.child(mp1, InstanceBuilder::new("Texture").with_property("Texture", ContentId::from(uri(&tex_dds))).with_property("Face", Enum::from_u32(5)));
		let host = model.part(&PartSpec { name: "Host".into(), transparency: 1.0, ..Default::default() });
		model.child(host, InstanceBuilder::new("ParticleEmitter").with_property("Texture", ContentId::from(uri(&tex_rgba))).with_property("Rate", 10.0f32));

		let document = model.into_document();
		let scene = crate::scene::extract::extract(&document);
		let assets = Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(dir.join("cache")) });
		let meshes = Meshes::load(&scene.parts, &assets);
		let report = measure(&scene, &meshes, &assets);

		assert_eq!(report.basis.texture_mobile_astc_bytes.basis, "unrecorded");
		assert!(report.basis.texture_mobile_astc_bytes.settle_with.is_some());

		assert_eq!(report.meshes.unique, 1);
		assert_eq!(report.meshes.instances, 2);
		assert_eq!(report.meshes.file_bytes, mesh_file_bytes);
		assert_eq!(report.meshes.gpu_bytes, 408);

		assert_eq!(report.textures.unique, 3);
		assert_eq!(report.textures.references, 4);
		assert_eq!(report.textures.file_bytes, rgb_bytes + rgba_bytes + dds_bytes);
		assert_eq!(report.textures.rgba8_base_bytes, 64 * 64 * 4 + 128 * 64 * 4 + 32 * 32 * 4);
		assert_eq!(report.textures.rgba8_mip_bytes, 21_844 + 43_692 + 5_460);
		assert_eq!(report.textures.desktop_bc_mip_bytes, 2_744 + 10_960 + 696);
		assert_eq!(report.textures.mobile_etc2_mip_bytes, 2_744 + 10_960 + 696);
		assert_eq!(report.total_gpu_bytes.rgba8, 408 + 21_844 + 43_692 + 5_460);
		assert_eq!(report.total_gpu_bytes.desktop_bc, 408 + 2_744 + 10_960 + 696);
		assert_eq!(report.total_gpu_bytes.mobile_etc2, 408 + 2_744 + 10_960 + 696);
		assert!(report.textures.top.iter().all(|e| e.desktop_bc_format != "bc7"));
		assert!(report.textures.top.iter().any(|e| e.has_alpha && e.desktop_bc_format == "bc3"));

		let json = serde_json::to_value(&report).unwrap();
		assert_eq!(json["kind"], "upper-bound-estimate");
		assert_eq!(json["textures"]["mobileEtc2MipBytes"], 2_744 + 10_960 + 696);
		assert_eq!(json["totalGpuBytes"]["mobileEtc2"], 408 + 2_744 + 10_960 + 696);
		assert!(json["textures"].get("mobileAstc4x4MipBytes").is_none());
		assert!(json["textures"].get("mobileAstc6x6MipBytes").is_none());
		assert!(json["totalGpuBytes"].get("mobileAstc4x4").is_none());
		assert!(json["totalGpuBytes"].get("mobileAstc6x6").is_none());

		assert!(!report.partial);
		assert_eq!(report.missing.assets, 0);
		assert_eq!(report.missing.uncounted_bytes, None);
		assert_eq!(report.meshes.loaded, 1);
		assert_eq!(report.textures.loaded, 3);
		assert_eq!(report.textures.sources.local.count, 3);
		assert_eq!(report.textures.sources.local.desktop_bc_mip_bytes, report.textures.desktop_bc_mip_bytes);
		assert!(!report.textures.file_bytes_partial);
		let phone_line = summary_line(&report, true);
		let desktop_line = summary_line(&report, false);
		assert!(phone_line.contains("upper-bound estimate") && !phone_line.contains("PARTIAL") && phone_line.contains("0 missing") && phone_line.contains("ETC2") && phone_line.contains("no ASTC") && !phone_line.contains("ASTC4x4"));
		assert!(desktop_line.contains("upper-bound estimate") && !desktop_line.contains("PARTIAL") && desktop_line.contains("0 missing") && desktop_line.contains("BC1/BC3") && !desktop_line.contains("ASTC") && !desktop_line.to_ascii_lowercase().contains("phone"));
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[test]
	fn a_particles_detail_and_warp_textures_count_beside_its_texture() {
		let dir = std::env::temp_dir().join(format!("r-object-memory-layers-test-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();
		let (texture, detail, warp) = (dir.join("texture.png"), dir.join("detail.png"), dir.join("warp.png"));
		let bytes = write_png(&texture, 64, 64, true) + write_png(&detail, 32, 32, true) + write_png(&warp, 16, 16, false);

		let uri = |p: &std::path::Path| format!("file://{}", p.to_string_lossy().replace('\\', "/"));
		let mut model = ModelBuilder::new("Mem");
		let host = model.part(&PartSpec { name: "Host".into(), transparency: 1.0, ..Default::default() });
		model.child(
			host,
			InstanceBuilder::new("ParticleEmitter")
				.with_property("Texture", ContentId::from(uri(&texture)))
				.with_property("DetailEnabled", true)
				.with_property("DetailContent", ContentId::from(uri(&detail)))
				.with_property("WarpEnabled", true)
				.with_property("WarpContent", ContentId::from(uri(&warp))),
		);
		let scene = crate::scene::extract::extract(&model.into_document());
		let assets = Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(dir.join("cache")) });
		let report = measure(&scene, &Meshes::load(&scene.parts, &assets), &assets);

		assert_eq!(report.textures.unique, 3, "the texture, its detail and its warp: {:?}", report.textures.top);
		assert_eq!(report.textures.file_bytes, bytes);
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[test]
	fn missing_assets_and_upload_provenance_are_reported_explicitly() {
		let dir = std::env::temp_dir().join(format!("r-object-memory-missing-test-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		let cache_dir = dir.join("cache");
		std::fs::create_dir_all(&cache_dir).unwrap();

		// Asset 1001: a cached upload
		let upload_png = dir.join("u1001.png");
		write_png(&upload_png, 32, 32, false);
		std::fs::write(crate::render::fixture_state::cached_file(&cache_dir, "rbxassetid://1001", "bin"), std::fs::read(&upload_png).unwrap()).unwrap();

		let mut model = ModelBuilder::new("Partial");
		// Missing mesh + missing texture 9999
		model.child(
			model.model,
			InstanceBuilder::new("MeshPart")
				.with_name("Broken")
				.with_property("Size", Vector3::new(2.0, 2.0, 2.0))
				.with_property("InitialSize", Vector3::new(2.0, 2.0, 2.0))
				.with_property("MeshId", ContentId::from("rbxassetid://8888"))
				.with_property("TextureID", ContentId::from("rbxassetid://9999"))
				.with_property("CFrame", crate::scene::build::cframe(Affine3A::IDENTITY)),
		);
		let p = model.part(&PartSpec { name: "Holder".into(), ..Default::default() });
		model.child(p, InstanceBuilder::new("Decal").with_property("Texture", ContentId::from("rbxassetid://1001")).with_property("Face", Enum::from_u32(1)));

		let document = model.into_document();
		let scene = crate::scene::extract::extract(&document);
		let assets = Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(&cache_dir) });
		let meshes = Meshes::load(&scene.parts, &assets);
		let report = measure(&scene, &meshes, &assets);

		assert!(report.partial);
		assert!(report.total_gpu_bytes.partial);
		assert_eq!(report.total_gpu_bytes.uncounted_assets, 2);
		assert_eq!(report.meshes.missing, 1);
		assert_eq!(report.meshes.loaded, 0);
		assert_eq!(report.meshes.missing_instances, 1);
		assert_eq!(report.missing.mesh_ids, vec!["rbxassetid://8888"]);
		assert_eq!(report.textures.unique, 2);
		assert_eq!(report.textures.loaded, 1);
		assert_eq!(report.textures.missing, 1);
		assert_eq!(report.textures.missing_references, 1);
		assert!(report.textures.file_bytes_partial);
		assert_eq!(report.missing.texture_ids, vec!["rbxassetid://9999"]);
		assert!(report.missing.uncounted_bytes.as_deref().is_some_and(|s| s.contains("1 missing meshes") && s.contains("1 missing textures")));
		assert_eq!(report.textures.sources.upload.count, 1);
		let line = summary_line(&report, false);
		assert!(line.contains("PARTIAL upper-bound estimate"), "{line}");
		assert!(line.contains("1 missing — bytes uncounted"), "{line}");
		assert!(line.contains("1 uploads"), "{line}");
		assert!(line.contains("PARTIAL total est GPU upper bound"), "{line}");
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[test]
	fn normal_map_upload_is_priced_as_bc3_not_bc1() {
		let dir = std::env::temp_dir().join(format!("r-object-memory-normal-test-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();

		let color_png = dir.join("color64.png");
		let normal_png = dir.join("normal64.png");
		write_png(&color_png, 64, 64, false);
		write_png(&normal_png, 64, 64, false);
		let uri = |p: &std::path::Path| format!("file://{}", p.to_string_lossy().replace('\\', "/"));

		let mut model = ModelBuilder::new("Norm");
		let part = model.part(&PartSpec { name: "Block".into(), ..Default::default() });
		model.child(
			part,
			InstanceBuilder::new("SurfaceAppearance")
				.with_property("ColorMap", ContentId::from(uri(&color_png)))
				.with_property("NormalMap", ContentId::from(uri(&normal_png))),
		);
		let document = model.into_document();
		let scene = crate::scene::extract::extract(&document);
		let assets = Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(dir.join("cache")) });
		let meshes = Meshes::load(&scene.parts, &assets);
		let report = measure(&scene, &meshes, &assets);

		assert_eq!(report.textures.unique, 2);
		assert_eq!(report.textures.missing, 0);
		let color = report.textures.top.iter().find(|e| e.id.contains("color64.png")).expect("color entry");
		let normal = report.textures.top.iter().find(|e| e.id.contains("normal64.png")).expect("normal entry");
		assert_eq!(color.desktop_bc_format, "bc1");
		assert_eq!(color.desktop_bc_mip_bytes, 2_744);
		assert_eq!(normal.desktop_bc_format, "bc3");
		assert_eq!(normal.desktop_bc_mip_bytes, 5_488);
		assert_eq!(report.textures.desktop_bc_mip_bytes, 2_744 + 5_488);
		let _ = std::fs::remove_dir_all(&dir);
	}

	/// Decal.ResampleMode: "Pixelated mode uses uncompressed texture assets to avoid compression artifacts. At the same resolution, these
	/// textures can use more memory than compressed textures in the default mode." A Pixelated decal's image and its PBR maps are priced
	/// as RGBA8; the same image on a Default decal as BC1.
	#[test]
	fn pixelated_decal_maps_are_priced_uncompressed() {
		let dir = std::env::temp_dir().join(format!("r-object-memory-pixelated-test-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();
		let uri = |name: &str| {
			let path = dir.join(name);
			write_png(&path, 64, 64, false);
			format!("file://{}", path.to_string_lossy().replace('\\', "/"))
		};
		let (sharp, smooth, roughness) = (uri("sharp.png"), uri("smooth.png"), uri("roughness.png"));
		let mut model = ModelBuilder::new("Pixels");
		let part = model.part(&PartSpec { name: "Block".into(), ..Default::default() });
		model.child(part, InstanceBuilder::new("Decal").with_property("Texture", ContentId::from(sharp.as_str())).with_property("RoughnessMap", ContentId::from(roughness.as_str())).with_property("ResampleMode", Enum::from_u32(1)));
		model.child(part, InstanceBuilder::new("Decal").with_property("Texture", ContentId::from(smooth.as_str())).with_property("Face", Enum::from_u32(1)));
		let scene = crate::scene::extract::extract(&model.into_document());
		let assets = Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(dir.join("cache")) });
		let report = measure(&scene, &Meshes::load(&scene.parts, &assets), &assets);
		let entry = |name: &str| report.textures.top.iter().find(|e| e.id.contains(name)).unwrap_or_else(|| panic!("{name}: {:?}", report.textures.top.iter().map(|e| &e.id).collect::<Vec<_>>()));
		for name in ["sharp.png", "roughness.png"] {
			assert_eq!((entry(name).desktop_bc_format, entry(name).mobile_etc2_format), ("rgba8", "rgba8"), "{name}");
			assert_eq!(entry(name).desktop_bc_mip_bytes, entry(name).rgba8_mip_bytes, "{name}");
		}
		assert_eq!(entry("smooth.png").desktop_bc_format, "bc1");
		assert_eq!(entry("smooth.png").desktop_bc_mip_bytes, 2_744);
		let _ = std::fs::remove_dir_all(&dir);
	}

	/// An image a GUI shows takes its uncompressed mips twice, apart from the same image on a part; one that is not shown none.
	#[test]
	fn gui_images_are_priced_as_roblox_keeps_them() {
		let dir = std::env::temp_dir().join(format!("r-object-memory-gui-test-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();
		let uri = |name: &str| {
			let path = dir.join(name);
			write_png(&path, 64, 64, false);
			format!("file://{}", path.to_string_lossy().replace('\\', "/"))
		};
		let (shown, hidden) = (uri("shown.png"), uri("hidden.png"));
		let mut model = ModelBuilder::new("Images");
		let part = model.part(&PartSpec { name: "Block".into(), ..Default::default() });
		model.child(part, InstanceBuilder::new("Decal").with_property("Texture", ContentId::from(shown.as_str())));
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui"));
		let gui = model.child(player_gui, InstanceBuilder::new("ScreenGui"));
		let size = rbx_dom_weak::types::UDim2::new(rbx_dom_weak::types::UDim::new(0.0, 60), rbx_dom_weak::types::UDim::new(0.0, 60));
		for (image, visible) in [(&shown, true), (&shown, true), (&hidden, false)] {
			model.child(gui, InstanceBuilder::new("ImageLabel").with_property("Size", size).with_property("Visible", visible).with_property("Image", ContentId::from(image.as_str())));
		}
		let scene = crate::scene::extract::extract(&model.into_document());
		let assets = Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(dir.join("cache")) });
		let report = measure(&scene, &Meshes::load(&scene.parts, &assets), &assets);
		let mut taken: Vec<(bool, u64, u64)> = report.textures.top.iter().map(|entry| (entry.id.ends_with("(GUI)"), entry.references, entry.desktop_bc_mip_bytes)).collect();
		taken.sort();
		assert_eq!(taken, [(false, 1, 2_744), (true, 2, 2 * 21_844)]);
		let _ = std::fs::remove_dir_all(&dir);
	}

	#[test]
	fn sky_excludes_default_roblox_textures_and_counts_custom_sky_textures() {
		let dir = std::env::temp_dir().join(format!("r-object-memory-sky-test-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();

		let custom_face = dir.join("custom_sky.png");
		let custom_bytes = write_png(&custom_face, 32, 32, false);
		let custom_uri = format!("file://{}", custom_face.to_string_lossy().replace('\\', "/"));

		let mut dom = rbx_dom_weak::WeakDom::new(InstanceBuilder::new("DataModel"));
		let root = dom.root_ref();
		let lighting = dom.insert(root, InstanceBuilder::new("Lighting"));
		dom.insert(
			lighting,
			InstanceBuilder::new("Sky")
				.with_property("SkyboxBk", ContentId::from(custom_uri.as_str()))
				.with_property("SkyboxDn", ContentId::from("rbxasset://textures/sky/sky512_dn.tex"))
				.with_property("SkyboxFt", ContentId::from("rbxasset://textures/sky/sky512_ft.tex"))
				.with_property("SkyboxLf", ContentId::from("rbxasset://textures/sky/sky512_lf.tex"))
				.with_property("SkyboxRt", ContentId::from("rbxasset://textures/sky/sky512_rt.tex"))
				.with_property("SkyboxUp", ContentId::from("rbxasset://textures/sky/sky512_up.tex"))
				.with_property("SunTextureId", ContentId::from("rbxasset://sky/sun.jpg"))
				.with_property("MoonTextureId", ContentId::from("rbxasset://sky/moon.jpg")),
		);
		let document = crate::scene::load::Document::new(dom);
		let scene = crate::scene::extract::extract(&document);
		let assets = Assets::new(r_object_assets::AssetConfig { offline: true, ..r_object_assets::AssetConfig::new(dir.join("cache")) });
		let meshes = Meshes::load(&scene.parts, &assets);
		let report = measure(&scene, &meshes, &assets);

		assert_eq!(report.textures.unique, 1, "only custom sky face should be counted: {:?}", report.textures.top);
		assert_eq!(report.textures.loaded, 1);
		assert_eq!(report.textures.missing, 0);
		assert_eq!(report.textures.file_bytes, custom_bytes);
		assert!(report.textures.top[0].id.contains("custom_sky.png"));
		let _ = std::fs::remove_dir_all(&dir);
	}
