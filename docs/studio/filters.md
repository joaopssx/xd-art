# Filters

Filters change a whole picture at once. They live in `xd-art-paint/src/filter/`, one
file each, and share one way of running:

- each is a pure function: an RGBA image and its settings in, a new RGBA image out;
- `filter::apply` runs one on the cels of a target (layers and frames) as one undo step
  named after the filter. Each cel is laid on a transparent image the size of the
  canvas, filtered, and only the pixels that changed are written back, and only inside
  the selection when there is one. Cels that share pixels (linked cels) are filtered
  once, and empty cels stay empty;
- in an indexed sprite the written colors take the closest palette color, unless the
  filter does something better there, as described with it;
- nothing is set up before a filter is used.

A target also names the channels a filter may change, any of red, green, blue and
alpha. The others keep their values, on pixels and on palette colors alike: a blur of
the alpha alone softens a sprite's edge without touching its colors, and a curve on red
alone leaves green and blue. `filter::Filter` holds any filter with its settings and
runs it the way that filter runs in each color mode.

Every filter dialog has "hold to see the original": while the button is held the
canvas shows the sprite as it is, and letting go brings the preview back.

Tests check that a filter is one undo step named after it, stays inside the selection
and its channels, runs once on linked cels and refuses a locked layer or a missing
frame without changing anything.

## Replace color

Pixels close to the "from" color become the "to" color (`filter::replace`). A pixel
matches when both its color and its alpha are within the tolerance of "from". The
tolerance runs from 0, only the exact color, to 255, on one of two scales:

- RGB: the straight line distance in RGB, scaled so black to white is 255;
- perceptual: the CIELAB distance (CIE76), scaled so black to white, 100 apart in
  lightness, is 255. Colors the eye sees as close count as close.

"Keep alpha" gives matching pixels the new red, green and blue and leaves their own
alpha. `affected` tells which pixels match, for showing them before applying.

Several from and to pairs can run at once, for color variants of a character. Each
pixel takes the first pair that matches its original color, so red to blue and blue to
red together swap the two, and no pixel is replaced twice.

In an indexed sprite the filter chooses the gentler of two ways (`replace_in`, which
says which one it took):

- when the target is the whole sprite (every image layer in every frame, nothing
  selected), the matching palette colors change. Every pixel keeps its number, the new
  colors are exact, and nothing else in the sprite is touched, since every pixel is in
  the target anyway;
- otherwise only the targeted pixels change, each to the palette color closest to its
  new color, and the palette stays as it is, because changing a palette color would
  also change pixels outside the target.

Tests replace one color of a three color picture and check every pixel, check that
tolerance 0 takes only the exact color, that a nearby red is taken at tolerance 10 on
both scales, and the two alpha choices.

A replacement can also keep each pixel's lightness: a matching pixel then takes only
the hue and chroma of the "to" color (in CIELAB) at its own lightness, so a shaded red
area turns into a shaded blue one instead of one flat blue. A test turns a dark and a
light red into blues of the same lightness. In the dialog it is "keep lightness", next to "keep
alpha", and "hold to see the original" compares while the preview shows the result.

## Invert

Each of red, green and blue becomes 255 minus itself; alpha stays, and fully clear
pixels stay clear (`filter::invert`). Inverting twice gives back exactly the picture
there was, which a test checks over a grid of colors and on a sprite.

In an indexed sprite there are two ways, chosen with the filter:

- invert the palette: the colors are exact, and every pixel using them changes, in the
  target or not;
- invert the pixels: only the targeted pixels change, each to the palette color closest
  to its inverted color.

The transparent index is never inverted.

"Lightness only" keeps the hue and the saturation and flips only the lightness, as HSL
measures it: the same amount, 255 minus the largest and the smallest channel, is added
to all three. The channels keep their differences, so the hue and the chroma stay, and
the largest and smallest trade places around the middle: a dark red becomes a light
red instead of a light cyan, and a fully saturated color, already at the middle, stays
as it is. It works in whole numbers, so it too gives back exactly the original when
done twice.

## Curves

A curve sends each channel value through a line drawn by points, input across and
output up (`filter::curve`). Between the points it follows a monotone cubic spline,
the method of Fritsch and Carlson (1980): smooth, through every point, and never past
its neighbours, so points that only go up make a curve that never dips and never
overshoots 0 or 255. Before the first point and after the last it stays flat. Each
curve becomes a table of 256 values once, so applying it is one lookup per channel.

There is one curve for red, green and blue together and one each for red, green, blue
and alpha; a color goes through the shared curve first and then its own channel's.
Fully clear pixels stay clear. In an indexed sprite the curves change the palette
colors, because moving pixels to the closest palette color would lose the smooth
change; every pixel using a color changes with it.

Tests check that the straight curve changes nothing, that the curve from (0, 255) to
(255, 0) gives the same picture as the invert filter, and that curves through rising
points never fall and stay between their first and last values.

