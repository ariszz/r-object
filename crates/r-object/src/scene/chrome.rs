//! Roblox's own GUI over a recording of play: the top bar's menu button and Unibar, the player list, the health bar and
//! the flash of a hit, as a Roblox client running its core scripts draws them over the game's GUI (notes/render.md
//! "Roblox's own GUI"). r-interface draws them (a play-mode run of a fixture that puts the recording's state in its engine:
//! render::r_interface::render_chrome); this module reads that state from a client's recording ([`read`]) and writes the fixture
//! ([`Chrome::drawn_by`]).
//!
//! What a client's recording holds for it (r-engine since R1; an older recording holds none of it, and the defaults are
//! drawn: everything on, full health, chat on): the switches a game turned in a root `~StarterGui`'s Bool properties
//! (`Chat`, `PlayerList`, `Health`, `TopbarEnabled`) and `set`s of them; the local player (the first Player of the root
//! `~Players`), its DisplayName (`set` at its first frame) and its `leaderstats`; its Character's Humanoid's Health
//! (`Health_XML` at the first frame, then `set`s of `Health` and `MaxHealth`, one value a frame).
//!
//! What moves (the Unibar after chat turns, the player list sliding in, the flash of a hit) depends on the frames before
//! the one drawn. A flash follows a client's rules over the whole recording ([`Flash`], [`Track`]) and is put in the engine
//! as it stands; the switches' turns are replayed from [`WINDOW`] frames before the moment: the run's last frame is the
//! moment. A clip's states are drawn as frames of one run where it shows each as its own fixture does ([`runs`]), for what
//! the r-interface at hand does with it ([`Timing`]).

use std::sync::Arc;

use rbx_dom_weak::{
	Instance,
	types::{Ref, Variant},
};

use super::load::Document;


/// The frames of history a drawn frame's GUI replays, 60 a second: more than anything of it moves for (the Unibar 23
/// frames after chat turns on, the player list 10; a flash in its first frames and the one it started again from, 43).
pub const WINDOW: u32 = 60;

/// The Heartbeats of the run `--time 1` draws after ([`Chrome::drawn_by`]).
#[doc(hidden)]
pub const HEARTBEATS: u32 = WINDOW;

/// A switch's turn this many frames old or more moves nothing any more: folded into the state the fixture starts from (a
/// client's Unibar stands still from the 23rd frame after chat turns on, the list's slide ends in the 10th).
const TURN_SETTLED: u32 = 24;

/// A flash this many frames after the one it counts from is over ([`Flash::transparency`]).
const FLASH_SETTLED: i64 = 38;

/// The frames a flash comes up in; those from the one it counts from to the one its fade starts in, and so for a hit that
/// holds one at its fullest; the frames it fades over. A 0.751 client recorded again (automation/chrome-readings
/// 2026-12-20T211300, two takes alike, over a grey screen): every frame of a session's first hit, of later ones, of a hit 3
/// frames into coming up, one at its fullest and one 20 frames into the fade lies within 1.1 of 255 of what these give.
const FLASH_RISE: i64 = 6;
const FLASH_FADE: i64 = 8;
const FLASH_HELD: i64 = 1;
const FLASH_LENGTH: i64 = 30;
/// The frames from the one the session's first flash counts from in which it draws nothing: a client's overlay draws its
/// image from the second frame it shows on (`IsLoaded` false in the first), and its first flash comes up in the first.
const FLASH_LOADING: i64 = 1;
/// The frames the health bar is not drawn in the first time it shows (Health below MaxHealth, the switch on): its images load
/// (13 sessions of 0.747 clients' presented frames, R15). Once drawn it shows in its frame, after Health is turned off and on too.
const BAR_LOADING: i64 = 2;

/// r-interface's frame: the fixture's changes are a frame apart, as a client's at 60 frames a second.
const FRAME: f32 = 1.0 / 60.0;

/// How much later than a frame's time an event is still that frame's: a quarter of a frame, so that neither rounding nor
/// the difference of two f32 times moves an event to another frame.
const SLACK: f32 = 0.25 * FRAME;

/// Raised when the fixtures draw a state ([`Chrome::picture`]) another way, so that pictures kept on disk are drawn again.
const DRAWN: u32 = 1;

/// The kind of device the client ran on: a touch screen shows no player list, a gamepad no menu button or Unibar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Device {
	Desktop,
	Touch,
	Gamepad,
}

impl Device {
	/// r-interface's and r-engine's `--device` name.
	pub fn name(self) -> &'static str {
		match self {
			Device::Desktop => "desktop",
			Device::Touch => "touch",
			Device::Gamepad => "gamepad",
		}
	}
}

/// A core GUI switch a game turns: StarterGui:SetCoreGuiEnabled's Chat, PlayerList and Health, and SetCore's
/// TopbarEnabled (the others change nothing a client draws over the game).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Switch {
	Chat,
	PlayerList,
	Health,
	TopbarEnabled,
}

impl Switch {
	pub const ALL: [Switch; 4] = [Switch::Chat, Switch::PlayerList, Switch::Health, Switch::TopbarEnabled];

	/// Its place in [`Switch::ALL`].
	#[doc(hidden)]
	pub fn place(self) -> usize {
		Switch::ALL.iter().position(|&each| each == self).unwrap_or(0)
	}

	/// Its Bool property on a recording's `~StarterGui`.
	pub fn property(self) -> &'static str {
		match self {
			Switch::Chat => "Chat",
			Switch::PlayerList => "PlayerList",
			Switch::Health => "Health",
			Switch::TopbarEnabled => "TopbarEnabled",
		}
	}

	/// The Luau that turns it.
	fn call(self, on: bool) -> String {
		match self {
			Switch::TopbarEnabled => format!("StarterGui:SetCore(\"TopbarEnabled\", {on})"),
			_ => format!("StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.{}, {on})", self.property()),
		}
	}
}

/// A stat the player list shows: its class as r-interface reads it (an IntConstrainedValue as an IntValue, a
/// DoubleConstrainedValue as a NumberValue: a client's list writes them alike), its name and its value.
#[derive(Clone, Debug, PartialEq)]
pub struct Stat {
	pub class: &'static str,
	pub name: String,
	pub value: StatValue,
}

#[derive(Clone, Debug, PartialEq)]
pub enum StatValue {
	Number(f64),
	Text(String),
	Flag(bool),
}

/// The flash of a hit: the frame it counts from and what it comes up from.
///
/// A drop of [`HURT_DROP`] of MaxHealth or more that a client's health bar sees flashes: from the next frame on, its first
/// step a frame after the one it counts from, the drop's own. The session's first flash counts from a frame sooner: the
/// overlay's animation (an Otter ease) starts its clock anew when its goal changes, and its very first goal changes none, so
/// that first step is a frame's (R15, 0.747 clients: a hit, a character coming with less health, a drop found as Health is
/// turned on; never a later one, a new character's first hit included). That flash draws nothing in its first frame
/// ([`FLASH_LOADING`]). With Health off (SetCoreGuiEnabled) it sees none; when Health is turned on it compares the health it
/// last followed with the one it finds, and that flash is a frame later. While a flash comes up a further hit changes
/// nothing; at its fullest a hit holds it there; in its fade a hit starts it again from where it is (r-interface
/// notes/interaction.md "bursts of hits": 63 trains of hits in clients, frame by frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flash {
	/// Frames from the one it counts from to the moment (negative: that one is to come).
	pub before: i64,
	/// The ImageTransparency it comes up from: 1 (nothing shows), what an earlier one's fade had reached, 0: held.
	pub from: f64,
}

