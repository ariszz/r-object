# How far a caster's shade goes in the light grid

Scripts for the command bar of an empty place. A block 64 studs wide, 4 high and 512 long, and behind it a white screen that casts nothing and leans back by 30 degrees, so that it shows the light grid's sun across the block's shade. Graphics quality level 1, whose sun has no shadow maps.

| script | sun |
| --- | --- |
| `high75.luau` | 75 degrees up (`ClockTime` 13) |
| `high45.luau` | 45 degrees up (`ClockTime` 15) |
| `high90.luau` | overhead (`ClockTime` 12) |
| `open75.luau`, `open45.luau`, `open.luau` | the same without the block |

Studio 0.751.0.7511605, unmodified, new empty places, documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client (not taken for the overhead sun)

The takes differ by at most 2 of 255.

r-object, main (443b1f40) and this change, with r-engine 75df4382: `r-object render high75.luau --offline --no-service --size 2734x1236 --time 0.5 --quality 1 --set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true --camera '{"mode":"lookAt","eye":[72,64,364],"target":[72,64,64],"fov":28}'`

- `*-main.png`, `*-this-change.png`

r-object says in `warnings` that a record harness returns a function: these scripts are for Studio's command bar and return none. The scene is built by then.

`cost/`: the scenes the cost was measured in, 1280x720, at 0.5 s (`large-moving.luau`, `move.luau` and `falling.luau` as clips of 2 seconds at 30 fps).

`compare.png`: Studio, main and this change under the two lower suns. The pictures are cropped by the same amount at the top and the left.
