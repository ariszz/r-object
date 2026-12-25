//! Roblox content resolution and downloads.
//!
//! - `rbxasset://path` → the local Roblox Studio install, looked up in `PlatformContent/pc/`, then
//!   `content/`, then `ExtraContent/` (see `studio.rs` for detection and the evidence for the order);
//!   the old avatar meshes (`fonts/head.mesh`, ...) → the installed files they match
//! - `rbxassetid://N`, `rbxassetid://N&version=V` (or `?version=V`),
//!   `http(s)://www.roblox.com/asset/?id=N` (and the other asset URL spellings), bare numeric ids →
//!   assetdelivery.roblox.com (public route first, then an Open Cloud API key's route, then the
//!   account cookie; a refusal carries assetdelivery's reason, [`RefusalReason`]), then the CDN
//!   location it returns (never with a credential)
//! - `rbxthumb://type=Asset&id=N&w=W&h=H` → thumbnails.roblox.com
//! - a local file path → the file
//!
//! Every network fetch is cached on disk (shared by every process using the same state dir, written
//! atomically, by other state dirs through hard links: [`AssetConfig::shared`], and by every state
//! dir of the user through the content store: [`AssetConfig::store`], [`store`]) and in memory;
//! concurrent fetches of one URI in a process download it once. Studio install and local files are
//! read in place (not copied to the disk cache) and memory-cached.
//!
//! A Roblox account is used only when env `ROBLOX_ASSET_DELIVERY_USE_COOKIE` is `1` (off by default). Its cookie is
//! then read from the environment or env files (see [`AssetConfig`]). It is only ever sent in the `Cookie` header of
//! requests to `https://assetdelivery.roblox.com`, never forwarded across redirects, and never printed, logged,
//! cached or written anywhere.
//!
//! With that setting and an account broker's credentials (the `broker` module: a service that holds the account's
//! session, used with a personal token) no cookie is read: the requests that would carry it go to the
//! broker with the token instead, which is sent nowhere else and treated like the cookie.
//!
//! An Open Cloud API key (the `apikey` module: env `ROBLOX_ASSET_DELIVERY_API_KEY`, or that line in
//! the cookie's env files) needs no such setting and is tried before the account: only as
//! `x-api-key`, only to `https://apis.roblox.com/asset-delivery-api/v1/assetId/{id}[/version/{n}]`,
//! only after the public route refused, at the pace of its rate limit (the `ratelimit` module), and
//! kept out of every log, error, cache and child process like the cookie ([`hide_api_key`]). A program that
//! embeds these assets can give them the key itself ([`Assets::with_api_key`]).

mod apikey;
mod broker;
mod cache;
mod cookie;
mod fetcher;
mod http;
mod ratelimit;
mod sniff;
mod stamp;
pub mod store;
mod studio;
mod uri;
mod warm;

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, OnceLock};

use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};

pub use apikey::ApiKey;
pub use fetcher::Fetcher;
pub use ratelimit::{PROBE_AFTER, RateLimit, Waiting};
pub use sniff::sniff_kind;
pub use stamp::{FileSnapshot, FileStamp};
pub use uri::{ContentId, Thumbnail, ThumbnailKind};
pub use warm::{BATCH, Download, WarmReport};

use cache::{DiskCache, MemoryCache, Meta, Refusal};
use http::{Client, Credential, Endpoints, Reply, WhenLimited};

#[derive(Clone, Debug)]
pub struct AssetConfig {
	/// Root of the state dir; downloads go to `<state_dir>/assets`.
	pub state_dir: PathBuf,
	/// The `content` directory (or its version directory) of the Roblox install whose built-in files r-object
	/// reads; auto-detected when `None`: env `R_OBJECT_ROBLOX_CONTENT`, then the registry value
	/// `HKCU\Software\Roblox\RobloxStudio\ContentFolder`, then the newest Studio install
	/// (`%LOCALAPPDATA%\Roblox\Versions\*\RobloxStudioBeta.exe`), else the newest Roblox Player install
	/// (`RobloxPlayerBeta.exe`), which ships the same files (`studio.rs`).
	pub studio_content: Option<PathBuf>,
	/// No network access: only the Studio install, local files and the disk cache.
	pub offline: bool,
	/// Re-download network assets even when cached on disk (once per URI per [`Assets`]; repeats
	/// within the same `Assets` are served from memory).
	pub refresh: bool,
	/// Directory of the renderer checkout (its `.env` is a cookie source).
	///
	/// Cookie sources, first match wins: env `ROBLOX_ASSET_DELIVERY_COOKIE`, env `ROBLOSECURITY`,
	/// then the env files named by `R_OBJECT_COOKIE_ENV` and `R_INTERFACE_COOKIE_ENV`, then `<repo_dir>/.env` (lines
	/// `ROBLOX_ASSET_DELIVERY_COOKIE=...` or `ROBLOSECURITY=...`). Read lazily, on the first request
	/// that needs authentication.
	///
	/// None of them is used unless env `ROBLOX_ASSET_DELIVERY_USE_COOKIE` is `1`, nor is an account broker.
	///
	/// An account broker's credentials come before all of them, and no cookie is read when they are
	/// found: env `ROBLOX_BROKER_TOKEN` with `ROBLOX_BROKER_URL`, then the JSON file
	/// (`{ "url": ..., "token": ... }`) named by env `ROBLOX_BROKER_CREDENTIALS`, else
	/// `~/.config/roblox-broker/credentials.json`.
	///
	/// An Open Cloud API key is looked for apart from both, and tried before them: env
	/// `ROBLOX_ASSET_DELIVERY_API_KEY`, then a line `ROBLOX_ASSET_DELIVERY_API_KEY=...` in the same env
	/// files as the cookie's; nowhere when the program gave one ([`Assets::with_api_key`]).
	pub repo_dir: Option<PathBuf>,
	/// Byte budget of the in-memory cache.
	pub memory_budget: usize,
	/// Concurrent HTTP requests per [`Assets`] (and worker threads of [`Assets::fetch_many`]).
	pub max_concurrent_downloads: usize,
	/// Extra headers for assetdelivery API requests (e.g. `Roblox-Place-Id`). Never sent to the CDN
	/// or across redirects; `Cookie` and `Authorization` are ignored.
	pub assetdelivery_headers: Vec<(String, String)>,
	/// Other state dirs whose downloads this one shares: a file this state dir has not cached but
	/// one of them has is hard-linked in from there (one file on disk for both; copied where no link
	/// can be made) instead of downloaded again, offline too. Cached files are only ever replaced by
	/// a rename, never written into, so a refresh here leaves theirs as it was.
	pub shared: Vec<PathBuf>,
	/// The content store ([`store`], [`store::default_dir`]): a download this state dir lacks is taken
	/// from it (hard-linked in) or from another state dir that used it, and every download goes to it,
	/// so a fresh state dir downloads only what no state dir of the user has. `None` (the default): this
	/// state dir and `shared` alone.
	pub store: Option<PathBuf>,
}

/// Makes the file an `rbxasset://` path names, where no install has it (`None`: nothing stands in for it).
pub type StandIns = fn(&str) -> Option<Vec<u8>>;

static STAND_INS: std::sync::OnceLock<StandIns> = std::sync::OnceLock::new();

/// What every [`Assets`] of this process answers with for an `rbxasset://` file the machine's Roblox install lacks, or that has no
/// install (r-object's own art: the renderer sets it). An install's own file always comes first. The first call stays.
pub fn set_stand_ins(stand_ins: StandIns) {
	let _ = STAND_INS.set(stand_ins);
}

impl AssetConfig {
	/// Defaults with the given state dir: Studio auto-detected, online, 64 MiB memory cache,
	/// 16 concurrent downloads, no shared state dirs, no content store.
	pub fn new(state_dir: impl Into<PathBuf>) -> AssetConfig {
		AssetConfig {
			state_dir: state_dir.into(),
			studio_content: None,
			offline: false,
			refresh: false,
			repo_dir: None,
			// the disk cache reads back in milliseconds what the GPU already holds anyway
			memory_budget: 64 << 20,
			max_concurrent_downloads: 16,
			assetdelivery_headers: Vec::new(),
			shared: Vec::new(),
			store: None,
		}
	}
}

