-- make.luau: characters.rbxm (four R6 rigs, their limbs painted, by where the BodyColors is among the children) and scene.rbxm (the same with a floor and a wall, for r-object)
local fs, roblox = require("@lune/fs"), require("@lune/roblox")
local Instance, Vector3, CFrame, Color3, Enum = roblox.Instance, roblox.Vector3, roblox.CFrame, roblox.Color3, roblox.Enum
local PAINT = Color3.fromRGB(40, 60, 110)
local LIMBS = { { "Head", 2, 1, 1, 0, 4.5 }, { "Torso", 2, 2, 1, 0, 3 }, { "Left Arm", 1, 2, 1, -1.5, 3 }, { "Right Arm", 1, 2, 1, 1.5, 3 }, { "Left Leg", 1, 2, 1, -0.5, 1 }, { "Right Leg", 1, 2, 1, 0.5, 1 } }
local function Block(Name, Size, At, Color, Parent)
	local P = Instance.new("Part")
	P.Name, P.Anchored, P.Material, P.Color, P.Size, P.CFrame = Name, true, Enum.Material.SmoothPlastic, Color, Size, At
	P.TopSurface, P.BottomSurface = Enum.SurfaceType.Smooth, Enum.SurfaceType.Smooth
	P.Parent = Parent
	return P
end
local function Rig(Name, X, Order)
	local M, At, Limb = Instance.new("Model"), CFrame.new(X, 500, 0) * CFrame.Angles(0, math.rad(200), 0), 0
	M.Name = Name
	for _, What in Order do
		if What == "humanoid" then
			local H = Instance.new("Humanoid")
			H.RigType, H.DisplayDistanceType, H.HealthDisplayType = Enum.HumanoidRigType.R6, Enum.HumanoidDisplayDistanceType.None, Enum.HumanoidHealthDisplayType.AlwaysOff
			H.Parent = M
		elseif What == "colours" then
			local B = Instance.new("BodyColors")
			B.HeadColor3, B.TorsoColor3 = Color3.fromRGB(235, 185, 145), Color3.fromRGB(15, 105, 170)
			B.LeftArmColor3, B.RightArmColor3 = Color3.fromRGB(235, 185, 145), Color3.fromRGB(205, 140, 105)
			B.LeftLegColor3, B.RightLegColor3 = Color3.fromRGB(75, 150, 75), Color3.fromRGB(90, 60, 45)
			B.Parent = M
		else
			for _ = 1, What do
				Limb += 1
				local L = LIMBS[Limb]
				local P = Block(L[1], Vector3.new(L[2], L[3], L[4]), At * CFrame.new(L[5], L[6], 0), PAINT, M)
				if L[1] == "Head" then local S = Instance.new("SpecialMesh") S.Scale, S.Parent = Vector3.new(1.25, 1.25, 1.25), P end
			end
		end
	end
	return M
end
local function Rigs() return {
	Rig("BodyColors last", -7.5, { 6, "humanoid", "colours" }), Rig("BodyColors after three limbs", -2.5, { "humanoid", 3, "colours", 3 }),
	Rig("BodyColors before the limbs", 2.5, { "humanoid", "colours", 6 }), Rig("BodyColors before the Humanoid", 7.5, { 6, "colours", "humanoid" }) } end
fs.writeFile("characters.rbxm", roblox.serializeModel(Rigs()))
local All = Rigs()
table.insert(All, Block("Floor", Vector3.new(120, 1, 60), CFrame.new(0, 499.5, 0), Color3.fromRGB(120, 120, 120)))
table.insert(All, Block("Wall", Vector3.new(120, 60, 1), CFrame.new(0, 530, -12), Color3.fromRGB(150, 150, 150)))
fs.writeFile("scene.rbxm", roblox.serializeModel(All))
