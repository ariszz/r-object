# The view a saved ViewportFrame draws through, in r-interface

`compare.png`: the four `ViewportFrame`s of `saved.rbxm` (saved with a `FieldOfView` of 40, 70 and 100, and without a camera), 200 pixels wide, in an unmodified Studio 0.751.0.7511605 (a play test's client, graphics quality level 21, documented screen capture), in r-interface e79aebf and with the change.

`saved.rbxm`, the script that made it and Studio's whole captures: [viewport-camera](https://github.com/ariszz/r-object/tree/7626f155f9c6aaf7e79096fcaaf53d77effb92e9/viewport-camera).

r-interface, with r-object a06f81cb as its viewport worker: `r-interface render --project saved.project.json --story Saved.story.luau --viewport 2734x1236 --scale 1 --time 1 --dir out`

Pixels of each frame (40,000) more than 12 of 255 from Studio in at least one channel:

| frame | main | this change |
| --- | --- | --- |
| saved with a `FieldOfView` of 40 | 30,174 | 836 |
| 70 | 37,404 | 777 |
| 100 | 39,144 | 401 |
| saved without a camera | 37,397 | 769 |

What is left are the edges of the block.
