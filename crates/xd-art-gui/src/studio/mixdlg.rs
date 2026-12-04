//! The coverage and mixes dialog. Coverage measures the frame on screen against the
//! palette, lists the colors covered worst with a button to add each, shows the error
//! as a heat map layer and copies a text report. Mixes shows, for the first palette
//! colors, the color a 50% dither of each pair looks like; a click picks the pair and
//! the row below shows its patterns from sparse to dense, a click on one making it the
//! brush (pattern ink, the pair as the two colors).

use gpui::{AnyElement, ClipboardItem, Context, div, prelude::*, px, rgb};
use xd_art_core::settings::DitherMode;
use xd_art_paint::coverage::{Coverage, measure};
use xd_art_paint::ink::pattern_on;
use xd_art_text::{fill, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The open dialog.
#[derive(Clone, Debug)]
pub struct MixDialog {
    /// The last measure, made on request.
    pub coverage: Option<Coverage>,
    /// The pair of palette indices picked.
    pub pair: (usize, usize),
    /// The ordered matrix the patterns use.
    pub matrix: DitherMode,
}

impl Default for MixDialog {
    fn default() -> Self {
        Self {
            coverage: None,
            pair: (0, 1),
            matrix: DitherMode::Bayer4,
        }
    }
}

/// How many palette colors the pair grid shows.
const GRID: usize = 16;
/// The densities offered for a pair.
const LEVELS: [u8; 9] = [0, 32, 64, 96, 128, 160, 192, 224, 255];
/// The distance the heat map reaches full heat at.
const HOT: f32 = 20.0;

fn hex(c: [u8; 4]) -> u32 {
    u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2])
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_mix_dialog(&mut self, cx: &mut Context<Self>) {
        if self.mix_dlg.take().is_none() && self.doc().is_some() {
            self.mix_dlg = Some(MixDialog::default());
        }
        cx.notify();
    }

    fn palette_rgb(&self) -> Vec<[u8; 3]> {
        self.doc()
            .map(|d| {
                d.sprite
                    .palette()
                    .colors()
                    .map(|c| [c[0], c[1], c[2]])
                    .collect()
            })
            .unwrap_or_default()
    }

    fn measure_coverage(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc() else {
            return;
        };
        let img = xd_art_paint::compose::frame_image(&doc.sprite, doc.frame);
        let c = measure(&img, &self.palette_rgb());
        if let Some(d) = self.mix_dlg.as_mut() {
            d.coverage = Some(c);
        }
        cx.notify();
    }

    fn coverage_heat(&mut self, cx: &mut Context<Self>) {
        let Some(img) = self
            .mix_dlg
            .as_ref()
            .and_then(|d| d.coverage.as_ref())
            .and_then(|c| c.heat(HOT).ok())
        else {
            return;
        };
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        match xd_art_paint::gradfill::put(
            &mut doc.sprite,
            &img,
            None,
            doc.layer,
            doc.frame,
            "coverage",
        ) {
            Ok(l) => doc.layer = Some(l),
            Err(e) => self.notice = Some(e.to_string().into()),
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    fn add_missed(&mut self, color: [u8; 3], cx: &mut Context<Self>) {
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let at = doc.sprite.palette().len();
        if let Err(e) = doc
            .sprite
            .palette_insert(at, [color[0], color[1], color[2], 255])
        {
            self.notice = Some(e.to_string().into());
        }
        doc.refresh();
        self.measure_coverage(cx);
    }

    fn copy_report(&mut self, cx: &mut Context<Self>) {
        let pal = self.palette_rgb();
        if let Some(c) = self.mix_dlg.as_ref().and_then(|d| d.coverage.as_ref()) {
            cx.write_to_clipboard(ClipboardItem::new_string(c.report(&pal, 20)));
            self.notice = Some(tr("report copied").to_owned().into());
        }
        cx.notify();
    }

    /// Makes the pattern of the picked pair at `density` the brush.
    fn brush_from_mix(&mut self, density: u8, cx: &mut Context<Self>) {
        let Some(d) = self.mix_dlg.as_ref() else {
            return;
        };
        let (pair, matrix) = (d.pair, d.matrix);
        let Some(doc) = self.doc() else {
            return;
        };
        let p = doc.sprite.palette();
        if pair.0 >= p.len() || pair.1 >= p.len() {
            return;
        }
        let (fg, bg) = (p.get(pair.0), p.get(pair.1));
        self.tools.fg = fg;
        self.tools.bg = bg;
        self.tools.inks.kind = super::inks::Kind::Pattern;
        self.tools.inks.matrix = matrix;
        self.tools.inks.density = density;
        self.tools.inks.fill_gaps = true;
        self.notice = Some(tr("the brush draws that mix").to_owned().into());
        cx.notify();
    }

    fn tweak_mix(&mut self, f: impl FnOnce(&mut MixDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.mix_dlg.as_mut() {
            f(d);
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn mix_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.mix_dlg.as_ref()?;
        let doc = self.doc()?;
        let pal: Vec<[u8; 4]> = doc.sprite.palette().colors().collect();
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let swatch = |c: [u8; 4], size: f32| div().size(px(size)).bg(rgb(hex(c)));
        let mut coverage = div().flex().flex_col().gap_1().child(
            row()
                .child(
                    form::button("mix-measure", tr("measure the frame").to_owned(), t)
                        .on_click(cx.listener(|s, _, _, cx| s.measure_coverage(cx))),
                )
                .children(d.coverage.as_ref().map(|_| {
                    form::button("mix-heat", tr("heat map layer").to_owned(), t)
                        .on_click(cx.listener(|s, _, _, cx| s.coverage_heat(cx)))
                }))
                .children(d.coverage.as_ref().map(|_| {
                    form::button("mix-report", tr("copy the report").to_owned(), t)
                        .on_click(cx.listener(|s, _, _, cx| s.copy_report(cx)))
                })),
        );
        if let Some(c) = &d.coverage {
            coverage = coverage.child(div().text_color(t.text).child(fill(
                tr("mean distance {0}, largest {1}, over {2} pixels"),
                &[
                    &format!("{:.2}", c.mean),
                    &format!("{:.2}", c.max),
                    &c.pixels,
                ],
            )));
            if c.misses.is_empty() {
                coverage = coverage.child(
                    div()
                        .text_color(t.muted)
                        .child(tr("every color is in the palette").to_owned()),
                );
            }
            coverage = coverage.child(row().children(c.misses.iter().take(8).enumerate().map(
                |(i, m)| {
                    let color = m.color;
                    div()
                        .id(("mix-miss", i))
                        .flex()
                        .items_center()
                        .gap_1()
                        .px_1()
                        .rounded(px(3.0))
                        .border_1()
                        .border_color(t.border)
                        .hover(|s| s.bg(t.elevated))
                        .child(swatch([color[0], color[1], color[2], 255], 12.0))
                        .child(div().text_color(t.muted).child(format!("{:.1}", m.error)))
                        .on_click(cx.listener(move |s, _, _, cx| s.add_missed(color, cx)))
                },
            )));
        }
        let n = pal.len().min(GRID);
        let mut grid = div().flex().flex_col();
        for a in 0..n {
            let mut line = div().flex();
            for b in 0..n {
                let (ca, cb) = (pal[a], pal[b]);
                let mid = [0, 1, 2].map(|k| ((u16::from(ca[k]) + u16::from(cb[k])) / 2) as u8);
                line = line.child(
                    div()
                        .id(("mix-pair", a * GRID + b))
                        .size(px(12.0))
                        .bg(rgb(hex([mid[0], mid[1], mid[2], 255])))
                        .when(d.pair == (a, b), |s| s.border_1().border_color(t.accent))
                        .on_click(
                            cx.listener(move |s, _, _, cx| s.tweak_mix(|d| d.pair = (a, b), cx)),
                        ),
                );
            }
            grid = grid.child(line);
        }
        let mut matrices = row();
        for (i, (m, label)) in [
            (DitherMode::Bayer2, "2x2"),
            (DitherMode::Bayer4, "4x4"),
            (DitherMode::Bayer8, "8x8"),
        ]
        .into_iter()
        .enumerate()
        {
            matrices = matrices.child(
                form::chip(("mix-matrix", i), label.to_owned(), d.matrix == m, t)
                    .on_click(cx.listener(move |s, _, _, cx| s.tweak_mix(|d| d.matrix = m, cx))),
            );
        }
        let mut levels = row();
        if d.pair.0 < pal.len() && d.pair.1 < pal.len() {
            let (ca, cb, matrix) = (pal[d.pair.0], pal[d.pair.1], d.matrix);
            for (i, density) in LEVELS.into_iter().enumerate() {
                let mut sample = div()
                    .id(("mix-level", i))
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(t.border)
                    .hover(|s| s.border_color(t.accent))
                    .on_click(cx.listener(move |s, _, _, cx| s.brush_from_mix(density, cx)));
                for y in 0..8 {
                    let mut line = div().flex();
                    for x in 0..8 {
                        line = line.child(swatch(
                            if pattern_on(matrix, density, x, y) {
                                ca
                            } else {
                                cb
                            },
                            3.0,
                        ));
                    }
                    sample = sample.child(line);
                }
                levels = levels.child(sample);
            }
        }
        Some(
            panel(
                "mix-dialog",
                tr("coverage and dither mixes").to_owned(),
                340.0,
                t,
            )
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("how well the palette covers the frame").to_owned()),
            )
            .child(coverage)
            .child(div().h(px(1.0)).bg(t.border))
            .child(
                div()
                    .text_color(t.muted)
                    .child(tr("pick a pair, then a pattern to brush with").to_owned()),
            )
            .child(grid)
            .child(matrices)
            .child(levels)
            .child(
                form::button("mix-close", tr("close").to_owned(), t)
                    .on_click(cx.listener(|s, _, _, cx| s.toggle_mix_dialog(cx))),
            )
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_levels_run_from_one_color_to_the_other() {
        let count = |density| {
            (0..4)
                .flat_map(|y| (0..4).map(move |x| (x, y)))
                .filter(|&(x, y)| pattern_on(DitherMode::Bayer4, density, x, y))
                .count()
        };
        assert_eq!(count(LEVELS[0]), 0);
        assert_eq!(count(LEVELS[4]), 8, "half");
        assert_eq!(count(LEVELS[8]), 16);
    }
}
