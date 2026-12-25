-- What orders ParticleEmitters at one place: 8 pairs of a red and a blue emitter, each pair twice, red's made first on the left and
-- blue's on the right. Each sends out one square that stays where it is, and gets the properties listed only after that: no square flies, so only
-- the emitters' properties tell which is drawn on top. FACE is towards the camera, AWAY from it.
local SET = 1
local V, R, S, A, F = Vector3.new, NumberRange.new, NumberSequence.new, Vector2.new, Enum.NormalId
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
local FACE, AWAY = F.Back, F.Front
local SETS = {
	{ -- on Attachments
		{ "Size 2 and 1.5", { Size = S(2) }, { Size = S(1.5) } },
		{ "Size 0.9 and 0.4", { Size = S(0.9) }, { Size = S(0.4) } },
		{ "Size 1.5, still and flying every way", { Size = S(1.5) }, { Size = S(0.8), Speed = R(4), Lifetime = R(1), SpreadAngle = A(180, 180) } },
		{ "still and flying away", { Size = S(1.5) }, { Size = S(1.5), Speed = R(3), Lifetime = R(1), EmissionDirection = AWAY } },
		{ "still and flying towards the camera", { Size = S(1.5) }, { Size = S(1), Speed = R(3), Lifetime = R(1), EmissionDirection = FACE } },
		{ "flying for 1 and 2 seconds", { Size = S(1.5), Speed = R(2), Lifetime = R(1), EmissionDirection = FACE }, { Size = S(1), Speed = R(2), Lifetime = R(2), EmissionDirection = FACE } },
		{ "Speed 4 to a Drag of 4, and 2", { Size = S(1), Speed = R(4), Drag = 4, Lifetime = R(1), EmissionDirection = FACE }, { Size = S(1), Speed = R(2), Lifetime = R(1), EmissionDirection = FACE } },
		{ "flying sideways, spread to the camera, and Size 2.2", { Size = S(0.6), Speed = R(2.5), Lifetime = R(1), SpreadAngle = A(0, 60), EmissionDirection = F.Right }, { Size = S(2.2) } },
	},
	{ -- the last four on parts
		{ "pulled towards the camera, and Size 2", { Size = S(1), Lifetime = R(1), Acceleration = V(0, 0, 4) }, { Size = S(2) } },
		{ "Speed 1 to 4, and 2.5", { Size = S(1), Speed = R(1, 4), Lifetime = R(1), EmissionDirection = FACE }, { Size = S(1), Speed = R(2.5), Lifetime = R(1), EmissionDirection = FACE } },
		{ "Lifetime 0.5 to 2, and 1", { Size = S(1), Speed = R(2), Lifetime = R(0.5, 2), EmissionDirection = FACE }, { Size = S(1), Speed = R(3), Lifetime = R(1), EmissionDirection = FACE } },
		{ "Size 1 to 2.2 to 1, and 1.5", { Size = S({ NumberSequenceKeypoint.new(0, 1), NumberSequenceKeypoint.new(0.5, 2.2), NumberSequenceKeypoint.new(1, 1) }) }, { Size = S(1.5) } },
		{ "a part 4 studs across, and an Attachment", { Size = S(0.5), part = V(4, 4, 4) }, { Size = S(2) } },
		{ "a part 0.2 studs across, and an Attachment", { Size = S(1.5), part = V(0.2, 0.2, 0.2) }, { Size = S(1.8) } },
		{ "a turned part 4 studs long, and an Attachment", { Size = S(0.5), part = V(4, 0.4, 0.4), turn = 45 }, { Size = S(2.16) } },
		{ "a part's near side and far side", { Size = S(0.8), part = V(2, 2, 2), Speed = R(3), Lifetime = R(1), EmissionDirection = FACE }, { Size = S(1.2), part = V(2, 2, 2), Speed = R(3), Lifetime = R(1), EmissionDirection = AWAY } },
	},
}
part(V(200, 100, 1), CFrame.new(0, 2000, -30), 0)
local holder = part(Vector3.one, CFrame.new(0, 2000, 0), 1)
local new = {}
for index, row in SETS[SET] do
	for column = 0, 1 do
		local at = V(((index - 1) % 2 * 2 + column - 1.5) * 5.2, (2.5 - math.ceil(index / 2)) * 4.8, 0)
		local function make(color, properties)
			local parent
			if properties.part then
				parent = part(properties.part, CFrame.new(V(0, 2000, 0) + at) * CFrame.Angles(0, math.rad(properties.turn or 0), 0), 1)
			else
				parent = Instance.new("Attachment")
				parent.Position, parent.Parent = at, holder
			end
			table.insert(new, { emitter(parent, color, properties.Size), properties })
		end
		local function red() make(Color3.new(1, 0, 0), row[2]) end
		local function blue() make(Color3.new(0, 0, 1), row[3]) end
		if column == 0 then red() blue() else blue() red() end
	end
end
local Lighting = game:GetService("Lighting")
Lighting.Brightness, Lighting.GlobalShadows = 0, false
Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = 0, 0
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 20
camera.CFrame = CFrame.lookAt(V(0, 2000, 60), V(0, 2000, 0))
for _, each in new do
	-- (a square would leave anywhere within a part, so it leaves from one a hundredth of a stud across)
	local parent = each[1].Parent
	if parent:IsA("BasePart") then parent.Size = Vector3.one * 0.01 end
	each[1]:Emit(1)
end
task.wait(0.1)
for _, each in new do
	for name, value in each[2] do
		if name == "part" then each[1].Parent.Size = value elseif name ~= "turn" then each[1][name] = value end
	end
end
