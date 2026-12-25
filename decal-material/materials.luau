-- What a Decal shines by on a part that a FileMesh or a Head draws. Run in the command bar of an empty place.
-- Black Decals on parts at Transparency 1, under the sun alone. Columns: the part's Material. Rows: a Part of Shape Ball, then the
-- same ball as a FileMesh (one Studio comes with), the same with a TextureId, and a MeshType Head.
local M, BALL, WHITE = Enum.Material, "rbxasset://models/MaterialManager/smooth_sphere.mesh", "rbxasset://textures/SelfView/whiteRect.png"
local MATERIALS = { M.SmoothPlastic, M.Plastic, M.Neon, M.Sand, M.Fabric }
local ROWS = { "Ball", "FileMesh", "Textured", "Head" }
local model = Instance.new("Model")
model.Name = "DecalMaterial"
for r, row in ROWS do
	for c, material in MATERIALS do
		local part = Instance.new("Part")
		part.Name, part.Anchored, part.CastShadow, part.Material, part.Transparency = row .. material.Name, true, false, material, 1
		part.TopSurface, part.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
		part.Size, part.Position = Vector3.one * 4, Vector3.new((c - 3) * 5, 1000 + (2.5 - r) * 5, 0)
		if row == "Ball" then
			part.Shape = Enum.PartType.Ball
		else
			local mesh = Instance.new("SpecialMesh")
			mesh.MeshType = if row == "Head" then Enum.MeshType.Head else Enum.MeshType.FileMesh
			if row ~= "Head" then
				mesh.MeshId, mesh.Scale = BALL, Vector3.one * (2 / 85.62813568)
				mesh.TextureId = if row == "Textured" then WHITE else ""
			end
			mesh.Parent = part
		end
		-- (one is drawn all over a FileMesh and a Head, and one side of a Ball)
		for _, face in if row == "Ball" then Enum.NormalId:GetEnumItems() else { Enum.NormalId.Front } do
			local decal = Instance.new("Decal")
			decal.Texture, decal.Color3, decal.Face, decal.Parent = WHITE, Color3.new(0, 0, 0), face, part
		end
		part.Parent = model
	end
end
model.Parent = workspace

local Lighting = game:GetService("Lighting")
Lighting:ClearAllChildren()
Lighting.ClockTime, Lighting.GeographicLatitude, Lighting.Brightness, Lighting.GlobalShadows = 14, 0, 3, false
Lighting.Ambient, Lighting.OutdoorAmbient, Lighting.ExposureCompensation = Color3.new(), Color3.new(), 0
Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = 0, 0
Lighting.ColorShift_Top, Lighting.ColorShift_Bottom, Lighting.FogEnd = Color3.new(), Color3.new(), 1e5
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 24
camera.CFrame = CFrame.new(0, 1000, 60)
