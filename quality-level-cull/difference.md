`--lod roblox:N` and `r-object cost` use the view distance and size limit measured in Studio 0.742's Edit mode. In 0.751, Edit mode and a play test's client leave out the same parts as each other at all 21 levels, and that isn't what `--lod` leaves out. `--quality N` has the right view distances but slightly different size limits.

Level 8. Each square is cut from the full picture:

![Studio, --lod roblox:8 and --quality 8](https://raw.githubusercontent.com/ariszz/r-object/0e1de65d6f4a41bd43c3fca5435f16b48825621a/quality-level-cull/compare.png)

29 of the 64 squares differ with `--lod roblox:8`, 14 with `--quality 8`.

**What Studio does:**
- **View distance:** a part is left out when the nearest point of its box is farther from the camera than the level's distance, in a straight line. `--quality` already does exactly this.
- **Size:** a part is drawn when `diagonal * 3780 / (depth * tan(fov / 2))` is at least `(24 - level) * 7 / 3`. `diagonal` is that of its box in world axes. `depth` is how far the box's middle is along the view, not in a straight line. In other words, the diagonal has to be at least `(24 - level) / 3` pixels long in a view 1,080 pixels tall: 7.67 at level 1, 1 at level 21.

| Level | Distance: Studio and `--quality` | Distance: `--lod`, `cost` | Size limit: Studio | Size limit: `--lod`, `cost` | Size limit: `--quality` |
| --- | --- | --- | --- | --- | --- |
| 1 | 500 | 300 | 53.67 | 27 | 50 |
| 2 | 800 | 300 | 51.33 | 26 | 50 |
| 3 | 1,200 | 300 | 49.00 | 25 | 50 |
| 4 | 1,600 | 450 | 46.67 | 24 | 44.4 |
| 5 | 1,600 | 470 | 44.33 | 23 | 44.4 |
| 6 | 1,600 | 550 | 42.00 | 22 | 39.7 |
| 7 | 1,600 | 570 | 39.67 | 21 | 39.7 |
| 8 | 1,600 | 600 | 37.33 | 20 | 35.4 |
| 9 | 1,600 | 600 | 35.00 | 19 | 35.4 |
| 10 | 1,600 | 700 | 32.67 | 18 | 31.5 |
| 11 | 1,600 | 1,131 | 30.33 | 17 | 31.5 |
| 12 | 1,600 | 1,600 | 28.00 | 16 | 28 |
| 13 | 2,200 | 2,263 | 25.67 | 15 | 24.9 |
| 14 | 3,000 | 2,263 | 23.33 | 14 | 22.2 |
| 15 | 4,000 | 3,200 | 21.00 | 13 | 19.8 |
| 16 | 6,000 | 4,525 | 18.67 | 12 | 17.5 |
| 17 | 10,000 | 6,400 | 16.33 | 11 | 15.2 |
| 18 | 100,000 | 9,051 | 14.00 | 10 | 12.9 |
| 19 | 100,000 | 100,000 | 11.67 | 9 | 10.9 |
| 20 | 100,000 | 100,000 | 9.33 | 8 | 9.3 |
| 21 | 100,000 | 100,000 | 7.00 | 7 | 6.2 |

r-object uses the straight distance for the size limit too, so with `--quality` a small part disappears towards the sides of the picture where Studio still draws it (third row of the picture).

**How exact this is:** I stepped sizes and distances by 0.1 % around every level's limits, in two Edit mode sessions and on a client. The view distances fit every step. For flat squares, as parts and as `FileMesh`es, the size rule misses 11 of about 58,800 checks, all within 0.05 % of the limit. At some of the levels I also checked fields of view of 20 and 110, a view 600 pixels tall, places 10,000 studs from the origin, and other shapes (balls, turned bars, a turned `MeshPart`): the same limits.

It also gives the smallest cube drawn at every level in `the_size_cull_leaves_out_the_cubes_the_client_did` (client 0.747), so that recording and the rule agree.

**Where it is:** [`lod.rs`](https://github.com/Anime-Vanguards/r-object/blob/91d05d7b480ce58b10ba03ec75a18c53a8f36b30/crates/r-object/src/lod.rs#L109) (`view_distance`, `drawn`) and [`quality.rs`](https://github.com/Anime-Vanguards/r-object/blob/91d05d7b480ce58b10ba03ec75a18c53a8f36b30/crates/r-object/src/quality.rs#L141) (`size_cull`, `drawn`). `docs/render.md`, `docs/cost.md` and `docs/cost-loop.md` give the old distances. #91 changes which box a `SpecialMesh` is measured by, not these limits.

**Question:** should `--lod` and `cost` follow Studio 0.751, so that one rule serves all three? That changes `cost`'s counts at low levels: at quality 2, the phone preset's, it would count parts out to 800 studs instead of 300, but fewer small ones. If you'd like that, I can open a PR.

If you measure this on a client: `QualityLevel` ignores some changes of one step. Set to 4 from 3 it stays at 3, and to 21 from 20 it stays at 20, so read it back or jump further.

Measured and written with Claude Opus 5.6 in Claude Code.