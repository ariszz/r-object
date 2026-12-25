//! HTTP for assetdelivery, the thumbnails API and the CDN (ureq 3, rustls, no OpenSSL).
//!
//! - Redirects are followed here, not by ureq, so no request header crosses a redirect. The
//!   cookie is sent only on the first hop, and only when that URL's origin is exactly the
//!   assetdelivery origin (`https://assetdelivery.roblox.com` in production).
//! - With an account broker's token instead of the cookie ([`Credential::Broker`]), that first hop
//!   goes to the broker (`<broker>/rbx/<assetdelivery host>/<path>?<query>`) with the token, the only
//!   request that carries it; what the broker redirects to is fetched without it, like any redirect.
//! - An Open Cloud API key ([`Credential::ApiKey`]) is sent as `x-api-key` on the first hop alone, and
//!   only when that URL is the Open Cloud asset delivery route on the Open Cloud origin
//!   (`https://apis.roblox.com` in production; [`crate::apikey::route_allowed`]); its requests share
//!   one pace ([`crate::ratelimit`]).
//! - Errors carry status codes and short transport descriptions, never header values.
//! - 429 / 5xx / transport failures are retried with exponential backoff (`Retry-After` honoured); a
//!   broker's own refusal is not, but for its rate limit.
//! - Concurrent requests per client are bounded.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};

use crate::apikey;
use crate::broker::{Broker, tail_of};
use crate::cookie::Secret;
use crate::ratelimit::{self, RateLimit};

/// Largest accepted response body.
const MAX_BODY: u64 = 1 << 30;
const MAX_REDIRECTS: usize = 5;
pub(crate) const MAX_ATTEMPTS: u32 = 5;
/// Attempts a request that is rate limited gets.
const LIMITED_ATTEMPTS: u32 = 8;
/// The longest a request waits for a rate limit. One that lasts longer is its answer, without asking again.
const LONGEST_WAIT: Duration = Duration::from_secs(120);
const USER_AGENT: &str = "r-object-assets/0.1 (Roblox object renderer)";

/// Service origins (scheme://host[:port], no trailing slash).
#[derive(Clone, Debug)]
pub(crate) struct Endpoints {
	pub assetdelivery: String,
	pub thumbnails: String,
	pub universes: String,
	/// Open Cloud, whose asset delivery route takes an API key
	pub open_cloud: String,
	/// Plain http allowed (tests only)
	pub allow_http: bool,
	/// The pace of the requests without an API key, the public route's and the account's alike: a limit
	/// met as one is never got around as the other. Roblox's services: the process's ([`RateLimit::shared`])
	pub limit: Arc<RateLimit>,
	/// The pace of the downloads from where those services point (the CDN): a limit of its own. A 429 from
	/// assetdelivery held every CDN download for its pause too, so a window's file whose location was known
	/// waited 41.9 s for an asset that had nothing to do with it ([`RateLimit::shared_cdn`]).
	pub cdn_limit: Arc<RateLimit>,
}

impl Endpoints {
	pub(crate) fn production() -> Endpoints {
		Endpoints {
			assetdelivery: "https://assetdelivery.roblox.com".into(),
			thumbnails: "https://thumbnails.roblox.com".into(),
			universes: "https://apis.roblox.com".into(),
			open_cloud: apikey::ORIGIN.into(),
			allow_http: false,
			limit: RateLimit::shared(),
			cdn_limit: RateLimit::shared_cdn(),
		}
	}
}

/// What a request does about a rate limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WhenLimited {
	/// Waits for it to pass, then goes.
	Wait,
	/// Is answered 429 at once, for its caller to send again when [`Client::limited`] no longer holds.
	GiveBack,
	/// [`WhenLimited::GiveBack`] for the download ahead: a pause holds it to its end, never [`ratelimit::PROBE_AFTER`].
	Ahead,
}

/// What authenticates a request: to the assetdelivery origin (the account's cookie or broker), or to
/// Open Cloud's asset delivery route (an API key).
#[derive(Debug)]
pub(crate) enum Credential {
	/// The account cookie, sent to assetdelivery itself
	Cookie(Secret),
	/// A token for an account broker, which holds the session: the request goes to the broker
	Broker(Broker),
	/// An Open Cloud API key, sent to Open Cloud's asset delivery route alone
	ApiKey(Secret),
}

impl Credential {
	fn broker(&self) -> Option<&Broker> {
		match self {
			Credential::Broker(broker) => Some(broker),
			Credential::Cookie(_) | Credential::ApiKey(_) => None,
		}
	}

	pub(crate) fn api_key(&self) -> Option<&Secret> {
		match self {
			Credential::ApiKey(key) => Some(key),
			Credential::Cookie(_) | Credential::Broker(_) => None,
		}
	}
}

/// A response.
pub(crate) struct Reply {
	pub status: u16,
	pub body: Vec<u8>,
	/// Host that sent this response (after redirects)
	pub host: String,
	pub retry_after: Option<Duration>,
	/// What the reply said of the rate limit (`x-ratelimit-*`)
	pub limits: ratelimit::Headers,
	/// The account broker refused the request itself (`X-Broker-Error`): what it said. The status is
	/// then the broker's, not Roblox's, and the body is dropped.
	pub broker_error: Option<String>,
}

