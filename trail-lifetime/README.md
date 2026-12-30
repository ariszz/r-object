# What is left of a Trail whose `Lifetime` changes

Two scenes with a Trail in each cell of a grid, 48 in `death` and 12 in `off`. A Trail's part goes an eighth of a stud a frame to the right for 40 frames and stands still from then on. At some steps the script sets the Trail's `Lifetime`, in some cells it switches the Trail off and on too, or takes an attachment away. Most Trails fade from `Transparency` 0 to 1 over their life, so how see-through a place is tells how old the Trail takes it to be there. The bottom of each script says what every cell does, row by row.

- `death.luau`: changes while the Trail runs (row 1), the same with four colours over its life (row 2), changes beside gaps, rests and other `MinLength`s (row 3), textured Trails, `MaxLength`, `WidthScale` and more changes in a row (row 4).
- `off.luau`: changes while the Trail is off, misses an attachment or rests.
- `Run.luau`: starts one of them on a play test's client, `Run("death", 40)`.

## The takes

Studio 0.751.0.7511605, a play test's client, 2734 x 1242, graphics quality level 21. Lighting as read back in Studio: `LightingStyle` Soft, `PrioritizeLightingQuality` false, `Brightness` 0, `Ambient` and `OutdoorAmbient` (170, 170, 170). The Trails have `LightInfluence` 0 and stand before a flat wall. Collected on 2026-12-29.

**Pacing.** Each scene ran once before to load what it needs. Then the script takes one step in each frame drawn and holds each frame until a 60th of a second has gone by since the last, on `os.clock`. In each run all the steps came out 1/60 s apart, to the 0.1 ms they were written down with: 0.0167, 0.0333, 0.0500 and so on to 0.6500 s for step 40.

**Moments.** Step 1 comes before the first frame, so it counts as a 60th before step 2. Step n is then at (n - 1) / 60 s. A label in each picture gives the `os.clock` of its own frame on that scale, and the picture's name repeats it. That is also the clock of the test in `recorded_trail_life_tests.rs`: 1.2271 and 8.1770 s there are the labels of the two pictures its table comes from. r-engine's recording has step n at n / 60 s, so the renders are at the label's time plus 1/60 s.

- `death-<seconds>-studio.png`: nine pictures from three play tests (1.2113 and 8.1055 from the first, 1.2291 and 8.1867 from the second, the other five from the third).
- `off-<seconds>-studio.png`: two pictures from a fourth.
- `<scene>-<seconds>-main.png`: r-object 27257843 at the same moment. `-change.png`: with this change (commit b850fd17).
- `compare.png`: some of the cells side by side.

They replace earlier takes without a label, whose moments were estimated from the Trails of an unchanged `Lifetime`. Those estimates were 1.148 and 8.163 s. Made the same way from the new pictures, they come out 0.1 to 0.17 s before the labels.

## What they give

The rule these fit: a point of a Trail has a time left. In each frame it goes down by the frame's time, and to the `Lifetime` where that is less. The point is gone at 0, and looks as at `1 - left / Lifetime` of its life.

`reading.py` reads the table of the test from the pictures: how much of its life a place has behind it, for 15 of the Trails at five places in each. The scale from grey to life comes from the three Trails of an unchanged `Lifetime` in the seven pictures that are not in the table. It prints four digits, which are the ones in the test's table. The rule gives them to within 0.0061 of a life, the changed Trails as well as the unchanged ones. That says how near the rule is to the table, not that a picture tells a life that finely: one grey stands for up to 0.0152 of a life, and reads as the middle of it.
