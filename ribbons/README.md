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

r-object at the same size and camera, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`, with r-engine at 8e0e93f9 (`tips.luau`: 75df4382):

- `*-main.png`: main at 5f56dc94 (`tips.luau`: at 91d05d7b, which didn't have its change yet)
- `*-this-change.png`: with the change the script is for and those before it. *split* (`bends`, `curves`, `swings`) is on top of that main, *length*, *flat* and *turn* are still on an older one, a06f81cb, whose pictures of main differ from these by at most 1 of 255

Five changes: *tip* (where a beam's texture lies next to a tip), which main has since, and four that build on each other: *split* (which way each segment is cut into two triangles), *length* (how long a trail counts as being), *flat* (a trail's texture isn't drawn in perspective) and *turn* (how a `FaceCamera` trail turns). Pixels more than 60 of 255 away from Studio's (`main` and `split` at 5f56dc94, `length`, `flat` and `turn` at a06f81cb):

| script | main | tip | split | length | flat | turn |
| --- | --- | --- | --- | --- | --- | --- |
| `tips.luau` | 160,059 | 35 |  |  |  |  |
| `bends.luau` | 51,876 |  | 2,194 | 2,194 | 2,194 | 2,194 |
| `curves.luau` | 7,793 |  | 5 | 5 | 5 | 5 |
| `swings.luau` | 11,350 |  | 2 | 2 | 2 | 2 |
| `wrap.luau` | 177,035 |  | 167,823 | 19,770 | 4,878 | 4,878 |
| `stretch.luau` | 164,103 |  | 117,518 | 16,169 | 4,979 | 4,979 |
| `max.luau` | 116,230 |  | 109,312 | 10,742 | 1,563 | 1,563 |
| `opens.luau` | 38,226 |  | 38,227 | 27,315 | 749 | 749 |
| `thins.luau` | 12,460 |  | 12,462 | 12,462 | 7,975 | 7,975 |
| `corners.luau` | 36,012 |  | 48,256 | 48,256 | 48,256 | 11 |
| `turns.luau` | 38,309 |  | 45,555 | 45,555 | 45,555 | 19 |
| `swords.luau` | 18,536 |  | 9,832 | 9,832 | 9,831 | 3 |
| `spins.luau` | 14,734 |  | 14,734 | 14,734 | 14,734 | 11 |
| `spots.luau` | 390,381 |  | 387,967 | 387,967 | 387,967 | 37,848 |

(`main` and `tip` for `tips.luau`; a column holds the changes to its left too, except *tip*.) The rest in `thins.luau` is the width's age. The rest in `spots.luau` is 4 of the 16 that spin: numbers 7, 8, 11 and 13 take a random shape in Studio too, from the last digit of their middle's place.

The pictures are cropped to the beams and trails. The black corner at the lower right of some covers a plugin's notice.
