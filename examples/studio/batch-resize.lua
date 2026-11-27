-- name: Batch resize
-- description: Resizes every PNG it is given to 32 by 32, saving a copy of each.
-- permissions: read, write
--
-- Saves the result next to each file as name-32.png, leaving the originals alone:
--
--   xd-art-cli script examples/studio/batch-resize.lua icons/*.png
if #arg == 0 then
  console.log("usage: batch-resize.lua file.png ...")
  return
end
local done = 0
for _, path in ipairs(arg) do
  if path:lower():match("%.png$") then
    local doc = app.open(path)
    doc:resize(32, 32)
    local out = path:gsub("%.[pP][nN][gG]$", "-32.png")
    doc:saveCopy(out)
    console.log(path, "->", out)
    done = done + 1
  else
    console.warn("skipped, not a png:", path)
  end
end
console.log(done, "files resized")
