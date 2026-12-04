//! The palette tools dialog: keeps part of the active palette (the colors used in the
//! frame, the layer or the selection, or an index range), adds a built-in palette to
//! it, and copies it to the clipboard to share. Each change shows the resulting count
//! first, warns past the color mode's limit, and is one undo step.

use gpui::{AnyElement, ClipboardItem, Context, div, prelude::*};
use xd_art_core::palops::{self, Share, Swatch};
use xd_art_doc::color::ColorMode;
use xd_art_doc::palette::{Entry, Palette as DocPalette};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// What the next change keeps or adds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Keep {
    /// The colors the frame on screen shows.
    #[default]
    Frame,
    /// The colors the active layer uses in any frame.
    Layer,
    /// The colors shown inside the selection.
    Selection,
    /// The index range.
    Range,
    /// The palette with a built-in one after it.
    Add,
}

/// The open dialog.
#[derive(Clone, Debug, Default)]
pub struct ToolsDialog {
    /// What the change keeps.
    pub keep: Keep,
    /// The index range, both included.
    pub from: usize,
    /// See `from`.
    pub to: usize,
    /// Which built-in palette to add.
    pub builtin: usize,
    /// Drop colors the palette already has when adding.
    pub dedupe: bool,
}

/// The most colors a palette can hold.
const MOST: usize = 256;

