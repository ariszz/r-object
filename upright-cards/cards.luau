--!nonstrict
-- cards.luau: flat particles (Orientation VelocityPerpendicular) that go straight up or down, seen from above. Returns
-- draw(scene), which builds the scene and gives back each card's name, EmissionDirection and world rotation.
--   "attachments": emitters on Attachments turned by quarters, as CFrame.Angles and fromEulerAnglesYXZ give them (117
--                  rotations, the two faces of each that point up and down: 234 cards)
--   "exact":       the same, each rotation in exact numbers
--   "parts":       the emitters of "attachments" directly in Parts turned so
--   "ways":        turned Attachments on turned Parts, a negative Speed, LockedToPart, falling back, Drag, other Speeds
--   "tiny":        exact rotations but for a lean of 1e-2 to 1e-40
--   "leans":       each face but Front turned up exactly, then leant by 1.5e-7 to 1e-5 about two axes
local COLUMNS = 28
local FACES = { Enum.NormalId.Right, Enum.NormalId.Top, Enum.NormalId.Back, Enum.NormalId.Left, Enum.NormalId.Bottom, Enum.NormalId.Front }

local function turns()
	local list, faces, seen = {}, {}, {}
	for _, make in { CFrame.Angles, CFrame.fromEulerAnglesYXZ } do
		for i = 0, 3 do
			for j = 0, 3 do
				for k = 0, 3 do
					local quarter = math.pi / 2
					local cf = make(i * quarter, j * quarter, k * quarter)
					local key = table.concat({ select(4, cf:GetComponents()) }, " ")
					if not seen[key] then
						seen[key] = true
						table.insert(list, cf)
						for _, face in FACES do
							if math.abs(cf:VectorToWorldSpace(Vector3.fromNormalId(face)).Y) > 0.5 then
								table.insert(faces, { cf, face })
							end
						end
					end
				end
			end
		end
	end
	return list, faces
end

local function exact(cf)
	local rounded = {}
	for _, value in { select(4, cf:GetComponents()) } do
		table.insert(rounded, if math.abs(value) < 0.5 then 0 else math.sign(value))
	end
	return CFrame.new(0, 0, 0, unpack(rounded))
end

local function cardsOf(scene)
	local cards = {}
	local rotations, faces = turns()
	local function card(name, part, attachment, face, properties)
		table.insert(cards, { name = name, part = part, attachment = attachment, face = face, properties = properties or {} })
	end
	if scene == "attachments" or scene == "exact" or scene == "parts" then
		for _, item in faces do
			if scene == "parts" then
				card("part", item[1], nil, item[2])
			else
				card(scene, CFrame.identity, if scene == "exact" then exact(item[1]) else item[1], item[2])
			end
		end
	elseif scene == "ways" then
		local count = 0
		for i = 1, #rotations, 5 do
			for j = 2, #rotations, 7 do
				for _, face in FACES do
					local up = (rotations[i] * rotations[j]):VectorToWorldSpace(Vector3.fromNormalId(face)).Y
					if count < 60 and math.abs(up) > 0.5 and (i + j) % 3 == 0 then
						count += 1
						card("both", rotations[i], rotations[j], face)
					end
				end
			end
		end
		for i = 5, #faces, 8 do
			card("back", CFrame.identity, faces[i][1], faces[i][2], { Speed = NumberRange.new(-0.015) })
		end
		for i = 7, #faces, 11 do
			card("locked", faces[i][1], CFrame.identity, faces[i][2], { LockedToPart = true })
		end
		for i = 2, #faces, 12 do
			local up = faces[i][1]:VectorToWorldSpace(Vector3.fromNormalId(faces[i][2])).Y > 0
			card("falling", CFrame.identity, faces[i][1], faces[i][2], { Speed = NumberRange.new(0.05), Acceleration = Vector3.new(0, if up then -0.2 else 0.2, 0) })
		end
		for i = 9, #faces, 20 do
			card("drag", CFrame.identity, faces[i][1], faces[i][2], { Speed = NumberRange.new(0.1), Drag = 2 })
		end
		for _, speed in { 0.0002, 0.0017, 0.3 } do
			for i = 4, #faces, 50 do
				card("speed", CFrame.identity, faces[i][1], faces[i][2], { Speed = NumberRange.new(speed) })
			end
		end
	elseif scene == "tiny" then
		for _, lean in { 1e-2, 1e-4, 1e-6, 1e-7, 3e-8, 1e-8, 1e-9, 1e-10, 1e-12, 1e-14, 1e-16, 1e-18, 1e-19, 3e-20, 1e-20, 1e-21, 1e-22, 1e-23, 1e-25, 1e-30, 1e-35, 1e-37, 1e-38, 1e-40 } do
			card("along x", CFrame.identity, CFrame.new(0, 0, 0, 1, 0, lean, lean, 0, -1, 0, 1, 0), Enum.NormalId.Front)
			card("along z", CFrame.identity, CFrame.new(0, 0, 0, 1, 0, 0, 0, lean, -1, 0, 1, lean), Enum.NormalId.Front)
			card("along both", CFrame.identity, CFrame.new(0, 0, 0, 1, 0, lean, lean, lean, -1, 0, 1, lean), Enum.NormalId.Front)
		end
	elseif scene == "leans" then
		local up = {
			{ Enum.NormalId.Top, CFrame.identity },
			{ Enum.NormalId.Bottom, CFrame.new(0, 0, 0, 1, 0, 0, 0, -1, 0, 0, 0, -1) },
			{ Enum.NormalId.Back, CFrame.new(0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -1, 0) },
			{ Enum.NormalId.Right, CFrame.new(0, 0, 0, 0, -1, 0, 1, 0, 0, 0, 0, 1) },
			{ Enum.NormalId.Left, CFrame.new(0, 0, 0, 0, 1, 0, -1, 0, 0, 0, 0, 1) },
		}
		for _, lean in { 1.5e-7, 3e-7, 6e-7, 1e-6, 3e-6, 1e-5 } do
			for _, item in up do
				card("lean", CFrame.identity, CFrame.new(0, 0, 0, 1, 0, 0, 0, 1, -lean, 0, lean, 1) * item[2], item[1])
				card("lean", CFrame.identity, CFrame.new(0, 0, 0, 1, -lean, 0, lean, 1, 0, 0, 0, 1) * item[2], item[1])
			end
		end
	end
	return cards
