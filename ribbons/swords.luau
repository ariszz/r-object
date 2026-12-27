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
-- Trails with FaceCamera around a middle, Attachment0 and Attachment1 at `out` studs from it; MaxLength leaves the last segments of two
local rows = {
	{ out = { 3.9, 2.1 } }, { out = { 2.1, 3.9 } }, { out = { 3.9, 2.1 }, MaxLength = 5 }, { out = { 3.9, 2.1 }, turns = { 1, 3, 3.5, 5, 5.5, 6 } },
	{ out = { 4.5, 3.5 } }, { out = { 3, 0.5 } }, { out = { 3.9, 2.1 }, MaxLength = 2 }, { out = { 3, 0.5 }, turns = { 1, 3, 3.5, 5, 5.5, 6 } },
}
local movers = {}
for index, row in rows do
	local middle = holder.Position + V(((index - 1) % 4 - 1.5) * 10, 3.5 - (index - 1) // 4 * 9, 0)
	local ends = { Instance.new("Attachment"), Instance.new("Attachment") }
	ends[1].Parent, ends[2].Parent = holder, holder
	local function place(step)
		for side = 1, 2 do
			local out, angle = row.out[side], math.rad((row.turns and (row.turns[step] or 0) or step) * 30 - 90)
			ends[side].WorldPosition = middle + V(math.sin(angle) * out, math.cos(angle) * out - 2, 0)
		end
	end
	place(0)
	local trail = Instance.new("Trail")
	trail.Attachment0, trail.Attachment1, trail.Lifetime = ends[1], ends[2], 20
	trail.Color, trail.LightInfluence, trail.LightEmission = ColorSequence.new(Color3.new(1, 1, 1)), 0, 0
	trail.Transparency, trail.FaceCamera, trail.Texture, trail.TextureMode, trail.TextureLength = NumberSequence.new(0), true, FACE, Enum.TextureMode.Stretch, 8
	for name, value in row do
		if name ~= "out" and name ~= "turns" then trail[name] = value end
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