impl Default for AssetConfig {
	/// State dir `.cache` (relative to the working directory).
	fn default() -> AssetConfig {
		AssetConfig::new(".cache")
	}
}

/// How long a refused download is remembered, by HTTP status: an asset the API will not give (not
/// authorised, not found) a day. Other failures are not remembered.
fn refusal_ttl(status: u16) -> Option<u64> {
	match status {
		401 | 403 | 404 | 409 => Some(24 * 3600),
		_ => None,
	}
}

/// The error a remembered refusal answers with.
fn refused(uri: &str, refusal: Refusal) -> AssetError {
	match refusal.status {
		404 => AssetError::NotFound(uri.to_string()),
		status => http(uri, status, refusal.reason),
	}
}

/// An [`AssetError::Http`] about `uri`.
fn http(uri: &str, status: u16, reason: Option<RefusalReason>) -> AssetError {
	AssetError::Http { uri: uri.to_string(), status, reason }
}

/// Why assetdelivery refused an asset, from its error's `customErrorCode`, else the status.
///
/// [`Unreviewed`](RefusalReason::Unreviewed), [`Moderated`](RefusalReason::Moderated) and
/// [`Archived`](RefusalReason::Archived) are refused to every account and every place: no cookie,
/// `Roblox-Place-Id` or endpoint gets them, Studio cannot load them either and draws nothing for
/// them (notes/assets.md "Refusals"). The others depend on the account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalReason {
	/// `customErrorCode` 18, "Asset has not been reviewed"
	Unreviewed,
	/// `customErrorCode` 19, "Asset is not approved for the requester" (Studio logs it as
	/// `AssetDelivery403Moderated`)
	Moderated,
	/// `customErrorCode` 22, "Requested asset is archived"
	Archived,
	/// 401, "Authentication required to access Asset." (`customErrorCode` 11, or none)
	AuthenticationRequired,
	/// 403 (`customErrorCode` 1 or none) or 409, "User is not authorized to access Asset."
	NotAuthorized,
	/// Another `customErrorCode`: assetdelivery's message (printable ASCII, at most 100 characters)
	Other(String),
}

impl RefusalReason {
	/// The reason of an assetdelivery error with refusal `status` (401, 403, 409); `None` for
	/// other statuses.
	fn of(error: Option<&ApiError>, status: u16) -> Option<RefusalReason> {
		if !matches!(status, 401 | 403 | 409) {
			return None;
		}
		let custom = error.and_then(|error| error.custom_code);
		Some(match custom {
			// "Authentication required to access Asset." (2026-12: public Creator Store meshes and unions
			// without an account)
			Some(11) => RefusalReason::AuthenticationRequired,
			Some(18) => RefusalReason::Unreviewed,
			Some(19) => RefusalReason::Moderated,
			Some(22) => RefusalReason::Archived,
			Some(code) if code != 1 => {
				let message: String = error.and_then(|error| error.message.as_deref()).unwrap_or("").chars().filter(|c| (' '..='~').contains(c)).take(100).collect();
				RefusalReason::Other(if message.trim().is_empty() { format!("error {code}") } else { message.trim().to_string() })
			}
			_ if status == 401 => RefusalReason::AuthenticationRequired,
			_ => RefusalReason::NotAuthorized,
		})
	}

	/// Whether every account and place is refused alike (unreviewed, moderated, archived).
	pub fn universal(&self) -> bool {
		matches!(self, RefusalReason::Unreviewed | RefusalReason::Moderated | RefusalReason::Archived)
	}

	/// Whether `reason` is the answer for every route at once: [`RefusalReason::universal`], unless
	/// `R_OBJECT_REFUSAL_ACCOUNT=1`, which has the account asked too as before.
	pub(crate) fn final_at_once(reason: &Option<RefusalReason>) -> bool {
		static ASK_ACCOUNT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
		reason.as_ref().is_some_and(RefusalReason::universal) && !*ASK_ACCOUNT.get_or_init(|| std::env::var("R_OBJECT_REFUSAL_ACCOUNT").as_deref() == Ok("1"))
	}
}

impl std::fmt::Display for RefusalReason {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		match self {
			RefusalReason::Unreviewed => f.write_str("not yet reviewed by Roblox moderation"),
			RefusalReason::Moderated => f.write_str("rejected by Roblox moderation"),
			RefusalReason::Archived => f.write_str("archived by its creator"),
			RefusalReason::AuthenticationRequired => f.write_str("authentication required"),
			RefusalReason::NotAuthorized => f.write_str("not authorized for this account"),
			RefusalReason::Other(message) => write!(f, "{message:?}"),
		}
	}
}

/// Whether a missing line ([`Assets::account_advice`]) is an asset Roblox refused for want of an account: an
/// [`AssetError::Http`] of 401, or of 403 / 409 for no reason that refuses everyone.
fn needs_account(line: &str) -> bool {
	let universal = [RefusalReason::Unreviewed, RefusalReason::Moderated, RefusalReason::Archived].map(|reason| format!(", {reason}"));
	line.contains(": HTTP 401") || ((line.contains(": HTTP 403") || line.contains(": HTTP 409")) && !universal.iter().any(|reason| line.contains(reason.as_str())))
}

/// `, <reason>` after an HTTP status, when there is one.
fn reason_suffix(reason: &Option<RefusalReason>) -> String {
	reason.as_ref().map_or_else(String::new, |reason| format!(", {reason}"))
}

/// Where a fetched asset came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
	StudioInstall,
	/// What the renderer draws where no install has the file ([`set_stand_ins`]).
	StandIn,
	LocalFile,
	DiskCache,
	Network,
}

#[derive(Debug)]
pub struct Fetched {
	/// The URI as requested (for repeats served from memory: the spelling of this request).
	pub uri: String,
	pub bytes: Vec<u8>,
	/// Where the bytes were loaded from (memory hits report the original source).
	pub source: Source,
}

impl Fetched {
	/// Sniffed content type, see [`sniff_kind`].
	pub fn kind(&self) -> &'static str {
		sniff_kind(&self.bytes)
	}
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum AssetError {
	#[error("invalid content URI {0:?}")]
	InvalidUri(String),
	#[error("{0} not found")]
	NotFound(String),
	/// An `rbxasset://` file, with no Roblox Studio or Player install on this machine to read it from.
	#[error("{0}: no Roblox Studio or Player install found to read it from (install one, or set R_OBJECT_ROBLOX_CONTENT to a Roblox content folder)")]
	NoInstall(String),
	#[error("{uri}: offline and not cached")]
	Offline { uri: String },
	/// An HTTP status, or an assetdelivery error code (401 authentication required, 403 / 409
	/// refused, ...), with why assetdelivery refused it (`, rejected by Roblox moderation`).
	#[error("{uri}: HTTP {status}{}", reason_suffix(.reason))]
	Http { uri: String, status: u16, reason: Option<RefusalReason> },
	#[error("{uri}: {detail}")]
	Network { uri: String, detail: String },
	#[error("{0}")]
	Io(String),
}

/// The result of one fetch.
pub type FetchResult = Result<Arc<Fetched>, AssetError>;

/// In-flight fetch shared by every caller asking for the same URI.
struct Slot {
	result: Mutex<Option<FetchResult>>,
	ready: Condvar,
}

/// Starts `command` without the Open Cloud API key in its environment (env
/// `ROBLOX_ASSET_DELIVERY_API_KEY`), as every child process r-object starts but its own render service. The
/// env files it may be in are named by their paths, which children keep, as they keep the cookie's.
/// Children also keep `ROBLOX_ASSET_DELIVERY_USE_COOKIE`, a setting that holds no credential: a child that downloads
/// (the render service, r-interface) then follows it too.
pub fn hide_api_key(command: &mut std::process::Command) -> &mut std::process::Command {
	command.env_remove(apikey::KEY)
}

