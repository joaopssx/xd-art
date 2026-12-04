# The .xda format

`.xda` is Studio's own file format. It stores one sprite: size, color mode, palette,
frames, the layer tree, cels with their links, tags, slices and free-form metadata. The
undo history and the selection are not stored.

The code is `crates/xd-art-fmt/src/container.rs` (the container) and `xda.rs` (the
chunks).

## Layout

```text
file   = magic version reserved chunk* end
magic  = 89 58 44 41 0D 0A 1A 0A          "\x89XDA\r\n\x1a\n"
version: u16, reserved: u16 (0)
chunk  = kind[4] flags:u8 length:u32 payload[length] crc:u32
end    = the chunk "END " with an empty payload
```

All numbers are little endian. `flags` bit 0 says the payload is zlib compressed; the
other bits are reserved and must be 0. `crc` is the CRC-32 (the one PNG and zip use) of
the payload as stored. Strings are a `u16` byte length followed by UTF-8.

The magic number is built like PNG's: a first byte above 127 and a CR LF plus Ctrl-Z
inside, so a file damaged by a text-mode transfer fails right away.

This is a real file, an 8x8 indexed sprite with two frames and one tag, as printed by
`cargo run -p xd-art-fmt --example anatomy`:

```text
378 bytes
header: 89 58 44 41 0d 0a 1a 0a 01 00 00 00
  12  INFO  raw   13 bytes
  38  PALT  raw   25 bytes
  76  FRAM  raw   8 bytes
  97  LAYR  raw   28 bytes
 138  IMAG  zlib  18 bytes
 169  IMAG  zlib  18 bytes
 200  CELS  zlib  22 bytes
 235  TAGS  raw   32 bytes
 280  SLIC  raw   4 bytes
 297  META  raw   4 bytes
 314  THMB  zlib  38 bytes
 365  END   raw   0 bytes
```

The writer compresses a chunk only when that makes it smaller, which is why the small
chunks above are stored raw.

## Chunks

`INFO` is required. The others can appear in any order, except that a layer's parent
comes before it: the reader handles frames and the palette first, then layers and
images, then cels, then the rest, whatever their order in the file. The writer always
uses the order above. Only `INFO`, `PALT`, `FRAM`, `LAYR`, `IMAG` and `CELS` are needed;
files from earlier builds without the later chunks open the same.

| chunk | payload |
|---|---|
| `INFO` | width `u32`, height `u32`, color mode `u8` (0 RGBA, 1 indexed, 2 gray), then the background color (4 bytes RGBA; files from before it end after the mode and read as white) |
| `PALT` | has transparent `u8`, transparent index `u8`, count `u16`, then per color: RGBA (4 bytes), name (string, empty for none) |
| `FRAM` | count `u32`, then a duration in milliseconds `u16` per frame |
| `LAYR` | one chunk per layer: id `u32`, parent id `u32` (`0xFFFFFFFF` for the top level), kind `u8` (0 image, 1 group), flags `u8` (bit 0 visible, bit 1 locked, bit 2 the background layer, only on the bottom layer of the top level, bit 3 a group that passes through), opacity `u8`, blend mode (string), name (string) |
| `IMAG` | one per image: id `u32`, width `u32`, height `u32`, mode `u8`, then the pixels row by row, 4, 1 or 2 bytes each |
| `CELS` | count `u32`, then per cel: layer id `u32`, frame `u32`, image id `u32`, x `i32`, y `i32`, opacity `u8` |
| `TAGS` | count `u32`, then per tag: name, first frame `u32`, last frame `u32`, color (3 bytes), direction (string: `forward`, `reverse`, `ping-pong`) |
| `SLIC` | count `u32`, then per slice: name, color (3 bytes), key count `u32`, and per key: frame `u32`, bounds (x `i32`, y `i32`, w `u32`, h `u32`), has center `u8` and the center rectangle if 1, has pivot `u8` and the pivot (x `i32`, y `i32`) if 1 |
| `META` | count `u32`, then key and value strings |
| `LOOP` | only when the sprite has a loop section: first frame `u32`, last frame `u32` |
| `PIVT` | only when the sprite or a frame has a pivot: has a sprite pivot `u8`, its x `i32` and y `i32` (0 when there is none), count `u32`, then per frame with its own pivot: frame `u32`, x `i32`, y `i32` |
| `TREP` | only when a tag has a repeat count: count `u32`, then per tag (in `TAGS` order) how many times it plays, `u16`, 0 for over and over. Kept in its own chunk so `TAGS` keeps its layout; older readers keep it as an unknown chunk |
| `GUID` | only when there are guides: count `u32` and that many x `i32` of the vertical guides, then count `u32` and the y `i32` of the horizontal ones |
| `GRID` | only when the sprite has a work grid: cell width `u32`, cell height `u32`, offset x `i32`, offset y `i32`, color (4 bytes RGBA, the alpha is the opacity), automatic opacity `u8` |
| `PRSP` | only when the sprite has perspective guides: mode `u8` (0 one vanishing point, 1 two, 2 the horizon only), flags `u8` (bit 0 shown, bit 1 lines snap), then five `f32` as their IEEE bits in a `u32` each: first point x and y, second point x and y, horizon y |
| `LINK` | only when the sprite has derived layers: a count `u32`, then for each the derived layer and its source layer (`u32` ids as in `LAYR`), the outline color (4 bytes RGBA), width `u8` (1 to 8) and whether diagonal neighbours count `u8`. Read after the layers; a link to a layer that is not in the file is dropped |
| `THMB` | frame 0 shrunk to at most 64 pixels on a side (nearest, never enlarged): width `u32`, height `u32`, RGBA bytes. Only for previews; loading ignores it |
| `REFS` | only when the sprite has reference images. Count `u32`, then per reference: name, kind `u8` (0 linked: a path string; 1 embedded: width `u32`, height `u32` and the RGBA bytes), x `i32`, y `i32`, scale in percent `u16`, opacity `u8`, visible `u8`, locked `u8`. Readers that do not know `REFS` skip it; the picture is the same without it |

