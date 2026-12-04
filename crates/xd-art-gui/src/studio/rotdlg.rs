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
    /// Both methods in one picture split by a divider, instead of side by side.
    pub compare: bool,
    /// Where the divider is, 0 (all pixel art) to 1 (all nearest).
    pub split: f32,
    /// Where the compare picture was laid out last frame.
    pub split_at: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
}

/// Both previews in one box: nearest left of the divider at `split` (0 to 1 across),
/// pixel art right of it, each centered as `anim::picture` centers one.
fn split_picture(
    [plain, clean]: [Arc<RenderImage>; 2],
    split: f32,
    seen: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    line: gpui::Hsla,
) -> impl IntoElement {
    use gpui::{Bounds, ContentMask, Corners, point, size};
    gpui::canvas(
        move |b, _, _| seen.set(b),
        move |b: Bounds<gpui::Pixels>, (), window: &mut gpui::Window, _: &mut gpui::App| {
            let scale = window.scale_factor();
            let place = |img: &Arc<RenderImage>| {
                let s = img.size(0);
                let (w, h) = (s.width.0 as f32 / scale, s.height.0 as f32 / scale);
                Bounds::new(
                    point(
                        b.origin.x + (b.size.width - px(w)) / 2.0,
                        b.origin.y + (b.size.height - px(h)) / 2.0,
                    ),
                    size(px(w), px(h)),
                )
            };
            let cut = b.origin.x + b.size.width * split.clamp(0.0, 1.0);
            let left = Bounds::new(b.origin, size(cut - b.origin.x, b.size.height));
            let right = Bounds::new(
                point(cut, b.origin.y),
                size(b.origin.x + b.size.width - cut, b.size.height),
            );
            window.with_content_mask(Some(ContentMask { bounds: left }), |w| {
                w.paint_image(place(&plain), Corners::default(), plain.clone(), 0, false)
                    .ok();
            });
            window.with_content_mask(Some(ContentMask { bounds: right }), |w| {
                w.paint_image(place(&clean), Corners::default(), clean.clone(), 0, false)
                    .ok();
            });
            window.paint_quad(gpui::fill(
                Bounds::new(
                    point(cut - px(1.0), b.origin.y),
                    size(px(2.0), b.size.height),
                ),
                line,
            ));
        },
    )
    .size_full()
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
                    compare: false,
                    split: 0.5,
                    split_at: std::rc::Rc::default(),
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

    /// Follows a drag of the compare divider to window point `p`.
    pub(crate) fn rotate_split_to(&mut self, p: gpui::Point<gpui::Pixels>, cx: &mut Context<Self>) {
        if let Some(d) = self.rotate_dlg.as_mut() {
            let b = d.split_at.get();
            d.split =
                (f32::from(p.x - b.origin.x) / f32::from(b.size.width).max(1.0)).clamp(0.0, 1.0);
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
        let steps = [
            (-90, "-90"),
            (-15, "-15"),
            (-1, "-1"),
            (1, "+1"),
            (15, "+15"),
            (90, "+90"),
        ]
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
        let compare = d.compare.then(|| previews.clone()).flatten().map(|imgs| {
            let seen = d.split_at.clone();
            div()
                .id("rot-compare")
                .h(px(SIDE * 1.4))
                .bg(t.canvas)
                .rounded(px(4.0))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|s, e: &gpui::MouseDownEvent, _, cx| {
                        s.drag = Some(super::panels::Drag::RotateSplit);
                        s.rotate_split_to(e.position, cx);
                    }),
                )
                .child(split_picture(imgs, d.split, seen, t.accent.into()))
        });
        let (p0, p1) = if d.compare {
            (None, None)
        } else {
            previews.map_or((None, None), |[a, b]| (Some(a), Some(b)))
        };
        let second = std::mem::take(&mut retired);
        let pick = |i: usize, label: &str, on: bool| {
            button(("rot-pick", i), label, on).on_click(cx.listener(move |s, _, _, cx| {
                if let Some(d) = s.rotate_dlg.as_mut() {
                    d.clean = i == 1;
                }
                cx.notify();
            }))
        };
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
                    button(("rot-mode", 0), tr("compare with a divider"), d.compare).on_click(
                        cx.listener(|s, _, _, cx| {
                            if let Some(d) = s.rotate_dlg.as_mut() {
                                d.compare = !d.compare;
                            }
                            cx.notify();
                        }),
                    ),
                )
                .when_some(compare, |el, c| {
                    el.child(c).child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_2()
                            .child(pick(0, tr("nearest"), !d.clean))
                            .child(
                                div()
                                    .text_color(t.muted)
                                    .child(tr("drag the divider").to_owned()),
                            )
                            .child(pick(1, tr("pixel art"), d.clean)),
                    )
                })
                .when(!d.compare, |el| {
                    el.child(
                        div()
                            .flex()
                            .gap_2()
                            .child(card(0, tr("nearest"), p0, !d.clean, Vec::new()))
                            .child(card(1, tr("pixel art"), p1, d.clean, second)),
                    )
                })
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
