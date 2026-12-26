-- ViewportFrames in CanvasGroups: what of the group reaches them, and what draws over and under them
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
end
local function Group(o, parent)
	count += 1
	local at = UDim2.fromOffset(20 + (count - 1) % 10 * 252, 90 + (count - 1) // 10 * 252)
	count -= 1
	local g = New("CanvasGroup", nil, { Size = UDim2.fromOffset(240, 240), Position = at, BackgroundColor3 = C(120, 40, 120), BorderSizePixel = 0 })
	for k, v in o or {} do (g :: any)[k] = v end
	g.Parent = parent or Target
	return g
end
local function In(parent, o)
	local all = { Position = UDim2.fromOffset(20, 20), Size = UDim2.fromOffset(160, 160) }
	for k, v in o or {} do (all :: any)[k] = v end
	return VF(all, Bits, { parent = parent })
end
local function Block(parent, x, y, color, o)
	local f = New("Frame", nil, { Position = UDim2.fromOffset(x, y), Size = UDim2.fromOffset(90, 60), BackgroundColor3 = color, BorderSizePixel = 0 })
	for k, v in o or {} do (f :: any)[k] = v end
	f.Parent = parent
	return f
end
local green, yellow = C(0, 160, 80), C(240, 200, 40)
-- 1 to 10: in half-faded groups: a Frame after it, before it, one of a higher ZIndex, its own child, one after the group, a text over it, no background, half faded itself, a border and a stroke, a corner
do local g = Group({ GroupTransparency = 0.5 }) In(g) Block(g, 120, 120, green) end
do local g = Group({ GroupTransparency = 0.5 }) Block(g, 120, 120, green) In(g) end
do local g = Group({ GroupTransparency = 0.5 }) Block(g, 120, 120, green, { ZIndex = 2 }) In(g) end
do local g = Group({ GroupTransparency = 0.5 }) Block(In(g), 90, 90, green) end
do local g = Group({ GroupTransparency = 0.5 }) local at = g.Position In(g) Block(Target, at.X.Offset + 120, at.Y.Offset + 120, green) end
do local g = Group({ GroupTransparency = 0.5 }) In(g) New("TextLabel", g, { Position = UDim2.fromOffset(30, 80), Size = UDim2.fromOffset(180, 60), BackgroundTransparency = 1, Text = "Text", TextSize = 60, TextColor3 = C(255, 255, 255) }) end
In(Group({ GroupTransparency = 0.5 }), { BackgroundTransparency = 1 })
In(Group({ GroupTransparency = 0.5 }), { ImageTransparency = 0.5 })
do local vf = In(Group({ GroupTransparency = 0.5 }), { BorderSizePixel = 6, BorderColor3 = yellow }) end
New("UIStroke", In(Group({ GroupTransparency = 0.5 })), { Thickness = 6, Color = yellow })
-- 11 to 20: a corner of its own, a clipping Frame in the group, a clipping Frame round the group, a group in a group, turned groups, a hidden one, the group's gradient and stroke, a clipping group half over it, two in one group, opaque groups with a Frame after
New("UICorner", In(Group({ GroupTransparency = 0.5 })), { CornerRadius = UDim.new(0, 40) })
do local g = Group({ GroupTransparency = 0.5 }) local clip = Block(g, 60, 60, yellow, { Size = UDim2.fromOffset(100, 100), ClipsDescendants = true }) In(clip, { Position = UDim2.fromOffset(-20, -20) }) end
do count += 1 local at = UDim2.fromOffset(20 + (count - 1) % 10 * 252 + 60, 90 + (count - 1) // 10 * 252 + 60) count -= 1 local clip = New("Frame", Target, { Position = at, Size = UDim2.fromOffset(100, 100), BackgroundColor3 = yellow, BorderSizePixel = 0, ClipsDescendants = true }) In(Group({ Position = UDim2.fromOffset(-30, -30) }, clip)) end
do local g = Group() In(Group({ GroupTransparency = 0.5, Position = UDim2.fromOffset(20, 20), Size = UDim2.fromOffset(200, 200), BackgroundColor3 = green }, g)) end
In(Group({ Rotation = 20, GroupTransparency = 0.5 }))
In(Group({ GroupTransparency = 1 }))
New("UIGradient", (function() local g = Group() In(g) return g end)(), { Color = ColorSequence.new(C(255, 255, 255), C(255, 0, 0)), Transparency = NumberSequence.new(0, 1) })
do local g = Group({ Size = UDim2.fromOffset(120, 120) }) New("UICorner", g, { CornerRadius = UDim.new(0, 40) }) In(g) end
do local g = Group({ GroupTransparency = 0.5 }) In(g, { Size = UDim2.fromOffset(120, 120) }) count -= 1 In(g, { Position = UDim2.fromOffset(90, 90), Size = UDim2.fromOffset(120, 120) }) end
do local g = Group() In(g) Block(g, 120, 120, green) New("TextLabel", g, { Position = UDim2.fromOffset(30, 80), Size = UDim2.fromOffset(180, 60), BackgroundTransparency = 1, Text = "Text", TextSize = 60, TextColor3 = C(255, 255, 255) }) end
-- 21: a corner on an opaque group with a Frame after
do local g = Group() New("UICorner", g, { CornerRadius = UDim.new(0, 60) }) In(g, { Position = UDim2.new(), Size = UDim2.fromScale(1, 1) }) Block(g, 0, 0, green) Block(g, 150, 180, green) end
-- 22 to 30: controls: no ViewportFrame, a hidden one, one without a Camera, a tinted group, a clipped one, an outer group with a Frame of its own, one deeper in, a plain group beside it, one wholly outside the group
local half = { GroupTransparency = 0.5 }
do local g = Group(half) count += 1 Block(g, 120, 120, green) end
do local g = Group(half) In(g, { Visible = false }) Block(g, 120, 120, green) end
do local g = Group(half) In(g).CurrentCamera = nil Block(g, 120, 120, green) end
do local g = Group({ GroupColor3 = C(255, 160, 80) }) Block(g, 150, 10, C(255, 255, 255)) In(g) Block(g, 120, 120, green) end
do local g = Group({ Size = UDim2.fromOffset(150, 150) }) In(g) Block(g, 100, 100, green) Block(g, 0, 110, yellow, { Size = UDim2.fromOffset(20, 100) }) end
do local g = Group(half) In(Group({ Position = UDim2.fromOffset(10, 10), Size = UDim2.fromOffset(180, 180), BackgroundColor3 = yellow }, g)) Block(g, 120, 160, green) end
do local g = Group(half) local f = Block(g, 10, 10, yellow, { Size = UDim2.fromOffset(180, 180) }) In(f) Block(g, 120, 160, green) end
do local g = Group(half) In(g, { Size = UDim2.fromOffset(100, 100) }) count -= 1 local inner = Group({ GroupTransparency = 0.5, Position = UDim2.fromOffset(100, 130), Size = UDim2.fromOffset(120, 100), BackgroundColor3 = yellow }, g) count += 1 Block(inner, 60, 50, green) end
do local g = Group(half) In(g, { Position = UDim2.fromOffset(260, 20), Size = UDim2.fromOffset(100, 100) }) Block(g, 120, 120, green) end
