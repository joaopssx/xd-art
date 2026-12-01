# More noise: grid noise, folds and turbulence, normal maps

This page carries on from [ext-noise.md](ext-noise.md): another kind of noise, other
ways of adding octaves, repeats on a grid and in time, and normal maps made from a
picture's lightness.

## Grid noise

`noise::perlin::Perlin` is classic gradient noise on a square grid, in 2D and 3D,
written from its general description. Each grid corner gets one of a few gradients
(the eight compass directions in 2D, the directions to the middles of a cube's twelve
edges in 3D) picked by hashing its coordinates through a seeded shuffle of 256
numbers. A point blends its cell's corners with the weight `6t⁵ - 15t⁴ + 10t³`, which
is flat at both ends, so no seam shows at the cell edges. Values are 0 on the grid's
corners and run to about 1 either way; the scale that brings them there came from the
largest raw value over 360 000 samples on four seeds (0.705 in 2D, 0.636 in 3D).

Compared with simplex noise its features line up a little with the axes, which some
textures want (wood, weave). A noise picture chooses one or the other with
`Field::kind`. Grid noise goes along a straight line in time rather than round a
circle; it repeats with periods instead (below).

## Three ways to add octaves

`Field::compose` says how each octave goes into the total
(`noise::fractal::sum_with`):

- sum, the octaves as they are: soft hills and valleys;
- folded, the size of the plain sum: wherever the sum crosses zero it folds sharply,
  which draws creases and veins (marble, cracks, lightning);
- turbulence, the size of each octave added up: billowing shapes, for clouds, smoke
  and fire.

Folded and turbulence already run from 0 to 1; the sum is brought there from -1 to 1.
All three work with either kind of noise and every mode. The tests check that folded
is exactly the size of the sum, that turbulence is never smaller than it (the size of
a sum is at most the sum of the sizes), and that one octave of turbulence is the size
of the base noise.

`Field::values_into` writes a picture's values into a buffer the caller keeps, so
making many pictures of one size, such as the frames of an animation, needs one.

## Stretching

`Field::stretch` (1 to 8) and `Field::angle` (degrees: 0 along x, 90 along y) make
features longer in one direction, for wood grain, smoke drifting sideways or wind.
Each point's position along the direction is divided by the stretch before the noise
is sampled, so a stretch of 4 along x shows in four pixels what the plain picture
shows in one; across the direction nothing changes. A tileable picture can only be
stretched along x or y, since another direction would break the seam: there the
stretch shortens that axis's circle instead, and the tile still wraps (both are
tested). At other angles a tileable picture ignores the stretch.

## Repeats on a grid and in time

`Field::repeat` makes a picture repeat every so many pixels across, down, or both
(0 for no repeat on that axis), without having to be tileable as a whole: a 256 pixel
wide strip can repeat every 64. Tileable is the same as repeating every width and
height.

How each kind of noise does it differs. Grid noise wraps its grid: the corners are
taken modulo the period before hashing, so the same gradients come back and the
pattern repeats exactly, with no copying of pixels and no seam. That needs the period
to be a whole number of cells, so a period that is not is rounded to the nearest
whole number (at least one) and the scale on that axis bends to fit it:
`Field::scale_used` gives the scale really used, for the dialog to show (50 pixels
at 16 a cell is 3.125 cells, so 3 cells of 16.67). Simplex noise has no grid to wrap;
a repeating axis walks round a circle as long as its period instead, the others go
straight on, and time walks round a circle of its own.

In time, grid noise moves through its third coordinate by the animation's speed in
one loop, a little per frame (small speeds give slow change). With
`Field::loop_time` that distance is rounded to whole cells and the third coordinate
wraps there, so the frame after the last is the first. Simplex noise always loops.

The tests check the seams for both kinds of noise. With a repeat as wide as the
picture, the column past the last one is the first column again (within 1e-12), so the
last and first columns are neighbors with no jump, while the axis that does not repeat
keeps changing. In rendered values repeating every 24 by 16, the average step from the
last column to the first, and from the bottom row to the top, stays within three times
the average step between neighbors inside the picture.

## Persistence, steps and the response curve

Persistence is the classic name for how much each octave counts against the one
before: it is the gain of [ext-noise.md](ext-noise.md), the same number under the name
people know. Steps are the levels: the value is cut into that many flat steps, and 0
or 1 leaves it smooth.

Before the steps, a response curve decides how much of the picture is light or dark
(`Field::respond`): the contrast pushes values away from the middle (1 leaves them,
0 makes everything middle gray, up to 4), then the brightness is added (-1 to 1), and
the result is kept from 0 to 1. With contrast 1 and brightness 0 the values are left
exactly as they are, which a test checks; others check the two extremes of steps (one
step is no quantization, and 32 steps stay within a step of the smooth values).

