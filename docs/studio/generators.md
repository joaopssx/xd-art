# Generators

A generator makes an image from a few numbers. Studio uses generators for the
conversion engine (an image in, pixel art out), for palettes and for procedural
patterns. They all live in `xd-art-gen` and share one small trait.

## The trait

```rust
pub trait Generator: Send + Sync {
    fn name(&self) -> &str;
    fn params(&self) -> Vec<Param>;
    fn generate(&self, size: (u32, u32), values: &[f64], seed: u64, cancel: &Cancel)
        -> Result<Image>;
}
```

- `params` lists the numbers it takes, each with a range and a default.
- `generate` gets one value per parameter, in that order, already checked against the
  ranges, and returns an RGBA image of exactly the size asked for.
- The same size, values and seed give the same image.
- Long work calls `cancel.check()` now and then, so it can be stopped.

A `Registry` keeps generators by name. `Registry::run` fills in defaults, checks the
values, runs the generator and checks the result's size and color mode.

## The converter

`convert::Converter` is the conversion engine of Convert as a generator: a source image
and the same settings Convert uses (sampling, palette, dithering, post-processing), and
the size asked for is the size of the pixel art. Nothing is converted in `xd-art-gen`
itself; the pixels go through `xd_art_core`'s pipeline and come back as a Studio image.

`convert_cel` converts one cel in place at its own size, and `convert_layer` every cel
of a layer, each as one undo step. In an indexed or gray sprite each converted pixel
takes the sprite's closest value (the nearest palette color in an indexed sprite).
Cancelling leaves the cels as they were.

## Palettes

`palettes` makes palettes without a picture to convert:

- `extract(images, n)`: up to `n` colors standing for the opaque pixels of several
  images together (the engine's k-means, with a fixed seed, so the same images give the
  same colors).
- `harmony(color, kind)`: the color and the ones that go with it: complementary,
  analogous, triad, split complementary or tetrad, keeping saturation and value.
- `ramp(color, n, shift)`: `n` colors from dark to light around the color's hue. Toward
  the dark end the hue turns by up to `shift` degrees toward blue and saturation rises;
  toward the light end it turns toward yellow and saturation falls.

## Procedural generators

`procedural::registry()` holds these. Every one takes two colors, `color-a` and
`color-b`, each as one number `0xRRGGBB`.

| name | parameters | what it makes |
|---|---|---|
| `noise` | `cell`, `octaves`, `levels`, `tile` | value noise in flat levels; with `tile` 1 it wraps at both edges, so copies side by side have no seam |
| `checker` | `cell` | squares |
| `stripes` | `width`, `direction` (0 across, 1 down, 2 diagonal) | bands |
| `bricks` | `width`, `height`, `mortar` | brick rows, every other one offset by half a brick |
| `dots` | `spacing`, `radius` | a grid of round dots |
| `dither-gradient` | `direction` (0 across, 1 down, 2 from the middle), `steps`, `matrix` (0 none, 1 to 3 Bayer 2, 4, 8) | bands between the two colors, dithered where they meet with the engine's ordered matrices |

The same size, values and seed give the same image; only `noise` uses the seed. The
patterns join without a seam when the size is a multiple of their period.

## Recipes

A generation recipe is a Convert recipe (`docs/recipes.md`) with one more key for the
patterns generator:

```json
{
  "xd-art": 1,
  "dither": { "mode": "bayer4x4" },
  "generator": { "name": "noise", "seed": 7, "values": { "cell": 12, "levels": 3 } }
}
```

Parameters left out take their defaults, and Convert ignores the `generator` key, so the
same file works in both modes. The Generate panel saves the current generator and
conversion settings under a name, in a `recipes` folder next to the config file, and
lists that folder when the list is opened. The first nine recipes load with Alt+1 to
Alt+9. A loaded recipe's conversion settings are used by the generate dialog, also when
it is opened afterwards.

## Programs as generators

`External` runs a program on your own machine as a generator. xd-art starts it as

```text
program [its own arguments] --width W --height H --seed S --NAME VALUE ...
```

with one `--NAME VALUE` pair per parameter. The program writes exactly `W * H * 4`
bytes to standard output: the pixels row by row, top to bottom, each as red, green,
blue and alpha, and exits with 0. If it exits with anything else, what it wrote to
standard error is shown. Cancelling stops the program.

xd-art sends nothing over the network and keeps no keys or passwords for these
programs. A program that needs them reads its own configuration.

`examples/generators/stripes.rs` is a complete example that only uses the standard
library:

```text
cargo build -p xd-art-gen --example stripes
target/debug/examples/stripes --width 8 --height 2 --seed 1 --band 2 > out.rgba
```

It prints 64 bytes for that size. `crates/xd-art-gen/tests/external.rs` runs it through
`External` and checks the pixels.
