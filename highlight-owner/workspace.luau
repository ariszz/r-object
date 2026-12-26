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

-- a Highlight in Workspace itself, without an Adornee: does it reach everything? One box has its own
Light("day")
Part(V(150, 90, 1), V(0, 0, -14), { Color = C(110, 120, 130) })
for _, old in workspace:GetChildren() do if old:IsA("Highlight") then old:Destroy() end end
local function Box(at) return Part(V(5, 5, 2), at, { Color = C(120, 170, 220) }) end
Box(V(-14, 0, 0)) local own = Box(V(0, 0, 0)) Box(V(14, 0, 0)).Parent = workspace
New("Highlight", own, { FillColor = C(60, 60, 255), OutlineColor = C(255, 255, 0), FillTransparency = 0.3 })
New("Highlight", workspace, { FillColor = C(255, 60, 40), OutlineColor = C(40, 255, 90), FillTransparency = 0.3 })
Cam(V(0, 0, 90), V(0, 0, 0), 42)
return "ok"
