//! Roblox materials → shading parameters and textures.
//!
//! The values are first estimates unless notes/render.md or notes/materials.md record how they were
//! measured against Studio captures.

/// Shading models (mirrors `SHADING_*` in shaders/common.wgsl).
pub const SHADING_STANDARD: u32 = 0;
pub const SHADING_NEON: u32 = 1;
pub const SHADING_GLASS: u32 = 2;
pub const SHADING_FORCEFIELD: u32 = 3;
/// A SelectionBox's, SelectionSphere's or HandleAdornment's piece (`scene::adornments`): no light, its albedo times the
/// instance's emission (shaders/mesh.wgsl).
pub const SHADING_UNLIT: u32 = 4;
/// A Hinge's or Motor's pin and disc (`Renderer::push_joints`): their own light (shaders/mesh.wgsl).
pub const SHADING_JOINT: u32 = 5;
/// A constraint's pieces (`scene::constraints::is_piece`): a part's light without its specular, and none of the
/// ambient occlusion (shaders/mesh.wgsl).
pub const SHADING_ADORN: u32 = 6;
/// A SurfaceSelection's bars: `SHADING_UNLIT`, darker the more they turn from the camera (shaders/mesh.wgsl).
pub const SHADING_FACING: u32 = 7;
/// The terrain's water (`Enum.Material.Water`): its own light and reflection over what is behind it (shaders/mesh.wgsl).
pub const SHADING_WATER: u32 = 8;

/// `Enum.Material` values.
pub const PLASTIC: u32 = 256;
/// `Enum.Material.SmoothPlastic`.
pub const SMOOTH_PLASTIC: u32 = 272;
pub const NEON: u32 = 288;
pub const GLASS: u32 = 1568;

/// ForceField's radiance as a multiple of c² (c the part colour in 0..1), with its opacity away from rim and contact
/// (shaders/mesh.wgsl FORCEFIELD_ALPHA, 0.05). Fitted on the scene board's recordings, taken with our own automation tool
/// (Studio 0.751.0.7511587, two takes each). Alone where a ForceField is opaque, its rim on a floor seen almost edge-on
/// (materials/ForceField-floor-grazing): 1.85 reads it 2 to 3 of 255 dark, 1.95 is closest and 1.93 to 1.97 within 1. The
/// opacity then on 11 glass scenes of thin blocks (Ball-t0, Ball-t0.6, Block-t0.3, Block-t0.9, Cylinder-t0, Cylinder-t0.6,
/// layers, over-sky, reflectance, tint-0-0-0, tint-1-1-1): 0.049 to 0.05 is best for 1.93 and 1.95 alike. 1.935, what the sky,
/// beams and particles give for white, lies in that range. Checked on the board's other 25 ForceField scenes: pixels past the
/// board's floor, summed, 203 -> 146 % of a picture (crowds/forcefield-layers-8 34.6 -> 3.2 %), where 1.85 with 0.052 had
/// been fitted on the thin blocks alone.
pub const FORCEFIELD_RADIANCE: f32 = 1.935;

/// [`FORCEFIELD_RADIANCE`], or `R_OBJECT_TUNE_FORCEFIELD=<radiance>` for fits.
fn forcefield_radiance() -> f32 {
	static TUNED: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
	*TUNED.get_or_init(|| std::env::var("R_OBJECT_TUNE_FORCEFIELD").ok().and_then(|text| text.trim().parse().ok()).unwrap_or(FORCEFIELD_RADIANCE))
}

/// Studs per tile of the built-in materials' textures (material-swatches: every pattern repeats
/// every 8 studs).
pub const BUILT_IN_STUDS_PER_TILE: f32 = 8.0;

#[derive(Clone, Copy, Debug)]
pub struct MaterialParams {
	pub shading: u32,
	/// Used where the material's textures have no roughness map.
	pub roughness: f32,
	/// Used where the material's textures have no metalness map.
	pub metalness: f32,
	/// Emitted radiance as a multiple of the base colour.
	pub emissive: f32,
	/// Dielectric specular reflectance at normal incidence.
	pub f0: f32,
}

/// The sky specular and the metalness fade out with the view depth (shaders/mesh.wgsl
/// `specular_fade`), [level depth, metalness depth, level, metalness]: each linearly to none at its
/// depth in studs, from `level` (the sky specular's) and `metalness` (times the map's) at depth 0.
/// Fitted to ibl-fade's dielectric spheres and checked on its metals (within 1 % from 10 to 450 studs).
pub const SPECULAR_FADE: [f32; 4] = [1214.0, 1214.0, 1.0, 1.0];

/// The sky specular's colour against the prefiltered sky's: none. Through the tone curve before the client's
/// (a toe of 0.00329) Studio's reflections read 1-1.2 % less blue than r-object's, and r-object took half (blue x 0.994);
/// through the client's curve every sky experiment scores higher without it (within 2 of 255: `ibl-walls` 98.36 →
/// 98.78 %, `ibl-panels` 89.29 → 89.62, `ibl-spheres` 97.98 → 98.02, `sky-reflection` 96.19 → 96.23; blue x 0.988
/// lost on all of them), the ship close-up 95.27 → 95.23 and the survey within 0.03; the client draws these
/// experiments as Studio did to the pixel (notes/render.md "Specular fade").
pub const SKY_SPECULAR_COLOUR: [f32; 3] = [1.0, 1.0, 1.0];

/// The part colour's level where a material's colour map is not drawn (2022 DiamondPlate): a white slab straight down
/// from 12, 48 and 200 studs reads 0.97-0.98 of a white albedo's (fixtures/sky-specular.luau).
pub const SKIPPED_COLOR_LEVEL: f32 = 0.975;

/// What an image's white reflects, of a white part's (shaders/common.wgsl TEXTURE_ALBEDO_SCALE).
pub const TEXTURE_ALBEDO: f32 = 0.977;
/// The same of a material's or SurfaceAppearance's colour map (shaders/common.wgsl MAP_ALBEDO_SCALE).
#[doc(hidden)]
pub const MAP_ALBEDO: f32 = 0.977;

/// How a Decal or Texture without maps of its own shines, by its part's `Enum.Material` and whether the place has the 2022
/// materials: (roughness, reflectance at normal incidence), its highlight by the law of every light's ([`HIGHLIGHT_LEAST`]). Not simply
/// the part's own: over SmoothPlastic the layer shines sharper than the part's 0.4, and inside a decal Studio shows none of the part's
/// grain, so each is one value.
///
/// SmoothPlastic, Plastic and Glass, and Sand, Fabric and Metal of the 2022 set, are fitted in linear light on the scene board's
/// decals/decal-shine-mirror and -off from our own automation tool (studio-automation sim-53d9d2c): a black decal on a 12-stud plate of each,
/// seen at the sun's mirror angle and from the other side, over r-object's own picture drawn with no highlight. Held at the usual reflectance,
/// Plastic comes out at 0.598, its own 0.6, and Glass at 0.117, about its own 0.11. Pre-2022 Sand, Fabric and Metal, which the board doesn't
/// have, are the values that give there what the ones fitted on Studio recordings through the public API gave under the narrower highlight
/// decals had before, within 0.1 levels of 255 in both views (3d-surface/decal-shine-realistic-mirror/2026-12-19-190000-ee702e and
/// 3d-surface/decal-shine-realistic-off/2026-12-19-192332-515462).
///
/// Checked at a sun height nothing here was fitted on (ClockTime 16 at the mirror angle, 3d-surface/decal-shine-late-*, notes/render.md): the
/// narrower highlight left SmoothPlastic 5.7 levels too dark, Plastic 7.7 and Glass 10.5 too bright, pre-2022 Sand 10.3 too bright and
/// Fabric 10.6 too dark, 2022 Fabric 10.2 too dark; this one moves them by +6.2, -8.6, -12.5, -10.5, +8.4 and +8.9.
/// Materials not recorded keep [`DECAL_ROUGHNESS`].
pub const fn decal_shine(part_material: u32, use_2022: bool) -> (f32, f32) {
	match (part_material, use_2022) {
		(272, _) => (DECAL_ROUGHNESS_SMOOTH, F0),
		(256, _) => (DECAL_ROUGHNESS_PLASTIC, F0),
		// Glass
		(1568, _) => (0.117, F0),
		// Sand, Fabric and Metal of the pre-2022 set, then of the 2022 set
		(1296, false) => (0.528, 0.038),
		(1312, false) => (0.905, 0.033),
		(1088, false) => (0.397, 0.021),
		(1296, true) => (0.734, 0.0385),
		(1312, true) => (0.872, 0.0359),
		(1088, true) => (0.168, 0.0082),
		_ => (DECAL_ROUGHNESS, F0),
	}
}

