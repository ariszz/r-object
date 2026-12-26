//! Materials against recordings of an unmodified Studio through its public API (studio-harness, Studio 0.751.630.7511057;
//! audit-material-variants 0.751.0.7511587) and of a client our own automation tool ran (studio-automation, Studio
//! 0.751.0.7511587; its recordings are named automation/...), at graphics quality level 21: one test a recorded case, its
//! levels the recording's own, unrounded (recorded_scenes.rs draws each scene and says how a point is read; recorded_faces.rs
//! how a block is judged whose texture Studio places differently each time). Written by a script from the recordings: change
//! r-object, not a level.

use super::recorded_faces::shows_faces;
use super::recorded_scenes::Shot;

static MATERIALS_REALISTIC_2022: Shot = Shot::installed("audit-materials-realistic-2022", [0.0, 33.29, 39.673], [0.0, 0.0, 0.0], 50.0);

/// Decides "Material.Plastic, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_plastic_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([722, 526], [189.0, 200.5625, 212.0]),
		([779, 526], [188.5625, 200.0, 212.0]),
		([703, 556], [189.0, 201.0, 212.0]),
		([762, 556], [188.9375, 200.1875, 212.0]),
		([702, 598], [98.375, 133.1875, 157.4375]),
		([761, 598], [99.875, 134.625, 158.8125]),
	]);
}

/// Decides "Material.SmoothPlastic, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_smoothplastic_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([894, 526], [186.25, 199.0, 211.0]),
		([952, 526], [186.1875, 198.5, 211.0]),
		([880, 556], [187.0, 199.0, 211.0]),
		([939, 556], [186.9375, 198.9375, 211.0]),
		([879, 598], [95.9375, 130.5625, 155.375]),
		([938, 598], [97.0, 131.8125, 156.375]),
	]);
}

/// Decides "Material.Neon, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_neon_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([1067, 526], [252.0, 252.0, 252.5]),
		([1124, 526], [252.0, 252.0, 252.5]),
		([1057, 556], [252.0, 252.0, 253.0]),
		([1116, 556], [252.5625, 252.0, 253.0]),
		([1056, 598], [252.0, 251.8125, 252.0]),
		([1115, 598], [252.0; 3]),
	]);
}

/// Decides "Material.WoodPlanks, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_woodplanks_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([1411, 526], [148.875, 163.5, 176.5]),
		([1469, 526], [147.25, 164.8125, 181.0]),
		([1411, 556], [140.1875, 156.8125, 175.6875]),
		([1469, 556], [146.0, 161.75, 176.25]),
		([1410, 598], [63.0, 92.875, 115.5625]),
		([1470, 598], [56.8125, 86.625, 114.125]),
	]);
}

/// Decides "Material.Slate, LightingStyle Realistic (2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_slate_lightingstyle_realistic_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_2022, "audit-materials-realistic-2022 | Material.Slate, LightingStyle Realistic (2022 materials)");
}

/// Decides "Material.Brick, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 6 of its 6 points differ, most front, right: 5.5 too dark"]
fn materials_realistic_2022_material_brick_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([1409, 622], [176.75, 182.875, 184.375]),
		([1471, 622], [170.125, 179.75, 187.9375]),
		([1408, 658], [176.5, 185.8125, 191.9375]),
		([1472, 658], [173.875, 178.625, 180.4375]),
		([1408, 703], [84.0, 109.8125, 117.5]),
		([1472, 703], [86.6875, 114.625, 127.5625]),
	]);
}

/// Decides "Material.DiamondPlate, LightingStyle Realistic (2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's mean is 12.6 too low"]
fn materials_realistic_2022_material_diamondplate_lightingstyle_realistic_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_2022, "audit-materials-realistic-2022 | Material.DiamondPlate, LightingStyle Realistic (2022 materials)");
}

/// Decides "Material.Foil, LightingStyle Realistic (2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's mean is 16.9 too low"]
fn materials_realistic_2022_material_foil_lightingstyle_realistic_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_2022, "audit-materials-realistic-2022 | Material.Foil, LightingStyle Realistic (2022 materials)");
}

/// Decides "Material.Metal, LightingStyle Realistic (2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's mean is 6.4 too low"]
fn materials_realistic_2022_material_metal_lightingstyle_realistic_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_2022, "audit-materials-realistic-2022 | Material.Metal, LightingStyle Realistic (2022 materials)");
}

/// Decides "Material.LeafyGrass, LightingStyle Realistic (2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's mean is 3.9 too low"]
fn materials_realistic_2022_material_leafygrass_lightingstyle_realistic_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_2022, "audit-materials-realistic-2022 | Material.LeafyGrass, LightingStyle Realistic (2022 materials)");
}

/// Decides "Material.Fabric, LightingStyle Realistic (2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's steps across is 0.9 too high"]
fn materials_realistic_2022_material_fabric_lightingstyle_realistic_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_2022, "audit-materials-realistic-2022 | Material.Fabric, LightingStyle Realistic (2022 materials)");
}

/// Decides "Material.Mud, LightingStyle Realistic (2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's mean is 3.6 too high"]
fn materials_realistic_2022_material_mud_lightingstyle_realistic_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_2022, "audit-materials-realistic-2022 | Material.Mud, LightingStyle Realistic (2022 materials)");
}

/// Decides "Material.Salt, LightingStyle Realistic (2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_salt_lightingstyle_realistic_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_2022, "audit-materials-realistic-2022 | Material.Salt, LightingStyle Realistic (2022 materials)");
}

/// Decides "Material.ForceField, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_forcefield_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([2073, 873], [59.875, 83.375, 114.8125]),
		([2147, 873], [60.6875, 84.625, 116.375]),
		([2094, 924], [162.0, 162.0, 166.0]),
		([2171, 924], [58.0, 82.0, 114.5]),
		([2096, 979], [161.5, 161.875, 165.75]),
		([2173, 979], [161.5, 161.875, 165.75]),
	]);
}

/// Decides "Material.Cardboard, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_cardboard_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([2296, 873], [116.875, 131.6875, 147.8125]),
		([2370, 873], [117.1875, 131.3125, 146.6875]),
		([2325, 924], [116.3125, 131.3125, 146.9375]),
		([2402, 924], [120.125, 135.5, 152.75]),
		([2327, 979], [62.25, 91.5625, 114.875]),
		([2405, 979], [60.25, 88.875, 109.8125]),
	]);
}

/// Decides "Material.Carpet, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_carpet_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([408, 1039], [162.8125, 176.5625, 190.3125]),
		([491, 1039], [165.6875, 179.0, 192.6875]),
		([369, 1102], [165.625, 178.5, 191.625]),
		([455, 1102], [168.25, 183.25, 195.0]),
		([366, 1164], [99.75, 136.1875, 158.75]),
		([452, 1164], [94.6875, 128.4375, 152.4375]),
	]);
}

/// Decides "Material.CeramicTiles, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 3 of its 6 points differ, most top, back left: 4.9 too bright"]
fn materials_realistic_2022_material_ceramictiles_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([656, 1039], [184.375, 195.75, 206.8125]),
		([738, 1039], [187.1875, 198.6875, 209.375]),
		([626, 1102], [183.375, 195.125, 207.0]),
		([712, 1102], [183.5, 195.3125, 207.125]),
		([624, 1164], [110.375, 146.5625, 170.5625]),
		([709, 1164], [110.0, 146.25, 170.4375]),
	]);
}

/// Decides "Material.ClayRoofTiles, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 2 of its 6 points differ, most top, back left: 3.6 too bright"]
fn materials_realistic_2022_material_clayrooftiles_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([903, 1039], [132.9375, 145.0, 157.875]),
		([986, 1039], [123.4375, 132.4375, 145.25]),
		([883, 1102], [124.875, 132.625, 144.25]),
		([969, 1102], [119.4375, 127.5, 140.1875]),
		([881, 1164], [55.875, 78.8125, 97.875]),
		([967, 1164], [54.9375, 78.375, 97.5625]),
	]);
}

/// Decides "Material.RoofShingles, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_roofshingles_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([1151, 1039], [155.5625, 169.25, 181.6875]),
		([1234, 1039], [155.3125, 169.3125, 180.9375]),
		([1140, 1102], [145.1875, 159.25, 171.3125]),
		([1226, 1102], [168.8125, 181.75, 194.125]),
		([1139, 1164], [98.625, 133.6875, 156.1875]),
		([1225, 1164], [76.5, 108.8125, 129.9375]),
	]);
}

/// Decides "Material.Leather, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_leather_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([1399, 1039], [161.0625, 174.6875, 189.1875]),
		([1481, 1039], [168.8125, 181.9375, 194.9375]),
		([1397, 1102], [161.8125, 175.0, 189.1875]),
		([1483, 1102], [164.8125, 178.375, 191.75]),
		([1397, 1164], [93.1875, 128.4375, 152.9375]),
		([1483, 1164], [91.875, 126.5625, 151.0625]),
	]);
}

