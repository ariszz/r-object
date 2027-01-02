//! ParticleEmitters: where particles spawn and every property of their look and motion (notes/render.md
//! "Particles"). The renderer simulates them; nothing here is random.

use glam::{Affine3A, Mat3, Vec2, Vec3, Vec3A};
use rbx_dom_weak::Instance;
use rbx_dom_weak::types::{Ref, Variant};

use super::load::Document;
use super::props;
use crate::render::particles::in_scene::Flight;

/// A NumberSequence's keypoints: (time 0..1, value, envelope).
pub type NumberKeys = Vec<(f32, f32, f32)>;

/// An emitter makes at most this many particles a second whatever its Rate, as Roblox documents
/// (vfx-emitter: an effect's interior at Rate 400, 2000 and 11250 for 0.3 s leaves the same
/// 1,344 / 1,356 / 1,522 dark pixels in Studio, where r-object drew 1,304 / 6,447 / 20,818; at 200, 300,
/// 400, 500 and 800 Studio's grow to 400-500 and stop). 238 of one game's running emitters ask for more.
#[doc(hidden)]
pub const MAX_RATE: f32 = 400.0;

/// An emitter's Lifetime where its file has none.
const LIFETIME: (f32, f32) = (5.0, 10.0);

/// The most columns or rows a Custom flipbook grid is read with.
const MAX_FLIPBOOK_SIZE: i32 = 1024;

/// How far a box of [`ParticleEmitter::reach`] comes at least, each way: an emitter of Size 0.999 on an Attachment ties with any smaller one, one
/// of Size 1 lies under them.
#[doc(hidden)]
pub const LEAST: f32 = 0.9995;

/// How far `point` is from the box from `low` to `high`, 0 within it.
pub fn from_box((low, high): (Vec3, Vec3), point: Vec3) -> f32 {
	(low - point).max(point - high).max(Vec3::ZERO).length()
}

/// The most light a ParticleEmitter's particle emits per channel, as every surface: what Roblox's scene target holds
/// (shaders/common.wgsl EXPOSED_CAP; notes/render.md "Particles": particle-bright).
pub const EMISSION_CAP: f32 = crate::render::scene_scale::SCENE_CAP;

/// What an emitter takes of a view's room for 16,000 particles (render::particles::crowded_out). A legacy effect's systems are fits with other
/// numbers of particles than a client's, but take its room (legacy.rs `System::room`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
	pub takes: Takes,
	/// How many places after its own among the emitters its turn comes when several are as near (below 0: before). Systems of one effect with
	/// the same turn stay or go together.
	pub later: i32,
	/// The half side of the box that says when its turn comes, in place of `reach`'s.
	pub half: Option<f32>,
}

/// How many particles an emitter takes of that room.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Takes {
	/// This many for each of its own.
	Each(f32),
	/// This many as long as it has any: for a system of so few that how many are out goes up and down by a third.
	All(f32),
}

impl Room {
	/// A ParticleEmitter's.
	pub const OWN: Room = Room { takes: Takes::Each(1.0), later: 0, half: None };

	/// What it takes with `rated` particles of its Rate out, of which a view draws this `share`, and `sent` of its bursts.
	pub fn taken(&self, [rated, sent]: [usize; 2], share: f32) -> f32 {
		match self.takes {
			Takes::Each(each) => ((rated as f32 * share).round() as usize + sent) as f32 * each,
			Takes::All(all) => {
				if rated + sent > 0 {
					all * share
				} else {
					0.0
				}
			}
		}
	}
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParticleEmitter {
	pub path: String,
	/// Where particles spawn: the parent part's CFrame (its shape spans `size`), or an Attachment's
	/// world CFrame with a zero size.
	pub cframe: Affine3A,
	pub size: Vec3,
	/// Parented to an Attachment (or Bone): particles leave from a point.
	pub attachment: bool,
	pub enabled: bool,
	/// Particles per second.
	pub rate: f32,
	/// NumberRange (min, max), seconds.
	pub lifetime: (f32, f32),
	/// Studs per second.
	pub speed: (f32, f32),
	/// Degrees about the two axes across the emission direction.
	pub spread_angle: Vec2,
	/// World studs per second².
	pub acceleration: Vec3,
	pub drag: f32,
	pub velocity_inheritance: f32,
	pub locked_to_part: bool,
	/// `Enum.NormalId` of the face particles leave from.
	pub emission_direction: u32,
	/// `Enum.ParticleEmitterShape`: 0 Box, 1 Sphere, 2 Cylinder, 3 Disc.
	pub shape: u32,
	/// `Enum.ParticleEmitterShapeInOut`: 0 Outward, 1 Inward, 2 InAndOut.
	pub shape_in_out: u32,
	/// `Enum.ParticleEmitterShapeStyle`: 0 Volume, 1 Surface.
	pub shape_style: u32,
	pub shape_partial: f32,
	/// Degrees, and degrees per second.
	pub rotation: (f32, f32),
	pub rot_speed: (f32, f32),
	/// Size, Squash and Transparency over a particle's life (age / lifetime).
	pub size_keys: NumberKeys,
	pub squash: NumberKeys,
	pub transparency: NumberKeys,
	/// Color keypoints: (time, sRGB colour 0..1).
	pub color: Vec<(f32, Vec3)>,
	pub light_emission: f32,
	pub light_influence: f32,
	pub brightness: f32,
	pub texture: Option<String>,
	/// `Enum.ParticleOrientation`: 0 FacingCamera, 1 FacingCameraWorldUp, 2 VelocityParallel,
	/// 3 VelocityPerpendicular.
	pub orientation: u32,
	pub z_offset: f32,
	pub time_scale: f32,
	/// `Enum.ParticleFlipbookLayout`: 0 None, 1 Grid2x2, 2 Grid4x4, 3 Grid8x8, 4 Custom.
	pub flipbook_layout: u32,
	/// `Enum.ParticleFlipbookMode`: 0 Loop, 1 OneShot, 2 PingPong, 3 Random.
	pub flipbook_mode: u32,
	/// Frames per second (min, max).
	pub flipbook_framerate: (f32, f32),
	pub flipbook_start_random: bool,
	pub flipbook_blend_frames: bool,
	/// Columns and rows of a Custom layout.
	pub flipbook_size: (u32, u32),
	/// Calibration only: particles emitted at once (`Emit`), as (seconds before the render, count).
	pub bursts: Vec<(f32, u32)>,
	/// The ParticleEmitter instance (its playback's events).
	pub referent: Option<Ref>,
	/// A playback's particles (when and where each was emitted) instead of the steady state.
	pub births: Option<super::playback::Births>,
	/// Its particle time and its spawning clock at the moment drawn, which its births' ages are read on ([`Self::age`],
	/// [`Self::lived`]).
	pub clocks: (f32, f32),
	/// It rides on a part the game keeps under the camera (scene::follow): its steady state is drawn
	/// there, and a clip moves the part with its camera.
	pub follow: Option<super::follow::Follow>,
	/// Seeds the snapshot's random choices (from the path: repeatable, different per emitter).
	pub seed: u64,
	/// A legacy effect's system: the particles one emit sends (an Explosion going off), in place of
	/// the action's count.
	pub emit_count: Option<u32>,
	/// A legacy effect's system: the part, attachment or bone whose world CFrame it emits from in a
	/// playback (`Ref::none()`: a fixed place in the world); a ParticleEmitter's parent when None.
	pub mount: Option<Ref>,
	/// The most light a particle emits per channel: transparent Neon's 7.75 for a ParticleEmitter
	/// (particle-bright); a legacy effect that glows goes beyond it (legacy-fire-blend).
	/// Below 0: the limit is the light's before the texel's alpha is in (a Smoke's).
	pub cap: f32,
	/// Blends in linear light over what is behind it, as Studio's legacy effects do (a
	/// ParticleEmitter blends in the √ space: notes/render.md "Particles").
	pub linear: bool,
	/// The share by which its texel's colour is mixed towards white before it tints the particle (Fire's
	/// sparks: their texel's black still glows; 0 for a ParticleEmitter).
	pub white_share: f32,
	/// What it takes of a view's room for 16,000 particles.
	pub room: Room,
	/// A legacy effect's Size sequence runs over this many seconds of a particle's age, whatever its
	/// life (Fire's flames and sparks shrink by their age while their lives differ); None: over its life.
	pub size_seconds: Option<f32>,
	/// A legacy effect's texels show where their alpha is above a threshold, over a width: (threshold,
	/// width), the alpha as is for a width 0.
	pub alpha_ramp: (f32, f32),
	/// The box a legacy effect is ordered by in place of its flights' (`reach`), along its own axes from where it emits, as recorded (legacy.rs
	/// `reckon`): its systems are fits, not the numbers a client has. None for a ParticleEmitter.
	pub reckoned: Option<(Vec3, Vec3)>,
	/// A legacy effect's system's, before its instance's properties
	#[doc(hidden)]
	pub reference: Option<super::legacy::in_scene::Reference>,
	/// A legacy effect's rotation turns its texture within the quad, which keeps facing the camera
	/// upright (the ForceField's rings spin flattened).
	pub spin_texture: bool,
	/// World studs per second its Drag pulls the particles' velocity towards: Workspace.GlobalWind with
	/// WindAffectsDrag and a Drag over 0, else none (and none in a file without a Workspace).
	pub wind: Vec3,
	/// Its Detail and Warp layers and AlphaErosion (Studio 0.749's beta), None where it uses none of them.
	pub layers: Option<Box<Layers>>,
	/// What particles took over at their birth, where a script changed it since: from which of the recording's moments each holds
	/// ([`Birth::at`](super::playback::Birth::at)).
	pub born_with: Option<std::sync::Arc<[(f32, BornWith)]>>,
	/// How the particles have come along that were out as a script changed its Acceleration, Drag or LockedToPart, by the frame they
	/// were emitted in ([`Birth::at`](super::playback::Birth::at)). The others go by the properties as they are.
	pub flights: Option<Flights>,
}

/// The flights of an emitter's particles by the frame they were emitted in, in its order.
pub type Flights = std::sync::Arc<[(f32, Flight)]>;

/// The properties a particle keeps as they were when it was emitted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BornWith {
	pub lifetime: (f32, f32),
	pub speed: (f32, f32),
	pub rotation: (f32, f32),
	pub rot_speed: (f32, f32),
	/// Studs added to the particle's size, where the size its emitter draws changed since (Smoke.Size: "this property will not change the
	/// size of existing particles").
	pub size_add: f32,
	pub launch: Launch,
}