/// A Decal's or Texture's roughness over most materials: a plain middle value of our own. The scene board's
/// studio-automation takes (sim-53d9d2c) don't move it over Wood (0.4, 0.57 and 0.67 alike) and lean only slightly rougher
/// over Metal (decals/fuzz-26).
pub const DECAL_ROUGHNESS: f32 = 0.4;

/// A Decal's or Texture's roughness over SmoothPlastic: 0.236 by its highlight (see [`decal_shine`]), and by the sky's reflection
/// 0.25 (the scene board's studio-automation takes, sim-53d9d2c: a Texture over a SmoothPlastic floor seen low read darker toward the
/// horizon at 0.45 while the bare floor matched; at 0.25 the grazing group's textured floors fall from 6.79 to 0.71 summed shares of pixels
/// past the floor, and 0.2 and 0.3 do less).
pub const DECAL_ROUGHNESS_SMOOTH: f32 = 0.24;

/// A Decal's or Texture's roughness over Plastic: Plastic's own (see [`params`] and [`decal_shine`]).
pub const DECAL_ROUGHNESS_PLASTIC: f32 = 0.6;

/// A SurfaceAppearance's roughness where it has no roughness map: the middle of the range.
pub const SA_DEFAULT_ROUGHNESS: f32 = 0.5;

/// The roughness of a MeshPart or SpecialMesh that its own texture draws (TextureID, TextureId), by its `Enum.Material`, `own` being
/// the material's: over SmoothPlastic the image shines sharper than the part's 0.4, as a Decal's over it does, at the same value
/// ([`DECAL_ROUGHNESS_SMOOTH`], fitted apart from this). On the textured mesh cubes of studio-automation
/// `3d-surface/audit-mesh-csg-uvs/2026-12-20-124331-21e256` the sky's reflection was too weak the more a face turns from the camera: their
/// tops 11 of 255 low in blue at 0.4, at 0.25 every recorded point within 1.2 (3.7 at 0.3, 5.4 at 0.15), and their steep sides, not in the
/// fit, 22 low -> 1. The scene board's five textured SpecialMeshes on SmoothPlastic (sim-53d9d2c, not in the fit either) all come closer,
/// 12.95 -> 12.39 % of their pixels past its rule summed (12.46 at 0.2, 12.46 at 0.3). Over the other materials it isn't recorded, and
/// keeps the part's own.
pub const fn own_texture_roughness(material: u32, own: f32) -> f32 {
	if material == 272 { DECAL_ROUGHNESS_SMOOTH } else { own }
}

/// One law for the highlight of every light, the sun's and a PointLight's, SpotLight's and SurfaceLight's, on every surface, textured or
/// not and Glass too (shaders/mesh.wgsl `highlight_lobe`, which mirrors this and the next three). D V F: GGX at r' =
/// mix(HIGHLIGHT_LEAST, 1, r), so that SmoothPlastic (0.4) shines as if at 0.453; a masking V = ¼ / mix([`HIGHLIGHT_MASK`], 1, (n·l +
/// n·v) / 2); Schlick's Fresnel term with its whole rise; [`HIGHLIGHT_STRENGTH`] (1 + [`HIGHLIGHT_ROUGH`] r'⁴) times that. n·l is the
/// angle's, not the one a SurfaceLight's size raises (shaders/lights.wgsl `LightShare::wrap`).
///
/// The masking, and the width and strength at SmoothPlastic's roughness: fitted on the scene board's frames from our own automation tool
/// (studio-automation sim-53d9d2c), in linear light, from what each pixel shows over r-object's own picture drawn with no highlight, at its
/// own angles and down to a quarter of a level: 143 sunlit surfaces of SmoothPlastic in 83 scenes (ClockTime 7 to 17.6,
/// EnvironmentSpecularScale 1) and 148 lit by one PointLight in 56. The sun's are 0.93 of 255 off (rms) and the lamps' 0.67. Fitted apart
/// the two kinds of light give the same width, masking and strength, and F0 comes out as 0.0403. The masking goes by the sum of n·l and
/// n·v: a product term gets a weight of 0.007; Smith's (height-correlated or Schlick's), Hammon's, Kelemen's, Cook and Torrance's and one
/// over v·h fit worse. At other EnvironmentSpecularScales it was not fitted, and holds: over the 63 recorded Lighting and Atmosphere scenes,
/// most of them at scale 0, 3.68 -> 3.56 % of the pixels were more than 2 of 255 off with it.
///
/// The width at other roughnesses is the straight line through SmoothPlastic's 0.4 -> 0.453 and Glass's 0.11 -> 0.18 (the highlight of
/// six recordings of a Glass ball), and gives 1 at 1. On the scene board's red balls of the other materials (materials/*-ball-red, not in the
/// line) the highlight's width, by the angle from the half vector, is Studio's within 0.3 % on Plastic, Cardboard, Plaster, Rubber, Salt and
/// ClayRoofTiles and within 4 % on Metal. The strength grows with the roughness there: 1.00 times SmoothPlastic's on Metal, 1.10 on Plastic,
/// 1.19 on Concrete, 1.21 on Cardboard, 1.33 on RoofShingles and 1.71 on Plaster (r' 0.21, 0.60, 0.74, 0.71, 0.82 and 0.96), which the term in
/// r'⁴ gives within 5 %. Checked on the same materials' floors seen at a grazing angle, in no fit: 0.98 to 1.15 times the law's.
/// Before, a surface drawn from textures had a narrower and weaker highlight of its own in the sun, Glass a width of its own, and
/// the 2022 materials kept all of the sun's diffuse light to make up for it.
pub const HIGHLIGHT_LEAST: f32 = 0.0884;
/// See [`HIGHLIGHT_LEAST`].
pub const HIGHLIGHT_MASK: f32 = 0.145;
/// See [`HIGHLIGHT_LEAST`].
pub const HIGHLIGHT_STRENGTH: f32 = 1.128;
/// See [`HIGHLIGHT_LEAST`].
pub const HIGHLIGHT_ROUGH: f32 = 0.82;

/// A dielectric's specular reflectance at normal incidence (the usual 4 % of the open literature).
const F0: f32 = 0.04;

const fn standard(roughness: f32, metalness: f32) -> MaterialParams {
	MaterialParams { shading: SHADING_STANDARD, roughness, metalness, emissive: 0.0, f0: F0 }
}

/// Parameters of an `Enum.Material` value; unknown values shade as SmoothPlastic.
/// The materials on which Studio shows no Part.Reflectance: a block at 0.5 is the block at 0. Read off Studio Edit's
/// 3d-surface/reflectance-materials-2022 and -pre-2022 (42 materials side by side, each top's mean): these show -0.04 to 0.10 of the
/// mirror r-object drew, with either material set. Plastic, SmoothPlastic, Glass, Foil and CeramicTiles do mirror; Rock,
/// CorrodedMetal and 2022 DiamondPlate are not settled and keep the mirror they had.
///
/// Ice since then, of both sets (studio-automation sim-53d9d2c, the scene board's color/Ice-reflectance-*: the ball at Reflectance 1 is the
/// ball at 0 within 5 of 255, where the mirror made it 60 too blue; and materials-legacy, below). 2022 Metal and Neon do mirror
/// (composite/street-*, color/fuzz-06: 0.2 to 2.2 off with it, 1.6 to 5.0 without).
const NO_REFLECTANCE: [u32; 32] = [
	512, 528, 784, 788, 800, 804, 816, 820, 832, 836, // Wood, WoodPlanks, Marble, Basalt, Slate, CrackedLava, Concrete, Limestone, Granite, Pavement
	848, 864, 880, 912, 1280, 1284, 1296, 1312, 1328, 1344, // Brick, Pebble, Cobblestone, Sandstone, Grass, LeafyGrass, Sand, Fabric, Snow, Mud
	1360, 1376, 1392, 1536, 1552, 2304, 2305, 2307, 2308, 2309, 2310, 2311, // Ground, Asphalt, Salt, Ice, Glacier, Cardboard, Carpet, ClayRoofTiles, RoofShingles, Leather, Plaster, Rubber
];

/// DiamondPlate and Metal, which show no Reflectance either as they looked before 2022 (studio-automation measure-tex, materials-legacy/Metal-,
/// DiamondPlate- and Ice-reflectance-0.5 and fuzz-15's Metal at 0.3, each side's mean: the block without a Reflectance within 1.6 of 255,
/// with the mirror up to 46 too blue).
const NO_REFLECTANCE_PRE2022: [u32; 2] = [1056, 1088];

