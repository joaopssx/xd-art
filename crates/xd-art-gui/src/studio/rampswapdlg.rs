//! The ramp swap dialog: picks a source ramp among the document's locked ramps (or the
//! shade range), shows the active cel recolored with every other ramp side by side as
//! variants, and applies the one clicked to the active layer (frame on screen or every
//! frame) as one undo step.

use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, div, prelude::*, px};
use xd_art_paint::rampswap::{mapping, swap};
use xd_art_text::{fill, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
#[derive(Debug, Default)]
pub struct RampSwapDialog {
    /// The source ramp: a place in the ramp list (the range is last).
    pub from: usize,
    /// Every frame instead of the one on screen.
    pub all_frames: bool,
    /// The previews made last: for which source ramp, history version and frame, and
    /// a picture per target ramp.
    cache: std::cell::RefCell<Option<Cache>>,
    /// Previews replaced, to drop from the window.
    retired: std::cell::RefCell<Vec<Arc<RenderImage>>>,
}

/// Previews made for one source ramp, history version and frame.
#[derive(Clone, Debug)]
struct Cache {
    key: (usize, u64, usize, Option<xd_art_doc::layer::LayerId>),
    pictures: Vec<(usize, Arc<RenderImage>)>,
}

/// Preview side in logical pixels.
const SIDE: f32 = 64.0;

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_rampswap_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.rampswap_dlg.take() {
            // The previews leave the window with the dialog.
            self.recent_retired.extend(d.retired.into_inner());
            self.recent_retired.extend(
                d.cache
                    .into_inner()
                    .into_iter()
                    .flat_map(|c| c.pictures.into_iter().map(|(_, p)| p)),
            );
        } else if self.doc().is_some() {
            self.rampswap_dlg = Some(RampSwapDialog::default());
        }
        cx.notify();
    }

    /// The ramps to choose from, as named color lists: the locked ramps, then the shade
    /// range.
    fn swap_ramps(&self) -> Vec<(String, Vec<[u8; 4]>)> {
        let Some(doc) = self.doc() else {
            return Vec::new();
        };
        let p = doc.sprite.palette();
        let colors = |ids: &[u8]| {
            ids.iter()
                .filter(|&&i| usize::from(i) < p.len())
                .map(|&i| p.get(usize::from(i)))
                .collect::<Vec<_>>()
        };
        let mut out: Vec<(String, Vec<[u8; 4]>)> = super::inks::doc_ramps(doc)
            .iter()
            .map(|r| (r.name.clone(), colors(&r.indices)))
            .collect();
        let (a, b) = self.tools.inks.ramp;
        let range: Vec<u8> = if a <= b {
            (a..=b).collect()
        } else {
            (b..=a).rev().collect()
        };
        out.push((tr("the shade range").to_owned(), colors(&range)));
        out
    }

    fn apply_rampswap(&mut self, to: usize, cx: &mut Context<Self>) {
        let Some((from_i, all_frames)) = self.rampswap_dlg.as_ref().map(|d| (d.from, d.all_frames))
        else {
            return;
        };
        let ramps = self.swap_ramps();
        let (Some(from), Some(target)) = (ramps.get(from_i), ramps.get(to)) else {
            return;
        };
        let map = mapping(&from.1, &target.1);
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else {
            return;
        };
        let frames = if all_frames {
            (0..doc.sprite.frame_count()).collect()
        } else {
            vec![doc.frame]
        };
        let target = xd_art_paint::filter::Target {
            layers: vec![layer],
            frames,
            ..xd_art_paint::filter::Target::default()
        };
        if let Err(e) = xd_art_paint::filter::apply(&mut doc.sprite, "swap ramps", &target, |img| {
            swap(img, &map)
        }) {
            self.notice = Some(e.to_string().into());
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn rampswap_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.rampswap_dlg.as_ref()?;
        let doc = self.doc()?;
        let layer = doc.layer?;
        let ramps = self.swap_ramps();
        let from = d.from.min(ramps.len().saturating_sub(1));
        let key = (from, doc.sprite.history().version(), doc.frame, Some(layer));
        if d.cache.borrow().as_ref().is_none_or(|c| c.key != key) {
            let cel = xd_art_paint::filter::cel_canvas(&doc.sprite, layer, doc.frame);
            let pictures = ramps
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != from)
                .map(|(i, (_, colors))| {
                    let img = swap(&cel, &mapping(&ramps[from].1, colors));
                    let k = (SIDE / img.width().max(img.height()).max(1) as f32).max(1.0);
                    let size = (
                        ((img.width() as f32 * k) as u32).max(1),
                        ((img.height() as f32 * k) as u32).max(1),
                    );
                    let rgba = super::anim::sample(&img, size, [[40, 42, 48], [52, 55, 62]]);
                    (i, Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
                })
                .collect();
            if let Some(old) = d.cache.replace(Some(Cache { key, pictures })) {
                d.retired
                    .borrow_mut()
                    .extend(old.pictures.into_iter().map(|(_, p)| p));
            }
        }
        let pictures = d
            .cache
            .borrow()
            .as_ref()
            .map(|c| c.pictures.clone())
            .unwrap_or_default();
        let mut retired = std::mem::take(&mut *d.retired.borrow_mut());
        let sources = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(ramps.iter().enumerate().map(|(i, (name, _))| {
                form::chip(("swap-from", i), name.clone(), i == from, t).on_click(cx.listener(
                    move |s, _, _, cx| {
                        if let Some(d) = s.rampswap_dlg.as_mut() {
                            d.from = i;
                        }
                        cx.notify();
                    },
                ))
            }));
        let variants = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(pictures.into_iter().map(|(i, pic)| {
                let name = ramps[i].0.clone();
                let gone = std::mem::take(&mut retired);
                div()
                    .id(("swap-to", i))
                    .flex()
                    .flex_col()
                    .items_center()
                    .p_1()
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(t.border)
                    .hover(|s| s.border_color(t.accent))
                    .child(
                        div()
                            .size(px(SIDE))
                            .bg(t.canvas)
                            .child(super::anim::picture(pic, gone)),
                    )
                    .child(div().text_color(t.muted).child(name))
                    .on_click(cx.listener(move |s, _, _, cx| s.apply_rampswap(i, cx)))
            }));
        Some(
            panel("rampswap-dialog", tr("swap ramps").to_owned(), 360.0, t)
                .child(
                    div()
                        .text_color(t.muted)
                        .child(tr("replace the colors of this ramp").to_owned()),
                )
                .child(sources)
                .child(div().text_color(t.muted).child(fill(
                    tr("with another, by place: {0} variants, click one to apply"),
                    &[&ramps.len().saturating_sub(1)],
                )))
                .child(variants)
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            form::chip(
                                "swap-frames",
                                tr("every frame").to_owned(),
                                d.all_frames,
                                t,
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(d) = s.rampswap_dlg.as_mut() {
                                    d.all_frames = !d.all_frames;
                                }
                                cx.notify();
                            })),
                        )
                        .child(
                            form::button("swap-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_rampswap_dialog(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}
