# Scripting Studio

Studio runs Lua 5.4, compiled into the program. No Lua state exists until a script is
actually used. The scripting of Convert (the `xd` and `img2pixel` globals for batch
conversions) is described in `docs/scripting.md`; this page is about Studio.

## File formats in Lua

A script can teach Studio a file format. It calls `xd.format` with a table:

```lua
xd.format {
  name = "gray",
  extensions = { "gry" },
  read = function(bytes) ... return image end,
  write = function(image) ... return bytes end,
}
```

- `name` and `extensions` are required. Extensions are matched without the dot and
  without caring about case.
- `read(bytes, options)` gets the whole file as a Lua string (strings hold any bytes)
  and returns an image or a document. `write(image, options)` gets the frame being
  saved and returns the file as a string. A format can have only one of the two.
- An image is a table: `width`, `height`, and `pixels`, a string of 4 bytes per pixel
  (red, green, blue, alpha), rows from the top.
- A document is `width`, `height` and `frames`, a list of tables with `pixels` and
  `duration` (milliseconds, 100 when left out). It opens as a sprite with one layer and
  a frame for each. `write` sees every frame of the sprite the same way: its `image`
  argument also has `frames`, each as it looks with all layers.
- `options` describes the format's settings as dialog widgets
  (`{ type = "number", id = "scale", value = 2 }`, see Dialogs); `read` and `write` get
  their values by id in their `options` argument. The command line sets them with
  `--set id=value`; elsewhere each keeps its `value`.
- One script can register several formats.

Studio checks what `read` returns before it opens anything: the pixels must have
exactly `width * height * 4` bytes, every frame the document's size, every duration
from 1 to 65535. A mistake names the script, the line where its `read` starts and what
is wrong: `ppm.lua:24: format ppm returned a bad image: frame 2: 4 x 4 needs 64 bytes of
pixels, got 60`. A `write` that returns anything but a string is caught the same way.

Each read or write runs the script in a fresh Lua state and calls the function, so
nothing leaks from one file to the next. Errors in the script itself show its path and
the line. A script that runs for more than 5 seconds on one file is stopped with an
error. Opening runs off the interface thread, so a slow script does not freeze the
window.

The code is in `crates/xd-art-lua/src/formats.rs`.

### Making a format, step by step

1. Make a `.lua` file that calls `xd.format` with a `name` and the `extensions`.
2. Write `read`: take the file apart with `bytes:byte(i)`, `bytes:sub(a, b)` and
   `string.unpack`, and build the pixels as a list of `string.char(r, g, b, a)`
   joined with `table.concat` (much faster than joining strings one at a time). Return
   `{ width = w, height = h, pixels = ... }`, or `frames` for an animation.
3. Write `write`: walk `image.pixels` four bytes at a time (or `image.frames`) and
   return the file as one string.
4. Add `options` for anything the user may want to choose, and read them from the
   `options` argument.
5. Copy the file into the formats folder and open a file with that extension, or try
   it from the command line first: `xd-art-cli export test.xda -o test.myext --formats
   <folder>`, and back with `xd-art-cli export test.myext -o check.png --formats
   <folder>`.

### Where Studio finds them

Format scripts go in a `formats` folder next to the config file (`%APPDATA%\xd-art\formats`
on Windows, `~/.config/xd-art/formats` on Linux). The command "open the folder of
format scripts" in the command palette creates it and opens it.

Studio only looks in the folder when a file is not in a format it knows: opening a file
whose bytes match no built-in format, or saving a copy under an extension it does not
write. Then it loads the scripts, picks the first one (by format name) that registers the
extension and can read or write, and uses it. A script that fails to load is skipped.

The system file dialogs Studio uses do not take a list of file types, so script formats
do not appear in a list there; typing the extension is enough. A format's options keep
their starting values in Studio for now.

The command line tool's `export` uses format scripts the same way, from the same folder
or the one `--formats` names, for files it cannot read and extensions it does not
write; `--set id=value` sets the script format's options.

### Examples

`examples/formats/` has two scripts, both run by the tests of `xd-art-lua`:

- `ppm.lua` reads and writes binary PPM (P6), the plain RGB format many image tools
  understand. Comments in the header are read; transparency is written over black.
- `c-array.lua` writes the frame as a C header with its size and an array of
  `0xAARRGGBB` values, for compiling a sprite into a program, and reads such a header
  back. Its option `name` names the array.

The tests of `xd-art-cli` write a picture into each format and read it back through the
command line, and check that every pixel comes back.

Copy one into the formats folder to use it.

## Extensions

An extension is a folder with an `extension.json` manifest and the files it lists:

```json
{
  "name": "retro-formats",
  "version": "1.0.0",
  "description": "PPM and C header files",
  "author": "someone",
  "formats": ["ppm.lua", "c-array.lua"],
  "palettes": ["night.gpl"]
}
```

- `name` and `version` are required. The name may only have lower case letters, digits
  and dashes; it is also the folder the extension is installed into.
