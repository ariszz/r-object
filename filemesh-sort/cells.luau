-- Which of two opaque FileMeshes in one plane shows, by the 128-stud cell along X of the part or of the mesh.
-- Run in the command bar of an empty place in Edit mode, graphics quality level 21. It draws a mesh Studio comes with.
-- Columns from the right: both parts near the plane at X 2 and at X -2, then the red one's part 79.9 studs from its mesh, in
-- the cell before the plane's (X 2) and in the one after it (X -2). Top row: the red card made first; bottom: the blue one.
local SHIRT, MIDDLE = "rbxasset://avatar/compositing/CompositTShirt.mesh", Vector3.new(95.981, 383.923, 79.87208557128906)
local model = Instance.new("Model")
model.Name = "MeshCells"
local function card(name, plane, depth, y, z, color)
	local scale = Vector3.new(3 / 128, 2.5 / 128, depth)
	local made = Instance.new("Part")
	made.Name, made.Anchored, made.CanCollide, made.CastShadow = name, true, false, false
	made.Material, made.Color, made.Size = Enum.Material.SmoothPlastic, color, Vector3.one
	-- the mesh's Z along the world's X
	made.CFrame = CFrame.new(plane - MIDDLE.Z * depth, y - MIDDLE.Y * scale.Y, z + MIDDLE.X * scale.X, 0, 0, 1, 0, 1, 0, -1, 0, 0)
	local mesh = Instance.new("SpecialMesh")
	mesh.MeshType, mesh.MeshId, mesh.Scale = Enum.MeshType.FileMesh, SHIRT, scale
	mesh.Parent = made
	made.Parent = model
end
-- each: the plane both faces lie in along X, and the red mesh's Scale along its Z (the blue one's part is 1.25 studs from the plane)
for c, case in { { 2, 1 / 64 }, { -2, 1 / 64 }, { 2, 1 }, { -2, -1 } } do
	for r, first in { "red", "blue" } do
		local y, z = 1000 + (1.5 - r) * 6, (c - 2.5) * 7
		local function red() card(`Red{c}{r}`, case[1], case[2], y - 0.4, z - 0.7, Color3.new(1, 0, 0)) end
		local function blue() card(`Blue{c}{r}`, case[1], 1 / 64, y + 0.4, z + 0.7, Color3.new(0, 0, 1)) end
		if first == "red" then red() blue() else blue() red() end
	end
end
model.Parent = workspace
local Lighting = game:GetService("Lighting")
Lighting.ClockTime, Lighting.Brightness, Lighting.GlobalShadows = 14, 2, false
Lighting.Ambient, Lighting.OutdoorAmbient = Color3.new(0.5, 0.5, 0.5), Color3.new(0.5, 0.5, 0.5)
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 24
camera.CFrame = CFrame.new(50, 1000, 0, 0, 0, 1, 0, 1, 0, -1, 0, 0)
