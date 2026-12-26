# Scene board changes

Changes to how the scene board is recorded and judged, newest first. Each entry gives the scores before and after.

## 2026-12-26: 38 scenes of materials under Soft lighting

The board grows by 38 scenes, from 3,957 to 3,995. None of the 38 matches yet, so the share goes from 21.78 % to 21.58 % with the same 862 matches. 862 match,
2,661 differ, 472 not measured. No other scene moves: it is the same r-object (f441afcc), and the rules and limits are the same.

- **What they are:** one 3-stud block of a material on a SmoothPlastic floor, as in the materials group. 23 have LightingStyle Soft and the 2022 textures, 12 have
  Soft and the older textures (Use2022Materials off), and 3 are Basalt, CrackedLava and Glacier with the older textures under the board's usual light. None
  repeats a scene the board had.
- **How they were recorded:** each scene in two sessions of one simulator build, the block made anew 12 times in each, so its texture's place varies. The
  recordings also serve r-object's documentation tests.
- **What fails.** On the material itself 33 of the 38 fit Roblox's recordings. The other five are DiamondPlate-soft (its brightness or colour) and, with the older
  textures, Basalt-old-set, Basalt-soft-old-set, Concrete-soft-old-set and Slate-soft-old-set (their detail). All 38 miss on the floor beside the block: the soft
  shading next to it and the edge of its shadow are off, most by 1 to 3 levels of 255 and none by more than 7, on 0.3 % of the picture. The materials scenes with
  the same block under the usual light miss there too.

## 2026-12-26: drawn again on r-object f441afcc

757 match, 2,739 differ, 461 not measured → 862 match, 2,623 differ, 472 not measured. The share goes from 19.13 % to 21.78 % (862 of 3,957).
Every scene is drawn with r-object f441afcc (was ded576b0). The recordings, the rules and the limits are the same.

- **111 scenes start matching:** 28 in grazing, 19 materials, 8 edges, 7 sun, 6 characters, 5 pairs, 4 each in color and banding, 3 each in materials-legacy,
  surfaces, mesh-parts and ambient, 2 each in glass, decals, lights, sky and particles, and one each in lighting-style, atmosphere, world-text, avatars, quality,
  composite, cross and tricks. In grazing it is mostly the floors with an image seen at a low angle, in materials the 13 blocks lit by a lamp at night.
- **Closer on average.** Over the 3,485 scenes scored both times, the pixels past the floor fall from 3.26 % to 2.84 % on average. 305 scenes are better by a
  point or more, most of them in materials, grazing, characters and composite. 14 are worse. Nine of those are floors of one material seen at a low angle
  (Glass 10.5 to 20.2 %, Ice 13.6 to 17.2, Limestone 6.0 to 9.5, CrackedLava 10.3 to 12.9, Rock 9.9 to 12.3, Slate 16.5 to 18.5, Marble 6.7 to 8.4,
  CorrodedMetal 8.5 to 10.2, Glacier 13.3 to 14.7), the others particles/fuzz-12 (41.2 to 49.6), composite/arena-day (4.5 to 6.3),
  sky/clouds-0.6-0.7-clock-17.8 (35.2 to 36.7) and decals/fuzz-26 and -27 (12.7 to 13.7, 1.6 to 2.9).
- **6 scenes stop matching:**

| Scene | What fails now | What moved it |
|---|---|---|
| materials/Rock-floor-grazing | the mean colour of 2 of its 60 tiles | the floor's texture starts at another place; with the place the recording shows, it matches |
| coplanar/fuzz-06 | the textures' median fit, 1.26 of 1.2 allowed (was 1.19) | the start of a texture as well, with small parts from the common highlight and the texture filter; with the recording's place, it matches |
| coplanar/decal-on-flush-plate | 35 wrong pixels of 16, in two tiles, each off by 1 level of 255 | the highlight's one width and strength for every surface |
| glass/Glass-Cylinder-t0.6 | 655 wrong pixels of 631, in one tile (2,019 to 2,023 in the picture) | no single change to the shaders |
| glass/fuzz-23 | 543 of 529, in one tile (the picture as a whole is closer: 1,642 to 1,521) | not the shaders |
| pairs/row16 | 73 of 68, in one tile (350 to 408 in the picture) | no single change to the shaders |

  They were traced by drawing them with one change taken out at a time.
- **11 that differed aren't measured now:** six of the fires in effects, avatars/fuzz-15 and -16, banding/sun-glare-floor-Glass, pairs/single-material-glass
  and cross/neon-behind-glass-t0. r-object fits now wherever their recordings agree with each other, and those differ on too many pixels to say more.

## 2026-12-24: drawn again on r-object ded576b0

658 match, 2,829 differ, 470 not measured → 757 match, 2,739 differ, 461 not measured. The share goes from 16.63 % to 19.13 % (757 of 3,957).
Every scene is drawn with r-object ded576b0 (was 45d763ea). The recordings, the rules and the limits are the same.

- **104 scenes start matching:** 23 in color, 12 lights, 10 tricks, 8 sky, 7 post, 5 cross, 4 each in glass, surfaces and coplanar, 3 each in particles, edges,
  grazing and banding, 2 each in shadows, world-text, characters, crowds and pairs, and one each in shapes, sorting, sun, quality and leaks. In color it is
  Marble, Foil, Ice and Glass with a Reflectance, in tricks very bright lamps, and in sky larger moons.
- **Closer on average.** Over the 3,485 scenes scored both times, the pixels past the floor fall from 3.62 % to 3.25 % on average. 185 scenes are better by a
  point or more. Four are worse: effects/smoke-on-attachment (41.0 to 48.0 %), camera/far-y-1000000 (15.5 to 20.9), effects/smoke-opacity-0.5 (38.6 to 43.9)
  and characters/fuzz-25 (5.3 to 7.8).
- **5 scenes stop matching:**

| Scene | Wrong pixels in the worst tile, of those allowed | What moved it |
|---|---|---|
| banding/fuzz-03 | 47 of 16, in 15 of its 60 tiles | how the sun's light passes through the light grid; each pixel is off by at most 2 levels of 255 |
| decals/fuzz-02, decals/fuzz-19 | 23 of 16, in one tile | the edge of the sun's shadow on the floor, from the new sizes and blur of the shadow maps; the picture as a whole is closer (4.65 to 4.55 %, 5.15 to 4.99 %) |
| color/fuzz-32 | 17 of 16, in one tile | the same (1.29 to 1.11 %) |
| composite/room-outside-night | 397 of 388.3, in one tile | the edges of the room under its lamp, from the lamps' new shadow maps |

  The last four were traced by drawing them with the builds before and after, and by where the pixels changed; they aren't traced to one commit.
- **Nine that weren't measured differ now:** eight effects scenes and sky/clouds-0.6-0.7-clock-17.8. r-object used to fit wherever their recordings agree with
  each other, and no longer does. In effects/forcefield-shield-visible and avatars/R15-acc-back-plate it is the other way round.

## 2026-12-24: 249 more scenes that waited for proven textures are scored

648 match, 2,590 differ, 719 not measured → 658 match, 2,829 differ, 470 not measured. The share goes from 16.38 % to 16.63 % (658 of 3,957).
It is the same r-object (45d763ea), and the rules and limits are the same. 10 of the 249 match and 239 differ. No other scene moves.

