//! The automation server: other programs drive xd-art through JSON-RPC 2.0.
//!
//! It is off unless started, listens on `127.0.0.1` only, and wants the session's key
//! with every request (`Authorization: Bearer <key>`), a random key made when it starts
//! and shown to the user. A request is an HTTP `POST` whose body is one JSON-RPC call;
//! the answer is its JSON-RPC result or error. Every call is reported on [`Server::log`],
//! which Studio shows in its console.
//!
//! The methods ([`METHODS`], also listed by `rpc.discover`) work on one document: open
//! or make it, read about it, run Lua on it, run a command on it, export or save it.
//! What they touch outside the document follows the script permissions the host gives
//! ([`super::Rules::grants`]): without `read`, nothing is opened; without `write`,
//! nothing is written.

use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use xd_art_doc::color::ColorMode;
use xd_art_doc::sprite::Sprite;
use xd_art_fmt::container::Limits;
use xd_art_fmt::formats::kind::{self, Kind};

use super::http;
use super::perm::Need;
use super::{Rules, Start};

/// The document the methods work on.
#[derive(Clone, Debug, Default)]
pub struct Desk {
    /// The document, once opened or made.
    pub sprite: Option<Sprite>,
    /// Its file.
    pub path: Option<PathBuf>,
    /// Where the user is in it.
    pub at: Start,
}

/// What a call did to the desk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Nothing.
    Nothing,
    /// The document changed.
    Edited,
    /// Another document took its place: opened or made.
    Replaced,
}

/// A method's parameter: name, kind, and whether it is required.
pub type Param = (&'static str, &'static str, bool);

/// Every method: its name, what it does, and its parameters.
pub const METHODS: &[(&str, &str, &[Param])] = &[
    (
        "rpc.discover",
        "lists the methods and their parameters",
        &[],
    ),
    (
        "document.new",
        "makes a new document",
        &[
            ("width", "number", true),
            ("height", "number", true),
            ("mode", "text", false),
        ],
    ),
    (
        "document.open",
        "opens a file; needs read",
        &[("path", "text", true)],
    ),
    (
        "document.info",
        "the document's size, mode, frames, layers and file",
        &[],
    ),
    (
        "document.run",
        "runs Lua on the document, as a document script; returns what it printed",
        &[("code", "text", true), ("args", "list of text", false)],
    ),
    (
        "document.command",
        "runs one of Studio's document commands, by its stable name",
        &[("name", "text", true), ("params", "object", false)],
    ),
    (
        "document.export",
        "writes a copy in the format the extension names; needs write",
        &[("path", "text", true), ("scale", "number", false)],
    ),
    (
        "document.save",
        "saves the document to its file, or to path; needs write",
        &[("path", "text", false)],
    ),
];

fn need<'a>(p: &'a Value, k: &str) -> Result<&'a Value, String> {
    p.get(k).ok_or_else(|| format!("missing parameter {k}"))
}

fn text<'a>(p: &'a Value, k: &str) -> Result<&'a str, String> {
    need(p, k)?
        .as_str()
        .ok_or_else(|| format!("{k} must be text"))
}

fn number(p: &Value, k: &str) -> Result<u32, String> {
    need(p, k)?
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| format!("{k} must be a whole number"))
}

/// A JSON value as Lua source.
fn lua_of(v: &Value) -> Result<String, String> {
    Ok(match v {
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => format!("{s:?}"),
        Value::Null => "nil".into(),
        _ => return Err("command parameters are numbers, text or booleans".into()),
    })
}

