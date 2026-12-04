# Palette files and tools

## GPL files

`xd_art_fmt::gpl` reads and writes the GPL palette text format with everything it can
hold. A file starts with its fixed header line; then come optional `Name:` and
`Columns:` lines, comments starting with `#`, blank lines, and one color per line: red,
green and blue from 0 to 255 separated by spaces or tabs, then optionally the color's
name. Metadata goes in comments of the form `# Author: ...` and `# Source: ...`, which
other programs skip as comments and this reader reads back. Windows line ends and a
byte order mark are accepted.

A line that is none of these is an error naming its line number ("palette file, line 3:
a channel is past 255"), as are a missing header, a color with fewer than three
numbers, and a file with no colors. Loading and saving `.gpl` palettes in Studio and
Convert go through this reader and writer, so color names survive both ways (the old
writer put them after a hex column, where they were not read back). Tests check that
the name, columns, colors, color names and metadata come back unchanged, that comments,
blanks, tabs and Windows line ends are accepted, and that each kind of malformed file
names the right line.

## Palette manifests

`xd_art_core::manifest` lists a palette as text, one row per color with its index, its
`#rrggbbaa` value, its name and how many pixels use it, in Markdown (a table under a
heading), CSV (with a header row, quoted where needed) or JSON (the name and a list of
colors, a missing name as `null`). A color listed twice in a palette counts its pixels
on its first place. The command line writes one for any file Studio opens, counting
the pixels of every frame as shown:

    xd-art-cli manifest sprite.xda                 Markdown to the terminal
    xd-art-cli manifest sprite.xda -o colors.csv   the format from the extension

A sprite in RGBA mode has an empty palette, so its manifest has no rows. Tests check
the counts, the hex values and that each format escapes names with commas, quotes and
bars.
