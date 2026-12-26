//! What a live view keeps of its last frame's shadow maps ([`super::ClipKept`]): a shadowed light's faces, or a sun
//! cascade, drawn by the same casters under the same projection hold the same texels, so a frame draws again only
//! the lights and cascades whose casters or projection changed, and blurs only their moments.
//!
//! A part kept from the last frame keeps its preparation, and with it its id (prepared::PreparedPart::id): its draws,
//! meshes and instances are the ones it drew with then. A part that moved, posed or changed in any way is prepared
//! anew, under a new id: a light or cascade one of its draws reached then (its id gone) or reaches now (a fresh
//! part's draw) is drawn again, as is one whose cut-out casters' colour maps hold other levels than they did.
//!
//! The maps live here between frames, not in the render targets' pool. What a frame drew into them is what they
//! hold once it is submitted ([`Frame::commit`]); a frame that never got there leaves nothing kept.
//!
//! With the static casters kept apart ([`SplitLight`], on unless `R_OBJECT_STATIC_SHADOW_SPLIT=0`) a light's face is not
//! drawn again whole when a part it shadows moves: only the texels that part covered and covers, from the face's
//! static casters' depth and its moving ones.

use std::collections::HashSet;
use std::sync::{Arc, Weak};

use glam::{Affine3A, Mat4, Vec3, Vec4};
use parking_lot::Mutex;

use super::prepared::{PreparedGeometry, PreparedPart};
use super::resources::{GpuMesh, GpuTexture};
use super::{DrawItem, ShadowLight, SunCascade, SunPlace, culling};


#[derive(Default)]
#[doc(hidden)]
pub struct KeptShadows {
	#[doc(hidden)]
	pub state: Mutex<State>,
	/// Its lights' faces keep their static casters apart ([`SplitLight`])
	#[doc(hidden)]
	pub split: bool,
}

/// Shadow-relevant signature of a [`PreparedPart`]: two parts with the same signature cast identical depth in every
/// sun cascade and local-light face, even if colour, material, reflectance, decals that cast nothing, or non-cutout
/// transparency changed.
#[derive(Clone)]
enum ShadowSig {
	/// No draw of the part casts a sun or local-light shadow (a decal casts the sun's on a part that casts none itself).
	None,
	/// One non-cutout, non-skinned shadow draw whose depth depends solely on its mesh, index range, local draw slot,
	/// casting/sidedness flags, and exact world matrix.
	Single {
		mesh: Weak<GpuMesh>,
		indices: (u32, u32),
		draw_local: u32,
		flags: u8,
		model: [[u32; 4]; 4],
	},
	/// Any cutout, skinned, multi-run, or multi-shadow-draw part: conservatively tracked by `PreparedPart::id`.
	Id(u64),
}

impl ShadowSig {
	fn of(part: &PreparedPart) -> Self {
		let mut found: Option<(u32, &DrawItem)> = None;
		for (local, draw) in part.draws.iter().enumerate() {
			// (a casting decal is a cut-out caster on its face's runs: tracked by the part's id below)
			if !(draw.casts_shadow || draw.casts_light_shadow) {
				continue;
			}
			if found.is_some() {
				return Self::Id(part.id);
			}
			found = Some((local as u32, draw));
		}
		let Some((draw_local, draw)) = found else {
			return Self::None;
		};
		if draw.shadow_cutout || draw.runs.is_some() || draw.mesh.bind.is_some() {
			return Self::Id(part.id);
		}
		let Some(inst) = part.instances.get(draw.instance as usize) else {
			return Self::Id(part.id);
		};
		let flags = u8::from(draw.double_sided) | (u8::from(draw.casts_shadow) << 1) | (u8::from(draw.casts_light_shadow) << 2);
		Self::Single {
			mesh: Arc::downgrade(&draw.mesh),
			indices: (draw.indices.start, draw.indices.end),
			draw_local,
			flags,
			model: inst.model.map(|col| col.map(f32::to_bits)),
		}
	}

	fn same(&self, prev: &Self) -> bool {
		match (self, prev) {
			(Self::None, Self::None) => true,
			(
				Self::Single { mesh: a_m, indices: a_i, draw_local: a_d, flags: a_f, model: a_mat },
				Self::Single { mesh: b_m, indices: b_i, draw_local: b_d, flags: b_f, model: b_mat },
			) => a_i == b_i && a_d == b_d && a_f == b_f && a_mat == b_mat && b_m.strong_count() > 0 && Weak::ptr_eq(a_m, b_m),
			(Self::Id(a), Self::Id(b)) => a == b,
			_ => false,
		}
	}
}

#[derive(Default)]
#[doc(hidden)]
pub struct State {
	/// The parts the maps below were drawn from, by id, in their frame's order
	parts: Vec<u64>,
	/// Effective shadow ids (retained across shadow-identical part changes so `KeptLight::casters` stays valid)
	shadow_ids: Vec<u64>,
	/// Shadow-relevant signature of each part in `parts`
	shadow_sigs: Vec<ShadowSig>,
	/// Each of those parts' frames unchanged (by its place among them)
	ages: Vec<u32>,
	/// Their draws' parts (by draw), which the lights' faces kept apart name their casters by ([`Slots`])
	draw_parts: Vec<u32>,
	#[doc(hidden)]
	pub lights: Option<Lights>,
	sun: Option<Sun>,
	/// A frame began and did not commit: what is kept may not be what it holds
	open: bool,
}

/// The local lights' maps: their depth faces and their moments.
#[doc(hidden)]
pub struct Lights {
	/// The maps' sizes and layers, and each light's kind (its moments' layers follow the kinds before it)
	shape: [u32; 4],
	kinds: Vec<u8>,
	depth: wgpu::Texture,
	points: Option<wgpu::Texture>,
	/// By the light's place among the frame's shadowed lights
	kept: Vec<KeptLight>,
	/// The static casters' depth and what each light's faces hold, with the static casters kept apart
	statics: Option<wgpu::Texture>,
	#[doc(hidden)]
	pub split: Vec<SplitLight>,
	/// What drew them, with the static casters kept apart: the lights drawn whole, the faces drawn again in part, the
	/// draws, the texels those faces drew again of all theirs ([`Frame::split_done`]; what the tests read of a frame's
	/// R_OBJECT_PROFILE note)
	#[doc(hidden)]
	pub counts: [usize; 5],
}

