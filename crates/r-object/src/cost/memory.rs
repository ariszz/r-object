//! Upper-bound memory estimates in bytes for referenced authored mesh and texture assets in
//! `r-object cost`: every distinct mesh asset and authored texture asset referenced by a scene is
//! deduplicated by canonical asset ID / content URI and counted once, with measured encoded file
//! bytes, assumed GPU mesh buffer bytes (FileMesh 40 B vertex + 8 B skinning envelope layout,
//! assumed u16/u32 indices and once-per-mesh bone matrices), derived uncompressed RGBA8 base and
//! full mip-chain bytes, derived desktop BC1/BC3 full mip-chain bytes, and derived mobile ETC2
//! full mip-chain bytes (8 bytes a 4x4 block for opaque images, 16 with alpha).
//!
//! These totals are upper-bound asset estimates, not measured Roblox client VRAM residency: every
//! mip level of every referenced texture is counted whether drawn or streamed, and built-in
//! material texture packs, plain primitive part geometry, Terrain, UI, default Sky textures, and
//! per-instance posed skinning buffers are excluded.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use rayon::prelude::*;
use r_object_assets::{Assets, ContentId, Download};
use r_object_image::PixelFormat;
use serde::Serialize;

use super::meshes::{self, MeshStats, Meshes};
use crate::scene::{Scene, props};

/// Heaviest entries kept in `top` for meshes and textures.
const TOP_LIST: usize = 20;

/// Built-in default Sky textures (left out when a place has a default Sky unchanged from Roblox's).
const DEFAULT_SKY_PREFIX: &str = "rbxasset://textures/sky/sky512_";
const DEFAULT_SUN: &str = "rbxasset://sky/sun.jpg";
const DEFAULT_MOON: &str = "rbxasset://sky/moon.jpg";

/// Explicit basis for one memory figure family (`measured`, `derived`, `assumed`, or `unrecorded`).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BasisNote {
	pub basis: &'static str,
	pub detail: &'static str,
	#[serde(skip_serializing_if = "Option::is_none")]
	pub settle_with: Option<&'static str>,
}

/// Basis recorded for every memory metric in [`MemoryReport`].
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryBasis {
	pub mesh_file_bytes: BasisNote,
	pub mesh_gpu_bytes: BasisNote,
	pub texture_file_bytes: BasisNote,
	pub texture_rgba8_bytes: BasisNote,
	pub texture_desktop_bc_bytes: BasisNote,
	pub texture_mobile_etc2_bytes: BasisNote,
	pub texture_mobile_astc_bytes: BasisNote,
}

impl Default for MemoryBasis {
	fn default() -> Self {
		Self {
			mesh_file_bytes: BasisNote {
				basis: "measured",
				detail: "exact encoded byte length of each unique loaded mesh file or inline union MeshData",
				settle_with: None,
			},
			mesh_gpu_bytes: BasisNote {
				basis: "assumed",
				detail: "from the recorded FileMesh binary layout (notes/mesh.md: 12 B pos + 12 B normal + 8 B UV + 4 B tangent + 4 B color = 40 B full vertex, 8 B/vertex skinning envelopes) with assumed u16/u32 indices and 64 B/bone matrices counted once per unique mesh (not per posed instance). No upper bound: over seven batches of 309 uploaded meshes Studio 0.751's GraphicsMeshParts grew 1.06 to 1.75 times as much, 1.43 times over all, with the levels of detail its MeshStreamingAndImprovedLods adds",
				settle_with: Some("Stats:GetMemoryUsageMbForTag(GraphicsMeshParts) of a client whose place has MeshStreamingAndImprovedLods Disabled."),
			},
			texture_file_bytes: BasisNote {
				basis: "measured",
				detail: "exact encoded byte length of uploaded and local image files",
				settle_with: None,
			},
			texture_rgba8_bytes: BasisNote {
				basis: "derived",
				detail: "upper bound: full uncompressed RGBA8 base and mip chain down to 1x1 from decoded texture dimensions (ignores progressive mip streaming)",
				settle_with: None,
			},
			texture_desktop_bc_bytes: BasisNote {
				basis: "measured",
				detail: "full BC1/BC3 mip chain from decoded dimensions (a DDS file's own block format; BC1 for opaque non-normal uploads, BC3 for alpha or normal ones), which the GraphicsTexture memory of client 0.751 grew by for textures in the world once loaded in full (it loads fewer mips for what is small on screen, so this is the most they take); a GUI's image the full RGBA8 mip chain twice",
				settle_with: Some("Live client memory profiler capture to measure streamed mip residency."),
			},
			texture_mobile_etc2_bytes: BasisNote {
				basis: "derived",
				detail: "upper bound: full ETC2 mip chain at the upload's dimensions, ETC2 RGB8 (8 B a 4x4 block) for opaque images and ETC2 RGBA8 (16 B) for images with alpha",
				settle_with: None,
			},
			texture_mobile_astc_bytes: BasisNote {
				basis: "unrecorded",
				detail: "whether phones draw ASTC is not known here; no ASTC figure is emitted",
				settle_with: Some("Memory figures of a phone's client for the same place."),
			},
		}
	}
}

/// A memory category explicitly excluded from [`MemoryReport`] totals.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryUnmodeled {
	pub kind: &'static str,
	pub reason: &'static str,
	pub settle_with: &'static str,
}

