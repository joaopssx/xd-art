-- name: Stamp tool
-- description: Repeats the brush along the stroke, a set distance apart, turning a little each time.
-- tools: stamp
--
-- Run it once from Studio ("run a script") and the stamp tool joins the tool bar. Its
-- options: `spacing`, the distance between stamps in pixels, and `turn`, how many
-- degrees each stamp turns from the one before. It stamps with the line brush, so the
-- turning shows; the brush size is the one in the options bar. Needs no permission.

-- Where the last stamp went, how far the pointer has gone since, and the angle now.
local last, carried, angle = nil, 0, 0

local function stamp(x, y, e)
  canvas:stamp(x, y, { brush = "line", size = e.size, angle = math.floor(angle) % 180 })
  angle = angle + (e.options.turn or 0)
end

app.tool{
  name = "stamp",
  icon = "pencil",
  group = "pencil",
  options = {
    { type = "number", id = "spacing", value = 6, min = 1, max = 64 },
    { type = "number", id = "turn", value = 15, min = -90, max = 90 },
  },

  press = function(e)
    last, carried, angle = { e.x, e.y }, 0, 0
    stamp(e.x, e.y, e)
  end,

  -- Walks from the last point to this one, stamping every `spacing` pixels; what is
  -- left over carries to the next move, so the stamps stay evenly spaced.
  drag = function(e)
    if not last then return end
    local spacing = math.max(1, e.options.spacing or 6)
    local dx, dy = e.x - last[1], e.y - last[2]
    local length = math.sqrt(dx * dx + dy * dy)
    local at = spacing - carried
    while at <= length do
      local t = at / length
      stamp(last[1] + dx * t, last[2] + dy * t, e)
      at = at + spacing
    end
    carried = length - (at - spacing)
    last = { e.x, e.y }
  end,

  release = function()
    last = nil
  end,
}
