-- require(ReplicatedStorage.Motion.Run)(name, hold): builds the scene, one Step a rendered frame, then keeps frame `hold`
return function(name, hold)
	for _, g in game:GetService("Players").LocalPlayer.PlayerGui:GetChildren() do if g.Name == "Stamp" then g:Destroy() end end
	for _, n in { "Baseplate", "SpawnLocation" } do local c = workspace:FindFirstChild(n) if c then c:Destroy() end end
	local L = game:GetService("Lighting")
	pcall(function() settings().Rendering.EditQualityLevel = Enum.QualityLevel.Level21 end)
	pcall(function() settings().Rendering.QualityLevel = Enum.QualityLevel.Level21 end)
	local RS = game:GetService("RunService")
	pcall(function() RS:UnbindFromRenderStep("Hold") end)
	if _G.MotionStop then _G.MotionStop() end
	local folder = workspace:FindFirstChild("Scene") if folder then folder:Destroy() end
	task.wait(0.5)
	local cam = workspace.CurrentCamera
	for _, c in cam:GetChildren() do c:Destroy() end
	cam.CameraType = Enum.CameraType.Scriptable
	local out = require(script.Parent[name]:Clone())({ Hold = hold })
	RS:BindToRenderStep("Hold", Enum.RenderPriority.Last.Value, function()
		cam.CameraType, cam.CFrame, cam.FieldOfView = Enum.CameraType.Scriptable, out.at or cam.CFrame, out.fov or cam.FieldOfView
	end)
	while not out.done do task.wait() end
	task.wait(0.4)
	return string.format("%s %d: %.4f s in %d frames, longest %.4f, %s", name, hold, out.elapsed, #out.frames, out.longest, tostring(cam.ViewportSize))
end
