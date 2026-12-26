-- What a ViewportFrame that Studio leaves empty keeps: top row GUIs in their part, bottom row the same GUIs in StarterGui or PlayerGui.
-- From the left: a green Frame inside the ViewportFrame, a UIStroke and a UICorner on it, a UIListLayout with the ViewportFrame first, and one
-- in a Frame. In the command bar: require(module)("edit"). In a play test, on the client: require(module)("client").
local C, V = Color3.fromRGB, Vector3.new
local function New(class, parent, o)
	local new = Instance.new(class)
	for k, v in o or {} do (new :: any)[k] = v end
	new.Parent = parent
	return new
end
local __main = function(where)
	local own = if where == "client" then game:GetService("Players").LocalPlayer:WaitForChild("PlayerGui") else game:GetService("StarterGui")
	local camera = workspace.CurrentCamera
	camera.CameraType = Enum.CameraType.Scriptable
	camera.FieldOfView, camera.CFrame = 42, CFrame.lookAt(V(0, 502, 36), V(0, 502, 0))
	pcall(function() settings().Rendering.EditQualityLevel = Enum.QualityLevel.Level21 end)
	pcall(function() game:GetService("Selection"):Set({}) end)
	local home = New("Folder", workspace, { Name = "Kids" })
	local function View(parent, o)
		local vf = New("ViewportFrame", parent, { Size = UDim2.fromOffset(200, 200), Position = UDim2.fromOffset(40, 50), BackgroundColor3 = C(40, 80, 200), BorderSizePixel = 0 })
		New("Part", vf, { Anchored = true, Size = V(4, 4, 4), CFrame = CFrame.Angles(0.4, 0.6, 0), Color = C(255, 150, 40), Material = Enum.Material.SmoothPlastic })
		vf.CurrentCamera = New("Camera", vf, { CFrame = CFrame.lookAt(V(0, 0, 12), Vector3.zero), FieldOfView = 40 })
		return vf
	end
	local function Box(parent, x) return New("Frame", parent, { Size = UDim2.fromOffset(100, 100), Position = UDim2.fromOffset(x, 100), BackgroundColor3 = C(60, 200, 90), BorderSizePixel = 0 }) end
	local cases = {
		function(gui) Box(View(gui), 50).Position = UDim2.fromOffset(50, 50) end,
		function(gui)
			local vf = View(gui)
			New("UIStroke", vf, { Thickness = 10, Color = C(230, 40, 40) })
			New("UICorner", vf, { CornerRadius = UDim.new(0, 40) })
		end,
		function(gui)
			New("UIListLayout", gui, { FillDirection = Enum.FillDirection.Horizontal, SortOrder = Enum.SortOrder.LayoutOrder })
			View(gui)
			Box(gui, 0).LayoutOrder = 1
		end,
		function(gui) View(New("Frame", gui, { Size = UDim2.fromOffset(280, 280), Position = UDim2.fromOffset(10, 10), BackgroundColor3 = C(220, 220, 60), BorderSizePixel = 0 })) end,
	}
	for row = 0, 1 do
		for at, case in cases do
			local part = New("Part", home, { Anchored = true, Size = V(9, 9, 1), CFrame = CFrame.new((at - 2.5) * 10, 507 - row * 10, 0) * CFrame.Angles(0, math.pi, 0), Color = C(70, 70, 70), Material = Enum.Material.SmoothPlastic })
			local gui = New("SurfaceGui", nil, { Face = Enum.NormalId.Front, CanvasSize = Vector2.new(300, 300), SizingMode = Enum.SurfaceGuiSizingMode.FixedSize, LightInfluence = 0, ResetOnSpawn = false })
			if row == 1 then gui.Adornee = part end
			case(gui)
			gui.Parent = if row == 0 then part else own
		end
	end
	task.wait(4)
	return "ok"
end

return function(Context)
	__main("client")
end