/// Whether a part of this built-in material, of the 2022 set or the one before, shows its Reflectance ([`NO_REFLECTANCE`]).
pub fn shows_reflectance(material: u32, look_2022: bool) -> bool {
	!NO_REFLECTANCE.contains(&material) && (look_2022 || !NO_REFLECTANCE_PRE2022.contains(&material))
}

pub fn params(material: u32) -> MaterialParams {
	match material {
		// Plastic and SmoothPlastic (specular-spheres)
		256 => standard(0.6, 0.0),
		272 => standard(0.4, 0.0),
		// Neon
		288 => MaterialParams { shading: SHADING_NEON, roughness: 1.0, metalness: 0.0, emissive: 1.0, f0: F0 },
		// Wood, WoodPlanks
		512 | 528 => standard(0.7, 0.0),
		// Marble
		784 => standard(0.35, 0.0),
		// CorrodedMetal
		1040 => standard(0.7, 0.8),
		// DiamondPlate
		1056 => standard(0.4, 1.0),
		// Foil (its pack has no roughness map): 0.45 catches the low sun's glints off its crumples
		// (metal-diffuse, the slab at EnvironmentSpecularScale 1: Studio 0.750, r-object 0.567 at 0.3,
		// 0.767 at 0.45, 0.993 at 0.6; at 0.5: 0.672 / 0.550 / 0.645); pre-2022 Foil in the client
		// alike (fixtures/sky-specular.luau: within 0.96-1.04 at 12, 48 and 200 studs). The 2022 pack's
		// lobe widens with the view depth instead (FOIL_LOBE)
		1072 => standard(0.45, 1.0),
		// Metal
		1088 => standard(0.35, 1.0),
		// Ice, Glacier
		1536 | 1552 => standard(0.2, 0.0),
		// Water
		2048 => MaterialParams { shading: SHADING_WATER, roughness: 0.2, metalness: 0.0, emissive: 0.0, f0: F0 },
		// Glass
		1568 => MaterialParams { shading: SHADING_GLASS, roughness: 0.05, metalness: 0.0, emissive: 0.0, f0: F0 },
		// ForceField: unlit, emissive is its radiance per c² (the shader's forcefield())
		1584 => MaterialParams { shading: SHADING_FORCEFIELD, roughness: 1.0, metalness: 0.0, emissive: forcefield_radiance(), f0: F0 },
		_ => standard(0.75, 0.0),
	}
}

/// Glass on a character's classic Head: lit as any solid surface, with the shine Glass gives a Decal ([`decal_shine`]).
pub const HEAD_GLASS: MaterialParams = MaterialParams { shading: SHADING_STANDARD, roughness: decal_shine(1568, true).0, metalness: 0.0, emissive: 0.0, f0: F0 };

/// The Organic pattern's noise frequency on MaterialVariants: noise uv per tile (organic-variant;
/// notes/materials.md "Organic pattern").
pub const VARIANT_ORGANIC_NOISE: f32 = 0.03;

/// The albedo (times the part colour, decoded) of a MaterialVariant a client cannot make a pack of, one with a map that
/// is a local `rbxasset://` file or an asset id Roblox will not give (it does not exist, or is refused: render's
/// refused_for_good): its colour at half, squared (render::Renderer::part_material). Recorded in Studio 0.751.0.7511587
/// Edit (variant-audit/variant-audit) and with our own automation tool (variant/take-1 and take-2), 2026-12-20: with a
/// local ColorMap that isn't there, a ColorMap id that names nothing, or only a NormalMap id that names nothing, white,
/// grey 128 and red 200/40/40 parts show as plain ones of 127, 63 and 98/20/20, on Slate, Metal and SmoothPlastic alike;
/// a variant with no maps shows their whole colour.
pub const VARIANT_UNLOADED_ALBEDO: f32 = 0.25;

/// A MaterialVariant's emission per unit of part colour (decoded), colour map, mask (as stored, not
/// squared), EmissiveTint (as stored) and EmissiveStrength: a white part with a uniform mask of 255 at
/// strength 1 emits 1.94 in darkness, 0.97 at strength 0.5, 0.506 and 0.299 of it with masks of 130
/// and 76; a gray (128) part 0.25 of it, a purple one its colour squared; a tint (1, 0.5, 0.25) as
/// stored; a colour map of 130 0.223 (variant-emission). In AlphaMode Overlay it takes the overlaid colour
/// (render::Renderer::part_material).
pub const VARIANT_EMISSION: f32 = 1.94;

/// A colour map's second, larger tiling, blended in with view depth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FarTiling {
	/// Far tiles per near tile (0.25: four times larger).
	pub scale: f32,
	/// View depth (studs) where the far tiling has fully replaced the near one; the blend is linear
	/// from the camera.
	pub depth: f32,
}

/// The view depth where the far tiling has taken over: 2022 Granite's, Fabric's, Salt's and Cobblestone's, pre-2022
/// Granite's, CorrodedMetal's and Salt's. The far share grows in a straight line from the camera. Recorded in Studio
/// (0.751.0.7511587, Edit, Level21; far-tiles/far-<material>-<on|off>-*, 2026-12-20) on flat-lit slabs that face the
/// camera, 12 to 1,920 studs deep: one depth for all seven fits best at 120.4, and at 120 studs the near tiles' share
/// is 0.001 to 0.007, where a depth of 122 would leave 0.016.
const FAR_DEPTH: f32 = 120.0;

/// A material's maps as asset ids: colour, normal, metalness, roughness.
pub type Maps = [Option<&'static str>; 4];

/// A built-in material's textures: its maps and how they tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuiltInTextures {
	pub maps: Maps,
	/// The colour map's alpha masks where the part colour tints it, in both generations, Glass aside. Pre-2022 Brick, Cobblestone,
	/// CorrodedMetal, Fabric and WoodPlanks have such maps: in a Studio recording through the public API (0.751.630,
	/// studio-harness `3d-surface/materials/2026-12-16-175834-8fec45`) the tops of a grey Brick and CorrodedMetal block drew 19 and
	/// 37 of 255 too dark with the colour over the whole map, and 2 and 10 with the mask; Brick's mortar is as light as Studio's.
	pub tint_mask: bool,
	pub studs_per_tile: f32,
	/// The Organic pattern's noise frequency (noise uv per tile), when it tiles with it.
	pub organic: Option<f32>,
	/// The texture is a 4 x 4 atlas of quarter-tile cells; Studio's wang index picks the atlas cell
	/// of every quarter-tile cell of the surface (the pre-2022 packs with `<tiling>2</tiling>`).
	pub wang: bool,
	pub far: Option<FarTiling>,
	/// The normal map's far tiling: Foil's crumples, in both generations, blend into 4 x larger tiles with view depth
	/// ([`FOIL_FAR`], [`FOIL_PRE2022_FAR`]); no other pack's relief does.
	pub normal_far: Option<FarTiling>,
	/// The texture starts at a place of its own on every part ([`texture_start`]), a new one each time Studio makes the part
	/// (material-offsets); r-object draws it from the part's seed. The Organic materials too (organic-anchor, organic-reset), and every
	/// pre-2022 pack but Brick, WoodPlanks and the newer materials': those two start in every side's corner.
	pub random_offset: bool,
	/// How many of its tiles the start counts for one: 0.65 for pre-2022 Grass, whose start goes by tiles of 20/3 studs.
	pub start_tiles: f32,
	/// Studio draws the pack without its colour map (DiamondPlate: its flat-lit swatch is uniform,
	/// std 0.0, and its sun-lit one is a white albedo's, while the pack's normal map matches), the
	/// part colour at [`color_level`].
	pub skip_color: bool,
	/// How strongly the pack's normal map tilts the surface (1: as stored), from `normal_falloff`'s view depth on. Foil's is as stored in
	/// both generations: on 40 scenes of the scene board with 2022 Foil, from 5 to 600 studs away (studio-automation sim-53d9d2c, Roblox
	/// 0.751) every picture comes nearer Roblox's so, and the contrast of its fine detail on blocks and floors is 0.93 to 1.13 of Roblox's, where
	/// twice the relief, and more up close, a fit on an earlier Studio, gave 1.06 to 1.59, and a red ball too much blue (48 of 255 for 29.5; 31.5 so).
	pub normal_strength: f32,
	/// (view depth in studs, power): nearer than that depth the strength grows as (depth / it) to the power (a
	/// negative one; 0: the same strength at every depth).
	pub normal_falloff: (f32, f32),
	/// A lobe widening with the view depth where the pack has no roughness map: (roughness at depth 0, the GGX
	/// width α = roughness²'s growth per stud of depth); growth 0: the material's roughness at every depth (2022
	/// Foil: FOIL_LOBE).
	/// (A pack's roughness map is read as it is. Pulling it 0.3 toward the material's own roughness made sunlit tops nearer Studio's
	/// and floors seen low, which reflect the sky, further off; for the sun's and lamps' highlights alone it was worse still:
	/// the scene board's materials scenes, pixels past the limit summed, 1,542 as it is, 1,577 and 1,586.)
	pub lobe: (f32, f32),
}

