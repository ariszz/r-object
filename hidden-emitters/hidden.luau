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
	{ "ZOffset 0", { z = 0 } },
	{ "hidden", {} },
	{ "a half-transparent wall", { clear = 0.5 } },
	{ "half of the square out", { x = 1.9 } },
	{ "the square hidden, 2 studs round it not", { x = 1.35, size = 0.2 } },
	{ "the square hidden, its flights not", { after = { Speed = R(4), Lifetime = R(1), SpreadAngle = A(180, 180) } } },
	{ "the square out, its Attachment moved behind", { x = 2.6, to = 0 } },
	{ "the same, ZOffset 0", { x = 2.6, to = 0, z = 0 } },
	{ "the square behind, its Attachment moved out", { x = 0, to = 2.6 } },
	{ "behind two walls side by side", { split = true } },
	{ "behind a Ball", { shape = Enum.PartType.Ball } },
	{ "behind a Neon wall", { material = Enum.Material.Neon } },
	{ "behind a Glass wall", { material = Enum.Material.Glass } },
	{ "on a part 3 studs long", { part = V(3, 0.2, 0.2) } },
	{ "on a part 5 studs long", { part = V(5, 0.2, 0.2) } },
	{ "half a stud behind", { depth = 0.7, size = 0.2 } },
	{ "1.5 studs behind", { depth = 1.7, size = 0.2 } },
	{ "largest Size later", { sizes = S({ NumberSequenceKeypoint.new(0, 0.5), NumberSequenceKeypoint.new(0.9, 0.5), NumberSequenceKeypoint.new(1, 3) }) } },
	{ "a Beam", { beam = 2.4 } },
	{ "a Beam, ZOffset 0", { beam = 2.4, z = 0 } },
	{ "a Beam, one end out", { beam = 5 } },
	{ "a Beam whose curve is hidden, its handles not", { beam = 2, curve = 3.8, y = -1.3 } },
	{ "a Beam as wide as the wall is high, half of it out", { beam = 2.4, width = 4.4 } },
	{ "a Texture on the wall", { image = true } },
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
for _, each in later do each[1]:Emit(1) end
task.wait(0.1)
for _, each in later do
	local new, with, straight = table.unpack(each)
	if with.part then new.Parent.Size = with.part end
	if with.to then new.Parent.Position = straight + V(with.to, 0, 0) end
	for name, value in with.after or {} do new[name] = value end
end
