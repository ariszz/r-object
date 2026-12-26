//! A clip's sound: the sound log a recording keeps beside its playback (`events.json`'s `sounds`, written by
//! `r-engine record`; its format in r-engine's docs/cli.md, "The sound log") mixed flat into the clip ([`crate::video`]).
//!
//! The log says, for each playback of a Sound (a voice), every change of what it plays: a row with its asset,
//! gains, speed, where in the asset it plays from, whether it loops and its played and looped parts. Rows are
//! applied in the file's order from the recording's start, so a clip that starts in the middle of a voice
//! (a loop, a seek, a speed change) plays it from where the recording's playhead was. Each voice is heard at
//! its own gain (`volume × groupVolume`), resampled at its speed and the clip's (a quarter-speed clip plays
//! its sounds four times slower and lower). A voice heard from a part or an attachment (a row's `emitter`) is
//! placed: its gain at each ear follows from where it and the log's `listener` are ([`Gains`], [`Envelope`]), and,
//! where its rows carry SoundService's `dopplerScale` and `distanceFactor`, so does its pitch while they move
//! ([`drifts`]). The rules for that are [`crate::mixer_rules`]; this file applies them.
//!
//! The assets come through [`r_object_assets::Assets`] (the cache, `--offline`), are decoded by the ffmpeg the
//! clip already uses, and the mix, 48 kHz stereo made a block at a time, is encoded while the frames are
//! drawn: AAC for an MP4, Opus for a WebM. Once the video is written its stream is copied, with the sound
//! track, into a new file put in its place ([`remux`]): the video's bytes are the same as without sound.
//! What cannot be heard (an asset missing or not decoded, no ffmpeg, a montage of `times`) leaves the video
//! as it is and says why in `summary.json`'s `audio`.
//!
//! **Where a decoded asset's frames sit.** An Ogg Vorbis stream ends at its last page's granule position, as the Vorbis
//! I specification has it (appendix A.2). ffmpeg 7.1's decode starts on the right frame, but where the stream is one
//! audio page (a short sound) it can end up to 128 frames short (the decoder's priming counted twice against the end
//! granule) or run up to 1,018 frames long (no end trim). Decoded with ffmpeg's trims off (`-flags2 skip_manual`) a
//! stream is the first packet's priming frame, then the stream's frames from 0; so the first decoded frame is dropped
//! (`aselect`) and the rest cut at the last granule.
//!
//! An MP3 (an older upload Roblox delivers as uploaded: one of a game's 1,229 sounds, 2026-11-30) plays in
//! a client with no gapless trims: every frame from the first, the encoder's delay and padding and the
//! decoder's lag kept, and a first frame holding an Info or VBRI tag played as a frame of silence (one
//! holding a Xing tag is not played; r-engine's sound_length.rs has the measurements). ffmpeg's own decode
//! trims the delay and padding a LAME tag gives (the emote's song 2,970 frames short, its sound 51 ms
//! early); with its trims off it decodes what the client plays, less that Info or VBRI frame, which it
//! reads as its tag. So an MP3 is decoded with `-flags2 skip_manual`, given that frame's silence first and
//! cut or padded to the client's frame count: 31 MP3s then matched the client's count frame for frame.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use foldhash::{HashMap, HashMapExt, HashSet, HashSetExt};
use parking_lot::Mutex;
use serde::de::{self, DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Serialize};

use crate::mixer_rules::{self, Channels, Frame, GAIN_RAMP, RollOffMode, Vec3};
use crate::video::VideoFormat;

/// The mix's rate: 48,000 frames a second, two channels.
pub const RATE: u32 = 48_000;
/// Frames mixed at once and handed to the encoders (0.1 s, 38 KB).
const BLOCK: usize = 4_800;
/// Assets decoded at once.
const DECODES: usize = 4;
/// Assets whose full decoded PCM fits in this bound (4 MB: ~11.8 s stereo or ~23.7 s mono at 44.1 kHz)
/// are decoded whole so any subsequent clip over another timestamp range hits [`SourceCache`].
#[doc(hidden)]
pub const WHOLE_DECODE_BYTES: u64 = 4 << 20;
/// Maximum decoded PCM kept in [`SourceCache`] across clips (128 MB), relieved under memory pressure.
pub(crate) const CACHE_BUDGET: u64 = 128 << 20;
/// Conservative per-asset decoded size estimate for an unbounded looped asset in memory admission
/// (a 3-minute stereo 44.1 kHz song is ~63 MB).
const UNBOUNDED_SOURCE_ESTIMATE: u64 = 64 << 20;

/// What became of a clip's sound (`summary.json`'s `audio`), for a clip whose playback file has a sound
/// log beside it with rows in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AudioReport {
	/// `mixed`: the clip has a sound track with every voice it should hear; `partial`: some were left out
	/// (`skipped`); `silent`: no sound track (none could be made, or no voice is heard in the clip).
	pub status: AudioStatus,
	/// The playbacks (the log's voices) heard in some part of the clip.
	pub voices: usize,
	/// Those of them left out of the mix.
	pub skipped: usize,
	/// Why: assets missing or not decoded, the decoder's or the muxer's error, what the clip's timeline or
	/// the log's version leaves out.
	pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioStatus {
	Mixed,
	Partial,
	#[default]
	Silent,
}

/// An interned sound identifier or path (`Option<Arc<str>>`, `None` for empty so default/v2 skipped
/// rows never touch an atomic refcount across threads), avoiding per-row heap allocations and clones.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[doc(hidden)]
pub struct SoundId(Option<Arc<str>>);

impl SoundId {
	#[inline(always)]
	fn empty() -> SoundId {
		SoundId(None)
	}

	#[inline(always)]
	pub(crate) fn as_str(&self) -> &str {
		self.0.as_deref().unwrap_or("")
	}
}

impl Deref for SoundId {
	type Target = str;

	fn deref(&self) -> &str {
		self.as_str()
	}
}

impl From<&str> for SoundId {
	fn from(value: &str) -> Self {
		if value.is_empty() { Self::empty() } else { SoundId(Some(Arc::from(value))) }
	}
}

impl PartialEq<&str> for SoundId {
	fn eq(&self, other: &&str) -> bool {
		self.as_str() == *other
	}
}

impl<'de> Deserialize<'de> for SoundId {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
		struct SoundIdVisitor;
		impl Visitor<'_> for SoundIdVisitor {
			type Value = SoundId;

			fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
				formatter.write_str("a string")
			}

			fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<SoundId, E> {
				Ok(SoundId::from(value))
			}
		}
		deserializer.deserialize_str(SoundIdVisitor)
	}
}

struct StringInterner {
	set: HashSet<Arc<str>>,
	last: Option<Arc<str>>,
}

impl StringInterner {
	fn new() -> Self {
		Self { set: HashSet::new(), last: None }
	}

	fn intern(&mut self, value: &str) -> SoundId {
		if value.is_empty() {
			return SoundId::empty();
		}
		if let Some(last) = &self.last
			&& &**last == value
		{
			return SoundId(Some(Arc::clone(last)));
		}
		if let Some(existing) = self.set.get(value) {
			self.last = Some(Arc::clone(existing));
			return SoundId(Some(Arc::clone(existing)));
		}
		let arc: Arc<str> = Arc::from(value);
		self.set.insert(Arc::clone(&arc));
		self.last = Some(Arc::clone(&arc));
		SoundId(Some(arc))
	}
}

struct InternedStrSeed<'a>(&'a mut StringInterner);

impl<'de> DeserializeSeed<'de> for InternedStrSeed<'_> {
	type Value = SoundId;

	fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> std::result::Result<Self::Value, D::Error> {
		struct InternedVisitor<'a>(&'a mut StringInterner);
		impl Visitor<'_> for InternedVisitor<'_> {
			type Value = SoundId;

			fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
				formatter.write_str("a string")
			}

			fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<SoundId, E> {
				Ok(self.0.intern(value))
			}
		}
		deserializer.deserialize_str(InternedVisitor(self.0))
	}
}

/// A row's `event`: the six known kinds without heap allocation, any unknown string preserved for warning.
#[derive(Clone, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub enum EventKind {
	Play,
	Resume,
	Pause,
	Stop,
	End,
	Set,
	Other(Box<str>),
}

impl EventKind {
	fn as_str(&self) -> &str {
		match self {
			EventKind::Play => "play",
			EventKind::Resume => "resume",
			EventKind::Pause => "pause",
			EventKind::Stop => "stop",
			EventKind::End => "end",
			EventKind::Set => "set",
			EventKind::Other(other) => other,
		}
	}
}

impl PartialEq<&str> for EventKind {
	fn eq(&self, other: &&str) -> bool {
		self.as_str() == *other
	}
}

impl<'de> Deserialize<'de> for EventKind {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
		struct EventVisitor;
		impl Visitor<'_> for EventVisitor {
			type Value = EventKind;

			fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
				formatter.write_str("a sound log event name")
			}

			fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<EventKind, E> {
				Ok(match value {
					"play" => EventKind::Play,
					"resume" => EventKind::Resume,
					"pause" => EventKind::Pause,
					"stop" => EventKind::Stop,
					"end" => EventKind::End,
					"set" => EventKind::Set,
					other => EventKind::Other(other.into()),
				})
			}
		}
		deserializer.deserialize_str(EventVisitor)
	}
}

/// A row's `rollOffMode` parsed without allocation: known [`RollOffMode`] or unknown (warns and falls back to Inverse).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RollOffRaw {
	Known(RollOffMode),
	Unknown,
}

impl<'de> Deserialize<'de> for RollOffRaw {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
		struct RollOffVisitor;
		impl Visitor<'_> for RollOffVisitor {
			type Value = RollOffRaw;

			fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
				formatter.write_str("a rollOffMode string")
			}

			fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<RollOffRaw, E> {
				Ok(roll_off_mode(value).map_or(RollOffRaw::Unknown, RollOffRaw::Known))
			}
		}
		deserializer.deserialize_str(RollOffVisitor)
	}
}

/// `events.json` as read for its sounds (the rest, its `output`, skipped as it is read).
#[doc(hidden)]
pub struct LogFile {
	#[doc(hidden)]
	pub sound_version: Option<serde_json::Value>,
	#[doc(hidden)]
	pub sounds: Vec<Row>,
	/// Where the recorded world heard from, from its first spatial voice on: `{time, cframe}` (12 numbers, or null
	/// while there is no listener)
	#[doc(hidden)]
	pub listener: Vec<ListenerRow>,
}

impl<'de> Deserialize<'de> for LogFile {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
		enum Field {
			SoundVersion,
			Sounds,
			Listener,
			Ignore,
		}
		impl<'de> Deserialize<'de> for Field {
			fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
				struct FieldVisitor;
				impl Visitor<'_> for FieldVisitor {
					type Value = Field;

					fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
						formatter.write_str("a log file field")
					}

					fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Field, E> {
						Ok(match value {
							"soundVersion" => Field::SoundVersion,
							"sounds" => Field::Sounds,
							"listener" => Field::Listener,
							_ => Field::Ignore,
						})
					}
				}
				deserializer.deserialize_identifier(FieldVisitor)
			}
		}

		struct LogFileVisitor;
		impl<'de> Visitor<'de> for LogFileVisitor {
			type Value = LogFile;

			fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
				formatter.write_str("an events.json object")
			}

			fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<LogFile, M::Error> {
				let mut sound_version: Option<serde_json::Value> = None;
				let mut sounds: Vec<Row> = Vec::new();
				let mut listener: Vec<ListenerRow> = Vec::new();
				let mut interner = StringInterner::new();
				while let Some(field) = map.next_key::<Field>()? {
					match field {
						Field::SoundVersion => sound_version = map.next_value()?,
						Field::Sounds => {
							let skip_sound = sound_version.as_ref().and_then(|v| v.as_u64()) == Some(2);
							sounds = map.next_value_seed(RowsSeed { interner: &mut interner, skip_sound })?;
						}
						Field::Listener => listener = map.next_value()?,
						Field::Ignore => {
							let _ = map.next_value::<IgnoredAny>()?;
						}
					}
				}
				Ok(LogFile { sound_version, sounds, listener })
			}
		}
		deserializer.deserialize_map(LogFileVisitor)
	}
}

struct RowsSeed<'a> {
	interner: &'a mut StringInterner,
	skip_sound: bool,
}

impl<'de> DeserializeSeed<'de> for RowsSeed<'_> {
	type Value = Vec<Row>;

	fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> std::result::Result<Self::Value, D::Error> {
		struct RowsVisitor<'a> {
			interner: &'a mut StringInterner,
			skip_sound: bool,
		}
		impl<'de> Visitor<'de> for RowsVisitor<'_> {
			type Value = Vec<Row>;

			fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
				formatter.write_str("an array of sound log rows")
			}

			fn visit_seq<S: SeqAccess<'de>>(self, mut seq: S) -> std::result::Result<Vec<Row>, S::Error> {
				let mut out = Vec::with_capacity(seq.size_hint().unwrap_or(0));
				while let Some(row) = seq.next_element_seed(RowSeed { interner: Some(self.interner), skip_sound: self.skip_sound })? {
					out.push(row);
				}
				Ok(out)
			}
		}
		deserializer.deserialize_seq(RowsVisitor { interner: self.interner, skip_sound: self.skip_sound })
	}
}

#[derive(Clone, Debug, Deserialize)]
#[doc(hidden)]
pub struct ListenerRow {
	pub time: f64,
	/// None (`null`): nothing hears placed sounds from here on. The key itself has to be there.
	#[serde(deserialize_with = "Option::deserialize")]
	pub cframe: Option<[f64; 12]>,
}

/// A row's `emitter`: what the voice is heard from (`kind` and `path` say what; only its world `position` is heard).
#[derive(Clone, Copy, Debug)]
#[doc(hidden)]
pub struct EmitterRow {
	#[doc(hidden)]
	pub position: Option<[f64; 3]>,
}

impl<'de> Deserialize<'de> for EmitterRow {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
		enum Field {
			Position,
			Ignore,
		}
		impl<'de> Deserialize<'de> for Field {
			fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
				struct FieldVisitor;
				impl Visitor<'_> for FieldVisitor {
					type Value = Field;

					fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
						formatter.write_str("an emitter field")
					}

					fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Field, E> {
						Ok(if value == "position" { Field::Position } else { Field::Ignore })
					}
				}
				deserializer.deserialize_identifier(FieldVisitor)
			}
		}
		struct EmitterVisitor;
		impl<'de> Visitor<'de> for EmitterVisitor {
			type Value = EmitterRow;

			fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
				formatter.write_str("an emitter object")
			}

			fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<EmitterRow, M::Error> {
				let mut position = None;
				while let Some(field) = map.next_key::<Field>()? {
					match field {
						Field::Position => position = map.next_value()?,
						Field::Ignore => {
							let _ = map.next_value::<IgnoredAny>()?;
						}
					}
				}
				Ok(EmitterRow { position })
			}
		}
		deserializer.deserialize_map(EmitterVisitor)
	}
}

/// One row of the log: a change of what a voice plays, and everything it plays from then on.
#[derive(Clone, Debug)]
#[doc(hidden)]
pub struct Row {
	#[doc(hidden)]
	pub time: f64,
	/// The recording's frame whose sample took the row (two rows a frame apart give a moving emitter's speed)
	frame: Option<u64>,
	#[doc(hidden)]
	pub event: EventKind,
	#[doc(hidden)]
	pub voice: Option<u64>,
	is_local: bool,
	sound: SoundId,
	#[doc(hidden)]
	pub sound_id: SoundId,
	#[doc(hidden)]
	pub volume: f64,
	#[doc(hidden)]
	pub group_volume: f64,
	#[doc(hidden)]
	pub playback_speed: f64,
	time_position: f64,
	#[doc(hidden)]
	pub looped: bool,
	#[doc(hidden)]
	pub playback_region: Option<[f64; 2]>,
	#[doc(hidden)]
	pub loop_region: Option<[f64; 2]>,
	/// Where the voice is heard from (None or null: flat) and how it rolls off
	#[doc(hidden)]
	pub emitter: Option<EmitterRow>,
	roll_off_mode: Option<RollOffRaw>,
	roll_off_min_distance: Option<f64>,
	roll_off_max_distance: Option<f64>,
	roll_off_scale: Option<f64>,
	/// SoundService's DopplerScale and DistanceFactor (Doppler only where a row has one of them: 1 and 3.33 for the other)
	doppler_scale: Option<f64>,
	distance_factor: Option<f64>,
	/// An AudioPlayer's voice heard through emitters and listeners (r-engine's audio graph): each ear's share of the source
	#[doc(hidden)]
	pub ears: Option<[f64; 2]>,
	/// The effects on an AudioPlayer voice's paths that this mix does not play (classes)
	#[doc(hidden)]
	pub effects: Option<Vec<String>>,
}

struct RowSeed<'a> {
	interner: Option<&'a mut StringInterner>,
	skip_sound: bool,
}

impl<'de> DeserializeSeed<'de> for RowSeed<'_> {
	type Value = Row;

	fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> std::result::Result<Self::Value, D::Error> {
		enum Field {
			Time,
			Frame,
			Event,
			Voice,
			Local,
			Sound,
			SoundId,
			Volume,
			GroupVolume,
			PlaybackSpeed,
			TimePosition,
			Looped,
			PlaybackRegion,
			LoopRegion,
			Emitter,
			RollOffMode,
			RollOffMinDistance,
			RollOffMaxDistance,
			RollOffScale,
			DopplerScale,
			DistanceFactor,
			Ears,
			Effects,
			Ignore,
		}
		impl<'de> Deserialize<'de> for Field {
			fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
				struct FieldVisitor;
				impl Visitor<'_> for FieldVisitor {
					type Value = Field;

					fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
						formatter.write_str("a sound row field")
					}

					fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Field, E> {
						Ok(match value {
							"time" => Field::Time,
							"frame" => Field::Frame,
							"event" => Field::Event,
							"voice" => Field::Voice,
							"local" => Field::Local,
							"sound" => Field::Sound,
							"soundId" => Field::SoundId,
							"volume" => Field::Volume,
							"groupVolume" => Field::GroupVolume,
							"playbackSpeed" => Field::PlaybackSpeed,
							"timePosition" => Field::TimePosition,
							"looped" => Field::Looped,
							"playbackRegion" => Field::PlaybackRegion,
							"loopRegion" => Field::LoopRegion,
							"emitter" => Field::Emitter,
							"rollOffMode" => Field::RollOffMode,
							"rollOffMinDistance" => Field::RollOffMinDistance,
							"rollOffMaxDistance" => Field::RollOffMaxDistance,
							"rollOffScale" => Field::RollOffScale,
							"dopplerScale" => Field::DopplerScale,
							"distanceFactor" => Field::DistanceFactor,
							"ears" => Field::Ears,
							"effects" => Field::Effects,
							_ => Field::Ignore,
						})
					}
				}
				deserializer.deserialize_identifier(FieldVisitor)
			}
		}

		struct RowVisitor<'a> {
			interner: Option<&'a mut StringInterner>,
			skip_sound: bool,
		}
		impl<'de> Visitor<'de> for RowVisitor<'_> {
			type Value = Row;

			fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
				formatter.write_str("a sound log row object")
			}

			fn visit_map<M: MapAccess<'de>>(mut self, mut map: M) -> std::result::Result<Row, M::Error> {
				let mut time: Option<f64> = None;
				let mut frame: Option<u64> = None;
				let mut event: Option<EventKind> = None;
				let mut voice: Option<u64> = None;
				let mut is_local = false;
				let mut sound: Option<SoundId> = None;
				let mut sound_id: Option<SoundId> = None;
				let mut volume = 0.5;
				let mut group_volume = 1.0;
				let mut playback_speed = 1.0;
				let mut time_position = 0.0;
				let mut looped = false;
				let mut playback_region: Option<[f64; 2]> = None;
				let mut loop_region: Option<[f64; 2]> = None;
				let mut emitter: Option<EmitterRow> = None;
				let mut roll_off_mode: Option<RollOffRaw> = None;
				let mut roll_off_min_distance: Option<f64> = None;
				let mut roll_off_max_distance: Option<f64> = None;
				let mut roll_off_scale: Option<f64> = None;
				let mut doppler_scale: Option<f64> = None;
				let mut distance_factor: Option<f64> = None;
				let mut ears: Option<[f64; 2]> = None;
				let mut effects: Option<Vec<String>> = None;

				while let Some(field) = map.next_key::<Field>()? {
					match field {
						Field::Time => time = Some(map.next_value()?),
						Field::Frame => frame = map.next_value()?,
						Field::Event => event = Some(map.next_value()?),
						Field::Voice => voice = map.next_value()?,
						Field::Local => is_local = map.next_value()?,
						Field::Sound => {
							if self.skip_sound {
								let _ = map.next_value::<IgnoredAny>()?;
							} else if let Some(interner) = self.interner.as_deref_mut() {
								sound = Some(map.next_value_seed(InternedStrSeed(interner))?);
							} else {
								sound = Some(map.next_value()?);
							}
						}
						Field::SoundId => {
							if let Some(interner) = self.interner.as_deref_mut() {
								sound_id = Some(map.next_value_seed(InternedStrSeed(interner))?);
							} else {
								sound_id = Some(map.next_value()?);
							}
						}
						Field::Volume => volume = map.next_value()?,
						Field::GroupVolume => group_volume = map.next_value()?,
						Field::PlaybackSpeed => playback_speed = map.next_value()?,
						Field::TimePosition => time_position = map.next_value()?,
						Field::Looped => looped = map.next_value()?,
						Field::PlaybackRegion => playback_region = map.next_value()?,
						Field::LoopRegion => loop_region = map.next_value()?,
						Field::Emitter => emitter = map.next_value()?,
						Field::RollOffMode => roll_off_mode = map.next_value()?,
						Field::RollOffMinDistance => roll_off_min_distance = map.next_value()?,
						Field::RollOffMaxDistance => roll_off_max_distance = map.next_value()?,
						Field::RollOffScale => roll_off_scale = map.next_value()?,
						Field::DopplerScale => doppler_scale = map.next_value()?,
						Field::DistanceFactor => distance_factor = map.next_value()?,
						Field::Ears => ears = map.next_value()?,
						Field::Effects => effects = map.next_value()?,
						Field::Ignore => {
							let _ = map.next_value::<IgnoredAny>()?;
						}
					}
				}
				Ok(Row {
					time: time.ok_or_else(|| de::Error::missing_field("time"))?,
					frame,
					event: event.ok_or_else(|| de::Error::missing_field("event"))?,
					voice,
					is_local,
					sound: sound.unwrap_or_default(),
					sound_id: sound_id.unwrap_or_default(),
					volume,
					group_volume,
					playback_speed,
					time_position,
					looped,
					playback_region,
					loop_region,
					emitter,
					roll_off_mode,
					roll_off_min_distance,
					roll_off_max_distance,
					roll_off_scale,
					doppler_scale,
					distance_factor,
					ears,
					effects,
				})
			}
		}
		deserializer.deserialize_map(RowVisitor { interner: self.interner, skip_sound: self.skip_sound })
	}
}

impl<'de> Deserialize<'de> for Row {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
		RowSeed { interner: None, skip_sound: false }.deserialize(deserializer)
	}
}

/// The log's version: 1 (no `soundVersion`: plays and stops by path), 2 (voices).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[doc(hidden)]
pub enum Version {
	One,
	Two,
}

/// What a voice plays from a moment on.
#[derive(Clone, Debug, PartialEq)]
#[doc(hidden)]
pub struct Play {
	/// An AudioPlayer's voice heard through emitters and listeners (rows with `ears`): its gain is the player's volume and
	/// each ear's share comes from its rows ([`Log::ears`], [`Gains::shares`])
	pub ears: bool,
	pub sound_id: SoundId,
	/// The Sound's Volume times its group's
	pub gain: f64,
	/// PlaybackSpeed: seconds of the asset a second
	pub speed: f64,
	/// Where in the asset (seconds) it is at the span's start
	pub position: f64,
	pub looped: bool,
	/// The part of the asset played and the part looped, in seconds (None: all of it; the part played)
	pub playback_region: Option<(f64, f64)>,
	pub loop_region: Option<(f64, f64)>,
	/// Where it is heard from (None: flat, the same in both ears)
	pub spatial: Option<Spatial>,
}

/// Where a voice is heard from, in world studs, and how it rolls off (a row's `emitter` and `rollOff*`; Roblox's
/// defaults where a field is missing: Inverse, 10, 10,000 and 1).
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct Spatial {
	pub position: [f64; 3],
	pub mode: RollOffMode,
	pub min: f64,
	pub max: f64,
	/// SoundService.RolloffScale
	pub scale: f64,
	/// SoundService's DopplerScale and DistanceFactor; None (a log from before they were written): no Doppler
	pub doppler: Option<(f64, f64)>,
}

