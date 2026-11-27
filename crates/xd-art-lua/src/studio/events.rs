//! Scripts that react to what happens in Studio.
//!
//! A script with `events` in its header (`-- events: save, frame`) is a listener: it is
//! started once, on a thread of its own, and its top level registers what to do with
//! `app.on(name, fn)`. Each time the event happens, Studio hands the listener a copy of
//! the document as it is then, and `fn(event)` runs with `sprite` bound to that copy; a
//! listener reads the document, saves copies and exports, but what it changes in the
//! copy does not come back. Each call has the script's time limit. A call that fails
//! is switched off (the other handlers stay) and reported; nothing else stops.
//!
//! The events: `startup` (once, when the listener is started, which Studio does only
//! for approved scripts and only after its window is on screen), `open`, `save`,
//! `close`, `frame` (another frame is shown), `layer` (another layer is active) and
//! `selection`. The `event` table has `name`, and `path` (the document's file, when it
//! has one), `frame` and `layer` (an index in `sprite.layers`) where they apply.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use mlua::{Function, Table};
use xd_art_doc::color::ColorMode;
use xd_art_doc::sprite::Sprite;

use super::{Rules, Start, fail, message, prepare};

/// Every event, by name.
pub const NAMES: [&str; 7] = [
    "startup",
    "open",
    "save",
    "close",
    "frame",
    "layer",
    "selection",
];

/// Something that happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// One of [`NAMES`].
    pub name: &'static str,
    /// The document's file, when it has one.
    pub path: Option<PathBuf>,
}

/// What a listener tells its host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// A line it printed.
    Line(String),
    /// A handler for an event failed and was switched off.
    Failed {
        /// The event.
        event: String,
        /// The error, naming the script and the line.
        message: String,
    },
    /// The listener ended: its top level failed, or it was told to stop.
    Ended(Option<String>),
}

enum Message {
    Happened(Event, Box<Sprite>, Start),
    Stop,
}

/// A running listener.
pub struct Listener {
    /// The script's name.
    pub name: String,
    /// The events its header names.
    pub events: BTreeSet<String>,
    /// What it reports, in order.
    pub reports: Receiver<Report>,
    tx: Sender<Message>,
}

impl std::fmt::Debug for Listener {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Listener")
            .field("name", &self.name)
            .field("events", &self.events)
            .finish_non_exhaustive()
    }
}

/// The events the header of `code` names, checked.
///
/// # Errors
///
/// A bad header, or an event name that is not one of [`NAMES`].
pub fn declared(code: &str) -> Result<BTreeSet<String>, String> {
    let h = super::header::Header::parse(code)?;
    let mut out = BTreeSet::new();
    if let Some(list) = h.other.get("events") {
        for e in list
            .split([',', ' '])
            .map(str::trim)
            .filter(|e| !e.is_empty())
        {
            if !NAMES.contains(&e) {
                return Err(format!("{e} is not an event; {}", NAMES.join(", ")));
            }
            out.insert(e.to_owned());
        }
    }
    Ok(out)
}

impl Listener {
    /// Starts `code` as a listener called `name` under `rules`, and sends it `startup`.
    ///
    /// # Errors
    ///
    /// Its header names no events or an unknown one.
    pub fn start(code: String, name: String, rules: Rules) -> Result<Self, String> {
        let events = declared(&code)?;
        if events.is_empty() {
            return Err(format!("{name} names no events in its header"));
        }
        let (tx, rx) = channel();
        let (rtx, reports) = channel();
        let label = name.clone();
        std::thread::Builder::new()
            .name(format!("script {name}"))
            .spawn(move || listen(&code, &label, &rules, &rx, &rtx))
            .map_err(|e| e.to_string())?;
        let l = Self {
            name,
            events,
            reports,
            tx,
        };
        Ok(l)
    }

    /// Tells the listener that `e` happened, with the document as it is now. Events its
    /// header does not name are not sent.
    pub fn send(&self, e: Event, sprite: &Sprite, at: Start) {
        if self.events.contains(e.name) {
            let _ = self
                .tx
                .send(Message::Happened(e, Box::new(sprite.clone()), at));
        }
    }

