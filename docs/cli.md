# Command line

`xd-art-cli` does everything the engine does, without a window. It is a separate
binary so scripts and servers do not carry the GUI.

```sh
xd-art-cli convert photo.jpg -o sprite.png -w 64 --keep-aspect -p pico-8 -d floyd -s 4
xd-art-cli convert anim.gif -o small.gif --extract 12 --gif-palette shared
xd-art-cli convert photo.jpg --suggest
xd-art-cli info sprite.png anim.gif
xd-art-cli list palettes
```

## Commands

| command | what it does |
|---|---|
| `convert <input> -o <output> [options]` | one conversion; the output format comes from the extension |
| `batch <inputs>... -o <folder> [options]` | the same settings over many files (or `--next-to-input` instead of `-o`) |
| `script <file.lua> [options] [args]...` | runs a Studio document script, see below |
| `command <Name> [key=value]... <files>...` | runs one Studio command on many files, see below |
| `shell [--on <file>] [--allow <list>]` | Lua typed line by line on one document, see below |
| `noise [options] <out>` | a noise picture or a looping animation, see below |
| `info <file>...` | prints size (and frame count for GIFs) from the file header |
| `list <what>` | `palettes`, `presets`, `samplers`, `metrics` or `dithers` |
| `--version`, `--help` | |

Input formats: PNG, JPEG, BMP, TGA, QOI, GIF. Output formats: PNG, BMP, TGA, QOI,
GIF. A GIF in and a GIF out keeps the animation; a GIF in and anything else out
converts the first frame. JPEG is not offered as output on purpose, its compression
smears exactly the hard edges pixel art is made of.

## Options

Options apply in the order given, so `--preset game-boy -w 80` starts from the preset
and then changes the width. `--preset` and `--recipe` replace everything set before
them.

### Size and sampling

| option | default | |
|---|---|---|
| `-w`, `--width <px>` | 64 | target width |
| `-h`, `--height <px>` | 64 | target height (`-h` is height, help is `--help`) |
| `--keep-aspect` | off | height follows the width and the source aspect ratio |
| `--divide <n>` or `<nxm>` | | divide the source size instead of a fixed size |
| `--sample <mode>` | `nearest` | `nearest`, `bilinear`, `bicubic`, `lanczos`, `box`, `cluster`, `edge` |
| `--offset <x,y>` | `0,0` | sample position shift in output pixels, -1 to 1 |
| `--edge-strength <0..1>` | 0.6 | how hard `edge` keeps edges |

### Prepare and adjust

| option | default | |
|---|---|---|
| `--blur <radius>` | 0 | blur before sampling |
| `--blur-compat` | off | the original program's box blur instead of a gaussian |
| `--sharpen <amount>` | 0 | unsharp mask after sampling |
| `--brightness <-1..1>` | 0 | |
| `--contrast <x>` | 1 | |
| `--saturation <x>` | 1 | 0 is grayscale |
| `--hue <degrees>` | 0 | |
| `--gamma <x>` | 1 | |
| `--tint <rrggbb>` | `ffffff` | multiplied into every pixel |
| `--tint-strength <0..1>` | 1 | |

### Colors

| option | |
|---|---|
| `-p`, `--palette <name or file>` | built-in name (`list palettes`) or a `.gpl`, `.hex`, `.pal` or image file |
| `--extract <n>` | build an n color palette from the image |
| `--method <name>` | `k-means` (default), `median-cut` or `balanced` |
| `--lock <rrggbb>` | a color the extracted palette must keep; repeat for more |
| `--lospec <name or link>` | download from lospec.com; only in builds with the `online-palettes` feature |
| `--metric <name>` | `rgb`, `weighted`, `redmean` (default), `cie76`, `cie94`, `ciede2000` |

### Dithering

| option | default | |
|---|---|---|
| `-d`, `--dither <mode>` | `none` | `list dithers` for every mode |
| `--amount <0..1>` | 0.2 | strength of ordered dithering |
| `--alpha-threshold <0..255>` | 128 | pixels below become transparent |
| `--target-colors <n>` | 8 | boxes for `median-cut` |
| `--mask <image>` | | grayscale image, white is full dithering, black none |