/// A flash as it shows: two of the same draw the same picture to the byte (the same ImageTransparency reached another way may
/// be a bit of it off, and a level of a pixel).
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub enum FlashShown {
	None,
	/// So many frames into coming up, from this ImageTransparency.
	Rising(i64, f64),
	Fullest,
	/// So many frames into its fade, of one that was held or not.
	Fading(i64, bool),
}

impl FlashShown {
	/// A flash `frames` frames after the one it counts from, coming up from `from`; with `holds`, one that comes up from its
	/// fullest (0) stays there a frame and fades (r-interface's chrome.rs `hurt_transparency` since 9817fc4; before, it came up from
	/// there as from anywhere).
	fn of(frames: i64, from: f64, holds: bool) -> Self {
		let (frames, held) = (frames.max(0), holds && from <= 0.0);
		let faded = frames - if held { FLASH_HELD } else { FLASH_FADE };
		if !held && frames < FLASH_RISE {
			if frames == 0 && from >= 1.0 { FlashShown::None } else { FlashShown::Rising(frames, from) }
		} else if faded <= 0 {
			FlashShown::Fullest
		} else if faded < FLASH_LENGTH {
			FlashShown::Fading(faded, held)
		} else {
			FlashShown::None
		}
	}

	/// Its ImageTransparency, as r-interface works it out.
	#[doc(hidden)]
	pub fn transparency(self) -> f64 {
		match self {
			FlashShown::None => 1.0,
			FlashShown::Rising(frames, from) => from * (1.0 - frames as f64 * (1.0 / 60.0) / 0.1),
			FlashShown::Fullest => 0.0,
			FlashShown::Fading(frames, false) => ((frames + FLASH_FADE) as f64 * (1.0 / 60.0) - 2.0 / 15.0) / 0.5,
			FlashShown::Fading(frames, true) => ((frames + FLASH_HELD) as f64 * (1.0 / 60.0) - 1.0 / 60.0) / 0.5,
		}
	}
}

impl Flash {
	/// It as a client shows it.
	#[doc(hidden)]
	pub fn shown(self) -> FlashShown {
		FlashShown::of(self.before, self.from, true)
	}
}

/// The local character's Humanoid at the moment, and the flashes of its hits that may show, oldest first (the last one
/// shows).
#[derive(Clone, Debug, PartialEq)]
pub struct Humanoid {
	/// Its Health as the bar draws it: MaxHealth while the bar's images load ([`BAR_LOADING`]).
	pub health: f64,
	pub max: f64,
	pub flashes: Vec<Flash>,
}

/// The least drop of Health, a share of MaxHealth, that flashes ([`super::chrome`]; a 0.751 client, automation/chrome-readings
/// 2026-12-20T211300: drops of 5, 5.1, 6, 8 and 10 % flash, of 1, 2, 3, 4, 4.5 and 4.9 % none).
const HURT_DROP: f64 = 0.05;

/// Whether a drop of Health from `before` flashes.
fn hurts(before: f64, health: f64, max: f64) -> bool {
	before - health >= HURT_DROP * max - 1e-9 && before > health
}

/// Roblox's own GUI at a moment of a recording of play: what r-interface is given to draw it.
#[derive(Clone, Debug, PartialEq)]
pub struct Chrome {
	pub device: Device,
	/// The local player's DisplayName (its Name when the recording has none; "Player", a client's default, without a
	/// local player).
	pub name: String,
	/// Its leaderstats as they are at the moment, in their order.
	pub stats: Vec<Stat>,
	/// The switches [`WINDOW`] frames before the moment ([`Switch::ALL`]'s order).
	pub switches: [bool; 4],
	/// Each switch turned since: (frames before the moment, the switch, on), oldest first.
	pub turns: Vec<(u32, Switch, bool)>,
	/// The local character's Humanoid, when it has a character with one.
	pub humanoid: Option<Humanoid>,
	/// Where in its recording it was read.
	#[doc(hidden)]
	pub origin: Origin,
}

impl Chrome {
	/// Whether `switch` is on at the moment.
	pub fn on(&self, switch: Switch) -> bool {
		self.on_before(switch, 0)
	}

	/// Whether `switch` was on `frames` frames before the moment.
	fn on_before(&self, switch: Switch, frames: u32) -> bool {
		self.turns.iter().rev().find(|(before, each, _)| *each == switch && *before >= frames).map_or(self.switches[switch.place()], |&(_, _, on)| on)
	}

	/// Where the top bar's band right of Roblox's buttons starts at the moment (GuiService.TopbarInset's left edge, where
	/// a TopbarSafeInsets ScreenGui is laid out): where the Unibar's right edge was a frame before, 164, 120 with chat off and
	/// between them while it moves (19 calls, alone and in trains, frame by frame in two 0.747 clients); 0 on a gamepad, which
	/// shows no buttons.
	pub fn band_start(&self) -> f32 {
		match self.device {
			Device::Gamepad => 0.0,
			_ => self.unibar(1).edge() as f32,
		}
	}

	/// The Unibar `frames` frames before the moment.
	#[doc(hidden)]
	pub fn unibar(&self, frames: u32) -> Unibar {
		let mut unibar = Unibar::settled(self.switches[Switch::Chat.place()]);
		for &(before, switch, on) in &self.turns {
			if switch == Switch::Chat && before >= frames {
				unibar.turn(on, -(before as i64));
			}
		}
		unibar.at(-(frames as i64))
	}

	/// What a client shows at the moment.
	#[doc(hidden)]
	pub fn shown(&self) -> Shown {
		let turned = |switch: Switch| (self.on(switch), self.turns.iter().rev().find(|(_, each, _)| *each == switch).map(|&(before, ..)| before));
		// (a call of Health's shows a frame later)
		let humanoid = self.humanoid.as_ref().filter(|_| self.on_before(Switch::Health, 1));
		Shown {
			unibar: match self.device {
				Device::Gamepad => UnibarShown::None,
				_ => self.unibar(0).shown(),
			},
			list: list_shown(self.device, turned(Switch::PlayerList), turned(Switch::TopbarEnabled)),
			health: humanoid.map(|humanoid| (humanoid.health, humanoid.max)),
			flash: humanoid.and_then(|humanoid| humanoid.flashes.last()).map_or(FlashShown::None, |flash| flash.shown()),
			stats: self.stats.iter().map(|stat| stat.value.clone()).collect(),
		}
	}

	/// Its picture told by what a client shows ([`Shown`]): its cache key, whichever r-interface draws it however.
	pub fn picture(&self) -> String {
		let Shown { unibar, list, health, flash, stats: _ } = self.shown();
		// (the name and the stats are the list's alone)
		let list = list.map(|list| {
			let stats: Vec<String> = self.stats.iter().map(|stat| format!("{} {} {}", stat.class, luau_string(&stat.name), stat.value.luau())).collect();
			format!("{list:?} {} {stats:?}", luau_string(&self.name))
		});
		format!("Roblox's own GUI {DRAWN}: {} {unibar:?} {list:?} {health:?} {flash:?}", self.device.name())
	}

	/// The fixture an r-interface of `timing` runs to draw it: a play-mode client whose engine is put in the state it starts from at
	/// its mount (frame 0: drawn as settled), then turns the switches in the frames a client did and is hit where the flash
	/// counts from, so that the frame r-interface draws at `--time 1` is the moment. The device heads it as a comment, so that the
	/// content says all r-interface is given. The DisplayName is written by the fixture: r-interface's engine environment
	/// (`R_INTERFACE_PLAYER_DISPLAY`) is its service's for life, and a run with another is drawn by a process of its own, half a
	/// second each.
	pub fn drawn_by(&self, timing: Timing) -> String {
		Script::of(self, timing).luau(false)
	}

