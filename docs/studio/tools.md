# Tools

## Brushes

The brush picker has the built-in shapes (circle, square, a one pixel pen at 45
degrees) at sizes from 1 to 16, and custom brushes made from the selection or from
what is drawn on the active layer.

A custom brush is either a **shape**, painted in the current color like any brush, or a
**colored** brush that keeps the pixels' own colors (`Mask::from_colors`). A colored
brush paints in one of two ways:

- **original**: every pixel in the color it had when the brush was made;
- **tinted**: every pixel in the current color, as light or dark as the brush's own
  pixel was. The brush's lightest pixel paints the current color itself, a pixel half
  as light paints it at half the light, and transparency is kept.

Mirrored and wrapped copies of a dab take the color of the brush pixel they come from.
Where dabs of one stroke overlap, the first dab's pixel stays, as with every brush. In
an indexed or gray sprite each color becomes the nearest the sprite can hold.

In Studio the brush picker makes them: "new brush from the selection or the layer"
makes a shape brush; "colored brush, original colors" and "colored brush, tinted" make
a colored brush from the selected pixels of the active layer as they look (the whole
cel without a selection). Each brush is shown in the picker as a small picture, colored
brushes in their own colors and tinted ones as shades. Custom brushes last while Studio
is open.

## Spray

The spray drops random dots inside a circle around the pointer, a set number per dab,
spread evenly over the area. A pointer moved fast reports points far apart, so the
spray puts dabs along the way, one every radius, and a quick sweep leaves no gaps
(a test sweeps 40 pixels at radius 3 and finds dots near every stretch). With a speed
set, it keeps spraying where the pointer rests: so many dabs a second, counted in
thousandths so short waits add up. "Same dots every time" fixes the seed, so a stroke
gives the same dots again, which keeps scripts and tests repeatable.

In Studio the spray's options are its radius, dots per dab, "dabs a second at rest"
(0 to 100, 20 at first; 0 sprays only while moving), and "same dots every time", which
shows a seed to step through. While the spray is down a timer every 50 ms adds what
the rest is owed.

## Eraser

The eraser makes pixels transparent, or the background color in an indexed sprite
without a transparent index; on the background layer it paints the sprite's
background color. **Only this color** erases just the pixels of exactly the current
color (the background color with the second button) and leaves every other pixel.
Erasing never creates or grows a cel, keeps to the selection, and a locked layer
refuses to start; tests check all three for both kinds of erasing.

In Studio the eraser's options are "all visible layers" and "only this color".

## Picker

The picker takes the color under the pointer into the current color (the background
color with the second button). Its three buttons in the options bar each go to the next
choice when clicked, and are kept with the tool:

- where it reads: from what is seen (the default), from this layer only, or from all but
  this layer, everything shown composited without the active layer;
- what it takes: color and alpha (the default), the color keeping the current alpha,
  or the alpha only, keeping the current color;
- how much: one pixel, or the average of the 3 by 3 or 5 by 5 square around it, to get
  the color in the middle of noisy pixels. The average weighs each pixel's color by its
  alpha, so transparent pixels do not darken it, and pixels past the sprite's edge are
  not counted. In an indexed sprite an average is usually not a palette color, so it
  becomes the closest one, and the options bar says so while an average is chosen.

Reading what is seen composites only the square it needs (`xd_art_paint::pick`), not
the whole frame. A test checks averages over a known area from each source, at a
corner, and in an indexed sprite.
Holding Alt turns the pencil, eraser, spray, bucket and smudge into the picker for a
press, and back when Alt is let go; shapes keep Alt for drawing from the center and
selections for taking away. While picking, a loupe in the canvas's top-right corner
shows the 9 by 9 pixels around the pointer, ten times larger, with the picked pixel
outlined and its value written under it. It sits in the corner rather than at the
pointer so it never hides what is being picked.

## Zoom

Zoom steps go 0.05 to 1 in fractions and whole numbers from 1 to 48, so every sprite
pixel is the same size on screen. Holding Ctrl and Space and dragging draws a box; let
go and the view shows that box as large as fits, centered, at a whole number zoom (at
most 48). A box smaller than four screen pixels zooms one step in at that point
instead. Space alone still pans.

