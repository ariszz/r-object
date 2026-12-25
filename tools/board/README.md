# The scene board

Scenes built in code and drawn by r-object. They are written to break r-object: odd sizes and angles, every material and
lighting setting, the edges of what r-object draws, and a seeded fuzz set per group.

`board.json` is the comparison with Roblox that the parity page (`tools/parity-page/`) shows, made on the r-object commit
it names: `board.py score --write` holds r-object's frames to recorded Roblox frames (below) and writes it. Changes to how
the board is recorded and judged, with their scores before and after, are in `CHANGES.md`.

A scene changed since then no longer matches its pictures. `board.json` marks it `"status": "stale"` with the reason and
without pictures or scores, and the page lists it under Not measured until it is recorded again.

## The rule

A scene matches when r-object differs from the client no more than the client differs from itself.

- Each scene is recorded in two sessions ("takes"), the second running the scenes in reverse order, so anything one scene
  leaves behind for the next shows up as Roblox's own noise instead of hiding in both takes.
- A pixel's noise floor is the largest channel difference between the client's takes within 1 px of it
  (`FLOOR_REACH`), at least 1/255. A pixel of r-object's is past the floor when it is further than that from the nearest
  take.
- The frame is judged in 64 px tiles (`TILE`; the last row and column of them against the far edge), with two tests in
  each:
  - count: at most 3 pixels past the floor (`COUNT_K`) for each pixel whose takes differ by more than 1/255, counted
    over the 3 x 3 tiles around it and scaled to one tile, plus 16 (`COUNT_C`);
  - distance: r-object's mean distance to the nearest take at most 1.5 times the client's own (`DIST_K`; each take's mean
    distance to its nearest other take, the largest of them, and the largest of the 3 x 3 tiles around it), plus
    2/255 (`DIST_A`). A frame a little off everywhere can stay within the floor at most pixels; this test catches it.
- r-object matches when every tile passes both. A scene where the client varies widely is also judged by its windows' fit
  (below). The constants are explained under "Where the constants come from".
- A scene that differs is "near the floor" when under 0.1 % of its pixels are past the floor, or none is more than
  3/255 past it.
- The parity page shows a scene that differs as Close, in yellow, when the difference is hard to see (`isClose` in
  `page.mjs`): every tile passes the distance test, at least 99.9 % of the pixels are within 8/255 of the nearest take, and
  none is more than 32/255 past the floor. It is worked out from `board.json`, so no scene has to be scored again. A close
  scene isn't a match and never raises the share. A night scene whose stars miss their own checks is never close.

## The recorded frames

`score` compares r-object with frames recorded from Roblox, kept outside the repository: `BOARD_CACHE/client.json` (`id`,
`build`, `studio` and `source`, which board.json and the page repeat) and `BOARD_CACHE/refs/<id>/<scene key>/take-<n>.webp`
(lossless), each with a `.json` saying how it was taken. `source` is one of the sources the parity page accepts
(`page.mjs`). Studio's view cannot be made as small as most cases' frames, so a take may be the centre of a slightly larger
view, drawn with the wider field of view that puts the case's frame there; its `.json` says so (`view`, `centre_of_view`).
`render` then draws that same view with r-object and cuts its frame the same way, so whatever follows the view's size is
drawn for the same view on both sides. Takes cut from views of different sizes do not stand for one another. A frame whose last two pictures, 30 frames apart, differ on more than 0.1 % of their pixels is marked
unsettled and isn't measured. A recording session draws the same check scene at its start and after every 20 scenes; takes
between two check pictures that differ on more than 0.2 % of their pixels are rejected and recorded again. The check scene
clears everything a case's own reset clears, the camera's children and the board's FogColor included: a ColorCorrectionEffect
left on the camera, or a case's fog colour, otherwise changed it and rejected every take after that case.

### One build per comparison