/// Runs `method` with `params` on `desk`, touching only what `rules` allow.
///
/// # Errors
///
/// An unknown method, a bad parameter, a missing document or permission, or the
/// method's own failure, as a message.
pub fn handle(
    desk: &mut Desk,
    method: &str,
    params: &Value,
    rules: &Rules,
) -> Result<(Value, Change), String> {
    let doc = |d: &Desk| {
        d.sprite
            .clone()
            .ok_or_else(|| "no document yet: document.new or document.open first".to_owned())
    };
    match method {
        "rpc.discover" => {
            let list: Vec<Value> = METHODS
                .iter()
                .map(|(n, about, ps)| {
                    json!({
                        "name": n,
                        "description": about,
                        "params": ps.iter().map(|(p, k, r)| json!({"name": p, "kind": k, "required": r})).collect::<Vec<_>>(),
                    })
                })
                .collect();
            Ok((json!({ "methods": list }), Change::Nothing))
        }
        "document.new" => {
            let (w, h) = (number(params, "width")?, number(params, "height")?);
            let mode = match params.get("mode").and_then(Value::as_str) {
                Some(m) => {
                    ColorMode::from_name(m).ok_or_else(|| format!("no color mode called {m}"))?
                }
                None => ColorMode::Rgba,
            };
            let s = Sprite::new(w, h, mode).map_err(|e| e.to_string())?;
            desk.at = Start {
                layer: s.image_layers().last().copied(),
                ..Start::default()
            };
            desk.sprite = Some(s);
            desk.path = None;
            Ok((json!({ "width": w, "height": h }), Change::Replaced))
        }
        "document.open" => {
            let path = text(params, "path")?;
            let full = rules
                .grants
                .path(Need::Read, path)
                .map_err(|e| e.to_string())?;
            let bytes = std::fs::read(&full).map_err(|e| format!("{path}: {e}"))?;
            let s = kind::open(&bytes, &full, &Limits::default())
                .map_err(|e| format!("{path}: {e}"))?;
            let (w, h) = s.size();
            desk.at = Start {
                layer: s.image_layers().last().copied(),
                ..Start::default()
            };
            desk.sprite = Some(s);
            desk.path = Some(full);
            Ok((json!({ "width": w, "height": h }), Change::Replaced))
        }
        "document.info" => {
            let s = doc(desk)?;
            let (w, h) = s.size();
            let layers: Vec<String> = s
                .image_layers()
                .iter()
                .filter_map(|&l| s.layer(l).map(|x| x.name.clone()))
                .collect();
            Ok((
                json!({
                    "width": w, "height": h, "mode": s.mode().name(),
                    "frames": s.frame_count(), "layers": layers,
                    "path": desk.path.as_ref().map(|p| p.display().to_string()),
                }),
                Change::Nothing,
            ))
        }
        "document.run" | "document.command" => {
            let s = doc(desk)?;
            let (code, args) = if method == "document.run" {
                let args = params
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                (text(params, "code")?.to_owned(), args)
            } else {
                let name = text(params, "name")?;
                let mut pairs = Vec::new();
                if let Some(o) = params.get("params").and_then(Value::as_object) {
                    for (k, v) in o {
                        pairs.push(format!("[{k:?}] = {}", lua_of(v)?));
                    }
                }
                (
                    format!("app.command({name:?}, {{ {} }})", pairs.join(", ")),
                    Vec::new(),
                )
            };
            let mut r = rules.clone();
            r.args = args;
            r.path.clone_from(&desk.path);
            let before = s.history().version();
            let o = super::run(s, desk.at, &code, "automation", &r).map_err(|f| f.message)?;
            let changed = o.sprite.history().version() != before;
            desk.at = o.at;
            desk.sprite = Some(o.sprite);
            if o.path.is_some() {
                desk.path = o.path;
            }
            let change = if changed {
                Change::Edited
            } else {
                Change::Nothing
            };
            Ok((json!({ "log": o.log, "queued": o.queued }), change))
        }
        "document.export" | "document.save" => {
            let s = doc(desk)?;
            let path = match (params.get("path").and_then(Value::as_str), &desk.path) {
                (Some(p), _) => PathBuf::from(p),
                (None, Some(p)) if method == "document.save" => p.clone(),
                _ => return Err("missing parameter path".into()),
            };
            let full = rules
                .grants
                .path(Need::Write, &path.to_string_lossy())
                .map_err(|e| e.to_string())?;
            let k = Kind::of_path(&full)
                .filter(|k| k.caps().supported)
                .ok_or_else(|| {
                    format!(
                        "{}: no format Studio writes has that extension",
                        path.display()
                    )
                })?;
            let mut o = xd_art_fmt::formats::options::Options::default();
            if let Some(scale) = params.get("scale").and_then(Value::as_u64) {
                o.apply(&format!("scale={scale}"))?;
            }
            let bytes = xd_art_fmt::formats::options::document(k, &full, &s, desk.at.frame, &o)
                .map_err(|e| e.to_string())?;
            xd_art_fmt::file::write(&full, &bytes).map_err(|e| e.to_string())?;
            if method == "document.save" {
                desk.path = Some(full.clone());
            }
            Ok((
                json!({ "path": full.display().to_string(), "bytes": bytes.len() }),
                Change::Nothing,
            ))
        }
        other => Err(format!("no method {other}; rpc.discover lists them")),
    }
}

/// What answers the calls: Studio's window, or a document of its own.
pub trait Host: Send + Sync {
    /// Runs one call.
    ///
    /// # Errors
    ///
    /// The call failed, as a message.
    fn call(&self, method: &str, params: &Value) -> Result<Value, String>;
}

