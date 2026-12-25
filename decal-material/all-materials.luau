-- Decals over every Material: on a FileMesh ball and on a Part ball, black and grey. The parts are at Transparency 1.
local M = Enum.Material
local MATERIALS = {
	M.SmoothPlastic, M.Plastic, M.Neon, M.Wood, M.WoodPlanks, M.Marble, M.Slate, M.Concrete, M.Granite, M.Brick, M.Pebble, M.Cobblestone, M.CorrodedMetal, M.DiamondPlate, M.Foil, M.Metal, M.Grass, M.Sand, M.Fabric, M.Ice, M.Glass, M.ForceField,
	M.Basalt, M.CrackedLava, M.Limestone, M.Pavement, M.Rock, M.Sandstone, M.LeafyGrass, M.Snow, M.Mud, M.Ground, M.Asphalt, M.Salt, M.Glacier, M.Cardboard, M.Carpet, M.CeramicTiles, M.ClayRoofTiles, M.RoofShingles, M.Leather, M.Plaster, M.Rubber, M.SmoothPlastic,
}
local COLORS = { Color3.new(0, 0, 0), Color3.new(0.5, 0.5, 0.5) }
local model = Instance.new("Model")
model.Name = "DecalMaterials"
for i, material in MATERIALS do
	local column, tier = (i - 1) % 22, (i - 1) // 22
	for c, color in COLORS do
		for kind = 1, 2 do
			local part = Instance.new("Part")
			part.Name = `{material.Name}{c}{kind}`
			part.Anchored, part.CanCollide, part.CastShadow, part.Material, part.Transparency = true, false, false, material, 1
			part.TopSurface, part.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
			part.Position = Vector3.new((column - 10.5) * 3.1, 2000 + (3.5 - tier * 4 - (c - 1) * 2 - (kind - 1)) * 3.1, 0)
			if kind == 1 then
				part.Size = Vector3.one
				local mesh = Instance.new("SpecialMesh")
				mesh.MeshType, mesh.MeshId, mesh.Scale, mesh.Parent = Enum.MeshType.FileMesh, "rbxasset://models/MaterialManager/smooth_sphere.mesh", Vector3.one * (1.4 / 85.62813568), part
			else
				part.Shape, part.Size = Enum.PartType.Ball, Vector3.one * 2.8
			end
			for _, face in if kind == 1 then { Enum.NormalId.Front } else Enum.NormalId:GetEnumItems() do
				local decal = Instance.new("Decal")
				decal.Texture, decal.Color3, decal.Face, decal.Parent = "rbxasset://textures/SelfView/whiteRect.png", color, face, part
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
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 30
camera.CFrame = CFrame.new(0, 2000, 60)
