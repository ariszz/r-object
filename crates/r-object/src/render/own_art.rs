//! r-object's own art, drawn where a machine has no Roblox install (public CI, a server). r-object reads Roblox's built-in images
//! and meshes (`rbxasset://`) from the user's own install at run time, and holds no copy of any. Without one, [`file`] answers for
//! the files it would read, in the formats they have: the classic head, an R6 rig's limbs and where its clothing goes, the legacy
//! effects' particles, ImageHandleAdornment's default image, the surface types, Plastic's grain, the tile maps' index, the
//! Organic pattern's noise, the default sky's sides, sun and moon ([`super::own_sky`]) and Terrain Clouds' two volumes
//! ([`super::clouds`]). Each is made here at its first use, the same on every machine, and modelled on no file of an install: the
//! shapes follow what the documentation says of each, and how they look beyond that is r-object's own choice.

use glam::{Vec2, Vec3};
use r_object_image::{Image, generate_mips_srgb};
use r_object_mesh::Mesh;

use super::{organic_noise, plastic_grain, surface_atlas, wang_index};

/// An R6 rig's limbs, in the order a composite holds their colours (scene::character::Composite::colors), and their sizes.
const R6_LIMBS: [(&str, Vec3); 5] = [("torso", Vec3::new(2.0, 2.0, 1.0)), ("leftarm", Vec3::new(1.0, 2.0, 1.0)), ("rightarm", Vec3::new(1.0, 2.0, 1.0)), ("leftleg", Vec3::new(1.0, 2.0, 1.0)), ("rightleg", Vec3::new(1.0, 2.0, 1.0))];

/// How large the head's mesh is, which the renderer draws at HEAD_SCALE.
const HEAD_SIZE: Vec3 = Vec3::new(1.198, 1.202, 1.198);

/// The stand-in for `rbxasset://<path>`, if r-object has one ([`r_object_assets::set_stand_ins`]).
#[doc(hidden)]
pub fn file(path: &str) -> Option<Vec<u8>> {
	let path = path.replace('\\', "/").to_ascii_lowercase();
	if let Some(image) = super::own_sky::file(&path) {
		return Some(dds(&image));
	}
	if let Some(volume) = super::clouds::stand_in(&path) {
		return Some(volume);
	}
	if let Some(name) = path.strip_prefix("textures/particles/") {
		let texel: fn(f32, f32) -> [f32; 4] = match name {
			"fire_main.dds" => flame,
			"fire_sparks_main.dds" => spark,
			"sparkles_main.dds" => star,
			"smoke_main.dds" => puff,
			"forcefield_glow_main.dds" => shield,
			"forcefield_vortex_main.dds" => swirl,
			"explosion01_core_main.dds" => fireball,
			"explosion01_shockwave_main.dds" => shockwave,
			"explosion01_implosion_main.dds" => halo,
			_ => return None,
		};
		return Some(dds(&image(texel, SIDE)));
	}
	if let Some(name) = path.strip_prefix("avatar/meshes/").and_then(|name| name.strip_suffix(".mesh")) {
		return R6_LIMBS.iter().position(|(limb, _)| *limb == name).map(|limb| text_mesh(&r6_limb(limb)));
	}
	if let Some(name) = path.strip_prefix("avatar/compositing/composit").and_then(|name| name.strip_suffix(".mesh")) {
		return r6_sheet(name).map(|sheet| text_mesh(&sheet));
	}
	Some(match path.as_str() {
		"avatar/heads/head.mesh" => text_mesh(&scaled(head(), HEAD_SIZE)),
		"textures/surfacesdefault.png" => dds(&image(|_, _| [1.0; 4], 4)),
		"textures/plastic/diffuse.dds" => dds(&surface_atlas::images()[0]),
		"textures/plastic/normal.dds" => dds(&surface_atlas::images()[1]),
		"textures/plastic/normaldetail.dds" => dds(&Image { levels: plastic_grain::levels(), ..Image::from_rgba8(plastic_grain::SIDE as u32, plastic_grain::SIDE as u32, vec![0; plastic_grain::SIDE * plastic_grain::SIDE * 4]) }),
		"textures/wangindex.dds" => dds(&wang_index::image()),
		"textures/noise.dds" => dds(&organic_noise::image()),
		_ => return None,
	})
}

