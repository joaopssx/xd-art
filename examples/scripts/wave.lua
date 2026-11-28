-- name: Row wave
-- description: Makes frames that sway the active cel row by row, like a flag or heat haze.
--
-- Each row is pushed sideways by a sine of its height; frame after frame the wave moves
-- on, so the frames loop. Arguments: how many frames (8), how far rows move in pixels
-- (2), and how many rows one wave spans (8):
--
--   xd-art-cli script examples/scripts/wave.lua --on flag.png 8 2 8
--
-- Needs no permission.

local frames = tonumber(arg[1] or "") or 8
local amount = tonumber(arg[2] or "") or 2
local span = tonumber(arg[3] or "") or 8

local layer = sprite.layer or sprite.layers[#sprite.layers]
local cel = sprite:cel(layer, sprite.frame)
if not cel then
  console.warn("the active layer is empty in this frame")
  return
end
local src = cel.image
local w, h = src.width, src.height
local x0, y0 = cel.x, cel.y

app.transaction("row wave", function()
  local first = sprite.frame.index
  for f = 0, frames - 1 do
    local out = image.new(w, h)
    for y = 0, h - 1 do
      local shift = math.floor(amount * math.sin((y / span + f / frames) * 2 * math.pi) + 0.5)
      local row = src:read(0, y, w, 1)
      local moved = {}
      for x = 0, w - 1 do
        -- Pixels wrap around inside the row, so nothing is lost at the edges.
        moved[x + 1] = row[((x - shift) % w) + 1]
      end
      out:write(0, y, w, 1, moved)
    end
    local frame = f == 0 and first or sprite:newFrame(first + f).index
    if f == 0 then
      cel.image = out
    else
      sprite:newCel(layer, frame, out, x0, y0)
    end
    sprite.frames[frame].duration = 80
  end
  console.log(frames, "frames of wave")
end)
