-- What a slight Drag does to particles under an Acceleration. 12 columns, a Drag each, 6 rows, an Acceleration and an age each.
-- A cell sends one particle out to the right at a speed the Acceleration has turned round by the end: without Drag it is back where it
-- started at that age. All ends in the same frame, 8 seconds after the first.
-- r-object: `r-object render slight.luau`. Studio: a ModuleScript that a LocalScript requires and calls with {} in a play test.
return function(Context)
	local V, NS, NR = Vector3.new, NumberSequence.new, NumberRange.new
	local DRAGS = { 0, 1e-6, 1e-5, 1.5e-5, 3e-5, 1e-4, 3e-4, 1e-3, 3e-3, 1e-2, 3e-2, -1e-3 }
	local ROWS = { { 100, 2 }, { 20, 4 }, { 20, 8 }, { 400, 1 }, { 100, 4 }, { 100, 2, true } }
	local model = Instance.new("Model")
	model.Name, model.Parent = "Scene", workspace
	local function New(class, parent, options)
		local new = Instance.new(class)
		for key, value in options do new[key] = value end
		new.Parent = parent
		return new
	end
	local function Part(at, options)
		local part = New("Part", model, { Anchored = true, CanCollide = false, CastShadow = false, Size = V(0.05, 0.05, 0.05), Transparency = 1, Position = at })
		for key, value in options or {} do part[key] = value end
		return part
	end
	local lighting = game:GetService("Lighting")
	lighting.Brightness, lighting.Ambient, lighting.OutdoorAmbient = 0, Color3.fromRGB(170, 170, 170), Color3.fromRGB(170, 170, 170)
	Part(V(0, 100, -12), { Size = V(2000, 120, 1), Transparency = 0, Color = Color3.fromRGB(60, 60, 60), Material = Enum.Material.SmoothPlastic })
	local waiting = {}
	for r, row in ROWS do
		local pull, age, locked = row[1], row[2], row[3] or false
		for c, drag in DRAGS do
			local emitter = New("ParticleEmitter", Part(V((c - 6.5) * 8, 120 - (r - 1) * 8, 0)), {
				Texture = "rbxasset://textures/whiteCircle.png", LightInfluence = 0, LightEmission = 0, Rate = 0, Lifetime = NR(15), SpreadAngle = Vector2.zero, Size = NS(0.5),
				Color = ColorSequence.new(Color3.fromHSV((c - 1) / 12, 1, 1)), EmissionDirection = Enum.NormalId.Right, Speed = NR(pull * age / 2), Acceleration = V(-pull, 0, 0), Drag = drag, LockedToPart = locked,
			})
			table.insert(waiting, { at = 8 - age, emitter = emitter })
		end
	end
	local camera, view = workspace.CurrentCamera, CFrame.lookAt(V(0, 100, 130), V(0, 100, 0))
	local wait, n, clock = Context.Wait or 1, 0, 0
	local out = { done = false, times = {}, sent = {} }
	game:GetService("RunService").RenderStepped:Connect(function(dt)
		camera.CameraType, camera.FieldOfView, camera.CFrame = Enum.CameraType.Scriptable, 21.5, view
		n += 1
		if n < wait or out.done then return end
		if n > wait then
			clock += dt
			table.insert(out.times, dt)
		end
		for i = #waiting, 1, -1 do
			if clock >= waiting[i].at - 1e-3 then
				waiting[i].emitter:Emit(1)
				out.sent[tostring(waiting[i].at)] = clock
				table.remove(waiting, i)
			end
		end
		if clock >= 8 - 1e-3 then
			for _, effect in model:GetDescendants() do if effect:IsA("ParticleEmitter") then effect.TimeScale = 0 end end
			out.clock, out.done = clock, true
		end
	end)
	return out
end
