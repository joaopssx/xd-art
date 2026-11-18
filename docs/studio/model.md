# The document model

`crates/xd-art-doc` holds everything a Studio drawing is. It has no interface code and
does no file I/O, so all of it is tested without a window.

## Sprite

A sprite has a width and height (1 to 8192 by default; the limit is set when it is
made), a color mode, a palette, a tree of layers, a list of frames, the cels where
layers meet frames, animation tags, slices, and free-form `key = value` metadata.

## Color modes and pixels

- **RGBA**: four bytes per pixel, not premultiplied.
- **Indexed**: one byte per pixel, an index into the palette. One palette entry can be
  the transparent index.
- **Gray**: a gray value and an alpha.

Every pixel is read and written as one `u32` whatever the mode, so tools and undo move
pixels around without caring which mode the sprite is in. `Sprite::rgba` turns a value
into a color and `Sprite::value` a color into the closest value.

Converting between modes:

- Indexed or gray to RGBA: indices become their colors, grays equal channels.
- RGBA to gray: the BT.601 lightness, alpha kept.
- To indexed: pixels with alpha under 128 become the transparent index. If the sprite
  has a palette, every other pixel takes its closest color (redmean distance) and a
  transparent entry is added when needed. Without a palette, one is made from exactly
  the colors used when there are 255 or fewer, else by the conversion engine's k-means
  quantizer.

## Palette

Up to 256 colors, each with an optional name. Inserting, removing, moving and swapping
colors all return where every old index went, and the sprite remaps its indexed pixels
with that map, so editing the palette never changes what is drawn. Removing a color
that is in use moves its pixels to the closest remaining color. Changing a color's value
is the one edit that does change the picture, on purpose: that is how palette swaps work
in indexed art.

## Layers and groups

Layers form a tree. An image layer has pixels; a group holds other layers. Each layer
has a name, visibility, a lock, an opacity and a blend mode. Layers are listed bottom to
top. A group cannot be moved into itself or into one of its own groups.

## Frames and cels

Frames have a duration in milliseconds. A cel is where an image layer meets a frame: an
image, its position on the canvas and an opacity. A cel's image only covers the part
that has been drawn on and grows when drawing goes further, so empty areas cost nothing.

Cels are linked when they show the same image: drawing on one changes all of them.
Linking, unlinking (which copies the image), moving, copying and clearing cels are all
single steps. Frames can be inserted, duplicated (linked cels stay linked), removed,
moved and reversed, and their cels, tags and slices follow.

## Tags and slices

A tag names a range of frames, with a color and a play direction: forward, reverse or
ping-pong (`0 1 2 3 2 1`, the ends not repeated). Tags stay on the same frames when frames
are inserted or removed before them.

A slice is a named rectangle for game engines: a hit box, a nine-patch, a pivot point.
It has keys, each holding from its frame until the next key, so a slice can move with
the animation.

## Selection

The selection is a mask with a byte per pixel. Rectangles, ellipses, lassos and the
wand build masks; they combine with the current selection by replacing, adding,
subtracting or intersecting. A selection can be inverted, grown, shrunk, smoothed and
feathered, and saved under a name. Tools count a pixel as selected from 128 up.

The selection is not part of the undo history: it changes far more often than the
drawing, and each step would cost a byte per pixel.

## Shared pixels

Images are kept behind a shared pointer. Copying a sprite (a duplicate, a backup, the
copy an export works on) or a cel copies the pointers, not the pixels; the first change
to an image that is shared makes that image's own copy (copy on write). Undo and redo
go through the same path, so a copy never sees the other's changes.

`Sprite::stats` counts frames, layers, groups, cels, distinct images, the memory the
pixels take (a shared image once), the pixel values drawn, the total duration, tags
and slices.

## Undo

Every change happens inside a transaction, and a transaction is one undo step: a whole
pencil stroke, a palette edit, a new layer. Methods called with no transaction open
make one of their own.

- **Pixels** are tracked in 64x64 tiles. The first write into a tile copies it; closing
  the transaction keeps `after XOR before` for the tiles that changed. The same buffer
  undoes and redoes. It is stored packed (runs of zeros as a count), since every byte
  that did not change is zero.
- **Structure** (layers, frames, cels, tags, slices, palette, size) is copied before the
  first change and after the last. Those copies hold image ids, never pixels.

That only works if an image never changes size or mode under the same id, so growing a
cel, converting the color mode and every whole-canvas operation make new images, and
the old ones stay while the history refers to them.

The history keeps 500 steps and about 256 MB by default (both can be changed). Past
either limit the oldest steps go, and the count is kept so the interface can say so.
`undo_to(n)` jumps straight to any point of the list.

### Branches

Off by default (`Sprite::set_history_tree`). When on, a new change made after undoing
does not drop the steps that could have been redone: they become a branch that forks
where the change was made, named after its first step. `switch_branch` goes back to
where a branch forks, keeps the steps that could be redone there as a branch of their
own, and redoes the branch's steps, so nothing is lost by moving between them. A branch
that forked from a point inside the steps being stashed is copied to fork at the new
point, with the steps between in front, so it stays reachable.

Branches count against the memory limit. When it is passed, unpinned branches go first,
oldest first, before any old step. Old steps a pinned branch forks after are never
dropped, even past the limits; a branch whose fork point was dropped by the step limit
goes with it. Turning branches off drops them all.

`docs/decisions.md` has the reasons for this design and the alternatives.

## Canvas operations

Resizing the canvas around an anchor, cropping (to a rectangle or the selection),
trimming the empty border of all frames, flipping and turning the whole sprite are
each one undo step; cels, slices and the selection move with the pixels. Scaling the
whole sprite uses the scalers in `xd-art-paint`, through the same mechanism
(`Sprite::remake`).

## Tests

Besides the unit tests in each module, `src/props.rs` generates random sequences of up
to 40 edits (drawing, frames, layers, links, tags, palette, canvas operations, refused
edits included) and checks that undoing all of them gives back the start and redoing
all of them the end, both at once and step by step, and that jumping to any point of
the history in any order (what a click in the history panel does) lands on the state
recorded there.
