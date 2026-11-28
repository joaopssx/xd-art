-- name: Automation client
-- description: Drives another running Studio through its automation server: makes a sprite, draws, exports.
-- permissions: fetch
--
-- Turn the automation server on in that Studio (preferences, Experimental), copy its
-- key from the status bar, and give the port, the key and where to export:
--
--   xd-art-cli script examples/scripts/automation-client.lua --allow fetch \
--     PORT KEY C:/temp/from-script.png
--
-- Needs the `fetch` permission and a build with the network (`--features lua-net`);
-- without them it says so and does nothing. See docs/studio/automation.md.

if not net then
  console.warn("this build has no network: build with the lua-net feature")
  return
end
local port, key, out = arg[1], arg[2], arg[3]
if not (port and key and out) then
  console.log("usage: automation-client.lua <port> <key> <file to export>")
  return
end

local id = 0
-- One JSON-RPC call. The bodies are written by hand: Lua has no JSON library here, and
-- these few calls do not need one.
local function call(method, params)
  id = id + 1
  local body = ('{"jsonrpc":"2.0","id":%d,"method":"%s","params":%s}'):format(id, method, params or "{}")
  local r = net.fetch("http://127.0.0.1:" .. port .. "/", {
    method = "POST",
    body = body,
    headers = { ["Authorization"] = "Bearer " .. key, ["Content-Type"] = "application/json" },
  })
  if r.status ~= 200 then error(method .. ": the server answered " .. r.status) end
  if r.body:find('"error"', 1, true) then error(method .. ": " .. r.body) end
  return r.body
end

call("document.new", '{"width":16,"height":16}')
call("document.run", '{"code":"tools:ellipse(2, 2, 12, 12, { filled = true })"}')
call("document.export", ('{"path":%q,"scale":4}'):format(out))
console.log("drew and exported", out)
