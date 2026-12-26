//! Typed live-frame delta ingestion for zero-copy streaming from `r_engine::record::Recorder::take_typed`
//! into `r_object::scene::live::Live` without `.rbxm` or JSON serialization.
//!
//! Kill switch: `R_OBJECT_LIVE_TYPED_DELTA=0` disables typed delta ingestion and falls back to serialized
//! `LiveFrame` takes.

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use anyhow::Result;
use rbx_dom_weak::types::{Ref, Variant};
use rbx_dom_weak::{InstanceBuilder, Ustr};
use serde_json::{Value as Json, json};

use super::load::Document;
use super::playback::{Action, Emit, MotionKey};
use crate::video::CameraKey;

/// `R_OBJECT_LIVE_TYPED_DELTA=0` disables typed delta ingestion and falls back to serialized takes.
pub fn enabled() -> bool {
	static ENABLED: OnceLock<bool> = OnceLock::new();
	*ENABLED.get_or_init(|| std::env::var("R_OBJECT_LIVE_TYPED_DELTA").ok().as_deref().map(str::trim) != Some("0"))
}

/// `R_OBJECT_LIVE_STRIP_DEFAULTS=0` disables stripping reflection-default property entries from
/// non-GUI visual instances ingested into `Live::document`.
pub fn strip_defaults_enabled() -> bool {
	static ENABLED: OnceLock<bool> = OnceLock::new();
	*ENABLED.get_or_init(|| std::env::var("R_OBJECT_LIVE_STRIP_DEFAULTS").ok().as_deref().map(str::trim) != Some("0"))
}

/// Non-GUI visual/structural classes whose readers always fall back to `props::default` for
/// properties not listed in [`preserve_property`].
fn can_strip_defaults(class: &str) -> bool {
	matches!(
		class,
		"Part"
			| "MeshPart"
			| "WedgePart"
			| "CornerWedgePart"
			| "TrussPart"
			| "UnionOperation"
			| "IntersectOperation"
			| "NegateOperation"
			| "SpawnLocation"
			| "Seat"
			| "VehicleSeat"
			| "Model"
			| "Folder"
			| "Configuration"
			| "Attachment"
			| "Bone"
			| "SurfaceAppearance"
			| "Decal"
			| "Texture"
			| "SpecialMesh"
			| "BlockMesh"
			| "CylinderMesh"
			| "FileMesh"
			| "CharacterMesh"
			| "ParticleEmitter"
			| "Beam"
			| "Trail"
			| "Smoke"
			| "Fire"
			| "Sparkles"
			| "Explosion"
			| "ForceField"
			| "PointLight"
			| "SpotLight"
			| "SurfaceLight"
			| "Highlight"
			| "Motor6D"
			| "Weld"
			| "WeldConstraint"
			| "Accessory"
			| "Hat"
			| "Tool"
			| "Shirt"
			| "Pants"
			| "ShirtGraphic"
			| "BodyColors"
			| "WrapLayer"
			| "WrapTarget"
			| "Humanoid"
			| "Animator"
			| "Sound"
			| "ClickDetector"
			| "ProximityPrompt"
			| "StringValue"
			| "IntValue"
			| "NumberValue"
			| "BoolValue"
			| "ObjectValue"
			| "CFrameValue"
			| "Color3Value"
			| "Vector3Value"
			| "Sky"
			| "Atmosphere"
			| "BloomEffect"
			| "BlurEffect"
			| "ColorCorrectionEffect"
			| "DepthOfFieldEffect"
			| "SunRaysEffect"
	)
}