/// Where and which way an emitter sends its particles out. One already out keeps to what it was at its birth: in a Roblox 0.751 client
/// particles out for a second when each of these changes stay and move on as those of an emitter left alone (studio-automation
/// ro-issues-1223/loose aside-frozen and aside-on, two takes; ShapeStyle is taken to go with them, the discs recorded for it look the same
/// in both styles).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Launch {
	pub spread_angle: Vec2,
	pub emission_direction: u32,
	pub shape: u32,
	pub shape_in_out: u32,
	pub shape_style: u32,
	pub shape_partial: f32,
	pub velocity_inheritance: f32,
}

/// A ParticleEmitter's Detail and Warp layers and AlphaErosion (Studio 0.749's beta "Particle Emitter Detail & Warp
/// Effects"), by the `particle-layers` calibration experiment against Studio 0.749.0.7491426 with the beta on (one
/// frozen particle a case at ages 0 and 2; shares of a case's pixels within 8/255 of Studio's, r-object without layers →
/// with them, age 0 / age 2; at age 2 a capture's particles are at times a frame younger than the age it asks for,
/// which the cases that move with age show as a dip there, and its thin edges vary from capture to capture):
/// - Both layers are laid over the particle's quad before its Rotation, so they keep upright as it turns, and stretch
///   with its Size and Squash (detail-tilted, Rotation 30 and Squash 0.5: 0.88 / 0.88 → 1.00 / 1.00; warp-tilted, the
///   same particle warped: 0.12 / 0.12 → 0.99 / 1.00). Each is its texture once over the quad at Size 1, repeating
///   (detail: 0.87 / 0.87 → 1.00 / 1.00), scaled about the quad's middle by Size (detail-size, 0.5: 0.96 / 0.96 → 1.00
///   / 1.00) and squashed as Squash squashes a particle (detail-squash, 1: half as wide, twice as tall: 0.96 / 0.95 →
///   1.00 / 0.99), then turned clockwise on screen by Rotation + RotSpeed · age, as a particle by its own (detail-turn, 90 and 45 a second: 0.88 / 0.87 → 1.00 / 0.95), then scrolled by the
///   integral of ScrollSpeedX and Y over the age, in the texture's widths a second, left and up for positive speeds
///   (detail-scroll, X 0.2 and Y ramping to -1: 0.87 / 0.99 → 1.00 / 0.99).
/// - A detail lies over the texture's colour by its own alpha, mix(texture, detail, detail alpha), the texture's alpha
///   kept (defaults-detail, the opaque default cloud over the grey sparkle: 0.17 / 0.17 → 1.00 / 1.00; detail-over,
///   the mostly clear arrow at Size 0 over the black arrow, which stays black: 0.92 / 0.91 → 1.00 / 1.00); the
///   particle's Color tints the result (detail-color: 0.01 / 0.01 → 1.00 / 1.00). A detail that names no texture leaves
///   the texture's colour as it is.
/// - Warp reads a vector from its texture's red and green, 2 · channel - 1 (128 is 1/255, near none; red right, green
///   down), turned with the layer (warp-turn, the arrow as a warp at WarpRotation 90: 0.06 / 0.06 → 1.00 / 0.99). It
///   moves where the particle reads its texture by 0.1 of the quad per unit times BaseWarpStrength (warp: 0.12 / 0.12
///   → 0.99 / 0.98), in a flipbook 0.1 of the frame, clamped to the frame (warp-flipbook, BaseWarpStrength 3 on a
///   Grid2x2 frame: 0.01 / 0.12 → 0.97 / 1.00; 0.41 at age 2 without the clamp), and where the detail reads its own by
///   the same move in the quad times DetailWarpStrength (warp-detail: 0.92 / 0.92 → 1.00 / 1.00), scaled into the
///   detail's texture as the detail is (warp-detail-size, DetailSize 0.5: 0.86 / 0.86 → 1.00 / 1.00; 0.81 / 0.80
///   unscaled). WarpSize and WarpSquash scale the field, not its vectors (warp-size, 0.5: 0.10 / 0.10 → 0.96 / 0.98;
///   warp-squash, 1: 0.11 / 0.11 → 1.00 / 0.96). The default noise, scrolled, is the least alike of the cases
///   (defaults-warp, WarpScrollSpeedY 0.3: 0.35 / 0.23 → 0.92 / 0.73; defaults, with the default cloud and
///   AlphaErosion 0.2 as well: 0.02 / 0.03 → 0.92 / 0.74).
/// - AlphaErosion e takes the texture's alpha a to (a - e) / (1 - e), nothing at or under e, before Transparency
///   (erosion, 0.5: 0.00 / 0.00 → 1.00 / 1.00; erosion-life, 0 to 1 over life: 1.00 / 0.00 → 1.00 / 1.00).
/// - A layer at Size 0 shows its texture's mean colour, its smallest mip (detail-size0, the default cloud: 0.00 / 0.00
///   → 1.00 / 1.00).
/// - A stored 0 or empty Content draws as stored: an empty Content draws no layer (content-empty: 1.00 / 0.99 → 1.00
///   / 0.99; 0.03 / 0.03 with the default cloud and noise in its place), WarpSize 0 warps by the warp's mean vector,
///   which shifts the texture whole (warp-size0: 0.11 / 0.11 → 1.00 / 1.00; 0.40 / 0.39 at WarpSize 1), and both warp
///   strengths 0 warp nothing (warp-strength0: 1.00 / 1.00 → 1.00 / 1.00; 0.14 / 0.14 at strengths 1).
/// - A property the file leaves out reads as a new emitter has it, as a script reads it back (the model loaded through
///   SerializationService:DeserializeInstancesAsync, as the experiments load it): the default cloud and noise, sizes
///   and strengths 1 (`particle-layers-absent`, r-object reading them as 0 with no Content, which draws no layer → as a new
///   emitter has them: absent-detail, the cloud over the sparkle: 0.17 / 0.17 → 1.00 / 1.00, 0.28 / 0.29 with
///   DetailSize read as 0; absent-detail-arrow, over the arrow: 0.05 / 0.05 → 1.00 / 1.00, 0.11 / 0.11 at DetailSize
///   0; absent-both: 0.13 / 0.13 → 0.93 / 0.93, 0.24 / 0.25 at sizes 0; absent-warp, the noise warping the arrow:
///   0.37 / 0.38 → 0.55 / 0.56, 0.36 / 0.36 at WarpSize 0. The arrow stands where Studio's does; the pixels that differ
///   lie along its thin bright edge, unbiased, and no whole-pixel shift does better).
#[derive(Clone, Debug, PartialEq)]
pub struct Layers {
	pub detail: Option<Layer>,
	pub warp: Option<Layer>,
	pub base_warp: NumberKeys,
	pub detail_warp: NumberKeys,
	pub erosion: NumberKeys,
}

