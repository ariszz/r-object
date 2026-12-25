local V = Vector3.new
local model = Instance.new("Model")
model.Name = "Arches"
model.Parent = workspace
local function part(size, cframe, transparency, color)
	local new = Instance.new("Part")
	new.Anchored, new.CastShadow, new.Material, new.Color = true, false, Enum.Material.SmoothPlastic, color or Color3.new()
	new.Size, new.CFrame, new.Transparency, new.Parent = size, cframe, transparency, model
	return new
end
part(V(200, 100, 1), CFrame.new(0, 2000, -30), 0, Color3.new(0.4, 0.4, 0.4))
local holder = part(Vector3.one, CFrame.new(0, 2000, 0), 1)
local Lighting = game:GetService("Lighting")
Lighting.Brightness, Lighting.GlobalShadows = 0, false
Lighting.Ambient, Lighting.OutdoorAmbient = Color3.new(1, 1, 1), Color3.new(1, 1, 1)
Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = 0, 0
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 20
camera.CFrame = CFrame.lookAt(V(0, 2000, 60), V(0, 2000, 0))
local random = Random.new(1)
-- Flat white arches whose two Attachments are half a turn apart, 72 of them: turned by 15 degrees more each in the view's plane, the first 24, the others by such steps about all three axes
local rows = {}
for index = 1, 72 do
	local turn = CFrame.Angles(0, 0, math.rad(15 * (index - 1)))
	if index > 24 then
		turn = CFrame.fromEulerAnglesYXZ(math.rad(random:NextInteger(-3, 3) * 15), math.rad(random:NextInteger(-3, 3) * 15), math.rad(random:NextInteger(0, 23) * 15))
	end
	local at = CFrame.new(((index - 1) % 12 - 5.5) * 3.55, (2.5 - (index - 1) // 12) * 3 + 0.5, 0) * turn
	local ends = {}
	for side = 1, 2 do
		local way = side * 2 - 3
		ends[side] = Instance.new("Attachment")
		ends[side].CFrame, ends[side].Parent = at * CFrame.new(way * 1.1, -0.7, 0) * CFrame.Angles(0, 0, math.rad(90) * -way), holder
	end
	local beam = Instance.new("Beam")
	beam.Attachment0, beam.Attachment1, beam.Width0, beam.Width1, beam.Segments, beam.CurveSize0, beam.CurveSize1 = ends[1], ends[2], 0.4, 0.4, 30, 1.8, 1.8
	beam.Color, beam.Transparency, beam.LightInfluence, beam.LightEmission, beam.FaceCamera = ColorSequence.new(Color3.new(1, 1, 1)), NumberSequence.new(0), 0, 0, false
	beam.Parent = ends[1]
	-- the way CFrame:Lerp goes, and both rotations as they are stored
	local from, to = ends[1].WorldCFrame, ends[2].WorldCFrame
	local line = { index, if from:Lerp(to, 0.5).UpVector:Dot(from.RightVector) > 0 then "wide" else "pinched" }
	for _, cframe in { from, to } do
		for component, number in { cframe:GetComponents() } do
			if component > 3 then table.insert(line, string.format("%.9g", number)) end
		end
	end
	rows[index] = table.concat(line, " ")
end
return table.concat(rows, "\n")