/// What drew a light's maps.
#[derive(Clone)]
#[doc(hidden)]
pub struct KeptLight {
	light: LightBits,
	casters: HashSet<u64>,
	cuts: Vec<(Arc<GpuTexture>, Option<u32>)>,
	pub drawn: [bool; 6],
}

/// The sun's moment atlas, where each cascade lies in it, and what drew each.
#[doc(hidden)]
pub struct Sun {
	size: (u32, u32),
	places: Vec<SunPlace>,
	atlas: wgpu::Texture,
	kept: Vec<KeptCascade>,
}

#[derive(Clone)]
#[doc(hidden)]
pub struct KeptCascade {
	cascade: Vec<u32>,
	/// Its casters' parts, by their places (a bit each)
	casters: Vec<u64>,
	cuts: Vec<(Arc<GpuTexture>, Option<u32>)>,
}

/// A frame of a kept view: what changed since the last one's maps, and what it draws into them.
#[doc(hidden)]
pub struct Frame<'a> {
	#[doc(hidden)]
	pub kept: &'a KeptShadows,
	/// The ids of the last frame's parts not in this one
	#[doc(hidden)]
	pub gone: HashSet<u64>,
	/// The draws of this frame's parts not in the last one (in the casters' geometry)
	#[doc(hidden)]
	pub fresh: Vec<usize>,
	/// Where the last frame's draws lie in this one: what the faces kept apart hold by draw follows them
	#[doc(hidden)]
	pub slots: Slots,
	/// Its parts are as many as the last frame's: a part kept lies where it did (`fresh_parts` the places of those that
	/// are not)
	#[doc(hidden)]
	pub positional: bool,
	#[doc(hidden)]
	pub fresh_parts: Vec<u32>,
	/// The shadow casters' draws this frame (the shadows' command buffer is finished beside the frame's when there are
	/// many: render::Renderer::render_view)
	#[doc(hidden)]
	pub shadow_draws: std::sync::atomic::AtomicUsize,
	/// Each part's effective shadow id (matching `gone` and `KeptLight::casters`)
	#[doc(hidden)]
	pub shadow_ids: Vec<u64>,
	/// Each part's frames unchanged
	#[doc(hidden)]
	pub ages: Vec<u32>,
	#[doc(hidden)]
	pub split: bool,
	#[doc(hidden)]
	pub lights: Mutex<Option<Lights>>,
	#[doc(hidden)]
	pub sun: Mutex<Option<Sun>>,
	/// The lights drawn again of those shadowed, the cascades drawn again of the sun's, and with the casters kept apart
	/// the faces drawn again and their draws (R_OBJECT_PROFILE's note)
	#[doc(hidden)]
	pub drawn: Mutex<[usize; 8]>,
}

/// Where the last frame's draws lie in this frame's geometry.
#[doc(hidden)]
pub enum Slots {
	/// Where they lay (each draw's part the same place)
	Same,
	/// The parts have as many draws each, laid out in another order (one crossed into another world cell:
	/// prepared::draw_order): this frame's draw by the last one's
	Moved(Vec<u32>),
	/// Parts came or went, or draw another number of times: the lights are drawn whole
	New,
}

impl Slots {
	/// For the draws' parts by draw, the last frame's (`then`) and this one's, of `parts` parts in the same places.
	#[doc(hidden)]
	pub fn between(then: &[u32], now: &[u32], parts: usize) -> Self {
		if then == now {
			return Self::Same;
		}
		if then.len() != now.len() {
			return Self::New;
		}
		// this frame's draws by part, each part's in their order
		let mut ends = vec![0usize; parts + 1];
		for &part in now {
			ends[part as usize + 1] += 1;
		}
		for part in 0..parts {
			ends[part + 1] += ends[part];
		}
		let mut next = ends[..parts].to_vec();
		let mut by_part = vec![0u32; now.len()];
		for (draw, &part) in now.iter().enumerate() {
			by_part[next[part as usize]] = draw as u32;
			next[part as usize] += 1;
		}
		next.copy_from_slice(&ends[..parts]);
		let mut slots = Vec::with_capacity(then.len());
		for &part in then {
			let at = next[part as usize];
			if at == ends[part as usize + 1] {
				return Self::New;
			}
			slots.push(by_part[at]);
			next[part as usize] += 1;
		}
		Self::Moved(slots)
	}
}

/// The lights a frame draws again and the maps it draws them into ([`Frame::lights`]).
#[doc(hidden)]
pub struct LightsUse {
	/// By the light's place: whether it is drawn
	pub dirty: Vec<bool>,
	pub depth: wgpu::Texture,
	pub points: Option<wgpu::Texture>,
	/// The kept lights' faces that hold a caster ([`KeptLight::drawn`]; none for the dirty)
	pub drawn: Vec<[bool; 6]>,
	shape: [u32; 4],
	kinds: Vec<u8>,
	/// What drew the dirty lights, as they are drawn
	pub drew: Vec<Option<KeptLight>>,
	/// What drew the kept ones
	previous: Vec<KeptLight>,
}

/// The cascades a frame draws again and the atlas ([`Frame::sun`]).
#[doc(hidden)]
pub struct SunUse {
	pub dirty: Vec<bool>,
	/// Every cascade is drawn (the atlas is cleared as a frame drawn anew clears it)
	pub all: bool,
	pub atlas: wgpu::Texture,
	size: (u32, u32),
	places: Vec<SunPlace>,
	pub drew: Vec<Option<KeptCascade>>,
	previous: Vec<KeptCascade>,
}

impl KeptShadows {
	/// `split`: its lights' faces keep their static casters apart ([`SplitLight`]).
	pub fn new(split: bool) -> Self {
		Self { state: Mutex::default(), split }
	}

