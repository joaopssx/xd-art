-- Takes the top left quarter of the bottom layer's cel and repeats it over the whole
-- cel, darkening every other copy with a multiply. Needs no permission.
local cel = sprite:cel(sprite.layers[1], sprite.frame)
if not cel then return end
local img = cel.image
local w, h = math.max(1, img.width // 2), math.max(1, img.height // 2)
local piece = img:crop(0, 0, w, h)
local shade = image.new(w, h)
shade:fill(color.rgba(160, 160, 160))
local out = image.new(img.width, img.height)
local n = 0
for y = 0, img.height - 1, h do
  for x = 0, img.width - 1, w do
    out:paste(piece, x, y)
    if n % 2 == 1 then out:paste(shade, x, y, "multiply") end
    n = n + 1
  end
end
cel.image = out
console.log("copies:", n)
