-- the frame itself: fades, tints, corners, turns, scales, groups, FieldOfView and small sizes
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

local function Bits(vf)
	Part(vf, V(4, 4, 4), CF(-2, 0.6, 0) * CFrame.Angles(0.3, 0.6, 0), { Color = C(200, 140, 90) })
	Part(vf, V(4, 4, 1), V(2.2, -0.6, 2), { Color = C(80, 160, 255), Transparency = 0.5 })
	Part(vf, V(2, 2, 2), V(3, 3, 0), { Color = C(255, 80, 60), Material = M.Neon })
	Part(vf, V(2, 2, 2), V(-3, -3.4, 1), { Color = C(255, 255, 255), Shape = Enum.PartType.Ball })
end
local function F(o, look) return VF(o, Bits, look) end
-- 1 to 10: fades and tints
F({ BackgroundTransparency = 1 })
F({ BackgroundTransparency = 0.5 })
F({ ImageTransparency = 0.5 })
F({ ImageTransparency = 0.5, BackgroundTransparency = 1 })
F({ ImageTransparency = 1 })
F({ ImageColor3 = C(255, 120, 60) })
F({ ImageColor3 = C(255, 120, 60), BackgroundTransparency = 0.5 })
F({ ImageColor3 = C(0, 0, 0) })
F({ ImageColor3 = C(0, 0, 0), BackgroundTransparency = 1, ImageTransparency = 0.4 })
F({ BackgroundColor3 = C(255, 255, 255), BackgroundTransparency = 1 })
-- 11 to 20: UI children
New("UICorner", F(), { CornerRadius = UDim.new(0, 40) })
New("UICorner", F({ BackgroundTransparency = 1 }), { CornerRadius = UDim.new(0.5, 0) })
New("UIStroke", F(), { Thickness = 5, Color = C(255, 255, 0) })
do local f = F() New("UICorner", f, { CornerRadius = UDim.new(0, 40) }) New("UIStroke", f, { Thickness = 5, Color = C(255, 255, 0) }) end
New("UIGradient", F(), { Color = ColorSequence.new(C(255, 255, 255), C(255, 0, 0)), Rotation = 30 })
New("UIGradient", F(), { Transparency = NumberSequence.new(0, 1), Rotation = 90 })
New("UIGradient", F({ BackgroundTransparency = 1 }), { Transparency = NumberSequence.new(0, 1), Color = ColorSequence.new(C(0, 255, 255), C(255, 0, 0)) })
New("UIScale", F(), { Scale = 0.6 })
New("UIAspectRatioConstraint", F(), { AspectRatio = 1.6 })
New("Frame", F(), { Size = UDim2.fromOffset(80, 80), Position = UDim2.fromOffset(120, 60), BackgroundColor3 = C(0, 160, 80), BackgroundTransparency = 0.3 })
-- 21 to 30: turns and groups
F({ Rotation = 20, Size = UDim2.fromOffset(170, 170) })
F({ Rotation = 90 })
New("UICorner", F({ Rotation = 20, Size = UDim2.fromOffset(170, 170) }), { CornerRadius = UDim.new(0, 40) })
local function Group(o) count += 1 local at = UDim2.fromOffset(20 + (count - 1) % 10 * 252, 90 + (count - 1) // 10 * 252) count -= 1 local g = New("CanvasGroup", Target, { Size = UDim2.fromOffset(240, 240), Position = at, BackgroundColor3 = C(120, 40, 120), BorderSizePixel = 0 }) for k, v in o or {} do (g :: any)[k] = v end return g end
local inside = { Position = UDim2.fromOffset(20, 20), Size = UDim2.fromOffset(200, 200) }
F(inside, { parent = Group() })
F(inside, { parent = Group({ GroupTransparency = 0.5 }) })
F(inside, { parent = Group({ GroupColor3 = C(255, 160, 80) }) })
do local g = Group() New("UICorner", g, { CornerRadius = UDim.new(0, 60) }) F({ Size = UDim2.fromScale(1, 1), Position = UDim2.new() }, { parent = g }) end
F({ Position = UDim2.fromOffset(20, 20), Size = UDim2.fromOffset(200, 200), BackgroundTransparency = 1 }, { parent = Group() })
F({ Position = UDim2.fromOffset(20, 20), Size = UDim2.fromOffset(200, 200), BackgroundTransparency = 1 }, { parent = Group({ BackgroundTransparency = 1 }) })
F({ Position = UDim2.fromOffset(-60, 60), Size = UDim2.fromOffset(200, 200) }, { parent = Group({ ClipsDescendants = true }) })
-- 31 to 40: FieldOfView and sizes
F(nil, { fov = 10, eye = V(0, 9, 55) })
F(nil, { fov = 100, eye = V(0, 1, 5) })
F({ Size = UDim2.fromOffset(240, 100) })
F({ Size = UDim2.fromOffset(100, 240) })
F({ Size = UDim2.fromOffset(128, 128) })
F({ Size = UDim2.fromOffset(64, 64) })
F({ Size = UDim2.fromOffset(64, 64), BackgroundTransparency = 1 })
F({ Size = UDim2.fromOffset(100, 100), BackgroundTransparency = 1, BackgroundColor3 = C(255, 255, 255) })
F({ Size = UDim2.new(0, 100, 0, 100), Position = UDim2.new(0, 20 + 8 * 252 + 0.5, 0, 90 + 3 * 252 + 0.5) })
F({ Size = UDim2.fromOffset(32, 32) })
