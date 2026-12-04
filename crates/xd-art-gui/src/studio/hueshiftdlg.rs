//! The hue shifting ramp editor: grows a ramp around the foreground color whose hue
//! moves with the light (`ramp::hue_shifted`), shows its swatches, and previews it on
//! the sprite live by putting it in place of an existing ramp (a locked ramp or the
//! shade range) on the active layer. Every change redraws the preview as one undo step
//! replacing the last; "keep" leaves it, and can add the colors to the palette, and
//! "cancel" takes it back.

use gpui::{AnyElement, Context, div, prelude::*, px, rgb};
use xd_art_core::ramp::hue_shifted;
use xd_art_paint::rampswap::{mapping, swap};
use xd_art_text::{fill, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
#[derive(Clone, Debug)]
pub struct HueShiftDialog {
    /// The starting color, taken when the dialog opened.
    pub base: [u8; 3],
    /// Steps, 3 to 12.
    pub steps: usize,
    /// Hue shift at the ends, in degrees.
    pub shift: u32,
    /// Lightness spread, in percent.
    pub spread: u32,
    /// The ramp it stands in for: a place in the swap list, or `None` for no preview.
    pub replaces: Option<usize>,
    /// The preview made an undo step that the next one replaces.
    pub made: bool,
}

impl HueShiftDialog {
    /// The ramp as set.
    #[must_use]
    pub fn ramp(&self) -> Vec<[u8; 3]> {
        hue_shifted(
            self.base,
            self.steps,
            self.shift as f32 / 360.0,
            self.spread as f32 / 100.0,
        )
    }
}

impl Studio {
    /// Opens the editor on the foreground color, or closes it keeping the preview.
    pub(crate) fn toggle_hueshift_dialog(&mut self, cx: &mut Context<Self>) {
        if self.hueshift_dlg.take().is_none() && self.doc().is_some() {
            let fg = self.tools.fg;
            self.hueshift_dlg = Some(HueShiftDialog {
                base: [fg[0], fg[1], fg[2]],
                steps: 5,
                shift: 20,
                spread: 60,
                replaces: None,
                made: false,
            });
        }
        cx.notify();
    }

    fn cancel_hueshift(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.hueshift_dlg.take()
            && d.made
            && let Some(doc) = self.docs.get_mut(self.active)
        {
            doc.sprite.undo();
            doc.refresh();
            doc.view.invalidate_all(&doc.sprite);
        }
        cx.notify();
    }

    /// Redraws the live preview from the settings.
    fn preview_hueshift(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.hueshift_dlg.clone() else {
            return;
        };
        let ramps = self.swap_ramps_for_preview();
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        if d.made {
            doc.sprite.undo();
        }
        let mut made = false;
        if let (Some(i), Some(layer)) = (d.replaces, doc.layer)
            && let Some((_, from)) = ramps.get(i)
        {
            let to: Vec<[u8; 4]> = d.ramp().iter().map(|c| [c[0], c[1], c[2], 255]).collect();
            let map = mapping(from, &to);
            let target = xd_art_paint::filter::Target::cel(layer, doc.frame);
            made =
                xd_art_paint::filter::apply(&mut doc.sprite, "hue shifted ramp", &target, |img| {
                    swap(img, &map)
                })
                .is_ok_and(|n| n > 0);
        }
        if let Some(x) = self.hueshift_dlg.as_mut() {
            x.made = made;
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    /// The ramps a preview can stand in for (see the ramp swap dialog).
    fn swap_ramps_for_preview(&self) -> Vec<(String, Vec<[u8; 4]>)> {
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

    fn tweak_hueshift(&mut self, f: impl FnOnce(&mut HueShiftDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.hueshift_dlg.as_mut() {
            f(d);
        }
        self.preview_hueshift(cx);
    }

    fn hueshift_to_palette(&mut self, cx: &mut Context<Self>) {
        let Some(ramp) = self.hueshift_dlg.as_ref().map(HueShiftDialog::ramp) else {
            return;
        };
        if let Some(doc) = self.docs.get_mut(self.active) {
            doc.sprite.begin("add colors");
            for c in ramp {
                let at = doc.sprite.palette().len();
                if doc
                    .sprite
                    .palette_insert(at, [c[0], c[1], c[2], 255])
                    .is_err()
                {
                    break;
                }
            }
            doc.sprite.commit();
            doc.refresh();
        }
        // The preview step is under the palette step now, so it is no longer replaced.
        if let Some(d) = self.hueshift_dlg.as_mut() {
            d.made = false;
        }
        cx.notify();
    }

    /// The editor, when open.
    pub(crate) fn hueshift_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.hueshift_dlg.as_ref()?;
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let swatches = row().children(d.ramp().into_iter().map(|c| {
            div().size(px(22.0)).bg(rgb(u32::from(c[0]) << 16
                | u32::from(c[1]) << 8
                | u32::from(c[2])))
        }));
        let stepper = |id: &'static str,
                       label: String,
                       value: String,
                       down: fn(&mut HueShiftDialog),
                       up: fn(&mut HueShiftDialog)| {
            let (m, v, p) = form::stepper(id, value, t);
            row()
                .child(div().min_w(px(90.0)).text_color(t.muted).child(label))
                .child(m.on_click(cx.listener(move |s, _, _, cx| s.tweak_hueshift(down, cx))))
                .child(v)
                .child(p.on_click(cx.listener(move |s, _, _, cx| s.tweak_hueshift(up, cx))))
        };
        let ramps = self.swap_ramps_for_preview();
        let targets = row()
            .child(
                form::chip(
                    ("hs-to", 0usize),
                    tr("no preview").to_owned(),
                    d.replaces.is_none(),
                    t,
                )
                .on_click(cx.listener(|s, _, _, cx| s.tweak_hueshift(|d| d.replaces = None, cx))),
            )
            .children(ramps.iter().enumerate().map(|(i, (name, _))| {
                form::chip(("hs-to", i + 1), name.clone(), d.replaces == Some(i), t).on_click(
                    cx.listener(move |s, _, _, cx| {
                        s.tweak_hueshift(move |d| d.replaces = Some(i), cx)
                    }),
                )
            }));
        Some(
            panel(
                "hueshift-dialog",
                tr("hue shifted ramp").to_owned(),
                340.0,
                t,
            )
            .child(div().text_color(t.muted).child(
                tr("around the foreground color: shadows lean cool, lights warm").to_owned(),
            ))
            .child(swatches)
            .child(stepper(
                "hs-steps",
                tr("steps").to_owned(),
                d.steps.to_string(),
                |d| d.steps = d.steps.saturating_sub(1).max(3),
                |d| d.steps = (d.steps + 1).min(12),
            ))
            .child(stepper(
                "hs-shift",
                tr("hue shift").to_owned(),
                fill(tr("{0} degrees"), &[&d.shift]),
                |d| d.shift = d.shift.saturating_sub(5),
                |d| d.shift = (d.shift + 5).min(90),
            ))
            .child(stepper(
                "hs-spread",
                tr("lightness spread").to_owned(),
                format!("{}%", d.spread),
                |d| d.spread = d.spread.saturating_sub(10),
                |d| d.spread = (d.spread + 10).min(100),
            ))
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("preview on the active layer in place of").to_owned()),
            )
            .child(targets)
            .child(
                row()
                    .child(
                        form::button("hs-keep", tr("keep").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.toggle_hueshift_dialog(cx))),
                    )
                    .child(
                        form::button(
                            "hs-palette",
                            tr("add the colors to the palette").to_owned(),
                            t,
                        )
                        .on_click(cx.listener(|s, _, _, cx| s.hueshift_to_palette(cx))),
                    )
                    .child(
                        form::button("hs-cancel", tr("cancel").to_owned(), t)
                            .on_click(cx.listener(|s, _, _, cx| s.cancel_hueshift(cx))),
                    ),
            )
            .into_any_element(),
        )
    }
}
