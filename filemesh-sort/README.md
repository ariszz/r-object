# filemesh-sort

What a `SpecialMesh` of `MeshType` `FileMesh` sorts by, and what depth it blurs at, when its mesh is drawn far from its part.

Recorded in an unmodified Roblox Studio 0.751.0.7511598, Edit mode, graphics quality level 21, in an empty baseplate. A Studio plugin ran
each script, which uses only documented scripting APIs, and captured the viewport with the documented `StudioCaptureService`. Two takes
each, from separate sessions, cropped to the scene. The scripts load two meshes that ship with Studio through `rbxasset://`; no mesh
file is copied here.

- `sort.luau`: six rows of red `FileMesh`es (Transparency 0.3), the middle of each mesh's box at z 0, and in the six columns a blue block
  at z -1, -0.2, -0.05, 0.05, 0.2 and 1. Rows: the mesh 39.9 studs before its part; 39.9 behind it (negative `Scale`); 40 before it, half
  by `Offset`; part turned 45 degrees; drawn by a `Decal` on a part at Transparency 1; a mesh of two sheets, the seen one 4.35 studs
  behind the box's middle, its part 154 behind.
  Studio: red on top in the first three columns, blue in the last three, in every row. The two takes are identical.
- `cells.luau`: pairs of opaque `FileMesh`es in one plane, the red one's part in the same 128-stud cell along X as the blue one's or in
  the one before or after it.
  Studio: with the parts in two cells the same one shows whichever was made first, here the one in the cell further along +X; in one
  cell, the one made last. The two takes differ by at most 1 of 255.
- `cells-near.luau`: the same with the red one's part 2.75 to 5.25 studs from the plane. Columns 1 and 2 from the right: the parts in two
  cells, no `Offset`. 3 and 4: in two cells, an `Offset` of 4 studs moving the red one's place into the blue one's cell. 5 and 6: in one
  cell, an `Offset` of 4 studs moving the red one's place within it.
  Studio, red made first / blue made first: red/red, blue/blue, red/red, blue/blue, blue/red, blue/red. So the cell of the part's
  `Position` counts, not of that place moved by `Offset`, and here the one in the cell further along -X shows. The two takes differ by at
  most 1 of 255. r-object draws blue/blue, red/red, then blue/red four times, with and without the change: it goes by the place moved by
  `Offset`, and +X always shows. The change leaves that alone.
- `depth-of-field.luau`: a `DepthOfFieldEffect` with all that is more than 22 studs out blurred. Top row drawn 20 studs out, bottom row 80:
  a block, a `FileMesh` with its part 1.25 studs behind it, and one with its part 79.9 behind it (top) or before it (bottom).
  Studio: all of the top row sharp, all of the bottom row blurred. The two takes are identical.
- `sort-compare.png`, `cells-compare.png`, `depth-of-field-compare.png`: Studio, r-object main (00338a0c) and r-object with the
  change, the same script wrapped in `return function(Context) ... end`. The sky and light differ (the baseplate's own against r-object's
  defaults); only the order and the blur are compared.
