//! Regression tests for the renderer's choice of material when a mesh carries a texture. A Neon MeshPart with a texture
//! of its own is lit and shines as textured Plastic: recorded with our own automation tool (studio-automation
//! ro-issues-1223/neon, two takes in fresh sessions) on quads and balls in the dark, under a flat light and under the sun.

use super::fixture_state::file_uri;
use super::texture_alpha_tests::{Kind, Kit};
use super::*;
use crate::scene::build::{ModelBuilder, PartSpec};
use rbx_dom_weak::InstanceBuilder;
use rbx_dom_weak::types::{Content, Enum};

fn card_view(background: Background) -> ViewRequest {
	ViewRequest {
		width: 128,
		height: 128,
		camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 2.0 * 0.4f32.atan().to_degrees() },
		background,
		bloom: true,
		..Default::default()
	}
}

fn card_scene(kit: &Kit, material: u32, texture: Option<&str>, transparency: f32, ambient: f32, wall: bool) -> Scene {
	let mut model = ModelBuilder::new("Model");
	kit.card(&mut model, Kind::MeshPart, texture, transparency, Affine3A::IDENTITY, false);
	if wall {
		Kit::wall(&mut model);
	}
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let card = scene.parts.iter().position(|part| part.path.ends_with("Card")).unwrap();
	Arc::make_mut(&mut scene.parts[card]).material = material;
	let env = &mut scene.environment;
	(env.brightness, env.ambient, env.outdoor_ambient) = (0.0, Vec3::splat(ambient), Vec3::ZERO);
	(env.environment_diffuse_scale, env.environment_specular_scale, env.global_shadows) = (0.0, 0.0, false);
	scene
}

/// Compare the whole picture, including the glow outside the middle 64 x 64 card.
#[test]
fn a_neon_meshparts_own_texture_lights_and_blooms_like_textured_plastic() {
	let kit = Kit::new("neon-texture");
	let request = card_view(Background::Color([0.0; 3]));
	let draw = |material, texture: Option<&str>, transparency, ambient| {
		let scene = card_scene(&kit, material, texture, transparency, ambient, true);
		kit.render(&scene, &request)
	};
	let opaque = kit.map(255, 255);
	let split = kit.map(0, 128);
	let red = |pixels: &[f32], x: usize| pixels[(64 * 128 + x) * 3];
	let bare = draw(materials::NEON, None, 0.0, 0.0);
	for (map, transparency, ambient) in [(&opaque, 0.0, 0.0), (&opaque, 0.0, 0.7), (&split, 0.01, 0.7), (&split, 0.0101, 0.7), (&split, 0.5, 0.7)] {
		let smooth = draw(materials::PLASTIC, Some(map), transparency, ambient);
		let neon = draw(materials::NEON, Some(map), transparency, ambient);
		let error = neon.iter().zip(&smooth).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
		assert!(error <= 1.0, "Transparency {transparency}, ambient {ambient}: largest channel difference {error}");
		let (a, b) = (red(&neon, 48), red(&neon, 80));
		if ambient == 0.0 {
			assert!(red(&bare, 64) > 150.0 && red(&bare, 96) > red(&neon, 96) + 2.0, "bare Neon must light the card and its surroundings");
			assert!(red(&neon, 64) < 10.0, "the image needs light");
		} else if transparency <= crate::scene::OPAQUE_TRANSPARENCY {
			assert!(a > 100.0 && b > 100.0, "opaque even at zero alpha: {a}, {b}");
		} else {
			let wall = red(&smooth, 8);
			let equivalent = draw(materials::PLASTIC, Some(&opaque), 1.0 - (1.0 - transparency) * (128.0 / 255.0), ambient);
			let half = red(&equivalent, 48);
			assert!(half > wall + 20.0, "the image needs contrast against the wall: {half}, {wall}");
			assert!((a - half).abs() <= 2.0 && (b - wall).abs() <= 2.0, "Transparency {transparency}: {a}, {b}, expected {half}, {wall}");
		}
	}
}

