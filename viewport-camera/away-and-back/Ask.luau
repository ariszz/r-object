-- The view each frame keeps, as SerializationService writes it (read.luau, a plugin's thread, does the reading): name -> text
local Asked = Instance.new("Folder")
Asked.Name, Asked.Parent = "Asked", game:GetService("ReplicatedStorage")
local Ask = {}
function Ask.views(Frames)
	Asked:ClearAllChildren()
	for _, Frame in Frames do
		local Value = Instance.new("ObjectValue")
		Value.Value, Value.Parent = Frame, Asked
	end
	Asked:SetAttribute("Views", nil)
	Asked:SetAttribute("Ask", true)
	while not Asked:GetAttribute("Views") do task.wait() end
	local Read = {}
	for _, Line in string.split(Asked:GetAttribute("Views"), "\n") do
		local Name, Text = string.match(Line, "^(.-): (.*)$")
		Read[Name] = Text
	end
	return Read
end
function Ask.over() Asked:SetAttribute("Over", true) end
return Ask