/// `image` (RGBA8) as an uncompressed DDS file, with its levels.
fn dds(image: &Image) -> Vec<u8> {
	let levels = image.levels.len() as u32;
	let mut bytes = b"DDS ".to_vec();
	let mut word = |value: u32| bytes.extend_from_slice(&value.to_le_bytes());
	// its header: size, what it gives, height, width, bytes a row, depth, levels
	[124, 0x2_100f, image.height, image.width, image.width * 4, 0, levels].into_iter().for_each(&mut word);
	(0..11).for_each(|_| word(0));
	// the pixel format: 32 bits with red lowest and alpha highest
	[32, 0x41, 0, 32, 0x0000_00ff, 0x0000_ff00, 0x00ff_0000, 0xff00_0000].into_iter().for_each(&mut word);
	[if levels > 1 { 0x40_1008 } else { 0x1000 }, 0, 0, 0, 0].into_iter().for_each(&mut word);
	image.levels.iter().for_each(|level| bytes.extend_from_slice(level));
	bytes
}

/// `mesh` as a FileMesh of version 1.01, which is text (its v runs up).
fn text_mesh(mesh: &Mesh) -> Vec<u8> {
	use std::fmt::Write;
	let mut text = format!("version 1.01\n{}\n", mesh.indices.len() / 3);
	for &index in &mesh.indices {
		let ([x, y, z], [a, b, c], [u, v]) = (mesh.positions[index as usize], mesh.normals[index as usize], mesh.uvs[index as usize]);
		write!(text, "[{x},{y},{z}][{a},{b},{c}][{u},{},0]", 1.0 - v).unwrap();
	}
	text.into_bytes()
}

/// `mesh` (a stud on each side) at `size`.
fn scaled(mut mesh: Mesh, size: Vec3) -> Mesh {
	mesh.positions.iter_mut().for_each(|position| *position = (Vec3::from(*position) * size).into());
	mesh
}

/// A picture `side` texels square of `texel`, asked at -1..1 across it, y up: RGBA8 with its mips made in sRGB.
fn image(texel: fn(f32, f32) -> [f32; 4], side: u32) -> Image {
	let mut pixels = Vec::with_capacity((side * side * 4) as usize);
	for y in 0..side {
		for x in 0..side {
			let at = |i: u32| (i as f32 + 0.5) / side as f32 * 2.0 - 1.0;
			pixels.extend(texel(at(x), -at(y)).map(|value| (value.clamp(0.0, 1.0) * 255.0).round() as u8));
		}
	}
	let mut image = Image::from_rgba8(side, side, pixels);
	generate_mips_srgb(&mut image);
	image
}

/// Texels a side of a particle's image.
const SIDE: u32 = 64;

/// A smooth fall from 1 at `inner` to 0 at `outer` (either way round).
fn fall(value: f32, inner: f32, outer: f32) -> f32 {
	let t = ((value - inner) / (outer - inner)).clamp(0.0, 1.0);
	1.0 - t * t * (3.0 - 2.0 * t)
}

/// A soft round blob: white, opaque at its middle, gone at the image's edge.
fn blob(x: f32, y: f32, softness: f32) -> f32 {
	let r = (x * x + y * y).sqrt();
	fall(r, 1.0 - softness, 1.0)
}

/// Fire's flames: "the outer portion of the flame" in Color (reference/engine/classes/Fire), so a white blob the colour tints.
fn flame(x: f32, y: f32) -> [f32; 4] {
	[1.0, 1.0, 1.0, blob(x, y, 0.9)]
}

