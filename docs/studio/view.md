# View

## Zoom and position

The canvas shows the sprite through a camera: a zoom (screen pixels per sprite pixel)
and the place of the sprite's top left corner (`canvas::Camera`). `to_sprite` turns a
point on the canvas into a sprite position and `to_canvas` the other way. A test takes
points through both at zooms from a quarter to 64 and with offsets on either side of
the canvas, and checks that they come back where they started and that a pixel's
corner maps back to that pixel.

Each document keeps its own camera while its tab is open, and gets it back when its tab
is shown again. A new or opened document starts fitted: whole and centered, at a whole
number zoom when it is at least 1. "Fit the sprite in the view" goes back to that, so
it is also the way home. "Center the sprite" (Alt+C) puts it in the middle and keeps
the zoom; "show the sprite at 100%" keeps the middle where it is.

Dragging with Space, or with the middle button, moves the sprite past the edges of the
view, keeping at least 48 logical pixels of it (all of it, when it is smaller) in view
each way, so it can never be lost (`Camera::kept`). The status bar says "crisp" next to
the zoom when it is a whole number of at least 100%, where every sprite pixel covers a
whole number of screen pixels.
