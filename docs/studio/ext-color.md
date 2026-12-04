# Color tools: LAB and LCH, plots, alpha, splitting and normals

Tools that work on colors as the eye sees them, and on alpha and normal maps.

## CIE XYZ, LAB and LCH

`xd_art_core::cielab` converts sRGB to CIE XYZ, CIELAB and LCH (lightness, chroma,
hue angle) and back, with the standard CIE formulas and the D65 white. It is separate
from `color::to_lab`, which keeps the simplifications of the program the converter
was ported from so its palette matching stays the same; this one is the standard, for
blending and measuring in Studio. L runs 0 to 100, a and b about -128 to 127, hue in
degrees.

The tests compare white, black, the three primaries and middle gray with values worked
out separately from the formulas (red is L 53.241, a 80.092, b 67.203), and send a grid
of 8-bit colors through LAB and LCH and back to the same bytes. A color outside sRGB
(LCH can describe many) comes back with its lightness and hue and with its chroma cut
until it fits, found by halving; the conversion says when that happened, so tools can
count the cut pixels. The two matrices are the published seven-digit ones, inverse to
about 1e-7, so "fits" allows a millionth outside.

## Blending two layers in LAB or LCH

`xd_art_paint::labmix` mixes two colors in CIELAB, along a straight line, or in LCH,
where lightness, chroma and hue move each on their own and the hue turns the short
way, the long way, clockwise or counterclockwise. RGB mixing passes through dull grays
between two hues; in LAB the middle keeps a lightness between the two ends (yellow and
blue meet near L 65, not at a middle gray), and in LCH it keeps the chroma as well.
Alpha mixes straight, and where one side is transparent the other side's color is
taken, so edges do not darken.

`blend_layers` blends two layers in each of the given frames onto a new layer called
"blend" above the second one, as one undo step. The amount of the second layer is one
number from 0 to 1, or comes pixel by pixel from a third layer's lightness (black is
all of the first, white all of the second). A blend can describe colors sRGB cannot
show; those keep lightness and hue and have their chroma cut, and the function counts
how many pixels that happened to.

The "lab blend" command opens a dialog for it: the active layer is blended with
another one picked from the sprite's layers, in LAB or in LCH with one of the four
hue paths, by an amount from 0 to 100% (5% a click) or by the lightness of a third
layer, in the frame on screen or every frame. The result goes on a new layer above
the second one, and when some pixels were outside sRGB the status line says how many.

## The color plot

"Color plot" opens a plot of every color in the frame on screen (all layers as shown),
each a dot as large as the color is common: the radius grows with the square root of
its share of the most common color, so the area follows the count. The axes are
chosen: LCH hue across and lightness up, LAB a and b, HSL hue and lightness, Oklab a
and b, or red and green. Ramps show as lines, gaps in a palette as empty stretches and
near duplicates as dots on top of each other. Transparent pixels are left out, and a
picture with thousands of colors shows its 1024 most common.

The dots are worked out once for each version of the sprite, frame and choice of axes
and kept, so the canvas only paints them. "Save as a picture" writes the plot at four
times its size on screen as a PNG, dots on a dark square.

A click on a dot picks the nearest dot whose radius, with two pixels of slack, reaches
the click. That color becomes the foreground, so in an indexed sprite its palette
entry is the one in use, and its pixels on the active layer become the selection, so
the picture shows where it is. The status line gives its hex code and how many pixels
have it.

## Replacing and selecting by LAB distance

Replace color measures its tolerance in RGB or in CIELAB, and can now keep each
pixel's lightness (only hue and chroma change) as well as its alpha (`filters.md`).
Selecting by color can compare by LAB distance too, globally or only the pixels joined
to the one clicked (`selection.md`).

Scripts and the command line have both as document commands, with colors written in
hex: `ReplaceColorFilter` (`from`, `to`, `tolerance`, `distance` rgb or lab, `keepAlpha`,
`keepLightness`) and `SelectByColor` (`color`, `tolerance`, `by` channels, hue or lab,
`x` and `y` for only the pixels joined to that one, `op`).

```text
xd-art-cli command ReplaceColorFilter from=c82828 to=2850c8 tolerance=20 distance=lab keepLightness=true hero.xda -o blue
```

## The LCH picker

