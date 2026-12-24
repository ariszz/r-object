# filemesh-sort

What a `SpecialMesh` of `MeshType` `FileMesh` sorts by when its mesh is drawn far from its part.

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
  Studio: the one whose part is in the further cell shows, whichever was made first; in one cell, the one made last. The two takes differ by at most 1 of 255.
- `sort-compare.png`, `cells-compare.png`: Studio, r-object main (00338a0c) and r-object with the change, the same script wrapped in
  `return function(Context) ... end`. The sky and light differ (the baseplate's own against r-object's defaults); only the order is compared.
