# A file's body parts, coloured by its BodyColors

Four R6 rigs in one model file, all limbs painted (40, 60, 110). Left to right the `BodyColors` comes after the limbs, after three of them, before them, and before the `Humanoid`.

| file | what it is |
| --- | --- |
| `studio.png`, `before.png`, `after.png` | the same area of each picture: 1920 x 600 pixels from (400, 340) |
| `make.luau` | a [Lune](https://github.com/lune-org/lune) script that writes the two model files |
| `characters.rbxm` | the four rigs, as imported into Studio |
| `scene.rbxm` | the same with a floor and a wall, as drawn by r-object |

## Studio

Roblox Studio 0.751.0.7511605, unmodified, taken 2026-12-26 through its documented scripting API and a screen capture: an edit session in the Baseplate template, `characters.rbxm` imported, graphics quality level 21, view 2734 x 1242, with the floor, the wall, the `Lighting` values and the camera of the command below.

## r-object

`before.png` is main at 6eecf348, `after.png` this change. From this folder:

```sh
r-object render scene.rbxm --offline --no-service --size 2734x1242 \
  --set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true \
  --set Lighting.ClockTime=13 --set Lighting.GeographicLatitude=-50 --set Lighting.Brightness=3 \
  --set Lighting.GlobalShadows=true --set Lighting.ShadowSoftness=0.2 \
  --set Lighting.Ambient=#464646 --set Lighting.OutdoorAmbient=#464646 \
  --set Lighting.EnvironmentDiffuseScale=1 --set Lighting.EnvironmentSpecularScale=1 --set Lighting.ExposureCompensation=0 \
  --set Lighting.ColorShift_Top=0,0,0 --set Lighting.ColorShift_Bottom=0,0,0 \
  --camera '{"mode":"lookAt","eye":[0,506,30],"target":[0,502.6,0],"fov":24}' --out out
```
