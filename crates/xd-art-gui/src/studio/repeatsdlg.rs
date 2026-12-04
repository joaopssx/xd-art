//! The repeated regions dialog: the selection's bounds are the region; "find" marks
//! every copy of it in the active layer (in the frame on screen) on the canvas; after
//! editing the region, "carry to all" copies it onto every copy found, as one undo step.

use gpui::{AnyElement, Context, div, prelude::*};
use xd_art_doc::image::Rect;
use xd_art_paint::repeats::{Found, find, propagate};
use xd_art_text::{fill, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
#[derive(Clone, Debug, Default)]
pub struct RepeatsDialog {
    /// Mirrored copies count.
    pub mirror: bool,
    /// Pixels that may differ.
    pub tolerance: u32,
    /// The region searched for and the copies found.
    pub found: Option<(Rect, Vec<Found>)>,
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_repeats_dialog(&mut self, cx: &mut Context<Self>) {
        if self.repeats_dlg.take().is_none() && self.doc().is_some() {
            self.repeats_dlg = Some(RepeatsDialog::default());
        }
        cx.notify();
    }

    /// The rectangles to mark on the canvas: the region and its copies.
    pub(crate) fn repeat_marks(&self) -> Vec<Rect> {
        let Some((area, copies)) = self.repeats_dlg.as_ref().and_then(|d| d.found.as_ref()) else {
            return Vec::new();
        };
        std::iter::once(*area)
            .chain(
                copies
                    .iter()
                    .map(|c| Rect::new(c.at.0, c.at.1, area.w, area.h)),
            )
            .collect()
    }

    fn find_repeats(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.repeats_dlg.clone() else {
            return;
        };
        let Some(doc) = self.doc() else {
            return;
        };
        let Some(area) = doc
            .sprite
            .selection()
            .and_then(xd_art_doc::selection::Mask::bounds)
        else {
            self.notice = Some(tr("select the region to look for first").to_owned().into());
            cx.notify();
            return;
        };
        let Some(layer) = doc.layer else {
            return;
        };
        let img = xd_art_paint::filter::cel_canvas(&doc.sprite, layer, doc.frame);
        let copies = find(&img, area, d.mirror, d.tolerance);
        if let Some(d) = self.repeats_dlg.as_mut() {
            d.found = Some((area, copies));
        }
        cx.notify();
    }

    fn carry_repeats(&mut self, cx: &mut Context<Self>) {
        let Some((area, copies)) = self.repeats_dlg.as_ref().and_then(|d| d.found.clone()) else {
            return;
        };
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else {
            return;
        };
        // The whole layer, not only the selection: the copies lie outside it.
        let target = xd_art_paint::filter::Target::cel(layer, doc.frame);
        let sel = doc.sprite.selection().cloned();
        doc.sprite.begin("carry to the copies");
        if sel.is_some() {
            doc.sprite.deselect();
        }
        let done =
            xd_art_paint::filter::apply(&mut doc.sprite, "carry to the copies", &target, |img| {
                propagate(img, area, &copies)
            });
        if let Some(m) = &sel {
            let _ = doc.sprite.select(m, xd_art_doc::selection::Op::Replace);
        }
        doc.sprite.commit();
        if let Err(e) = done {
            self.notice = Some(e.to_string().into());
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn repeats_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.repeats_dlg.as_ref()?;
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let (tm, tv, tp) = form::stepper("rep-tol", d.tolerance.to_string(), t);
        let status = match &d.found {
            Some((_, c)) => fill(tr("{0} copies found, marked on the canvas"), &[&c.len()]),
            None => tr("select a region, then find its copies").to_owned(),
        };
        Some(
            panel(
                "repeats-dialog",
                tr("repeated regions").to_owned(),
                300.0,
                t,
            )
            .child(div().text_color(t.muted).child(status))
            .child(
                row()
                    .child(
                        form::chip(
                            "rep-mirror",
                            tr("mirrored copies too").to_owned(),
                            d.mirror,
                            t,
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(d) = s.repeats_dlg.as_mut() {
                                d.mirror = !d.mirror;
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .text_color(t.muted)
                            .child(tr("pixels that may differ").to_owned()),
                    )
                    .child(tm.on_click(cx.listener(|s, _, _, cx| {
                        if let Some(d) = s.repeats_dlg.as_mut() {
                            d.tolerance = d.tolerance.saturating_sub(1);
                        }
                        cx.notify();
                    })))
                    .child(tv)
                    .child(tp.on_click(cx.listener(|s, _, _, cx| {
                        if let Some(d) = s.repeats_dlg.as_mut() {
                            d.tolerance = (d.tolerance + 1).min(64);
                        }
                        cx.notify();
                    }))),
            )
            .child(
                row()
                    .child(
                        form::button("rep-find", tr("find").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.find_repeats(cx))),
                    )
                    .child(
                        form::button(
                            "rep-carry",
                            tr("carry the region to all copies").to_owned(),
                            t,
                        )
                        .on_click(cx.listener(|s, _, _, cx| s.carry_repeats(cx))),
                    )
                    .child(
                        form::button("rep-close", tr("close").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.toggle_repeats_dialog(cx))),
                    ),
            )
            .into_any_element(),
        )
    }
}
