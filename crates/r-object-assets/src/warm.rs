//! Filling the disk cache many files at a time ([`Assets::warm`]): assetdelivery's batch endpoint
//! (`POST /v1/assets/batch`) answers the locations of many assets per request, and the CDN files
//! come side by side. A later [`Assets::fetch`] then reads the disk.
//!
//! One file through [`Assets::fetch`] costs a round trip to assetdelivery (two for a private asset:
//! the public route first, then the cookie's) and one to the CDN, under a cap of
//! [`AssetConfig::max_concurrent_downloads`] at a time: a renderer's first look at a scene of
//! hundreds of files waits on round trips, not bandwidth. Here a batch request (with the cookie when
//! there is one, so private assets cost no extra trip) locates up to [`BATCH`] files at once.
//!
//! With an Open Cloud API key, which has no batch route and is tried before the account, the batch goes
//! without a credential; each file it refuses is asked of the key's route alone (at the pace of the
//! key's rate limit), and what that refuses too goes in a batch with the account's credential, when
//! there is one.
//!
//! [`AssetConfig::max_concurrent_downloads`]: crate::AssetConfig::max_concurrent_downloads

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use parking_lot::{Condvar, Mutex};
use serde::{Deserialize, Serialize};

use crate::cache::Meta;
use crate::http::Credential;
use crate::uri::{ContentId, ThumbnailKind};
use crate::{ApiError, AssetError, Assets, Fetched, Located, PENDING_WAITS_MS, RefusalReason, Source, ThumbnailReply, gunzip_if_needed, http, sniff_kind, thumbnail_endpoint};

/// Items per batch request (assetdelivery answers up to 256 in one; 257 is refused).
pub const BATCH: usize = 256;

/// Thumbnails per `thumbnails.roblox.com` batch query.
const THUMB_BATCH: usize = 100;

/// Prior batch request cap (`R_OBJECT_WARM_LEGACY_BATCH=1`).
const LEGACY_BATCH: usize = 100;

/// Maximum concurrent batch locate requests in [`Assets::warm`] (matches [`crate::Fetcher`]).
const MAX_LOCATE: usize = 3;

/// `R_OBJECT_WARM_LEGACY_BATCH=1` restores 100-item batches, per-worker small-chunk splitting,
/// uncapped concurrent locates, and per-request CSRF challenges.
pub(crate) fn legacy_batch() -> bool {
	std::env::var("R_OBJECT_WARM_LEGACY_BATCH").as_deref() == Ok("1")
}

/// Effective items per batch request (`BATCH`, or `100` under `R_OBJECT_WARM_LEGACY_BATCH=1`).
pub(crate) fn batch_limit() -> usize {
	if legacy_batch() { LEGACY_BATCH } else { BATCH }
}

/// `R_OBJECT_CDN_DEDUP=0` disables pre-download deduplication of identical CDN content hashes.
fn cdn_dedup_enabled() -> bool {
	std::env::var("R_OBJECT_CDN_DEDUP").as_deref() != Ok("0")
}

/// `R_OBJECT_WARM_THUMBS=0` disables batched `rbxthumb://` resolution during `Assets::warm` and `Fetcher`.
fn warm_thumbs_enabled() -> bool {
	std::env::var("R_OBJECT_WARM_THUMBS").as_deref() != Ok("0")
}

/// `R_OBJECT_WARM_MEMORY=0` disables inserting newly warmed bytes into the in-memory LRU cache
/// (leaving the following `Assets::fetch` to reopen and read the `.bin` file back from disk).
fn warm_memory_enabled() -> bool {
	std::env::var("R_OBJECT_WARM_MEMORY").as_deref() != Ok("0")
}

/// A downloaded CDN blob cached under `key` whose content-addressed hash can be hard-linked by
/// other asset keys pointing to the exact same CDN hash.
#[derive(Clone)]
pub(crate) struct CdnEntry {
	pub(crate) key: String,
	pub(crate) host: String,
	pub(crate) kind: String,
	pub(crate) size: usize,
}

pub(crate) struct CdnSlot {
	pub(crate) result: Mutex<Option<Option<CdnEntry>>>,
	pub(crate) ready: Condvar,
}

