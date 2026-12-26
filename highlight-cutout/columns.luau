local V, C, CF = Vector3.new, Color3.fromRGB, CFrame.new
local Lighting = game:GetService("Lighting")
local old = workspace:FindFirstChild("Scene")
if old then old:Destroy() end
local model = Instance.new("Model")
model.Name = "Scene"
model.Parent = workspace
for _, child in Lighting:GetChildren() do child:Destroy() end
for _, child in workspace.CurrentCamera:GetChildren() do child:Destroy() end
Instance.new("Sky", Lighting)
-- "night": local lights alone; "day": sun, sky and ambient
local function Light(kind)
	local day = kind == "day"
	Lighting.Brightness, Lighting.GlobalShadows = if day then 3 else 0, true
	local ambient = if day then C(70, 70, 70) else C(0, 0, 0)
	Lighting.Ambient, Lighting.OutdoorAmbient = ambient, ambient
	Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = if day then 1 else 0, if day then 1 else 0
	Lighting.ClockTime, Lighting.GeographicLatitude, Lighting.ShadowSoftness = 14.5, 0, 0.2
	Lighting.ColorShift_Top, Lighting.ColorShift_Bottom, Lighting.ExposureCompensation = C(0, 0, 0), C(0, 0, 0), 0
	Lighting.FogEnd = 100000
end
local function Set(instance, options)
	for key, value in options or {} do (instance :: any)[key] = value end
	return instance
end
local function Part(size, at, options)
	local new = Instance.new("Part")
	new.Anchored, new.Material, new.Color = true, Enum.Material.SmoothPlastic, C(255, 255, 255)
	new.TopSurface, new.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
	new.Size, new.CFrame = size, if typeof(at) == "Vector3" then CF(at) else at
	Set(new, options)
	new.Parent = model
	return new
end
local function Lamp(at, options, kind)
	local carrier = Part(V(0.2, 0.2, 0.2), at, { Transparency = 1, CastShadow = false })
	local light = Instance.new(kind or "PointLight")
	light.Shadows = false
	Set(light, options)
	light.Parent = carrier
	return light
end
local function Cam(eye, target, fov)
	local camera = workspace.CurrentCamera
	camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, fov
	camera.CFrame = CFrame.lookAt(eye, target)
end
local tags = {}
local function Tag(name, at) table.insert(tags, { name, at }) end
local function New(class, parent, options)
	local new = Instance.new(class)
	Set(new, options)
	new.Parent = parent
	return new
end
local function Done()
	local camera, out = workspace.CurrentCamera, {}
	local size = camera.ViewportSize
	for _, tag in tags do
		local p = camera:WorldToViewportPoint(tag[2])
		table.insert(out, string.format("%s %.5f %.5f", (string.gsub(tag[1], " ", "_")), p.X / size.X, p.Y / size.Y))
	end
	return table.concat(out, "\n")
end

-- Highlights on MeshParts whose SurfaceAppearance has AlphaMode Transparency; columns and rows as in cases below
local O = V(0, 0, 0)
Light("day")
Part(V(150, 90, 1), O + V(0, 0, -14), { Color = C(110, 120, 130) })
local AS = game:GetService("AssetService")
local N = 128
local function Image(paint)
	local image = AS:CreateEditableImage({ Size = Vector2.new(N, N) })
	local data = buffer.create(N * N * 4)
	for y = 0, N - 1 do for x = 0, N - 1 do
		local r, g, b, a = paint(x / N, y / N)
		local at = (y * N + x) * 4
		buffer.writeu8(data, at, r) buffer.writeu8(data, at + 1, g) buffer.writeu8(data, at + 2, b) buffer.writeu8(data, at + 3, a)
	end end
	image:WritePixelsBuffer(Vector2.zero, Vector2.new(N, N), data)
	return image