### Post-processing and output

| option | default | |
|---|---|---|
| `--outline <index>` | | palette index drawn around shapes |
| `--inline <index>` | | palette index drawn on the inner edge |
| `--cleanup <0..2>` | 0 | remove isolated pixels |
| `--merge <distance>` | 0 | merge palette colors closer than this |
| `-s`, `--upscale <n>` | 1 | repeat every pixel n times |
| `--scanlines <0..1>` | 0 | darken one row per scaled pixel row |
| `--crt <0..1>` | 0 | screen curvature and vignette |
| `--gif-palette <mode>` | `shared` | `shared` or `per-frame` for animated output |
| `--handoff <dir>` | | also write an indexed PNG, `.gpl`, `.hex` and `.json` there |

### Settings files

| option | |
|---|---|
| `--preset <name>` | start from a style preset (`list presets`) |
| `--recipe <file>` | start from a recipe; presets saved by SLK_img2pixel work too |
| `--save-recipe <file>` | write the settings that were used |

Recipes are described in [recipes.md](recipes.md).

### Other

| option | |
|---|---|
| `--suggest` | print a suggested target size and why, then exit |
| `--json` | one JSON object per file on stdout instead of text |
| `-q`, `--quiet` | print nothing on success |
| `-f`, `--force` | replace output files that exist |
| `-j`, `--threads <n>` | worker threads; the default is one per core |

## Batch

```sh
xd-art-cli batch photos/ -o pixel/ --preset pico-8
xd-art-cli batch "frames/walk_*.png" -o out/ -w 32 --suffix _32
xd-art-cli batch textures/ -r -o pack/ --preset blocks-16 --texture-names
```

Inputs can be files, folders (every PNG, JPEG, BMP, TGA, QOI and GIF inside, sorted by
name) and patterns with `*` and `?` in the file name part. Quote patterns so the shell
does not expand them first. Every conversion option works the same as in `convert`.

| option | |
|---|---|
| `-o <folder>` | where the results go; created when missing |
| `--next-to-input` | instead of `-o`: each result goes beside its source, named `<name>-px` unless `--suffix` gives another ending. The context menu entries in `integration/` use this |
| `-r`, `--recursive` | look into subfolders too |
| `--format <ext>` | output format; by default the input's, with JPEG inputs written as PNG |
| `--suffix <text>` | added before the extension |
| `--texture-names` | lowercase ASCII names with the width appended (`Oak Log.png` at 16 becomes `oak_log_16.png`), as block game resource packs expect |

A broken file does not stop the batch: it is reported and the rest goes on. The exit
code is 1 when any file failed.

## JSON output

With `--json`, every converted file prints one JSON object on its own line, and
`batch` adds a summary line at the end. The fields below are stable: new fields may be
added in later versions, existing ones keep their name, type and meaning.

Success:

```json
{"input":"in/a.png","output":"out/a.png","ok":true,"width":256,"height":160,"colors":14,"frames":1,"ms":3.2}
```

| field | type | |
|---|---|---|
| `input` | string | path as given |
| `output` | string | path written |
| `ok` | bool | `true` |
| `width`, `height` | number | size of the written image, after upscaling |
| `colors` | number | palette colors actually used (for animations, the palette size) |
| `frames` | number | 1 for still images |
| `ms` | number | time for this file in milliseconds |

Failure:

```json
{"input":"in/broken.png","output":"out/broken.png","ok":false,"error":"could not decode in/broken.png: ..."}
```

Batch summary, always the last line:

```json
{"summary":true,"converted":2,"failed":1}
```

`convert --suggest --json` prints `{"input": ..., "width": ..., "height": ...}`.

## Exit codes

| code | meaning |
|---|---|
| 0 | everything worked |
| 1 | a conversion failed (file not found, broken image, output exists without `--force`) |
| 2 | usage error: unknown option, bad value, missing file name |

