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
part(V(200, 100, 1), CFrame.new(0, 0, -30), 0)
local holder = part(Vector3.one, CFrame.new(0, 0, 0), 1)
local Lighting = game:GetService("Lighting")
Lighting.Brightness, Lighting.GlobalShadows = 0, false
Lighting.Ambient, Lighting.OutdoorAmbient = Color3.new(1, 1, 1), Color3.new(1, 1, 1)
Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = 0, 0
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 20
camera.CFrame = CFrame.lookAt(V(0, 0, 60), V(0, 0, 0))
-- Small plain Trails with FaceCamera: 16 whose Attachments turn around their own middle and 16 whose middle goes a way and half of it back,
-- at places and angles that don't come out even
local HEIGHT = 0
local random = Random.new(7)
local movers = {}
for index = 1, 32 do
	local spins = index <= 16
	local middle = V(((index - 1) % 8 - 3.5) * 5, HEIGHT + 7 - (index - 1) // 8 * 4.7, 0) + V(random:NextNumber(-0.3, 0.3), random:NextNumber(-0.3, 0.3), 0)
	local angle, turn, way = random:NextNumber(0, 6.28), random:NextNumber(0.3, 0.6), random:NextNumber(0, 6.28)
	local ends = { Instance.new("Attachment"), Instance.new("Attachment") }
	ends[1].Parent, ends[2].Parent = holder, holder
	local function place(step)
		for side = 1, 2 do
			local out = 3 - side * 2
			if spins then
				ends[side].WorldPosition = middle + V(math.cos(angle + step * turn), math.sin(angle + step * turn), 0) * 1.7 * out
			else
				ends[side].WorldPosition = middle + V(math.cos(way), math.sin(way), 0) * (({ [0] = -1, 1 })[step] or 0) * 1.7 + V(0, 0, out)
			end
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