/// The Open Cloud API key, when one was found, and where it came from.
struct Key {
	credential: Option<Credential>,
	/// `env NAME`, `file <path>`: never a value
	source: Option<String>,
}

impl Key {
	fn find(found: Option<(cookie::Secret, apikey::KeySource)>) -> Key {
		match found {
			Some((secret, source)) => Key { credential: Some(Credential::ApiKey(secret)), source: Some(source.label()) },
			None => Key { credential: None, source: None },
		}
	}

	/// The key the program that embeds these assets gave.
	fn given(key: ApiKey) -> Key {
		Key::find(Some((key.0, apikey::KeySource::Given)))
	}
}

/// Where a download asks for an asset's location, in order while it is refused.
#[derive(Clone, Copy)]
enum Route<'a> {
	/// assetdelivery without a credential
	Public,
	/// Open Cloud's asset delivery route with the API key
	Key(&'a Credential),
	/// assetdelivery with the account's credential (a broker's token, else the cookie)
	Account(&'a Credential),
}

/// What authenticates downloads that need the account, and where it came from.
struct Account {
	credential: Option<Credential>,
	/// `env NAME`, `file <path>`, `account broker (...)`: never a value
	source: Option<String>,
	/// A broker's credentials were found but cannot be used: why. No cookie stands in for them.
	problem: Option<String>,
	/// What is configured (a cookie, a broker) but not used, `ROBLOX_ASSET_DELIVERY_USE_COOKIE` being off.
	unused: Option<&'static str>,
}

impl Account {
	/// The account of this process's environment: none unless the user turned it on ([`cookie::USE_COOKIE`]).
	fn of_environment(repo_dir: Option<&Path>) -> Account {
		Account::find(cookie::turned_on(std::env::var_os(cookie::USE_COOKIE).as_deref()), broker::load(), || cookie::load(repo_dir))
	}

	/// The broker's credentials when there are any (`cookie` is then never asked), else the cookie; neither while
	/// `on` is false.
	fn find(on: bool, broker: Option<broker::Found>, cookie: impl FnOnce() -> Option<(cookie::Secret, cookie::CookieSource)>) -> Account {
		let none = Account { credential: None, source: None, problem: None, unused: None };
		if !on {
			let unused = if broker.is_some() { Some("an account broker") } else { cookie().map(|_| "a Roblox cookie") };
			return Account { unused, ..none };
		}
		match broker {
			Some(Ok((broker, source))) => Account { credential: Some(Credential::Broker(broker)), source: Some(format!("account broker ({})", source.label())), ..none },
			Some(Err(unusable)) => Account { problem: Some(format!("account broker credentials ({}) not usable: {}", unusable.source.label(), unusable.why)), ..none },
			None => match cookie() {
				Some((secret, source)) => {
					let source = match source {
						cookie::CookieSource::Env(name) => format!("env {name}"),
						cookie::CookieSource::File(path) => format!("file {}", path.display()),
					};
					Account { credential: Some(Credential::Cookie(secret)), source: Some(source), ..none }
				}
				None => none,
			},
		}
	}

	/// Says once a process that the account is in use, and what that means.
	fn announce(&self) {
		static SAID: std::sync::Once = std::sync::Once::new();
		if let Some(source) = &self.source {
			SAID.call_once(|| eprintln!("r-object: using a Roblox account's sign-in ({source}) for assets Roblox refuses without one, because {}=1; it gives full access to that account", cookie::USE_COOKIE));
		}
	}
}

struct Inner {
	config: AssetConfig,
	client: Client,
	disk: DiskCache,
	studio: OnceLock<Option<studio::StudioInstall>>,
	account: OnceLock<Account>,
	key: OnceLock<Key>,
	memory: Mutex<MemoryCache>,
	inflight: Mutex<HashMap<String, Arc<Slot>>>,
	/// CDN content-hash dedup across distinct asset keys in this process (`R_OBJECT_CDN_DEDUP=0` disables)
	cdn_dedup: Mutex<HashMap<String, Arc<warm::CdnSlot>>>,
	/// Network URIs already re-downloaded in refresh mode
	refreshed: Mutex<HashSet<String>>,
	/// Requests of [`Fetcher::new`]s still downloading: a [`Fetcher::background`] one starts nothing meanwhile
	awaited: AtomicUsize,
}

/// The shared asset resolver. Cheap to clone; safe to use from many threads at once.
#[derive(Clone)]
pub struct Assets {
	inner: Arc<Inner>,
	offline: bool,
	blocked: Option<Arc<OnceLock<String>>>,
	/// [`Assets::local_only`]: the first thing its loads needed more than the disk for.
	local: Option<Arc<OnceLock<LocalMiss>>>,
	when_limited: WhenLimited,
	/// [`Assets::ahead`]
	public_only: bool,
}

/// Why a load through [`Assets::local_only`] could not finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalMiss {
	/// A file it needs has to be downloaded.
	Download,
	/// Another thread is loading the same thing.
	Busy,
}

impl Assets {
	pub fn new(config: AssetConfig) -> Self {
		Self::with_endpoints(config, Endpoints::production(), None, None)
	}

	/// [`Assets::new`] with the Open Cloud API key that the program embedding them holds, used as one from the environment
	/// is (docs/assets.md "Open Cloud API key"). The environment and the env files are then not looked in for a key;
	/// with `None` they are, as by [`Assets::new`]. For a program that took the key out of its environment so that no
	/// child process inherits it: the key stays in memory, in these assets and their views alone.
	pub fn with_api_key(config: AssetConfig, key: Option<ApiKey>) -> Self {
		Self::with_endpoints(config, Endpoints::production(), None, key.map(Key::given))
	}

	fn with_endpoints(config: AssetConfig, endpoints: Endpoints, account: Option<Account>, key: Option<Key>) -> Self {
		let offline = config.offline;
		let client = Client::new(endpoints, config.max_concurrent_downloads, &config.assetdelivery_headers);
		let account_cell = OnceLock::new();
		if let Some(preset) = account {
			let _ = account_cell.set(preset);
		}
		let key_cell = OnceLock::new();
		if let Some(preset) = key {
			let _ = key_cell.set(preset);
		}
		Assets {
			inner: Arc::new(Inner {
				disk: DiskCache::new(&config.state_dir, &config.shared, config.store.as_deref()),
				memory: Mutex::new(MemoryCache::new(config.memory_budget)),
				client,
				studio: OnceLock::new(),
				account: account_cell,
				key: key_cell,
				inflight: Mutex::new(HashMap::new()),
				cdn_dedup: Mutex::new(HashMap::new()),
				refreshed: Mutex::new(HashSet::new()),
				awaited: AtomicUsize::new(0),
				config,
			}),
			offline,
			blocked: None,
			local: None,
			when_limited: WhenLimited::Wait,
			public_only: false,
		}
	}

	/// A view whose requests come back at once when a rate limit holds them ([`WhenLimited::GiveBack`]).
	pub(crate) fn given_back_when_limited(&self) -> Self {
		Self { when_limited: WhenLimited::GiveBack, ..self.clone() }
	}

	/// The download ahead's view: it asks the public route alone (never with the API key, the account or its
	/// broker), and a rate limit's pause holds it to its end ([`WhenLimited::Ahead`]).
	pub(crate) fn ahead(&self) -> Self {
		Self { public_only: true, when_limited: WhenLimited::Ahead, ..self.clone() }
	}

	/// A view of these assets sharing the same memory cache, disk cache, credentials and HTTP client,
	/// with network access allowed (`false`) or forbidden (`true`).
	pub fn with_offline(&self, offline: bool) -> Self {
		Self { offline, ..self.clone() }
	}

