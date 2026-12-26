//! Shader folders (`R_OBJECT_SHADER_DIR`): WGSL edits drawn without a build. `r-object shaders <folder>` writes the
//! build's shaders and `base.txt`, a line `<hash> <name>` for each; the edits are made there. Every device checks the
//! folder against its build's shaders before it starts ([`checked`]) and refuses one made from other shaders: its
//! copies of the shaders the build has changed since would draw in place of the build's, and a file the build no
//! longer reads would draw nothing, so a comparison against the build would show an edit's effect mixed with older
//! code, or no effect at all (2026-12-19: a variant made from shaders a few commits old showed "no effect").

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{Context, Result};

/// Every shader the build holds, under the name a shader folder holds it by (render::pipelines `shader_source`).
pub const SHADERS: &[(&str, &str)] = &[
	("ao.wgsl", include_str!("../../shaders/ao.wgsl")),
	("beam.wgsl", include_str!("../../shaders/beam.wgsl")),
	("bloom.wgsl", include_str!("../../shaders/bloom.wgsl")),
	("clouds.wgsl", include_str!("../../shaders/clouds.wgsl")),
	("common.wgsl", include_str!("../../shaders/common.wgsl")),
	("cull_indirect.wgsl", include_str!("../../shaders/cull_indirect.wgsl")),
	("effect_occlude.wgsl", include_str!("../../shaders/effect_occlude.wgsl")),
	("field_depth.wgsl", include_str!("../../shaders/field_depth.wgsl")),
	("fullscreen.wgsl", include_str!("../../shaders/fullscreen.wgsl")),
	("gui.wgsl", include_str!("../../shaders/gui.wgsl")),
	("gui_composite.wgsl", include_str!("../../shaders/gui_composite.wgsl")),
	("gui_premultiply.wgsl", include_str!("../../shaders/gui_premultiply.wgsl")),
	("highlight_composite.wgsl", include_str!("../../shaders/highlight_composite.wgsl")),
	("ids.wgsl", include_str!("../../shaders/ids.wgsl")),
	("layers.wgsl", include_str!("../../shaders/layers.wgsl")),
	("legacy.wgsl", include_str!("../../shaders/legacy.wgsl")),
	("lights.wgsl", include_str!("../../shaders/lights.wgsl")),
	("mesh.wgsl", include_str!("../../shaders/mesh.wgsl")),
	("mesh_bindless.wgsl", include_str!("../../shaders/mesh_bindless.wgsl")),
	("mesh_bound.wgsl", include_str!("../../shaders/mesh_bound.wgsl")),
	("nv12.wgsl", include_str!("../../shaders/nv12.wgsl")),
	("opaque_share.wgsl", include_str!("../../shaders/opaque_share.wgsl")),
	("particle.wgsl", include_str!("../../shaders/particle.wgsl")),
	("point_shadow_moments.wgsl", include_str!("../../shaders/point_shadow_moments.wgsl")),
	("post.wgsl", include_str!("../../shaders/post.wgsl")),
	("resolve.wgsl", include_str!("../../shaders/resolve.wgsl")),
	("shadow.wgsl", include_str!("../../shaders/shadow.wgsl")),
	("shadow_blur.wgsl", include_str!("../../shaders/shadow_blur.wgsl")),
	("sky.wgsl", include_str!("../../shaders/sky.wgsl")),
	("sun_rays.wgsl", include_str!("../../shaders/sun_rays.wgsl")),
	("voxel_field.wgsl", include_str!("../../shaders/voxel_field.wgsl")),
	("voxel_read.wgsl", include_str!("../../shaders/voxel_read.wgsl")),
];

/// The file in a shader folder that names the build's shaders it was made from.
pub const BASE_FILE: &str = "base.txt";

