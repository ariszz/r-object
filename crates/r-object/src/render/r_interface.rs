//! r-interface, the offline Roblox UI renderer, draws SurfaceGui and BillboardGui content for render::guis
//! (notes/render.md "GUIs"). The GUIs a render misses go into one atlas model per GUI scale and glyph
//! scale (SurfaceGuis are laid out at their canvas's pixels: `--glyph-scale`, render::guis): a
//! ScreenGui per GUI (keeping its ZIndexBehavior) holding a Frame the size of its canvas at whole
//! device pixels of the atlas, with the GUI's children in it. r-interface draws the atlas with a transparent
//! background, and it is cut back into one image per GUI.
//!
//! r-interface is found through `R_OBJECT_R_INTERFACE`, then `R_INTERFACE_HOME` (each a checkout directory or its `cli/r-interface.mjs`),
//! then beside this checkout (`../r-interface`), then an `r-interface` / `r-interface.mjs` on `PATH` that is inside a checkout; Node through
//! `R_OBJECT_NODE`, else `node` on the PATH. Without a checkout, r-interface's release program draws ([`Installation`]):
//! the one `R_OBJECT_R_INTERFACE` names, else the first `r-interface` on `PATH`, started once a call (`r-interface render --dir`,
//! [`through_program`]: about 0.5 s a call on 2026-12-12, its start-up included) with neither Node nor a service.
//!
//! A checkout's atlas goes straight
//! to r-interface's render service (`r-interface serve`, the same engine arguments `r-interface render --model` sends
//! it) once an `r-interface render` through Node has started that service and it answers as this checkout's,
//! running the current engine build: Node's start-up and r-interface.mjs's checks cost 170-870 ms a call,
//! the service's draw of an atlas 30-650 ms (2026-10-10). Each call draws into one of a few work directories kept
//! between calls, so r-interface's service finds the images it decoded for the last atlas at the same paths
//! (its decoded images are keyed by file path).

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use parking_lot::Mutex;
use rbx_dom_weak::types::{Attributes, ContentType, Enum, UDim, UDim2, Variant};
use rbx_dom_weak::{InstanceBuilder, WeakDom};

use super::gui_fit::Fit;
// (paths without Windows' verbatim prefix: r-interface.mjs runs only when Node's resolved argument equals its own
// path)
use crate::output::plain_path as plain;
use crate::scene::chrome::Timing;

/// A path as r-interface names itself by it (its cli/paths.mjs `ROOT`, the path Node loaded r-interface.mjs from: absolute,
/// `..` taken out, then symbolic links resolved). r-interface's service has its ports from that name and answers
/// `/health` with it ([`direct::ports`], `direct::owns`), so a checkout named any other way finds no
/// service and every atlas goes through Node. Windows' absolute path ([`plain`]) has no `..` already;
/// elsewhere `std::path::absolute` keeps it, and the checkout beside r-object's is found through one
/// (`<r-object>/../r-interface`).
#[doc(hidden)]
pub fn named(path: &Path) -> PathBuf {
	let path = plain(path);
	#[cfg(not(windows))]
	{
		let mut direct = PathBuf::new();
		for component in path.components() {
			match component {
				std::path::Component::CurDir => {}
				std::path::Component::ParentDir => {
					direct.pop();
				}
				other => direct.push(other),
			}
		}
		std::fs::canonicalize(&direct).unwrap_or(direct)
	}
	#[cfg(windows)]
	path
}

/// Resolves a candidate checkout directory or `.../cli/r-interface.mjs` path to its r-interface checkout root, named as
/// r-interface names itself ([`named`]).
fn checkout_root(path: &Path) -> Option<PathBuf> {
	let candidate = named(path);
	if candidate.join("cli").join("r-interface.mjs").is_file() {
		return Some(candidate);
	}
	if candidate.is_file()
		&& candidate.file_name().is_some_and(|name| name.eq_ignore_ascii_case("r-interface.mjs"))
		&& candidate.parent().is_some_and(|parent| parent.file_name().is_some_and(|name| name.eq_ignore_ascii_case("cli")))
	{
		return candidate.parent().and_then(Path::parent).map(plain);
	}
	None
}

/// Checks whether an executable or script in a `PATH` folder lives inside (or symlinks into) an r-interface
/// checkout.
fn checkout_from_path_entry(dir: &Path) -> Option<PathBuf> {
	let names: &[&str] = if cfg!(windows) { &["r-interface.mjs", "r-interface.cmd", "r-interface.bat", "r-interface.exe", "r-interface"] } else { &["r-interface", "r-interface.mjs"] };
	for name in names {
		let entry = dir.join(name);
		if !entry.is_file() {
			continue;
		}
		let resolved = std::fs::canonicalize(&entry).unwrap_or(entry);
		if let Some(root) = checkout_root(&resolved) {
			return Some(root);
		}
		for ancestor in resolved.ancestors().skip(1).take(3) {
			if let Some(root) = checkout_root(ancestor) {
				return Some(root);
			}
		}
	}
	None
}

/// An r-interface found to draw with: a source checkout, drawn with through Node and its render service, or the release
/// program alone, whose own `render` and `sequence` commands draw without either. Reads as its path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installation {
	/// The checkout's root, or the program's file.
	path: PathBuf,
	program: bool,
	/// The folder the program is started in: the job's caller's, as the r-object service runs in its state dir and a tool
	/// manager's shim picks the version it runs by the folder it is started in. None: this process's own.
	folder: Option<PathBuf>,
}

impl Installation {
	#[doc(hidden)]
	pub fn checkout(path: PathBuf) -> Self {
		Self { path, program: false, folder: None }
	}

	#[doc(hidden)]
	pub fn program(path: PathBuf, folder: Option<&Path>) -> Self {
		Self { path, program: true, folder: folder.map(plain) }
	}

	/// Whether it is the release program on its own, not a checkout.
	pub fn is_program(&self) -> bool {
		self.program
	}

	/// Its program, to be started where its caller works. It finds its credentials itself, through the env files' paths it
	/// inherits: never the API key's value.
	#[doc(hidden)]
	pub fn command(&self) -> Command {
		let mut command = Command::new(&self.path);
		r_object_assets::hide_api_key(&mut command);
		if let Some(folder) = self.folder.as_deref().filter(|folder| folder.is_dir()) {
			command.current_dir(folder);
		}
		command
	}
}

impl std::ops::Deref for Installation {
	type Target = Path;

	fn deref(&self) -> &Path {
		&self.path
	}
}

/// The folders of a `PATH`, the relative ones taken from `cwd`. Its empty segments (such as a trailing `;` / `:`) are
/// left out, so the working directory is never probed for them.
fn path_folders(paths: &std::ffi::OsStr, cwd: Option<&Path>) -> Vec<PathBuf> {
	std::env::split_paths(paths)
		.filter(|dir| !dir.as_os_str().is_empty())
		.map(|dir| match cwd {
			Some(base) if dir.is_relative() => base.join(&dir),
			_ => dir,
		})
		.collect()
}

/// The first file called `name` in the `PATH`'s folders, as r-interface looks r-object up (its native/src/viewports.rs): on
/// Windows a name without an extension is an `.exe`'s first.
fn program_on_path(name: &Path, folders: &[PathBuf]) -> Option<PathBuf> {
	let mut names = vec![name.to_path_buf()];
	if cfg!(windows) && name.extension().is_none() {
		names.insert(0, name.with_extension("exe"));
	}
	folders.iter().flat_map(|folder| names.iter().map(move |name| folder.join(name))).find(|file| file.is_file()).map(|file| plain(&file))
}

/// The program `R_OBJECT_R_INTERFACE` names: a file (from `cwd` when relative), else a bare name looked up on the `PATH`.
fn named_program(value: &Path, folders: &[PathBuf], cwd: Option<&Path>) -> Option<PathBuf> {
	// (a script outside a checkout is no program)
	if value.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("mjs")) {
		return None;
	}
	let file = cwd.map_or_else(|| value.to_path_buf(), |base| base.join(value));
	if file.is_file() {
		return Some(plain(&file));
	}
	(value.components().count() == 1).then(|| program_on_path(value, folders)).flatten()
}

#[doc(hidden)]
pub fn locate_with_diagnosed(
	r_object_r_interface: Option<std::ffi::OsString>,
	r_interface_home: Option<std::ffi::OsString>,
	checkout: Option<PathBuf>,
	path_env: Option<std::ffi::OsString>,
	cwd: Option<&Path>,
) -> std::result::Result<Option<Installation>, String> {
	let folders = path_env.map(|paths| path_folders(&paths, cwd)).unwrap_or_default();
	if let Some(value) = r_object_r_interface.filter(|value| !value.is_empty()) {
		let value = Path::new(&value);
		return match checkout_root(value) {
			Some(root) => Ok(Some(Installation::checkout(root))),
			None => match named_program(value, &folders, cwd) {
				Some(program) => Ok(Some(Installation::program(program, cwd))),
				None => Err(format!("R_OBJECT_R_INTERFACE points at {}, which is neither an r-interface program nor an r-interface checkout (expected cli/r-interface.mjs)", value.display())),
			},
		};
	}
	if let Some(value) = r_interface_home.filter(|value| !value.is_empty())
		&& let Some(root) = checkout_root(Path::new(&value))
	{
		return Ok(Some(Installation::checkout(root)));
	}
	// A checkout found without being named (beside r-object, or on the PATH) is used only once it has a native build:
	// r-interface builds its native app on first use, a long Rust build no one asked for. Name it to have that happen.
	if let Some(sibling) = checkout.map(|dir| dir.join("..").join("r-interface"))
		&& let Some(root) = checkout_root(&sibling)
	{
		if built(&root) {
			return Ok(Some(Installation::checkout(root)));
		}
		note_unbuilt(&root);
	}
	// (a checkout anywhere on the PATH before a program on its own)
	if let Some(root) = folders.iter().find_map(|dir| checkout_from_path_entry(dir)) {
		if built(&root) {
			return Ok(Some(Installation::checkout(root)));
		}
		note_unbuilt(&root);
	}
	Ok(program_on_path(Path::new(if cfg!(windows) { "r-interface.exe" } else { "r-interface" }), &folders).map(|program| Installation::program(program, cwd)))
}

/// Whether an r-interface checkout has built its native app (a manifest in its state dir, [`native_manifest`]).
fn built(root: &Path) -> bool {
	native_manifest(root).is_some()
}

/// Says once a run that an r-interface checkout was found but left out, having no native build.
fn note_unbuilt(root: &Path) {
	static NOTED: std::sync::Once = std::sync::Once::new();
	NOTED.call_once(|| {
		eprintln!(
			"r-object: not using the r-interface checkout at {}: it has no native build yet, and building it is a long Rust build. \
			 Build it there (`node tools/native-app/build.mjs`), or name it in R_OBJECT_R_INTERFACE to build it on first use.",
			root.display()
		)
	});
}

/// The r-interface to use, if there is one: the checkout or program `R_OBJECT_R_INTERFACE` names, then the checkout
/// `R_INTERFACE_HOME` names, then a sibling `../r-interface` beside an `r-object` checkout, then an `r-interface` /
/// `r-interface.mjs` on `PATH` that is inside a checkout, then the `r-interface` program on `PATH`. A sibling or `PATH`
/// checkout counts only once it has a native build ([`built`]). `folder` is the job's
/// caller's working directory, when this process works elsewhere (the service): a program is started there.
/// Returns `Err` when `R_OBJECT_R_INTERFACE` is explicitly set to a path that is neither, instead of
/// silently falling through to another installation.
pub fn locate_from(folder: Option<&Path>) -> std::result::Result<Option<Installation>, String> {
	if let Some(drawer) = in_process() {
		return Ok(Some(Installation::checkout(PathBuf::from(drawer.name()))));
	}
	locate_with_diagnosed(std::env::var_os("R_OBJECT_R_INTERFACE"), std::env::var_os("R_INTERFACE_HOME"), crate::output::checkout_dir(), std::env::var_os("PATH"), folder)
}

/// The r-interface to use, if there is one (`None` when absent or when `R_OBJECT_R_INTERFACE` is invalid).
pub fn locate() -> Option<Installation> {
	locate_from(None).ok().flatten()
}

/// r-interface drawing in this process: a program that is r-interface itself and draws with r-object (r-interface's `play`) has r-object's GUIs drawn by its
/// own engine and renderer instead of through an r-interface checkout. Set once, before the first GUI is drawn ([`draw_in_process`]).
pub trait InProcess: Send + Sync {
	/// What it is called in r-object's messages (where a checkout's path goes).
	fn name(&self) -> String;
	/// Which build draws, as [`revision`] gives a checkout's: images cached on disk follow it.
	fn revision(&self) -> String;
	/// One render as r-interface's render service does a `/render` with `"pixels": "rgba"` and `"files": false`: `argv` the engine
	/// arguments (`--repo`, `--roots`, `--model` or `--fixture`, the view, `--background transparent`), `out` its output
	/// directory, `offline` no downloads. Its result as the service answers it (`width`, `height`, `summary`,
	/// `renderErrors`, `phases`) and the straight-alpha RGBA rows.
	fn render(&self, argv: &[String], out: &Path, offline: bool) -> Result<(serde_json::Value, Vec<u8>)>;
	/// [`InProcess::render`] left on the GPU of the device r-object draws with: its result and a texture of what it drew, the
	/// premultiplied RGBA8 its frame target held, in a texture of its own the next render does not draw over (bound and
	/// copied from), so r-object's GUI textures are made of it there without the pixels coming back (render::guis); None when
	/// it cannot.
	fn render_texture(&self, _argv: &[String], _out: &Path, _offline: bool) -> Option<Result<(serde_json::Value, wgpu::Texture)>> {
		None
	}
	/// [`InProcess::render_texture`] of an atlas model held in memory, with nothing on disk: `model` the rbxm bytes a
	/// `--model` file would hold, `args` the engine arguments but `--repo` and `--model` (`--roots`, the view, the time,
	/// the background). The same result and texture as `render_texture` of the model written to a file; None when it
	/// cannot (the model then goes through a file).
	fn render_model_texture(&self, _model: &[u8], _args: &[String], _offline: bool) -> Option<Result<(serde_json::Value, wgpu::Texture)>> {
		None
	}
}