	/// A frame begins for `geometry`'s parts (its casters'): what changed since the last frame's maps.
	pub fn frame(&self, geometry: &PreparedGeometry) -> Frame<'_> {
		let mut state = self.state.lock();
		if std::mem::replace(&mut state.open, true) {
			// (the last frame never committed: its maps may hold half of what it drew)
			state.lights = None;
			state.sun = None;
		}
		let ids: Vec<u64> = geometry.parts.iter().map(|part| part.id).collect();
		let mut shadow_ids = vec![0u64; ids.len()];
		let mut gone = HashSet::new();
		let mut fresh_parts = vec![false; ids.len()];
		let mut ages = vec![0; ids.len()];
		let kept = state.lights.is_some() || state.sun.is_some();
		if state.parts.len() == ids.len() {
			let State { parts, shadow_ids: prev_shadow_ids, shadow_sigs, ages: prev_ages, .. } = &mut *state;
			// a part by its place (as a clip's next frame lays its parts out: prepared::LastFrame::patched); one moved
			// to another place counts as gone from the one and fresh at the other
			for (place, (&id, &then)) in ids.iter().zip(parts.iter()).enumerate() {
				if id == then {
					ages[place] = prev_ages.get(place).map_or(0, |age| age.saturating_add(1));
					shadow_ids[place] = prev_shadow_ids[place];
				} else {
					let sig = ShadowSig::of(&geometry.parts[place]);
					if sig.same(&shadow_sigs[place]) {
						ages[place] = prev_ages.get(place).map_or(0, |age| age.saturating_add(1));
						shadow_ids[place] = prev_shadow_ids[place];
					} else {
						if kept {
							fresh_parts[place] = true;
							gone.insert(prev_shadow_ids[place]);
						}
						shadow_ids[place] = id;
					}
					shadow_sigs[place] = sig;
				}
			}
		} else {
			// (a part kept keeps its age and shadow id wherever it lies now)
			let then: std::collections::HashMap<u64, (u64, u32)> = state
				.parts
				.iter()
				.copied()
				.zip(state.shadow_ids.iter().copied().zip(state.ages.iter().copied().chain(std::iter::repeat(0))))
				.collect();
			for (place, &id) in ids.iter().enumerate() {
				match then.get(&id) {
					Some(&(sid, age)) => {
						shadow_ids[place] = sid;
						ages[place] = age.saturating_add(1);
					}
					None => {
						shadow_ids[place] = id;
						fresh_parts[place] = kept;
					}
				}
			}
			if kept {
				let now: HashSet<u64> = shadow_ids.iter().copied().collect();
				gone.extend(state.shadow_ids.iter().copied().filter(|id| !now.contains(id)));
			}
			state.shadow_sigs = geometry.parts.iter().map(|part| ShadowSig::of(part)).collect();
		}
		let slots = if state.parts.len() == ids.len() { Slots::between(&state.draw_parts, &geometry.draw_parts, ids.len()) } else { Slots::New };
		if !matches!(slots, Slots::Same) {
			state.draw_parts.clone_from(&geometry.draw_parts);
		}
		state.ages.clone_from(&ages);
		let fresh = geometry.draw_parts.iter().enumerate().filter(|&(_, &part)| fresh_parts.get(part as usize).copied().unwrap_or(true)).map(|(draw, _)| draw).collect();
		let positional = state.parts.len() == ids.len();
		let fresh_parts = fresh_parts.iter().enumerate().filter(|&(_, &fresh)| fresh).map(|(place, _)| place as u32).collect();
		state.parts = ids;
		state.shadow_ids.clone_from(&shadow_ids);
		Frame {
			kept: self,
			gone,
			fresh,
			slots,
			positional,
			fresh_parts,
			shadow_draws: Default::default(),
			shadow_ids,
			ages,
			split: self.split,
			lights: Mutex::new(None),
			sun: Mutex::new(None),
			drawn: Mutex::new([0; 8]),
		}
	}

	/// Nothing is kept (a frame of more views than one, or one drawn without these maps).
	pub fn forget(&self) {
		let mut state = self.state.lock();
		state.lights = None;
		state.sun = None;
		state.open = false;
	}
}

/// What a light's maps are drawn and blurred by: a kept light whose bits differ is drawn again.
#[doc(hidden)]
pub type LightBits = [u32; 14];

fn light_bits(light: &ShadowLight) -> LightBits {
	[light.origin.x, light.origin.y, light.origin.z, light.reach, light.aim.x, light.aim.y, light.aim.z, light.aim.w, light.near, light.face, light.range, light.side as f32, light.blur, light.across].map(f32::to_bits)
}

fn cascade_bits(cascade: &SunCascade, sun: Vec3, whole: bool) -> Vec<u32> {
	let mut bits = vec![cascade.index as u32, cascade.texels, u32::from(whole)];
	bits.extend([cascade.center.x, cascade.center.y, cascade.center.z, cascade.radius, cascade.far, cascade.reach, cascade.half, sun.x, sun.y, sun.z].map(f32::to_bits));
	bits.extend(cascade.weights.as_flattened().iter().map(|weight| weight.to_bits()));
	bits.push(cascade.taps);
	bits.extend(cascade.view_proj.to_cols_array().map(f32::to_bits));
	bits
}

/// The colour maps of the cut-out casters among `draws`, with the level each holds from now.
fn cuts<'a>(draws: impl Iterator<Item = &'a DrawItem>) -> Vec<(Arc<GpuTexture>, Option<u32>)> {
	draws.filter(|draw| draw.shadow_cutout).filter_map(|draw| draw.material.maps[0].clone()).map(|map| {
		let base = map.held().map(|held| held.base);
		(map, base)
	}).collect()
}

fn cuts_hold(cuts: &[(Arc<GpuTexture>, Option<u32>)]) -> bool {
	cuts.iter().all(|(map, base)| map.held().map(|held| held.base) == *base)
}

/// The place of `draw` in `draws` (it is one of them).
/// What each light's moments take of their array, each after those before it: one layer aimed (1) or six (0).
fn kinds(lights: &[ShadowLight]) -> Vec<u8> {
	lights.iter().map(|light| (light.aim.w > 0.0) as u8).collect()
}

fn draw_index(draws: &[DrawItem], draw: &DrawItem) -> usize {
	let index = (std::ptr::from_ref(draw) as usize).wrapping_sub(draws.as_ptr() as usize) / std::mem::size_of::<DrawItem>();
	assert!(draws.get(index).is_some_and(|found| std::ptr::eq(found, draw)), "a caster is one of its geometry's draws");
	index
}