/// The folder `R_OBJECT_SHADER_DIR` names, whose shaders stand in for the build's.
pub fn dir() -> Option<PathBuf> {
	std::env::var_os("R_OBJECT_SHADER_DIR").filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// A shader's hash as `base.txt` gives it.
fn hash(text: &[u8]) -> String {
	blake3::hash(text).to_hex().as_str()[..16].to_owned()
}

#[doc(hidden)]
pub fn wgsl_files(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
	let mut files = Vec::new();
	for entry in std::fs::read_dir(dir).with_context(|| format!("reading the shader folder {}", dir.display()))? {
		let entry = entry?;
		if let Ok(name) = entry.file_name().into_string()
			&& name.ends_with(".wgsl")
		{
			files.push((name, entry.path()));
		}
	}
	files.sort();
	Ok(files)
}

/// Writes `shaders` (the build's, [`SHADERS`]) into `dir` with [`BASE_FILE`] naming them. A folder that holds a `.wgsl`
/// file already is refused, so no edit is overwritten.
pub fn write(dir: &Path, shaders: &[(&str, &str)]) -> Result<()> {
	std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
	if let Some((name, _)) = wgsl_files(dir)?.first() {
		anyhow::bail!("{} holds {name} already: give a new folder, so no edit in it is overwritten", dir.display());
	}
	let mut base = String::from("# The build's shaders this folder was made from (r-object shaders): <hash> <name>\n");
	for (name, text) in shaders {
		std::fs::write(dir.join(name), text).with_context(|| format!("writing {}", dir.join(name).display()))?;
		base.push_str(&format!("{} {name}\n", hash(text.as_bytes())));
	}
	std::fs::write(dir.join(BASE_FILE), base).with_context(|| format!("writing {}", dir.join(BASE_FILE).display()))
}

/// Whether the shader folder `dir` was made from `shaders` (the build's): the files edited since, or an error naming the
/// folder, what differs and how to make it again when it has no [`BASE_FILE`], was made from other contents of a shader
/// than the build's or without one the build has (its copy would draw in place of the build's), or holds a `.wgsl` file
/// the build doesn't read (what is in it would draw nothing). A shader missing from the folder draws as the build's.
pub fn check(dir: &Path, shaders: &[(&str, &str)]) -> Result<Vec<String>> {
	let remake = |what: String| {
		anyhow::anyhow!(
			"R_OBJECT_SHADER_DIR {}: {what}. Make a folder for this build with `r-object shaders <new folder>` and carry your edits over into it \
			 (R_OBJECT_SHADER_DIR_UNCHECKED=1 draws with this one as it is)",
			dir.display()
		)
	};
	let text = match std::fs::read_to_string(dir.join(BASE_FILE)) {
		Ok(text) => text,
		Err(_) if !dir.is_dir() => anyhow::bail!("R_OBJECT_SHADER_DIR {} is not a folder", dir.display()),
		Err(_) => return Err(remake(format!("it has no {BASE_FILE}, so which build's shaders it was copied from is unknown, and a copy of older ones would draw in place of this build's"))),
	};
	let base: HashMap<&str, &str> = text.lines().filter(|line| !line.starts_with('#')).filter_map(|line| line.trim().split_once(' ').map(|(hash, name)| (name.trim(), hash))).collect();
	let files = wgsl_files(dir)?;
	let mut edited = Vec::new();
	for (name, path) in &files {
		if let Some(base) = base.get(name.as_str())
			&& *base != hash(&std::fs::read(path).with_context(|| format!("reading {}", path.display()))?)
		{
			edited.push(name.clone());
		}
	}
	let edits = if edited.is_empty() { String::from("none of its shaders is edited") } else { format!("its edits: {}", edited.join(", ")) };
	let stale: Vec<String> = shaders
		.iter()
		.filter_map(|(name, text)| match base.get(name) {
			Some(base) if *base == hash(text.as_bytes()) => None,
			Some(_) => Some(format!("{name} changed")),
			None => Some(format!("{name} is new")),
		})
		.collect();
	if !stale.is_empty() {
		return Err(remake(format!("it was made from other shaders than this build's ({}; {edits}), so its copies would draw in place of this build's", stale.join(", "))));
	}
	let unknown: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).filter(|name| !shaders.iter().any(|(known, _)| known == name)).collect();
	if !unknown.is_empty() {
		return Err(remake(format!("this build reads no {}, so what is in it would draw nothing ({edits})", unknown.join(", "))));
	}
	Ok(edited)
}

/// With `R_OBJECT_SHADER_DIR` set, [`check`] of it against the build's shaders, once a process: every device refuses to
/// start on a folder made from other shaders, and otherwise says which of its shaders are edited.
/// `R_OBJECT_SHADER_DIR_UNCHECKED=1` draws with it unchecked, and says so.
pub fn checked() -> Result<()> {
	static CHECKED: OnceLock<Result<(), String>> = OnceLock::new();
	CHECKED
		.get_or_init(|| {
			let Some(dir) = dir() else {
				return Ok(());
			};
			if std::env::var("R_OBJECT_SHADER_DIR_UNCHECKED").is_ok_and(|value| value == "1") {
				eprintln!("r-object: R_OBJECT_SHADER_DIR_UNCHECKED=1: drawing with the shaders in {} unchecked", dir.display());
				return Ok(());
			}
			let edited = check(&dir, SHADERS).map_err(|error| format!("{error:#}"))?;
			eprintln!("r-object: R_OBJECT_SHADER_DIR {}: drawing with {}", dir.display(), if edited.is_empty() { String::from("this build's shaders, none edited") } else { format!("its {}", edited.join(", ")) });
			Ok(())
		})
		.clone()
		.map_err(anyhow::Error::msg)
}