/// The Sound.RollOffMode of that name.
fn roll_off_mode(name: &str) -> Option<RollOffMode> {
	Some(match name {
		"Inverse" => RollOffMode::Inverse,
		"Linear" => RollOffMode::Linear,
		"LinearSquare" => RollOffMode::LinearSquare,
		"InverseTapered" => RollOffMode::InverseTapered,
		_ => return None,
	})
}

impl Spatial {
	/// What each ear hears of the voice from `listener`, its own gain left out.
	#[doc(hidden)]
	pub fn gains(&self, listener: &Listener) -> Gains {
		let Some(frame) = &listener.frame else { return Gains::default() };
		let offset = [0, 1, 2].map(|axis| self.position[axis] - frame.position[axis]);
		let distance = (offset[0] * offset[0] + offset[1] * offset[1] + offset[2] * offset[2]).sqrt();
		let gain = mixer_rules::attenuation(self.mode, self.min, self.max, self.scale, distance);
		let at = |channels| mixer_rules::placed_gains(gain, channels, self.position, frame);
		Gains::of(at(Channels::Mono), at(Channels::Stereo))
	}

	/// The factor on its pitch while it moves at `velocity` and the listener at `listening`; 1 without Doppler fields or a
	/// listener.
	#[doc(hidden)]
	pub fn pitch(&self, velocity: Vec3, listener: &Listener, listening: Vec3) -> f64 {
		match (self.doppler, &listener.frame) {
			(Some((scale, factor)), Some(frame)) => mixer_rules::pitch(scale, factor, self.position, velocity, frame.position, listening),
			_ => 1.0,
		}
	}
}

/// What each ear hears of a voice, for an asset of one channel and for one of two (which it is, the log doesn't say).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[doc(hidden)]
pub struct Gains {
	/// By ear, left then right
	pub mono: [f32; 2],
	/// By ear, then by the asset's channel
	pub stereo: [[f32; 2]; 2],
}

impl Gains {
	fn of(mono: [[f64; 2]; 2], stereo: [[f64; 2]; 2]) -> Gains {
		Gains { mono: mono.map(|ear| ear[0] as f32), stereo: stereo.map(|ear| ear.map(|gain| gain as f32)) }
	}

	/// Each ear's share of an AudioPlayer's voice (a row's `ears`): an asset of two channels is heard as their average.
	fn shares(ears: [f64; 2]) -> Gains {
		Gains::of(ears.map(|share| [share, 0.0]), ears.map(|share| [share / 2.0; 2]))
	}

	/// Each ear's gains by the asset's channel, left then right.
	#[inline(always)]
	fn by_ear<const MONO: bool>(&self) -> ([f32; 2], [f32; 2]) {
		if MONO { ([self.mono[0], 0.0], [self.mono[1], 0.0]) } else { (self.stereo[0], self.stereo[1]) }
	}
}

/// Where the recorded world heard from at a moment: the listener's frame, None while there is no listener (its placed
/// voices are then silent).
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct Listener {
	pub time: f64,
	pub frame: Option<Frame>,
}

impl Listener {
	#[doc(hidden)]
	pub fn of(row: &ListenerRow) -> Listener {
		// a CFrame's components: its position, then its rotation by rows, whose columns are right, up and back
		let frame = row.cframe.map(|c| Frame { position: [c[0], c[1], c[2]], right: [c[3], c[6], c[9]] });
		Listener { time: row.time, frame }
	}
}

/// A spatial voice's gains over the recording ([`envelopes`]): from each point's moment its gains move linearly to the
/// next point's.
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct Point {
	pub time: f64,
	pub gains: Gains,
}

#[doc(hidden)]
pub type Envelope = Vec<Point>;

/// Each ear's gains by channel in `envelope` at `time`, from the point at or before it (`index`).
#[inline]
#[doc(hidden)]
pub fn gains_at<const MONO: bool>(envelope: &[Point], index: usize, time: f64) -> ([f32; 2], [f32; 2]) {
	let point = envelope[index];
	let (left, right) = point.gains.by_ear::<MONO>();
	match envelope.get(index + 1) {
		Some(next) if next.time > point.time && time > point.time => {
			let f = (((time - point.time) / (next.time - point.time)) as f32).min(1.0);
			let (to_left, to_right) = next.gains.by_ear::<MONO>();
			let toward = |from: [f32; 2], to: [f32; 2]| [from[0] + (to[0] - from[0]) * f, from[1] + (to[1] - from[1]) * f];
			(toward(left, to_left), toward(right, to_right))
		}
		_ => (left, right),
	}
}

impl Row {
	/// Where the row puts its voice (None: flat).
	#[doc(hidden)]
	pub fn spatial(&self) -> Option<Spatial> {
		Some(Spatial {
			position: self.emitter?.position?,
			mode: match self.roll_off_mode {
				Some(RollOffRaw::Known(mode)) => mode,
				_ => RollOffMode::Inverse,
			},
			min: self.roll_off_min_distance.unwrap_or(10.0),
			max: self.roll_off_max_distance.unwrap_or(10_000.0),
			scale: self.roll_off_scale.unwrap_or(1.0),
			doppler: match (self.doppler_scale, self.distance_factor) {
				(None, None) => None,
				(scale, factor) => Some((scale.unwrap_or(1.0), factor.unwrap_or(3.33))),
			},
		})
	}

	fn play(&self, version: Version) -> Play {
		let ears = version == Version::Two && self.ears.is_some();
		Play {
			ears,
			spatial: if version == Version::Two && !ears { self.spatial() } else { None },
			sound_id: self.sound_id.clone(),
			gain: if ears { self.volume.max(0.0) } else { (self.volume * self.group_volume).max(0.0) },
			speed: self.playback_speed,
			// a version 1 log has no position: its plays start at 0 (a resume among them)
			position: if version == Version::One { 0.0 } else { self.time_position },
			looped: self.looped,
			playback_region: self.playback_region.map(|[start, end]| (start, end)),
			loop_region: self.loop_region.map(|[start, end]| (start, end)),
		}
	}
}

/// A stretch of the recording's timeline (seconds, playback.json's) over which a voice is heard playing one
/// [`Play`]: from its row to the voice's next change, or on to the end (`to` infinite) where none comes.
#[derive(Clone, Debug, PartialEq)]
#[doc(hidden)]
pub struct Span {
	pub voice: u64,
	pub from: f64,
	pub to: f64,
	pub play: Play,
}

/// A log read: its spans in the order they start, and what was skipped reading it; for its spatial voices, each
/// one's gain envelope (by voice).
#[derive(Debug, Default)]
#[doc(hidden)]
pub struct Log {
	pub spans: Vec<Span>,
	pub warnings: Vec<String>,
	pub envelopes: HashMap<u64, Envelope>,
	/// Each moving placed voice's Doppler drift ([`drifts`]); none for a voice whose pitch never moved
	pub drifts: HashMap<u64, Vec<DriftPoint>>,
	/// Each AudioPlayer voice heard through emitters and listeners: its ears' shares from its rows ([`ears`])
	pub ears: HashMap<u64, Envelope>,
}

impl Log {
	/// Whether any span overlaps `clip` (before asset lengths are decoded).
	pub(crate) fn has_spans(&self, clip: &Clip) -> bool {
		self.spans.iter().any(|span| clip.frame_at(span.from) < clip.frame_at(span.to))
	}
}

/// Fast tail check for `events.json`: `r-engine record` writes `"sounds": []` as the last key of the root
/// object when a recording played no sounds, after a potentially multi-megabyte `"output"` array.
/// Reading only the last 128 bytes skips parsing `"output"` and starting the audio thread.
///
/// Only matches a top-level `,"sounds":[]}` or `{"sounds":[]}` at EOF (optional JSON whitespace);
/// nested objects (`[]}}`), arrays (`[]}]}`), strings (`"]}`), or non-empty arrays return `false` and
/// fall through to [`read_log`]'s full JSON parse.
#[doc(hidden)]
pub fn tail_has_no_sounds(path: &Path) -> bool {
	let Ok(mut file) = std::fs::File::open(path) else {
		return false;
	};
	let Ok(len) = file.seek(SeekFrom::End(0)) else {
		return false;
	};
	if len < 12 {
		return false;
	}
	let start = len.saturating_sub(128);
	if file.seek(SeekFrom::Start(start)).is_err() {
		return false;
	}
	let mut buf = [0u8; 128];
	let mut read = 0usize;
	while read < buf.len() {
		match file.read(&mut buf[read..]) {
			Ok(0) => break,
			Ok(n) => read += n,
			Err(_) => return false,
		}
	}
	tail_bytes_have_no_sounds(&buf[..read])
}

#[doc(hidden)]
pub fn tail_bytes_have_no_sounds(mut tail: &[u8]) -> bool {
	tail = tail.trim_ascii_end();
	let Some(rest) = tail.strip_suffix(b"}") else { return false };
	tail = rest.trim_ascii_end();
	let Some(rest) = tail.strip_suffix(b"]") else { return false };
	tail = rest.trim_ascii_end();
	let Some(rest) = tail.strip_suffix(b"[") else { return false };
	tail = rest.trim_ascii_end();
	let Some(rest) = tail.strip_suffix(b":") else { return false };
	tail = rest.trim_ascii_end();
	let Some(rest) = tail.strip_suffix(b"\"sounds\"") else { return false };
	tail = rest.trim_ascii_end();
	matches!(tail.last(), Some(b',' | b'{'))
}

/// Exact powers of ten representable without rounding in IEEE-754 `f64` (Clinger's fast path).
const POW10: [f64; 23] = [
	1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11,
	1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];

/// Maximum nesting depth accepted by [`FastParser::skip_value`] before falling back to `serde_json`.
const SKIP_DEPTH: u8 = 64;
/// Minimum `"sounds"` byte length before splitting row parsing across `rayon` workers.
#[doc(hidden)]
pub const PARALLEL_SOUNDS_MIN_BYTES: usize = 256 * 1024;

struct FastInterner<'a> {
	map: HashMap<&'a [u8], SoundId>,
	last: Option<(&'a [u8], SoundId)>,
}

impl<'a> FastInterner<'a> {
	fn new() -> Self {
		Self { map: HashMap::new(), last: None }
	}

	#[inline]
	fn intern(&mut self, raw: &'a [u8]) -> Option<SoundId> {
		if raw.is_empty() {
			return Some(SoundId::empty());
		}
		if let Some((last_raw, last_id)) = &self.last
			&& *last_raw == raw
		{
			return Some(last_id.clone());
		}
		if let Some(existing) = self.map.get(raw) {
			self.last = Some((raw, existing.clone()));
			return Some(existing.clone());
		}
		let text = std::str::from_utf8(raw).ok()?;
		let id = SoundId(Some(Arc::from(text)));
		self.map.insert(raw, id.clone());
		self.last = Some((raw, id.clone()));
		Some(id)
	}
}

/// Zero-copy, panic-free JSON parser specialised for `events.json`'s [`LogFile`].
///
/// Returns `None` on any syntax error, backslash escape in a kept string, or uncommon float/version
/// edge case so [`parse_log_file`] falls back to `serde_json::from_slice` with identical semantics
/// and diagnostics.
#[doc(hidden)]
pub struct FastParser<'a> {
	bytes: &'a [u8],
	#[doc(hidden)]
	pub pos: usize,
}

impl<'a> FastParser<'a> {
	#[inline(always)]
	#[doc(hidden)]
	pub fn new(bytes: &'a [u8], pos: usize) -> Self {
		Self { bytes, pos }
	}

	#[inline(always)]
	fn peek(&self) -> Option<u8> {
		self.bytes.get(self.pos).copied()
	}

	#[inline(always)]
	fn skip_ws(&mut self) {
		let bytes = self.bytes;
		let mut i = self.pos;
		while i < bytes.len() && matches!(bytes[i], b' ' | b'\t' | b'\r' | b'\n') {
			i += 1;
		}
		self.pos = i;
	}

	#[inline(always)]
	fn expect(&mut self, ch: u8) -> Option<()> {
		if self.peek() == Some(ch) {
			self.pos += 1;
			Some(())
		} else {
			None
		}
	}

	#[inline(always)]
	fn consume_lit(&mut self, lit: &[u8]) -> Option<()> {
		if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
			self.pos += lit.len();
			Some(())
		} else {
			None
		}
	}

	/// Scans a JSON string containing no backslash escapes or unescaped control bytes `< 0x20`.
	#[inline]
	fn parse_raw_unescaped_str(&mut self) -> Option<&'a [u8]> {
		self.expect(b'"')?;
		let bytes = self.bytes;
		let start = self.pos;
		let mut i = start;
		while i < bytes.len() {
			let b = bytes[i];
			if b == b'"' {
				self.pos = i + 1;
				return Some(&bytes[start..i]);
			}
			if b == b'\\' || b < 0x20 {
				return None;
			}
			i += 1;
		}
		None
	}

	/// Validates and skips a JSON string (including standard escapes and UTF-8; surrogate pairs fall back).
	fn skip_string(&mut self) -> Option<()> {
		self.expect(b'"')?;
		let bytes = self.bytes;
		let start = self.pos;
		let mut i = start;
		let mut non_ascii = false;
		while i < bytes.len() {
			let b = bytes[i];
			if b == b'"' {
				if non_ascii && std::str::from_utf8(&bytes[start..i]).is_err() {
					return None;
				}
				self.pos = i + 1;
				return Some(());
			}
			if b < 0x20 {
				return None;
			}
			if b == b'\\' {
				i += 1;
				let esc = *bytes.get(i)?;
				match esc {
					b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => i += 1,
					b'u' => {
						let hex = bytes.get(i + 1..i + 5)?;
						let mut code = 0u16;
						for &h in hex {
							let v = match h {
								b'0'..=b'9' => h - b'0',
								b'a'..=b'f' => h - b'a' + 10,
								b'A'..=b'F' => h - b'A' + 10,
								_ => return None,
							};
							code = (code << 4) | v as u16;
						}
						if (0xD800..=0xDFFF).contains(&code) {
							return None;
						}
						i += 5;
					}
					_ => return None,
				}
			} else {
				if b >= 0x80 {
					non_ascii = true;
				}
				i += 1;
			}
		}
		None
	}

	/// Validates and skips a JSON number (rejecting exponents that could overflow `f64` to fall back).
	fn skip_number(&mut self) -> Option<()> {
		let bytes = self.bytes;
		let mut i = self.pos;
		if bytes.get(i) == Some(&b'-') {
			i += 1;
		}
		let first = *bytes.get(i)?;
		let mut int_digits = 0u32;
		if first == b'0' {
			i += 1;
			if matches!(bytes.get(i), Some(b'0'..=b'9')) {
				return None;
			}
		} else if first.is_ascii_digit() {
			while i < bytes.len() && bytes[i].is_ascii_digit() {
				i += 1;
				int_digits = int_digits.saturating_add(1);
			}
			if int_digits > 300 {
				return None;
			}
		} else {
			return None;
		}
		if bytes.get(i) == Some(&b'.') {
			i += 1;
			if !matches!(bytes.get(i), Some(b'0'..=b'9')) {
				return None;
			}
			while i < bytes.len() && bytes[i].is_ascii_digit() {
				i += 1;
			}
		}
		if matches!(bytes.get(i), Some(b'e' | b'E')) {
			i += 1;
			if matches!(bytes.get(i), Some(b'+' | b'-')) {
				i += 1;
			}
			if !matches!(bytes.get(i), Some(b'0'..=b'9')) {
				return None;
			}
			let mut exp = 0u32;
			while i < bytes.len() && bytes[i].is_ascii_digit() {
				exp = exp.saturating_mul(10).saturating_add((bytes[i] - b'0') as u32);
				i += 1;
			}
			if exp > 300 {
				return None;
			}
		}
		self.pos = i;
		Some(())
	}

	/// Validates and skips an arbitrary JSON value up to `depth`.
	fn skip_value(&mut self, depth: u8) -> Option<()> {
		if depth == 0 {
			return None;
		}
		self.skip_ws();
		match self.peek()? {
			b'"' => self.skip_string(),
			b'{' => {
				self.pos += 1;
				self.skip_ws();
				if self.peek() == Some(b'}') {
					self.pos += 1;
					return Some(());
				}
				loop {
					self.skip_string()?;
					self.skip_ws();
					self.expect(b':')?;
					self.skip_value(depth - 1)?;
					self.skip_ws();
					match self.peek()? {
						b',' => {
							self.pos += 1;
							self.skip_ws();
						}
						b'}' => {
							self.pos += 1;
							return Some(());
						}
						_ => return None,
					}
				}
			}
			b'[' => {
				self.pos += 1;
				self.skip_ws();
				if self.peek() == Some(b']') {
					self.pos += 1;
					return Some(());
				}
				loop {
					self.skip_value(depth - 1)?;
					self.skip_ws();
					match self.peek()? {
						b',' => {
							self.pos += 1;
							self.skip_ws();
						}
						b']' => {
							self.pos += 1;
							return Some(());
						}
						_ => return None,
					}
				}
			}
			b't' => self.consume_lit(b"true"),
			b'f' => self.consume_lit(b"false"),
			b'n' => self.consume_lit(b"null"),
			b'-' | b'0'..=b'9' => self.skip_number(),
			_ => None,
		}
	}

	#[inline]
	fn parse_bool(&mut self) -> Option<bool> {
		match self.peek()? {
			b't' => {
				self.consume_lit(b"true")?;
				Some(true)
			}
			b'f' => {
				self.consume_lit(b"false")?;
				Some(false)
			}
			_ => None,
		}
	}

	#[inline]
	fn parse_u64(&mut self) -> Option<u64> {
		let bytes = self.bytes;
		let mut i = self.pos;
		let first = *bytes.get(i)?;
		let val = if first == b'0' {
			i += 1;
			if matches!(bytes.get(i), Some(b'0'..=b'9')) {
				return None;
			}
			0u64
		} else if first.is_ascii_digit() {
			let mut v = (first - b'0') as u64;
			i += 1;
			while i < bytes.len() && bytes[i].is_ascii_digit() {
				v = v.checked_mul(10)?.checked_add((bytes[i] - b'0') as u64)?;
				i += 1;
			}
			v
		} else {
			return None;
		};
		if matches!(bytes.get(i), Some(b'.' | b'e' | b'E')) {
			return None;
		}
		self.pos = i;
		Some(val)
	}

	#[inline]
	fn parse_opt_u64(&mut self) -> Option<Option<u64>> {
		if self.peek() == Some(b'n') {
			self.consume_lit(b"null")?;
			Some(None)
		} else {
			self.parse_u64().map(Some)
		}
	}

	/// Parses a JSON number into `f64` bit-identically to `serde_json`: exact Clinger fast path for
	/// significands `<= 2^53 - 1` and decimal exponents in `-22..=22`, falling back to `str::parse::<f64>`.
	#[inline]
	#[doc(hidden)]
	pub fn parse_f64(&mut self) -> Option<f64> {
		let bytes = self.bytes;
		let start = self.pos;
		let mut i = start;
		let neg = if bytes.get(i) == Some(&b'-') {
			i += 1;
			true
		} else {
			false
		};
		let first = *bytes.get(i)?;
		let mut mantissa = 0u64;
		let mut sig_digits = 0u32;
		let mut overflow_digits = false;
		if first == b'0' {
			i += 1;
			if matches!(bytes.get(i), Some(b'0'..=b'9')) {
				return None;
			}
		} else if first.is_ascii_digit() {
			mantissa = (first - b'0') as u64;
			sig_digits = 1;
			i += 1;
			while i < bytes.len() {
				let b = bytes[i];
				if !b.is_ascii_digit() {
					break;
				}
				if sig_digits < 16 {
					mantissa = mantissa * 10 + (b - b'0') as u64;
					sig_digits += 1;
				} else {
					overflow_digits = true;
				}
				i += 1;
			}
		} else {
			return None;
		}
		let mut exp10 = 0i32;
		let has_dot = if bytes.get(i) == Some(&b'.') {
			i += 1;
			if !matches!(bytes.get(i), Some(b'0'..=b'9')) {
				return None;
			}
			while i < bytes.len() {
				let b = bytes[i];
				if !b.is_ascii_digit() {
					break;
				}
				let d = b - b'0';
				if mantissa == 0 && d == 0 {
					exp10 = exp10.saturating_sub(1);
				} else if sig_digits < 16 {
					mantissa = mantissa * 10 + d as u64;
					sig_digits += 1;
					exp10 = exp10.saturating_sub(1);
				} else {
					overflow_digits = true;
				}
				i += 1;
			}
			true
		} else {
			false
		};
		let has_exp = if matches!(bytes.get(i), Some(b'e' | b'E')) {
			i += 1;
			let exp_neg = match bytes.get(i) {
				Some(b'-') => {
					i += 1;
					true
				}
				Some(b'+') => {
					i += 1;
					false
				}
				_ => false,
			};
			if !matches!(bytes.get(i), Some(b'0'..=b'9')) {
				return None;
			}
			let mut e = 0i32;
			while i < bytes.len() {
				let b = bytes[i];
				if !b.is_ascii_digit() {
					break;
				}
				e = e.saturating_mul(10).saturating_add((b - b'0') as i32);
				i += 1;
			}
			exp10 = exp10.saturating_add(if exp_neg { -e } else { e });
			true
		} else {
			false
		};
		self.pos = i;
		if !overflow_digits && mantissa == 0 {
			if neg && !has_dot && !has_exp {
				return None;
			}
			return Some(if neg { -0.0 } else { 0.0 });
		}
		if !overflow_digits && mantissa <= ((1u64 << 53) - 1) && (-22..=22).contains(&exp10) {
			let mut v = mantissa as f64;
			if exp10 > 0 {
				v *= POW10[exp10 as usize];
			} else if exp10 < 0 {
				v /= POW10[(-exp10) as usize];
			}
			return Some(if neg { -v } else { v });
		}
		let s = std::str::from_utf8(&bytes[start..i]).ok()?;
		let v: f64 = s.parse().ok()?;
		v.is_finite().then_some(v)
	}

	#[inline]
	fn parse_opt_f64(&mut self) -> Option<Option<f64>> {
		if self.peek() == Some(b'n') {
			self.consume_lit(b"null")?;
			Some(None)
		} else {
			self.parse_f64().map(Some)
		}
	}

	#[inline]
	fn parse_f64_array<const N: usize>(&mut self) -> Option<[f64; N]> {
		self.expect(b'[')?;
		let mut out = [0.0f64; N];
		for (idx, slot) in out.iter_mut().enumerate() {
			self.skip_ws();
			*slot = self.parse_f64()?;
			self.skip_ws();
			if idx + 1 < N {
				self.expect(b',')?;
			}
		}
		self.expect(b']')?;
		Some(out)
	}

	#[inline]
	fn parse_opt_f64_array<const N: usize>(&mut self) -> Option<Option<[f64; N]>> {
		if self.peek() == Some(b'n') {
			self.consume_lit(b"null")?;
			Some(None)
		} else {
			self.parse_f64_array::<N>().map(Some)
		}
	}

	#[inline]
	fn parse_event(&mut self) -> Option<EventKind> {
		let raw = self.parse_raw_unescaped_str()?;
		Some(match raw {
			b"play" => EventKind::Play,
			b"resume" => EventKind::Resume,
			b"pause" => EventKind::Pause,
			b"stop" => EventKind::Stop,
			b"end" => EventKind::End,
			b"set" => EventKind::Set,
			other => EventKind::Other(std::str::from_utf8(other).ok()?.into()),
		})
	}

	#[inline]
	fn parse_opt_roll_off(&mut self) -> Option<Option<RollOffRaw>> {
		if self.peek() == Some(b'n') {
			self.consume_lit(b"null")?;
			return Some(None);
		}
		let raw = self.parse_raw_unescaped_str()?;
		let value = match raw {
			b"Inverse" => RollOffRaw::Known(RollOffMode::Inverse),
			b"Linear" => RollOffRaw::Known(RollOffMode::Linear),
			b"LinearSquare" => RollOffRaw::Known(RollOffMode::LinearSquare),
			b"InverseTapered" => RollOffRaw::Known(RollOffMode::InverseTapered),
			other => {
				if other.iter().any(|&b| b >= 0x80) && std::str::from_utf8(other).is_err() {
					return None;
				}
				RollOffRaw::Unknown
			}
		};
		Some(Some(value))
	}

	#[inline]
	fn parse_opt_emitter(&mut self) -> Option<Option<EmitterRow>> {
		if self.peek() == Some(b'n') {
			self.consume_lit(b"null")?;
			return Some(None);
		}
		self.expect(b'{')?;
		self.skip_ws();
		let mut position = None;
		if self.peek() == Some(b'}') {
			self.pos += 1;
			return Some(Some(EmitterRow { position }));
		}
		loop {
			let key = self.parse_raw_unescaped_str()?;
			self.skip_ws();
			self.expect(b':')?;
			self.skip_ws();
			if key == b"position" {
				position = self.parse_opt_f64_array::<3>()?;
			} else {
				if key.iter().any(|&b| b >= 0x80) && std::str::from_utf8(key).is_err() {
					return None;
				}
				self.skip_value(SKIP_DEPTH)?;
			}
			self.skip_ws();
			match self.peek()? {
				b',' => {
					self.pos += 1;
					self.skip_ws();
				}
				b'}' => {
					self.pos += 1;
					return Some(Some(EmitterRow { position }));
				}
				_ => return None,
			}
		}
	}

	fn parse_listener_row(&mut self) -> Option<ListenerRow> {
		self.expect(b'{')?;
		self.skip_ws();
		let mut time: Option<f64> = None;
		let mut cframe: Option<Option<[f64; 12]>> = None;
		if self.peek() == Some(b'}') {
			return None;
		}
		loop {
			let key = self.parse_raw_unescaped_str()?;
			self.skip_ws();
			self.expect(b':')?;
			self.skip_ws();
			match key {
				b"time" => {
					if time.is_some() {
						return None;
					}
					time = Some(self.parse_f64()?);
				}
				b"cframe" => {
					if cframe.is_some() {
						return None;
					}
					cframe = Some(if self.peek() == Some(b'n') {
						self.skip_value(SKIP_DEPTH)?;
						None
					} else {
						Some(self.parse_f64_array::<12>()?)
					});
				}
				other => {
					if other.iter().any(|&b| b >= 0x80) && std::str::from_utf8(other).is_err() {
						return None;
					}
					self.skip_value(SKIP_DEPTH)?;
				}
			}
			self.skip_ws();
			match self.peek()? {
				b',' => {
					self.pos += 1;
					self.skip_ws();
				}
				b'}' => {
					self.pos += 1;
					return Some(ListenerRow { time: time?, cframe: cframe? });
				}
				_ => return None,
			}
		}
	}

	fn parse_listener_array(&mut self) -> Option<Vec<ListenerRow>> {
		self.expect(b'[')?;
		self.skip_ws();
		let mut out = Vec::new();
		if self.peek() == Some(b']') {
			self.pos += 1;
			return Some(out);
		}
		loop {
			out.push(self.parse_listener_row()?);
			self.skip_ws();
			match self.peek()? {
				b',' => {
					self.pos += 1;
					self.skip_ws();
				}
				b']' => {
					self.pos += 1;
					return Some(out);
				}
				_ => return None,
			}
		}
	}

	/// An array of plain strings (`effects`): None on anything else (the serde reader takes it then)
	fn parse_str_array(&mut self) -> Option<Vec<String>> {
		self.expect(b'[')?;
		self.skip_ws();
		let mut out = Vec::new();
		if self.peek() == Some(b']') {
			self.pos += 1;
			return Some(out);
		}
		loop {
			let raw = self.parse_raw_unescaped_str()?;
			out.push(std::str::from_utf8(raw).ok()?.to_string());
			self.skip_ws();
			match self.peek()? {
				b',' => {
					self.pos += 1;
					self.skip_ws();
				}
				b']' => {
					self.pos += 1;
					return Some(out);
				}
				_ => return None,
			}
		}
	}

	fn parse_row(&mut self, skip_sound: bool, interner: &mut FastInterner<'a>) -> Option<Row> {
		self.expect(b'{')?;
		self.skip_ws();
		let mut time: Option<f64> = None;
		let mut frame: Option<u64> = None;
		let mut event: Option<EventKind> = None;
		let mut voice: Option<u64> = None;
		let mut is_local = false;
		let mut sound: Option<SoundId> = None;
		let mut sound_id: Option<SoundId> = None;
		let mut volume = 0.5;
		let mut group_volume = 1.0;
		let mut playback_speed = 1.0;
		let mut time_position = 0.0;
		let mut looped = false;
		let mut playback_region: Option<[f64; 2]> = None;
		let mut loop_region: Option<[f64; 2]> = None;
		let mut emitter: Option<EmitterRow> = None;
		let mut roll_off_mode: Option<RollOffRaw> = None;
		let mut roll_off_min_distance: Option<f64> = None;
		let mut roll_off_max_distance: Option<f64> = None;
		let mut roll_off_scale: Option<f64> = None;
		let mut doppler_scale: Option<f64> = None;
		let mut distance_factor: Option<f64> = None;
		let mut ears: Option<[f64; 2]> = None;
		let mut effects: Option<Vec<String>> = None;

		if self.peek() == Some(b'}') {
			return None;
		}
		loop {
			let key = self.parse_raw_unescaped_str()?;
			self.skip_ws();
			self.expect(b':')?;
			self.skip_ws();
			match key.len() {
				4 if key == b"time" => time = Some(self.parse_f64()?),
				4 if key == b"ears" => ears = self.parse_opt_f64_array::<2>()?,
				5 => match key[0] {
					b'f' if key == b"frame" => frame = self.parse_opt_u64()?,
					b'e' if key == b"event" => event = Some(self.parse_event()?),
					b'v' if key == b"voice" => voice = self.parse_opt_u64()?,
					b'l' if key == b"local" => is_local = self.parse_bool()?,
					b's' if key == b"sound" => {
						if skip_sound {
							self.skip_value(SKIP_DEPTH)?;
						} else {
							let raw = self.parse_raw_unescaped_str()?;
							sound = Some(interner.intern(raw)?);
						}
					}
					_ => {
						if key.iter().any(|&b| b >= 0x80) && std::str::from_utf8(key).is_err() {
							return None;
						}
						self.skip_value(SKIP_DEPTH)?;
					}
				},
				6 => match key[0] {
					b'v' if key == b"volume" => volume = self.parse_f64()?,
					b'l' if key == b"looped" => looped = self.parse_bool()?,
					_ => {
						if key.iter().any(|&b| b >= 0x80) && std::str::from_utf8(key).is_err() {
							return None;
						}
						self.skip_value(SKIP_DEPTH)?;
					}
				},
				7 => match key[0] {
					b's' if key == b"soundId" => {
						let raw = self.parse_raw_unescaped_str()?;
						sound_id = Some(interner.intern(raw)?);
					}
					b'e' if key == b"emitter" => emitter = self.parse_opt_emitter()?,
					b'e' if key == b"effects" => effects = Some(self.parse_str_array()?),
					_ => {
						if key.iter().any(|&b| b >= 0x80) && std::str::from_utf8(key).is_err() {
							return None;
						}
						self.skip_value(SKIP_DEPTH)?;
					}
				},
				10 if key == b"loopRegion" => loop_region = self.parse_opt_f64_array::<2>()?,
				11 => match key[0] {
					b'g' if key == b"groupVolume" => group_volume = self.parse_f64()?,
					b'r' if key == b"rollOffMode" => roll_off_mode = self.parse_opt_roll_off()?,
					_ => {
						if key.iter().any(|&b| b >= 0x80) && std::str::from_utf8(key).is_err() {
							return None;
						}
						self.skip_value(SKIP_DEPTH)?;
					}
				},
				12 => match key[0] {
					b't' if key == b"timePosition" => time_position = self.parse_f64()?,
					b'r' if key == b"rollOffScale" => roll_off_scale = self.parse_opt_f64()?,
					b'd' if key == b"dopplerScale" => doppler_scale = self.parse_opt_f64()?,
					_ => {
						if key.iter().any(|&b| b >= 0x80) && std::str::from_utf8(key).is_err() {
							return None;
						}
						self.skip_value(SKIP_DEPTH)?;
					}
				},
				13 if key == b"playbackSpeed" => playback_speed = self.parse_f64()?,
				14 => match key[0] {
					b'p' if key == b"playbackRegion" => playback_region = self.parse_opt_f64_array::<2>()?,
					b'd' if key == b"distanceFactor" => distance_factor = self.parse_opt_f64()?,
					_ => {
						if key.iter().any(|&b| b >= 0x80) && std::str::from_utf8(key).is_err() {
							return None;
						}
						self.skip_value(SKIP_DEPTH)?;
					}
				},
				18 => match key {
					b"rollOffMinDistance" => roll_off_min_distance = self.parse_opt_f64()?,
					b"rollOffMaxDistance" => roll_off_max_distance = self.parse_opt_f64()?,
					_ => {
						if key.iter().any(|&b| b >= 0x80) && std::str::from_utf8(key).is_err() {
							return None;
						}
						self.skip_value(SKIP_DEPTH)?;
					}
				},
				_ => {
					if key.iter().any(|&b| b >= 0x80) && std::str::from_utf8(key).is_err() {
						return None;
					}
					self.skip_value(SKIP_DEPTH)?;
				}
			}
			self.skip_ws();
			match self.peek()? {
				b',' => {
					self.pos += 1;
					self.skip_ws();
				}
				b'}' => {
					self.pos += 1;
					return Some(Row {
						time: time?,
						frame,
						event: event?,
						voice,
						is_local,
						sound: sound.unwrap_or_default(),
						sound_id: sound_id.unwrap_or_default(),
						volume,
						group_volume,
						playback_speed,
						time_position,
						looped,
						playback_region,
						loop_region,
						emitter,
						roll_off_mode,
						roll_off_min_distance,
						roll_off_max_distance,
						roll_off_scale,
						doppler_scale,
						distance_factor,
						ears,
						effects,
					});
				}
				_ => return None,
			}
		}
	}

	fn parse_sounds_seq(&mut self, skip_sound: bool, interner: &mut FastInterner<'a>) -> Option<Vec<Row>> {
		let mut out = Vec::with_capacity((self.bytes.len().saturating_sub(self.pos) / 400).min(65_536));
		loop {
			out.push(self.parse_row(skip_sound, interner)?);
			self.skip_ws();
			match self.peek()? {
				b',' => {
					self.pos += 1;
					self.skip_ws();
				}
				b']' => {
					self.pos += 1;
					return Some(out);
				}
				_ => return None,
			}
		}
	}
}

