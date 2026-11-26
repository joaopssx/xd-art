-- Lists the layers and frames of the sprite, then names every unnamed layer after its
-- place in the stack. Needs no permission.
console.log("sprite", sprite.width, sprite.height, sprite.mode)
for i, layer in ipairs(sprite.layers) do
  console.log(i, layer.name, layer.kind, layer.opacity, layer.blend)
  if layer.name == "" then
    layer.name = "layer " .. i
  end
end
for _, frame in ipairs(sprite.frames) do
  console.log("frame", frame.index, frame.duration .. " ms")
end
-- Make the top layer the active one and show the last frame.
sprite.layer = sprite.layers[#sprite.layers]
sprite.frame = #sprite.frames
