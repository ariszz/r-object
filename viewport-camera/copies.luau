-- ViewportFrames without a camera, copies, and frames whose camera was taken away. Made on a client: a LocalScript runs it, or r-object render.
return function()
	local V = Vector3.new
	local home = Instance.new("ScreenGui")
	home.Name, home.ZIndexBehavior = "Copies", Enum.ZIndexBehavior.Sibling
	home.Parent = game:GetService("Players").LocalPlayer:WaitForChild("PlayerGui")
	local n = 0
	local function Place(vf)
		vf.Size, vf.Position, vf.Parent = UDim2.fromOffset(200, 200), UDim2.fromOffset(20 + n * 210, 80), home
		n += 1
		return vf
	end
	-- a block 12 studs in front of a view at the origin
	local function Make(set)
		local vf = Instance.new("ViewportFrame")
		vf.BackgroundColor3 = Color3.fromRGB(40, 80, 200)
		local p = Instance.new("Part")
		p.Anchored, p.Size, p.CFrame, p.Color, p.Material, p.Parent = true, V(4, 4, 4), CFrame.new(0, 0, -12) * CFrame.Angles(0.4, 0.6, 0), Color3.fromRGB(255, 150, 40), Enum.Material.SmoothPlastic, vf
		local c = Instance.new("Camera")
		c.CFrame, c.FieldOfView, c.Parent = CFrame.new(0, 0, 4), 40, vf
		if set then vf.CurrentCamera = c end
		return vf, c
	end
	Place((Make(false))) -- 1: no CurrentCamera
	local a = Place((Make(true))) -- 2: a camera 16 studs away, FieldOfView 40
	Place(a:Clone()) -- 3: a copy of 2
	local b, camera = Make(true) -- 4: a copy, made before its original's camera moved
	local copy = Place(b:Clone())
	camera.CFrame = CFrame.new(0, 0, 40)
	local c = Place((Make(true))) -- 5: CurrentCamera set, then nil
	c.CurrentCamera = nil
	Place(copy:Clone()) -- 6: a copy of 4
	return "ok"
end
