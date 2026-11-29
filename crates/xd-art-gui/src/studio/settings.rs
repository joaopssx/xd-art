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
    /// Interface text size in percent, one of `theme::size::SCALES`. Stored after the
    /// modes.
    pub text_scale: u8,
    /// Zoom steps and fitting keep sprite pixels on whole device pixels. Stored with
    /// `history_tree`.
    pub device_pixels: bool,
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
            text_scale: 100,
            device_pixels: true,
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

/// What one preference changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Knob {
    /// Backups on or off.
    Autosave,
    /// Minutes between backups.
    Minutes,
    /// Undo steps.
    Steps,
    /// Undo memory.
    Memory,
    /// Zoom steps per wheel notch.
    Notch,
    /// Threads for conversions.
    Threads,
    /// Undone steps kept as branches.
    Tree,
    /// The wheel scrolls.
    WheelScrolls,
    /// Zoom from the middle.
    ZoomMiddle,
    /// The wheel turned around.
    Invert,
    /// Scroll speed.
    ScrollSpeed,
    /// Smooth zoom.
    Smooth,
    /// Interface text size.
    TextScale,
    /// Sprite pixels on whole device pixels.
    DevicePixels,
    /// The app's language, shared with Convert.
    Language,
    /// The app's theme, shared with Convert.
    Theme,
    /// Transitions, shared with Convert.
    Animations,
    /// Opens the shortcut editor.
    Shortcuts,
    /// The automation server, for this session.
    Automation,
    /// Button `i` of the color window's row shown or not.
    ColorButton(u8),
}

/// The groups the preferences are shown in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    /// Backups.
    General,
    /// Undo.
    Undo,
    /// The canvas: wheel and zoom.
    Editor,
    /// Shortcuts.
    Tools,
    /// Look and language.
    Look,
    /// Memory and threads.
    Performance,
    /// Not settled yet.
    Experimental,
}

impl Section {
    /// Every section, in the order shown.
    pub const ALL: [Self; 7] = [
        Self::General,
        Self::Undo,
        Self::Editor,
        Self::Tools,
        Self::Look,
        Self::Performance,
        Self::Experimental,
    ];

    /// Its title.
    #[must_use]
    pub fn title(self) -> &'static str {
        match self {
            Self::General => mark("General"),
            Self::Undo => mark("Undo"),
            Self::Editor => mark("Editor"),
            Self::Tools => mark("Tools"),
            Self::Look => mark("Theme and language"),
            Self::Performance => mark("Performance"),
            Self::Experimental => mark("Experimental"),
        }
    }
}

/// One line of the preferences: where it is, what it says, what it changes.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    /// Its section.
    pub section: Section,
    /// Its name.
    pub label: &'static str,
    /// One line on what it does.
    pub hint: &'static str,
    /// What it changes.
    pub knob: Knob,
}

const fn item(section: Section, label: &'static str, hint: &'static str, knob: Knob) -> Item {
    Item {
        section,
        label,
        hint,
        knob,
    }
}