/// Whether an in-process r-interface draws this process's GUIs in memory and leaves them on the GPU
/// ([`InProcess::render_model_texture`]): none of them is then read from or kept in the disk cache.
#[doc(hidden)]
pub fn drawn_in_memory() -> bool {
	in_process().is_some()
}

static IN_PROCESS: std::sync::OnceLock<Arc<dyn InProcess>> = std::sync::OnceLock::new();

/// What draws this process's GUIs in place of the r-interface a call names, once [`draw_in_process`] has set it.
fn in_process() -> Option<&'static Arc<dyn InProcess>> {
	if crate::testing::on() && ASKS_R_INTERFACE.get() {
		return None;
	}
	IN_PROCESS.get()
}

thread_local! {
	/// A test's: whether this thread's calls go to the r-interface they name whatever else is set ([`AsksRInterface`])
	static ASKS_R_INTERFACE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While it lives, its thread's calls go to the r-interface they name, also after another test of this process has had its GUIs
/// drawn in process: that lasts as long as the process, so without this the order of the tests would decide.
#[doc(hidden)]
pub struct AsksRInterface;

impl AsksRInterface {
	#[doc(hidden)]
	pub fn new() -> Self {
		ASKS_R_INTERFACE.set(true);
		Self
	}
}

impl Drop for AsksRInterface {
	fn drop(&mut self) {
		ASKS_R_INTERFACE.set(false);
	}
}

/// Whether this process's GUIs are drawn in process ([`draw_in_process`]): a test's stand-in for r-interface.
#[doc(hidden)]
pub fn drawn_in_process() -> bool {
	IN_PROCESS.get().is_some()
}

/// Has r-object's GUIs drawn by `drawer` in this process from now on ([`InProcess`]); false when one was set already.
pub fn draw_in_process(drawer: Arc<dyn InProcess>) -> bool {
	IN_PROCESS.set(drawer).is_ok()
}

/// r-interface's state dir as its CLI resolves it (cli/paths.mjs): R_INTERFACE_STATE_DIR, R_INTERFACE_CACHE_DIR, else the
/// checkout's `.cache`.
#[doc(hidden)]
pub fn state_dir(r_interface: &Path) -> PathBuf {
	let given = ["R_INTERFACE_STATE_DIR", "R_INTERFACE_CACHE_DIR"].into_iter().find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty())).map(PathBuf::from);
	plain(&given.unwrap_or_else(|| r_interface.join(".cache")))
}

/// The native app's manifest (`native-app/manifest.json` in r-interface's state dir, R_INTERFACE_STATE_DIR or its
/// checkout's `.cache`), when there is one.
fn native_manifest(r_interface: &Path) -> Option<serde_json::Value> {
	let state_dir = ["R_INTERFACE_STATE_DIR", "R_INTERFACE_CACHE_DIR"].into_iter().find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty())).map(PathBuf::from);
	state_dir.into_iter().chain([r_interface.join(".cache")]).find_map(|directory| {
		let manifest = std::fs::read_to_string(directory.join("native-app").join("manifest.json")).ok()?;
		serde_json::from_str(&manifest).ok()
	})
}

/// Which r-interface draws: its native app's build fingerprint (`native-app/manifest.json` in r-interface's state dir,
/// R_INTERFACE_STATE_DIR or its checkout's `.cache`), so images cached on disk follow r-interface's updates; "unbuilt"
/// before its first build. A program's is [`program_revision`].
pub fn revision(r_interface: &Installation) -> String {
	if let Some(drawer) = in_process() {
		return drawer.revision();
	}
	if r_interface.is_program() {
		return program_revision(r_interface);
	}
	match native_manifest(r_interface).and_then(|manifest| manifest["buildFingerprint"].as_str().map(str::to_string)) {
		Some(fingerprint) => fingerprint.chars().take(16).collect(),
		None => "unbuilt".into(),
	}
}

/// How long a program's [`revision`] is believed: a tool manager's shim runs another version, its own file unchanged, once
/// the project it is started in names one.
const PROGRAM_REVISION_TTL: Duration = Duration::from_secs(10);

/// What tells a program from another: the version it says it is, in the folder it is started in (a shim's answer is that of
/// the version it runs), with its file's size and time (two builds of one version). "unbuilt" when it does not say.
fn program_revision(r_interface: &Installation) -> String {
	type Known = Vec<(Installation, Instant, String)>;
	static KNOWN: Mutex<Known> = Mutex::new(Vec::new());
	let mut known = KNOWN.lock();
	known.retain(|(_, asked, _)| asked.elapsed() < PROGRAM_REVISION_TTL);
	if let Some((_, _, revision)) = known.iter().find(|(of, _, _)| of == r_interface) {
		return revision.clone();
	}
	let revision = match program_version(r_interface) {
		Some(version) => {
			let stamp = std::fs::metadata(&r_interface.path).ok().map(|file| (file.len(), file.modified().ok()));
			let digest = crate::service::token::sha256(format!("{version}\0{stamp:?}").as_bytes());
			digest[..8].iter().map(|byte| format!("{byte:02x}")).collect()
		}
		None => "unbuilt".to_string(),
	};
	known.push((r_interface.clone(), Instant::now(), revision.clone()));
	revision
}

/// What `r-interface --version` prints.
fn program_version(r_interface: &Installation) -> Option<String> {
	let mut command = r_interface.command();
	command.arg("--version").stdin(Stdio::null()).stderr(Stdio::null());
	no_window(&mut command);
	let output = command.output().ok().filter(|output| output.status.success())?;
	Some(String::from_utf8_lossy(&output.stdout).trim().to_string()).filter(|version| !version.is_empty())
}

/// The render service has no console: without this every program it starts gets a new one (400-500 ms a call).
#[doc(hidden)]
pub fn no_window(command: &mut Command) {
	#[cfg(windows)]
	{
		use std::os::windows::process::CommandExt;
		const CREATE_NO_WINDOW: u32 = 0x0800_0000;
		command.creation_flags(CREATE_NO_WINDOW);
	}
	#[cfg(not(windows))]
	let _ = command;
}

#[doc(hidden)]
pub fn node() -> PathBuf {
	match std::env::var_os("R_OBJECT_NODE") {
		Some(path) if !path.is_empty() => PathBuf::from(path),
		_ => PathBuf::from("node"),
	}
}

/// A GUI to draw: its subtree (a binary model whose root holds the GUI instance) and canvas.
pub struct Request {
	pub content: Arc<Vec<u8>>,
	/// The GUI's pruned 2D DOM subtree beside `content`, when available (avoids `.rbxm` decoding in [`atlas_dom`]).
	pub dom: Option<crate::scene::guis::GuiDom>,
	/// Canvas size in GUI pixels.
	pub canvas: [f32; 2],
	/// Device pixels kept around the canvas for content that overflows it (a GUI that does not clip): left, top, right, bottom.
	pub margins: [u32; 4],
	/// `Enum.ZIndexBehavior` of the GUI.
	pub z_index_behavior: u32,
	/// Live local-file snapshots captured when this request's [`GuiKey`] was built.
	pub local_snaps: Arc<[(PathBuf, Option<r_object_assets::FileSnapshot>)]>,
	/// The world GUI whose content this is ("BillboardGui", "SurfaceGui"; None: a ScreenGui's or a name tag's): r-interface
	/// draws it as a client draws that kind's content ([`WORLD_ATTRIBUTE`]).
	pub world: Option<&'static str>,
	/// How many ViewportFrames its content numbers for r-interface to say where it laid them out
	/// ([`crate::scene::guis::VIEWPORT_ATTRIBUTE`]): the GUI's own content's, its [`crate::scene::guis::Gui::viewports`]; 0 for
	/// other content (what draws over a frame, a name tag's).
	pub frames: usize,
	/// Whether its content is letters and nothing else, which are drawn one by one where r-interface says what they are
	/// ([`Image::letters`]).
	pub letters: bool,
}

/// The attribute of an atlas ScreenGui naming the world GUI whose content it holds: r-interface (R11b on) draws a Path2D there
/// as a solid strip at 4 samples a pixel and a BillboardGui's TextScaled text by its own size rule, as a client does
/// (r-interface docs/render.md "World GUIs"); an older r-interface ignores it ([`OLD_R_INTERFACE_WORLD`]).
pub const WORLD_ATTRIBUTE: &str = "RInterfaceWorldGui";

/// The attribute of an atlas cell's Frame that stands for the canvas of a world GUI that does not clip: an r-interface that
/// knows it leaves out what lies wholly past the canvas, as a client does, and says how far the rest reaches
/// ([`Report::reaches`]); an older one ignores it, and the GUI is drawn as before.
pub const CANVAS_ATTRIBUTE: &str = "RInterfaceWorldCanvas";

/// What a render's report says when the r-interface it found ignores [`WORLD_ATTRIBUTE`]: world GUIs' Path2Ds and billboards'
/// TextScaled text are drawn as a ScreenGui's, as before.
pub const OLD_R_INTERFACE_WORLD: &str = "draws world GUIs as ScreenGuis (r-interface without R11b's RInterfaceWorldGui): Path2Ds in SurfaceGuis and BillboardGuis are drawn with a ScreenGui's soft edge, and BillboardGui TextScaled text at a ScreenGui's whole size, where a Roblox client draws them otherwise (update r-interface)";

/// What a render's report says when the r-interface it found does not say where it laid out the ViewportFrames whose worlds
/// r-object draws ([`crate::scene::guis::VIEWPORT_ATTRIBUTE`]): their worlds are drawn at the frames' own Size, Position and
/// AnchorPoint, apart from their backdrops where a layout object places or sizes a frame.
pub const OLD_R_INTERFACE_VIEWPORTS: &str = "does not say where it laid out ViewportFrames (r-interface without RInterfaceViewport): their worlds are drawn at each frame's own Size, Position and AnchorPoint, apart from their backgrounds where a UIListLayout, UIGridLayout, UIPadding, UIScale, UIAspectRatioConstraint or AutomaticSize places or sizes the frame (update r-interface)";

/// Whether r-interface drew world GUIs' content as such: an r-interface that reads [`WORLD_ATTRIBUTE`] reports its world layers
/// (`worldGuis` in the service's summary, `world` on the scene's layers); an older one neither.
#[doc(hidden)]
pub fn drew_world_guis(summary: &serde_json::Value, scene: impl FnOnce() -> Option<Vec<u8>>) -> bool {
	#[derive(serde::Deserialize)]
	struct Scene {
		#[serde(default)]
		layers: Vec<Layer>,
	}
	#[derive(serde::Deserialize)]
	struct Layer {
		world: Option<String>,
	}
	summary.get("worldGuis").and_then(serde_json::Value::as_u64).is_some_and(|count| count > 0)
		|| scene().and_then(|scene| serde_json::from_slice::<Scene>(&scene).ok()).is_some_and(|scene| scene.layers.iter().any(|layer| layer.world.is_some()))
}

/// A GUI's pixels: straight-alpha RGBA8 (display values), the canvas covering `canvas · scale` device
/// pixels from `margin`; or, drawn by an in-process r-interface that leaves them on the GPU, where they lie there (`texture`,
/// `rgba` then empty).
pub struct Image {
	pub width: u32,
	pub height: u32,
	pub rgba: Vec<u8>,
	pub texture: Option<AtlasCell>,
	/// True when every local file read for this GUI matched the snapshot taken when its key was
	/// built; false when any local file moved, so the image is drawn once and not kept under that key.
	pub stable: bool,
	/// Where r-interface laid out the ViewportFrames its request numbers ([`Report::frames`]).
	pub frames: Option<super::gui_files::Frames>,
	/// The letters it is made of, of a request that asked for them ([`Request::letters`]).
	pub letters: Option<super::gui_letters::Sheet>,
}

impl Image {
	/// This image of a canvas drawn with `from`, cut to the smaller margins of `to` at the same scale.
	#[doc(hidden)]
	pub fn cut(mut self, from: &Fit, to: &Fit, canvas: [f32; 2]) -> Image {
		let (width, height) = to.size(canvas);
		let (left, top) = (from.margins[0] - to.margins[0], from.margins[1] - to.margins[1]);
		match &mut self.texture {
			Some(cell) => cell.at = [cell.at[0] + left, cell.at[1] + top],
			None => {
				let bytes = |pixels: u32| pixels as usize * 4;
				let rows = self.rgba.chunks_exact(bytes(self.width)).skip(top as usize).take(height as usize);
				self.rgba = rows.flat_map(|row| row[bytes(left)..bytes(left + width)].iter().copied()).collect();
				if let Some(sheet) = &mut self.letters {
					sheet.letters.image = [width, height];
					sheet.letters.letters.iter_mut().for_each(|letter| letter.at = [letter.at[0] - left as i32, letter.at[1] - top as i32]);
				}
			}
		}
		Image { width, height, ..self }
	}
}

/// Where a GUI's image lies in an atlas an in-process r-interface left on the GPU ([`InProcess::render_texture`]): the atlas (the
/// premultiplied RGBA8 r-interface's frame target held) and the cell's top-left texel.
#[derive(Clone)]
pub struct AtlasCell {
	pub atlas: Arc<wgpu::Texture>,
	pub at: [u32; 2],
}

/// What r-interface reported besides the pixels (missing images and fonts, script errors).
#[derive(Default)]
pub struct Report {
	pub warnings: Vec<String>,
	/// How far each request's content draws past its canvas (left, top, right, bottom in GUI pixels), in their order: none of
	/// one that clips, nor from an r-interface that does not say.
	#[doc(hidden)]
	pub reaches: Vec<Option<[f32; 4]>>,
	/// Where r-interface laid out the ViewportFrames each request numbers ([`Request::frames`]), in the requests' order: none of
	/// one that numbers none, nor from an r-interface that does not say ([`laid_frames`]).
	#[doc(hidden)]
	pub frames: Vec<Option<super::gui_files::Frames>>,
}

/// Device pixels of a GUI's image: its canvas at `scale` and the margins on both sides.
pub fn image_size(canvas: [f32; 2], scale: f32, margin: [u32; 2]) -> (u32, u32) {
	cell_size(canvas, scale, [margin[0], margin[1], margin[0], margin[1]])
}

/// [`image_size`] with margins of their own (left, top, right, bottom).
#[doc(hidden)]
pub fn cell_size(canvas: [f32; 2], scale: f32, [left, top, right, bottom]: [u32; 4]) -> (u32, u32) {
	let size = |value: f32, margins: u32| ((value * scale - 0.01).ceil() as u32).max(1) + margins;
	(size(canvas[0], left + right), size(canvas[1], top + bottom))
}

