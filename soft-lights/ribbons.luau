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
-- LightInfluence 0.25, 0.5 and 1 on particles, beams and trails across a roof's edge by day; a trail's points are where its part went
Light("day")
Lighting.Brightness = 1.5
local flat, white = NumberSequence.new(0), ColorSequence.new(C(255, 255, 255))
Part(V(90, 1, 60), V(0, -0.5, 0), { Color = C(90, 90, 90) })
Part(V(36, 1, 44), V(-16, 16, 0), { Color = C(90, 90, 90) })
for row, influence in { 0.25, 0.5, 1 } do
	local y = row * 4
	for index = 0, 9 do
		local emitter = Set(Instance.new("ParticleEmitter"), { Enabled = false, Rate = 0, Speed = NumberRange.new(0), Lifetime = NumberRange.new(20), Size = NumberSequence.new(1.5), Brightness = 0.3, Transparency = flat, Texture = "rbxasset://textures/whiteCircle.png", Color = white, LockedToPart = true, LightInfluence = influence })
		emitter.Parent = Part(V(0.05, 0.05, 0.05), V(-41 + index * 4, y, 4), { Transparency = 1, CastShadow = false })
		emitter:Emit(1)
	end
	local holder = Part(V(0.05, 0.05, 0.05), V(0, y - 1.6, 4), { Transparency = 1, CastShadow = false })
	local a, b = Instance.new("Attachment", holder), Instance.new("Attachment", holder)
	a.Position, b.Position = V(-42, 0, 0), V(42, 0, 0)
	Set(Instance.new("Beam", holder), { Attachment0 = a, Attachment1 = b, Width0 = 0.8, Width1 = 0.8, Segments = 40, FaceCamera = true, Brightness = 0.3, LightInfluence = influence, Transparency = flat, Color = white })
end
Cam(V(0, 10, 75), V(0, 8, 0), 50)

end