fn layered(device: &wgpu::Device, label: &str, size: u32, layers: u32, format: wgpu::TextureFormat, usage: wgpu::TextureUsages) -> wgpu::Texture {
	device.create_texture(&wgpu::TextureDescriptor {
		label: Some(label),
		size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: layers },
		mip_level_count: 1,
		sample_count: 1,
		dimension: wgpu::TextureDimension::D2,
		format,
		usage,
		view_formats: &[],
	})
}

impl Frame<'_> {
	/// The effective shadow ids of the parts whose draws `draws` (of `geometry`) are.
	pub fn ids<'a>(&self, geometry: &PreparedGeometry, draws: impl Iterator<Item = &'a DrawItem>) -> HashSet<u64> {
		draws.map(|draw| self.shadow_ids[geometry.draw_parts[draw_index(&geometry.draws, draw)] as usize]).collect()
	}

	/// The local lights' maps for `lights` (the frame's shadowed lights in their order) at `size` texels in `layers`
	/// depth layers (made here when none are kept), their moments kept (`points`: their layers and size; made where
	/// they are drawn when none are), and which lights are drawn again: those the last frame's maps do not hold as
	/// these casters would draw them.
	#[allow(clippy::too_many_arguments)]
	pub fn lights(&self, device: &wgpu::Device, geometry: &PreparedGeometry, lights: &[ShadowLight], size: u32, layers: u32, points: (u32, u32), depth_format: wgpu::TextureFormat) -> LightsUse {
		let shape = [size, layers, points.0, points.1];
		let kinds = kinds(lights);
		let mut state = self.kept.state.lock();
		let kept = state.lights.take().filter(|kept| kept.shape == shape && kept.kinds == kinds);
		let reaches = |light: &ShadowLight, draw: &DrawItem| draw.shadows_light(light.origin, light.reach);
		let dirty: Vec<bool> = lights
			.iter()
			.enumerate()
			.map(|(index, light)| {
				let Some(held) = kept.as_ref().and_then(|kept| kept.kept.get(index)) else {
					return true;
				};
				held.light != light_bits(light) || self.gone.iter().any(|id| held.casters.contains(id)) || self.fresh.iter().any(|&draw| reaches(light, &geometry.draws[draw])) || !cuts_hold(&held.cuts)
			})
			.collect();
		let drawn = lights.iter().enumerate().map(|(index, _)| kept.as_ref().and_then(|kept| kept.kept.get(index)).map_or([false; 6], |held| held.drawn)).collect();
		let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
		let (depth, point_maps, previous) = match kept {
			Some(kept) => (kept.depth, kept.points, kept.kept),
			None => (
				layered(device, "kept light shadow maps", size, layers, depth_format, usage),
				None,
				Vec::new(),
			),
		};
		LightsUse { drew: vec![None; lights.len()], dirty, depth, points: point_maps, drawn, shape, kinds, previous }
	}

	/// What drew light `index` again: its casters (`casters`, of `geometry`) and its faces' that hold one.
	pub fn drew_light<'a>(&self, using: &mut LightsUse, index: usize, light: &ShadowLight, geometry: &PreparedGeometry, casters: impl Iterator<Item = &'a DrawItem> + Clone) {
		using.drew[index] = Some(KeptLight { light: light_bits(light), casters: self.ids(geometry, casters.clone()), cuts: cuts(casters), drawn: [false; 6] });
	}

	/// The lights' maps as this frame leaves them (kept once it is submitted: [`Frame::commit`]); `drawn` by face.
	pub fn lights_done(&self, using: LightsUse, drawn: &[bool]) {
		let LightsUse { depth, points, shape, kinds, drew, previous, .. } = using;
		{
			let mut counts = self.drawn.lock();
			counts[0] = drew.iter().filter(|drew| drew.is_some()).count();
			counts[1] = drew.len();
		}
		let mut kept: Vec<KeptLight> = Vec::with_capacity(drew.len());
		for (index, drew) in drew.into_iter().enumerate() {
			// (one not drawn again was kept: Frame::lights)
			let mut light = drew.unwrap_or_else(|| previous[index].clone());
			light.drawn.copy_from_slice(&drawn[index * 6..index * 6 + 6]);
			kept.push(light);
		}
		*self.lights.lock() = Some(Lights {
			shape,
			kinds,
			depth,
			points,
			kept,
			statics: None,
			split: Vec::new(),
			counts: [0; 5],
		});
	}

	/// Whether its lights' faces keep their static casters apart ([`SplitLight`]).
	pub fn split(&self) -> bool {
		self.split
	}

	/// The local lights' maps as [`Frame::lights`] gives them, with the static casters' depth beside, and what each
	/// light's faces hold where they are kept as they were drawn: as many draws of each part, wherever they lie now
	/// ([`Slots`]), the light where it was and its cut-out casters' colour maps at the levels they held ([`SplitLight`];
	/// else it is drawn whole).
	#[allow(clippy::too_many_arguments)]
	pub fn split_lights(&self, device: &wgpu::Device, lights: &[ShadowLight], size: u32, layers: u32, points: (u32, u32), depth_format: wgpu::TextureFormat) -> SplitUse {
		let shape = [size, layers, points.0, points.1];
		let kinds = kinds(lights);
		let mut state = self.kept.state.lock();
		let kept = state.lights.take().filter(|kept| kept.shape == shape && kept.kinds == kinds && kept.statics.is_some());
		let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
		match kept {
			Some(kept) => {
				let mut split: Vec<Option<SplitLight>> = kept.split.into_iter().map(Some).collect();
				let held = lights
					.iter()
					.enumerate()
					.map(|(index, light)| split.get_mut(index).and_then(Option::take).filter(|held| held.light == light_bits(light) && held.cuts_hold()))
					.map(|held| match (&self.slots, held) {
						(Slots::Moved(slots), Some(mut held)) => {
							held.move_draws(slots);
							Some(held)
						}
						(Slots::New, _) => None,
						(_, held) => held,
					})
					.collect();
				SplitUse { depth: kept.depth, statics: kept.statics.expect("kept apart"), points: kept.points, held, shape, kinds }
			}
			None => SplitUse {
				depth: layered(device, "kept light shadow maps", size, layers, depth_format, usage | wgpu::TextureUsages::COPY_DST),
				statics: layered(device, "kept static light shadows", size, layers, depth_format, usage | wgpu::TextureUsages::COPY_SRC),
				points: None,
				held: lights.iter().map(|_| None).collect(),
				shape,
				kinds,
			},
		}
	}

	/// The maps as this frame leaves them with the static casters kept apart, `lights` what each light's faces hold (kept
	/// once it is submitted: [`Frame::commit`]); `counts`: the lights drawn whole, the faces drawn again in part, the
	/// draws, and the texels those faces drew again of all theirs (R_OBJECT_PROFILE's note).
	pub fn split_done(&self, using: SplitUse, lights: Vec<SplitLight>, counts: [usize; 5]) {
		let SplitUse { depth, statics, points, shape, kinds, .. } = using;
		{
			let mut drawn = self.drawn.lock();
			drawn[0] = counts[0];
			drawn[1] = lights.len();
			drawn[4] = counts[1];
			drawn[5] = counts[2];
			drawn[6] = counts[3];
			drawn[7] = counts[4];
		}
		*self.lights.lock() = Some(Lights {
			shape,
			kinds,
			depth,
			points,
			kept: Vec::new(),
			statics: Some(statics),
			split: lights,
			counts,
		});
	}

	/// Each part's frames unchanged, and the draws of the parts that changed (`ages` by part, `fresh` by draw).
	pub fn changes(&self) -> (&[u32], &[usize]) {
		(&self.ages, &self.fresh)
	}

	/// The sun's atlas for `cascades` laid out at `places` in an atlas of `size`, and which cascades are drawn again.
	#[allow(clippy::too_many_arguments)]
	pub fn sun(&self, device: &wgpu::Device, geometry: &PreparedGeometry, cascades: &[SunCascade], places: &[SunPlace], size: (u32, u32), sun: Vec3, whole: bool, format: wgpu::TextureFormat) -> SunUse {
		let mut state = self.kept.state.lock();
		let kept = state.sun.take().filter(|kept| kept.size == size && kept.places == places);
		let dirty: Vec<bool> = cascades
			.iter()
			.enumerate()
			.map(|(index, cascade)| {
				let Some(held) = kept.as_ref().and_then(|kept| kept.kept.get(index)) else {
					return true;
				};
				let frustum = culling::Frustum::new(cascade.view_proj);
				// (a part gone from a place its caster held; where the parts are not as many, any)
				let gone = !self.positional || self.fresh_parts.iter().any(|&place| held.casters.get(place as usize / 64).is_some_and(|bits| bits & (1 << (place % 64)) != 0));
				held.cascade != cascade_bits(cascade, sun, whole)
					|| gone
					|| self.fresh.iter().map(|&draw| &geometry.draws[draw]).any(|draw| draw.casts_shadow && cascade.reaches(draw, sun) && draw.in_frustum(&frustum))
					|| !cuts_hold(&held.cuts)
			})
			.collect();
		let all = dirty.iter().all(|&dirty| dirty);
		let (atlas, previous) = match kept {
			Some(kept) => (kept.atlas, kept.kept),
			None => (device.create_texture(&wgpu::TextureDescriptor {
				label: Some("kept sun moments"),
				size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
				mip_level_count: 1,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format,
				usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
				view_formats: &[],
			}), Vec::new()),
		};
		SunUse { drew: vec![None; cascades.len()], dirty, all, atlas, size, places: places.to_vec(), previous }
	}

	/// What drew cascade `index` again (its casters, of `geometry`, by draw).
	pub fn drew_cascade(using: &mut SunUse, index: usize, cascade: &SunCascade, sun: Vec3, whole: bool, geometry: &PreparedGeometry, casters: &[u32]) {
		let mut parts = vec![0u64; geometry.parts.len().div_ceil(64)];
		for &draw in casters {
			let place = geometry.draw_parts[draw as usize] as usize;
			parts[place / 64] |= 1 << (place % 64);
		}
		using.drew[index] = Some(KeptCascade { cascade: cascade_bits(cascade, sun, whole), casters: parts, cuts: cuts(casters.iter().map(|&draw| &geometry.draws[draw as usize])) });
	}

	/// `count` shadow casters drawn this frame.
	pub fn drew_shadows(&self, count: usize) {
		self.shadow_draws.fetch_add(count, std::sync::atomic::Ordering::Relaxed);
	}

	/// How many shadow casters this frame drew.
	pub fn shadow_draws(&self) -> usize {
		self.shadow_draws.load(std::sync::atomic::Ordering::Relaxed)
	}

	/// The atlas as this frame leaves it (kept once it is submitted).
	pub fn sun_done(&self, using: SunUse) {
		let SunUse { atlas, size, places, drew, previous, .. } = using;
		{
			let mut counts = self.drawn.lock();
			counts[2] = drew.iter().filter(|drew| drew.is_some()).count();
			counts[3] = drew.len();
		}
		// (one not drawn again was kept: Frame::sun)
		let kept = drew.into_iter().enumerate().map(|(index, drew)| drew.unwrap_or_else(|| previous[index].clone())).collect();
		*self.sun.lock() = Some(Sun { size, places, atlas, kept });
	}

	/// How much of the maps this frame drew again (R_OBJECT_PROFILE's note).
	pub fn summary(&self) -> String {
		let [lights, of_lights, cascades, of_cascades, faces, draws, texels, of_texels] = *self.drawn.lock();
		let share = 100.0 * texels as f64 / of_texels.max(1) as f64;
		let split = if self.split { format!(" ({faces} faces drawn again in part over {share:.1}% of their texels, {draws} draws)") } else { String::new() };
		format!("{} of {} lights{split} and {} of {} cascades drawn again, {} parts gone, {} draws fresh", lights, of_lights, cascades, of_cascades, self.gone.len(), self.fresh.len())
	}

	/// The frame was submitted: its maps hold what it drew.
	pub fn commit(self) {
		let mut state = self.kept.state.lock();
		state.lights = self.lights.into_inner();
		state.sun = self.sun.into_inner();
		state.open = false;
	}
}

