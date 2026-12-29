# An emitter that is away from its part for a while

`live.luau`, scene "away": 12 columns by 6 rows, one emitter a cell. `compare.png` shows its fifth row, columns 1 to 4: a part goes right in every frame, its emitter has a `Rate` of 60 and particles that stand still. In frame 20 the emitter is moved to a `Folder`, a `Model` or `workspace`, in frame 40 back under its part. In frame 60 everything stands still and the picture is taken.

- Back under its part, the emitter still has the particles from before, where they were emitted: they lie as in the first column. There is a gap for the frames it was away in.
- `studio-1.png`, `studio-2.png`: the whole takes. Studio 0.751.0.7511605, graphics quality level 21, a play test's client, two sessions. `live.luau` is a ModuleScript that is required on the client and called with `{ Scene = "away", Hold = 60, Wait = 30 }`.
- `times-1.json`, `times-2.json`: how long each frame took (`times`, ms) and the clock in each (`clocks`, ms).

r-object's own part of it, a live scene that forgets its old steps meanwhile, is only to be had through its library. The test `particles_keep_their_places_while_their_emitter_is_in_a_folder` goes through it.
