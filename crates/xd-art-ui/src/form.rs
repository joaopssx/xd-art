//! Form widgets: the pieces dialogs are built from when the layout comes from data, as
//! for script dialogs. Each is drawn with plain gpui elements in the theme's colors and
//! holds no state: the caller keeps the values and attaches the click handlers to the
//! returned elements, so the same widget serves any owner.
//!
//! - [`button`], [`checkbox`], [`chip`] (one option of a list), [`swatch`] (a color to
//!   pick), [`stepper`] (a number with minus and plus), [`meter`] (a slider's bar),
//!   [`entry`] (a text box showing its text), [`label`], [`separator`] and [`pixels`]
//!   (a small image drawn cell by cell).

use gpui::{Div, ElementId, Rgba, SharedString, Stateful, div, prelude::*, px};

use crate::theme::{self, Palette};

/// `[r, g, b, a]` as a gpui color.
#[must_use]
pub fn rgba(c: [u8; 4]) -> Rgba {
    Rgba {
        r: f32::from(c[0]) / 255.0,
        g: f32::from(c[1]) / 255.0,
        b: f32::from(c[2]) / 255.0,
        a: f32::from(c[3]) / 255.0,
    }
}

/// A plain text line.
pub fn label(text: impl Into<SharedString>, t: Palette) -> Div {
    div().text_color(t.text).child(text.into())
}

/// A thin line between parts of a form.
pub fn separator(t: Palette) -> Div {
    div().h(px(1.0)).my_1().bg(t.border)
}

/// A push button.
pub fn button(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    t: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .h(px(22.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        .border_1()
        .border_color(t.border)
        .text_color(t.text)
        .hover(|d| d.border_color(t.accent))
        .child(text.into())
}

/// A box that is ticked or not, with its text.
pub fn checkbox(
    id: impl Into<ElementId>,
    on: bool,
    text: impl Into<SharedString>,
    t: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_1()
        .text_color(t.text)
        .child(
            div()
                .size(px(12.0))
                .rounded(px(2.0))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .when(on, |d| d.bg(t.accent)),
        )
        .child(text.into())
}

/// One option of a list; the chosen one is highlighted.
pub fn chip(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    chosen: bool,
    t: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .px_2()
        .h(px(20.0))
        .flex()
        .items_center()
        .rounded(px(10.0))
        .border_1()
        .border_color(if chosen { t.accent } else { t.border })
        .text_color(if chosen { t.text } else { t.muted })
        .hover(|d| d.text_color(t.text))
        .child(text.into())
}

/// A color to pick; the chosen one has a bright border.
pub fn swatch(id: impl Into<ElementId>, c: [u8; 4], chosen: bool, t: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(16.0))
        .rounded(px(2.0))
        .border_1()
        .border_color(if chosen { t.text } else { t.border })
        .bg(rgba(c))
}

/// A number between a minus and a plus button, with ids `(id, 0)` and `(id, 1)`. The
/// caller handles their clicks: they come back as the two returned buttons and the
/// value box.
pub fn stepper(
    id: &'static str,
    value: impl Into<SharedString>,
    t: Palette,
) -> (Stateful<Div>, Div, Stateful<Div>) {
    let side = |n: usize, text: &'static str| {
        div()
            .id((id, n))
            .w(px(18.0))
            .flex()
            .justify_center()
            .rounded(px(3.0))
            .text_color(t.muted)
            .hover(|d| d.bg(t.elevated).text_color(t.text))
            .child(text)
    };
    let shown = div()
        .min_w(px(36.0))
        .flex()
        .justify_center()
        .font(theme::number_font())
        .text_color(t.text)
        .child(value.into());
    (side(0, "-"), shown, side(1, "+"))
}

/// How full a slider's bar is: `value` between `min` and `max`, from 0 to 1.
#[must_use]
pub fn fraction(value: f64, min: f64, max: f64) -> f32 {
    if max <= min {
        return 0.0;
    }
    ((value - min) / (max - min)).clamp(0.0, 1.0) as f32
}

/// A slider's bar, `width` pixels wide and filled to `fraction`.
pub fn meter(id: impl Into<ElementId>, fraction: f32, width: f32, t: Palette) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(width))
        .h(px(8.0))
        .rounded(px(4.0))
        .bg(t.elevated)
        .border_1()
        .border_color(t.border)
        .child(
            div()
                .h_full()
                .w(px(width * fraction.clamp(0.0, 1.0)))
                .rounded(px(4.0))
                .bg(t.accent),
        )
}

/// A one-line text box showing `text`, outlined in the accent while `editing`.
pub fn entry(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    editing: bool,
    t: Palette,
) -> Stateful<Div> {
    div()
        .id(id)
        .min_w(px(80.0))
        .h(px(20.0))
        .px_1()
        .flex()
        .items_center()
        .rounded(px(3.0))
        .border_1()
        .border_color(if editing { t.accent } else { t.border })
        .bg(t.base)
        .text_color(t.text)
        .child(text.into())
}

/// The cells of a `w` by `h` image drawn at most `most` cells across and down: every
/// `step`th pixel, so a large image still fits.
#[must_use]
pub fn sampled(w: u32, h: u32, most: u32) -> (u32, u32, u32) {
    let step = w.max(h).div_ceil(most.max(1)).max(1);
    (w.div_ceil(step), h.div_ceil(step), step)
}

/// A small image, `px` its colors row by row, drawn with `cell` screen pixels a cell and
/// at most 48 cells across and down.
pub fn pixels(w: u32, h: u32, colors: &[[u8; 4]], cell: f32) -> Div {
    let (cols, rows, step) = sampled(w, h, 48);
    let at = |x: u32, y: u32| {
        colors
            .get((y * step * w + x * step) as usize)
            .copied()
            .unwrap_or([0; 4])
    };
    div().flex().flex_col().children((0..rows).map(|y| {
        div()
            .flex()
            .children((0..cols).map(move |x| div().size(px(cell)).bg(rgba(at(x, y)))))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slider_bar_is_filled_by_its_place_in_the_range() {
        assert!((fraction(5.0, 0.0, 10.0) - 0.5).abs() < 1e-6);
        assert_eq!(fraction(-3.0, 0.0, 10.0), 0.0);
        assert_eq!(fraction(30.0, 0.0, 10.0), 1.0);
        assert_eq!(fraction(1.0, 4.0, 4.0), 0.0, "an empty range");
    }

    #[test]
    fn large_images_are_sampled_to_fit() {
        assert_eq!(sampled(16, 8, 48), (16, 8, 1));
        assert_eq!(sampled(100, 50, 48), (34, 17, 3));
        assert_eq!(sampled(0, 0, 48), (0, 0, 1));
    }
}
