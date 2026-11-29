# Decisions

Short notes on choices that are not obvious from the code. Newest at the bottom. Dates are
when the decision was made.

## 2026-11-12: edition 2024 and resolver 3

gpui is an edition 2024 crate, so the workspace uses the same edition. Resolver 3 is the
default for edition 2024 and also respects `rust-version` when picking dependency
versions. The toolchain is pinned to 1.95.0 in `rust-toolchain.toml`.

## 2026-11-12: release profile

`opt-level = 3`, fat LTO, one codegen unit, `strip = true` and `panic = "abort"` for
release builds. Measured on a gpui hello world, which is most of what the GUI binary
weighs at this point (Windows 11, AMD Ryzen 9 7950X, rustc 1.95.0, gpui 0.2.2):

| profile | exe size |
|---|---|
| cargo default release (dynamic CRT) | 10,743,296 bytes |
| fat LTO, 1 CGU, strip, unwind, static CRT | 6,189,568 bytes |
| same with `panic = "abort"` | 4,951,552 bytes |

The fat LTO build takes about 2.5 minutes from scratch on that machine, against about
1.5 minutes for the default release profile.

There is also a `fast` profile (thin LTO, 16 codegen units, incremental) for working on
the interface, and dev builds compile all dependencies with `opt-level = 2` so decoding and
resizing a large image in a debug build is not painfully slow.

`panic = "abort"` is fine for xd-art because nothing in the code relies on catching
panics. The engine returns errors instead of panicking, mlua does not need unwinding to
report Lua errors (those go through Lua's own error mechanism and come back as `Result`),
and gpui does not catch panics either. With abort, a panic still prints its message, the
process just ends right there.

## 2026-11-12: static CRT on Windows

`.cargo/config.toml` adds `+crt-static` for `x86_64-pc-windows-msvc`. The executables then
run on a clean Windows install without the Visual C++ redistributable. On Linux this does
not apply: gpui loads Wayland, X11, xkbcommon and Vulkan libraries from the system, so a
fully static Linux binary is not possible. See [building.md](building.md).

## 2026-11-12: workspace lints

All crates inherit `unsafe_op_in_unsafe_fn = "deny"`, `missing_docs = "warn"` and
`clippy::undocumented_unsafe_blocks = "warn"`. CI runs clippy with `-D warnings`, so in
practice these are errors. xd-art-core turns on `clippy::pedantic` in its `lib.rs`;
individual pedantic lints are only allowed there with a comment saying why.

## 2026-11-12: gpui 0.2.2 from crates.io

gpui is published on crates.io, so I depend on `gpui = "=0.2.2"` instead of a git
dependency on the Zed repository. A git dependency would pull the whole Zed workspace
into the lock file and tie every build to a specific Zed commit. The exact version pin
(`=`) is on purpose: gpui changes its API between releases and an automatic minor
update could break the build. Upgrading is a deliberate change.

I checked the API against the crate source and its own examples, not from memory. Two
things learned that shape the GUI:

- The image sampler in the Windows (DirectX) and Linux (Blade/Vulkan) renderers is
  hardcoded to linear filtering. There is no option for nearest neighbor, so crisp pixels
  have to come from upscaling on the CPU. See the preview notes in [gui.md](gui.md).
- gpui depends on `image` with its default features, which includes every format the
  crate supports (AVIF, EXR, TIFF, WebP and so on). That weight lands in the GUI binary no
  matter what xd-art-core asks for. The engine itself keeps `default-features = false`.

## 2026-11-12: hand written error type

xd-art-core has one `Error` enum with a manual `Display` impl instead of `thiserror`.
It is about 40 lines and saves a proc-macro dependency (and its compile time) for
every crate that uses the engine.

## 2026-11-12: libc pinned to 0.2.189

Found while checking the Linux build: gpui's HTTP client pulls `xattr 0.2.3`, which no
longer compiles against libc 0.2.190 and later on Linux. The lock file keeps libc at
0.2.189 until gpui moves past that `xattr` version.

## 2026-11-12: image crate with a short format list

Decoding uses `image` 0.25 with `default-features = false` and only `png`, `jpeg`, `bmp`
and `tga` (plus `qoi` behind the feature of the same name). The default feature set
would also pull AVIF, EXR, TIFF, WebP, HDR and rayon into the engine, which the CLI and
the web build do not need. GIF goes through the `gif` crate directly, because animation
needs frame level control that `image` hides.

JPEG is input only. A pixel art result saved as JPEG would smear exactly the hard edges
the program is about.

None of these decoders can decode at a reduced scale, so the large image path decodes
once and then averages integer blocks. A memory limit (1 GiB by default, passed to
`image` as `max_alloc`) rejects files whose header asks for more.

## 2026-11-12: settings split per stage, defaults from the original

`Settings` is one struct per pipeline stage so each stage can be fingerprinted on its
own. The defaults are the ones of the original program's interface (64x64 nearest, no
dithering, redmean, alpha threshold 128, dither amount 0.2).

One default differs: the original starts with the DawnBringer 32 palette. I could not
find a license statement for it from its author, so xd-art starts with PICO-8, whose 16
colors are a published spec of the console. More on palette sources in
[credits.md](credits.md).

Fingerprints use FNV-1a instead of `std`'s hasher, because they must be the same on every
run and every platform (they end up in recipes and in the CI speed check).

## 2026-11-12: stage order follows the original

