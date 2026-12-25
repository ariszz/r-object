# Beams and Trails that narrow, curve or turn

Fourteen scripts, each for the command bar of an empty place. Each makes 4 to 8 beams or trails, 4 to a row, counted from 1 along the rows (`spots.luau` 32, 8 to a row). The trails play their path in the first 0.35 s and stay for 20 s; the pictures were taken after that.

| script | what it shows |
| --- | --- |
| `tips.luau` | beams that narrow to a width of 0 or 0.05, stripes along them |
| `bends.luau`, `curves.luau` | beams that curve, with stripes and with a picture along them |
| `swings.luau` | trails that swing, a picture along them |
| `wrap.luau` | trails whose two ends go different ways, `Wrap` and `Static` |
| `stretch.luau` | the same with `Stretch` |
| `max.luau` | the same with `MaxLength` |
| `opens.luau` | trails whose `Attachment`s move apart or together |
| `thins.luau` | trails with `WidthScale` from 1 to 0 |
| `corners.luau`, `turns.luau` | `FaceCamera` trails with a corner in their path, back on themselves, or towards the camera |
| `swords.luau` | `FaceCamera` trails that swing, a picture along them |
| `spins.luau` | trails that turn around their own middle |
| `spots.luau` | 16 more that turn around their own middle, and 16 that go a way and half of it back, at places and angles that don't come out even |

The stripes and the picture are files of the Studio install, read at run time and not copied here.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions (`spots` has one)
- `*-studio-client.png`: a play test's client (not for `curves`, `thins`, `swords` and `spots`)

The beams and trails are the same in all of them, except in `thins.luau`: the width there changes with the trail's age, and the pictures aren't from the same moment.

r-object at the same size and camera, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`, with r-engine at 75df4382:

- `*-main.png`: main at 91d05d7b
- `*-this-change.png`: with the change the script is for

The five changes build on each other, but for the first: *tip* (where a beam's texture lies next to a tip), *split* (which way each segment is cut into two triangles), *length* (how long a trail counts as being), *flat* (a trail's texture isn't drawn in perspective) and *turn* (how a `FaceCamera` trail turns). Pixels more than 60 of 255 away from Studio's:

| script | main | tip | split | length | flat | turn |
| --- | --- | --- | --- | --- | --- | --- |
| `tips.luau` | 160,059 | 35 | 160,059 | 160,059 | 160,059 | 160,059 |
| `bends.luau` | 51,826 |  | 2,195 | 2,195 | 2,195 | 2,195 |
| `curves.luau` | 7,817 |  | 5 | 5 | 5 | 5 |
| `swings.luau` | 11,367 |  | 2 | 2 | 2 | 2 |
| `wrap.luau` | 176,959 |  | 167,764 | 19,736 | 4,875 | 4,875 |
| `stretch.luau` | 164,017 |  | 117,444 | 16,139 | 4,977 | 4,977 |
| `max.luau` | 116,211 |  | 109,292 | 10,740 | 1,561 | 1,561 |
| `opens.luau` | 38,239 |  | 38,241 | 27,328 | 750 | 750 |
| `thins.luau` | 12,462 |  |  | 12,464 | 7,971 | 7,971 |
| `corners.luau` | 36,009 |  | 48,253 | 48,253 | 48,253 | 11 |
| `turns.luau` | 38,308 |  | 45,554 | 45,554 | 45,554 | 19 |
| `swords.luau` | 18,571 |  | 9,848 | 9,845 | 9,844 | 3 |
| `spins.luau` | 14,731 |  | 14,731 | 14,731 | 14,731 | 11 |
| `spots.luau` | 390,342 |  |  |  | 387,928 | 37,840 |

(`main` and `tip` for `tips.luau`; a column holds the changes to its left too, except *tip*.) The rest in `thins.luau` is the width's age. The rest in `spots.luau` is 4 of the 16 that spin: numbers 7, 8, 11 and 13 take a random shape in Studio too, from the last digit of their middle's place.

The pictures are cropped to the beams and trails. The black corner at the lower right of some covers a plugin's notice.
