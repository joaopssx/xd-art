# Scripting Studio

Studio runs Lua 5.4, compiled into the program. No Lua state exists until a script is
actually used. The scripting of Convert (the `xd` and `img2pixel` globals for batch
conversions) is described in `docs/scripting.md`; this page is about Studio.

## File formats in Lua

A script can teach Studio a file format. It calls `xd.format` with a table:

```lua
xd.format {
  name = "gray",
  extensions = { "gry" },
  read = function(bytes) ... return image end,
  write = function(image) ... return bytes end,
}
```

- `name` and `extensions` are required. Extensions are matched without the dot and
  without caring about case.
- `read` gets the whole file as a Lua string (strings hold any bytes) and returns an
  image. `write` gets an image and returns the file as a string. A format can have only
  one of the two.
- An image is a table: `width`, `height`, and `pixels`, a string of 4 bytes per pixel
  (red, green, blue, alpha), rows from the top. Studio checks that `pixels` has exactly
  `width * height * 4` bytes and says so when it does not.
- One script can register several formats.

Each read or write runs the script in a fresh Lua state and calls the function, so
nothing leaks from one file to the next. Errors show the script's path and the line.

The code is in `crates/xd-art-lua/src/formats.rs`.