/// Attempts to parse a large `"sounds"` array in parallel across `rayon` workers.
///
/// Candidate split points are placed only after a raw `\n` byte (which RFC 8259 forbids inside JSON
/// strings) preceded by `},` and followed by `{`. Each worker strictly parses complete [`Row`] objects
/// from its start to the next cut; by induction from `first_row` at depth 0, every cut is proven to
/// lie at top-level depth inside `"sounds"` if and only if every worker terminates cleanly at its end.
/// Any mismatch (compact single-line JSON, `"sounds"` not last, nested unknown arrays, or malformed
/// input) returns `None` and falls back to sequential parsing.
#[doc(hidden)]
pub fn try_parse_sounds_parallel(bytes: &[u8], first_row: usize, skip_sound: bool) -> Option<(Vec<Row>, usize)> {
	use rayon::prelude::*;
	// Candidate closing `]` of `"sounds"` when it is the final top-level key (`]}`).
	let mut tail = bytes.len();
	while tail > first_row && matches!(bytes[tail - 1], b' ' | b'\t' | b'\r' | b'\n') {
		tail -= 1;
	}
	if tail <= first_row || bytes[tail - 1] != b'}' {
		return None;
	}
	tail -= 1;
	while tail > first_row && matches!(bytes[tail - 1], b' ' | b'\t' | b'\r' | b'\n') {
		tail -= 1;
	}
	if tail <= first_row || bytes[tail - 1] != b']' {
		return None;
	}
	let end = tail - 1;
	let span = end.checked_sub(first_row)?;
	if span < PARALLEL_SOUNDS_MIN_BYTES {
		return None;
	}
	let max_chunks = rayon::current_num_threads().clamp(2, 16).min(span / (128 * 1024));
	if max_chunks < 2 {
		return None;
	}
	let mut cuts = Vec::with_capacity(max_chunks + 1);
	cuts.push(first_row);
	for k in 1..max_chunks {
		let target = first_row + span * k / max_chunks;
		let limit = (target + 65_536).min(end);
		let mut i = target;
		while i < limit {
			if bytes[i] == b'\n' {
				let mut back = i;
				while back > first_row && matches!(bytes[back - 1], b' ' | b'\t' | b'\r' | b'\n') {
					back -= 1;
				}
				if back > first_row && bytes[back - 1] == b',' {
					back -= 1;
					while back > first_row && matches!(bytes[back - 1], b' ' | b'\t' | b'\r' | b'\n') {
						back -= 1;
					}
					if back > first_row && bytes[back - 1] == b'}' {
						let mut fwd = i + 1;
						while fwd < end && matches!(bytes[fwd], b' ' | b'\t' | b'\r' | b'\n') {
							fwd += 1;
						}
						if fwd < end && bytes[fwd] == b'{' && fwd > *cuts.last().unwrap() {
							cuts.push(fwd);
							break;
						}
					}
				}
			}
			i += 1;
		}
	}
	if cuts.len() < 2 {
		return None;
	}
	cuts.push(end);
	let chunk_count = cuts.len() - 1;
	let parsed: Option<Vec<Vec<Row>>> = (0..chunk_count)
		.into_par_iter()
		.map(|idx| {
			let c_start = cuts[idx];
			let c_end = cuts[idx + 1];
			let is_last = idx + 1 == chunk_count;
			let mut p = FastParser::new(bytes, c_start);
			let mut interner = FastInterner::new();
			let mut rows = Vec::with_capacity((c_end - c_start) / 380 + 1);
			loop {
				rows.push(p.parse_row(skip_sound, &mut interner)?);
				p.skip_ws();
				if !is_last {
					p.expect(b',')?;
					p.skip_ws();
					if p.pos == c_end {
						break;
					}
					if p.pos > c_end {
						return None;
					}
				} else {
					if p.pos == c_end {
						break;
					}
					if p.pos > c_end {
						return None;
					}
					p.expect(b',')?;
					p.skip_ws();
					if p.pos >= c_end {
						return None;
					}
				}
			}
			Some(rows)
		})
		.collect();
	let chunks = parsed?;
	let total: usize = chunks.iter().map(Vec::len).sum();
	let mut out = Vec::with_capacity(total);
	for chunk in chunks {
		out.extend(chunk);
	}
	Some((out, end + 1))
}

#[doc(hidden)]
pub fn try_parse_log_fast(bytes: &[u8]) -> Option<LogFile> {
	let mut p = FastParser::new(bytes, 0);
	p.skip_ws();
	p.expect(b'{')?;
	p.skip_ws();
	let mut sound_version: Option<serde_json::Value> = None;
	let mut sounds: Vec<Row> = Vec::new();
	let mut listener: Vec<ListenerRow> = Vec::new();
	let mut interner = FastInterner::new();
	if p.peek() == Some(b'}') {
		p.pos += 1;
		p.skip_ws();
		return (p.pos == bytes.len()).then_some(LogFile { sound_version, sounds, listener });
	}
	loop {
		let key = p.parse_raw_unescaped_str()?;
		p.skip_ws();
		p.expect(b':')?;
		p.skip_ws();
		match key {
			b"soundVersion" => {
				let v = p.parse_u64()?;
				if v != 1 && v != 2 {
					return None;
				}
				sound_version = Some(serde_json::Value::Number(v.into()));
			}
			b"sounds" => {
				let skip_sound = sound_version.as_ref().and_then(|v| v.as_u64()) == Some(2);
				p.expect(b'[')?;
				p.skip_ws();
				if p.peek() == Some(b']') {
					p.pos += 1;
					sounds = Vec::new();
				} else if bytes.len().saturating_sub(p.pos) >= PARALLEL_SOUNDS_MIN_BYTES
					&& let Some((rows, next_pos)) = try_parse_sounds_parallel(bytes, p.pos, skip_sound)
				{
					sounds = rows;
					p.pos = next_pos;
				} else {
					sounds = p.parse_sounds_seq(skip_sound, &mut interner)?;
				}
			}
			b"listener" => listener = p.parse_listener_array()?,
			other => {
				if other.iter().any(|&b| b >= 0x80) && std::str::from_utf8(other).is_err() {
					return None;
				}
				p.skip_value(SKIP_DEPTH)?;
			}
		}
		p.skip_ws();
		match p.peek()? {
			b',' => {
				p.pos += 1;
				p.skip_ws();
			}
			b'}' => {
				p.pos += 1;
				p.skip_ws();
				return (p.pos == bytes.len()).then_some(LogFile { sound_version, sounds, listener });
			}
			_ => return None,
		}
	}
}

#[doc(hidden)]
pub fn parse_log_file(bytes: &[u8]) -> std::result::Result<LogFile, serde_json::Error> {
	if let Some(log) = try_parse_log_fast(bytes) {
		return Ok(log);
	}
	serde_json::from_slice(bytes)
}

/// The log at `path` (an `events.json`): None when it has no sound rows; Err when it cannot be read or its
/// version is not one this reads.
#[doc(hidden)]
pub fn read_log(path: &Path) -> Result<Option<Log>> {
	let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
	let log: LogFile = parse_log_file(&bytes).with_context(|| format!("reading {}", path.display()))?;
	drop(bytes);
	if log.sounds.is_empty() {
		return Ok(None);
	}
	let version = match &log.sound_version {
		None => Version::One,
		Some(value) if value.as_u64() == Some(1) => Version::One,
		Some(value) if value.as_u64() == Some(2) => Version::Two,
		Some(value) => bail!("events.json: sound log version {value}, where this r-object reads versions 1 and 2"),
	};
	let mut read = spans(&log.sounds, version);
	place(&log.sounds, &log.listener, &mut read);
	if version == Version::Two {
		ears(&log.sounds, &mut read);
	}
	Ok(Some(read))
}

#[doc(hidden)]
pub fn group_by_voice<'a>(rows: &'a [Row]) -> HashMap<u64, Vec<&'a Row>> {
	let mut by_voice: HashMap<u64, Vec<&'a Row>> = HashMap::new();
	for row in rows {
		if let Some(voice) = row.voice {
			by_voice.entry(voice).or_default().push(row);
		}
	}
	by_voice
}

/// The gain envelopes of `log`'s spatial voices, from their rows and the listener ([`envelopes`]); with no
/// listener a spatial voice plays flat, and the log says so.
#[doc(hidden)]
pub fn place(rows: &[Row], listener: &[ListenerRow], log: &mut Log) {
	if !log.spans.iter().any(|span| span.play.spatial.is_some()) {
		return;
	}
	if listener.is_empty() {
		let voices = log.spans.iter().filter(|span| span.play.spatial.is_some()).map(|span| span.voice).collect::<HashSet<_>>().len();
		log.warnings.push(format!("events.json places {voices} voices in the world but has no listener: they play flat"));
		for span in &mut log.spans {
			span.play.spatial = None;
		}
		return;
	}
	let mut unknown = 0usize;
	let mut any_doppler = false;
	for row in rows {
		if row.emitter.is_some_and(|emitter| emitter.position.is_some()) && row.roll_off_mode == Some(RollOffRaw::Unknown) {
			unknown += 1;
		}
		if row.doppler_scale.is_some() || row.distance_factor.is_some() {
			any_doppler = true;
		}
	}
	if unknown > 0 {
		log.warnings.push(format!("events.json: {unknown} sound rows of a rollOffMode this r-object does not know, rolled off as Inverse"));
	}
	let mut listener: Vec<Listener> = listener.iter().map(Listener::of).collect();
	listener.sort_by(|a, b| a.time.total_cmp(&b.time));
	let by_voice = group_by_voice(rows);
	log.envelopes = envelopes_by_voice(&by_voice, &listener);
	if any_doppler {
		log.drifts = drifts_by_voice(rows, &by_voice, &listener);
	}
}

/// The envelopes of `log`'s AudioPlayer voices heard through emitters and listeners (rows with `ears`, r-engine's audio graph): each
/// row's shares from its moment, a change ramped as a placed voice's is; and one warning naming the effects
/// on AudioPlayer voices' paths that this mix plays without (a filter, a reverb, ...).
#[doc(hidden)]
pub fn ears(rows: &[Row], log: &mut Log) {
	let mut effects: Vec<&str> = Vec::new();
	let mut through = HashSet::new();
	for row in rows {
		if let Some(names) = &row.effects {
			through.insert(row.voice.unwrap_or(0));
			for name in names {
				if !effects.contains(&name.as_str()) {
					effects.push(name.as_str());
				}
			}
		}
	}
	if !effects.is_empty() {
		effects.sort_unstable();
		log.warnings.push(format!("events.json: {} voices play through effects this r-object does not mix ({}): heard without them", through.len(), effects.join(", ")));
	}
	if !rows.iter().any(|row| row.ears.is_some()) {
		return;
	}
	for (voice, rows) in group_by_voice(rows) {
		if !rows.iter().any(|row| row.ears.is_some()) {
			continue;
		}
		let mut envelope = Envelope::new();
		let mut last: Option<Gains> = None;
		for (index, row) in rows.iter().enumerate() {
			let target = match row.event {
				EventKind::Play | EventKind::Resume | EventKind::Set => Gains::shares(row.ears.unwrap_or([0.0, 0.0])),
				_ => {
					last = None;
					continue;
				}
			};
			let fresh = matches!(row.event, EventKind::Play | EventKind::Resume) || last.is_none();
			match last.filter(|_| !fresh) {
				Some(before) => {
					let until = rows.get(index + 1).map_or(f64::INFINITY, |next| next.time).min(row.time + GAIN_RAMP);
					envelope.push(Point { time: row.time, gains: before });
					envelope.push(Point { time: until, gains: target });
				}
				None => envelope.push(Point { time: row.time, gains: target }),
			}
			last = Some(target);
		}
		if !envelope.is_empty() {
			log.ears.insert(voice, envelope);
		}
	}
}

/// From `time` on, a voice plays `drift` source seconds ahead of where its rows put it, gaining `rate` source seconds a
/// second (its Doppler: [`drifts`]).
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct DriftPoint {
	pub time: f64,
	pub drift: f64,
	pub rate: f64,
}

/// Where something is at a moment, as [`mixer_rules::velocity`] takes it.
#[doc(hidden)]
pub type Sample = (f64, Vec3);

/// Where something was over the recording, a list for each stretch it was somewhere without a break.
#[derive(Debug, Default)]
#[doc(hidden)]
pub struct Places(Vec<Vec<Sample>>);

impl Places {
	/// Adds a place, on a stretch of its own with `anew`.
	fn push(&mut self, time: f64, position: Vec3, anew: bool) {
		if anew || self.0.is_empty() {
			self.0.push(Vec::new());
		}
		if let Some(stretch) = self.0.last_mut()
			&& stretch.last().is_none_or(|last| time > last.0)
		{
			stretch.push((time, position));
		}
	}

	fn moves(&self) -> bool {
		self.0.iter().any(|stretch| stretch.windows(2).any(|pair| pair[0].1 != pair[1].1))
	}

	/// With the times it kept still put in. The log has a place a frame (`frame` seconds) while something moves and none
	/// while it doesn't, so a longer gap is a place held until a frame before the next, and the last one is held too.
	fn with_holds(&self, frame: f64) -> Places {
		Places(self.0.iter().map(|stretch| held(stretch, frame)).collect())
	}

	/// The moments its velocity can change at.
	fn times(&self) -> impl Iterator<Item = f64> + '_ {
		self.0.iter().flatten().map(|sample| sample.0)
	}

	#[doc(hidden)]
	pub fn velocity(&self, time: f64) -> Vec3 {
		let next = self.0.partition_point(|stretch| stretch.first().is_some_and(|sample| sample.0 <= time));
		next.checked_sub(1).map_or([0.0; 3], |index| mixer_rules::velocity(&self.0[index], time))
	}
}

/// [`Places::with_holds`] for one stretch.
#[doc(hidden)]
pub fn held(places: &[Sample], frame: f64) -> Vec<Sample> {
	let mut out = Vec::with_capacity(places.len() + 2);
	for (index, &(time, position)) in places.iter().enumerate() {
		out.push((time, position));
		match places.get(index + 1) {
			Some(next) if next.0 - time > frame * 1.5 => out.push((next.0 - frame, position)),
			Some(_) => {}
			None => out.push((time + frame, position)),
		}
	}
	out
}

/// The recording's frame length: the median of time over frames between rows of different frames (1/60 without any).
#[doc(hidden)]
pub fn frame_length(rows: &[Row]) -> f64 {
	let mut steps: Vec<f64> = Vec::new();
	let mut last: Option<(u64, f64)> = None;
	for row in rows {
		if let Some(frame) = row.frame {
			if let Some((was, at)) = last
				&& frame > was
				&& row.time > at
			{
				steps.push((row.time - at) / (frame - was) as f64);
			}
			last = Some((frame, row.time));
		}
	}
	if steps.is_empty() {
		return 1.0 / 60.0;
	}
	let mid = steps.len() / 2;
	*steps.select_nth_unstable_by(mid, f64::total_cmp).1
}