	/// A nonblocking view for a window drawing from prepared GPU resources. Unlike
	/// an offline view this also rejects local reads and joins on in-flight requests.
	pub fn without_fetches(&self) -> Self {
		Self { blocked: Some(Arc::default()), ..self.clone() }
	}

	/// The first attempted blocking lookup through this view or any of its clones.
	pub fn blocked_fetch(&self) -> Option<&str> {
		self.blocked.as_ref()?.get().map(String::as_str)
	}

	/// Check before entering a cache that may wait for a fetch on another thread.
	pub fn require_fetch(&self, source: &str) -> Result<(), AssetError> {
		if let Some(blocked) = &self.blocked {
			blocked.get_or_init(|| source.to_owned());
			return Err(AssetError::Io(format!("blocking asset lookup during draw: {source}")));
		}
		Ok(())
	}

	pub fn allows_fetches(&self) -> bool {
		self.blocked.is_none()
	}

	/// A view for one load that must not wait for the network. It reads like the handle it is made of,
	/// remembered refusals included, up to the first file that has to be downloaded: from there every
	/// lookup fails and [`Assets::local_miss`] says why. What was made after a miss may be a stand-in,
	/// so nobody may keep it.
	pub fn local_only(&self) -> Self {
		Self { local: Some(Arc::default()), ..self.clone() }
	}

	/// Whether this is an [`Assets::local_only`] view.
	pub fn is_local_only(&self) -> bool {
		self.local.is_some()
	}

	/// Why this [`Assets::local_only`] view cannot finish its load without waiting, if it cannot.
	pub fn local_miss(&self) -> Option<LocalMiss> {
		self.local.as_ref()?.get().copied()
	}

	/// Notes why this [`Assets::local_only`] view cannot finish its load (the first reason stays).
	pub fn note_local_miss(&self, miss: LocalMiss) {
		if let Some(local) = &self.local {
			local.get_or_init(|| miss);
		}
	}

	/// What tells this handle from every other: the state it shares with its views (its caches, its
	/// credentials, its configuration: [`Assets::with_offline`] keeps them, [`Assets::new`] makes them
	/// anew) and whether it reads offline. Two handles with the same identity read the same content
	/// the same way; the first part holds only while either lives.
	pub fn identity(&self) -> (usize, bool) {
		(Arc::as_ptr(&self.inner) as usize, self.offline)
	}

	/// Whether this handle is a per-request offline view of an online [`Assets`] instance (so
	/// offline misses should not poison failure caches shared with online callers).
	pub fn is_offline_view(&self) -> bool {
		self.offline && !self.inner.config.offline
	}

	pub fn config(&self) -> &AssetConfig {
		&self.inner.config
	}

	/// The detected Roblox install's `content` directory (Studio's, else the Player's).
	pub fn studio_content_dir(&self) -> Option<&Path> {
		self.studio().map(|s| s.content.as_path())
	}

	/// The file an `rbxasset://` path resolves to, without reading it.
	pub fn studio_file(&self, path: &str) -> Option<PathBuf> {
		match ContentId::parse(&format!("rbxasset://{path}")).ok()? {
			ContentId::StudioAsset(p) => self.studio()?.find(&p),
			_ => None,
		}
	}

	/// Bytes of content held by the in-memory cache.
	pub fn memory_cache_bytes(&self) -> usize {
		self.inner.memory.lock().used()
	}

	/// Lets go of the in-memory cache (a later fetch reads the disk cache); returns its bytes.
	pub fn release_memory(&self) -> usize {
		let mut memory = self.inner.memory.lock();
		let used = memory.used();
		*memory = MemoryCache::new(self.inner.config.memory_budget);
		used
	}

	/// Enables or disables the client-wide concurrency cap of 3 on assetdelivery requests across
	/// `Fetcher`, `Assets::warm`, and direct `Assets::fetch` (off by default unless
	/// `R_OBJECT_ASSETDELIVERY_CAP=1`).
	pub fn set_locate_cap(&self, enabled: bool) {
		self.inner.client.set_locate_cap(enabled);
	}

	/// Whether the account can be used: a cookie, or an account broker's credentials, is configured
	/// (reads the sources; never reveals a value).
	pub fn has_cookie(&self) -> bool {
		self.credential().is_some()
	}

	/// A description of where the account's credential comes from (`env ROBLOSECURITY`,
	/// `file <path>`; with a broker `account broker (env ROBLOX_BROKER_TOKEN)` or `account broker (file <path>)`), never a value itself.
	pub fn cookie_source(&self) -> Option<String> {
		self.account().source.clone()
	}

	/// One line telling a user what to do about the assets of `missing` (a render's missing lines, `<what>:
	/// <uri>: HTTP <status>, <reason>`) that Roblox refused for want of an account (401, or 403 / 409 not
	/// authorized) — not those it refuses everyone ([`RefusalReason::universal`]); `None` without any. Without an
	/// account it says why there was none (none set, one set but not turned on, an unusable broker) and what to set; with one, which source r-object used. Never a value.
	pub fn account_advice<S: AsRef<str>>(&self, missing: &[S]) -> Option<String> {
		let signed_out = missing.iter().filter(|line| line.as_ref().contains(": HTTP 401")).count();
		let refused = missing.iter().filter(|line| needs_account(line.as_ref())).count();
		if refused == 0 {
			return None;
		}
		let assets = |count: usize| if count == 1 { "1 asset".to_string() } else { format!("{count} assets") };
		let them = |count: usize| if count == 1 { "it" } else { "them" };
		let need = |count: usize| if count == 1 { "needs" } else { "need" };
		if let Some(source) = self.cookie_source() {
			// a 401 even with the account: Roblox did not take its sign-in
			if signed_out > 0 {
				return Some(format!(
					"{} {} a signed-in Roblox account, and Roblox did not accept the sign-in of the account r-object used ({source}): it has expired or been signed out (renew the cookie, or use an Open Cloud key; docs/assets.md)",
					assets(signed_out),
					need(signed_out)
				));
			}
			return Some(format!(
				"{} {} not shared with the Roblox account r-object used ({source}): Roblox gives {} only to the accounts {} creator allows, such as the account that took the model from the Creator Store (docs/assets.md)",
				assets(refused),
				if refused == 1 { "is" } else { "are" },
				them(refused),
				if refused == 1 { "its" } else { "their" }
			));
		}
		let account = self.account();
		let why = match (&account.problem, account.unused) {
			(Some(problem), _) => problem.clone(),
			(None, Some(what)) => format!("{what} is set but not used"),
			(None, None) => "none is set".to_string(),
		};
		let key = self.api_key_source().map(|source| format!(", and the Open Cloud API key ({source}) could not get {}", them(refused))).unwrap_or_default();
		Some(format!(
			"{} {} a signed-in Roblox account, and r-object had none ({why}){key}: set {} to an Open Cloud key, or turn a Roblox cookie on with {}=1, which gives full access to that account (docs/assets.md)",
			assets(refused),
			need(refused),
			apikey::KEY,
			cookie::USE_COOKIE
		))
	}

	/// Whether an Open Cloud API key is configured (reads the sources; never reveals a value).
	pub fn has_api_key(&self) -> bool {
		self.api_key().is_some()
	}

	/// Where the Open Cloud API key comes from (`env ROBLOX_ASSET_DELIVERY_API_KEY`, `file <path>`,
	/// `given by the program`), never a value itself.
	pub fn api_key_source(&self) -> Option<String> {
		self.key().source.clone()
	}

	/// One line per credential source with its status (`not set`, `missing`, `no cookie line`,
	/// `invalid value`, `ok`, ...), in the order they are tried: the Open Cloud API key's, then the
	/// `ROBLOX_ASSET_DELIVERY_USE_COOKIE` (whether an account may be used at all), the account broker's and the cookie's.
	/// Never contains a value.
	pub fn cookie_diagnostics(&self) -> Vec<String> {
		let repo_dir = self.inner.config.repo_dir.as_deref();
		let given = self.inner.key.get().is_some_and(|key| key.source == Some(apikey::KeySource::Given.label()));
		let mut lines = apikey::diagnose(given, std::env::var_os(apikey::KEY), &cookie::env_files(repo_dir));
		lines.push(cookie::diagnose_switch(std::env::var_os(cookie::USE_COOKIE).as_deref()));
		lines.extend(broker::diagnose(&|name| std::env::var_os(name)));
		lines.extend(cookie::diagnose(repo_dir));
		lines
	}

