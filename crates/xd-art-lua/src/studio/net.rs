//! The network, for builds with the `net` feature (off by default).
//!
//! - `net.fetch(url, opts)` (needs `fetch`): a GET, or a POST with `opts.method =
//!   "POST"` and `opts.body`, with `opts.headers` (a table). It gives up after
//!   `opts.timeout` seconds (15, at most 60) and refuses an answer larger than
//!   `opts.limit` bytes (4 MiB, at most 64 MiB). Returns a table with `status`, `body`
//!   and `headers`. Only `http` and `https` addresses.
//! - `net.serve(port, handler, opts)` (needs `serve`): answers requests on
//!   `127.0.0.1:port`, never on another address, one at a time. `handler(req)` gets a
//!   table with `method`, `path`, `headers` and `body` and returns the body as a string,
//!   or a table with `status`, `body` and `headers`. It stops after `opts.requests`
//!   requests (1) or `opts.timeout` seconds (30, at most 600), and returns how many it
//!   answered. A stopped script stops it too.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use mlua::{Function, Lua, Table, Value};

use super::perm::Need;
use super::{Control, STOPPED, Shared, fail};

/// The largest request body `serve` reads.
const MAX_REQUEST: usize = 1 << 20;

fn opt<T: mlua::FromLua>(o: Option<&Table>, k: &str) -> mlua::Result<Option<T>> {
    o.map_or(Ok(None), |t| t.get::<Option<T>>(k))
}

/// `net.fetch`.
fn fetch(lua: &Lua, url: &str, o: Option<&Table>) -> mlua::Result<Table> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err(fail(format!("{url}: only http and https addresses")));
    }
    let timeout = opt::<f64>(o, "timeout")?.unwrap_or(15.0).clamp(0.1, 60.0);
    let limit = opt::<u64>(o, "limit")?.unwrap_or(4 << 20).min(64 << 20);
    let method = opt::<String>(o, "method")?.unwrap_or_else(|| "GET".into());
    let headers: Vec<(String, String)> = match opt::<Table>(o, "headers")? {
        Some(t) => t.pairs::<String, String>().collect::<mlua::Result<_>>()?,
        None => Vec::new(),
    };
    let wait = Some(Duration::from_secs_f64(timeout));
    let ua = concat!("xd-art/", env!("CARGO_PKG_VERSION"));
    let answer = match method.to_ascii_uppercase().as_str() {
        "GET" => {
            let mut r = ureq::get(url).header("User-Agent", ua);
            for (k, v) in &headers {
                r = r.header(k, v);
            }
            r.config()
                .timeout_global(wait)
                .http_status_as_error(false)
                .build()
                .call()
        }
        "POST" => {
            let body = opt::<mlua::LuaString>(o, "body")?
                .map(|s| s.as_bytes().to_vec())
                .unwrap_or_default();
            let mut r = ureq::post(url).header("User-Agent", ua);
            for (k, v) in &headers {
                r = r.header(k, v);
            }
            r.config()
                .timeout_global(wait)
                .http_status_as_error(false)
                .build()
                .send(&body[..])
        }
        other => return Err(fail(format!("{other}: GET or POST"))),
    };
    let mut resp = answer.map_err(|e| fail(format!("{url}: {e}")))?;
    let out = lua.create_table()?;
    out.set("status", resp.status().as_u16())?;
    let h = lua.create_table()?;
    for (k, v) in resp.headers() {
        if let Ok(v) = v.to_str() {
            h.set(k.as_str(), v)?;
        }
    }
    out.set("headers", h)?;
    let body = resp
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| fail(format!("{url}: {e}")))?;
    out.set("body", lua.create_string(body)?)?;
    Ok(out)
}

/// A request `serve` read.
struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

/// One request read from `stream`.
fn read_request(stream: &mut std::net::TcpStream) -> Option<Request> {
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut r = BufReader::new(stream);
    let mut line = String::new();
    r.read_line(&mut line).ok()?;
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next()?.to_owned(), parts.next()?.to_owned());
    let mut headers = Vec::new();
    let mut length = 0usize;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h).ok()? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.trim_end().split_once(':') {
            let (k, v) = (k.trim().to_ascii_lowercase(), v.trim().to_owned());
            if k == "content-length" {
                length = v.parse().ok()?;
            }
            headers.push((k, v));
        }
    }
    if length > MAX_REQUEST {
        return None;
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body).ok()?;
    Some(Request {
        method,
        path,
        headers,
        body,
    })
}

/// The reason phrase of `status`, for the status line.
fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "Status",
    }
}

