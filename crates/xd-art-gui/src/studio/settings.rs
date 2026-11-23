//! The preferences dialog (Ctrl+,): how Studio behaves, takes input and uses memory.
//!
//! Theme, language and reduced motion are the app's, shared with Convert, so Studio
//! asks the shell to change them. The rest lives in Studio's preferences.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette, Theme, Variant};

use super::Studio;

/// Studio's own settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Keep a backup copy of each changed document now and then.
    pub autosave: bool,
    /// Minutes between backups.
    pub autosave_minutes: u8,
    /// Undo steps kept per document.
    pub undo_steps: u16,
    /// Memory the undo steps of one document may take, in MiB.
    pub undo_mib: u16,
    /// Zoom steps per wheel notch.
    pub zoom_notch: u8,
    /// Threads for conversions started from Studio; 0 uses every core.
    pub threads: u8,
    /// Keep undone steps as branches instead of dropping them on a new change. Stored
    /// after the recent files, not in [`Settings::encode`], so older files still read.
    pub history_tree: bool,
    /// The wheel moves the view and Ctrl and the wheel zoom, instead of the other way
    /// round. Stored with `history_tree`, like the next two.
    pub wheel_scrolls: bool,
    /// Zoom around the middle of the view instead of the pointer.
    pub zoom_from_middle: bool,
    /// Turn the wheel's directions around.
    pub invert_wheel: bool,
    /// Zoom steps glide in 100 ms instead of jumping, unless motion is reduced.
    pub smooth_zoom: bool,
    /// How far the wheel scrolls, 1 to 4 times its own distance. Stored after the
    /// checkerboard.
    pub scroll_speed: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            autosave: true,
            autosave_minutes: 2,
            undo_steps: 500,
            undo_mib: 256,
            zoom_notch: 1,
            threads: 0,
            history_tree: false,
            wheel_scrolls: false,
            zoom_from_middle: false,
            invert_wheel: false,
            smooth_zoom: false,
            scroll_speed: 1,
        }
    }
}

impl Settings {
    /// Bytes size of [`Settings::encode`].
    pub const BYTES: usize = 8;

    /// The settings as bytes for the preferences block.
    #[must_use]
    pub fn encode(&self) -> [u8; Self::BYTES] {
        let s = self.undo_steps.to_le_bytes();
        let m = self.undo_mib.to_le_bytes();
        [
            u8::from(self.autosave),
            self.autosave_minutes,
            s[0],
            s[1],
            m[0],
            m[1],
            self.zoom_notch,
            self.threads,
        ]
    }

    /// Settings from bytes, each value kept in range.
    #[must_use]
    pub fn decode(b: &[u8]) -> Option<Self> {
        let b: [u8; Self::BYTES] = b.get(..Self::BYTES)?.try_into().ok()?;
        Some(Self {
            autosave: b[0] != 0,
            autosave_minutes: b[1].clamp(1, 60),
            undo_steps: u16::from_le_bytes([b[2], b[3]]).clamp(10, 5000),
            undo_mib: u16::from_le_bytes([b[4], b[5]]).clamp(16, 4096),
            zoom_notch: b[6].clamp(1, 4),
            threads: b[7].min(64),
            ..Self::default()
        })
    }

    /// Bytes the undo history of one document may take.
    #[must_use]
    pub fn undo_bytes(&self) -> usize {
        usize::from(self.undo_mib) << 20
    }
}

/// A change to the app's own settings, which the shell carries out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppChange {
    /// The next dark theme.
    Theme(Variant),
    /// Another interface language.
    Language(xd_art_text::Lang),
    /// Transitions on or off.
    ReducedMotion(bool),
}

impl gpui::EventEmitter<AppChange> for Studio {}

/// What a row's buttons change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Knob {
    Autosave,
    Minutes,
    Steps,
    Memory,
    Notch,
    Threads,
    Tree,
    WheelScrolls,
    ZoomMiddle,
    Invert,
    ScrollSpeed,
    Smooth,
}

