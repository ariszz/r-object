	use super::*;
	use crate::render::fixture_state::{FixtureState, read_rgba};

	#[test]
	fn fill_inside_and_a_two_pixel_outline_across_the_edge() {
		// a 6 x 6 image; the mask covers pixels 1..=4 in both directions
		let (w, h) = (6usize, 6usize);
		let mut mask = vec![0u8; w * h];
		for y in 1..5 {
			for x in 1..5 {
				mask[y * w + x] = 1;
			}
		}
		let style = Highlight { parts: vec![0], fill_color: glam::Vec3::new(1.0, 0.0, 0.0), fill_transparency: 0.5, outline_color: glam::Vec3::ONE, outline_transparency: 0.0, depth_mode: 0 };
		let mut rgba = vec![100u8; w * h * 4];
		for pixel in rgba.chunks_exact_mut(4) {
			pixel[3] = 255;
		}
		composite(&mut rgba, w as u32, h as u32, &mask, std::slice::from_ref(&style));
		let at = |x: usize, y: usize| &rgba[(y * w + x) * 4..(y * w + x) * 4 + 3];
		// the mask's interior is filled: lerp(100, 255, 0.5) and lerp(100, 0, 0.5)
		assert_eq!(at(2, 2), [178, 50, 50]);
		// its edge pixels and the ones just outside them are the outline
		for (x, y) in [(1, 2), (0, 2), (4, 3), (5, 3), (5, 2), (2, 1), (2, 0), (3, 4), (3, 5)] {
			assert_eq!(at(x, y), [255, 255, 255], "({x}, {y})");
		}
		// a corner's diagonal neighbour is not (a cross kernel)
		assert_eq!(at(0, 0), [100, 100, 100]);
	}

	/// The outline band is one layer of the fill and the outline (a Roblox client's cubes before walls
	/// of their own colour: red fill, green outline; vfx-highlight-edges: red fill, white outline).
	#[test]
	fn an_almost_transparent_outline_shows_the_fill_under_its_band() {
		let (w, h) = (6usize, 6usize);
		let mut mask = vec![0u8; w * h];
		for y in 1..5 {
			for x in 1..5 {
				mask[y * w + x] = 1;
			}
		}
		let run = |background: u8, fill: [f32; 3], fill_transparency: f32, outline: [f32; 3], outline_transparency: f32| {
			let style = Highlight { parts: vec![0], fill_color: glam::Vec3::from(fill), fill_transparency, outline_color: glam::Vec3::from(outline), outline_transparency, depth_mode: 0 };
			let mut rgba = vec![background; w * h * 4];
			for alpha in rgba.iter_mut().skip(3).step_by(4) {
				*alpha = 255;
			}
			composite(&mut rgba, w as u32, h as u32, &mask, std::slice::from_ref(&style));
			let at = |x: usize, y: usize| [rgba[(y * w + x) * 4], rgba[(y * w + x) * 4 + 1], rgba[(y * w + x) * 4 + 2]];
			// the band's pixel inside the edge and the one past it alike; the interior is the fill alone
			assert_eq!(at(1, 2), at(0, 2));
			(at(0, 2), at(2, 2))
		};
		let (red, green, white) = ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]);
		// a white outline at 0.9 and 0.99 over an opaque red fill: the outline's opacity's square root
		assert_eq!(run(0, red, 0.0, white, 0.9).0, [255, 81, 81]);
		assert_eq!(run(0, red, 0.0, white, 0.99).0, [255, 25, 25]);
		// the client's values over black, gray 70 and white 168 (within 1)
		let near = |got: [u8; 3], want: [u8; 3]| got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1);
		assert!(near(run(0, red, 0.25, green, 0.5).0, [110, 156, 0]), "{:?}", run(0, red, 0.25, green, 0.5).0);
		assert!(near(run(0, red, 0.5, green, 0.75).0, [90, 90, 0]));
		assert!(near(run(70, red, 0.5, green, 0.9).0, [149, 92, 35]), "{:?}", run(70, red, 0.5, green, 0.9).0);
		assert!(near(run(168, red, 0.75, green, 0.9).0, [176, 167, 127]), "{:?}", run(168, red, 0.75, green, 0.9).0);
		// a half-transparent fill under a half-transparent outline shows the outline alone, and no
		// outline leaves the fill on the band (and the interior to the fill)
		assert!(near(run(77, red, 0.5, green, 0.5).0, [38, 166, 38]));
		let (band, inside) = run(57, red, 0.5, green, 1.0);
		assert!(near(band, [156, 28, 28]) && band == inside, "{band:?} {inside:?}");
	}

	/// A Highlight's silhouette sits MASK_OFFSET (1/8 px right, 3/8 px down) off the part's own, as a Roblox client
	/// 0.747 draws it (the scene board's Highlight cases): a block's top and left edges are moved across one pixel in
	/// 16 steps, and each step's first row and column of the Highlight's mask (an opaque fill, no outline: its band is the
	/// fill, one pixel past the mask) are set against the part's own in the id output. The mask's top edge is a row
	/// behind the part's for 3/8 of the steps and its left edge a column behind for 1/8, and never ahead. Before, two
	/// of four samples at twice the resolution put the mask a row and a column ahead for a quarter of the steps.
	#[test]
	fn a_highlights_silhouette_sits_an_eighth_right_and_three_eighths_down() {
		use glam::{Affine3A, Vec3};

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};

		let state = FixtureState::new("highlight-offset");
		let renderer = state.renderer();
		let size = 64u32;
		let (eye, fov) = (20.0f32, 30.0f32);
		// a pixel's size at the block's front face (z = 0.5)
		let pixel = 2.0 * (eye - 0.5) * (fov.to_radians() * 0.5).tan() / size as f32;
		let view = ViewRequest { width: size, height: size, msaa: 1, bloom: false, ids: true, background: Background::Color([0.0; 3]), camera: CameraSpec::LookAt { eye: [0.0, 0.0, eye], target: [0.0; 3], fov }, ..Default::default() };
		let (mut behind, mut ahead) = ([0; 2], [0; 2]);
		for step in 0..16 {
			// its top-left corner at pixel (20, 20), moved right and down by (step + 1/2) / 16 px
			let shift = (step as f32 + 0.5) / 16.0 * pixel;
			let mut model = ModelBuilder::new("Offset");
			model.part(&PartSpec { name: "Block".into(), size: Vec3::new(40.0 * pixel, 40.0 * pixel, 1.0), cframe: Affine3A::from_translation(Vec3::new(8.0 * pixel + shift, -8.0 * pixel - shift, 0.0)), color: [40, 40, 40], ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.highlights = vec![Highlight { parts: vec![0], fill_color: Vec3::new(1.0, 0.0, 0.0), fill_transparency: 0.0, outline_color: Vec3::ONE, outline_transparency: 1.0, depth_mode: 0 }];
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&view)).expect("a render");
			let (rgba, ids) = (&images[0].rgba, images[0].ids.as_ref().expect("the id output"));
			let red = |x: usize, y: usize| rgba[(y * size as usize + x) * 4..][..3] == [255, 0, 0];
			let part = |x: usize, y: usize| ids[y * size as usize + x] != 0;
			let first = |at: &dyn Fn(usize) -> bool| (0..size as usize).find(|&i| at(i)).expect("the block in view") as i32;
			// down column 40 and along row 40, away from the corner; the band reaches one pixel past the mask
			let mask = [first(&|x| red(x, 40)) + 1, first(&|y| red(40, y)) + 1];
			let own = [first(&|x| part(x, 40)), first(&|y| part(40, y))];
			for axis in 0..2 {
				behind[axis] += (mask[axis] == own[axis] + 1) as u32;
				ahead[axis] += (mask[axis] < own[axis]) as u32;
				assert!(mask[axis] - own[axis] <= 1, "step {step}: the mask's edge {} px behind on axis {axis}", mask[axis] - own[axis]);
			}
		}
		assert_eq!(ahead, [0, 0], "the mask's edge ahead of the part's");
		assert_eq!(behind, [2, 6], "steps whose mask edge is a pixel behind the part's, left edge and top edge (of 16)");
	}

	/// A kept image (ViewRequest::texture: r-interface play's window draws the world so) shows its Highlights as the same view
	/// read back does, pixel for pixel: their fill, their outline band over the part and the pixel past its edge, over an
	/// opaque background and over a clear one whose edge pixels are see-through.
	#[test]
	fn a_kept_image_shows_its_highlights_as_a_read_back_one() {
		use glam::Vec3;

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ClipKept, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};

		let state = FixtureState::new("kept-highlight");
		let renderer = state.renderer();
		let mut model = ModelBuilder::new("KeptHighlight");
		model.part(&PartSpec { name: "Box".into(), size: Vec3::new(4.0, 3.0, 2.0), color: [40, 90, 200], ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let plain = scene.clone();
		scene.highlights = vec![Highlight { parts: vec![0], fill_color: Vec3::new(0.1, 0.9, 0.3), fill_transparency: 0.55, outline_color: Vec3::new(1.0, 0.95, 0.2), outline_transparency: 0.3, depth_mode: 0 }];
		let read = |rgba: &[u8], texture: &wgpu::Texture| {
			let shown = read_rgba(&renderer.gpu, texture);
			assert_eq!(shown.len(), rgba.len());
			shown.iter().zip(rgba).filter(|(a, b)| a != b).count()
		};
		for (background, msaa) in [(Background::Color([0.0, 0.0, 0.0]), 1), (Background::Transparent, 4)] {
			let view = |texture: bool| ViewRequest {
				width: 64,
				height: 64,
				msaa,
				bloom: false,
				texture,
				background,
				camera: CameraSpec::LookAt { eye: [3.0, 2.0, -8.0], target: [0.0; 3], fov: 50.0 },
				..Default::default()
			};
			let (unlit, _) = renderer.render_kept(&plain, &[view(false)], &ClipKept::live()).expect("a view without the Highlight");
			let (read_back, _) = renderer.render_kept(&scene, &[view(false)], &ClipKept::live()).expect("a view read back");
			let changed = unlit[0].rgba.chunks_exact(4).zip(read_back[0].rgba.chunks_exact(4)).filter(|(a, b)| a != b).count();
			assert!(changed > 200, "{background:?}: the Highlight is in the read-back image ({changed} pixels)");
			if msaa > 1 {
				let see_through = read_back[0].rgba.chunks_exact(4).filter(|pixel| pixel[3] > 0 && pixel[3] < 255).count();
				assert!(see_through > 0, "the clear background's edge pixels are see-through");
			}
			let (mut kept, _) = renderer.render_kept(&scene, &[view(true)], &ClipKept::live()).expect("a kept view");
			let texture = kept.pop().and_then(|image| image.texture).expect("the kept image's texture");
			assert_eq!(read(&read_back[0].rgba, &texture), 0, "{background:?}: the kept image shows what the read-back one does");
			renderer.give_back(texture);
		}
	}

	/// Measured on Roblox client 0.748: a camera inside a single-sided Part sees neither that part's
	/// Highlight (AlwaysOnTop or Occluded) nor Highlight occlusion from its back faces; a
	/// DoubleSided part draws its Highlight and occludes Highlights behind it from inside.
	#[test]
	fn camera_inside_single_sided_part_culls_highlight_and_highlight_occlusion() {
		use std::sync::Arc;

		use glam::{Affine3A, Vec3};

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};

		let state = FixtureState::new("inside-highlight");
		let renderer = state.renderer();

		let mut model = ModelBuilder::new("InsideHighlight");
		model.part(&PartSpec { name: "Enclosure".into(), size: Vec3::splat(4.0), color: [0, 0, 255], ..Default::default() });
		model.part(&PartSpec { name: "Backdrop".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -10.0)), size: Vec3::new(40.0, 40.0, 1.0), color: [255, 0, 0], ..Default::default() });
		let base = crate::scene::extract::extract(&model.into_document());
		let enclosure = base.parts.iter().position(|part| part.path.ends_with("Enclosure")).unwrap();
		let backdrop = base.parts.iter().position(|part| part.path.ends_with("Backdrop")).unwrap();

		let view = ViewRequest {
			width: 64,
			height: 64,
			msaa: 1,
			bloom: false,
			background: Background::Sky,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: [0.0, 0.0, -10.0], fov: 70.0 },
			..Default::default()
		};
		let center = (32 * 64 + 32) * 4;
		let blue_highlight = |depth_mode: u32| Highlight {
			parts: vec![enclosure],
			fill_color: Vec3::new(0.0, 0.0, 1.0),
			fill_transparency: 0.0,
			outline_color: Vec3::new(0.0, 0.0, 1.0),
			outline_transparency: 1.0,
			depth_mode,
		};
		let cyan_occluded = Highlight {
			parts: vec![backdrop],
			fill_color: Vec3::new(0.0, 1.0, 1.0),
			fill_transparency: 0.0,
			outline_color: Vec3::new(0.0, 1.0, 1.0),
			outline_transparency: 1.0,
			depth_mode: 1,
		};

		// 1. Single-sided enclosure with AlwaysOnTop blue Highlight + Backdrop with Occluded cyan Highlight:
		//    enclosure's back faces must draw no blue Highlight and must NOT occlude Backdrop's Highlight.
		for depth_mode in [0u32, 1u32] {
			let mut scene = base.clone();
			scene.highlights = vec![blue_highlight(depth_mode), cyan_occluded.clone()];
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&view)).expect("single-sided highlight render");
			let rgb = &images[0].rgba[center..center + 3];
			assert_eq!(rgb, [0, 255, 255], "depth_mode={depth_mode}: expected unoccluded cyan backdrop, got {rgb:?}");
		}

		// 2. DoubleSided enclosure with AlwaysOnTop blue Highlight: back faces DO draw pure blue.
		let mut double_hl = base.clone();
		Arc::make_mut(&mut double_hl.parts[enclosure]).double_sided = true;
		double_hl.highlights = vec![blue_highlight(0)];
		let (images, _) = renderer.render(&double_hl, std::slice::from_ref(&view)).expect("double-sided highlight render");
		assert_eq!(&images[0].rgba[center..center + 3], [0, 0, 255]);

		// 3. DoubleSided enclosure without Highlight in front of Backdrop with Occluded cyan Highlight:
		//    DoubleSided back faces DO occlude Backdrop's Highlight.
		let mut double_occ = base.clone();
		Arc::make_mut(&mut double_occ.parts[enclosure]).double_sided = true;
		double_occ.highlights = vec![cyan_occluded];
		let (images, _) = renderer.render(&double_occ, std::slice::from_ref(&view)).expect("double-sided occlusion render");
		let rgb = &images[0].rgba[center..center + 3];
		assert!(rgb[2] > 100 && rgb[1] < 80, "expected DoubleSided enclosure to occlude cyan backdrop highlight, got {rgb:?}");

	}

	/// Measured on Roblox client 0.748.0.7481526:
	/// - Built-in primitive `SpecialMesh`es (`Brick`, `Wedge`, `Sphere`, `Cylinder`, `Head`) apply
	///   `abs(Scale)`: negative axes never mirror them or turn them inside-out in main, Highlight,
	///   or `--ids` passes (an inner box stays hidden from outside, back faces stay culled inside).
	/// - `SpecialMesh` `FileMesh` applies signed `Scale` with standard back-face culling: odd
	///   negative axes invert triangle winding across main, Highlight, and `--ids` passes (front
	///   culled, back drawn).
	#[test]
	fn negative_scale_special_mesh_matches_roblox_culling() {
		use glam::{Affine3A, Vec3};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{ContentId, Enum, Vector3};

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};

		let state = FixtureState::new("neg-scale-special");
		let renderer = state.renderer();

		let outside_view = ViewRequest {
			width: 64,
			height: 64,
			msaa: 1,
			bloom: false,
			ids: true,
			background: Background::Sky,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0, 0.0, 0.0], fov: 60.0 },
			..Default::default()
		};
		let inside_view = ViewRequest {
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, 0.0], target: [0.0, 0.0, -10.0], fov: 60.0 },
			..outside_view.clone()
		};
		let center = 32 * 64 + 32;

		// 1. Primitive SpecialMesh Brick with Scale = (-1, 1, 1) around a yellow inner box:
		//    must stay right-side-out (outer blue face hides inner yellow box in RGBA, Highlight,
		//    and part_ids; from inside, back faces cull to show red wall).
		let mut model = ModelBuilder::new("NegPrimitive");
		let outer = model.part(&PartSpec { name: "Outer".into(), size: Vec3::splat(4.0), color: [0, 0, 255], ..Default::default() });
		model.child(
			outer,
			InstanceBuilder::new("SpecialMesh")
				.with_property("MeshType", Enum::from_u32(crate::scene::extract::mesh_type::BRICK))
				.with_property("Scale", Vector3::new(-1.0, 1.0, 1.0)),
		);
		model.part(&PartSpec { name: "Inner".into(), size: Vec3::splat(1.5), color: [255, 255, 0], ..Default::default() });
		model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -15.0)), size: Vec3::new(60.0, 60.0, 1.0), color: [255, 0, 0], ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let outer_idx = scene.parts.iter().position(|p| p.path.ends_with("Outer")).unwrap();
		let wall_idx = scene.parts.iter().position(|p| p.path.ends_with("Wall")).unwrap();
		scene.highlights = vec![Highlight {
			parts: vec![outer_idx],
			fill_color: Vec3::new(0.0, 1.0, 0.0),
			fill_transparency: 0.0,
			outline_color: Vec3::new(0.0, 1.0, 0.0),
			outline_transparency: 1.0,
			depth_mode: 1, // Occluded
		}];
		let (images, _) = renderer.render(&scene, &[outside_view.clone(), inside_view]).expect("primitive render");
		assert_eq!(images[0].ids.as_ref().unwrap()[center], outer_idx as u32 + 1, "negative-scale primitive Brick must not cull its front face in part_ids");
		assert_eq!(&images[0].rgba[center * 4..center * 4 + 3], [0, 255, 0], "Occluded Highlight must cover Outer's front face (not Inner behind it)");
		assert_eq!(images[1].ids.as_ref().unwrap()[center], wall_idx as u32 + 1, "negative-scale primitive Brick must still cull back faces from inside");
		let in_rgb = &images[1].rgba[center * 4..center * 4 + 3];
		assert!(in_rgb[0] > 120 && in_rgb[1] < 40, "from inside, red wall should show through culled back faces, got {in_rgb:?}");

		// 2. Single-sided FileMesh quad (CCW facing +Z) with Scale = (-4, 4, 4) vs (4, 4, 4):
		//    signed Scale mirrors vertices and flips winding, so (-4, 4, 4) is culled from +Z
		//    in RGBA, Highlight, and part_ids, and visible from -Z.
		let quad_mesh = state.path().join("quad.mesh");
		let v = |x: i32, y: i32| format!("[{x},{y},0][0,0,1][0,0,0]");
		let faces = [(-1, -1), (1, -1), (1, 1), (-1, -1), (1, 1), (-1, 1)].map(|(x, y)| v(x, y)).concat();
		std::fs::write(&quad_mesh, format!("version 1.01\n2\n{faces}\n")).unwrap();
		let back_view = ViewRequest {
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0, 0.0, 0.0], fov: 60.0 },
			..outside_view.clone()
		};
		let mut fm = ModelBuilder::new("NegFileMesh");
		let q = fm.part(&PartSpec { name: "Quad".into(), size: Vec3::splat(4.0), color: [0, 0, 255], ..Default::default() });
		fm.child(
			q,
			InstanceBuilder::new("SpecialMesh")
				.with_property("MeshType", Enum::from_u32(crate::scene::extract::mesh_type::FILE_MESH))
				.with_property("MeshId", ContentId::from(quad_mesh.display().to_string()))
				.with_property("Scale", Vector3::new(-4.0, 4.0, 4.0)),
		);
		let mut fm_scene = crate::scene::extract::extract(&fm.into_document());
		let q_idx = fm_scene.parts.iter().position(|p| p.path.ends_with("Quad")).unwrap();
		fm_scene.highlights = vec![Highlight {
			parts: vec![q_idx],
			fill_color: Vec3::new(0.0, 1.0, 0.0),
			fill_transparency: 0.0,
			outline_color: Vec3::new(0.0, 1.0, 0.0),
			outline_transparency: 1.0,
			depth_mode: 0, // AlwaysOnTop
		}];
		let (images, _) = renderer.render(&fm_scene, &[outside_view, back_view]).expect("filemesh render");
		assert_eq!(images[0].ids.as_ref().unwrap()[center], 0, "FileMesh with odd negative scale must flip winding (culled from +Z)");
		assert_ne!(&images[0].rgba[center * 4..center * 4 + 3], [0, 255, 0], "culled front of negative-scale FileMesh must draw no Highlight");
		assert_eq!(images[1].ids.as_ref().unwrap()[center], q_idx as u32 + 1, "FileMesh with odd negative scale must draw from -Z in part_ids");
		assert_eq!(&images[1].rgba[center * 4..center * 4 + 3], [0, 255, 0], "FileMesh with odd negative scale must draw Highlight from -Z");

	}

	/// A part of a Humanoid's model takes a Highlight at any Transparency under 1 and none at 1, Glass too; a part
	/// alone none past scene::OPAQUE_TRANSPARENCY, an invisible Glass one at 1 (fixtures/character-transparency.luau
	/// "hl" in a Roblox 0.747 client: a character's cards filled from 0.015 to 0.999, the HumanoidRootPart itself
	/// too; its Glass card at 1 not, where a Glass part alone is).
	#[test]
	fn a_characters_parts_take_a_highlight_under_transparency_1() {
		use glam::{Affine3A, Vec3};

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;

		let state = FixtureState::new("character-highlight");
		let renderer = state.renderer();
		// a card 3 studs across before a green wall, alone or in a character, under a Highlight filled blue: whether the
		// card's middle is the fill
		let filled = |name: &str, held: bool, transparency: f32, glass: bool| {
			let mut model = ModelBuilder::new("Highlighted");
			let part = model.part(&PartSpec { name: name.into(), size: Vec3::new(3.0, 3.0, 0.5), color: [220, 40, 40], material: if glass { crate::scene::extract::GLASS } else { 256 }, transparency, ..Default::default() });
			// the Highlight's Model holds the card (in its character) and not the wall
			let lit = model.child(model.model, InstanceBuilder::new("Model").with_name("Lit"));
			model.child(lit, InstanceBuilder::new("Highlight").with_property("FillColor", rbx_dom_weak::types::Color3::new(0.0, 0.0, 1.0)).with_property("FillTransparency", 0.0f32).with_property("OutlineTransparency", 1.0f32).with_property("DepthMode", rbx_dom_weak::types::Enum::from_u32(1)));
			let holder = if held {
				let character = model.child(lit, InstanceBuilder::new("Model").with_name("Avatar"));
				model.child(character, InstanceBuilder::new("Humanoid"));
				character
			} else {
				lit
			};
			model.dom.transfer_within(part, holder);
			model.part(&PartSpec { name: "Wall".into(), cframe: Affine3A::from_translation(Vec3::new(0.0, 0.0, -5.0)), size: Vec3::new(20.0, 20.0, 1.0), color: [40, 150, 40], material: 272, ..Default::default() });
			let scene = crate::scene::extract::extract(&model.into_document());
			let size = 32u32;
			let view = ViewRequest { width: size, height: size, msaa: 1, bloom: false, background: Background::Color([0.0; 3]), camera: CameraSpec::LookAt { eye: [0.0, 0.0, 20.0], target: [0.0; 3], fov: 20.0 }, ..Default::default() };
			let (images, _) = renderer.render(&scene, std::slice::from_ref(&view)).expect("a render");
			let at = ((size / 2 * size + size / 2) * 4) as usize;
			images[0].rgba[at..at + 3] == [0, 0, 255]
		};
		// (name, in a character, Transparency, Glass, filled)
		let cards = [
			("Card", false, 0.5, false, false),
			("Card", true, 0.5, false, true),
			("Card", true, 0.999, false, true),
			("HumanoidRootPart", true, 0.75, false, true),
			("Card", true, 1.0, false, false),
			("Card", true, 1.0, true, false),
			("Card", false, 1.0, true, true),
		];
		for (name, held, transparency, glass, expected) in cards {
			assert_eq!(filled(name, held, transparency, glass), expected, "{name} {} at Transparency {transparency}{}", if held { "in a character" } else { "alone" }, if glass { " of Glass" } else { "" });
		}
	}
