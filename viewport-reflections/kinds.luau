-- what stands in a frame's world, forty kinds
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

local light = { LightDirection = V(-1, -1, -1), Ambient = C(120, 120, 120), LightColor = C(200, 200, 200) }
local function F(build, o, look) local all = table.clone(light) for k, v in o or {} do all[k] = v end return VF(all, build, look) end
local check = Image(64, function(u, v) if Check(u, v, 4) then return 230, 200, 160 end return 90, 110, 140 end)
local holes = Image(64, function(u, v) if Check(u, v, 4) then return 230, 200, 160, 255 end return 90, 110, 140, math.floor(v * 255) end)
local ramp = Image(64, function(u) local c = math.floor(u * 255) return c, c, c end)
local half = Image(64, function(u) local c = if u < 0.5 then 255 else 0 return c, c, c end)
local bump = Image(64, function(u) local s = math.sin(u * math.pi * 8) * 0.6 return math.floor(127.5 + s * 127.5), 128, math.floor(127.5 + math.sqrt(1 - s * s) * 127.5) end)
local mesh = AS:CreateEditableMesh()
do
	local R, S = 16, 24
	local vs, ns, uvs = {}, {}, {}
	for r = 0, R do for s = 0, S do
		local a, b = r / R * math.pi, s / S * 2 * math.pi
		local d = V(math.sin(a) * math.sin(b), math.cos(a), math.sin(a) * math.cos(b))
		local k = r * (S + 1) + s
		vs[k] = mesh:AddVertex(d * 0.5) ns[k] = mesh:AddNormal(d) uvs[k] = mesh:AddUV(Vector2.new(s / S * 2, r / R))
	end end
	local function Tri(a, b, c) local f = mesh:AddTriangle(vs[a], vs[b], vs[c]) mesh:SetFaceNormals(f, { ns[a], ns[b], ns[c] }) mesh:SetFaceUVs(f, { uvs[a], uvs[b], uvs[c] }) end
	for r = 0, R - 1 do for s = 0, S - 1 do local a = r * (S + 1) + s local b, c, d = a + 1, a + S + 1, a + S + 2 if r > 0 then Tri(a, c, b) end if r < R - 1 then Tri(b, c, d) end end end
end
local ball = AS:CreateMeshPartAsync(Content.fromObject(mesh))
local function Mesh(vf, at, size, o, maps, alpha)
	local p = ball:Clone()
	p.Anchored, p.Material, p.Color, p.Size, p.CFrame = true, M.SmoothPlastic, C(255, 255, 255), size, CF(at)
	for k, v in o or {} do p[k] = v end
	if maps then local s = AS:CreateSurfaceAppearanceAsync(maps) if alpha then s.AlphaMode = alpha end s.Parent = p end
	p.Parent = vf
	return p
