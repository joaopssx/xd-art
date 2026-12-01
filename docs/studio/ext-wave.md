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
