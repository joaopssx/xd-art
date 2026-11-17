-- PGM, the grayscale "portable graymap": binary P5 with 8 bit values.
--
-- Reading turns each value into an opaque gray pixel. Writing keeps the light of each
-- pixel (the average of red, green and blue) over black, so color is lost.

local function field(bytes, at)
  while true do
    local c = bytes:sub(at, at)
    if c == "#" then
      at = (bytes:find("\n", at, true) or #bytes) + 1
    elseif c:match("%s") then
      at = at + 1
    else
      break
    end
  end
  local s, e = bytes:find("^%S+", at)
  if not s then error("pgm: the header is cut short") end
  return bytes:sub(s, e), e + 1
end

xd.format {
  name = "pgm",
  extensions = { "pgm" },

  read = function(bytes)
    local magic, at = field(bytes, 1)
    if magic ~= "P5" then error("pgm: only binary P5 files are read") end
    local w, h, max
    w, at = field(bytes, at)
    h, at = field(bytes, at)
    max, at = field(bytes, at)
    w, h, max = tonumber(w), tonumber(h), tonumber(max)
    if not (w and h and max) or max > 255 then error("pgm: bad header or 16 bit values") end
    local data = bytes:sub(at + 1, at + w * h)
    if #data < w * h then error("pgm: the pixels are cut short") end
    local px = {}
    for i = 1, w * h do
      local v = data:byte(i) * 255 // max
      px[i] = string.char(v, v, v, 255)
    end
    return { width = w, height = h, pixels = table.concat(px) }
  end,

  write = function(img)
    local out = { ("P5\n%d %d\n255\n"):format(img.width, img.height) }
    for i = 0, img.width * img.height - 1 do
      local r, g, b, a = img.pixels:byte(i * 4 + 1, i * 4 + 4)
      out[#out + 1] = string.char((r + g + b) // 3 * a // 255)
    end
    return table.concat(out)
  end,
}
