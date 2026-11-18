# Color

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
