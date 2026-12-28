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
-- where the texture of a trail lies after MaxLength, Lifetime or a TextureLength of 0 gave way, one step a drawn frame
Strict = true
Light("flat") Wall() Front()
local M = Enum.TextureMode
local STRIPE = "rbxasset://textures/ui/Input/DashedLine90.png" -- opaque in the first half of each repeat
local function Tr(mode, set, o, way)
	local at = CF(Next())
	way = way or function(n) return CF(n / 8 - 2.5, 0, 0) end
	local p = Part(V(0.05, 0.05, 0.05), at * way(1), { Transparency = 1 })
	local a, b = New("Attachment", p, { Position = V(0, 0.8, 0) }), New("Attachment", p, { Position = V(0, -0.8, 0) })
	local t = New("Trail", p, Set({ Attachment0 = a, Attachment1 = b, Lifetime = 20, LightInfluence = 0, Texture = STRIPE, TextureLength = 1, TextureMode = mode, Color = CS(C(255, 255, 255)), Transparency = NS(0), MinLength = 0.05 }, o))
	On(function(_, n) p.CFrame = at * way(n) if set then set(t, n) end end)
end
local function At(steps) return function(t, n) if steps[n] then Set(t, steps[n]) end end end -- [step] = the properties set then
local function Rest(n) return CF((if n < 14 then n elseif n < 26 then 14 else n - 12) / 8 - 2.5, 0, 0) end -- stands still from step 14 to 26
local S, SHORT = M.Static, { MaxLength = 1.55 }
-- row 1: MaxLength cuts the trail, which becomes Static or gets another TextureLength, and the limit goes
Tr(M.Stretch, At { [20] = { TextureMode = S }, [30] = { MaxLength = 0 } }, SHORT)
Tr(M.Wrap, At { [20] = { TextureMode = S }, [30] = { MaxLength = 0 } }, SHORT)
Tr(S, At { [20] = { TextureLength = 0.5 }, [30] = { MaxLength = 0 } }, SHORT)
Tr(S, At { [30] = { MaxLength = 0 } }, SHORT)
Tr(M.Stretch, At { [30] = { MaxLength = 0 } }, SHORT)
Tr(M.Stretch, At { [20] = { TextureMode = S, MaxLength = 0 } }, SHORT)
Tr(M.Stretch, At { [20] = { TextureMode = S }, [30] = { MaxLength = 2.55 } }, SHORT)
Tr(M.Stretch, At { [10] = SHORT, [20] = { TextureMode = S }, [30] = { MaxLength = 0 } })
Tr(M.Wrap, At { [10] = SHORT, [20] = { TextureMode = S }, [30] = { MaxLength = 0 } })
Tr(M.Stretch, At { [20] = { TextureMode = S }, [30] = { MaxLength = 0 } }, { MaxLength = 1.55, MinLength = 0.9 })
Tr(M.Stretch, At { [20] = { TextureMode = S }, [22] = { Enabled = false }, [30] = { MaxLength = 0 } }, SHORT)
Tr(M.Stretch, At { [8] = { Enabled = false }, [13] = { Enabled = true }, [24] = { TextureMode = S }, [32] = { MaxLength = 0 } }, SHORT)
-- row 2: a short Lifetime that grows
Tr(S, At { [30] = { Lifetime = 20 } }, { Lifetime = 0.2 })
Tr(M.Stretch, At { [30] = { Lifetime = 20 } }, { Lifetime = 0.2 })
Tr(M.Wrap, At { [30] = { Lifetime = 20 } }, { Lifetime = 0.2 })
Tr(M.Stretch, At { [20] = { TextureMode = S }, [30] = { Lifetime = 20 } }, { Lifetime = 0.2 })
Tr(S, At { [24] = { TextureLength = 0.5 }, [30] = { Lifetime = 20 } }, { Lifetime = 0.2 })
Tr(S, At { [20] = { Lifetime = 0.1 }, [30] = { Lifetime = 20 } })
Tr(S, At { [20] = { Lifetime = 0.1 }, [21] = { Lifetime = 20 } })
Tr(M.Stretch, At { [20] = { Lifetime = 0.1, TextureMode = S }, [21] = { Lifetime = 20 } })
Tr(M.Stretch, At { [20] = { Lifetime = 0.1 }, [21] = { Lifetime = 20, TextureMode = S } })
Tr(S, At { [30] = { Lifetime = 20 } }, { Lifetime = 0.2, MinLength = 0.9 })
Tr(S, At { [20] = { Lifetime = 0.1 } })
Tr(M.Stretch, At { [20] = { Lifetime = 0.1 } })
-- row 3: a TextureLength of 0, or close to it, and then 1 again
Tr(S, At { [15] = { TextureLength = 0 }, [20] = { TextureLength = 1 } })
Tr(S, At { [15] = { TextureLength = 0 }, [16] = { TextureLength = 1 } })
Tr(S, At { [20] = { TextureLength = 1 } }, { TextureLength = 0 })
Tr(S, nil, { TextureLength = 0 })
Tr(M.Wrap, nil, { TextureLength = 0 })
Tr(M.Stretch, nil, { TextureLength = 0 })
Tr(S, At { [15] = { TextureLength = 0.001 }, [20] = { TextureLength = 1 } })
Tr(S, At { [15] = { TextureLength = 0.03 }, [20] = { TextureLength = 1 } })
Tr(S, At { [15] = { TextureLength = -1 }, [20] = { TextureLength = 1 } })
Tr(S, At { [16] = { TextureLength = 0 }, [20] = { TextureLength = 1 } }, nil, Rest)
Tr(S, At { [15] = { TextureLength = 0 }, [20] = { TextureLength = 1 } }, { MinLength = 0.9 })
Tr(M.Stretch, At { [20] = { TextureMode = S, TextureLength = 1 } }, { TextureLength = 0 })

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