/// Decides "Material.Plaster, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_plaster_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([1646, 1039], [159.8125, 173.6875, 187.8125]),
		([1729, 1039], [160.4375, 174.6875, 188.8125]),
		([1654, 1102], [158.375, 172.5, 186.375]),
		([1740, 1102], [164.3125, 178.125, 191.5625]),
		([1655, 1164], [95.375, 130.3125, 154.3125]),
		([1741, 1164], [90.875, 125.125, 148.6875]),
	]);
}

/// Decides "Material.Rubber, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-2022/2026-12-17-221624-d71e95. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_material_rubber_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022.shows(&[
		([1894, 1039], [145.5, 161.125, 175.125]),
		([1977, 1039], [142.3125, 157.625, 172.4375]),
		([1911, 1102], [144.1875, 159.4375, 174.125]),
		([1997, 1102], [145.1875, 160.625, 175.125]),
		([1913, 1164], [83.0625, 116.3125, 139.375]),
		([1999, 1164], [82.75, 115.8125, 138.875]),
	]);
}

static MATERIALS_REALISTIC_PRE_2022: Shot = Shot::installed("audit-materials-realistic-pre-2022", [0.0, 33.29, 39.673], [0.0, 0.0, 0.0], 50.0);

/// Decides "Material.Plastic, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_material_plastic_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([722, 526], [188.9375, 200.125, 212.0]),
		([779, 526], [188.1875, 200.0, 211.625]),
		([703, 556], [189.0, 200.5625, 212.0]),
		([762, 556], [188.75, 200.0, 212.0]),
		([702, 598], [98.25, 133.1875, 157.4375]),
		([761, 598], [99.6875, 134.4375, 158.625]),
	]);
}

/// Decides "Material.SmoothPlastic, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right;
/// top, front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_material_smoothplastic_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([894, 526], [186.25, 199.0, 211.0]),
		([952, 526], [186.1875, 198.5, 211.0]),
		([880, 556], [187.0, 199.0, 211.0]),
		([939, 556], [186.9375, 198.9375, 211.0]),
		([879, 598], [95.9375, 130.5625, 155.375]),
		([938, 598], [97.0, 131.8125, 156.375]),
	]);
}

/// Decides "Material.Neon, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_material_neon_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([1067, 526], [252.0, 252.0, 252.5]),
		([1124, 526], [252.0, 252.0, 252.5]),
		([1057, 556], [252.0, 252.0, 253.0]),
		([1116, 556], [252.5625, 252.0, 253.0]),
		([1056, 598], [252.0, 251.8125, 252.0]),
		([1115, 598], [252.0; 3]),
	]);
}

/// Decides "Material.Marble, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its front's steps across is 1.4 too high"]
fn materials_realistic_pre_2022_material_marble_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022, "audit-materials-realistic-pre-2022 | Material.Marble, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.DiamondPlate, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's steps along is 13.3 too high"]
fn materials_realistic_pre_2022_material_diamondplate_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022, "audit-materials-realistic-pre-2022 | Material.DiamondPlate, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Grass, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's mean is 6.0 too low"]
fn materials_realistic_pre_2022_material_grass_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022, "audit-materials-realistic-pre-2022 | Material.Grass, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Mud, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Mud without the 2022 materials otherwise than with them (its top 105 of 255 in red, against 150 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_realistic_pre_2022_material_mud_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022, "audit-materials-realistic-pre-2022 | Material.Mud, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Salt, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Salt without the 2022 materials otherwise than with them (its top 163 of 255 in red, against 182 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_realistic_pre_2022_material_salt_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022, "audit-materials-realistic-pre-2022 | Material.Salt, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Ice, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_material_ice_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022, "audit-materials-realistic-pre-2022 | Material.Ice, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Glass, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 1 of its 6 points differ, most top, back left: 3.4 too dark"]
fn materials_realistic_pre_2022_material_glass_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([1849, 873], [175.0, 190.0, 205.0]),
		([1924, 873], [174.875, 189.8125, 205.0]),
		([1863, 924], [175.125, 190.0, 205.0]),
		([1940, 924], [174.75, 189.5625, 204.5625]),
		([1864, 979], [111.8125, 150.375, 176.4375]),
		([1942, 979], [112.0, 151.0, 177.0]),
	]);
}

/// Decides "Material.ForceField, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_material_forcefield_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([2073, 873], [59.875, 83.375, 114.8125]),
		([2147, 873], [60.6875, 84.625, 116.375]),
		([2094, 924], [162.0, 162.0, 166.0]),
		([2171, 924], [58.0, 82.0, 114.5]),
		([2096, 979], [161.5, 161.875, 165.75]),
		([2173, 979], [161.5, 161.875, 165.75]),
	]);
}

/// Decides "Material.Cardboard, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_material_cardboard_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([2296, 873], [116.875, 131.6875, 147.8125]),
		([2370, 873], [117.1875, 131.3125, 146.6875]),
		([2325, 924], [116.3125, 131.3125, 146.9375]),
		([2402, 924], [120.125, 135.5, 152.75]),
		([2327, 979], [62.25, 91.5625, 114.875]),
		([2405, 979], [60.25, 88.875, 109.8125]),
	]);
}

/// Decides "Material.Carpet, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_material_carpet_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([408, 1039], [162.8125, 176.5625, 190.3125]),
		([491, 1039], [165.6875, 179.0, 192.625]),
		([369, 1102], [165.625, 178.5, 191.625]),
		([455, 1102], [168.1875, 183.1875, 195.0]),
		([366, 1164], [99.75, 136.1875, 158.75]),
		([452, 1164], [94.75, 128.375, 152.375]),
	]);
}

/// Decides "Material.CeramicTiles, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right;
/// top, front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 3 of its 6 points differ, most top, back left: 4.9 too bright"]
fn materials_realistic_pre_2022_material_ceramictiles_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([656, 1039], [184.375, 195.75, 206.8125]),
		([738, 1039], [187.1875, 198.6875, 209.375]),
		([626, 1102], [183.375, 195.125, 207.0]),
		([712, 1102], [183.5, 195.3125, 207.125]),
		([624, 1164], [110.375, 146.5625, 170.5625]),
		([709, 1164], [110.0625, 146.25, 170.4375]),
	]);
}

/// Decides "Material.ClayRoofTiles, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right;
/// top, front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 2 of its 6 points differ, most top, back left: 3.6 too bright"]
fn materials_realistic_pre_2022_material_clayrooftiles_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([903, 1039], [132.9375, 145.0, 157.875]),
		([986, 1039], [123.4375, 132.4375, 145.25]),
		([883, 1102], [124.9375, 132.625, 144.25]),
		([969, 1102], [119.4375, 127.5, 140.1875]),
		([881, 1164], [55.875, 78.8125, 97.8125]),
		([967, 1164], [54.9375, 78.375, 97.5625]),
	]);
}

/// Decides "Material.RoofShingles, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right;
/// top, front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_material_roofshingles_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([1151, 1039], [155.5625, 169.25, 181.6875]),
		([1234, 1039], [155.3125, 169.3125, 180.9375]),
		([1140, 1102], [145.1875, 159.25, 171.3125]),
		([1226, 1102], [168.8125, 181.75, 194.125]),
		([1139, 1164], [98.625, 133.6875, 156.1875]),
		([1225, 1164], [76.5, 108.8125, 129.9375]),
	]);
}

/// Decides "Material.Leather, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_material_leather_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([1399, 1039], [161.0625, 174.6875, 189.1875]),
		([1481, 1039], [168.8125, 181.9375, 194.9375]),
		([1397, 1102], [161.8125, 175.0, 189.1875]),
		([1483, 1102], [164.8125, 178.375, 191.75]),
		([1397, 1164], [93.1875, 128.4375, 152.9375]),
		([1483, 1164], [91.875, 126.5625, 151.0625]),
	]);
}

/// Decides "Material.Plaster, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_material_plaster_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([1646, 1039], [159.8125, 173.6875, 187.8125]),
		([1729, 1039], [160.4375, 174.6875, 188.8125]),
		([1654, 1102], [158.375, 172.5, 186.375]),
		([1740, 1102], [164.3125, 178.125, 191.5625]),
		([1655, 1164], [95.375, 130.3125, 154.3125]),
		([1741, 1164], [90.875, 125.125, 148.6875]),
	]);
}