/// Physics-only or Studio-only properties never read by `r-object` scene extraction/rendering
/// (non-default values like `Anchored = true` or `UniqueId` can be dropped unconditionally on
/// non-GUI live instances). Note: `CanCollide`, `CanQuery`, `CanTouch`, `CollisionFidelity`,
/// `PhysicalConfigData`, and `PhysicsData` are kept because name-tag occlusion and the light
/// grid read them.
fn non_visual_property(name: &str) -> bool {
	matches!(
		name,
		"Anchored"
			| "Massless"
			| "RootPriority"
			| "Locked"
			| "Archivable"
			| "CollisionGroup"
			| "CollisionGroupId"
			| "CustomPhysicalProperties"
			| "EnableFluidForces"
			| "FluidFidelityInternal"
			| "AeroMeshData"
			| "SourceAssetId"
			| "HistoryId"
			| "UniqueId"
			| "SmoothNoOutlines"
			| "AssemblyLinearVelocity"
			| "AssemblyAngularVelocity"
			| "Velocity"
			| "RotVelocity"
			| "BackParamA"
			| "BackParamB"
			| "BottomParamA"
			| "BottomParamB"
			| "FrontParamA"
			| "FrontParamB"
			| "LeftParamA"
			| "LeftParamB"
			| "RightParamA"
			| "RightParamB"
			| "TopParamA"
			| "TopParamB"
			| "BackSurfaceInput"
			| "BottomSurfaceInput"
			| "FrontSurfaceInput"
			| "LeftSurfaceInput"
			| "RightSurfaceInput"
			| "TopSurfaceInput"
	)
}

/// Properties checked directly via `.properties.get` / `.contains_key` (or distinguishing absent
/// from explicitly empty, like content URIs and aliases) that must never be stripped.
fn preserve_property(name: &str) -> bool {
	matches!(
		name,
		"Attributes"
			| "Tags"
			| "PhysicalConfigData"
			| "PhysicsData"
			| "CollisionFidelity"
			| "HasSkinnedMesh"
			| "PrimaryPart"
			| "Part0"
			| "Part1"
			| "Attachment0"
			| "Attachment1"
			| "TextureSpeed"
			| "CFrame"
			| "Size"
			| "Color"
			| "Color3"
			| "Color3uint8"
			| "BrickColor"
			| "ColorMap"
			| "NormalMap"
			| "MetalnessMap"
			| "RoughnessMap"
			| "EmissiveMask"
			| "Texture"
			| "TextureID"
			| "TextureId"
			| "MeshId"
			| "Graphic"
			| "ShirtTemplate"
			| "PantsTemplate"
			| "Image"
			| "ClockTime"
			| "Technology"
			| "LightingStyle"
			| "PrioritizeLightingQuality"
			| "Source"
	) || name.ends_with("Content")
		|| name.ends_with("AssetId")
}

/// Removes reflection-default and non-visual properties from a normalized non-GUI instance so
/// `Live::document` does not retain hundreds of thousands of redundant `Variant` values while parked.
#[doc(hidden)]
pub fn strip_default_properties(instance: &mut rbx_dom_weak::Instance) {
	let class = instance.class;
	let class_str = class.as_str();
	if !can_strip_defaults(class_str) {
		return;
	}
	instance.properties.retain(|&name, value| {
		let name_str = name.as_str();
		if matches!(value, Variant::Tags(tags) if tags.is_empty())
			|| matches!(value, Variant::Attributes(attrs) if attrs.is_empty())
		{
			return false;
		}
		if matches!(value, Variant::Ref(_)) || super::nonfinite::matters(class_str, name_str, value) {
			return true;
		}
		if non_visual_property(name_str) {
			return false;
		}
		// An explicit body colour, even the default, takes priority over its BrickColor.
		if preserve_property(name_str) || (class_str == "BodyColors" && name_str.ends_with("Color3")) {
			return true;
		}
		super::props::default(class, name) != Some(value)
	});
}

/// Whether a recording's path is in its `PlayerGui` (ScreenGuis omitted when `screen == false`).
#[inline]
pub fn in_player_gui(path: &str) -> bool {
	path == "PlayerGui" || path.starts_with("PlayerGui.") || path.starts_with("PlayerGui[")
}

/// A scene folder root created on its first appearance (`~Lighting`, `PlayerGui`, `~Players`, `~Teams`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TypedDeltaFolder {
	pub class_name: &'static str,
	pub name: &'static str,
}

/// A new instance entering the live scene with its stable `record_id`.
#[derive(Debug)]
pub struct TypedDeltaInstance {
	pub record_id: u32,
	pub parent_record: Option<u32>,
	pub parent_folder: Option<&'static str>,
	pub create_folder: Option<TypedDeltaFolder>,
	pub class_name: String,
	pub name: String,
	pub path: String,
	pub properties: Vec<(Ustr, Variant)>,
	pub inline_refs: Vec<(Ustr, u32)>,
}

/// A completed file-level instance reference between records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TypedDeltaRef {
	pub source_record: u32,
	pub property: Ustr,
	pub target_record: u32,
}