/// A host with a document of its own and the permissions `rules` give.
pub struct Headless {
    desk: Mutex<Desk>,
    rules: Rules,
}

impl Headless {
    /// A host with no document yet.
    #[must_use]
    pub fn new(rules: Rules) -> Self {
        Self {
            desk: Mutex::new(Desk::default()),
            rules,
        }
    }
}

impl Host for Headless {
    fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
        let mut d = self
            .desk
            .lock()
            .map_err(|_| "the document is not available".to_owned())?;
        handle(&mut d, method, params, &self.rules).map(|(v, _)| v)
    }
}

/// A random key: 32 hex digits from the system's random source.
///
/// # Errors
///
/// The system gave no random bytes.
pub fn key() -> Result<String, String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| format!("no random source: {e}"))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// A running server.
pub struct Server {
    /// The port it listens on, on 127.0.0.1.
    pub port: u16,
    /// The session's key.
    pub key: String,
    /// One line per call: method, and ok or the error.
    pub log: Receiver<String>,
    stop: Arc<AtomicBool>,
}

impl std::fmt::Debug for Server {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Server")
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

/// The JSON-RPC answer to `body`.
fn answer(host: &dyn Host, body: &[u8], log: &Sender<String>) -> Value {
    let Ok(req) = serde_json::from_slice::<Value>(body) else {
        return json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "the body is not JSON"}});
    };
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let (Some("2.0"), Some(method)) = (
        req.get("jsonrpc").and_then(Value::as_str),
        req.get("method").and_then(Value::as_str),
    ) else {
        return json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32600, "message": "not a JSON-RPC 2.0 call"}});
    };
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
    if !METHODS.iter().any(|(n, _, _)| *n == method) {
        let _ = log.send(format!("{method}: no such method"));
        return json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": format!("no method {method}; rpc.discover lists them")}});
    }
    match host.call(method, &params) {
        Ok(v) => {
            let _ = log.send(format!("{method}: ok"));
            json!({"jsonrpc": "2.0", "id": id, "result": v})
        }
        Err(e) => {
            let _ = log.send(format!("{method}: {e}"));
            json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": e}})
        }
    }
}

