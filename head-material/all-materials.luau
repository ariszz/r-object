return function(Context)
local V, C3, A = Vector3.new, Color3.fromRGB, CFrame.Angles
local Players, Lighting = game:GetService("Players"), game:GetService("Lighting")
for _, e in Lighting:GetChildren() do e:Destroy() end
for _, e in workspace:GetChildren() do if e.Name == "EV" then e:Destroy() end end
Lighting.ClockTime, Lighting.GeographicLatitude, Lighting.Brightness, Lighting.GlobalShadows, Lighting.ShadowSoftness = 13, -50, 3, true, 0.2
Lighting.Ambient, Lighting.OutdoorAmbient, Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale, Lighting.ExposureCompensation = C3(70, 70, 70), C3(70, 70, 70), 1, 1, 0
Lighting.ColorShift_Top, Lighting.ColorShift_Bottom = Color3.new(), Color3.new()
local model = Instance.new("Folder"); model.Name = "EV"; model.Parent = workspace
local function part(size, cframe, color, parent)
	local new = Instance.new("Part")
	new.Anchored, new.Material, new.Color, new.Size, new.CFrame = true, Enum.Material.SmoothPlastic, color or C3(163, 162, 165), size, cframe
	new.TopSurface, new.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
	new.Parent = parent or model
	return new
end
local Y = 500
part(V(120, 1, 60), CFrame.new(0, Y - 0.5, 0), C3(120, 120, 120)).Name = "Floor"
part(V(120, 60, 1), CFrame.new(0, Y + 30, -12), C3(150, 150, 150)).Name = "Wall"
-- a classic head in place of the avatar's mesh, whose asset only a signed-in reader gets; scaling off, so its Size stays as written
local function classic(m, h, kind)
	h.AutomaticScalingEnabled = false
	local old, new = m:FindFirstChild("Head"), Instance.new("Part")
	new.Size, new.CFrame, new.Color, new.CanCollide, new.Material, new.TopSurface, new.BottomSurface = V(1.2, 1.2, 1.2), old.CFrame, old.Color, false, old.Material, Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
	local shape = Instance.new("SpecialMesh"); shape.MeshType, shape.Parent = kind, new
	if kind == Enum.MeshType.FileMesh then shape.MeshId, shape.Scale = "rbxasset://fonts/head.mesh", V(1, 1, 1) end
	local neck
	for _, d in m:GetDescendants() do if d.Name == "Neck" and (d:IsA("JointInstance") or d.ClassName == "AnimationConstraint") then neck = d end end
	for _, c in old:GetChildren() do if c:IsA("Attachment") then c.Parent = new end end
	h.RequiresNeck = false; new.Name = "Head"; new.Parent = m
	if neck then if neck:IsA("JointInstance") then neck.Part1 = new end; if neck.Parent == old then neck.Parent = new end end
	old:Destroy()
	return new
end
local function rig(x, set, z, turn, head, kind)
	local d = Instance.new("HumanoidDescription")
	d.HeadColor, d.LeftArmColor, d.RightArmColor, d.TorsoColor, d.LeftLegColor, d.RightLegColor = C3(234, 184, 146), C3(234, 184, 146), C3(204, 142, 105), C3(13, 105, 172), C3(75, 151, 75), C3(90, 60, 45)
	for k, v in set or {} do (d :: any)[k] = v end
	if head == nil then head = true end
	local m = Players:CreateHumanoidModelFromDescription(d, kind or Enum.HumanoidRigType.R15)
	m.Name = "Rig"
	local s = m:FindFirstChild("Animate"); if s then s:Destroy() end
	local h, root = m:FindFirstChildOfClass("Humanoid"), m:FindFirstChild("HumanoidRootPart")
	if head then classic(m, h, if head == true then Enum.MeshType.Head else head) end
	h.DisplayDistanceType = Enum.HumanoidDisplayDistanceType.None
	h.HealthDisplayType = Enum.HumanoidHealthDisplayType.AlwaysOff
	root.Anchored = true
	m:PivotTo(CFrame.new(x, Y + h.HipHeight + root.Size.Y / 2, z or 0) * A(0, math.rad(180 + (turn or 0)), 0))
	m.Parent = model
	return m, root, h
