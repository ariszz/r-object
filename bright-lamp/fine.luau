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
local VAR = Context.Hold or 1
local PF, FM, FL, MAT, NID, PO, TM = Enum.ParticleOrientation, Enum.ParticleFlipbookMode, Enum.ParticleFlipbookLayout, Enum.Material, Enum.NormalId, Enum.ParticleOrientation, Enum.TextureMode
local GLOW, SMOKE = "rbxasset://textures/glow.png", "rbxasset://textures/particles/smoke_main.dds"
local function NSK(...) local k = {} for _, p in { ... } do table.insert(k, NumberSequenceKeypoint.new(p[1], p[2], p[3] or 0)) end return NumberSequence.new(k) end
local function Dot(at) return Part(V(0.05, 0.05, 0.05), at, { Transparency = 1 }) end
-- one square standing still, made in step 1
local function Still(at, o, parent)
	local p = parent or Dot(at)
	local e = New("ParticleEmitter", p, Set({ Texture = DISC, LightInfluence = 0, LightEmission = 0, Rate = 0, Lifetime = NR(19), Speed = NR(0), SpreadAngle = Vector2.zero, Rotation = NR(0), RotSpeed = NR(0), Size = NS(1.5), Transparency = NS(0), Color = CS(C(255, 200, 80)) }, o))
	On(function(t, n) if n == 1 then e:Emit(1) end end)
	return e, p
end
local function Beam(at, half, o)
	local p = Dot(at)
	local a, b = New("Attachment", p, { Position = V(-half, 0, 0) }), New("Attachment", p, { Position = V(half, 0, 0) })
	return New("Beam", p, Set({ Attachment0 = a, Attachment1 = b, Width0 = 1.5, Width1 = 1.5, FaceCamera = true, Segments = 10, LightInfluence = 0, LightEmission = 0, Texture = "", TextureLength = 1, TextureMode = TM.Stretch, TextureSpeed = 0, Color = CS(C(255, 200, 80)), Transparency = NS(0) }, o)), p, a, b
end
local Track, KeepLive, Strict, Index
-- 56 x 24 small squares over the edge of one lamp's light, which goes from nothing (lower right) to its most (upper left); a steady sun in the other two colours, more of the second by the ambient. Index: 1-5 the sun, +10 a brighter lamp (3000), +20 the lamp green, +30 blue
Light("night") Wall(C(0, 0, 0)) Cam(V(0, 100, 130), V(0, 100, 0), 6.6)
Lighting.ExposureCompensation = 0
local kind = VAR // 10
local main = if kind == 2 then 2 elseif kind == 3 then 3 else 1
local function Turn(a, b, c) local v = { b, c } table.insert(v, main, a) return C(v[1], v[2], v[3]) end
Lighting.OutdoorAmbient = Turn(0, 0, 255) Lighting.Ambient = Lighting.OutdoorAmbient
for x = 0, 55 do for y = 0, 23 do
	Still(V((x - 27.5) * 0.55, 100 + (y - 11.5) * 0.55, 0), { Texture = DISC, Size = NS(0.06), Color = CS(Turn(24, 255, 200)), LightInfluence = 1 })
end end
New("PointLight", Dot(V(-53, 125, 5)), { Brightness = if kind == 1 then 3000 else 150, Range = 60, Color = Turn(255, 0, 0), Shadows = false })
Lighting.Brightness = ({ 0.6, 1, 1.5, 2.2, 3 })[VAR % 10]

-- one Step a frame until Context.Hold, then every emitter and beam stands still
local RunService = game:GetService("RunService")
local out, n, hold, clock, longest = { done = false, longest = 0, frames = {} }, 0, Context.Hold or 60, 0, 0
local camera = workspace.CurrentCamera
out.at, out.fov = camera.CFrame, camera.FieldOfView
out.Index = Index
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
		if not KeepLive then for _, d in model:GetDescendants() do if d:IsA("ParticleEmitter") or d:IsA("Fire") or d:IsA("Smoke") or d:IsA("Sparkles") then (d :: any).TimeScale = 0 elseif d:IsA("Beam") then d.TextureSpeed = 0 end end end
		out.elapsed, out.done = clock, true
	end
end)
pcall(function() _G.MotionStop = stop end)
return out

end
