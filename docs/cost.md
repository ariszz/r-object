# Scene rendering cost (`r-object cost`)

`r-object cost` estimates how many draw calls and triangles Roblox's renderer submits for a scene from given camera views, simulates Roblox's CPU occlusion culling, and identifies the biggest optimization opportunities.

Implementation lives in `crates/r-object/src/cost/` (`mod.rs`, `cull.rs`, `meshes.rs`, `studio.rs`) and `crates/r-object/src/lod.rs`. All batching, LOD, and occlusion rules were measured against Roblox Studio's own counters (`Stats`, `SceneAnalysisService`) using the probe scripts in `tools/cost-probes/` and `tools/occlusion-probes/` (`tools/cost_probes.py`, `tools/occlusion_probes.py`).

For the full optimization workflow (phone frame-time attribution, testing edits in memory, visual diffing, and exporting Lune patch scripts), see [cost-loop.md](cost-loop.md).

## Common commands

```sh
r-object cost Map.rbxm --sweep 5                      # 5 densest spots, 4 directions each at eye height
r-object cost Map.rbxm --paths 4                      # Gameplay views along 4 path points (near & far, 4 directions)
r-object cost Place.rbxl --cameras cameras.json       # Custom cameras: {"name", "eye", "target", "fov"} or {"name", "cframe", "fov"}
r-object cost Map.rbxm --grid 60                      # Top-down heatmap sampling every 60 studs
r-object cost After.rbxm --camera-from out/before --compare out/before   # Before/after comparison on identical cameras
r-object cost Map.rbxm --paths 4 --check              # Compare against Studio counters
```

## Key flags

