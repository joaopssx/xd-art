-- Writes the image as a C header: the size and the pixels as an array of 32 bit
-- values, 0xAARRGGBB, ready to compile into a game or a microcontroller program. It
-- also reads such a header back, so a sprite can go into a program and come out
-- again unchanged.
--
-- The option `name` is the array's name (and the start of its two size macros):
--
--   xd-art-cli export hero.xda -o hero.h --set name=hero
--
-- Copy this file into Studio's formats folder to save copies as .h files.

xd.format {
  name = "c-array",
  extensions = { "h" },
  options = {
    { type = "text", id = "name", value = "sprite" },
  },

  read = function(bytes)
    local name, w = bytes:match("#define%s+([%w_]+)_WIDTH%s+(%d+)")
    local h = bytes:match("#define%s+" .. (name or "") .. "_HEIGHT%s+(%d+)")
    w, h = tonumber(w), tonumber(h)
    if not (w and h) then error("c-array: no _WIDTH and _HEIGHT defines") end
    local body = bytes:match("{(.-)}")
    if not body then error("c-array: no array") end
    local px = {}
    for v in body:gmatch("0[xX](%x+)") do
      local n = tonumber(v, 16)
      local a, r, g, b = (n >> 24) & 255, (n >> 16) & 255, (n >> 8) & 255, n & 255
      px[#px + 1] = string.char(r, g, b, a)
    end
    if #px ~= w * h then
      error(("c-array: %d x %d needs %d values, the array has %d"):format(w, h, w * h, #px))
    end
    return { width = w, height = h, pixels = table.concat(px) }
  end,

  write = function(img, options)
    local name = options.name
    if not name:match("^[%a_][%w_]*$") then
      error("c-array: the name must be a C name, like hero or walk_1")
    end
    local NAME = name:upper()
    local lines = {
      "/* xd-art export */",
      "#include <stdint.h>",
      "",
      ("#define %s_WIDTH %d"):format(NAME, img.width),
      ("#define %s_HEIGHT %d"):format(NAME, img.height),
      "",
      ("static const uint32_t %s[%s_WIDTH * %s_HEIGHT] = {"):format(name, NAME, NAME),
    }
    for y = 0, img.height - 1 do
      local row = {}
      for x = 0, img.width - 1 do
        local i = (y * img.width + x) * 4
        local r, g, b, a = img.pixels:byte(i + 1, i + 4)
        row[#row + 1] = ("0x%02X%02X%02X%02X"):format(a, r, g, b)
      end
      lines[#lines + 1] = "    " .. table.concat(row, ", ") .. ","
    end
    lines[#lines + 1] = "};"
    lines[#lines + 1] = ""
    return table.concat(lines, "\n")
  end,
}
