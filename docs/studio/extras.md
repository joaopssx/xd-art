# Extras

Ideas beyond the extensions. Each section says what was already there when the idea
came up (has, partial or missing) and what it added.

## Pixel art rotation

Was partial: Studio already turned the selection or the cel by any angle with two
methods side by side in the rotate dialog: nearest neighbour, and xd-art's own pixel
art method (`scale::rotate_clean`), which enlarges four times with Scale2x done twice,
turns there and brings each 4x4 block back to the drawn value seen most often in it
when it covers a quarter of the block, so a one pixel line (a four pixel band at that
size) does not break apart, and no new colors appear.

Added:

- A multiple of 90 degrees is now an exact quarter turn in the pixel art method too,
  so four of them give the image back pixel for pixel (before, the enlarging and
  reduction could move details at exact quarters).
- `scale::rotate_same_size` turns around the canvas center keeping the canvas size,
  cutting the corners that leave it.
- `RotateBy` for scripts and the command line, on the active layer in the frame shown
  or every frame, `method` `pixelart` (the default) or `nearest`:

      app.command('RotateBy', { degrees = 30, all = true })
      xd-art-cli command RotateBy degrees=30 sprite.xda

  On a canvas that is not square, a quarter turn cuts what leaves the canvas, so only
  half turns come back exactly there.

Tests: four clean quarter turns give the image back; a one pixel line going down to
the right, turned 45 degrees, stands upright in one piece with no gap along it and
about the diagonal's length; same size turns; and the script command.

The rotate dialog gained a compare view: "compare with a divider" shows both results
in one larger box, nearest neighbour left of a divider and pixel art right of it, both
placed the same way so details line up; dragging in the box moves the divider. Buttons
under it pick the method to apply, as the side by side cards do. The angle steps now
include exact quarter turns (-90 and +90) next to -15, -1, +1 and +15. Not seen
running: the dialog compiles and its state is tested, the drawing was not looked at.

## Locked ramps

Was partial: the shade ink already stepped along a ramp, but only a contiguous range
of palette indices set by its two ends.

`xd_art_core::ramps` adds named ramps of any palette indices in any order, darkest
first; a color can be in more than one. Stepping goes along the ramp and holds at its
ends; a color not in the ramp is not in it. A document keeps its ramps in its metadata
under `xd-art.ramps` as one line, `name=1,2,3;other=7,4,9`, so they are saved with it
without a new part of the file format. Tests check that lightening a color in the
middle gives the next one and the end stays, stepping back, the text form (names lose
`=`, `;` and line breaks; parts that do not read are skipped), toggling an index in and
out, and following a palette change.

The shade ink follows a locked ramp with the new `Ink::ShadeAlong`: each stroke moves a
pixel one step along the ramp's indices in their order (lighter toward the end, darker
toward the start), holding at the ends; a pixel whose color is not in the ramp stays
(in RGBA and gray sprites the closest ramp color is the starting point, as with the
range). The shade options in the inks panel list "the range" and every ramp of the
document: picking one makes shading follow it. "New ramp from the range" turns the
current range into a ramp; with a ramp picked, "current color in or out" adds the
foreground color's palette entry at the ramp's end or takes it out, and the ramp can be
renamed and removed. Each change to the ramps is one undo step. A test checks that
shading along a ramp of indices 6, 2, 4 takes 2 to 4, holds at 4, goes back to 6, leaves
a color outside the ramp, and that an empty ramp changes nothing; every ink is also
checked to give valid values in every color mode.

## Brush that follows the ramp

Was missing: speed only changed the brush size (pressure from speed).

