-- Two FieldOfViews that read the same number: what a frame takes of each, and how often the camera's Changed fires (run on a play test's client)
local View = require(game:GetService("ReplicatedStorage").View)
local Test = Instance.new("Folder")
for Name, Angles in { ["40.4"] = { 40.4 }, ["40.40000534057617"] = { 40.40000534057617 }, ["both, one after the other"] = { 40.4, 40.40000534057617 } } do
	local Frame, Camera, Fired = Instance.new("ViewportFrame"), Instance.new("Camera"), 0
	Frame.Name, Frame.CurrentCamera = Name, Camera
	Camera.Changed:Connect(function()
		Fired += 1
	end)
	for _, Angle in Angles do
		Camera.FieldOfView = Angle
	end
	Frame.Parent = Test
	task.wait(0.1)
	print(`{Name}: reads {Camera.FieldOfView}, Changed {Fired} times`)
end
for _, Line in View({ Test }) do
	print(Line)
end
