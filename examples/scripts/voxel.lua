-- name: Voxel stack
-- description: Draws a small pile of isometric cubes, three shades of the tool color.
--
-- Each cube is three filled polygons: a light top, a mid left side and a dark right
-- side, drawn back to front so nearer cubes cover farther ones. The pile is a fixed
-- little height field; change `heights` to build something else. Needs no permission.

local heights = {
  { 3, 2, 1 },
  { 2, 1, 1 },
  { 1, 1, 0 },
}

local base = color.unpack(tools.color)
local function shade(k)
  local c = function(v) return math.max(0, math.min(255, math.floor(v * k))) end
  return color.rgba(c(base.r), c(base.g), c(base.b))
end
local top, left, right = shade(1.25), shade(0.85), shade(0.55)

-- One cube's size on screen: `s` pixels across a half face.
local s = math.max(2, math.min(sprite.width, sprite.height) // 12)
local ox, oy = sprite.width // 2, sprite.height // 4

-- The screen point of grid corner (x, y) at height z.
local function at(x, y, z)
  return { ox + (x - y) * s, oy + (x + y) * s // 2 - z * s }
end

local function cube(x, y, z)
  local function poly(points, c)
    tools:polygon(points, { filled = true, color = c })
  end
  poly({ at(x, y, z + 1), at(x + 1, y, z + 1), at(x + 1, y + 1, z + 1), at(x, y + 1, z + 1) }, top)
  poly({ at(x, y + 1, z + 1), at(x + 1, y + 1, z + 1), at(x + 1, y + 1, z), at(x, y + 1, z) }, left)
  poly({ at(x + 1, y, z + 1), at(x + 1, y + 1, z + 1), at(x + 1, y + 1, z), at(x + 1, y, z) }, right)
end

local layer = sprite:newLayer("voxels")
sprite.layer = layer
app.transaction("voxels", function()
  local n = 0
  -- Back to front: rows away from the viewer first, bottom of each stack first.
  for y = 1, #heights do
    for x = 1, #heights[y] do
      for z = 0, heights[y][x] - 1 do
        cube(x - 1, y - 1, z)
        n = n + 1
      end
    end
  end
  console.log(n, "cubes")
end)
