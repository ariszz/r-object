r-object takes the colour of a character's limbs from its `BodyColors`. Studio draws each limb in its own `Color`, and a `BodyColors` only writes that `Color` at certain moments. So a limb painted afterwards comes out in the skin colour. Scripts do this for afterimages: clone the character, paint the parts, place the clone.

My own scene, left to right: a rig, the rig painted dark blue, a clone painted before it's placed, the same clone in Neon at `Transparency` 0.5. (Studio draws the Neon head without Neon. That is a separate matter.)

| Studio 0.751 | r-object (a576b222) |
| --- | --- |
| ![Studio draws the last three rigs dark blue](https://raw.githubusercontent.com/ariszz/r-object/8cb97484e1730067de583465b5eb4523cbe79ce4/body-colors/studio.png) | ![r-object draws all four rigs in their BodyColors](https://raw.githubusercontent.com/ariszz/r-object/8cb97484e1730067de583465b5eb4523cbe79ce4/body-colors/r-object.png) |

### What Studio does

Read from scripts on R6 and R15 rigs, in the editor and in a play test's client and server:

| What happens | The limbs' `Color` |
| --- | --- |
| A `BodyColors` comes into a character, or one of its colours changes | takes all six colours |
| A script writes a limb's `Color` afterwards | stays as written |
| A painted clone is placed | stays as written |
| A place or model file is loaded, or a character is cloned | takes the colours if both the limb and the `Humanoid` come before the `BodyColors` among the children, else stays |

### Proposal

- **Place and model files:** apply the last row while loading, then draw each limb in its `Color`.
- **r-engine recordings:** always draw the limb's `Color`. The recorder already holds what the scripts and the `BodyColors` wrote. The file rule would undo paint from before the recording began.
- Clothing, heads and `ViewportFrame`s take the same colour.

r-engine doesn't write the limbs from a `BodyColors` yet, so that change goes in first.

### Open question

Recordings made before that r-engine change can hold limbs that never took their `BodyColors`, and nothing in a recording says which r-engine made it. Drawn by the new rule, some would come out in the wrong colour.

I'd have r-engine write a format number into `playback.json` and r-object draw recordings without it as today, so nobody's saved takes change. The simpler way is no number, and a new recording where the colours come out wrong. Which do you prefer?

Claude Opus 5.6 in Claude Code
