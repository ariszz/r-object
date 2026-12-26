local V, C, CF = Vector3.new, Color3.fromRGB, CFrame.new
local Lighting = game:GetService("Lighting")
local old = workspace:FindFirstChild("Scene")
if old then old:Destroy() end
local model = Instance.new("Model")
model.Name = "Scene"
model.Parent = workspace
for _, child in Lighting:GetChildren() do child:Destroy() end
for _, child in workspace.CurrentCamera:GetChildren() do child:Destroy() end
Instance.new("Sky", Lighting)
-- "night": local lights alone; "day": sun, sky and ambient
local function Light(kind)
	local day = kind == "day"
	Lighting.Brightness, Lighting.GlobalShadows = if day then 3 else 0, true
	local ambient = if day then C(70, 70, 70) else C(0, 0, 0)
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
local function Part(size, at, options)
	local new = Instance.new("Part")
	new.Anchored, new.Material, new.Color = true, Enum.Material.SmoothPlastic, C(255, 255, 255)
	new.TopSurface, new.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
	new.Size, new.CFrame = size, if typeof(at) == "Vector3" then CF(at) else at
	Set(new, options)
	new.Parent = model
	return new
end
local function Lamp(at, options, kind)
	local carrier = Part(V(0.2, 0.2, 0.2), at, { Transparency = 1, CastShadow = false })
	local light = Instance.new(kind or "PointLight")
	light.Shadows = false
	Set(light, options)
	light.Parent = carrier
	return light
end
local function Cam(eye, target, fov)
	local camera = workspace.CurrentCamera
	camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, fov
	camera.CFrame = CFrame.lookAt(eye, target)
end
local tags = {}
local function Tag(name, at) table.insert(tags, { name, at }) end
local function New(class, parent, options)
	local new = Instance.new(class)
	Set(new, options)
	new.Parent = parent
	return new
end
local function Done()
	local camera, out = workspace.CurrentCamera, {}
	local size = camera.ViewportSize
	for _, tag in tags do
		local p = camera:WorldToViewportPoint(tag[2])
		table.insert(out, string.format("%s %.5f %.5f", (string.gsub(tag[1], " ", "_")), p.X / size.X, p.Y / size.Y))
	end
	return table.concat(out, "\n")
end

-- which Highlight a part shows where several reach it, and which part's shows where highlighted ones overlap
Light("day")
Part(V(150, 90, 1), V(0, 0, -14), { Color = C(110, 120, 130) })
local AOT, OCC = Enum.HighlightDepthMode.AlwaysOnTop, Enum.HighlightDepthMode.Occluded
local R, B, P = { C(255, 60, 40), C(40, 255, 90) }, { C(60, 60, 255), C(255, 255, 0) }, { C(255, 60, 255), C(255, 255, 255) }

