# The background of a ViewportFrame

Six scripts, each for the command bar of an empty place. Each but `turned-boards` makes 40 `ViewportFrame`s in a `ScreenGui`, 10 to a row, counted from 1 along the rows.

- `fades.luau`: a block, a see-through one, a `Neon` one and a ball in each frame. 1 to 10: `BackgroundTransparency`, `ImageTransparency` and `ImageColor3`; 11 to 20: a corner, a stroke, a gradient, a scale, an aspect ratio, a child; 21 to 30: turned frames and frames in a `CanvasGroup`; 31 to 40: `FieldOfView` and sizes
- `glass.luau`: 1 to 20: 49 panels, mostly of `Glass`, turned 0 to 77 degrees, in frames whose background is clear, before a green board; 14 to 16 have a half clear one. 21 to 28: a mesh or a texture that doesn't load; the other cells are empty
- `borders-and-shapes.luau`: 1 to 15: a border by `BorderMode`; 16 to 24: a `UIStroke` by `BorderStrokePosition`; 25 to 27: corners of four radii; 28 to 35: `UIGradient`s of each kind; 36 to 40: a border or a stroke with a corner, a turn or a fade
- `turned-edges.luau`: the edges of a frame's background and of its world, a wall that fills the frame. 1 to 20: turned 20 and 7 degrees, without and with a `UICorner`, before an opaque, a half clear and a clear background; 21 to 26: faded and tinted; 27 to 30: turned 45 and 90 degrees; 31 to 34: in a turned `Frame`; 35 and 36: with a border and a `UIStroke`; 37 to 40: not turned
- `turned-boards.luau`: the same edges on two boards seen at an angle, 10 frames in a `SurfaceGui` on each, some with a corner or a turn of their own
- `vertex-alpha.luau`: a flat white mesh over green, 1 to 6: at vertex alpha 0, 0.5 and 1 before `BackgroundColor3` (200, 100, 50) at `BackgroundTransparency` 0 and 1. 7 to 15: other alphas, and a half clear background; 16 to 24: faded and tinted; 25 to 30: a block behind it; 31 to 36: at `Transparency` 0.5; 37 to 40: a darker mesh

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client

r-object with r-engine at 75df4382 and r-interface 0.33.0, at 3418 x 1546 (`--size 3418x1546@1.25`; all but `fades` and `glass` at 3418 x 1553), scaled down (bilinear) to the captures' 2734 x 1236 (1242):

- `*-main.png`: main at 6eecf348
- `*-this-change.png`: with the change

The screen's scale is 1.25 here: Studio draws its view at that size, and the capture is that picture scaled down.

Pixels of the frames (57,600 each; of the two boards, 772,339, in `turned-boards`) that are more than 12 of 255 from Studio's first take in at least one channel, and the mean of that difference:

| scene | main | this change | Studio's second take | Studio's client |
| --- | --- | --- | --- | --- |
| `fades` | 260,810 (4.7) | 48,375 (1.7) | 0 (0.0) | 0 (0.0) |
| `glass` | 610,718 (38.0) | 188,081 (6.7) | 2,709 (0.1) | 2,707 (0.1) |
| `borders-and-shapes` | 697,405 (10.1) | 134,278 (2.8) | 0 (0.0) | 0 (0.0) |
| `turned-edges` | 135,333 (4.9) | 33,785 (2.0) | 0 (0.0) | 0 (0.0) |
| `turned-boards` | 19,533 (1.7) | 5,559 (1.2) | 0 (0.0) | 0 (0.0) |
| `vertex-alpha` | 639,745 (30.3) | 8,511 (0.3) | 0 (0.0) | 0 (0.0) |

What is left:
- `fades`, 25 and 26: the fade and the tint of the `CanvasGroup` round the frame, a separate change
- `glass`, 1 to 20: the white rims and highlights of `Glass` and what `Reflectance` mirrors, a separate change
- `glass`, 24, 25 and 28: what stands in for a texture or a mesh that doesn't load
- `borders-and-shapes`, 1 to 3: a border of 12.5 pixels on the screen, one pixel off on some sides
- `borders-and-shapes`, 25 to 34: corners of several radii, and gradients that aren't plain linear ones, shape the background but not the world
- `turned-edges`, 31 to 34: what a turned `Frame` holds, as on main; 35: a border of 7.5 pixels on the screen, one pixel off
- edges

The pictures are cropped to the frames, or to the boards. `compare.png` shows `fades` 1, 3, 5 and 7, `glass` 1, 5 and 15, `borders-and-shapes` 4, 19 and 13, `fades` 25 and `borders-and-shapes` 29. `compare-edges.png` shows corners of `turned-edges` 1, 6 and 5 (four times as large), `vertex-alpha` 1, 2, 3 and 5, and a corner of the second frame of `turned-boards` (eight times).
