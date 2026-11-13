# xd-art-paint

Drawing and compositing for xd-art Studio: brushes, lines and shapes, flood fill, inks,
gradients, spray and smudge, symmetry, tiled drawing, selections, transforms, and the
compositor that turns a sprite's layers into one image with blend modes and onion skin.

It works on `xd-art-doc` documents and has no interface code, so everything is tested
without a window. The algorithms are the classic published ones (Bresenham, midpoint
ellipse, scanline fill, Scale2x, EPX), written for xd-art; see `docs/clean-room.md`.
