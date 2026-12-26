-- Body parts painted after their BodyColors wrote them. Left to right:
-- 1 a rig from a description, 2 the same with its parts' Color written, 3 a clone of 1 with its parts' Color written before it is
-- placed, 4 as 3, in Neon at Transparency 0.5
return function()
	local Players, Lighting = game:GetService("Players"), game:GetService("Lighting")
	local PAINT, FLOOR = Color3.fromRGB(40, 60, 110), 500
	for _, Effect in Lighting:GetChildren() do Effect:Destroy() end
	Lighting.ClockTime, Lighting.GeographicLatitude, Lighting.Brightness, Lighting.GlobalShadows, Lighting.ShadowSoftness = 13, -50, 3, true, 0.2
	Lighting.Ambient, Lighting.OutdoorAmbient = Color3.fromRGB(70, 70, 70), Color3.fromRGB(70, 70, 70)
	Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale, Lighting.ExposureCompensation = 1, 1, 0
	Lighting.ColorShift_Top, Lighting.ColorShift_Bottom = Color3.new(), Color3.new()

	local Scene = Instance.new("Folder")
	Scene.Name, Scene.Parent = "BodyColorsScene", workspace
	local function Block(Name, Size, Position, Grey)
		local Part = Instance.new("Part")
		Part.Name, Part.Anchored, Part.Material, Part.Color, Part.Size, Part.Position = Name, true, Enum.Material.SmoothPlastic, Color3.fromRGB(Grey, Grey, Grey), Size, Position
		Part.TopSurface, Part.BottomSurface, Part.Parent = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth, Scene
	end
	Block("Floor", Vector3.new(120, 1, 60), Vector3.new(0, FLOOR - 0.5, 0), 120)
	Block("Wall", Vector3.new(120, 60, 1), Vector3.new(0, FLOOR + 30, -12), 150)

	local function Limbs(Rig, Write)
		for _, Part in Rig:GetChildren() do
			if Part:IsA("BasePart") and Part.Name ~= "HumanoidRootPart" then Write(Part) end
		end
	end
	local function Rig(X)
		local Description = Instance.new("HumanoidDescription")
		Description.HeadColor, Description.TorsoColor = Color3.fromRGB(235, 185, 145), Color3.fromRGB(15, 105, 170)
		Description.LeftArmColor, Description.RightArmColor = Color3.fromRGB(235, 185, 145), Color3.fromRGB(205, 140, 105)
		Description.LeftLegColor, Description.RightLegColor = Color3.fromRGB(75, 150, 75), Color3.fromRGB(90, 60, 45)
		local Model = Players:CreateHumanoidModelFromDescription(Description, Enum.HumanoidRigType.R15)
		local Animate = Model:FindFirstChild("Animate")
		if Animate then Animate:Destroy() end
		-- (a plain head, which needs no asset)
		local Old, Head, Shape = Model.Head, Instance.new("Part"), Instance.new("SpecialMesh")
		Head.Name, Head.Size, Head.CFrame, Head.Color, Head.Anchored = "Head", Vector3.new(1.2, 1.2, 1.2), Old.CFrame, Old.Color, true
		Head.TopSurface, Head.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
		Shape.MeshType, Shape.Parent = Enum.MeshType.Head, Head
		Old:Destroy()
		Head.Parent = Model
		local Humanoid = Model:FindFirstChildOfClass("Humanoid")
		Humanoid.AutomaticScalingEnabled, Humanoid.RequiresNeck, Humanoid.EvaluateStateMachine = false, false, false
		Humanoid.DisplayDistanceType, Humanoid.HealthDisplayType = Enum.HumanoidDisplayDistanceType.None, Enum.HumanoidHealthDisplayType.AlwaysOff
		Model.HumanoidRootPart.Anchored = true
		Model:PivotTo(CFrame.new(X, FLOOR + Humanoid.HipHeight + Model.HumanoidRootPart.Size.Y / 2, 0) * CFrame.Angles(0, math.rad(200), 0))
		Model.Parent = Scene
		return Model
	end

	local First = Rig(-7.5)
	Limbs(Rig(-2.5), function(Part) Part.Color = PAINT end)
	for Index = 1, 2 do
		local Clone = First:Clone()
		Limbs(Clone, function(Part)
			Part.Color = PAINT
			if Index == 2 then Part.Material, Part.Transparency = Enum.Material.Neon, 0.5 end
		end)
		Clone:PivotTo(First:GetPivot() + Vector3.new(5 + Index * 5, 0, 0))
		Clone.Parent = Scene
	end
end
