# Color

The color panel works in RGB and HSV. For picking by eye there is also the color
window, an Okhsl wheel whose lightness and hue match what the eye sees; it and the
Oklab math under it are in [ext-okhsl.md](ext-okhsl.md).

## Wheels and harmonies

Harmonies turn a color's hue and keep its saturation and value: the complement (half
a turn), the analogous colors (30 degrees each way), the triad (thirds), the split
complement and the tetrad (quarters). A gray has no hue and comes back alone. The hue
turns on one of two wheels (`xd-art-gen/src/palettes.rs`):

- **RGB**, the light wheel: red, green and blue are the primaries; red's complement is
  cyan.
- **RYB**, the painter's wheel: red, yellow and blue are the primaries; red's
  complement is green and yellow's is purple.

`to_ryb` turns a color into red, yellow and blue amounts with the method of the
computational RYB literature: take out the whiteness and the blackness, move the yellow
that red and green share into its own amount, split green into yellow and blue, keep
the strongest amount as it was, and put the blackness back. `from_ryb` undoes each
step, so a color comes back within rounding (a test checks every color on a grid of
17 steps per channel; none is off by more than 2). On the RYB wheel the hue of the
amounts is turned and the result brought back to RGB.

## Tints, shades and tones

`mixes` gives steps from a color toward white (tints), black (shades) or middle gray
(tones), the color itself first and the last step most of the way, never all of it.

In Studio the color panel shows the harmonies of the color being edited, with
"painter's wheel" to turn them on the RYB wheel instead of the RGB one, and three rows
of six: tints, shades and tones of it. A click on any of them makes it the color being
edited.

## Foreground and background

The arrows next to the two color squares, Alt+X, or a click in the middle of the tool
wheel swap the foreground and background colors. "Default", or Alt+D, sets them back:
black and white, or in an indexed sprite the first and last palette colors that are
not the transparent index (`Sprite::default_colors`). Both keys can be changed in the
shortcuts editor. Neither is a plain letter, because X is the eraser's key.

In an indexed sprite a line under the squares gives the palette index of each color
("-" when the color is not exactly in the palette). When the two colors are so close
that one cannot be told from the other, a contrast ratio under 1.1 by the WCAG 2
formula (`xd_art_doc::color::contrast`, where 1 is the same color and 21 black on
white), the same line says so. Anything above that shows nothing.

## The palette

Moving, swapping and adding palette entries keep every indexed pixel's color: the
pixels are renumbered with the entries, and the transparent index follows its entry. A
test makes 60 random moves, swaps and insertions on an indexed sprite with a
transparent index and checks after each that what is seen did not change and the
transparent index still names the same color, then undoes them all and finds the
palette and pixels exactly as they were.

"Ramp" in the palette panel adds six colors from the current color to the background
color at the end of the palette and marks them. With a range marked (Shift and click
on two swatches), "blend" recolors the entries strictly between its ends as an even
blend from one end to the other, in place, as one undo step; in an indexed sprite the
pixels using them change with them.

The sort buttons order the palette by:

- hue: grays first, dark to light, then around the wheel from red, so the grays do not
  scatter through the colors;
- saturation: HSV saturation, grayest first;
- lightness: Rec. 601 luma, dark first;
- rgb: the color as one number, red, then green, then blue;
- most used: by how many pixels use each color;
- whiteness: the smallest of the three channels, the white mixed into the color, least
  first.

"Reverse" turns the order around (with hue the grays stay first, reversed among
themselves). Colors that compare equal keep their order either way. "Keep the picture",
on by default, renumbers indexed pixels with their colors so nothing seen changes; off,
pixels keep their numbers and show the color now there, which recolors the picture,
and the transparent index stays at its number. With a range marked, "marked only" sorts
just that range and leaves the rest in place. A sort is one undo step. A test sorts a
two-layer, two-frame indexed sprite with a transparent index and a half see-through
layer by every key, both ways, over the whole palette and over ranges, keeping the
picture, and checks that every composited frame is unchanged and that undo gives back
the exact palette. The order comes
from `xd_art_paint::palette_sort` and is applied by `Sprite::palette_reorder`.

Swatches are 12 to 40 pixels on a side, in steps of 4 with minus and plus. "Fit"
instead picks the largest whole size at which the whole palette fits the panel's area
as last drawn, with the 2 pixel gaps (`swatches::fit`); a palette too large for the
area at 12 pixels scrolls. Minus or plus turns fitting off. A test checks the size
chosen and that it always holds every swatch or is the smallest.

