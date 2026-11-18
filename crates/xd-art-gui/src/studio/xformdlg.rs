//! The transform dialog: move, scale and skew the selection (or the whole cel) of the
//! active layer by numbers, as one undo step.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_paint::transform::Floating;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::session::Session;

/// What the dialog does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transform {
    /// Pixels to move right and down.
    pub dx: i32,
    /// See `dx`.
    pub dy: i32,
    /// Width and height in percent of what they are.
    pub sw: u32,
    /// See `sw`.
    pub sh: u32,
    /// Skew across and down, in tenths of a pixel per row and column.
    pub kx: i32,
    /// See `kx`.
    pub ky: i32,
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            dx: 0,
            dy: 0,
            sw: 100,
            sh: 100,
            kx: 0,
            ky: 0,
        }
    }
}

/// Applies `t` to the selection (or the cel) of the active layer of `doc`: scale, then
/// skew, then move, as one undo step.
///
/// # Errors
///
/// Nothing to transform, the layer cannot be drawn on, or the result is too large.
pub fn apply(doc: &mut Session, t: Transform) -> Result<(), String> {
    let layer = doc.layer.ok_or("no layer")?;
    doc.sprite.begin("transform");
    let done = (|| {
        let mut f =
            Floating::lift(&mut doc.sprite, layer, doc.frame, true).map_err(|e| e.to_string())?;
        let r = f.rect();
        let scaled = |n: u32, pct: u32| ((u64::from(n) * u64::from(pct) + 50) / 100).max(1) as u32;
        let (w, h) = (scaled(r.w, t.sw), scaled(r.h, t.sh));
        if (w, h) != (r.w, r.h) {
            f.resize(w, h).map_err(|e| e.to_string())?;
        }
        if t.kx != 0 || t.ky != 0 {
            f.skew_by(f64::from(t.kx) / 10.0, f64::from(t.ky) / 10.0)
                .map_err(|e| e.to_string())?;
        }
        f.offset(t.dx, t.dy);
        f.place(&mut doc.sprite, layer, doc.frame)
            .map_err(|e| e.to_string())?;
        Ok(())
    })();
    match done {
        Ok(()) => doc.sprite.commit(),
        Err(_) => doc.sprite.rollback(),
    }
    doc.refresh();
    done
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_transform_dialog(&mut self, cx: &mut Context<Self>) {
        self.xform_dlg = match self.xform_dlg {
            Some(_) => None,
            None => Some(Transform::default()),
        };
        cx.notify();
    }

    fn apply_transform(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self.xform_dlg.take() else {
            return;
        };
        if let Some(doc) = self.docs.get_mut(self.active)
            && let Err(e) = apply(doc, t)
        {
            self.notice = Some(tr(&e).to_owned().into());
        }
        cx.notify();
    }

    /// The dialog.
    pub(crate) fn transform_dialog_view(
        &self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let x = self.xform_dlg?;
        let button = |id: (&'static str, usize), text: &str, on: bool| {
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
        let mut rows = Vec::new();
        let fields: [(&'static str, String, usize); 6] = [
            (mark("move right"), fill(tr("{0} px"), &[&x.dx]), 0),
            (mark("move down"), fill(tr("{0} px"), &[&x.dy]), 1),
            (mark("width"), format!("{}%", x.sw), 2),
            (mark("height"), format!("{}%", x.sh), 3),
            (
                mark("skew across"),
                format!("{:.1}", f64::from(x.kx) / 10.0),
                4,
            ),
            (
                mark("skew down"),
                format!("{:.1}", f64::from(x.ky) / 10.0),
                5,
            ),
        ];
        for (label, value, which) in fields {
            let mut row = div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .min_w(px(90.0))
                        .text_color(t.muted)
                        .child(tr(label).to_owned()),
                )
                .child(
                    div()
                        .min_w(px(56.0))
                        .font(theme::number_font())
                        .child(value),
                );
            for (k, by) in [-10, -1, 1, 10].into_iter().enumerate() {
                let text = if by > 0 {
                    format!("+{by}")
                } else {
                    by.to_string()
                };
                row = row.child(
                    button(("xform-step", which * 4 + k), &text, false).on_click(cx.listener(
                        move |s, _, _, cx| {
                            if let Some(x) = s.xform_dlg.as_mut() {
                                match which {
                                    0 => x.dx += by,
                                    1 => x.dy += by,
                                    2 => x.sw = (x.sw as i32 + by).clamp(1, 1600) as u32,
                                    3 => x.sh = (x.sh as i32 + by).clamp(1, 1600) as u32,
                                    4 => x.kx = (x.kx + by).clamp(-100, 100),
                                    _ => x.ky = (x.ky + by).clamp(-100, 100),
                                }
                            }
                            cx.notify();
                        },
                    )),
                );
            }
            rows.push(row);
        }
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-190.0))
                .w(px(380.0))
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
                        .text_size(theme::size::title())
                        .child(tr(mark("Transform")).to_owned()),
                )
                .children(rows)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            button(("xform-cancel", 0), tr("Cancel"), false)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_transform_dialog(cx))),
                        )
                        .child(
                            button(("xform-apply", 0), tr(mark("Apply")), true)
                                .on_click(cx.listener(|s, _, _, cx| s.apply_transform(cx))),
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

    fn bar() -> Session {
        let mut d = Session::blank(16, 16, ColorMode::Rgba, 1).unwrap();
        let l = d.layer.unwrap();
        d.sprite.begin("x");
        let id = d.sprite.ensure_cel(l, 0, Rect::new(2, 2, 4, 2)).unwrap();
        d.sprite
            .edit(id, Rect::new(0, 0, 4, 2))
            .unwrap()
            .fill(xd_art_doc::color::pack([9, 9, 9, 255]));
        d.sprite.commit();
        d
    }

    fn drawn(d: &Session) -> Option<Rect> {
        let img = xd_art_paint::compose::frame_image(&d.sprite, 0);
        img.content(0)
    }

    #[test]
    fn moves_scales_and_skews_in_one_step() {
        let mut d = bar();
        let before = d.sprite.history().done().count();
        apply(
            &mut d,
            Transform {
                dx: 3,
                dy: 1,
                sw: 200,
                ..Transform::default()
            },
        )
        .unwrap();
        assert_eq!(
            drawn(&d),
            Some(Rect::new(5, 3, 8, 2)),
            "twice as wide, moved"
        );
        assert_eq!(d.sprite.history().done().count(), before + 1);
        d.sprite.undo();
        assert_eq!(drawn(&d), Some(Rect::new(2, 2, 4, 2)));
        // Placing selected where the pixels went; undo keeps that selection.
        d.sprite.deselect();
        // A skew of one pixel per row across two rows widens the bar by one.
        apply(
            &mut d,
            Transform {
                kx: 10,
                ..Transform::default()
            },
        )
        .unwrap();
        assert_eq!(drawn(&d).map(|r| (r.w, r.h)), Some((5, 2)));
    }
}