/// How many frames a part's draws hold unchanged before a kept light's faces take them as static, drawn once into
/// the faces' static depth ([`SplitLight`]): a part that changes every frame or every few (a rig animated at 30 Hz
/// in a 60 Hz view) stays dynamic, drawn again where it moves; one that stops is drawn into the static depth once.
#[doc(hidden)]
pub const STATIC_AFTER: u32 = 8;

/// A rectangle of a face's texels, `x0..x1` by `y0..y1` (empty when either range is).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[doc(hidden)]
pub struct Rect {
	pub x0: u32,
	pub y0: u32,
	pub x1: u32,
	pub y1: u32,
}

impl Rect {
	pub fn full(size: u32) -> Self {
		Rect { x0: 0, y0: 0, x1: size, y1: size }
	}

	pub fn is_empty(&self) -> bool {
		self.x0 >= self.x1 || self.y0 >= self.y1
	}

	pub fn union(self, other: Rect) -> Rect {
		if self.is_empty() {
			return other;
		}
		if other.is_empty() {
			return self;
		}
		Rect { x0: self.x0.min(other.x0), y0: self.y0.min(other.y0), x1: self.x1.max(other.x1), y1: self.y1.max(other.y1) }
	}

	pub fn area(&self) -> u64 {
		if self.is_empty() {
			return 0;
		}
		(self.x1 - self.x0) as u64 * (self.y1 - self.y0) as u64
	}

