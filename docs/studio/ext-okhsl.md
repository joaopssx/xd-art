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
