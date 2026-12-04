//! The gradient outline dialog: outlines the active layer with the gradient editor's
//! gradient, by width, distance and placement, onto a new layer or baked in.

use gpui::{AnyElement, Context, div, prelude::*};
use xd_art_paint::gradoutline::{Metric, Outline, Place, outline_in};
use xd_art_text::{mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
#[derive(Clone, Debug, Default)]
pub struct OutlineDialog {
    /// The outline.
    pub outline: Outline,
    /// Into the layer itself instead of a new one.
    pub bake: bool,
    /// Every frame instead of the one on screen.
    pub all_frames: bool,
}

/// A chip: its label, whether it is on, and what a click sets.
type Choice = (&'static str, bool, fn(&mut OutlineDialog));

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_outline_dialog(&mut self, cx: &mut Context<Self>) {
        if self.outline_dlg.take().is_none() && self.doc().is_some() {
            self.outline_dlg = Some(OutlineDialog::default());
        }
        cx.notify();
    }

    fn run_outline(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.outline_dlg.clone() else {
            return;
        };
        let g = self.gradient.gradient.clone();
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else {
            return;
        };
        let frames: Vec<usize> = if d.all_frames {
            (0..doc.sprite.frame_count()).collect()
        } else {
            vec![doc.frame]
        };
        match outline_in(&mut doc.sprite, layer, &frames, &d.outline, &g, d.bake) {
            Ok(l) => doc.layer = Some(l),
            Err(e) => self.notice = Some(e.to_string().into()),
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    fn tweak_outline(&mut self, f: impl FnOnce(&mut OutlineDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.outline_dlg.as_mut() {
            f(d);
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn outline_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.outline_dlg.as_ref()?;
        let o = d.outline;
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let chips = |id: &'static str, items: Vec<Choice>| {
            row().children(items.into_iter().enumerate().map(|(i, (label, on, set))| {
                form::chip((id, i), tr(label).to_owned(), on, t)
                    .on_click(cx.listener(move |s, _, _, cx| s.tweak_outline(set, cx)))
            }))
        };
        let (wm, wv, wp) = form::stepper("outline-width", o.width.to_string(), t);
        let width = row()
            .child(div().text_color(t.muted).child(tr("width").to_owned()))
            .child(wm.on_click(cx.listener(|s, _, _, cx| {
                s.tweak_outline(
                    |d| d.outline.width = d.outline.width.saturating_sub(1).max(1),
                    cx,
                );
            })))
            .child(wv)
            .child(wp.on_click(cx.listener(|s, _, _, cx| {
                s.tweak_outline(|d| d.outline.width = (d.outline.width + 1).min(64), cx);
            })));
        let metrics = chips(
            "outline-metric",
            vec![
                (
                    mark("square corners (8 neighbours)"),
                    o.metric == Metric::Chebyshev,
                    |d| {
                        d.outline.metric = Metric::Chebyshev;
                    },
                ),
                (
                    mark("diamond corners (4 neighbours)"),
                    o.metric == Metric::Manhattan,
                    |d| {
                        d.outline.metric = Metric::Manhattan;
                    },
                ),
                (mark("round corners"), o.metric == Metric::Euclidean, |d| {
                    d.outline.metric = Metric::Euclidean;
                }),
            ],
        );
        let places = chips(
            "outline-place",
            vec![
                (mark("outside"), o.place == Place::Outside, |d| {
                    d.outline.place = Place::Outside
                }),
                (mark("inside"), o.place == Place::Inside, |d| {
                    d.outline.place = Place::Inside
                }),
                (mark("centered"), o.place == Place::Centered, |d| {
                    d.outline.place = Place::Centered
                }),
            ],
        );
        let more = chips(
            "outline-more",
            vec![
                (mark("bake into the layer"), d.bake, |d| d.bake = !d.bake),
                (mark("every frame"), d.all_frames, |d| {
                    d.all_frames = !d.all_frames
                }),
            ],
        );
        Some(
            panel(
                "outline-dialog",
                tr("gradient outline").to_owned(),
                300.0,
                t,
            )
            .child(
                div().text_color(t.muted).child(
                    tr("colored from near to far by the gradient editor's gradient").to_owned(),
                ),
            )
            .child(width)
            .child(metrics)
            .child(places)
            .child(more)
            .child(
                row()
                    .child(
                        form::button("outline-apply", tr("apply").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.run_outline(cx))),
                    )
                    .child(
                        form::button("outline-close", tr("close").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.toggle_outline_dialog(cx))),
                    ),
            )
            .into_any_element(),
        )
    }
}
