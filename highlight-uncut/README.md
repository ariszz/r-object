# Highlights under a ColorCorrectionEffect

`highlight-uncut.luau` is a function that takes `{ Hold = <number> }`: twelve parts in each of six rows, ten of `SmoothPlastic` from dark to bright and two of `Neon`. Every part of the first five rows has a `Highlight` of its row's fill and outline; the last row has none. `Hold` picks what lies over the picture:

| Hold | correction (Brightness, Contrast, Saturation) | sessions |
|---|---|---|
| 1 | none | 3 |
| 2 | -0.1, 2, -1 | 3 |
| 3 | 0, 2, 0 | 3 |
| 4 | 0.4, 0, 0 | 1 |
| 5 | -0.4, 0, 0 | 3 |
| 6 | 0.1, 5, -1 | 3 |
| 7 | 0, 1, 0 and `TintColor` 255, 120, 60 | 3 |
| 8 | two effects, both tinted | 3 |
| 9 | none, with the `Retro` tonemapper | 3 |
| 10, 11, 12 | Hold 2's, with `Retro`, a `BloomEffect`, a `BlurEffect` | 3 |
| 13 | Hold 2's, `Occluded`, with a plate before each part's right half | 3 |
| 14 | 0, 20, 0 | 1 |
| 15 | two effects, Brightness -0.8 and 0.8 | 1 |
| 16 | none, `ExposureCompensation` 2 | 1 |
| 17, 18 | Hold 2's and Hold 3's, with other fills and outlines | 3 |
| 19 | none, with those fills and outlines | 1 |
| 20 | none, `Retro`, `ExposureCompensation` 3 | 1 |

```sh
r-object render highlight-uncut.luau --offline --no-service --size 2734x1216@1 --time 0.1 --context '{"Hold":2}' --set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true --camera '{"mode":"lookAt","eye":[0,100,130],"target":[0,100,0],"fov":21.5}' --out uncut
```

In Studio (0.751.0.7511608, Edit mode, quality level 21, `LightingStyle` Soft, `PrioritizeLightingQuality` on, a view of 2734 x 1216) the scene was built by a `require` of a module, which also sets the camera, and the viewport was captured. That module made the same parts and effects with a few shared helper functions; this file has them written out, and r-object draws both the same, to the last pixel, for every `Hold`. A session is a fresh launch of Studio.

The script clears the place it runs in (`workspace.Scene` and everything in `Lighting`), so run it in an empty one.

`compare.png`: Studio, main, this change.
