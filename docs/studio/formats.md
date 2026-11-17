# Formats

Studio's own format is `.xda` (see `format-xda.md`). Everything else is an import or an
export. The simple formats are written by hand in `crates/xd-art-fmt/src/formats/`,
from their public descriptions; PNG and GIF go through the `png` and `gif` crates.

Every reader checks each length against the file and against the memory limits before
allocating, so a damaged file gives an error message, never a crash. The tests cut every
sample file at every length and flip every byte to make sure of that.

## BMP

Reads 1, 4 and 8 bit palette bitmaps (plain or RLE compressed), 16, 24 and 32 bit
bitmaps with or without bit masks, rows from the bottom or from the top, and the old
OS/2 header. A 32 bit file whose alpha bits are all zero is read as opaque: many
programs write zeros there and mean "no alpha".

Writes indexed images as 8 bit palette bitmaps (the palette has no alpha in BMP, so a
transparent index becomes an ordinary color) and everything else as 32 bit with an
alpha mask in a version 4 header. Programs that understand the mask see transparency;
the rest see an opaque image.

## TGA

Reads color mapped, true color and gray images at 8, 15, 16, 24 and 32 bits, plain or
run length encoded, stored from any corner. TGA has no signature at the start of the
file, so Studio recognizes it by its extension or by a plausible header.

Writes run length encoded files, top row first: indexed images keep their palette with
alpha (a 32 bit color map), everything else is 32 bit true color.

## PCX

Reads 256 color images (palette at the end of the file), 16 color images (one 4 bit
plane or four 1 bit planes), black and white images, and 24 or 32 bit images stored as
planes of 8 bits.

Writes indexed images as 256 color files and everything else as 24 bit. PCX readers
mostly ignore a fourth plane, so alpha is not written.
