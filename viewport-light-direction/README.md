# A ViewportFrame's LightDirection without a length

`direction.luau`, for the command bar of an empty place, makes 10 `ViewportFrame`s of 240 pixels in a row in a `ScreenGui`, each with a ball and a box, under these `LightDirection`s: `(0, 0, 0)`; 0.1, 0.01, 0.001, 0.0001, 0.00001, 1e-7 and 1e-20 along Z; 1000 along Z; `(-1, -1, -1)`, the default.

In Studio the first and those from 0.001 down look like the last: setting the property to so short a vector makes it `(-1, -1, -1)`, as reading it back shows. The script's last lines print that for the limit, along Z:

| set | read back |
| --- | --- |
| 0 | `-1, -1, -1` |
| 0.0031622 | `-1, -1, -1` |
| 0.0031623 | `0, 0, 0.003162299981340766` |
| 1e20 | `0, 0, 100000002004087730000` |
| infinity | `0, 0, inf` |

A frame lit along Z by 1e20 or 3e38 looks like one lit by 1. One with an infinite direction draws its parts black. (Both seen in another scene, not in this script.)

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, production release channel, driven by the script and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client

r-object with r-engine at 75df4382 and r-interface 0.33.0, at 3418 x 1553 (`--size 3418x1553@1.25`), scaled down (bilinear) to the captures' 2734 x 1242:

- `*-main.png`: main at 443b1f40
- `*-this-change.png`: with the change

The screen's scale is 1.25 here: Studio draws its view at 3418 x 1553, and the capture is that picture scaled down.

Pixels of the 10 frames (0.6 million) that are more than 12 of 255 from Studio's first take in at least one channel, and the mean of that difference:

| | main | this change | Studio's second take | Studio's client |
| --- | --- | --- | --- | --- |
| `direction` | 32,352 (5.3) | 5,275 (0.5) | 0 (0.0) | 1,726 (0.2) |

What is left are the edges of the balls and boxes: 372 to 615 pixels a frame, as in the frames whose direction main reads right.

The pictures are cropped to the frames. `compare.png` shows frames 1 to 4, one of 5 to 8, which look alike, 9 and 10.