`noise::field::histogram` counts how many values fall in each of a number of equal
parts of the range, which is what the dialog draws to show how the settings spread
the values.

## In the noise dialog

The noise dialog has all of this. Under the preview, a histogram of sixteen bars
shows how its values spread from low to high, made with the preview, so moving the
contrast, brightness, steps or persistence shows at once whether the picture is
mostly dark, mostly light or evenly spread. Choices pick the kind of noise (simplex or
grid) and how the octaves add (sum, folded, turbulence), and for an animated grid
noise whether the loop closes in time. Numbers set the contrast and brightness, the
stretch and its angle, and the repeat across and down (0 for none). When grid noise
had to round its scale to repeat, a line says the scale it used on each axis. Gain is
shown as persistence.

## Normal maps

`xd_art_paint::normal::normal_map` reads a picture as a height field and gives, for
every pixel, the direction its surface faces as a color. The slope comes from the
Sobel operators, worked out in the code from a smoothing row and a difference row.
Its settings are the strength (how much the slope counts), which channel is the height
(lightness, red or alpha), what lies past the edge (the nearest edge pixel, the other
side of the picture for tiles, or a mirror) and the direction of y. A flat picture
gives `(128, 128, 255)` everywhere and a straight ramp one color everywhere inside it,
which the tests check.

`normal::normals_in` does it for a layer over many frames at once: it lays each frame's
cel on the canvas, makes the maps on as many threads as the machine has, and puts them
on a new layer called "normals" just above the source, one cel per frame, as one undo
step called "normal map". Frames where the source has no cel get none. A locked
layer, a group or a frame past the end is refused and nothing changes.

### How a normal is stored

A normal map stores, in every pixel, the direction a surface faces, in tangent space:
x runs to the right along the picture, y runs up the picture, and z comes out of the
picture toward the viewer. Each axis goes from -1 to 1, and is stored as a channel
from 0 to 255 by `(n + 1) / 2 * 255`, rounded: red for x, green for y, blue for z. A
surface facing straight out is `(0, 0, 1)`, stored as `(128, 128, 255)`, which is why
normal maps look pale blue; z is never negative, so blue never goes below 128.

The slope across and down comes from the Sobel operators divided by 8, in units of
height (0 to 1) per pixel, and the normal is `(-strength * dx, strength * dy, 1)` made
unit length. The minus on x is because a surface rising to the right faces left. The
y has no minus because the picture's rows grow downward: a surface rising toward the
bottom faces up, which is +y.

Engines differ on y. Some read green as up (the default here), others as down; for
those, "flip y" stores `-y`, so green goes from light to dark the other way. Getting it
wrong shows as light coming from below on bumps and from above on dents.
`normal::decode` turns a stored color back into a unit vector.

## One way of generating with a preview

The noise dialog and the normal map dialog share their workings
(`xd_art_ui::generating`): a counter that lets only the latest preview show
(`Latest`), the 150 ms a preview waits for the settings to settle (`SETTLE`), a long
job that a second press or closing the dialog stops (`Making`, which hands the job a
cancel token and stops the one before when a new one starts), and the dialog's frame
(`panel`). Both previews are made off the interface thread.

The normal map dialog ("normal map" in the command palette) previews the active
layer's map in the frame on screen and has the strength (half a step a click, 0 to
16), the channel the height comes from, what lies past the edge, green pointing down
for the engines that want it, and every frame or only this one. "Make" puts the map on
a new layer above the active one, as one undo step.

Both dialogs open from the Generate panel too, with its buttons "noise..." and
"normal map...", which keeps the generators in one place.

## Scripts and the command line

Everything above is in `xd-art-cli noise` and in a script's `noise.image{...}`:
the kind of noise, how the octaves add, stretch and angle, repeats, the time loop,
contrast and brightness (`docs/cli.md`, `scripting.md`). In Lua the repeat is called
`period`, because `repeat` is a word Lua keeps for itself. A short example of each:

```text
xd-art-cli noise --kind grid --compose turbulence --repeat 64x64 --size 64x64 smoke.png
```

```lua
local img = noise.image{ width = 64, height = 64, kind = "grid", compose = "folded",
  stretch = 3, angle = 0, levels = 6 }
```

Normal maps are the document command `NormalMap`, run from a script with
`app.command('NormalMap', { strength = 4, edges = 'wrap', all = true })` and from the
command line with `xd-art-cli command NormalMap strength=4 ... files -o folder`. The
strength is a whole number there, 0 to 16.
