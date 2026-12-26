# Which Highlight a part shows

Four scripts, each for the command bar of an empty place, and a model file. The cases stand 8 to a row, in `glass` 6, counted from 1 along the rows, in the order of the list in each script.

| script | what it shows |
| --- | --- |
| `meet.luau` | several `Highlight`s that reach one part, and highlighted parts that overlap |
| `meet.rbxm` | what `meet.luau` makes, saved and loaded again |
| `reach.luau` | what a `Highlight` reaches from its parent or its `Adornee`, by class |
| `workspace.luau` | one in `Workspace` itself |
| `glass.luau` | balls of `Glass` at `Transparency` 1 under `Highlight`s that draw nothing |

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client
- `meet-from-file-studio-edit-1.png`: `meet.rbxm`, once

r-object with the same camera, at 3418 x 1546 and scaled down (bilinear) to the captures' 2734 x 1236, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`, with r-engine at 75df4382:

- `*-main.png`: main at 0137844b
- `*-this-change.png`: with the change

Pixels of Studio's picture (Edit mode, take 1) that are more than 60 of 255 away, in at least one channel, from every pixel of r-object's within 2 px of them:

| scene | main | this change |
| --- | --- | --- |
| `meet`, loaded from a file | 120,977 | 19,238 |
| `meet` | 156,719 | 54,975 |
| `reach` | 133,590 | 22,385 |
| `workspace` | 8,551 | 8,551 |
| `glass` | 39,052 | 0 |

The screen's scale is 1.25 here: Studio draws its view at 3418 x 1546, and the capture is that picture scaled down. The renders were made the same way.

What is left:

- **Overlapping parts**, which this change doesn't touch: cases 25, 33, 35 and 38 of `meet` (19,238), and all of `workspace`, where the wall behind the box has an `AlwaysOnTop` one.
- **Order of the script:** in cases 10, 12 and 23 of `meet` it goes by the order in which the script set the `Adornee`s. Loaded from a file, Studio shows them as r-object does.
- **`reach`:** two boxes whose fronts lie in one plane (cases 35 and 36; in 35 Studio's own two sessions show one each), and the `Configuration`s (cases 5 and 13), which r-object leaves out when it runs the script.

For r-object's pictures of `reach` three more cases were changed, as running the script offline loses what they need: 13 (an `Adornee` that is a `Configuration`) was left out, and in 31 and 32 the `Highlight` stands in the model instead of `Lighting` and `ReplicatedStorage`.

The pictures are cropped to the scene.