/// Extracts the 32-hex content MD5 from a content-addressed Roblox CDN URL
/// (`https://fts.rbxcdn.com/sc<N>/<32-hex>?...`, or `http://127.0.0.1:.../sc<N>/<32-hex>` in tests).
pub(crate) fn cdn_content_id(url: &str, allow_http: bool) -> Option<String> {
	let origin = http::origin_of(url)?;
	let host = origin.split_once("://")?.1;
	let host_only = host.split(':').next().unwrap_or(host);
	let trusted_cdn = (host_only == "fts.rbxcdn.com" || (host_only.ends_with(".rbxcdn.com") && host_only != "tr.rbxcdn.com")) || (allow_http && host_only == "127.0.0.1");
	if !trusted_cdn {
		return None;
	}
	let without_query = url.split(['?', '#']).next()?;
	let after_origin = without_query.split_once("://")?.1;
	let path = after_origin.split_once('/')?.1;
	let last = path.rsplit('/').find(|seg| !seg.is_empty())?;
	if last.len() == 32 && last.bytes().all(|b| b.is_ascii_hexdigit()) {
		Some(last.to_ascii_lowercase())
	} else {
		None
	}
}

/// Something [`Assets::warm`] downloads.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Download {
	/// A content URI, as [`Assets::fetch`] fetches it.
	Asset(String),
}

