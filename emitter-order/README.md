# ParticleEmitters at one place

Which of two emitters at one place draws on top. Five scripts, each for the command bar of an empty place. The white picture is one Studio comes with, loaded by the scripts and not copied here. `SET` at the top of `properties.luau`, `slanted.luau` and `moved.luau` picks one of their scenes.

- `properties.luau` (2 scenes): 16 pairs of a red and a blue emitter, each once with red's made first and once with blue's. Every emitter sends out one square at `Speed` 0, and gets the properties listed only after that, so only the properties tell which is on top.
- `slanted.luau` (6 scenes): the same for 96 pairs with properties drawn at random, on Attachments and on parts turned every way, seen at a slant.
- `steps.luau`: 16 pairs of a still blue emitter and a red one whose particles would fly towards the camera against its `Acceleration`, chosen so that the number of steps the flight is reckoned in decides which is on top.
- `moved.luau` (4 scenes): 64 pairs whose squares are born off their Attachments, which go to the pair's place afterwards. Nothing flies, and only the squares' places differ. In the first scene blue's square is always 4 studs in front of its Attachment and red's 3.2 to 4.1, in the fourth red's Attachments are turned.
- `burst.luau`: a still red glow and a blue burst flying every way on one Attachment, in both orders.

What the 208 pairs follow: the emitter whose box is nearest to the camera draws first, under the other. The box holds

- its part, 2 studs across at least (all an Attachment has),
- that part's box, grown by the emitter's largest `Size`, at each of five even steps of a flight over its longest `Lifetime`: at either end of `Speed`, in every direction `SpreadAngle` allows round `EmissionDirection`, with `Drag` and `Acceleration`, all laid along the emitter's own axes and turned with it, and
- the places of the particles alive, whatever their `Size`.

How far it is counts straight from the camera to the nearest point of its box along the world's axes. Emitters whose boxes are as near keep the order they were made in, the later on top. With 3, 4, 6, 7, 8 or 200 steps in place of five, 6, 6, 10, 11, 11 and 14 pairs of `steps.luau` would be the other way round.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions (those of `slanted.luau` are cut from contact sheets and smaller). The thin white lines in `moved*` and `steps` are the ruler Studio's Select tool shows after a start.
- `*-studio-client.png`: a play test's client. In `properties2`, taken later than in Edit mode, red's `Acceleration` has carried its first two squares off to the left: blue is over them where they still meet.

The three agree on every pair. Each scene of pairs draws 32 emitters on purpose: Studio keeps to this while it draws 32 see-through things or fewer. `slanted1-with-a-33rd.png` is the first slanted scene with one more see-through part in view, on the left: three pairs of its third row turned round, and back when it was gone.

r-object at the same size and camera, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`:

- `*-main.png`: main at 91d05d7b
- `*-this-change.png`: with the change

The pictures are cropped to the emitters.