impl Reply {
	/// Whether it says to come back later, and so nothing about what was asked for.
	pub(crate) fn limited(&self) -> bool {
		ratelimit::limited(self.status, self.retry_after)
	}

	/// The answer to a request that is not sent: a rate limit has `wait` to go.
	fn unsent(wait: Duration) -> Reply {
		Reply { status: 429, body: Vec::new(), host: String::new(), retry_after: Some(wait), limits: ratelimit::Headers::default(), broker_error: None }
	}
}

/// A failed request (no response).
#[derive(Debug, Clone)]
pub(crate) enum Failure {
	/// Connection, TLS, timeout, ... with a short description
	Transport(String),
	/// The URL is unusable (not http(s), userinfo, http where https is required)
	BadUrl(&'static str),
}

impl Failure {
	pub(crate) fn describe(&self) -> String {
		match self {
			Failure::Transport(d) => d.clone(),
			Failure::BadUrl(d) => format!("unusable URL ({d})"),
		}
	}
}

/// `scheme://host[:port]` of an http(s) URL, lowercased, default port dropped. `None` for
/// anything else, including URLs with userinfo (`user@host`).
pub(crate) fn origin_of(url: &str) -> Option<String> {
	let (scheme, rest) = url.split_once("://")?;
	let scheme = scheme.to_ascii_lowercase();
	if scheme != "http" && scheme != "https" {
		return None;
	}
	let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
	let authority = &rest[..authority_end];
	if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
		return None;
	}
	let authority = authority.to_ascii_lowercase();
	let (host, port) = match authority.rsplit_once(':') {
		Some((h, p)) if !h.contains(']') || h.ends_with(']') => (h.to_string(), Some(p.parse::<u16>().ok()?)),
		_ => (authority.clone(), None),
	};
	let default = if scheme == "https" { 443 } else { 80 };
	Some(match port {
		Some(p) if p != default => format!("{scheme}://{host}:{p}"),
		_ => format!("{scheme}://{host}"),
	})
}

fn host_of(url: &str) -> String {
	origin_of(url).and_then(|o| o.split_once("://").map(|(_, h)| h.to_string())).unwrap_or_default()
}

/// Resolves a `Location` header against the URL that returned it.
fn resolve_location(base: &str, location: &str) -> Option<String> {
	let location = location.trim();
	if location.contains("://") {
		return Some(location.to_string());
	}
	let origin = origin_of(base)?;
	if let Some(rest) = location.strip_prefix("//") {
		let scheme = origin.split("://").next()?;
		return Some(format!("{scheme}://{rest}"));
	}
	if location.starts_with('/') {
		return Some(format!("{origin}{location}"));
	}
	// Relative to the base path's directory
	let path = base.splitn(4, '/').nth(3).unwrap_or("");
	let path = path.split(['?', '#']).next().unwrap_or("");
	let dir = path.rsplit_once('/').map_or("", |(d, _)| d);
	Some(if dir.is_empty() { format!("{origin}/{location}") } else { format!("{origin}/{dir}/{location}") })
}

/// Counting semaphore bounding concurrent requests.
struct Permits {
	free: Mutex<usize>,
	cond: Condvar,
}

impl Permits {
	fn acquire(&self) -> PermitGuard<'_> {
		let mut free = self.free.lock();
		while *free == 0 {
			self.cond.wait(&mut free);
		}
		*free -= 1;
		PermitGuard(self)
	}
}

struct PermitGuard<'a>(&'a Permits);

impl Drop for PermitGuard<'_> {
	fn drop(&mut self) {
		*self.0.free.lock() += 1;
		self.0.cond.notify_one();
	}
}

#[derive(Default)]
struct HostStats {
	requests: usize,
	conns: usize,
	tls: usize,
	active: usize,
	peak_concurrent: usize,
	peak_1s: usize,
	window: VecDeque<Instant>,
	r429: usize,
	bytes: u64,
	first: Option<Instant>,
	last: Option<Instant>,
}

struct CountingConnector {
	inner: ureq::unversioned::transport::DefaultConnector,
	stats: Arc<Mutex<BTreeMap<String, HostStats>>>,
}

impl std::fmt::Debug for CountingConnector {
	fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
		f.debug_struct("CountingConnector").finish()
	}
}

impl ureq::unversioned::transport::Connector<()> for CountingConnector {
	type Out = Box<dyn ureq::unversioned::transport::Transport>;

	fn connect(
		&self,
		details: &ureq::unversioned::transport::ConnectionDetails,
		chained: Option<()>,
	) -> Result<Option<Self::Out>, ureq::Error> {
		let res = self.inner.connect(details, chained)?;
		if let Some(transport) = &res {
			let authority = details.uri.authority().map_or("", |a| a.as_str()).to_ascii_lowercase();
			let host = authority.strip_suffix(":443").or_else(|| authority.strip_suffix(":80")).unwrap_or(&authority).to_string();
			let mut map = self.stats.lock();
			let entry = map.entry(host).or_default();
			entry.conns += 1;
			if transport.is_tls() {
				entry.tls += 1;
			}
		}
		Ok(res)
	}
}

