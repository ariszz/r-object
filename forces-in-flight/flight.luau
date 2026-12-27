-- What a ParticleEmitter's Rate, Acceleration, Drag and LockedToPart do to the particles already out. 12 cells a row, one Step a drawn frame:
-- most cells change something in step 15, and at step 30 everything stands still.
-- r-object: `r-object render flight.luau`. Studio: a ModuleScript that a LocalScript requires and calls with {} in a play test.
return function(Context)
	local V, CF, NS, NR = Vector3.new, CFrame.new, NumberSequence.new, NumberRange.new
	local SQUARE, DISC = "rbxasset://textures/SurfacesDefault.png", "rbxasset://textures/whiteCircle.png"
	local model = Instance.new("Model")
	model.Name, model.Parent = "Scene", workspace
	local steps, cell = {}, 0
	local function New(class, parent, ...)
		local new = Instance.new(class)
		for _, options in { ... } do for key, value in options do new[key] = value end end
		new.Parent = parent
		return new
	end
	local function Part(at, options)
		return New("Part", model, { Anchored = true, CanCollide = false, CastShadow = false, Size = V(0.05, 0.05, 0.05), Transparency = 1, Position = at }, options or {})
	end
	local function Next()
		cell += 1
		return V(((cell - 1) % 12 - 5.5) * 8, 120 - (cell - 1) // 12 * 8, 0)
	end
	local lighting = game:GetService("Lighting")
	lighting.Brightness, lighting.Ambient, lighting.OutdoorAmbient = 0, Color3.fromRGB(170, 170, 170), Color3.fromRGB(170, 170, 170)
	Part(V(0, 100, -12), { Size = V(220, 120, 1), Transparency = 0, Color = Color3.fromRGB(110, 110, 110), Material = Enum.Material.SmoothPlastic })
	local COMMON = { LightInfluence = 0, LightEmission = 0, Rate = 0, Lifetime = NR(5), SpreadAngle = Vector2.zero, Rotation = NR(0), RotSpeed = NR(0), Color = ColorSequence.new(Color3.fromRGB(255, 200, 80)) }

	-- Rate: the particles stand still and their part goes a quarter stud right in every step, so each step's lie in a place of their own
	local function Rate(options, changes)
		local at = Next()
		local part = Part(at)
		local emitter = New("ParticleEmitter", part, COMMON, { Texture = SQUARE, Speed = NR(0), Size = NS(0.1), Transparency = NS(0.6), Enabled = false }, options)
		table.insert(steps, function(n)
			part.Position = at + V((n - 15.5) / 4, 0, 0)
			if n == 3 and not changes[1] then emitter.Enabled = true end
			if changes[n] then changes[n](emitter) end
		end)
	end
	local function R(rate) return function(e) e.Rate = rate end end
	local function On(e) e.Enabled = true end
	local function Off(e) e.Enabled = false end
	local none = function() end
	-- row 1
	Rate({ Rate = 400 }, { [15] = R(0) })
	Rate({ Rate = 400 }, { [15] = Off })
	Rate({ Rate = 0 }, { [15] = R(400) })
	Rate({ Rate = 400 }, { none, [15] = On })
	Rate({ Rate = 60 }, { [15] = R(0), [20] = R(60) })
	Rate({ Rate = 48 }, { none, [14] = On, [15] = R(6) })
	Rate({ Rate = 48 }, { none, [13] = On, [15] = R(6) })
	Rate({ Rate = 48 }, { none, [14] = On, [15] = R(0), [20] = R(6) })
	Rate({ Rate = 0 }, { [8] = R(6) })
	Rate({ Rate = 6 }, { none, [8] = On })
	Rate({ Rate = 48 }, { none, [14] = On, [15] = Off, [16] = On })
	Rate({ Rate = 30 }, { [15] = R(90) })
	-- row 2
	Rate({ Rate = 90 }, { [15] = R(30) })
	Rate({ Rate = 400 }, { [15] = function(e) e.Rate = 0 e.Enabled = false end })
	Rate({ Rate = 48 }, { none, [14] = On, [15] = R(6), [16] = function(e) e:Clear() end })
	Rate({ Rate = 48 }, { none, [14] = On, [15] = R(6), [16] = function(e) e:Emit(1) end })
	Rate({ Rate = 10 }, setmetatable({}, { __index = function(_, n) return n > 1 and function(e) if n == 3 then e.Enabled = true end e.Rate = 4 * n end or nil end }))
	Rate({ Rate = 400 }, { [15] = function(e) e.Rate = 0 e:Clear() end })
	Rate({ Rate = 400 }, { [15] = function(e) e.Rate = 0 e:Emit(3) end })
	Rate({ Rate = 400 }, { [15] = function(e) e.Rate = 0 e.TimeScale = 0 end })
	Rate({ Rate = 48 }, { none, [14] = On, [15] = function(e) e.Rate = 6 e.TimeScale = 0.5 end })
	Rate({ Rate = 0 }, { [14] = R(48), [15] = R(6) })
	Rate({ Rate = 0 }, { [14] = R(48), [15] = R(0), [16] = R(48) })
	Rate({ Rate = 1000 }, { [15] = R(48) })

	-- one particle a cell, sent up in step 3
	local function One(options, change, first, turn)
		local at = CF(Next() + V(0, -3, 0)) * CFrame.Angles(0, 0, turn or 0)
		local part = Part(V(), { CFrame = at })
		local emitter = New("ParticleEmitter", part, COMMON, { Texture = DISC, Speed = NR(8), Size = NS(0.3), EmissionDirection = if turn then Enum.NormalId.Right else Enum.NormalId.Top }, options)
		table.insert(steps, function(n)
			if n == (first or 3) then emitter:Emit(1) end
			change(n, emitter, part, at)
		end)
	end
	local function At(n0, change) return function(n, ...) if n == n0 then change(...) end end end
	local X = V(30, 0, 0)
	-- row 3: Acceleration and Drag
	One({}, none)
	One({ Acceleration = X }, none)
	One({}, At(15, function(e) e.Acceleration = X end))
	One({ Acceleration = X }, At(15, function(e) e.Acceleration = V() end))
	One({}, function(n, e) if n == 15 then e.Acceleration = X * 10 elseif n == 16 then e.Acceleration = V() end end)
	One({ Drag = 6 }, none)
	One({}, At(15, function(e) e.Drag = 6 end))
	One({ Drag = 6 }, At(15, function(e) e.Drag = 0 end))
	One({}, function(n, e) if n == 15 then e.Drag = 60 elseif n == 16 then e.Drag = 0 end end)
	One({ Acceleration = X, Drag = 4 }, none)
	One({ Acceleration = X }, At(15, function(e) e.Drag = 4 end))
	One({ Drag = 4 }, At(15, function(e) e.Acceleration = X end))
	-- row 4: LockedToPart, the part going right all the while, or with a jump
	local function Go(change) return function(n, e, p, at) p.CFrame = CF((n - 3) / 10, 0, 0) * at if change then change(n, e, p, at) end end end
	local LOCK, FREE = function(e) e.LockedToPart = true end, function(e) e.LockedToPart = false end
	local JUMP = function(e, p, at) p.CFrame = CF(2, 0, 0) * at end
	local TURN = function(e, p, at) p.CFrame = at * CFrame.Angles(0, 0, math.pi / 2) end
	local function Both(a, b) return function(...) a(...) b(...) end end
	local function Then(n1, a, n2, b) return function(n, ...) if n == n1 then a(...) elseif n == n2 then b(...) end end end
	One({}, Go())
	One({ LockedToPart = true }, Go())
	One({}, Go(At(15, LOCK)))
	One({ LockedToPart = true }, Go(At(15, FREE)))
	One({}, At(15, Both(LOCK, JUMP)))
	One({}, At(15, Both(JUMP, LOCK)))
	One({ LockedToPart = true }, At(15, Both(FREE, JUMP)))
	One({ LockedToPart = true }, At(15, Both(JUMP, FREE)))
	One({}, Then(15, LOCK, 16, JUMP))
	One({ LockedToPart = true }, Then(15, FREE, 16, JUMP))
	One({}, Then(15, LOCK, 20, TURN))
	One({ LockedToPart = true }, Then(10, TURN, 15, FREE))
	-- row 5: with Acceleration or Drag as well; the first three on a part that is turned a quarter
	local Q = math.pi / 2
	One({ LockedToPart = true, Acceleration = X, Speed = NR(2) }, none, nil, Q)
	One({ Acceleration = X, Speed = NR(2) }, At(15, LOCK), nil, Q)
	One({ LockedToPart = true, Acceleration = X, Speed = NR(2) }, At(15, FREE), nil, Q)
	One({ LockedToPart = true, Acceleration = X, Speed = NR(4) }, At(15, TURN))
	One({ Acceleration = X, Speed = NR(4) }, Then(15, LOCK, 20, TURN))
	One({ LockedToPart = true, Drag = 4 }, Go(At(15, FREE)))
	One({ Drag = 4 }, Then(10, TURN, 15, LOCK))
	One({}, Go(Then(15, LOCK, 16, FREE)))
	One({ TimeScale = 0.5 }, At(15, function(e) e.Acceleration = X * 3 end))
	One({}, function(n, e) if n == 12 then e.TimeScale = 0 elseif n == 13 then e.Acceleration = X elseif n == 17 then e.Acceleration = V() elseif n == 20 then e.TimeScale = 1 end end)
	One({}, Go(function(n, e) if n == 12 then e.TimeScale = 0 elseif n == 13 then e.LockedToPart = true elseif n == 17 then e.LockedToPart = false elseif n == 20 then e.TimeScale = 1 end end))
	One({}, Go(function(n, e) if n == 10 then e.LockedToPart = true elseif n == 20 then e.LockedToPart = false end end))
	-- row 6: sent out in the very step of the change, and changes in every step
	One({}, At(15, function(e) e.Acceleration = X * 3 end), 15)
	One({}, At(15, function(e) e.Drag = 6 end), 15)
	One({}, At(15, Both(LOCK, JUMP)), 15)
	One({ LockedToPart = true }, At(15, Both(FREE, JUMP)), 15)
	One({}, function(n, e) e.Acceleration = V(2 * n, 0, 0) end)
	One({}, function(n, e) e.Drag = 0.3 * n end)
	One({ LockedToPart = true }, Go(function(n, e) e.LockedToPart = n % 4 < 2 end))
	One({ Acceleration = X * 3, Drag = 4 }, function(n, e) e.Acceleration = if n % 4 < 2 then X * 3 else V() end)

	local camera, view = workspace.CurrentCamera, CFrame.lookAt(V(0, 100, 130), V(0, 100, 0))
	local wait, hold, n = Context.Wait or 1, Context.Hold or 30, 0
	local out = { done = false, times = {} }
	for _, step in steps do step(1) end
	game:GetService("RunService").RenderStepped:Connect(function(dt)
		camera.CameraType, camera.FieldOfView, camera.CFrame = Enum.CameraType.Scriptable, 21.5, view
		n += 1
		local at = n - wait
		if at < 1 or at > hold then return end
		table.insert(out.times, dt)
		if at > 1 then for _, step in steps do step(at) end end
		if at == hold then
			for _, effect in model:GetDescendants() do if effect:IsA("ParticleEmitter") then effect.TimeScale = 0 end end
			out.done = true
		end
	end)
	return out
end
