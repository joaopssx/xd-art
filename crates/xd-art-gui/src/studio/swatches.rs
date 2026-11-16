//! The palette panel: one swatch per palette color, sized with minus and plus. A click
//! takes the color as foreground, a right click as background, and hovering shows the
//! hex value and how many pixels use it.

use gpui::{AnyElement, Context, MouseButton, Rgba, div, prelude::*, px};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};
use xd_art_ui::widgets::Tooltip;

use super::Studio;
use super::picker::hex;

/// Smallest and largest swatch side.
pub const SIZES: (f32, f32) = (12.0, 40.0);

/// The swatch side after a step up or down.
#[must_use]
pub fn resize(size: f32, up: bool) -> f32 {
    let s = if up { size + 4.0 } else { size - 4.0 };
    s.clamp(SIZES.0, SIZES.1)
}

/// The line under the swatches: how many colors, and how many are used.
#[must_use]
pub fn summary(usage: &[u64]) -> String {
    let used = usage.iter().filter(|&&n| n > 0).count();
    fill(tr("{0} colors, {1} used"), &[&usage.len(), &used])
}

impl Studio {
    /// The palette panel.
    pub(crate) fn palette_panel(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let Some(doc) = self.doc() else {
            return div().into_any_element();
        };
        let pal = doc.sprite.palette();
        let usage = doc.usage();
        let size = self.swatch_size;
        let fg = self.tools.fg;
        let swatches: Vec<_> = pal
            .colors()
            .enumerate()
            .map(|(i, c)| {
                let used = usage.get(i).copied().unwrap_or(0);
                let tip = format!(
                    "{i}: {} {}",
                    hex([c[0], c[1], c[2]]),
                    fill(tr("{0} px"), &[&used])
                );
                div()
                    .id(("swatch", i))
                    .size(px(size))
                    .border_1()
                    .border_color(if c == fg { t.accent } else { t.border })
                    .bg(Rgba {
                        r: f32::from(c[0]) / 255.0,
                        g: f32::from(c[1]) / 255.0,
                        b: f32::from(c[2]) / 255.0,
                        a: f32::from(c[3]) / 255.0,
                    })
                    .when(used == 0, |d| d.opacity(0.6))
                    .tooltip(Tooltip::text(tip, None, t))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, _, _, cx| {
                            s.tools.fg = c;
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, _, _, cx| {
                            s.tools.bg = c;
                            cx.notify();
                        }),
                    )
            })
            .collect();
        let step = |id: &'static str, up: bool| {
            div()
                .id(id)
                .w(px(18.0))
                .flex()
                .justify_center()
                .rounded(px(3.0))
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.swatch_size = resize(s.swatch_size, up);
                    cx.notify();
                }))
                .child(if up { "+" } else { "-" })
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .text_size(theme::size::small())
            .child(
                div()
                    .id("swatches")
                    .flex_1()
                    .p_1()
                    .overflow_y_scroll()
                    .child(div().flex().flex_wrap().gap(px(2.0)).children(swatches)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .p_1()
                    .border_t_1()
                    .border_color(t.border)
                    .child(div().flex_1().text_color(t.muted).child(summary(&usage)))
                    .child(div().text_color(t.muted).child(tr(mark("size")).to_owned()))
                    .child(step("swatch-smaller", false))
                    .child(step("swatch-bigger", true)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_stay_in_range() {
        assert_eq!(resize(SIZES.1, true), SIZES.1);
        assert_eq!(resize(SIZES.0, false), SIZES.0);
        assert_eq!(resize(20.0, true), 24.0);
    }

    #[test]
    fn the_summary_counts_used_colors() {
        assert_eq!(summary(&[0, 3, 0, 9]), "4 colors, 2 used");
    }
}
