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
-- white particles 60 studs wide beside small lamps: how finely a particle holds the light on it. From left to right, above: plain, turned 30 degrees, turned -75;
-- below: flat and leaning, squashed, seen aslant from a camera-facing one's place beside the picture's edge
Light("night")
local flat, white = NumberSequence.new(0), ColorSequence.new(C(255, 255, 255))
local function Card(at, options)
	local emitter = Set(Instance.new("ParticleEmitter"), { Enabled = false, Rate = 0, Speed = NumberRange.new(0), Lifetime = NumberRange.new(20), Size = NumberSequence.new(30), Transparency = flat, Texture = "rbxasset://textures/whiteCircle.png", Color = white, LockedToPart = true, LightInfluence = 1 })
	Set(emitter, options)
	emitter.Parent = Part(V(0.05, 0.05, 0.05), at, { Transparency = 1, CastShadow = false })
	emitter:Emit(1)
end
local turned = { {}, { Rotation = NumberRange.new(30) }, { Rotation = NumberRange.new(-75) }, { Orientation = Enum.ParticleOrientation.VelocityPerpendicular, Speed = NumberRange.new(0.01), EmissionDirection = Enum.NormalId.Back }, { Squash = NumberSequence.new(0.5) }, {} }
for index, options in turned do
	local at = CF(((index - 1) % 3 - 1) * 90, if index < 4 then 36 else -36, 0) * (if index == 4 then CFrame.Angles(math.rad(-25), math.rad(35), 0) else CF())
	Card(at, options)
	for lamp, offset in { V(14, 12, 6), V(-9, 15, 5), V(-16, -8, 7), V(4, -17, 6), V(1, 1, 8) } do
		Lamp((at * CF(offset)).Position, { Range = 9, Brightness = 2, Color = ({ C(255, 160, 90), C(90, 160, 255), C(160, 255, 90) })[lamp % 3 + 1] })
	end
end
Cam(V(0, 0, 200), V(0, 0, 0), 40)

end