	fn studio(&self) -> Option<&studio::StudioInstall> {
		self.inner.studio.get_or_init(|| studio::detect(self.inner.config.studio_content.as_deref())).as_ref()
	}

	fn account(&self) -> &Account {
		self.inner.account.get_or_init(|| {
			if std::env::var_os("R_OBJECT_STUDIO_COOKIE").is_some_and(|value| value == "1") {
				eprintln!("r-object: R_OBJECT_STUDIO_COOKIE does nothing any more: r-object no longer reads Roblox Studio's signed-in account. Set {} to an Open Cloud key instead (docs/assets.md)", apikey::KEY);
			}
			let account = Account::of_environment(self.inner.config.repo_dir.as_deref());
			account.announce();
			account
		})
	}

	fn credential(&self) -> Option<&Credential> {
		if self.public_only {
			return None;
		}
		self.account().credential.as_ref()
	}

	fn key(&self) -> &Key {
		self.inner.key.get_or_init(|| Key::find(apikey::load(self.inner.config.repo_dir.as_deref())))
	}

	fn api_key(&self) -> Option<&Credential> {
		if self.public_only {
			return None;
		}
		self.key().credential.as_ref()
	}

	/// Whether a refusal is final: a credential was tried too (the API key or the account's).
	fn tried_credentials(&self) -> bool {
		self.api_key().is_some() || self.credential().is_some()
	}

	/// The route a refused download asks next: the API key's after the public route, then the account's.
	fn next_route(&self, after: Route<'_>) -> Option<Route<'_>> {
		let key = matches!(after, Route::Public).then(|| self.api_key()).flatten().map(Route::Key);
		key.or_else(|| (!matches!(after, Route::Account(_))).then(|| self.credential()).flatten().map(Route::Account))
	}

	/// assetdelivery's `GET /v1/assetId/{id}[/version/{v}]`.
	fn assetdelivery_url(&self, id: u64, version: Option<u64>) -> String {
		route_url(&self.inner.client.endpoints().assetdelivery, id, version)
	}

	/// Open Cloud's `GET /asset-delivery-api/v1/assetId/{id}[/version/{v}]`, the API key's route.
	fn key_url(&self, id: u64, version: Option<u64>) -> String {
		route_url(&format!("{}{}", self.inner.client.endpoints().open_cloud, apikey::PREFIX), id, version)
	}

	/// The answer to a refusal the account's credential could not be tried for (there is none, or the
	/// API key was the last route): the refusal, or why the account broker's credentials cannot be used.
	fn refused_without_credential(&self, uri: &str, status: u16, reason: Option<RefusalReason>) -> AssetError {
		match &self.account().problem {
			Some(problem) => AssetError::Network { uri: uri.to_string(), detail: problem.clone() },
			None => http(uri, status, reason),
		}
	}

	/// Fetches a content URI (blocking). Concurrent calls for the same URI share one download.
	pub fn fetch(&self, uri: &str) -> Result<Arc<Fetched>, AssetError> {
		self.fetch_checked(uri).map(|(fetched, _)| fetched)
	}

	/// Like [`Assets::fetch`], also returning the [`FileStamp`] the read bytes were proven to match
	/// when `uri` names a local file (`None` for non-file URIs, or when a local file moved while
	/// being read so the bytes were not cached).
	pub fn fetch_checked(&self, uri: &str) -> Result<(Arc<Fetched>, Option<FileStamp>), AssetError> {
		self.require_fetch(uri)?;
		let id = ContentId::parse(uri)?;
		let key = id.canonical();
		if let ContentId::File(path) = &id {
			return self.fetch_local(path, &key, uri);
		}
		self.fetch_keyed(&key, uri, None, || self.load(&id, &key, uri)).map(|fetched| (fetched, None))
	}

	/// Fetches a local file against an already-taken [`FileSnapshot`], proving after the read that
	/// the returned bytes match `snapshot.stamp`. Returns `(fetched, true)` when proven (caching
	/// under `snapshot.stamp`), or `(fetched, false)` when the file moved while being read (never
	/// caching the moving bytes).
	pub fn fetch_local_with_snapshot(&self, uri: &str, path: &Path, snapshot: FileSnapshot) -> Result<(Arc<Fetched>, bool), AssetError> {
		self.require_fetch(uri)?;
		let key = ContentId::File(path.to_path_buf()).canonical();
		if let Some(hit) = self.inner.memory.lock().get(&key, Some(snapshot.stamp)) {
			return Ok((respell(hit, uri), true));
		}
		run_before_local_read_hook(path);
		let fetched = self.load_local_file(path, uri)?;
		let verified = snapshot.verify_read(path, &fetched.bytes);
		let fetched = Arc::new(fetched);
		if verified {
			self.inner.memory.lock().insert(&key, fetched.clone(), Some(snapshot.stamp));
		}
		Ok((fetched, verified))
	}

	fn fetch_local(&self, path: &Path, key: &str, uri: &str) -> Result<(Arc<Fetched>, Option<FileStamp>), AssetError> {
		let snapshot = FileStamp::snapshot(path).map_err(|e| match e.kind() {
			std::io::ErrorKind::NotFound => AssetError::NotFound(uri.to_string()),
			_ => AssetError::Io(format!("{uri}: {e}")),
		})?;
		if let Some(hit) = self.inner.memory.lock().get(key, Some(snapshot.stamp)) {
			return Ok((respell(hit, uri), Some(snapshot.stamp)));
		}
		run_before_local_read_hook(path);
		let fetched = self.load_local_file(path, uri)?;
		let verified = snapshot.verify_read(path, &fetched.bytes);
		let fetched = Arc::new(fetched);
		if verified {
			self.inner.memory.lock().insert(key, fetched.clone(), Some(snapshot.stamp));
			Ok((fetched, Some(snapshot.stamp)))
		} else {
			Ok((fetched, None))
		}
	}

	fn load_local_file(&self, path: &Path, uri: &str) -> Result<Fetched, AssetError> {
		let bytes = std::fs::read(path).map_err(|e| match e.kind() {
			std::io::ErrorKind::NotFound => AssetError::NotFound(uri.to_string()),
			_ => AssetError::Io(format!("{uri}: {e}")),
		})?;
		Ok(Fetched { uri: uri.to_string(), bytes, source: Source::LocalFile })
	}

	/// Remembers that the download of `key` was refused with `status` ([`refusal_ttl`]).
	fn remember_refusal(&self, key: &str, status: u16, reason: Option<RefusalReason>, now: u64) {
		let Some(ttl) = refusal_ttl(status) else { return };
		let _ = self.inner.disk.write_refusal(key, &Refusal { status, until: now + ttl, reason });
	}

	/// The refusal remembered for `key`.
	pub(crate) fn refusal_of(&self, key: &str, now: u64) -> Option<Refusal> {
		self.inner.disk.read_refusal(key, now)
	}

	/// The memory cache, then one shared load per key (concurrent callers wait for the first).
	fn fetch_keyed(&self, key: &str, uri: &str, stamp: Option<FileStamp>, load: impl FnOnce() -> Result<Fetched, AssetError>) -> Result<Arc<Fetched>, AssetError> {
		let key = key.to_string();
		if let Some(hit) = self.inner.memory.lock().get(&key, stamp) {
			return Ok(respell(hit, uri));
		}
		if self.offline || self.is_local_only() {
			// These lookups only touch local files and disk cache; bypass `inflight` so their
			// miss never fails a concurrent online caller (or waits on one) sharing the same `Assets`.
			let result = load().map(Arc::new);
			if let Ok(fetched) = &result {
				self.inner.memory.lock().insert(&key, fetched.clone(), stamp);
			}
			return result;
		}

		// Join or start the in-flight fetch for this key
		let (slot, leader) = {
			let mut inflight = self.inner.inflight.lock();
			match inflight.get(&key) {
				Some(slot) => (slot.clone(), false),
				None => {
					let slot = Arc::new(Slot { result: Mutex::new(None), ready: Condvar::new() });
					inflight.insert(key.clone(), slot.clone());
					(slot, true)
				}
			}
		};

		if !leader {
			let mut result = slot.result.lock();
			while result.is_none() {
				slot.ready.wait(&mut result);
			}
			return match result.as_ref() {
				Some(Ok(fetched)) => Ok(respell(fetched.clone(), uri)),
				Some(Err(e)) => Err(e.clone()),
				None => Err(AssetError::Io("in-flight fetch vanished".into())),
			};
		}

		// Leader: publish the result even if loading panics
		struct Publish<'a> {
			assets: &'a Assets,
			key: &'a str,
			slot: &'a Slot,
			done: bool,
		}
		impl Drop for Publish<'_> {
			fn drop(&mut self) {
				if !self.done {
					*self.slot.result.lock() = Some(Err(AssetError::Io(format!("{}: fetch panicked", self.key))));
					self.slot.ready.notify_all();
					self.assets.inner.inflight.lock().remove(self.key);
				}
			}
		}
		let mut publish = Publish { assets: self, key: &key, slot: &slot, done: false };

