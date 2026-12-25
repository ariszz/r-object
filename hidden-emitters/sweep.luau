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
-- Walls 3.6 studs across at the same depth; each hides one red square 4 studs behind it (4.8 % smaller on screen). The square of a
-- ZOffset of 10 stands before the wall, unless the emitter is not drawn.
local GREY = Color3.new(0.2, 0.2, 0.25)
local later = {}
local rows = {
	{ "flown out", { fly = 5 } },
	{ "flown out, ZOffset 0", { fly = 5, z = 0 } },
	{ "square at 1.4, its Attachment behind the middle", { x = 1.4, to = 0, size = 0.2 } },
	{ "square at 1.45, its Attachment behind the middle", { x = 1.45, to = 0, size = 0.2 } },
	{ "square at 1.5, its Attachment behind the middle", { x = 1.5, to = 0, size = 0.2 } },
	{ "square at 1.55, its Attachment behind the middle", { x = 1.55, to = 0, size = 0.2 } },
	{ "square at 1.6, its Attachment behind the middle", { x = 1.6, to = 0, size = 0.2 } },
	{ "square at 1.65, its Attachment behind the middle", { x = 1.65, to = 0, size = 0.2 } },
	{ "square at 1.7, its Attachment behind the middle", { x = 1.7, to = 0, size = 0.2 } },
	{ "square at 1.75, its Attachment behind the middle", { x = 1.75, to = 0, size = 0.2 } },
	{ "square at 1.8, its Attachment behind the middle", { x = 1.8, to = 0, size = 0.2 } },
	{ "square at 1.85, its Attachment behind the middle", { x = 1.85, to = 0, size = 0.2 } },
	{ "square at 1.9, its Attachment behind the middle", { x = 1.9, to = 0, size = 0.2 } },
	{ "Attachment and square at 0.7", { x = 0.7, size = 0.2 } },
	{ "Attachment and square at 0.75", { x = 0.75, size = 0.2 } },
	{ "Attachment and square at 0.8", { x = 0.8, size = 0.2 } },
	{ "Attachment and square at 0.85", { x = 0.85, size = 0.2 } },
	{ "Attachment and square at 0.9", { x = 0.9, size = 0.2 } },
	{ "Attachment and square at 0.95", { x = 0.95, size = 0.2 } },
	{ "Attachment and square at 1", { x = 1, size = 0.2 } },
	{ "Attachment and square at 1.05", { x = 1.05, size = 0.2 } },
	{ "Attachment and square at 1.1", { x = 1.1, size = 0.2 } },
	{ "Attachment and square at 1.15", { x = 1.15, size = 0.2 } },
	{ "Attachment and square at 1.2", { x = 1.2, size = 0.2 } },
}
for index, row in rows do
	local with = row[2]
	local at = V(((index - 1) % 6 - 2.5) * 7, (2.5 - math.ceil(index / 6)) * 4.8, 0)
	local function wall(x, width)
		local new = part(V(width, 3.6, 0.4), CFrame.new(V(x, 2000, 0) + at), with.clear or 0, GREY)
		new.Material = with.material or Enum.Material.SmoothPlastic
		if with.shape then new.Shape, new.Size = with.shape, Vector3.one * 3.6 end
	end
	if with.split then wall(-0.9, 1.8) wall(0.9, 1.8) else wall(0, 3.6) end
	local depth = with.depth or 4
	-- (behind the wall's centre as the camera sees it)
	local straight = at * (60 + depth) / 60 - V(0, 0, depth)
	local behind = straight + V(with.x or 0, with.y or 0, 0)
	if with.beam then
		local beam = Instance.new("Beam")
		beam.Attachment0, beam.Attachment1 = point(behind - V(with.beam / 2, 0, 0)), point(behind + V(with.beam / 2, 0, 0))
		beam.Width0, beam.Width1, beam.FaceCamera, beam.Segments = with.width or 0.8, with.width or 0.8, true, 30
		beam.Color, beam.Transparency, beam.LightInfluence, beam.ZOffset = ColorSequence.new(Color3.new(1, 0, 0)), S(0), 0, with.z or 10
		if with.curve then
			-- (a handle goes along its Attachment's +X, the second's backwards)
			beam.Attachment0.CFrame *= CFrame.Angles(0, 0, math.rad(90))
			beam.Attachment1.CFrame *= CFrame.Angles(0, 0, math.rad(-90))
			beam.CurveSize0, beam.CurveSize1 = with.curve, with.curve
		end
		beam.Parent = beam.Attachment0
	else
		local parent = if with.part then part(Vector3.one * 0.01, CFrame.new(V(0, 2000, 0) + behind), 1) else point(behind)
		local new = emitter(parent, with.size or 0.5, with.z or 10)
		if with.sizes then new.Size = with.sizes end
		table.insert(later, { new, with, straight })
	end
end
for _, each in later do
	if each[2].fly then each[1].Speed, each[1].EmissionDirection = R(each[2].fly), Enum.NormalId.Right end
	each[1]:Emit(1)
end
task.wait(0.6)
for _, each in later do
	local new, with, straight = table.unpack(each)
	if with.fly then new.TimeScale, new.Speed = 0, R(0) end
	if with.part then new.Parent.Size = with.part end
	if with.to then new.Parent.Position = straight + V(with.to, 0, 0) end
	for name, value in with.after or {} do new[name] = value end
end
