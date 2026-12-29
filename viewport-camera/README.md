# The view a ViewportFrame draws through

A block 12 studs in front of the view, seen through frames that Studio saved (`saved.rbxm`, made by `make-saved.luau`), and through copies and frames without a `CurrentCamera` (`copies.luau`).

Studio 0.751.0.7511605, unmodified, new empty places, graphics quality level 21, documented screen capture:

- `studio-saved-edit.png`: `saved.rbxm` in `StarterGui`, Edit mode
- `studio-saved.png`: the same on a play test's client, in another session
- `studio-copies.png`: `copies.luau` on that client

r-object a576b222, r-engine 75df4382:

- `r-object-saved.png`: `r-object render r-object-saved.luau --mount "ReplicatedStorage/Saved=saved.rbxm" --offline --no-service --size 2734x1236@1 --time 1 --camera '{"mode":"lookAt","eye":[0,5000,0],"target":[0,5000,-10],"fov":70}'`
- `r-object-copies.png`: the same command with `copies.luau`, without `--mount`

The pictures are cropped to the frames.

What `SerializationService:SerializeInstancesAsync` wrote for frames whose camera stands at (0, 0, 12) with a `FieldOfView` of 40, read back with rbx-dom:

| frame | `CameraCFrame` | `CameraFieldOfView` |
| --- | --- | --- |
| `CurrentCamera` never set | identity | 1.2217306 (70 degrees) |
| `CurrentCamera` set | (0, 0, 12) | 0.6981317 (40 degrees) |
| its camera moved to (6, 8, 16) and `FieldOfView` 60 | (6, 8, 16) | 1.0471976 (60 degrees) |
| a clone, made before that move | (0, 0, 12) | 0.6981317 |
| a clone of a clone | (0, 0, 12) | 0.6981317 |
| `CurrentCamera` set, then nil | identity | 1.2217306 |
| a clone, `CurrentCamera` set to nil again (it is nil already) | (0, 0, 12) | 0.6981317 |
| a clone, `CurrentCamera` set, then nil | identity | 1.2217306 |
| its camera moved to (6, 8, 16), then destroyed | (6, 8, 16) | 0.6981317 |
| a server's frame, on the client (`CurrentCamera` reads nil there) | the server's camera, and follows it | the same |

Which cameras a frame goes on following (`followed.luau`, Studio's Edit mode, two sessions): its camera stands at (0, 0, 12) with a `FieldOfView` of 40 and is written to (3, 3, 3) and 50 at the end.

| camera | `CameraCFrame` | `CameraFieldOfView` |
| --- | --- | --- |
| moved to (6, 8, 16), destroyed while it is the `CurrentCamera`, then written, in the same frame or later | (6, 8, 16) | 40 degrees |
| destroyed first, then given as `CurrentCamera`, then written | (3, 3, 3) | 50 degrees |
| unparented, then written | (3, 3, 3) | 50 degrees |
| the `CurrentCamera` of two frames | (3, 3, 3) in both | 50 degrees |
| another camera, at (6, 8, 16) with 60, given in its place before the write | (6, 8, 16) | 60 degrees |
| destroyed, then `CurrentCamera` set to nil | identity | 70 degrees |
