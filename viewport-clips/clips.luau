-- ViewportFrames that lie partly outside what holds them: clipping Frames, ScrollingFrames and CanvasGroups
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
	Part(vf, V(2, 2, 2), V(-3, -3.4, 1), { Shape = Enum.PartType.Ball })
end
-- what holds the frames of one cell: 200 x 200 (the cells are 252 apart), green
local green, yellow = C(40, 120, 70), C(255, 255, 0)
local function At() return UDim2.fromOffset(40 + count % 10 * 252, 110 + count // 10 * 252) end
local function Hold(class, o, parent)
	local hold = New(class, nil, { Size = UDim2.fromOffset(200, 200), Position = if parent then UDim2.new() else At(), BackgroundColor3 = green, BorderSizePixel = 0 })
	for k, v in o or {} do (hold :: any)[k] = v end
	hold.Parent = parent or Target
	return hold
end
local cut = { ClipsDescendants = true }
local function In(parent, o, build, look)
	local all = { Position = UDim2.fromOffset(-60, 50), Size = UDim2.fromOffset(180, 180) }
	for k, v in o or {} do (all :: any)[k] = v end
	look = look or {}
	look.parent = parent
	return VF(all, build or Bits, look)
end
-- 1 to 10: in a clipping Frame, cut at the left and the bottom: as it is, cut at the right and the top, half faded, without a background, half of each, tinted, between pixels, in two, in a plain Frame in it, turned
In(Hold("Frame", cut))
In(Hold("Frame", cut), { Position = UDim2.fromOffset(90, -70) })
In(Hold("Frame", cut), { ImageTransparency = 0.5 })
In(Hold("Frame", cut), { BackgroundTransparency = 1 })
In(Hold("Frame", cut), { BackgroundTransparency = 0.5, ImageTransparency = 0.5 })
In(Hold("Frame", cut), { ImageColor3 = C(255, 120, 60) })
In(Hold("Frame", { ClipsDescendants = true, Position = At() + UDim2.fromOffset(0.4, 0.5), Size = UDim2.fromOffset(180.3, 180.7) }), { Position = UDim2.fromOffset(-60.3, 50.3) })
In(Hold("Frame", { ClipsDescendants = true, Position = UDim2.fromOffset(60, 60), BackgroundColor3 = yellow }, Hold("Frame", cut)))
In(Hold("Frame", { Position = UDim2.fromOffset(-30, 40), BackgroundTransparency = 1 }, Hold("Frame", cut)))
In(Hold("Frame", cut), { Rotation = 20 })
-- 11 to 20: a turned Frame that clips, a turned one in one that clips, corners, a ScrollingFrame, one with bars, a grid in one, one that doesn't clip, a list in one half faded, a clipping Frame a list places, a UIScale
In(Hold("Frame", { ClipsDescendants = true, Rotation = 20 }))
In(Hold("Frame", { Rotation = 20, BackgroundColor3 = yellow, Position = UDim2.fromOffset(40, 40) }, Hold("Frame", cut)))
do local h = Hold("Frame", cut) New("UICorner", h, { CornerRadius = UDim.new(0, 60) }) In(h, { Position = UDim2.new(), Size = UDim2.fromScale(1, 1) }) end
local function Scroll(o, parent)
	local all = { CanvasSize = UDim2.fromOffset(200, 500), CanvasPosition = Vector2.new(0, 60), ScrollBarThickness = 0 }
	for k, v in o or {} do (all :: any)[k] = v end
	return Hold("ScrollingFrame", all, parent)
end
In(Scroll(), { Position = UDim2.fromOffset(20, 20) })
In(Scroll({ CanvasSize = UDim2.fromOffset(500, 500), CanvasPosition = Vector2.new(50, 60), ScrollBarThickness = 12 }), { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(240, 240) })
local function Many(h, n, o) local at = count for _ = 1, n do In(h, o) end count = at + 1 end
do local h = Scroll() New("UIGridLayout", h, { CellSize = UDim2.fromOffset(60, 60), CellPadding = UDim2.fromOffset(6, 6) }) Many(h, 15) end
In(Scroll({ ClipsDescendants = false }), { Position = UDim2.fromOffset(20, 20) })
do local h = Scroll({ CanvasPosition = Vector2.new(0, 45) }) New("UIPadding", h, { PaddingTop = UDim.new(0, 10), PaddingLeft = UDim.new(0, 10) }) New("UIListLayout", h, { Padding = UDim.new(0, 8) }) Many(h, 4, { Size = UDim2.new(1, -20, 0, 90), ImageTransparency = 0.5 }) end
do local h = Hold("Frame") New("UIListLayout", h, { Padding = UDim.new(0, 10) }) Hold("Frame", { Size = UDim2.fromOffset(60, 40), BackgroundColor3 = yellow }, h) In(Hold("Frame", { ClipsDescendants = true, Size = UDim2.fromOffset(150, 120), BackgroundColor3 = C(120, 40, 120) }, h)) end
do local h = Hold("Frame") New("UIScale", h, { Scale = 0.6 }) In(Hold("Frame", { ClipsDescendants = true, Position = UDim2.fromOffset(60, 60), BackgroundColor3 = yellow }, h)) end
-- 21 to 30: CanvasGroups: as it is, with a corner, half faded with a half faded frame in it; then the frame's own corner, stroke, border and gradient, Glass without a background, a Frame after it, one wholly outside beside one that isn't
In(Hold("CanvasGroup"))
do local h = Hold("CanvasGroup") New("UICorner", h, { CornerRadius = UDim.new(0, 60) }) In(h, { Position = UDim2.new(), Size = UDim2.fromScale(1, 1) }) end
In(Hold("CanvasGroup", { GroupTransparency = 0.5 }), { ImageTransparency = 0.5 })
New("UICorner", In(Hold("Frame", cut)), { CornerRadius = UDim.new(0, 40) })
New("UIStroke", In(Hold("Frame", cut)), { Thickness = 6, Color = yellow })
In(Hold("Frame", cut), { BorderSizePixel = 6, BorderColor3 = yellow })
New("UIGradient", In(Hold("Frame", cut)), { Transparency = NumberSequence.new(0, 1), Color = ColorSequence.new(C(255, 255, 255), C(255, 0, 0)) })
In(Hold("Frame", cut), { BackgroundTransparency = 1, BackgroundColor3 = C(200, 100, 50) }, function(vf) for i = 0, 8 do Part(vf, V(2, 2, 0.1), V((i % 3 - 1) * 2.4, (i // 3 - 1) * 2.4, 0), { Material = M.Glass, Transparency = i / 10, Color = C(80, 160, 255) }) end end)
do local h = Hold("Frame", cut) In(h) New("Frame", h, { Position = UDim2.fromOffset(60, 90), Size = UDim2.fromOffset(200, 60), BackgroundColor3 = yellow, BorderSizePixel = 0, BackgroundTransparency = 0.3 }) end
do local h = Hold("Frame", cut) In(h, { Position = UDim2.fromOffset(210, 0) }) count -= 1 In(h, { Position = UDim2.fromOffset(40, 40), Size = UDim2.fromOffset(100, 100) }) end
-- 31 to 40: a clipping Frame with UIPadding, with a border, a frame that clips a child of its own, a button that clips, a group in a clipping Frame, a grid in a ScrollingFrame in a half faded group, a Folder between, a full group half faded, a plain Frame (nothing cut)
do local h = Hold("Frame", cut) New("UIPadding", h, { PaddingLeft = UDim.new(0, 40), PaddingTop = UDim.new(0, 40) }) In(h) end
In(Hold("Frame", { ClipsDescendants = true, BorderSizePixel = 8, BorderColor3 = yellow }))
do local vf = In(Hold("Frame"), { ClipsDescendants = true, Position = UDim2.fromOffset(20, 20), Size = UDim2.fromOffset(150, 150) }) New("Frame", vf, { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(90, 90), BackgroundColor3 = yellow, BorderSizePixel = 0 }) end
In(Hold("TextButton", { ClipsDescendants = true, Text = "", AutoButtonColor = false }))
In(Hold("CanvasGroup", { Position = UDim2.fromOffset(50, 50), BackgroundColor3 = yellow }, Hold("Frame", cut)))
do local h = Scroll({ Size = UDim2.fromScale(1, 1) }, Hold("CanvasGroup", { GroupTransparency = 0.5 })) New("UIGridLayout", h, { CellSize = UDim2.fromOffset(60, 60), CellPadding = UDim2.fromOffset(6, 6) }) Many(h, 15) end
In(New("Folder", Hold("Frame", cut)))
In(Hold("CanvasGroup", { GroupTransparency = 0.5 }), { Position = UDim2.new(), Size = UDim2.fromScale(1, 1) })
In(Hold("Frame"))
