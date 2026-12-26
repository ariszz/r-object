return function(Context)
local V, C, CF, A = Vector3.new, Color3.fromRGB, CFrame.new, CFrame.Angles
local RGB, NS, NR, CS = Color3.new, NumberSequence.new, NumberRange.new, ColorSequence.new
local Lighting = game:GetService("Lighting")
local old = workspace:FindFirstChild("Scene")
if old then old:Destroy() end
local model = Instance.new("Model")
model.Name = "Scene"
model.Parent = workspace
for _, child in Lighting:GetChildren() do child:Destroy() end
Instance.new("Sky", Lighting)
local ARROW, FACE, DISC, SHEET, BOOM, GRAD, SQUARE = "rbxasset://textures/rotationArrow.png", "rbxasset://textures/face.png", "rbxasset://textures/whiteCircle.png", "rbxasset://textures/ui/DPadSheet.png", "rbxasset://textures/explosion.png", "rbxasset://textures/gradient.png", "rbxasset://textures/SurfacesDefault.png"
local QUAD, BALL, HEAD = "rbxasset://avatar/compositing/CompositQuad.mesh", "rbxasset://models/MaterialManager/smooth_sphere.mesh", "rbxasset://avatar/heads/head.mesh"
local function Light(kind)
	local day = kind == "day"
	local ambient = if day then C(70, 70, 70) elseif kind == "night" then C(0, 0, 0) else C(170, 170, 170)
	Lighting.Brightness, Lighting.GlobalShadows = if day then 3 else 0, true
	Lighting.Ambient, Lighting.OutdoorAmbient = ambient, ambient
	Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = if day then 1 else 0, if day then 1 else 0
	Lighting.ClockTime, Lighting.GeographicLatitude, Lighting.ShadowSoftness = 14.5, 0, 0.2
	Lighting.ColorShift_Top, Lighting.ColorShift_Bottom, Lighting.ExposureCompensation = C(0, 0, 0), C(0, 0, 0), 0
	Lighting.FogEnd = 100000
end
local function Set(instance, options)
	for key, value in options or {} do (instance :: any)[key] = value end
	return instance
end
local function New(class, parent, options)
	local new = Instance.new(class)
	Set(new, options)
	new.Parent = parent
	return new
end
local function Part(size, at, options)
	local new = Instance.new("Part")
	new.Anchored, new.Material, new.Color, new.CanCollide, new.CastShadow = true, Enum.Material.SmoothPlastic, C(255, 255, 255), false, false
	new.TopSurface, new.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
	new.Size, new.CFrame = size, if typeof(at) == "Vector3" then CF(at) else at
	Set(new, options)
	new.Parent = model
	return new
end
local function Cam(eye, target, fov)
	local camera = workspace.CurrentCamera
	camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, fov
	camera.CFrame = CFrame.lookAt(eye, target)
