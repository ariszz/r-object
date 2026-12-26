return function()
	local V = Vector3.new
	local L = game:GetService("Lighting") L.ClockTime, L.GeographicLatitude, L.GlobalShadows = 14, 0, true
	local r = Random.new(7)
	local function P(s, c) local p = Instance.new("Part") p.Anchored, p.Size, p.CFrame = true, s, CFrame.new(c) p.Parent = workspace end
	P(V(2000, 4, 2000), V(0, -2, 0))
	for i = 1, 20000 do local s = V(r:NextNumber(1, 14), r:NextNumber(1, 30), r:NextNumber(1, 14)) P(s, V(r:NextNumber(-900, 900), if i % 4 == 0 then r:NextNumber(20, 110) else s.Y / 2, r:NextNumber(-900, 900))) end
	local m = Instance.new("Part") m.Anchored, m.CastShadow, m.Size = true, false, V(4, 4, 4) m.Parent = workspace
	task.spawn(function() local t = 0 while true do t += task.wait() m.CFrame = CFrame.new(math.sin(t * 3) * 20, 40 - t * 10, 60) end end)
	return "ok"
end
