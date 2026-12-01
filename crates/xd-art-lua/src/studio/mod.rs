//! Scripting Studio's documents.
//!
//! A script runs on a document of its own: [`run`] takes a sprite, runs the script with
//! the globals below, and gives the sprite back with the script's changes, which make up
//! one undo step named after the script. Studio runs it away from the interface thread
//! on a copy of the document and takes the result only when the script ends well, so a
//! failing or stopped script leaves the document as it was.
//!
//! - `app`: `app.apiVersion` (the version of this API, see [`API_VERSION`]),
//!   `app.version` (xd-art's), `app.transaction(name, fn)`, `app.yield()` and
//!   `app.critical(fn)`.
//!
//! A script can always be stopped: the caller's [`Control::cancel`] flag is checked
//! every few thousand Lua instructions and at every `app.yield()`, and the time limit
//! the same way. `app.yield()` is also where a long script reports how far it got
//! ([`Control::progress`]), except inside `app.critical(fn)`, a stretch that reports
//! nothing until it ends, for scripts that change a lot at once.
//! - `sprite`: the document, with its layers, cels and frames (`doc` module), its
//!   `palette` and `selection` (`color` module).
//! - `image`, for images a script makes and the pixels of cels (`image` module).
//! - `console.log`, `console.warn`, `console.error` (and `print`): the script's log.
//! - `color`, for making and reading colors, and `tools`, the colors and brush size
//!   drawing uses (`color` module).
//!
//! Layers, frames and the like are numbered from 1, as Lua numbers lists; pixel
//! positions start at 0, as images do. A wrong value is a script error that names the
//! script and the line, never a crash.

mod color;
pub mod commands;
pub mod dialog;
mod doc;
mod draw;
pub mod events;
mod files;
mod fs;
pub mod header;
pub mod http;
mod image;
mod masks;
#[cfg(feature = "net")]
mod net;
mod noise;
pub mod perm;
pub mod rpc;
mod system;
mod timeline;
pub mod tooling;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mlua::{HookTriggers, Lua, LuaOptions, StdLib, VmState};
use xd_art_doc::layer::LayerId;
use xd_art_doc::sprite::Sprite;

/// The version of the scripting API. It grows by one for additions; a change that
/// breaks scripts would only come with a new major version, recorded in the roadmap.
pub const API_VERSION: u32 = 1;

/// The longest a script may run unless told otherwise.
pub const TIME_LIMIT: Duration = Duration::from_secs(30);

/// Where the user is when a script starts, and what it draws with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Start {
    /// The frame shown, from 0.
    pub frame: usize,
    /// The active layer.
    pub layer: Option<LayerId>,
    /// The foreground color.
    pub fg: xd_art_doc::color::Rgba,
    /// The background color.
    pub bg: xd_art_doc::color::Rgba,
    /// The brush size.
    pub brush: u32,
}

impl Default for Start {
    fn default() -> Self {
        Self {
            frame: 0,
            layer: None,
            fg: [0, 0, 0, 255],
            bg: [255, 255, 255, 255],
            brush: 1,
        }
    }
}

/// What a script works on: the sprite and where the user is in it.
#[derive(Debug)]
pub struct Ctx {
    /// The document.
    pub sprite: Sprite,
    /// The frame shown, from 0.
    pub frame: usize,
    /// The active layer.
    pub layer: Option<LayerId>,
    /// The foreground color.
    pub fg: xd_art_doc::color::Rgba,
    /// The background color.
    pub bg: xd_art_doc::color::Rgba,
    /// The brush size.
    pub brush: u32,
    /// What the script printed, line by line.
    pub log: Vec<String>,
    /// What it may touch outside the document.
    pub grants: perm::Grants,
    /// The file the document is saved to, if it has one.
    pub path: Option<std::path::PathBuf>,
    /// Documents the script opened or made, for the caller to show.
    pub opened: Vec<Shared>,
    /// Interface commands the script asked for, by name, for the caller to run.
    pub queued: Vec<String>,
    /// How deep in `app.critical` the script is.
    pub critical: u32,
}

impl Ctx {
    /// A context for `sprite`, the user at `at`.
    #[must_use]
    pub fn new(
        sprite: Sprite,
        at: Start,
        grants: perm::Grants,
        path: Option<std::path::PathBuf>,
    ) -> Self {
        Self {
            sprite,
            frame: at.frame,
            layer: at.layer,
            fg: at.fg,
            bg: at.bg,
            brush: at.brush,
            log: Vec::new(),
            grants,
            path,
            opened: Vec::new(),
            queued: Vec::new(),
            critical: 0,
        }
    }
}

