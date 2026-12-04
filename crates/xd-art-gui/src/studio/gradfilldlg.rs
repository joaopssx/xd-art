//! The gradient fill dialog: fills with the gradient editor's gradient in a linear,
//! radial or conic shape. While it is open the gradient tool's drag on the canvas
//! places the two points (start and end, or center and edge), the fill is redrawn live
//! as they move, and dragging again moves them after the fill is made. Closing keeps
//! the fill, cancelling takes it back.

use gpui::{AnyElement, Context, div, prelude::*};
use xd_art_doc::layer::LayerId;
use xd_art_paint::gradfill::{Fill, Repeat, Shape, paint_fill, put};
use xd_art_paint::reduce::Dither;
use xd_art_text::{mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// Which shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Start to end.
    Linear,
    /// Circle from the center to the edge point.
    Radial,
    /// Ellipse with the drag's width and height as radii.
    Ellipse,
    /// Round the center, starting toward the edge point.
    Conic,
}

/// The open dialog.
#[derive(Clone, Debug)]
pub struct FillDialog {
    /// The shape.
    pub kind: Kind,
    /// Conic shapes go clockwise.
    pub clockwise: bool,
    /// Past the ends.
    pub repeat: Repeat,
    /// Flat bands, 0 for smooth.
    pub steps: u16,
    /// 0 none, 1 Bayer, 2 noise.
    pub dither: u8,
    /// Dither intensity in quarters.
    pub intensity: u8,
    /// Onto the active layer instead of a new one.
    pub onto_active: bool,
    /// The points, once placed.
    pub points: Option<((i32, i32), (i32, i32))>,
    /// The fill has made an undo step that a redraw replaces.
    pub made: bool,
    /// The layer active when the dialog opened.
    pub base: Option<LayerId>,
}

impl Default for FillDialog {
    fn default() -> Self {
        Self {
            kind: Kind::Linear,
            clockwise: false,
            repeat: Repeat::None,
            steps: 0,
            dither: 1,
            intensity: 4,
            onto_active: false,
            points: None,
            made: false,
            base: None,
        }
    }
}

impl FillDialog {
    /// The fill for the placed points `(a, b)`.
    #[must_use]
    pub fn fill(&self, (a, b): ((i32, i32), (i32, i32))) -> Fill {
        let c = |p: (i32, i32)| (p.0 as f32 + 0.5, p.1 as f32 + 0.5);
        let (pa, pb) = (c(a), c(b));
        let (dx, dy) = (pb.0 - pa.0, pb.1 - pa.1);
        let shape = match self.kind {
            Kind::Linear => Shape::Linear { from: pa, to: pb },
            Kind::Radial => {
                let r = dx.hypot(dy);
                Shape::Radial {
                    center: pa,
                    radius: (r, r),
                }
            }
            Kind::Ellipse => Shape::Radial {
                center: pa,
                radius: (dx.abs(), dy.abs()),
            },
            Kind::Conic => Shape::Conic {
                center: pa,
                start: (-dy).atan2(dx).to_degrees(),
                clockwise: self.clockwise,
            },
        };
        Fill {
            shape,
            repeat: self.repeat,
            steps: self.steps,
            dither: match self.dither {
                1 => Dither::Bayer(4),
                2 => Dither::Random(1),
                _ => Dither::None,
            },
            intensity: f32::from(self.intensity) / 4.0,
        }
    }
}

