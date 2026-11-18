# Layers, frames and animation

## Layers panel

Each row has an eye (shown or hidden) and a lock, then the name; double click the name
to rename it. Rows can be dragged: a line shows where the layer will go, inside a group
when dropped on one. The background layer is marked (`sprite.md`).

- **Alt+click on the eye** shows that layer alone (and opens the groups around it so it
  can be seen); Alt+click again shows every layer.
- **Alt+click on the lock** locks every other image layer, so only that one can be drawn
  on; Alt+click again unlocks them all.

Both are one undo step. The panel draws every row; it stays quick for the few hundred
layers a sprite has, and is not virtualized.

## Merging and flattening

**Merge down** puts the active image layer into the image layer right below it, frame
by frame, applying its blend mode and opacity while merging; the result keeps the lower
layer's name and settings. **Flatten** replaces every layer with one holding what is
seen in each frame, and drops hidden layers. **Flatten, keep hidden layers** flattens
only what is shown at the top level: hidden layers stay as they were, where they were,
and the flattened layer takes the place of the lowest shown one. When the background
layer is flattened, the new layer is the background.

Tests merge a multiply layer at a third opacity into an opaque layer under a screen
group at half, flatten the same sprite, and check every pixel looks as before (within
one level of rounding); and that keeping hidden layers keeps them and the background.
Merging into a lower layer that is itself not opaque or not normal can change what is
seen, since the merged pixels then take that layer's settings too.

The layers panel menu has "merge down", "flatten" and "flatten, keep hidden layers".

## Background from a layer, and back

`Sprite::make_background` turns any image layer into the background, as one undo step:
it moves to the bottom of the top level, every frame gets a cel covering the canvas,
and its pixels are laid over the background color, so nothing in it stays transparent
(a half transparent red over blue becomes the purple between them). A background the
sprite had becomes a plain layer first. Making it a plain layer again only takes the
mark away; the pixels stay as they are, now opaque. A test goes there and back and
checks the pixels, the place in the stack and the undo step.