/// Fire's sparks, "the inner portion" in SecondaryColor: a small bright core.
fn spark(x: f32, y: f32) -> [f32; 4] {
	let core = blob(x, y, 0.6) * blob(x, y, 0.6);
	[1.0, 1.0, 1.0, core]
}

/// Sparkles' stars: four thin rays and a round middle.
fn star(x: f32, y: f32) -> [f32; 4] {
	let r = (x * x + y * y).sqrt();
	let ray = |across: f32, along: f32| fall(across.abs(), 0.0, 0.08) * fall(along.abs(), 0.0, 1.0);
	let light = ray(x, y).max(ray(y, x)).max(fall(r, 0.0, 0.35));
	[1.0, 1.0, 1.0, light]
}

/// At Opacity 1 a black Smoke puff hides about a third of a white wall at its centre, fading to nothing at the rim.
fn puff(x: f32, y: f32) -> [f32; 4] {
	[1.0, 1.0, 1.0, blob(x, y, 1.0) * 0.3]
}

/// The ForceField's shield: a blue disc brightest at its rim; its alpha only marks the disc (scene::legacy's glow systems).
fn shield(x: f32, y: f32) -> [f32; 4] {
	let r = (x * x + y * y).sqrt();
	if r > 1.0 {
		return [0.0; 4];
	}
	let rim = 1.0 - fall(r, 0.95, 0.55);
	let light = 0.15 + 0.85 * rim * fall(r, 0.95, 1.0);
	[0.35 * light, 0.6 * light, light, 0.05]
}

/// The ForceField's swirls: a thin ring, brighter on two opposite sides so its spin shows.
fn swirl(x: f32, y: f32) -> [f32; 4] {
	let r = (x * x + y * y).sqrt();
	let ring = fall((r - 0.75).abs(), 0.0, 0.12);
	let sides = 0.4 + 0.6 * (x / r.max(1e-4)).abs();
	[1.0, 1.0, 1.0, ring * sides]
}

/// An Explosion's fireball: white at its middle through yellow and orange to a dark red rim.
fn fireball(x: f32, y: f32) -> [f32; 4] {
	let r = (x * x + y * y).sqrt();
	let heat = fall(r, 0.0, 0.9);
	[1.0, 0.25 + 0.75 * heat, heat * heat, blob(x, y, 0.7)]
}

/// An Explosion's shock wave: a ring with a soft inner edge.
fn shockwave(x: f32, y: f32) -> [f32; 4] {
	let r = (x * x + y * y).sqrt();
	[1.0, 1.0, 1.0, fall((r - 0.8).abs(), 0.0, 0.18)]
}

/// An Explosion's halo: a wide soft ring.
fn halo(x: f32, y: f32) -> [f32; 4] {
	let r = (x * x + y * y).sqrt();
	[1.0, 1.0, 1.0, fall((r - 0.6).abs(), 0.0, 0.4)]
}

/// Builds a mesh from vertices (position, normal, uv), turning each triangle to face the way its corners' normals do.
#[derive(Default)]
struct Builder {
	mesh: Mesh,
}

impl Builder {
	fn vertex(&mut self, position: Vec3, normal: Vec3, uv: Vec2) -> u32 {
		self.mesh.positions.push(position.into());
		self.mesh.normals.push(normal.normalize_or_zero().into());
		self.mesh.uvs.push(uv.into());
		self.mesh.positions.len() as u32 - 1
	}

	fn triangle(&mut self, a: u32, b: u32, c: u32) {
		let at = |index: u32| Vec3::from(self.mesh.positions[index as usize]);
		let facing = (at(b) - at(a)).cross(at(c) - at(a));
		if facing.length_squared() < 1e-12 {
			return;
		}
		let normal: Vec3 = [a, b, c].iter().map(|&index| Vec3::from(self.mesh.normals[index as usize])).sum();
		let corners = if facing.dot(normal) >= 0.0 { [a, b, c] } else { [a, c, b] };
		self.mesh.indices.extend_from_slice(&corners);
	}