The color window has a third face, "LCH", next to the wheel and the sliders. Its wheel
is CIE LCH: hue round the circle, chroma out from the middle (0 to 150) and a
lightness bar under it, with the edge of sRGB drawn as a light outline and the colors
past it dim (`ext-okhsl.md`). It shows L, C and H and, like the other faces, the
resulting color with its hex code and the same row of buttons. A point outside sRGB is
kept as it was given, while the window uses the nearest color sRGB can show and says
so in a line. The lightness stays where it was put while hue and chroma are picked,
and the face opens on the window's current color (the foreground when it last
changed). Which face is shown is kept with the preferences.

## Color profiles

A profile says what a picture's numbers mean as light (`xd_art_core::profile`): sRGB
(the screen standard, and what a sprite is when nothing else was said), linear sRGB
(the same primaries without the curve), Display P3 (wider primaries, the sRGB curve),
or none (read as sRGB when they have to be read as light). Converting goes through CIE
XYZ with the D65 white, with the P3 primaries' published matrix and the inverses
worked out in the code; colors the target cannot hold are clamped.

A sprite keeps its profile in its metadata under `color-profile`, which `.xda` files
already save (`xd_art_paint::profile`). Assigning a profile only changes that name:
the pixels stay exactly as they were. Converting changes every pixel, each image once
even when cels share it (or, in an indexed sprite, every palette color), so the
sprite looks the same under the new profile, and then assigns it, all as one undo
step called "convert color profile".

In 8 bits a conversion there and back is not always exact. Over a grid of sRGB colors
the tests measured at most 7 steps off for P3 and 4 for linear sRGB: a strong green
with no red has a little red in P3, and red there comes from the difference of two
large numbers, so one rounding step shows as several; linear sRGB loses the darkest
steps the curve keeps.

"Color profile" in the command palette shows the sprite's profile and lets another
be assigned or converted to; converting says how many colors changed.

### Profiles in PNG files

Opening a PNG reads its profile (`xd_art_fmt::png`). An `sRGB` chunk means sRGB. An
embedded ICC profile is named from the description it carries, version 2 or 4: one
that mentions P3 is Display P3, one with "linear" and "sRGB" is linear sRGB, one with
"sRGB" is sRGB, and anything else is "no profile", which the profile dialog points
out. Its bytes are kept with the sprite either way, so an `.xda` file carries them and
a PNG export writes them back, as long as the sprite still has the profile they
describe (after converting to another profile they would lie, so they are left out).
The list of what an export loses says when a profile other than sRGB cannot be saved,
so viewers will read the colors as sRGB. Other formats do not carry profiles.

## Alpha tools

`xd_art_paint::alpha` has three operations on transparency, each one undo step on the
chosen cels and inside the selection when there is one:

- alpha to gray: every pixel becomes its alpha as an opaque gray, a picture of where
  the sprite is see-through (clear is black, opaque white);
- remove alpha: every pixel is laid over a chosen color and made opaque;
- layer as mask: another layer's lightness (times its alpha) or its alpha alone
  becomes how much of each pixel shows, multiplied into the pixel's own alpha, in the
  frames chosen; black or clear hides, white shows, and "invert" turns that round.

Trimming the empty border, of the whole sprite with a margin or of every cel without
moving what is drawn, was already in the canvas dialog (`sprite.md`).

"Alpha tools" in the command palette gathers them on the active layer, in the frame on
screen or every frame: alpha to gray, remove alpha over the background color, a layer
picked from the sprite used as a mask (by lightness or alpha, inverted or not), and
the two trims.

## Reducing colors with dithering

`xd_art_paint::reduce` turns every pixel of a picture into the nearest color of a
palette and can spread the error that leaves, so an area between two palette colors
comes out as a mix of them:

- ordered: a threshold matrix nudges each pixel before it is matched. The Bayer
  matrices of 2, 4 and 8 are made by recursion in the code, each order the one below
  repeated four times, scaled by four and offset by 0, 2, 3 and 1; "block" is a 4x4
  matrix that grows dots from the middle, for a halftone look;
- error diffusion, by the weights of Floyd and Steinberg, Atkinson, Burkes or Sierra.
  Atkinson passes on only three quarters of the error, which keeps contrast and lets
  light and dark areas go flat. Rows can run back and forth (serpentine), which breaks
  up the diagonal grain of always going the same way;
- random: a noise from a seed nudges each pixel, the same picture for the same seed.

