//! The rotate dialog: turn the selection (or the whole cel) of the active layer by any
//! angle, with the two methods side by side so the better one for the drawing can be
//! picked.

use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, div, prelude::*, px};
use xd_art_doc::image::Image;
use xd_art_paint::scale::{rotate, rotate_clean};
use xd_art_paint::transform::Floating;
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;

/// Side of each preview, in logical pixels.
const SIDE: f32 = 150.0;

/// The dialog's state.
pub struct RotateDialog {
    /// Degrees clockwise.
    pub degrees: i32,
    /// Use the pixel art method.
    pub clean: bool,
    /// What is turned, as RGBA, copied when the dialog opened.
    source: Image,
    previews: Option<(i32, [Arc<RenderImage>; 2])>,
    retired: Vec<Arc<RenderImage>>,
}

/// `degrees` brought into -180..180.
#[must_use]
pub fn wrap_degrees(degrees: i32) -> i32 {
    (degrees + 180).rem_euclid(360) - 180
}

/// Turns the selection (or the cel) of the active layer of `doc` by `degrees`, as one
/// undo step.
///
/// # Errors
///
/// Nothing to turn, or the layer cannot be drawn on.
pub fn apply(doc: &mut super::session::Session, degrees: f64, clean: bool) -> Result<(), String> {
    let layer = doc.layer.ok_or("no layer")?;
    doc.sprite.begin("rotate");
    let done = (|| {
        let mut f =
            Floating::lift(&mut doc.sprite, layer, doc.frame, true).map_err(|e| e.to_string())?;
        if clean {
            f.rotate_clean_by(degrees).map_err(|e| e.to_string())?;
        } else {
            f.rotate_by(degrees).map_err(|e| e.to_string())?;
        }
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
    pub(crate) fn toggle_rotate_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.rotate_dlg.take() {
            self.recent_retired
                .extend(d.previews.into_iter().flat_map(|p| p.1));
            self.recent_retired.extend(d.retired);
            cx.notify();
            return;
        }
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        match super::clip::copy(doc, false) {
            Ok(c) => {
                self.rotate_dlg = Some(RotateDialog {
                    degrees: 15,
                    clean: true,
                    source: c.rgba,
                    previews: None,
                    retired: Vec::new(),
                });
            }
            Err(e) => self.notice = Some(tr(&e).to_owned().into()),
        }
        cx.notify();
    }

    fn turn_by(&mut self, by: i32, cx: &mut Context<Self>) {
        if let Some(d) = self.rotate_dlg.as_mut() {
            d.degrees = wrap_degrees(d.degrees + by);
        }
        cx.notify();
    }

    fn apply_rotate(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.rotate_dlg.as_ref() else {
            return;
        };
        let (degrees, clean) = (f64::from(d.degrees), d.clean);
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        if let Err(e) = apply(doc, degrees, clean) {
            self.notice = Some(tr(&e).to_owned().into());
        }
        self.toggle_rotate_dialog(cx);
    }

    /// The dialog.
    pub(crate) fn rotate_dialog_view(
        &mut self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let dpr = self.dpr;
        let d = self.rotate_dlg.as_mut()?;
        if d.previews.as_ref().is_none_or(|(a, _)| *a != d.degrees) {
            let deg = f64::from(d.degrees);
            let make = |img: Image| {
                let side = SIDE * dpr;
                let k = (side / img.width().max(img.height()).max(1) as f32).min(8.0 * dpr);
                let size = (
                    ((img.width() as f32 * k) as u32).max(1),
                    ((img.height() as f32 * k) as u32).max(1),
                );
                let rgba = super::anim::sample(&img, size, [[40, 42, 48], [52, 55, 62]]);
                Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]))
            };
            let plain = rotate(&d.source, deg, 0).map(make);
            let clean = rotate_clean(&d.source, deg, 0).map(make);
            if let (Ok(p), Ok(c)) = (plain, clean)
                && let Some((_, old)) = d.previews.replace((d.degrees, [p, c]))
            {
                d.retired.extend(old);
            }
        }
        let mut retired = std::mem::take(&mut d.retired);
        let d = self.rotate_dlg.as_ref()?;
        let button = |id: (&'static str, usize), text: &str, on: bool| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .text_color(if on { t.text } else { t.muted })
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .child(text.to_owned())
        };
        let steps = [(-15, "-15"), (-1, "-1"), (1, "+1"), (15, "+15")]
            .into_iter()
            .enumerate()
            .map(|(i, (by, label))| {
                button(("rot-step", i), label, false)
                    .on_click(cx.listener(move |s, _, _, cx| s.turn_by(by, cx)))
            });
        let previews = d.previews.as_ref().map(|(_, imgs)| imgs.clone());
        let card = |i: usize,
                    label: &str,
                    img: Option<Arc<RenderImage>>,
                    on: bool,
                    retired: Vec<Arc<RenderImage>>| {
            div()
                .id(("rot-card", i))
                .flex_1()
                .flex()
                .flex_col()
                .gap_1()
                .p_1()
                .rounded(px(4.0))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .child(
                    div()
                        .h(px(SIDE))
                        .bg(t.canvas)
                        .when_some(img, |el, img| el.child(super::anim::picture(img, retired))),
                )
                .child(
                    div()
                        .text_color(if on { t.text } else { t.muted })
                        .child(label.to_owned()),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(d) = s.rotate_dlg.as_mut() {
                        d.clean = i == 1;
                    }
                    cx.notify();
                }))
        };
        let (p0, p1) = previews.map_or((None, None), |[a, b]| (Some(a), Some(b)));
        let second = std::mem::take(&mut retired);
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-180.0))
                .w(px(360.0))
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
                                .child(tr("Rotate").to_owned()),
                        )
                        .child(
                            button(("rot-close", 0), tr("close"), false)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_rotate_dialog(cx))),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .min_w(px(60.0))
                                .child(fill(tr("{0} degrees"), &[&d.degrees])),
                        )
                        .children(steps),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(card(0, tr("nearest"), p0, !d.clean, Vec::new()))
                        .child(card(1, tr("pixel art"), p1, d.clean, second)),
                )
                .child(
                    div().flex().justify_end().child(
                        button(("rot-apply", 0), tr("Rotate"), true)
                            .on_click(cx.listener(|s, _, _, cx| s.apply_rotate(cx))),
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
    fn angles_wrap_and_a_turn_is_one_step() {
        assert_eq!(wrap_degrees(190), -170);
        assert_eq!(wrap_degrees(-181), 179);
        assert_eq!(wrap_degrees(180), -180);
        let mut d = super::super::session::Session::blank(16, 16, ColorMode::Rgba, 1).unwrap();
        let l = d.layer.unwrap();
        d.sprite.begin("x");
        let id = d.sprite.ensure_cel(l, 0, Rect::new(2, 7, 12, 1)).unwrap();
        d.sprite
            .edit(id, Rect::new(0, 0, 12, 1))
            .unwrap()
            .fill(xd_art_doc::color::pack([255, 0, 0, 255]));
        d.sprite.commit();
        let before = d.sprite.history().done().count();
        apply(&mut d, 90.0, true).unwrap();
        assert_eq!(d.sprite.history().done().count(), before + 1);
        let img = xd_art_paint::compose::frame_image(&d.sprite, 0);
        let column = (0..16)
            .filter(|&y| xd_art_doc::color::unpack(img.at(8, y))[3] != 0)
            .count()
            + (0..16)
                .filter(|&y| xd_art_doc::color::unpack(img.at(7, y))[3] != 0)
                .count();
        assert!(column >= 11, "the bar now stands upright: {column}");
    }
}
