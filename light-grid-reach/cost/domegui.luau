return function()
	local V = Vector3.new
	local function P(s, c, k) local p = Instance.new("Part") p.Anchored, p.Size, p.CFrame, p.Color = true, s, CFrame.new(c), k or Color3.fromRGB(160, 160, 160) p.Parent = workspace return p end
	local L = game:GetService("Lighting") L.ClockTime, L.GeographicLatitude, L.GlobalShadows = 14, 0, true
	P(V(100, 2, 100), V(0, -1, 0))
	for i = 1, 5 do P(V(6, 10, 6), V(-30 + i * 10, 5, i * 6 - 18)) end
	local top = P(V(20, 2, 20), V(0, 21, 0))
	local g = Instance.new("SurfaceGui") g.Face, g.LightInfluence = Enum.NormalId.Back, 1
	local f = Instance.new("Frame", g) f.Size = UDim2.fromScale(1, 1) g.Parent = top
	local d = Instance.new("Part") d.Shape, d.Anchored, d.CastShadow, d.Size, d.Color = Enum.PartType.Ball, true, false, V(2000, 2000, 2000), Color3.fromRGB(120, 170, 230) d.Parent = workspace
	return "ok"
end