		let result = load().map(Arc::new);
		if let Ok(fetched) = &result {
			// Memory first, so a fetch arriving after the slot is gone hits the cache
			self.inner.memory.lock().insert(&key, fetched.clone(), stamp);
		}
		*slot.result.lock() = Some(result.clone());
		slot.ready.notify_all();
		self.inner.inflight.lock().remove(&key);
		publish.done = true;
		result
	}

	/// Fetches many URIs with bounded parallelism ([`AssetConfig::max_concurrent_downloads`]
	/// workers). Results are in input order.
	pub fn fetch_many<S: AsRef<str> + Sync>(&self, uris: &[S]) -> Vec<FetchResult> {
		let workers = self.inner.config.max_concurrent_downloads.clamp(1, 64).min(uris.len());
		if workers <= 1 {
			return uris.iter().map(|u| self.fetch(u.as_ref())).collect();
		}
		let next = std::sync::atomic::AtomicUsize::new(0);
		let results: Vec<Mutex<Option<FetchResult>>> = uris.iter().map(|_| Mutex::new(None)).collect();
		std::thread::scope(|scope| {
			for _ in 0..workers {
				scope.spawn(|| {
					loop {
						let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
						if i >= uris.len() {
							break;
						}
						*results[i].lock() = Some(self.fetch(uris[i].as_ref()));
					}
				});
			}
		});
		results
			.into_iter()
			.enumerate()
			.map(|(i, r)| r.into_inner().unwrap_or_else(|| Err(AssetError::Io(format!("{}: not fetched", uris[i].as_ref())))))
			.collect()
	}

	fn load(&self, id: &ContentId, key: &str, uri: &str) -> Result<Fetched, AssetError> {
		match id {
			ContentId::StudioAsset(path) => {
				let studio = self.studio();
				if let Some(file) = studio.and_then(|s| s.find(path)) {
					let bytes = std::fs::read(&file).map_err(|e| AssetError::Io(format!("{uri}: {e}")))?;
					return Ok(Fetched { uri: uri.to_string(), bytes, source: Source::StudioInstall });
				}
				if let Some(bytes) = STAND_INS.get().and_then(|stand_ins| stand_ins(path)) {
					return Ok(Fetched { uri: uri.to_string(), bytes, source: Source::StandIn });
				}
				Err(if studio.is_some() { AssetError::NotFound(uri.to_string()) } else { AssetError::NoInstall(uri.to_string()) })
			}
			ContentId::File(path) => self.load_local_file(path, uri),
			ContentId::Asset { .. } | ContentId::Thumbnail(_) => self.load_network(id, key, uri),
		}
	}

	fn load_network(&self, id: &ContentId, key: &str, uri: &str) -> Result<Fetched, AssetError> {
		self.load_disk_or_network(key, uri, || match id {
			ContentId::Asset { id, version } => self.download_asset(*id, *version, uri),
			ContentId::Thumbnail(t) => self.download_thumbnail(t, uri),
			_ => Err(AssetError::InvalidUri(uri.to_string())),
		})
	}

	/// The disk cache under `key` (unless refreshing), else `download` (bytes, host), cached on disk.
	/// A refused download is remembered on disk too ([`refusal_ttl`]), so other processes sharing the
	/// state dir answer it at once instead of asking again.
	fn load_disk_or_network(&self, key: &str, uri: &str, download: impl FnOnce() -> Result<(Vec<u8>, String), AssetError>) -> Result<Fetched, AssetError> {
		let config = &self.inner.config;
		let use_disk = !config.refresh || self.inner.refreshed.lock().contains(key);
		if (use_disk || self.offline)
			&& let Some(bytes) = self.inner.disk.read(key)
		{
			return Ok(Fetched { uri: uri.to_string(), bytes, source: Source::DiskCache });
		}
		if self.offline || self.local_miss().is_some() {
			return Err(AssetError::Offline { uri: uri.to_string() });
		}
		let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
		if !config.refresh
			&& let Some(refusal) = self.refusal_of(key, now)
		{
			return Err(refused(uri, refusal));
		}
		if self.is_local_only() {
			self.note_local_miss(LocalMiss::Download);
			return Err(AssetError::Offline { uri: uri.to_string() });
		}

		let (bytes, host) = match download() {
			Ok(downloaded) => downloaded,
			Err(error) => {
				let refusal = match &error {
					AssetError::Http { status, reason, .. } => Some((*status, reason.clone())),
					AssetError::NotFound(_) => Some((404, None)),
					_ => None,
				};
				// an authorisation refusal is only final once a credential was tried too; one refused alike for every account at once
				let final_refusal = |status: u16, reason: &Option<RefusalReason>| !matches!(status, 401 | 403 | 409) || RefusalReason::final_at_once(reason) || self.tried_credentials();
				if let Some((status, reason)) = refusal
					&& final_refusal(status, &reason)
				{
					self.remember_refusal(key, status, reason, now);
				}
				return Err(error);
			}
		};

		let meta = Meta {
			uri: key.to_string(),
			fetched_at: now,
			source_host: host,
			size: bytes.len(),
			kind: sniff_kind(&bytes).to_string(),
		};
		// A cache write failure does not fail the fetch
		let _ = self.inner.disk.write(key, &bytes, &meta);
		if config.refresh {
			self.inner.refreshed.lock().insert(key.to_string());
		}
		Ok(Fetched { uri: uri.to_string(), bytes, source: Source::Network })
	}

	/// assetdelivery `GET /v1/assetId/{id}[/version/{v}]` (public, then Open Cloud's route with the API
	/// key, then with the cookie or through the account broker, each on an authorisation error: [`Assets::find_location`]),
	/// then the CDN location without any. Returns (bytes, CDN host).
	fn download_asset(&self, id: u64, version: Option<u64>, uri: &str) -> Result<(Vec<u8>, String), AssetError> {
		let location = self.find_location(id, version, uri)?;
		let reply = self.get(&location, None, "*/*", uri)?;
		if reply.status != 200 {
			return Err(http(uri, reply.status, None));
		}
		Ok((gunzip_if_needed(reply.body, uri)?, reply.host))
	}

	/// Where an asset's file is, asking each route while it is refused: the public route, then Open Cloud's with the API
	/// key, then assetdelivery's with the account's credential ([`Assets::next_route`]). The key's route failing
	/// otherwise (not found to it, rate limited, down) leaves the account's to try as well.
	fn find_location(&self, id: u64, version: Option<u64>, uri: &str) -> Result<String, AssetError> {
		let mut route = Route::Public;
		// the public route's refusal: the answer when the key's route has none and nothing follows it
		let mut refusal = (401, None);
		loop {
			let (url, credential) = match route {
				Route::Public => (self.assetdelivery_url(id, version), None),
				Route::Key(key) => (self.key_url(id, version), Some(key)),
				Route::Account(account) => (self.assetdelivery_url(id, version), Some(account)),
			};
			// not found to the key, which the public route said needs authentication: that refusal
			let after_key = |error: AssetError, refusal: &(u16, Option<RefusalReason>)| match error {
				AssetError::NotFound(_) => self.refused_without_credential(uri, refusal.0, refusal.1.clone()),
				error => error,
			};
			match self.asset_location(&url, credential, uri) {
				Ok(Located::Url(location)) => return Ok(location),
				// refused alike for every account (unreviewed, moderated, archived): no other route asks again
				Ok(Located::Unauthorized(status, reason)) if RefusalReason::final_at_once(&reason) => return Err(http(uri, status, reason)),
				Ok(Located::Unauthorized(status, reason)) => {
					if matches!(route, Route::Public) {
						refusal = (status, reason.clone());
					}
					match self.next_route(route) {
						Some(next) => route = next,
						None if !matches!(route, Route::Account(_)) => return Err(self.refused_without_credential(uri, status, reason)),
						None => return Err(http(uri, status, reason)),
					}
				}
				// (the key's rate limit is never got around with the account)
				Err(error) if matches!(route, Route::Key(_)) && !matches!(error, AssetError::Http { status: 429, .. }) => match self.next_route(route) {
					Some(next) => route = next,
					None => return Err(after_key(error, &refusal)),
				},
				Err(error) => return Err(error),
			}
		}
	}

	fn asset_location(&self, url: &str, credential: Option<&Credential>, uri: &str) -> Result<Located, AssetError> {
		let reply = self.get(url, credential, "application/json", uri)?;
		let parsed: Option<AssetLocation> = serde_json::from_slice(&reply.body).ok();
		if let Some(location) = parsed.as_ref().and_then(|p| p.location.clone()).filter(|l| !l.is_empty()) {
			return Ok(Located::Url(location));
		}
		// Errors arrive as HTTP 200 with {"errors":[{"code":403,"customErrorCode":19,...}]} or as plain statuses
		let (status, reason) = error_status(parsed.as_ref().and_then(|p| p.errors.as_deref()), reply.status);
		let reason = withhold_echo(reason, credential);
		match status {
			401 | 403 | 409 => Ok(Located::Unauthorized(status, reason)),
			404 => Err(AssetError::NotFound(uri.to_string())),
			_ => Err(http(uri, status, None)),
		}
	}

	/// thumbnails.roblox.com: JSON with `imageUrl` (retrying while `Pending`), then the image.
	fn download_thumbnail(&self, thumb: &Thumbnail, uri: &str) -> Result<(Vec<u8>, String), AssetError> {
		let endpoints = self.inner.client.endpoints().clone();
		let size = format!("{}x{}", thumb.width, thumb.height);
		let circular = if thumb.circular { "true" } else { "false" };

		let mut target = thumb.id;
		if thumb.kind == ThumbnailKind::GameThumbnail {
			// rbxthumb takes a place id; the API wants the universe
			let reply = self.get(&format!("{}/universes/v1/places/{}/universe", endpoints.universes, thumb.id), None, "application/json", uri)?;
			#[derive(Deserialize)]
			struct Universe {
				#[serde(rename = "universeId")]
				universe_id: Option<u64>,
			}
			target = serde_json::from_slice::<Universe>(&reply.body).ok().and_then(|u| u.universe_id).ok_or_else(|| AssetError::NotFound(uri.to_string()))?;
		}

		let (path, param) = thumbnail_endpoint(thumb.kind);
		let mut url = format!("{}/{path}?{param}={target}&size={size}&format=Png&isCircular={circular}", endpoints.thumbnails);
		if thumb.kind == ThumbnailKind::GameThumbnail {
			url.push_str("&countPerUniverse=1");
		}

		for attempt in 0..10u32 {
			let reply = self.get(&url, None, "application/json", uri)?;
			if reply.status != 200 {
				return Err(http(uri, reply.status, None));
			}
			let parsed: ThumbnailReply = serde_json::from_slice(&reply.body).map_err(|_| AssetError::Network { uri: uri.to_string(), detail: "unexpected thumbnail API reply".into() })?;
			if let Some(error) = parsed.errors.as_ref().and_then(|e| e.first()) {
				let detail = error.message.clone().unwrap_or_else(|| "thumbnail API error".into());
				return Err(AssetError::Network { uri: uri.to_string(), detail });
			}
			let Some(entry) = parsed.data.into_iter().next().map(|d| d.thumbnails.and_then(|t| t.into_iter().next()).unwrap_or(d.entry)) else {
				return Err(AssetError::NotFound(uri.to_string()));
			};
			match (entry.state.as_deref(), entry.image_url) {
				// Blocked thumbnails point at Roblox's "unapproved" placeholder, as in game
				(Some("Completed") | Some("Blocked"), Some(image)) if !image.is_empty() => {
					let reply = self.get(&image, None, "image/png,image/*", uri)?;
					if reply.status != 200 {
						return Err(http(uri, reply.status, None));
					}
					return Ok((gunzip_if_needed(reply.body, uri)?, reply.host));
				}
				(Some("Pending"), _) => std::thread::sleep(std::time::Duration::from_millis(500 + 250 * attempt as u64)),
				(state, _) => {
					return Err(AssetError::Network { uri: uri.to_string(), detail: format!("thumbnail state {}", state.unwrap_or("unknown")) });
				}
			}
		}
		Err(AssetError::Network { uri: uri.to_string(), detail: "thumbnail still pending".into() })
	}

	/// GET with retries; failures become errors about `uri` (never the request URL or headers), and so
	/// does what an account broker refused itself, in its words: that is not Roblox's answer about
	/// the asset, so it is never read or remembered as one.
	fn get(&self, url: &str, credential: Option<&Credential>, accept: &str, uri: &str) -> Result<Reply, AssetError> {
		let reply = self.inner.client.get_retrying(url, credential, accept, http::MAX_ATTEMPTS, self.when_limited).map_err(|f| AssetError::Network { uri: uri.to_string(), detail: f.describe() })?;
		match &reply.broker_error {
			Some(said) => Err(AssetError::Network { uri: uri.to_string(), detail: format!("account broker: {said} (HTTP {})", reply.status) }),
			None => Ok(reply),
		}
	}
}