	/// The number of the recorded frame it shows, 60 a second (`None`: between two of them, or not read from a recording).
	pub fn frame(&self) -> Option<i64> {
		let frames = self.origin.0.as_ref()?.0 as f64 * 60.0;
		((frames - frames.round()).abs() < 0.05).then(|| frames.round() as i64)
	}

	/// What it is at a later moment of its recording, should the local player's name, which stats it has and its character
	/// stay as they are here (for drawing a clip's frames ahead of them: one of another is drawn when its frame comes).
	pub fn later(&self, time: f32) -> Option<Chrome> {
		let (_, track) = self.origin.0.as_ref()?;
		let time = frame_at(&track.frames, time);
		let mut stats = self.stats.clone();
		for (stat, changes) in stats.iter_mut().zip(&track.stats) {
			if let Some((_, value)) = changes[..changes.partition_point(|(at, _)| *at <= time + 1e-6)].last() {
				stat.value = value.clone();
			}
		}
		Some(Chrome { device: self.device, name: self.name.clone(), stats, ..at(time, self.humanoid.is_some(), track) })
	}
}

/// What an r-interface build does with a run's calls and hits (render::r_interface::chrome_timing finds it out of the build). What a client
/// shows and a build does not by itself, the fixture makes it show, where it can.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Timing {
	/// It shows chat's switch a frame after a Heartbeat's call, as a client does (r-interface d828959 on).
	pub chat: bool,
	/// And Health's switch, and PlayerList and TopbarEnabled turned on (r-interface 301350c on).
	pub calls: bool,
	/// And the flash of every hit of a run but its first, and that of a drop found when Health is turned on: it follows
	/// Health while it is on (r-interface 301350c on).
	pub hits: bool,
	/// A hit while a flash comes up changes nothing, and one at its fullest holds it there, as in a client (r-interface 9817fc4 on).
	pub bursts: bool,
	/// Chat's calls add up while the Unibar moves, as in a client (r-interface 9817fc4 on).
	pub adds: bool,
}

/// The Unibar's right edge with chat, and what chat's button widens it by, GUI pixels. A 0.751 client's GuiService.TopbarInset
/// (automation/chrome-readings 2026-12-20T211300, two takes alike) rests at 164 and 120, and moves through every other one of
/// the steps below a frame after them: chat off or on alone, and turned back 4, 8 and 16 frames later from where it was.
const UNIBAR_EDGE: f64 = 164.0;
const CHAT_WIDTH: f64 = 44.0;
/// What its edge still has to go, the frames after a call turning chat off or on (the call's own first;
/// [`UNIBAR_SLOWER`] of it a frame after these), and where it rests: calls in between add up, and the edge is their sum cut
/// down to a whole pixel (r-interface's chrome.rs, fitted there on every width of 164 trains of calls in clients).
const UNIBAR_LEFT: [f64; 13] = [CHAT_WIDTH, 18.836, 15.157, 8.643, 5.879, 3.647, 2.341, 1.51, 0.992, 0.639, 0.357, 0.299, 0.232];
const UNIBAR_SLOWER: f64 = 0.64;
const UNIBAR_REST: f64 = 0.0027;
/// The edges an r-interface before 9817fc4 takes it through after a call, whatever an earlier one did (the call's own frame first; its
/// glyph comes or goes in the next): chat turned off, and on (d828959 on; v0.15.0 has 140 in the second and third).
const OFF_STEPS: [i32; 9] = [164, 138, 135, 128, 125, 123, 122, 121, 120];
const ON_STEPS: [i32; 23] = [120, 145, 148, 155, 158, 160, 161, 162, 163, 163, 163, 163, 163, 163, 163, 163, 163, 163, 163, 163, 163, 163, 164];

/// The Unibar after calls turning chat off and on.
#[derive(Clone, Debug)]
#[doc(hidden)]
pub struct Unibar {
	/// Whether chat is on, and the calls it still moves after: the frame each counts from, and on.
	on: bool,
	calls: Vec<(i64, bool)>,
	/// The frame it is looked at in.
	frame: i64,
}

impl Unibar {
	fn settled(on: bool) -> Self {
		Self { on, calls: Vec::new(), frame: 0 }
	}

	/// Chat turned in a Heartbeat of `frame`.
	fn turn(&mut self, on: bool, frame: i64) {
		self.frame = frame;
		if self.left().abs() <= UNIBAR_REST {
			self.calls.clear();
		}
		self.calls.push((frame, on));
		self.on = on;
	}

	fn at(mut self, frame: i64) -> Self {
		self.frame = frame;
		self
	}

	/// How far its edge is from where it settles.
	fn left(&self) -> f64 {
		let after = |age: usize| match UNIBAR_LEFT.get(age) {
			Some(&left) => left,
			None => UNIBAR_LEFT[UNIBAR_LEFT.len() - 1] * UNIBAR_SLOWER.powi((age - UNIBAR_LEFT.len()) as i32 + 1),
		};
		self.calls.iter().map(|&(from, on)| if on { -1.0 } else { 1.0 } * after((self.frame - from).max(0) as usize)).sum()
	}

	/// Its right edge.
	#[doc(hidden)]
	pub fn edge(&self) -> i32 {
		let (left, settled) = (self.left(), if self.on { UNIBAR_EDGE } else { UNIBAR_EDGE - CHAT_WIDTH });
		if left.abs() <= UNIBAR_REST { settled as i32 } else { (settled + left).floor() as i32 }
	}

	/// Whether chat's glyph shows: each call's comes or goes the frame after.
	fn glyph(&self) -> bool {
		let last = self.calls.iter().rev().find(|&&(from, _)| from < self.frame).map(|&(_, on)| on);
		last.or_else(|| self.calls.first().map(|&(_, on)| !on)).unwrap_or(self.on)
	}

	#[doc(hidden)]
	pub fn shown(&self) -> UnibarShown {
		UnibarShown::At(self.edge(), self.glyph())
	}
}

/// A write of the fixture's run, in a frame of it.
#[derive(Clone, Debug, PartialEq)]
enum Write {
	/// The Humanoid's Health and MaxHealth, from what they are, with no flash.
	Health { from: (f64, f64), to: (f64, f64) },
	/// A flash: a hit that leaves Health as it is.
	Flash,
	Turn(Switch, bool),
	/// A stat's value (its place in [`Chrome::stats`]).
	Stat(usize, StatValue),
}

type Writes = std::collections::BTreeMap<u32, Vec<Write>>;

impl Write {
	fn luau(&self) -> String {
		match self {
			Write::Health { from, to } => health_writes(*from, *to),
			Write::Flash => "Flash()".into(),
			Write::Turn(switch, on) => switch.call(*on),
			Write::Stat(index, value) => format!("Stats:GetChildren()[{}].Value = {}", index + 1, value.luau()),
		}
	}
}

/// Luau of a hit that leaves Health as it is ([`flash_value`]).
const FLASH_LUAU: &str = "\tlocal function Flash()
		local Health, Max = Humanoid.Health, Humanoid.MaxHealth
		Humanoid.Health = if Health > 0.9 * Max then 0.5 * Max else Max
		Humanoid.Health = Health
	end";

