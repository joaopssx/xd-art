# Drawing and compositing

`crates/xd-art-paint` draws on a sprite and turns its layers into one picture. It knows
nothing about windows; the interface turns pointer events into calls here. The
algorithms are the classic published ones, written for xd-art (see
[../clean-room.md](../clean-room.md)).

## Compositing

Layers are drawn bottom to top, each blended onto what is below with its blend mode and
its opacity times its cel's opacity. A group is composited on its own first and the
result blended as one layer, so a group in multiply mode multiplies its whole content.

The blend modes use the standard separable formulas with straight alpha. With `s` the
layer's pixel, `b` the pixel below and `B` the mode's formula:

```text
a = as + ab (1 - as)
c = (as (1 - ab) cs + as ab B(cb, cs) + (1 - as) ab cb) / a
```

Where nothing is below, the layer shows as it is; where the layer is transparent, the
bottom shows as it is. The modes are normal, multiply, screen, overlay, darken,
lighten, addition, subtract, difference, color dodge, color burn, hard light, soft
light and exclusion, with the formulas of the W3C compositing specification, and its
four non-separable modes: hue, saturation, color and luminosity. Those work on the
three channels together: the spec's lightness is `0.3 r + 0.59 g + 0.11 b`, its
saturation the largest channel minus the smallest, and a color pushed outside the
range is pulled back toward its lightness. Tests check hand worked values for the
newer modes, and each mode has a reference image.

Display is always RGBA. When a result has to go back into the sprite's own mode
(merging layers, flattening, exporting an indexed PNG):

- **Gray** comes back exactly: every formula works per channel, so equal channels stay
  equal.
- **Indexed** keeps the index of every pixel that comes plainly from one layer (normal
  mode, full opacity for the layer, its groups and its cel, and an opaque palette
  color), even when the palette has the same color twice. Anywhere else the blended
  color takes the closest palette color.

### Updating only what changed

A `View` keeps one frame composited and redoes only the rectangles edits report.
Nearby rectangles merge as they come in, so a stroke of hundreds of dabs becomes a few
rectangles. Measured with `cargo bench -p xd-art-bench --bench studio` (four full RGBA
layers, two blended; machine in `docs/performance.md`):

| sprite | whole frame | one 16x16 dab |
|---|---|---|
| 256x256 | 2.94 ms | 10.1 µs |
| 1024x1024 | 47.2 ms | 10.1 µs |

### Onion skin

Frames before the current one show tinted red, frames after it blue, under the current
frame. The nearest one is the most visible and each further one fades by the same step.
It is drawn inside the area being recomposited only, so its cost is that area times the
number of frames shown.

## Strokes

A stroke runs from pointer down to pointer up and is one undo step. Pointer positions
come in far apart when the hand moves fast; each is joined to the last with a line and
the brush stamped on every pixel of it. A pixel changes at most once per stroke, so inks
that look at the old value do not build up where dabs overlap. Everything a stroke sets
stays on the canvas and inside the selection, and a locked layer refuses to start one.

- **Brushes**: circle, square, an angled one pixel line, or a custom shape taken from the
  selection or from what is drawn in an image. Circles stay round and symmetric at every
  size from 1 to 64: each size is larger than the one before, touches all four sides of
  its box and has one run per row. Small circles are trimmed so they read as round
  rather than square (size 3 is a plus), which leaves them under the true circle's area
  (size 6 by 15%); from size 10 up they are within 10% of it, the worst being size 13.
- **Lines** have one pixel per step along the longer axis. The first half takes the
  nearest position on the shorter axis, a tie going toward the start, and the second
  half is the first turned half round about the middle, so a line steps the same from
  either end and looks the same drawn backwards. Bresenham's line, used before, rounds
  every tie the same way, and on 2000 random lines a test found 260 whose steps were
  uneven toward one end; the new line has none (only the two middle steps may differ,
  when the middle falls between pixels). Snapping (Shift) picks the closest of the
  angles pixel art likes: straight, diagonal, and the 2:1 steps.
- **Pixel perfect** (one pixel brushes): when the last three pixels of a freehand line
  make an L, the middle one is put back, leaving a clean diagonal step. A pixel the
  stroke already passed earlier stays drawn: before, crossing an earlier part of the
  stroke at an L put that pixel back too and cut a hole in it, which a test of 400
  random self-crossing scribbles found in 386 of them; now each draws exactly the
  pixels left on its path.

## Inks

The ink decides what each touched pixel becomes:

| ink | result |
|---|---|
| simple | the color, alpha included |
| alpha | the color laid over the pixel by its alpha |
| lock alpha | only drawn pixels change, keeping their alpha: the color is copied, the alpha stays |
| copy alpha | each pixel keeps its color and takes the drawing color's alpha; in an indexed sprite a clear color makes drawn pixels transparent and an opaque one leaves them |
| erase | transparent, or the background color in an indexed sprite with no transparent index |
| shade | one step along a ramp of palette colors, lighter or darker; pixels not on the ramp stay (in RGBA and gray the closest ramp color is the start) |
| replace | only pixels of one value change |
| pattern | the color where the dither matrix is under the density, another color or nothing elsewhere |

The pattern ink uses the same Bayer and clustered dot matrices as the conversion engine.
The pattern is fixed to the canvas, so two strokes that meet line up.

A test runs every ink in the three color modes over every pair of pixel and drawing
color from a small palette: each result is a value the sprite can hold, the plain inks
leave a pixel drawn over with its own color as it was, and the erasers only ever leave
the eraser's value or the pixel. Copy alpha leaves an already clear indexed pixel as
it is rather than giving it the background color.

