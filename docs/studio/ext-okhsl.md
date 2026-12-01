# Perceptual color: Oklab, Okhsl and Okhsv

HSL and HSV are easy to compute but they do not match what the eye sees: a yellow and
a blue with the same HSL lightness look nothing alike, and turning the hue of a color
in HSL changes how bright it looks. For picking colors by eye I added Oklab, a
perceptual space, and the two picker spaces built on it, Okhsl and Okhsv.

## Where the math comes from

All of it is written from Björn Ottosson's two public articles: "A perceptual color
space for image processing" (2020), which defines Oklab and gives its matrices, and
"Two new color spaces for color picking - Okhsv and Okhsl" (2021), which builds the
picker spaces and explains how to find the edge of sRGB at every hue. No code was
taken from anywhere; the constants are the ones the articles print.

The code is `xd_art_core::ok`. Colors are `f32`, sRGB is gamma encoded and `0..=1`,
hue is a turn `0..1`.

- `from_srgb` and `to_linear_srgb` go between sRGB and Oklab.
- `okhsl_from_srgb` and `okhsl_to_srgb` go between sRGB and Okhsl (hue, saturation,
  lightness); `okhsv_from_srgb` and `okhsv_to_srgb` the same for Okhsv (hue,
  saturation, value).
- `cusp(a, b)` is the lightness and chroma of the most saturated sRGB color of a hue:
  the corner of the gamut at that hue, which both picker spaces are laid over.
- `okhsl_many` converts many colors at once, across threads when there are enough.
- `to_srgb` turns any Oklab color into sRGB. One outside sRGB keeps its lightness and
  hue, and its chroma is cut back to the edge of sRGB along the line toward the gray
  of the same lightness; it returns whether it had to cut, so the picker can say the
  color was out of range instead of quietly showing another one.
- `Cusps` keeps the cusp of a few hundred hues and blends between them, for drawing the
  gamut's edge on a wheel without working it out per pixel (the blended value stays
  within 0.01 of the exact one at 360 entries).

Lightness 0 is black and 1 is white whatever the hue and saturation. A gray has
saturation 0; the `f32` matrices leave about a millionth of chroma on a neutral gray,
so anything under 0.0001 counts as gray, far below a visible color.

## Accuracy and the blue corner

Every 16th value of each channel (4913 colors) is converted to each space and back
by the tests. Oklab comes back within 0.00003 per channel, Okhsl and Okhsv within
0.00012, all far under one 8-bit step (0.0039). The tests also check Oklab against
values worked out separately in double precision for white, black, middle gray and
the three primaries, and, over random hues and saturations, that lightness 0 is black,
lightness 1 is white and every result is a real sRGB color.

The round trip test found one real problem. The article finds the edge of sRGB at a
hue with a fitted polynomial and one Newton-like step, and at the hue of pure blue that
lands far from the right answer: Okhsl turned pure blue into a duller blue. The reason
is the shape of sRGB there. Walking out from gray toward pure blue, red goes slightly
negative (about -0.007 in linear light) a little before the corner and comes back to
zero right at it, so the slice of the gamut has a small notch. I now take the edge to
be where a channel goes negative for good. The fitted answer is kept when the channel
that goes negative just past it stays negative; otherwise the edge comes from a scan
of each channel refined by bisection. Colors inside the notch count as in range and
are clamped when shown. A second step on the fit, where the article stops at one,
fixed the purples, which were about one 8-bit step off.

## The wheel

`xd_art_ui::wheel` draws an Okhsl wheel: the angle is the hue (0 points right and
turns counterclockwise), the distance from the middle is the saturation, and the disc
shows one lightness. Making the picture means converting every pixel, so it is made
once per lightness and kept: the last eight pictures stay, keyed by their size and the
lightness rounded to a hundredth. Moving the point on the wheel only moves the marker;
moving the lightness bar makes a new picture the first time it lands on a hundredth.
A 200 pixel wheel takes about 7.8 ms to make in a release build on the machine in
[performance.md](../performance.md) (`cargo test --release -p xd-art-ui` with a
timing loop of ten wheels, removed afterwards).

