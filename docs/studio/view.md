# View

## Zoom and position

The canvas shows the sprite through a camera: a zoom (screen pixels per sprite pixel)
and the place of the sprite's top left corner (`canvas::Camera`). `to_sprite` turns a
point on the canvas into a sprite position and `to_canvas` the other way. A test takes
points through both at zooms from a quarter to 64 and with offsets on either side of
the canvas, and checks that they come back where they started and that a pixel's
corner maps back to that pixel.
