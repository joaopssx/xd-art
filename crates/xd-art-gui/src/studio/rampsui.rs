//! The locked ramps part of the shade ink's options: pick which ramp shading follows
//! (or the plain index range), make a ramp from the range, put the current color in or
//! out of the picked ramp, rename it and remove it. Ramps are kept in the document.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_core::ramps::Ramp;
use xd_art_text::{fill, tr};
use xd_art_ui::theme::Palette;

use super::Studio;
use super::field::Target;
use super::inks::{doc_ramps, set_doc_ramps};

impl Studio {
    fn edit_ramps(
        &mut self,
        f: impl FnOnce(
            &mut Vec<Ramp>,
            &mut Option<u8>,
            &super::session::Session,
            xd_art_doc::color::Rgba,
        ),
        cx: &mut Context<Self>,
    ) {
        let fg = self.tools.fg;
        let mut locked = self.tools.inks.locked;
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let mut ramps = doc_ramps(doc);
        let before = ramps.clone();
        f(&mut ramps, &mut locked, doc, fg);
        if ramps != before {
            set_doc_ramps(doc, &ramps);
        }
        self.tools.inks.locked = locked.filter(|&i| usize::from(i) < ramps.len());
        cx.notify();
    }

    /// Renames the picked ramp.
    pub(crate) fn rename_ramp(&mut self, name: &str, cx: &mut Context<Self>) {
        let name = name.to_owned();
        self.edit_ramps(
            move |r, locked, _, _| {
                if let Some(x) = locked.and_then(|i| r.get_mut(usize::from(i))) {
                    *x = Ramp::new(&name, std::mem::take(&mut x.indices));
                }
            },
            cx,
        );
    }

    /// The locked ramps controls.
    pub(crate) fn locked_ramps_view(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let ramps = self.doc().map(doc_ramps).unwrap_or_default();
        let locked = self.tools.inks.locked;
        let chip = |id: (&'static str, usize), text: String, on: bool| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .text_color(if on { t.text } else { t.muted })
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .child(text)
        };
        let mut list = div().flex().flex_wrap().gap_1().child(
            chip(
                ("ramp-pick", 0),
                tr("the range").to_owned(),
                locked.is_none(),
            )
            .on_click(cx.listener(|s, _, _, cx| {
                s.tools.inks.locked = None;
                cx.notify();
            })),
        );
        for (i, r) in ramps.iter().enumerate().take(255) {
            let n = i as u8;
            list = list.child(
                chip(
                    ("ramp-pick", i + 1),
                    fill(tr("{0} ({1})"), &[&r.name, &r.indices.len()]),
                    locked == Some(n),
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.tools.inks.locked = Some(n);
                    cx.notify();
                })),
            );
        }
        let mut actions = div().flex().flex_wrap().gap_1().child(
            chip(
                ("ramp-act", 0),
                tr("new ramp from the range").to_owned(),
                false,
            )
            .on_click(cx.listener(|s, _, _, cx| {
                let range = s.tools.inks.ramp;
                s.edit_ramps(
                    move |r, locked, doc, _| {
                        let last = doc.sprite.palette().len().saturating_sub(1).min(255) as u8;
                        let (a, b) = (range.0.min(last), range.1.min(last));
                        let ids: Vec<u8> = if a <= b {
                            (a..=b).collect()
                        } else {
                            (b..=a).rev().collect()
                        };
                        r.push(Ramp::new(&format!("ramp {}", r.len() + 1), ids));
                        *locked = u8::try_from(r.len() - 1).ok();
                    },
                    cx,
                );
            })),
        );
        if let Some(i) = locked {
            actions = actions
                .child(
                    chip(
                        ("ramp-act", 1),
                        tr("current color in or out").to_owned(),
                        false,
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.edit_ramps(
                            move |r, _, doc, fg| {
                                let index = doc
                                    .sprite
                                    .palette()
                                    .colors()
                                    .position(|c| c == fg)
                                    .and_then(|p| u8::try_from(p).ok());
                                if let (Some(x), Some(index)) = (r.get_mut(usize::from(i)), index) {
                                    x.toggle(index);
                                }
                            },
                            cx,
                        );
                    })),
                )
                .child(self.field_view(Target::RampName, t).unwrap_or_else(|| {
                    let name = ramps
                        .get(usize::from(i))
                        .map(|r| r.name.clone())
                        .unwrap_or_default();
                    chip(("ramp-act", 2), tr("rename").to_owned(), false)
                        .on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.open_field(Target::RampName, &name, cx)
                            }),
                        )
                        .into_any_element()
                }))
                .child(
                    chip(("ramp-act", 3), tr("remove").to_owned(), false).on_click(cx.listener(
                        move |s, _, _, cx| {
                            s.edit_ramps(
                                move |r, locked, _, _| {
                                    if usize::from(i) < r.len() {
                                        r.remove(usize::from(i));
                                    }
                                    *locked = None;
                                },
                                cx,
                            );
                        },
                    )),
                );
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("shade along").to_owned()),
            )
            .child(list)
            .child(actions)
            .into_any_element()
    }
}
