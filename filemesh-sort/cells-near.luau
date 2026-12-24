-- As cells.luau with the red one's part a few studs from its mesh, and with Offset: does the part's 128-stud cell along X count, or its
-- place moved by Offset? Run in the command bar of an empty place in Edit mode, graphics quality level 21. It draws a mesh Studio comes with.
-- Columns from the right, the red one's part and that place moved by Offset (the blue one's part is at X 0.75 for the plane at X 2 and at
-- X -3.25 for the plane at X -2, without Offset):
--   1. plane 2: part -2.99, no Offset     2. plane -2: part 2.99, no Offset
--   3. plane 2: part -3.25, moved 0.75    4. plane -2: part 0.75, moved -3.25
--   5. plane 2: part 4.75, moved 0.75     6. plane -2: part -7.25, moved -3.25
-- Top row: the red card made first; bottom: the blue one.
local SHIRT, MIDDLE = "rbxasset://avatar/compositing/CompositTShirt.mesh", Vector3.new(95.981, 383.923, 79.87208557128906)
local model = Instance.new("Model")
model.Name = "MeshCells"
local function card(name, plane, depth, offset, y, z, color)
	local scale = Vector3.new(3 / 128, 2.5 / 128, depth)
	local made = Instance.new("Part")
	made.Name, made.Anchored, made.CanCollide, made.CastShadow = name, true, false, false
	made.Material, made.Color, made.Size = Enum.Material.SmoothPlastic, color, Vector3.one
	-- the mesh's Z along the world's X
	made.CFrame = CFrame.new(plane - 79.87208557128906 * depth - offset, y - MIDDLE.Y * scale.Y, z + MIDDLE.X * scale.X, 0, 0, 1, 0, 1, 0, -1, 0, 0)
	local mesh = Instance.new("SpecialMesh")
	mesh.MeshType, mesh.MeshId, mesh.Scale = Enum.MeshType.FileMesh, SHIRT, scale
	mesh.Offset = Vector3.new(0, 0, offset)
	mesh.Parent = made
	made.Parent = model
end
-- each: the plane both faces lie in along X, and the red mesh's Scale and Offset along its Z
for c, case in { { 2, 1 / 16, 0 }, { -2, -1 / 16, 0 }, { 2, 1 / 64, 4 }, { -2, 1 / 64, -4 }, { 2, 1 / 64, -4 }, { -2, 1 / 64, 4 } } do
	for r, first in { "red", "blue" } do
		local y, z = 1000 + (1.5 - r) * 6, (c - 3.5) * 7
		local function red() card(`Red{c}{r}`, case[1], case[2], case[3], y - 0.4, z - 0.7, Color3.new(1, 0, 0)) end
		local function blue() card(`Blue{c}{r}`, case[1], 1 / 64, 0, y + 0.4, z + 0.7, Color3.new(0, 0, 1)) end
		if first == "red" then red() blue() else blue() red() end
	end
end
model.Parent = workspace
local Lighting = game:GetService("Lighting")
Lighting.ClockTime, Lighting.Brightness, Lighting.GlobalShadows = 14, 2, false
Lighting.Ambient, Lighting.OutdoorAmbient = Color3.new(0.5, 0.5, 0.5), Color3.new(0.5, 0.5, 0.5)
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 24
camera.CFrame = CFrame.new(60, 1000, 0, 0, 0, 1, 0, 1, 0, -1, 0, 0)