/// The listener's places over the recording; None where it never moves.
#[doc(hidden)]
pub fn listening(listener: &[Listener], frame: f64) -> Option<Places> {
	let mut path = Places::default();
	let mut absent = false;
	for entry in listener {
		match &entry.frame {
			Some(at) => {
				path.push(entry.time, at.position, absent);
				absent = false;
			}
			None => absent = true,
		}
	}
	path.moves().then(|| path.with_holds(frame))
}

/// How far each moving placed voice has played ahead of (or behind) its rows' playhead, by its changes of pitch
/// ([`mixer_rules::pitch`], from [`mixer_rules::velocity`] of it and of the listener): the pitch at each change, held
/// until the next; the drift summed over the time the voice is heard, from 0 at each start (play, resume). A voice's
/// movement is counted from its start, or from where it was put in the world. Voices whose pitch never moves from 1 get
/// no list (and mix exactly as without Doppler).
#[doc(hidden)]
pub fn drifts(rows: &[Row], listener: &[Listener]) -> HashMap<u64, Vec<DriftPoint>> {
	let by_voice = group_by_voice(rows);
	drifts_by_voice(rows, &by_voice, listener)
}

fn drift_for_voice(rows: &[&Row], listener: &[Listener], listening: Option<&Places>, frame: f64) -> Option<Vec<DriftPoint>> {
	if !rows.iter().any(|row| row.doppler_scale.is_some() || row.distance_factor.is_some()) {
		return None;
	}
	// where it was: a stretch of its own from each start and from where it was nowhere before
	let mut path = Places::default();
	let mut placed = false;
	for row in rows {
		match row.emitter.and_then(|emitter| emitter.position) {
			Some(position) => {
				path.push(row.time, position, !placed || matches!(row.event, EventKind::Play | EventKind::Resume));
				placed = true;
			}
			None => placed = false,
		}
	}
	if listening.is_none() && !path.moves() {
		return None;
	}
	let path = path.with_holds(frame);
	let (first, last) = (rows[0].time, rows.iter().rev().find(|row| matches!(row.event, EventKind::Stop | EventKind::End)).map_or(f64::INFINITY, |row| row.time));
	let mut times: Vec<f64> = rows.iter().map(|row| row.time).chain(path.times()).filter(|time| time.is_finite() && *time >= first).collect();
	if let Some(listening) = listening {
		times.extend(listening.times().filter(|time| time.is_finite() && *time >= first && *time < last));
	}
	times.sort_by(f64::total_cmp);
	times.dedup();
	let mut points: Vec<DriftPoint> = Vec::with_capacity(times.len());
	let (mut next_row, mut place, mut heard, mut speed, mut drift, mut at) = (0usize, None::<Spatial>, false, 1.0f64, 0.0f64, first);
	let mut rate = 0.0f64;
	let mut l_idx = 0usize;
	let mut any_nonzero = false;
	for &time in &times {
		drift += rate * (time - at);
		at = time;
		while next_row < rows.len() && rows[next_row].time <= time {
			let row = rows[next_row];
			match row.event {
				EventKind::Play | EventKind::Resume => {
					heard = true;
					drift = 0.0;
				}
				EventKind::Pause | EventKind::Stop | EventKind::End => heard = false,
				_ => {}
			}
			place = row.spatial();
			speed = row.playback_speed;
			next_row += 1;
		}
		rate = match place.filter(|_| heard) {
			Some(spatial) => {
				while l_idx + 1 < listener.len() && listener[l_idx + 1].time <= time {
					l_idx += 1;
				}
				let hearing = listening.map_or([0.0; 3], |path| path.velocity(time));
				speed * (spatial.pitch(path.velocity(time), &listener[l_idx], hearing) - 1.0)
			}
			None => 0.0,
		};
		if rate != 0.0 {
			any_nonzero = true;
		}
		points.push(DriftPoint { time, drift, rate });
	}
	any_nonzero.then_some(points)
}

fn drifts_by_voice(rows: &[Row], by_voice: &HashMap<u64, Vec<&Row>>, listener: &[Listener]) -> HashMap<u64, Vec<DriftPoint>> {
	let frame = frame_length(rows);
	let heard = listening(listener, frame);
	let heard = heard.as_ref();
	if by_voice.len() >= 4 && rows.len() >= 1024 {
		use rayon::prelude::*;
		let voices: Vec<(u64, &[&Row])> = by_voice.iter().map(|(&voice, rows)| (voice, rows.as_slice())).collect();
		let pairs: Vec<(u64, Vec<DriftPoint>)> = voices.into_par_iter().filter_map(|(voice, rows)| drift_for_voice(rows, listener, heard, frame).map(|points| (voice, points))).collect();
		let mut out = HashMap::with_capacity(pairs.len());
		for (voice, points) in pairs {
			out.insert(voice, points);
		}
		return out;
	}
	let mut out = HashMap::new();
	for (&voice, rows) in by_voice {
		if let Some(points) = drift_for_voice(rows, listener, heard, frame) {
			out.insert(voice, points);
		}
	}
	out
}

/// A spatial voice's gains over the recording: a voice starts (`play`, `resume`, or a `set` that takes a flat voice
/// into the world) at its gains there; at each later change of its place (a `set`) or of the listener (each `listener`
/// entry) its gains ramp to the new ones over [`GAIN_RAMP`], or until the next change if that comes sooner. The listener
/// at a moment is its last entry by then (its first before it).
fn envelope_for_voice(rows: &[&Row], listener: &[Listener]) -> Option<Envelope> {
	enum Change {
		Start(Option<Spatial>),
		Set(Option<Spatial>),
		Halt,
		Listen,
	}
	if !rows.iter().any(|row| row.emitter.is_some_and(|emitter| emitter.position.is_some())) {
		return None;
	}
	let (first, last) = (rows[0].time, rows.iter().rev().find(|row| matches!(row.event, EventKind::Stop | EventKind::End)).map_or(f64::INFINITY, |row| row.time));
	let (l_start, l_end) = if first.is_nan() || last.is_nan() {
		(0, 0)
	} else {
		let s = listener.partition_point(|entry| entry.time <= first);
		let e = listener.partition_point(|entry| entry.time < last);
		if s < e { (s, e) } else { (0, 0) }
	};
	let l_slice = &listener[l_start..l_end];
	let rows_sorted = rows.windows(2).all(|w| w[0].time.total_cmp(&w[1].time).is_le());
	let mut changes: Vec<(f64, Change)> = Vec::with_capacity(rows.len() + l_slice.len());
	let row_change = |row: &Row| -> (f64, Change) {
		let spatial = row.spatial();
		(
			row.time,
			match row.event {
				EventKind::Play | EventKind::Resume => Change::Start(spatial),
				EventKind::Set => Change::Set(spatial),
				_ => Change::Halt,
			},
		)
	};
	if rows_sorted && !l_slice.is_empty() {
		// Both slices are sorted by `time`; merge in O(N) placing rows before listener entries at equal times.
		let (mut ri, mut li) = (0usize, 0usize);
		while ri < rows.len() && li < l_slice.len() {
			if rows[ri].time.total_cmp(&l_slice[li].time).is_le() {
				changes.push(row_change(rows[ri]));
				ri += 1;
			} else {
				changes.push((l_slice[li].time, Change::Listen));
				li += 1;
			}
		}
		for row in &rows[ri..] {
			changes.push(row_change(row));
		}
		for entry in &l_slice[li..] {
			changes.push((entry.time, Change::Listen));
		}
	} else {
		for row in rows {
			changes.push(row_change(row));
		}
		for entry in l_slice {
			changes.push((entry.time, Change::Listen));
		}
		// (rows before listener entries at one moment; each kind in its own order)
		if !rows_sorted {
			changes.sort_by(|a, b| a.0.total_cmp(&b.0).then((matches!(a.1, Change::Listen)).cmp(&matches!(b.1, Change::Listen))));
		}
	}
	let mut envelope: Envelope = Vec::with_capacity(if changes.len() > 1 { changes.len() * 2 } else { 1 });
	let (mut place, mut heard, mut gains): (Option<Spatial>, bool, Option<Gains>) = (None, false, None);
	let mut l_idx = 0usize;
	for (index, (time, change)) in changes.iter().enumerate() {
		let fresh = match change {
			Change::Start(spatial) => {
				place = *spatial;
				heard = true;
				true
			}
			Change::Set(spatial) => {
				let fresh = place.is_none();
				place = *spatial;
				fresh
			}
			Change::Halt => {
				heard = false;
				false
			}
			Change::Listen => false,
		};
		let Some(spatial) = place.filter(|_| heard) else {
			gains = None;
			continue;
		};
		while l_idx + 1 < listener.len() && listener[l_idx + 1].time <= *time {
			l_idx += 1;
		}
		let target = spatial.gains(&listener[l_idx]);
		match gains.filter(|_| !fresh) {
			Some(before) => {
				let until = changes.get(index + 1).map_or(f64::INFINITY, |next| next.0).min(time + GAIN_RAMP);
				envelope.push(Point { time: *time, gains: before });
				envelope.push(Point { time: until, gains: target });
			}
			None => envelope.push(Point { time: *time, gains: target }),
		}
		gains = Some(target);
	}
	(!envelope.is_empty()).then_some(envelope)
}

fn envelopes_by_voice(by_voice: &HashMap<u64, Vec<&Row>>, listener: &[Listener]) -> HashMap<u64, Envelope> {
	let total_rows: usize = by_voice.values().map(Vec::len).sum();
	if by_voice.len() >= 4 && total_rows >= 1024 {
		use rayon::prelude::*;
		let voices: Vec<(u64, &[&Row])> = by_voice.iter().map(|(&voice, rows)| (voice, rows.as_slice())).collect();
		let pairs: Vec<(u64, Envelope)> = voices.into_par_iter().filter_map(|(voice, rows)| envelope_for_voice(rows, listener).map(|env| (voice, env))).collect();
		let mut out = HashMap::with_capacity(pairs.len());
		for (voice, env) in pairs {
			out.insert(voice, env);
		}
		return out;
	}
	let mut out = HashMap::new();
	for (&voice, rows) in by_voice {
		if let Some(envelope) = envelope_for_voice(rows, listener) {
			out.insert(voice, envelope);
		}
	}
	out
}

/// The spans the rows make (rows at one time apply in the file's order).
///
/// Version 2: `play` and `resume` start the voice from the row's position (a playing one again), `pause`
/// holds it, `stop` and `end` close it, and `set` changes what it plays in place. Version 1 (rows of `play`
/// and `stop` only, no voices): a play starts its Sound from 0, again where that path already plays, and a
/// stop ends what that path plays; a local play is a voice of its own.
#[doc(hidden)]
pub fn spans(rows: &[Row], version: Version) -> Log {
	struct Open {
		play: Play,
		/// Since when it is heard; None while it is held
		since: Option<f64>,
	}
	let mut spans = Vec::with_capacity(rows.len());
	let mut unknown: BTreeMap<String, usize> = BTreeMap::new();
	let close = |spans: &mut Vec<Span>, voice: u64, open: Open, at: f64| {
		if let Some(since) = open.since
			&& at > since
		{
			spans.push(Span { voice, from: since, to: at, play: open.play });
		}
	};
	let mut open: HashMap<u64, Open> = HashMap::new();
	let mut warnings = Vec::new();
	match version {
		Version::Two => {
			let mut voiceless = 0;
			for row in rows {
				let Some(voice) = row.voice else {
					voiceless += 1;
					continue;
				};
				match &row.event {
					EventKind::Play | EventKind::Resume => {
						let next = Open { play: row.play(version), since: Some(row.time) };
						if let Some(was) = open.insert(voice, next) {
							close(&mut spans, voice, was, row.time);
						}
					}
					EventKind::Pause => {
						let next = Open { play: row.play(version), since: None };
						if let Some(was) = open.insert(voice, next) {
							close(&mut spans, voice, was, row.time);
						}
					}
					EventKind::Stop | EventKind::End => {
						if let Some(was) = open.remove(&voice) {
							close(&mut spans, voice, was, row.time);
						}
					}
					EventKind::Set => match open.entry(voice) {
						std::collections::hash_map::Entry::Occupied(mut entry) => {
							let since = entry.get().since.map(|_| row.time);
							let was = std::mem::replace(entry.get_mut(), Open { play: row.play(version), since });
							close(&mut spans, voice, was, row.time);
						}
						std::collections::hash_map::Entry::Vacant(entry) => {
							entry.insert(Open { play: row.play(version), since: None });
						}
					},
					EventKind::Other(other) => *unknown.entry(other.to_string()).or_default() += 1,
				}
			}
			if voiceless > 0 {
				warnings.push(format!("events.json: {voiceless} sound rows without a voice skipped"));
			}
		}
		Version::One => {
			warnings.push("events.json holds a version 1 sound log (from an r-engine before its sound log had voices): each play starts its sound from the beginning, a resume too, and a stop ends what that path last started".into());
			// each play its own voice; the open ones by the Sound's path
			let mut voice = 0;
			let mut by_path: HashMap<&str, u64> = HashMap::new();
			for row in rows {
				match &row.event {
					EventKind::Play => {
						voice += 1;
						if !row.is_local
							&& let Some(last) = by_path.insert(row.sound.as_str(), voice)
							&& let Some(was) = open.remove(&last)
						{
							close(&mut spans, last, was, row.time);
						}
						open.insert(voice, Open { play: row.play(version), since: Some(row.time) });
					}
					EventKind::Stop => {
						if let Some(last) = by_path.remove(row.sound.as_str())
							&& let Some(was) = open.remove(&last)
						{
							close(&mut spans, last, was, row.time);
						}
					}
					other => *unknown.entry(other.as_str().to_string()).or_default() += 1,
				}
			}
		}
	}
	for (voice, still) in open {
		if let Some(since) = still.since {
			spans.push(Span { voice, from: since, to: f64::INFINITY, play: still.play });
		}
	}
	for (event, count) in unknown {
		warnings.push(format!("events.json: {count} sound rows of event {event:?}, which this r-object does not know, skipped"));
	}
	spans.sort_by(|a, b| a.from.total_cmp(&b.from).then(a.voice.cmp(&b.voice)));
	Log { spans, warnings, envelopes: HashMap::new(), drifts: HashMap::new(), ears: HashMap::new() }
}

/// The stretch of the recording a clip plays, as frames of the mix: frame `n` is the recording's moment
/// `start + n × speed / RATE`, the moment the video shows at that time.
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub struct Clip {
	pub start: f64,
	pub speed: f64,
	pub frames: usize,
}

impl Clip {
	/// The clip of `frames` video frames at `fps` from `start`, at `speed`: as long as its video.
	pub fn new(start: f32, speed: f32, frames: usize, fps: f32) -> Clip {
		Clip { start: start as f64, speed: speed as f64, frames: (frames as f64 * RATE as f64 / fps as f64).round() as usize }
	}

	#[doc(hidden)]
	pub fn time(&self, frame: usize) -> f64 {
		self.start + frame as f64 * self.speed / RATE as f64
	}

	/// The first frame of the mix at or after the recording's moment `time` (0 before the clip, `frames`
	/// after it).
	#[doc(hidden)]
	pub fn frame_at(&self, time: f64) -> usize {
		if time == f64::INFINITY {
			return self.frames;
		}
		// (a moment a frame of the mix falls on, short of it by rounding, is that frame)
		let frame = ((time - self.start) * RATE as f64 / self.speed - 1e-6).ceil();
		if frame <= 0.0 { 0 } else { (frame as usize).min(self.frames) }
	}
}

/// An asset decoded: all of its played frames (`whole == true`, `offset == 0`), or the window
/// `[offset .. offset + stored_frames]` needed by a clip, interleaved f32.
#[doc(hidden)]
pub struct Source {
	pub rate: u32,
	/// 1 or 2
	pub channels: usize,
	/// Total frames the asset plays (`exact_total == true`), or a lower bound strictly past every frame
	/// the clip's spans reach when decoded to a partial window.
	pub total_frames: usize,
	/// First frame index stored in `samples`.
	pub offset: usize,
	/// Whether `samples` holds every frame `0..total_frames` of the asset.
	pub whole: bool,
	/// Whether `total_frames` is the asset's exact length (from EOF, `last_granule`, or `mp3_layout`).
	pub exact_total: bool,
	pub samples: Vec<f32>,
}

#[inline(always)]
fn catmull_rom(t: f32, p0: f32, p1: f32, p2: f32, p3: f32) -> f32 {
	p1 + 0.5 * t * (p2 - p0 + t * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * (3.0 * (p1 - p2) + p3 - p0)))
}

/// Bounds-checked, overflow-safe mono Catmull-Rom sample at fractional frame `position`.
#[inline(always)]
#[doc(hidden)]
pub fn sample_mono_checked(samples: &[f32], total_frames: usize, offset: usize, position: f64) -> f32 {
	let whole = position.floor();
	let t = (position - whole) as f32;
	if total_frames == 0 || samples.is_empty() || !whole.is_finite() || whole < -2.0 || whole >= (i64::MAX - 1024) as f64 || whole > total_frames as f64 + 1.0 {
		return catmull_rom(t, 0.0, 0.0, 0.0, 0.0);
	}
	let index = whole as i64;
	let total = total_frames.min(i64::MAX as usize - 2) as i64;
	let off = offset.min(i64::MAX as usize) as i64;
	let stored = samples.len().min(i64::MAX as usize - 2) as i64;
	let local = index.saturating_sub(off);
	let (p0, p1, p2, p3) = if index >= 1 && index < total - 2 && local >= 1 && local < stored - 2 {
		let base = (local - 1) as usize;
		let s = &samples[base..base + 4];
		(s[0], s[1], s[2], s[3])
	} else {
		let sample = |at: i64| -> f32 {
			if at < 0 || at >= total {
				return 0.0;
			}
			(at as usize).checked_sub(offset).and_then(|l| samples.get(l).copied()).unwrap_or(0.0)
		};
		(sample(index - 1), sample(index), sample(index + 1), sample(index + 2))
	};
	catmull_rom(t, p0, p1, p2, p3)
}

/// Bounds-checked, overflow-safe stereo Catmull-Rom `(left, right)` at fractional frame `position`.
#[inline(always)]
#[doc(hidden)]
pub fn sample_stereo_checked(samples: &[f32], total_frames: usize, offset: usize, position: f64) -> (f32, f32) {
	let whole = position.floor();
	let t = (position - whole) as f32;
	if total_frames == 0 || samples.len() < 2 || !whole.is_finite() || whole < -2.0 || whole >= (i64::MAX - 1024) as f64 || whole > total_frames as f64 + 1.0 {
		let z = catmull_rom(t, 0.0, 0.0, 0.0, 0.0);
		return (z, z);
	}
	let index = whole as i64;
	let total = total_frames.min(i64::MAX as usize - 2) as i64;
	let off = offset.min(i64::MAX as usize) as i64;
	let stored = (samples.len() / 2).min(i64::MAX as usize - 2) as i64;
	let local = index.saturating_sub(off);
	let (a, b, c, d) = if index >= 1 && index < total - 2 && local >= 1 && local < stored - 2 {
		let base = (local - 1) as usize * 2;
		let s = &samples[base..base + 8];
		((s[0], s[1]), (s[2], s[3]), (s[4], s[5]), (s[6], s[7]))
	} else {
		let frame = |at: i64| -> (f32, f32) {
			if at < 0 || at >= total {
				return (0.0, 0.0);
			}
			let Some(l) = (at as usize).checked_sub(offset) else {
				return (0.0, 0.0);
			};
			let Some(base) = l.checked_mul(2) else {
				return (0.0, 0.0);
			};
			match (samples.get(base), samples.get(base + 1)) {
				(Some(&left), Some(&right)) => (left, right),
				_ => (0.0, 0.0),
			}
		};
		(frame(index - 1), frame(index), frame(index + 1), frame(index + 2))
	};
	(catmull_rom(t, a.0, b.0, c.0, d.0), catmull_rom(t, a.1, b.1, c.1, d.1))
}

impl Source {
	#[doc(hidden)]
	pub fn whole_from(rate: u32, channels: usize, samples: Vec<f32>) -> Source {
		let total_frames = samples.len() / channels;
		Source { rate, channels, total_frames, offset: 0, whole: true, exact_total: true, samples }
	}

	#[doc(hidden)]
	pub fn frames(&self) -> usize {
		self.total_frames
	}

	pub fn stored_frames(&self) -> usize {
		self.samples.len() / self.channels
	}

	pub fn bytes(&self) -> u64 {
		(self.samples.len() * std::mem::size_of::<f32>()) as u64
	}

	/// Its length in seconds: a Sound's TimeLength
	pub fn seconds(&self) -> f64 {
		self.total_frames as f64 / self.rate as f64
	}

	/// Whether this source holds every frame needed for `window` (`None` asks for the whole asset).
	pub fn covers(&self, window: Option<(usize, usize)>) -> bool {
		if self.whole {
			return true;
		}
		let Some((start, end)) = window else {
			return false;
		};
		if start >= self.total_frames && self.exact_total {
			return true;
		}
		start >= self.offset && end <= self.offset + self.stored_frames() && end <= self.total_frames
	}

	/// Mono Catmull-Rom sample at fractional frame `position`, bit-identical to the two-channel form.
	#[inline(always)]
	fn at_mono(&self, position: f64) -> f32 {
		sample_mono_checked(&self.samples, self.total_frames, self.offset, position)
	}

	/// Stereo Catmull-Rom `(left, right)` at fractional frame `position`.
	#[inline(always)]
	fn at_stereo(&self, position: f64) -> (f32, f32) {
		sample_stereo_checked(&self.samples, self.total_frames, self.offset, position)
	}
}

/// A span as the mix plays it: its asset, the frames of the mix it covers (its natural end applied) and
/// the asset's played and looped parts.
#[doc(hidden)]
pub struct Voice<'a> {
	#[doc(hidden)]
	pub span: &'a Span,
	#[doc(hidden)]
	pub source: &'a Source,
	#[doc(hidden)]
	pub from: usize,
	#[doc(hidden)]
	pub to: usize,
	/// The part played, the part looped (seconds of the asset)
	#[doc(hidden)]
	pub end: f64,
	#[doc(hidden)]
	pub loop_start: f64,
	#[doc(hidden)]
	pub loop_end: f64,
	/// Where it plays from at `span.from`
	#[doc(hidden)]
	pub position: f64,
	/// A spatial voice's gains ([`envelopes`]): None plays it flat
	#[doc(hidden)]
	pub envelope: Option<&'a [Point]>,
	/// A moving placed voice's Doppler drift ([`drifts`]): None plays it where its rows put it
	#[doc(hidden)]
	pub drift: Option<&'a [DriftPoint]>,
}

impl<'a> Voice<'a> {
	/// As r-engine's playhead goes (its world/sound.rs `window` and `heard`): the played part is the playback
	/// region held to the asset, the looped part the loop region within it; a position before the played
	/// part plays from its start; a looped voice past the loop's end goes round, the time past it kept; one
	/// not looped is heard to the end of the played part.
	#[doc(hidden)]
	pub fn new(span: &'a Span, source: &'a Source, clip: &Clip) -> Voice<'a> {
		let length = source.seconds();
		let play = &span.play;
		let (start, end) = match play.playback_region {
			Some((min, max)) if max > min => (min.max(0.0).min(length), max.min(length)),
			_ => (0.0, length),
		};
		let (loop_start, loop_end) = match play.loop_region {
			Some((min, max)) if max > min && max.min(end) > min.max(start) => (min.max(start), max.min(end)),
			_ => (start, end),
		};
		let position = play.position.max(start);
		let from = clip.frame_at(span.from);
		let mut to = clip.frame_at(span.to);
		// a voice not looped is over once its playhead reaches the played part's end
		if !(play.looped && loop_end > loop_start) {
			let over = if position >= end {
				span.from
			} else if play.speed > 0.0 {
				span.from + (end - position) / play.speed
			} else {
				f64::INFINITY
			};
			to = to.min(clip.frame_at(over));
		}
		Voice { span, source, from, to, end, loop_start, loop_end, position, envelope: None, drift: None }
	}

	/// Adds its frames `first..` of the mix into `block` (stereo, interleaved; frame `first` at the start).
	#[doc(hidden)]
	pub fn mix(&self, block: &mut [f32], first: usize, clip: &Clip) {
		let play = &self.span.play;
		if play.speed <= 0.0 || play.gain <= 0.0 {
			return;
		}
		let start = self.from.max(first);
		let end = self.to.min(first + block.len() / 2);
		if start >= end {
			return;
		}
		let looped = play.looped && self.loop_end > self.loop_start;
		let out = &mut block[(start - first) * 2..(end - first) * 2];
		if let Some(envelope) = self.envelope.filter(|envelope| !envelope.is_empty() && (play.spatial.is_some() || play.ears)) {
			match (self.source.channels == 1, looped) {
				(true, false) => self.mix_spatial::<true, false>(out, start, clip, envelope),
				(true, true) => self.mix_spatial::<true, true>(out, start, clip, envelope),
				(false, false) => self.mix_spatial::<false, false>(out, start, clip, envelope),
				(false, true) => self.mix_spatial::<false, true>(out, start, clip, envelope),
			}
			return;
		}
		match (self.source.channels == 1, looped) {
			(true, false) => self.mix_loop::<true, false>(out, start, clip),
			(true, true) => self.mix_loop::<true, true>(out, start, clip),
			(false, false) => self.mix_loop::<false, false>(out, start, clip),
			(false, true) => self.mix_loop::<false, true>(out, start, clip),
		}
	}
}

