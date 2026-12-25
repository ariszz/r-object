In Studio, a `ViewportFrame` in a `SurfaceGui` or `BillboardGui` draws only while that GUI is in the `PlayerGui` (in Edit mode: `StarterGui`) and points at its part with `Adornee`. When the GUI lies in the part itself, the frame draws nothing at all, not even its background, while an `ImageLabel` and a `Frame` in the same GUI always draw. r-object draws the `ViewportFrame` too.

![Studio above, r-object below: r-object also draws the ViewportFrame on boards 1 to 4 and 8](https://raw.githubusercontent.com/ariszz/r-object/02ea12f9377d387b3a9244a0b79e424d8afb047a/worldgui-viewport/compare-edit.png)

**Edit mode** (two sessions, the same in both; boards 1 to 6 and 8 of the picture)

| where the GUI is | `ViewportFrame` in Studio | `ImageLabel`, `Frame` |
| --- | --- | --- |
| in the part, also with `AlwaysOnTop` (1, 2) | nothing | drawn |
| in a Folder in Workspace, with `Adornee` (3) | nothing | drawn |
| a `BillboardGui` in the part (4) | nothing | drawn |
| in `StarterGui`, with `Adornee` (`SurfaceGui` 5, `BillboardGui` 6) | drawn | drawn |
| a copy of one from `StarterGui`, put in the part (8) | nothing | drawn |

**A play test's client**

| who made it and where | `ViewportFrame` in Studio | `ImageLabel`, `Frame` |
| --- | --- | --- |
| the server, in the part (`SurfaceGui` and `BillboardGui`) | nothing | drawn |
| the server, in the `PlayerGui`, with `Adornee` | drawn | drawn |
| a LocalScript, in the part (`SurfaceGui` and `BillboardGui`, filled before or after it is put there) | nothing | drawn |
| a LocalScript, in the `PlayerGui`, with `Adornee` | drawn | drawn |
| a copy of one from the `PlayerGui`, put in the part | nothing | drawn |
| in the `PlayerGui`, moved to the part and back | drawn | drawn |
| made in the part, then moved to the `PlayerGui` | drawn | drawn |

One case isn't settled: a GUI that has already been drawn in the `PlayerGui` (or `StarterGui`) and is then moved into the part (board 7). It kept its picture in these takes and was empty in an earlier one, so it seems to depend on the moment.

**How should r-object handle this?**

1. Draw it as Studio does: nothing in a `ViewportFrame` whose `SurfaceGui` or `BillboardGui` isn't in a `PlayerGui` or `StarterGui`.
2. Keep drawing it, and say so in `warnings`. A model file rendered on its own has no `PlayerGui`, so with 1 its boards would lose their `ViewportFrame`s.
3. 1 for places and recordings of play, 2 for models.

I would do 3, but it decides whether something is drawn at all, so I'd like your word before I build it.

Claude Opus 5.6 in Claude Code
