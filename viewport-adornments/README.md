# Adornments in a ViewportFrame

`adornments.luau`, for the command bar of an empty place, makes 20 `ViewportFrame`s of 240 pixels in a `ScreenGui`, 10 to a row, counted from 1 along the rows. Each holds one part of 3 x 3 x 3 studs with one adornment.

- 1 to 13: `SelectionBox`, `SelectionSphere`, `SurfaceSelection`, `Handles`, `ArcHandles`, `BoxHandleAdornment`, `SphereHandleAdornment`, `CylinderHandleAdornment`, `ConeHandleAdornment`, `LineHandleAdornment`, `ImageHandleAdornment`, `WireframeHandleAdornment`, and an `Attachment` with `Visible` on
- 14 and 15: a `SelectionBox` and a `BoxHandleAdornment` parented to the frame
- 16 to 18: a `SelectionBox` on a part at `Transparency` 1, in a `WorldModel`, on a `Model`
- 19 and 20: `AlwaysOnTop`

Studio shows the part alone in all of them, and nothing in 16.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, production release channel, driven by the script and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client

r-object with r-engine at 75df4382 and r-interface 0.33.0, at 3418 x 1553 (`--size 3418x1553@1.25`), scaled down (bilinear) to the captures' 2734 x 1242:

- `*-main.png`: main at a576b222
- `*-this-change.png`: with the change

The screen's scale is 1.25 here: Studio draws its view at 3418 x 1553, and the capture is that picture scaled down.

Pixels of the 20 frames (1.2 million) that are more than 12 of 255 from Studio's first take in at least one channel, and the mean of that difference:

| | main | this change | Studio's second take | Studio's client |
| --- | --- | --- | --- | --- |
| `adornments` | 76,532 (10.4) | 9,620 (0.4) | 0 (0.0) | 3,129 (0.1) |

What is left are the edges of the parts, about 500 pixels a frame.

The pictures are cropped to the frames.