The eraser can work on every visible layer at once. Erasing never creates or grows a
cel.

## Fill

The bucket is a scanline fill: the whole run of matching pixels on a row, then the rows
above and below. It is four-connected, or global (every matching pixel). It compares the
layer, where tolerance 0 compares exact values so duplicate palette colors stay apart,
or the visible image. Fills stay inside the selection and use the ink, so a pattern ink
fills with a dither pattern. With a cell size set, a fill also stays inside the grid cell it
starts in, cells counted from the sprite's corner, as if the grid lines were walls;
this holds for global fills too.

## Shapes

- **Rectangles**, with optional rounded corners of a whole number radius.
- **Ellipses** with the midpoint algorithm: one quarter computed and mirrored, so every
  ellipse is symmetric and fills its box exactly. A test checks every size from 1x1 to
  23x23.
- **Polygons**, closed, filled on pixel centers with the outline always included, by
  one of two rules: **even-odd** (inside when a ray crosses the outline an odd number of
  times) or **nonzero** (inside when the outline winds around the pixel at all). They
  differ only where the outline crosses itself; a test checks that the middle of a
  five-pointed star is empty with the first and full with the second. A freehand contour is a polygon with a corner per pointer position.
- **Curves**: cubic Bézier, split with de Casteljau's construction until each piece is
  under a pixel, joined with lines and thinned at L turns.
- **Gradients**, linear or radial, in a set number of flat bands, between two colors or
  along a palette ramp, with the engine's ordered matrices dithering between bands.

Drags can be kept square and start from the center.

## Spray and smudge

The spray drops dots evenly over a circle. With a fixed seed the same stroke gives the
same dots, which keeps scripts and tests repeatable.

Smudge drags color along the stroke: each pixel mixes with what the brush carries and
the brush picks some of it up. In RGBA and gray the mix is weighted by alpha, so color
fades out instead of turning dark. In indexed sprites a pixel either takes the carried
index or stays, so smudging never invents colors that are not in the palette.

## Symmetry and tiling

Strokes mirror every pixel they set across a vertical axis, a horizontal one, both, or
around a center in 2 to 32 copies. Axes sit on pixel edges or centers. Tiled drawing
brings pixels drawn past one edge back in from the opposite edge, for textures that
repeat without seams. Both happen inside the stroke, so every tool that draws through a
stroke has them.

In Studio the options bar sets the axes: they start through the middle of the sprite
("center"), move a pixel at a time with the axis steppers, go through pixel centers
instead of edges (so an odd width has a middle column of its own, and an even one has
none doubled), or go through the middle of the view with "center of the view"
(`Symmetry::around`), for working on one part of a large sprite. The axis is drawn
across the canvas; it is moved with the steppers rather than dragged, since a press on
the canvas draws. Tests check that 2 and 4 radial copies are exact half and quarter
turns, so every pixel of a square, odd or even, is some pixel's turn, and that a stroke
mirrored left-right, top-bottom or both, on an even and an odd width, gives a picture
exactly equal to its own mirror image, as one undo step.

## Selections and transforms

Selections are made as rectangles, ellipses, lassos and polygons, with the magic wand
(the fill's search, ignoring the current selection) or by color. The outline comes as
joined segments, so the interface can draw a moving dashed border without walking the
whole mask every frame.

Selected pixels can be lifted off the layer and float while they are moved, flipped,
turned by quarter turns or any angle, and scaled. The layer does not change until they
are put down, so the floating pixels can be shown on top as a preview; moving is one
undo step, and cancelling puts everything back. They can also go onto a new layer.

## Scaling

- **Nearest neighbour**, any size.
- **Scale2x** (AdvMAME2x): each pixel becomes four, and a corner takes its two
  neighbours' color when they agree and the shape is not a straight edge.
- **EPX**, the older description of the same idea. Both are implemented from their
  usual descriptions; written out they give the same pixels, which a test checks on
  random images.

4x and 8x apply the doubling two and three times. They only ever pick colors that are
already there, so they work the same on indices, grays and RGBA.

## Tests

Each module has unit tests that draw small cases and compare them as text. The
compositing has reference images in `crates/xd-art-paint/tests/golden` (every blend
mode, nested groups, onion skin, indexed and gray), all synthetic; a failure reports how
many pixels differ, by how much and where, and `scripts/bless-paint-goldens.sh` rewrites
the references after a deliberate change.

## Pressure

A stroke can be drawn from samples that each carry a pressure from 0 to 1
(`pressure::draw`). The response sends pressure through a curve, the same monotone
curve as the color curves, and then into the brush size (from 1 pixel up to the
brush's own size), the opacity (from clear up to the color's alpha, in RGBA sprites),
or both. The whole stroke is one undo step, and since every sample keeps its pressure,
the same samples always draw the same stroke. Tests check the mapping, a softer curve,
and that a stroke pressed harder toward its end comes out thicker there, the same both
times it is drawn. gpui does not report pen pressure (`docs/decisions.md`).

Without pen pressure, pressure can come from speed (`pressure::Speed`): each point's
pressure follows how fast the stroke moves, full when still and down to 0.2 at 2 pixels
per millisecond and faster, moving a third of the way at each point so a jerk of the
hand does not jump the size. In Studio, "thinner when fast" in the options bar of the
pencil and the eraser (with a brush larger than one pixel, and the advanced options
shown) turns it on; it is off by default, and the stroke is still one undo step. A test
checks that a slow start stays heavy, a fast end gets light, and no step jumps.