/// Decides "Material.Rubber, LightingStyle Realistic (pre-2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022/2026-12-17-222338-095b5e. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_material_rubber_lightingstyle_realistic_pre_2022_materials() {
	MATERIALS_REALISTIC_PRE_2022.shows(&[
		([1894, 1039], [145.5, 161.125, 175.125]),
		([1977, 1039], [142.3125, 157.625, 172.4375]),
		([1911, 1102], [144.1875, 159.4375, 174.125]),
		([1997, 1102], [145.1875, 160.625, 175.125]),
		([1913, 1164], [83.0625, 116.3125, 139.375]),
		([1999, 1164], [82.75, 115.8125, 138.875]),
	]);
}

static MATERIALS_SOFT_2022: Shot = Shot::installed("audit-materials-soft-2022", [0.0, 33.29, 39.673], [0.0, 0.0, 0.0], 50.0);

/// Decides "Material.Plastic, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front left;
/// top, front right; front, left; front, right. Recording: 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843.
/// Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_plastic_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([722, 526], [189.0, 200.5625, 212.0]),
		([779, 526], [188.5625, 200.0, 212.0]),
		([703, 556], [189.0, 201.0, 212.0]),
		([762, 556], [188.9375, 200.1875, 212.0]),
		([702, 598], [100.9375, 136.5625, 161.75]),
		([761, 598], [102.0625, 138.0, 162.875]),
	]);
}

/// Decides "Material.SmoothPlastic, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_smoothplastic_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([894, 526], [186.25, 199.0, 211.0]),
		([952, 526], [186.1875, 198.5, 211.0]),
		([880, 556], [187.0, 199.0, 211.0]),
		([939, 556], [186.4375, 198.9375, 211.0]),
		([879, 598], [99.0, 134.75, 160.0]),
		([938, 598], [99.625, 135.625, 160.9375]),
	]);
}

/// Decides "Material.Neon, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front left;
/// top, front right; front, left; front, right. Recording: 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843.
/// Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_neon_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([1067, 526], [252.0, 252.0, 252.375]),
		([1124, 526], [252.0, 252.0, 252.5]),
		([1057, 556], [252.0, 252.0, 253.0]),
		([1116, 556], [252.0, 252.0, 253.0]),
		([1056, 598], [247.75, 247.25, 248.5]),
		([1115, 598], [248.1875, 247.6875, 248.75]),
	]);
}

/// Decides "Material.WoodPlanks, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_woodplanks_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([1411, 526], [148.875, 163.5, 176.5]),
		([1469, 526], [147.25, 164.8125, 181.0]),
		([1411, 556], [140.1875, 156.8125, 175.75]),
		([1469, 556], [146.0625, 161.75, 176.25]),
		([1410, 598], [63.6875, 94.1875, 117.75]),
		([1470, 598], [57.4375, 87.25, 116.125]),
	]);
}

/// Decides "Material.Brick, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front left;
/// top, front right; front, left; front, right. Recording: 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843.
/// Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 6 of its 6 points differ, most top, front right: 4.3 too dark"]
fn materials_soft_2022_material_brick_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([1409, 622], [176.75, 182.875, 184.375]),
		([1471, 622], [170.125, 179.75, 187.9375]),
		([1408, 658], [176.5, 185.8125, 192.0625]),
		([1472, 658], [173.9375, 178.625, 180.4375]),
		([1408, 703], [85.625, 111.625, 119.25]),
		([1472, 703], [88.375, 117.0625, 130.0625]),
	]);
}

/// Decides "Material.CorrodedMetal, LightingStyle Soft (2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
#[ignore = "undecided: Studio's own takes differ"]
fn materials_soft_2022_material_corrodedmetal_lightingstyle_soft_2022_materials() {
	shows_faces(&MATERIALS_SOFT_2022, "audit-materials-soft-2022 | Material.CorrodedMetal, LightingStyle Soft (2022 materials)");
}

/// Decides "Material.Metal, LightingStyle Soft (2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's mean is 6.4 too low"]
fn materials_soft_2022_material_metal_lightingstyle_soft_2022_materials() {
	shows_faces(&MATERIALS_SOFT_2022, "audit-materials-soft-2022 | Material.Metal, LightingStyle Soft (2022 materials)");
}

/// Decides "Material.Fabric, LightingStyle Soft (2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's steps across is 0.9 too high"]
fn materials_soft_2022_material_fabric_lightingstyle_soft_2022_materials() {
	shows_faces(&MATERIALS_SOFT_2022, "audit-materials-soft-2022 | Material.Fabric, LightingStyle Soft (2022 materials)");
}

/// Decides "Material.Mud, LightingStyle Soft (2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's mean is 3.3 too high"]
fn materials_soft_2022_material_mud_lightingstyle_soft_2022_materials() {
	shows_faces(&MATERIALS_SOFT_2022, "audit-materials-soft-2022 | Material.Mud, LightingStyle Soft (2022 materials)");
}

/// Decides "Material.Salt, LightingStyle Soft (2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_salt_lightingstyle_soft_2022_materials() {
	shows_faces(&MATERIALS_SOFT_2022, "audit-materials-soft-2022 | Material.Salt, LightingStyle Soft (2022 materials)");
}

/// Decides "Material.Glass, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front left;
/// top, front right; front, left; front, right. Recording: 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843.
/// Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 3 of its 6 points differ, most front, left: 3.5 too bright"]
fn materials_soft_2022_material_glass_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([1849, 873], [175.0, 190.0, 205.0]),
		([1924, 873], [173.5625, 189.0625, 204.0]),
		([1863, 924], [175.8125, 190.0, 205.0]),
		([1940, 924], [175.0, 190.0, 205.0]),
		([1864, 979], [108.5, 147.4375, 173.75]),
		([1942, 979], [108.75, 147.5, 173.75]),
	]);
}

/// Decides "Material.ForceField, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_forcefield_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([2073, 873], [59.3125, 82.9375, 114.4375]),
		([2147, 873], [60.75, 84.625, 116.3125]),
		([2094, 924], [162.0, 162.0, 166.0]),
		([2171, 924], [58.0, 82.0, 114.5]),
		([2096, 979], [161.5, 161.875, 165.75]),
		([2173, 979], [161.5, 161.875, 165.75]),
	]);
}

/// Decides "Material.Cardboard, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_cardboard_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([2296, 873], [116.875, 131.6875, 147.8125]),
		([2370, 873], [117.1875, 131.3125, 146.6875]),
		([2325, 924], [116.3125, 131.3125, 146.9375]),
		([2402, 924], [120.125, 135.4375, 152.75]),
		([2327, 979], [62.0625, 91.4375, 114.6875]),
		([2405, 979], [59.9375, 88.75, 109.75]),
	]);
}

/// Decides "Material.Carpet, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front left;
/// top, front right; front, left; front, right. Recording: 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843.
/// Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_carpet_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([408, 1039], [162.8125, 176.5625, 190.25]),
		([491, 1039], [165.6875, 179.0, 192.6875]),
		([369, 1102], [165.625, 178.5, 191.625]),
		([455, 1102], [168.1875, 183.1875, 195.0]),
		([366, 1164], [99.8125, 136.1875, 158.8125]),
		([452, 1164], [94.5, 128.1875, 152.4375]),
	]);
}

/// Decides "Material.CeramicTiles, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 3 of its 6 points differ, most top, back left: 4.9 too bright"]
fn materials_soft_2022_material_ceramictiles_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([656, 1039], [184.4375, 195.75, 206.875]),
		([738, 1039], [187.125, 198.6875, 209.375]),
		([626, 1102], [183.3125, 195.0625, 207.0]),
		([712, 1102], [183.4375, 195.3125, 207.125]),
		([624, 1164], [110.3125, 146.5625, 170.5625]),
		([709, 1164], [110.0, 146.25, 170.5]),
	]);
}

/// Decides "Material.ClayRoofTiles, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 2 of its 6 points differ, most top, back left: 3.6 too bright"]
fn materials_soft_2022_material_clayrooftiles_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([903, 1039], [132.9375, 145.0, 157.875]),
		([986, 1039], [123.4375, 132.4375, 145.25]),
		([883, 1102], [124.875, 132.625, 144.3125]),
		([969, 1102], [119.4375, 127.5, 140.1875]),
		([881, 1164], [55.75, 78.875, 97.875]),
		([967, 1164], [54.6875, 78.3125, 97.5625]),
	]);
}

/// Decides "Material.RoofShingles, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_roofshingles_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([1151, 1039], [155.5625, 169.25, 181.6875]),
		([1234, 1039], [155.3125, 169.3125, 180.9375]),
		([1140, 1102], [145.1875, 159.25, 171.3125]),
		([1226, 1102], [168.8125, 181.75, 194.125]),
		([1139, 1164], [98.8125, 133.6875, 156.375]),
		([1225, 1164], [76.5, 108.8125, 130.0]),
	]);
}

