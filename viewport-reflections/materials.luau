-- four sets of Materials (rows) under ten settings of the frame's light (columns)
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

local lights = {
	{},
	{ Ambient = C(255, 255, 255), LightColor = C(0, 0, 0) },
	{ Ambient = C(0, 0, 0), LightColor = C(255, 255, 255) },
	{ Ambient = C(0, 0, 0), LightColor = C(0, 0, 0) },
	{ Ambient = C(120, 60, 30), LightColor = C(60, 160, 255) },
	{ LightDirection = V(0, 0, -1) },
	{ LightDirection = V(1, -1, 0), LightColor = C(255, 255, 255), Ambient = C(80, 80, 80) },
	{ LightDirection = V(0, 5, 0), LightColor = C(255, 255, 255), Ambient = C(80, 80, 80) },
	{ LightDirection = V(0, 0, 0), LightColor = C(255, 255, 255), Ambient = C(80, 80, 80) },
	{ Ambient = C(255, 255, 255), LightColor = C(255, 255, 255) },
}
-- (all in one orange)
local orange = C(200, 140, 90)
local sets = {
	{ { Material = M.Plastic }, { Material = M.SmoothPlastic }, { Material = M.Neon }, { Material = M.Metal } },
	{ { Material = M.ForceField }, { Material = M.Glass }, { Material = M.Glass, Transparency = 0.5 }, { Material = M.SmoothPlastic, Transparency = 0.5 } },
	{ { Material = M.Wood }, { Material = M.Foil }, { Material = M.Ice }, { Material = M.CorrodedMetal } },
	{ { Reflectance = 0.5 }, { Reflectance = 1 }, { Material = M.Metal, Reflectance = 0.4 }, { Material = M.Neon, Transparency = 0.5 } },
}
for _, set in sets do for _, light in lights do
	VF(light, function(vf) for i, o in set do o.Color = orange Pair(vf, (i - 2.5) * 3.2, o) end end, { eye = V(0, 3, 17) })
end end
