# Flat particles that go straight up or down

Which way `Orientation` `VelocityPerpendicular` turns a particle's image when the particle goes straight up or down, in Studio 0.751.0.7511605 and in r-object.

- `cards.luau` returns `draw(scene)`, which builds one of six scenes ("attachments", "exact", "parts", "ways" and "tiny", 931 cards in all, and "leans", 60 more, taken on the client only) and gives back each card's rotation. Every card is one still particle with the built-in `rbxasset://textures/face.png`, seen from above. The camera has to be put there: `CFrame.lookAt(Vector3.new(0, 1040, 0.05), Vector3.new(0, 1000, 0))`, `FieldOfView` 42, a view of 2734 x 1236 pixels, pictures from 2 seconds on (the cards then stand still).
- `studio/edit-1` and `studio/edit-2`: Edit mode of two separate Studio sessions. `studio/client`: a play test's client. (Studio's view cube, the client's menu icons and a plugin's notice are blanked.)
- `main`, `fix`: r-object before (a576b222) and after the change, with r-engine#195, which keeps such rotations exactly in the recording.
- `rows.json`: each card's kind, `EmissionDirection` and world rotation, as r-engine's `CFrame`s give them. Studio's are the same numbers to the last digit, but for the 11 cards of "tiny" with a number too small for a normal single-precision float, which Studio takes as 0.
- `turns.py rows.json studio/edit-1 studio/edit-2 main fix` (folders of a take's `<scene>.png`) measures how each image is turned and compares it with the rule.

**The rule:** the image's up is the world's up less its share along the velocity, however little is left. The velocity is the emitter's world rotation times its `EmissionDirection`, as single precision turns the look vector to that side: `Right` is (1, 0, 4.371139e-8), `Top` (0, 1, 4.371139e-8), `Back` (-8.742278e-8, 0, 1), and so on. With nothing left (each part of the lean squared, below the smallest normal number) the particle isn't drawn.

| cards turned another way than the rule | Studio, first Edit session | Studio, second | Studio, client | main (a576b222) | this change |
| --- | --- | --- | --- | --- | --- |
| `"attachments"`, 234 cards | 0 | 0 | 0 | 183 | 0 |
| `"exact"`, 234 cards | 0 | 0 | 0 | 0 | 0 |
| `"parts"`, 234 cards | 0 | 0 | 0 | 183 | 0 |
| `"ways"`, 157 cards | 0 | 0 | 0 | 129 | 0 |
| `"tiny"`, 72 cards | 0 | 0 | 0 | 27 | 0 |
| `"leans"`, 60 cards |  |  | 0 | 12 | 0 |
