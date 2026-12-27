-- the edges of turned ViewportFrames: of their background (blocks before it) and of their world (a wall that fills the frame)
-- for the command bar of an empty place: ViewportFrames in a ScreenGui, 10 to a row, seen at a screen scale of 1.25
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

Target.Back.BackgroundColor3 = C(40, 120, 70)
local white, black = C(255, 255, 255), C(0, 0, 0)
local function Bits(vf)
	Part(vf, V(4, 4, 4), CF(-1.5, 0.6, 0) * CFrame.Angles(0.3, 0.6, 0), { Color = C(80, 160, 255) })
	Part(vf, V(3, 3, 1), V(2, -0.6, 2), { Color = C(255, 255, 255), Transparency = 0.5 })
end
local function Wall(vf) Part(vf, V(60, 60, 1), V(0, 0, -4), { Color = C(80, 160, 255) }) end
local function F(build, o, parent)
	local all = { Size = UDim2.fromOffset(160, 160), Position = UDim2.fromOffset(60 + count % 10 * 252, 130 + count // 10 * 252), BackgroundColor3 = C(230, 140, 60), Ambient = white, LightColor = black, Rotation = 20 }
	if parent then all.Position = UDim2.fromOffset(10, 10) end
	for k, v in o or {} do (all :: any)[k] = v end
	return VF(all, build, { eye = V(0, 0, 14), parent = parent })
end
-- 1 to 20: turned 20 degrees (1 to 10) and 7 (11 to 20), without and with a UICorner of 40 (five each): an opaque background
-- before the blocks and behind the wall, a half clear one before the blocks and behind the wall, a clear one behind the wall
for _, turned in { 20, 7 } do
	for _, radius in { 0, 40 } do
		for _, o in { { Bits, 0 }, { Wall, 0 }, { Bits, 0.5 }, { Wall, 0.5 }, { Wall, 1 } } do
			local f = F(o[1], { Rotation = turned, BackgroundTransparency = o[2] })
			if radius > 0 then New("UICorner", f, { CornerRadius = UDim.new(0, radius) }) end
		end
	end
end
-- 21 to 26: half faded, before a half clear background too, tinted; 27 to 30: turned 45 and 90 degrees
F(Bits, { ImageTransparency = 0.5 })
F(Wall, { ImageTransparency = 0.5 })
F(Bits, { ImageTransparency = 0.5, BackgroundTransparency = 0.5 })
F(Wall, { ImageTransparency = 0.5, BackgroundTransparency = 1 })
F(Bits, { ImageColor3 = C(255, 120, 60) })
F(Wall, { ImageColor3 = C(255, 120, 60) })
F(Bits, { Rotation = 45 }) F(Wall, { Rotation = 45, BackgroundTransparency = 1 }) F(Bits, { Rotation = 90 }) F(Wall, { Rotation = 90 })
-- 31 to 34: in a Frame turned 20 degrees, itself not turned, and turned back by as much
local function Turned() return New("Frame", Target, { Size = UDim2.fromOffset(180, 180), Position = UDim2.fromOffset(50 + count % 10 * 252, 120 + count // 10 * 252), Rotation = 20, BackgroundTransparency = 1 }) end
F(Bits, { Rotation = 0 }, Turned()) F(Wall, { Rotation = 0, BackgroundTransparency = 1 }, Turned()) F(Bits, { Rotation = -20 }, Turned()) F(Wall, { Rotation = -20, BackgroundTransparency = 1 }, Turned())
-- 35 and 36: a border and a stroke of 6 pixels; 37 to 40: not turned
F(Bits, { BorderSizePixel = 6, BorderColor3 = C(255, 255, 0) })
New("UIStroke", F(Bits), { Thickness = 6, Color = C(255, 255, 0) })
F(Bits, { Rotation = 0 }) F(Wall, { Rotation = 0, BackgroundTransparency = 1 })
New("UICorner", F(Bits, { Rotation = 0 }), { CornerRadius = UDim.new(0, 40) }) New("UICorner", F(Wall, { Rotation = 0, BackgroundTransparency = 1 }), { CornerRadius = UDim.new(0, 40) })