/// Target of a [`TypedDeltaAction::Set`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypedDeltaTarget {
	Record(u32),
	Lighting,
	Clouds,
	/// The Terrain at the top of the recording
	Terrain,
	StarterGui,
}

/// Property value carried by [`TypedDeltaAction::Set`].
#[derive(Clone, Debug, PartialEq)]
pub enum TypedDeltaValue {
	Null,
	Bool(bool),
	Int(i64),
	Uint(u64),
	Float(f64),
	String(String),
	Json(Json),
}

impl TypedDeltaValue {
	pub fn to_json(&self) -> Json {
		match self {
			Self::Null => Json::Null,
			Self::Bool(b) => Json::Bool(*b),
			Self::Int(i) => json!(i),
			Self::Uint(u) => json!(u),
			Self::Float(f) => super::nonfinite::json(*f),
			Self::String(s) => Json::String(s.clone()),
			Self::Json(v) => v.clone(),
		}
	}
}

/// A typed playback action matching `playback::Action` semantics without JSON serialization.
#[derive(Clone, Debug, PartialEq)]
pub enum TypedDeltaAction {
	Set {
		at: f64,
		target: TypedDeltaTarget,
		property: Ustr,
		value: TypedDeltaValue,
	},
	SetRef {
		at: f64,
		record_id: u32,
		property: Ustr,
		target_record: Option<u32>,
	},
	Enabled {
		at: f64,
		record_id: u32,
		class: Ustr,
		enabled: bool,
	},
	TimeScale {
		at: f64,
		record_id: u32,
		class: Ustr,
		time_scale: f64,
	},
	Emit {
		at: f64,
		record_id: u32,
		class: Ustr,
		emit: u64,
		cframe: Option<[f64; 12]>,
		part_size: Option<[f64; 3]>,
	},
	Clear {
		at: f64,
		record_id: u32,
		class: Ustr,
	},
	Parent {
		at: f64,
		record_id: u32,
		parent_record: Option<u32>,
		parent_path: String,
	},
	Stage {
		at: f64,
		class: Ustr,
		shown: bool,
	},
}

/// One rounded motion key (`at` seconds since frame 0, 12-component CFrame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypedDeltaMotionKey {
	pub at: f64,
	pub cframe: [f64; 12],
}

/// One target's new motion keys in [`TypedDeltaFrame::motion_keys`]`[keys_start..keys_start + keys_len]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypedDeltaMotion {
	pub record_id: u32,
	pub physics_from: Option<f64>,
	pub keys_start: u32,
	pub keys_len: u32,
}

/// One rounded camera key.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TypedDeltaCameraKey {
	pub at: f64,
	pub cframe: [f64; 12],
	pub fov: f64,
}

/// One frame's typed streaming delta from the recorder.
#[derive(Debug, Default)]
pub struct TypedDeltaFrame {
	pub frame: u32,
	pub time: f64,
	pub instances: Vec<TypedDeltaInstance>,
	pub file_roots: Vec<InstanceBuilder>,
	pub refs: Vec<TypedDeltaRef>,
	pub actions: Vec<TypedDeltaAction>,
	pub motion: Vec<TypedDeltaMotion>,
	pub motion_keys: Vec<TypedDeltaMotionKey>,
	pub camera: Vec<TypedDeltaCameraKey>,
	pub frames: Vec<f64>,
	/// The terrain's chunks whose cells changed, one that emptied as Air, and every slot's entry ([`super::terrain::Voxels::encode`]'s
	/// form)
	pub terrain: Option<Vec<u8>>,
}

/// O(1) mapping from stable recorder `record_id`s to live `WeakDom` referents, scene paths, and motion track indices.
#[derive(Default)]
pub struct RecordTable {
	/// Indexed by `record_id`; `None` if omitted (e.g. `PlayerGui` when `screen == false`).
	refs: Vec<Option<Ref>>,
	paths: Vec<String>,
	/// Cached index in `Playback::motion`, indexed by `record_id`, for O(1) motion ingestion.
	motion: Vec<Option<usize>>,
	folders: HashMap<&'static str, Ref>,
}

