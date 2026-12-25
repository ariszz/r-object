-- What orders ParticleEmitters at one distance once their particles have left them: 16 pairs of a red and a blue emitter, blue's made first.
-- Each square is born off its Attachment, which then goes to the pair's place: nothing flies and only the squares' places differ.
local SET = 1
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
-- red's Size, how far off its Attachment its square is and how the Attachment is turned round Y, then blue's
local SETS = {
	{
		{ 0.9, V(0, 0, 3.2), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.26), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.32), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.38), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.44), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.5), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.56), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.62), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.68), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.74), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.8), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.86), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.92), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 3.98), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 4.04), 0, 0.1, V(0, 0, 4), 0 },
		{ 0.9, V(0, 0, 4.1), 0, 0.1, V(0, 0, 4), 0 },
	},
	{
		{ 0.9, V(0, 0, 3.262), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.006), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.046), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.382), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.252), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 2.996), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.036), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.372), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.412), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.156), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.196), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.532), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.742), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.486), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.526), 0, 3, V(0, 0, 0), 0 },
		{ 0.9, V(0, 0, 3.862), 0, 3, V(0, 0, 0), 0 },
	},
	{
		{ 0.63, V(-0.76, -1.08, 4.17), 0, 3.55, V(0, 0, 0), 0 },
		{ 0.46, V(0.04, 1.27, 3.48), 0, 3.1, V(0, 0, 0), 0 },
		{ 0.84, V(2.28, -1.34, 2.95), 0, 2.7, V(0, 0, 0), 0 },
		{ 0.52, V(1.42, 1.05, 4.41), 0, 3.72, V(0, 0, 0), 0 },
		{ 0.86, V(0, 0.22, 3.34), 0, 3.02, V(0, 0, 0), 0 },
		{ 0.76, V(-2.75, -0.69, 3.71), 0, 3.7, V(0, 0, 0), 0 },
		{ 0.59, V(0.67, 1.4, 2.89), 0, 2.88, V(0, 0, 0), 0 },
		{ 0.63, V(1.22, 0.79, 2.96), 0, 2.71, V(0, 0, 0), 0 },
		{ 0.5, V(-0.16, 0.27, 3.36), 0, 3.02, V(0, 0, 0), 0 },
		{ 0.69, V(-0.39, -0.57, 3.32), 0, 3.33, V(0, 0, 0), 0 },
		{ 0.64, V(0.21, -1.42, 3.94), 0, 3.78, V(0, 0, 0), 0 },
		{ 0.56, V(-0.22, -0.15, 2.37), 0, 2.03, V(0, 0, 0), 0 },
		{ 0.51, V(-2.34, -1.14, 4.35), 0, 3.69, V(0, 0, 0), 0 },
		{ 0.77, V(-0.19, 0.07, 2.92), 0, 2.74, V(0, 0, 0), 0 },
		{ 0.53, V(0.11, -0.91, 3.1), 0, 2.96, V(0, 0, 0), 0 },
		{ 0.79, V(2.41, 1.29, 4.19), 0, 3.43, V(0, 0, 0), 0 },
	},
	{
		{ 0.76, V(1.59, 0.89, 1.71), -45, 1.94, V(0, 0, 0), 0 },
		{ 0.8, V(-1.6, 0.43, 2.21), -30, 2.36, V(0, 0, 0), 0 },
		{ 0.57, V(0.71, 0.49, 1.63), -45, 1.67, V(0, 0, 0), 0 },
		{ 0.54, V(-1.9, -0.63, 3.45), 45, 3.16, V(0, 0, 0), 0 },
		{ 0.73, V(-0.19, -0.32, 3.37), 20, 3.09, V(0, 0, 0), 0 },
		{ 0.47, V(-1.13, -0.59, 3.21), 60, 3.22, V(0, 0, 0), 0 },
		{ 0.88, V(1.56, -0.48, 2.12), 20, 2.36, V(0, 0, 0), 0 },
		{ 0.63, V(-1.25, 0.06, 3.83), -30, 3.59, V(0, 0, 0), 0 },
		{ 0.67, V(-1.11, 1, 1.57), -45, 1.73, V(0, 0, 0), 0 },
		{ 0.49, V(1.53, 0.42, 3.09), 30, 3.23, V(0, 0, 0), 0 },
		{ 0.65, V(-1.87, 1, 1.85), 60, 2.25, V(0, 0, 0), 0 },
		{ 0.61, V(-1.28, 0.7, 3.09), -45, 2.93, V(0, 0, 0), 0 },
		{ 0.87, V(0.15, 1, 3.35), 45, 2.98, V(0, 0, 0), 0 },
		{ 0.72, V(-0.75, 0.7, 2.02), 60, 2.05, V(0, 0, 0), 0 },
		{ 0.42, V(-0.75, -0.09, 2.22), -30, 2.21, V(0, 0, 0), 0 },
		{ 0.8, V(-0.3, 0.52, 1.64), -30, 1.65, V(0, 0, 0), 0 },
	},
}
local later = {}
for index, row in SETS[SET] do
	local at = V(((index - 1) % 4 - 1.5) * 8.4, (2.5 - math.ceil(index / 4)) * 4.9, 0)
	for _, first in { 4, 1 } do
		local new = emitter(point(at + row[first + 1]), row[first], 0)
		new.Color, new.Transparency = ColorSequence.new(if first == 1 then Color3.new(1, 0, 0) else Color3.new(0, 0, 1)), S(0.5)
		table.insert(later, { new, CFrame.new(at) * CFrame.Angles(0, math.rad(row[first + 2]), 0) })
	end
end
for _, each in later do each[1]:Emit(1) end
task.wait(0.3)
for _, each in later do each[1].Parent.CFrame = each[2] end