struct StatsGuard<'a> {
	stats: Option<&'a Mutex<BTreeMap<String, HostStats>>>,
	host: String,
	status: u16,
	bytes: u64,
}

impl<'a> StatsGuard<'a> {
	fn start(stats: Option<&'a Mutex<BTreeMap<String, HostStats>>>, host: String) -> Self {
		if let Some(stats) = stats {
			let now = Instant::now();
			let mut map = stats.lock();
			let entry = map.entry(host.clone()).or_default();
			entry.requests += 1;
			entry.active += 1;
			entry.peak_concurrent = entry.peak_concurrent.max(entry.active);
			while entry.window.front().is_some_and(|t| now.saturating_duration_since(*t) >= Duration::from_secs(1)) {
				entry.window.pop_front();
			}
			entry.window.push_back(now);
			entry.peak_1s = entry.peak_1s.max(entry.window.len());
			entry.first.get_or_insert(now);
		}
		Self { stats, host, status: 0, bytes: 0 }
	}

	fn finish(&mut self, status: u16, bytes: usize) {
		self.status = status;
		self.bytes = bytes as u64;
	}
}

impl Drop for StatsGuard<'_> {
	fn drop(&mut self) {
		if let Some(stats) = self.stats {
			let now = Instant::now();
			let mut map = stats.lock();
			if let Some(entry) = map.get_mut(&self.host) {
				entry.active = entry.active.saturating_sub(1);
				entry.last = Some(now);
				entry.bytes += self.bytes;
				if self.status == 429 {
					entry.r429 += 1;
				}
			}
		}
	}
}

pub(crate) struct Client {
	agent: ureq::Agent,
	/// For an account broker on this machine over plain http (a tunnel), made on first use
	loopback: OnceLock<ureq::Agent>,
	endpoints: Endpoints,
	permits: Permits,
	/// Opt-in cap on concurrent requests to the assetdelivery origin across `Fetcher`, `Assets::warm`, and direct `Assets::fetch`.
	locate_permits: Permits,
	cap_locate: AtomicBool,
	/// Extra headers for assetdelivery requests (first hop only)
	assetdelivery_headers: Vec<(String, String)>,
	/// The pace of the requests with an API key
	key_limit: RateLimit,
	/// Last `x-csrf-token` accepted by assetdelivery for cookie-authenticated POSTs
	csrf: Mutex<Option<String>>,
	/// Opt-in per-host request metrics (`R_OBJECT_HTTP_STATS=1`), printed on drop
	stats: Option<Arc<Mutex<BTreeMap<String, HostStats>>>>,
}

impl Drop for Client {
	fn drop(&mut self) {
		let Some(stats) = &self.stats else { return };
		let map = stats.lock();
		for (host, entry) in map.iter() {
			let wall = match (entry.first, entry.last) {
				(Some(first), Some(last)) => last.saturating_duration_since(first).as_secs_f64(),
				_ => 0.0,
			};
			let req_s = if wall > 0.0 { entry.requests as f64 / wall } else { entry.requests as f64 };
			eprintln!(
				"r-object-assets http-stats: host={host} reqs={} conns={} tls={} peak_conc={} peak_1s={} r429={} bytes={} wall_s={wall:.3} avg_req_s={req_s:.2}",
				entry.requests, entry.conns, entry.tls, entry.peak_concurrent, entry.peak_1s, entry.r429, entry.bytes
			);
		}
	}
}

/// An agent that follows no redirects and takes statuses as answers. `local`: plain http allowed and
/// never through a proxy from the environment. Sizes the keep-alive pool to `max_concurrent` so
/// parallel CDN downloads reuse connections instead of repeating TCP+TLS handshakes per file
/// (`R_OBJECT_HTTP_LEGACY_POOL=1` restores ureq's 3-per-host / 10-total defaults).
fn agent(local: bool, max_concurrent: usize, stats: Option<&Arc<Mutex<BTreeMap<String, HostStats>>>>) -> ureq::Agent {
	let mut builder = ureq::Agent::config_builder()
		.max_redirects(0)
		.http_status_as_error(false)
		.https_only(!local)
		.user_agent(USER_AGENT)
		.timeout_connect(Some(Duration::from_secs(15)))
		.timeout_send_request(Some(Duration::from_secs(30)))
		.timeout_recv_response(Some(Duration::from_secs(60)))
		.timeout_recv_body(Some(Duration::from_secs(300)));
	if !legacy_pool_enabled() {
		let per_host = max_concurrent.clamp(16, 64);
		builder = builder.max_idle_connections_per_host(per_host).max_idle_connections(per_host * 2).max_idle_age(Duration::from_secs(60));
	}
	if local {
		builder = builder.proxy(None);
	}
	let config = builder.build();
	if let Some(stats) = stats {
		ureq::Agent::with_parts(
			config,
			CountingConnector { inner: ureq::unversioned::transport::DefaultConnector::default(), stats: stats.clone() },
			ureq::unversioned::resolver::DefaultResolver::default(),
		)
	} else {
		config.into()
	}
}

