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
| rows | whole frames, a set number of rows | columns as needed |
| square | whole frames, as many per row as makes the sheet closest to square | about square |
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

## Square grids and powers of two

**square** tries every number of columns from 1 to the number of frames and keeps the
one whose sheet has the shortest longer side, then the smaller area, then the wider
sheet: 16 frames of 8x8 make a 4 by 4 grid, 10 make 4 by 3.

**Power of two sides** rounds the sheet's width and height up to the next power of two
(an 8x6 sheet becomes 8x8). The frames stay where they are; the added room is
transparent.

## JSON styles

Every style lists frames in frame order and tags in timeline order, so the same sprite
and settings always give the same file. The samples below are the real output for a
2x2 sprite with two frames (a 2x1 bar, then a 1x2 bar of 150 ms), a ping-pong tag
`blink`, packed, saved as `blink.png`; a test checks that this page still matches the
code exactly.

**array**: `frames` is a list.

```json
{
  "image": "blink.png",
  "size": {"w": 2, "h": 3},
  "sprite": {"w": 2, "h": 2},
  "scale": 1,
  "frames": [
    {"frame": 0, "x": 0, "y": 0, "w": 2, "h": 1, "offset": {"x": 0, "y": 0}, "duration": 100},
    {"frame": 1, "x": 0, "y": 1, "w": 1, "h": 2, "offset": {"x": 1, "y": 0}, "duration": 150}
  ],
  "tags": [
    {"name": "blink", "from": 0, "to": 1, "direction": "ping-pong"}
  ],
  "slices": [
  ]
}
```

**hash**: `frames` is an object keyed `"<image name> <frame>"`, for engines that look
frames up by name.

```json
{
  "image": "blink.png",
  "size": {"w": 2, "h": 3},
  "sprite": {"w": 2, "h": 2},
  "scale": 1,
  "frames": {
    "blink 0": {"frame": 0, "x": 0, "y": 0, "w": 2, "h": 1, "offset": {"x": 0, "y": 0}, "duration": 100},
    "blink 1": {"frame": 1, "x": 0, "y": 1, "w": 1, "h": 2, "offset": {"x": 1, "y": 0}, "duration": 150}
  },
  "tags": [
    {"name": "blink", "from": 0, "to": 1, "direction": "ping-pong"}
  ],
  "slices": [
  ]
}
```

**atlas**: `regions` with each frame's `source` rectangle (where its part sits in the
sprite and the sprite's size), then `animations`: the whole timeline (with an empty
name) and every tag, each as lists of frame numbers and durations.

```json
{
  "atlas": {"image": "blink.png", "w": 2, "h": 3, "scale": 1},
  "regions": [
    {"name": "blink 0", "x": 0, "y": 0, "w": 2, "h": 1, "rotated": false, "source": {"x": 0, "y": 0, "w": 2, "h": 2}},
    {"name": "blink 1", "x": 0, "y": 1, "w": 1, "h": 2, "rotated": false, "source": {"x": 1, "y": 0, "w": 2, "h": 2}}
  ],
  "animations": [
    {"name": "", "direction": "forward", "frames": [0, 1], "durations": [100, 150]},
    {"name": "blink", "direction": "ping-pong", "frames": [0, 1], "durations": [100, 150]}
  ]
}
```

## Remembered settings

The settings are kept in the document's metadata under `sheet`, as one line such as
`layout=packed;spacing=1;margin=0;padding=0;extrude=0;scale=1;rotate=1;merge=1;pow2=0;json=hash`,
so they are saved in the `.xda` and come back the next time the sheet dialog opens.
Unknown keys and bad values in that line are skipped.

A test makes 60 random sprites with random settings in every layout and checks that
every frame is inside its sheet, that no two stored boxes overlap and that
power-of-two sheets really are.

## Numbers before saving

`sheet::plan` lays the sheet out without encoding it and gives its size, how many
frames it holds, how many are stored after merging, and how much of the sheet frames
cover, in percent.

## In Studio

"export a sprite sheet" (Ctrl+Alt+E, Cmd+Alt+E on macOS) opens the Sprite sheet dialog
for the open document. Pick a layout; set frames per row (grid only), spacing, margin,
padding, extrusion ("extrude edges", up to 16) and scale with the - and + buttons; switch "turn frames to fit" (packed only) and
"store repeated frames once" and "power of two sides"; pick the JSON style (array,
hash, atlas); the style names are the same in every language because they are what the
settings line stores. With rows, the - and + buttons
set the number of rows instead of frames per row. The dialog opens with the settings the
document was last exported with; saving a sheet keeps them in the document (so it
counts as a change to save). The preview and the line under it (size, frames, frames
stored, area covered) follow every change and every edit to the document. "Save sheet"
asks for the PNG's name and writes the JSON next to it with the same name.