/// One of an emitter's two layers: its texture and how it lies over the quad (sequences over the particle's life,
/// ranges drawn per particle).
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
	pub texture: String,
	pub size: NumberKeys,
	pub squash: NumberKeys,
	pub scroll_x: NumberKeys,
	pub scroll_y: NumberKeys,
	/// Degrees, and degrees per second.
	pub rotation: (f32, f32),
	pub rot_speed: (f32, f32),
}

/// A new emitter's DetailContent: the default cloud (this and the noise below: Studio 0.751, studio-automation new_instance_defaults).
#[doc(hidden)]
pub const DEFAULT_DETAIL_CONTENT: &str = "rbxassetid://114817445425875";
/// A new emitter's WarpContent: the default noise.
#[doc(hidden)]
pub const DEFAULT_WARP_CONTENT: &str = "rbxassetid://136564188360271";

/// An emitter's layers: a layer draws where it is enabled and its Content names a texture, a property the file leaves
/// out read as a new emitter has it (see [`Layers`]); None where neither draws and AlphaErosion is 0 throughout.
fn layers(instance: &Instance) -> Option<Box<Layers>> {
	let layer = |prefix: &str, default_texture: &str| -> Option<Layer> {
		if !props::bool(instance, &format!("{prefix}Enabled"), false) {
			return None;
		}
		let content = format!("{prefix}Content");
		Some(Layer {
			texture: if instance.properties.contains_key(&rbx_dom_weak::ustr(&content)) { props::content(instance, &[&content])? } else { default_texture.to_string() },
			size: number_keys(instance, &format!("{prefix}Size"), 1.0),
			squash: number_keys(instance, &format!("{prefix}Squash"), 0.0),
			scroll_x: number_keys(instance, &format!("{prefix}ScrollSpeedX"), 0.0),
			scroll_y: number_keys(instance, &format!("{prefix}ScrollSpeedY"), 0.0),
			rotation: range(instance, &format!("{prefix}Rotation"), (0.0, 0.0)),
			rot_speed: range(instance, &format!("{prefix}RotSpeed"), (0.0, 0.0)),
		})
	};
	let (detail, warp) = (layer("Detail", DEFAULT_DETAIL_CONTENT), layer("Warp", DEFAULT_WARP_CONTENT));
	let erosion = number_keys(instance, "AlphaErosion", 0.0);
	if detail.is_none() && warp.is_none() && erosion.iter().all(|key| key.1 == 0.0 && key.2 == 0.0) {
		return None;
	}
	Some(Box::new(Layers { detail, warp, base_warp: number_keys(instance, "BaseWarpStrength", 1.0), detail_warp: number_keys(instance, "DetailWarpStrength", 1.0), erosion }))
}

/// The integral of a NumberSequence over a life's first `t` (0..1), each keypoint moved by `offsets[k]` as
/// [`number_at`] moves it, linear between keypoints and held before the first and past the last: in lives.
pub fn number_integral(keys: &[(f32, f32, f32)], t: f32, offsets: &[f32]) -> f32 {
	let value = |index: usize| keys[index].1 + offsets.get(index).copied().unwrap_or(0.0);
	let Some(first) = keys.first() else {
		return 0.0;
	};
	let mut total = value(0) * first.0.min(t).max(0.0);
	for index in 1..keys.len() {
		let (from, to) = (keys[index - 1].0, keys[index].0);
		if t <= from {
			return total;
		}
		let end = t.min(to);
		let span = to - from;
		let at = |x: f32| if span > 1e-6 { value(index - 1) + (value(index) - value(index - 1)) * (x - from) / span } else { value(index) };
		total += (at(from) + at(end)) * 0.5 * (end - from);
	}
	total + value(keys.len() - 1) * (t - keys[keys.len() - 1].0).max(0.0)
}

/// The steps in which Roblox follows a particle's way for its emitter's box ([`Way`]).
const WAY_STEPS: u32 = 5;

/// The way an emitter's particles may take, of which Roblox makes the box it culls the emitter by ([`Way::bounds`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Way {
	/// The least and the most of the directions they are sent in, on each of the emitter's axes, times Speed's Max.
	least: Vec3,
	most: Vec3,
	/// The largest Size they ever have, envelope included.
	largest: f32,
	/// A step's seconds, and the share of its speed Drag leaves a particle over one.
	step: f32,
	kept: f32,
	/// Acceleration, and whether it goes by the emitter's own axes (LockedToPart) or the world's.
	acceleration: Vec3,
	own_axes: bool,
}

/// What an emitter's [`Way`] is made of: these of its properties.
#[derive(Clone, Copy, Debug)]
#[doc(hidden)]
pub struct Sends {
	pub spread_angle: Vec2,
	pub emission_direction: u32,
	/// Speed's Max
	pub speed: f32,
	/// The longest Lifetime
	pub lifetime: f32,
	/// The largest Size, envelope included
	pub largest: f32,
	pub drag: f32,
	pub acceleration: Vec3,
	pub locked_to_part: bool,
}

/// The properties of a ParticleEmitter that [`Sends`] holds.
#[doc(hidden)]
pub const SENT_BY: [&str; 8] = ["SpreadAngle", "EmissionDirection", "Speed", "Lifetime", "Size", "Drag", "Acceleration", "LockedToPart"];

impl Sends {
	/// Of a ParticleEmitter, as [`read`] reads it.
	#[doc(hidden)]
	pub fn of(instance: &Instance) -> Self {
		let (acceleration, drag, locked_to_part) = forces(instance);
		Self {
			spread_angle: spread_angle(instance),
			emission_direction: props::enum_value(instance, "EmissionDirection", 1),
			speed: range(instance, "Speed", (5.0, 5.0)).1,
			lifetime: longest_lifetime(instance),
			largest: largest(&number_keys(instance, "Size", 1.0)),
			drag,
			acceleration,
			locked_to_part,
		}
	}

	#[doc(hidden)]
	pub fn way(&self) -> Way {
		// SpreadAngle's X turns the direction about the first axis across it, its Y about the second (render::particles)
		let normal = crate::render::particles::emission_normal(self.emission_direction);
		let first = if normal.x.abs() > 0.9 { Vec3::Z } else { Vec3::X };
		let second = normal.cross(first);
		let (mut least, mut most) = (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY));
		for x in [-1.0, -0.5, 0.0, 0.5, 1.0] {
			for y in [-1.0, -0.5, 0.0, 0.5, 1.0] {
				let turned = glam::Quat::from_axis_angle(first, (self.spread_angle.x * x).to_radians()) * normal;
				let way = glam::Quat::from_axis_angle(second, (self.spread_angle.y * y).to_radians()) * turned;
				(least, most) = (least.min(way), most.max(way));
			}
		}
		let step = self.lifetime.max(0.0) / WAY_STEPS as f32;
		Way {
			least: least * self.speed,
			most: most * self.speed,
			largest: self.largest,
			step,
			kept: (-self.drag * step).exp2(),
			acceleration: self.acceleration,
			own_axes: self.locked_to_part,
		}
	}
}

/// The largest of a Size's keys, envelopes included.
fn largest(size: &NumberKeys) -> f32 {
	size.iter().map(|key| key.1 + key.2.abs()).fold(0.0, f32::max)
}

fn spread_angle(instance: &Instance) -> Vec2 {
	match props::get(instance, "SpreadAngle") {
		Some(Variant::Vector2(value)) => Vec2::new(value.x, value.y),
		_ => Vec2::ZERO,
	}
}

impl Way {
	/// The same way under another acceleration.
	#[doc(hidden)]
	pub fn accelerated(self, acceleration: Vec3) -> Self {
		Self { acceleration, ..self }
	}

