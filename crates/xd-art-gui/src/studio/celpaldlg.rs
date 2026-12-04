//! The palette from pictures dialog. One part takes the distinct colors of the active
//! cel, the active layer in every frame, the frame as shown, or the selection in it, in
//! a chosen order and up to a limit, and makes them the palette. The other draws the
//! palette as swatches on a new layer, by columns, swatch size and with or without the
//! index written on each.

use gpui::{AnyElement, Context, div, prelude::*};
use xd_art_core::palops::{Sort, extract};
use xd_art_doc::palette::Palette as DocPalette;
use xd_art_paint::swatches::{Layout, put_swatches};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// Where colors are taken from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// The active layer in the frame on screen.
    #[default]
    Cel,
    /// The active layer in every frame.
    Layer,
    /// The frame as shown.
    Frame,
    /// The frame as shown, inside the selection.
    Selection,
}

/// The open dialog.
#[derive(Clone, Debug)]
pub struct CelPalDialog {
    /// Where colors come from.
    pub from: Source,
    /// Their order.
    pub sort: Sort,
    /// At most this many.
    pub limit: usize,
    /// How swatches are laid out.
    pub layout: Layout,
}

impl Default for CelPalDialog {
    fn default() -> Self {
        Self {
            from: Source::Cel,
            sort: Sort::Seen,
            limit: 64,
            layout: Layout::default(),
        }
    }
}