/// Every preference, in the order shown.
pub const ITEMS: [Item; 24] = [
    item(
        Section::General,
        mark("back up changed documents"),
        mark("a copy of each changed document is kept now and then, for after a crash"),
        Knob::Autosave,
    ),
    item(
        Section::General,
        mark("minutes between backups"),
        mark("how often those copies are made"),
        Knob::Minutes,
    ),
    item(
        Section::Undo,
        mark("undo steps"),
        mark("how many steps each document keeps"),
        Knob::Steps,
    ),
    item(
        Section::Undo,
        mark("undo memory per document"),
        mark("the most memory one document's steps may take; the oldest go first"),
        Knob::Memory,
    ),
    item(
        Section::Editor,
        mark("zoom steps per wheel notch"),
        mark("how far one notch of the wheel zooms"),
        Knob::Notch,
    ),
    item(
        Section::Editor,
        mark("the wheel scrolls"),
        mark("the wheel moves the view; Ctrl and the wheel zoom"),
        Knob::WheelScrolls,
    ),
    item(
        Section::Editor,
        mark("zoom from the middle"),
        mark("zooming keeps the middle of the view still, not the pointer"),
        Knob::ZoomMiddle,
    ),
    item(
        Section::Editor,
        mark("invert the wheel"),
        mark("both directions of the wheel turn around"),
        Knob::Invert,
    ),
    item(
        Section::Editor,
        mark("smooth zoom"),
        mark("each zoom step glides for a tenth of a second; never with animations off"),
        Knob::Smooth,
    ),
    item(
        Section::Editor,
        mark("whole screen pixels"),
        mark(
            "on screens that scale, zoom keeps each sprite pixel on whole screen pixels, so it stays sharp",
        ),
        Knob::DevicePixels,
    ),
    item(
        Section::Editor,
        mark("scroll speed"),
        mark("how far the wheel moves the view"),
        Knob::ScrollSpeed,
    ),
    item(
        Section::Tools,
        mark("shortcuts"),
        mark("every action's keys, to see and change"),
        Knob::Shortcuts,
    ),
    item(
        Section::Look,
        mark("language"),
        mark("the language of Studio and Convert"),
        Knob::Language,
    ),
    item(
        Section::Look,
        mark("theme"),
        mark("all of them dark"),
        Knob::Theme,
    ),
    item(
        Section::Look,
        mark("text size"),
        mark("the size of all the interface's text; boxes keep their size"),
        Knob::TextScale,
    ),
    item(
        Section::Look,
        mark("animations"),
        mark("moving selection edges and smooth zoom"),
        Knob::Animations,
    ),
    item(
        Section::Performance,
        mark("threads for conversions"),
        mark("for generating from images; all cores is fastest"),
        Knob::Threads,
    ),
    item(
        Section::Experimental,
        mark("keep undone steps as branches"),
        mark("undoing and then changing keeps the undone steps as a branch of the history"),
        Knob::Tree,
    ),
    item(
        Section::Experimental,
        mark("automation server"),
        mark(
            "lets programs on this computer drive Studio, with a key; off again when Studio closes",
        ),
        Knob::Automation,
    ),
    item(
        Section::Look,
        mark("color window: foreground button"),
        mark("a button that makes the window's color the foreground"),
        Knob::ColorButton(0),
    ),
    item(
        Section::Look,
        mark("color window: background button"),
        mark("a button that makes the window's color the background"),
        Knob::ColorButton(1),
    ),
    item(
        Section::Look,
        mark("color window: palette button"),
        mark("a button that adds the window's color to the palette"),
        Knob::ColorButton(2),
    ),
    item(
        Section::Look,
        mark("color window: pick button"),
        mark("a button that switches to the color picking tool"),
        Knob::ColorButton(3),
    ),
    item(
        Section::Look,
        mark("color window: ramps button"),
        mark("a button that shows the ramps and wheels"),
        Knob::ColorButton(4),
    ),
];

impl Knob {
    /// Whether a click turns it on or off, rather than stepping it.
    #[must_use]
    pub fn switch(self) -> bool {
        matches!(
            self,
            Self::Autosave
                | Self::Tree
                | Self::WheelScrolls
                | Self::ZoomMiddle
                | Self::Invert
                | Self::Smooth
                | Self::DevicePixels
        )
    }

    /// Whether it lives in Studio's own settings (the others belong to the app).
    #[must_use]
    pub fn own(self) -> bool {
        !matches!(
            self,
            Self::Language
                | Self::Theme
                | Self::Animations
                | Self::Shortcuts
                | Self::Automation
                | Self::ColorButton(_)
        )
    }
}

/// The value of one of Studio's own preferences as shown.
#[must_use]
pub fn value(s: &Settings, knob: Knob) -> String {
    let on = |b: bool| tr(if b { "on" } else { "off" }).to_owned();
    match knob {
        Knob::Autosave => on(s.autosave),
        Knob::Minutes => s.autosave_minutes.to_string(),
        Knob::Steps => s.undo_steps.to_string(),
        Knob::Memory => fill(tr("{0} MiB"), &[&s.undo_mib]),
        Knob::Notch => s.zoom_notch.to_string(),
        Knob::Threads => {
            if s.threads == 0 {
                tr("all cores").to_owned()
            } else {
                s.threads.to_string()
            }
        }
        Knob::Tree => on(s.history_tree),
        Knob::WheelScrolls => on(s.wheel_scrolls),
        Knob::ZoomMiddle => on(s.zoom_from_middle),
        Knob::Invert => on(s.invert_wheel),
        Knob::Smooth => on(s.smooth_zoom),
        Knob::ScrollSpeed => format!("{}x", s.scroll_speed),
        Knob::TextScale => format!("{}%", s.text_scale),
        Knob::DevicePixels => on(s.device_pixels),
        Knob::Language
        | Knob::Theme
        | Knob::Animations
        | Knob::Shortcuts
        | Knob::Automation
        | Knob::ColorButton(_) => String::new(),
    }
}

