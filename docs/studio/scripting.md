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
- `read` gets the whole file as a Lua string (strings hold any bytes) and returns an
  image. `write` gets an image and returns the file as a string. A format can have only
  one of the two.
- An image is a table: `width`, `height`, and `pixels`, a string of 4 bytes per pixel
  (red, green, blue, alpha), rows from the top. Studio checks that `pixels` has exactly
  `width * height * 4` bytes and says so when it does not.
- One script can register several formats.

Each read or write runs the script in a fresh Lua state and calls the function, so
nothing leaks from one file to the next. Errors show the script's path and the line.
A script that runs for more than 5 seconds on one file is stopped with an error.
Opening runs off the interface thread, so a slow script does not freeze the window.

The code is in `crates/xd-art-lua/src/formats.rs`.

### Where Studio finds them

Format scripts go in a `formats` folder next to the config file (`%APPDATA%\xd-art\formats`
on Windows, `~/.config/xd-art/formats` on Linux). The command "open the folder of
format scripts" in the command palette creates it and opens it.

Studio only looks in the folder when a file is not in a format it knows: opening a file
whose bytes match no built-in format, or saving a copy under an extension it does not
write. Then it loads the scripts, picks the first one (by format name) that registers the
extension and can read or write, and uses it. A script that fails to load is skipped.

The system file dialogs Studio uses do not take a list of file types, so script formats
do not appear in a list there; typing the extension is enough. The command line tool
does not use format scripts yet.

### Examples

`examples/formats/` has two scripts, both run by the tests of `xd-art-lua`:

- `ppm.lua` reads and writes binary PPM (P6), the plain RGB format many image tools
  understand. Comments in the header are read; transparency is written over black.
- `c-array.lua` only writes: the frame as a C header with its size and an array of
  `0xAARRGGBB` values, for compiling a sprite into a program.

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

Lists are numbered from 1, as in Lua; pixel positions start at 0, as in images. The
globals so far:

- `app.apiVersion` (1 now; it grows when the API grows, and a change that breaks
  scripts would only come with a new major version, noted in the roadmap),
  `app.version`, `app.transaction(name, fn)`;
- `sprite`, with `width`, `height`, `mode`, `layers` (bottom to top, groups too),
  `frames`, the active `layer` and `frame` (both settable) and `sprite:cel(layer,
  frame)`;
- a layer's `name`, `visible`, `locked`, `opacity`, `blend` (settable), `kind`, `parent`,
  `index` and `layer:cel(frame)`; a frame's `index` and `duration` (settable) and
  `frame:cel(layer)`; a cel's `layer`, `frame`, `x`, `y`, `opacity` (settable) and
  `bounds`;
- `sprite.palette` (`#palette`, `get`, `set`, `add`, `remove`, `transparent`) and
  `sprite.selection` (`bounds`, `contains`, `all`, `none`, `invert`, `rect`);
- `color.rgba`, `color.unpack`, `color.hex`: colors travel as packed numbers;
- `tools.color`, `tools.background`, `tools.brushSize`;
- `print`, which writes to the script's log.
