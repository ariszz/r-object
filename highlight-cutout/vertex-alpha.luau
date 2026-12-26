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

-- vertex alpha, pixelated maps and the part's own Transparency on highlighted cut-outs; 8 to a row, as in cases below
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
local function Small(n, alpha)
	local image = AS:CreateEditableImage({ Size = Vector2.new(n, n) })
	local data = buffer.create(n * n * 4)
	for y = 0, n - 1 do for x = 0, n - 1 do
		local at = (y * n + x) * 4
		buffer.writeu8(data, at, 230) buffer.writeu8(data, at + 1, 200) buffer.writeu8(data, at + 2, 160) buffer.writeu8(data, at + 3, alpha(x, y))
	end end
	image:WritePixelsBuffer(Vector2.zero, Vector2.new(n, n), data)
	return image
end
-- a box with its uv; `fades`: its vertices' alpha goes from 0 at the left to 1 at the right
local function Box(mesh, fades)
	local e = 0.5
	local faces = { { V(0, 0, 1), V(1, 0, 0), V(0, 1, 0) }, { V(0, 0, -1), V(-1, 0, 0), V(0, 1, 0) }, { V(1, 0, 0), V(0, 0, -1), V(0, 1, 0) }, { V(-1, 0, 0), V(0, 0, 1), V(0, 1, 0) }, { V(0, 1, 0), V(1, 0, 0), V(0, 0, -1) }, { V(0, -1, 0), V(1, 0, 0), V(0, 0, 1) } }
	for _, f in faces do
		local vs, ns, uvs, cs = {}, {}, {}, {}
		for i, c in { { -1, -1 }, { 1, -1 }, { 1, 1 }, { -1, 1 } } do
			vs[i] = mesh:AddVertex((f[1] + f[2] * c[1] + f[3] * c[2]) * e) ns[i] = mesh:AddNormal(f[1]) uvs[i] = mesh:AddUV(Vector2.new((c[1] + 1) / 2, (1 - c[2]) / 2)) cs[i] = if fades then mesh:AddColor(Color3.new(1, 1, 1), (f[1] + f[2] * c[1] + f[3] * c[2]).X / 2 + 0.5) else 0
		end
		for _, t in { { 1, 2, 3 }, { 1, 3, 4 } } do local face = mesh:AddTriangle(vs[t[1]], vs[t[2]], vs[t[3]]) mesh:SetFaceNormals(face, { ns[t[1]], ns[t[2]], ns[t[3]] }) mesh:SetFaceUVs(face, { uvs[t[1]], uvs[t[2]], uvs[t[3]] }) if fades then mesh:SetFaceColors(face, { cs[t[1]], cs[t[2]], cs[t[3]] }) end end
	end
end
local sources = {}
for k, fades in { false, true } do
	local mesh = AS:CreateEditableMesh() Box(mesh, fades)
	sources[k] = AS:CreateMeshPartAsync(Content.fromObject(mesh))
end
local A, M, D = Enum.AlphaMode, Enum.Material, Enum.HighlightDepthMode
local function Card(at, image, o, sa, fades)
	local p = sources[if fades then 2 else 1]:Clone()
	p.Anchored, p.Material, p.Color, p.Size, p.CFrame = true, M.SmoothPlastic, C(255, 255, 255), V(8, 8, 1), CF(at)
	Set(p, o)
	p.Parent = model
	if not image then return p end
	local s = AS:CreateSurfaceAppearanceAsync({ ColorMap = Content.fromObject(image) })
	s.AlphaMode = A.Transparency
	Set(s, sa)
	s.Parent = p
	return p
