-- Which of two see-through parts on one centre is on top. Run in the command bar of an empty place.
-- Rows: SmoothPlastic blocks and balls, Neon balls, and a ball mesh Studio comes with as a flat FileMesh. Columns: red larger, red made
-- first and then blue made first; blue larger, the same two. 32 see-through parts in all, as with more Studio's order follows no rule.
-- REBUILD: the scene is built twice, the first one destroyed "frame": in the frame that builds the second; "pause": half a second before.
local REBUILD = ""
local BALL = "rbxasset://models/MaterialManager/smooth_sphere.mesh"
local RED, BLUE = Color3.new(1, 0, 0), Color3.new(0, 0, 1)
local function build()
	local model = Instance.new("Model")
	model.Name = "Order"
	model.Parent = workspace
	local back = Instance.new("Part")
	back.Anchored, back.Material, back.Size, back.Position, back.Color = true, Enum.Material.SmoothPlastic, Vector3.new(60, 40, 1), Vector3.new(0, 2000, -14), Color3.new(0, 0, 0)
	back.Parent = model
	for row, kind in { "Block", "Ball", "Neon", "FileMesh" } do
		for column = 1, 4 do
			-- (each pair at a distance of its own)
			local at = Vector3.new((column - 2.5) * 3.4, 2000 + (2.5 - row) * 3.4, (row * 4 + column) * -0.2)
			for _, color in if column % 2 == 1 then { RED, BLUE } else { BLUE, RED } do
				local side = if (color == RED) == (column <= 2) then 2.8 else 2
				local part = Instance.new("Part")
				part.Name, part.Anchored, part.CastShadow, part.Transparency = if color == RED then "Red" else "Blue", true, false, 0.5
				part.Material = if kind == "Neon" then Enum.Material.Neon else Enum.Material.SmoothPlastic
				part.Color, part.Position, part.Size = color, at, if kind == "Block" then Vector3.new(side, side, 0.4) else Vector3.one * side
				if kind == "Ball" or kind == "Neon" then part.Shape = Enum.PartType.Ball end
				if kind == "FileMesh" then
					local mesh = Instance.new("SpecialMesh")
					mesh.MeshType, mesh.MeshId, mesh.Scale = Enum.MeshType.FileMesh, BALL, Vector3.new(side, side, 0.02) / (2 * 85.62813568)
					mesh.Parent = part
				end
				part.Parent = model
			end
		end
	end
	return model
end
local model = build()
if REBUILD ~= "" then
	task.wait(0.5)
	model:Destroy()
	if REBUILD == "pause" then task.wait(0.5) end
	build()
end
local Lighting = game:GetService("Lighting")
Lighting:ClearAllChildren()
Lighting.ClockTime, Lighting.GeographicLatitude, Lighting.Brightness, Lighting.GlobalShadows = 14, 0, 0, false
Lighting.Ambient, Lighting.OutdoorAmbient, Lighting.ExposureCompensation = Color3.new(1, 1, 1), Color3.new(1, 1, 1), 0
Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale, Lighting.FogEnd = 0, 0, 1e5
Lighting.ColorShift_Top, Lighting.ColorShift_Bottom = Color3.new(), Color3.new()
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 16
camera.CFrame = CFrame.new(0, 2000, 60)