/// `<base>/v1/assetId/{id}[/version/{v}]`.
fn route_url(base: &str, id: u64, version: Option<u64>) -> String {
	match version {
		Some(v) => format!("{base}/v1/assetId/{id}/version/{v}"),
		None => format!("{base}/v1/assetId/{id}"),
	}
}

/// A refusal's reason, but for a message from the API key's route that could echo the key
/// ([`apikey::may_echo`]): that is never kept, printed or remembered.
fn withhold_echo(reason: Option<RefusalReason>, credential: Option<&Credential>) -> Option<RefusalReason> {
	match (reason, credential.and_then(Credential::api_key)) {
		(Some(RefusalReason::Other(message)), Some(key)) if apikey::may_echo(&message, key.expose()) => Some(RefusalReason::Other("<message withheld>".into())),
		(reason, _) => reason,
	}
}

/// The same entry under the caller's spelling of the URI.
fn respell(fetched: Arc<Fetched>, uri: &str) -> Arc<Fetched> {
	if fetched.uri == uri {
		fetched
	} else {
		Arc::new(Fetched { uri: uri.to_string(), bytes: fetched.bytes.clone(), source: fetched.source })
	}
}

/// CDN objects are stored gzip-compressed; ureq decodes `Content-Encoding: gzip`, this handles
/// bodies that arrive compressed without the header.
fn gunzip_if_needed(body: Vec<u8>, uri: &str) -> Result<Vec<u8>, AssetError> {
	if !body.starts_with(&[0x1f, 0x8b, 0x08]) {
		return Ok(body);
	}
	use std::io::Read;
	let mut out = Vec::with_capacity(body.len() * 3);
	flate2::read::MultiGzDecoder::new(&body[..])
		.take(1 << 30)
		.read_to_end(&mut out)
		.map_err(|e| AssetError::Network { uri: uri.to_string(), detail: format!("gzip: {e}") })?;
	Ok(out)
}

