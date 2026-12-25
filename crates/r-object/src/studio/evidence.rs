//! Capture evidence travels with the pixels. A render made today from an older capture
//! has its own date and backend, and never changes the history of the capture.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::compare::{self, CaptureSession};
use super::control::Check;
use crate::output;
use crate::render::{Renderer, ViewRequest, camera::Camera};

pub(super) fn digest(bytes: &[u8]) -> String {
	blake3::hash(bytes).to_hex().to_string()
}

pub(super) fn now() -> Result<u64> {
	Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis().try_into()?)
}

pub(super) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
	Ok(serde_json::from_slice(&fs::read(path)?)?)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Original {
	captured_unix_ms: u64,
	build: String,
	control: Check,
	config: String,
	request: String,
	rgba: String,
	companion: Option<String>,
}

fn configuration(check: &Check) -> Result<String> {
	Ok(digest(&serde_json::to_vec(&(&check.settings, &check.reference))?))
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
enum Source {
	Live,
	Cache,
	OfflineCache,
	Rerender,
}

/// One offline session must not mix a checked configuration and legacy captures in either order.
pub(super) enum Replay {
	Unselected,
	Legacy,
	Checked(String),
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
	source: Source,
	original_drift: String,
	original: Option<Original>,
	// None offline, even if the original control passed.
	current_control: Option<Check>,
	used_unix_ms: u64,
	render: Render,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Render {
	build: String,
	backend: String,
	device_type: String,
	vendor: u32,
	device: u32,
	requested_msaa: u32,
	gui_scale: f32,
}

pub(super) struct Picture {
	pub rgba: Vec<u8>,
	pub companion: Option<Vec<u8>>,
	pub attempts: u32,
	pub origin: Origin,
}

pub(super) struct Origin {
	source: Source,
	original: Option<Original>,
	current: Option<Check>,
}

impl Origin {
	pub fn report(&self, renderer: &Renderer, view: &ViewRequest) -> Result<Evidence> {
		let adapter = &renderer.gpu.adapter_info;
		Ok(Evidence {
			source: self.source,
			original_drift: self.original.as_ref().map_or_else(|| "unknown".into(), |record| record.control.verdict.clone()),
			original: self.original.clone(),
			current_control: self.current.clone(),
			used_unix_ms: now()?,
			render: Render {
				build: crate::service::build_id(),
				backend: format!("{:?}", adapter.backend),
				device_type: format!("{:?}", adapter.device_type),
				vendor: adapter.vendor,
				device: adapter.device,
				requested_msaa: view.msaa,
				gui_scale: view.gui_scale.filter(|scale| *scale > 0.0).unwrap_or(view.height as f32 / crate::render::guis::REFERENCE_HEIGHT),
			},
		})
	}

	/// Keep the run's source record separate from the report of this render. Never write a
	/// rerender's guessed settings back to the original, including legacy directories.
	pub fn save(&self, directory: &Path) -> Result<()> {
		if !matches!(self.source, Source::Rerender) {
			output::write_json_atomic(&directory.join("capture.json"), &self.original, true)?;
		}
		Ok(())
	}
}

impl CaptureSession<'_> {
	/// Independent of the Studio identity so a saved calibration can verify its inputs even
	/// without R_OBJECT_CAPTURE_OFFLINE. The original cache lookup still uses the old key too.
	fn request(&self, camera: &Camera) -> Result<String> {
		Ok(digest(&serde_json::to_vec(&(self.recipe, self.width, self.height, compare::camera_script(camera)))?))
	}

	pub(super) fn verify_settings(&mut self) -> Result<()> {
		if let Some(studio) = self.studio.as_deref_mut() {
			let check = studio.checked(self.lod)?;
			ensure!(check.settings.identity() == self.identity && check.settings.viewport == (self.width, self.height), "session differs from the control");
			self.gui_scale = Some(check.settings.gui_scale());
		}
		Ok(())
	}

	fn current(&self) -> Option<&Check> {
		self.studio.as_ref()?.control.as_ref()
	}

	fn config(&self) -> Result<Option<String>> {
		if let Some(check) = self.current() {
			return configuration(check).map(Some);
		}
		if let Replay::Checked(config) = &self.replay {
			return Ok(Some(config.clone()));
		}
		let value = std::env::var("R_OBJECT_CAPTURE_CONFIG").ok();
		if let Some(id) = &value {
			ensure!(id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit()), "R_OBJECT_CAPTURE_CONFIG needs a configuration digest");
		}
		Ok(value)
	}

	pub(super) fn new_origin(&mut self, camera: &Camera, rgba: &[u8], companion: Option<&[u8]>) -> Result<Origin> {
		self.verify_settings()?;
		let control = self.current().context("missing live control")?.clone();
		let original = Original {
			captured_unix_ms: now()?,
			build: crate::service::build_id(),
			config: configuration(&control)?,
			control: control.clone(),
			request: self.request(camera)?,
			rgba: digest(rgba),
			companion: companion.map(digest),
		};
		Ok(Origin { source: Source::Live, original: Some(original), current: Some(control) })
	}

	fn reuse_origin(&mut self, source: Source, original: Option<Original>, camera: &Camera, rgba: &[u8], companion: Option<&[u8]>) -> Result<Origin> {
		if let Some(record) = &original {
			ensure!(!matches!(self.replay, Replay::Legacy), "cannot mix checked and legacy captures");
			let settings = &record.control.settings;
			settings.validate(self.lod)?;
			record.control.verify()?;
			ensure!(configuration(&record.control)? == record.config && record.captured_unix_ms >= record.control.checked_unix_ms, "invalid capture configuration");
			ensure!(!record.build.is_empty() && record.build.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b'+')), "invalid capture build");
			ensure!(self.identity.is_empty() || self.identity == settings.identity(), "saved Studio version or materials differ");
			if let Some(config) = self.config()? {
				ensure!(config == record.config, "saved Studio settings or control differ");
			}
			ensure!(record.request == self.request(camera)? && settings.viewport == (self.width, self.height), "saved capture is for a different scene, camera or setup");
			ensure!(record.rgba == digest(rgba) && record.companion == companion.map(digest), "image or frame record differs from capture evidence");
			self.gui_scale = Some(settings.gui_scale());
			self.materials_2022 = settings.materials == "2022";
			self.replay = Replay::Checked(record.config.clone());
		} else {
			ensure!(self.studio.is_none() && self.config()?.is_none(), "cannot verify the selected configuration of a legacy image");
			eprintln!("r-object: legacy offline image, capture settings, date and drift unknown");
			self.replay = Replay::Legacy;
		}
		Ok(Origin { source, original, current: self.current().cloned() })
	}

	pub(super) fn rerender_origin(&mut self, dir: &Path, camera: &Camera, rgba: &[u8], companion: Option<&[u8]>) -> Result<Origin> {
		let path = dir.join("capture.json");
		let record = if path.try_exists()? { read_json(&path)? } else { None };
		self.reuse_origin(Source::Rerender, record, camera, rgba, companion)
	}

	fn image(&self, path: &Path) -> Result<Vec<u8>> {
		let (width, height, rgba) = output::decode_png(path).with_context(|| format!("reading {}", path.display()))?;
		ensure!((width, height) == (self.width, self.height), "saved capture has a different viewport");
		Ok(rgba)
	}

	pub(super) fn rerender(&mut self, dir: &Path, camera: &Camera, timed: bool) -> Result<Picture> {
		let rgba = self.image(&dir.join("studio.png"))?;
		let companion = timed.then(|| fs::read(dir.join("studio.json"))).transpose()?;
		let origin = self.rerender_origin(dir, camera, &rgba, companion.as_deref())?;
		Ok(Picture { rgba, companion, origin, attempts: 0 })
	}

	pub(super) fn lookup(&mut self, camera: &Camera, timed: bool) -> Result<Option<Picture>> {
		self.verify_settings()?;
		if !self.reuse {
			return Ok(None);
		}
		let cache = Cache::new(self.cache_path(camera), &self.request(camera)?);
		let config = self.config()?;
		let (source, original, image) = match cache.find(config.as_deref())? {
			Some((original, image)) => (if self.studio.is_some() { Source::Cache } else { Source::OfflineCache }, Some(original), image),
			None if self.studio.is_some() => return Ok(None),
			None if config.is_some() => bail!("offline: no capture for the selected Studio configuration"),
			None => (Source::OfflineCache, None, cache.legacy),
		};
		let rgba = self.image(&image).context("reading cached Studio capture")?;
		let companion = timed.then(|| fs::read(image.with_extension("json"))).transpose()?;
		let origin = self.reuse_origin(source, original, camera, &rgba, companion.as_deref())?;
		self.reused += 1;
		Ok(Some(Picture { rgba, companion, attempts: 0, origin }))
	}

	pub(super) fn store(&mut self, camera: &Camera, rgba: Vec<u8>, attempts: u32, companion: Option<Vec<u8>>) -> Result<Picture> {
		let origin = self.new_origin(camera, &rgba, companion.as_deref())?;
		let original = origin.original.as_ref().context("missing capture evidence")?;
		let cache = Cache::new(self.cache_path(camera), &original.request);
		cache.save(original, &rgba, companion.as_deref())?;
		Ok(Picture { rgba, companion, attempts, origin })
	}
}