/// Return value of [`RecordTable::apply_instances`]: grafted subtree roots and completed file refs.
pub type AppliedInstances = (Vec<Ref>, Vec<(Ref, &'static str)>);

impl RecordTable {
	pub fn new() -> Self {
		Self::default()
	}

	/// Returns the `WeakDom` referent for `record_id`, if present in the live document.
	#[inline]
	pub fn referent(&self, record_id: u32) -> Option<Ref> {
		self.refs.get(record_id as usize).copied().flatten()
	}

	/// Returns the scene path for `record_id`.
	#[inline]
	pub fn path(&self, record_id: u32) -> Option<&str> {
		self.paths.get(record_id as usize).map(String::as_str)
	}

	/// Returns the cached `Playback::motion` index for `record_id`, if already registered.
	#[inline]
	pub fn motion_index(&self, record_id: u32) -> Option<usize> {
		self.motion.get(record_id as usize).copied().flatten()
	}

	/// Caches the `Playback::motion` index for `record_id`.
	#[inline]
	pub fn set_motion_index(&mut self, record_id: u32, index: usize) {
		let slot = record_id as usize;
		if slot >= self.motion.len() {
			self.motion.resize(slot + 1, None);
		}
		self.motion[slot] = Some(index);
	}

	/// Directly inserts `frame`'s new instances, file roots, and completed file refs into
	/// `document.dom` with zero `.rbxm` serialization/deserialization and zero path lookups.
	/// Returns `(grafted_tops, completed_file_refs)` matching `Live::push`'s bookkeeping.
	pub fn apply_instances(&mut self, document: &mut Document, frame: &mut TypedDeltaFrame, screen: bool) -> Result<AppliedInstances> {
		let root = document.dom.root_ref();
		let mut grafted_tops: Vec<Ref> = Vec::new();
		let mut file_refs: Vec<(Ref, &'static str)> = Vec::new();
		let mut folders_created_this_take: Vec<&'static str> = Vec::new();
		let base = self.refs.len();
		for inst in &mut frame.instances {
			let record_id = inst.record_id as usize;
			if record_id >= self.refs.len() {
				self.refs.resize(record_id + 1, None);
				self.paths.resize(record_id + 1, String::new());
			}
			self.paths[record_id] = inst.path.clone();
			if !screen && (inst.parent_folder == Some("PlayerGui") || in_player_gui(&inst.path)) {
				continue;
			}
			if let Some(folder) = inst.create_folder
				&& (screen || folder.name != "PlayerGui")
			{
				let fref = document.dom.insert(root, InstanceBuilder::new(folder.class_name).with_name(folder.name));
				document.roots.push(fref);
				self.folders.insert(folder.name, fref);
				grafted_tops.push(fref);
				folders_created_this_take.push(folder.name);
			}
			let (parent, is_top_graft) = match (inst.parent_record, inst.parent_folder) {
				(Some(p), _) => {
					let Some(pref) = self.referent(p) else {
						continue;
					};
					(pref, (p as usize) < base)
				}
				(None, Some(folder)) => {
					let Some(&fref) = self.folders.get(folder) else {
						continue;
					};
					(fref, !folders_created_this_take.contains(&folder))
				}
				(None, None) => (root, true),
			};
			let props = std::mem::take(&mut inst.properties);
			let r = document.dom.insert(parent, InstanceBuilder::new(inst.class_name.as_str()).with_name(inst.name.as_str()).with_properties(props));
			if let Some(inserted) = document.dom.get_by_ref_mut(r) {
				super::load::normalize_typed_instance(inserted);
				if strip_defaults_enabled() {
					strip_default_properties(inserted);
				}
				inserted.properties.shrink_to_fit();
			}
			if parent == root {
				document.roots.push(r);
				match inst.class_name.as_str() {
					"Lighting" => document.lighting = Some(r),
					"MaterialService" => document.material_service = Some(r),
					_ => {}
				}
			}
			if is_top_graft {
				grafted_tops.push(r);
			}
			self.refs[record_id] = Some(r);
		}
		// Inline refs within this take's instances
		for inst in &frame.instances {
			let Some(src_ref) = self.referent(inst.record_id) else {
				continue;
			};
			for &(prop, target_id) in &inst.inline_refs {
				if let Some(dst_ref) = self.referent(target_id)
					&& let Some(holder) = document.dom.get_by_ref_mut(src_ref)
				{
					holder.properties.insert(prop, Variant::Ref(dst_ref));
				}
			}
		}
		// First-take file roots (~StarterGui, unplaced Lighting)
		for builder in frame.file_roots.drain(..) {
			let r = document.dom.insert(root, builder);
			document.roots.push(r);
			let mut stack = vec![r];
			while let Some(cur) = stack.pop() {
				if let Some(instance) = document.dom.get_by_ref(cur) {
					stack.extend_from_slice(instance.children());
				}
				if let Some(instance) = document.dom.get_by_ref_mut(cur) {
					super::load::normalize_typed_instance(instance);
				}
			}
			if let Some(instance) = document.dom.get_by_ref(r) {
				match instance.class.as_str() {
					"Lighting" => document.lighting = Some(r),
					"MaterialService" => document.material_service = Some(r),
					_ => {}
				}
			}
			grafted_tops.push(r);
		}
		// Cross-take / pending completed file references
		for r in &frame.refs {
			if let (Some(src), Some(dst)) = (self.referent(r.source_record), self.referent(r.target_record))
				&& let Some(holder) = document.dom.get_by_ref_mut(src)
			{
				holder.properties.insert(r.property, Variant::Ref(dst));
				file_refs.push((src, r.property.as_str()));
			}
		}
		Ok((grafted_tops, file_refs))
	}

	/// Converts typed actions into `playback::Action` entries without JSON serialization/deserialization.
	pub fn convert_actions(&self, frame: &TypedDeltaFrame, screen: bool, out: &mut Vec<Action>) {
		out.reserve(frame.actions.len());
		for action in &frame.actions {
			match action {
				TypedDeltaAction::Set { at, target, property, value } => {
					let target_path = match target {
						TypedDeltaTarget::Record(id) => {
							if !screen && self.referent(*id).is_none() {
								continue;
							}
							self.path(*id).unwrap_or("").to_string()
						}
						TypedDeltaTarget::Lighting => "Lighting".to_string(),
						TypedDeltaTarget::Clouds => "Workspace.Terrain.Clouds".to_string(),
						TypedDeltaTarget::Terrain => "Terrain".to_string(),
						TypedDeltaTarget::StarterGui => "~StarterGui".to_string(),
					};
					if !screen && in_player_gui(&target_path) {
						continue;
					}
					let mut set = BTreeMap::new();
					set.insert(property.to_string(), value.to_json());
					out.push(Action { at: *at as f32, target: target_path, set, ..Default::default() });
				}
				TypedDeltaAction::SetRef { at, record_id, property, target_record } => {
					if !screen && self.referent(*record_id).is_none() {
						continue;
					}
					let target_path = self.path(*record_id).unwrap_or("").to_string();
					if !screen && in_player_gui(&target_path) {
						continue;
					}
					let val = match target_record.and_then(|id| self.path(id)) {
						Some(p) => Json::String(p.to_string()),
						None => Json::Null,
					};
					let mut set = BTreeMap::new();
					set.insert(property.to_string(), val);
					out.push(Action { at: *at as f32, target: target_path, set, ..Default::default() });
				}
				TypedDeltaAction::Enabled { at, record_id, class, enabled } => {
					if !screen && self.referent(*record_id).is_none() {
						continue;
					}
					let target_path = self.path(*record_id).unwrap_or("").to_string();
					if !screen && in_player_gui(&target_path) {
						continue;
					}
					out.push(Action { at: *at as f32, target: target_path, class: Some(class.to_string()), enabled: Some(*enabled), ..Default::default() });
				}
				TypedDeltaAction::TimeScale { at, record_id, class, time_scale } => {
					if !screen && self.referent(*record_id).is_none() {
						continue;
					}
					let target_path = self.path(*record_id).unwrap_or("").to_string();
					if !screen && in_player_gui(&target_path) {
						continue;
					}
					out.push(Action { at: *at as f32, target: target_path, class: Some(class.to_string()), time_scale: Some(*time_scale as f32), ..Default::default() });
				}
				TypedDeltaAction::Emit { at, record_id, class, emit, cframe, part_size } => {
					if !screen && self.referent(*record_id).is_none() {
						continue;
					}
					let target_path = self.path(*record_id).unwrap_or("").to_string();
					if !screen && in_player_gui(&target_path) {
						continue;
					}
					out.push(Action {
						at: *at as f32,
						target: target_path,
						class: Some(class.to_string()),
						emit: Some(Emit::Count(*emit as u32)),
						cframe: cframe.map(|c| c.iter().map(|&v| v as f32).collect()),
						part_size: part_size.map(|s| [s[0] as f32, s[1] as f32, s[2] as f32]),
						..Default::default()
					});
				}
				TypedDeltaAction::Clear { at, record_id, class } => {
					if !screen && self.referent(*record_id).is_none() {
						continue;
					}
					let target_path = self.path(*record_id).unwrap_or("").to_string();
					if !screen && in_player_gui(&target_path) {
						continue;
					}
					out.push(Action { at: *at as f32, target: target_path, class: Some(class.to_string()), clear: true, ..Default::default() });
				}
				TypedDeltaAction::Parent { at, record_id, parent_record: _, parent_path } => {
					if !screen && self.referent(*record_id).is_none() {
						continue;
					}
					let target_path = self.path(*record_id).unwrap_or("").to_string();
					if !screen && in_player_gui(&target_path) {
						continue;
					}
					out.push(Action { at: *at as f32, target: target_path, parent: Some(parent_path.clone()), ..Default::default() });
				}
				TypedDeltaAction::Stage { at, class, shown } => {
					out.push(Action {
						at: *at as f32,
						target: "Lighting".to_string(),
						class: Some(class.to_string()),
						parent: Some(if *shown { "Lighting".to_string() } else { String::new() }),
						..Default::default()
					});
				}
			}
		}
	}

	/// Appends one [`TypedDeltaMotion`] entry's keys as `playback::MotionKey`s directly into `dst` without an
	/// intermediate `Vec`, returning the maximum key timestamp appended (or `f32::NEG_INFINITY` if empty).
	pub fn extend_motion_keys(&self, frame: &TypedDeltaFrame, entry: &TypedDeltaMotion, dst: &mut Vec<MotionKey>) -> f32 {
		let start = entry.keys_start as usize;
		let end = start + entry.keys_len as usize;
		let slice = &frame.motion_keys[start..end];
		dst.reserve(slice.len());
		let mut max_at = f32::NEG_INFINITY;
		for k in slice {
			let at = k.at as f32;
			max_at = max_at.max(at);
			dst.push(MotionKey {
				at,
				cframe: k.cframe.iter().map(|&v| v as f32).collect(),
				easing: None,
				direction: None,
			});
		}
		max_at
	}

	/// Converts [`TypedDeltaCameraKey`]s into `video::CameraKey`s.
	pub fn camera_keys(frame: &TypedDeltaFrame) -> Vec<CameraKey> {
		frame
			.camera
			.iter()
			.map(|k| CameraKey {
				at: k.at as f32,
				cframe: k.cframe.map(|v| v as f32),
				fov: super::nonfinite::field_of_view(k.fov as f32),
			})
			.collect()
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use rbx_dom_weak::{WeakDom, ustr};

	/// A live scene draws the materials its recording's MaterialService states: the generation, which normalizing the instance
	/// moves to the property's own name (it read as off then, whatever the place saved), the overrides, and each variant once.
	#[test]
	fn a_live_scene_draws_the_materials_its_recording_states() {
		for (stated, use_2022) in [(Some(true), true), (Some(false), false), (None, false)] {
			let variant = InstanceBuilder::new("MaterialVariant").with_name("Meadow").with_property("StudsPerTile", 3.0f32);
			let mut service = InstanceBuilder::new("MaterialService").with_name("MaterialService").with_property("GrassName", "Meadow").with_child(variant);
			if let Some(on) = stated {
				service = service.with_property("Use2022MaterialsXml", on);
			}
			let mut live = crate::scene::live::Live::new();
			live.push_typed(TypedDeltaFrame { file_roots: vec![service], frames: vec![0.0], ..Default::default() }).unwrap();
			let materials = live.scene().unwrap().materials;
			assert_eq!(materials.use_2022, use_2022, "{stated:?}");
			assert_eq!(materials.variants.iter().map(|variant| variant.name.as_str()).collect::<Vec<_>>(), ["Meadow"], "{stated:?}");
			assert_eq!(materials.overrides.iter().map(|(_, name)| name.as_str()).collect::<Vec<_>>(), ["Meadow"], "{stated:?}");
		}
	}

	/// A live scene's materials follow its recording's records: an override set and cleared, a MaterialVariant that leaves the
	/// MaterialService and comes back, one added later, one in a Folder, and a value written to one, each from the frame it is in. A
	/// variant out of the service draws nothing ("must be a descendant of MaterialService": MaterialService:GetMaterialVariant's
	/// reference page).
	#[test]
	fn a_live_scenes_materials_follow_its_records() {
		let instance = |record_id: u32, parent_record: Option<u32>, class: &str, name: &str, path: &str, properties: Vec<(Ustr, Variant)>| TypedDeltaInstance {
			record_id,
			parent_record,
			parent_folder: None,
			create_folder: None,
			class_name: class.into(),
			name: name.into(),
			path: path.into(),
			properties,
			inline_refs: Vec::new(),
		};
		let brick = || vec![(ustr("BaseMaterial"), Variant::Enum(rbx_dom_weak::types::Enum::from_u32(848)))];
		let set = |at: f64, record: u32, property: &str, value: TypedDeltaValue| TypedDeltaAction::Set { at, target: TypedDeltaTarget::Record(record), property: ustr(property), value };
		let parent = |at: f64, record_id: u32, parent: Option<(u32, &str)>| TypedDeltaAction::Parent {
			at,
			record_id,
			parent_record: parent.map(|(record, _)| record),
			parent_path: parent.map(|(_, path)| path.to_string()).unwrap_or_default(),
		};
		let name = |text: &str| TypedDeltaValue::String(text.into());
		let mut live = crate::scene::live::Live::new();
		let mut frame = 0u32;
		let mut shown = |instances: Vec<TypedDeltaInstance>, actions: &dyn Fn(f64) -> Vec<TypedDeltaAction>| -> String {
			let time = f64::from(frame) / 60.0;
			live.push_typed(TypedDeltaFrame { frame, time, instances, actions: actions(time), frames: vec![time], ..Default::default() }).unwrap();
			frame += 1;
			let materials = live.scene().unwrap().materials;
			let drawn = |named: &str| materials.variant(848, named).map(|variant| format!("{}@{}", variant.name, variant.studs_per_tile)).unwrap_or_else(|| "built-in".into());
			// (what a Brick part that names none draws, and one that names each)
			format!("{} {} {}", drawn(""), drawn("Worn"), drawn("Late"))
		};
		let start = vec![
			instance(0, None, "MaterialService", "MaterialService", "MaterialService", vec![(ustr("Use2022MaterialsXml"), Variant::Bool(true))]),
			instance(1, Some(0), "MaterialVariant", "Worn", "MaterialService.Worn", brick()),
			instance(2, None, "Part", "Wall", "Wall", vec![(ustr("Material"), Variant::Enum(rbx_dom_weak::types::Enum::from_u32(848)))]),
		];
		assert_eq!(shown(start, &|_| Vec::new()), "built-in Worn@10 built-in");
		assert_eq!(shown(Vec::new(), &|at| vec![set(at, 0, "BrickName", name("Worn"))]), "Worn@10 Worn@10 Worn@10", "an override set");
		assert_eq!(shown(Vec::new(), &|_| Vec::new()), "Worn@10 Worn@10 Worn@10", "a still frame");
		assert_eq!(shown(Vec::new(), &|at| vec![set(at, 1, "StudsPerTile", TypedDeltaValue::Float(6.0))]), "Worn@6 Worn@6 Worn@6", "a variant's value");
		assert_eq!(shown(Vec::new(), &|at| vec![parent(at, 1, None)]), "built-in built-in built-in", "the variant taken out");
		// (a rename: the old name's record leaves as the new one's comes, hidden in the file until then)
		let late = vec![instance(3, Some(0), "Folder", "~Variant", "MaterialService.~Variant", Vec::new()), instance(4, Some(3), "MaterialVariant", "Late", "MaterialService.~Variant.Late", brick())];
		let comes = |at: f64| vec![parent(0.0, 4, None), parent(at, 4, Some((3, "MaterialService.~Variant")))];
		assert_eq!(shown(late, &comes), "built-in built-in Late@10", "a variant added, in a Folder");
		assert_eq!(shown(Vec::new(), &|at| vec![set(at, 0, "BrickName", name("Late"))]), "Late@10 Late@10 Late@10", "the override names it");
		assert_eq!(shown(Vec::new(), &|at| vec![parent(at, 1, Some((0, "MaterialService")))]), "Late@10 Worn@6 Late@10", "the first one put back");
		assert_eq!(shown(Vec::new(), &|at| vec![set(at, 0, "BrickName", name("Brick"))]), "built-in Worn@6 Late@10", "cleared by the material's own name");
		assert_eq!(shown(Vec::new(), &|at| vec![set(at, 0, "BrickName", name(""))]), "built-in Worn@6 Late@10", "cleared by no name");
	}

	#[test]
	fn record_table_grafts_instances_and_converts_actions_without_rbxm_or_json() {
		let mut doc = Document::new(WeakDom::new(InstanceBuilder::new("DataModel")));
		let mut table = RecordTable::new();
		let mut frame = TypedDeltaFrame {
			frame: 0,
			time: 0.0,
			instances: vec![
				TypedDeltaInstance {
					record_id: 0,
					parent_record: None,
					parent_folder: None,
					create_folder: None,
					class_name: "Part".into(),
					name: "A".into(),
					path: "A".into(),
					properties: vec![(ustr("Transparency"), Variant::Float32(0.0))],
					inline_refs: Vec::new(),
				},
				TypedDeltaInstance {
					record_id: 1,
					parent_record: Some(0),
					parent_folder: None,
					create_folder: None,
					class_name: "Attachment".into(),
					name: "A0".into(),
					path: "A.A0".into(),
					properties: Vec::new(),
					inline_refs: Vec::new(),
				},
				TypedDeltaInstance {
					record_id: 2,
					parent_record: None,
					parent_folder: Some("PlayerGui"),
					create_folder: Some(TypedDeltaFolder { class_name: "PlayerGui", name: "PlayerGui" }),
					class_name: "ScreenGui".into(),
					name: "Hud".into(),
					path: "PlayerGui.Hud".into(),
					properties: Vec::new(),
					inline_refs: Vec::new(),
				},
			],
			actions: vec![
				TypedDeltaAction::Set { at: 0.01667, target: TypedDeltaTarget::Record(0), property: ustr("Transparency"), value: TypedDeltaValue::Float(0.5) },
				TypedDeltaAction::Set { at: 0.01667, target: TypedDeltaTarget::Record(0), property: ustr("TeamColor"), value: TypedDeltaValue::Int(21) },
				TypedDeltaAction::Set { at: 0.01667, target: TypedDeltaTarget::Record(2), property: ustr("Enabled"), value: TypedDeltaValue::Bool(false) },
			],
			motion: vec![TypedDeltaMotion { record_id: 0, physics_from: None, keys_start: 0, keys_len: 1 }],
			motion_keys: vec![TypedDeltaMotionKey { at: 0.01667, cframe: [1.0, 2.0, 3.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] }],
			camera: vec![TypedDeltaCameraKey { at: 0.0, cframe: [0.0, 5.0, 10.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 70.0 }],
			frames: vec![0.0],
			..Default::default()
		};
		let (tops, refs) = table.apply_instances(&mut doc, &mut frame, false).unwrap();
		assert_eq!(tops.len(), 1);
		assert!(refs.is_empty());
		assert!(table.referent(0).is_some());
		assert!(table.referent(1).is_some());
		// ScreenGui omitted when screen == false
		assert!(table.referent(2).is_none());
		let mut actions = Vec::new();
		table.convert_actions(&frame, false, &mut actions);
		assert_eq!(actions.len(), 2);
		assert_eq!(actions[0].target, "A");
		assert_eq!(actions[0].set.get("Transparency"), Some(&json!(0.5)));
		assert_eq!(actions[1].target, "A");
		assert_eq!(actions[1].set.get("TeamColor").and_then(Json::as_u64), Some(21));
		let mut keys = Vec::new();
		table.extend_motion_keys(&frame, &frame.motion[0], &mut keys);
		assert_eq!(keys.len(), 1);
		assert_eq!(keys[0].cframe[0], 1.0);
		let cam = RecordTable::camera_keys(&frame);
		assert_eq!(cam.len(), 1);
		assert_eq!(cam[0].fov, 70.0);
	}
}
