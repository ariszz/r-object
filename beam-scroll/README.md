# What starts a Beam's texture scroll again

Beams that lie alike, `TextureSpeed` 1.2, one change each, mostly at step 20 of 40. Every attachment that is exchanged stands where the old one stood, so only the scroll differs (a beam whose two ends are swapped is mirrored too). After step 40 `TextureSpeed` is 0 and the picture is taken: the texture has moved by 0.77 to 0.78 of its length where nothing started it again, by 0.37 to 0.40 where step 20 did.

- `beam-scroll.luau`: 9 by 4 beams: an attachment exchanged, missing or away, the beam or what holds it moved or out of the world, `Enabled`, `TextureSpeed`, `Texture`, `SetTextureOffset`. Five takes.
- `beam-ends.luau`: 9 by 2 beams: both ends swapped, an end set to nil and back within one step, `SetTextureOffset` while an end is nil. Two takes.

Studio: 0.751.0.7511605, graphics quality level 21, a play test's client. Each script is a ModuleScript that a LocalScript requires and calls with `{}`. Takes a to d of `beam-scroll` are from one play test, e from a second one of the same Studio; the two takes of `beam-ends` are from two play tests of another. In a to d Lighting still had the two effects Studio adds to a new place, so their colours are lighter.

The pictures:

- `studio-scroll-e.png`, `studio-scroll-c.png`: takes e and c. a, b and d are here only as numbers, in the table below.
- `studio-ends-a.png`, `studio-ends-b.png`: both takes.
- `main.png`: r-object a06f81cb with r-engine 8e0e93f9. `change.png`: with the change.
- `main-with-calls.png`, `change-with-calls.png`, `ends-main-with-calls.png`, `ends-change-with-calls.png`: the same recordings with the actions r-engine doesn't write put in by hand: a `clear` where the script takes the beam, or what holds it, out of the world and back within one step (2.4 to 2.6, 4.7, 4.8), an end set to nil and back within one step (1.4 to 1.6 of `beam-ends`), and a `textureOffset` for each `SetTextureOffset`.
- `compare.png`: some of the cells side by side: Studio's take e and take a, and the renders with those calls.

How far the texture has moved, in lengths of it, read from the pictures (`main` and `this change` from the renders with those calls). One step of 1/60 s is 0.02.

## beam-scroll.luau