/// How far past their canvases an atlas's GUIs draw ([`CANVAS_ATTRIBUTE`]), by their index (their ScreenGui's DisplayOrder):
/// the service's summary says (`worldReach`), else the scene's layers do (`reach`).
#[doc(hidden)]
pub fn reaches(summary: &serde_json::Value, count: usize, scene: impl FnOnce() -> Option<Vec<u8>>) -> Vec<Option<[f32; 4]>> {
	#[derive(serde::Deserialize)]
	#[serde(rename_all = "camelCase")]
	struct Layer {
		display_order: f64,
		#[serde(default)]
		reach: Option<[f32; 4]>,
	}
	#[derive(serde::Deserialize)]
	struct Scene {
		#[serde(default)]
		layers: Vec<Layer>,
	}
	let layers = match summary.get("worldReach").filter(|reach| !reach.is_null()) {
		Some(told) => serde_json::from_value::<Vec<Layer>>(told.clone()).ok(),
		None => scene().and_then(|scene| serde_json::from_slice::<Scene>(&scene).ok()).map(|scene| scene.layers),
	};
	let mut reaches = vec![None; count];
	for layer in layers.into_iter().flatten() {
		if let Some(reach) = reaches.get_mut(layer.display_order as usize).filter(|_| layer.display_order >= 0.0) {
			*reach = layer.reach;
		}
	}
	reaches
}

/// Where r-interface laid out the ViewportFrames each request of an atlas numbers ([`crate::scene::guis::VIEWPORT_ATTRIBUTE`]),
/// by the request's index (its ScreenGui's DisplayOrder): the service's summary says (`viewports`), else the scene's layers do.
/// Each rect r-interface drew a frame's background in is moved from the atlas to its GUI's canvas, which begins `cells` and
/// the request's left and top margins in (device pixels at `scale`): the GUI's image is cut there. None for a request that
/// numbers no frame; for every request when r-interface says nothing of them (the bool: false, an r-interface without them).
#[doc(hidden)]
pub fn laid_frames(summary: &serde_json::Value, requests: &[Request], cells: &[(u32, u32)], scale: f32, scene: impl FnOnce() -> Option<Vec<u8>>) -> (Vec<Option<super::gui_files::Frames>>, bool) {
	#[derive(serde::Deserialize)]
	#[serde(rename_all = "camelCase")]
	struct Layer {
		display_order: f64,
		#[serde(default)]
		viewports: Option<Vec<[f32; 6]>>,
	}
	#[derive(serde::Deserialize)]
	struct Scene {
		#[serde(default)]
		layers: Vec<Layer>,
	}
	let layers = match summary.get("viewports").filter(|viewports| !viewports.is_null()) {
		Some(told) => serde_json::from_value::<Vec<Layer>>(told.clone()).ok(),
		None => scene().and_then(|scene| serde_json::from_slice::<Scene>(&scene).ok()).map(|scene| scene.layers).filter(|layers| layers.iter().any(|layer| layer.viewports.is_some())),
	};
	let Some(layers) = layers else {
		return (vec![None; requests.len()], false);
	};
	let frames = requests
		.iter()
		.zip(cells)
		.enumerate()
		.map(|(index, (request, &(cell_x, cell_y)))| {
			if request.frames == 0 {
				return None;
			}
			let origin = [(cell_x + request.margins[0]) as f32 / scale, (cell_y + request.margins[1]) as f32 / scale];
			let mut frames = vec![None; request.frames];
			let listed = layers.iter().filter(|layer| layer.display_order == index as f64).flat_map(|layer| layer.viewports.iter().flatten());
			for &[number, x, y, width, height, under] in listed {
				if let Some(frame) = frames.get_mut(number as usize).filter(|_| number >= 0.0 && number.fract() == 0.0) {
					*frame = Some(crate::scene::guis::Laid { rect: [x - origin[0], y - origin[1], width, height], scale: under });
				}
			}
			Some(super::gui_files::Frames::from(frames))
		})
		.collect();
	(frames, true)
}

/// The children of a GUI root that only shape a GuiObject: under a LayerCollector they do nothing,
/// under the atlas's canvas Frame they would pad, scale, constrain or outline it.
pub const ROOT_ONLY: [&str; 9] = ["UIPadding", "UIScale", "UIAspectRatioConstraint", "UISizeConstraint", "UITextSizeConstraint", "UICorner", "UIStroke", "UIGradient", "UIFlexItem"];

/// Empty space between atlas cells (device pixels).
#[doc(hidden)]
pub const GAP: u32 = 2;
/// The atlas's width limit (device pixels); wider canvases get a row of their own.
const ATLAS_WIDTH: u32 = 4096;
/// A taller atlas is split in two (r-interface draws its frame on the GPU in one go).
const ATLAS_HEIGHT: u32 = 4096;

/// A whole-and-fraction UDim for a logical length: the fraction as scale of `parent`.
fn udim(length: f64, parent: f64) -> UDim {
	let whole = length.floor();
	UDim::new(((length - whole) / parent) as f32, whole as i32)
}

/// The step in device pixels at which a GUI drawn at `scale` and laid out at `glyph_scale` starts on a whole pixel of its
/// layout: the smallest whole number of device pixels that is a whole number of layout pixels (scale 6 at glyph scale 1:
/// 6; 1.5: 3), else 1 (none up to 1024, or no glyph scale). r-interface lays an atlas out on the layout's pixel grid from its
/// origin, so a canvas starting between two of its pixels has its text's pens and rasters off its own grid (at 6 device
/// pixels a canvas pixel, a canvas two device pixels in: its text a third of a canvas pixel off and brighter than a
/// client's, fixtures/world-guis.luau "text" rows 0.11 rms against 0.008 on the grid).
pub fn alignment(scale: f32, glyph_scale: Option<f32>) -> u32 {
	glyph_scale.and_then(|glyph_scale| layout_step(scale, glyph_scale)).unwrap_or(1)
}

/// [`alignment`]'s step for a glyph scale; `None` when no step up to 1024 device pixels is a whole number of layout
/// pixels (a scale capped to a texture in 1/1024 steps: render::guis keeps glyph-scaled keys off those).
pub fn layout_step(scale: f32, glyph_scale: f32) -> Option<u32> {
	if !(glyph_scale > 0.0 && scale > 0.0) {
		return None;
	}
	let per_pixel = glyph_scale as f64 / scale as f64;
	(1..=1024u32).find(|&step| {
		let layout = step as f64 * per_pixel;
		(layout - layout.round()).abs() < 1e-6
	})
}

/// Shelf packing, tallest first: each image's top-left corner and the atlas's size; corners on multiples of `align`
/// device pixels ([`alignment`]).
#[doc(hidden)]
pub fn pack(sizes: &[(u32, u32)], align: u32) -> (Vec<(u32, u32)>, u32, u32) {
	let up = |value: u32| value.div_ceil(align) * align;
	let mut order: Vec<usize> = (0..sizes.len()).collect();
	order.sort_by_key(|&index| std::cmp::Reverse(sizes[index].1));
	let mut cells = vec![(0u32, 0u32); sizes.len()];
	let start = up(GAP);
	let (mut x, mut y, mut row_height, mut width) = (start, start, 0u32, 0u32);
	for &index in &order {
		let (w, h) = sizes[index];
		if x > start && x + w + GAP > ATLAS_WIDTH {
			x = start;
			y = up(y + row_height + GAP);
			row_height = 0;
		}
		cells[index] = (x, y);
		x = up(x + w + GAP);
		width = width.max(x);
		row_height = row_height.max(h);
	}
	(cells, width, y + row_height + GAP)
}

/// Work directories kept between r-interface calls: `<base>/work/<pid>-<slot>`, one per call running at once.
/// r-interface's service keys the images it decoded by their path in the output directory, so an atlas drawn
/// in the same directory as the last finds them decoded (a game mode's telegraphs: 130 ms of a
/// 320 ms call went to decoding the same images again in a new directory).
static SLOTS: Mutex<Vec<bool>> = Mutex::new(Vec::new());

