# The view a ViewportFrame draws through

A block 12 studs in front of the view, seen through frames that Studio saved (`saved.rbxm`, made by `make-saved.luau`), and through copies and frames without a `CurrentCamera` (`copies.luau`).

Studio 0.751.0.7511605, unmodified, new empty places, graphics quality level 21, documented screen capture:

- `studio-saved-edit.png`: `saved.rbxm` in `StarterGui`, Edit mode
- `studio-saved.png`: the same on a play test's client, in another session
- `studio-copies.png`: `copies.luau` on that client

r-object a576b222, r-engine 75df4382:

- `r-object-saved.png`: `r-object render r-object-saved.luau --mount "ReplicatedStorage/Saved=saved.rbxm" --offline --no-service --size 2734x1236@1 --time 1 --camera '{"mode":"lookAt","eye":[0,5000,0],"target":[0,5000,-10],"fov":70}'`
- `r-object-copies.png`: the same command with `copies.luau`, without `--mount`

r-object with the change that reads `CameraFieldOfView` in radians, the same commands:

- `r-object-saved-this-change.png`, `r-object-copies-this-change.png`
- `compare-this-change.png`: Studio, main (a576b222) and this change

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
