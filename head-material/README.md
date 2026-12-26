# A character's classic Head by its Material

Each script is a function of a table `Context`: `L = 1` turns every light off but the sun (`heads-sun`, `all-materials`), `L = 0` keeps the sky and the ambient light (`heads-day`). The sun is behind the camera and the heads lean back, so that its highlight is on every one.

`heads.luau`: columns are Plastic, SmoothPlastic, Neon, Glass, ForceField, Metal, DiamondPlate, Foil and Sand at `Transparency` 0, then at 0.5. Rows:

1. R15, `MeshType` Head
2. R15, FileMesh
3. R15, FileMesh with a `TextureId`
4. R15, Head with a `TextureId`
5. R6, FileMesh
6. R6, FileMesh with a `TextureId`
7. on a part alone, FileMesh with a `TextureId`
8. on a part alone, Head
9. to 12. with a black `Decal`: R15 Head, R6 Head, R15 FileMesh with a `TextureId`, a Head on a part alone

`all-materials.luau`: 43 materials in grey, three rows each: R15 FileMesh with a `TextureId`, the same on a part alone, R15 Head, R6 Head.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client

r-object at the same size and camera (`eye` 0, 513.7, 60, looking along -Z, `fov` 25.5), `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`:

- `*-main.png`: main at 0137844b
- `*-this-change.png`: with the change

The pictures are cropped to the heads. `compare.png` puts some of them side by side. The head mesh and the pictures on it are ones Studio comes with, loaded by the scripts and not copied here.