enum Located {
	Url(String),
	/// Refused, other credentials may help: the status / assetdelivery error code, and why
	Unauthorized(u16, Option<RefusalReason>),
}

/// Waits between requests for a thumbnail that is being made.
#[cfg(not(test))]
pub(crate) const PENDING_WAITS_MS: [u64; 5] = [500, 1000, 2000, 2000, 2500];
#[cfg(test)]
pub(crate) const PENDING_WAITS_MS: [u64; 4] = [10, 10, 10, 10];

#[derive(Deserialize)]
struct AssetLocation {
	#[serde(alias = "Location")]
	location: Option<String>,
	#[serde(alias = "Errors")]
	errors: Option<Vec<ApiError>>,
}

#[derive(Deserialize)]
struct ApiError {
	code: Option<i64>,
	message: Option<String>,
	/// assetdelivery's finer code (18 unreviewed, 19 moderated, 21 being generated, 22 archived)
	#[serde(rename = "customErrorCode", alias = "CustomErrorCode")]
	custom_code: Option<i64>,
}

/// The status of an assetdelivery reply without a location (its first error's code, else the HTTP
/// status; 502 for a 200 without either) and, for a refusal, why.
fn error_status(errors: Option<&[ApiError]>, http_status: u16) -> (u16, Option<RefusalReason>) {
	let error = errors.and_then(|errors| errors.first());
	let code = error.and_then(|e| e.code).filter(|c| (100..600).contains(c)).map(|c| c as u16);
	let status = code.unwrap_or(if http_status == 200 { 502 } else { http_status });
	(status, RefusalReason::of(error, status))
}

pub(crate) fn thumbnail_endpoint(kind: ThumbnailKind) -> (&'static str, &'static str) {
	match kind {
		ThumbnailKind::Asset | ThumbnailKind::FontFamily => ("v1/assets", "assetIds"),
		ThumbnailKind::Avatar => ("v1/users/avatar", "userIds"),
		ThumbnailKind::AvatarBust => ("v1/users/avatar-bust", "userIds"),
		ThumbnailKind::AvatarHeadShot => ("v1/users/avatar-headshot", "userIds"),
		ThumbnailKind::BadgeIcon => ("v1/badges/icons", "badgeIds"),
		ThumbnailKind::BundleThumbnail => ("v1/bundles/thumbnails", "bundleIds"),
		ThumbnailKind::GameIcon => ("v1/games/icons", "universeIds"),
		ThumbnailKind::GamePass => ("v1/game-passes", "gamePassIds"),
		ThumbnailKind::GameThumbnail => ("v1/games/multiget/thumbnails", "universeIds"),
		ThumbnailKind::GroupIcon => ("v1/groups/icons", "groupIds"),
		ThumbnailKind::Outfit => ("v1/users/outfits", "userOutfitIds"),
	}
}

#[derive(Deserialize)]
pub(crate) struct ThumbnailReply {
	#[serde(default)]
	pub(crate) data: Vec<ThumbnailData>,
	pub(crate) errors: Option<Vec<ApiError>>,
}

#[derive(Deserialize)]
pub(crate) struct ThumbnailData {
	#[serde(flatten)]
	pub(crate) entry: ThumbnailEntry,
	/// `games/multiget/thumbnails` nests the entries
	pub(crate) thumbnails: Option<Vec<ThumbnailEntry>>,
}

#[derive(Deserialize)]
pub(crate) struct ThumbnailEntry {
	#[serde(rename = "targetId")]
	pub(crate) target_id: Option<u64>,
	pub(crate) state: Option<String>,
	#[serde(rename = "imageUrl")]
	pub(crate) image_url: Option<String>,
}

#[cfg(test)]
type LocalReadHook = Box<dyn FnMut() + Send>;

#[cfg(test)]
static BEFORE_LOCAL_READ: OnceLock<Mutex<HashMap<PathBuf, LocalReadHook>>> = OnceLock::new();

#[cfg(test)]
fn run_before_local_read_hook(path: &Path) {
	let Some(hooks) = BEFORE_LOCAL_READ.get() else {
		return;
	};
	let hook = hooks.lock().remove(path);
	if let Some(mut f) = hook {
		f();
	}
}

#[cfg(not(test))]
#[inline]
fn run_before_local_read_hook(_path: &Path) {}

#[cfg(test)]
mod local_race_tests {
	use super::*;

	/// Deterministic A -> B -> A race test on `Assets::fetch` (no sleeps):
	/// file is A when stamped, rewritten to B before `std::fs::read`, then rewritten back to A.
	/// `Assets::fetch` must NOT keep B under A's stamp in `MemoryCache`, so the next fetch of A
	/// returns A.
	#[test]
	fn fetch_does_not_cache_moving_local_file_on_a_to_b_to_a() {
		let dir = std::env::temp_dir().join(format!("r-object-assets-race-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&dir);
		std::fs::create_dir_all(&dir).unwrap();
		let state = dir.join("state");
		let path = dir.join("asset.bin");
		let bytes_a = b"asset-version-alpha";
		let bytes_b = b"asset-version-bravo";

		let assets = Assets::new(AssetConfig { offline: true, ..AssetConfig::new(&state) });
		let uri = path.to_string_lossy().to_string();

		// Fresh (content-stamped) A -> B -> A:
		std::fs::write(&path, bytes_a).unwrap();
		let hook_path = path.clone();
		BEFORE_LOCAL_READ.get_or_init(Default::default).lock().insert(
			path.clone(),
			Box::new(move || {
				std::fs::write(&hook_path, bytes_b).unwrap();
			}),
		);
		let (during, proven) = assets.fetch_checked(&uri).unwrap();
		assert_eq!(during.bytes.as_slice(), bytes_b, "hook must have swapped file to B before read");
		assert!(proven.is_none(), "moving read must report unproven stamp");
		// Now restore A on disk; MemoryCache must NOT serve B under A's stamp!
		std::fs::write(&path, bytes_a).unwrap();
		let (after, proven_after) = assets.fetch_checked(&uri).unwrap();
		assert_eq!(after.bytes.as_slice(), bytes_a, "subsequent fetch after returning to A must read A, not cached B");
		assert!(proven_after.is_some(), "settled read of A must be proven");

		// The same through `fetch_local_with_snapshot`:
		let snap_a = FileStamp::snapshot(&path).unwrap();
		// Clear memory cache by using a fresh Assets instance.
		let assets2 = Assets::new(AssetConfig { offline: true, ..AssetConfig::new(&state) });
		let hook_path2 = path.clone();
		BEFORE_LOCAL_READ.get_or_init(Default::default).lock().insert(
			path.clone(),
			Box::new(move || {
				std::fs::write(&hook_path2, bytes_b).unwrap();
			}),
		);
		let (during2, ok2) = assets2.fetch_local_with_snapshot(&uri, &path, snap_a).unwrap();
		assert_eq!(during2.bytes.as_slice(), bytes_b);
		assert!(!ok2, "fetch_local_with_snapshot must reject moving read");
		std::fs::write(&path, bytes_a).unwrap();
		let after2 = assets2.fetch(&uri).unwrap();
		assert_eq!(after2.bytes.as_slice(), bytes_a, "second Assets must not have cached B under A");
		let _ = std::fs::remove_dir_all(&dir);
	}
}
