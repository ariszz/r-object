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
local Mode = Enum.TextureMode
-- MaxLength on Trails of six segments whose ends go by different steps (`slide`) or around a middle, `out` studs from it
local LONG, SHORT, EVEN = { 2, 3, 5, 6, 8, 9 }, { 1, 3, 4, 6, 7, 9 }, { 1.5, 3, 4.5, 6, 7.5, 9 }
local STOPS, WAITS = { 1.5, 3, 4.5, 4.5, 4.5, 4.5 }, { 0, 0, 0, 1.5, 3, 4.5 }
local rows = {
	{ out = { 3, 0 }, MaxLength = 5 }, { out = { 3.9, 2.1 }, MaxLength = 8 }, { out = { 3, 1 }, MaxLength = 4.7 }, { out = { 1.5, -1.5 }, MaxLength = 3 },
	{ slide = { LONG, SHORT }, MaxLength = 5 }, { slide = { LONG, SHORT }, MaxLength = 5, TextureMode = Mode.Static }, { slide = { EVEN, STOPS }, MaxLength = 3.5 }, { out = { 3, 1 }, MaxLength = 4, TextureMode = Mode.Static },
}
local movers = {}
for index, row in rows do
	local middle = holder.Position + V(((index - 1) % 4 - 1.5) * 10, 3.5 - (index - 1) // 4 * 9, 0)
	local ends = { Instance.new("Attachment"), Instance.new("Attachment") }
	ends[1].Parent, ends[2].Parent = holder, holder
	local function place(step)
		for side = 1, 2 do
			if row.slide then
				ends[side].WorldPosition = middle + V((row.slide[side][step] or 0) - 4.5, 3 - side * 2, 0)
			else
				local out, angle = row.out[side], math.rad((row.turns and (row.turns[step] or 0) or step) * 30 - 90)
				ends[side].WorldPosition = middle + V(math.sin(angle) * out, math.cos(angle) * out - 2, 0)
			end
		end
	end
	place(0)
	local trail = Instance.new("Trail")
	trail.Attachment0, trail.Attachment1, trail.Lifetime = ends[1], ends[2], 20
	trail.Color, trail.LightInfluence, trail.LightEmission = ColorSequence.new(Color3.new(1, 1, 1)), 0, 0
	trail.Transparency, trail.FaceCamera, trail.Texture, trail.TextureMode, trail.TextureLength = NumberSequence.new(0), false, STRIPE, Mode.Wrap, 0.75
	for name, value in row do
		if name ~= "slide" and name ~= "out" then trail[name] = value end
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
