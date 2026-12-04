//! The gradient editor: the gradient the gradient tools use, edited on a bar of keys,
//! and gradients kept by name in `gradients.json` next to the config file (read when
//! the editor opens).
//!
//! On the bar a key's marker is dragged to move it, a double click adds a key in the
//! foreground color, and a right click on a marker removes that key. The chosen key's
//! position can be typed, and it takes the foreground color or an easing.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Bounds, Context, MouseButton, Pixels, Point, div, linear_color_stop,
    linear_gradient, prelude::*, px,
};
use serde_json::{Value, json};
use xd_art_core::gradient::{Ease, Gradient, Hue, Key, Space};
use xd_art_text::{mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;
use super::field::Target;
use super::panels::Drag;

/// The spaces offered, with their names.
pub const SPACES: [(Space, &str); 6] = [
    (Space::Rgb, mark("RGB")),
    (Space::Linear, mark("linear light")),
    (Space::Lab, mark("LAB")),
    (Space::Lch(Hue::Short), mark("LCH, short way")),
    (Space::Lch(Hue::Long), mark("LCH, long way")),
    (Space::Oklab, mark("Oklab")),
];

fn space_name(s: Space) -> &'static str {
    match s {
        Space::Rgb => "rgb",
        Space::Linear => "linear",
        Space::Lab => "lab",
        Space::Lch(Hue::Short) => "lch",
        Space::Lch(Hue::Long) => "lch-long",
        Space::Lch(Hue::Clockwise) => "lch-cw",
        Space::Lch(Hue::Counterclockwise) => "lch-ccw",
        Space::Oklab => "oklab",
    }
}

fn ease_name(e: Ease) -> &'static str {
    match e {
        Ease::Linear => "linear",
        Ease::Smooth => "smooth",
        Ease::In => "in",
        Ease::Out => "out",
        Ease::Step => "step",
    }
}

/// `g` as JSON.
#[must_use]
pub fn to_json(g: &Gradient) -> Value {
    let keys: Vec<Value> = g
        .keys()
        .iter()
        .map(|k| json!({ "at": k.at, "color": k.color, "ease": ease_name(k.ease) }))
        .collect();
    json!({ "space": space_name(g.space), "keys": keys })
}

/// A gradient from [`to_json`]'s JSON, or `None` when it has no readable key.
#[must_use]
pub fn from_json(v: &Value) -> Option<Gradient> {
    let keys: Vec<Key> = v
        .get("keys")?
        .as_array()?
        .iter()
        .filter_map(|k| {
            let at = k.get("at")?.as_f64()? as f32;
            let c: Vec<u8> = k
                .get("color")?
                .as_array()?
                .iter()
                .filter_map(|x| u8::try_from(x.as_u64()?).ok())
                .collect();
            let color: [u8; 4] = c.try_into().ok()?;
            let mut key = Key::new(at, color);
            let e = k.get("ease").and_then(Value::as_str);
            key.ease = Ease::ALL
                .into_iter()
                .find(|x| Some(ease_name(*x)) == e)
                .unwrap_or_default();
            Some(key)
        })
        .collect();
    if keys.is_empty() {
        return None;
    }
    let mut g = Gradient::new(keys);
    let s = v.get("space").and_then(Value::as_str);
    g.space = [
        Space::Rgb,
        Space::Linear,
        Space::Lab,
        Space::Lch(Hue::Short),
        Space::Lch(Hue::Long),
        Space::Lch(Hue::Clockwise),
        Space::Lch(Hue::Counterclockwise),
        Space::Oklab,
    ]
    .into_iter()
    .find(|x| Some(space_name(*x)) == s)
    .unwrap_or_default();
    Some(g)
}

fn path() -> Option<std::path::PathBuf> {
    crate::config::path().map(|p| p.with_file_name("gradients.json"))
}

/// The gradients kept by name.
#[must_use]
pub fn load() -> Vec<(String, Gradient)> {
    let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) else {
        return Vec::new();
    };
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| {
            Some((
                v.get("name")?.as_str()?.to_owned(),
                from_json(v.get("gradient")?)?,
            ))
        })
        .collect()
}

fn save(list: &[(String, Gradient)]) -> Result<(), String> {
    let p = path().ok_or("no folder for the settings")?;
    let v: Vec<Value> = list
        .iter()
        .map(|(n, g)| json!({ "name": n, "gradient": to_json(g) }))
        .collect();
    std::fs::write(&p, serde_json::to_string_pretty(&v).unwrap_or_default())
        .map_err(|e| format!("could not write {}: {e}", p.display()))
}

