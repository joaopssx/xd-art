//! The alpha tools dialog: transparency to gray, transparency removed over the
//! background color, another layer used as a mask, and trimming the empty border.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::layer::LayerId;
use xd_art_paint::alpha::{MaskBy, alpha_to_gray, mask_with, remove_alpha};
use xd_art_paint::filter::Target;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
#[derive(Clone, Copy, Debug, Default)]
pub struct AlphaDialog {
    /// Every frame instead of the one on screen.
    pub all_frames: bool,
    /// The layer used as a mask.
    pub mask: Option<LayerId>,
    /// Which part of it.
    pub by: MaskBy,
    /// Turned round.
    pub invert: bool,
}

/// What a button of the dialog does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Gray,
    Remove,
    Mask,
    TrimSprite,
    TrimCels,
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_alpha_dialog(&mut self, cx: &mut Context<Self>) {
        if self.alpha_dlg.take().is_none() && self.doc().is_some() {
            self.alpha_dlg = Some(AlphaDialog::default());
        }
        cx.notify();
    }

    fn run_alpha(&mut self, job: Job, cx: &mut Context<Self>) {
        let Some(d) = self.alpha_dlg else {
            return;
        };
        let back = self.tools.bg;
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else {
            self.notice = Some(tr("no layer is active").to_owned().into());
            cx.notify();
            return;
        };
        let frames: Vec<usize> = if d.all_frames {
            (0..doc.sprite.frame_count()).collect()
        } else {
            vec![doc.frame]
        };
        let target = Target {
            layers: vec![layer],
            frames: frames.clone(),
            ..Target::default()
        };
        let s = &mut doc.sprite;
        let done: Result<String, String> = match job {
            Job::Gray => alpha_to_gray(s, &target)
                .map(|n| n.to_string())
                .map_err(|e| e.to_string()),
            Job::Remove => remove_alpha(s, &target, [back[0], back[1], back[2]])
                .map(|n| n.to_string())
                .map_err(|e| e.to_string()),
            Job::Mask => match d.mask {
                Some(m) => mask_with(s, layer, m, &frames, d.by, d.invert)
                    .map(|n| n.to_string())
                    .map_err(|e| e.to_string()),
                None => Err(tr("choose the mask layer").to_owned()),
            },
            Job::TrimSprite => s
                .trim()
                .map(|cut| if cut { "1" } else { "0" }.to_owned())
                .map_err(|e| e.to_string()),
            Job::TrimCels => Ok(s.trim_cels().to_string()),
        };
        match done {
            Ok(n) => self.notice = Some(fill(tr("{0} changed"), &[&n]).into()),
            Err(e) => self.notice = Some(e.into()),
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn alpha_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.alpha_dlg?;
        let doc = self.doc()?;
        let s = &doc.sprite;
        let set = |f: fn(&mut AlphaDialog)| {
            cx.listener(
                move |st: &mut Studio, _: &gpui::ClickEvent, _, cx: &mut Context<Studio>| {
                    if let Some(d) = st.alpha_dlg.as_mut() {
                        f(d);
                    }
                    cx.notify();
                },
            )
        };
        let job = |id: &'static str, label: &'static str, j: Job| {
            form::button(id, tr(label).to_owned(), t)
                .on_click(cx.listener(move |st, _, _, cx| st.run_alpha(j, cx)))
        };
        let masks = div().flex().flex_wrap().gap_1().children(
            s.image_layers()
                .into_iter()
                .filter(|&l| Some(l) != doc.layer)
                .enumerate()
                .map(|(i, l)| {
                    let name = s.layer(l).map_or_else(String::new, |x| x.name.clone());
                    form::chip(("alpha-mask", i), name, d.mask == Some(l), t).on_click(cx.listener(
                        move |st, _, _, cx| {
                            if let Some(d) = st.alpha_dlg.as_mut() {
                                d.mask = Some(l);
                            }
                            cx.notify();
                        },
                    ))
                }),
        );
        Some(
            panel("alpha-dialog", tr("alpha tools").to_owned(), 300.0, t)
                .child(
                    form::chip(
                        "alpha-frames",
                        tr("every frame").to_owned(),
                        d.all_frames,
                        t,
                    )
                    .on_click(set(|d| d.all_frames = !d.all_frames)),
                )
                .child(job("alpha-gray", mark("alpha to gray"), Job::Gray))
                .child(job(
                    "alpha-remove",
                    mark("remove alpha over the background color"),
                    Job::Remove,
                ))
                .child(div().h(px(1.0)).bg(t.border))
                .child(div().text_color(t.muted).child(tr("mask layer").to_owned()))
                .child(masks)
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            form::chip(
                                "alpha-by-light",
                                tr("lightness").to_owned(),
                                d.by == MaskBy::Lightness,
                                t,
                            )
                            .on_click(set(|d| d.by = MaskBy::Lightness)),
                        )
                        .child(
                            form::chip(
                                "alpha-by-alpha",
                                tr("alpha").to_owned(),
                                d.by == MaskBy::Alpha,
                                t,
                            )
                            .on_click(set(|d| d.by = MaskBy::Alpha)),
                        )
                        .child(
                            form::chip("alpha-invert", tr("invert").to_owned(), d.invert, t)
                                .on_click(set(|d| d.invert = !d.invert)),
                        ),
                )
                .child(job("alpha-mask-run", mark("use it as a mask"), Job::Mask))
                .child(div().h(px(1.0)).bg(t.border))
                .child(job(
                    "alpha-trim",
                    mark("trim the empty border"),
                    Job::TrimSprite,
                ))
                .child(job(
                    "alpha-trim-cels",
                    mark("trim every cel"),
                    Job::TrimCels,
                ))
                .child(
                    form::button("alpha-close", tr("close").to_owned(), t)
                        .on_click(cx.listener(|st, _, _, cx| st.toggle_alpha_dialog(cx))),
                )
                .into_any_element(),
        )
    }
}
