# ViewportFrames in a SurfaceGui or BillboardGui

`boards.luau` is a ModuleScript for an empty place. Each board holds, from the left, a `ViewportFrame` (an orange block on blue), an `ImageLabel` and a `Frame`. Run `require(module)("edit")` in the command bar. In a play test run `"server"` on the server, then `"client"` on the client. Boards are counted from 1 along the rows; their names in the script say what each one is.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, documented screen capture:

- `studio-edit-1.png`, `studio-edit-2.png`: Edit mode, two separate sessions
- `studio-client.png`: a play test's client

r-object a576b222 with `r-object-boards.luau`, r-engine 75df4382:

- `r-object-edit.png`: the same boards as Edit mode
- `compare-edit.png`: both, one above the other

The pictures are cropped to the boards.