/// The gradient being edited, where its bar was laid out, and the open editor.
pub struct Editing {
    /// The gradient.
    pub gradient: Gradient,
    /// The chosen key.
    pub chosen: usize,
    /// The editor is shown.
    pub open: bool,
    /// Gradients kept by name, read when the editor opened.
    pub saved: Vec<(String, Gradient)>,
    /// Where the bar was laid out last frame.
    pub bar: Rc<Cell<Bounds<Pixels>>>,
}

impl Default for Editing {
    fn default() -> Self {
        Self {
            gradient: Gradient::new(vec![
                Key::new(0.0, [0, 0, 0, 255]),
                Key::new(1.0, [255, 255, 255, 255]),
            ]),
            chosen: 0,
            open: false,
            saved: Vec::new(),
            bar: Rc::default(),
        }
    }
}

fn rgba(c: [u8; 4]) -> gpui::Rgba {
    xd_art_ui::form::rgba(c)
}

impl Studio {
    /// Opens or closes the editor.
    pub(crate) fn toggle_gradient_editor(&mut self, cx: &mut Context<Self>) {
        let g = &mut self.gradient;
        g.open = !g.open;
        if g.open {
            g.saved = load();
        }
        cx.notify();
    }

    /// Where `p` falls along the bar, 0 to 1.
    fn bar_at(&self, p: Point<Pixels>) -> f32 {
        let b = self.gradient.bar.get();
        (f32::from(p.x - b.origin.x) / f32::from(b.size.width).max(1.0)).clamp(0.0, 1.0)
    }

    /// Follows a drag of key `i`.
    pub(crate) fn gradient_drag(&mut self, i: usize, p: Point<Pixels>, cx: &mut Context<Self>) {
        let at = self.bar_at(p);
        let j = self.gradient.gradient.move_key(i, at);
        self.gradient.chosen = j;
        if j != i {
            self.drag = Some(Drag::GradientKey(j));
        }
        cx.notify();
    }

    /// The typed position of the chosen key, in percent.
    pub(crate) fn gradient_typed(&mut self, text: &str, cx: &mut Context<Self>) {
        match text.trim().trim_end_matches('%').parse::<f32>() {
            Ok(v) if v.is_finite() => {
                let g = &mut self.gradient;
                g.chosen = g.gradient.move_key(g.chosen, v / 100.0);
            }
            _ => self.notice = Some(tr("not a number").to_owned().into()),
        }
        cx.notify();
    }

