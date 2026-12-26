//! Studio parity harness: the dedicated capture Studio, model upload, viewport capture.
//!
//! Captures only ever run in the Studio that has r-object's own capture place open
//! ([`place::place_name`]); every other Studio is left alone. One process at a time drives a
//! capture Studio: [`CaptureStudio`] holds an exclusive lock on `<state dir>/studio/<place>.lock`
//! (other agents wait for it).

#[cfg(windows)]
pub mod calibrate {
    pub use r_object_calibrate::studio::calibrate::*;
    #[doc(hidden)]
    pub mod attacks;
    pub mod exposure;
    pub mod guis {
        pub use r_object_calibrate::studio::calibrate::guis::*;
        #[doc(hidden)]
        pub mod in_compare;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::camera::CameraSpec;
        #[allow(unused_imports)]
        pub(crate) use r_object_calibrate_scenes::studio::calibrate::in_calibrate_scenes::{Experiment, Run};
    }
    #[doc(hidden)]
    pub mod in_compare;
    pub mod particles {
        pub use r_object_calibrate_scenes::studio::calibrate::particles::*;
        #[doc(hidden)]
        pub mod in_compare;
        pub use crate::studio::calibrate::particles::in_compare::{particle_model, particle_view};
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::camera::CameraSpec;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::environment::Environment;
        #[allow(unused_imports)]
        pub(crate) use r_object_calibrate_scenes::studio::calibrate::in_calibrate_scenes::{Experiment, Run, dark};
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::build::PartSpec;
    }
    #[doc(hidden)]
    pub mod sweep;
    pub mod timeline {
        pub use r_object_calibrate_scenes::studio::calibrate::timeline::*;
        #[doc(hidden)]
        pub mod in_compare;
        pub(crate) use crate::studio::calibrate::timeline::in_compare::capture;
        pub use crate::studio::calibrate::timeline::in_compare::scene;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::render::camera::Camera;
        #[allow(unused_imports)]
        pub(crate) use r_object_scene::scene::load::Document;
        #[allow(unused_imports)]
        pub(crate) use anyhow::bail;
    }
    pub(crate) use crate::studio::calibrate::in_compare::project;
    pub use crate::studio::calibrate::in_compare::{run, experiment, cap_terms};
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::render::camera::CameraSpec;
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::scene::environment::Environment;
    #[allow(unused_imports)]
    pub(crate) use r_object_scene::scene::build::PartSpec;
    #[allow(unused_imports)]
    pub(crate) use anyhow::bail;
    #[allow(unused_imports)]
    pub(crate) use r_object_calibrate_scenes::studio::calibrate::in_calibrate_scenes::{captured_view, dark, from_document};
    #[allow(unused_imports)]
    pub(crate) use crate::{output, scene};
}
#[cfg(windows)]
pub mod capture;
pub mod compare;
#[cfg(windows)]
pub mod control;
#[cfg(windows)]
pub mod evidence;
pub mod export;
pub mod mcp;
pub mod place;

use anyhow::{Context, Result, anyhow, bail};

use mcp::Mcp;

/// The Studio running r-object's capture place.
pub struct CaptureStudio {
	pub mcp: Mcp,
	pub id: String,
	pub name: String,
	/// Whether [`CaptureStudio::set_capture_quality`] or a capture session changed Studio's quality and level of detail
	/// settings: put back when this value drops.
	restore_settings: bool,
	#[cfg(windows)]
	control: Option<control::Check>,
	/// Held while this value lives: the capture Studio serves one process at a time.
	_lock: std::fs::File,
}

impl CaptureStudio {
	pub fn connect() -> Result<Self> {
		let lock = lock_capture_studio()?;
		let mut mcp = Mcp::connect()?;
		let studio = mcp.find_studio(&place::place_file_name()).context("the capture Studio is not open (run `r-object studio open`)")?;
		Ok(Self {
			mcp,
			id: studio.id,
			name: studio.name.unwrap_or_default(),
			restore_settings: false,
			#[cfg(windows)]
			control: None,
			_lock: lock,
		})
	}