#[doc(hidden)]
pub struct Slot(#[doc(hidden)] pub usize);

impl Slot {
	#[doc(hidden)]
	pub fn take() -> Self {
		let mut slots = SLOTS.lock();
		let index = slots.iter().position(|taken| !taken).unwrap_or_else(|| {
			slots.push(false);
			slots.len() - 1
		});
		slots[index] = true;
		Slot(index)
	}

	fn directory(&self, base: &Path) -> PathBuf {
		base.join("work").join(format!("{}-{}", std::process::id(), self.0))
	}
}

impl Drop for Slot {
	fn drop(&mut self) {
		SLOTS.lock()[self.0] = false;
	}
}

/// Draws `requests` at `scale` device pixels per GUI pixel in one r-interface render (or, when they do not
/// fit one atlas, in several one after another); one image per request. With a `glyph_scale`, r-interface lays
/// the GUIs out and rasterises their text at that scale and draws the text magnified to `scale`, frames
/// sharp at it (`--glyph-scale`), as a Roblox client draws a SurfaceGui; an r-interface without the option draws
/// as without it, and the report says so ([`OLD_R_INTERFACE_GLYPHS`]). `base` holds the work directories
/// (`<base>/work`).
pub fn render(r_interface: &Installation, requests: &[Request], scale: f32, glyph_scale: Option<f32>, base: &Path, offline: bool) -> Result<(Vec<Image>, Report)> {
	let sizes: Vec<(u32, u32)> = requests.iter().map(|request| cell_size(request.canvas, scale, request.margins)).collect();
	let (cells, width, height) = pack(&sizes, alignment(scale, glyph_scale));
	if height > ATLAS_HEIGHT && requests.len() > 1 {
		let (first, second) = requests.split_at(requests.len() / 2);
		let (mut images, mut report) = render(r_interface, first, scale, glyph_scale, base, offline)?;
		let (more, more_report) = render(r_interface, second, scale, glyph_scale, base, offline)?;
		images.extend(more);
		for warning in more_report.warnings {
			if !report.warnings.contains(&warning) {
				report.warnings.push(warning);
			}
		}
		report.reaches.extend(more_report.reaches);
		report.frames.extend(more_report.frames);
		return Ok((images, report));
	}
	let slot = Slot::take();
	render_atlas(r_interface, requests, &sizes, &cells, (width, height), (scale, glyph_scale), &slot.directory(base), offline)
}

/// What a render's report says when the r-interface it found has no `--glyph-scale` (r-interface v0.14.0 and older):
/// SurfaceGuis' text is then laid out and rasterised at the image's scale, as before.
pub const OLD_R_INTERFACE_GLYPHS: &str = "has no --glyph-scale (r-interface v0.14.0 or older): SurfaceGui text is laid out and rasterised at the image's scale rather than at the canvas's, as a Roblox client draws it (update r-interface)";

/// Whether the scene r-interface wrote for a call (its `scene.json`) was laid out at a glyph scale: an r-interface with
/// `--glyph-scale` writes `viewport.glyphScale` beside `scale`; an older one skips the unknown option
/// and writes none.
#[doc(hidden)]
pub fn laid_out_at_glyph_scale(scene: &[u8]) -> bool {
	#[derive(serde::Deserialize)]
	struct Scene {
		viewport: Option<Viewport>,
	}
	#[derive(serde::Deserialize)]
	struct Viewport {
		#[serde(rename = "glyphScale")]
		glyph_scale: Option<f64>,
	}
	serde_json::from_slice::<Scene>(scene).ok().and_then(|scene| scene.viewport).and_then(|viewport| viewport.glyph_scale).is_some_and(|scale| scale > 0.0)
}

/// Stages every unique local file referenced by `requests` into `<work>/local/<len>-<hex>.<ext>`
/// after reading its bytes and verifying each request's snapshot against the bytes read.
///
/// Rewriting local URIs in the atlas model to content-addressed copies under `<work>/local/`
/// accomplishes two things at once:
/// 1. What r-interface reads is guaranteed to be the exact bytes whose snapshot we verified (never a later
///    mutation, even while r-interface runs).
/// 2. r-interface's warm service caches decoded images by `(path, len, mtime)`; pointing r-interface at an
///    immutable content-addressed path prevents r-interface from returning stale decoded pixels on same-tick
///    or mtime-restored saves, while still hitting r-interface's decoded-image cache across repeated draws
///    of unchanged files.
#[doc(hidden)]
pub fn stage_local_files(requests: &[Request], work: &Path) -> (HashMap<PathBuf, String>, Vec<bool>) {
	let mut unique: Vec<PathBuf> = Vec::new();
	for request in requests {
		for (path, _) in request.local_snaps.iter() {
			if !unique.contains(path) {
				unique.push(path.clone());
			}
		}
	}
	if unique.is_empty() {
		return (HashMap::new(), vec![true; requests.len()]);
	}
	let local_dir = plain(&work.join("local"));
	let _ = std::fs::create_dir_all(&local_dir);
	let mut read_bytes: HashMap<PathBuf, Option<Vec<u8>>> = HashMap::with_capacity(unique.len());
	let mut staged_uris: HashMap<PathBuf, String> = HashMap::with_capacity(unique.len());
	let mut keep_names: std::collections::HashSet<String> = std::collections::HashSet::new();
	// Stage non-JSON files first so any FontFace .json referencing local faces can rewrite them too.
	unique.sort_by_key(|path| path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")));
	for path in &unique {
		crate::render::run_test_read_hook(path);
		match std::fs::read(path) {
			Ok(bytes) => {
				let write_bytes = if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")) {
					rewrite_font_json(&bytes, path.parent(), &staged_uris).unwrap_or_else(|| bytes.clone())
				} else {
					bytes.clone()
				};
				let stamp = r_object_assets::FileStamp::of_bytes(&write_bytes);
				let suffix = stamp.key_suffix().replace(':', "-");
				let ext = path.extension().and_then(|ext| ext.to_str()).filter(|ext| ext.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or("bin");
				let file_name = format!("{suffix}.{ext}");
				let target = local_dir.join(&file_name);
				if !target.is_file() {
					let _ = r_object_assets::store::write(&target, &write_bytes);
				}
				keep_names.insert(file_name);
				let uri = format!("file:///{}", target.display().to_string().replace('\\', "/").replace('%', "%25").replace(' ', "%20"));
				staged_uris.insert(path.clone(), uri);
				read_bytes.insert(path.clone(), Some(bytes));
			}
			Err(_) => {
				read_bytes.insert(path.clone(), None);
			}
		}
	}
	// Keep `<work>/local` bounded across many edits.
	if let Ok(entries) = std::fs::read_dir(&local_dir) {
		let mut files: Vec<(std::time::SystemTime, PathBuf, String)> = entries
			.flatten()
			.filter_map(|entry| {
				let name = entry.file_name().to_string_lossy().into_owned();
				let modified = entry.metadata().ok()?.modified().ok()?;
				Some((modified, entry.path(), name))
			})
			.collect();
		if files.len() > 128 {
			files.sort_by_key(|(modified, _, _)| *modified);
			let excess = files.len() - 64;
			for (_, path, name) in files.into_iter().take(excess) {
				if !keep_names.contains(&name) {
					let _ = std::fs::remove_file(path);
				}
			}
		}
	}
	let stable = requests
		.iter()
		.map(|request| {
			request.local_snaps.iter().all(|(path, snap)| match (snap, read_bytes.get(path).and_then(|bytes| bytes.as_deref())) {
				(Some(snap), Some(bytes)) => snap.verify_read(path, bytes),
				(None, None) => !path.exists(),
				_ => false,
			})
		})
		.collect();
	(staged_uris, stable)
}

/// Rewrites local `faces[].assetId` references in a FontFace JSON to their staged URIs.
fn rewrite_font_json(bytes: &[u8], parent: Option<&Path>, staged: &HashMap<PathBuf, String>) -> Option<Vec<u8>> {
	let mut value = serde_json::from_slice::<serde_json::Value>(bytes).ok()?;
	let faces = value.get_mut("faces")?.as_array_mut()?;
	let mut changed = false;
	for face in faces {
		let Some(asset_id) = face.get("assetId").and_then(|v| v.as_str()).map(str::to_string) else {
			continue;
		};
		let path = if let Some(path) = crate::scene::guis::local_file_from_uri(&asset_id) {
			if path.is_relative() { parent.map(|dir| dir.join(&path)).unwrap_or(path) } else { path }
		} else if !asset_id.contains("://")
			&& let Some(dir) = parent
		{
			dir.join(asset_id.trim())
		} else {
			continue;
		};
		if let Some(uri) = staged.get(&path) {
			face["assetId"] = serde_json::Value::String(uri.clone());
			changed = true;
		}
	}
	changed.then(|| serde_json::to_vec(&value).ok()).flatten()
}

/// Rewrites any local URI inside `dom` under `root` whose path is in `staged` to its immutable
/// staged URI (keeping any `#fragment`).
fn rewrite_staged_uris(dom: &mut WeakDom, root: rbx_dom_weak::types::Ref, staged: &HashMap<PathBuf, String>) {
	if staged.is_empty() {
		return;
	}
	let rewrite = |uri: &str| -> Option<String> {
		let (base, fragment) = match uri.trim().split_once('#') {
			Some((base, fragment)) => (base, Some(fragment)),
			None => (uri.trim(), None),
		};
		let path = crate::scene::guis::local_file_from_uri(base)?;
		let mut out = staged.get(&path)?.clone();
		if let Some(fragment) = fragment {
			out.push('#');
			out.push_str(fragment);
		}
		Some(out)
	};
	let referents: Vec<rbx_dom_weak::types::Ref> = dom.descendants_of(root).map(|instance| instance.referent()).collect();
	for referent in referents {
		let Some(instance) = dom.get_by_ref_mut(referent) else {
			continue;
		};
		for value in instance.properties.values_mut() {
			match value {
				Variant::Content(content) => {
					if let ContentType::Uri(uri) = content.value()
						&& let Some(new_uri) = rewrite(uri)
					{
						*value = rbx_dom_weak::types::Content::from_uri(new_uri).into();
					}
				}
				Variant::ContentId(id) => {
					if let Some(new_uri) = rewrite(id.as_str()) {
						*value = rbx_dom_weak::types::ContentId::from(new_uri).into();
					}
				}
				Variant::Font(font) => {
					let family = rewrite(&font.family);
					let cached = font.cached_face_id.as_deref().and_then(&rewrite);
					if family.is_some() || cached.is_some() {
						let mut updated = font.clone();
						if let Some(uri) = family {
							updated.family = uri;
						}
						if let Some(uri) = cached {
							updated.cached_face_id = Some(uri);
						}
						*value = Variant::Font(updated);
					}
				}
				_ => {}
			}
		}
	}
}

/// A GUI's content (a model whose root holds the GUI) with what its GUI holds laid out in `layout` (x,
/// y, width, height in GUI pixels of a canvas of `canvas`) and drawn wherever it reaches in the canvas:
/// its children moved into a Frame of that rect that draws nothing and does not clip. A ScreenGui below
/// the top bar or in its band is laid out so and drawn over the whole view, as a Roblox client draws it
/// (render::guis). Children that only shape their parent ([`ROOT_ONLY`]) stay on the GUI, where the
/// atlas leaves them out as before.
pub fn inset_content(content: &[u8], layout: [f32; 4], canvas: [f32; 2]) -> Result<Vec<u8>> {
	let mut dom = rbx_binary::from_reader(content).map_err(|error| anyhow!("GUI content: {error}"))?;
	let gui = dom.root().children().first().copied().context("GUI content without the GUI")?;
	let children: Vec<_> = dom
		.get_by_ref(gui)
		.context("GUI content")?
		.children()
		.iter()
		.copied()
		.filter(|&child| dom.get_by_ref(child).is_some_and(|instance| !ROOT_ONLY.contains(&instance.class.as_str())))
		.collect();
	// per axis: its start as whole GUI pixels, its length to the canvas's far edge by scale (a view's
	// width in GUI pixels need not be whole) or else as whole GUI pixels
	let axis = |start: f32, length: f32, side: f32| {
		let start = start.round();
		let size = if (start + length - side).abs() < 1.0 / 1024.0 { UDim::new(1.0, -(start as i32)) } else { UDim::new(0.0, length.round() as i32) };
		(UDim::new(0.0, start as i32), size)
	};
	let (x, width) = axis(layout[0], layout[2], canvas[0]);
	let (y, height) = axis(layout[1], layout[3], canvas[1]);
	let inset = dom.insert(
		gui,
		InstanceBuilder::new("Frame")
			.with_name("RObjectInset")
			.with_property("Position", UDim2::new(x, y))
			.with_property("Size", UDim2::new(width, height))
			.with_property("BackgroundTransparency", 1.0f32)
			.with_property("BorderSizePixel", 0i32)
			.with_property("ClipsDescendants", false),
	);
	for child in children {
		dom.transfer_within(child, inset);
	}
	let mut model = Vec::new();
	rbx_binary::to_writer(&mut model, &dom, &[gui]).map_err(|error| anyhow!("writing the GUI content: {error}"))?;
	Ok(model)
}

/// The atlas DOM: a ScreenGui per request at its cell, holding the GUI's children. When a
/// request carries its pruned [`crate::scene::guis::GuiDom`], its children are cloned straight from memory without
/// decoding `request.content`.
#[doc(hidden)]
pub fn atlas_dom(requests: &[Request], cells: &[(u32, u32)], (width, height): (u32, u32), scale: f32, staged: &HashMap<PathBuf, String>) -> Result<(WeakDom, Vec<rbx_dom_weak::types::Ref>)> {
	let (logical_width, logical_height) = (width as f64 / scale as f64, height as f64 / scale as f64);
	let mut atlas = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = atlas.root_ref();
	let mut roots = Vec::with_capacity(requests.len());
	for (index, request) in requests.iter().enumerate() {
		let decoded;
		let (content, gui): (&WeakDom, rbx_dom_weak::types::Ref) = match request.dom.as_ref() {
			Some(held) => (held.dom.as_ref(), held.root),
			None => {
				decoded = rbx_binary::from_reader(request.content.as_slice()).map_err(|error| anyhow!("GUI content: {error}"))?;
				let gui = decoded.root().children().first().copied().context("GUI content without the GUI")?;
				(&decoded, gui)
			}
		};
		let mut builder = InstanceBuilder::new("ScreenGui")
			.with_name(format!("RObjectGui{index}"))
			.with_property("IgnoreGuiInset", true)
			.with_property("ResetOnSpawn", false)
			.with_property("DisplayOrder", index as i32)
			.with_property("ZIndexBehavior", Enum::from_u32(request.z_index_behavior));
		// (a world GUI's content: its kind, for r-interface to draw it as a client draws that kind's)
		if let Some(world) = request.world {
			builder = builder.with_property("Attributes", Attributes::new().with(WORLD_ATTRIBUTE, Variant::String(world.into())));
		}
		let screen = atlas.insert(root, builder);
		roots.push(screen);
		let scale = scale as f64;
		let (cell_x, cell_y) = cells[index];
		let frame = |name: &str, position: UDim2, size: UDim2, clips: bool| {
			InstanceBuilder::new("Frame")
				.with_name(name)
				.with_property("Position", position)
				.with_property("Size", size)
				.with_property("BackgroundTransparency", 1.0f32)
				.with_property("BorderSizePixel", 0i32)
				.with_property("ClipsDescendants", clips)
		};
		let [canvas_width, canvas_height] = request.canvas.map(f64::from);
		let canvas = if request.margins == [0; 4] {
			// the canvas is the cell, clipping its content
			let position = UDim2::new(udim(cell_x as f64 / scale, logical_width), udim(cell_y as f64 / scale, logical_height));
			atlas.insert(screen, frame("Canvas", position, UDim2::new(udim(canvas_width, logical_width), udim(canvas_height, logical_height)), true))
		} else {
			// a clipping cell around a canvas that does not clip (margins on every side)
			let [left, top, right, bottom] = request.margins.map(|margin| margin as f64 / scale);
			let (cell_width, cell_height) = (canvas_width + (left + right), canvas_height + (top + bottom));
			let position = UDim2::new(udim(cell_x as f64 / scale, logical_width), udim(cell_y as f64 / scale, logical_height));
			let cell = atlas.insert(screen, frame("Cell", position, UDim2::new(udim(cell_width, logical_width), udim(cell_height, logical_height)), true));
			let inner = UDim2::new(udim(left, cell_width), udim(top, cell_height));
			let mut canvas = frame("Canvas", inner, UDim2::new(udim(canvas_width, cell_width), udim(canvas_height, cell_height)), false);
			if request.world.is_some() {
				canvas = canvas.with_property("Attributes", Attributes::new().with(CANVAS_ATTRIBUTE, Variant::Bool(true)));
			}
			atlas.insert(cell, canvas)
		};
		let gui_instance = content.get_by_ref(gui).context("GUI content")?;
		for &child in gui_instance.children() {
			let Some(instance) = content.get_by_ref(child) else {
				continue;
			};
			if ROOT_ONLY.contains(&instance.class.as_str()) {
				continue;
			}
			let clone = content.clone_into_external(child, &mut atlas);
			atlas.transfer_within(clone, canvas);
		}
		rewrite_staged_uris(&mut atlas, screen, staged);
	}
	Ok((atlas, roots))
}

/// The atlas model: a ScreenGui per request at its cell, holding the GUI's children. r-interface draws an
/// atlas's GUIs a little differently by where they fall in it (an edge pixel 2-9 levels off here and
/// there: its sizes and places are fractions of the atlas, and its vertices are scaled into the
/// atlas's viewport), so a GUI's image depends on what shared its atlas.
#[doc(hidden)]
pub fn atlas_model(requests: &[Request], cells: &[(u32, u32)], (width, height): (u32, u32), scale: f32, staged: &HashMap<PathBuf, String>) -> Result<Vec<u8>> {
	let (atlas, roots) = atlas_dom(requests, cells, (width, height), scale, staged)?;
	let mut model = Vec::new();
	rbx_binary::to_writer(&mut model, &atlas, &roots).map_err(|error| anyhow!("writing the GUI atlas: {error}"))?;
	Ok(model)
}

/// The empty project an atlas is drawn in (no story roots, no Studio snapshots), the same directory every time: r-interface keeps a
/// preloaded VM per startup configuration. Made once per state directory.
fn empty_project() -> Result<PathBuf> {
	static MADE: Mutex<Option<PathBuf>> = Mutex::new(None);
	let empty = plain(&crate::output::state_dir().join("guis").join("project"));
	let mut made = MADE.lock();
	if made.as_ref() != Some(&empty) {
		std::fs::create_dir_all(&empty)?;
		*made = Some(empty.clone());
	}
	Ok(empty)
}

/// [`render_atlas`]'s atlas handed to an in-process r-interface in memory ([`InProcess::render_model_texture`]): its summary, its
/// texture and how long its model took to build.
/// None when there is no such r-interface, when a request reads local files (they are staged into the work directory) or when
/// the r-interface cannot (the file path then).
fn render_atlas_in_memory(
	requests: &[Request],
	cells: &[(u32, u32)],
	(width, height): (u32, u32),
	(scale, glyph_scale): (f32, Option<f32>),
	offline: bool,
) -> Option<Result<(serde_json::Value, Arc<wgpu::Texture>, Duration)>> {
	if requests.iter().any(|request| !request.local_snaps.is_empty()) {
		return None;
	}
	let drawer = in_process()?;
	let started = Instant::now();
	let (logical_width, logical_height) = (width as f64 / scale as f64, height as f64 / scale as f64);
	let empty = match empty_project() {
		Ok(empty) => empty,
		Err(error) => return Some(Err(error)),
	};
	let model = match atlas_model(requests, cells, (width, height), scale, &HashMap::new()) {
		Ok(model) => model,
		Err(error) => return Some(Err(error)),
	};
	// (the arguments the file's call has, but --repo and --model: the same view, time and background)
	let atlas = Atlas { model: Path::new(""), viewport: format!("{logical_width}x{logical_height}"), scale: format!("{scale}"), glyph_scale: glyph_scale.map(|glyph_scale| format!("{glyph_scale}")), empty: &empty, out: Path::new(""), offline, play: None };
	let mut args = vec!["--roots".to_string(), empty.to_string_lossy().into_owned()];
	args.extend(atlas.draw_args());
	let built = started.elapsed();
	let drawn = drawer.render_model_texture(&model, &args, offline)?;
	Some(drawn.and_then(|(result, texture)| {
		let size = (result["width"].as_u64(), result["height"].as_u64());
		let summary = direct::drawn_summary(&result, started.elapsed().as_secs_f64())
			.filter(|_| size == (Some(u64::from(texture.width())), Some(u64::from(texture.height()))))
			.with_context(|| format!("{} drew no transparent image of the expected size", drawer.name()))?;
		Ok((summary, Arc::new(texture), built))
	}))
}

/// An atlas an in-process r-interface left on the GPU cut into its GUIs' images: each its cell of the atlas ([`AtlasCell`]).
fn atlas_cells(texture: Arc<wgpu::Texture>, sizes: &[(u32, u32)], cells: &[(u32, u32)], stable: &[bool], (width, height): (u32, u32), report: Report) -> Result<(Vec<Image>, Report)> {
	if (texture.width(), texture.height()) != (width, height) {
		bail!("r-interface drew the GUI atlas at {}x{}, expected {width}x{height}", texture.width(), texture.height());
	}
	let images = sizes
		.iter()
		.zip(cells)
		.zip(stable)
		.map(|((&(w, h), &(cell_x, cell_y)), &stable)| Image { width: w, height: h, rgba: Vec::new(), texture: Some(AtlasCell { atlas: texture.clone(), at: [cell_x, cell_y] }), stable, frames: None, letters: None })
		.collect();
	Ok((images, report))
}

#[allow(clippy::too_many_arguments)]
fn render_atlas(
	r_interface: &Installation,
	requests: &[Request],
	sizes: &[(u32, u32)],
	cells: &[(u32, u32)],
	(width, height): (u32, u32),
	(scale, glyph_scale): (f32, Option<f32>),
	work: &Path,
	offline: bool,
) -> Result<(Vec<Image>, Report)> {
	let started = Instant::now();
	let profile = std::env::var_os("R_OBJECT_PROFILE").is_some();
	// (an in-process r-interface takes the atlas in memory: nothing is written)
	if let Some(drawn) = render_atlas_in_memory(requests, cells, (width, height), (scale, glyph_scale), offline) {
		let (summary, texture, built) = drawn?;
		if profile {
			// (the lines the call through a file prints, the model's build and the call apart)
			eprintln!("profile: r-interface atlas {width}x{height} of {} GUIs built in {:.1} ms (in memory)", requests.len(), built.as_secs_f64() * 1000.0);
			let line = format!("profile: r-interface call {:.1} ms (in process, in memory, on the GPU) seconds {} phases {} steps {}", started.elapsed().saturating_sub(built).as_secs_f64() * 1000.0, summary["seconds"], summary["phases"], summary["pngSteps"]);
			eprintln!("{line}");
		}
		let mut report = Report::default();
		if glyph_scale.is_some() && summary.get("glyphScale").is_none_or(|v| v.as_f64().is_none()) {
			report.warnings.push(format!("r-interface at {} {OLD_R_INTERFACE_GLYPHS}", r_interface.display()));
		}
		if requests.iter().any(|request| request.world.is_some()) && !drew_world_guis(&summary, || None) {
			report.warnings.push(format!("r-interface at {} {OLD_R_INTERFACE_WORLD}", r_interface.display()));
		}
		report_problems(&summary, &mut report, "");
		report.reaches = reaches(&summary, requests.len(), || None);
		let said;
		(report.frames, said) = laid_frames(&summary, requests, cells, scale, || None);
		if !said && requests.iter().any(|request| request.frames > 0) {
			report.warnings.push(format!("r-interface at {} {OLD_R_INTERFACE_VIEWPORTS}", r_interface.display()));
		}
		let stable = keepable(&summary);
		return atlas_cells(texture, sizes, cells, &vec![stable; requests.len()], (width, height), report);
	}
	let (logical_width, logical_height) = (width as f64 / scale as f64, height as f64 / scale as f64);
	std::fs::create_dir_all(work).with_context(|| format!("creating {}", work.display()))?;
	let work = plain(work);
	let staging = Instant::now();
	let (staged, stable) = stage_local_files(requests, &work);
	let modelling = Instant::now();
	let model = atlas_model(requests, cells, (width, height), scale, &staged)?;
	let model_path = work.join("atlas.rbxm");
	let writing = Instant::now();
	std::fs::write(&model_path, &model)?;
	let wrote = Instant::now();
	let out = work.join("out");
	// the directory is kept between calls: an earlier atlas's image must never be read as this one's
	for stale in ["render.png", "scene.json", "manifest.json", "glyphs.json", "glyphs.png"] {
		let _ = std::fs::remove_file(out.join(stale));
	}
	let empty = empty_project()?;
	if profile {
		let ms = |from: Instant, to: Instant| (to - from).as_secs_f64() * 1000.0;
		eprintln!("profile: r-interface atlas {width}x{height} of {} GUIs built in {:.1} ms (directory {:.1}, staging {:.1}, model {:.1}, write {:.1}, clear {:.1})", requests.len(), started.elapsed().as_secs_f64() * 1000.0, ms(started, staging), ms(staging, modelling), ms(modelling, writing), ms(writing, wrote), ms(wrote, Instant::now()));
	}
	let call = Instant::now();
	let atlas = Atlas { model: &model_path, viewport: format!("{logical_width}x{logical_height}"), scale: format!("{scale}"), glyph_scale: glyph_scale.map(|glyph_scale| format!("{glyph_scale}")), empty: &empty, out: &out, offline, play: None };
	// (an in-process r-interface leaves what it drew on the GPU)
	let (summary, pixels, texture, how) = match direct::render_on_gpu(r_interface, &atlas) {
		Some(drawn) => {
			let (summary, texture) = drawn?;
			(summary, None, Some(texture), "in process, on the GPU")
		}
		None => {
			let (summary, pixels, how) = direct::render_or_node(r_interface, &atlas)?;
			(summary, pixels, None, how)
		}
	};
	if profile {
		// (formatted whole first: stderr is unbuffered, and a JSON value writes itself a token at a time)
		let line = format!("profile: r-interface call {:.1} ms ({how}) seconds {} phases {} steps {}", call.elapsed().as_secs_f64() * 1000.0, summary["seconds"], summary["phases"], summary["pngSteps"]);
		eprintln!("{line}");
	}
	let mut report = Report::default();
	// an r-interface without --glyph-scale skips it (its service and its CLI alike) and draws as without it
	if atlas.glyph_scale.is_some() && !(summary.get("glyphScale").is_some_and(|v| v.as_f64().is_some()) || std::fs::read(out.join("scene.json")).is_ok_and(|scene| laid_out_at_glyph_scale(&scene))) {
		report.warnings.push(format!("r-interface at {} {OLD_R_INTERFACE_GLYPHS}", r_interface.display()));
	}
	// (only a render that sent world GUIs reads the scene for it)
	if requests.iter().any(|request| request.world.is_some()) && !drew_world_guis(&summary, || std::fs::read(out.join("scene.json")).ok()) {
		report.warnings.push(format!("r-interface at {} {OLD_R_INTERFACE_WORLD}", r_interface.display()));
	}
	report_problems(&summary, &mut report, "");
	report.reaches = if requests.iter().any(|request| request.world.is_some() && request.margins != [0; 4]) { reaches(&summary, requests.len(), || std::fs::read(out.join("scene.json")).ok()) } else { vec![None; requests.len()] };
	// (only a render that sent numbered frames reads the scene for them)
	if requests.iter().any(|request| request.frames > 0) {
		let said;
		(report.frames, said) = laid_frames(&summary, requests, cells, scale, || std::fs::read(out.join("scene.json")).ok());
		if !said {
			report.warnings.push(format!("r-interface at {} {OLD_R_INTERFACE_VIEWPORTS}", r_interface.display()));
		}
	} else {
		report.frames = vec![None; requests.len()];
	}
	// (nothing of it kept when a font was missing)
	let stable: Vec<bool> = stable.into_iter().map(|stable| stable && keepable(&summary)).collect();
	if let Some(texture) = texture {
		return atlas_cells(texture, sizes, cells, &stable, (width, height), report);
	}
	// the service's pixels as they came (r-interface 261164e on), else its render.png
	let (atlas_width, atlas_height, pixels) = match pixels {
		Some(pixels) => pixels,
		None => {
			let decode_start = Instant::now();
			let decoded = crate::output::decode_png(&out.join("render.png")).context("r-interface's render.png")?;
			if profile {
				eprintln!("profile: r-interface atlas decode {:.1} ms", decode_start.elapsed().as_secs_f64() * 1000.0);
			}
			decoded
		}
	};
	if (atlas_width, atlas_height) != (width, height) {
		bail!("r-interface drew the GUI atlas at {atlas_width}x{atlas_height}, expected {width}x{height}");
	}
	let page = requests.iter().any(|request| request.letters).then(|| super::gui_letters::Page::read(&out)).flatten();
	let mut images = Vec::with_capacity(requests.len());
	for (index, &(w, h)) in sizes.iter().enumerate() {
		let (cell_x, cell_y) = cells[index];
		let mut rgba = Vec::with_capacity((w * h * 4) as usize);
		// (cut back into its GUIs' images below)
		for row in cell_y..cell_y + h {
			let start = ((row * width + cell_x) * 4) as usize;
			rgba.extend_from_slice(&pixels[start..start + (w * 4) as usize]);
		}
		let letters = page.as_ref().filter(|_| requests[index].letters).and_then(|page| page.sheet(index, [cell_x, cell_y], [w, h], &rgba));
		images.push(Image { width: w, height: h, rgba, texture: None, stable: stable[index], frames: None, letters });
	}
	if profile {
		eprintln!("profile: r-interface atlas done in {:.1} ms, {:.1} after its call", started.elapsed().as_secs_f64() * 1000.0, call.elapsed().as_secs_f64() * 1000.0);
	}
	Ok((images, report))
}

/// Roblox's own GUI over a recording of play, for r-interface to draw ([`render_chrome`]): the fixture that puts the
/// recording's state in a play-mode client (scene::chrome::Chrome::drawn_by), the view in GUI pixels, the device pixels
/// per GUI pixel and the client's device.
pub struct Chrome<'a> {
	pub fixture: &'a [u8],
	pub canvas: [f32; 2],
	pub scale: f32,
	pub device: &'a str,
}

/// What a render's report says when the r-interface it found draws no Roblox GUI in play mode (r-interface v0.14.0 and older): the
/// recording's picture is drawn without it, as before.
pub const OLD_R_INTERFACE_CHROME: &str = "draws no Roblox GUI in play mode (r-interface v0.14.0 or older): the top bar, player list and health bar a Roblox client shows over a game are left out of recordings of play (update r-interface)";

/// [`OLD_R_INTERFACE_CHROME`] of an r-interface.
#[doc(hidden)]
pub fn old_r_interface_chrome(r_interface: &Path) -> String {
	format!("r-interface at {} {OLD_R_INTERFACE_CHROME}", r_interface.display())
}

/// What [`chrome_timing`] found of the r-interface builds asked in this process, by their [`revision`].
static TIMINGS: Mutex<Vec<(String, Option<Timing>)>> = Mutex::new(Vec::new());

/// The run [`chrome_timing`] asks an r-interface: a character hurt (a run's first hit, over by its 60th frame), then in its Heartbeats
/// chat turned off, the player list off and on, chat on and off in two frames running, a later hit, and one in its fade with
/// another three frames after.
const TIMING_FIXTURE: &str = r#"-- what an r-interface does with a run's calls and hits (r-object render::r_interface::chrome_timing)
return function()
	local StarterGui = game:GetService("StarterGui")
	local Character = Instance.new("Model")
	local Humanoid = Instance.new("Humanoid")
	Humanoid.Parent = Character
	Character.Parent = workspace
	game:GetService("Players").LocalPlayer.Character = Character
	local Drawn = Instance.new("IntValue")
	local Changes = {
		[2] = function() Humanoid.Health = 90 end,
		[62] = function() StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Chat, false) end,
		[80] = function() StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.PlayerList, false) end,
		[90] = function() StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.PlayerList, true) end,
		[102] = function() StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Chat, true) end,
		[103] = function() StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Chat, false) end,
		[114] = function() Humanoid.Health = 70 end,
		[134] = function() Humanoid.Health = 50 end,
		[137] = function() Humanoid.Health = 30 end,
	}
	local Frame = 0
	local Connection = game:GetService("RunService").Heartbeat:Connect(function()
		Frame += 1
		Drawn.Value = Frame
		local Change = Changes[Frame]
		if Change then Change() end
	end)
	return function() Connection:Disconnect() end