	fn finish(mut self) -> Mesh {
		self.mesh.lods = std::iter::once(0..self.mesh.indices.len() as u32).collect();
		self.mesh
	}
}

/// How far the classic head's rims are rounded, of its height (r-object's own choice).
const HEAD_ROUNDING: f32 = 0.2;

/// The classic head: a cylinder a stud across and a stud tall standing on Y, its two rims rounded, smooth all round. Its uv wrap
/// the front half once round (u 0 on its right, +X, to 1 on its left, as a Front decal reads it) and its height top to bottom, so
/// a face drawn on it covers the front; the back half takes uv outside 0..1, where a decal's clamped image shows its edge.
fn head() -> Mesh {
	const SIDES: u32 = 32;
	const BEND: u32 = 6;
	let corner = 0.5 - HEAD_ROUNDING;
	// the profile from the bottom's middle to the top's: radius, height and the normal's outward and upward parts
	let mut profile = vec![(0.0, -0.5, 0.0, -1.0)];
	for (centre, from) in [(-corner, -std::f32::consts::FRAC_PI_2), (corner, 0.0)] {
		for step in 0..=BEND {
			let angle = from + step as f32 / BEND as f32 * std::f32::consts::FRAC_PI_2;
			profile.push((corner + HEAD_ROUNDING * angle.cos(), centre + HEAD_ROUNDING * angle.sin(), angle.cos(), angle.sin()));
		}
	}
	profile.push((0.0, 0.5, 0.0, 1.0));
	let mut builder = Builder::default();
	let rings: Vec<Vec<u32>> = profile
		.iter()
		.map(|&(radius, height, out, up)| {
			(0..=SIDES)
				.map(|side| {
					// round from the back through the right, the front (-Z) and the left back to the back
					let turn = -std::f32::consts::PI + std::f32::consts::TAU * side as f32 / SIDES as f32;
					let (sin, cos) = turn.sin_cos();
					let position = Vec3::new(-radius * sin, height, -radius * cos);
					let normal = Vec3::new(-out * sin, up, -out * cos);
					builder.vertex(position, normal, Vec2::new(0.5 + turn / std::f32::consts::PI, 0.5 - height))
				})
				.collect()
		})
		.collect();
	for pair in rings.windows(2) {
		for side in 0..SIDES as usize {
			let (a, b, c, d) = (pair[0][side], pair[0][side + 1], pair[1][side + 1], pair[1][side]);
			builder.triangle(a, b, c);
			builder.triangle(a, c, d);
		}
	}
	builder.finish()
}

/// A box's faces in the classic clothing template, (x, y, width, height) from its top-left, in the order Front, Back, Right (+X),
/// Left, Up, Down, as the docs' template draws them (create.roblox.com/docs/art/classic-clothing, Classic-Clothing-Templates.zip:
/// Template-Shirts-R15.png and Template-Pants-R15.png, [`TEMPLATE`] pixels). The torso's ("TORSO": UP, R, FRONT, L, BACK, DOWN).
const TORSO: [[f32; 4]; 6] = [[231.0, 74.0, 128.0, 128.0], [427.0, 74.0, 128.0, 128.0], [165.0, 74.0, 64.0, 128.0], [361.0, 74.0, 64.0, 128.0], [231.0, 8.0, 128.0, 64.0], [231.0, 204.0, 128.0, 64.0]];
/// The right arm's (a shirt's) or right leg's (a pants'): "RIGHT ARM" / "RIGHT LEG", L B R F in a row, U above F and D under it.
const RIGHT_LIMB: [[f32; 4]; 6] = [[217.0, 355.0, 64.0, 128.0], [85.0, 355.0, 64.0, 128.0], [151.0, 355.0, 64.0, 128.0], [19.0, 355.0, 64.0, 128.0], [217.0, 289.0, 64.0, 64.0], [217.0, 485.0, 64.0, 64.0]];
/// The left arm's or left leg's: "LEFT ARM" / "LEFT LEG", F L B R in a row, U above F and D under it.
const LEFT_LIMB: [[f32; 4]; 6] = [[308.0, 355.0, 64.0, 128.0], [440.0, 355.0, 64.0, 128.0], [506.0, 355.0, 64.0, 128.0], [374.0, 355.0, 64.0, 128.0], [308.0, 289.0, 64.0, 64.0], [308.0, 485.0, 64.0, 64.0]];
/// The template's size in pixels.
const TEMPLATE: Vec2 = Vec2::new(585.0, 559.0);

