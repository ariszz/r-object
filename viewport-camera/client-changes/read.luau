-- run by a plugin's thread on the client: the views at each step
local Storage = game:GetService("ReplicatedStorage")
local View = require(Storage.View)
local Out = {}
for Number, When in { "given", "the server's written", "the client's written" } do
	while workspace:GetAttribute("Done") ~= Number do task.wait() end
	table.insert(Out, When)
	for _, Line in View({ Storage.Views }) do table.insert(Out, "  " .. Line) end
	workspace:SetAttribute("Go", Number)
end
return table.concat(Out, "\n")