`xd_art_paint::rampbrush` picks each point's color from a ramp of palette colors instead
of fading with transparency. The driving value, 0 to 1, is the stroke's speed (slow is
the ramp's start, fast its end), the pressure (light is the start), or the distance
travelled (once along the ramp every so many pixels, then again). It goes through a
response curve (the color curves' kind of curve) and is squeezed between a low and a
high limit before it picks the entry. Pen pressure is not reported by the framework yet
(`docs/decisions.md`), so without it the pressure mode uses pressure made from speed;
that decision is the same as for the pressure brush. Tests check that the picks span
the ramp, that the limits cut its ends off, that the curve shapes the value, that
standing still gives the start and fast strokes the end, that the distance mode goes
round, and that a given pressure picks the matching end.

"Ramp brush" in the command palette opens its dialog: "strokes follow the ramp" turns
it on for freehand strokes (not the eraser), along the locked ramp shading follows or,
without one, the shade range. It sets what drives it (speed, pressure, or distance with
the pixels per pass), the response curve (even, ease in, ease out, smooth, drawn as a
row of bars) and the lowest and highest places used. Each point of the stroke sets the
drawing color; the stroke is still one undo step. An interaction test draws a stroke
with the distance mode on an indexed sprite and checks that it is one undo step, that
every pixel is one of the ramp's colors and that the color moved along it; another
checks that the curves keep their ends and bend as named.

## Angle and length while drawing lines

Was partial: the status bar showed a line's pixel count, run and rise and angle, and
Shift snapped lines to the horizontal, vertical, diagonal and 2:1 directions.

Added: `line::readout` measures a line (pixels drawn, center to center length, run,
rise and the angle counterclockwise from the right), used by the status bar and by a
small label that now follows the end of a line while it is dragged, with its angle and
pixel count, just below and right of the end so it does not cover it. A test checks the
numbers for a 2:1 line (26.565 degrees), a single point and a line straight down. Not
seen running: the label compiles, its placement was not looked at.

Line angle locks: `line::snap_to` locks a line to any list of angles from 0 to 90
degrees, each used in all four quarters. An angle with a small whole number step (up to
8 by 8, within a hundredth of a degree) ends on a whole number of those steps, so 26.565
degrees draws exact 2:1 stairs and 63.435 exact 1:2 ones; any other angle ends on the
pixel nearest its direction. The default list is the one Shift used before (flat, 2:1,
the diagonal, 1:2 and upright), so nothing changes until it is edited. "Line angles"
in the command palette opens a dialog to type the list (numbers separated by commas,
spaces or semicolons; anything outside 0 to 90 is left out) or take a preset: the pixel
art angles, every 15 degrees, or only flat, upright and diagonal. The list is kept in
the preferences (an older file gets the defaults).

Tests: a lock at 26.565 degrees ends on 2:1 steps in every quarter and draws rows of two
pixels (with an odd count the line's single pixel sits in the middle, as `line` keeps
every line symmetric); the default list matches the old snapping; any other angle lands
near it; the text reads back; and the preferences keep the list and give older files
the defaults.

## Perspective guides

Was missing. `xd_art_doc::perspective` adds perspective guides to the document: one
vanishing point, two on the horizon, or the horizon alone, with whether they are shown
and whether lines snap to them. Points are in sprite pixels and may lie outside the
canvas, which is usual for two points; moving the horizon moves the points with it.
They are saved in `.xda` files in a `PRSP` chunk (`format-xda.md`), never change a
pixel, and each change is an undo step. Tests check the undo step, the horizon, and
that a file keeps them exactly (a file without them has no such chunk).

`xd_art_paint::perspective::snap` turns a line from its start to the nearest direction
the guides allow: toward (or straight away from) each vanishing point, upright in every
mode, and level with one point or the horizon only. Among the pixels within 3 of the
exact end it takes the one whose line passes closest to the point it heads for, so
rounding to whole pixels costs as little aim as it can. In Studio the line tool follows
the guides when they are set to snap; Shift locks to the angle list instead.

"Perspective guides" in the command palette opens a dialog: one point, two points or the
horizon only (the first pick places them for the canvas: the horizon a third of the way
down, one point in its middle, or two past each side), show the guides, lines snap to
them, and remove. Shown guides are drawn over the canvas as the horizon and a fan of
lines every 10 degrees from each point. A press within 8 screen pixels of a point drags
it (along with the horizon, which the points sit on), and a press on the horizon away
from them moves the horizon; a whole drag is one undo step.

Tests: a stroke snapped toward a vanishing point runs through it within half a pixel,
from several starts on both sides; level, upright and two point directions; grabbing
points before the horizon and moving them keeps them level; and an interaction test
draws a line with the line tool and checks that it heads through the point within half
a pixel. Not seen running: the guides' drawing and dragging on the canvas.

## Isometric mode

Was missing (no isometric grid or tools in Studio).

`xd_art_paint::iso` draws on the 2:1 isometric grid, whose ground axes go two pixels
across for one down. A box stands on a ground rectangle (steps along each axis) and
rises a number of pixels; its three visible faces (top, front left, front right) take
three colors, usually light, middle and dark, with an optional outline on their edges.
The mouse draws one in two steps (`iso::Gesture`): press and drag the ground between
two opposite corners, release, move up for the height, and click to place it; it never
goes below the ground. `iso::turn_tile` turns an isometric tile (a diamond twice as
wide as high) a quarter as seen from above, top corner to the right; diamonds of pixels
do not map one to one onto themselves, so it resamples and four turns do not give the
tile back exactly.

Tests: the faces of a box where they should be, its back edges climbing one pixel every
two across, a box without height having only a top; a drag giving the same box from
either corner; the mouse gesture from ground to height to placing; and a tile colored by
its nearest corner showing, after a turn, the previous corner's color on at least 80% of
its pixels while staying a diamond.

"Isometric mode" in the command palette turns it on or off with one click. On, it
picks the rectangle tool, draws the 2:1 grid over the canvas (a line every 4 ground
steps each way), snaps presses to the grid's points, and makes the rectangle tool draw
boxes with the mouse gesture above, the box shown on the canvas while it is set. The top
takes the foreground color, the left face the background color and the right face their
mix; placing it is one undo step on the active layer. Off, the rectangle tool is as
before. A test checks that points snap to the lattice. Not seen running: the grid,
preview and gesture on the canvas. The tile turn has no button yet; it is in the paint
crate for scripts and later use.

## Linked outline layers

Was missing (the gradient outline of X5.4 draws once, it does not follow changes).

`xd_art_doc::derived` adds links from a derived layer to the layer it is worked out
from, here an outline with a color, a width of 1 to 8 pixels and whether diagonal
neighbours count. The link is saved in `.xda` files (`LINK` chunk, `format-xda.md`) and
changing it is an undo step; the derived pixels themselves are not: they are worked out
again from the source after every change, undo and redo, so they always match it.
Tests check that a link needs both layers and is one undo step, and that a file keeps
it with the layers it names.

`xd_art_paint::derived` keeps them up to date. A changed rectangle of the source can only
change the outline within the width around it, so after a stroke only that larger
rectangle is worked out again; after an undo, a redo or a script the whole layer is.
The derived pixels are written outside undo steps, so a stroke stays one step and undo
never takes back only the outline. "Linked outline" in the command palette adds an
outline layer (the foreground color, one pixel, across and down) above the active layer,
with a cel in every frame, as one step; "bake the linked outline" on that layer keeps
its pixels and stops following. Frames added after the link have no outline cel until
the outline is made again.

Tests: painting an isolated pixel works out only the 3 by 3 around it and adds exactly
its 8 pixel ring while the old ring stays, with only the dot as an undo step; undo
followed by working it out again clears the ring; a width of two across and down gives a
12 pixel diamond; and an interaction test with the pencil.

## Cast shadows

Was missing. `xd_art_paint::shadow` makes a shadow from a layer's silhouette (every
pixel that is not clear), in one of eight directions and 1 to 64 steps long:

