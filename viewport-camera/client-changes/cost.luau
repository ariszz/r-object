-- What a write to a camera takes by how many ViewportFrames look through it, in microseconds: the middle one of nine runs, each write another value
return function()
	local Out = {}
	for _, Count in { 0, 1, 10, 100, 1000, 10000 } do
		local Camera, Frames = Instance.new("Camera"), table.create(Count)
		for Index = 1, Count do
			local F = Instance.new("ViewportFrame")
			F.CurrentCamera = Camera
			Frames[Index] = F
		end
		task.wait(0.2)
		local Writes = math.max(3, math.min(2000, 200000 // (Count + 1)))
		local Values, Angles = {}, {}
		for Index = 1, Writes do Values[Index], Angles[Index] = CFrame.new(Index, 0, 0), 20 + Index % 60 end
		local function Middle(Run)
			local Times = {}
			for _ = 1, 9 do
				local Start = os.clock()
				Run()
				table.insert(Times, (os.clock() - Start) / Writes * 1e6)
				task.wait()
			end
			table.sort(Times)
			return Times[5]
		end
		local Place = Middle(function() for Index = 1, Writes do Camera.CFrame = Values[Index] end end)
		local Angle = Middle(function() for Index = 1, Writes do Camera.FieldOfView = Angles[Index] end end)
		local Focus = Middle(function() for Index = 1, Writes do Camera.Focus = Values[Index] end end)
		table.insert(Out, string.format("%5d frames: CFrame %.3f, FieldOfView %.3f, Focus %.3f", Count, Place, Angle, Focus))
		for _, F in Frames do F:Destroy() end
	end
	return table.concat(Out, "\n")
end