- **By group:** tricks 82 (6 match), ambient 76, not-emulated 23, technology 18, cross 16 (3), sorting 9, avatars 9, pairs 6, material-variants 5,
  lighting-style 3, color 1 and edges 1 (1).
- **The ten that match:** tricks/caster-hidden-decal-bottom, caster-hidden-texture-bottom, caster-hidden-texture-t-0.9, spot-brightness--5-night,
  decal-plate-t-1-from-front and decal-plate-t-1-from-back, cross/neon-inside-glass-ball, neon-behind-glass-bloom and particle-in-front-of-glass, and
  edges/zoo-333x187.
- **How far the others are.** 94 of the 249 miss on 1 % of the pixels or less. The furthest are the terrain scenes of not-emulated (54 to 79 %) and
  ambient/ColorShift_Top-1-0-0 and -0.2-0.4-1 (60 %).
- **What was missing.** Their older recordings don't show that the textures were loaded. All 249 have two new takes from separate sessions: 131 from the
  recorder, and 118 from Studio's Edit mode, which has Plastic's textures. In 13 scenes the older take did lack a texture: ambient/fuzz-28 to -39 and
  not-emulated/terrain-Cobblestone. 65 scenes had been asked for a Plastic texture they don't draw, as the recorder had counted an empty Terrain as a
  Plastic part.
- **Still not measured:** not-emulated/water-deep, water-shallow-over-rock and water-from-below have new takes too, but the water moves, so the takes differ
  from each other on most pixels.
- **Drawn again.** 244 pictures on the same r-object, at the size of their new recordings.

## 2026-12-24: drawn again on r-object 45d763ea

488 match, 2,758 differ, 711 not measured → 648 match, 2,590 differ, 719 not measured. The share goes from 12.33 % to 16.38 % (648 of 3,957).
Every scene is drawn with r-object 45d763ea (was c446bbfb). The recordings, the rules and the limits are the same.

- **171 scenes start matching:** 35 in lights, 16 glass, 15 banding, 14 color, 11 animated-textures, 9 coplanar, 8 edges, 7 shadows, 7 beams, 6 particles,
  5 mesh-parts, 5 characters, 4 decals, 4 leaks, 3 post, 3 world-text, 2 each in shapes, neon, effects, pairs and tricks, and one each in
  materials-legacy, sorting, sky, gui, avatars, quality, grazing, composite and cross.
- **Closer on average.** Over the 3,232 scenes scored both times, the pixels past the floor fall from 5.27 % to 3.31 % on average. 1,649 scenes are better by
  a point or more and 35 are worse, 16 of them the room scenes of composite and lighting-style. The worst are composite/room-morning (by 6.3 points),
  tricks/head-mesh-texture-description (6.1) and grazing/texture-floor-circle-h1 (5.1).
- **11 scenes stop matching,** each by one to four of its 60 tiles:

| Scene | Wrong pixels in the worst tile, of those allowed | What moved it |
|---|---|---|
| sky/default-6.3, sky/sky-object-6.3 | 145 of 70 | surfaces mirror a little less sky at a low angle (16235ceb), for most of it |
| characters/R15-scale-0.2 | 51 of 16 | the daytime sun is a fraction of a percent brighter (cacd6be5) |
| characters/R6-scale-0.2 | 32 of 16 | the same |
| post/fuzz-01 | 25 of 16 | depth of field drawn as in Studio (0073fa21); each pixel is off by at most 2 levels of 255 |
| post/fuzz-32 | 17 of 16 | the same |
| edges/bar-grey-on-grey-30deg | 32 of 16 | the new ambient occlusion (74ac69de) |
| edges/fence-d10 | 30 of 16 | where occlusion starts on a face (3e4c1ae6) |
| edges/bar-white-on-black-1deg | 19 of 16 | the same |
| particles/fuzz-16 | 36 of 35.3 | 2,408 pixels moved by 1 level; it came with the 22 changes to light, shadow, occlusion and particles that landed together (7bd26b8e to 3e4c1ae6), not traced further |
| composite/shop-day | 3,635 of 3,535 | the same 22, not traced further; the recordings themselves differ on 55 % of this picture |

- **Eight more aren't measured.** In 12 scenes that differed, r-object now fits wherever the recordings agree with each other, and the rest of the picture is
  different in every recording: effects/smoke-opacity-1, smoke-rise--4, fire-in-fog and fuzz-15, explosions/age-6, animated-textures/beam-wrap-speed-1 and
  beam-grid-texture, mesh-parts/mesh-quad-Wood, mesh-sphere-Wood and mesh-sliver-Wood, and coplanar/order-equal-red-first and -blue-first. In 6 it
  is the other way round, and they differ now: effects/fire-size1-heat25, fire-color-black, fire-bloom-night, five-fires-row and
  forcefield-shield-visible, and crowds/fuzz-05. leaks/light-hair-above-floor and point-thin-pole-0.3 are right but for their stars, and their recordings
  show too few stars to judge.

## 2026-12-24: the last eight textured scenes that waited for a recording are scored

488 match, 2,750 differ, 719 not measured → 488 match, 2,758 differ, 711 not measured. The share stays 12.33 % (488 of 3,957). All eight differ, and no
other scene moves. It is the same r-object (c446bbfb), and the rules and limits are the same.

- **What was missing.** Only an ordinary Studio showed these scenes' textures loaded, so they were recorded in Studio's Edit mode, in separate sessions, with
  every texture proven.
- **CorrodedMetal, CorrodedMetal-ball-red, -low-sun, -night-pointlight and fuzz-26** are judged by the rule for textures that move, from 22 recordings each. 105 of
  Roblox's own 110 pictures pass it, and all 30 wrong ones are marked as different.
- **RoofShingles-ball-red, RoofShingles-low-sun and Leather-ball-red** hold still and are judged by their pixels.
- **Where the pattern lies.** On the three CorrodedMetal blocks the place is all that is wrong with the pattern, and CorrodedMetal-night-pointlight would match
  with the place put right. Counted again with these, and with Brick and WoodPlanks let go from the places Roblox keeps them in, that makes 94 of the 168 scenes
  whose textures move, and ten that would match. The entry for the 163 below says at least 85, and nine.
- **Drawn again.** Five scenes on the same r-object, at the size of their new recordings.

## 2026-12-24: 181 textured scenes that nobody had recorded are scored

428 match, 2,629 differ, 900 not measured → 488 match, 2,750 differ, 719 not measured. The share goes from 10.82 % to 12.33 % (488 of 3,957).
It is the same r-object (c446bbfb), and the rules are the same. 59 of the 181 match and 122 differ. No scene that matched before stops matching.

- **What was missing.** 171 had no recording whose log shows the textures loaded. The other 10 (tricks/caster-*) had been asked for proof of a texture they
  don't draw. All 181 have two new takes with every texture proven.
- **By group:** composite 56 (15 match), grazing 49 (28), color 44 (6), pairs 11 (0), tricks 10 (7), crowds 3 (2), edges 2 (0), banding 2 (1), and one
  each in meshes, lighting-style, quality and coplanar (0).
