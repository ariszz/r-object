# Where a Trail's texture lies after a gap or a change

Three scenes of 12 by 5, 12 by 3 and 12 by 3 cells, a Trail with a striped texture (`rbxasset://textures/ui/Input/DashedLine90.png`) in each. Most of their parts go an eighth of a stud a frame to the right; some rest from step 14 to 26, some go a sixteenth of a stud a frame, some swing round too. At some steps the script switches the Trail off or on, or sets a property of it. The pictures are taken at step 40. The bottom of each script says what every cell does, row by row.

- `pieces.luau`: gaps (row 1), `TextureLength` of a `Static` Trail (row 2), `TextureMode` becoming `Static` (row 3), leaving `Static` and coming back (row 4), ends that go different ways, and gaps of one frame or none (row 5). `Gap` is off from step 14 to 22. `Gaps` is off three times, from steps 8, 21 and 34, for five steps each.
- `resting.luau`: the changes while the Trail rests (row 1), while it is off (row 2), off for good, off three times, and the slow parts (row 3).
- `limits.luau`: `MaxLength` that cuts the Trail and then goes or grows (row 1), a short `Lifetime` that grows (row 2), a `TextureLength` of 0, below 0 or close to it, and then 1 again (row 3).

The scripts are ModuleScripts that a LocalScript requires and calls with `{ Hold = 40 }`.

- `*-studio-<session>-<take>.png`: Studio 0.751.0.7511605, graphics quality level 21, a play test's client, in two sessions on places of their own. `pieces` has two takes from the first and one from the second, `resting` one and two, `limits` two from the second. All takes of a scene are the same to the pixel.
- `*-main.png`: r-object c6b88143. `*-change.png`: this change (commit 2a8255a2) on top of it.
- `compare.png`: fifteen of the cells side by side.
