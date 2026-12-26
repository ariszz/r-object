-- what a frame's world reflects: panels seen head-on (Reflectance by surface) and balls, by light and Sky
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
local into, slant = V(0, 0, -1), V(-1, -1, -1)
local skies = { white = "rbxasset://textures/SurfacesDefault.png", blue = "rbxasset://textures/ui/Slider-Fill-Center.png", dim = "rbxasset://textures/ui/Slider-BKG-Center.png" }
local function Lit(a, l, d, sky)
	return function(build)
		return VF({ Ambient = a, LightColor = l, LightDirection = d, BackgroundColor3 = black }, function(vf)
			if sky then
				local s = New("Sky", nil, { CelestialBodiesShown = false })
				if skies[sky] then for _, f in { "Bk", "Dn", "Ft", "Lf", "Rt", "Up" } do (s :: any)["Skybox" .. f] = skies[sky] end end
				s.Parent = vf
			end
			build(vf)
		end, { eye = V(0, 0, 100), fov = 5 })
	end
end
local function Panels(vf)
	local rows = { { M.SmoothPlastic, black }, { M.SmoothPlastic, white }, { M.SmoothPlastic, tan }, { M.Metal, white }, { M.Glass, black }, { M.Glass, white }, { M.Glass, tan } }
	for y, row in rows do for x, r in { 0, 0.02, 0.1, 0.25, 0.5, 0.75, 1 } do
		Part(vf, V(1.1, 1.1, 1), V((x - 4) * 1.24, (4 - y) * 1.24, 0), { Material = row[1], Color = row[2], Reflectance = r })
	end end
end
local function Balls(rows)
	return function(vf) for y, o in rows do for x, c in { black, white, tan } do
		local p = Part(vf, V(2.7, 2.7, 2.7), V((x - 2) * 2.85, (2 - y) * 2.85, 0), o) p.Shape, p.Color = Enum.PartType.Ball, c
	end end end
end
local one = Balls({ { Material = M.Glass }, { Material = M.Glass, Transparency = 0.25 }, { Reflectance = 0.5 } })
local two = Balls({ { Material = M.Glass, Transparency = 0.5 }, { Material = M.Glass, Transparency = 0.75 }, { Material = M.Glass, Transparency = 0.9 } })
local z = gray(0)
for _, l in { { gray(200), z, into }, { z, gray(200), into }, { C(200, 0, 0), C(0, 200, 0), into }, { gray(128), gray(128), into }, { z, z, into }, { gray(255), z, into }, { z, gray(255), into }, { z, gray(200), V(0, -1, -1) }, { gray(100), gray(200), V(0, 0, 1) }, { gray(200), gray(140), slant } } do Lit(l[1], l[2], l[3])(Panels) end
for _, l in { { gray(200), z, into, "white" }, { z, z, into, "white" }, { z, gray(200), into, "white" }, { z, z, into, "blue" }, { gray(200), z, into, "blue" }, { C(200, 0, 0), C(0, 200, 0), into, "blue" }, { z, z, into, "default" }, { gray(200), z, into, "default" }, { z, z, into, "dim" }, { gray(200), gray(140), slant, "default" } } do Lit(l[1], l[2], l[3], l[4])(Panels) end
for _, build in { one, two } do for _, l in { { gray(200), z, into }, { z, gray(200), into }, { C(200, 0, 0), C(0, 200, 0), slant }, { gray(200), gray(140), slant }, { z, z, into } } do Lit(l[1], l[2], l[3])(build) end end
for _, build in { one, two } do for _, l in { { z, z, into, "white" }, { z, z, into, "blue" }, { gray(200), z, into, "blue" }, { z, z, into, "default" }, { gray(200), gray(140), slant, "default" } } do Lit(l[1], l[2], l[3], l[4])(build) end end
