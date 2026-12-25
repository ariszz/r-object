# Decals of see-through parts at one place

`zindex.luau`, for the command bar of an empty place, puts a red and a blue `Decal`, each half see-through, on two parts of `Transparency` 1. The ball's mesh and the white picture are ones Studio comes with, loaded by the script and not copied here.

- Rows: red's `Decal` at `ZIndex` 5 and blue's at 1, on a `SpecialMesh` of type `FileMesh`, both parts on one centre; the same on `Block`s; the meshes again with red's part 0.01 studs further away; the meshes on one centre with both `Decal`s at `ZIndex` 1.
- Columns: red's part larger, made first and then made second; blue's part larger, the same two.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the script and the documented screen capture:

- `zindex-studio-edit-1.png`, `zindex-studio-edit-2.png`: Edit mode, two separate sessions
- `zindex-studio-client.png`: a play test's client

The three are the same to the pixel. The scene draws 32 see-through things on purpose: with a 33rd in view, Studio turned round two of the four pairs of one `ZIndex` (the last row).

r-object at the same size and camera (`eye` 0, 2000, 60, looking along -Z, `fov` 16), `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`:

- `zindex-main.png`: main at 91d05d7b
- `zindex-this-change.png`: with the change

The pictures are cropped to the parts. `compare.png` puts them side by side.
