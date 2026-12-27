-- a big particle with a lamp beside each texel, the offset one of four by the quadrant of the picture; steps through sets, each marked in the corner by a level of 12 * k
return function(o, sets, step)
local V, C = Vector3.new, Color3.fromRGB
local Lighting = game:GetService("Lighting")
local half, back, range, brightness, at = o.half or 250, o.back or 200, o.range or 8, o.brightness or 0.5, o.at or V()
local size = o.texel or half / 4
for _, n in { "Scene" } do local old = workspace:FindFirstChild(n) if old then old:Destroy() end end
local gui = game.StarterGui:FindFirstChild("Mark") if gui then gui:Destroy() end
gui = Instance.new("ScreenGui") gui.Name = "Mark" gui.IgnoreGuiInset = true gui.Parent = game.StarterGui
local mark = Instance.new("Frame") mark.BorderSizePixel = 0 mark.Size = UDim2.fromOffset(60, 60) mark.Position = UDim2.new(0, 0, 1, -60) mark.BackgroundColor3 = C(0,0,0) mark.Parent = gui
local model = Instance.new("Model") model.Name = "Scene" model.Parent = workspace
for _, child in Lighting:GetChildren() do child:Destroy() end
Lighting.Brightness, Lighting.GlobalShadows, Lighting.Ambient, Lighting.OutdoorAmbient = 0, true, C(0,0,0), C(0,0,0)
Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale, Lighting.ClockTime, Lighting.GeographicLatitude = 0, 0, 14.5, 0
Lighting.ExposureCompensation, Lighting.FogEnd = 0, 100000
local function Part(p) local q = Instance.new("Part") q.Anchored, q.CastShadow, q.Transparency, q.Size, q.Position, q.CanCollide = true, false, 1, V(0.05,0.05,0.05), p, false q.Parent = model return q end
local e = Instance.new("ParticleEmitter")
e.Enabled, e.Rate, e.Speed, e.Lifetime, e.Size, e.Transparency = false, 0, NumberRange.new(0), NumberRange.new(200), NumberSequence.new(half), NumberSequence.new(0)
e.Texture, e.Color, e.LockedToPart, e.LightInfluence = "rbxasset://textures/SelfView/whiteRect.png", ColorSequence.new(C(255,255,255)), true, 1
e.Parent = Part(at) e:Emit(1)
local eye = at + V(0, 0, back)
local c = workspace.CurrentCamera
c.CameraType = Enum.CameraType.Scriptable
c.FieldOfView = o.fov or math.min(120, 2 * math.deg(math.atan(half / back)) * 1.04)
c.CFrame = CFrame.lookAt(eye, at)
local lamps = {}
for i = 0, 7 do for j = 0, 7 do
	local l = Instance.new("PointLight") l.Shadows, l.Range, l.Brightness, l.Color = false, range, brightness, C(255,255,255)
	l.Parent = Part(at + V((i - 3.5) * size, (3.5 - j) * size, 0))
	table.insert(lamps, { part = l.Parent, i = i, j = j })
end end
task.spawn(function()
	for k, set in sets do
		if model.Parent ~= workspace then return end
		if set.back then
			c.FieldOfView = math.min(120, 2 * math.deg(math.atan(half / set.back)) * 1.04)
			c.CFrame = CFrame.lookAt(at + V(0, 0, set.back), at)
		end
		if set.eye then
			c.FieldOfView = set.fov or 120
			c.CFrame = CFrame.lookAt(at + set.eye, at + set.eye - V(0, 0, 100))
		end
		for _, l in lamps do
			local s = set.same or set[(if l.i > 3 then 1 else 0) + (if l.j > 3 then 2 else 0) + 1]
			-- mirrored about the middle, so that a texel and its mirror image read alike
			l.part.Position = if set.same then at + V((l.i - 3.5) * size, (3.5 - l.j) * size, 0) + set.same else at + V((l.i - 3.5) * size + (if l.i > 3 then s.X else -s.X), (3.5 - l.j) * size + (if l.j > 3 then -s.Y else s.Y), s.Z)
		end
		mark.BackgroundColor3 = C(0,0,0)
		task.wait(step * 0.4)
		mark.BackgroundColor3 = C(12 * k, 12 * k, 12 * k)
		task.wait(step * 0.6)
	end
	mark.BackgroundColor3 = C(255,255,255)
end)
return "started"
end