## The color window

"Color window" in the command palette (Alt+W) opens a small window that floats over
the canvas: the wheel, a lightness bar under it, an alpha bar over a checkerboard, the
four values (H in degrees, S and L in percent, A from 0 to 255) and the color with its
hex code. A click or drag on the wheel or a bar sets the color; a click on a value
lets it be typed.

The window keeps its own color. It loads the foreground whenever the foreground
changes elsewhere, and changes things only through its buttons: make it the
foreground, make it the background, add it to the end of the palette (one undo step),
or switch to the color picking tool, whose pick then comes back to the window. Its
title bar moves it, the handle in its corner makes the wheel bigger or smaller (120 to
320 pixels), and where it is, how big and whether it is open are kept with the
preferences.

A gray has no hue, so the window keeps the hue and saturation it had: moving the
lightness all the way to white and back gives the same color again.

### Keys and buttons

While the window has the keys (after a click inside it), the arrows work on one of
its four values, the one underlined: left and right take a small step off it or add
one (1 degree of hue, 1 percent of saturation or lightness, 1 of alpha), Shift with
them takes a large step (15 degrees, 10 percent, 16), up and down choose the value
before or after it, and Ctrl+Backspace puts it back to its default (no hue, no
saturation, middle lightness, opaque). The hue goes round; the others stop at their
ends. A click on the wheel chooses hue or saturation, a click on a bar chooses its
value, and typing a value chooses it too. A click anywhere else gives the keys back
to Studio, so the arrows only reach the window while it has them. The seven keys are
in the shortcut editor like any other, under "color window".

Which buttons the window shows is chosen in the preferences, under Look: one switch
for each.

## Harmonies

`xd_art_core::harmony` places colors around the hue circle from a base color. The
hues are turns and wrap past zero, so a complement of 270 degrees is 90 and an
analogous pair around 5 degrees is 335 and 35. The schemes:

- complementary: the opposite hue;
- analogous: the hues on each side, 30 degrees away to start with;
- triad: thirds of the circle;
- rectangle: two pairs of opposites, 60 degrees apart to start with;
- square: quarters of the circle;
- split complementary: the two hues on each side of the opposite one, 30 degrees
  from it to start with;
- monochromatic: the same hue, with the lightness two and four tenths up and down
  (kept inside the range).

All but the monochromatic one keep the base's saturation and lightness and only turn
its hue. The color window works them out on Okhsl's hue, where a quarter turn looks
like a quarter turn whatever the colors; the older harmonies of the color panel turn
HSV's hue (`color.md`). For the three that have a spread, `spread_at` turns the
place a marker was dragged to back into a spread.

### Harmonies in the color window

A row of choices under the wheel shows one of the schemes on it: a small dot for each
color of the harmony, filled with that color, moving with the main point. For the
analogous, rectangle and split complementary schemes a dot can be dragged to widen or
narrow the scheme; the others have fixed places. The monochromatic colors share the
main point's place, so they show only as swatches.

The swatches of the harmony sit under the choices: a click makes one the foreground,
Shift and a click the background, and "add all to palette" adds the whole harmony to
the end of the palette as one undo step.

## Sliders

The color window has a second face, chosen at its top and kept with the preferences:
sliders instead of the wheel. They come in four groups. RGB has red, green, blue and
alpha (0 to 255). HSL has hue in degrees, then saturation and lightness in percent;
HSV has hue, saturation and value. Oklab has lightness in percent and the two opponent
axes, a (green to red) and b (blue to yellow), shown as they are from -0.4 to 0.4,
which covers all of sRGB.

Each bar is drawn as what dragging it would give: the saturation bar shows the color
from no saturation to full with its hue and lightness held, and so on. A bar changes
the color through its own space only, so HSL's saturation bar does not touch HSL's hue
or lightness. A gray keeps the hue the window had, so raising a gray's saturation
brings that hue back rather than red. An Oklab color outside sRGB is brought back by
keeping its lightness and hue. A click on a value lets it be typed in the same units.
The model is `xd_art_ui::sliders`, with tests for HSL and HSV round trips and for each
bar changing only its own channel.