/// Chunk size (frames) for interior bounds checks and SIMD mixing.
const MIX_CHUNK: usize = 256;

/// How a chunk's playhead wraps around `[loop_start, loop_end)`:
/// - `wrapped == false`: no frame in the chunk reaches `loop_end` (unlooped or loop pass 0).
/// - `wrapped == true`: every frame in the chunk has `at >= loop_end`, and sequentially subtracting
///   `peels[..count]` (exact power-of-2 multiples of `loop_len` satisfying Sterbenz's Lemma `p <= d < 2*p`)
///   leaves `0 <= d < loop_len`, bit-identical to `(at - loop_end) % loop_len`.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct LoopWrap {
	#[doc(hidden)]
	pub wrapped: bool,
	#[doc(hidden)]
	pub peels: [f64; 8],
	#[doc(hidden)]
	pub count: usize,
}

impl LoopWrap {
	#[doc(hidden)]
	pub const NONE: LoopWrap = LoopWrap { wrapped: false, peels: [0.0; 8], count: 0 };
}

/// How an interior chunk computes per-frame ear gains.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub enum GainMode {
	/// Each ear's gains by channel
	Const { left: [f32; 2], right: [f32; 2] },
	/// The same, moving by `dl` and `dr` over `dt` seconds from `pt_time`
	Ramp { pt_time: f64, dt: f64, pt_left: [f32; 2], dl: [f32; 2], pt_right: [f32; 2], dr: [f32; 2] },
}

impl GainMode {
	#[inline(always)]
	fn at(&self, time: f64) -> ([f32; 2], [f32; 2]) {
		match *self {
			GainMode::Const { left, right } => (left, right),
			GainMode::Ramp { pt_time, dt, pt_left, dl, pt_right, dr } => {
				let f = (((time - pt_time) / dt) as f32).min(1.0);
				([pt_left[0] + dl[0] * f, pt_left[1] + dl[1] * f], [pt_right[0] + dr[0] * f, pt_right[1] + dr[1] * f])
			}
		}
	}
}

/// Adds a source frame at `gain` into `out`, each ear by its gains.
#[inline(always)]
fn add_mono(out: &mut [f32; 2], sample: f32, gain: f32, left: [f32; 2], right: [f32; 2]) {
	let sample = sample * gain;
	out[0] += sample * left[0];
	out[1] += sample * right[0];
}

/// [`add_mono`] for a frame of two channels.
#[inline(always)]
fn add_stereo(out: &mut [f32; 2], (l, r): (f32, f32), gain: f32, left: [f32; 2], right: [f32; 2]) {
	let (l, r) = (l * gain, r * gain);
	out[0] += l * left[0] + r * left[1];
	out[1] += l * right[0] + r * right[1];
}

/// Parameters shared by the interior SIMD and scalar chunk mixers.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct ChunkParams {
	#[doc(hidden)]
	pub clip_start: f64,
	#[doc(hidden)]
	pub clip_speed: f64,
	#[doc(hidden)]
	pub span_from: f64,
	#[doc(hidden)]
	pub position: f64,
	#[doc(hidden)]
	pub play_speed: f64,
	#[doc(hidden)]
	pub rate: f64,
	#[doc(hidden)]
	pub loop_start: f64,
	#[doc(hidden)]
	pub loop_end: f64,
	#[doc(hidden)]
	pub gain: f32,
	#[doc(hidden)]
	pub offset: usize,
	#[doc(hidden)]
	pub total_frames: usize,
	#[doc(hidden)]
	pub drift: Option<DriftPoint>,
	#[doc(hidden)]
	pub wrap: LoopWrap,
	#[doc(hidden)]
	pub gain_mode: GainMode,
}

/// Smallest frame `f` in `lo..=hi` with `clip.time(f) >= target` (exact, verified by `clip.time`).
#[inline]
fn first_frame_at_or_after(clip: &Clip, target: f64, lo: usize, hi: usize) -> usize {
	if target == f64::INFINITY {
		return hi;
	}
	if target == f64::NEG_INFINITY || !target.is_finite() {
		return lo;
	}
	let raw = ((target - clip.start) * RATE as f64 / clip.speed).floor();
	let mut est = if !raw.is_finite() || raw <= lo as f64 {
		lo
	} else if raw >= hi as f64 {
		hi
	} else {
		(raw as usize).clamp(lo, hi)
	};
	for _ in 0..8 {
		if est > lo && clip.time(est - 1) >= target {
			est -= 1;
		} else if est < hi && clip.time(est) < target {
			est += 1;
		} else {
			return est;
		}
	}
	let (mut a, mut b) = (lo, hi);
	while a < b {
		let m = a + (b - a) / 2;
		if clip.time(m) < target {
			a = m + 1;
		} else {
			b = m;
		}
	}
	a
}

/// Smallest frame `f` in `lo..=hi` with `clip.time(f) > target` (exact, verified by `clip.time`).
#[inline]
fn first_frame_strictly_after(clip: &Clip, target: f64, lo: usize, hi: usize) -> usize {
	if target == f64::INFINITY {
		return hi;
	}
	if target == f64::NEG_INFINITY || !target.is_finite() {
		return lo;
	}
	let raw = ((target - clip.start) * RATE as f64 / clip.speed).floor();
	let mut est = if !raw.is_finite() || raw <= lo as f64 {
		lo
	} else if raw >= hi as f64 {
		hi
	} else {
		(raw as usize).clamp(lo, hi)
	};
	for _ in 0..8 {
		if est > lo && clip.time(est - 1) > target {
			est -= 1;
		} else if est < hi && clip.time(est) <= target {
			est += 1;
		} else {
			return est;
		}
	}
	let (mut a, mut b) = (lo, hi);
	while a < b {
		let m = a + (b - a) / 2;
		if clip.time(m) <= target {
			a = m + 1;
		} else {
			b = m;
		}
	}
	a
}

/// Proves a uniform loop-wrap mode over `[at_lo, at_hi]` using Sterbenz's Lemma so every frame in the chunk
/// evaluates `loop_start + (at - loop_end) % loop_len` bit-identically with pure subtractions.
/// Returns `None` if the chunk straddles a loop seam or exceeds 8 peeled power-of-2 bits.
#[inline]
fn plan_chunk_wrap(at_lo: f64, at_hi: f64, loop_start: f64, loop_end: f64, loop_len: f64) -> Option<(LoopWrap, f64, f64)> {
	if !(at_lo.is_finite() && at_hi.is_finite() && at_lo <= at_hi && loop_start.is_finite() && loop_end.is_finite() && loop_len > 0.0 && loop_len.is_finite()) {
		return None;
	}
	if at_hi < loop_end {
		return Some((LoopWrap::NONE, at_lo, at_hi));
	}
	if at_lo < loop_end {
		return None;
	}
	let mut lo = at_lo - loop_end;
	let mut hi = at_hi - loop_end;
	if !lo.is_finite() || !hi.is_finite() {
		return None;
	}
	let mut peels = [0.0f64; 8];
	let mut count = 0usize;
	while hi >= loop_len {
		if count == peels.len() || lo < loop_len {
			return None;
		}
		let mut p = loop_len;
		loop {
			let next = p + p;
			if next.is_finite() && next <= lo {
				p = next;
			} else {
				break;
			}
		}
		let twice = p + p;
		if !twice.is_finite() || hi >= twice {
			return None;
		}
		peels[count] = p;
		count += 1;
		lo -= p;
		hi -= p;
	}
	if lo >= 0.0 && hi < loop_len {
		Some((LoopWrap { wrapped: true, peels, count }, loop_start + lo, loop_start + hi))
	} else {
		None
	}
}

/// Portable bit-identical, bounds-checked chunk mixer (used on non-AVX2 targets, for SIMD tails,
/// and as the per-4-frame fallback whenever any SIMD lane indexes outside `samples`).
#[inline]
#[doc(hidden)]
pub fn mix_chunk_interior_scalar<const MONO: bool>(samples: &[f32], out: &mut [f32], start_frame: usize, params: &ChunkParams) {
	let rate_inv = RATE as f64;
	for (i, dst) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
		let frame = start_frame.wrapping_add(i);
		let time = params.clip_start + frame as f64 * params.clip_speed / rate_inv;
		let mut at = params.position + (time - params.span_from) * params.play_speed;
		if let Some(dp) = params.drift {
			at += dp.drift + dp.rate * (time - dp.time);
		}
		if params.wrap.wrapped {
			let mut d = at - params.loop_end;
			for &p in &params.wrap.peels[..params.wrap.count] {
				d -= p;
			}
			at = params.loop_start + d;
		}
		let pos = at * params.rate;
		let (left, right) = params.gain_mode.at(time);
		if MONO {
			add_mono(dst, sample_mono_checked(samples, params.total_frames, params.offset, pos), params.gain, left, right);
		} else {
			add_stereo(dst, sample_stereo_checked(samples, params.total_frames, params.offset, pos), params.gain, left, right);
		}
	}
}

#[cfg(target_arch = "x86_64")]
#[cold]
#[inline(never)]
fn mix_chunk_interior_scalar_cold<const MONO: bool>(samples: &[f32], out: &mut [f32], start_frame: usize, params: &ChunkParams) {
	mix_chunk_interior_scalar::<MONO>(samples, out, start_frame, params);
}

#[cfg(target_arch = "x86_64")]
#[doc(hidden)]
pub mod simd {
	use std::arch::x86_64::*;

	use super::{ChunkParams, GainMode, RATE, mix_chunk_interior_scalar, mix_chunk_interior_scalar_cold};

	#[target_feature(enable = "avx2")]
	#[inline]
	fn transpose4_ps(r0: __m128, r1: __m128, r2: __m128, r3: __m128) -> (__m128, __m128, __m128, __m128) {
		let t0 = _mm_unpacklo_ps(r0, r1);
		let t1 = _mm_unpacklo_ps(r2, r3);
		let t2 = _mm_unpackhi_ps(r0, r1);
		let t3 = _mm_unpackhi_ps(r2, r3);
		(_mm_movelh_ps(t0, t1), _mm_movehl_ps(t1, t0), _mm_movelh_ps(t2, t3), _mm_movehl_ps(t3, t2))
	}

	/// Bit-identical 4-wide IEEE-754 Catmull-Rom matching scalar Rust's exact evaluation order (no FMA).
	#[target_feature(enable = "avx2")]
	#[inline]
	fn catmull_rom_x4(t: __m128, p0: __m128, p1: __m128, p2: __m128, p3: __m128) -> __m128 {
		let c05 = _mm_set1_ps(0.5);
		let c2 = _mm_set1_ps(2.0);
		let c3 = _mm_set1_ps(3.0);
		let c4 = _mm_set1_ps(4.0);
		let c5 = _mm_set1_ps(5.0);
		// 3.0 * (p1 - p2) + p3 - p0
		let inner1 = _mm_sub_ps(_mm_add_ps(_mm_mul_ps(c3, _mm_sub_ps(p1, p2)), p3), p0);
		// 2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + t * inner1
		let a = _mm_sub_ps(_mm_mul_ps(c2, p0), _mm_mul_ps(c5, p1));
		let b = _mm_sub_ps(_mm_add_ps(a, _mm_mul_ps(c4, p2)), p3);
		let inner2 = _mm_add_ps(b, _mm_mul_ps(t, inner1));
		// p2 - p0 + t * inner2
		let inner3 = _mm_add_ps(_mm_sub_ps(p2, p0), _mm_mul_ps(t, inner2));
		// p1 + (0.5 * t) * inner3
		_mm_add_ps(p1, _mm_mul_ps(_mm_mul_ps(c05, t), inner3))
	}

	/// # Safety
	/// Caller must ensure the CPU supports AVX2 (`is_x86_feature_detected!("avx2")`).
	/// All sample loads and output stores are bounds-checked in-band before any pointer access.
	#[target_feature(enable = "avx2")]
	unsafe fn kernel<const MONO: bool, const RAMP: bool, const HAS_DRIFT: bool, const WRAPPED: bool>(
		samples: &[f32],
		out: &mut [f32],
		start_frame: usize,
		params: &ChunkParams,
	) {
		let out_len = out.len();
		let frames = out_len / 2;
		let simd_frames = frames & !3;
		assert!(simd_frames * 2 <= out_len);

		// Compute the exact unsigned upper bound `max_base` on `base = floor(pos) - (offset + 1)`:
		// - memory safety: `base + 4 <= samples.len()` (mono) or `base * 2 + 8 <= samples.len()` (stereo)
		// - interior Catmull-Rom match: `floor(pos) + 2 < total_frames`, i.e., `base <= total_frames - 4 - offset`
		// - i32 non-wrapping invariant: `1 <= min_idx <= i32::MAX` and `min_idx + max_base <= i32::MAX`, so for
		//   every `idx: i32` (including `i32::MIN` returned by `_mm256_cvttpd_epi32` on NaN/±inf/out-of-range),
		//   `(idx as u32).wrapping_sub(min_idx as u32) <= max_base` iff `min_idx <= idx <= min_idx + max_base`.
		let samples_max_base = if MONO {
			samples.len().checked_sub(4)
		} else {
			samples.len().checked_sub(8).map(|n| n / 2)
		};
		let min_idx = params.offset.checked_add(1).filter(|&v| v <= i32::MAX as usize);
		let total_max_base = params.total_frames.checked_sub(4).and_then(|n| n.checked_sub(params.offset));
		let Some(((samples_max_base, min_idx), total_max_base)) = samples_max_base.zip(min_idx).zip(total_max_base) else {
			mix_chunk_interior_scalar::<MONO>(samples, out, start_frame, params);
			return;
		};
		if simd_frames == 0 || start_frame.checked_add(frames).is_none_or(|e| e > (1usize << 53)) {
			mix_chunk_interior_scalar::<MONO>(samples, out, start_frame, params);
			return;
		}
		let max_base_usize = samples_max_base.min(total_max_base).min(i32::MAX as usize - min_idx);
		let max_base_u32 = max_base_usize as u32;
		debug_assert!(if MONO { max_base_usize + 4 <= samples.len() } else { max_base_usize * 2 + 8 <= samples.len() });

		let v_clip_start = _mm256_set1_pd(params.clip_start);
		let v_clip_speed = _mm256_set1_pd(params.clip_speed);
		let v_rate_mix = _mm256_set1_pd(RATE as f64);
		let v_span_from = _mm256_set1_pd(params.span_from);
		let v_position = _mm256_set1_pd(params.position);
		let v_play_speed = _mm256_set1_pd(params.play_speed);
		let v_src_rate = _mm256_set1_pd(params.rate);
		let v_four = _mm256_set1_pd(4.0);
		let v_min_idx = _mm_set1_epi32(min_idx as i32);
		let v_max_base = _mm_set1_epi32(max_base_u32 as i32);
		let v_gain = _mm_set1_ps(params.gain);

		let (v_drift_time, v_drift_val, v_drift_rate) = if HAS_DRIFT {
			let dp = params.drift.unwrap();
			(_mm256_set1_pd(dp.time), _mm256_set1_pd(dp.drift), _mm256_set1_pd(dp.rate))
		} else {
			(_mm256_setzero_pd(), _mm256_setzero_pd(), _mm256_setzero_pd())
		};

		let (v_loop_start, v_loop_end) = if WRAPPED {
			(_mm256_set1_pd(params.loop_start), _mm256_set1_pd(params.loop_end))
		} else {
			(_mm256_setzero_pd(), _mm256_setzero_pd())
		};
		let mut v_peels = [_mm256_setzero_pd(); 8];
		let peel_count = if WRAPPED {
			for (dst, &peel) in v_peels.iter_mut().zip(&params.wrap.peels[..params.wrap.count]) {
				*dst = _mm256_set1_pd(peel);
			}
			params.wrap.count
		} else {
			0
		};

		// each ear's gain for each channel, and how far it goes over a ramp
		let (pt_time, dt, pt_left, dl, pt_right, dr) = match params.gain_mode {
			GainMode::Const { left, right } => (0.0, 1.0, left, [0.0; 2], right, [0.0; 2]),
			GainMode::Ramp { pt_time, dt, pt_left, dl, pt_right, dr } => (pt_time, dt, pt_left, dl, pt_right, dr),
		};
		let (v_pt_time, v_dt_seg, v_one) = (_mm256_set1_pd(pt_time), _mm256_set1_pd(dt), _mm_set1_ps(1.0));
		let (v_left0, v_left1) = (_mm_set1_ps(pt_left[0]), _mm_set1_ps(pt_left[1]));
		let (v_right0, v_right1) = (_mm_set1_ps(pt_right[0]), _mm_set1_ps(pt_right[1]));
		let (v_dl0, v_dl1) = (_mm_set1_ps(dl[0]), _mm_set1_ps(dl[1]));
		let (v_dr0, v_dr1) = (_mm_set1_ps(dr[0]), _mm_set1_ps(dr[1]));

		let s_ptr = samples.as_ptr();
		let mut v_frame = _mm256_setr_pd(
			start_frame as f64,
			(start_frame + 1) as f64,
			(start_frame + 2) as f64,
			(start_frame + 3) as f64,
		);
		let out_base = out.as_ptr() as usize;
		let mut oob_quad: Option<usize> = None;
		{
			// Explicit slice chunking proves every 4-frame (8-f32) SIMD store stays inside `out`.
			let (out_quads, _) = out.as_chunks_mut::<8>();
			debug_assert_eq!(out_quads.len() * 4, simd_frames);
			debug_assert!(out_quads.len() * 8 <= out_len);
			for dst_quad in out_quads {
				let v_time = _mm256_add_pd(v_clip_start, _mm256_div_pd(_mm256_mul_pd(v_frame, v_clip_speed), v_rate_mix));
				let mut v_at = _mm256_add_pd(v_position, _mm256_mul_pd(_mm256_sub_pd(v_time, v_span_from), v_play_speed));
				if HAS_DRIFT {
					let v_d = _mm256_add_pd(v_drift_val, _mm256_mul_pd(v_drift_rate, _mm256_sub_pd(v_time, v_drift_time)));
					v_at = _mm256_add_pd(v_at, v_d);
				}
				if WRAPPED {
					let mut v_rem = _mm256_sub_pd(v_at, v_loop_end);
					for v_peel in &v_peels[..peel_count] {
						v_rem = _mm256_sub_pd(v_rem, *v_peel);
					}
					v_at = _mm256_add_pd(v_loop_start, v_rem);
				}
				let v_pos = _mm256_mul_pd(v_at, v_src_rate);
				let v_whole = _mm256_floor_pd(v_pos);
				let v_t = _mm256_cvtpd_ps(_mm256_sub_pd(v_pos, v_whole));
				let v_base = _mm_sub_epi32(_mm256_cvttpd_epi32(v_whole), v_min_idx);
				// Guard all 4 lanes as unsigned u32 against `max_base_u32`:
				// `min_u32(v_base, v_max_base) == v_base` iff every lane satisfies `0 <= b_k <= max_base_u32`
				// (catches NaN, ±inf, out-of-i32, negative indices, and upper-bound overflows in one vector check).
				// Break out to the cold scalar tail outside the loop so no call clobbers YMM registers on the hot path.
				let v_oob = _mm_xor_si128(v_base, _mm_min_epu32(v_base, v_max_base));
				if _mm_testz_si128(v_oob, v_oob) == 0 {
					oob_quad = Some((dst_quad.as_ptr() as usize - out_base) / std::mem::size_of::<[f32; 8]>());
					break;
				}
				let b0 = _mm_cvtsi128_si32(v_base) as u32 as usize;
				let b1 = _mm_extract_epi32::<1>(v_base) as u32 as usize;
				let b2 = _mm_extract_epi32::<2>(v_base) as u32 as usize;
				let b3 = _mm_extract_epi32::<3>(v_base) as u32 as usize;
				debug_assert!(if MONO { b0.max(b1).max(b2).max(b3) + 4 <= samples.len() } else { b0.max(b1).max(b2).max(b3) * 2 + 8 <= samples.len() });

				let (g_left0, g_left1, g_right0, g_right1) = if RAMP {
					let v_f = _mm_min_ps(_mm256_cvtpd_ps(_mm256_div_pd(_mm256_sub_pd(v_time, v_pt_time), v_dt_seg)), v_one);
					(
						_mm_add_ps(v_left0, _mm_mul_ps(v_dl0, v_f)),
						_mm_add_ps(v_left1, _mm_mul_ps(v_dl1, v_f)),
						_mm_add_ps(v_right0, _mm_mul_ps(v_dr0, v_f)),
						_mm_add_ps(v_right1, _mm_mul_ps(v_dr1, v_f)),
					)
				} else {
					(v_left0, v_left1, v_right0, v_right1)
				};
				let (ls, rs) = if MONO {
					// Safety: `v_oob == 0` proved every `b_k <= max_base_usize <= samples.len() - 4`.
					let (r0, r1, r2, r3) = unsafe {
						(
							_mm_loadu_ps(s_ptr.add(b0)),
							_mm_loadu_ps(s_ptr.add(b1)),
							_mm_loadu_ps(s_ptr.add(b2)),
							_mm_loadu_ps(s_ptr.add(b3)),
						)
					};
					let (p0, p1, p2, p3) = transpose4_ps(r0, r1, r2, r3);
					let v_sample = _mm_mul_ps(catmull_rom_x4(v_t, p0, p1, p2, p3), v_gain);
					(_mm_mul_ps(v_sample, g_left0), _mm_mul_ps(v_sample, g_right0))
				} else {
					// Safety: `v_oob == 0` proved every `b_k <= max_base_usize <= (samples.len() - 8) / 2`,
					// so `b_k * 2 + 8 <= samples.len()`.
					let (l0, r0, l1, r1, l2, r2, l3, r3) = unsafe {
						let a0 = _mm_loadu_ps(s_ptr.add(b0 * 2));
						let a1 = _mm_loadu_ps(s_ptr.add(b0 * 2 + 4));
						let c0 = _mm_loadu_ps(s_ptr.add(b1 * 2));
						let c1 = _mm_loadu_ps(s_ptr.add(b1 * 2 + 4));
						let d0 = _mm_loadu_ps(s_ptr.add(b2 * 2));
						let d1 = _mm_loadu_ps(s_ptr.add(b2 * 2 + 4));
						let e0 = _mm_loadu_ps(s_ptr.add(b3 * 2));
						let e1 = _mm_loadu_ps(s_ptr.add(b3 * 2 + 4));
						(
							_mm_shuffle_ps::<0x88>(a0, a1),
							_mm_shuffle_ps::<0xDD>(a0, a1),
							_mm_shuffle_ps::<0x88>(c0, c1),
							_mm_shuffle_ps::<0xDD>(c0, c1),
							_mm_shuffle_ps::<0x88>(d0, d1),
							_mm_shuffle_ps::<0xDD>(d0, d1),
							_mm_shuffle_ps::<0x88>(e0, e1),
							_mm_shuffle_ps::<0xDD>(e0, e1),
						)
					};
					let (lp0, lp1, lp2, lp3) = transpose4_ps(l0, l1, l2, l3);
					let (rp0, rp1, rp2, rp3) = transpose4_ps(r0, r1, r2, r3);
					let v_l = _mm_mul_ps(catmull_rom_x4(v_t, lp0, lp1, lp2, lp3), v_gain);
					let v_r = _mm_mul_ps(catmull_rom_x4(v_t, rp0, rp1, rp2, rp3), v_gain);
					(
						_mm_add_ps(_mm_mul_ps(v_l, g_left0), _mm_mul_ps(v_r, g_left1)),
						_mm_add_ps(_mm_mul_ps(v_l, g_right0), _mm_mul_ps(v_r, g_right1)),
					)
				};
				let (v_lo, v_hi) = (_mm_unpacklo_ps(ls, rs), _mm_unpackhi_ps(ls, rs));

				// Safety: `dst_quad` is `&mut [f32; 8]`, so `[0..4]` and `[4..8]` are strictly inside `out`.
				unsafe {
					let dst0 = dst_quad.as_mut_ptr();
					let dst1 = dst0.add(4);
					_mm_storeu_ps(dst0, _mm_add_ps(_mm_loadu_ps(dst0), v_lo));
					_mm_storeu_ps(dst1, _mm_add_ps(_mm_loadu_ps(dst1), v_hi));
				}
				v_frame = _mm256_add_pd(v_frame, v_four);
			}
		}
		let done_frames = oob_quad.map_or(simd_frames, |q| q * 4);
		if done_frames * 2 < out_len {
			mix_chunk_interior_scalar_cold::<MONO>(samples, &mut out[done_frames * 2..], start_frame + done_frames, params);
		}
	}

