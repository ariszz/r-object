-- What a ParticleEmitter does with a Rate, a Clear() and a while away from its part. One step a drawn frame; at step Hold everything stands still.
-- r-object: `r-object render live.luau --context '{"Scene":"away","Hold":60}'`. Studio: a ModuleScript required on a play test's client.
-- Scene "away": 12 by 6 cells, one case each. Scene "held": more of what one does in a Folder. Scenes "rate" and "clear": a row an emitter, its part a place further right in every step,
-- and the particles stand still, so each step's lie in a place of their own.
return function(Context)
	local V, CF, NS, NR = Vector3.new, CFrame.new, NumberSequence.new, NumberRange.new
	local SQUARE, DISC = "rbxasset://textures/SurfacesDefault.png", "rbxasset://textures/whiteCircle.png"
	local scene, hold = Context.Scene or "away", Context.Hold or 60
	local RunService = game:GetService("RunService")
	local model = Instance.new("Model")
	model.Name, model.Parent = "Scene", workspace
	local emitters = {}
	local steps, n = {}, 0
	local function New(class, parent, ...)
		local new = Instance.new(class)
		for _, options in { ... } do for key, value in options do new[key] = value end end
		new.Parent = parent
		if class == "ParticleEmitter" then table.insert(emitters, new) end
		return new
	end
	local function Part(at, options)
		return New("Part", model, { Anchored = true, CanCollide = false, CastShadow = false, Size = V(0.05, 0.05, 0.05), Transparency = 1, Position = at }, options or {})
	end
	local lighting = game:GetService("Lighting")
	lighting.Brightness, lighting.Ambient, lighting.OutdoorAmbient = 0, Color3.fromRGB(170, 170, 170), Color3.fromRGB(170, 170, 170)
	Part(V(0, 100, -12), { Size = V(400, 120, 1), Transparency = 0, Color = Color3.fromRGB(60, 60, 60), Material = Enum.Material.SmoothPlastic })
	local COMMON = { LightInfluence = 0, LightEmission = 0, Rate = 0, Lifetime = NR(if scene == "clear" then 3 else 5), SpreadAngle = Vector2.zero, Rotation = NR(0), RotSpeed = NR(0), Color = ColorSequence.new(Color3.fromRGB(255, 200, 80)) }

	if scene == "away" then
		local bin, other = New("Folder", model, { Name = "Bin" }), New("Model", model, { Name = "Other" })
		local store = New("Folder", game:GetService("ReplicatedStorage"), { Name = "Store" })
		-- where it is meanwhile: what of the emitter's line is moved, and where to
		local AWAY = {
			function() end,
			function(e) e.Parent = bin end,
			function(e) e.Parent = other end,
			function(e) e.Parent = workspace end,
			function(e) e.Parent = nil end,
			function(e) e.Parent = store end,
			function(e, p) e.Parent = p.Other end,
			function(e, p) e.Parent = p.Tip end,
			function(e, p) p.Parent = bin end,
			function(e, p) e.Parent = p.Inner end,
			function(e, p) p.Parent = nil end,
			function(e, p) p.Parent = store end,
		}
		-- row 1: away in steps 20 to 39; 2: away from 20 on; 3: for one step; 4: within one step; 5: as 1, by a Rate on a part that moves; 6: as 1, with an Emit while away
		local FROM, BACK = { 20, 20, 20, 20, 20, 20 }, { 40, 1e9, 21, 20, 40, 40 }
		for r = 1, 6 do
			for c, away in AWAY do
				local at = V((c - 6.5) * 8, 120 - (r - 1) * 8 - (if r == 5 then 0 else 3), 0)
				local part = Part(at)
				New("Attachment", part, { Name = "Tip" })
				New("Folder", part, { Name = "Inner" })
				New("Part", part, { Name = "Other", Anchored = true, CanCollide = false, CastShadow = false, Size = V(0.05, 0.05, 0.05), Transparency = 1, Position = at })
				local emitter = New("ParticleEmitter", part, COMMON, if r == 5 then { Texture = SQUARE, Speed = NR(0), Size = NS(0.1), Transparency = NS(0.5), Enabled = false } else { Texture = DISC, Speed = NR(4), Size = NS(0.4) })
				table.insert(steps, function(k)
					if r == 5 then
						part.Position = at + V((k - 30.5) / 9, 0, 0)
						if k == 3 then emitter.Rate, emitter.Enabled = 60, true end
					elseif k == 3 then
						emitter:Emit(1)
					end
					if k == FROM[r] then away(emitter, part) end
					if r == 6 and k == 30 then emitter:Emit(1) end
					if k == BACK[r] then part.Parent, emitter.Parent = model, part end
				end)
			end
		end
	elseif scene == "held" then
		-- the first line: one particle each from step 3, its part going right; the emitter is in a Folder in steps 20 to 39 (but the first's)
		local bin = New("Folder", model, { Name = "Bin" })
		local CASES = {
			{ locked = true, stays = true },
			{ locked = true },
			{},
			{ locked = true, other = true },
			{ [30] = function(e) e:Clear() end },
			{ [20] = function(e) e:Emit(1) end },
			{ [40] = function(e) e:Emit(1) end },
			{ after = function(e) e:Emit(1) end },
			{ [25] = function(e) e.TimeScale = 0 end, [35] = function(e) e.TimeScale = 1 end },
			{ [30] = function(e) e.Acceleration = V(0, -20, 0) end },
			{ locked = true, other = true, [25] = function(_, p) p:Destroy() end },
			{ stays = true, [30] = function(e) e.Acceleration = V(0, -20, 0) end },
		}
		for c, case in CASES do
			local at = V((c - 6.5) * 8 - 2, 112, 0)
			local part = Part(at)
			local other = Part(at + V(0, 3, 0))
			local emitter = New("ParticleEmitter", part, COMMON, { Texture = DISC, Speed = NR(4), Size = NS(0.4), LockedToPart = case.locked or false })
			table.insert(steps, function(k)
				if part.Parent then part.Position = at + V(k / 15, 0, 0) end
				if k == 3 then emitter:Emit(1) end
				if case[k] then case[k](emitter, part) end
				if k == 20 and not case.stays then emitter.Parent = bin end
				if k == 40 and not case.stays then
					emitter.Parent = if case.other then other else part
					if case.after then case.after(emitter) end
				end
			end)
		end
		-- the rows: a Rate from step 4, each step's particles in a place of their own
		local ROWS = {
			function() end,
			function(k, e) if k == 20 then e.Parent = bin elseif k == 40 then e.Parent = e.Home.Value end end,
			function(k, e) if k == 20 then e.Enabled = false elseif k == 40 then e.Enabled = true end end,
			function(k, e) if k == 3 then e.Enabled = false elseif k == 40 then e.Enabled = true end end,
			function(k, e) if k == 20 then e.Parent = nil elseif k == 40 then e.Parent = e.Home.Value end end,
			function(k, e) if k == 20 then e.Parent = bin elseif k == 21 then e.Parent = e.Home.Value end end,
			function(k, e) if k == 20 then e.Parent = bin e.Parent = e.Home.Value end end,
			function(k, e) if k == 20 then e.Parent = bin elseif k == 25 then e.Enabled = false elseif k == 30 then e.Enabled = true elseif k == 40 then e.Parent = e.Home.Value end end,
		}
		for i, rate in { 7, 20, 45 } do
			for j, act in ROWS do
				local y = 106 - ((i - 1) * #ROWS + j - 1) * 1.05
				local part = Part(V(0, y, 0))
				local emitter = New("ParticleEmitter", part, COMMON, { Texture = SQUARE, Speed = NR(0), Size = NS(0.4), Transparency = NS(0.5), Rate = rate, Enabled = false })
				New("ObjectValue", emitter, { Name = "Home", Value = part })
				table.insert(steps, function(k)
					part.Position = V((k - 45.5) * 1.05, y, 0)
					if k == 4 and j ~= 4 then emitter.Enabled = true end
					act(k, emitter)
				end)
			end
		end
	else
		local ROWS, PLACE = 44, 0.42
		local function Row(row, rate, act)
			local y = 100 + ((ROWS + 1) / 2 - row) * 1.05
			local part = Part(V(0, y, 0))
			local emitter = New("ParticleEmitter", part, COMMON, { Texture = SQUARE, Speed = NR(0), Size = NS(0.17), Transparency = NS(0.5), Rate = rate, Enabled = false })
			table.insert(steps, function(k)
				part.Position = V((k - 120.5) * PLACE, y, 0)
				act(k, emitter)
			end)
		end
		if scene == "rate" then
			for i, rate in { 2, 3, 4, 5, 6, 7, 8, 10, 12, 15, 18, 20, 24, 30, 36, 40, 45, 48, 50, 60, 75, 90 } do
				for j = 0, 1 do Row(2 * i - 1 + j, rate, function(k, e) if k == 4 + 7 * j then e.Enabled = true end end) end
			end
		else
			-- where in the frame of step `at` the Clear is made, and what else is done with it
			local WHEN = { "step", "last", "PreAnimation", "PreSimulation", "PostSimulation", "Heartbeat", "wait", "defer" }
			local RATES = { 24, 48, 90, 120, 130 }
			local waits = {}
			local function When(when, act)
				if when == "step" then act()
				elseif when == "last" then RunService:BindToRenderStep("Clear" .. tostring(act), Enum.RenderPriority.Last.Value + 5, function() RunService:UnbindFromRenderStep("Clear" .. tostring(act)) act() end)
				elseif when == "wait" then task.spawn(function() task.wait() act() end)
				elseif when == "defer" then task.defer(act)
				else waits[when] = waits[when] or {} table.insert(waits[when], act) end
			end
			for _, event in { "PreAnimation", "PreSimulation", "PostSimulation", "Heartbeat" } do
				RunService[event]:Connect(function()
					local acts = waits[event]
					waits[event] = nil
					for _, act in acts or {} do act() end
				end)
			end
			for i, when in WHEN do
				for j, rate in RATES do
					local row, at = (i - 1) * 5 + j, 60 + 13 * j + 7 * i
					Row(row, rate, function(k, e)
						if k == 4 then e.Enabled = true end
						if k == at then When(when, function() e:Clear() end) end
					end)
				end
			end
			-- Clear with what else can come in its frame
			Row(41, 130, function(k, e) if k == 4 then e.Enabled = true elseif k == 100 then e:Clear() e.TimeScale = 0.5 end end)
			Row(42, 130, function(k, e) if k == 4 then e.Enabled = true elseif k == 100 then e:Emit(5) e:Clear() end end)
			Row(43, 130, function(k, e) if k == 4 then e.Enabled = true elseif k == 100 then e.Enabled = false elseif k == 101 then e.Enabled = true e:Clear() end end)
			Row(44, 130, function(k, e) if k == 4 then e.Enabled = true elseif k == 100 then e:Clear() elseif k == 101 then e:Clear() end end)
		end
	end

	local camera, view = workspace.CurrentCamera, CFrame.lookAt(V(0, 100, 130), V(0, 100, 0))
	local wait = Context.Wait or 1
	local out = { done = false, times = {}, clocks = {}, heart = {} }
	for _, step in steps do step(1) end
	-- (now and then a long frame: by the script itself, or after all that a frame does)
	local function Long(at)
		if at >= 1 and at < hold and (at * 7919) % 11 == 0 then local from = os.clock() while os.clock() - from < (0.01 + 0.004 * ((at * 31) % 9)) * (Context.Long or 1) do end end
	end
	RunService.Heartbeat:Connect(function(dt)
		if n - wait >= 1 and n - wait <= hold then out.heart[n - wait] = dt end
		if Context.Spike == "after" then Long(n - wait) end
	end)
	RunService.RenderStepped:Connect(function(dt)
		camera.CameraType, camera.FieldOfView, camera.CFrame = Enum.CameraType.Scriptable, 21.5, view
		n += 1
		local at = n - wait
		if at < 1 or at > hold then return end
		table.insert(out.times, dt)
		table.insert(out.clocks, os.clock())
		if at > 1 then for _, step in steps do step(at) end end
		if Context.Spike == true then Long(at) end
		if at == hold then
			for _, emitter in emitters do emitter.TimeScale = 0 end
			out.done = true
		end
	end)
	return out
end
