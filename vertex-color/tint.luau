return function(Context)
local V, C, CF, A = Vector3.new, Color3.fromRGB, CFrame.new, CFrame.Angles
local RGB, NS, NR, CS = Color3.new, NumberSequence.new, NumberRange.new, ColorSequence.new
local Lighting = game:GetService("Lighting")
local old = workspace:FindFirstChild("Scene")
if old then old:Destroy() end
local model = Instance.new("Model")
model.Name = "Scene"
model.Parent = workspace
for _, child in Lighting:GetChildren() do child:Destroy() end
Instance.new("Sky", Lighting)
local ARROW, FACE, DISC, SHEET, BOOM, GRAD, SQUARE = "rbxasset://textures/rotationArrow.png", "rbxasset://textures/face.png", "rbxasset://textures/whiteCircle.png", "rbxasset://textures/ui/DPadSheet.png", "rbxasset://textures/explosion.png", "rbxasset://textures/gradient.png", "rbxasset://textures/SurfacesDefault.png"
local QUAD, BALL, HEAD = "rbxasset://avatar/compositing/CompositQuad.mesh", "rbxasset://models/MaterialManager/smooth_sphere.mesh", "rbxasset://avatar/heads/head.mesh"
local function Light(kind)
	local day = kind == "day"
	local ambient = if day then C(70, 70, 70) elseif kind == "night" then C(0, 0, 0) else C(170, 170, 170)
	Lighting.Brightness, Lighting.GlobalShadows = if day then 3 else 0, true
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
local function New(class, parent, options)
	local new = Instance.new(class)
	Set(new, options)
	new.Parent = parent
	return new
end
local function Part(size, at, options)
	local new = Instance.new("Part")
	new.Anchored, new.Material, new.Color, new.CanCollide, new.CastShadow = true, Enum.Material.SmoothPlastic, C(255, 255, 255), false, false
	new.TopSurface, new.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
	new.Size, new.CFrame = size, if typeof(at) == "Vector3" then CF(at) else at
	Set(new, options)
	new.Parent = model
	return new
end
local function Cam(eye, target, fov)
	local camera = workspace.CurrentCamera
	camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, fov
	camera.CFrame = CFrame.lookAt(eye, target)
end
-- 12 x 6 cells of 8 studs in front of a grey wall
local steps, cell = {}, 0
local function On(step) table.insert(steps, step) end
local function Next()
	local at = V((cell % 12 - 5.5) * 8, (2.5 - cell // 12) * 8 + 100, 0)
	cell += 1
	return at
end
local function Wall(color) return Part(V(220, 120, 1), V(0, 100, -12), { Color = color or C(110, 110, 110) }) end
local function Front() Cam(V(0, 100, 130), V(0, 100, 0), 21.5) end
local function Lerp(a, b, t) return a + (b - a) * t end
local function Step(n) for _, step in steps do step(n / 60, n) end end
local Track, KeepLive, Strict
-- VertexColor past 2 and below 0 in little light, so that its square shows: a ball, a ForceField ball, materials and mesh types, with a Decal, without a texture or with one that is missing
Light("flat") Wall(C(60, 60, 60)) Front()
Lighting.Ambient, Lighting.OutdoorAmbient = C(24, 24, 24), C(24, 24, 24)
local Mt, Mat = Enum.MeshType, Enum.Material
local function Mesh(k, o, m)
	local p = Part(V(1, 1, 1), Next(), { Color = C(210, 120, 60) }) Set(p, o)
	local mesh = New("SpecialMesh", p, { MeshType = Mt.FileMesh, MeshId = BALL, TextureId = BOOM, Scale = V(4, 4, 4) / 171.26, VertexColor = if type(k) == "number" then V(k, k, k) else k })
	return p, Set(mesh, m)
end
local K = { 1, 2, 2.5, 3, 4, 6, 8, 12, -1, -3, -6, V(8, 2, -4) }
for _, k in K do Mesh(k) end
for _, k in K do Mesh(k, { Material = Mat.ForceField }) end
for _, o in { { Material = Mat.Plastic }, { Material = Mat.Neon }, { Material = Mat.Metal }, { Material = Mat.Glass }, { Transparency = 0.3 }, { Transparency = 0.9 }, { Reflectance = 0.5 }, { Material = Mat.ForceField, Transparency = 0.5 }, { Material = Mat.ForceField, Transparency = -2 } } do Mesh(5, o) end
for _, t in { "Head", "Sphere", "Brick" } do Mesh(5, nil, { MeshType = Mt[t], Scale = V(3, 3, 3) }) end
for _, mesh in { { TextureId = BOOM }, { TextureId = "" }, { MeshType = Mt.Head, Scale = V(3, 3, 3), TextureId = BOOM }, { MeshType = Mt.Head, Scale = V(3, 3, 3), TextureId = "" } } do
	for _, k in { 1, 5, -3 } do local p = Mesh(k, nil, mesh) New("Decal", p, { Texture = FACE, Face = Enum.NormalId.Back, Color3 = C(255, 255, 255) }) end
end
for _, mesh in { { TextureId = "" }, { TextureId = "rbxasset://textures/not-there.png" }, { MeshType = Mt.Head, Scale = V(3, 3, 3), TextureId = "" }, { MeshType = Mt.Head, Scale = V(3, 3, 3), TextureId = "rbxasset://textures/not-there.png" } } do
	for _, k in { 1, 5, -3 } do Mesh(k, nil, mesh) end
end
for _, k in { 0.5, 1, 1.5, 2, 3, -0.5 } do Mesh(k, { Material = Mat.ForceField }, { MeshType = Mt.Head, Scale = V(3, 3, 3) }) end
for _, k in { 1, 5, -3 } do local p = Mesh(k) New("Texture", p, { Texture = FACE, Face = Enum.NormalId.Back, StudsPerTileU = 1, StudsPerTileV = 1 }) end
for _, k in { 1, 5, -3 } do Mesh(k, nil, { TextureId = DISC }) end

-- one Step a frame until Context.Hold, then every emitter and beam stands still
local RunService = game:GetService("RunService")
local out, n, hold, clock, longest = { done = false, longest = 0, frames = {} }, 0, Context.Hold or 60, 0, 0
local camera = workspace.CurrentCamera
out.at, out.fov = camera.CFrame, camera.FieldOfView
if Track then Track(0, 0, out) end
Step(1) -- Studio draws no frame before the first step; r-object records one, so it must not differ
local connection
local function stop() if connection then connection:Disconnect() end end
local first = true
local last = os.clock()
connection = RunService.RenderStepped:Connect(function(dt)
	-- Strict: exactly one step a drawn frame, each a 60th of a second or a little more
	if Strict then while os.clock() - last < 1 / 60 do end last = os.clock() if n < hold then n += 1 Step(n) end clock = n / 60 end
	if first then first = false else clock += dt out.longest = math.max(out.longest, dt) end
	table.insert(out.frames, clock)
	while not Strict and n < hold and clock * 60 + 0.01 >= n do
		n += 1
		Step(n)
		if Track then Track(n / 60, n, out) end
	end
	camera.CFrame, camera.FieldOfView = out.at, out.fov
	if n >= hold then
		stop()
		if not KeepLive then for _, d in model:GetDescendants() do if d:IsA("ParticleEmitter") then d.TimeScale = 0 elseif d:IsA("Beam") then d.TextureSpeed = 0 end end end
		out.elapsed, out.done = clock, true
	end
end)
pcall(function() _G.MotionStop = stop end)
return out

end
