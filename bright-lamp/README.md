# Particles beside bright lamps

Scenes of particles beside lamps, each a function that takes `{ Hold = <number> }`. `Hold` picks the variant:

- `steps.luau`: 72 particles, all but 4 beside a red lamp, 2 to 600 bright, 3 studs before it. The sun's `Brightness` is `Hold` x 0.1 (recorded: 5 and 20). 71 of them were read: the twelfth of the sixth row lies under a notice of Studio's.
- `most.luau`: 72 greys, 1 to 72 of 255, under a sun of 200 (`Hold` 3) or 400 (5). 71 were read, as above. `Hold` 2 has a white lamp of 1,000 before each under the sun of 200 (recorded once, for the most a light can be).
- `large.luau`: particles 18 and 36 studs wide beside one to five lamps (`Hold` 1).
- `over.luau`: brightly lit particles under black ones, see-through, several of one emitter over each other, with `LightEmission` 0 to 1 and `LightInfluence` 0.1 to 1, beside red lamps of 3 to 66, and unlit ones for comparison. Three of the lit ones lie under a lit grey one instead of a black one. 71 of the 72 cells were read: the last lies under the same notice. `Hold` 1, 2 and 3 are an `ExposureCompensation` of 0, -2 and 2.
- `soft.luau`: the same with a texture of soft edges, 1 to 8 particles of one emitter (left half) or of as many emitters (`Hold` 1).
- `smoke.luau`: a `Smoke` of `Opacity` 0.2, 0.5 and 1 beside red lamps of 1 to 66, after 5 seconds. 17 of the 18 were read, as above. `Hold` 300 and 301 are an `ExposureCompensation` of 0 and -3. For this one r-object needs `--time 5.1`.
- `fine.luau`: 56 x 24 small particles over the edge of one red lamp's light, which goes from none (lower right) to its most (upper left), with a dim sun's green and blue. `Hold` 1 and 2 are two suns. The camera is the same with `fov` 6.6.

Which rule the steps of the light follow is read from `fine.luau`. The top row is left out, which leaves 1,288 particles. Of these count the ones whose middle 3 x 3 pixels are even (red within 1 level, green and blue the same) and whose red is 42 to 216, each colour once. For a rule, the sun's green and blue are two unknown numbers for the whole picture. Each pair on a grid of 6 x 6 gives the colours that the rule allows, and the pair that explains most of the read ones, within 0.65 of a level in each channel, stands for the rule.

In `steps.luau`, `most.luau`, `large.luau` and `fine.luau` the first step runs twice, so each emitter shows two particles, within the 0.05 studs of the part that holds it, in every frame alike. It matters in `large.luau` alone, where the widest ones fade before the wall behind them.

```sh
r-object render steps.luau --offline --no-service --size 2734x1216@1 --time 0.2 --context '{"Hold":5}' --set Lighting.LightingStyle=1 --set Lighting.PrioritizeLightingQuality=true --camera '{"mode":"lookAt","eye":[0,100,130],"target":[0,100,0],"fov":21.5}' --out steps
```

In Studio (0.751.0.7511608, Edit mode, quality level 21, a view of 2734 x 1216) each was built by a `require` of its module in an empty place with `Lighting.LightingStyle` Soft and `Lighting.PrioritizeLightingQuality` on. The picture was taken about 6.6 seconds after the last step, as the lamps' light comes in over some frames.

`over.luau` was recorded in three sessions of its own, `soft.luau` and `smoke.luau` in the second and third of these and in a fourth. In these three scenes a `BloomEffect` of `Intensity` 0 keeps the bloom out.

`compare.png` has, from above, `large.luau`, `steps.luau` with `Hold` 5 and `over.luau` with `Hold` 1: Studio (the third session of each), main f0284c2d, this change.
