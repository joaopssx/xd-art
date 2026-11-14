//! Small building blocks drawn with plain gpui elements: icon buttons, titles, value
//! rows, tooltips and the footer. Each takes the theme colors it needs, so a caller
//! decides once per render which palette applies.

use gpui::{AnyView, App, ElementId, SharedString, Stateful, Window, div, prelude::*, px, svg};

use crate::assets::icon;
use crate::theme::{self, Palette};

/// Where the footer link goes.
pub const FOOTER_URL: &str = "https://github.com/joaopssx";

/// A square button with an icon, highlighted while `on`.
pub fn icon_button(
    id: impl Into<ElementId>,
    name: &str,
    on: bool,
    t: Palette,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(26.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.0))
        .when(on, |d| d.bg(t.elevated))
        .hover(|d| d.bg(t.elevated))
        .child(
            svg()
                .path(icon(name))
                .size(px(14.0))
                .text_color(if on { t.text } else { t.muted }),
        )
}

/// A panel or section title.
pub fn title(text: impl Into<SharedString>, t: Palette) -> gpui::Div {
    div()
        .text_size(theme::size::title())
        .text_color(t.text)
        .child(text.into())
}

/// A label on the left and a value on the right, with tabular digits.
pub fn value_row(
    label: impl Into<SharedString>,
    value: impl Into<SharedString>,
    t: Palette,
) -> gpui::Div {
    div()
        .flex()
        .justify_between()
        .text_size(theme::size::body())
        .child(div().text_color(t.muted).child(label.into()))
        .child(
            div()
                .font(theme::number_font())
                .text_color(t.text)
                .child(value.into()),
        )
}

/// A one or two line hint shown on hover, with an optional shortcut after it.
pub struct Tooltip {
    text: SharedString,
    keys: Option<SharedString>,
    t: Palette,
}

impl Tooltip {
    /// A builder for `.tooltip(...)`.
    pub fn text(
        text: impl Into<SharedString>,
        keys: Option<&str>,
        t: Palette,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text = text.into();
        let keys: Option<SharedString> = keys.map(|k| SharedString::from(k.to_owned()));
        move |_, cx| {
            let tip = Tooltip {
                text: text.clone(),
                keys: keys.clone(),
                t,
            };
            cx.new(|_| tip).into()
        }
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = self.t;
        div()
            .max_w(px(280.0))
            .px_2()
            .py_1()
            .flex()
            .gap_2()
            .bg(t.elevated)
            .border_1()
            .border_color(t.border)
            .rounded(px(4.0))
            .text_size(theme::size::small())
            .text_color(t.text)
            .child(self.text.clone())
            .children(
                self.keys
                    .clone()
                    .map(|k| div().text_color(t.muted).child(k)),
            )
    }
}

/// The `github/joaopssx` line at the bottom of the window, in every mode.
pub fn footer(t: Palette) -> gpui::Div {
    div()
        .h(px(20.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .bg(t.base)
        .child(
            div()
                .id("footer-link")
                .cursor_pointer()
                .text_size(theme::size::small())
                .text_color(t.muted)
                .hover(|d| d.text_color(t.accent))
                .on_click(|_, _, cx| cx.open_url(FOOTER_URL))
                .child("github/joaopssx"),
        )
}
