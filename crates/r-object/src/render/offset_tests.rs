	use super::*;

	#[test]
	fn random_offsets_travel_with_the_part() {
		// CrackedLava as loaded, and moved, turned, resized and a bit off where it was loaded: the same
		// texture and noise offsets as long as its seed (from where it was loaded) is the same
		let mut model = crate::scene::build::ModelBuilder::new("Rocks");
		model.part(&crate::scene::build::PartSpec { name: "Rock".into(), material: 804, ..Default::default() });
		let rock = Part::clone(&crate::scene::extract::extract(&model.into_document()).parts[0]);
		let mut moved = rock.clone();
		moved.cframe = Affine3A::from_rotation_y(0.4) * Affine3A::from_translation(Vec3::new(198.40268, -3.4036407, 202.14102));
		moved.size = Vec3::new(2.0, 3.0, 4.0);
		assert_eq!((part_offset(&moved), part_noise_offset(&moved)), (part_offset(&rock), part_noise_offset(&rock)));
		let mut nudged = rock.clone();
		nudged.cframe.translation.x = f32::from_bits(nudged.cframe.translation.x.to_bits() + 1);
		assert_eq!(part_offset(&nudged), part_offset(&rock));
		// another part draws its own
		let other = Part { seed: crate::scene::part_seed(Vec3::X, Vec3::ONE), ..rock.clone() };
		assert_ne!(part_offset(&other), part_offset(&rock));
	}

	/// tests/materials builds materials.rs alone, with no other module and no other crate.
	#[test]
	fn the_material_rules_stand_alone() {
		let rules = include_str!("materials.rs");
		assert!(["crate::", "glam::", "super::super"].iter().all(|other| !rules.contains(other)), "materials.rs uses another module or crate, which tests/materials doesn't have");
	}

	/// Each axis of a part draws every one of the 64 places a texture may start at ([`materials::texture_start`]) about as often as the others.
	#[test]
	fn parts_draw_every_start_of_a_texture_as_often() {
		let mut drawn = [0u32; 64];
		for x in 0..6400 {
			let seed = crate::scene::part_seed(Vec3::new(x as f32 * 1.5, 2.0, (x % 80) as f32), Vec3::new(4.0, 1.0, 2.0));
			for axis in [seed, seed >> 16] {
				drawn[(axis % 64) as usize] += 1;
			}
		}
		assert!(drawn.iter().all(|&count| (120..=280).contains(&count)), "{drawn:?}");
	}

	/// The ground of two chunks of one Terrain, the second with a hill on it, shows one texture across their border, in every material that
	/// starts at a place of its own on a part.
	#[test]
	fn terrains_texture_runs_on_from_one_chunk_to_the_next() {
		use crate::scene::terrain::{CHUNK, Cell, SlotEntry, VOXELS, Voxels};
		use glam::IVec3;
		use rbx_dom_weak::{InstanceBuilder, WeakDom};
		const SLOT: u8 = 40;
		let studio = documented_tests::Studio::without_an_install("terrain-border");
		let mut compared = 0;
		// Grass, Slate, Concrete, Brick, Cobblestone, Rock, Sandstone, Basalt, CrackedLava, Limestone, Pavement
		for base in [1280, 800, 816, 848, 880, 896, 912, 788, 804, 820, 836] {
			let textures = materials::built_in_textures(base, true).unwrap();
			if !textures.random_offset {
				continue;
			}
			let mut voxels = Voxels::default();
			voxels.slots.push(SlotEntry { slot: SLOT, base, color: [255; 3], cleared: false, variant: String::new() });
			for x in 0..2 * CHUNK {
				for z in 0..CHUNK {
					let hill = (CHUNK + 5..CHUNK + 9).contains(&x) && (5..9).contains(&z);
					for y in 0..if hill { 5 } else { 1 } {
						voxels.set(IVec3::new(x, y, z), Cell { slot: SLOT, solid: 255, liquid: 0 });
					}
				}
			}
			let mut dom = WeakDom::new(InstanceBuilder::new("DataModel"));
			let root = dom.root_ref();
			let workspace = dom.insert(root, InstanceBuilder::new("Workspace"));
			dom.insert(workspace, InstanceBuilder::new("Terrain").with_property(VOXELS, rbx_dom_weak::types::Variant::BinaryString(voxels.encode().into())));
			let scene = crate::scene::extract::extract(&crate::scene::load::Document::new(dom));
			// where the texture is at the middle of the border, in tiles, by the part of each chunk that holds the ground there
			let border = Vec3::new(CHUNK as f32 * 4.0, 4.0, CHUNK as f32 * 2.0);
			let ground: Vec<&Part> = scene.parts.iter().map(|part| &**part).filter(|part| part.class == "Terrain" && part.material == base && part.size.min(Vec3::new(f32::MAX, 0.0, f32::MAX)).element_sum() > 100.0).collect();
			let [flat, hilly] = ground.iter().fold([None, None], |[flat, hilly], part| if part.cframe.translation.x < border.x { [Some(*part), hilly] } else { [flat, Some(*part)] }).map(|part| part.expect("a chunk on each side of the border"));
			let at = |part: &Part| {
				let start = studio.renderer.part_material(part, &scene.materials, &mut Vec::new(), None, None).offset;
				let studs = border - Vec3::from(part.cframe.translation);
				[studs.x / textures.studs_per_tile + start[0], studs.z / textures.studs_per_tile + start[1]]
			};
			let ([left, right], apart) = ([at(flat), at(hilly)], |a: f32, b: f32| ((a - b) - (a - b).round()).abs());
			assert!(apart(left[0], right[0]) < 1e-3 && apart(left[1], right[1]) < 1e-3, "material {base}: {left:?} tiles on the flat side, {right:?} on the hill's");
			// (a part's own start goes by its size, which the hill changes: taken for a chunk's, it leaves a seam here)
			let [low, high] = [flat, hilly].map(|part| materials::texture_start(&textures, part.size.to_array(), part.seed));
			compared += usize::from(apart(low[0], high[0]) > 0.01 || apart(low[1], high[1]) > 0.01);
		}
		assert!(compared > 5, "only {compared} materials tell the two starts apart");
	}