| Flag | Description |
|---|---|
| `--sweep N` | Sample the `N` densest locations in the scene, looking in 4 directions from eye height. |
| `--paths N` | Generate near and far gameplay cameras along `N` points of a map's enemy paths (parts under outermost folders named `Path(s)`, `Node(s)`, or `Waypoint(s)`). |
| `--cameras FILE` | Load named cameras from a JSON array (`eye`/`target`/`fov` or `cframe`/`fov`). |
| `--grid STUDS` | Sample far gameplay cameras every `STUDS` studs (20 works well for a match map) across the path bounding box + 40 studs padding, and paint top-down heatmaps (`grid.draws.png`, `grid.triangles.png`, `grid.occlusion.png`, `grid.json`). Optional `--region X0,Z0,X1,Z1[,Y]`. Grid views are not rendered as individual stills. |
| `--camera-from DIR` | Reuse the exact camera set from a previous run. |
| `--compare DIR` | Print per-view draw, triangle, and occlusion deltas against a previous run. |
| `--no-occlusion` | Count frustum culling only (upper bound on what Roblox can draw). |
| `--no-images` / `--no-pixels` | `--no-images` skips writing per-view PNGs; `--no-pixels` skips pixel attribution rendering. |
| `--top N` | Number of top batches, occluders, missed occluders, and tested groups included in `summary.json` (default: 24; `cost.json` always contains all). |
| `--items` | Write `items.json`: every drawable item (path, part index, mesh, batch, pass, triangles per LOD, bounds) and per-view draw/LOD/occlusion status. |
| `--mesh-levels FILE` | Take the levels of detail measured in Roblox for the place's meshes ([Levels of detail](#levels-of-detail)). |
| `--memory` | Estimate deduplicated mesh and texture memory in bytes (`memory` in `cost.json`/`analysis.json`, one summary line on stdout, and per-id warning lines for missing textures; opt-in so runs without `--memory` never read or download texture packs). |
| `--technology TECH` | Override `Lighting.Technology` (affects transparent Glass and character costs). |
| `--quality N` / `--lod roblox:N` | Set Roblox Studio edit graphics quality level (1–21, default 21), affecting LODs and distance/size culling. With `--check`, forces capture Studio to count with distance-based LODs instead of full detail. |
| `--client-quality N` / `--lod client:N` | Set the Roblox client's 10-bar graphics slider (1–10), spread evenly over the engine's levels: `[1, 3, 5, 8, 10, 12, 14, 17, 19, 21]`. That spread is `r-object`'s own choice: Roblox doesn't document which level a bar sets. To cost a known level, pass `--quality`. Feature switches (`sunShadows >= 12`, `perPixelLights >= 16`, `bloom >= 6`) still come from Studio edit measurements (open for client bars 3–5 where client sweeps saw shadow GPU work). `analysis.json` records `quality.scale`, `quality.clientLevel`, `quality.mappingBasis`, and `quality.viewDistance`. |
| `--full-detail` | Keep all meshes at LOD 0 (Studio's `MeshPartDetailLevel` `Level00`; a fresh Studio profile starts at `DistanceBased`, the level of detail games draw at), while keeping distance/size culling active. |
| `--check` | Load the scene into capture Studio (`r-object studio open`, pass `--technology` to match) and print Studio's real counters beside `r-object`'s estimates (`cost-check.json`). It sets Studio's `MeshPartDetailLevel` instead of taking the profile's (`Level00` and full detail on both sides; `DistanceBased` with `--lod`), records the level read back as `studioDetail`, and puts the setting back afterwards. Requires a Studio MCP bridge ([parity.md](parity.md)). |
| `--preset phone\|desktop`, `--edits`, `--look`, `--export`, `--explain`, `--budget`, `--heat` | Cost-loop flags for preset frame attribution (phone calibrated ms by default and on `--preset phone`; `--preset desktop` uses estimated reference-PC CPU ms + uncalibrated GPU refused as `null` with `gpuUnits`), what-if edits, and Lune export; see [cost-loop.md](cost-loop.md). |
| `--duration SECONDS\|auto`, `--start`, `--fps`, `--times`, `--every-frame`, `--camera-track`, `--all-emitters-running` | Multi-frame timeline costing over a playback (`--duration auto` derives the natural end from actions, emitter/trail lifetimes, tweens, motion, and looping emitters' steady-state window `steadyStateAt + 1 s`, falling back to 2 s and capped at 120 s, and records `durationSource`). Steps one loaded document, pauses emitters out of the camera's view by default (matching Roblox's client; pass `--all-emitters-running` for worst case), splits looping emitters into climb vs steady state (headline steady-state mean, or a clear `WARNING` when the run ends before steady state), honours `--budget` / `--fail-over-budget` (checked against both worst frame and steady/overall mean, exit 2), `--compare`, `--explain`, `--top`, and `--memory`, and refuses unsupported single-frame / multi-view flags (`--edits`, `--check`, `--items`, `--heat`, `--grid`, `--all-emitters`, `--paths`/`--sweep`/`--cameras`). Writes `timeline.json` (`r-object-cost-timeline/1`) plus `analysis.txt`. |

Use `--times 0,0.1,0.35 --every-frame` when these are all the updates in the interval.
The playback advances at the listed times. An action at 0.15 s waits for the update at 0.35 s.
Plain `--times` samples the playback and leaves the updates in between intact.
A playback with its own `frames` always keeps them. Before the first listed time the usual 60 Hz
updates still run, including prewarm. Repeated times sample one update more than once.
With `--every-frame`, a list longer than 7,200 entries returns an error so no update is silently dropped.

The timeline can reuse the previous frame's instance paths and numbered IDs when the tree is unchanged.
It still evaluates visibility, lights, effects and cost on every frame.

## Output files

Each run prints a summary covering per-view pass breakdowns (`Opaque`, `Transparent`, `Particles`, `UI`, `Sky`, `Cloud`, `GenericPostProcess`, plus character `Shadows` and the screen GUIs' `UI2D` listed separately outside totals), culling stats, draw-call categories, heaviest batches, and ranked optimization gains (weighted at 1 draw call = 20,000 triangles).

Files written to `--out`:
- `cost.json`: full per-view passes and batches with instance paths (compact JSON when a grid exceeds 64 views).
- `summary.json`: summary report with the top `--top` batches, largest occluders, missed occluders, and tested groups. (Also available via render jobs with `"cost": {...}`.)
- `<view>.png`: rendered view.
- `<view>.draws.png`: false-color image where every draw call gets a distinct color.
- `<view>.heat.png`: instancing efficiency heatmap (red = 1 copy/draw, yellow = 10 copies/draw, blue = 100+ copies/draw, gray = culled).
- `analysis.txt`, `analysis.json`, `tree.json`: per-instance attribution (`prices`, `fidelity`, `unmodeled`), asset memory estimates (`memory`: deduplicated by canonical asset id/URI; measured file bytes, GPU mesh buffers in the mesh file's own layout (40 B a vertex and u16 or u32 indices of every level: no upper bound, Studio 0.751 counted 1.43 times as much for 309 meshes with its mesh streaming on), derived full mip-chain RGBA8 / desktop BC1-BC3 / phone ETC2, no ASTC figure emitted, excluding built-in material packs, plain primitive geometry, Terrain, UI, and default Sky textures), and ranked findings ([cost-loop.md](cost-loop.md)).

## How Roblox counts draws and triangles

Roblox exposes renderer statistics in both edit and play mode. Scripts can read all of them except the Shift+F2 overlay:
- `Stats.SceneDrawcallCount` and `Stats.SceneTriangleCount` (all passes from the previous frame)
- `Stats.ShadowsDrawcallCount`
- Shift+F2 render stats
- `SceneAnalysisService:GetTriangleCompositionAsync()` (per pass: `Opaque`, `Transparent`, `Particles`, `UI`, `Sky`, `Cloud`, `GenericPostProcess`, `Shadows`)

`r-object cost --check` reads these counters directly from capture Studio. Following Roblox's performance guidance, `r-object cost` weights 1 draw call at 20,000 triangles and excludes `Shadows` from draw/triangle totals.

## Batching rules

Roblox batches static world geometry so that all copies sharing the same geometry and appearance submit as a single draw call, however many there are. Their position matters only in relation to the camera: copies at different levels of detail, or in different distance bands from the camera, go in separate batches (listed below).

**Merged into one draw call:**
- Parts differing only in `Color`, `Size`, rotation, `Anchored`, `CastShadow`, or non-zero transparency value (tested up to 6,000 meshes in a single draw call with no batch cap).
- Copies sharing identical `SurfaceAppearance` maps across separate `SurfaceAppearance` instances (when `SurfaceAppearance` is present, `Material` and `TextureID` no longer split batches; a different normal map does).

**Split into separate draw calls:**
- Different geometry (primitive shape, `MeshId`, `SpecialMesh` mesh, or distinct union; identical copies of one union do batch).
- On `Plastic`, different surface types on the same face of a block, ball, cylinder or wedge (`TopSurface` `Studs` beside `Smooth`, `Inlet` beside `Weld`); on every other material they make no difference.
- Different appearance (`Material`, `MaterialVariant`, `MeshPart.TextureID`, or `SurfaceAppearance` maps).
- `DoubleSided` meshes vs. others, and, of the materials `Plastic` and `SmoothPlastic` without a `SurfaceAppearance`, parts with a `Reflectance` of about 0.016 or more vs. less.
- Opaque (`Transparency == 0`) vs. transparent (`Transparency > 0`).
- Different LOD levels.
- Distance bands from the camera: `< 600` studs, `600–1,200` studs, and `> 1,200` studs.
- `SpecialMesh` (`FileMesh`) vs. `MeshPart` referencing the same mesh asset.
- Duplicate uploads of the exact same mesh under different asset IDs (`r-object cost` detects these via full-detail geometry shape under `duplicateMeshes`).

**Drawn individually (never batched):**
- `ForceField` parts, transparent parts with decals, `ParticleEmitter`s, `Beam`s (even when invisible), `Trail`s, and `Humanoid` character clusters and their transparent parts.
- Each `SelectionBox` submits 12 draw calls.

**See-through things** draw back to front in one list, by the depth of their middle along the view, and only neighbours of one batch share a draw: transparent parts, decals on them or on invisible parts, emitters, beams, trails, and `BillboardGui`s, `SurfaceGui`s and adornments without `AlwaysOnTop`. An emitter stands where its parent does, a trail at its newest point. A transparent part or decal that is out of view, hidden or too small to draw still separates its neighbours while its 128 x 64 x 128 stud cell of the world is in view (the box around every part in the cell, invisible ones too). `Glass` that draws twice is sorted in a list of its own, and a character's transparent parts are in neither.

**Under a `DepthOfFieldEffect`** with `FarIntensity` above 0 there are two such lists, each batched by itself: one of what is nearer than `sqrt(1280 × (E + 0.5))` studs along the view, one of what reaches past `E` (`FocusDistance + InFocusRadius`). What lies between draws twice, and so does, wherever it stands before the far limit, a thing whose radius is over a third of `E`. The radius is a part's box's, half the way between a beam's ends, the way from an emitter's or a trail's place to the farthest corner of the box round its particles' or points' places, and nothing for a GUI. Opaque parts, `Glass`, adornments, Highlights, characters and the `Particles` pass draw as without the effect, and `NearIntensity` changes nothing.

**Effects:** only the particles in front of the camera are counted, a `Beam` of `Segments` N draws `max(1, floor(N × clamp((1000 − D) / 800, 0.1, 1)))` of them (`D`: its farther end's distance from the camera), at most one for every 0.05 studs of its length (none at all draws nothing), and under an `Atmosphere` there is no `Sky` pass.

**Decals and textures:** a batch per class (`Decal`, `Texture`), image and face, split by the geometry, material and opacity of the part they lie on. One without an image draws as well, though nothing of it shows.

**Highlights:** the batches of the opaque parts a `Highlight` shows on once more, apart by the 128 × 64 × 128 stud cell of the world the parts stand in, none once `FillTransparency` and `OutlineTransparency` are both 1. A part shows one `Highlight`: the one over the nearest of the part and the `Model`s that hold it, the last of several over one, and none while that one is not `Enabled`. Only the first 255 in the game count. Whatever it shows, and with `Enabled` off too, the invisible parts it covers (`Transparency` 1) draw with the transparent ones; a `Highlight` in a `Folder` covers none, and those of a `Humanoid`'s model stay undrawn. Destroy a faded `Highlight` to save them.

**Screen GUIs** (`UI2D`, outside the totals: Studio counts them apart, in `Stats.UI2DDrawcallCount`): each ScreenGui of the player's PlayerGui draws its shown objects in ZIndex order, one draw per run of one texture (plain backgrounds, an image, the text glyphs). Runs go on from one ScreenGui into the next, in `DisplayOrder`, and end round an object with a `UIGradient` and round a clipping frame's content (a `ScrollingFrame`'s among them). A text's contextual `UIStroke`, and a RichText `<stroke>`, draw its glyphs once more in the same draw. An object taking no room (`Size` 0 across or down, without `AutomaticSize`, a `UIFlexItem` or a `UISizeConstraint`, and not in a grid or table layout) draws no background and no image; its text still draws.

**GUIs in the world** (`BillboardGui`, `SurfaceGui`): no wall hides them. An object wholly outside its GUI's canvas draws nothing, whatever `ClipsDescendants` says, and so does one wholly outside a parent that clips. One whose size its content, a grid or a flex decides counts as inside.

**In every GUI**, an object turned off its canvas's axes (its own `Rotation` and its parents' together over about 0.11° from a right angle) draws five quads for each of its background, border sides and image, unless it has a `UICorner` or a `UIGradient`; text does not change. Objects with a `UICorner` share a draw only with others of the same `Size` and radius. A `UIStroke` round a frame is a draw of its own, of eight quads, or of four round square corners up to a `Thickness` of 1.7; round square corners with `LineJoinMode` `Bevel` or `Miter` it is four quads in the draw of the plain backgrounds. A `ScrollingFrame` draws three images for each scroll bar it shows (a bar per way in which `CanvasSize` outgrows `Size`; a canvas sized by its content counts none).

**Name tags** draw as a client shows them: never the local character's own, others' name and health bar by their display distances and `NameOcclusion`.

**Primitive triangle counts:** Block `12`, Wedge / CornerWedge `10`, Cylinder `96`, Ball `432`, SpecialMesh Sphere `432`, Head `846`. MeshParts use the triangle count of their active LOD level.

**Decal triangle counts:** a Decal or Texture adds one draw per batch and these triangles per part: on a block or wedge `2`, a ball or sphere mesh `72` (one of its six patches), a cylinder's end cap `24` and its side `12`, a Head SpecialMesh `846` and a FileMesh one all of its mesh whatever the face, a MeshPart the triangles facing that side of its box.

## Levels of detail

Measured in Studio 0.742 with `Workspace.MeshStreamingAndImprovedLods = Disabled` and `MeshPartDetailLevel = DistanceBased` (`crate::lod`):

- **One level per group:** All copies of one batch (the same mesh and appearance; tints and, under a SurfaceAppearance, materials do not matter) whose middles lie in one 128 x 64 x 128 stud cell of the world draw at one level, chosen by the box around the whole group. Copies out of view count towards that box; invisible ones do not.
- **Switch distances:** Computed from straight-line distance `d` from the camera to the group's box in world axes (`0` if inside), scaled by field of view: `d * tan(fov / 2) / tan(35°)`.
  - `< 250`: LOD 0 (full detail)
  - `< 500`, `< 2,000`, `< 3,000`: subsequent LOD levels in the mesh file
  - `>= 3,000`: LOD 4 (fifth level)
  - No hysteresis; switches occur one frame late.
- **RenderFidelity behavior:**
  - `Performance`: uses all LOD levels of the mesh as Roblox clients draw it (a mesh uploaded without levels gets the five Roblox generates, which `r-object` downloads: see [assets.md](assets.md)). Where that file could not be downloaded, `r-object` draws full detail and reports the mesh as unchained.
  - `Automatic`: uses only the file's high-quality LOD levels. Roblox gives some meshes whose file holds one level, mostly old ones, levels of about half and a quarter of it all the same, and nothing in the file tells which. To count them, press Play in Studio, run [`tools/mesh-levels.luau`](../tools/mesh-levels.luau) in the client's command bar, save the last line it prints and pass it as `--mesh-levels`.
  - `Precise` (and all `SpecialMesh`es): always full detail.
  - Shadows always render at full detail.
- **Quality culling:** Graphics quality culls parts that are too small on screen or beyond the quality view distance (300 studs at quality 1–3, 700 studs at quality 10). `r-object cost` still goes by the part's `Size` and position here, where a render goes by the box round what the part draws ([rendering.md](rendering.md)), so its counts can differ from what is drawn for parts with a `SpecialMesh` or `BlockMesh` and for turned parts.
- **LOD recommendations:** `r-object cost` flags meshes where switching to `Performance` saves more triangles than the extra draw calls introduced when copies straddle a LOD switch distance (weighted at 20,000 triangles per draw). Typically far scenery (e.g., mountains) benefits while nearby buildings do not.

## Occlusion

Roblox runs a software occlusion rasterizer on CPU worker threads. It rasterizes front-facing triangles of qualifying occluders into a depth buffer, then tests each object's 2D screen-space bounding box per instance, on a grid of 512 x 256 cells in a 16:9 view, of other cells in a view of another shape (448 x 288 at 4:3, 512 x 224 on a wide phone, 256 x 512 on one held upright at 9:16). A batched draw call is eliminated only when every copy in the batch is hidden. Because Roblox adapts occlusion workload to host CPU timing, individual views can vary by tens of percent while multi-view averages stay consistent.

A part is tested by its own box, turned as it is. The view takes it in by the box around it in the world: a part in view by that box alone is never hidden.

**Counts as an occluder:**
- Opaque parts (`Transparency == 0`, any material, any thickness): Blocks, Wedges, Cylinders, and Balls.
- Opaque `MeshPart`s with at most ~2,048 distinct vertex positions, provided they are large enough on screen for their detail: their box must take about 4.1 cells of that grid for each flat face (two triangles in one plane count as one), more for a mesh that fills little of its box. A wall of 100 flat faces hides from 410 cells: 6 % of the view's width by 6 % of its height. Only camera-facing triangles are rasterized.

**Does NOT occlude:**
- Unions, Trusses, `SpecialMesh`es, `Humanoid` models, skinned meshes, `SurfaceAppearance` with `AlphaMode = Transparency`, any part with `Transparency > 0`, any part containing the camera, and parts smaller than ~2 pixels on a 256-pixel-wide view.

`r-object cost` runs an equivalent software rasterizer (`cost::cull`), counts the objects it tests and the occluders' vertex positions it rasterizes, and reports:
- Top occluders (what hides the most geometry).
- Mesh occluders with the most triangles vs. how much they actually hide.
- Mesh occluders that hide nothing.
- Missed occluders (large solid parts that cannot occlude, ranked by how much a proxy block inside them would hide).

## Accuracy

Across 472 views of 10 game maps, `r-object cost` matched Studio's total draw calls within **0.3%** overall, with a median per-view error within **4%**.

Known caveats:
- Individual views can diverge due to Roblox's adaptive CPU occlusion budget; use `--no-occlusion` for the frustum-only ceiling.
- Decals and Textures on meshes are counted by assigning each full-detail triangle to its single dominant box face (matching the renderer's `box_face` projection rule) and skipping faces with zero assigned triangles on loaded meshes. Set `R_OBJECT_COST_FACING_MIN` to override with a cosine threshold.