/// `s` with `knob` back at its default.
#[must_use]
pub fn reset(s: Settings, knob: Knob) -> Settings {
    let d = Settings::default();
    match knob {
        Knob::Autosave => Settings {
            autosave: d.autosave,
            ..s
        },
        Knob::Minutes => Settings {
            autosave_minutes: d.autosave_minutes,
            ..s
        },
        Knob::Steps => Settings {
            undo_steps: d.undo_steps,
            ..s
        },
        Knob::Memory => Settings {
            undo_mib: d.undo_mib,
            ..s
        },
        Knob::Notch => Settings {
            zoom_notch: d.zoom_notch,
            ..s
        },
        Knob::Threads => Settings {
            threads: d.threads,
            ..s
        },
        Knob::Tree => Settings {
            history_tree: d.history_tree,
            ..s
        },
        Knob::WheelScrolls => Settings {
            wheel_scrolls: d.wheel_scrolls,
            ..s
        },
        Knob::ZoomMiddle => Settings {
            zoom_from_middle: d.zoom_from_middle,
            ..s
        },
        Knob::Invert => Settings {
            invert_wheel: d.invert_wheel,
            ..s
        },
        Knob::Smooth => Settings {
            smooth_zoom: d.smooth_zoom,
            ..s
        },
        Knob::ScrollSpeed => Settings {
            scroll_speed: d.scroll_speed,
            ..s
        },
        Knob::TextScale => Settings {
            text_scale: d.text_scale,
            ..s
        },
        Knob::DevicePixels => Settings {
            device_pixels: d.device_pixels,
            ..s
        },
        Knob::Language
        | Knob::Theme
        | Knob::Animations
        | Knob::Shortcuts
        | Knob::Automation
        | Knob::ColorButton(_) => s,
    }
}

/// Whether `knob` is at its default in `s`.
#[must_use]
pub fn is_default(s: &Settings, knob: Knob) -> bool {
    reset(*s, knob) == *s
}

/// The preferences whose name or explanation holds `query`, any case, in its words.
#[must_use]
pub fn matching(query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    (0..ITEMS.len())
        .filter(|&i| {
            q.is_empty()
                || [ITEMS[i].label, ITEMS[i].hint]
                    .iter()
                    .any(|t| t.contains(&q) || tr(t).to_lowercase().contains(&q))
        })
        .collect()
}