/// Largest body read of a broker's refusal.
const MAX_REFUSAL: u64 = 64 << 10;

impl Client {
	pub(crate) fn new(endpoints: Endpoints, max_concurrent: usize, assetdelivery_headers: &[(String, String)]) -> Client {
		let assetdelivery_headers = assetdelivery_headers
			.iter()
			.filter(|(name, value)| {
				let name_ok = !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
				let value_ok = value.bytes().all(|b| b == b'\t' || (b' '..=b'~').contains(&b));
				let reserved = ["cookie", "authorization", "host", "content-length"].iter().any(|r| name.eq_ignore_ascii_case(r));
				name_ok && value_ok && !reserved
			})
			.cloned()
			.collect();
		let max_concurrent = max_concurrent.max(1);
		let stats = http_stats_enabled().then(|| Arc::new(Mutex::new(BTreeMap::new())));
		let agent = agent(endpoints.allow_http, max_concurrent, stats.as_ref());
		let key_limit = RateLimit::never_probed();
		Client {
			agent,
			loopback: OnceLock::new(),
			endpoints,
			permits: Permits { free: Mutex::new(max_concurrent), cond: Condvar::new() },
			locate_permits: Permits { free: Mutex::new(max_concurrent.min(3)), cond: Condvar::new() },
			cap_locate: AtomicBool::new(assetdelivery_cap_env()),
			assetdelivery_headers,
			key_limit,
			csrf: Mutex::new(None),
			stats,
		}
	}

	/// Enables or disables the client-wide concurrency cap of 3 on assetdelivery requests.
	pub(crate) fn set_locate_cap(&self, enabled: bool) {
		self.cap_locate.store(enabled, Ordering::Relaxed);
	}

	/// Whether a rate limit holds requests back now (`ahead`: the download ahead's, [`RateLimit::admit`]).
	#[cfg(test)]
	pub(crate) fn limited(&self, ahead: bool) -> bool {
		self.lookups_limited(ahead) || self.downloads_limited(ahead)
	}

	/// Whether a limit holds back a request to Roblox's services: a lookup.
	pub(crate) fn lookups_limited(&self, ahead: bool) -> bool {
		[&*self.endpoints.limit, &self.key_limit].iter().any(|limit| limit.paused(limit.now(), ahead))
	}

	/// Whether a limit holds back a download from the CDN.
	pub(crate) fn downloads_limited(&self, ahead: bool) -> bool {
		let limit = &self.endpoints.cdn_limit;
		limit.paused(limit.now(), ahead)
	}

	/// The limit a request without the API key to `url` keeps to: Roblox's services', or the CDN's for any
	/// other origin ([`Endpoints::cdn_limit`]).
	fn limit_for(&self, url: &str) -> &RateLimit {
		if !cdn_limit_enabled() {
			return &self.endpoints.limit;
		}
		let origin = origin_of(url);
		let services = [&self.endpoints.assetdelivery, &self.endpoints.thumbnails, &self.endpoints.universes, &self.endpoints.open_cloud];
		if origin.is_none() || services.iter().any(|service| origin_of(service) == origin) { &self.endpoints.limit } else { &self.endpoints.cdn_limit }
	}

	/// How long the download ahead's next lookup waits first ([`RateLimit::lookup_ahead`]); `None`: it goes now.
	pub(crate) fn lookup_ahead(&self) -> Option<Duration> {
		let limit = &self.endpoints.limit;
		limit.lookup_ahead(limit.now())
	}

	/// Whether a request that met a rate limit is still to be answered.
	pub(crate) fn awaits_limit(&self) -> bool {
		self.endpoints.limit.awaited() || self.endpoints.cdn_limit.awaited() || self.key_limit.awaited()
	}

	/// Takes in a rate limit that the body of a reply told of, to a request sent at `sent` ([`RateLimit::now`]).
	pub(crate) fn note_limit(&self, sent: Instant) {
		let limit = &self.endpoints.limit;
		limit.observe_status(sent, limit.now(), 429, None, random());
	}

	pub(crate) fn endpoints(&self) -> &Endpoints {
		&self.endpoints
	}

	/// The agent that reaches `broker`: its URL is https, or http on this machine ([`crate::broker::base_url`]).
	fn broker_agent(&self, broker: &Broker) -> &ureq::Agent {
		if broker.base.starts_with("https://") { &self.agent } else { self.loopback.get_or_init(|| agent(true, 16, self.stats.as_ref())) }
	}

	/// Whether the cookie may be sent to `url`: exactly the assetdelivery origin.
	fn cookie_allowed(&self, url: &str) -> bool {
		match (origin_of(url), origin_of(&self.endpoints.assetdelivery)) {
			(Some(a), Some(b)) => a == b,
			_ => false,
		}
	}

	/// Whether an API key may be sent to `url`: exactly the Open Cloud origin (in production
	/// `https://apis.roblox.com` alone, whatever the endpoints say) and its asset delivery route.
	fn key_allowed(&self, url: &str) -> bool {
		let (Some(origin), Some(open_cloud)) = (origin_of(url), origin_of(&self.endpoints.open_cloud)) else {
			return false;
		};
		let secure = self.endpoints.allow_http || origin == apikey::ORIGIN;
		origin == open_cloud && secure && apikey::route_allowed(tail_of(url))
	}