/// How far a running script got, reported at its `app.yield()` calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
    /// How long it has run.
    pub elapsed: Duration,
    /// How many lines it has printed.
    pub lines: usize,
    /// The last of them.
    pub last: Option<String>,
}

/// What reports a script's progress.
pub type Report = Arc<dyn Fn(&Progress) + Send + Sync>;

/// How the caller follows and stops a running script, from another thread.
#[derive(Clone, Default)]
pub struct Control {
    /// Set it to stop the script; it stops within a few thousand instructions.
    pub cancel: Arc<AtomicBool>,
    /// Called at the script's `app.yield()`, at most ten times a second.
    pub progress: Option<Report>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("cancel", &self.cancel.load(Ordering::Relaxed))
            .field("progress", &self.progress.is_some())
            .finish()
    }
}

/// The message of a script stopped through [`Control::cancel`].
pub const STOPPED: &str = "the script was stopped";

/// How a script is run: how long it may take and what it may touch.
#[derive(Clone, Debug)]
pub struct Rules {
    /// The longest it may run.
    pub limit: Duration,
    /// What it may touch outside the document.
    pub grants: perm::Grants,
    /// The file the document is saved to, if it has one.
    pub path: Option<std::path::PathBuf>,
    /// What the script gets as `arg[1]`, `arg[2]` and so on.
    pub args: Vec<String>,
    /// The commands only the interface runs; empty without one.
    pub interface: Vec<commands::Interface>,
    /// How the caller follows and stops it.
    pub control: Control,
    /// What shows its dialogs; without one, dialogs give their defaults.
    pub dialogs: Option<dialog::Dialogs>,
    /// The file its `storage` is kept in; without one it lasts one run.
    pub storage: Option<std::path::PathBuf>,
}

impl Default for Rules {
    /// [`TIME_LIMIT`], no access outside the document and no file.
    fn default() -> Self {
        Self {
            limit: TIME_LIMIT,
            grants: perm::Grants::default(),
            path: None,
            args: Vec::new(),
            interface: Vec::new(),
            control: Control::default(),
            dialogs: None,
            storage: None,
        }
    }
}

/// A document a script opened or made.
#[derive(Debug)]
pub struct Opened {
    /// The document.
    pub sprite: Sprite,
    /// Its file, when it came from one or was saved.
    pub path: Option<std::path::PathBuf>,
}

/// The shared handle every script object holds.
pub type Shared = Rc<RefCell<Ctx>>;

/// A script's result: the sprite with its changes, where the user is left, and what it
/// printed.
#[derive(Debug)]
pub struct Outcome {
    /// The document after the script.
    pub sprite: Sprite,
    /// The frame, layer, colors and brush size when it ended.
    pub at: Start,
    /// What it printed.
    pub log: Vec<String>,
    /// The document's file after the script, which `saveAs` changes.
    pub path: Option<std::path::PathBuf>,
    /// The documents it opened or made, in order.
    pub opened: Vec<Opened>,
    /// The interface commands it asked for, in order, for the caller to run.
    pub queued: Vec<String>,
}

/// A script error with what it printed before it.
#[derive(Debug)]
pub struct Failure {
    /// The message, naming the script and the line.
    pub message: String,
    /// What it printed before failing.
    pub log: Vec<String>,
}

/// Turns any error into a Lua runtime error.
pub(crate) fn fail(e: impl std::fmt::Display) -> mlua::Error {
    mlua::Error::runtime(e.to_string())
}

/// A Lua state that stops with an error once `limit` has passed or `cancel` is set.
/// Time in `paused` (a dialog waiting for the user) does not count.
fn state(
    limit: Duration,
    cancel: Arc<AtomicBool>,
    paused: Rc<std::cell::Cell<Duration>>,
    start: Instant,
) -> Lua {
    // No `io` and no `package`: files only through `fs`, and nothing loaded from disk.
    let libs = StdLib::COROUTINE
        | StdLib::TABLE
        | StdLib::STRING
        | StdLib::UTF8
        | StdLib::MATH
        | StdLib::OS;
    let lua = Lua::new_with(libs, LuaOptions::default()).unwrap_or_else(|_| Lua::new());
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(10_000),
        move |_, debug| {
            if cancel.load(Ordering::Relaxed) {
                Err(mlua::Error::runtime(STOPPED))
            } else if start.elapsed().saturating_sub(paused.get()) > limit {
                // The line it was on, as every other error names one.
                let place = match (debug.source().short_src, debug.current_line()) {
                    (Some(src), Some(line)) => format!("{src}:{line}: "),
                    _ => String::new(),
                };
                let secs = limit.as_secs_f64();
                let secs = if secs < 1.0 {
                    format!("{secs:.1}")
                } else {
                    format!("{secs:.0}")
                };
                Err(mlua::Error::runtime(format!(
                    "{place}the script ran longer than {secs} seconds and was stopped"
                )))
            } else {
                Ok(VmState::Continue)
            }
        },
    )
    .ok();
    lua
}

