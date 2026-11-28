# Roadmap

## What exists

- The engine: every option of SLK_img2pixel with matching output (`docs/compat.md`),
  plus edge-preserving sampling, palette extraction with locked colors, region masks
  for dithering, outline, inline and stray pixel cleanup, GIF in and out, size
  suggestions, scanline and CRT export effects, presets and recipe files, sprite sheets,
  editor handoff, block game textures and an optional Lospec palette import.
- The desktop app on Windows (built and run), Linux (type-checked under WSL; the CI
  workflow builds and tests it, but has not run yet; never run on a desktop) and macOS (only in the release workflow, not built yet), with live
  preview, comparison tools, history, retouching, a GIF frame editor,
  English and Portuguese.
- The command line tool with batch mode, JSON output and Lua scripts.
- A browser build of the engine with a small page.
- Benchmarks, a speed check in CI, a comparison with the original program.

## Planned

- **Studio**, a second mode for drawing and animating sprites, with the conversion
  engine as a generator. In progress; [studio/scope.md](studio/scope.md) says what it
  covers and what it leaves out.

- A Web Worker for the web page, so big conversions do not block it.
- An app bundle for macOS, so files can be dropped on the icon.
- A Linux run of the app on a real desktop, and fixes for whatever that finds.
- An `.ico` resource for the Windows executable.
- Faster first frame: about 240 ms of the startup is spent inside gpui before xd-art
  gets control (`docs/performance.md`), and where it goes has not been measured yet.

Scripting, after the first round (`docs/studio/scripting.md`):

- Try every scripting flow in Studio's window by hand: running and stopping a script,
  its dialogs, the permission prompt and manager, listeners, script tools, the Scripts
  menu, the console and the automation server are built and their logic is tested, but
  their panels have not been driven on screen yet.
- Command palette entries and shortcuts for script tools, and binding the `shortcut` a
  script's header gives (shown in the Scripts menu today).
- A dialog for a format script's options when Studio saves (they keep their starting
  values there now; the command line sets them).
- Text in system fonts with kerning and shaping, for right to left text and scripts
  that need it (`docs/decisions.md`).
- The conversion engine's scripts (`xd-art-cli run`) still have Lua's whole standard
  library, as before; giving them the document scripts' sandbox and permissions would
  make the two kinds behave alike.
- A Model Context Protocol layer over the automation server, checked against its
  published specification.

## Left out on purpose

- **Android, iOS and the whole app in a browser.** gpui draws on Windows, macOS and
  Linux desktops only, and Studio is built on it, so there is no interface to take to a
  phone or a web page; the browser build stays the engine with a small page.

- **A GPU path.** Measured and decided against (`docs/decisions.md`): setup costs more
  than it saves, and results would differ slightly from the CPU ones.
- **A light theme.** The interface is built around dark surfaces next to the artwork.
- **Network features beyond Lospec import.** No update checks, no telemetry, no
  accounts. Lospec is off by default and only contacted when asked.
- **A drawing program inside Convert.** The retouch tools there fix a few pixels; real
  editing belongs in Studio, which has its own tools.
- **Assets from games.** Presets name a style; no palettes, textures or sprites from
  games or other programs are included unless their license allows it
  (`docs/credits.md`).
- **A changelog file.** The commit history is the record.