Errors go to stderr as one short line, for example
`could not access photo.png: No such file or directory (os error 2)`.

## export

Formats Studio does not know come from format scripts
(`docs/studio/scripting.md`): the `formats` folder next to Studio's config, or the
folder `--formats <folder>` names. `--set id=value` then sets the script format's
options, for example `--set name=hero` for the C array format.

```text
xd-art-cli export <file> -o <copy> [--frame n] [--scale n] [--quality n]
    [--gif-palette global|local] [--once] [--background rrggbb] [--set key=value,...]
```

Opens any file Studio opens (an `.xda` document, a GIF, PNG, BMP, TGA, PCX, ICO, QOI,
FLI or FLC, and JPEG and WebP in builds with those features, which the default build
has) and writes a copy in the format the output name says, with the same settings as
Studio's copy dialog (`docs/studio/formats.md`, "Copy settings"). `--set` takes those
settings as one line; the separate options set one each, and later ones win. An
unknown setting, a bad value, a frame past the end or an output format that cannot be
written stop with a message and a failing exit code.

```text
xd-art-cli export hero.xda -o hero.gif --gif-palette local --scale 3
xd-art-cli export hero.xda -o walk-2.png --frame 2 --scale 4
xd-art-cli export title.png -o title.jpg --set quality=85,background=202020
```

## script

`script` runs a Studio document script (`docs/studio/scripting.md`) without opening a
window. The script works on the file given with `--on`, opened as Studio opens it, or
on a blank 32 by 32 sprite; it changes nothing on disk unless it saves. What follows
the script's name, other than the options, reaches it as `arg[1]`, `arg[2]` and so on.

