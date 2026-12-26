# What a ViewportFrame outside the PlayerGui keeps

`kids.luau`: four `SurfaceGui`s in their parts (top row) and the same four in `StarterGui` or the `PlayerGui`, with the part as their `Adornee` (bottom row). From the left: a green `Frame` inside the `ViewportFrame`, a `UIStroke` and a `UICorner` on it, a `UIListLayout` with the `ViewportFrame` first, and one inside a yellow `Frame`.

Studio 0.751.0.7511605, unmodified, new empty places, graphics quality level 21, documented screen capture:

- `kids-studio-edit-1.png`, `kids-studio-edit-2.png`: Edit mode, two sessions
- `kids-studio-client.png`: a play test's client

In the top row Studio draws neither the world nor the background. The green `Frame`, the `UIStroke` round the corners and the slot in the list stay. The three takes differ by at most 1 of 255.

r-object, main (443b1f40) and this change, with r-engine 75df4382:

- `kids-main.png`, `kids-this-change.png`: `r-object render kids-client.luau --map place.rbxl --offline --no-service --size 2734x1242@1 --time 1 --camera '{"mode":"lookAt","eye":[0,502,36],"target":[0,502,0],"fov":42}'`

`place.rbxl` is the empty place the takes were made in: its Lighting saves no `Technology`, so Studio adds a `ColorGradingEffect` with the Retro tonemapper, which shifts the colours of GUIs in the world. `kids-client.luau` runs `kids.luau` as on the client. The pictures are cropped to the parts.

`compare.png`: Studio's client, main and this change.
