-- Frames (and other instances) that go to ServerStorage and come back, most with no camera given by the server
local Storage, Away = game:GetService("ReplicatedStorage"), game:GetService("ServerStorage")
local Home = Instance.new("Folder") Home.Name = "Views"
local Other = Instance.new("Folder") Other.Name = "Other"
local Frames = {}
local function Camera()
	local C = Instance.new("Camera") C.CFrame, C.FieldOfView, C.Parent = CFrame.new(0, 0, 12), 40, Storage
	return C
end
for _, Name in { "a no camera, back", "b no camera, moved inside", "c no camera, stays", "d no camera on either side, back", "e camera taken away before, back", "f server camera, back", "g camera given while away", "h camera given and taken while away", "i server camera, client's nil, back" } do
	local F = Instance.new("ViewportFrame") F.Name = Name
	if string.find(Name, "^[efi]") then F.CurrentCamera = Camera() end
	F.Parent = Home
	Frames[string.sub(Name, 1, 1)] = F
end
for _, Name in { "p back", "q stays" } do
	local P = Instance.new("Part") P.Name, P.Anchored, P.Parent = Name, true, Home
	local L = Instance.new("Frame") L.Name = `{Name}, a Frame` L.Parent = Home
	Frames[Name], Frames[L.Name] = P, L
end
Home.Parent, Other.Parent = Storage, Storage
task.wait()
Frames.e.CurrentCamera = nil
local Go = Instance.new("RemoteEvent") Go.Name = "Go" Go.Parent = Storage
local function Step()
	Go:FireAllClients()
	Go.OnServerEvent:Wait()
end
Go.OnServerEvent:Wait()
local Moved = { Frames.a, Frames.d, Frames.e, Frames.f, Frames.g, Frames.h, Frames.i, Frames["p back"], Frames["p back, a Frame"] }
for _, F in Moved do F.Parent = Away end
Frames.b.Parent = Other
Frames.g.CurrentCamera = Camera()
Frames.h.CurrentCamera = Camera()
task.wait(0.5)
Frames.h.CurrentCamera = nil
Step()
for _, F in Moved do F.Parent = Home end
Frames.b.Parent = Home
task.wait(0.5)
Step()