end
"#;

/// The frames it draws, from the 60th on.
#[doc(hidden)]
pub const TIMING_FRAMES: u32 = 83;

/// An r-interface's timing from the frames of [`TIMING_FIXTURE`] drawn (the first is the 60th) that show the same as the frame before
/// them; `None` when all do: Roblox's own GUI is not drawn.
#[doc(hidden)]
pub fn timing_of(repeats: &[u32]) -> Option<Timing> {
	let changes = |frame: u32| !repeats.contains(&(frame - 60));
	if !(61..60 + TIMING_FRAMES).any(changes) {
		return None;
	}
	Some(Timing {
		// its first step, the frame of the call or the one after
		chat: !changes(62) && changes(63),
		// the list comes back
		calls: !changes(90) && changes(91),
		// the flash comes up over six frames, then shows the same in two more: they end a frame later
		hits: changes(120) && !changes(122),
		// the second hit of two starts it again, or the first one's comes up to its end (then shows the same in two more)
		bursts: changes(140) && !changes(141),
		// chat off has eight steps from where it settles; those of on and off a frame apart are nearly one another's, over by the
		// seventh
		adds: changes(104) && !changes(110),
	})
}

/// What `r-interface` does with a run's calls and hits, `None` when it draws no Roblox GUI in play mode (v0.14.0 and older:
/// [`OLD_R_INTERFACE_CHROME`]). r-interface's builds differ in it and its version and scene.json do not say so: one short run does, once a
/// build (kept in `base` and by this process).
#[doc(hidden)]
pub fn chrome_timing(r_interface: &Installation, base: &Path, offline: bool) -> Result<Option<Timing>> {
	let mut known = TIMINGS.lock();
	let find = |known: &[(String, Option<Timing>)], build: &str| known.iter().find(|(of, _)| of == build).map(|(_, timing)| *timing);
	let build = revision(r_interface);
	if let Some(timing) = find(&known, &build) {
		return Ok(timing);
	}
	let file = base.join("chrome-timing.json");
	if build != "unbuilt"
		&& let Some(timing) = std::fs::read(&file).ok().and_then(|bytes| serde_json::from_slice::<Option<Timing>>(&bytes).ok())
	{
		known.push((build, timing));
		return Ok(timing);
	}
	let slot = Slot::take();
	let work = plain(&slot.directory(base));
	std::fs::create_dir_all(&work).with_context(|| format!("creating {}", work.display()))?;
	let fixture = work.join("chrome-timing.luau");
	std::fs::write(&fixture, TIMING_FIXTURE)?;
	let out = work.join("chrome-timing");
	let empty = plain(&crate::output::state_dir().join("guis").join("project"));
	std::fs::create_dir_all(&empty)?;
	let play = Play { device: "desktop", sequence: Some(Sequence { frames: TIMING_FRAMES, images: false }) };
	let run = Atlas { model: &fixture, viewport: "640x360".into(), scale: "1".into(), glyph_scale: None, empty: &empty, out: &out, offline, play: Some(play) };
	let call = Instant::now();
	let (summary, how) = draw_sequence(r_interface, &run)?;
	let _ = std::fs::remove_dir_all(&out);
	let repeats: Vec<u32> = summary["repeats"].as_array().context("r-interface's sequence said nothing of its frames")?.iter().filter_map(|index| Some(index.as_u64()? as u32)).collect();
	let timing = timing_of(&repeats);
	if std::env::var_os("R_OBJECT_PROFILE").is_some() {
		eprintln!("profile: r-interface chrome timing {timing:?} {:.1} ms ({how})", call.elapsed().as_secs_f64() * 1000.0);
	}
	// (r-interface may have rebuilt itself for it)
	let drawn_by = revision(r_interface);
	if drawn_by == build && build != "unbuilt" {
		let _ = crate::output::write_atomic(&file, &serde_json::to_vec(&timing)?);
	}
	known.push((drawn_by, timing));
	Ok(timing)
}

