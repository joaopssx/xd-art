//! The LAB blend dialog: blends the active layer with another one through CIELAB or
//! LCH onto a new layer, by an amount or by a third layer's lightness.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::layer::LayerId;
use xd_art_paint::labmix::{Blend, Hue, Space, blend_layers};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
#[derive(Clone, Debug, Default)]
pub struct LabDialog {
    /// The settings.
    pub blend: Blend,
    /// The layer blended with the active one.
    pub other: Option<LayerId>,
    /// Every frame instead of the one on screen.
    pub all_frames: bool,
}

/// The spaces offered, in order.
const SPACES: [(Space, &str); 5] = [
    (Space::Lab, mark("LAB")),
    (Space::Lch(Hue::Short), mark("LCH, short way")),
    (Space::Lch(Hue::Long), mark("LCH, long way")),
    (Space::Lch(Hue::Clockwise), mark("LCH, clockwise")),
    (
        Space::Lch(Hue::Counterclockwise),
        mark("LCH, counterclockwise"),
    ),
];

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_lab_dialog(&mut self, cx: &mut Context<Self>) {
        if self.lab_dlg.take().is_none() {
            let Some(doc) = self.doc() else {
                return;
            };
            let other = doc
                .sprite
                .image_layers()
                .into_iter()
                .find(|&l| Some(l) != doc.layer);
            self.lab_dlg = Some(LabDialog {
                other,
                ..LabDialog::default()
            });
        }
        cx.notify();
    }

    fn tweak_lab(&mut self, f: impl FnOnce(&mut LabDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.lab_dlg.as_mut() {
            f(d);
        }
        cx.notify();
    }

    /// Blends and closes the dialog.
    fn apply_lab(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.lab_dlg.take() else {
            return;
        };
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let (Some(a), Some(b)) = (doc.layer, d.other) else {
            self.notice = Some(tr("choose a second layer").to_owned().into());
            cx.notify();
            return;
        };
        let frames: Vec<usize> = if d.all_frames {
            (0..doc.sprite.frame_count()).collect()
        } else {
            vec![doc.frame]
        };
        match blend_layers(&mut doc.sprite, a, b, &frames, &d.blend) {
            Ok((l, clipped)) => {
                doc.layer = Some(l);
                doc.refresh();
                doc.view.invalidate_all(&doc.sprite);
                if clipped > 0 {
                    self.notice = Some(
                        fill(
                            tr("{0} pixels were outside sRGB and lost some chroma"),
                            &[&clipped],
                        )
                        .into(),
                    );
                }
            }
            Err(e) => self.notice = Some(e.to_string().into()),
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn lab_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.lab_dlg.as_ref()?;
        let doc = self.doc()?;
        let s = &doc.sprite;
        let name = |l: LayerId| s.layer(l).map_or_else(String::new, |x| x.name.clone());
        let others: Vec<LayerId> = s
            .image_layers()
            .into_iter()
            .filter(|&l| Some(l) != doc.layer)
            .collect();
        let row = |label: &'static str| {
            div().flex().flex_wrap().items_center().gap_1().child(
                div()
                    .w(px(80.0))
                    .text_color(t.muted)
                    .child(tr(label).to_owned()),
            )
        };
        let with = row(mark("blend with")).children(others.iter().enumerate().map(|(i, &l)| {
            form::chip(("lab-other", i), name(l), d.other == Some(l), t)
                .on_click(cx.listener(move |st, _, _, cx| st.tweak_lab(|d| d.other = Some(l), cx)))
        }));
        let factor = row(mark("amount from"))
            .child(
                form::chip(
                    "lab-factor-none",
                    tr("the number").to_owned(),
                    d.blend.factor.is_none(),
                    t,
                )
                .on_click(cx.listener(|st, _, _, cx| st.tweak_lab(|d| d.blend.factor = None, cx))),
            )
            .children(others.iter().enumerate().map(|(i, &l)| {
                form::chip(("lab-factor", i), name(l), d.blend.factor == Some(l), t).on_click(
                    cx.listener(move |st, _, _, cx| st.tweak_lab(|d| d.blend.factor = Some(l), cx)),
                )
            }));
        let space =
            row(mark("mix in")).children(SPACES.iter().enumerate().map(|(i, &(sp, label))| {
                form::chip(
                    ("lab-space", i),
                    tr(label).to_owned(),
                    d.blend.space == sp,
                    t,
                )
                .on_click(cx.listener(move |st, _, _, cx| st.tweak_lab(|d| d.blend.space = sp, cx)))
            }));
        let (minus, value, plus) = form::stepper(
            "lab-amount",
            format!("{}%", (d.blend.amount * 100.0).round()),
            t,
        );
        let amount = row(mark("amount"))
            .child(minus.on_click(cx.listener(|st, _, _, cx| {
                st.tweak_lab(|d| d.blend.amount = (d.blend.amount - 0.05).max(0.0), cx);
            })))
            .child(value)
            .child(plus.on_click(cx.listener(|st, _, _, cx| {
                st.tweak_lab(|d| d.blend.amount = (d.blend.amount + 0.05).min(1.0), cx);
            })));
        Some(
            panel("lab-dialog", tr("LAB blend").to_owned(), 320.0, t)
                .child(div().text_color(t.muted).child(fill(
                    tr("{0} with another layer, onto a new layer"),
                    &[&doc.layer.map(name).unwrap_or_default()],
                )))
                .child(with)
                .child(space)
                .child(factor)
                .child(amount)
                .child(
                    form::chip("lab-frames", tr("every frame").to_owned(), d.all_frames, t)
                        .on_click(cx.listener(|st, _, _, cx| {
                            st.tweak_lab(|d| d.all_frames = !d.all_frames, cx)
                        })),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            form::button("lab-apply", tr("apply").to_owned(), t)
                                .on_click(cx.listener(|st, _, _, cx| st.apply_lab(cx))),
                        )
                        .child(
                            form::button("lab-close", tr("close").to_owned(), t)
                                .on_click(cx.listener(|st, _, _, cx| st.toggle_lab_dialog(cx))),
                        ),
                )
                .into_any_element(),
        )
    }
}
