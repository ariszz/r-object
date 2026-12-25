# Which Material a Decal shines by

`materials.luau` builds 20 parts at `Transparency` 1 with black `Decal`s, under the sun alone. Columns are the part's `Material`: SmoothPlastic, Plastic, Neon, Sand, Fabric. Rows: a `Part` of `Shape` `Ball`; the same ball as a `SpecialMesh` of type `FileMesh`; that one with a `TextureId`; a `SpecialMesh` of type `Head`. The ball's mesh and the white picture are ones Studio comes with, loaded by the script and not copied here.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the script and the documented screen capture:

- `studio-edit-1.png`, `studio-edit-2.png`: Edit mode, two separate sessions
- `studio-client.png`: a play test's client

All three are alike to the level.

r-object at the same size and camera (`eye` 0, 1000, 60, looking along -Z, `fov` 24), `--set Lighting.LightingStyle=1`:

- `main.png`: main at 91d05d7b
- `this-change.png`: with the change

The pictures are cropped to the parts. `compare.png` puts them side by side.

`all-materials.luau` puts black and grey `Decal`s over 43 materials (SmoothPlastic twice), each on a `FileMesh` ball and, below it, on a `Part` of `Shape` `Ball`, with the sky and the ambient light (`fov` 30, `eye` 0, 2000, 60; r-object also with `--set Lighting.PrioritizeLightingQuality=true`). One Edit mode take: `all-materials-studio.png`, beside `all-materials-main.png` and `all-materials-this-change.png`.
