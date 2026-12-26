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

-- how a material tiles on a mesh with Scale and Offset: part Size, Scale, Offset, each over the plain part at the drawn size
Light("day")
Part(V(170, 110, 1), V(0, 0, -14), { Color = C(110, 120, 130) })
local T, P = Enum.MeshType, Enum.PartType
local cases = { { V(8, 8, 8), V(1, 1, 1), V(0, 0, 0) }, { V(4, 4, 4), V(2, 2, 2), V(0, 0, 0) }, { V(12, 12, 12), V(0.6, 0.6, 0.6), V(0, 0, 0) }, { V(8, 4, 4), V(1, 2, 1), V(0, 0, 0) }, { V(4, 4, 4), V(2, 1, 1), V(0, 0, 0) }, { V(8, 8, 8), V(1, 1, 1), V(1, 1, 0) }, { V(0.2, 0.2, 0.2), V(40, 40, 10), V(0, 0, 0) }, { V(8, 8, 8), V(-1, 1, 1), V(0, 0, 0) } }
for r, look in { { "Brick", T.Brick, P.Block }, { "DiamondPlate", T.Brick, P.Block }, { "Brick", T.Cylinder, P.Cylinder }, { "Brick", T.Sphere, P.Ball } } do for i, case in cases do for k = 0, 1 do
	local at = V((i - 4.5) * 11, 36 - ((r - 1) * 2 + k) * 10, 0)
	local drawn = case[1] * V(math.abs(case[2].X), case[2].Y, case[2].Z)
	local p = Part(if k == 1 then drawn else case[1], if k == 1 then at + case[3] else at, { Material = Enum.Material[look[1]], Color = C(200, 200, 200) })
	if k == 1 then p.Shape = look[3] else New("SpecialMesh", p, { MeshType = look[2], Scale = case[2], Offset = case[3] }) end
end end end
Cam(V(0, 0, 100), V(0, 0, 0), 42)
return "ok"