	/// One GET, following redirects without any of the original headers. The credential goes only on
	/// the first hop: the cookie to the assetdelivery origin, a broker's token to the broker, which is
	/// sent an assetdelivery request in its place, an API key to Open Cloud's asset delivery route.
	pub(crate) fn get(&self, url: &str, credential: Option<&Credential>, accept: &str) -> Result<Reply, Failure> {
		let mut current = url.to_string();
		for hop in 0..=MAX_REDIRECTS {
			let origin = origin_of(&current).ok_or(Failure::BadUrl("not an http(s) URL"))?;
			if !self.endpoints.allow_http && !origin.starts_with("https://") {
				return Err(Failure::BadUrl("plain http"));
			}

			// Only the first hop to the assetdelivery origin carries the credential and extra headers
			let to_assetdelivery = hop == 0 && self.cookie_allowed(&current);
			let key = credential.and_then(Credential::api_key).filter(|_| hop == 0 && self.key_allowed(&current));
			let broker = credential.filter(|_| to_assetdelivery).and_then(Credential::broker);
			let mut request = match broker {
				Some(broker) => self.broker_agent(broker).get(broker.forward(&current).ok_or(Failure::BadUrl("not an http(s) URL"))?),
				None => self.agent.get(&current),
			}
			.header("Accept", accept);
			if to_assetdelivery {
				for (name, value) in &self.assetdelivery_headers {
					request = request.header(name.as_str(), value.as_str());
				}
				request = match credential {
					Some(Credential::Cookie(secret)) => request.header("Cookie", format!(".ROBLOSECURITY={}", secret.expose())),
					Some(Credential::Broker(broker)) => request.header("Authorization", format!("Bearer {}", broker.token.expose())),
					Some(Credential::ApiKey(_)) | None => request,
				};
			}
			if let Some(key) = key {
				request = request.header("x-api-key", key.expose());
			}

			let limit_locate = to_assetdelivery && self.cap_locate.load(Ordering::Relaxed) && !crate::warm::legacy_batch() && (!self.endpoints.allow_http || current.contains("/v1/asset"));
			let _locate = limit_locate.then(|| self.locate_permits.acquire());
			let _permit = self.permits.acquire();
			let mut stat = StatsGuard::start(self.stats.as_deref(), host_of(&current));
			let mut response = request.call().map_err(|e| Failure::Transport(describe(&e)))?;
			let status = response.status().as_u16();
			let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
			let retry_after = header("retry-after").and_then(|v| v.trim().parse::<u64>().ok()).map(Duration::from_secs);
			let limits = ratelimit::Headers::parse(header);

			if let Some(broker) = broker
				&& let Some(code) = header("x-broker-error")
			{
				let said = response.body_mut().with_config().limit(MAX_REFUSAL).read_to_vec().unwrap_or_default();
				stat.finish(status, said.len());
				return Ok(Reply { status, body: Vec::new(), host: host_of(&current), retry_after, limits, broker_error: Some(broker.refusal(&code, &said)) });
			}

			if matches!(status, 301 | 302 | 303 | 307 | 308) {
				stat.finish(status, 0);
				let Some(location) = header("location") else {
					return Ok(Reply { status, body: Vec::new(), host: host_of(&current), retry_after: None, limits, broker_error: None });
				};
				current = resolve_location(&current, &location).ok_or(Failure::BadUrl("redirect target"))?;
				continue;
			}

			let body = response
				.body_mut()
				.with_config()
				.limit(MAX_BODY)
				.read_to_vec()
				.map_err(|e| Failure::Transport(describe(&e)))?;
			stat.finish(status, body.len());
			return Ok(Reply { status, body, host: host_of(&current), retry_after, limits, broker_error: None });
		}
		Err(Failure::Transport("too many redirects".into()))
	}

