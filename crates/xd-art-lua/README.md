# xd-art-lua

Lua 5.4, compiled into the program, for two kinds of scripts:

- the conversion engine's (`xd` and `img2pixel`), for the command line tool;
- Studio's documents (`studio`): the sprite and everything in it, drawing through the
  same engine as the tools, commands, dialogs, events, tools of their own, file
  formats, a sandboxed file system, storage, and optionally the network, each behind
  permissions a script declares in its header. It also holds the local automation
  server.

A script never runs on the interface thread, can always be stopped, and has a time
limit. Lua is started only when a script runs. See `docs/scripting.md` and
`docs/studio/scripting.md`.

Features: `net` (off) for `net.fetch` and `net.serve`.

MIT, see [LICENSE](../../LICENSE).

[github/joaopssx](https://github.com/joaopssx)