/// The Health a hit that leaves it as it is writes first: down (and back up), or up (and back down): one drop in all.
fn flash_value(health: f64, max: f64) -> f64 {
	if health > 0.9 * max { 0.5 * max } else { max }
}

impl StatValue {
	fn luau(&self) -> String {
		match self {
			StatValue::Number(number) => luau_number(*number),
			StatValue::Text(text) => luau_string(text),
			StatValue::Flag(flag) => flag.to_string(),
		}
	}
}

/// A run of a fixture: the state it starts in, and what it writes by the Heartbeat it is written in (each counts a frame, the
/// mount's first; r-interface draws `--time 1` after the 60th), for an r-interface build of `timing`.
#[derive(Clone)]
#[doc(hidden)]
pub struct Script<'a> {
	start: &'a Chrome,
	timing: Timing,
	writes: Writes,
}

impl<'a> Script<'a> {
	/// The run whose frame [`HEARTBEATS`] is `chrome`.
	#[doc(hidden)]
	pub fn of(chrome: &'a Chrome, timing: Timing) -> Self {
		let mut script = Script { start: chrome, timing, writes: Writes::new() };
		let now = HEARTBEATS as i64;
		let flash = chrome.humanoid.as_ref().filter(|_| chrome.on_before(Switch::Health, 1)).and_then(|humanoid| humanoid.flashes.last());
		if let Some(flash) = flash.filter(|flash| flash.shown() != FlashShown::None) {
			let start = now - flash.before;
			// the frames the flashes it is made of count from: those for one that is at its fullest in a frame and held there
			let held = |frame: i64| if timing.bursts { vec![frame - FLASH_RISE - 1, frame] } else { vec![frame - FLASH_RISE - 1] };
			// and for a fade that is at its ImageTransparency in one
			let faded = |frame: i64| {
				let frames = (flash.from * FLASH_LENGTH as f64).round() as i64;
				if flash.from == FlashShown::Fading(frames, false).transparency() { vec![frame - FLASH_FADE - frames] } else { held(frame - FLASH_HELD - frames) }
			};
			let starts = if flash.from <= 0.0 {
				// (nothing yet but the one it holds)
				if flash.before < 0 { vec![now - FLASH_RISE - 1] } else { held(start) }
			} else if flash.before >= FLASH_RISE || flash.from >= 1.0 {
				vec![start]
			} else if script.flash_frame(start, true) > now {
				// (nothing yet but the one that fades)
				faded(now)
			} else {
				// (a build whose hits are not late looks at the one that fades a frame later)
				[faded(start - timing.hits as i64), vec![start]].concat()
			};
			for start in starts {
				script.flash(start, 0, now);
			}
		}
		let chat: Vec<(u32, bool)> = chrome.turns.iter().filter(|(_, switch, _)| *switch == Switch::Chat).map(|&(before, _, on)| (before, on)).collect();
		let stand_in = if timing.adds || chat.len() < 2 { None } else { script.unibar_stand_in(&chat) };
		for &(before, switch, on) in &chrome.turns {
			// (Health's shows or not: the run starts with it as it shows, and a flash from before it was turned on is seen)
			if !(switch == Switch::Chat && stand_in.is_some() || switch == Switch::Health && before > 0) {
				script.turn(switch, on, now - before as i64, 0, now);
			}
		}
		if let Some((before, on)) = stand_in {
			script.turn(Switch::Chat, on, now - before as i64, 0, now);
		}
		script
	}

	/// The Heartbeat a hit is made in for a flash that counts from `start`: the run's first one, or one after another
	/// (`later`).
	fn flash_frame(&self, start: i64, later: bool) -> i64 {
		start + !(self.timing.hits && later) as i64
	}

	/// Has a flash count from frame `start`, if its Heartbeat is in (`drawn`, `to`].
	fn flash(&mut self, start: i64, drawn: i64, to: i64) {
		let later = self.writes.values().flatten().any(|write| *write == Write::Flash);
		let frame = self.flash_frame(start, later);
		if frame > drawn && frame <= to {
			self.writes.entry(frame as u32).or_default().push(Write::Flash);
		}
	}

	/// Turns a switch as a client's script does in a Heartbeat of `frame`, in the run's Heartbeat that shows it as the client
	/// does, if that is in (`drawn`, `to`]: in a client the list leaves in the frame of the call (and TopbarEnabled's false
	/// with it), everything else is one frame later than the call (the Unibar's first step, the list's first partial frame,
	/// the health bar gone or come), by itself with an r-interface of that timing.
	fn turn(&mut self, switch: Switch, on: bool, frame: i64, drawn: i64, to: i64) {
		let late = match (switch, on) {
			(Switch::PlayerList | Switch::TopbarEnabled, false) => false,
			(Switch::Chat, _) => !self.timing.chat,
			_ => !self.timing.calls,
		};
		let frame = frame + late as i64;
		if frame > drawn && frame <= to {
			self.writes.entry(frame as u32).or_default().push(Write::Turn(switch, on));
		}
	}

	/// The one call of chat, frames before the moment, after which an r-interface that takes each call's steps anew has the Unibar
	/// nearest to where it is after `calls`, its glyph as there: as far as it shows the same for the same Unibar (of the frames
	/// in which it is at one edge, the one nearest the last call's). v0.15.0 is taken for d828959: it has 140 for 145 and 148.
	fn unibar_stand_in(&self, calls: &[(u32, bool)]) -> Option<(u32, bool)> {
		let &(age, _) = calls.last()?;
		let unibar = self.start.unibar(0);
		let (edge, on) = (unibar.edge(), unibar.glyph());
		let steps = if on { ON_STEPS.as_slice() } else { OFF_STEPS.as_slice() };
		(1..steps.len()).min_by_key(|&at| ((steps[at] - edge).abs(), steps[at], at.abs_diff(age as usize))).map(|at| (at as u32, on))
	}

