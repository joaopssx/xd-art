//! The automation server in Studio.
//!
//! "automation server" in the preferences (Experimental) starts it for this session: it
//! listens on 127.0.0.1 only, on a free port, with a new random key, and the status bar
//! shows that it is on, with its port and a button that copies the key. It is never on
//! when Studio starts. Calls work on the active sprite: each runs away from the
//! interface on a copy, and its result is taken only if the sprite did not change
//! meanwhile; `document.new` and `document.open` add a tab. Studio gives the server the
//! `read` and `write` permissions and nothing else. Every call is written to the script
//! console.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{AnyElement, Context, div, prelude::*, px};
use serde_json::Value;
use xd_art_lua::studio::perm::{Grants, Need};
use xd_art_lua::studio::rpc::{self, Change, Desk, Host, Server};
use xd_art_lua::studio::{Rules, Start};
use xd_art_text::{fill, tr};
use xd_art_ui::theme::Palette;

use super::Studio;
use super::console::Level;
use super::session::Session;

/// A call waiting for Studio, with where its answer goes.
pub struct Call {
    method: String,
    params: Value,
    reply: Sender<Result<Value, String>>,
}

/// The host the server gets: it hands every call to Studio and waits for the answer.
struct Hand(Mutex<Sender<Call>>);

impl Host for Hand {
    fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
        let (tx, rx) = channel();
        self.0
            .lock()
            .map_err(|_| "Studio is not answering".to_owned())?
            .send(Call {
                method: method.to_owned(),
                params: params.clone(),
                reply: tx,
            })
            .map_err(|_| "Studio is not answering".to_owned())?;
        rx.recv_timeout(Duration::from_secs(120))
            .map_err(|_| "Studio did not answer in time".to_owned())?
    }
}

/// The server while it is on.
pub struct Automation {
    /// The server.
    pub server: Server,
    calls: Receiver<Call>,
    /// A call being worked on.
    busy: bool,
}

/// The rules calls run under: read and write files, nothing else.
fn rules() -> Rules {
    Rules {
        grants: Grants::of(&[Need::Read, Need::Write]),
        interface: super::keys::script_interface(),
        ..Rules::default()
    }
}

impl Studio {
    /// Starts or stops the server.
    pub(crate) fn toggle_automation(&mut self, cx: &mut Context<Self>) {
        if self.automation.take().is_some() {
            self.notice = Some(tr("automation server off").into());
            self.console
                .push("automation", Level::Log, tr("automation server off"));
            cx.notify();
            return;
        }
        let (tx, calls) = channel();
        match Server::start(0, Arc::new(Hand(Mutex::new(tx)))) {
            Ok(server) => {
                let line = fill(
                    tr("automation server on 127.0.0.1:{0}, key {1}"),
                    &[&server.port, &server.key],
                );
                self.console.push("automation", Level::Log, &line);
                self.notice = Some(line.into());
                self.automation = Some(Automation {
                    server,
                    calls,
                    busy: false,
                });
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(30))
                            .await;
                        let on = this
                            .update(cx, |s, cx| {
                                s.take_calls(cx);
                                s.automation.is_some()
                            })
                            .unwrap_or(false);
                        if !on {
                            break;
                        }
                    }
                })
                .detach();
            }
            Err(e) => self.notice = Some(e.into()),
        }
        cx.notify();
    }

    /// Writes the server's log to the console and starts the next waiting call.
    fn take_calls(&mut self, cx: &mut Context<Self>) {
        let Some(a) = &mut self.automation else {
            return;
        };
        let lines: Vec<String> = a.server.log.try_iter().collect();
        for l in lines {
            self.console.push("automation", Level::Log, &l);
        }
        let Some(a) = &mut self.automation else {
            return;
        };
        if a.busy {
            return;
        }
        let Ok(call) = a.calls.try_recv() else { return };
        a.busy = true;
        let index = self.active;
        let mut desk = Desk::default();
        let mut version = None;
        if let Some(d) = self.docs.get(index) {
            desk.sprite = Some(d.sprite.clone());
            desk.path.clone_from(&d.path);
            desk.at = Start {
                frame: d.frame,
                layer: d.layer,
                fg: self.tools.fg,
                bg: self.tools.bg,
                brush: self.tools.brush.size,
            };
            version = Some(d.sprite.history().version());
        }
        cx.spawn(async move |this, cx| {
            let (method, params) = (call.method.clone(), call.params.clone());
            let (done, desk) = cx
                .background_executor()
                .spawn(async move {
                    let r = rpc::handle(&mut desk, &method, &params, &rules());
                    (r, desk)
                })
                .await;
            this.update(cx, |s, cx| {
                let answer = done.and_then(|(v, change)| {
                    s.take_desk(index, version, desk, change, cx).map(|()| v)
                });
                let _ = call.reply.send(answer);
                if let Some(a) = &mut s.automation {
                    a.busy = false;
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Takes what a call did to the desk.
    fn take_desk(
        &mut self,
        index: usize,
        version: Option<u64>,
        desk: Desk,
        change: Change,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(sprite) = desk.sprite else {
            return Ok(());
        };
        match change {
            Change::Nothing => Ok(()),
            Change::Replaced => {
                let session = match desk.path {
                    Some(p) => Session::opened(sprite, p),
                    None => {
                        self.untitled += 1;
                        Session::new(sprite, self.untitled)
                    }
                };
                self.add(session, cx);
                Ok(())
            }
            Change::Edited => match self.docs.get_mut(index) {
                Some(d) if Some(d.sprite.history().version()) == version => {
                    d.sprite = sprite;
                    d.frame = desk.at.frame.min(d.sprite.frame_count().saturating_sub(1));
                    d.refresh();
                    Ok(())
                }
                _ => Err("the sprite changed while the call ran, so its result was dropped".into()),
            },
        }
    }

    /// The status bar's sign that the server is on, with a button that copies its key.
    pub(crate) fn automation_status(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let a = self.automation.as_ref()?;
        let key = a.server.key.clone();
        Some(
            div()
                .flex_none()
                .flex()
                .gap_1()
                .text_color(t.accent)
                .child(fill(tr("automation on :{0}"), &[&a.server.port]))
                .child(
                    div()
                        .id("automation-key")
                        .px_1()
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(t.border)
                        .text_color(t.muted)
                        .hover(|d| d.text_color(t.text))
                        .child(tr("copy key").to_owned())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(key.clone()));
                            s.notice = Some(tr("key copied").into());
                            cx.notify();
                        })),
                )
                .into_any_element(),
        )
    }
}
