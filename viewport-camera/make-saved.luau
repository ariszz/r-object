-- makes saved.rbxm in Studio's command bar: four ViewportFrames, saved by SerializationService as a file holds them; prints it in base64
local home = Instance.new("ScreenGui")
home.Name, home.ZIndexBehavior = "Saved", Enum.ZIndexBehavior.Sibling
local n = 0
local function Make(name, at, fov)
	local vf = Instance.new("ViewportFrame")
	vf.Name, vf.Size, vf.Position, vf.BackgroundColor3 = name, UDim2.fromOffset(200, 200), UDim2.fromOffset(20 + n * 210, 80), Color3.fromRGB(40, 80, 200)
	n += 1
	local p = Instance.new("Part")
	p.Anchored, p.Size, p.CFrame, p.Color, p.Material, p.Parent = true, Vector3.new(4, 4, 4), CFrame.new(at) * CFrame.Angles(0.4, 0.6, 0), Color3.fromRGB(255, 150, 40), Enum.Material.SmoothPlastic, vf
	if fov then
		local c = Instance.new("Camera")
		c.CFrame, c.FieldOfView, c.Parent = CFrame.new(0, 0, 12), fov, vf
		vf.CurrentCamera = c
	end
	vf.Parent = home
end
Make("fov 40", Vector3.zero, 40)
Make("fov 70", Vector3.zero, 70)
Make("fov 100", Vector3.zero, 100)
Make("no camera", Vector3.new(0, 0, -12))
task.wait(0.3)
print(buffer.tostring(game:GetService("EncodingService"):Base64Encode(game:GetService("SerializationService"):SerializeInstancesAsync({ home }))))
