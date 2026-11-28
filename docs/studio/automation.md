# The automation server

Studio can be driven by other programs on the same computer: a build script that
exports every sprite, a tool that draws for you, a test that checks a document. They
talk to a small server in Studio through JSON-RPC 2.0 over HTTP.

## Turning it on

The server is off unless you turn it on, and it is always off when Studio starts. Turn
it on in the preferences, under Experimental: "automation server". Studio then:

- listens on `127.0.0.1` only, on a free port it picks;
- makes a new random key for the session (32 hex digits from the system's random
  source) and writes the port and key to the script console;
- shows "automation on :PORT" in the status bar while it runs, with a "copy key" button.

Turning the switch off, or closing Studio, stops it; the next start makes a new key.

## Calls

Each call is an HTTP `POST` (any path) whose body is one JSON-RPC 2.0 call, with the key
in the `Authorization` header:

```text
curl -s http://127.0.0.1:PORT/ -H "Authorization: Bearer KEY" \
  -d '{"jsonrpc":"2.0","id":1,"method":"document.info"}'
```

The answer is a JSON-RPC result or error. Errors use the standard codes: `-32700` for a
body that is not JSON, `-32600` for something that is not a JSON-RPC 2.0 call, `-32601`
for an unknown method, and `-32000` for a method that failed, with its message. A
request without the right key gets HTTP 401 and nothing else; anything but `POST` gets
405. One call is one request: batches are not taken.

## Methods

`rpc.discover` lists every method with a description and its parameters (`name`,
`kind`, `required`), so a client can find out what there is.

| Method | Parameters | What it does |
| --- | --- | --- |
| `rpc.discover` | | The methods and their parameters. |
| `document.new` | `width`, `height`, `mode` | A new document, in a new tab. |
| `document.open` | `path` | Opens a file Studio reads, in a new tab. |
| `document.info` | | Size, mode, frame count, layer names and file of the active document. |
| `document.run` | `code`, `args` | Runs Lua on the active document as a document script (`docs/studio/scripting.md`); returns what it printed and the interface commands it asked for. |
| `document.command` | `name`, `params` | Runs one of the document commands (`docs/studio/commands.md`) with its parameters. |
| `document.export` | `path`, `scale` | Writes a copy in the format the extension names. |
| `document.save` | `path` | Saves to the document's file, or to `path`. |

Calls work on the active document. Each runs away from the interface, on a copy; when
it changes the document, the change is one undo step, and it is taken only if the
document did not change while the call ran (otherwise the call fails and says so).

## Security

- Only connections from this computer are answered: the server listens on
  `127.0.0.1`, and anything else is refused.
- Every call needs the session's key. Other programs on the same computer can reach
  the port, so the key is what keeps them out; share it only with the program that
  should drive Studio.
- Calls have the script permissions `read` and `write`, and nothing else: `run`,
  `fetch` and `serve` are refused, so a call cannot start programs or use the network.
  Lua sent with `document.run` is a document script like any other, so it also gets
  only what its own header declares.
- Every call, and every refused one, is written to the script console.
- The key is random but the connection is plain HTTP on the loopback interface; it is
  not encrypted, which on one computer only matters against programs that can already
  watch it.

## Without Studio

The same server runs without a window from code (`xd_art_lua::studio::rpc::Server` with
a `Headless` host), which is how its tests drive it: one opens a document, draws on it
with Lua, changes its color mode, exports it and opens the export again.

## MCP

A layer for the Model Context Protocol was not added: its specification was not
consulted in this work, so the server stays plain JSON-RPC, and `rpc.discover` is what
a client reads to find the methods. A compatible layer can be added on top later
without changing the methods.
