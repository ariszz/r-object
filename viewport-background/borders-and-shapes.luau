-- borders, strokes, corners and gradients of ViewportFrames, as they are and half faded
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
	Part(vf, V(2, 2, 2), V(-5, 5, 1), { Shape = Enum.PartType.Ball })
end
Target.Back.BackgroundColor3 = C(40, 120, 70)
local yellow, red = C(255, 255, 0), C(255, 0, 0)
local function F(o)
	local at = UDim2.fromOffset(40 + count % 10 * 252, 110 + count // 10 * 252)
	local all = { Size = UDim2.fromOffset(200, 200), Position = at }
	for k, v in o or {} do (all :: any)[k] = v end
	return VF(all, Bits)
end
-- 1 to 15: a border by BorderMode (Outline, Middle, Inset): as it is, half faded, before a half clear and a clear background, faded out
for _, o in { {}, { ImageTransparency = 0.5 }, { BackgroundTransparency = 0.5 }, { BackgroundTransparency = 1 }, { ImageTransparency = 1 } } do
	for _, mode in { Enum.BorderMode.Outline, Enum.BorderMode.Middle, Enum.BorderMode.Inset } do
		local all = table.clone(o) all.BorderMode, all.BorderSizePixel, all.BorderColor3 = mode, 10, yellow
		F(all)
	end
end
-- 16 to 24: a UIStroke by BorderStrokePosition (Outer, Center, Inner): as it is, half faded, with a border of its own
for _, o in { {}, { ImageTransparency = 0.5 }, { BorderSizePixel = 5, BorderColor3 = yellow } } do
	for _, at in { Enum.BorderStrokePosition.Outer, Enum.BorderStrokePosition.Center, Enum.BorderStrokePosition.Inner } do
		New("UIStroke", F(o), { Thickness = 10, Color = red, BorderStrokePosition = at })
	end
end
-- 25 to 27: corners of four radii: as they are, half faded, with a stroke
local radii = { TopLeftRadius = UDim.new(0, 0), TopRightRadius = UDim.new(0, 40), BottomLeftRadius = UDim.new(0, 80), BottomRightRadius = UDim.new(0, 20) }
New("UICorner", F(), radii)
New("UICorner", F({ ImageTransparency = 0.5 }), radii)
do local f = F() New("UICorner", f, radii) New("UIStroke", f, { Thickness = 6, Color = red }) end
-- 28 to 35: gradients: radial, radial and half faded, a scale of 0.5, repeated and mirrored, elliptical, conical, a plain one turned
local fade, tint = NumberSequence.new(0, 1), ColorSequence.new(C(255, 255, 255), C(255, 0, 0))
local G = Enum.GradientType
New("UIGradient", F(), { Type = G.Radial, Transparency = fade })
New("UIGradient", F({ ImageTransparency = 0.5 }), { Type = G.Radial, Color = tint })
New("UIGradient", F(), { Scale = 0.5, Transparency = fade, Color = tint })
New("UIGradient", F(), { Scale = 0.3, TileMode = Enum.GradientTileMode.Repeat, Color = tint })
New("UIGradient", F(), { Scale = 0.3, TileMode = Enum.GradientTileMode.Mirror, Color = tint })
New("UIGradient", F(), { Type = G.Elliptical, Color = tint })
New("UIGradient", F(), { Type = G.Conical, Color = tint })
New("UIGradient", F(), { Rotation = 45, Transparency = fade, Color = tint })
-- 36 to 40: a border with a corner, a turned frame with a border, a clear one with a stroke, no Camera with a half fade and a border, a stroke that is half clear
New("UICorner", F({ BorderSizePixel = 10, BorderColor3 = yellow }), { CornerRadius = UDim.new(0, 40) })
F({ Rotation = 20, Size = UDim2.fromOffset(150, 150), BorderSizePixel = 10, BorderColor3 = yellow, ImageTransparency = 0.5 })
New("UIStroke", F({ BackgroundTransparency = 1 }), { Thickness = 10, Color = red })
F({ ImageTransparency = 0.5, BorderSizePixel = 10, BorderColor3 = yellow }).CurrentCamera = nil
New("UIStroke", F({ ImageTransparency = 0.5 }), { Thickness = 10, Color = red, Transparency = 0.5 })
