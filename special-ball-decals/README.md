# Decals and Textures on round SpecialMeshes

`round-meshes.luau` is a function that takes `{ Hold = <number> }` and builds six rows of twelve parts, each with a `Decal` or `Texture` of an image in four colours on one face. The first six columns show the six faces straight on, the last six the same turned on by 0.4 and 0.5.

- `Hold` 1: `Sphere` and `Cylinder` with a stretched `Scale` and an `Offset`, first `Decal`s, then `Texture`s. The last two rows are a `CylinderMesh`, which this change leaves alone.
- `Hold` 2: a `Ball` and a `Cylinder` `Part` beside the same shapes as a mesh, with a `Texture`, and the meshes with a `Decal` that has `UVOffset` and `UVScale`.
- `Hold` 3: a negative `Scale`, parts of `Transparency` 0.5, a stretched ball with a `Texture` and a long cylinder with a `Decal`.

```sh
r-object render round-meshes.luau --offline --no-service --size 2734x1216@1 --time 0.12 --context '{"Hold":1}' --camera '{"mode":"lookAt","eye":[0,100,130],"target":[0,100,0],"fov":21.5}' --out round
```

In Studio (0.751.0.7511608, Edit mode, quality level 21, a view of 2734 x 1216) it was built by `require(module)({ Hold = 1 })`, then 2 and 3, in an empty place, which also sets the camera. The script clears the place it runs in (`workspace.Scene` and everything in `Lighting`). Three sessions, each a fresh launch, are alike to 2 levels of 255.