/// A chip: its label, whether it is on, and what a click sets.
type Choice = (&'static str, bool, fn(&mut FillDialog));

impl Studio {
    /// Opens or closes the dialog; closing keeps the fill.
    pub(crate) fn toggle_fill_dialog(&mut self, cx: &mut Context<Self>) {
        if self.fill_dlg.take().is_none() && self.doc().is_some() {
            self.fill_dlg = Some(FillDialog {
                base: self.doc().and_then(|d| d.layer),
                ..FillDialog::default()
            });
            self.tools.tool = super::tool::Tool::Gradient;
        }
        self.tools.keyed = self.fill_dlg.is_some();
        cx.notify();
    }

    /// Takes the fill back and closes.
    fn cancel_fill(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.fill_dlg.take()
            && d.made
            && let Some(doc) = self.docs.get_mut(self.active)
        {
            doc.sprite.undo();
            doc.layer = d.base;
            doc.refresh();
            doc.view.invalidate_all(&doc.sprite);
        }
        self.tools.keyed = false;
        cx.notify();
    }

    /// Follows the gradient tool while the dialog is open: called after every pointer
    /// event; redraws when the points moved.
    pub(crate) fn follow_fill_points(&mut self, cx: &mut Context<Self>) {
        if self.fill_dlg.is_none() {
            return;
        }
        let now = self
            .input
            .gradient_points()
            .or_else(|| self.input.placed.take());
        if let Some(p) = now
            && p.0 != p.1
            && self.fill_dlg.as_ref().is_some_and(|d| d.points != Some(p))
        {
            if let Some(d) = self.fill_dlg.as_mut() {
                d.points = Some(p);
            }
            self.redraw_fill(cx);
        }
    }

    /// Draws the fill again from the dialog's settings, replacing the last one.
    pub(crate) fn redraw_fill(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.fill_dlg.clone() else {
            return;
        };
        let Some(points) = d.points else {
            return;
        };
        let g = self.gradient.gradient.clone();
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        if d.made {
            doc.sprite.undo();
            doc.layer = d.base;
        }
        let (w, h) = doc.sprite.size();
        let target: Option<LayerId> = if d.onto_active { d.base } else { None };
        let done = paint_fill(w, h, &g, &d.fill(points))
            .and_then(|img| put(&mut doc.sprite, &img, target, d.base, doc.frame, "gradient"));
        let made = match done {
            Ok(l) => {
                doc.layer = Some(l);
                true
            }
            Err(e) => {
                self.notice = Some(e.to_string().into());
                false
            }
        };
        if let Some(x) = self.fill_dlg.as_mut() {
            x.made = made;
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    fn tweak_fill(&mut self, f: impl FnOnce(&mut FillDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.fill_dlg.as_mut() {
            f(d);
        }
        self.redraw_fill(cx);
    }

    /// The dialog, when open.
    pub(crate) fn fill_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.fill_dlg.as_ref()?;
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let chips = |id: &'static str, items: Vec<Choice>| {
            row().children(items.into_iter().enumerate().map(|(i, (label, on, set))| {
                form::chip((id, i), tr(label).to_owned(), on, t)
                    .on_click(cx.listener(move |s, _, _, cx| s.tweak_fill(set, cx)))
            }))
        };
        let shapes = chips(
            "fill-kind",
            vec![
                (mark("linear"), d.kind == Kind::Linear, |d| {
                    d.kind = Kind::Linear
                }),
                (mark("radial"), d.kind == Kind::Radial, |d| {
                    d.kind = Kind::Radial
                }),
                (mark("ellipse"), d.kind == Kind::Ellipse, |d| {
                    d.kind = Kind::Ellipse
                }),
                (mark("conic"), d.kind == Kind::Conic, |d| {
                    d.kind = Kind::Conic
                }),
                (mark("clockwise"), d.clockwise, |d| {
                    d.clockwise = !d.clockwise
                }),
            ],
        );
        let repeats = chips(
            "fill-repeat",
            vec![
                (mark("hold the ends"), d.repeat == Repeat::None, |d| {
                    d.repeat = Repeat::None
                }),
                (mark("repeat"), d.repeat == Repeat::Repeat, |d| {
                    d.repeat = Repeat::Repeat
                }),
                (mark("mirror"), d.repeat == Repeat::Mirror, |d| {
                    d.repeat = Repeat::Mirror
                }),
            ],
        );
        let dithers = chips(
            "fill-dither",
            vec![
                (mark("no dither"), d.dither == 0, |d| d.dither = 0),
                (mark("ordered"), d.dither == 1, |d| d.dither = 1),
                (mark("random"), d.dither == 2, |d| d.dither = 2),
            ],
        );
        let (sm, sv, sp) = form::stepper("fill-steps", d.steps.to_string(), t);
        let (im, iv, ip) = form::stepper(
            "fill-intensity",
            format!("{}%", u16::from(d.intensity) * 25),
            t,
        );
        let steps = row()
            .child(div().text_color(t.muted).child(tr("bands").to_owned()))
            .child(sm.on_click(cx.listener(|s, _, _, cx| {
                s.tweak_fill(|d| d.steps = if d.steps <= 2 { 0 } else { d.steps - 1 }, cx)
            })))
            .child(sv)
            .child(sp.on_click(cx.listener(|s, _, _, cx| {
                s.tweak_fill(|d| d.steps = (d.steps.max(1) + 1).min(64), cx)
            })))
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("dither reach").to_owned()),
            )
            .child(im.on_click(cx.listener(|s, _, _, cx| {
                s.tweak_fill(|d| d.intensity = d.intensity.saturating_sub(1), cx)
            })))
            .child(iv)
            .child(ip.on_click(cx.listener(|s, _, _, cx| {
                s.tweak_fill(|d| d.intensity = (d.intensity + 1).min(4), cx)
            })));
        let onto = form::chip(
            "fill-onto",
            tr("onto the active layer").to_owned(),
            d.onto_active,
            t,
        )
        .on_click(cx.listener(|s, _, _, cx| s.tweak_fill(|d| d.onto_active = !d.onto_active, cx)));
        let hint = if d.points.is_some() {
            tr("drag again on the canvas to move the points")
        } else {
            tr("drag on the canvas from the start (or center) to the end")
        };
        Some(
            panel("fill-dialog", tr("gradient fill").to_owned(), 320.0, t)
                .child(div().text_color(t.muted).child(hint.to_owned()))
                .child(shapes)
                .child(repeats)
                .child(steps)
                .child(dithers)
                .child(onto)
                .child(
                    row()
                        .child(
                            form::button("fill-done", tr("done").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_fill_dialog(cx))),
                        )
                        .child(
                            form::button("fill-cancel", tr("cancel").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.cancel_fill(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_points_make_each_shape() {
        let mut d = FillDialog::default();
        let p = ((2, 2), (6, 5));
        assert!(matches!(d.fill(p).shape, Shape::Linear { .. }));
        d.kind = Kind::Radial;
        let Shape::Radial { radius, .. } = d.fill(p).shape else {
            panic!()
        };
        assert!((radius.0 - 5.0).abs() < 1e-6 && radius.0 == radius.1);
        d.kind = Kind::Ellipse;
        let Shape::Radial { radius, .. } = d.fill(p).shape else {
            panic!()
        };
        assert_eq!(radius, (4.0, 3.0));
        d.kind = Kind::Conic;
        let Shape::Conic { start, .. } = d.fill(((0, 0), (0, -3))).shape else {
            panic!()
        };
        assert!((start - 90.0).abs() < 1e-4, "toward the edge point, up");
    }
}
