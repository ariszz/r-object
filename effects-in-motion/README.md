# Emitters, beams, trails and mesh colours that change while they are out

`scene.luau`: 12 cells a row, one case each; the comments in it name them, with the numbers of the issue. One step for every 1/60 s until step 40, then everything stands still for the picture.

- `studio-1.png`, `studio-2.png`: Studio 0.751.0.7511605, graphics quality level 21, a new empty place, a play test's client, two separate sessions. A LocalScript requires the scene as a ModuleScript and calls it with `{}`.
- `r-object.png`: r-object 443b1f40, r-engine 75df4382, the same scene and camera (the command is in the issue).
- `compare.png`: cells of the first two rows side by side.

The pictures are cut to rows 60 to 900 of 2734 x 1242. The scene uses only textures and meshes that come with Studio.
