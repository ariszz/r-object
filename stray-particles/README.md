# Which frames' particles are left when an emitter stops

`edge.luau`, `edge2.luau`, `edge3.luau`: 12 by 6 cells, one case each (the comments in the scripts say which). An emitter with `Speed` 0 sits on a part that moves one place to the right each frame, so each frame's particles lie in a place of their own. The ticks below are frames 6 to 14; the taller one is frame 10, in which the scripts switch, clear, destroy or unparent.

`leave.luau`: effects that leave the world in 60 ways (rows 1 to 5). Here the particles rise.

- `*-studio-1.png`, `*-studio-2.png`: Studio 0.751.0.7511605, graphics quality level 21, a play test's client, two separate sessions. Each script is a ModuleScript that a LocalScript requires and calls with `{ Hold = <number in the file name> }`; the picture is taken once the scene stands still.
- `*-main.png`: r-object 250af4b5 (it has 372e729c, which settled the emitter switched off and cleared in one frame). `*-change.png`: with the change.
- `compare.png`: some of the cells side by side.

The two sessions agree in every cell this change is about but `edge3` 1.3 at step 10, where only the first shows particles: their `Lifetime` of 0.01 s is about as long as Studio's particle step was. After a `Clear` and then an `Emit` in one step (edge 3.3, 3.9, 4.9 and 4.12, edge2 1.5 to 1.8, edge3 3.7) the particles are only there once r-engine records the calls in the script's order: `*-both.png` is this change with that one.
How many particles a frame has is not compared: the scripts draw one step per frame, and Studio's particle clock doesn't follow the frames exactly.