| | the change | a | b | c | d | e | main | this change |
|---|---|---|---|---|---|---|---|---|
| 1.1 | `function() end` | 0.777 | 0.774 | 0.782 | 0.781 | 0.775 | 0.781 | 0.781 |
| 1.2 | `At(20, function(x, beam) beam.Attachment1 = x.b2 end)` | 0.398 | 0.392 | 0.399 | 0.394 | 0.391 | 0.781 | 0.381 |
| 1.3 | `At(20, function(x, beam) beam.Attachment0 = x.a2 end)` | 0.398 | 0.392 | 0.399 | 0.394 | 0.391 | 0.781 | 0.381 |
| 1.4 | `At(20, function(x, beam) beam.Attachment1 = x.b2 beam.Attachment1 = x.b end)` | 0.778 | 0.775 | 0.783 | 0.781 | 0.776 | 0.781 | 0.781 |
| 1.5 | `At(10, function(x, beam) beam.Attachment0 = nil end, 20, function(x, beam) beam.Attachment0 = x.a end)` | 0.399 | 0.392 | 0.399 | 0.395 | 0.391 | 0.781 | 0.381 |
| 1.6 | `At(10, function(x, beam) beam.Attachment0 = nil end, 20, function(x, beam) beam.Attachment0 = x.a2 end)` | 0.399 | 0.393 | 0.400 | 0.395 | 0.391 | 0.781 | 0.381 |
| 1.7 | `At(10, function(x) x.b.Parent = nil end, 20, function(x) x.b.Parent = x.far end)` | 0.779 | 0.776 | 0.783 | 0.782 | 0.776 | 0.781 | 0.781 |
| 1.8 | `At(20, function(x) x.far.Parent = nil end, 21, function(x) x.far.Parent = model end)` | 0.779 | 0.776 | 0.784 | 0.782 | 0.777 | 0.781 | 0.781 |
| 1.9 | `At(10, function(x) x.far.Parent = nil end, 20, function(x) x.far.Parent = model end)` | 0.779 | 0.776 | 0.784 | 0.783 | 0.777 | 0.781 | 0.781 |
| 2.1 | `At(20, function(x) x.b.Parent = x.other end)` | 0.774 | 0.771 | 0.779 | 0.778 | 0.772 | 0.778 | 0.778 |
| 2.2 | `At(20, function(x, beam) beam.Parent = x.other end)` | 0.775 | 0.771 | 0.779 | 0.778 | 0.772 | 0.778 | 0.778 |
| 2.3 | `At(20, function(x) x.part.Parent = model end)` | 0.775 | 0.771 | 0.779 | 0.778 | 0.772 | 0.778 | 0.778 |
| 2.4 | `At(20, function(x, beam) beam.Parent = nil beam.Parent = x.part end)` | 0.395 | 0.389 | 0.396 | 0.391 | 0.388 | 0.778 | 0.378 |
| 2.5 | `At(20, function(x) x.part.Parent = nil x.part.Parent = x.group end)` | 0.396 | 0.389 | 0.396 | 0.391 | 0.388 | 0.778 | 0.378 |
| 2.6 | `At(20, function(x) x.group.Parent = nil x.group.Parent = model end)` | 0.396 | 0.389 | 0.396 | 0.392 | 0.388 | 0.778 | 0.378 |
| 2.7 | `At(20, function(x) x.b.Parent = nil x.b.Parent = x.far end)` | 0.776 | 0.772 | 0.780 | 0.779 | 0.773 | 0.778 | 0.778 |
| 2.8 | `At(10, function(x, beam) x.b2.Parent = nil beam.Attachment1 = x.b2 end, 20, function(x) x.b2.Parent = x.part end)` | 0.597 | 0.586 | 0.601 | 0.592 | 0.593 | 0.778 | 0.578 |
| 2.9 | `At(10, function(x, beam) beam.Parent = nil end, 20, function(x, beam) beam.Parent = x.part end)` | 0.397 | 0.390 | 0.397 | 0.393 | 0.389 | 0.378 | 0.378 |
| 3.1 | `At(20, function(x, beam) beam.Enabled = false end, 21, function(x, beam) beam.Enabled = true end)` | 0.371 | 0.369 | 0.372 | 0.379 | 0.374 | 0.360 | 0.360 |
| 3.2 | `At(20, function(x, beam) beam.Enabled = false beam.Enabled = true end)` | 0.777 | 0.773 | 0.781 | 0.780 | 0.774 | 0.780 | 0.780 |
| 3.3 | `At(20, function(x, beam) beam.TextureSpeed = 0.6 end)` | 0.576 | 0.576 | 0.578 | 0.579 | 0.572 | 0.580 | 0.580 |
| 3.4 | `At(10, function(x, beam) beam.TextureSpeed = 0 end, 20, function(x, beam) beam.TextureSpeed = 1.2 end)` | 0.577 | 0.578 | 0.579 | 0.582 | 0.572 | 0.580 | 0.580 |
| 3.5 | `At(10, function(x, beam) beam.TextureSpeed = 0 end, 20, function(x, beam) beam.Attachment1 = x.b2 end)` | 0.000 | 0.000 | 0.000 | 0.000 | 0.000 | 0.180 | 0.000 |
| 3.6 | `At(10, function(x, beam) beam.Texture = "" end, 20, function(x, beam) beam.Texture = ARROW end)` | 0.778 | 0.774 | 0.782 | 0.781 | 0.775 | 0.780 | 0.780 |
| 3.7 | `At(20, function(x, beam) beam.TextureLength = 2 beam.TextureLength = 1 beam.TextureMode = Enum.TextureMode.Wrap beam.TextureMode = Enum.TextureMode.Stretch end)` | 0.778 | 0.775 | 0.783 | 0.781 | 0.775 | 0.780 | 0.780 |
| 3.8 | `At(10, function(x, beam) beam.Attachment1 = x.b2 end, 20, function(x, beam) beam.Attachment1 = x.b end)` | 0.399 | 0.392 | 0.399 | 0.395 | 0.391 | 0.780 | 0.380 |
| 3.9 | `function(n, x, beam) if n == 1 then beam.Attachment0 = nil elseif n == 20 then beam.Attachment0 = x.a end end` | 0.399 | 0.393 | 0.400 | 0.395 | 0.392 | 0.780 | 0.380 |
| 4.1 | `At(10, function(x, beam) beam:SetTextureOffset(0.3) end)` | 0.294 | 0.283 | 0.298 | 0.290 | 0.290 | 0.277 | 0.277 |
| 4.2 | `At(10, function(x, beam) beam:SetTextureOffset(0.3) end, 20, function(x, beam) beam.Attachment1 = x.b2 end)` | 0.394 | 0.388 | 0.395 | 0.390 | 0.386 | 0.277 | 0.377 |
| 4.3 | `At(20, function(x, beam) beam:SetTextureOffset(0.3) beam.Attachment1 = x.b2 end)` | 0.094 | 0.088 | 0.095 | 0.090 | 0.087 | 0.077 | 0.077 |
| 4.4 | `At(20, function(x, beam) beam.Attachment1 = x.b2 beam:SetTextureOffset(0.3) end)` | 0.095 | 0.088 | 0.095 | 0.090 | 0.087 | 0.077 | 0.077 |
| 4.5 | `function(n, x, beam) if n == 10 then beam.Attachment0 = nil elseif n == 15 then beam:SetTextureOffset(0.3) elseif n == 20 then beam.Attachment0 = x.a end end` | 0.395 | 0.388 | 0.395 | 0.391 | 0.387 | 0.177 | 0.377 |
| 4.6 | `function(n, x, beam) if n == 10 then beam.Enabled = false elseif n == 15 then beam:SetTextureOffset(0.3) elseif n == 20 then beam.Enabled = true end end` | 0.095 | 0.089 | 0.096 | 0.091 | 0.087 | 0.377 | 0.377 |
| 4.7 | `At(20, function(x, beam) beam:SetTextureOffset(0.3) beam.Parent = nil beam.Parent = x.part end)` | 0.095 | 0.089 | 0.096 | 0.091 | 0.088 | 0.077 | 0.077 |
| 4.8 | `At(20, function(x, beam) beam.Parent = nil beam.Parent = x.part beam:SetTextureOffset(0.3) end)` | 0.096 | 0.089 | 0.096 | 0.091 | 0.088 | 0.077 | 0.077 |
| 4.9 | `At(20, function(x, beam) beam.Attachment0 = nil end, 21, function(x, beam) beam.Attachment0 = x.a beam:SetTextureOffset(0.3) end)` | 0.069 | 0.068 | 0.070 | 0.077 | 0.072 | 0.057 | 0.057 |

