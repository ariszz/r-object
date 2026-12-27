# Out of the world and back within a frame

`again.luau`: 12 by 6 cells, one case each (the script says which, in the cells' order). The effect sits on a part that moves one place to the right each step, so what each step leaves lies in a place of its own. The ticks below are steps 6 to 14; the taller one is step 10, in which the scripts take things out of the Workspace and put them back.

- Rows 1 to 3: emitters, with a `Rate`, with `Emit` and `Clear`, and switched or made in that step. Row 4: trails. Row 5: beams that scroll. Row 6: over two steps, into a `Camera` or a `WorldModel` and back, and a step earlier or later.
- `*-studio-1.png`, `*-studio-2.png`: Studio 0.751.0.7511605, graphics quality level 21, a play test's client, two separate play tests. The script is a ModuleScript that a LocalScript requires and calls with `{ Hold = <number in the file name> }`; the picture is taken once the scene stands still at that step.
- `*-main.png`: r-object a06f81cb with r-engine 8e0e93f9. `*-change.png`: the same r-object with the changed r-engine.
- `compare.png`: some of the cells side by side.

What starts over in Studio is an effect that was there the frame before and left the Workspace, itself or with something above it, for however short. One moved within the Workspace keeps what it has, and so does a trail or a beam whose attachments alone left.

Still different after the change:
- An emitter with a `Rate` keeps the particles of step 10 itself, as after an ordinary `Clear()`. Studio has none from that step.
- 2.6 and 2.7 call `Clear()` and `Emit()` in one step: they need the calls recorded in the script's order, which is a change of its own.
- Row 5: the beams that left, by themselves or with what holds them (5.2, 5.3, 5.7, 5.9 and 5.11), have a `clear` in the recording, but this r-object doesn't restart a scroll on it yet. The others have none and keep their scroll in Studio: 5.1 (nothing leaves), 5.4 (straight into another part), 5.5 and 5.6 (their attachments alone), 5.8 (the part that holds the attachments), 5.10 (`Attachment0` set to nil and back) and 5.12 (that part straight into another folder).
- 6.7 (a `Rate` of 60) differs between the two play tests too: Studio's particle clock doesn't follow the steps exactly.