/// Where a texture that starts at a place of its own on every part starts, for a part whose sides are 1 stud long on average ([`texture_start`]):
/// tiles, right and down from each side's top left corner.
const TEXTURE_STARTS: [f32; 64] = [
	-1.49435, -1.35436, -1.34038, -1.29156, -1.17495, -0.98345, -0.89597, -0.87717,
	-0.85947, -0.82371, -0.80857, -0.76411, -0.67294, -0.65724, -0.57255, -0.53538,
	-0.52682, -0.48188, -0.45811, -0.40430, -0.39742, -0.38611, -0.37487, -0.37148,
	-0.32473, -0.22822, -0.21605, -0.13508, -0.04540, 0.07948, 0.11137, 0.15308,
	0.20764, 0.37765, 0.38798, 0.44686, 0.54081, 0.57657, 0.59947, 0.61747,
	0.62136, 0.70373, 0.72201, 0.87748, 0.88493, 0.89272, 0.91522, 0.97633,
	0.97998, 0.98196, 1.00101, 1.04139, 1.04413, 1.06416, 1.06475, 1.20508,
	1.24779, 1.24875, 1.34353, 1.38338, 1.40924, 1.44639, 1.46284, 1.49125,
];
/// The whole tiles a start keeps: as many as make whole ones of every far tiling too ([`FarTiling::scale`] 0.25, 0.5 and 0.6), which reads
/// the same start in its own tiles.
const START_WRAPS: f32 = 20.0;

/// Where `textures` start on a part of this `size`, drawn from its `seed`: tiles right and down from each side's top left corner, the same for
/// all of its sides. Along each axis it is the mean of the part's three sides, in studs, times one of 64 numbers ([`TEXTURE_STARTS`]), which
/// Studio draws anew for each axis every time a part is made, each as often as any other.
///
/// Read from pictures of our own automation tool (studio-automation sim-53d9d2c, measure-tex, Roblox 0.751): 98 % of 7,062 starts of 2- and
/// 3-stud cubes lie within 0.0012 of a tile of it (14 % would by chance), 98 % of 124 at 0.3 studs, and all of 48 of 64 x 1 x 64 floors, which
/// it was not made from. The whole tiles show in the far tilings alone ("a quarter of the near tiling's offset (+ whole tiles)": [`GRANITE_FAR`]).
pub fn texture_start(textures: &BuiltInTextures, size: [f32; 3], seed: u64) -> [f32; 2] {
	let mean = (size[0] + size[1] + size[2]) / 3.0 * textures.start_tiles;
	[seed, seed >> 16].map(|drawn| (mean * TEXTURE_STARTS[(drawn % 64) as usize]).rem_euclid(START_WRAPS))
}

/// 2022 Glass barely shows its normal map: the sun-lit swatch's high-pass is 5.0 x Studio's at 1,
/// 1.10 at 0.1, 1.01 at 0.05 and 0.93 without (its colour map's own contrast); within 2 of 255 22 /
/// 82 / 87 / 89 % (material-swatches; surfaces' Glass block from 40 studs alike, 23 / 82 / 86 / 89 %).
const GLASS_NORMAL_STRENGTH: f32 = 0.05;

/// Pre-2022 Glass (4 studs per tile) shows a tenth of its normal map's relief, as 2022
/// Glass shows little of its own: the sun-lit swatch's contrast 7.5 x Studio's at 1, 1.10 / 1.00 / 0.91 at 0.12
/// / 0.1 / 0.08 (material-swatches, the pre-2022 capture Studio), 0.98 and 1.02 at 12 and 120 studs
/// (material-depths); in the engine a PointLight's mirror image 1.5 studs over a Glass floor within 8 of 255 on
/// 91 % of pixels at 0.1, 74 % at 1 (materials-generation).
const GLASS_PRE2022_NORMAL_STRENGTH: f32 = 0.1;

/// Foil's normal map blends into 4 x larger tiles with view depth, linearly from the camera, as 2022 Granite's colour map
/// does: in a Roblox client (0.747; fixtures/material-statistics.luau, 600-stud slabs straight down from 12 to 300 studs
/// under a low sun, two sessions) 2022 Foil repeats every 32 studs from 200 studs out (its tile 8) and pre-2022 Foil
/// every 40 (its tile 10), where r-object repeated every 8 and 10 and showed 1.2-21 x less relief in the wider bands of the
/// high-pass. Fitted on r-object's renders against the client's, every band (finest, 1.5-4, 4-12, 12-40 px) at every depth:
/// 2022 Foil over 340 studs (rms log of client / r-object 1.16 -> 0.14 over 13 views; 320 / 360 studs 0.16 / 0.15), pre-2022
/// Foil over 300 (1.01 -> 0.017; 280 / 320 studs 0.041 / 0.049). The relief is as stored in both ([`BuiltInTextures::normal_strength`]); a later
/// start, a finer level for the far tiles or its own strength fitted no better.
const FOIL_FAR: FarTiling = FarTiling { scale: 0.25, depth: 340.0 };
const FOIL_PRE2022_FAR: FarTiling = FarTiling { scale: 0.25, depth: 300.0 };

/// Materials whose texture Studio shifts by a random offset per part (material-offsets: Marble,
/// CrackedLava, Pavement, Pebble, Cobblestone, Salt, Glass, Fabric and Metal changed phase between
/// two captures of the same slabs, high-passed NCC -0.13-0.06 against 0.998-1.000 for Brick,
/// WoodPlanks and the 2023 materials, which keep the corner-origin phase; material-phase: Foil and
/// DiamondPlate on four 16- and 24-stud slabs, Foil, DiamondPlate and Fabric at a new offset on every
/// slab and load, Leather and Plaster at one). Granite shows one layer at an offset other than the
/// corner's (material-swatches), Organic materials one too (organic-reset).
const RANDOM_OFFSET: [u32; 12] = [784, 804, 832, 836, 864, 880, 1056, 1072, 1088, 1312, 1392, 1568];

/// 2022 Granite blends its colour map into 4 x larger tiles with view depth like the pre-2022 far
/// tilings (the 32-stud repeat of its 200-stud slab), at a quarter of the near tiling's offset (+
/// whole tiles). material-zoom (one slab, one offset, straight down from 12 to 96 studs): far weight
/// 0.11, 0.15, 0.20, 0.27, 0.38, 0.80 at 12, 17, 24, 34, 48, 96 studs, depth / weight 110-127, D = 122
/// through the origin; the swatch 0.43-0.46 at 59 (material-swatches), 0.98 at 236 (organic-builtin).
/// The engine agrees (material-statistics "tiles", a 600-stud slab from 6 to 300 studs: the far weight
/// fitted alike on its frames and r-object's within 0.01, contrast within 2 %).
const GRANITE_FAR: FarTiling = FarTiling { scale: 0.25, depth: FAR_DEPTH };

/// 2022 Fabric, Salt and Cobblestone blend their colour map into 1 / 0.6 times larger tiles (13.3 studs) with view
/// depth, over Granite's depth: material-swatches' straight-down swatches (59 studs) are an even mix of the map at 8
/// and at 13.3 studs per tile (Salt 0.50 / 0.50, fit r 0.88; Cobblestone 0.49 / 0.51, r 0.91; one tiling r 0.59 /
/// 0.61), the larger at 0.6 times the near tiling's coordinate (its offset predicted from the near one's within 0.002
/// tiles), no other tile size or turn fitting; that even mix is why r-object's single tiling had 1.25-1.41 x Studio's
/// contrast. In the engine (material-statistics "tiles", 600-stud slabs straight down) Salt's and Cobblestone's far
/// weight is 0.10-0.11 / 0.20-0.21 / 0.43-0.44 / 0.83 at 12 / 24 / 48 / 96 studs and whole from 150, as 2022
/// Granite's (0.09 / 0.21 / 0.43 / 0.84). Their relief keeps the near tiling (material-zoom's sun-lit Fabric repeats
/// every 8 studs at 0.93-0.95 from 24 to 48 studs while its flat-lit colour falls 0.84 -> 0.55).
const FAR_2022: [(u32, FarTiling); 4] = [
	(832, GRANITE_FAR),
	(880, FarTiling { scale: 0.6, depth: FAR_DEPTH }),
	(1312, FarTiling { scale: 0.6, depth: FAR_DEPTH }),
	(1392, FarTiling { scale: 0.6, depth: FAR_DEPTH }),
];

