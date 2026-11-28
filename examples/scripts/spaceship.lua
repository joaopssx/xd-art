-- Draws a small spaceship, mirrored left to right, on a new layer. The shape comes from
-- a seed, so the same seed always gives the same ship:
--
--   xd-art-cli script examples/scripts/spaceship.lua 42
--
-- Without a number it uses seed 1. Needs no permission.
local seed = tonumber(arg[1] or "") or 1
math.randomseed(seed)

-- The ship is a grid of cells: 6 across for the left half (mirrored to 12), 12 down.
local half, rows = 6, 12
local cell = math.max(1, math.min(sprite.width // (half * 2), sprite.height // rows))
local left = (sprite.width - half * 2 * cell) // 2
local top = (sprite.height - rows * cell) // 2

-- Colors from the seed too: a hull, a darker trim and a light cockpit.
local function pick(lo, hi) return math.random(lo, hi) end
local hull = color.rgba(pick(90, 200), pick(90, 200), pick(120, 230))
local trim = color.rgba(pick(30, 80), pick(30, 80), pick(40, 100))
local glass = color.rgba(pick(160, 255), pick(220, 255), 255)

local layer = sprite:newLayer("ship " .. seed)
app.transaction("spaceship", function()
  for y = 0, rows - 1 do
    -- Wider in the middle rows, so it reads as a hull.
    local reach = math.floor(half * (1 - math.abs(y - rows / 2) / rows * 1.4) + 0.5)
    for x = 0, half - 1 do
      local inside = (half - 1 - x) < reach
      local r = math.random()
      local c = nil
      if inside and r < 0.65 then
        c = hull
      elseif inside and r < 0.8 then
        c = trim
      end
      if y >= 3 and y <= 5 and x == half - 1 then
        c = glass
      end
      if c then
        local opts = { color = c, filled = true, layer = layer }
        tools:rect(left + x * cell, top + y * cell, cell, cell, opts)
        tools:rect(left + (half * 2 - 1 - x) * cell, top + y * cell, cell, cell, opts)
      end
    end
  end
end)
console.log("ship", seed, "drawn at", cell, "pixels a cell")
