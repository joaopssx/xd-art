# Clean-room policy

xd-art is MIT licensed. The best known open source sprite editor, LibreSprite, is GPL-2.0:
it is a fork of the last GPL version of Aseprite. Code taken or adapted from either one
would make xd-art a derived work under the GPL, so the Studio mode is written without
looking at their code.

## The rules

- No code from LibreSprite or Aseprite is copied, translated or adapted. Their source
  directories are not opened, not even to check how something is done.
- The same goes for everything else they ship: interface texts, icons, images, themes,
  data files, default shortcuts, menu structure and screen layout.
- What may be used is the public list of what such editors can do: their README and
  their user documentation. A feature is an idea, not code. "Linked cels" or "onion
  skin" are names of common features, not of anyone's implementation.
- Algorithms come from public literature and are implemented from scratch: lines rounded
  to the nearest pixel, the midpoint ellipse, scanline flood fill, Scale2x and EPX, Bayer matrices,
  de Casteljau subdivision for curves, the standard blend mode formulas.
- The data structures, the `.xda` format, the interface and the Lua API are designed
  for xd-art.
- Their names do not appear in the interface, in file or crate names, in binaries or in
  any description of xd-art. They only appear factually in this file,
  [credits.md](credits.md) and [compat.md](compat.md).
- Shortcuts that are operating system conventions (Ctrl+Z, Ctrl+S, Ctrl+C, Ctrl+V and
  the like) are used because every program uses them. Tool keys and everything else are
  chosen for xd-art.

If at some point it looks like the only way forward is to read another editor's code,
the work stops there and the question goes to the owner of the project instead.

## What was consulted

- The feature list the owner wrote for the Studio mode, based on the public feature
  lists of sprite editors.
- Public descriptions of the classic algorithms listed above.
- gpui's own source and examples, which is how the canvas is drawn (Apache-2.0).

- For the color and noise work of November 2026 (`docs/studio/ext-okhsl.md`,
  `docs/studio/ext-noise.md`): Björn Ottosson's two public articles on Oklab (2020) and
  on Okhsv and Okhsl (2021), and the general description of simplex noise (a skewed
  lattice, gradients at the corners, a radial falloff). The features themselves came
  from a list the owner wrote of what popular editor extensions and scripts do; no
  extension or script was opened, downloaded or read.

No source file of LibreSprite or Aseprite has been opened while writing xd-art.

## Other editors' files

Reading `.ase` and `.aseprite` files would help people move their work over. That is
only done if the official description of the format can be used under its license. The
investigation and its result are recorded in [decisions.md](decisions.md) and
[compat.md](compat.md) when that part of the work is reached. Writing those files is not
planned in any case.

## What was written from scratch

All of Studio: the document model, undo, compositing, every tool, the `.xda` format, the
importers and exporters for PNG, GIF and sprite sheets, the interface and the scripting
API. The parts that come from xd-art's own Convert engine (quantization, dithering
matrices, palette files) were already written from scratch for xd-art, see
[credits.md](credits.md).