## Exporting in parts

A sheet can be split into several files (`crates/xd-art-fmt/src/split.rs`):

- **by layer**: one file per image layer, with only that layer shown. Groups around it
  are made visible, so a layer inside a group is drawn with the group's opacity and
  blend mode, as it looks in the document even when the group is hidden there.
  Layers are listed top first, as in the layers panel. "visible layers only" leaves out
  layers hidden in the document, themselves or through a group.
- **by tag**: one file per tag, with the tag's frames.
- **by layer and tag**: every pair.

"skip empty parts" leaves out a part with no pixel drawn in any of its frames.

File names come from a template; the extension is added after it:

| field | value |
|---|---|
| `{name}` | the document's name, without extension |
| `{layer}` | the layer's name, empty when not split by layer |
| `{tag}` | the tag's name, empty when not split by tag |
| `{frame}` | the part's first frame, from 0 |
| `{index}` | the part's number, from 0 |

The default is `{name}`, `{name} {layer}`, `{name} {tag}` or `{name} {layer} {tag}`.
Characters that cannot be in a file name (`/ \ : * ? " < > |`) become `_`, and a name
that repeats gets ` 2`, ` 3` and so on, so no part overwrites another.

In the Sprite sheet dialog, pick "one sheet", "by layer", "by tag" or "by layer and
tag". When splitting, the dialog shows the name template (click it to type another;
Enter keeps it, Escape leaves it as it was) and the switches "visible layers only" and
"skip empty parts". "Save sheet" then asks for a folder and writes one PNG and one JSON
per part there, all with the layout and JSON settings above.

Under the switches the dialog lists the files a split will write ("5 files: hero hat,
hero body, ..."), worked out from the names alone so it keeps up while the settings
change; with "skip empty parts" the export can write fewer. The split choices are kept
in the document's metadata under `sheet-split`, next to `sheet`, the template last so it
may hold any character.

## Running an export

`split::run` takes the settings, the split and the target (the PNG's path for one
sheet, a folder for parts) and writes every part, PNG then JSON, each file whole or not
at all (written to a temporary file and renamed). It reports how many parts are done out
of how many, and checks a stop flag before each part; parts already written when it is
stopped stay on disk.

In Studio, "Save sheet" starts the export in the background: the dialog and the canvas
stay usable, and the status bar shows "exporting 2 of 5" with a "stop" button, which
stops before the next part. The export works on a copy of the document taken when it
started, so drawing meanwhile does not end up half in the files.

Each document remembers its last export (settings, split and where it went).
"export the sprite sheet again" (Ctrl+Alt+Shift+E, Cmd+Alt+Shift+E on macOS) runs it
again without the dialog. When the document has changed since, the status bar says
"sheet out of date" with that shortcut. The remembered target lasts while the document
is open; the settings themselves are saved in the `.xda`.

## Importing a sheet

A PNG laid out as a grid becomes a sprite with one frame per cell
(`crates/xd-art-fmt/src/grid.rs`). Cells are read left to right, top to bottom, with a
cell size, the spacing between cells and the margin around them.

- **Partial cells**: a cell cut off by the right or bottom edge is left out, or kept and
  filled out to full size with transparency.
- **Empty cells**: the empty cells at the end are always dropped; "skip empty cells"
  drops every empty one, so a sheet with gaps gives only drawn frames.

**Guessing the grid.** For a sheet whose drawings do not touch each other, the cell
size, spacing and margin can be guessed. Each margin and spacing up to 8 and each cell
size of at least 4 that fits is tried; a candidate counts when its cell edges cut
through no drawing and its spacing is empty. Of those, the one with the most cells
holding a drawing wins, then the fewest cells, then the least spacing and margin, then
the smallest cell. A sheet drawn with spacing can come back as an unspaced grid whose
cells take the gaps in (three 16 pixel cells 2 apart with a margin of 1 read as three
18 pixel cells): the frames hold the same drawings at the same place, with a little
more room. A single drawing has no grid to find.

In Studio, "import a sheet by grid" (in the command palette) asks for a PNG, reads it and
guesses its grid in the background, then opens the Import a sheet dialog. The sheet is
shown with every cell outlined: whole cells in the accent color, cells cut by the edge
in grey. Cell width and height, spacing and margin have - and + buttons; "guess the
grid" takes the guess again (it is lit while the grid is the untouched guess); "keep
cells cut by the edge" and "skip empty cells" are the switches above. The line under
the picture counts the cells. "Import" makes a new document with one frame per cell.
