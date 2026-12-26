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

-- what a Highlight reaches from its parent or its Adornee: each case one Highlight and what holds the box
Light("day")
Part(V(150, 90, 1), V(0, 0, -14), { Color = C(110, 120, 130) })
local AOT, OCC = Enum.HighlightDepthMode.AlwaysOnTop, Enum.HighlightDepthMode.Occluded
local R, B, P = { C(255, 60, 40), C(40, 255, 90) }, { C(60, 60, 255), C(255, 255, 0) }, { C(255, 60, 255), C(255, 255, 255) }

local function HL(on, look, o) local h = New("Highlight", nil, { FillColor = look[1], OutlineColor = look[2], FillTransparency = 0.3, OutlineTransparency = 0, DepthMode = OCC }) Set(h, o) h.Parent = on return h end
local function Box(at, parent, size) local p = Part(size or V(5, 5, 2), at, { Color = C(120, 170, 220) }) if parent then p.Parent = parent end return p end
local function At(i) return V(((i - 1) % 8 - 3.5) * 14, 24 - ((i - 1) // 8) * 12, 0) end
local function Group(parent) return New("Model", parent or model) end
local NONE = { FillTransparency = 1, OutlineTransparency = 1 }
local function Hold(class, at, parent) local h = New(class, parent or model) Box(at, h) return h end
local function Under(class) return function(at) HL(Hold(class, at), R) end end
local function Adornee(class) return function(at) HL(model, R, { Adornee = Hold(class, at) }) end end
local far = V(3, 3, 3)
local cases = {
	Under("Model"), Under("Folder"), Under("Tool"), Under("Accessory"), Under("Configuration"), Under("WorldModel"), Under("Actor"), Under("Hat"),
	Adornee("Model"), Adornee("Folder"), Adornee("Tool"), Adornee("Accessory"), Adornee("Configuration"), Adornee("WorldModel"), Adornee("Actor"), Adornee("Attachment"),
	-- a part's own parts, and those in a Folder, an Accessory or a Model under it
	function(at) local p = Box(at, nil, V(3, 3, 1)) Box(at + far, p, V(3, 3, 1)) HL(p, R) end,
	function(at) local p = Box(at, nil, V(3, 3, 1)) Box(at + far, New("Folder", p), V(3, 3, 1)) HL(p, R) end,
	function(at) local p = Box(at, nil, V(3, 3, 1)) Box(at + far, New("Accessory", p), V(3, 3, 1)) HL(p, R) end,
	function(at) local p = Box(at, nil, V(3, 3, 1)) Box(at + far, New("Model", p), V(3, 3, 1)) HL(p, R) end,
	function(at) local m = Group() Box(at, m, V(3, 3, 1)) Box(at + far, New("Folder", m), V(3, 3, 1)) HL(m, R) end,
	function(at) local m = Group() Box(at, m, V(3, 3, 1)) Box(at + far, New("Accessory", m), V(3, 3, 1)) HL(m, R) end,
	-- a Highlight on what holds it, one level nearer than the Model's
	function(at) local m = Group() Box(at, m, V(3, 3, 1)) local a = New("Accessory", m) Box(at + far, a, V(3, 3, 1)) HL(m, R) HL(a, B) end,
	function(at) local m = Group() Box(at, m, V(3, 3, 1)) local a = New("Tool", m) Box(at + far, a, V(3, 3, 1)) HL(m, R) HL(a, B) end,
	function(at) local m = Group() Box(at, m, V(3, 3, 1)) local a = New("Folder", m) Box(at + far, a, V(3, 3, 1)) HL(m, R) HL(m, B, { Adornee = a }) end,
	function(at) local p = Box(at, nil, V(3, 3, 1)) local q = Box(at + far, p, V(3, 3, 1)) HL(p, R) HL(q, B) end,
	function(at) local p = Box(at, nil, V(3, 3, 1)) local q = Box(at + far, p, V(3, 3, 1)) HL(q, B) HL(p, R) end,
	-- the Highlight stands in a Folder in the Model, or nowhere near
	function(at) local m = Group() Box(at, m) HL(New("Folder", m), R) end,
	function(at) local m = Group() local p = Box(at, m) HL(New("Folder", p), R) end,
	function(at) local p = Box(at) HL(New("Folder", model), R, { Adornee = p }) end,
	function(at) local p = Box(at) HL(game:GetService("Lighting"), R, { Adornee = p }) end,
	function(at) local p = Box(at) HL(game:GetService("ReplicatedStorage"), R, { Adornee = p }) end,
	-- an Adornee somewhere else than the parent
	function(at) local p, q = Box(at, nil, V(3, 3, 1)), Box(at + far, nil, V(3, 3, 1)) HL(p, R, { Adornee = q }) end,
	function(at) local p, q = Box(at, nil, V(3, 3, 1)), Box(at + far, nil, V(3, 3, 1)) HL(p, B) HL(p, R, { Adornee = q }) end,
	-- four levels, the Highlights made from the inside out
	function(at) local a = Group() local b = Group(a) local c = Group(b) Box(at + V(-2, -2, 0), a) Box(at, b) local p = Box(at + V(2, 2, 2), c) HL(p, B, { Enabled = false }) HL(c, P) HL(b, B) HL(a, R) end,
	function(at) local a = Group() local b = Group(a) local c = Group(b) Box(at + V(-2, -2, 0), a) Box(at, b) Box(at + V(2, 2, 2), c) HL(c, P, { Adornee = b }) HL(a, R) end,
}
for i, make in cases do make(At(i)) end
Cam(V(0, 0, 90), V(0, 0, 0), 42)
return "ok"
