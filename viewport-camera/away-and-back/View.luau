local b
local function lines(roots)
b = game:GetService("SerializationService"):SerializeInstancesAsync(roots)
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
local class, count
local at = 32
while at < buffer.len(b) do
	local kind, small, full = buffer.readstring(b, at, 4), buffer.readu32(b, at + 4), buffer.readu32(b, at + 8)
	at += 16
	local d
	if small == 0 then d = buffer.create(full) buffer.copy(d, 0, b, at, full) elseif kind == "INST" or kind == "PROP" then d = lz4(at, small, full) end
	if kind == "INST" then
		local len = buffer.readu32(d, 4)
		if buffer.readstring(d, 8, len) == "ViewportFrame" then class, count = buffer.readu32(d, 0), buffer.readu32(d, 9 + len) end
	elseif kind == "PROP" and buffer.readu32(d, 0) == class then
		local len = buffer.readu32(d, 4)
		local name, p = buffer.readstring(d, 8, len), 9 + len
		if name == "Name" then
			for k = 1, count do local l = buffer.readu32(d, p) names[k] = buffer.readstring(d, p + 4, l) p += 4 + l end
		elseif name == "CameraFieldOfView" then
			fovs = floats(d, p, count)
		elseif name == "CameraCFrame" then
			for k = 1, count do places[k] = {} p += if buffer.readu8(d, p) == 0 then 37 else 1 end
			for axis = 0, 2 do for k, x in floats(d, p + axis * 4 * count, count) do table.insert(places[k], tostring(x)) end end
		end
	end
	at += if small == 0 then full else small
end
local out = {}
for k = 1, count do out[k] = `{names[k]}: ({table.concat(places[k], ", ")}), {string.format("%.4f", math.deg(fovs[k]))} degrees, {string.format("%.10f", fovs[k])}` end
table.sort(out)
return out
end
return lines
