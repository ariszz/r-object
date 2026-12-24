# What a low graphics quality level leaves out: by a part's Size, or by what its mesh draws?

Recorded in an unmodified Roblox Studio 0.751.0.7511598 through its scripting API and screen captures, in a new Baseplate place, viewport 2734 x 1236, graphics quality level 1. The pictures here are cropped.

- `size.luau`: things of a known size on screen, 150 studs out. Rows from the top: plain parts, `FileMesh`, `Brick`, `Sphere`, `Cylinder`, `Wedge` and `Head` `SpecialMesh`es, a `BlockMesh`, a `MeshPart` and a union; which part `Size`, turn and `Offset` is in `ROWS`. Columns: the diagonal of the thing's own box times 3,780, over its distance times tan(fov / 2).
  - `size-edit-1.png`, `size-edit-2.png`: two takes in Edit mode (`settings().Rendering.EditQualityLevel`), the scene made anew for each. Alike to the pixel.
  - `size-client.png`: a playtest's client (`settings().Rendering.QualityLevel`), at most 1 of 255 from Edit mode's.
  - `size-fine-edit.png`: with `FINE = true`, columns 42 to 56 in steps of 1.
- `distance.luau`: 12-stud squares at 280 to 640 studs, on their part, 160 studs before it and 160 behind it; the lower five rows are the upper five with the columns the other way round.
  - `distance-edit-1.png`, `distance-edit-2.png`: two takes in Edit mode, from separate sessions. Alike to the pixel.
- `size-compare.png`, `distance-compare.png`: Studio, r-object's main at 8c736a80 and the change, both with `--quality 1`.

What they show:

- A thing is drawn by the size of the box in world axes round what it draws. The part's `Size` (0.05 or 20 studs) and place (up to 80 studs away) change nothing.
- Turned 45 degrees, things are drawn at a smaller size, since their box in world axes is larger: plain parts, `MeshPart`s and unions too.
- The view distance ends at 500 studs from the camera to the nearest point of the same box: drawn at 499.89, left out at 500.43, with the part 160 studs nearer or farther.
- In the fine take, the box's diagonal times 3,780 over its depth along the view times tan(fov / 2) is at most 53.66 for all that is left out and at least 53.79 for all that is drawn. The `Head` is set apart: its mesh is smaller than the box the script reckons with.

The `FileMesh` and the `MeshPart` load meshes that come with Studio, at run time; none is copied here. r-object's pictures leave out the last three rows, which its script emulator can't make offline.
