<details><summary><code>cull.luau</code>, for the command bar of an empty baseplate</summary>

```lua
-- What a low graphics quality level leaves out: four rows of 16 black squares before the sky.
-- Studio: run it in the command bar of an empty baseplate, after settings().Rendering.EditQualityLevel = Enum.QualityLevel.Level08
-- r-object: put it between `return function(Context)` and `end`.
local LEVEL = 8
local EYE, FIELD = Vector3.new(0, 1000, 0), 70
local T = math.tan(math.rad(FIELD / 2))
local LIMIT = (24 - LEVEL) * 7 / 3
local ROWS = {
	-- 1: by distance in studs, each square as large on the screen as the others
	{ far = { 200, 280, 310, 400, 500, 580, 620, 800, 1000, 1200, 1400, 1580, 1620, 1800, 2200, 3000 }, apart = 0.045 },
	-- 2: by size, 150 studs deep: the square's diagonal * 3780 / (its depth * tan(FIELD / 2))
	{ size = { 12, 16, 19, 21, 24, 28, 32, 34, 36, 37, 38, 40, 44, 48, 54, 60 }, apart = 0.045 },
	-- 3 and 4: one size, 3 % over and 3 % under Studio's limit, 150 studs deep, from 40 degrees left to 40 degrees right
	{ size = table.create(16, LIMIT * 1.03), apart = math.tan(math.rad(40)) / 7.5 },
	{ size = table.create(16, LIMIT * 0.97), apart = math.tan(math.rad(40)) / 7.5 },
}
for _, name in { "Baseplate", "SpawnLocation" } do
	local part = workspace:FindFirstChild(name)
	if part then part:Destroy() end
end
local Lighting = game:GetService("Lighting")
for _, effect in Lighting:GetChildren() do
	if not effect:IsA("Sky") then effect:Destroy() end
end
Lighting.ClockTime, Lighting.GlobalShadows, Lighting.EnvironmentSpecularScale, Lighting.FogEnd = 14, false, 0, 1e9
for r, row in ROWS do
	for c = 1, 16 do
		local x, y = (c - 8.5) * row.apart, (2.5 - r) * 0.08
		local depth, side
		if row.far then
			-- (the nearest point of the square is this far from the camera)
			local half = 0.01
			depth = row.far[c] / math.sqrt(1 + math.max(math.abs(x) - half, 0) ^ 2 + math.max(math.abs(y) - half, 0) ^ 2)
			side = 2 * half * depth
		else
			depth = 150
			side = row.size[c] * depth * T / 3780 / math.sqrt(2)
		end
		local part = Instance.new("Part")
		part.Anchored, part.CastShadow, part.Color, part.Material = true, false, Color3.new(), Enum.Material.SmoothPlastic
		part.Size, part.Position = Vector3.new(side, side, 0.001), EYE + Vector3.new(x, y, -1) * depth
		part.Parent = workspace
	end
end
local camera = workspace.CurrentCamera
camera.CameraType, camera.FieldOfView, camera.CFrame = Enum.CameraType.Scriptable, FIELD, CFrame.new(EYE)
```

</details>