    /// Keeps the gradient under `name`, replacing one of the same name.
    pub(crate) fn save_gradient(&mut self, name: &str, cx: &mut Context<Self>) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let g = &mut self.gradient;
        g.saved.retain(|(n, _)| n != name);
        g.saved.push((name.to_owned(), g.gradient.clone()));
        if let Err(e) = save(&g.saved) {
            self.notice = Some(e.into());
        }
        cx.notify();
    }

    /// The editor, when open.
    pub(crate) fn gradient_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let e = &self.gradient;
        if !e.open {
            return None;
        }
        let g = &e.gradient;
        let steps = 24;
        let seen = e.bar.clone();
        let bar = div()
            .id("gradient-bar")
            .relative()
            .h(px(22.0))
            .w_full()
            .flex()
            .border_1()
            .border_color(t.border)
            .on_click(cx.listener(|s, ev: &gpui::ClickEvent, _, cx| {
                if ev.click_count() == 2 {
                    let at = s.bar_at(ev.position());
                    let c = s.tools.fg;
                    s.gradient.gradient.add(Key::new(at, c));
                    s.gradient.chosen = s
                        .gradient
                        .gradient
                        .keys()
                        .iter()
                        .position(|k| k.at == at && k.color == c)
                        .unwrap_or(0);
                    cx.notify();
                }
            }))
            .child(
                gpui::canvas(move |b, _, _| seen.set(b), |_, (), _, _| {})
                    .absolute()
                    .size_full(),
            )
            .children((0..steps).map(|i| {
                let a = g.at(i as f32 / steps as f32);
                let b = g.at((i + 1) as f32 / steps as f32);
                div().h_full().flex_1().bg(linear_gradient(
                    90.0,
                    linear_color_stop(rgba(a), 0.0),
                    linear_color_stop(rgba(b), 1.0),
                ))
            }))
            .children(g.keys().iter().enumerate().map(|(i, k)| {
                div()
                    .id(("gradient-key", i))
                    .absolute()
                    .left(gpui::relative(k.at))
                    .top(px(-4.0))
                    .ml(px(-5.0))
                    .w(px(10.0))
                    .h(px(28.0))
                    .rounded(px(2.0))
                    .border_2()
                    .border_color(if i == e.chosen { t.accent } else { t.text })
                    .bg(rgba(k.color))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.gradient.chosen = i;
                            s.drag = Some(Drag::GradientKey(i));
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.gradient.gradient.remove(i);
                            s.gradient.chosen = 0;
                            cx.notify();
                        }),
                    )
            }));
        let chosen = g.keys().get(e.chosen).copied();
        let at = chosen.map_or(0.0, |k| k.at);
        let position = self.field_view(Target::GradientAt, t).unwrap_or_else(|| {
            let text = format!("{:.0}", at * 100.0);
            div()
                .id("gradient-at")
                .px_1()
                .rounded(px(3.0))
                .text_color(t.text)
                .hover(|d| d.bg(t.elevated))
                .on_click(
                    cx.listener(move |s, _, _, cx| s.open_field(Target::GradientAt, &text, cx)),
                )
                .child(format!("{:.0}%", at * 100.0))
                .into_any_element()
        });
        let key_row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(div().text_color(t.muted).child(tr("key at").to_owned()))
            .child(position)
            .child(
                form::button("gradient-key-fg", tr("take the foreground").to_owned(), t).on_click(
                    cx.listener(|s, _, _, cx| {
                        let (i, c) = (s.gradient.chosen, s.tools.fg);
                        s.gradient.gradient.recolor(i, c);
                        cx.notify();
                    }),
                ),
            )
            .children(Ease::ALL.into_iter().enumerate().map(|(n, ease)| {
                let label = [
                    mark("even"),
                    mark("smooth"),
                    mark("ease in"),
                    mark("ease out"),
                    mark("step"),
                ][n];
                form::chip(
                    ("gradient-ease", n),
                    tr(label).to_owned(),
                    chosen.is_some_and(|k| k.ease == ease),
                    t,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    let i = s.gradient.chosen;
                    s.gradient.gradient.set_ease(i, ease);
                    cx.notify();
                }))
            }));
        let spaces = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(SPACES.iter().enumerate().map(|(n, &(sp, label))| {
                form::chip(
                    ("gradient-space", n),
                    tr(label).to_owned(),
                    g.space == sp,
                    t,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.gradient.gradient.space = sp;
                    cx.notify();
                }))
            }));
        let saved = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(e.saved.iter().enumerate().map(|(n, (name, kept))| {
                let kept = kept.clone();
                form::chip(("gradient-saved", n), name.clone(), *g == kept, t).on_click(
                    cx.listener(move |s, _, _, cx| {
                        s.gradient.gradient = kept.clone();
                        s.gradient.chosen = 0;
                        cx.notify();
                    }),
                )
            }))
            .child(self.field_view(Target::GradientName, t).unwrap_or_else(|| {
                form::button("gradient-save", tr("save as...").to_owned(), t)
                    .on_click(cx.listener(|s, _, _, cx| s.open_field(Target::GradientName, "", cx)))
                    .into_any_element()
            }));
        Some(
            panel("gradient-editor", tr("gradient").to_owned(), 340.0, t)
                .child(div().text_color(t.muted).child(
                    tr("drag a key, double click to add one, right click to remove it").to_owned(),
                ))
                .child(div().px(px(6.0)).py(px(5.0)).child(bar))
                .child(key_row)
                .child(spaces)
                .child(saved)
                .child(
                    form::button("gradient-close", tr("close").to_owned(), t)
                        .on_click(cx.listener(|s, _, _, cx| s.toggle_gradient_editor(cx))),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradients_round_trip_through_json() {
        let mut g = Gradient::new(vec![
            Key::new(0.0, [1, 2, 3, 4]),
            Key::new(0.7, [200, 100, 50, 255]),
        ]);
        g.space = Space::Lch(Hue::Long);
        g.set_ease(0, Ease::Step);
        assert_eq!(from_json(&to_json(&g)), Some(g));
        assert_eq!(from_json(&json!({"keys": []})), None);
        let odd =
            from_json(&json!({"keys": [{"at": 2.0, "color": [1, 2, 3, 4]}], "space": "nope"}))
                .unwrap();
        assert_eq!(odd.keys()[0].at, 1.0);
        assert_eq!(odd.space, Space::Rgb);
    }
}