	/// Dispatches to the monomorphized AVX2 kernel matching `params`.
	///
	/// # Safety
	/// Caller must ensure the CPU supports AVX2 (`is_x86_feature_detected!("avx2")`).
	#[inline]
	#[doc(hidden)]
	pub unsafe fn mix_chunk_interior_avx2<const MONO: bool>(samples: &[f32], out: &mut [f32], start_frame: usize, params: &ChunkParams) {
		let has_drift = params.drift.is_some();
		let wrapped = params.wrap.wrapped;
		unsafe {
			match (matches!(params.gain_mode, GainMode::Ramp { .. }), has_drift, wrapped) {
				(false, false, false) => kernel::<MONO, false, false, false>(samples, out, start_frame, params),
				(false, false, true) => kernel::<MONO, false, false, true>(samples, out, start_frame, params),
				(false, true, false) => kernel::<MONO, false, true, false>(samples, out, start_frame, params),
				(false, true, true) => kernel::<MONO, false, true, true>(samples, out, start_frame, params),
				(true, false, false) => kernel::<MONO, true, false, false>(samples, out, start_frame, params),
				(true, false, true) => kernel::<MONO, true, false, true>(samples, out, start_frame, params),
				(true, true, false) => kernel::<MONO, true, true, false>(samples, out, start_frame, params),
				(true, true, true) => kernel::<MONO, true, true, true>(samples, out, start_frame, params),
			}
		}
	}
}

/// Per-segment mixing configuration passed to [`Voice::mix_segment`].
#[derive(Clone, Copy)]
struct SegmentConfig {
	gain: f32,
	drift: Option<DriftPoint>,
	gain_mode: GainMode,
	use_avx2: bool,
	bounds: Option<(f64, f64)>,
}

impl<'a> Voice<'a> {
	/// Interior source frame index bounds `[min_idx, max_idx]` where 4-tap Catmull-Rom never touches
	/// out-of-bounds silence and indices fit in `i32`.
	#[inline]
	fn interior_bounds(&self) -> Option<(f64, f64)> {
		if self.source.channels == 0 {
			return None;
		}
		let total = self.source.total_frames;
		let offset = self.source.offset;
		let stored = self.source.samples.len() / self.source.channels;
		let min_idx = offset.checked_add(1)?;
		let max_total = total.checked_sub(3)?;
		let max_stored = offset.checked_add(stored)?.checked_sub(3)?;
		let max_idx = max_total.min(max_stored).min(i32::MAX as usize - 2);
		(min_idx <= max_idx).then_some((min_idx as f64, max_idx as f64))
	}

	/// Mixes a segment `seg_start..seg_end` with constant `cfg.drift` and `cfg.gain_mode` in `MIX_CHUNK` slices,
	/// using the AVX2/scalar interior kernel whenever proven inside `samples` and falling back to exact
	/// scalar only on boundary/seam chunks. Returns `true` if a non-looped voice hit `at >= self.end`.
	fn mix_segment<const MONO: bool, const LOOPED: bool>(&self, out: &mut [f32], seg_start: usize, clip: &Clip, cfg: SegmentConfig) -> bool {
		let play = &self.span.play;
		let rate = self.source.rate as f64;
		let loop_len = self.loop_end - self.loop_start;
		let total_frames = out.len() / 2;
		let mut done = 0usize;
		while done < total_frames {
			let n = MIX_CHUNK.min(total_frames - done);
			let f0 = seg_start + done;
			let f1 = f0 + n - 1;
			let chunk_out = &mut out[done * 2..(done + n) * 2];

			let mut fast_params: Option<ChunkParams> = None;
			if n >= 4
				&& rate > 0.0
				&& rate.is_finite()
				&& play.speed > 0.0
				&& play.speed.is_finite()
				&& f0.checked_add(n).is_some_and(|e| e <= (1usize << 53))
				&& let Some((min_idx, max_idx)) = cfg.bounds
			{
				let t0 = clip.time(f0);
				let t1 = clip.time(f1);
				let mut at_lo = self.position + (t0 - self.span.from) * play.speed;
				let mut at_hi = self.position + (t1 - self.span.from) * play.speed;
				let mut drift_ok = true;
				if let Some(dp) = cfg.drift {
					let d0 = dp.drift + dp.rate * (t0 - dp.time);
					let d1 = dp.drift + dp.rate * (t1 - dp.time);
					if dp.time.is_finite() && dp.drift.is_finite() && dp.rate.is_finite() && d0.is_finite() && d1.is_finite() {
						at_lo += d0.min(d1);
						at_hi += d0.max(d1);
					} else {
						drift_ok = false;
					}
				}
				let planned = if !drift_ok {
					None
				} else if LOOPED {
					plan_chunk_wrap(at_lo, at_hi, self.loop_start, self.loop_end, loop_len)
				} else if at_lo.is_finite() && at_hi.is_finite() && at_lo <= at_hi && at_hi < self.end {
					Some((LoopWrap::NONE, at_lo, at_hi))
				} else {
					None
				};
				if let Some((wrap, fin_lo, fin_hi)) = planned {
					let pos_lo = fin_lo * rate;
					let pos_hi = fin_hi * rate;
					if pos_lo.is_finite() && pos_hi.is_finite() && pos_lo.floor() >= min_idx && pos_hi.floor() <= max_idx {
						fast_params = Some(ChunkParams {
							clip_start: clip.start,
							clip_speed: clip.speed,
							span_from: self.span.from,
							position: self.position,
							play_speed: play.speed,
							rate,
							loop_start: self.loop_start,
							loop_end: self.loop_end,
							gain: cfg.gain,
							offset: self.source.offset,
							total_frames: self.source.total_frames,
							drift: cfg.drift,
							wrap,
							gain_mode: cfg.gain_mode,
						});
					}
				}
			}

			if let Some(params) = fast_params {
				#[cfg(target_arch = "x86_64")]
				if cfg.use_avx2 {
					// Safety: `cfg.use_avx2` verified AVX2 support; `mix_chunk_interior_avx2` bounds-checks
					// every sample load and output store in-band.
					unsafe { simd::mix_chunk_interior_avx2::<MONO>(&self.source.samples, chunk_out, f0, &params) };
					done += n;
					continue;
				}
				#[cfg(not(target_arch = "x86_64"))]
				let _ = cfg.use_avx2;
				mix_chunk_interior_scalar::<MONO>(&self.source.samples, chunk_out, f0, &params);
				done += n;
				continue;
			}

			// Exact scalar fallback for short tails, loop seams, asset boundaries, or natural end
			for (i, dst) in chunk_out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
				let frame = f0 + i;
				let time = clip.time(frame);
				let mut at = self.position + (time - self.span.from) * play.speed;
				if let Some(dp) = cfg.drift {
					at += dp.drift + dp.rate * (time - dp.time);
				}
				if LOOPED {
					if at >= self.loop_end {
						at = self.loop_start + (at - self.loop_end) % loop_len;
					}
				} else if at >= self.end {
					return true;
				}
				let (left, right) = cfg.gain_mode.at(time);
				if MONO {
					add_mono(dst, self.source.at_mono(at * rate), cfg.gain, left, right);
				} else {
					add_stereo(dst, self.source.at_stereo(at * rate), cfg.gain, left, right);
				}
			}
			done += n;
		}
		false
	}

	/// [`Voice::mix_loop`] for a spatial voice: each frame's gains from its envelope, which leaves the voice's own gain out.
	fn mix_spatial<const MONO: bool, const LOOPED: bool>(&self, out: &mut [f32], start: usize, clip: &Clip, envelope: &[Point]) {
		if envelope.is_empty() {
			return;
		}
		let play = &self.span.play;
		let gain = play.gain as f32;
		let total_frames = out.len() / 2;
		let end = start + total_frames;
		let drift = self.drift.filter(|d| !d.is_empty());

		if !(clip.speed > 0.0 && clip.speed.is_finite() && clip.start.is_finite() && self.span.from.is_finite() && self.position.is_finite() && play.speed > 0.0 && play.speed.is_finite()) {
			self.mix_spatial_scalar::<MONO, LOOPED>(out, start, clip, envelope);
			return;
		}

		#[cfg(target_arch = "x86_64")]
		let use_avx2 = std::arch::is_x86_feature_detected!("avx2");
		#[cfg(not(target_arch = "x86_64"))]
		let use_avx2 = false;
		let bounds = self.interior_bounds();

		let mut index = envelope.partition_point(|point| point.time <= clip.time(start)).saturating_sub(1);
		let mut moved = drift.map_or(0, |d| d.partition_point(|point| point.time <= clip.time(start)).saturating_sub(1));
		let mut seg_start = start;
		while seg_start < end {
			let time = clip.time(seg_start);
			while index + 1 < envelope.len() && envelope[index + 1].time <= time {
				index += 1;
			}
			let point = envelope[index];
			if point.time.is_nan() {
				self.mix_spatial_scalar_from::<MONO, LOOPED>(&mut out[(seg_start - start) * 2..], seg_start, clip, envelope, index, moved);
				return;
			}
			let (left, right) = point.gains.by_ear::<MONO>();
			let held = GainMode::Const { left, right };
			let (seg_end_env, gain_mode) = match envelope.get(index + 1) {
				Some(&next) if next.time > point.time => {
					if time <= point.time {
						(first_frame_strictly_after(clip, point.time, seg_start, end), held)
					} else {
						let seg_e = first_frame_at_or_after(clip, next.time, seg_start, end);
						// Constant-gain ramp collapses bit-identically when endpoints match and are finite non-negative
						let (to_left, to_right) = next.gains.by_ear::<MONO>();
						let steady = |from: f32, to: f32| from.to_bits() == to.to_bits() && from.is_finite() && !from.is_sign_negative();
						let same_const = (0..2).all(|channel| steady(left[channel], to_left[channel]) && steady(right[channel], to_right[channel]))
							&& point.time.is_finite()
							&& next.time.is_finite()
							&& (next.time - point.time).is_finite();
						if same_const {
							(seg_e, held)
						} else {
							(
								seg_e,
								GainMode::Ramp {
									pt_time: point.time,
									dt: next.time - point.time,
									pt_left: left,
									dl: [to_left[0] - left[0], to_left[1] - left[1]],
									pt_right: right,
									dr: [to_right[0] - right[0], to_right[1] - right[1]],
								},
							)
						}
					}
				}
				Some(&next) => (first_frame_at_or_after(clip, next.time, seg_start, end), held),
				None => (end, held),
			};

			let (seg_end_drift, drift_seg) = match drift {
				Some(d) => {
					while moved + 1 < d.len() && d[moved + 1].time <= time {
						moved += 1;
					}
					let dp = d[moved];
					if dp.time.is_nan() {
						self.mix_spatial_scalar_from::<MONO, LOOPED>(&mut out[(seg_start - start) * 2..], seg_start, clip, envelope, index, moved);
						return;
					}
					let next_end = match d.get(moved + 1) {
						Some(next) => first_frame_at_or_after(clip, next.time, seg_start, end),
						None => end,
					};
					if time < dp.time {
						(first_frame_at_or_after(clip, dp.time, seg_start, end).min(next_end), None)
					} else {
						(next_end, Some(dp))
					}
				}
				None => (end, None),
			};

			let seg_end = seg_end_env.min(seg_end_drift);
			if seg_end <= seg_start {
				self.mix_spatial_scalar_from::<MONO, LOOPED>(&mut out[(seg_start - start) * 2..], seg_start, clip, envelope, index, moved);
				return;
			}

			// Silent constant-gain segment: adding `finite_sample * +0.0` leaves non-negative-zero accumulators bit-identical.
			if let GainMode::Const { left, right } = gain_mode
				&& left.iter().chain(&right).all(|gain| gain.to_bits() == 0)
				&& gain.is_finite()
				&& gain.abs() <= 1e10
				&& self.source.rate > 0
			{
				let rate = self.source.rate as f64;
				let t0 = clip.time(seg_start);
				let t1 = clip.time(seg_end - 1);
				let mut at_lo = self.position + (t0 - self.span.from) * play.speed;
				let mut at_hi = self.position + (t1 - self.span.from) * play.speed;
				let mut finite_ok = t0.is_finite() && t1.is_finite();
				if let Some(dp) = drift_seg {
					let d0 = dp.drift + dp.rate * (t0 - dp.time);
					let d1 = dp.drift + dp.rate * (t1 - dp.time);
					if dp.time.is_finite() && dp.drift.is_finite() && dp.rate.is_finite() && d0.is_finite() && d1.is_finite() {
						at_lo += d0.min(d1);
						at_hi += d0.max(d1);
					} else {
						finite_ok = false;
					}
				}
				let loop_len = self.loop_end - self.loop_start;
				let loop_ok = !LOOPED
					|| (self.loop_start.is_finite()
						&& self.loop_end.is_finite()
						&& loop_len > 0.0
						&& loop_len.is_finite()
						&& (at_hi - self.loop_end).is_finite()
						&& (self.loop_start * rate).is_finite()
						&& ((self.loop_start + loop_len) * rate).is_finite());
				if finite_ok && loop_ok && at_lo.is_finite() && at_hi.is_finite() && (at_lo * rate).is_finite() && (at_hi * rate).is_finite() {
					if !LOOPED {
						if at_lo >= self.end {
							return;
						}
						if at_hi >= self.end {
							for frame in seg_start..seg_end {
								let t = clip.time(frame);
								let mut at = self.position + (t - self.span.from) * play.speed;
								if let Some(dp) = drift_seg {
									at += dp.drift + dp.rate * (t - dp.time);
								}
								if at >= self.end {
									return;
								}
							}
						}
					}
					seg_start = seg_end;
					continue;
				}
			}

			let seg_out = &mut out[(seg_start - start) * 2..(seg_end - start) * 2];
			if self.mix_segment::<MONO, LOOPED>(seg_out, seg_start, clip, SegmentConfig { gain, drift: drift_seg, gain_mode, use_avx2, bounds }) {
				return;
			}
			seg_start = seg_end;
		}
	}

	/// Scalar fallback for non-finite or non-positive clip/play speeds.
	fn mix_spatial_scalar<const MONO: bool, const LOOPED: bool>(&self, out: &mut [f32], start: usize, clip: &Clip, envelope: &[Point]) {
		if envelope.is_empty() {
			return;
		}
		let index = envelope.partition_point(|point| point.time <= clip.time(start)).saturating_sub(1);
		let moved = self.drift.filter(|d| !d.is_empty()).map_or(0, |drift| drift.partition_point(|point| point.time <= clip.time(start)).saturating_sub(1));
		self.mix_spatial_scalar_from::<MONO, LOOPED>(out, start, clip, envelope, index, moved);
	}

	/// Scalar fallback continuing from explicit `(index, moved)` cursors so mid-stream fallbacks stay bit-identical.
	fn mix_spatial_scalar_from<const MONO: bool, const LOOPED: bool>(
		&self,
		out: &mut [f32],
		start: usize,
		clip: &Clip,
		envelope: &[Point],
		mut index: usize,
		mut moved: usize,
	) {
		let play = &self.span.play;
		let gain = play.gain as f32;
		let rate = self.source.rate as f64;
		let loop_len = self.loop_end - self.loop_start;
		let drift = self.drift.filter(|d| !d.is_empty());
		for (offset, dst) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
			let frame = start + offset;
			let time = clip.time(frame);
			let mut at = self.position + (time - self.span.from) * play.speed;
			if let Some(drift) = drift {
				while moved + 1 < drift.len() && drift[moved + 1].time <= time {
					moved += 1;
				}
				let point = drift[moved];
				if time >= point.time {
					at += point.drift + point.rate * (time - point.time);
				}
			}
			if LOOPED {
				if at >= self.loop_end {
					at = self.loop_start + (at - self.loop_end) % loop_len;
				}
			} else if at >= self.end {
				break;
			}
			while index + 1 < envelope.len() && envelope[index + 1].time <= time {
				index += 1;
			}
			let (left, right) = gains_at::<MONO>(envelope, index, time);
			if MONO {
				add_mono(dst, self.source.at_mono(at * rate), gain, left, right);
			} else {
				add_stereo(dst, self.source.at_stereo(at * rate), gain, left, right);
			}
		}
	}

	/// Specialized per-(mono/stereo, looped/unlooped) inner mix loop, preserving the exact f64
	/// playhead and f32 Catmull-Rom evaluation order so output samples stay bit-identical.
	fn mix_loop<const MONO: bool, const LOOPED: bool>(&self, out: &mut [f32], start: usize, clip: &Clip) {
		let play = &self.span.play;
		let [left, right] = mixer_rules::flat_gains(play.gain, if MONO { Channels::Mono } else { Channels::Stereo }).map(|ear| ear.map(|gain| gain as f32));
		if clip.speed > 0.0 && clip.speed.is_finite() && clip.start.is_finite() && self.span.from.is_finite() && self.position.is_finite() && play.speed > 0.0 && play.speed.is_finite() {
			#[cfg(target_arch = "x86_64")]
			let use_avx2 = std::arch::is_x86_feature_detected!("avx2");
			#[cfg(not(target_arch = "x86_64"))]
			let use_avx2 = false;
			let bounds = self.interior_bounds();
			self.mix_segment::<MONO, LOOPED>(out, start, clip, SegmentConfig { gain: 1.0, drift: None, gain_mode: GainMode::Const { left, right }, use_avx2, bounds });
			return;
		}
		let rate = self.source.rate as f64;
		let loop_len = self.loop_end - self.loop_start;
		for (offset, dst) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
			let frame = start + offset;
			let mut at = self.position + (clip.time(frame) - self.span.from) * play.speed;
			if LOOPED {
				if at >= self.loop_end {
					at = self.loop_start + (at - self.loop_end) % loop_len;
				}
			} else if at >= self.end {
				break;
			}
			if MONO {
				add_mono(dst, self.source.at_mono(at * rate), 1.0, left, right);
			} else {
				add_stereo(dst, self.source.at_stereo(at * rate), 1.0, left, right);
			}
		}
	}
}

/// Mixes `voices` over the clip, handing `sink` each block of interleaved stereo frames, held to [-1, 1];
/// stops with an error once `cancel` is set.
#[doc(hidden)]
pub fn mix(voices: &mut [Voice], clip: &Clip, cancel: &AtomicBool, sink: &mut dyn FnMut(&[f32]) -> Result<()>) -> Result<()> {
	voices.sort_by_key(|voice| voice.from);
	let mut block = vec![0.0f32; BLOCK * 2];
	let (mut next, mut heard) = (0, Vec::new());
	for first in (0..clip.frames).step_by(BLOCK) {
		if cancel.load(Ordering::Relaxed) {
			bail!("cancelled");
		}
		let length = BLOCK.min(clip.frames - first);
		let block = &mut block[..length * 2];
		block.fill(0.0);
		while next < voices.len() && voices[next].from < first + length {
			heard.push(next);
			next += 1;
		}
		heard.retain(|&index| voices[index].to > first);
		for &index in &heard {
			voices[index].mix(block, first, clip);
		}
		for sample in block.iter_mut() {
			*sample = sample.clamp(-1.0, 1.0);
		}
		sink(block)?;
	}
	Ok(())
}

/// The sound track's codec in a file: AAC in an MP4 (and MOV, Matroska), Opus in a WebM.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[doc(hidden)]
pub enum Codec {
	Aac,
	Opus,
}

impl Codec {
	fn name(self) -> &'static str {
		match self {
			Codec::Aac => "AAC",
			Codec::Opus => "Opus",
		}
	}

	/// A video file's, by its extension; None for a file that holds no sound.
	pub fn of(file: &Path) -> Option<Codec> {
		match file.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase).as_deref() {
			Some("mp4" | "m4v" | "mov" | "mkv") => Some(Codec::Aac),
			Some("webm") => Some(Codec::Opus),
			_ => None,
		}
	}
}

/// ffmpeg's muxer for a video file, by its extension.
#[doc(hidden)]
pub fn muxer(file: &Path) -> Result<&'static str> {
	Ok(match file.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase).as_deref() {
		Some("mp4" | "m4v") => "mp4",
		Some("mov") => "mov",
		Some("mkv") => "matroska",
		Some("webm") => "webm",
		_ => bail!("{}: no sound track in this kind of file", file.display()),
	})
}

/// Identification header of an Ogg Vorbis stream's first page.
#[derive(Clone, Copy)]
struct VorbisInfo {
	rate: u32,
	channels: usize,
	last_granule: Option<u64>,
}

/// Parses an Ogg stream's first page for a Vorbis identification header (`\x01vorbis`): its rate,
/// channel count and last granule position.
fn vorbis_info(bytes: &[u8]) -> Option<VorbisInfo> {
	if !bytes.starts_with(b"OggS") || bytes.len() < 27 {
		return None;
	}
	let segments = bytes[26] as usize;
	let body = bytes.get(27 + segments..)?;
	if !body.starts_with(b"\x01vorbis") || body.len() < 16 {
		return None;
	}
	let channels = body[11] as usize;
	let rate = u32::from_le_bytes(body[12..16].try_into().ok()?);
	if channels == 0 || rate == 0 {
		return None;
	}
	Some(VorbisInfo { rate, channels, last_granule: last_granule(bytes) })
}

/// An Ogg stream's last granule position: the frames of a stream starting at 0. Its first
/// logical stream's.
fn last_granule(bytes: &[u8]) -> Option<u64> {
	let mut at = 0usize;
	let (mut serial, mut last) = (None, None);
	while at + 27 <= bytes.len() && &bytes[at..at + 4] == b"OggS" {
		let granule = i64::from_le_bytes(bytes[at + 6..at + 14].try_into().ok()?);
		let stream = u32::from_le_bytes(bytes[at + 14..at + 18].try_into().ok()?);
		let segments = bytes[at + 26] as usize;
		let table = bytes.get(at + 27..at + 27 + segments)?;
		let size: usize = table.iter().map(|&lace| lace as usize).sum();
		if *serial.get_or_insert(stream) == stream && granule >= 0 {
			last = Some(granule as u64);
		}
		at += 27 + segments + size;
	}
	last
}

/// An MPEG audio Layer III frame header: its version bits (3 MPEG-1, 2 MPEG-2, 0 MPEG-2.5), rate,
/// channels, size in bytes and side information's size.
#[derive(Clone, Copy)]
struct Mp3Frame {
	version: u8,
	rate: u32,
	channels: usize,
	size: usize,
	side: usize,
}

impl Mp3Frame {
	fn at(bytes: &[u8], at: usize) -> Option<Mp3Frame> {
		const KBPS: [[u16; 15]; 2] = [[0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320], [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160]];
		let &[sync, flags, rates, mode] = bytes.get(at..at.checked_add(4)?)? else { return None };
		let version = (flags >> 3) & 3;
		let (bitrate, rate_index) = (usize::from(rates >> 4), usize::from((rates >> 2) & 3));
		if sync != 0xFF || flags & 0xE0 != 0xE0 || version == 1 || (flags >> 1) & 3 != 1 || bitrate == 0 || bitrate == 15 || rate_index == 3 {
			return None;
		}
		let mpeg1 = version == 3;
		let rate: u32 = [44_100, 48_000, 32_000][rate_index] >> [2, 0, 1, 0][usize::from(version)];
		let size = if mpeg1 { 144_000 } else { 72_000 } * usize::from(KBPS[usize::from(!mpeg1)][bitrate]) / rate as usize + usize::from((rates >> 1) & 1);
		let mono = mode >> 6 == 3;
		let channels = if mono { 1 } else { 2 };
		let side = match (mpeg1, mono) {
			(true, false) => 32,
			(true, true) | (false, false) => 17,
			(false, true) => 9,
		};
		Some(Mp3Frame { version, rate, channels, size, side })
	}

	fn same_stream(self, next: Mp3Frame) -> bool {
		next.version == self.version && next.rate == self.rate
	}
}

/// Client playback layout of an MP3 stream (r-engine's sound_length.rs `read_mp3`).
#[derive(Clone, Copy)]
struct Mp3Layout {
	rate: u32,
	channels: usize,
	frames: usize,
	silent: usize,
}