end
local function Check(u, v) return (math.floor(u * 4) + math.floor(v * 4)) % 2 == 0 end
local grid = Image(function(u, v) if Check(u, v) then return 230, 200, 160, 255 end return 90, 110, 140, 255 end)
local cut = Image(function(u, v) if Check(u, v) then return 230, 200, 160, 255 end return 90, 110, 140, math.floor(v * 255) end)
local grad = Image(function(u) local c = math.floor(u * 255) return c, c, c, 255 end)
local half = Image(function(u) local c = if u < 0.5 then 255 else 0 return c, c, c, 255 end)
local bump = Image(function(u, v) local s = math.sin(u * math.pi * 16) * 0.5 return math.floor(127.5 + s * 127.5), 128, math.floor(127.5 + math.sqrt(1 - s * s) * 127.5), 255 end)
-- a box and a ball, each with its uv
local function Box(mesh)
	local e = 0.5
	local faces = { { V(0, 0, 1), V(1, 0, 0), V(0, 1, 0) }, { V(0, 0, -1), V(-1, 0, 0), V(0, 1, 0) }, { V(1, 0, 0), V(0, 0, -1), V(0, 1, 0) }, { V(-1, 0, 0), V(0, 0, 1), V(0, 1, 0) }, { V(0, 1, 0), V(1, 0, 0), V(0, 0, -1) }, { V(0, -1, 0), V(1, 0, 0), V(0, 0, 1) } }
	for _, f in faces do
		local vs, ns, uvs = {}, {}, {}
		for i, c in { { -1, -1 }, { 1, -1 }, { 1, 1 }, { -1, 1 } } do
			vs[i] = mesh:AddVertex((f[1] + f[2] * c[1] + f[3] * c[2]) * e) ns[i] = mesh:AddNormal(f[1]) uvs[i] = mesh:AddUV(Vector2.new((c[1] + 1) / 2, (1 - c[2]) / 2))
		end
		for _, t in { { 1, 2, 3 }, { 1, 3, 4 } } do local face = mesh:AddTriangle(vs[t[1]], vs[t[2]], vs[t[3]]) mesh:SetFaceNormals(face, { ns[t[1]], ns[t[2]], ns[t[3]] }) mesh:SetFaceUVs(face, { uvs[t[1]], uvs[t[2]], uvs[t[3]] }) end
	end
end
local function Ball(mesh)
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
local errors = {}
local sources = {}
for k, build in { Box, Ball } do
	local mesh = AS:CreateEditableMesh() build(mesh)
	sources[k] = AS:CreateMeshPartAsync(Content.fromObject(mesh))
end
local A, M, D = Enum.AlphaMode, Enum.Material, Enum.HighlightDepthMode
local function Alpha(f) return Image(function(u, v) return 230, 200, 160, f(u, v) end) end
-- 16 steps along the card: from 0 to 255 by 17, and from 51 to 66 by 1; holes; a fine check whose alpha is 255 or 0; one alpha all over
local steps, fine = Alpha(function(u) return math.floor(u * 16) * 17 end), Alpha(function(u) return 51 + math.floor(u * 16) end)
local holes = Alpha(function(u, v) return if Check(u, v) then 255 else 0 end)
local tiny = Alpha(function(u, v) return if (math.floor(u * 64) + math.floor(v * 64)) % 2 == 0 then 255 else 0 end)
local sparse = Alpha(function(u, v) return if math.floor(u * 64) % 4 == 0 then 255 else 0 end)
local a100, a200 = Alpha(function() return 100 end), Alpha(function() return 200 end)
local function Card(at, image, o, sa, size, turn)
	local p = sources[1]:Clone()
	p.Anchored, p.Material, p.Color, p.Size, p.CFrame = true, M.SmoothPlastic, C(255, 255, 255), size or V(8, 8, 1), CF(at) * (turn or CFrame.identity)
	local s = AS:CreateSurfaceAppearanceAsync({ ColorMap = Content.fromObject(image) })
	s.AlphaMode = A.Transparency
	Set(s, sa) Set(p, o)
	s.Parent = p
	p.Parent = model
	return p
