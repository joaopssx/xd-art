# Editing

How changes are undone and redone, and the editing commands. The undo model itself
(transactions, tiles, structure copies, limits) is in `model.md`, "Undo".

## History panel

The history panel lists every step that can be undone, oldest first, under a "start"
line, then the steps that can be redone, dimmed and struck through (a new change would
drop them). Clicking a line goes straight back or forward to that point; a test jumps to
random points in random order and checks that each lands exactly on the state it had.

Each step shows a 16 pixel picture of the frame on screen right after it. The picture
is made once, when the step is finished, compositing only the few hundred pixels it
shows, so it costs the same on a large sprite as on a small one. It is kept on the step
inside the history (`History::note_newest`), so it moves with the step through undo and
redo and goes away when the step is trimmed; its bytes count against the history's
memory limit. Steps made before the picture could be taken, such as the ones a file is
opened with, have none.

## Branches

With "keep undone steps as branches" on in the preferences (off by default; it applies
to open documents at once and is saved with the preferences), a change made after
undoing keeps the steps that could have been redone as a branch instead of dropping
them. The history panel lists branches under the steps: the name (the label of the
branch's first step; click it to type another), how many steps it has and after which
step it forks, "pin" and "go". "go" goes back to where the branch forks, keeps what
could be redone there as a branch of its own, and redoes the branch to its end.

Branches share the history's memory limit. Past it, unpinned branches go first, oldest
first, before any old step; old steps a pinned branch forks after are never dropped.
Branch names and pins last while the document is open; branches are not saved in the
`.xda`, like the rest of the history.

## Where undo goes

Undo and redo go to where the step changed pixels: the frame showing them becomes the
current frame, and when the changed area is not wholly on screen the canvas moves (at
the same zoom) to center it. Steps that changed no pixels, such as a new frame or a
palette edit, leave the view as it is. The area is the bounds of the 64 pixel tiles the
step touched (`Sprite::step_area`), so it can be a little larger than the stroke.

The top of the history panel says how many steps there are and how much memory they
take out of the limit set in the preferences ("40 steps, 3.2 of 256 MB"); branches and
step pictures count too.

## Copy and paste

Copy takes the selected pixels of the active layer (or the whole cel without a
selection); "copy merged" takes what is seen, every visible layer together. Studio keeps
the pixels as RGBA with the place they came from, so a paste lands where the copy was
made, and puts a PNG on the system clipboard for other programs. A paste goes on a new
layer above the active one, onto the active layer, or into a new sprite; the pasted
pixels end up selected, so the move tool picks them up right away.

Pasting into an indexed sprite turns each color into a palette index. A color the
palette lacks takes the nearest palette color, or is first added at the end of the
palette while it has room (256 entries); adding the colors and placing the pixels are
one undo step. Transparent pixels stay transparent.

When a paste into an indexed sprite has colors the palette lacks, Studio asks first:
"Add them to the palette", "Use the nearest colors" or "Cancel", and says how many fit
when the palette has less room than needed. Pasting as a new sprite never asks: the new
sprite gets the clip's own colors.
