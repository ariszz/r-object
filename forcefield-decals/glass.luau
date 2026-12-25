-- Black Decals on ForceField parts, with Glass panes before and behind them. Run in the command bar of an empty place.
-- Rows: Shape Ball, Block, a FileMesh ball with a TextureId, the same one without. Columns, per Transparency of the part (0, 0.3): no pane, a
-- red Glass pane at Transparency 0.5 whose middle is 3 studs before the part's, one 3 studs behind it, and a SmoothPlastic one 3 studs before.
local BALL, WHITE = "rbxasset://models/MaterialManager/smooth_sphere.mesh", "rbxasset://textures/SelfView/whiteRect.png"
local model = Instance.new("Model")
model.Name = "ForceFieldGlass"
local function make(name, material, transparency, size, cframe, color)
	local part = Instance.new("Part")
	part.Name, part.Anchored, part.CastShadow, part.Material, part.Transparency = name, true, false, material, transparency
	part.TopSurface, part.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
	part.Size, part.CFrame, part.Color = size, cframe, color
	return part
end
for r, row in { "Ball", "Block", "FileMesh", "Bare" } do
	for t, transparency in { 0, 0.3 } do
		for p, pane in { false, "Glass", -3, "SmoothPlastic" } do
			local at = Vector3.new(((t - 1) * 4 + p - 4.5) * 5 + (t - 1.5) * 0.8, 2000 + (2.5 - r) * 4.6, 0)
			local part = make(`{row}{t}{p}`, Enum.Material.ForceField, transparency, Vector3.one * 2.8, CFrame.new(at) * CFrame.Angles(math.rad(25), math.rad(35), 0), Color3.new(1, 1, 1))
			if row == "Ball" then
				part.Shape = Enum.PartType.Ball
			elseif row ~= "Block" then
				local mesh = Instance.new("SpecialMesh")
				mesh.MeshType = Enum.MeshType.FileMesh
				mesh.MeshId, mesh.TextureId, mesh.Scale = BALL, if row == "Bare" then "" else WHITE, Vector3.one * (1.4 / 85.62813568)
				mesh.Parent = part
			end
			for _, face in if row == "FileMesh" or row == "Bare" then { Enum.NormalId.Front } else Enum.NormalId:GetEnumItems() do
				local decal = Instance.new("Decal")
				decal.Texture, decal.Color3, decal.Face, decal.Parent = WHITE, Color3.new(0, 0, 0), face, part
			end
			part.Parent = model
			if pane then
				local glass = pane ~= "SmoothPlastic"
				make("Pane", if glass then Enum.Material.Glass else Enum.Material.SmoothPlastic, 0.5, Vector3.new(2, 4, 0.2), CFrame.new(at + Vector3.new(1, 0, if pane == -3 then -3 else 3)), Color3.new(1, 0, 0)).Parent = model
			end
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