	/// Its fixture. One drawn frame by frame (`frames`) writes a property in each, so that r-interface draws each: it keeps the
	/// picture of a frame that wrote none (a health bar a switch turned off stayed in it until the next write).
	fn luau(&self, frames: bool) -> String {
		let start = self.start;
		let mut lines = vec![
			"-- Roblox's own GUI at a moment of a recording of play, drawn by r-interface for r-object (render::r_interface::render_chrome)".to_string(),
			format!("-- device {}", start.device.name()),
			"return function()".into(),
			"\tlocal Players = game:GetService(\"Players\")".into(),
			"\tlocal StarterGui = game:GetService(\"StarterGui\")".into(),
			"\tlocal Player = Players.LocalPlayer".into(),
			format!("\tPlayer.DisplayName = {}", luau_string(&start.name)),
		];
		if !start.stats.is_empty() {
			lines.push("\tlocal Stats = Instance.new(\"Folder\")".into());
			lines.push("\tStats.Name = \"leaderstats\"".into());
			for stat in &start.stats {
				lines.push(format!("\tdo local Stat = Instance.new(\"{}\") Stat.Name = {} Stat.Value = {} Stat.Parent = Stats end", stat.class, luau_string(&stat.name), stat.value.luau()));
			}
			lines.push("\tStats.Parent = Player".into());
		}
		if let Some(humanoid) = &start.humanoid {
			lines.push("\tlocal Character = Instance.new(\"Model\")".into());
			lines.push("\tCharacter.Name = Player.Name".into());
			lines.push("\tlocal Humanoid = Instance.new(\"Humanoid\")".into());
			lines.push("\tHumanoid.Parent = Character".into());
			lines.push("\tCharacter.Parent = workspace".into());
			// (its health before the health bar follows it: no hit; written twice, so that a build that follows every write has
			// met it)
			lines.push(format!("\tHumanoid.MaxHealth = {}", luau_number(humanoid.max)));
			lines.push(format!("\tHumanoid.Health = {}", luau_number(0.5 * humanoid.health)));
			lines.push(format!("\tHumanoid.Health = {}", luau_number(humanoid.health)));
			lines.push("\tPlayer.Character = Character".into());
			if self.flashes() {
				lines.push(FLASH_LUAU.into());
			}
		}
		// (a build that follows Health while it is on has the character before Health goes off)
		lines.extend(Switch::ALL.into_iter().zip(self.switches()).filter(|(_, on)| !on).map(|(switch, _)| format!("\t{}", switch.call(false))));
		if !self.writes.is_empty() || frames {
			if frames {
				lines.push("\tlocal Drawn = Instance.new(\"IntValue\")".into());
			}
			lines.push("\tlocal Changes = {".into());
			for (frame, writes) in &self.writes {
				lines.push(format!("\t\t[{frame}] = function() {} end,", writes.iter().map(Write::luau).collect::<Vec<_>>().join(" ")));
			}
			lines.push("\t}".into());
			lines.push("\tlocal Frame = 0".into());
			lines.push("\tlocal Connection = game:GetService(\"RunService\").Heartbeat:Connect(function()".into());
			lines.push("\t\tFrame += 1".into());
			if frames {
				lines.push("\t\tDrawn.Value = Frame".into());
			}
			lines.push("\t\tlocal Change = Changes[Frame]".into());
			lines.push("\t\tif Change then Change() end".into());
			lines.push("\tend)".into());
			lines.push("\treturn function() Connection:Disconnect() end".into());
		} else {
			lines.push("\treturn function() end".into());
		}
		lines.push("end".into());
		lines.join("\n") + "\n"
	}

	/// Whether a write of it flashes.
	fn flashes(&self) -> bool {
		self.writes.values().flatten().any(|write| *write == Write::Flash)
	}

	/// The switches as it starts: [`Chrome::switches`], but Health's as it shows at the moment, and chat's as the first call of
	/// it that the run makes leaves it.
	fn switches(&self) -> [bool; 4] {
		let mut switches = self.start.switches;
		switches[Switch::Health.place()] = self.start.on_before(Switch::Health, 1);
		let first = self.writes.values().flatten().find_map(|write| match write {
			Write::Turn(Switch::Chat, on) => Some(*on),
			_ => None,
		});
		if let Some(on) = first {
			switches[Switch::Chat.place()] = !on;
		}
		switches
	}

	/// What it shows after its Heartbeat `heartbeat`.
	#[doc(hidden)]
	pub fn shown(&self, heartbeat: u32) -> Shown {
		let start = self.start;
		let mut switches = self.switches().map(|on| (on, None));
		let mut unibar = Unibar::settled(switches[Switch::Chat.place()].0);
		let mut stats: Vec<StatValue> = start.stats.iter().map(|stat| stat.value.clone()).collect();
		let mut body = start.humanoid.as_ref().map(|humanoid| Body { timing: self.timing, health: humanoid.health, max: humanoid.max, seen: humanoid.health, hit: None });
		for (&frame, writes) in self.writes.range(..=heartbeat) {
			for write in writes {
				// (a build that follows Health while it is on sees a call of the same Heartbeat a frame later)
				let showing = match switches[Switch::Health.place()] {
					(on, Some(turned)) if turned == frame => !on,
					(on, _) => on,
				};
				match (write, &mut body) {
					(Write::Turn(switch, on), body) => {
						let at = &mut switches[switch.place()];
						if at.0 != *on {
							*at = (*on, Some(frame));
							match (switch, body) {
								(Switch::Chat, _) => unibar.turn(*on, frame as i64),
								(Switch::Health, Some(body)) if self.timing.hits && *on => body.see(frame as i64, 1),
								_ => {}
							}
						}
					}
					(Write::Stat(index, value), _) => {
						if let Some(stat) = stats.get_mut(*index) {
							*stat = value.clone();
						}
					}
					(Write::Health { from, to }, Some(body)) => {
						body.max = from.1.max(to.1);
						for health in health_steps(*from, *to) {
							body.write(frame as i64, health, showing);
						}
						body.max = to.1;
					}
					(Write::Flash, Some(body)) => {
						let health = body.health;
						body.write(frame as i64, flash_value(health, body.max), showing);
						body.write(frame as i64, health, showing);
					}
					(_, None) => {}
				}
			}
		}
		// (a build that shows calls late counts from the frame after)
		let turned = |switch: Switch, late: bool| {
			let (on, turned): (bool, Option<u32>) = switches[switch.place()];
			(on, turned.map(|frame| heartbeat + !late as u32 - frame))
		};
		// (a build that shows a call of Health's a frame late has it as it was in the call's own frame)
		let shows = match switches[Switch::Health.place()] {
			(on, Some(turned)) if self.timing.calls && turned == heartbeat => !on,
			(on, _) => on,
		};
		let body = body.filter(|_| shows);
		Shown {
			unibar: match start.device {
				Device::Gamepad => UnibarShown::None,
				_ if self.timing.adds => unibar.at(heartbeat as i64).shown(),
				_ => {
					let (on, age) = turned(Switch::Chat, self.timing.chat);
					UnibarShown::Turned(on, age.filter(|age| *age < TURN_SETTLED))
				}
			},
			list: list_shown(start.device, turned(Switch::PlayerList, self.timing.calls), turned(Switch::TopbarEnabled, self.timing.calls)),
			health: body.as_ref().map(|body| (body.health, body.max)),
			flash: body.map_or(FlashShown::None, |body| body.flash(heartbeat as i64)),
			stats,
		}
	}
}

/// What r-interface draws of a run in a frame follows from this alone (native/src/engine/chrome.rs `update`: pure in the switches
/// and how long ago they turned, the Unibar, the Humanoid's health, the flash and the stats): two runs alike in it draw the
/// same picture.
#[derive(Clone, Debug, PartialEq)]
#[doc(hidden)]
pub struct Shown {
	#[doc(hidden)]
	pub unibar: UnibarShown,
	/// [`list_shown`].
	list: Option<(Option<u32>, Option<u32>)>,
	/// The Humanoid's Health and MaxHealth, while Health shows.
	#[doc(hidden)]
	pub health: Option<(f64, f64)>,
	#[doc(hidden)]
	pub flash: FlashShown,
	stats: Vec<StatValue>,
}

/// The Unibar as it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
#[doc(hidden)]
pub enum UnibarShown {
	/// A gamepad shows none.
	None,
	/// Its right edge, and whether chat's glyph shows.
	At(i32, bool),
	/// Chat's switch and the frames since it turned (an r-interface that takes each call's steps anew).
	Turned(bool, Option<u32>),
}

/// The player list as it shows after PlayerList and TopbarEnabled turned (on, the frames since a call showed): hidden with
/// either off, and in the frame a call is made in that turns one on; else the frames since each turned, while it moves for it
/// ([`TURN_SETTLED`]). Only a desktop shows one.
fn list_shown(device: Device, list: (bool, Option<u32>), topbar: (bool, Option<u32>)) -> Option<(Option<u32>, Option<u32>)> {
	let shows = |(on, age): (bool, Option<u32>)| on && age != Some(0);
	let moves = |(_, age): (bool, Option<u32>)| age.filter(|age| *age < TURN_SETTLED);
	(device == Device::Desktop && shows(list) && shows(topbar)).then(|| (moves(list), moves(topbar)))
}