end

return function(scene)
	local Lighting = game:GetService("Lighting")
	for _, child in Lighting:GetChildren() do
		child:Destroy()
	end
	Lighting.ClockTime, Lighting.GlobalShadows, Lighting.Brightness = 12, false, 2
	Lighting.Ambient, Lighting.OutdoorAmbient = Color3.new(1, 1, 1), Color3.new(1, 1, 1)
	Lighting.EnvironmentDiffuseScale, Lighting.EnvironmentSpecularScale, Lighting.FogEnd = 0, 0, 1e6
	local old = workspace:FindFirstChild("Cards")
	if old then
		old:Destroy()
	end
	local folder = Instance.new("Folder")
	folder.Name = "Cards"
	local floor = Instance.new("Part")
	floor.Anchored, floor.Size, floor.CFrame = true, Vector3.new(400, 1, 400), CFrame.new(0, 990, 0)
	floor.Color, floor.Material, floor.Parent = Color3.fromRGB(200, 200, 200), Enum.Material.SmoothPlastic, folder
	local cards, emitters, rows = cardsOf(scene), {}, {}
	for index, card in cards do
		local column, row = (index - 1) % COLUMNS, (index - 1) // COLUMNS
		local part = Instance.new("Part")
		part.Anchored, part.CanCollide, part.Transparency, part.Size = true, false, 1, Vector3.one * 0.05
		part.CFrame = CFrame.new((column - (COLUMNS - 1) / 2) * 2.2, 1000, (row - 6) * 2.2) * card.part
		part.Name, part.Parent = "Card" .. index, folder
		local holder = part
		if card.attachment then
			holder = Instance.new("Attachment")
			holder.CFrame, holder.Parent = card.attachment, part
		end
		local emitter = Instance.new("ParticleEmitter")
		emitter.Orientation, emitter.EmissionDirection = Enum.ParticleOrientation.VelocityPerpendicular, card.face
		emitter.Texture, emitter.Color = "rbxasset://textures/face.png", ColorSequence.new(Color3.new(0, 0, 0))
		emitter.Rate, emitter.Lifetime, emitter.Speed, emitter.SpreadAngle = 0, NumberRange.new(1000), NumberRange.new(0.015), Vector2.zero
		emitter.Size, emitter.Transparency, emitter.LightInfluence, emitter.Rotation = NumberSequence.new(1), NumberSequence.new(0), 0, NumberRange.new(0)
		for property, value in card.properties do
			emitter[property] = value
		end
		emitter.Parent = holder
		table.insert(emitters, emitter)
	end
	folder.Parent = workspace
	for index, emitter in emitters do
		emitter:Emit(1)
		local frame = if emitter.Parent:IsA("Attachment") then emitter.Parent.WorldCFrame else emitter.Parent.CFrame
		local row = { (cards[index].name:gsub(" ", "-")), cards[index].face.Name:sub(1, 2) }
		for _, value in { select(4, frame:GetComponents()) } do
			table.insert(row, string.format("%.9g", value))
		end
		table.insert(rows, table.concat(row, " "))
	end
	-- (two seconds on, the picture stands still)
	task.delay(2, function()
		for _, emitter in emitters do
			emitter.TimeScale = 0
		end
	end)
	return table.concat(rows, "\n")
end