- `formats` lists format scripts (see above) and `palettes` lists palette files. Every
  entry is a path inside the extension's folder: absolute paths and `..` are refused,
  and every file must exist.
- Installing copies the manifest and the listed files, nothing else, into
  `extensions/<name>/` next to the config file, replacing an older install of the same
  name. The copy is made in a separate folder first, so a failed install leaves the old
  one as it was.
- An installed extension can be turned off without removing it; it stays off when it
  is installed again.

Reading the manifests runs no Lua. The code is in `crates/xd-art-lua/src/extensions.rs`.

### Managing them in Studio

"manage extensions" in the command palette opens the Extensions dialog. It reads the
extensions folder when it opens and lists each extension with its version, description
and how many formats and palettes it brings. From there:

- "install from a file" asks for an extension's `extension.json` and installs it;
- "turn off" and "turn on" switch one without removing it;
- "remove" asks first, then deletes its folder.

An enabled extension's palettes appear as buttons under it; clicking one loads that
palette into the open document. A folder with a broken manifest is listed in red with
the reason. The format scripts of
enabled extensions are used like the ones in the formats folder, after them.

### Example

`examples/extension/` is a complete extension, `gray-tools`: a PGM (grayscale) format
script and a four color palette. A test of `xd-art-gui` installs it into a temporary
folder, opens and saves a PGM through it and loads the palette, so the example keeps
working. To try it, pick `examples/extension/extension.json` in "install from a file".

## Scripting a document

A document script runs on a sprite (`xd_art_lua::studio::run`). Studio runs it away
from the interface thread on a copy of the document and takes the result only when the
script ends well, so the interface never waits for a script and a failing or stopped
script leaves the document as it was. Everything the script changes is one undo step
named after it. A script that runs longer than its time limit (30 seconds unless set
otherwise) is stopped with a message saying so. Errors name the script and the line:
`shadow.lua:12: opacity runs from 0 to 255`.

In Studio, "run a script" (in the command palette) asks for a `.lua` file and runs it
on the active sprite. The status bar shows the script's name, how long it has run and
the last line it printed, with a stop button ("stop the running script" does the
same). When it ends well its result becomes the sprite as one undo step; if the sprite
was changed while it ran, the result is dropped instead, so it never undoes your work.

A script can always be stopped, even in an endless loop: Studio's stop button and the
time limit are checked every few thousand Lua instructions. Two calls help long
scripts:

| Name | What it does |
| --- | --- |
| `app.yield()` | A place where the script reports how far it got (the status bar shows its last printed line) and where a stop takes effect at once. Call it now and then in long loops. |
| `app.critical(fn)` | Runs `fn` without reporting progress until it ends, for a stretch that changes a lot at once and has nothing worth showing halfway. |

```lua
for i = 1, 200 do
  tools:line(0, i % sprite.height, sprite.width - 1, i % sprite.height)
  if i % 20 == 0 then
    print("line", i)
    app.yield()
  end
end
```

Lists are numbered from 1, as in Lua; pixel positions start at 0, as in images. Colors
travel as packed numbers made by `color.rgba` or `color.hex`. Objects stand for a place
in the document, not a copy: a layer object always reads the layer as it is now, and
fails with "that layer is gone" once it is removed.

Every script in `examples/studio/` is run by the test suite on a small sprite.

### Automation

Other programs on the same computer can drive Studio through a local JSON-RPC server,
off unless turned on in the preferences; see `docs/studio/automation.md`.

### The Scripts menu

