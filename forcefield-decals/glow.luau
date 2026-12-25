-- Decals on ForceField parts: which is on top, the Decal or the ForceField's glow. Run in the command bar of an empty place.
-- Rows: Shape Ball, Block, a FileMesh ball with a TextureId, a MeshType Head. Columns, in groups of four per Transparency of the part
-- (0, 0.3, 0.6): no Decal, black Decals, black ones at Transparency 0.5, red ones of Color3 4.
local BALL, WHITE = "rbxasset://models/MaterialManager/smooth_sphere.mesh", "rbxasset://textures/SelfView/whiteRect.png"
local DECALS = { false, { Color3.new(0, 0, 0), 0 }, { Color3.new(0, 0, 0), 0.5 }, { Color3.new(4, 0, 0), 0 } }
local model = Instance.new("Model")
model.Name = "ForceFieldDecals"
for r, row in { "Ball", "Block", "FileMesh", "Head" } do
	for t, transparency in { 0, 0.3, 0.6 } do
		for d, look in DECALS do
			local part = Instance.new("Part")
			part.Name, part.Anchored, part.CastShadow, part.Material, part.Transparency = `{row}{t}{d}`, true, false, Enum.Material.ForceField, transparency
			part.Color = Color3.new(1, 1, 1)
			part.TopSurface, part.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
			part.Size = Vector3.one * 2.8
			part.CFrame = CFrame.new(((t - 1) * 4 + d - 6.5) * 3.6 + (t - 2) * 0.8, 2000 + (2.5 - r) * 4.4, 0) * CFrame.Angles(math.rad(25), math.rad(35), 0)
			if row == "Ball" then
				part.Shape = Enum.PartType.Ball
			elseif row ~= "Block" then
				local mesh = Instance.new("SpecialMesh")
				mesh.MeshType = Enum.MeshType[row]
				if row == "FileMesh" then
					mesh.MeshId, mesh.TextureId, mesh.Scale = BALL, WHITE, Vector3.one * (1.4 / 85.62813568)
				end
				mesh.Parent = part
			end
			for _, face in if not look then {} elseif row == "FileMesh" or row == "Head" then { Enum.NormalId.Front } else Enum.NormalId:GetEnumItems() do
				local decal = Instance.new("Decal")
				decal.Texture, decal.Color3, decal.Transparency, decal.Face, decal.Parent = WHITE, look[1], look[2], face, part
			end
			part.Parent = model
		end
	end
end
model.Parent = workspace
local Lighting = game:GetService("Lighting")
Lighting:ClearAllChildren()
Instance.new("Sky", Lighting)
Lighting.ClockTime, Lighting.Brightness, Lighting.GlobalShadows, Lighting.ExposureCompensation = 14.5, 3, true, 0
Lighting.Ambient, Lighting.OutdoorAmbient = Color3.fromRGB(70, 70, 70), Color3.fromRGB(70, 70, 70)
Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = 1, 1
Lighting.FogEnd, Lighting.FogStart, Lighting.GeographicLatitude, Lighting.ShadowSoftness = 1e5, 0, 0, 0.2
Lighting.ColorShift_Top, Lighting.ColorShift_Bottom = Color3.new(), Color3.new()
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 24
camera.CFrame = CFrame.new(0, 2000, 60)
