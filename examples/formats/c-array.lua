-- Writes the image as a C header: the size and the pixels as an array of 32 bit
-- values, 0xAARRGGBB, ready to compile into a game or a microcontroller program.
--
-- Write only: there is no read function, so Studio offers it for saving a copy (as
-- name.h) but never tries to open .h files with it.

xd.format {
  name = "c-array",
  extensions = { "h" },

  write = function(img)
    local lines = {
      "/* xd-art export */",
      "#include <stdint.h>",
      "",
      ("#define SPRITE_WIDTH %d"):format(img.width),
      ("#define SPRITE_HEIGHT %d"):format(img.height),
      "",
      "static const uint32_t sprite[SPRITE_WIDTH * SPRITE_HEIGHT] = {",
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
