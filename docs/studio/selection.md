# Selection

Selections are made as rectangles, ellipses, lassos and polygons, with the magic wand,
or by color (`crates/xd-art-paint/src/select.rs`). Shift adds to the selection, Alt
takes away, both keep only the overlap; without them the tool's own setting applies,
replace by default.

## Magic wand

The wand uses the fill's search: from the clicked pixel it takes the whole run of
matching pixels on that row, then looks for new runs on the rows above and below, so
every pixel is visited once and the stack holds runs rather than pixels. It compares on
the layer or on the visible image, with a tolerance per channel, connected pixels only
or everywhere, and ignores the current selection. A test checks the search against a
plain one-pixel-at-a-time flood on 300 random pictures: the same pixels, each once.

## Typing an area

"Select an area by numbers" (Ctrl+Alt+A) opens a field in the status bar holding the
current selection's bounds, if any. Type `x y width height` (commas also separate) and
press Enter: the area replaces the selection. An area partly outside the sprite is cut
to it; one entirely outside, a zero width or height, or anything but four whole numbers
is refused with a message.

## Moving

The move tool lifts the selected pixels (the whole cel without a selection) off the
layer; they float above it while moved, scaled or turned, and go down on release as one
undo step. Escape while moving puts everything back as it was, pixels and selection.
`Floating::wrapped` brings pixels moved past an edge back in from the opposite edge,
for tiles and patterns; a test moves two pixels across the right edge and finds one on
each side.

In Studio, Alt at the press copies: the pixels stay on the layer and a copy floats.
The move tool's "wrap around the edges" option brings pixels moved past an edge back
in from the opposite one, in the preview and when they go down. A test cancels a cut
(pixels, selection and history come back as they were), then copies two pixels one step
right with wrapping and checks the original stays, the copy wraps to the left edge, and
one undo takes it back.

The move tool's "pick the layer" option makes a press work on the layer seen under it
(`layers::layer_at`), which becomes the active layer; a press where nothing is drawn
leaves the active layer as it is. A locked layer found this way refuses the move with
its usual message.

## Reselect

A selection that is cleared, or replaced by a new one, is kept on a short stack (the
last 16), and **reselect** brings back the most recent while keeping the current one in
its place, so reselecting twice goes back and forth. Selections from before the sprite
changed size are dropped. The stack is stored as runs (a value and how many pixels in a
row have it) rather than a byte per pixel: a box selection on a 200 by 100 sprite takes
under a thousand bytes instead of twenty thousand. It is not saved with the file.

In Studio, "select again" (Ctrl+Shift+D) reselects; with nothing to bring back the
status bar says so.

## By color

`select::range` selects every pixel of the active layer close to a color, compared one
of two ways: **channels**, each of red, green, blue and alpha within the tolerance; or
**hue**, the hue within the tolerance in degrees (up to 180, going round past 360), so
every lighter and darker shade of one color comes along. Grays (saturation under 0.12)
have no hue: a gray color selects the grays, and a colored one leaves them out.

In Studio, "select by color" (Ctrl+Alt+O) opens a dialog around the current color:
"by channels" or "by hue", and the tolerance (up to 255, or 180 degrees of hue) in
steps of 1 and 10. The selection changes on the canvas as the settings change, with
the number of pixels selected; "Select" keeps it, and the selection from before goes
on the reselect stack; "Cancel" puts back the selection from before. Previews use
`Sprite::put_selection`, which sets a selection without touching the reselect stack.

Two more ways of comparing are in the engine (`xd_art_paint::select`): by LAB, the
CIELAB distance on the scale replace color uses (black to white is 255) with the alpha
within the same tolerance, which takes colors close the way the eye sees them; and
`contiguous`, which keeps only the matching pixels joined through their sides to the
one clicked, like the wand, with any of the three ways of comparing.

The dialog offers all three ways ("by channels", "by hue", "by LAB"). "Only joined"
keeps the matching pixels joined to the pixel under the pointer when it is over the
sprite, or else to the first pixel of exactly the current color. The result can
replace the selection there was, add to it, take from it or keep only where both are,
and the canvas shows the combined result while the settings change.

## Growing, shrinking and borders

Growing, shrinking and taking the border of a selection use an exact Euclidean
distance transform (`selection::distances`): the squared distance from every pixel to
the nearest selected (or unselected) one, found with the lower envelope of parabolas,
one row and then one column at a time, so the cost does not grow with the distance.
A pixel is within reach `r` when that squared distance is at most `r * r + r` (a disc
of radius `r + 1/2`, the ties at exactly that distance left out):

- **grow** by `r` adds every pixel with a selected pixel within reach; growing by 1
  takes the eight neighbours, by 2 a rounded five by five around a single pixel;
- **shrink** by `r` removes every pixel with an unselected one within reach, the
  outside of the sprite counting as unselected;
