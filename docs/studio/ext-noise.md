# Noise

Studio's noise generators make clouds, marble, terrain and water from smooth random
values. All of it is in `xd_art_gen::noise`; the generators that use it come later in
this page.

## Simplex noise

`noise::simplex::Simplex` is gradient noise on a simplex lattice in two, three and
four dimensions: `noise2(x, y)`, `noise3(x, y, z)` and `noise4(x, y, z, w)`, each
giving a value from -1 to 1. A seed (64 bits) picks a shuffle of 1024 numbers through
a linear congruential generator, and the shuffle picks a gradient for every lattice
corner. The same seed and the same point give the same value on every machine; the
reasons are in [decisions.md](../decisions.md) (2026-11-29).

Values are 0 on the lattice points, change smoothly in between, and average about 0.
Their spread was measured on a 160 by 160 grid: a standard deviation of about 0.54 in
2D, 0.39 in 3D and 0.25 in 4D. The scale that brings the largest values to about 1 was
found from the largest raw value over 640 000 samples on four seeds, and the result is
clamped so a rarer larger value stays in range. `noise::unit` turns a value into
0 to 1 and `noise::gray` into a gray level.

`noise::fill` writes any noise into a buffer row by row, split across threads, with
nothing allocated per cell, and stops when the generator is cancelled.

Sampling allocates nothing: the gradient tables are made once, on first use, and
`crates/xd-art-gen/tests/alloc.rs` counts allocations over thirty thousand samples in
2D, 3D and 4D to check that it stays at zero. A fill on one thread and on eight gives
the very same buffer, and a cancelled fill stops before writing. The skew factors of
each dimension are written out as constants (a test checks them against their
formulas) instead of being worked out for every point. `cargo bench -p xd-art-bench
--bench noise` times a 2D fill of 256 and of 1024 pixels square on every core; the
numbers are in [performance.md](../performance.md).

The tests pin the values down. A fingerprint of a 64 by 64 grid for seed 7, every
value rounded to a millionth, is written in the test for 2D, 3D and 4D, and the same
fingerprints come out of debug and release builds; a change to the noise that alters
any saved picture fails there first. A property test throws random seeds and points
between -10 000 and 10 000 at all three and checks that every value is a number from
-1 to 1.

## Fractal noise

`noise::fractal::sum` adds octaves of a base noise: octave `k` samples it at
`lacunarity^k` times the frequency and weighs it `gain^k`, so with the defaults (four
octaves, lacunarity 2, gain 0.5) each octave is twice as fine and half as strong as
the one before. Gain is also known as persistence. The sum is divided by the total
weight, so it stays from -1 to 1 for any number of octaves (1 to 16; other counts are
brought into range). Every octave after the first is moved by a fixed offset, so the
octaves do not all pass through zero at the same points. One octave is exactly the
base noise, which a test checks; another checks that eight octaves change faster from
pixel to pixel than one.

## From settings to a picture

`noise::field::Field` holds a noise picture's settings: the seed, the scale (about how
many pixels one feature spans), the origin (x, y and a third coordinate that picks a
slice of the noise, which gives another picture with the same seed), the radius (how
large a patch of noise the picture covers: 2 shows twice as much at the same scale),
the octaves and the levels. A pixel samples the 3D noise at `origin + (x, y, 0) /
scale * radius`, goes through the octaves and is brought to 0 to 1.

With 2 or more levels the value is cut into that many flat steps, ends included, so
3 levels give exactly 0, 0.5 and 1; that is how a height map gets terraces or a
picture fits a small palette. `quantize` does the cut, and a test checks that a
picture with 3 levels has exactly three values.

The picture runs from one color to the other, mixed in linear light: both are taken
out of the sRGB curve, mixed, and put back. Halfway from black to white is then 188,
not 128, the gray that looks halfway, and ramps between two colors do not sag in the
middle.

## Tiles

A tileable picture (`Field::tile`) repeats without a seam on both axes, so copies laid
side by side join. Each axis becomes a circle in the 4D noise: x walks round one
circle and y round another, so the column past the last one is the first column again,
and the row past the last is the top row. Each circle is as long as the patch the
picture would cover flat, so a feature has the same size tiled or not; the origin's
third coordinate still picks another slice. A test samples the column just past the
edge and finds the first column within 1e-12 (the only difference is the rounding of
the turn), and the same for rows.