My first plan had all preparation (blur, sharpen, color adjustments, tint) before
sampling. The original does something smarter: only the blur runs on the full size
source, because its job is to remove detail before sampling. Sharpen and the color
adjustments run on the already small image, where they cost almost nothing. xd-art keeps
that order, which is also what makes its results comparable with the original's.

The pipeline caches the current result of every stage plus up to three older ones per
stage (256 MB total, nothing above 64 MB per result). The older ones exist for the
common "flip between two options" comparison. Large intermediates, mostly a blurred full
size photo, are not kept because recomputing them is cheaper than holding several.

## 2026-11-12: buffer pool and cancellation

Stages take their output buffers from a pool owned by the pipeline, and results the
pipeline drops go back to it. The pool keeps at most eight buffers of each kind. The
allocation test in `crates/xd-art-core/tests/alloc.rs` replaces the global allocator
with a counting one (the only `unsafe` outside the engine proper, and test only).

Cancellation is a shared atomic flag that stages check between rows. A stage result is
stored only after the stage returns, so a cancelled run cannot leave a half written
image behind; the previous result stays until a run completes.

## 2026-11-12: opaque alpha is 255 << 7, not 0x7fff

Found while matching Lanczos against the original: my first buffer code turned an
opaque pixel into alpha `0x7fff` in the working format. The original converts every
channel the same way, so opaque is `255 << 7 = 0x7f80`, while pixels outside the image
in its filters are `0x7fff`. The difference only shows near edges after interpolation,
where the two values mix, and it was enough to move alpha by two steps there. Fixed in the
Lanczos commit, since that is where the golden test caught it.

Lanczos weights are also not normalized in the original. A flat area comes out about 1%
darker. xd-art keeps that, because changing it would break every comparison with the
original; see [compat.md](compat.md).

## 2026-11-12: no fast_image_resize in the engine

I measured `fast_image_resize` 6.1 against the ported filters (numbers in
[performance.md](performance.md)). Its bilinear, Catmull-Rom and Lanczos results differ
from the original's by up to 28 levels per channel on more than 75% of channels, because
it convolves over the whole footprint while the original point samples. Accepting that
would break compatibility, which is the point of those modes. Its box filter is within
one level of xd-art's own, but after parallelizing, xd-art's box is in the same range
(203 µs against 134 µs for a 1920x1080 to 160x90 reduction), not worth a dependency.

The crate stays as a dev-dependency of `xd-art-bench`, only to keep that comparison
reproducible.

## 2026-11-12: rayon for rows, no explicit SIMD

`rayon` (optional, `parallel` feature, on by default) runs independent rows on all cores.
Results do not depend on the thread count: every row is computed by the same code, and a
test compares one thread against eight for every sampling mode.

I did not add intrinsics. Writing the channel math on `[f32; 4]` gets vector instructions
from the compiler with no `unsafe`, and keeps the exact `f32` rounding of the scalar code.
So there is no `unsafe` module to run under Miri yet.

## 2026-11-12: error diffusion wavefront on plain threads

The wavefront workers wait for the row above them with a short spin and then
`yield_now`. That is fine on threads of their own but would block rayon's workers,
which other stages expect to be free, so the wavefront uses `std::thread::scope` with
as many threads as rayon has. Pixels are `AtomicU64` with relaxed loads and stores and
the per row progress counters use release and acquire, which is enough because the lag
guarantees no two threads touch the same pixel at once. No `unsafe` needed.

Images below 65,536 pixels skip the wavefront; starting threads costs more there.

## 2026-11-12: a broken commit and a fix commit

The commit that added the export effects (scanlines, CRT, palette cycling) went in with
`export.rs` not compiling: an `as u32` cast without parentheses before `.min()`. My
check script piped its output through `tail`, which hid the failing exit code. The
next commit fixes the file, and the script now keeps the exit code.

The history keeps both commits instead of rewriting the first one. To stay at the
planned number of steps, the tagged release workflow goes into the same commit as the
release documentation instead of a commit of its own.

## 2026-11-12: platform UI font instead of an embedded one

The plan was one embedded open font family with at most two weights. I did not add it:
the only sources I allow myself to download from for this project are crates, the
original's repository and gpui's documentation, and a font is none of those. xd-art uses
the platform's interface font instead (Segoe UI on Windows, the system font on macOS,
Noto Sans on Linux), through gpui's normal font lookup. Numbers in fields ask for
tabular figures (`tnum`), which Segoe UI supports, so values do not shift sideways as
they change. Embedding a font later only means changing `theme::ui_font`.

## 2026-11-12: theme

Every color is in `crates/xd-art-ui/src/theme.rs` (in `xd-art-gui` until the Studio work moved it). There are four dark variants and no
light one. A test checks that text, muted text, the accent and the error color reach
WCAG AA contrast (4.5:1) on every surface of every variant. The interface uses no blur,
no large shadows and no gradients: flat surfaces are cheaper to draw and easier on the
eyes next to pixel art.

The icons are drawn by hand as 16x16 SVGs with a 1.5 pixel stroke and compiled into the
binary; gpui parses one the first time it is shown.

The GUI crate is a library with a thin binary on top, so its parts can have unit tests
and the theme can grow ahead of the views that use it.

## 2026-11-13: retouches and the project files

There is no project file format. The retouch layer and the dither mask are saved as two
PNG files next to the source image (`cat.png.retouch.png`, `cat.png.mask.png`) when the
user clicks "save with image", and opening `cat.png` loads them back. Any image editor
can open or fix them, and nothing is written next to the user's files without asking.