end
-- 12 x 6 cells of 8 studs in front of a grey wall
local steps, cell = {}, 0
local function On(step) table.insert(steps, step) end
local function Next()
	local at = V((cell % 12 - 5.5) * 8, (2.5 - cell // 12) * 8 + 100, 0)
	cell += 1
	return at
end
local function Wall(color) return Part(V(220, 120, 1), V(0, 100, -12), { Color = color or C(110, 110, 110) }) end
local function Front() Cam(V(0, 100, 130), V(0, 100, 0), 21.5) end
local function Lerp(a, b, t) return a + (b - a) * t end
local function Step(n) for _, step in steps do step(n / 60, n) end end
local Track, KeepLive, Strict
-- as edge, but see-through, so a place's brightness says how many particles lie there
Strict = true
Light("flat") Wall() Front()
local F = 10
local function Cell(way, o)
	local at = Next()
	for n = 6, 14 do Part(V(0.06, if n == F then 1.2 else 0.5, 0.05), at + V((n - F) * 0.8, -1.8, 0), { Color = C(200, 200, 200) }) end
	local holder = New("Folder", model)
	local p = Part(V(0.05, 0.05, 0.05), at, { Transparency = 1 }) p.Parent = holder
	local e = New("ParticleEmitter", p, Set({ Texture = SQUARE, LightInfluence = 0, LightEmission = 0, Rate = 400, Lifetime = NR(5), Speed = NR(0), SpreadAngle = Vector2.zero, Rotation = NR(0), RotSpeed = NR(0), Size = NS(0.36), Transparency = NS(0.85), Color = CS(C(255, 255, 255)) }, o))
	On(function(t, n) if n >= 6 then p.CFrame = CF(at + V((n - F) * 0.8, 0, 0)) else p.CFrame = CF(at + V(-4 * 0.8, 0, 0)) end way(n, e, p, holder) end)
end
local function At(f, o) Cell(function(n, e, p, h) if n == F then f(e, p, h) end end, o) end
local function none() end
local off = { Enabled = false }
-- row 1: does the step of an emitter just switched off and cleared count its Rate when an Emit waits?
At(none)
At(function(e) e:Emit(3) end, off)
At(function(e) e:Emit(3) end)
At(function(e) e.Enabled = false e:Emit(3) end)
At(function(e) e.Enabled = false e:Clear() e:Emit(3) end)
At(function(e) e:Clear() e:Emit(3) e.Enabled = false end)
At(function(e) e:Clear() e.Enabled = false e:Emit(3) end)
At(function(e) e.Enabled = false e:Emit(3) e:Clear() e:Emit(2) end)
At(function(e) e:Clear() e:Emit(3) end)
At(function(e) e:Emit(3) e:Clear() end)
At(function(e) e:Emit(3) e:Clear() e:Emit(2) end)
At(function(e) e:Clear() end)
-- row 2: switched off with nothing alive yet, or with short lives
local function On2(a, b, o) Cell(function(n, e) if n == a then e.Enabled = true elseif n == b then e.Enabled = false end end, Set(o or {}, { Enabled = false })) end
On2(F - 1, F) On2(F - 2, F) On2(F - 3, F) On2(F - 1, F, { Rate = 60 }) On2(F - 2, F, { Rate = 60 }) On2(F - 3, F, { Rate = 60 }) On2(F - 4, F, { Rate = 30 }) On2(F - 4, F, { Rate = 100 })
Cell(function(n, e) if n == F - 2 then e:Emit(1) elseif n == F - 1 then e.Enabled = true elseif n == F then e.Enabled = false end end, { Enabled = false })
Cell(function(n, e) if n == F - 1 then e:Emit(1) e.Enabled = true elseif n == F then e.Enabled = false end end, { Enabled = false })
Cell(function(n, e) if n == F - 1 then e.Enabled = true elseif n == F then e.Enabled = false e:Emit(1) end end, { Enabled = false })
Cell(function(n, e) if n == F - 1 then e.Enabled = true elseif n == F then e:Clear() end end, { Enabled = false })
-- row 3: Rates, nothing else
for _, r in { 20, 30, 45, 60, 70, 90, 120, 180, 240, 300, 500, 60 } do At(none, { Rate = r }) end
-- row 4: Rates, cleared in step 10
for _, r in { 20, 30, 45, 60, 70, 90, 120, 180, 240, 300, 500, 60 } do At(function(e) e:Clear() end, { Rate = r }) end
-- row 5: off, cleared and on again later; TimeScale
Cell(function(n, e) if n == F then e.Enabled = false e:Clear() elseif n == F + 1 then e.Enabled = true end end)
Cell(function(n, e) if n == F then e.Enabled = false elseif n == F + 1 then e.Enabled = true end end)
Cell(function(n, e) if n == F then e.Enabled = false e:Clear() elseif n == F + 2 then e.Enabled = true end end)
Cell(function(n, e, p) if n == F then e.Parent = nil elseif n == F + 1 then e.Parent = p end end)
Cell(function(n, e, p) if n == F then e.Parent = nil elseif n == F + 2 then e.Parent = p end end)
At(function(e) e.Enabled = false e:Clear() end, { TimeScale = 0.5 })
At(function(e) e:Clear() end, { TimeScale = 0.5 })
At(function(e) e.TimeScale = 0 e.Enabled = false e:Clear() end)
Cell(function(n, e) if n == F - 1 then e.TimeScale = 0 elseif n == F then e.Enabled = false e:Clear() end end)
At(function(e) e.Enabled = false e:Clear() end, { LockedToPart = true })
Cell(function(n, e, p) if n == F then e.Enabled = false e:Clear() elseif n == F + 1 then e:Emit(2) end end)
Cell(function(n, e, p) if n == F then e.Enabled = false e:Clear() elseif n == F + 1 then e:Clear() e.Enabled = true end end)
-- row 6: Rate changed in step 10 (from, to)
for _, r in { { 400, 0 }, { 400, 100 }, { 100, 400 }, { 0, 400 }, { 60, 0 }, { 60, 400 }, { 200, 0 } } do At(function(e) e.Rate = r[2] end, { Rate = r[1] }) end
At(function(e) e.Rate = 0 e:Clear() end)
At(function(e) e.Rate = 0 e.Enabled = false end)
Cell(function(n, e) if n == F then e.Rate = 0 elseif n == F + 1 then e.Rate = 400 end end)
Cell(function(n, e) e.Rate = n * 40 end)
Cell(function(n, e) e.Rate = 640 - n * 40 end)

-- one Step a frame until Context.Hold, then every emitter and beam stands still
local RunService = game:GetService("RunService")
local out, n, hold, clock, longest = { done = false, longest = 0, frames = {} }, 0, Context.Hold or 60, 0, 0
local camera = workspace.CurrentCamera
out.at, out.fov = camera.CFrame, camera.FieldOfView
if Track then Track(0, 0, out) end
Step(1) -- Studio draws no frame before the first step; r-object records one, so it must not differ
local connection
local function stop() if connection then connection:Disconnect() end end
local first = true
local last = os.clock()
connection = RunService.RenderStepped:Connect(function(dt)
	-- Strict: exactly one step a drawn frame, each a 60th of a second or a little more
	if Strict then while os.clock() - last < 1 / 60 do end last = os.clock() if n < hold then n += 1 Step(n) end clock = n / 60 end
	if first then first = false else clock += dt out.longest = math.max(out.longest, dt) end
	table.insert(out.frames, clock)
	while not Strict and n < hold and clock * 60 + 0.01 >= n do
		n += 1
		Step(n)
		if Track then Track(n / 60, n, out) end
	end
	camera.CFrame, camera.FieldOfView = out.at, out.fov
	if n >= hold then
		stop()
		if not KeepLive then for _, d in model:GetDescendants() do if d:IsA("ParticleEmitter") then d.TimeScale = 0 elseif d:IsA("Beam") then d.TextureSpeed = 0 end end end
		out.elapsed, out.done = clock, true
	end
end)
pcall(function() _G.MotionStop = stop end)
return out

end
