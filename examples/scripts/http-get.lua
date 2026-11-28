-- name: Palette from the web
-- description: Fetches a .hex palette file (one rrggbb color a line) and adds its colors to the palette.
-- permissions: fetch
--
-- The address is the first argument:
--
--   xd-art-cli script examples/scripts/http-get.lua --on hero.xda --allow fetch \
--     https://example.com/palette.hex
--
-- Needs the `fetch` permission and a build with the network (`--features lua-net`);
-- without the network it says so and changes nothing.

if not net then
  console.warn("this build has no network: build with the lua-net feature")
  return
end
local url = arg[1]
if not url then
  console.log("usage: http-get.lua <address of a .hex palette>")
  return
end

local r = net.fetch(url, { timeout = 10, limit = 64 * 1024 })
if r.status ~= 200 then
  error(("%s answered %d"):format(url, r.status))
end
local added = 0
for line in r.body:gmatch("[^\r\n]+") do
  local hex = line:match("^%s*#?(%x%x%x%x%x%x)%s*$")
  if hex then
    sprite.palette:add(color.hex("#" .. hex))
    added = added + 1
  end
end
console.log(added, "colors added from", url)