Takes of a scene are compared only within one Roblox build, Studio's and the recorder's alike. The board's frames are
recorded by our own automation tool (a rendered Roblox client run by a script at identity 2, Studio 0.751.0.7511587,
its view at device scale 1.5 and render quality level 21), with Studio 0.751.0.7511587 in Edit mode for what that client cannot draw (EditableMesh and
SmoothingAngle at identity 2, moving textures) and to settle a difference between the two. The first 576 Studio takes are
0.751.630.7511057 and stay in their own folder: a scene that has only those counts as matching when the simulator agrees
with them, and never as missing because of them. A simulator take that differs from a Studio take of another build is
retaken in Studio on the simulator's build before it counts as a difference. The simulator's agreement with Studio is
measured with the board's own rule, the simulator's two takes setting the floor and Studio's take scored against them: a
take held to one take of the other recorder fails on every star field, which moves between any two takes.

What that client could not record on 2026-12-18 goes to Studio: Plastic's material grain (the client draws Plastic
flat whatever its Graphics Quality slider, with Use2022Materials on and the camera a few studs away; Studio Edit draws the
grain), so the surfaces and materials groups; parts made with EditableMesh or SmoothingAngle (not at identity 2); and moving
textures (no frame clock).

### Checked textures

A scene that draws a downloaded texture is scored from the recorder's takes only when each take's own log shows every texture the
scene draws loaded: a material's, 2022 or older and whether the case's settings or its scene script set it, its MaterialVariants' images and its terrain's (`score --checked-takes`: each such scene with the
takes that qualify, `CHECKED_TAKES`). Its other takes never score it, whichever materials the recorder can load by then, and
two kinds of take are never put together to make a pair. With fewer than two checked takes the scene is `unchecked`: the page
lists it under Not measured, in the total and not as a match, so it can't raise the
share. This is decided per scene. The files of the pre-2022 materials are not listed yet, so no take's log can show them loaded
and every scene that draws one waits. Where a waiting scene was scored before, board.json says what its older takes gave
(`score --unchecked-notes`, `older`), in no count. Takes from an ordinary Studio count as they are. A scene whose takes are checked skips the
untextured floor below, which only guesses at what their logs show.

### Takes recorded before their textures loaded

This is the older rule. It holds for a Studio take only when its own `.json` does not say that its textures were loaded
(`materials_unverified` missing): with an empty list in both takes the scene needs no floor and carries no mark.

The recorder's asset wait covered only some material packs (2026-12-19), so a take of a textured scene can be recorded
mid-load: the same scene sharp in one take and blurred or flat in the other (Concrete 7.04 against 3.18 at close range). Such
takes do not stand for the client. A scene whose own parts use a textured material (`places_textures`) has its takes' fine
detail compared first: the spread of each take's grey minus its 5 x 5 box blur (`fine_detail`). When the highest is more than
`TAKES_DETAIL_AGREE` (1.25) times the lowest, the scene isn't measured, "takes disagree", and is recorded again; with one take,
"one take, load not confirmed".

Two takes can also agree by both being flat. So agreeing takes count as loaded only when the lower shows at least
`TAKES_ABOVE_FLAT` (1.5) times the fine detail of r-object's untextured render of the same scene: `flat_case` makes every
part drawn with maps (any material but `FLAT_FREE`: SmoothPlastic, Neon, Glass, ForceField) SmoothPlastic and drops its
MaterialVariant, and `render` draws it beside the case as `<key>-flat.png`. Scenes marked texture load unverified
(`score --unverified`: the recorder's per-take rule, `unverifiedForTake`, over each scene's own takes) are gated the same way.
A scene that draws a MaterialVariant (`score --variants-unverified`, or a take's `material_variants_unverified`) isn't measured
until the recorder checks a variant's own images. The floor holds the takes to flatness, not to r-object's own textures. A scene
below it, or whose floor was not drawn, isn't measured either, "texture load unverified", whether r-object's picture agrees with
its takes or not. The same check gates a scene whose take's `.json` lists `materials_unverified` (materials with no verified
2022 pack, written by the recorder), even one whose textured material `places_textures` cannot see.

Above the floor a take can still lack one texture of several. For a scene marked texture load unverified a match then stands,
because r-object draws every texture and could not agree with such a take, but a miss may be the take's, so the scene isn't
measured. The same holds for a miss in a material whose texture files the recorder's map does not hold yet (`score --texture-pending`).