	/// The box Roblox culls the emitter by, in the world, as it stands at `cframe` in a part of `size`, whatever particles it holds
	/// at the moment (client 0.751: where 80 emitters left the view, each to four sides; notes/cost.md "Effects"). In the emitter's own
	/// axes: a stud each way round its place, and the box of its part grown by the largest Size, at each of [`WAY_STEPS`] steps along
	/// the way of a particle of the longest Lifetime and Speed's Max, sent in 25 directions: the emission direction turned by none,
	/// half and all of each SpreadAngle to either side. Drag takes its share after each step, and Acceleration moves all of them, by
	/// the emitter's axes when it is LockedToPart (the emitters of two maps, in and out of 32 views). TimeScale changes nothing.
	/// While no part of it is in the view the emitter gives no particles ([`super::playback::ViewerKey`]).
	pub fn bounds(&self, cframe: &Affine3A, size: Vec3) -> (Vec3, Vec3) {
		let half = size * 0.5 + Vec3::splat(self.largest);
		let turn = cframe.matrix3;
		let acceleration = if self.own_axes {
			self.acceleration
		} else if self.acceleration != Vec3::ZERO && turn.determinant().abs() > 1e-9 {
			Vec3::from(turn.inverse() * glam::Vec3A::from(self.acceleration))
		} else {
			Vec3::ZERO
		};
		let (mut low, mut high) = (Vec3::NEG_ONE, Vec3::ONE);
		self.steps(|run, drift| {
			let (one, other, drift) = (self.least * run, self.most * run, acceleration * drift);
			low = low.min(one.min(other) + drift - half);
			high = high.max(one.max(other) + drift + half);
		});
		let middle = cframe.transform_point3((low + high) * 0.5);
		let reach = Vec3::from(glam::Mat3A::from_cols(turn.x_axis.abs(), turn.y_axis.abs(), turn.z_axis.abs()) * glam::Vec3A::from((high - low) * 0.5));
		(middle - reach, middle + reach)
	}

	/// At least as far as any corner of that box stands from the emitter's place, however the emitter is turned.
	#[doc(hidden)]
	pub fn reach(&self, size: Vec3) -> f32 {
		let (mut far, mut drifted) = (0.0f32, 0.0f32);
		self.steps(|run, drift| (far, drifted) = (far.max(run), drifted.max(drift)));
		size.length() * 0.5 + 2.0 * (1.0 + self.largest) + self.least.abs().max(self.most.abs()).length() * far + self.acceleration.length() * drifted
	}

	/// How far a particle of speed 1 has gone after each step, and how far an acceleration of 1 has moved it.
	fn steps(&self, mut each: impl FnMut(f32, f32)) {
		let (mut run, mut pace, mut drift, mut drift_speed) = (0.0f32, 1.0f32, 0.0f32, 0.0f32);
		for _ in 0..WAY_STEPS {
			run += pace * self.step;
			pace *= self.kept;
			drift += drift_speed * self.step + 0.5 * self.step * self.step;
			drift_speed = (drift_speed + self.step) * self.kept;
			each(run, drift);
		}
	}

	/// All of it, bit for bit.
	#[doc(hidden)]
	pub fn bits(&self) -> [u32; 13] {
		let [least, most, acceleration] = [self.least, self.most, self.acceleration].map(|v| v.to_array().map(f32::to_bits));
		let mut bits = [0; 13];
		bits[..3].copy_from_slice(&least);
		bits[3..6].copy_from_slice(&most);
		bits[6..9].copy_from_slice(&acceleration);
		bits[9..].copy_from_slice(&[self.largest, self.step, self.kept, f32::from(u8::from(self.own_axes))].map(f32::to_bits));
		bits
	}
}

impl ParticleEmitter {
	/// How many particles a client's graphics level takes its stream to hold ([`StreamShare`]): Rate × the mean Lifetime, of which it
	/// counts ten seconds at most (levels 1 and 3). None for a legacy effect's system, whose particles no limit was read for.
	///
	/// [`StreamShare`]: super::playback::StreamShare
	#[doc(hidden)]
	pub fn stream_stock(&self) -> f64 {
		if self.mount.is_some() {
			return 0.0;
		}
		let mean = 0.5 * (f64::from(self.lifetime.0) + f64::from(self.lifetime.1));
		let stock = f64::from(self.rate) * mean.min(10.0);
		if stock.is_finite() { stock.max(0.0) } else { 0.0 }
	}

	/// The way its particles may take.
	pub fn way(&self) -> Way {
		self.sends().way()
	}

	#[doc(hidden)]
	pub fn sends(&self) -> Sends {
		Sends {
			spread_angle: self.spread_angle,
			emission_direction: self.emission_direction,
			speed: self.speed.1,
			lifetime: self.lifetime.0.max(self.lifetime.1),
			largest: largest(&self.size_keys),
			drag: self.drag,
			acceleration: self.acceleration,
			locked_to_part: self.locked_to_part,
		}
	}

	/// The URIs of the textures its detail and warp read, where it has them.
	pub fn layer_textures(&self) -> (Option<&str>, Option<&str>) {
		let Some(layers) = self.layers.as_deref() else {
			return (None, None);
		};
		(layers.detail.as_ref().map(|layer| layer.texture.as_str()), layers.warp.as_ref().map(|layer| layer.texture.as_str()))
	}

	/// A birth's age at the moment drawn, in its particle time.
	pub fn age(&self, birth: &super::playback::Birth) -> f32 {
		(self.clocks.0 - birth.born).max(0.0)
	}

	/// What a particle emitted at `at`, by the recording's time, was emitted with.
	pub fn born_with(&self, at: f32) -> BornWith {
		let held = self.born_with.as_deref().and_then(|changes| changes[..changes.partition_point(|(from, _)| *from <= at + 1e-6)].last());
		held.map_or(BornWith { lifetime: self.lifetime, speed: self.speed, rotation: self.rotation, rot_speed: self.rot_speed, size_add: 0.0, launch: self.launch() }, |(_, with)| *with)
	}

	/// How the particles emitted at `at` have come along, where what moves them changed since.
	pub fn flight(&self, at: f32) -> Option<&Flight> {
		let flights = self.flights.as_deref()?;
		flights.binary_search_by(|(from, _)| from.total_cmp(&at)).ok().map(|index| &flights[index].1)
	}

	/// Where and which way it sends its particles out now.
	pub fn launch(&self) -> Launch {
		Launch {
			spread_angle: self.spread_angle,
			emission_direction: self.emission_direction,
			shape: self.shape,
			shape_in_out: self.shape_in_out,
			shape_style: self.shape_style,
			shape_partial: self.shape_partial,
			velocity_inheritance: self.velocity_inheritance,
		}
	}

	/// The widest ShapePartial, either way from 0, any of its particles was emitted with.
	pub fn widest_partial(&self) -> f32 {
		self.born_with.as_deref().unwrap_or_default().iter().map(|(_, with)| with.launch.shape_partial).chain([self.shape_partial]).fold(0.0, |most, partial| most.max(partial.abs()))
	}

	/// The most studs per second any of its particles was emitted at, before a script changed its Speed as after.
	pub fn fastest(&self) -> f32 {
		self.born_with.as_deref().unwrap_or_default().iter().map(|(_, with)| with.speed).chain([self.speed]).fold(0.0, |most, (least, greatest)| most.max(least.abs()).max(greatest.abs()))
	}

	/// A birth's age by the spawning clock (its death test): as [`Self::age`] but for the frame a TimeScale changes in,
	/// which still spawns and kills at the old TimeScale (particle-rate-edges front).
	pub fn lived(&self, birth: &super::playback::Birth) -> f32 {
		(self.clocks.1 - birth.spawned).max(0.0)
	}

	/// Columns and rows of the flipbook grid (1 x 1 without one).
	pub fn flipbook_grid(&self) -> (u32, u32) {
		match self.flipbook_layout {
			1 => (2, 2),
			2 => (4, 4),
			3 => (8, 8),
			4 => (self.flipbook_size.0.max(1), self.flipbook_size.1.max(1)),
			_ => (1, 1),
		}
	}

	/// The largest Size any particle can reach: the Size sequence's value plus its envelope at its
	/// largest of the 32 samples a particle's sequences are drawn from (k / 31 of its life), not at
	/// a keypoint between two of them (vfx-sibling-order end-key: two squares at one place peaking
	/// at 1 at 0.2 of their life, one ending at 0, the other at 0.8, hold 0.968 and 0.994 at 7 / 31;
	/// Studio drew the one ending at 0.8 first, under the other, in either order in the file, where
	/// r-object drew them in the file's order; an effect's SpeedLines alike, 1.687 and 1.707: its black
	/// streaks over the white ones).
	pub fn largest_size(&self) -> f32 {
		let envelopes: Vec<f32> = self.size_keys.iter().map(|key| key.2.abs()).collect();
		(0..32).map(|k| number_at(&self.size_keys, k as f32 / 31.0, &envelopes)).fold(0.0, f32::max)
	}

