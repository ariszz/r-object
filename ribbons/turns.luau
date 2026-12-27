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
-- Plain Trails with FaceCamera, the ways their middles go: each step's x, y and, towards the camera, z. Two turn back on themselves
local rows = {
	{ { 1.5, 0 }, { 3, 0 }, { 2.25, 1.3 }, { 1.5, 2.6 } }, { { 1.5, 0 }, { 3, 0 }, { 1.7, 0.75 }, { 0.4, 1.5 } }, { { 2, 0 }, { 4, 0 }, { 2, 0 } }, { { 2, 0 }, { 4, 0 }, { 4, 0, 4 }, { 4, 0, 8 } },
	{ { 2, 0 }, { 4, 0 }, { 4, 0, -4 }, { 4, 0, -8 } }, { { 0, 0, 4 }, { 0, 0, 8 }, { 2, 0, 8 }, { 4, 0, 8 } }, { { 2, 0 }, { 4, 0 }, { 4, 2, 3 }, { 4, 4, 6 } }, { { 2, 0 }, { 4, 0 }, { 2, 0 }, { 2, 1.5 }, { 2, 3 } },
}
local movers = {}
for index, row in rows do
	local middle = holder.Position + V(((index - 1) % 4 - 1.5) * 10, 3.5 - (index - 1) // 4 * 9, 0)
	local ends = { Instance.new("Attachment"), Instance.new("Attachment") }
	ends[1].Parent, ends[2].Parent = holder, holder
	local function place(step)
		local at = if step == 0 then { 0, 0 } else row[step] or row[#row]
		for side = 1, 2 do
			ends[side].WorldPosition = middle + V(at[1] - 3, at[2] - 1, (at[3] or 0) + 3 - side * 2)
		end
	end
	place(0)
	local trail = Instance.new("Trail")
	trail.Attachment0, trail.Attachment1, trail.Lifetime = ends[1], ends[2], 20
	trail.Color, trail.LightInfluence, trail.LightEmission = ColorSequence.new(Color3.new(1, 1, 1)), 0, 0
	trail.Transparency, trail.FaceCamera = NumberSequence.new(0.5), true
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
