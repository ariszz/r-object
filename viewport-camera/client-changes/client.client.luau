local Storage = game:GetService("ReplicatedStorage")
local Cases = require(Storage:WaitForChild("Cases"))
local Home, Go = Storage:WaitForChild("Views"), Storage:WaitForChild("Go")
while #Home:GetChildren() < #Cases do
	task.wait()
end
local Own = {}
for _, Case in Cases do
	local C = Instance.new("Camera")
	C.CFrame, C.FieldOfView, C.Parent = CFrame.new(1, 2, 3), 60, workspace
	if Case[3] == "folder" then
		C.Parent = Instance.new("Folder", workspace)
	end
	Home[Case[1]].CurrentCamera = C
	Own[Case[1]] = C
end
task.wait(0.5)
-- (a plugin's thread reads the views between the steps, read.luau: scripts can't call SerializeInstancesAsync)
local function Step(Number)
	workspace:SetAttribute("Done", Number)
	while workspace:GetAttribute("Go") ~= Number do
		task.wait()
	end
end
local Do = {
	FieldOfView = function(C) C.FieldOfView = 30 end,
	CFrame = function(C) C.CFrame = CFrame.new(9, 9, 9) end,
	both = function(C) C.FieldOfView = 30 C.CFrame = CFrame.new(9, 9, 9) end,
	MaxAxisFieldOfView = function(C) C.MaxAxisFieldOfView = 30 end,
	Focus = function(C) C.Focus = CFrame.new(4, 4, 4) end,
	Name = function(C) C.Name = "Other" end,
	CameraType = function(C) C.CameraType = Enum.CameraType.Scriptable end,
	CameraSubject = function(C) C.CameraSubject = workspace:FindFirstChildWhichIsA("BasePart", true) end,
	HeadScale = function(C) C.HeadScale = 2 end,
	Archivable = function(C) C.Archivable = false end,
	Parent = function(C) C.Parent = nil end,
	Destroy = function(C) C:Destroy() end,
	attribute = function(C) C:SetAttribute("Some", 1) end,
	tag = function(C) C:AddTag("Some") end,
	nothing = function() end,
	["same FieldOfView"] = function(C) C.FieldOfView = 60 end,
	["same CFrame"] = function(C) C.CFrame = CFrame.new(1, 2, 3) end,
	["same Focus"] = function(C) C.Focus = C.Focus end,
	["same Parent"] = function(C) C.Parent = workspace end,
	["same camera"] = function(C, F) F.CurrentCamera = C end,
	child = function(C) Instance.new("Folder").Parent = C end,
	folder = function(C) C.Parent.Parent = Storage end,
	Size = function(_, F) F.Size = UDim2.fromOffset(50, 50) end,
}
Step(1)
Go:FireServer()
Go.OnClientEvent:Wait()
Step(2)
for _, Case in Cases do
	Do[Case[3]](Own[Case[1]], Home[Case[1]])
end
task.wait(0.5)
Step(3)
