-- does a UIScale scale a ScrollingFrame's CanvasPosition: automatic canvases under scales of 1, 0.5 and 2, scrolled by 0 and by 40, and frames that just need a bar or just don't
-- for the command bar of an empty place (or a LocalScript of a play test): prints what the engine says it laid out
local Players, StarterGui = game:GetService("Players"), game:GetService("StarterGui")
local Gui = Instance.new("ScreenGui")
Gui.IgnoreGuiInset, Gui.Parent = true, if Players.LocalPlayer then Players.LocalPlayer:WaitForChild("PlayerGui") else StarterGui
local Rows = {}
for _, Scale in { 1, 0.5, 2 } do
	for _, Case in { { 300, 0 }, { 300, 40 }, { 190, 0 }, { 191, 0 }, { 191, 40 } } do
		local Hold = Instance.new("Frame")
		Hold.Size, Hold.Position, Hold.Parent = UDim2.fromOffset(400, 400), UDim2.fromOffset(20, 100), Gui
		Instance.new("UIScale", Hold).Scale = Scale
		local Scroll = Instance.new("ScrollingFrame")
		Scroll.Size, Scroll.CanvasSize, Scroll.AutomaticCanvasSize = UDim2.fromOffset(200, 200), UDim2.new(), Enum.AutomaticSize.Y
		Scroll.ScrollBarThickness, Scroll.BorderSizePixel = 11, 1
		Instance.new("UIPadding", Scroll).PaddingBottom = UDim.new(0, 10)
		local View = Instance.new("ViewportFrame")
		View.Size, View.Parent, Scroll.Parent = UDim2.fromOffset(60, Case[1]), Scroll, Hold
		table.insert(Rows, { Scale, Case[1], Case[2], Scroll, View })
	end
end
task.wait(0.5)
for _, Row in Rows do Row[4].CanvasPosition = Vector2.new(0, Row[3]) end
task.wait(0.5)
local Lines = {}
for _, Row in Rows do
	local Scroll, View = Row[4], Row[5]
	local Down = View.AbsolutePosition.Y - Scroll.AbsolutePosition.Y
	table.insert(Lines, string.format("UIScale %g, a ViewportFrame of %d in a ScrollingFrame of 200, CanvasPosition set to %g: reads %g, moves the frame by %g, canvas %g, window %g x %g", Row[1], Row[2], Row[3], Scroll.CanvasPosition.Y, Down, Scroll.AbsoluteCanvasSize.Y, Scroll.AbsoluteWindowSize.X, Scroll.AbsoluteWindowSize.Y))
end
Gui:Destroy()
print(table.concat(Lines, "\n"))
return table.concat(Lines, "\n")
