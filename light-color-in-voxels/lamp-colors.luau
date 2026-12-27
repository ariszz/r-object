return function(Context)
local V, C, CF = Vector3.new, Color3.fromRGB, CFrame.new
local Lighting = game:GetService("Lighting")
local old = workspace:FindFirstChild("Scene")
if old then old:Destroy() end
local model = Instance.new("Model")
model.Name = "Scene"
model.Parent = workspace
for _, child in Lighting:GetChildren() do child:Destroy() end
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
-- the same on particles of LightInfluence 1 as well, with Colors far past 1
Light("night")
local big = math.huge
local rows = { Color3.new(1, 0.5, 0), Color3.new(3, 0.5, 0), Color3.new(100, 0.5, 0), Color3.new(1e10, 0.5, 0), Color3.new(1e25, 0.5, 0), Color3.new(big, 0.5, 0), Color3.new(0.5, 0.5, 0.5), Color3.new(-1, 0.5, 0.5), Color3.new(-1e25, 0.5, 0.5), Color3.new(0 / 0, 0.5, 0.5), Color3.new(1, 1, 1), Color3.new(2, 2, 2) }
for index, color in rows do
	local at = V(((index - 1) % 6 - 2.5) * 34, 0, ((index - 1) // 6 - 0.5) * 34)
	Part(V(30, 1, 30), at - V(0, 0.5, 0), { Color = C(163, 162, 165) })
	Lamp(at + V(0, 3, 0), { Range = 10, Brightness = 0.3, Color = color })
	local emitter = Set(Instance.new("ParticleEmitter"), { Enabled = false, Rate = 0, Speed = NumberRange.new(0), Lifetime = NumberRange.new(20), Size = NumberSequence.new(3), Transparency = NumberSequence.new(0), Texture = "rbxasset://textures/whiteCircle.png", Color = ColorSequence.new(C(255, 255, 255)), LockedToPart = true, LightInfluence = 1 })
	emitter.Parent = Part(V(0.05, 0.05, 0.05), at + V(0, 2, 9), { Transparency = 1, CastShadow = false })
	emitter:Emit(1)
end
Cam(V(0, 130, 0.1), V(0, 0, 0), 38)

end
