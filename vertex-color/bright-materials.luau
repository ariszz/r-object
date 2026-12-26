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
-- VertexColor past 1 on other looks: ForceField, faded, one channel only, lit by day values; row 5: clones destroyed after 6 to 58 steps, row 6: emitters destroyed or unparented
Light("flat") Wall() Front()
local K = { 0.5, 1, 1.5, 2, 2.5, 3, 4, 5, 7, 9, 12, -2 }
local function Mesh(id, o) local p = Part(V(1, 1, 1), Next(), { Color = C(210, 120, 60) }) Set(p, o) local k = if id == QUAD then 1024 elseif id == BALL then 171.26 else 1.2 return p, New("SpecialMesh", p, { MeshType = Enum.MeshType.FileMesh, MeshId = id, TextureId = BOOM, Scale = V(4, 4, if id == QUAD then k else 4) / k, Offset = if id == QUAD then V(-2, -2, 0) else V() }) end
for _, k in K do local _, m = Mesh(BALL, { Material = Enum.Material.ForceField }) m.VertexColor = V(k, k * 0.4, k * 0.1) end
for _, k in K do local _, m = Mesh(BALL, { Transparency = 0.5 }) m.VertexColor = V(k * 0.1, k * 0.4, k) end
for _, k in K do local _, m = Mesh(HEAD, { Material = Enum.Material.Neon }) m.VertexColor = V(k, k * 0.2, k * 0.1) end
for _, k in K do local _, m = Mesh(BALL, { Transparency = 0.02 }) m.VertexColor = V(k, 0.2, 0.2) end
local function Src() local p = Part(V(0.05, 0.05, 0.05), Next(), { Transparency = 1 }) return p, New("ParticleEmitter", p, { Texture = SQUARE, LightInfluence = 0, Rate = 0, Lifetime = NR(3), Speed = NR(3), SpreadAngle = Vector2.zero, Rotation = NR(0), RotSpeed = NR(0), Size = NS(1), Color = CS(C(255, 200, 80)) }) end
for i = 1, 12 do
	local p, e = Src() local c p.Parent = nil
	On(function(t, n) if n == 2 then c = p:Clone() c.Parent = model if i > 6 then c.ParticleEmitter:Emit(3) else c.ParticleEmitter.Rate, c.ParticleEmitter.Enabled = 30, true end end if n == ({ 8, 15, 25, 38, 40, 60 })[(i - 1) % 6 + 1] then c:Destroy() end end)
end
for i = 1, 12 do
	local p, e = Src()
	On(function(t, n)
		if n == 2 then e:Emit(3) end if n == 20 then
			if i == 1 then e:Destroy() elseif i == 2 then e.Parent = nil elseif i == 3 then p.Parent = nil elseif i == 4 then e.Enabled = false elseif i == 5 then p.Transparency = 0 elseif i == 6 then e.Texture = ARROW elseif i == 7 then e.Lifetime = NR(0.2) elseif i == 8 then e.Speed = NR(9) elseif i == 9 then e.Brightness = 4 elseif i == 10 then e.LightEmission = 1 elseif i == 11 then e.ZOffset = -20 elseif i == 12 then e.Color = CS(C(80, 160, 255)) end
		end
		if n == 22 and i == 2 then e.Parent = p end if n == 22 and i == 3 then p.Parent = workspace end
	end)
end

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
