# The sprite

## Properties

"sprite properties" (Ctrl+Alt+P, Cmd+Alt+P on macOS) shows what the document holds:
size, color mode, palette entries, frames and the length of all of them together, image
layers and groups, cels and the distinct images behind them (fewer when cels are
linked), the pixel values drawn, tags, slices, the memory the pixels take (an image
shared by several cels or copies counts once) and the memory of the undo history. The
numbers come from `Sprite::stats` and are worked out when the dialog draws.

## Duplicate

"duplicate sprite", in the properties dialog and the command palette, opens a copy of
the document as a new untitled document, at the same frame. The copy has no undo
history and shares its pixels with the original until either changes an image (see
`model.md`, "Shared pixels"), so duplicating a large sprite takes no time and no memory
up front.

## Color modes

A sprite is RGBA, indexed or gray (gray keeps an alpha per pixel). Changing the mode
converts every image (`Sprite::set_mode`, one undo step; the old images stay for undo):

- to RGBA: indices become their palette colors, grays equal channels;
- to gray: the lightness of each color, alpha kept;
- to indexed: pixels with alpha under half become the transparent index; with a palette
  every other pixel takes its closest color, and a transparent entry is added if one
  is needed; without one the palette is built from the colors used (quantized when they
  are more than fit).

**Ordered dithering** (`set_mode_dithered`, strength 0 to 100) applies when becoming
indexed: each color is moved up or down by up to 64 levels at full strength following
a 4x4 ordered pattern before its closest color is taken, so a gradient becomes an even
pattern of the palette's colors instead of bands. The pattern (0 to 15 over each 4x4
square, built the usual recursive way from a 2x2 one) is laid in canvas coordinates,
so cels side by side line up. A test turns a flat middle gray into a black and white
palette: without dithering every pixel takes one color, with full dithering about half
are white.

In Studio, "change the color mode" (in the command palette) opens the Color mode
dialog: the mode now, buttons for RGBA, indexed and gray, and for a sprite becoming
indexed the dither strength (0, 25, 50, 75 or 100%). Under them it says how many colors
are drawn now and how many there will be (and the palette size for indexed), worked out
by converting a copy of the sprite whenever a choice changes; the sprite itself only
changes on "Change", as one undo step.

## Canvas size

Resizing the canvas keeps the drawing at one of nine anchors (the corners, the middle
of each edge, the center): `Anchor::offset` says where the old canvas lands in the new
one, rounding toward the start when the difference is odd. Cels, slices and the
selection move with it; growing adds transparent room, shrinking cuts. A test resizes
a small sprite to many sizes around every anchor and back, and checks the cel lands
where the offset says and the canvas comes back the same.

The Canvas dialog shows, next to the anchor picker, a small picture of what resizing
would do: the new canvas filled, and the outline of the old one where the anchor puts
it (reaching outside the new canvas when it shrinks). It follows the size sliders and
the anchor as they change.

## Turning and flipping

Flipping the sprite (left to right or top to bottom) and turning it a quarter, a half
or three quarters move every cel, slice (with its center and pivot) and the selection
with the pixels, as one undo step. Each distinct image is turned once, linked cels keep
sharing it, and the images are turned on several threads at once
(`docs/performance.md`).

## Trimming

- **Trim the canvas** crops away the empty border around everything drawn on any frame.
  With a margin, that many empty pixels stay around the drawing, as far as the canvas
  reaches (`Sprite::trim_with_margin`).
- **Trim cels** shrinks each cel's image to what is drawn in it and drops cels with
  nothing drawn, without changing the canvas or anything seen; linked cels stay linked.
  Cels grow while drawing near their edge, so this gives back that memory.

Both are one undo step. A test checks that trimming cels leaves the picture exactly as
it was. Others check the edges: a sprite with nothing drawn and one with
every pixel drawn are left as they are, and content in two frames is trimmed to the
area of both with every pixel keeping its place relative to the others.

The Canvas dialog has "trim empty borders", "trim, keep 1 pixel" (a margin of one) and
"trim cels" next to each other; each says so in the status bar when there was nothing
to trim.

## Background

A sprite can have a **background layer**: the bottom layer of the top level, an image
layer, marked as such (`Sprite::set_background_layer`). Erasing on it paints the
sprite's **background color** instead of leaving transparency; erasing anywhere else
works as before. The background stays at the bottom: a layer added or moved there goes
right above it, and the background itself cannot be moved. The color is opaque white
unless set (`Sprite::set_background`); both are one undo step and are saved in the
`.xda` (the color after the mode in `INFO`, the mark as bit 2 of the layer's flags), so
older files read as no background layer and a white color.

In Studio a new sprite with a white or black background starts with a background layer
named "Background" in that color; a transparent one has none. The layers panel marks
the background layer. "make the active layer the background, or not" moves the active layer to the bottom as the background (see `animation.md`), or makes the background a plain layer, and
"use the current color as the background color" sets the color erasing gives back
(both in the command palette, each one undo step).

## Pivot

A sprite can have a pivot: the pixel a game places it by (the feet of a character, the
middle of a coin). Each frame can have its own pivot in place of the sprite's, for a
frame where the character leans or jumps. `Sprite::pivot(frame)` gives the frame's own
pivot, else the sprite's, else none. Setting either is one undo step; a pivot may lie
outside the canvas. A new frame copied from another takes its pivot along, and cropping,
resizing the canvas, scaling, turning and flipping the sprite move every pivot with the
pixels. Nine presets name the corners, the middles of the sides and the center: 0, the
middle (`width / 2`) or the last pixel across, and the same down.

In Studio, "set the pivot" (command list) opens a small dialog: a three by three grid
of the presets, the pivot's place, "this frame only" (set the shown frame's own pivot
instead of the sprite's), "place with a click" (the next press on the canvas puts it
there) and "clear". A cross marks the shown frame's pivot on the canvas whenever there
is one. Sheet exports write it in the frame data (`docs/studio/format-xda.md`). The
pivot is the sprite's and its frames'; the move tool still turns a selection about the
middle of its box.
