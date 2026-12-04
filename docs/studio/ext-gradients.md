# Gradients

Gradients made of color keys, the shapes they are drawn in, gradient maps, outlines
and gradients over time. Studio's older gradient tool (two colors or a palette ramp,
in bands) is in `tools.md`; this page is about the keyed gradients.

## Keys and color spaces

`xd_art_core::gradient::Gradient` is a list of keys, each a color at a position from 0
to 1, kept in order. Before the first key the gradient is the first color, after the
last the last one, and a position on a key is that key's color exactly. Between two
keys the colors mix in a chosen space:

- RGB, the stored numbers straight, what most programs do;
- linear light, the sRGB curve taken off first, which keeps the middle of a ramp from
  going dark;
- CIELAB or Oklab, straight lines in spaces made to look even;
- LCH, where lightness, chroma and hue move each on their own and the hue goes the
  short way round, the long way, clockwise or counterclockwise. A gray end takes the
  other end's hue, so a ramp to white does not turn through other hues.

Alpha mixes straight. Keys can be added, moved (they stay in order) and removed down
to the last one. The tests check that the ends are exact in every space, that one key
gives one color everywhere, that a gradient read backwards is its mirror within a
step, that editing keeps them in order, and that the hue paths give different middles.

## Easing between keys

Each key says how the segment after it moves toward the next key: evenly, smooth
(slow at both ends), in (slow at the start), out (slow at the end), or step, where the
key's color holds right up to the next key, which gives hard bands. The ends of a
segment stay exact whatever the easing, which a test checks along with step holding
and "in" being darker in the middle of a black to gray segment.

## The gradient editor

"Gradient editor" in the command palette opens the gradient the gradient tools use, on
a bar drawn from the gradient itself with a marker for each key. Dragging a marker
moves its key (keys stay in order, so one dragged past another trades places), a
double click on the bar adds a key in the foreground color, and a right click on a
marker removes it (the last key stays). The chosen key's position can be typed in
percent, it can take the foreground color, and its easing is chosen next to it. The
color space is chosen for the whole gradient.

Gradients are kept by name with "save as...", in `gradients.json` next to the config
file, read when the editor opens; a click on a saved one makes it the gradient being
edited, which every gradient tool then uses. Saving under a name already there
replaces it. A test checks that a gradient goes through its JSON and back unchanged,
and that a file with bad values reads as the defaults instead of failing.

## Linear, radial and conic fills

`xd_art_paint::gradfill` fills with a keyed gradient in one of three shapes, giving
each pixel's center a position along the shape:

- linear: from the start point (0) to the end point (1), the same across the line;
- radial: from the center (0) out to an ellipse with two radii (1); equal radii make a
  circle;
- conic: round the center from a start angle once round, counterclockwise or
  clockwise (angles in degrees, 0 pointing right and growing counterclockwise, as on
  paper).

Past either end a plain fill holds the end colors. Tests check the linear direction and
that it is constant across, a circle and an ellipse, and the conic start and direction.

### Repeating, bands and dithering

Past the ends a fill can hold the end colors, start again (repeat) or go back and forth
(mirror). With steps set to 2 or more the gradient is cut into that many flat bands,
which is what pixel art usually wants; between two bands the pixels can be dithered
with a Bayer matrix of the color reduction's sizes or with seeded noise, the intensity
saying how far into a band the pattern reaches (0 gives hard edges). A test checks the
wrapping, that four steps give exactly four colors, and that a dithered fill is the
same every time, uses only band colors and differs from the hard one at the edges.

## The gradient fill dialog

"Gradient fill" in the command palette picks the gradient tool and opens the dialog.
While it is open, the gradient tool's drag on the canvas does not draw the old two
color gradient: it places the fill's two points, the start and end of a linear fill,
or the center and an edge point of a radial (circle), ellipse (the drag's width and
height as radii) or conic one (starting toward the edge point). The fill is drawn live
while the drag moves, using the gradient editor's gradient, and the drag's line shows
on the canvas as a handle. Dragging again after the fill is made moves the points and
redraws it, as do changes to the shape, repeat, bands, dither and its reach.

