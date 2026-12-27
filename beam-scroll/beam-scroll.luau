-- What starts a Beam's texture scroll again. 9 cells a row; one Step for every 1/60 s until step 40, then all stands still.
-- r-object: `r-object render scene.luau`. Studio: a ModuleScript a LocalScript requires and calls with {} in a play test.
-- Every end that is exchanged stands where the old one stood, so all beams lie alike and only their scroll differs.
return function(Context)
	local V, NS = Vector3.new, NumberSequence.new
	local ARROW = "rbxasset://textures/rotationArrow.png"
	local model = Instance.new("Model")
	model.Name, model.Parent = "Scene", workspace
	local steps, cell = {}, 0
	local function New(class, parent, ...)
		local new = Instance.new(class)
		for _, options in { ... } do for key, value in options do new[key] = value end end
		new.Parent = parent
		return new
	end
	local function Part(at, parent, options)
		return New("Part", parent or model, { Anchored = true, CanCollide = false, CastShadow = false, Size = V(0.05, 0.05, 0.05), Transparency = 1, Position = at }, options or {})
	end
	local lighting = game:GetService("Lighting")
	lighting.Brightness, lighting.Ambient, lighting.OutdoorAmbient = 0, Color3.fromRGB(170, 170, 170), Color3.fromRGB(170, 170, 170)
	Part(V(0, 100, -12), nil, { Size = V(220, 120, 1), Transparency = 0, Color = Color3.fromRGB(110, 110, 110), Material = Enum.Material.SmoothPlastic })

	-- `x`: the beam, its part (in a Model of its own), its ends a and b, a second b, and b's own part
	local function Beam(options, change)
		cell += 1
		local at = V(((cell - 1) % 9 - 4) * 8, 112 - (cell - 1) // 9 * 8, 0)
		local x = { group = New("Model", model) }
		x.part, x.far, x.other = Part(at, x.group), Part(at), Part(at)
		x.a, x.b = New("Attachment", x.part, { Position = V(-3, 0, 0) }), New("Attachment", x.far, { Position = V(3, 0, 0) })
		x.a2, x.b2 = New("Attachment", x.part, { Position = V(-3, 0, 0) }), New("Attachment", x.part, { Position = V(3, 0, 0) })
		x.beam = New("Beam", x.part, { Attachment0 = x.a, Attachment1 = x.b, Width0 = 2, Width1 = 2, LightInfluence = 0, Texture = ARROW, TextureMode = Enum.TextureMode.Stretch, TextureSpeed = 1.2, Color = ColorSequence.new(Color3.fromRGB(255, 200, 80)), Transparency = NS(0) }, options)
		table.insert(steps, function(n) change(n, x, x.beam) end)
	end
	-- `on` at step n0, `off` at step n1
	local function At(n0, on, n1, off)
		return function(n, x, beam) if n == n0 then on(x, beam) elseif n == n1 then off(x, beam) end end
	end
	-- row 1: an end exchanged, missing or away
	Beam({}, function() end)
	Beam({}, At(20, function(x, beam) beam.Attachment1 = x.b2 end))
	Beam({}, At(20, function(x, beam) beam.Attachment0 = x.a2 end))
	Beam({}, At(20, function(x, beam) beam.Attachment1 = x.b2 beam.Attachment1 = x.b end))
	Beam({}, At(10, function(x, beam) beam.Attachment0 = nil end, 20, function(x, beam) beam.Attachment0 = x.a end))
	Beam({}, At(10, function(x, beam) beam.Attachment0 = nil end, 20, function(x, beam) beam.Attachment0 = x.a2 end))
	Beam({}, At(10, function(x) x.b.Parent = nil end, 20, function(x) x.b.Parent = x.far end))
	Beam({}, At(20, function(x) x.far.Parent = nil end, 21, function(x) x.far.Parent = model end))
	Beam({}, At(10, function(x) x.far.Parent = nil end, 20, function(x) x.far.Parent = model end))
	-- row 2: ends and beam moved elsewhere, the beam or what holds it out of the world
	Beam({}, At(20, function(x) x.b.Parent = x.other end))
	Beam({}, At(20, function(x, beam) beam.Parent = x.other end))
	Beam({}, At(20, function(x) x.part.Parent = model end))
	Beam({}, At(20, function(x, beam) beam.Parent = nil beam.Parent = x.part end))
	Beam({}, At(20, function(x) x.part.Parent = nil x.part.Parent = x.group end))
	Beam({}, At(20, function(x) x.group.Parent = nil x.group.Parent = model end))
	Beam({}, At(20, function(x) x.b.Parent = nil x.b.Parent = x.far end))
	Beam({}, At(10, function(x, beam) x.b2.Parent = nil beam.Attachment1 = x.b2 end, 20, function(x) x.b2.Parent = x.part end))
	Beam({}, At(10, function(x, beam) beam.Parent = nil end, 20, function(x, beam) beam.Parent = x.part end))
	-- row 3: Enabled, TextureSpeed, Texture
	Beam({}, At(20, function(x, beam) beam.Enabled = false end, 21, function(x, beam) beam.Enabled = true end))
	Beam({}, At(20, function(x, beam) beam.Enabled = false beam.Enabled = true end))
	Beam({}, At(20, function(x, beam) beam.TextureSpeed = 0.6 end))
	Beam({}, At(10, function(x, beam) beam.TextureSpeed = 0 end, 20, function(x, beam) beam.TextureSpeed = 1.2 end))
	Beam({}, At(10, function(x, beam) beam.TextureSpeed = 0 end, 20, function(x, beam) beam.Attachment1 = x.b2 end))
	Beam({}, At(10, function(x, beam) beam.Texture = "" end, 20, function(x, beam) beam.Texture = ARROW end))
	Beam({}, At(20, function(x, beam) beam.TextureLength = 2 beam.TextureLength = 1 beam.TextureMode = Enum.TextureMode.Wrap beam.TextureMode = Enum.TextureMode.Stretch end))
	Beam({}, At(10, function(x, beam) beam.Attachment1 = x.b2 end, 20, function(x, beam) beam.Attachment1 = x.b end))
	Beam({}, function(n, x, beam) if n == 1 then beam.Attachment0 = nil elseif n == 20 then beam.Attachment0 = x.a end end)
	-- row 4: SetTextureOffset
	Beam({}, At(10, function(x, beam) beam:SetTextureOffset(0.3) end))
	Beam({}, At(10, function(x, beam) beam:SetTextureOffset(0.3) end, 20, function(x, beam) beam.Attachment1 = x.b2 end))
	Beam({}, At(20, function(x, beam) beam:SetTextureOffset(0.3) beam.Attachment1 = x.b2 end))
	Beam({}, At(20, function(x, beam) beam.Attachment1 = x.b2 beam:SetTextureOffset(0.3) end))
	Beam({}, function(n, x, beam) if n == 10 then beam.Attachment0 = nil elseif n == 15 then beam:SetTextureOffset(0.3) elseif n == 20 then beam.Attachment0 = x.a end end)
	Beam({}, function(n, x, beam) if n == 10 then beam.Enabled = false elseif n == 15 then beam:SetTextureOffset(0.3) elseif n == 20 then beam.Enabled = true end end)
	Beam({}, At(20, function(x, beam) beam:SetTextureOffset(0.3) beam.Parent = nil beam.Parent = x.part end))
	Beam({}, At(20, function(x, beam) beam.Parent = nil beam.Parent = x.part beam:SetTextureOffset(0.3) end))
	Beam({}, At(20, function(x, beam) beam.Attachment0 = nil end, 21, function(x, beam) beam.Attachment0 = x.a beam:SetTextureOffset(0.3) end))

	local camera, view = workspace.CurrentCamera, CFrame.lookAt(V(0, 100, 92), V(0, 100, 0))
	local hold, n, clock = Context.Hold or 40, 1, 0
	local first, out = true, { done = false, frames = {}, stepped = {}, longest = 0, at = view, fov = 21.5 }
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
		table.insert(out.stepped, n)
		if n == hold and not out.done then
			for _, effect in workspace:GetDescendants() do
				if effect:IsA("Beam") then effect.TextureSpeed = 0 end
			end
			out.elapsed, out.done = clock, true
		end
	end)
	return out
end