/// One pointer per configuration. Recapture publishes it last, retaining every earlier
/// record, PNG and timeline, including the flat cache that predates evidence.
struct Cache {
	legacy: PathBuf,
	dir: PathBuf,
}

impl Cache {
	fn new(legacy: PathBuf, request: &str) -> Self {
		let dir = legacy.with_file_name("checked").join(legacy.file_stem().unwrap_or_default()).join(request);
		Self { legacy, dir }
	}

	fn save(&self, original: &Original, rgba: &[u8], companion: Option<&[u8]>) -> Result<()> {
		let id = digest(&serde_json::to_vec(original)?);
		let (width, height) = original.control.settings.viewport;
		output::write_png(&self.dir.join(format!("{id}.png")), width, height, rgba, true)?;
		if let Some(bytes) = companion {
			output::write_atomic(&self.dir.join(format!("{id}.json")), bytes)?;
		}
		output::write_json_atomic(&self.dir.join(format!("{id}.capture")), original, true)?;
		output::write_atomic(&self.dir.join(format!("{}.latest", original.config)), id.as_bytes())
	}

	fn find(&self, config: Option<&str>) -> Result<Option<(Original, PathBuf)>> {
		if !self.dir.try_exists()? {
			return Ok(None);
		}
		let path = if let Some(config) = config {
			let path = self.dir.join(format!("{config}.latest"));
			if !path.try_exists()? {
				return Ok(None);
			}
			path
		} else {
			let mut candidates = Vec::new();
			for entry in fs::read_dir(&self.dir)? {
				let path = entry?.path();
				if path.extension().is_some_and(|ext| ext == "latest") {
					candidates.push(path);
				}
			}
			if candidates.len() != 1 {
				bail!("offline: expected one Studio configuration, found {}. Select a saved config digest with R_OBJECT_CAPTURE_CONFIG", candidates.len());
			}
			candidates.remove(0)
		};
		let id = fs::read_to_string(&path)?;
		ensure!(id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit()), "invalid capture index");
		let original: Original = read_json(&self.dir.join(format!("{id}.capture")))?;
		ensure!(id == digest(&serde_json::to_vec(&original)?) && path.file_stem() == Some(original.config.as_ref()), "capture record does not match its index");
		Ok(Some((original, self.dir.join(format!("{id}.png")))))
	}
}

#[cfg(test)]
mod tests;
