-- Selects a frame two pixels wide around the edge of the sprite: everything, minus the
-- inside. Needs no permission.
app.transaction("select the edge", function()
  sprite.selection:all()
  local w, h = sprite.width, sprite.height
  if w > 4 and h > 4 then
    sprite.selection:rect(2, 2, w - 4, h - 4, "subtract")
  end
end)
local b = sprite.selection.bounds
if b then
  console.log("selected", b.x, b.y, b.width, b.height)
else
  console.warn("nothing is selected")
end
