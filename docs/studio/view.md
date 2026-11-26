# View

## Zoom and position

The canvas shows the sprite through a camera: a zoom (screen pixels per sprite pixel)
and the place of the sprite's top left corner (`canvas::Camera`). `to_sprite` turns a
point on the canvas into a sprite position and `to_canvas` the other way. A test takes
points through both at zooms from a quarter to 64 and with offsets on either side of
the canvas, and checks that they come back where they started and that a pixel's
corner maps back to that pixel.

Each document keeps its own camera while its tab is open, and gets it back when its tab
is shown again. A new or opened document starts fitted: whole and centered, at a whole
number zoom when it is at least 1. "Fit the sprite in the view" goes back to that, so
it is also the way home. "Center the sprite" (Alt+C) puts it in the middle and keeps
the zoom; "show the sprite at 100%" keeps the middle where it is.

Dragging with Space, or with the middle button, moves the sprite past the edges of the
view, keeping at least 48 logical pixels of it (all of it, when it is smaller) in view
each way, so it can never be lost (`Camera::kept`). The status bar says "crisp" next to
the zoom when it is a whole number of at least 100%, where every sprite pixel covers a
whole number of screen pixels.

## Split view

"Split view on or off" shows a second pane next to the canvas with the next document,
or the same one when only one is open. It has its own zoom: fitted at first, and the
mouse wheel over it zooms it around the pointer, independently of the main pane; "fit"
in its header brings it back to the whole sprite. "Real size" pins it at 100%,
centered, to see the sprite as it will look at its own size while the main pane is
zoomed in on a detail; the wheel unpins it again. It only shows: drawing happens in
the main pane, and when both show the same document an edit appears in both, since
they draw the same composited frame and the second pane takes the main pane's changed
areas. Closing the pane leaves the document open. A test checks the pane's own zoom,
that the point under the pointer stays put, and that edits reach it only for the same
document.

## Overlays

"View" in the top bar lists what can be drawn over the sprite, each on or off by
itself: the edges of the active layer's cel (off at first), the selection's edges, the
pixel grid, the brush preview, the rulers, the guides and the pivot mark. The pixel grid
and the rulers also have their own shortcuts. "Hide all" hides every one of them and,
chosen again, brings back exactly the ones that were on; turning one on while all are
hidden brings the others back too. The choices are kept with Studio's preferences, so
they hold for every document and come back on the next run (`overlays::Overlays`);
older preference files get the defaults.

Overlays only change what the canvas shows: they are drawn over the composited frame
and never enter it, so exports and saved files are the same whatever is shown. Tests
check that each overlay turns on and off by itself, that hiding everything remembers
what was on, and that the choices survive being saved and read back.

Studio draws no thumbnails, of layers or of cels (`docs/decisions.md`), so there is
nothing to show or hide there.

## Guides and the grid in the document

Guides and the work grid belong to the sprite (`xd_art_doc::guide`) and are saved in
its `.xda` file (`GUID` and `GRID`, see `format-xda.md`), so a tileset keeps its grid
and a layout its guides from one session to the next. Older builds of xd-art keep the
two chunks as they are and write them back. Every change is one undo step: a guide is
moved on a copy while it is dragged, and the sprite takes the result when it is let go.
Tests check the undo steps, that both come back from a saved file, and that a file
without them has none.

## The work grid

Apart from the pixel grid (the lines between pixels, drawn only when pixels are big on
screen), a sprite can have a work grid of cells for tiles or animation cells. "Work grid
settings" (in the View menu and the command palette) opens its panel: cell width and
height, an offset (the lines run through it and every cell from it), opacity, "use the
foreground color" for the lines, automatic opacity, "from the selection" (the cell
becomes the selection's size, starting at its corner), and "remove the grid". Every
change is an undo step and is saved with the sprite.

With automatic opacity the lines fade as cells get small on screen: shown fully from 24
screen pixels a cell, gone below 6 (`workgrid::opacity`). The grid is drawn over the
sprite only, and "work grid" in the View menu hides it like the other overlays. Tests
check where the lines fall with an offset, that none are drawn off the sprite, and the
fading.

