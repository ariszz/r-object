-- Glass and SmoothPlastic by angle: 49 panels a frame turned 0 to 76.8 degrees about their upright axis (left to right, top to bottom)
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
local into, z = V(0, 0, -1), gray(0)
local function F(a, l, d, o, sky)
	VF({ Ambient = a, LightColor = l, LightDirection = d, BackgroundColor3 = black }, function(vf)
		if sky then
			local s = New("Sky", nil, { CelestialBodiesShown = false })
			if sky == "white" then for _, f in { "Bk", "Dn", "Ft", "Lf", "Rt", "Up" } do (s :: any)["Skybox" .. f] = "rbxasset://textures/SurfacesDefault.png" end end
			s.Parent = vf
		end
		for i = 0, 48 do Part(vf, V(1.1, 1.1, 0.05), CF((i % 7 - 3) * 1.24, (3 - i // 7) * 1.24, 0) * CFrame.Angles(0, math.rad(i * 1.6), 0), o) end
	end, { eye = V(0, 0, 100), fov = 5 })
end
local function G(t, c, r) return { Material = M.Glass, Transparency = t, Color = c or black, Reflectance = r or 0 } end
local SP = { Color = black }
for _, o in { G(0), G(0, white), G(0, tan), G(0.25), G(0.5), G(0.75), G(0.9), G(0.98), G(0, black, 0.5), G(0.5, white) } do F(gray(200), z, into, o) end
for _, o in { G(0), G(0, white), G(0.25), G(0.5), G(0.9), SP } do F(z, gray(100), into, o) end
for _, o in { G(0), G(0, white), G(0.5), SP } do F(z, gray(100), V(-1, 0, -1), o) end
for _, o in { G(0), G(0, white), G(0.5), SP } do F(z, gray(200), V(-1, 0, -0.2), o) end
F(z, C(0, 100, 0), V(1, 0, -0.5), G(0))
F(gray(200), gray(100), V(0, 1, 0), G(0))
for _, s in { "white", "default" } do for _, o in { G(0), G(0, white), G(0.5), SP } do F(z, z, into, o, s) end end
for _, o in { G(0), G(0.5), SP, { Color = white }, { Material = M.Metal } } do F(gray(100), gray(50), into, o, "white") end
F(gray(100), z, into, G(0.25, white), "white")
