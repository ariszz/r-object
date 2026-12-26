//! One editable document behind the offline `r-object scene` command (docs/scene.md).

use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use rbx_dom_weak::types::Ref;
use rbx_dom_weak::{InstanceBuilder, WeakDom};
use serde::Deserialize;
use serde_json::{Value, json};

use super::extract;
use super::load::{self, Document};
use crate::render::{Background, Renderer, gpu::Gpu};
use crate::{job, output};

mod property;

#[doc(hidden)]
pub const MAX_LINE: usize = 64 * 1024;
const MAX_FILE: u64 = 32 * 1024 * 1024;
const MAX_INSTANCES: usize = 16_384;
#[doc(hidden)]
pub const MAX_DEPTH: usize = 64;
const MODEL_EXTENSIONS: &[&str] = &["rbxm", "rbxmx", "rbxl", "rbxlx"];

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
	Create {
		class: String,
		name: Option<String>,
		parent: Option<u32>,
	},
	Set {
		id: u32,
		property: String,
		value: Value,
	},
	Get {
		id: u32,
		property: String,
	},
	Find {
		name: String,
	},
	Load {
		file: String,
	},
	Save {
		file: String,
	},
	Render {
		file: String,
		width: u32,
		height: u32,
		view: Option<String>,
	},
	Pick {
		x: u32,
		y: u32,
	},
}

// A compact range per document. A load starts after the last issued id so an old
// handle cannot silently name a different object, even on reloading the same file.
#[doc(hidden)]
pub struct Objects {
	#[doc(hidden)]
	pub document: Document,
	first: u32,
	refs: Vec<Ref>,
	ids: HashMap<Ref, u32>,
}

impl Objects {
	fn new(document: Document, first: u32) -> Result<Self> {
		let mut objects = Self { document, first, refs: Vec::new(), ids: HashMap::new() };
		let mut stack = vec![(objects.document.dom.root_ref(), 0)];
		while let Some((parent, depth)) = stack.pop() {
			if depth > 0 {
				objects.check_room(depth)?;
				objects.register(parent);
			}
			let instance = objects.document.dom.get_by_ref(parent).context("missing instance")?;
			stack.extend(instance.children().iter().rev().map(|&child| (child, depth + 1)));
		}
		Ok(objects)
	}

	fn check_room(&self, depth: usize) -> Result<()> {
		ensure!(depth <= MAX_DEPTH, "instance tree too deep");
		ensure!(self.refs.len() < MAX_INSTANCES, "too many instances");
		ensure!(self.next() < u32::MAX, "out of ids");
		Ok(())
	}

	fn next(&self) -> u32 {
		self.first + self.refs.len() as u32
	}

	fn register(&mut self, referent: Ref) -> u32 {
		let id = self.next();
		self.ids.insert(referent, id);
		self.refs.push(referent);
		id
	}

	fn lookup(&self, id: u32) -> Result<Ref> {
		id.checked_sub(self.first).and_then(|index| self.refs.get(index as usize)).copied().context("unknown instance id")
	}

	fn create(&mut self, class: &str, name: Option<String>, parent: Option<u32>) -> Result<u32> {
		ensure!(matches!(class, "Folder" | "Model" | "Part" | "WedgePart" | "CornerWedgePart" | "PointLight" | "SpotLight" | "SurfaceLight"), "unsupported class");
		let name = name.unwrap_or_else(|| class.to_owned());
		property::check_name(&name)?;
		let dom = &self.document.dom;
		let root = if self.document.is_place {
			dom.root().children().iter().rev().copied().find(|&r| dom.get_by_ref(r).is_some_and(|i| i.class == "Workspace")).context("missing Workspace")?
		} else {
			dom.root_ref()
		};
		let parent = match parent {
			Some(id) => self.lookup(id)?,
			None => root,
		};
		let mut depth = 1;
		let mut ancestor = parent;
		while ancestor != dom.root_ref() {
			depth += 1;
			ancestor = dom.get_by_ref(ancestor).context("missing parent")?.parent();
		}
		self.check_room(depth)?;
		let referent = self.document.dom.insert(parent, InstanceBuilder::new(class).with_name(name));
		if parent == root {
			self.document.roots.push(referent);
		}
		Ok(self.register(referent))
	}
}

