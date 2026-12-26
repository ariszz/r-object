	use super::*;

	#[test]
	fn the_field_holds_both_voxels_round_every_lit_point() {
		assert_eq!(Extent::of((Vec3::ZERO, Vec3::splat(3.0)), [(Vec3::ZERO, 50.0)].into_iter()).expect("reached").size, IVec3::splat(ROUND));
		let extent = Extent::of((Vec3::new(-3.0, 0.5, 10.0), Vec3::new(5.0, 9.0, 13.9)), [(Vec3::ZERO, 50.0)].into_iter()).expect("reached");
		for point in [Vec3::new(-3.0, 0.5, 10.0), Vec3::new(5.0, 9.0, 13.9), Vec3::new(1.0, 4.0, 12.0)] {
			let base = ((point - 2.0) * 0.25).floor().as_ivec3() - extent.origin;
			assert!(base.cmpge(IVec3::ZERO).all() && (base + 1).cmplt(extent.size).all(), "{point}: {base} in {extent:?}");
		}
	}

	#[test]
	fn effects_no_light_reaches_need_none() {
		assert_eq!(Extent::of((Vec3::splat(100.0), Vec3::splat(110.0)), [(Vec3::ZERO, 20.0)].into_iter()), None);
		assert_eq!(Extent::of((Vec3::ZERO, Vec3::ONE), std::iter::empty()), None);
	}

	#[test]
	fn surfaces_read_the_field_within_the_near_distance() {
		let eye = Vec3::new(0.0, 10.0, 0.0);
		// a floor's sphere and a ball's: grown by the read's offset
		let (low, high) = surfaces([(Vec3::ZERO, 30.0), (Vec3::new(50.0, 2.0, 0.0), 2.0)].into_iter(), eye).expect("spanned");
		assert_eq!((low, high), (Vec3::splat(-36.0), Vec3::new(58.0, 36.0, 36.0)));
		// a huge baseplate stops at the distance where surfaces read the field
		let (low, high) = surfaces([(Vec3::ZERO, 5000.0)].into_iter(), eye).expect("spanned");
		assert_eq!((low, high), (eye - 586.0, eye + 586.0));
		// nothing drawn, or all of it out of reach
		assert_eq!(surfaces(std::iter::empty(), eye), None);
		assert_eq!(surfaces([(Vec3::splat(2000.0), 10.0)].into_iter(), eye), None);
	}

	#[test]
	fn a_wide_view_holds_its_near_surfaces() {
		// lights 1,000 studs apart over a floor the view sees out to its far end
		let lights = || [(Vec3::new(-500.0, 0.0, 0.0), 120.0), (Vec3::new(500.0, 0.0, 0.0), 120.0), (Vec3::ZERO, 120.0)].into_iter();
		let visible = Some((Vec3::new(-600.0, -10.0, -600.0), Vec3::new(600.0, 10.0, 600.0)));
		// a box from the camera at the origin out to `depth` along +X, as wide as deep
		let frustum = |depth: f32| (Vec3::new(0.0, -depth, -depth), Vec3::new(depth, depth, depth));
		let extent = view_extent(None, visible, frustum, lights).expect("the near part fits");
		let voxels = extent.size.x as u64 * extent.size.y as u64 * extent.size.z as u64;
		assert!(voxels <= MOST_VOXELS, "{extent:?}");
		// and holds the surfaces well out from the camera
		let far = (extent.origin.x + extent.size.x) * 4;
		assert!(far > 100, "{extent:?}");
		// effects alone, as before
		let effects = (Vec3::splat(-5.0), Vec3::splat(5.0));
		assert_eq!(view_extent(Some(effects), None, frustum, lights), Extent::of(effects, lights()));
		// effects spread over more than one field holds leave it to the surfaces
		let spread = Some((Vec3::splat(-600.0), Vec3::splat(600.0)));
		assert_eq!(view_extent(spread, None, frustum, lights), None);
		assert_eq!(view_extent(spread, visible, frustum, lights), Some(extent));
	}

	/// What each voxel of a column from `min` lets past going up or down, for a lamp at `lamp` reaching 32 studs.
	fn open_column(grid: &LocalFillers, min: Vec3, voxels: usize, lamp: Vec3) -> Vec<f32> {
		let dims = [1, voxels, 1];
		grid.cover(&grid.query(min, dims), min, dims, lamp, 32.0).map_or(vec![1.0; voxels], |cover| cover[1].iter().map(|cover| 1.0 - cover).collect())
	}

	/// What the voxel at `at` keeps past `model`'s parts of a light of Range 16 at the centre of the voxel (0..4, 8..12, 0..4).
	fn kept_past(model: crate::scene::build::ModelBuilder, at: IVec3) -> f32 {
		let scene = crate::scene::extract::extract(&model.into_document());
		let seen = visibility(&LocalFillers::new(&scene), std::iter::once(Some((Vec3::new(2.0, 10.0, 2.0), 16.0)))).expect("one light");
		let [x, y, z, first, nx, _, nz, _] = seen.table[0];
		let p = at - IVec3::new(x, y, z);
		seen.bytes[first as usize + (p.x + nx * (p.z + nz * p.y)) as usize] as f32 / 255.0
	}

	fn terrain_scene(bytes: Vec<u8>) -> crate::scene::Scene {
		use crate::scene::{extract, load::Document, terrain::VOXELS};
		use rbx_dom_weak::{InstanceBuilder, WeakDom, types::Variant};

		let terrain = InstanceBuilder::new("Terrain").with_name("Terrain").with_property(VOXELS, Variant::BinaryString(bytes.into()));
		let dom = WeakDom::new(InstanceBuilder::new("DataModel").with_child(terrain));
		extract::extract(&Document::new(dom))
	}

	/// From the lamp at X = -34, the voxel at -18 is in front of the solid at -16..-8 and
	/// the one at -6 behind it. Neither tile alignment nor a slot change moves the surface.
	#[test]
	fn terrain_materials_do_not_extend_a_shadow_into_empty_voxels() {
		use crate::scene::terrain::{Cell, SlotEntry, Voxels};
		use crate::scene::{Scene, live::Live, typed_delta::TypedDeltaFrame};
		use rbx_dom_weak::InstanceBuilder;

		let samples = |scene: &Scene| {
			let lamp = Vec3::new(-34.0, 6.0, 6.0);
			let seen = visibility(&LocalFillers::new(scene), std::iter::once(Some((lamp, 40.0)))).unwrap();
			let [x, y, z, first, nx, _, nz, _] = seen.table[0];
			[-5, -2].map(|cell| seen.bytes[(first + cell - x + nx * (1 - z + nz * (1 - y))) as usize])
		};
		let root = || InstanceBuilder::new("Terrain").with_name("Terrain");
		let mut live = Live::new().without_screen();
		let mut cells = Voxels::default();
		for (frame, (left, tint, expected)) in [
			(Some(-4), Some([10, 20, 30]), [255, 0]),
			(Some(-4), Some([30, 20, 10]), [255, 0]),
			(Some(-4), None, [255, 0]),
			(Some(-6), None, [0, 0]),
			(Some(-1), Some([10, 20, 30]), [255, 255]),
			(None, None, [255, 255]),
		].into_iter().enumerate() {
			// Keep emptied chunks as Air in the live take. The other island shares the
			// negative chunk with the custom slot, but lies behind the lamp.
			for chunk in cells.chunks.values_mut() {
				chunk.fill(Cell::default());
			}
			cells.slots.clear();
			if let Some(color) = tint {
				cells.slots.push(SlotEntry { slot: 40, base: 896, color, cleared: false, variant: String::new() });
			}
			// A third surface off the ray fixes the far end of the plain part's draw box
			// across frames 2 and 3. Only its referenced bounds reveal the move.
			for (start, slot, depth) in [(Some(-13), 8, 1), (left, 40, 1), (Some(-3), 9, 8)] {
				let Some(start) = start else { continue };
				for x in start..=start + 1 {
					for y in 1..=2 {
						for z in depth..=depth + 1 {
							cells.set(IVec3::new(x, y, z), Cell { slot, solid: 255, liquid: 0 });
						}
					}
				}
			}
			let bytes = cells.encode();
			assert_eq!(samples(&terrain_scene(bytes.clone())), expected, "file frame {frame}");
			let time = frame as f64;
			let delta = if matches!(frame, 1 | 2) { Voxels { slots: cells.slots.clone(), ..Default::default() }.encode() } else { bytes };
			let mut take = TypedDeltaFrame { frame: frame as u32, time, frames: vec![time], terrain: Some(delta), ..Default::default() };
			if frame == 0 {
				take.file_roots.push(root());
			}
			live.push_typed(take).unwrap();
			let scene = live.frame().unwrap();
			if frame == 3 && let Some(edits) = &scene.live_edits.0 {
				assert!(edits.resized || edits.parts.iter().any(|(_, edit)| edit.local_filler_dirty));
			}
			assert_eq!(samples(scene), expected, "live frame {frame}");
		}
	}

	/// One Rock draw. Closing and reopening the middle column changes neither its size nor its transform.
	#[test]
	fn a_lamp_shines_between_terrain_islands_in_one_draw() {
		use crate::scene::terrain::{Cell, Voxels};
		use crate::scene::{Scene, live::Live, typed_delta::TypedDeltaFrame};
		use rbx_dom_weak::InstanceBuilder;

		let check = |scene: &Scene, closed: bool| {
			assert_eq!(scene.parts.len(), 1);
			let grid = LocalFillers::new(scene);
			let lamp = Vec3::new(-34.0, 22.0, 6.0);
			let seen = visibility(&grid, std::iter::once(Some((lamp, 32.0)))).unwrap();
			let [x, y, z, first, nx, ny, nz, _] = seen.table[0];
			let below = first + (-9 - x) + nx * (1 - z + nz * (-2 - y));
			assert_eq!(seen.bytes[below as usize], if closed { 0 } else { 255 });
			let candidates = grid.query(IVec3::new(x, y, z).as_vec3() * 4.0, [nx as usize, ny as usize, nz as usize]);
			assert_eq!(candidates.len(), if closed { 3 } else { 2 });
			grid.light_key(&candidates, lamp, 32.0)
		};
		let mut live = Live::new().without_screen();
		let mut keys = Vec::new();
		for (frame, closed) in [false, true, false].into_iter().enumerate() {
			let mut cells = Voxels::default();
			for start in [-13, -4].into_iter().chain(closed.then_some(-9)) {
				for x in start..=start + 1 {
					for y in 1..=2 {
						for z in 1..=2 {
							cells.set(IVec3::new(x, y, z), Cell { slot: 8, solid: 255, liquid: 0 });
						}
					}
				}
			}
			let bytes = cells.encode();
			let key = check(&terrain_scene(bytes.clone()), closed);
			let time = frame as f64;
			let mut take = TypedDeltaFrame { frame: frame as u32, time, frames: vec![time], terrain: Some(bytes), ..Default::default() };
			if frame == 0 {
				take.file_roots.push(InstanceBuilder::new("Terrain").with_name("Terrain"));
			}
			live.push_typed(take).unwrap();
			let scene = live.frame().unwrap();
			if frame != 0 && let Some(edits) = &scene.live_edits.0 {
				assert!(edits.resized || edits.parts.iter().any(|(_, edit)| edit.local_filler_dirty));
			}
			assert_eq!(check(scene, closed), key);
			keys.push(key);
		}
		assert_ne!(keys[0], keys[1]);
		assert_eq!(keys[0], keys[2]);
	}

	#[test]
	fn fragmented_terrain_bounds_the_grid_work_without_dropping_the_last_island() {
		use crate::scene::terrain::{CHUNK, Cell, MAX_CELL, Voxels};

		let mut cells = Voxels::default();
		let origin = IVec3::new(-MAX_CELL, 0, MAX_CELL - CHUNK);
		for x in [1, 6, 11] {
			for y in [1, 6, 11] {
				for z in [1, 6, 11] {
					cells.set(origin + IVec3::new(x, y, z), Cell { slot: 8, solid: 255, liquid: 0 });
				}
			}
		}
		let grid = LocalFillers::new(&terrain_scene(cells.encode()));
		assert_eq!(grid.query(origin.as_vec3() * 4.0, [CHUNK as usize; 3]).len(), 1);
		for end in [1, 11] {
			let min = (origin + IVec3::splat(end)).as_vec3() * 4.0;
			assert_eq!(grid.query(min, [1; 3]).len(), 1);
		}
	}

	#[test]
	fn partially_filled_terrain_layers_block_light_but_the_cave_between_them_stays_open() {
		use crate::scene::terrain::{CHUNK, Cell, Voxels};

		// A halo keeps the layers flat. The bottom face of row zero belongs to the
		// chunk below. The thicker layers have both faces in the same draw.
		let mut cells = Voxels::default();
		for x in -1..=CHUNK {
			for z in -1..=CHUNK {
				for y in [0, 3, 4, 5, 8, 9] {
					cells.set(IVec3::new(x, y, z), Cell { slot: 8, solid: 192, liquid: 0 });
				}
			}
		}
		let grid = LocalFillers::new(&terrain_scene(cells.encode()));
		let lamp = Vec3::new(22.0, 26.0, 22.0);
		// The layers reach from 0.67 to 3.33, from 12.67 to 23.33 and from 32.67 to 39.33: one thinner than a voxel closes the voxel it is
		// in, and a thicker one covers those at its faces by the 3.33 of their 4 studs it fills, as a part does (`LocalFiller`).
		let face = 4.0 / 6.0 / 4.0;
		let expected = [1.0, 0.0, 1.0, 1.0, face, 0.0, face, 1.0, 1.0, face, face, 1.0];
		let column = open_column(&grid, Vec3::new(20.0, -4.0, 20.0), 12, lamp);
		// (terrain keeps how full a cell is in 256ths)
		assert!(column.iter().zip(expected).all(|(open, expected)| (open - expected).abs() < 1.0 / 256.0), "{column:?}, {expected:?} expected");
	}

	#[test]
	fn terrain_flat_faces_close_the_solid_layer_but_leave_water_and_air_open() {
		use crate::scene::terrain::{CHUNK, Cell, Voxels, WATER_SLOT};

		let mut cells = Voxels::default();
		// A full halo leaves two planar draws in the middle, one owned by the
		// chunk below Y = 0 and one above. Their normals point opposite ways.
		for solid in [false, true] {
			for x in -1..=CHUNK {
				for z in -1..=CHUNK {
					cells.set(IVec3::new(x, 1, z), Cell { slot: WATER_SLOT, solid: 0, liquid: 255 });
					if solid {
						cells.set(IVec3::new(x, 0, z), Cell { slot: 8, solid: 255, liquid: 0 });
					}
				}
			}
			let grid = LocalFillers::new(&terrain_scene(cells.encode()));
			if !solid {
				assert!(grid.is_empty());
				continue;
			}
			let lamp = Vec3::new(22.0, 22.0, 22.0);
			assert_eq!(open_column(&grid, Vec3::new(20.0, -4.0, 20.0), 4, lamp), [1.0, 0.0, 1.0, 1.0]);
			let seen = visibility(&grid, std::iter::once(Some((lamp, 32.0)))).unwrap();
			let [x, y, z, first, nx, _, nz, _] = seen.table[0];
			let sample = |row| seen.bytes[(first + 5 - x + nx * (5 - z + nz * (row - y))) as usize];
			assert_eq!([sample(1), sample(-2)], [255, 0]);
		}
	}

	#[test]
	fn distant_terrain_keeps_the_same_lamp_key_at_negative_coordinates() {
		use crate::scene::terrain::{Cell, Voxels};

		let mut cells = Voxels::default();
		for x in -4..=-3 {
			for y in 1..=2 {
				for z in 1..=2 {
					cells.set(IVec3::new(x, y, z), Cell { slot: 8, solid: 255, liquid: 0 });
				}
			}
		}
		let mut scene = terrain_scene(cells.encode());
		let key = |scene: &crate::scene::Scene| {
			let grid = LocalFillers::new(scene);
			// A 20-stud lamp at (-34, 6, 6), including its injection margin and one voxel.
			let candidates = grid.query(Vec3::new(-60.0, -20.0, -20.0), [13, 13, 13]);
			assert_eq!(candidates.len(), 1);
			assert!(grid.query(Vec3::new(-24.0, 4.0, 4.0), [1, 1, 1]).is_empty());
			grid.light_key(&candidates, Vec3::new(-34.0, 6.0, 6.0), 20.0)
		};
		let one = key(&scene);
		// Move copies one chunk apart. Cross the index threshold and its clamped span.
		for chunk in 1..=65 {
			let mut part = (*scene.parts[0]).clone();
			part.cframe.translation.x -= 64.0 * chunk as f32;
			scene.parts.push(std::sync::Arc::new(part));
			if matches!(chunk, 32 | 65) {
				assert_eq!(key(&scene), one);
			}
		}
	}

	/// Two opaque roofs one voxel thick. Only CastShadow changes between frames. The sky, the
	/// overhead sun beyond the shadow maps and a shadowed Soft lamp should all reach the floor
	/// under the non-caster, while the other roof still blocks all three.
	#[test]
	fn cast_shadow_controls_each_roof_in_the_sky_sun_and_lamp_grids() {
		use crate::render::lightgrid;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use glam::Affine3A;

		let roofs = [0.0, -256.0];
		let mut previous = None;
		for casts in [[true, false], [false, true], [true, false]] {
			let mut model = ModelBuilder::new("Roofs");
			let at = |x, y, z| Affine3A::from_translation(Vec3::new(x, y, z));
			model.part(&PartSpec { name: "Floor".into(), cframe: at(0.0, -2.0, -128.0), size: Vec3::new(64.0, 4.0, 320.0), ..Default::default() });
			for (i, z) in roofs.into_iter().enumerate() {
				model.part(&PartSpec { name: format!("Roof{i}"), cframe: at(0.0, 10.0, z), size: Vec3::new(48.0, 4.0, 48.0), cast_shadow: casts[i], ..Default::default() });
			}
			let scene = crate::scene::extract::extract(&model.into_document());
			assert_eq!(scene.parts.len(), 3);
			let grid = lightgrid::build_from(&scene, previous, true, Some(Vec3::Y)).unwrap();
			let lamps = roofs.into_iter().map(|z| Some((Vec3::new(2.0, 14.0, z + 2.0), 16.0)));
			let seen = visibility(&LocalFillers::new(&scene), lamps).unwrap();
			for (i, z) in roofs.into_iter().enumerate() {
				// The floor reads six studs up, one voxel below the roof. Check all four
				// columns directly under the lamp's source voxels.
				let [x0, y0, z0, start, width, _, depth, _] = seen.table[i];
				let [nx, ny, _] = grid.dims;
				let expected = if casts[i] { 0 } else { 255 };
				for x in [2.0, 6.0] {
					for dz in [2.0, 6.0] {
						let point = Vec3::new(x, 6.0, z + dz);
						let cell = ((point - grid.origin) / lightgrid::VOXEL).floor().as_uvec3();
						let index = cell.x as usize + nx * (cell.y as usize + ny * cell.z as usize);
						let local = (point / lightgrid::VOXEL).floor().as_ivec3() - IVec3::new(x0, y0, z0);
						let lamp = start + local.x + width * (local.z + depth * local.y);
						let levels = [grid.values[index], grid.sun.as_ref().unwrap()[index], seen.bytes[lamp as usize]];
						assert_eq!(levels, [expected; 3], "sky, sun, lamp at {point:?} with CastShadow {casts:?}");
					}
				}
			}
			previous = Some(grid);
		}
	}

	/// A shadowed light at the centre of the voxel (0..4, 8..12, 0..4) with one part round it (studio-automation
	/// 3d-light/lane-voxel-spread and lane-voxel-parts): a block in the next voxel along -X takes the light off the voxels
	/// behind it, one along +X (with the light's voxel the light's source) nothing; a part takes off the share of the voxel's
	/// cross-section it covers, however thin it is, by 1 - Transparency.
	#[test]
	fn a_shadowed_lights_voxels_keep_what_the_parts_let_past() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		// what the voxel at `at` keeps with one part of `size` centred at `centre`
		let kept = |centre: Vec3, size: Vec3, transparency: f32, at: IVec3| -> f32 {
			let mut model = ModelBuilder::new("Visibility");
			model.part(&PartSpec { cframe: glam::Affine3A::from_translation(centre), size, transparency, ..Default::default() });
			kept_past(model, at)
		};
		let block = Vec3::splat(4.0);
		// the block level with the light along -X darkens the voxels behind it, along +X none
		assert!(kept(Vec3::new(-2.0, 10.0, 2.0), block, 0.0, IVec3::new(-2, 2, 0)) < 0.05);
		assert!(kept(Vec3::new(6.0, 10.0, 2.0), block, 0.0, IVec3::new(3, 2, 0)) > 0.99);
		// under it: the voxel below the block dark, one beside it lit in part
		let under = |at| kept(Vec3::new(2.0, 6.0, 2.0), block, 0.0, at);
		assert!(under(IVec3::new(0, 0, 0)) < 0.05);
		let beside = under(IVec3::new(-1, 0, 0));
		assert!(beside > 0.2 && beside < 0.8, "{beside}");
		// a plate 0.4 thick across the voxel closes it; a 1-stud cube takes a sixteenth of its cross-section and a 2-stud one a
		// quarter; Transparency 0.5 half of it
		assert!(kept(Vec3::new(2.0, 6.0, 2.0), Vec3::new(4.0, 0.4, 4.0), 0.0, IVec3::new(0, 0, 0)) < 0.05);
		let cube = kept(Vec3::new(2.0, 6.0, 2.0), Vec3::ONE, 0.0, IVec3::new(0, 0, 0));
		assert!((cube - 15.0 / 16.0).abs() < 0.01, "{cube}");
		let quarter = kept(Vec3::new(2.0, 6.0, 2.0), Vec3::splat(2.0), 0.0, IVec3::new(0, 0, 0));
		assert!((quarter - 0.75).abs() < 0.01, "{quarter}");
		let half = kept(Vec3::new(2.0, 6.0, 2.0), block, 0.5, IVec3::new(0, 0, 0));
		assert!((half - 0.5).abs() < 0.01, "{half}");
	}

	/// A plate across the layer holding the light closes that layer to light going up or down through it; light going along it
	/// loses only what the plate's edge covers of each voxel.
	#[test]
	fn a_plate_closes_its_layer_only_across() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let kept = |plate_y: f32, at: IVec3| -> f32 {
			let mut model = ModelBuilder::new("Visibility");
			model.part(&PartSpec { cframe: glam::Affine3A::from_translation(Vec3::new(2.0, plate_y, 2.0)), size: Vec3::new(40.0, 0.4, 40.0), ..Default::default() });
			kept_past(model, at)
		};
		// a ceiling plate in the light's own layer (8..12): along -X under it a tenth goes in each voxel
		for (voxel, share) in [(-1, 0.9), (-2, 0.8), (-3, 0.7)] {
			let along = kept(11.6, IVec3::new(voxel, 2, 0));
			assert!((along - share).abs() < 0.01, "{voxel}: {along}");
		}
		// a floor plate in the layer under the light's (4..8): nothing under it, below the light or three voxels off
		assert!(kept(6.0, IVec3::new(0, 0, 0)) < 0.05);
		assert!(kept(6.0, IVec3::new(-3, 0, 0)) < 0.05);
	}

	/// The voxel a block fills keeps what the block lets past, as the voxels behind it do: a block level with the light along
	/// -X (studio-automation 3d-light/lane-voxel-spread: two blocks of Transparency 0.5 in a row let nothing past, each taking
	/// half of the lamp's light off, not half of what reaches it).
	#[test]
	fn a_parts_own_voxel_keeps_what_the_part_lets_past() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let kept = |blocks: i32, transparency: f32, at: IVec3| -> f32 {
			let mut model = ModelBuilder::new("Visibility");
			for block in 0..blocks {
				let centre = Vec3::new(-2.0 - 4.0 * block as f32, 10.0, 2.0);
				model.part(&PartSpec { cframe: glam::Affine3A::from_translation(centre), size: Vec3::splat(4.0), transparency, ..Default::default() });
			}
			kept_past(model, at)
		};
		for (blocks, transparency, own, next, behind) in [(1, 0.0, 0.0, 0.0, 0.0), (1, 0.5, 0.5, 0.5, 0.5), (2, 0.5, 0.5, 0.0, 0.0), (2, 0.75, 0.75, 0.5, 0.5)] {
			for (voxel, share) in [(-1, own), (-2, next), (-3, behind)] {
				let kept = kept(blocks, transparency, IVec3::new(voxel, 2, 0));
				assert!((kept - share).abs() < 0.01, "{blocks} of Transparency {transparency}, voxel {voxel}: {kept}");
			}
		}
	}

	/// The voxel holding a wall keeps none of the light going through it wherever in the voxel the wall stands (studio-automation
	/// 3d-light/lane-voxel-parts: 0.6-stud walls at four places in theirs), and a part beside the light's way its share.
	#[test]
	fn a_wall_closes_its_voxel_wherever_it_stands_in_it() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let kept = |centre: Vec3, size: Vec3, at: IVec3| -> f32 {
			let mut model = ModelBuilder::new("Visibility");
			model.part(&PartSpec { cframe: glam::Affine3A::from_translation(centre), size, ..Default::default() });
			kept_past(model, at)
		};
		let wall = Vec3::new(1.0, 16.0, 40.0);
		// in the voxel (8..12, 8..12, 0..4) two along +X from the light's, whole light reaching it
		for x in [8.5, 9.4, 10.6, 11.5] {
			for voxel in [2, 3] {
				let kept = kept(Vec3::new(x, 8.0, 2.0), wall, IVec3::new(voxel, 2, 0));
				assert_eq!(kept, 0.0, "wall at {x}, voxel {voxel}");
			}
		}
		// a block filling the voxel along X but 2 studs of it along Z: half the light goes past beside it
		let beside = kept(Vec3::new(10.0, 8.0, 2.0), Vec3::new(4.0, 16.0, 2.0), IVec3::new(2, 2, 0));
		assert!((beside - 0.5).abs() < 0.01, "{beside}");
	}

	/// What the parts in a voxel cover adds up, to all of it at most, though one stands behind the other (studio-automation
	/// 3d-light/lane-voxel-parts: pairs of half blocks), and the parts' order changes nothing.
	#[test]
	fn two_parts_in_a_voxel_add_up_whatever_the_order() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let kept = |parts: &[(Vec3, Vec3)]| -> f32 {
			let mut model = ModelBuilder::new("Visibility");
			for &(centre, size) in parts {
				model.part(&PartSpec { cframe: glam::Affine3A::from_translation(centre), size, ..Default::default() });
			}
			kept_past(model, IVec3::new(2, 2, 0))
		};
		// all in the voxel (8..12, 8..12, 0..4)
		let wall = (Vec3::new(8.5, 8.0, 2.0), Vec3::new(1.0, 16.0, 40.0));
		let behind = (Vec3::new(11.5, 10.0, 0.5), Vec3::ONE);
		let floor = (Vec3::new(10.0, 8.5, 2.0), Vec3::new(40.0, 1.0, 40.0));
		let half = (Vec3::new(9.0, 10.0, 1.0), Vec3::new(2.0, 4.0, 2.0));
		for (parts, share, name) in [([wall, behind], 0.0, "a wall and a block behind it"), ([half, behind], 0.4375, "half a block and a small one behind it"), ([half, floor], 0.25, "half a block and a floor"), ([wall, floor], 0.0, "a wall and a floor")] {
			let [a, b] = parts;
			let (one, other) = (kept(&[a, b]), kept(&[b, a]));
			assert!((one - share).abs() < 0.01, "{name}: {one}");
			assert_eq!(one, other, "{name}: the order of the parts");
		}
	}

	#[test]
	fn too_large_a_box_reads_the_lights() {
		assert_eq!(Extent::of((Vec3::splat(-2000.0), Vec3::splat(2000.0)), [(Vec3::ZERO, 5000.0)].into_iter()), None);
	}

	/// Outward band-ordered [`propagate`] must match the sorted-order reference byte-for-byte over varied box
	/// sizes, lights in the box, on a voxel's faces and outside it, and voxels covered in part, in full and not at all.
	#[test]
	fn propagate_outward_matches_sorted_reference_exact() {
		fn reference_propagate(cover: &[Vec<f32>; 3], first: IVec3, [nx, ny, nz]: [usize; 3], light: Vec3) -> Vec<u8> {
			let index = |p: IVec3| (p.x - first.x) as usize + nx * ((p.z - first.z) as usize + nz * (p.y - first.y) as usize);
			let light = light * 0.25;
			let source = light.floor().as_ivec3();
			let mut order: Vec<(i32, IVec3)> = Vec::with_capacity(nx * ny * nz);
			for y in 0..ny as i32 {
				for z in 0..nz as i32 {
					for x in 0..nx as i32 {
						let p = first + IVec3::new(x, y, z);
						let outside = (source - p).max(IVec3::ZERO) + (p - source - 1).max(IVec3::ZERO);
						order.push((outside.element_sum(), p));
					}
				}
			}
			order.sort_by_key(|&(steps, _)| steps);
			let mut kept = vec![1.0f32; nx * ny * nz];
			for &(steps, p) in &order {
				if steps == 0 {
					continue;
				}
				let (mut sum, mut total) = (0.0f32, 0.0f32);
				for axis in 0..3 {
					// the neighbour one nearer along the axis, and the face its light is weighed at
					let (step, face) = if p[axis] < source[axis] {
						(1, p[axis])
					} else if p[axis] > source[axis] + 1 {
						(-1, p[axis] - 1)
					} else {
						continue;
					};
					let weight = (face as f32 - light[axis]).powi(2).max(1e-6);
					let mut nearer = p;
					nearer[axis] += step;
					sum += weight * (kept[index(nearer)] - cover[axis][index(p)]).max(0.0);
					total += weight;
				}
				kept[index(p)] = sum / total;
			}
			kept.iter().map(|value| (value * 255.0).round() as u8).collect()
		}

		let mut seed = 0x517c_c1b7u32;
		let mut rand = || {
			seed ^= seed << 13;
			seed ^= seed >> 17;
			seed ^= seed << 5;
			seed as f32 / u32::MAX as f32
		};
		for &(first, dims, light) in &[
			(IVec3::new(-6, -4, -5), [13, 11, 12], Vec3::new(2.0, 5.0, -3.5)),
			(IVec3::new(100, -50, 200), [8, 6, 9], Vec3::new(400.0, -200.0, 800.0)),
			(IVec3::new(10, 20, 30), [7, 5, 6], Vec3::new(63.9, 94.0, 136.1)),
			(IVec3::new(0, 0, 0), [2, 2, 2], Vec3::splat(1.0)),
			(IVec3::new(-3, -3, -3), [1, 1, 1], Vec3::splat(-10.0)),
			(IVec3::new(-2, -2, -2), [5, 5, 5], Vec3::new(-11.0, -7.0, 9.0)),
		] {
			let count = dims[0] * dims[1] * dims[2];
			for thin in [false, true] {
				let cover: [Vec<f32>; 3] = std::array::from_fn(|axis| {
					(0..count)
						.map(|i| match (i + axis) % 7 {
							0 => 1.0,
							1 | 2 => 0.0,
							_ => rand() * if thin { 0.1 } else { 1.0 },
						})
						.collect()
				});
				let fast = propagate(&cover, first, dims, light);
				assert_eq!(fast, reference_propagate(&cover, first, dims, light), "first={first} dims={dims:?} light={light}");
			}
		}
	}
