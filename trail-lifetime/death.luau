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
-- one step a drawn frame; every part goes an eighth of a stud a step to the right
Strict = true
Light("flat") Wall() Front()
local M = Enum.TextureMode
local S, WR, ST = M.Static, M.Wrap, M.Stretch
local STRIPE = "rbxasset://textures/ui/Input/DashedLine90.png" -- opaque in the first half of each repeat
local function Way(n) return CF(n / 8 - 2.5, 0, 0) end
local function Tr(o, set, way, base)
	local at = CF(Next())
	way = way or Way
	local p = Part(V(0.05, 0.05, 0.05), at * way(1), { Transparency = 1 })
	local a, b = New("Attachment", p, { Position = V(0, 0.8, 0) }), New("Attachment", p, { Position = V(0, -0.8, 0) })
	local t = New("Trail", p, { Attachment0 = a, Attachment1 = b, Lifetime = 20, LightInfluence = 0, TextureLength = 1, Color = CS(C(255, 255, 255)), Transparency = NS(0), MinLength = 0.05 })
	Set(t, o)
	On(function(_, n) p.CFrame = at * way(n) if set then set(t, n, p, a, b) end end)
end
local function At(steps) return function(t, n) if steps[n] then Set(t, steps[n]) end end end -- [step] = the properties set then
local function Tex(mode, o) return Set({ Texture = STRIPE, TextureMode = mode }, o) end
local function Rest(n) return Way(if n < 14 then n elseif n < 26 then 14 else n - 12) end -- stands still from step 14 to 26
local function Stop(n) return Way(math.min(n, 20)) end
local function Wave(n) return Way(n) * A(0, 0, n / 16) end
local OFF, ONN = { Enabled = false }, { Enabled = true }
local function L(life) return { Lifetime = life } end
-- when a point of a Trail goes and how old it looks, after its Lifetime was set. Taken about 1, 5 and 7.5 s after step 40
local LOOKS = {
	{ Transparency = NS(0, 1) },
	{ Color = CS({ ColorSequenceKeypoint.new(0, C(255, 60, 60)), ColorSequenceKeypoint.new(0.24, C(255, 60, 60)), ColorSequenceKeypoint.new(0.26, C(60, 255, 60)), ColorSequenceKeypoint.new(0.49, C(60, 255, 60)), ColorSequenceKeypoint.new(0.51, C(80, 80, 255)), ColorSequenceKeypoint.new(0.74, C(80, 80, 255)), ColorSequenceKeypoint.new(0.76, C(255, 255, 60)), ColorSequenceKeypoint.new(1, C(255, 255, 60)) }) },
}
for _, look in LOOKS do
	local function Life(x) return Set(table.clone(look), L(x)) end
	Tr(Life(6))
	Tr(Life(9))
	Tr(Life(20))
	Tr(Life(6), At { [20] = L(20) })
	Tr(Life(6), At { [20] = L(9) })
	Tr(Life(9), At { [20] = L(6) })
	Tr(Life(20), At { [20] = L(6) })
	Tr(Life(20), At { [20] = L(6), [21] = L(20) })
	Tr(Life(20), At { [20] = L(6), [30] = L(20) })
	Tr(Life(20), function(t, n) if n == 20 then t.Lifetime = 6 t.Lifetime = 20 end end)
	Tr(Life(6), function(t, n) if n == 20 then t.Lifetime = 20 t.Lifetime = 6 end end)
	Tr(Life(6), At { [40] = L(20) })
