# Highlights on cut-out parts

Five scripts, each for the command bar of an empty place. Each makes up to 32 cards, 8 to a row, counted from 1 along the rows: `MeshPart`s whose `SurfaceAppearance` has `AlphaMode` `Transparency`. The list of cases in each script is in that order.

| script | what it shows |
| --- | --- |
| `cards.luau` | steps of alpha, holes, small cards, characters, cards before and behind others, `Material`s and the other `AlphaMode`s |
| `edges.luau` | alpha 51 to 66 in steps of 1, what a card without a `Highlight` hides of one behind it, characters |
| `columns.luau` | columns of one alpha each, blended between, to read off where the fill begins; `Transparency` from 0.0005 to 0.1 |
| `vertex-alpha.luau` | meshes whose vertices' alpha goes from 0 to 1, `Pixelated` maps, `Transparency` up to 0.01, and highlighted cards before each other |
| `cards-far.luau` | `cards.luau` 25,000 studs from the origin |

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client; for `cards-far` the client's alone

r-object with the same camera, at 3418 x 1546 and scaled down (bilinear) to the captures' 2734 x 1236, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`, with r-engine at 75df4382:

- `*-main.png`: main at a576b222
- `*-this-change.png`: with the change, in a build that has seven other changes merged in, each a PR of its own

Pixels of Studio's picture (Edit mode, take 1; for `cards-far` the client's) that are more than 60 of 255 away, in at least one channel, from every pixel of r-object's within 2 px of them:

| scene | main | this change |
| --- | --- | --- |
| `cards` | 150,742 | 5,296 |
| `edges` | 189,111 | 19,656 |
| `columns` | 146,527 | 1,564 |
| `cards-far` | 150,828 | 5,025 |
| `vertex-alpha` | 236,487 | 72,512 |

The screen's scale is 1.25 here: Studio draws its view at 3418 x 1546, and the capture is that picture scaled down. The renders were made the same way.

What is left are cases where something else than the cut differs:
- which of two overlapping `Highlight`s shows (`edges`, cases 30 and 32; `vertex-alpha`, 29 to 32): the front one in Studio, by the order in the file in r-object, a separate change
- a `Pixelated` `EditableImage`, which draws opaque in Studio (`vertex-alpha`, cases 15, 17, 19 and 29 to 32)
- `ForceField` under a `SurfaceAppearance` (`cards`, case 28; `edges`, 18 and 28). `edges` 28 is a character's part: its `Highlight` is cut in Studio, and covers it whole here
- one-texel patterns, for which Studio makes no mipmaps in an `EditableImage` (`cards`, cases 9 to 11)

The pictures are cropped to the scene.
