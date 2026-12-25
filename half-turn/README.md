# Flat Beams between ends half a turn apart

Which way round a flat `Beam` (`FaceCamera` off) turns when its `Attachment`s are turned half a turn from each other, as the ends of an arch are. One way round the arch keeps its width, the other it is pinched to nothing twice. Three scripts, each for the command bar of an empty place, 72 arches each:

- `steps.luau`: all `Attachment`s on one part, turned by 15 degrees more each in the view's plane (the first 24), then by such steps about all three axes.
- `turned.luau`: the same, turned at random.
- `parts.luau`: turned at random, each arch on a turned part of its own.

Each also returns, per arch, whether `CFrame:Lerp` halfway between the two `WorldCFrame`s keeps the width or pinches it, and the rotations of both (`GetComponents`, R00 to R22): `steps-`, `turned-` and `parts-rotations.txt`. `more-rotations.txt` has 260 more such pairs, `CFrame:Lerp` alone, turned at random. In Studio the arch always looks as `CFrame:Lerp` says, 216 of 216:

| kept their width | pinched |
| --- | --- |
| `steps.luau`: 1, 2, 23, 32, 36, 39, 49, 61, 68 | the other 63 |
| `turned.luau`: 15, 16, 37, 49, 50, 69 | the other 66 |
| `parts.luau`: 2, 16, 25, 37, 42, 47, 63 | the other 65 |

(counted from 1 along the rows, 12 to a row)

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `parts-studio-client.png`: a play test's client

They are the same to the pixel.

r-object at the same size and camera, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`, with r-engine at 75df4382:

- `*-main.png`: main at 91d05d7b
- `*-this-change.png`: with the change

| arches that go the other way than in Studio | main | this change |
| --- | --- | --- |
| `steps.luau` | 13 of 72 | 1 of 72 |
| `turned.luau` | 13 of 72 | 0 of 72 |
| `parts.luau` | 38 of 72 | 25 of 72 |

The 26 left come from the recording, not from the beam: r-engine's `scene.rbxm` stores a rotation within 1.2e-7 of a quarter turn as the exact quarter turn (rbx_types before 3.2.0 does), and which way round an arch goes hangs on that last bit. So 23 of them were right on main by chance and are wrong with the change (22 in `parts.luau`). With the rotations the scripts return, which are the same in r-engine and Studio, the change goes Studio's way in all 216, and as `CFrame:Lerp` does for the 260 other pairs.

The pictures are cropped to the arches.
