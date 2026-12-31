-- Four emitters, each on a part that goes right in every frame, with particles that stand still. In frame 20 three of them go to a
-- Folder, a Model or workspace, in frame 40 they go back under their part. In frame 60 all stops. The white marks are where the parts
-- are in frames 20 and 40.
local function Place(Frame) return (Frame - 30.5) / 5 end
local function Part(Position, Size, Transparency, Color)
	local New = Instance.new("Part")
	New.Anchored, New.CanCollide, New.Material = true, false, Enum.Material.Neon
	New.Position, New.Size, New.Transparency, New.Color = Position, Size, Transparency, Color
	New.Parent = workspace
	return New
end
local Black, White = Color3.new(), Color3.new(1, 1, 1)
Part(Vector3.new(0, 100, -2), Vector3.new(60, 30, 1), 0, Black)
local Away = { false, Instance.new("Folder"), Instance.new("Model"), workspace }
Away[2].Parent, Away[3].Parent = workspace, workspace
local Parts, Emitters = {}, {}
for Row = 1, 4 do
	local Y = 101.5 - Row * 1
	Parts[Row] = Part(Vector3.new(Place(0), Y, 0), Vector3.one * 0.05, 1, White)
	for _, Frame in { 20, 40 } do
		Part(Vector3.new(Place(Frame), Y - 0.25, -1), Vector3.new(0.03, 0.2, 0.03), 0, White)
	end
	local Emitter = Instance.new("ParticleEmitter")
	Emitter.Texture, Emitter.Size = "rbxasset://textures/whiteCircle.png", NumberSequence.new(0.12)
	Emitter.Rate, Emitter.Speed, Emitter.Lifetime = 60, NumberRange.new(0), NumberRange.new(5)
	Emitter.LightInfluence, Emitter.Enabled, Emitter.Parent = 0, false, Parts[Row]
	Emitters[Row] = Emitter
end
local Frame = -60
game:GetService("RunService").PreRender:Connect(function()
	local Camera = workspace.CurrentCamera
	Camera.CameraType, Camera.FieldOfView, Camera.CFrame = Enum.CameraType.Scriptable, 20, CFrame.new(0, 99, 14)
	Frame += 1
	if Frame < 1 or Frame > 60 then return end
	for Row, Emitter in Emitters do
		local Y = Parts[Row].Position.Y
		Parts[Row].Position = Vector3.new(Place(Frame), Y, 0)
		if Frame == 3 then Emitter.Enabled = true end
		if Frame == 20 and Away[Row] then Emitter.Parent = Away[Row] end
		if Frame == 40 then Emitter.Parent = Parts[Row] end
		if Frame == 60 then Emitter.TimeScale = 0 end
	end
end)
