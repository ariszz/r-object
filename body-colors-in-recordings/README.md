# Body parts painted after their BodyColors, in a recording

The scene from [#105](https://github.com/Anime-Vanguards/r-object/issues/105). Left to right: a rig from a description, the same rig with its parts' `Color` written, a clone painted before it is placed, the same clone in Neon at `Transparency` 0.5. The paint is (40, 60, 110).

| file | what it is |
| --- | --- |
| `studio.png`, `before.png`, `after.png` | the same area of each picture: 1920 x 600 pixels from (400, 320) |
| `scene.luau` | the scene, the same file for Studio and the recording |
| `studio.client.luau` | the camera for Studio |
| `scene.rbxm`, `playback.json` | the scene as r-engine recorded it, with `playbackVersion` 2 |

## Studio

Roblox Studio 0.751.0.7511605, unmodified, taken 2026-12-26 through its documented scripting API and a screen capture: a play test's client in the Baseplate template, graphics quality level 21, view 2734 x 1242. `LightingStyle` is Soft and `PrioritizeLightingQuality` on, as the template has them. `scene.luau` writes the rest and removes the template's effects. To repeat it, put `scene.luau` in a ModuleScript named `Scene` and `studio.client.luau` in a LocalScript, both in one folder in `StarterPlayerScripts`, and start a play test.

## r-object

The recording is from r-engine with [Anime-Vanguards/r-engine#235](https://github.com/Anime-Vanguards/r-engine/pull/235). `before.png` is r-object's main at 6eecf348, `after.png` this change. From this folder:

```sh
r-object render scene.rbxm --playback playback.json --offline --no-service --size 2734x1242 --time 1 \
  --set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true \
  --camera '{"mode":"lookAt","eye":[0,506,30],"target":[0,502.6,0],"fov":24}' --out out
```
