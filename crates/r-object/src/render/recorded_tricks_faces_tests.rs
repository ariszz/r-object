// parity-page: doc-tests area=surfaces
//! The face on an R6 character's Head against an unmodified Studio in Edit mode (studio-public-api, Studio 0.751.0.7511587,
//! graphics quality level 21, middle 640 x 360 of a 644 x 404 view, two takes in separate sessions, alike to the pixel). The board's files
//! tools/board/places/no-face-tag.rbxlx and -2.rbxlx (rigs of our own, written by a script, no scripts in them), loaded as
//! they are. Each test compares the recorded colours with an install. On every machine it also counts dark pixels, every channel below 60, over each
//! rig's head front: the face's eyes and mouth are the only dark there. The files name rbxasset://textures/face.png and
//! rbxasset://avatar/heads/headA.mesh, which only an install holds: the renderer's Studio holds stand-ins of our own in their
//! place (a dark face on a clear image, a 1.2-stud box mesh), so the tests decide whether a face shows on any machine.

use std::path::Path;

use super::docs_light_tests::Views;
use super::recorded_scenes::Shot;
use super::*;

const SIZE: (u32, u32) = (640, 360);
/// tricks.py `head-mesh-no-face-tag`: eye, target and vertical field of view.
const EYE: Vec3 = Vec3::new(0.0, 3.6, -13.0);
const TARGET: Vec3 = Vec3::new(0.0, 3.2, 0.0);
const FOV: f32 = 45.0;

// The board widens the 45-degree frame to Studio's full view. The recorded frame starts at (2, 22) in it.
const VIEW: (u32, u32) = (644, 404);
const VIEW_FOV: f32 = 49.861_748;
static TAGGED: Shot = Shot::installed_at("board/no-face-tag.rbxlx", EYE.to_array(), TARGET.to_array(), VIEW_FOV, VIEW, 21);
static VARIANTS: Shot = Shot::installed_at("board/no-face-tag-2.rbxlx", EYE.to_array(), TARGET.to_array(), VIEW_FOV, VIEW, 21);

// Means of 4x4 pixels where the eyes and mouth would show on the tagged head, identical in both recordings.
const TAGGED_FACE: [([usize; 2], [f32; 3]); 4] = [
	([456, 144], [151.8125, 72.25, 75.125]),
	([463, 144], [153.625, 73.6875, 76.3125]),
	([457, 162], [152.5, 74.5, 77.75]),
	([466, 162], [152.0625, 75.1875, 77.875]),
];

/// Our stand-ins for the files the place files name: a 64 x 64 image, clear but for two dark eyes and a mouth, and a box
/// mesh 1.2 studs a side, each side wound both ways (a mesh file of version 1.01: three vertices a triangle, each its position,
/// normal and UV).
fn stand_ins() -> Vec<(&'static str, Vec<u8>)> {
	let mut face = vec![0u8; 64 * 64 * 4];
	for (x0, y0, x1, y1) in [(20, 18, 26, 30), (38, 18, 44, 30), (18, 42, 46, 48)] {
		for y in y0..y1 {
			for x in x0..x1 {
				face[(y * 64 + x) * 4 + 3] = 255;
			}
		}
	}
	let png = crate::output::encode_png(64, 64, &face, false).unwrap();
	let mut triangles = Vec::new();
	for axis in 0..3 {
		for sign in [-1.0f32, 1.0] {
			let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
			let corner = |a: f32, b: f32| {
				let mut point = [0.0f32; 3];
				(point[axis], point[u], point[v]) = (0.6 * sign, 0.6 * a, 0.6 * b);
				let mut normal = [0.0f32; 3];
				normal[axis] = sign;
				format!("[{},{},{}][{},{},{}][{},{},0]", point[0], point[1], point[2], normal[0], normal[1], normal[2], (a + 1.0) / 2.0, (1.0 - b) / 2.0)
			};
			let (a, b, c, d) = (corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0));
			// both windings, so whichever way the renderer culls, the side facing out is drawn
			triangles.push(format!("{a}{b}{c}{a}{c}{d}{a}{c}{b}{a}{d}{c}"));
		}
	}
	let mesh = format!("version 1.01\n24\n{}\n", triangles.concat());
	vec![("textures/face.png", png), ("avatar/heads/headA.mesh", mesh.into_bytes())]
}