/// What a client plays of an MP3 (r-engine's sound_length.rs `read_mp3`, measured on a 0.747 client): every
/// frame after the ID3v2 tags and any junk, with no gapless trims, a first frame that holds a Xing tag
/// left out and one holding an Info or VBRI tag played as silence. None for bytes that are no MP3 r-engine reads.
fn mp3_layout(bytes: &[u8]) -> Option<Mp3Layout> {
	let mut at = 0usize;
	while let Some(&[b'I', b'D', b'3', _, _, flags, a, b, c, d]) = bytes.get(at..at + 10) {
		if (a | b | c | d) & 0x80 != 0 {
			return None;
		}
		at += 10 + ((usize::from(a) << 21) | (usize::from(b) << 14) | (usize::from(c) << 7) | usize::from(d)) + if flags & 0x10 != 0 { 10 } else { 0 };
	}
	// (junk before the first frame: the first of two frames of one stream, within 64 KB)
	let (start, first) = Mp3Frame::at(bytes, at).map(|frame| (at, frame)).or_else(|| {
		(at + 1..bytes.len().min(at.saturating_add(64 * 1024))).find_map(|at| {
			let frame = Mp3Frame::at(bytes, at)?;
			frame.same_stream(Mp3Frame::at(bytes, at + frame.size)?).then_some((at, frame))
		})
	})?;
	let mut frames = 0usize;
	at = start;
	while let Some(frame) = Mp3Frame::at(bytes, at).filter(|frame| first.same_stream(*frame)) {
		frames += 1;
		at = at.saturating_add(frame.size);
	}
	let per_frame = if first.version == 3 { 1152 } else { 576 };
	let (tag, vbri) = (bytes.get(start + 4 + first.side..start + 8 + first.side), bytes.get(start + 36..start + 40));
	if tag == Some(b"Xing") {
		frames -= 1;
	}
	let silent = if tag == Some(b"Info") || vbri == Some(b"VBRI") { per_frame } else { 0 };
	(frames > 0).then_some(Mp3Layout { rate: first.rate, channels: first.channels, frames: frames * per_frame, silent })
}

/// Computes the frame window `[start, end)` needed from an asset for `spans` in `clip`, or `None` when
/// decoding the whole asset is cheaper (small assets `<= WHOLE_DECODE_BYTES`, or spans covering most of
/// the asset). Returns `Some((full, full))` when every span ends before the clip.
fn needed_window(bytes: &[u8], spans: &[&Span], clip: &Clip) -> Option<(usize, usize)> {
	let vorbis = vorbis_info(bytes);
	let mp3 = if vorbis.is_some() || bytes.starts_with(b"OggS") { None } else { mp3_layout(bytes) };
	let (rate, channels, full_frames, exact_frames) = match (vorbis, mp3) {
		(Some(info), _) => {
			let granule = info.last_granule? as usize;
			(info.rate, info.channels.min(2), granule, None)
		}
		(_, Some(layout)) => (layout.rate, layout.channels.min(2), layout.frames, Some(layout.frames)),
		_ => return None,
	};
	let full_bytes = full_frames as u64 * channels as u64 * 4;
	if full_bytes <= WHOLE_DECODE_BYTES {
		return None;
	}
	let mut min_frame = usize::MAX;
	let mut max_frame = 0usize;
	for span in spans {
		let play = &span.play;
		let c_from = clip.frame_at(span.from);
		let c_to = clip.frame_at(span.to);
		if c_from >= c_to {
			continue;
		}
		if let Some(exact) = exact_frames {
			let length = exact as f64 / rate as f64;
			let (start, end) = match play.playback_region {
				Some((min, max)) if max > min => (min.max(0.0).min(length), max.min(length)),
				_ => (0.0, length),
			};
			let (loop_start, loop_end) = match play.loop_region {
				Some((min, max)) if max > min && max.min(end) > min.max(start) => (min.max(start), max.min(end)),
				_ => (start, end),
			};
			let position = play.position.max(start);
			let looped = play.looped && loop_end > loop_start;
			if play.speed <= 0.0 {
				continue;
			}
			let at_first = position + (clip.time(c_from) - span.from) * play.speed;
			let at_last = position + (clip.time(c_to - 1) - span.from) * play.speed;
			let (lo_sec, hi_sec) = if looped {
				if at_last < loop_end {
					(at_first, at_last)
				} else {
					let lo = if at_first >= loop_end { loop_start } else { at_first.min(loop_start) };
					(lo, loop_end)
				}
			} else {
				if position >= end || at_first >= end {
					continue;
				}
				(at_first, at_last.min(end))
			};
			let lo = ((lo_sec * rate as f64).floor() as i64 - 2).max(0) as usize;
			let hi = (((hi_sec * rate as f64).ceil() as i64 + 4).max(0) as usize).min(exact);
			min_frame = min_frame.min(lo);
			max_frame = max_frame.max(hi);
		} else {
			let start_bound = match play.playback_region {
				Some((min, max)) if max > min => min.max(0.0),
				_ => 0.0,
			};
			let position = play.position.max(start_bound);
			if play.speed <= 0.0 {
				let hi = (((position * rate as f64).ceil() as i64 + 4).max(0) as usize).min(full_frames);
				min_frame = 0;
				max_frame = max_frame.max(hi);
				continue;
			}
			let at_first = position + (clip.time(c_from) - span.from) * play.speed;
			let at_end = position + (clip.time(c_to) - span.from) * play.speed;
			if play.looped {
				// Starting from frame 0 ensures that if the asset is shorter than `hi`, EOF delivers
				// the whole file so wrapping stays exact.
				let hi_sec = match (play.playback_region, play.loop_region) {
					(Some((pmin, pmax)), Some((lmin, lmax))) if pmax > pmin && lmax > lmin && lmax.min(pmax) > lmin.max(pmin) => at_end.min(lmax.min(pmax)),
					(_, Some((lmin, lmax))) if lmax > lmin => at_end.min(lmax),
					(Some((pmin, pmax)), _) if pmax > pmin => at_end.min(pmax),
					_ => at_end,
				};
				let hi = (((hi_sec * rate as f64).ceil() as i64 + 4).max(0) as usize).min(full_frames);
				min_frame = 0;
				max_frame = max_frame.max(hi);
			} else {
				let hi_sec = match play.playback_region {
					Some((min, max)) if max > min => at_end.min(max),
					_ => at_end,
				};
				let lo = ((at_first * rate as f64).floor() as i64 - 2).max(0) as usize;
				let hi = (((hi_sec * rate as f64).ceil() as i64 + 4).max(0) as usize).min(full_frames);
				min_frame = min_frame.min(lo);
				max_frame = max_frame.max(hi);
			}
		}
	}
	if min_frame > max_frame || min_frame >= full_frames {
		return Some((full_frames, full_frames));
	}
	let window_bytes = (max_frame - min_frame) as u64 * channels as u64 * 4;
	if window_bytes * 2 >= full_bytes && full_bytes.saturating_sub(window_bytes) < WHOLE_DECODE_BYTES {
		return None;
	}
	Some((min_frame, max_frame))
}

