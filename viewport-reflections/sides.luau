-- Glass from behind, Glass with clear corners and texels, Reflectance below 0 and above 1, dark Metal, long LightDirections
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

local z, into = C(0, 0, 0), V(0, 0, -1)
local function Sheet(alpha)
	local mesh = AS:CreateEditableMesh()
	local n, v, u, c = mesh:AddNormal(V(0, 0, 1)), {}, {}, {}
	for i, at in { V(-1, -1, 0), V(1, -1, 0), V(1, 1, 0), V(-1, 1, 0) } do
		v[i], u[i] = mesh:AddVertex(at * 0.5), mesh:AddUV(Vector2.new(at.X * 0.5 + 0.5, 0.5 - at.Y * 0.5))
		c[i] = mesh:AddColor(C(255, 255, 255), if alpha and at.X > 0 then 0 else 1)
	end
	for _, t in { { 1, 2, 3 }, { 1, 3, 4 } } do
		local f = mesh:AddTriangle(v[t[1]], v[t[2]], v[t[3]])
		mesh:SetFaceNormals(f, { n, n, n }) mesh:SetFaceUVs(f, { u[t[1]], u[t[2]], u[t[3]] }) mesh:SetFaceColors(f, { c[t[1]], c[t[2]], c[t[3]] })
	end
	-- (a second, tiny one off its plane, for a depth other than 0)
	local w = { mesh:AddVertex(V(0, 0, -0.5)), mesh:AddVertex(V(0.001, 0, -0.5)), mesh:AddVertex(V(0, 0.001, -0.5)) }
	local f = mesh:AddTriangle(w[1], w[2], w[3]) mesh:SetFaceNormals(f, { n, n, n }) mesh:SetFaceUVs(f, { u[1], u[1], u[1] }) mesh:SetFaceColors(f, { c[1], c[1], c[1] })
	return AS:CreateMeshPartAsync(Content.fromObject(mesh))
end
local plain, faded = Sheet(false), Sheet(true)
local function Mesh(vf, from, at, turn, o)
	local p = from:Clone()
	p.Anchored, p.Material, p.Color, p.Size, p.CFrame = true, M.Glass, z, V(1.1, 1.1, 0.1), CF(at) * CFrame.Angles(0, math.rad(turn), 0)
	p.DoubleSided = true
	for k, v in o or {} do p[k] = v end
	p.Parent = vf
end
local function F(ambient, light, build, o)
	local all = { Ambient = C(ambient, ambient, ambient), LightColor = C(light, light, light), LightDirection = into, BackgroundColor3 = C(200, 100, 50) }
	for k, v in o or {} do (all :: any)[k] = v end
	return VF(all, build, { eye = V(0, 0, 100), fov = 5 })
end
local turns = { 0, 20, 40, 60, 75, 180, 200, 220, 240, 255 }
-- 1 to 6: a sheet turned 0 to 75 degrees (above) and those and 180 more (below): black, tan, white, by Transparency 0, 0.25, 0.5; lit by Ambient (1 to 3) and by LightColor (4 to 6)
for _, l in { { 200, 0 }, { 0, 200 } } do
	for _, t in { 0, 0.25, 0.5 } do
		F(l[1], l[2], function(vf)
			for k, color in { z, C(200, 120, 60), C(255, 255, 255) } do
				for i, turn in turns do Mesh(vf, plain, V(((i - 1) % 5 - 2) * 1.4, (3 - k) * 2.6 - (i - 1) // 5 * 1.3 - 2, 0), turn, { Color = color, Transparency = t }) end
			end
		end)
	end
end
-- 7 to 10: vertex alpha 1 to 0 across, and a texture with clear texels, at Transparency 0, 0.25, 0.5, 0.75 (above alpha, below texels; black and tan)
local holes = Image(64, function(u, v) if Check(u, v, 4) then return 230, 200, 160, 255 end return 90, 110, 140, 0 end)
for _, t in { 0, 0.25, 0.5, 0.75 } do
	F(200, 100, function(vf)
		for i, color in { z, C(200, 120, 60) } do
			Mesh(vf, faded, V(i * 4 - 6, 2, 0), 0, { Color = color, Transparency = t, Size = V(3.4, 3.4, 0.1) })
			Mesh(vf, plain, V(i * 4 - 6, -2, 0), 0, { Color = color, Transparency = t, Size = V(3.4, 3.4, 0.1), TextureContent = holes })
		end
	end)
end
-- 11 and 12: Reflectance -1, -0.5, -0.1, 0, 0.5, 1, 1.5, 2: black and white, SmoothPlastic and Glass; under Ambient, and LightColor beside it
for _, l in { 0, 100 } do
	F(200, l, function(vf)
		for k, r in { -1, -0.5, -0.1, 0, 0.5, 1, 1.5, 2 } do
			for i, o in { { M.SmoothPlastic, z }, { M.SmoothPlastic, C(255, 255, 255) }, { M.Glass, z }, { M.Glass, C(255, 255, 255) } } do Part(vf, V(0.9, 1.4, 0.05), V(k * 1.05 - 4.7, 5.6 - i * 2.2, 0), { Material = o[1], Color = o[2], Reflectance = r }) end
		end
	end)
end
-- 13: dark Metal and white Metal by Reflectance 0 to 1 under Ambient
F(200, 0, function(vf) for k = 0, 6 do for i, c in { C(20, 20, 20), C(128, 128, 128), C(255, 255, 255) } do Part(vf, V(1, 1.6, 0.05), V(k * 1.15 - 3.45, 5 - i * 2.4, 0), { Material = M.Metal, Color = c, Reflectance = k / 6 }) end end end)
-- 14 to 20: LightDirection 1e10, 1e19, 1e20, 1e30 and 3e38 along Z, one that isn't finite, light from behind
for _, d in { 1e10, 1e19, 1e20, 1e30, 3e38, math.huge, 1 } do
	F(80, 255, function(vf) for i, o in { { M.SmoothPlastic, z }, { M.SmoothPlastic, C(200, 140, 90) }, { M.Glass, C(200, 140, 90) } } do Part(vf, V(2.4, 2.4, 2.4), CF((i - 2) * 3, 1.6, 0) * CFrame.Angles(0.3, 0.6, 0), { Material = o[1], Color = o[2] }) Part(vf, V(2.4, 2.4, 0.1), V((i - 2) * 3, -2, 0), { Material = o[1], Color = o[2] }) end end, { LightDirection = V(0, 0, d) })
end
