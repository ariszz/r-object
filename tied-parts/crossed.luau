-- The scene board's crossed panes (sorting/crossed-SmoothPlastic), made fresh and made in the frame that destroys the ones before. Run
-- in the command bar of an empty place. Columns: red at 45 degrees made first, then blue at -45; blue first; red first with the turns
-- swapped; blue first with the turns swapped.
-- REBUILD: the scene is built twice, the first one destroyed "frame": in the frame that builds the second; "pause": half a second before.
local REBUILD = ""
local RED, BLUE = Color3.new(1, 0.2, 0.2), Color3.new(0.2, 0.2, 1)
local function build()
	local model = Instance.new("Model")
	model.Name = "Crossed"
	model.Parent = workspace
	for column = 1, 4 do
		for _, color in if column % 2 == 1 then { RED, BLUE } else { BLUE, RED } do
			local part = Instance.new("Part")
			part.Name, part.Anchored, part.Material, part.Color, part.Transparency = if color == RED then "Red" else "Blue", true, Enum.Material.SmoothPlastic, color, 0.5
			part.Size = Vector3.new(4, 4, 0.2)
			part.CFrame = CFrame.new((column - 2.5) * 4, 2000, column * -0.2) * CFrame.Angles(0, math.rad(if (color == RED) == (column <= 2) then 45 else -45), 0)
			part.Parent = model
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
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 10
camera.CFrame = CFrame.new(0, 2000, 60)
