//! Script dialogs in Studio.
//!
//! A script describes its dialog (`xd_art_lua::studio::dialog`); the script thread
//! hands it over a channel, and Studio picks it up while the script runs and draws it
//! as a panel over the canvas with the form widgets of `xd_art_ui::form`, in the theme.
//! What the user does goes back to the script as events, and what the script changes
//! comes back as updates, so neither side waits for the other. The rest of the window,
//! the footer included, stays as it is.

use std::collections::BTreeMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_lua::studio::dialog::{Dialog, Event, Host, Kind, Link, Update, Value, Widget};
use xd_art_text::tr;
use xd_art_ui::form;
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::field::Target;

/// A dialog the script thread handed over, with its two ends.
pub struct Pending {
    /// The description.
    pub dialog: Dialog,
    /// Where the user's actions go.
    pub events: Sender<Event>,
    /// Where the script's changes come from.
    pub updates: Receiver<Update>,
}

/// The host a running script gets: it passes dialogs to Studio.
pub struct GuiHost(pub std::sync::Mutex<Sender<Pending>>);

impl Host for GuiHost {
    fn open(&self, dialog: Dialog) -> Option<Link> {
        let (etx, erx) = channel();
        let (utx, urx) = channel();
        let tx = self.0.lock().ok()?;
        tx.send(Pending {
            dialog,
            events: etx,
            updates: urx,
        })
        .ok()?;
        Some(Link {
            events: erx,
            updates: utx,
        })
    }
}

/// An open script dialog.
pub struct Open {
    /// Its description.
    pub dialog: Dialog,
    /// Every value as shown now.
    pub values: BTreeMap<String, Value>,
    /// Ids of the widgets that take typing, for the text field's target.
    pub typed: Vec<String>,
    events: Sender<Event>,
    updates: Receiver<Update>,
}

/// The ids of the text and number widgets in `ws`, in order.
fn typed(ws: &[Widget], out: &mut Vec<String>) {
    for w in ws {
        match &w.kind {
            Kind::Row(k) | Kind::Column(k) => typed(k, out),
            Kind::Text | Kind::Number { .. } => out.extend(w.id.clone()),
            _ => {}
        }
    }
}

/// A number as a person reads it: whole numbers without a point.
fn shown(n: f64) -> String {
    if n.fract() == 0.0 {
        format!("{n:.0}")
    } else {
        format!("{n:.2}")
    }
}

impl Studio {
    /// Takes a dialog the running script handed over, and the changes it made to the
    /// open one.
    pub(crate) fn poll_script_dialog(&mut self) {
        if let Some(r) = &self.script
            && let Some(p) = r.dialogs.as_ref().and_then(|rx| rx.try_recv().ok())
        {
            let mut t = Vec::new();
            typed(&p.dialog.widgets, &mut t);
            self.script_dialog = Some(Open {
                values: p.dialog.values.clone(),
                dialog: p.dialog,
                typed: t,
                events: p.events,
                updates: p.updates,
            });
        }
        if let Some(o) = &mut self.script_dialog {
            while let Ok(Update(id, v)) = o.updates.try_recv() {
                o.values.insert(id, v);
            }
        }
    }

    /// Widget `id` takes `v`, and the script hears of it.
    pub(crate) fn script_dialog_set(&mut self, id: &str, v: Value, cx: &mut Context<Self>) {
        if let Some(o) = &mut self.script_dialog {
            o.values.insert(id.to_owned(), v.clone());
            let _ = o.events.send(Event::Changed(id.to_owned(), v));
        }
        cx.notify();
    }

    /// The typed text for widget `i` of the open dialog's typed widgets.
    pub(crate) fn script_dialog_typed(&mut self, i: usize, text: &str, cx: &mut Context<Self>) {
        let Some(o) = &self.script_dialog else { return };
        let Some(id) = o.typed.get(i).cloned() else {
            return;
        };
        let v = match o.values.get(&id) {
            Some(Value::Number(_)) => {
                let Ok(n) = text.trim().parse::<f64>() else {
                    self.notice = Some(tr("that is not a number").into());
                    cx.notify();
                    return;
                };
                let range = find(&o.dialog.widgets, &id).and_then(|k| match k {
                    Kind::Number { min, max, .. } => Some((*min, *max)),
                    _ => None,
                });
                Value::Number(range.map_or(n, |(a, b)| n.clamp(a, b)))
            }
            _ => Value::Text(text.to_owned()),
        };
        self.script_dialog_set(&id, v, cx);
    }

    /// Closes the open dialog, with OK or Cancel.
    fn script_dialog_close(&mut self, ok: bool, cx: &mut Context<Self>) {
        if let Some(o) = self.script_dialog.take() {
            let _ = o.events.send(Event::Closed(ok));
        }
        if matches!(
            self.field.as_ref().map(|f| f.target),
            Some(Target::ScriptValue(_))
        ) {
            self.field = None;
        }
        cx.notify();
    }

