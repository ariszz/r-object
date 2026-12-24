-- How far a low graphics quality level draws a mesh: from the camera to its part, or to what it draws?
-- Run in the command bar of an empty place in Edit mode after settings().Rendering.EditQualityLevel = Enum.QualityLevel.Level01. The
-- FileMesh is one Studio comes with, a flat square 128 studs across, drawn 12 studs across here.
-- Rows: a flat block, a FileMesh on a 0.05-stud part, one with its part 160 studs behind it, one with it 160 before it, one on a 20-stud
-- part; then the same five with the columns the other way round. Columns: how far its middle is from the camera.
local DISTANCES = { 280, 296, 304, 330, 370, 410, 450, 485, 496, 504, 515, 540, 580, 640 }
local ROWS = { { "Part" }, { "FileMesh", 0.05 }, { "FileMesh", 0.05, 2 }, { "FileMesh", 0.05, -2 }, { "FileMesh", 20 } }
local SHIRT, MIDDLE = "rbxasset://avatar/compositing/CompositTShirt.mesh", Vector3.new(95.981, 383.923, 79.87208557128906)
local EYE = Vector3.new(0, 1000, 0)
local model = Instance.new("Model")
model.Name = "MeshDistance"
for r = 1, 2 * #ROWS do
	local row = ROWS[(r - 1) % #ROWS + 1]
	for c = 1, #DISTANCES do
		local distance = DISTANCES[if r > #ROWS then #DISTANCES + 1 - c else c]
		local middle = EYE + Vector3.new((c - 7.5) * 0.2, (5.5 - r) * 0.12, -1).Unit * distance
		local part = Instance.new("Part")
		part.Anchored, part.CanCollide, part.CastShadow = true, false, false
		part.Material, part.Color = Enum.Material.SmoothPlastic, Color3.new(0, 0, 0)
		if row[1] == "Part" then
			part.Size, part.CFrame = Vector3.new(12, 12, 0.05), CFrame.new(middle)
		else
			local mesh = Instance.new("SpecialMesh")
			mesh.MeshType, mesh.MeshId = Enum.MeshType.FileMesh, SHIRT
			mesh.Scale = Vector3.new(12 / 128, 12 / 128, row[3] or 1 / 1024)
			mesh.Parent = part
			part.Size, part.CFrame = Vector3.one * row[2], CFrame.new(middle - MIDDLE * mesh.Scale)
		end
		part.Parent = model
	end
end
model.Parent = workspace
local Lighting = game:GetService("Lighting")
Lighting.ClockTime, Lighting.Brightness, Lighting.GlobalShadows = 14, 2, false
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 70
camera.CFrame = CFrame.new(EYE)
