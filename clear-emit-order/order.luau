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
-- one emitter a cell: Clear, Emit, clones and Rate, the ways effects use them
Light("flat") Wall() Front()
local O = Enum.ParticleOrientation
local function Em(o, at, parentOptions)
	local p = Part(V(0.05, 0.05, 0.05), at or Next() + V(0, -2.5, 0), { Transparency = 1 }) Set(p, parentOptions)
	local e = New("ParticleEmitter", p)
	Set(e, { Texture = ARROW, LightInfluence = 0, LightEmission = 0, Rate = 0, Lifetime = NR(3), Speed = NR(5), SpreadAngle = Vector2.zero, Rotation = NR(0), RotSpeed = NR(0), Size = NS(1.2), Transparency = NS(0), Color = CS(C(255, 200, 80)), EmissionDirection = Enum.NormalId.Top })
	Set(e, o)
	return e, p, p.CFrame
end
local function Every(e, k, c) On(function(t, n) if n % k == 1 then e:Emit(c or 1) end end) end

local function At(n0, f) On(function(t, n) if n == n0 then f() end end) end
-- row 1: Clear and Emit
do local e = Em({}) At(20, function() e:Clear() e:Emit(1) end) end
do local e = Em({}) At(20, function() e:Emit(1) end) end
do local e = Em({}) At(5, function() e:Emit(1) end) At(20, function() e:Clear() e:Emit(1) end) end
do local e = Em({}) At(5, function() e:Emit(1) end) At(20, function() e:Emit(1) e:Clear() end) end
do local e = Em({}) At(5, function() e:Emit(1) end) At(20, function() e:Clear() end) At(21, function() e:Emit(1) end) end
do local e = Em({}) At(5, function() e:Emit(1) end) At(20, function() e:Emit(1) end) At(21, function() e:Clear() end) end
do local e = Em({}) At(5, function() e:Emit(1) e:Clear() e:Emit(1) end) end
do local e = Em({ Rate = 10 }) At(20, function() e:Clear() end) end
do local e = Em({ Rate = 10 }) At(20, function() e.Enabled = false e:Clear() end) end
do local e = Em({ Rate = 10 }) At(20, function() e.Enabled = false e:Clear() e:Emit(1) end) end
do local e, p = Em({}) At(5, function() e:Emit(1) end) At(20, function() p.CFrame += V(3, 0, 0) e:Clear() e:Emit(1) end) end
do local e, p = Em({}) At(5, function() e:Emit(1) end) At(20, function() e.Texture = FACE e:Clear() e:Emit(1) end) end
-- row 2: a clone or a new one, emitting 0, 1, 2 and 3 frames after it is parented
for wait = 0, 3 do local e, p = Em({}) local c At(20, function() c = e:Clone() c.Parent = p end) At(20 + wait, function() c:Emit(1) end) end
for wait = 0, 2 do local e, p = Em({}) local q = p:Clone() At(20, function() q.CFrame += V(2, 0, 0) q.Parent = model end) At(20 + wait, function() q.ParticleEmitter:Emit(1) end) end
do local e, p = Em({}) local q = p:Clone() At(20, function() q.CFrame += V(2, 0, 0) q.Parent = model q.ParticleEmitter:Emit(1) q.CFrame += V(0, 2, 0) end) end
do local e, p = Em({}) p.Parent = nil At(5, function() p.Parent = model end) At(20, function() e:Emit(1) end) end
do local e, p = Em({ Rate = 10 }) local q = p:Clone() p.Parent = nil At(20, function() q.Parent = model end) end
do local e, p = Em({ Rate = 60, Enabled = false }) At(20, function() e.Enabled = true end) At(26, function() e.Enabled = false end) end
do local e, p = Em({ Rate = 60, Enabled = false }) At(20, function() e.Enabled = true end) At(21, function() e.Enabled = false end) end
-- row 3: Rate
do local e = Em({ Rate = 10 }) At(20, function() e.Rate = 0 end) end
do local e = Em({ Rate = 10 }) At(20, function() e.Enabled = false end) end
do local e = Em({ Rate = 10 }) At(20, function() e.Rate = 0.5 end) end
do local e = Em({ Rate = 10 }) At(20, function() e.Rate = 40 end) end
do local e = Em({ Rate = 40 }) At(20, function() e.Rate = 10 end) end
do local e = Em({ Rate = 0 }) At(20, function() e.Rate = 10 end) end
do local e = Em({ Rate = 0 }) At(5, function() e:Emit(1) end) At(20, function() e.Rate = 10 end) end
do local e = Em({ Rate = 10 }) On(function(t) e.Rate = 10 + 40 * t end) end
do local e = Em({ Rate = 40 }) On(function(t) e.Rate = math.max(0, 40 - 60 * t) end) end
do local e = Em({ Rate = 40 }) On(function(t, n) e.Rate = if n % 10 < 5 then 40 else 0 end) end
do local e = Em({ Rate = 40 }) On(function(t, n) e.Enabled = n % 10 < 5 end) end
do local e = Em({ Rate = 10, TimeScale = 0.5 }) At(20, function() e.TimeScale = 1 end) end
-- row 4: forces and speeds which change under a particle's way, one particle each
local function Way(o, n0, set) local e, p, at = Em(o) At(2, function() e:Emit(1) end) if n0 then At(n0, function() set(e, p, at) end) end return e, p, at end
Way({}, 20, function(e) e.Acceleration = V(12, 0, 0) end)
Way({ Acceleration = V(12, 0, 0) }, 20, function(e) e.Acceleration = V() end)
Way({}, 20, function(e) e.Drag = 6 end)
Way({ Drag = 6 }, 20, function(e) e.Drag = 0 end)
do local e = Way({}) On(function(t) e.Acceleration = V(24 * t, 0, 0) end) end
do local e = Way({}) On(function(t) e.Drag = 6 * t end) end
do local e, p, at = Way({ Speed = NR(1) }) On(function(t) e.LockedToPart = t > 0.33 p.CFrame = at + V(3 * t, 0, 0) end) end
do local e, p, at = Way({ Speed = NR(1), LockedToPart = true }) On(function(t) e.LockedToPart = t < 0.33 p.CFrame = at + V(3 * t, 0, 0) end) end
do local e, p, at = Way({ Speed = NR(1), LockedToPart = true }) local q = Part(V(0.05, 0.05, 0.05), at + V(3, 0, 0), { Transparency = 1 }) At(20, function() e.Parent = q end) end
do local e, p, at = Way({ Speed = NR(1) }) p.AssemblyLinearVelocity = V(3, 0, 0) e.VelocityInheritance = 1 end
do local e, p, at = Way({ Speed = NR(1), VelocityInheritance = 1 }) On(function(t) p.AssemblyLinearVelocity = V(3, 0, 0) p.CFrame = at end) end
do local e, p, at = Way({ Speed = NR(1), Acceleration = V(0, 5, 0), Drag = 2 }) On(function(t) e.TimeScale = 1 - t end) end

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