/// Leather and Plaster tile with the Organic pattern at noise frequency 0 and no random offsets, in
/// both generations: every part reads the noise at its origin, k = 0.531 (noise.dds bilinear at
/// (0, 0)), so it shows layer 4 at (sin 12, sin 28) = (0.463, 0.271) tiles cross-faded 0.25 with
/// layer 5. material-swatches, material-offsets: Studio's pattern sits at (0.465, 0.270) tiles on
/// 36- and 16-stud slabs, turned or not, with 0.78 of the colour map's contrast at 2-16 texels (two
/// uncorrelated layers at 0.75 / 0.25: 0.79).
const ORGANIC_FIXED: [u32; 2] = [2309, 2310];

/// The built-in materials' maps as Roblox's documentation lists them
/// (<https://create.roblox.com/docs/parts/materials>, "Asset and property reference": "Current Base"). SmoothPlastic,
/// Plastic, Neon and ForceField have none there.
const MAPS_2022: [(u32, Maps); 39] = [
	(512, [Some("9920625290"), Some("9439641376"), None, Some("9439648605")]), // Wood
	(528, [Some("9920626778"), Some("9439650689"), None, Some("9439658127")]), // WoodPlanks
	(784, [Some("9439430596"), Some("9439431240"), None, Some("9439431383")]), // Marble
	(788, [Some("9920482056"), Some("9438412214"), None, Some("9438412457")]), // Basalt
	(800, [Some("9920599782"), Some("9439612514"), None, Some("9439612733")]), // Slate
	(804, [Some("9920484943"), Some("9438508790"), None, Some("9438509046")]), // CrackedLava
	(816, [Some("9920484153"), Some("9466554006"), None, Some("9466554186")]), // Concrete
	(820, [Some("9920561437"), Some("9439415191"), None, Some("9439415495")]), // Limestone
	(832, [Some("9920550238"), Some("9438882935"), None, Some("9438883109")]), // Granite
	(836, [Some("9920579943"), Some("9439519281"), None, Some("9439519532")]), // Pavement
	(848, [Some("9920482813"), Some("9438453152"), None, Some("9438453413")]), // Brick
	(864, [Some("9920581082"), Some("9439528644"), None, Some("9439537267")]), // Pebble
	(880, [Some("9919718991"), Some("9438457162"), None, Some("9438457470")]), // Cobblestone
	(896, [Some("9920587470"), Some("9439538417"), None, Some("9439545859")]), // Rock
	(912, [Some("9920596120"), Some("9439596530"), None, Some("9439596711")]), // Sandstone
	(1040, [Some("9920589327"), Some("9439548484"), Some("9439548749"), Some("9439556441")]), // CorrodedMetal
	(1056, [Some("10237720195"), Some("9438583222"), Some("9438583347"), Some("9438583558")]), // DiamondPlate
	(1072, [Some("9466552117"), Some("9424786192"), Some("9424786272"), Some("9424786620")]), // Foil
	(1088, [Some("9920574687"), Some("9873295432"), Some("9873318201"), Some("9873318890")]), // Metal
	(1280, [Some("9920551868"), Some("9438955773"), None, Some("9438955997")]), // Grass
	(1284, [Some("9920557906"), Some("9439080781"), None, Some("9439080950")]), // LeafyGrass
	(1296, [Some("9920591683"), Some("9439577084"), None, Some("9439577327")]), // Sand
	(1312, [Some("9920517696"), Some("9873280412"), None, Some("9873282563")]), // Fabric
	(1328, [Some("9920620284"), Some("9439632006"), None, Some("9439632145")]), // Snow
	(1344, [Some("9920578473"), Some("9439509827"), None, Some("9439510012")]), // Mud
	(1360, [Some("9920554482"), Some("9439043558"), None, Some("9439043765")]), // Ground
	(1376, [Some("9930003046"), Some("9429449876"), None, Some("9429450346")]), // Asphalt
	(1392, [Some("9920590225"), Some("9439565809"), None, Some("9439566688")]), // Salt
	(1536, [Some("9920555943"), Some("9467301039"), None, Some("9467301203")]), // Ice
	(1552, [Some("9920518732"), Some("9438812958"), None, Some("9438851286")]), // Glacier
	(1568, [Some("9438868521"), Some("7547304785"), None, Some("7547304892")]), // Glass
	(2304, [Some("14108651729"), Some("14108654002"), None, Some("14108654299")]), // Cardboard
	(2305, [Some("14108662587"), Some("14108663154"), None, Some("14108663726")]), // Carpet
	(2306, [Some("17429425079"), Some("17429425915"), Some("17429426100"), Some("17429426861")]), // CeramicTiles
	(2307, [Some("18147681935"), Some("18147683410"), None, Some("18147684855")]), // ClayRoofTiles
	(2308, [Some("119722544879522"), Some("77534750680073"), None, Some("129397260312247")]), // RoofShingles
	(2309, [Some("14108670073"), Some("14108670486"), None, Some("14108670748")]), // Leather
	(2310, [Some("14108671255"), Some("14108671870"), None, Some("14108672378")]), // Plaster
	(2311, [Some("14108673018"), Some("14108674698"), Some("14108674894"), Some("14108675142")]), // Rubber
];

/// The built-in materials' maps before 2022 (the same page, "Pre-2022 Base"). The materials that list lacks show
/// [`MAPS_2022`]'s on a part in both sets: the ones that were terrain's alone (Asphalt ... Snow), since "there are only 2022
/// versions of these" whichever set a place uses (Roblox's announcement of the 2022 materials,
/// https://devforum.roblox.com/t/1786221), and the newer ones (Cardboard ... Rubber).
const MAPS_PRE2022: [(u32, Maps); 18] = [
	(512, [Some("7547190453"), Some("7547190548"), Some("7547190619"), Some("7547303147")]), // Wood
	(528, [Some("7547301709"), Some("7547188159"), Some("7547188891"), Some("7547332869")]), // WoodPlanks
	(784, [Some("7547174345"), Some("7547176060"), None, Some("7547177213")]), // Marble
	(800, [Some("7547297050"), Some("7547297808"), None, Some("7547298051")]), // Slate
	(816, [Some("7546653328"), Some("7546653707"), None, Some("7546653868")]), // Concrete
	(832, [Some("7547164400"), Some("7546654648"), None, Some("7547164660")]), // Granite
	(848, [Some("7546648254"), Some("7546649654"), None, Some("7546650017")]), // Brick
	(864, [Some("7547291174"), Some("7546645052"), None, Some("7547291306")]), // Pebble
	(880, [Some("7546651802"), Some("7546652689"), None, Some("7546652892")]), // Cobblestone
	(1040, [Some("7547183598"), Some("7547181182"), Some("7547184321"), Some("7547184588")]), // CorrodedMetal
	(1056, [Some("7546654401"), Some("7546654536"), Some("7547162002"), Some("7547162137")]), // DiamondPlate
	(1072, [Some("7546644642"), Some("7546644903"), Some("7546644642"), Some("7546644963")]), // Foil
	(1088, [Some("7547178395"), Some("7547287997"), Some("7547288112"), Some("7547179082")]), // Metal
	(1280, [Some("7547167347"), Some("7547168653"), None, Some("7547169207")]), // Grass
	(1296, [Some("7547294684"), Some("7547294810"), None, Some("7547295087")]), // Sand
	(1312, [Some("7547100606"), Some("7547100915"), None, Some("7547101072")]), // Fabric
	(1536, [Some("7546644642"), Some("7547171198"), None, Some("7547171276")]), // Ice
	(1568, [Some("7547304577"), Some("7547304785"), None, Some("7547304892")]), // Glass
];

/// A material's maps in `table`, none where it lists none.
const fn maps_in(table: &[(u32, Maps)], material: u32) -> Maps {
	let mut index = 0;
	while index < table.len() {
		if table[index].0 == material {
			return table[index].1;
		}
		index += 1;
	}
	[None; 4]
}

