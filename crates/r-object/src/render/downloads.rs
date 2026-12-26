//! What drawing a scene downloads ([`downloads`]), to fetch ahead of a render.


use crate::scene::{Geometry, Scene};

/// `R_OBJECT_PRUNE_DOWNLOADS=0` disables static pruning of shadowed/invisible material textures in
/// [`downloads`] (restoring the prior behavior of warming ForceField materials, `part.texture`
/// overridden by `SurfaceAppearance`/`composite`, and fully transparent decals).
fn prune_downloads_enabled() -> bool {
	std::env::var("R_OBJECT_PRUNE_DOWNLOADS").as_deref() != Ok("0")
}

/// The asset a texture key draws: an EmissiveMask's ([`mask_key`]), a material's colour map's ([`material_key`]) or a Pixelated map's
/// ([`raw_key`]), else the key itself.
#[doc(hidden)]
pub fn key_source(key: &str) -> &str {
	let key = key.strip_prefix(super::texels::RAW_PREFIX).unwrap_or(key);
	key.strip_prefix(super::texels::MASK_PREFIX).or_else(|| key.strip_prefix(super::texels::MATERIAL_PREFIX)).unwrap_or(key)
}

/// Everything drawing `scene` downloads: meshes and unions, SurfaceAppearances' TexturePacks and maps, textures, decals,
/// clothing templates, the built-in materials' maps, particle, beam and trail textures, as
/// [`r_object_assets::Assets::warm`] takes them, to fetch ahead of a render. Studio's own content and local files are
/// left out.
pub fn downloads(scene: &Scene) -> Vec<r_object_assets::Download> {
	use r_object_assets::Download;
	let prune = prune_downloads_enabled();
	let mut out: Vec<Download> = Vec::new();
	let image = |uri: &str, out: &mut Vec<Download>| {
		if matches!(r_object_assets::ContentId::parse(uri), Ok(r_object_assets::ContentId::Asset { .. } | r_object_assets::ContentId::Thumbnail(_))) {
			out.push(Download::Asset(uri.to_string()));
		}
	};
	for part in &scene.parts {
		match &part.geometry {
			Geometry::MeshPart { mesh, .. } | Geometry::Special { mesh: Some(mesh), .. } => out.push(Download::Asset(mesh.clone())),
			Geometry::Union { asset: Some(asset), .. } => out.push(Download::Asset(asset.clone())),
			_ => {}
		}
		let forcefield = prune && super::materials::params(part.material).shading == super::materials::SHADING_FORCEFIELD;
		if forcefield {
			if let Some(texture) = part.forcefield_texture() {
				image(texture, &mut out);
			}
		} else {
			if let Some(appearance) = &part.surface_appearance {
				let maps = [&appearance.color_map, &appearance.normal_map, &appearance.metalness_map, &appearance.roughness_map];
				// (a published pack's maps stand in where the appearance names none of its own)
				if let Some(pack) = appearance.texture_pack.as_ref().filter(|_| maps.iter().all(|map| map.is_none())) {
					out.push(Download::Asset(pack.clone()));
				}
				for map in maps.into_iter().chain([&appearance.emissive_mask]).flatten() {
					image(map, &mut out);
				}
			}
			// `part_material` ignores `part.texture` whenever `surface_appearance` or `composite` wins
			let texture_used = !prune || (part.surface_appearance.is_none() && part.composite.is_none());
			if texture_used && let Some(texture) = &part.texture {
				image(texture, &mut out);
			}
			if let Some(composite) = &part.composite {
				for layer in composite.layers() {
					out.push(Download::Asset(layer.image.clone()));
				}
			}
			// a plain part's built-in material: its maps
			let plain = part.surface_appearance.is_none() && part.texture.is_none() && part.composite.is_none() && !matches!(part.geometry, Geometry::Special { .. });
			if let Some(textures) = super::materials::built_in_textures(part.material, super::materials::shows_2022(&part.class, scene.materials.use_2022)).filter(|_| plain) {
				for map in textures.maps.into_iter().flatten() {
					out.push(Download::Asset(format!("rbxassetid://{map}")));
				}
			}
		}
		for decal in &part.decals {
			if prune && (part.shadow_only || decal.transparency >= 1.0) {
				continue;
			}
			image(&decal.texture, &mut out);
			let surface = &decal.surface;
			for map in [&surface.normal_map, &surface.metalness_map, &surface.roughness_map, &surface.emissive_mask].into_iter().flatten() {
				image(map, &mut out);
			}
		}
	}
	for emitter in &scene.particles {
		let (detail, warp) = emitter.layer_textures();
		for texture in emitter.texture.as_deref().into_iter().chain(detail).chain(warp) {
			image(texture, &mut out);
		}
	}
	let effects = scene.beams.iter().map(|beam| &beam.texture).chain(scene.trails.iter().map(|trail| &trail.texture));
	for texture in effects.flatten() {
		image(texture, &mut out);
	}
	let mut seen = std::collections::HashSet::new();
	out.retain(|download| seen.insert(download.clone()));
	out
}
