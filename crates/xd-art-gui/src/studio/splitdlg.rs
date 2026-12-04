//! The channels dialog: splitting the active layer by RGB, LAB or color, joining three
//! layers back, and interlacing the active layer with another.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::layer::LayerId;
use xd_art_paint::split::{Split, interlace, merge, split};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
#[derive(Clone, Debug)]
pub struct SplitDialog {
    /// Every frame instead of the one on screen.
    pub all_frames: bool,
    /// Most layers a split by color may make.
    pub most: usize,
    /// The layers picked for joining or interlacing, in the order picked.
    pub picked: Vec<LayerId>,
}

impl Default for SplitDialog {
    fn default() -> Self {
        Self {
            all_frames: false,
            most: 16,
            picked: Vec::new(),
        }
    }
}

/// What a button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Split(Split),
    Merge(bool),
    Interlace(bool),
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_split_dialog(&mut self, cx: &mut Context<Self>) {
        if self.split_dlg.take().is_none() && self.doc().is_some() {
            self.split_dlg = Some(SplitDialog::default());
        }
        cx.notify();
    }

    fn run_split(&mut self, job: Job, cx: &mut Context<Self>) {
        let Some(d) = self.split_dlg.clone() else {
            return;
        };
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
        let s = &mut doc.sprite;
        let done: Result<LayerId, String> = match job {
            Job::Split(how) => split(s, layer, &frames, how)
                .map(|(g, _)| g)
                .map_err(|e| e.to_string()),
            Job::Merge(lab) => match d.picked.as_slice() {
                &[a, b, c] => merge(s, [a, b, c], &frames, lab).map_err(|e| e.to_string()),
                _ => Err(tr("pick three layers, in order").to_owned()),
            },
            Job::Interlace(columns) => match d.picked.first() {
                Some(&other) => {
                    interlace(s, layer, other, &frames, columns).map_err(|e| e.to_string())
                }
                None => Err(tr("pick the other layer").to_owned()),
            },
        };
        match done {
            Ok(l) => doc.layer = Some(l),
            Err(e) => self.notice = Some(e.into()),
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn channels_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.split_dlg.as_ref()?;
        let doc = self.doc()?;
        let s = &doc.sprite;
        let job = |id: &'static str, label: &'static str, j: Job| {
            form::button(id, tr(label).to_owned(), t)
                .on_click(cx.listener(move |st, _, _, cx| st.run_split(j, cx)))
        };
        let (minus, value, plus) = form::stepper("split-most", d.most.to_string(), t);
        let step = |by: i64| {
            cx.listener(
                move |st: &mut Studio, _: &gpui::ClickEvent, _, cx: &mut Context<Studio>| {
                    if let Some(d) = st.split_dlg.as_mut() {
                        d.most = (d.most as i64 + by).clamp(2, 256) as usize;
                    }
                    cx.notify();
                },
            )
        };
        let layers = div().flex().flex_wrap().gap_1().children(
            s.image_layers().into_iter().enumerate().map(|(i, l)| {
                let name = s.layer(l).map_or_else(String::new, |x| x.name.clone());
                let order = d.picked.iter().position(|&p| p == l);
                let text = order.map_or(name.clone(), |k| format!("{} {name}", k + 1));
                form::chip(("split-pick", i), text, order.is_some(), t).on_click(cx.listener(
                    move |st, _, _, cx| {
                        if let Some(d) = st.split_dlg.as_mut() {
                            if let Some(k) = d.picked.iter().position(|&p| p == l) {
                                d.picked.remove(k);
                            } else {
                                d.picked.push(l);
                            }
                        }
                        cx.notify();
                    },
                ))
            }),
        );
        Some(
            panel("split-dialog", tr("channels").to_owned(), 300.0, t)
                .child(
                    form::chip(
                        "split-frames",
                        tr("every frame").to_owned(),
                        d.all_frames,
                        t,
                    )
                    .on_click(cx.listener(|st, _, _, cx| {
                        if let Some(d) = st.split_dlg.as_mut() {
                            d.all_frames = !d.all_frames;
                        }
                        cx.notify();
                    })),
                )
                .child(
                    div()
                        .text_color(t.muted)
                        .child(tr("split the active layer").to_owned()),
                )
                .child(job(
                    "split-rgb",
                    mark("into gray red, green and blue"),
                    Job::Split(Split::Rgb { colored: false }),
                ))
                .child(job(
                    "split-rgb-color",
                    mark("into colored red, green and blue"),
                    Job::Split(Split::Rgb { colored: true }),
                ))
                .child(job(
                    "split-lab",
                    mark("into L, a and b"),
                    Job::Split(Split::Lab),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(job(
                            "split-colors",
                            mark("into one layer per color"),
                            Job::Split(Split::Colors(d.most)),
                        ))
                        .child(
                            div()
                                .text_color(t.muted)
                                .child(fill(tr("at most {0}"), &[&d.most])),
                        )
                        .child(minus.on_click(step(-1)))
                        .child(value)
                        .child(plus.on_click(step(1))),
                )
                .child(div().h(px(1.0)).bg(t.border))
                .child(
                    div()
                        .text_color(t.muted)
                        .child(tr("pick layers to join or interlace").to_owned()),
                )
                .child(layers)
                .child(job(
                    "split-merge",
                    mark("join three into RGB"),
                    Job::Merge(false),
                ))
                .child(job(
                    "split-merge-lab",
                    mark("join three from L, a and b"),
                    Job::Merge(true),
                ))
                .child(job(
                    "split-rows",
                    mark("interlace rows with the first picked"),
                    Job::Interlace(false),
                ))
                .child(job(
                    "split-cols",
                    mark("interlace columns with the first picked"),
                    Job::Interlace(true),
                ))
                .child(
                    form::button("split-close", tr("close").to_owned(), t)
                        .on_click(cx.listener(|st, _, _, cx| st.toggle_split_dialog(cx))),
                )
                .into_any_element(),
        )
    }
}