4.6 is the one that differs from Studio, on main as with the change: an offset set while `Enabled` is off.

## beam-ends.luau

| | the change | a | b | main | this change |
|---|---|---|---|---|---|
| 1.1 | `function() end` | 0.781 | 0.773 | 0.781 | 0.781 |
| 1.2 | `At(20, function(x, beam) beam.Attachment0, beam.Attachment1 = x.b, x.a end)` | 0.400 | 0.384 | 0.781 | 0.381 |
| 1.3 | `At(10, function(x, beam) beam.Attachment0, beam.Attachment1 = x.b, x.a end, 20, function(x, beam) beam.Attachment0, beam.Attachment1 = x.a, x.b end)` | 0.398 | 0.383 | 0.781 | 0.381 |
| 1.4 | `At(20, function(x, beam) beam.Attachment0 = nil beam.Attachment0 = x.a end)` | 0.782 | 0.774 | 0.781 | 0.781 |
| 1.5 | `At(20, function(x, beam) beam.Attachment1 = nil beam.Attachment1 = x.b end)` | 0.782 | 0.774 | 0.781 | 0.781 |
| 1.6 | `At(20, function(x, beam) beam.Attachment0, beam.Attachment1 = nil, nil beam.Attachment0, beam.Attachment1 = x.a, x.b end)` | 0.782 | 0.774 | 0.781 | 0.781 |
| 1.7 | `At(20, function(x, beam) beam.Attachment0 = nil end, 21, function(x, beam) beam.Attachment0 = x.a end)` | 0.379 | 0.371 | 0.781 | 0.361 |
| 1.8 | `At(20, function(x) x.b.Parent = nil end, 21, function(x) x.b.Parent = x.far end)` | 0.783 | 0.775 | 0.781 | 0.781 |
| 1.9 | `function(n, x, beam) beam.Attachment1 = if n % 2 == 0 then x.b2 else x.b end` | 0.002 | 0.002 | 0.781 | 0.001 |
| 2.1 | `function(n, x, beam) if n == 10 then beam.Attachment0 = nil elseif n == 19 then beam:SetTextureOffset(0.3) elseif n == 20 then beam.Attachment0 = x.a end end` | 0.395 | 0.379 | 0.098 | 0.378 |
| 2.2 | `function(n, x, beam) if n == 10 then beam.Attachment0 = nil beam:SetTextureOffset(0.3) elseif n == 20 then beam.Attachment0 = x.a end end` | 0.395 | 0.379 | 0.278 | 0.378 |
| 2.3 | `At(10, function(x, beam) beam.Attachment0 = nil end, 20, function(x, beam) beam:SetTextureOffset(0.3) beam.Attachment0 = x.a end)` | 0.095 | 0.080 | 0.078 | 0.078 |
| 2.4 | `At(10, function(x, beam) beam.Attachment0 = nil end, 20, function(x, beam) beam.Attachment0 = x.a beam:SetTextureOffset(0.3) end)` | 0.096 | 0.080 | 0.078 | 0.078 |
| 2.5 | `At(20, function(x, beam) beam:SetTextureOffset(0.3) beam.Attachment0 = nil beam.Attachment0 = x.a end)` | 0.096 | 0.080 | 0.078 | 0.078 |
| 2.6 | `At(10, function(x, beam) beam:SetTextureOffset(0.3) end, 20, function(x, beam) beam.Attachment0, beam.Attachment1 = x.b, x.a end)` | 0.395 | 0.380 | 0.278 | 0.378 |
| 2.7 | `At(20, function(x, beam) beam.Attachment0, beam.Attachment1 = x.b, x.a beam:SetTextureOffset(0.3) end)` | 0.095 | 0.079 | 0.078 | 0.078 |
| 2.8 | `function(n, x, beam) if n == 1 then beam.Attachment0 = nil elseif n == 15 then beam:SetTextureOffset(0.3) elseif n == 20 then beam.Attachment0 = x.a end end` | 0.397 | 0.381 | 0.178 | 0.378 |
| 2.9 | `At(20, function(x, beam) beam:SetTextureOffset(0.3) end)` | 0.097 | 0.081 | 0.078 | 0.078 |
