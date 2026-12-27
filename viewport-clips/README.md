# What holds a ViewportFrame cuts its world

`clips.luau`, for the command bar of an empty place, makes 39 cells in a `ScreenGui`, 10 to a row, counted from 1 along the rows. In each a `ViewportFrame` of two blocks lies partly outside the green element that holds it. 1 to 13: clipping `Frame`s, also in one another and turned; 14 to 20: `ScrollingFrame`s, with and without bars, and holders a layout places; 21 to 30: `CanvasGroup`s; 31 to 39: `UIPadding`, borders, a button, a `Folder`, groups and lists in one another.

`bars.luau` makes 32 cells the same way. 1 to 20: which bars a `ScrollingFrame` shows by its canvas, `ScrollingDirection`, `ScrollingEnabled`, a `UIScale`, the padding of its parent and its own, and `AutomaticCanvasSize`; 21 to 32: turned holders and frames, also ones a layout places.

`global.luau` fills 24 frames under `ZIndexBehavior` Global, where a `CanvasGroup` is a plain `Frame` and cuts nothing: 1 to 20 in one to three groups in one another, 21 to 24 partly outside a clipping `Frame`, a group, a half faded group, and a clipping `Frame` in one.

`canvas-position-under-a-scale.luau` prints how far a `CanvasPosition` moves a `ViewportFrame` in a `ScrollingFrame` under a `UIScale`, and what its bars leave. `canvas-position-under-a-scale.txt` holds what it printed: a `UIScale` doesn't change `CanvasPosition`, and does change the `UIPadding`.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client

(`canvas-position-under-a-scale` in Edit mode and on a play test's client, in one session)

r-object with r-engine at 75df4382 and r-interface 0.33.0, at 3418 x 1553 (`--size 3418x1553@1.25`), scaled down (bilinear) to the captures' 2734 x 1242:

- `*-main.png`: main at 443b1f40
- `*-this-change.png`: with the change

The screen's scale is 1.25 here: Studio draws its view at 3418 x 1553, and the capture is that picture scaled down.

Pixels of the cells (57,600 each) that are more than 12 of 255 from Studio's first take in at least one channel, and the mean of that difference:

| scene | main | this change | Studio's second take | Studio's client |
| --- | --- | --- | --- | --- |
| `clips` | 301,333 (10.5) | 160,689 (3.2) | 0 (0.0), 37 cells | 0 (0.0) |
| `bars` | 621,810 (47.5) | 55,612 (2.9) | 0 (0.0) | 0 (0.0) |
| `global` | 135,133 (3.6) | 126,237 (2.8) | 0 (0.0) | 0 (0.0) |

Cells 1 and 28 of the second take of `clips` are not compared: their parts had not loaded yet when it was captured. The other 37 are equal.

What is left:

- `clips` 3 to 5, 18, 23, 27 and 28: half faded frames, and frames without a background. Studio draws the background into the frame's picture first.
- `clips` 23, 36 and 38: a `CanvasGroup` doesn't fade the world.
- `clips` 11 and 12, `bars` 21 and 31: a world doesn't turn with a turned holder.
- `bars` 4 and 5: r-interface doesn't draw the bars of a `ScrollingFrame` with `ScrollingEnabled` off. The world ends where they take room.
- `bars` 13: Studio shows 148 pixels of the world each way, without a bar, and r-object 160. Not explained.
- `bars` 32: what a `UITableLayout` places inside a row isn't cut to its cell.
- `global` 9 and 11 to 20: half faded frames and frames without a background, as in `clips`.
- Elsewhere the edges of the parts and of the cells.

`compare-clips.png` shows cells 1, 2, 8, 9, 14, 15, 18, 21, 29, 35 and 11, `compare-bars.png` cells 1, 2, 4, 9, 17, 20, 22, 24, 27, 13 and 21.

The pictures are cropped to the cells.
