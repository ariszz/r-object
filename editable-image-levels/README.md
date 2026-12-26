# EditableImages seen from far away

Two scripts, each for the command bar of an empty place (they clear `Lighting` and what the camera holds). Each makes 12 cards, 6 to a row, twice: seen from the front, then lying almost flat. Their pictures are checks one texel wide, drawn 2.4 or 4.7 texels to a pixel.

| script | what it shows |
| --- | --- |
| `maps.luau` | a `SurfaceAppearance`'s maps, `Pixelated`, a cut-out, `TextureContent`, a `Decal`, a `Texture`, and wider checks |
| `appearance.luau` | a `NormalMap`, `RoughnessMap` and `MetalnessMap` of one-texel checks, each above one of 32-texel checks |

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client

The three agree within 2 of 255 in every pixel.

r-object with the same camera, at 3418 x 1546 and scaled down (bilinear) to the captures' 2734 x 1236, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`, with r-engine at 75df4382:

- `*-main.png`: main at a576b222
- `*-this-change.png`: with the change

Pixels more than 60 of 255 away from Studio's (Edit mode, take 1), in at least one channel:

| scene | main | this change | Studio's two sessions |
| --- | --- | --- | --- |
| `maps` | 56,568 | 481 | 0 |
| `appearance` | 15,065 | 167 | 0 |

The screen's scale is 1.25 here: Studio draws its view at 3418 x 1546, and the capture is that picture scaled down. The renders were made the same way. Some differences are smaller than that and not in the numbers: Studio shows the one-texel check of a `Pixelated` map with more contrast, and the fine `NormalMap`s as dots rather than squares.

The pictures are the captures cropped to the scene, 2350 x 1080.