/// Both cards can agree over a wall even if the same face blends twice. Check the
/// coverage itself, and distinguish emitted light outside the card from coverage.
#[test]
fn a_textured_neon_card_covers_once_and_leaves_no_halo_on_transparent_output() {
	let kit = Kit::new("neon-coverage");
	let views = [card_view(Background::Color([0.0; 3])), card_view(Background::Transparent)];
	let draw = |material, texture: Option<&str>, transparency, ambient| {
		let scene = card_scene(&kit, material, texture, transparency, ambient, false);
		let (images, stats) = kit.renderer.render(&scene, &views).unwrap();
		assert!(stats.missing.iter().all(|reason| reason.contains("rbxasset://")), "missing {:?}", stats.missing);
		images
	};
	let pixel = |image: &ViewImage, x: usize| -> [u8; 4] {
		let i = (64 * 128 + x) * 4;
		image.rgba[i..i + 4].try_into().unwrap()
	};
	let bare = draw(materials::NEON, None, 0.0, 0.0);
	let halo = pixel(&bare[1], 96);
	assert!(halo[0] == 255 && halo[3] > 2 && halo[3].abs_diff(pixel(&bare[0], 96)[0]) <= 1, "bare halo {halo:?}");

	// Looking down +Z reverses the quad's U direction. At x=48 the alpha is
	// 128 times the part opacity past the cutoff. At x=80 it is then zero.
	let split = kit.map(0, 128);
	for (transparency, left, right) in [(0.01, 255, 255), (0.0101, 127, 0), (0.5, 64, 0)] {
		let neon = draw(materials::NEON, Some(&split), transparency, 0.7);
		let smooth = draw(materials::PLASTIC, Some(&split), transparency, 0.7);
		for (i, (image, control)) in neon.iter().zip(&smooth).enumerate() {
			let error = image.rgba.iter().zip(&control.rgba).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
			assert!(error <= 1, "Transparency {transparency}, view {i}: largest RGBA difference {error}");
		}
		for (x, alpha) in [(31, 0), (48, left), (80, right), (96, 0)] {
			let rgba = pixel(&neon[1], x);
			assert!(rgba[3].abs_diff(alpha) <= 1, "Transparency {transparency}, x={x}: {rgba:?}, expected alpha {alpha}");
			if alpha == 0 {
				assert_eq!(pixel(&neon[0], x), [0, 0, 0, 255]);
			}
		}
		if transparency == 0.5 {
			// The resolve squares the premultiplied value before tone mapping.
			let black = pixel(&neon[0], 48);
			assert!(black[0].abs_diff(16) <= 2 && black[3] == 255, "quarter coverage over black {black:?}");
		}
	}
}

/// An R6 limb can use MeshPart geometry without being a MeshPart. Its CharacterMesh's
/// base and overlay are still textures on a Part.
#[test]
fn an_r6_character_mesh_keeps_its_neon_limb_material() {
	let kit = Kit::new("neon-r6");
	let map = kit.map(255, 255);
	for property in ["BaseTextureContent", "OverlayTextureContent"] {
		let mut model = ModelBuilder::new("Rig");
		let root = model.model;
		model.child(root, InstanceBuilder::new("Humanoid").with_property("RigType", Enum::from_u32(0)));
		model.child(
			root,
			InstanceBuilder::new("CharacterMesh")
				.with_property("BodyPart", Enum::from_u32(1))
				.with_property("MeshContent", Content::from_uri(kit.mesh.as_str()))
				.with_property(property, Content::from_uri(map.as_str())),
		);
		model.part(&PartSpec { name: "Torso".into(), size: Vec3::new(2.0, 2.0, 1.0), material: materials::NEON, ..Default::default() });
		let scene = crate::scene::extract::extract(&model.into_document());
		let part = &scene.parts[0];
		assert_eq!(part.class, "Part");
		assert!(matches!(&part.geometry, Geometry::MeshPart { mesh, .. } if mesh == &kit.mesh));
		assert_eq!(part.texture.as_deref(), Some(map.as_str()), "{property}");
		let context = PartContext { neon_share: 1.0, use_2022: scene.materials.use_2022, viewport: false, surface_maps: false, play: false, stand_ins: None, local_keys: None };
		let mut errors = Vec::new();
		let surface = kit.renderer.part_material(part, &scene.materials, &mut errors, None, None);
		let mesh = kit.renderer.part_mesh(part).map(|mesh| (mesh, true));
		let (draw, _) = kit.renderer.prepare_part(part, mesh, surface, errors, 0, &context);
		assert!(draw.missing.is_empty(), "{:?}", draw.missing);
		assert_ne!(draw.instances[0].flags[1] & TEX_COLOR, 0, "{property}");
		assert_eq!(draw.instances[0].flags[0], materials::SHADING_NEON, "{property}");
	}
}