/// Puts the globals in `lua`.
fn install(lua: &Lua, ctx: &Shared) -> mlua::Result<()> {
    let app = lua.create_table()?;
    app.set("apiVersion", API_VERSION)?;
    app.set("version", env!("CARGO_PKG_VERSION"))?;
    let c = ctx.clone();
    app.set(
        "transaction",
        lua.create_function(move |_, (label, f): (String, mlua::Function)| {
            // The script's own transaction is open the whole time, so a transaction
            // inside it is a savepoint: a copy of the document taken first (images are
            // shared until changed, so it is cheap) and put back if `f` fails. Its
            // changes stay part of the script's single undo step.
            let _ = label;
            let saved = {
                let x = c.borrow();
                (x.sprite.clone(), x.frame, x.layer)
            };
            let r = f.call::<mlua::MultiValue>(());
            if r.is_err() {
                let mut x = c.borrow_mut();
                (x.sprite, x.frame, x.layer) = saved;
            }
            r
        })?,
    )?;
    app.set(
        "fonts",
        lua.create_function(|lua, ()| {
            let out = lua.create_table()?;
            for f in xd_art_paint::fonts::system().list() {
                let t = lua.create_table()?;
                t.set("family", f.family.as_str())?;
                t.set("style", f.style.as_str())?;
                out.push(t)?;
            }
            Ok(out)
        })?,
    )?;
    lua.globals().set("app", app)?;
    let console = lua.create_table()?;
    for (key, level) in [("log", ""), ("warn", "warning: "), ("error", "error: ")] {
        let c = ctx.clone();
        console.set(
            key,
            lua.create_function(move |_, args: mlua::Variadic<mlua::Value>| {
                let line: Vec<String> = args
                    .iter()
                    .map(|v| v.to_string().unwrap_or_else(|_| format!("{v:?}")))
                    .collect();
                c.borrow_mut()
                    .log
                    .push(format!("{level}{}", line.join("	")));
                Ok(())
            })?,
        )?;
    }
    lua.globals().set("console", console)?;
    let c = ctx.clone();
    lua.globals().set(
        "print",
        lua.create_function(move |_, args: mlua::Variadic<mlua::Value>| {
            let line: Vec<String> = args
                .iter()
                .map(|v| v.to_string().unwrap_or_else(|_| format!("{v:?}")))
                .collect();
            c.borrow_mut().log.push(line.join("\t"));
            Ok(())
        })?,
    )?;
    lua.globals().set("sprite", doc::LSprite(ctx.clone()))?;
    lua.globals().set("tools", color::LTools(ctx.clone()))?;
    color::install(lua)?;
    image::install(lua, ctx)?;
    noise::install(lua, ctx)?;
    fs::sandbox(lua)?;
    fs::install(lua, ctx)?;
    files::install(lua, ctx)?;
    Ok(())
}

/// Puts `net` in `lua`, in builds with the network.
#[cfg(feature = "net")]
fn network(lua: &Lua, ctx: &Shared, control: &Control) -> mlua::Result<()> {
    net::install(lua, ctx, control)
}

/// Builds without the network have no `net`.
#[cfg(not(feature = "net"))]
#[allow(clippy::unnecessary_wraps)] // the same shape as the build with the network
fn network(_: &Lua, _: &Shared, _: &Control) -> mlua::Result<()> {
    Ok(())
}