	/// Sets the quality Studio captures at ([`compare::capture_quality`]: edit quality 21 at full detail, or as a game
	/// draws at `lod`'s), fails unless Studio reads it back ([`compare::check_quality`]), and puts the settings
	/// before back ([`compare::SETTINGS_BACK`]) when this value drops, after an error too. Studio keeps them
	/// for every place it opens, and its default, Automatic, draws lower than r-object. Returns what Studio read back.
	pub fn set_capture_quality(&mut self, lod: Option<crate::lod::Lod>) -> Result<String> {
		let (code, quality) = compare::capture_quality(lod);
		self.restore_settings = true;
		let read = self.luau(&code).context("setting the capture Studio's quality")?;
		compare::check_quality(&read, quality)?;
		Ok(read)
	}

	pub fn luau(&mut self, code: &str) -> Result<String> {
		self.mcp.run_luau(&self.id, code)
	}

	/// The viewport's logical size (`Camera.ViewportSize`).
	pub fn viewport(&mut self) -> Result<(f32, f32)> {
		let text = self.luau("local v = workspace.CurrentCamera.ViewportSize return tostring(v.X) .. ',' .. tostring(v.Y)")?;
		let (x, y) = text.trim().split_once(',').context("viewport size")?;
		Ok((x.trim().parse()?, y.trim().parse()?))
	}

	#[cfg(windows)]
	pub fn window(&self) -> Result<capture::WindowInfo> {
		let title = place::place_file_name();
		let mut windows = capture::find_studio_windows(&title);
		match windows.len() {
			0 => bail!("no visible Studio window with {title} in its title"),
			1 => Ok(windows.remove(0)),
			count => bail!("{count} Studio windows have {title} in their title"),
		}
	}

	/// Captures the 3D viewport (physical pixels).
	#[cfg(windows)]
	pub fn capture_viewport(&mut self) -> Result<(u32, u32, Vec<u8>)> {
		let window = self.window()?;
		if capture::is_minimized(window.hwnd) {
			bail!("the capture Studio is minimized; restore its window");
		}
		let (width, height) = self.viewport()?;
		let scale = window.dpi as f32 / 96.0;
		let (physical_width, physical_height) = ((width * scale).round() as i32, (height * scale).round() as i32);
		let viewport = capture::find_viewport(window.hwnd, physical_width, physical_height).ok_or_else(|| {
			let sizes: Vec<String> = capture::children(window.hwnd).iter().filter(|child| child.visible && child.width >= 200 && child.height >= 200).map(|child| format!("{}x{} {}", child.width, child.height, child.class)).collect();
			anyhow!("no viewport child of {physical_width}x{physical_height} (children: {})", sizes.join(", "))
		})?;
		capture::capture(viewport.hwnd)
	}
}

impl Drop for CaptureStudio {
	fn drop(&mut self) {
		if self.restore_settings
			&& let Err(error) = self.luau(compare::SETTINGS_BACK)
		{
			eprintln!("r-object: putting back the capture Studio's quality and level of detail: {error:#}");
		}
	}
}

/// Waits for exclusive use of the capture Studio (a lock file per capture place).
fn lock_capture_studio() -> Result<std::fs::File> {
	let dir = crate::output::state_dir().join("studio");
	std::fs::create_dir_all(&dir)?;
	let path = dir.join(format!("{}.lock", place::place_name()));
	let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path).with_context(|| format!("opening {}", path.display()))?;
	if file.try_lock().is_err() {
		eprintln!("r-object: waiting for the capture Studio ({} is held by another process)", path.display());
		file.lock().with_context(|| format!("locking {}", path.display()))?;
	}
	Ok(file)
}

/// RobloxStudioBeta.exe of the newest installed Studio version.
pub fn studio_executable() -> Option<std::path::PathBuf> {
	let versions = std::path::Path::new(&std::env::var_os("LOCALAPPDATA")?).join("Roblox").join("Versions");
	let mut candidates: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(versions)
		.ok()?
		.filter_map(|entry| entry.ok())
		.map(|entry| entry.path().join("RobloxStudioBeta.exe"))
		.filter(|path| path.is_file())
		.map(|path| (std::fs::metadata(&path).and_then(|meta| meta.modified()).unwrap_or(std::time::UNIX_EPOCH), path))
		.collect();
	candidates.sort();
	candidates.pop().map(|(_, path)| path)
}
