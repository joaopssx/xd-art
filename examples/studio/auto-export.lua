-- name: Export the sheet on save
-- description: Each time a sprite is saved, writes its sprite sheet next to it.
-- events: save
-- permissions: write
--
-- Run it once from Studio ("run a script") and allow it always: from then on it starts
-- with Studio, and saving walk.xda also writes walk-sheet.png and walk-sheet.json,
-- every frame in a row.

app.on("save", function(e)
  if not e.path then return end
  -- The file name without its extension: the last dot after the last slash.
  local out = e.path:gsub("%.[^./\\]+$", "") .. "-sheet.png"
  sprite:exportSheet(out, { layout = "row", spacing = 1 })
  print("sheet written:", out)
end)
