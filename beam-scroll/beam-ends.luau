-- More of beam-scroll.luau: a Beam's two ends swapped, and an end set to nil and back within one step.
-- 9 cells a row; one Step for every 1/60 s until step 40, then all stands still. Run as beam-scroll.luau is.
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
	-- row 1: both ends swapped, an end set to nil and back within a step, and what they are held against
	Beam({}, function() end)
	Beam({}, At(20, function(x, beam) beam.Attachment0, beam.Attachment1 = x.b, x.a end))
	Beam({}, At(10, function(x, beam) beam.Attachment0, beam.Attachment1 = x.b, x.a end, 20, function(x, beam) beam.Attachment0, beam.Attachment1 = x.a, x.b end))
	Beam({}, At(20, function(x, beam) beam.Attachment0 = nil beam.Attachment0 = x.a end))
	Beam({}, At(20, function(x, beam) beam.Attachment1 = nil beam.Attachment1 = x.b end))
	Beam({}, At(20, function(x, beam) beam.Attachment0, beam.Attachment1 = nil, nil beam.Attachment0, beam.Attachment1 = x.a, x.b end))
	Beam({}, At(20, function(x, beam) beam.Attachment0 = nil end, 21, function(x, beam) beam.Attachment0 = x.a end))
	Beam({}, At(20, function(x) x.b.Parent = nil end, 21, function(x) x.b.Parent = x.far end))
	Beam({}, function(n, x, beam) beam.Attachment1 = if n % 2 == 0 then x.b2 else x.b end)
	-- row 2: SetTextureOffset while an end is nil and in the step it comes back in
	Beam({}, function(n, x, beam) if n == 10 then beam.Attachment0 = nil elseif n == 19 then beam:SetTextureOffset(0.3) elseif n == 20 then beam.Attachment0 = x.a end end)
	Beam({}, function(n, x, beam) if n == 10 then beam.Attachment0 = nil beam:SetTextureOffset(0.3) elseif n == 20 then beam.Attachment0 = x.a end end)
	Beam({}, At(10, function(x, beam) beam.Attachment0 = nil end, 20, function(x, beam) beam:SetTextureOffset(0.3) beam.Attachment0 = x.a end))
	Beam({}, At(10, function(x, beam) beam.Attachment0 = nil end, 20, function(x, beam) beam.Attachment0 = x.a beam:SetTextureOffset(0.3) end))
	Beam({}, At(20, function(x, beam) beam:SetTextureOffset(0.3) beam.Attachment0 = nil beam.Attachment0 = x.a end))
	Beam({}, At(10, function(x, beam) beam:SetTextureOffset(0.3) end, 20, function(x, beam) beam.Attachment0, beam.Attachment1 = x.b, x.a end))
	Beam({}, At(20, function(x, beam) beam.Attachment0, beam.Attachment1 = x.b, x.a beam:SetTextureOffset(0.3) end))
	Beam({}, function(n, x, beam) if n == 1 then beam.Attachment0 = nil elseif n == 15 then beam:SetTextureOffset(0.3) elseif n == 20 then beam.Attachment0 = x.a end end)
	Beam({}, At(20, function(x, beam) beam:SetTextureOffset(0.3) end))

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
