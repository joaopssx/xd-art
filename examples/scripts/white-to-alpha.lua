-- name: White to transparent
-- description: Makes the white background of a scanned or pasted drawing transparent.
--
-- Every pixel of the active cel whose red, green and blue are all at least
-- `255 - tolerance` becomes clear. The tolerance is the first argument (16):
--
--   xd-art-cli script examples/scripts/white-to-alpha.lua --on scan.png 24
--
-- Needs no permission; save the result yourself.

local tolerance = tonumber(arg[1] or "") or 16
local layer = sprite.layer or sprite.layers[#sprite.layers]
local cel = sprite:cel(layer, sprite.frame)
if not cel then
  console.warn("the active layer is empty in this frame")
  return
end
local img = cel.image
local w, h = img.width, img.height
local px = img:read(0, 0, w, h)
local floor = 255 - tolerance
local clear = color.rgba(0, 0, 0, 0)
local n = 0
for i, v in ipairs(px) do
  local c = color.unpack(v)
  if c.a > 0 and c.r >= floor and c.g >= floor and c.b >= floor then
    px[i] = clear
    n = n + 1
  end
end
img:write(0, 0, w, h, px)
cel.image = img
console.log(n, "pixels made transparent")
