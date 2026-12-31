# FacingCameraWorldUp particles

`world-up.luau` is a function that takes `{ Hold = <number> }`: 45 white squares of `Size` 1.5 with `Orientation` `FacingCameraWorldUp`, 5 studs apart, in five rows (as made, `Rotation` 40, `RotSpeed` 3, `Squash` 0.7, `Rotation` 110 with `Squash` -0.5). `Hold` picks the camera:

| Hold | camera | sessions |
|---|---|---|
| 1 | level | 3 |
| 2 | rolled by 0.5 | 3 |
| 4 | straight down | 3 |
| 5 | straight up | 3 |
| 9 | straight down, turned by 0.6 | 3 |
| 7 | rolled by 90 degrees | 3 |
| 3, 6, 8 | tilted; turned and rolled; a field of view of 100 | 1 |

```sh
r-object render world-up.luau --offline --no-service --size 2734x1216@1 --time 0.13 --context '{"Hold":2}' --set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true --camera '{"mode":"cFrame","fov":70,"components":[0,100,30,0.877583,-0.479426,0,0.479426,0.877583,0,0,0,1]}' --out rolled
```

In Studio (0.751.0.7511608, Edit mode, quality level 21, a view of 2734 x 1216) it was built by a `require` of the module in an empty place, which also sets the camera, and the picture was taken once the particles stood still. `Lighting.LightingStyle` was Soft and `Lighting.PrioritizeLightingQuality` on. The script emits once before the first frame and once in it, so up to two particles lie over each other in Studio, anywhere in a part 0.05 studs wide. The three level sessions came out identical. In the other cameras a square's corners lie up to 3.4 pixels from the sessions' mean (166 squares whose four edges could be fitted); the 20 that r-object's test holds lie within a pixel of it.

The script clears the place it runs in (`workspace.Scene` and everything in `Lighting`), so run it in an empty one.

`Arrow = true` in the table shows an arrow (`rbxasset://textures/rotationArrow.png`, from the install) instead of the white square, to see which way the image lies: one capture each of `Hold` 1, 2, 4, 5 and 9.

`compare.png`: Studio, main, this change; the rolled camera above and straight down below.