"scripts" (in the command palette) opens the Scripts menu: every `.lua` file in the
scripts folder (`scripts` next to the config file, `%APPDATA%\xd-art\scripts` on
Windows), down to four subfolders and grouped by them, then the scripts of installed
extensions (their manifest's `"scripts"` list). Each line shows the script's `name` and
`description` from its header, the permissions it declares, whether it listens to
events or adds tools, and the `shortcut` its header gives (shown, not bound to keys
yet). A click runs it as "run a script" does. Hidden folders and other files are left
out. The folder is read the first time the menu opens, away from the interface, never
when Studio starts, and the list is kept until it is read again with "rescan"; "open
the folder" shows it in the system's file manager. The same three are commands of their
own: "rescan the scripts folder", "open the scripts folder" and "install a script",
which copies a script you pick into the folder and, when its header asks for
permissions, asks about them right away, without running it.

### app

| Name | What it is |
| --- | --- |
| `app.apiVersion` | The version of this API, 1 now. It grows when the API grows; a change that breaks scripts would only come with a new major version, noted in the roadmap. |
| `app.version` | xd-art's version, as text. |
| `app.fonts()` | Every font the text tool can use, as tables with `family` and `style`: the built in `xd-art` font first, then the system's. The system is read on the first call and kept for the session; where it gives no fonts, only the built in one is listed. |
| `app.transaction(name, fn)` | Runs `fn` as one piece: if `fn` fails, everything it did is put back (layers, frames, pixels, the selection, the frame shown) and the error goes on, so a script that catches it with `pcall` carries on from where it was before. Its changes are part of the script's undo step. |

```lua
if app.apiVersion < 1 then error("this script needs a newer xd-art") end
app.transaction("tidy names", function()
  for i, l in ipairs(sprite.layers) do l.name = "layer " .. i end
end)
```

See `examples/studio/selection.lua`.

### Commands

Every Studio command has a stable name, the one in the shortcut table (`SelectAll`,
`ChangeColorMode`, `FitView`), and `app.command(name, params)` runs it. `app.commands()`
lists every command a script can call: each entry has `name`, `about`, `runs`
(`"document"` or `"interface"`) and `params`, a list of `name`, `kind` (`"number"`,
`"text"`, `"bool"`), `required` and `about`. `docs/studio/commands.md` lists every
command with what it does, how it runs and its parameters; it is made from the same
tables `app.command` reads (`scripts/gen-commands.sh`).

Document commands run at once, through the same operations as the menus. A command
that opens a dialog in Studio takes the dialog's values as parameters and runs without
it; a missing value is an error naming it (`ChangeColorMode needs mode`), and so are an
unknown parameter and a value of the wrong kind. Interface commands, which only change
the view or open panels, are queued and run by Studio after the script ends; without
Studio's window, as from the command line, they are refused.

```lua
app.command("SelectAll")
app.command("ShrinkSelection", { pixels = 2 })
app.command("ChangeColorMode", { mode = "indexed", dither = 40 })
app.command("FitView")  -- runs when the script ends
```

### Dialogs

`app.dialog(desc)` makes a dialog from a table: `title`, and in its list part the
widgets, each a table with a `type`. `dlg:show()` opens it and waits until the user
closes it: `true` for OK, `false` for Cancel. While it is open, a widget's `onchange`
(a button's `onclick`) runs in the script with the dialog and the new value, and can
read and change other widgets with `dlg:get(id)` and `dlg:set(id, value)`.
`dlg.values` holds every value by id.

```lua
local d = app.dialog{
  title = "Outline",
  { type = "number", id = "width", label = "width", value = 1, min = 1, max = 8 },
  { type = "color", id = "color", label = "color" },
  { type = "check", id = "corners", text = "round corners", value = true },
}
if d:show() then
  console.log("width", d.values.width)
end
```

Every widget takes `label` (text shown before it). Those with a value need an `id`,
unique in the dialog, and take `value` for where they start:

| `type` | Fields | Its value |
| --- | --- | --- |
| `label` | `text` | none |
| `separator` | | none |
| `button` | `id`, `text`, `onclick` | none; `onclick(dlg)` runs when pressed |
| `text` | `id`, `value` | text |
| `number` | `id`, `value`, `min`, `max`, `step` (1) | a number; minus and plus change it by `step`, a click on it lets the user type one |
| `slider` | `id`, `value`, `min` (0), `max` (100) | a number |
| `check` | `id`, `text`, `value` | `true` or `false` |
| `choice` | `id`, `options` (a list of text), `value` (one of them) | the chosen option's text |
| `color` | `id`, `value` (`tools.color` when left out) | a packed color, picked from the tool colors and the palette |
| `palette` | `id`, `colors` (the sprite's palette when left out), `value` | the chosen color |
| `image` | `image` (an image object) | none; shows the image, large ones sampled to fit |
| `row`, `column` | widgets in its list part | none; lays them out side by side or one under the other |

Whole numbers come back as Lua integers. A value set with `dlg:set` must suit its
widget (`dlg:set("width", "wide")` on a number is an error); numbers are kept inside
their range. `examples/scripts/widget-gallery.lua` shows every widget at once, with
callbacks that change each other, and is the dialog to open by hand to check how they
look.

Studio draws the dialog as a panel over the canvas in the theme, with its own OK and
Cancel; the rest of the window, footer included, stays as it is and keeps working. The
script waits while it is open, and the time it waits does not count against its time
limit. Without Studio's window, as on the command line, `show()` opens nothing and
returns `true` with every value as the description gave it, so the script runs on its
defaults.
### The script console

"script console" (in the command palette) opens a panel with everything scripts
printed, warned and failed with: one-off scripts, listeners and tools. Each line has
the time since Studio started, the script and its level; the chips above show or hide
log lines, warnings, errors and trace lines, and "clear" empties it. A failed script's
error shows the line it names with that line of code under it:

```text
   12.4  shadow.lua   shadow.lua:3: attempt to index a nil value
                          3 | x.y = 1
```

The line at the bottom runs Lua as it is typed, on the active sprite, with the objects
and sandbox scripts have and no permission. Lines run one after another on a thread of
their own, in one session, so variables stay from line to line and an endless loop
never freezes the window; an expression shows its value. A line that changes the
sprite is one undo step called "console", taken only if the sprite did not change while
it ran. Up and down go through the lines typed before.

With `XD_ART_TRACE` set, Studio's own trace lines (startup times and the like) are
there too. The console keeps the newest 1000 lines whether it is open or not, which is
only a list of strings; it draws, and does anything else, only while open.

### console

`console.log(...)`, `console.warn(...)` and `console.error(...)` write a line to the
script's log, the values separated by tabs; warnings and errors are marked as such.
`print` is the same as `console.log`. `console.error` only writes: to stop a script,
call Lua's `error`.

```lua
console.log("frames:", #sprite.frames)
console.warn("the sprite is not indexed")
```

### sprite

| Name | What it is |
| --- | --- |
| `sprite.width`, `sprite.height` | The size in pixels. |
| `sprite.mode` | `"rgba"`, `"indexed"` or `"gray"`. |
| `sprite.layers` | Every layer, groups too, bottom to top. |
| `sprite.frames` | Every frame, in order. |
| `sprite.layer` | The active layer, or `nil`; set it to a layer. |
| `sprite.frame` | The frame shown; set it to a frame or a number from 1. |
| `sprite:cel(layer, frame)` | The cel of `layer` in `frame` (a frame or a number), or `nil` when that frame is empty there. |
| `sprite.palette`, `sprite.selection` | See below. |
| `sprite:resize(w, h)` | Resizes the whole sprite with nearest neighbour; cels and slices follow. |
| `sprite:canvasSize(w, h, anchor)` | Changes the canvas, keeping the drawing at `anchor` in place: `"top-left"`, `"top"`, `"top-right"`, `"left"`, `"center"` (the default), `"right"`, `"bottom-left"`, `"bottom"`, `"bottom-right"`. |
| `sprite:crop(x, y, w, h)` | Makes that rectangle the canvas; it may reach outside. |
| `sprite:trim(margin)` | Cuts away the transparent border, leaving `margin` pixels (0). Returns whether anything changed. |
| `sprite:setMode(mode, dither)` | Changes the color mode, with a dither strength from 0 to 100 when becoming indexed. |

These keep to the same size limits as the interface, and inside a script each is part
of the script's single undo step.

See `examples/studio/layers.lua`.

### Opening, making and saving documents

| Name | What it is |
| --- | --- |
| `app.open(path)` | Opens any file Studio reads and returns its document, an object like `sprite`. Needs `read`. |
| `app.newSprite(w, h, mode)` | A new document; `mode` is `"rgba"` when left out. |
| `doc:save()` | Writes the document to its file; a document without one fails and asks for `saveAs`. |
| `doc:saveAs(path, options)` | Writes it in the format the extension names and makes `path` its file. |
| `doc:saveCopy(path, options)` | Writes a copy, leaving its file as it was. |
| `doc:exportSheet(path, options)` | Writes the sprite sheet PNG at `path` and its JSON next to it, with the sheet dialog's settings: `layout` (`"row"`, `"column"`, `"grid:4"`, `"rows:2"`, `"square"`, `"shelves"`, `"packed"`), `spacing`, `margin`, `padding`, `extrude`, `scale`, `rotate`, `merge`, `pow2` and `json`. |

Saving needs `write`. `options` holds the format's copy settings, as the copy dialog
has them: `scale` (1 to 16), `palette` (`"global"` or `"local"`, GIF), `loop` (GIF),
`quality` (1 to 100, JPEG) and `background` (`"rrggbb"`, JPEG). A single image format
writes the frame shown; GIF, FLI, FLC and xd-art's own format write every frame.
Documents a script opens or makes are shown as new tabs when it ends.

A script gets what follows its name on the command line as `arg[1]`, `arg[2]` and so
on (`arg[0]` is its own name). `examples/studio/batch-resize.lua` resizes every PNG it
is given to 32 by 32 and saves a copy of each.

```lua
local copy = app.newSprite(32, 32)
copy:saveAs("icons/blank.xda")
sprite:saveCopy("export/preview.png", { scale = 4 })
```

### layer

| Name | What it is |
| --- | --- |
| `name` | Settable. |
| `visible`, `locked` | Settable, `true` or `false`. |
| `opacity` | Settable, 0 to 255. |
| `blend` | Settable: `"normal"`, `"multiply"`, `"screen"`, `"overlay"`, `"darken"`, `"lighten"`, `"addition"`, `"subtract"`, `"difference"`, `"color-dodge"`, `"color-burn"`, `"hard-light"`, `"soft-light"`, `"exclusion"`, `"hue"`, `"saturation"`, `"color"`, `"luminosity"`. |
| `kind` | `"image"` or `"group"`. |
| `parent` | The group it is in, or `nil`. |
| `index` | Its place in `sprite.layers`. |
| `layer:cel(frame)` | Its cel in `frame`, or `nil`. |

| `isBackground` | Whether it is the sprite's background. |
| `children` | A group's layers, bottom to top (empty for an image layer). |
| `layer:moveTo(at, group)` | Moves it into `group` (the top level when left out) at place `at`, from 1 at the bottom. |
| `layer:duplicate()` | A copy right above it, with copies of its cels; returns the copy. |
| `layer:remove()` | Removes it, and a group's layers with it. |
| `layer:makeBackground()` | Makes it the background: it goes to the bottom and loses its transparency. |

New layers come from the sprite: `sprite:newLayer(name, opts)` and
`sprite:newGroup(name, opts)`, where `opts.group` is the group to put it in and
`opts.at` its place there, from 1 at the bottom (the top when left out). Both return
the new layer. `sprite:newCel(layer, frame, image, x, y)` puts `image` as the cel of
`layer` in `frame`, at `(x, y)` (0, 0 when left out); the image must be in the
sprite's mode and fit inside it.

Two layer objects are equal (`==`) when they are the same layer.

`examples/studio/drop-shadow.lua` puts these together: it duplicates the active layer,
moves the copy below it, darkens every pixel of it on every frame and offsets it, all as
one undo step.

```lua
local top = sprite.layers[#sprite.layers]
top.opacity = 128
top.blend = "multiply"
```

### frame

`index` (from 1), `duration` (milliseconds, settable, 1 to 65535),
`frame:cel(layer)`, `frame:duplicate()` (a copy right after it, returned),
`frame:remove()` and `frame:moveTo(at)`. `sprite:newFrame(at)` adds an empty frame at
place `at`, from 1 (the end when left out), and returns it.

```lua
for _, f in ipairs(sprite.frames) do f.duration = 100 end
```

### cel

`layer`, `frame`, `x` and `y` (settable: setting them moves the cel), `opacity`
(settable, 0 to 255), `bounds` (a table with `x`, `y`, `width` and `height`), `image`
(see below) and `linked`, whether another cel shows the same image.
`cel:linkTo(frame)` makes the same layer in `frame` show this cel's image too and
returns that cel; linked cels change and move together until `cel:unlink()` gives one
its own copy. `cel:clear()` empties the cel.

```lua
local c = sprite:cel(sprite.layer, sprite.frame)
if c then c.x = c.x + 1 end
```

### image

An image is a value of its own, not a view into the sprite: `cel.image` gives a copy of
the cel's pixels, and setting `cel.image` puts an image there as one change (the image
must be in the sprite's mode and fit inside the sprite at the cel's place).

A pixel is a number whose meaning follows the image's mode: a packed color (as made by
`color.rgba`) in `"rgba"`, a palette index from 0 in `"indexed"`, and `value + alpha *
256` in `"gray"`. `color` and `setColor` work with a table `{ r, g, b, a }` in any mode,
going through the sprite's palette for indexed images.

| Name | What it is |
| --- | --- |
| `image.new(w, h, mode)` | A clear image; `mode` is the sprite's when left out. |
| `img.width`, `img.height`, `img.mode` | Its size and mode. |
| `img:get(x, y)`, `img:set(x, y, v)` | One pixel; `get` gives `nil` outside and `set` does nothing there. |
| `img:color(x, y)`, `img:setColor(x, y, t)` | One pixel as a color table. |
| `img:read(x, y, w, h)` | The pixels of a region, row by row, as one list. |
| `img:write(x, y, w, h, list)` | Sets a region from such a list. |
| `img:fill(v)` | Sets every pixel. |
| `img:clone()` | A copy. |
| `img:crop(x, y, w, h)` | A new image of that region, which must lie inside. |
| `img:convert(mode)` | A copy in another mode; becoming indexed takes the nearest color of the sprite's palette. |
| `img:paste(src, x, y, blend, opacity)` | Draws `src` over this image at `(x, y)`, clipped to it, with a blend mode name (`"normal"` when left out) and an opacity from 0 to 255 (255). |
| `img:bytes()` | The raw pixels as a Lua string: 4 bytes a pixel in `"rgba"` (r, g, b, a), 1 in `"indexed"`, 2 in `"gray"` (value, alpha), rows from the top. |
| `image.fromBytes(w, h, mode, s)` | An image from such a string, for pixels made or kept outside Lua. |
| `image.load(path)` | Reads an image file, as RGBA (an indexed file comes in through its own palette; `convert` makes it indexed with the sprite's). Needs the `read` permission. |
| `img:save(path)` | Writes the image in the format its extension names. Needs the `write` permission. |

`load` and `save` take the raster formats Studio opens: png, bmp, tga, pcx, ico, qoi,
jpeg and webp.

### noise

The noise of Studio's noise generator (`ext-noise.md`), the same for the same seed.

| Name | What it is |
| --- | --- |
| `noise.sample(seed, x, y[, z[, w]])` | The raw noise at a point in 2D, 3D or 4D, from -1 to 1. |
| `noise.image{...}` | An RGBA image made with the generator's settings: `width`, `height`, `seed`, `scale`, `radius`, `origin = { x, y, z }`, `octaves`, `lacunarity`, `gain`, `levels`, `tile`, `low` and `high` colors, and from the second noise page (`ext-wave.md`) `kind` (`"simplex"` or `"grid"`), `compose` (`"sum"`, `"folded"`, `"turbulence"`), `stretch`, `angle`, `contrast`, `brightness`, `loop` and `period = { x, y }` (a repeat every so many pixels; `repeat` is a word Lua keeps for itself). With `frames` (the loop's length), `frame` (from 0) and `speed` it is that frame of a looping animation. A value out of its range is an error that names it. |

```lua
local img = noise.image{ width = sprite.width, height = sprite.height, seed = 4,
  scale = 16, levels = 4, low = color.rgba(20, 30, 60), high = color.rgba(200, 220, 255) }
sprite:newCel(sprite.layer, sprite.frame, img)
```

### Files

Document scripts reach files only through `fs`: Lua's `io` library is not there, `os`
keeps only its clock and dates (`os.time`, `os.clock`, `os.date`, `os.difftime`),
`dofile` and `loadfile` are gone and `load` takes source text only, never compiled
chunks. Every `fs` call checks the script's permissions and its folder first.

| Name | Needs | What it does |
| --- | --- | --- |
| `fs.read(path)` | `read` | The whole file, as a string. |
| `fs.list(folder)` | `read` | The names in a folder, sorted. |
| `fs.exists(path)` | `read` | Whether it is there. |
| `fs.info(path)` | `read` | A table with `size`, `isFolder` and `modified` (seconds since 1970). |
| `fs.write(path, text)` | `write` | Writes the file, replacing it. |
| `fs.append(path, text)` | `write` | Adds to the end, making the file when needed. |
| `fs.mkdir(path)` | `write` | Makes the folder and the ones above it. |
| `fs.copy(from, to)` | `read` and `write` | Copies a file. |
| `fs.move(from, to)` | `write` | Moves or renames a file. |
| `fs.remove(path)` | `write` | Removes a file, or an empty folder. |

```lua
for _, name in ipairs(fs.list("frames")) do
  if name:match("%.txt$") then fs.remove("frames/" .. name) end
end
```

### Network

Builds made with the `net` feature (off by default: `cargo build -p xd-art-cli
--features lua-net`) give scripts a `net` table; other builds have none.

| Name | Needs | What it does |
| --- | --- | --- |
| `net.fetch(url, opts)` | `fetch` | A GET, or a POST with `opts.method = "POST"` and `opts.body`, sending `opts.headers`. Gives up after `opts.timeout` seconds (15, at most 60) and refuses answers above `opts.limit` bytes (4 MiB, at most 64 MiB). Returns `status`, `body` and `headers`. Only `http` and `https` addresses. |
| `net.serve(port, handler, opts)` | `serve` | Answers requests on `127.0.0.1:port` only, one at a time: `handler(req)` gets `method`, `path`, `headers` and `body` and returns the body, or a table with `status`, `body` and `headers`. Stops after `opts.requests` requests (1) or `opts.timeout` seconds (30, at most 600) and returns how many it answered. |

```lua
local r = net.fetch("https://example.com/palette.hex", { timeout = 5 })
if r.status == 200 then console.log(#r.body, "bytes") end
```

### Storage and other programs

`storage.get(key)`, `storage.set(key, value)` (text, a number or a boolean; `nil`
removes it) and `storage.keys()` keep small settings between runs. Every script has its
own store: in Studio, a JSON file in the data folder named after the script, and each
change is written at once, so it stays even when the script fails afterwards. A store
holds at most 64 KiB.

`process.run(program, args, opts)` starts another program and waits for it; it needs
the `run` permission. `args` is a list, handed to the program as they are: there is no
shell, so `"a && b"` is a program name, not two commands. It waits at most
`opts.timeout` seconds (30, at most 600), ends the program when the script is stopped,
and returns `status`, `stdout` and `stderr` (each cut at 1 MiB).
`process.spawn(program, args)` starts it and returns its process id at once. Every
start is written to the script's log, so it is always visible what ran.

```lua
local runs = (storage.get("runs") or 0) + 1
storage.set("runs", runs)
local r = process.run("optipng", { "-o2", "out.png" })
if r.status ~= 0 then console.warn(r.stderr) end
```

### Events

A script with `events` in its header is a listener: Studio starts it once and keeps it
running on a thread of its own, and its top level says what to do with
`app.on(name, fn)`. Each time the event happens, `fn(event)` runs with `sprite` bound to
a copy of the document as it is then: a listener reads the document, saves copies and
exports, but what it changes in the copy does not come back. Every call has the
script's time limit. A handler that fails is switched off, with a message naming the
line, and the listener's other handlers keep working.

| Event | When |
| --- | --- |
| `startup` | Once, as the listener starts. |
| `open` | A document was opened. |
| `save` | The document was saved. |
| `close` | A document was closed. |
| `frame` | Another frame is shown. |
| `layer` | Another layer is active. |
| `selection` | The selection changed. |

The `event` table has `name`, `path` (the document's file, when it has one), `frame`
and `layer` (its place in `sprite.layers`). Only the events the header names are sent.

`examples/studio/auto-export.lua` is a whole listener: each time a sprite is saved, it
writes its sprite sheet next to it, every frame in a row. `app.on` in a script run once,
without `events` in its header, is an error that says how listeners run.

In Studio, "run a script" on a listener asks first, even when it needs no permission,
since it keeps running: "allow once" starts it for this session, "allow always" also
starts it every time Studio opens. Approved listeners start only after Studio's window
is on screen, reading their files away from the interface, so they never hold up the
first frame; `startup` reaches them then. Their printed lines are kept for the
console, and a handler that fails says so in the status bar.

```lua
-- events: save
-- permissions: write
app.on("save", function(e)
  if e.path then sprite:saveCopy(e.path:gsub("%.%w+$", "") .. "-preview.png", { scale = 4 }) end
end)
```

### Tools

A script can add tools. It registers each with `app.tool{ ... }`: `name`, `icon` (an
icon name, shown on its button), `group` (the tool group it sits with, like
`"pencil"`), `options` (widget descriptions, as dialogs take them) and the handlers
`press`, `drag` and `release`. Like a listener, a tool script keeps running on a thread
of its own. Each pointer event reaches the handler as a table: `x` and `y` in sprite
pixels, `shift`, `alt`, `size` (the brush size), `color` (the tool color) and `options`
(the option values by id). The handler says what to draw on `canvas`:

| Call | Draws |
| --- | --- |
| `canvas:stamp(x, y, opts)` | The brush once: `opts.brush` (`"circle"`, `"square"`, `"line"`), `opts.size`, `opts.angle` (for the line brush), `opts.color`. |
| `canvas:line(x0, y0, x1, y1, opts)` | The brush along a line. |
| `canvas:pixel(x, y, opts)` | One pixel, without the brush. |

A tool script says so in its header, `-- tools: dots`, and Studio runs it the way it
runs listeners: "run a script" asks first, "allow always" also starts it whenever
Studio opens. Its tools get buttons after Studio's own in the tool bar, with the tool's
`icon` and its name on hover, and while one is in hand the options bar shows its
options (numbers with minus and plus, check boxes). Choosing any of Studio's tools, by
button, key or the command palette, puts the script tool down.

Studio draws the marks itself, through the same engine as its own tools, on the active
layer and inside the selection, and shows them as they come; a whole gesture, from press
to release, is one undo step. Each event gets half a second (or the header's `limit`,
when shorter): a handler that takes longer, or fails, switches its tool off with a
message naming the line.

`examples/studio/stamp-tool.lua` is a whole tool: it repeats the line brush along the
stroke, `spacing` pixels apart, each stamp turned `turn` degrees from the one before,
and carries what is left of a move to the next one so the stamps stay evenly spaced.

```lua
app.tool{
  name = "dots",
  press = function(e) canvas:pixel(e.x, e.y) end,
  drag = function(e) canvas:pixel(e.x, e.y) end,
}
```

### The header and permissions

A script says what it is and what it needs in comment lines at its top, before any
code (blank lines before them are fine):

```lua
-- name: Batch resize
-- description: Resizes every PNG it is given to 32 by 32.
-- permissions: read, write
-- limit: 120
```

`permissions` lists what the script may ask for: `read` (reading files), `write`
(writing, moving and deleting them), `fetch` (the network), `serve` (answering network
requests from this computer) and `run` (starting other programs). A function that needs
a permission the header does not list does not exist for the script at all:
`fs.read` is `nil` in a script that does not declare `read`. A permission it declares
still has to be allowed (in Studio, by the prompt that shows the first time it runs);
until then the function is there but refuses, naming what is missing:
`io.lua:4: this script has no permission to read files; declare "read" in its header`.
Saving a document and `image.load` follow the same rules. A permission can also be kept
inside one folder; paths outside it are refused, after links and `..` are resolved.

In Studio, a script that declares permissions is asked about before it runs: a panel
shows its name and description, what it asks for, its file and how its text begins,
with "allow once" (this run only), "allow always" and "deny" (it runs, and everything
it asked for refuses). "Allow always" is kept for that file and that exact text, in
`script-permissions.json` next to the config: if a single byte of the script changes,
what it was allowed is taken back and the panel shows again, saying why.

"script permissions" (in the command palette) lists every script allowed something for
good, with what it was allowed, and takes back one or all of them; a script taken back
asks again the next time it runs.

`limit` is the script's time limit in seconds, at most 600; without it the limit is 30
seconds. A header line Studio does not know is kept for later use, and an unknown
permission is an error that names the line.

### tags

`sprite.tags` lists the tags; `sprite:newTag(name, from, to)` adds one over frames
`from` to `to` (numbers from 1, or frame objects) and returns it. A tag's `name`,
`from`, `to`, `direction` (`"forward"`, `"reverse"`, `"ping-pong"`), `repeat` (how many
times it plays, 0 for over and over; write `tag["repeat"]`, since `repeat` is a Lua
word) and `color` can all be set, and `tag:remove()` takes it away.

### slices

`sprite.slices` lists the slices; `sprite:newSlice(name, x, y, w, h)` adds one. A
slice's `name` can be set; `slice:bounds(frame)` gives its rectangle at that frame (the
first when left out) and `slice:setBounds(x, y, w, h, frame)` changes it from that frame
on; `slice:remove()` takes it away.

Tags and slices are found by their place in the list: after removing one, take the list
again.

### color

| Name | What it is |
| --- | --- |
| `color.rgba(r, g, b, a)` | A packed color; each channel 0 to 255, `a` 255 when left out. |
| `color.hex("#rrggbb")` | The color written in hex, opaque. |
| `color.unpack(c)` | A table with `r`, `g`, `b` and `a`. |

### palette

`#sprite.palette` is the number of colors. `palette:get(i)` and `palette:set(i, c)`
read and change color `i` (from 1); `palette:add(c)` adds a color at the end and
returns its index; `palette:remove(i)` takes one out; `palette.transparent` is the
index of the transparent color in indexed sprites, or `nil`, and can be set.

See `examples/studio/palette.lua`.

### selection

| Name | What it is |
| --- | --- |
| `selection.bounds` | A table with `x`, `y`, `width`, `height` around what is selected, or `nil`. |
| `selection:contains(x, y)` | Whether that pixel is selected. |
| `selection:all()`, `selection:none()`, `selection:invert()` | Select everything, nothing, or flip it. |
| `selection:rect(x, y, w, h, how)` | Select a rectangle; `how` is `"replace"` (the default), `"add"`, `"subtract"` or `"intersect"`. |

See `examples/studio/selection.lua`.

### tools

`tools.color` and `tools.background` are the foreground and background colors drawing
uses, and `tools.brushSize` the brush size; all three can be set, and Studio keeps what
the script leaves there.

The drawing calls go through the same engine as Studio's tools, so a script draws
exactly what the tool would. Each draws on the active layer in the frame shown unless
`opts.layer` (a layer) or `opts.frame` (a number from 1) say otherwise, keeps to the
selection when there is one, and fails clearly on a group or a locked layer.

| Call | Draws |
| --- | --- |
| `tools:stroke(points, opts)` | A freehand stroke through the points, like the pencil. |
| `tools:line(x0, y0, x1, y1, opts)` | A line. |
| `tools:rect(x, y, w, h, opts)` | A rectangle; `filled`, and `radius` for round corners. |
| `tools:ellipse(x, y, w, h, opts)` | An ellipse in that box; `filled`. |
| `tools:curve(points, opts)` | A curve through four points: start, two controls, end. |
| `tools:polygon(points, opts)` | A polygon through three points or more; `filled`. |
| `tools:fill(x, y, opts)` | A fill from that pixel; `tolerance` (0 to 255) and `contiguous` (`true`). |
| `tools:spray(points, opts)` | A spray dab at each point; `radius`, `density` and `seed`. |
| `tools:text(text, x, y, opts)` | Text in the built in font, or in a system font with `font` (a family), `style` (`"regular"`, `"bold"`, `"italic"`, `"bold italic"`) and `size` (pixels a line, 16). |

Points are tables like `{ 3, 4 }` or `{ x = 3, y = 4 }`. The options every call takes:
`color` (a packed color, `tools.color` when left out), `opacity` (0 to 255, scales the
color's alpha), `ink` (`"simple"`, `"alpha"`, `"lock-alpha"`, `"copy-alpha"`,
`"erase"`, `"erase-only"`), `brush` (`"circle"`, `"square"`, `"line"`), `size`
(`tools.brushSize` when left out), `angle` (degrees, for the line brush) and
`pixelPerfect`.

The same call always draws the same pixels: the spray's dots come from its `seed` (0
when left out), never from the clock.

