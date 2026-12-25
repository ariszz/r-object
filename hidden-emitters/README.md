# Effects with a ZOffset behind walls

Which ParticleEmitters and Beams Studio leaves out because opaque parts hide them where they stand, though their `ZOffset` would bring them before those. Two scripts, each for the command bar of an empty place. The white picture is one Studio comes with, loaded by the scripts and not copied here.

Every wall is 3.6 studs across, 60 studs from the camera, with one red square or Beam behind its middle as the camera sees it: 4 studs behind, but for two of 0.7 and 1.7 studs that the script names, and with a `ZOffset` of 10 that brings it before the wall. So where red shows on a wall, Studio drew the emitter or Beam. Four controls have a `ZOffset` of 0. Each emitter sends out one square, and gets its other properties and its place only after that, so the square stays where it is.

- `hidden.luau`: 24 cases, named in the script, row by row from the top left. Cells 1, 8 and 20 are controls, and the last wall was meant to hold a picture, but is a plain one.
- `sweep.luau`: in the first two cells the square flies out from behind the wall at `Speed` 5 for 0.6 seconds and is stopped there, the second a control. In the next eleven an Attachment stands behind the wall's middle and its square, 0.4 studs across, 1.4 to 1.9 studs to the right of it. In the last eleven Attachment and square are both 0.7 to 1.2 studs to the right.

What the 48 cells follow: an emitter is left out when its box is hidden. That is the box that decides which of two emitters at one place draws first ([emitter-order](https://github.com/ariszz/r-object/tree/a038e7f84e6691eb0148b578c6828fbe143c20ea/emitter-order)):

- its part, 2 studs across at least (all an Attachment has),
- where its flights could go, by its largest `Size`, and
- the middles of the squares alive, whatever their `Size`.

So a square that is hidden itself shows when its Attachment stands within a stud of the wall's edge, when its emitter's flights would go farther, or when its `Size` grows later, and one half a stud behind the wall shows because the box reaches before it. The five Beams agree with what r-object goes by, the box round its ends widened by half its width and half its `CurveSize`, but don't pin those halves down. Neon, Glass, a Ball and two walls side by side hide as one wall does. A half-transparent wall hides nothing.

Studio 0.751.0.7511605, unmodified, a new empty place, graphics quality level 21, driven by the scripts and the documented screen capture:

- `*-studio-edit-1.png`, `*-studio-edit-2.png`: Edit mode, two separate sessions
- `*-studio-client.png`: a play test's client

The three agree on every cell.

r-object at the same size and camera, `--set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true`:

- `*-main.png`: main at 91d05d7b, another picture than Studio's in 7 cells of `hidden.luau` and 10 of `sweep.luau`
- `*-this-change.png`: with the change, 1 and 1. Behind the Ball the square shows: r-object has a Ball hide what a box inside it hides, and the emitter's box ends 0.1 studs from that one's edge. In the sweep the Attachment at 0.8 studs stays hidden, where Studio draws it from 0.8 on and r-object from 0.85.

The pictures are cropped to the walls.
