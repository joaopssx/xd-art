//! The pivot: the pixel a game places the sprite by. A small dialog sets it from nine
//! presets or with a click on the canvas, for the whole sprite or the frame shown only,
//! and a cross on the canvas marks the shown frame's pivot.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::canvas::Anchor;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// The dialog's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PivotDialog {
    /// Set the shown frame's own pivot instead of the sprite's.
    pub frame_only: bool,
    /// The next press on the canvas places the pivot.
    pub armed: bool,
}

/// Sets the pivot of `doc` to `at`, the frame's own when `frame_only`, or clears it.
pub fn set(doc: &mut Session, at: Option<(i32, i32)>, frame_only: bool) {
    if frame_only {
        let _ = doc.sprite.set_frame_pivot(doc.frame, at);
    } else {
        doc.sprite.set_pivot(at);
    }
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_pivot_dialog(&mut self, cx: &mut Context<Self>) {
        self.pivot_dlg = match self.pivot_dlg {
            Some(_) => None,
            None => Some(PivotDialog::default()),
        };
        cx.notify();
    }

    /// A press on the canvas while the dialog waits for one: places the pivot there.
    /// Returns whether it took the press.
    pub(crate) fn place_sprite_pivot(&mut self, at: (i32, i32), cx: &mut Context<Self>) -> bool {
        let Some(d) = self.pivot_dlg.as_mut().filter(|d| d.armed) else {
            return false;
        };
        d.armed = false;
        let frame_only = d.frame_only;
        if let Some(doc) = self.docs.get_mut(self.active) {
            set(doc, Some(at), frame_only);
        }
        cx.notify();
        true
    }

    /// The cross marking the shown frame's pivot, over the canvas.
    pub(crate) fn pivot_marker(&self, t: Palette) -> Option<AnyElement> {
        let doc = self.doc()?;
        let (x, y) = doc.sprite.pivot(doc.frame)?;
        let cam = doc.camera;
        // The middle of the pivot pixel.
        let (cx, cy) = (
            cam.origin.0 + (x as f32 + 0.5) * cam.zoom,
            cam.origin.1 + (y as f32 + 0.5) * cam.zoom,
        );
        const ARM: f32 = 7.0;
        let bar = |l: f32, tp: f32, w: f32, h: f32| {
            div()
                .absolute()
                .left(px(l))
                .top(px(tp))
                .w(px(w))
                .h(px(h))
                .bg(t.accent)
        };
        Some(
            div()
                .absolute()
                .size_full()
                .child(bar(cx - ARM, cy - 0.5, 2.0 * ARM, 1.0))
                .child(bar(cx - 0.5, cy - ARM, 1.0, 2.0 * ARM))
                .into_any_element(),
        )
    }

    /// The dialog.
    pub(crate) fn pivot_dialog_view(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let d = self.pivot_dlg?;
        let doc = self.doc()?;
        let (w, h) = doc.sprite.size();
        let now = if d.frame_only {
            doc.sprite.frames()[doc.frame].pivot
        } else {
            doc.sprite.sprite_pivot()
        };
        let chip = |id: (&'static str, usize), text: String, on: bool| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .text_color(if on { t.text } else { t.muted })
                .hover(|d| d.text_color(t.text))
                .child(text)
        };
        let mut rows = Vec::new();
        for row in 0..3 {
            let mut cells = Vec::new();
            for col in 0..3 {
                let a = Anchor::ALL[row * 3 + col];
                let at = a.pivot(w, h);
                let on = now == Some(at);
                cells.push(
                    div()
                        .id(("pivot-preset", row * 3 + col))
                        .size(px(22.0))
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(if on { t.accent } else { t.border })
                        .hover(|d| d.border_color(t.text))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(div().size(px(4.0)).bg(if on { t.accent } else { t.muted }))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let frame_only = s.pivot_dlg.is_some_and(|d| d.frame_only);
                            if let Some(doc) = s.docs.get_mut(s.active) {
                                set(doc, Some(at), frame_only);
                            }
                            cx.notify();
                        })),
                );
            }
            rows.push(div().flex().gap_1().children(cells));
        }
        let grid = div().flex().flex_col().gap_1().children(rows);
        let where_ = now.map_or_else(
            || tr("no pivot").to_owned(),
            |(x, y)| fill(tr("pivot at {0}, {1}"), &[&x, &y]),
        );
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .right(px(24.0))
                .w(px(260.0))
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::small())
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(
                            div()
                                .text_size(theme::size::title())
                                .child(tr(mark("Pivot")).to_owned()),
                        )
                        .child(
                            chip(("pivot-close", 0), tr("close").to_owned(), false)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_pivot_dialog(cx))),
                        ),
                )
                .child(
                    div().flex().gap_3().child(grid).child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_color(t.text).child(where_))
                            .child(
                                chip(
                                    ("pivot-frame", 0),
                                    tr(mark("this frame only")).to_owned(),
                                    d.frame_only,
                                )
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        if let Some(d) = s.pivot_dlg.as_mut() {
                                            d.frame_only = !d.frame_only;
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                chip(
                                    ("pivot-click", 0),
                                    tr(mark("place with a click")).to_owned(),
                                    d.armed,
                                )
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        if let Some(d) = s.pivot_dlg.as_mut() {
                                            d.armed = !d.armed;
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                chip(("pivot-clear", 0), tr(mark("clear")).to_owned(), false)
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        let frame_only = s.pivot_dlg.is_some_and(|d| d.frame_only);
                                        if let Some(doc) = s.docs.get_mut(s.active) {
                                            set(doc, None, frame_only);
                                        }
                                        cx.notify();
                                    })),
                            ),
                    ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::color::ColorMode;

    #[test]
    fn setting_for_the_sprite_or_the_frame() {
        let mut d = Session::blank(8, 8, ColorMode::Rgba, 1).unwrap();
        d.sprite.add_frame(1);
        set(&mut d, Some((4, 7)), false);
        d.frame = 1;
        set(&mut d, Some((2, 2)), true);
        assert_eq!(
            (d.sprite.pivot(0), d.sprite.pivot(1)),
            (Some((4, 7)), Some((2, 2)))
        );
        set(&mut d, None, true);
        assert_eq!(
            d.sprite.pivot(1),
            Some((4, 7)),
            "the frame falls back on the sprite's"
        );
    }
}
