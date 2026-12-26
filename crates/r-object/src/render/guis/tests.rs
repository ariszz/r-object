	use super::*;
	use crate::render::fixture_state::{FixtureState, file_uri, read_rgba};
	use crate::render::gui_files::gui_image;

	/// An image for each GUI the view plans, its texels by `fill(draw, column, row, rows)`.
	fn filled_images(scene: &Scene, request: &ViewRequest, fill: &dyn Fn(&GuiDraw, u32, u32, u32) -> [u8; 4]) -> Vec<(GuiKey, Arc<GuiImage>, bool)> {
		let camera = request.camera.place(None, request.width, request.height);
		let mut images = Vec::new();
		for draw in &plan(scene, &camera, request) {
			let (columns, rows) = r_interface::image_size(draw.key.canvas(), draw.key.scale(), draw.key.margin());
			let rgba: Vec<u8> = (0..rows).flat_map(|row| (0..columns).flat_map(move |column| fill(draw, column, row, rows))).collect();
			images.push((draw.key, Arc::new(GuiImage::from_rgba(columns, rows, rgba).unwrap()), false));
		}
		images
	}

	/// A 4-stud part with an empty SurfaceGui on its front, a view of it and the view's camera. Bound in this order, the renderer
	/// goes before the folder its files are in.
	fn display(name: &str) -> (FixtureState, Renderer, Scene, ViewRequest, Camera) {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::{InstanceBuilder, types::Enum};

		let state = FixtureState::new(name);
		let renderer = state.renderer();
		let mut model = ModelBuilder::new("Displays");
		let part = model.part(&PartSpec { size: Vec3::new(4.0, 4.0, 1.0), ..Default::default() });
		model.child(part, InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(5)));
		let scene = crate::scene::extract::extract(&model.into_document());
		let view = ViewRequest { width: 64, height: 64, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 50.0 }, ..Default::default() };
		let camera = view.camera.place(None, 64, 64);
		(state, renderer, scene, view, camera)
	}

	/// The same with a Frame in the SurfaceGui, over black, and its one GUI's key.
	fn sign(name: &str) -> (FixtureState, Renderer, Scene, ViewRequest, GuiKey) {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::{InstanceBuilder, types::Enum};

		let state = FixtureState::new(name);
		let renderer = state.renderer();
		let mut model = ModelBuilder::new(name);
		let part = model.part(&PartSpec { name: "Board".into(), size: Vec3::new(4.0, 4.0, 1.0), ..Default::default() });
		let gui = model.child(part, InstanceBuilder::new("SurfaceGui").with_name("Sign").with_property("Face", Enum::from_u32(5)));
		model.child(gui, InstanceBuilder::new("Frame").with_property("BackgroundTransparency", 0.0f32));
		let scene = crate::scene::extract::extract(&model.into_document());
		let view = ViewRequest { width: 64, height: 64, msaa: 1, bloom: false, background: super::super::Background::Color([0.0; 3]), camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 50.0 }, ..Default::default() };
		let camera = view.camera.place(scene.bounds(), view.width, view.height);
		let draws = plan(&scene, &camera, &view);
		assert_eq!(draws.len(), 1);
		(state, renderer, scene, view, draws[0].key)
	}

	/// The view with its GUIs drawn from `images`.
	fn view_with_images(renderer: &Renderer, scene: &Scene, request: &ViewRequest, images: Vec<(GuiKey, Arc<GuiImage>, bool)>) -> (super::super::ViewImage, super::super::RenderStats) {
		let (mut textures, mut warnings, mut skipped) = (HashMap::new(), Vec::new(), HashMap::new());
		renderer.upload_guis(images, &mut textures, &mut warnings, &mut skipped);
		assert!(warnings.is_empty(), "{warnings:?}");
		let (pending, mut stats) = renderer.submit_views(scene, std::slice::from_ref(request), None, None, Some((textures, skipped)), None, None).unwrap();
		let image = pending.into_iter().next().unwrap().finish(&mut stats).unwrap();
		(image, stats)
	}

	/// A SurfaceGui's ZOffset moves it that many studs towards the camera in the blend order, less 0.08
	/// (surface_sort_offset): in a Roblox client (gui-zoffset-order) yellow particle squares 2.9 studs in
	/// front of a half-clear blue SurfaceGui of ZOffset 3 draw under it and 3.1 studs in front over it,
	/// as do squares on the face whose own ZOffset is 2.9 and 3.1; on a GUI of ZOffset 0 a square 0.07
	/// studs behind the face still draws over it and one 0.09 behind under it.
	#[test]
	fn a_surface_guis_zoffset_moves_it_in_the_blend_order() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use glam::Affine3A;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint, ContentId, Enum, NumberRange, NumberSequence, NumberSequenceKeypoint, Vector2};

		let state = FixtureState::new("gui-zoffset-order");
		let renderer = state.renderer();
		let white = state.path().join("white.png");
		crate::output::write_png(&white, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
		let white = file_uri(&white);
		let yellow = Color3::new(1.0, 1.0, 0.0);
		// squares (studs in front of the face, their ZOffset) across a 0.002-stud plate 40 studs out
		let squares: [(f32, f32); 4] = [(2.9, 0.0), (3.1, 0.0), (0.0, 2.9), (0.0, 3.1)];
		let column = |index: usize| -3.0 + index as f32 * 2.0;
		let scene = |gui_z_offset: f32, squares: &[(f32, f32)]| {
			let mut model = ModelBuilder::new("Order");
			let plate = model.part(&PartSpec { name: "Plate".into(), size: Vec3::new(10.0, 4.0, 0.002), transparency: 1.0, cast_shadow: false, ..Default::default() });
			model.child(
				plate,
				InstanceBuilder::new("SurfaceGui")
					.with_property("Face", Enum::from_u32(5))
					.with_property("CanvasSize", Vector2::new(200.0, 80.0))
					.with_property("LightInfluence", 0.0f32)
					.with_property("Brightness", 1.0f32)
					.with_property("ZOffset", gui_z_offset),
			);
			for (index, (nearer, z_offset)) in squares.iter().enumerate() {
				// kept at one place and size on screen however near
				let scale = (40.0 - nearer) / 40.0;
				let holder = model.part(&PartSpec { name: format!("Holder{index}"), cframe: Affine3A::from_translation(Vec3::new(column(index) * scale, 0.0, -nearer)), size: Vec3::splat(0.01), transparency: 1.0, cast_shadow: false, ..Default::default() });
				model.child(
					holder,
					InstanceBuilder::new("ParticleEmitter")
						.with_property("Texture", ContentId::from(white.clone()))
						.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, yellow), ColorSequenceKeypoint::new(1.0, yellow)] })
						.with_property("Size", NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 0.4 * scale, 0.0), NumberSequenceKeypoint::new(1.0, 0.4 * scale, 0.0)] })
						.with_property("Lifetime", NumberRange::new(5.0, 5.0))
						.with_property("Speed", NumberRange::new(0.0, 0.0))
						.with_property("Rate", 2.0f32)
						.with_property("ZOffset", *z_offset)
						.with_property("LightEmission", 0.0f32)
						.with_property("LightInfluence", 0.0f32),
				);
			}
			crate::scene::extract::extract(&model.into_document())
		};
		let request = ViewRequest { width: 160, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0, 0.0, 0.0], fov: 20.0 }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
		// whether each square shows yellow over the GUI's half-clear blue (else blue over yellow)
		let over = |scene: &Scene, count: usize| -> Vec<bool> {
			let camera = request.camera.place(None, request.width, request.height);
			let images = filled_images(scene, &request, &|_, _, _, _| [0, 0, 255, 128]);
			assert_eq!(images.len(), 1, "the GUI is planned");
			let (image, _) = view_with_images(&renderer, scene, &request, images);
			let project = camera.view_projection(request.width as f32 / request.height as f32);
			(0..count)
				.map(|index| {
					let clip = project * Vec3::new(column(index), 0.0, 0.0).extend(1.0);
					let (x, y) = (((clip.x / clip.w * 0.5 + 0.5) * request.width as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * request.height as f32) as usize);
					let pixel = &image.rgba[(y * request.width as usize + x) * 4..][..3];
					assert!(pixel[0] > 60, "square {index} shows ({pixel:?})");
					pixel[1] > 200 && pixel[2] < 100
				})
				.collect()
		};
		assert_eq!(over(&scene(3.0, &squares), squares.len()), vec![false, true, false, true], "2.9 / 3.1 studs nearer, ZOffset 2.9 / 3.1, against a GUI of ZOffset 3");
		let margin = [(-0.09, 0.0), (-0.07, 0.0), (0.0, 0.0), (0.5, 0.0)];
		assert_eq!(over(&scene(0.0, &margin), margin.len()), vec![false, true, true, true], "0.09 / 0.07 studs behind, on, 0.5 in front of a GUI of ZOffset 0");
	}

	/// Text drawn letter by letter: each one's rect of the GUI's image shows its piece of the sheet, a later one over an earlier one,
	/// nothing between them, and nothing past the canvas of a GUI that clips.
	#[test]
	fn a_surface_guis_letters_are_drawn_one_over_the_other() {
		use super::super::gui_letters::{Letter, Letters};
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, Enum, UDim, UDim2, Vector2};

		let state = FixtureState::new("gui-letters");
		let renderer = state.renderer();
		// a board of 10 by 4 studs whose canvas is 100 by 40 px
		let scene = |clips: bool| {
			let mut model = ModelBuilder::new("Letters");
			let plate = model.part(&PartSpec { name: "Plate".into(), size: Vec3::new(10.0, 4.0, 0.002), transparency: 1.0, cast_shadow: false, ..Default::default() });
			let gui = InstanceBuilder::new("SurfaceGui")
				.with_property("Face", Enum::from_u32(5))
				.with_property("CanvasSize", Vector2::new(100.0, 40.0))
				.with_property("LightInfluence", 0.0f32)
				.with_property("Brightness", 1.0f32)
				.with_property("ClipsDescendants", clips)
				.with_child(
					InstanceBuilder::new("TextLabel")
						.with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)))
						.with_property("BackgroundTransparency", 1.0f32)
						.with_property("TextColor3", Color3::new(1.0, 1.0, 1.0))
						.with_property("Text", "AB"),
				);
			model.child(plate, gui);
			crate::scene::extract::extract(&model.into_document())
		};
		// (12.6 studs across at the board)
		let request = ViewRequest { width: 288, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0, 0.0, 0.0], fov: 6.0 }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
		// the colour at a place of the canvas (in its pixels)
		let look = |clips: bool, places: &[[f32; 2]]| -> Vec<[u8; 3]> {
			let scene = scene(clips);
			let camera = request.camera.place(None, request.width, request.height);
			let mut images = Vec::new();
			for draw in plan(&scene, &camera, &request) {
				let (columns, rows) = r_interface::image_size(draw.key.canvas(), draw.key.scale(), draw.key.margin());
				let margin = draw.key.margin().map(|side| side as i32);
				let at = |pixels: f32| (pixels * draw.key.scale()).round();
				// a sheet of a red texel among red ones, and a half-clear blue square with room round it
				let (side, blue) = (at(20.0) as u32, at(20.0) as u32 + 4);
				let (width, height) = (8 + blue, blue);
				let mut rgba = vec![0u8; (width * height * 4) as usize];
				for y in 0..height {
					for x in 0..width {
						let texel = &mut rgba[((y * width + x) * 4) as usize..][..4];
						if x < 8 {
							texel.copy_from_slice(&[255, 0, 0, 255]);
						} else if (10..10 + side).contains(&x) && (2..2 + side).contains(&y) {
							texel.copy_from_slice(&[0, 0, 255, 128]);
						}
					}
				}
				let square = |x: f32, solid: bool| Letter { at: [margin[0] + at(x) as i32, margin[1] + at(10.0) as i32], size: [side, side], from: if solid { [3, 3] } else { [10, 2] }, solid };
				let mut image = GuiImage::from_rgba(width, height, rgba).unwrap();
				// red from 10 to 30, blue from 20 to 40, another red over the canvas's right edge
				image.letters = Some(Arc::new(Letters { image: [columns, rows], letters: vec![square(10.0, true), square(20.0, false), square(90.0, true)] }));
				images.push((draw.key, Arc::new(image), false));
			}
			assert_eq!(images.len(), 1, "the GUI is planned");
			let (image, _) = view_with_images(&renderer, &scene, &request, images);
			let project = camera.view_projection(request.width as f32 / request.height as f32);
			places
				.iter()
				.map(|[x, y]| {
					// (the Front face's canvas runs from +X to -X for the part, left to right for who looks at it)
					let clip = project * Vec3::new(5.0 - x / 10.0, 2.0 - y / 10.0, 0.0).extend(1.0);
					let (x, y) = (((clip.x / clip.w * 0.5 + 0.5) * request.width as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * request.height as f32) as usize);
					image.rgba[(y * request.width as usize + x) * 4..][..3].try_into().unwrap()
				})
				.collect()
		};
		let [red, both, blue, bare, above, inside, past] = look(true, &[[15.0, 20.0], [25.0, 20.0], [35.0, 20.0], [60.0, 20.0], [25.0, 5.0], [95.0, 20.0], [105.0, 20.0]])[..] else { unreachable!() };
		assert!(red[0] > 200 && red[2] < 40, "red alone ({red:?})");
		assert!(both[2] > 60 && both[0] > 60 && both[0] < red[0], "half-clear blue over red ({both:?})");
		assert!(blue[2] > 60 && blue[0] < 40, "blue alone ({blue:?})");
		assert_eq!((bare, above, inside), ([0; 3], [0; 3], red), "nothing between the letters or over them, red up to the canvas's edge");
		assert_eq!((past, look(false, &[[105.0, 20.0]])[0]), ([0; 3], red), "past the edge only where the GUI doesn't clip");
	}

	/// A see-through part sorts a tenth of a stud further than its centre (render::PART_SORT_BACK): in a
	/// Roblox client (part-sort-back) half-transparent Neon plates 3.01 studs in front of a half-clear
	/// blue SurfaceGui of ZOffset 3 draw under it and 3.03 in front over it, where particle squares
	/// already draw over it from 2.93; and a plate 0.09 studs in front of a red particle square draws under
	/// it, 0.11 in front over it.
	#[test]
	fn a_see_through_part_sorts_a_tenth_of_a_stud_behind_its_centre() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use glam::Affine3A;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, ColorSequence, ColorSequenceKeypoint, ContentId, Enum, NumberRange, NumberSequence, NumberSequenceKeypoint, Vector2};

		let state = FixtureState::new("part-sort-back");
		let renderer = state.renderer();
		let white = state.path().join("white.png");
		crate::output::write_png(&white, 8, 8, &[255u8; 4].repeat(64), false).unwrap();
		let white = file_uri(&white);
		let column = |index: usize| -3.0 + index as f32 * 2.0;
		const NEON: u32 = 288;
		// plates (studs in front of the face, colour) before a 0.002-stud plate 40 studs out holding a
		// half-clear SurfaceGui of ZOffset 3 (`gui`) or a red particle square at each plate's spot
		let scene = |gui: bool, plates: &[(f32, [u8; 3])]| {
			let mut model = ModelBuilder::new("Order");
			let face = model.part(&PartSpec { name: "Face".into(), size: Vec3::new(10.0, 4.0, 0.002), transparency: 1.0, cast_shadow: false, ..Default::default() });
			if gui {
				model.child(
					face,
					InstanceBuilder::new("SurfaceGui")
						.with_property("Face", Enum::from_u32(5))
						.with_property("CanvasSize", Vector2::new(200.0, 80.0))
						.with_property("LightInfluence", 0.0f32)
						.with_property("Brightness", 1.0f32)
						.with_property("ZOffset", 3.0f32),
				);
			}
			let red = Color3::new(1.0, 0.0, 0.0);
			for (index, (nearer, color)) in plates.iter().enumerate() {
				// kept at one place and size on screen however near
				let scale = (40.0 - nearer) / 40.0;
				let at = Vec3::new(column(index) * scale, 0.0, -nearer);
				model.part(&PartSpec { name: format!("Plate{index}"), cframe: Affine3A::from_translation(at), size: Vec3::new(0.8 * scale, 0.8 * scale, 0.01), color: *color, material: NEON, transparency: 0.5, cast_shadow: false, ..Default::default() });
				if !gui {
					let holder = model.part(&PartSpec { name: format!("Holder{index}"), cframe: Affine3A::from_translation(Vec3::new(column(index), 0.0, 0.0)), size: Vec3::splat(0.01), transparency: 1.0, cast_shadow: false, ..Default::default() });
					model.child(
						holder,
						InstanceBuilder::new("ParticleEmitter")
							.with_property("Texture", ContentId::from(white.clone()))
							.with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, red), ColorSequenceKeypoint::new(1.0, red)] })
							.with_property("Size", NumberSequence { keypoints: vec![NumberSequenceKeypoint::new(0.0, 0.6, 0.0), NumberSequenceKeypoint::new(1.0, 0.6, 0.0)] })
							.with_property("Lifetime", NumberRange::new(5.0, 5.0))
							.with_property("Speed", NumberRange::new(0.0, 0.0))
							.with_property("Rate", 2.0f32)
							.with_property("LightEmission", 0.0f32)
							.with_property("LightInfluence", 0.0f32),
					);
				}
			}
			crate::scene::extract::extract(&model.into_document())
		};
		let request = ViewRequest { width: 160, height: 96, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -40.0], target: [0.0, 0.0, 0.0], fov: 20.0 }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
		// each plate's pixel
		let pixels = |scene: &Scene, count: usize| -> Vec<[u8; 3]> {
			let camera = request.camera.place(None, request.width, request.height);
			let (image, _) = view_with_images(&renderer, scene, &request, filled_images(scene, &request, &|_, _, _, _| [0, 0, 255, 128]));
			let project = camera.view_projection(request.width as f32 / request.height as f32);
			(0..count)
				.map(|index| {
					let clip = project * Vec3::new(column(index), 0.0, 0.0).extend(1.0);
					let (x, y) = (((clip.x / clip.w * 0.5 + 0.5) * request.width as f32) as usize, ((0.5 - clip.y / clip.w * 0.5) * request.height as f32) as usize);
					let pixel = &image.rgba[(y * request.width as usize + x) * 4..][..3];
					[pixel[0], pixel[1], pixel[2]]
				})
				.collect()
		};
		// yellow plates against the GUI: over it, their yellow shows ((223, 223, 49)); under it, its blue
		// over their yellow makes a grey ((131, 131, 131) on a GPU, a level more green on the software
		// adapter), so green over blue is read with a margin
		let plates = [(3.01, [255, 255, 0]), (3.03, [255, 255, 0]), (2.9, [255, 255, 0]), (3.5, [255, 255, 0])];
		let seen = pixels(&scene(true, &plates), plates.len());
		let over: Vec<bool> = seen.iter().map(|pixel| pixel[1] as i32 - pixel[2] as i32 > 80).collect();
		assert_eq!(over, vec![false, true, false, true], "plates 3.01 / 3.03 / 2.9 / 3.5 studs before a GUI of ZOffset 3: {seen:?}");
		// blue plates before red squares: over one, their blue shows
		let plates = [(0.09, [0, 0, 255]), (0.11, [0, 0, 255]), (0.0, [0, 0, 255]), (0.5, [0, 0, 255])];
		let seen = pixels(&scene(false, &plates), plates.len());
		assert!(seen.iter().all(|pixel| pixel[0] > 60), "every square shows: {seen:?}");
		let over: Vec<bool> = seen.iter().map(|pixel| pixel[2] > 60).collect();
		assert_eq!(over, vec![false, true, false, true], "plates 0.09 / 0.11 / 0 / 0.5 studs before particle squares: {seen:?}");
	}

	/// An in-process r-interface's atlas left on the GPU makes GUI textures holding what the CPU makes of its pixels read back:
	/// every premultiplied value at every alpha (and values over their alpha too), in cells anywhere in the atlas.
	#[test]
	fn gui_textures_made_on_the_gpu_hold_what_the_cpu_makes() {
		let state = FixtureState::new("gui-on-gpu");
		let renderer = state.renderer();
		let gpu = renderer.gpu.clone();
		// the atlas as r-interface's frame target holds it: x the value, y the alpha
		let (width, height) = (256u32, 260u32);
		let drawn: Vec<u8> = (0..height).flat_map(|y| (0..width).flat_map(move |x| [x as u8, 255 - x as u8, ((x * 37 + y * 11) % 256) as u8, y.min(255) as u8])).collect();
		let atlas = gpu.device.create_texture(&wgpu::TextureDescriptor {
			label: Some("test atlas"),
			size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: wgpu::TextureFormat::Rgba8Unorm,
			usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
			view_formats: &[],
		});
		gpu.queue.write_texture(atlas.as_image_copy(), &drawn, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) }, wgpu::Extent3d { width, height, depth_or_array_layers: 1 });
		let atlas = Arc::new(atlas);
		let cells: [([u32; 2], (u32, u32)); 3] = [([0, 0], (256, 256)), ([13, 201], (40, 59)), ([255, 0], (1, 260))];
		let keys: Vec<GuiKey> = cells.iter().enumerate().map(|(index, (_, (w, h)))| GuiKey::new(index as u64, [*w as f32, *h as f32], 1.0, true)).collect();
		let images: Vec<r_interface::Image> = cells.iter().map(|(at, (w, h))| r_interface::Image { width: *w, height: *h, rgba: Vec::new(), texture: Some(r_interface::AtlasCell { atlas: atlas.clone(), at: *at }), stable: true, frames: None, letters: None }).collect();
		let textures = renderer.gui_textures_on_gpu(keys.iter().map(|key| (key, key.fit())).zip(&images)).expect("textures made");
		let direct_spec: Vec<AtlasCellSpec> = keys.iter().zip(&cells).map(|(key, (at, size))| ((key, key.fit()), *size, *at)).collect();
		let direct_textures = renderer.gui_textures_from_atlas(atlas.as_ref(), &direct_spec).expect("direct textures made");
		// what the CPU makes: r-interface's readback divides by alpha (its unpremultiply_table), GuiImage multiplies again
		let straight = |value: u8, alpha: u8| if alpha == 0 { value } else { ((value as u32 * 255 + alpha as u32 / 2) / alpha as u32).min(255) as u8 };
		for ((((at, (w, h)), texture), direct_texture), key) in cells.iter().zip(&textures).zip(&direct_textures).zip(&keys) {
			let mut rows = Vec::new();
			for y in at[1]..at[1] + h {
				for x in at[0]..at[0] + w {
					let index = ((y * width + x) * 4) as usize;
					let alpha = drawn[index + 3];
					rows.extend([straight(drawn[index], alpha), straight(drawn[index + 1], alpha), straight(drawn[index + 2], alpha), alpha]);
				}
			}
			let expected = GuiImage::from_rgba(*w, *h, rows).unwrap();
			let size = expected.size() as usize;
			let mut bytes = vec![0u8; size];
			for (piece, start) in expected.pieces() {
				let length = GUI_CHUNK.min(size - start);
				GuiImage::unpack(piece, &mut bytes[start..start + length]).unwrap();
			}
			let (layout, _) = GuiImage::layout(*w, *h, 1);
			let row = layout[0].2 as usize;
			let expected: Vec<u8> = bytes.chunks(row).take(*h as usize).flat_map(|line| line[..*w as usize * 4].to_vec()).collect();
			for (label, candidate) in [("on_gpu", texture), ("direct", direct_texture)] {
				let held = candidate.texture.held().expect("a texture of its own");
				let made = read_rgba(&gpu, &held.texture);
				let first = made.iter().zip(&expected).position(|(made, expected)| made != expected);
				assert!(first.is_none(), "{label} cell at {at:?}: texel {} differs: {:?} on the GPU, {:?} on the CPU", first.unwrap_or(0) / 4, &made[first.unwrap_or(0) / 4 * 4..][..4], &expected[first.unwrap_or(0) / 4 * 4..][..4]);
				assert_eq!(candidate.uv, texture_uv(key, &key.fit(), (*w, *h)), "{label} cell at {at:?}");
			}
		}
		// Single-cell origin (0, 0) from an oversized atlas reuses the cached bind group and recycles its output texture.
		let single_key = GuiKey::new(999, [128.0, 128.0], 1.0, true);
		let single_spec = [((&single_key, single_key.fit()), (128, 128), [0, 0])];
		let first = renderer.gui_textures_from_atlas(atlas.as_ref(), &single_spec).expect("first single cell").pop().unwrap();
		let first_tex = first.texture.held().expect("first held").texture.clone();
		let first_rgba = read_rgba(&gpu, &first_tex);
		drop(first);
		let second = renderer.gui_textures_from_atlas(atlas.as_ref(), &single_spec).expect("second single cell").pop().unwrap();
		let second_tex = second.texture.held().expect("second held").texture.clone();
		assert_eq!(first_tex, second_tex, "dropped premultiply GuiTexture should be recycled for matching size");
		assert_eq!(read_rgba(&gpu, &second_tex), first_rgba, "recycled single-cell output must match bit-for-bit");
		drop(second);
		renderer.release_idle();
		assert!(renderer.gui_uploads.premul_textures.lock().is_empty(), "release_idle must clear recycled premultiply textures");
		assert!(renderer.gui_uploads.premul_atlas.lock().is_none(), "release_idle must drop cached premultiply atlas bind group");
	}

	#[test]
	fn gui_images_keep_their_levels_through_files_and_pieces() {
		// odd sides and several pieces
		let (width, height) = (601u32, 377u32);
		let rgba: Vec<u8> = (0..width * height * 4).map(|index| (index.wrapping_mul(2654435761) >> 13) as u8).collect();
		let expected = gui_image(width, height, rgba.clone());
		assert_eq!(expected.levels.len(), 1, "no mips: a GUI is read at its 4x MSAA sample positions, level 0 alone");
		let image = GuiImage::from_rgba(width, height, rgba).unwrap();
		assert!(image.ends.len() > 1);
		let read = GuiImage::from_file(&image.file_bytes()).unwrap();
		assert!(GuiImage::from_file(&image.file_bytes()[..30]).is_none(), "a cut file is no image");
		let whole = image.file_bytes();
		assert!(GuiImage::from_file(&whole[..whole.len() - 1]).is_none(), "nor one a byte short");
		assert!(GuiImage::from_file(&[&whole[..], &[0]].concat()).is_none(), "nor one a byte long");
		let mut unpacked = vec![0u8; read.size() as usize];
		let mut rest = &mut unpacked[..];
		for (piece, start) in read.pieces() {
			let length = GUI_CHUNK.min(read.size() as usize - start);
			let (place, more) = rest.split_at_mut(length);
			GuiImage::unpack(piece, place).unwrap();
			rest = more;
		}
		let (layout, _) = GuiImage::layout(width, height, read.levels);
		assert_eq!(layout.len(), expected.levels.len());
		for ((w, h, row, offset), level) in layout.into_iter().zip(&expected.levels) {
			for y in 0..h as usize {
				let start = offset as usize + y * row as usize;
				assert_eq!(&unpacked[start..start + w as usize * 4], &level[y * w as usize * 4..(y + 1) * w as usize * 4], "level {w}x{h} row {y}");
			}
		}
	}

	#[test]
	fn keys_quantize_and_cap() {
		let key = GuiKey::new(7, [800.0, 600.0], 1.5, true);
		assert_eq!(key.canvas(), [800.0, 600.0]);
		assert_eq!(key.scale(), 1.5);
		assert_eq!(key.margin(), [0, 0]);
		assert_eq!(key.extent(), [0.0, 0.0, 1.0, 1.0]);
		// big canvases fit the largest texture, margins included
		for (canvas, clips) in [([4000.0, 4000.0], true), ([3000.0, 500.0], false), ([1400.0, 1400.0], false)] {
			let key = GuiKey::new(7, canvas, 1.5, clips);
			let (width, height) = r_interface::image_size(key.canvas(), key.scale(), key.margin());
			assert!(width.max(height) as f32 <= MAX_TEXTURE, "{canvas:?}: {width} x {height}");
		}
		assert_ne!(GuiKey::new(7, [100.0, 50.0], 1.5, true), GuiKey::new(7, [100.5, 50.0], 1.5, true));
		// a ScreenGui over a 4K view at GUI scale 1 keeps its own pixels, within one of r-interface's atlases
		let key = GuiKey::within(7, [3840.0, 2160.0], 1.0, true, MAX_SCREEN_TEXTURE);
		assert_eq!(key.scale(), 1.0);
		let (width, height) = r_interface::image_size(key.canvas(), key.scale(), key.margin());
		assert!(width as f32 <= MAX_SCREEN_TEXTURE && height == 2160, "{width} x {height}");
		// a SurfaceGui keeps every texel of its letters as far as an atlas holds them, and no more than MAX_TEXTURE of a finer image
		assert_eq!(GuiKey::surface(7, [1600.0, 900.0], 1.5, 1.5, true).scale(), 1.5);
		assert_eq!(GuiKey::surface(7, [3200.0, 1800.0], 1.5, 1.5, true).scale(), 0.75);
		let finer = GuiKey::surface(7, [1000.0, 600.0], 3.0, 1.5, true);
		assert!(finer.scale() > 1.5 && r_interface::image_size(finer.canvas(), finer.scale(), finer.margin()).0 as f32 <= MAX_TEXTURE, "{}", finer.scale());
		for (canvas, scale) in [([1600.0, 900.0], 1.5), ([2000.0, 2000.0], 1.5), ([700.0, 400.0], 3.0)] {
			let key = GuiKey::surface(7, canvas, scale, 1.5, false);
			let (width, height) = r_interface::image_size(key.canvas(), key.scale(), key.margin());
			assert!(width.max(height) as f32 <= key.largest(), "{canvas:?}: {width} x {height}");
		}
	}

	/// A GUI with nothing in it.
	fn bare_gui(path: &str, kind: GuiKind) -> Gui {
		Gui {
			path: path.into(),
			referent: rbx_dom_weak::types::Ref::none(),
			kind,
			content: Arc::new(Vec::new()),
			dom: None,
			base_content_hash: 0,
			content_hash: 0,
			local_files: Vec::new(),
			light_influence: 0.0,
			brightness: 1.0,
			always_on_top: false,
			max_distance: 0.0,
			clips: false,
			z_index_behavior: 1,
			viewports: Vec::new(),
			solid: None,
			scale_invariant: false,
			text: None,
			text_stroke: None,
			under: 0,
		}
	}

	#[test]
	fn batches_are_made_frame_by_frame() {
		let billboard = || GuiKind::Billboard(crate::scene::guis::BillboardGui { anchor: Vec3::ZERO, half_axes: [Vec3::ZERO; 3], size: [0.0; 4], size_offset: [0.0; 2], camera_offset: Vec3::ZERO, extents_offset: Vec3::ZERO, world_offset: Vec3::ZERO });
		let gui = |path: &str| Gui { clips: true, ..bare_gui(path, billboard()) };
		let guis: Vec<Gui> = (0..9).map(|index| gui(&format!("Gui{index}"))).collect();
		let content = Arc::new(Vec::new());
		let snaps: GuiSnaps = Arc::from([]);
		// 1000 x 1000 canvases at 1.5: 2.25 M device pixels, one to a batch of BATCH_PIXELS (4.2 M)
		let big = |content| GuiKey::new(content, [1000.0, 1000.0], 1.5, true);
		let small = |content| GuiKey::new(content, [100.0, 100.0], 1.5, true);
		let other_scale = |content| GuiKey::new(content, [100.0, 100.0], 2.0, true);
		let images = vec![
			(0, small(1), &guis[0], &content, &snaps),
			(0, other_scale(2), &guis[1], &content, &snaps),
			(0, small(3), &guis[2], &content, &snaps),
			(1, small(4), &guis[3], &content, &snaps),
			(1, big(5), &guis[4], &content, &snaps),
			(1, big(6), &guis[5], &content, &snaps),
			(3, small(7), &guis[6], &content, &snaps),
			// a GUI's own image and what draws over its ViewportFrame: one batch while they fit two
			(4, big(8), &guis[7], &content, &snaps),
			(4, big(9), &guis[7], &content, &snaps),
			(4, big(10), &guis[8], &content, &snaps),
		];
		let batches = frame_batches(images, &HashMap::new());
		let contents: Vec<Vec<u64>> = batches.iter().map(|(_, members, _)| members.iter().map(|(key, _, _, _)| key.content).collect()).collect();
		// a frame's GUIs never share a batch with another frame's, however much room is left
		assert_eq!(contents, vec![vec![1, 3], vec![2], vec![4, 5], vec![6], vec![7], vec![8, 9], vec![10]]);
		assert!(batches.iter().all(|(_, members, pixels)| *pixels <= BATCH_PIXELS || (*pixels <= 2 * BATCH_PIXELS && members.iter().all(|(_, gui, _, _)| std::ptr::eq(*gui, members[0].1)))));
	}

	#[test]
	fn a_framed_viewport_frame_is_planned_at_its_size_on_the_screen_under_what_draws_over_it() {
		// an emote's portrait: a BillboardGui 8 x 6 studs whose ViewportFrame fills 0.9 x 0.8 of it,
		// centred, a label over it
		use crate::render::camera::CameraSpec;
		use crate::scene::guis::{BillboardGui, Framed, Placement, Viewport};

		let billboard = BillboardGui { anchor: Vec3::ZERO, half_axes: [Vec3::ZERO; 3], size: [8.0, 0.0, 6.0, 0.0], size_offset: [0.0; 2], camera_offset: Vec3::ZERO, extents_offset: Vec3::ZERO, world_offset: Vec3::ZERO };
		let frame = Placement { size: [0.9, 0.0, 0.8, 0.0], position: [0.5, 0.0, 0.5, 0.0], anchor: [0.5, 0.5] };
		let framed = Framed { camera: [0.0, 0.0, 8.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 40.0, instance: None, over: Some((Arc::new(vec![1]), 99)), over_local_files: Vec::new(), gradient: None };
		let gui = Gui {
			base_content_hash: 7,
			content_hash: 7,
			viewports: vec![Viewport { placement: vec![frame], tint: [1.0; 4], scene: Arc::new(Scene::default()), kind: ViewportKind::Framed(framed), corner_radius: None, clips: Vec::new(), rotation: 0.0, frame: rbx_dom_weak::types::Ref::none() }],
			..bare_gui("Billboard", GuiKind::Billboard(billboard))
		};
		let scene = Scene { guis: vec![gui], ..Default::default() };
		let request = ViewRequest { width: 1280, height: 720, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -20.0], target: [0.0; 3], fov: 40.0 }, ..Default::default() };
		let camera = request.camera.place(None, request.width, request.height);
		let draws = plan(&scene, &camera, &request);
		let [framed] = draws[0].framed.as_slice() else {
			panic!("one framed ViewportFrame");
		};
		// (where it places itself: no image of the GUI says otherwise)
		let place = framed.place(&draws[0], &scene.guis[0].viewports[framed.viewport], None).expect("a frame of some size");
		assert!(place.rect.iter().zip([0.05, 0.1, 0.95, 0.9]).all(|(a, b)| (a - b).abs() < 1e-5), "{:?}", place.rect);
		// as tall as the frame shows (0.8 of 6 studs 20 studs off at a 40-degree field: 0.8 of 297 pixels),
		// at its own proportions (0.9 x 8 by 0.8 x 6 studs)
		let tall = 0.8 * (6.0 * 720.0 * 0.5 / 20f32.to_radians().tan() / 20.0).round();
		assert_eq!(place.size, ((tall.round() * 7.2 / 4.8).round() as u32, tall.round() as u32));
		// what draws over it: an image of its own, the GUI's canvas and scale
		assert_eq!(framed.over, Some(GuiKey { content: 99, ..draws[0].key }));
		assert_eq!(draws[0].keys().collect::<Vec<_>>(), [draws[0].key, GuiKey { content: 99, ..draws[0].key }]);
	}

	#[test]
	fn a_screen_guis_viewport_frame_is_planned_at_its_logical_size() {
		// a ScreenGui's ViewportFrame over the whole view and one over its right half, below the top bar in
		// a recording of play: each picture the frame's size in GUI pixels (its logical size, stretched over
		// the frame), at its proportions however wide
		use crate::render::camera::CameraSpec;
		use crate::scene::guis::{Framed, Placement, ScreenGui, Viewport};

		let framed = |size: [f32; 4], position: [f32; 4]| Viewport {
			placement: vec![Placement { size, position, anchor: [0.0, 0.0] }],
			tint: [1.0; 4],
			scene: Arc::new(Scene::default()),
			kind: ViewportKind::Framed(Framed { camera: [0.0, 0.0, 8.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 40.0, instance: None, over: None, over_local_files: Vec::new(), gradient: None }),
			corner_radius: None,
			clips: Vec::new(),
			rotation: 0.0,
			frame: rbx_dom_weak::types::Ref::none(),
		};
		let gui = |inset: bool| Gui {
			base_content_hash: 7,
			content_hash: 7,
			clips: true,
			viewports: vec![framed([1.0, 0.0, 1.0, 0.0], [0.0; 4]), framed([0.5, 0.0, 1.0, 0.0], [0.5, 0.0, 0.0, 0.0])],
			..bare_gui("PlayerGui.View", GuiKind::Screen(ScreenGui { display_order: -5, area: if inset { ScreenArea::BelowTopBar } else { ScreenArea::Whole } }))
		};
		// (744 GUI pixels tall: 1440 device pixels are 1.93 a GUI pixel, 112 of them the top bar's in play)
		for (width, height, inset, whole, half) in [(2560, 1440, false, (1323, 744), (661, 744)), (2560, 1440, true, (1323, 686), (661, 686)), (5120, 1440, false, (2048, 576), (1323, 744))] {
			let scene = Scene { guis: vec![gui(inset)], play: true, ..Default::default() };
			let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -20.0], target: [0.0; 3], fov: 40.0 }, ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			let draws = plan(&scene, &camera, &request);
			let [draw] = draws.as_slice() else {
				panic!("one ScreenGui");
			};
			let place = |framed: &FramedDraw| framed.place(draw, &scene.guis[0].viewports[framed.viewport], None).expect("a frame of some size");
			let sizes: Vec<(u32, u32)> = draw.framed.iter().map(|framed| place(framed).size).collect();
			// (5120 x 1440: the whole frame's 2646 x 744 GUI pixels drawn 2048 x 576, its proportions kept)
			assert_eq!(sizes, [whole, half], "{width} x {height}, inset {inset}");
			// (in the canvas of the whole view its image covers, from the top bar's foot down when inset)
			let top = if inset { 58.0 * draw.key.scale() / height as f32 } else { 0.0 };
			let rect = place(&draw.framed[1]).rect;
			assert!(rect.iter().zip([0.5, top, 1.0, 1.0]).all(|(a, b)| (a - b).abs() < 1e-5), "{rect:?}");
			assert!(draw.overlay && draw.screen == Some(-5));
		}
	}

	#[test]
	fn a_screen_viewport_tints_its_fill_and_world_once_when_the_tint_changes() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec, cframe};
		use crate::scene::extract::kept::KeptWalk;
		use crate::scene::playback::Changes;
		use rbx_dom_weak::types::{Color3, Enum, UDim, UDim2, Variant};
		use rbx_dom_weak::{InstanceBuilder, ustr};

		// ui-draw/viewportframe-basic, Default and TintOrange. A single full-screen frame
		// takes the solid path, so the renderer needs no external GUI process or seeded atlas.
		let state = FixtureState::new("screen-viewport-tint");
		let renderer = state.renderer();
		let (width, height) = (128u32, 96u32);
		let request = ViewRequest {
			width,
			height,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 },
			background: super::super::Background::Color([0.0, 0.0, 1.0]),
			bloom: false,
			gui_scale: Some(1.0),
			..Default::default()
		};
		let white = Color3::new(1.0, 1.0, 1.0);
		let orange = Color3::new(1.0, 160.0 / 255.0, 0.0);
		let mut model = ModelBuilder::new("View");
		let player = model.child(model.model, InstanceBuilder::new("PlayerGui"));
		let gui = model.child(player, InstanceBuilder::new("ScreenGui").with_property("ScreenInsets", Enum::from_u32(1)));
		let frame = model.child(
			gui,
			InstanceBuilder::new("ViewportFrame")
				.with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)))
				.with_property("BackgroundColor3", Color3::new(40.0 / 255.0, 40.0 / 255.0, 40.0 / 255.0))
				.with_property("BorderSizePixel", 0i32)
				.with_property("BackgroundTransparency", 0.0f32)
				.with_property("ImageColor3", white)
				.with_property("Ambient", white)
				.with_property("LightColor", Color3::new(0.0, 0.0, 0.0))
				.with_property("CameraCFrame", cframe(glam::Affine3A::from_translation(glam::Vec3::Z * 10.0)))
				.with_property("CameraFieldOfView", 40.0f32),
		);
		let part = model.part(&PartSpec { size: glam::Vec3::new(4.0, 4.0, 0.2), color: [160, 190, 210], material: 272, cast_shadow: false, ..Default::default() });
		model.dom.transfer_within(part, frame);
		let mut doc = model.into_document();
		let mut kept = KeptWalk::new(&doc, false);
		let mut draw = |tint, background: f32, fade: f32| {
			let mut changes = Changes::default();
			for (name, value) in [
				("ImageColor3", Variant::Color3(tint)),
				("BackgroundTransparency", Variant::Float32(background)),
				("ImageTransparency", Variant::Float32(fade)),
			] {
				let properties = &mut doc.dom.get_by_ref_mut(frame).unwrap().properties;
				if properties.get(&ustr(name)) != Some(&value) {
					properties.insert(ustr(name), value);
					changes.props.push((frame, ustr(name)));
				}
			}
			kept.update_seen(&doc, &changes, None);
			let scene = kept.scene();
			assert_eq!(scene.guis.len(), 1);
			assert_eq!(scene.guis[0].viewports.len(), 1);
			let (images, stats) = renderer.render(scene, std::slice::from_ref(&request)).unwrap();
			assert!(stats.warnings.iter().all(|w| w.starts_with("nothing to frame")), "{:?}", stats.warnings);
			let rgb = |x: u32, y: u32| -> [u8; 3] {
				let i = ((y * width + x) * 4) as usize;
				images[0].rgba[i..i + 3].try_into().unwrap()
			};
			(rgb(8, 8), rgb(width / 2, height / 2), scene.guis[0].content_hash)
		};
		let plain = draw(white, 0.0, 0.0);
		let tinted = draw(orange, 0.0, 0.0);
		assert_eq!(plain.0, [40; 3]);
		assert_eq!(tinted.0, [40, 25, 0]);
		assert_ne!(plain.2, tinted.2);
		assert!(plain.1.iter().all(|&c| c > 80), "missing plate: {plain:?}");
		let green = (f32::from(plain.1[1]) * 160.0 / 255.0).round() as u8;
		assert!(tinted.1[0].abs_diff(plain.1[0]) <= 1 && tinted.1[1].abs_diff(green) <= 1 && tinted.1[2] == 0, "{plain:?} {tinted:?}");
		assert_eq!(draw(white, 0.0, 0.0), plain);
		let clear = draw(orange, 1.0, 0.0);
		let half = draw(orange, 1.0, 0.5);
		assert_eq!(half.0, clear.0);
		assert_eq!(half.2, clear.2);
		for ((a, b), c) in clear.1.into_iter().zip(clear.0).zip(half.1) {
			assert!((i32::from(a) + i32::from(b) - 2 * i32::from(c)).abs() <= 4, "{clear:?} {half:?}");
		}
	}

	/// A ScreenGui's ViewportFrame over the whole screen, as a portal arm is drawn: its world through its
	/// own camera, laid over the finished image at its ScreenGui's place among the others by DisplayOrder;
	/// a mesh at vertex alpha 0 hides what lies behind it in that world and is a hole through the picture
	/// to what is under the ScreenGui.
	#[test]
	fn a_screen_guis_viewport_frame_draws_its_world_over_the_screen() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Color3, Content, Enum, Matrix3, UDim, UDim2, Variant, Vector3};

		let state = FixtureState::new("screen-viewport");
		let renderer = state.renderer();
		let mask_mesh = state.path().join("mask.mesh");
		std::fs::write(&mask_mesh, super::super::vertex_colour_tests::quad_mesh([0, 0, 0, 0])).unwrap();
		let mask_uri = file_uri(&mask_mesh);
		let whole = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
		let (width, height) = (128u32, 64u32);
		// a cover over the screen's top half in a ScreenGui at `cover_order`; the frame's at -5
		let draw = |cover_order: i32| -> Vec<u8> {
			let mut model = ModelBuilder::new("Scene");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
			let view = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("View").with_property("ScreenInsets", Enum::from_u32(1)).with_property("DisplayOrder", -5i32));
			let frame = model.child(
				view,
				InstanceBuilder::new("ViewportFrame").with_property("Size", whole).with_property("BackgroundTransparency", 1.0f32).with_property("Ambient", Color3::new(1.0, 1.0, 1.0)).with_property("LightColor", Color3::new(0.0, 0.0, 0.0)),
			);
			let world = model.child(frame, InstanceBuilder::new("WorldModel"));
			// a red plate 4 studs square at the origin, the mask's quad over its +X half a stud nearer
			let plate = model.part(&PartSpec { name: "Plate".into(), size: glam::Vec3::new(4.0, 4.0, 0.2), color: [255, 0, 0], material: 272, cast_shadow: false, ..Default::default() });
			let mask = model.part(&PartSpec { class: "MeshPart", name: "Mask".into(), cframe: glam::Affine3A::from_translation(glam::Vec3::new(2.0, 0.0, 1.0)), size: glam::Vec3::new(4.0, 4.0, 0.05), color: [0, 0, 0], material: 272, cast_shadow: false, ..Default::default() });
			model.set(mask, "MeshContent", Content::from_uri(mask_uri.as_str()));
			model.set(mask, "InitialSize", Vector3::new(4.0, 4.0, 0.05));
			for part in [plate, mask] {
				model.dom.transfer_within(part, world);
			}
			let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 10.0), Matrix3::identity())).with_property("FieldOfView", 40.0f32));
			model.set(frame, "CurrentCamera", Variant::Ref(camera));
			model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Cover").with_property("ScreenInsets", Enum::from_u32(1)).with_property("DisplayOrder", cover_order));
			let scene = crate::scene::extract::extract(&model.into_document());
			assert_eq!(scene.guis.len(), 2, "{:?}", scene.warnings);
			// (a GUI pixel a pixel: the frame's picture the view's size)
			let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 }, background: super::super::Background::Color([0.0, 0.0, 1.0]), bloom: false, gui_scale: Some(1.0), ..Default::default() };
			// r-interface's images of the two ScreenGuis: the frame's without a background, transparent; the cover's
			// top half opaque white
			let images = filled_images(&scene, &request, &|draw, _, row, rows| if scene.guis[draw.gui].path.ends_with("Cover") && row < rows / 2 { [255; 4] } else { [0; 4] });
			let (image, stats) = view_with_images(&renderer, &scene, &request, images);
			// (the world itself is empty: the screen is the background's blue)
			assert!(stats.warnings.iter().all(|warning| warning.starts_with("nothing to frame")), "{:?}", stats.warnings);
			image.rgba
		};
		// a point of the frame's world on the screen (its camera is the view's): one stud is 8.8 pixels
		let focal = height as f32 * 0.5 / 20f32.to_radians().tan();
		let at = |image: &[u8], x: f32, y: f32| -> [u8; 3] {
			let (column, row) = ((width as f32 * 0.5 + x * focal / 10.0) as u32, (height as f32 * 0.5 - y * focal / 10.0) as u32);
			let index = ((row * width + column) * 4) as usize;
			[image[index], image[index + 1], image[index + 2]]
		};
		let red = |pixel: [u8; 3]| pixel[0] > 200 && pixel[1] < 40 && pixel[2] < 40;
		// the background's blue through the tone curve (184 of 255)
		let blue = |pixel: [u8; 3]| pixel[0] < 40 && pixel[1] < 40 && pixel[2] > 150;
		let white = |pixel: [u8; 3]| pixel.iter().all(|value| *value > 215);
		for (cover_order, cover_over) in [(0, true), (-10, false)] {
			let image = draw(cover_order);
			let case = format!("cover at DisplayOrder {cover_order}");
			// the plate where no mask hides it, over the screen; beside it and where the mask hides it the
			// screen shows through
			assert!(red(at(&image, -1.0, -1.0)), "{case}: the plate {:?}", at(&image, -1.0, -1.0));
			assert!(blue(at(&image, 1.0, -1.0)), "{case}: the mask's hole {:?}", at(&image, 1.0, -1.0));
			assert!(blue(at(&image, -3.0, -1.0)), "{case}: beside the plate {:?}", at(&image, -3.0, -1.0));
			// the top half: the cover over the picture, or under it and seen through the mask's hole
			let plate = at(&image, -1.0, 1.0);
			assert!(if cover_over { white(plate) } else { red(plate) }, "{case}: the plate under the cover {plate:?}");
			assert!(white(at(&image, 1.0, 1.0)), "{case}: the mask's hole over the cover {:?}", at(&image, 1.0, 1.0));
		}
	}

	/// A ScreenGui's ViewportFrame turned by its Rotation turns its picture with it, about the frame's centre, and
	/// its UIGradient mixes colours in squared values (fixtures/screen-guis.luau "vp-rotation" and "vp-shape" in a
	/// Roblox client: the turned frame 80.0 -> 99.2 % within 2 of 255, the gradient 15.6 -> 99.6 %).
	#[test]
	fn a_screen_guis_viewport_frame_turns_its_picture_and_mixes_its_gradient_as_a_client() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Color3, ColorSequence, ColorSequenceKeypoint, Enum, Matrix3, UDim, UDim2, Variant, Vector3};

		let state = FixtureState::new("screen-viewport-turn");
		let renderer = state.renderer();
		let (width, height) = (160u32, 160u32);
		// a frame 80 x 20 GUI pixels at the view's centre, holding a white plate wider than its picture under white
		// ambient light; turned 90 degrees, or shaded by a red-to-white UIGradient
		let draw = |rotation: f32, gradient: bool| -> Vec<u8> {
			let mut model = ModelBuilder::new("Scene");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
			let view = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("View").with_property("ScreenInsets", Enum::from_u32(1)));
			let frame = model.child(
				view,
				InstanceBuilder::new("ViewportFrame")
					.with_property("AnchorPoint", rbx_dom_weak::types::Vector2::new(0.5, 0.5))
					.with_property("Position", UDim2::new(UDim::new(0.5, 0), UDim::new(0.5, 0)))
					.with_property("Size", UDim2::new(UDim::new(0.0, 80), UDim::new(0.0, 20)))
					.with_property("BackgroundTransparency", 1.0f32)
					.with_property("Rotation", rotation)
					.with_property("Ambient", Color3::new(1.0, 1.0, 1.0))
					.with_property("LightColor", Color3::new(0.0, 0.0, 0.0)),
			);
			if gradient {
				model.child(frame, InstanceBuilder::new("UIGradient").with_property("Color", ColorSequence { keypoints: vec![ColorSequenceKeypoint::new(0.0, Color3::new(1.0, 0.0, 0.0)), ColorSequenceKeypoint::new(1.0, Color3::new(1.0, 1.0, 1.0))] }));
			}
			let world = model.child(frame, InstanceBuilder::new("WorldModel"));
			let plate = model.part(&PartSpec { name: "Plate".into(), size: glam::Vec3::new(40.0, 40.0, 0.2), color: [255, 255, 255], material: 272, cast_shadow: false, ..Default::default() });
			model.dom.transfer_within(plate, world);
			let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 10.0), Matrix3::identity())).with_property("FieldOfView", 40.0f32));
			model.set(frame, "CurrentCamera", Variant::Ref(camera));
			let scene = crate::scene::extract::extract(&model.into_document());
			assert_eq!(scene.guis.len(), 1, "{:?}", scene.warnings);
			let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 }, background: super::super::Background::Color([0.0, 0.0, 1.0]), bloom: false, gui_scale: Some(1.0), ..Default::default() };
			// r-interface's image of the ScreenGui: nothing of its own (the frame has no background)
			view_with_images(&renderer, &scene, &request, filled_images(&scene, &request, &|_, _, _, _| [0; 4])).0.rgba
		};
		let at = |image: &[u8], x: u32, y: u32| -> [u8; 3] {
			let index = ((y * width + x) * 4) as usize;
			[image[index], image[index + 1], image[index + 2]]
		};
		let white = |pixel: [u8; 3]| pixel.iter().all(|value| *value > 230);
		let blue = |pixel: [u8; 3]| pixel[0] < 40 && pixel[1] < 40 && pixel[2] > 150;
		let upright = draw(0.0, false);
		assert!(white(at(&upright, 110, 80)) && blue(at(&upright, 80, 110)), "upright: {:?} {:?}", at(&upright, 110, 80), at(&upright, 80, 110));
		// turned a quarter: 20 wide and 80 tall about the same centre
		let turned = draw(90.0, false);
		assert!(white(at(&turned, 80, 110)) && blue(at(&turned, 110, 80)), "turned: {:?} {:?}", at(&turned, 80, 110), at(&turned, 110, 80));
		// a quarter of the way across: green sqrt(0.25) of the white, not 0.25
		let shaded = draw(0.0, true);
		let quarter = at(&shaded, 60, 80);
		assert!(quarter[0] > 230 && (110..=145).contains(&quarter[1]), "a quarter across the gradient: {quarter:?}");
	}

	/// A 64 x 64 view filled by a ScreenGui's ViewportFrame (transparent background, over black) whose camera at
	/// (0, 0, 10) looks down -Z with a field of view of 40, of Ambient `ambient` and LightColor `light` (greys,
	/// sRGB 0..1), holding `parts`: the view's picture.
	fn frame_picture(name: &str, ambient: f32, light: f32, parts: &[crate::scene::build::PartSpec]) -> Vec<u8> {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::ModelBuilder;
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Color3, Enum, Matrix3, UDim, UDim2, Variant, Vector3};

		let state = FixtureState::new(name);
		let renderer = state.renderer();
		let (width, height) = (64u32, 64u32);
		let mut model = ModelBuilder::new("Scene");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
		let view = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("View").with_property("ScreenInsets", Enum::from_u32(1)));
		let frame = model.child(
			view,
			InstanceBuilder::new("ViewportFrame")
				.with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0)))
				.with_property("BackgroundTransparency", 1.0f32)
				.with_property("Ambient", Color3::new(ambient, ambient, ambient))
				.with_property("LightColor", Color3::new(light, light, light)),
		);
		let world = model.child(frame, InstanceBuilder::new("WorldModel"));
		for spec in parts {
			let part = model.part(spec);
			model.dom.transfer_within(part, world);
		}
		let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 10.0), Matrix3::identity())).with_property("FieldOfView", 40.0f32));
		model.set(frame, "CurrentCamera", Variant::Ref(camera));
		let scene = crate::scene::extract::extract(&model.into_document());
		let request = ViewRequest { width, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, gui_scale: Some(1.0), ..Default::default() };
		view_with_images(&renderer, &scene, &request, filled_images(&scene, &request, &|_, _, _, _| [0; 4])).0.rgba
	}

	/// A part of `size` at `z`, of `color`, `material` and Transparency `transparency`, facing the frame's camera.
	fn frame_part(z: f32, size: f32, color: [u8; 3], material: u32, transparency: f32) -> crate::scene::build::PartSpec {
		crate::scene::build::PartSpec { name: "Plate".into(), cframe: glam::Affine3A::from_translation(glam::Vec3::new(0.0, 0.0, z)), size: glam::Vec3::new(size, size, 0.2), color, material, transparency, cast_shadow: false, ..Default::default() }
	}

	/// The red, green and blue at the middle of a 64 x 64 picture.
	fn middle(picture: &[u8]) -> [u8; 3] {
		let at = ((32 * 64 + 32) * 4) as usize;
		[picture[at], picture[at + 1], picture[at + 2]]
	}

	/// Neon in a ScreenGui's ViewportFrame emits 0.515 of what it emits in the world, and the little light every
	/// surface there shows beside it: a grey 0.5 plate (stored as 127) reads 230 of 255 and an orange one's blue,
	/// at 0, 6, as in a Roblox client (fixtures/screen-guis.luau "vp-neon-ladder", "vp-neon-zero"); half read
	/// 227, and the blue 0 before the floor.
	#[test]
	fn neon_in_a_viewport_frame_glows_as_in_a_client() {
		let grey = middle(&frame_picture("neon", 0.0, 0.0, &[frame_part(0.0, 20.0, [127, 127, 127], 288, 0.0)]));
		assert!((229..=231).contains(&grey[0]), "a grey 0.5 Neon plate in a frame reads {grey:?}, a client 230");
		let orange = middle(&frame_picture("neon-zero", 0.0, 0.0, &[frame_part(0.0, 20.0, [255, 127, 0], 288, 0.0)]));
		assert!((5..=7).contains(&orange[2]), "an orange Neon plate's blue in a frame reads {orange:?}, a client 6");
	}

	/// Every surface in a ViewportFrame's world shows a little light whatever its colour, the larger of it and its
	/// ambient: a black plate unlit reads 6 of 255 where the frame's background stays 0, a grey 0.05 one under an
	/// Ambient of 200 reads 10, not 12 (fixtures/screen-guis.luau "vp-floor" in a Roblox client: 5-6 and 10.2).
	#[test]
	fn a_viewport_frames_surfaces_show_a_little_light_whatever_their_colour() {
		let picture = frame_picture("floor", 0.0, 0.0, &[frame_part(0.0, 2.0, [0, 0, 0], 272, 0.0)]);
		let black = middle(&picture);
		assert!((5..=7).contains(&black[0]), "an unlit black plate in a frame reads {black:?}, a client 6");
		assert_eq!(&picture[..3], &[0, 0, 0], "the frame's background stays as it is");
		let dark = middle(&frame_picture("floor-ambient", 200.0 / 255.0, 0.0, &[frame_part(0.0, 20.0, [13, 13, 13], 272, 0.0)]));
		assert!((9..=11).contains(&dark[0]), "a grey 0.05 plate under an Ambient of 200 in a frame reads {dark:?}, a client 10");
	}

	/// Glass in a ViewportFrame blends as a Roblox client draws it at its lowest quality: in display values its lit
	/// surface at 1 - 2T (premultiplied before the square root) over what is behind at 2T, its Transparency a byte cut
	/// down. White Glass at T 0.25 before a black and a white plate under an Ambient of 200 reads 144 and 242 of 255
	/// in a client, at T 0.5 before the black one 20 (fixtures/screen-guis.luau "vp-glass-grid", "vp-glass-half");
	/// the world's rule read 100, 175 and 0.
	#[test]
	fn glass_in_a_viewport_frame_blends_as_in_a_client() {
		let glass = |name: &str, back: [u8; 3], transparency: f32| middle(&frame_picture(name, 200.0 / 255.0, 0.0, &[frame_part(0.0, 20.0, [255, 255, 255], 1568, transparency), frame_part(-2.0, 30.0, back, 272, 0.0)]))[0];
		for (name, back, transparency, client) in [("glass-black", [0, 0, 0], 0.25, 144u8), ("glass-white", [255, 255, 255], 0.25, 242), ("glass-half", [0, 0, 0], 0.5, 20)] {
			let shown = glass(name, back, transparency);
			assert!(shown.abs_diff(client) <= 4, "white Glass at T {transparency} before {back:?} in a frame reads {shown}, a client {client}");
		}
	}

	/// A Humanoid's name over its head is drawn over the finished image at the text size its distance gives, fading
	/// out over the last tenth of NameDisplayDistance, and not while a part stands between the camera and the head
	/// (the scene board's name-tags in a 0.751 client).
	#[test]
	fn a_humanoids_name_is_planned_as_a_client_draws_it() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::guis::TagPart;
		use rbx_dom_weak::InstanceBuilder;

		// a rig whose head's centre is at the origin, its own torso under it, and a board `blocked` between
		let scene = |blocked: bool| {
			let mut model = ModelBuilder::new("Scene");
			let rig = model.child(model.model, InstanceBuilder::new("Model").with_name("Rig"));
			for (name, at, size) in [("Head", glam::Vec3::ZERO, glam::Vec3::new(2.0, 1.0, 1.0)), ("Torso", glam::Vec3::new(0.0, -1.5, 0.0), glam::Vec3::new(2.0, 2.0, 1.0))] {
				let part = model.part(&PartSpec { name: name.into(), cframe: glam::Affine3A::from_translation(at), size, ..Default::default() });
				model.dom.transfer_within(part, rig);
			}
			model.child(rig, InstanceBuilder::new("Humanoid").with_property("Health_XML", 50.0f32));
			if blocked {
				model.part(&PartSpec { name: "Board".into(), cframe: glam::Affine3A::from_translation(glam::Vec3::new(0.0, 0.0, 5.0)), size: glam::Vec3::new(4.0, 4.0, 0.2), ..Default::default() });
			}
			crate::scene::extract::extract(&model.into_document())
		};
		let open = scene(false);
		let [gui] = open.guis.as_slice() else {
			panic!("one name tag: {:?}", open.guis.iter().map(|gui| &gui.path).collect::<Vec<_>>());
		};
		let GuiKind::NameTag(tag) = &gui.kind else {
			panic!("a name tag");
		};
		assert_eq!((tag.health, tag.contents.len()), (Some(0.5), 15), "half health: at each of three sizes the name, with its bar, the bar alone, its frame, its strip");
		let plan_at = |scene: &Scene, distance: f32| {
			let request = ViewRequest { width: 400, height: 300, camera: CameraSpec::LookAt { eye: [0.0, 0.0, distance], target: [0.0; 3], fov: 70.0 }, gui_scale: Some(1.0), ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			plan_with_skips(scene, &camera, &request)
		};
		for (distance, size, opacity) in [(10.0, 0, 1.0), (30.0, 1, 1.0), (60.0, 2, 1.0)] {
			let (draws, skipped) = plan_at(&open, distance);
			let [draw] = draws.as_slice() else {
				panic!("at {distance}: {skipped:?}");
			};
			assert!(draw.overlay && draw.screen.is_none() && draw.tag == Some((size, TagPart::NameAndBar)), "at {distance}: {:?}", draw.tag);
			assert!((1.0 - draw.params[2] - opacity).abs() < 0.01, "at {distance}: opacity {}", 1.0 - draw.params[2]);
			assert_eq!(draw.key.canvas(), tag.canvases[size]);
		}
		// fading: the name in a content of its own, its text at 0.6 (in 64ths) and its edge at 0.6 twice over, the bar in two layers
		let (draws, skipped) = plan_at(&open, 94.0);
		let parts: Vec<_> = draws.iter().map(|draw| draw.tag.expect("a tag")).collect();
		assert_eq!(parts, [TagPart::Name, TagPart::BarFrame, TagPart::BarStrip].map(|part| (2, part)), "{skipped:?}");
		let [name, frame, strip] = draws.as_slice() else {
			panic!("at 94: {skipped:?}");
		};
		let (opacity, content) = name.fading.as_ref().expect("a fading name");
		assert!((opacity - 0.6).abs() < 0.01 && name.params[2] == 0.0, "{opacity}");
		// (the bar in its two layers, each at the fade's opacity, on the name's canvas)
		for layer in [frame, strip] {
			assert!(layer.fading.is_none() && (layer.params[2] - 0.4).abs() < 0.01 && layer.key.canvas() == tag.canvases[2], "{:?}", layer.params);
		}
		let dom = rbx_binary::from_reader(content.as_slice()).unwrap();
		let label = dom.descendants().find(|instance| instance.class == "TextLabel").expect("its TextLabel");
		let transparency = |name: &str| match label.properties.get(&name.into()) {
			Some(rbx_dom_weak::types::Variant::Float32(value)) => *value,
			other => panic!("{name}: {other:?}"),
		};
		assert!((transparency("TextTransparency") - (1.0 - opacity)).abs() < 1e-5 && (transparency("TextStrokeTransparency") - (1.0 - 0.5 * opacity)).abs() < 1e-5);
		// the size goes by the point over the head: from above, 20.6 studs from the head and 19.1 from the point, the larger
		let above = ViewRequest { width: 400, height: 300, camera: CameraSpec::LookAt { eye: [0.01, 20.5, -2.0], target: [0.0; 3], fov: 45.0 }, gui_scale: Some(1.0), ..Default::default() };
		let (draws, _) = plan_with_skips(&open, &above.camera.place(None, 400, 300), &above);
		assert_eq!(draws.first().and_then(|draw| draw.tag).map(|(size, _)| size), Some(0), "seen from above");
		let (draws, skipped) = plan_at(&open, 101.0);
		assert!(draws.is_empty() && skipped.iter().any(|entry| entry.reason == "beyond NameDisplayDistance"), "{skipped:?}");
		let (draws, skipped) = plan_at(&scene(true), 10.0);
		assert!(draws.is_empty() && skipped.iter().any(|entry| entry.reason == "hidden behind a part"), "{skipped:?}");
	}


	/// With the local player a client recording names (`~Players`), name tags are drawn for its character:
	/// distances from its Head, a Viewer's limits and NameOcclusion its Humanoid's, its own name never, the bar
	/// fading by its own limit and shown past the name's; with no character, from the camera; a playback's
	/// Character sets move the viewer (fixtures/name-tags.luau "viewer" in a Roblox client).
	#[test]
	fn name_tags_are_drawn_for_the_recordings_local_player() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::guis::{SkippedGui, TagPart};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, Variant};

		// a rig whose head's centre is at `at` (a Humanoid with `humanoid`'s properties) in the scene's model
		let rig = |model: &mut ModelBuilder, name: &str, at: glam::Vec3, humanoid: InstanceBuilder| {
			let rig = model.child(model.model, InstanceBuilder::new("Model").with_name(name));
			for (part, offset, size) in [("Head", glam::Vec3::ZERO, glam::Vec3::new(2.0, 1.0, 1.0)), ("Torso", glam::Vec3::new(0.0, -1.5, 0.0), glam::Vec3::new(2.0, 2.0, 1.0))] {
				let part = model.part(&PartSpec { name: part.into(), cframe: glam::Affine3A::from_translation(at + offset), size, ..Default::default() });
				model.dom.transfer_within(part, rig);
			}
			model.child(rig, humanoid);
			rig
		};
		// the rig `Seen` at the origin and the local player's character `Me` with its Humanoid's properties,
		// its Head at `me`, a board between the camera (on +Z) and Seen's head when `blocked`; `local`: the
		// document names the local player (its Character Me, or none)
		let scene = |me: glam::Vec3, mine: InstanceBuilder, seen: InstanceBuilder, blocked: bool, local: Option<bool>| {
			let mut model = ModelBuilder::new("Scene");
			rig(&mut model, "Seen", glam::Vec3::ZERO, seen);
			let character = rig(&mut model, "Me", me, mine);
			if blocked {
				model.part(&PartSpec { name: "Board".into(), cframe: glam::Affine3A::from_translation(glam::Vec3::new(0.0, 0.0, 5.0)), size: glam::Vec3::new(4.0, 4.0, 0.2), ..Default::default() });
			}
			if let Some(with_character) = local {
				let root = model.dom.root_ref();
				let players = model.dom.insert(root, InstanceBuilder::new("Players").with_name("~Players"));
				let character = if with_character { character } else { rbx_dom_weak::types::Ref::none() };
				model.dom.insert(players, InstanceBuilder::new("Player").with_name("Player").with_property("Character", Variant::Ref(character)));
			}
			let mut document = model.into_document();
			document.play = true;
			document
		};
		let humanoid = || InstanceBuilder::new("Humanoid");
		let hurt = || InstanceBuilder::new("Humanoid").with_property("HealthDisplayType", Enum::from_u32(1));
		// the draws of Seen's tag (name and bar parts with their opacities) with the camera `distance` out on +Z
		let plan_seen = |document: &crate::scene::load::Document, distance: f32| -> (Vec<(TagPart, f32)>, Vec<SkippedGui>) {
			let scene = crate::scene::extract::extract(document);
			let request = ViewRequest { width: 400, height: 300, camera: CameraSpec::LookAt { eye: [0.0, 0.0, distance], target: [0.0; 3], fov: 70.0 }, gui_scale: Some(1.0), ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			let (draws, skipped) = plan_with_skips(&scene, &camera, &request);
			let seen = scene.guis.iter().position(|gui| gui.path.ends_with("Seen.Humanoid")).expect("Seen's tag");
			let parts = draws.iter().filter(|draw| draw.gui == seen).map(|draw| (draw.tag.expect("a tag").1, draw.fading.as_ref().map_or(1.0 - draw.params[2], |(opacity, _)| *opacity))).collect();
			(parts, skipped.into_iter().filter(|skip| skip.path.ends_with("Seen.Humanoid")).collect())
		};
		let near = |a: f32, b: f32| (a - b).abs() < 0.01;
		// the camera 15 studs out, the local character's Head 95 studs off: (100 - 95) / 10 = 0.5 (from the
		// camera the old law would draw it whole)
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 95.0), humanoid(), humanoid(), false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, opacity)] if near(*opacity, 0.5)), "{parts:?}");
		// its own name never shows, whatever the distance
		let document = scene(glam::Vec3::new(0.0, 0.0, -6.0), humanoid(), humanoid(), false, Some(true));
		let tags = crate::scene::extract::extract(&document);
		let request = ViewRequest { width: 400, height: 300, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 15.0], target: [0.0; 3], fov: 70.0 }, gui_scale: Some(1.0), ..Default::default() };
		let (_, skipped) = plan_with_skips(&tags, &request.camera.place(None, 400, 300), &request);
		assert!(skipped.iter().any(|skip| skip.path.ends_with("Me.Humanoid") && skip.reason == "the local character's own"), "{skipped:?}");
		// a Viewer's limit is the local character's NameDisplayDistance (50: 47 studs off 0.6); a Subject keeps its own
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 47.0), humanoid().with_property("NameDisplayDistance", 50.0f32), humanoid(), false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, opacity)] if near(*opacity, 0.6)), "{parts:?}");
		let subject = humanoid().with_property("DisplayDistanceType", Enum::from_u32(1)).with_property("NameDisplayDistance", 200.0f32);
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 150.0), humanoid(), subject, false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, opacity)] if near(*opacity, 1.0)), "{parts:?}");
		// the local character's NameOcclusion decides: OccludeAll hides the name behind the board, NoOcclusion and
		// EnemyOcclusion show it (the rig's own ignored)
		for (occlusion, shown) in [(2, false), (0, true), (1, true)] {
			let mine = humanoid().with_property("NameOcclusion", Enum::from_u32(occlusion));
			let seen = humanoid().with_property("NameOcclusion", Enum::from_u32(0));
			let (parts, skipped) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 30.0), mine, seen, true, Some(true)), 28.0);
			assert_eq!(!parts.is_empty(), shown, "NameOcclusion {occlusion}: {parts:?} {skipped:?}");
		}
		// the bar fades by HealthDisplayDistance on its own, and shows past the name's distance
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 47.0), humanoid().with_property("HealthDisplayDistance", 50.0f32), hurt(), false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, name), (TagPart::BarFrame, frame), (TagPart::BarStrip, strip)] if near(*name, 1.0) && near(*frame, 0.6) && near(*strip, 0.6)), "{parts:?}");
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 40.0), humanoid().with_property("NameDisplayDistance", 30.0f32), hurt(), false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Bar, bar)] if near(*bar, 1.0)), "{parts:?}");
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 40.0), humanoid(), hurt(), false, Some(true)), 15.0);
		assert!(matches!(parts.as_slice(), [(TagPart::NameAndBar, opacity)] if near(*opacity, 1.0)), "{parts:?}");
		// no character, and no local player at all: from the camera, (100 - 95) / 10
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 300.0), humanoid(), humanoid(), false, Some(false)), 95.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, opacity)] if near(*opacity, 0.5)), "{parts:?}");
		let (parts, _) = plan_seen(&scene(glam::Vec3::new(0.0, 0.0, 300.0), humanoid(), humanoid(), false, None), 95.0);
		assert!(matches!(parts.as_slice(), [(TagPart::Name, opacity)] if near(*opacity, 0.5)), "{parts:?}");
		// a playback's Character sets: Seen is the local character from 0.3 s (its own tag gone), Me again from 0.6
		let mut document = scene(glam::Vec3::new(0.0, 0.0, 95.0), humanoid(), humanoid(), false, Some(true));
		let playback: crate::scene::playback::Playback = serde_json::from_value(serde_json::json!({
			"actions": [
				{"at": 0.3, "set": {"Character": "Scene.Seen"}, "target": "~Players.Player"},
				{"at": 0.6, "set": {"Character": "Scene.Me"}, "target": "~Players.Player"}
			],
			"play": true
		}))
		.unwrap();
		for (time, shown) in [(0.2, true), (0.45, false), (0.7, true)] {
			let resolved = playback.resolve_at(&document, time).unwrap();
			let undo = resolved.apply_state(&mut document).unwrap();
			let (parts, skipped) = plan_seen(&document, 15.0);
			assert_eq!(!parts.is_empty(), shown, "at {time}: {parts:?} {skipped:?}");
			if !shown {
				assert!(skipped.iter().any(|skip| skip.reason == "the local character's own"), "at {time}: {skipped:?}");
			}
			undo.restore(&mut document);
		}
	}

	#[test]
	fn overflow_margins() {
		// a quarter of the canvas and 8 GUI pixels on each side, in whole device pixels
		let key = GuiKey::new(7, [200.0, 100.0], 1.5, false);
		assert_eq!(key.margin(), [87, 50]);
		let [left, top, right, bottom] = key.extent();
		assert!((left + 87.0 / 300.0).abs() < 1e-6 && (top + 50.0 / 150.0).abs() < 1e-6);
		assert!((right - 1.0 - 87.0 / 300.0).abs() < 1e-6 && (bottom - 1.0 - 50.0 / 150.0).abs() < 1e-6);
		assert_eq!(r_interface::image_size(key.canvas(), key.scale(), key.margin()), (300 + 174, 150 + 100));
	}

	/// Content past the margins: the key and the file's name stay the GUI's own; the image's fit says the rest, and its quad
	/// reaches out on that side alone, the canvas's pixels where they were.
	#[test]
	fn a_reach_moves_one_edge_of_the_quad_and_no_key() {
		for key in [GuiKey::new(7, [120.0, 40.0], 1.5, false), GuiKey::new(7, [66.0, 41.0], 3.0, false).with_glyph_scale(1.5)] {
			let name = key.file_name();
			let [left, top, right, bottom] = key.extent();
			// a canvas of 12 x 4 studs on its plane
			let at = |x: f32, y: f32| Vec3::new(5.0 + x * 12.0, 3.0 - y * 4.0, -2.0);
			let draw = GuiDraw {
				gui: 0,
				key,
				local_snaps: Arc::from([]),
				corners: [at(left, top), at(right, top), at(left, bottom), at(right, bottom)],
				normal: Vec3::Z,
				params: [0.0; 4],
				center: Vec3::ZERO,
				sort_offset: 0.0,
				overlay: false,
				screen: None,
				framed: Vec::new(),
				tag: None,
				fading: None,
				numbers: None,
			};
			assert_eq!(draw.corners_for(&key.fit_reaching([0.0; 4])), draw.corners, "a GUI that fits: the quad as planned");
			for side in 0..4 {
				let mut reach = [0.0; 4];
				reach[side] = 200.0;
				let fit = key.fit_reaching(reach);
				for (other, (margin, own)) in fit.margins.iter().zip(key.fit().margins).enumerate() {
					assert_eq!(*margin > own, other == side, "side {other} for a reach on {side}");
				}
				assert!(fit.margins[side] as f32 >= 200.0 * key.scale());
				let extent = fit.extent(key.canvas());
				let corners = draw.corners_for(&fit);
				for (corner, (x, y)) in corners.iter().zip([(0, 1), (2, 1), (0, 3), (2, 3)]) {
					assert!(corner.distance(at(extent[x], extent[y])) < 1e-4, "side {side}: {corner}");
				}
				// the texture's share of the canvas is the quad's
				let (width, height) = fit.size(key.canvas());
				let [u, v] = texture_uv(&key, &fit, (width, height));
				let across = (corners[1] - corners[0]).length() / 12.0 * key.canvas()[0] * fit.scale;
				let down = (corners[2] - corners[0]).length() / 4.0 * key.canvas()[1] * fit.scale;
				assert!((across - u * width as f32).abs() < 1e-2 && (down - v * height as f32).abs() < 1e-2);
			}
			assert_eq!((key.file_name(), name.contains("-overflow")), (name, true));
		}
		// one that clips has no margins whatever it is told
		let clips = GuiKey::new(7, [120.0, 40.0], 1.5, true);
		assert_eq!(clips.fit_reaching([500.0; 4]), clips.fit());
	}

	/// SurfaceGui.MaxDistance and BillboardGui.MaxDistance measure how far the panel is from the camera.
	/// The board is six studs ahead but eight to the side. Both its centre and its near face are over nine studs away.
	/// https://create.roblox.com/docs/reference/engine/classes/SurfaceGui#MaxDistance
	/// https://create.roblox.com/docs/reference/engine/classes/BillboardGui#MaxDistance
	#[test]
	fn orthographic_world_guis_use_the_camera_position_for_max_distance() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, UDim, UDim2};

		let request = ViewRequest { width: 400, height: 200, ..Default::default() };
		let camera = Camera::orthographic(glam::Affine3A::from_translation(Vec3::new(-8.0, 0.0, 6.0)), 20.0);
		let size = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
		for (limit, hidden) in [(9.0f32, 2), (11.0, 0), (0.0, 0)] {
			let mut model = ModelBuilder::new("Panels");
			let board = model.part(&PartSpec { size: Vec3::ONE, ..Default::default() });
			for gui in [InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(2)), InstanceBuilder::new("BillboardGui").with_property("Size", size)] {
				model.child(board, gui.with_property("MaxDistance", limit).with_child(InstanceBuilder::new("Frame").with_property("Size", size)));
			}
			let scene = crate::scene::extract::extract(&model.into_document());
			let (draws, skipped) = plan_with_skips(&scene, &camera, &request);
			assert_eq!((draws.len(), skipped.len()), (2 - hidden, hidden), "MaxDistance {limit}");
			assert!(skipped.iter().all(|skip| skip.reason == "beyond MaxDistance"));
		}
	}

	/// BillboardGui.Size combines a size in studs with a pixel offset. In an orthographic view
	/// of 20 studs over 200 pixels, four studs always span 40 pixels, even far from the camera.
	/// https://create.roblox.com/docs/reference/engine/classes/Camera#ProjectionType
	/// https://create.roblox.com/docs/reference/engine/classes/BillboardGui#Size
	#[test]
	fn orthographic_billboards_keep_their_stud_size_at_any_distance() {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{UDim, UDim2};

		let mut model = ModelBuilder::new("Panels");
		let board = model.part(&PartSpec { size: Vec3::ONE, ..Default::default() });
		let size = UDim2::new(UDim::new(4.0, 6), UDim::new(2.0, 4));
		for overlay in [false, true] {
			model.child(
				board,
				InstanceBuilder::new("BillboardGui")
					.with_property("Size", size)
					.with_property("AlwaysOnTop", overlay)
					.with_property("ClipsDescendants", true)
					.with_child(InstanceBuilder::new("Frame")),
			);
		}
		let scene = crate::scene::extract::extract(&model.into_document());
		let request = ViewRequest { width: 400, height: 200, gui_scale: Some(2.0), supersample: 2, ..Default::default() };
		for away in [6.0, 8192.0] {
			let camera = Camera::orthographic(glam::Affine3A::from_translation(Vec3::Z * away), 20.0);
			let draws = plan(&scene, &camera, &request);
			assert_eq!(draws.len(), 2);
			assert_ne!(draws[0].overlay, draws[1].overlay);
			let projection = camera.view_projection(2.0);
			for draw in draws {
				let [a, _, _, b] = draw.corners.map(|corner| projection.project_point3(corner));
				let pixels = [(b.x - a.x) * 200.0, (a.y - b.y) * 100.0];
				assert_eq!(pixels.map(f32::round), [52.0, 28.0], "{away} studs, overlay {}: {pixels:?}", draw.overlay);
			}
		}
	}

	/// The scene board's billboards as a 0.751 client draws them, 404 pixels tall at GUI scale 1.5: the first and last column and
	/// row of pixels each panel covers, with how many of the pixel's four samples (3 takes alike).
	/// Source: studio-automation sim/refs-gui/sim-53d9d2c world-text/billboard-px-at-5, gui/billboard-frame, world-text/billboard-offset-world
	#[test]
	fn a_billboard_lies_on_a_grid_of_whole_gui_pixels_as_recorded() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{UDim, UDim2, Vector3};

		assert_eq!((whole_gui_rows(1116, Some(1.5)), whole_gui_rows(1620, Some(3.0)), whole_gui_rows(404, None)), (1.0, 1.0, 1.0));
		assert!((whole_gui_rows(404, Some(1.5)) - 403.5 / 404.0).abs() < 1e-6);
		assert_eq!(whole_gui_rows(1, Some(3.0)), 1.0, "a view under a GUI pixel tall");
		let size = |x: (f32, i32), y: (f32, i32)| UDim2::new(UDim::new(x.0, x.1), UDim::new(y.0, y.1));
		type Panel = ([f32; 3], [f32; 3], UDim2, (&'static str, Vector3), [(i32, u32); 4]);
		let panels: [Panel; 3] = [
			([0.0, 3.5, -5.0], [0.0, 3.5, 0.0], size((0.0, 220), (0.0, 50)), ("StudsOffset", Vector3::new(0.0, 3.0, 0.0)), [(156, 1), (487, 1), (164, 4), (238, 4)]),
			([0.0, 3.0, 8.0], [0.0, 2.5, 0.0], size((4.0, 0), (2.0, 0)), ("StudsOffset", Vector3::new(0.0, 3.0, 0.0)), [(228, 4), (416, 4), (107, 4), (201, 4)]),
			([5.0, 3.0, -7.0], [0.0, 2.5, 0.0], size((0.0, 220), (0.0, 50)), ("StudsOffsetWorldSpace", Vector3::new(2.0, 2.5, 0.0)), [(72, 1), (402, 4), (142, 4), (216, 4)]),
		];
		for (eye, target, size, (offset, studs), client) in panels {
			let mut model = ModelBuilder::new("Board");
			let holder = model.part(&PartSpec { cframe: glam::Affine3A::from_translation(Vec3::new(0.0, 0.5, 0.0)), size: Vec3::ONE, ..Default::default() });
			model.child(
				holder,
				InstanceBuilder::new("BillboardGui").with_property("Size", size).with_property(offset, studs).with_property("ClipsDescendants", true).with_child(
					InstanceBuilder::new("Frame").with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0))),
				),
			);
			let scene = crate::scene::extract::extract(&model.into_document());
			let request = ViewRequest { width: 644, height: 404, gui_scale: Some(1.5), camera: CameraSpec::LookAt { eye, target, fov: 55.246_2 }, ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			let draws = plan(&scene, &camera, &request);
			assert_eq!(draws.len(), 1);
			let to_view = camera.world.inverse();
			let focal = 202.0 / (55.246_2f32.to_radians() * 0.5).tan();
			let pixel = |corner: Vec3| {
				let seen = to_view.transform_point3(corner);
				[322.0 + seen.x / -seen.z * focal, 202.0 - seen.y / -seen.z * focal]
			};
			let ([left, top], [right, bottom]) = (pixel(draws[0].corners[0]), pixel(draws[0].corners[3]));
			let samples = |low: f32, high: f32, at: i32| [0.125, 0.375, 0.625, 0.875].iter().filter(|&&sample| (low..high).contains(&(at as f32 + sample))).count() as u32;
			let ends = |low: f32, high: f32| {
				let covered: Vec<(i32, u32)> = (low.floor() as i32 - 1..=high.ceil() as i32).map(|at| (at, samples(low, high, at))).filter(|&(_, count)| count > 0).collect();
				[covered[0], covered[covered.len() - 1]]
			};
			let ([a, b], [c, d]) = (ends(left, right), ends(top, bottom));
			assert_eq!([a, b, c, d], client, "{offset} from {eye:?}: {left} to {right}, {top} to {bottom}");
		}
	}

	#[test]
	fn big_billboards_keep_their_proportions() {
		// a billboard too big for a texture at the image's scale: its texture is drawn at a smaller
		// scale, and the quad still gives the canvas its whole pixels and the margins their share
		use crate::render::camera::CameraSpec;
		use crate::scene::guis::BillboardGui;

		let billboard = BillboardGui { anchor: Vec3::ZERO, half_axes: [Vec3::ZERO; 3], size: [24.0, 0.0, 12.0, 0.0], size_offset: [0.0; 2], camera_offset: Vec3::ZERO, extents_offset: Vec3::ZERO, world_offset: Vec3::ZERO };
		let gui = Gui { base_content_hash: 7, content_hash: 7, ..bare_gui("Billboard", GuiKind::Billboard(billboard)) };
		let scene = Scene { guis: vec![gui], ..Default::default() };
		let request = ViewRequest { width: 1644, height: 1116, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -8.0], target: [0.0; 3], fov: 70.0 }, ..Default::default() };
		let camera = request.camera.place(None, request.width, request.height);
		let draws = plan(&scene, &camera, &request);
		let key = draws[0].key;
		assert!(key.scale() < 1.5, "{}", key.scale());
		let focal = 1116.0 * 0.5 / 35f32.to_radians().tan();
		let quad = (draws[0].corners[1] - draws[0].corners[0]).length() * focal / 8.0;
		let canvas = (24.0 * focal / 8.0).round();
		let texture_canvas = key.canvas()[0] * key.scale();
		let texture = texture_canvas + 2.0 * key.margin()[0] as f32;
		assert!((canvas / quad - texture_canvas / texture).abs() < 1e-3, "{canvas} of {quad} on screen, {texture_canvas} of {texture} in the texture");
	}

	#[test]
	fn screen_guis_cover_the_view_below_the_top_bar() {
		// a fade over the whole view and a HUD laid out below the top bar, in a recording of play (58 GUI
		// pixels) and in Studio's edit viewport (none); each drawn 1:1 into the image's pixels over the whole
		// view (a client clips none to its canvas), in the overlay layer, at the view's GUI scale (744 GUI
		// pixels tall, as billboards)
		use crate::render::camera::CameraSpec;
		use crate::scene::guis::ScreenGui;

		let screen = |name: &str, display_order: i32, area: ScreenArea| Gui {
			base_content_hash: display_order as u64,
			content_hash: display_order as u64,
			..bare_gui(&format!("PlayerGui.{name}"), GuiKind::Screen(ScreenGui { display_order, area }))
		};
		let request = ViewRequest { width: 1572, height: 862, supersample: 2, camera: CameraSpec::LookAt { eye: [2040.0, 2050.0, 2000.0], target: [2048.0; 3], fov: 70.0 }, ..Default::default() };
		let camera = request.camera.place(None, request.width, request.height);
		let pixel = |point: Vec3| {
			let clip = camera.view_projection(request.width as f32 / request.height as f32) * point.extend(1.0);
			((clip.x / clip.w + 1.0) * 0.5 * request.width as f32, (1.0 - clip.y / clip.w) * 0.5 * request.height as f32)
		};
		// and a bar in the top bar's band (TopbarSafeInsets: in a client the top 58 GUI pixels right of
		// Roblox's buttons, from 164; in Studio's edit viewport, which has none, the whole view)
		for play in [true, false] {
			let scene = Scene { guis: vec![screen("Transition", 3, ScreenArea::Whole), screen("Hud", 0, ScreenArea::BelowTopBar), screen("Bar", 1, ScreenArea::TopBar)], play, ..Default::default() };
			let draws = plan(&scene, &camera, &request);
			assert_eq!(draws.len(), 3);
			let scale = draws[0].key.scale();
			assert!((scale - 862.0 / 744.0).abs() < 1e-3 && draws.iter().all(|draw| draw.overlay && draw.key.clips), "the view's scale, whatever the supersampling");
			assert_eq!((draws[0].screen, draws[1].screen, draws[2].screen), (Some(3), Some(0), Some(1)));
			let view = [1572.0 / scale, 862.0 / scale];
			let layouts = if play {
				[None, Some([0.0, 58.0, view[0], view[1] - 58.0]), Some([164.0, 0.0, view[0] - 164.0, 58.0])]
			} else {
				[None, None, None]
			};
			for (draw, layout) in draws.iter().zip(layouts) {
				let [width, height] = draw.key.canvas().map(|size| size * scale);
				assert!((width - 1572.0).abs() < 0.01 && (height - 862.0).abs() < 0.01, "canvas {width} x {height} at play {play}");
				let (left, upper) = pixel(draw.corners[0]);
				let (right, lower) = pixel(draw.corners[3]);
				// Within two steps of a 32-bit place. This camera lies past 2,048 studs along the world's y (2,050) and along two of
				// its own axes (2,143 and -2,222), so both a corner's place in the world and the view matrix's translation (the
				// camera's place turned by its axes) are rounded to 1/4,096 stud. The corners lie ten studs away, where a stud is
				// 61.6 pixels: one step is 0.015 pixels.
				assert!(left.abs() < 0.03 && upper.abs() < 0.03 && (right - 1572.0).abs() < 0.03 && (lower - 862.0).abs() < 0.03, "{left},{upper} - {right},{lower}");
				match (draw.key.inset(), layout) {
					(None, None) => {}
					(Some(found), Some(expected)) => assert!(found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-3), "laid out in {found:?}, not {expected:?}"),
					(found, expected) => panic!("laid out in {found:?}, not {expected:?} at play {play}"),
				}
			}
		}
		// the world's AlwaysOnTop GUIs far to near, then the ScreenGuis by DisplayOrder (a tie keeps the scene's order)
		let mut layer = vec![(Some(2), 0.0), (None, 4.0), (Some(1), 0.0), (None, 9.0), (Some(1), 1.0)];
		layer.sort_by(|a, b| overlay_order(*a, *b));
		assert_eq!(layer, vec![(None, 9.0), (None, 4.0), (Some(1), 0.0), (Some(1), 1.0), (Some(2), 0.0)]);
	}

	/// A ScreenGui's ViewportFrame in a recording of play lies where its ScreenGui is laid out: below the top bar
	/// (CoreUISafeInsets) or in its band right of Roblox's buttons (TopbarSafeInsets), in the canvas of the whole
	/// view its image covers.
	#[test]
	fn a_screen_guis_viewport_frame_lies_in_its_inset() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Enum, Matrix3, UDim, UDim2, Variant, Vector3};

		for (insets, origin) in [(2, [0.0, 58.0]), (3, [164.0, 0.0])] {
			let mut model = ModelBuilder::new("Scene");
			let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
			let screen = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Hud").with_property("ScreenInsets", Enum::from_u32(insets)));
			let frame = model.child(
				screen,
				InstanceBuilder::new("ViewportFrame").with_property("Position", UDim2::new(UDim::new(0.0, 10), UDim::new(0.0, 20))).with_property("Size", UDim2::new(UDim::new(0.0, 100), UDim::new(0.0, 50))),
			);
			let world = model.child(frame, InstanceBuilder::new("WorldModel"));
			let part = model.part(&PartSpec { name: "Block".into(), ..Default::default() });
			model.dom.transfer_within(part, world);
			let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 10.0), Matrix3::identity())));
			model.set(frame, "CurrentCamera", Variant::Ref(camera));
			let mut scene = crate::scene::extract::extract(&model.into_document());
			scene.play = true;
			let request = ViewRequest { width: 800, height: 600, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 }, gui_scale: Some(1.0), ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			let draws = plan(&scene, &camera, &request);
			let [draw] = draws.as_slice() else {
				panic!("one ScreenGui: {:?}", scene.warnings);
			};
			assert_eq!(draw.key.canvas(), [800.0, 600.0], "the whole view");
			let [framed] = draw.framed.as_slice() else {
				panic!("one framed ViewportFrame");
			};
			let expected = [(origin[0] + 10.0) / 800.0, (origin[1] + 20.0) / 600.0, (origin[0] + 110.0) / 800.0, (origin[1] + 70.0) / 600.0];
			let rect = framed.place(draw, &scene.guis[0].viewports[framed.viewport], None).expect("a frame of some size").rect;
			assert!(rect.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-5), "ScreenInsets {insets}: {rect:?}, not {expected:?}");
		}
	}

	/// A Scene kept warm in SceneCache is not re-extracted when a local PNG referenced by one of its
	/// SurfaceGuis or BillboardGuis is rewritten on disk: `plan()` must re-stamp local files live so
	/// the GuiKey changes, and `r_interface::stage_local_files` must mark a moving file (A -> B -> A between
	/// plan and read) unstable so it is never kept under A's key.
	#[test]
	fn plan_stamps_local_gui_images_live_and_stage_rejects_moving_file() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Content, Enum, UDim, UDim2};

		let fixture = FixtureState::new("gui-live-plan");
		let dir = fixture.path();
		let sign = dir.join("sign.png");
		let png_a = b"PNG_BYTES_VERSION_A_1234";
		let png_b = b"PNG_BYTES_VERSION_B_9876";
		std::fs::write(&sign, png_a).unwrap();
		let sign_uri = file_uri(&sign);

		let mut model = ModelBuilder::new("SignModel");
		let part = model.part(&PartSpec { size: Vec3::new(4.0, 4.0, 1.0), ..Default::default() });
		let surface = model.child(part, InstanceBuilder::new("SurfaceGui").with_name("FrontSign").with_property("Face", Enum::from_u32(5)));
		model.child(surface, InstanceBuilder::new("ImageLabel").with_property("ImageContent", Content::from_uri(sign_uri.as_str())));
		let billboard = model.child(part, InstanceBuilder::new("BillboardGui").with_name("HeadSign").with_property("Size", UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0))));
		model.child(billboard, InstanceBuilder::new("ImageLabel").with_property("ImageContent", Content::from_uri(sign_uri.as_str())));
		let scene = crate::scene::extract::extract(&model.into_document());
		assert_eq!(scene.guis.len(), 2);

		let request = ViewRequest { width: 512, height: 512, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 40.0 }, ..Default::default() };
		let camera = request.camera.place(None, request.width, request.height);

		let draws_a = plan(&scene, &camera, &request);
		assert_eq!(draws_a.len(), 2);

		// Rewrite sign.png without re-extracting `scene` (as when SceneCache reuses it).
		std::fs::write(&sign, png_b).unwrap();
		let draws_b = plan(&scene, &camera, &request);
		assert_eq!(draws_b.len(), 2);
		for i in 0..2 {
			assert_ne!(draws_a[i].key, draws_b[i].key, "GUI {i} key must change live on same cached Scene");
		}

		// Deterministic A -> B -> A hook during staging: plan sees A, hook writes B before read,
		// so stage_local_files reads B while snapshot expects A -> stable must be false.
		std::fs::write(&sign, png_a).unwrap();
		let draws_for_race = plan(&scene, &camera, &request);
		let sign_for_hook = sign.clone();
		crate::render::set_test_read_hook(sign.clone(), move || {
			let _ = std::fs::write(&sign_for_hook, png_b);
		});
		let work = dir.join("work");
		let reqs: Vec<r_interface::Request> = draws_for_race
			.iter()
			.map(|d| r_interface::Request { content: scene.guis[d.gui].content.clone(), dom: None, canvas: d.key.canvas(), margins: d.key.fit().margins, z_index_behavior: scene.guis[d.gui].z_index_behavior, local_snaps: d.local_snaps.clone(), world: world_kind(&scene.guis[d.gui]), frames: 0, letters: false })
			.collect();
		let (staged_race, stable_race) = r_interface::stage_local_files(&reqs, &work);
		assert_eq!(stable_race, vec![false, false], "moving file between plan() and r-interface staging must be marked unstable");

		// Return to A without hook: now stable must be true, and the staged URI must differ from B's.
		std::fs::write(&sign, png_a).unwrap();
		let draws_settled = plan(&scene, &camera, &request);
		let reqs_settled: Vec<r_interface::Request> = draws_settled
			.iter()
			.map(|d| r_interface::Request { content: scene.guis[d.gui].content.clone(), dom: None, canvas: d.key.canvas(), margins: d.key.fit().margins, z_index_behavior: scene.guis[d.gui].z_index_behavior, local_snaps: d.local_snaps.clone(), world: world_kind(&scene.guis[d.gui]), frames: 0, letters: false })
			.collect();
		let (staged_a, stable_a) = r_interface::stage_local_files(&reqs_settled, &work);
		assert_eq!(stable_a, vec![true, true], "unchanged file must be marked stable");
		assert_ne!(staged_race.get(&sign), staged_a.get(&sign), "staged content-addressed path must change between B and A");

	}

	/// A GUI that failed transiently during video prefetch (reported in `guis.1` without being
	/// pinned in `self.gui_failures`) must still be retried at draw time and clear its stale
	/// skip reason once recovered.
	#[test]
	fn draw_time_retries_gui_that_failed_transiently_during_prefetch() {
		let (_fixture, renderer, scene, view, key) = sign("RetryGui");

		// Populate the renderer's GPU GUI cache as if the transient failure resolved before draw time.
		let image = Arc::new(GuiImage::from_rgba(4, 4, vec![255u8; 4 * 4 * 4]).unwrap());
		let mut textures = GuiTextures::new();
		let mut warn = Vec::new();
		let mut skipped = HashMap::new();
		renderer.upload_guis(vec![(key, image, true)], &mut textures, &mut warn, &mut skipped);
		assert!(renderer.gui_textures.get(&key).is_some());

		// Each render's views are read back before the next and before the device goes: dropped unread, the
		// renders were still running on a slow runner's software adapter when the test ended, and the device
		// gave up waiting for them (wgpu panics after 6.3 s).
		let finish = |(pending, mut stats): (Vec<crate::render::PendingView<'_>>, crate::render::RenderStats)| {
			for view in pending {
				view.finish(&mut stats).expect("the view read back");
			}
			stats
		};
		// Pass an empty ready map + a prefetch failure entry for `key`: draw-time retry must
		// pick up the recovered texture, draw the GUI, and leave `gui_report.skipped` empty.
		let prefetch_failed = (GuiTextures::new(), HashMap::from([(key, "transient prefetch error".to_string())]));
		let stats = finish(renderer.submit_views(&scene, std::slice::from_ref(&view), None, None, Some(prefetch_failed), None, None).expect("render with draw-time GUI retry"));
		assert_eq!(stats.guis, 1, "GUI must be drawn after draw-time retry recovers it");
		assert_eq!(stats.gui_report.drawn.len(), 1, "recovered GUI must appear in gui_report.drawn: {:?}", stats.gui_report);
		assert!(stats.gui_report.skipped.is_empty(), "recovered GUI must not remain in gui_report.skipped: {:?}", stats.gui_report);

		// Permanent/unrecoverable causes (missing r-interface or stale R_OBJECT_R_INTERFACE) must NOT be retried at
		// draw time even if the key is missing from `ready`.
		for cause in [
			R_INTERFACE_NOT_FOUND,
			"R_OBJECT_R_INTERFACE points at /no/such/r-interface, which is neither an r-interface program nor an r-interface checkout (expected cli/r-interface.mjs)",
		] {
			assert!(is_unrecoverable_gui_skip(cause));
			let unrecoverable = (GuiTextures::new(), HashMap::from([(key, cause.to_string())]));
			let stats = finish(renderer.submit_views(&scene, std::slice::from_ref(&view), None, None, Some(unrecoverable), None, None).expect("render skipping unrecoverable GUI retry"));
			assert_eq!(stats.guis, 0, "unrecoverable cause {cause:?} must not retry at draw time");
			assert!(stats.gui_report.drawn.is_empty());
			assert_eq!(stats.gui_report.skipped.len(), 1);
			assert_eq!(stats.gui_report.skipped[0].reason, cause);
		}
	}

	#[test]
	fn a_magnified_surface_gui_is_drawn_at_a_doubling_of_its_scale_past_the_screens() {
		let corners = |width: f32, height: f32| [Some(glam::Vec2::ZERO), Some(glam::Vec2::new(width, 0.0)), Some(glam::Vec2::new(0.0, height)), Some(glam::Vec2::new(width, height))];
		// a 32 x 24 canvas 1,024 pixels across: 32 device pixels a canvas pixel, drawn at 48
		assert_eq!(surface_scale([32.0, 24.0], corners(1024.0, 768.0), 1.0), 48.0);
		// at one device pixel a canvas pixel or smaller, at one texel a canvas pixel
		assert_eq!(surface_scale([32.0, 24.0], corners(32.0, 24.0), 1.0), 1.0);
		assert_eq!(surface_scale([300.0, 300.0], corners(40.0, 40.0), 1.0), 1.0);
		// a hair past it, 2; past 2, 3; past 3, 6; a corner behind the camera, 2
		assert_eq!(surface_scale([100.0, 100.0], corners(101.0, 100.0), 1.0), 2.0);
		assert_eq!(surface_scale([100.0, 100.0], corners(151.0, 100.0), 1.0), 2.0);
		assert_eq!(surface_scale([100.0, 100.0], corners(201.0, 100.0), 1.0), 3.0);
		assert_eq!(surface_scale([100.0, 100.0], corners(301.0, 100.0), 1.0), 6.0);
		assert_eq!(surface_scale([100.0, 100.0], [None, Some(glam::Vec2::ZERO), Some(glam::Vec2::ZERO), Some(glam::Vec2::ZERO)], 1.0), 2.0);
		// at a glyph scale of 1.5: up to 1.5 device pixels a canvas pixel at 1.5, then 2, 3, 6 as before
		assert_eq!(surface_scale([100.0, 100.0], corners(40.0, 40.0), 1.5), 1.5);
		assert_eq!(surface_scale([100.0, 100.0], corners(150.0, 100.0), 1.5), 1.5);
		assert_eq!(surface_scale([100.0, 100.0], corners(151.0, 100.0), 1.5), 2.0);
		assert_eq!(surface_scale([100.0, 100.0], corners(201.0, 100.0), 1.5), 3.0);
		assert_eq!(surface_scale([100.0, 100.0], corners(301.0, 100.0), 2.0), 6.0);
	}

	/// A SurfaceGui is laid out and its text rasterised at the view's device scale per canvas pixel whatever its image's
	/// scale, as a Roblox client draws it (fixtures/world-guis.luau "text" and "labels"), magnified or not; a BillboardGui
	/// is laid out at its image's scale. The glyph scale is part of the image's key and file, and an r-interface call (one glyph
	/// scale for its whole atlas) never mixes images of two glyph scales.
	#[test]
	fn a_surface_gui_is_laid_out_at_the_views_device_scale() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, UDim, UDim2, Vector2};

		let mut model = ModelBuilder::new("Board");
		let part = model.part(&PartSpec { name: "Board".into(), size: Vec3::new(16.0, 10.0, 1.0), ..Default::default() });
		let surface = model.child(part, InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(5)).with_property("CanvasSize", Vector2::new(64.0, 40.0)));
		model.child(surface, InstanceBuilder::new("TextLabel").with_property("Text", "HIl|Ag").with_property("Size", UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0))));
		let billboard = model.child(part, InstanceBuilder::new("BillboardGui").with_property("Size", UDim2::new(UDim::new(4.0, 0), UDim::new(2.0, 0))));
		model.child(billboard, InstanceBuilder::new("TextLabel").with_property("Text", "Name"));
		let scene = crate::scene::extract::extract(&model.into_document());
		let glyph_scales_at = |distance: f32, height: u32, gui_scale: Option<f32>| {
			let request = ViewRequest { width: 1644, height, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -distance], target: [0.0; 3], fov: 40.0 }, gui_scale, ..Default::default() };
			let camera = request.camera.place(None, request.width, request.height);
			let draws = plan(&scene, &camera, &request);
			let surface = draws.iter().find(|draw| matches!(scene.guis[draw.gui].kind, GuiKind::Surface(_))).expect("the SurfaceGui is drawn").key;
			let billboard = draws.iter().find(|draw| matches!(scene.guis[draw.gui].kind, GuiKind::Billboard(_))).expect("the BillboardGui is drawn").key;
			(surface, billboard)
		};
		let glyph_scales = |distance: f32| glyph_scales_at(distance, 1116, Some(1.0));
		// (the face half a stud nearer) a device pixel a canvas pixel or less: the image at 1; 1.48: at 2; 5.99: at 6
		for (distance, scale) in [(400.0, 1.0), (260.0, 2.0), (64.5, 6.0)] {
			let (surface, billboard) = glyph_scales(distance);
			assert_eq!((surface.scale(), surface.glyph_scale()), (scale, Some(1.0)), "{distance} studs off");
			assert_eq!(billboard.glyph_scale(), None, "a BillboardGui is laid out at its image's scale");
			assert!(surface.file_name().ends_with("-g1024.gui"), "{}", surface.file_name());
			assert!(!billboard.file_name().contains("-g"), "{}", billboard.file_name());
		}
		// the view's device scale: a 1116-pixel tall view's own 1.5 (Studio's DPI 144), `@2`, 1080's 1.45 to the
		// quarter, a small view's at least 1; the image's scale apart from it
		for (height, gui_scale, glyphs) in [(1116, None, 1.5), (1116, Some(2.0), 2.0), (1116, Some(1.25), 1.25), (1080, None, 1.5), (600, None, 1.0), (1116, Some(0.5), 1.0)] {
			let (surface, _) = glyph_scales_at(260.0, height, gui_scale);
			assert_eq!(surface.glyph_scale(), Some(glyphs), "{height} tall at {gui_scale:?}");
			assert!(r_interface::layout_step(surface.scale(), glyphs).is_some_and(|step| step <= 8), "{height} tall at {gui_scale:?}: {}", surface.scale());
		}
		assert!(glyph_scales_at(260.0, 1116, None).0.file_name().ends_with("-g1536.gui"));
		assert_eq!(surface_glyph_scale(f32::NAN), 1.0);

		// a SurfaceGui's image and a BillboardGui's at one scale: never in one r-interface call
		let gui = &scene.guis[0];
		let (content, snaps): (Arc<Vec<u8>>, GuiSnaps) = (Arc::new(Vec::new()), Arc::from([]));
		let plain = |content| GuiKey::new(content, [100.0, 100.0], SURFACE_SCALE, true);
		let images = vec![(0, plain(1), gui, &content, &snaps), (0, plain(2).with_glyph_scale(1.0), gui, &content, &snaps), (0, plain(3), gui, &content, &snaps), (0, plain(4).with_glyph_scale(1.0), gui, &content, &snaps)];
		let batches = frame_batches(images, &HashMap::new());
		let calls: Vec<(Option<f32>, Vec<u64>)> = batches.iter().map(|(_, members, _)| (members[0].0.glyph_scale(), members.iter().map(|(key, ..)| key.content).collect())).collect();
		assert_eq!(calls, vec![(None, vec![1, 3]), (Some(1.0), vec![2, 4])]);
		assert_ne!(plain(1), plain(1).with_glyph_scale(1.0));
		// a scale the texture capped (that canvas at 24, margins and all: 18.26) goes down onto its layout's grid
		let capped = GuiKey::new(7, [64.0, 40.0], 24.0, false);
		assert!(capped.scale() > 18.0 && r_interface::layout_step(capped.scale(), 1.0).is_none(), "{}", capped.scale());
		assert_eq!(capped.with_glyph_scale(1.0).scale(), 18.0);
		// one with a grid step of its own stays (a 3000-pixel canvas at 698/1024: every 349 device pixels)
		let big = GuiKey::new(7, [3000.0, 3000.0], SURFACE_SCALE, true);
		assert_eq!((big.with_glyph_scale(1.0).scale(), r_interface::layout_step(big.scale(), 1.0)), (big.scale(), Some(349)));
		// a SurfaceGui that does not clip: margins of whole canvas pixels (r_interface::alignment), so its canvas starts on its grid
		for scale in [1.5, 6.0] {
			let key = GuiKey::new(7, [66.0, 41.0], scale, false).with_glyph_scale(1.0);
			let align = r_interface::alignment(scale, Some(1.0));
			assert!(key.margin().iter().all(|margin| margin % align == 0), "{scale}: {:?}", key.margin());
			assert!(key.margin().iter().zip(GuiKey::new(7, [66.0, 41.0], scale, false).margin()).all(|(aligned, plain)| *aligned >= plain && *aligned < plain + align));
		}
	}

	#[test]
	fn a_surface_guis_mask_matches_the_depth_samples() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec};
		use crate::scene::guis::{Placement, Viewport};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Enum, Vector2};

		let state = FixtureState::new("gui-depth-samples");
		let renderer = state.renderer();
		// At focal length 64 the clear holder fills the view from 8 studs away. A black
		// plate 4 studs away covers [32.5, 95.5) on both axes, in front of the red square.
		let mut model = ModelBuilder::new("Mask");
		let holder = model.part(&PartSpec { size: Vec3::new(16.0, 16.0, 0.5), transparency: 1.0, ..Default::default() });
		model.child(
			holder,
			InstanceBuilder::new("SurfaceGui")
				.with_property("Face", Enum::from_u32(5))
				.with_property("CanvasSize", Vector2::new(256.0, 256.0))
				.with_property("ClipsDescendants", true)
				.with_property("LightInfluence", 0.0f32),
		);
		model.part(&PartSpec { cframe: glam::Affine3A::from_translation(Vec3::new(0.0, 0.0, -4.0)), size: Vec3::new(63.0 / 16.0, 63.0 / 16.0, 0.5), color: [0; 3], ..Default::default() });
		let mut scene = crate::scene::extract::extract(&model.into_document());
		scene.environment.global_shadows = false;
		scene.environment.brightness = 0.0;
		scene.environment.environment_specular_scale = 0.0;
		let mut rgba = vec![0; 256 * 256 * 4];
		// A second square in the clear distinguishes the two diagonal taps from four.
		for span in [65usize..191, 17..47] {
			for y in span.clone() {
				for x in span.clone() {
					rgba[(256 * y + x) * 4..][..4].copy_from_slice(&[128, 0, 0, 255]);
				}
			}
		}
		let image = Arc::new(GuiImage::from_rgba(256, 256, rgba).unwrap());
		let base = ViewRequest {
			width: 128,
			height: 128,
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -8.25], target: [0.0; 3], fov: 90.0 },
			background: super::super::Background::Transparent,
			bloom: false,
			..Default::default()
		};
		let key = plan(&scene, &base.camera.place(None, 128, 128), &base)[0].key;
		let (mut textures, mut warnings, mut skipped) = (HashMap::new(), Vec::new(), HashMap::new());
		renderer.upload_guis(vec![(key, image, false)], &mut textures, &mut warnings, &mut skipped);
		assert!(warnings.is_empty() && textures.contains_key(&key), "{warnings:?}");

		let check = |scene: &Scene, quality, cap, expected_samples| {
			let window = !scene.guis[0].viewports.is_empty();
			let request = ViewRequest { quality: Some(quality), msaa: cap, ..base.clone() };
			let samples = super::super::view_samples(&request, renderer.two_samples);
			assert_eq!(samples, expected_samples);
			let (pending, mut stats) = renderer.submit_views(scene, std::slice::from_ref(&request), None, None, Some((textures.clone(), skipped.clone())), None, None).unwrap();
			let view = pending.into_iter().next().unwrap().finish(&mut stats).unwrap();
			let red = |x: usize, y: usize| view.rgba[(128 * y + x) * 4];
			let alpha = |x: usize, y: usize| view.rgba[(128 * y + x) * 4 + 3];
			assert!(red(16, 16) > 60 && red(64, 64) < 20, "the plate hides the central square");
			assert_eq!(alpha(64, 8), if window { 255 } else { 0 });
			let corners = [alpha(8, 8), alpha(23, 8)];
			let expected = if samples == 2 { [128, 0] } else { [64, 64] };
			assert!(corners.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 2), "{samples}x exposed corners: {corners:?}");
			if samples > 1 {
				// A reversed bit paints the unoccluded half instead (255); an unmasked average gives 191.
				for (x, y) in [(32, 64), (95, 64), (64, 32), (64, 95)] {
					let a = alpha(x, y);
					assert!(a.abs_diff(128) <= 2, "{samples}x window={window} at ({x}, {y}): alpha {a}");
				}
			}
		};
		let two_or_four = if renderer.two_samples { 2 } else { 4 };
		check(&scene, 16, 4, 1);
		check(&scene, 18, 4, 4);
		check(&scene, 17, 2, two_or_four);

		// A window elsewhere on the GUI must leave the square's mask intact.
		let mut world = ModelBuilder::new("Window");
		world.part(&PartSpec { size: Vec3::new(20.0, 20.0, 0.5), ..Default::default() });
		scene.guis[0].viewports.push(Viewport {
			placement: vec![Placement { size: [0.125, 0.0, 0.125, 0.0], position: [0.4375, 0.0, 0.0, 0.0], anchor: [0.0; 2] }],
			tint: [1.0; 4],
			scene: Arc::new(crate::scene::extract::extract(&world.into_document())),
			kind: ViewportKind::Window,
			corner_radius: None,
			clips: Vec::new(),
			rotation: 0.0,
			frame: rbx_dom_weak::types::Ref::new(),
		});
		check(&scene, 17, 2, two_or_four);
		check(&scene, 18, 4, 4);
	}

	/// What a Roblox client shows of GUIs in the world (fixtures/world-guis.luau; notes/render.md "GUIs"): a SurfaceGui
	/// facing the sun takes it with GlobalShadows on as without them, a PointLight lights a SurfaceGui beside it, a
	/// billboard seen against the sun takes 0.41 of it from behind with GlobalShadows on, and a SurfaceGui seen smaller
	/// than its image shows the coverage of 4x MSAA samples, not filtered texels.
	#[test]
	fn guis_in_the_world_are_lit_and_sampled_as_a_client_draws_them() {
		use crate::render::camera::CameraSpec;
		use crate::scene::build::{ModelBuilder, PartSpec, facing};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{Color3, Enum, UDim, UDim2, Vector2};

		let state = FixtureState::new("world-gui");
		let renderer = state.renderer();
		let sun = crate::render::environment::sun_direction(14.5, 0.0);
		// the sun alone (Brightness 2) or nothing at all, no fog
		let lighting = |scene: &mut Scene, brightness: f32, global_shadows: bool| {
			let environment = &mut scene.environment;
			(environment.ambient, environment.outdoor_ambient, environment.environment_diffuse_scale, environment.environment_specular_scale) = (Vec3::ZERO, Vec3::ZERO, 0.0, 0.0);
			(environment.clock_time, environment.geographic_latitude, environment.brightness, environment.global_shadows) = (14.5, 0.0, brightness, global_shadows);
			(environment.fog_color, environment.fog_start, environment.fog_end) = (Vec3::ZERO, 0.0, 100000.0);
		};
		// the view of `scene` with each GUI's image filled by `fill(column, row)`
		let draw = |scene: &Scene, request: &ViewRequest, fill: &dyn Fn(u32, u32) -> [u8; 4]| -> super::super::ViewImage {
			let images = filled_images(scene, request, &|_, column, row, _| fill(column, row));
			assert!(!images.is_empty(), "the GUI is planned");
			view_with_images(&renderer, scene, request, images).0
		};
		// the mean red level of the 3 x 3 pixels round where `at` lands in the view
		let level = |image: &super::super::ViewImage, request: &ViewRequest, at: Vec3| -> f32 {
			let camera = request.camera.place(None, request.width, request.height);
			let clip = camera.view_projection(request.width as f32 / request.height as f32) * at.extend(1.0);
			let (x, y) = ((((clip.x / clip.w) * 0.5 + 0.5) * request.width as f32) as i32, ((0.5 - (clip.y / clip.w) * 0.5) * request.height as f32) as i32);
			let mut sum = 0.0;
			for dy in -1..=1 {
				for dx in -1..=1 {
					sum += image.rgba[(((y + dy) as u32 * request.width + (x + dx) as u32) * 4) as usize] as f32;
				}
			}
			sum / 9.0
		};
		let surface = |model: &mut ModelBuilder, part: rbx_dom_weak::types::Ref, canvas: [f32; 2], light_influence: f32| {
			model.child(
				part,
				InstanceBuilder::new("SurfaceGui")
					.with_property("Face", Enum::from_u32(5))
					.with_property("CanvasSize", Vector2::new(canvas[0], canvas[1]))
					.with_property("LightInfluence", light_influence)
					.with_property("Brightness", 1.0f32),
			);
		};
		let white = |_: u32, _: u32| [255u8; 4];
		let view = |eye: Vec3, target: Vec3, fov: f32, width: u32| ViewRequest { width, height: 128, camera: CameraSpec::LookAt { eye: eye.into(), target: target.into(), fov }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };

		// a white SurfaceGui (LightInfluence 1) on a slab facing the sun, seen from near the sun
		let slab = |global_shadows: bool| {
			let mut model = ModelBuilder::new("Sun");
			let part = model.part(&PartSpec { name: "Slab".into(), cframe: facing(Vec3::ZERO, sun), size: Vec3::new(8.0, 8.0, 0.5), color: [0, 0, 0], material: 272, ..Default::default() });
			surface(&mut model, part, [100.0, 100.0], 1.0);
			let mut scene = crate::scene::extract::extract(&model.into_document());
			lighting(&mut scene, 2.0, global_shadows);
			scene
		};
		let request = view(sun * 30.0 + Vec3::new(0.0, 0.0, 0.5), Vec3::ZERO, 30.0, 128);
		let front = |global_shadows: bool| level(&draw(&slab(global_shadows), &request, &white), &request, sun * 0.25);
		let (open, shadows) = (front(false), front(true));
		assert!(open > 150.0, "a SurfaceGui facing the sun is lit ({open})");
		assert!((open - shadows).abs() <= 1.0, "with GlobalShadows a SurfaceGui facing the sun takes it as without them ({shadows} against {open})");

		// in the dark, a PointLight (Brightness 2, Range 16) 3 studs before a white SurfaceGui
		let mut model = ModelBuilder::new("Lamp");
		let part = model.part(&PartSpec { name: "Board".into(), size: Vec3::new(12.0, 6.0, 0.5), color: [0, 0, 0], material: 272, ..Default::default() });
		surface(&mut model, part, [200.0, 100.0], 1.0);
		let lamp = model.part(&PartSpec { name: "Lamp".into(), cframe: glam::Affine3A::from_translation(Vec3::new(0.0, 0.0, -3.0)), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
		model.child(lamp, InstanceBuilder::new("PointLight").with_property("Brightness", 2.0f32).with_property("Range", 16.0f32).with_property("Color", Color3::new(1.0, 1.0, 1.0)));
		let mut scene = crate::scene::extract::extract(&model.into_document());
		lighting(&mut scene, 0.0, true);
		let request = view(Vec3::new(3.0, 2.0, -30.0), Vec3::ZERO, 30.0, 128);
		let lit = level(&draw(&scene, &request, &white), &request, Vec3::new(0.0, 0.0, -0.25));
		assert!(lit > 150.0, "a PointLight before a SurfaceGui lights it ({lit})");

		// a white billboard (LightInfluence 1) seen against the sun: its normal faces the camera, away from the sun
		let across = Vec3::Y.cross(sun).normalize();
		let against_at = |global_shadows: bool, diffuse: f32, brightness: f32| {
			let mut model = ModelBuilder::new("Behind");
			let anchor = model.part(&PartSpec { name: "Anchor".into(), size: Vec3::splat(0.2), transparency: 1.0, cast_shadow: false, ..Default::default() });
			let size = UDim2::new(UDim::new(4.0, 0), UDim::new(4.0, 0));
			model.child(anchor, InstanceBuilder::new("BillboardGui").with_property("Size", size).with_property("LightInfluence", 1.0f32).with_property("Brightness", 1.0f32));
			// (a block below it, so that GlobalShadows draw the sun's shadow maps)
			model.part(&PartSpec { name: "Caster".into(), cframe: glam::Affine3A::from_translation(Vec3::new(0.0, -12.0, 0.0)), size: Vec3::splat(4.0), color: [0, 0, 0], material: 272, ..Default::default() });
			let mut scene = crate::scene::extract::extract(&model.into_document());
			lighting(&mut scene, brightness, global_shadows);
			scene.environment.environment_diffuse_scale = diffuse;
			let request = view((across - sun * 0.8).normalize() * 25.0, Vec3::ZERO, 30.0, 128);
			level(&draw(&scene, &request, &white), &request, Vec3::ZERO)
		};
		let (open, shadows) = (against_at(false, 0.0, 2.0), against_at(true, 0.0, 2.0));
		assert!(open > 60.0, "a billboard seen against the sun is lit from behind ({open})");
		assert!((open - shadows).abs() <= 1.0, "with GlobalShadows a billboard takes the sun from behind as without them ({shadows} against {open})");
		// the light from behind gives way to the sky's as EnvironmentDiffuseScale rises (fixtures/quality-levels.luau
		// `guiback`: none at 1, the sky's own light all there is)
		let (sun_and_sky, sky_only) = (against_at(false, 1.0, 2.0), against_at(false, 1.0, 0.0));
		assert!((sun_and_sky - sky_only).abs() <= 1.0, "EnvironmentDiffuseScale 1: no light from behind ({sun_and_sky} against the sky's {sky_only})");

		// a white SurfaceGui on the far side of a 6-stud slab turned 150 degrees from the sun: with GlobalShadows it keeps
		// part of its back light, through the light grid's voxel sun (fixtures/world-guis.luau "backlit" in a client: 0.56
		// in squared values); the shadow maps read from behind lit it whole or black in patches
		let normal = (sun * 150f32.to_radians().cos() + across * 150f32.to_radians().sin()).normalize();
		let behind = |global_shadows: bool| {
			let mut model = ModelBuilder::new("Holder");
			let part = model.part(&PartSpec { name: "Slab".into(), cframe: facing(Vec3::ZERO, normal), size: Vec3::new(12.0, 2.0, 6.0), color: [0, 0, 0], material: 272, ..Default::default() });
			surface(&mut model, part, [600.0, 100.0], 1.0);
			let mut scene = crate::scene::extract::extract(&model.into_document());
			lighting(&mut scene, 2.0, global_shadows);
			let request = view((normal + across * 0.3).normalize() * 30.0, Vec3::ZERO, 30.0, 128);
			level(&draw(&scene, &request, &white), &request, normal * 3.0)
		};
		let (open, shadows) = (behind(false), behind(true));
		let kept = (shadows / open.max(1.0)).powi(2);
		assert!(open > 60.0 && (0.4..0.75).contains(&kept), "behind a 6-stud holder: {kept} of the back light ({shadows} against {open})");

		// an unlit SurfaceGui of one-texel black lines every third texel on white, seen 1.8 times smaller than its image (one texel a canvas pixel)
		let mut model = ModelBuilder::new("Lines");
		let part = model.part(&PartSpec { name: "Board".into(), size: Vec3::new(12.0, 4.0, 0.5), color: [0, 0, 0], material: 272, ..Default::default() });
		surface(&mut model, part, [300.0, 100.0], 0.0);
		let mut scene = crate::scene::extract::extract(&model.into_document());
		lighting(&mut scene, 0.0, false);
		// 300 canvas pixels over 12 studs, 1 / 1.8 device pixel each: the camera this far off
		let focal = 64.0 / 20f32.to_radians().tan();
		let request = view(Vec3::new(0.0, 0.0, -focal / (25.0 * 1.5 / 2.7)), Vec3::ZERO, 40.0, 256);
		let image = draw(&scene, &request, &|column, _| if column % 3 == 0 { [0, 0, 0, 255] } else { [255; 4] });
		let mut levels: Vec<u8> = (48..80u32).flat_map(|row| (98..158u32).map(move |column| (row, column))).map(|(row, column)| image.rgba[((row * 256 + column) * 4) as usize]).collect();
		levels.sort_unstable();
		levels.dedup();
		assert!(levels.len() <= 5, "each pixel shows 0-4 quarters of a line, as 4x MSAA samples of geometry do: {levels:?}");
		// (a pixel 1.8 texels wide holds the four samples over two of them: one to three quarters of a line)
		assert!(levels.len() >= 2, "lines of the image show: {levels:?}");

		// Put both edges of the opaque board through pixel centres. A black panel with
		// clear margins must cover the board's samples and leave the other samples clear.
		let mut edge = view(Vec3::new(0.0, 0.0, -0.25 - focal * 6.0 / 83.5), Vec3::ZERO, 40.0, 256);
		edge.quality = Some(17);
		edge.background = super::super::Background::Transparent;
		let camera = edge.camera.place(None, edge.width, edge.height);
		let key = plan(&scene, &camera, &edge)[0].key;
		let margin = key.margin();
		assert!(margin[0] > 0);
		let columns = r_interface::image_size(key.canvas(), key.scale(), margin).0;
		let panel = draw(&scene, &edge, &|column, _| if (margin[0]..columns - margin[0]).contains(&column) { [0, 0, 0, 255] } else { [0; 4] });
		for x in [44, 211] {
			let alpha = panel.rgba[(64 * 256 + x) * 4 + 3];
			assert!(alpha.abs_diff(128) <= 2, "level 17 panel edge at {x} covers half a pixel: {alpha}");
		}

		// The same lines as glyphs on a solid panel.
		// Supply the glyph texels directly so this exercises sampling without a font installation.
		// At 1.4 texels per pixel, x=130.5 lands at 228.5, the middle of a black column.
		// The outer two MSAA samples fall on white. At x=128.5 the centre reads 20% white.
		let mut model = ModelBuilder::new("Letters");
		let part = model.part(&PartSpec { size: Vec3::new(12.0, 4.0, 0.5), ..Default::default() });
		let gui = model.child(
			part,
			InstanceBuilder::new("SurfaceGui")
				.with_property("Face", Enum::from_u32(5))
				.with_property("CanvasSize", Vector2::new(300.0, 100.0))
				.with_property("ClipsDescendants", true)
				.with_property("LightInfluence", 0.0f32),
		);
		let full = UDim2::new(UDim::new(1.0, 0), UDim::new(1.0, 0));
		model.child(gui, InstanceBuilder::new("Frame").with_property("Size", full).with_property("BorderSizePixel", 0i32));
		model.child(gui, InstanceBuilder::new("TextLabel").with_property("Size", full).with_property("BackgroundTransparency", 1.0f32));
		let mut scene = crate::scene::extract::extract(&model.into_document());
		lighting(&mut scene, 0.0, false);
		let mut request = view(Vec3::new(0.0, 0.0, -0.25 - focal * 1.4 / (25.0 * 1.5)), Vec3::ZERO, 40.0, 256);
		request.gui_scale = Some(1.5);
		let glyphs = |column: u32, row: u32| {
			let value = match row {
				0..50 => 0,
				50..75 => 51,
				_ if column.is_multiple_of(3) => 0,
				_ => 255,
			};
			[value, value, value, 255]
		};
		let letters = draw(&scene, &request, &glyphs);
		let red = |x: usize, y: usize| letters.rgba[(y * 256 + x) * 4];
		let (black, grey) = (red(130, 42), red(128, 58));
		assert!(grey.saturating_sub(black) > 10, "reference bands: {black}, {grey}");
		assert!(red(130, 70).abs_diff(black) <= 2, "black at the glyph centre: {} against {black}", red(130, 70));
		assert!(red(128, 70).abs_diff(grey) <= 2, "a fifth white: {} against {grey}", red(128, 70));
		request.quality = Some(17);
		let at_17 = draw(&scene, &request, &glyphs);
		let red_17 = |x: usize, y: usize| at_17.rgba[(y * 256 + x) * 4];
		assert!(red_17(130, 70).abs_diff(red_17(130, 42)) <= 2, "level 17 black glyph centre");
		assert!(red_17(128, 70).abs_diff(red_17(128, 58)) <= 2, "level 17 filtered glyph centre");

		// a white SurfaceGui that does not clip (its quad reaching past the face by its margins) on a black part 6,000
		// studs out, seen at 75 degrees from near and far: drawn over the whole face (the face won over a third of it,
		// its f32 transforms tilted against the quad's: fixtures/world-guis.luau "sampling" P-fine-a75)
		let mut model = ModelBuilder::new("Far");
		let centre = Vec3::new(100.0, 20.0, 6000.0);
		let part = model.part(&PartSpec { name: "Board".into(), cframe: glam::Affine3A::from_translation(centre), size: Vec3::new(6.0, 6.0, 0.5), color: [0, 0, 0], material: 272, ..Default::default() });
		surface(&mut model, part, [300.0, 300.0], 0.0);
		let mut scene = crate::scene::extract::extract(&model.into_document());
		lighting(&mut scene, 0.0, false);
		let toward = Vec3::new(75f32.to_radians().sin(), 0.0, -75f32.to_radians().cos());
		for distance in [12.5, 18.7, 41.6] {
			let request = ViewRequest { width: 1644, height: 1116, camera: CameraSpec::LookAt { eye: (centre + toward * distance).into(), target: centre.into(), fov: 30.0 }, background: super::super::Background::Color([0.0, 0.0, 0.0]), bloom: false, ..Default::default() };
			let image = draw(&scene, &request, &white);
			// the face's near side (canvas u from 0.03 to 0.3, its middle row): the canvas runs along -X
			let dark: Vec<f32> = [0.03f32, 0.1, 0.2, 0.3].iter().map(|u| level(&image, &request, centre + Vec3::new((0.5 - u) * 6.0, 0.0, -0.25))).filter(|level| *level < 150.0).collect();
			assert!(dark.is_empty(), "{distance} studs off at 75 degrees: the face shows through the GUI's near side ({dark:?})");
		}
	}

	/// GPU `gui_composite.wgsl` must produce byte-exact RGBA matching CPU `composite_overlays`
	/// across zero overlay alpha, opaque overlay, semi-transparent blending, zero base alpha,
	/// and rounding boundaries.
	#[test]
	fn gpu_gui_composite_matches_cpu_composite_byte_for_byte() {
		let state = FixtureState::new("gui-composite");
		let renderer = state.renderer();
		let device = &renderer.gpu.device;
		let queue = &renderer.gpu.queue;
		let (width, height) = (64u32, 64u32);
		let count = (width * height) as usize;
		let mut base = vec![0u8; count * 4];
		let mut overlay = vec![0u8; count * 4];
		for i in 0..count {
			let x = (i as u32) % width;
			let y = (i as u32) / width;
			let ba = match y % 4 {
				0 => 0u8,
				1 => 255u8,
				2 => ((x * 4) & 0xff) as u8,
				_ => ((x * 7 + y * 3) & 0xff) as u8,
			};
			let br = ((x * 13 + y * 5) & 0xff) as u8;
			let bg = ((x * 3 + y * 17) & 0xff) as u8;
			let bb = ((x * 19 + y * 11) & 0xff) as u8;
			base[i * 4..i * 4 + 4].copy_from_slice(&[br, bg, bb, ba]);

			let oa = match x % 5 {
				0 => 0u8,
				1 => 1u8,
				2 => 255u8,
				3 => 128u8,
				_ => ((y * 9 + x * 5) & 0xff) as u8,
			};
			// Premultiplied RGB <= alpha, as rendered into the overlay target
			let premul = |raw: u8| ((raw as u32 * oa as u32 + 127) / 255) as u8;
			let or = premul(((x * 23 + y * 7) & 0xff) as u8);
			let og = premul(((x * 11 + y * 29) & 0xff) as u8);
			let ob = premul(((x * 31 + y * 13) & 0xff) as u8);
			overlay[i * 4..i * 4 + 4].copy_from_slice(&[or, og, ob, oa]);
		}

		let make_tex = |label: &str, data: &[u8]| {
			let tex = device.create_texture(&wgpu::TextureDescriptor {
				label: Some(label),
				size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
				mip_level_count: 1,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format: OUTPUT_FORMAT,
				usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
				view_formats: &[],
			});
			queue.write_texture(
				wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
				data,
				wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: Some(height) },
				wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
			);
			tex
		};
		let base_tex = make_tex("test base", &base);
		let overlay_tex = make_tex("test overlay", &overlay);
		let out_tex = device.create_texture(&wgpu::TextureDescriptor {
			label: Some("test out"),
			size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: OUTPUT_FORMAT,
			usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
			view_formats: &[],
		});
		let base_view = base_tex.create_view(&Default::default());
		let out_view = out_tex.create_view(&Default::default());
		let mut encoder = device.create_command_encoder(&Default::default());
		renderer.composite_overlay_layer(&mut encoder, &base_view, &overlay_tex, &out_view, &super::super::profile::Profile::new(&renderer.gpu));
		queue.submit([encoder.finish()]);
		let gpu_rgba = read_rgba(&renderer.gpu, &out_tex);

		let mut cpu_rgba = base;
		composite_overlays(&mut cpu_rgba, &overlay);
		assert_eq!(gpu_rgba.len(), cpu_rgba.len());
		let first = gpu_rgba.chunks_exact(4).zip(cpu_rgba.chunks_exact(4)).position(|(gpu, cpu)| gpu != cpu);
		assert!(first.is_none(), "texel {} differs: {:?} on the GPU, {:?} on the CPU", first.unwrap_or(0), &gpu_rgba[first.unwrap_or(0) * 4..][..4], &cpu_rgba[first.unwrap_or(0) * 4..][..4]);
	}

	/// Hold a real cache insertion across window draws. The normal resolver joins
	/// that insertion even for a solid fill, so this needs no external GUI service.
	#[test]
	fn window_does_not_wait_for_an_animated_surface() {
		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ClipKept};
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::{InstanceBuilder, types::Enum};
		use std::sync::mpsc;

		let fixture = FixtureState::new("window-guis");
		let renderer = fixture.renderer();
		let mut model = ModelBuilder::new("Displays");
		let part = model.part(&PartSpec { size: Vec3::new(4.0, 4.0, 1.0), transparency: 1.0, ..Default::default() });
		let gui = model.child(part, InstanceBuilder::new("SurfaceGui").with_property("Face", Enum::from_u32(5)).with_property("AlwaysOnTop", true));
		model.child(gui, InstanceBuilder::new("Frame"));
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let views = [ViewRequest {
			width: 64,
			height: 64,
			msaa: 1,
			bloom: false,
			background: Background::Color([0.0; 3]),
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 50.0 },
			..Default::default()
		}];
		let mut kept = ClipKept::live();
		let complete = |scene: &Scene| renderer.render_kept(scene, &views, &ClipKept::live()).unwrap().0.remove(0).rgba;
		let window = |scene: &Scene, kept: &mut ClipKept| renderer.render_interactive(scene, &views, kept).unwrap().0.remove(0).rgba;
		scene.guis[0].solid = Some([255, 0, 0, 255]);
		let first = complete(&scene);
		assert!(window(&scene, &mut kept) == first);
		let GuiKind::Surface(board) = &mut scene.guis[0].kind else { panic!() };
		board.cframe.translation.x += 1.0;
		board.size.y *= 0.5;
		let moved = complete(&scene);
		assert!(moved != first);
		scene.guis[0].base_content_hash ^= 1;
		let green = [0, 255, 0, 255];
		scene.guis[0].solid = Some(green);
		let camera = views[0].camera.place(None, 64, 64);
		let key = plan(&scene, &camera, &views[0])[0].key;
		let mut textures = GuiTextures::new();
		let image = Arc::new(GuiImage::from_rgba(1, 1, green.to_vec()).unwrap());
		renderer.upload_guis(vec![(key, image, false)], &mut textures, &mut Vec::new(), &mut HashMap::new());
		let texture = Arc::into_inner(textures.remove(&key).unwrap()).unwrap();
		let (started, ready) = mpsc::channel();
		let cache = &renderer.gui_textures;
		std::thread::scope(|scope| {
			// Drop the sender before the scope joins the loader if a draw panics.
			let (release, held) = mpsc::channel();
			let load = scope.spawn(move || {
				cache.get_or_load(&key, || {
					started.send(()).unwrap();
					let _ = held.recv();
					Ok(texture)
				}).unwrap();
			});
			ready.recv().unwrap();
			assert!(window(&scene, &mut kept) == moved);
			assert!(renderer.try_capture_interactive(&scene, views[0].clone(), &mut kept).unwrap().is_none());
			let mut cold = ClipKept::live();
			let blank = window(&scene, &mut cold);
			assert!(blank != moved);
			scene.guis[0].max_distance = 1.0;
			assert!(window(&scene, &mut cold) == blank);
			scene.guis[0].max_distance = 0.0;
			release.send(()).unwrap();
			load.join().unwrap();
		});
		let current = complete(&scene);
		assert!(current != moved);
		assert!(window(&scene, &mut kept) == current);
	}

	/// A display with a ViewportFrame changes its image and what it draws over
	/// the frame on every draw. It must stay in view between two atlases, its
	/// image and overlay of one moment, its world the current one.
	#[test]
	fn window_keeps_a_viewport_display_between_atlases() {
		use crate::scene::guis::{Framed, Placement, Viewport, ViewportKind};
		use std::sync::mpsc;

		let (_fixture, renderer, mut scene, view, camera) = display("viewport-display");
		let image = || Arc::new(GuiImage::from_rgba(1, 1, vec![255; 4]).unwrap());
		// (each frame itself, the same from draw to draw)
		let ids = [rbx_dom_weak::types::Ref::new(), rbx_dom_weak::types::Ref::new()];
		let frames = |count: u64, over: u64| -> Vec<Viewport> {
			(0..count)
				.map(|index| Viewport {
					kind: ViewportKind::Framed(Framed { camera: [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], fov: 70.0, instance: None, over: Some((Arc::new(Vec::new()), over)), over_local_files: Vec::new(), gradient: None }),
					placement: vec![Placement { size: [1.0, 0.0, 1.0, 0.0], position: [0.0; 4], anchor: [0.0; 2] }],
					tint: [1.0; 4],
					scene: Arc::new(Scene::default()),
					corner_radius: None,
					clips: Vec::new(),
					rotation: 0.0,
					frame: ids[index as usize],
				})
				.collect()
		};
		let loads = super::super::streaming::Loads::default();
		let mut window = WindowGuis::default();
		let now = Instant::now();
		let keys = |draw: &GuiDraw| draw.keys().collect::<Vec<_>>();
		let mut previous: Option<Vec<GuiKey>> = None;
		for frame in 0..4u64 {
			scene.guis[0].base_content_hash = 100 + frame;
			scene.guis[0].content_hash = 100 + frame;
			// (a second frame joins in the last draw: the first one's picture does not know it)
			scene.guis[0].viewports = frames(if frame == 3 { 2 } else { 1 }, 200 + frame);
			let mut plans = [plan(&scene, &camera, &view)];
			let current = keys(&plans[0][0]);
			assert_eq!(current.len(), if frame == 3 { 3 } else { 2 });
			let (textures, _, _) = window.resolve(&renderer, &scene, &mut plans, &loads, now);
			assert_eq!(plans[0].first().map(keys), previous, "draw {frame}");
			assert!(previous.iter().flatten().all(|key| textures.contains_key(key)));
			assert!(plans[0].iter().all(|draw| draw.framed.len() == scene.guis[0].viewports.len()), "every world stays in view");
			// (the atlas worker's answer: this draw's images)
			window.pending.take().expect("asked for");
			let mut made = GuiTextures::new();
			renderer.upload_guis(current.iter().map(|key| (*key, image(), false)).collect(), &mut made, &mut Vec::new(), &mut HashMap::new());
			let (send, receive) = mpsc::channel();
			send.send((made, Vec::new(), HashMap::new())).unwrap();
			window.pending = Some(receive);
			previous = Some(current);
		}
	}

	/// An image the GPU cache does not keep (drawn without some of its fonts)
	/// stays up in a window, and is not asked for again, until its GUI changes.
	#[test]
	fn window_holds_an_image_the_cache_does_not_keep() {
		use std::sync::mpsc;

		let (_fixture, renderer, mut scene, view, camera) = display("unkept-gui");
		let loads = super::super::streaming::Loads::default();
		let mut window = WindowGuis::default();
		let now = Instant::now();
		scene.guis[0].base_content_hash = 1;
		scene.guis[0].content_hash = 1;
		let key = plan(&scene, &camera, &view)[0].key;
		// (the atlas worker's answer: an image not to be kept)
		let mut made = GuiTextures::new();
		let image = Arc::new(GuiImage::from_rgba(1, 1, vec![255; 4]).unwrap());
		renderer.upload_guis(vec![(key, image, false)], &mut made, &mut Vec::new(), &mut HashMap::new());
		let (send, receive) = mpsc::channel();
		send.send((made, Vec::new(), HashMap::new())).unwrap();
		window.pending = Some(receive);
		for frame in 0..3 {
			let mut plans = [plan(&scene, &camera, &view)];
			let (textures, _, _) = window.resolve(&renderer, &scene, &mut plans, &loads, now);
			assert_eq!(plans[0].first().map(|draw| draw.key), Some(key), "draw {frame}");
			assert!(textures.contains_key(&key), "draw {frame}");
			assert!(window.pending.is_none(), "asked for again in draw {frame}");
		}
		assert!(renderer.gui_textures.get(&key).is_none());
		scene.guis[0].base_content_hash = 2;
		scene.guis[0].content_hash = 2;
		window.resolve(&renderer, &scene, &mut [plan(&scene, &camera, &view)], &loads, now);
		assert!(window.unkept.is_empty() && window.pending.is_some(), "a changed GUI is asked for");
	}

	/// Every update misses. Each completed atlas must still be shown while
	/// the next one is in flight, however long that takes. One whose update
	/// fails stays through the age limit but never beyond it.
	#[test]
	fn window_publishes_intermediate_animation_frames() {
		use std::sync::mpsc;

		let (_fixture, renderer, mut scene, view, camera) = display("gui-animation");
		let loads = super::super::streaming::Loads::default();
		let mut window = WindowGuis::default();
		let mut now = Instant::now();
		let mut previous = None;
		for frame in 0..8 {
			scene.guis[0].base_content_hash = frame;
			scene.guis[0].solid = Some([frame as u8, 0, 0, 255]);
			let mut plans = [plan(&scene, &camera, &view)];
			let current = plans[0][0].key;
			let (textures, warnings, failures) = window.resolve(&renderer, &scene, &mut plans, &loads, now);
			assert!(warnings.is_empty() && failures.is_empty());
			assert_eq!(plans[0].first().map(|draw| draw.key), previous);
			assert!(previous.is_none_or(|key| textures.contains_key(&key)));
			// Complete deterministically between two draws, without a sleep: the worker answers, or its end of the channel goes
			// with it.
			let done = window.pending.take().unwrap().recv().unwrap();
			let (send, receive) = mpsc::channel();
			send.send(done).unwrap();
			window.pending = Some(receive);
			now += if frame == 3 { MAX_PICTURE_AGE * 5 } else { Duration::from_millis(16) };
			previous = Some(current);
		}
		let published = now;
		for (frame, late) in [(100, MAX_PICTURE_AGE), (101, MAX_PICTURE_AGE + Duration::from_nanos(1))] {
			scene.guis[0].base_content_hash = frame;
			scene.guis[0].solid = Some([frame as u8, 0, 0, 255]);
			let mut plans = [plan(&scene, &camera, &view)];
			window.resolve(&renderer, &scene, &mut plans, &loads, published);
			// The worker's answer holds no image for it.
			let (send, receive) = mpsc::channel();
			send.send(Default::default()).unwrap();
			window.pending = Some(receive);
			scene.guis[0].base_content_hash = frame + 100;
			let mut plans = [plan(&scene, &camera, &view)];
			window.resolve(&renderer, &scene, &mut plans, &loads, published + late - Duration::from_millis(16));
			assert_eq!(plans[0].is_empty(), late > MAX_PICTURE_AGE, "{late:?}");
			window.pending = None;
		}
		scene.guis[0].clips = !scene.guis[0].clips;
		let mut plans = [plan(&scene, &camera, &view)];
		window.resolve(&renderer, &scene, &mut plans, &loads, now);
		assert!(plans[0].is_empty(), "a change in clipping needs a new picture");
		window.pending.take().unwrap().recv().unwrap();
	}

	/// `kick_world_guis` + `render_kept_with_guis` must produce byte-exact RGBA matching `render_kept`.
	#[test]
	fn kick_world_guis_matches_render_kept_byte_for_byte() {
		use crate::render::ClipKept;

		let (_fixture, renderer, scene, view, key) = sign("KickGui");
		let renderer = Arc::new(renderer);
		assert!(scene.guis[0].dom.is_some(), "SurfaceGui keeps its pruned GuiDom");
		let image = Arc::new(GuiImage::from_rgba(4, 4, [200u8, 120, 60, 255].repeat(16)).unwrap());
		let (mut textures, mut warn, mut skipped) = (GuiTextures::new(), Vec::new(), HashMap::new());
		renderer.upload_guis(vec![(key, image, true)], &mut textures, &mut warn, &mut skipped);
		assert!(warn.is_empty(), "{warn:?}");

		let kept_a = ClipKept::new();
		let (imgs_a, stats_a) = renderer.render_kept(&scene, std::slice::from_ref(&view), &kept_a).expect("render_kept");
		let kept_b = ClipKept::new();
		let pending = renderer.kick_world_guis(&scene, std::slice::from_ref(&view));
		assert!(pending.is_some(), "LookAt view kicks world GUIs ahead");
		let (imgs_b, stats_b) = renderer.render_kept_with_guis(&scene, std::slice::from_ref(&view), &kept_b, pending).expect("render_kept_with_guis");
		assert_eq!(stats_a.guis, 1);
		assert_eq!(stats_b.guis, 1);
		assert_eq!(imgs_a[0].rgba, imgs_b[0].rgba, "kick_world_guis must match render_kept byte-for-byte");
	}

	/// A kept image (ViewRequest::texture: r-interface play's window draws the world so) shows its AlwaysOnTop SurfaceGui as the
	/// same view read back does, pixel for pixel.
	#[test]
	fn a_kept_image_shows_its_always_on_top_guis_as_a_read_back_one() {
		use std::sync::Arc;

		use crate::render::camera::CameraSpec;
		use crate::render::{Background, ClipKept, ViewRequest};
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::Enum;

		let fixture = FixtureState::new("kept-overlay");
		let renderer = fixture.renderer();
		let mut model = ModelBuilder::new("Board");
		let part = model.part(&PartSpec { name: "Hex".into(), size: Vec3::new(4.0, 4.0, 1.0), transparency: 1.0, ..Default::default() });
		let gui = model.child(part, InstanceBuilder::new("SurfaceGui").with_name("Hex").with_property("Face", Enum::from_u32(5)).with_property("AlwaysOnTop", true));
		model.child(gui, InstanceBuilder::new("Frame").with_property("BackgroundTransparency", 0.0f32));
		let scene = crate::scene::extract::extract(&model.into_document());
		let view = |texture: bool| ViewRequest {
			width: 64,
			height: 64,
			msaa: 1,
			bloom: false,
			texture,
			background: Background::Color([0.0, 0.0, 0.0]),
			camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 50.0 },
			..Default::default()
		};
		let camera = view(false).camera.place(scene.bounds(), 64, 64);
		let draws = plan(&scene, &camera, &view(false));
		assert!(draws.len() == 1 && draws[0].overlay, "one AlwaysOnTop SurfaceGui");
		let image = Arc::new(GuiImage::from_rgba(4, 4, [200u8, 120, 60, 255].repeat(16)).unwrap());
		let (mut textures, mut warn, mut skipped) = (GuiTextures::new(), Vec::new(), HashMap::new());
		renderer.upload_guis(vec![(draws[0].key, image, true)], &mut textures, &mut warn, &mut skipped);
		assert!(warn.is_empty(), "{warn:?}");
		let (read, _) = renderer.render_kept(&scene, &[view(false)], &ClipKept::live()).expect("a view read back");
		let (mut kept, stats) = renderer.render_kept(&scene, &[view(true)], &ClipKept::live()).expect("a kept view");
		assert_eq!(stats.guis, 1);
		let texture = kept.pop().and_then(|image| image.texture).expect("the kept image's texture");
		let shown = read_rgba(&renderer.gpu, &texture);
		assert!(read[0].rgba.chunks_exact(4).any(|pixel| pixel[..3] != [0, 0, 0]), "the GUI is in the read-back image (the part is see-through, the sky black)");
		assert_eq!(shown, read[0].rgba, "the kept image shows what the read-back one does");
		renderer.give_back(texture);
	}

	/// Where a frame of [`laid_out_frames`] has its background drawn (x, y, width, height in GUI pixels), the UIScale over it,
	/// and its part's colour.
	type LaidOutFrame = ([f32; 4], f32, [u8; 3]);

	/// The scenes of ViewportFrames placed by layout objects: a ScreenGui holding grey ViewportFrames, each frame's world a lit
	/// 4-stud part in a colour of its own seen from (0, 0, 10) at a field of 40 degrees, in an 800 x 600 view at a GUI pixel a
	/// pixel. With each one, where its frames' backgrounds are drawn by the documented rules of the layout objects (x, y,
	/// width, height in GUI pixels), the UIScale over each, and each one's part colour. The holders draw nothing.
	fn laid_out_frames(case: &str) -> (Scene, Vec<LaidOutFrame>) {
		use crate::scene::build::{ModelBuilder, PartSpec};
		use rbx_dom_weak::InstanceBuilder;
		use rbx_dom_weak::types::{CFrame, Color3, Enum, Matrix3, UDim, UDim2, Variant, Vector2, Vector3};

		const RED: [u8; 3] = [255, 0, 0];
		const BLUE: [u8; 3] = [0, 0, 255];
		let mut model = ModelBuilder::new("Scene");
		let player_gui = model.child(model.model, InstanceBuilder::new("PlayerGui").with_name("PlayerGui"));
		let screen = model.child(player_gui, InstanceBuilder::new("ScreenGui").with_name("Slots"));
		let at = |x: i32, y: i32| UDim2::new(UDim::new(0.0, x), UDim::new(0.0, y));
		let holder = |model: &mut ModelBuilder, position: UDim2, size: UDim2| {
			model.child(screen, InstanceBuilder::new("Frame").with_property("Position", position).with_property("Size", size).with_property("BackgroundTransparency", 1.0f32).with_property("BorderSizePixel", 0i32))
		};
		let frame = |model: &mut ModelBuilder, parent, name: &str, position: UDim2, size: UDim2, color: [u8; 3]| {
			let frame = model.child(
				parent,
				InstanceBuilder::new("ViewportFrame")
					.with_name(name)
					.with_property("Position", position)
					.with_property("Size", size)
					.with_property("BackgroundColor3", Color3::new(0.5, 0.5, 0.5))
					.with_property("BorderSizePixel", 0i32),
			);
			let part = model.part(&PartSpec { name: "Block".into(), size: glam::Vec3::splat(4.0), color, cast_shadow: false, ..Default::default() });
			model.dom.transfer_within(part, frame);
			let camera = model.child(frame, InstanceBuilder::new("Camera").with_property("CFrame", CFrame::new(Vector3::new(0.0, 0.0, 10.0), Matrix3::identity())).with_property("FieldOfView", 40.0f32));
			model.set(frame, "CurrentCamera", Variant::Ref(camera));
			frame
		};
		let list = |padding: i32| InstanceBuilder::new("UIListLayout").with_property("FillDirection", Enum::from_u32(0)).with_property("Padding", UDim::new(0.0, padding)).with_property("SortOrder", Enum::from_u32(0));
		let expected = match case {
			// placed by its own Position
			"control" => {
				frame(&mut model, screen, "Control", at(100, 100), at(120, 120), RED);
				vec![([100.0, 100.0, 120.0, 120.0], 1.0, RED)]
			}
			// a horizontal list sorted by name, padding 20: A first
			"list" => {
				let row = holder(&mut model, at(100, 100), at(400, 140));
				model.child(row, list(20));
				frame(&mut model, row, "B", at(0, 0), at(120, 120), RED);
				frame(&mut model, row, "A", at(0, 0), at(120, 120), BLUE);
				vec![([240.0, 100.0, 120.0, 120.0], 1.0, RED), ([100.0, 100.0, 120.0, 120.0], 1.0, BLUE)]
			}
			// two 120 px cells, cell padding 20, whatever the frames' own size
			"grid" => {
				let grid = holder(&mut model, at(100, 100), at(400, 140));
				model.child(grid, InstanceBuilder::new("UIGridLayout").with_property("CellSize", at(120, 120)).with_property("CellPadding", at(20, 20)).with_property("SortOrder", Enum::from_u32(0)));
				frame(&mut model, grid, "G1", at(0, 0), at(60, 60), RED);
				frame(&mut model, grid, "G2", at(0, 0), at(60, 60), BLUE);
				vec![([100.0, 100.0, 120.0, 120.0], 1.0, RED), ([240.0, 100.0, 120.0, 120.0], 1.0, BLUE)]
			}
			// padding left and top 20
			"padding" => {
				let padded = holder(&mut model, at(100, 100), at(200, 200));
				model.child(padded, InstanceBuilder::new("UIPadding").with_property("PaddingLeft", UDim::new(0.0, 20)).with_property("PaddingTop", UDim::new(0.0, 20)));
				frame(&mut model, padded, "Padded", at(0, 0), at(120, 120), RED);
				vec![([120.0, 120.0, 120.0, 120.0], 1.0, RED)]
			}
			// a 240 px frame in a container scaled by half: drawn 120 px, its world too
			"scale" => {
				let scaled = holder(&mut model, at(100, 100), at(240, 240));
				model.child(scaled, InstanceBuilder::new("UIScale").with_property("Scale", 0.5f32));
				frame(&mut model, scaled, "Scaled", at(0, 0), at(240, 240), RED);
				vec![([100.0, 100.0, 120.0, 120.0], 0.5, RED)]
			}
			// 160 x 80 squared by its constraint (FitWithinMaxSize): 80 x 80
			"aspect" => {
				let squared = frame(&mut model, screen, "Squared", at(100, 100), at(160, 80), RED);
				model.child(squared, InstanceBuilder::new("UIAspectRatioConstraint").with_property("AspectRatio", 1.0f32));
				vec![([100.0, 100.0, 80.0, 80.0], 1.0, RED)]
			}
			// a holder of no size of its own grown to its frame (AutomaticSize XY), anchored at its middle
			"automatic" => {
				let grown = holder(&mut model, at(400, 300), at(0, 0));
				model.set(grown, "AnchorPoint", Vector2::new(0.5, 0.5));
				model.set(grown, "AutomaticSize", Enum::from_u32(3));
				frame(&mut model, grown, "Held", at(0, 0), at(120, 120), RED);
				vec![([340.0, 240.0, 120.0, 120.0], 1.0, RED)]
			}
			// a row of slots in such a holder anchored at its bottom middle: 260 x 120 ending at the view's foot
			"row" => {
				let grown = holder(&mut model, at(400, 600), at(0, 0));
				model.set(grown, "AnchorPoint", Vector2::new(0.5, 1.0));
				model.set(grown, "AutomaticSize", Enum::from_u32(3));
				model.child(grown, list(20));
				frame(&mut model, grown, "R1", at(0, 0), at(120, 120), RED);
				frame(&mut model, grown, "R2", at(0, 0), at(120, 120), BLUE);
				vec![([270.0, 480.0, 120.0, 120.0], 1.0, RED), ([410.0, 480.0, 120.0, 120.0], 1.0, BLUE)]
			}
			other => panic!("no case {other}"),
		};
		let scene = crate::scene::extract::extract(&model.into_document());
		assert_eq!((scene.guis.len(), scene.guis[0].viewports.len()), (1, expected.len()), "{case}: {:?}", scene.warnings);
		(scene, expected)
	}

	const LAID_OUT_CASES: [&str; 8] = ["control", "list", "grid", "padding", "scale", "aspect", "automatic", "row"];

	/// The view of [`laid_out_frames`]: 800 x 600 over black, a GUI pixel a pixel.
	fn laid_out_view() -> ViewRequest {
		use crate::render::camera::CameraSpec;
		ViewRequest { width: 800, height: 600, camera: CameraSpec::LookAt { eye: [0.0, 0.0, 10.0], target: [0.0; 3], fov: 40.0 }, background: super::super::Background::Color([0.0; 3]), bloom: false, gui_scale: Some(1.0), ..Default::default() }
	}

	/// Which of a [`laid_out_frames`] scene's frames a viewport is: by its part's colour.
	fn laid_out_index(viewport: &crate::scene::guis::Viewport, expected: &[LaidOutFrame]) -> usize {
		let color = viewport.scene.parts[0].color;
		expected.iter().position(|(_, _, own)| (glam::Vec3::new(own[0] as f32, own[1] as f32, own[2] as f32) / 255.0 - color).abs().max_element() < 0.01).expect("a frame of the case")
	}

	/// In an image of a [`laid_out_frames`] scene, each frame's grey background is where `expected` says, and its part's colour
	/// lies inside it alone: centred in it, as tall as the 4-stud face 8 studs off at 40 degrees shows in the frame (0.687 of
	/// it), so a world drawn at another place or size (a list's other slot, a scaled frame's full size) fails.
	fn assert_worlds_on_backdrops(rgba: &[u8], expected: &[LaidOutFrame], case: &str) {
		let width = 800usize;
		let pixel = |x: usize, y: usize| -> [i32; 3] { std::array::from_fn(|channel| rgba[(y * width + x) * 4 + channel] as i32) };
		let grey = |p: [i32; 3]| (p[0] - p[1]).abs() < 10 && (p[1] - p[2]).abs() < 10 && (100..160).contains(&p[0]);
		for ([x, y, w, h], _, color) in expected {
			let (x, y, w, h) = (*x as usize, *y as usize, *w as usize, *h as usize);
			// the background, its corners in and just outside them the view's black
			for (cx, cy) in [(x + 3, y + 3), (x + w - 4, y + 3), (x + 3, y + h - 4), (x + w - 4, y + h - 4)] {
				assert!(grey(pixel(cx, cy)), "{case}: the background of the frame at {x}, {y} at {cx}, {cy}: {:?}", pixel(cx, cy));
			}
			for (cx, cy) in [(x - 3, y + h / 2), (x + w + 2, y + h / 2), (x + w / 2, y.saturating_sub(3)), (x + w / 2, (y + h + 2).min(599))] {
				assert!(!grey(pixel(cx, cy)) || y + h >= 600, "{case}: past the frame at {x}, {y} at {cx}, {cy}: {:?}", pixel(cx, cy));
			}
			// its part: every pixel of its colour inside the frame, centred, at the frame's size
			let own = |p: [i32; 3]| (0..3).all(|channel| if color[channel] > 128 { p[channel] > 150 } else { p[channel] < 90 });
			let (mut low, mut high) = ([usize::MAX; 2], [0usize; 2]);
			for py in 0..600 {
				for px in 0..width {
					if own(pixel(px, py)) {
						(low, high) = ([low[0].min(px), low[1].min(py)], [high[0].max(px), high[1].max(py)]);
					}
				}
			}
			assert!(low[0] <= high[0], "{case}: no part of colour {color:?}");
			assert!(low[0] + 1 >= x && low[1] + 1 >= y && high[0] <= x + w && high[1] <= y + h, "{case}: the part of colour {color:?} at {low:?}..{high:?}, past its frame at {x}, {y}, {w} x {h}");
			let (across, down) = ((low[0] + high[0] + 1) as f32 / 2.0, (low[1] + high[1] + 1) as f32 / 2.0);
			assert!((across - (x as f32 + w as f32 / 2.0)).abs() <= 2.0 && (down - (y as f32 + h as f32 / 2.0)).abs() <= 2.0, "{case}: the part of colour {color:?} centred at {across}, {down}, not its frame's middle");
			let tall = (high[1] + 1 - low[1]) as f32;
			let face = 4.0 / (2.0 * 8.0 * 20f32.to_radians().tan()) * h as f32;
			assert!((tall - face).abs() <= 3.0, "{case}: the part of colour {color:?} {tall} pixels tall, not {face} (its frame's {h})");
		}
	}

	/// A framed ViewportFrame's world is drawn where the GUI's image says r-interface laid the frame out (gui_files::Frames),
	/// which is where its background is in that image: a UIListLayout's or UIGridLayout's slot, inside a UIPadding, at a
	/// UIScale's size, at a UIAspectRatioConstraint's, in an AutomaticSize holder. The
	/// images here are the test's own, with the backgrounds where the layout objects' documented rules put them.
	#[test]
	fn a_framed_world_is_drawn_where_its_guis_image_laid_its_frame_out() {
		let state = FixtureState::new("laid-frames");
		let renderer = state.renderer();
		let request = laid_out_view();
		let camera = request.camera.place(None, request.width, request.height);
		for case in LAID_OUT_CASES {
			let (scene, expected) = laid_out_frames(case);
			let gui = &scene.guis[0];
			let mut images = Vec::new();
			for draw in plan(&scene, &camera, &request) {
				assert_eq!(draw.key.canvas(), [800.0, 600.0], "{case}: the whole view");
				let (columns, rows) = r_interface::image_size(draw.key.canvas(), draw.key.scale(), draw.key.margin());
				for key in draw.keys() {
					// the GUI's own image: the frames' grey backgrounds, and where they are; what draws over a frame: nothing
					let own = key == draw.key;
					let inside = |column: u32, row: u32| expected.iter().any(|([x, y, w, h], ..)| (*x..x + w).contains(&(column as f32 + 0.5)) && (*y..y + h).contains(&(row as f32 + 0.5)));
					let rgba: Vec<u8> = (0..rows).flat_map(|row| (0..columns).flat_map(move |column| if own && inside(column, row) { [128, 128, 128, 255] } else { [0; 4] })).collect();
					let mut image = GuiImage::from_rgba(columns, rows, rgba).unwrap();
					if own {
						let frames: Vec<Option<crate::scene::guis::Laid>> = gui.viewports.iter().map(|viewport| expected.get(laid_out_index(viewport, &expected)).map(|(rect, scale, _)| crate::scene::guis::Laid { rect: *rect, scale: *scale })).collect();
						image.frames = Some(super::super::gui_files::Frames::from(frames));
					}
					images.push((key, Arc::new(image), false));
				}
			}
			let (image, stats) = view_with_images(&renderer, &scene, &request, images);
			assert!(stats.warnings.iter().all(|warning| warning.starts_with("nothing to frame")), "{case}: {:?}", stats.warnings);
			assert_worlds_on_backdrops(&image.rgba, &expected, case);
		}
	}

	/// The same scenes drawn through the r-interface R_OBJECT_R_INTERFACE names: each world's rect is the rect r-interface drew
	/// its frame's background in, found in the picture, and its part lies on that background alone. Skipped unless the variable
	/// names one (not whichever r-interface happens to be beside the checkout or on the PATH), or when this process draws its
	/// GUIs in process (another test's stand-in).
	#[test]
	fn viewport_frame_worlds_lie_on_their_backdrops_through_r_interface() {
		if r_interface::drawn_in_process() {
			eprintln!("skipped: this process draws its GUIs in process (another test's stand-in for r-interface)");
			return;
		}
		let Some(found) = r_interface::locate().filter(|_| std::env::var_os("R_OBJECT_R_INTERFACE").is_some_and(|value| !value.is_empty())) else {
			eprintln!("skipped: R_OBJECT_R_INTERFACE names no r-interface");
			return;
		};
		let state = FixtureState::new("laid-frames-r-interface");
		let renderer = state.renderer();
		let request = laid_out_view();
		let camera = request.camera.place(None, request.width, request.height);
		let grey = |p: &[u8]| (p[0] as i32 - p[1] as i32).abs() < 10 && (p[1] as i32 - p[2] as i32).abs() < 10 && (100..160).contains(&p[0]);
		for case in LAID_OUT_CASES {
			let (scene, expected) = laid_out_frames(case);
			let (images, stats) = renderer.render(&scene, std::slice::from_ref(&request)).unwrap();
			assert!(stats.warnings.iter().all(|warning| warning.starts_with("nothing to frame")), "{case}: r-interface at {}: {:?}", found.display(), stats.warnings);
			let rgba = &images[0].rgba;
			// each world's rect, from the image r-interface drew
			let draws = plan(&scene, &camera, &request);
			let (mut warnings, mut skipped) = (Vec::new(), HashMap::new());
			let textures = renderer.gui_textures_reported(&scene, &draws.iter().collect::<Vec<_>>(), &mut warnings, &mut skipped);
			let draw = &draws[0];
			let texture = textures.get(&draw.key).map(Arc::as_ref);
			assert!(texture.is_some_and(|texture| texture.frames.is_some()), "{case}: r-interface at {} says nothing of where it laid its ViewportFrames out", found.display());
			for framed in &draw.framed {
				let viewport = &scene.guis[0].viewports[framed.viewport];
				let ([x, y, w, h], ..) = expected[laid_out_index(viewport, &expected)];
				let place = framed.place(draw, viewport, texture).expect("a frame of some size");
				let world = [place.rect[0] * 800.0, place.rect[1] * 600.0, (place.rect[2] - place.rect[0]) * 800.0, (place.rect[3] - place.rect[1]) * 600.0];
				// its background in the picture: the grey run through its middle row and column
				let (middle_x, middle_y) = ((world[0] + world[2] / 2.0) as usize, (world[1] + world[3] / 2.0) as usize);
				let run = |along: &dyn Fn(usize) -> usize, from: usize, end: usize| {
					let mut low = from;
					while low > 0 && grey(&rgba[along(low - 1)..along(low - 1) + 3]) {
						low -= 1;
					}
					let mut high = from;
					while high + 1 < end && grey(&rgba[along(high + 1)..along(high + 1) + 3]) {
						high += 1;
					}
					(low as f32, (high + 1) as f32)
				};
				// (from the frame's corner in: its middle holds the part)
				let (left, right) = run(&|column| (middle_y.min(y as usize + 3) * 800 + column) * 4, middle_x, 800);
				let (top, bottom) = run(&|row| (row * 800 + middle_x.min(x as usize + 3)) * 4, middle_y.min(y as usize + 3), 600);
				let backdrop = [left, top, right - left, bottom - top];
				assert!(world.iter().zip(backdrop).all(|(a, b)| (a - b).abs() <= 1.0), "{case}: the world at {world:?}, its background at {backdrop:?}");
				assert!(world.iter().zip([x, y, w, h]).all(|(a, b)| (a - b).abs() <= 0.5), "{case}: the world at {world:?}, not where the layout puts its frame: {:?}", [x, y, w, h]);
			}
			assert_worlds_on_backdrops(rgba, &expected, case);
		}
	}