The layer is stored in art pixels, before the export scale, and only drawn when the
art size matches the one it was painted at. Changing the size hides it instead of
dropping it. The eraser gives pixels back to the conversion rather than painting them
transparent. Pencil strokes have their own undo list, used while the pencil or the
eraser is active; mask strokes are settings changes and go through the normal history.
The tools are off for animated GIFs, where a single layer over every frame would be
wrong more often than right.

## 2026-11-13: no GPU path (P16)

I measured a wgpu prototype before writing any GPU code into xd-art (numbers in
`docs/performance.md`, probe in `scripts/gpu-probe`). The resize is slower on the GPU
once the image has to go there and back, because the CPU version is already under a
millisecond. Ordered dithering is about 2 ms faster per 640x480 frame. Against that:

- Setting up the GPU takes 330 ms or more, longer than the whole startup. It would have
  to happen lazily on a background thread, and the first conversions would run on the
  CPU anyway.
- The shader works in `f32` while the engine matches the original's integer math
  pixel for pixel. A shader that gives the same bytes is more work than the 2 ms it
  saves, and a second, slightly different result is worse than a slower identical one.
- wgpu is a large dependency for a feature that would be off by default.

A full conversion in the live preview measured 5 ms on the CPU (see "Live preview" in
`docs/performance.md`), so there is little left to win. If larger outputs ever make
ordered dithering the bottleneck, the probe is the starting point.

## 2026-11-13: resident instance over local TCP (S11)

Resident mode is off unless `--resident` is given or the setting is on. It uses a TCP
port on 127.0.0.1 and a random token written to `resident.txt` next to the config file,
instead of a Unix socket on one system and a named pipe on another: one code path, only
the standard library, and the handoff measured 1.5 ms. Other local users can reach the
port but cannot read the token (the file is under `%APPDATA%` on Windows and mode 0600
elsewhere), and a message with the wrong token gets no answer.

gpui on Windows ends the process when its last window closes, so the resident instance
cannot close its window and wait in the background. Closing the window minimizes it and
drops the image and the caches instead; Ctrl+Q quits. A `resident.txt` left behind by a
crash only costs the next launch a failed connection before it starts its own instance.
The config file is now read before gpui starts, since resident mode has to decide
whether to start gpui at all; it is a read of a few hundred bytes (0.09 ms).

## 2026-11-13: web build (E14)

The browser build is a separate crate with three functions and a page without a
framework or bundler: it has to keep working without anyone maintaining a JavaScript
toolchain. It converts on the main thread; the page waits 60 ms after the last change
before converting, and a 64x64 result from a 1920x1080 photo took 39 ms in Node. A Web
Worker would keep the page responsive for big outputs and is the next step if that
becomes a problem.

Running the module for the first time found a real bug: `Instant::now` panics on
`wasm32-unknown-unknown`. The pipeline now leaves stage times at zero there.

## 2026-11-13: engine crate ready to publish, dependency audit (E11, S9)

`xd-art-core` has the metadata crates.io needs, a README, an example
(`cargo run -p xd-art-core --example convert -- in.png out.png [recipe.json]`) and doc
examples on the main entry points. `cargo publish -p xd-art-core --dry-run` passes:
28 files, 351.7 KiB (96.0 KiB compressed). The package leaves out `tests/`: the golden
files come from the original program and only make sense in the repository. Nothing is
published; whether to publish is the owner's call.

Dependencies of the engine (`cargo tree -p xd-art-core -e normal`, unique crates
including itself):

| features | crates |
|---|---|
| none (`--no-default-features`, the web build) | 21 |
| default (`parallel`, `gif`, `qoi`, `serde`) | 35 |
| all (adds `online-palettes`: ureq with rustls) | 56 |

Every direct dependency is used: `image` (decoding and most encoders), `png` (indexed
PNG, which `image` cannot write), `gif`, `rayon`, `serde_json`, `ureq`. The only
duplicate is `miniz_oxide` 0.8 and 0.9, both pulled in by `png` itself. `image` brings
`moxcms` and `pxfm` for color management whether or not they are needed; they cannot
be turned off in 0.25. Nothing was removed: there was nothing unused to remove.
`cargo-udeps` and `cargo-bloat` are not installed here, so the check was done by
reading the tree and searching the sources for each crate.

Release binaries on Windows: `xd-art.exe` (interface) 9.8 MB, `xd-art-cli.exe` 2.2 MB.
Most of the interface is gpui.

## 2026-11-13: launcher files and `batch --next-to-input` (E15, E16)

The context menu entries need a command that writes the result somewhere sensible
without asking. The Windows registry cannot cut the extension off `%1`, and a desktop
entry cannot either without a shell script, so `batch` learned `--next-to-input`: each
result goes beside its source as `<name>-px.<ext>`. It refuses to run together with
`-o` and does not replace existing files unless `-f` is given. The `.reg` files write
to the current user's part of the registry only, and nothing in the repository
imports or installs them.

The same commit fixes `cargo doc` with warnings denied, which had failed since the
k-means scratch buffer was added: its public doc linked to a private function. The CI
doc job would have caught it on the first push; my local check before each commit did
not build the docs, and now does.

## 2026-11-13: translations without a library (E17)

