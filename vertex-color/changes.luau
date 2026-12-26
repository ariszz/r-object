-- Things that change while particles, trails and beams are out. 12 cells a row; one Step for every 1/60 s until step 40, then all stands still.
-- r-object: `r-object render scene.luau`. Studio: a ModuleScript a LocalScript requires and calls with {} in a play test.
return function(Context)
	local V, CF, NS, NR = Vector3.new, CFrame.new, NumberSequence.new, NumberRange.new
	local ARROW, FACE, SQUARE = "rbxasset://textures/rotationArrow.png", "rbxasset://textures/face.png", "rbxasset://textures/SurfacesDefault.png"
	local Mode = Enum.TextureMode
	local model = Instance.new("Model")
	model.Name, model.Parent = "Scene", workspace
	local steps, cell = {}, 0
	local function New(class, parent, ...)
		local new = Instance.new(class)
		for _, options in { ... } do for key, value in options do new[key] = value end end
		new.Parent = parent
		return new
	end
	local function Part(at, options)
		return New("Part", model, { Anchored = true, CanCollide = false, CastShadow = false, Size = V(0.05, 0.05, 0.05), Transparency = 1, Position = at }, options or {})
	end
	local function Next()
		cell += 1
		return V(((cell - 1) % 12 - 5.5) * 8, 120 - (cell - 1) // 12 * 8, 0)
	end
	local function On(step) table.insert(steps, step) end
	local function At(n0, change) return function(n, ...) if n == n0 then change(...) end end end
	local lighting = game:GetService("Lighting")
	lighting.Brightness, lighting.Ambient, lighting.OutdoorAmbient = 0, Color3.fromRGB(170, 170, 170), Color3.fromRGB(170, 170, 170)
	Part(V(0, 100, -12), { Size = V(220, 120, 1), Transparency = 0, Color = Color3.fromRGB(110, 110, 110), Material = Enum.Material.SmoothPlastic })
	local GOLD = ColorSequence.new(Color3.fromRGB(255, 200, 80))

	local function Emitter(options, change, first)
		local at = Next() + V(0, -2.5, 0)
		local part = Part(at)
		local emitter = New("ParticleEmitter", part, { Texture = ARROW, LightInfluence = 0, LightEmission = 0, Rate = 0, Lifetime = NR(3), Speed = NR(4), SpreadAngle = Vector2.zero, Rotation = NR(0), RotSpeed = NR(0), Size = NS(1.2), Color = GOLD }, options)
		On(function(n) if n == first then emitter:Emit(1) end change(n, emitter, part, at) end)
	end
	-- row 1: 1, taken out of the world, or off and cleared (6 cells)
	local steady = { Texture = SQUARE, Rate = 200, Size = NS(0.6) }
	Emitter(steady, At(20, function(e, p) p:Destroy() end))
	Emitter(steady, At(20, function(e) e:Destroy() end))
	Emitter(steady, At(20, function(e) e.Parent = nil end))
	Emitter(steady, At(20, function(e, p) p.Parent = nil end))
	Emitter(steady, At(20, function(e) e.Enabled = false e:Clear() end))
	Emitter(steady, At(20, function(e) e:Clear() e.Enabled = false end))
	-- 2, Rate (6 cells)
	for _, rates in { { 200, 0 }, { 10, 0 }, { 10, 0.5 }, { 10, 40 }, { 40, 10 }, { 0, 10 } } do
		Emitter({ Rate = rates[1] }, At(20, function(e) e.Rate = rates[2] end))
	end
	-- row 2: 3, Clear and then Emit (5 cells)
	Emitter({}, At(20, function(e) e:Clear() e:Emit(1) end))
	Emitter({}, At(20, function(e) e:Clear() e:Emit(1) end), 5)
	Emitter({}, At(20, function(e) e:Emit(1) e:Clear() e:Emit(1) end))
	Emitter({ Rate = 10 }, At(20, function(e) e.Enabled = false e:Clear() e:Emit(1) end))
	Emitter({}, At(20, function(e) e.Texture = FACE e:Clear() e:Emit(1) end), 5)
	-- 4, VertexColor (7 cells)
	for _, k in { 1.5, 2, 2.5, 3, 5, 0, -1 } do
		New("SpecialMesh", Part(Next(), { Transparency = 0, Size = V(1, 1, 1) }), { MeshType = Enum.MeshType.FileMesh, MeshId = "rbxasset://models/MaterialManager/smooth_sphere.mesh", TextureId = "rbxasset://textures/explosion.png", Scale = V(4, 4, 4) / 171.26, VertexColor = V(k, k, k) })
	end
	-- row 3: 5, Acceleration and Drag (4 cells)
	Emitter({}, At(20, function(e) e.Acceleration = V(12, 0, 0) end), 2)
	Emitter({ Acceleration = V(12, 0, 0) }, At(20, function(e) e.Acceleration = V() end), 2)
	Emitter({}, At(20, function(e) e.Drag = 6 end), 2)
	Emitter({ Drag = 6 }, At(20, function(e) e.Drag = 0 end), 2)
	-- 6, LockedToPart, on a part that goes right (2 cells)
	Emitter({ Speed = NR(1) }, function(n, e, p, at) p.Position = at + V(n / 20, 0, 0) e.LockedToPart = n >= 20 end, 2)
	Emitter({ Speed = NR(1), LockedToPart = true }, function(n, e, p, at) p.Position = at + V(n / 20, 0, 0) e.LockedToPart = n < 20 end, 2)
	-- 7, AssemblyLinearVelocity of an anchored part (1 cell)
	Emitter({ Speed = NR(1), VelocityInheritance = 1 }, At(1, function(e, p) p.AssemblyLinearVelocity = V(3, 0, 0) end), 2)
	-- 8, a Beam that scrolls (5 cells)
	local function Beam(change)
		local part = Part(Next())
		local a, b, c = New("Attachment", part, { Position = V(-2.6, 0, 0) }), New("Attachment", part, { Position = V(2.6, 0, 0) }), New("Attachment", part, { Position = V(2.6, 1, 0) })
		local beam = New("Beam", part, { Attachment0 = a, Attachment1 = b, Width0 = 1.5, Width1 = 1.5, LightInfluence = 0, Texture = ARROW, TextureMode = Mode.Stretch, TextureSpeed = 0.7, Color = GOLD, Transparency = NS(0) })
		On(function(n) change(n, beam, a, b, c) end)
	end
	Beam(At(20, function(beam, a, b, c) beam.Attachment1 = c end))
	Beam(At(20, function(beam, a, b) beam.Attachment0, beam.Attachment1 = b, a end))
	Beam(function(n, beam, a) if n == 20 then beam.Attachment0 = nil elseif n == 21 then beam.Attachment0 = a end end)
	Beam(function(n, beam, a) if n == 20 then beam.Parent = nil elseif n == 21 then beam.Parent = a.Parent end end)
	Beam(At(20, function(beam, a) beam.Parent = nil beam.Parent = a.Parent end))
	-- row 4: 9, a Trail's texture: a gap (3 cells), TextureLength and TextureMode (5 cells)
	local function Trail(options, change)
		local at = Next()
		local part = Part(at)
		local a, b = New("Attachment", part, { Position = V(0, 0.6, 0) }), New("Attachment", part, { Position = V(0, -0.6, 0) })
		local trail = New("Trail", part, { Attachment0 = a, Attachment1 = b, Lifetime = 20, LightInfluence = 0, Texture = ARROW, TextureLength = 1, TextureMode = Mode.Static, Color = GOLD, Transparency = NS(0), MinLength = 0.05 }, options)
		On(function(n) part.Position = at + V(n / 8 - 2.5, 0, 0) change(n, trail, part) end)
	end
	Trail({}, function(n, trail) trail.Enabled = n < 14 or n > 22 end)
	Trail({ TextureMode = Mode.Stretch }, function(n, trail) trail.Enabled = n < 14 or n > 22 end)
	Trail({}, function(n, trail) trail.Enabled = n % 10 < 5 end)
	Trail({}, At(20, function(trail) trail.TextureLength = 0.5 end))
	Trail({}, function(n, trail) trail.TextureLength = 0.5 + n / 40 end)
	Trail({ TextureMode = Mode.Wrap }, At(20, function(trail) trail.TextureMode = Mode.Static end))
	Trail({ TextureMode = Mode.Stretch }, At(20, function(trail) trail.TextureMode = Mode.Static end))
	Trail({}, At(20, function(trail) trail.TextureMode = Mode.Stretch end))
	-- 10, out of the world and back within one frame (4 cells)
	Emitter(steady, At(20, function(e, p) e.Parent = nil e.Parent = p end))
	Emitter(steady, At(20, function(e, p) p.Parent = nil p.Parent = model end))
	Trail({}, At(20, function(trail, part) trail.Parent = nil trail.Parent = part end))
	Trail({}, At(20, function(trail, part) part.Parent = nil part.Parent = model end))

	local camera, view = workspace.CurrentCamera, CFrame.lookAt(V(0, 100, 130), V(0, 100, 0))
	local hold, n, clock = Context.Hold or 40, 1, 0
	local first, out = true, { done = false, frames = {}, longest = 0, at = view, fov = 21.5 }
	for _, step in steps do step(1) end
	game:GetService("RunService").RenderStepped:Connect(function(dt)
		camera.CameraType, camera.FieldOfView, camera.CFrame = Enum.CameraType.Scriptable, 21.5, view
		if first then first = false else clock += dt end
		out.longest = math.max(out.longest, dt)
		table.insert(out.frames, clock)
		while n < hold and clock * 60 + 0.01 >= n do
			n += 1
			for _, step in steps do step(n) end
		end
		if n == hold and not out.done then
			for _, effect in model:GetDescendants() do
				if effect:IsA("ParticleEmitter") then effect.TimeScale = 0 elseif effect:IsA("Beam") then effect.TextureSpeed = 0 end
			end
			out.elapsed, out.done = clock, true
		end
	end)
	return out
end