/// `s` with `knob` stepped up or down.
fn step(s: Settings, knob: Knob, up: bool) -> Settings {
    let d = |v: i32, by: i32, lo: i32, hi: i32| (v + if up { by } else { -by }).clamp(lo, hi);
    match knob {
        Knob::Autosave => Settings {
            autosave: !s.autosave,
            ..s
        },
        Knob::Minutes => Settings {
            autosave_minutes: d(s.autosave_minutes.into(), 1, 1, 60) as u8,
            ..s
        },
        Knob::Steps => Settings {
            undo_steps: d(s.undo_steps.into(), 50, 50, 5000) as u16,
            ..s
        },
        Knob::Memory => Settings {
            undo_mib: d(s.undo_mib.into(), 64, 64, 4096) as u16,
            ..s
        },
        Knob::Notch => Settings {
            zoom_notch: d(s.zoom_notch.into(), 1, 1, 4) as u8,
            ..s
        },
        Knob::Threads => Settings {
            threads: d(s.threads.into(), 1, 0, 64) as u8,
            ..s
        },
        Knob::Tree => Settings {
            history_tree: !s.history_tree,
            ..s
        },
        Knob::WheelScrolls => Settings {
            wheel_scrolls: !s.wheel_scrolls,
            ..s
        },
        Knob::ZoomMiddle => Settings {
            zoom_from_middle: !s.zoom_from_middle,
            ..s
        },
        Knob::Invert => Settings {
            invert_wheel: !s.invert_wheel,
            ..s
        },
        Knob::Smooth => Settings {
            smooth_zoom: !s.smooth_zoom,
            ..s
        },
        Knob::ScrollSpeed => Settings {
            scroll_speed: d(s.scroll_speed.into(), 1, 1, 4) as u8,
            ..s
        },
    }
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_open = !self.settings_open;
        cx.notify();
    }

    /// Uses the settings: undo limits on every open document, then saves them.
    pub(crate) fn apply_settings(&mut self, cx: &mut Context<Self>) {
        let s = self.prefs.settings;
        for d in &mut self.docs {
            d.sprite
                .set_history_limits(usize::from(s.undo_steps), s.undo_bytes());
            d.sprite.set_history_tree(s.history_tree);
        }
        self.store(cx);
    }

    /// The dialog.
    pub(crate) fn settings_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.settings_open {
            return None;
        }
        let s = self.prefs.settings;
        let section = |title: &'static str| {
            div()
                .mt_2()
                .text_size(theme::size::title())
                .text_color(t.text)
                .child(tr(title).to_owned())
        };
        let button = |id: (&'static str, usize), text: String| {
            div()
                .id(id)
                .px_2()
                .rounded(px(3.0))
                .border_1()
                .border_color(t.border)
                .text_color(t.text)
                .hover(|d| d.bg(t.elevated))
                .child(text)
        };
        let row = |label: &'static str, value: String, knob: Knob, k: usize| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .text_color(t.muted)
                        .child(tr(label).to_owned()),
                )
                .child(button(("set-less", k), "-".into()).on_click(cx.listener(
                    move |st, _, _, cx| {
                        st.prefs.settings = step(st.prefs.settings, knob, false);
                        st.apply_settings(cx);
                    },
                )))
                .child(
                    div()
                        .min_w(px(80.0))
                        .flex()
                        .justify_center()
                        .font(theme::number_font())
                        .child(value),
                )
                .child(button(("set-more", k), "+".into()).on_click(cx.listener(
                    move |st, _, _, cx| {
                        st.prefs.settings = step(st.prefs.settings, knob, true);
                        st.apply_settings(cx);
                    },
                )))
        };
        let choice = |label: &'static str, value: String, k: usize| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .text_color(t.muted)
                        .child(tr(label).to_owned()),
                )
                .child(button(("set-choice", k), value))
        };
        // A switch with a line saying what it does.
        let switch = |label: &'static str, hint: &'static str, on: bool, knob: Knob, k: usize| {
            div()
                .flex()
                .flex_col()
                .child(
                    choice(label, tr(if on { "on" } else { "off" }).to_owned(), k).on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |st, _, _, cx| {
                            st.prefs.settings = step(st.prefs.settings, knob, true);
                            st.apply_settings(cx);
                        }),
                    ),
                )
                .child(div().pl_2().text_color(t.muted).child(tr(hint).to_owned()))
        };
        let variant = Theme::get(cx).variant;
        let lang = xd_art_text::current();
        let reduced = self.reduced_motion;
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-230.0))
                .w(px(460.0))
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::small())
                .text_color(t.text)
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(
                            div()
                                .text_size(theme::size::large())
                                .child(tr("Preferences").to_owned()),
                        )
                        .child(
                            button(("set-close", 0), tr("close").to_owned())
                                .on_click(cx.listener(|st, _, _, cx| st.toggle_settings(cx))),
                        ),
                )
                .child(section(mark("Behavior")))
                .child(
                    choice(
                        mark("back up changed documents"),
                        tr(if s.autosave { "on" } else { "off" }).to_owned(),
                        0,
                    )
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|st, _, _, cx| {
                            st.prefs.settings = step(st.prefs.settings, Knob::Autosave, true);
                            st.apply_settings(cx);
                        }),
                    ),
                )
                .child(row(
                    mark("minutes between backups"),
                    s.autosave_minutes.to_string(),
                    Knob::Minutes,
                    1,
                ))
                .child(row(
                    mark("undo steps"),
                    s.undo_steps.to_string(),
                    Knob::Steps,
                    2,
                ))
                .child(
                    choice(
                        mark("keep undone steps as branches"),
                        tr(if s.history_tree { "on" } else { "off" }).to_owned(),
                        10,
                    )
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|st, _, _, cx| {
                            st.prefs.settings = step(st.prefs.settings, Knob::Tree, true);
                            st.apply_settings(cx);
                        }),
                    ),
                )
                .child(
                    choice(mark("language"), lang.name().to_owned(), 3).on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |_, _, _, cx| {
                            let all = xd_art_text::Lang::ALL;
                            let at = all.iter().position(|l| *l == lang).unwrap_or(0);
                            cx.emit(AppChange::Language(all[(at + 1) % all.len()]));
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    choice(mark("theme"), tr(variant.name()).to_owned(), 4).on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |_, _, _, cx| {
                            let next = Variant::from_index(
                                (variant.index() + 1) % Variant::ALL.len() as u8,
                            );
                            cx.emit(AppChange::Theme(next));
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    choice(
                        mark("animations"),
                        tr(if reduced { "off" } else { "on" }).to_owned(),
                        5,
                    )
                    .on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(move |st, _, _, cx| {
                            st.reduced_motion = !reduced;
                            cx.emit(AppChange::ReducedMotion(!reduced));
                            cx.notify();
                        }),
                    ),
                )
                .child(section(mark("Input")))
                .child(row(
                    mark("zoom steps per wheel notch"),
                    s.zoom_notch.to_string(),
                    Knob::Notch,
                    6,
                ))
                .child(switch(
                    mark("the wheel scrolls"),
                    mark("the wheel moves the view; Ctrl and the wheel zoom"),
                    s.wheel_scrolls,
                    Knob::WheelScrolls,
                    11,
                ))
                .child(switch(
                    mark("zoom from the middle"),
                    mark("zooming keeps the middle of the view still, not the pointer"),
                    s.zoom_from_middle,
                    Knob::ZoomMiddle,
                    12,
                ))
                .child(switch(
                    mark("invert the wheel"),
                    mark("both directions of the wheel turn around"),
                    s.invert_wheel,
                    Knob::Invert,
                    13,
                ))
                .child(switch(
                    mark("smooth zoom"),
                    mark(
                        "each zoom step glides for a tenth of a second; never with animations off",
                    ),
                    s.smooth_zoom,
                    Knob::Smooth,
                    15,
                ))
                .child(row(
                    mark("scroll speed"),
                    format!("{}x", s.scroll_speed),
                    Knob::ScrollSpeed,
                    14,
                ))
                .child(
                    div().text_color(t.muted).child(
                        tr(mark(
                            "Ctrl and a drag with Space or the middle button zoom smoothly",
                        ))
                        .to_owned(),
                    ),
                )
                .child(
                    choice(mark("shortcuts"), tr("change").to_owned(), 7).on_mouse_down(
                        gpui::MouseButton::Left,
                        cx.listener(|st, _, _, cx| {
                            st.settings_open = false;
                            st.toggle_key_editor(cx);
                        }),
                    ),
                )
                .child(section(mark("Performance")))
                .child(row(
                    mark("undo memory per document"),
                    fill(tr("{0} MiB"), &[&s.undo_mib]),
                    Knob::Memory,
                    8,
                ))
                .child(row(
                    mark("threads for conversions"),
                    if s.threads == 0 {
                        tr("all cores").to_owned()
                    } else {
                        s.threads.to_string()
                    },
                    Knob::Threads,
                    9,
                ))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_stay_in_range() {
        let s = Settings {
            autosave: false,
            autosave_minutes: 9,
            undo_steps: 1234,
            undo_mib: 512,
            zoom_notch: 3,
            threads: 4,
            ..Settings::default()
        };
        assert_eq!(Settings::decode(&s.encode()), Some(s));
        assert_eq!(
            Settings::decode(&[1, 0, 0, 0, 0, 0, 99, 200])
                .unwrap()
                .zoom_notch,
            4
        );
        assert!(Settings::decode(&[1, 2]).is_none());
        assert_eq!(Settings::default().undo_bytes(), 256 << 20);
    }

    #[test]
    fn steps_clamp() {
        let s = Settings::default();
        assert_eq!(step(s, Knob::Steps, false).undo_steps, 450);
        assert_eq!(step(s, Knob::Threads, false).threads, 0);
        assert_eq!(step(s, Knob::Notch, true).zoom_notch, 2);
        assert!(!step(s, Knob::Autosave, true).autosave);
        assert!(step(s, Knob::Tree, true).history_tree);
    }
}