/// Runs ffmpeg to decode `bytes` with `filter`, streaming the WAV stdout directly into `Vec<f32>`
/// (with `silence` leading silent frames, avoiding an intermediate whole-file byte buffer).
fn run_decode_ffmpeg(ffmpeg: &Path, bytes: &[u8], skip_manual: bool, filter: &str, silence: usize, cap_frames: Option<usize>) -> Result<(u32, usize, Vec<f32>)> {
	let mut command = Command::new(ffmpeg);
	r_object_assets::hide_api_key(&mut command);
	command.args(["-hide_banner", "-nostats", "-loglevel", "error"]);
	if skip_manual {
		command.args(["-flags2", "skip_manual"]);
	}
	command.args(["-i", "pipe:0", "-map", "0:a:0", "-af", filter]);
	command.args(["-c:a", "pcm_f32le", "-f", "wav", "pipe:1"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
	crate::video::below_normal(&mut command);
	let mut child = command.spawn().with_context(|| format!("starting {}", ffmpeg.display()))?;
	let mut stdin = child.stdin.take().context("ffmpeg's stdin")?;
	let mut stderr = child.stderr.take().context("ffmpeg's stderr")?;
	let mut stdout = child.stdout.take().context("ffmpeg's stdout")?;
	let (decoded, said) = std::thread::scope(|scope| {
		scope.spawn(move || {
			// (a decoder that stops early closes the pipe: what it said explains it)
			let _ = stdin.write_all(bytes);
		});
		let errors = scope.spawn(move || {
			let mut text = String::new();
			let _ = stderr.read_to_string(&mut text);
			text
		});
		let decoded = read_wav(&mut stdout, silence, cap_frames);
		(decoded, errors.join().unwrap_or_default())
	});
	let status = child.wait()?;
	if !status.success() {
		bail!("ffmpeg could not decode it: {}", said.trim().lines().last().unwrap_or("no reason given"));
	}
	decoded
}

/// Decodes an asset's bytes with ffmpeg: an Ogg Vorbis stream from its first played frame to its last, an
/// MP3 as a client plays every frame of it (module notes), anything else as ffmpeg trims it; more than two
/// channels mixed down to two.
#[doc(hidden)]
pub fn decode(ffmpeg: &Path, bytes: &[u8]) -> Result<Source> {
	decode_window(ffmpeg, bytes, None)
}

/// Decodes either the full asset (`window == None`) or only frames `[start, end)` (`Some((start, end))`),
/// producing samples bit-identical to decoding the whole asset and slicing `[start..end]`.
#[doc(hidden)]
pub fn decode_window(ffmpeg: &Path, bytes: &[u8], window: Option<(usize, usize)>) -> Result<Source> {
	let vorbis = vorbis_info(bytes);
	let mp3 = if vorbis.is_some() || bytes.starts_with(b"OggS") { None } else { mp3_layout(bytes) };
	let skip_manual = vorbis.is_some() || mp3.is_some();
	let base_af = if vorbis.is_some() { "aselect=gte(n\\,1),aformat=channel_layouts=mono|stereo" } else { "aformat=channel_layouts=mono|stereo" };

	if let Some((win_start, win_end)) = window {
		if let Some(layout) = mp3 {
			let win_start = win_start.min(layout.frames);
			let win_end = win_end.min(layout.frames);
			if win_start >= win_end {
				let filter = format!("{base_af},atrim=end_sample=1");
				let (rate, channels, _) = run_decode_ffmpeg(ffmpeg, bytes, true, &filter, 0, Some(1))?;
				return Ok(Source { rate, channels, total_frames: layout.frames, offset: layout.frames, whole: false, exact_total: true, samples: Vec::new() });
			}
			let want = win_end - win_start;
			let lead_silence = layout.silent.saturating_sub(win_start).min(want);
			let ff_start = win_start.saturating_sub(layout.silent);
			let ff_end = win_end.saturating_sub(layout.silent);
			if ff_start >= ff_end {
				let filter = format!("{base_af},atrim=end_sample=1");
				let (rate, channels, _) = run_decode_ffmpeg(ffmpeg, bytes, true, &filter, 0, Some(1))?;
				return Ok(Source { rate, channels, total_frames: layout.frames, offset: win_start, whole: false, exact_total: true, samples: vec![0.0; lead_silence * channels] });
			}
			let filter = if ff_start == 0 {
				format!("{base_af},atrim=end_sample={ff_end}")
			} else {
				format!("{base_af},atrim=start_sample={ff_start}:end_sample={ff_end}")
			};
			let (rate, channels, mut samples) = run_decode_ffmpeg(ffmpeg, bytes, true, &filter, lead_silence, Some(want))?;
			samples.resize(want * channels, 0.0);
			let whole = win_start == 0 && win_end == layout.frames;
			return Ok(Source { rate, channels, total_frames: layout.frames, offset: win_start, whole, exact_total: true, samples });
		}
		if let Some(info) = vorbis {
			let granule = info.last_granule.map(|g| g as usize);
			let win_end = granule.map_or(win_end, |g| win_end.min(g));
			if let Some(g) = granule
				&& win_start >= g
			{
				let filter = format!("{base_af},atrim=end_sample=1");
				let (rate, channels, probe) = run_decode_ffmpeg(ffmpeg, bytes, true, &filter, 0, Some(1))?;
				if probe.is_empty() {
					bail!("no audio in it");
				}
				return Ok(Source { rate, channels, total_frames: g, offset: g, whole: false, exact_total: true, samples: Vec::new() });
			}
			let want = win_end.saturating_sub(win_start);
			let filter = if win_start == 0 {
				format!("{base_af},atrim=end_sample={win_end}")
			} else {
				format!("{base_af},atrim=start_sample={win_start}:end_sample={win_end}")
			};
			let (rate, channels, mut samples) = run_decode_ffmpeg(ffmpeg, bytes, true, &filter, 0, Some(want))?;
			let got = samples.len() / channels;
			if got == 0 {
				if win_start > 0 {
					// A stream with shifted granules ended before `win_start`: decode whole for its true end.
					return decode_window(ffmpeg, bytes, None);
				}
				bail!("no audio in it");
			}
			if got < want {
				let total_frames = win_start + got;
				return Ok(Source { rate, channels, total_frames, offset: win_start, whole: win_start == 0, exact_total: true, samples });
			}
			samples.truncate(want * channels);
			let reached_granule = granule.is_some_and(|g| win_end >= g);
			let whole = win_start == 0 && reached_granule;
			return Ok(Source { rate, channels, total_frames: win_end, offset: win_start, whole, exact_total: reached_granule, samples });
		}
	}

	let cap_frames = mp3.map(|layout| layout.frames).or_else(|| vorbis.and_then(|info| info.last_granule.map(|g| g as usize)));
	let (rate, channels, mut samples) = run_decode_ffmpeg(ffmpeg, bytes, skip_manual, base_af, mp3.map_or(0, |layout| layout.silent), cap_frames)?;
	if let Some(info) = vorbis
		&& let Some(granule) = info.last_granule
	{
		let frames = (granule as usize).min(samples.len() / channels);
		samples.truncate(frames * channels);
	}
	if let Some(layout) = mp3 {
		// (ending where the client's frames do)
		samples.resize(layout.frames * channels, 0.0);
	}
	let total_frames = samples.len() / channels;
	if total_frames == 0 {
		bail!("no audio in it");
	}
	Ok(Source { rate, channels, total_frames, offset: 0, whole: true, exact_total: true, samples })
}

/// Streams a WAV of 32-bit float frames from `reader` (ffmpeg's to a pipe: its data chunk's size is
/// unknown, so read until EOF) directly into `Vec<f32>`, avoiding a whole-file byte buffer copy.
fn read_wav(reader: &mut impl Read, silence: usize, cap_frames: Option<usize>) -> Result<(u32, usize, Vec<f32>)> {
	let mut riff = [0u8; 12];
	reader.read_exact(&mut riff).context("ffmpeg gave no WAV")?;
	if &riff[0..4] != b"RIFF" || &riff[8..12] != b"WAVE" {
		bail!("ffmpeg gave no WAV");
	}
	let mut format = None;
	loop {
		let mut head = [0u8; 8];
		if reader.read_exact(&mut head).is_err() {
			bail!("a WAV without its data");
		}
		let kind = &head[0..4];
		let size = u32::from_le_bytes(head[4..8].try_into()?) as usize;
		if kind == b"data" {
			let (rate, channels) = format.context("a WAV without its format")?;
			if !(1..=2).contains(&channels) || rate == 0 {
				bail!("{channels} channels at {rate} Hz");
			}
			let frame_bytes = 4 * channels;
			let mut samples = Vec::with_capacity(cap_frames.map_or(silence * channels, |frames| frames.max(silence) * channels));
			samples.resize(silence * channels, 0.0);
			// Aligned 64 KB staging buffer: read bytes straight into f32 slots.
			let mut chunk = vec![0.0f32; 16_384];
			let mut carry = [0u8; 8];
			let mut carry_len = 0usize;
			loop {
				let raw = bytemuck::cast_slice_mut::<f32, u8>(&mut chunk);
				raw[..carry_len].copy_from_slice(&carry[..carry_len]);
				let n = reader.read(&mut raw[carry_len..]).context("reading ffmpeg's output")?;
				if n == 0 {
					break;
				}
				let total = carry_len + n;
				let complete = total / frame_bytes * frame_bytes;
				carry_len = total - complete;
				carry[..carry_len].copy_from_slice(&raw[complete..total]);
				samples.extend_from_slice(&chunk[..complete / 4]);
			}
			return Ok((rate, channels, samples));
		}
		let skip = size + (size & 1);
		if kind == b"fmt " && size >= 16 {
			let mut fmt = vec![0u8; skip];
			reader.read_exact(&mut fmt).context("reading WAV format")?;
			let channels = u16::from_le_bytes(fmt[2..4].try_into()?) as usize;
			let rate = u32::from_le_bytes(fmt[4..8].try_into()?);
			format = Some((rate, channels));
		} else {
			let mut discarded = reader.take(skip as u64);
			std::io::copy(&mut discarded, &mut std::io::sink()).context("skipping WAV chunk")?;
		}
	}
}

struct CacheEntry {
	source: Arc<Source>,
	last_used: u64,
}

/// Bounded LRU cache of decoded audio sources keyed by the compressed asset's BLAKE3 hash.
/// Shared across clips in the render service via [`crate::job::SceneCache`], deduplicating concurrent
/// decodes of the same asset and relieved under memory pressure ([`crate::job::relieve`]).
#[doc(hidden)]
pub struct SourceCache {
	entries: Mutex<HashMap<[u8; 32], CacheEntry>>,
	inflight: Mutex<HashMap<[u8; 32], Arc<Mutex<()>>>>,
	tick: AtomicU64,
	budget: u64,
}

impl Default for SourceCache {
	fn default() -> Self {
		Self::with_budget(CACHE_BUDGET)
	}
}

impl SourceCache {
	#[doc(hidden)]
	pub fn with_budget(budget: u64) -> Self {
		Self { entries: Mutex::default(), inflight: Mutex::default(), tick: AtomicU64::new(0), budget }
	}

	/// Returns a cached decoded [`Source`] covering `window` (`None` for the whole asset), or decodes
	/// and caches it under the BLAKE3 hash of `bytes`. Concurrent misses for one asset decode it once.
	#[doc(hidden)]
	pub fn get_or_decode(&self, ffmpeg: &Path, bytes: &[u8], window: Option<(usize, usize)>) -> Result<Arc<Source>> {
		let key = *blake3::hash(bytes).as_bytes();
		if let Some(hit) = self.lookup(&key, window) {
			return Ok(hit);
		}
		let turn = self.inflight.lock().entry(key).or_default().clone();
		let result = {
			let _turn = turn.lock();
			if let Some(hit) = self.lookup(&key, window) {
				Ok(hit)
			} else {
				let source = Arc::new(decode_window(ffmpeg, bytes, window)?);
				if source.bytes() <= self.budget {
					let tick = self.tick.fetch_add(1, Ordering::Relaxed);
					let mut entries = self.entries.lock();
					let replace = entries.get(&key).is_none_or(|existing| !(existing.source.whole && !source.whole));
					if replace {
						entries.insert(key, CacheEntry { source: source.clone(), last_used: tick });
						Self::evict_locked(&mut entries, self.budget);
					}
				}
				Ok(source)
			}
		};
		let mut inflight = self.inflight.lock();
		if Arc::strong_count(&turn) == 2 {
			inflight.remove(&key);
		}
		result
	}

	fn lookup(&self, key: &[u8; 32], window: Option<(usize, usize)>) -> Option<Arc<Source>> {
		let mut entries = self.entries.lock();
		let entry = entries.get_mut(key)?;
		if !entry.source.covers(window) {
			return None;
		}
		entry.last_used = self.tick.fetch_add(1, Ordering::Relaxed);
		Some(entry.source.clone())
	}

	fn evict_locked(entries: &mut HashMap<[u8; 32], CacheEntry>, budget: u64) -> u64 {
		let mut total: u64 = entries.values().map(|entry| entry.source.bytes()).sum();
		let before = total;
		if total <= budget {
			return 0;
		}
		// Evict idle LRU entries first, then active LRU entries so the cache never retains past budget.
		let mut order: Vec<(bool, u64, [u8; 32])> = entries.iter().map(|(&key, entry)| (Arc::strong_count(&entry.source) > 1, entry.last_used, key)).collect();
		order.sort_by_key(|&(in_use, tick, _)| (in_use, tick));
		for (_, _, key) in order {
			if total <= budget {
				break;
			}
			if let Some(removed) = entries.remove(&key) {
				total = total.saturating_sub(removed.source.bytes());
			}
		}
		before - total
	}

	/// Drops every cached entry and returns the idle bytes freed immediately.
	#[doc(hidden)]
	pub fn release_all(&self) -> u64 {
		let mut entries = self.entries.lock();
		let freed: u64 = entries.values().filter(|entry| Arc::strong_count(&entry.source) == 1).map(|entry| entry.source.bytes()).sum();
		entries.clear();
		freed
	}

	#[doc(hidden)]
	pub fn bytes(&self) -> u64 {
		self.entries.lock().values().map(|entry| entry.source.bytes()).sum()
	}

	#[doc(hidden)]
	pub fn entry_count(&self) -> usize {
		self.entries.lock().len()
	}
}

/// An encoder of the mix into a sound track file (the clip's codec, or a copy's).
struct Track {
	codec: Codec,
	child: std::process::Child,
	input: Option<Box<dyn Write + Send>>,
	errors: Option<std::thread::JoinHandle<String>>,
	file: PathBuf,
}

impl Track {
	fn start(ffmpeg: &Path, codec: Codec, out: &Path) -> Result<Track> {
		let listed = crate::video::ffmpeg_encoders(ffmpeg)?;
		let has = |name: &str| listed.lines().any(|line| line.split_whitespace().nth(1) == Some(name));
		let (arguments, muxer, name): (&[&str], &str, &str) = match codec {
			Codec::Aac if has("aac") => (&["-c:a", "aac", "-b:a", "128k"], "mp4", "audio.m4a"),
			Codec::Aac => bail!("{} has no AAC encoder", ffmpeg.display()),
			Codec::Opus if has("libopus") => (&["-c:a", "libopus", "-b:a", "96k"], "webm", "audio.weba"),
			Codec::Opus if has("libvorbis") => (&["-c:a", "libvorbis", "-q:a", "4"], "webm", "audio.weba"),
			Codec::Opus => bail!("{} has no Opus or Vorbis encoder", ffmpeg.display()),
		};
		let file = crate::output::temporary_of(&out.join(name));
		let mut command = Command::new(ffmpeg);
		r_object_assets::hide_api_key(&mut command);
		command.args(["-hide_banner", "-nostats", "-loglevel", "error", "-y", "-f", "f32le", "-ar", "48000", "-ac", "2", "-i", "pipe:0"]).args(arguments);
		command.args(["-f", muxer]).arg(&file).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
		let input = crate::video::encoder_input(&mut command);
		crate::video::below_normal(&mut command);
		let mut child = command.spawn().with_context(|| format!("starting {}", ffmpeg.display()))?;
		let mut stderr = child.stderr.take().context("ffmpeg's stderr")?;
		let errors = std::thread::spawn(move || {
			let mut text = String::new();
			let _ = stderr.read_to_string(&mut text);
			text
		});
		let input: Box<dyn Write + Send> = match input {
			Some(file) => Box::new(file),
			None => Box::new(child.stdin.take().context("ffmpeg's stdin")?),
		};
		Ok(Track { codec, child, input: Some(input), errors: Some(errors), file })
	}

	fn write(&mut self, block: &[f32]) -> Result<()> {
		let input = self.input.as_mut().context("the track's input closed")?;
		input.write_all(bytemuck::cast_slice(block)).context("writing to ffmpeg")
	}

	/// Its input closed and its ffmpeg waited for: the file, or why there is none.
	fn finish(mut self) -> Result<PathBuf> {
		drop(self.input.take());
		let status = self.child.wait()?;
		let said = self.errors.take().and_then(|errors| errors.join().ok()).unwrap_or_default();
		if !status.success() {
			bail!("ffmpeg ({status}): {}", said.trim().lines().last().unwrap_or("no reason given"));
		}
		Ok(std::mem::take(&mut self.file))
	}
}

impl Drop for Track {
	fn drop(&mut self) {
		if self.input.take().is_some() {
			let _ = self.child.kill();
			let _ = self.child.wait();
		}
		if !self.file.as_os_str().is_empty() {
			let _ = std::fs::remove_file(&self.file);
		}
	}
}

/// What the clip asks of its sound.
#[doc(hidden)]
pub struct Request {
	/// The sound log (an `events.json` beside the playback file)
	pub log: PathBuf,
	/// Pre-parsed log from [`inspect_sidecar`], avoiding a second read of `events.json`.
	pub parsed: Option<Result<Log, String>>,
	pub format: VideoFormat,
	/// A montage of `times`: no stretch of the recording to play
	pub montage: bool,
	pub ffmpeg: Option<PathBuf>,
	pub assets: r_object_assets::Assets,
	/// Bounded decoded-source cache shared across clips in the render service.
	pub cache: Option<Arc<SourceCache>>,
	/// The clip's folder (the tracks' temporary files)
	pub out: PathBuf,
	pub clip: Clip,
	/// The tracks to encode: the clip's codec, then its copies'
	pub codecs: Vec<Codec>,
}

/// What the mix made, once the clip's frames are drawn.
enum Prepared {
	/// The log has no sound rows: the clip says nothing of sound
	Nothing,
	/// No track (`report.status` silent), or the tracks made for the report's voices
	Done { report: AudioReport, tracks: Vec<(Codec, PathBuf)> },
}

/// A clip's sound made beside its frames ([`Sound::start`]) and put in its files once they are written
/// ([`Sound::finish`]). Dropped unfinished (the clip failed), its work stops and its files go.
#[doc(hidden)]
pub struct Sound {
	/// The work, and how long it took (ms)
	thread: Option<std::thread::JoinHandle<(Prepared, f64)>>,
	/// Settled without spawning a thread (empty log, montage, non-audio format, no ffmpeg, or bad log)
	immediate: Option<Prepared>,
	cancel: Arc<AtomicBool>,
}

/// The sound log beside a clip's playback file, if there is one and its tail does not already say
/// `"sounds": []`.
#[doc(hidden)]
pub fn sidecar(playback_file: Option<&Path>) -> Option<PathBuf> {
	let log = playback_file?.with_file_name("events.json");
	(log.is_file() && !tail_has_no_sounds(&log)).then_some(log)
}

/// Reads `events.json` beside `playback_file` once if present and not trivially empty (`"sounds": []`).
/// Returns `None` when there are no sound rows (zero thread, zero admission overhead), `Some(Ok(..))`
/// when sound rows exist, or `Some(Err(..))` when the log could not be read or has an unsupported version.
#[doc(hidden)]
pub fn inspect_sidecar(playback_file: Option<&Path>) -> Option<Result<(PathBuf, Log), (PathBuf, String)>> {
	let path = sidecar(playback_file)?;
	match read_log(&path) {
		Ok(Some(log)) => Some(Ok((path, log))),
		Ok(None) => None,
		Err(error) => Some(Err((path, format!("{error:#}")))),
	}
}

/// Upper-bound estimate of decoded PCM f32 bytes this clip's sound spans will hold in RAM (for
/// [`crate::budget::clip_need_with_audio`]).
#[doc(hidden)]
pub fn estimate_bytes(log: &Log, clip: &Clip, format: VideoFormat, montage: bool) -> u64 {
	if montage || !matches!(format, VideoFormat::Mp4 | VideoFormat::Webm) {
		return 0;
	}
	let mut by_id: HashMap<&str, (f64, f64, bool)> = HashMap::new();
	for span in &log.spans {
		let c_from = clip.frame_at(span.from);
		let c_to = clip.frame_at(span.to);
		if c_from >= c_to || span.play.sound_id.is_empty() {
			continue;
		}
		let entry = by_id.entry(span.play.sound_id.as_str()).or_insert((f64::INFINITY, 0.0, false));
		let play = &span.play;
		if play.speed <= 0.0 {
			continue;
		}
		let start_bound = match play.playback_region {
			Some((min, max)) if max > min => min.max(0.0),
			_ => 0.0,
		};
		let position = play.position.max(start_bound);
		let at_first = position + (clip.time(c_from) - span.from) * play.speed;
		let at_end = position + (clip.time(c_to) - span.from) * play.speed;
		if !at_first.is_finite() || !at_end.is_finite() {
			entry.2 = true;
			continue;
		}
		if play.looped {
			let hi_sec = match (play.playback_region, play.loop_region) {
				(Some((pmin, pmax)), Some((lmin, lmax))) if pmax > pmin && lmax > lmin && lmax.min(pmax) > lmin.max(pmin) => at_end.min(lmax.min(pmax)),
				(_, Some((lmin, lmax))) if lmax > lmin => at_end.min(lmax),
				(Some((pmin, pmax)), _) if pmax > pmin => at_end.min(pmax),
				_ => at_end,
			};
			entry.0 = 0.0;
			entry.1 = entry.1.max(hi_sec);
		} else {
			let hi_sec = match play.playback_region {
				Some((min, max)) if max > min => at_end.min(max),
				_ => at_end,
			};
			entry.0 = entry.0.min(at_first.max(0.0));
			entry.1 = entry.1.max(hi_sec);
		}
	}
	let mut total = 0u64;
	for (_, (lo, hi, unbounded)) in by_id {
		let bytes = if unbounded || !lo.is_finite() || !hi.is_finite() {
			UNBOUNDED_SOURCE_ESTIMATE
		} else {
			let secs = (hi - lo).max(0.0);
			((secs * (RATE as f64 * 2.0 * 4.0)).ceil() as u64).max(WHOLE_DECODE_BYTES)
		};
		total = total.saturating_add(bytes);
	}
	total
}

impl Sound {
	/// Reads the log, fetches and decodes the assets and encodes the mix, on a thread of its own
	/// (or settles immediately without spawning a thread when there is nothing to mix).
	pub fn start(mut request: Request) -> Sound {
		let cancel = Arc::new(AtomicBool::new(false));
		if let Some(immediate) = settle_early(&mut request) {
			return Sound { thread: None, immediate: Some(immediate), cancel };
		}
		let stop = cancel.clone();
		let thread = std::thread::Builder::new()
			.name("r-object-audio".into())
			.spawn(move || {
				crate::video::thread_below_normal();
				let started = std::time::Instant::now();
				let prepared = prepare(request, &stop);
				(prepared, started.elapsed().as_secs_f64() * 1000.0)
			})
			.ok();
		Sound { thread, immediate: None, cancel }
	}

	/// The tracks put into the clip's file (`video`) and its copies' (`copies`: those written, each with
	/// whether it takes sound), each by a stream copy into a new file put in its place; the report of what
	/// was heard (None: the log has no sound rows), and how long the sound took to make beside the frames
	/// (ms: reading the log, fetching, decoding, mixing and encoding).
	#[doc(hidden)]
	pub fn finish(self, ffmpeg: Option<&Path>, video: &Path, copies: &[(PathBuf, bool)]) -> (Option<AudioReport>, f64) {
		self.finish_into(ffmpeg, video, copies, None).expect("no pending MP4 to fail")
	}

	/// Like [`Sound::finish`], but when `pending_mp4` holds an open in-process [`crate::mp4::Mp4Writer`]
	/// (x264 or NVENC), embeds the AAC track directly into `pending_mp4` without launching a remux
	/// `ffmpeg` process (falling back to [`remux`] if the reserved `moov` room ever overflows).
	pub(crate) fn finish_into(
		mut self,
		ffmpeg: Option<&Path>,
		video: &Path,
		copies: &[(PathBuf, bool)],
		pending_mp4: Option<crate::video::PendingMp4>,
	) -> Result<(Option<AudioReport>, f64)> {
		let (prepared, made_ms) = if let Some(immediate) = self.immediate.take() {
			(immediate, 0.0)
		} else if let Some(thread) = self.thread.take() {
			thread.join().unwrap_or_else(|_| (Prepared::Done { report: AudioReport { warnings: vec!["the sound's thread panicked".into()], ..Default::default() }, tracks: Vec::new() }, 0.0))
		} else {
			if let Some(pending) = pending_mp4 {
				pending.finish_video_only()?;
			}
			return Ok((None, 0.0));
		};
		let (mut report, tracks) = match prepared {
			Prepared::Nothing => {
				if let Some(pending) = pending_mp4 {
					pending.finish_video_only()?;
				}
				return Ok((None, made_ms));
			}
			Prepared::Done { report, tracks } => (report, tracks),
		};
		let track = |codec: Codec| tracks.iter().find(|(made, _)| *made == codec).map(|(_, file)| file.as_path());
		let mut main_muxed = false;
		if let Some(pending) = pending_mp4 {
			if report.status != AudioStatus::Silent
				&& let Some(aac) = track(Codec::Aac)
			{
				match crate::mp4::AudioTrack::from_mp4(aac) {
					Ok(audio_track) => {
						main_muxed = pending.finish_with_audio(&audio_track)?;
					}
					Err(_) => {
						pending.finish_video_only()?;
					}
				}
			} else {
				pending.finish_video_only()?;
			}
		}
		if let Some(ffmpeg) = ffmpeg {
			if !main_muxed && report.status != AudioStatus::Silent {
				let put = Codec::of(video).and_then(track).context("no track for the clip's file").and_then(|track| remux(ffmpeg, video, track));
				if let Err(error) = put {
					report.warnings.push(format!("the sound track could not be put in {}: {error:#}", video.display()));
					report.status = AudioStatus::Silent;
					report.skipped = report.voices;
				}
			}
			if report.status != AudioStatus::Silent {
				for (copy, _) in copies.iter().filter(|(_, takes)| *takes) {
					let put = Codec::of(copy).and_then(track).context("no track for its kind of file").and_then(|track| remux(ffmpeg, copy, track));
					if let Err(error) = put {
						report.warnings.push(format!("copy {} has no sound: {error:#}", copy.display()));
					}
				}
			}
		}
		for (_, file) in &tracks {
			let _ = std::fs::remove_file(file);
		}
		Ok((Some(report), made_ms))
	}
}

impl Drop for Sound {
	fn drop(&mut self) {
		self.cancel.store(true, Ordering::Relaxed);
		if let Some(thread) = self.thread.take()
			&& let Ok((Prepared::Done { tracks, .. }, _)) = thread.join()
		{
			for (_, file) in tracks {
				let _ = std::fs::remove_file(file);
			}
		}
	}
}

/// Checks whether `request` can be answered immediately without starting the audio thread (empty log,
/// failed parse, montage, format without sound, no ffmpeg, or no spans overlapping the clip).
fn settle_early(request: &mut Request) -> Option<Prepared> {
	let silent = |voices: usize, warnings: Vec<String>| Prepared::Done { report: AudioReport { status: AudioStatus::Silent, voices, skipped: voices, warnings }, tracks: Vec::new() };
	if request.parsed.is_none() && tail_has_no_sounds(&request.log) {
		return Some(Prepared::Nothing);
	}
	let parsed = request.parsed.as_ref()?;
	let log = match parsed {
		Ok(log) => log,
		Err(error) => return Some(silent(0, vec![error.clone()])),
	};
	let mut warnings = log.warnings.clone();
	if request.montage {
		warnings.push("a clip of moments (--times) plays no stretch of the recording: no sound".into());
		return Some(silent(0, warnings));
	}
	let clip = &request.clip;
	let voices_by_rows = || log.spans.iter().filter(|span| clip.frame_at(span.from) < clip.frame_at(span.to)).map(|span| span.voice).collect::<HashSet<_>>().len();
	if !matches!(request.format, VideoFormat::Mp4 | VideoFormat::Webm) {
		warnings.push(format!("{} holds no sound", format!("{:?}", request.format).to_lowercase()));
		return Some(silent(voices_by_rows(), warnings));
	}
	if request.ffmpeg.is_none() {
		warnings.push("no ffmpeg (R_OBJECT_FFMPEG, PATH or winget's Gyan.FFmpeg) to decode and encode sound: no sound".into());
		return Some(silent(voices_by_rows(), warnings));
	}
	if !log.has_spans(clip) {
		return Some(silent(0, warnings));
	}
	None
}

/// The clip's sound, made on [`Sound`]'s thread: the log read, its voices in the clip found, their assets
/// fetched and decoded, and the mix encoded into a track per codec asked for.
fn prepare(request: Request, cancel: &AtomicBool) -> Prepared {
	let silent = |voices: usize, warnings: Vec<String>| Prepared::Done { report: AudioReport { status: AudioStatus::Silent, voices, skipped: voices, warnings }, tracks: Vec::new() };
	let log = match request.parsed {
		Some(Ok(log)) => log,
		Some(Err(error)) => return silent(0, vec![error]),
		None => match read_log(&request.log) {
			Ok(Some(log)) => log,
			Ok(None) => return Prepared::Nothing,
			Err(error) => return silent(0, vec![format!("{error:#}")]),
		},
	};
	let mut warnings = log.warnings;
	if request.montage {
		warnings.push("a clip of moments (--times) plays no stretch of the recording: no sound".into());
		return silent(0, warnings);
	}
	let clip = &request.clip;
	// the spans heard in the clip, as far as the rows tell (an asset's end is known once it is decoded)
	let spans: Vec<&Span> = log.spans.iter().filter(|span| clip.frame_at(span.from) < clip.frame_at(span.to)).collect();
	let voices_by_rows = |spans: &[&Span]| spans.iter().map(|span| span.voice).collect::<HashSet<_>>().len();
	if !matches!(request.format, VideoFormat::Mp4 | VideoFormat::Webm) {
		warnings.push(format!("{} holds no sound", format!("{:?}", request.format).to_lowercase()));
		return silent(voices_by_rows(&spans), warnings);
	}
	let Some(ffmpeg) = request.ffmpeg.as_deref() else {
		warnings.push("no ffmpeg (R_OBJECT_FFMPEG, PATH or winget's Gyan.FFmpeg) to decode and encode sound: no sound".into());
		return silent(voices_by_rows(&spans), warnings);
	};
	if spans.is_empty() {
		return silent(0, warnings);
	}
	// the encoders started first, their launch (130-185 ms each, ffmpeg 7.1 on Windows) beside the decodes;
	// dropped unused, each is stopped and its file removed
	let mut tracks = Vec::new();
	for &codec in &request.codecs {
		match Track::start(ffmpeg, codec, &request.out) {
			Ok(track) => tracks.push(track),
			Err(error) => warnings.push(format!("no {} track: {error:#}", codec.name())),
		}
	}
	if tracks.is_empty() {
		return silent(voices_by_rows(&spans), warnings);
	}
	// each asset fetched (many at once) and decoded (a few at once, reusing cached decodes and trimming
	// large assets to the window the clip plays)
	let mut by_id: HashMap<&str, Vec<&Span>> = HashMap::new();
	for &span in &spans {
		let id = span.play.sound_id.as_str();
		if !id.is_empty() {
			by_id.entry(id).or_default().push(span);
		}
	}
	let mut ids: Vec<&str> = by_id.keys().copied().collect();
	ids.sort_unstable();
	let fetched = request.assets.fetch_many(&ids);
	let spans_by_id: Vec<Vec<&Span>> = ids.iter().map(|&id| by_id.remove(id).unwrap_or_default()).collect();
	let next = AtomicUsize::new(0);
	type DecodeSlot = Mutex<Option<Result<Arc<Source>, String>>>;
	let decoded: Vec<DecodeSlot> = ids.iter().map(|_| Mutex::new(None)).collect();
	let cache = request.cache.as_deref();
	std::thread::scope(|scope| {
		for _ in 0..DECODES.min(ids.len()) {
			scope.spawn(|| {
				loop {
					let index = next.fetch_add(1, Ordering::Relaxed);
					if index >= ids.len() || cancel.load(Ordering::Relaxed) {
						break;
					}
					let source = match &fetched[index] {
						Ok(asset) => {
							let window = needed_window(&asset.bytes, &spans_by_id[index], clip);
							let got = match cache {
								Some(cache) => cache.get_or_decode(ffmpeg, &asset.bytes, window),
								None => decode_window(ffmpeg, &asset.bytes, window).map(Arc::new),
							};
							got.map_err(|error| format!("{}: {error:#}", ids[index]))
						}
						Err(error) => Err(error.to_string()),
					};
					*decoded[index].lock() = Some(source);
				}
			});
		}
	});
	let mut sources: HashMap<&str, Result<Arc<Source>, String>> = HashMap::new();
	for (id, source) in ids.iter().zip(decoded) {
		sources.insert(id, source.into_inner().unwrap_or_else(|| Err(format!("{id}: not decoded"))));
	}
	for source in sources.values() {
		if let Err(error) = source {
			warnings.push(error.clone());
		}
	}
	// the voices heard: a span of a decoded asset heard past its natural end's frame, or one left out
	let (mut heard, mut skipped) = (HashSet::new(), HashSet::new());
	let mut mixed: Vec<Voice> = Vec::with_capacity(spans.len());
	let mut empty = 0;
	for span in &spans {
		match sources.get(span.play.sound_id.as_str()) {
			Some(Ok(source)) => {
				let mut voice = Voice::new(span, source.as_ref(), clip);
				if span.play.spatial.is_some() {
					voice.envelope = log.envelopes.get(&span.voice).map(Vec::as_slice);
					voice.drift = log.drifts.get(&span.voice).map(Vec::as_slice);
				} else if span.play.ears {
					voice.envelope = log.ears.get(&span.voice).map(Vec::as_slice);
				}
				if voice.from < voice.to {
					heard.insert(span.voice);
					mixed.push(voice);
				}
			}
			Some(Err(_)) => {
				heard.insert(span.voice);
				skipped.insert(span.voice);
			}
			None => {
				heard.insert(span.voice);
				skipped.insert(span.voice);
				empty += 1;
			}
		}
	}
	if empty > 0 {
		warnings.push(format!("{empty} sound rows without a SoundId skipped"));
	}
	let (voices, skipped) = (heard.len(), skipped.len());
	if mixed.is_empty() {
		return silent(voices, warnings);
	}
	// the mix, a block at a time, into each track
	let mixing = mix(&mut mixed, clip, cancel, &mut |block| {
		for track in &mut tracks {
			track.write(block)?;
		}
		Ok(())
	});
	let mut made = Vec::new();
	let mut failed = None;
	for track in tracks {
		let codec = track.codec;
		match (&mixing, track.finish()) {
			(Ok(()), Ok(file)) => made.push((codec, file)),
			(Ok(()), Err(error)) => failed = Some(format!("{error:#}")),
			(Err(error), Ok(file)) => {
				let _ = std::fs::remove_file(file);
				failed = Some(format!("{error:#}"));
			}
			(Err(error), Err(_)) => failed = Some(format!("{error:#}")),
		}
	}
	if let Some(failed) = failed {
		warnings.push(format!("the sound track was not encoded: {failed}"));
		if made.is_empty() {
			return silent(voices, warnings);
		}
	}
	let status = if skipped == 0 { AudioStatus::Mixed } else { AudioStatus::Partial };
	Prepared::Done { report: AudioReport { status, voices, skipped, warnings }, tracks: made }
}

/// `video` with `track` beside its video stream: both copied as they are into a new file, checked to hold
/// a sound track, and put in `video`'s place.
fn remux(ffmpeg: &Path, video: &Path, track: &Path) -> Result<()> {
	let muxer = muxer(video)?;
	let temporary = crate::output::temporary_of(video);
	let mut command = Command::new(ffmpeg);
	r_object_assets::hide_api_key(&mut command);
	command.args(["-hide_banner", "-nostats", "-loglevel", "error", "-y", "-i"]).arg(video).arg("-i").arg(track);
	command.args(["-map", "0:v:0", "-map", "1:a:0", "-c", "copy"]);
	if matches!(muxer, "mp4" | "mov") {
		command.args(["-movflags", "+faststart"]);
	}
	command.args(["-f", muxer]).arg(&temporary).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
	crate::video::below_normal(&mut command);
	let output = command.output().with_context(|| format!("starting {}", ffmpeg.display()))?;
	let checked = if output.status.success() {
		tracks_in(&temporary, muxer).and_then(|(video_tracks, sound_tracks)| if video_tracks == 1 && sound_tracks == 1 { Ok(()) } else { Err(anyhow!("it came out with {video_tracks} video and {sound_tracks} sound tracks")) })
	} else {
		Err(anyhow!("ffmpeg ({}): {}", output.status, String::from_utf8_lossy(&output.stderr).trim().lines().last().unwrap_or("no reason given")))
	};
	if let Err(error) = checked.and_then(|()| std::fs::rename(&temporary, video).with_context(|| format!("writing {}", video.display()))) {
		let _ = std::fs::remove_file(&temporary);
		return Err(error);
	}
	Ok(())
}

/// The video and sound tracks a file holds: an MP4's (or MOV's) by its `moov`'s handlers, a WebM's (or
/// Matroska's) by its `Tracks`' types.
#[doc(hidden)]
pub fn tracks_in(file: &Path, muxer: &str) -> Result<(usize, usize)> {
	let mut reader = std::io::BufReader::new(std::fs::File::open(file).with_context(|| format!("reading {}", file.display()))?);
	if matches!(muxer, "mp4" | "mov") { mp4_tracks(&mut reader) } else { ebml_tracks(&mut reader) }
}

fn mp4_tracks(reader: &mut (impl Read + Seek)) -> Result<(usize, usize)> {
	let length = reader.seek(SeekFrom::End(0))?;
	reader.seek(SeekFrom::Start(0))?;
	let mut at = 0u64;
	while at + 8 <= length {
		let mut head = [0u8; 8];
		reader.read_exact(&mut head)?;
		let mut size = u32::from_be_bytes(head[0..4].try_into()?) as u64;
		let mut header = 8;
		if size == 1 {
			let mut large = [0u8; 8];
			reader.read_exact(&mut large)?;
			size = u64::from_be_bytes(large);
			header = 16;
		} else if size == 0 {
			size = length - at;
		}
		if size < header {
			bail!("a broken MP4 box at {at}");
		}
		if &head[4..8] == b"moov" {
			let mut moov = vec![0u8; usize::try_from(size - header)?];
			reader.read_exact(&mut moov)?;
			let (mut video, mut sound) = (0, 0);
			for trak in crate::mp4::mp4_boxes(&moov).filter(|(kind, ..)| kind == b"trak") {
				for mdia in crate::mp4::mp4_boxes(trak.2).filter(|(kind, ..)| kind == b"mdia") {
					for hdlr in crate::mp4::mp4_boxes(mdia.2).filter(|(kind, ..)| kind == b"hdlr") {
						match hdlr.2.get(8..12) {
							Some(b"vide") => video += 1,
							Some(b"soun") => sound += 1,
							_ => {}
						}
					}
				}
			}
			return Ok((video, sound));
		}
		at += size;
		reader.seek(SeekFrom::Start(at))?;
	}
	bail!("an MP4 without its moov")
}

fn ebml_tracks(reader: &mut (impl Read + Seek)) -> Result<(usize, usize)> {
	/// An EBML number: (value, its length); an ID keeps its marker bit, a size does not
	fn number(reader: &mut impl Read, keep_marker: bool) -> Result<(u64, usize)> {
		let mut first = [0u8; 1];
		reader.read_exact(&mut first)?;
		let length = first[0].leading_zeros() as usize + 1;
		if length > 8 {
			bail!("a broken EBML number");
		}
		let mut value = if keep_marker { first[0] as u64 } else { (first[0] as u64) & (0xff >> length) };
		let mut unknown = value == (0xff >> length) && !keep_marker;
		for _ in 1..length {
			let mut byte = [0u8; 1];
			reader.read_exact(&mut byte)?;
			value = value << 8 | byte[0] as u64;
			unknown &= byte[0] == 0xff;
		}
		Ok((if unknown { u64::MAX } else { value }, length))
	}
	const SEGMENT: u64 = 0x1853_8067;
	const TRACKS: u64 = 0x1654_AE6B;
	const TRACK: u64 = 0xAE;
	const TRACK_TYPE: u64 = 0x83;
	const CLUSTER: u64 = 0x1F43_B675;
	let length = reader.seek(SeekFrom::End(0))?;
	reader.seek(SeekFrom::Start(0))?;
	let mut at = 0u64;
	while at < length {
		let (id, id_length) = number(reader, true)?;
		let (size, size_length) = number(reader, false)?;
		at += (id_length + size_length) as u64;
		match id {
			// inside the segment: its elements follow
			SEGMENT => continue,
			TRACKS => {
				let mut body = vec![0u8; usize::try_from(size)?];
				reader.read_exact(&mut body)?;
				let (mut video, mut sound) = (0, 0);
				let mut tracks = std::io::Cursor::new(body.as_slice());
				while (tracks.position() as usize) < body.len() {
					let (id, _) = number(&mut tracks, true)?;
					let (size, _) = number(&mut tracks, false)?;
					let end = tracks.position() + size;
					if id == TRACK {
						while tracks.position() < end {
							let (id, _) = number(&mut tracks, true)?;
							let (size, _) = number(&mut tracks, false)?;
							if id == TRACK_TYPE {
								let mut value = 0u64;
								for _ in 0..size {
									let mut byte = [0u8; 1];
									tracks.read_exact(&mut byte)?;
									value = value << 8 | byte[0] as u64;
								}
								match value {
									1 => video += 1,
									2 => sound += 1,
									_ => {}
								}
							} else {
								tracks.seek(SeekFrom::Current(size as i64))?;
							}
						}
					}
					tracks.seek(SeekFrom::Start(end))?;
				}
				return Ok((video, sound));
			}
			CLUSTER => break,
			_ if size == u64::MAX => bail!("an EBML element of unknown size before the tracks"),
			_ => {
				at += size;
				reader.seek(SeekFrom::Start(at))?;
			}
		}
	}
	bail!("a WebM without its tracks")
}

