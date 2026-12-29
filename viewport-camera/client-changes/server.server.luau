local Storage = game:GetService("ReplicatedStorage")
local Cases = require(Storage:WaitForChild("Cases"))
local Home = Instance.new("Folder")
Home.Name = "Views"
local Cameras = {}
for _, Case in Cases do
	local F = Instance.new("ViewportFrame")
	F.Name = Case[1]
	local C = Instance.new("Camera")
	C.CFrame, C.FieldOfView, C.Parent = CFrame.new(0, 0, 12), 40, Storage
	F.CurrentCamera, F.Parent = C, Home
	Cameras[Case[1]] = C
end
Home.Parent = Storage
local Go = Instance.new("RemoteEvent")
Go.Name, Go.Parent = "Go", Storage
Go.OnServerEvent:Wait()
for _, Case in Cases do
	local C = Cameras[Case[1]]
	if Case[2] ~= "angle" then C.CFrame = CFrame.new(6, 8, 16) end
	if Case[2] ~= "place" then C.FieldOfView = 50 end
end
task.wait(1)
Go:FireAllClients()
