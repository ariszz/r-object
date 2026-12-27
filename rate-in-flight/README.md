# What a new `Rate` does to the particles that are out

`flight.luau`: 12 by 6 cells, one case each (the comments in the script say which). It draws one step a frame, most cells change something in step 15, and at step 30 everything stands still. This change is about rows 1 and 2; rows 3 to 6 are about `Acceleration`, `Drag` and `LockedToPart`, which it leaves as they are.

In rows 1 and 2 the particles have `Speed` 0 and their part goes a quarter of a stud to the right in every step, so each step's particles lie in a place of their own.

- `studio-1.png`, `studio-2.png`: Studio 0.751.0.7511605, graphics quality level 21, two takes in one play test. `flight.luau` is a ModuleScript that a LocalScript requires and calls with `{}`; the picture is taken once the scene stands still.
- `times.json`: how long each of the 30 frames took in the two takes.
- `main-1.png`, `main-2.png`: r-object a06f81cb with the frame times of each take: r-engine's recording of the script (60 frames a second), its frames moved to those times. `change-1.png`, `change-2.png`: the same with the change.
- `compare.png`: ten of the cells from the second take. The blue tick is step 15.

Where `Rate` is 48 or less a particle can come a step or two earlier or later than in Studio, with the change and without it, also in the cells where `Rate` never changes (1.10): r-object's emission clock and Studio's do not run in step to the frame. The wall is a little brighter in Studio because the script leaves the environment's light as the place has it.
