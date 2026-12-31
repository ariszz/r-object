-- Highlights over parts whose colour a ColorCorrectionEffect pushes under black or over white.
-- Columns: parts from dark to bright, then two of Neon. Rows: one Highlight each, the last none. `Hold` picks the case.
return function(Context)
local V, C = Vector3.new, Color3.fromRGB
local Lighting = game:GetService("Lighting")
local old = workspace:FindFirstChild("Scene")
if old then old:Destroy() end
local model = Instance.new("Model")
model.Name = "Scene"
model.Parent = workspace
for _, child in Lighting:GetChildren() do child:Destroy() end
Instance.new("Sky", Lighting)
Lighting.Brightness, Lighting.GlobalShadows = 0, true
Lighting.Ambient, Lighting.OutdoorAmbient = C(170, 170, 170), C(170, 170, 170)
Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale = 0, 0
Lighting.ClockTime, Lighting.GeographicLatitude, Lighting.ShadowSoftness = 14.5, 0, 0.2
Lighting.ColorShift_Top, Lighting.ColorShift_Bottom, Lighting.FogEnd = C(0, 0, 0), C(0, 0, 0), 100000
local function New(class, parent, options)
	local new = Instance.new(class)
	for key, value in options do (new :: any)[key] = value end
	new.Parent = parent
	return new
end
local function Part(size, at, color)
	local new = Instance.new("Part")
	new.Anchored, new.Material, new.Color, new.CanCollide, new.CastShadow = true, Enum.Material.SmoothPlastic, color, false, false
	new.TopSurface, new.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
	new.Size, new.Position = size, at
	new.Parent = model
	return new
end

local cols = { C(5, 5, 5), C(40, 40, 60), C(60, 60, 160), C(160, 60, 60), C(110, 110, 110), C(150, 140, 120), C(190, 190, 190), C(225, 225, 225), C(255, 255, 255), C(255, 180, 60) }
local W, K, R = C(255, 255, 255), C(0, 0, 0), C(255, 40, 40)
-- FillColor, FillTransparency, OutlineColor, OutlineTransparency
local fills = { { W, 0.3, W, 0 }, { K, 0.3, W, 0 }, { R, 0.5, W, 0 }, { W, 0.7, W, 0 }, { W, 1, W, 0.5 } }
local lines = { { W, 1, W, 0.3 }, { W, 1, K, 0.3 }, { W, 1, R, 0.5 }, { W, 0.5, K, 0.5 }, { R, 0.4, W, 0.8 } }
-- Brightness, Contrast, Saturation, TintColor
local S = { -0.1, 2, -1 }
local cases = {
	{}, { S }, { { 0, 2, 0 } }, { { 0.4, 0, 0 } }, { { -0.4, 0, 0 } }, { { 0.1, 5, -1 } },
	{ { 0, 1, 0, C(255, 120, 60) } }, { { -0.2, 1, 0, C(255, 180, 120) }, { 0.1, 0.5, -0.5, C(120, 255, 200) } },
	{ retro = true }, { S, retro = true }, { S, bloom = true }, { S, blur = true }, { S, occluded = true }, { { 0, 20, 0 } },
	{ { -0.8, 0, 0 }, { 0.8, 0, 0 } }, { exposure = 2 }, { S, lines = true }, { { 0, 2, 0 }, lines = true }, { lines = true }, { retro = true, exposure = 3 },
}
local case = cases[Context.Hold or 1]
Lighting.ExposureCompensation = case.exposure or 0
Part(V(220, 120, 1), V(0, 100, -12), C(110, 110, 110))
local rows = if case.lines then lines else fills
for r = 1, 6 do for i = 1, 12 do
	local at = V((i - 6.5) * 8, (3.5 - r) * 8 + 100, 0)
	local m = New("Model", model, {})
	local p = Part(V(4, 4, 1), at, cols[math.min(i, 10)])
	p.Parent = m
	if i == 11 then p.Material, p.Color = Enum.Material.Neon, C(80, 160, 255) elseif i == 12 then p.Material, p.Color = Enum.Material.Neon, C(255, 90, 60) end
	-- Occluded: a plate before the right half
	if case.occluded then Part(V(3, 5, 1), at + V(1.5, 0, 2), C(90, 90, 90)) end
	local h = rows[r]
	if h then New("Highlight", m, { FillColor = h[1], FillTransparency = h[2], OutlineColor = h[3], OutlineTransparency = h[4], DepthMode = if case.occluded then Enum.HighlightDepthMode.Occluded else Enum.HighlightDepthMode.AlwaysOnTop }) end
end end
for i, e in ipairs(case) do New("ColorCorrectionEffect", Lighting, { Name = "Correction" .. i, Brightness = e[1], Contrast = e[2], Saturation = e[3], TintColor = e[4] or W }) end
if case.retro then New("ColorGradingEffect", Lighting, { TonemapperPreset = Enum.TonemapperPreset.Retro }) end
if case.bloom then New("BloomEffect", Lighting, { Intensity = 1, Size = 24, Threshold = 0.8 }) end
if case.blur then New("BlurEffect", Lighting, { Size = 24 }) end
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView = Enum.CameraType.Scriptable, 21.5
camera.CFrame = CFrame.lookAt(V(0, 100, 130), V(0, 100, 0))
return model
end