fn swatches(p: &DocPalette) -> Vec<Swatch> {
    p.entries()
        .iter()
        .map(|e| Swatch {
            rgba: e.rgba,
            name: e.name.clone(),
        })
        .collect()
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_tools_dialog(&mut self, cx: &mut Context<Self>) {
        if self.paltools_dlg.take().is_none()
            && let Some(doc) = self.doc()
        {
            self.paltools_dlg = Some(ToolsDialog {
                to: doc.sprite.palette().len().saturating_sub(1),
                dedupe: true,
                ..ToolsDialog::default()
            });
        }
        cx.notify();
    }

    /// The palette the dialog's change would make, and how many colors did not fit.
    fn tools_result(&self, d: &ToolsDialog) -> Option<(Vec<Swatch>, usize)> {
        let doc = self.doc()?;
        let s = &doc.sprite;
        let now = swatches(s.palette());
        let frame = |f: usize| xd_art_paint::compose::frame_image(s, f);
        let pixels: Vec<[u8; 4]> = match d.keep {
            Keep::Frame => frame(doc.frame)
                .pixels()
                .map(xd_art_doc::color::unpack)
                .collect(),
            Keep::Selection => {
                let img = frame(doc.frame);
                let sel = s.selection()?;
                let w = img.width();
                img.pixels()
                    .enumerate()
                    .filter(|(i, _)| sel.contains((*i as u32 % w) as i32, (*i as u32 / w) as i32))
                    .map(|(_, v)| xd_art_doc::color::unpack(v))
                    .collect()
            }
            Keep::Layer => {
                let l = doc.layer?;
                (0..s.frame_count())
                    .flat_map(|f| {
                        xd_art_paint::filter::cel_canvas(s, l, f)
                            .pixels()
                            .map(xd_art_doc::color::unpack)
                            .collect::<Vec<_>>()
                    })
                    .collect()
            }
            Keep::Range => return Some((palops::range(&now, d.from, d.to), 0)),
            Keep::Add => {
                let name = xd_art_core::palette::builtin_names().nth(d.builtin)?;
                let other: Vec<Swatch> = xd_art_core::palette::builtin(name)?
                    .colors()
                    .iter()
                    .map(|c| Swatch::new([c[0], c[1], c[2], 255]))
                    .collect();
                return Some(palops::concat(&[&now, &other], d.dedupe, MOST));
            }
        };
        let mut kept = palops::used(&now, pixels.into_iter());
        // The transparent entry stays, whether or not a pixel shows it.
        if let Some(t) = s
            .palette()
            .transparent()
            .and_then(|t| now.get(usize::from(t)))
            && !kept.contains(t)
        {
            kept.insert(0, t.clone());
        }
        Some((kept, 0))
    }

    fn run_tools(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.paltools_dlg.clone() else {
            return;
        };
        let Some((list, _)) = self.tools_result(&d) else {
            return;
        };
        if list.is_empty() {
            self.notice = Some(tr("that would leave no colors").to_owned().into());
            cx.notify();
            return;
        }
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let old = doc.sprite.palette();
        let clear = old.transparent().map(|t| old.get(usize::from(t)));
        let mut p = DocPalette::new(std::iter::empty());
        for (i, sw) in list.iter().enumerate() {
            let _ = p.insert(
                i,
                Entry {
                    rgba: sw.rgba,
                    name: sw.name.clone(),
                },
            );
        }
        if let Some(c) = clear {
            p.set_transparent(
                list.iter()
                    .position(|s| s.rgba == c)
                    .and_then(|i| u8::try_from(i).ok()),
            );
        }
        if let Err(e) = doc.sprite.set_palette(p) {
            self.notice = Some(e.to_string().into());
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    fn share_palette(&mut self, form: Option<Share>, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else {
            return;
        };
        let list = swatches(doc.sprite.palette());
        let text = match form {
            Some(f) => palops::share(&list, f),
            None => {
                xd_art_fmt::palette::write(doc.sprite.palette(), xd_art_fmt::palette::Format::Gpl)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .unwrap_or_default()
            }
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.notice = Some(fill(tr("copied {0} colors"), &[&list.len()]).into());
        cx.notify();
    }

    fn tweak_tools(&mut self, f: impl FnOnce(&mut ToolsDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.paltools_dlg.as_mut() {
            f(d);
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn tools_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.paltools_dlg.as_ref()?;
        let doc = self.doc()?;
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let keeps = [
            (Keep::Frame, mark("used in the frame")),
            (Keep::Layer, mark("used by the layer")),
            (Keep::Selection, mark("used in the selection")),
            (Keep::Range, mark("an index range")),
            (Keep::Add, mark("add a built-in palette")),
        ];
        let keeps = row().children(keeps.into_iter().enumerate().map(|(i, (k, label))| {
            form::chip(("tools-keep", i), tr(label).to_owned(), d.keep == k, t)
                .on_click(cx.listener(move |s, _, _, cx| s.tweak_tools(|d| d.keep = k, cx)))
        }));
        let last = doc.sprite.palette().len().saturating_sub(1);
        let detail = match d.keep {
            Keep::Range => {
                let (am, av, ap) = form::stepper("tools-from", d.from.to_string(), t);
                let (bm, bv, bp) = form::stepper("tools-to", d.to.to_string(), t);
                Some(
                    row()
                        .child(div().text_color(t.muted).child(tr("from").to_owned()))
                        .child(am.on_click(cx.listener(|s, _, _, cx| {
                            s.tweak_tools(|d| d.from = d.from.saturating_sub(1), cx)
                        })))
                        .child(av)
                        .child(ap.on_click(cx.listener(move |s, _, _, cx| {
                            s.tweak_tools(|d| d.from = (d.from + 1).min(last), cx)
                        })))
                        .child(div().text_color(t.muted).child(tr("to").to_owned()))
                        .child(bm.on_click(cx.listener(|s, _, _, cx| {
                            s.tweak_tools(|d| d.to = d.to.saturating_sub(1), cx)
                        })))
                        .child(bv)
                        .child(bp.on_click(cx.listener(move |s, _, _, cx| {
                            s.tweak_tools(|d| d.to = (d.to + 1).min(last), cx)
                        }))),
                )
            }
            Keep::Add => {
                let names: Vec<&str> = xd_art_core::palette::builtin_names().collect();
                let n = names.len().max(1);
                let name = names.get(d.builtin).copied().unwrap_or("");
                let (pm, pv, pp) = form::stepper("tools-builtin", name.to_owned(), t);
                Some(
                    row()
                        .child(pm.on_click(cx.listener(move |s, _, _, cx| {
                            s.tweak_tools(|d| d.builtin = (d.builtin + n - 1) % n, cx)
                        })))
                        .child(pv)
                        .child(pp.on_click(cx.listener(move |s, _, _, cx| {
                            s.tweak_tools(|d| d.builtin = (d.builtin + 1) % n, cx)
                        })))
                        .child(
                            form::chip(
                                "tools-dedupe",
                                tr("without duplicates").to_owned(),
                                d.dedupe,
                                t,
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.tweak_tools(|d| d.dedupe = !d.dedupe, cx)
                            })),
                        ),
                )
            }
            _ => None,
        };
        let limit = if doc.sprite.mode() == ColorMode::Indexed {
            MOST
        } else {
            usize::MAX
        };
        let summary = match self.tools_result(d) {
            Some((list, over)) if over > 0 => {
                fill(tr("{0} colors; {1} more do not fit"), &[&list.len(), &over])
            }
            Some((list, _)) if list.len() > limit => fill(
                tr("{0} colors, past the limit of {1}"),
                &[&list.len(), &limit],
            ),
            Some((list, _)) => fill(tr("the palette will have {0} colors"), &[&list.len()]),
            None => tr("nothing to keep here").to_owned(),
        };
        let shares = row()
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("copy the palette as").to_owned()),
            )
            .child(
                form::button("tools-share-lines", tr("hex lines").to_owned(), t)
                    .on_click(cx.listener(|s, _, _, cx| s.share_palette(Some(Share::Lines), cx))),
            )
            .child(
                form::button("tools-share-slug", tr("link form").to_owned(), t)
                    .on_click(cx.listener(|s, _, _, cx| s.share_palette(Some(Share::Slug), cx))),
            )
            .child(
                form::button("tools-share-gpl", tr("GPL text").to_owned(), t)
                    .on_click(cx.listener(|s, _, _, cx| s.share_palette(None, cx))),
            );
        Some(
            panel(
                "tools-dialog",
                tr("palette subsets and sharing").to_owned(),
                340.0,
                t,
            )
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("make the palette").to_owned()),
            )
            .child(keeps)
            .children(detail)
            .child(div().text_color(t.text).child(summary))
            .child(
                row()
                    .child(
                        form::button("tools-apply", tr("apply").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.run_tools(cx))),
                    )
                    .child(
                        form::button("tools-close", tr("close").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.toggle_tools_dialog(cx))),
                    ),
            )
            .child(div().h(gpui::px(1.0)).bg(t.border))
            .child(shares)
            .into_any_element(),
        )
    }
}
