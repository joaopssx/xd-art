//! The jaggies review: finds irregular steps in the active layer's lines in the frame
//! on screen, lists them, marks them on the canvas, and fixes the accepted ones (one at
//! a time or all at once, each press one undo step). Rejected ones leave the list.

use gpui::{AnyElement, Context, div, prelude::*};
use xd_art_paint::jaggies::{Jag, Kind, find, fix};
use xd_art_text::{fill, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog: the suggestions still waiting.
#[derive(Clone, Debug, Default)]
pub struct JagsDialog {
    /// Suggestions not yet taken or left.
    pub waiting: Vec<Jag>,
}

/// How many rows the list shows.
const SHOWN: usize = 12;

impl Studio {
    /// Opens the dialog with a fresh search, or closes it.
    pub(crate) fn toggle_jags_dialog(&mut self, cx: &mut Context<Self>) {
        if self.jags_dlg.take().is_none() {
            self.jags_dlg = Some(JagsDialog {
                waiting: self.find_jags(),
            });
        }
        cx.notify();
    }

    fn find_jags(&self) -> Vec<Jag> {
        let Some(doc) = self.doc() else {
            return Vec::new();
        };
        let Some(layer) = doc.layer else {
            return Vec::new();
        };
        find(&xd_art_paint::filter::cel_canvas(
            &doc.sprite,
            layer,
            doc.frame,
        ))
    }

    /// The places to mark on the canvas.
    pub(crate) fn jag_marks(&self) -> Vec<(i32, i32)> {
        self.jags_dlg
            .as_ref()
            .map(|d| d.waiting.iter().map(|j| j.at).collect())
            .unwrap_or_default()
    }

    /// Fixes `jags` in the active layer as one undo step.
    fn accept_jags(&mut self, jags: Vec<Jag>, cx: &mut Context<Self>) {
        if let Some(doc) = self.docs.get_mut(self.active)
            && let Some(layer) = doc.layer
        {
            let target = xd_art_paint::filter::Target::cel(layer, doc.frame);
            if let Err(e) =
                xd_art_paint::filter::apply(&mut doc.sprite, "fix jaggies", &target, |img| {
                    fix(img, &jags, 0)
                })
            {
                self.notice = Some(e.to_string().into());
            }
            doc.refresh();
            doc.view.invalidate_all(&doc.sprite);
        }
        // Fixes move pixels, so what is left is found again.
        let fresh = self.find_jags();
        if let Some(d) = self.jags_dlg.as_mut() {
            d.waiting = fresh;
        }
        cx.notify();
    }

    fn reject_jag(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(d) = self.jags_dlg.as_mut()
            && i < d.waiting.len()
        {
            d.waiting.remove(i);
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn jags_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.jags_dlg.as_ref()?;
        let rows = d.waiting.iter().take(SHOWN).enumerate().map(|(i, j)| {
            let what = match j.kind {
                Kind::Corner => tr("doubled corner"),
                Kind::Bump => tr("pixel out of its run"),
            };
            let jag = *j;
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .flex_1()
                        .text_color(t.text)
                        .child(fill(tr("{0} at {1}, {2}"), &[&what, &j.at.0, &j.at.1])),
                )
                .child(
                    form::button(("jag-take", i), tr("fix").to_owned(), t)
                        .on_click(cx.listener(move |s, _, _, cx| s.accept_jags(vec![jag], cx))),
                )
                .child(
                    form::button(("jag-leave", i), tr("leave").to_owned(), t)
                        .on_click(cx.listener(move |s, _, _, cx| s.reject_jag(i, cx))),
                )
        });
        let all = d.waiting.clone();
        Some(
            panel("jags-dialog", tr("jaggies").to_owned(), 320.0, t)
                .child(div().text_color(t.muted).child(fill(
                    tr("{0} found in the active layer, marked on the canvas"),
                    &[&d.waiting.len()],
                )))
                .children(rows)
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            form::button("jag-all", tr("fix all").to_owned(), t).on_click(
                                cx.listener(move |s, _, _, cx| s.accept_jags(all.clone(), cx)),
                            ),
                        )
                        .child(
                            form::button("jag-again", tr("look again").to_owned(), t).on_click(
                                cx.listener(|s, _, _, cx| {
                                    let fresh = s.find_jags();
                                    if let Some(d) = s.jags_dlg.as_mut() {
                                        d.waiting = fresh;
                                    }
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(
                            form::button("jag-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_jags_dialog(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}
