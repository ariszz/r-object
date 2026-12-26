# Reflections in a ViewportFrame

Six scripts, each for the command bar of an empty place. Each makes 40 `ViewportFrame`s (`sides` 20) of 240 pixels in a `ScreenGui`, 10 to a row, counted from 1 along the rows.

| script | what it shows |
| --- | --- |
| `light-and-sky.luau` | 1 to 20: panels seen head-on, a row each of `SmoothPlastic` (black, white, tan), white `Metal` and `Glass` (black, white, tan), with `Reflectance` 0 to 1 from left to right, under ten settings of the frame's light without a `Sky` and ten with one. 21 to 40: balls of `Glass` at five steps of `Transparency` and of `Reflectance` 0.5 |
| `turned.luau` | 49 panels turned by 0 to 77 degrees round the vertical axis, over black |
| `turned-behind.luau` | the same over a coloured background, with `Reflectance`, and under a `Sky` that is white above and black round |
| `materials.luau` | four sets of materials under ten settings of the frame's light |
| `kinds.luau` | meshes, `SurfaceAppearance`s, decals, order, holders |
| `sides.luau` | 1 to 6: a double-sided sheet of `Glass` seen from the front and from behind; 7 to 10: vertex alpha and clear texels on it; 11 and 12: `Reflectance` from -1 to 2; 13: dark and light `Metal`; 14 to 20: very long `LightDirection`s |

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client

Some of these sessions ran on a test release channel of the same version. `materials` and `turned-behind` were repeated on the production channel: the same but for the materials' random offsets.

r-object with r-engine at 75df4382 and r-interface 0.33.0, at 3418 x 1546 (`--size 3418x1546@1.25`; `sides` at 3418 x 1553), scaled down (bilinear) to the captures' 2734 x 1236 (1242):

- `*-main.png`: main at 443b1f40
- `*-this-change.png`: with the change, which includes "A ViewportFrame's background is part of its picture"

The screen's scale is 1.25 here: Studio draws its view at that size, and the capture is that picture scaled down.

Pixels of the frames (57,600 each) that are more than 12 of 255 from Studio's first take in at least one channel, and the mean of that difference:

| scene | main | this change | Studio's second take | Studio's client |
| --- | --- | --- | --- | --- |
| `light-and-sky` | 1,207,946 (27.9) | 114,506 (3.0) | 13 (0.1) | 13 (0.1) |
| `turned` | 786,500 (16.4) | 12,795 (1.4) | 0 (0.0) | 0 (0.0) |
| `turned-behind` | 1,017,109 (31.2) | 27,355 (1.8) | 0 (0.1) | 0 (0.1) |
| `materials` | 417,985 (10.3) | 127,041 (3.4) | 58,856 (1.0) | 55,874 (0.9) |
| `kinds` | 112,794 (3.1) | 23,143 (1.6) | 8 (0.0) | 0 (0.0) |
| `sides` | 337,777 (20.7) | 159,923 (9.9) | 0 (0.1) | 0 (0.1) |

What is left:
- `sides`, 7 to 10: vertex alpha and clear texels on a mesh of `Glass`. See-through `Glass` (8 to 10) ignores both, as on main. 9 and 10 are further from Studio than on main, where such `Glass` was nearly invisible
- `sides`, 13: white and grey `Metal`, a little lighter than in Studio, as on main
- `sides`, 16 to 19: a `LightDirection` too long to have a length, a separate change
- `light-and-sky`, 14 to 16, 19 and 32: a `Sky` made of a UI image of 2 x 7 pixels. Its light on a part is 0.62 of r-object's in Studio, though its reflection is alike. White and default skies match
- `materials`, 9, 19, 29 and 39: `LightDirection` (0, 0, 0), a separate change
- `materials`, 11 to 30: the random offsets of the materials' textures
- `kinds`, 34 and 35: a `SelectionBox` and handles, which Studio draws none of in a frame, a separate change

The pictures are cropped to the frames. `compare.png` shows `light-and-sky` 3, 17, 23 and 33, `turned` 27 and 35, `turned-behind` 8 and 32, `materials` 14 and 32, and `sides` 3 and 9.