Layers are listed so that each layer's parent comes first and the children of a group
are in drawing order, bottom first. Ids in the file are only names within the file;
loading gives every layer and image a fresh id.

Linked cels are cels that name the same image id. An image is stored once however many
cels show it.

Blend mode names are `normal`, `multiply`, `screen`, `overlay`, `darken`, `lighten`,
`addition`, `subtract`, `difference`, `color-dodge`, `color-burn`, `hard-light`,
`soft-light`, `exclusion`, `hue`, `saturation`, `color` and `luminosity`. An unknown name
reads as `normal`.

## Versions and compatibility

- The version in the header is 1. A file with a higher version is refused with an
  error that says so, instead of being read wrong.
- A chunk kind the reader does not know is kept as it is and written back, after the
  chunks this version writes, the next time the document is saved. New optional data
  goes into new chunks, so an older xd-art opens a newer file of the same version and
  saving it there does not lose what it could not read.
- Changing the layout of an existing chunk means a new version number.

## Reading damaged or hostile files

The reader never trusts a length:

- every chunk length is checked against what is left of the file before anything is
  read or allocated, and every CRC is checked;
- compressed chunks are inflated with a cap: the total of all payloads cannot pass the
  memory limit (1 GiB by default), and a chunk that would is refused;
- counts inside a chunk cannot claim more entries than the chunk has bytes for;
- sprite and image sides are checked against the side limit (8192 by default) before
  the pixels are allocated;
- every reference (a cel's layer and image, a layer's parent, a tag's frames) must exist,
  and the sprite is built through the document's own methods, which refuse anything
  that would break the model.

`crates/xd-art-fmt/tests/robust.rs` feeds the reader every prefix of good files,
flipped bytes, spliced chunks and random data on every test run, and `fuzz/` has a
cargo-fuzz target for longer runs (see `docs/decisions.md` for the first results).

Saving writes `name.xda.part` and renames it over `name.xda` once it is complete, so a
crash while saving leaves the previous file intact.

## Sprite sheet JSON

A sprite sheet export (`xd-art-fmt/src/sheet.rs`) writes a PNG and this JSON next to it.
This is the default "array" style; `sheets.md` shows the "hash" and "atlas" styles.
The same sprite as above, two frames in a row with one pixel between them:

```json
{
  "image": "idle.png",
  "size": {"w": 17, "h": 8},
  "sprite": {"w": 8, "h": 8},
  "scale": 1,
  "frames": [
    {"frame": 0, "x": 0, "y": 0, "w": 8, "h": 8, "offset": {"x": 0, "y": 0}, "duration": 100},
    {"frame": 1, "x": 9, "y": 0, "w": 8, "h": 8, "offset": {"x": 0, "y": 0}, "duration": 100}
  ],
  "tags": [
    {"name": "idle", "from": 0, "to": 1, "direction": "ping-pong"}
  ],
  "slices": [
  ]
}
```

`x`, `y`, `w`, `h` are where the frame is in the sheet. `offset` is where that part sits
in the sprite: it is only different from zero for packed sheets, where each frame is
trimmed to what is drawn in it. A frame turned a quarter clockwise to fit has
`"rotated": true`, and its `w` and `h` are its size on the sheet. Frames stored once
because they repeat an earlier one have the same `x` and `y` as it (see `sheets.md`).
A frame with a pivot (its own or the sprite's) has `"pivot": {"x": .., "y": ..}`, in
sprite pixels. Every pixel value is already multiplied by `scale`.
Slices have a list of `keys`, each with its frame, bounds, and `center` and `pivot` when
they are set.

## Looking without loading

`xda::summary` reads the size, color mode, frame and layer counts and the thumbnail of a
file, stepping over the pixel chunks without decompressing them or checking their CRC.
It is what the recent files list uses.
