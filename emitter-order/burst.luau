-- A still red glow and a blue burst on one Attachment: 40 squares flying every way at 3 studs a second. The glow's Size grows from left to
-- right; the burst's squares are as small in every pair. Upper row: the glow's emitter made first, lower row: the burst's.
local V, R, S, A = Vector3.new, NumberRange.new, NumberSequence.new, Vector2.new
local model = Instance.new("Model")
model.Name = "Order"
model.Parent = workspace
local function part(size, cframe, transparency)
	local new = Instance.new("Part")
	new.Anchored, new.CastShadow, new.Material, new.Color = true, false, Enum.Material.SmoothPlastic, Color3.new()
	new.Size, new.CFrame, new.Transparency, new.Parent = size, cframe, transparency, model
	return new
end
local function emitter(parent, color, size)
	local new = Instance.new("ParticleEmitter")
	new.Texture, new.LightEmission, new.LightInfluence = "rbxasset://textures/SelfView/whiteRect.png", 0, 0
	new.Rate, new.Lifetime, new.Speed, new.SpreadAngle, new.Rotation = 0, R(20), R(0), A(), R(0)
	new.Size, new.Transparency, new.Color, new.Parent = size, S(0.5), ColorSequence.new(color), parent
	return new
end
part(V(200, 100, 1), CFrame.new(0, 2000, -30), 0)
local holder = part(Vector3.one, CFrame.new(0, 2000, 0), 1)
local all = {}
for row = 0, 1 do
	for column, size in { 1, 1.5, 2, 2.5 } do
		local at = Instance.new("Attachment")
		at.Position, at.Parent = V((column - 2.5) * 7, (0.5 - row) * 8, 0), holder
		local function glow() table.insert(all, { emitter(at, Color3.new(1, 0, 0), S(size)), 1 }) end
		local function burst()
			local new = emitter(at, Color3.new(0, 0, 1), S(0.25))
			new.Speed, new.Lifetime, new.SpreadAngle, new.Transparency = R(3), R(2), A(180, 180), S(0)
			table.insert(all, { new, 40 })
		end
		if row == 0 then glow() burst() else burst() glow() end
	end
end
local Lighting = game:GetService("Lighting")
Lighting.Brightness, Lighting.GlobalShadows = 0, false
Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = 0, 0
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 20
camera.CFrame = CFrame.lookAt(V(0, 2000, 60), V(0, 2000, 0))
for _, each in all do each[1]:Emit(each[2]) end
-- (the picture is taken now, with the squares under way)
task.wait(0.5)