Five curves come with xd-art, all on red, green and blue together: more contrast,
lighter shadows, an S curve, invert and solarize (up to full at the middle and back
down, so the light half comes out inverted, like a print exposed to light while it
develops). Curves of one's own are kept as text, one line
per channel that is not straight, its name and then its points as input and output
pairs: `rgb 0 0 64 96 255 255`. A test reads back every preset and a curve of one's own
from that text.

## Convolution

Each pixel becomes a weighted sum of its neighbourhood (`filter::convolve`). The weights
are a grid with an odd side from 1 to 9, or a separable kernel: a row across and then a
column down, which equals their product as a grid at a fraction of the work and allows
sizes up to 63 for wide blurs. The sum is divided by the divisor (0 means the sum of
the weights, or 1 when that is 0), the bias is added, and the result is rounded and held
between 0 and 255.

Past the edge of the picture a kernel reads the nearest edge pixel (repeat), the pixels
just inside as in a mirror (mirror), or nothing (skip), in which case pixels whose
neighbourhood leaves the picture keep their value.

Red, green and blue are always filtered and alpha only when asked. With alpha filtered
and no negative weight, colors are weighed by their alpha, so a blur does not pull clear
pixels' black into the edge of a sprite. With negative weights, as in edge detection or
sharpening, each channel is filtered as it is. In an indexed sprite the result takes
the closest palette colors.

Tests check that the identity kernel changes nothing with every edge mode, that a box
blur, as a grid and as an 11 wide separable kernel, keeps a flat area, that Sobel on a
step finds the edge in the two columns on either side of it, each edge mode on a ramp,
and the alpha weighing.

The library (`filter::kernels`) computes every kernel from its formula: box blurs (3, 5
and 9 wide), Gaussian blurs with weights `exp(-d² / 2σ²)`, σ half the radius, as
separable kernels (radius 1, 2, 4 and 8), motion blurs along a line across, down or
diagonal, two sharpen strengths (the pixel pushed away from its four neighbours), Sobel
and Prewitt across and down (on middle gray, so both directions of change show), the 4
and 8 neighbour Laplacians, edges along rows and along columns, emboss, outline (dark
edges on white) and brightness and contrast (a one pixel kernel that keeps middle gray
where it is). Tests check that every blur and sharpen keeps a flat area, what each edge
kernel gives on one, that Gaussian weights are even and rise to the middle, and the
lines of the motion blurs.

## Despeckle

Each pixel becomes the median of the square around it, 3 by 3 or 5 by 5 (radius 1 or 2,
up to 7), with edge pixels repeated past the picture (`filter::median`). A lone pixel
unlike its neighbours is outvoted, while the edge between two areas stays sharp, since
the median is always one of the values there and never a blend.

- By channel: the median of each channel on its own, alpha included.
- By lightness: the neighbour of median lightness (Rec. 601 luma) gives its whole color,
  so the result only has colors already in the picture. Indexed sprites always use this,
  so they keep to their palette.

A threshold limits the change to pixels that differ from their median by more than it
(the largest difference in any channel), which keeps faint detail drawn on purpose.
Tests check that a lone pixel disappears in every mode and size, that with a threshold
a faint one pixel line stays while a bright speck still goes, and that the lightness
median gives only colors that were there.

The channel median does not sort each window. It keeps a histogram of every channel for
the window and slides it along the row, one column in and one out, and moves the
median from where it was. Rows are split into bands, one per thread; each pixel depends
only on the input, so the result is the same on any number of threads, which a test
checks against sorting with 1 to 64 threads. The lightness median still sorts, since it
needs the whole color. Times are in `docs/performance.md`.

## The filter dialog

Every filter opens the same dialog, from the command palette or its shortcut (Ctrl+Alt+I
for invert; the others have none until one is set in the shortcut editor). Its settings
are on the left, the result shows on the canvas while they change, and "apply" makes
the change as one undo step named after the filter; "cancel" leaves the sprite as it
was. It applies to the active layer or every shown, unlocked layer, to the frame on
screen or every frame, and to any of red, green, blue and alpha; with a selection, only
inside it. The settings a filter was last applied with come back the next time it
opens, while Studio is open.

The preview filters a copy of the sprite on a background thread and shows the frame on
screen. Each change starts a new preview and drops the one before; a result that
arrives after a newer one was asked for is thrown away.

What each filter offers in the dialog:

- replace color: from the foreground to the background color, as many pairs as wanted
  ("add a pair" takes the current colors), tolerance, the distance scale, keep alpha;
- invert: lightness only, and in an indexed sprite the palette or the pixels;
- curves: an editor for each of red, green and blue together, red, green, blue and
  alpha, input across and output up. A press near a point picks it up and drags it,
  between its neighbours and never past them; a press elsewhere adds a point there;
  a right click removes one, down to two. Behind the curve is the histogram of that
  channel on the active cel (lightness for the shared curve), counted when the dialog
  opens, and it can be hidden. Then the presets, the curves kept before, straight, and
  "keep these curves as", which saves them under a name in `curves.txt` next to the
  settings (a `[name]` line, then the text form above);
