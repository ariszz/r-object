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
-- which frame's births stay: an emitter of Rate 400 and Speed 0 on a part that goes 0.5 studs right a frame, so each frame's births lie in one place of their own; the grey ticks are the steps 6..14, step 10 is the taller one
Strict = true
Light("flat") Wall() Front()
local F = 10
local BLUE = CS(C(80, 160, 255))
local function Cell(way, o)
	local at = Next()
	for n = 6, 14 do Part(V(0.06, if n == F then 1.2 else 0.5, 0.05), at + V((n - F) * 0.8, -1.8, 0), { Color = C(200, 200, 200) }) end
	local holder = New("Folder", model)
	local p = Part(V(0.05, 0.05, 0.05), at, { Transparency = 1 }) p.Parent = holder
	local e = New("ParticleEmitter", p, Set({ Texture = SQUARE, LightInfluence = 0, LightEmission = 0, Rate = 400, Lifetime = NR(5), Speed = NR(0), SpreadAngle = Vector2.zero, Rotation = NR(0), RotSpeed = NR(0), Size = NS(0.6), Color = CS(C(255, 200, 80)) }, o))
	On(function(t, n) if n >= 6 then p.CFrame = CF(at + V((n - F) * 0.8, 0, 0)) else p.CFrame = CF(at + V(-4 * 0.8, 0, 0)) end way(n, e, p, holder) end)
end
local function At(f) Cell(function(n, e, p, h) if n == F then f(e, p, h) end end) end
-- row 1: in step 10
At(function() end)
At(function(e) e:Clear() end)
At(function(e) e.Enabled = false end)
At(function(e) e.Enabled = false e:Clear() end)
At(function(e) e:Clear() e.Enabled = false end)
At(function(e) e.Enabled = false e:Clear() e.Enabled = true end)
At(function(e) e:Clear() e.Enabled = false e.Enabled = true end)
At(function(e) e.Enabled = false e.Enabled = true e:Clear() end)
At(function(e) e.Enabled = false e.Enabled = true end)
At(function(e, p) p:Destroy() end)
At(function(e) e.Parent = nil end)
At(function(e, p, h) h.Parent = nil end)
-- row 2: over two steps, or out and back
At(function(e, p) e.Parent = nil e.Parent = p end)
At(function(e, p, h) p.Parent = nil p.Parent = h end)
At(function(e, p, h) h.Parent = nil h.Parent = model end)
Cell(function(n, e, p) if n == F then e.Parent = nil elseif n == F + 1 then e.Parent = p end end)
Cell(function(n, e, p) if n == F then e:Clear() elseif n == F + 1 then e.Enabled = false end end)
Cell(function(n, e, p) if n == F then e.Enabled = false elseif n == F + 1 then e:Clear() end end)
Cell(function(n, e, p) if n == F then e.Enabled = false elseif n == F + 1 then p:Destroy() end end)
Cell(function(n, e, p) if n == F then e.Enabled = false elseif n == F + 1 then e.Enabled = true elseif n == F + 2 then e:Clear() end end)
At(function(e) e.TimeScale = 0 e:Clear() end)
At(function(e) e:Clear() e.TimeScale = 0 end)
At(function(e) e.Rate = 0 e:Clear() end)
Cell(function(n, e) if n >= F then e:Clear() end end)
-- row 3: with Emit (blue from step 10 on), the emitter on or off
local function Off(f) Cell(function(n, e, p, h) if n == F then f(e, p, h) end end, { Enabled = false }) end
Off(function(e) e:Emit(3) end)
Off(function(e) e:Emit(3) e:Clear() end)
Off(function(e) e:Clear() e:Emit(3) end)
Off(function(e, p) e:Emit(3) p:Destroy() end)
Off(function(e) e.Enabled = true e:Clear() end)
Off(function(e) e:Clear() e.Enabled = true end)
Off(function(e) e.Enabled = true e:Clear() e.Enabled = false end)
Off(function(e) e.Enabled = true e.Enabled = false end)
At(function(e) e.Enabled = false e:Clear() e:Emit(3) end)
At(function(e) e.Enabled = false e:Emit(3) e:Clear() end)
At(function(e) e:Emit(3) e.Enabled = false e:Clear() end)
At(function(e) e.Enabled = false e:Emit(3) end)
-- row 4: the same calls from Heartbeat, after step 10's frame is drawn
local function Beat(f, o)
	local armed = false
	Cell(function(n, e, p, h) if n == F then local c c = game:GetService("RunService").Heartbeat:Connect(function() c:Disconnect() f(e, p, h) end) end end, o)