struct Picks {
	width: u32,
	height: u32,
	pixels: Vec<u32>,
	// The renderer numbers parts, not paths. Two identically named siblings
	// can cover different pixels, and a part can disappear between frames.
	parts: Vec<Option<u32>>,
}

#[doc(hidden)]
pub struct Session {
	#[doc(hidden)]
	pub directory: PathBuf,
	#[doc(hidden)]
	pub objects: Objects,
	#[doc(hidden)]
	pub renderer: Option<Renderer>,
	picks: Option<Picks>,
}

impl Session {
	#[doc(hidden)]
	pub fn new(directory: PathBuf) -> Result<Self> {
		let document = Document::new(WeakDom::new(InstanceBuilder::new("DataModel")));
		Ok(Self { directory, objects: Objects::new(document, 1)?, renderer: None, picks: None })
	}

	fn request(&mut self, request: Request) -> Result<Value> {
		let objects = &mut self.objects;
		match request {
			Request::Create { class, name, parent } => {
				let id = objects.create(&class, name, parent)?;
				self.picks = None;
				Ok(json!({"id": id}))
			}
			Request::Set { id, property, value } => {
				let referent = objects.lookup(id)?;
				let instance = objects.document.dom.get_by_ref_mut(referent).context("missing instance")?;
				property::set(instance, &property, value)?;
				self.picks = None;
				Ok(Value::Null)
			}
			Request::Get { id, property } => {
				let instance = objects.document.dom.get_by_ref(objects.lookup(id)?).context("missing instance")?;
				let value = match property.as_str() {
					"Parent" => json!(objects.ids.get(&instance.parent())),
					"ClassName" => json!(instance.class.as_str()),
					"Name" => json!(instance.name),
					_ => property::get(instance, &property)?,
				};
				Ok(json!({"value": value}))
			}
			Request::Find { name } => {
				let ids: Vec<_> = objects.refs.iter().filter(|&&r| objects.document.dom.get_by_ref(r).is_some_and(|i| i.name == name)).map(|r| objects.ids[r]).collect();
				Ok(json!({"ids": ids}))
			}
			Request::Load { file } => {
				let path = local_file(&self.directory, &file, MODEL_EXTENSIONS)?;
				let mut bytes = Vec::new();
				std::fs::File::open(path)?.take(MAX_FILE + 1).read_to_end(&mut bytes)?;
				ensure!(bytes.len() as u64 <= MAX_FILE, "file too large");
				ensure!(!r_object_archive::is_archive(&bytes), "expected a model or place");
				let document = std::panic::catch_unwind(|| load::read_bytes(&bytes)).map_err(|_| anyhow::anyhow!("model reader failed"))??;
				let loaded = Objects::new(document, objects.next())?;
				let count = loaded.refs.len();
				self.objects = loaded;
				self.picks = None;
				Ok(json!({"count": count}))
			}
			Request::Save { file } => {
				let path = local_file(&self.directory, &file, MODEL_EXTENSIONS)?;
				let dom = &objects.document.dom;
				let roots = dom.root().children();
				let mut bytes = Vec::new();
				if file.ends_with('x') {
					rbx_xml::to_writer(&mut bytes, dom, roots, rbx_xml::EncodeOptions::new().property_behavior(rbx_xml::EncodePropertyBehavior::WriteUnknown))
						.map_err(|error| anyhow::anyhow!("writing XML: {error}"))?;
				} else {
					rbx_binary::to_writer(&mut bytes, dom, roots).map_err(|error| anyhow::anyhow!("writing binary model: {error}"))?;
				}
				ensure!(bytes.len() as u64 <= MAX_FILE, "file too large");
				output::write_atomic(&path, &bytes)?;
				Ok(Value::Null)
			}
			Request::Render { file, width, height, view } => {
				let path = local_file(&self.directory, &file, &["png"])?;
				self.render(&path, width, height, view.as_deref().unwrap_or("default"))?;
				Ok(Value::Null)
			}
			Request::Pick { x, y } => {
				let picks = self.picks.as_ref().context("render the scene first")?;
				ensure!(x < picks.width && y < picks.height, "pixel outside the image");
				let part = picks.pixels[(y * picks.width + x) as usize];
				let id = part.checked_sub(1).and_then(|index| picks.parts.get(index as usize)).copied().flatten();
				Ok(json!({"id": id}))
			}
		}
	}

