-- what a ScrollingFrame's bars leave of a ViewportFrame in it, and turned holders in a list: a wall fills each frame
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

local function Wall(vf) Part(vf, V(60, 60, 1), V(0, 0, -4), { Color = C(200, 140, 90) }) Part(vf, V(3, 3, 3), CF(0, 0, 0) * CFrame.Angles(0.3, 0.6, 0), { Color = C(80, 160, 255) }) end
local green, yellow = C(40, 120, 70), C(255, 255, 0)
local function Hold(class, o, parent)
	local hold = New(class, nil, { Size = UDim2.fromOffset(200, 200), Position = if parent then UDim2.new() else UDim2.fromOffset(40 + count % 10 * 252, 110 + count // 10 * 252), BackgroundColor3 = green, BorderSizePixel = 0 })
	for k, v in o or {} do (hold :: any)[k] = v end
	hold.Parent = parent or Target
	return hold
end
local function In(parent, x, y, o)
	local all = { Position = UDim2.new(), Size = UDim2.fromOffset(x or 480, y or x or 480) }
	for k, v in o or {} do (all :: any)[k] = v end
	return VF(all, Wall, { parent = parent })
end
local function Scroll(x, y, o, parent)
	local all = { CanvasSize = UDim2.fromOffset(x, y), ScrollBarThickness = 12, ScrollBarImageColor3 = C(0, 0, 0) }
	for k, v in o or {} do (all :: any)[k] = v end
	return Hold("ScrollingFrame", all, parent)
end
local D, A = Enum.ScrollingDirection, Enum.AutomaticSize
-- 1 to 10: a canvas larger both ways, scrolling Y alone, X alone, not at all; a taller one not scrolling; as wide as what the bar beside leaves, one less; as high as what the bar under it leaves, one less; larger both ways with a border of 4
In(Scroll(500, 500))
In(Scroll(500, 500, { ScrollingDirection = D.Y }))
In(Scroll(500, 500, { ScrollingDirection = D.X }))
In(Scroll(500, 500, { ScrollingEnabled = false }))
In(Scroll(200, 500, { ScrollingEnabled = false }))
In(Scroll(188, 500))
In(Scroll(187, 500))
In(Scroll(500, 188))
In(Scroll(500, 187))
In(Scroll(500, 500, { BorderSizePixel = 4, BorderColor3 = yellow }))
-- 11 to 20: under a UIScale of a half, 401 and 403 pixels of canvas for 200; in a padded parent the canvas its size, a wider frame; an automatic canvas with the frame, with 10 and with 30 below it, both ways; bars whose inset is Always, at the left; the canvas scrolled
for _, n in { 401, 403 } do local h = Hold("Frame", { BackgroundTransparency = 1 }) New("UIScale", h, { Scale = 0.5 }) In(Scroll(0, n, { Size = UDim2.fromOffset(400, 400), ScrollBarThickness = 24 }, h), 960) end
local pad = { PaddingLeft = UDim.new(0, 20), PaddingTop = UDim.new(0, 20), PaddingRight = UDim.new(0, 20), PaddingBottom = UDim.new(0, 20) }
do local h = Hold("Frame") New("UIPadding", h, pad) In(Scroll(0, 0, { Size = UDim2.fromScale(1, 1), CanvasSize = UDim2.fromScale(1, 1) }, h)) end
do local h = Hold("Frame") New("UIPadding", h, pad) In(Scroll(0, 0, { Size = UDim2.fromOffset(170, 170), CanvasSize = UDim2.fromScale(0, 1.1) }, h)) end
In(Scroll(0, 0, { AutomaticCanvasSize = A.Y }), 200, 180)
for _, n in { 10, 30 } do local h = Scroll(0, 0, { AutomaticCanvasSize = A.Y }) New("UIPadding", h, { PaddingBottom = UDim.new(0, n) }) In(h, 200, 180) end
In(Scroll(0, 0, { AutomaticCanvasSize = A.XY }), 188, 300)
In(Scroll(100, 100, { VerticalScrollBarInset = Enum.ScrollBarInset.Always, HorizontalScrollBarInset = Enum.ScrollBarInset.Always }))
In(Scroll(200, 500, { VerticalScrollBarPosition = Enum.VerticalScrollBarPosition.Left, CanvasPosition = Vector2.new(0, 60) }))
-- 21 to 30: turned by 20 degrees: a clipping Frame, in a list, in a grid, in a list a plain one with a clipping one in it, a CanvasGroup in a list, a ViewportFrame in a list, one in a page layout, a clipping one a list places turned by 90, by 360; the same without the list; 31 and 32: a clipping Frame turned back in a turned one, one a table places
local cut = { ClipsDescendants = true, Rotation = 20, Size = UDim2.fromOffset(120, 120), BackgroundColor3 = yellow }
local function Turned(layout, class, o, inner)
	local h = Hold("Frame")
	if layout then New(layout, h, if layout == "UIGridLayout" then { CellSize = UDim2.fromOffset(120, 120) } else {}) end
	local all = table.clone(cut)
	for k, v in o or {} do (all :: any)[k] = v end
	local hold = Hold(class or "Frame", all, h)
	return if inner then Hold("Frame", { ClipsDescendants = true, Size = UDim2.fromOffset(100, 100), Position = UDim2.fromOffset(10, 10), BackgroundColor3 = C(120, 40, 120) }, hold) else hold
end
In(Turned(nil), 160)
In(Turned("UIListLayout"), 160)
In(Turned("UIGridLayout"), 160)
In(Turned("UIListLayout", nil, { ClipsDescendants = false }, true), 160)
In(Turned("UIListLayout", "CanvasGroup"), 160)
do local h = Hold("Frame") New("UIListLayout", h) In(h, 160, 160, { Rotation = 20 }) end
do local h = Hold("Frame") New("UIPageLayout", h) In(h, 160, 160, { Rotation = 20 }) end
In(Turned("UIListLayout", nil, { Rotation = 90 }), 160)
In(Turned("UIListLayout", nil, { Rotation = 360 }), 160)
In(Turned(nil, nil, { Rotation = 360 }), 160)
do local h = Hold("Frame", { Rotation = 20 }) In(Hold("Frame", { ClipsDescendants = true, Rotation = -20, Size = UDim2.fromOffset(120, 120), BackgroundColor3 = yellow }, h), 160) end
do local h = Hold("Frame") New("UITableLayout", h) In(Hold("Frame", { ClipsDescendants = true, Rotation = 20, Size = UDim2.fromOffset(120, 120), BackgroundColor3 = yellow }, Hold("Frame", { Rotation = 20, Size = UDim2.fromOffset(150, 150), BackgroundColor3 = C(120, 40, 120) }, h)), 160) end