"Snap to guides and grid on or off" makes the pointer jump to the nearest guide and to
the nearest line of the work grid when one is within 6 screen pixels; on each axis the
nearer of the two wins, and an axis with nothing near stays where it is. A grid line,
like a guide, pulls the pointer onto the pixel beside it on the side the pointer is,
since tools work in whole pixels: pressed just inside a cell at two of its corners, a
drag covers exactly that cell. Selections,
moves and shapes all take the snapped point (`xd_art_paint::snap`). The grid snaps
whether or not it is shown. Tests check snapping with offsets, below zero, too far
from any line, and against a nearer guide.

## Tiled mode

"Next tiled mode" goes through across, down, both and off. In each, the canvas repeats
the sprite that way around itself, and drawing wraps the same way: a stroke past the
right edge comes back in at the left when tiled across, and so on (`tiled::Wrap`), for
textures that repeat without a seam. A faint frame marks the real tile among the
copies. The file and exports hold the sprite alone, exactly as drawn. A test draws
past the right edge tiled across, finds the pixels on the left, saves and reads the
sprite back unchanged, and checks that tiled down the same stroke stops at the edge.

Before this, the canvas could repeat the sprite but drawing never wrapped, since
nothing turned the tools' wrapping on.

"Export a tiled preview" saves the frame on screen repeated three times the way the
mode repeats it (three across, three down, or three by three when tiled both ways or
off) as a PNG, to look at a texture's seams outside Studio (`xd_art_fmt::png::tiled`).
The sprite is not changed. A test checks the size and the repeated pixels for each
mode.

## Canvas background

Behind transparent pixels the canvas shows a checkerboard, a flat color, or a color of
one's own; "canvas background: checkerboard, flat, custom" goes from one to the next.
The View menu sets the checkerboard: the side of its squares (4, 8, 16 or 32), whether
they keep their size on screen or are sized in sprite pixels and grow with the zoom,
and its two colors: the theme's, one of four dark pairs (deep, slate, warm, strong), or
the foreground and background colors. The choice is kept with the preferences. A test
renders a clear sprite and checks which color shows at given points, with squares
fixed on screen and growing with the zoom, at two zooms; another checks that every
preset is dark. The checkerboard is drawn in the same pass as the sprite's tiles; what it costs
is in `docs/performance.md`.

## The wheel and the zoom drag

By default the mouse wheel zooms, around the pointer, and Ctrl with the wheel moves the
view. The Preferences (Input) change that (`zoom::wheel`):

- "the wheel scrolls": the wheel moves the view and Ctrl with the wheel zooms;
- "zoom from the middle": zooming keeps the middle of the view still instead of the
  point under the pointer;
- "invert the wheel": both directions turn around;
- "smooth zoom": each zoom step glides there in a tenth of a second instead of
  jumping, the zoom changing by the same factor in equal times and the point being
  zoomed around staying still all the way (`zoom::Glide`). It never glides when
  animations are off in the preferences or the system asks for reduced motion; a step
  taken during a glide starts from where that glide is going;
- "scroll speed": the wheel moves the view 1 to 4 times its own distance;
- "zoom steps per wheel notch", as before.

Holding Ctrl while dragging with Space or the middle button zooms smoothly instead of
moving the view: up zooms in, down zooms out, doubling every 100 pixels, around the
pointer and between the smallest and largest zoom (`zoom::slide`). Touchpad pinch is
not handled: the gpui version used here reports no pinch event to the view. Tests
check what the wheel does with each setting, with and without Ctrl, that the zoom drag
doubles every 100 pixels and keeps the point under the pointer, and that a glide keeps
its point still and ends exactly on the step. Another goes through every zoom level, in and out, with
the sprite on either side of the view, and checks that the pixel under the pointer is
still under it after the step (to within the rounding below 100%, where a pixel is
smaller than a screen pixel). It found that a zoom could move that pixel by one when
the sprite started left of or above the view, because halves were rounded away from
zero; they now round up on both sides.

## The tool bar

"Tool bar side" in the View menu puts the tool bar down the left (the default), down
the right next to the right dock, or across the top above the options bar; "compact
tool bar" makes its buttons 20 pixels instead of 26 for more room to draw. Both apply
at once and are kept with the preferences. The status bar and the footer keep their
rows whatever the tool bar does, and the canvas always keeps room: a test goes through
every side and size at the smallest window the app allows (640 by 420) with every dock
at its default width and finds at least 100 by 100 pixels left for the canvas.