#[test]
fn only_a_neon_meshparts_own_texture_replaces_the_material() {
	let kit = Kit::new("neon-inputs");
	let map = kit.map(255, 255);
	let missing = file_uri(&kit.state.path().join("missing.png"));
	let prepare = |kind, material, texture: Option<&str>, appearance| {
		let mut model = ModelBuilder::new("Model");
		kit.card(&mut model, kind, texture, 0.0, Affine3A::IDENTITY, false);
		if appearance {
			let card = model.dom.get_by_ref(model.model).unwrap().children()[0];
			model.child(card, InstanceBuilder::new("SurfaceAppearance").with_property("ColorMapContent", Content::from_uri(map.as_str())));
		}
		let mut scene = crate::scene::extract::extract(&model.into_document());
		let part = Arc::make_mut(&mut scene.parts[0]);
		part.material = material;
		let context = PartContext { neon_share: 1.0, use_2022: scene.materials.use_2022, viewport: false, surface_maps: false, play: false, stand_ins: None, local_keys: None };
		let mut errors = Vec::new();
		let surface = kit.renderer.part_material(part, &scene.materials, &mut errors, None, None);
		let mesh = kit.renderer.part_mesh(part).map(|mesh| (mesh, true));
		let (prepared, _) = kit.renderer.prepare_part(part, mesh, surface, errors, 0, &context);
		assert!(prepared.material_missing.is_empty(), "{:?}", prepared.material_missing);
		if texture == Some(missing.as_str()) {
			assert!(prepared.missing.iter().any(|reason| reason.contains("drawn grey")), "{:?}", prepared.missing);
		} else {
			assert!(prepared.missing.is_empty(), "{:?}", prepared.missing);
		}
		prepared.instances[0]
	};
	let textured = |material| prepare(Kind::MeshPart, material, Some(&map), false);
	let neon = textured(materials::NEON);
	let plastic = textured(materials::PLASTIC);
	assert_eq!(neon.flags, plastic.flags);
	assert_eq!(neon.params, plastic.params);
	assert_eq!(neon.specular, plastic.specular);
	let bare = prepare(Kind::MeshPart, materials::NEON, None, false);
	assert_eq!(bare.flags[0], materials::SHADING_NEON);
	let failed = prepare(Kind::MeshPart, materials::NEON, Some(&missing), false);
	assert_eq!(failed.flags[0], materials::SHADING_STANDARD, "a texture that cannot be loaded stops the glow too");
	assert_eq!(failed.flags[1] & TEX_COLOR, 0);
	let grey = (128.0f32 / 255.0).powi(2);
	assert_eq!(failed.color, [grey, grey, grey, 1.0]);
	for kind in [Kind::MeshPart, Kind::SpecialMesh] {
		let failed = prepare(kind, materials::PLASTIC, Some(&missing), false);
		assert_eq!(failed.color, [grey, grey, grey, 1.0], "as an image all of (128, 128, 128), not the part's Color");
	}
	let appearance = prepare(Kind::MeshPart, materials::NEON, Some(&map), true);
	assert_eq!(appearance.flags[0], materials::SHADING_STANDARD);
	assert_eq!(appearance.params[0], materials::SA_DEFAULT_ROUGHNESS);
	assert_ne!(appearance.flags[1] & TEX_SRGB, 0);
	assert_eq!(textured(1088).params[1], 1.0, "Metal keeps its metalness");
}

