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

-- the other maps of a SurfaceAppearance as EditableImages of one-texel checks, each above one of 32-texel checks
Light("day")
Part(V(150, 90, 1), V(0, 0, -14), { Color = C(110, 120, 130) })
local AS = game:GetService("AssetService")
-- a box with its uv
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
local tilt = CFrame.identity
local mesh = AS:CreateEditableMesh() Box(mesh)
local source = AS:CreateMeshPartAsync(Content.fromObject(mesh))
-- squares of `step` texels, by turns of two colours
local function Checks(size, step, a, b)
	local image = AS:CreateEditableImage({ Size = Vector2.new(size, size) })
	local data = buffer.create(size * size * 4)
	for y = 0, size - 1 do for x = 0, size - 1 do
		local c, at = if (x // step + y // step) % 2 == 0 then a else b, (y * size + x) * 4
		for k = 1, 4 do buffer.writeu8(data, at + k - 1, c[k] or 255) end
	end end
	image:WritePixelsBuffer(Vector2.zero, Vector2.new(size, size), data)
	return image
end
local function Card(at, maps, sa, o)
	local p = source:Clone()
	p.Anchored, p.Material, p.Color, p.Size, p.CFrame, p.CastShadow = true, Enum.Material.SmoothPlastic, C(200, 200, 200), V(12, 12, 1), CF(at) * tilt, false
	Set(p, o)
	p.Parent = model
	if maps then
		for key, image in maps do maps[key] = Content.fromObject(image) end
		Set(AS:CreateSurfaceAppearanceAsync(maps), sa).Parent = p
	end
	return p
end
local black, white, up, down = { 0, 0, 0 }, { 255, 255, 255 }, { 128, 30, 200 }, { 128, 226, 200 }
local gray = { Color = C(110, 110, 110) }
local metal, plain = Checks(4, 4, white, white), Checks(4, 4, black, black)
local cases = {}
for _, step in { 1, 32 } do
	-- (each image twice: a client has room for so many)
	local leans, blues, steps = Checks(512, step, up, down), Checks(512, step, { 128, 128, 255 }, { 128, 128, 0 }), Checks(512, step, black, white)
	table.insert(cases, function(at) Card(at, { NormalMap = leans }, nil, gray) end)
	table.insert(cases, function(at) Card(at, { NormalMap = blues }, nil, gray) end)
	table.insert(cases, function(at) Card(at, { RoughnessMap = steps, MetalnessMap = metal }, nil, gray) end)
	table.insert(cases, function(at) Card(at, { RoughnessMap = steps, MetalnessMap = plain }, nil, { Color = C(10, 10, 10) }) end)
	table.insert(cases, function(at) Card(at, { MetalnessMap = steps }, nil, gray) end)
	table.insert(cases, function(at) Card(at, { MetalnessMap = steps }, nil, { Color = C(230, 60, 20) }) end)
end
for i, make in cases do
	tilt = CFrame.identity
	local at = V(((i - 1) % 6 - 2.5) * 18, 26 - ((i - 1) // 6) * 15, 0)
	make(at)
	tilt = CFrame.Angles(math.rad(-75), 0, 0)
	at = V(((i - 1) % 6 - 2.5) * 18, -8 - ((i - 1) // 6) * 12, 0)
	make(at)
end
Cam(V(0, 0, 90), V(0, 0, 0), 42)
return "ok"
