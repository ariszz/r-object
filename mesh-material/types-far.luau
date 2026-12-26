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

-- far from the origin: the shapes a SpecialMesh, BlockMesh and CylinderMesh draw in four materials, each over the plain part of that shape
Light("day")
Part(V(170, 110, 1), V(6000, 300, 4986), { Color = C(110, 120, 130) })
local T, P = Enum.MeshType, Enum.PartType
local kinds = { { "SpecialMesh", T.Brick, P.Block }, { "SpecialMesh", T.Sphere, P.Ball }, { "SpecialMesh", T.Cylinder, P.Cylinder }, { "SpecialMesh", T.Wedge, P.Wedge }, { "SpecialMesh", T.Torso, P.Block }, { "SpecialMesh", T.CornerWedge, P.CornerWedge }, { "BlockMesh", nil, P.Block }, { "CylinderMesh", nil, P.Cylinder } }
for r, material in { "Brick", "DiamondPlate", "Metal", "WoodPlanks" } do for i, kind in kinds do for k = 0, 1 do
	local p = Part(V(6, 6, 6), CF(6000 + (i - 4.5) * 11, 336 - ((r - 1) * 2 + k) * 10, 5000) * CFrame.Angles(0.45, 0.6, 0), { Material = Enum.Material[material], Color = C(200, 200, 200) })
	if k == 1 then p.Shape = kind[3] continue end
	local m = New(kind[1], p, {})
	if kind[2] then m.MeshType = kind[2] end
end end end
Cam(V(6000, 300, 5100), V(6000, 300, 5000), 42)
return "ok"
