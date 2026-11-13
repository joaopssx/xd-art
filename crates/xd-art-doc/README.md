# xd-art-doc

The document model of xd-art Studio: a sprite with its color mode, palette, layers and
groups, frames, cels, animation tags, slices, selection and undo history.

The crate has no interface code and does no file I/O. Every change goes through methods
that keep the model consistent (a cel always points at a layer and a frame that exist,
groups never contain themselves), and every change that should be undoable is recorded as
a transaction. Reading and writing files is `xd-art-fmt`'s job, drawing is
`xd-art-paint`'s.

Features:

- `quantize` (default): converting an RGBA sprite to indexed builds the palette with the
  xd-art engine's quantizer.