While zooming the canvas rebuilds its tiles at the new size rather than stretching the
old ones for a moment: stretching on the GPU would blur the pixels, which the canvas
avoids everywhere (see the 2026-11-14 entry in `docs/decisions.md`).

## Fill

The bucket's options are the tolerance, "connected only", "what is seen" (compare the
visible image rather than the active layer) and "stop at cells of": a cell size in
pixels, 0 for none, so a fill stays inside one square cell of that size, counted from
the sprite's corner. The ink applies as with any tool, so the pattern ink fills with a
dither pattern.

## Shapes

While a line is dragged the status bar shows how many pixels it has, its run and rise,
and its angle in degrees, counterclockwise from the right; Shift snaps it to the angles
pixel art likes (straight, diagonal, 2:1). While a rectangle or ellipse is dragged it
shows the box's width and height.

The polygon tool adds a corner per click; clicking the first corner or pressing Enter
draws it, and Backspace takes back the last corner (with none left, the polygon is
dropped). The same goes for the polygon selection. "Fill where it crosses itself"
switches a filled polygon from the even-odd rule to the nonzero rule, so the middle of
a star drawn in one go is filled too.

## Blur and jumble

Two retouching brushes work on the pixels already on the layer, one dab per pixel
along the stroke, inside the canvas and the selection (`crates/xd-art-paint/src/retouch.rs`):

- **Blur** makes every pixel under the brush the average of itself and its eight
  neighbours, all read before the dab writes anything, weighted by alpha so a color
  next to clear pixels keeps its color and loses alpha instead of darkening. In an
  indexed sprite the average becomes the closest palette color.
- **Jumble** shuffles the pixels under the brush among themselves (every order equally
  likely). Afterwards the layer holds exactly the same values, only moved: no color is
  added or lost in any mode, which a test checks in RGBA and indexed sprites. The same
  seed gives the same result.

Each stroke is one undo step, and a locked layer refuses to start one.

In Studio blur and jumble are modes of the smudge tool: its options are "smudge" (with
its strength), "blur" and "jumble". Escape during a spray, smudge, blur or jumble stroke
now puts back everything the stroke changed and leaves no undo step; before, only
pencil strokes and moves were taken back, and the other strokes left their step open.

## Each tool's own options

Every tool that draws with the brush (pencil, eraser, smudge, line, rectangle, ellipse,
polygon and the others) keeps its own brush: leaving a tool remembers its brush's shape
and size, and coming back brings them back, so a one pixel pencil and an eight pixel
eraser stay that way however often the tools are switched. A tool not used yet starts
from the default brush. The other options were already each tool's own. Custom brushes
and the kept brushes last while Studio is open.

When any of the current tool's own options differs from its default, the option bar
ends with "reset this tool", which puts that tool's options (and its brush, for brush
tools) back as they were at first and leaves colors, inks, symmetry and other tools
alone.

The outline of the brush under the pointer is worked out once per brush and then only
moved to the pointer on each redraw, instead of rebuilding the brush's mask every
frame; a test checks the moved outline equals the outline drawn in place. Strokes
already build the mask once when they start.

A colored brush's picture is anchored either to each **dab**, where every dab paints
the picture as it is around the pointer, or to the **canvas**, where the picture repeats
over the sprite from its corner and each dab only uncovers the part under it. Anchored
to the canvas, overlapping dabs and separate strokes join without seams, like painting
with a pattern; a pixel where the picture has a hole is left as it is. A test paints a
two by two checker in overlapping dabs at two spacings and finds an unbroken checker,
while anchored to each dab the overlaps break it.

In Studio, "pattern from the canvas" appears in the option bar while a colored brush is
in hand and switches its anchor; a brush from the selection of a seamless tile then
paints that tile as a pattern.

## Steadier strokes

Freehand strokes can follow the pointer at a distance instead of sitting on it
(`crates/xd-art-paint/src/stabilize.rs`):