end
local X = LOOKS[1]
local function Life(x, o) return Set(Set(table.clone(X), L(x)), o) end
-- row 3
Tr(Life(6, { MinLength = 0.9 }), At { [20] = L(20) })
Tr(Life(6, { MinLength = 0.9 }), At { [24] = L(20) })
Tr(Life(6), At { [14] = OFF, [18] = L(20), [23] = ONN })
Tr(Life(6), At { [30] = OFF, [35] = L(20) })
Tr(Life(6), function(t, n) if n == 14 then t.Enabled = false t.Lifetime = 20 elseif n == 23 then t.Enabled = true end end)
Tr(Life(6), function(t, n) if n == 14 then t.Enabled = false elseif n == 23 then t.Enabled = true t.Lifetime = 20 end end)
Tr(Life(6), At { [20] = L(20) }, Rest)
Tr(Life(6), At { [25] = L(20) }, Stop)
Tr(Life(6), function(t, n) t.Lifetime = 6 + n / 10 end)
Tr(Life(10), function(t, n) t.Lifetime = 10 - n / 10 end)
Tr(Life(6, { MinLength = 0 }), At { [20] = L(20) })
Tr(Life(6, { MinLength = 2 }), At { [32] = L(20) })
-- row 4
Tr(Set(Tex(S), L(6)), At { [20] = L(20) })
Tr(Set(Tex(ST), L(6)), At { [20] = L(20) })
Tr(Set(Tex(WR), L(6)), At { [20] = L(20) })
Tr(Life(6, { MaxLength = 1.55 }), At { [35] = L(20) })
Tr(Life(6, { WidthScale = NS(0, 1) }), At { [20] = L(20) })
Tr(Life(20), At { [14] = OFF, [18] = L(6), [23] = ONN, [30] = L(20) })
Tr(Life(9), At { [10] = L(6), [30] = L(9) })
Tr(Life(6), At { [10] = L(9), [20] = L(20) })
Tr(Life(20), At { [10] = L(9), [20] = L(6), [30] = L(20) })
Tr(Life(6), At { [20] = L(20), [21] = L(6) })
Tr(Life(6), At { [1] = L(20) })
Tr(Life(6), At { [2] = L(20) })

-- one Step a frame until Context.Hold, then every emitter and beam stands still
local RunService = game:GetService("RunService")
local out, n, hold, clock, longest = { done = false, longest = 0, frames = {} }, 0, Context.Hold or 60, 0, 0
local camera = workspace.CurrentCamera
out.at, out.fov = camera.CFrame, camera.FieldOfView
if Track then Track(0, 0, out) end
out.steps = {}
local gui = Instance.new("ScreenGui") gui.Name, gui.IgnoreGuiInset, gui.Parent = "Stamp", true, game:GetService("Players").LocalPlayer.PlayerGui
local label = Instance.new("TextLabel", gui)
label.Size, label.Position, label.TextSize, label.BackgroundTransparency, label.TextColor3, label.Font = UDim2.fromOffset(900, 60), UDim2.fromOffset(40, 1000), 44, 1, Color3.new(1, 1, 1), Enum.Font.Code
label.TextXAlignment = Enum.TextXAlignment.Left
out.stamp = game:GetService("RunService").RenderStepped:Connect(function()
	if out.steps[hold] and not label:GetAttribute("Steps") then
		local all = {}
		for step = 2, hold do table.insert(all, string.format("%.4f", out.steps[step] - out.steps[2] + 1 / 60)) end
		label:SetAttribute("Steps", table.concat(all, " "))
	end
	if out.steps[2] then label.Text = string.format("%.4f s, last step %.4f s", os.clock() - out.steps[2] + 1 / 60, (out.steps[hold] or os.clock()) - out.steps[2] + 1 / 60) end
end)
Step(1) -- Studio draws no frame before the first step; r-object records one, so it must not differ
local connection
local function stop() if connection then connection:Disconnect() end end
local first, ticks = true, 0
local last = os.clock()
connection = (if RunService:IsServer() then RunService.Heartbeat else RunService.RenderStepped):Connect(function(dt)
	-- Strict: exactly one step a drawn frame, each a 60th of a second or a little more
	if Strict then while os.clock() - last < 1 / 60 do end last = os.clock() ticks += 1 if n < hold and ticks % (Context.Every or 1) == 0 then n += 1 Step(n) out.steps[n] = last end clock = n / 60 end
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
