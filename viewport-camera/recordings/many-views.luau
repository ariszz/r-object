-- 48 ViewportFrames that look through 8 cameras, which turn every frame, and 48 more through cameras that stand still
return function(Context)
	local Board = Instance.new("Part")
	Board.Name, Board.Anchored, Board.Size, Board.Parent = "Board", true, Vector3.new(48, 8, 1), workspace
	local Gui = Instance.new("SurfaceGui")
	Gui.CanvasSize, Gui.Adornee, Gui.Parent = Vector2.new(4800, 800), Board, game:GetService("Players").LocalPlayer.PlayerGui
	local Cameras = {}
	for Index = 1, 16 do
		local Camera = Instance.new("Camera")
		Camera.CFrame, Camera.FieldOfView, Camera.Parent = CFrame.new(0, 0, 12), 30 + Index, workspace
		Cameras[Index] = Camera
	end
	for Index = 0, 95 do
		local Frame = Instance.new("ViewportFrame")
		Frame.Name, Frame.Position, Frame.Size = `View{Index}`, UDim2.fromOffset(Index % 48 * 100, Index // 48 * 100), UDim2.fromOffset(90, 90)
		Frame.CurrentCamera = Cameras[Index // 6 + 1]
		Instance.new("Part").Parent = Frame
		Frame.Parent = Gui
	end
	game:GetService("RunService").Heartbeat:Connect(function()
		local Turn = os.clock()
		for Index = 1, 8 do
			Cameras[Index].CFrame = CFrame.Angles(0, Turn + Index, 0) * CFrame.new(0, 0, 12)
			Cameras[Index].FieldOfView = 40 + 10 * math.sin(Turn + Index)
		end
	end)
end