Until 2026-12-23 these misses stayed under Differs, because a scene that isn't measured was in no count and the floor misses some
unloaded takes (56 of 88 caught). Now it counts in the total and not as a match, so nothing is gained by it. A miss that needs no
textures to see stays a miss: r-object drew nothing, a picture of another size, or its script stopped.

### When the client varies

The client places some 2022 material textures anew in every session: take 2 is take 1 shifted (Cobblestone by 97,79
px, Slate by 15,36 in one pair). The noise floor then covers most of a textured floor, and r-object would match there with
any pattern, turned or not. So a scene whose takes differ on more than `VARIES_SHARE` of their pixels (5 %; the textured
materials measure 5.8-96 %, everything else at most 3.9 %) is decided window by window instead (`decide_varying`):

- The tiles' tests hold as for any scene, but pixels inside a judged window (below) are not counted.
- Where the takes differ, the frame is cut into `FIT_WIN` (48) px windows. Each of r-object's windows is looked up in every take at
  any shift (FFT correlation of the grey; the fit is the RMS colour difference at the best place), and each take's window
  in the other takes the same way: that is the client's own fit, how well the client matches itself once shifted.
- A window fails when r-object's fit is past `FIT_K` (3) times the client's own plus `FIT_A` (2) levels. The scene matches
  when at most `FIT_FAILING` (10 %) of its windows fail, r-object's median fit over the client's own is at most `FIT_MEDIAN`
  (1.2), and its tiles pass. Inside a judged window the fit decides, not the count of pixels: two takes can agree there
  by chance.
- A scene whose takes do not fit each other at any shift (median own fit past `FIT_OWN_MAX`) still `varies`: it isn't measured.
  Takes that show different things measure 87-111; a texture placed anew, on a
  ball or per tile, at most 54.
- The window fit is for that one cause (2026-12-19). A scene whose takes vary that much is window-fitted only when its own
  parts use a textured material (`TEXTURED_MATERIALS`, `places_textures`) or a MaterialVariant with a texture map of its own.
  One whose takes vary for another reason (moving content, content that differs between sessions) isn't measured (`varies`),
  unless the next point shows a miss. A material that a scene's script sets (on a mesh it builds, or terrain) is not seen, so
  such a scene counts as varying for another reason.
- Such a scene can still be shown to differ (2026-12-23, `rest_tests`). The pixels where the takes are more than 2 levels apart are left
  out, and those where r-object is that far from every take, as it places such content anew too, each with the 8 px around it. If the tiles'
  tests fail on what is left, the scene differs there and its reason says so. If they pass, nothing is shown and the scene isn't measured.
  Its `rest.detail` also says whether its fine detail is outside the limits of the next point, over every pixel where any two of the pictures
  differ. Lying inside the range of the takes shows nothing: with four sessions of R15 bodies built from Parts, a client take held out lies
  outside the other three's range on 48 % of the pixels that vary (the median of 20).
- On top of the fit, r-object's fine detail over the varying pixels (the mean absolute Laplacian of grey) must lie within
  `DETAIL_LOW` (0.5) times the takes' lowest and `DETAIL_HIGH` (1.5) times their highest: a flat window fits a flat patch
  anywhere, so a frame missing a texture, or over-detailing one, could pass the fit alone. These two bounds were set after a
  spot check of the window-fit matches (they flag the misses it found), not on earlier recordings, so the next fresh
  recordings are their held-out test, and they are not retuned on it.

The page shows a decided scene's windows over the difference: brighter where r-object fits worse, red past the limit.

At `FIT_K` 1.5 the client's own third take failed the windows of 18 varying scenes (grazing views of Cobblestone,
Slate and Sand, the legacy Brick and WoodPlanks, explosions at age 9); the fit set it to 3.

### Night skies

The client places a night sky's stars anew in every session: two sessions share about 3 of 316. A scene whose takes each
hold `NIGHT` (10) stars or more (`stars.py`) is therefore decided in two parts, and has one verdict (2026-12-23):

- Its ordinary pixels come first. The stars of every take and of r-object, each its peak and its 3 x 3 px, leave the rule
  above, which decides everything between them. A miss here is a miss, whatever the stars. A bright point that every take
  has at the same pixel (within 3 levels) is part of the scene, so r-object must draw it where it is.
