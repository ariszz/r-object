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

## A view that both sides write

`both-sides/` (Rojo builds the place), a play test's server and client, two sessions. The server gives each frame a camera at (0, 0, 12) with a `FieldOfView` of 40. A client's script then gives its copy a camera of its own at (1, 2, 3) with 60, and after that the server writes:

| the server writes | `CameraCFrame` on the client | `CameraFieldOfView` there |
| --- | --- | --- |
| its camera's `CFrame`, (6, 8, 16) | (6, 8, 16) | 60 degrees |
| its camera's `FieldOfView`, 50 | (1, 2, 3) | 50 degrees |
| both | (6, 8, 16) | 50 degrees |
| `CurrentCamera`, another at (6, 8, 16) with 40 | (6, 8, 16) | 60 degrees |
| `CurrentCamera`, another at (0, 0, 12) with 50 | (1, 2, 3) | 50 degrees |
| `CurrentCamera`, another with the same view | (1, 2, 3) | 60 degrees |
| the same `CFrame` again | (1, 2, 3) | 60 degrees |
| `CurrentCamera`, nil | identity | 70 degrees |
| its camera's `CFrame`, then the client's camera moves to (9, 9, 9) | (9, 9, 9) | 60 degrees |
| the frame's `Parent`, `ServerStorage` and back, its camera left alone | (0, 0, 12) | 40 degrees |
| the same, its camera moved to (6, 8, 16) meanwhile | (6, 8, 16) | 40 degrees |

`Changed` on the client's frames names `Parent` for the last two and nothing else.

A `FieldOfView` of 40.4 and one of 40.40000534057617 both read 40.400001525878906. The frame takes 0.70511305 and 0.7051131 radians, and the second write fires `Changed` for `FieldOfView`, `DiagonalFieldOfView` and `MaxAxisFieldOfView` again (`angle.luau`).

`rojo build` 7.8.0 writes a `Rojo_Target_CurrentCamera` attribute's reference to the place as `CurrentCamera`. Studio reads it as nil, in Edit mode and on a play test's server and client, and the frame keeps the view of the file (`FromFile`).
