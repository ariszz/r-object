	use super::*;
	use crate::render::fixture_state::offline_renderer;

	/// In audit-materials the underside of a ForceField shows where it touches the floor.
	/// Look square on at the same contact, against a black wall.
	#[test]
	fn a_forcefield_keeps_its_far_face_on_a_depth_tie_only() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		let studio = super::documented_tests::Studio::without_an_install("forcefield-tie");
		let shown = |distance: f32, gap: f32| {
			let slab = |z: f32, material, shade| PartSpec { cframe: Affine3A::from_translation(Vec3::Z * z), size: Vec3::new(40.0, 40.0, 1.0), material, color: [shade; 3], cast_shadow: false, ..Default::default() };
			let mut model = ModelBuilder::new("Contact");
			model.part(&slab(distance + gap + 0.5, 288, 0));
			model.part(&slab(distance - 0.5, crate::cost::FORCEFIELD, 128));
			let scene = crate::scene::extract::extract(&model.into_document());
			let camera = CameraSpec::LookAt { eye: [0.0; 3], target: [0.0, 0.0, distance], fov: 4.0 };
			let request = ViewRequest { width: 32, height: 32, camera, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
			let (images, _) = studio.renderer.render(&scene, &[request]).unwrap();
			images[0].rgba[(16 * 32 + 16) * 4]
		};
		// Two floats either side of the common plane stand in for the two triangles rounding apart.
		let distance = 48.0f32;
		let shift = 2.0 * (distance.next_up() - distance);
		let flush = shown(distance, 0.0);
		assert!(flush > 100, "missing contact glow: {flush}");
		assert_eq!(shown(distance, -shift), flush);
		assert_eq!(shown(distance, shift), flush);
		// A nearer wall hides the far face even at a distance. In front of the near face
		// even the two steps suffice: nothing should shine through the wall.
		assert!(shown(distance, -0.0005) < 10);
		assert!(shown(480.0, -0.00015) < 10);
		assert_eq!(shown(distance, -1.0 - shift), 0);
	}

	/// Where two opaque faces share a plane, the part in the world cell further along +X shows, whichever was made first;
	/// within one cell the part made last (prepared::draw_order: a Roblox client's choice in the board's coplanar order-*
	/// pairs, the panels at -1 and +1 either side of the cell edge at 0, those at +5 and +7 and at -21 and -19 inside one);
	/// a part of any other material over a SmoothPlastic or Plastic one wherever they stand.
	#[test]
	fn coplanar_faces_show_the_part_in_the_cell_further_along_x_or_the_one_made_last() {
		let (_state, renderer) = offline_renderer("coplanar");
		let environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(0.7), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		// straight at two 4-stud panels whose front faces lie at z = 0, overlapping from x = -1 to 1
		let size = 64u32;
		let request = |x: f32| ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [x, 0.0, 12.0], target: [x, 0.0, 0.0], fov: 30.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		let red = |x: f32, depth: f32| crate::scene::build::PartSpec { name: "Red".into(), cframe: Affine3A::from_translation(Vec3::new(x, 0.0, -depth / 2.0)), size: Vec3::new(4.0, 4.0, depth), color: [230, 40, 25], cast_shadow: false, ..Default::default() };
		let blue = |x: f32, depth: f32| crate::scene::build::PartSpec { name: "Blue".into(), color: [25, 75, 240], ..red(x, depth) };
		let middle = |specs: &[crate::scene::build::PartSpec]| -> [u8; 3] {
			let mut model = crate::scene::build::ModelBuilder::new("Panels");
			for spec in specs {
				model.part(spec);
			}
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = environment.clone();
			let look = (specs[0].cframe.translation.x + specs[1].cframe.translation.x) / 2.0;
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&request(look))).unwrap();
			let pixel = &images[0].rgba[(((size / 2) * size + size / 2) * 4) as usize..][..3];
			[pixel[0], pixel[1], pixel[2]]
		};
		let shows_blue = |pixel: [u8; 3]| pixel[2] > pixel[0] + 40;
		// either side of the cell edge at x = 0: the +X panel
		for (red_x, blue_x, blue_depth) in [(-1.0, 1.0, 0.4), (-1.0, 1.0, 1.0), (1.0, -1.0, 1.0)] {
			for blue_first in [false, true] {
				let (r, b) = (red(red_x, 0.4), blue(blue_x, blue_depth));
				let pixel = middle(&if blue_first { [b, r] } else { [r, b] });
				assert_eq!(shows_blue(pixel), blue_x > red_x, "red at x {red_x}, blue at x {blue_x} {blue_depth} deep, blue made first {blue_first}: {pixel:?}");
			}
		}
		// inside one cell: the one made last
		for (red_x, blue_x) in [(5.0, 7.0), (-21.0, -19.0)] {
			for blue_first in [false, true] {
				let (r, b) = (red(red_x, 0.4), blue(blue_x, 0.4));
				let pixel = middle(&if blue_first { [b, r] } else { [r, b] });
				assert_eq!(shows_blue(pixel), !blue_first, "red at x {red_x}, blue at x {blue_x}, blue made first {blue_first}: {pixel:?}");
			}
		}
		// in one place: the later
		assert!(shows_blue(middle(&[red(0.0, 0.4), blue(0.0, 0.4)])));
		assert!(!shows_blue(middle(&[blue(0.0, 0.4), red(0.0, 0.4)])));
		// another material over SmoothPlastic and Plastic, made first or last, in one place, inside one cell and from either side of
		// the cell edge (Studio 0.752.400, prepared::draw_order)
		for (under, over) in [(272, 288), (256, 288), (272, 1088), (256, 848)] {
			for (red_x, blue_x) in [(0.0, 0.0), (5.0, 7.0), (7.0, 5.0), (-1.0, 1.0), (1.0, -1.0)] {
				for blue_first in [false, true] {
					let (r, b) = (crate::scene::build::PartSpec { material: under, ..red(red_x, 0.4) }, crate::scene::build::PartSpec { material: over, ..blue(blue_x, 0.4) });
					let pixel = middle(&if blue_first { [b, r] } else { [r, b] });
					assert!(shows_blue(pixel), "material {under} at x {red_x}, {over} at x {blue_x}, {over} made first {blue_first}: {pixel:?}");
				}
			}
		}
		// half-transparent, the two keep the order of panes of one material: of a file's, the later over the earlier
		for [red_material, blue_material] in [[1088, 272], [272, 1088], [288, 256], [272, 272]] {
			let (r, b) = (crate::scene::build::PartSpec { material: red_material, transparency: 0.5, ..red(0.0, 0.4) }, crate::scene::build::PartSpec { material: blue_material, transparency: 0.5, ..blue(0.0, 0.4) });
			let (blue_later, red_later) = (middle(&[r.clone(), b.clone()]), middle(&[b, r]));
			assert!(blue_later[2] > red_later[2] + 20 && red_later[0] > blue_later[0] + 20, "see-through, red of material {red_material}, blue of {blue_material}: {blue_later:?} with the blue made later, {red_later:?} with the red");
		}
	}
