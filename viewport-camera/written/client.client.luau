-- The client gives each frame a camera of its own at (1, 2, 3) and 60 degrees; the server writes its camera, then the client its own
local Storage = game:GetService("ReplicatedStorage")
local Ask = require(Storage:WaitForChild("Ask"))
local Home, Go = Storage:WaitForChild("Views"), Storage:WaitForChild("Go")
while #Home:GetChildren() < 7 do task.wait() end
print("client script:") printidentity()
local Frames, Own, Fired = Home:GetChildren(), {}, {}
table.sort(Frames, function(A, B) return A.Name < B.Name end)
local function Watch(Instance, What)
	Fired[Instance] = {}
	Instance.Changed:Connect(function(Property) table.insert(Fired[Instance], `{What}.{Property}`) end)
end
local function Taken(Instance)
	local Text = table.concat(Fired[Instance], ", ")
	table.clear(Fired[Instance])
	return if Text == "" then "none" else Text
end
local function Report(When)
	task.wait(0.2)
	local Views = Ask.views(Frames)
	print(`{When}:`)
	for _, F in Frames do
		print(`  {F.Name}: CurrentCamera {if F.CurrentCamera then F.CurrentCamera.Name else "nil"}, view {Views[F.Name]}; Changed: {Taken(F)}; {if Own[F] then Taken(Own[F]) else "none"}`)
	end
end
for _, F in Frames do Watch(F, "Frame") end
Report("arrived, the server's camera (0, 0, 12), 40 degrees")
for _, F in Frames do
	local C = Instance.new("Camera") C.Name, C.CFrame, C.FieldOfView = "client's", CFrame.new(1, 2, 3), 60
	Own[F] = C
	Watch(C, "Camera")
	F.CurrentCamera = C
end
Report("the client's own camera given, (1, 2, 3), 60 degrees")
Go:FireServer()
Go.OnClientEvent:Wait()
Report("the server's camera written")
for Number, F in Frames do
	local C = Own[F]
	local What = ({ "FieldOfView = 30", "CFrame = (9, 9, 9)", "Focus = (0, 0, 1)", "FieldOfView = 60 again", "FieldOfView = 30", "CFrame = (9, 9, 9)", "nothing" })[Number]
	if string.find(What, "= 30") then C.FieldOfView = 30 elseif string.find(What, "^CFrame") then C.CFrame = CFrame.new(9, 9, 9) elseif string.find(What, "^Focus") then C.Focus = CFrame.new(0, 0, 1) elseif string.find(What, "again") then C.FieldOfView = 60 end
	print(`the client writes {F.Name}'s own camera: {What}`)
end
Report("the client's own camera written")
print("two close angles, written one after the other to a camera of the client's:")
local F, C = Instance.new("ViewportFrame"), Instance.new("Camera")
F.Name, F.CurrentCamera = "close angles", C
Watch(F, "Frame") Watch(C, "Camera")
for _, Angle in { 40.4, 40.40000534057617, 40.40000534057617 } do
	C.FieldOfView = Angle
	task.wait(0.2)
	print(`  FieldOfView = {Angle}: reads {C.FieldOfView}, view {Ask.views({ F })["close angles"]}; Changed: {Taken(F)}; {Taken(C)}`)
end
Ask.over()