	/// The box Studio orders emitters at one distance by (recorded_emitter_order_tests), along the world's axes from where this one
	/// emits. It holds where the properties as they are now could take a particle: its part's box, no less than 2 studs across (all an
	/// Attachment has), and that part's box grown by its largest Size round each of five even steps of a flight over its longest
	/// Lifetime, at either end of Speed, in every direction SpreadAngle allows round EmissionDirection, laid along the emitter's own
	/// axes and turned with it. And it holds the places of the particles `alive`, whatever their Size. Shape, TimeScale, LockedToPart
	/// and Squash leave it as it is; WindAffectsDrag and VelocityInheritance were not measured.
	pub fn reach(&self, alive: impl IntoIterator<Item = Vec3>) -> (Vec3, Vec3) {
		let turned = self.turned(self.reckoned.unwrap_or_else(|| self.flights()));
		if self.reckoned.is_some() {
			return turned;
		}
		let from = Vec3::from(self.cframe.translation);
		alive.into_iter().fold(turned, |(min, max), place| (min.min(place - from), max.max(place - from)))
	}

	/// The box along the world's axes round one along the emitter's own, both from where it emits, which it holds.
	fn turned(&self, (low, high): (Vec3, Vec3)) -> (Vec3, Vec3) {
		let axes = Mat3::from(self.cframe.matrix3);
		let sides = [(axes.x_axis, low.x, high.x), (axes.y_axis, low.y, high.y), (axes.z_axis, low.z, high.z)];
		sides.into_iter().fold((Vec3::ZERO, Vec3::ZERO), |(min, max), (axis, low, high)| (min + (axis * low).min(axis * high), max + (axis * low).max(axis * high)))
	}

	/// The flights' part of [`reach`](Self::reach), along the emitter's own axes from where it emits.
	pub fn flights(&self) -> (Vec3, Vec3) {
		self.flights_of(self.largest_size(), LEAST)
	}

	/// The box along the world's axes, from where it emits, that holds the flights of particles of a largest Size of `largest`.
	#[doc(hidden)]
	pub fn flown(&self, largest: f32) -> (Vec3, Vec3) {
		self.turned(self.flights_of(largest, LEAST))
	}

	/// The bounds of the particle centers in local space, without the card radius or minimum culling extent.
	#[doc(hidden)]
	pub fn flight_centers(&self) -> (Vec3, Vec3) {
		self.flights_of(0.0, 0.0)
	}

	fn flights_of(&self, largest: f32, minimum: f32) -> (Vec3, Vec3) {
		const STEPS: usize = 5;
		// (a negative Drag speeds a flight up past what an f32 holds)
		const FAR: f32 = 1e15;
		let half = self.size * 0.5;
		let grown = half + largest;
		let (mut low, mut high) = (-half.max(Vec3::splat(minimum)), half.max(Vec3::splat(minimum)));
		// the directions' box: each angle's least cosine and largest sine
		let turned = |angle: f32| (angle.abs().min(180.0).to_radians().cos(), angle.abs().min(90.0).to_radians().sin());
		let ((least_x, side_x), (least_y, side_y)) = (turned(self.spread_angle.x), turned(self.spread_angle.y));
		// (without the hair a card's direction leans by, so that opposite faces' boxes mirror each other to the last bit)
		let forward = crate::render::particles::NORMALS[self.emission_direction.min(5) as usize].round();
		let first = if forward.x.abs() > 0.5 { Vec3::Z } else { Vec3::X };
		let sideways = forward.cross(first).abs() * side_x + first * side_y;
		let back = forward * least_x.min(least_y).min(least_x * least_y);
		let (from, to) = (forward.min(back) - sideways, forward.max(back) + sideways);
		let acceleration = Vec3::from(self.cframe.matrix3.transpose() * Vec3A::from(self.acceleration));
		let step = self.lifetime.0.max(self.lifetime.1) / STEPS as f32;
		let kept = (-self.drag * step).exp2();
		// how far a flight has gone, and its speed, for each stud a second it left at and for each of its acceleration
		let (mut gone, mut pulled, mut speed, mut pull) = (0.0, 0.0, 1.0, 0.0);
		for _ in 0..STEPS {
			gone += speed * step;
			pulled += (pull + 0.5 * step) * step;
			speed = (speed * kept).min(FAR);
			pull = ((pull + step) * kept).min(FAR);
			for way in [self.speed.0 * gone, self.speed.1 * gone] {
				let middle = acceleration * pulled;
				low = low.min((from * way).min(to * way) + middle - grown);
				high = high.max((from * way).max(to * way) + middle + grown);
			}
		}
		(low, high)
	}
}

/// Where a Roblox client puts a Cylinder's particles along its axis past ShapePartial 1 and below 0:
/// the share k / 16 of them lies before each entry, in lengths from the full end (1 at the end
/// ShapePartial scales), the radius growing on linearly from 1 to ShapePartial and on past it
/// (`fixtures/particle-probes.luau` "taper": 1000 or 3000 particles in each of 29 12 x 2 x 2
/// Cylinders, seen from 400 studs in four sessions of the client, 0.747, that agree within 0.05;
/// r-object's renders through the same reading within 0.02-0.1 of these, the most for the slabs of 1000).
/// It does not stop at the ends: past 1 it carries on past the wide end, crowding a slab there
/// densest at its far side (ShapePartial 2: 39 % of the particles, up to 0.1 of the length out; 3:
/// 63 %, 0.43; 5: 79 %, 1.18), and below 0 past the full end (-0.5: 57 %, 0.12; -1: 69 %, 0.28; -2:
/// 82 %, 0.64). The surface style carries on less (2: 2-4 %, 0.01; 3: 52 %, 0.14; 5: 75 %, 0.59).
/// No closed law found; between rows the quantiles blend, towards the in-range law at 1 (an even
/// spread) and at 0 (u³, the side's u²), and past the last row they hold.
const CYLINDER_BEYOND_VOLUME: [(f32, [f32; 17]); 16] = [
	(-2.00, [-0.639, -0.623, -0.611, -0.594, -0.564, -0.529, -0.483, -0.432, -0.373, -0.316, -0.247, -0.171, -0.090, -0.013, 0.238, 0.563, 1.000]),
	(-1.50, [-0.459, -0.444, -0.434, -0.418, -0.398, -0.370, -0.337, -0.296, -0.253, -0.202, -0.147, -0.088, -0.028, 0.109, 0.348, 0.628, 1.000]),
	(-1.00, [-0.280, -0.268, -0.261, -0.250, -0.240, -0.220, -0.195, -0.164, -0.123, -0.088, -0.043, -0.004, 0.118, 0.272, 0.468, 0.720, 1.000]),
	(-0.75, [-0.199, -0.187, -0.180, -0.170, -0.158, -0.143, -0.124, -0.103, -0.082, -0.057, -0.034, -0.005, 0.103, 0.252, 0.445, 0.717, 1.000]),
	(-0.50, [-0.120, -0.108, -0.102, -0.096, -0.087, -0.072, -0.056, -0.043, -0.027, -0.005, 0.049, 0.145, 0.246, 0.423, 0.594, 0.756, 1.000]),
	(-0.25, [-0.050, -0.046, -0.041, -0.036, -0.030, -0.023, -0.015, -0.006, 0.012, 0.059, 0.118, 0.207, 0.314, 0.443, 0.585, 0.730, 1.000]),
	(1.10, [0.000, 0.067, 0.140, 0.210, 0.273, 0.341, 0.406, 0.471, 0.531, 0.596, 0.659, 0.718, 0.780, 0.833, 0.887, 0.941, 0.998]),
	(1.25, [0.000, 0.079, 0.160, 0.236, 0.306, 0.378, 0.446, 0.523, 0.591, 0.662, 0.724, 0.781, 0.834, 0.884, 0.927, 0.966, 0.999]),
	(1.40, [0.000, 0.095, 0.180, 0.266, 0.347, 0.428, 0.506, 0.582, 0.652, 0.719, 0.779, 0.835, 0.883, 0.926, 0.958, 0.983, 1.002]),
	(1.50, [0.000, 0.091, 0.193, 0.289, 0.376, 0.466, 0.556, 0.636, 0.712, 0.776, 0.832, 0.884, 0.925, 0.956, 0.981, 0.993, 1.008]),
	(1.75, [0.000, 0.107, 0.213, 0.307, 0.407, 0.497, 0.595, 0.689, 0.774, 0.859, 0.919, 0.965, 0.997, 1.012, 1.021, 1.027, 1.039]),
	(2.00, [0.000, 0.134, 0.266, 0.401, 0.512, 0.632, 0.735, 0.828, 0.903, 0.969, 1.010, 1.032, 1.051, 1.068, 1.081, 1.087, 1.099]),
	(2.50, [0.000, 0.160, 0.313, 0.473, 0.624, 0.758, 0.885, 0.994, 1.048, 1.093, 1.134, 1.165, 1.194, 1.214, 1.231, 1.240, 1.250]),
	(3.00, [0.000, 0.194, 0.373, 0.555, 0.722, 0.882, 1.015, 1.093, 1.160, 1.218, 1.272, 1.317, 1.352, 1.381, 1.401, 1.409, 1.425]),
	(4.00, [0.000, 0.244, 0.503, 0.736, 0.959, 1.090, 1.211, 1.313, 1.406, 1.494, 1.563, 1.627, 1.684, 1.725, 1.754, 1.770, 1.797]),
	(5.00, [0.000, 0.317, 0.641, 0.928, 1.116, 1.270, 1.422, 1.558, 1.676, 1.792, 1.883, 1.963, 2.030, 2.083, 2.120, 2.144, 2.184]),
];

