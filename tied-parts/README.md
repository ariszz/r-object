# See-through parts at one place

Which of two see-through parts on one centre is on top. Two scripts, each for the command bar of an empty place. The ball's mesh of the last row is one Studio comes with, loaded by the script and not copied here.

- `order.luau`: 16 pairs of a red and a blue part, one 1.4 times the other's size. Rows: `SmoothPlastic` blocks and balls, `Neon` balls, flat `FileMesh`es. Columns: red larger, red made first and then blue made first; blue larger, the same two.
- `crossed.luau`: r-object's `sorting/crossed-SmoothPlastic` panes, of one size. Columns: red at 45 degrees made first, then blue at -45; blue first; red first with the turns swapped; blue first with the turns swapped.

`REBUILD` at the top of each builds the scene twice: `"frame"` destroys the first one in the frame that builds the second, `"pause"` half a second before.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client
- `*-frame.png`, `*-pause.png`: the same with `REBUILD`

The takes of one kind agree on every pair. `order.luau` draws 32 see-through parts on purpose: with a 33rd in view, some pairs at one place turn round in Studio.

r-object at the same size and camera (`eye` 0, 2000, 60, looking along -Z, `fov` 16 and 10), `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`:

- `*-main.png`: main at 91d05d7b

The pictures are cropped to the parts. `compare.png` puts them side by side.
