//! How r-object itself keeps and draws a Terrain, where the docs state nothing: these are not cases of the parity page.

use super::*;
use crate::studio::mcp::base64_encode as base64;

/// Triangles are counter-clockwise seen from outside, the renderer's front (r-object-mesh), and their normals point out: a
/// block's faces away from its middle, a pool's water up into the air.
#[test]
fn surfaces_face_out() {
	let mut voxels = Voxels::default();
	fill(&mut voxels, IVec3::ZERO, IVec3::splat(2), full(ROCK));
	let block = triangles(terrain_parts(&drawn(&voxels, vec![]), "Terrain"));
	assert!(!block.is_empty());
	for ([a, b, c], normal) in &block {
		let facing = (*b - *a).cross(*c - *a);
		let out = (*a + *b + *c) / 3.0 - Vec3::splat(6.0);
		assert!(facing.dot(out) > 0.0 && normal.dot(out) > 0.0, "{a} {b} {c}: winding {facing}, normal {normal}");
	}
	let still = drawn(&pool(), vec![("WaterWaveSize", 0.0f32.into())]);
	let water = triangles(terrain_parts(&still, WATER_SUFFIX));
	let tops: Vec<_> = water.iter().filter(|([a, b, c], _)| [a, b, c].iter().all(|p| (p.y - 8.0).abs() < 1e-3)).collect();
	assert!(!tops.is_empty(), "no flat water top");
	for ([a, b, c], normal) in tops {
		assert!((*b - *a).cross(*c - *a).y > 0.0 && normal.y > 0.0, "{a} {b} {c}: normal {normal}");
	}
}

/// The voxel format round-trips: cells, liquid occupancy and slot entries.
#[test]
fn voxels_round_trip() {
	let mut voxels = Voxels::default();
	fill(&mut voxels, IVec3::new(-20, -1, 3), IVec3::new(5, 2, 40), Cell { slot: 7, solid: 200, liquid: 30 });
	voxels.slots.push(SlotEntry { slot: 30, base: 896, color: [1, 2, 3], cleared: false, variant: "Mossy".into() });
	voxels.slots.push(SlotEntry { slot: 31, base: 1280, color: [0, 0, 0], cleared: true, variant: String::new() });
	assert_eq!(Voxels::decode(&voxels.encode()).unwrap(), voxels);
	assert!(Voxels::decode(b"RTV1").is_err());
}

/// Solid terrain under water is drawn (seen through it), and water is not drawn against solid terrain.
#[test]
fn water_shows_the_floor() {
	let scene = drawn(&pool(), vec![]);
	let floor = solid(&scene);
	assert!(floor.iter().any(|(p, _)| p.x.abs() < 4.0 && p.z.abs() < 4.0 && (p.y - 0.0).abs() < 1e-3), "the pool's floor at y 0");
	let water = vertices(terrain_parts(&scene, WATER_SUFFIX));
	// the pool's water cells span x and z -24 to 28: inside its walls, water is drawn only at its top
	let inside = |stud: f32| (-20.0..24.0).contains(&stud);
	assert!(water.iter().all(|(p, _)| p.y > 4.0 - 1e-3 || !inside(p.x) || !inside(p.z)), "water drawn on the floor");
}

/// A place file's terrain keeps its voxels in SmoothGrid, which is not read: the scene says so instead of drawing nothing quietly.
#[test]
fn smooth_grid_terrain_is_named_as_not_drawn() {
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	let workspace = dom.insert(root, InstanceBuilder::new("Workspace"));
	dom.insert(workspace, InstanceBuilder::new("Terrain").with_name("Terrain").with_property(SMOOTH_GRID, Variant::BinaryString(vec![1, 5, 0, 9].into())));
	let scene = extract(&Document::new(dom));
	assert!(scene.warnings.iter().any(|warning| warning.contains("SmoothGrid")), "{:?}", scene.warnings);
	assert!(scene.parts.is_empty());
}

