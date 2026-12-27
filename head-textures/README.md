# A character's classic Head under textures with clear texels

`textures.luau` (a function of a table `Context`, here with `L = 0`): three pictures (a face, a white one, a gradient), four rows each: R15 FileMesh, R6 FileMesh, R15 Head, a FileMesh on a part alone. Columns: `VertexColor` (1, 1, 1), (1, 0.5, 0.25), (0.2, 0.4, 1) and (2, 2, 2), each at `Transparency` 0, 0.00001, 0.005 and 0.5; the last two are Neon and Metal under the second `VertexColor`.

`vertex-color-bytes.luau` (`L = 0`): the same three pictures on R15, R6 and a part alone, nine `VertexColor`s with channels from -1e10 to 1.5, each at `Transparency` 0, 0.00001 and 0.5. With `P = true` each head gets the bytes the rule `floor(256 x)`, at most 255, mod 256 makes of them instead. `vertex-color-bytes-studio-as-bytes.png` is that one.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions (of `vertex-color-bytes` one, with the editor's axis lines in it)
- `*-studio-client.png`: a play test's client

r-object at the same size and camera (`eye` 0, 513.7, 60, looking along -Z, `fov` 25.5), `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`:

- `*-main.png`: main at cfe5422f
- `*-this-change.png`: with the change

The pictures are cropped to the heads. `compare.png` puts some of them side by side. The head mesh and the pictures on it are ones Studio comes with, loaded by the scripts and not copied here.
