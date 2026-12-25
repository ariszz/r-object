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
local FACE = "rbxasset://textures/face.png"
local STRIPE = "rbxasset://textures/ui/Input/DashedLine90.png"
-- Trails of six segments whose Attachments move apart or together, the image repeated along them
local OPENS, CLOSES = { 0.3, 0.55, 0.8, 1.05, 1.3, 1.55, 1.8 }, { 1.8, 1.55, 1.3, 1.05, 0.8, 0.55, 0.3 }
local rows = {
	{ half = OPENS }, { half = OPENS, Texture = STRIPE }, { half = OPENS, FaceCamera = true }, { half = OPENS, FaceCamera = true, Texture = STRIPE },
	{ half = CLOSES }, { half = CLOSES, Texture = STRIPE }, { half = CLOSES, TextureMode = Enum.TextureMode.Stretch, TextureLength = 4 }, { half = CLOSES, TextureMode = Enum.TextureMode.Static },
}
local movers = {}
for index, row in rows do
	local middle = holder.Position + V(((index - 1) % 4 - 1.5) * 10, 3.5 - (index - 1) // 4 * 9, 0)
	local ends = { Instance.new("Attachment"), Instance.new("Attachment") }
	ends[1].Parent, ends[2].Parent = holder, holder
	local function place(step)
		for side = 1, 2 do
			ends[side].WorldPosition = middle + V(step * 1.5 - 4.5, (if row.half then row.half[step + 1] else 1.5) * (3 - side * 2), 0)
		end
	end
	place(0)
	local trail = Instance.new("Trail")
	trail.Attachment0, trail.Attachment1, trail.Lifetime = ends[1], ends[2], 20
	trail.Color, trail.LightInfluence, trail.LightEmission = ColorSequence.new(Color3.new(1, 1, 1)), 0, 0
	trail.Transparency, trail.FaceCamera, trail.Texture, trail.TextureMode, trail.TextureLength = NumberSequence.new(0), false, FACE, Enum.TextureMode.Wrap, 1.5
	for name, value in row do
		if name ~= "half" then trail[name] = value end
	end
	trail.Parent = holder
	table.insert(movers, place)
end
task.spawn(function()
	local clock = 0
	for step = 1, 6 do
		repeat clock += game:GetService("RunService").Heartbeat:Wait() until clock > step * 0.05
		for _, place in movers do place(step) end
	end
end)
