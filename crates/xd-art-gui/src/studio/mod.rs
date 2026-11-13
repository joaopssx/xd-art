//! The Studio mode: the sprite editor.
//!
//! For now this is the frame the editor will fill: its own top bar with the mode switch,
//! an empty canvas area, a status line and the footer. The editing logic lives in the
//! `xd-art-doc` and `xd-art-paint` crates, which this view will drive.

use gpui::{Context, FocusHandle, Window, div, prelude::*, px};
use xd_art_text::tr;
use xd_art_ui::theme;
use xd_art_ui::widgets;

use crate::shell::{self, Mode};

/// The Studio view.
pub struct Studio {
    focus: FocusHandle,
}

impl Studio {
    /// An empty Studio.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
        }
    }

    /// Where keys go while Studio is on screen.
    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Studio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = shell::colors(cx);
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(t.base)
            .font(theme::ui_font())
            .text_size(theme::size::body())
            .text_color(t.text)
            .child(
                div()
                    .h(px(36.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .bg(t.panel)
                    .border_b_1()
                    .border_color(t.border)
                    .child(shell::mode_switch(Mode::Studio, t)),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(t.canvas)
                    .text_color(t.muted)
                    .child(tr("Studio is not ready yet. Convert works as before.")),
            )
            .child(
                div()
                    .h(px(22.0))
                    .flex_none()
                    .px_2()
                    .flex()
                    .items_center()
                    .bg(t.panel)
                    .border_t_1()
                    .border_color(t.border)
                    .text_size(theme::size::small())
                    .text_color(t.muted)
                    .child(tr("Studio")),
            )
            .child(widgets::footer(t))
    }
}
