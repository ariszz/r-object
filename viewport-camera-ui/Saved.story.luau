return function(target)
	local ui = game:GetService("ReplicatedStorage").Saved:Clone()
	for _, frame in ui:GetChildren() do
		frame.Parent = target
	end
	return function() end
end