fn default_unmodeled() -> Vec<MemoryUnmodeled> {
	vec![
		MemoryUnmodeled {
			kind: "builtInMaterialPacks",
			reason: "Only MaterialVariant maps/packs and authored SurfaceAppearance/part/decal/effect/custom-sky textures are counted; built-in Roblox material texture packs are omitted.",
			settle_with: "Add built-in material pack resolution from MaterialService if full-place material residency is needed.",
		},
		MemoryUnmodeled {
			kind: "primitivePartGeometry",
			reason: "Plain primitive parts (Block, Ball, Cylinder, Wedge, CornerWedge, Truss, non-FileMesh SpecialMesh) are omitted from mesh bytes.",
			settle_with: "Live client geometry memory counter capture.",
		},
		MemoryUnmodeled {
			kind: "terrainAndUi",
			reason: "Roblox Terrain voxels, Terrain Grass, GUI fonts, and default Sky textures are omitted.",
			settle_with: "Live client / Studio memory profiler capture.",
		},
		MemoryUnmodeled {
			kind: "streamingAndRuntimeResidency",
			reason: "Every mip level of every referenced texture is counted whether drawn or streamed; per-instance posed skinning buffers, render targets, shadow maps, and GPU driver padding are omitted.",
			settle_with: "Live client Developer Console / Stats memory capture on the same views.",
		},
		MemoryUnmodeled {
			kind: "mobileAstcFormat",
			reason: "Whether phones draw ASTC is not known here, so no mobile ASTC total is printed or emitted.",
			settle_with: "A phone's own memory figures (the Developer Console's) beside the ETC2 estimate.",
		},
	]
}

/// Where a loaded texture's dimensions and file bytes came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TextureSource {
	/// Roblox uploaded image asset (`fetch` on `ContentId::Asset`), as downloaded (at most 1024 x 1024).
	Upload,
	/// Local filesystem image (`file://` or path).
	Local,
	/// Built-in Studio install texture (`rbxasset://`).
	Studio,
}

/// Byte subtotals for textures loaded from one [`TextureSource`].
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureSourceTotals {
	pub count: u64,
	pub file_bytes: u64,
	pub rgba8_mip_bytes: u64,
	pub desktop_bc_mip_bytes: u64,
	pub mobile_etc2_mip_bytes: u64,
}

/// Provenance breakdown showing how many unique textures and bytes came from each source.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureSources {
	pub upload: TextureSourceTotals,
	pub local: TextureSourceTotals,
	pub studio: TextureSourceTotals,
}

/// Assets whose bytes could not be read or decoded.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingMemory {
	pub meshes: u64,
	pub mesh_instances: u64,
	pub textures: u64,
	pub texture_references: u64,
	/// Total distinct missing assets (`meshes + textures`).
	pub assets: u64,
	/// Explanation of which bytes could not be counted (`None` when complete).
	#[serde(skip_serializing_if = "Option::is_none")]
	pub uncounted_bytes: Option<String>,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub mesh_ids: Vec<String>,
	#[serde(skip_serializing_if = "Vec::is_empty")]
	pub texture_ids: Vec<String>,
}

/// Complete deduplicated upper-bound memory estimate for a scene (or union of timeline scenes).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryReport {
	/// Always `"upper-bound-estimate"`: full asset chains, not measured client VRAM residency.
	pub kind: &'static str,
	/// True when any mesh or texture failed to load (totals exclude them).
	pub partial: bool,
	/// Deduplication key: canonical asset ID / content URI (two distinct files with identical bytes count twice).
	pub deduplicated_by: &'static str,
	pub basis: MemoryBasis,
	pub unmodeled: Vec<MemoryUnmodeled>,
	pub missing: MissingMemory,
	pub meshes: MeshMemory,
	pub textures: TextureMemory,
	pub total_gpu_bytes: TotalGpuBytes,
}

impl Default for MemoryReport {
	fn default() -> Self {
		Self {
			kind: "upper-bound-estimate",
			partial: false,
			deduplicated_by: "canonical-asset-id",
			basis: MemoryBasis::default(),
			unmodeled: default_unmodeled(),
			missing: MissingMemory::default(),
			meshes: MeshMemory::default(),
			textures: TextureMemory::default(),
			total_gpu_bytes: TotalGpuBytes::default(),
		}
	}
}

