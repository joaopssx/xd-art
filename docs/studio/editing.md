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

## Text

Text is drawn with bitmap fonts, pixel for pixel, never smoothed
(`crates/xd-art-paint/src/text.rs`).

**The built-in font**, Studio 5x7, was drawn for xd-art: the 95 printable ASCII
characters, 7 pixels high, most 5 wide (narrow ones such as `i`, `l` and `!` less), one
pixel between letters and 9 from one line to the next. Letters with a tail (`g`, `j`,
`p`, `q`, `y`) keep it inside the 7 rows so every line has the same height. It lives in
`assets/fonts/studio-5x7.txt` and is part of the program.

**Font files.** Two formats are read:

- xd-art's own text format, the one the built-in font uses: `name`, `height`,
  `spacing` and `line`, then each glyph as `char <code>` followed by `height` rows of
  `#` (drawn) and `.` (empty). Glyphs may differ in width; lines starting with `#`
  outside a glyph are comments. Errors give the line number.
- BDF (the Glyph Bitmap Distribution Format, Adobe's public specification 2.1), the
  format many free pixel fonts come in. Glyphs sit on the baseline from `FONT_ASCENT`
  and `FONT_DESCENT`, advance by `DWIDTH`, and are placed by `BBX`.

Text is laid out from the top left corner; a new line moves down by the font's line
height and a tab is four spaces. A character the font lacks is drawn as the font's `?`,
or left out when it has none either.

**In Studio**, "draw text" (Ctrl+Alt+T, Cmd+Alt+T on macOS) opens the Text dialog.
Click the field to type a line (Enter keeps it, Escape leaves it as it was) or "paste"
the clipboard's text (line breaks become spaces). "other fonts" lists the built-in font
and the `.bdf` and `.txt` font files in the `fonts` folder next to the config file; the
folder is read only then. The preview shows the text in the font and the current color.
"Place" puts it on a new layer in the middle of the canvas, as one undo step, selected,
so the move tool takes it where it should go. In an indexed sprite the color becomes
its nearest palette entry.

## Shifting pixels

`Sprite::shift_pixels` moves the pixels of chosen layers on chosen frames by a number of
pixels, as one undo step. Without wrapping the cels simply move, and pixels that go
past the edge are kept (moving back brings them back). With wrapping the canvas works
like a tile: what leaves one edge comes back at the other, which is how seamless
textures are checked and fixed. Pixels of a cel that already lay outside the canvas are
dropped by a wrapping shift, since a tile has nothing outside it. Linked cels get their
own copy of the pixels.

A test checks that every shift on a small canvas, wrapped or not, undone by the
opposite shift gives the same pixels; that a shift by the whole canvas size with wrap
changes nothing; and that turning and flipping have their identities too (four
quarter turns, a turn and its opposite, a flip done twice, both flips being a half
turn).

In Studio, Ctrl+Alt and an arrow key (Cmd+Alt on macOS) shifts the active layer's
pixels by one pixel on the marked frames, or the current frame when none are marked,
wrapping around the canvas; with Shift as well it shifts by 8 pixels. Each press is one
undo step. To move pixels without wrapping, use the move tool.

## Turning by any angle

Pixels can be turned by any angle two ways (`crates/xd-art-paint/src/scale.rs`):

- **nearest**: each pixel of the result takes the source pixel its center falls on.
  Fast and exact at quarter turns, but thin lines can break into pieces and edges grow
  jagged at angles in between.
- **pixel art** (`rotate_clean`), xd-art's own method: the image is enlarged four times
  with Scale2x done twice (which rounds diagonal edges instead of making blocks), turned
  there with nearest neighbour, and brought back to size. Each pixel of the result
  takes the drawn value seen most often in its 4x4 block when it covers at least a
  quarter of the block (the block's center on a tie), and stays clear otherwise. A one
  pixel line is a four pixel band at that size, so it stays in one piece.

Both give the same size, and every value in the result is one of the source's, so an
indexed sprite gets no new colors. A test turns a one pixel line of three colors by
several angles and checks the colors, the size, and that the line never breaks.

In Studio, "rotate by any angle" (Ctrl+Alt+R, Cmd+Alt+R on macOS) opens the Rotate
dialog on the selection of the active layer, or its whole cel without a selection. The
angle steps by 1 or 15 degrees and stays between -180 and 180; the two methods are
shown side by side, and a click picks one. "Rotate" turns the pixels as one undo step;
the turned pixels stay selected.

## New sprite from the selection

`Sprite::from_selection` makes a new sprite of what the selection holds on every frame:
the canvas is the selection's bounds, pixels outside the selection (in the corners of an
L shaped selection, say) are cleared, and the frames with their durations, the layers,
the tags, the palette and the slices that still touch the area come along. The new
sprite has no selection and no history, and the source is not changed. Linked cels that
need clearing get their own copy, so the source's links are not touched.

In Studio, "new sprite from the selection, every frame" (in the command palette) opens
the result as a new untitled document. "paste as a new sprite" still makes one from the
clipboard, which holds only the frame on screen.