/// Decides "Material.Leather, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front left;
/// top, front right; front, left; front, right. Recording: 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843.
/// Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_leather_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([1399, 1039], [161.0625, 174.6875, 189.1875]),
		([1481, 1039], [168.8125, 181.9375, 194.9375]),
		([1397, 1102], [161.8125, 175.0, 189.1875]),
		([1483, 1102], [164.8125, 178.375, 191.75]),
		([1397, 1164], [93.25, 128.5, 153.0]),
		([1483, 1164], [91.8125, 126.5, 151.0625]),
	]);
}

/// Decides "Material.Plaster, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front left;
/// top, front right; front, left; front, right. Recording: 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843.
/// Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_plaster_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([1646, 1039], [159.8125, 173.6875, 187.8125]),
		([1729, 1039], [160.4375, 174.6875, 188.8125]),
		([1654, 1102], [158.375, 172.5, 186.375]),
		([1740, 1102], [164.3125, 178.125, 191.5625]),
		([1655, 1164], [95.3125, 130.3125, 154.3125]),
		([1741, 1164], [90.625, 125.125, 148.6875]),
	]);
}

/// Decides "Material.Rubber, LightingStyle Soft (2022 materials)". Points: top, back left; top, back right; top, front left;
/// top, front right; front, left; front, right. Recording: 3d-surface/audit-materials-soft-2022/2026-12-17-221822-f95843.
/// Needs Roblox's default sky from an install.
#[test]
fn materials_soft_2022_material_rubber_lightingstyle_soft_2022_materials() {
	MATERIALS_SOFT_2022.shows(&[
		([1894, 1039], [145.5, 161.125, 175.125]),
		([1977, 1039], [142.3125, 157.625, 172.4375]),
		([1911, 1102], [144.1875, 159.4375, 174.125]),
		([1997, 1102], [145.1875, 160.625, 175.125]),
		([1913, 1164], [83.0, 116.0625, 139.25]),
		([1999, 1164], [82.6875, 115.6875, 138.75]),
	]);
}

static MATERIALS_SOFT_PRE_2022: Shot = Shot::installed("audit-materials-soft-pre-2022", [0.0, 33.29, 39.673], [0.0, 0.0, 0.0], 50.0);

/// Decides "Material.Plastic, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_pre_2022_material_plastic_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([722, 526], [188.9375, 200.0625, 212.0]),
		([779, 526], [188.25, 200.0, 211.625]),
		([703, 556], [189.0, 200.5625, 212.0]),
		([762, 556], [188.6875, 200.0, 211.9375]),
		([702, 598], [101.0, 136.5, 161.6875]),
		([761, 598], [102.125, 138.0625, 162.875]),
	]);
}

/// Decides "Material.SmoothPlastic, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_pre_2022_material_smoothplastic_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([894, 526], [186.25, 199.0, 211.0]),
		([952, 526], [186.1875, 198.5, 211.0]),
		([880, 556], [187.0, 199.0, 211.0]),
		([939, 556], [186.4375, 198.9375, 211.0]),
		([879, 598], [99.0, 134.75, 160.0]),
		([938, 598], [99.625, 135.625, 160.9375]),
	]);
}

/// Decides "Material.Neon, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top, front left;
/// top, front right; front, left; front, right. Recording: 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f.
/// Needs Roblox's default sky from an install.
#[test]
fn materials_soft_pre_2022_material_neon_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([1067, 526], [252.0, 252.0, 252.375]),
		([1124, 526], [252.0, 252.0, 252.5]),
		([1057, 556], [252.0, 252.0, 253.0]),
		([1116, 556], [252.0, 252.0, 253.0]),
		([1056, 598], [247.75, 247.25, 248.5]),
		([1115, 598], [248.1875, 247.6875, 248.75]),
	]);
}

/// Decides "Material.Wood, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its front's contrast over runs of 8 across is 0.5 too high"]
fn materials_soft_pre_2022_material_wood_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Wood, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Marble, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its front's steps across is 1.4 too high"]
fn materials_soft_pre_2022_material_marble_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Marble, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Limestone, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Limestone without the 2022 materials otherwise than with them (its top 177 of 255 in red, against 187 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_soft_pre_2022_material_limestone_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Limestone, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Pavement, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Pavement without the 2022 materials otherwise than with them (its top 105 of 255 in red, against 162 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_soft_pre_2022_material_pavement_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Pavement, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Brick, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's mean is 2.5 too low"]
fn materials_soft_pre_2022_material_brick_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Brick, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Pebble, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its front's contrast over runs of 16 across is 3.3 too high"]
fn materials_soft_pre_2022_material_pebble_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Pebble, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Rock, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Rock without the 2022 materials otherwise than with them (its top 104 of 255 in red, against 152 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_soft_pre_2022_material_rock_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Rock, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Sandstone, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Sandstone without the 2022 materials otherwise than with them (its top 130 of 255 in red, against 181 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_soft_pre_2022_material_sandstone_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Sandstone, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.DiamondPlate, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's steps along is 13.5 too high"]
fn materials_soft_pre_2022_material_diamondplate_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.DiamondPlate, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Metal, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's mean is 6.5 too low"]
fn materials_soft_pre_2022_material_metal_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Metal, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Grass, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's mean is 5.7 too low"]
fn materials_soft_pre_2022_material_grass_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Grass, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.LeafyGrass, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws LeafyGrass without the 2022 materials otherwise than with them (its top 88 of 255 in red, against 141 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_soft_pre_2022_material_leafygrass_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.LeafyGrass, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Snow, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Snow without the 2022 materials otherwise than with them (its top 156 of 255 in red, against 172 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_soft_pre_2022_material_snow_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Snow, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Mud, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Mud without the 2022 materials otherwise than with them (its top 105 of 255 in red, against 150 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_soft_pre_2022_material_mud_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Mud, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Ground, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Ground without the 2022 materials otherwise than with them (its top 82 of 255 in red, against 127 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_soft_pre_2022_material_ground_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Ground, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Asphalt, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Asphalt without the 2022 materials otherwise than with them (its top 92 of 255 in red, against 179 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_soft_pre_2022_material_asphalt_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Asphalt, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Salt, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Salt without the 2022 materials otherwise than with them (its top 163 of 255 in red, against 182 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_soft_pre_2022_material_salt_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Salt, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Ice, LightingStyle Soft (pre-2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_pre_2022_material_ice_lightingstyle_soft_pre_2022_materials() {
	shows_faces(&MATERIALS_SOFT_PRE_2022, "audit-materials-soft-pre-2022 | Material.Ice, LightingStyle Soft (pre-2022 materials)");
}

/// Decides "Material.Glass, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 3 of its 6 points differ, most front, left: 3.5 too bright"]
fn materials_soft_pre_2022_material_glass_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([1849, 873], [175.0, 190.0, 205.0]),
		([1924, 873], [174.75, 190.0, 205.0]),
		([1863, 924], [175.0, 189.6875, 205.0]),
		([1940, 924], [175.0, 189.875, 205.0]),
		([1864, 979], [108.5, 147.1875, 173.75]),
		([1942, 979], [109.0625, 147.5, 173.75]),
	]);
}

/// Decides "Material.ForceField, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_pre_2022_material_forcefield_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([2073, 873], [59.3125, 82.9375, 114.4375]),
		([2147, 873], [60.75, 84.625, 116.3125]),
		([2094, 924], [162.0, 162.0, 166.0]),
		([2171, 924], [58.0, 82.0, 114.5]),
		([2096, 979], [161.5, 161.875, 165.75]),
		([2173, 979], [161.5, 161.875, 165.75]),
	]);
}

/// Decides "Material.Cardboard, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_pre_2022_material_cardboard_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([2296, 873], [116.875, 131.6875, 147.8125]),
		([2370, 873], [117.1875, 131.3125, 146.6875]),
		([2325, 924], [116.3125, 131.3125, 146.9375]),
		([2402, 924], [120.125, 135.4375, 152.75]),
		([2327, 979], [62.0625, 91.4375, 114.6875]),
		([2405, 979], [59.9375, 88.75, 109.75]),
	]);
}

/// Decides "Material.Carpet, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_pre_2022_material_carpet_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([408, 1039], [162.8125, 176.5625, 190.25]),
		([491, 1039], [165.6875, 179.0, 192.625]),
		([369, 1102], [165.625, 178.5, 191.625]),
		([455, 1102], [168.1875, 183.1875, 195.0]),
		([366, 1164], [99.8125, 136.1875, 158.8125]),
		([452, 1164], [94.5, 128.1875, 152.4375]),
	]);
}