	pub fn overlaps(&self, other: &Rect) -> bool {
		!self.is_empty() && !other.is_empty() && self.x0 < other.x1 && other.x0 < self.x1 && self.y0 < other.y1 && other.y0 < self.y1
	}

	/// The texels of a face of `size` that `draw` can cover under `face` (its view-projection, world to clip, a
	/// perspective one with its near plane `near` from the eye): [`Rect::within`] of its drawn box, or the whole face
	/// when the box does not hold everything it draws.
	pub fn of(draw: &DrawItem, face: &Mat4, size: u32, near: f32) -> Rect {
		if !draw.bounded() {
			return Rect::full(size);
		}
		Rect::within(draw.drawn_bounds.corners(), face, size, near)
	}

	/// The texels of a face of `size` that what lies in the box of `corners` (bit 0 of a corner's place its x, bit 1
	/// its y, bit 2 its z) can cover under `face`, 2 texels wider each way for the arithmetic of the vertex shader
	/// (which may draw it about the light's origin). The rasteriser keeps only what lies past the near plane (clip z
	/// 0 and up, `near` and more from the eye), and a perspective projection keeps a convex shape in front of the eye
	/// within its corners' projections: so the box's part at half `near` and more (its corners there and where its
	/// edges cross that plane), projected. Nothing when no part of it lies there; the whole face when the projection
	/// is not finite.
	pub fn within(corners: [Vec3; 8], face: &Mat4, size: u32, near: f32) -> Rect {
		let clips = corners.map(|corner| *face * corner.extend(1.0));
		let plane = 0.5 * near;
		if plane.is_nan() || plane <= 0.0 || clips.iter().any(|clip| !clip.is_finite()) {
			return Rect::full(size);
		}
		let (mut low, mut high) = (glam::Vec2::splat(f32::INFINITY), glam::Vec2::splat(f32::NEG_INFINITY));
		let (mut any, mut finite) = (false, true);
		let mut take = |point: glam::Vec2| {
			any = true;
			finite &= point.is_finite();
			low = low.min(point);
			high = high.max(point);
		};
		for clip in clips {
			if clip.w >= plane {
				take(glam::Vec2::new(clip.x, clip.y) / clip.w);
			}
		}
		for bit in [1, 2, 4] {
			for from in (0..8).filter(|place| place & bit == 0) {
				let (a, b) = (clips[from], clips[from | bit]);
				if (a.w >= plane) != (b.w >= plane) {
					let crossing = a + (b - a) * ((plane - a.w) / (b.w - a.w));
					take(glam::Vec2::new(crossing.x, crossing.y) / plane);
				}
			}
		}
		if !any {
			return Rect { x0: 0, y0: 0, x1: 0, y1: 0 };
		}
		if !finite {
			return Rect::full(size);
		}
		let side = size as f32;
		// framebuffer y runs down
		let texel = |x: f32, y: f32| ((x * 0.5 + 0.5) * side, (0.5 - y * 0.5) * side);
		let (left, top) = texel(low.x, high.y);
		let (right, bottom) = texel(high.x, low.y);
		let clamp = |value: f32| value.clamp(0.0, side) as u32;
		Rect { x0: clamp(left.floor() - 2.0), y0: clamp(top.floor() - 2.0), x1: clamp(right.ceil() + 2.0), y1: clamp(bottom.ceil() + 2.0) }
	}
}

/// A few rectangles of a face's texels, apart from each other, that cover every texel of each rectangle added: one
/// added that overlaps any held joins them, and one more than [`Rects::MOST`] joins the one whose box grows least.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
#[doc(hidden)]
pub struct Rects {
	#[doc(hidden)]
	pub held: [Rect; Rects::MOST],
	#[doc(hidden)]
	pub count: u8,
}

impl Rects {
	pub const MOST: usize = 8;

	pub fn iter(&self) -> impl Iterator<Item = &Rect> {
		self.held[..self.count as usize].iter()
	}

	pub fn is_empty(&self) -> bool {
		self.count == 0
	}

	/// The texels they cover.
	pub fn area(&self) -> u64 {
		self.iter().map(|rect| rect.area()).sum()
	}

	fn take(&mut self, at: usize) -> Rect {
		let rect = self.held[at];
		self.count -= 1;
		self.held[at] = self.held[self.count as usize];
		rect
	}

	pub fn add(&mut self, mut rect: Rect) {
		if rect.is_empty() {
			return;
		}
		loop {
			while let Some(at) = self.held[..self.count as usize].iter().position(|held| held.overlaps(&rect)) {
				rect = rect.union(self.take(at));
			}
			if (self.count as usize) < Self::MOST {
				self.held[self.count as usize] = rect;
				self.count += 1;
				return;
			}
			let at = (0..self.count as usize).min_by_key(|&at| self.held[at].union(rect).area() - self.held[at].area()).expect("rects held");
			rect = rect.union(self.take(at));
		}
	}
}

