-- Makes a drop shadow for the active layer: a copy of it right below, every pixel turned
-- into a half transparent dark color, moved two pixels right and down. Works on every
-- frame at once and is one undo step. Needs no permission.
local layer = sprite.layer or sprite.layers[#sprite.layers]
if layer.kind ~= "image" then
  error("pick an image layer for the shadow")
end
local shade = color.unpack(color.hex("#1a1020"))

-- The place of `l` among the layers next to it (its group's, or the top level's),
-- counted from 1 at the bottom, which is what moveTo takes.
local function place(l)
  local siblings = {}
  if l.parent then
    siblings = l.parent.children
  else
    for _, x in ipairs(sprite.layers) do
      if x.parent == nil then siblings[#siblings + 1] = x end
    end
  end
  for i, x in ipairs(siblings) do
    if x == l then return i end
  end
end

app.transaction("drop shadow", function()
  local shadow = layer:duplicate()
  shadow.name = layer.name .. " shadow"
  -- The copy lands right above the layer; taking the layer's place puts it below.
  shadow:moveTo(place(layer), layer.parent)
  for _, frame in ipairs(sprite.frames) do
    local cel = shadow:cel(frame)
    if cel then
      local img = cel.image
      local w, h = img.width, img.height
      local px = img:read(0, 0, w, h)
      for i, v in ipairs(px) do
        local a = color.unpack(v).a
        px[i] = color.rgba(shade.r, shade.g, shade.b, a // 2)
      end
      img:write(0, 0, w, h, px)
      cel.image = img
      cel.x = cel.x + 2
      cel.y = cel.y + 2
    end
  end
  console.log("shadow made for", layer.name)
end)
