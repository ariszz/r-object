-- the light grid's sun on a leaning white screen that fills no voxel, across casters 512 studs long along Z; graphics quality level 1, whose sun
-- has no shadow maps. The screen's normal leans 30 degrees up, so its point (x, y) reads the grid at (x, y + 3) whatever its Z
local Lighting = game:GetService("Lighting")
local V, C = Vector3.new, Color3.fromRGB
local old = workspace:FindFirstChild("Scene")
if old then old:Destroy() end
local model = Instance.new("Model")
model.Name = "Scene"
model.Parent = workspace
for _, child in Lighting:GetChildren() do child:Destroy() end
Instance.new("Sky", Lighting)
Lighting.Brightness, Lighting.GlobalShadows, Lighting.ExposureCompensation, Lighting.ShadowSoftness = 1, true, 0, 0.2
Lighting.Ambient, Lighting.OutdoorAmbient, Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = C(0, 0, 0), C(0, 0, 0), 0, 0
Lighting.ColorShift_Top, Lighting.ColorShift_Bottom, Lighting.FogEnd = C(0, 0, 0), C(0, 0, 0), 100000
Lighting.GeographicLatitude = 23.5
local function Block(from, to, options)
	local new = Instance.new("Part")
	new.Anchored, new.Material, new.Color = true, Enum.Material.SmoothPlastic, C(90, 90, 90)
	new.TopSurface, new.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
	new.Size, new.CFrame = to - from, CFrame.new((from + to) / 2)
	for key, value in options or {} do (new :: any)[key] = value end
	new.Parent = model
	return new
end
-- casters: from X, Y to X, Y
local function Field(clock, casters, x, y)
	Lighting.ClockTime = clock
	for _, c in casters do Block(V(c[1], c[2], -192), V(c[3], c[4], 320)) end
	local high = 160 / math.cos(math.rad(30))
	local screen = Block(V(0, 0, 0), V(340, high, 0.05), { CastShadow = false, Color = C(255, 255, 255), Name = "Screen" })
	screen.CFrame = CFrame.new(x, y, 64) * CFrame.Angles(math.rad(-30), 0, 0)
	local camera = workspace.CurrentCamera
	camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 28
	camera.CFrame, camera.Focus = CFrame.lookAt(V(x, y, 364), V(x, y, 64)), CFrame.new(x, y, 64)
end
Field(12, { { 40, 120, 104, 124 } }, 72, 64)
return true
