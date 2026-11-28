# Studio: scope

xd-art gets a second mode. Convert is what the app has always been: open an image, get
pixel art. Studio is a sprite editor: layers, frames, animation, a palette and drawing
tools, with the conversion engine available as one more way to put pixels on a layer.

Both modes live in the same window and the same binary. Switching between them does not
restart anything and each one keeps its state.

## What Studio is

- A document model (`xd-art-doc`): a sprite with a color mode, a palette, a tree of
  layers and groups, frames with durations, cels where a layer meets a frame, animation
  tags, slices, a selection and an undo history made of transactions.
- A drawing engine (`xd-art-paint`): brushes, lines, shapes, fills, inks, symmetry,
  tiled drawing, selections, transforms and layer compositing with blend modes and onion
  skin. It works on the model and knows nothing about windows.
- File formats (`xd-art-fmt`): its own `.xda` document format, PNG and numbered PNG
  sequences, GIF, sprite sheets with JSON, and palette files.
- Generators (`xd-art-gen`): the Convert engine as a generator, palette generators and
  procedural patterns, behind one small trait that outside programs can also implement.
- An interface (inside the app) built for drawing: a thin tool column, an options strip
  that changes with the tool, docks for layers, timeline, palette and color, a command
  palette and a radial tool wheel.

The three color modes are RGBA with 8 bits per channel, indexed (up to 256 colors, one of
them optionally transparent) and grayscale with alpha. Every tool works in all three.

## What stays out

- A text tool with a real text editor. Text fields exist only where they are needed:
  layer names, hex colors, file names.
- Pen pressure and tilt. gpui 0.2.2 reports pointer position, buttons and modifiers, but
  no pressure (checked in its `MouseMoveEvent`).
- Writing formats of other editors. Reading one is only possible if its specification
  allows it; see [clean-room.md](../clean-room.md).
- Using the network on its own. What can use it (`net.fetch` and `net.serve` for
  scripts, in builds with the `net` feature, and the automation server, which only
  listens on this computer) is off until the user turns it on. External generators
  are programs the user runs on their own machine.
- Android. macOS only as far as gpui and the release workflow allow; it has not been
  built here.

## How it is built

The model, the drawing engine, the formats and the generators are libraries with no
interface code, tested without a window. The app only turns pointer and keyboard events
into calls on them and shows the result. That split is also what makes the Lua API and
the command line subcommands cheap to add: they call the same functions.

The order of work is the model first, then the drawing engine and the formats, then the
interface, then the generators, scripting and performance work.
