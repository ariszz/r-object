-- what a ViewportFrame shows of adornments: each class on a part of its own, 1 to 13 (13: a Visible attachment); then as the frame's child, on a clear part, in a WorldModel, on a Model and always on top
-- for the command bar of an empty place: 20 ViewportFrames in a ScreenGui, 10 to a row, seen at a screen scale of 1.25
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

local tilt = CFrame.Angles(0.3, 0.6, 0)
local light = { LightDirection = V(-1, -1, -1), Ambient = C(120, 120, 120), LightColor = C(200, 200, 200) }
local red = C(255, 0, 0)
local function On(class, o, where)
	VF(light, function(vf)
		local home = if where == "world" then New("WorldModel", vf) else vf
		local p = Part(home, V(3, 3, 3), CF(0, 0, 0) * tilt)
		if where == "clear" then p.Transparency = 1 end
		local all = { Adornee = p }
		if where == "model" then local m = New("Model", home) p.Parent = m all.Adornee = m end
		for k, v in o or {} do all[k] = v end
		if where == "frame" then New(class, vf, all) else New(class, p, all) end
	end)
end
local handle = { Color3 = red, CFrame = CF(0, 0, 2.5) }
local function H(o) local all = table.clone(handle) for k, v in o do (all :: any)[k] = v end return all end
On("SelectionBox", { LineThickness = 0.2, Color3 = red, SurfaceTransparency = 0.5, SurfaceColor3 = C(0, 255, 0) })
On("SelectionSphere", { Color3 = red, SurfaceTransparency = 0.5 })
On("SurfaceSelection", { Color3 = red, TargetSurface = Enum.NormalId.Back })
On("Handles", { Color3 = red })
On("ArcHandles", { Color3 = red })
On("BoxHandleAdornment", H({ Size = V(2, 2, 2) }))
On("SphereHandleAdornment", H({ Radius = 1.2 }))
On("CylinderHandleAdornment", H({ Radius = 1, Height = 2 }))
On("ConeHandleAdornment", H({ Radius = 1, Height = 3 }))
On("LineHandleAdornment", H({ Length = 4, Thickness = 20 }))
On("ImageHandleAdornment", H({ Size = Vector2.new(3, 3), Image = "rbxasset://textures/SurfacesDefault.png" }))
On("WireframeHandleAdornment", H({}))
VF(light, function(vf) local p = Part(vf, V(3, 3, 3), CF(0, 0, 0) * tilt) New("Attachment", p, { Visible = true, Position = V(0, 0, 2.5) }) end)
On("SelectionBox", { LineThickness = 0.2, Color3 = red }, "frame")
On("BoxHandleAdornment", H({ Size = V(2, 2, 2) }), "frame")
On("SelectionBox", { LineThickness = 0.2, Color3 = red }, "clear")
On("SelectionBox", { LineThickness = 0.2, Color3 = red }, "world")
On("SelectionBox", { LineThickness = 0.2, Color3 = red }, "model")
On("BoxHandleAdornment", H({ Size = V(2, 2, 2), AlwaysOnTop = true, ZIndex = 5 }))
On("SphereHandleAdornment", H({ Radius = 1.2, AlwaysOnTop = true, ZIndex = 5 }), "world")