	/// One POST of a JSON body for the assetdelivery origin, the only place it may be for (the
	/// credential with it), no redirects followed. A 403 carrying `x-csrf-token` is answered once with
	/// the token, as Roblox's web APIs ask of cookie-authenticated POSTs; a broker answers that
	/// challenge itself, so a request sent to one never carries a CSRF token.
	pub(crate) fn post_json(&self, url: &str, body: &[u8], credential: Option<&Credential>) -> Result<Reply, Failure> {
		if !self.cookie_allowed(url) {
			return Err(Failure::BadUrl("POST only to assetdelivery"));
		}
		if credential.and_then(Credential::api_key).is_some() {
			return Err(Failure::BadUrl("an API key has no batch route"));
		}
		let broker = credential.and_then(Credential::broker);
		let cache_csrf = broker.is_none() && matches!(credential, Some(Credential::Cookie(_))) && !crate::warm::legacy_batch();
		let mut csrf: Option<String> = if cache_csrf { self.csrf.lock().clone() } else { None };
		let mut challenged = false;
		loop {
			let mut request = match broker {
				Some(broker) => self.broker_agent(broker).post(broker.forward(url).ok_or(Failure::BadUrl("not an http(s) URL"))?),
				None => self.agent.post(url),
			}
			.header("Accept", "application/json")
			.header("Content-Type", "application/json");
			for (name, value) in &self.assetdelivery_headers {
				request = request.header(name.as_str(), value.as_str());
			}
			request = match credential {
				Some(Credential::Cookie(secret)) => request.header("Cookie", format!(".ROBLOSECURITY={}", secret.expose())),
				Some(Credential::Broker(broker)) => request.header("Authorization", format!("Bearer {}", broker.token.expose())),
				Some(Credential::ApiKey(_)) | None => request,
			};
			if let Some(token) = &csrf {
				request = request.header("X-CSRF-TOKEN", token.as_str());
			}
			let _locate = (self.cap_locate.load(Ordering::Relaxed) && !crate::warm::legacy_batch()).then(|| self.locate_permits.acquire());
			let _permit = self.permits.acquire();
			let mut stat = StatsGuard::start(self.stats.as_deref(), host_of(url));
			let mut response = request.send(body).map_err(|e| Failure::Transport(describe(&e)))?;
			let status = response.status().as_u16();
			let header = |name: &str| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
			let retry_after = header("retry-after").and_then(|v| v.trim().parse::<u64>().ok()).map(Duration::from_secs);
			let limits = ratelimit::Headers::parse(header);
			if let Some(broker) = broker
				&& let Some(code) = header("x-broker-error")
			{
				let said = response.body_mut().with_config().limit(MAX_REFUSAL).read_to_vec().unwrap_or_default();
				stat.finish(status, said.len());
				return Ok(Reply { status, body: Vec::new(), host: host_of(url), retry_after, limits, broker_error: Some(broker.refusal(&code, &said)) });
			}
			if status == 403
				&& !challenged
				&& broker.is_none()
				&& let Some(token) = header("x-csrf-token").filter(|token| !token.is_empty())
			{
				stat.finish(status, 0);
				if cache_csrf {
					*self.csrf.lock() = Some(token.clone());
				}
				csrf = Some(token);
				challenged = true;
				continue;
			}
			let body = response.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(|e| Failure::Transport(describe(&e)))?;
			stat.finish(status, body.len());
			return Ok(Reply { status, body, host: host_of(url), retry_after, limits, broker_error: None });
		}
	}

	/// [`Client::post_json`] with [`Client::get_retrying`]'s retries.
	pub(crate) fn post_json_retrying(&self, url: &str, body: &[u8], credential: Option<&Credential>, patience: u32, when: WhenLimited) -> Result<Reply, Failure> {
		self.retrying(false, url, patience, when, || self.post_json(url, body, credential))
	}

	/// [`Client::get`] with retries. A rate limit (429, or a 503 with a `Retry-After`) pauses every request
	/// that shares it ([`crate::ratelimit`]: the API key's, or the one of all others), and `when` says what
	/// this one does meanwhile. Other 5xx responses and transport failures are retried with exponential
	/// backoff (0.25 s doubling), `patience` attempts (1: the first failure is the answer). What a broker
	/// refuses itself is the answer at once (a signed-out account stays signed out), but for its rate limit.
	pub(crate) fn get_retrying(&self, url: &str, credential: Option<&Credential>, accept: &str, patience: u32, when: WhenLimited) -> Result<Reply, Failure> {
		self.retrying(credential.and_then(Credential::api_key).is_some(), url, patience, when, || self.get(url, credential, accept))
	}

	fn retrying(&self, with_key: bool, url: &str, patience: u32, when: WhenLimited, request: impl Fn() -> Result<Reply, Failure>) -> Result<Reply, Failure> {
		let limit = if with_key { &self.key_limit } else { self.limit_for(url) };
		let started = Instant::now();
		let mut waiting = None;
		let mut attempt = 0u32;
		loop {
			while let Some(wait) = limit.admit(limit.now(), when == WhenLimited::Ahead) {
				if when != WhenLimited::Wait || started.elapsed() + wait > LONGEST_WAIT {
					return Ok(Reply::unsent(wait));
				}
				waiting.get_or_insert_with(|| limit.waiting());
				// (not all at the same moment)
				std::thread::sleep(wait + Duration::from_millis(250).mul_f64(random()));
			}
			attempt += 1;
			let sent = limit.now();
			let result = request();
			if let Ok(reply) = &result {
				// what is left of a window is the key's: the others ask several services
				let limits = ratelimit::Headers { remaining: reply.limits.remaining.filter(|_| with_key), ..reply.limits };
				limit.observe(sent, limit.now(), reply.status, &limits, reply.retry_after, random());
			}
			let limited = matches!(&result, Ok(reply) if reply.limited());
			let again = match &result {
				Ok(reply) if reply.status == 429 => true,
				Ok(reply) => reply.broker_error.is_none() && matches!(reply.status, 500 | 502 | 503 | 504),
				Err(Failure::Transport(_)) => true,
				Err(Failure::BadUrl(_)) => false,
			};
			// a rate limit passes on its own; a server that does not answer is waited for as long as `patience` says
			let attempts = if matches!(&result, Ok(reply) if reply.status == 429) { LIMITED_ATTEMPTS } else { patience };
			if !again || attempt >= attempts || (limited && when != WhenLimited::Wait) {
				return result;
			}
			if limited {
				// the pause above is the wait
				waiting.get_or_insert_with(|| limit.waiting());
				continue;
			}
			std::thread::sleep(Duration::from_millis(250u64 << (attempt - 1).min(6)) + Duration::from_millis(100).mul_f64(random()));
		}
	}
}