end
local function camera(from, to, fov)
	local c = workspace.CurrentCamera
	c.CameraType, c.FieldOfView = Enum.CameraType.Scriptable, fov
	c.CFrame = CFrame.lookAt(from, to)
	_G.EVCAM = { c.CFrame, fov }
end

-- 43 materials on heads of one grey, in threes of rows: R15 with a white TextureId under a grey VertexColor, the same mesh on a lone part, R15 and R6 without a TextureId, in the grey as their Color
model:FindFirstChild("Floor"):Destroy()
model.Wall.CFrame = CFrame.new(0, Y + 14, -4)
local MT, WHITE, FACE = Enum.MeshType, "rbxasset://textures/SelfView/whiteRect.png", "rbxasset://textures/face.png"
if Context.L == 1 then
	Lighting.Ambient, Lighting.OutdoorAmbient, Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = Color3.new(), Color3.new(), 0, 0
end
-- the sun behind the camera, 32 degrees up; the heads lean back 16, so that its glint is on every one
Lighting.GeographicLatitude, Lighting.ClockTime = 80, 13
-- a head of 1.2 studs facing the camera; character: "R15", "R6" or none; kind: its SpecialMesh's MeshType; image: its TextureId
local function head(row, x, character, kind, material, transparency, image, vertex)
	local parent = model
	if character then
		parent = Instance.new("Model"); parent.Name = "Rig"
		local h = Instance.new("Humanoid"); h.RigType, h.RequiresNeck, h.DisplayDistanceType, h.HealthDisplayType, h.EvaluateStateMachine = Enum.HumanoidRigType[character], false, Enum.HumanoidDisplayDistanceType.None, Enum.HumanoidHealthDisplayType.AlwaysOff, false
		h.Parent = parent; parent.Parent = model
	end
	local p = part(V(1.2, 1.2, 1.2), CFrame.new(x * 2.3, Y + 28 - row * 2.2, 0) * A(-0.28, 0, 0) * A(0, math.pi, 0), C3(234, 184, 146))
	p.Name, p.Material, p.Transparency = "Head", (Enum.Material :: any)[material], transparency
	local s = Instance.new("SpecialMesh")
	if kind == MT.FileMesh then s.MeshId = "rbxasset://fonts/head.mesh" end
	if image then s.TextureId = image end
	-- (an id makes its mesh a FileMesh: the type last)
	s.MeshType = kind; s.VertexColor = vertex or V(1, 1, 1); s.Parent = p; p.Parent = parent
	return p
end
local MATS = { "Plastic", "SmoothPlastic", "Neon", "Wood", "WoodPlanks", "Marble", "Slate", "Concrete", "Granite", "Brick", "Pebble", "Cobblestone", "Rock", "Sandstone", "Basalt", "CrackedLava", "Limestone", "Pavement",
	"CorrodedMetal", "DiamondPlate", "Foil", "Metal", "Grass", "LeafyGrass", "Sand", "Fabric", "Snow", "Mud", "Ground", "Asphalt", "Salt", "Ice", "Glacier", "Glass", "ForceField", "Cardboard",
	"Carpet", "CeramicTiles", "ClayRoofTiles", "RoofShingles", "Leather", "Plaster", "Rubber" }
for i, name in MATS do
	local row, x = (i - 1) // 18, (i - 1) % 18 - 8.5
	head(1 + row, x, "R15", MT.FileMesh, name, 0, WHITE, V(0.6, 0.6, 0.6)); head(4 + row, x, nil, MT.FileMesh, name, 0, WHITE, V(0.6, 0.6, 0.6))
	head(7 + row, x, "R15", MT.Head, name, 0).Color = C3(153, 153, 153); head(10 + row, x, "R6", MT.Head, name, 0).Color = C3(153, 153, 153)
end
camera(V(0, Y + 13.7, 60), V(0, Y + 13.7, 0), 25.5)
end