/// Whether what a call drew may be kept under its GUIs' keys (on disk, in the store and in the GPU cache): not when
/// r-interface found no font for some of its text. That text is left out of the image, and a key says what the GUI is,
/// not which fonts the machine had: kept, the image without its text would stand for the GUI once its fonts are found
/// (a BillboardGui's label drawn blank with no Roblox content folder stayed blank after `R_OBJECT_ROBLOX_CONTENT` was
/// set).
fn keepable(summary: &serde_json::Value) -> bool {
	summary["missingFonts"].as_array().is_none_or(Vec::is_empty)
}

/// What a call's summary says went wrong, as a report's warnings (`of`: in what, after script errors).
fn report_problems(summary: &serde_json::Value, report: &mut Report, of: &str) {
	for (key, label) in [("missingImages", "missing image"), ("missingFonts", "missing font"), ("renderErrors", "render error")] {
		for entry in summary[key].as_array().into_iter().flatten() {
			report.warnings.push(format!("r-interface: {label}: {}", entry.as_str().map(str::to_string).unwrap_or_else(|| entry.to_string())));
		}
	}
	if summary["scriptErrors"].as_u64().unwrap_or(0) > 0 {
		report.warnings.push(format!("r-interface: {} script errors{of}", summary["scriptErrors"]));
	}
}

/// Roblox's own GUI drawn by r-interface as a play-mode client running `chrome`'s fixture draws it, alone over a transparent
/// background: the image of the view (`canvas` at `scale`, straight alpha). `base` holds the work directories
/// (`<base>/work`).
pub fn render_chrome(r_interface: &Installation, chrome: &Chrome, base: &Path, offline: bool) -> Result<(Image, Report)> {
	let mut report = Report::default();
	let slot = Slot::take();
	let work = plain(&slot.directory(base));
	std::fs::create_dir_all(&work).with_context(|| format!("creating {}", work.display()))?;
	let fixture = work.join("chrome.luau");
	std::fs::write(&fixture, chrome.fixture)?;
	let out = work.join("chrome");
	for stale in ["render.png", "scene.json", "manifest.json"] {
		let _ = std::fs::remove_file(out.join(stale));
	}
	let empty = plain(&crate::output::state_dir().join("guis").join("project"));
	std::fs::create_dir_all(&empty)?;
	let (width, height) = image_size(chrome.canvas, chrome.scale, [0, 0]);
	let scale = chrome.scale as f64;
	let run = Atlas {
		model: &fixture,
		viewport: format!("{}x{}", width as f64 / scale, height as f64 / scale),
		scale: format!("{}", chrome.scale),
		glyph_scale: None,
		empty: &empty,
		out: &out,
		offline,
		play: Some(Play { device: chrome.device, sequence: None }),
	};
	let call = Instant::now();
	let (summary, pixels, how) = direct::render_or_node(r_interface, &run)?;
	if std::env::var_os("R_OBJECT_PROFILE").is_some() {
		eprintln!("profile: r-interface chrome {width}x{height} {:.1} ms ({how}) seconds {}", call.elapsed().as_secs_f64() * 1000.0, summary["seconds"]);
	}
	report_problems(&summary, &mut report, " in Roblox's own GUI");
	let (drawn_width, drawn_height, rgba) = match pixels {
		Some(pixels) => pixels,
		None => crate::output::decode_png(&out.join("render.png")).context("r-interface's render.png")?,
	};
	if (drawn_width, drawn_height) != (width, height) {
		bail!("r-interface drew Roblox's own GUI at {drawn_width}x{drawn_height}, expected {width}x{height}");
	}
	Ok((Image { width, height, rgba, texture: None, stable: keepable(&summary), frames: None, letters: None }, report))
}

/// Several states of Roblox's own GUI for r-interface to draw in one run ([`render_chrome_run`]): the fixture that goes through them
/// (scene::chrome::Run), the view in GUI pixels, the device pixels per GUI pixel, the client's device, the frames the run
/// draws, and those of them wanted.
#[doc(hidden)]
pub struct ChromeRun<'a> {
	pub fixture: &'a [u8],
	pub canvas: [f32; 2],
	pub scale: f32,
	pub device: &'a str,
	pub frames: u32,
	pub wanted: &'a [u32],
}

/// Whether r-interface draws a view of this size frame by frame ([`render_chrome_run`]): its frames have an even width and height.
#[doc(hidden)]
pub fn draws_runs(canvas: [f32; 2], scale: f32) -> bool {
	let (width, height) = image_size(canvas, scale, [0, 0]);
	width % 2 == 0 && height % 2 == 0
}

/// Roblox's own GUI in several states, drawn by one `r-interface sequence` of a run that goes through them: the wanted frames'
/// images, each as [`render_chrome`] of its state draws it (r-interface's frames are its renders of their moments).
#[doc(hidden)]
pub fn render_chrome_run(r_interface: &Installation, chrome: &ChromeRun, base: &Path, offline: bool) -> Result<(Vec<Image>, Report)> {
	let mut report = Report::default();
	let slot = Slot::take();
	let work = plain(&slot.directory(base));
	std::fs::create_dir_all(&work).with_context(|| format!("creating {}", work.display()))?;
	let fixture = work.join("chrome-run.luau");
	std::fs::write(&fixture, chrome.fixture)?;
	let out = work.join("chrome-run");
	let _ = std::fs::remove_dir_all(&out);
	let empty = plain(&crate::output::state_dir().join("guis").join("project"));
	std::fs::create_dir_all(&empty)?;
	let (width, height) = image_size(chrome.canvas, chrome.scale, [0, 0]);
	let scale = chrome.scale as f64;
	let run = Atlas {
		model: &fixture,
		viewport: format!("{}x{}", width as f64 / scale, height as f64 / scale),
		scale: format!("{}", chrome.scale),
		glyph_scale: None,
		empty: &empty,
		out: &out,
		offline,
		play: Some(Play { device: chrome.device, sequence: Some(Sequence { frames: chrome.frames, images: true }) }),
	};
	let call = Instant::now();
	let (summary, how) = draw_sequence(r_interface, &run)?;
	let profile = std::env::var_os("R_OBJECT_PROFILE").is_some();
	if profile {
		eprintln!("profile: r-interface chrome run of {} frames, {} wanted, {width}x{height} {:.1} ms ({how}) seconds {}", chrome.frames, chrome.wanted.len(), call.elapsed().as_secs_f64() * 1000.0, summary["seconds"]);
	}
	if summary["size"] != serde_json::json!([width, height]) {
		bail!("r-interface drew Roblox's own GUI at {}, expected {width}x{height}", summary["size"]);
	}
	report_problems(&summary, &mut report, " in Roblox's own GUI");
	let stable = keepable(&summary);
	let decode = Instant::now();
	use rayon::prelude::*;
	let images: Vec<Result<Image>> = chrome
		.wanted
		.par_iter()
		.map(|frame| {
			let file = out.join("frames").join(format!("{frame:05}.png"));
			let (drawn_width, drawn_height, rgba) = crate::output::decode_png(&file).with_context(|| format!("r-interface's {}", file.display()))?;
			if (drawn_width, drawn_height) != (width, height) {
				bail!("r-interface drew Roblox's own GUI at {drawn_width}x{drawn_height}, expected {width}x{height}");
			}
			Ok(Image { width, height, rgba, texture: None, stable, frames: None, letters: None })
		})
		.collect();
	let _ = std::fs::remove_dir_all(&out);
	if profile {
		eprintln!("profile: r-interface chrome run's {} frames decoded in {:.1} ms", chrome.wanted.len(), decode.elapsed().as_secs_f64() * 1000.0);
	}
	Ok((images.into_iter().collect::<Result<Vec<_>>>()?, report))
}

/// One atlas for r-interface: the model, its logical viewport, scale and glyph scale, the empty project and the
/// output directory; or, with `play`, a play-mode run of a fixture ([`render_chrome`]).
#[doc(hidden)]
pub struct Atlas<'a> {
	/// The model (`--model`), or with `play` the fixture (`--fixture`).
	#[doc(hidden)]
	pub model: &'a Path,
	#[doc(hidden)]
	pub viewport: String,
	#[doc(hidden)]
	pub scale: String,
	/// `--glyph-scale`: the scale its GUIs are laid out and their text rasterised at (none: `scale`).
	#[doc(hidden)]
	pub glyph_scale: Option<String>,
	#[doc(hidden)]
	pub empty: &'a Path,
	#[doc(hidden)]
	pub out: &'a Path,
	#[doc(hidden)]
	pub offline: bool,
	#[doc(hidden)]
	pub play: Option<Play<'a>>,
}

/// A play-mode run (Roblox's own GUI over a recording of play): the client's device, and whether it draws its frames
/// ([`render_chrome_run`]) rather than one.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct Play<'a> {
	#[doc(hidden)]
	pub device: &'a str,
	#[doc(hidden)]
	pub sequence: Option<Sequence>,
}

/// The frames a run draws from [`CHROME_TIME`] on, 60 a second, and whether it writes their images.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct Sequence {
	#[doc(hidden)]
	pub frames: u32,
	#[doc(hidden)]
	pub images: bool,
}

/// The fixture's frame a play-mode run draws ([`render_chrome`]): `--time 1`, 60 frames after its mount
/// (scene::chrome::WINDOW).
const CHROME_TIME: &str = "1";

impl Atlas<'_> {
	/// The arguments that say how it is drawn, the same through Node (`r-interface render`) and to the service
	/// (`engine`): its viewport, scale and glyph scale, at time 0 over a transparent background; a play-mode
	/// run at [`CHROME_TIME`] as a client of its device.
	#[doc(hidden)]
	pub fn draw_args(&self) -> Vec<String> {
		let mut args = vec!["--viewport".to_string(), self.viewport.clone(), "--scale".to_string(), self.scale.clone()];
		if let Some(glyph_scale) = &self.glyph_scale {
			args.extend(["--glyph-scale".to_string(), glyph_scale.clone()]);
		}
		match self.play {
			None => args.extend(["--time", "0"].map(str::to_string)),
			Some(play) if play.sequence.is_none() => args.extend(["--time", CHROME_TIME].map(str::to_string)),
			Some(_) => {}
		}
		args.extend(["--background", "transparent"].map(str::to_string));
		if let Some(play) = self.play {
			args.extend(["--mode", "play", "--device", play.device].map(str::to_string));
		}
		args
	}

	/// The frames it draws, when it draws more than one.
	fn sequence(&self) -> Option<Sequence> {
		self.play.and_then(|play| play.sequence)
	}

	/// How r-interface takes its source: a model, or a play-mode run's fixture.
	fn source_flag(&self) -> &'static str {
		if self.play.is_some() { "--fixture" } else { "--model" }
	}
}

/// [`through_node`], after checking that it drew a transparent background.
fn render_through_node(r_interface: &Path, atlas: &Atlas) -> Result<serde_json::Value> {
	let summary = through_node(r_interface, atlas)?;
	// an r-interface without transparent backgrounds paints its default colour behind everything (the scene
	// is written compact, keys sorted)
	let scene = std::fs::read_to_string(atlas.out.join("scene.json")).context("r-interface's scene.json")?;
	if !scene.contains("\"background\":null") {
		bail!("r-interface at {} has no transparent backgrounds (update it)", r_interface.display());
	}
	Ok(summary)
}

/// The Roblox `content` folder an r-interface that r-object starts reads its fonts and built-in textures from:
/// r-interface's own `R_INTERFACE_ROBLOX_CONTENT` when it is set (`None`: nothing to add), else r-object's
/// `R_OBJECT_ROBLOX_CONTENT`, so a content folder named for r-object alone is r-interface's too (without it, GUI text
/// found no font and was not drawn).
fn content_for_r_interface(r_interface: Option<std::ffi::OsString>, r_object: Option<std::ffi::OsString>) -> Option<std::ffi::OsString> {
	if r_interface.is_some_and(|value| !value.is_empty()) {
		return None;
	}
	r_object.filter(|value| !value.is_empty())
}

/// [`content_for_r_interface`] set on the command that starts r-interface.
#[doc(hidden)]
pub fn pass_content(command: &mut Command, r_interface: Option<std::ffi::OsString>, r_object: Option<std::ffi::OsString>) {
	if let Some(content) = content_for_r_interface(r_interface, r_object) {
		command.env("R_INTERFACE_ROBLOX_CONTENT", content);
	}
}