/// One of a kept face's casters: its draw (in the casters' geometry) and the texels it can cover.
#[derive(Clone, Copy, Debug)]
#[doc(hidden)]
pub struct Member {
	pub draw: u32,
	pub rect: Rect,
}

/// A kept light's face: its casters, those in its static depth (by draw) and the others, drawn over that.
#[derive(Clone, Default, Debug)]
#[doc(hidden)]
pub struct Face {
	pub statics: Vec<Member>,
	pub dynamics: Vec<Member>,
}

impl Face {
	pub fn drawn(&self) -> bool {
		!self.statics.is_empty() || !self.dynamics.is_empty()
	}
}

/// What a light's faces hold in a live view whose kept light shadows keep each face's static casters' depth apart
/// (`R_OBJECT_STATIC_SHADOW_SPLIT`, on unless 0): its static casters' depth in one layer, and the face's own (static and
/// dynamic casters') in the maps the shaders read. A frame whose parts changed draws again only the faces they
/// reached then or reach now, and of each only the texels they can cover there: the face's depth put back from the
/// static depth there, the dynamic casters drawn over it there, and its moments made again where those texels reach
/// through the blur. A depth pass keeps each texel's nearest fragment whatever their order, so the texels hold what
/// drawing every caster at once would. A static caster that changes is taken out of the static depth the same way
/// (its texels cleared there and the static casters drawn again there).
#[doc(hidden)]
pub struct SplitLight {
	#[doc(hidden)]
	pub light: LightBits,
	pub faces: [Face; 6],
	/// By draw: the faces it is a caster of (bits 0-5) and whether it is static (bit 7)
	#[doc(hidden)]
	pub masks: Vec<u8>,
	/// The cut-out casters' colour maps with their levels, by draw
	#[doc(hidden)]
	pub cuts: Vec<(u32, Arc<GpuTexture>, Option<u32>)>,
}

const STATIC: u8 = 1 << 7;

impl SplitLight {
	/// A light drawn whole, its casters `members` by face (each static by its part's age, `ages` by draw).
	pub fn new(light: &ShadowLight, faces: [Face; 6], draws: usize, geometry: &PreparedGeometry) -> Self {
		let mut masks = vec![0u8; draws];
		let mut cuts = Vec::new();
		for (index, face) in faces.iter().enumerate() {
			for member in face.statics.iter() {
				masks[member.draw as usize] |= (1 << index) | STATIC;
			}
			for member in face.dynamics.iter() {
				masks[member.draw as usize] |= 1 << index;
			}
		}
		for (draw, &mask) in masks.iter().enumerate() {
			if mask != 0 {
				push_cut(&mut cuts, draw as u32, &geometry.draws[draw]);
			}
		}
		Self { light: light_bits(light), faces, masks, cuts }
	}
}

fn push_cut(cuts: &mut Vec<(u32, Arc<GpuTexture>, Option<u32>)>, index: u32, draw: &DrawItem) {
	if draw.shadow_cutout
		&& let Some(map) = draw.material.maps[0].clone()
	{
		let base = map.held().map(|held| held.base);
		cuts.push((index, map, base));
	}
}

/// What changed in a kept light's face this frame ([`SplitLight::update`]) and what to draw again.
#[derive(Default)]
#[doc(hidden)]
pub struct FaceChange {
	/// Texels of the static depth to clear and draw again from the static casters (a static caster changed there)
	pub statics: Rect,
	/// Casters taken into the static depth (drawn into it whole)
	pub promoted: Vec<u32>,
	/// Texels of the face's depth to put back from the static depth and draw the dynamic casters over
	pub dynamics: Rects,
	/// The face held no caster and holds one now (a point or spot light's: its depth is drawn anew, cleared)
	pub became_drawn: bool,
	/// The face held a caster and holds none now (a point or spot light's then takes the empty moments)
	pub became_empty: bool,
}

impl SplitLight {
	/// The faces' changes for a frame whose parts at `fresh` (by draw) changed, `ages` each draw's part's frames
	/// unchanged; `face_of` says which faces a draw is a caster of now with the texels it can cover (None: not a
	/// caster of the light). Updates the faces' casters to this frame's.
	pub fn update(&mut self, fresh: &[usize], draw_parts: &[u32], ages: &[u32], geometry: &PreparedGeometry, mut face_of: impl FnMut(usize, &DrawItem) -> Option<[Option<Rect>; 6]>) -> [FaceChange; 6] {
		let mut changes: [FaceChange; 6] = Default::default();
		let was_drawn: [bool; 6] = std::array::from_fn(|face| self.faces[face].drawn());
		for &draw in fresh {
			let index = draw as u32;
			// gone: its last frame's draw here
			let mask = std::mem::take(&mut self.masks[draw]);
			if mask != 0 {
				self.cuts.retain(|(cut, _, _)| *cut != index);
				for (face, change) in changes.iter_mut().enumerate() {
					if mask & (1 << face) == 0 {
						continue;
					}
					let kept = &mut self.faces[face];
					if mask & STATIC != 0 {
						if let Ok(at) = kept.statics.binary_search_by_key(&index, |member| member.draw) {
							change.statics = change.statics.union(kept.statics.remove(at).rect);
						}
					} else if let Some(at) = kept.dynamics.iter().position(|member| member.draw == index) {
						change.dynamics.add(kept.dynamics.swap_remove(at).rect);
					}
				}
			}
			// fresh: this frame's
			let item = &geometry.draws[draw];
			if let Some(rects) = face_of(draw, item) {
				let mut mask = 0u8;
				for (face, rect) in rects.iter().enumerate() {
					if let Some(rect) = rect {
						mask |= 1 << face;
						self.faces[face].dynamics.push(Member { draw: index, rect: *rect });
						changes[face].dynamics.add(*rect);
					}
				}
				self.masks[draw] = mask;
				if mask != 0 {
					push_cut(&mut self.cuts, index, item);
				}
			}
		}
		// dynamic casters unchanged long enough go into the static depth
		for (face, change) in changes.iter_mut().enumerate() {
			let kept = &mut self.faces[face];
			let mut at = 0;
			while at < kept.dynamics.len() {
				let member = kept.dynamics[at];
				if ages[draw_parts[member.draw as usize] as usize] >= STATIC_AFTER {
					kept.dynamics.swap_remove(at);
					let place = kept.statics.binary_search_by_key(&member.draw, |held| held.draw).unwrap_or_else(|place| place);
					kept.statics.insert(place, member);
					self.masks[member.draw as usize] |= STATIC;
					change.promoted.push(member.draw);
				} else {
					at += 1;
				}
			}
			// what the static depth lost there, the face's depth loses too
			change.dynamics.add(change.statics);
			change.became_drawn = !was_drawn[face] && kept.drawn();
			change.became_empty = was_drawn[face] && !kept.drawn();
		}
		changes
	}

