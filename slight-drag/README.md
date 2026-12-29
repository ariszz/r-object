# What a slight `Drag` does to particles under an `Acceleration`

`slight.luau`: 12 columns by 6 rows, one particle a cell. Each column has a `Drag` (0, 0.000001, 0.00001, 0.000015, 0.00003, 0.0001, 0.0003, 0.001, 0.003, 0.01, 0.03 and -0.001), each row an `Acceleration` to the left and an age: 100 studs a second² for 2 s, 20 for 4 s, 20 for 8 s, 400 for 1 s, 100 for 4 s, and the first again with `LockedToPart`. A particle leaves to the right at the speed that has it back where it started at that age if nothing slows it. So all of a row should lie as its first one does, but for the little its `Drag` holds it back.

- `studio-1.png`, `studio-2.png`: Studio 0.751.0.7511605, graphics quality level 21, a play test's client, two sessions. `slight.luau` is a ModuleScript that is required on the client and called with `{ Wait = 30 }`. The picture is taken once everything stands still.
- `times.json`: when the particles were sent in the two sessions. A frame more or less moves a whole row, so the places are counted from the row's first particle.
- `main.png`: r-object 10087d93, `r-object render slight.luau` at 8.3 s. `main-wide.png` is the same with a field of view of 100 degrees. `change.png` is with this change.
- `numbers.txt`: how far each particle lies from its row's first one, worked out by `read.py` from the pictures.
- `compare.png`: Studio's second take, main and the change.

The wall and the dots are brighter in Studio because its place had no `Technology`: Studio gives such a place a `ColorGradingEffect` with the `Retro` preset. With the same effect r-object draws the same colours (the wall 42, the dots 255). This comparison is about places alone.
