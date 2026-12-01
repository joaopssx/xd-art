//! The "select by color" dialog: every pixel of the active layer close to the current
//! color, by channels or by hue, shown live as the selection while the tolerance and
//! the way of comparing change. Cancelling puts back the selection there was before.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::color::Rgba;
use xd_art_doc::selection::{Mask, Op};
use xd_art_paint::select::{By, range};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// The dialog's state.
pub struct RangeDialog {
    /// The color selected around.
    pub target: Rgba,
    /// How colors are compared.
    pub by: By,
    /// Per channel, or degrees of hue.
    pub tolerance: u8,
    /// The selection when the dialog opened, put back on cancel.
    before: Option<Mask>,
}

/// The selection the dialog makes on `doc`, or `None` when nothing matches.
#[must_use]
pub fn preview(doc: &Session, d: &RangeDialog) -> Option<Mask> {
    let layer = doc.layer?;
    let m = range(&doc.sprite, layer, doc.frame, d.target, d.by, d.tolerance);
    (!m.is_empty()).then_some(m)
}

impl Studio {
    /// Opens the dialog around the current color, or closes it putting back the
    /// selection there was.
    pub(crate) fn toggle_range_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.range_dlg.take() {
            if let Some(doc) = self.docs.get_mut(self.active) {
                doc.sprite.put_selection(d.before);
            }
            cx.notify();
            return;
        }
        let Some(doc) = self.doc() else {
            return;
        };
        let d = RangeDialog {
            target: self.tools.fg,
            by: By::Channels,
            tolerance: 0,
            before: doc.sprite.selection().cloned(),
        };
        self.range_dlg = Some(d);
        self.refresh_range(cx);
    }

    /// Shows the dialog's selection as it stands.
    fn refresh_range(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.range_dlg.as_ref() else {
            return;
        };
        if let Some(doc) = self.docs.get_mut(self.active) {
            let m = preview(doc, d);
            doc.sprite.put_selection(m);
        }
        cx.notify();
    }

    /// Keeps the selection: the one from before goes on the reselect stack.
    fn apply_range(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.range_dlg.take() else {
            return;
        };
        if let Some(doc) = self.docs.get_mut(self.active) {
            let now = doc.sprite.selection().cloned();
            doc.sprite.put_selection(d.before);
            match now {
                Some(m) => {
                    let _ = doc.sprite.select(&m, Op::Replace);
                }
                None => doc.sprite.deselect(),
            }
        }
        cx.notify();
    }

    /// The dialog.
    pub(crate) fn range_dialog_view(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let d = self.range_dlg.as_ref()?;
        let count = self
            .doc()
            .and_then(|doc| doc.sprite.selection().map(Mask::count))
            .unwrap_or(0);
        let button = |id: &'static str, text: &str, on: bool| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .text_color(if on { t.text } else { t.muted })
                .hover(|d| d.text_color(t.text))
                .child(text.to_owned())
        };
        let swatch = div()
            .size(px(14.0))
            .border_1()
            .border_color(t.border)
            .bg(gpui::rgba(u32::from_be_bytes(d.target)));
        let (unit, max) = match d.by {
            By::Channels => (tr("tolerance {0}"), 255),
            By::Hue => (tr("{0} degrees of hue"), 180),
            By::Lab => (tr("LAB distance {0}"), 255),
        };
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-170.0))
                .w(px(340.0))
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
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_size(theme::size::title())
                                .child(tr(mark("Select by color")).to_owned()),
                        )
                        .child(swatch),
                )
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            button(
                                "range-channels",
                                tr(mark("by channels")),
                                d.by == By::Channels,
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(d) = s.range_dlg.as_mut() {
                                    d.by = By::Channels;
                                }
                                s.refresh_range(cx);
                            })),
                        )
                        .child(
                            button("range-hue", tr(mark("by hue")), d.by == By::Hue).on_click(
                                cx.listener(|s, _, _, cx| {
                                    if let Some(d) = s.range_dlg.as_mut() {
                                        d.by = By::Hue;
                                        d.tolerance = d.tolerance.min(180);
                                    }
                                    s.refresh_range(cx);
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(div().min_w(px(150.0)).child(fill(unit, &[&d.tolerance])))
                        .children([(-10, "-10"), (-1, "-1"), (1, "+1"), (10, "+10")].map(
                            |(by, text)| {
                                button(
                                    match by {
                                        -10 => "range-less10",
                                        -1 => "range-less",
                                        1 => "range-more",
                                        _ => "range-more10",
                                    },
                                    text,
                                    false,
                                )
                                .on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        if let Some(d) = s.range_dlg.as_mut() {
                                            d.tolerance =
                                                (i32::from(d.tolerance) + by).clamp(0, max) as u8;
                                        }
                                        s.refresh_range(cx);
                                    },
                                ))
                            },
                        )),
                )
                .child(
                    div()
                        .text_color(t.muted)
                        .child(fill(tr("{0} pixels selected"), &[&count])),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            button("range-cancel", tr("Cancel"), false)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_range_dialog(cx))),
                        )
                        .child(
                            button("range-ok", tr(mark("Select")), true)
                                .on_click(cx.listener(|s, _, _, cx| s.apply_range(cx))),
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
    use xd_art_doc::image::Rect;

    #[test]
    fn the_preview_follows_the_settings() {
        let mut d = Session::blank(4, 1, ColorMode::Rgba, 1).unwrap();
        let l = d.layer.unwrap();
        d.sprite.begin("x");
        let id = d.sprite.ensure_cel(l, 0, Rect::new(0, 0, 4, 1)).unwrap();
        let img = d.sprite.edit(id, Rect::new(0, 0, 4, 1)).unwrap();
        for (x, c) in [
            [200, 30, 30, 255],
            [100, 15, 15, 255],
            [30, 30, 200, 255],
            [0, 0, 0, 0],
        ]
        .iter()
        .enumerate()
        {
            img.set(x as i32, 0, xd_art_doc::color::pack(*c));
        }
        d.sprite.commit();
        let mut dlg = RangeDialog {
            target: [200, 30, 30, 255],
            by: By::Channels,
            tolerance: 0,
            before: None,
        };
        assert_eq!(preview(&d, &dlg).map(|m| m.count()), Some(1));
        dlg.by = By::Hue;
        dlg.tolerance = 5;
        assert_eq!(preview(&d, &dlg).map(|m| m.count()), Some(2));
        dlg.target = [1, 2, 3, 100];
        dlg.by = By::Channels;
        assert_eq!(preview(&d, &dlg), None, "nothing that close");
    }
}
