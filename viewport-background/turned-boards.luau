-- ViewportFrames that don't fill their SurfaceGui, on a board seen at an angle: the edges of their background and of their world
-- for the command bar of an empty place: ViewportFrames in two SurfaceGuis, seen at a screen scale of 1.25
settings().Rendering.EditQualityLevel = Enum.QualityLevel.Level21
local Target = Instance.new("ScreenGui")
Target.IgnoreGuiInset, Target.ZIndexBehavior, Target.Parent = true, Enum.ZIndexBehavior.Sibling, game:GetService("StarterGui")
local V, C, CF = Vector3.new, Color3.fromRGB, CFrame.new
local M = Enum.Material
local AS = game:GetService("AssetService")
local function New(class, parent, o)
	local new = Instance.new(class)
	for k, v in o or {} do (new :: any)[k] = v end
	new.Parent = parent
	return new
end
local function Part(parent, size, at, o)
	local new = Instance.new("Part")
	new.Anchored, new.Material, new.Color = true, M.SmoothPlastic, C(255, 255, 255)
	new.TopSurface, new.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
	new.Size, new.CFrame = size, if typeof(at) == "Vector3" then CF(at) else at
	for k, v in o or {} do (new :: any)[k] = v end
	new.Parent = parent
	return new
end
-- frames `size` pixels wide, `columns` to a row, 252 apart, from the left at the top
New("Frame", Target, { Size = UDim2.fromScale(1, 1), BackgroundColor3 = C(46, 46, 46), BorderSizePixel = 0, Name = "Back" })
local count = 0
local function VF(o, build, look)
	local vf = Instance.new("ViewportFrame")
	vf.Size, vf.Position = UDim2.fromOffset(240, 240), UDim2.fromOffset(20 + count % 10 * 252, 90 + count // 10 * 252)
	vf.BackgroundColor3, vf.BorderSizePixel = C(60, 70, 90), 0
	count += 1
	vf.Name = "F" .. count
	for k, v in o or {} do (vf :: any)[k] = v end
	look = look or {}
	local camera = New("Camera", vf, { FieldOfView = look.fov or 40, CFrame = CFrame.lookAt(look.eye or V(0, 3, 14), look.at or V(0, 0, 0)) })
	vf.CurrentCamera = camera
	if build then build(vf) end
	vf.Parent = look.parent or Target
	return vf
end
-- a ball above and a turned box below
local function Pair(vf, x, o)
	Part(vf, V(3, 3, 3), V(x, 2.1, 0), o).Shape = Enum.PartType.Ball
	Part(vf, V(2.4, 2.4, 2.4), CF(x, -1.9, 0) * CFrame.Angles(0.3, 0.6, 0), o)
end
-- (the images themselves are kept too)
local kept = (shared :: any).VFImages or {}
;(shared :: any).VFImages = kept
local function Image(n, paint)
	local image = AS:CreateEditableImage({ Size = Vector2.new(n, n) })
	local data = buffer.create(n * n * 4)
	for y = 0, n - 1 do for x = 0, n - 1 do
		local r, g, b, a = paint(x / n, y / n)
		local at = (y * n + x) * 4
		buffer.writeu8(data, at, r) buffer.writeu8(data, at + 1, g) buffer.writeu8(data, at + 2, b) buffer.writeu8(data, at + 3, a or 255)
	end end
	image:WritePixelsBuffer(Vector2.zero, Vector2.new(n, n), data)
	table.insert(kept, image)
	return Content.fromObject(image)
end
local function Check(u, v, n) return (math.floor(u * n) + math.floor(v * n)) % 2 == 0 end

Target:ClearAllChildren()
local player = game:GetService("Players").LocalPlayer
local Home = if player then player:WaitForChild("PlayerGui") else game:GetService("StarterGui")
local old = workspace:FindFirstChild("VFWall") if old then old:Destroy() end
local wall = New("Model", workspace, { Name = "VFWall" })
Part(wall, V(300, 200, 1), V(0, 500, -40), { Color = C(46, 46, 46) })
game:GetService("Lighting"):ClearAllChildren()
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView, camera.CFrame = Enum.CameraType.Scriptable, 42, CFrame.lookAt(V(0, 500, 90), V(0, 500, 0))
local function Bits(vf)
	Part(vf, V(4, 4, 4), CF(-1.5, 0.6, 0) * CFrame.Angles(0.3, 0.6, 0), { Color = C(80, 160, 255) })
	Part(vf, V(3, 3, 1), V(2, -0.6, 2), { Color = C(255, 255, 255), Transparency = 0.5 })
end
local function Wall(vf) Part(vf, V(60, 60, 1), V(0, 0, -4), { Color = C(80, 160, 255) }) end
local looks = { { Bits, 0 }, { Wall, 0 }, { Bits, 0.5 }, { Wall, 1 }, { Bits, 0, 40 }, { Wall, 1, 40 }, { Bits, 0, 0, 20 }, { Wall, 1, 0, 20 }, { Bits, 0.5, 0, 20 }, { Bits, 0, 40, 20 } }
for g, turn in { 35, -50 } do
	local board = Part(wall, V(90, 22, 1), CF(0, 527 - g * 18, 0) * CFrame.Angles(0, math.rad(turn), math.rad(4)), { Color = C(40, 120, 70), Size = V(90, 15, 1) })
	local gui = New("SurfaceGui", nil, { Adornee = board, Face = Enum.NormalId.Back, SizingMode = Enum.SurfaceGuiSizingMode.PixelsPerStud, PixelsPerStud = 20, LightInfluence = 0, ResetOnSpawn = false })
	gui.Name = "VFWorld" .. g
	if Home:FindFirstChild(gui.Name) then Home[gui.Name]:Destroy() end
	gui.Parent = Home
	-- (the board by itself is lit otherwise in the two)
	New("Frame", gui, { Size = UDim2.fromScale(1, 1), BackgroundColor3 = C(40, 120, 70) })
	for i, look in looks do
		local vf = VF({ BackgroundTransparency = look[2], BackgroundColor3 = C(230, 140, 60), Ambient = C(255, 255, 255), LightColor = C(0, 0, 0), Rotation = look[4] or 0 }, look[1], { parent = gui, eye = V(0, 0, 14) })
		vf.Size, vf.Position = UDim2.fromOffset(130, 130), UDim2.fromOffset(25 + (i - 1) * 178, 85)
		if (look[3] or 0) > 0 then New("UICorner", vf, { CornerRadius = UDim.new(0, 30) }) end
	end
end