- **decals/fuzz-12 matches now.** It was scored as differing on older takes and has two new ones with its Metal proven.
- **A shorter wait.** In the new takes the client waits 300 frames between two pictures instead of 1,800. On 31 scenes recorded both ways, 29 agree to
  within 1 level in 255 on every pixel. The other two are grazing/far-Fabric-600 and decals/fuzz-12, whose texture lies differently in every session at either wait.
- **Drawn again.** 108 scenes on the same r-object, at the size of their new recordings.
- **Recorded but still not measured.** crowds/fuzz-05 and crowds/fuzz-10, whose takes differ on most pixels, and color/Marble-reflectance-0.1, whose takes
  disagree on how much detail the Marble has and which is recorded again.

## 2026-12-24: 163 textured scenes that Roblox draws differently every time are scored

428 match, 2,466 differ, 1,063 not measured → 428 match, 2,629 differ, 900 not measured. The share stays 10.82 % (428 of 3,957). 107 of the 163 are
in Materials (2022) and 56 in Materials (pre-2022). No other scene's verdict, reason or count of wrong pixels changed.

- **What was missing.** Roblox places these materials' textures anew every time a part is made, so two of its own pictures never agree, and the scenes waited
  for a rule that allows for that. README.md "Textures that move" has it, and `textures.py` works it out.
- **The rule.** The part's texture has to be the one on Roblox's Materials page, at Roblox's size and direction and in one of the places Roblox uses. How
  strongly it shows, its detail at three sizes and its brightness have to lie as close to Roblox's average as Roblox's own pictures do. The rest of
  the picture is judged by its pixels, as in any scene.
- **Where the limits come from.** 3,894 of Roblox's own pictures of 177 scenes, built anew for each picture in two sessions. The limits were set on 81 of
  the scenes and written down before r-object's pictures were scored. In the other 96 scenes 96.2 % of Roblox's own pictures pass.
- **It can fail.** 1,246 of 1,265 pictures with a flat, turned, wrongly sized or shifted texture are marked as different. The other 19 are on the
  red balls of Sand and Glacier, whose texture is too faint, so a match doesn't count there.
- **Results.** All 163 differ. In 150 the pattern doesn't fit Roblox's texture in any of the places Roblox uses. In at least 85 of those the place is all that
  is wrong with the pattern: r-object picks it by a rule of its own. In 54 a part is too bright or too dark, and in 139 the picture round the textured
  parts is off as well. Nine would match with the place alone put right: Cobblestone, Concrete, Granite, Ice, Marble, Rock, Sand, Slate and Wood, each with
  its -night-pointlight.
- **Night skies.** Stars aren't looked for on textured parts any more, where bright flecks had passed for some. materials-legacy/colored-black and
  materials-legacy/fuzz-05 are daylight scenes and leave the list, which holds 421 scenes now. 19 of the 163 are night scenes and differ there too. The 68 matches are the
  same.
- **Drawn again.** 107 of the 163 on the same r-object, c446bbfb, at the view the new recordings have.
- **Still waiting.** 7 textured scenes wait for Studio's recordings: the four of CorrodedMetal and fuzz-26 in Materials (2022), RoofShingles-ball-red and
  RoofShingles-low-sun.

## 2026-12-24: 175 scenes that waited for recordings with proven textures are scored

405 match, 2,314 differ, 1,238 not measured → 428 match, 2,466 differ, 1,063 not measured. The share goes from 10.24 % to 10.82 % (428 of 3,957).
No picture of r-object's was changed by this: it is the same r-object (c446bbfb), and the rules are the same. Only which recordings count has changed.
23 of the 175 match and 152 differ. No scene that matched before stops matching.

- **152 had both recordings since 12-21.** Their second takes came in after the list of takes with proven textures was last made, and the list was not
  made again until now.
- **17 waited for a texture they don't draw** (tricks/caster-*). The recorder had counted the empty terrain every place has as a Plastic part, so
  their first takes asked for proof of a texture that isn't there. They have two new takes.
- **1 draws Glass** (gui/surfacegui-on-glass) and has two new takes that show it loaded, with Roblox's top bar in the picture.
- **5 are lit scenes under Soft lighting** (lighting-style/shiny-*), recorded on 12-23.

18 of the 175 were drawn again, by the same r-object, at the size of their new recordings.

## 2026-12-23: a scene whose recordings can't judge it isn't measured

405 match, 2,470 differ, 1,082 not measured → 405 match, 2,314 differ, 1,238 not measured. The share is 10.24 % before and after (405 of 3,957):
the same 405 scenes match, no picture was drawn again, and no scene's count of wrong pixels changed. This is a change of labels only.

The share counts every scene, as the page does. The entry below gives 10.84 %, which leaves out the 222 scenes that were set apart.

156 scenes were listed as differing although their own reason said the recordings can't show it:

- **91 whose recordings may lack a texture**: 83 in tricks, two each in surfaces, decals and lighting-style, materials/Leather-ball-red and edges/zoo-333x187.
  They wait for recordings whose log shows the textures loaded.
- **65 whose recordings differ from each other on most pixels**, for a reason other than where a texture is placed: 39 in effects, 17 in explosions,
  7 in animated-textures and 2 in sky. Particles, explosions and clouds are drawn anew every time, so comparing pixels can't decide these. Seven of the
  65 had been marked for drawing more or less fine detail than the recordings (effects/sparkles-from-above, forcefield-shield-visible and
  forcefield-shield-in-model, explosions/age-18, age-24, exposure-minus-2-age-9 and quality-10-age-9). That was seen only in the pixels that vary, so
  it doesn't count as a miss any more.
- **48 more of that second kind still differ**, because r-object also misses where the recordings agree with each other: 19 in effects, 7 in explosions,
  6 in animated-textures, 4 in materials, 3 each in mesh-parts, sky and avatars, 2 in coplanar and 1 in surfaces.

Until now a miss with unproven textures stayed a miss, so that leaving it out couldn't raise the share. A scene that isn't measured counts in the total
now, so that reason is gone. A match whose textures aren't proven was never counted, and still isn't. 20 scenes that matched that way were set apart and are
listed with the other unproven textures now (19 in tricks and sky/horizon).

Under Night skies 5 scenes that differed aren't measured: effects/fire-bloom-night, smoke-night-lamp and sparkles-night, explosions/night-age-6 and
night-age-18. Its 68 matches are the same.

## 2026-12-23: a night scene has one verdict, on a newer r-object, and 31 more scenes are scored

Scenes: 382 match, 2,464 differ, 887 wait → 405 match, 2,470 differ, 860 wait. 222 scenes are set apart, down from 224. The share goes from
10.23 % to 10.84 % (405 of 3,735). Three things changed, and each is counted apart from the others:

| | match | differ | wait | set apart |
|---|---|---|---|---|
| before | 382 | 2,464 | 887 | 224 |
| drawn with the newer r-object | 419 | 2,427 | 887 | 224 |
| more scenes with usable takes | 419 | 2,458 | 860 | 220 |
| one verdict for a night scene | 405 | 2,470 | 860 | 222 |