- Then its stars, by nine checks of the whole sky against one take per session (`distance`): how many there are; how many
  in each of four bands of brightness; the share left of the takes' middle star and the share above it; how many in nine
  parts of the sky; and how many pixels a star covers. If one fails, the scene differs, and its reason names the check.
- The scene is listed apart, "too few stars in view to tell a wrong sky from chance", when its takes hold fewer than
  `ENOUGH` (30) stars on average, or when one of eight wrong skies made from its first take passes the checks (`wrong_skies`):
  no stars, twice the stars, one brightness, all stars in the left, right, upper or lower half, twice the size.

`LIMITS` came from the client alone. The recording sessions were split in half; on one half each of 216 takes was held to
the scene's other takes, and the limits are the 99 % point of each check times one factor for all nine, the smallest with
which 98 % of those takes pass every check. The other half stayed closed until the limits were fixed: 168 of its 175 takes
pass (96.0 %). The limits are not to be retuned on r-object's results.

`score --write` lists these scenes once more in `board.json`'s column `scenes-stars`, copied from their own verdicts, so
the column and the scenes cannot differ; `board.py check` and `test.mjs` refuse a board where they do. The quick loop judges
night scenes the same way (`night_held`). `night-scenes.json` names the night scenes known so far, because one without two
takes shows no stars to find it by; `score` adds any other it finds.

### Textures that move

Roblox places many materials' textures anew every time a part is made, so no two pictures of such a scene agree and no window of one need
appear in the other. The rule above can't tell a wrong texture from a moved one there. A scene listed in `score --texture-spreads` is
judged in two halves instead (`textures.py`):

- **Outside its textured parts** (their outline and a pixel around it) the tiles' tests hold as for any scene, and only there are a night sky's
  stars looked for: bright flecks of a texture would pass for some.
