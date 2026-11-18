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
