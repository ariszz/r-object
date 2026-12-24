-- What a low graphics quality level leaves out for being small: does the part's Size count, or what its mesh draws?
-- Run in the command bar of an empty place in Edit mode after settings().Rendering.EditQualityLevel = Enum.QualityLevel.Level01, or in a
-- playtest's client after the same with QualityLevel. The FileMesh is one Studio comes with, a flat square 128 studs across,
-- and so is the MeshPart's, a torso 2 by 2 by 1.
-- Columns: the diagonal of the box a thing draws, times 3,780, over its distance times the tangent of half the field of view.
-- Rows, each 150 studs out: ROWS. The Size of a part with a mesh is 0.05 or 20 studs; those with a `turn` are turned 45 degrees about the view.
local FINE = false -- true: 42 to 56 in steps of 1
local MEASURES = if FINE then { 42, 43, 44, 45, 46, 47, 48, 49, 50, 51, 52, 53, 54, 55, 56 } else { 10, 14, 18, 22, 26, 32, 40, 44, 60, 66, 74, 84, 100 }
local ROWS = {
	{ "Part", 1 }, { "Part", 1, turn = 45 }, { "Part", 12 }, { "Part", 12, turn = 45 },
	{ "FileMesh", 0.05 }, { "FileMesh", 20 }, { "FileMesh", 0.05, turn = 45 },
	-- its part 80 studs behind it, 80 before it, and 40 before it by the mesh's Offset
	{ "FileMesh", 0.05, depth = 1 }, { "FileMesh", 0.05, depth = -1 }, { "FileMesh", 0.05, offset = -40 },
	{ "Brick", 0.05 }, { "Brick", 0.05, long = 12, turn = 45 }, { "Brick", 20, offset = -40 },
	{ "Sphere", 0.05 }, { "Cylinder", 20 }, { "Wedge", 0.05 }, { "Head", 0.05 }, { "BlockMesh", 20 },
	{ "MeshPart", 0 }, { "MeshPart", 0, turn = 45 }, { "Union", 0, turn = 45 },
}
local SHIRT, MIDDLE = "rbxasset://avatar/compositing/CompositTShirt.mesh", Vector3.new(95.981, 383.923, 79.87208557128906)
local EYE, OUT, FIELD = Vector3.new(0, 1000, 0), 150, 70
local model = Instance.new("Model")
model.Name = "MeshSizeCull"
local block, half = Instance.new("Part"), Instance.new("Part")
block.Size, half.Size, half.Position = Vector3.new(1, 0.5, 1), Vector3.new(0.5, 1, 1), Vector3.new(0.25, 0, 0)
block.Position, block.Parent, half.Parent = Vector3.new(0, -0.25, 0), workspace, workspace
local union = block:UnionAsync({ half })
block:Destroy()
half:Destroy()
local torso = game:GetService("AssetService"):CreateMeshPartAsync(Content.fromUri("rbxasset://fonts/torso.mesh"))
for r, row in ROWS do
	for c, measure in MEASURES do
		local middle = EYE + Vector3.new((c - (#MEASURES + 1) / 2) * 20, ((#ROWS + 1) / 2 - r) * 9.5, -OUT)
		local diagonal = measure * (middle - EYE).Magnitude * math.tan(math.rad(FIELD / 2)) / 3780
		local kind, size = row[1], row[2]
		local turn = CFrame.Angles(0, 0, math.rad(row.turn or 0))
		local offset = Vector3.new(0, 0, row.offset or 0)
		local part = if kind == "MeshPart" then torso:Clone() elseif kind == "Union" then union:Clone() else Instance.new("Part")
		part.Anchored, part.CanCollide, part.CastShadow = true, false, false
		part.Material, part.Color = Enum.Material.SmoothPlastic, Color3.new(0, 0, 0)
		if kind == "MeshPart" then
			part.Size, part.CFrame = Vector3.new(2, 2, 1) / 3 * diagonal, CFrame.new(middle) * turn
		elseif kind == "Union" then
			part.UsePartColor = true
			part.Size, part.CFrame = Vector3.one * diagonal / math.sqrt(3), CFrame.new(middle) * turn
		elseif kind == "Part" then
			-- (here the second figure is how many times as long as wide it is)
			part.Size, part.CFrame = Vector3.new(size, 1, 1).Unit * diagonal, CFrame.new(middle) * turn
		else
			local mesh = Instance.new(if kind == "BlockMesh" then "BlockMesh" else "SpecialMesh")
			local back = -offset
			if kind == "FileMesh" then
				mesh.MeshType, mesh.MeshId = Enum.MeshType.FileMesh, SHIRT
				mesh.Scale = Vector3.new(diagonal / math.sqrt(2) / 128, diagonal / math.sqrt(2) / 128, row.depth or 1 / 1024)
				back -= MIDDLE * mesh.Scale
			else
				if kind ~= "BlockMesh" then
					mesh.MeshType = Enum.MeshType[kind]
				end
				mesh.Scale = Vector3.new(row.long or 1, 1, 1).Unit * diagonal / size
			end
			mesh.Offset = offset
			mesh.Parent = part
			part.Size, part.CFrame = Vector3.one * size, CFrame.new(middle) * turn * CFrame.new(back)
		end
		part.Parent = model
	end
end
model.Parent = workspace
local Lighting = game:GetService("Lighting")
Lighting.ClockTime, Lighting.Brightness, Lighting.GlobalShadows = 14, 2, false
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, FIELD
camera.CFrame = CFrame.new(EYE)