- convolution: the kernel library and the kernels kept before, the edge mode, whether
  alpha is filtered, and the kernel as a grid of numbers: a side of 3, 5, 7 or 9 (a
  smaller side keeps the middle, a larger one adds zeros around it), and a click on any
  weight, the divisor or the bias to type it. Library kernels wider than 9, the wide
  separable blurs, are shown but cannot be edited as a grid. "Keep this kernel as"
  saves it under a name in `kernels.txt` next to the settings (a `[name]` line, a line
  with the side, divisor and bias, then the weights row by row);
- despeckle: radius, threshold, and keeping to colors already there.

Tests check that a preview arriving after a newer one was asked for is dropped and the
last one shown stays until the new one comes, that a preview changes neither the sprite
nor its history and shows exactly what applying gives, and that "every shown layer"
leaves out hidden and locked layers.

## Hue and saturation

`filter::hue` turns the hue by a number of degrees and moves saturation and lightness
(or value) by a number of percentage points, in HSL or in HSV; alpha stays. So +10 of
saturation takes 40% to 50%, and both stop at their ends.

A gray has no hue to turn, so the shift says what grays do: cooled (tinted toward a
blue, 220 degrees), warmed (toward an orange, 30 degrees), left alone, or with any
faint saturation they had taken away. Cooling and warming give them a saturation of a
quarter of the strength (0 to 1), enough to read as a tint and no more. Under 4%
saturation counts as gray. Grays still take the lightness change unless left alone.

What changes is chosen too. By default it is the image: in an indexed sprite that
means its palette (every pixel using a color follows it), in the other modes its
pixels, inside the selection and the target's layers and frames. "The palette only"
changes the palette's colors and no pixels, in any mode. The dialog says in a line
which of the two will happen. Each is one undo step called "hue and saturation".

The dialog ("hue and saturation filter" in the command palette) has steppers for hue
(5 degrees a click, going round), saturation and lightness (5 points a click), HSL or
HSV, the four choices for grays and, for cooling and warming, their strength. The
canvas shows the result while they change, like every filter here.

Scripts and the command line run it as the document command `HueFilter`, on the
active layer in the frame shown, with the same settings as named parameters (see
`docs/cli.md`).

## Color adjust

`filter::adjust` moves every channel through one table of 256 values, worked out once
per run: exposure in stops (times `2^stops` in linear light, the sRGB curve taken off
and put back, as a camera would), gamma (`v^(1/gamma)`, which lightens or darkens the
middle and keeps black and white), contrast around the middle and brightness added.
Contrast is a straight line, which clips at the ends when it is strong, or an S curve
(a logistic curve scaled so 0 and 1 stay put), which steepens the middle and softens
toward the ends instead; lowering contrast flattens toward gray the same either way.
Hue, saturation and lightness then move as in the hue filter. Alpha stays. Because the
channel part is a table, the cost does not grow with the settings, only with the
number of pixels. In an indexed sprite the palette changes and the pixels follow.

The tests check that the defaults change nothing, that each part moves values the way
it should (exposure lightens the middle and keeps black, gamma keeps the ends, zero
contrast is all gray, brightness shifts everything), and that the S curve keeps 0 and
255, steepens the middle, stays softer than the straight line near the ends and never
goes back down.

The dialog ("color adjust filter" in the command palette) has a stepper for each value
and "soft contrast curve" for the S curve, with the live preview and "hold to see the
original" every filter has.

## Invert in LAB

`filter::lab` inverts in CIELAB instead of RGB: the lightness only (`L` becomes
`100 - L`, the hue stays, so dark becomes light without turning orange into blue), the
color only (`a` and `b` change sign, each hue becomes its opposite at the same
lightness; grays stay), or all three. Colors sRGB cannot show after the flip keep
lightness and hue and lose chroma. That happens often: on a grid of 216 colors about
140 lose some on the first flip, because the opposite of a strong sRGB color often
lies outside sRGB, so those do not come back exactly. The others come back within 2
steps (lightness), 6 (color) and 4 (all), the 8-bit rounding in between, which the
tests check. In an indexed sprite the palette is inverted. "Lab invert filter" in the
command palette has the three choices.

## Noise in LCH

`filter::lab::grain` adds grain that keeps a color's identity: each pixel's lightness,
chroma and hue move by a seeded random amount within chosen limits (lightness and
chroma up to 50, hue up to 180 degrees). Pixels can share their grain in 2 or 4 pixel
blocks, which usually suits pixel art better than single pixels. The same seed gives
the same grain. With every limit at 0 nothing changes, which a test checks with the
seed, the blocks and the lightness limit. "Lch noise filter" in the command palette
opens it with the preview.