end
local function HL(on, o) return Set(New("Highlight", on, { FillColor = C(255, 60, 40), OutlineColor = C(40, 255, 90), FillTransparency = 0.3, DepthMode = D.Occluded }), o) end
local blue = { FillColor = C(60, 60, 255), OutlineColor = C(255, 255, 0) }
local function At(i) return O + V(((i - 1) % 8 - 3.5) * 14, 21 - ((i - 1) // 8) * 14, 0) end
-- 8 columns of one alpha each, blended between: where the fill begins between two columns gives the alpha it begins at
local function Columns(first, step)
	local image = AS:CreateEditableImage({ Size = Vector2.new(8, 8) })
	local data = buffer.create(256)
	for y = 0, 7 do for x = 0, 7 do for k, v in { 230, 200, 160, first + x * step } do buffer.writeu8(data, (y * 8 + x) * 4 + k - 1, v) end end end
	image:WritePixelsBuffer(Vector2.zero, Vector2.new(8, 8), data)
	return image
end
local low, wide, high, higher = Columns(60, 1), Columns(20, 30), Columns(85, 3), Columns(80, 6)
local ramp = Alpha(function(u) return math.floor(u * 255) end)
local front = V(0, 0, 4)
local function Behind(at, o) HL(Part(V(9, 9, 2), at, { Color = C(120, 170, 220) }), o) end
local function Person(at, image, o, h) local m = New("Model", model) New("Humanoid", m) Card(at, image, o).Parent = m HL(m, h) end
local cases = {
	function(at) HL(Card(at, low)) end,
	function(at) HL(Card(at, wide)) end,
	function(at) HL(Card(at, low), { DepthMode = D.AlwaysOnTop }) end,
	function(at) HL(Card(at, wide, { Material = M.Glass })) end,
	function(at) Card(at + front, high) Behind(at) end,
	function(at) Card(at + front, higher) Behind(at) end,
	function(at) Card(at + front, wide) Behind(at) end,
	function(at) Card(at + front, higher, { Material = M.Glass }) Behind(at) end,
	-- the same at other sizes on the screen
	function(at) HL(Card(at, ramp)) end,
	function(at) HL(Card(at, ramp, nil, nil, V(4, 4, 1))) end,
	function(at) HL(Card(at, ramp, nil, nil, V(2, 2, 0.5))) end,
	function(at) HL(Card(at, ramp, nil, nil, V(1, 1, 0.2))) end,
	function(at) Card(at + front, ramp) Behind(at) end,
	function(at) Card(at + front, ramp, nil, nil, V(4, 4, 1)) Behind(at) end,
	function(at) Card(at + front, ramp, nil, nil, V(2, 2, 0.5)) Behind(at) end,
	function(at) Card(at + front, ramp, nil, nil, V(1, 1, 0.2)) Behind(at) end,
	-- a character's by its Transparency
	function(at) Person(at, steps, { Transparency = 0.0005 }) end,
	function(at) Person(at, steps, { Transparency = 0.002 }) end,
	function(at) Person(at, steps, { Transparency = 0.005 }) end,
	function(at) Person(at, steps, { Transparency = 0.009 }) end,
	function(at) Person(at, steps, { Material = M.Glass }) end,
	function(at) Person(at, steps, { Material = M.Neon }) end,
	function(at) Person(at, steps, { Transparency = 0.005 }, { DepthMode = D.AlwaysOnTop }) end,
	function(at) Person(at, steps, nil, { DepthMode = D.AlwaysOnTop }) end,
	-- a part's alone
	function(at) HL(Card(at, steps, { Transparency = 0.005 })) end,
	function(at) HL(Card(at, steps, { Transparency = 0.0099 })) end,
	function(at) HL(Card(at, steps, { Transparency = 0.0101 })) end,
	function(at) HL(Card(at, steps, { Transparency = 0.005, Material = M.Glass })) end,
	function(at) HL(Card(at, steps, { Transparency = 0.01, Material = M.Glass })) end,
	function(at) HL(Card(at, steps, { Transparency = 0.0101, Material = M.Glass })) end,
	function(at) HL(Card(at, steps, { Transparency = 0.02, Material = M.Glass })) end,
	function(at) HL(Card(at, steps, { Transparency = 0.1, Material = M.Glass })) end,
}
for i, make in cases do make(At(i)) end
Cam(O + V(0, 0, 90), O, 42)
return "ok"