end
Beat(function() end)
Beat(function(e) e:Clear() end)
Beat(function(e) e.Enabled = false end)
Beat(function(e) e.Enabled = false e:Clear() end)
Beat(function(e, p) p:Destroy() end)
Beat(function(e) e.Parent = nil end)
Beat(function(e) e:Clear() e.Enabled = false end)
Beat(function(e) e.Enabled = false e:Clear() e.Enabled = true end)
Beat(function(e) e:Clear() e:Emit(3) end, { Enabled = false })
Beat(function(e) e:Emit(3) e:Clear() end, { Enabled = false })
Beat(function(e, p) e:Emit(3) p:Destroy() end, { Enabled = false })
Beat(function(e) e.Enabled = false e:Clear() e:Emit(3) end)
-- row 5: Rate 60 and 30 (a birth a frame, a birth every other), off and cleared / destroyed / cleared
for _, rate in { 60, 30 } do
	for _, f in { function(e) e.Enabled = false e:Clear() end, function(e, p) p:Destroy() end, function(e) e:Clear() end } do
		for _, at in { F, F + 1 } do Cell(function(n, e, p) if n == at then f(e, p) end end, { Rate = rate }) end
	end
end
-- row 6: trails
local function Tr(f, on)
	local at = Next()
	for n = 6, 14 do Part(V(0.06, if n == F then 1.2 else 0.5, 0.05), at + V((n - F) * 0.8, -1.8, 0), { Color = C(200, 200, 200) }) end
	local holder = New("Folder", model)
	local p = Part(V(0.05, 0.05, 0.05), at, { Transparency = 1 }) p.Parent = holder
	local a, b = New("Attachment", p, { Position = V(0, 0.5, 0) }), New("Attachment", p, { Position = V(0, -0.5, 0) })
	local tr = New("Trail", p, { Attachment0 = a, Attachment1 = b, Lifetime = 20, LightInfluence = 0, LightEmission = 0, Texture = "", Color = CS(C(255, 200, 80)), Transparency = NS(0), MinLength = 0.05 })
	On(function(t, n) if n >= 6 then p.CFrame = CF(at + V((n - F) * 0.8, 0, 0)) else p.CFrame = CF(at + V(-4 * 0.8, 0, 0)) end f(n, tr, p, holder) end)
end
local function TrAt(f) Tr(function(n, t, p, h) if n == F then f(t, p, h) end end) end
TrAt(function() end)
TrAt(function(t) t:Clear() end)
TrAt(function(t) t.Enabled = false end)
TrAt(function(t) t.Enabled = false t:Clear() end)
TrAt(function(t) t:Clear() t.Enabled = false end)
TrAt(function(t) t.Enabled = false t:Clear() t.Enabled = true end)
TrAt(function(t) t.Enabled = false t.Enabled = true end)
TrAt(function(t, p) p:Destroy() end)
TrAt(function(t, p) t.Parent = nil t.Parent = p end)
TrAt(function(t, p, h) p.Parent = nil p.Parent = h end)
Tr(function(n, t) if n == F then t.Enabled = false elseif n == F + 1 then t:Clear() end end)
Tr(function(n, t) if n == F then t:Clear() elseif n == F + 1 then t.Enabled = false end end)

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
