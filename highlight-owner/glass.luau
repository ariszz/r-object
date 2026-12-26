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

-- Glass at Transparency 1 before stripes, with Highlights that draw nothing, by what they are on; 6 to a row, as in cases below
Light("day")
Part(V(150, 90, 1), V(0, 0, -14), { Color = C(110, 120, 130) })
for i = -9, 9 do Part(V(3, 80, 1), V(i * 6, 0, -13), { Color = if i % 2 == 0 then C(230, 120, 60) else C(60, 200, 120) }) end
local clear = { FillTransparency = 1, OutlineTransparency = 1 }
local off = { Enabled = false }
local red = { FillColor = C(255, 60, 40), FillTransparency = 0.5 }
local function HL(on, o) return Set(New("Highlight", on, { DepthMode = Enum.HighlightDepthMode.Occluded }), o) end
local function At(i) return V(((i - 1) % 6 - 2.5) * 18, 21 - ((i - 1) // 6) * 14, 0) end
local function Ball(at, parent, o)
	local p = Part(V(9, 9, 9), at, Set({ Shape = Enum.PartType.Ball, Material = Enum.Material.Glass, Transparency = 1, Color = C(200, 220, 255) }, o))
	p.Parent = parent or model
	return p
end
local function In(class, at, h) local new = New(class, model) if class == "Part" then Set(new, { Anchored = true, Transparency = 1, Size = V(1, 1, 1), CFrame = CF(at) }) end Ball(at, new) if h then HL(new, h) end end
local cases = {
	function(at) Ball(at, nil, { Transparency = 0.5 }) end,
	function(at) Ball(at) end,
	function(at) HL(Ball(at), clear) end,
	function(at) HL(Ball(at), off) end,
	function(at) HL(Ball(at), red) end,
	function(at) HL(Ball(at, nil, { Transparency = 0.99 }), clear) end,
	function(at) In("Model", at) end,
	function(at) In("Model", at, clear) end,
	function(at) In("Model", at, off) end,
	function(at) In("Model", at, red) end,
	function(at) In("Folder", at, clear) end,
	function(at) In("Folder", at, off) end,
	function(at) In("Folder", at, red) end,
	function(at) In("Part", at, clear) end,
	function(at) In("Part", at, off) end,
	function(at) In("Part", at, red) end,
	function(at) HL(Ball(at, nil, { Transparency = 0.99 }), off) end,
	function(at) Ball(at, nil, { Transparency = 0.99 }) end,
}
for i, make in cases do make(At(i)) end
Cam(V(0, 0, 90), V(0, 0, 0), 42)
return "ok"
