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
-- out of the world and back within step 10. A thing sits on a part that goes 0.8 studs right a step, so what each step leaves lies in one place of its own; the grey ticks are the steps 6..14, step 10 is the taller one
Strict = true
Light("flat") Wall() Front()
local F = 10
local RS, RunService = game:GetService("ReplicatedStorage"), game:GetService("RunService")
-- a cell: folder h > part p (> attachments); part q goes along with p, in a folder of its own
local function Cell(way)
	local at = Next()
	for n = 6, 14 do Part(V(0.06, if n == F then 1.2 else 0.5, 0.05), at + V((n - F) * 0.8, -1.8, 0), { Color = C(200, 200, 200) }) end
	local s = { h = New("Folder", model), g = New("Folder", model) }
	for _, k in { "p", "q" } do s[k] = Part(V(0.05, 0.05, 0.05), at, { Transparency = 1 }) end
	s.p.Parent, s.q.Parent = s.h, s.g
	local step = way(s, at)
	On(function(_, n)
		local to = CF(at + V((math.max(n, 6) - F) * 0.8, 0, 0))
		s.p.CFrame, s.q.CFrame = to, to
		if step then step(n) end
		if s[n] then s[n](s) end
	end)
end
local function Out(x, to) local from = x.Parent x.Parent = to x.Parent = from end
local function Em(parent, o) return New("ParticleEmitter", parent, Set({ Texture = SQUARE, LightInfluence = 0, LightEmission = 0, Rate = 400, Lifetime = NR(5), Speed = NR(0), SpreadAngle = Vector2.zero, Rotation = NR(0), RotSpeed = NR(0), Size = NS(0.6), Color = CS(C(255, 200, 80)) }, o)) end
-- an emitter with a Rate; f in step 10
local function R(f, o, n) Cell(function(s) s.e = Em(s.p, o) s[n or F] = f end) end
-- the same on an attachment
local function RA(f) Cell(function(s) s.a = New("Attachment", s.p) s.e = Em(s.a) s[F] = f end) end
-- an emitter without one, three particles emitted in step 8
local function B(f) Cell(function(s) s.e = Em(s.p, { Enabled = false }) s[8] = function() s.e:Emit(3) end s[F] = f end) end
-- row 1: what leaves, and where to
R(function() end)
R(function(s) Out(s.e) end)
R(function(s) Out(s.e, RS) end)
R(function(s) s.e.Parent = s.q end)
R(function(s) s.e.Parent = nil s.e.Parent = s.q end)
R(function(s) s.e.Parent = s.q s.e.Parent = s.p end)
RA(function(s) Out(s.a) end)
RA(function(s) s.a.Parent = s.q end)
R(function(s) Out(s.p) end)
R(function(s) s.p.Parent = s.g end)
R(function(s) Out(s.h, RS) end)
R(function(s) Out(s.e) Out(s.e) end)
-- row 2: with Emit and Clear, no Rate
B(function(s) s.e:Emit(3) end)
B(function(s) Out(s.e) end)
B(function(s) s.e:Emit(3) Out(s.e) end)
B(function(s) Out(s.e) s.e:Emit(3) end)
B(function(s) s.e.Parent = nil s.e:Emit(3) s.e.Parent = s.p end)
B(function(s) s.e:Clear() Out(s.e) s.e:Emit(3) end)
B(function(s) Out(s.e) s.e:Clear() s.e:Emit(3) end)
B(function(s) Out(s.e) s.e:Emit(3) s.e:Clear() end)
B(function(s) s.e:Emit(3) Out(s.p) end)
B(function(s) Out(s.p) s.e:Emit(3) end)
B(function(s) s.e:Emit(3) s.e.Parent = s.q end)
B(function(s) s.p.Parent = nil s.e:Emit(3) s.p.Parent = s.h end)
-- row 3: Rate and Emit; Enabled; made in this step; after the frame is drawn
R(function(s) Out(s.e) s.e:Emit(3) end)
R(function(s) s.e:Emit(3) Out(s.e) end)
R(function(s) s.e.Enabled = false Out(s.e) end)
R(function(s) Out(s.e) s.e.Enabled = false end)
R(function(s) s.e.Enabled = false s.e.Parent = nil s.e.Enabled = true s.e.Parent = s.p end)
Cell(function(s) s[F] = function() s.e = Em(s.p, { Enabled = false }) s.e:Emit(3) end end)
Cell(function(s) s[F] = function() s.e = Em(s.p, { Enabled = false }) s.e:Emit(3) Out(s.e) end end)
Cell(function(s) s[F] = function() s.e = Em(s.p, { Enabled = false }) Out(s.e) s.e:Emit(3) end end)
Cell(function(s) s[F] = function() s.e = Em(s.p) Out(s.e) end end)
local function Beat(f) return function(s) local c c = RunService.Heartbeat:Connect(function() c:Disconnect() f(s) end) end end
R(Beat(function(s) Out(s.e) end))
Cell(function(s) s.e = Em(s.p) s[F] = Beat(function() s.e.Parent = nil end) s[F + 1] = function() s.e.Parent = s.p end end)
B(Beat(function(s) s.e:Emit(3) Out(s.e) end))
-- row 4: trails
local function Tr(f, on, folder)
	Cell(function(s)
		s.a, s.b = New("Attachment", s.p, { Position = V(0, 0.5, 0) }), New("Attachment", s.p, { Position = V(0, -0.5, 0) })
		s.t = New("Trail", if on then s[on] else s.p, { Attachment0 = s.a, Attachment1 = s.b, Lifetime = 20, LightInfluence = 0, LightEmission = 0, Texture = "", Color = CS(C(255, 200, 80)), Transparency = NS(0), MinLength = 0.05 })
		s[F] = f
	end)
