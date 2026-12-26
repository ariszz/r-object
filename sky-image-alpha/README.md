# Sky images with alpha

Nine scripts, each for the command bar of an empty place. Put an image id for `rbxassetid://YOUR_IMAGE` where a script has one.

| script | what it shows |
| --- | --- |
| `icons.luau`, `faces.luau` | a sky of six small images with alpha, towards a side and into a corner |
| `gray.luau` | one gray at alpha 0.2 on every side |
| `ramp.luau` | alpha from 0 to 1 across every side |
| `mostly-clear.luau`, `mostly-clear-far.luau` | a white image that is clear over most of it, and the same 7,800 studs from the origin |
| `disc-atmosphere.luau` | a white disc on every side behind an `Atmosphere` |
| `sun.luau`, `moon.luau` | images with alpha as the sun and as the moon |

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client, for all but `gray` and `disc-atmosphere`

`mostly-clear-far` was taken once, in Edit mode.

The small images are files of the Studio install, read at run time and not copied here.

r-object at the same size and camera, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`, with r-engine at 75df4382:

- `*-main.png`: main at 0137844b
- `*-this-change.png`: with the change

Pixels more than 60 of 255 away from Studio's, of 3,379,224:

| scene | main | this change | Studio's two sessions |
| --- | --- | --- | --- |
| `icons` | 883,647 | 6,975 | 2,391 |
| `faces` | 528,883 | 260 | 0 |
| `gray` | 3,133,346 | 104 | 0 |
| `ramp` | 1,632,713 | 7,819 | 5,182 |
| `mostly-clear` | 1,977,805 | 12,083 | 7,421 |
| `mostly-clear-far` | 1,977,191 | 12,242 |  |
| `disc-atmosphere` | 378,143 | 3,399 | 2,014 |
| `sun` | 9,198 | 0 | 0 |
| `moon` | 135,286 | 517 | 0 |

The two sessions differ by the grain of `Foil` and rough `Metal` on the balls.

The pictures are the whole viewport, with black boxes over Studio's view cube, a plugin's notice and the client's menu.