The Oklab group stands where a CIE LAB one could. I chose Oklab here because the rest
of the window already works in it.

## Colors as text

Every color field takes text in the forms `xd_art_ui::colortext` reads: hexadecimal
with or without `#` (`RGB`, `RGBA`, `RRGGBB`, `RRGGBBAA`), `rgb(r, g, b)` and
`rgba(r, g, b, a)` with channels from 0 to 255 or as percentages, and `hsl(h, s%, l%)`
and `hsla(...)` with the hue in degrees. Alpha is 0 to 1 or a percentage. Commas,
spaces and a `/` before alpha all separate values, so the forms web pages use paste
as they are. Text that is none of these gets a short reason in the status line (a
missing parenthesis, a wrong number of hex digits) and the field's color stays.

Ctrl+V (Cmd+V on macOS) in any open field pastes the first line of the clipboard into
it. The color window's hex code opens such a field with a click, and its paste button
reads the clipboard straight into the window's color. The color panel's hex field
reads the same forms; a color with alpha sets the alpha of the edited color too.

## Hue modes, ramps and wheels

`xd_art_core::ramp` makes ramps between two colors and whole wheels of colors. How it
walks the hue circle is a hue mode, and each mode is a wheel of its own:

- RGB is the light wheel, HSV's hue as it is: red, green and blue a third apart, and
  red's opposite is cyan.
- RYB is the painter's wheel: red, yellow and blue a third apart, red's opposite green
  and yellow's purple. I made it by stretching HSV's hue piece by piece so that red
  (0 degrees of HSV), orange (30), yellow (60), green (120), blue (240) and violet
  (300) land on sixths of the wheel, with straight lines between them. Going back is
  the same pieces read the other way, so a place and its hue convert both ways.
- RYGB has four primaries a quarter apart: red, yellow (60), green (120), blue (240).
- Oklab uses Okhsl's hue, where equal steps look equal.

RGB, RYB and RYGB use HSL for saturation and lightness, Oklab uses Okhsl.

A ramp has a hue mode, a curve (even steps, or smooth: smaller steps at the ends) and
a path for the hue (the short way round or the long way). Its two ends are exactly
the two colors given, hue, saturation, lightness and alpha move together in between,
and a gray end takes the other end's hue, so a ramp from a blue to white stays blue
instead of turning through red. Two equal ends give copies of that color. A wheel is
`n` colors evenly around a mode's wheel with one saturation and lightness, starting
at red.

HSL and HSV themselves live in `xd_art_core::hsl`, shared by the ramps and the
color window's sliders.

### Ramps and wheels in the color window

The window's "ramps" button shows a part under it for ramps and wheels. There the hue
wheel is chosen (RGB, RYB, RYGB or Oklab), with even or smooth steps, the short or
the long way round, and how many colors (2 to 32). Two strips show the results: the
ramp from the foreground to the background, and a whole wheel with the window's
saturation and lightness. Each can be added at the end of the palette or used as a
new palette; the ramp can also be written over the range marked in the palette,
spread so that its ends land on the range's ends whatever its length. Each of these
is one undo step.

The harmonies turn on the same wheel: with RYB chosen, red's complement is green and
not cyan. On RGB, RYB and RYGB they keep HSL's saturation and lightness.

## Shifting hue in bulk

The batch shift of hue, saturation and lightness, with its choice for the grays, is a
filter like the others: see "Hue and saturation" in [filters.md](filters.md).

## Wheels for other spaces

What a place on the wheel means is a `wheel::Map`. Okhsl is laid over the edge of
sRGB, so every place is a color the screen can show. CIE LCH is not: its radius is
chroma from 0 to 150, more than any sRGB color has at most hues, so part of the disc
describes colors sRGB cannot show. Those places are drawn at a third of their opacity
in the nearest color that fits, and the pixels just inside the edge of sRGB are drawn
light, an outline of the gamut on the wheel. The pictures are kept per map, size and
lightness like before.