/// A chip: its label, whether it is on, and what a click sets.
type Choice = (&'static str, bool, fn(&mut CelPalDialog));

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_celpal_dialog(&mut self, cx: &mut Context<Self>) {
        if self.celpal_dlg.take().is_none() && self.doc().is_some() {
            self.celpal_dlg = Some(CelPalDialog::default());
        }
        cx.notify();
    }

    /// The colors the dialog would take, and whether some were left out.
    fn celpal_colors(&self, d: &CelPalDialog) -> Option<(Vec<[u8; 4]>, bool)> {
        let doc = self.doc()?;
        let s = &doc.sprite;
        let unpack = xd_art_doc::color::unpack;
        let pixels: Vec<[u8; 4]> = match d.from {
            Source::Cel => xd_art_paint::filter::cel_canvas(s, doc.layer?, doc.frame)
                .pixels()
                .map(unpack)
                .collect(),
            Source::Layer => {
                let l = doc.layer?;
                (0..s.frame_count())
                    .flat_map(|f| {
                        xd_art_paint::filter::cel_canvas(s, l, f)
                            .pixels()
                            .map(unpack)
                            .collect::<Vec<_>>()
                    })
                    .collect()
            }
            Source::Frame => xd_art_paint::compose::frame_image(s, doc.frame)
                .pixels()
                .map(unpack)
                .collect(),
            Source::Selection => {
                let sel = s.selection()?;
                let img = xd_art_paint::compose::frame_image(s, doc.frame);
                let w = img.width();
                img.pixels()
                    .enumerate()
                    .filter(|(i, _)| sel.contains((*i as u32 % w) as i32, (*i as u32 / w) as i32))
                    .map(|(_, v)| unpack(v))
                    .collect()
            }
        };
        Some(extract(pixels.into_iter(), d.limit, d.sort))
    }

    fn run_celpal(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.celpal_dlg.clone() else {
            return;
        };
        let Some((colors, _)) = self.celpal_colors(&d).filter(|(c, _)| !c.is_empty()) else {
            self.notice = Some(tr("there are no visible colors there").to_owned().into());
            cx.notify();
            return;
        };
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        if let Err(e) = doc.sprite.set_palette(DocPalette::new(colors)) {
            self.notice = Some(e.to_string().into());
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    fn run_swatches(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.celpal_dlg.clone() else {
            return;
        };
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let colors: Vec<[u8; 4]> = doc.sprite.palette().colors().collect();
        match put_swatches(&mut doc.sprite, &colors, &d.layout, doc.layer, doc.frame) {
            Ok(l) => doc.layer = Some(l),
            Err(e) => self.notice = Some(e.to_string().into()),
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    fn tweak_celpal(&mut self, f: impl FnOnce(&mut CelPalDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.celpal_dlg.as_mut() {
            f(d);
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn celpal_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.celpal_dlg.as_ref()?;
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let chips = |id: &'static str, items: Vec<Choice>| {
            row().children(items.into_iter().enumerate().map(|(i, (label, on, set))| {
                form::chip((id, i), tr(label).to_owned(), on, t)
                    .on_click(cx.listener(move |s, _, _, cx| s.tweak_celpal(set, cx)))
            }))
        };
        let froms = chips(
            "celpal-from",
            vec![
                (mark("the cel"), d.from == Source::Cel, |d| {
                    d.from = Source::Cel
                }),
                (
                    mark("the layer, every frame"),
                    d.from == Source::Layer,
                    |d| d.from = Source::Layer,
                ),
                (mark("the frame as shown"), d.from == Source::Frame, |d| {
                    d.from = Source::Frame
                }),
                (mark("the selection"), d.from == Source::Selection, |d| {
                    d.from = Source::Selection
                }),
            ],
        );
        let sorts = chips(
            "celpal-sort",
            vec![
                (mark("as found"), d.sort == Sort::Seen, |d| {
                    d.sort = Sort::Seen
                }),
                (mark("by lightness"), d.sort == Sort::Lightness, |d| {
                    d.sort = Sort::Lightness
                }),
                (mark("by hue"), d.sort == Sort::Hue, |d| d.sort = Sort::Hue),
                (mark("most used first"), d.sort == Sort::Frequency, |d| {
                    d.sort = Sort::Frequency
                }),
            ],
        );
        let stepper = |id: &'static str,
                       label: &'static str,
                       value: String,
                       down: fn(&mut CelPalDialog),
                       up: fn(&mut CelPalDialog)| {
            let (m, v, p) = form::stepper(id, value, t);
            row()
                .child(div().text_color(t.muted).child(tr(label).to_owned()))
                .child(m.on_click(cx.listener(move |s, _, _, cx| s.tweak_celpal(down, cx))))
                .child(v)
                .child(p.on_click(cx.listener(move |s, _, _, cx| s.tweak_celpal(up, cx))))
        };
        let limit = stepper(
            "celpal-limit",
            mark("at most"),
            d.limit.to_string(),
            |d| d.limit = (d.limit / 2).max(2),
            |d| d.limit = (d.limit * 2).min(256),
        );
        let found = match self.celpal_colors(d) {
            Some((c, true)) => fill(tr("{0} colors, more left out"), &[&c.len()]),
            Some((c, false)) => fill(tr("{0} colors"), &[&c.len()]),
            None => tr("nothing to take colors from").to_owned(),
        };
        let l = d.layout;
        let layout = row()
            .child(stepper(
                "celpal-cols",
                mark("columns"),
                l.columns.to_string(),
                |d| d.layout.columns = d.layout.columns.saturating_sub(1).max(1),
                |d| d.layout.columns = (d.layout.columns + 1).min(64),
            ))
            .child(stepper(
                "celpal-cell",
                mark("swatch size"),
                l.cell.to_string(),
                |d| d.layout.cell = d.layout.cell.saturating_sub(1).max(1),
                |d| d.layout.cell = (d.layout.cell + 1).min(64),
            ))
            .child(
                form::chip(
                    "celpal-labels",
                    tr("write the index").to_owned(),
                    l.labels,
                    t,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.tweak_celpal(|d| d.layout.labels = !d.layout.labels, cx)
                })),
            );
        Some(
            panel(
                "celpal-dialog",
                tr("palette from pictures").to_owned(),
                340.0,
                t,
            )
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("take the colors of").to_owned()),
            )
            .child(froms)
            .child(sorts)
            .child(limit)
            .child(div().text_color(t.text).child(found))
            .child(
                form::button("celpal-apply", tr("make them the palette").to_owned(), t)
                    .on_click(cx.listener(|s, _, _, cx| s.run_celpal(cx))),
            )
            .child(div().h(gpui::px(1.0)).bg(t.border))
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("draw the palette as swatches on a new layer").to_owned()),
            )
            .child(layout)
            .child(
                row()
                    .child(
                        form::button("celpal-draw", tr("draw swatches").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.run_swatches(cx))),
                    )
                    .child(
                        form::button("celpal-close", tr("close").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.toggle_celpal_dialog(cx))),
                    ),
            )
            .into_any_element(),
        )
    }
}