/// `s` with `knob` stepped up or down, or turned around for a switch. The app's own
/// preferences are not in [`Settings`] and leave it as it is.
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
        Knob::DevicePixels => Settings {
            device_pixels: !s.device_pixels,
            ..s
        },
        Knob::TextScale => {
            let all = xd_art_ui::theme::size::SCALES;
            let at = all
                .iter()
                .position(|&p| p == u32::from(s.text_scale))
                .unwrap_or(0) as i32;
            let i = (at + if up { 1 } else { -1 }).clamp(0, all.len() as i32 - 1) as usize;
            Settings {
                text_scale: all[i] as u8,
                ..s
            }
        }
        Knob::Language
        | Knob::Theme
        | Knob::Animations
        | Knob::Shortcuts
        | Knob::Automation
        | Knob::ColorButton(_) => s,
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
        xd_art_ui::theme::size::set_scale(u32::from(s.text_scale));
        for d in &mut self.docs {
            d.sprite
                .set_history_limits(usize::from(s.undo_steps), s.undo_bytes());
            d.sprite.set_history_tree(s.history_tree);
        }
        self.store(cx);
    }

    /// What a click on `knob`'s control does, `up` for its plus side.
    fn press_knob(&mut self, knob: Knob, up: bool, cx: &mut Context<Self>) {
        match knob {
            Knob::Language => {
                // The built-in languages, then the language files, listed only now.
                let all = xd_art_text::Lang::ALL;
                let files = super::languages::list();
                let at = match &self.prefs.lang_file {
                    Some(n) => all.len() + files.iter().position(|f| f == n).unwrap_or(0),
                    None => all
                        .iter()
                        .position(|l| *l == xd_art_text::current())
                        .unwrap_or(0),
                };
                let next = (at + 1) % (all.len() + files.len());
                if next < all.len() {
                    self.prefs.lang_file = None;
                    cx.emit(AppChange::Language(all[next]));
                } else {
                    let name = files[next - all.len()].clone();
                    match super::languages::use_file(&name) {
                        Ok(()) => self.prefs.lang_file = Some(name),
                        Err(e) => self.notice = Some(e.into()),
                    }
                }
                self.store(cx);
            }
            Knob::Theme => {
                // The built-in themes, then the theme files, listed only now.
                let files = super::themes::list();
                let at = match &self.prefs.theme_file {
                    Some(n) => Variant::ALL.len() + files.iter().position(|f| f == n).unwrap_or(0),
                    None => usize::from(Theme::get(cx).variant.index()),
                };
                let next = (at + 1) % (Variant::ALL.len() + files.len());
                if next < Variant::ALL.len() {
                    self.prefs.theme_file = None;
                    xd_art_ui::theme::set_ui_family(None);
                    cx.emit(AppChange::Theme(Variant::ALL[next]));
                } else {
                    let name = files[next - Variant::ALL.len()].clone();
                    match super::themes::load(&name) {
                        Ok(t) => {
                            if let Some(w) = super::themes::apply(&t, cx) {
                                self.notice = Some(w.into());
                            }
                            self.prefs.theme_file = Some(name);
                        }
                        Err(e) => self.notice = Some(e.into()),
                    }
                }
                self.store(cx);
            }
            Knob::Animations => {
                self.reduced_motion = !self.reduced_motion;
                cx.emit(AppChange::ReducedMotion(self.reduced_motion));
                cx.notify();
            }
            Knob::Shortcuts => {
                self.settings_open = false;
                self.toggle_key_editor(cx);
            }
            Knob::Automation => self.toggle_automation(cx),
            Knob::ColorButton(i) => {
                if let Some(&b) = super::colorwin::Button::ALL.get(usize::from(i)) {
                    let w = &mut self.prefs.colorwin;
                    w.show(b, !w.shows(b));
                }
                self.store(cx);
            }
            _ => {
                self.prefs.settings = step(self.prefs.settings, knob, up);
                self.apply_settings(cx);
            }
        }
    }

    /// The dialog: each section with its preferences, each with a line on what it does.
    pub(crate) fn settings_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.settings_open {
            return None;
        }
        let s = self.prefs.settings;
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
        let variant = Theme::get(cx).variant;
        let lang = xd_art_text::current();
        let shown = |knob: Knob| match knob {
            Knob::Language => {
                xd_art_text::file().map_or_else(|| lang.name().to_owned(), |f| f.name.to_owned())
            }
            Knob::Theme => self
                .prefs
                .theme_file
                .clone()
                .unwrap_or_else(|| tr(variant.name()).to_owned()),
            Knob::Animations => tr(if self.reduced_motion { "off" } else { "on" }).to_owned(),
            Knob::Shortcuts => tr("change").to_owned(),
            Knob::ColorButton(i) => {
                let on = super::colorwin::Button::ALL
                    .get(usize::from(i))
                    .is_some_and(|&b| self.prefs.colorwin.shows(b));
                tr(if on { "on" } else { "off" }).to_owned()
            }
            Knob::Automation => tr(if self.automation.is_some() {
                "on"
            } else {
                "off"
            })
            .to_owned(),
            k => value(&s, k),
        };
        let line =
            |k: usize, it: &Item| {
                let knob = it.knob;
                let control =
                    if knob.switch() || !knob.own() {
                        div().child(button(("set-choice", k), shown(knob)).on_click(
                            cx.listener(move |st, _, _, cx| st.press_knob(knob, true, cx)),
                        ))
                    } else {
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(button(("set-less", k), "-".into()).on_click(
                                cx.listener(move |st, _, _, cx| st.press_knob(knob, false, cx)),
                            ))
                            .child(
                                div()
                                    .min_w(px(80.0))
                                    .flex()
                                    .justify_center()
                                    .font(theme::number_font())
                                    .child(shown(knob)),
                            )
                            .child(button(("set-more", k), "+".into()).on_click(
                                cx.listener(move |st, _, _, cx| st.press_knob(knob, true, cx)),
                            ))
                    };
                let changed = knob.own() && !is_default(&s, knob);
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(div().text_color(t.text).child(tr(it.label).to_owned()))
                            .child(div().text_color(t.muted).child(tr(it.hint).to_owned())),
                    )
                    .child(control)
                    .child(
                        div()
                            .id(("set-default", k))
                            .w(px(54.0))
                            .text_color(t.muted)
                            .when(changed, |d| {
                                d.hover(|d| d.text_color(t.text))
                                    .on_click(cx.listener(move |st, _, _, cx| {
                                        st.prefs.settings = reset(st.prefs.settings, knob);
                                        st.apply_settings(cx);
                                    }))
                                    .child(tr("default").to_owned())
                            }),
                    )
            };
        let query = match &self.field {
            Some(f) if f.target == super::field::Target::PrefSearch => f.text.clone(),
            _ => self.pref_query.clone(),
        };
        let found = matching(&query);
        let search = self
            .field_view(super::field::Target::PrefSearch, t)
            .unwrap_or_else(|| {
                let q = query.clone();
                div()
                    .id("settings-search")
                    .flex_1()
                    .px_1()
                    .h(px(20.0))
                    .rounded(px(3.0))
                    .border_1()
                    .border_color(t.border)
                    .text_color(if query.is_empty() { t.muted } else { t.text })
                    .on_click(cx.listener(move |st, _, _, cx| {
                        st.open_field(super::field::Target::PrefSearch, &q, cx);
                    }))
                    .child(if query.is_empty() {
                        tr(mark("search the preferences")).to_owned()
                    } else {
                        query.clone()
                    })
                    .into_any_element()
            });
        let reset_all =
            if self.pref_confirm {
                div()
                    .flex()
                    .gap_1()
                    .child(
                        div()
                            .text_color(t.danger)
                            .child(tr(mark("every preference to its default?")).to_owned()),
                    )
                    .child(button(("set-reset-yes", 0), tr("yes").to_owned()).on_click(
                        cx.listener(|st, _, _, cx| {
                            st.prefs.settings = Settings::default();
                            st.pref_confirm = false;
                            st.apply_settings(cx);
                        }),
                    ))
                    .child(
                        button(("set-reset-no", 0), tr("no").to_owned()).on_click(cx.listener(
                            |st, _, _, cx| {
                                st.pref_confirm = false;
                                cx.notify();
                            },
                        )),
                    )
            } else {
                div().child(
                    button(("set-reset-all", 0), tr(mark("reset all")).to_owned()).on_click(
                        cx.listener(|st, _, _, cx| {
                            st.pref_confirm = true;
                            cx.notify();
                        }),
                    ),
                )
            };
        let mut body = div()
            .id("settings-body")
            .flex()
            .flex_col()
            .gap_1()
            .overflow_y_scroll();
        if found.is_empty() {
            body = body.child(
                div()
                    .text_color(t.muted)
                    .child(tr(mark("nothing matches")).to_owned()),
            );
        }
        for sec in Section::ALL {
            let items: Vec<_> = ITEMS
                .iter()
                .enumerate()
                .filter(|(i, it)| it.section == sec && found.contains(i))
                .collect();
            if items.is_empty() {
                continue;
            }
            body = body.child(
                div()
                    .mt_2()
                    .text_size(theme::size::title())
                    .text_color(if sec == Section::Experimental {
                        t.danger
                    } else {
                        t.text
                    })
                    .child(tr(sec.title()).to_owned()),
            );
            for (k, it) in items {
                body = body.child(line(k, it));
            }
        }
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-250.0))
                .w(px(500.0))
                .max_h(px(600.0))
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
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(search)
                        .child(reset_all),
                )
                .child(body)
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
    fn every_preference_is_listed_once_with_a_valid_default() {
        let mut seen = std::collections::HashSet::new();
        let d = Settings::default();
        for it in ITEMS {
            assert!(seen.insert(it.knob), "{:?} twice", it.knob);
            assert!(!it.hint.is_empty() && !it.label.is_empty());
            if it.knob.own() {
                assert!(!value(&d, it.knob).is_empty(), "{:?}", it.knob);
                // Stepping both ways from the default stays readable and in range.
                for up in [false, true] {
                    let s = step(d, it.knob, up);
                    assert_eq!(
                        Settings::decode(&s.encode()).map(|x| x.encode()),
                        Some(s.encode())
                    );
                }
            }
        }
        for sec in Section::ALL {
            assert!(ITEMS.iter().any(|i| i.section == sec), "{sec:?} is empty");
        }
    }

    #[test]
    fn resets_and_search() {
        let d = Settings::default();
        for it in ITEMS {
            let moved = step(step(d, it.knob, true), it.knob, true);
            assert_eq!(reset(moved, it.knob), d, "{:?}", it.knob);
            assert!(is_default(&d, it.knob));
        }
        assert!(!is_default(&step(d, Knob::Steps, true), Knob::Steps));
        assert_eq!(matching("").len(), ITEMS.len());
        let wheel = matching("WHEEL");
        assert!(wheel.iter().all(|&i| {
            let it = ITEMS[i];
            it.label.contains("wheel") || it.hint.contains("wheel")
        }));
        assert!(wheel.len() >= 3);
        assert!(matching("no such preference").is_empty());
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