- **On its textured parts** r-object's picture is reduced to figures, and each figure must lie as close to the client's mean as the
  client's own pictures do. Every side of a part is laid out flat, in studs, and the images that Roblox's
  [Materials page](https://create.roblox.com/docs/parts/materials) lists for the material are laid over it at their size and
  direction, all sides of a part in one placement. The figures:

| Figure | What it is | What it catches |
|---|---|---|
| share | how much of the side's pattern the listed images explain | another texture, size, direction or place |
| whole | the same, averaged over a part's sides | the same, where the texture is faint |
| left | how strong the rest of the pattern is | a pattern the texture does not have |
| mix | how strongly the colour, the relief and the shine show | relief or shine too weak or too strong |
| fine, mid, coarse | the contrast of detail up to 0.8, 2 and 6 px wide | a flat, blurred or noisy surface |
| light | the mean colour of the whole part | light or colour that is off by a few per cent |
| tone | the mean colour of every 32 px tile | light or colour that is off in one place |

The figures' means and spreads come from many pictures of each scene, the scene built anew for each, in two sessions, with every
texture file's own load state read before and after. A limit is a number of spreads (`LIMITS`), the same for every scene.

A placement isn't free. Every part made draws two numbers from a table of 64 (`TABLE`), all between -1.5 and 1.5: times the mean of the
part's three sides, in studs, they say how many tiles right and down of each side's corner its texture starts. Read from the client's
pictures: 98 % of 7,062 numbers from cubes of 2 and 3 studs lie within 0.0012 of a tile of it, where chance gives 14 %, each of the 64
seen about as often as any other, and so do floors of 64 x 1 x 64, which the table was not made from (all 48 within 0.002). A placement
off the table is a miss.

One limit for each kind of figure holds in every scene, in spreads off the client's mean:

| share | whole | left | mix | fine | mid | coarse | light | tone |
|---|---|---|---|---|---|---|---|---|
| 4.5 | 3.5 | 4.5 | 6 | 4.5 | 4 | 3.5 | 3.5 | 8.5 |

They come from the client alone and were written down before r-object's pictures of these scenes were judged: every picture of one session was
judged by the spread of the other session, in the 81 scenes that `calibration_half` puts first, and a limit is what 99.5 % of those 1,782 pictures
keep to, rounded up to a half. With all nine on, 97.1 % of them pass, 96.2 % of the 2,112 pictures of the 96 scenes held out, and 326 of 328 pictures
from other recorders, unmodified Studio's among them.

Every scene was also given wrong pictures made from right ones: the texture flat, turned by 90 degrees, at 0.8 and 1.25 times its size, and moved
0.6 studs right and 0.3 down (0.02 to 0.12 of a tile). 1,246 of the 1,265 are marked as different. The other 19 are all on two balls, below.

Five scenes came later: CorrodedMetal's four and fuzz-26, whose textures only an ordinary Studio showed loaded. Each was built and recorded 22 times in
Studio's Edit mode, in three sessions. The limits stayed as they were: 105 of the 110 pictures pass by the spread of the other take, and all 30 wrong ones
are marked as different, also those with half a side moved.

What the rule can't see:

- **Two faint textures** (`FAINT`): on the red balls of Glacier and Sand a wrong texture can stay within the limits. A match there isn't counted, a miss is.
- **Half a side moved against the other half** by the same 0.6 studs, on Foil and on the red balls of Basalt, Glacier, Grass, Sand, Sandstone and
  Slate. The other 170 scenes catch it.
- **A small change of light.** Half the scenes catch a part that is 1.8 % darker or lighter all over, nine in ten catch 6 %, and the worst
  (Foil-night-pointlight) 21 %.
- **How often each place is drawn.** One picture shows one place, so r-object could draw the same one every time.

### Not measured

A scene the client's frames cannot decide isn't measured: `unsettled`, `varies`, `uncaptured` (fewer than two takes), `unchecked`,
`stale` or `excluded` (set apart with a reason of its own). It counts in the total and not as a match. `board.json` keeps `board.py`'s
words for whoever records the scenes again. The page takes its reason from the list in `tools/parity-page/states.mjs`: `REASONS` in
`page.mjs` turns each of `board.py`'s texts into one of them, `DIFFERS` does the same for a scene that differs for a reason of its own,
and `COLUMNS` names the page's other categories. A status, text or column they don't know stops the collect, so a change to
`board.py`'s words comes with its row there.

### Tried on the client

`score --client-take 3` scores a third client take against the other two exactly as r-object's frame is scored, and so
measures how often the rule fails the client itself. Kept with `score --write --client-check <that scores file>`, it is
in `board.json` as `clientCheck` (the take, how many scenes it scored, how many match and how many more are near the
floor, over all of them and as `heldOut` over the half held out of that fit), and the Scenes page's "How it's
measured" gives its result: it is the most r-object could expect to match, and a scene that fails it there is one
where the rule is too strict rather than r-object wrong.

### Where the constants come from

The rule and its constants are the ones the board has had since December 2026, and did not change with the recordings. They
were fitted then on repeated takes of half the scenes, from a capture setup r-object no longer accepts as a source.
`score --client-take 3`, above, says how well they suit the accepted recordings.

## Running it

`score` and `test_board.py` need numpy and Pillow: `python -m pip install -r tools/board/requirements.txt`.

```
python tools/board/board.py list                                          # the groups and how many scenes each has
python tools/board/board.py render --r-object <r-object.exe> --run <name> # draw them all, into BOARD_RUNS/<name>
python tools/board/board.py score --run <name>                            # compare a run with the recorded frames (--write: board.json)
python tools/board/board.py check                                         # the frames board.json names are there (CI runs it)
```

When scoring with `--refs-from` or `--checked-takes`, pass the same files to `render` and `score`. Select the
recordings before drawing. The view and device scale of those takes determine the camera and size of both the
render and its untextured frame. A crop can hide the difference, so `score --write` checks their saved render
arguments and stops if they are missing or disagree. A client in `--refs-from` may name a local `directory`
containing its scene-key folders instead of `BOARD_CACHE/refs/<id>`. This path stays out of `board.json`.

A run keeps each scene's frame (`<key>.png`), what r-object was given (`<key>.given.json`, its script and place deflated;
`board.read_given` opens them) and its log. `drawn_with` in `<key>.given.json` names the file in the run's `drawn-with`
that says which r-object, engine, r-interface (paths and hashes) and settings drew that frame; it is null when one of them
changed while the frame was drawn. The commits and changed files in it are the checkouts as they were when the run first
used those programs: nothing checks that the programs were built from them. The whole view and the script go once the frame is there; a case that fails keeps its script. To let pictures of an older run go, list them in its
`thinned.json` (`{"gone": ["<group>/<key>.png"]}`): `score` then refuses the run instead of counting them as misses.

