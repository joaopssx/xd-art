//! Running a document script in Studio.
//!
//! The script runs on the background executor on a copy of the active document, so the
//! interface keeps drawing and answering while it works. The status bar shows its name,
//! how long it has run and the last line it printed (updated at its `app.yield()`
//! calls), with a button that stops it. When it ends well its result becomes the
//! document, as one undo step; documents it opened or made become new tabs, and the
//! interface commands it asked for run then. If the document was changed while the
//! script ran, the result is dropped rather than undo the user's work.
//!
//! A script that declares permissions in its header is asked about first: a panel
//! shows its name, what it asks for and how it begins, with "allow once", "allow
//! always" and "deny". "Allow always" is kept by script file and by a fingerprint of
//! its text (`xd_art_lua::studio::perm::Store`, in `script-permissions.json` next to the
//! config), so a script whose text changes is asked about again.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{AnyElement, Context, PathPromptOptions, Window, div, prelude::*, px};
use xd_art_lua::studio::events::{self, Event, Listener, Report};
use xd_art_lua::studio::header::Header;
use xd_art_lua::studio::perm::{Grants, Store, Verdict};
use xd_art_lua::studio::{self as lua, Control, Progress, Rules, Start};
use xd_art_text::{fill, tr};
use xd_art_ui::theme::Palette;

use super::Studio;
use super::keys;
use super::session::Session;

/// A script that is running.
#[derive(Debug)]
pub struct Running {
    /// Its file name.
    pub name: String,
    /// Set to stop it.
    pub cancel: Arc<AtomicBool>,
    /// When it started.
    pub started: Instant,
    /// What it last reported.
    pub progress: Arc<Mutex<Option<Progress>>>,
    /// Where its dialogs arrive.
    pub dialogs: Option<std::sync::mpsc::Receiver<super::scriptdlg::Pending>>,
    /// Its text, to show the line an error names.
    pub code: String,
}

/// What the active document showed, to tell which events happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    docs: usize,
    active: usize,
    path: Option<PathBuf>,
    frame: usize,
    layer: Option<xd_art_doc::layer::LayerId>,
    selection: u64,
    dirty: bool,
}

/// The events between `a` and `b`, the same document's state a render apart.
#[must_use]
pub fn changes(a: &Seen, b: &Seen) -> Vec<&'static str> {
    let mut v = Vec::new();
    if b.docs > a.docs {
        v.push("open");
    }
    if b.docs < a.docs {
        v.push("close");
    }
    if a.active == b.active && a.docs == b.docs {
        if a.frame != b.frame {
            v.push("frame");
        }
        if a.layer != b.layer {
            v.push("layer");
        }
        if a.selection != b.selection {
            v.push("selection");
        }
        if a.dirty && !b.dirty && b.path.is_some() {
            v.push("save");
        }
    }
    v
}

/// A script waiting for the user to allow what it asks for.
#[derive(Debug)]
pub struct Prompt {
    /// Its file.
    pub path: PathBuf,
    /// Its text, as read.
    pub code: String,
    /// What its header says.
    pub header: Header,
    /// Whether it was allowed before and changed since.
    pub changed: bool,
    /// Whether it runs once answered; installing a script only asks.
    pub run: bool,
}

/// What the user answered a prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// For this run only.
    Once,
    /// For this run and later ones, while the script stays the same.
    Always,
    /// Nothing it asked for.
    Deny,
}

/// The file the lasting permissions are kept in.
#[must_use]
pub fn store_file() -> Option<PathBuf> {
    crate::config::path().and_then(|p| p.parent().map(|d| d.join("script-permissions.json")))
}

/// The lasting permissions, read when a script asks for some.
#[must_use]
pub fn load_store() -> Store {
    store_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|t| Store::parse(&t))
        .unwrap_or_default()
}

/// Keeps the lasting permissions.
pub fn save_store(st: &Store) {
    if let Some(f) = store_file() {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = xd_art_fmt::file::write(&f, st.to_text().as_bytes());
    }
}

