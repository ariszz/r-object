# Decals on ForceField parts

Three scripts, each for the command bar of an empty place. The ball's mesh and the white picture are ones Studio comes with, loaded by the scripts and not copied here.

- `glow.luau`: which is on top, the `Decal` or the glow. Rows: a `Part` of `Shape` `Ball`, a `Block`, a `SpecialMesh` of type `FileMesh` with a `TextureId`, one of type `Head`. Columns, in groups of four per `Transparency` of the part (0, 0.3, 0.6): no `Decal`, black ones, black ones at `Transparency` 0.5, red ones of `Color3` 4.
- `order.luau`: the same shapes with black `Decal`s, at `Transparency` 0 and 0.3, each four times: alone, with a red pane at `Transparency` 0.5 whose middle is 3 studs behind the part's, with one 3 studs before it, and with a white `Neon` block 3 studs behind.
- `glass.luau` (added after the review's question): a ball, a block, a `FileMesh` with a `TextureId` and one without, with black `Decal`s, at `Transparency` 0 and 0.3, each four times: alone, with a red `Glass` pane at `Transparency` 0.5 whose middle is 3 studs before the part's, with one 3 studs behind it, and with a `SmoothPlastic` one 3 studs before it. Edit mode only.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client

The three takes of `glow.luau` are alike to the level, those of `order.luau` within 3 levels, those of `glass.luau` too but for about 1,100 pixels (12 levels at most). With `Texture`s in place of the `Decal`s, `order.luau` looks the same to within 3 levels.

r-object at the same size and camera (`eye` 0, 2000, 60, looking along -Z, `fov` 24), `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`:

- `*-main.png`: main at 91d05d7b
- `*-this-change.png`: with the change

The pictures are cropped to the parts. `compare.png` puts the left half of `order.luau` (`Transparency` 0) side by side, `compare-glass.png` that of `glass.luau`.
