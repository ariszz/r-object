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

-- far from the origin: every side a white image that is clear over most of it
Light("day")
Lighting:ClearAllChildren()
Lighting.ClockTime, Lighting.Brightness, Lighting.Ambient, Lighting.OutdoorAmbient = 12, 0, C(0, 0, 0), C(0, 0, 0)
New("Sky", Lighting, { CelestialBodiesShown = false, StarCount = 0, SkyboxFt = "rbxasset://textures/ui/Controls/XboxController/Thumbstick2@2x.png", SkyboxBk = "rbxasset://textures/ui/Controls/XboxController/Thumbstick2@2x.png", SkyboxLf = "rbxasset://textures/ui/Controls/XboxController/Thumbstick2@2x.png", SkyboxRt = "rbxasset://textures/ui/Controls/XboxController/Thumbstick2@2x.png", SkyboxUp = "rbxasset://textures/ui/Controls/XboxController/Thumbstick2@2x.png", SkyboxDn = "rbxasset://textures/ui/Controls/XboxController/Thumbstick2@2x.png" })
for i, m in { "Metal", "Glass", "SmoothPlastic", "SmoothPlastic", "Foil", "Plastic" } do Part(V(7, 7, 7), V(6000 + (i - 3.5) * 9, 300, 4970), { Shape = Enum.PartType.Ball, Material = Enum.Material[m], Color = C(200, 200, 200), Reflectance = if i == 3 then 1 else 0 }) end
Cam(V(6000, 300, 5000), V(6000, 300, 4970), 60)
return "ok"