## Built-in palettes

"Built in" in the palette panel lists the palettes that come with xd-art, with how many
colors each has; hovering shows where it comes from. Typing filters them by name (any
case), and the buttons by size: any, up to 4, up to 16, up to 64, or more than 64. Only
the names, counts and sources are read to draw the list; a palette is built when it is
picked, and then the usual question asks whether to replace the palette keeping the
pixels' colors or their numbers, or to add it at the end. A test checks that each one
builds with the count it declares and repeats no color.

| name | colors | source |
|---|---|---|
| `pico-8` | 16 | the published palette of the PICO-8 fantasy console (Lexaloffle) |
| `game-boy` | 4 | the four greens commonly used to emulate the original Game Boy screen; the hardware had no RGB values, these are a widespread convention |
| `cga` | 16 | IBM CGA RGBI colors, with color 6 as brown like the IBM 5153 monitor showed it |
| `cga-0-high`, `cga-1-high` | 4, 4 | the two four color palettes of CGA 320x200 graphics at high intensity, taken from the 16 CGA colors |
| `ega-64` | 64 | EGA, two bits per channel, computed; the Sega Master System has the same 64 |
| `html-16` | 16 | the 16 basic color keywords of HTML 4.01 and CSS, as the W3C specifications define them |
| `teletext-8` | 8 | teletext and the BBC Micro: each channel fully on or off, computed |
| `zx-spectrum` | 15 | ZX Spectrum normal and bright colors; the machine had analog levels, so normal is shown at `d7` as many emulators do, a convention and not a measurement |
| `cpc-27` | 27 | Amstrad CPC, three levels per channel, computed (half shown as 128) |
| `solarized-16` | 16 | Solarized by Ethan Schoonover, released under the MIT license |
| `nord-16` | 16 | Nord by Arctic Ice Studio, released under the MIT license |
| `1-bit` | 2 | black and white |
| `gray-4`, `gray-16` | 4, 16 | evenly spaced grays, computed |
| `dungeon-16` | 16 | made for xd-art |
| `blocks-24` | 24 | made for xd-art, for block game textures |
| `ember-8` | 8 | made for xd-art, a fire ramp |
| `tide-12` | 12 | made for xd-art, water from deep to foam |
| `night-editor-16` | 16 | made for xd-art, in the spirit of dark code editor themes; not a copy of any theme |
| `console-32` | 32 | made for xd-art, in the spirit of 8-bit console palettes; not a copy of any console's |
| `web-216` | 216 | the web safe color cube, computed |
| `rgb-332` | 256 | 3-3-2 bit truecolor, computed |

What was left out on purpose, and why, is in [credits.md](../credits.md#built-in-palettes).

## Palette files

Palette files (GIMP `.gpl`, hex lists, JASC-PAL, and the colors of a PNG) are read and
written by `xd-art-fmt/src/palette.rs`. Opening one, from the palette panel or by
dropping it there, asks how to load it:

- **replacing, pixels keep their colors**: in an indexed sprite each pixel takes the
  closest color of the new palette;
- **replacing, pixels keep their numbers**: each pixel keeps its palette number and
  shows the new palette's color there (a number past the end takes the last color),
  for swapping in a recolored version of the same palette (`Sprite::set_palette_as_is`);
- **added at the end**, as far as there is room up to 256.

Each is one undo step. "For new sprites" keeps the active palette, as a GIMP file
named `new-sprite-palette.gpl` next to the config file, and new indexed sprites start
with it instead of transparent, black and white; it is read when a sprite is made,
not when Studio starts.

## Palettes from pictures

`palettes::extract` makes up to a given number of colors from the opaque pixels of one
or more pictures. When the pictures have no more distinct colors than asked for, it
gives exactly those, the most used first; before, it clustered anyway and filled the
rest of the list with black entries the pictures did not have, which a test found
when asking for 8 colors from a picture with 5. With more colors, it clusters them
(k-means) and drops any repeats.

In Studio the palette generator's "from the sprite" takes colors from every cel (as
before), from the frame shown as it is seen, or from the selected part of it; the
button under the kind switches between them. The colors made are shown before they are
used, and "replace" or "add" puts them in the palette as one undo step.