	/// Names its casters by the draws they have now, `slots` by the ones they had.
	fn move_draws(&mut self, slots: &[u32]) {
		let mut masks = vec![0u8; slots.len()];
		for (&slot, &mask) in slots.iter().zip(&self.masks) {
			masks[slot as usize] = mask;
		}
		self.masks = masks;
		for face in &mut self.faces {
			for member in face.statics.iter_mut().chain(&mut face.dynamics) {
				member.draw = slots[member.draw as usize];
			}
			// ([`SplitLight::update`] looks a static caster up by its draw)
			face.statics.sort_unstable_by_key(|member| member.draw);
		}
		for (draw, ..) in &mut self.cuts {
			*draw = slots[*draw as usize];
		}
	}

	/// Whether the cut-out casters' colour maps hold the levels they held when drawn.
	fn cuts_hold(&self) -> bool {
		self.cuts.iter().all(|(_, map, base)| map.held().map(|held| held.base) == *base)
	}
}

/// The local lights' maps of a live view that keeps static casters apart ([`Frame::split_lights`]).
#[doc(hidden)]
pub struct SplitUse {
	pub depth: wgpu::Texture,
	pub statics: wgpu::Texture,
	pub points: Option<wgpu::Texture>,
	/// By the light's place: what its faces hold, when they are kept as they are (else it is drawn whole)
	pub held: Vec<Option<SplitLight>>,
	shape: [u32; 4],
	kinds: Vec<u8>,
}

/// What a light's face takes again of its moments this frame ([`super::Renderer::render_split_light_shadows`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[doc(hidden)]
pub enum FaceMoments {
	/// Nothing: they are as the frame before left them
	Kept,
	/// All of them (a face that holds no caster takes the empty moments)
	Whole,
	/// Those its depth's changed texels reach through the blur
	Texels(Rects),
}

/// The tiles (`tile` moment texels a side, by their place in the grid of them) of a light's moments of
/// `moment_size` whose blur, `reach` texels each way (point_shadow_moments.wgsl), takes a texel of `rect` of a
/// face of `size`: the moments' texels are the middle ones of the face's, and each tile's texels are the same
/// arithmetic whichever tiles a dispatch takes.
#[doc(hidden)]
pub fn moment_tiles(rect: Rect, size: u32, moment_size: u32, reach: u32, (tile_x, tile_y): (u32, u32)) -> Vec<(u32, u32)> {
	let margin = (size - moment_size) / 2;
	let within = Rect { x0: margin, y0: margin, x1: margin + moment_size, y1: margin + moment_size };
	// (what lies past the moments' side is read by none of them)
	if rect.is_empty() || !rect.overlaps(&within) {
		return Vec::new();
	}
	let low = |from: u32| from.saturating_sub(margin + reach);
	let high = |to: u32| (to + reach - margin).min(moment_size);
	let (x0, x1, y0, y1) = (low(rect.x0), high(rect.x1), low(rect.y0), high(rect.y1));
	if x0 >= x1 || y0 >= y1 {
		return Vec::new();
	}
	let mut tiles = Vec::new();
	for y in y0 / tile_y..=(y1 - 1) / tile_y {
		for x in x0 / tile_x..=(x1 - 1) / tile_x {
			tiles.push((x, y));
		}
	}
	tiles
}

/// The farthest from `origin` a point the face `matrix` keeps can lie (past its near plane, before its far one and
/// within its sides, as its rasteriser clips): a corner of that frustum, a little over for rounding; infinite where the
/// matrix has no inverse. A caster whose triangles all lie farther away (a shell round the light: [`DrawItem`]'s
/// `hollow`) draws nothing in the face.
#[doc(hidden)]
pub fn farthest_kept(matrix: &Mat4, origin: Vec3) -> f32 {
	let inverse = matrix.inverse();
	let mut farthest = 0.0f32;
	for corner in 0..8 {
		let clip = Vec3::new(if corner & 1 == 0 { -1.0 } else { 1.0 }, if corner & 2 == 0 { -1.0 } else { 1.0 }, if corner & 4 == 0 { 0.0 } else { 1.0 });
		let distance = inverse.project_point3(clip).distance(origin);
		if !distance.is_finite() {
			return f32::INFINITY;
		}
		farthest = farthest.max(distance);
	}
	farthest * 1.001 + 1e-3
}

/// Exact world transform of `draw_idx` when it is its part's main non-decal draw.
#[doc(hidden)]
pub fn draw_world(geometry: &PreparedGeometry, draw_idx: usize, draw: &DrawItem) -> Option<Affine3A> {
	let part = geometry.parts.get(*geometry.draw_parts.get(draw_idx)? as usize)?;
	let (local_inst, local_draw) = part.main?;
	let main_draw = part.draws.get(local_draw)?;
	if !Arc::ptr_eq(&main_draw.mesh, &draw.mesh) || main_draw.indices != draw.indices || main_draw.decal {
		return None;
	}
	let inst = part.instances.get(local_inst as usize)?;
	let mat = Mat4::from_cols_array_2d(&inst.model);
	if mat.row(3) != Vec4::W {
		return None;
	}
	Some(Affine3A::from_mat4(mat))
}

/// The members' draws in order.
#[doc(hidden)]
pub fn sorted(members: &[Member]) -> std::vec::IntoIter<u32> {
	let mut draws: Vec<u32> = members.iter().map(|member| member.draw).collect();
	draws.sort_unstable();
	draws.into_iter()
}