The strength, 0 to 1, scales the nudge or the error passed on; 0 is plain nearest
color. Alpha stays, and clear pixels are left alone. The tests check that every matrix
holds each threshold once, that a middle gray comes out about half white with every
way but Atkinson (which leans to the nearer color, as it should), that the seed
decides the random picture and that serpentine rows differ from one-way rows.

Two ways of choosing the palette go with it. `uniform` takes evenly spaced levels on
each channel, every combination: 2 levels give the eight corners of the RGB cube, 6
the 216 colors of the old web palette. `octree` picks at most N colors that represent
a picture: every distinct opaque color goes into a tree eight levels deep by the bits
of its channels, and from the deepest level up the nodes whose children are all
leaves are merged into one, the least used first, until no more than N leaves remain;
each leaf gives the average of its colors. A picture with fewer colors than asked
keeps them exactly, and the same picture always gives the same palette.

"Reduce colors" in the command palette is a filter like the others, with the live
preview and "hold to see the original": the palette comes from the sprite, from even
levels (2 to 16 a channel) or from the best colors of the frame (2 to 256, by the
octree, worked out once from the first frame reduced so every cel shares it), with any
of the dithering ways, its strength, and back and forth rows for error diffusion. "Make
these the palette" puts the even or best colors into the sprite's palette, so an
indexed sprite can use them; reducing an indexed sprite takes the nearest palette
index for every pixel.

## Splitting into channels and interlacing

`xd_art_paint::split` splits a layer, in the frames chosen, into new layers in a group
just above it, as one undo step:

- by RGB: red, green and blue, as grays or each in its own color; in color the green
  and blue layers add over the red one, so the group looks like the original;
- by LAB: L, a and b as grays (a and b with 128 for zero);
- by color: one layer per distinct color, named by its hex code, up to a limit, so a
  photo does not turn into hundreds of layers by mistake (asking for more says how many
  it would make and changes nothing).

`merge` joins three split layers back (red, green and blue, or L, a and b) onto a new
layer, taking each layer's brightest channel so gray and colored splits both work.
`interlace` takes the lines of two layers in turn onto a new layer, rows or columns,
for a scanline look or a picture that changes behind a line screen. Tests split and
join back exactly by RGB and within 3 steps by LAB, check the colored split's blend
modes, the color limit and both ways of interlacing.

"Split, join and interlace" in the command palette opens a dialog with all three: the
splits of the active layer (with the color limit, 16 to start), and, with layers picked
in order from the sprite's list, joining three back into RGB or from L, a and b, and
interlacing the active layer's rows or columns with the first one picked. Each works
in the frame on screen or every frame.

## More normal map controls

The normal maps of `ext-wave.md` gained smoothing: the heights are averaged over a box
of up to 4 pixels on each side before the slope is taken, which softens the hard steps
of pixel art into rounded bumps; the edges are read the same way as for the slope. The
strength is the z scale of the surface: how tall a height of 1 is against a pixel's
width. Smoothing is in the normal map dialog, and `NormalMap` takes `smooth` (0 to 4)
from scripts and the command line. A test checks that smoothing spreads a step over
more pixels with a gentler slope, and that a flat picture stays flat.

### Picking normals by hand

The normal map dialog shows the hemisphere of normals (`normal::hemisphere`): a disc
where each point stands for a direction, x to the right, y up and z out of the
picture, drawn in the color that direction is stored as. It is the wheel to look up
which color means which slope, and a picker: a click makes that direction's color the
foreground, so normals can be painted by hand with any tool (with "green points down"
on, the picked color follows that convention too). A test checks that the middle is
the flat `(128, 128, 255)`, that the right edge leans red and the top green, and that
the corners are outside.

### Turning normal maps

Rotating or mirroring a normal map like any picture breaks it: the pixels move but the
directions they store do not, so light comes from the wrong side. `normal::turn` moves
both. A quarter turn clockwise turns the picture and every stored direction with it (a
normal pointing right comes to point down); mirroring left to right flips x, top to
bottom flips y; inverting the red or the green channel flips x or y alone without
moving pixels, which is also how to go between the two y conventions. The normal map
dialog has a button for each, on the active layer in the frame on screen or every
frame, one undo step each; a quarter turn needs a square canvas. Tests check that four
quarter turns and every other change done twice give the map back exactly, and that a
normal leaning right leans down after a quarter turn.