| option | what it does |
|---|---|
| `--on <file>` | the document the script works on |
| `--allow <list>` | the permissions it may use, like `read,write`; only those its header declares count. Nothing can ask, so without this it may use none |
| `--root <folder>` | keeps file access inside this folder |
| `--limit <seconds>` | the time limit, up to 600 (the header's `limit`, or 30) |
| `--json` | one JSON object as the result |

The objects are the ones Studio gives: dialogs open nothing and give their starting
values, and interface commands are reported as skipped. What the script prints goes
to stdout, its error to stderr. With `--json` the result is
`{"script":"name.lua","ok":true,"log":[...],"queued":[...],"opened":0}`, or
`{"script":"name.lua","ok":false,"error":"name.lua:3: ..."}`. Exit codes are those
above: 1 when the script fails, 2 for a mistake in the command line.

```text
xd-art-cli script examples/studio/gradient.lua --on hero.png
xd-art-cli script examples/studio/batch-resize.lua --allow read,write icons/*.png
```

## command

`command` runs one Studio command, by its stable name (`docs/studio/commands.md`), on
every file given, with the same parameters, and saves each result: in the folder given
with `--out` (or `-o`), under the same name, or over the file itself with
`--in-place`. The format follows the file's extension. Parameters are `key=value`;
whole numbers and `true`/`false` keep their kind, anything else is text. Only commands
that work on the document run here; the ones that only change Studio's window are
refused, with exit code 2.

```text
xd-art-cli command ChangeColorMode mode=indexed dither=40 sprites/*.png -o indexed
xd-art-cli command RoundDurations step=20 walk.xda run.xda --in-place --json
xd-art-cli command HueFilter hue=-30 saturation=10 grays=cool strength=40 art/*.png -o cooler
```

`HueFilter` is the hue and saturation filter (`docs/studio/filters.md`): `hue` in
degrees from -180 to 180, `saturation` and `lightness` in points from -100 to 100,
`space` (`hsl` or `hsv`), `grays` (`ignore`, `cool`, `warm` or `desaturate`), the
`strength` of cooling or warming from 0 to 100, and `palette=true` to change only the
palette. A Lua script runs the same with `app.command('HueFilter', { hue = 120 })`.

With `--json`, every file gives one line, `{"input":"a.png","output":"out/a.png","ok":true}`
or the same with `"ok":false,"error":"..."`. The exit code is 1 when any file failed.

## shell

`shell` opens an interactive Lua session on one document (`--on`, or a blank sprite),
with the objects document scripts have and the permissions `--allow` gives. Each line
runs as it is typed and keeps what the lines before it made; an expression shows its
value (`sprite.width` prints `80`). `:history` lists the lines so far, `!n` runs line
`n` again, `!!` the last one, and `:quit` or the end of the input ends the session.
The shell reads plain lines, so arrow keys edit and recall lines where the terminal
offers that itself (as Windows' console does), not everywhere. It also reads lines
piped into it, which makes it scriptable. The exit code is 1 when a line failed.

```text
xd-art-cli shell --on hero.xda
> #sprite.layers
3
> sprite.layers[3].name
outline
```

## noise

`noise` makes the picture Studio's noise generator makes (`docs/studio/ext-noise.md`)
and writes it in the format the file's extension names: a still picture, or with
`--frames` an animation that loops, which wants a format with frames (`.gif`, `.xda`).

| option | what it sets |
|---|---|
| `--kind <simplex\|grid>` | the noise: simplex, or grid noise (`perlin` works too) |
| `--compose <sum\|folded\|turbulence>` | how the octaves add (`docs/studio/ext-wave.md`) |
| `--stretch <f>`, `--angle <deg>` | features longer along a direction, 1 to 8 (1) |
| `--repeat <x>x<y>` | repeat every so many pixels across and down, 0 for none |
| `--loop` | grid noise closes its loop in time |
| `--contrast <f>`, `--brightness <f>` | the response curve (1, 0) |
| `--seed <n>` | the seed |
| `--size <w>x<h>` | the picture's size, 1 to 4096 each way (64x64) |
| `--scale <px>` | about how many pixels a feature spans, 1 to 512 (32) |
| `--radius <r>` | how large a patch of noise it covers, 0.1 to 16 (1) |
| `--origin <x>,<y>[,<z>]` | where it starts; z picks another slice |
| `--octaves <n>`, `--lacunarity <f>`, `--gain <f>` | the octaves (4, 2, 0.5) |
| `--levels <n>` | flat levels, 0 for none |
| `--tile` | repeats without a seam |
| `--frames <n>`, `--fps <n>`, `--speed <f>` | an animation that loops (16, 12, 2) |
| `--low <rrggbb>`, `--high <rrggbb>` | the colors for the lowest and highest values |

Values outside a range are brought into it.

```text
xd-art-cli noise --seed 7 --size 128x128 --scale 24 --levels 6 --tile water.png
xd-art-cli noise --seed 3 --size 64x64 --frames 24 --fps 12 --low 102040 --high e0f0ff mist.gif
```

A document script has the same with `noise.image{...}` (`docs/studio/scripting.md`).
Normal maps run as the document command `NormalMap` (`strength`, `height`, `edges`,
`flip`, `all`):

```text
xd-art-cli command NormalMap strength=4 edges=wrap all=true tiles/*.xda -o normals
```


## manifest

    xd-art-cli manifest <file> [-o out.md|out.csv|out.json]

Lists the palette of any file Studio opens, one row per color with its index, hex
value, name and how many pixels of all frames use it. Without `-o` it prints Markdown;
with it the format comes from the extension. See `docs/studio/ext-palettes.md`.

## extract

    xd-art-cli extract <file> -o out.gpl [--frame N] [--layer NAME]
                       [--sort seen|lightness|hue|frequency] [--limit N]

Writes the distinct colors the frame shows (or one layer has there) as a palette file
of any palette format, by the extension. The limit runs from 1 to 256 (256 by default);
past it the rest are left out with a note on the standard error. See
`docs/studio/ext-palettes.md`.

## swatches

    xd-art-cli swatches <file> -o out.png [--columns N] [--cell N] [--gap N] [--labels]

Draws the palette of any file Studio opens as a PNG of swatches (8 columns of 8 pixel
swatches with a 1 pixel gap by default, values up to 64), with `--labels` writing each
color's index on its swatch. An RGBA document has no palette and is refused.
