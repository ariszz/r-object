	use super::*;
	use crate::render::fixture_state::offline_renderer;

	#[test]
	fn centered_primitive_bounds_keep_their_scale_at_either_offset() {
		for bounds in [
			geometry::block().bounds,
			geometry::wedge().bounds,
			geometry::corner_wedge().bounds,
			geometry::prism().bounds,
			geometry::pyramid().bounds,
			geometry::parallel_ramp().bounds,
			geometry::sphere(6).bounds,
			geometry::cylinder(6).bounds,
		] {
			for sign in [-1.0, 1.0] {
				let offset = Vec3::new(0.2, -0.1, 0.3) * sign;
				let size = Vec3::new(0.25, 0.75, 0.75);
				let local = Affine3A::from_translation(offset) * Affine3A::from_scale(size);
				let (projection, extent) = decal_projection_box(&local, bounds);
				assert_eq!(extent, size);
				assert_eq!(projection, local);
				assert_eq!(decal_uv_mode(TEX_DECAL | TEX_DECAL_TILED, &local, &projection), UV_DECAL_LOCAL);
			}
		}
	}

	#[test]
	fn a_flattened_special_mesh_still_uses_the_minimum_projection_thickness() {
		let scale = thin_mesh_scale(Vec3::new(0.25, 0.0, 0.5));
		let local = Affine3A::from_translation(Vec3::new(0.2, -0.1, 0.0)) * Affine3A::from_scale(scale);
		let (projection, size) = decal_projection_box(&local, geometry::wedge().bounds);
		assert_eq!(size, Vec3::new(0.25, 1e-4, 0.5));
		assert_eq!(decal_uv_mode(TEX_DECAL, &local, &projection), UV_MESH);
	}

	#[test]
	fn a_bind_box_must_still_match_on_every_axis() {
		let flags = TEX_DECAL | TEX_DECAL_TILED | TEX_DECAL_CENTERED | TEX_DECAL_DOMINANT | TEX_DECAL_BIND;
		let local = Affine3A::from_scale(Vec3::new(0.25, 2.0, 0.5));
		for (half, size, mode) in [
			(Vec3::splat(0.5), Vec3::new(0.25, 2.0, 0.5), UV_DECAL_LOCAL),
			(Vec3::new(2.0, 0.5, 0.25), Vec3::new(1.0, 2.0, 0.25), UV_MESH),
			// The object-space width overflows, but its scaled width is representable.
			(Vec3::new(f32::MAX, 0.5, 0.5), Vec3::new(f32::MAX * 0.5, 2.0, 0.5), UV_MESH),
			(Vec3::new(0.5, 0.0, 0.5), Vec3::new(0.25, 1e-4, 0.5), UV_MESH),
		] {
			let (projection, extent) = decal_projection_box(&local, (-half, half));
			assert_eq!(extent, size);
			assert_eq!(decal_uv_mode(flags, &local, &projection), mode);
		}
	}

	#[test]
	fn live_tile_edits_preserve_the_other_faces_of_an_offset_block() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::extract::{extract, kept::KeptWalk};
		use crate::scene::playback::Changes;
		use rbx_dom_weak::{InstanceBuilder, ustr};
		use rbx_dom_weak::types::{Content, Enum, Variant, Vector2, Vector3};

		let mut model = ModelBuilder::new("Panel");
		let part = model.part(&PartSpec { size: Vec3::new(0.5, 0.75, 1.0), ..Default::default() });
		let mesh = model.child(part, InstanceBuilder::new("BlockMesh")
			.with_property("Scale", Vector3::new(-0.5, 1.0, 2.0))
			.with_property("Offset", Vector3::new(0.2, -0.1, 0.0)));
		let image = |class: &'static str, face| InstanceBuilder::new(class)
			.with_property("TextureContent", Content::from_uri("rbxassetid://1"))
			.with_property("Face", Enum::from_u32(face));
		model.child(part, image("Texture", 2).with_property("OffsetStudsU", -0.25f32));
		model.child(part, image("Decal", 0).with_property("UVOffset", Vector2::new(0.25, -0.5)));
		model.child(part, InstanceBuilder::new("Texture").with_property("TextureContent", Content::none()));
		let front = model.child(part, image("Texture", 5).with_property("StudsPerTileU", 0.125f32));
		let mut doc = model.into_document();
		let mut walk = KeptWalk::new(&doc, false);
		let initial = extract(&doc);
		assert_eq!(walk.scene().parts, initial.parts);
		let mut expected = initial.parts[0].decals.clone();
		assert_eq!(expected.iter().map(|d| d.face).collect::<Vec<_>>(), [2, 0, 5]);
		assert_eq!(expected[0].tiling.unwrap().offset_studs_u, -0.25);
		assert_eq!(expected[1].uv_offset, [0.25, -0.5]);
		let bounds = geometry::block().bounds;
		for (target, property, value, full) in [
			(front, "OffsetStudsV", Variant::Float32(-0.0625), false),
			(front, "StudsPerTileU", Variant::Float32(0.25), false),
			(mesh, "Scale", Variant::Vector3(Vector3::new(1.0, -0.5, 2.0)), true),
			(mesh, "Offset", Variant::Vector3(Vector3::new(-0.2, 0.1, 0.0)), true),
			(front, "Face", Variant::Enum(Enum::from_u32(3)), true),
			(front, "OffsetStudsV", Variant::Float32(0.125), false),
		] {
			match (property, &value) {
				("OffsetStudsV", Variant::Float32(v)) => expected[2].tiling.as_mut().unwrap().offset_studs_v = *v,
				("StudsPerTileU", Variant::Float32(v)) => expected[2].tiling.as_mut().unwrap().studs_per_tile_u = *v,
				("Face", _) => expected[2].face = 3,
				_ => {}
			}
			let mut changes = Changes::default();
			doc.dom.get_by_ref_mut(target).unwrap().properties.insert(ustr(property), value);
			changes.props.push((target, ustr(property)));
			walk.update_seen(&doc, &changes, None);
			let scene = walk.scene();
			assert_eq!(scene.parts, extract(&doc).parts, "{property}");
			let part = &scene.parts[0];
			assert_eq!(part.decals, expected, "{property}");
			let edits = &scene.live_edits.0.as_ref().unwrap().parts;
			assert_eq!(edits.len(), 1, "{property}");
			let (index, edit) = edits[0];
			assert_eq!((index, edit.full, edit.tiling), (0, full, !full), "{property}");
			let Geometry::Special { scale, offset, .. } = &part.geometry else { panic!("expected a block mesh") };
			let local = Affine3A::from_translation(*offset) * Affine3A::from_scale(thin_mesh_scale(part.size * scale.abs()));
			let (projection, _) = decal_projection_box(&local, bounds);
			assert_eq!(projection, local, "{property}");
			walk.update_seen(&doc, &Changes::default(), None);
			assert!(walk.scene().live_edits.0.as_ref().unwrap().parts.is_empty());
			assert_eq!(walk.scene().parts[0].decals, expected);
		}
	}

	#[test]
	fn decal_normal_signs_require_perpendicular_box_axes() {
		let turn = Affine3A::from_rotation_y(0.7) * Affine3A::from_rotation_x(0.4);
		for scale in [Vec3::ONE, Vec3::new(-1.0, 2.0, 30.0), Vec3::new(0.5, 2.0, 1.0)] {
			assert!(decal_box_preserves_normal_signs(&(turn * Affine3A::from_scale(scale))));
		}
		assert!(!decal_box_preserves_normal_signs(&Affine3A::from_scale(Vec3::new(1.0, 31.0, 1.0))));
		assert!(!decal_box_preserves_normal_signs(&Affine3A::from_scale(Vec3::new(0.0, 1.0, 1.0))));
		for shear in [-0.5, -2.0] {
			let mut frame = Affine3A::IDENTITY;
			frame.matrix3.z_axis.x = shear;
			// A +Z triangle has no +X vertex normal, yet Right passes the facing
			// test, and at the larger shear wins the dominant axis test too.
			let inverse = Mat4::from(frame).inverse();
			let world = inverse.transpose().transform_vector3(Vec3::Z).normalize();
			let normal = inverse.transform_vector3(world).normalize();
			assert!(normal.x > 1e-3);
			assert_eq!(normal.x > normal.z, shear == -2.0);
			assert!(!decal_box_preserves_normal_signs(&frame));
		}
	}

	#[test]
	fn only_an_exact_projection_box_uses_the_decal_object_position() {
		let scale = Affine3A::from_scale(Vec3::new(0.25, 2.0, 0.5));
		let offset = Affine3A::from_translation(Vec3::X * 65536.0) * scale;
		assert_eq!(decal_uv_mode(TEX_DECAL, &offset, &offset), UV_DECAL_LOCAL);
		assert_eq!(decal_uv_mode(TEX_DECAL | TEX_DECAL_BIND | TEX_DECAL_DOMINANT, &scale, &scale), UV_DECAL_LOCAL);
		for flags in [TEX_DECAL_MESH_UV, TEX_DECAL_MESH_UV | TEX_DECAL_FACE_ONLY] {
			assert_eq!(decal_uv_mode(TEX_DECAL | flags, &scale, &scale), UV_MESH);
		}
		// A union centered by part_mesh. Its object coordinates lose detail between vertices
		// that the world-space varying keeps, so projecting them after interpolation is unsafe.
		let center = Vec3::X * 65536.0;
		let local = scale * Affine3A::from_translation(-center);
		let bounds = (center - Vec3::splat(0.5), center + Vec3::splat(0.5));
		assert_eq!(transformed_bounds(&local, bounds), (Vec3::new(-0.125, -1.0, -0.25), Vec3::new(0.125, 1.0, 0.25)));
		assert_eq!(decal_projection_box(&local, bounds), (scale, Vec3::new(0.25, 2.0, 0.5)));
		assert_eq!(decal_uv_mode(TEX_DECAL | TEX_DECAL_DOMINANT, &local, &scale), UV_MESH);
		let projected = TEX_DECAL | TEX_DECAL_DOMINANT | TEX_DECAL_TILED;
		// Unit bounds work for centered MeshPart tiles and corner-anchored union tiles.
		for flags in [projected, projected | TEX_DECAL_CENTERED] {
			assert_eq!(decal_uv_mode(flags, &scale, &scale), UV_DECAL_LOCAL);
			assert_eq!(decal_uv_mode(flags, &scale, &Affine3A::from_scale(Vec3::new(0.5, 2.0, 0.5))), UV_MESH);
		}
		let mirrored = Affine3A::from_scale(Vec3::new(-0.25, 2.0, 0.5));
		assert_eq!(decal_uv_mode(TEX_DECAL, &mirrored, &scale), UV_MESH);
		let mut skewed = scale;
		skewed.matrix3.z_axis.x = 0.125;
		assert_eq!(decal_uv_mode(TEX_DECAL, &skewed, &scale), UV_MESH);
		let rotated = scale * Affine3A::from_rotation_z(std::f32::consts::FRAC_PI_2);
		assert_eq!(decal_uv_mode(TEX_DECAL, &rotated, &scale), UV_MESH);
	}

	#[test]
	fn an_offset_wedge_keeps_its_face_coordinates_during_playback() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::extract::{RootReuse, extract, extract_reusing, mesh_type};
		use crate::scene::playback::Playback;
		use super::live_gpu::{PartDiff, classify_part_diff};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Content, Enum, Vector2, Vector3};

		let mut model = ModelBuilder::new("Panel");
		let part = model.part(&PartSpec { size: Vec3::ONE, ..Default::default() });
		model.child(part, InstanceBuilder::new("SpecialMesh")
			.with_property("MeshType", Enum::from_u32(mesh_type::WEDGE))
			.with_property("Scale", Vector3::new(0.5, 1.0, 2.0))
			.with_property("Offset", Vector3::new(0.2, -0.1, 0.0)));
		let image = |class: &'static str| InstanceBuilder::new(class).with_property("TextureContent", Content::from_uri("rbxassetid://1")).with_property("Face", Enum::from_u32(2));
		model.child(part, image("Decal").with_name("Mark").with_property("UVOffset", Vector2::new(0.0, 0.0)));
		model.child(part, image("Texture").with_name("Tiles").with_property("StudsPerTileU", 1.0f32).with_property("StudsPerTileV", 2.0f32));
		let mut document = model.into_document();
		let playback: Playback = serde_json::from_value(serde_json::json!({"actions": [
			{"at": 1, "target": "Panel.Part", "set": {"Size": [0.5, 0.75, 1]}},
			{"at": 2, "target": "Panel.Part", "set": {"CFrame": [65536, 0, 0, 1, 0, 0, 0, 0, -1, 0, 1, 0]}},
			{"at": 2, "target": "Panel.Part.Tiles", "set": {"StudsPerTileU": 0.125, "StudsPerTileV": 0.25, "OffsetStudsU": 0.03125, "OffsetStudsV": -0.0625}},
			{"at": 3, "target": "Panel.Part.Tiles", "set": {"OffsetStudsU": -0.125}},
			{"at": 4, "target": "Panel.Part.Mark", "set": {"UVOffset": [0.25, -0.5]}}
		]})).unwrap();
		let bounds = geometry::wedge().bounds;
		let mut resolved = playback.resolve(&document).unwrap();
		let mut reuse = RootReuse::new(&document, &resolved.touched());
		assert_eq!(reuse.count(), 1);
		let mut last = extract(&document);
		let tiles = |cframe| PartDiff::Fast { cframe, tiling: true, transparency: false };
		for (time, diff) in [(0.0, PartDiff::Same), (1.25, PartDiff::Full), (2.25, tiles(true)), (3.25, tiles(false)), (3.5, PartDiff::Same), (4.25, PartDiff::Full), (0.0, PartDiff::Full)] {
			assert!(resolved.at(time));
			let undo = resolved.apply_state(&mut document).unwrap();
			let scene = extract_reusing(&document, &mut reuse, &undo);
			assert_eq!(scene.parts, extract(&document).parts, "at {time}");
			let part = &scene.parts[0];
			assert!(classify_part_diff(&last.parts[0], part) == diff, "at {time}");
			let Geometry::Special { offset, scale, .. } = &part.geometry else { panic!("expected a wedge") };
			let local = Affine3A::from_translation(*offset) * Affine3A::from_scale(part.size * *scale);
			let (projection, size) = decal_projection_box(&local, bounds);
			assert_eq!(Vec3::from(part.cframe.translation).x, if time < 2.0 { 0.0 } else { 65536.0 });
			assert_eq!(size, if time < 1.0 { Vec3::new(0.5, 1.0, 2.0) } else { Vec3::new(0.25, 0.75, 2.0) });
			for flags in [TEX_DECAL, TEX_DECAL | TEX_DECAL_TILED] {
				assert_eq!(decal_uv_mode(flags, &local, &projection), UV_DECAL_LOCAL);
			}
			assert_eq!(part.decals[0].uv_offset, if time < 4.0 { [0.0; 2] } else { [0.25, -0.5] });
			let t = part.decals[1].tiling.unwrap();
			let expected = if time < 2.0 { [1.0, 2.0, 0.0, 0.0] } else { [0.125, 0.25, if time < 3.0 { 0.03125 } else { -0.125 }, -0.0625] };
			assert_eq!([t.studs_per_tile_u, t.studs_per_tile_v, t.offset_studs_u, t.offset_studs_v], expected);
			undo.restore(&mut document);
			last = scene;
		}
	}

	// A quarter-stud face spans 128 pixels. Both ends are represented exactly at either
	// translation, but a world-space f32 in between can lose several pixels of phase.
	#[test]
	fn translating_the_camera_and_part_together_preserves_the_face_image() {
		use crate::render::fixture_state::file_uri;

		let (state, renderer) = offline_renderer("decal-local");
		let path = state.path().join("stripes.png");
		// An asymmetric sequence distinguishes reversal, and a half-stripe offset distinguishes
		// a missing offset from the requested positive shift.
		let row: Vec<u8> = (0..64).flat_map(|x| if b"rbrbbrrb"[x / 8] == b'r' { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
		crate::output::write_png(&path, 64, 64, &row.repeat(64), false).unwrap();
		let draw = |x: f32, tiled: bool, viewport: bool| {
			let mut model = crate::scene::build::ModelBuilder::new("Plate");
			model.part(&crate::scene::build::PartSpec { cframe: Affine3A::from_translation(Vec3::X * x), size: Vec3::splat(0.25), cast_shadow: false, ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(0.7), environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
			if viewport {
				scene.in_viewport_frame(crate::scene::environment::ViewportLighting { ambient: Vec3::ONE, light_color: Vec3::ZERO, light_direction: Vec3::NEG_Z, sky: None });
			}
			let tiling = tiled.then_some(crate::scene::Tiling { studs_per_tile_u: 0.125, studs_per_tile_v: 0.25, offset_studs_u: 0.0078125, offset_studs_v: 0.0 });
			Arc::make_mut(&mut scene.parts[0]).decals.push(crate::scene::Decal {
				surface: Default::default(),
				face: 2,
				texture: file_uri(&path),
				color: Vec3::ONE,
				transparency: 0.0,
				z_index: 1,
				tiling,
				uv_offset: [0.0; 2],
				uv_scale: [1.0; 2],
			});
			let view = ViewRequest { width: 256, height: 256, camera: CameraSpec::CFrame { components: [x, 0.0, 0.375, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 90.0, near: Some(0.1) }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
			let (images, stats) = renderer.render(&scene, &[view]).unwrap();
			assert!(!stats.missing.iter().any(|reason| reason.contains("stripes.png")), "{:?}", stats.missing);
			let row = &images[0].rgba[(128 * 256 + 72) * 4..(128 * 256 + 184) * 4];
			// Check the known colors at stripe centers independently of translation. The tiled
			// samples start at column 79, on stripe 2 with the offset and stripe 1 without it.
			let (first, stride, expected) = if tiled { (7, 8, "rbbrrbrbrbbrrb") } else { (0, 16, "rbrbbrr") };
			for (i, color) in expected.bytes().enumerate() {
				let at = 4 * (first + i * stride);
				let (red, blue) = (row[at], row[at + 2]);
				assert!(red.abs_diff(blue) > 60 && (red > blue) == (color == b'r'), "x {x}, tiled {tiled}, viewport {viewport}, sample {i}: {red} {blue}");
			}
			row.to_vec()
		};
		for (tiled, viewport) in [(false, false), (true, false), (true, true)] {
			let near = draw(0.0, tiled, viewport);
			let far = draw(65536.0, tiled, viewport);
			let red = near.iter().step_by(4);
			assert!(red.clone().max().unwrap() - red.min().unwrap() > 100, "missing stripes");
			for (i, (a, b)) in near.iter().zip(&far).enumerate() {
				assert!(a.abs_diff(*b) <= 3, "tiled {tiled}, viewport {viewport}, column {}, channel {}: {a} vs {b}", 72 + i / 4, i % 4);
			}
		}
	}

	/// A Decal's UVOffset and UVScale map the face's uv to its image's as uv * UVScale + UVOffset (Studio,
	/// 4-stud blocks with one Front decal at these five pairs): a red square over the middle of an
	/// otherwise clear image, on an 8-stud plate's front seen head-on, lands where that puts it, the face
	/// still bounding it.
	#[test]
	fn a_decals_uv_offset_and_scale_map_the_face_to_its_image() {
		let (state, renderer) = offline_renderer("decal-uv");
		// a 64-texel image, clear but for an opaque red square from 0.375 to 0.625 on both axes
		let (side, low, high) = (64u32, 0.375f32, 0.625f32);
		let inside = |texel: u32| (low..high).contains(&((texel as f32 + 0.5) / side as f32));
		let rgba: Vec<u8> = (0..side * side).flat_map(|index| if inside(index % side) && inside(index / side) { [255, 0, 0, 255] } else { [0; 4] }).collect();
		let mut image = r_object_image::Image::from_rgba8(side, side, rgba);
		r_object_image::generate_mips_with(&mut image, r_object_image::MipFilter::Triangle, true);
		let path = state.path().join("square.tex");
		assert!(texture_files::write(&path, &image, TextureUse::Color));
		let uri = "rbxassetid://454545";
		let key = uri.to_string();
		let _texture = renderer.textures.get_or_load(&(content_key(&key), TextureUse::Color), || texture_files::open(&path, &key).ok_or_else(|| anyhow!("the texture file"))).unwrap();
		// the plate's front 9.5 studs from the camera: its half width in pixels
		let (size, distance) = (128u32, 10.0f32);
		let half = 4.0 / ((distance - 0.5) * 35f32.to_radians().tan()) * size as f32 * 0.5;
		let face = |pixel: u32| (pixel as f32 + 0.5 - (size as f32 * 0.5 - half)) / (2.0 * half);
		let request = ViewRequest { width: size, height: size, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -distance], target: [0.0; 3], fov: 70.0 }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
		for (offset, scale) in [([0.0, 0.0], [1.0, 1.0]), ([0.0, 0.0], [2.0, 2.0]), ([0.25, 0.0], [1.0, 1.0]), ([0.0, 0.5], [1.0, 0.75]), ([-0.37, -0.22], [1.5, 1.5])] {
			let mut model = crate::scene::build::ModelBuilder::new("Plate");
			model.part(&crate::scene::build::PartSpec { name: "Plate".into(), size: Vec3::new(8.0, 8.0, 1.0), ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			Arc::make_mut(&mut scene.parts[0]).decals.push(crate::scene::Decal { surface: Default::default(), face: 5, texture: uri.into(), color: Vec3::ONE, transparency: 0.0, z_index: 1, tiling: None, uv_offset: offset, uv_scale: scale });
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			// the red pixels' extent in the face's uv (u to the right, v down): min u, min v, max u, max v
			let mut extent = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
			for (index, pixel) in images[0].rgba.chunks(4).enumerate() {
				let (red, rest) = (pixel[0] as f32, pixel[1].max(pixel[2]) as f32);
				if red > 60.0 && red > 2.0 * rest {
					let (u, v) = (face(index as u32 % size), face(index as u32 / size));
					extent = [extent[0].min(u), extent[1].min(v), extent[2].max(u), extent[3].max(v)];
				}
			}
			let expected: [f32; 4] = std::array::from_fn(|i| ((if i < 2 { low } else { high } - offset[i % 2]) / scale[i % 2]).clamp(0.0, 1.0));
			assert!(extent.iter().zip(expected).all(|(got, want)| (got - want).abs() < 0.04), "UVOffset {offset:?} UVScale {scale:?}: the square over {extent:?} of the face, expected {expected:?}");
		}
	}

	/// Which way a Decal's and a Texture's image runs on each face of a block (fixtures/decal-faces.luau in a
	/// Roblox 0.747 client): an image in four colours (red top left, green top right, blue bottom left, yellow
	/// bottom right) seen head-on reads upright on the four sides with the view's up along +Y, and turned half
	/// round on Top and Bottom with the view's up along -Z (its top points to +Z on both).
	#[test]
	fn decals_and_textures_face_each_side_as_a_client_shows_them() {
		let (state, renderer) = offline_renderer("decal-faces");
		let side = 64u32;
		let quadrant = |x: u32, y: u32| match (x >= side / 2, y >= side / 2) {
			(false, false) => [255, 0, 0, 255],
			(true, false) => [0, 255, 0, 255],
			(false, true) => [0, 0, 255, 255],
			(true, true) => [255, 255, 0, 255],
		};
		let rgba: Vec<u8> = (0..side * side).flat_map(|index| quadrant(index % side, index / side)).collect();
		let mut image = r_object_image::Image::from_rgba8(side, side, rgba);
		r_object_image::generate_mips_with(&mut image, r_object_image::MipFilter::Triangle, true);
		let path = state.path().join("quadrants.tex");
		assert!(texture_files::write(&path, &image, TextureUse::Color));
		let uri = "rbxassetid://464646";
		let key = uri.to_string();
		let _texture = renderer.textures.get_or_load(&(content_key(&key), TextureUse::Color), || texture_files::open(&path, &key).ok_or_else(|| anyhow!("the texture file"))).unwrap();
		let environment = crate::scene::Environment { brightness: 0.0, ambient: Vec3::splat(0.7), outdoor_ambient: Vec3::ZERO, environment_diffuse_scale: 0.0, environment_specular_scale: 0.0, global_shadows: false, ..Default::default() };
		// the colours at the view's upper left, upper right, lower left and lower right of the face's middle
		let expected = ["rgby", "ybgr", "rgby", "rgby", "ybgr", "rgby"];
		let name = |pixel: &[u8]| match (pixel[0] > 60, pixel[1] > 60, pixel[2] > 60) {
			(true, false, false) => 'r',
			(false, true, false) => 'g',
			(false, false, true) => 'b',
			(true, true, false) => 'y',
			_ => '?',
		};
		let size = 64u32;
		for tiled in [false, true] {
			for (face, want) in expected.iter().enumerate() {
				let normal = Vec3::from(geometry::FACE_BASIS[face][0]);
				let up = if normal.y.abs() > 0.5 { Vec3::NEG_Z } else { Vec3::Y };
				let right = up.cross(normal);
				let eye = normal * 10.0;
				let components = [eye.x, eye.y, eye.z, right.x, up.x, normal.x, right.y, up.y, normal.y, right.z, up.z, normal.z];
				let request = ViewRequest { width: size, height: size, camera: CameraSpec::CFrame { components, fov: 70.0, near: None }, background: Background::Color([0.0; 3]), bloom: false, ..Default::default() };
				let mut model = crate::scene::build::ModelBuilder::new("Block");
				model.part(&crate::scene::build::PartSpec { name: "Block".into(), size: Vec3::splat(4.0), color: [40, 40, 40], cast_shadow: false, ..Default::default() });
				let mut scene = crate::scene::extract::extract(&model.into_document());
				scene.environment = environment.clone();
				// a Texture of one tile the face's size shows the image as the Decal does
				let tiling = tiled.then_some(crate::scene::Tiling { studs_per_tile_u: 4.0, studs_per_tile_v: 4.0, offset_studs_u: 0.0, offset_studs_v: 0.0 });
				Arc::make_mut(&mut scene.parts[0]).decals.push(crate::scene::Decal { surface: Default::default(), face: face as u32, texture: uri.into(), color: Vec3::ONE, transparency: 0.0, z_index: 1, tiling, uv_offset: [0.0; 2], uv_scale: [1.0; 2] });
				let (images, _) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
				// the face spans 2 / (8 tan 35°) of the half view, about 11 pixels each way: read 5 pixels out
				let at = |x: u32, y: u32| name(&images[0].rgba[((y * size + x) * 4) as usize..][..3]);
				let (low, high) = (size / 2 - 5, size / 2 + 4);
				let got: String = [at(low, low), at(high, low), at(low, high), at(high, high)].into_iter().collect();
				assert_eq!(got, *want, "{} on face {face} (Enum.NormalId order)", if tiled { "a Texture" } else { "a Decal" });
			}
		}
	}
