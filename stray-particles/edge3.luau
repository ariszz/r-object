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
-- the step in which an emitter is switched off (step 10): does it count the Rate? Rate 2000, held in that step or later
Strict = true
Light("flat") Wall() Front()
local F = 10
local function Cell(way, o)
	local at = Next()
	for n = 6, 14 do Part(V(0.06, if n == F then 1.2 else 0.5, 0.05), at + V((n - F) * 0.8, -1.8, 0), { Color = C(200, 200, 200) }) end
	local p = Part(V(0.05, 0.05, 0.05), at, { Transparency = 1 })
	local e = New("ParticleEmitter", p, Set({ Texture = SQUARE, LightInfluence = 0, LightEmission = 0, Rate = 2000, Lifetime = NR(5), Speed = NR(0), SpreadAngle = Vector2.zero, Rotation = NR(0), RotSpeed = NR(0), Size = NS(0.7), Color = CS(C(255, 200, 80)) }, o))
	On(function(t, n) if n >= 6 then p.CFrame = CF(at + V((n - F) * 0.8, 0, 0)) else p.CFrame = CF(at + V(-4 * 0.8, 0, 0)) end way(n, e, p) end)
end
local function Steps(list, o) Cell(function(n, e, p) if list[n] then list[n](e, p) end end, o) end
local function on(e) e.Enabled = true end
local function off(e) e.Enabled = false end
local function one(e) e:Emit(1) end
-- row 1: lives of so long, off in step 10
for _, life in { 0.001, 0.005, 0.01, 0.015, 0.02, 0.03, 0.05, 0.1 } do Steps({ [F] = off }, { Lifetime = NR(life) }) end
Steps({}, { Lifetime = NR(0.001) }) Steps({}, { Lifetime = NR(0) }) Steps({ [F] = off }, { Lifetime = NR(0) }) Steps({ [F] = off })
-- row 2: one particle emitted k steps before, on in step 9, off in step 10
for _, k in { 1, 2, 3, 4 } do for _, life in { 0.001, 0.02, 5 } do Cell(function(n, e) if n == F - k then e:Emit(1) end if n == F - 1 then on(e) elseif n == F then off(e) end end, { Enabled = false, Lifetime = NR(life) }) end end
-- row 3: on for so many steps, nothing else
for k = 1, 4 do Steps({ [F - k] = on, [F] = off }, { Enabled = false }) end
Steps({ [F - 1] = on, [F] = function(e) one(e) off(e) end }, { Enabled = false })
Steps({ [F - 1] = on, [F] = function(e) one(e) e:Clear() off(e) end }, { Enabled = false })
Steps({ [F - 1] = on, [F] = function(e) off(e) e:Clear() one(e) end }, { Enabled = false })
Steps({ [F - 2] = on, [F - 1] = function(e) e:Clear() end, [F] = off }, { Enabled = false })
Steps({ [F - 2] = on, [F - 1] = off, [F] = on, [F + 1] = off }, { Enabled = false })
Steps({ [F - 1] = on, [F] = off, [F + 1] = on, [F + 2] = off }, { Enabled = false })
Steps({ [F - 1] = function(e) on(e) e:Clear() end, [F] = off }, { Enabled = false })
Steps({ [F] = function(e) off(e) e:Emit(0) e:Clear() end })
-- row 4: off and cleared, in other steps than 10, and with the part gone
for k = -3, 3 do Steps({ [F + k] = function(e) off(e) e:Clear() end }) end
Steps({ [F + 1] = function(e, p) p:Destroy() end }) Steps({ [F + 2] = function(e, p) p.Parent = nil end }) Steps({ [F + 3] = function(e, p) e:Destroy() end }) Steps({ [F - 1] = function(e, p) p:Destroy() end }) Steps({ [F - 2] = function(e, p) e.Parent = nil end })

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
