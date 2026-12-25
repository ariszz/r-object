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
-- beams and particles behind the edge of a roof's shade, moved towards the camera by ZOffset, and the same moved in the world
Light("night") Lighting.Brightness = 0.8 Lighting.ClockTime = 12
local flat, white = NumberSequence.new(0), ColorSequence.new(C(255, 255, 255))
Part(V(200, 1, 60), V(0, 24, -30))
local function Ribbon(x, y, z, offset)
	local holder = Part(V(0.05, 0.05, 0.05), V(x, y, z), { Transparency = 1, CastShadow = false })
	local a, b = Instance.new("Attachment", holder), Instance.new("Attachment", holder)
	a.Position, b.Position = V(-3, 0, 0), V(3, 0, 0)
	Set(Instance.new("Beam", holder), { Attachment0 = a, Attachment1 = b, Width0 = 3, Width1 = 3, Segments = 10, FaceCamera = true, LightInfluence = 1, Transparency = flat, Color = white, ZOffset = offset })
end
local function Card(x, y, z, offset)
	local emitter = Set(Instance.new("ParticleEmitter"), { Enabled = false, Rate = 0, Speed = NumberRange.new(0), Lifetime = NumberRange.new(20), Size = NumberSequence.new(1.5), Transparency = flat, Texture = "rbxasset://textures/whiteCircle.png", Color = white, LockedToPart = true, LightInfluence = 1, ZOffset = offset })
	emitter.Parent = Part(V(0.05, 0.05, 0.05), V(x, y, z), { Transparency = 1, CastShadow = false })
	emitter:Emit(1)
end
for index, offset in { -8, -4, 0, 4, 8, 12, 16 } do
	local x = (index - 4) * 10
	Ribbon(x, 8, -2, offset) Ribbon(x, 2, -2 + offset, 0)
	Card(x, -4, -6, offset) Card(x, -10, -6 + offset, 0)
end
Cam(V(0, -2, 90), V(0, -2, 0), 28)

end