With `BOARD_FRAME_POOL=<folder>` (off when unset or `0`) a frame that is byte for byte the same as one of an earlier run is
one file with it: a hard link to `<folder>/<first two>/<sha256>.png`, on the same drive as the
runs. `board.py` makes that folder with a rule that nobody writes into its files, so a program that opens a run's frame for
writing is refused. Replacing or deleting a frame works as before and changes no other run. Its file time is the time the
frame was first drawn; `<key>.given.json` has the time of this drawing. A frame that can't be shared stays a file of its own. Deleting a run frees a shared frame only when
no other run and no pool file has it.

Draw the scenes with two builds and compare the folders (`r-object diff`) to see what a change does to them. `render`
waits while an exclusive session of the session queue runs, before it starts and between cases, for at most 20 minutes a
session; `BOARD_WAIT_EXCLUSIVE=0` draws at once.

A case that shows GUI (a ScreenGui, BillboardGui or SurfaceGui, or a Humanoid whose name shows: `kit.shows_gui`, or
`case(gui=True)`) is drawn with r-interface (`BOARD_CACHE/machine.json`: `rInterface`, an r-interface checkout, and
`rInterfaceBin`, its built engine). One not marked so whose GUI r-object skips for want of r-interface fails its render and
names itself.

Before every scene `board.reset` (in `scenes/_board.luau`) empties the Workspace, Lighting and MaterialService and puts
back every Lighting property a case may set. A case that sets one the reset does not put back is refused.

### Classes of difference

A scene matches only when every cause of its differences is put right, so a fix to one cause seldom flips a scene on its
own. `classes.py` shows which causes a build still gets wrong, over a fixed sample of 100 scenes (`classes-sample.json`):

```
python tools/board/classes.py --r-object <r-object.exe> --run <name>
```

It draws each scene as `render` does, and again without shadows, without ambient occlusion and with part ids, and puts
every pixel past the floor in one class: sun shadow, AO, open floor, sky, part edges or part faces (the order and the tests
are in its header). For each class it prints the pixels, how many scenes would match with that class alone put right (the
recorded pixels put in), how many that class alone keeps from matching once everything else is right, and the scenes with
the most of it. A change that cuts its class's pixels and the scenes it blocks is progress, whether or not a scene flips.
Scenes whose recorded takes differ on 2 % of their pixels or more (`STEADY_SHARE`) are counted in rows of their own and left
out of the rankings: their pixels cannot be closed one by one.

### The quick loop

`loop.py` shows in seconds what a change does to several hundred scenes, by the board's own rule:

```
python tools/board/loop.py prepare --r-object <r-object.exe of main> --commit <sha>             # once per main build: minutes
python tools/board/loop.py check --small --class AO --shaders crates/r-object/shaders            # a first answer, to choose between tries
python tools/board/loop.py check --class AO --shaders crates/r-object/shaders                    # edited shaders, no build
python tools/board/loop.py check --class AO --set R_OBJECT_TUNE_AO=strength=2.0                  # a constant set at run time
python tools/board/loop.py check --class AO --r-object target/release/r-object.exe --all         # a build, every scored scene
python tools/board/loop.py show coplanar/gap-0.003-d150 --class AO --out out/look                # Roblox, r-object, where they differ
```

`prepare` runs every scored scene's script once and keeps the recording, draws the scenes with main's build, and keeps of each
scene what the rule needs that is not r-object's: the takes, the floor, every tile's limits, and each pixel's class
(`classes.py`) and place (part or floor, sunlit or in shadow). `check` draws the scenes with the change in one r-object process
(`r-object serve`, its `/batch`) and holds each frame against that. It takes 300 scenes that show the class best, at most three
of a kind, and every scene that matches on main as a guard; the matching scenes whose textures the client places anew and the
scenes with GUI are only in `--all`, which draws every scored scene but those judged by figures ("Textures that move").