/// Puts `app.yield` and `app.critical` in `lua`.
fn pacing(lua: &Lua, ctx: &Shared, control: &Control) -> mlua::Result<()> {
    let app: mlua::Table = lua.globals().get("app")?;
    let (c, ctl) = (ctx.clone(), control.clone());
    let start = Instant::now();
    let last = std::cell::Cell::new(None::<Instant>);
    app.set(
        "yield",
        lua.create_function(move |_, ()| {
            if ctl.cancel.load(Ordering::Relaxed) {
                return Err(mlua::Error::runtime(STOPPED));
            }
            let x = c.borrow();
            let due = last
                .get()
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(100));
            if let (0, true, Some(report)) = (x.critical, due, &ctl.progress) {
                last.set(Some(Instant::now()));
                report(&Progress {
                    elapsed: start.elapsed(),
                    lines: x.log.len(),
                    last: x.log.last().cloned(),
                });
            }
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    app.set(
        "critical",
        lua.create_function(move |_, f: mlua::Function| {
            c.borrow_mut().critical += 1;
            let r = f.call::<mlua::MultiValue>(());
            c.borrow_mut().critical -= 1;
            r
        })?,
    )?;
    Ok(())
}

/// A Lua state made ready for a script: every global in place, its header read, its
/// clock started.
pub(crate) struct Prepared {
    /// The state.
    pub lua: Lua,
    /// What its objects work on.
    pub ctx: Shared,
    /// Time not counted against the limit; setting it to `start.elapsed()` starts the
    /// clock again.
    pub paused: Rc<std::cell::Cell<Duration>>,
    /// When the clock started.
    pub start: Instant,
}

/// Sets up a state for `code` called `name` on `sprite`, under `rules`.
///
/// # Errors
///
/// A bad header, or a global that could not be put in place.
pub(crate) fn prepare(
    sprite: Sprite,
    at: Start,
    code: &str,
    name: &str,
    rules: &Rules,
) -> Result<Prepared, Failure> {
    let head = header::Header::parse(code).map_err(|e| Failure {
        message: format!("{name}: {e}"),
        log: Vec::new(),
    })?;
    // What it may touch: what the host allows, and never more than it declares.
    let mut grants = rules.grants.clone();
    grants.needs.retain(|n| head.permissions.contains(n));
    let ctx: Shared = Rc::new(RefCell::new(Ctx::new(
        sprite,
        at,
        grants,
        rules.path.clone(),
    )));
    let paused = Rc::new(std::cell::Cell::new(Duration::ZERO));
    let limit = head.limit.unwrap_or(rules.limit);
    let start = Instant::now();
    let lua = state(limit, rules.control.cancel.clone(), paused.clone(), start);
    install(&lua, &ctx)
        .and_then(|()| commands::install(&lua, &ctx, &rules.interface))
        .and_then(|()| pacing(&lua, &ctx, &rules.control))
        .and_then(|()| dialog::install(&lua, &ctx, rules.dialogs.clone(), &rules.control, &paused))
        .and_then(|()| network(&lua, &ctx, &rules.control))
        .and_then(|()| system::install(&lua, &ctx, rules.storage.clone(), &rules.control))
        .and_then(|()| header::hide(&lua, &head.permissions))
        .and_then(|()| {
            let a = lua.create_table()?;
            a.raw_set(0, name)?;
            for (i, v) in rules.args.iter().enumerate() {
                a.raw_set(i + 1, v.as_str())?;
            }
            lua.globals().set("arg", a)
        })
        .map_err(|e| Failure {
            message: message(&e, name),
            log: Vec::new(),
        })?;
    Ok(Prepared {
        lua,
        ctx,
        paused,
        start,
    })
}

/// An interactive session: one Lua state kept between lines, as a shell needs.
pub struct Repl {
    p: Prepared,
}

impl Repl {
    /// A session on `sprite` under `rules`; the permissions it may use are those
    /// `rules` grants, as if its header declared them.
    ///
    /// # Errors
    ///
    /// The state could not be set up.
    pub fn new(sprite: Sprite, at: Start, rules: &Rules) -> Result<Self, Failure> {
        let declared: Vec<&str> = rules.grants.needs.iter().map(|n| n.name()).collect();
        let header = format!("-- permissions: {}", declared.join(", "));
        let p = prepare(sprite, at, &header, "shell", rules)?;
        Ok(Self { p })
    }

    /// Runs one line: an expression shows its values, anything else just runs. Gives
    /// what it printed and the values, line by line.
    ///
    /// # Errors
    ///
    /// The line failed; the message names it.
    pub fn eval(&mut self, line: &str) -> Result<Vec<String>, String> {
        // A fresh time limit for every line.
        self.p.paused.set(self.p.start.elapsed());
        let lua = &self.p.lua;
        let as_value = lua
            .load(format!("return {line}"))
            .set_name("=shell")
            .into_function();
        let r = match as_value {
            Ok(f) => f.call::<mlua::MultiValue>(()),
            Err(_) => lua.load(line).set_name("=shell").eval::<mlua::MultiValue>(),
        };
        let mut out = std::mem::take(&mut self.p.ctx.borrow_mut().log);
        match r {
            Ok(values) => {
                let shown: Vec<String> = values
                    .iter()
                    .map(|v| v.to_string().unwrap_or_else(|_| format!("{v:?}")))
                    .collect();
                if !shown.is_empty() {
                    out.push(shown.join("	"));
                }
                Ok(out)
            }
            Err(e) => Err(message(&e, "shell")),
        }
    }

    /// The document as the session left it.
    #[must_use]
    pub fn sprite(&self) -> Sprite {
        self.p.ctx.borrow().sprite.clone()
    }

    /// Runs `line` on `sprite`, `at` being where the user is, and gives the sprite back:
    /// what the line changed is one undo step called "console", and nothing changes when
    /// it fails. The session's variables stay from line to line.
    ///
    /// # Errors
    ///
    /// As [`Repl::eval`]; the sprite comes back either way.
    pub fn eval_on(
        &mut self,
        sprite: Sprite,
        at: Start,
        line: &str,
    ) -> (Result<Vec<String>, String>, Sprite) {
        {
            let mut c = self.p.ctx.borrow_mut();
            c.sprite = sprite;
            c.frame = at.frame;
            c.layer = at.layer;
            c.sprite.begin("console");
        }
        let r = self.eval(line);
        let mut c = self.p.ctx.borrow_mut();
        if r.is_ok() {
            c.sprite.commit();
        } else {
            c.sprite.rollback();
        }
        let blank = Sprite::new(1, 1, xd_art_doc::color::ColorMode::Rgba)
            .unwrap_or_else(|_| unreachable!("1x1 fits"));
        (r, std::mem::replace(&mut c.sprite, blank))
    }
}

/// Runs `code` on `sprite`, `at` being where the user is. The script's
/// changes are one undo step called "script: `name`". `name` also names the script in
/// error messages, with the line.
///
/// # Errors
///
/// The script failed or ran past the time limit in `rules`; the document is left out,
/// since a caller keeps its own.
pub fn run(
    sprite: Sprite,
    at: Start,
    code: &str,
    name: &str,
    rules: &Rules,
) -> Result<Outcome, Failure> {
    let p = prepare(sprite, at, code, name, rules)?;
    let Prepared { lua, ctx, .. } = p;
    // `app.on` is a listener's; run once, a script is told so.
    let on = lua.create_function(|_, ()| -> mlua::Result<()> {
        Err(fail(
            "app.on works in scripts that name events in their header; Studio starts them as listeners",
        ))
    });
    if let (Ok(app), Ok(on)) = (lua.globals().get::<mlua::Table>("app"), on) {
        let _ = app.set("on", on);
    }
    let label = format!("script: {name}");
    ctx.borrow_mut().sprite.begin(&label);
    let done = lua.load(code).set_name(format!("@{name}")).exec();
    drop(lua);
    let Ok(cell) = Rc::try_unwrap(ctx) else {
        return Err(Failure {
            message: "the script kept a reference to the document".into(),
            log: Vec::new(),
        });
    };
    let mut c = cell.into_inner();
    match done {
        Ok(()) => {
            c.sprite.commit();
            let mut opened = Vec::new();
            for o in std::mem::take(&mut c.opened) {
                let Ok(cell) = Rc::try_unwrap(o) else {
                    continue;
                };
                let mut o = cell.into_inner();
                o.sprite.commit();
                o.sprite.clear_history();
                opened.push(Opened {
                    sprite: o.sprite,
                    path: o.path,
                });
            }
            Ok(Outcome {
                path: c.path,
                queued: c.queued,
                opened,
                at: Start {
                    frame: c.frame,
                    layer: c.layer,
                    fg: c.fg,
                    bg: c.bg,
                    brush: c.brush,
                },
                sprite: c.sprite,
                log: c.log,
            })
        }
        Err(e) => {
            c.sprite.rollback();
            Err(Failure {
                message: message(&e, name),
                log: c.log,
            })
        }
    }
}

/// The error as a person reads it: the message with the script's place, and for an
/// error raised inside an API call, the line of script `name` that made the call.
pub(crate) fn message(e: &mlua::Error, name: &str) -> String {
    match e {
        mlua::Error::CallbackError { traceback, cause } => {
            let mine = format!("{name}:");
            let place = traceback
                .lines()
                .map(str::trim)
                .find(|l| l.starts_with(&mine))
                .and_then(|l| l.split_once(": in ").map(|(p, _)| p.to_owned()))
                .unwrap_or_default();
            let inner = message(cause, name);
            if place.is_empty() || inner.starts_with(&mine) {
                inner
            } else {
                format!("{place}: {inner}")
            }
        }
        mlua::Error::RuntimeError(m) => m.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    /// A 4 by 3 RGBA sprite with two layers and two frames.
    pub fn sprite() -> Sprite {
        let mut s = Sprite::new(4, 3, ColorMode::Rgba).unwrap();
        let base = s.image_layers()[0];
        s.ensure_cel(base, 0, xd_art_doc::image::Rect::new(0, 0, 4, 3))
            .unwrap();
        s.add_layer("top", None, 1).unwrap();
        s.add_frame(1);
        s.clear_history();
        s
    }

    pub fn go(code: &str) -> Result<Outcome, Failure> {
        let s = sprite();
        let top = s.image_layers().last().copied();
        let at = Start {
            layer: top,
            ..Start::default()
        };
        run(s, at, code, "test.lua", &Rules::default())
    }

    #[test]
    fn a_script_sees_the_app_and_is_one_undo_step() {
        let o = go("print(app.apiVersion, sprite.width) sprite.layers[1].name = 'base' sprite.layers[2].name = 'ink'").unwrap();
        assert_eq!(o.log, ["1\t4"]);
        assert_eq!(
            o.sprite.history().done().collect::<Vec<_>>(),
            ["script: test.lua"]
        );
    }

    #[test]
    fn errors_name_the_script_and_line_and_change_nothing() {
        let f = go("\n\nsprite.layers[9].name = 'x'").unwrap_err();
        assert!(f.message.contains("test.lua:3"), "{}", f.message);
        let f = go("local x = nil\nx.y = 1").unwrap_err();
        assert!(f.message.contains("test.lua:2"), "{}", f.message);
    }

    /// Every script in `examples/studio` runs on the test sprite without an error.
    #[test]
    fn every_studio_example_runs() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/studio");
        let mut n = 0;
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "lua") {
                let code = std::fs::read_to_string(&p).unwrap();
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                if header::Header::parse(&code).is_ok_and(|h| h.other.contains_key("tools")) {
                    // A tool script: it must register its tools.
                    let t = tooling::ToolScript::start(code, name.clone(), Rules::default());
                    assert!(t.is_ok_and(|t| !t.tools.is_empty()), "{name}");
                    n += 1;
                    continue;
                }
                if events::declared(&code).is_ok_and(|e| !e.is_empty()) {
                    // A listener: started as one, its top level must run clean.
                    let l = events::Listener::start(code, name.clone(), Rules::default()).unwrap();
                    l.stop();
                    let r = l.reports.recv_timeout(Duration::from_secs(5)).unwrap();
                    assert_eq!(r, events::Report::Ended(None), "{name}");
                    n += 1;
                    continue;
                }
                if let Err(f) = run(sprite(), Start::default(), &code, &name, &Rules::default()) {
                    panic!("{name}: {}", f.message);
                }
                n += 1;
            }
        }
        assert!(n > 0);
    }

    /// Every example the reference names exists.
    #[test]
    fn the_reference_names_real_examples() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let doc = std::fs::read_to_string(root.join("docs/studio/scripting.md")).unwrap();
        for part in doc.split("examples/studio/").skip(1) {
            let name: String = part
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == '.')
                .collect();
            let name = name.trim_end_matches('.');
            if name.is_empty() {
                continue;
            }
            assert!(root.join("examples/studio").join(name).is_file(), "{name}");
        }
    }

    #[test]
    fn the_batch_resize_example_resizes_every_png() {
        use xd_art_doc::image::Image;
        let dir = std::env::temp_dir().join(format!("xd-art-batch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut args = Vec::new();
        for (name, w) in [("a.png", 8), ("b.png", 50)] {
            let mut img = Image::new(w, 10, ColorMode::Rgba).unwrap();
            img.fill(0xff00_ff00);
            let p = dir.join(name);
            std::fs::write(&p, xd_art_fmt::png::encode(&img, 1).unwrap()).unwrap();
            args.push(p.to_string_lossy().into_owned());
        }
        args.push(dir.join("notes.txt").to_string_lossy().into_owned());
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let code = std::fs::read_to_string(root.join("examples/studio/batch-resize.lua")).unwrap();
        let rules = Rules {
            grants: perm::Grants::of(&[perm::Need::Read, perm::Need::Write]),
            args,
            ..Rules::default()
        };
        let o = run(
            sprite(),
            Start::default(),
            &code,
            "batch-resize.lua",
            &rules,
        )
        .unwrap();
        assert_eq!(o.log.last().map(String::as_str), Some("2	files resized"));
        assert!(o.log.iter().any(|l| l.starts_with("warning: skipped")));
        for name in ["a-32.png", "b-32.png"] {
            let bytes = std::fs::read(dir.join(name)).unwrap();
            let d =
                xd_art_fmt::png::decode(&bytes, &xd_art_fmt::container::Limits::default()).unwrap();
            assert_eq!((d.image.width(), d.image.height()), (32, 32), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_drop_shadow_example_puts_a_dark_copy_below() {
        let mut s = sprite();
        let top = s.image_layers()[1];
        let mut img = xd_art_doc::image::Image::new(2, 1, ColorMode::Rgba).unwrap();
        img.fill(xd_art_doc::color::pack([255, 255, 0, 255]));
        s.put_cel(top, 0, img, (0, 0), 255).unwrap();
        s.clear_history();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let code = std::fs::read_to_string(root.join("examples/studio/drop-shadow.lua")).unwrap();
        let at = Start {
            layer: Some(top),
            ..Start::default()
        };
        let o = run(s, at, &code, "drop-shadow.lua", &Rules::default()).unwrap();
        let s = o.sprite;
        let layers = s.image_layers();
        assert_eq!(layers.len(), 3);
        assert_eq!(layers[2], top, "the original stays on top");
        let shadow = layers[1];
        assert_eq!(s.layer(shadow).unwrap().name, "top shadow");
        let cel = s.cel(shadow, 0).unwrap();
        assert_eq!((cel.x, cel.y), (2, 2));
        let px = s.cel_image(shadow, 0).unwrap().at(0, 0);
        assert_eq!(xd_art_doc::color::unpack(px), [0x1a, 0x10, 0x20, 127]);
        assert_eq!(s.history().done().count(), 1);
    }

    /// Runs the spaceship example with `seed` on a 24 by 24 sprite and gives the new
    /// layer's pixels, row by row.
    fn ship(seed: &str) -> Vec<Vec<u32>> {
        let s = Sprite::new(24, 24, ColorMode::Rgba).unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let code = std::fs::read_to_string(root.join("examples/scripts/spaceship.lua")).unwrap();
        let rules = Rules {
            args: vec![seed.to_owned()],
            ..Rules::default()
        };
        let o = run(s, Start::default(), &code, "spaceship.lua", &rules).unwrap();
        let l = *o.sprite.image_layers().last().unwrap();
        let (c, img) = (
            o.sprite.cel(l, 0).unwrap(),
            o.sprite.cel_image(l, 0).unwrap(),
        );
        (0..24)
            .map(|y| {
                (0..24)
                    .map(|x| img.get(x - c.x, y - c.y).unwrap_or(0))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn the_spaceship_example_is_seeded_and_mirrored() {
        let a = ship("7");
        assert_eq!(a, ship("7"), "the same seed draws the same ship");
        assert_ne!(a, ship("8"), "another seed draws another ship");
        for row in &a {
            let mut back = row.clone();
            back.reverse();
            assert_eq!(*row, back, "mirrored left to right");
        }
        assert!(a.iter().flatten().filter(|&&v| v != 0).count() > 40);
    }

    #[test]
    fn the_shell_keeps_its_state_between_lines() {
        let mut r = Repl::new(sprite(), Start::default(), &Rules::default()).unwrap();
        assert_eq!(r.eval("x = 20").unwrap(), Vec::<String>::new());
        assert_eq!(r.eval("x + 1").unwrap(), ["21"]);
        assert_eq!(
            r.eval("print('hi') return sprite.width, 2").unwrap(),
            ["hi", "4	2"]
        );
        let e = r.eval("nope()").unwrap_err();
        assert!(e.contains("shell:1"), "{e}");
        assert!(
            r.eval("fs.read").unwrap() == ["nil"],
            "nothing granted, nothing there"
        );
        r.eval("sprite.layers[1].name = 'kept'").unwrap();
        let s = r.sprite();
        assert_eq!(s.layer(s.image_layers()[0]).unwrap().name, "kept");
    }

    #[test]
    fn console_lines_change_the_document_one_step_each() {
        let mut r = Repl::new(sprite(), Start::default(), &Rules::default()).unwrap();
        let (out, s) = r.eval_on(sprite(), Start::default(), "sprite.layers[1].name = 'one'");
        assert!(out.is_ok());
        assert_eq!(s.history().done().collect::<Vec<_>>(), ["console"]);
        let (out, s) = r.eval_on(
            s,
            Start::default(),
            "sprite.layers[1].name = 'two' error('no')",
        );
        assert!(out.is_err());
        assert_eq!(
            s.layer(s.image_layers()[0]).unwrap().name,
            "one",
            "a failed line changes nothing"
        );
        r.eval("kept = 5").unwrap();
        let (out, _) = r.eval_on(s, Start::default(), "kept * 2");
        assert_eq!(out.unwrap(), ["10"]);
    }

    #[test]
    fn a_listener_run_once_is_told_how_it_runs() {
        let f = go("app.on('save', print)").unwrap_err();
        assert!(
            f.message.contains("name events in their header"),
            "{}",
            f.message
        );
    }

    #[test]
    fn a_failing_transaction_is_put_back_whole() {
        let o = go(r"
            sprite.layers[1].name = 'kept'
            local ok, err = pcall(app.transaction, 'half done', function()
              sprite.layers[2].name = 'lost'
              sprite:newFrame()
              tools:rect(0, 0, 4, 3, { filled = true })
              error('stop here')
            end)
            assert(not ok and tostring(err):find('stop here'))
            assert(sprite.layers[2].name == 'top' and #sprite.frames == 2)
            app.transaction('kept too', function() sprite.layers[2].name = 'ink' end)
        ")
        .unwrap();
        let s = &o.sprite;
        let names: Vec<&str> = s
            .image_layers()
            .iter()
            .map(|&l| s.layer(l).unwrap().name.as_str())
            .collect();
        assert_eq!(names, ["kept", "ink"]);
        assert_eq!(s.frame_count(), 2);
        let top = s.image_layers()[1];
        assert!(s.cel(top, 0).is_none(), "the rectangle was put back");
        assert_eq!(s.history().done().count(), 1);
    }

    /// A failing script hands no document back at all, so the caller keeps its own,
    /// untouched; the error names the line.
    #[test]
    fn a_failing_script_gives_no_document_back() {
        let s = sprite();
        let code =
            "sprite.layers[1].name = 'x' sprite:newFrame() tools:line(0, 0, 3, 2) error('no')";
        let f = run(s, Start::default(), code, "t.lua", &Rules::default()).unwrap_err();
        assert!(f.message.contains("t.lua:1: no"), "{}", f.message);
    }

    #[test]
    fn yield_reports_progress_except_in_a_critical_section() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let s2 = seen.clone();
        let rules = Rules {
            control: Control {
                progress: Some(Arc::new(move |p: &Progress| {
                    s2.lock().unwrap().push(p.last.clone());
                })),
                ..Control::default()
            },
            ..Rules::default()
        };
        let code = r"
            print('first')
            app.yield()
            app.critical(function()
              print('inside')
              app.yield()
            end)
            print('after')
        ";
        run(sprite(), Start::default(), code, "p.lua", &rules).unwrap();
        assert_eq!(*seen.lock().unwrap(), [Some("first".to_owned())]);
    }

    #[test]
    fn a_set_cancel_flag_stops_at_the_next_yield() {
        let rules = Rules::default();
        rules.control.cancel.store(true, Ordering::Relaxed);
        let f = run(
            sprite(),
            Start::default(),
            "app.yield() print('no')",
            "c.lua",
            &rules,
        )
        .unwrap_err();
        assert!(f.message.contains(STOPPED), "{}", f.message);
        assert!(f.log.is_empty());
    }

    #[test]
    fn a_script_in_a_loop_is_stopped() {
        let s = sprite();
        let t = Instant::now();
        let f = run(
            s,
            Start::default(),
            "while true do end",
            "loop.lua",
            &Rules {
                limit: Duration::from_millis(200),
                ..Rules::default()
            },
        )
        .unwrap_err();
        assert!(f.message.contains("stopped"), "{}", f.message);
        assert!(t.elapsed() < Duration::from_secs(5));
    }
}