/// [`CYLINDER_BEYOND_VOLUME`]'s rows for the surface style.
const CYLINDER_BEYOND_SURFACE: [(f32, [f32; 17]); 8] = [
	(-1.00, [-0.130, -0.125, -0.119, -0.111, -0.100, -0.090, -0.073, -0.052, -0.031, 0.010, 0.088, 0.181, 0.320, 0.460, 0.613, 0.785, 1.000]),
	(-0.50, [-0.050, -0.043, -0.037, -0.031, -0.023, -0.011, 0.007, 0.045, 0.094, 0.170, 0.274, 0.389, 0.492, 0.617, 0.711, 0.850, 1.000]),
	(1.25, [0.000, 0.077, 0.155, 0.227, 0.295, 0.362, 0.427, 0.493, 0.555, 0.618, 0.679, 0.738, 0.794, 0.852, 0.905, 0.953, 0.999]),
	(1.40, [0.000, 0.091, 0.175, 0.253, 0.332, 0.407, 0.476, 0.542, 0.606, 0.671, 0.728, 0.783, 0.830, 0.877, 0.919, 0.959, 0.999]),
	(1.50, [0.000, 0.094, 0.181, 0.264, 0.346, 0.413, 0.473, 0.534, 0.601, 0.669, 0.722, 0.779, 0.836, 0.877, 0.920, 0.956, 1.000]),
	(2.00, [0.000, 0.130, 0.237, 0.344, 0.434, 0.531, 0.620, 0.687, 0.753, 0.810, 0.863, 0.903, 0.942, 0.968, 0.986, 0.995, 1.009]),
	(3.00, [0.000, 0.193, 0.370, 0.520, 0.669, 0.800, 0.890, 0.975, 1.014, 1.042, 1.064, 1.087, 1.099, 1.110, 1.117, 1.124, 1.138]),
	(5.00, [0.000, 0.333, 0.596, 0.832, 1.011, 1.111, 1.182, 1.252, 1.312, 1.360, 1.408, 1.456, 1.496, 1.525, 1.544, 1.559, 1.587]),
];

/// Where along a Cylinder's axis a particle starts for a uniform `u`, past ShapePartial 1 or below 0
/// (`partial` outside 0..=1; [`CYLINDER_BEYOND_VOLUME`]): in lengths from the full end, outside
/// 0..1 for the particles carried past an end.
pub fn cylinder_beyond(partial: f32, surface: bool, u: f32) -> f32 {
	let rows: &[(f32, [f32; 17])] = if surface { &CYLINDER_BEYOND_SURFACE } else { &CYLINDER_BEYOND_VOLUME };
	let x = u.clamp(0.0, 1.0) * 16.0;
	let index = (x as usize).min(15);
	let quantile = |row: &[f32; 17]| row[index] + (row[index + 1] - row[index]) * (x - index as f32);
	// the in-range law where this side meets it: an even spread at 1, u³ (the side's u²) at 0
	let above = partial > 1.0;
	let meeting = if above { (1.0, u) } else { (0.0, u.powi(if surface { 2 } else { 3 })) };
	let mut below: Option<(f32, f32)> = None;
	let mut over: Option<(f32, f32)> = None;
	for (p, t) in rows.iter().filter(|(p, _)| (*p > 1.0) == above).map(|(p, row)| (*p, quantile(row))).chain(std::iter::once(meeting)) {
		if p <= partial {
			if below.is_none_or(|(nearest, _)| p > nearest) {
				below = Some((p, t));
			}
		} else if over.is_none_or(|(nearest, _)| p < nearest) {
			over = Some((p, t));
		}
	}
	match (below, over) {
		(Some((a, from)), Some((b, to))) => from + (to - from) * (partial - a) / (b - a),
		(Some((_, t)), None) | (None, Some((_, t))) => t,
		(None, None) => u,
	}
}

/// A NumberSequence at `t` (0..1) with each keypoint moved by `offsets[k]` (its envelope's random
/// share, 0 without one): linear between keypoints.
pub fn number_at(keys: &[(f32, f32, f32)], t: f32, offsets: &[f32]) -> f32 {
	let value = |index: usize| keys[index].1 + offsets.get(index).copied().unwrap_or(0.0);
	let Some(first) = keys.first() else {
		return 0.0;
	};
	if t <= first.0 {
		return value(0);
	}
	for index in 1..keys.len() {
		if t <= keys[index].0 {
			let span = keys[index].0 - keys[index - 1].0;
			let f = if span > 1e-6 { (t - keys[index - 1].0) / span } else { 1.0 };
			return value(index - 1) + (value(index) - value(index - 1)) * f;
		}
	}
	value(keys.len() - 1)
}

/// A ColorSequence at `t`: linear between keypoints, sRGB.
pub fn color_at(keys: &[(f32, Vec3)], t: f32) -> Vec3 {
	let Some(first) = keys.first() else {
		return Vec3::ONE;
	};
	if t <= first.0 {
		return first.1;
	}
	for pair in keys.windows(2) {
		if t <= pair[1].0 {
			let span = pair[1].0 - pair[0].0;
			let f = if span > 1e-6 { (t - pair[0].0) / span } else { 1.0 };
			return pair[0].1.lerp(pair[1].1, f);
		}
	}
	keys[keys.len() - 1].1
}

fn path_hash(path: &str) -> u64 {
	path.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ byte as u64).wrapping_mul(0x100_0000_01b3))
}

/// An emitter's random seed: from its path, and for the second and later of same-named emitters under
/// one parent their place among them too. Studio draws each copy from a stream of its own: a dragon
/// fire is three copies of one emitter on one attachment, three times the flames in Studio where r-object drew
/// the copies on top of each other (an auto run's Dragon, only Fire, still and
/// bare: 0.65 / 0.57 / 0.41 of Studio's light at 0.1 / 0.3 / 0.6 s; a copy alone, 1.24).
#[doc(hidden)]
pub fn seed(document: &Document, referent: Ref) -> u64 {
	let instance = document.dom.get_by_ref(referent);
	let siblings = instance.and_then(|instance| document.dom.get_by_ref(instance.parent())).map(|parent| parent.children()).unwrap_or_default();
	let copy = siblings
		.iter()
		.take_while(|&&sibling| sibling != referent)
		.filter(|&&sibling| document.dom.get_by_ref(sibling).zip(instance).is_some_and(|(sibling, instance)| sibling.class == instance.class && sibling.name == instance.name))
		.count();
	seed_for_copy(document, referent, copy)
}

#[doc(hidden)]
pub fn seed_for_copy(document: &Document, referent: Ref, copy: usize) -> u64 {
	let path = document.path_of(referent);
	// a playback's salt draws every emitter again (how far one draw strays from another: notes/render.md "Particles")
	let salt = &document.salt;
	if copy == 0 { path_hash(&format!("{path}{salt}")) } else { path_hash(&format!("{path}#{copy}{salt}")) }
}

