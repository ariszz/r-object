-- What orders ParticleEmitters at one place whose particles would turn back: 16 pairs, a still blue emitter made first and a red one that
-- would fly towards the camera against its Acceleration. Its box ends where a flight is at the furthest of five even steps.
local V, R, S, A = Vector3.new, NumberRange.new, NumberSequence.new, Vector2.new
local model = Instance.new("Model")
model.Name = "Order"
model.Parent = workspace
local function part(size, cframe, transparency, color)
	local new = Instance.new("Part")
	new.Anchored, new.CastShadow, new.Material, new.Color = true, false, Enum.Material.SmoothPlastic, color or Color3.new()
	new.Size, new.CFrame, new.Transparency, new.Parent = size, cframe, transparency, model
	return new
end
local function emitter(parent, size, zOffset)
	local new = Instance.new("ParticleEmitter")
	new.Texture, new.LightEmission, new.LightInfluence = "rbxasset://textures/SelfView/whiteRect.png", 0, 0
	new.Rate, new.Lifetime, new.Speed, new.SpreadAngle, new.Rotation = 0, R(60), R(0), A(), R(0)
	new.Size, new.Transparency, new.Color, new.ZOffset, new.Parent = S(size), S(0), ColorSequence.new(Color3.new(1, 0, 0)), zOffset, parent
	return new
end
part(V(200, 100, 1), CFrame.new(0, 2000, -30), 0)
local holder = part(Vector3.one, CFrame.new(0, 2000, 0), 1)
local function point(at)
	local new = Instance.new("Attachment")
	new.Position, new.Parent = at, holder
	return new
end
local Lighting = game:GetService("Lighting")
Lighting.Brightness, Lighting.GlobalShadows = 0, false
Lighting.Ambient, Lighting.OutdoorAmbient = Color3.new(1, 1, 1), Color3.new(1, 1, 1)
Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = 0, 0
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 20
camera.CFrame = CFrame.lookAt(V(0, 2000, 60), V(0, 2000, 0))
part(V(1, 1, 1), CFrame.new(0, 1990, 0), 1)
-- red's Size, Speed, Acceleration, Drag and Lifetime, then blue's Size
local rows = {
	{ 0.6, 7.5, -8.2, 3, 2.44, 2.67 },
	{ 0.6, 8.1, -10.8, 2, 2.43, 2.88 },
	{ 0.6, 8, -8.8, 2, 2.87, 3.29 },
	{ 0.6, 6.6, -4.9, 3, 1.69, 2.5 },
	{ 0.6, 7.8, -9.2, 0, 2.73, 3.31 },
	{ 0.6, 10, -10.5, 3, 1.35, 3.11 },
	{ 0.6, 4.9, -11.2, 0, 3, 1.3 },
	{ 0.6, 9.5, -10.9, 3, 2.38, 3.77 },
	{ 0.6, 6.2, -2.5, 3, 2.41, 3.3 },
	{ 0.6, 7.1, -4.6, 3, 2.19, 3.42 },
	{ 0.6, 9.2, -11.9, 0, 2.56, 3.81 },
	{ 0.6, 8.4, -12.3, 3, 1.96, 2.29 },
	{ 0.6, 7.2, -7.9, 0, 2.95, 3.13 },
	{ 0.6, 8.6, -12.7, 0, 2.28, 3.06 },
	{ 0.6, 6.7, -6.7, 3, 2.98, 2.99 },
	{ 0.6, 8.7, -6.7, 3, 1.25, 2.69 },
}
local later = {}
for index, row in rows do
	local at = V(((index - 1) % 4 - 1.5) * 8.4, (2.5 - math.ceil(index / 4)) * 4.9, 0)
	local blue, red = emitter(point(at), row[6], 0), emitter(point(at), row[1], 0)
	blue.Color, blue.Transparency, red.Transparency = ColorSequence.new(Color3.new(0, 0, 1)), S(0.5), S(0.5)
	table.insert(later, { blue, red, row })
end
for _, each in later do each[1]:Emit(1) each[2]:Emit(1) end
task.wait(0.1)
for _, each in later do
	local red, row = each[2], each[3]
	-- (its square stays: at a TimeScale of 0, which leaves the box as it is)
	red.TimeScale, red.EmissionDirection = 0, Enum.NormalId.Back
	red.Speed, red.Acceleration, red.Drag, red.Lifetime = R(row[2]), V(0, 0, row[3]), row[4], R(row[5])
end