/// The texture an R6 body's colours and clothing are drawn into (render::composite), in the sheets' units.
const R6_ATLAS: Vec2 = Vec2::new(1024.0, 512.0);

/// An R6 limb's faces in the template.
fn template_faces(limb: usize) -> [[f32; 4]; 6] {
	match limb {
		0 => TORSO,
		1 | 3 => LEFT_LIMB,
		_ => RIGHT_LIMB,
	}
}

/// Where an R6 limb's faces lie in the texture, in the same order: right, front, left and back in a row, up over the front and down
/// under it, the torso and the arms in the upper half and the legs in the lower.
fn atlas_faces(limb: usize) -> [[f32; 4]; 6] {
	let (x, y) = [(0.0, 0.0), (384.0, 0.0), (640.0, 0.0), (0.0, 256.0), (256.0, 256.0)][limb];
	let front = if limb == 0 { 128.0 } else { 64.0 };
	[[x + 64.0, y + 64.0, front, 128.0], [x + 128.0 + front, y + 64.0, front, 128.0], [x, y + 64.0, 64.0, 128.0], [x + 64.0 + front, y + 64.0, 64.0, 128.0], [x + 64.0, y, front, 64.0], [x + 64.0, y + 192.0, front, 64.0]]
}

/// An R6 limb ([`R6_LIMBS`]'s order): a plain box of its size, each face's uv the rectangle of the texture it shows.
fn r6_limb(limb: usize) -> Mesh {
	let mut builder = Builder::default();
	// each face: its outward normal and the directions its image's right and down point, seen from outside
	let faces = [
		(Vec3::NEG_Z, Vec3::NEG_X, Vec3::NEG_Y),
		(Vec3::Z, Vec3::X, Vec3::NEG_Y),
		(Vec3::X, Vec3::NEG_Z, Vec3::NEG_Y),
		(Vec3::NEG_X, Vec3::Z, Vec3::NEG_Y),
		(Vec3::Y, Vec3::NEG_X, Vec3::NEG_Z),
		(Vec3::NEG_Y, Vec3::NEG_X, Vec3::Z),
	];
	for ((normal, right, down), [x, y, w, h]) in faces.into_iter().zip(atlas_faces(limb)) {
		let mut corner = |across: f32, along: f32| {
			let position = (normal + right * (across * 2.0 - 1.0) + down * (along * 2.0 - 1.0)) * 0.5 * R6_LIMBS[limb].1;
			builder.vertex(position, normal, Vec2::new(x + across * w, y + along * h) / R6_ATLAS)
		};
		let [a, b, c, d] = [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)];
		builder.triangle(a, b, c);
		builder.triangle(a, c, d);
	}
	builder.finish()
}