/// A recording has no Workspace: its Terrain sits at the top of the scene, the wind on it.
#[test]
fn a_recordings_terrain_is_drawn() {
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	dom.insert(
		root,
		InstanceBuilder::new("Terrain")
			.with_name("Terrain")
			.with_property(VOXELS, Variant::BinaryString(meadow(GRASS).encode().into()))
			.with_property("Decoration", true)
			.with_property("GlobalWind", Vector3::new(30.0, 0.0, 0.0)),
	);
	let scene = extract(&Document::new(dom));
	assert!(!solid(&scene).is_empty() && !blades(&scene).is_empty());
	assert_eq!(scene.terrain.as_ref().unwrap().look.wind, Vec3::new(30.0, 0.0, 0.0));
}

#[test]
fn base64_reads_back() {
	for bytes in [&b""[..], b"R", b"RT", b"RTV", b"RTV1\x00\xff\x10"] {
		assert_eq!(unbase64(base64(bytes).as_bytes()).as_deref(), Some(bytes), "{bytes:?}");
	}
}

/// A recording's later changes to its Terrain (r-engine writes them as playback actions on the root Terrain, the voxels as base64)
/// are drawn from the moment they happen.
#[test]
fn a_playback_action_changes_the_terrain() {
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	dom.insert(root, InstanceBuilder::new("Terrain").with_name("Terrain").with_property(VOXELS, Variant::BinaryString(meadow(ROCK).encode().into())));
	let mut document = Document::new(dom);
	let wider = pool();
	let json = serde_json::json!({"time": 1.0, "actions": [{"at": 0.5, "target": "Terrain", "set": {"RVoxels": base64(&wider.encode()), "WaterTransparency": 0.9}}]});
	let playback: crate::scene::playback::Playback = serde_json::from_value(json).expect("a playback");
	let resolved = playback.resolve(&document).expect("resolved");
	let undo = resolved.apply_state(&mut document).expect("its state");
	let mut scene = extract(&document);
	resolved.apply_history(&document, &mut scene);
	undo.restore(&mut document);
	let water: Vec<&Part> = terrain_parts(&scene, WATER_SUFFIX).collect();
	assert!(!water.is_empty() && water.iter().all(|part| part.transparency == 0.9), "{:?}", scene.warnings);
}

/// A material's colour a script sets while a recording runs (r-engine writes the Terrain's MaterialColors as base64) tints the
/// material from then on; text that holds no colours is refused, and the message says what is taken.
#[test]
fn a_playback_action_changes_a_material_color() {
	let mut voxels = Voxels::default();
	fill(&mut voxels, IVec3::ZERO, IVec3::splat(1), full(ROCK));
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	dom.insert(
		root,
		InstanceBuilder::new("Terrain")
			.with_name("Terrain")
			.with_property(VOXELS, Variant::BinaryString(voxels.encode().into()))
			.with_property("MaterialColors", Variant::MaterialColors(MaterialColors::new())),
	);
	let mut document = Document::new(dom);
	let playback = |colors: &str| -> crate::scene::playback::Playback {
		serde_json::from_value(serde_json::json!({"time": 1.0, "actions": [{"at": 0.5, "target": "Terrain", "set": {"MaterialColors": colors}}]})).expect("a playback")
	};
	let mut colors = MaterialColors::new();
	colors.set_color(TerrainMaterials::Rock, Color3uint8::new(200, 20, 20));
	let tinted = playback(&base64(&colors.encode()));
	let resolved = tinted.resolve(&document).expect("resolved");
	let undo = resolved.apply_state(&mut document).expect("its state");
	let points = solid(&extract(&document));
	undo.restore(&mut document);
	assert!(!points.is_empty() && points.iter().all(|(_, color)| color[..3] == [200, 20, 20]), "{:?}", &points[..points.len().min(3)]);
	let refused = playback("AAAA").resolve(&document).and_then(|resolved| resolved.apply_state(&mut document).map(|_| ())).expect_err("no colours");
	assert!(format!("{refused:#}").contains("\"AAAA\" is not a MaterialColors (its bytes as base64)"), "{refused:#}");
}