/// studio-automation ro-issues-1223/neon2 and neon3: a Part drawn by a FileMesh or a MeshType Head shows none of its Material, so Neon does
/// not glow there; the other MeshTypes show it. Neon glowed on every one, and Metal or Wood shone as such.
#[test]
fn a_file_mesh_or_head_shows_no_material() {
	let kit = Kit::new("mesh-material");
	let map = kit.map(255, 255);
	// (MeshType: Head 0, Torso 1, Wedge 2, Sphere 3, Cylinder 4, FileMesh 5, Brick 6)
	let drawn = |mesh_type: u32, material: u32, texture: Option<&str>| {
		let mut model = ModelBuilder::new("Model");
		let card = model.part(&PartSpec { size: Vec3::splat(4.0), material, ..Default::default() });
		let mut mesh = InstanceBuilder::new("SpecialMesh").with_property("MeshType", Enum::from_u32(mesh_type));
		if mesh_type == 5 {
			mesh = mesh.with_property("MeshContent", Content::from_uri(kit.mesh.as_str()));
		}
		if let Some(texture) = texture {
			mesh = mesh.with_property("TextureContent", Content::from_uri(texture));
		}
		model.child(card, mesh);
		let scene = crate::scene::extract::extract(&model.into_document());
		assert_eq!(scene.parts[0].decal_material(), material, "its Decals keep the part's own Material: MeshType {mesh_type} of material {material}");
		scene.parts[0].material
	};
	let (smooth, metal, wood, glass, forcefield) = (272, 1088, 512, 1568, 1584);
	for material in [materials::NEON, materials::PLASTIC, smooth, metal, wood, glass] {
		assert_eq!(drawn(5, material, None), smooth, "a FileMesh of material {material}");
		assert_eq!(drawn(0, material, None), smooth, "a Head of material {material}");
		for mesh_type in [1, 2, 3, 4, 6] {
			assert_eq!(drawn(mesh_type, material, None), material, "MeshType {mesh_type} of material {material}");
		}
	}
	assert_eq!(drawn(5, forcefield, None), smooth);
	assert_eq!(drawn(0, forcefield, None), smooth, "a ForceField Head (studio-public-api head-material, two sessions)");
	assert_eq!(drawn(5, forcefield, Some(&map)), forcefield);
	assert_eq!(drawn(5, materials::NEON, Some(&map)), materials::PLASTIC, "a textured Neon FileMesh is lit");
	assert_eq!(drawn(5, metal, Some(&map)), metal);
}

/// A ball of 4 studs across as a mesh file, the picture's points on it all of one colour.
pub(super) fn ball_mesh() -> Vec<u8> {
	const RINGS: u32 = 48;
	const SIDES: u32 = 96;
	let mut bytes = b"version 2.00\n".to_vec();
	bytes.extend_from_slice(&12u16.to_le_bytes());
	bytes.extend_from_slice(&[40, 12]);
	bytes.extend_from_slice(&((RINGS + 1) * (SIDES + 1)).to_le_bytes());
	bytes.extend_from_slice(&(RINGS * SIDES * 2).to_le_bytes());
	for ring in 0..=RINGS {
		for side in 0..=SIDES {
			let (polar, around) = (ring as f32 / RINGS as f32 * std::f32::consts::PI, side as f32 / SIDES as f32 * std::f32::consts::TAU);
			let normal = Vec3::new(polar.sin() * around.cos(), polar.cos(), polar.sin() * around.sin());
			for value in (normal * 2.0).to_array().into_iter().chain(normal.to_array()).chain([0.5, 0.5]) {
				bytes.extend_from_slice(&value.to_le_bytes());
			}
			bytes.extend_from_slice(&[255, 127, 127, 127]);
			bytes.extend_from_slice(&[255; 4]);
		}
	}
	for ring in 0..RINGS {
		for side in 0..SIDES {
			let [a, b] = [ring * (SIDES + 1) + side, (ring + 1) * (SIDES + 1) + side];
			for index in [a, a + 1, b, a + 1, b + 1, b] {
				bytes.extend_from_slice(&index.to_le_bytes());
			}
		}
	}
	bytes
}