/// Upper-bound estimated GPU bytes across unique loaded meshes and full texture mip chains.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TotalGpuBytes {
	/// True when any mesh, texture, or pack failed to load; sums cover loaded assets only.
	pub partial: bool,
	/// Distinct meshes + textures whose bytes could not be counted.
	pub uncounted_assets: u64,
	/// Assumed mesh GPU bytes + derived uncompressed RGBA8 full mip-chain bytes.
	pub rgba8: u64,
	/// Assumed mesh GPU bytes + derived desktop BC1/BC3 full mip-chain bytes.
	pub desktop_bc: u64,
	/// Assumed mesh GPU bytes + derived mobile ETC2 full mip-chain bytes (`notes/image.md` vkFormat 147/151 at desktop/upload dimensions).
	pub mobile_etc2: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshMemory {
	/// Distinct mesh assets referenced by the scene (counted once each).
	pub unique: u64,
	/// Distinct meshes that loaded and are included in the byte totals.
	pub loaded: u64,
	/// Total part instances referencing those meshes.
	pub instances: u64,
	/// Encoded file bytes across unique loaded meshes.
	pub file_bytes: u64,
	/// Vertex buffer GPU bytes across unique loaded meshes.
	pub vertex_bytes: u64,
	/// Index buffer GPU bytes across unique loaded meshes.
	pub index_bytes: u64,
	/// Skinning GPU bytes across unique loaded meshes.
	pub skinning_bytes: u64,
	/// Total packed GPU geometry bytes (`vertexBytes + indexBytes + skinningBytes`).
	pub gpu_bytes: u64,
	/// Distinct meshes that failed to load or decode (their bytes are uncounted).
	pub missing: u64,
	/// Part instances referencing missing meshes.
	pub missing_instances: u64,
	/// Heaviest unique meshes by GPU bytes (ties by id).
	pub top: Vec<MeshEntry>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshEntry {
	pub id: String,
	pub instances: u64,
	pub vertices: u32,
	pub indices: u32,
	pub lods: usize,
	pub skinned: bool,
	pub file_bytes: u64,
	pub vertex_bytes: u64,
	pub index_bytes: u64,
	pub skinning_bytes: u64,
	pub gpu_bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureMemory {
	/// Distinct authored texture assets referenced by the scene (counted once each).
	pub unique: u64,
	/// Distinct textures that loaded and are included in the byte totals.
	pub loaded: u64,
	/// Total texture references across parts, decals, surface appearances, effects and custom skies.
	pub references: u64,
	/// Encoded bytes on disk / downloaded across unique loaded textures.
	pub file_bytes: u64,
	/// True when any texture failed to load (making `fileBytes` partial).
	pub file_bytes_partial: bool,
	/// Uncompressed RGBA8 level-0 (base mip) GPU bytes across unique loaded textures.
	pub rgba8_base_bytes: u64,
	/// Uncompressed RGBA8 full mip-chain GPU bytes across unique loaded textures.
	pub rgba8_mip_bytes: u64,
	/// Desktop block-compressed (BC1/BC3) full mip-chain GPU bytes (derived upper bound).
	pub desktop_bc_mip_bytes: u64,
	/// Mobile ETC2 full mip-chain GPU bytes (derived upper bound).
	pub mobile_etc2_mip_bytes: u64,
	/// Distinct textures that failed to load or decode (their bytes are uncounted).
	pub missing: u64,
	/// Scene references pointing to missing textures.
	pub missing_references: u64,
	/// Counts and byte subtotals broken down by where each loaded texture came from.
	pub sources: TextureSources,
	/// Heaviest unique textures by RGBA8 mip-chain GPU bytes (ties by id).
	pub top: Vec<TextureEntry>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureEntry {
	pub id: String,
	pub references: u64,
	pub source: TextureSource,
	pub width: u32,
	pub height: u32,
	pub layers: u32,
	pub depth: u32,
	pub format: &'static str,
	pub desktop_bc_format: &'static str,
	pub mobile_etc2_format: &'static str,
	pub has_alpha: bool,
	pub file_bytes: u64,
	pub rgba8_base_bytes: u64,
	pub rgba8_mip_bytes: u64,
	pub desktop_bc_mip_bytes: u64,
	pub mobile_etc2_mip_bytes: u64,
}

/// Decoded metadata for one unique texture asset.
#[derive(Clone, Debug)]
pub struct TextureInfo {
	pub source: TextureSource,
	pub width: u32,
	pub height: u32,
	pub layers: u32,
	pub depth: u32,
	pub format: PixelFormat,
	pub has_alpha: bool,
	pub file_bytes: u64,
}

#[derive(Clone, Debug)]
struct TextureWanted {
	/// Original URI for fetching.
	uri: String,
	/// Whether any reference uses this texture as a normal map.
	is_normal: bool,
	/// Whether any reference reads it Pixelated, so uncompressed (Decal.ResampleMode: "Pixelated mode uses uncompressed texture assets").
	uncompressed: bool,
	/// Whether a GUI draws it: a copy of its own, apart from the same image in the world.
	gui: bool,
	/// Reference count across the scene.
	references: u64,
}

fn is_asset_id(uri: &str) -> bool {
	matches!(ContentId::parse(uri), Ok(ContentId::Asset { .. }))
}

fn is_default_sky_texture(uri: &str) -> bool {
	let trimmed = uri.trim();
	trimmed.starts_with(DEFAULT_SKY_PREFIX) || trimmed == DEFAULT_SUN || trimmed == DEFAULT_MOON
}

/// Measures deduplicated mesh and texture memory for one scene.
pub fn measure(scene: &Scene, meshes: &Meshes, assets: &Assets) -> MemoryReport {
	let mut collector = MemoryCollector::default();
	collector.add_scene(scene, assets);
	collector.finish(&meshes.stats, assets)
}

/// Incremental collector for deduplicated mesh and texture references across one or more scenes
/// (allows multi-frame timeline runs to accumulate memory without retaining every frame's `Scene`).
#[derive(Default)]
pub struct MemoryCollector {
	mesh_instances: BTreeMap<String, u64>,
	wanted: BTreeMap<String, TextureWanted>,
	pack_cache: HashMap<String, Option<PackMaps>>,
	warmed_packs: std::collections::HashSet<String>,
}

impl MemoryCollector {
	/// Records one scene's mesh and texture references into the collector.
	pub fn add_scene(&mut self, scene: &Scene, assets: &Assets) {
		let mut frame_counts: HashMap<String, u64> = HashMap::new();
		for part in &scene.parts {
			if let Some(key) = meshes::mesh_key(&part.geometry) {
				*frame_counts.entry(key).or_default() += 1;
			}
		}
		for (key, count) in frame_counts {
			let entry = self.mesh_instances.entry(key).or_default();
			*entry = (*entry).max(count);
		}

		if !assets.offline() {
			let offline_assets = assets.with_offline(true);
			let mut uncached_packs = Vec::new();
			for part in &scene.parts {
				if let Some(pack) = part.surface_appearance.as_ref().and_then(|a| a.texture_pack.as_deref())
					&& is_asset_id(pack)
					&& self.warmed_packs.insert(meshes::canonical(pack))
					&& offline_assets.fetch(pack).is_err()
				{
					uncached_packs.push(Download::Asset(pack.trim().to_string()));
				}
				if let Some(pack) = scene.materials.variant(part.material, &part.material_variant).and_then(|v| v.texture_pack.as_deref())
					&& is_asset_id(pack)
					&& self.warmed_packs.insert(meshes::canonical(pack))
					&& offline_assets.fetch(pack).is_err()
				{
					uncached_packs.push(Download::Asset(pack.trim().to_string()));
				}
			}
			if !uncached_packs.is_empty() {
				assets.warm(&uncached_packs);
			}
		}

		let mut frame_refs: BTreeMap<String, TextureWanted> = BTreeMap::new();
		collect_scene_textures(scene, assets, &mut self.pack_cache, &mut frame_refs);
		for (key, item) in frame_refs {
			self.wanted
				.entry(key)
				.and_modify(|existing| {
					existing.references = existing.references.max(item.references);
					existing.is_normal |= item.is_normal;
					existing.uncompressed |= item.uncompressed;
				})
				.or_insert(item);
		}
	}

	/// Inspects collected textures once and produces the honest upper-bound [`MemoryReport`].
	pub fn finish(self, mesh_stats: &HashMap<String, Arc<MeshStats>>, assets: &Assets) -> MemoryReport {
		let Self { mesh_instances, wanted, .. } = self;
		let offline_assets = assets.with_offline(true);

		let mut mesh_mem = MeshMemory { unique: mesh_instances.len() as u64, ..Default::default() };
		let mut mesh_entries = Vec::with_capacity(mesh_instances.len());
		let mut missing_mesh_ids = Vec::new();
		for (id, instances) in mesh_instances {
			mesh_mem.instances += instances;
			if let Some(stats) = mesh_stats.get(&id) {
				mesh_mem.loaded += 1;
				mesh_mem.file_bytes += stats.file_bytes;
				mesh_mem.vertex_bytes += stats.vertex_bytes;
				mesh_mem.index_bytes += stats.index_bytes;
				mesh_mem.skinning_bytes += stats.skinning_bytes;
				mesh_mem.gpu_bytes += stats.gpu_bytes;
				mesh_entries.push(MeshEntry {
					id,
					instances,
					vertices: stats.vertices,
					indices: stats.indices,
					lods: stats.lods.len(),
					skinned: stats.skinned,
					file_bytes: stats.file_bytes,
					vertex_bytes: stats.vertex_bytes,
					index_bytes: stats.index_bytes,
					skinning_bytes: stats.skinning_bytes,
					gpu_bytes: stats.gpu_bytes,
				});
			} else {
				mesh_mem.missing += 1;
				mesh_mem.missing_instances += instances;
				if missing_mesh_ids.len() < TOP_LIST {
					missing_mesh_ids.push(id);
				}
			}
		}
		mesh_entries.sort_by(|a, b| b.gpu_bytes.cmp(&a.gpu_bytes).then_with(|| a.id.cmp(&b.id)));
		mesh_entries.truncate(TOP_LIST);
		mesh_mem.top = mesh_entries;

		// Phase 1: inspect every texture from disk/memory once, without the network.
		let mut infos: HashMap<String, Option<TextureInfo>> = HashMap::new();
		let textures: Vec<(&String, &TextureWanted)> = wanted.iter().collect();
		let probed: Vec<(&String, &TextureWanted, Option<TextureInfo>)> = textures.into_par_iter().map(|(key, item)| (key, item, inspect(&item.uri, &offline_assets))).collect();
		let mut needs_network: Vec<(&String, &TextureWanted)> = Vec::new();
		for (key, item, info) in probed {
			if info.is_some() || assets.offline() || !is_asset_id(&item.uri) {
				infos.insert(key.clone(), info);
			} else {
				needs_network.push((key, item));
			}
		}

		// Phase 2: download and inspect the ones not on disk.
		if !needs_network.is_empty() {
			assets.warm(&needs_network.iter().map(|(_, item)| Download::Asset(item.uri.clone())).collect::<Vec<_>>());
			let fetched: Vec<(String, Option<TextureInfo>)> = needs_network.into_par_iter().map(|(key, item)| (key.clone(), inspect(&item.uri, assets))).collect();
			infos.extend(fetched);
		}

		let mut tex_mem = TextureMemory { unique: wanted.len() as u64, ..Default::default() };
		let mut tex_entries = Vec::with_capacity(wanted.len());
		let mut missing_tex_ids = Vec::new();
		for (id, item) in wanted {
			tex_mem.references += item.references;
			let Some(Some(info)) = infos.get(&id) else {
				tex_mem.missing += 1;
				tex_mem.missing_references += item.references;
				if missing_tex_ids.len() < TOP_LIST {
					missing_tex_ids.push(id);
				}
				continue;
			};
			let entry = build_texture_entry(id, &item, info);
			tex_mem.loaded += 1;
			tex_mem.file_bytes += entry.file_bytes;
			tex_mem.rgba8_base_bytes += entry.rgba8_base_bytes;
			tex_mem.rgba8_mip_bytes += entry.rgba8_mip_bytes;
			tex_mem.desktop_bc_mip_bytes += entry.desktop_bc_mip_bytes;
			tex_mem.mobile_etc2_mip_bytes += entry.mobile_etc2_mip_bytes;
			let bucket = match entry.source {
				TextureSource::Upload => &mut tex_mem.sources.upload,
				TextureSource::Local => &mut tex_mem.sources.local,
				TextureSource::Studio => &mut tex_mem.sources.studio,
			};
			bucket.count += 1;
			bucket.file_bytes += entry.file_bytes;
			bucket.rgba8_mip_bytes += entry.rgba8_mip_bytes;
			bucket.desktop_bc_mip_bytes += entry.desktop_bc_mip_bytes;
			bucket.mobile_etc2_mip_bytes += entry.mobile_etc2_mip_bytes;
			tex_entries.push(entry);
		}
		tex_mem.file_bytes_partial = tex_mem.missing > 0;
		tex_entries.sort_by(|a, b| b.rgba8_mip_bytes.cmp(&a.rgba8_mip_bytes).then_with(|| a.id.cmp(&b.id)));
		tex_entries.truncate(TOP_LIST);
		tex_mem.top = tex_entries;

		let uncounted_assets = mesh_mem.missing + tex_mem.missing;
		let partial = uncounted_assets > 0;
		let uncounted_bytes = partial.then(|| {
			let mut parts = Vec::new();
			if mesh_mem.missing > 0 {
				parts.push(format!("{} missing meshes ({} instances)", mesh_mem.missing, mesh_mem.missing_instances));
			}
			if tex_mem.missing > 0 {
				parts.push(format!("{} missing textures ({} references)", tex_mem.missing, tex_mem.missing_references));
			}
			format!("unknown: bytes of {} could not be read; reported totals exclude them and are partial", parts.join(", "))
		});
		let missing = MissingMemory {
			meshes: mesh_mem.missing,
			mesh_instances: mesh_mem.missing_instances,
			textures: tex_mem.missing,
			texture_references: tex_mem.missing_references,
			assets: uncounted_assets,
			uncounted_bytes,
			mesh_ids: missing_mesh_ids,
			texture_ids: missing_tex_ids,
		};
		let total_gpu_bytes = TotalGpuBytes {
			partial,
			uncounted_assets,
			rgba8: mesh_mem.gpu_bytes + tex_mem.rgba8_mip_bytes,
			desktop_bc: mesh_mem.gpu_bytes + tex_mem.desktop_bc_mip_bytes,
			mobile_etc2: mesh_mem.gpu_bytes + tex_mem.mobile_etc2_mip_bytes,
		};
		MemoryReport {
			partial,
			missing,
			meshes: mesh_mem,
			textures: tex_mem,
			total_gpu_bytes,
			..MemoryReport::default()
		}
	}
}

/// Concise single-line memory summary for `analysis.txt` and `cost` reports.
pub fn summary_line(memory: &MemoryReport, phone: bool) -> String {
	let mb = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
	let m = &memory.meshes;
	let t = &memory.textures;
	let tot = &memory.total_gpu_bytes;
	let kind_label = if memory.partial { "PARTIAL upper-bound estimate" } else { "upper-bound estimate" };
	let mesh_part = if m.missing > 0 {
		format!("{} unique meshes ({} loaded, {} missing — bytes uncounted; {:.2} MB est GPU, {:.2} MB files)", m.unique, m.loaded, m.missing, mb(m.gpu_bytes), mb(m.file_bytes))
	} else {
		format!("{} unique meshes ({:.2} MB est GPU, {:.2} MB files)", m.unique, mb(m.gpu_bytes), mb(m.file_bytes))
	};
	let (format_tag, tex_compressed, tot_compressed) = if phone {
		("ETC2", t.mobile_etc2_mip_bytes, tot.mobile_etc2)
	} else {
		("BCn", t.desktop_bc_mip_bytes, tot.desktop_bc)
	};
	let source_bytes = |s: &TextureSourceTotals| if phone { s.mobile_etc2_mip_bytes } else { s.desktop_bc_mip_bytes };
	let mut prov = Vec::new();
	if t.sources.upload.count > 0 {
		prov.push(format!("{} uploads ({:.2} MB {format_tag})", t.sources.upload.count, mb(source_bytes(&t.sources.upload))));
	}
	if t.sources.local.count > 0 {
		prov.push(format!("{} local", t.sources.local.count));
	}
	if t.sources.studio.count > 0 {
		prov.push(format!("{} studio", t.sources.studio.count));
	}
	if t.missing > 0 {
		prov.push(format!("{} missing — bytes uncounted", t.missing));
	} else {
		prov.push("0 missing".into());
	}
	let total_prefix = if memory.partial { "PARTIAL total est GPU upper bound" } else { "total est GPU upper bound" };
	let tail = if memory.partial {
		format!("uncounted: {} meshes, {} textures; excludes built-in materials, primitives, terrain, UI", m.missing, t.missing)
	} else {
		"excludes built-in materials, primitives, terrain, UI".into()
	};
	let basis_desc = if phone {
		"measured files, assumed mesh layout, derived full-chain ETC2 & RGBA8, no ASTC"
	} else {
		"measured files, assumed mesh layout, derived full-chain BC1/BC3 & RGBA8"
	};
	format!(
		"memory ({kind_label}; {basis_desc}): {mesh_part}, {} unique textures ({}; {:.2} MB {format_tag}, {:.2} MB RGBA8, {:.2} MB files); {total_prefix} {:.2} MB {format_tag} / {:.2} MB RGBA8 ({tail})",
		t.unique,
		prov.join(", "),
		mb(tex_compressed),
		mb(t.rgba8_mip_bytes),
		mb(t.file_bytes),
		mb(tot_compressed),
		mb(tot.rgba8)
	)
}

/// Warning lines naming each missing texture id when `--memory` is active (mirroring missing-mesh
/// warnings so callers see which texture ids were uncounted on stdout and in `analysis.txt`).
pub fn missing_texture_warnings(memory: &MemoryReport) -> Vec<String> {
	let mut out: Vec<String> = memory
		.missing
		.texture_ids
		.iter()
		.map(|id| format!("texture not loaded (bytes uncounted): {id}"))
		.collect();
	let omitted = memory.missing.textures.saturating_sub(memory.missing.texture_ids.len() as u64);
	if omitted > 0 {
		out.push(format!("texture not loaded (bytes uncounted): +{omitted} more missing textures (see memory.missing.textureIds)"));
	}
	out
}

struct PackMaps {
	color: Option<String>,
	normal: Option<String>,
	metalness: Option<String>,
	roughness: Option<String>,
	emissive: Option<String>,
}

fn parse_pack_xml(bytes: &[u8]) -> Option<PackMaps> {
	let text = std::str::from_utf8(bytes).ok()?;
	if !text.contains("<texturepack_version>") {
		return None;
	}
	let tag = |name: &str| -> Option<String> {
		let open = format!("<{name}");
		let mut from = 0;
		let start = loop {
			let at = text[from..].find(&open)? + from + open.len();
			match text[at..].chars().next() {
				Some('>') => break at + 1,
				Some(' ') => break text[at..].find('>')? + at + 1,
				_ => from = at,
			}
		};
		let end = text[start..].find('<')? + start;
		let value = text[start..end].trim();
		(!value.is_empty()).then(|| value.to_string())
	};
	let map = |name: &str| -> Option<String> {
		let value = tag(name)?;
		Some(if value.bytes().all(|byte| byte.is_ascii_digit()) { format!("rbxassetid://{value}") } else { value })
	};
	Some(PackMaps {
		color: map("color"),
		normal: map("normal"),
		metalness: map("metalness"),
		roughness: map("roughness"),
		emissive: map("emissive"),
	})
}

fn add_uri(out: &mut BTreeMap<String, TextureWanted>, uri: &str, is_normal: bool) {
	add_map(out, uri, is_normal, false);
}

/// [`add_uri`] for a map that may be read uncompressed (a Pixelated Decal, Texture or SurfaceAppearance).
fn add_map(out: &mut BTreeMap<String, TextureWanted>, uri: &str, is_normal: bool, uncompressed: bool) {
	let trimmed = uri.trim();
	if trimmed.is_empty() {
		return;
	}
	let key = meshes::canonical(trimmed);
	out.entry(key)
		.and_modify(|item| {
			item.references += 1;
			item.is_normal |= is_normal;
			item.uncompressed |= uncompressed;
		})
		.or_insert_with(|| TextureWanted {
			uri: trimmed.to_string(),
			is_normal,
			uncompressed,
			gui: false,
			references: 1,
		});
}

/// The images the shown objects of a GUI draw, from `referent` down.
fn add_gui_images(out: &mut BTreeMap<String, TextureWanted>, dom: &rbx_dom_weak::WeakDom, referent: rbx_dom_weak::types::Ref) {
	let Some(object) = dom.get_by_ref(referent) else { return };
	if !props::bool(object, "Visible", true) {
		return;
	}
	if matches!(object.class.as_str(), "ImageLabel" | "ImageButton")
		&& props::f32(object, "ImageTransparency", 0.0) < 1.0
		&& let Some(image) = props::content(object, &["ImageContent", "Image"])
	{
		let wanted = out.entry(format!("{} (GUI)", meshes::canonical(image.trim()))).or_insert_with(|| TextureWanted {
			uri: image.trim().to_string(),
			is_normal: false,
			uncompressed: true,
			gui: true,
			references: 0,
		});
		wanted.references += 1;
	}
	for &child in object.children() {
		add_gui_images(out, dom, child);
	}
}

fn collect_scene_textures(
	scene: &Scene,
	assets: &Assets,
	pack_cache: &mut HashMap<String, Option<PackMaps>>,
	out: &mut BTreeMap<String, TextureWanted>,
) {
	for gui in scene.guis.iter().filter_map(|gui| gui.dom.as_ref()) {
		add_gui_images(out, &gui.dom, gui.root);
	}
	for part in &scene.parts {
		if let Some(texture) = &part.texture {
			add_uri(out, texture, false);
		}
		for decal in &part.decals {
			if !decal.texture.is_empty() {
				add_map(out, &decal.texture, false, decal.surface.pixelated);
			}
			for (map, is_normal) in [(&decal.surface.normal_map, true), (&decal.surface.metalness_map, false), (&decal.surface.roughness_map, false), (&decal.surface.emissive_mask, false)] {
				if let Some(uri) = map {
					add_map(out, uri, is_normal, decal.surface.pixelated);
				}
			}
		}
		if let Some(appearance) = &part.surface_appearance {
			let explicit = [
				(&appearance.color_map, false),
				(&appearance.normal_map, true),
				(&appearance.metalness_map, false),
				(&appearance.roughness_map, false),
				(&appearance.emissive_mask, false),
			];
			{
				let mut any = false;
				for (map, is_normal) in explicit {
					if let Some(uri) = map {
						any = true;
						add_map(out, uri, is_normal, appearance.pixelated);
					}
				}
				if !any && let Some(pack) = appearance.texture_pack.as_deref() {
					if let Some(xml) = pack_cache.entry(meshes::canonical(pack)).or_insert_with(|| assets.fetch(pack).ok().and_then(|f| parse_pack_xml(&f.bytes))) {
						for (map, is_normal) in [(&xml.color, false), (&xml.normal, true), (&xml.metalness, false), (&xml.roughness, false), (&xml.emissive, false)] {
							if let Some(uri) = map {
								add_uri(out, uri, is_normal);
							}
						}
					} else {
						// Pack XML could not be read; record the pack itself so it surfaces under `missing`.
						add_uri(out, pack, false);
					}
				}
			}
		}
		if let Some(composite) = &part.composite {
			for layer in composite.layers() {
				add_uri(out, &layer.image, false);
			}
		}
		if let Some(variant) = scene.materials.variant(part.material, &part.material_variant) {
			let mut any = false;
			for (map, is_normal) in [
				(&variant.color_map, false),
				(&variant.normal_map, true),
				(&variant.metalness_map, false),
				(&variant.roughness_map, false),
				(&variant.emissive_mask, false),
			] {
				if let Some(uri) = map {
					any = true;
					add_uri(out, uri, is_normal);
				}
			}
			if !any && let Some(pack) = variant.texture_pack.as_deref() {
				if let Some(xml) = pack_cache.entry(meshes::canonical(pack)).or_insert_with(|| assets.fetch(pack).ok().and_then(|f| parse_pack_xml(&f.bytes))) {
					for (map, is_normal) in [(&xml.color, false), (&xml.normal, true), (&xml.metalness, false), (&xml.roughness, false), (&xml.emissive, false)] {
						if let Some(uri) = map {
							add_uri(out, uri, is_normal);
						}
					}
				} else {
					add_uri(out, pack, false);
				}
			}
		}
	}
	for emitter in &scene.particles {
		if let Some(texture) = &emitter.texture {
			add_uri(out, texture, false);
		}
		let (detail, warp) = emitter.layer_textures();
		for texture in detail.into_iter().chain(warp) {
			add_uri(out, texture, false);
		}
	}
	for beam in &scene.beams {
		if let Some(texture) = &beam.texture {
			add_uri(out, texture, false);
		}
	}
	for trail in &scene.trails {
		if let Some(texture) = &trail.texture {
			add_uri(out, texture, false);
		}
	}
	if let Some(sky) = &scene.environment.sky {
		for face in &sky.skybox {
			if !is_default_sky_texture(face) {
				add_uri(out, face, false);
			}
		}
		if !is_default_sky_texture(&sky.sun_texture) {
			add_uri(out, &sky.sun_texture, false);
		}
		if !is_default_sky_texture(&sky.moon_texture) {
			add_uri(out, &sky.moon_texture, false);
		}
	}
}

/// Fast header-only reader for opaque RGB/grayscale PNGs (no alpha channel and no `tRNS` chunk),
/// avoiding full zlib pixel decompression when dimensions and opacity are known from headers alone.
fn parse_png_opaque_header(bytes: &[u8]) -> Option<(u32, u32, u32, u32, PixelFormat, bool)> {
	if bytes.len() < 33 || !bytes.starts_with(b"\x89PNG\r\n\x1a\n") || &bytes[12..16] != b"IHDR" {
		return None;
	}
	let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
	let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
	let color_type = bytes[25];
	if width == 0 || height == 0 || !matches!(color_type, 0 | 2) {
		return None;
	}
	let mut offset = 33usize;
	while offset + 12 <= bytes.len() {
		let len = u32::from_be_bytes([bytes[offset], bytes[offset + 1], bytes[offset + 2], bytes[offset + 3]]) as usize;
		let kind = &bytes[offset + 4..offset + 8];
		if kind == b"tRNS" {
			return None;
		}
		if kind == b"IDAT" {
			return Some((width, height, 1, 1, PixelFormat::Rgba8, false));
		}
		offset = offset.checked_add(12)?.checked_add(len)?;
	}
	None
}

fn inspect(uri: &str, assets: &Assets) -> Option<TextureInfo> {
	let fetched = assets.fetch(uri).ok()?;
	let source = match ContentId::parse(uri) {
		Ok(ContentId::StudioAsset(_)) => TextureSource::Studio,
		Ok(ContentId::File(_)) => TextureSource::Local,
		_ => TextureSource::Upload,
	};
	if let Some((width, height, layers, depth, format, has_alpha)) = parse_png_opaque_header(&fetched.bytes) {
		return Some(TextureInfo {
			source,
			width,
			height,
			layers,
			depth,
			format,
			has_alpha,
			file_bytes: fetched.bytes.len() as u64,
		});
	}
	let ext = uri.rsplit('.').next().filter(|ext| ext.len() <= 8).unwrap_or("");
	let image = r_object_image::decode_with_extension(&fetched.bytes, ext).ok()?;
	Some(TextureInfo {
		source,
		width: image.width,
		height: image.height,
		layers: image.layers.max(1),
		depth: image.depth.max(1),
		format: image.format,
		has_alpha: image.has_alpha,
		file_bytes: fetched.bytes.len() as u64,
	})
}

fn format_name(format: PixelFormat) -> &'static str {
	match format {
		PixelFormat::Rgba8 => "rgba8",
		PixelFormat::Bc1 => "bc1",
		PixelFormat::Bc2 => "bc2",
		PixelFormat::Bc3 => "bc3",
		PixelFormat::Bc4 => "bc4",
		PixelFormat::Bc5 => "bc5",
		PixelFormat::Bc7 => "bc7",
	}
}

fn mip_chain_bytes(width: u32, height: u32, depth: u32, layers: u32, per_slice: impl Fn(u32, u32) -> u64) -> u64 {
	let mut w = width.max(1);
	let mut h = height.max(1);
	let mut d = depth.max(1);
	let layers = layers.max(1) as u64;
	let mut total = 0u64;
	loop {
		total += per_slice(w, h) * d as u64 * layers;
		if w == 1 && h == 1 && d == 1 {
			break;
		}
		w = (w >> 1).max(1);
		h = (h >> 1).max(1);
		d = (d >> 1).max(1);
	}
	total
}

fn block_bytes_for(w: u32, h: u32, bw: u32, bh: u32, bytes_per_block: u64) -> u64 {
	u64::from(w.div_ceil(bw)) * u64::from(h.div_ceil(bh)) * bytes_per_block
}

fn build_texture_entry(id: String, wanted: &TextureWanted, info: &TextureInfo) -> TextureEntry {
	let TextureWanted { is_normal, uncompressed, gui, references, .. } = *wanted;
	let rgba8_base_bytes = u64::from(info.width.max(1)) * u64::from(info.height.max(1)) * 4 * u64::from(info.depth.max(1)) * u64::from(info.layers.max(1));
	let rgba8_mip_bytes = mip_chain_bytes(info.width, info.height, info.depth, info.layers, |w, h| u64::from(w) * u64::from(h) * 4);
	let (bc_block_bytes, desktop_bc_format) = match info.format.block_bytes() {
		Some(bytes) => (bytes as u64, format_name(info.format)),
		None if !info.has_alpha && !is_normal => (8, "bc1"),
		None => (16, "bc3"),
	};
	let desktop_bc_mip_bytes = mip_chain_bytes(info.width, info.height, info.depth, info.layers, |w, h| block_bytes_for(w, h, 4, 4, bc_block_bytes));
	let (etc2_block_bytes, mobile_etc2_format) = if info.has_alpha { (16u64, "etc2_rgba8") } else { (8u64, "etc2_rgb8") };
	let mobile_etc2_mip_bytes = mip_chain_bytes(info.width, info.height, info.depth, info.layers, |w, h| block_bytes_for(w, h, 4, 4, etc2_block_bytes));
	let (desktop_bc_format, desktop_bc_mip_bytes, mobile_etc2_format, mobile_etc2_mip_bytes) =
		if uncompressed && info.format.block_bytes().is_none() { ("rgba8", rgba8_mip_bytes, "rgba8", rgba8_mip_bytes) } else { (desktop_bc_format, desktop_bc_mip_bytes, mobile_etc2_format, mobile_etc2_mip_bytes) };
	// (client 0.751, the GraphicsTexture memory before and after one ImageLabel showed an image nothing had loaded: 2.00 times
	// its RGBA8 mip chain for 17 of 25 images, 128 x 128 to 1024 x 1024 and 512 x 256 among them, on the screen and on a
	// BillboardGui, with alpha and without. A phone's was not measured.)
	let (desktop_bc_format, desktop_bc_mip_bytes, mobile_etc2_format, mobile_etc2_mip_bytes) =
		if gui { ("rgba8 twice", 2 * rgba8_mip_bytes, "rgba8 twice", 2 * rgba8_mip_bytes) } else { (desktop_bc_format, desktop_bc_mip_bytes, mobile_etc2_format, mobile_etc2_mip_bytes) };
	TextureEntry {
		id,
		references,
		source: info.source,
		width: info.width,
		height: info.height,
		layers: info.layers,
		depth: info.depth,
		format: format_name(info.format),
		desktop_bc_format,
		mobile_etc2_format,
		has_alpha: info.has_alpha,
		file_bytes: info.file_bytes,
		rgba8_base_bytes,
		rgba8_mip_bytes,
		desktop_bc_mip_bytes,
		mobile_etc2_mip_bytes,
	}
}