/// The 2022 materials' Organic noise frequencies (noise uv per tile), measured on a 200-stud slab of each material seen
/// from 236 studs (organic-builtin). The others tile regularly.
const ORGANIC_2022: [(u32, f32); 17] = [
	(512, 0.03),   // Wood
	(788, 0.05),   // Basalt
	(800, 0.03),   // Slate
	(816, 0.03),   // Concrete
	(820, 0.04),   // Limestone
	(896, 0.045),  // Rock
	(912, 0.03),   // Sandstone
	(1040, 0.03),  // CorrodedMetal
	(1280, 0.02),  // Grass
	(1284, 0.05),  // LeafyGrass
	(1296, 0.03),  // Sand
	(1328, 0.03),  // Snow
	(1344, 0.03),  // Mud
	(1360, 0.05),  // Ground
	(1376, 0.03),  // Asphalt
	(1536, 0.03),  // Ice
	(1552, 0.03),  // Glacier
];

/// A 2022 material (and the newer ones in both generations): 8 studs per tile, Organic where it has a noise frequency.
fn current(material: u32) -> BuiltInTextures {
	let noise = ORGANIC_2022.iter().find(|(value, _)| *value == material).map_or(0.0, |&(_, noise)| noise);
	let random_offset = noise > 0.0 || RANDOM_OFFSET.contains(&material);
	let organic = noise > 0.0 || ORGANIC_FIXED.contains(&material);
	BuiltInTextures {
		maps: maps_in(&MAPS_2022, material),
		tint_mask: true,
		studs_per_tile: BUILT_IN_STUDS_PER_TILE,
		organic: if organic { Some(noise) } else { None },
		wang: false,
		far: None,
		normal_far: None,
		random_offset,
		start_tiles: 1.0,
		skip_color: material == 1056,
		normal_strength: 1.0,
		normal_falloff: (1.0, 0.0),
		lobe: (0.0, 0.0),
	}
}

/// A pre-2022 material, tiling regularly from a start of its own on every part.
const fn pre(material: u32, studs_per_tile: f32) -> BuiltInTextures {
	BuiltInTextures { maps: maps_in(&MAPS_PRE2022, material), tint_mask: material != 1568, studs_per_tile, organic: None, wang: false, far: None, normal_far: None, random_offset: true, start_tiles: 1.0, skip_color: false, normal_strength: 1.0, normal_falloff: (1.0, 0.0), lobe: (0.0, 0.0) }
}

/// A pre-2022 material tiled in Wang cells.
const fn pre_wang(material: u32, studs_per_tile: f32) -> BuiltInTextures {
	BuiltInTextures { wang: true, ..pre(material, studs_per_tile) }
}

/// A pre-2022 material in Wang cells that lie on whole quarter tiles of every side, from its corner: Brick and WoodPlanks, whose starts are whole
/// quarter tiles on every part recorded (studio-automation sim-53d9d2c, measure-tex), where every other pack's differ.
const fn pre_wang_still(material: u32, studs_per_tile: f32) -> BuiltInTextures {
	BuiltInTextures { random_offset: false, ..pre_wang(material, studs_per_tile) }
}

/// A pre-2022 material whose colour map blends to `1 / scale` times larger tiles by `depth` studs.
const fn pre_far(material: u32, studs_per_tile: f32, scale: f32, depth: f32) -> BuiltInTextures {
	BuiltInTextures { far: Some(FarTiling { scale, depth }), ..pre(material, studs_per_tile) }
}

/// The view depth where pre-2022 Concrete's far tiling has taken over, recorded as [`FAR_DEPTH`] was
/// (far-tiles/far-concrete-off-*).
const CONCRETE_PRE2022_FAR_DEPTH: f32 = 75.0;

/// The tiling of the materials with maps of their own without `MaterialService.Use2022Materials` ([`MAPS_PRE2022`]): 4-15
/// studs per tile. The rest look as with it ([`built_in_textures`]). Tile sizes from autocorrelation peaks and whole-frame
/// fits; Wang and far tilings from material-swatches, material-far and material-depths. Plastic's grain is
/// [`DETAIL_PRE2022`]; SmoothPlastic, Neon and ForceField have no textures.
const TEXTURES_PRE2022: [(u32, BuiltInTextures); 18] = [
	(512, pre(512, 5.0)),                          // Wood
	(528, pre_wang_still(528, 8.0)),               // WoodPlanks
	(784, pre_wang(784, 10.0)),                    // Marble
	(800, pre_far(800, 10.0, 0.25, 72.0)),         // Slate
	(816, pre_far(816, 20.0 / 3.0, 0.25, CONCRETE_PRE2022_FAR_DEPTH)), // Concrete
	(832, pre_far(832, 10.0, 0.25, FAR_DEPTH)),    // Granite
	(848, pre_wang_still(848, 8.0)),               // Brick
	(864, pre(864, 10.0)),                         // Pebble
	(880, pre_wang(880, 400.0 / 27.0)),            // Cobblestone
	(1040, pre_far(1040, 10.0, 0.5, FAR_DEPTH)),    // CorrodedMetal
	(1056, pre(1056, 5.0)),                         // DiamondPlate
	(1072, BuiltInTextures { normal_far: Some(FOIL_PRE2022_FAR), ..pre(1072, 10.0) }), // Foil (its relief as stored)
	(1088, pre(1088, 5.0)),                         // Metal
	(1280, BuiltInTextures { start_tiles: 0.65, ..pre_wang(1280, 400.0 / 39.0) }), // Grass
	(1296, pre(1296, 10.0)),                        // Sand
	(1312, pre(1312, 20.0 / 3.0)),                  // Fabric
	(1536, pre(1536, 10.0)),                        // Ice (a normal map; white colour)
	(1568, BuiltInTextures { normal_strength: GLASS_PRE2022_NORMAL_STRENGTH, ..pre(1568, 4.0) }), // Glass
];

/// A pre-2022 material's detail normal map: layer `layer` of [`DETAIL_MAPS`], `studs_per_tile` studs a tile from the
/// part's texture offset in the material's own face frame, its slopes times `strength` added to the material's relief.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DetailNormal {
	pub layer: u32,
	pub studs_per_tile: f32,
	pub strength: f32,
}

/// The detail normal maps (render::detail holds them as one array, a layer each): Plastic's grain, the
/// `plastic/normaldetail.dds` of the user's own Roblox install (its own levels, which keep their relief to level 3 and
/// fade it from level 4; read without anisotropy, mesh.wgsl `detail_slopes`).
pub const DETAIL_MAPS: [&str; 1] = ["rbxasset://textures/plastic/normaldetail.dds"];

/// Which pre-2022 materials show a detail normal map over their own relief, (material, layer, studs per tile,
/// strength): white 600-stud slabs straight down from 1.5 to 200 studs under a low sun
/// (fixtures/materials-generation.luau "detail").
const DETAIL_PRE2022: [(u32, u32, f32, f32); 1] = [(256, 0, 1.0 / 1.3, 0.5)];

/// A material's detail normal map in a place with or without the 2022 materials (only the pre-2022 set has them).
pub fn detail_normal(material: u32, use_2022: bool) -> Option<DetailNormal> {
	if use_2022 {
		return None;
	}
	let tuned = tune_detail_normal();
	DETAIL_PRE2022.iter().find(|(value, ..)| *value == material).map(|&(_, layer, studs_per_tile, strength)| DetailNormal {
		layer,
		studs_per_tile,
		strength: tuned.map_or(strength, |strengths| strengths[layer as usize]),
	})
}

/// `R_OBJECT_TUNE_DETAIL_NORMAL=<plastic>`: the detail maps' strengths, for fits.
fn tune_detail_normal() -> Option<[f32; 1]> {
	static TUNE: std::sync::OnceLock<Option<[f32; 1]>> = std::sync::OnceLock::new();
	*TUNE.get_or_init(|| {
		let numbers: Vec<f32> = std::env::var("R_OBJECT_TUNE_DETAIL_NORMAL").ok()?.split(',').map(|number| number.trim().parse().ok()).collect::<Option<_>>()?;
		numbers.try_into().ok()
	})
}

/// 2022 Metal's colour against its colour map's times the part's: a floor and a wall of it in 13 scenes of the scene board
/// (Studio 0.751, two takes each) are 1.010 to 1.017 times as light as r-object drew them, near and far, whatever they mirror;
/// at 1.015 the 13 come to 0.994 to 1.002. The other 2022 colour maps scatter from 0.98 to 1.04 with no level in common.
pub const METAL_COLOR_LEVEL: f32 = 1.015;

