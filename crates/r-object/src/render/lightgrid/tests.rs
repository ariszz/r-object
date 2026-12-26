	use glam::Affine3A;

	use super::*;

#[doc(hidden)]
#[cfg(test)]
pub use r_object_test_kit::render::lightgrid::tests::in_test_kit;
pub(crate) use in_test_kit::block;

	/// Shares from 0 to 1, the same ones every run for a `seed`.
	pub(in crate::render) fn random_shares(mut seed: u32) -> impl FnMut() -> f32 {
		move || {
			seed ^= seed << 13;
			seed ^= seed >> 17;
			seed ^= seed << 5;
			seed as f32 / u32::MAX as f32
		}
	}

	/// fixtures/lighting-style.luau "meshes" in a Roblox client: a MeshPart that collides as its box (the collision data
	/// Studio saves at CollisionFidelity Box, or the property on a part without saved data) leaves a shadowed light's
	/// voxel open where a Part, or a MeshPart at Default fidelity, of the same box closes it.
	#[test]
	fn mesh_parts_colliding_as_their_box_hold_a_local_lights_voxels_back_nowhere() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::types::{Enum, SharedString};
		let through = |class: &'static str, data: Option<&[u8]>, fidelity: Option<u32>| {
			let mut model = ModelBuilder::new("Meshes");
			let part = model.part(&PartSpec { class, cframe: Affine3A::from_translation(Vec3::new(2.0, 10.0, 2.0)), size: Vec3::splat(4.0), ..Default::default() });
			if class == "MeshPart" {
				// (a MeshPart without a mesh draws as a block)
				model.set(part, "MeshId", rbx_dom_weak::types::ContentId::from("rbxassetid://1"));
			}
			if let Some(data) = data {
				model.set(part, "PhysicalConfigData", SharedString::new(data.to_vec()));
			}
			if let Some(fidelity) = fidelity {
				model.set(part, "CollisionFidelity", Enum::from_u32(fidelity));
			}
			let scene = crate::scene::extract::extract(&model.into_document());
			let fillers = LocalFillers::new(&scene);
			let (min, dims) = (Vec3::new(0.0, 8.0, 0.0), [1, 1, 1]);
			fillers.cover(&fillers.query(min, dims), min, dims, Vec3::new(2.0, 10.0, 2.0), 100.0).map_or(1.0, |cover| 1.0 - cover[1][0])
		};
		assert_eq!(through("Part", None, None), 0.0);
		assert_eq!(through("MeshPart", None, None), 0.0, "Default fidelity: as its box");
		assert_eq!(through("MeshPart", Some(b"CSGPHS\x08hulls"), None), 0.0, "saved hulls: as its box");
		assert_eq!(through("MeshPart", Some(crate::scene::collision::BOX_DATA), None), 1.0, "saved at Box fidelity");
		assert_eq!(through("MeshPart", None, Some(2)), 1.0, "CollisionFidelity Box, no saved data");
		assert_eq!(through("MeshPart", None, Some(1)), 0.0, "Hull");
	}

	/// The stored visibility at a world point's voxel.
	fn at(grid: &LightGrid, point: Vec3) -> f32 {
		let v = ((point - grid.origin) / VOXEL).floor();
		let [nx, ny, _] = grid.dims;
		grid.values[v.x as usize + nx * (v.y as usize + ny * v.z as usize)] as f32 / 255.0
	}

	/// A MeshPart as Studio's files hold one: `told` is a CollisionFidelity other than Box, without saved data.
	fn mesh_part(size: Vec3, centre: Vec3, told: bool) -> Part {
		let mut part = block(centre - size * 0.5, centre + size * 0.5);
		part.class = "MeshPart".into();
		part.geometry = Geometry::MeshPart { mesh: "rbxassetid://1".into(), initial_size: Vec3::ONE, fidelity: 0 };
		part.collision = Some(Arc::new(crate::scene::collision::PartCollision {
			data: None,
			shape: None,
			can_collide: true,
			can_query: true,
			can_touch: true,
			box_fidelity: !told,
			told_solid: told,
		}));
		part
	}

	/// How much of a voxel left open in a ceiling 4 studs thick (8 to 12) `parts` fill, in 32nds: read in the voxel under the ceiling beside
	/// it, whose light is an eighth of what the opening lets through ([`propagate`]).
	fn filled_opening(parts: Vec<Part>) -> f32 {
		let ceiling = (-3..=3).flat_map(|x| (-3..=3).map(move |z| (x, z))).filter(|&at| at != (0, 0));
		let ceiling = ceiling.map(|(x, z)| Vec3::new(x as f32, 2.0, z as f32) * VOXEL).map(|low| block(low, low + VOXEL));
		let grid = build(&Scene { parts: ceiling.chain(parts).map(Arc::new).collect(), ..Default::default() }).unwrap();
		32.0 * (1.0 - 8.0 * (1.0 - (1.0 - at(&grid, Vec3::new(2.0, 6.0, 6.0))).powf(0.25)))
	}

	/// studio-automation ro-issues-1223/dense and dense3 in a Roblox client: MeshParts at Hull fidelity, each in an opening of a ceiling,
	/// take these 32nds of the sky's light from the floor under it: the less the farther their middle lies from the opening's, and by their
	/// longest side where that is under 4 studs. At CollisionFidelity Box, or without CastShadow, they take none. Every MeshPart let all of
	/// it by here. (The sizes are the hulls' own: that box mesh's is 1.033 of the part's size across and tall, 1.055 of it deep.)
	#[test]
	fn mesh_parts_darken_the_sky_by_the_shape_they_collide_with() {
		let middle = Vec3::new(2.0, 10.0, 2.0);
		// (the rule is a 32nd off the client in places, and the grid's bytes a fifth of one)
		let reads = |parts: Vec<Part>, client: f32, what: &str| {
			let fill = filled_opening(parts);
			assert!((fill - client).abs() < 1.3, "{what}: {fill} of 32, {client} in the client");
		};
		let opens = |parts: Vec<Part>, what: &str| assert!(filled_opening(parts).abs() < 0.3, "{what}");
		opens(Vec::new(), "nothing in it");
		let wall = Vec3::new(2.0 * 1.033, 4.0 * 1.033, 4.0);
		for (shift, client) in [(0.0, 32.0), (0.25, 21.0), (0.5, 13.0), (0.75, 7.0), (1.0, 4.0), (1.25, 1.0), (1.5, 0.0)] {
			reads(vec![mesh_part(wall, middle + Vec3::X * shift, true)], client, &format!("{shift} studs aside"));
		}
		for (side, client) in [(2.5, 9.0), (3.0, 15.0), (3.25, 20.0), (3.5, 25.0)] {
			reads(vec![mesh_part(Vec3::splat(side * 1.055), middle, true)], client, &format!("a cube {side} studs a side"));
		}
		opens(vec![mesh_part(wall, middle, false)], "CollisionFidelity Box");
		let mut bright = mesh_part(wall, middle, true);
		bright.cast_shadow = false;
		opens(vec![bright], "CastShadow off");
		let mut half = mesh_part(wall, middle, true);
		half.transparency = 0.5;
		reads(vec![half.clone()], 16.0, "Transparency 0.5");
		// a half-transparent block that fills the voxel whole, and the same MeshPart in it
		let mut pane = block(Vec3::new(0.0, 8.0, 0.0), Vec3::new(4.0, 12.0, 4.0));
		pane.transparency = 0.5;
		reads(vec![pane, half], 31.0, "a pane and a MeshPart, each half transparent");
		// beside a block 2 studs thick (half the voxel) what the two cover adds up; beside one of 1 stud that is less than its side's 0.70
		let cube = || mesh_part(Vec3::splat(4.0 * 1.033), middle + Vec3::X, true);
		let block = |thick: f32| block(Vec3::new(4.0 - thick, 8.0, 0.0), Vec3::new(4.0, 12.0, 4.0));
		reads(vec![block(2.0), cube()], 29.0, "beside 2 studs of block");
		reads(vec![block(1.0), cube()], 22.0, "beside 1 stud of block");
		// a plate thinner than the skins, through the opening's middle
		for (thin, size) in [(0.001, Vec3::new(0.001, 4.0, 4.0)), (0.09, Vec3::new(4.0, 0.09, 4.0))] {
			reads(vec![mesh_part(size, middle, true)], 32.0, &format!("a plate {thin} studs thick"));
		}
	}


	/// A turned MeshPart fills by the world's box round its own turned box, and no more of a voxel for being wider so (studio-automation
	/// ro-issues-1223/dense3 ball-yaw45: a ball's hull 3.9 studs across, 45 degrees round, 23, 17 and 12 of 32 at 0.5, 1 and 1.5 studs aside
	/// where it takes 21, 13 and 7 unturned, and 29 through the middle either way).
	#[test]
	fn a_turned_mesh_part_fills_by_its_turned_box() {
		let hull = |turn: f32| Hull::new(Vec3A::ZERO, Mat3A::from_rotation_y(turn.to_radians()), Vec3A::splat(4.0 * 0.974 * 0.5));
		for (turn, fills) in [(0.0, [29.0, 21.0, 13.0, 7.0]), (45.0, [29.0, 23.0, 17.0, 12.0])] {
			for (aside, fill) in fills.into_iter().enumerate() {
				let share = hull(turn).share(Vec3A::X * aside as f32 * 0.5) * HULL_STEPS;
				assert!((share.floor() - fill).abs() <= 1.0, "{turn} degrees round, {} aside: {share}, {fill} in the client", aside as f32 * 0.5);
			}
		}
	}

	/// A block across a grid line fills each layer by its share of its height there (lg-layer in Studio 0.750; the board's
	/// camera fuzz cases, a 1-stud floor with its top 0.2-0.8 over a grid line, closed the layer over the line in full and
	/// left the ball on the floor black underneath), turned a little or not; one within a layer closes it whatever its
	/// thickness, and one a voxel's height or more in a layer closes that layer.
	#[test]
	fn a_block_across_a_grid_line_fills_each_layer_by_its_share() {
		let roof = |bottom: f32, top: f32, turn: f32| {
			let mut part = block(Vec3::new(-24.0, bottom, -24.0), Vec3::new(24.0, top, 24.0));
			part.cframe.matrix3 = Mat3A::from_rotation_y(turn);
			Scene { parts: vec![Arc::new(part)], ..Default::default() }
		};
		let open = |share: f32| 1.0 - share.powi(4);
		for turn in [0.0, 0.02] {
			// a 1-stud slab with its top 0.2 over 8: the layer 8-12 takes 0.2 of the light, 4-8 then the other 0.8
			let grid = build(&roof(7.2, 8.2, turn)).unwrap();
			assert!((at(&grid, Vec3::new(2.0, 6.0, 2.0)) - open(0.2)).abs() < 0.01, "turn {turn}: {}", at(&grid, Vec3::new(2.0, 6.0, 2.0)));
			assert!((at(&grid, Vec3::new(2.0, 2.0, 2.0)) - open(1.0)).abs() < 0.01, "turn {turn}: {}", at(&grid, Vec3::new(2.0, 2.0, 2.0)));
			// its top 0.8 over 8
			let grid = build(&roof(7.8, 8.8, turn)).unwrap();
			assert!((at(&grid, Vec3::new(2.0, 6.0, 2.0)) - open(0.8)).abs() < 0.01, "turn {turn}: {}", at(&grid, Vec3::new(2.0, 6.0, 2.0)));
			// within the layer 8-12 it closes it, however thin: the voxel under it (4-8) dark, its own open (lg-height)
			let grid = build(&roof(8.0, 8.1, turn)).unwrap();
			assert_eq!(at(&grid, Vec3::new(2.0, 6.0, 2.0)), 0.0, "turn {turn}");
			assert_eq!(at(&grid, Vec3::new(2.0, 10.0, 2.0)), 1.0, "turn {turn}");
			// 8 thick across two layers: both closed
			let grid = build(&roof(4.0, 12.0, turn)).unwrap();
			assert_eq!(at(&grid, Vec3::new(2.0, 6.0, 2.0)), 0.0, "turn {turn}");
			assert_eq!(at(&grid, Vec3::new(2.0, 2.0, 2.0)), 0.0, "turn {turn}");
		}
	}

	/// A part whose CFrame is not a number (a script's look-at along nothing leaves one) fills no voxel, wherever it comes
	/// among the parts: the grid is the other parts'. It made the grid's bounds NaN and every dimension 0 (a 0.86 x 0.43 x
	/// 0.43 part among five), and `corner` divided by zero.
	#[test]
	fn a_part_that_is_not_a_number_fills_nothing() {
		let roof = block(Vec3::new(-24.0, 8.0, -24.0), Vec3::new(24.0, 9.0, 24.0));
		let floor = block(Vec3::new(-30.0, -1.0, -30.0), Vec3::new(30.0, 0.0, 30.0));
		let mut lost = block(Vec3::ZERO, Vec3::new(0.86, 0.43, 0.43));
		lost.cframe = Affine3A { matrix3: Mat3A::from_cols_array(&[f32::NAN; 9]), translation: Vec3A::splat(f32::NAN) };
		let alone = build(&Scene { parts: vec![Arc::new(roof.clone()), Arc::new(floor.clone())], ..Default::default() }).unwrap();
		for parts in [vec![roof.clone(), floor.clone(), lost.clone()], vec![lost.clone(), roof.clone(), floor.clone()]] {
			let scene = Scene { parts: parts.into_iter().map(Arc::new).collect(), ..Default::default() };
			assert_eq!(filler_count(&scene), 2);
			let grid = build(&scene).unwrap();
			assert_eq!((grid.origin, grid.dims), (alone.origin, alone.dims));
			assert!(grid.values == alone.values);
		}
	}

	/// A part parked very far off (1e11 studs) leaves the grid at least a voxel along each axis: a float cannot hold the
	/// cut's span around the middle of such a scene, the cut came out empty, and `corner` divided by zero.
	#[test]
	fn a_part_parked_very_far_off_leaves_the_grid_a_voxel_at_least() {
		let roof = block(Vec3::new(-24.0, 8.0, -24.0), Vec3::new(24.0, 9.0, 24.0));
		let parked = block(Vec3::new(1.0e11, 0.0, 0.0), Vec3::new(1.0e11 + 4.0, 4.0, 4.0));
		let grid = build(&Scene { parts: vec![Arc::new(roof), Arc::new(parked)], ..Default::default() }).unwrap();
		assert!(grid.dims.iter().all(|&n| n >= 1), "{:?}", grid.dims);
		assert_eq!(grid.values.len(), grid.dims.iter().product::<usize>());
	}

	#[test]
	fn parts_side_by_side_fill_a_voxel_together() {
		// two halves of every voxel from two parts close the layer below as one roof would
		let left = block(Vec3::new(-24.0, 8.0, -24.0), Vec3::new(0.0, 9.0, 24.0));
		let halves: Vec<Part> = (0..12).map(|k| block(Vec3::new(-24.0 + 4.0 * k as f32, 8.0, -24.0), Vec3::new(-22.0 + 4.0 * k as f32, 9.0, 24.0))).collect();
		let mut parts = vec![left];
		parts.extend(halves.iter().map(|part| {
			let mut part = part.clone();
			part.cframe.translation.x += 2.0;
			part
		}));
		parts.extend(halves);
		let grid = build(&Scene { parts: parts.into_iter().map(Arc::new).collect(), ..Default::default() }).unwrap();
		assert_eq!(at(&grid, Vec3::new(-10.0, 6.0, 2.0)), 0.0);
		assert_eq!(at(&grid, Vec3::new(10.0, 6.0, 2.0)), 0.0);
		// slats 1 wide every 2 studs: half of each voxel, 1 - 0.5^4 under them
		let slats = (0..24).map(|k| Arc::new(block(Vec3::new(-24.0 + 2.0 * k as f32, 8.0, -24.0), Vec3::new(-23.0 + 2.0 * k as f32, 9.0, 24.0)))).collect();
		let grid = build(&Scene { parts: slats, ..Default::default() }).unwrap();
		assert!((at(&grid, Vec3::new(2.0, 6.0, 2.0)) - 0.9375).abs() < 0.003);
	}

	#[test]
	fn an_upright_sheet_fills_part_of_its_voxels() {
		// lg-specular: an 80 x 40 x 0.5-stud wall darkens the open grid in front of it; slats
		// (parts_side_by_side_fill_a_voxel_together) keep their share
		let wall = block(Vec3::new(-40.0, -20.0, 6.25), Vec3::new(40.0, 20.0, 6.75));
		let grid = build(&Scene { parts: vec![Arc::new(wall)], ..Default::default() }).unwrap();
		assert!(at(&grid, Vec3::new(0.0, -10.0, 2.0)) < 0.95);
		// the light-grid fixture's "shapes" in the engine: a roof of sheets 0.5 thick, 4 tall through the layer from 8 to
		// 12, one in the middle of each column of voxels, leaves the voxels below SHEET of the light (the sheets'
		// coverage alone, 0.125, left them open; filling the voxels across their thickness closed them); turned 45
		// degrees alike, sheets 2 studs long one in each voxel half as much
		let sheets = |length: f32, turn: f32| -> Vec<Arc<Part>> {
			let mut parts = Vec::new();
			for i in -3..3 {
				for k in -3..3 {
					if length < 24.0 || k == 0 {
						let centre = Vec3::new(4.0 * i as f32 + 2.0, 10.0, if length < 24.0 { 4.0 * k as f32 + 2.0 } else { 0.0 });
						let mut sheet = block(Vec3::new(-0.25, -2.0, -length / 2.0), Vec3::new(0.25, 2.0, length / 2.0));
						sheet.cframe = Affine3A::from_rotation_translation(glam::Quat::from_rotation_y(turn.to_radians()), centre);
						parts.push(Arc::new(sheet));
					}
				}
			}
			parts
		};
		let below = |parts: Vec<Arc<Part>>| at(&build(&Scene { parts, ..Default::default() }).unwrap(), Vec3::new(2.0, 6.0, 2.0));
		let full = 1.0 - SHEET.powi(4);
		let long = below(sheets(24.0, 0.0));
		assert!((long - full).abs() < 0.01, "a roof of sheets: {long} below, {full} for voxels {SHEET} full");
		let turned = below(sheets(24.0, 45.0));
		assert!((turned - full).abs() < 0.1, "turned 45 degrees: {turned} below");
		let short = below(sheets(2.0, 0.0));
		let half = 1.0 - (SHEET / 2.0).powi(4);
		assert!((short - half).abs() < 0.01, "sheets 2 studs long: {short} below, {half} for voxels {} full", SHEET / 2.0);
		// each layer of a sheet takes its amount again ("walls": down a tall wall's face as in front of full voxels): sheets
		// from 4 to 12 close the layer under their top one
		let tall: Vec<Arc<Part>> = sheets(24.0, 0.0)
			.into_iter()
			.map(|sheet| {
				let mut sheet = (*sheet).clone();
				sheet.size.y = 8.0;
				sheet.cframe.translation.y = 8.0;
				Arc::new(sheet)
			})
			.collect();
		assert_eq!(at(&build(&Scene { parts: tall, ..Default::default() }).unwrap(), Vec3::new(2.0, 2.0, 2.0)), 0.0, "under sheets rising through two layers");
		// "lean": sheets from 8 up to 13, a stud over the layer from 8 to 12, leave the floor 0.417 of the sky in the client
		// (0.70 off the 0.825 the next layer leaves), up to 14 none of it (off 0.65)
		let over = |top: f32| -> f32 {
			let parts = sheets(24.0, 0.0)
				.into_iter()
				.map(|sheet| {
					let mut sheet = (*sheet).clone();
					sheet.size.y = top - 8.0;
					sheet.cframe.translation.y = (top + 8.0) / 2.0;
					Arc::new(sheet)
				})
				.collect();
			below(parts)
		};
		let a_stud_over = over(13.0);
		assert!((a_stud_over - 0.417).abs() < 0.02, "sheets a stud over the layer: {a_stud_over} below, 0.417 in the client");
		assert!(over(14.0) < 0.01, "sheets 2 studs over the layer: {} below", over(14.0));
		assert!((over(11.0) - 0.924).abs() < 0.01, "sheets 3 studs tall: {} below, 0.924 in the client", over(11.0));
	}

	/// Where a wall ends under a roof in one voxel, the larger of what they cover seen from above and the wall's side share fills it
	/// ([`Cover`]): strips of roof over half of every voxel of a layer, beside walls half a stud thick that stand 2 studs into it, leave
	/// 1 - (0.5 + 0.125 x 0.5) of the light, not the half the strips leave times the 0.65 the walls alone do.
	#[test]
	fn a_wall_under_a_roof_does_not_count_on_top_of_it() {
		let mut parts = Vec::new();
		for i in -3..3 {
			let x = 4.0 * i as f32;
			parts.push(Arc::new(block(Vec3::new(x, 10.0, -12.0), Vec3::new(x + 2.0, 10.5, 12.0))));
			parts.push(Arc::new(block(Vec3::new(x + 2.0, 0.0, -12.0), Vec3::new(x + 2.5, 10.0, 12.0))));
		}
		let below = |parts: Vec<Arc<Part>>| at(&build(&Scene { parts, ..Default::default() }).unwrap(), Vec3::new(2.0, 6.0, 2.0));
		let seen = |through: f32| 1.0 - (1.0 - through).powi(4);
		let walls: Vec<Arc<Part>> = parts.iter().skip(1).step_by(2).cloned().collect();
		assert!((below(walls.clone()) - seen(1.0 - SHEET / 2.0)).abs() < 0.01, "the walls alone: {}", below(walls));
		let both = below(parts);
		assert!((both - seen(1.0 - 0.5625)).abs() < 0.01, "under roof and walls: {both}, {} expected, {} one on top of the other", seen(1.0 - 0.5625), seen(0.5 * (1.0 - SHEET / 2.0)));
	}

	/// Roofs that let some light by, one under the other, each take a fixed amount off ([`pass`]): the floor under them in Roblox
	/// Studio (studio-automation, 2026-12-20; OutdoorAmbient alone), from under the middle out past the edge at x = 32.
	#[test]
	fn roofs_in_two_layers_close_the_sky_as_studios_do() {
		let roof = |low: f32, high: f32, through: f32| {
			let mut part = block(Vec3::new(-32.0, low, -32.0), Vec3::new(32.0, high, 32.0));
			part.transparency = through;
			vec![Arc::new(part)]
		};
		let slats = |low: f32| -> Vec<Arc<Part>> { (0..32).map(|k| Arc::new(block(Vec3::new(-32.0 + 2.0 * k as f32, low, -32.0), Vec3::new(-31.0 + 2.0 * k as f32, low + 1.0, 32.0)))).collect() };
		let floor = || Arc::new(block(Vec3::new(-128.0, -1.0, -128.0), Vec3::new(128.0, 0.0, 128.0)));
		for (name, roofs, studio) in [
			("two of Transparency 0.5", [roof(8.0, 9.0, 0.5), roof(12.0, 13.0, 0.5)].concat(), [0.016, 0.137, 0.531, 0.896, 0.979]),
			("two of slats", [slats(8.0), slats(12.0)].concat(), [0.047, 0.164, 0.547, 0.901, 0.979]),
			("one layer of slats", slats(8.0), [0.936, 0.936, 0.956, 0.985, 1.0]),
			("one across a grid line", roof(11.2, 12.2, 0.0), [0.0, 0.059, 0.460, 0.903, 0.978]),
		] {
			let grid = build(&Scene { parts: roofs.into_iter().chain([floor()]).collect(), ..Default::default() }).unwrap();
			for (x, studio) in [0.0f32, 24.0, 28.0, 32.0, 36.0].into_iter().zip(studio) {
				// (as the floor reads it: 6 studs up, between the middles of the voxels beside x; alike along Z)
				let ours = (at(&grid, Vec3::new(x - 2.0, 6.0, 2.0)) + at(&grid, Vec3::new(x + 2.0, 6.0, 2.0))) / 2.0;
				assert!((ours - studio).abs() < 0.05, "under {name} at x {x}: {ours} open, {studio} in Studio");
			}
		}
	}

	/// Two rooms side by side in Roblox Studio (studio-automation, 2026-12-20; OutdoorAmbient alone), open at the front, their walls
	/// 0.5 and 1 stud thick flush under roofs a stud thick: how open the back wall is, 2 studs from the room's outer side wall, and
	/// the middle of the floor. A sheet takes a fixed amount of the light in every layer it stands in: as a share of what enters,
	/// whole only 2 studs under its top, the middles of the back walls were 0.68 / 0.72 / 0.69 / 0.66 and 0.62 / 0.65 / 0.61 / 0.58
	/// open 1, 2.5, 4 and 5.5 studs up, for 0.57 / 0.62 / 0.63 / 0.65 and 0.50 / 0.54 / 0.55 / 0.56.
	///
	/// The pictures hold more than the grid's light: that Studio (0.751.0.7511587) draws the ambient occlusion though the scene
	/// sets AmbientOcclusionIntensity to 0 and it reads back 0. The thin-walled room without its roof, from the same camera, is 0.925
	/// open where the back wall's middle is a stud up and 0.97 above, along the nearer wall's outline; over 66 places r-object is
	/// 0.009 rms off that picture with its own occlusion and 0.051 without. So sixteen of the places read here are ones the roofless
	/// room shows as open as its grid. Over a lattice of 146 such places in sight in the two rooms the light in whole steps
	/// ([`mean_of_eight`]) is 0.005 rms off and 0.011 at most, exact fractions 0.007 and 0.014.
	///
	/// The other eight, the middles of the back walls, get the least light and are darkened in the pictures: 0.545 / 0.612 / 0.624 /
	/// 0.635 and 0.483 / 0.535 / 0.544 / 0.552 there. Here that darkening is taken off: what the roofless room's picture shows at
	/// the same place over its grid's light, 0.945 / 0.973 / 0.972 / 0.972. The right wall's is not recorded, only the left room
	/// stood without its roof: it takes the left wall's, mirrored. Whole steps are 0.001 off on the left and 0.009 at most on the
	/// right, exact fractions 0.012 and 0.015.
	#[test]
	fn the_walls_of_a_room_let_in_as_little_of_the_sky_as_studios() {
		let about = |centre: [f32; 3], size: [f32; 3]| {
			let (centre, half) = (Vec3::from(centre), Vec3::from(size) / 2.0);
			Arc::new(block(centre - half, centre + half))
		};
		let scene = Scene {
			parts: vec![
				about([0.0, -0.5, 0.0], [400.0, 1.0, 400.0]),
				about([-17.25, 4.0, -4.0], [0.5, 8.0, 16.0]),
				about([-6.75, 4.0, -4.0], [0.5, 8.0, 16.0]),
				about([-12.0, 4.0, -12.25], [11.0, 8.0, 0.5]),
				about([-12.0, 8.5, -4.25], [11.0, 1.0, 16.5]),
				about([6.5, 4.0, -4.0], [1.0, 8.0, 16.0]),
				about([17.5, 4.0, -4.0], [1.0, 8.0, 16.0]),
				about([12.0, 4.0, -12.5], [12.0, 8.0, 1.0]),
				about([12.0, 8.5, -4.5], [12.0, 1.0, 17.0]),
			],
			..Default::default()
		};
		let grid = build(&scene).unwrap();
		// (as a surface reads it: 6 studs out, between the voxels' middles)
		let read = |point: Vec3| -> f32 {
			let from = (point - grid.origin) / VOXEL - Vec3::splat(0.5);
			let (low, part) = (from.floor(), from - from.floor());
			(0..8)
				.map(|corner| {
					let step = Vec3::new((corner & 1) as f32, (corner >> 1 & 1) as f32, (corner >> 2 & 1) as f32);
					let share = (Vec3::ONE - step) * (Vec3::ONE - part) + step * part;
					share.element_product() * at(&grid, grid.origin + (low + step + Vec3::splat(0.5)) * VOXEL)
				})
				.sum()
		};
		for (side, wall, floor) in [(-1.0, [0.674, 0.703, 0.716, 0.729], [0.868, 0.662, 0.810, 0.957]), (1.0, [0.610, 0.633, 0.647, 0.660], [0.816, 0.571, 0.755, 0.941])] {
			let wall = [1.5, 2.5, 4.0, 5.5].into_iter().zip(wall).map(|(height, studio)| (Vec3::new(15.0 * side, height, -6.0), studio));
			let floor = [-9.0, -4.0, 0.0, 2.0].into_iter().zip(floor).map(|(z, studio)| (Vec3::new(12.0 * side, 6.0, z), studio));
			// (the middle of the back wall, the occlusion's darkening taken off)
			let middle = if side < 0.0 { [0.577, 0.629, 0.642, 0.653] } else { [0.511, 0.550, 0.560, 0.567] };
			let middle = [1.0, 2.5, 4.0, 5.5].into_iter().zip(middle).map(|(height, studio)| (Vec3::new(12.0 * side, height, -6.0), studio));
			for (point, studio) in wall.chain(floor).chain(middle) {
				let ours = read(point);
				assert!((ours - studio).abs() < 0.01, "6 studs out from the surface, at {point}: {ours} open, {studio} in Studio");
			}
		}
	}

	/// The light-grid fixture's "slant" in a Roblox client (0.747, 2026-12-02): rows of sheets 4 x 24, one in the middle of
	/// each column of voxels, through the layer from 8 to 12 and leaning off upright, leave the floor under them as voxels
	/// filled by the larger of the share of the voxel's side they cover (their height in it, thickness and all, 0.70 of it
	/// as upright) and the share of its cross-section they cover seen from above:
	/// 0.05 thick leaning 30 / 45 / 60 degrees 170 / 159 / 117 of 255 (open 181, upright 161), 0.5 thick 166 / 142 / 81;
	/// both sides alike (-45 as 45). r-object took a turned box by its stud cells' middles alone: 176 at 30 degrees, closed at 60.
	#[test]
	fn a_leaning_sheet_fills_by_its_side_or_from_above() {
		let below = |lean: f32, thick: f32| -> f32 {
			let parts = (-3..3)
				.map(|i| {
					let mut sheet = block(Vec3::new(-thick / 2.0, -2.0, -12.0), Vec3::new(thick / 2.0, 2.0, 12.0));
					sheet.cframe = Affine3A::from_rotation_translation(glam::Quat::from_rotation_z(lean.to_radians()), Vec3::new(4.0 * i as f32 + 2.0, 10.0, 0.0));
					Arc::new(sheet)
				})
				.collect();
			at(&build(&Scene { parts, ..Default::default() }).unwrap(), Vec3::new(2.0, 6.0, 2.0))
		};
		let side = |lean: f32, thick: f32| SHEET * (4.0 * lean.to_radians().cos() + thick * lean.to_radians().sin()) / 4.0;
		let above = |lean: f32, thick: f32| (4.0 * lean.to_radians().sin() + thick * lean.to_radians().cos()) / 4.0;
		for (lean, thick, share) in [(30.0, 0.05, side(30.0, 0.05)), (30.0, 0.5, side(30.0, 0.5)), (45.0, 0.05, above(45.0, 0.05)), (-45.0, 0.5, above(45.0, 0.5)), (60.0, 0.5, above(60.0, 0.5))] {
			let expected = 1.0 - share.powi(4);
			let got = below(lean, thick);
			assert!((got - expected).abs() < 0.01, "sheets {thick} thick leaning {lean}: {got} below, {expected} for voxels {share} full");
		}
	}

	/// The fixture's "slant" under the sun 50 degrees up along -X, seen from far above (past the shadow maps): the floor
	/// under the row of sheets 0.05 thick leaning 10 degrees is as dark as under the upright row (26 and 55 of 255 between
	/// the middle sheets, open 211), where r-object's cells' middles left it in the sun.
	#[test]
	fn a_leaning_sheet_shades_the_sun_as_an_upright_one() {
		let shade = |lean: f32| -> f32 {
			let mut parts: Vec<Arc<Part>> = (-3..3)
				.map(|i| {
					let mut sheet = block(Vec3::new(-0.025, -2.0, -12.0), Vec3::new(0.025, 2.0, 12.0));
					sheet.cframe = Affine3A::from_rotation_translation(glam::Quat::from_rotation_z(lean.to_radians()), Vec3::new(4.0 * i as f32 + 2.0, 10.0, 0.0));
					Arc::new(sheet)
				})
				.collect();
			parts.push(Arc::new(block(Vec3::new(-20.0, -1.0, -20.0), Vec3::new(20.0, 0.0, 20.0))));
			let mut scene = Scene { parts, ..Default::default() };
			(scene.environment.clock_time, scene.environment.geographic_latitude) = (14.667, 23.5);
			sun_read(&build(&scene).unwrap(), Vec3::new(4.0, 6.0, 0.0))
		};
		let (upright, leaning) = (shade(0.0), shade(10.0));
		assert!(upright < 0.3 && leaning < 0.3, "the floor under the rows: upright {upright}, leaning 10 degrees {leaning}");
	}

	/// The light-grid fixture's "shapes" in the engine (0.747), floors under 24 x 4 x 24 parts drawn by SpecialMeshes, 10 studs
	/// up: a Brick at Scale 0.5 across leaves the floor nearly open (the part's box closed it), a Cylinder (along X,
	/// 4 across) leaves it open, a Wedge closes the floor under its high side and not its low one, a Head closes a disc;
	/// a CylinderMesh, standing along Y 24 across, closes most of the floor under its middle and not its box's corners.
	#[test]
	fn special_meshes_fill_the_shapes_they_draw() {
		let special = |mesh_type: u32, size: Vec3, scale: Vec3| {
			let mut part = block(-size / 2.0 + Vec3::new(0.0, 10.0, 0.0), size / 2.0 + Vec3::new(0.0, 10.0, 0.0));
			part.geometry = Geometry::Special { mesh_type, mesh: None, scale, offset: Vec3::ZERO };
			build(&Scene { parts: vec![Arc::new(part)], ..Default::default() }).unwrap()
		};
		let slab = Vec3::new(24.0, 4.0, 24.0);
		assert_eq!(at(&special(mesh_type::BRICK, slab, Vec3::ONE), Vec3::new(2.0, 6.0, 2.0)), 0.0, "a Brick fills its box");
		assert!(at(&special(mesh_type::BRICK, slab, Vec3::new(0.5, 1.0, 0.5)), Vec3::new(2.0, 6.0, 2.0)) > 0.5, "a Brick at Scale 0.5 fills half its part across");
		assert!(at(&special(mesh_type::CYLINDER, slab, Vec3::ONE), Vec3::new(2.0, 6.0, 2.0)) > 0.99, "a Cylinder 4 across along X");
		// a CylinderMesh stands along Y: 24 across, it closes most of the floor under its middle (the Cylinder above, lying
		// along X 4 across, leaves it open) and leaves its box's corners open (below)
		let upright = special(mesh_type::CYLINDER_MESH, slab, Vec3::ONE);
		let under = at(&upright, Vec3::new(2.0, 6.0, 2.0));
		assert!(under < 0.5, "a CylinderMesh 24 across over the floor: {under}");
		let wedge = special(mesh_type::WEDGE, Vec3::new(24.0, 12.0, 24.0), Vec3::ONE);
		assert!(at(&wedge, Vec3::new(2.0, 2.0, 6.0)) < at(&wedge, Vec3::new(2.0, 2.0, -10.0)), "a Wedge rises towards +Z");
		let head = special(mesh_type::HEAD, slab, Vec3::ONE);
		assert_eq!(at(&head, Vec3::new(2.0, 6.0, 2.0)), 0.0, "a Head closes the floor under its middle");
		let block_roof = build(&Scene { parts: vec![Arc::new(block(Vec3::new(-12.0, 8.0, -12.0), Vec3::new(12.0, 12.0, 12.0)))], ..Default::default() }).unwrap();
		let open = |grid: &LightGrid| grid.values.iter().map(|&value| value as u32).sum::<u32>();
		assert!(open(&head) > open(&block_roof), "a Head's disc leaves its box's corners open");
		assert!(open(&upright) > open(&block_roof), "a CylinderMesh leaves its box's corners open");
	}

	/// The grid's sun read as a surface reads it (shaders/shadow.wgsl `light_grid_sun`): trilinear between voxel
	/// centres, 1 outside the grid.
	fn sun_read(grid: &LightGrid, point: Vec3) -> f32 {
		let sun = grid.sun.as_ref().expect("a sun channel");
		let [nx, ny, nz] = grid.dims;
		let u = (point - grid.origin) / VOXEL - Vec3::splat(0.5);
		let base = u.floor();
		let f = u - base;
		let mut total = 0.0;
		for corner in 0..8 {
			let offset = Vec3::new((corner & 1) as f32, ((corner >> 1) & 1) as f32, ((corner >> 2) & 1) as f32);
			let weight = (0..3).map(|axis| if offset[axis] > 0.5 { f[axis] } else { 1.0 - f[axis] }).product::<f32>();
			let v = base + offset;
			let value = if v.min_element() < 0.0 || v.x >= nx as f32 || v.y >= ny as f32 || v.z >= nz as f32 {
				1.0
			} else {
				sun[v.x as usize + nx * (v.y as usize + ny * v.z as usize)] as f32 / 255.0
			};
			total += weight * value;
		}
		total
	}

	/// The sun's light through the grid (render::lightgrid propagate_sun): a 48 x 1 x 48 roof 16 studs up, the sun 46.7
	/// degrees up towards -X (ClockTime 14.667 at the default latitude). The voxels under the roof's middle are in its
	/// shade, those under its edge towards the sun lighter than under the edge away from it, and past that edge the shade
	/// goes on (the light-grid fixture's "roof" at graphics quality 1 in the engine: offset along the sun), where the sky's
	/// visibility is closed under all of it. The channel is there whether the scene draws the shadow maps or not (past
	/// their reach the client shades the sun by it at every level).
	#[test]
	fn the_grid_passes_the_sun_along_its_direction() {
		let roof = block(Vec3::new(-24.0, 16.0, -24.0), Vec3::new(24.0, 17.0, 24.0));
		let mut scene = Scene { parts: vec![Arc::new(roof)], ..Default::default() };
		(scene.environment.clock_time, scene.environment.geographic_latitude) = (14.667, 41.733);
		let with_maps = build(&scene).unwrap().sun.expect("a sun channel with the shadow maps too");
		scene.environment.sun_shadow_maps = false;
		let grid = build(&scene).unwrap();
		assert_eq!(grid.sun.as_ref(), Some(&with_maps), "the same channel without the maps");
		// the voxels of the layer under the roof's (8 to 12)
		let sun = |x: f32| {
			let v = ((Vec3::new(x, 10.0, 2.0) - grid.origin) / VOXEL).floor();
			let [nx, ny, _] = grid.dims;
			grid.sun.as_ref().expect("a sun channel")[v.x as usize + nx * (v.y as usize + ny * v.z as usize)] as f32 / 255.0
		};
		assert_eq!(at(&grid, Vec3::new(14.0, 10.0, 2.0)), 0.0, "the sky closed");
		assert!(sun(0.0) < 0.05, "under the roof's middle: {}", sun(0.0));
		assert!(sun(-22.0) > sun(22.0) + 0.4, "the edge towards the sun lighter: {} against {}", sun(-22.0), sun(22.0));
		assert!(sun(26.0) < 0.5, "past the edge away from the sun, shaded: {}", sun(26.0));
		assert!(sun(-30.0) > 0.99, "past the edge towards the sun, lit: {}", sun(-30.0));
	}

	#[test]
	fn the_grid_only_carries_the_active_light_above_the_horizon() {
		let mut scene = Scene::default();
		scene.environment.environment_diffuse_scale = 1.0;
		for (clock, latitude, above) in [(4.74, 38.0, true), (4.82, 38.0, false), (19.18, 38.0, false), (19.22, 38.0, true), (19.68, -55.9, false), (19.73, -86.9, true)] {
			(scene.environment.clock_time, scene.environment.geographic_latitude) = (clock, latitude);
			assert_eq!(grid_sun(&scene).is_some(), above, "{clock} o'clock, latitude {latitude}");
		}
		scene.environment.clock_time = 19.0;
		scene.environment.environment_diffuse_scale = 0.0;
		assert_eq!(grid_sun(&scene), None);
	}

	/// The Roblox client's voxel sun round occupied voxels (0.747, graphics quality 5, fixtures/quality-levels.luau, the sun
	/// 26 degrees up), read 6 studs along the normal as a surface reads it: a block one layer tall on a floor leaves the
	/// floor beside it in the sun (`sunfield`: 1.00 from 2 studs past it; P23's sweep across the layers 0.73), a block two
	/// layers tall shades it (0.34, 0.47, 0.58 at 2, 4 and 6 studs past it); a 4 x 4 bar 16 studs up casts a shadow that
	/// leaves it nearly level and sinks a stud for every four along X (`sunslice` a1: 0.61 ten studs past the bar at its
	/// height, the sweep 0.85), and under a sun 60 degrees up towards +Z falls straight down, sharp.
	#[test]
	fn a_low_sun_crosses_the_layers() {
		let floor = || block(Vec3::new(-60.0, -1.0, -60.0), Vec3::new(60.0, 0.0, 60.0));
		let low = |parts: Vec<Part>| {
			let mut scene = Scene { parts: parts.into_iter().map(Arc::new).collect(), ..Default::default() };
			(scene.environment.clock_time, scene.environment.geographic_latitude) = (16.2, 38.0);
			scene
		};
		let scene = low(vec![floor(), block(Vec3::new(8.0, 0.0, 8.0), Vec3::new(12.0, 4.0, 12.0)), block(Vec3::new(-24.0, 0.0, -24.0), Vec3::new(-16.0, 8.0, -16.0))]);
		let sun = grid_sun(&scene).unwrap();
		assert!(sun.x.abs() > sun.y, "the sun is low: {sun}");
		let grid = build(&scene).unwrap();
		// along the sun's bearing from each block's far side, the floor read 6 studs up
		let bearing = Vec3::new(-sun.x, 0.0, -sun.z).normalize();
		let past = |middle: Vec3, half: f32, distance: f32| sun_read(&grid, middle + bearing * (half * (bearing.x.abs() + bearing.z.abs()) + distance) + Vec3::Y * 6.0);
		for distance in [2.0, 4.0, 8.0] {
			let beside = past(Vec3::new(10.0, 0.0, 10.0), 2.0, distance);
			assert!(beside > 0.98, "a block one layer tall, {distance} studs past it: {beside}");
		}
		let (two, six) = (past(Vec3::new(-20.0, 0.0, -20.0), 4.0, 2.0), past(Vec3::new(-20.0, 0.0, -20.0), 4.0, 6.0));
		assert!(two > 0.2 && two < 0.45 && six > two + 0.15 && six < 0.75, "a block two layers tall: {two} 2 studs past, {six} 6");
		// the bar: x 0 to 4, 16 to 20 up, 32 studs along Z
		let scene = low(vec![floor(), block(Vec3::new(0.0, 16.0, -16.0), Vec3::new(4.0, 20.0, 16.0))]);
		let grid = build(&scene).unwrap();
		let level = sun_read(&grid, Vec3::new(14.0, 18.0, 0.0));
		assert!(level > 0.5 && level < 0.7, "ten studs past the bar at its height: {level}");
		let mut scene = scene;
		(scene.environment.clock_time, scene.environment.geographic_latitude) = (12.0, 53.5);
		let grid = build(&scene).unwrap();
		let (under, beside) = (sun_read(&grid, Vec3::new(2.0, 8.0, 0.0)), sun_read(&grid, Vec3::new(6.0, 8.0, 0.0)));
		assert!(under < 0.1 && beside > 0.95, "the sun 60 degrees up: under the bar {under}, a stud past its side {beside}");
	}

	/// What fills a voxel comes off the sun's light as a fixed amount, as off the sky's: two roofs that let half of it by each,
	/// one under the other, let none by, where a share of a share left a quarter. One alone lets its half by.
	#[test]
	fn two_half_open_roofs_let_no_sun_by() {
		let roof = |bottom: f32| {
			let mut roof = block(Vec3::new(-32.0, bottom, -32.0), Vec3::new(32.0, bottom + 4.0, 32.0));
			roof.transparency = 0.5;
			roof
		};
		let under = |roofs: Vec<Part>| {
			// the floor takes the grid down past the voxel that is read; without one it ends two voxels under the lowest roof
			let floor = block(Vec3::new(-32.0, -1.0, -32.0), Vec3::new(32.0, 0.0, 32.0));
			let mut scene = Scene { parts: roofs.into_iter().chain([floor]).map(Arc::new).collect(), ..Default::default() };
			(scene.environment.clock_time, scene.environment.geographic_latitude) = (12.0, 23.5);
			assert!(grid_sun(&scene).unwrap().y > 0.99, "the sun overhead");
			sun_read(&build(&scene).unwrap(), Vec3::new(2.0, 10.0, 2.0))
		};
		let (one, two) = (under(vec![roof(24.0)]), under(vec![roof(24.0), roof(16.0)]));
		assert!((one - 0.5).abs() < 0.02, "one roof: {one}");
		assert!(two < 0.02, "two roofs: {two}");
	}

	/// The sun's light goes from voxel to voxel in whole bytes, rounded up ([`whole_byte`]): behind a closed voxel, half of it from
	/// the voxel before and half from the open one above, the shade halves at each step and is gone after eight (the exact halves
	/// would leave it a byte darker from the third voxel on).
	#[test]
	fn the_sun_passes_in_bytes_rounded_up() {
		let mut transmission = [1.0f32; 10];
		transmission[9] = 0.0;
		let mut values = propagate_sun(&transmission, [10, 1, 1], Vec3::new(1.0, 1.0, 0.0).normalize(), None);
		values.reverse();
		assert_eq!(values, [255, 128, 192, 224, 240, 248, 252, 254, 255, 255]);
	}

	/// An upright sheet covers the sun by the share of a voxel's height it stands in ([`LocalFiller::box_share`]; `sunfield`, `sunslice`: walls
	/// 8 x 8 and 0.2, 1 and 2 thick on a floor shade the faces turned from the sun behind them alike, 0.19 / 0.29 / 0.41 /
	/// 0.59 of the light without the grid 1 / 3 / 5 / 7 studs up): 6 studs behind a 0.2-stud sheet 0.31 / 0.53 of the
	/// sun 5 / 7 studs up, with the sky's two thirds in its top voxel 0.47 / 0.67. The sky's visibility keeps its two
	/// thirds (an_upright_sheet_fills_part_of_its_voxels).
	#[test]
	fn an_upright_sheet_takes_the_sun_whole_where_its_top_stands() {
		let mut scene = Scene { parts: vec![Arc::new(block(Vec3::new(-60.0, -1.0, -60.0), Vec3::new(60.0, 0.0, 60.0))), Arc::new(block(Vec3::new(1.9, 0.0, -12.0), Vec3::new(2.1, 8.0, 12.0)))], ..Default::default() };
		(scene.environment.clock_time, scene.environment.geographic_latitude) = (16.2, 38.0);
		let grid = build(&scene).unwrap();
		let behind = |height: f32| sun_read(&grid, Vec3::new(8.1, height, 0.0));
		assert!(behind(5.0) < 0.36 && behind(7.0) < 0.6, "behind the sheet 5 and 7 studs up: {} {}", behind(5.0), behind(7.0));
		assert!(behind(1.0) < behind(5.0) && behind(5.0) < behind(7.0));
	}

	/// What a voxel takes off a sun overhead ([`SunCover`]): pieces in one voxel each, 16 studs over a floor, whose light 6 studs up is the
	/// voxel's (studio-automation ro-surf-1223/suncover, Roblox 0.751, in 255ths, each read within 3): what a part covers seen from above,
	/// whatever its height, the parts added up.
	#[test]
	fn a_voxel_takes_off_an_overhead_sun_what_its_parts_cover_from_above() {
		/// A piece's lowest and highest corner
		type Piece = ([f32; 3], [f32; 3]);
		let wall = |x: f32, height: f32, thick: f32| ([x - thick / 2.0, 0.0, -8.0], [x + thick / 2.0, height, 8.0]);
		let roof = |from: f32, to: f32, y: f32| ([from, y, -8.0], [to, y + 0.5, 8.0]);
		let across = ([0.0, 0.0, 1.75], [4.0, 4.0, 2.25]);
		let corner = [([0.0, 2.0, 0.0], [2.0, 2.5, 2.0]), ([1.75, 0.0, 0.0], [2.25, 2.0, 2.0]), ([0.0, 0.0, 1.75], [2.0, 2.0, 2.25])];
		let recorded: [(&str, Vec<Piece>, f32); 14] = [
			("a wall 1 tall", vec![wall(2.0, 1.0, 0.5)], 30.9),
			("2 tall", vec![wall(2.0, 2.0, 0.5)], 30.4),
			("4 tall", vec![wall(2.0, 4.0, 0.5)], 31.4),
			("0.2 thick", vec![wall(2.0, 4.0, 0.2)], 11.7),
			("2 thick", vec![wall(2.0, 4.0, 2.0)], 126.8),
			("on the voxels' border", vec![wall(0.0, 4.0, 0.5)], 14.8),
			("two walls", vec![wall(1.0, 4.0, 0.5), wall(3.0, 4.0, 0.5)], 61.2),
			("crossed walls", vec![wall(2.0, 4.0, 0.5), across], 61.6),
			("half a roof", vec![roof(0.0, 2.0, 2.0)], 126.4),
			("and a wall at its edge", vec![roof(0.0, 2.0, 2.0), wall(2.0, 2.0, 0.5)], 157.1),
			("and a wall under it", vec![roof(0.0, 2.0, 2.0), wall(1.0, 2.0, 0.5)], 156.9),
			("two half roofs, one over the other", vec![roof(0.0, 2.0, 1.0), roof(0.0, 2.0, 3.0)], 252.6),
			("a room's corner", corner.to_vec(), 92.6),
			("a block 1 tall", vec![([0.0, 0.0, -8.0], [4.0, 1.0, 8.0])], 253.8),
		];
		for (name, pieces, taken) in recorded {
			let mut parts = vec![Arc::new(block(Vec3::new(-32.0, -1.0, -32.0), Vec3::new(32.0, 0.0, 32.0)))];
			parts.extend(pieces.into_iter().map(|(low, high)| Arc::new(block(Vec3::from(low) + Vec3::Y * 16.0, Vec3::from(high) + Vec3::Y * 16.0))));
			let mut scene = Scene { parts, ..Default::default() };
			(scene.environment.clock_time, scene.environment.geographic_latitude) = (12.0, 23.5);
			let got = 255.0 * (1.0 - sun_read(&build(&scene).unwrap(), Vec3::new(2.0, 6.0, 2.0)));
			assert!((got - taken).abs() < 3.0, "{name}: takes {got} of 255, {taken} in the recording");
		}
	}

	/// The sun's light under a roof half a stud thick over whole voxels, under four slanted suns (studio-automation ro-surf-1223/suncover,
	/// Roblox 0.751, in 255ths): in the middle what comes from above alone, in the voxels under its edge towards the sun what comes through
	/// one side too ([`sun_shares`]), and in the next what the roof's voxel lets by sideways, which is less the higher the sun stands
	/// ([`SunCover`]): one share per voxel closed it to every sun.
	#[test]
	fn a_roofs_edge_lets_a_slanted_sun_by_as_recorded() {
		let mut scene = Scene { parts: vec![Arc::new(block(Vec3::new(-64.0, -1.0, -64.0), Vec3::new(64.0, 0.0, 64.0))), Arc::new(block(Vec3::new(-24.0, 6.0, -24.0), Vec3::new(24.0, 6.5, 24.0)))], ..Default::default() };
		// ClockTime, latitude; the middle, the first and the second voxel from the edge along X, the first along Z
		for (clock, latitude, recorded) in [(15.5, 38.0, [88.2, 231.2, 115.5, 118.5]), (16.2, 38.0, [60.4, 236.3, 118.8, 90.1]), (13.2, 48.0, [166.5, 201.6, 166.9, 221.6]), (14.6, 50.0, [115.4, 197.0, 115.5, 176.4])] {
			(scene.environment.clock_time, scene.environment.geographic_latitude) = (clock, latitude);
			let grid = build(&scene).unwrap();
			let light = |x: f32, z: f32| 255.0 * sun_read(&grid, Vec3::new(x, 6.0, z));
			for (light, recorded) in [light(2.0, 2.0), light(-22.0, 2.0), light(-18.0, 2.0), light(2.0, 22.0)].into_iter().zip(recorded) {
				assert!((light - recorded).abs() < 3.0, "{clock} o'clock: {light} of 255, {recorded} in the recording");
			}
		}
	}

	/// What each side of a voxel is covered by: a wall across two voxels covers each by half its thickness' share, two walls in one voxel no
	/// more than its whole side, a half-transparent block half.
	#[test]
	fn the_covers_of_a_voxels_sides_stop_at_the_whole_side() {
		let sides = |parts: &[Part]| {
			let fillers: Vec<Filler> = parts.iter().map(|part| Filler::new(part, Fill::Box)).collect();
			SunCover::new(&fillers, Vec3::ZERO, [2, 1, 1]).sides
		};
		let wall = |x: f32| block(Vec3::new(x - 0.25, 0.0, 0.0), Vec3::new(x + 0.25, 4.0, 4.0));
		assert_eq!(sides(&[wall(4.0)]), [[127, 15, 15], [127, 15, 15]]);
		assert_eq!(sides(&[wall(1.0), wall(3.0)]), [[255, 62, 62], [0; 3]]);
		let mut glass = block(Vec3::ZERO, Vec3::new(4.0, 2.0, 4.0));
		glass.transparency = 0.5;
		assert_eq!(sides(&[glass]), [[63, 127, 63], [0; 3]]);
	}

	/// The light entering a layer, a voxel at a time, from the entering light and the transmission of the one above it.
	fn plain_layer(entering: &[u8], layer: &[f32], [nx, _, nz]: [usize; 3]) -> Vec<u8> {
		let at = |x: isize, z: isize| if x < 0 || z < 0 || x >= nx as isize || z >= nz as isize { OPEN } else { pass(entering[x as usize + nx * z as usize], layer[x as usize + nx * z as usize]) };
		let entering = |x: isize, z: isize| mean_of_eight([at(x - 1, z - 1), at(x - 1, z), at(x - 1, z + 1), at(x, z - 1), at(x, z + 1), at(x + 1, z - 1), at(x + 1, z), at(x + 1, z + 1)]);
		(0..nx * nz).map(|voxel| entering((voxel % nx) as isize, (voxel / nx) as isize)).collect()
	}

	/// The corners are paired with corners and the sides with sides; each half is rounded up, never the whole.
	#[test]
	fn the_mean_of_eight_rounds_every_half_up() {
		assert_eq!(mean_of_eight([OPEN; 8]), OPEN);
		assert_eq!(mean_of_eight([0; 8]), 0);
		assert_eq!(mean_of_eight([1, 0, 0, 0, 0, 0, 0, 0]), 1);
		assert_eq!(mean_of_eight([OPEN, 0, 0, 0, 0, 0, 0, 0]), 32);
		// (corners 13 and 15, 14; sides 12 and 15, 14)
		assert_eq!(mean_of_eight([10, 11, 12, 13, 14, 15, 16, 17]), 14);
		// a wall is as light on each of its four sides: three neighbours beside it, two and three further out
		for [near, own, far] in [[0, 20, 21], [0, 63, 203], [0, 120, 125], [0, 248, 253]] {
			let along_x = mean_of_eight([near, near, near, own, own, far, far, far]);
			assert_eq!(along_x, mean_of_eight([far, far, far, own, own, near, near, near]));
			assert_eq!(along_x, mean_of_eight([near, own, far, near, far, near, own, far]));
			assert_eq!(along_x, mean_of_eight([far, own, near, far, near, far, own, near]));
		}
	}

	/// A wall 300 studs high and 400 wide in the open, its face away from the chunks' sides: the light 6 studs before it,
	/// 40 to 88 studs to each side of its middle, read between voxels as the shader does. Recorded under OutdoorAmbient alone (studio-automation sim-84ee404,
	/// ro-issues-1224/wall back-900, two takes alike) 900 frames after the wall was made. At 90 frames, as the scene board has it
	/// (shapes/block-huge), the light still changes, by up to 15 of 255: the heights read there were up to 0.021 too light.
	#[test]
	fn a_high_wall_stays_as_light_as_recorded() {
		let dims = [100, 64, 24];
		let [nx, ny, nz] = dims;
		let transmission: Vec<f32> = (0..nx * ny * nz).map(|voxel| if voxel / nx % nz < 4 { 0.0 } else { 1.0 }).collect();
		let values = propagate(&transmission, dims, &ChunkFloors::none(ny), None);
		for (height, recorded) in [(110.0, 0.994), (80.0, 0.937), (50.0, 0.886), (20.0, 0.840), (-20.0, 0.797), (-50.0, 0.781), (-80.0, 0.760), (-110.0, 0.749)] {
			// (the top voxel is that under y = 128, the second voxel out has its middle 6 studs before the wall)
			let above = (height + 128.0) / VOXEL - 0.5;
			let light = |layer: usize| f32::from(values[nx / 2 + nx * (layer + ny * 5)]) / 255.0;
			let read = light(above as usize) + (light(above as usize + 1) - light(above as usize)) * above.fract();
			assert!((read - recorded).abs() < 0.018, "{read} at {height}, recorded {recorded}");
		}
	}

	#[test]
	fn separated_sky_changes_stop_at_an_opaque_layer() {
		// Move light on both sides of word boundaries and at the two grid edges.
		let dims = [193, 24, 49];
		let [nx, ny, nz] = dims;
		let plane = nx * nz;
		let floors = chunk_floors(Vec3::ZERO, dims, dims[1]);
		let mut transmission = vec![1.0; plane * ny];
		transmission[plane * 18..plane * 19].fill(0.0);
		let mut entering = vec![0; plane * ny];
		let mut values = propagate(&transmission, dims, &floors, Some(&mut entering));
		let changed = [(64, 21, 0), (0, 23, 0), (63, 23, 7), (127, 23, 33), (192, 23, 48)];
		let through = changed.map(|(x, y, z)| (x + nx * z + plane * y) as u32);
		for fraction in [0.0, 0.999_99, 1.0] {
			for &v in &through {
				transmission[v as usize] = fraction;
			}
			let mut reference = entering.clone();
			let mut bytes = values.clone();
			let mut previous = Changes { overall: Change::NONE, patches: None };
			update_sky_rectangle(&through, &mut reference, &transmission, &mut bytes, dims, &floors, &mut previous);
			let mut change = Changes { overall: Change::NONE, patches: None };
			let visited = update_sky(&through, &mut entering, &transmission, &mut values, dims, &floors, &mut change);
			assert_eq!(change.overall, previous.overall);
			assert_eq!(values, bytes);
			assert_eq!(entering, reference);
			assert!(visited < plane, "{visited} cells visited for five isolated changes");
		}
	}

	#[test]
	fn resident_grid_matches_fresh_after_edits() {
		let mut scene = Scene::default();
		let mut seed = 0x7124_a3b5u32;
		let mut random = || {
			seed ^= seed << 13;
			seed ^= seed >> 17;
			seed ^= seed << 5;
			seed
		};
		let special = |mesh_type| Geometry::Special { mesh_type, mesh: None, scale: Vec3::ONE, offset: Vec3::ZERO };
		let kinds = [
			Geometry::Block,
			Geometry::Ball,
			Geometry::Cylinder,
			Geometry::Wedge,
			Geometry::CornerWedge,
			special(mesh_type::HEAD),
			special(mesh_type::SPHERE),
		];
		let floor = block(Vec3::new(-24.0, -1.0, -24.0), Vec3::new(24.0, 0.0, 24.0));
		let pillar = block(Vec3::new(-1.0, 0.0, -1.0), Vec3::new(1.0, 36.0, 1.0));
		scene.parts.extend([Arc::new(floor), Arc::new(pillar)]);
		for i in 0..28 {
			let mut part = block(Vec3::ZERO, Vec3::new(8.0, 12.0, 8.0));
			part.geometry = kinds[i % kinds.len()].clone();
			if i == 7 || i == 14 {
				part.size.x = 0.25;
				if i == 14 {
					part.cframe.matrix3 = glam::Mat3A::from_rotation_z(0.25);
				}
			}
			part.transparency = (random() % 100) as f32 * 0.01;
			scene.parts.push(Arc::new(part));
		}
		let day = Some(Vec3::new(0.31, 0.73, -0.5).normalize());
		let mut grid = build_from(&scene, None, true, day).unwrap();
		grid.check(&scene, day, None);
		let mut sun = day;
		// (whole, then cut to a view's box whose side runs through the parts, then to another, then to one under the parts,
		// the sun kept above it)
		let boxes = [
			None,
			Some(LightBox::at(Vec3::new(512.0, 128.0, 0.0), Vec3::new(512.0, 128.0, 0.0))),
			Some(LightBox::at(Vec3::new(-512.0, 0.0, 512.0), Vec3::ZERO)),
			Some(LightBox::at(Vec3::new(0.0, -128.0, 0.0), Vec3::ZERO)),
		];
		for step in 0..600 {
			let light_box = boxes[step / 150];
			let pos = 2 + random() as usize % (scene.parts.len() - 2);
			match step % 15 {
				0..=2 => {
					let part = Arc::make_mut(&mut scene.parts[pos]);
					part.cframe.translation.x = (random() % 51) as f32 * 0.25 - 6.0;
					part.cframe.matrix3 = glam::Mat3A::from_rotation_y(step as f32 * 0.13);
				}
				3 => {
					Arc::make_mut(&mut scene.parts[pos]).size.y = (random() % 22) as f32 + 0.125;
				}
				4 | 5 => {
					Arc::make_mut(&mut scene.parts[pos]).transparency = if step % 15 == 4 { 1.0 } else { 0.33 };
				}
				6 => {
					let part = Arc::make_mut(&mut scene.parts[pos]);
					part.cast_shadow = !part.cast_shadow;
				}
				7 => {
					scene.parts.insert(pos, Arc::new(block(Vec3::ZERO, Vec3::splat(4.0))));
				}
				8 => {
					scene.parts.swap(2, pos);
				}
				9 => {
					scene.parts.remove(pos);
				}
				10 | 11 => {
					Arc::make_mut(&mut scene.parts[1]).cframe.translation.x = if step % 15 == 10 { 39.0 } else { 0.0 };
				}
				12 => sun = None,
				13 => sun = Some(Vec3::new(-0.2, 0.15, 0.45).normalize()),
				_ => sun = day,
			}
			let mut patches = Patches::default();
			let before = (grid.origin, grid.dims, grid.sky_layers);
			grid = build_live(&scene, Some(grid), sun, light_box, &mut patches).unwrap();
			if matches!(step % 15, 7..=9) && before == (grid.origin, grid.dims, grid.sky_layers) {
				assert_ne!(grid.change, Change::Anew, "a count or order change rebuilt the grid");
			}
			grid.check(&scene, sun, light_box);
		}
	}

	#[test]
	fn resident_grid_texture_survives_another_scene_and_a_quiet_clip() {
		use crate::render::{gpu::Gpu, reuse::Reuse, resident_grid};
		let gpu = Gpu::new().expect("GPU or software adapter");
		let reuse = Reuse::default();
		let mut scene = Scene::default();
		let floor = block(Vec3::new(-100.0, -1.0, -12.0), Vec3::new(100.0, 0.0, 12.0));
		let roof = block(Vec3::new(-86.0, 12.0, -6.0), Vec3::new(-78.0, 16.0, 6.0));
		let mut other = Scene::default();
		other.parts.push(Arc::new(roof.clone()));
		scene.parts.extend([Arc::new(floor), Arc::new(roof.clone())]);
		let sun = Some(Vec3::new(0.5, 0.8, 0.1).normalize());
		let mut live = None;
		let mut previous: Option<(Arc<crate::render::prepared::PreparedGrid>, Vec<u8>)> = None;
		for step in 0..8 {
			match step {
				1 => {
					let lease = reuse.lease(&gpu);
					let _other = resident_grid(&gpu, &lease, &other, None, None, None).unwrap();
					if std::env::var_os("R_OBJECT_TEST_GRID_EXPIRY").is_some() {
						std::thread::sleep(std::time::Duration::from_secs(31));
					}
				}
				2 => scene.parts.push(Arc::new(roof.clone())),
				3 => Arc::make_mut(&mut scene.parts[2]).cframe.translation.x += 164.0,
				4 => {
					Arc::make_mut(&mut scene.parts[1]).transparency = 0.5;
					Arc::make_mut(&mut scene.parts[2]).transparency = 0.25;
				}
				5 => scene.parts.swap(1, 2),
				6 => {
					scene.parts.remove(1);
				}
				_ => {}
			}
			let sun = if step == 7 { None } else { sun };
			let lease = reuse.lease(&gpu);
			let next = resident_grid(&gpu, &lease, &scene, sun, None, live).unwrap();
			let fresh = resident_grid(&gpu, &lease, &scene, sun, None, None).unwrap();
			let read = crate::render::reuse::read_grid;
			let actual = read(&gpu, &next.drawn.texture);
			assert_eq!(actual, read(&gpu, &fresh.drawn.texture));
			if let Some((old, bytes)) = previous.take() {
				assert_eq!(read(&gpu, &old.texture), bytes);
				if step == 1 {
					assert!(Arc::ptr_eq(&old, &next.drawn));
				}
			}
			previous = Some((next.drawn.clone(), actual));
			live = Some(next);
		}
	}

	#[test]
	fn updates_match_a_grid_built_anew() {
		let mut seed = 99u32;
		let mut random = move || {
			seed ^= seed << 13;
			seed ^= seed >> 17;
			seed ^= seed << 5;
			seed as f32 / u32::MAX as f32
		};
		// a floor and a tall pillar fix the grid's frame; blocks (some turned, some see-through),
		// balls, cylinders and wedges over it share voxels whole and in part
		let mut parts = vec![block(Vec3::new(-64.0, -1.0, -64.0), Vec3::new(64.0, 0.0, 64.0)), block(Vec3::new(-2.0, 0.0, -2.0), Vec3::new(2.0, 60.0, 2.0))];
		for index in 0..60 {
			let position = Vec3::new(random() * 100.0 - 50.0, random() * 40.0, random() * 100.0 - 50.0);
			let size = Vec3::new(0.5 + random() * 9.0, 0.5 + random() * 5.0, 0.5 + random() * 9.0);
			let mut part = block(position, position + size);
			part.geometry = [Geometry::Block, Geometry::Ball, Geometry::Cylinder, Geometry::Wedge, Geometry::Block][index % 5].clone();
			if index % 3 == 0 {
				part.cframe = Affine3A::from_rotation_translation(glam::Quat::from_rotation_y(random() * 6.0), part.cframe.translation.into());
			}
			if index % 4 == 0 {
				part.transparency = 0.5;
			}
			parts.push(part);
		}
		let mut scene = Scene { parts: parts.into_iter().map(Arc::new).collect(), ..Default::default() };
		let mut state = build_from(&scene, None, true, grid_sun(&scene)).unwrap();
		let mut updated = 0;
		for step in 0..40 {
			// limbs swinging: a few parts move a little, turn, fade or stop filling (CastShadow)
			for index in [2 + step % 7, 9, 20 + step % 11, 33] {
				let part = Arc::make_mut(&mut scene.parts[index]);
				part.cframe.translation += glam::Vec3A::new(random() * 3.0 - 1.5, random() * 2.0 - 1.0, random() * 3.0 - 1.5);
				if step % 3 == 0 {
					part.cframe.matrix3 = glam::Mat3A::from_rotation_y(random() * 6.0) * part.cframe.matrix3;
				}
				if step % 5 == 0 {
					part.transparency = random();
				}
			}
			if step % 10 == 9 {
				let part = Arc::make_mut(&mut scene.parts[40]);
				part.cast_shadow = !part.cast_shadow;
			}
			let expected = build(&scene).unwrap();
			let fillers = filler_count(&scene);
			let previous = Some(state).filter(|state| state.fillers() == fillers);
			updated += usize::from(previous.as_ref().is_some_and(|previous| previous.origin == expected.origin && previous.dims == expected.dims));
			state = build_from(&scene, previous, true, grid_sun(&scene)).unwrap();
			assert_eq!((state.origin, state.dims), (expected.origin, expected.dims), "step {step}");
			assert!(state.values == expected.values, "step {step}: {} voxels differ", state.values.iter().zip(&expected.values).filter(|(a, b)| a != b).count());
		}
		assert!(updated >= 15, "only {updated} steps updated a kept grid");
	}

	/// Parts of every kind the grid fills, moved, turned, resized, faded, parked on top of one another, taken
	/// out and put back at random: each grid updated from the one before is the grid built anew, voxel for
	/// voxel, the sky's light and the sun's.
	#[test]
	fn random_moves_removals_and_overlaps_update_to_the_grid_built_anew() {
		let mut random = random_shares(0x2b5f_91c3);
		let kinds = [Geometry::Block, Geometry::Ball, Geometry::Cylinder, Geometry::Wedge, Geometry::CornerWedge];
		// a floor and a tall pillar fix the grid's frame
		let mut parts = vec![block(Vec3::new(-72.0, -1.0, -72.0), Vec3::new(72.0, 0.0, 72.0)), block(Vec3::new(-2.0, 0.0, -2.0), Vec3::new(2.0, 68.0, 2.0))];
		for index in 0..90 {
			let position = Vec3::new(random() * 110.0 - 55.0, random() * 44.0, random() * 110.0 - 55.0);
			// (some big enough to hold whole voxels, some thin upright sheets)
			let size = match index % 6 {
				0 => Vec3::new(10.0 + random() * 14.0, 10.0 + random() * 14.0, 10.0 + random() * 14.0),
				1 => Vec3::new(0.5, 4.0 + random() * 8.0, 4.0 + random() * 12.0),
				_ => Vec3::new(0.5 + random() * 9.0, 0.5 + random() * 5.0, 0.5 + random() * 9.0),
			};
			let mut part = block(position, position + size);
			part.geometry = if index % 6 == 1 { Geometry::Block } else { kinds[index % kinds.len()].clone() };
			if index % 3 == 0 {
				part.cframe = Affine3A::from_rotation_translation(glam::Quat::from_euler(glam::EulerRot::YXZ, random() * 6.0, random() * 2.0 - 1.0, 0.0), part.cframe.translation.into());
			}
			if index % 4 == 0 {
				part.transparency = 0.25 + random() * 0.5;
			}
			parts.push(part);
		}
		let count = parts.len();
		let mut scene = Scene { parts: parts.into_iter().map(Arc::new).collect(), ..Default::default() };
		(scene.environment.clock_time, scene.environment.geographic_latitude) = (15.0, 30.0);
		let sun = grid_sun(&scene);
		assert!(sun.is_some(), "the sun is up");
		let mut state = build_from(&scene, None, true, sun).unwrap();
		let before = UPDATES.load(std::sync::atomic::Ordering::Relaxed);
		let (mut kept, mut changed_steps) = (0, 0);
		for step in 0..60 {
			let moved = 1 + (random() * 5.0) as usize;
			for _ in 0..moved {
				let index = 2 + (random() * (count - 2) as f32) as usize % (count - 2);
				let other = 2 + (random() * (count - 2) as f32) as usize % (count - 2);
				let onto = scene.parts[other].cframe.translation;
				let part = Arc::make_mut(&mut scene.parts[index]);
				match (random() * 7.0) as u32 {
					// a small move, a far one, onto another part, a turn, another size, a fade
					0 | 1 => part.cframe.translation += glam::Vec3A::new(random() * 4.0 - 2.0, random() * 3.0 - 1.5, random() * 4.0 - 2.0),
					2 => part.cframe.translation = glam::Vec3A::new(random() * 110.0 - 55.0, random() * 44.0, random() * 110.0 - 55.0),
					3 => part.cframe.translation = onto + glam::Vec3A::new(random() - 0.5, random() - 0.5, random() - 0.5),
					4 => part.cframe.matrix3 = glam::Mat3A::from_quat(glam::Quat::from_euler(glam::EulerRot::YXZ, random() * 6.0, random() * 2.0 - 1.0, random() - 0.5)) * part.cframe.matrix3,
					5 => part.size = (part.size * (0.6 + random() * 0.9)).max(Vec3::splat(0.3)),
					_ => part.transparency = (random() * 1.2 - 0.1).clamp(0.0, 0.95),
				}
			}
			// taken out and put back: as many fillers stay only while its place is kept by leaving the grid whole
			if step % 9 == 4 {
				let part = Arc::make_mut(&mut scene.parts[10 + step % 30]);
				part.cast_shadow = !part.cast_shadow;
			}
			let anew = build_from(&scene, None, false, sun).unwrap();
			let fillers = filler_count(&scene);
			let (values_before, sun_before) = (state.values.clone(), state.sun.clone());
			let previous = Some(state).filter(|state| state.fillers() == fillers && state.origin == anew.origin && state.dims == anew.dims);
			kept += usize::from(previous.is_some());
			let updating = previous.is_some();
			state = build_from(&scene, previous, true, sun).unwrap();
			assert_eq!((state.origin, state.dims), (anew.origin, anew.dims), "step {step}");
			assert!(state.values == anew.values, "step {step}: the sky's light differs in {} voxels", state.values.iter().zip(&anew.values).filter(|(a, b)| a != b).count());
			assert!(state.sun == anew.sun, "step {step}: the sun's light differs");
			// every voxel whose values changed lies in the change it reports
			if updating {
				changed_steps += usize::from(!state.change.none());
				within(&state, &values_before, sun_before.as_deref(), step);
			}
			// and what it keeps for the next update is what a grid built anew keeps
			let whole = build_from(&scene, None, true, sun).unwrap();
			let (kept_detail, whole_detail) = (state.detail.as_ref().unwrap(), whole.detail.as_ref().unwrap());
			assert!(kept_detail.transmission.iter().map(|value| value.to_bits()).eq(whole_detail.transmission.iter().map(|value| value.to_bits())), "step {step}: the kept transmissions differ");
			assert!(kept_detail.entering == whole_detail.entering, "step {step}: the kept entering light differs");
			assert!(kept_detail.filled == whole_detail.filled, "step {step}: the kept voxel lists differ");
			let (kept_sun, whole_sun) = (kept_detail.sun.as_ref().unwrap(), whole_detail.sun.as_ref().unwrap());
			assert!(kept_sun.light.iter().map(|value| value.to_bits()).eq(whole_sun.light.iter().map(|value| value.to_bits())), "step {step}: the kept sun light differs");
			assert!(kept_sun.transmission.iter().map(|value| value.to_bits()).eq(whole_sun.transmission.iter().map(|value| value.to_bits())), "step {step}: the sun's kept transmissions differ");
			assert!(kept_sun.cover.sides == whole_sun.cover.sides, "step {step}: the sun's kept covers differ");
			assert!(kept_sun.cover.filled == whole_sun.cover.filled, "step {step}: the kept voxel lists for the sun differ");
		}
		let updates = UPDATES.load(std::sync::atomic::Ordering::Relaxed) - before;
		assert!(kept >= 40 && updates >= 30, "{kept} steps had a grid to update, {updates} updates ran");
		assert!(changed_steps >= 20, "only {changed_steps} updates changed a voxel");
	}

	/// Every voxel whose sky or sun value differs from the grid's before an update lies in the change it reports.
	fn within(state: &GridState, values: &[u8], sun: Option<&[u8]>, step: usize) {
		let [nx, ny, _] = state.dims;
		let differs = |index: usize| values[index] != state.values[index] || sun.zip(state.sun.as_deref()).is_some_and(|(before, now)| before[index] != now[index]) || sun.is_some() != state.sun.is_some();
		for index in (0..values.len()).filter(|&index| differs(index)) {
			let (x, y, z) = (index % nx, index / nx % ny, index / (nx * ny));
			match state.change {
				Change::Anew => {}
				Change::Within { min, max } => assert!((0..3).all(|axis| (min[axis]..max[axis]).contains(&[x, y, z][axis])), "step {step}: voxel {:?} changed outside {:?}..{:?}", [x, y, z], min, max),
			}
		}
	}

	/// The sun's light propagated again where transmissions changed ([`propagate_sun_again`]) is the light propagated
	/// anew, bit for bit, under suns from every side, whatever changed: a voxel, many, none, a transmission set to what
	/// it was.
	#[test]
	fn the_sun_propagated_again_is_the_sun_propagated_anew() {
		let mut random = random_shares(0x9e37_79b9);
		let dims = [9, 6, 7];
		let count = dims[0] * dims[1] * dims[2];
		let mut transmission: Vec<f32> = (0..count).map(|_| if random() < 0.6 { 1.0 } else { random() }).collect();
		let suns = [Vec3::new(0.4, 0.8, 0.3), Vec3::new(-0.5, 0.7, 0.2), Vec3::new(0.3, 0.9, -0.6), Vec3::new(-0.2, 0.5, -0.8), Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.6, -0.3, 0.1)];
		for (round, sun) in suns.into_iter().enumerate() {
			let sun = sun.normalize();
			let mut light = vec![0.0f32; count];
			let mut values = propagate_sun(&transmission, dims, sun, Some(&mut light));
			for step in 0..40 {
				let changes = [0, 1, 1, 2, 5, 30][(random() * 6.0) as usize % 6];
				let mut through = Vec::new();
				for _ in 0..changes {
					let voxel = (random() * count as f32) as usize % count;
					let old = transmission[voxel];
					transmission[voxel] = match (random() * 4.0) as u32 {
						0 => 1.0,
						1 => 0.0,
						2 => old,
						_ => random(),
					};
					if transmission[voxel].to_bits() != old.to_bits() && !through.contains(&(voxel as u32)) {
						through.push(voxel as u32);
					}
				}
				let before = values.clone();
				let mut changes = Changes { overall: Change::NONE, patches: None };
				propagate_sun_again(&transmission, &through, &mut light, &mut values, dims, sun, &mut changes);
				let change = changes.overall;
				let mut fresh = vec![0.0f32; count];
				let anew = propagate_sun(&transmission, dims, sun, Some(&mut fresh));
				assert!(values == anew, "sun {round} step {step}: {} values differ", values.iter().zip(&anew).filter(|(a, b)| a != b).count());
				assert!(light.iter().map(|value| value.to_bits()).eq(fresh.iter().map(|value| value.to_bits())), "sun {round} step {step}: the kept light differs");
				let state = GridState { origin: Vec3::ZERO, dims, sky_layers: dims[1], sun_apart: false, values: values.clone(), sun: None, change, fillers: 0, detail: None };
				within(&state, &before, None, step);
				assert_eq!(change.none(), before == values, "sun {round} step {step}");
			}
		}
	}

	/// A part moved within the voxels it fills (a block shifted inside its layer) leaves every voxel as it was: the
	/// update says nothing changed, and the grid is the one built anew.
	#[test]
	fn a_move_that_fills_the_same_voxels_changes_nothing() {
		let mut scene = Scene { parts: vec![Arc::new(block(Vec3::new(-40.0, -1.0, -40.0), Vec3::new(40.0, 0.0, 40.0))), Arc::new(block(Vec3::new(0.0, 9.0, 0.0), Vec3::new(8.0, 10.0, 8.0))), Arc::new(block(Vec3::new(30.0, 0.0, 30.0), Vec3::new(32.0, 40.0, 32.0)))], ..Default::default() };
		(scene.environment.clock_time, scene.environment.geographic_latitude) = (15.0, 30.0);
		let sun = grid_sun(&scene);
		assert!(sun.is_some(), "the sun is up");
		let first = build_from(&scene, None, true, sun).unwrap();
		assert_eq!(first.change, Change::Anew);
		Arc::make_mut(&mut scene.parts[1]).cframe.translation.y += 1.5;
		let updated = build_from(&scene, Some(first), true, sun).unwrap();
		assert!(updated.change.none(), "{:?}", updated.change);
		let anew = build_from(&scene, None, false, sun).unwrap();
		assert!(updated.values == anew.values && updated.sun == anew.sun);
		// then moved into the next layer: those voxels change
		Arc::make_mut(&mut scene.parts[1]).cframe.translation.y += 4.0;
		let (values, before_sun) = (updated.values.clone(), updated.sun.clone());
		let moved = build_from(&scene, Some(updated), true, sun).unwrap();
		assert!(!moved.change.none() && moved.change != Change::Anew, "{:?}", moved.change);
		within(&moved, &values, before_sun.as_deref(), 0);
		let anew = build_from(&scene, None, false, sun).unwrap();
		assert!(moved.values == anew.values && moved.sun == anew.sun);
	}

	/// What balls, cylinders, wedges, corner wedges and SpecialMeshes fill of the voxel they stand in, in 32nds as a Roblox client shows
	/// them (studio-automation ro-issues-1223/parts and shapes2, Roblox 0.751): each one's size, how far its middle stands from the
	/// voxel's and its turn about X, Y and Z in degrees ([`Filler::shape_share`]).
	#[test]
	fn a_shape_fills_a_voxel_by_how_near_its_middle_lies() {
		let special = |mesh_type: u32| Geometry::Special { mesh_type, mesh: None, scale: Vec3::ONE, offset: Vec3::ZERO };
		let still = [0.0; 3];
		type Row = ([f32; 3], [f32; 3], [f32; 3], u32);
		let shapes: [(&str, Geometry, Vec<Row>); 7] = [
			("ball", Geometry::Ball, vec![
				([5.0; 3], [-0.5, 0.0, 0.0], still, 32),
				([5.0; 3], [-1.0, 0.0, 0.0], still, 21),
				([5.0; 3], [-1.0, 0.0, 0.0], [30.0, 45.0, 60.0], 21),
				([5.0; 3], [2.0, 0.0, 0.0], still, 7),
				([6.0; 3], [-2.0, 0.0, 0.0], still, 13),
				([6.0; 3], [4.0, 0.0, 0.0], still, 0),
				([3.0; 3], [0.75, 0.0, 0.0], still, 13),
			]),
			("cylinder", Geometry::Cylinder, vec![
				([4.0, 2.0, 2.0], [0.0; 3], [0.0, 0.0, 30.0], 17),
				([4.0, 2.0, 2.0], [0.0; 3], [0.0, 0.0, 60.0], 15),
				([4.0, 2.0, 2.0], [0.0; 3], [0.0, 45.0, 0.0], 16),
				([2.0, 2.0, 2.0], [0.0; 3], [0.0, 0.0, 45.0], 11),
				([4.0, 1.0, 1.0], [0.0; 3], [0.0, 0.0, 45.0], 7),
				([4.0, 3.0, 3.0], [0.0; 3], [0.0, 0.0, 90.0], 18),
				([2.0, 2.0, 2.0], [-1.25, 0.0, 0.0], still, 7),
				// (standing on its rim, seen from the side: what an upright sheet fills)
				([2.0, 4.0, 4.0], [0.0; 3], [0.0, 45.0, 0.0], 22),
				([2.0, 4.0, 4.0], [-1.25, 0.0, 0.0], still, 19),
				([2.0, 4.0, 4.0], [2.0, 0.0, 0.0], still, 11),
				([1.0, 4.0, 4.0], [0.0; 3], [0.0, 0.0, 90.0], 32),
			]),
			("wedge", Geometry::Wedge, vec![
				([4.0; 3], [0.0; 3], still, 8),
				([4.0; 3], [0.0, 0.5, 0.0], still, 12),
				([4.0; 3], [0.0, 1.0, 0.0], still, 18),
				([4.0; 3], [0.0, 1.5, 0.0], still, 17),
				([4.0; 3], [0.0, 3.0, 0.0], still, 8),
				([4.0; 3], [0.0, -1.0, 0.0], still, 2),
				([4.0; 3], [0.0, 1.5, -1.5], still, 12),
				([4.0; 3], [0.0, 2.0, 2.0], still, 8),
				([1.5; 3], [0.0; 3], still, 4),
				([2.0; 3], [0.0, 0.0, 1.25], still, 1),
				([3.5; 3], [0.0; 3], still, 8),
				([4.0, 2.5, 4.0], [0.0; 3], still, 12),
				([4.0, 4.0, 2.0], [0.0; 3], still, 11),
				([8.0, 4.0, 8.0], [0.0, 0.0, -3.0], still, 21),
				([8.0, 4.0, 8.0], [0.0, 0.0, -1.0], still, 15),
				([8.0, 4.0, 8.0], [0.0, 0.0, 1.0], still, 3),
			]),
			("corner wedge", Geometry::CornerWedge, vec![
				([4.0; 3], [0.0; 3], still, 4),
				([4.0; 3], [0.0, 1.0, 0.0], still, 13),
				([4.0; 3], [0.0, 2.0, 0.0], still, 16),
				([4.0; 3], [0.0, 0.0, 1.0], still, 6),
				([4.0; 3], [0.0, 0.0, -0.5], still, 2),
				([4.0; 3], [-1.0, 0.0, 0.0], still, 6),
				([2.5; 3], [0.0; 3], still, 6),
				([4.0, 1.0, 4.0], [0.0; 3], still, 8),
				([1.0, 4.0, 4.0], [0.0; 3], still, 5),
			]),
			("sphere mesh", special(mesh_type::SPHERE), vec![([4.0; 3], [0.0; 3], still, 32), ([3.0; 3], [0.0; 3], still, 18), ([4.0; 3], [1.0, 0.0, 0.0], still, 13)]),
			("head mesh", special(mesh_type::HEAD), vec![([4.0; 3], [0.0; 3], still, 32), ([2.0; 3], [0.0; 3], still, 8)]),
			("wedge mesh", special(mesh_type::WEDGE), vec![([4.0; 3], [0.0; 3], still, 8)]),
		];
		for (name, geometry, rows) in shapes {
			for (size, shift, turn, reads) in rows {
				let mut part = block(-Vec3::from(size) * 0.5, Vec3::from(size) * 0.5);
				part.geometry = geometry.clone();
				let [x, y, z] = turn.map(f32::to_radians);
				part.cframe = Affine3A::from_rotation_translation(glam::Quat::from_euler(glam::EulerRot::XYZ, x, y, z), Vec3::splat(2.0) + Vec3::from(shift));
				let filler = Filler::new(&part, fill(&part).expect("it fills the grid"));
				let share = filler.added(Vec3A::ZERO).expect("a shape's share");
				assert_eq!((share * HULL_STEPS).round() as u32, reads, "a {name} {size:?} moved by {shift:?} and turned {turn:?}");
			}
		}
	}

	/// A ball's fill reaches no voxel its box doesn't, and one far larger than a voxel closes those well inside it and leaves
	/// those at its box's corners open.
	#[test]
	fn a_large_ball_closes_its_middle_and_not_its_corners() {
		let mut part = block(Vec3::splat(-20.0), Vec3::splat(20.0));
		part.geometry = Geometry::Ball;
		let grid = build(&Scene { parts: vec![Arc::new(part)], ..Default::default() }).unwrap();
		assert_eq!(at(&grid, Vec3::new(2.0, -22.0, 2.0)), 0.0, "the sky under its middle");
		assert!(at(&grid, Vec3::new(18.0, -22.0, 18.0)) > 0.9, "the sky under its box's corner: {}", at(&grid, Vec3::new(18.0, -22.0, 18.0)));
	}

	/// A sparse update's cost on a place of many blocks: `cargo test --release lightgrid_update_cost -- --ignored --nocapture`
	#[test]
	#[ignore]
	fn lightgrid_update_cost() {
		let mut parts = vec![block(Vec3::new(-1024.0, -1.0, -1024.0), Vec3::new(1024.0, 0.0, 1024.0))];
		let mut seed = 12345u32;
		let mut random = move || {
			seed ^= seed << 13;
			seed ^= seed >> 17;
			seed ^= seed << 5;
			seed as f32 / u32::MAX as f32
		};
		for index in 0..30000 {
			let position = Vec3::new(random() * 1500.0 - 750.0, random() * 300.0, random() * 1500.0 - 750.0);
			let size = Vec3::new(1.0 + random() * 12.0, 1.0 + random() * 6.0, 1.0 + random() * 12.0);
			let mut part = block(position, position + size);
			part.cframe = Affine3A::from_rotation_translation(glam::Quat::from_rotation_y(random() * 6.0), part.cframe.translation.into());
			if index % 10 == 0 {
				part.geometry = [Geometry::Ball, Geometry::Cylinder, Geometry::Wedge][index / 10 % 3].clone();
				part.size *= 4.0;
			}
			parts.push(part);
		}
		let mut scene = Scene { parts: parts.into_iter().map(Arc::new).collect(), ..Default::default() };
		let start = std::time::Instant::now();
		let mut state = build_from(&scene, None, true, None).unwrap();
		eprintln!("{} parts: {:?} voxels built in {:.1} ms", scene.parts.len(), state.dims, start.elapsed().as_secs_f64() * 1000.0);
		let mut times = Vec::new();
		for step in 0..20 {
			for index in [100 + step * 37, 5000 + step * 91, 20000 + step * 13] {
				Arc::make_mut(&mut scene.parts[index]).cframe.translation += glam::Vec3A::new(1.5, 0.5, -1.0);
			}
			let start = std::time::Instant::now();
			state = build_from(&scene, Some(state), true, None).unwrap();
			times.push(start.elapsed().as_secs_f64() * 1000.0);
		}
		times.sort_by(f64::total_cmp);
		eprintln!("updates of 3 moved parts: median {:.2} ms, least {:.2} ms, most {:.2} ms", times[times.len() / 2], times[0], times[times.len() - 1]);
	}

	/// The build's cost on a place of many blocks: `cargo test --release lightgrid_cost -- --ignored --nocapture`
	#[test]
	#[ignore]
	fn lightgrid_cost() {
		let mut parts = vec![block(Vec3::new(-1024.0, -1.0, -1024.0), Vec3::new(1024.0, 0.0, 1024.0))];
		let mut random = random_shares(12345);
		for _ in 0..30000 {
			let position = Vec3::new(random() * 1500.0 - 750.0, random() * 300.0, random() * 1500.0 - 750.0);
			let size = Vec3::new(1.0 + random() * 12.0, 1.0 + random() * 6.0, 1.0 + random() * 12.0);
			let mut part = block(position, position + size);
			part.cframe = Affine3A::from_rotation_translation(glam::Quat::from_rotation_y(random() * 6.0), part.cframe.translation.into());
			parts.push(part);
		}
		let scene = Scene { parts: parts.into_iter().map(Arc::new).collect(), ..Default::default() };
		let start = std::time::Instant::now();
		let grid = build(&scene).unwrap();
		eprintln!("{} parts: {:?} voxels in {:.1} ms", scene.parts.len(), grid.dims, start.elapsed().as_secs_f64() * 1000.0);
	}

	/// A negatively scaled Sphere `SpecialMesh` uses `abs(Scale)` in Roblox, so its light-grid
	/// occlusion and cache key must match the positive-scale sphere (not collapse to zero).
	#[test]
	fn mirrored_sphere_special_mesh_fills_light_grid_like_positive_scale() {
		let make = |scale: Vec3| {
			let mut sphere = block(Vec3::new(-4.0, 2.0, -4.0), Vec3::new(4.0, 10.0, 4.0));
			sphere.geometry = Geometry::Special { mesh_type: mesh_type::SPHERE, mesh: None, scale, offset: Vec3::ZERO };
			Scene {
				parts: vec![Arc::new(block(Vec3::new(-24.0, -2.0, -24.0), Vec3::new(24.0, 0.0, 24.0))), Arc::new(sphere)],
				..Default::default()
			}
		};
		let pos = make(Vec3::new(1.0, 1.0, 1.0));
		let pos_grid = build(&pos).expect("positive sphere grid");
		let pos_key = key(&pos, grid_sun(&pos), None);
		let empty = Scene { parts: vec![pos.parts[0].clone()], ..Default::default() };
		let empty_grid = build(&empty).expect("floor-only grid");
		assert_ne!(pos_grid.values, empty_grid.values, "positive sphere must darken the light grid");

		for scale in [Vec3::new(-1.0, 1.0, 1.0), Vec3::new(1.0, -1.0, 1.0), Vec3::new(-1.0, -1.0, -1.0)] {
			let neg = make(scale);
			let neg_grid = build(&neg).expect("mirrored sphere grid");
			assert_eq!(key(&neg, grid_sun(&neg), None), pos_key, "mirrored sphere {scale:?} must share light-grid key");
			assert_eq!((neg_grid.origin, neg_grid.dims, &neg_grid.values), (pos_grid.origin, pos_grid.dims, &pos_grid.values), "mirrored sphere {scale:?} must fill light grid identically to positive scale");
		}
	}

	/// The sun's light propagated a layer per thread is the plain sweep's, voxel for voxel and bit for bit, under suns
	/// from every side, with open voxels, closed ones and every share between.
	#[test]
	fn the_sun_propagated_by_layers_is_the_plain_sweep() {
		let mut random = random_shares(0x2545_f491);
		for dims in [[37, 9, 23], [5, 2, 41], [64, 17, 3], [1, 6, 1]] {
			let count = dims[0] * dims[1] * dims[2];
			let transmission: Vec<f32> = (0..count).map(|_| match (random() * 4.0) as u32 { 0 | 1 => 1.0, 2 => 0.0, _ => random() }).collect();
			for sun in [Vec3::new(0.4, 0.8, 0.3), Vec3::new(-0.5, 0.7, 0.2), Vec3::new(0.3, 0.9, -0.6), Vec3::new(-0.2, 0.5, -0.8), Vec3::Y, Vec3::new(0.6, -0.3, 0.1)] {
				let sun = sun.normalize();
				let (mut plain, mut layered) = (vec![0.0f32; count], vec![0.0f32; count]);
				let expected = propagate_sun(&transmission, dims, sun, Some(&mut plain));
				let plain_unkept = propagate_sun(&transmission, dims, sun, None);
				assert!(plain_unkept == expected, "{dims:?} {sun}: unkept plain sweep differs");
				let values = propagate_sun_layers(&transmission, dims, sun, Some(&mut layered));
				assert!(values == expected, "{dims:?} {sun}: {} values differ", values.iter().zip(&expected).filter(|(a, b)| a != b).count());
				assert!(plain.iter().map(|light| light.to_bits()).eq(layered.iter().map(|light| light.to_bits())), "{dims:?} {sun}: the kept light differs");
				let ring_values = propagate_sun_layers(&transmission, dims, sun, None);
				assert!(ring_values == expected, "{dims:?} {sun}: ring layered sweep differs in {} values", ring_values.iter().zip(&expected).filter(|(a, b)| a != b).count());
			}
		}
	}

	/// Layers under open voxels alone are passed over as the light entering them is 1: the visibility and the
	/// light kept for every layer are those of the plain loop, open layers on top, a closed one, open ones again.
	#[test]
	fn open_layers_propagate_as_the_plain_loop() {
		let mut seed = 11u32;
		let mut random = move || {
			seed ^= seed << 13;
			seed ^= seed >> 17;
			seed ^= seed << 5;
			(seed % 1000) as f32 / 999.0
		};
		for dims in [[9, 8, 7], [130, 4, 130]] {
			let [nx, ny, nz] = dims;
			for closed in [None, Some(ny - 1), Some(ny / 2), Some(0)] {
				let transmission: Vec<f32> = (0..nx * ny * nz).map(|voxel| if Some(voxel / (nx * nz)) <= closed && closed.is_some() { random() } else { 1.0 }).collect();
				let mut expected = vec![255u8; nx * ny * nz];
				let mut expected_kept = vec![0u8; nx * ny * nz];
				let mut entering = vec![OPEN; nx * nz];
				for y in (0..ny).rev() {
					if y + 1 < ny {
						entering = plain_layer(&entering, &transmission[nx * nz * (y + 1)..nx * nz * (y + 2)], dims);
					}
					for z in 0..nz {
						for x in 0..nx {
							expected[x + nx * (y + ny * z)] = ((1.0 - (1.0 - f32::from(entering[x + nx * z]) / 255.0).powi(4)) * 255.0).round() as u8;
						}
					}
					expected_kept[nx * nz * y..nx * nz * (y + 1)].copy_from_slice(&entering);
				}
				let mut kept = vec![0u8; nx * ny * nz];
				assert_eq!(propagate(&transmission, dims, &ChunkFloors::none(dims[1]), Some(&mut kept)), expected, "{dims:?} closed from layer {closed:?}");
				assert_eq!(propagate(&transmission, dims, &ChunkFloors::none(dims[1]), None), expected, "{dims:?} unkept closed from layer {closed:?}");
				assert!(kept == expected_kept, "{dims:?} closed from layer {closed:?}: the kept light differs");
			}
		}
	}

	/// A Roblox client propagates the sky's light chunk by chunk ([`ChunkFloors`]): beside a wall standing on a chunk side
	/// (z = 0) across a chunk floor (y = 0) the air under the floor is more open than its twin's 20 studs higher, where no
	/// floor cuts the wall (the scene board's `banding` wall, 80 x 40 studs, the client's band below y = 0), while above
	/// the floor the two are the same voxel for voxel; the same wall 30 studs from the side has no band (the board's
	/// `edges` walls); and under a roof standing on the floor (y 0..4) the layer below stays as closed as its twin's (the
	/// client's frames of the floor under it, by day and by night, identical).
	#[test]
	fn the_sky_crosses_a_chunk_floor_as_a_client_does() {
		let scene = |parts: Vec<Part>| Scene { parts: parts.into_iter().map(Arc::new).collect(), ..Default::default() };
		let at = |grid: &GridState, point: Vec3| {
			let v = ((point - grid.origin) / VOXEL).floor();
			let [nx, ny, _] = grid.dims;
			grid.values[v.x as usize + nx * (v.y as usize + ny * v.z as usize)]
		};
		let wall = |dy: f32, dz: f32| {
			build_from(&scene(vec![block(Vec3::new(-40.0, -14.0 + dy, -3.5 + dz), Vec3::new(40.0, 26.0 + dy, -2.5 + dz))]), None, false, None).unwrap()
		};
		let (low, high) = (wall(0.0, 0.0), wall(20.0, 0.0));
		for y in [2.0, 6.0, 14.0] {
			assert_eq!(at(&low, Vec3::new(1.0, y, 2.0)), at(&high, Vec3::new(1.0, y + 20.0, 2.0)), "above the floor, y {y}");
		}
		for y in [-2.0, -6.0] {
			let (under, twin) = (at(&low, Vec3::new(1.0, y, 2.0)), at(&high, Vec3::new(1.0, y + 20.0, 2.0)));
			assert!(under >= twin + 2, "y {y}: {under} beside the wall under the floor against its twin's {twin}");
		}
		let (low, high) = (wall(0.0, -28.0), wall(20.0, -28.0));
		for y in [2.0, -2.0, -6.0, -10.0] {
			assert_eq!(at(&low, Vec3::new(1.0, y, -26.0)), at(&high, Vec3::new(1.0, y + 20.0, -26.0)), "away from the chunk's side, y {y}");
		}
		let roof = |dy: f32| {
			build_from(&scene(vec![block(Vec3::new(-20.0, 1.5 + dy, -20.0), Vec3::new(20.0, 2.5 + dy, 20.0)), block(Vec3::new(-30.0, -13.0 + dy, -30.0), Vec3::new(30.0, -12.0 + dy, 30.0))]), None, false, None).unwrap()
		};
		let (low, high) = (roof(0.0), roof(20.0));
		for y in [-2.0, -6.0] {
			for (x, z) in [(1.0, 1.0), (-1.0, -1.0), (9.0, -13.0)] {
				assert_eq!(at(&low, Vec3::new(x, y, z)), at(&high, Vec3::new(x, y + 20.0, z)), "under the roof, ({x}, {y}, {z})");
			}
		}
	}

	/// The sky's light under one open voxel of a closed roof, at a corner where four chunks meet, two layers down: what each
	/// voxel stores, read off a studio-automation recording of such roofs (Studio 0.751, 3d-light/lane-sky-grid-corners: the
	/// floor's light turned back into the grid's by the grid's own curve). The voxel over the corner from the open one takes
	/// none of its light; away from a corner the light spreads alike on all sides.
	#[test]
	fn the_sky_goes_round_a_chunk_corner_as_recorded() {
		let dims = [12, 4, 12];
		let [nx, ny, nz] = dims;
		let recorded = [
			[0.005, 0.003, 0.003, 0.004, 0.003, 0.006],
			[0.003, 0.001, 0.093, 0.152, 0.152, 0.066],
			[0.004, 0.093, 0.253, 0.127, 0.153, 0.127],
			[0.004, 0.152, 0.127, 0.474, 0.254, 0.181],
			[0.004, 0.152, 0.153, 0.255, 0.126, 0.127],
			[0.006, 0.066, 0.126, 0.181, 0.126, 0.069],
		];
		let mut transmission = vec![1.0f32; nx * ny * nz];
		transmission[nx * nz * 2..nx * nz * 3].fill(0.0);
		transmission[nx * nz * 2 + 6 + nx * 6] = 1.0;
		// the open voxel's lower sides on two chunk sides, x = z = -128
		let round = propagate(&transmission, dims, &chunk_floors(Vec3::new(-152.0, 4.0, -152.0), dims, ny), None);
		let (mut most, mut plain) = (0.0f32, 0.0f32);
		let away = propagate(&transmission, dims, &ChunkFloors::none(ny), None);
		for (z, row) in recorded.iter().enumerate() {
			for (x, &recorded) in row.iter().enumerate() {
				let at = (x + 3) + nx * ny * (z + 3);
				most = most.max((f32::from(round[at]) / 255.0 - recorded).abs());
				plain = plain.max((f32::from(away[at]) / 255.0 - recorded).abs());
			}
		}
		assert!(most < 0.012, "{most} off the recording");
		assert!(plain > 0.05, "the corner shows: without it {plain} off");
	}

	/// A clip's grid moved with its fillers by whole chunks (so its chunk floors and sides cut it where they did:
	/// [`chunk_floors`]) fills the same voxels at its new place: built from the one before, it keeps what that one
	/// propagated (no voxel's values change), and is the grid built anew there. Moved by a voxel, a chunk floor or side
	/// cuts it elsewhere: it is propagated again, as the grid built anew there.
	#[test]
	fn a_grid_moved_with_its_fillers_keeps_what_it_propagated() {
		let place = |offset: Vec3| {
			let parts = [
				block(Vec3::new(-20.0, -1.0, -20.0), Vec3::new(20.0, 0.0, 20.0)),
				block(Vec3::new(-2.0, 0.0, -2.0), Vec3::new(2.0, 12.0, 2.0)),
				block(Vec3::new(4.5, 3.0, -6.0), Vec3::new(9.0, 3.5, 1.5)),
			];
			Scene { parts: parts.into_iter().map(|mut part| {
				part.cframe.translation += glam::Vec3A::from(offset);
				Arc::new(part)
			}).collect(), ..Default::default() }
		};
		for sun_up in [true, false] {
			let first = place(Vec3::ZERO);
			let sun = |scene: &Scene| if sun_up { grid_sun(scene) } else { None };
			let mut state = build_from(&first, None, true, sun(&first)).unwrap();
			for (step, offset) in [Vec3::new(128.0, 0.0, 0.0), Vec3::new(128.0, 64.0, -128.0), Vec3::new(-256.0, 64.0, 128.0), Vec3::new(-256.0, 68.0, 128.0)].into_iter().enumerate() {
				let moved = place(offset);
				let expected = build_from(&moved, None, true, sun(&moved)).unwrap();
				let origin = state.origin;
				state = build_from(&moved, Some(state), true, sun(&moved)).unwrap();
				assert_ne!(state.origin, origin, "step {step}: the grid moved");
				// (the last step moves it up a voxel: the floor at y = 64 cuts it elsewhere)
				assert_eq!(state.change.none(), step < 3, "step {step}: the grid moved whole kept what it propagated");
				assert_eq!((state.origin, state.dims), (expected.origin, expected.dims), "step {step}");
				assert!(state.values == expected.values && state.sun == expected.sun, "step {step}: the kept propagation differs from the grid built anew");
			}
		}
	}

	/// The share of the voxel (4..8, 0..4, 0..4) one part covers along each axis.
	fn covered(part: crate::scene::build::PartSpec) -> Option<[f32; 3]> {
		let mut model = crate::scene::build::ModelBuilder::new("Cover");
		model.part(&part);
		let fillers = LocalFillers::new(&crate::scene::extract::extract(&model.into_document()));
		let (min, dims) = (Vec3::ZERO, [3, 2, 1]);
		let cover = fillers.cover(&fillers.query(min, dims), min, dims, Vec3::new(2.0, 2.0, 2.0), 100.0)?;
		Some(cover.map(|axis| axis[1]))
	}

	/// A wall turned 1 degree about Y covers the voxels it stands in as the same wall aligned does: across it all of the
	/// cross-section it reaches over, along it only its thickness.
	#[test]
	fn a_turned_walls_voxels_are_covered_per_axis_as_an_aligned_walls() {
		use crate::scene::build::PartSpec;
		for degrees in [0.0f32, 1.0] {
			let cframe = Affine3A::from_rotation_translation(glam::Quat::from_rotation_y(degrees.to_radians()), Vec3::new(6.0, 4.0, 2.0));
			let cover = covered(PartSpec { cframe, size: Vec3::new(0.5, 8.0, 3.6), ..Default::default() }).expect("the wall's voxel");
			for (axis, (share, expected)) in cover.into_iter().zip([0.9, 0.1125, 0.125]).enumerate() {
				assert!((share - expected).abs() < 0.03, "{degrees} degrees, axis {axis}: {share}, {expected} expected");
			}
		}
	}

	/// studio-automation 3d-light/lane-voxel-parts: a 4-stud WedgePart filling its voxel holds back 0.32, 0.30 and 0.30 of the
	/// light crossing it along X, Y and Z, and 0.28, 0.30 and 0.30 turned by 90 degrees. Under a larger wedge's slope a voxel is
	/// covered as by a block; one the slope only touches from under is not.
	#[test]
	fn a_wedge_covers_three_tenths_of_the_voxel_its_slope_cuts_as_recorded() {
		use crate::scene::build::PartSpec;
		let wedge = |size: f32, centre: Vec3, degrees: f32| {
			let cframe = Affine3A::from_rotation_translation(glam::Quat::from_rotation_y(degrees.to_radians()), centre);
			covered(PartSpec { class: "WedgePart", cframe, size: Vec3::splat(size), ..Default::default() })
		};
		for (degrees, recorded) in [(0.0, [0.32, 0.30, 0.30]), (90.0, [0.28, 0.30, 0.30])] {
			let cover = wedge(4.0, Vec3::new(6.0, 2.0, 2.0), degrees).expect("the wedge's voxel");
			for (axis, (share, recorded)) in cover.into_iter().zip(recorded).enumerate() {
				assert!((share - recorded).abs() < 0.025, "{degrees} degrees, axis {axis}: {share}, {recorded} recorded");
			}
		}
		// a 12-stud wedge, full height at +Z: this voxel under its slope, on it and over it
		assert_eq!(wedge(12.0, Vec3::new(6.0, 6.0, -2.0), 0.0), Some([1.0; 3]));
		assert_eq!(wedge(12.0, Vec3::new(6.0, 6.0, 6.0), 0.0), Some([WEDGE_COVER; 3]));
		assert_eq!(wedge(12.0, Vec3::new(6.0, -2.0, 6.0), 0.0), None);
	}

	/// [`LocalFillers::cover`] takes the same from the parts its grid of them finds as from every part, and what a box covers of a
	/// voxel is what points along its columns count: aligned and turned boxes and sheets, overlapping transparent parts, and far
	/// from the origin.
	#[test]
	fn local_fillers_cover_what_points_through_the_parts_count() {
		// the share of the voxel from `at` across `axis`, by points a tenth of a stud apart along 12 x 12 columns
		fn counted(filler: &Filler, at: Vec3A, axis: usize) -> f32 {
			const SIDE: usize = 12;
			const STEP: f32 = 0.1;
			let around = (filler.half.length() * 2.0 / STEP) as i32 + 1;
			let in_voxel = (VOXEL / STEP).round() as i32;
			let mut covered = 0.0;
			for column in 0..SIDE * SIDE {
				let mut from = at;
				from[(axis + 1) % 3] += ((column % SIDE) as f32 + 0.5) * VOXEL / SIDE as f32;
				from[(axis + 2) % 3] += ((column / SIDE) as f32 + 0.5) * VOXEL / SIDE as f32;
				let (mut run, mut held) = (0, 0);
				for step in -around..in_voxel + around {
					let mut point = from;
					point[axis] += (step as f32 + 0.5) * STEP;
					if (filler.inverse * (point - filler.center)).abs().cmple(filler.half).all() {
						run += 1;
						held += (0..in_voxel).contains(&step) as i32;
					}
				}
				if held > 0 {
					covered += held as f32 / run.min(in_voxel) as f32;
				}
			}
			covered / (SIDE * SIDE) as f32
		}

		let mut rand = random_shares(0x9e37_79b9);
		for origin in [Vec3::ZERO, Vec3::new(12_000.0, -400.0, -8_000.0)] {
			let mut parts = Vec::new();
			// Large baseplate (hits overflow list)
			parts.push(Arc::new(block(origin + Vec3::new(-300.0, -4.0, -300.0), origin + Vec3::new(300.0, 0.0, 300.0))));
			// 80 mixed parts: aligned blocks, aligned sheets, turned blocks, turned sheets, transparent plates
			for idx in 0..80 {
				let pos = origin + Vec3::new((rand() - 0.5) * 80.0, (rand() - 0.5) * 32.0, (rand() - 0.5) * 80.0);
				let (size, rot) = match idx % 5 {
					0 => (Vec3::new(0.5 + rand() * 14.0, 0.05 + rand() * 12.0, 0.5 + rand() * 14.0), glam::Quat::IDENTITY),
					1 => (Vec3::new(0.3 + rand() * 2.0, 6.0 + rand() * 12.0, 4.0 + rand() * 16.0), glam::Quat::IDENTITY),
					2 => (
						Vec3::new(0.4 + rand() * 12.0, 0.4 + rand() * 12.0, 0.4 + rand() * 12.0),
						glam::Quat::from_euler(glam::EulerRot::YXZ, rand() * std::f32::consts::TAU, rand() * std::f32::consts::PI, rand() * std::f32::consts::PI),
					),
					3 => (Vec3::new(0.4 + rand() * 1.5, 5.0 + rand() * 12.0, 5.0 + rand() * 16.0), glam::Quat::from_rotation_y(rand() * std::f32::consts::TAU)),
					_ => (Vec3::new(10.0 + rand() * 10.0, 10.0 + rand() * 10.0, 10.0 + rand() * 10.0), glam::Quat::from_euler(glam::EulerRot::XYZ, 0.4, 0.7, 0.2)),
				};
				let mut part = block(Vec3::ZERO, size);
				part.cframe = Affine3A::from_rotation_translation(rot, pos);
				part.transparency = if idx % 3 == 0 { rand() * 0.95 } else { 0.0 };
				parts.push(Arc::new(part));
			}
			let scene = Scene { parts, ..Default::default() };
			let local = LocalFillers::new(&scene);
			let every: Vec<u32> = (0..local.fillers.len() as u32).collect();
			for &(offset, radius) in &[(Vec3::new(1.5, 3.0, -2.5), 26.0), (Vec3::new(-18.0, 8.0, 14.0), 18.0), (Vec3::ZERO, 0.0)] {
				let centre = origin + offset;
				let first = ((centre - (radius + 4.0)) * 0.25).floor();
				let last = ((centre + (radius + 4.0)) * 0.25).floor();
				let dims = [(last.x - first.x) as usize + 1, (last.y - first.y) as usize + 1, (last.z - first.z) as usize + 1];
				let min = first * VOXEL;
				let near = local.cover(&local.query(min, dims), min, dims, centre, radius);
				let all = local.cover(&every, min, dims, centre, radius);
				let bits = |cover: &Option<[Vec<f32>; 3]>| cover.as_ref().map(|axes| axes.each_ref().map(|axis| axis.iter().map(|share| share.to_bits()).collect::<Vec<_>>()));
				assert_eq!(bits(&near), bits(&all), "origin {origin} offset {offset} radius {radius}");
				let Some(cover) = near else {
					continue;
				};
				// every 7th voxel the parts cover in part, across one axis after the other
				let partial = (0..cover[0].len()).filter(|&voxel| cover.iter().any(|axis| axis[voxel] > 0.02 && axis[voxel] < 0.98)).step_by(7);
				let mut checked = 0;
				for (turn, voxel) in partial.enumerate() {
					let axis = turn % 3;
					let at = corner(voxel, min, dims);
					let expected = local.fillers.iter().map(|part| part.filler.opacity * counted(&part.filler, at, axis)).sum::<f32>().min(1.0);
					let share = cover[axis][voxel];
					assert!((share - expected).abs() < 0.12, "origin {origin} offset {offset} radius {radius} voxel {voxel} axis {axis}: {share}, counted {expected}");
					checked += 1;
				}
				assert!(radius == 0.0 || checked > 5, "{checked} voxels");
			}
		}
	}

	/// The single-pass filler builder, hoisted `SheetLayer`/`SlantLayer`, separable `Slant::cells_in_layer`,
	/// cached `combine_full` and the sun's covers must match the plain reference bit-for-bit across
	/// leaning planks/slabs, upright sheets, turned and aligned blocks, transparent overlaps, `keep` updates,
	/// and extreme coordinates (`2^24`, `1e11`, tiny sizes, NaN/Inf parts).
	#[test]
	fn full_grid_fast_matches_reference_bit_for_bit() {
		fn ref_slant_cells(slant: &Slant, corner: Vec3A) -> [f32; CELLS * CELLS] {
			let mut cells = [0.0f32; CELLS * CELLS];
			let mut section = Polygon::default();
			for point in slant.section {
				section.push(point);
			}
			let section = section.cut(|point| point[1] - corner.y).cut(|point| corner.y + VOXEL - point[1]);
			if section.count == 0 {
				return cells;
			}
			let (low, high) = section.points().iter().fold((f32::MAX, f32::MIN), |(low, high), point| (low.min(point[0]), high.max(point[0])));
			if high - low <= 1e-6 {
				return cells;
			}
			let reach_x = slant.along[0].abs() * slant.half_along + slant.across[0].abs() * (high - low) * 0.5;
			let reach_z = slant.along[1].abs() * slant.half_along + slant.across[1].abs() * (high - low) * 0.5;
			let mid = (low + high) * 0.5;
			let (centre_x, centre_z) = (slant.middle.x + slant.across[0] * mid, slant.middle.z + slant.across[1] * mid);
			if centre_x + reach_x <= corner.x || centre_x - reach_x >= corner.x + VOXEL || centre_z + reach_z <= corner.z || centre_z - reach_z >= corner.z + VOXEL {
				return cells;
			}
			let cell = VOXEL / CELLS as f32;
			let along = |point: [f32; 2]| (point[0] - slant.middle.x) * slant.along[0] + (point[1] - slant.middle.z) * slant.along[1];
			let across = |point: [f32; 2]| (point[0] - slant.middle.x) * slant.across[0] + (point[1] - slant.middle.z) * slant.across[1];
			let (a, b) = ((slant.across[0] * cell).abs(), (slant.across[1] * cell).abs());
			let spread = (a.min(b), a.max(b));
			for k in 0..CELLS {
				for i in 0..CELLS {
					let (x, z) = (corner.x + i as f32 * cell, corner.z + k as f32 * cell);
					let corners = [[x, z], [x + cell, z], [x + cell, z + cell], [x, z + cell]];
					let (mut u_lo, mut u_hi, mut v_lo, mut v_hi) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
					for point in corners {
						let (u, v) = (along(point), across(point));
						(u_lo, u_hi, v_lo, v_hi) = (u_lo.min(u), u_hi.max(u), v_lo.min(v), v_hi.max(v));
					}
					if u_hi < -slant.half_along || u_lo > slant.half_along || v_hi < low || v_lo > high {
						continue;
					}
					if u_lo >= -slant.half_along && u_hi <= slant.half_along {
						cells[i + CELLS * k] = if v_lo >= low && v_hi <= high { 1.0 } else { (between(high - v_lo, spread) - between(low - v_lo, spread)).clamp(0.0, 1.0) };
						continue;
					}
					let mut square = Polygon::default();
					for point in corners {
						square.push(point);
					}
					let cut = square
						.cut(|point| along(point) + slant.half_along)
						.cut(|point| slant.half_along - along(point))
						.cut(|point| across(point) - low)
						.cut(|point| high - across(point));
					cells[i + CELLS * k] = cut.area() / (cell * cell);
				}
			}
			cells
		}

		fn ref_filler_cells(filler: &Filler, at: Vec3A, top: f32) -> [f32; CELLS * CELLS] {
			if let Some(slant) = filler.slant {
				let mut cells = ref_slant_cells(&slant, at);
				let sheet = filler.sheet_share(at, top);
				if sheet > cells.iter().sum::<f32>() / (CELLS * CELLS) as f32 {
					cells = [sheet; CELLS * CELLS];
				}
				cells
			} else {
				filler.cells(at, top)
			}
		}

		fn ref_voxels(filler: &Filler, min: Vec3, dims: [usize; 3], top: f32) -> Vec<(u32, f32)> {
			let [nx, _, nz] = dims;
			let mut out = Vec::new();
			let Some((first, last)) = reach(filler, min, dims) else {
				return out;
			};
			for y in first[1]..=last[1] {
				for z in first[2]..=last[2] {
					for x in first[0]..=last[0] {
						let voxel = x + nx * (z + nz * y);
						let share = ref_filler_cells(filler, corner(voxel, min, dims), top).iter().sum::<f32>() / (CELLS * CELLS) as f32;
						if share > 0.0 {
							out.push((voxel as u32, share));
						}
					}
				}
			}
			out
		}

		fn ref_combine<V: AsRef<[(u32, f32)]>>(fillers: &[Filler], filled: &[V], (min, dims): (Vec3, [usize; 3]), top: f32) -> Vec<f32> {
			let [nx, ny, nz] = dims;
			let mut tx = vec![1.0f32; nx * ny * nz];
			let mut partial: Vec<(u32, u32, f32)> = Vec::new();
			for (number, list) in filled.iter().enumerate() {
				let opacity = fillers[number].opacity;
				for &(voxel, share) in list.as_ref() {
					if share >= 1.0 - 1e-6 {
						tx[voxel as usize] *= 1.0 - opacity;
					} else {
						partial.push((voxel, number as u32, share));
					}
				}
			}
			partial.sort_unstable_by_key(|&(voxel, number, _)| (voxel, number));
			for group in partial.chunk_by(|a, b| a.0 == b.0) {
				let voxel = group[0].0 as usize;
				if let [(_, number, share)] = group {
					tx[voxel] *= 1.0 - (share * fillers[*number as usize].opacity).min(1.0);
					continue;
				}
				// what the parts leave open seen from above, and what the sheets leave of the voxel's side: the less of the two
				let mut above = [1.0f32; CELLS * CELLS];
				let mut beside = 1.0f32;
				for &(_, number, _) in group {
					let filler = &fillers[number as usize];
					let at = corner(voxel, min, dims);
					let covered = filler.slant.map_or_else(|| filler.footprint(at), |slant| ref_slant_cells(&slant, at));
					for (cell, share) in above.iter_mut().zip(covered) {
						*cell *= 1.0 - (share * filler.opacity).min(1.0);
					}
					let sheet = filler.sheet_share(at, top);
					if sheet > covered.iter().sum::<f32>() / (CELLS * CELLS) as f32 {
						beside *= 1.0 - (sheet * filler.opacity).min(1.0);
					}
				}
				let open = above.iter().sum::<f32>() / (CELLS * CELLS) as f32;
				tx[voxel] *= if beside < open { beside } else { open };
			}
			tx
		}

		let mut rand = random_shares(0x51a7_c0de);
		let sun_dir = Vec3::new(0.4, 0.85, -0.35).normalize();
		for origin in [Vec3::ZERO, Vec3::new(16_000.0, -120.0, -12_000.0), Vec3::new(16_777_216.0, 0.0, 16_777_216.0), Vec3::new(1e11, 0.0, -1e11)] {
			let mut parts = Vec::new();
			// Ground plate + NaN/Inf garbage part that must be skipped cleanly
			parts.push(Arc::new(block(origin + Vec3::new(-40.0, -4.0, -40.0), origin + Vec3::new(40.0, 0.0, 40.0))));
			let mut bad = block(Vec3::ZERO, Vec3::ONE);
			bad.cframe = Affine3A::from_translation(Vec3::new(f32::NAN, f32::INFINITY, 0.0));
			parts.push(Arc::new(bad));
			// 90 mixed parts: leaning planks (thin & thick), leaning slabs, upright sheets (aligned & turned),
			// turned non-sheet blocks, aligned blocks, tiny sheets, overlapping transparent parts
			for idx in 0..90 {
				let pos = origin + Vec3::new((rand() - 0.5) * 44.0, 1.0 + rand() * 20.0, (rand() - 0.5) * 44.0);
				let (size, rot) = match idx % 6 {
					0 => {
						// Thin leaning plank
						let yaw = rand() * std::f32::consts::TAU;
						let tilt = (5.0 + rand() * 80.0).to_radians();
						(Vec3::new(3.0 + rand() * 10.0, 4.0 + rand() * 14.0, 0.05 + rand() * 0.6), glam::Quat::from_rotation_y(yaw) * glam::Quat::from_rotation_x(tilt))
					}
					1 => {
						// Thick leaning slab (up to 3.9 studs thick)
						let yaw = rand() * std::f32::consts::TAU;
						let tilt = (10.0 + rand() * 75.0).to_radians();
						(Vec3::new(4.0 + rand() * 12.0, 6.0 + rand() * 16.0, 0.8 + rand() * 3.0), glam::Quat::from_rotation_y(yaw) * glam::Quat::from_rotation_z(tilt))
					}
					2 => (Vec3::new(0.2 + rand() * 2.5, 4.0 + rand() * 12.0, 3.0 + rand() * 14.0), glam::Quat::from_rotation_y(rand() * std::f32::consts::TAU)),
					3 => (Vec3::new(0.3 + rand() * 1.5, 3.0 + rand() * 10.0, 4.0 + rand() * 12.0), glam::Quat::IDENTITY),
					4 => (
						Vec3::new(0.5 + rand() * 10.0, 0.5 + rand() * 10.0, 0.5 + rand() * 10.0),
						glam::Quat::from_euler(glam::EulerRot::YXZ, rand() * std::f32::consts::TAU, rand() * std::f32::consts::PI, rand() * std::f32::consts::PI),
					),
					_ => (Vec3::new(1e-3 + rand() * 12.0, 1e-3 + rand() * 10.0, 1e-3 + rand() * 12.0), glam::Quat::IDENTITY),
				};
				let mut part = block(Vec3::ZERO, size);
				part.cframe = Affine3A::from_rotation_translation(rot, pos);
				part.transparency = if idx % 3 == 0 { rand() * 0.9 } else { 0.0 };
				parts.push(Arc::new(part));
			}
			let scene = Scene { parts, ..Default::default() };
			let fillers: Vec<Filler> = scene.parts.iter().filter_map(|p| fill(p).map(|f| Filler::new(p, f))).collect();
			let Place { origin: min, dims, .. } = place_in(&scene, None, true).unwrap();
			let top = tune().sheet;

			// Reference sky transmissions, and the sun's covers with every part asked about every voxel
			let ref_sky_lists: Vec<Vec<(u32, f32)>> = fillers.iter().map(|f| ref_voxels(f, min, dims, top)).collect();
			let ref_sky_tx = ref_combine(&fillers, &ref_sky_lists, (min, dims), top);
			// (where a stud is a float's last digits a turned box's rounding passes its reach: there the voxels it reaches alone)
			let local: Vec<_> = fillers.iter().map(|f| (LocalFiller::new(f.clone(), None, 0), reach(f, min, dims))).collect();
			let near = origin.abs().max_element() < 1e5;
			let reached = |span: &Option<([usize; 3], [usize; 3])>, voxel: usize| {
				let at = [voxel % dims[0], voxel / dims[0] / dims[2], voxel / dims[0] % dims[2]];
				span.is_some_and(|(first, last)| (0..3).all(|axis| (first[axis]..=last[axis]).contains(&at[axis])))
			};
			let ref_sides: Vec<Sides> = (0..dims.iter().product())
				.map(|voxel| {
					let shares = local.iter().filter(|(_, span)| near || reached(span, voxel)).filter_map(|(f, _)| Some(f.box_share(corner(voxel, min, dims))?.map(|share| (share * f.filler.opacity * 255.0 + 0.01).floor())));
					shares.fold([0.0f32; 3], |sum, share| std::array::from_fn(|axis| (sum[axis] + share[axis]).min(255.0))).map(|side| side as u8)
				})
				.collect();
			let cover = SunCover::new(&fillers, min, dims);
			assert!(cover.sides == ref_sides, "origin {origin}: {} voxels' covers for the sun differ", cover.sides.iter().zip(&ref_sides).filter(|(a, b)| a != b).count());
			let ref_sun_tx: Vec<f32> = ref_sides.iter().map(|&sides| SunCover::through(sun_dir)(sides)).collect();

			// Fast path: build_filler + combine_full
			let builds: Vec<FillerBuild> = fillers.iter().map(|f| build_filler(f, min, dims, top)).collect();
			for (idx, (b, r)) in builds.iter().zip(&ref_sky_lists).enumerate() {
				assert_eq!(b.sky.len(), r.len(), "origin {origin} filler {idx} sky len mismatch");
				for (&(av, as_), &(bv, bs)) in b.sky.iter().zip(r) {
					assert_eq!((av, as_.to_bits()), (bv, bs.to_bits()), "origin {origin} filler {idx} voxel {av}/{bv}: fast={as_} ref={bs}");
				}
			}
			for (i, (a, b)) in combine_full(&fillers, &builds, (min, dims), top).iter().zip(&ref_sky_tx).enumerate() {
				assert_eq!(a.to_bits(), b.to_bits(), "origin {origin} sky tx voxel {i}: fast={a} ref={b}");
			}

			// Full build_from (both keep=false and keep=true + incremental update)
			let ref_values = propagate(&ref_sky_tx, dims, &chunk_floors(min, dims, dims[1]), None);
			let ref_sun_values = propagate_sun(&ref_sun_tx, dims, sun_dir, None);
			for keep in [false, true] {
				let state = build_from(&scene, None, keep, Some(sun_dir)).unwrap();
				assert_eq!(state.values, ref_values, "origin {origin} keep={keep} sky values mismatch");
				assert_eq!(state.sun.as_deref(), Some(ref_sun_values.as_slice()), "origin {origin} keep={keep} sun values mismatch");
				if keep && origin == Vec3::ZERO {
					// Move one leaning plank and verify incremental update matches fresh build bit-for-bit
					let mut moved = scene.clone();
					let mut p = (*moved.parts[2]).clone();
					p.cframe.translation += Vec3A::new(3.0, 1.5, -2.0);
					moved.parts[2] = Arc::new(p);
					let updated = build_from(&moved, Some(state), true, Some(sun_dir)).unwrap();
					let fresh = build_from(&moved, None, false, Some(sun_dir)).unwrap();
					assert_eq!(updated.values, fresh.values, "incremental sky update mismatch");
					assert_eq!(updated.sun, fresh.sun, "incremental sun update mismatch");
				}
			}
		}
	}
