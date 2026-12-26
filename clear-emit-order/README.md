# Clear() and Emit() in one frame

`order.luau`: 12 by 6 cells; row 1 is what this change is about (the script says which cell does what). At step 20 an emitter's `Clear()` and `Emit(1)` are called in different orders; the picture is taken at step 40. The other rows are other changes in flight and don't belong to it.

- `*-studio-1.png`, `*-studio-2.png`: Studio 0.751.0.7511605, graphics quality level 21, a play test's client, two separate sessions. The script is a ModuleScript that a LocalScript requires and calls with `{ Hold = 40 }`.
- `*-main.png`: r-object 250af4b5 with r-engine 75df4382. `*-change.png`: the same r-object with the changed r-engine (329bb033 and the change).
- `compare.png`: some of the cells side by side.
