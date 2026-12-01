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