/// A run's frames ([`Sequence`]) drawn into its output directory: what its summary says of them, and what drew it.
fn draw_sequence(r_interface: &Installation, atlas: &Atlas) -> Result<(serde_json::Value, &'static str)> {
	if r_interface.is_program() {
		return Ok((through_program(r_interface, atlas)?, "program"));
	}
	if let Some(summary) = direct::sequence(r_interface, atlas) {
		return Ok((summary, "service"));
	}
	let summary = through_node(r_interface, atlas)?;
	direct::found_after_node(r_interface);
	Ok((summary, "node"))
}

/// `r-interface render --model` (or a run's `r-interface sequence`) by the release program itself, in a process of its own: the
/// summary cli/r-interface.mjs would print, made from the result it prints and the files it wrote. Fails on a render not
/// drawn over a transparent background.
fn through_program(r_interface: &Installation, atlas: &Atlas) -> Result<serde_json::Value> {
	let started = Instant::now();
	let mut command = r_interface.command();
	draw_arguments(&mut command, atlas);
	command.arg("--dir").arg(atlas.out);
	let result = run(command, r_interface)?;
	let seconds = started.elapsed().as_secs_f64();
	match atlas.sequence() {
		Some(_) => Ok(direct::sequence_summary(&result, seconds)),
		None => direct::summary(r_interface, atlas.out, &result, seconds),
	}
}

/// The command, the source, the view and the empty project of `atlas`, the same through Node and to the program.
#[doc(hidden)]
pub fn draw_arguments(command: &mut Command, atlas: &Atlas) {
	command
		.arg(if atlas.sequence().is_some() { "sequence" } else { "render" })
		.arg(atlas.source_flag())
		.arg(atlas.model)
		.args(atlas.draw_args())
		.arg("--roots")
		.arg(atlas.empty)
		.arg("--no-snapshots");
	if let Some(sequence) = atlas.sequence() {
		command.args(["--from", CHROME_TIME, "--fps", "60", "--no-video", "--frames"]).arg(sequence.frames.to_string());
		if !sequence.images {
			command.arg("--no-png");
		}
	}
	if atlas.offline {
		command.arg("--offline");
	}
}

/// `r-interface render --model` (or a run's `r-interface sequence`) through Node (which starts or replaces r-interface's render service as
/// needed); the summary it prints.
fn through_node(r_interface: &Path, atlas: &Atlas) -> Result<serde_json::Value> {
	let mut command = Command::new(node());
	r_object_assets::hide_api_key(&mut command);
	command.arg(r_interface.join("cli").join("r-interface.mjs"));
	draw_arguments(&mut command, atlas);
	command.arg("--out").arg(atlas.out).arg("--json").current_dir(r_interface);
	run(command, &node())
}

/// Runs a `command` of r-interface's (`by`: the program it starts) and returns the JSON line it prints.
fn run(mut command: Command, by: &Path) -> Result<serde_json::Value> {
	command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
	// the Vulkan drivers a render service was started with are its own (service::RememberedGpu): r-interface
	// chooses its GPU among all of them, as always
	if std::env::var_os("R_OBJECT_VULKAN_ADAPTER").is_some() {
		command.env_remove("VK_LOADER_DRIVERS_SELECT").env_remove("R_OBJECT_VULKAN_ADAPTER");
	}
	// and the layers r-object turned off for its own device (render::gpu) are r-interface's to choose
	for name in super::gpu::own_loader_settings() {
		command.env_remove(name);
	}
	// r-interface reads the account cookie itself; only the path of r-object's cookie file is passed on
	if std::env::var_os("R_INTERFACE_COOKIE_ENV").is_none()
		&& let Some(path) = std::env::var_os("R_OBJECT_COOKIE_ENV")
	{
		command.env("R_INTERFACE_COOKIE_ENV", path);
	}
	pass_content(&mut command, std::env::var_os("R_INTERFACE_ROBLOX_CONTENT"), std::env::var_os("R_OBJECT_ROBLOX_CONTENT"));
	no_window(&mut command);
	// r-interface's native helper outlives the call: it must not take this process's stdout along
	crate::private_std_handles();
	let mut child = command.spawn().with_context(|| format!("starting {} for r-interface", by.display()))?;
	// a first run after an r-interface update builds its native app (minutes)
	let deadline = Instant::now() + Duration::from_secs(600);
	let mut stdout = child.stdout.take().context("r-interface stdout")?;
	let mut stderr = child.stderr.take().context("r-interface stderr")?;
	let reader = std::thread::spawn(move || {
		let mut text = String::new();
		let _ = stdout.read_to_string(&mut text);
		text
	});
	let errors = std::thread::spawn(move || {
		let mut text = String::new();
		let _ = stderr.read_to_string(&mut text);
		text
	});
	let status = loop {
		if let Some(status) = child.try_wait()? {
			break status;
		}
		if Instant::now() > deadline {
			let _ = child.kill();
			bail!("r-interface did not finish within 10 minutes");
		}
		std::thread::sleep(Duration::from_millis(5));
	};
	let stdout = reader.join().unwrap_or_default();
	let stderr = errors.join().unwrap_or_default();
	let tail = |text: &str| text.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join(" | ");
	if !status.success() {
		bail!("r-interface failed ({status}): {}", tail(&stderr));
	}
	let Some(summary) = stdout.lines().rev().find_map(|line| serde_json::from_str::<serde_json::Value>(line).ok()) else {
		bail!("r-interface printed no summary: {} {}", tail(&stdout), tail(&stderr));
	};
	Ok(summary)
}

/// Atlases straight to r-interface's render service (native/src/serve.rs), as cli/client.mjs sends a
/// `r-interface render`: `POST /render {argv, out, png, offline, env}` with the engine arguments cli/r-interface.mjs
/// builds for `--model`, then the summary cli/r-interface.mjs would print, made from the scene and manifest
/// the service wrote. Used only once a Node call started or confirmed the service: it must answer
/// as this checkout's with r-interface's state dir, running the native app its manifest names (a rebuilt
/// engine goes back through Node, which replaces the service).
#[doc(hidden)]
pub mod direct {
	use super::*;