/// A default slot shows its own material (the renderer's built-in maps, those the Materials guide lists) in its MaterialColors
/// tint, each chunk's centre a whole number of tiles from the world's so the tiles meet. A configured slot takes the same
/// mapping with its own base and tint.
#[test]
fn default_slots_show_their_materials() {
	let mut voxels = Voxels::default();
	fill(&mut voxels, IVec3::ZERO, IVec3::splat(1), full(ROCK));
	fill(&mut voxels, IVec3::new(10, 0, 0), IVec3::new(11, 1, 1), full(40));
	voxels.slots.push(SlotEntry { slot: 40, base: 1280, color: [190, 90, 60], cleared: false, variant: String::new() });
	let scene = drawn(&voxels, vec![]);
	let parts: Vec<&Part> = terrain_parts(&scene, "Terrain").collect();
	let rock: Vec<&&Part> = parts.iter().filter(|part| part.material == 896).collect();
	assert!(!rock.is_empty() && rock.iter().all(|part| part.material_variant.is_empty()), "the rock is drawn as Rock");
	let custom: Vec<&&Part> = parts.iter().filter(|part| part.material == 1280).collect();
	assert!(!custom.is_empty() && custom.iter().all(|part| part.material_variant.is_empty()), "the custom slot is drawn as Grass");
	assert_eq!(rock.len() + custom.len(), parts.len());
	for part in &parts {
		let tiles = Vec3::from(part.cframe.translation) / BUILT_IN_TILE;
		assert!(tiles.round().abs_diff_eq(tiles, 1e-4), "a chunk off the tiles: {tiles} tiles");
	}
	assert!(solid(&scene).iter().all(|(p, color)| color[..3] == if p.x < 20.0 { [102, 108, 111] } else { [190, 90, 60] }));
}

/// Each variant brings its own face details. An earlier variant cannot supply a missing face,
/// even if both have the same name and base material.
#[test]
fn replacing_a_variant_replaces_its_terrain_details() {
	use rbx_dom_weak::types::Enum;

	let variant = |base| InstanceBuilder::new("MaterialVariant").with_name("Stone").with_property("BaseMaterial", Enum::from_u32(base));
	let detail = |face, tile: f32| InstanceBuilder::new("TerrainDetail").with_property("Face", Enum::from_u32(face)).with_property("StudsPerTile", tile);
	let mut voxels = Voxels::default();
	fill(&mut voxels, IVec3::splat(2), IVec3::splat(5), full(40));
	voxels.slots.push(SlotEntry { slot: 40, base: 896, color: [90, 110, 150], cleared: false, variant: "Stone".into() });
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	dom.insert(root, InstanceBuilder::new("Terrain").with_name("Terrain").with_property(VOXELS, Variant::BinaryString(voxels.encode().into())));
	let service = dom.insert(root, InstanceBuilder::new("MaterialService"));
	dom.insert(service, variant(896).with_child(detail(0, 2.0)).with_child(detail(1, 3.0)));
	dom.insert(service, variant(1296).with_child(detail(1, 7.0)));
	dom.insert(service, variant(896).with_child(detail(0, 5.0)).with_child(detail(0, 6.0)));
	let document = Document::new(dom);
	let scene = extract(&document);
	let top = detail_name("Stone", 0);
	let side = detail_name("Stone", 1);
	for materials in [&scene.materials, &crate::scene::extract::materials(&document)] {
		assert_eq!(materials.variant(896, &top).unwrap().studs_per_tile, 5.0);
		assert!(materials.variant(896, &side).is_none());
		assert_eq!(materials.variant(1296, &side).unwrap().studs_per_tile, 7.0);
	}
	let parts: Vec<_> = terrain_parts(&scene, "Terrain").map(|part| part.material_variant.as_str()).collect();
	assert_eq!(parts, [top.as_str(), "Stone"]);
}