    /// The open script dialog, when there is one.
    pub(crate) fn script_dialog_view(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let o = self.script_dialog.as_ref()?;
        let body = self.script_widgets(&o.dialog.widgets, false, t, cx);
        Some(
            div()
                .id("script-dialog")
                .absolute()
                .top(px(48.0))
                .left(px(80.0))
                .min_w(px(280.0))
                .max_w(px(520.0))
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::small())
                .child(form::label(o.dialog.title.clone(), t))
                .children(body)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            form::button("script-dialog-cancel", tr("cancel").to_owned(), t)
                                .on_click(
                                    cx.listener(|s, _, _, cx| s.script_dialog_close(false, cx)),
                                ),
                        )
                        .child(
                            form::button("script-dialog-ok", tr("ok").to_owned(), t).on_click(
                                cx.listener(|s, _, _, cx| s.script_dialog_close(true, cx)),
                            ),
                        ),
                )
                .into_any_element(),
        )
    }

    /// The widgets `ws`, side by side when `row`.
    fn script_widgets(
        &self,
        ws: &[Widget],
        row: bool,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        ws.iter()
            .map(|w| {
                let control = self.script_widget(w, t, cx);
                let line = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(row, |d| d.flex_1());
                match &w.label {
                    Some(l) => line
                        .child(div().min_w(px(70.0)).text_color(t.muted).child(l.clone()))
                        .child(control)
                        .into_any_element(),
                    None => line.child(control).into_any_element(),
                }
            })
            .collect()
    }

    fn script_widget(&self, w: &Widget, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(o) = self.script_dialog.as_ref() else {
            return div().into_any_element();
        };
        let id = w.id.clone().unwrap_or_default();
        // Element ids need a 'static name; the widget's place among the dialog's values
        // makes each one distinct.
        let n = o.values.keys().position(|k| *k == id).unwrap_or(usize::MAX);
        let value = o.values.get(&id).cloned();
        match &w.kind {
            Kind::Label(text) => form::label(text.clone(), t).into_any_element(),
            Kind::Separator => form::separator(t).into_any_element(),
            Kind::Row(k) => div()
                .flex()
                .gap_2()
                .children(self.script_widgets(k, true, t, cx))
                .into_any_element(),
            Kind::Column(k) => div()
                .flex()
                .flex_col()
                .gap_1()
                .children(self.script_widgets(k, false, t, cx))
                .into_any_element(),
            Kind::Button(text) => form::button(("script-button", n), text.clone(), t)
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(o) = &s.script_dialog {
                        let _ = o.events.send(Event::Clicked(id.clone()));
                    }
                    cx.notify();
                }))
                .into_any_element(),
            Kind::Check(text) => {
                let on = matches!(value, Some(Value::Bool(true)));
                form::checkbox(("script-check", n), on, text.clone(), t)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.script_dialog_set(&id, Value::Bool(!on), cx);
                    }))
                    .into_any_element()
            }
            Kind::Choice(options) => {
                let at = match value {
                    Some(Value::Choice(i)) => i,
                    _ => 0,
                };
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(options.iter().enumerate().map(|(i, text)| {
                        let id = id.clone();
                        form::chip(("script-choice", n * 64 + i), text.clone(), i == at, t)
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.script_dialog_set(&id, Value::Choice(i), cx);
                            }))
                    }))
                    .into_any_element()
            }
            Kind::Text => {
                let text = match value {
                    Some(Value::Text(s)) => s,
                    _ => String::new(),
                };
                let typed = o.typed.iter().position(|k| *k == id).unwrap_or(0);
                let target = Target::ScriptValue(typed);
                match self.field_view(target, t) {
                    Some(f) => div().w(px(160.0)).child(f).into_any_element(),
                    None => form::entry(("script-text", n), text.clone(), false, t)
                        .on_click(cx.listener(move |s, _, _, cx| s.open_field(target, &text, cx)))
                        .into_any_element(),
                }
            }
            Kind::Number { min, max, step } => {
                let v = match value {
                    Some(Value::Number(v)) => v,
                    _ => 0.0,
                };
                let (lo, hi, step) = (*min, *max, *step);
                let typed = o.typed.iter().position(|k| *k == id).unwrap_or(0);
                let target = Target::ScriptValue(typed);
                if let Some(f) = self.field_view(target, t) {
                    return div().w(px(80.0)).child(f).into_any_element();
                }
                let (minus, num, plus) = form::stepper("script-number", shown(v), t);
                let (a, b, c) = (id.clone(), id.clone(), shown(v));
                div()
                    .id(("script-number-row", n))
                    .flex()
                    .items_center()
                    .child(minus.id(("script-minus", n)).on_click(cx.listener(
                        move |s, _, _, cx| {
                            s.script_dialog_set(&a, Value::Number((v - step).clamp(lo, hi)), cx);
                        },
                    )))
                    .child(
                        div()
                            .id(("script-number-value", n))
                            .child(num)
                            .on_click(cx.listener(move |s, _, _, cx| s.open_field(target, &c, cx))),
                    )
                    .child(
                        plus.id(("script-plus", n))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.script_dialog_set(
                                    &b,
                                    Value::Number((v + step).clamp(lo, hi)),
                                    cx,
                                );
                            })),
                    )
                    .into_any_element()
            }
            Kind::Slider { min, max } => {
                let v = match value {
                    Some(Value::Number(v)) => v,
                    _ => *min,
                };
                let (lo, hi) = (*min, *max);
                let step = (hi - lo) / 20.0;
                let (minus, num, plus) = form::stepper("script-slider", shown(v), t);
                let (a, b) = (id.clone(), id.clone());
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(minus.id(("script-slide-down", n)).on_click(cx.listener(
                        move |s, _, _, cx| {
                            s.script_dialog_set(&a, Value::Number((v - step).clamp(lo, hi)), cx);
                        },
                    )))
                    .child(form::meter(
                        ("script-meter", n),
                        form::fraction(v, lo, hi),
                        120.0,
                        t,
                    ))
                    .child(plus.id(("script-slide-up", n)).on_click(cx.listener(
                        move |s, _, _, cx| {
                            s.script_dialog_set(&b, Value::Number((v + step).clamp(lo, hi)), cx);
                        },
                    )))
                    .child(num)
                    .into_any_element()
            }
            Kind::Color | Kind::Palette(_) => {
                let chosen = match value {
                    Some(Value::Color(c)) => c,
                    _ => [0; 4],
                };
                let colors: Vec<[u8; 4]> = match &w.kind {
                    Kind::Palette(c) => c.clone(),
                    _ => {
                        let mut c = vec![self.tools.fg, self.tools.bg];
                        if let Some(d) = self.doc() {
                            let p = d.sprite.palette();
                            c.extend((0..p.len().min(30)).map(|i| p.get(i)));
                        }
                        if !c.contains(&chosen) {
                            c.insert(0, chosen);
                        }
                        c
                    }
                };
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .max_w(px(320.0))
                    .children(colors.into_iter().enumerate().map(|(i, c)| {
                        let id = id.clone();
                        form::swatch(("script-color", n * 512 + i), c, c == chosen, t).on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.script_dialog_set(&id, Value::Color(c), cx);
                            }),
                        )
                    }))
                    .into_any_element()
            }
            Kind::Image(iw, ih, px_) => form::pixels(*iw, *ih, px_, 3.0).into_any_element(),
        }
    }
}