/// A ColorSequence's keypoints (time 0..1, sRGB colour). One with a channel outside 0..1 does not load
/// in Studio, which keeps the property's default, white (vfx-color-range: particles and beams of (3, 0,
/// 0), (-1, 0, 0), (-1, -1, -1) and (0.5, -2, 1) read back white and draw white; a script's
/// ColorSequence.new clamps to 0..1 instead, so files Studio saves never hold such values). Particles,
/// beams and trails alike.
pub fn color_keys(instance: &Instance, name: &str) -> Vec<(f32, Vec3)> {
	let keys: Vec<(f32, Vec3)> = match props::get(instance, name) {
		Some(Variant::ColorSequence(sequence)) => sequence.keypoints.iter().map(|key| (key.time, Vec3::new(key.color.r, key.color.g, key.color.b))).collect(),
		Some(Variant::Color3(color)) => vec![(0.0, Vec3::new(color.r, color.g, color.b))],
		_ => Vec::new(),
	};
	// written so that a NaN fails too
	let in_range = |color: &Vec3| color.cmpge(Vec3::ZERO).all() && color.cmple(Vec3::ONE).all();
	if keys.is_empty() || !keys.iter().all(|(_, color)| in_range(color)) {
		return vec![(0.0, Vec3::ONE)];
	}
	keys
}

pub(super) fn number_keys(instance: &Instance, name: &str, fallback: f32) -> NumberKeys {
	match props::get(instance, name) {
		Some(Variant::NumberSequence(sequence)) => sequence.keypoints.iter().map(|key| (key.time, key.value, key.envelope)).collect(),
		Some(Variant::Float32(value)) => vec![(0.0, *value, 0.0), (1.0, *value, 0.0)],
		_ => vec![(0.0, fallback, 0.0), (1.0, fallback, 0.0)],
	}
}

fn range(instance: &Instance, name: &str, fallback: (f32, f32)) -> (f32, f32) {
	match props::get(instance, name) {
		Some(Variant::NumberRange(range)) => (range.min, range.max),
		Some(Variant::Float32(value)) => (*value, *value),
		_ => fallback,
	}
}

/// The longest a particle of this emitter may live.
#[doc(hidden)]
pub fn longest_lifetime(instance: &Instance) -> f32 {
	let (least, most) = range(instance, "Lifetime", LIFETIME);
	least.max(most)
}

/// FlipbookFramerate goes no higher.
const MAX_FLIPBOOK_FRAMERATE: f32 = 30.0;

/// A ParticleEmitter instance, or `None` outside a part or attachment: "To emit and render particles, it must be parented to" one.
pub fn read(document: &Document, referent: Ref, instance: &Instance, warnings: &mut Vec<String>) -> Option<ParticleEmitter> {
	read_on(document, referent, instance, instance.parent(), warnings)
}

/// The same as if the instance were under `parent`.
pub fn read_on(document: &Document, referent: Ref, instance: &Instance, parent: Ref, warnings: &mut Vec<String>) -> Option<ParticleEmitter> {
	let path = document.path_of(referent);
	let holder = document.dom.get_by_ref(parent)?;
	let (cframe, size, attachment) = if props::is_a(holder, "Attachment") {
		(super::beams::world_cframe(document, parent)?, Vec3::ZERO, true)
	} else if props::is_a(holder, "BasePart") {
		(props::cframe(holder, "CFrame")?, props::vec3(holder, "Size", Vec3::new(4.0, 1.0, 2.0)), false)
	} else {
		warnings.push(format!("{path}: ParticleEmitter outside a part or attachment (not drawn)"));
		return None;
	};
	let color = color_keys(instance, "Color");
	let mut transparency = number_keys(instance, "Transparency", 0.0);
	props::fade_keys(&mut transparency, props::local_transparency(instance));
	let framerate = range(instance, "FlipbookFramerate", (1.0, 1.0));
	let drag = props::f32(instance, "Drag", 0.0);
	Some(ParticleEmitter {
		path,
		cframe,
		size,
		attachment,
		enabled: props::bool(instance, "Enabled", true),
		rate: props::f32(instance, "Rate", 20.0).min(MAX_RATE),
		lifetime: range(instance, "Lifetime", LIFETIME),
		speed: range(instance, "Speed", (5.0, 5.0)),
		spread_angle: spread_angle(instance),
		acceleration: props::vec3(instance, "Acceleration", Vec3::ZERO),
		drag,
		velocity_inheritance: props::f32(instance, "VelocityInheritance", 0.0),
		locked_to_part: props::bool(instance, "LockedToPart", false),
		emission_direction: props::enum_value(instance, "EmissionDirection", 1),
		shape: props::enum_value(instance, "Shape", 0),
		shape_in_out: props::enum_value(instance, "ShapeInOut", 0),
		shape_style: props::enum_value(instance, "ShapeStyle", 0),
		shape_partial: props::f32(instance, "ShapePartial", 1.0),
		rotation: range(instance, "Rotation", (0.0, 0.0)),
		rot_speed: range(instance, "RotSpeed", (0.0, 0.0)),
		size_keys: number_keys(instance, "Size", 1.0),
		squash: number_keys(instance, "Squash", 0.0),
		transparency,
		color,
		light_emission: props::f32(instance, "LightEmission", 0.0),
		light_influence: props::f32(instance, "LightInfluence", 0.0),
		brightness: props::f32(instance, "Brightness", 1.0),
		texture: props::content(instance, &["TextureContent", "Texture"]),
		orientation: props::enum_value(instance, "Orientation", 0),
		z_offset: props::f32(instance, "ZOffset", 0.0),
		time_scale: props::time_scale(instance),
		flipbook_layout: props::enum_value(instance, "FlipbookLayout", 0),
		flipbook_mode: props::enum_value(instance, "FlipbookMode", 0),
		flipbook_framerate: (framerate.0.min(MAX_FLIPBOOK_FRAMERATE), framerate.1.min(MAX_FLIPBOOK_FRAMERATE)),
		flipbook_start_random: props::bool(instance, "FlipbookStartRandom", false),
		flipbook_blend_frames: props::bool(instance, "FlipbookBlendFrames", true),
		// a Custom grid's columns and rows, at most MAX_FLIPBOOK_SIZE each (frames past a pixel of a
		// 1024-pixel sheet; their product stays a count)
		flipbook_size: (props::i32(instance, "FlipbookSizeX", 1).clamp(1, MAX_FLIPBOOK_SIZE) as u32, props::i32(instance, "FlipbookSizeY", 1).clamp(1, MAX_FLIPBOOK_SIZE) as u32),
		bursts: Vec::new(),
		referent: Some(referent),
		births: None,
		clocks: (0.0, 0.0),
		follow: super::follow::of(document, referent),
		seed: seed(document, referent),
		emit_count: None,
		mount: None,
		cap: EMISSION_CAP,
		linear: false,
		white_share: 0.0,
		room: Room::OWN,
		size_seconds: None,
		alpha_ramp: (0.0, 0.0),
		reckoned: None,
		reference: None,
		spin_texture: false,
		wind: if drag > 0.0 { wind_on(document, instance) } else { Vec3::ZERO },
		layers: layers(instance),
		born_with: None,
		flights: None,
	})
}

/// The wind a recorder wrote onto a recording's Terrain (a Terrain has no such property in a place)
#[doc(hidden)]
pub fn recorded_wind(terrain: &Instance) -> Option<Vec3> {
	match terrain.properties.get(&rbx_dom_weak::ustr("GlobalWind")) {
		Some(Variant::Vector3(wind)) => Some(Vec3::new(wind.x, wind.y, wind.z)),
		_ => None,
	}
}

/// What moves an emitter's particles on their way: its Acceleration, Drag and LockedToPart.
#[doc(hidden)]
pub fn forces(instance: &Instance) -> (Vec3, f32, bool) {
	(props::vec3(instance, "Acceleration", Vec3::ZERO), props::f32(instance, "Drag", 0.0), props::bool(instance, "LockedToPart", false))
}

/// The wind an emitter's Drag, where it has any, pulls its particles towards.
#[doc(hidden)]
pub fn wind_on(document: &Document, emitter: &Instance) -> Vec3 {
	if props::bool(emitter, "WindAffectsDrag", false) { global_wind(document) } else { Vec3::ZERO }
}