- **A newer r-object.** Every scene is drawn with r-object c446bbfb (was e3455a0f). On the same takes and by the same rules 37 more match and none
  stops: lights/point-brightness-0.1, lights/point-color-1-0-0, -0-1-0.5 and -1-0.8-0.4, lights/surface-shadows-False, lights/spot-angle-0, -10 and -120,
  lights/surface-angle-0, -45 and -90, lights/spot-face-Back, -Right, -Top and -Bottom, lights/surface-face-Top, post/fuzz-08, -10, -14, -32 and -39,
  beams/fuzz-00, -12, -22, -26 and -28, animated-textures/beam-wrap-speed-1.7, beam-stretch-speed-0.5, beam-wrap-slowed-speed-1 and beam-curved,
  leaks/leak-spot-wall-0.05, leak-spot-wall-1, seam-corner-point and seam-corner-gap-0.02, highlight/adorn-sphere-front and adorn-line-4-far, and
  edges/zoo-q17. Over the 2,846 scenes scored both times, the pixels past the floor fall from 5.15 % to 5.03 % on average: 38 scenes are better by a point
  or more, and 5 are worse (post/fuzz-23, post/fuzz-33, post/bloom-0.5-56-0.5, tricks/glass-before-neon-t-0 and -t-0.5).
- **More scenes are scored.** 31 scenes have takes now that can judge them, and all 31 differ. 27 waited for takes with checked textures: 9 in
  sorting, 11 in technology (ShadowMap-*) and 7 in lighting-style (shiny-*). Four were set apart: shadows/Cylinder-floating-0 and -1, where
  Studio's current takes agree with the simulator's, and animated-textures/flipbook-Grid2x2-OneShot and flipbook-Grid8x8-Loop.
- **One verdict for a night scene: a change of scoring.** The page listed 371 night scenes twice, and 73 of them had one result under Scenes and another
  under Night skies. Now a scene's ordinary pixels and its stars both have to pass, and both lists show that one result. On one and the same drawing this
  takes Scenes from 419 matches to 405. No scene starts matching by it.
  - Three differ by their stars: sky/default-17.9 and sky/sky-object-17.9 (too many to the left) and crowds/lights-16 (too few bright ones).
  - Nine differ by their ordinary pixels: lights/spot-angle-180, lights/surface-face-Top, sky/moon-size-1, sky/fuzz-15, sky/fuzz-17,
    particles/lightemission-0.5-lightinfluence-0.5, particles/lightemission-1-lightinfluence-0, particles/fuzz-00 and crowds/lights-256. The recordings'
    stars moved between takes, and the old rule allowed r-object that many more wrong pixels anywhere in the tile.
  - Two are set apart, leaks/leak-closed-box and leaks/leak-light-in-solid. Their takes show 13 to 31 stars, too few to tell a wrong sky from chance.
- **One rule for stars: a change of scoring.** Two rules decided the stars before, one for scenes whose two takes happened to agree and one for the
  rest. One rule replaces both. Its limits come from half of Roblox's recording sessions and were fixed before the other half was looked at, where
  168 of 175 recordings pass (96.0 %). Eight wrong skies all fail it. On this drawing Night skies goes from 33 matches to 68:
  - 37 start matching: beams/lightemission-0-lightinfluence-0, -0-lightinfluence-1, -1-lightinfluence-0 and -1-lightinfluence-1, neon/cyan-far, dim-far,
    red-far and white-far, banding/near-black-neon-night, lights/point-brightness-0.1, point-color-0-1-0.5, point-color-1-0-0, point-inside-part,
    point-range-8, -16 and -60, point-shadows-False, spot-face-Back, -Bottom, -Right and -Top, and surface-angle-45, particles/fuzz-06, -09, -11,
    -16 and -21, particles/lightemission-0.5-lightinfluence-0 and -1-lightinfluence-0.5, sky/default-0, -5.8 and -21, sky/sky-object-0, -5.8 and -21,
    and sky/stars-500 and -5000. All 37 match under Scenes by the old rule and by the new one, so they add nothing to its count.
  - Two stop: sky/default-17.9 and sky/sky-object-17.9.
- **The list of night scenes** holds 423, up from 371. The 52 new ones had been scored under Scenes only.
- **Scenes whose recordings differ on most pixels.** They count as differing, as before, because nothing can show that they match. Their reason now
  says so when r-object also misses where the recordings agree, or draws more or less fine detail than any of them: 55 of the 113.

## 2026-12-23: 12 textured scenes whose texture holds still are scored

Scenes: 382 match, 2,452 differ, 887 wait → 382 match, 2,464 differ, 887 wait. 224 scenes are set apart, down from 236. The share goes from
10.27 % to 10.23 % (382 of 3,733), because the 12 count now.

- **What was wrong.** All 182 textured scenes waited for a rule about where Roblox places a texture, which moves from take to take. In 14 of them it
  doesn't move: Studio's two takes, from separate sessions, differ on 0.07 % of the pixels or less. The next scene is at 2.6 %. They had been listed as
  moving because one of the simulator's two takes was captured before its textures had loaded.
- **The rule.** None of its own. A scene whose two Studio takes differ on at most 0.1 % of the pixels is judged by the scene rule every other scene
  has, against those takes. This was written down before r-object's pictures of them were looked at.
- **Loaded textures.** For 12 of the 14, a take from a third session equals Studio's, so the textures had loaded in all three. The other two,
  materials/RoofShingles-ball-red and materials/RoofShingles-low-sun, wait for a take that shows it.
- **Results.** All 12 differ: WoodPlanks, ClayRoofTiles and Leather with their -ball-red, WoodPlanks-low-sun, ClayRoofTiles-low-sun,
  CeramicTiles-ball-red, CeramicTiles-low-sun, RoofShingles and Rubber-low-sun. On blocks the pattern has the right place, size, direction and strength;
  what is left is 1 to 3 levels of fine grain over the whole face. On balls the pattern also sits up to 0.03 studs off and blends across the
  seams, where Roblox changes sharply from one side of the ball to the next.

## 2026-12-23: drawn again on r-object e3455a0f, and scenes that waited without need are scored

Scenes: 261 match, 2,404 differ, 800 wait → 382 match, 2,452 differ, 887 wait. The share rises from 7.53 % to 10.27 % (382 of 3,721). 236
scenes are set apart, down from 362, and none waits for a second take, down from 60.

- **A newer r-object.** Every scene is drawn with r-object e3455a0f (was eedca84e). 119 scenes that differed match now, most of them in sky,
  banding and particles. Five stop matching: mesh-parts/mesh-sphere-Glass, coplanar/plate-above-0.001-far, coplanar/plate-sheet-0.001-far,
  edges/checker-d120 and banding/point-wall-r40-b2, each on one to three tiles. Over the 2,648 scenes scored both times, the pixels past the
  floor fall from 6.7 % to 4.6 % on average: 746 scenes are better by a point or more, 16 are worse (atmosphere/fuzz-00 by 23.5 points, pairs/row03 by 9.1).
- **Second takes.** The 60 scenes with fewer than two takes have both now: 3 match, 57 differ.
- **Transparency sorting.** The simulator agrees with Studio 0.751.0.7511587 on 39 of the 40 scenes recorded in both, above the 95 % a group needs
  (37 of 40 on the older Studio). The miss is sorting/fuzz-06, one level off in one tile. Of the 66 scenes, 3 match, 24 differ and 39
  wait for takes whose textures are checked.