	fn render(&mut self, path: &Path, width: u32, height: u32, view: &str) -> Result<()> {
		ensure!((1..=2048).contains(&width) && (1..=2048).contains(&height), "width and height must be 1..2048");
		// One fixed preset only. In particular, never expand turntable:N from a request.
		ensure!(matches!(view, "default" | "front" | "back" | "left" | "right" | "top" | "bottom" | "iso"), "unknown view");
		let mut view = job::preset_views(view, width, height, Background::Sky, None)?.remove(0).view;
		view.ids = true;
		let scene = extract::extract(&self.objects.document);
		ensure!(scene.guis.is_empty(), "scene rendering does not run the external GUI renderer");
		if self.renderer.is_none() {
			let assets = r_object_assets::Assets::new(output::asset_config(output::state_dir(), true));
			self.renderer = Some(Renderer::new(Arc::new(Gpu::new()?), assets)?);
		}
		let renderer = self.renderer.as_ref().unwrap();
		let (mut images, _) = renderer.render(&scene, &[view])?;
		let image = images.pop().context("no image")?;
		let pixels = image.ids.context("no part ids")?;
		let parts = scene.parts.iter().map(|part| part.referent.and_then(|r| self.objects.ids.get(&r).copied())).collect();
		output::write_png(path, width, height, &image.rgba, true)?;
		self.picks = Some(Picks { width, height, pixels, parts });
		Ok(())
	}

	#[doc(hidden)]
	pub fn run(&mut self, mut input: impl BufRead, mut output: impl Write) -> Result<()> {
		let mut line = Vec::new();
		loop {
			line.clear();
			if input.by_ref().take(MAX_LINE as u64 + 1).read_until(b'\n', &mut line)? == 0 {
				return Ok(());
			}
			let result = if line.len() > MAX_LINE {
				if !line.ends_with(b"\n") {
					input.skip_until(b'\n')?;
				}
				Err(anyhow::anyhow!("request too long"))
			} else {
				serde_json::from_slice(&line).map_err(anyhow::Error::from).and_then(|request| self.request(request))
			};
			let reply = match result {
				Ok(value) => json!({"ok": value}),
				Err(error) => json!({"error": format!("{error:#}")}),
			};
			serde_json::to_writer(&mut output, &reply)?;
			output.write_all(b"\n")?;
			output.flush()?;
		}
	}
}

// A request names a file in the caller's directory. No URL, device, alternate
// stream, directory creation or traversal through a link.
fn local_file(directory: &Path, name: &str, extensions: &[&str]) -> Result<PathBuf> {
	ensure!(
		!name.contains(['/', '\\', ':', '\0']) && Path::new(name).extension().and_then(|s| s.to_str()).is_some_and(|ext| extensions.contains(&ext)),
		"expected a local file name with a supported extension"
	);
	let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
	let port = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
	let numbered = port.is_some_and(|suffix| suffix.chars().count() == 1 && suffix.starts_with(char::is_numeric));
	ensure!(!matches!(stem.as_str(), "AUX" | "CON" | "PRN" | "NUL" | "CONIN$" | "CONOUT$") && !numbered, "reserved file name");
	let path = directory.join(name);
	match std::fs::symlink_metadata(&path) {
		Ok(metadata) => ensure!(metadata.is_file(), "expected a regular file"),
		Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
		Err(error) => return Err(error.into()),
	}
	Ok(path)
}

/// Answers one JSON line at a time until EOF. Editing needs no graphics device.
pub fn serve() -> Result<()> {
	Session::new(std::env::current_dir()?)?.run(std::io::stdin().lock(), std::io::stdout().lock())
}
