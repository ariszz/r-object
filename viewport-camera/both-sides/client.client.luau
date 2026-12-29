local Storage = game:GetService("ReplicatedStorage")
local Home, Go = Storage:WaitForChild("Views"), Storage:WaitForChild("Go")
while #Home:GetChildren() < 12 do task.wait() end
local Own = {}
for _, F in Home:GetChildren() do
	local C = Instance.new("Camera") C.CFrame, C.FieldOfView, C.Parent = CFrame.new(1, 2, 3), 60, workspace
	if F.Name ~= "i left" then F.CurrentCamera = C end
	Own[F.Name] = C
	F.Changed:Connect(function(Property) print("changed:", F.Name, Property) end)
end
task.wait(0.5)
Go:FireServer()
Go.OnClientEvent:Wait()
Own["f client after"].CFrame = CFrame.new(9, 9, 9)
task.wait(0.5)
for _, Line in require(Storage.View)({ Home }) do print(Line) end