/// A Humanoid as an r-interface build follows its health: its Health and MaxHealth, the Health it saw last, the frame its last flash
/// counts from and the transparency that one comes up from.
struct Body {
	timing: Timing,
	health: f64,
	max: f64,
	seen: f64,
	hit: Option<(i64, f64)>,
}

impl Body {
	/// Health written in Heartbeat `frame` (`showing`: whether a build that follows Health while it is on sees it).
	fn write(&mut self, frame: i64, health: f64, showing: bool) {
		if health != self.health {
			self.health = health;
			if showing || !self.timing.hits {
				self.see(frame, 0);
			}
		}
	}

	/// The build finds Health as it is, in Heartbeat `frame`: a drop flashes, counting from that frame (`later` frames later),
	/// a run's first a frame sooner; by a build whose flashes are not late, always from the frame before.
	fn see(&mut self, frame: i64, later: i64) {
		let before = std::mem::replace(&mut self.seen, self.health);
		if !hurts(before, self.health, self.max) {
			return;
		}
		let start = if self.timing.hits { frame + later } else { frame - 1 };
		// (the frame it looks at an earlier flash in)
		let looked = if self.timing.bursts { start - 1 } else { frame - 1 };
		if self.timing.bursts && self.hit.is_some_and(|(hit, from)| from > 0.0 && (looked - hit).max(0) < FLASH_RISE) {
			return;
		}
		let first = self.timing.hits && self.hit.is_none();
		let from = self.flash(looked).transparency();
		self.hit = Some((start - first as i64, from));
	}

	fn flash(&self, frame: i64) -> FlashShown {
		self.hit.map_or(FlashShown::None, |(hit, from)| FlashShown::of(frame - hit, from, self.timing.bursts))
	}
}

/// Frames of a recording that show the same state, the first and last of them.
#[derive(Clone, Copy, Debug)]
pub struct Stretch<'a> {
	pub first: i64,
	pub last: i64,
	pub chrome: &'a Chrome,
}

/// Several states drawn by one run of one fixture.
#[derive(Debug)]
pub struct Run {
	pub fixture: String,
	/// The stretches it draws, by their place in the list, and the frame that shows each, from the first drawn (which is
	/// the run's after [`WINDOW`] Heartbeats) on.
	pub drawn: Vec<(usize, u32)>,
	/// The frames it draws.
	pub frames: u32,
}

/// Frames a run draws for nothing (those between two states asked for) before a run of its own costs less: a run starts
/// with 60 frames not drawn and a VM (20-30 ms), a frame drawn for nothing takes 2-4 ms.
const GAP: i64 = 10;

/// The fewest runs that draw `stretches` (in order, each state once) with an r-interface of `timing`, at most `most` frames each. A
/// run starts in its first state and makes what the states after it show change in the frames they do; a state it would not
/// show exactly as that state's own fixture does ([`Shown`]) starts a run of its own.
pub fn runs(stretches: &[Stretch], most: u32, timing: Timing) -> Vec<Run> {
	let mut runs: Vec<Drawing> = Vec::new();
	for (index, stretch) in stretches.iter().enumerate() {
		if runs.last_mut().is_some_and(|run| run.take(index, stretch, most)) {
			continue;
		}
		// (a state that stays, drawn in the frame nearest the next state's; a frame sooner where only that lets the run draw the
		// next one too: a session's first flash, first drawn a frame after its hit, is made in the hit's own frame, which the run
		// must then not draw)
		let chrome = stretch.chrome;
		let stays = chrome.turns.is_empty() && chrome.humanoid.as_ref().is_none_or(|humanoid| humanoid.flashes.is_empty());
		let next = stretches.get(index + 1).filter(|next| stays && next.first > stretch.last && next.first - stretch.last <= GAP);
		let origin = match next {
			Some(next) => {
				let joins = |origin: i64| Drawing::new(chrome, timing, index, origin).take(index + 1, next, most);
				if stretch.first < stretch.last && !joins(stretch.last) && joins(stretch.last - 1) { stretch.last - 1 } else { stretch.last }
			}
			None => stretch.first,
		};
		runs.push(Drawing::new(chrome, timing, index, origin));
	}
	runs.into_iter().map(Drawing::finish).collect()
}

/// A run being put together.
struct Drawing<'a> {
	script: Script<'a>,
	/// The recorded frame its Heartbeat [`HEARTBEATS`] is.
	origin: i64,
	/// The last recorded frame it draws, and the stats and Health and MaxHealth in it.
	last: i64,
	stats: Vec<StatValue>,
	health: Option<(f64, f64)>,
	drawn: Vec<(usize, u32)>,
}

impl<'a> Drawing<'a> {
	/// A run that draws the state of stretch `index`, `chrome`, in recorded frame `origin`.
	fn new(chrome: &'a Chrome, timing: Timing, index: usize, origin: i64) -> Self {
		Drawing { script: Script::of(chrome, timing), origin, last: origin, stats: chrome.stat_values(), health: chrome.health(), drawn: vec![(index, 0)] }
	}

	/// Draws `stretch` too, in its first frame, when the run, given what happened since the last frame it draws, shows there
	/// what the state's own fixture does.
	fn take(&mut self, index: usize, stretch: &Stretch, most: u32) -> bool {
		let (frame, chrome) = (stretch.first, stretch.chrome);
		let start = self.script.start;
		let same_stats = start.stats.len() == chrome.stats.len() && start.stats.iter().zip(&chrome.stats).all(|(a, b)| a.class == b.class && a.name == b.name);
		if frame <= self.last || frame - self.last > GAP || frame - self.origin >= most as i64 || start.device != chrome.device || start.name != chrome.name || !same_stats || start.humanoid.is_some() != chrome.humanoid.is_some() {
			return false;
		}
		let later = (frame - self.origin) as u32;
		let at = HEARTBEATS + later;
		let (drawn, now) = (HEARTBEATS as i64 + self.last - self.origin, at as i64);
		let mut script = self.script.clone();
		for &(before, switch, on) in &chrome.turns {
			script.turn(switch, on, now - before as i64, drawn, now);
		}
		let (stats, health) = (chrome.stat_values(), chrome.health());
		if let (Some(from), Some(to)) = (self.health, health)
			&& from != to
		{
			script.writes.entry(at).or_default().push(Write::Health { from, to });
		}
		for flash in chrome.humanoid.iter().flat_map(|humanoid| &humanoid.flashes) {
			// (one that is held is nothing to a build that would start it anew)
			if flash.from > 0.0 || script.timing.bursts {
				script.flash(now - flash.before, drawn, now);
			}
		}
		for (place, (was, now)) in self.stats.iter().zip(&stats).enumerate() {
			if was != now {
				script.writes.entry(at).or_default().push(Write::Stat(place, now.clone()));
			}
		}
		if script.shown(at) != Script::of(chrome, script.timing).shown(HEARTBEATS) {
			return false;
		}
		self.script = script;
		self.stats = stats;
		self.health = health;
		self.last = frame;
		self.drawn.push((index, later));
		true
	}

	fn finish(self) -> Run {
		Run { fixture: self.script.luau(true), drawn: self.drawn, frames: (self.last - self.origin) as u32 + 1 }
	}
}

impl Chrome {
	fn stat_values(&self) -> Vec<StatValue> {
		self.stats.iter().map(|stat| stat.value.clone()).collect()
	}