`check --small` is for choosing between tries. It never replaces the whole board before a landing. It gives a first answer in 20 to 40
seconds, from some 250 scenes: 100 spread evenly over the whole board, half of
them of each half and the same for every change; the 100 matching scenes whose fullest tile is nearest its limit, which a change would
lose first; and up to 60 that set what the changed code names, with 30 more of the matching ones that do. For those it reads the source around a `--set` constant, or the edited
shader functions with their comments, and takes the scenes that set a property, class or material named there, if at most 15% of the
scenes set it. `--with ShadowSoftness` names them by hand. Its last lines say of each class "better", "worse", "nothing moved", or
"can't tell" when the scenes' steps come to less than 0.1% or less than their own standard error; the even sample goes first, the named
scenes speak where it has nothing to say. The even sample can't tell either of a class that it hardly holds: less than a tenth of the pixels
that so many scenes of the board hold of it (`THIN`). On main 1d5ed31cb that is the sky: what a change does to
the sky needs `--all`. They also say in how many scenes the change shows. When that is fewer
than ten they warn, and say "can't tell" where they would say "nothing moved": a change to a few scenes can miss them all. The scenes of `WHOLE` are left out.

**"Can't tell" means: run the whole board. It never means "no change".** How often its answer was the whole board's (2026-12-25, main
1d5ed31cb, 3,314 scenes; seven answers a change: six classes and all of them together):

- **One real edit, `R_OBJECT_TUNE_AO=tail=0.5`, missed the condition that was fixed before it was drawn**: at most a fifth "can't tell", and it
  said so of 3 of 7. The edit moved the board by about 0.3%. AO (-0.29%) and all classes (-0.35%) got better there and it couldn't tell, nor of
  the sky, which stayed the same. Sun shadow, open floor and part edges it called better, as the whole board did; also part faces, which moved
  by 0.01%. So changes of around 0.3% often can't be judged. For AO more scenes don't help: of random samples of 800 a third still can't tell,
  because a few scenes carry most of the change.
- **Changes of 0.4% to 38%**, the steps between three joined entries (b19604242, 0751b6656, c9e58f8da), compared after that miss: 18
  of 21 answers agree, 3 can't tell (all of the sky), none is wrong. The three steps overlap (one is the sum of the other two), so these are
  not 21 independent answers.
- **The test that decided the landing**: an entry (10812e84c) whose rows on this board had not been read when sample, threshold and stop rule
  were fixed. 6 of 7 agree, 1 can't tell (the sky), none is wrong, and the same on the check half alone. It moved the classes by 18% to 61%, so it
  shows that large changes are seen, not small ones. Of the 32 matching scenes that this and the three other entries lost, the small check saw
  25; the full check names the rest.

A small check is written down (`small.jsonl` in `BOARD_LOOP`), and `check --all` of the same change holds it to the whole board. An answer that
was wrong (the other direction, or "nothing moved" for a class that moved by 0.1% or more) goes into `small-wrong.jsonl` beside it. After two
changes it was wrong about, `--small` refuses to run and names them. Whoever has mended it raises `SMALL_VERSION` in `loop.py`.

**A small check that loses no scene is no full pass; a landing needs `--all`.** Held against eight full checks (main 1d5ed31cb, 2026-12-24)
it saw 96 of the 110 scenes that stopped matching. The 14 it did not see, by the change that lost them:

- AO strength 2.6: `edges/bar-white-on-black-1deg`, `edges/silhouette-ball-d4`, `edges/silhouette-cylinder-cap-d4`, `leaks/leak-light-in-solid`,
  `leaks/leak-spot-wall-0.05`, `leaks/leak-spot-wall-1`
- AO without its easing: `leaks/leak-spot-wall-0.05`, `leaks/leak-spot-wall-1`
- bloom glow 0.85: `particles/fuzz-04`, `particles/texture-1-lightemission`, `particles/texture-4-lightemission`, `sky/straight-up`, `sky/sun-size-60`
- ForceField radiance 2.5: `materials/ForceField-floor-grazing`