/// A sheet that places a limb's colour, a template or a T-shirt in an R6 body's texture: rectangles whose positions are in units of
/// [`R6_ATLAS`], y up, and whose uv is where in the image they read. `name` is the file's between "Composit" and ".mesh".
fn r6_sheet(name: &str) -> Option<Mesh> {
	let whole = [0.0, 0.0, TEMPLATE.x, TEMPLATE.y];
	let limbs = |limbs: &[usize]| limbs.iter().flat_map(|&limb| atlas_faces(limb).into_iter().zip(template_faces(limb))).collect::<Vec<_>>();
	let rectangles: Vec<([f32; 4], [f32; 4])> = match name {
		"torsobase" => limbs(&[0]),
		"leftarmbase" => limbs(&[1]),
		"rightarmbase" => limbs(&[2]),
		"leftlegbase" => limbs(&[3]),
		"rightlegbase" => limbs(&[4]),
		"pantstemplate" => limbs(&[0, 3, 4]),
		"shirttemplate" => limbs(&[0, 1, 2]),
		// "a square image" that will "display on the front torso of a blocky character" (the same page)
		"tshirt" => vec![(atlas_faces(0)[0], whole)],
		_ => return None,
	};
	let mut builder = Builder::default();
	for ([x, y, w, h], [u, v, across, down]) in rectangles {
		let mut corner = |right: f32, low: f32| builder.vertex(Vec3::new(x + right * w, R6_ATLAS.y - y - low * h, 0.0), Vec3::Z, Vec2::new(u + right * across, v + low * down) / TEMPLATE);
		let [a, b, c, d] = [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)];
		builder.triangle(a, b, c);
		builder.triangle(a, c, d);
	}
	Some(builder.finish())
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The mesh in the file that stands in for `path`, its v running down as an image's rows.
	fn mesh(path: &str) -> Mesh {
		let mut mesh = r_object_mesh::decode_mesh(&file(path).unwrap_or_else(|| panic!("no {path}"))).expect("a mesh");
		assert!(mesh.uv_v_flipped());
		mesh.uvs.iter_mut().for_each(|uv| uv[1] = 1.0 - uv[1]);
		mesh
	}

	/// Every triangle faces outward: its corners' winding (counter-clockwise seen from outside) agrees with its normals, and a
	/// closed shape's winding encloses a positive volume.
	fn closed_and_outward(mesh: &Mesh) -> f32 {
		let mut volume = 0.0;
		for triangle in mesh.indices.chunks_exact(3) {
			let [a, b, c] = [0, 1, 2].map(|corner| Vec3::from(mesh.positions[triangle[corner] as usize]));
			let normal: Vec3 = triangle.iter().map(|&index| Vec3::from(mesh.normals[index as usize])).sum();
			assert!((b - a).cross(c - a).dot(normal) > 0.0);
			volume += a.dot(b.cross(c)) / 6.0;
		}
		volume
	}

	/// The head is a rounded cylinder: less than the cylinder's volume, more than the sphere's. A face on its Front covers its front.
	#[test]
	fn the_head_is_a_rounded_cylinder_with_a_face_on_its_front() {
		let head = mesh("avatar/heads/head.mesh");
		let (min, max) = head.lod0_bounds().expect("bounds");
		for axis in 0..3 {
			assert!((max[axis] - min[axis] - HEAD_SIZE[axis]).abs() < 1e-4, "{min:?} {max:?}");
		}
		let volume = closed_and_outward(&head) / (HEAD_SIZE.x * HEAD_SIZE.y * HEAD_SIZE.z);
		assert!(volume < std::f32::consts::PI * 0.25 && volume > std::f32::consts::PI / 6.0, "{volume}");
		let uv_at = |direction: Vec3| {
			let far = |index: usize| (Vec3::from(head.positions[index]) / HEAD_SIZE - direction).length();
			head.uvs[(0..head.positions.len()).min_by(|&a, &b| far(a).total_cmp(&far(b))).expect("a vertex")]
		};
		assert!((uv_at(Vec3::new(0.0, 0.0, -0.5))[0] - 0.5).abs() < 1e-4);
		assert!(uv_at(Vec3::new(0.5, 0.0, 0.0))[0].abs() < 1e-4 && (uv_at(Vec3::new(-0.5, 0.0, 0.0))[0] - 1.0).abs() < 1e-4);
	}

	/// An R6 limb is a closed box of its size whose faces read rectangles of the texture no other face reads, and the sheets put
	/// each face's own part of the template there, the right way up.
	#[test]
	fn r6_limbs_read_their_own_faces_of_the_template() {
		let mut taken = vec![false; (R6_ATLAS.x * R6_ATLAS.y) as usize];
		for (limb, (name, size)) in R6_LIMBS.iter().enumerate() {
			let body = mesh(&format!("avatar/meshes/{name}.mesh"));
			assert!((closed_and_outward(&body) - size.x * size.y * size.z).abs() < 1e-4, "{name}");
			for [x, y, w, h] in atlas_faces(limb) {
				for pixel in (y as usize..(y + h) as usize).flat_map(|row| (x as usize..(x + w) as usize).map(move |column| row * R6_ATLAS.x as usize + column)) {
					assert!(!std::mem::replace(&mut taken[pixel], true), "{name}: a pixel two faces read");
				}
			}
			let sheet = mesh(if limb < 3 { "avatar/compositing/CompositShirtTemplate.mesh" } else { "avatar/compositing/CompositPantsTemplate.mesh" });
			for ([x, y, w, h], [u, v, across, down]) in atlas_faces(limb).into_iter().zip(template_faces(limb)) {
				assert_eq!((w, h), (across, down), "{name}: the template's pixels, unscaled");
				// (a corner two faces share reads another place of the template for each: the face's own is among them)
				let reads = |position: &[f32; 3], uv: &[f32; 2]| position[0] == x && position[1] == R6_ATLAS.y - y && (Vec2::from(*uv) - Vec2::new(u, v) / TEMPLATE).length() < 1e-4;
				assert!(sheet.positions.iter().zip(&sheet.uvs).any(|(position, uv)| reads(position, uv)), "{name}: the face at {x}, {y} reads the template at {u}, {v}");
			}
		}
		// the Front's top-left corner is the part's top right (+X), as it is seen from before it
		let torso = mesh("avatar/meshes/torso.mesh");
		let [x, y, _, _] = atlas_faces(0)[0];
		let corner = (0..torso.uvs.len()).find(|&index| (Vec2::from(torso.uvs[index]) - Vec2::new(x, y) / R6_ATLAS).length() < 1e-5 && torso.normals[index] == [0.0, 0.0, -1.0]);
		assert_eq!(torso.positions[corner.expect("the corner")], [1.0, 1.0, -0.5]);
	}

	/// Every image decodes as it was made, with its levels, the same every time; what r-object has no art for, it doesn't answer.
	#[test]
	fn every_image_is_a_file_that_decodes() {
		for name in ["particles/fire_main.dds", "particles/fire_sparks_main.dds", "particles/sparkles_main.dds", "particles/smoke_main.dds", "particles/forcefield_glow_main.dds", "particles/forcefield_vortex_main.dds", "particles/explosion01_core_main.dds", "particles/explosion01_shockwave_main.dds", "particles/explosion01_implosion_main.dds", "SurfacesDefault.png", "plastic/diffuse.dds", "plastic/normal.dds", "plastic/normaldetail.dds"] {
			let bytes = file(&format!("textures/{name}")).unwrap_or_else(|| panic!("no {name}"));
			assert_eq!(Some(&bytes), file(&format!("textures/{name}")).as_ref());
			assert!(r_object_image::decode(&bytes).unwrap_or_else(|error| panic!("{name}: {error}")).levels.len() > 1, "{name}: its levels");
		}
		let decoded = |name: &str| r_object_image::to_rgba8(&r_object_image::decode(&file(name).expect(name)).expect("an image"));
		assert_eq!(decoded("textures/noise.dds").levels[0], organic_noise::image().levels[0]);
		assert_eq!(decoded("textures/wangIndex.dds").levels[0], wang_index::image().levels[0]);
		assert_eq!(decoded("textures/plastic/normaldetail.dds").levels, plastic_grain::levels());
		let flame = decoded("textures/particles/fire_main.dds");
		let alpha = |x: u32, y: u32| flame.levels[0][((y * flame.width + x) * 4 + 3) as usize];
		assert!(alpha(SIDE / 2, SIDE / 2) > 240 && alpha(0, 0) == 0);
		assert!(file("textures/particles/nope.dds").is_none() && file("avatar/compositing/R15CompositTorsoBase.mesh").is_none());
	}
}
