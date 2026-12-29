-- Which cameras a ViewportFrame goes on following, printed as the frame's own CameraCFrame and CameraFieldOfView in what
-- SerializationService writes. Run in Studio's command bar, Edit mode.
local home = Instance.new("Folder")
home.Parent = game.ReplicatedStorage
local B, C = CFrame.new(6, 8, 16), CFrame.new(3, 3, 3)
local function Make(name)
	local vf = Instance.new("ViewportFrame") vf.Name = name
	local c = Instance.new("Camera") c.CFrame, c.FieldOfView, c.Parent = CFrame.new(0, 0, 12), 40, vf
	vf.CurrentCamera = c vf.Parent = home
	return vf, c
end
local v, c = Make("1 destroyed, then moved") c.CFrame = B c:Destroy() c.CFrame, c.FieldOfView = C, 50
local v2, c2 = Make("2 destroyed, moved frames later") c2.CFrame = B c2:Destroy()
local v3, c3 = Make("3 destroyed, then given again") v3.CurrentCamera = nil c3:Destroy() v3.CurrentCamera = c3 c3.CFrame, c3.FieldOfView = C, 50
local v4, c4 = Make("4 unparented, then moved") c4.Parent = nil c4.CFrame, c4.FieldOfView = C, 50
local v5, c5 = Make("5 shared") local v6 = Make("6 shared too") v6.CurrentCamera = c5 c5.CFrame, c5.FieldOfView = C, 50
local v7, c7 = Make("7 replaced, the old one moved") local n = Instance.new("Camera") n.CFrame, n.FieldOfView, n.Parent = B, 60, v7 v7.CurrentCamera = n c7.CFrame, c7.FieldOfView = C, 50
local v8, c8 = Make("8 destroyed, then nil") c8:Destroy() v8.CurrentCamera = nil
task.wait(0.5)
c2.CFrame, c2.FieldOfView = C, 50
task.wait(0.5)
local b = game:GetService("SerializationService"):SerializeInstancesAsync({ home })
home:Destroy()
local function lz4(at, size, full)
	local d, i, o, stop = buffer.create(full), at, 0, at + size
	while i < stop do
		local t = buffer.readu8(b, i) i += 1
		local lit = t // 16
		if lit == 15 then repeat local x = buffer.readu8(b, i) i += 1 lit += x until x < 255 end
		buffer.copy(d, o, b, i, lit) i += lit o += lit
		if i >= stop then break end
		local off = buffer.readu16(b, i) i += 2
		local len = t % 16
		if len == 15 then repeat local x = buffer.readu8(b, i) i += 1 len += x until x < 255 end
		for _ = 1, len + 4 do buffer.writeu8(d, o, buffer.readu8(d, o - off)) o += 1 end
	end
	return d
end
local function floats(d, at, n)
	local r, t = {}, buffer.create(4)
	for k = 0, n - 1 do
		local u = 0
		for j = 0, 3 do u = u * 256 + buffer.readu8(d, at + j * n + k) end
		buffer.writeu32(t, 0, bit32.bor(bit32.rshift(u, 1), bit32.lshift(bit32.band(u, 1), 31)))
		r[k + 1] = buffer.readf32(t, 0)
	end
	return r
end
local names, places, fovs = {}, {}, {}
local at = 32
while at < buffer.len(b) do
	local kind, small, full = buffer.readstring(b, at, 4), buffer.readu32(b, at + 4), buffer.readu32(b, at + 8)
	at += 16
	if kind == "PROP" then
		local d
		if small == 0 then d = buffer.create(full) buffer.copy(d, 0, b, at, full) else d = lz4(at, small, full) end
		local len = buffer.readu32(d, 4)
		local name, p = buffer.readstring(d, 8, len), 9 + len
		if buffer.readu32(d, 0) == 2 then -- (the ViewportFrames: Camera, Folder, ViewportFrame)
			if name == "Name" then
				for k = 1, 8 do local l = buffer.readu32(d, p) names[k] = buffer.readstring(d, p + 4, l) p += 4 + l end
			elseif name == "CameraFieldOfView" then
				fovs = floats(d, p, 8)
			elseif name == "CameraCFrame" then
				for k = 1, 8 do places[k] = {} p += if buffer.readu8(d, p) == 0 then 37 else 1 end
				for axis = 0, 2 do for k, x in floats(d, p + axis * 32, 8) do table.insert(places[k], tostring(x)) end end
			end
		end
	end
	at += if small == 0 then full else small
end
for k = 1, 8 do print(`{names[k]}: ({table.concat(places[k], ", ")}), {string.format("%.3f", math.deg(fovs[k]))} degrees`) end
