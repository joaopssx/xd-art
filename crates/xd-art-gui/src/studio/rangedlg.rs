//! The "select by color" dialog: every pixel of the active layer close to the current
//! color, by channels, by hue or by LAB distance, everywhere or only joined to one
//! point, and replacing, adding to, taking from or meeting the selection there was.
//! It shows live as the selection while the settings change; cancelling puts back the
//! selection there was before.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::color::Rgba;
use xd_art_doc::selection::{Mask, Op};
use xd_art_paint::select::{By, contiguous, range};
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
    /// Only the matching pixels joined to this point, when set.
    pub joined: Option<(i32, i32)>,
    /// How the result meets the selection there was.
    pub op: Op,
    /// The selection when the dialog opened, put back on cancel.
    before: Option<Mask>,
}

/// The selection the dialog makes on `doc`, or `None` when nothing matches.
#[must_use]
pub fn preview(doc: &Session, d: &RangeDialog) -> Option<Mask> {
    let layer = doc.layer?;
    let s = &doc.sprite;
    let found = match d.joined {
        Some(at) => contiguous(s, layer, doc.frame, at, d.by, d.tolerance),
        None => range(s, layer, doc.frame, d.target, d.by, d.tolerance),
    };
    let m = match (&d.before, d.op) {
        (Some(before), op) if op != Op::Replace => {
            let mut m = before.clone();
            m.combine(&found, op);
            m
        }
        _ => found,
    };
    (!m.is_empty()).then_some(m)
}

/// Where "joined" grows from: the pixel under `pointer` (sprite coordinates) when it is
/// on the sprite, or else the first pixel of exactly `target` in reading order.
#[must_use]
pub fn seed(doc: &Session, pointer: Option<(i32, i32)>, target: Rgba) -> Option<(i32, i32)> {
    let s = &doc.sprite;
    let (w, h) = s.size();
    if let Some((x, y)) = pointer.filter(|&(x, y)| x >= 0 && y >= 0 && x < w as i32 && y < h as i32)
    {
        return Some((x, y));
    }
    let layer = doc.layer?;
    let exact = range(s, layer, doc.frame, target, By::Channels, 0);
    (0..h as i32)
        .flat_map(|y| (0..w as i32).map(move |x| (x, y)))
        .find(|&(x, y)| exact.get(x, y) > 0)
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
            joined: None,
            op: Op::Replace,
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

    /// Turns "only joined" on, growing from the pixel under the pointer, or off.
    fn toggle_joined(&mut self, cx: &mut Context<Self>) {
        let pointer = self.doc().map(|doc| {
            let (x, y) = doc.camera.to_sprite(self.local(self.last_pointer));
            (x.floor() as i32, y.floor() as i32)
        });
        if let (Some(doc), Some(d)) = (self.docs.get(self.active), self.range_dlg.as_ref()) {
            let at = if d.joined.is_some() {
                None
            } else {
                seed(doc, pointer, d.target)
            };
            if let Some(d) = self.range_dlg.as_mut() {
                d.joined = at;
            }
        }
        self.refresh_range(cx);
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
                        )
                        .child(
                            button("range-lab", tr(mark("by LAB")), d.by == By::Lab).on_click(
                                cx.listener(|s, _, _, cx| {
                                    if let Some(d) = s.range_dlg.as_mut() {
                                        d.by = By::Lab;
                                    }
                                    s.refresh_range(cx);
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1()
                        .child(
                            button("range-joined", tr(mark("only joined")), d.joined.is_some())
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_joined(cx))),
                        )
                        .children(
                            [
                                (Op::Replace, mark("replace"), "range-replace"),
                                (Op::Add, mark("add"), "range-add"),
                                (Op::Subtract, mark("subtract"), "range-subtract"),
                                (Op::Intersect, mark("intersect"), "range-intersect"),
                            ]
                            .map(|(op, label, id)| {
                                button(id, tr(label), d.op == op).on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        if let Some(d) = s.range_dlg.as_mut() {
                                            d.op = op;
                                        }
                                        s.refresh_range(cx);
                                    },
                                ))
                            }),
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
            joined: None,
            op: Op::Replace,
            before: None,
        };
        assert_eq!(preview(&d, &dlg).map(|m| m.count()), Some(1));
        dlg.by = By::Hue;
        dlg.tolerance = 5;
        assert_eq!(preview(&d, &dlg).map(|m| m.count()), Some(2));
        dlg.target = [1, 2, 3, 100];
        dlg.by = By::Channels;
        assert_eq!(preview(&d, &dlg), None, "nothing that close");
        // Added to a selection there was, the result keeps both.
        dlg.target = [200, 30, 30, 255];
        let mut before = Mask::new(d.sprite.size().0, d.sprite.size().1);
        before.set(3, 0, 255);
        dlg.before = Some(before);
        dlg.op = Op::Add;
        let n = preview(&d, &dlg).map(|m| m.count());
        dlg.op = Op::Replace;
        assert_eq!(n, preview(&d, &dlg).map(|m| m.count() + 1));
        assert_eq!(seed(&d, Some((0, 0)), dlg.target), Some((0, 0)));
        assert_eq!(
            seed(&d, Some((-4, 0)), [1, 1, 1, 1]),
            None,
            "off the sprite and nowhere"
        );
    }
}
