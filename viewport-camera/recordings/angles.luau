-- ViewportFrames whose CurrentCamera has a FieldOfView of 1, 2, 3, 40 and 120 degrees. Each looks at a white block, 100 studs away, that
-- fills half the height of the view at that angle; the height it is drawn with tells the angle a renderer took.
return function(Context)
	local StarterGui = game:GetService("StarterGui")
	StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.All, false)
	StarterGui:SetCore("TopbarEnabled", false)
	local Board = Instance.new("Part")
	Board.Name, Board.Anchored, Board.Size, Board.CFrame, Board.Color, Board.Parent = "Board", true, Vector3.new(25, 5, 1), CFrame.new(0, 500, 0), Color3.new(), workspace
	local Gui = Instance.new("SurfaceGui")
	Gui.CanvasSize, Gui.LightInfluence, Gui.Adornee, Gui.Parent = Vector2.new(2000, 400), 0, Board, game:GetService("Players").LocalPlayer.PlayerGui
	for Index, Angle in { 1, 2, 3, 40, 120 } do
		local Frame = Instance.new("ViewportFrame")
		Frame.Name, Frame.Position, Frame.Size = `Angle{Angle}`, UDim2.fromOffset((Index - 1) * 400 + 10, 10), UDim2.fromOffset(380, 380)
		Frame.BackgroundColor3, Frame.BorderSizePixel, Frame.Ambient, Frame.LightColor = Color3.new(0.2, 0.2, 0.2), 0, Color3.new(1, 1, 1), Color3.new()
		local Block = Instance.new("Part")
		Block.Anchored, Block.Size, Block.CFrame = true, Vector3.new(100 * math.tan(math.rad(Angle / 2)), 100 * math.tan(math.rad(Angle / 2)), 0.05), CFrame.new(0, 0, -100)
		Block.Material, Block.Color, Block.Parent = Enum.Material.SmoothPlastic, Color3.new(1, 1, 1), Frame
		local Camera = Instance.new("Camera")
		Camera.CFrame, Camera.FieldOfView, Camera.Parent = CFrame.identity, Angle, Frame
		Frame.CurrentCamera, Frame.Parent = Camera, Gui
	end
	task.wait(0.2)
end
