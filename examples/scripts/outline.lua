-- name: Outline
-- description: Draws a one pixel outline around the active layer's drawing, on a layer below it.
--
-- A pixel of the outline is a clear pixel with a solid neighbor above, below, left or
-- right (with "corners" as the first argument, diagonal neighbors count too). The
-- outline takes the tool color. Needs no permission.

local corners = arg[1] == "corners"
local layer = sprite.layer or sprite.layers[#sprite.layers]
local cel = sprite:cel(layer, sprite.frame)
if not cel then
  console.warn("the active layer is empty in this frame")
  return
end
local src = cel.image
local w, h = src.width, src.height
local px = src:read(0, 0, w, h)

local function solid(x, y)
  if x < 0 or y < 0 or x >= w or y >= h then return false end
  return color.unpack(px[y * w + x + 1]).a > 0
end

-- The outline can reach one pixel past the cel on every side.
local out = image.new(w + 2, h + 2)
local ink = tools.color
local n = 0
for y = -1, h do
  for x = -1, w do
    if not solid(x, y) then
      local near = solid(x - 1, y) or solid(x + 1, y) or solid(x, y - 1) or solid(x, y + 1)
      if corners then
        near = near or solid(x - 1, y - 1) or solid(x + 1, y - 1) or solid(x - 1, y + 1) or solid(x + 1, y + 1)
      end
      if near then
        out:set(x + 1, y + 1, ink)
        n = n + 1
      end
    end
  end
end

app.transaction("outline", function()
  local below = sprite:newLayer(layer.name .. " outline")
  -- Right below the drawing: take the place of the layer, which moves up one.
  -- Places count among the layers at the same level, as moveTo takes them.
  if layer.parent == nil then
    local place = 0
    for _, l in ipairs(sprite.layers) do
      if l.parent == nil then
        place = place + 1
        if l == layer then break end
      end
    end
    below:moveTo(place)
  end
  -- Keep the outline inside the sprite.
  local x, y = math.max(0, cel.x - 1), math.max(0, cel.y - 1)
  local cw = math.min(out.width - (x - (cel.x - 1)), sprite.width - x)
  local ch = math.min(out.height - (y - (cel.y - 1)), sprite.height - y)
  local piece = out:crop(x - (cel.x - 1), y - (cel.y - 1), cw, ch)
  sprite:newCel(below, sprite.frame, piece, x, y)
end)
console.log(n, "outline pixels")
