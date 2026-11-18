# The sprite

## Properties

"sprite properties" (Ctrl+Alt+P, Cmd+Alt+P on macOS) shows what the document holds:
size, color mode, palette entries, frames and the length of all of them together, image
layers and groups, cels and the distinct images behind them (fewer when cels are
linked), the pixel values drawn, tags, slices, the memory the pixels take (an image
shared by several cels or copies counts once) and the memory of the undo history. The
numbers come from `Sprite::stats` and are worked out when the dialog draws.

## Duplicate

"duplicate sprite", in the properties dialog and the command palette, opens a copy of
the document as a new untitled document, at the same frame. The copy has no undo
history and shares its pixels with the original until either changes an image (see
`model.md`, "Shared pixels"), so duplicating a large sprite takes no time and no memory
up front.
