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
-- a particle 1,000 studs wide that reaches 20 studs into the picture from the left: what shows of it is lit where its outermost texels' middles are,
-- 33 studs out of the picture, by a lamp beside each of two of them (35 studs out, Range 12)
Light("night")
local flat, white = NumberSequence.new(0), ColorSequence.new(C(255, 255, 255))
local slope = math.tan(math.rad(20)) * 2734 / 1236
local edge, out = -120 * slope, V(-1, 0, slope).Unit
local emitter = Set(Instance.new("ParticleEmitter"), { Enabled = false, Rate = 0, Speed = NumberRange.new(0), Lifetime = NumberRange.new(20), Size = NumberSequence.new(500), Transparency = flat, Texture = "rbxasset://textures/whiteCircle.png", Color = white, LockedToPart = true, LightInfluence = 1 })
emitter.Parent = Part(V(0.05, 0.05, 0.05), V(edge - 480, 0, 0), { Transparency = 1, CastShadow = false })
emitter:Emit(1)
Lamp(V(edge - 42.5, 62.5, 0) + out * 2, { Range = 12, Brightness = 1, Color = C(255, 160, 90) })
Lamp(V(edge - 42.5, -62.5, 0) + out * 2, { Range = 12, Brightness = 1, Color = C(90, 160, 255) })
Cam(V(0, 0, 120), V(0, 0, 0), 40)

end
