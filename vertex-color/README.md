# VertexColor above 2 and below 0

`tint.luau`: a ball with a texture in an `Ambient` of 24, so that its brightness can be read. Row 1: `VertexColor` 1, 2, 2.5, 3, 4, 6, 8, 12, -1, -3, -6 and (8, 2, -4). Row 2: the same on `ForceField`. The rows below: other materials and `MeshType`s, with a `Decal` or `Texture`, without a texture, and with a plain white one.
`bright.luau`, `bright-materials.luau`: cards and meshes in a bright room, the second by material. `changes.luau`: the scene of the issue; row 2, cells 6 to 12, is `VertexColor`.
`far.luau`: red only, 5 to 1e10 in the first row, then 1e20, -1e20, 3e38, infinity, -infinity and NaN.

`metal.luau`, `metal-half.luau`: `VertexColor` 1, 2, 3, 6, 12 and -3 under a sky and the sun, `EnvironmentSpecularScale` 1 and 0.5. A row each: `Metal`, `DiamondPlate`, `Foil`, `CorrodedMetal`, `SmoothPlastic`.

- `*-studio-1.png`, `*-studio-2.png`: Studio 0.751.0.7511605, graphics quality level 21, a play test's client, two separate sessions. `tint` and `far` differ by one level in 275 and 105 pixels, `bright` and the metals by up to 2 levels. In `bright-materials` and `changes` particles in cells without a `VertexColor` differ by up to 167 levels. Each script is a ModuleScript that a LocalScript requires and calls with `{ Hold = <number in the file name> }`.
- `*-main.png`: r-object 250af4b5. `*-change.png`: with the change.
- `compare.png`: some of the cells side by side.