/// Two adjacent slots with the same base retain separate tints, even after one loses its variant or is cleared.
#[test]
fn adjacent_slots_keep_their_own_tints() {
	let mut voxels = Voxels::default();
	voxels.set(IVec3::splat(1), full(40));
	voxels.set(IVec3::splat(1) + IVec3::X, full(41));
	voxels.slots.push(SlotEntry { slot: 40, base: 896, color: [255, 0, 0], cleared: false, variant: String::new() });
	voxels.slots.push(SlotEntry { slot: 41, base: 896, color: [0, 0, 255], cleared: false, variant: "Removed".into() });
	for cleared in [false, true] {
		voxels.slots[1].cleared = cleared;
		let scene = drawn(&voxels, vec![]);
		let parts: Vec<_> = terrain_parts(&scene, "Terrain").collect();
		assert_eq!(parts.len(), 2);
		let right = if cleared { (SMOOTH_PLASTIC, INVALID) } else { (896, [0, 0, 255]) };
		for (material, [r, g, b]) in [(896, [255, 0, 0]), right] {
			assert!(parts.iter().any(|part| {
				let Geometry::Collision { mesh, .. } = &part.geometry else { return false };
				part.material == material && part.material_variant.is_empty() && !mesh.indices.is_empty() && mesh.indices.iter().all(|&i| mesh.colors[i as usize] == [r, g, b, 255])
			}), "material {material}, tint {r} {g} {b}, cleared {cleared}");
		}
	}
}

/// A single grass cell at a chunk corner, surrounded by equally full rock cells. Its four vertices are shared with rock.
#[test]
fn grass_grows_on_its_own_face_at_a_material_boundary() {
	let mut voxels = Voxels::default();
	fill(&mut voxels, IVec3::new(15, 0, 15), IVec3::new(17, 0, 17), full(ROCK));
	voxels.set(IVec3::new(16, 0, 16), full(40));
	voxels.slots.push(SlotEntry { slot: 40, base: 1280, color: [0, 255, 0], cleared: false, variant: String::new() });
	let grass = blades(&drawn(&voxels, vec![("Decoration", Variant::Bool(true))]));
	// Two flat triangles, each eight square studs. Dropping either one loses half the blades.
	assert_eq!(grass.len(), 3 * (16.0 * GRASS_PER_STUD2) as usize);
	for blade in grass.chunks_exact(3) {
		let foot = (blade[0].0 + blade[1].0) * 0.5;
		assert!((64.0..=68.0).contains(&foot.x) && (64.0..=68.0).contains(&foot.z), "{foot}");
		assert!(blade.iter().all(|(_, [r, g, b, _])| *r == 0 && *g > 0 && *b == 0));
	}
}

/// All four corners have a more occupied Grass neighbour. The two triangles still belong to Rock.
#[test]
fn grass_stays_off_a_rock_cell_among_full_grass_cells() {
	let mut voxels = Voxels::default();
	fill(&mut voxels, IVec3::new(-17, 0, -17), IVec3::new(-15, 0, -15), full(GRASS));
	voxels.set(IVec3::new(-16, 0, -16), Cell { solid: 192, ..full(ROCK) });
	let grass = blades(&drawn(&voxels, vec![("Decoration", Variant::Bool(true))]));
	assert!(!grass.is_empty());
	for blade in grass.chunks_exact(3) {
		let foot = (blade[0].0 + blade[1].0) * 0.5;
		assert!(foot.x <= -64.0 || foot.x >= -60.0 || foot.z <= -64.0 || foot.z >= -60.0, "{foot}");
	}
}

/// Each cell's side takes its own material, so two full cells of two default materials side by side meet where the cells do: the
/// Rock cell's top stays over x 0 to 4 and the Grass cell's over 4 to 8, a tie in occupancy giving neither a share of the other.
#[test]
fn materials_meet_where_their_cells_do() {
	let mut voxels = Voxels::default();
	fill(&mut voxels, IVec3::ZERO, IVec3::ZERO, full(ROCK));
	fill(&mut voxels, IVec3::X, IVec3::X, full(GRASS));
	let scene = drawn(&voxels, vec![]);
	let tops = |material: u32| -> Vec<f32> {
		triangles(terrain_parts(&scene, "Terrain").filter(|part| part.material == material))
			.iter()
			.filter(|(_, normal)| normal.normalize().y > 0.9)
			.map(|([a, b, c], _)| (a.x + b.x + c.x) / 3.0)
			.collect()
	};
	let (rock, grass) = (tops(896), tops(1280));
	assert!(!rock.is_empty() && rock.iter().all(|x| *x < 4.0), "Rock's top: {rock:?}");
	assert!(!grass.is_empty() && grass.iter().all(|x| *x > 4.0), "Grass's top: {grass:?}");
}