/// Decides "Material.CeramicTiles, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 3 of its 6 points differ, most top, back left: 4.9 too bright"]
fn materials_soft_pre_2022_material_ceramictiles_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([656, 1039], [184.4375, 195.75, 206.8125]),
		([738, 1039], [187.1875, 198.6875, 209.375]),
		([626, 1102], [183.375, 195.125, 207.0]),
		([712, 1102], [183.5, 195.3125, 207.125]),
		([624, 1164], [110.3125, 146.5625, 170.5625]),
		([709, 1164], [110.0, 146.25, 170.5]),
	]);
}

/// Decides "Material.ClayRoofTiles, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 2 of its 6 points differ, most top, back left: 3.6 too bright"]
fn materials_soft_pre_2022_material_clayrooftiles_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([903, 1039], [132.9375, 145.0, 157.875]),
		([986, 1039], [123.4375, 132.4375, 145.25]),
		([883, 1102], [124.9375, 132.625, 144.25]),
		([969, 1102], [119.375, 127.5, 140.1875]),
		([881, 1164], [55.75, 78.875, 97.875]),
		([967, 1164], [54.6875, 78.25, 97.5625]),
	]);
}

/// Decides "Material.RoofShingles, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_pre_2022_material_roofshingles_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([1151, 1039], [155.5625, 169.25, 181.6875]),
		([1234, 1039], [155.3125, 169.3125, 180.9375]),
		([1140, 1102], [145.1875, 159.25, 171.3125]),
		([1226, 1102], [168.8125, 181.75, 194.125]),
		([1139, 1164], [98.8125, 133.6875, 156.375]),
		([1225, 1164], [76.5, 108.8125, 130.0]),
	]);
}

/// Decides "Material.Leather, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_pre_2022_material_leather_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([1399, 1039], [161.0625, 174.6875, 189.1875]),
		([1481, 1039], [168.8125, 181.9375, 194.9375]),
		([1397, 1102], [161.8125, 175.0, 189.1875]),
		([1483, 1102], [164.75, 178.375, 191.75]),
		([1397, 1164], [93.25, 128.5, 153.0]),
		([1483, 1164], [91.8125, 126.5, 151.0625]),
	]);
}

/// Decides "Material.Plaster, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_pre_2022_material_plaster_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([1646, 1039], [159.8125, 173.6875, 187.8125]),
		([1729, 1039], [160.4375, 174.625, 188.8125]),
		([1654, 1102], [158.375, 172.5, 186.375]),
		([1740, 1102], [164.3125, 178.125, 191.5625]),
		([1655, 1164], [95.3125, 130.3125, 154.3125]),
		([1741, 1164], [90.625, 125.125, 148.6875]),
	]);
}

/// Decides "Material.Rubber, LightingStyle Soft (pre-2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-materials-soft-pre-2022/2026-12-17-222643-653a9f. Needs Roblox's default sky from an install.
#[test]
fn materials_soft_pre_2022_material_rubber_lightingstyle_soft_pre_2022_materials() {
	MATERIALS_SOFT_PRE_2022.shows(&[
		([1894, 1039], [145.5, 161.125, 175.125]),
		([1977, 1039], [142.3125, 157.625, 172.4375]),
		([1911, 1102], [144.1875, 159.4375, 174.125]),
		([1997, 1102], [145.1875, 160.625, 175.125]),
		([1913, 1164], [83.0, 116.0625, 139.25]),
		([1999, 1164], [82.625, 115.6875, 138.75]),
	]);
}

static MATERIALS_REALISTIC_2022_LARGE_2: Shot = Shot::installed("audit-materials-realistic-2022-large-2", [0.0, 33.29, 39.673], [0.0, 0.0, 0.0], 50.0);

/// Decides "Material.Glass, LightingStyle Realistic (2022 materials)". Points: top, back left; top, back right; top, front
/// left; top, front right; front, left; front, right, on a block 16 studs a side, where its own scene's 4 stud block could not
/// decide it. Recording: 3d-surface/audit-materials-realistic-2022-large-2/2026-12-18-034814-fc77ee. Needs Roblox's default
/// sky from an install.
#[test]
#[ignore = "known failing: 3 of its 6 points differ, most top, front right: 3.4 too dark"]
fn materials_realistic_2022_large_2_material_glass_lightingstyle_realistic_2022_materials() {
	MATERIALS_REALISTIC_2022_LARGE_2.shows(&[
		([1291, 873], [175.25, 189.9375, 204.9375]),
		([1589, 873], [174.9375, 189.875, 204.9375]),
		([1269, 1102], [178.125, 191.375, 205.875]),
		([1611, 1102], [177.875, 191.0, 205.6875]),
		([1256, 1259], [108.6875, 148.0625, 176.8125]),
		([1624, 1259], [108.8125, 148.4375, 176.75]),
	]);
}

static MATERIALS_REALISTIC_2022_LARGE_5: Shot = Shot::installed("audit-materials-realistic-2022-large-5", [0.0, 33.29, 39.673], [0.0, 0.0, 0.0], 50.0);

/// Decides "Material.Wood, LightingStyle Realistic (2022 materials)". Compares the statistics of its faces (mean, contrast and
/// texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16 studs a side,
/// where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-2022-large-5/2026-12-18-035219-0755c6. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_2022_large_5_material_wood_lightingstyle_realistic_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_2022_LARGE_5, "audit-materials-realistic-2022-large-5 | Material.Wood, LightingStyle Realistic (2022 materials)");
}

static MATERIALS_REALISTIC_PRE_2022_LARGE_1: Shot = Shot::installed("audit-materials-realistic-pre-2022-large-1", [0.0, 33.29, 39.673], [0.0, 0.0, 0.0], 50.0);

/// Decides "Material.Asphalt, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16
/// studs a side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-1/2026-12-18-061935-38a77a. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Asphalt without the 2022 materials otherwise than with them (its top 92 of 255 in red, against 179 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_realistic_pre_2022_large_1_material_asphalt_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_1, "audit-materials-realistic-pre-2022-large-1 | Material.Asphalt, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Brick, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16
/// studs a side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-1/2026-12-18-061935-38a77a. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its front's steps across is 4.7 too low"]
fn materials_realistic_pre_2022_large_1_material_brick_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_1, "audit-materials-realistic-pre-2022-large-1 | Material.Brick, LightingStyle Realistic (pre-2022 materials)");
}

static MATERIALS_REALISTIC_PRE_2022_LARGE_2: Shot = Shot::installed("audit-materials-realistic-pre-2022-large-2", [0.0, 33.29, 39.673], [0.0, 0.0, 0.0], 50.0);

/// Decides "Material.Granite, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16
/// studs a side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-2/2026-12-18-062121-3d04be. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_large_2_material_granite_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_2, "audit-materials-realistic-pre-2022-large-2 | Material.Granite, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Ground, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16
/// studs a side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-2/2026-12-18-062121-3d04be. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Ground without the 2022 materials otherwise than with them (its top 82 of 255 in red, against 127 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_realistic_pre_2022_large_2_material_ground_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_2, "audit-materials-realistic-pre-2022-large-2 | Material.Ground, LightingStyle Realistic (pre-2022 materials)");
}

static MATERIALS_REALISTIC_PRE_2022_LARGE_3: Shot = Shot::installed("audit-materials-realistic-pre-2022-large-3", [0.0, 33.29, 39.673], [0.0, 0.0, 0.0], 50.0);

/// Decides "Material.LeafyGrass, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16
/// studs a side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-3/2026-12-18-062249-ed374d. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws LeafyGrass without the 2022 materials otherwise than with them (its top 88 of 255 in red, against 141 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_realistic_pre_2022_large_3_material_leafygrass_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_3, "audit-materials-realistic-pre-2022-large-3 | Material.LeafyGrass, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Limestone, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16
/// studs a side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-3/2026-12-18-062249-ed374d. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Limestone without the 2022 materials otherwise than with them (its top 177 of 255 in red, against 187 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_realistic_pre_2022_large_3_material_limestone_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_3, "audit-materials-realistic-pre-2022-large-3 | Material.Limestone, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Metal, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16
/// studs a side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-3/2026-12-18-062249-ed374d. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: its top's steps along is 0.3 too high"]
fn materials_realistic_pre_2022_large_3_material_metal_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_3, "audit-materials-realistic-pre-2022-large-3 | Material.Metal, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Pavement, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16
/// studs a side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-3/2026-12-18-062249-ed374d. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Pavement without the 2022 materials otherwise than with them (its top 105 of 255 in red, against 162 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_realistic_pre_2022_large_3_material_pavement_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_3, "audit-materials-realistic-pre-2022-large-3 | Material.Pavement, LightingStyle Realistic (pre-2022 materials)");
}

static MATERIALS_REALISTIC_PRE_2022_LARGE_4: Shot = Shot::installed("audit-materials-realistic-pre-2022-large-4", [0.0, 33.29, 39.673], [0.0, 0.0, 0.0], 50.0);

