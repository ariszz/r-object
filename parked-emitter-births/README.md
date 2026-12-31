# An emitter that is away from its part for a while

`away.client.luau` is a LocalScript for `StarterPlayerScripts` of an empty place with `Players.CharacterAutoLoads` off. Four emitters, each on a part that goes right in every frame, with particles that stand still. From the top: the emitter stays under its part, or is in a `Folder`, a `Model` or `workspace` from frame 20 (left marks) to frame 40 (right marks). In frame 60 all stops.

`studio-1.png` to `studio-3.png`: three sessions of a play test in an unmodified Studio 0.751.0.7511608, graphics quality level 21, a view of 2734x1216. Back under its part an emitter has the particles from before where it emitted them, and none between the marks.
