// parity-page: doc-tests area=terrain
//! https://create.roblox.com/docs/reference/engine/classes/TerrainDetail and
//! https://create.roblox.com/docs/reference/engine/classes/Lighting (Creator Docs 998990ac).
//! Both properties identify black as non-metal and white as metal. Under the same light the metal
//! reflects more, in its own colour. At zero specular scale the mask has no effect.

use super::*;
use crate::render::docs_parts_tests::under_skybox;

type Pixel = [i32; 3];

// One eight-stud tile. Sample the centre of each quadrant, clear of the seam.
fn quadrants(pixels: &[Pixel]) -> [[Pixel; 2]; 2] {
	let centres = [SIDE / 4, 3 * SIDE / 4];
	centres.map(|y| centres.map(|x| pixels[y * SIDE + x]))
}

fn tile(studio: &Studio, property: &str, channel: usize, reverse: bool) -> (Scene, usize) {
	let colors = colors(studio);
	let black = [0, 0, 0, 255];
	let smooth = studio.flat("smooth.dds", black);
	let mask = if reverse {
		halves(studio, "reverse.dds", [255; 4], black)
	} else {
		halves(studio, "mask.dds", black, [255; 4])
	};

	// Locate the white column from the authored image as paint, independently of any reflection.
	let marks = topped(&[("ColorMap", mask.clone().into()), ("StudsPerTile", 8.0f32.into())], daylight);
	let [first, second] = quadrants(&top(studio, &marks, 8.0)).map(|row| row.map(hue));
	assert_eq!(first, second);
	let white = match first {
		["white", "black"] => 0,
		["black", "white"] => 1,
		_ => panic!("expected two stripes as paint: {first:?}"),
	};

	let cap = detail(0)
		.with_property("StudsPerTile", 8.0f32)
		.with_property("ColorMap", if channel == 0 { colors.red } else { colors.blue })
		.with_property("RoughnessMap", smooth.clone());
	let cap = match property {
		"MetalnessMap" => cap.with_property("MetalnessMap", mask),
		"MetalnessMapContent" => cap.with_property("MetalnessMapContent", content(&mask)),
		_ => unreachable!(),
	};
	// The sides keep the variant's green metal even where the top has a black texel.
	let material = variant("Plate", ROCK)
		.with_property("StudsPerTile", 8.0f32)
		.with_property("ColorMap", colors.green)
		.with_property("RoughnessMap", smooth)
		.with_property("MetalnessMap", colors.white.clone())
		.with_child(cap);
	let scene = place(&custom("Plate", ROCK, [255; 3]), &[], &[], vec![material], |environment| {
		environment.global_shadows = false;
		environment.clock_time = 12.0;
		under_skybox(environment, &colors.white);
	});
	(scene, white)
}

fn coloured(p: Pixel, channel: usize) -> bool {
	p[channel] > 60 && (0..3).filter(|&i| i != channel).all(|i| p[channel] > p[i] + 30)
}

#[track_caller]
fn reflection(plain: Pixel, metal: Pixel, channel: usize) {
	let low = plain.into_iter().min().unwrap();
	assert!(low > 4 && plain.into_iter().max().unwrap() - low <= 2, "white sky on non-metal: {plain:?}");
	assert!(
		coloured(metal, channel) && metal[channel] > 2 * plain[channel] && metal[1] + 4 < plain[1],
		"metal and non-metal: {metal:?}, {plain:?}"
	);
}

