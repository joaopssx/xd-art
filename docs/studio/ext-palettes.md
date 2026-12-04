# Palette files and tools

## GPL files

`xd_art_fmt::gpl` reads and writes the GPL palette text format with everything it can
hold. A file starts with its fixed header line; then come optional `Name:` and
`Columns:` lines, comments starting with `#`, blank lines, and one color per line: red,
green and blue from 0 to 255 separated by spaces or tabs, then optionally the color's
name. Metadata goes in comments of the form `# Author: ...` and `# Source: ...`, which
other programs skip as comments and this reader reads back. Windows line ends and a
byte order mark are accepted.

A line that is none of these is an error naming its line number ("palette file, line 3:
a channel is past 255"), as are a missing header, a color with fewer than three
numbers, and a file with no colors. Loading and saving `.gpl` palettes in Studio and
Convert go through this reader and writer, so color names survive both ways (the old
writer put them after a hex column, where they were not read back). Tests check that
the name, columns, colors, color names and metadata come back unchanged, that comments,
blanks, tabs and Windows line ends are accepted, and that each kind of malformed file
names the right line.

## Palette manifests

`xd_art_core::manifest` lists a palette as text, one row per color with its index, its
`#rrggbbaa` value, its name and how many pixels use it, in Markdown (a table under a
heading), CSV (with a header row, quoted where needed) or JSON (the name and a list of
colors, a missing name as `null`). A color listed twice in a palette counts its pixels
on its first place. The command line writes one for any file Studio opens, counting
the pixels of every frame as shown:

    xd-art-cli manifest sprite.xda                 Markdown to the terminal
    xd-art-cli manifest sprite.xda -o colors.csv   the format from the extension

A sprite in RGBA mode has an empty palette, so its manifest has no rows. Tests check
the counts, the hex values and that each format escapes names with commas, quotes and
bars.

## Joining, cutting and sharing palettes

`xd_art_core::palops` works on lists of colors with their names:

- `concat` joins palettes one after the other, optionally dropping colors already in
  (the first keeps its place and name), and stops at a limit, saying how many colors
  did not fit;
- `pick` keeps the colors at chosen indices in the order given, and `range` the colors
  of an index range;
- `used` keeps the colors a set of pixels uses, in palette order, and `distinct` lists
  the distinct colors of pixels in the order met, up to a limit;
- `share` writes a palette as `rrggbb` lines or as the `rrggbb-rrggbb-...` form palette
  sites put in their links (`rrggbbaa` for colors that are not opaque).

Colors are RGBA, so a clear entry is kept by every operation and only equals a clear
entry with the same numbers, never opaque black. Tests check joining with and without
duplicates and the limit, picking, ranges past the end, used colors with a clear entry,
distinct colors with a limit, and both share forms.

### In Studio

"Palette subsets and sharing" in the command palette opens a dialog that makes a new
palette from the active one: the colors used in the frame on screen, by the active
layer in any frame, or inside the selection; an index range; or the palette with one
of the built-in palettes added after it, with or without duplicates. Before applying
it says how many colors the result will have, how many did not fit, and warns past 256
in an indexed sprite. The palette's transparent entry is always kept. Applying replaces
the palette as one undo step, indexed pixels taking the closest kept color.

The same dialog copies the palette to the clipboard to share it: as hex lines, in the
link form palette sites use, or as GPL text. Loading a palette file now also offers
"merged, without duplicates", which adds only the colors the palette does not have; a
test checks that a duplicate is left out and that it is one undo step.

## Palette coverage

`xd_art_paint::coverage` measures how well a palette represents a picture: for every
visible pixel, the CIELAB distance (CIE76, the same measure the color reduction offers)
to the palette's nearest color. It gives the mean and the largest distance, the
distance at every pixel, and the picture's colors covered worst first (distance times
pixel count), each with its nearest palette color: the colors worth adding. A distance
of about 2.3 is the smallest difference people notice; 10 to 20 is an obvious one.

The heat map draws the distances as a picture, clear where a color is in the palette,
from dark red to pale yellow as the distance grows to a chosen top value. The report is
plain text with the numbers and the worst colors. Tests check that colors in the
palette cost nothing and clear pixels are not measured, that the color covered worst
comes first, that the heat map is hotter where the error is larger, and the report.

### Coverage and dither mixes in Studio

"Coverage and dither mixes" in the command palette opens a dialog with two parts.
"Measure the frame" measures the frame on screen against the palette and shows the
mean and largest distance and the eight colors covered worst, each with its distance;
a click on one adds it to the palette and measures again. "Heat map layer" puts the
heat map on a new layer called "coverage" (full heat at a distance of 20), and "copy
the report" puts the text report on the clipboard.

The mixes grid shows, for the first 16 palette colors, what a 50% dither of each pair
looks like from a distance (the two colors averaged). A click picks a pair; the row
below shows its ordered patterns from all of the second color to all of the first, with
the 2x2, 4x4 or 8x8 matrix of the color reduction. A click on a pattern makes it the
brush: the pattern ink with the pair as the drawing and background colors, gaps filled.
A test checks that the levels run from none of the first color through half to all.

## Palettes from pictures and back

`palops::extract` takes the distinct visible colors of a set of pixels (clear ones
skipped), at most a limit, in one of four orders: as first met reading row by row, by
perceptual lightness (darkest first), by hue (grays first, darkest first, then round
from red through yellow, green and blue), or by frequency (most used first). The order
is stable: the same picture always gives the same list, ties keep the order first met,
and the colors a limit leaves out are the last ones in that order, so extractions made
at different times can be compared line by line. A test checks each order, the limit,
and that repeating an extraction gives the same list.

The command line extracts from any file Studio opens, from the frame as shown or from
one layer by name, into any palette format by the output's extension:

    xd-art-cli extract sprite.xda -o colors.gpl --sort hue --limit 32
    xd-art-cli extract sprite.xda -o hero.hex --layer hero --frame 3

### Swatch layers

`xd_art_paint::swatches` draws a palette as a picture: one square swatch per color in a
grid, by the number of columns, the swatch size and the gap (clear) between swatches,
optionally with each color's index written in its corner in small digits, dark on light
colors and light on dark ones (swatches of 6 pixels or more). `put_swatches` puts it on
a new layer called "palette" from the canvas's top left corner, cut at the edges, as one
undo step. Tests check the grid size, swatch places and gaps, that the digits are where
they should be in a contrasting ink, and the new layer.

"Palette from pictures" in the command palette opens a dialog with both directions: it
takes the colors of the active cel, the active layer in every frame, the frame as
shown, or the selection in it, in any of the four orders and up to a limit (shown with
the count before applying), and makes them the palette; and it draws the palette as
swatches on a new layer with the chosen columns, swatch size and index labels. The
command line draws them too:

    xd-art-cli swatches sprite.xda -o palette.png --columns 16 --cell 8 --labels
