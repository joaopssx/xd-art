-- Shows one of every dialog widget, so they can be checked by eye in Studio, and prints
-- what was chosen. The buttons and fields talk to each other through their callbacks.
-- Needs no permission. Without Studio's window it prints the starting values.

-- A small picture for the image widget: a 12 by 12 gradient.
local pic = image.new(12, 12, "rgba")
for y = 0, 11 do
  for x = 0, 11 do
    pic:set(x, y, color.rgba(x * 21, y * 21, 160))
  end
end

local d = app.dialog{
  title = "Widget gallery",
  { type = "label", text = "Every widget a script dialog can hold." },
  { type = "separator" },
  { type = "row",
    { type = "number", id = "count", label = "count", value = 3, min = 1, max = 12,
      onchange = function(d, v) d:set("level", v * 8) end },
    { type = "button", id = "reset", text = "reset",
      onclick = function(d) d:set("count", 3) d:set("level", 24) end },
  },
  { type = "slider", id = "level", label = "level", value = 24, min = 0, max = 100 },
  { type = "text", id = "name", label = "name", value = "gallery" },
  { type = "check", id = "shadow", text = "with a shadow", value = false },
  { type = "choice", id = "shape", label = "shape", options = { "circle", "square", "diamond" } },
  { type = "column",
    { type = "color", id = "ink", label = "ink", value = color.rgba(240, 200, 80) },
    { type = "palette", id = "pick", label = "palette",
      colors = { color.hex("#1a1020"), color.hex("#5a3a6e"), color.hex("#c86f8a"), color.hex("#f3d7a6") } },
  },
  { type = "image", label = "image", image = pic },
}

local ok = d:show()
local v = d.values
console.log(ok and "ok" or "cancelled", v.count, v.level, v.name, v.shadow, v.shape)
