-- Where a ViewportFrame in a SurfaceGui or BillboardGui draws. Each board holds, from the left, a ViewportFrame with an orange block on
-- blue, an ImageLabel and a Frame. In the command bar: require(module)("edit"). In a play test: "server" on the server, "client" on the client.
local C, V = Color3.fromRGB, Vector3.new
local function New(class, parent, o)
	local new = Instance.new(class)
	for k, v in o or {} do (new :: any)[k] = v end
	new.Parent = parent
	return new
end
local home = workspace:FindFirstChild("Boards") or New("Folder", workspace, { Name = "Boards" })
local function Board(at, name)
	local part = New("Part", home, { Name = name, Anchored = true, Size = V(11, 5, 1), CFrame = CFrame.new((at % 4 - 1.5) * 12, 509 - at // 4 * 7, 0) * CFrame.Angles(0, math.pi, 0), Color = C(70, 70, 70), Material = Enum.Material.SmoothPlastic })
	return part
end
-- (`before`: the GUI goes to its parent before it is filled)
local function Gui(class, parent, adornee, o, before)
	local gui = Instance.new(class)
	if class == "SurfaceGui" then
		gui.Face, gui.CanvasSize, gui.SizingMode = Enum.NormalId.Front, Vector2.new(660, 300), Enum.SurfaceGuiSizingMode.FixedSize
	else
		gui.Size, gui.StudsOffsetWorldSpace, gui.AlwaysOnTop = UDim2.fromScale(11, 5), V(0, 0, 1), true
	end
	gui.LightInfluence, gui.Adornee = 0, adornee
	for k, v in o or {} do (gui :: any)[k] = v end
	if before then gui.Parent = parent end
	local cell = UDim2.new(1 / 3, -20, 1, -20)
	local vf = New("ViewportFrame", gui, { Size = cell, Position = UDim2.new(0, 10, 0, 10), BackgroundColor3 = C(40, 80, 200), BorderSizePixel = 0 })
	New("Part", vf, { Anchored = true, Size = V(4, 4, 4), CFrame = CFrame.Angles(0.4, 0.6, 0), Color = C(255, 150, 40), Material = Enum.Material.SmoothPlastic })
	vf.CurrentCamera = New("Camera", vf, { CFrame = CFrame.lookAt(V(0, 0, 12), Vector3.zero), FieldOfView = 40 })
	New("ImageLabel", gui, { Size = cell, Position = UDim2.new(1 / 3, 10, 0, 10), BackgroundColor3 = C(255, 255, 255), Image = "rbxasset://textures/face.png", BorderSizePixel = 0 })
	New("Frame", gui, { Size = cell, Position = UDim2.new(2 / 3, 10, 0, 10), BackgroundColor3 = C(60, 200, 90), BorderSizePixel = 0 })
	gui.Parent = parent
	return gui
end
return function(where)
	local own = if game:GetService("Players").LocalPlayer then game:GetService("Players").LocalPlayer:WaitForChild("PlayerGui") else game:GetService("StarterGui")
	if where ~= "server" then
		local camera = workspace.CurrentCamera
		camera.CameraType = Enum.CameraType.Scriptable
		camera.FieldOfView, camera.CFrame = 42, CFrame.lookAt(V(0, 502, 40), V(0, 502, 0))
	end
	task.wait(1)
	local cases = {}
	if where == "edit" then
		cases = {
			function(at) local p = Board(at, "in the part") Gui("SurfaceGui", p) end,
			function(at) local p = Board(at, "in the part, AlwaysOnTop") Gui("SurfaceGui", p, nil, { AlwaysOnTop = true }) end,
			function(at) local p = Board(at, "in a folder, Adornee") Gui("SurfaceGui", New("Folder", home), p) end,
			function(at) local p = Board(at, "BillboardGui in the part") Gui("BillboardGui", p) end,
			function(at) local p = Board(at, "StarterGui, Adornee") Gui("SurfaceGui", own, p) end,
			function(at) local p = Board(at, "StarterGui, Adornee, billboard") Gui("BillboardGui", own, p) end,
			function(at) local p = Board(at, "StarterGui, then moved to the part") local g = Gui("SurfaceGui", own, p) task.wait(1) g.Parent = p end,
			function(at) local p = Board(at, "a copy of one in StarterGui") local g = Gui("SurfaceGui", own, p) task.wait(1) local c = g:Clone() g:Destroy() c.Parent = p end,
		}
	elseif where == "server" then
		cases = {
			function(at) local p = Board(at, "server: in the part") Gui("SurfaceGui", p) end,
			function(at) local p = Board(at, "server: BillboardGui in the part") Gui("BillboardGui", p) end,
			function(at) local p = Board(at, "server: PlayerGui, Adornee") Gui("SurfaceGui", game:GetService("Players"):GetPlayers()[1].PlayerGui, p, { ResetOnSpawn = false }) end,
		}
	else
		cases = {
			[4] = function(at) local p = Board(at, "client: in the part") Gui("SurfaceGui", p) end,
			[5] = function(at) local p = Board(at, "client: in the part, filled there") Gui("SurfaceGui", p, nil, nil, true) end,
			[6] = function(at) local p = Board(at, "client: BillboardGui in the part") Gui("BillboardGui", p) end,
			[7] = function(at) local p = Board(at, "client: PlayerGui, Adornee") Gui("SurfaceGui", own, p, { ResetOnSpawn = false }) end,
			[8] = function(at) local p = Board(at, "client: PlayerGui, Adornee, billboard") Gui("BillboardGui", own, p, { ResetOnSpawn = false }) end,
			[9] = function(at) local p = Board(at, "client: PlayerGui, then moved to the part") local g = Gui("SurfaceGui", own, p) task.wait(1) g.Parent = p end,
			[10] = function(at) local p = Board(at, "client: a copy of one in PlayerGui") local g = Gui("SurfaceGui", own, p) task.wait(1) local c = g:Clone() g:Destroy() c.Parent = p end,
			[11] = function(at) local p = Board(at, "client: moved to the part and back") local g = Gui("SurfaceGui", own, p, { ResetOnSpawn = false }) task.wait(1) g.Parent = p task.wait(1) g.Parent = own end,
			[12] = function(at) local p = Board(at, "client: in the part, then to PlayerGui") local g = Gui("SurfaceGui", p, p, { ResetOnSpawn = false }) task.wait(1) g.Parent = own end,
		}
	end
	for at, case in cases do case(at - 1) end
	task.wait(3)
	return "ok"
end