- **border** of `r` keeps only the band of selected pixels within reach of the edge.

Growing and then shrinking a rectangle by the same amount gives it back. Before, growing
repeated one pixel steps, alternating the four side neighbours and all eight, which made
octagons and cost one pass over the sprite per pixel of growth; growing by 1 then took
only the side neighbours. Tests compare the distances and the grown masks with brute
force on 60 random masks.

In Studio, "grow the selection", "shrink the selection" and "keep the selection's
border" work one pixel at a time and are in the canvas's right button menu (with the
selection tools) and the command list, along with "select again". Each says so when
nothing is selected.

## Selections as images

`maskfile::write` saves a selection as an 8 bit gray PNG (white selected, black not,
grays partly), and `maskfile::read` reads any PNG back: a mask exactly, other pictures
by lightness times alpha (see `docs/decisions.md`). A picture of another size is placed
at the top left corner, centered, or stretched to the sprite with the nearest pixel,
and cut where it does not fit.

In Studio, "save the selection as a picture" and "load a selection from a picture" are
in the command list. A loaded picture the sprite's size becomes the selection at once
(the old one goes on the reselect stack); one of another size asks whether to place it
at the corner, centered or stretched. A picture that selects nothing is refused with a
message.

## Grid cells

`select::cells` selects the whole cells of a grid (cells counted from the sprite's
corner) that a box touches, cut to the sprite, so a drag selects tiles or frames of a
sheet exactly. `select::cell_number` gives a cell's number, row by row from 0 at the
top left, the way a sprite sheet numbers its frames; a partial last column or row
counts as a cell.

In Studio the box selection's "whole cells of" option (a cell size, 0 for none) makes
a drag select the whole square cells it touches when it is let go. While it is on, each
cell in view shows its number at its top left corner, unless the cells are under 24
screen pixels or more than 400 are in view.

## Modes at the pointer

Shift adds, Alt takes away and both keep the overlap; without them each selection tool
uses its own mode from the option bar, which stays until changed. Beside the pointer a
small mark says what a press will do: `+` adds, `-` takes away, `x` keeps the overlap,
and no mark replaces. It follows Shift and Alt as they are pressed and let go. Tests
check the marks against the modifiers and the modes at their edges: intersecting or
taking away with nothing selected, taking all of it away, inverting nothing and
everything, and soft (feathered) values under each mode.

## How pixels go down

Floating pixels go down on the layer one of three ways (`transform::Paste`):
**transparent**, where clear pixels let what is below show (the default);
**opaque**, where every pixel replaces what is below, clear ones too, so the floating
block lands exactly as it is; and **color key**, where pixels of one chosen value let
what is below show as well, for pictures drawn on a solid background.

In Studio the move tool's option bar has the three ways: "clear shows through",
"opaque", and "background color shows through" (the key is the background color).
They apply when the moved pixels go down; there is no automatic choice between them,
and pasting from the clipboard always lets clear pixels show through.

## Clearing

"Clear the selected pixels" (Delete, also in the canvas menu) empties the selected
pixels of the active layer, or its whole cel without a selection, as one undo step.
The selection stays, so the same place can be painted again at once; one undo brings
the pixels back with the selection unchanged. A test checks all three.

## The outline on screen

The dashed outline is worked out from the selection once (joined segments, see
`select::edges`) and kept until the selection changes. Knowing whether it changed used
to mean comparing the whole selection with the last one, a byte per pixel, on every
frame drawn; the sprite now keeps a selection version that every change moves
(`Sprite::selection_version`), and the outline is kept until that number changes. A
test checks that selecting, reshaping, inverting, clearing, reselecting, cropping and
turning each move it.

"Still selection outline" (command list) stops the dashes moving, as reduced motion
does, and "selection outline width" cycles its width through 1, 2 and 3 screen pixels
(horizontal dashes grow down, vertical ones right). Both last while Studio is open.

## Skewing

`scale::skew` slants pixels: each row moves right by a set number of pixels for every
row below the middle (left above it), then each column moves down for every column
right of the middle. Rows and columns move by whole pixels, so pixels stay sharp and
none are made up or lost; the picture grows to hold the result. `Floating::skew_by`
does it to floating pixels, keeping their center in place.

## Transform by numbers

"Transform by numbers" (Ctrl+Alt+Shift+T) opens a dialog that moves (pixels right and
down), scales (width and height in percent, nearest pixel) and skews (across and down,
in tenths of a pixel per row and column) the selection, or the whole cel without one,
in steps of 1 and 10. "Apply" does it as one undo step: scale, then skew, then move;
the result ends up selected. A test checks a move with a doubled width, its undo, and a
skew of one pixel per row on a two row bar, which widens it by exactly one: the test
found the skew spreading it over two pixels, now fixed.