/// What [`Assets::warm`] did.
#[derive(Clone, Debug, Default)]
pub struct WarmReport {
	/// Files downloaded into the disk cache, and their bytes.
	pub downloaded: usize,
	pub bytes: u64,
	/// Files that were on disk already (or refused before).
	pub cached: usize,
	/// Files that could not be fetched now (a later fetch tries again and reports why).
	pub failed: usize,
	/// Batch requests sent.
	pub batches: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct Item {
	pub(crate) key: String,
	uri: String,
	id: u64,
	version: Option<u64>,
	kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
	Plain,
	/// An `rbxthumb://` thumbnail resolved in batches via `thumbnails.roblox.com`
	Thumbnail(ThumbnailKind, u32, u32, bool),
}

struct Queue {
	next_chunk: usize,
	locating: usize,
	located: VecDeque<(usize, Place)>,
}

enum Job {
	Locate(usize),
	Download((usize, Place)),
}

/// Where a batch request placed an item.
pub(crate) enum Place {
	Url(String),
	/// Refused (an HTTP status or assetdelivery error code), and why.
	Refused(u16, Option<RefusalReason>),
	/// A thumbnail still being made: asked again while the wait for it lasts.
	Generating,
	/// Not answered for a rate limit: to be asked again once it has passed.
	Limited,
	/// Not known: the request failed, the reply was odd.
	Unknown,
}

/// What became of an item: downloaded, still being made, held back by a rate limit, failed.
#[derive(Clone, Copy)]
pub(crate) enum Outcome {
	Downloaded,
	Generating,
	Limited,
	Failed,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BatchRequest {
	request_id: String,
	asset_id: u64,
	#[serde(skip_serializing_if = "Option::is_none")]
	version: Option<u64>,
}

#[derive(Deserialize)]
struct BatchReply {
	#[serde(rename = "requestId", alias = "RequestId")]
	request_id: Option<String>,
	#[serde(alias = "Location")]
	location: Option<String>,
	#[serde(alias = "Errors")]
	errors: Option<Vec<ApiError>>,
}

fn now() -> u64 {
	std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Assets {
	/// Whether nothing is fetched: [`Assets::warm`] then does nothing, so a caller can skip what it would hand it.
	pub fn offline(&self) -> bool {
		self.offline
	}

	/// Downloads into the disk cache whatever of `downloads` is not there yet, many files at a time:
	/// their locations from assetdelivery's batch endpoint, the files from the CDN side by side (up
	/// to [`crate::AssetConfig::max_concurrent_downloads`]). Thumbnails still being made are asked for again, all of them
	/// together. Nothing here fails: what could not be fetched is left to a later fetch, which tries again and reports
	/// it. Offline, it does nothing.
	pub fn warm(&self, downloads: &[Download]) -> WarmReport {
		let mut report = WarmReport::default();
		if self.offline {
			return report;
		}
		let mut round = Vec::new();
		self.queue_downloads(downloads, &mut HashSet::new(), &mut round, &mut report);
		let mut waits = PENDING_WAITS_MS.iter();
		while !round.is_empty() {
			round.sort_by_key(|item| matches!(item.kind, Kind::Thumbnail(..)));
			let outcomes = self.fetch_items(&round, &mut report);
			round = round.into_iter().zip(outcomes).filter(|(_, outcome)| matches!(outcome, Outcome::Generating)).map(|(item, _)| item).collect();
			if !round.is_empty() {
				match waits.next() {
					Some(&ms) => std::thread::sleep(std::time::Duration::from_millis(ms)),
					None => break,
				}
			}
		}
		report
	}

	/// Queues the files `downloads` are made of that are not on disk.
	pub(crate) fn queue_downloads(&self, downloads: &[Download], seen: &mut HashSet<String>, round: &mut Vec<Item>, report: &mut WarmReport) {
		for Download::Asset(uri) in downloads {
			let (id, version, kind, canonical) = match ContentId::parse(uri) {
				Ok(ContentId::Asset { id, version }) => (id, version, Kind::Plain, ContentId::Asset { id, version }.canonical()),
				Ok(ContentId::Thumbnail(thumb)) if thumb.kind != ThumbnailKind::GameThumbnail && warm_thumbs_enabled() => {
					(thumb.id, None, Kind::Thumbnail(thumb.kind, thumb.width, thumb.height, thumb.circular), ContentId::Thumbnail(thumb.clone()).canonical())
				}
				_ => continue,
			};
			self.consider(Item { key: canonical, uri: uri.clone(), id, version, kind }, seen, round, report);
		}
	}

	/// Queues `item` unless it was met already, is on disk or was refused before.
	fn consider(&self, item: Item, seen: &mut HashSet<String>, round: &mut Vec<Item>, report: &mut WarmReport) {
		if !seen.insert(item.key.clone()) {
			return;
		}
		let refused = !self.inner.config.refresh && self.refusal_of(&item.key, now()).is_some();
		if self.on_disk(&item.key) || refused {
			report.cached += 1;
			return;
		}
		round.push(item);
	}

	/// Whether a fetch would read `key` from disk (in refresh mode: only once re-downloaded).
	fn on_disk(&self, key: &str) -> bool {
		let use_disk = !self.inner.config.refresh || self.inner.refreshed.lock().contains(key);
		use_disk && self.inner.disk.contains(key)
	}

	/// Locates and downloads `items` on as many threads as downloads may run at once: each thread
	/// downloads a located file while there is one waiting, else locates the next chunk with one batch
	/// request (a chunk's locations are used within seconds), so a chunk's files download side by side.
	fn fetch_items(&self, items: &[Item], report: &mut WarmReport) -> Vec<Outcome> {
		let workers = self.inner.config.max_concurrent_downloads.clamp(1, 64);
		let legacy = legacy_batch();
		let chunk = if legacy { items.len().div_ceil(workers).clamp(8, LEGACY_BATCH) } else { BATCH };
		let max_locating = if legacy { usize::MAX } else { MAX_LOCATE };
		let chunks: Vec<&[Item]> = items.chunks(chunk).collect();
		let outcomes: Vec<Mutex<Option<Outcome>>> = items.iter().map(|_| Mutex::new(None)).collect();
		let queue = Mutex::new(Queue { next_chunk: 0, locating: 0, located: VecDeque::new() });
		let wake = Condvar::new();
		let totals = Mutex::new(WarmReport::default());
		std::thread::scope(|scope| {
			for _ in 0..workers.min(items.len()) {
				scope.spawn(|| {
					loop {
						let job = {
							let mut queue = queue.lock();
							loop {
								if let Some(located) = queue.located.pop_front() {
									break Some(Job::Download(located));
								}
								if queue.next_chunk < chunks.len() && queue.locating < max_locating {
									queue.next_chunk += 1;
									queue.locating += 1;
									break Some(Job::Locate(queue.next_chunk - 1));
								}
								if queue.locating == 0 {
									break None;
								}
								wake.wait(&mut queue);
							}
						};
						match job {
							Some(Job::Locate(index)) => {
								let places = self.locate(chunks[index]);
								totals.lock().batches += 1;
								let mut queue = queue.lock();
								queue.locating -= 1;
								queue.located.extend(places.into_iter().enumerate().map(|(offset, place)| (index * chunk + offset, place)));
								wake.notify_all();
							}
							Some(Job::Download((index, place))) => {
								let outcome = self.download_item(&items[index], place, &totals);
								if matches!(outcome, Outcome::Limited) {
									totals.lock().failed += 1;
								}
								*outcomes[index].lock() = Some(outcome);
							}
							None => break,
						}
					}
				});
			}
		});
		let totals = totals.into_inner();
		report.downloaded += totals.downloaded;
		report.cached += totals.cached;
		report.bytes += totals.bytes;
		report.failed += totals.failed;
		report.batches += totals.batches;
		outcomes.into_iter().map(|outcome| outcome.into_inner().unwrap_or(Outcome::Failed)).collect()
	}

	/// `items`' locations, in their order: assetdelivery batches for assets and
	/// grouped `thumbnails.roblox.com` batch GETs (up to 100 IDs per request) for `rbxthumb://` items.
	pub(crate) fn locate(&self, items: &[Item]) -> Vec<Place> {
		if !items.iter().any(|item| matches!(item.kind, Kind::Thumbnail(..))) {
			return self.locate_assets(items);
		}
		let mut places: Vec<Place> = (0..items.len()).map(|_| Place::Unknown).collect();
		let mut asset_indices: Vec<usize> = Vec::new();
		let mut thumb_groups: HashMap<(ThumbnailKind, u32, u32, bool), Vec<usize>> = HashMap::new();
		for (index, item) in items.iter().enumerate() {
			match item.kind {
				Kind::Thumbnail(kind, width, height, circular) => {
					thumb_groups.entry((kind, width, height, circular)).or_default().push(index);
				}
				_ => asset_indices.push(index),
			}
		}
		if !asset_indices.is_empty() {
			let subset: Vec<Item> = asset_indices.iter().map(|&index| items[index].clone()).collect();
			for (index, place) in asset_indices.into_iter().zip(self.locate_assets(&subset)) {
				places[index] = place;
			}
		}
		for ((kind, width, height, circular), indices) in thumb_groups {
			self.locate_thumbnails(items, &indices, kind, width, height, circular, &mut places);
		}
		places
	}

	/// `items`' assetdelivery locations, in their order: one batch request with the account's credential (the cookie
	/// or the account broker) when there is one; with an API key, a batch without, the key's route for
	/// each item it refused, then a batch with the account's credential for what is still refused.
	fn locate_assets(&self, items: &[Item]) -> Vec<Place> {
		let Some(key) = self.api_key() else {
			return self.locate_batch(items, self.credential());
		};
		// (one refused alike for every account, as moderation's, is not asked again by another route)
		let refused = |place: &Place| matches!(place, Place::Refused(401 | 403 | 409, reason) if !RefusalReason::final_at_once(reason));
		let mut places = self.locate_batch(items, None);
		let mut again = Vec::new();
		for (index, place) in places.iter_mut().enumerate() {
			if refused(place) {
				*place = self.locate_with_key(&items[index], key);
				// refused by the key too, or not answered: the account may have it
				if refused(place) || matches!(place, Place::Unknown) {
					again.push(index);
				}
			}
		}
		if let Some(account) = self.credential()
			&& !again.is_empty()
		{
			let subset: Vec<Item> = again.iter().map(|&index| items[index].clone()).collect();
			for (index, place) in again.into_iter().zip(self.locate_batch(&subset, Some(account))) {
				places[index] = place;
			}
		}
		places
	}

	/// Resolves a homogeneous group of `rbxthumb://` items in batches of up to [`THUMB_BATCH`] IDs
	/// per `thumbnails.roblox.com` GET request.
	#[allow(clippy::too_many_arguments)]
	fn locate_thumbnails(&self, items: &[Item], indices: &[usize], kind: ThumbnailKind, width: u32, height: u32, circular: bool, places: &mut [Place]) {
		let (path, param) = thumbnail_endpoint(kind);
		let size = format!("{width}x{height}");
		let circular = if circular { "true" } else { "false" };
		let base = &self.inner.client.endpoints().thumbnails;
		for chunk in indices.chunks(THUMB_BATCH) {
			let mut ids = String::new();
			let mut seen_ids = HashSet::with_capacity(chunk.len());
			for &index in chunk {
				let id = items[index].id;
				if seen_ids.insert(id) {
					if !ids.is_empty() {
						ids.push(',');
					}
					ids.push_str(&id.to_string());
				}
			}
			let url = format!("{base}/{path}?{param}={ids}&size={size}&format=Png&isCircular={circular}");
			let Ok(reply) = self.inner.client.get_retrying(&url, None, "application/json", http::MAX_ATTEMPTS, self.when_limited) else {
				continue;
			};
			if reply.limited() {
				for &index in chunk {
					places[index] = Place::Limited;
				}
				continue;
			}
			if reply.status != 200 || reply.broker_error.is_some() {
				continue;
			}
			let Ok(parsed) = serde_json::from_slice::<ThumbnailReply>(&reply.body) else {
				continue;
			};
			if parsed.errors.as_ref().is_some_and(|e| !e.is_empty()) {
				continue;
			}
			for data in parsed.data {
				let entry = data.thumbnails.and_then(|t| t.into_iter().next()).unwrap_or(data.entry);
				let Some(target_id) = entry.target_id else {
					continue;
				};
				for &index in chunk {
					if items[index].id != target_id {
						continue;
					}
					places[index] = match (entry.state.as_deref(), entry.image_url.as_deref()) {
						(Some("Completed") | Some("Blocked"), Some(image)) if !image.is_empty() => Place::Url(image.to_string()),
						(Some("Pending"), _) => Place::Generating,
						_ => Place::Unknown,
					};
				}
			}
		}
	}

	/// One item's location from the API key's route (no batch route takes the key).
	fn locate_with_key(&self, item: &Item, key: &Credential) -> Place {
		match self.asset_location(&self.key_url(item.id, item.version), Some(key), &item.uri) {
			Ok(Located::Url(location)) => Place::Url(location),
			Ok(Located::Unauthorized(status, reason)) => Place::Refused(status, reason),
			Err(AssetError::Http { status: 429, .. }) => Place::Limited,
			Err(_) => Place::Unknown,
		}
	}

	/// One batch request for `items`' locations with `credential` (the account's) or none, in their order.
	fn locate_batch(&self, items: &[Item], credential: Option<&Credential>) -> Vec<Place> {
		let requests: Vec<BatchRequest> = items.iter().enumerate().map(|(index, item)| BatchRequest { request_id: index.to_string(), asset_id: item.id, version: item.version }).collect();
		let unknown = || items.iter().map(|_| Place::Unknown).collect();
		let Ok(body) = serde_json::to_vec(&requests) else {
			return unknown();
		};
		let url = format!("{}/v1/assets/batch", self.inner.client.endpoints().assetdelivery);
		let sent = self.inner.client.endpoints().limit.now();
		let Ok(reply) = self.inner.client.post_json_retrying(&url, &body, credential, http::MAX_ATTEMPTS, self.when_limited) else {
			return unknown();
		};
		if reply.limited() {
			return items.iter().map(|_| Place::Limited).collect();
		}
		// an account broker's own refusal is left to a fetch, like any failure: it says why
		if reply.status != 200 || reply.broker_error.is_some() {
			return unknown();
		}
		let Ok(replies) = serde_json::from_slice::<Vec<BatchReply>>(&reply.body) else {
			return unknown();
		};
		let mut places: Vec<Place> = unknown();
		for (position, reply) in replies.into_iter().enumerate() {
			// by request id, else by position
			let index = reply.request_id.as_deref().and_then(|id| id.parse::<usize>().ok()).unwrap_or(position);
			if index >= items.len() {
				continue;
			}
			places[index] = match reply.location.filter(|location| !location.is_empty()) {
				Some(location) => Place::Url(location),
				None => {
					let error = reply.errors.as_ref().and_then(|errors| errors.first());
					match error.and_then(|error| error.code).filter(|code| (100..600).contains(code)).map(|code| code as u16) {
						Some(429) => {
							self.inner.client.note_limit(sent);
							Place::Limited
						}
						Some(code) => Place::Refused(code, RefusalReason::of(error, code)),
						None => Place::Unknown,
					}
				}
			};
		}
		places
	}

	/// Downloads one located item into the disk cache (a refusal is remembered as a fetch would).
	pub(crate) fn download_item(&self, item: &Item, place: Place, totals: &Mutex<WarmReport>) -> Outcome {
		let failed = || {
			totals.lock().failed += 1;
			Outcome::Failed
		};
		let location = match place {
			Place::Url(location) => location,
			Place::Generating => return Outcome::Generating,
			Place::Limited => return Outcome::Limited,
			Place::Refused(status, reason) => {
				// remembered only when final: an authorisation refusal once a credential was tried, one refused alike for every account at once
				if !matches!(status, 401 | 403 | 409) || RefusalReason::final_at_once(&reason) || self.tried_credentials() {
					self.remember_refusal(&item.key, status, reason, now());
				}
				return failed();
			}
			Place::Unknown => return failed(),
		};

		// Deduplicate identical CDN content hashes (`/sc<N>/<32-hex>`) across distinct asset keys
		// before hitting the CDN: followers wait for the leader and hard-link its `.bin`.
		let mut leader_slot: Option<(String, Arc<CdnSlot>)> = None;
		if cdn_dedup_enabled()
			&& let Some(md5) = cdn_content_id(&location, self.inner.client.endpoints().allow_http)
		{
			let (slot, leader) = {
				let mut map = self.inner.cdn_dedup.lock();
				match map.get(&md5) {
					Some(existing) => (existing.clone(), false),
					None => {
						let slot = Arc::new(CdnSlot { result: Mutex::new(None), ready: Condvar::new() });
						map.insert(md5.clone(), slot.clone());
						(slot, true)
					}
				}
			};
			if !leader {
				let mut guard = slot.result.lock();
				while guard.is_none() {
					slot.ready.wait(&mut guard);
				}
				let cached = guard.as_ref().and_then(|opt| opt.clone());
				drop(guard);
				if let Some(entry) = cached {
					let meta = Meta { uri: item.key.clone(), fetched_at: now(), source_host: entry.host.clone(), size: entry.size, kind: entry.kind.clone() };
					if self.inner.disk.link_from(&entry.key, &item.key, &meta).is_ok() {
						if self.inner.config.refresh {
							self.inner.refreshed.lock().insert(item.key.clone());
						}
						totals.lock().cached += 1;
						return Outcome::Downloaded;
					}
				}
			} else {
				leader_slot = Some((md5, slot));
			}
		}

		struct CdnGuard<'a> {
			assets: &'a Assets,
			slot: Option<(String, Arc<CdnSlot>)>,
		}
		impl Drop for CdnGuard<'_> {
			fn drop(&mut self) {
				if let Some((md5, slot)) = self.slot.take() {
					self.assets.inner.cdn_dedup.lock().remove(&md5);
					*slot.result.lock() = Some(None);
					slot.ready.notify_all();
				}
			}
		}
		let mut cdn_guard = CdnGuard { assets: self, slot: leader_slot };

		let accept = if matches!(item.kind, Kind::Thumbnail(..)) { "image/png,image/*" } else { "*/*" };
		let Ok(reply) = self.get(&location, None, accept, &item.uri) else {
			return failed();
		};
		if reply.limited() {
			return Outcome::Limited;
		}
		if reply.status != 200 {
			return failed();
		}
		let Ok(bytes) = gunzip_if_needed(reply.body, &item.uri) else {
			return failed();
		};
		let kind = sniff_kind(&bytes);
		let meta = Meta { uri: item.key.clone(), fetched_at: now(), source_host: reply.host.clone(), size: bytes.len(), kind: kind.to_string() };
		if self.inner.disk.write(&item.key, &bytes, &meta).is_err() {
			return failed();
		}
		let byte_len = bytes.len();
		if let Some((_, slot)) = cdn_guard.slot.take() {
			*slot.result.lock() = Some(Some(CdnEntry { key: item.key.clone(), host: reply.host, kind: kind.to_string(), size: byte_len }));
			slot.ready.notify_all();
		}
		if self.inner.config.refresh {
			self.inner.refreshed.lock().insert(item.key.clone());
		}
		if warm_memory_enabled() {
			let fetched = Arc::new(Fetched { uri: item.uri.clone(), bytes, source: Source::DiskCache });
			self.inner.memory.lock().insert(&item.key, fetched, None);
		}
		let mut totals = totals.lock();
		totals.downloaded += 1;
		totals.bytes += byte_len as u64;
		drop(totals);
		Outcome::Downloaded
	}
}