/// The part colour's level: [`SKIPPED_COLOR_LEVEL`] where a material is drawn without its colour map
/// ([`BuiltInTextures::skip_color`], 2022 DiamondPlate), [`METAL_COLOR_LEVEL`] on 2022 Metal, else 1.
pub fn color_level(material: u32, use_2022: bool) -> f32 {
	match (material, use_2022) {
		(1056, true) => SKIPPED_COLOR_LEVEL,
		(1088, true) => METAL_COLOR_LEVEL,
		_ => 1.0,
	}
}

/// Whether a part of `class` shows the 2022 maps of its built-in material in a place whose MaterialService says `use_2022`. The
/// terrain always does: the pre-2022 maps the Materials guide lists are those of parts, and the terrain's materials take the
/// guide's 2022 maps (scene::terrain), whether or not the place uses the 2022 materials on its parts (own choice where it doesn't,
/// in the colours Studio shows there: scene::terrain::old_materials).
pub fn shows_2022(class: &str, use_2022: bool) -> bool {
	use_2022 || class == "Terrain"
}

/// The textures a built-in material shows in a place with or without the 2022 materials. One without maps of its own before
/// them shows the same in both ([`MAPS_PRE2022`]).
pub fn built_in_textures(material: u32, use_2022: bool) -> Option<BuiltInTextures> {
	if use_2022 || !MAPS_PRE2022.iter().any(|(value, _)| *value == material) {
		MAPS_2022.iter().any(|(value, _)| *value == material).then(|| {
			let textures = current(material);
			BuiltInTextures {
				// 2022 Foil shows its relief alone (its flat-lit swatch is uniform), glass none of its colour map's mask
				maps: if material == 1072 { [None, textures.maps[1], None, None] } else { textures.maps },
				tint_mask: material != 1568,
				normal_strength: match material {
					1072 => tune_foil_normal().map_or(1.0, |(strength, _)| strength),
					1568 => GLASS_NORMAL_STRENGTH,
					_ => 1.0,
				},
				normal_falloff: if material == 1072 { tune_foil_normal().map_or((1.0, 0.0), |(_, falloff)| falloff) } else { (1.0, 0.0) },
				lobe: if material == 1072 { foil_lobe() } else { (0.0, 0.0) },
				normal_far: (material == 1072).then_some(FOIL_FAR),
				far: FAR_2022.iter().find(|(value, _)| *value == material).map(|&(_, far)| far),
				..textures
			}
		})
	} else {
		TEXTURES_PRE2022.iter().find(|(value, _)| *value == material).map(|&(_, textures)| match tune_foil_normal() {
			Some((normal_strength, normal_falloff)) if material == 1072 => BuiltInTextures { normal_strength, normal_falloff, ..textures },
			_ => textures,
		})
	}
}

/// `R_OBJECT_TUNE_FOIL_NORMAL=<strength>,<depth>,<power>`: Foil's normal strength law in either generation, for fits.
fn tune_foil_normal() -> Option<(f32, (f32, f32))> {
	static TUNE: std::sync::OnceLock<Option<(f32, (f32, f32))>> = std::sync::OnceLock::new();
	*TUNE.get_or_init(|| {
		let value = std::env::var("R_OBJECT_TUNE_FOIL_NORMAL").ok()?;
		let numbers: Vec<f32> = value.split(',').map(|number| number.trim().parse().ok()).collect::<Option<_>>()?;
		match numbers[..] {
			[strength, depth, power] => Some((strength, (depth, power))),
			_ => None,
		}
	})
}

/// 2022 Foil's lobe, (roughness at view depth 0, the GGX width's growth per stud of view depth): α = roughness²
/// grows linearly with the depth, sharp glints off its crumples up close and a wide sheen far away. The client
/// (fixtures/sky-specular.luau, 2022 Foil at EnvironmentSpecularScale 1 under a low sun and the sky) wants
/// roughness 0.20-0.21 at 12 studs in every view (straight down, and 40 and 70 degrees up from four sides: at 0.2
/// client / r-object 0.97-1.02 in green radiance, at 0.45 0.63-0.97), 0.25-0.27 at 48 and 0.44 at 200 (straight down;
/// metal-diffuse's 200-stud slab in Studio was fitted at 0.45). Straight down at 12 / 24 / 48 / 200 studs r-object
/// at the fixed 0.45 read 1.38 / 1.34 / 1.32 / 1.03 x the client's sun and sky together, the sky alone 1.11 /
/// 1.10 / 1.12 / 1.03 x. Pre-2022 Foil keeps 0.45 at every depth (the client within 0.96-1.04 of it at 12, 48 and
/// 200 studs; this lobe would read 0.68 at 200).
const FOIL_LOBE: (f32, f32) = (0.1817, 0.00078);

