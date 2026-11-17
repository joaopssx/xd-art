# Sprite sheets

A sprite sheet puts frames of a sprite into one PNG, with a JSON file saying where each
frame is (its layout is in `format-xda.md`, "Sprite sheet JSON"). The code is in
`crates/xd-art-fmt/src/sheet.rs` and `crates/xd-art-fmt/src/pack.rs`.

## Layouts

| layout | frames | sheet |
|---|---|---|
| row | whole frames, left to right | one frame high |
| column | whole frames, top to bottom | one frame wide |
| grid | whole frames, a set number per row | rows as needed |
| shelves | trimmed to what is drawn, tallest first, on rows | about square |
| packed | trimmed, placed with maximal rectangles | about square, least waste |

Trimmed frames keep their `offset`: where the kept part sat in the sprite.

**Packed** keeps a list of the free rectangles of the sheet (they may overlap, each as
large as it can be). Each frame, largest first, goes where it leaves the smallest
leftover on its shorter side, lowest first; the free rectangles it covers are split
around it. Several sheet widths are tried, from the widest frame to about twice the
side of a square of the total area, and the smallest sheet wins, the squarer one on a
tie. The area is counted with one gap around it so a long strip does not win only
because it has fewer gaps between frames.

**Turn frames to fit** (packed only) also tries every frame a quarter turn clockwise.
A turned frame has `"rotated": true` in the JSON, and its `w` and `h` are its size on
the sheet; turn it back a quarter counterclockwise to draw it.

**Store repeated frames once** compares the kept pixels of each frame with the frames
before it. A frame the same as an earlier one is not drawn again: its JSON entry points
at the earlier one's place (with its own offset and duration). In trimmed layouts this
also merges frames that only differ by where the drawing sits.

## Space around frames

Every frame sits in a box. From the frame outwards:

- **extrusion**: that many pixels repeating the frame's edge, so a game that filters or
  rounds texture coordinates picks up the frame's own color instead of its neighbor's;
- **padding**: that many transparent pixels, still inside the box;
- **spacing**: pixels between boxes;
- **margin**: pixels between the boxes and the sheet's edge.

The JSON gives where the frame itself is, without extrusion or padding. For two 4x3
frames in a row with spacing 1, margin 2, padding 1 and extrusion 1, each box is
4 + 2 x 2 = 8 wide and 3 + 4 = 7 high, the sheet is 2 + 8 + 1 + 8 + 2 = 21 by
2 + 7 + 2 = 11, and the frames are at x = 4 and x = 13, y = 4 (a test checks exactly
these numbers).

## Numbers before saving

`sheet::plan` lays the sheet out without encoding it and gives its size, how many
frames it holds, how many are stored after merging, and how much of the sheet frames
cover, in percent.

## In Studio

"export a sprite sheet" (Ctrl+Alt+E, Cmd+Alt+E on macOS) opens the Sprite sheet dialog
for the open document. Pick a layout; set frames per row (grid only), spacing, margin,
padding, extrusion ("extrude edges", up to 16) and scale with the - and + buttons; switch "turn frames to fit" (packed only) and
"store repeated frames once". The preview and the line under it (size, frames, frames
stored, area covered) follow every change and every edit to the document. "Save sheet"
asks for the PNG's name and writes the JSON next to it with the same name.