- **Lighting style Soft.** These 72 waited for a recording of a running client. The simulator's takes are that: it runs the Studio client in
  play. 8 of them have two takes from it and two from Studio's Edit mode, and 14 of the 16 Edit takes match the simulator's by the scene rule.
  The other two are Edit's second takes of yard-Voxel and dusk-Voxel, which miss on the same patch of about 60 x 16 pixels; Edit's first takes
  of both agree with the simulator there. So the scenes no longer wait for another kind of recording: 49 differ and 23 wait for checked textures.
- **Shadows and sun.** shadows/Ball-floating-0, shadows/Ball-floating-1, shadows/Ball-low-sun and sun/clock-17.8 were set apart because an older
  Studio differed from the simulator; the current one agrees. sun/clock-18 differed only by its stars. All five differ.
- **Night sky.** 142 scenes were set apart because the two takes' stars disagree. Roblox places stars anew in every session, so more takes
  would not have settled it. Now the picture without its stars is judged first, and a scene that fails there differs. One that passes is
  held to how far the client's own star counts vary between sessions, from 726 of its takes, and only if a sky with no stars, twice the stars or one brightness
  for all of them would fail. 122 differ, 18 match and 2 have too few stars to decide. The scenes the older rule decided keep it.
- **New.** The 70 rendering-tricks scenes added on 12-21 are scored for the first time: 1 matches, 44 differ, 25 wait. 17 others in the group
  now draw what the client does, but its takes cannot show that their textures had loaded, so they are set apart until they are recorded again.

## 2026-12-21: drawn again on r-object eedca84e

Scenes: 252 match, 2,413 differ, 800 wait → 261 match, 2,404 differ, 800 wait. The share rises from 7.27 % to 7.53 % (261 of 3,465).

- **A newer r-object.** Every scene is drawn with r-object eedca84e; r-engine stays at 279a20ae4c. sky/fuzz-03, sky/fuzz-13,
  post/sunrays-0.25-1, post/sunrays-1-1 and post/fuzz-01, -03, -22, -24 and -36 start matching; none stops. Over the 2,660 scenes scored
  both times, the pixels past the floor fall from 8.1 % to 6.7 % on average: 118 scenes are better by a point or more, 2 are worse
  (sky/fuzz-16 by 3.2 points, sun/clock-19-sky by 1.1).
- **What got better.** Lighting.Technology Compatibility, now drawn with the default tone curve as the Voxel place it migrates to: the
  12 technology/Compatibility-* scenes fall from 88-100 % to 4.8-35.4 %, and lighting-style's Compatibility scenes from 91-100 % to
  9.4-68.7 % (yard 9.4 %, night 22.5 %, shiny 24-26 %, dusk 57.9 %, room 68.6 %). None matches yet. SunRays follow one law at every
  Spread, and the sky from dusk to dawn is as bright as the recordings.
- **Unchanged.** The clock-12 cloud scenes draw the same frames as before (sky/clouds-*-clock-12, sky/clouds-colored).

## 2026-12-21: drawn again on r-object 20ef0dab and r-engine 279a20ae4c, with the rendering-tricks group

Scenes: 248 match, 2,299 differ, 798 wait → 252 match, 2,413 differ, 800 wait. The share falls from 7.41 % to 7.27 % (252 of 3,465): the
118 rendering-tricks scenes scored for the first time all differ. Without them it rises to 7.50 % (252 of 3,347).

- **A newer r-object and r-engine.** Every scene is drawn with r-object 20ef0dab and r-engine 279a20ae4c (was 09eafd92). sky/skybox-with-atmosphere,
  post/fuzz-16, effects/fire-size1-heat9, effects/fuzz-01, banding/point-wall-r40-b2 and banding/sky-horizon-atmosphere-clock17 start
  matching; mesh-parts/mesh-quad-Glass and edges/bar-grey-on-grey-84deg stop. Over the 2,542 scenes scored both times, the pixels past the
  floor rise from 7.8 % to 8.3 % on average: 186 scenes are better by a point or more, 146 are worse.
- **What got better.** BlurEffect drawn by its recorded rule (post/fuzz-13 and post/blur-56 fall by over 90 points), banding under fog
  and haze, and the CSG unions and subtractions with r-engine's facets for balls and cylinders (mesh-parts/csg-subtract-smoothing-* 17.5 % →
  16.1 %, csg-union-smoothing-* 15.5 % → 14.6 %).