"Floating tools" shows the small floating column of the most used tools (pencil,
eraser, bucket, picker, box selection and move, plus the tool in hand) over the canvas
outside focus mode too; focus mode always shows it. The bar at its top drags it
anywhere over the canvas, never past its edges (`toolbar::place`), and where it was
left is kept with the preferences. Tool buttons answer the same keys as the tool bar.

## Advanced options and focus mode

"Advanced options on or off" (command palette, no key until one is set) hides what a
beginner does not need: in the options bar the brush slots, "pattern from the canvas",
the ink chooser and the line smoothing; in the layers panel the blend mode. Tools keep
the settings they had; only the controls go away. It is on unless turned off, so
nothing changes for anyone used to Studio, and it is kept with the preferences.

Focus mode (its own shortcut, editable) hides the docks, the tool bar and the options
bar and leaves the canvas, the floating tools and the status line; moving the pointer
to a window edge brings that dock back while the pointer is over it. It never changes
the layout: which docks are open and how wide stay as they were, so leaving it brings
back exactly the same layout (`focus::dock_shown`). A test checks that with a resized
dock and a closed one.

## Full screen

F11 (Ctrl+Cmd+F on macOS) puts the window full screen and back; Escape also leaves it
when no drawing, selection or shape is in progress (Escape cancels that first). The
status bar and the footer stay in full screen, as everywhere. Combined with focus mode
it leaves the canvas alone with the floating tools, and everything stays reachable
from the keyboard and the command palette. The window's size and place before full
screen come back on leaving: gpui keeps and restores them itself (on Windows it saves
the window rectangle and style when entering, seen in its source). This was not tried
with several monitors or on macOS and Linux.

## Shortcuts

"Change shortcuts" lists every Studio action with its keys. A click on a line waits for
the next key combination; "clear" leaves the action without keys and "default" puts
its own back; "every default" undoes every change. A combination already used by
another action, or by a key Studio reads itself (the tool letters, the tool wheel,
Space, Escape, Enter), shows in red next to both and is not bound until one of them
changes; the top of the list counts how many clash. Changes are kept with the
preferences. A test checks that no default shortcut clashes or takes a reserved key,
on Windows and Linux and on macOS alike. Every default shortcut is listed in [shortcuts.md](shortcuts.md),
which is made from the same table.

"Export" in the shortcut editor writes every action's keys to a small JSON file and
"import" reads one back, replacing the changes made so far (`keymap`): an object with
`"xd-art keymap": 1` and `"keys"`, each action by its name (`"NewSprite": "ctrl-n"`, an
empty string for none). Actions it does not name keep their defaults, names this
version does not know are skipped and counted in the message, and keys that do not
read refuse the whole file. Tests round trip a keymap and refuse broken ones.

## Screens that scale

On a screen set to 125%, 150% or more, a logical pixel is not a whole number of the
screen's own pixels, so a sprite at 100% would put each of its pixels on one and a half
screen pixels and blur. "Whole screen pixels" (Preferences, Editor; on by default)
moves every zoom step to the nearest zoom where a sprite pixel covers a whole number of
screen pixels, keeping the point being zoomed around still, and fitting goes down to
such a zoom so the sprite still fits (`canvas::whole_device_zoom`). Below one screen
pixel per sprite pixel zooms are left alone. On a screen at 100% nothing changes. A
test goes through scales from 100% to 300% and zooms from 1 to 16 and checks that the
result is always whole on the screen and the nearest such zoom.

## Quick actions

The top bar holds five actions, one click each: at first undo, redo, fit the sprite in
the view, swap the colors and the command palette. A right click on one offers a
dozen common actions to put there instead (save, the sheet export, 100%, select all or
nothing, the pixel grid, the tiled mode and the five above). Their keys show in the
tooltip, the choice is kept with the preferences, and "quick actions bar" in the View
menu hides the bar. It is there on every system, in place of the Touch Bar Studio does
not use (`docs/decisions.md`).
