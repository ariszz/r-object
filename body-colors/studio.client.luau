-- A LocalScript for a play test: the scene (scene.luau, a ModuleScript named Scene beside this script), its camera, and no interface
local StarterGui, RunService = game:GetService("StarterGui"), game:GetService("RunService")
require(script.Parent.Scene)()
StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.All, false)
RunService:BindToRenderStep("SceneCamera", 3000, function()
	local Camera = workspace.CurrentCamera
	Camera.CameraType, Camera.FieldOfView = Enum.CameraType.Scriptable, 24
	Camera.CFrame = CFrame.lookAt(Vector3.new(0, 506, 30), Vector3.new(0, 502.6, 0))
end)