	/// The Humanoid's Health and MaxHealth.
	fn health(&self) -> Option<(f64, f64)> {
		self.humanoid.as_ref().map(|humanoid| (humanoid.health, humanoid.max))
	}
}

/// The step a Health and MaxHealth go down to others by so that no write of it flashes ([`HURT_DROP`], of the larger
/// MaxHealth), when one write would.
fn health_step(from: (f64, f64), to: (f64, f64)) -> Option<f64> {
	let max = from.1.max(to.1);
	let step = 0.04 * max;
	(hurts(from.0, to.0, max) && step > 0.0 && (from.0 - to.0) / step < 1000.0).then_some(step)
}

/// The Healths [`health_writes`] writes, in order.
fn health_steps(from: (f64, f64), to: (f64, f64)) -> Vec<f64> {
	let mut steps = Vec::new();
	if let Some(step) = health_step(from, to) {
		let mut value = from.0;
		while value >= to.0 {
			steps.push(value);
			value -= step;
		}
	}
	steps.push(to.0);
	steps
}

/// Luau that takes the Humanoid's Health and MaxHealth from what they are to others with no flash ([`health_steps`]), under
/// the larger MaxHealth.
fn health_writes(from: (f64, f64), to: (f64, f64)) -> String {
	let health = match health_step(from, to) {
		Some(step) => format!("for V = Humanoid.Health, {health}, {step} do Humanoid.Health = V end Humanoid.Health = {health}", health = luau_number(to.0), step = luau_number(-step)),
		None => format!("Humanoid.Health = {}", luau_number(to.0)),
	};
	let max = format!("Humanoid.MaxHealth = {}", luau_number(to.1));
	match to.1.partial_cmp(&from.1) {
		Some(std::cmp::Ordering::Equal) => health,
		Some(std::cmp::Ordering::Less) => format!("{health} {max}"),
		_ => format!("{max} {health}"),
	}
}

/// A Luau string literal of `text`.
#[doc(hidden)]
pub fn luau_string(text: &str) -> String {
	let mut out = String::with_capacity(text.len() + 2);
	out.push('"');
	for character in text.chars() {
		match character {
			'"' => out.push_str("\\\""),
			'\\' => out.push_str("\\\\"),
			'\n' => out.push_str("\\n"),
			'\r' => out.push_str("\\r"),
			'\t' => out.push_str("\\t"),
			character if (character as u32) < 0x20 || character as u32 == 0x7f => out.push_str(&format!("\\{}", character as u32)),
			character => out.push(character),
		}
	}
	out.push('"');
	out
}

/// A Luau number literal of `value` that reads back to it.
#[doc(hidden)]
pub fn luau_number(value: f64) -> String {
	if value.is_nan() {
		"(0 / 0)".into()
	} else if value.is_infinite() {
		if value > 0.0 { "math.huge".into() } else { "-math.huge".into() }
	} else {
		format!("{value:?}")
	}
}

/// The instance under the document's root of this class (a recording's `~Players`, `~StarterGui`).
#[doc(hidden)]
pub fn root_child(document: &Document, class: &str) -> Option<Ref> {
	let dom = &document.dom;
	dom.root().children().iter().copied().find(|&child| dom.get_by_ref(child).is_some_and(|instance| instance.class == class))
}

/// Whether a recording of play keeps its Humanoids' live Health (r-engine since R1, whose client recordings also keep a root
/// `~StarterGui`): `Health_XML` is then the Health a Humanoid held at its first frame, and the playback sets `Health`
/// where it changes; an older recording wrote the engine's default.
pub fn keeps_live_health(document: &Document) -> bool {
	root_child(document, "StarterGui").is_some()
}

/// A stat's value and class as the player list reads it; None for a class the list leaves out.
#[doc(hidden)]
pub fn stat(instance: &Instance) -> Option<Stat> {
	// (a constrained value keeps its value as ConstrainedValue, `value` in the file; a playback's set writes Value)
	let read = |names: &[&str]| names.iter().find_map(|name| instance.properties.get(&rbx_dom_weak::ustr(name)));
	let numeric = |variant: Option<&Variant>| match variant {
		Some(Variant::Float32(value)) => *value as f64,
		Some(Variant::Float64(value)) => *value,
		Some(Variant::Int32(value)) => *value as f64,
		Some(Variant::Int64(value)) => *value as f64,
		_ => 0.0,
	};
	let (class, value) = match instance.class.as_str() {
		"IntValue" => ("IntValue", StatValue::Number(numeric(read(&["Value"])))),
		"IntConstrainedValue" => ("IntValue", StatValue::Number(numeric(read(&["Value", "ConstrainedValue", "value"])))),
		"NumberValue" => ("NumberValue", StatValue::Number(numeric(read(&["Value"])))),
		"DoubleConstrainedValue" => ("NumberValue", StatValue::Number(numeric(read(&["Value", "ConstrainedValue", "value"])))),
		"StringValue" => ("StringValue", StatValue::Text(match read(&["Value"]) {
			Some(Variant::String(text)) => text.clone(),
			_ => String::new(),
		})),
		"BoolValue" => ("BoolValue", StatValue::Flag(matches!(read(&["Value"]), Some(Variant::Bool(true))))),
		_ => return None,
	};
	Some(Stat { class, name: instance.name.to_string(), value })
}

/// A value of the recording's over time: the file's, and its changes by their times, oldest first.
#[derive(Debug)]
#[doc(hidden)]
pub struct Steps<T> {
	#[doc(hidden)]
	pub file: T,
	#[doc(hidden)]
	pub changes: Vec<(f32, T)>,
}

impl<T: Copy> Steps<T> {
	#[doc(hidden)]
	pub fn at(&self, time: f32) -> T {
		match self.changes.partition_point(|(at, _)| *at <= time + 1e-6) {
			0 => self.file,
			count => self.changes[count - 1].1,
		}
	}
}

/// A recording's frames and every change of what its GUI is read from, at the frames they happen in: each moment's GUI is
/// read from it, and the moments' after it ([`Chrome::later`]).
#[derive(Debug)]
pub struct Track {
	#[doc(hidden)]
	pub frames: Vec<f32>,
	/// The switches ([`Switch::ALL`]'s order).
	#[doc(hidden)]
	pub switches: [Steps<bool>; 4],
	/// Health and MaxHealth of the Humanoid of the local player's character, whichever it is then.
	#[doc(hidden)]
	pub health: Steps<Option<(f64, f64)>>,
	/// Each stat's values by their times ([`Chrome::stats`]' order).
	#[doc(hidden)]
	pub stats: Vec<Vec<(f32, StatValue)>>,
	/// Every flash of the recording, by the time of what makes it: the frame it counts from, in 60ths of a second, and
	/// [`Flash::from`].
	#[doc(hidden)]
	pub flashes: Vec<(f32, f64, f64)>,
	/// When the health bar first shows ([`BAR_LOADING`]).
	#[doc(hidden)]
	pub bar_from: Option<f32>,
}

impl Track {
	fn switch(&self, switch: Switch) -> &Steps<bool> {
		&self.switches[switch.place()]
	}
}

/// The frames of 60ths of a second between two of their times, what is a quarter of a frame off one taken for it.
#[doc(hidden)]
pub fn frames_between(from: f64, to: f64) -> i64 {
	(to - from + 0.25).floor() as i64
}

/// The Health and MaxHealth a client's health bar holds before the local player's first character (its top bar's
/// `InitialHealth`). The character's coming is a change of health like any other, so one with 95 or less flashes; while the
/// player has no character the bar keeps the last one's (R15, 0.747 clients: a character at 50 of 100 or 90 of 1000 coming
/// to none flashes, one at 60 coming after one at 40 and none between does not).
const INITIAL_HEALTH: f64 = 100.0;

