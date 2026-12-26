return function()
	local V = Vector3.new
	local function P(s, c, k) local p = Instance.new("Part") p.Anchored, p.Size, p.CFrame, p.Color = true, s, CFrame.new(c), k or Color3.fromRGB(160, 160, 160) p.Parent = workspace return p end
	local L = game:GetService("Lighting") L.ClockTime, L.GeographicLatitude, L.GlobalShadows = 14, 0, true
	P(V(100, 2, 100), V(0, -1, 0))
	for i = 1, 5 do P(V(6, 10, 6), V(-30 + i * 10, 5, i * 6 - 18)) end
	local top = P(V(60, 2, 60), V(0, 110, 0))
	local falling = P(V(8, 1, 8), V(0, 100, 0)) falling.CastShadow = false
	task.spawn(function() local y = 100 while true do task.wait() y -= 40 if y < -100 then y = 100 end falling.CFrame = CFrame.new(0, y, 0) end end)
	return "ok"
end