- cast: the silhouette moved 1 to the length steps along the direction, the silhouette
  itself left out, as thrown on a wall behind the object;
- ground: lying flat on the row the silhouette stands on, each pixel landing further
  out the higher it is (its height times the length over the silhouette's height), the
  up and down part of the direction halved.

With two colors the nearer half takes the first and the rest the second, and the result
can be brought to the nearest palette colors. Tests: a 4 by 4 square cast right by three
gives exactly three columns of shadow beside it; two colors split near and far; a ground
shadow stays on the lowest row and reaches three steps out from a four high square;
snapping; an empty picture has no shadow.

"Cast shadow" in the command palette opens the dialog: eight direction arrows, the
length, on the ground or cast, two colors, snap to the palette (on to start) and every
frame. It puts the shadow of the active layer on a new layer called "shadow" just under
it, in the background color (the foreground color for the far half with two colors), as
one undo step. Unlike the linked outline it is made once and does not follow later
changes; making it again replaces nothing, it adds another layer. Not seen running.

## Cleaning up jaggies

Was missing. `xd_art_paint::jaggies` finds irregular steps in one pixel lines and curves
and suggests a fix for each:

- a doubled corner: a pixel with exactly two drawn neighbours, one across and one up or
  down, touching each other at a corner, so the line turns through an L where a
  diagonal step would do and looks thicker there; the fix clears it;
- a bump: a pixel whose only drawn neighbours are the two diagonal ones on one side,
  with the pixel between them clear, one pixel stuck out of a straight run; the fix
  moves it back into the run.

Tests: a straight line with one pixel moved up a row gives exactly one suggestion, and
fixing it gives the straight line back with only that pixel moved; a staircase with an L
gives one corner whose fix leaves none; a 2:1 line and a straight line give nothing.

"Jaggies" in the command palette searches the active layer in the frame on screen and
opens the review: each suggestion with its kind and place, marked on the canvas by a
square around the pixel, with "fix" and "leave"; "fix all" fixes every one still
listed, and "look again" searches again. Each fix is one undo step, after which the
list is searched again, since a fix moves pixels. Not seen running.

## Repeated regions

Was missing (there is no tile counting in this series to build on, so this stands on
its own). `xd_art_paint::repeats` finds the places in a picture that hold the same
pixels as a chosen rectangle, mirrored left to right or top to bottom too when asked,
with a tolerance of how many pixels may differ. Places are tried at every position in
reading order; one that overlaps the rectangle or a place already found is skipped,
and an entirely clear rectangle matches nothing. `propagate` copies the rectangle's
pixels onto every place found, each turned as it was found, so an edit made to one copy
reaches all of them. Tests: a motif found plain and mirrored, an edit carried to both
(the mirrored copy getting it on its mirrored side) with nothing else changing, the
tolerance, and clear rectangles.

"Repeated regions" in the command palette opens the dialog. With a selection, "find"
looks for copies of its bounds in the active layer in the frame on screen (mirrored ones
too when asked, with the pixels that may differ) and marks the region and every copy on
the canvas with a frame. After editing the region, "carry the region to all copies"
copies it onto each, turned as found, as one undo step on the whole layer (the copies
lie outside the selection). Not seen running.

## Swapping whole ramps

Was missing. `xd_art_paint::rampswap` recolors by whole ramps: each color of a source
ramp becomes the color at the same place along a target ramp, darkest to darkest and
lightest to lightest, so a character's palette changes while what was darker stays
darker; ramps of other lengths meet by relative place. Other colors are left, and alpha
is kept. Tests: swapping a ramp for another and back gives the picture back exactly,
other colors stay, ramps of three and five meet at the ends and the middle, and alpha
is kept.

"Swap ramps" in the command palette opens the dialog: the source ramp is picked among
the document's locked ramps (`Locked ramps` above) or the shade range, and the active
cel is shown recolored with every other ramp side by side as variants; a click on one
applies it to the active layer in the frame on screen or every frame, as one undo step.
The previews are made again only when the source ramp, the frame or the document
changes. Not seen running.

## Hue shifted ramps

Was partial: ramps could be made between two colors in several hue spaces (X1.5), but
not grown around one color with the hue moving with the light.

`ramp::hue_shifted` makes a ramp of any number of steps around a starting color, darkest
first, in Okhsl: the middle step is the starting color itself; toward the dark end the
hue leans toward a cool blue and toward the light end toward a warm yellow, by up to a
chosen shift at the ends (never past those hues), lightness spreads by a chosen amount
around the start, and saturation drops a little toward both ends. A test checks that
the middle step is the starting color, that the ends lean to opposite sides with the
shadows toward blue, and that it runs darkest first.

"Hue shifted ramp" in the command palette opens the editor on the foreground color: the
steps (3 to 12), the hue shift at the ends in degrees and the lightness spread, with the
ramp's swatches. A preview puts the ramp in place of a locked ramp or the shade range on
the active layer in the frame on screen, live: each change redraws it as one undo step
replacing the last. "Keep" leaves it, "add the colors to the palette" appends the ramp,
and "cancel" takes the preview back. Not seen running.
