-- a flat white mesh by its vertex alpha in ViewportFrames over a green Frame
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

Target.Back.BackgroundColor3 = C(0, 170, 0)
local function Sheet(alpha)
	local mesh = AS:CreateEditableMesh()
	local n, v, u, c = mesh:AddNormal(V(0, 0, 1)), {}, {}, mesh:AddColor(C(255, 255, 255), alpha)
	for i, at in { V(-1, -1, 0), V(1, -1, 0), V(1, 1, 0), V(-1, 1, 0) } do
		v[i], u[i] = mesh:AddVertex(at * 0.5), mesh:AddUV(Vector2.new(at.X * 0.5 + 0.5, 0.5 - at.Y * 0.5))
	end
	for _, t in { { 1, 2, 3 }, { 1, 3, 4 } } do
		local f = mesh:AddTriangle(v[t[1]], v[t[2]], v[t[3]])
		mesh:SetFaceNormals(f, { n, n, n }) mesh:SetFaceUVs(f, { u[t[1]], u[t[2]], u[t[3]] }) mesh:SetFaceColors(f, { c, c, c })
	end
	-- (a second, tiny one off its plane, for a depth other than 0)
	local w = { mesh:AddVertex(V(0, 0, -0.5)), mesh:AddVertex(V(0.001, 0, -0.5)), mesh:AddVertex(V(0, 0.001, -0.5)) }
	local f = mesh:AddTriangle(w[1], w[2], w[3]) mesh:SetFaceNormals(f, { n, n, n }) mesh:SetFaceUVs(f, { u[1], u[1], u[1] }) mesh:SetFaceColors(f, { c, c, c })
	return AS:CreateMeshPartAsync(Content.fromObject(mesh))
end
local sheets = {}
for _, alpha in { 0, 0.25, 0.5, 0.75, 1 } do sheets[alpha] = Sheet(alpha) end
local function F(alpha, clear, o, look, behind)
	local all = { Ambient = C(255, 255, 255), LightColor = C(0, 0, 0), BackgroundColor3 = C(200, 100, 50), BackgroundTransparency = clear }
	for k, v in o or {} do (all :: any)[k] = v end
	return VF(all, function(vf)
		if behind then Part(vf, V(7, 3, 1), V(0, 0, -4), { Color = C(80, 160, 255) }) end
		local p = sheets[alpha]:Clone()
		p.Anchored, p.Material, p.Color, p.Size, p.CFrame = true, M.SmoothPlastic, C(255, 255, 255), V(6, 6, 0.1), CF(0, 0, 0)
		for k, v in look or {} do p[k] = v end
		p.Parent = vf
	end, { eye = V(0, 0, 100), fov = 5 })
end
-- 1 to 6: vertex alpha 0, 0.5, 1 before an opaque background and before a clear one
for _, clear in { 0, 1 } do for _, alpha in { 0, 0.5, 1 } do F(alpha, clear) end end
-- 7 to 10: 0.25 and 0.75, the same two; 11 to 15: 0 to 1 before a half clear background
for _, clear in { 0, 1 } do for _, alpha in { 0.25, 0.75 } do F(alpha, clear) end end
for _, alpha in { 0, 0.25, 0.5, 0.75, 1 } do F(alpha, 0.5) end
-- 16 to 21: 1 to 6 half faded; 22 to 24: 1 to 3 tinted
for _, clear in { 0, 1 } do for _, alpha in { 0, 0.5, 1 } do F(alpha, clear, { ImageTransparency = 0.5 }) end end
for _, alpha in { 0, 0.5, 1 } do F(alpha, 0, { ImageColor3 = C(255, 120, 60) }) end
-- 25 to 30: 1 to 6 with a block behind the mesh; 31 to 36: 1 to 6 at Transparency 0.5
for _, clear in { 0, 1 } do for _, alpha in { 0, 0.5, 1 } do F(alpha, clear, nil, nil, true) end end
for _, clear in { 0, 1 } do for _, alpha in { 0, 0.5, 1 } do F(alpha, clear, nil, { Transparency = 0.5 }) end end
-- 37 to 40: a mesh of a darker colour: 0 and 0.5 before both
for _, clear in { 0, 1 } do for _, alpha in { 0, 0.5 } do F(alpha, clear, nil, { Color = C(120, 60, 200) }) end end