The circles' points come from `noise::circle`, a cosine and sine worked out from
their power series with additions and multiplications only, so a tile is the same on
every machine; the platform's own `sin` and `cos` do not promise the same last bits
everywhere. It is exact at whole and quarter turns and within 1e-15 of the platform's
elsewhere.

## Animation that loops

`Field::render_frames` makes the frames of an animation that loops: time walks round
a circle through two more coordinates of the noise, so the frame after the last one
is the first again and the loop has no jump. A `Motion` has the number of frames (1
to 256), the frames per second (1 to 60), from which each frame's duration comes
(`duration_ms`: 12 frames a second is 83 ms a frame), and the speed, how far through
the noise one loop goes: more speed, more change from frame to frame.

Tiled and animated at once is possible too. The tile's two circles and the circle of
time need six coordinates, so the simplex noise also works in 6D (`noise6`), with its
own skew factors, gradients (every vector of -1, 0 and 1, made unit length) and scale
(114, measured like the others).

What the tests check, with a tolerance of 1e-12 (the rounding of a whole turn, the
only difference there can be): the moment after the last frame gives the first frame's
values, still or tiled, while the middle of the loop differs from both; a tiled
animation has no seam at any of its frames, column past the edge against the first
column and row past the edge against the top row; and in rendered frames with six
levels, pixels next to each other across the edge differ no more than pixels next to
each other inside.

## The noise dialog

"Noise generator" in the command palette opens a dialog with every setting: the seed,
scale, radius, origin x and y, octaves, lacunarity, gain and levels, the width and
height of the picture, still or animated, tileable or not, and for an animation the
frames, frames per second and speed. Each number has minus and plus buttons and can
be typed after a click; every value is kept in its range. The two colors start as the
background (for the lowest values) and the foreground (for the highest), and can be
taken from them again or swapped.

The preview follows the changes. It waits 150 ms after the last one, so dragging
through values does not start a picture for each, and is made in the background at a
reduced size, at most 96 pixels on its longer side, with the scale reduced by the same
ratio, so it shows the same picture smaller (a test checks that a point of the reduced
picture has the value of the matching point of the full one). An animation previews
its first frame. When the full picture will take half a second or more, the dialog
says about how long, from what the preview took per pixel.

The settings the dialog was closed with come back when it opens again, in this
session or the next: they are kept in `noise.json` next to the config file, read only
when the dialog opens.

### Presets and making the picture

Four presets come with the dialog: clouds (large soft shapes, sky blue to white),
marble (many strong octaves, dark to light stone), terrain (eight flat levels, from
green lowland to sand) and water (a few octaves cut into five levels, tileable, deep
to light blue). A preset only fills in the look: scale, octaves, lacunarity, gain,
levels, tiling and the two colors. The size, the mode and the frames stay as they
were. "Save as a preset" keeps the current look under a name of one's choosing
(saving under a name already there replaces it), and the small x next to a preset of
one's own forgets it. The user's presets are in the same `noise.json`.

"Make" with "a new sprite" chosen makes the picture at its real size in the
background and opens it as a new sprite: one frame, or one frame per frame of the animation, each lasting
1000 / fps milliseconds (`xd_art_gen::noise::sprite::new_sprite`). While it works the
button reads "stop" and stops it; closing the dialog stops it too, and nothing is
opened then.

## Into a sprite

With a sprite open, the dialog can also put the noise on a new layer, placed above
the active one, or on the active layer itself, where only the pixels inside the
selection change when there is one. The picture is then made at the sprite's size. An
animation writes its frames from the frame on screen onwards, adds frames at the end
when the sprite has too few, and gives those frames the duration from the frame rate.
Everything is one undo step called "generate noise", and a locked layer or a group is
refused without changing anything (`xd_art_gen::noise::sprite::put`).

"Palette colors" replaces the two colors with the palette: the values are spread over
the palette's entries in order, so with 0 to 1 cut into as many parts as the palette
has colors, each part takes the next entry. In an indexed sprite that is the index
itself, which is what an indexed picture wants.

## Command line and scripts

`xd-art-cli noise` makes the same pictures without a window, with every setting as an
option, and writes any format Studio writes (`docs/cli.md`). A test there makes a seed
7 picture and checks a hash of its pixels against one recorded when it was written, so
a change that alters saved pictures shows up. Document scripts have `noise.sample` and
`noise.image` (`scripting.md`).