/// The sun's highlight on a textured Neon ball, in the recording's own picture (640 x 640, quality 21): at two places beside its
/// middle, where textured SmoothPlastic is 8 levels darker in red and 11 or 12 in blue, and at four where the materials agree.
#[test]
fn a_textured_neon_ball_shines_as_wide_under_the_sun_as_recorded() {
	let kit = Kit::new("neon-ball");
	let path = kit.state.path().join("ball.mesh");
	std::fs::write(&path, ball_mesh()).unwrap();
	let map = kit.map(255, 255);
	let mut model = ModelBuilder::new("Model");
	let ball = model.part(&PartSpec { class: "MeshPart", name: "Ball".into(), size: Vec3::splat(4.0), color: [80, 160, 255], material: materials::NEON, ..Default::default() });
	model.set(ball, "MeshContent", Content::from_uri(file_uri(&path)));
	model.set(ball, "InitialSize", rbx_dom_weak::types::Vector3::new(4.0, 4.0, 4.0));
	model.set(ball, "TextureContent", Content::from_uri(map.as_str()));
	let mut scene = crate::scene::extract::extract(&model.into_document());
	let env = &mut scene.environment;
	(env.clock_time, env.geographic_latitude, env.brightness) = (9.0, 60.0, 3.0);
	(env.ambient, env.outdoor_ambient) = (Vec3::splat(0.2), Vec3::splat(0.4));
	(env.environment_diffuse_scale, env.environment_specular_scale, env.global_shadows) = (1.0, 1.0, true);
	let request = ViewRequest { width: 640, height: 640, camera: CameraSpec::LookAt { eye: [0.0, 0.0, -10.0], target: [0.0; 3], fov: 50.0 }, bloom: true, ..Default::default() };
	let pixels = kit.render(&scene, &request);
	// The sky changes the reflected colours. Under either sky the highlight still reaches farther than on SmoothPlastic.
	let installed = super::fixture_state::compare_installed(&kit.renderer.assets, "textures/sky/sky512_up.tex", "the ball's recorded highlight");
	Arc::make_mut(&mut scene.parts[0]).material = materials::SMOOTH_PLASTIC;
	let smooth = kit.render(&scene, &request);
	for ((x, y), studio) in [((258, 226), [162.0, 155.0, 127.0]), ((226, 258), [165.0, 158.0, 130.0]), ((320, 320), [127.0, 133.0, 103.0]), ((320, 230), [123.0, 127.0, 99.0]), ((390, 390), [127.0, 133.0, 104.0]), ((320, 420), [125.0, 131.0, 103.0])] {
		let at = (y * 640 + x) * 3;
		let drawn = &pixels[at..at + 3];
		if installed {
			assert!(drawn.iter().zip(studio).all(|(a, b): (&f32, f32)| (a - b).abs() <= 5.0), "at {x}, {y}: {drawn:?}, recorded {studio:?}");
		}
		let brighter = [drawn[0] - smooth[at], drawn[2] - smooth[at + 2]];
		let expected = if matches!((x, y), (258, 226) | (226, 258)) { [8.0, 11.5] } else { [0.0, 0.0] };
		assert!(brighter.into_iter().zip(expected).all(|(a, b)| (a - b).abs() <= 5.0), "at {x}, {y}: {brighter:?} over SmoothPlastic in red and blue, expected {expected:?}");
	}
}
