# Examples

Everything here is run by the test suite, so it keeps working as xd-art changes.

| Folder | What is in it |
| --- | --- |
| `scripts/` | Document scripts for Studio: whole little programs, below. |
| `studio/` | Shorter document scripts, one or two parts of the API each, used by `docs/studio/scripting.md`. |
| `formats/` | File formats written in Lua: PPM, and a C array header. |
| `extension/` | A small extension: a format script and a palette, with its manifest. |
| `lua/` | Scripts for the conversion engine (`xd-art-cli run`). |
| `recipes/` | Conversion recipes. |
| `themes/` | A theme file. |
| `generators/` | A Rust example of a sprite generator. |

## Running a script

In Studio, either copy it into the scripts folder (the Scripts menu's "open the folder")
and click it in the Scripts menu, or use "run a script" in the command palette and pick
the file. A script that asks for permissions shows what it wants first. Listeners and
tools (`auto-export.lua`, `stamp-tool.lua`) keep running once started.

From the command line, `xd-art-cli script <file> [--on <sprite>] [--allow <list>]
[args]...` runs it without a window, on the file given with `--on` or a blank 32 by 32
sprite. Nothing can ask there, so permissions are given with `--allow`. Dialogs give
their starting values. See `docs/cli.md`.

## The scripts

| Script | What it does | It shows | Needs |
| --- | --- | --- | --- |
| `heightmap.lua` | Rolling gray hills from a seed, on a new layer. | Value noise, `image.new`, writing a whole image at once, `sprite:newCel`. | nothing |
| `voxel.lua` | A small pile of isometric cubes in three shades of the tool color. | `tools:polygon`, drawing back to front, transactions. | nothing |
| `wave.lua` | Frames that sway the active cel row by row. | Reading and writing rows, `sprite:newFrame`, frame durations. | nothing |
| `outline.lua` | A one pixel outline around the drawing, on a layer below it. | Looking at neighbors, `image:crop`, placing layers. | nothing |
| `white-to-alpha.lua` | Makes a white background transparent. | Pixel colors with `color.unpack`, putting an image back in its cel. | nothing |
| `random-creature.lua` | A mirrored creature with eyes from a seed, as a new sprite. | `math.randomseed`, `app.newSprite`, `saveCopy`. | `write`, only to save |
| `spaceship.lua` | A mirrored spaceship from a seed, on a new layer. | Seeded randomness with the drawing tools. | nothing |
| `widget-gallery.lua` | A dialog with every widget, whose callbacks talk to each other. | `app.dialog` and every widget type; the one to open by hand to see them. | nothing |
| `http-get.lua` | Adds the colors of a `.hex` palette on the web to the palette. | `net.fetch`. | `fetch`, and a build with the network |
| `automation-client.lua` | Drives another Studio through its automation server: makes a sprite, draws, exports. | JSON-RPC calls with `net.fetch` (`docs/studio/automation.md`). | `fetch`, and a build with the network |

Builds with the network are made with `cargo build -p xd-art-cli --features lua-net`;
without it, the two network scripts say so and change nothing.

```text
xd-art-cli script examples/scripts/heightmap.lua --on blank.png 7
xd-art-cli script examples/scripts/wave.lua --on flag.png 8 2 8
xd-art-cli script examples/scripts/random-creature.lua 12 out --allow write
```