English and Brazilian Portuguese, in a small crate (`xd-art-text`) shared by the app and
the command line tool. The English text is the key; each language is a sorted table of
pairs searched with a binary search. gettext or Fluent would bring a runtime, files to
ship next to the binary and a build step for two languages and about 250 strings. A
test reads the app's and the tool's sources and fails when a string given to `tr()` or
`mark()` has no Portuguese, so a new string cannot be forgotten.

The language comes from `XD_ART_LANG`, then `LC_ALL`, `LC_MESSAGES` and `LANG`, then on
Windows the user's locale (`GetUserDefaultLocaleName`, the one `unsafe` call in the
project outside the engine, documented at the call). Git Bash and other Unix-like
shells on Windows set `LANG` themselves, so the tool follows the shell there. In the
app, Ctrl+Shift+L switches between the two and the choice is saved in the config flags.

What stays in English is listed in `CONTRIBUTING.md`: mainly names that are also
command line values, engine error messages and machine-readable output.

## 2026-11-13: the 3D lookup table is not used by the pipeline (P9)

`color::Lut` was built and measured (`docs/performance.md`) to speed up the preview.
While writing the algorithm guide I found that nothing calls it: the preview became fast
enough with the exact cache and a cheap metric while dragging, and for pixel art sizes
the table takes longer to build than the whole exact search. The earlier docs said the
preview used it; they now say what is true. The table stays in the engine for callers
that map far more pixels with one palette.

## 2026-11-13: the system's reduce-motion setting (U14)

The app had its own switch for transitions (Ctrl+Shift+M) but did not look at the
system, which the specification asked for where possible. On Windows it now also turns
transitions off when "Show animations in Windows" is off (`SPI_GETCLIENTAREAANIMATION`,
read once at startup). gpui does not expose the equivalent setting on macOS or Linux,
so there only the app's switch applies.

## 2026-11-13: xd-art-ui for what both modes share

Studio needs the same theme, icons and widgets as Convert. Instead of a second copy,
they move into `xd-art-ui`, the one crate besides the app that depends on gpui. The app
re-exports `theme` and `assets` under their old paths, so the Convert code did not
change. The theme gains the Studio tokens (the area around the sprite, the checkerboard,
grid lines, the selection outline and the active layer row), all dark, with a test that
they stay dark and that text on the active row keeps 4.5:1 contrast.

## 2026-11-13: one window, two modes (V1)

The window's root view is now a small shell that owns the Convert view and, from the
first switch on, the Studio view. Both stay alive, so switching back and forth keeps the
open image, the panels and whatever Studio has open. Studio is created on its first
switch, so a start in Convert does no Studio work at all. The switch is a pair of tabs at
the left of each mode's top bar and Ctrl+M (the action bubbles up to the shell from
whichever mode has focus).

Studio stays in the app crate, in `src/studio/`, instead of a crate of its own: it is a
view like the others and shares the window, the config and the actions with Convert. The
parts worth testing without a window live in `xd-art-doc`, `xd-art-paint`, `xd-art-fmt`
and `xd-art-gen` anyway, so a separate crate would only hold gpui code.

Running a debug build for this change found an old bug: with transitions turned off,
the side panels were animated over zero milliseconds. gpui divides by the duration, the
progress became NaN and a debug assertion inside gpui stopped the app at startup. Release
builds skip that assertion, so the panel drew with an undefined opacity for a frame. The
panels are now simply not animated when transitions are off.

## 2026-11-13: undo as transactions of XOR tiles and structure copies (M8)

Every change to a sprite goes through a transaction. Pixels are tracked in 64x64 tiles:
the first write into a tile copies it, and closing the transaction keeps
`after XOR before` for the tiles that really changed. One buffer then works in both
directions, and a 2,000 pixel stroke across a big canvas costs a few tiles, not the
canvas. Everything that is not pixels (layers, frames, cels, tags, slices, palette) is
small, so a structural change keeps a full copy from before and after instead of a
hand-written inverse for each of the forty or so operations; those copies hold image
ids, never pixels.

That only works if an image never changes size or mode under the same id. So growing
a cel, converting the color mode and every whole-canvas operation make new images, and
the old ones live on while the history refers to them. Unreferenced images are dropped
when a transaction closes.

The alternatives were a command per operation with its own undo (forty inverse
functions to get right and keep right) or copy-on-write images shared with the history
(simple, but the first stroke after any structural change would copy the whole image).

## 2026-11-13: a commit with a wrong test

The selection commit went in with one of its tests failing. The code was right; the
test expected a selection one row smaller than the one the operations really produce.
I had fixed the expectation, but rustfmt had already wrapped that line differently, so
my edit did not apply, and my commit command did not stop on the failed test run. The
next commit (canvas operations) carries the corrected test, and commits now only go in
through the script that refuses to commit when anything fails.

## 2026-11-13: miniz_oxide for .xda compression (F1)

`.xda` chunks are zlib compressed with `miniz_oxide` 0.9 directly, not through `flate2`.
Both are already in the lock file (gpui and png pull them), but `xd-art-fmt` does not
depend on gpui, and `flate2` would only add a streaming wrapper the format does not
need: chunks are read whole. `miniz_oxide` also has `decompress_to_vec_zlib_with_limit`,
which is exactly what the reader's memory limit needs: a chunk that inflates past what
is left of the limit stops with an error instead of allocating. It is pure Rust, so the
same code runs everywhere the engine does.

Chunks carry their own CRC-32 (the PNG one, written out in `container.rs`), so a damaged
uncompressed chunk is caught too, not only the compressed ones zlib checks.