What it prints: the pixels past the floor by class, before and after, on the fit half and on the check half. The half is decided
by the scene's group and the first word of its name, so near-duplicates are on one side, the same in every run. Fit on the fit half
only, which goes for choosing where a rule applies too; a change that gains there and not on the check half has the wrong shape.
`show` refuses a scene of the check half unless `--judge` says that a finished change is judged. Scenes of it that helped to choose
a rule all the same are listed in loop.py (`SEEN`) and count in the fit half from then on. Then the scenes that began or stopped matching, each
with its pixels past the floor and its fullest tile against that tile's limit, and the scenes the change moved most. A scene that
could not be drawn is drawn once more; one that fails twice is named and is in no count. Scenes that match in the published score
but not on main are named too, as lost before the change.

Some scenes are wrong as a whole, for a reason of their own: those lit by Technology Compatibility, R6 clothing and graphics, floors
at a grazing angle, cameras far out (`WHOLE` in `loop.py`). The classes' counts leave them out, so that no constant is fitted to
them, and say what a change did to each group on a line of its own. `check --whole "cameras far out"` works on such a group: its
scenes come first in the table, on two halves of their own.

The rule is `board.py`'s, read out of its functions. `check --judge` has `board.score_case` judge every frame as well and fails on
any verdict or pixel count that differs, and `test_board.py` compares the two on made-up scenes. Run `prepare` again when main's picture or
the rule has changed (`check` refuses a baseline made with another rule). A new recording of a scene changes nothing for a baseline that is
there: `check` goes on holding the scene to the recording from before. Once a later `prepare` has taken the new one, older baselines lose
that scene alone, and `check` names it. Everything it keeps is in `BOARD_LOOP` (about 1.2 GB), and can be deleted.

A run holds less than 2 GB with everything it starts. r-object draws under a cap of its own (`SMALL` in `loop.py`) and gets a new
process when it still holds 1.2 GB after 48 scenes; the run says how much it held at most and how many processes there were.

What a check finds is kept scene by scene for two days in `BOARD_LOOP/rows`, by everything that scene's picture and verdict come from: the
program, its shaders and settings (by what is in the files, not by their names), the baseline, `loop.py` and the rule, the scene's own files and
its takes. A check that was stopped, at any moment, draws only the scenes that are missing when the same command is given again, and so does
another check of the same program. A change to any of these draws anew, and so does another graphics driver or library beside the program. A row
has a hash of its picture (`pixels`), and the `--json` file says what it was drawn with (`drawn_with`) and which scenes are `missing`. A scene
that was drawn wrongly once would stay so for two days: `check --fresh` takes no kept row, draws every scene again and names those whose picture
is another than the kept one. What a verdict rests on is drawn with it. `prepare` keeps its own in `BOARD_LOOP/going` until it is done.

Whoever starts a run can ask for its place back with the file that `BOARD_LOOP_PAUSE` names: the run finishes the scenes it is at and ends with
exit code 75. In the folder that `BOARD_LOOP_TALK` names, `end` does the same, and while `hold` is there no scene begins and the run waits with
all it has loaded; the run's own files there are `speaks`, and `drawing` while a scene is being drawn. `BOARD_LOOP_SECONDS` counts only that time.

r-object keeps the GUIs and textures it has drawn or fetched in its state folder and draws with them again, and a kept GUI can differ by
a colour step from the same one drawn anew. So a baseline keeps the state folder it ended with, and every check starts from a copy of it:
what a check finds does not depend on who ran before.

## Writing cases

A group is a module in `groups/` with `TITLE`, `ORDER` and `cases()`; `kit.py` has the helpers (`case`, `part`,
`floor`, `inst`, `lighting`, `camera`, typed values). Most cases use the generic scene (`scenes/world.luau`): Lighting
pairs, then instance specs, then calls. A scene with its own builder lives in `scenes/`. Scenes are synthetic or use
public catalog assets by id. A case's name is its file name: letters, digits, `.`, `_` and `-`.

A case can also be a saved place (`case(..., place_file="<name>.rbxlx")`, the file in `places/`): its Workspace is the
scene, made as the place loads. `scenes/place.luau` resets everything else as `board.reset` does and leaves the Workspace's
parts alone, and r-object draws the place file itself, so the case checks how r-object reads a place too. The case's key
covers the file's bytes.