impl Server {
    /// Starts listening on `127.0.0.1:port` (0 for any free port), answering with
    /// `host`.
    ///
    /// # Errors
    ///
    /// The port is taken, or there is no random source for the key.
    pub fn start(port: u16, host: Arc<dyn Host>) -> Result<Self, String> {
        let key = key()?;
        let listener = TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, port)))
            .map_err(|e| format!("cannot listen on 127.0.0.1:{port}: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let (ltx, log) = channel();
        let (k, st) = (key.clone(), stop.clone());
        std::thread::Builder::new()
            .name("automation".into())
            .spawn(move || {
                let want = format!("Bearer {k}");
                while !st.load(Ordering::Relaxed) {
                    let (mut stream, from) = match listener.accept() {
                        Ok(x) => x,
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(20));
                            continue;
                        }
                        Err(_) => continue,
                    };
                    if !from.ip().is_loopback() || stream.set_nonblocking(false).is_err() {
                        continue;
                    }
                    let Some(req) = http::read(&mut stream) else {
                        continue;
                    };
                    let json_type = [("content-type".to_owned(), "application/json".to_owned())];
                    if req.method != "POST" {
                        http::write(
                            &mut stream,
                            405,
                            &json_type,
                            b"{\"error\":\"POST a JSON-RPC 2.0 call\"}",
                        );
                        continue;
                    }
                    if req.header("authorization") != Some(want.as_str()) {
                        let _ = ltx.send("a call without the right key was refused".into());
                        http::write(
                            &mut stream,
                            401,
                            &json_type,
                            b"{\"error\":\"the session key is missing or wrong\"}",
                        );
                        continue;
                    }
                    let a = answer(host.as_ref(), &req.body, &ltx);
                    http::write(&mut stream, 200, &json_type, a.to_string().as_bytes());
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            port,
            key,
            log,
            stop,
        })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::super::perm::Grants;
    use super::*;
    use std::io::{Read, Write};

    /// Posts `body` to the server with `key`; the status and the answer.
    fn post(port: u16, key: &str, body: &str) -> (u16, Value) {
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            s,
            "POST / HTTP/1.1\r\nhost: x\r\nauthorization: Bearer {key}\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        let status: u16 = out[9..12].parse().unwrap();
        let json = out.split("\r\n\r\n").nth(1).unwrap_or("null");
        (status, serde_json::from_str(json).unwrap_or(Value::Null))
    }

    fn call(port: u16, key: &str, method: &str, params: Value) -> Value {
        let body =
            json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        post(port, key, &body).1
    }

    #[test]
    fn a_client_makes_draws_and_exports_a_document() {
        let dir = std::env::temp_dir().join(format!("xd-art-rpc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rules = Rules {
            grants: Grants::of(&[Need::Read, Need::Write]),
            ..Rules::default()
        };
        let srv = Server::start(0, Arc::new(Headless::new(rules))).unwrap();
        let (p, k) = (srv.port, srv.key.clone());
        assert_eq!(k.len(), 32);
        let list = call(p, &k, "rpc.discover", json!({}));
        assert!(list["result"]["methods"].as_array().unwrap().len() >= 8);
        assert!(
            call(p, &k, "document.info", json!({}))["error"]["message"]
                .as_str()
                .unwrap()
                .contains("no document")
        );
        assert_eq!(
            call(p, &k, "document.new", json!({"width": 8, "height": 4}))["result"]["width"],
            8
        );
        let r = call(
            p,
            &k,
            "document.run",
            json!({"code": "tools:rect(0, 0, 8, 4, { filled = true, color = color.rgba(255, 0, 0) }) print('drawn')"}),
        );
        assert_eq!(r["result"]["log"][0], "drawn", "{r}");
        let r = call(
            p,
            &k,
            "document.command",
            json!({"name": "ChangeColorMode", "params": {"mode": "gray"}}),
        );
        assert!(r.get("result").is_some(), "{r}");
        assert_eq!(
            call(p, &k, "document.info", json!({}))["result"]["mode"],
            "gray"
        );
        let out = dir.join("out.png");
        let r = call(
            p,
            &k,
            "document.export",
            json!({"path": out.to_string_lossy(), "scale": 2}),
        );
        assert!(r.get("result").is_some(), "{r}");
        let img =
            xd_art_fmt::png::decode(&std::fs::read(&out).unwrap(), &Limits::default()).unwrap();
        assert_eq!((img.image.width(), img.image.height()), (16, 8));
        let r = call(
            p,
            &k,
            "document.open",
            json!({"path": out.to_string_lossy()}),
        );
        assert_eq!(r["result"]["width"], 16, "{r}");
        let lines: Vec<String> = srv.log.try_iter().collect();
        assert!(
            lines.contains(&"document.export: ok".to_owned()),
            "{lines:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The automation client example, run as a script with the network, drives a
    /// headless server: makes a sprite, draws on it and exports it.
    #[cfg(feature = "net")]
    #[test]
    fn the_automation_client_example_drives_a_server() {
        let dir = std::env::temp_dir().join(format!("xd-art-rpc-client-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let server_rules = Rules {
            grants: Grants::of(&[Need::Write]),
            ..Rules::default()
        };
        let srv = Server::start(0, Arc::new(Headless::new(server_rules))).unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let code =
            std::fs::read_to_string(root.join("examples/scripts/automation-client.lua")).unwrap();
        let out = dir.join("client.png").to_string_lossy().replace('\\', "/");
        let rules = Rules {
            grants: Grants::of(&[Need::Fetch]),
            args: vec![srv.port.to_string(), srv.key.clone(), out.clone()],
            ..Rules::default()
        };
        let s = Sprite::new(2, 2, ColorMode::Rgba).unwrap();
        let o =
            super::super::run(s, Start::default(), &code, "automation-client.lua", &rules).unwrap();
        assert_eq!(o.log.last().unwrap(), &format!("drew and exported\t{out}"));
        let img =
            xd_art_fmt::png::decode(&std::fs::read(&out).unwrap(), &Limits::default()).unwrap();
        assert_eq!(img.image.width(), 64);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn calls_without_the_key_or_permission_are_refused() {
        let srv = Server::start(0, Arc::new(Headless::new(Rules::default()))).unwrap();
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "rpc.discover"}).to_string();
        assert_eq!(post(srv.port, "wrong", &body).0, 401);
        let k = srv.key.clone();
        let r = call(srv.port, &k, "document.open", json!({"path": "x.png"}));
        assert!(
            r["error"]["message"]
                .as_str()
                .unwrap()
                .contains("permission"),
            "{r}"
        );
        let r = call(srv.port, &k, "launch.missiles", json!({}));
        assert_eq!(r["error"]["code"], -32601);
        let (_, r) = post(srv.port, &k, "not json");
        assert_eq!(r["error"]["code"], -32700);
        let (_, r) = post(srv.port, &k, "{\"id\": 3}");
        assert_eq!(r["error"]["code"], -32600);
        assert_ne!(super::key().unwrap(), super::key().unwrap());
    }
}
