-- In which order the Decals of two parts draw, red's and blue's, half see-through. Run in the command bar of an empty place.
-- Rows, parts at Transparency 1, red's Decal at ZIndex 5 and blue's at 1: a ball mesh Studio comes with as a flat FileMesh, both parts on
-- one centre; blocks on one centre; the meshes with red's centre 0.01 studs further away; and on one centre with both at ZIndex 1.
-- Columns: red larger, red's part made first and then blue's made first; blue larger, the same two. 32 see-through things in all.
local BALL, WHITE = "rbxasset://models/MaterialManager/smooth_sphere.mesh", "rbxasset://textures/SelfView/whiteRect.png"
local RED, BLUE = Color3.new(1, 0, 0), Color3.new(0, 0, 1)
local model = Instance.new("Model")
model.Name = "Order"
model.Parent = workspace
local back = Instance.new("Part")
back.Anchored, back.Material, back.Size, back.Position, back.Color = true, Enum.Material.SmoothPlastic, Vector3.new(60, 40, 1), Vector3.new(0, 2000, -14), Color3.new(0, 0, 0)
back.Parent = model
for row = 1, 4 do
	for column = 1, 4 do
		-- (each pair at a distance of its own)
		local at = Vector3.new((column - 2.5) * 3.4, 2000 + (2.5 - row) * 3.4, (row * 4 + column) * -0.2)
		for _, color in if column % 2 == 1 then { RED, BLUE } else { BLUE, RED } do
			local side = if (color == RED) == (column <= 2) then 2.8 else 2
			local part = Instance.new("Part")
			part.Name, part.Anchored, part.CastShadow, part.Transparency = if color == RED then "Red" else "Blue", true, false, 1
			part.Material, part.Size = Enum.Material.SmoothPlastic, Vector3.new(side, side, 0.4)
			part.Position = at - Vector3.new(0, 0, if color == RED and row == 3 then 0.01 else 0)
			if row ~= 2 then
				local mesh = Instance.new("SpecialMesh")
				mesh.MeshType, mesh.MeshId, mesh.Scale = Enum.MeshType.FileMesh, BALL, Vector3.new(side, side, 0.02) / (2 * 85.62813568)
				mesh.Parent = part
			end
			local decal = Instance.new("Decal")
			decal.Texture, decal.Color3, decal.Transparency, decal.Face = WHITE, color, 0.5, Enum.NormalId.Back
			decal.ZIndex = if color == RED and row ~= 4 then 5 else 1
			decal.Parent = part
			part.Parent = model
		end
	end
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