- **Smooth**: each move the brush goes part of the way toward the pointer, by a lag of
  0 to 95 percent, averaging out the shake of a hand or a mouse. When the stroke ends,
  the brush catches up to where the pointer was let go, so the stroke ends there.
- **Rope**: the brush is pulled by a rope of a set length. While the pointer moves
  within that length the brush stays still; past it, the brush follows at the rope's
  length. Wobbles smaller than the rope draw nothing, and the stroke ends where the
  brush is.

Tests feed a line shaking up and down by two pixels: with a lag of 80 the drawn line
shakes by under one and a half, more lag shakes less, and a rope of four draws it
straight.

In Studio the pencil and eraser have "smoothing" (lag 0 to 90 percent, in tens) and
"rope" (0 to 32 pixels) in their options; setting one turns the other off, and 0 draws
on the pointer. A test drags a pencil with a rope of three through small wobbles and
finds only the first dab drawn, and checks a smoothed stroke still reaches where it was
let go with no gap on the way.

## Brush files

A custom brush can be saved to a PNG and opened again (`crates/xd-art-fmt/src/brushfile.rs`).
The picture is the brush itself: a colored brush in its own colors, a shape brush as
black where it covers and clear elsewhere. An `iTXt` chunk with the keyword
`xd-art-brush` holds its settings as `key=value` lines: `version`, `kind` (`colored`
or `shape`), `tinted`, `center` (the pixel under the pointer) and `name`, in UTF-8.
Unknown keys are ignored. Any other PNG opens as a colored brush made of its drawn
pixels, trimmed to them. Brushes larger than 256 pixels on a side, files with nothing
drawn and damaged files are refused. Tests save colored and shape brushes and read
back the same brush and name, including a name outside Latin-1.

In Studio the brush picker has "open a brush file", which makes the PNG chosen the
brush in hand and adds it to the picker, and, while a custom brush is in hand, "save
this brush", which asks where to save it (next to the open sprite at first) and names
it after the file. Reading and writing happen off the interface thread.

## Brush slots

Nine slots keep brushes at hand (`crates/xd-art-gui/src/studio/slots.rs`). The digits
1 to 9 put the brush of that slot in hand; Shift with a digit keeps the brush in hand in
that slot, unless the slot is locked. The option bar of tools that draw with the brush
shows the slots: a click on one uses it, pressing on one and letting go on another
swaps them (locks move with them), and the mark at each slot's end locks or unlocks
it. The slot holding the brush in hand is outlined. Slots last while Studio is open.

## The right button

With the pencil, eraser, spray, bucket and smudge, the right button does one of three
things: draws with the **background color** (the default), **erases** with the tool's
brush (the pencil becomes the eraser for that press; other tools erase with their own
shape), or **picks** the color under the pointer into the background color. The option
bar shows the current choice, "right: ..."; a click changes it for this tool only, and
Shift with a click changes it for every tool, clearing the per tool choices. A tool set
apart from the default shows its choice brighter. "Reset this tool" puts the tool back
on the default.

A dab always covers the pixel under the pointer. An even sized pen's middle falls
between pixels, and for a 45 degree pen of size 2 the cell under the pointer was off
the line, so clicking drew the two pixels beside it; such a pen is now anchored on its
nearest drawn pixel. A test draws a real dab for the circle, the square and pens at 0
and 45 degrees at every size from 1 to 16, and checks that it covers the clicked pixel
and that its edge is exactly the cursor outline.

## Inks in Studio

The ink picker lists simple, blend by alpha, keep alpha, "keep color, copy alpha",
shade, replace color and pattern. With shade, the ramp is set by its first and last
palette entries, or with "from the current to the background color", which takes the
palette entries nearest those two colors.

One ink serves every tool unless "each tool keeps its own ink" is on in the ink
picker; then leaving a tool remembers its ink and coming back brings it back, and a
tool not used since starts with the simple ink. Turning it off keeps the ink in hand
for every tool. A test switches between the pencil and the bucket with different inks
and checks each comes back.
