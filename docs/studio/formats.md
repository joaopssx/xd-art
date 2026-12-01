# Formats

Studio's own format is `.xda` (see `format-xda.md`). Everything else is an import or an
export. The simple formats are written by hand in `crates/xd-art-fmt/src/formats/`,
from their public descriptions; PNG and GIF go through the `png` and `gif` crates.
PNG files also carry a color profile in and out when they have one
(`ext-color.md`).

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

## ICO

Reads the largest image of an icon or cursor file (the deepest one when several have the
same size), stored either as PNG or as a bitmap followed by a 1 bit transparency mask.
32 bit bitmap icons keep their alpha byte. Writes one image stored as PNG, which every
Windows since Vista reads. Icons are at most 256 pixels on a side; larger images are
refused with a message instead of being cut.

## QOI

Reads and writes QOI from its 1.0 specification. Files are written with three channels
when every pixel is opaque and four otherwise. Indexed images are written as RGBA.

## JPEG and WebP

Both come through the `image` crate and sit behind features of `xd-art-fmt` (`jpeg`,
`webp`), so tools that only need the simple formats do not carry their decoders. The
app turns both on. JPEG has no transparency: Studio composites the image over white
when writing one, at quality 90. WebP is written lossless, which keeps every pixel of
pixel art; the first frame of an animated WebP is what opens.

## Telling formats apart

Studio decides the format from the first bytes of the file, not from its name. A file
named `.png` that holds a bitmap opens as a bitmap, and the message says the name is
wrong. TGA is the exception: it has no signature, so it is recognized by its extension,
or by a header that makes sense when nothing else matched.

Each format also says what it can hold: transparency, a palette, several frames. When
saving to a format that cannot hold something the sprite has, Studio lists what would be
lost first (frames beyond the first, transparent pixels, separate layers).

| format | transparency | palette | frames |
|---|---|---|---|
| xda | yes | yes | yes |
| png | yes | yes | no |
| gif | yes | yes | yes |
| bmp | yes (32 bit) | yes | no |
| tga | yes | yes | no |
| pcx | no | yes | no |
| ico | yes | no | no |
| qoi | yes | no | no |
| jpeg | no | no | no |
| webp | yes | no | yes (read: first frame only) |

## Saving a copy in another format

"Save a copy" (Ctrl+Alt+S) picks the format from the extension typed. If the sprite has
something the format cannot hold, Studio lists it first and asks. When the sprite has
several frames and the format holds one, the choice is the frame on screen or every
frame as numbered files (`name_000.bmp`, `name_001.bmp`, ...).

## FLI and FLC

The animation formats of Autodesk Animator, read and written from their public
description. A file is a header and a list of frames; each frame holds chunks that set
palette entries or change pixels compared to the frame before. Reading goes frame by
frame from the file, so a long animation is not loaded whole before decoding.

Writing tries every kind of pixel chunk for each frame (whole frame, run length, and the
delta against the previous frame) and keeps the smallest. A frame identical to the one
before is stored with no pixel chunk at all. FLC files end with a "ring" frame that
turns the last frame back into the first, which players use to loop.

Both are 256 color formats without transparency: RGBA sprites get one palette for the
whole animation, and transparent pixels take the color of their palette entry. Timing
differs between the two:

- FLC stores milliseconds. The header gets the most common frame duration, and each
  frame header carries the frame's own duration, a field older players ignore.
- FLI stores one speed for every frame, in 70ths of a second. Durations that differ
  become the first frame's, and 40 ms becomes 43 ms (3/70 s). Studio says both when
  saving.

Studio opens `.fli` and `.flc` files like any other animation, reading them frame by
frame from disk. "Save a copy" writes FLC for a `.flc` name and FLI for a `.fli` one,
and puts what was rounded in the status bar next to the file name.

## Formats Studio does not read

Pixly's `.anim` animations and the old `.she` sprite format have no public
description, so Studio does not read them; export a PNG strip or a GIF from the program
that made them and import that. The reasoning is in
`docs/decisions.md`.

## Copy settings

Each format can be written with a few settings (`crates/xd-art-fmt/src/formats/options.rs`):

| setting | formats | values |
|---|---|---|
| `scale` | every format but `.xda` and FLI | 1 to 16, nearest neighbor, so pixels stay sharp |
| `palette` | GIF | `global` (one for the animation) or `local` (one per frame) |
| `loop` | GIF | `1` to play over and over, `0` to play once |
| `quality` | JPEG | 1 to 100 |
| `background` | JPEG | the color under transparent pixels, like `ffffff` |

WebP is always lossless (see `docs/decisions.md`). The settings read and write as one
line, `scale=2;palette=local;loop=1;quality=80;background=ffffff`; reading it refuses
unknown keys and bad values with a message that names them, and brings numbers out of
range into it. A GIF that plays once is written without the loop block, which players
read as "once".

In Studio, after "save a copy" asks for the file name, a small dialog shows the
settings of that format (scale for every format but `.xda` and FLI; one palette or a
palette per frame and "loop" for GIF; quality in steps of 5 for JPEG) and the size the
file will have, worked out again on every change by writing it in memory. "Save" keeps
the settings in the document's metadata under `copy` (so they are saved with the
`.xda`) and writes the copy. Formats without settings are written right away as before.
The size is worked out on the interface thread; for a long GIF that can take a moment
after each change.
