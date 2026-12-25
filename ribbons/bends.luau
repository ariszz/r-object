local V = Vector3.new
local model = Instance.new("Model")
model.Name = "Scene"
model.Parent = workspace
local function part(size, cframe, transparency)
	local new = Instance.new("Part")
	new.Anchored, new.CastShadow, new.Material, new.Color = true, false, Enum.Material.SmoothPlastic, Color3.new(0.4, 0.4, 0.4)
	new.Size, new.CFrame, new.Transparency, new.Parent = size, cframe, transparency, model
	return new
end
part(V(200, 100, 1), CFrame.new(0, 2000, -30), 0)
local holder = part(Vector3.one, CFrame.new(0, 2000, 0), 1)
local Lighting = game:GetService("Lighting")
Lighting.Brightness, Lighting.GlobalShadows = 0, false
Lighting.Ambient, Lighting.OutdoorAmbient = Color3.new(1, 1, 1), Color3.new(1, 1, 1)
Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = 0, 0
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 20
camera.CFrame = CFrame.lookAt(V(0, 2000, 60), V(0, 2000, 0))
local STRIPE = "rbxasset://textures/ui/Input/DashedLine90.png"
-- Curved flat Beams, a stripe repeated along each: `reach` studs from end to end, `turn` degrees between that line and each end
local rows = {
	{ reach = 3, turn = 89.9, CurveSize0 = 4, CurveSize1 = 4 }, { reach = 3, turn = 89.9, CurveSize0 = 4, CurveSize1 = 4, Segments = 4 }, { reach = 3, turn = 89.9, CurveSize0 = 4, CurveSize1 = 4, Segments = 6 }, { reach = 5, turn = 60, CurveSize0 = 2, CurveSize1 = 6, Segments = 8 },
	{ reach = 3, turn = 89.9, CurveSize0 = 4, CurveSize1 = 0 }, { reach = 4, turn = 89.9, CurveSize0 = 4, CurveSize1 = -4 }, { reach = 4, turn = 45, CurveSize0 = 4, CurveSize1 = 4 }, { reach = 6, turn = 89.9, CurveSize0 = 4, CurveSize1 = 4 },
}
for index, row in rows do
	local middle = CFrame.new(((index - 1) % 4 - 1.5) * 10, 3.5 - (index - 1) // 4 * 9, 0)
	local ends = {}
	for side = 1, 2 do
		ends[side] = Instance.new("Attachment")
		local way = side * 2 - 3
		ends[side].CFrame = middle * CFrame.new(way * row.reach / 2, -1.5, 0) * CFrame.Angles(0, 0, math.rad(row.turn) * -way)
		ends[side].Parent = holder
	end
	local beam = Instance.new("Beam")
	beam.Attachment0, beam.Attachment1, beam.FaceCamera = ends[1], ends[2], false
	beam.Color, beam.Transparency, beam.LightInfluence, beam.LightEmission = ColorSequence.new(Color3.new(1, 1, 1)), NumberSequence.new(0), 0, 0
	beam.Texture, beam.TextureMode, beam.TextureLength, beam.TextureSpeed, beam.Segments, beam.Width0, beam.Width1 = STRIPE, Enum.TextureMode.Wrap, 0.5, 0, 12, 1.1, 1.1
	for name, value in row do
		if name ~= "reach" and name ~= "turn" then beam[name] = value end
	end
	beam.Parent = holder
end