/// On unless `R_OBJECT_CDN_LIMIT=0`, which has the CDN's downloads keep to the services' pause as before.
fn cdn_limit_enabled() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("R_OBJECT_CDN_LIMIT").as_deref() != Ok("0"))
}

/// `R_OBJECT_HTTP_STATS=1`: report per-host request counts, peak concurrency and rate on stderr.
fn http_stats_enabled() -> bool {
	std::env::var("R_OBJECT_HTTP_STATS").as_deref() == Ok("1")
}

/// `R_OBJECT_HTTP_LEGACY_POOL=1`: restore ureq's default 3-per-host / 10-total idle connection pool.
fn legacy_pool_enabled() -> bool {
	std::env::var("R_OBJECT_HTTP_LEGACY_POOL").as_deref() == Ok("1")
}

/// `R_OBJECT_ASSETDELIVERY_CAP=1`: opt into capping concurrent assetdelivery requests at 3 across
/// `Fetcher`, `Assets::warm`, and direct `Assets::fetch` (off by default).
fn assetdelivery_cap_env() -> bool {
	std::env::var("R_OBJECT_ASSETDELIVERY_CAP").as_deref() == Ok("1")
}

/// A number from 0 to 1, another for every thread and call.
fn random() -> f64 {
	use std::hash::{BuildHasher, Hasher};
	let bits = std::hash::RandomState::new().build_hasher().finish();
	(bits >> 11) as f64 / (1u64 << 53) as f64
}

