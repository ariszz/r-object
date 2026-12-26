# Materials on SpecialMeshes

Six scripts, each for the command bar of an empty place. Put an image id for `rbxassetid://YOUR_IMAGE` in `variant.luau`.

| script | what it shows |
| --- | --- |
| `types.luau`, `types-far.luau` | six `MeshType`s, `BlockMesh` and `CylinderMesh` in four `Material`s, each over the plain part of that shape; the same 7,800 studs from the origin |
| `scales.luau` | `Size`, `Scale` and `Offset`, each over the plain part of the size it draws at |
| `looks.luau` | thirteen `Material`s on a `Brick`, a `Sphere`, a `Head` and a `FileMesh` |
| `variant.luau` | a `MaterialVariant` |
| `cylinder.luau` | a `CylinderMesh` from four sides in two `Material`s, each beside `Cylinder` parts stood up in eight ways |

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client, for all but `variant`

`types-far` was taken once, in Edit mode.

r-object at the same size and camera, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`, with r-engine at 75df4382:

- `*-main.png`: main at a576b222
- `*-this-change.png`: with the change, in a build that has seven other changes merged in, each a PR of its own

Pixels more than 60 of 255 away from Studio's:

| scene | main | this change | Studio's two sessions |
| --- | --- | --- | --- |
| `types` | 9,032 | 53 | 0 |
| `types-far` | 9,042 | 68 |  |
| `scales` | 23,342 | 8 | 0 |
| `looks` | 8,948 | 7,720 | 3,215 |
| `cylinder` | 4,046 | 46 | 0 |

In `looks` most of it is the placement of the organic materials, which changes between two sessions of Studio too. One material gets worse there: `CorrodedMetal` at `Reflectance` 0.5 goes from about 3,800 such pixels to 5,800. r-object draws that as a mirror, on a plain part as well, and these shapes now do the same. `variant.luau` has no pictures of r-object: a script may not set a `MaterialVariant`'s maps there.

The pictures are cropped to the scene.