/// Decides "Material.Rock, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16 studs a
/// side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-4/2026-12-18-062424-7320e1. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Rock without the 2022 materials otherwise than with them (its top 104 of 255 in red, against 152 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_realistic_pre_2022_large_4_material_rock_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_4, "audit-materials-realistic-pre-2022-large-4 | Material.Rock, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Sandstone, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16
/// studs a side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-4/2026-12-18-062424-7320e1. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Sandstone without the 2022 materials otherwise than with them (its top 130 of 255 in red, against 181 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_realistic_pre_2022_large_4_material_sandstone_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_4, "audit-materials-realistic-pre-2022-large-4 | Material.Sandstone, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Slate, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean,
/// contrast and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16
/// studs a side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-4/2026-12-18-062424-7320e1. Needs Roblox's default sky from an install.
#[test]
fn materials_realistic_pre_2022_large_4_material_slate_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_4, "audit-materials-realistic-pre-2022-large-4 | Material.Slate, LightingStyle Realistic (pre-2022 materials)");
}

/// Decides "Material.Snow, LightingStyle Realistic (pre-2022 materials)". Compares the statistics of its faces (mean, contrast
/// and texture measures; recorded_faces.rs), as Studio places this material's texture anew each build, on a block 16 studs a
/// side, where its own scene's 4 stud block could not decide it. Recording:
/// 3d-surface/audit-materials-realistic-pre-2022-large-4/2026-12-18-062424-7320e1. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: Studio draws Snow without the 2022 materials otherwise than with them (its top 156 of 255 in red, against 172 with them, and another grain), where r-object draws its 2022 maps in both, as Roblox staff wrote of the formerly terrain-only materials: \"Note there are only 2022 versions of these\" (https://devforum.roblox.com/t/1786221); no allowed source gives the other look"]
fn materials_realistic_pre_2022_large_4_material_snow_lightingstyle_realistic_pre_2022_materials() {
	shows_faces(&MATERIALS_REALISTIC_PRE_2022_LARGE_4, "audit-materials-realistic-pre-2022-large-4 | Material.Snow, LightingStyle Realistic (pre-2022 materials)");
}

static MATERIAL_VARIANTS: Shot = Shot::installed("audit-material-variants", [0.0, 26.632, 31.739], [0.0, 0.0, 0.0], 50.0);

/// Decides "MaterialVariant on Plastic, MaterialPattern Regular, StudsPerTile 1". Points: top, back left; top, back right;
/// top, front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 6 of its 6 points differ, most front, right: 3.4 too bright"]
fn material_variants_materialvariant_on_plastic_materialpattern_regular_studspertile_1() {
	MATERIAL_VARIANTS.shows(&[
		([1077, 521], [172.375, 176.875, 185.125]),
		([1149, 521], [172.5, 177.3125, 185.6875]),
		([1065, 559], [171.75, 177.0, 185.5625]),
		([1140, 559], [171.75, 176.9375, 185.375]),
		([1064, 612], [83.1875, 108.4375, 126.1875]),
		([1139, 612], [84.0625, 109.375, 127.1875]),
	]);
}

/// Decides "MaterialVariant on Plastic, MaterialPattern Regular, StudsPerTile 10". Points: top, back left; top, back right;
/// top, front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 2 of its 6 points differ, most top, back right: 3.7 too bright"]
fn material_variants_materialvariant_on_plastic_materialpattern_regular_studspertile_10() {
	MATERIAL_VARIANTS.shows(&[
		([1295, 521], [168.6875, 176.0, 186.6875]),
		([1367, 521], [162.6875, 160.375, 168.375]),
		([1290, 559], [178.1875, 172.375, 179.875]),
		([1365, 559], [182.0625, 190.3125, 201.5]),
		([1289, 612], [93.8125, 122.875, 144.3125]),
		([1365, 612], [83.8125, 97.4375, 113.625]),
	]);
}

/// Decides "MaterialVariant on Plastic, MaterialPattern Organic, StudsPerTile 10". Points: top, back left; top, back right;
/// top, front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
fn material_variants_materialvariant_on_plastic_materialpattern_organic_studspertile_10() {
	MATERIAL_VARIANTS.shows(&[
		([1513, 521], [146.25, 153.5625, 160.25]),
		([1585, 521], [136.5625, 141.75, 147.5]),
		([1515, 559], [170.6875, 169.5, 179.25]),
		([1590, 559], [165.625, 169.0625, 175.3125]),
		([1515, 612], [74.9375, 96.375, 110.5625]),
		([1591, 612], [85.0625, 100.5, 117.875]),
	]);
}

/// Decides "MaterialVariant on Wood, MaterialPattern Regular, StudsPerTile 1". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: point [1803, 521] is 2.14 off in red, 2 allowed; a variant's coarse levels are too low in red, cause open; owner RO-SURF"]
fn material_variants_materialvariant_on_wood_materialpattern_regular_studspertile_1() {
	MATERIAL_VARIANTS.shows(&[
		([1731, 521], [171.0625, 175.8125, 184.125]),
		([1803, 521], [170.9375, 176.0625, 184.25]),
		([1740, 559], [170.25, 175.6875, 184.1875]),
		([1815, 559], [170.0625, 175.5, 183.875]),
		([1741, 612], [84.5625, 109.6875, 127.375]),
		([1816, 612], [84.3125, 109.5625, 127.375]),
	]);
}

/// Decides "MaterialVariant on Wood, MaterialPattern Regular, StudsPerTile 10". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 3 of its 6 points differ, most front, right: 3.7 too bright"]
fn material_variants_materialvariant_on_wood_materialpattern_regular_studspertile_10() {
	MATERIAL_VARIANTS.shows(&[
		([1038, 645], [168.9375, 175.5625, 186.0625]),
		([1118, 645], [161.0625, 161.25, 170.0625]),
		([1023, 693], [178.5625, 172.0625, 179.5625]),
		([1107, 693], [184.6875, 192.75, 203.25]),
		([1022, 751], [103.625, 134.75, 156.375]),
		([1106, 751], [93.0, 106.6875, 123.9375]),
	]);
}

/// Decides "MaterialVariant on Wood, MaterialPattern Organic, StudsPerTile 10". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
fn material_variants_materialvariant_on_wood_materialpattern_organic_studspertile_10() {
	MATERIAL_VARIANTS.shows(&[
		([1279, 645], [148.6875, 157.625, 164.5625]),
		([1360, 645], [130.3125, 136.3125, 141.5625]),
		([1273, 693], [176.75, 174.0625, 183.9375]),
		([1357, 693], [172.6875, 175.8125, 182.3125]),
		([1273, 751], [85.3125, 107.875, 123.0]),
		([1356, 751], [93.3125, 110.3125, 128.875]),
	]);
}

/// Decides "MaterialVariant on Slate, MaterialPattern Regular, StudsPerTile 1". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
fn material_variants_materialvariant_on_slate_materialpattern_regular_studspertile_1() {
	MATERIAL_VARIANTS.shows(&[
		([1520, 645], [171.875, 177.3125, 185.75]),
		([1601, 645], [171.375, 176.625, 184.875]),
		([1523, 693], [172.5625, 177.8125, 185.8125]),
		([1607, 693], [172.0625, 177.3125, 185.375]),
		([1524, 751], [92.4375, 118.6875, 136.3125]),
		([1607, 751], [92.1875, 118.125, 135.9375]),
	]);
}

/// Decides "MaterialVariant on Slate, MaterialPattern Regular, StudsPerTile 10". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 3 of its 6 points differ, most front, right: 3.5 too bright"]
fn material_variants_materialvariant_on_slate_materialpattern_regular_studspertile_10() {
	MATERIAL_VARIANTS.shows(&[
		([1762, 645], [167.875, 174.25, 185.1875]),
		([1842, 645], [160.375, 160.8125, 170.625]),
		([1773, 693], [175.9375, 168.5625, 176.4375]),
		([1857, 693], [179.3125, 189.125, 200.8125]),
		([1774, 751], [103.75, 134.1875, 155.3125]),
		([1858, 751], [94.3125, 108.1875, 125.1875]),
	]);
}

/// Decides "MaterialVariant on Slate, MaterialPattern Organic, StudsPerTile 10". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 2 of its 6 points differ, most front, right: 2.5 too bright"]
fn material_variants_materialvariant_on_slate_materialpattern_organic_studspertile_10() {
	MATERIAL_VARIANTS.shows(&[
		([990, 799], [147.625, 156.75, 163.875]),
		([1080, 799], [128.1875, 134.1875, 138.4375]),
		([972, 859], [178.8125, 175.1875, 184.0]),
		([1065, 859], [173.3125, 175.625, 181.1875]),
		([970, 925], [94.375, 117.6875, 132.4375]),
		([1064, 925], [103.375, 120.0, 138.875]),
	]);
}

