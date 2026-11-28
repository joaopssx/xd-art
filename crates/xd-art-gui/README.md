# xd-art-gui

The desktop app, on gpui: Convert, which turns images into pixel art with the
`xd-art-core` engine, and Studio, the pixel art editor built on `xd-art-doc`,
`xd-art-paint`, `xd-art-fmt` and `xd-art-gen`, with Lua scripts through `xd-art-lua`.

Most of what it does is plain functions over its state, tested without a window; the
parts that need one are listed in `docs/gui.md` and `docs/studio/`. Startup is kept
short on purpose: Lua, filters, fonts and scripts only start when something uses them.
See `docs/performance.md` for what was measured.

MIT, see [LICENSE](../../LICENSE).

[github/joaopssx](https://github.com/joaopssx)
