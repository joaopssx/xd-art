-- name: Height map
-- description: Fills a new layer with rolling gray hills from a seed, light on the peaks.
--
-- Value noise: a coarse grid of random heights, smoothed between grid points, two
-- sizes of it added together. The same seed always gives the same hills:
--
--   xd-art-cli script examples/scripts/heightmap.lua --on blank.png 7
--
-- Needs no permission.

local seed = tonumber(arg[1] or "") or 1
math.randomseed(seed)

local w, h = sprite.width, sprite.height

-- A grid of random heights `cell` pixels apart, one point past each edge.
local function grid(cell)
  local g = {}
  for gy = 0, h // cell + 1 do
    g[gy] = {}
    for gx = 0, w // cell + 1 do
      g[gy][gx] = math.random()
    end
  end
  return g
end

-- The height at (x, y): the four grid points around it, blended with a smooth curve.
local function sample(g, cell, x, y)
  local gx, gy = x // cell, y // cell
  local fx, fy = (x % cell) / cell, (y % cell) / cell
  local sx, sy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)
  local top = g[gy][gx] + (g[gy][gx + 1] - g[gy][gx]) * sx
  local bottom = g[gy + 1][gx] + (g[gy + 1][gx + 1] - g[gy + 1][gx]) * sx
  return top + (bottom - top) * sy
end

local big, small = math.max(2, w // 3), math.max(1, w // 8)
local g1, g2 = grid(big), grid(small)

local img = image.new(w, h, "rgba")
local px = {}
for y = 0, h - 1 do
  for x = 0, w - 1 do
    local v = sample(g1, big, x, y) * 0.7 + sample(g2, small, x, y) * 0.3
    local c = math.floor(v * 255 + 0.5)
    px[#px + 1] = color.rgba(c, c, c)
  end
end
img:write(0, 0, w, h, px)

app.transaction("height map", function()
  local layer = sprite:newLayer("height map " .. seed)
  sprite:newCel(layer, sprite.frame, img, 0, 0)
end)
console.log("height map", seed, w, "x", h)