/// `net.serve`.
fn serve(
    lua: &Lua,
    control: &Control,
    port: u16,
    handler: &Function,
    o: Option<&Table>,
) -> mlua::Result<u32> {
    let want = opt::<u32>(o, "requests")?.unwrap_or(1).max(1);
    let timeout =
        Duration::from_secs_f64(opt::<f64>(o, "timeout")?.unwrap_or(30.0).clamp(0.1, 600.0));
    let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
        .map_err(|e| fail(format!("cannot listen on 127.0.0.1:{port}: {e}")))?;
    listener.set_nonblocking(true).map_err(fail)?;
    let start = Instant::now();
    let mut served = 0;
    while served < want && start.elapsed() < timeout {
        if control.cancel.load(Ordering::Relaxed) {
            return Err(mlua::Error::runtime(STOPPED));
        }
        let (mut stream, from) = match listener.accept() {
            Ok(x) => x,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
            Err(e) => return Err(fail(e)),
        };
        if !from.ip().is_loopback() {
            continue;
        }
        stream.set_nonblocking(false).map_err(fail)?;
        let Some(Request {
            method,
            path,
            headers,
            body,
        }) = read_request(&mut stream)
        else {
            continue;
        };
        let req = lua.create_table()?;
        req.set("method", method)?;
        req.set("path", path)?;
        let h = lua.create_table()?;
        for (k, v) in headers {
            h.set(k, v)?;
        }
        req.set("headers", h)?;
        req.set("body", lua.create_string(body)?)?;
        let (status, out, extra) = match handler.call::<Value>(req)? {
            Value::String(s) => (200, s.as_bytes().to_vec(), Vec::new()),
            Value::Table(t) => {
                let status = t.get::<Option<u16>>("status")?.unwrap_or(200);
                let b = t
                    .get::<Option<mlua::LuaString>>("body")?
                    .map(|s| s.as_bytes().to_vec())
                    .unwrap_or_default();
                let extra: Vec<(String, String)> = match t.get::<Option<Table>>("headers")? {
                    Some(h) => h.pairs::<String, String>().collect::<mlua::Result<_>>()?,
                    None => Vec::new(),
                };
                (status, b, extra)
            }
            _ => (204, Vec::new(), Vec::new()),
        };
        let mut head = format!(
            "HTTP/1.1 {status} {}\r\ncontent-length: {}\r\nconnection: close\r\n",
            reason(status),
            out.len()
        );
        for (k, v) in extra {
            if !k.contains(['\r', '\n']) && !v.contains(['\r', '\n']) {
                head.push_str(&format!("{k}: {v}\r\n"));
            }
        }
        head.push_str("\r\n");
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(&out);
        served += 1;
    }
    Ok(served)
}

/// Puts the `net` table in `lua`.
pub fn install(lua: &Lua, ctx: &Shared, control: &Control) -> mlua::Result<()> {
    let t = lua.create_table()?;
    let c = ctx.clone();
    t.set(
        "fetch",
        lua.create_function(move |lua, (url, o): (String, Option<Table>)| {
            c.borrow().grants.check(Need::Fetch)?;
            fetch(lua, &url, o.as_ref())
        })?,
    )?;
    let (c, ctl) = (ctx.clone(), control.clone());
    t.set(
        "serve",
        lua.create_function(move |lua, (port, h, o): (u16, Function, Option<Table>)| {
            c.borrow().grants.check(Need::Serve)?;
            serve(lua, &ctl, port, &h, o.as_ref())
        })?,
    )?;
    lua.globals().set("net", t)
}

#[cfg(test)]
mod tests {
    use super::super::perm::{Grants, Need};
    use super::super::tests::{go, sprite};
    use super::super::{Rules, Start, run};
    use std::io::{Read, Write};

    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn with(needs: &[Need]) -> Rules {
        Rules {
            grants: Grants::of(needs),
            ..Rules::default()
        }
    }

    #[test]
    fn fetch_reads_a_local_answer() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).into_owned();
            s.write_all(b"HTTP/1.1 201 Created\r\ncontent-length: 5\r\nx-kind: test\r\n\r\nhello")
                .unwrap();
            req
        });
        let code = format!(
            r"
            -- permissions: fetch
            local r = net.fetch('http://127.0.0.1:{port}/ping', {{ headers = {{ ['x-from'] = 'lua' }} }})
            assert(r.status == 201 and r.body == 'hello' and r.headers['x-kind'] == 'test')
            "
        );
        run(
            sprite(),
            Start::default(),
            &code,
            "f.lua",
            &with(&[Need::Fetch]),
        )
        .unwrap();
        let req = server.join().unwrap();
        assert!(req.starts_with("GET /ping"), "{req}");
        assert!(req.to_ascii_lowercase().contains("x-from: lua"), "{req}");
    }

    #[test]
    fn serve_answers_on_loopback() {
        let port = free_port();
        let client = std::thread::spawn(move || {
            for _ in 0..200 {
                if let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", port)) {
                    s.write_all(b"POST /draw HTTP/1.1\r\nhost: x\r\ncontent-length: 4\r\n\r\nbody")
                        .unwrap();
                    let mut out = String::new();
                    s.read_to_string(&mut out).unwrap();
                    return out;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            String::new()
        });
        let code = format!(
            r"
            -- permissions: serve
            local n = net.serve({port}, function(req)
              return {{ status = 200, body = req.method .. ' ' .. req.path .. ' ' .. req.body }}
            end, {{ timeout = 10 }})
            print(n)
            "
        );
        let o = run(
            sprite(),
            Start::default(),
            &code,
            "s.lua",
            &with(&[Need::Serve]),
        )
        .unwrap();
        assert_eq!(o.log, ["1"]);
        let answer = client.join().unwrap();
        assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
        assert!(answer.ends_with("POST /draw body"), "{answer}");
    }

    #[test]
    fn without_permission_the_network_is_refused() {
        go("assert(net.fetch == nil and net.serve == nil)").unwrap();
        let f = go("-- permissions: fetch\nnet.fetch('http://127.0.0.1:1/')").unwrap_err();
        assert!(
            f.message.contains("fetch from the network"),
            "{}",
            f.message
        );
        let f = go("-- permissions: serve\nnet.serve(0, function() end)").unwrap_err();
        assert!(
            f.message.contains("answer network requests"),
            "{}",
            f.message
        );
        let f = run(
            sprite(),
            Start::default(),
            "-- permissions: fetch\nnet.fetch('file:///etc/passwd')",
            "f.lua",
            &with(&[Need::Fetch]),
        )
        .unwrap_err();
        assert!(f.message.contains("only http and https"), "{}", f.message);
    }
}
