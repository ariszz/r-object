# Reflectance on parts with a SurfaceAppearance

Seven scripts, each for the command bar of an empty place: one scene, five rows of balls in eight `Material`s. The rows, from the top: a `SurfaceAppearance` with a `ColorMap`, one with a `ColorMap`, `MetalnessMap` and `RoughnessMap`, one without maps, no `SurfaceAppearance`, and a `TextureContent` alone.

| script | what it shows |
| --- | --- |
| `day-0.luau`, `day-1.luau`, `day-03.luau` | `Reflectance` 0, 1 and 0.3 |
| `no-specular-0.luau`, `no-specular-1.luau` | `Reflectance` 0 and 1 at an `EnvironmentSpecularScale` of 0 |
| `far-0.luau`, `far-1.luau` | `Reflectance` 0 and 1, 25,000 studs from the origin |

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

The pictures are the 1850 x 960 middle part of a 2734 x 1236 view (from x 440, y 140), so Studio's view cube, notices and menu aren't in them.

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client (`day-0` and `day-1`)

`day-03` and the far ones were taken once, in Edit mode.

r-object at the same size and camera, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`, with r-engine at 75df4382:

- `*-main.png`: main at a576b222
- `*-this-change.png`: with the change

Difference from Studio's first take, of 255: each pixel's largest channel, averaged over the middle of each ball (3 of its 4 studs' radius):

| `Reflectance` 1, a row of eight balls | main | this change | both at `Reflectance` 0 |
| --- | --- | --- | --- |
| `ColorMap` alone | 2 to 71 | 1 to 19 | 1 to 19 |
| `ColorMap`, `MetalnessMap` and `RoughnessMap` | 3 to 69 | 2 to 4 | 2 to 4 |
| a `SurfaceAppearance` without maps | 8 to 92 | 5 to 18 | 5 to 18 |
| no `SurfaceAppearance` | 0 to 48 | 0 to 48 | 0 to 48 |

The dark area on the wall behind the balls is their shadow, which r-object doesn't draw there. It is the same on main.