- **What got worse.** Floors under a low sun, by up to 89 points (shadows/*-low-sun, pairs/row08 and row42, pairs/single-light-dusk,
  materials/*-low-sun, sun/clock-6.25). r-object 2c8d84f06 took out a dawn and dusk reflection rule until it is measured anew, and its
  own message gives this cost. Drawing the shadows group with the older r-engine gives the same floors, so the change is r-object's.
- **The rendering-tricks group (tricks).** 122 new scenes, recorded with the board's own recorder and settings in the OBJ-TRICKS lane's
  sessions. 118 differ, most of them narrowly: 42 by under 1 % of their pixels, the median by 1.8 %, the furthest by 18.3 %. Many differ by
  1 or 2 levels where the client's two takes are identical (tricks/caster-t-*). 2 wait for takes with their textures shown loaded, and 2
  are set apart.

## 2026-12-21: drawn again on r-object 9c5adc32

Scenes: 246 match, 2,301 differ, 798 wait → 248 match, 2,299 differ, 798 wait. The share rises from 7.35 % to 7.41 % (248 of 3,345).

- **A newer r-object.** Every scene is drawn with r-object 9c5adc32. materials/Granite-floor-grazing, Metal-floor-grazing and fuzz-03
  start matching; mesh-parts/mesh-sphere-Metal stops. Over the 2,547 scenes scored both times, the pixels past the floor fall from
  7.9 % to 7.8 % on average: 61 scenes are better by a point or more, 10 are worse.
- **What got better.** Rooms lit through a roof edge under Future (lighting-style/room-Future-*: 66 % → 29 %), the CSG intersections
  with a SmoothingAngle (30.1 % → 6.9 %), low suns on smooth floors and Metal seen low (34.8 % → 8.6 %).
- **What got worse.** Some grazing floors, by up to 7.5 points (materials/WoodPlanks-floor-grazing 34.3 % → 41.8 %).
- **CSG in Edit mode.** The nine mesh-parts/csg-*-smoothing scenes write SmoothingAngle, which only Studio's Edit mode allows, where
  their takes were recorded. r-object draws them with `--mode edit` now; before, the write stopped their scripts.
- **Two more Studio takes with their textures shown loaded.** materials/fuzz-05 still matches, now without a mark;
  lighting-style/shiny-Compatibility-Realistic-speed still differs.
## 2026-12-20: Studio takes that record their textures loaded need no flatness check

Scenes: 239 match, 2,231 differ, 869 wait → 246 match, 2,301 differ, 798 wait. The share rises from 7.2 % to 7.4 % (246 of 3,345).
r-object is the same commit as before (6a9d6486); only the recordings and one rule changed.

- **New Studio takes.** 201 of the 206 scenes scored against Studio Edit's older takes were recorded again. Each new take's `.json`
  says every texture its scene draws had loaded (`materials_unverified` empty). None of the older takes turns out flatter than its new
  one, and scenes whose textures the client places anew in every session vary between the new takes as much as between the old ones.
  The other 5 keep their older takes until Foil loads for them.
- **Such takes need no flatness check.** The check compares a scene's takes with r-object's untextured render, because older takes
  could not show that their textures had loaded. When both takes' own records show it, the scene is scored as it stands and carries no
  "texture load unverified" mark. A scene with a MaterialVariant still waits, as its own images are not covered.
- **What moved.** 6 scenes listed apart now match (materials/fuzz-09, fuzz-30, mesh-parts/mesh-tetra-Wood, mesh-quad-Metal,
  mesh-sphere-Glass, mesh-sphere-Metal). On the new takes materials/Pavement-floor-grazing and mesh-parts/mesh-quad-Glass start matching,
  and materials/Slate-floor-grazing and Ice-floor-grazing stop. Of the 49 Studio matches, 46 were marked unverified; now 56 match and 2 are still marked (materials/fuzz-05 and fuzz-11, among the 5).
- **More avatars and characters.** 62 of them got their second Studio take after the last drawing: characters/fuzz-31 matches, 61 differ.
- **Clouds.** 9 sky/clouds scenes waited for checked textures because they name Terrain, which only holds their Clouds. They draw no
  texture pack, so they are scored now: all 9 differ.
- **Grazing floors.** Studio and the recorder agree on the 28 grazing material floors (25 byte for byte); the recorder's takes stay.
## 2026-12-20: drawn again on r-object 6a9d6486, with new recordings of GUI scenes and figures

Scenes: 221 match, 2,107 differ, 1,012 wait → 239 match, 2,231 differ, 869 wait. The share rises from 6.6 % to 7.2 % (239 of 3,339).

- **A newer r-object.** Every scene is drawn with r-object 6a9d6486, r-engine 09eafd92 and r-interface 48d89578. 15 scenes start matching
  and 2 stop (materials/Granite-floor-grazing, banding/point-wall-r40-b2). Over the 2,044 scenes scored both times against the same
  client, the pixels past the floor fall from 9.4 % to 8.1 % on average: 371 scenes are better by a point or more, 30 are worse.
- **What got worse.** Mostly midnight walls lit by the sky alone, with the exposure raised (banding/dark-exposure3: 41 % → 91 %): they
  are now 1-3 levels too red. Of the 232 midnight scenes, 165 are better and 18 worse. Some grazing material floors are darker than before.
- **Avatars and characters.** 138 scenes leave the waiting list: they have two takes from an ordinary Studio, with every texture
  confirmed loaded. 3 match. Studio's Edit mode draws no names or Humanoid health displays, so scenes showing those still wait.
- **First scenes with checked textures.** 5 scenes have two takes whose own logs show their textures loaded: 2 match, 3 differ.
- **GUI scenes.** 283 are scored against new takes with Roblox's own top bar in the picture, and its player list and chat off, as r-object
  draws them. None matches yet.
- **Set apart.** mesh-parts/mesh-sphere-Metal would match now, but its takes' texture cannot be confirmed.

## 2026-12-20: materials set in a scene's own script count for the texture check

Scenes: 221 match, 2,312 differ, 806 wait → 221 match, 2,107 differ, 1,012 wait. The share stays at 6.6 % (221 of 3,340).

- **The rule missed them.** It read a case's settings, but not its scene script. Avatars, characters and name tags build their figures
  from Plastic parts there, and Plastic's texture has never been confirmed loaded in a recorder's take.
- **What moved.** 205 misses and one scene without two takes now wait. No match was affected, and each miss keeps its old result on its
  row. They need takes from an ordinary Studio, as the recorder cannot load Plastic.

## 2026-12-20: pre-2022 materials wait for checked textures too

Scenes: 240 match, 2,335 differ, 740 wait → 221 match, 2,312 differ, 806 wait. The share falls from 7.2 % to 6.6 % (221 of 3,339)
because more scenes wait for a texture check; r-object draws them as it did before.

- **The rule covers every downloaded texture.** Pre-2022 textures load late as well: in two whole sessions Grass, Slate and Cobblestone
  never showed theirs. Their files are not listed yet, so no take's log can show them loaded.
- **What moved.** 66 scenes wait: 19 matches, 24 misses, and 23 that were listed apart or not recorded twice. Each of the 43 that were
  scored keeps its old result on its row, and 29 of those rows say that the older takes passed the older two-take texture test.
- **One new score.** edges/zoo-333x187 has its second take, and differs.

## 2026-12-20: scenes with texture packs count only from checked takes

Scenes: 252 match, 2,520 differ → 240 match, 2,335 differ, 740 wait for checked textures. The waiting scenes count as not matching, so
the share falls from 9.1 % to 7.2 % (240 of 3,315). Listed apart: 993 → 450.

- **The rule.** A scene that draws a 2022 texture pack is scored from the recorder's takes only when each take's own log shows the pack
  loaded. Otherwise it is "not recorded with checked textures". Takes from an ordinary Studio count as before. So do the
  pre-2022 materials for now: their textures load late too, but their files are not listed yet, so no log can show them loaded.
- **What moved.** The 740 were 12 matches, 185 misses and 543 scenes listed apart. No take in the board has a checked pack yet; the
  recordings that do are queued, and each scene is scored again as its two checked takes arrive. No other verdict changed.
- **Night skies.** The same rule holds in that column: 45 of its scenes wait.

## 2026-12-20: decals' shine by material, and scenes whose script stopped say so

Scenes: 252 of 2,770 → 252 of 2,772 (9.1 %; listed apart: 995 → 993).

- **Decal shine scored.** The two decal-shine scenes (issue #51: one black decal on plates of six materials, seen from the sun's mirror
  angle and from its side) have two Studio Edit takes each, and both differ: 13 % and 11 % of pixels past the floor. In Studio a
  decal shines by the material under it; r-object gives all six nearly the same shine.
- **A stopped script is named.** The nine mesh-parts CSG scenes with a SmoothingAngle are drawn half-built: r-object runs their script as a
  play session, which refuses that write, and the script stops. Their misses now say so instead of reading as a plain picture difference.

## 2026-12-19: scored on r-object a3b0a1d7, every scene drawn again

Scenes: 215 of 2,771 → 252 of 2,770 (7.8 % → 9.1 %; listed apart: 994 → 995).

- **A newer r-object and r-engine.** Every scene is drawn again with r-object a3b0a1d7 instead of 9fb7debb, and its script run by
  r-engine 781f61be instead of ee6887f9: 38 more scenes match and one stops (edges/decal-alpha-edge-d5, at most 2/255 past the floor).
  Over the 2,767 scenes scored both times, the mean share of pixels past the floor goes from 11.5 % to 9.9 %; 521 scenes come
  at least a point closer and 67 move at least a point away, banding (12) and particles (11) most often. The two largest of those are
  ForceField scenes: materials/ForceField-floor-grazing (2 % to 42 %, at most 4/255 past) and crowds/forcefield-layers-8 (17 % to 35 %).
- **Unions placed and shaded as Roblox does.** The two usepartcolor unions go from 25 % and 26 % of pixels past the floor to 9 % and
  10 %, and the intersections from 16 % and 14 % to 9 % and 5 %. The smoothing-angle scenes hardly move (15-30 %).
- **Studio-only materials follow the recorder's library.** The list is read from it at every publish: Carpet joins, CorrodedMetal leaves.
- **No verdict without a texture check.** 4 scenes that would now match are listed apart, since no untextured render of them can be drawn
  to check their textures against (3 mesh parts whose script sets the material, and a terrain close-up).
- **New takes.** 8 material-variants scenes got their second take: 3 differ, 4 wait for Studio takes of Brick, and one is listed
  apart as its takes disagree.

## 2026-12-19: scenes in materials the recorder cannot load are scored against Studio only

Scenes: 223 of 3,122 → 215 of 2,771 (7.1 % → 7.8 %; listed apart: 643 → 994).

- **Studio takes only.** The recorder's online pack check found nine materials whose texture packs do not load in its sessions
  (Basalt, Brick, Cardboard, CeramicTiles, ClayRoofTiles, Cobblestone, Concrete, Glass, Plastic; CorrodedMetal too), so its takes
  cannot show them as Roblox does. A scene drawing one is now scored against Studio takes only: 352 scored against the recorder are
  listed apart until they have them (8 had matched, 344 differed; 166 draw Plastic, 162 Glass). The 293 already scored against Studio
  Edit keep their verdicts.
- **New takes.** 2 scenes got their second take: one differs, marked reference texture load unverified; one is listed apart as its
  takes disagree.

## 2026-12-19: CSG scenes drawn once GeometryService has built them

Scenes: 223 of 3,122, unchanged (listed apart: 643; a MaterialVariant scene got its second take and is listed apart).

- **CSG drawn at the kept moment.** GeometryService's union, intersection and subtraction yield, so r-object drew the 15
  mesh-parts CSG scenes at the moment their script ran: the two source parts, not the result. Like the emitter scenes, a case
  that builds one is now drawn at the moment the client's take is kept (not part of its key, so its takes stand). None match
  yet: intersections and subtractions come closer (31 % → 14-17 % of pixels past the floor), while the two unions show
  r-engine's own union mesh (a smaller, faceted ball) and move from 9 % and 24 % to 25 % and 26 %; the source parts had
  looked closer than the union r-engine builds.

## 2026-12-19: misses in materials the recorder does not map yet read "texture pending"

Scenes: 223 of 3,119 → 223 of 3,122 (7.1 %; listed apart: 646 → 643).

- **Texture pending.** The recorder's map of material texture files holds 36 materials now (the newer eight among them); a
  scene that draws one it does not hold yet (Wood, Slate, Asphalt, CorrodedMetal, Water) is scored as before, but its miss
  reads "texture pending": it stays in the count, and the page says how many there are (66: 49 Wood, 10 Asphalt, 6 Water,
  3 Slate), since the reference may be the one at fault. The list follows the recorder's map at every publish, so it shrinks
  as the map grows. Without these and the reference texture load unverified misses, 223 of 2,590 match (8.6 %).
- **New takes.** 7 MaterialVariant scenes got their second take: 4 are listed apart as their takes disagree (one drawn
  before the variant's image loaded), 3 are misses marked as unverified.

## 2026-12-19: the texture load mark comes from each take's own check

Scenes: 224 of 3,121 → 223 of 3,119 (7.2 %; listed apart: 644 → 646). Misses marked reference texture load unverified:
431 → 516; without them, 223 of 2,603 (8.6 %).

- **One rule for the mark.** The interim list (the recorder's coverage list plus the board's own match) gives way to the
  recorder's per-take rule: a material a scene declares stays unverified unless every one of its pack's files was in that
  take's own successful check, so a take with no such check verifies nothing. 1,245 scenes are marked, up from 1,038: Metal,
  Glass and Foil scenes whose takes were never checked join, and ForceField, which has no pack, leaves. sky/horizon, newly
  marked and with no untextured render to clear, no longer matches.
- **MaterialVariant scenes may not match.** No check covers a variant's own images yet, so none of the 64 variant scenes may
  match until one does (a match is listed apart, a miss stays a miss, marked); 7 have a verdict today, all misses. Terrain
  scenes are marked too (49).
- **New takes.** 2 misses whose takes disagree are listed apart, and 2 variant scenes got their second take.

## 2026-12-19: a match counts only when its takes clear an untextured render of the scene

Scenes: 240 of 3,144 → 224 of 3,121 (7.6 % → 7.2 %; listed apart: 607 → 644). 431 of the misses are scored against takes
whose textures may not have loaded: without them, 224 of 2,690 (8.3 %). The first count is the page's headline. Each change
below; a scene is counted under the first that applies, in this order:

- **Texture load marked from the recorder's coverage list (interim).** A scene is marked texture load unverified when the sim
  lane's coverage list says it declares a 2022 material the recorder's asset check skipped, or uses a MaterialVariant or
  terrain (920), or when the board finds a legacy textured material the list does not report (118): 1,038 scenes, up from 494.
  This is interim: it gives way to the recorder's own per-take record of what its check verified once that lands.
- **A match must clear an untextured render.** Two takes can agree by both having been taken before their textures loaded. A
  scene that places textures or is marked may match only when the lower take shows at least 1.5 times the fine detail of
  r-object's render of the same scene with every mapped material made SmoothPlastic, measured where that render and r-object's
  textured one differ (where the textures are). A match that does not is listed apart, "texture load unverified": 13 below the
  floor, and 3 whose textures cover under a 32 x 32 patch.
- **Misses stay misses.** The floor cannot tell loaded takes from flat ones well enough to take a miss out of the count: on
  the 88 scenes whose takes disagree, it caught 56 of the takes taken before loading, and it fails some takes that plainly
  show their texture. So a miss that does not clear it stays a miss, marked "reference texture load unverified": 293 below the
  floor, 66 with too little texture to check, 72 whose untextured render cannot be drawn (materials a script sets, terrain,
  avatars).
- **Marked scenes' takes compared on detail.** 7 marked scenes whose takes disagree on fine detail are listed apart: direct
  evidence their reference is unstable.
- **14 scenes added, not yet recorded:** 12 flipbooks emitted from an Attachment, which places their particles alike in every
  session, and 2 that show one black decal on plates of six materials, seen from the sun's mirror angle and
  from its side, for a decal's shine ignoring its part's material (issue #51).

Of the 74 marked matches before, 63 still match; 82 of the 224 matches are marked under the wider list.

## 2026-12-19: takes recorded before their textures loaded set apart; the window fit for texture placement only

Scenes: 305 of 3,180 → 240 of 3,144 (listed apart: 571 → 607). Each change below; a scene is counted under the first that
applies, in this order:

- **Takes that disagree on texture detail set apart.** The recorder waited for the textures of Metal, Glass and Foil only, so a
  take of a scene in another textured material could be recorded before they loaded: sharp in one take, flat in the other. A
  textured scene's takes are now compared on fine detail (the spread of the frame minus a 2 px blur); 91 scenes whose highest
  is more than 1.25 times their lowest are listed apart and recorded again: 50 that matched, 36 that differed, 5 newly
  recorded. In 38 of them one take shows under a third of the other's detail (grazing/far-Pavement-80: 10.23 against 0.18;
  every disagreeing material variant has one take at 1.48, plain Plastic's), so a match against such a pair took the flat take into the floor
  and proved little. A textured scene with one take reads "one take, load not confirmed".
- **R15 clothing set apart.** The client's two takes of 29 R15 avatars disagree on their clothing (likely one taken before it was
  composited): listed apart until two takes agree. 2 had matched.
- **The window fit judges texture placement only.** A scene whose takes differ on more than 5 % of the pixels is judged window by
  window, at any shift, because the client places a textured material anew in each session. A spot check of the 117 scenes it
  decided found 98 placing textures and 19 with other causes (14 moving, 3 offset as a whole, 2 avatars). Only scenes whose own
  parts use a textured material (not Glass) or a MaterialVariant with its own texture map are fitted now; the others count as
  not matching until they can be scored strictly: 16 animated-texture scenes that matched now differ.
- **A detail check on the fit.** A flat window fits a flat patch anywhere, so r-object's fine detail where the takes vary must lie
  within 0.5 times the takes' lowest and 1.5 times their highest. The bounds were set after the spot check (they flag its misses)
  and are tested on the next recordings without retuning: 2 Grass scenes that matched now differ, as do 3 shiny Compatibility
  scenes scored for the first time.
- **Emitters drawn at the moment their take is kept.** r-object drew the moment the script built a scene, before Fire, Smoke,
  Sparkles or a ParticleEmitter had emitted anything (68 of 69 effects scenes drew no particle). A scene that builds an emitter
  is now drawn at its kept frame's time: 150 redrawn, 5 more match (three particle orientations, fire-far-60 and fire-far-200).
- **More scenes recorded.** 48 scenes got their second take (trusses among them), and 5 more vary for reasons other than texture
  placement (terrain and water, which r-object does not draw, and a material variant that overrides Plastic): all differ.
- **Every Compatibility-lit scene scored against Studio Edit.** The other 29 have their two Edit takes now: all differ.
- **ShadowMap scenes back apart.** The 12 Soft ShadowMap scenes of the technology group released provisionally go back apart:
  their highlights differ from Studio Edit's. Each had one take, so no count changes.
- **Three flipbooks set apart.** A flipbook emitted from a Part spawns its particles at random places in each session, so the 3
  such scenes are listed apart until they are emitted from an Attachment.
- **Texture load marked.** Scenes in 2022 textured materials other than Metal, Glass and Foil (494) carry "texture load
  unverified" on their verdict until the recorder waits for those textures too: 74 of the 240 matches.

## 2026-12-19: scored on r-object 9fb7debb, with more scenes judged and two drawing fixes

Scenes: 259 of 2,799 → 305 of 3,180 (listed apart: 952 → 571). Each change below, in that order:

- **A newer r-object.** The board is drawn with r-object 9fb7debb instead of 6e60dc52: one more scene matches
  (explosions/night-age-18) and none stops matching.
- **Sun and shadow scenes scored.** 175 of the 182 sun and shadow scenes set apart while the recorder's agreement with Studio was
  unsettled are scored: on the pixels where r-object is off, Studio is within 2/255 of the recorder on 99.98 % (sun) and 99.90 %
  (shadows) of them where the recorder's own takes agree. None of the 175 matches yet. 7 stay apart, each until it is recorded
  again on Studio's current build: four with a part floating 0-1 stud over the floor, a low sun, and two dusk skies.
- **Plastic scenes scored against Studio.** The recorder draws Plastic without its texture, so 203 Plastic scenes are scored
  against two takes of Roblox Studio 0.751.0.7511587 in Edit mode instead: 48 of the 106 materials scenes match, and all 97 surfaces scenes differ. Plastic scenes lit Soft or textured keep their own reasons.
- **Moving textures scored against the recorder.** The animated-texture scenes hold their motion after a number of frames, as
  r-object counts them at 60 frames a second. The recorder steps at about 60 (its two takes are identical), Studio's Edit mode at
  about 238 (its two takes 3-30 % apart), so the 61 scenes are scored against the recorder's takes, and a take whose client did not
  step at 55-65 frames a second is refused: 8 → 5 match. Studio's takes are kept as a record.
- **Compatibility-lit scenes scored against Studio.** The recorder drew a Compatibility-lit place with a warm sun pool that neither
  Studio's Edit mode nor its play client draws, so all 32 such scenes are scored against Studio Edit's two
  takes. 3 have them so far, and differ; the rest wait for theirs.
- **Soft scenes released by technology, provisionally.** The non-shiny Legacy, ShadowMap and Voxel scenes of the technology group
  (36) count against the recorder: a sample matched Studio Edit on all of them. Each has one take so far, so they wait for their
  second.
- **GUI drawn at the recording's scale.** r-object draws each scene's GUI at its takes' device scale (1.5) instead of 1, so a GUI or
  text sized in offsets is as large on both sides; the covered logo and glyph boxes move with it. No scene's verdict changed.
- **Clouds drawn.** A Clouds is never in a recording as an instance: its values play on the Clouds of the place r-object draws on.
  Scenes that build one are now drawn on a place that has one, so the 9 cloud scenes show their clouds (their colour is still off).
- **Top bar noted.** The recordings of 330 GUI, name-tag and world-text scenes ran without the client's core scripts, so they lack
  Roblox's own top bar, which r-object draws. Their misses say so, and they are being recorded again with the core scripts.

## 2026-12-18: texture-placement column withdrawn

The "texture placement, face rule" column is withdrawn. It judged textured scenes face by face because the recorder places
2022 material textures anew in every session, so no picture of them can match pixel by pixel. It was decided on two takes of
each scene. A sample recorded on four takes showed that 9 of the 13 scenes it passed on two takes could no longer be decided:
the recorder's own takes of a textured scene differ past the rule's frozen limits. So the column overstated.

Its 182 scenes are listed apart in Scenes: each waits for a texture-placement rule whose limits come from Roblox's own
take-to-take spread, and goes back into Scenes with whatever it scores once that rule is in. The withdrawn column's results are
kept in `board.json` as `retiredColumns`, with the date and reason, and are not shown on the parity page.

Scenes: 259 of 2,855 → 259 of 2,799 (listed apart: 896 → 952). Texture placement: 13 of 54 → withdrawn.

## 2026-12-18: scenes the recorder cannot draw scored against Studio

The 119 scenes the simulator cannot record (web and cloud cases, CreateVirtualInput input, EditableMesh smoothing, moving
textures) are scored against two takes of Roblox Studio 0.751.0.7511587 in Edit mode, recorded with our own automation tool,
under the same pixel rule (`board.py score --refs-from`). 8 match, 111 differ.

Scenes: 245 of 2,708 → 259 of 2,855 (listed apart: 1,043 → 896).

## 2026-12-18: board recorded again from an accepted source

The board's Roblox frames are recorded again with our own automation tool, two takes of each scene in separate sessions,
replacing frames from a capture setup r-object no longer accepts. Scenes the board cannot judge yet are listed apart, each with
its reason. Two rulings get columns of their own beside Scenes, never merged into its count: texture placement by the face rule,
and night skies by star statistics.

Scenes: none measured (3,750 listed apart) → 245 of 2,708. Texture placement: 13 of 54. Night sky: 2 of 192.