	/// An image's width, height and straight-alpha RGBA rows.
	type Rows = (u32, u32, Vec<u8>);
	/// An atlas drawn: its summary, its pixels where they came back with it (else in its render.png), and what drew it.
	type Drawn = (serde_json::Value, Option<Rows>, &'static str);
	use crate::service::{http, token};

	/// Environment variables r-interface's engine reads (cli/client.mjs ENGINE_ENV): sent as they are in this
	/// process, as Node sends its own.
	const ENGINE_ENV: [&str; 20] = [
		"R_INTERFACE_CAMERA",
		"R_INTERFACE_CLOCK",
		"R_INTERFACE_ENGINE_DUMP",
		"R_INTERFACE_ENGINE_TIMINGS",
		"R_INTERFACE_EPOCH",
		"R_INTERFACE_FONT_ROOT",
		"R_INTERFACE_HINTED_MAX_SIZE",
		"R_INTERFACE_LAYOUT_STATS",
		"R_INTERFACE_LUAU_PROFILE",
		"R_INTERFACE_ASSET_MB",
		"R_INTERFACE_ORDER",
		"R_INTERFACE_PLACE_ID",
		"R_INTERFACE_PLAYER",
		"R_INTERFACE_PLAYER_DISPLAY",
		"R_INTERFACE_PLAYER_ID",
		"R_INTERFACE_PROFILE_CALLBACKS",
		"R_INTERFACE_REAL_CLOCK",
		"R_INTERFACE_ROBLOX_CONTENT",
		"R_INTERFACE_ROTATION_CLIPPING",
		"R_INTERFACE_VERBOSE",
	];

	/// The service found for a checkout: its port, the native app build it runs, and its nonce (what a
	/// request's proof is made for, learned from its first refusal; none from a service before tokens).
	#[derive(Clone)]
	struct Found {
		port: u16,
		build: String,
		nonce: Option<String>,
	}

	/// The header r-interface's render service wants a proof in (native/src/serve.rs, as r-object's, service::token).
	const TOKEN_HEADER: &str = "X-R-Interface-Token";

	/// The header lines of a request to r-interface's service at `port`: `X-R-Interface: 1`, and with the service's
	/// `nonce` the proof made from r-interface's token (`<r-interface state dir>/services/service.token`, readable by this
	/// account alone): the token itself never leaves its file.
	#[doc(hidden)]
	pub fn r_interface_header(r_interface: &Path, port: u16, nonce: Option<&str>) -> String {
		let proof = nonce.and_then(|nonce| token::read(&state_dir(r_interface).join("services")).map(|token| token::proof(&token, port, nonce)));
		match proof {
			Some(proof) => format!("X-R-Interface: 1\r\n{TOKEN_HEADER}: {proof}"),
			None => "X-R-Interface: 1".into(),
		}
	}

	/// A request to r-interface's service at `port`, with the proof for `nonce`. A service that refuses it for
	/// want of a good proof names its nonce (a service before tokens never does): the request is sent
	/// once more with the proof for that one, and `nonce` keeps it for the requests after.
	#[doc(hidden)]
	pub fn ask(r_interface: &Path, port: u16, nonce: &mut Option<String>, method: &str, target: &str, body: &[u8], timeout: Duration) -> Result<(u16, Option<String>, Vec<u8>)> {
		let answer = http::request_typed(port, method, target, &r_interface_header(r_interface, port, nonce.as_deref()), body, timeout)?;
		let named = (answer.0 == 403).then(|| serde_json::from_slice::<serde_json::Value>(&answer.2).ok()).flatten().and_then(|json| json["nonce"].as_str().map(str::to_string));
		match named {
			Some(named) if nonce.as_deref() != Some(named.as_str()) => {
				*nonce = Some(named);
				http::request_typed(port, method, target, &r_interface_header(r_interface, port, nonce.as_deref()), body, timeout)
			}
			_ => Ok(answer),
		}
	}

	static FOUND: Mutex<Option<HashMap<PathBuf, Found>>> = Mutex::new(None);
	/// Serializes initial service discovery / cold Node startup so concurrent GUI workers never
	/// spawn multiple Node processes simultaneously when a fresh r-object process first talks to r-interface.
	static STARTUP: Mutex<()> = Mutex::new(());

	fn lookup_or_discover(r_interface: &Path) -> Option<Found> {
		if let Some(found) = FOUND.lock().as_ref().and_then(|known| known.get(r_interface).cloned()) {
			return Some(found);
		}
		let _guard = STARTUP.lock();
		if let Some(found) = FOUND.lock().as_ref().and_then(|known| known.get(r_interface).cloned()) {
			return Some(found);
		}
		let found = find(r_interface)?;
		FOUND.lock().get_or_insert_with(HashMap::new).insert(r_interface.to_path_buf(), found.clone());
		Some(found)
	}

	/// Renders via r-interface's running service (discovering an already-running one on first call without
	/// spawning Node), falling back to a single serialized Node invocation to start or replace it.
	pub(super) fn render_or_node(r_interface: &Installation, atlas: &Atlas) -> Result<Drawn> {
		if let Some(drawer) = super::in_process() {
			if atlas.sequence().is_some() {
				bail!("{} draws no sequences", drawer.name());
			}
			let started = Instant::now();
			let argv: Vec<String> = engine_argv(r_interface, atlas).into_iter().skip(1).collect();
			let (result, rows) = drawer.render(&argv, atlas.out, atlas.offline)?;
			let (summary, pixels) = pixel_summary(&result, rows, started.elapsed().as_secs_f64()).with_context(|| format!("{} drew no transparent image of the expected size", drawer.name()))?;
			return Ok((summary, Some(pixels), "in process"));
		}
		if r_interface.is_program() {
			return Ok((through_program(r_interface, atlas)?, None, "program"));
		}
		if let Some((summary, pixels)) = render(r_interface, atlas) {
			return Ok((summary, pixels, "service"));
		}
		if disabled() {
			let summary = render_through_node(r_interface, atlas)?;
			return Ok((summary, None, "node"));
		}
		let _guard = STARTUP.lock();
		// Another worker may have started the service while we waited.
		let known = FOUND.lock().as_ref().and_then(|map| map.get(&r_interface.path).cloned());
		if let Some(found) = known
			&& let Some((summary, pixels)) = render_with_found(r_interface, atlas, found)
		{
			return Ok((summary, pixels, "service"));
		}
		let summary = render_through_node(r_interface, atlas)?;
		found_after_node(r_interface);
		Ok((summary, None, "node"))
	}

	fn disabled() -> bool {
		std::env::var("R_OBJECT_R_INTERFACE_DIRECT").is_ok_and(|value| value == "0") || ["R_INTERFACE_ISOLATED", "R_INTERFACE_NO_SERVICE"].iter().any(|name| std::env::var(name).is_ok_and(|value| !value.is_empty() && value != "0"))
	}

	/// Node's `path.resolve` of a directory compared on Windows: case-insensitively.
	fn normalized(path: &Path) -> String {
		let text = plain(path).to_string_lossy().trim_end_matches(['\\', '/']).to_string();
		if cfg!(windows) { text.to_lowercase() } else { text }
	}

	/// The ports r-interface's client tries for a checkout and state dir (cli/client.mjs servicePorts): the
	/// first 8 hex digits of sha256("<root>\0<state dir>"), 4180 + (hash + i · 97) mod 400.
	pub(super) fn ports(r_interface: &Path) -> Vec<u16> {
		if let Some(port) = std::env::var("R_INTERFACE_SERVE_PORT").ok().and_then(|value| value.trim().parse::<u16>().ok()).filter(|port| *port > 0) {
			return vec![port];
		}
		let digest = crate::service::token::sha256(format!("{}\0{}", normalized(r_interface), normalized(&state_dir(r_interface))).as_bytes());
		let hash = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]) as u64;
		(0..4).map(|index| (4180 + (hash + index * 97) % 400) as u16).collect()
	}

	/// The native app's executable file name and build fingerprint, from its manifest.
	fn current_build(r_interface: &Path) -> Option<(String, String)> {
		let manifest = native_manifest(r_interface)?;
		Some((manifest["executable"].as_str()?.to_string(), manifest["buildFingerprint"].as_str()?.to_string()))
	}

	/// Whether a service's answer is this checkout's, with r-interface's state dir.
	fn owns(json: &serde_json::Value, r_interface: &Path) -> bool {
		let same = |key: &str, path: &Path| json[key].as_str().is_some_and(|text| normalized(Path::new(text)) == normalized(path));
		same("root", r_interface) && same("stateDir", &state_dir(r_interface))
	}

	/// Looks for this checkout's service on its ports: one answering as this checkout's and running
	/// the native app the manifest names. Probes candidate ports in parallel so closed loopback
	/// ports do not stack connect timeouts sequentially when no service is running yet.
	fn find(r_interface: &Path) -> Option<Found> {
		let (executable, build) = current_build(r_interface)?;
		let candidates = ports(r_interface);
		let probe = |port: u16| -> Option<Found> {
			let mut nonce = None;
			let (200, _, body) = ask(r_interface, port, &mut nonce, "GET", "/health", b"", Duration::from_millis(1500)).ok()? else {
				return None;
			};
			let json = serde_json::from_slice::<serde_json::Value>(&body).ok()?;
			let runs = json["executable"].as_str().and_then(|path| Path::new(path).file_name().map(|name| name.to_string_lossy().to_string()));
			if json["service"] == "r-interface-serve" && owns(&json, r_interface) && runs.is_some_and(|name| name.eq_ignore_ascii_case(&executable)) {
				Some(Found { port, build: build.clone(), nonce })
			} else {
				None
			}
		};
		if candidates.len() <= 1 {
			return candidates.first().copied().and_then(probe);
		}
		std::thread::scope(|scope| {
			let handles: Vec<_> = candidates.into_iter().map(|port| scope.spawn(move || probe(port))).collect();
			handles.into_iter().filter_map(|handle| handle.join().ok().flatten()).next()
		})
	}

	/// After a call through Node (which starts or replaces the service): finds the service for the
	/// calls after it.
	pub(super) fn found_after_node(r_interface: &Path) {
		if disabled() {
			return;
		}
		let found = find(r_interface);
		let mut known = FOUND.lock();
		let known = known.get_or_insert_with(HashMap::new);
		match found {
			Some(found) => {
				known.insert(r_interface.to_path_buf(), found);
			}
			None => {
				known.remove(r_interface);
			}
		}
	}

	fn forget(r_interface: &Path) {
		if let Some(known) = FOUND.lock().as_mut() {
			known.remove(r_interface);
		}
	}

	/// The atlas drawn by the service, with the summary cli/r-interface.mjs would print and, from a service that
	/// answers with them (`"pixels": "rgba"`), its straight-alpha RGBA rows (width, height, bytes: no
	/// PNG encoded there and decoded here; an older service writes render.png); `None` when the service
	/// cannot be used for it (not found yet, a newer engine build, an error): the caller goes through
	/// Node, which also renders without a service.
	pub(super) fn render(r_interface: &Path, atlas: &Atlas) -> Option<(serde_json::Value, Option<(u32, u32, Vec<u8>)>)> {
		if disabled() {
			return None;
		}
		let found = lookup_or_discover(r_interface)?;
		render_with_found(r_interface, atlas, found)
	}

	fn render_with_found(r_interface: &Path, atlas: &Atlas, found: Found) -> Option<(serde_json::Value, Option<(u32, u32, Vec<u8>)>)> {
		let body = serde_json::json!({"argv": engine_argv(r_interface, atlas), "out": atlas.out.to_string_lossy(), "png": true, "pixels": "rgba", "files": atlas.play.is_some(), "offline": atlas.offline, "env": engine_env()});
		let started = Instant::now();
		let (status, content_type, mut reply) = post_with(r_interface, "/render", &body, found)?;
		// the JSON line, then the rows
		let pixels = content_type.as_deref() == Some(PIXELS);
		let rows = if pixels {
			let line = reply.iter().position(|&byte| byte == b'\n')?;
			let rows = reply.split_off(line + 1);
			reply.truncate(line);
			rows
		} else {
			Vec::new()
		};
		let json: serde_json::Value = serde_json::from_slice(&reply).ok()?;
		if status != 200 || !owns(&json, r_interface) {
			forget(r_interface);
			return None;
		}
		let result = &json["result"];
		let seconds = started.elapsed().as_secs_f64();
		if !pixels {
			return summary(r_interface, atlas.out, result, seconds).ok().map(|summary| (summary, None));
		}
		pixel_summary(result, rows, seconds).map(|(summary, pixels)| (summary, Some(pixels)))
	}

	/// The summary and the pixels of a render answered with its pixels: none unless it drew `width` x `height` over a
	/// transparent background.
	/// [`render_or_node`] by an in-process r-interface that leaves what it drew on the GPU ([`super::InProcess::render_texture`]): the
	/// summary and the atlas texture; None without such a drawer.
	pub(super) fn render_on_gpu(r_interface: &Path, atlas: &Atlas) -> Option<Result<(serde_json::Value, std::sync::Arc<wgpu::Texture>)>> {
		let drawer = super::in_process()?;
		if atlas.sequence().is_some() {
			return None;
		}
		let started = Instant::now();
		let argv: Vec<String> = engine_argv(r_interface, atlas).into_iter().skip(1).collect();
		let drawn = drawer.render_texture(&argv, atlas.out, atlas.offline)?;
		Some(drawn.and_then(|(result, texture)| {
			let size = (result["width"].as_u64(), result["height"].as_u64());
			let summary = drawn_summary(&result, started.elapsed().as_secs_f64())
				.filter(|_| size == (Some(u64::from(texture.width())), Some(u64::from(texture.height()))))
				.with_context(|| format!("{} drew no transparent image of the expected size", drawer.name()))?;
			Ok((summary, std::sync::Arc::new(texture)))
		}))
	}

	fn pixel_summary(result: &serde_json::Value, rows: Vec<u8>, seconds: f64) -> Option<(serde_json::Value, Rows)> {
		let (width, height) = (result["width"].as_u64()? as u32, result["height"].as_u64()? as u32);
		if rows.len() != width as usize * height as usize * 4 {
			return None;
		}
		Some((drawn_summary(result, seconds)?, (width, height, rows)))
	}

	/// The summary of an in-process render, as the service's: none of one not drawn over a transparent background.
	pub(super) fn drawn_summary(result: &serde_json::Value, seconds: f64) -> Option<serde_json::Value> {
		if result["summary"]["transparent"] != serde_json::Value::Bool(true) {
			return None;
		}
		let drawn = &result["summary"];
		let summary = serde_json::json!({
			"missingImages": drawn["missingImages"].as_array().cloned().unwrap_or_default(),
			"missingFonts": drawn["missingFonts"].as_array().cloned().unwrap_or_default(),
			"scriptErrors": drawn["scriptErrors"],
			"renderErrors": result["renderErrors"].as_array().cloned().unwrap_or_default(),
			"glyphScale": drawn["glyphScale"],
			"worldGuis": drawn["worldGuis"],
			"worldReach": drawn["worldReach"],
			"viewports": drawn["viewports"],
			"seconds": (seconds * 1000.0).round() / 1000.0,
			"phases": result["phases"],
			"pngSteps": result["pngSteps"],
		});
		Some(summary)
	}

	/// The engine's environment as Node sends it.
	fn engine_env() -> serde_json::Map<String, serde_json::Value> {
		engine_env_from(|name| std::env::var(name).ok())
	}

	/// [`engine_env`] from the variables `var` reads, with r-object's content folder as r-interface's when
	/// r-interface's is not set ([`content_for_r_interface`]), as Node gets it.
	#[doc(hidden)]
	pub fn engine_env_from(var: impl Fn(&str) -> Option<String>) -> serde_json::Map<String, serde_json::Value> {
		let mut env: serde_json::Map<String, serde_json::Value> = ENGINE_ENV.iter().filter_map(|name| var(name).filter(|value| !value.is_empty()).map(|value| (name.to_string(), value.into()))).collect();
		if let Some(content) = content_for_r_interface(var("R_INTERFACE_ROBLOX_CONTENT").map(Into::into), var("R_OBJECT_ROBLOX_CONTENT").map(Into::into)) {
			env.insert("R_INTERFACE_ROBLOX_CONTENT".into(), content.to_string_lossy().into_owned().into());
		}
		env
	}

	/// The service's answer (status, content type, body) to a request; `None` when it cannot be used for it.
	fn post(r_interface: &Path, target: &str, body: &serde_json::Value) -> Option<(u16, Option<String>, Vec<u8>)> {
		if disabled() {
			return None;
		}
		let found = lookup_or_discover(r_interface)?;
		post_with(r_interface, target, body, found)
	}

	fn post_with(r_interface: &Path, target: &str, body: &serde_json::Value, found: Found) -> Option<(u16, Option<String>, Vec<u8>)> {
		// the engine was rebuilt since: Node replaces the service
		if current_build(r_interface).is_none_or(|(_, build)| build != found.build) {
			forget(r_interface);
			return None;
		}
		let mut nonce = found.nonce.clone();
		match ask(r_interface, found.port, &mut nonce, "POST", target, body.to_string().as_bytes(), Duration::from_secs(600)) {
			Ok(answer) => {
				// a service started since on the same port: its nonce for the requests after
				if nonce != found.nonce
					&& let Some(known) = FOUND.lock().as_mut().and_then(|known| known.get_mut(r_interface))
				{
					known.nonce = nonce;
				}
				Some(answer)
			}
			Err(_) => {
				// gone (idle for 15 minutes): Node starts it again
				forget(r_interface);
				None
			}
		}
	}

	/// A run's frames drawn by the service (`POST /sequence`, as cli/client.mjs sends an `r-interface sequence`) into its output
	/// directory, with what its summary would say of them; `None` as [`render`].
	pub(super) fn sequence(r_interface: &Path, atlas: &Atlas) -> Option<serde_json::Value> {
		let sequence = atlas.sequence()?;
		let frames = serde_json::json!({"from": CHROME_TIME, "fps": "60", "frames": sequence.frames.to_string(), "video": false, "png": sequence.images});
		let body = serde_json::json!({"argv": engine_argv(r_interface, atlas), "out": atlas.out.to_string_lossy(), "offline": atlas.offline, "sequence": frames, "env": engine_env()});
		let started = Instant::now();
		let (status, _, reply) = post(r_interface, "/sequence", &body)?;
		let json: serde_json::Value = serde_json::from_slice(&reply).ok()?;
		if status != 200 || !owns(&json, r_interface) {
			forget(r_interface);
			return None;
		}
		Some(sequence_summary(&json["result"], started.elapsed().as_secs_f64()))
	}

	/// What a sequence's result says of its frames, as cli/r-interface.mjs's summary names it.
	pub(super) fn sequence_summary(result: &serde_json::Value, seconds: f64) -> serde_json::Value {
		let mut missing: Vec<serde_json::Value> = Vec::new();
		for entry in ["missingImages", "assetErrors"].into_iter().flat_map(|key| result[key].as_array().cloned().unwrap_or_default()) {
			if !missing.contains(&entry) {
				missing.push(entry);
			}
		}
		let diagnostics = &result["diagnostics"];
		let script_errors = diagnostics["output"].as_array().into_iter().flatten().filter(|entry| entry["kind"] == "error").count();
		serde_json::json!({
			"size": result["size"],
			"repeats": result["repeats"],
			"missingImages": missing,
			"missingFonts": diagnostics["missingFontAssets"].as_array().cloned().unwrap_or_default(),
			"scriptErrors": script_errors,
			"seconds": (seconds * 1000.0).round() / 1000.0,
		})
	}

	/// The engine arguments cli/r-interface.mjs builds for `r-interface render --model` of `atlas`.
	#[doc(hidden)]
	pub fn engine_argv(r_interface: &Path, atlas: &Atlas) -> Vec<String> {
		let mut argv: Vec<String> = ["engine".to_string(), "--repo".to_string(), r_interface.to_string_lossy().into_owned(), "--roots".to_string(), atlas.empty.to_string_lossy().into_owned(), atlas.source_flag().to_string(), atlas.model.to_string_lossy().into_owned()].into();
		argv.extend(atlas.draw_args());
		argv
	}

	/// The Content-Type of a render answered with its pixels.
	const PIXELS: &str = "application/x-r-interface-pixels";

	/// cli/r-interface.mjs's summary of a render from the service's result and the files it wrote: missing
	/// images (the manifest's entries with an error), missing fonts and script errors (the scene's
	/// diagnostics), render errors. Fails, as Node does, on a scene drawn over a background.
	pub(super) fn summary(r_interface: &Path, out: &Path, result: &serde_json::Value, seconds: f64) -> Result<serde_json::Value> {
		let scene: serde_json::Value = serde_json::from_slice(&std::fs::read(out.join("scene.json")).context("r-interface's scene.json")?).context("r-interface's scene.json")?;
		if !scene.get("background").is_some_and(serde_json::Value::is_null) {
			bail!("r-interface at {} has no transparent backgrounds (update it)", r_interface.display());
		}
		let manifest: serde_json::Value = std::fs::read(out.join("manifest.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
		// JavaScript's truthiness, as r-interface.mjs filters the entries
		let truthy = |value: &serde_json::Value| match value {
			serde_json::Value::Null => false,
			serde_json::Value::Bool(flag) => *flag,
			serde_json::Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
			serde_json::Value::String(text) => !text.is_empty(),
			_ => true,
		};
		let missing_images: Vec<String> = manifest["images"]
			.as_object()
			.into_iter()
			.flatten()
			.filter_map(|(uri, entry)| entry.get("error").filter(|error| truthy(error)).map(|error| format!("{uri}: {}", error.as_str().map(str::to_string).unwrap_or_else(|| error.to_string()))))
			.collect();
		let diagnostics = &scene["diagnostics"];
		let script_errors = diagnostics["output"].as_array().into_iter().flatten().filter(|entry| entry["kind"] == "error").count();
		Ok(serde_json::json!({
			"missingImages": missing_images,
			"missingFonts": diagnostics["missingFontAssets"].as_array().cloned().unwrap_or_default(),
			"scriptErrors": script_errors,
			"renderErrors": result["renderErrors"].as_array().cloned().unwrap_or_default(),
			"seconds": (seconds * 1000.0).round() / 1000.0,
			"phases": result["phases"],
		}))
	}
}

