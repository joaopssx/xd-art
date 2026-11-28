-- name: Random creature
-- description: Makes a little mirrored creature with eyes, from a seed, as a new sprite.
--
-- A 10 by 10 grid, the left half random and the right half its mirror, filled from the
-- middle out so the body hangs together; two eyes go on its upper half. The seed is
-- the first argument; the same seed gives the same creature. The new sprite opens as a
-- tab in Studio and is saved as `creature-SEED.png` when a folder is given second:
--
--   xd-art-cli script examples/scripts/random-creature.lua 12 out --allow write
--
-- Needs `write` only to save.
-- permissions: write

local seed = tonumber(arg[1] or "") or 1
math.randomseed(seed)

local n, half = 10, 5
local body = color.rgba(math.random(60, 220), math.random(60, 220), math.random(60, 220))
local dark = color.rgba(20, 16, 28)
local img = image.new(n, n, "rgba")

-- The left half: denser near the middle column and the middle rows.
for y = 1, n - 2 do
  for x = 0, half - 1 do
    local near = (x + 1) / half * (1 - math.abs(y - n / 2) / n)
    if math.random() < 0.25 + near * 0.9 then
      img:set(x, y, body)
      img:set(n - 1 - x, y, body)
    end
  end
end
-- Eyes: one pixel each, mirrored, on the upper half, with body around them.
local ey, ex = math.random(2, 4), math.random(1, half - 2)
for dy = -1, 1 do
  for dx = -1, 1 do
    img:set(ex + dx, ey + dy, body)
    img:set(n - 1 - ex - dx, ey + dy, body)
  end
end
img:set(ex, ey, dark)
img:set(n - 1 - ex, ey, dark)

local doc = app.newSprite(n, n)
doc:newCel(doc.layers[1], 1, img, 0, 0)
local folder = arg[2]
if folder and fs then
  doc:saveCopy(folder .. "/creature-" .. seed .. ".png", { scale = 4 })
  console.log("saved creature", seed)
else
  console.log("creature", seed)
end