/// [`FOIL_LOBE`], or `R_OBJECT_TUNE_FOIL_ROUGHNESS=<roughness at depth 0>,<growth of α per stud>` (2022 Foil) for fits.
fn foil_lobe() -> (f32, f32) {
	static TUNE: std::sync::OnceLock<(f32, f32)> = std::sync::OnceLock::new();
	*TUNE.get_or_init(|| {
		let tuned = std::env::var("R_OBJECT_TUNE_FOIL_ROUGHNESS").ok().and_then(|text| {
			let numbers: Vec<f32> = text.split(',').map(|number| number.trim().parse().ok()).collect::<Option<_>>()?;
			match numbers[..] {
				[roughness, growth] => Some((roughness, growth)),
				_ => None,
			}
		});
		tuned.unwrap_or(FOIL_LOBE)
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A mesh's own texture shines over SmoothPlastic as a Decal's image does, and over any other material as the material
	#[test]
	fn a_meshs_own_texture_shines_over_smooth_plastic_as_a_decal_does() {
		for material in [256, 272, 512, 1088, 1312] {
			let own = params(material).roughness;
			let want = if material == 272 { decal_shine(272, true).0 } else { own };
			assert_eq!(own_texture_roughness(material, own), want, "material {material}");
		}
		assert!(own_texture_roughness(272, params(272).roughness) < params(272).roughness);
	}

	#[test]
	fn every_textured_material_has_its_documented_maps() {
		for (table, use_2022) in [(&MAPS_2022[..], true), (&MAPS_PRE2022[..], false)] {
			let mut materials: Vec<u32> = table.iter().map(|(material, _)| *material).collect();
			materials.sort();
			materials.dedup();
			assert_eq!(materials.len(), table.len());
			for (material, maps) in table {
				assert!(maps[0].is_some() && maps[1].is_some() && maps[3].is_some(), "{material}: {maps:?}");
				assert!(built_in_textures(*material, use_2022).is_some_and(|textures| textures.maps.iter().any(Option::is_some)), "{material}");
			}
		}
		for untextured in [256, 272, 288, 1584] {
			assert!(built_in_textures(untextured, true).is_none() && built_in_textures(untextured, false).is_none());
		}
		assert_eq!(built_in_textures(848, true).map(|brick| brick.maps), Some([Some("9920482813"), Some("9438453152"), None, Some("9438453413")]));
		// 2022 Foil shows its normal map alone
		assert_eq!(built_in_textures(1072, true).map(|foil| foil.maps), Some([None, Some("9424786192"), None, None]));
	}

	#[test]
	fn reflectance_shows_on_the_materials_it_was_seen_on() {
		let shown = |look_2022: bool| [256, 272, 1568, 288, 1088, 1056, 1536, 784].map(|material| shows_reflectance(material, look_2022));
		// Plastic, SmoothPlastic, Glass, Neon, Metal, DiamondPlate, Ice, Marble
		assert_eq!(shown(true), [true, true, true, true, true, true, false, false]);
		assert_eq!(shown(false), [true, true, true, true, false, false, false, false]);
	}

	#[test]
	fn organic_materials_carry_their_noise_frequency() {
		let rock = built_in_textures(896, true).unwrap();
		assert_eq!(rock.organic, Some(0.045));
		assert!(rock.random_offset);
		assert_eq!(built_in_textures(848, true).unwrap().organic, None);
		let granite = built_in_textures(832, true).unwrap();
		assert_eq!(granite.organic, None);
		assert!(granite.random_offset);
		// Leather and Plaster: Organic at frequency 0, deterministic, in both generations
		for generation in [true, false] {
			let leather = built_in_textures(2309, generation).unwrap();
			assert_eq!((leather.organic, leather.random_offset), (Some(0.0), false));
		}
		assert_eq!(built_in_textures(2311, true).unwrap().organic, None);
	}

	/// A texture starts at the mean of the part's sides times one of the 64 recorded numbers along each axis, whatever way round its sides are,
	/// and where it starts in its own tiles it starts in the far ones' too.
	#[test]
	fn a_texture_starts_where_the_recorded_rule_puts_it() {
		let start = |material: u32, use_2022: bool, size: [f32; 3], seed: u64| texture_start(&built_in_textures(material, use_2022).unwrap(), size, seed);
		// the first and the last of the 64, on a part 2 x 3 x 4: 3 studs on average
		assert_eq!(start(784, true, [2.0, 3.0, 4.0], 63 << 16), [(-1.49435f32 * 3.0).rem_euclid(20.0), 1.49125 * 3.0]);
		assert_eq!(start(784, true, [4.0, 2.0, 3.0], 63 << 16), start(784, true, [2.0, 3.0, 4.0], 63 << 16));
		// pre-2022 Grass counts tiles of 20/3 studs, its own are 400/39
		let (grass, own) = (start(1280, false, [3.0; 3], 63 << 16)[1], 400.0 / 39.0);
		assert!((grass * own - 1.49125 * 3.0 * 20.0 / 3.0).abs() < 1e-4, "{grass}");
		for scale in TEXTURES_PRE2022.iter().map(|(_, textures)| *textures).chain(FAR_2022.iter().map(|&(material, _)| built_in_textures(material, true).unwrap())).flat_map(|textures| [textures.far, textures.normal_far]).flatten().map(|far| far.scale) {
			assert!((START_WRAPS * scale).fract().abs() < 1e-4, "a far tiling of {scale}");
		}
	}

	#[test]
	fn every_textured_pre2022_material_has_one_tiling() {
		let mut materials: Vec<u32> = TEXTURES_PRE2022.iter().map(|(material, _)| *material).collect();
		materials.sort();
		materials.dedup();
		assert_eq!(materials.len(), TEXTURES_PRE2022.len());
		assert!(TEXTURES_PRE2022.iter().all(|(_, textures)| textures.maps.iter().any(Option::is_some)));
		let brick = built_in_textures(848, false).unwrap();
		assert_eq!((brick.maps[0], brick.studs_per_tile, brick.wang, brick.random_offset), (Some("7546648254"), 8.0, true, false));
		// the newer materials look the same in both generations, and the ones that were terrain's alone
		for material in [2306, 788, 804, 820, 836, 896, 912, 1284, 1328, 1344, 1360, 1376, 1392, 1552] {
			assert_eq!(built_in_textures(material, false), built_in_textures(material, true), "{material}");
		}
		assert_eq!(built_in_textures(800, false).and_then(|slate| slate.far).map(|far| far.scale), Some(0.25));
		// the part's colour leaves Brick's mortar and CorrodedMetal's rust as their maps have them, and tints Glass all over
		assert!([848, 1040].iter().all(|&material| built_in_textures(material, false).is_some_and(|textures| textures.tint_mask)));
		assert!([true, false].iter().all(|&generation| built_in_textures(1568, generation).is_some_and(|glass| !glass.tint_mask)));
		// pre-2022 DiamondPlate keeps its colour map
		assert_eq!(built_in_textures(1056, false).map(|textures| textures.skip_color), Some(false));
	}

	/// 2022 DiamondPlate draws without its colour map, its part colour a little darker, and 2022 Metal a little lighter
	/// than its map; every other material keeps its colour map, or the part's colour, at full level.
	#[test]
	fn only_2022_diamondplate_and_metal_change_the_part_colours_level() {
		assert_eq!(color_level(1056, true), SKIPPED_COLOR_LEVEL);
		assert_eq!(color_level(1088, true), METAL_COLOR_LEVEL);
		for (material, generation) in [(1056, false), (1088, false), (1072, true), (848, true), (256, true)] {
			assert_eq!(color_level(material, generation), 1.0, "{material} {generation}");
		}
	}

	/// Pre-2022 Glass shows less relief than its normal map holds, as the engine draws it (materials-generation);
	/// DiamondPlate, which matches at 1, keeps its map's, and so does pre-2022 Foil, whose relief only seemed to fall
	/// with depth while its far tiles blended in.
	#[test]
	fn pre2022_glass_flattens_its_normal_map() {
		let strength = |material| built_in_textures(material, false).unwrap().normal_strength;
		assert_eq!((strength(1568), strength(1072), strength(1056)), (0.1, 1.0, 1.0));
	}

	/// Foil's relief is its normal map's, as stored and at every depth, in both generations ([`BuiltInTextures::normal_strength`]).
	#[test]
	fn foils_relief_is_as_stored() {
		for generation in [true, false] {
			let foil = built_in_textures(1072, generation).unwrap();
			assert_eq!((foil.normal_strength, foil.normal_falloff.1), (1.0, 0.0));
		}
	}

	/// Foil's normal map blends into 4 x larger tiles over 340 studs (2022) and 300 (pre-2022), as a client draws it
	/// (fixtures/material-statistics.luau "relief" and "survey"); no other pack's normal map has a far tiling.
	#[test]
	fn foil_far_tiles_its_relief() {
		let normal_far = |material, generation| built_in_textures(material, generation).unwrap().normal_far;
		assert_eq!(normal_far(1072, true), Some(FarTiling { scale: 0.25, depth: 340.0 }));
		assert_eq!(normal_far(1072, false), Some(FarTiling { scale: 0.25, depth: 300.0 }));
		for (material, _) in MAPS_2022.iter().filter(|(material, _)| *material != 1072) {
			assert_eq!(normal_far(*material, true), None, "{material}");
		}
		for (material, _) in TEXTURES_PRE2022.iter().filter(|(material, _)| *material != 1072) {
			assert_eq!(normal_far(*material, false), None, "{material}");
		}
		assert_eq!((built_in_textures(1072, true).unwrap().far, built_in_textures(1072, false).unwrap().far), (None, None));
	}

	/// 2022 Foil's lobe widens with the view depth as the client's does (sharp glints at 12 studs, roughness ~0.21;
	/// ~0.26 at 48; a sheen at 200, ~0.44); pre-2022 Foil and the other packs keep their roughness at every depth.
	#[test]
	fn foil_lobe_widens_with_depth() {
		let lobe = |material, generation| built_in_textures(material, generation).unwrap().lobe;
		let (roughness, growth) = lobe(1072, true);
		let at = |depth: f32| (roughness * roughness + growth * depth).sqrt();
		for (depth, client) in [(12.0, 0.205), (48.0, 0.26), (200.0, 0.44)] {
			assert!((at(depth) - client).abs() < 0.01, "{depth} studs: {} against the client's {client}", at(depth));
		}
		assert_eq!(lobe(1072, false).1, 0.0);
		for material in [1056, 1088, 800] {
			assert_eq!(lobe(material, true).1, 0.0);
		}
	}

	/// 2022 Fabric, Salt and Cobblestone blend into 0.6 x tiles over Granite's depth, pre-2022 Salt as 2022 Salt, pre-2022
	/// Granite and CorrodedMetal over Granite's depth too ([`FAR_DEPTH`] names the recordings).
	#[test]
	fn far_tilings_follow_the_engine() {
		let far = |material, generation| built_in_textures(material, generation).unwrap().far;
		for material in [880, 1312, 1392] {
			assert_eq!(far(material, true), Some(FarTiling { scale: 0.6, depth: 120.0 }));
		}
		assert_eq!(far(832, true), Some(FarTiling { scale: 0.25, depth: 120.0 }));
		assert_eq!(far(1392, false), Some(FarTiling { scale: 0.6, depth: 120.0 }));
		assert_eq!((far(832, false).map(|far| far.depth), far(1040, false).map(|far| far.depth)), (Some(120.0), Some(120.0)));
		assert_eq!((far(800, false).map(|far| far.depth), far(816, false).map(|far| far.depth)), (Some(72.0), Some(75.0)));
		// pre-2022 Fabric and Cobblestone repeat as one tiling in the engine
		assert_eq!((far(1312, false), far(880, false)), (None, None));
	}

	/// Pre-2022 Plastic shows a detail normal map, the install's grain; no other material and no 2022 one has one.
	#[test]
	fn pre2022_plastic_shows_its_grain() {
		let detail = detail_normal(256, false).unwrap();
		assert_eq!((detail.layer, detail.strength), (0, 0.5));
		assert!((detail.studs_per_tile - 0.769).abs() < 0.001);
		assert!(detail_normal(256, true).is_none());
		assert_eq!(DETAIL_MAPS[0], "rbxasset://textures/plastic/normaldetail.dds");
		for material in [272, 512, 800, 816, 1536, 1088, 832, 848, 528, 1056, 1072] {
			assert!(detail_normal(material, false).is_none(), "{material}");
		}
	}

}