The fill goes on a new layer above the active one by default, or onto the active layer,
and only inside the selection when there is one. Each redraw replaces the last, so the
fill is always one undo step; "done" keeps it, "cancel" takes it back. A test checks
the shape each kind of drag makes.

## Gradient maps

`xd_art_paint::gradmap` rewrites colors from one channel: each pixel takes the
gradient's color at the position given by its perceptual lightness (Oklab L), the
average of red, green and blue, red, green or blue alone, or alpha, optionally
inverted. That gives a whole scene a mood, or recolors a sprite along a palette ramp.

- Keep alpha: the pixel's own alpha is kept (times the gradient's).
- Keep lightness: only hue and chroma come from the gradient and each pixel keeps its
  Oklab lightness, a recolor that does not change how light anything looks.
- Snap to the palette: every result becomes the nearest palette color. Indexed sprites
  always get palette colors.

Clear pixels stay clear unless alpha is the channel read. It runs as one undo step on
the chosen layers and frames, inside the selection. Tests check that black and white
land on the ends (and swap when inverted), clear pixels, reading one channel, keeping
alpha and lightness, and snapping.

"Gradient map" in the command palette opens the dialog: the channel read, invert,
keep alpha (on to start), keep lightness, snap to the palette and every frame, applied
to the active layer with the gradient editor's gradient, one undo step per apply.

## Gradient outlines

`xd_art_paint::gradoutline` draws an outline around everything that is not clear, its
color changing with the distance to the shape: the ring nearest the edge takes the
gradient's start and the farthest its end. Settings:

- width, 1 to 64 rings;
- outside (around the shape), inside (within its edge, the canvas border counting as
  clear) or centered (half each way, the extra ring outside);
- the distance, which sets the corners and the neighbourhood: Manhattan steps only
  across and down (the 4-neighbourhood, diamond corners), Chebyshev counts a diagonal
  step as one (the 8-neighbourhood, square corners), Euclidean measures straight (round
  corners).

It goes onto a new layer called "outline" above the layer by default, so it can be
hidden or removed, or baked into the layer itself, inside the selection, as one undo
step. Tests check that a single pixel gets a symmetric ring of exactly the width with
the gradient's ends at the nearest and farthest rings for every distance, that one ring
is 8 pixels for Chebyshev and 4 for Manhattan, that an empty picture gets nothing, that
an inside outline of a full square is its border, and that the new layer undoes in one.

"Gradient outline" in the command palette opens the dialog: width, corners (square, 8
neighbours; diamond, 4 neighbours; round), outside, inside or centered, bake into the
layer, and every frame. It outlines the active layer with the gradient editor's
gradient, and the new outline layer becomes the active one.

## Gradients over time

`xd_art_paint::timegrad` gives each frame of a range one color from a gradient, by its
place in the range: frame `i` of `n` sits at `i / (n - 1)`, so the first frame takes
the first key and the last frame the last. Looping goes there and back, the middle
frame at the far end and the last back at the start, so an animation that repeats has
no jump. Each frame's color then:

- fills the frame (inside the selection);
- tints what is drawn there with any layer blend mode and an opacity, clear pixels
  staying clear and alpha kept;
- or replaces one exact color.

The whole range is one undo step called "time gradient". Tests check that in five
frames the first takes the first key and the last the last, that it undoes in one,
the looping positions, and the tint and replace rules.

"Time gradient" in the command palette opens the dialog on the active layer: the range
(every frame, the frames marked in the timeline, or any tag, with the frame count
shown), what the color does (fill; tint with any of the layer blend modes and an
opacity, multiply to start; or replace the background color), and looping back to the
start. It uses the gradient editor's gradient.
