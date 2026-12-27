# What a new `Acceleration`, `Drag` or `LockedToPart` does to the particles that are out

`flight.luau`: 12 by 6 cells, one case each (the comments in the script say which). It draws one step a frame, most cells change something in step 15, and at step 30 everything stands still. This change is about rows 3 to 6; rows 1 and 2 are about `Rate`, which the pull request before this one settles.

In rows 3 to 6 each cell sends one particle up in step 3 (row 6's first four in step 15), so where it stands at the end tells how it was moved.

- `studio-1.png`, `studio-2.png`: Studio 0.751.0.7511605, graphics quality level 21, two takes in one play test. `flight.luau` is a ModuleScript that a LocalScript requires and calls with `{}`; the picture is taken once the scene stands still.
- `times.json`: how long each of the 30 frames took in the two takes.
- `main-1.png`, `main-2.png`: r-object a06f81cb with the frame times of each take: r-engine's recording of the script (60 frames a second), its frames moved to those times. `change-1.png`, `change-2.png`: the same with this change and the `Rate` one it stands on.
- `compare.png`: rows 3 to 6 from the second take. The blue tick is where each particle would start if its part stood still.

The wall is a little brighter in Studio because the script leaves the environment's light as the place has it.