end
local big = V(7, 7, 7)
local tilt = CFrame.Angles(0.3, 0.6, 0)
local function Two(kind, o) return function(vf) for i = -1, 1, 2 do local p = Part(vf, V(3, 3, 3), CF(i * 2.4, 0, 0) * tilt, { Color = C(200, 140, 90) }) local s = New("SpecialMesh", p, { MeshType = kind }) for k, v in o or {} do s[k] = v end if i == 1 then p.Material = M.Neon end end end end
local face, torso, grid = "rbxasset://textures/face.png", "rbxasset://fonts/torso.mesh", "rbxasset://textures/face.png"
-- 1 to 10: a MeshPart and its SurfaceAppearance
F(function(vf) Mesh(vf, V(0, 0, 0), big) end)
F(function(vf) Mesh(vf, V(0, 0, 0), big, { TextureContent = check }) end)
F(function(vf) Mesh(vf, V(0, 0, 0), big, nil, { ColorMap = check }) end)
F(function(vf) Mesh(vf, V(0, 0, 0), big, nil, { ColorMap = check, RoughnessMap = ramp }) end)
F(function(vf) Mesh(vf, V(0, 0, 0), big, nil, { ColorMap = check, RoughnessMap = ramp, MetalnessMap = half }) end)
F(function(vf) Mesh(vf, V(0, 0, 0), big, nil, { NormalMap = bump }) end)
F(function(vf) Mesh(vf, V(0, 0, 0), big, nil, { ColorMap = holes }, Enum.AlphaMode.Transparency) end)
F(function(vf) Mesh(vf, V(0, 0, 0), big, { Color = C(80, 200, 90) }, { ColorMap = holes }, Enum.AlphaMode.Overlay) end)
F(function(vf) Mesh(vf, V(0, 0, 0), big, { Color = C(80, 200, 90) }, { ColorMap = holes }, Enum.AlphaMode.TintMask) end)
F(function(vf) Mesh(vf, V(0, 0, 0), big, { Transparency = 0.5, TextureContent = check }) end)
-- 11 to 20: SpecialMeshes, Decals and Textures
F(Two(Enum.MeshType.FileMesh, { MeshId = torso, Scale = V(2, 2, 2) }))
F(Two(Enum.MeshType.FileMesh, { MeshId = torso, Scale = V(2, 2, 2), TextureId = face, VertexColor = V(1, 0.6, 0.6) }))
F(Two(Enum.MeshType.Head, { Scale = V(1.25, 1.25, 1.25) }))
F(Two(Enum.MeshType.Sphere))
F(function(vf) New("Decal", Part(vf, V(6, 6, 2), CF(0, 0, 0), { Color = C(200, 140, 90) }), { Face = Enum.NormalId.Back, Texture = face }) end)
F(function(vf) New("Decal", Part(vf, V(6, 6, 2), CF(0, 0, 0), { Color = C(200, 140, 90) }), { Face = Enum.NormalId.Back, ColorMapContent = check, Transparency = 0.5, Color3 = C(255, 90, 90) }) end)
F(function(vf) New("Texture", Part(vf, V(6, 6, 2), CF(0, 0, 0) * tilt, { Color = C(200, 140, 90) }), { Face = Enum.NormalId.Back, ColorMapContent = holes, StudsPerTileU = 2, StudsPerTileV = 3 }) end)
F(function(vf) New("Decal", Part(vf, V(6, 6, 2), CF(0, 0, 0), { Transparency = 1 }), { Face = Enum.NormalId.Back, ColorMapContent = holes }) end)
F(function(vf) New("Decal", Part(vf, V(6, 6, 2), CF(0, 0, 0), { Material = M.Neon, Color = C(200, 140, 90) }), { Face = Enum.NormalId.Back, ColorMapContent = holes }) end)
F(function(vf) New("Decal", Part(vf, V(6, 6, 2), CF(0, 0, 0), { Transparency = 0.6, Color = C(200, 140, 90) }), { Face = Enum.NormalId.Back, ColorMapContent = check, Transparency = 0.3 }) end)
-- 21 to 30: order, Highlights and lights
F(function(vf) for i = 0, 3 do Part(vf, V(4, 4, 0.5), V(i * 1.3 - 2, i - 1.5, i * 1.5 - 2), { Transparency = 0.5, Color = Color3.fromHSV(i / 4, 1, 1) }) end end)
F(function(vf) for i = 3, 0, -1 do Part(vf, V(4, 4, 0.5), V(i * 1.3 - 2, i - 1.5, i * 1.5 - 2), { Transparency = 0.5, Color = Color3.fromHSV(i / 4, 1, 1), Material = if i % 2 == 0 then M.Glass else M.SmoothPlastic }) end end)
F(function(vf) Part(vf, V(6, 6, 6), CF(0, 0, 0) * tilt, { Transparency = 0.5, Color = C(80, 160, 255) }) Part(vf, V(3, 3, 3), CF(0, 0, 0) * tilt, { Color = C(255, 120, 60) }) end)
F(function(vf) New("Highlight", Part(vf, V(5, 5, 5), CF(0, 0, 0) * tilt)) end)
F(function(vf) local m = New("Model", vf) Part(m, V(3, 3, 3), CF(-2, 0, 0) * tilt) Part(m, V(3, 3, 3), CF(2, 0, 0) * tilt) New("Highlight", m, { FillTransparency = 1, DepthMode = Enum.HighlightDepthMode.Occluded }) end)
F(function(vf) local p = Part(vf, V(3, 3, 3), CF(0, 0, 0) * tilt) New("PointLight", p, { Brightness = 5, Range = 20 }) Part(vf, V(12, 1, 12), V(0, -3, 0)) end)
F(function(vf) Part(vf, V(12, 1, 12), V(0, -3, 0)) Part(vf, V(3, 5, 3), CF(0, 0, 0) * tilt, { Color = C(200, 140, 90) }) end)
F(function(vf) New("Sky", vf) Pair(vf, -2.5, { Material = M.Metal, Color = C(200, 140, 90) }) Pair(vf, 2.5, { Reflectance = 1 }) end)
F(function(vf) New("Sky", vf) Pair(vf, -2.5, { Color = C(200, 140, 90) }) Pair(vf, 2.5, { Material = M.Glass, Transparency = 0.5, Color = C(200, 140, 90) }) end)
F(function(vf) New("Sky", vf) Mesh(vf, V(0, 0, 0), big, nil, { ColorMap = check, RoughnessMap = ramp, MetalnessMap = half }) end)
-- 31 to 40: effects, adornments, holders
F(function(vf) local e = New("ParticleEmitter", Part(vf, V(3, 3, 3), CF(0, 0, 0) * tilt), { Rate = 50, Size = NumberSequence.new(2), LightEmission = 0 }) end)
F(function(vf) local p = Part(vf, V(12, 2, 1), V(0, -3, 0)) New("Beam", p, { Attachment0 = New("Attachment", p, { Position = V(-5, 3, 1) }), Attachment1 = New("Attachment", p, { Position = V(5, 3, 1) }), Width0 = 2, Width1 = 2, FaceCamera = true, Transparency = NumberSequence.new(0) }) end)
F(function(vf) local p = Part(vf, V(3, 3, 3), CF(0, 0, 0) * tilt) New("Fire", p, { Size = 8, Heat = 10 }) New("Sparkles", p) end)
F(function(vf) local p = Part(vf, V(4, 4, 4), CF(0, 0, 0) * tilt) New("SelectionBox", p, { Adornee = p, LineThickness = 0.15 }) end)
F(function(vf) local p = Part(vf, V(2, 2, 2), CF(0, 0, 0) * tilt) New("BoxHandleAdornment", p, { Adornee = p, Size = V(4, 1, 4), AlwaysOnTop = true, ZIndex = 1, Color3 = C(255, 0, 0) }) New("SphereHandleAdornment", p, { Adornee = p, CFrame = CF(0, 3, 0), Radius = 1 }) end)
F(function(vf) local p = Part(vf, V(6, 6, 1), CF(0, 0, 0)) local g = New("SurfaceGui", p, { Face = Enum.NormalId.Back }) New("Frame", g, { Size = UDim2.fromScale(0.5, 0.5), BackgroundColor3 = C(255, 0, 0) }) end)
F(function(vf) local p = Part(vf, V(2, 2, 2), CF(0, 0, 0)) local g = New("BillboardGui", p, { Size = UDim2.fromScale(5, 5) }) New("Frame", g, { Size = UDim2.fromScale(0.5, 0.5), BackgroundColor3 = C(255, 0, 0) }) end)
F(function(vf) local w = New("WorldModel", vf) local m = New("Model", w) Part(m, V(3, 3, 3), CF(-2, 0, 0) * tilt) Part(New("Folder", w), V(3, 3, 3), CF(2, 0, 0) * tilt, { Color = C(200, 140, 90) }) end)
F(function(vf) local t = New("Tool", vf) Part(t, V(3, 3, 3), CF(-2, 0, 0) * tilt) local a = New("Accessory", vf) Part(a, V(3, 3, 3), CF(2, 0, 0) * tilt, { Name = "Handle" }) end)
F(function(vf) for i, s in { "Wedge", "CornerWedge", "Cylinder", "Block" } do Part(vf, V(3, 3, 3), CF(((i - 1) % 2 - 0.5) * 4, (0.5 - (i - 1) // 2) * 4, 0) * tilt, { Shape = Enum.PartType[s], Color = C(200, 140, 90) }) end end)