/// Whether the wind blows on what an effect emits: a Fire and a Smoke, and an emitter with WindAffectsDrag and a Drag over 0.
#[doc(hidden)]
pub fn feels_wind(effect: &Instance) -> bool {
	matches!(effect.class.as_str(), "Fire" | "Smoke") || props::f32(effect, "Drag", 0.0) > 0.0 && props::bool(effect, "WindAffectsDrag", false)
}

/// The wind of a document: Workspace.GlobalWind of a place, or the one a recorder wrote onto the Terrain at the top of a recording,
/// whatever Workspace a playback gave that to hold its clouds ([`Document::give_lighting`]). A model file has neither: no wind.
#[doc(hidden)]
pub fn global_wind(document: &Document) -> Vec3 {
	let dom = &document.dom;
	let mut wind = Vec3::ZERO;
	for instance in dom.root().children().iter().filter_map(|&child| dom.get_by_ref(child)) {
		match instance.class.as_str() {
			"Terrain" => {
				if let Some(recorded) = recorded_wind(instance) {
					return recorded;
				}
			}
			"Workspace" => wind = props::vec3(instance, "GlobalWind", Vec3::ZERO),
			_ => {}
		}
	}
	wind
}

#[cfg(test)]
mod tests {
	use rbx_dom_weak::InstanceBuilder;
	use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint};

	use super::*;

	/// An emitter's Detail and Warp layers draw where they are enabled with a texture: a file from before the beta has
	/// neither (and no AlphaErosion), a property the file leaves out reads as a new emitter has it (the default textures,
	/// both sizes and both warp strengths 1), a stored 0 or empty Content is kept, and AlphaErosion alone still makes
	/// layers
	#[test]
	fn emitters_take_their_detail_and_warp_layers_where_enabled() {
		use rbx_dom_weak::types::{Content, NumberSequence, NumberSequenceKeypoint};
		let read = |builder: InstanceBuilder| {
			let dom = rbx_dom_weak::WeakDom::new(builder);
			layers(dom.root())
		};
		let emitter = || InstanceBuilder::new("ParticleEmitter");
		let constant = |value: f32| vec![(0.0, value, 0.0), (1.0, value, 0.0)];
		assert_eq!(read(emitter()), None);
		assert_eq!(read(emitter().with_property("DetailContent", Content::from_uri("rbxassetid://1"))), None, "a layer not enabled");
		let defaults = read(emitter().with_property("DetailEnabled", true).with_property("WarpEnabled", true)).expect("enabled layers with nothing else");
		assert_eq!(defaults.detail.as_ref().map(|layer| (layer.texture.as_str(), layer.size.clone())), Some(("rbxassetid://114817445425875", constant(1.0))));
		assert_eq!(defaults.warp.as_ref().map(|layer| (layer.texture.as_str(), layer.size.clone())), Some(("rbxassetid://136564188360271", constant(1.0))));
		assert_eq!((defaults.base_warp.clone(), defaults.detail_warp.clone()), (constant(1.0), constant(1.0)));
		let detail = read(emitter().with_property("DetailEnabled", true).with_property("DetailContent", Content::from_uri("rbxassetid://1"))).expect("an enabled detail");
		assert_eq!(detail.detail.as_ref().map(|layer| layer.texture.as_str()), Some("rbxassetid://1"));
		assert!(detail.warp.is_none());
		let zero = NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 0.0, 0.0), NumberSequenceKeypoint::new(1.0, 0.0, 0.0)] };
		let stored = read(emitter().with_property("WarpEnabled", true).with_property("WarpSize", zero.clone()).with_property("BaseWarpStrength", zero.clone()).with_property("DetailWarpStrength", zero)).expect("a warp with stored zeros");
		assert_eq!(stored.warp.as_ref().map(|layer| layer.size.clone()), Some(constant(0.0)));
		assert_eq!((stored.base_warp.clone(), stored.detail_warp.clone()), (constant(0.0), constant(0.0)));
		assert_eq!(read(emitter().with_property("WarpEnabled", true).with_property("WarpContent", Content::from_uri(""))), None, "a stored empty Content");
		let erosion = NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 0.0, 0.0), NumberSequenceKeypoint::new(1.0, 0.5, 0.0)] };
		let eroded = read(emitter().with_property("AlphaErosion", erosion)).expect("AlphaErosion alone");
		assert!(eroded.detail.is_none() && eroded.warp.is_none());
		assert_eq!(eroded.erosion, vec![(0.0, 0.0, 0.0), (1.0, 0.5, 0.0)]);
	}

	/// A sequence's integral over the start of a life: a ramp's area, held before its first keypoint and past its last,
	/// with each keypoint moved by its envelope's share
	#[test]
	fn sequence_integrals_add_the_area_under_the_keys() {
		let ramp = [(0.0, 0.0, 0.0), (0.5, 1.0, 0.0), (1.0, 1.0, 0.0)];
		assert!((number_integral(&ramp, 0.5, &[]) - 0.25).abs() < 1e-6);
		assert!((number_integral(&ramp, 1.0, &[]) - 0.75).abs() < 1e-6);
		assert!((number_integral(&ramp, 0.25, &[]) - 0.0625).abs() < 1e-6);
		// a constant from a late first keypoint
		assert!((number_integral(&[(0.2, 2.0, 0.0), (0.6, 2.0, 0.0)], 1.0, &[]) - 2.0).abs() < 1e-6);
		// every keypoint moved up by 1: a whole life gains 1
		assert!((number_integral(&ramp, 1.0, &[1.0, 1.0, 1.0]) - 1.75).abs() < 1e-6);
		assert_eq!(number_integral(&[], 1.0, &[]), 0.0);
	}

	/// A ColorSequence with a channel outside 0..1 (or not a number) loads as white, as in Studio
	/// (vfx-color-range); one inside keeps its keypoints
	#[test]
	fn out_of_range_colour_sequences_load_white() {
		let keys = |colors: &[[f32; 3]]| {
			let keypoints = colors.iter().enumerate().map(|(index, c)| ColorSequenceKeypoint::new(index as f32 / (colors.len() - 1).max(1) as f32, Color3::new(c[0], c[1], c[2]))).collect();
			let dom = rbx_dom_weak::WeakDom::new(InstanceBuilder::new("ParticleEmitter").with_property("Color", ColorSequence { keypoints }));
			color_keys(dom.root(), "Color")
		};
		assert_eq!(keys(&[[0.5, 0.25, 1.0], [0.0, 1.0, 0.0]]), vec![(0.0, Vec3::new(0.5, 0.25, 1.0)), (1.0, Vec3::new(0.0, 1.0, 0.0))]);
		for bad in [[3.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.5, -2.0, 1.0], [f32::NAN, 0.0, 0.0]] {
			assert_eq!(keys(&[[0.5; 3], bad]), vec![(0.0, Vec3::ONE)], "{bad:?}");
		}
	}

	/// A Cylinder past ShapePartial 1 or below 0 spreads as the client's measured quantiles at the
	/// measured values, blends between them and towards the in-range laws next to 1 and 0, and holds
	/// past the last row
	#[test]
	fn cylinders_beyond_shape_partial_one_follow_the_measured_quantiles() {
		// at a measured value: the row itself (ShapePartial 2's median 0.903, its far side 1.099)
		assert!((cylinder_beyond(2.0, false, 0.5) - 0.903).abs() < 1e-6);
		assert!((cylinder_beyond(2.0, false, 1.0) - 1.099).abs() < 1e-6);
		// between rows, halfway
		let half = (cylinder_beyond(2.0, false, 0.75) + cylinder_beyond(2.5, false, 0.75)) * 0.5;
		assert!((cylinder_beyond(2.25, false, 0.75) - half).abs() < 1e-6);
		// next to 1 towards an even spread, next to 0 towards u³ (the surface style's u²)
		let near_one = cylinder_beyond(1.05, false, 0.3);
		assert!((near_one - (0.3 + cylinder_beyond(1.1, false, 0.3)) * 0.5).abs() < 1e-6);
		let near_zero = cylinder_beyond(-0.125, true, 0.6);
		assert!((near_zero - (0.6f32.powi(2) + cylinder_beyond(-0.25, true, 0.6)) * 0.5).abs() < 1e-3);
		// past the last rows they hold
		assert_eq!(cylinder_beyond(8.0, false, 0.9), cylinder_beyond(5.0, false, 0.9));
		assert_eq!(cylinder_beyond(-3.0, false, 0.1), cylinder_beyond(-2.0, false, 0.1));
	}
}
