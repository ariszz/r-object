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

## What of a client's own camera changes the view

`client-changes/` (Rojo builds the place), a play test's server and client, two sessions. The frames start as above. The server then moves its camera to (6, 8, 16) and gives it a `FieldOfView` of 50, so the client's frame has that view. After that a script on the client changes something of its own camera, which is still at (1, 2, 3) with 60 (`read.luau` reads the views from a plugin's thread between the steps):

| the client's script | `CameraCFrame` on the client | `CameraFieldOfView` there |
| --- | --- | --- |
| writes nothing | (6, 8, 16) | 50 degrees |
| `FieldOfView`, 30, or `MaxAxisFieldOfView`, 30 | (1, 2, 3) | 30 degrees |
| `CFrame`, (9, 9, 9) | (9, 9, 9) | 60 degrees |
| `Focus`, `Name`, `CameraType`, `CameraSubject`, `HeadScale` or `Archivable` | (1, 2, 3) | 60 degrees |
| `Parent` nil, or `Destroy` | (1, 2, 3) | 60 degrees |
| an attribute or a tag | (1, 2, 3) | 60 degrees |
| the `CFrame`, `FieldOfView`, `Focus`, `Parent` or `CurrentCamera` it has already | (6, 8, 16) | 50 degrees |
| a child in the camera, another `Parent` for the camera's folder, the frame's `Size` | (6, 8, 16) | 50 degrees |

Where the server only moves its camera, a `FieldOfView` of 30 written on the client brings back the client's `CFrame` too: (1, 2, 3), 30 degrees. The other way round, a server's `FieldOfView` and then a client's `CFrame`, both are the client's again: (9, 9, 9), 60 degrees.

## What a camera's change costs with many frames

`client-changes/cost.luau`, required on a play test's client and on its server: microseconds a write, the middle one of nine runs, two sessions each. The camera and the frames are in no parent.

| frames that look through the camera | `CFrame` | `FieldOfView` | `Focus` |
| --- | --- | --- | --- |
| 0 | 0.24, 0.26 / 0.31, 0.29 | 0.31, 0.36 / 0.32, 0.28 | 0.22, 0.19 / 0.23, 0.22 |
| 1 | 0.38, 0.36 / 0.49, 0.41 | 0.52, 0.47 / 0.69, 0.47 | 0.23, 0.31 / 0.30, 0.28 |
| 10 | 1.03, 1.29 / 1.08, 1.09 | 1.31, 1.33 / 1.30, 1.62 | 0.32, 0.37 / 0.39, 0.39 |
| 100 | 7.5, 8.5 / 8.7, 8.7 | 8.0, 9.8 / 10.3, 11.1 | 1.3, 1.4 / 1.7, 1.8 |
| 1,000 | 72, 81 / 80, 81 | 86, 88 / 84, 89 | 14, 13 / 12, 14 |
| 10,000 | 2,174, 1,704 / 1,754, 1,739 | 2,078, 1,920 / 1,923, 1,955 | 148, 142 / 142, 178 |

Client's two sessions / server's two.

## Frames that go to ServerStorage and come back

`away-and-back/` (Rojo builds the place), a play test's server and client, `SignalBehavior` Deferred. The client's script gives the server's frames a camera of its own at (1, 2, 3) with 60 degrees, the server takes them to `ServerStorage` and brings them back, and the client then gives its cameras a `FieldOfView` of 30. While that runs, `read.luau` runs in a plugin's thread on the client. `output.txt` is what the client's script printed (its first two lines name the session).

| the server's frame | the client's `CurrentCamera` after | the view there | after the client's `FieldOfView` of 30 |
| --- | --- | --- | --- |
| never given a camera | the client's | identity, 70 degrees | (1, 2, 3), 30 degrees |
| given one, then nil before the client's, or while it was away | the client's | identity, 70 degrees | (1, 2, 3), 30 degrees |
| given one at (0, 0, 12) with 40 degrees, before or while it was away | the client's | (0, 0, 12), 40 degrees | (1, 2, 3), 30 degrees |
| never given one, moved between folders of `ReplicatedStorage` | the client's | (1, 2, 3), 60 degrees | (1, 2, 3), 30 degrees |

`Changed` on the client's frames names `Parent`, once as they leave and once as they come back, and nothing else. A `Part` and a `Frame` that take the same way have the server's values again for all the client's script changed, also where the server never wrote them, each with its `Changed` before `Parent`'s, and the client's attribute is gone.

## The events of a client's own camera

`written/` is `both-sides/` and `client-changes/` in short, with what `Changed` of the client's frame and of its own camera names after each step, and the two close angles (run as `away-and-back/`). `output.txt` is what the client's script printed (its first two lines name the session).

## Recordings of close angles

`recordings/angles.luau`: a block that fills half the height of the view at its camera's angle, recorded by r-engine 7f4df66b (degrees, `angles-main.png`) and with the change (radians, `angles-change.png`), and drawn by r-object 0.36.0. How much of the view's height it takes:

| `FieldOfView` | recorded in degrees | recorded in radians |
| --- | --- | --- |
| 1 | a dot: the 1 is read as 1 radian, 57.3 degrees | half |
| 2 | a dot: 2 radians, 114.6 degrees | half |
| 3 | half | half |
| 40 | half | half |
| 120 | half | half |

`r-engine record --harness angles.luau --offline --seconds 0.2 --out recording`, then `r-object render recording/scene.rbxm --playback recording/playback.json --time 0.3 --offline --no-service --no-bloom --size 2000x400@1 --camera '{"mode":"lookAt","eye":[0,500,-10],"target":[0,500,0],"fov":29.5}'`.

`recordings/many-views.luau`: 96 frames, 48 of them looking through cameras that move and turn their angle every frame, for what a recording costs.
