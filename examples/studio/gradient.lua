-- Fills the active cel with a left to right gradient from the background color to the
-- foreground color, writing the whole image in one call. Needs no permission.
local cel = sprite:cel(sprite.layers[1], sprite.frame)
if not cel then
  console.warn("the bottom layer is empty in this frame")
  return
end
local img = cel.image
local a, b = color.unpack(tools.background), color.unpack(tools.color)
local w, h = img.width, img.height
local pixels = {}
for y = 0, h - 1 do
  for x = 0, w - 1 do
    local t = (w > 1) and x / (w - 1) or 0
    local mix = function(k) return math.floor(a[k] + (b[k] - a[k]) * t + 0.5) end
    pixels[#pixels + 1] = color.rgba(mix("r"), mix("g"), mix("b"), 255)
  end
end
img:write(0, 0, w, h, pixels)
cel.image = img
console.log("gradient over", w, "by", h)
