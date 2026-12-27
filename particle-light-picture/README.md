# Light on big particles, Studio against r-object

Studio 0.751.0.7511605, `LightingStyle` Soft, `PrioritizeLightingQuality` on, graphics quality level 21, a 2734 x 1236 view (some takes 3502 x 1656).

- `*.luau`: the scenes. Each returns a function that builds the scene in `workspace`, sets `Lighting` and puts the camera there, in Studio and in r-object alike. They use only content that comes with Studio. `corners.luau` moves its lamps step by step instead; `studio/corners` holds sheets of its steps. `studio/levels-1.png` and `-2.png` show `grid-lamps` at the quality levels their labels name: all but 3, whose tile was taken at 19.
- `studio/edit-1` and `studio/edit-2`: Edit mode of two separate Studio sessions. `studio/client`: a play test's client, the scene built there and the camera held every frame. A scene without a file there has no such take.
- `main`: r-object at a8671e4d. `change`: the same with the change of the pull request that links here.
- The grey boxes in Studio's pictures cover its own view cube, menu and messages. They're left out of the numbers.

To take one in Studio: put the scene's text in a ModuleScript, set `LightingStyle` and `PrioritizeLightingQuality` as above and the quality level to 21, and call `require(module)()`.

To render one in r-object: `r-object render <scene>.luau --offline --no-service --size 2734x1236 --time 0.5 --set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true --camera '{"mode":"lookAt","eye":[..],"target":[..],"fov":..}'`, the camera being that of the scene's last line.
