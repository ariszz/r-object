-- What a see-through SpecialMesh sorts by. Run in the command bar of an empty place.
-- Six rows of red meshes, the middle of each one's box at z = 0, and in six columns a blue part at z = -1 to 1, all at Transparency 0.3.
-- The meshes are flat cards Studio ships, far from their own origins.
local SHIRT, SHIRT_MIDDLE = "rbxasset://avatar/compositing/CompositTShirt.mesh", Vector3.new(95.981, 383.923, 79.872)
-- two sheets 0.869 apart in z: the one under the blue parts is the further one
local LEG, LEG_MIDDLE, LEG_SHEET = "rbxasset://avatar/compositing/CompositRightLegBase.mesh", Vector3.new(665.016, 260.013, 15.355), Vector2.new(695.947, 352.003)

local model = Instance.new("Model")
model.Name = "MeshSort"
local function part(name, size, cframe, color)
	local made = Instance.new("Part")
	made.Name, made.Anchored, made.CanCollide, made.CastShadow = name, true, false, false
	made.Material, made.Color, made.Transparency = Enum.Material.SmoothPlastic, color, 0.3
	made.Size, made.CFrame = size, cframe
	made.Parent = model
	return made
end

local card = Vector3.new(3 / 128, 2.5 / 128, 0)
local rows = {
	{ name = "Behind", scale = card + Vector3.new(0, 0, 0.5) }, -- the part 39.9 studs behind its card
	{ name = "Before", scale = card - Vector3.new(0, 0, 0.5) }, -- 39.9 studs before it
	{ name = "Offset", scale = card + Vector3.new(0, 0, 0.25), offset = Vector3.new(0, 0, 20) }, -- 40.0 behind it, half by the mesh's Offset
	{ name = "Turned", scale = card * Vector3.new(1.5, 1, 1) + Vector3.new(0, 0, 0.5), turn = CFrame.Angles(0, math.rad(45), 0) },
	{ name = "Decal", scale = card + Vector3.new(0, 0, 0.5), decal = true }, -- a Decal on a part at Transparency 1
	{ name = "Sheets", scale = Vector3.new(1 / 64, 1 / 128, 10), sheets = true }, -- the seen sheet 4.3 behind the box's middle
}
for r, row in rows do
	for c, depth in { -1, -0.2, -0.05, 0.05, 0.2, 1 } do
		local x, y = (c - 3.5) * 7, 1000 + (3.5 - r) * 5
		local middle = (if row.sheets then LEG_MIDDLE else SHIRT_MIDDLE) * row.scale + (row.offset or Vector3.zero)
		local at = Vector3.new(x - 0.7, y - 0.4, 0)
		if row.sheets then
			at -= Vector3.new(LEG_SHEET.X - LEG_MIDDLE.X, LEG_SHEET.Y - LEG_MIDDLE.Y, 0) * row.scale
		end
		local turn = row.turn or CFrame.identity
		local red = part(`{row.name}{c}`, Vector3.one, turn + (at - turn * middle), Color3.new(1, 0, 0))
		local mesh = Instance.new("SpecialMesh")
		mesh.MeshType, mesh.MeshId = Enum.MeshType.FileMesh, if row.sheets then LEG else SHIRT
		mesh.Scale, mesh.Offset = row.scale, row.offset or Vector3.zero
		mesh.Parent = red
		if row.decal then
			local decal = Instance.new("Decal")
			decal.Texture, decal.Color3, decal.Transparency = "rbxasset://textures/SelfView/whiteRect.png", red.Color, 0.3
			decal.Parent = red
			red.Transparency = 1
		end
		part(`Blue{r}{c}`, Vector3.new(3, 2.5, 0.05), CFrame.new(x + 0.7, y + 0.4, depth), Color3.new(0, 0, 1))
	end
end
model.Parent = workspace

local Lighting = game:GetService("Lighting")
Lighting.ClockTime, Lighting.Brightness, Lighting.GlobalShadows = 14, 2, false
Lighting.Ambient, Lighting.OutdoorAmbient = Color3.new(0.5, 0.5, 0.5), Color3.new(0.5, 0.5, 0.5)
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 24
camera.CFrame = CFrame.new(0, 1000, 80)