/// The kind of widget `id` in `ws`.
fn find<'a>(ws: &'a [Widget], id: &str) -> Option<&'a Kind> {
    ws.iter().find_map(|w| match &w.kind {
        Kind::Row(k) | Kind::Column(k) => find(k, id),
        k if w.id.as_deref() == Some(id) => Some(k),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_widgets_are_found_in_rows_and_columns() {
        let w = |id: &str, kind| Widget {
            id: Some(id.into()),
            label: None,
            kind,
        };
        let ws = vec![
            w("a", Kind::Text),
            w(
                "row",
                Kind::Row(vec![
                    w(
                        "b",
                        Kind::Number {
                            min: 0.0,
                            max: 9.0,
                            step: 1.0,
                        },
                    ),
                    w("c", Kind::Check(String::new())),
                ]),
            ),
        ];
        let mut out = Vec::new();
        typed(&ws, &mut out);
        assert_eq!(out, ["a", "b"]);
        assert!(matches!(find(&ws, "b"), Some(Kind::Number { .. })));
        assert_eq!(shown(3.0), "3");
        assert_eq!(shown(0.25), "0.25");
    }

    #[test]
    fn the_host_hands_the_dialog_over_and_links_both_ends() {
        let (tx, rx) = channel();
        let host = GuiHost(std::sync::Mutex::new(tx));
        let d = Dialog {
            title: "t".into(),
            widgets: Vec::new(),
            values: BTreeMap::new(),
        };
        let link = host.open(d).unwrap();
        let p = rx.try_recv().unwrap();
        p.events.send(Event::Closed(true)).unwrap();
        assert_eq!(link.events.recv().unwrap(), Event::Closed(true));
        link.updates
            .send(Update("x".into(), Value::Bool(true)))
            .unwrap();
        assert_eq!(
            p.updates.recv().unwrap(),
            Update("x".into(), Value::Bool(true))
        );
    }
}