/// Where the script at `path` keeps its `storage`: a file in Studio's data folder
/// named after the script and a hash of its full path, so two scripts of the same name
/// in different folders keep their own.
#[must_use]
pub fn storage_file(path: &std::path::Path) -> Option<PathBuf> {
    // FNV-1a: small, and the same on every machine and every build.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in path.to_string_lossy().bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    let stem = path
        .file_stem()
        .map_or_else(|| "script".to_owned(), |s| s.to_string_lossy().into_owned());
    let name = format!(
        "{}-{:08x}.json",
        xd_art_fmt::split::safe_name(&stem),
        h as u32
    );
    crate::config::data_path().map(|d| d.join("script-storage").join(name))
}

impl Studio {
    /// Asks for a script file and runs it on the active document.
    pub(crate) fn pick_script(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            handle
                .update(cx, |_, window, cx| {
                    this.update(cx, |s, cx| s.run_script(path, window, cx)).ok();
                })
                .ok();
        })
        .detach();
    }

    /// Reads the script at `path` away from the interface, then asks about its
    /// permissions or runs it.
    pub(crate) fn run_script(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.script.is_some() || self.perm_prompt.is_some() {
            self.notice = Some(tr("a script is already running").into());
            cx.notify();
            return;
        }
        let handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let p = path.clone();
            let read = cx
                .background_executor()
                .spawn(async move { std::fs::read_to_string(&p) })
                .await;
            handle
                .update(cx, |_, window, cx| {
                    this.update(cx, |s, cx| match read {
                        Ok(code) => s.consider_script(path, code, window, cx),
                        Err(e) => {
                            s.notice = Some(
                                fill(tr("could not open {0}: {1}"), &[&path.display(), &e]).into(),
                            );
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .ok();
        })
        .detach();
    }

    /// Runs a script that was read, or asks about what it needs first. A script that
    /// names events in its header starts listening instead, once approved.
    fn consider_script(
        &mut self,
        path: PathBuf,
        code: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let listens = match events::declared(&code) {
            Ok(e) => !e.is_empty(),
            Err(e) => {
                let name = path.display().to_string();
                self.notice = Some(fill(tr("script {0} failed: {1}"), &[&name, &e]).into());
                cx.notify();
                return;
            }
        };
        let tools = Header::parse(&code).is_ok_and(|h| h.other.contains_key("tools"));
        if listens || tools {
            let header = Header::parse(&code).unwrap_or_default();
            let st = load_store();
            if st.approved(&path.to_string_lossy(), &code, &header.permissions) {
                let g = Grants {
                    needs: header.permissions,
                    root: None,
                };
                self.keep_running(path, code, g, cx);
            } else {
                self.perm_prompt = Some(Prompt {
                    path,
                    code,
                    header,
                    changed: false,
                    run: true,
                });
                cx.notify();
            }
            return;
        }
        let header = match Header::parse(&code) {
            Ok(h) => h,
            Err(e) => {
                let name = path.display().to_string();
                self.notice = Some(fill(tr("script {0} failed: {1}"), &[&name, &e]).into());
                cx.notify();
                return;
            }
        };
        if header.permissions.is_empty() {
            self.start_script(path, code, Grants::default(), window, cx);
            return;
        }
        let mut st = load_store();
        let before = st.clone();
        let verdict = st.verdict(&path.to_string_lossy(), &code, &header.permissions);
        if st != before {
            save_store(&st);
        }
        match verdict {
            Verdict::Nothing => self.start_script(path, code, Grants::default(), window, cx),
            Verdict::Allowed(needs) => {
                let g = Grants { needs, root: None };
                self.start_script(path, code, g, window, cx);
            }
            Verdict::Ask { changed } => {
                self.perm_prompt = Some(Prompt {
                    path,
                    code,
                    header,
                    changed,
                    run: true,
                });
                cx.notify();
            }
        }
    }

    /// The user's answer to the permission prompt.
    pub(crate) fn answer_prompt(&mut self, a: Answer, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.perm_prompt.take() else {
            return;
        };
        let needs = match a {
            Answer::Deny => Default::default(),
            Answer::Once => p.header.permissions.clone(),
            Answer::Always => {
                let mut st = load_store();
                st.allow(&p.path.to_string_lossy(), &p.code, &p.header.permissions);
                save_store(&st);
                p.header.permissions.clone()
            }
        };
        let g = Grants { needs, root: None };
        if !p.run {
            cx.notify();
            return;
        }
        if events::declared(&p.code).is_ok_and(|e| !e.is_empty())
            || p.header.other.contains_key("tools")
        {
            if a != Answer::Deny {
                self.keep_running(p.path, p.code, g, cx);
            }
            return;
        }
        self.start_script(p.path, p.code, g, window, cx);
    }

    /// Starts the approved listeners: every script allowed for good whose header names
    /// events and whose text is still the one allowed. Called once Studio is on screen;
    /// reading the scripts happens away from the interface.
    pub(crate) fn start_listeners(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    let st = load_store();
                    st.entries
                        .iter()
                        .filter_map(|e| {
                            let code = std::fs::read_to_string(&e.path).ok()?;
                            let h = Header::parse(&code).ok()?;
                            let listens = events::declared(&code).ok()?;
                            let keeps = !listens.is_empty() || h.other.contains_key("tools");
                            (keeps && st.approved(&e.path, &code, &h.permissions))
                                .then(|| (PathBuf::from(&e.path), code, h.permissions))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |s, cx| {
                for (path, code, needs) in found {
                    s.keep_running(path, code, Grants { needs, root: None }, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Starts a script that keeps running: its tools, then, if it names events, its
    /// listener.
    fn keep_running(
        &mut self,
        path: PathBuf,
        code: String,
        grants: Grants,
        cx: &mut Context<Self>,
    ) {
        if Header::parse(&code).is_ok_and(|h| h.other.contains_key("tools")) {
            let name = path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            let rules = Rules {
                grants: grants.clone(),
                storage: storage_file(&path),
                ..Rules::default()
            };
            self.load_tools(code.clone(), name, rules, cx);
        }
        if events::declared(&code).is_ok_and(|e| !e.is_empty()) {
            self.listen(path, code, grants, cx);
        }
    }

    /// Starts `code` from `path` listening, with `grants`.
    fn listen(&mut self, path: PathBuf, code: String, grants: Grants, cx: &mut Context<Self>) {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        if self.listeners.iter().any(|l| l.name == name) {
            self.notice = Some(fill(tr("{0} is already listening"), &[&name]).into());
            cx.notify();
            return;
        }
        let rules = Rules {
            grants,
            storage: storage_file(&path),
            interface: keys::script_interface(),
            ..Rules::default()
        };
        match Listener::start(code, name.clone(), rules) {
            Ok(l) => {
                let first = self.listeners.is_empty();
                self.listeners.push(l);
                self.notice = Some(fill(tr("{0} is listening"), &[&name]).into());
                if first {
                    // Reads what the listeners report, while there are any.
                    cx.spawn(async move |this, cx| {
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(200))
                                .await;
                            let going = this
                                .update(cx, |s, cx| {
                                    s.read_reports(cx);
                                    !s.listeners.is_empty()
                                })
                                .unwrap_or(false);
                            if !going {
                                break;
                            }
                        }
                    })
                    .detach();
                }
            }
            Err(e) => self.notice = Some(fill(tr("script {0} failed: {1}"), &[&name, &e]).into()),
        }
        cx.notify();
    }

    /// Takes what the listeners reported: their lines, the handlers that failed, and
    /// the listeners that ended.
    fn read_reports(&mut self, cx: &mut Context<Self>) {
        let mut ended = Vec::new();
        let mut changed = false;
        for (i, l) in self.listeners.iter().enumerate() {
            while let Ok(r) = l.reports.try_recv() {
                changed = true;
                match r {
                    Report::Line(line) => self.console.push_log(&l.name, &[line]),
                    Report::Failed { event, message } => {
                        self.console.push(
                            &l.name,
                            super::console::Level::Error,
                            &format!("{event}: {message}"),
                        );
                        self.notice = Some(
                            fill(
                                tr("{0} stopped handling {1}: {2}"),
                                &[&l.name, &event, &message],
                            )
                            .into(),
                        );
                    }
                    Report::Ended(why) => {
                        if let Some(m) = why {
                            self.console.push(&l.name, super::console::Level::Error, &m);
                            self.notice =
                                Some(fill(tr("script {0} failed: {1}"), &[&l.name, &m]).into());
                        }
                        ended.push(i);
                    }
                }
            }
        }
        for i in ended.into_iter().rev() {
            self.listeners.remove(i);
        }
        if changed {
            cx.notify();
        }
    }

    /// Sends the listeners what changed in the active document since the last render.
    pub(crate) fn watch_events(&mut self) {
        let Some(d) = self.docs.get(self.active) else {
            return;
        };
        let now = Seen {
            docs: self.docs.len(),
            active: self.active,
            path: d.path.clone(),
            frame: d.frame,
            layer: d.layer,
            selection: d.sprite.selection_version(),
            dirty: d.dirty(),
        };
        let happened = match &self.seen {
            Some(before) => changes(before, &now),
            None => Vec::new(),
        };
        if !happened.is_empty() {
            let at = Start {
                frame: d.frame,
                layer: d.layer,
                fg: self.tools.fg,
                bg: self.tools.bg,
                brush: self.tools.brush.size,
            };
            for name in happened {
                let e = Event {
                    name,
                    path: d.path.clone(),
                };
                for l in &self.listeners {
                    l.send(e.clone(), &d.sprite, at);
                }
            }
        }
        self.seen = Some(now);
    }

    /// Runs `code`, read from `path`, on the active document with `grants`, away from
    /// the interface.
    fn start_script(
        &mut self,
        path: PathBuf,
        code: String,
        grants: Grants,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.script.is_some() {
            self.notice = Some(tr("a script is already running").into());
            cx.notify();
            return;
        }
        let index = self.active;
        let Some(doc) = self.docs.get(index) else {
            self.notice = Some(tr("open or make a sprite to run a script on").into());
            cx.notify();
            return;
        };
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let sprite = doc.sprite.clone();
        let version = doc.sprite.history().version();
        let at = Start {
            frame: doc.frame,
            layer: doc.layer,
            fg: self.tools.fg,
            bg: self.tools.bg,
            brush: self.tools.brush.size,
        };
        let progress = Arc::new(Mutex::new(None));
        let shown = progress.clone();
        let control = Control {
            cancel: Arc::new(AtomicBool::new(false)),
            progress: Some(Arc::new(move |p: &Progress| {
                if let Ok(mut s) = shown.lock() {
                    *s = Some(p.clone());
                }
            })),
        };
        let (dialogs_in, dialogs) = std::sync::mpsc::channel();
        let rules = Rules {
            grants,
            storage: storage_file(&path),
            path: doc.path.clone(),
            interface: keys::script_interface(),
            control: control.clone(),
            dialogs: Some(lua::dialog::Dialogs(Arc::new(super::scriptdlg::GuiHost(
                Mutex::new(dialogs_in),
            )))),
            ..Rules::default()
        };
        self.script = Some(Running {
            name: name.clone(),
            cancel: control.cancel.clone(),
            started: Instant::now(),
            progress,
            dialogs: Some(dialogs),
            code: code.clone(),
        });
        let handle = window.window_handle();
        // Repaints the status bar while the script runs, for its time and progress, and
        // picks up the dialogs it opens.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let going = this
                    .update(cx, |s, cx| {
                        s.poll_script_dialog();
                        cx.notify();
                        s.script.is_some()
                    })
                    .unwrap_or(false);
                if !going {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let label = name.clone();
            let done =
                cx.background_executor()
                    .spawn(async move {
                        lua::run(sprite, at, &code, &label, &rules).map_err(|f| f.message)
                    })
                    .await;
            handle
                .update(cx, |_, window, cx| {
                    this.update(cx, |s, cx| {
                        s.script_done(index, version, &name, done, window, cx)
                    })
                    .ok();
                })
                .ok();
        })
        .detach();
        cx.notify();
    }

    /// Takes a finished script's result.
    fn script_done(
        &mut self,
        index: usize,
        version: u64,
        name: &str,
        done: Result<lua::Outcome, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let code = self.script.take().map(|r| r.code).unwrap_or_default();
        self.script_dialog = None;
        let o = match done {
            Ok(o) => {
                self.console.push_log(name, &o.log);
                o
            }
            Err(e) if e.contains(lua::STOPPED) => {
                self.console
                    .push(name, super::console::Level::Warn, lua::STOPPED);
                self.notice = Some(fill(tr("script {0} stopped"), &[&name]).into());
                cx.notify();
                return;
            }
            Err(e) => {
                let short = super::console::short_error(&e, name, &code);
                self.console
                    .push(name, super::console::Level::Error, &short);
                self.notice = Some(fill(tr("script {0} failed: {1}"), &[&name, &e]).into());
                cx.notify();
                return;
            }
        };
        let Some(doc) = self
            .docs
            .get_mut(index)
            .filter(|d| d.sprite.history().version() == version)
        else {
            self.notice = Some(
                fill(
                    tr("the sprite changed while {0} ran, so its result was dropped"),
                    &[&name],
                )
                .into(),
            );
            cx.notify();
            return;
        };
        doc.sprite = o.sprite;
        doc.frame = o.at.frame.min(doc.sprite.frame_count().saturating_sub(1));
        doc.layer = o.at.layer.filter(|&l| doc.sprite.layer(l).is_some());
        doc.guides = doc.sprite.guides().clone();
        if o.path.is_some() {
            doc.path = o.path;
        }
        doc.refresh();
        self.tools.fg = o.at.fg;
        self.tools.bg = o.at.bg;
        self.tools.brush.size = o.at.brush;
        self.notice = Some(match o.log.last() {
            Some(line) => fill(tr("{0}: {1}"), &[&name, line]).into(),
            None => fill(tr("script {0} done"), &[&name]).into(),
        });
        for d in o.opened {
            let session = match d.path {
                Some(p) => Session::opened(d.sprite, p),
                None => {
                    self.untitled += 1;
                    Session::new(d.sprite, self.untitled)
                }
            };
            self.add(session, cx);
        }
        for c in o.queued {
            if let Some(a) = keys::find(&c).and_then(keys::command) {
                window.dispatch_action(a, cx);
            }
        }
        cx.notify();
    }

    /// The permission prompt, when a script waits for an answer.
    pub(crate) fn perm_prompt_view(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use xd_art_ui::form;
        let p = self.perm_prompt.as_ref()?;
        let name = p.header.name.clone().unwrap_or_else(|| {
            p.path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
        });
        let first: Vec<String> = p
            .code
            .lines()
            .filter(|l| !l.trim().is_empty())
            .take(8)
            .map(|l| l.chars().take(90).collect())
            .collect();
        Some(
            div()
                .id("perm-prompt")
                .absolute()
                .top(px(60.0))
                .left(px(80.0))
                .w(px(460.0))
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(xd_art_ui::theme::size::small())
                .child(form::label(fill(tr("{0} asks to:"), &[&name]), t))
                .children(p.changed.then(|| {
                    div()
                        .text_color(t.accent)
                        .child(tr("it changed since it was allowed, so it asks again").to_owned())
                }))
                .children(
                    p.header
                        .description
                        .clone()
                        .map(|d| div().text_color(t.muted).child(d)),
                )
                .children(p.header.permissions.iter().map(|n| {
                    div()
                        .text_color(t.text)
                        .child(format!("- {}", tr(n.describe())))
                }))
                .child(
                    div()
                        .text_color(t.muted)
                        .child(p.path.display().to_string()),
                )
                .child(
                    div()
                        .p_2()
                        .rounded(px(3.0))
                        .bg(t.base)
                        .font(xd_art_ui::theme::number_font())
                        .text_color(t.muted)
                        .children(first.into_iter().map(|l| div().child(l))),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            form::button("perm-deny", tr("deny").to_owned(), t).on_click(
                                cx.listener(|s, _, window, cx| {
                                    s.answer_prompt(Answer::Deny, window, cx)
                                }),
                            ),
                        )
                        .child(
                            form::button("perm-once", tr("allow once").to_owned(), t).on_click(
                                cx.listener(|s, _, window, cx| {
                                    s.answer_prompt(Answer::Once, window, cx)
                                }),
                            ),
                        )
                        .child(
                            form::button("perm-always", tr("allow always").to_owned(), t).on_click(
                                cx.listener(|s, _, window, cx| {
                                    s.answer_prompt(Answer::Always, window, cx);
                                }),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Opens or closes the permissions manager. The file is read when it opens.
    pub(crate) fn toggle_perm_manager(&mut self, cx: &mut Context<Self>) {
        self.perm_manager = match self.perm_manager.take() {
            Some(_) => None,
            None => Some(load_store()),
        };
        cx.notify();
    }

    /// Takes back what the script at `path` was allowed; every script when `None`.
    fn revoke(&mut self, path: Option<&str>, cx: &mut Context<Self>) {
        let mut st = load_store();
        match path {
            Some(p) => st.revoke(p),
            None => st.entries.clear(),
        }
        save_store(&st);
        self.perm_manager = Some(st);
        cx.notify();
    }

    /// The permissions manager, when open.
    pub(crate) fn perm_manager_view(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        use xd_art_ui::form;
        let st = self.perm_manager.as_ref()?;
        let rows = st.entries.iter().enumerate().map(|(i, e)| {
            let path = e.path.clone();
            let needs: Vec<&str> = e.needs.iter().map(|n| tr(n.describe())).collect();
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .overflow_hidden()
                        .child(div().text_color(t.text).child(e.path.clone()))
                        .child(div().text_color(t.muted).child(needs.join(", "))),
                )
                .child(
                    form::button(("perm-revoke", i), tr("take back").to_owned(), t)
                        .on_click(cx.listener(move |s, _, _, cx| s.revoke(Some(&path), cx))),
                )
        });
        Some(
            div()
                .id("perm-manager")
                .absolute()
                .top(px(60.0))
                .right(px(16.0))
                .w(px(480.0))
                .max_h(px(420.0))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(xd_art_ui::theme::size::small())
                .child(form::label(tr("script permissions").to_owned(), t))
                .child(
                    div().text_color(t.muted).child(
                        tr("what scripts were allowed for good; a script that changes asks again")
                            .to_owned(),
                    ),
                )
                .children(st.entries.is_empty().then(|| {
                    div()
                        .text_color(t.muted)
                        .child(tr("no script was allowed anything for good").to_owned())
                }))
                .children(rows)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .children((!st.entries.is_empty()).then(|| {
                            form::button("perm-revoke-all", tr("take back all").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.revoke(None, cx)))
                        }))
                        .child(
                            form::button("perm-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_perm_manager(cx))),
                        ),
                )
                .into_any_element(),
        )
    }

    /// Stops the running script.
    pub(crate) fn stop_script(&mut self) {
        if let Some(r) = &self.script {
            r.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// The status bar part for a running script, with its stop button.
    pub(crate) fn script_status(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let r = self.script.as_ref()?;
        let secs = r.started.elapsed().as_secs();
        let last = r
            .progress
            .lock()
            .ok()
            .and_then(|p| p.as_ref().and_then(|p| p.last.clone()))
            .unwrap_or_default();
        Some(
            div()
                .flex_none()
                .flex()
                .gap_1()
                .child(fill(tr("running {0}, {1} s"), &[&r.name, &secs]))
                .child(div().max_w(px(220.0)).overflow_hidden().child(last))
                .child(
                    div()
                        .id("script-stop")
                        .px_1()
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(t.border)
                        .hover(|d| d.text_color(t.text))
                        .child(tr("stop").to_owned())
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.stop_script();
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_between_renders_become_events() {
        let a = Seen {
            docs: 1,
            active: 0,
            path: Some(PathBuf::from("a.xda")),
            frame: 0,
            layer: None,
            selection: 3,
            dirty: true,
        };
        let mut b = a.clone();
        assert!(changes(&a, &b).is_empty());
        b.frame = 2;
        b.selection = 4;
        b.dirty = false;
        assert_eq!(changes(&a, &b), ["frame", "selection", "save"]);
        let mut c = a.clone();
        c.docs = 2;
        c.active = 1;
        c.frame = 5;
        assert_eq!(changes(&a, &c), ["open"], "a new tab is not a frame change");
        assert_eq!(changes(&c, &a), ["close"]);
        let mut d = a.clone();
        d.path = None;
        d.dirty = false;
        assert!(changes(&a, &d).is_empty(), "no file, so not a save");
    }

    #[test]
    fn each_script_keeps_its_own_storage_file() {
        let Some(a) = storage_file(std::path::Path::new("/one/shadow.lua")) else {
            return;
        };
        let b = storage_file(std::path::Path::new("/two/shadow.lua")).unwrap();
        assert_ne!(a, b);
        assert_eq!(
            a,
            storage_file(std::path::Path::new("/one/shadow.lua")).unwrap()
        );
        let name = a.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name.starts_with("shadow-") && name.ends_with(".json"),
            "{name}"
        );
    }
}
