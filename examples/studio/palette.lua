-- Adds a warm ramp of four colors to the end of the palette and makes the first color
-- the one tools draw with. Needs no permission.
local ramp = { "#3b1f2b", "#7a3b2e", "#c46d3b", "#f2c57c" }
for _, hex in ipairs(ramp) do
  local i = sprite.palette:add(color.hex(hex))
  local c = color.unpack(sprite.palette:get(i))
  console.log("added", i, c.r, c.g, c.b)
end
tools.color = sprite.palette:get(1)
tools.background = color.rgba(0, 0, 0, 0)
tools.brushSize = 2