/// The dark pixels over the head fronts of the rigs standing at x = -4, 0 and 4, in that place file as r-object draws it.
fn dark_on_heads(file: &str) -> [usize; 3] {
	let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/board/places").join(file);
	let scene = crate::scene::extract::extract(&crate::scene::load::read_file(&path).expect("the place file"));
	let camera = CameraSpec::LookAt { eye: EYE.to_array(), target: TARGET.to_array(), fov: FOV };
	let request = ViewRequest { width: SIZE.0, height: SIZE.1, camera, ..Default::default() };
	let (images, _) = Views::with_studio(&stand_ins()).renderer.render(&scene, &[request]).expect("a render");
	let rgba = &images[0].rgba;
	let (width, height) = (SIZE.0 as f32, SIZE.1 as f32);
	let ahead = (TARGET - EYE).normalize();
	let right = ahead.cross(Vec3::Y).normalize();
	let up = right.cross(ahead);
	let pixel = |point: Vec3| {
		let offset = point - EYE;
		let scale = height / 2.0 / (FOV.to_radians() / 2.0).tan() / offset.dot(ahead);
		(width / 2.0 + scale * offset.dot(right), height / 2.0 - scale * offset.dot(up))
	};
	[-4.0f32, 0.0, 4.0].map(|x| {
		let (a, b) = (pixel(Vec3::new(x + 0.5, 4.85, -0.6)), pixel(Vec3::new(x - 0.5, 4.15, -0.6)));
		let (columns, rows) = (a.0.min(b.0) as usize..a.0.max(b.0) as usize, a.1.min(b.1) as usize..a.1.max(b.1) as usize);
		rows.flat_map(|row| columns.clone().map(move |column| (row, column)))
			.filter(|&(row, column)| (0..3).all(|channel| rgba[(row * SIZE.0 as usize + column) * 4 + channel] < 60))
			.count()
	})
}

/// Decides "An R6 Head whose FileMesh is tagged NoFace". A Humanoid's R6 Head whose SpecialMesh is a FileMesh carrying the
/// CollectionService tag NoFace shows no face: 0 dark pixels of 850 over its front in Studio, where the untagged rig beside it
/// shows 53 and the tagged one without a Humanoid 44 (r-object drew 44 on all three). Recording:
/// obj-tricks/studio-edit-tricks/2026-12-21-001541-0cf2fb, scene tricks/head-mesh-no-face-tag, key c451e7a92618dc5ffc661977
/// (take 1 and session 2026-12-21-001730-de00bf alike). Points: both eyes and both sides of the mouth on the tagged head.
/// Needs Roblox's default sky from an install.
#[test]
fn recorded_an_r6_head_whose_file_mesh_is_tagged_no_face() {
	let [tagged, untagged, no_humanoid] = dark_on_heads("no-face-tag.rbxlx");
	assert!(tagged <= 2, "the tagged head with a Humanoid: {tagged} dark pixels, none expected");
	assert!(untagged >= 20 && no_humanoid >= 20, "the untagged head {untagged}, the tagged one without a Humanoid {no_humanoid}: a face expected on both");
	TAGGED.shows(&TAGGED_FACE);
}

/// Decides "NoFace on an R6 Head hides a Decal of any name and a Texture". Under the tag a Decal named logo and a Texture show
/// nothing (0 dark pixels each in Studio), and a MeshType Head mesh under the tag shows the face (40). Recording:
/// obj-tricks/studio-edit-tricks/2026-12-21-001933-81713a, scene tricks/head-mesh-no-face-tag-2, key 68d56a03727bffb5944092b8
/// (take 1 and session 2026-12-21-002124-531118 alike). Points: both eyes and both sides of the mouth on each of the
/// logo and Texture heads. Needs Roblox's default sky from an install.
#[test]
fn recorded_no_face_hides_a_decal_of_any_name_and_a_texture() {
	let [logo, texture, built_in] = dark_on_heads("no-face-tag-2.rbxlx");
	assert!(logo <= 2 && texture <= 2, "under the tag: a Decal named logo {logo}, a Texture {texture} dark pixels, none expected");
	assert!(built_in >= 20, "a tagged MeshType Head: {built_in} dark pixels, a face expected");
	VARIANTS.shows(&[
		TAGGED_FACE[0], TAGGED_FACE[1], TAGGED_FACE[2], TAGGED_FACE[3],
		([319, 144], [151.8125, 72.375, 75.1875]),
		([325, 144], [164.4375, 79.125, 80.3125]),
		([318, 162], [152.1875, 74.5, 77.75]),
		([326, 162], [152.0625, 74.75, 77.75]),
	]);
}