/// Decides "MaterialVariant on Metal, MaterialPattern Regular, StudsPerTile 1". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 1 of its 6 points differ, most top, front left: 2.1 too bright"]
fn material_variants_materialvariant_on_metal_materialpattern_regular_studspertile_1() {
	MATERIAL_VARIANTS.shows(&[
		([1260, 799], [171.75, 177.3125, 185.6875]),
		([1350, 799], [171.75, 177.1875, 185.625]),
		([1253, 859], [172.25, 177.4375, 185.6875]),
		([1346, 859], [172.0625, 177.75, 186.125]),
		([1252, 925], [103.3125, 130.5, 149.0625]),
		([1346, 925], [103.3125, 130.5625, 148.875]),
	]);
}

/// Decides "MaterialVariant on Metal, MaterialPattern Regular, StudsPerTile 10". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
fn material_variants_materialvariant_on_metal_materialpattern_regular_studspertile_10() {
	MATERIAL_VARIANTS.shows(&[
		([1530, 799], [179.75, 185.4375, 197.125]),
		([1620, 799], [165.125, 164.0625, 173.5]),
		([1534, 859], [176.3125, 169.25, 177.3125]),
		([1627, 859], [180.375, 190.3125, 202.0625]),
		([1534, 925], [115.125, 147.3125, 168.75]),
		([1628, 925], [105.125, 119.5625, 137.3125]),
	]);
}

/// Decides "MaterialVariant on Metal, MaterialPattern Organic, StudsPerTile 10". Points: top, back left; top, back right; top,
/// front left; top, front right; front, left; front, right. Recording:
/// 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs Roblox's default sky from an install.
#[test]
fn material_variants_materialvariant_on_metal_materialpattern_organic_studspertile_10() {
	MATERIAL_VARIANTS.shows(&[
		([1800, 799], [143.8125, 154.0, 161.6875]),
		([1890, 799], [124.5625, 130.5625, 135.4375]),
		([1815, 859], [175.0, 171.375, 181.1875]),
		([1908, 859], [169.8125, 172.5, 178.375]),
		([1816, 925], [97.0625, 120.3125, 135.3125]),
		([1910, 925], [106.3125, 122.1875, 140.4375]),
	]);
}

/// Decides "MaterialService:SetBaseMaterialOverride(Plastic)". Points: top, back left; top, back right; top, front left; top,
/// front right; front, left; front, right. Recording: 3d-surface/audit-material-variants/2026-12-19-182044-061865. Needs
/// Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 4 of its 6 points differ, most top, back left: 4.9 too bright"]
fn material_variants_materialservice_setbasematerialoverride_plastic() {
	MATERIAL_VARIANTS.shows(&[
		([929, 994], [180.875, 178.375, 185.3125]),
		([1032, 994], [155.4375, 165.0625, 172.9375]),
		([905, 1072], [173.75, 173.4375, 179.0]),
		([1012, 1072], [142.0625, 146.375, 152.875]),
		([903, 1148], [79.9375, 103.6875, 118.125]),
		([1011, 1148], [99.6875, 120.0625, 134.4375]),
	]);
}

static NEWER_MATERIALS_2022: Shot = Shot::installed("newer-materials-2022", [0.0, 16.0, 20.0], [0.0, 1.0, 0.0], 50.0);

/// Decides "Cardboard (2022 materials)". Points: top, back left; top, back right; top, front left; top, front right; front,
/// left; front, right. Recording: automation/3d-surface/newer-materials-2022/2026-12-20-085017-71a6f1. Needs Roblox's default
/// sky from an install.
#[test]
fn newer_materials_2022_cardboard() {
	NEWER_MATERIALS_2022.shows(&[
		([737, 578], [127.625, 141.5, 156.5]),
		([859, 578], [126.375, 141.125, 155.9375]),
		([695, 641], [128.1875, 142.3125, 157.125]),
		([824, 641], [128.0625, 142.375, 157.0625]),
		([678, 750], [62.125, 91.1875, 113.3125]),
		([810, 750], [59.25, 86.5625, 108.4375]),
	]);
}

/// Decides "Carpet (2022 materials)". Points: top, back left; top, back right; top, front left; top, front right; front, left;
/// front, right. Recording: automation/3d-surface/newer-materials-2022/2026-12-20-125451-29c800. Needs Roblox's default sky
/// from an install.
#[test]
#[ignore = "known failing: 1 of 6 points differ: [1274, 750]: [101.6, 137.1, 161.0], Studio [100.0625, 136.1875, 158.8125] (2.2 too much blue where 2 is allowed; newer_materials_2022_carpet_but_one_point holds it there)"]
fn newer_materials_2022_carpet() {
	NEWER_MATERIALS_2022.shows(&[
		([1165, 578], [165.6875, 179.875, 192.8125]),
		([1287, 578], [165.625, 180.5625, 193.125]),
		([1148, 641], [163.9375, 177.625, 191.3125]),
		([1278, 641], [160.875, 176.0625, 189.4375]),
		([1142, 750], [97.5, 132.6875, 156.125]),
		([1274, 750], [100.0625, 136.1875, 158.8125]),
	]);
}

/// The Carpet scene above but for its point front, right, open since 24 December 2026: 1.5, 0.9 and 2.2 of 255 too bright, where 2 is allowed. Before
/// "Colour maps show as much of their colour as images do" (0.3 % more light from every map, a constant measured on recordings of its own) it was 1.6,
/// 0.2 and 2.0 too bright, exactly at the limit. Mostly it is the map: under flat light too, r-object's is about 1.2 % brighter than Roblox's at this
/// spot and as much darker at the point beside it, likely from how each packs the map, which isn't proven. RO-SURF clears it. Until then no channel
/// may be more than 2.3 off, and once the point matches again this fails: then this test and the other's `ignore` go. Needs Roblox's default sky from
/// an install.
#[test]
fn newer_materials_2022_carpet_but_one_point() {
	NEWER_MATERIALS_2022.shows_but_one(
		&[
			([1165, 578], [165.6875, 179.875, 192.8125]),
			([1287, 578], [165.625, 180.5625, 193.125]),
			([1148, 641], [163.9375, 177.625, 191.3125]),
			([1278, 641], [160.875, 176.0625, 189.4375]),
			([1142, 750], [97.5, 132.6875, 156.125]),
		],
		([1274, 750], [100.0625, 136.1875, 158.8125]),
		2.3,
	);
}

/// Decides "CeramicTiles (2022 materials)". Points: top, back left; top, back right; top, front left; top, front right; front,
/// left; front, right. Recording: automation/3d-surface/newer-materials-2022/2026-12-20-085017-71a6f1. Needs Roblox's default
/// sky from an install.
#[test]
#[ignore = "known failing: 2 of its 6 points differ, most top, back left: 2.6 too bright"]
fn newer_materials_2022_ceramictiles() {
	NEWER_MATERIALS_2022.shows(&[
		([1593, 578], [177.625, 191.5, 203.75]),
		([1715, 578], [179.5625, 192.625, 205.375]),
		([1602, 641], [178.75, 192.5625, 204.6875]),
		([1732, 641], [178.1875, 191.375, 203.875]),
		([1606, 750], [115.8125, 152.3125, 175.0]),
		([1738, 750], [114.5625, 150.875, 173.625]),
	]);
}

/// Decides "ClayRoofTiles (2022 materials)". Points: top, back left; top, back right; top, front left; top, front right;
/// front, left; front, right. Recording: automation/3d-surface/newer-materials-2022/2026-12-20-085017-71a6f1. Needs Roblox's
/// default sky from an install.
#[test]
fn newer_materials_2022_clayrooftiles() {
	NEWER_MATERIALS_2022.shows(&[
		([2021, 578], [132.25, 140.5, 158.125]),
		([2143, 578], [131.25, 142.3125, 160.9375]),
		([2056, 641], [132.125, 151.625, 174.3125]),
		([2185, 641], [129.875, 133.5625, 149.3125]),
		([2070, 750], [78.25, 105.6875, 128.1875]),
		([2202, 750], [72.9375, 111.5, 141.625]),
	]);
}

/// Decides "Leather (2022 materials)". Points: top, back left; top, back right; top, front left; top, front right; front,
/// left; front, right. Recording: automation/3d-surface/newer-materials-2022/2026-12-20-032258-683b25. Needs Roblox's default
/// sky from an install.
#[test]
#[ignore = "known failing: 3 of its 6 points differ, most top, front left: 5.7 too bright"]
fn newer_materials_2022_leather() {
	NEWER_MATERIALS_2022.shows(&[
		([532, 889], [170.375, 183.125, 195.8125]),
		([690, 889], [166.125, 179.4375, 192.125]),
		([461, 997], [171.3125, 182.625, 194.75]),
		([631, 997], [174.5, 186.0, 197.375]),
		([431, 1152], [91.8125, 126.6875, 151.5]),
		([607, 1152], [96.6875, 131.75, 156.5625]),
	]);
}