/// A recording's flashes ([`Flash`]), from its Health's switch and the local character's health over time. A client's recording
/// starts as the client joins (r-engine), so its first flash is the client's first.
#[doc(hidden)]
pub fn flashes(switch: &Steps<bool>, health: &Steps<Option<(f64, f64)>>) -> Vec<(f32, f64, f64)> {
	let mut times: Vec<f32> = switch.changes.iter().map(|(at, _)| *at).chain(health.changes.iter().map(|(at, _)| *at)).collect();
	times.sort_by(f32::total_cmp);
	// what the bar sees at each: the switch and the health (a character the recording starts with comes in its first frame,
	// before what that frame changes)
	let start = health.file.map(|state| (0.0, Some(state), switch.file));
	let seen = start.into_iter().chain(times.into_iter().map(|time| (time, health.at(time + SLACK), switch.at(time + SLACK))));
	let mut flashes: Vec<(f32, f64, f64)> = Vec::new();
	// what a client's health script followed last (it follows Health while it is on, and looks again when it is turned on), and
	// the MaxHealth its bar holds, which a drop it follows counts against (the bar takes a Humanoid's Health before its
	// MaxHealth: a character at 90 of 1000 coming to none flashes)
	let mut followed = INITIAL_HEALTH;
	let mut bar_max = INITIAL_HEALTH;
	let mut was_on = switch.file;
	for (time, state, on) in seen {
		let found = on && !was_on;
		let Some((health, max)) = state else {
			was_on = on;
			continue;
		};
		// (a call shows a frame later: in the one that turns Health off it is followed yet)
		if on || was_on {
			// (one found as Health is turned on counts against the MaxHealth there is then)
			if hurts(followed, health, if found { max } else { bar_max }) {
				let start = time as f64 * 60.0 + found as u8 as f64;
				let from = match flashes.last() {
					None => Some(1.0),
					Some(&(_, last, from)) => {
						// (it looks at the flash there is in the frame before)
						let flash = Flash { before: frames_between(last, start - 1.0), from };
						let comes_up = from > 0.0 && flash.before < FLASH_RISE;
						(!comes_up).then(|| flash.shown().transparency())
					}
				};
				if let Some(from) = from {
					// (the first is a frame ahead of the others)
					flashes.push((time, start - flashes.is_empty() as u8 as f64, from));
				}
			}
			followed = health;
		}
		bar_max = max;
		was_on = on;
	}
	flashes
}

/// The time the health bar first shows in a recording: the local character's Health below its MaxHealth while Health's switch
/// shows (a frame after a call turns it on).
#[doc(hidden)]
pub fn bar_from(switch: &Steps<bool>, health: &Steps<Option<(f64, f64)>>) -> Option<f32> {
	let mut times: Vec<f32> = health.file.map(|_| 0.0).into_iter().chain(health.changes.iter().map(|(at, _)| *at)).chain(switch.changes.iter().map(|(at, _)| *at + FRAME)).collect();
	times.sort_by(f32::total_cmp);
	times.into_iter().find(|&time| switch.at(time - FRAME + SLACK) && health.at(time + SLACK).is_some_and(|(health, max)| health < max))
}

/// Where in a recording a chrome was read: its frame's time, and the recording's [`Track`]. Any two are equal: what a
/// chrome shows is in its other fields (a clip's frame that shows the same draws the same).
#[derive(Clone, Debug, Default)]
#[doc(hidden)]
pub struct Origin(#[doc(hidden)] pub Option<(f32, Arc<Track>)>);

impl PartialEq for Origin {
	fn eq(&self, _: &Self) -> bool {
		true
	}
}

/// The frame a moment shows: the last of `frames` at or before it.
fn frame_at(frames: &[f32], time: f32) -> f32 {
	match frames.partition_point(|&frame| frame <= time + 1e-6) {
		0 => time,
		count => frames[count - 1],
	}
}

/// The Humanoid right in a character, in the document as it is.
#[doc(hidden)]
pub fn humanoid_in(document: &Document, character: Ref) -> Option<Ref> {
	let dom = &document.dom;
	dom.get_by_ref(character)?.children().iter().copied().find(|&child| dom.get_by_ref(child).is_some_and(|instance| instance.class == "Humanoid"))
}

/// A Humanoid over the recording: what it is in, and its Health and MaxHealth.
#[doc(hidden)]
pub struct HumanoidSteps {
	#[doc(hidden)]
	pub parent: Steps<Ref>,
	#[doc(hidden)]
	pub health: Steps<f64>,
	#[doc(hidden)]
	pub max: Steps<f64>,
}

/// The switches and the Humanoid of a chrome at a frame's time, from the recording over the [`WINDOW`] frames before it
/// (its device, name and stats left for the caller).
#[doc(hidden)]
pub fn at(time: f32, has_humanoid: bool, track: &Arc<Track>) -> Chrome {
	// the samples' times: WINDOW frames before that frame, ..., that frame
	let sample = |before: u32| time - before as f32 * FRAME + SLACK;
	let switch_at = |switch: Switch, before: u32| track.switch(switch).at(sample(before));
	let mut switches = Switch::ALL.map(|switch| switch_at(switch, WINDOW));
	let mut turns = Vec::new();
	for switch in Switch::ALL {
		let mut was = switch_at(switch, WINDOW);
		for before in (0..WINDOW).rev() {
			let now = switch_at(switch, before);
			if now != was {
				turns.push((before, switch, now));
				was = now;
			}
		}
	}
	turns.sort_by_key(|&(before, ..)| std::cmp::Reverse(before));
	let humanoid = has_humanoid.then(|| {
		let (mut health, max) = track.health.at(sample(0)).unwrap_or((100.0, 100.0));
		// (the bar is not drawn while its images load: as at full health, which a client shows no bar at)
		if track.bar_from.is_some_and(|from| (0..BAR_LOADING).contains(&frames_between(from as f64 * 60.0, time as f64 * 60.0))) {
			health = max;
		}
		let known = &track.flashes[..track.flashes.partition_point(|(at, ..)| *at <= sample(0) + 1e-6)];
		let flashes = known
			.iter()
			.enumerate()
			.map(|(index, &(_, start, from))| (index, Flash { before: frames_between(start, time as f64 * 60.0), from }))
			// (the session's first is not drawn while the overlay's image loads)
			.filter(|&(index, flash)| flash.before < FLASH_SETTLED && !(index == 0 && flash.before <= FLASH_LOADING))
			.map(|(_, flash)| flash)
			.collect();
		Humanoid { health, max, flashes }
	});
	// (what no longer moves is where the fixture starts: a frame's GUI then depends on few frames before it; a call of chat's
	// moves the Unibar on from where the one before has it)
	let mut moves_from = 0;
	let chat: Vec<u32> = turns.iter().rev().filter(|(_, switch, _)| *switch == Switch::Chat).map(|&(before, ..)| before).take_while(|&before| before - std::mem::replace(&mut moves_from, before) < TURN_SETTLED).collect();
	turns.retain(|&(before, switch, on)| {
		let moves = if switch == Switch::Chat { chat.contains(&before) } else { before < TURN_SETTLED };
		if !moves {
			switches[switch.place()] = on;
		}
		moves
	});
	Chrome { device: Device::Desktop, name: String::new(), stats: Vec::new(), switches, turns, humanoid, origin: Origin(Some((time, track.clone()))) }
}