local function HL(on, look, o) local h = New("Highlight", nil, { FillColor = look[1], OutlineColor = look[2], FillTransparency = 0.3, OutlineTransparency = 0, DepthMode = OCC }) Set(h, o) h.Parent = on return h end
local function Box(at, parent, size) local p = Part(size or V(5, 5, 2), at, { Color = C(120, 170, 220) }) if parent then p.Parent = parent end return p end
local function At(i) return V(((i - 1) % 8 - 3.5) * 14, 24 - ((i - 1) // 8) * 12, 0) end
local function Group(parent) return New("Model", parent or model) end
local NONE = { FillTransparency = 1, OutlineTransparency = 1 }
local function Two(at, back, front) HL(Box(at + V(-1.5, -1, 0)), R, back) HL(Box(at + V(1.5, 1, 4)), B, front) end
local function Nest(at, outer, inner, parent)
	local m = Group(parent) Box(at + V(-1, -1, 0), m) local p = Box(at + V(1, 1, 2), m)
	if outer then HL(m, R, outer) end
	if inner then HL(p, B, inner) end
	return m, p
end
local function Adorned(at, parent) local m = Group(parent) local p = Box(at, m) HL(p, R) HL(m, B, { Adornee = p }) return m end
local function Before(at, parent) local m = Group(parent) local h = HL(m, B) local p = Box(at, m) HL(p, R) h.Adornee = p return m end
local cases = {
	-- several on one part
	function(at) local p = Box(at) HL(p, R) HL(p, B) end,
	function(at) local p = Box(at) HL(p, B) HL(p, R) end,
	function(at) local p = Box(at) HL(p, R) HL(p, B, { Enabled = false }) end,
	function(at) local p = Box(at) HL(p, B, { Enabled = false }) HL(p, R) end,
	function(at) local p = Box(at) HL(p, R) HL(p, B) HL(p, P) end,
	function(at) local p = Box(at) local second, first = HL(nil, B), HL(nil, R) first.Parent = p second.Parent = p end,
	function(at) local p = Box(at) local a = HL(p, R) HL(p, B) a.Parent = nil a.Parent = p end,
	function(at) local p = Box(at) local a = HL(p, R, { Enabled = false }) HL(p, B) a.Enabled = true end,
	-- by Adornee
	function(at) Adorned(at) end,
	function(at) Before(at) end,
	function(at) local m = Group() local p = Box(at, m) HL(m, R, { Adornee = p }) HL(m, B, { Adornee = p }) end,
	function(at) local m = Group() local p = Box(at, m) local a, b = HL(m, R), HL(m, B) b.Adornee = p a.Adornee = p end,
	function(at) local m = Adorned(at) m:Clone().Parent = model m:Destroy() end,
	function(at) local m = Before(at) m:Clone().Parent = model m:Destroy() end,
	function(at) local m, p = Nest(at, {}) HL(model, B, { Adornee = p }) end,
	function(at) local m, p = Nest(at, nil, {}) HL(model, R, { Adornee = m }) end,
	-- by level
	function(at) Nest(at, {}, {}) end,
	function(at) Nest(at, nil, {}, nil) HL(model:GetChildren()[#model:GetChildren()], R) end,
	function(at) local g = Group() HL(g, P) Nest(at, {}, {}, g) Box(at + V(-3, 2, -2), g) end,
	function(at) Nest(at, {}, { Enabled = false }) end,
	function(at) Nest(at, {}, NONE) end,
	function(at) Nest(at, { Enabled = false }, {}) end,
	function(at) local m, p = Nest(at, {}) HL(p, B, { Adornee = m }) end,
	function(at) local m, p = Nest(at, {}) local a = New("Folder", m) p.Parent = a HL(a, B) end,
	-- by depth
	function(at) Two(at, { DepthMode = AOT }, {}) end,
	function(at) Two(at, {}, { DepthMode = AOT }) end,
	function(at) Two(at, { DepthMode = AOT }, { Enabled = false }) end,
	function(at) Two(at, { DepthMode = AOT }, NONE) end,
	function(at) Two(at, { DepthMode = AOT }, { FillTransparency = 1, OutlineTransparency = 1, DepthMode = AOT }) end,
	function(at) Two(at, { DepthMode = AOT }, {}) Box(at + V(0, 0, 7), nil, V(4, 9, 1)) end,
	function(at) Two(at, {}, { DepthMode = AOT }) Box(at + V(0, 0, 7), nil, V(4, 9, 1)) end,
	function(at) Two(at, { DepthMode = AOT }, { Enabled = false }) Box(at + V(0, 0, 7), nil, V(4, 9, 1)) end,
	function(at) Nest(at, { DepthMode = AOT }, {}) Box(at + V(0, 0, 7), nil, V(4, 9, 1)) end,
	function(at) Nest(at, {}, { DepthMode = AOT }) Box(at + V(0, 0, 7), nil, V(4, 9, 1)) end,
	function(at) Nest(at, { DepthMode = AOT }, { DepthMode = AOT }) Box(at + V(0, 0, 7), nil, V(4, 9, 1)) end,
	function(at) Two(at, {}, { Enabled = false }) end,
	function(at) HL(Box(at + V(-1.5, -1, 0)), R, { DepthMode = AOT }) HL(Part(V(5, 5, 2), at + V(1.5, 1, 4), { Transparency = 0.5 }), B) end,
	function(at) HL(Box(at + V(-1.5, -1, 0)), R, { DepthMode = AOT }) HL(Part(V(5, 5, 2), at + V(1.5, 1, 4), { Transparency = 0.5, Material = Enum.Material.Glass }), B) end,
	function(at) HL(Box(at + V(-1.5, -1, 0)), R) HL(Part(V(5, 5, 2), at + V(1.5, 1, 4), { Transparency = 0.5, Material = Enum.Material.Glass }), B) end,
	function(at) HL(Box(at + V(-1.5, -1, 0)), R) HL(Part(V(5, 5, 2), at + V(1.5, 1, 4), { Transparency = 0.5, Material = Enum.Material.Glass }), B, { Enabled = false }) end,
}
for i, make in cases do make(At(i)) end
Cam(V(0, 0, 90), V(0, 0, 0), 42)
return "ok"
