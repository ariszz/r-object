	use super::*;
	use crate::render::fixture_state::FixtureState;

	/// The table holds every shader in the crate's shaders folder, so a new one can't be left out of `r-object shaders` and
	/// the check.
	#[test]
	fn every_shader_file_is_in_the_table() {
		let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../r-object/shaders");
		let files: Vec<String> = wgsl_files(&folder).unwrap().into_iter().map(|(name, _)| name).collect();
		let listed: Vec<String> = SHADERS.iter().map(|(name, _)| name.to_string()).collect();
		assert_eq!(listed, files);
	}

	/// A shader reads a multisampled depth as `texture_multisampled_2d<f32>`: a Mali-G71's driver fails to make a pipeline
	/// that declares `texture_depth_multisampled_2d`.
	#[test]
	fn no_shader_declares_a_multisampled_depth_texture() {
		for (name, source) in SHADERS {
			let declared = source.lines().any(|line| line.split("//").next().unwrap().contains("texture_depth_multisampled_2d"));
			assert!(!declared, "{name} declares texture_depth_multisampled_2d: read it as texture_multisampled_2d<f32>");
		}
	}

	/// A folder made for the build passes and names its edits; one made from other shaders (a shader changed or new since),
	/// one with no base.txt, and one holding a file the build doesn't read are refused, each naming the folder, what
	/// differs and how to make it again.
	#[test]
	fn a_shader_folder_made_from_other_shaders_is_refused() {
		let fixture = FixtureState::new("shader-folder");
		let root = fixture.path();
		let old: &[(&str, &str)] = &[("mesh.wgsl", "const A: f32 = 1.0;"), ("sky.wgsl", "const B: f32 = 2.0;")];
		let folder = root.join("made");
		write(&folder, old).unwrap();
		assert!(write(&folder, old).unwrap_err().to_string().contains("holds mesh.wgsl already"), "an existing folder is never overwritten");
		assert_eq!(check(&folder, old).unwrap(), Vec::<String>::new());
		std::fs::write(folder.join("mesh.wgsl"), "const A: f32 = 0.5;").unwrap();
		assert_eq!(check(&folder, old).unwrap(), vec!["mesh.wgsl".to_string()]);
		std::fs::remove_file(folder.join("sky.wgsl")).unwrap();
		assert_eq!(check(&folder, old).unwrap(), vec!["mesh.wgsl".to_string()], "a shader left out draws as the build's");

		// the build's sky changed and it gained a shader since the folder was made
		let build: &[(&str, &str)] = &[("clouds.wgsl", "const C: f32 = 3.0;"), ("mesh.wgsl", "const A: f32 = 1.0;"), ("sky.wgsl", "const B: f32 = 2.5;")];
		let error = check(&folder, build).unwrap_err().to_string();
		for said in [folder.display().to_string().as_str(), "made from other shaders", "clouds.wgsl is new", "sky.wgsl changed", "its edits: mesh.wgsl", "r-object shaders <new folder>", "R_OBJECT_SHADER_DIR_UNCHECKED=1"] {
			assert!(error.contains(said), "{said:?} in {error}");
		}
		assert!(!error.contains("mesh.wgsl changed"), "the folder's own edit is no change of the build's: {error}");

		// a file the build doesn't read
		let renamed = root.join("renamed");
		write(&renamed, old).unwrap();
		std::fs::rename(renamed.join("sky.wgsl"), renamed.join("skybox.wgsl")).unwrap();
		let error = check(&renamed, old).unwrap_err().to_string();
		assert!(error.contains("reads no skybox.wgsl") && error.contains("r-object shaders <new folder>"), "{error}");

		// a copy made by hand, with no base.txt
		let copied = root.join("copied");
		std::fs::create_dir_all(&copied).unwrap();
		std::fs::write(copied.join("mesh.wgsl"), "const A: f32 = 1.0;").unwrap();
		let error = check(&copied, old).unwrap_err().to_string();
		assert!(error.contains("has no base.txt") && error.contains(copied.display().to_string().as_str()) && error.contains("r-object shaders <new folder>"), "{error}");
		assert!(check(&root.join("missing"), old).unwrap_err().to_string().contains("is not a folder"));
	}
