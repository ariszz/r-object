# Where a Trail's texture lies when its ends go different ways, or where it narrows

Five scripts, each for the command bar of an empty place. Each makes 4 or 8 trails, 4 to a row, counted from 1 along the rows. The trails play their path in the first 0.35 s and stay for 20 s; the pictures were taken after that.

| script | what it shows |
| --- | --- |
| `wrap.luau` | trails whose two ends go different ways, `Wrap` and `Static` |
| `stretch.luau` | the same with `Stretch` |
| `max.luau` | the same with `MaxLength` |
| `opens.luau` | trails whose `Attachment`s move apart or together |
| `thins.luau` | trails with `WidthScale` from 1 to 0 |

The stripes and the picture are files of the Studio install, read at run time and not copied here.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client (not for `thins`)

The trails are the same in all of them, except in `thins.luau`: the width there changes with the trail's age, and the pictures aren't from the same moment.

r-object at the same size and camera, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`:

- `*-main.png`: main at 6eecf348
- `*-length.png`: main with *length* (how long a trail counts as being), commit b450a86b
- `*-flat.png`: main with *length* and *flat* (a trail's texture isn't drawn in perspective), commit 481d6e05
- `compare-length.png` and `compare-flat.png` have some of the trails side by side: Studio, main and that change

Pixels more than 60 of 255 away from Studio's first take:

| script | main | length | flat |
| --- | --- | --- | --- |
| `wrap.luau` | 167,823 | 19,770 | 4,878 |
| `stretch.luau` | 117,518 | 16,169 | 4,979 |
| `max.luau` | 109,312 | 10,742 | 1,563 |
| `opens.luau` | 38,227 | 27,315 | 749 |
| `thins.luau` | 12,462 | 12,462 | 7,975 |

The rest in `thins.luau` is the width's age.

The nine other scenes of beams and trails (`ribbons/` on the branch of #157) differ by at most 1 of 255 between main and the two changes.

The pictures are cropped to the trails. The black corner at the lower right of some covers a plugin's notice.
