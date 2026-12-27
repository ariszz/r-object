-- the same under ZIndexBehavior Global, where a CanvasGroup is a plain Frame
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

Target.ZIndexBehavior = Enum.ZIndexBehavior.Global
local function Bits(vf)
	Part(vf, V(4, 4, 4), CF(-2, 0.6, 0) * CFrame.Angles(0.3, 0.6, 0), { Color = C(200, 140, 90) })
	Part(vf, V(4, 4, 1), V(2.2, -0.6, 2), { Color = C(80, 160, 255), Transparency = 0.5 })
end
local function Group(o, parent)
	local g = New("CanvasGroup", nil, { Size = UDim2.fromOffset(240, 240), Position = if parent then UDim2.new() else UDim2.fromOffset(20 + count % 10 * 252, 90 + count // 10 * 252), BackgroundTransparency = 1 })
	for k, v in o or {} do (g :: any)[k] = v end
	g.Parent = parent or Target
	return g
end
local function In(parent, o)
	local all = { Position = UDim2.fromOffset(20, 20), Size = UDim2.fromOffset(200, 200) }
	for k, v in o or {} do (all :: any)[k] = v end
	return VF(all, Bits, { parent = parent })
end
local half, orange, cyan = { GroupTransparency = 0.5 }, { GroupColor3 = C(255, 160, 80) }, { GroupColor3 = C(120, 255, 255) }
local both = { GroupTransparency = 0.3, GroupColor3 = C(255, 160, 80) }
-- 1 to 10: one group half faded, one tinted, two half faded, two tinted, a fade in a tint, a tint in a fade, both of each, three, a half faded frame in two, a tinted frame in two
In(Group(half))
In(Group(orange))
In(Group(half, Group(half)))
In(Group(cyan, Group(orange)))
In(Group(half, Group(orange)))
In(Group(orange, Group(half)))
In(Group(both, Group(both)))
In(Group(half, Group(both, Group(cyan))))
In(Group(half, Group(both)), { ImageTransparency = 0.5 })
In(Group(both, Group(half)), { ImageColor3 = C(120, 255, 120) })
-- 11 to 20: the same without a background
for _, make in {
	function() return Group(half) end, function() return Group(orange) end, function() return Group(half, Group(half)) end, function() return Group(cyan, Group(orange)) end, function() return Group(half, Group(orange)) end,
	function() return Group(orange, Group(half)) end, function() return Group(both, Group(both)) end, function() return Group(half, Group(both, Group(cyan))) end,
} do In(make(), { BackgroundTransparency = 1 }) end
In(Group(half, Group(both)), { BackgroundTransparency = 1, ImageTransparency = 0.5 })
In(Group(both, Group(half)), { BackgroundTransparency = 1, ImageColor3 = C(120, 255, 120) })
-- 21 to 24: what cuts them: a clipping Frame, a group, a half faded group, a clipping Frame in a half faded group
local out = { Position = UDim2.fromOffset(-60, 50) }
local function Clip(parent) return New("Frame", parent, { Size = UDim2.fromOffset(200, 200), Position = if parent == Target then UDim2.fromOffset(40 + count % 10 * 252, 110 + count // 10 * 252) else UDim2.fromOffset(20, 20), BackgroundColor3 = C(40, 120, 70), BorderSizePixel = 0, ClipsDescendants = true }) end
In(Clip(Target), out)
In(Group(), out)
In(Group(half), out)
In(Clip(Group(half)), out)