/// Short description of a transport error: no URLs, no header values.
fn describe(error: &ureq::Error) -> String {
	match error {
		ureq::Error::Timeout(which) => format!("timed out ({which:?})"),
		ureq::Error::Io(e) => format!("I/O error ({:?})", e.kind()),
		ureq::Error::HostNotFound => "host not found".into(),
		ureq::Error::ConnectionFailed => "connection failed".into(),
		ureq::Error::BodyExceedsLimit(limit) => format!("response larger than {limit} bytes"),
		ureq::Error::TooManyRedirects => "too many redirects".into(),
		ureq::Error::Tls(_) | ureq::Error::Rustls(_) => "TLS error".into(),
		ureq::Error::Decompress(kind, _) => format!("{kind} decompression failed"),
		ureq::Error::BodyStalled => "response body stalled".into(),
		ureq::Error::StatusCode(code) => format!("HTTP {code}"),
		_ => "request failed".into(),
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn origins() {
		assert_eq!(origin_of("https://assetdelivery.roblox.com/v1/assetId/1").as_deref(), Some("https://assetdelivery.roblox.com"));
		assert_eq!(origin_of("HTTPS://AssetDelivery.Roblox.com:443/x").as_deref(), Some("https://assetdelivery.roblox.com"));
		assert_eq!(origin_of("http://127.0.0.1:8080/x?y").as_deref(), Some("http://127.0.0.1:8080"));
		// Lookalikes and tricks are different origins or rejected
		assert_eq!(origin_of("https://assetdelivery.roblox.com.evil.com/").as_deref(), Some("https://assetdelivery.roblox.com.evil.com"));
		assert_eq!(origin_of("https://assetdelivery.roblox.com@evil.com/"), None);
		assert_eq!(origin_of("https://assetdelivery.roblox.com:8443/").as_deref(), Some("https://assetdelivery.roblox.com:8443"));
		assert_eq!(origin_of("ftp://assetdelivery.roblox.com/"), None);
		assert_eq!(origin_of("assetdelivery.roblox.com/"), None);
	}

	#[test]
	fn locations() {
		let base = "https://a.example/one/two?q=1";
		assert_eq!(resolve_location(base, "https://b.example/x").as_deref(), Some("https://b.example/x"));
		assert_eq!(resolve_location(base, "//c.example/y").as_deref(), Some("https://c.example/y"));
		assert_eq!(resolve_location(base, "/z").as_deref(), Some("https://a.example/z"));
		assert_eq!(resolve_location(base, "w").as_deref(), Some("https://a.example/one/w"));
	}

	#[test]
	fn cookie_only_for_the_exact_origin() {
		let client = Client::new(Endpoints::production(), 1, &[]);
		assert!(client.cookie_allowed("https://assetdelivery.roblox.com/v1/assetId/1"));
		assert!(client.cookie_allowed("https://ASSETDELIVERY.roblox.com:443/v1/assetId/1"));
		assert!(!client.cookie_allowed("http://assetdelivery.roblox.com/v1/assetId/1"));
		assert!(!client.cookie_allowed("https://assetdelivery.roblox.com.evil.com/"));
		assert!(!client.cookie_allowed("https://assetdelivery.roblox.com@evil.com/"));
		assert!(!client.cookie_allowed("https://fts.rbxcdn.com/sc5/abc"));
		assert!(!client.cookie_allowed("https://thumbnails.roblox.com/v1/assets"));
		assert!(!client.cookie_allowed("https://www.roblox.com/asset/?id=1"));
	}

	#[test]
	fn api_key_only_for_open_clouds_asset_route() {
		let client = Client::new(Endpoints::production(), 1, &[]);
		assert!(client.key_allowed("https://apis.roblox.com/asset-delivery-api/v1/assetId/1"));
		assert!(client.key_allowed("https://APIS.roblox.com:443/asset-delivery-api/v1/assetId/1/version/2"));
		for refused in [
			"http://apis.roblox.com/asset-delivery-api/v1/assetId/1",
			"https://apis.roblox.com:8443/asset-delivery-api/v1/assetId/1",
			"https://apis.roblox.com.evil.com/asset-delivery-api/v1/assetId/1",
			"https://assetdelivery.roblox.com/v1/assetId/1",
			"https://assetdelivery.roblox.com/asset-delivery-api/v1/assetId/1",
			"https://apis.roblox.com/universes/v1/places/1/universe",
			"https://apis.roblox.com/asset-delivery-api/v1/assets/batch",
			"https://apis.roblox.com/asset-delivery-api/v1/assetId/1?id=2",
			"https://fts.rbxcdn.com/asset-delivery-api/v1/assetId/1",
			"https://thumbnails.roblox.com/asset-delivery-api/v1/assetId/1",
		] {
			assert!(!client.key_allowed(refused), "{refused}");
		}
		// userinfo names no host
		const AT: char = '@';
		assert!(!client.key_allowed(&format!("https://apis.roblox.com{AT}evil.com/asset-delivery-api/v1/assetId/1")));
		// endpoints naming another Open Cloud origin outside the tests send it nowhere
		let elsewhere = Client::new(Endpoints { open_cloud: "https://elsewhere.example".into(), ..Endpoints::production() }, 1, &[]);
		assert!(!elsewhere.key_allowed("https://elsewhere.example/asset-delivery-api/v1/assetId/1"));
		assert!(!elsewhere.key_allowed("https://apis.roblox.com/asset-delivery-api/v1/assetId/1"));
		// a POST never carries it
		let key = Credential::ApiKey(Secret::plain("TEST-API-KEY-0123456789").unwrap());
		assert!(matches!(client.post_json("https://assetdelivery.roblox.com/v1/assets/batch", b"[]", Some(&key)), Err(Failure::BadUrl(_))));
	}

	#[test]
	fn keep_alive_pool_reuses_connections_across_concurrent_waves() {
		use std::io::{Read, Write};
		use std::net::TcpListener;
		use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

		let listener = TcpListener::bind("127.0.0.1:0").unwrap();
		let port = listener.local_addr().unwrap().port();
		let accepts = Arc::new(AtomicUsize::new(0));
		let stop = Arc::new(AtomicBool::new(false));
		let accepts_srv = accepts.clone();
		let stop_srv = stop.clone();
		let srv = std::thread::spawn(move || {
			for stream in listener.incoming() {
				if stop_srv.load(Ordering::SeqCst) {
					break;
				}
				let Ok(mut stream) = stream else { continue };
				accepts_srv.fetch_add(1, Ordering::SeqCst);
				std::thread::spawn(move || {
					// (no limit on the wait for the next request: on a machine that took longer than one between the
					// waves, wave 2 had to open new sockets. The client closes them as it goes.)
					let mut buf = [0u8; 4096];
					let mut pending = Vec::new();
					loop {
						while !pending.windows(4).any(|w| w == b"\r\n\r\n") {
							match stream.read(&mut buf) {
								Ok(0) | Err(_) => return,
								Ok(n) => pending.extend_from_slice(&buf[..n]),
							}
						}
						let end = pending.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
						pending.drain(..end);
						let body = b"ok";
						let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n", body.len());
						if stream.write_all(resp.as_bytes()).is_err() || stream.write_all(body).is_err() {
							return;
						}
					}
				});
			}
		});

		let url = format!("http://127.0.0.1:{port}/file");
		let client = Client::new(Endpoints { allow_http: true, ..Endpoints::production() }, 16, &[]);
		// Two waves of 8 concurrent requests: with per-host pool >= 16, wave 2 reuses wave 1's sockets
		// (default pool of 3 would open 5 new sockets in wave 2).
		for _wave in 0..2 {
			std::thread::scope(|scope| {
				for _ in 0..8 {
					scope.spawn(|| {
						let reply = client.get(&url, None, "*/*").unwrap();
						assert_eq!(reply.status, 200);
					});
				}
			});
		}
		let opened = accepts.load(Ordering::SeqCst);
		assert!(opened <= 8, "expected <= 8 TCP connections across 2 waves of 8 concurrent GETs, got {opened}");
		stop.store(true, Ordering::SeqCst);
		let _ = std::net::TcpStream::connect(("127.0.0.1", port));
		let _ = srv.join();
	}
}
