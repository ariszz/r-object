-- Which depth a see-through FileMesh takes its depth-of-field blur from: its part's or its mesh's.
-- Run in the command bar of an empty place in Edit mode, graphics quality level 21. It draws a mesh Studio comes with.
-- Everything more than 2 studs from 20 studs off blurs. Top row, left to right, each drawn 20 studs off: a see-through block, a
-- FileMesh with its part 1.25 studs behind it, one with its part 79.9 behind it. Bottom row, each drawn 80 studs off: a block, a
-- FileMesh with its part 1.25 studs behind it, one with its part 79.9 before it, by the camera.
local SHIRT, MIDDLE = "rbxasset://avatar/compositing/CompositTShirt.mesh", Vector3.new(95.981, 383.923, 79.87208557128906)
local model = Instance.new("Model")
model.Name = "MeshBlur"
local function part(size, cframe, color, transparency)
	local made = Instance.new("Part")
	made.Anchored, made.CanCollide, made.CastShadow = true, false, false
	made.Material, made.Color, made.Transparency = Enum.Material.SmoothPlastic, color, transparency
	made.Size, made.CFrame = size, cframe
	made.Parent = model
	return made
end
for r, distance in { 20, 80 } do
	for c, depth in { 0, 1 / 64, if r == 1 then 1 else -1 } do
		local width = distance / 5
		local middle = Vector3.new((c - 2) * distance / 3.2, 1000 + (1.5 - r) * distance / 3.4, -distance)
		if c == 1 then
			part(Vector3.new(width, width, 0.05), CFrame.new(middle), Color3.new(1, 0, 0), 0.3)
		else
			local scale = Vector3.new(width / 128, width / 128, depth)
			local mesh = Instance.new("SpecialMesh")
			mesh.MeshType, mesh.MeshId, mesh.Scale = Enum.MeshType.FileMesh, SHIRT, scale
			mesh.Parent = part(Vector3.one, CFrame.new(middle - MIDDLE * scale), Color3.new(1, 0, 0), 0.3)
		end
	end
end
part(Vector3.new(400, 300, 1), CFrame.new(0, 1000, -200), Color3.new(1, 1, 1), 0)
model.Parent = workspace
local Lighting = game:GetService("Lighting")
Lighting.ClockTime, Lighting.Brightness, Lighting.GlobalShadows = 14, 2, false
Lighting.Ambient, Lighting.OutdoorAmbient = Color3.new(0.5, 0.5, 0.5), Color3.new(0.5, 0.5, 0.5)
for _, child in Lighting:GetChildren() do
	if child:IsA("PostEffect") then
		child:Destroy()
	end
end
local blur = Instance.new("DepthOfFieldEffect")
blur.FocusDistance, blur.InFocusRadius, blur.FarIntensity, blur.NearIntensity = 20, 2, 1, 0
blur.Parent = Lighting
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 40
camera.CFrame = CFrame.new(0, 1000, 0)
