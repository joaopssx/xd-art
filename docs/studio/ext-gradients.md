# Gradients

Gradients made of color keys, the shapes they are drawn in, gradient maps, outlines
and gradients over time. Studio's older gradient tool (two colors or a palette ramp,
in bands) is in `tools.md`; this page is about the keyed gradients.

## Keys and color spaces

`xd_art_core::gradient::Gradient` is a list of keys, each a color at a position from 0
to 1, kept in order. Before the first key the gradient is the first color, after the
last the last one, and a position on a key is that key's color exactly. Between two
keys the colors mix in a chosen space:

- RGB, the stored numbers straight, what most programs do;
- linear light, the sRGB curve taken off first, which keeps the middle of a ramp from
  going dark;
- CIELAB or Oklab, straight lines in spaces made to look even;
- LCH, where lightness, chroma and hue move each on their own and the hue goes the
  short way round, the long way, clockwise or counterclockwise. A gray end takes the
  other end's hue, so a ramp to white does not turn through other hues.

Alpha mixes straight. Keys can be added, moved (they stay in order) and removed down
to the last one. The tests check that the ends are exact in every space, that one key
gives one color everywhere, that a gradient read backwards is its mirror within a
step, that editing keeps them in order, and that the hue paths give different middles.

## Easing between keys

Each key says how the segment after it moves toward the next key: evenly, smooth
(slow at both ends), in (slow at the start), out (slow at the end), or step, where the
key's color holds right up to the next key, which gives hard bands. The ends of a
segment stay exact whatever the easing, which a test checks along with step holding
and "in" being darker in the middle of a black to gray segment.
