# What is left of a Trail whose `Lifetime` changes

Two scenes of 12 by 4 cells, a Trail in each. Its part goes an eighth of a stud a frame to the right for 40 frames and stands still from then on. At some steps the script sets the Trail's `Lifetime`, in some cells it switches the Trail off and on too, or takes an attachment away. Most Trails fade from `Transparency` 0 to 1 over their life, so how see-through a place is tells how old the Trail takes it to be there. The bottom of each script says what every cell does, row by row.

- `death.luau`: changes while the Trail runs (row 1), the same with four colours over its life (row 2), changes beside gaps, rests and other `MinLength`s (row 3), textured Trails, `MaxLength`, `WidthScale` and more changes in a row (row 4).
- `off.luau`: changes while the Trail is off, misses an attachment or rests.

The scripts are ModuleScripts that a LocalScript requires and calls with `{ Hold = 40 }`.

- `<scene>-<seconds>-studio-<session>.png`: Studio 0.751.0.7511605, graphics quality level 21, a play test's client, in two sessions on places of their own, about that many seconds after the first step. As a Trail goes on ageing after step 40, no two takes show the same moment. Each one's moment comes from its Trails of an unchanged `Lifetime`, to about 0.15 s.
- `<scene>-<seconds>-main.png`: r-object 10087d93 at the moment of session 1's take (of session 2's at 5.62 s). `-change.png`: the same moment with this change (commit 432d79a1 on main 90ee2914, which draws Trails as 10087d93 does).
- `compare.png`: some of the cells side by side.

The rule these fit: a point of a Trail has a time left. In each frame it goes down by the frame's time, and to the `Lifetime` where that is less. The point is gone at 0, and looks as at `1 - left / Lifetime` of its life. Held against it at seven places in each of 28 cells (five of them with a `Lifetime` that never changes), the takes are within 0.05 of a life.
