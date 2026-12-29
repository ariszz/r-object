local Storage, Away = game:GetService("ReplicatedStorage"), game:GetService("ServerStorage")
local V = CFrame.new
local Home = Instance.new("Folder")
Home.Name = "Views"
local Frames, Cameras = {}, {}
local function Camera(Place, Fov)
	local C = Instance.new("Camera") C.CFrame, C.FieldOfView, C.Parent = Place, Fov, Storage
	return C
end
for _, Name in { "a cframe", "b fov", "c other, same fov", "d other, same place", "e other, same view", "f client after", "g same write", "h nil", "i left", "j back", "k back, unmoved", "l both" } do
	local F = Instance.new("ViewportFrame") F.Name = Name
	local C = Camera(V(0, 0, 12), 40)
	F.CurrentCamera = C F.Parent = Home
	Frames[Name], Cameras[Name] = F, C
end
Home.Parent = Storage
local Go = Instance.new("RemoteEvent") Go.Name = "Go" Go.Parent = Storage
Go.OnServerEvent:Wait()
task.wait(1)
Cameras["a cframe"].CFrame = V(6, 8, 16)
Cameras["b fov"].FieldOfView = 50
Frames["c other, same fov"].CurrentCamera = Camera(V(6, 8, 16), 40)
Frames["d other, same place"].CurrentCamera = Camera(V(0, 0, 12), 50)
Frames["e other, same view"].CurrentCamera = Camera(V(0, 0, 12), 40)
Cameras["f client after"].CFrame = V(6, 8, 16)
Cameras["g same write"].CFrame = V(0, 0, 12)
Frames["h nil"].CurrentCamera = nil
Cameras["l both"].CFrame, Cameras["l both"].FieldOfView = V(6, 8, 16), 50
for _, Name in { "j back", "k back, unmoved" } do Frames[Name].Parent = Away end
task.wait(1)
Cameras["j back"].CFrame = V(6, 8, 16)
task.wait(1)
for _, Name in { "j back", "k back, unmoved" } do Frames[Name].Parent = Home end
task.wait(1)
Go:FireAllClients()
