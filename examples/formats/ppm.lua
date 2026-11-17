-- PPM, the plain "portable pixmap": a text header and then RGB bytes.
--
-- Reads binary PPM (P6) with 8 bit channels and comments in the header; writes P6.
-- PPM has no alpha, so transparent pixels are written over black when saving.
--
-- Copy this file into Studio's formats folder to open and save .ppm files.

-- The next header field after position `at`: skips spaces and # comments.
local function field(bytes, at)
  while true do
    local c = bytes:sub(at, at)
    if c == "#" then
      at = bytes:find("\n", at, true) or #bytes
      at = at + 1
    elseif c:match("%s") then
      at = at + 1
    else
      break
    end
  end
  local s, e = bytes:find("^%S+", at)
  if not s then error("ppm: the header is cut short") end
  return bytes:sub(s, e), e + 1
end

xd.format {
  name = "ppm",
  extensions = { "ppm" },

  read = function(bytes)
    local magic, at = field(bytes, 1)
    if magic ~= "P6" then error("ppm: only binary P6 files are read") end
    local w, h, max
    w, at = field(bytes, at)
    h, at = field(bytes, at)
    max, at = field(bytes, at)
    w, h, max = tonumber(w), tonumber(h), tonumber(max)
    if not (w and h and max) or max > 255 then
      error("ppm: bad header or 16 bit channels")
    end
    -- Exactly one whitespace byte separates the header from the pixels.
    local data = bytes:sub(at + 1, at + w * h * 3)
    if #data < w * h * 3 then error("ppm: the pixels are cut short") end
    local px = {}
    for i = 0, w * h - 1 do
      local r, g, b = data:byte(i * 3 + 1, i * 3 + 3)
      if max ~= 255 then
        r, g, b = r * 255 // max, g * 255 // max, b * 255 // max
      end
      px[#px + 1] = string.char(r, g, b, 255)
    end
    return { width = w, height = h, pixels = table.concat(px) }
  end,

  write = function(img)
    local out = { ("P6\n%d %d\n255\n"):format(img.width, img.height) }
    for i = 0, img.width * img.height - 1 do
      local r, g, b, a = img.pixels:byte(i * 4 + 1, i * 4 + 4)
      out[#out + 1] = string.char(r * a // 255, g * a // 255, b * a // 255)
    end
    return table.concat(out)
  end,
}