end
local function HL(on, o) return Set(New("Highlight", on, { FillColor = C(255, 60, 40), OutlineColor = C(40, 255, 90), FillTransparency = 0.3, OutlineTransparency = 1, DepthMode = D.Occluded }), o) end
local function At(i) return O + V(((i - 1) % 8 - 3.5) * 14, 21 - ((i - 1) // 8) * 14, 0) end
local front = V(0, 0, 4)
local function Behind(at, o) HL(Part(V(9, 9, 2), at, { Color = C(120, 170, 220) }), o) end
local function Person(at, image, o, sa, fades) local m = New("Model", model) New("Humanoid", m) Card(at, image, o, sa, fades).Parent = m HL(m) end
local function Flat(a) return Small(2, function() return a end) end
-- across the middle half of the card, from one alpha to the other
local function Ramp(a, b) return Small(2, function(x) return if x == 0 then a else b end) end
local full, half, low, high = Flat(255), Flat(128), Ramp(60, 70), Ramp(90, 102)
local check, blocks = Small(8, function(x, y) return if (x + y) % 2 == 0 then 255 else 0 end), Small(8, function(x) return ({ 0, 40, 64, 65, 95, 96, 97, 255 })[x + 1] end)
local sharp = { ResampleMode = Enum.ResamplerMode.Pixelated }
local cases = {
	-- vertex alpha, 0 at the left to 1 at the right
	function(at) Card(at, full, nil, nil, true) end,
	function(at) HL(Card(at, full, nil, nil, true)) end,
	function(at) HL(Card(at, full, nil, nil, true), { DepthMode = D.AlwaysOnTop }) end,
	function(at) HL(Card(at, half, nil, nil, true)) end,
	function(at) HL(Card(at, full, { Transparency = 0.01 }, nil, true)) end,
	function(at) Person(at, full, nil, nil, true) end,
	function(at) HL(Card(at, full, nil, { AlphaMode = A.Overlay }, true)) end,
	function(at) HL(Card(at, nil, nil, nil, true)) end,
	function(at) Card(at + front, full, nil, nil, true) Behind(at) end,
	function(at) Card(at + front, half, nil, nil, true) Behind(at) end,
	function(at) Card(at + front, full, { Transparency = 0.01 }, nil, true) Behind(at) end,
	function(at) Card(at + front, nil, nil, nil, true) Behind(at) end,
	-- pixelated maps: 8 x 8 texels
	function(at) HL(Card(at, check, nil, sharp)) end,
	function(at) HL(Card(at, check)) end,
	function(at) Card(at + front, check, nil, sharp) Behind(at) end,
	function(at) Card(at + front, check) Behind(at) end,
	function(at) HL(Card(at, blocks, nil, sharp)) end,
	function(at) HL(Card(at, blocks)) end,
	function(at) Card(at + front, blocks, nil, sharp) Behind(at) end,
	function(at) Card(at + front, blocks) Behind(at) end,
	-- alpha 60 to 70, and 90 to 102 before a box, by the part's Transparency
	function(at) HL(Card(at, low)) end,
	function(at) HL(Card(at, low, { Transparency = 0.005 })) end,
	function(at) HL(Card(at, low, { Transparency = 0.01 })) end,
	function(at) HL(Card(at, low, { Transparency = 0.01 }), { DepthMode = D.AlwaysOnTop }) end,
	function(at) Card(at + front, high) Behind(at) end,
	function(at) Card(at + front, high, { Transparency = 0.005 }) Behind(at) end,
	function(at) Card(at + front, high, { Transparency = 0.01 }) Behind(at) end,
	-- (the vertex alpha is there: past Transparency 0.01 the card fades by it)
	function(at) Card(at, full, { Transparency = 0.02 }, nil, true) end,
	-- two cut-outs with a Highlight each: the front one first and last in the place
	function(at) HL(Card(at + front, blocks, nil, sharp)) HL(Card(at, full), { FillColor = C(60, 60, 255) }) end,
	function(at) HL(Card(at, full), { FillColor = C(60, 60, 255) }) HL(Card(at + front, blocks, nil, sharp)) end,
	function(at) HL(Card(at + front, blocks, nil, sharp), { DepthMode = D.AlwaysOnTop }) HL(Card(at, full), { FillColor = C(60, 60, 255), DepthMode = D.AlwaysOnTop }) end,
	function(at) HL(Card(at, full), { FillColor = C(60, 60, 255), DepthMode = D.AlwaysOnTop }) HL(Card(at + front, blocks, nil, sharp), { DepthMode = D.AlwaysOnTop }) end,
}
for i, make in cases do make(At(i)) end
Cam(O + V(0, 0, 90), O, 42)
return "ok"