end
Tr(function() end)
Tr(function(s) Out(s.t) end)
Tr(function(s) Out(s.t, RS) end)
Tr(function(s) s.t.Parent = s.q end)
Tr(function(s) Out(s.a) Out(s.b) end)
Tr(function(s) Out(s.a) end)
Tr(function(s) Out(s.p) end)
Tr(function(s) Out(s.p) end, "g")
Tr(function(s) Out(s.t) end, "g")
Tr(function(s) s.t.Attachment0 = nil s.t.Attachment0 = s.a end)
Tr(function(s) Out(s.h) end)
Tr(function(s) s.p.Parent = s.g end)
-- row 5: beams that scroll
local function Be(f, on)
	Cell(function(s, at)
		s.a, s.b = New("Attachment", s.p, { WorldPosition = at + V(-2.6, 0, 0) }), New("Attachment", s.p, { WorldPosition = at + V(2.6, 0, 0) })
		s.t = New("Beam", if on then s[on] else s.p, { Attachment0 = s.a, Attachment1 = s.b, Width0 = 1.5, Width1 = 1.5, LightInfluence = 0, Texture = ARROW, TextureMode = Enum.TextureMode.Stretch, TextureSpeed = 1.5, Color = CS(C(255, 200, 80)), Transparency = NS(0) })
		s[F] = f
		return function() s.a.WorldPosition, s.b.WorldPosition = at + V(-2.6, 0, 0), at + V(2.6, 0, 0) end
	end)
end
Be(function() end)
Be(function(s) Out(s.t) end)
Be(function(s) Out(s.t, RS) end)
Be(function(s) s.t.Parent = s.q end)
Be(function(s) Out(s.a) Out(s.b) end)
Be(function(s) Out(s.a) end)
Be(function(s) Out(s.p) end)
Be(function(s) Out(s.p) end, "g")
Be(function(s) Out(s.t) end, "g")
Be(function(s) s.t.Attachment0 = nil s.t.Attachment0 = s.a end)
Be(function(s) Out(s.h) end)
Be(function(s) s.p.Parent = s.g end)
-- row 6: over two steps, which stays as it was: out and back, out and into another, straight into another
Cell(function(s) s.e = Em(s.p) s[F] = function() s.e.Parent = nil end s[F + 1] = function() s.e.Parent = s.p end end)
Cell(function(s) s.e = Em(s.p) s[F] = function() s.e.Parent = nil end s[F + 1] = function() s.e.Parent = s.q end end)
Cell(function(s) s.e = Em(s.p) s[F] = function() s.e.Parent = s.q end s[F + 1] = function() s.e.Parent = s.p end end)
-- into a camera's place and a WorldModel's, both in the Workspace, and back
R(function(s) Out(s.e, workspace.CurrentCamera) end)
R(function(s) Out(s.e, New("WorldModel", s.g)) end)
-- locked to its part, with a Rate of 60, with a Clear() after or before it, and a step or two later or a step earlier
R(function(s) Out(s.e) end, { LockedToPart = true })
R(function(s) Out(s.e) end, { Rate = 60 })
R(function(s) Out(s.e) s.e:Clear() end)
R(function(s) s.e:Clear() Out(s.e) end)
R(function(s) Out(s.e) end, nil, F + 1)
R(function(s) Out(s.e) end, nil, F + 2)
R(function(s) Out(s.e) end, nil, F - 1)

-- one Step a frame until Context.Hold, then every emitter and beam stands still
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
