# What a playback moves, in a clip

`node scene.mjs` writes `moved.rbxlx` and its playback `moved.json`. At 0.5 s an emitter and an attachment with a light move from one part to two others, and a ball comes from `ReplicatedStorage` into a `Folder`. At 1 s the emitter gets another `Color`, `Size` and `Speed`, the light another `Color` and `Brightness`.

```sh
r-object video moved.rbxlx --playback moved.json --duration 2.2 --fps 60 --size 640x360 --camera '{"mode":"lookAt","eye":[6,4,-15],"target":[6,1.5,0]}' --format png --sheet 0 --offline --no-service --out clip
```

The same with `R_OBJECT_SCENE_REUSE=off` reads the whole scene for each frame. `compare.png` has frame 96 (1.6 s) of the clip on main, with the change, and read whole.
