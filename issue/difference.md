Every `ViewportFrame` that Studio saved to a file is filled by one spot of its model, whatever its camera was. Files keep a frame's view as `CameraCFrame` and `CameraFieldOfView` (`CurrentCamera` isn't saved), and Studio writes `CameraFieldOfView` in **radians**: 0.698 for a `FieldOfView` of 40. r-object reads it as degrees, so all of them end up at the smallest field of view, 1 degree.

Four frames from a file: `FieldOfView` 40, 70 and 100, and one that never had a camera.

![Studio shows a block in each frame, r-object a plain orange square](https://raw.githubusercontent.com/ariszz/r-object/0985dfde7e3ffcfa625aff40d30dce9d1703a564/viewport-camera/compare-saved.png)

The same happens without a file, because r-engine gives a frame without a `CurrentCamera` the file's default, 1.2217 (70 degrees in radians). From the left: no camera; a camera at (0, 0, 4) with `FieldOfView` 40; a clone of that; a clone whose original's camera moved afterwards; a camera set and then nil; a clone of a clone.

![Studio shows a block in all six frames, r-object only in the second](https://raw.githubusercontent.com/ariszz/r-object/0985dfde7e3ffcfa625aff40d30dce9d1703a564/viewport-camera/compare-copies.png)

**What Studio does**

- A frame always draws through its own view, `CameraCFrame` and `CameraFieldOfView`. While it has a `CurrentCamera`, the view follows that camera.
- Without one, the view is a new frame's: at the origin, looking along -Z, 70 degrees. Setting `CurrentCamera` to nil brings that back.
- A clone's `CurrentCamera` is nil, but it keeps the view its original had at that moment. So does a frame whose camera was destroyed.
- A frame made by the server has a nil `CurrentCamera` on the client too, and its view follows the server's camera there.

**What I'd change**

1. r-object (and r-interface, which reads it the same way in `export/viewport.rs`) takes `CameraFieldOfView` in radians, and draws a frame without either property through the view of a new one. r-engine writes degrees into its recordings today. 120 degrees is 2.0944 radians, so a value above that can only come from such a recording and stays readable. Only a recorded `FieldOfView` between 1 and 2.09 degrees would be read wrongly until step 2.
2. r-engine writes radians, as files do, and gives clones, frames whose `CurrentCamera` is set to nil and a client's copies of the server's frames the view described above.

r-object has to come first: an older one draws a recording in radians at 1 degree. Is that split fine with you? I can send both as small PRs, or leave them to you if you'd rather do it yourselves.

Claude Opus 5.6 in Claude Code
