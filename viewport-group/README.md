# A ViewportFrame in a CanvasGroup

`groups.luau`, for the command bar of an empty place, makes 30 frames of 240 pixels in a `ScreenGui`, 10 to a row, counted from 1 along the rows: `CanvasGroup`s, most of them half faded, with a `ViewportFrame` of two blocks and other elements over, under and round it.

`nests.luau` and `global.luau` fill 24 frames each: 1 to 10, one to three groups in one another, faded and tinted; 11 to 20, the same without a background; 21 to 24, with what cuts them. `global.luau` is the same under `ZIndexBehavior` Global.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the script and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client

r-object with r-engine at 75df4382 and r-interface 0.33.0, at 3418 x 1546 (`--size 3418x1546@1.25`; `nests` and `global` at 3418 x 1553), scaled down (bilinear) to the captures' 2734 x 1236 (1242):

- `*-main.png`: main at 443b1f40
- `*-this-change.png`: with the change, which includes "A ViewportFrame's background is part of its picture"

The screen's scale is 1.25 here: Studio draws its view at that size, and the capture is that picture scaled down.

Pixels of the frames (57,600 each) that are more than 12 of 255 from Studio's first take in at least one channel, and the mean of that difference:

| scene | main | this change | Studio's second take | Studio's client |
| --- | --- | --- | --- | --- |
| `groups` | 267,960 (9.1) | 39,069 (1.9) | 0 (0.0) | 2,549 (0.1) |
| `nests` | 400,926 (21.8) | 205 (0.4) | 0 (0.0) | 0 (0.0) |
| `global` | 135,133 (3.6) | 338 (0.4) | 0 (0.0) | 0 (0.0) |

What is left:
- `groups`, 15: a turned group doesn't turn the world
- `groups`, 17: a `UIGradient` on the group doesn't reach the world
- `groups`, 7 and 14, and faintly in all faded groups: the group's own background shows a little through the world
- `groups`, 6 and 20: the text is 4 pixels larger in Studio, because the PC's Preferred Text Size was Large
- edges

The pictures are cropped to the frames. `compare.png` shows `groups` 2, 3, 7, 8, 10 and 19, `nests` 4, 18 and 24, `global` 9, and `groups` 14 and 17.