#[track_caller]
fn binary_mask(property: &str, channel: usize) {
	let studio = Studio::without_an_install(&format!("terrain-binary-{property}"));
	let green = studio.flat("green-sky.dds", [0, 255, 0, 255]);
	let columns = [false, true].map(|reverse| {
		let (mut scene, white) = tile(&studio, property, channel, reverse);
		for row in quadrants(&top(&studio, &scene, 8.0)) {
			reflection(row[1 - white], row[white], channel);
		}
		let side = MIDDLE + 12.0 * Vec3::Z;
		let pixels = shot(&studio, &scene, side + 200.0 * Vec3::Z, side, 2.0 * (4.0f32 / 200.0).atan().to_degrees());
		for p in quadrants(&pixels).into_iter().flatten() {
			assert!(coloured(p, 1), "the side still reflects green: {p:?}");
		}
		// A constant grey glint or painted stripe would survive a change of sky.
		under_skybox(&mut scene.environment, &green);
		for row in quadrants(&top(&studio, &scene, 8.0)) {
			let (plain, metal) = (row[1 - white], row[white]);
			assert!(plain[1] > plain[0].max(plain[2]) + 4, "non-metal reflects green: {plain:?}");
			assert!(metal[1] + 4 < plain[1] && metal[channel] < 30, "metal under a green sky: {metal:?}, {plain:?}");
		}
		white
	});
	assert_ne!(columns[0], columns[1], "reversing the mask must exchange the columns");
}

/// TerrainDetail.MetalnessMap: "For this reason, most pixels in a metalness map will be either pure black or pure white."
/// Only the white half of the two-tone image reflects red. Reverse the image on the same paint.
#[test]
fn the_binary_map_moves_the_red_reflection_only_on_top() {
	binary_mask("MetalnessMap", 0);
}

/// TerrainDetail.MetalnessMapContent: "For this reason, most pixels in a metalness map will be either pure black or pure white."
/// A Content image on blue paint, with a green metal side.
#[test]
fn the_binary_content_map_moves_the_blue_reflection_only_on_top() {
	binary_mask("MetalnessMapContent", 2);
}

#[track_caller]
fn recommended_sky(property: &str, channel: usize) {
	let studio = Studio::without_an_install(&format!("terrain-sky-{property}"));
	let (mut scene, white) = tile(&studio, property, channel, false);
	// place leaves both ambients and sun brightness at zero. Change only the two sky contributions.
	let mut draw = |diffuse, specular| {
		scene.environment.environment_diffuse_scale = diffuse;
		scene.environment.environment_specular_scale = specular;
		quadrants(&top(&studio, &scene, 8.0))
	};
	let both = draw(1.0, 1.0);
	let specular = draw(0.0, 1.0);
	let diffuse = draw(1.0, 0.0);
	let dark = draw(0.0, 0.0);
	assert!(dark.into_iter().flatten().flatten().all(|c| c < 6), "unlit tile: {dark:?}");
	let plain = 1 - white;
	for y in 0..2 {
		let [a, b] = diffuse[y];
		assert!(coloured(a, channel) && coloured(b, channel), "diffuse paint: {a:?}, {b:?}");
		assert!((0..3).all(|i| (a[i] - b[i]).abs() <= 2), "mask with specular off: {a:?}, {b:?}");
		reflection(specular[y][plain], specular[y][white], channel);
		let (paint, metal) = (both[y][plain], both[y][white]);
		assert!(
			coloured(paint, channel) && paint[channel] > specular[y][plain][channel] + 30,
			"diffuse contribution: {paint:?}"
		);
		assert!(paint[1] > diffuse[y][plain][1] + 4, "white reflection with diffuse light: {paint:?}");
		assert!(
			coloured(metal, channel) && metal[1] + 4 < paint[1],
			"metal keeps its own hue: {metal:?}, {paint:?}"
		);
	}
}

/// TerrainDetail.MetalnessMap: "For the most realistic reflections, setting EnvironmentSpecularScale and Lighting.EnvironmentDiffuseScale
/// to 1, and Lighting.Ambient and Lighting.OutdoorAmbient to (0,0,0) is recommended."
#[test]
fn the_recommended_sky_lights_and_reflects_on_the_mapped_top() {
	recommended_sky("MetalnessMap", 0);
}

/// TerrainDetail.MetalnessMapContent: "For the most realistic reflections, setting EnvironmentSpecularScale and Lighting.EnvironmentDiffuseScale
/// to 1, and Lighting.Ambient and Lighting.OutdoorAmbient to (0,0,0) is recommended."
#[test]
fn the_recommended_sky_lights_and_reflects_on_the_content_mapped_top() {
	recommended_sky("MetalnessMapContent", 2);
}