    /// Stops the listener.
    pub fn stop(&self) {
        let _ = self.tx.send(Message::Stop);
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The listener's thread: sets the script up, runs its top level, then handles events
/// until told to stop.
fn listen(code: &str, name: &str, rules: &Rules, rx: &Receiver<Message>, out: &Sender<Report>) {
    let blank = Sprite::new(1, 1, ColorMode::Rgba).unwrap_or_else(|_| unreachable!("1x1 fits"));
    let p = match prepare(blank, Start::default(), code, name, rules) {
        Ok(p) => p,
        Err(f) => {
            let _ = out.send(Report::Ended(Some(f.message)));
            return;
        }
    };
    let handlers = match p.lua.create_table() {
        Ok(t) => t,
        Err(e) => {
            let _ = out.send(Report::Ended(Some(e.to_string())));
            return;
        }
    };
    let setup = || -> mlua::Result<()> {
        let app: Table = p.lua.globals().get("app")?;
        let h = handlers.clone();
        app.set(
            "on",
            p.lua
                .create_function(move |lua, (event, f): (String, Function)| {
                    if !NAMES.contains(&event.as_str()) {
                        return Err(fail(format!(
                            "{event} is not an event; {}",
                            NAMES.join(", ")
                        )));
                    }
                    let list: Table = match h.get::<Option<Table>>(event.as_str())? {
                        Some(l) => l,
                        None => {
                            let t = lua.create_table()?;
                            h.set(event.as_str(), t.clone())?;
                            t
                        }
                    };
                    list.push(f)
                })?,
        )?;
        p.lua.load(code).set_name(format!("@{name}")).exec()
    };
    let flush = |p: &super::Prepared| {
        let lines = std::mem::take(&mut p.ctx.borrow_mut().log);
        for l in lines {
            let _ = out.send(Report::Line(l));
        }
    };
    if let Err(e) = setup() {
        flush(&p);
        let _ = out.send(Report::Ended(Some(message(&e, name))));
        return;
    }
    flush(&p);
    let call = |e: &Event| {
        let Ok(Some(list)) = handlers.get::<Option<Table>>(e.name) else {
            return;
        };
        let n = list.raw_len();
        for i in 1..=n {
            let Ok(f) = list.raw_get::<Function>(i) else {
                continue;
            };
            // A fresh time limit for every call.
            p.paused.set(p.start.elapsed());
            let arg = event_table(&p, e);
            let r = arg.and_then(|a| f.call::<()>(a));
            flush(&p);
            if let Err(err) = r {
                let _ = list.raw_set(i, mlua::Value::Boolean(false));
                let _ = out.send(Report::Failed {
                    event: e.name.to_owned(),
                    message: message(&err, name),
                });
            }
        }
    };
    call(&Event {
        name: "startup",
        path: None,
    });
    while let Ok(m) = rx.recv() {
        match m {
            Message::Stop => break,
            Message::Happened(e, sprite, at) => {
                {
                    let mut c = p.ctx.borrow_mut();
                    c.sprite = *sprite;
                    c.frame = at.frame;
                    c.layer = at.layer;
                    c.path.clone_from(&e.path);
                }
                call(&e);
            }
        }
    }
    let _ = out.send(Report::Ended(None));
}

/// The `event` table a handler gets.
fn event_table(p: &super::Prepared, e: &Event) -> mlua::Result<Table> {
    let t = p.lua.create_table()?;
    t.set("name", e.name)?;
    if let Some(path) = &e.path {
        t.set("path", path.to_string_lossy().into_owned())?;
    }
    let c = p.ctx.borrow();
    t.set("frame", c.frame + 1)?;
    let order: Vec<_> = {
        let mut v: Vec<_> = c.sprite.tree().into_iter().map(|(id, _)| id).collect();
        v.reverse();
        v
    };
    if let Some(i) = c.layer.and_then(|l| order.iter().position(|&x| x == l)) {
        t.set("layer", i + 1)?;
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn sprite(w: u32) -> Sprite {
        Sprite::new(w, 3, ColorMode::Rgba).unwrap()
    }

    /// The reports until `n` have come or a second has passed.
    fn wait(l: &Listener, n: usize) -> Vec<Report> {
        let mut v = Vec::new();
        while v.len() < n {
            match l.reports.recv_timeout(Duration::from_secs(5)) {
                Ok(r) => v.push(r),
                Err(_) => break,
            }
        }
        v
    }

    const CODE: &str = r"
        -- events: startup, save
        app.on('startup', function(e) print('up', e.name) end)
        app.on('save', function(e) print('saved', sprite.width, e.path, e.frame) end)
        app.on('save', function(e) if sprite.width == 7 then error('seven') end print('second') end)
    ";

    #[test]
    fn handlers_run_on_their_events_with_a_copy_of_the_document() {
        let l = Listener::start(CODE.into(), "auto.lua".into(), Rules::default()).unwrap();
        assert_eq!(wait(&l, 1), [Report::Line("up	startup".into())]);
        let e = Event {
            name: "save",
            path: Some(PathBuf::from("a.xda")),
        };
        l.send(e.clone(), &sprite(5), Start::default());
        assert_eq!(
            wait(&l, 2),
            [
                Report::Line("saved	5	a.xda	1".into()),
                Report::Line("second".into())
            ]
        );
        // Not named in the header: never sent.
        l.send(
            Event {
                name: "frame",
                path: None,
            },
            &sprite(5),
            Start::default(),
        );
        // A failing handler is switched off; the one before it keeps running.
        l.send(e.clone(), &sprite(7), Start::default());
        let r = wait(&l, 2);
        assert_eq!(r[0], Report::Line("saved	7	a.xda	1".into()));
        let Report::Failed { event, message } = &r[1] else {
            panic!("{r:?}")
        };
        assert_eq!(event, "save");
        assert!(
            message.contains("auto.lua:5") && message.contains("seven"),
            "{message}"
        );
        l.send(e, &sprite(7), Start::default());
        assert_eq!(wait(&l, 1), [Report::Line("saved	7	a.xda	1".into())]);
        l.stop();
        assert_eq!(wait(&l, 1), [Report::Ended(None)]);
    }

    #[test]
    fn a_listener_needs_known_events_and_a_working_top_level() {
        assert!(
            Listener::start("print(1)".into(), "x.lua".into(), Rules::default())
                .unwrap_err()
                .contains("names no events")
        );
        assert!(
            Listener::start("-- events: blink".into(), "x.lua".into(), Rules::default())
                .unwrap_err()
                .contains("blink is not an event")
        );
        let l = Listener::start(
            "-- events: save
error('broken')"
                .into(),
            "x.lua".into(),
            Rules::default(),
        )
        .unwrap();
        let Report::Ended(Some(m)) = &wait(&l, 1)[0] else {
            panic!()
        };
        assert!(m.contains("x.lua:2: broken"), "{m}");
        let l = Listener::start(
            "-- events: save
app.on('lunch', print)"
                .into(),
            "x.lua".into(),
            Rules::default(),
        )
        .unwrap();
        let Report::Ended(Some(m)) = &wait(&l, 1)[0] else {
            panic!()
        };
        assert!(m.contains("lunch is not an event"), "{m}");
    }

    #[test]
    fn the_auto_export_example_writes_a_sheet_on_save() {
        use super::super::perm::{Grants, Need};
        let dir = std::env::temp_dir().join(format!("xd-art-auto-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let code = std::fs::read_to_string(root.join("examples/studio/auto-export.lua")).unwrap();
        let rules = Rules {
            grants: Grants::of(&[Need::Write]),
            ..Rules::default()
        };
        let l = Listener::start(code, "auto-export.lua".into(), rules).unwrap();
        let mut s = sprite(4);
        s.add_frame(1);
        let saved = dir.join("walk.xda");
        l.send(
            Event {
                name: "save",
                path: Some(saved.clone()),
            },
            &s,
            Start::default(),
        );
        let r = wait(&l, 1);
        assert!(
            matches!(&r[0], Report::Line(t) if t.starts_with("sheet written:")),
            "{r:?}"
        );
        let png = std::fs::read(dir.join("walk-sheet.png")).unwrap();
        let d = xd_art_fmt::png::decode(&png, &xd_art_fmt::container::Limits::default()).unwrap();
        assert_eq!(
            (d.image.width(), d.image.height()),
            (9, 3),
            "two 4 wide frames and a gap"
        );
        assert!(dir.join("walk-sheet.json").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_call_gets_its_own_time_limit() {
        let code = r"
            -- events: save
            -- limit: 0.3
            app.on('save', function() local t = os.clock() while os.clock() - t < 0.2 do end print('ok') end)
        ";
        let l = Listener::start(code.into(), "slow.lua".into(), Rules::default()).unwrap();
        let e = Event {
            name: "save",
            path: None,
        };
        for _ in 0..3 {
            l.send(e.clone(), &sprite(2), Start::default());
        }
        assert_eq!(
            wait(&l, 3),
            vec![Report::Line("ok".into()); 3],
            "0.6 s in all, 0.2 s a call"
        );
    }
}
