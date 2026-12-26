-- Glass in frames whose background is clear, before a green board, and frames that hold a mesh that doesn't load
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

local gray, black, white, tan = function(n) return C(n, n, n) end, C(0, 0, 0), C(255, 255, 255), C(200, 120, 60)
local z, into = gray(0), V(0, 0, -1)
New("Frame", Target, { Size = UDim2.new(1, 0, 0, 590), Position = UDim2.fromOffset(0, 80), BackgroundColor3 = C(40, 200, 80), BorderSizePixel = 0 })
local function F(o, look)
	look = look or {}
	VF({ Ambient = look.a or gray(200), LightColor = look.l or z, LightDirection = into, BackgroundColor3 = look.bg or C(200, 100, 50), BackgroundTransparency = look.t or 1 }, function(vf)
		if look.sky then New("Sky", vf, { CelestialBodiesShown = false }) end
		if look.back then Part(vf, V(4, 12, 1), V(0, 0, -3), { Color = look.back }) end
		for i = 0, 48 do Part(vf, V(1.1, 1.1, 0.05), CF((i % 7 - 3) * 1.24, (3 - i // 7) * 1.24, 0) * CFrame.Angles(0, math.rad(i * 1.6), 0), o) end
	end, { eye = V(0, 0, 100), fov = 5 })
end
local function G(t, c, r) return { Material = M.Glass, Transparency = t, Color = c or black, Reflectance = r or 0 } end
for _, o in { G(0), G(0.25), G(0.5), G(0.75), G(0.9), G(0.5, white), G(0.25, white, 0.5), { Transparency = 0.5, Color = black }, { Transparency = 0.5, Color = tan }, { Transparency = 0.9, Color = white } } do F(o) end
for _, t in { 0, 0.5 } do for _, o in { G(0.25, tan), G(0.5), { Transparency = 0.5, Color = tan } } do F(o, { t = t }) end end
F(G(0.5), { a = z, l = gray(200) }) F(G(0.5), { sky = true }) F(G(0.5), { back = white }) F(G(0.25, tan), { back = white })
-- 21 to 28: a mesh that doesn't load beside a block and a ball
local function Bad(build) VF({ BackgroundColor3 = C(60, 70, 90) }, function(vf) Part(vf, V(3, 3, 3), V(-3, 0, 0), { Color = tan }) build(vf) Part(vf, V(3, 3, 3), V(3, 0, 0), { Color = C(80, 160, 255), Shape = Enum.PartType.Ball }) end) end
local gone, empty = "rbxassetid://1", "rbxasset://fonts/there-is-no-such.mesh"
for _, id in { gone, empty, "" } do Bad(function(vf) New("SpecialMesh", Part(vf, V(2, 2, 2), V(0, 0, 0), { Color = C(255, 80, 60) }), { MeshType = Enum.MeshType.FileMesh, MeshId = id }) end) end
for _, id in { gone, empty } do Bad(function(vf) New("SpecialMesh", Part(vf, V(2, 2, 2), V(0, 0, 0), { Color = C(255, 80, 60) }), { MeshType = Enum.MeshType.FileMesh, MeshId = "rbxasset://fonts/torso.mesh", TextureId = id }) end) end
for _, id in { gone, empty } do Bad(function(vf) New("Decal", Part(vf, V(2, 2, 2), V(0, 0, 0), { Color = C(255, 80, 60) }), { Face = Enum.NormalId.Front, Texture = id }) end) end
Bad(function(vf) New("MeshPart", vf, { Size = V(2, 2, 2), Anchored = true, Color = C(255, 80, 60) }) end)