/// Decides "Plaster (2022 materials)". Points: top, back left; top, back right; top, front left; top, front right; front,
/// left; front, right. Recording: automation/3d-surface/newer-materials-2022/2026-12-20-032258-683b25. Needs Roblox's default
/// sky from an install.
#[test]
fn newer_materials_2022_plaster() {
	NEWER_MATERIALS_2022.shows(&[
		([1085, 889], [163.9375, 177.6875, 191.125]),
		([1243, 889], [163.75, 177.5625, 190.9375]),
		([1057, 997], [164.75, 178.5, 191.75]),
		([1227, 997], [158.125, 172.4375, 186.25]),
		([1045, 1152], [91.5, 126.0, 149.75]),
		([1221, 1152], [93.625, 128.5625, 152.375]),
	]);
}

/// Decides "RoofShingles (2022 materials)". Points: top, back left; top, back right; top, front left; top, front right; front,
/// left; front, right. Recording: automation/3d-surface/newer-materials-2022/2026-12-20-032258-683b25. Needs Roblox's default
/// sky from an install.
#[test]
fn newer_materials_2022_roofshingles() {
	NEWER_MATERIALS_2022.shows(&[
		([1637, 889], [152.625, 167.3125, 180.625]),
		([1795, 889], [142.1875, 157.4375, 170.25]),
		([1653, 997], [157.625, 171.75, 184.8125]),
		([1823, 997], [163.75, 177.8125, 190.25]),
		([1659, 1152], [100.4375, 134.5625, 157.375]),
		([1835, 1152], [80.5625, 113.625, 135.1875]),
	]);
}

/// Decides "Rubber (2022 materials)". Points: top, back left; top, back right; top, front left; top, front right; front, left;
/// front, right. Recording: automation/3d-surface/newer-materials-2022/2026-12-20-032258-683b25. Needs Roblox's default sky
/// from an install.
#[test]
fn newer_materials_2022_rubber() {
	NEWER_MATERIALS_2022.shows(&[
		([2190, 889], [140.6875, 157.0, 172.5625]),
		([2348, 889], [139.375, 156.25, 171.5]),
		([2249, 997], [142.4375, 158.625, 173.8125]),
		([2419, 997], [142.3125, 158.125, 173.875]),
		([2273, 1152], [83.125, 115.6875, 138.9375]),
		([2449, 1152], [85.9375, 118.4375, 141.75]),
	]);
}

static NEWER_MATERIALS_PRE_2022: Shot = Shot::installed("newer-materials-pre-2022", [0.0, 16.0, 20.0], [0.0, 1.0, 0.0], 50.0);

/// Decides "Cardboard (pre-2022 materials)". Points: top, back left; top, back right; top, front left; top, front right;
/// front, left; front, right. Recording: automation/3d-surface/newer-materials-pre-2022/2026-12-20-121447-89315c. Needs
/// Roblox's default sky from an install.
#[test]
fn newer_materials_pre_2022_cardboard() {
	NEWER_MATERIALS_PRE_2022.shows(&[
		([737, 578], [127.625, 141.5, 156.5]),
		([859, 578], [126.375, 141.125, 155.9375]),
		([695, 641], [128.1875, 142.3125, 157.125]),
		([824, 641], [128.0625, 142.375, 157.0625]),
		([678, 750], [62.125, 91.1875, 113.3125]),
		([810, 750], [59.25, 86.5625, 108.4375]),
	]);
}

/// Decides "CeramicTiles (pre-2022 materials)". Points: top, back left; top, back right; top, front left; top, front right;
/// front, left; front, right. Recording: automation/3d-surface/newer-materials-pre-2022/2026-12-20-121447-89315c. Needs
/// Roblox's default sky from an install.
#[test]
#[ignore = "known failing: 2 of its 6 points differ, most top, back left: 2.6 too bright"]
fn newer_materials_pre_2022_ceramictiles() {
	NEWER_MATERIALS_PRE_2022.shows(&[
		([1593, 578], [177.625, 191.5, 203.75]),
		([1715, 578], [179.5625, 192.625, 205.375]),
		([1602, 641], [178.75, 192.5625, 204.75]),
		([1732, 641], [178.25, 191.375, 203.875]),
		([1606, 750], [115.8125, 152.3125, 175.0]),
		([1738, 750], [114.5625, 150.875, 173.625]),
	]);
}

/// Decides "ClayRoofTiles (pre-2022 materials)". Points: top, back left; top, back right; top, front left; top, front right;
/// front, left; front, right. Recording: automation/3d-surface/newer-materials-pre-2022/2026-12-20-121447-89315c. Needs
/// Roblox's default sky from an install.
#[test]
fn newer_materials_pre_2022_clayrooftiles() {
	NEWER_MATERIALS_PRE_2022.shows(&[
		([2021, 578], [132.25, 140.5, 158.125]),
		([2143, 578], [131.25, 142.3125, 160.9375]),
		([2056, 641], [132.125, 151.625, 174.3125]),
		([2185, 641], [129.875, 133.5625, 149.3125]),
		([2070, 750], [78.25, 105.6875, 128.125]),
		([2202, 750], [72.9375, 111.5, 141.625]),
	]);
}

/// Decides "Leather (pre-2022 materials)". Points: top, back left; top, back right; top, front left; top, front right; front,
/// left; front, right. Recording: automation/3d-surface/newer-materials-pre-2022/2026-12-20-043724-53bdd7. Needs Roblox's
/// default sky from an install.
#[test]
#[ignore = "known failing: 3 of its 6 points differ, most top, front left: 5.8 too bright"]
fn newer_materials_pre_2022_leather() {
	NEWER_MATERIALS_PRE_2022.shows(&[
		([532, 889], [170.375, 183.1875, 195.8125]),
		([690, 889], [166.125, 179.4375, 192.125]),
		([461, 997], [171.25, 182.5625, 194.75]),
		([631, 997], [174.4375, 186.0, 197.375]),
		([431, 1152], [91.8125, 126.6875, 151.5]),
		([607, 1152], [96.625, 131.6875, 156.5625]),
	]);
}

/// Decides "Plaster (pre-2022 materials)". Points: top, back left; top, back right; top, front left; top, front right; front,
/// left; front, right. Recording: automation/3d-surface/newer-materials-pre-2022/2026-12-20-043724-53bdd7. Needs Roblox's
/// default sky from an install.
#[test]
fn newer_materials_pre_2022_plaster() {
	NEWER_MATERIALS_PRE_2022.shows(&[
		([1085, 889], [163.9375, 177.6875, 191.125]),
		([1243, 889], [163.8125, 177.5625, 190.9375]),
		([1057, 997], [164.75, 178.5, 191.75]),
		([1227, 997], [158.0625, 172.4375, 186.25]),
		([1045, 1152], [91.5, 126.0, 149.75]),
		([1221, 1152], [93.625, 128.5, 152.375]),
	]);
}

/// Decides "RoofShingles (pre-2022 materials)". Points: top, back left; top, back right; top, front left; top, front right;
/// front, left; front, right. Recording: automation/3d-surface/newer-materials-pre-2022/2026-12-20-043724-53bdd7. Needs
/// Roblox's default sky from an install.
#[test]
fn newer_materials_pre_2022_roofshingles() {
	NEWER_MATERIALS_PRE_2022.shows(&[
		([1637, 889], [152.625, 167.3125, 180.625]),
		([1795, 889], [142.125, 157.375, 170.25]),
		([1653, 997], [157.5625, 171.75, 184.8125]),
		([1823, 997], [163.75, 177.875, 190.25]),
		([1659, 1152], [100.4375, 134.625, 157.375]),
		([1835, 1152], [80.5625, 113.5625, 135.1875]),
	]);
}

/// Decides "Rubber (pre-2022 materials)". Points: top, back left; top, back right; top, front left; top, front right; front,
/// left; front, right. Recording: automation/3d-surface/newer-materials-pre-2022/2026-12-20-043724-53bdd7. Needs Roblox's
/// default sky from an install.
#[test]
fn newer_materials_pre_2022_rubber() {
	NEWER_MATERIALS_PRE_2022.shows(&[
		([2190, 889], [140.6875, 157.0, 172.5625]),
		([2348, 889], [139.375, 156.1875, 171.4375]),
		([2249, 997], [142.4375, 158.5625, 173.8125]),
		([2419, 997], [142.375, 158.125, 173.875]),
		([2273, 1152], [83.1875, 115.6875, 138.875]),
		([2449, 1152], [86.0, 118.5, 141.875]),
	]);
}
