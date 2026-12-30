-- Saves the sprite `from` as the picture `to`, with each of `colours`, "#rrggbb=#rrggbb" by tabs, changed.
-- All of them must be in it, unless `some` is set.
local p = app.params
local function colour(hex)
	return Color { r = tonumber(hex:sub(2, 3), 16), g = tonumber(hex:sub(4, 5), 16), b = tonumber(hex:sub(6, 7), 16) }
end
local sprite = app.open(p.from) or error("item-art: cannot open " .. p.from)
app.command.ChangePixelFormat { format = "rgb" }
sprite:flatten()
local image = sprite.cels[1].image
local swaps = {}
for from, to in p.colours:gmatch("(#%x+)=(#%x+)") do
	swaps[colour(from).rgbaPixel] = { to = colour(to).rgbaPixel, from = from, met = false }
end
for it in image:pixels() do
	local swap = swaps[it()]
	if swap then
		it(swap.to)
		swap.met = true
	end
end
for _, swap in pairs(swaps) do
	if not swap.met and (p.some or "") == "" then error("item-art: " .. p.from .. " has no " .. swap.from) end
end
sprite:saveCopyAs(p.to)
