-- Each frame has a server's camera at (0, 0, 12) and 40 degrees, which every client gets the view of; the client gives it one of its own
local Storage = game:GetService("ReplicatedStorage")
print(`Studio {version()}, play test, server script:`) printidentity()
local Home = Instance.new("Folder") Home.Name = "Views"
local function Camera(Place, Angle)
	local C = Instance.new("Camera") C.Name, C.CFrame, C.FieldOfView, C.Parent = "server's", Place, Angle, Storage
	return C
end
local Frames = {}
for _, Name in { "1 CFrame", "2 FieldOfView", "3 both", "4 same values", "5 another camera", "6 nil", "7 nothing" } do
	local F = Instance.new("ViewportFrame") F.Name = Name
	F.CurrentCamera = Camera(CFrame.new(0, 0, 12), 40) F.Parent = Home
	Frames[string.sub(Name, 1, 1)] = F
end
Home.Parent = Storage
local Go = Instance.new("RemoteEvent") Go.Name = "Go" Go.Parent = Storage
Go.OnServerEvent:Wait()
Frames["1"].CurrentCamera.CFrame = CFrame.new(6, 8, 16)
Frames["2"].CurrentCamera.FieldOfView = 50
Frames["3"].CurrentCamera.CFrame, Frames["3"].CurrentCamera.FieldOfView = CFrame.new(6, 8, 16), 50
Frames["4"].CurrentCamera.CFrame, Frames["4"].CurrentCamera.FieldOfView = CFrame.new(0, 0, 12), 40
Frames["5"].CurrentCamera = Camera(CFrame.new(6, 8, 16), 50)
Frames["6"].CurrentCamera = nil
task.wait(0.5)
Go:FireAllClients()