The selection tools work the same way and hand back the mask they made:

| Call | Selects |
| --- | --- |
| `tools:selectRect(x, y, w, h, opts)` | A rectangle. |
| `tools:selectEllipse(x, y, w, h, opts)` | An ellipse in that box. |
| `tools:lasso(points, opts)` | The shape the path closes, three points or more. |
| `tools:wand(x, y, opts)` | Pixels like that one, with `tolerance`, `contiguous`, `layer` and `frame`. |
| `tools:selectColor(c, opts)` | Every pixel of the layer with that color. |

Each also changes the selection with its mask, as `opts.how` says (`"replace"`, the
default, `"add"`, `"subtract"` or `"intersect"`), unless `opts.apply` is `false`. A mask
has `width`, `height`, `count` (its pixels), `bounds` (a table, or `nil` when empty),
`mask:contains(x, y)`, `mask:get(x, y)` (0 to 255) and `mask:select(how)`, which puts it
in the selection later.

`examples/scripts/spaceship.lua` draws a small mirrored spaceship from a seed on a new
layer, with rectangles in colors picked by Lua's `math.random` after
`math.randomseed(seed)`: the same seed always gives the same ship, so a script can be
random and still repeat exactly.

```lua
local m = tools:wand(4, 4, { tolerance = 8, apply = false })
console.log("the wand found", m.count, "pixels")
if m.count < 200 then m:select("add") end
```

```lua
tools:rect(2, 2, 12, 8, { filled = true, color = color.hex("#2b4a6f") })
tools:line(2, 10, 13, 10, { brush = "square", size = 2 })
tools:spray({ { 8, 4 } }, { radius = 4, density = 30, seed = 42 })
```
