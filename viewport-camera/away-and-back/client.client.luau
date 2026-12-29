-- The client gives the frames a camera of its own, at (1, 2, 3) and 60 degrees, and other instances values of its own
local Storage = game:GetService("ReplicatedStorage")
local Ask = require(Storage:WaitForChild("Ask"))
local Home, Go = Storage:WaitForChild("Views"), Storage:WaitForChild("Go")
while #Home:GetChildren() < 13 do task.wait() end
task.wait(0.5)
local All, Own, Frames = Home:GetChildren(), {}, {}
table.sort(All, function(A, B) return A.Name < B.Name end)
local function Read(I)
	if I:IsA("Part") then return `Transparency {I.Transparency}, Size {I.Size}, CanCollide {I.CanCollide}, attribute {I:GetAttribute("Own")}` end
	return `BackgroundTransparency {I.BackgroundTransparency}, Visible {I.Visible}, attribute {I:GetAttribute("Own")}`
end
local function Report(When)
	local Views = Ask.views(Frames)
	print(`{When}:`)
	for _, I in All do
		local Text = if I:IsA("ViewportFrame") then `CurrentCamera {if I.CurrentCamera then I.CurrentCamera.Name else "nil"}, view {Views[I.Name]}` else Read(I)
		print(`  {I.Name}: {Text}{if I.Parent then "" else " (its Parent nil here)"}`)
	end
end
for _, I in All do
	if I:IsA("ViewportFrame") then
		local C = Instance.new("Camera") C.Name, C.CFrame, C.FieldOfView = "client's", CFrame.new(1, 2, 3), 60
		Own[I] = C
		table.insert(Frames, I)
		if string.sub(I.Name, 1, 1) == "i" then I.CurrentCamera = nil elseif string.sub(I.Name, 1, 1) ~= "d" then I.CurrentCamera = C end
	elseif I:IsA("Part") then
		I.Transparency, I.Size, I.CanCollide = 0.5, Vector3.new(3, 3, 3), false
		I:SetAttribute("Own", 1)
	else
		I.BackgroundTransparency, I.Visible = 0.5, false
		I:SetAttribute("Own", 1)
	end
end
task.wait(0.2)
for _, I in All do
	I.Changed:Connect(function(Property) print(`  Changed: {I.Name}, {Property}`) end)
end
Report("the client's own given")
Go:FireServer()
Go.OnClientEvent:Wait()
Report("away")
Go:FireServer()
Go.OnClientEvent:Wait()
Report("back")
for _, I in All do
	if Own[I] and I.CurrentCamera == Own[I] then Own[I].FieldOfView = 30 end
end
task.wait(0.2)
Report("the client's own camera written, 30 degrees")
Ask.over()
