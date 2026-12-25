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
-- Beams of one segment that narrow to nothing, or nearly so, a stripe repeated along them 4 times
local rows = {
	{ Width0 = 3.6, Width1 = 0 }, { Width0 = 1.8, Width1 = 0 }, { Width0 = 0.6, Width1 = 0 }, { Width0 = 3.6, Width1 = 0.05 },
	{ Width0 = 3.6, Width1 = 0, Segments = 10 }, { Width0 = 0, Width1 = 3.6 }, { Width0 = 7, Width1 = 0 }, { Width0 = 3.6, Width1 = 0, FaceCamera = true },
}
for index, row in rows do
	local middle = CFrame.new(((index - 1) % 4 - 1.5) * 10, 3.5 - (index - 1) // 4 * 9, 0)
	local ends = {}
	for side = 1, 2 do
		ends[side] = Instance.new("Attachment")
		ends[side].CFrame = middle * CFrame.new(side * 9 - 13.5, 0, 0)
		ends[side].Parent = holder
	end
	local beam = Instance.new("Beam")
	beam.Attachment0, beam.Attachment1, beam.FaceCamera = ends[1], ends[2], false
	beam.Color, beam.Transparency, beam.LightInfluence, beam.LightEmission = ColorSequence.new(Color3.new(1, 1, 1)), NumberSequence.new(0), 0, 0
	beam.Texture, beam.TextureMode, beam.TextureLength, beam.TextureSpeed, beam.Segments = STRIPE, Enum.TextureMode.Wrap, 2.25, 0, 1
	for name, value in row do beam[name] = value end
	beam.Parent = holder
end
