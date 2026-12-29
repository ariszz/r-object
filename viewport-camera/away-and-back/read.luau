-- Run by a plugin's thread on the play test's client (a script may not call SerializeInstancesAsync): hands the client's script
-- the views it asks for, which it prints
local View = require(game:GetService("ReplicatedStorage").View)
local Asked = game:GetService("ReplicatedStorage"):WaitForChild("Asked")
while not Asked:GetAttribute("Over") do
	local Frames = {}
	for _, Value in Asked:GetChildren() do table.insert(Frames, Value.Value) end
	if Asked:GetAttribute("Ask") and #Frames > 0 then
		Asked:SetAttribute("Ask", nil)
		Asked:SetAttribute("Views", table.concat(View(Frames), "\n"))
	end
	task.wait()
end
return "over"