/// A recording has no Workspace: r-engine writes the run's Terrain at its root, with the wind on it. A playback gives such a
/// document an empty Workspace.Terrain to hold its Clouds (load::Document::give_lighting); the run's Terrain is still the one drawn,
/// in the wind its recorder wrote.
#[test]
fn a_recordings_terrain_is_drawn_under_a_playback() {
	let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
	let root = dom.root_ref();
	let terrain = InstanceBuilder::new("Terrain")
		.with_name("Terrain")
		.with_property(VOXELS, Variant::BinaryString(meadow(GRASS).encode().into()))
		.with_property("Decoration", true)
		.with_property("GlobalWind", Vector3::new(30.0, 0.0, 0.0));
	dom.insert(root, terrain);
	let mut document = Document::new(dom);
	document.give_lighting(None);
	let scene = extract(&document);
	assert!(!solid(&scene).is_empty(), "the run's terrain is drawn: {:?}", scene.warnings);
	assert_eq!(scene.terrain.as_ref().unwrap().look.wind, Vec3::new(30.0, 0.0, 0.0));
}

/// A colour within the procedural variation (0.94 to 1.06) of `expected`
fn near(color: [u8; 4], expected: [u8; 3]) -> bool {
	(0..3).all(|channel| {
		let (got, want) = (f32::from(color[channel]), f32::from(expected[channel]));
		got >= (want * 0.94).floor() - 1.0 && got <= (want * 1.06).ceil() + 1.0
	})
}

/// Without the 2022 materials a default slot, one a place set again and a custom slot take the tint that gives the 2022 map the
/// colour Studio shows ([`super::old_materials`]), which can be above 1; a MaterialVariant's slot keeps its own.
#[test]
fn a_place_without_the_2022_materials_shifts_its_terrain_colours() {
	use rbx_dom_weak::types::Enum;

	let mut voxels = Voxels::default();
	for (x, slot) in [(0, 2), (10, 6), (20, 40), (30, 41)] {
		fill(&mut voxels, IVec3::new(x, 0, 0), IVec3::new(x + 1, 1, 1), full(slot));
	}
	let entry = |slot, base, variant: &str| SlotEntry { slot, base, color: [255, 0, 0], cleared: false, variant: variant.into() };
	voxels.slots = vec![entry(6, 1296, ""), entry(40, 1280, ""), entry(41, 1280, "Lawn")];
	let shown = |use_2022: bool| {
		let mut document = place(&voxels, vec![], Vec3::ZERO);
		let service = document.material_service.expect("a MaterialService");
		document.dom.get_by_ref_mut(service).unwrap().properties.insert(rbx_dom_weak::ustr("Use2022Materials"), Variant::Bool(use_2022));
		document.dom.insert(service, InstanceBuilder::new("MaterialVariant").with_name("Lawn").with_property("BaseMaterial", Enum::from_u32(1280)));
		let scene = extract(&document);
		// (each fill is in parts of its own: by where it starts at)
		[0.0, 40.0, 80.0, 120.0].map(|x| {
			let part = terrain_parts(&scene, "Terrain").find(|part| (x - 4.0..x + 12.0).contains(&vertices([*part].into_iter())[0].0.x)).expect("the fill");
			(part.color.x, vertices([part].into_iter())[0].1)
		})
	};
	let modern = shown(true);
	assert_eq!(modern, [(1.0, [106, 127, 63, 255]), (1.0, [255, 0, 0, 255]), (1.0, [255, 0, 0, 255]), (1.0, [255, 0, 0, 255])]);
	let old = shown(false);
	// Grass as it comes: 80, 85, 42 over its 2022 map's 187, 186, 178
	assert!(near(old[0].1, [109, 116, 60]), "{old:?}");
	// red Sand and red Grass: the grass's red is more than its map's
	assert!(old[1].1[1] > 100 && old[2].0 > 1.3 && old[2].1[0] == 255 && old[2].1[2] > old[2].1[1], "{old:?}");
	assert_eq!(old[3], modern[3], "a variant's slot");
}
