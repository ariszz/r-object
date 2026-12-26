# Body parts painted after their BodyColors

Left to right: a rig from a description, the same rig with its parts' `Color` written, a clone painted before it is placed, the same clone in Neon at `Transparency` 0.5. The paint is (40, 60, 110).

| file | what it is |
| --- | --- |
| `studio.png`, `r-object.png` | the same area of both pictures: 1920 x 600 pixels from (400, 320) |
| `studio-full.png`, `r-object-full.png` | the full 2734 x 1242 pictures without their top 60 rows, where Studio draws its menu buttons |
| `scene.luau` | the scene, the same file for both |
| `studio.client.luau` | the camera for Studio |

## Studio

- Roblox Studio 0.751.0.7511605, production channel, unmodified, taken 2026-12-25 through its documented scripting API and a screen capture.
- A play test's client in Studio's Baseplate template, graphics quality level 21, view 2734 x 1242.
- Lighting: the template's `LightingStyle` Soft and `PrioritizeLightingQuality` on. `scene.luau` writes the rest and removes the template's effects.
- To repeat it: put `scene.luau` in a ModuleScript named `Scene` and `studio.client.luau` in a LocalScript, both in one folder in `StarterPlayerScripts`, and start a play test.

## r-object

r-object `a576b222`, with r-engine `75df4382` in a checkout beside r-object's. From this folder, with `r-object` on the path and `R_OBJECT_R_ENGINE` set to that checkout:

```sh
r-object render scene.luau --offline --no-service --size 2734x1242 --time 1 \
  --set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true \
  --camera '{"mode":"lookAt","eye":[0,506,30],"target":[0,502.6,0],"fov":24}' --out out
```

The two settings are the ones Studio's template has and a scene file doesn't.
