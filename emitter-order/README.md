# ParticleEmitters at one place

Which of two emitters at one place draws on top. Three scripts, each for the command bar of an empty place. The white picture is one Studio comes with, loaded by the scripts and not copied here. `SET` at the top of `properties.luau` and `slanted.luau` picks one of their scenes.

- `properties.luau` (2 scenes): 16 pairs of a red and a blue emitter, each once with red's made first and once with blue's. Every emitter sends out one square that stays where it is, and gets the properties listed only after that. No square flies, so only the properties tell which is on top.
- `slanted.luau` (6 scenes): the same for 96 pairs with properties drawn at random, on Attachments and on parts turned every way, seen at a slant.
- `burst.luau`: a still red glow and a blue burst flying every way on one Attachment, in both orders.

What the 128 pairs follow: the emitter whose box is nearest to the camera draws first, under the other. The box is the one round

- its part, 2 studs across at least (all an Attachment has), and
- that part's box, grown by the emitter's largest `Size`, at each of five even steps of a flight over its longest `Lifetime`: at either end of `Speed`, in every direction `SpreadAngle` allows round `EmissionDirection`, with `Drag` and `Acceleration`,

laid along the emitter's own axes and turned with it. How far it is counts straight from the camera to the nearest point of its box along the world's axes. Emitters whose boxes are as near keep the order they were made in, the later on top.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions (those of `slanted.luau` are cut from contact sheets and smaller)
- `*-studio-client.png`: a play test's client

The three agree on every pair. Each scene of pairs draws 32 emitters on purpose: Studio keeps to this while it draws 32 see-through things or fewer. `slanted1-with-a-33rd.png` is the first slanted scene with one more see-through part in view, on the left: three pairs of its third row turned round, and back when it was gone.

r-object at the same size and camera, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`:

- `*-main.png`: main at 91d05d7b
- `*-this-change.png`: with the change

The pictures are cropped to the emitters.
