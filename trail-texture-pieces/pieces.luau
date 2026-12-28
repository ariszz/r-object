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
-- where the texture of a trail lies after a gap and after TextureLength or TextureMode changed: one change a cell, one step a drawn frame
Strict = true
Light("flat") Wall() Front()
local M = Enum.TextureMode
local STRIPE = "rbxasset://textures/ui/Input/DashedLine90.png" -- opaque in the first half of each repeat
local function Tr(mode, set, o, way)
	local at = CF(Next())
	way = way or function(n) return CF(n / 8 - 2.5, 0, 0) end
	local p = Part(V(0.05, 0.05, 0.05), at * way(1), { Transparency = 1 })
	local a, b = New("Attachment", p, { Position = V(0, 0.8, 0) }), New("Attachment", p, { Position = V(0, -0.8, 0) })
	local t = New("Trail", p, Set({ Attachment0 = a, Attachment1 = b, Lifetime = 20, LightInfluence = 0, Texture = STRIPE, TextureLength = 1, TextureMode = mode, Color = CS(C(255, 255, 255)), Transparency = NS(0), MinLength = 0.05 }, o))
	On(function(_, n) p.CFrame = at * way(n) if set then set(t, n) end end)
end
local function Gap(t, n) t.Enabled = n < 14 or n > 22 end
local function Gaps(t, n) t.Enabled = n % 13 < 8 end
local function Half(at) return function(t, n) if n == at then t.TextureLength = 0.5 end end end
local function To(at, mode, back) return function(t, n) if n == at then t.TextureMode = mode elseif n == back then t.TextureMode = M.Static end end end
local LONG, WAVE = { MinLength = 1 }, function(n) return CF(n / 8 - 2.5, 0, 0) * A(0, 0, n / 16) end
-- row 1: gaps
for _, mode in { M.Static, M.Wrap, M.Stretch } do Tr(mode, Gap) Tr(mode, Gaps) Tr(mode, Gap, { MaxLength = 2.6 }) Tr(mode, Gap, LONG) end
-- row 2: TextureLength of a Static one
Tr(M.Static, Half(20)) Tr(M.Static, function(t, n) t.TextureLength = 0.5 + n / 40 end) Tr(M.Static, Half(20), LONG) Tr(M.Static, Half(24), LONG) Tr(M.Static, function(t, n) t.TextureLength = 0.5 + n / 40 end, LONG)
Tr(M.Static, function(t, n) if n == 20 then t.TextureLength = 0.5 elseif n == 21 then t.TextureLength = 1 end end) Tr(M.Static, function(t, n) if n == 20 then t.TextureLength = 0.5 t.TextureLength = 1 end end)
Tr(M.Static, function(t, n) Gap(t, n) Half(18)(t, n) end) Tr(M.Static, function(t, n) Gap(t, n) Half(28)(t, n) end) Tr(M.Static, Half(20), { MaxLength = 2.6 }) Tr(M.Static, function(t, n) if n == 20 then t.TextureLength = -1 end end) Tr(M.Static, Half(20), { FaceCamera = true })
-- row 3: TextureMode becomes Static
for _, mode in { M.Wrap, M.Stretch } do
	local to = To(20, M.Static)
	Tr(mode, to) Tr(mode, to, LONG) Tr(mode, To(24, M.Static), LONG) Tr(mode, function(t, n) Gap(t, n) if n == 18 then t.TextureMode = M.Static end end) Tr(mode, function(t, n) Gap(t, n) if n == 28 then t.TextureMode = M.Static end end) Tr(mode, to, { MaxLength = 1.6 })
end
-- row 4: Static is left and comes back
for _, mode in { M.Wrap, M.Stretch } do
	Tr(M.Static, To(20, mode, 28)) Tr(M.Static, To(20, mode, 21)) Tr(M.Static, function(t, n) if n == 20 then t.TextureMode = mode t.TextureMode = M.Static end end) Tr(M.Static, To(20, mode)) Tr(M.Static, function(t, n) Gap(t, n) To(16, mode, 19)(t, n) end) Tr(mode, function(t, n) if n == 20 then t.TextureMode, t.TextureLength = M.Static, 0.5 end end)
end
-- row 5: the same with ends that go different ways
Tr(M.Static, Gap, nil, WAVE) Tr(M.Wrap, Gap, nil, WAVE) Tr(M.Stretch, Gap, nil, WAVE) Tr(M.Static, Half(20), nil, WAVE) Tr(M.Wrap, To(20, M.Static), nil, WAVE) Tr(M.Stretch, To(20, M.Static), nil, WAVE)
Tr(M.Static, Gap, { FaceCamera = true }, WAVE) Tr(M.Stretch, To(20, M.Static), { FaceCamera = true }, WAVE)
Tr(M.Static, function(t, n) if n == 20 then t.Enabled = false t.Enabled = true end end) Tr(M.Static, function(t, n) t.Enabled = n ~= 20 end) Tr(M.Stretch, function(t, n) t.Enabled = n ~= 20 end) Tr(M.Static, function(t, n) if n == 20 then t:Clear() end if n == 26 then t.TextureLength = 0.5 end end)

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
