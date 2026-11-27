//! The window's root view: it holds both modes and shows one of them.
//!
//! Convert and Studio are separate views that both stay alive once created, so switching
//! keeps whatever each one had open. Studio is only created the first time it is shown;
//! starting in Convert costs nothing for it.

use gpui::{App, Context, Entity, Window, div, prelude::*, px};
use xd_art_text::{mark, tr};
use xd_art_ui::theme::{self, Palette, Theme};

use crate::actions::{CONTEXT, Quit, SwitchMode};
use crate::app::Root;
use crate::studio::Studio;

/// The two modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Turn images into pixel art.
    #[default]
    Convert,
    /// Draw and animate sprites.
    Studio,
}

impl Mode {
    /// The other mode.
    pub fn other(self) -> Self {
        match self {
            Self::Convert => Self::Studio,
            Self::Studio => Self::Convert,
        }
    }
}

/// Holds both modes.
pub struct Shell {
    mode: Mode,
    convert: Entity<Root>,
    studio: Option<Entity<Studio>>,
    _prefs: Option<gpui::Subscription>,
    _app: Option<gpui::Subscription>,
    _gen: Option<gpui::Subscription>,
}

impl Shell {
    /// A shell showing Convert.
    pub fn new(convert: Entity<Root>) -> Self {
        Self {
            mode: Mode::Convert,
            convert,
            studio: None,
            _prefs: None,
            _app: None,
            _gen: None,
        }
    }

    /// The mode on screen.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Shows `mode` and gives it the keyboard.
    pub fn show(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        match mode {
            Mode::Convert => {
                let focus = self.convert.read(cx).focus_handle();
                window.focus(&focus);
            }
            Mode::Studio => {
                if self.studio.is_none() {
                    let saved = self.convert.read(cx).config.studio.clone();
                    let reduced = self.convert.read(cx).config.reduced_motion;
                    let studio = cx.new(|cx| {
                        let mut s = Studio::new(&saved, cx);
                        s.reduced_motion = reduced;
                        s
                    });
                    // Scripts that listen to events start only once Studio is on screen,
                    // so they never hold up its first frame.
                    let listening = studio.clone();
                    window.on_next_frame(move |_, cx| {
                        listening.update(cx, |s, cx| s.start_listeners(cx));
                    });
                    // Studio's preferences live in Convert's config file, which Convert
                    // writes.
                    self._prefs = Some(cx.subscribe(
                        &studio,
                        |shell, _, e: &crate::studio::PrefsChanged, cx| {
                            let bytes = e.0.clone();
                            shell.convert.update(cx, |root, cx| {
                                root.config.studio = bytes;
                                root.persist(cx);
                            });
                        },
                    ));
                    self._app = Some(cx.subscribe(
                        &studio,
                        |shell, _, e: &crate::studio::settings::AppChange, cx| {
                            shell.convert.update(cx, |root, cx| root.app_change(*e, cx));
                        },
                    ));
                    self._gen = Some(cx.subscribe(
                        &studio,
                        |shell, studio, _: &crate::studio::gendlg::WantConvertSettings, cx| {
                            let s = shell.convert.read(cx).settings.clone();
                            studio.update(cx, |st, cx| st.take_convert_settings(s, cx));
                        },
                    ));
                    self.studio = Some(studio);
                }
                let Some(studio) = &self.studio else { return };
                let focus = studio.read(cx).focus_handle();
                window.focus(&focus);
            }
        }
        cx.notify();
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match (self.mode, &self.studio) {
            (Mode::Studio, Some(studio)) => studio.clone().into_any_element(),
            _ => self.convert.clone().into_any_element(),
        };
        div()
            .key_context(CONTEXT)
            .on_action(cx.listener(|this, _: &SwitchMode, window, cx| {
                this.show(this.mode.other(), window, cx);
            }))
            // Convert handles quitting itself (it may be resident); this is for Studio.
            .on_action(|_: &Quit, _, cx| cx.quit())
            .size_full()
            .child(body)
    }
}

/// The two mode buttons for a mode's top bar. Clicking the mode that is not on screen
/// switches to it.
pub fn mode_switch(current: Mode, t: Palette) -> impl IntoElement {
    let tab = move |mode: Mode, label: &'static str| {
        let on = mode == current;
        div()
            .id(label)
            .px_2()
            .h(px(22.0))
            .flex()
            .items_center()
            .rounded(px(4.0))
            .text_size(theme::size::body())
            .text_color(if on { t.text } else { t.muted })
            .when(on, |d| d.bg(t.elevated))
            .when(!on, |d| {
                d.cursor_pointer()
                    .hover(|d| d.text_color(t.text))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(SwitchMode), cx))
            })
            .child(tr(label))
    };
    div()
        .flex()
        .gap_1()
        .p(px(2.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(t.border)
        .child(tab(Mode::Convert, mark("Convert")))
        .child(tab(Mode::Studio, mark("Studio")))
}

/// The theme colors, for views that only need them once per render.
pub fn colors(cx: &App) -> Palette {
    Theme::get(cx).c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_alternate() {
        assert_eq!(Mode::default(), Mode::Convert);
        assert_eq!(Mode::Convert.other(), Mode::Studio);
        assert_eq!(Mode::Studio.other().other(), Mode::Studio);
    }
}