## 2026-11-13: fuzzing the Studio readers (Q3)

Two layers. `crates/xd-art-fmt/tests/robust.rs` runs on every `cargo test`: every reader
gets every prefix of a set of good files, files with random bytes flipped, chunks
spliced, random bytes behind a valid header, and plain random bytes, with small limits;
it also round trips random sprites through `.xda`. The `fuzz/` folder has cargo-fuzz
targets for the same readers, outside the workspace because libFuzzer needs a nightly
compiler.

On Windows the targets build with the nightly toolchain (the stable cargo in `PATH`
here is not rustup's, so `RUSTC` has to point at the nightly one) and need the
AddressSanitizer DLL from the Visual Studio build tools in `PATH`. A first run of 60
seconds per target, on the machine in `docs/performance.md`, found nothing:

| target | runs in 60 s |
|---|---|
| `xda` | 2,823,156 |
| `png` | 1,316,207 |
| `gif` | 2,158,127 |
| `palette` | 486,784 |

That is a smoke test, not a guarantee; longer runs are the next step when a reader
changes.

## 2026-11-14: Studio tool keys

Tools get single keys without modifiers, picked for xd-art: mostly a letter of a word
that describes the tool (P pencil, X eraser, F fill, L line, R rectangle, O ellipse,
N polygon, C curve, S select box, W wand, G grab to move, K picker). They are not taken
from any other editor's defaults (see [clean-room.md](clean-room.md)), and the shortcut
editor will let anyone change them. Keys with Ctrl stay the operating system
conventions (Ctrl+Z, Ctrl+S and so on).

## 2026-11-14: how the Studio canvas is drawn with gpui (P1)

Read from gpui 0.2.2's source, not assumed:

- Images go through `RenderImage` (BGRA frames) and `Window::paint_image`. The DirectX
  and Vulkan (Blade) renderers sample every image with linear filtering, hard coded
  (`D3D11_FILTER_MIN_MAG_MIP_LINEAR`, `FilterMode::Linear`), so a sprite scaled by the
  GPU would blur. The canvas never asks the GPU to scale: it builds the picture at the
  screen's device resolution on the CPU, picking each device pixel's sprite pixel by
  nearest neighbour, and has gpui draw it at 1:1.
- A `RenderImage` cannot be changed; gpui's atlas keys it by an id. There is no call to
  update part of one. So the canvas is cut into 256x256 device pixel tiles, each its own
  `RenderImage`. An edit recomposites only its sprite rectangle (`xd_art_paint::dirty`),
  and only the tiles that rectangle touches are rebuilt and sent again; the old ones are
  handed to `Window::drop_image`, otherwise the atlas would keep them. Changing the zoom
  or scrolling rebuilds the visible tiles, which costs the window's size, not the
  sprite's.
- Pointer input: `MouseDownEvent`, `MouseMoveEvent` and `MouseUpEvent` carry the
  position in logical pixels, the button, the modifiers, and for down the click count;
  `ScrollWheelEvent` carries pixel or line deltas. There is no pressure or tilt
  anywhere in the event types, so pressure stays out (as the scope allows). On Windows
  gpui captures the mouse on button down, so a stroke keeps going outside the window.
- Overlays (grid, selection outline, guides, the brush outline) are drawn as gpui
  quads on top of the tiles, so they never cost a tile rebuild.

Nothing is one element per pixel: the canvas is one `canvas` element painting a handful
of images and quads.

The canvas learns its size during layout, after the frame that needed it was built.
`Window::refresh` is ignored while a frame is being drawn, so when the size changes the
canvas asks for one more frame with `Window::request_animation_frame`; that second frame
builds the tiles for the real size.

## 2026-11-14: Studio clipboard (M10, F10)

Copied pixels are kept as RGBA with the place they came from, so they paste into a
sprite of any color mode, and go to the system clipboard as one PNG. A paste prefers
the system clipboard's image unless it is the PNG Studio wrote itself; then the kept
copy is used, which still knows its place. Images from other programs come in at the
top left corner. gpui 0.2.2 reads and writes clipboard images on Windows through the
"PNG" format; only PNG data is accepted, anything else is refused with a notice.
Keys: Ctrl+C, Ctrl+Shift+C (all layers as seen), Ctrl+X, Ctrl+V (new layer),
Ctrl+Shift+V (onto the active layer), Ctrl+Alt+N (new sprite).

## 2026-11-14: rulers and guides (V14)

Guides lie on pixel edges and belong to the open session; they are not written to
.xda files, so the format stays as it is. The top ruler holds the marks of vertical
guides and the left one of horizontal guides: a press on a mark grabs that guide, a
press elsewhere pulls out a new guide running across the ruler, and a guide let go
of over a ruler is removed. Snapping pulls the pointer onto the pixel on its side of
a guide within 6 logical pixels, for every tool. The pixel grid needs no snapping
since tools already work in whole pixels. Ctrl+R shows the rulers, Ctrl+Shift+R
turns snapping off and on.

## 2026-11-14: radial tool wheel (V12)

Holding backslash opens a ring of ten slots around the pointer: pencil, eraser, bucket,
picker, a larger brush, move, rectangle selection, rectangle, line and a smaller brush.
Pointing toward a slot and letting go of the key picks it, and so does a click on it;
each slot owns the tenth of the circle centered on its direction, and within 22
logical pixels of the middle nothing is pointed at, so letting go there picks nothing.
Escape closes it without picking. A click on the middle swaps the two colors. The wheel
does not open while a stroke or drag is in progress. The slots are fixed; making them
configurable waits for a reason.

## 2026-11-15: brush preview cursor (T11, V17)

With a tool that uses the brush, the canvas outlines the pixels one dab would cover
under the pointer, with the same two-color dashes as the selection, so it shows on
light and dark pixels alike. The outline is computed from the brush mask, so custom
brushes show their real shape. The system pointer stays visible on top: hiding it
would leave nothing to aim with when the brush is one pixel at a low zoom. The
canvas redraws only when the pixel under the pointer changes.

## 2026-11-15: layers panel (V6, M3)

Every change in the panel is an operation applied to the session (`layers::apply`),
so the panel's behavior is tested without a window. A dragged layer dropped on a group
goes inside it, at the top; dropped on an image layer it goes right above it. Opacity
moves in steps of 13 (about 5%) with minus and plus; a free value can wait for a
slider that fits a narrow panel. Names are edited in a small one-line field that
takes every key while open (Enter keeps, Escape drops); the same field will serve hex
colors, tags and slices, so there is one text entry in Studio, not one per panel.

## 2026-11-15: context menus and right clicks (V20)

A right click opens a short menu on a layer, a frame number, a cel, a tag and a
palette color, and on the canvas when the tool in hand selects or moves. With a
drawing tool a right click on the canvas keeps drawing with the background color:
taking that away would cost more than a menu gives, and everything in the canvas menu
(copy, cut, paste, select) has a shortcut. A right click on a palette color used to
take it as background; that is now the first line of its menu. Menu lines and
tooltips show the keys as the user set them, read from the same table that binds them.

## 2026-11-15: scaling a sprite without cels (M14)

`scale_sprite` checked the factor only while scaling each image, so a sprite with no
cels accepted Scale2x or EPX by 3 and simply grew. Found by the canvas dialog's test.
The factor is now checked before anything changes, and a test covers the empty sprite.

## 2026-11-15: autosave and recovery (F8, Q8)

Backups go to a `backup` folder next to the config file, never next to the user's
file. Each is written as `.xda` from a copy of the sprite without its undo history
(`Sprite::snapshot`, so a backup does not copy hundreds of megabytes of undo data),
in the background, first as `.part` and then renamed, so a crash during the write
leaves no half file. There is no lock file to tell a crash from a normal quit: saving
or closing a document removes its backup, so whatever is left at the next start is
unsaved work either way, and the welcome screen offers it. A recovered document opens
untitled and changed, so closing it asks and saving asks where. The loop checks every
20 seconds and writes a document again only after the minutes set in the preferences
and only if its history moved. Tested by writing a backup and an unfinished `.part`,
then reading the folder as the next start would; a real crash was not caused.

## 2026-11-15: interaction tests (Q1, Q2)

`studio/interaction_tests.rs` drives the input layer with pointer gestures and runs
the operations of the layers, timeline, cel, tag and canvas panels without a window.
Each drawing gesture must be exactly one undo step that undo reverses to the byte
(the document's file bytes without history, and every frame's picture); Escape in the
middle of a stroke must leave nothing; a property test runs random sequences of up to
23 such actions and checks that undoing everything gives the start back and redoing
everything gives the end. The picker reads the composited view, which the app brings
up to date before each frame; the test does the same before picking.

Not covered by these tests, and seen on screen only where noted in `.progress`-backed
checks during development: that gpui delivers presses, drags, drops and keys to the
right element; drag and drop of layers, frames, cels, swatches and dock edges (posted
input does not start gpui drags); the shortcut editor's key capture; the preview
window; focus mode's edge reveal; context menu placement. Seen rendering on screen with
a sample document: color panel, layers tree, palette panel, timeline with tags, linked
cels, frame, cel, play and onion rows, minimap, status bar, welcome screen.

## 2026-11-15: the generator trait and programs as generators (G5, G9)

Generators take numbers only (each with a range and a default), a size and a seed,
and return an RGBA image. Numbers cover every generator planned (noise, patterns,
gradients, the converter's sliders); choices such as a palette are numbers too
(an index). Keeping the trait this small is what lets a program outside xd-art be a
generator: the arguments are `--width`, `--height`, `--seed` and one `--NAME VALUE`
per parameter, and the answer is raw RGBA on standard output. Raw bytes were chosen
over PNG so a program in any language can answer without an image library, and the
exact length doubles as a check. No network or remote service is part of this, and
no key is ever stored by xd-art; the example program reads no files at all.

## 2026-11-15: converting animations in Studio (G3)

Studio does not convert animation frames itself: `xd_art_core::anim::convert` already
builds one palette from all frames before mapping any (no color flicker), converts
frames in parallel each with its own pipeline, and keeps their order. `xd-art-gen`
feeds it a layer's frames, each drawn on a transparent canvas the size of the sprite,
and writes the results back as one undo step; each converted cel then covers the
canvas. The number of threads comes from the preferences (0 for every core) and runs
in its own rayon pool. A test converts the same frames on one and on four threads and
gets identical frames and palette, and checks that a frame converted alone with the
shared palette equals its slot in the batch.

## 2026-11-16: reference images (M13)

References are not layers: a list of their own in the sprite (`xd_art_doc::reference`),
left out of compositing and export, so they never change a pixel of the result. Each
is linked (a path) or embedded (RGBA pixels kept behind an `Arc`, so undo steps share
them instead of copying). They are saved in an optional `REFS` chunk that older readers
skip. The canvas draws them inside each tile between the backdrop and the sprite, so
they show through clear pixels only; the tile cache keys on the references (image
identity, place, size, opacity) and rebuilds when they change. Linked files are read
in the background the first time they are shown. Moving and scaling use buttons for
now; dragging a reference on the canvas was left out to keep the tools' meaning simple.
Seen on screen with an embedded reference in the sample document.

## 2026-11-17: hand written simple formats, JPEG and WebP through `image`

BMP, TGA, PCX, ICO and QOI are written by hand in `xd-art-fmt/src/formats/` from their
public descriptions: each is a few hundred lines and a crate would bring more than it
saves. JPEG and WebP are not: their decoders are large and full of edge cases. Both use
the `image` crate, the same 0.25 version the engine already depends on, with default
features off and only `jpeg` or `webp` turned on, behind features of the same names in
`xd-art-fmt`. The app enables both; the CLI and the engine do not pull them in.

## 2026-11-17: no reader for Pixly's `.anim` files

Pixly (a mobile pixel art app) saves animations as `.anim`. I looked for a description
of that format and found none: no documentation from Pixly, no entry in the file format
registries, only a forum thread asking where an import of it had gone. The one place
the format is spelled out is another editor's source code, which the clean-room rule
(`docs/clean-room.md`) rules out. Without a public description whose license allows it,
xd-art does not read or write the format.

What to do instead: Pixly exports PNG strips and GIFs, and Studio imports both (a strip
through "import a sheet by grid", a GIF directly as frames).

## 2026-11-17: no reader for the legacy "she" sprite format

An old sprite format known by the extension `.she` comes up in lists of what pixel art
editors open. I found no public description of it: no specification, no registry
entry, only the source code of the editors that read it, which the clean-room rule
keeps out of reach. xd-art does not read it. Anything those editors can open they can
also export as PNG (frames as a strip or a numbered sequence) or GIF, and Studio
imports all of those.

## 2026-11-17: WebP copies are always lossless

The WebP encoder of the `image` crate used for the optional `webp` feature only writes
lossless files. A lossy mode would need a binding to libwebp (C code built into the
program) for a format pixel art rarely wants lossy: smooth gradients are not its
material, and lossy WebP smears hard pixel edges. The copy settings therefore offer
scale for WebP and nothing else, and the docs say so. If a lossy WebP is needed, JPEG
with a quality setting covers the same use for opaque images.

## 2026-11-17: the command line tool reads Studio's formats

`xd-art-cli` now depends on `xd-art-fmt` (a crate of this workspace, no new outside
code) for the `export` command, and forwards its `jpeg` and `webp` features, on by
default like in Studio. The conversion commands are unchanged and still go through
`xd-art-core`.

## 2026-11-18: a nesting limit instead of an explicit stack compositor

Drawing a frame, saving, and listing the layers panel walk the layer tree recursively,
one call per group level. A crafted `.xda` with thousands of nested groups could run
the thread out of stack and crash the program. Rewriting the compositor around an
explicit stack would fix that for drawing only; the other walks would need the same.
Instead, groups nest at most 64 levels (`layer::MAX_DEPTH`): adding a layer deeper, or
moving a group so its contents would go deeper, is refused, and a file that does it is
refused with an error when read. 64 levels is far beyond what drawings use, and the
recursive code stays as simple as it is.

## 2026-11-18: the timeline stays horizontal, without cel thumbnails

A vertical timeline (frames as rows) and small pictures in every cel were considered.
Both mean a second layout for every timeline interaction (marking, dragging cels and
frames, tag bands, the ruler) and, for thumbnails, compositing a picture per cel and
keeping it up to date on every stroke, which costs memory and time in proportion to
layers times frames. The timeline keeps one horizontal layout: only the frame columns
in view are built (a test checks the window at frame 500 of 10,000), rows are built for
every layer, which stays quick for the few hundred layers a sprite has, and cells show a
dot, a ring for linked cels and a filled ring for cels linked to the current one. What a
cel holds is shown on hover instead of as a picture.

## 2026-11-18: selections from pictures that are not masks

A selection saved by Studio is an 8 bit gray PNG: white selected, black not, grays in
between. Any other PNG can be loaded as a selection too, and some rule must turn its
colors into selection values. Three were considered: the alpha alone (a picture with no
transparency would select everything), the red channel (arbitrary), and lightness
times alpha. Studio uses lightness (the gray sprite weights 0.299, 0.587, 0.114) times
alpha: a white shape on black, a white shape on clear, and a mask saved by another
program all select the shape, and a clear pixel is never selected. A picture of
another size is placed at the corner, centered, or stretched (nearest pixel), as the
user picks.

## 2026-11-23: filter previews at full size, and targets without a layer selection

The filter dialog was meant to preview at a reduced size while settings change and at
full size when they stop. The filters turned out fast enough that this is not needed:
the median, the slowest, takes about 5 to 8 ms on a 512 by 512 picture on all threads
(`docs/performance.md`), and every preview runs on a background thread on a copy of
the sprite that shares its pixels (`Sprite::snapshot`), so the interface does not wait
for it. Each change asks for a new preview and drops the task of the last one, and a
result that comes back after a newer one was asked for is thrown away, so the canvas
always shows the latest settings. Older work is not interrupted halfway; it is only
ignored, since the filters have no points to stop at and are short.

Studio has no way to select several layers, so "selected layers" is not offered. The
dialog targets the active layer or every shown and unlocked image layer, the current
frame or every frame, and any of the four channels.

## 2026-11-26: keymap files in JSON, with serde_json in the GUI crate

Studio's shortcuts can be written to a file and read back. The point asked for a small
JSON file; `serde_json` 1.0.145 was already in the tree (`xd-art-core`, `xd-art-gen`
and `xd-art-lua` use it), so the GUI crate now names it too, at the same version, and
no new package comes in. Actions are named by their action names, not their positions,
so a keymap still reads after actions are added; names a version does not know are
skipped and counted, and a value that is not keys refuses the whole file.

## 2026-11-26: what the UI framework leaves out for scale and the GPU

Looked for in gpui 0.2.2, the version xd-art uses:

- The device scale is the system's: `Window::scale_factor` can be read but not set, so
  xd-art cannot make a window larger or smaller than the system draws it.
- Every box in xd-art is sized in fixed logical pixels. A scale for the whole interface
  would mean sizing all of them from one factor; the preferences offer a text size
  instead (100 to 200%), which every text size goes through (`theme::size`).
- There is no choice of renderer and no switch for GPU drawing. gpui draws with
  DirectX on Windows (`platform/windows/directx_renderer.rs`), Metal on macOS, or
  Blade, which uses Vulkan, on Linux (blade-graphics 0.7.1; the `macos-blade` feature
  puts Blade on macOS too, at build time). A machine without a working GPU driver is
  the framework's to handle; xd-art has no fallback of its own to switch to.
- What xd-art can do on its side is keep pixel art sharp on scaled screens: zoom steps
  and fitting land on whole device pixels ("whole screen pixels", on by default).

## 2026-11-26: languages beyond Portuguese, and right to left text

Languages other than English and Portuguese come as plain text files that anyone can
edit without rebuilding (`CONTRIBUTING.md`). `assets/languages/es.txt`, Spanish written
for xd-art, covers 309 of the 1015 strings in use: tools, menus, panels, the common
actions and the preferences. Everything else shows in English until someone fills it
in; `scripts/missing-translations.sh` lists what is left and can write a blank file to
start a new language. French, German, Italian, Japanese, Korean, Russian, Chinese,
Polish, Arabic, Hindi and Indonesian are left to people who write them well: a file
for each would only be guesses here.

Arabic would not lay out right: gpui 0.2.2 sends every run of text to DirectWrite with
a bidi level of 0, left to right (`platform/windows/direct_write.rs`), and has no
direction for a layout, so text and panels would read left to right whatever the
language. A right to left language needs that in the framework first.

## 2026-11-26: no Touch Bar

The Touch Bar was a strip of touch keys on some MacBook Pro models, which Apple no longer
makes. gpui 0.2.2 has no API for it: nothing in its sources mentions `NSTouchBar` or a
touch bar. Driving it would mean xd-art talking to AppKit directly, on one platform,
for hardware on its way out. It is not done. In its place Studio has a quick actions
bar inside the window, on every system: five actions of one's choosing, one click each.

## 2026-11-26: pen pressure, which the framework does not report

gpui 0.2.2 gives a view the pointer's position, its button and the modifier keys
(`MouseDownEvent`, `MouseMoveEvent`, `MouseUpEvent` in `interactive.rs`), and nothing
in its sources reads pen pressure or tilt on any system. A pen therefore draws in
Studio like a mouse. Studio still keeps what pressure needs on its side, so it can be
fed once the framework reports it: a stroke sample with an optional pressure, a
response curve that maps pressure to brush size and opacity, and strokes that keep
each sample's pressure so they redraw the same and stay one undo step
(`xd_art_paint::pressure`). Meanwhile pressure can come from the speed of the stroke,
which works with a mouse: slow is heavy, fast is light. It is off by default.

## 2026-11-27: system fonts drawn one bit deep, without shaping

The text tool and scripts can use the fonts installed on the system. They are listed
with `fontdb` and drawn from their outlines with `ttf-parser`, both already built for
Studio's window toolkit at the same versions (0.23.0 and 0.25.1), so nothing new is
downloaded. The list is read on first use and kept for the session; on the machine
this was written on (Windows 11) it found 153 faces in 13 ms, in a debug build with the
files already in the disk cache. A pixel is drawn when its center falls inside a glyph's
outline (nonzero winding, as fonts are made), which gives crisp letters with no
smoothing to clean up, as pixel art wants. Glyphs are placed one after another by their
advance: there is no kerning, no ligatures and no shaping, so scripts that need shaping
(Arabic, Devanagari and the like) and right to left text do not come out right. Doing
better means a shaping library, which can come later without changing how fonts are
listed or named.

## 2026-11-29: simplex noise of its own

The noise generators need smooth gradient noise in two, three and four dimensions that
gives the same values for the same seed everywhere. I wrote it from the general idea
of simplex noise (skew the grid into simplices, put a hashed gradient at each corner,
fade each corner's share with the distance) instead of reproducing a published
implementation, so its values are xd-art's own and will not match another program's
noise for the same seed. The gradients are small integer vectors made unit length with
`sqrt` rather than angles through `sin` and `cos`, because the square root is rounded
the same on every machine and the trigonometric functions are not guaranteed to be.
The falloff radius is the one that makes every corner's share reach zero at the far
side of the simplex, so the noise has no seams; a larger radius looks a little softer
but needs more corners per point to stay seamless.
