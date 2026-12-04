//! The ramp brush dialog: turns on freehand strokes that take their color from a ramp
//! as they go (the locked ramp shading follows, or the shade range), and sets what
//! drives it, the response curve and the low and high limits.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_paint::filter::curve::Curve;
use xd_art_paint::rampbrush::{Drive, RampBrush};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;

/// The response curves offered, by name.
pub const CURVES: [&str; 4] = [
    mark("even"),
    mark("ease in"),
    mark("ease out"),
    mark("smooth"),
];

/// Response curve `i` of [`CURVES`].
#[must_use]
pub fn curve(i: usize) -> Curve {
    match i {
        1 => Curve::new(vec![(0, 0), (128, 48), (255, 255)]),
        2 => Curve::new(vec![(0, 0), (128, 208), (255, 255)]),
        3 => Curve::new(vec![(0, 0), (64, 24), (192, 232), (255, 255)]),
        _ => Curve::identity(),
    }
}

/// The open dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RampBrushDialog {
    /// The response curve, an index into [`CURVES`].
    pub curve: usize,
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_rampbrush_dialog(&mut self, cx: &mut Context<Self>) {
        if self.rampbrush_dlg.take().is_none() {
            self.rampbrush_dlg = Some(RampBrushDialog::default());
        }
        cx.notify();
    }

    /// The ramp strokes follow now: the locked ramp shading follows, or the shade range.
    fn brush_ramp(&self) -> Vec<u8> {
        let Some(doc) = self.doc() else {
            return Vec::new();
        };
        let ink = self.tools.inks;
        if let Some(r) = ink
            .locked
            .and_then(|i| super::inks::doc_ramps(doc).into_iter().nth(usize::from(i)))
        {
            return r.indices;
        }
        let last = doc.sprite.palette().len().saturating_sub(1).min(255) as u8;
        let (a, b) = (ink.ramp.0.min(last), ink.ramp.1.min(last));
        if a <= b {
            (a..=b).collect()
        } else {
            (b..=a).rev().collect()
        }
    }

    fn tweak_rampbrush(&mut self, f: impl FnOnce(&mut RampBrush), cx: &mut Context<Self>) {
        let ramp = self.brush_ramp();
        let curve_i = self.rampbrush_dlg.map_or(0, |d| d.curve);
        let mut b = self.tools.ramp_brush.clone().unwrap_or(RampBrush {
            ramp: Vec::new(),
            drive: Drive::Speed,
            curve: curve(curve_i),
            low: 0,
            high: 255,
        });
        b.ramp = ramp;
        f(&mut b);
        if self.tools.ramp_brush.is_some() {
            self.tools.ramp_brush = Some(b);
        }
        cx.notify();
    }

    /// The dialog, when open.
    pub(crate) fn rampbrush_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.rampbrush_dlg?;
        let on = self.tools.ramp_brush.is_some();
        let b = self.tools.ramp_brush.clone();
        let drive = b.as_ref().map_or(Drive::Speed, |b| b.drive);
        let row = || div().flex().flex_wrap().items_center().gap_1();
        let ramp = self.brush_ramp();
        let toggle = form::chip("rb-on", tr("strokes follow the ramp").to_owned(), on, t).on_click(
            cx.listener(|s, _, _, cx| {
                if s.tools.ramp_brush.take().is_none() {
                    let curve_i = s.rampbrush_dlg.map_or(0, |d| d.curve);
                    s.tools.ramp_brush = Some(RampBrush {
                        ramp: s.brush_ramp(),
                        drive: Drive::Speed,
                        curve: curve(curve_i),
                        low: 0,
                        high: 255,
                    });
                }
                cx.notify();
            }),
        );
        let drives = row()
            .child(
                form::chip(
                    "rb-drive-speed",
                    tr("by speed").to_owned(),
                    drive == Drive::Speed,
                    t,
                )
                .on_click(
                    cx.listener(|s, _, _, cx| s.tweak_rampbrush(|b| b.drive = Drive::Speed, cx)),
                ),
            )
            .child(
                form::chip(
                    "rb-drive-pressure",
                    tr("by pressure").to_owned(),
                    drive == Drive::Pressure,
                    t,
                )
                .on_click(
                    cx.listener(|s, _, _, cx| s.tweak_rampbrush(|b| b.drive = Drive::Pressure, cx)),
                ),
            )
            .child(
                form::chip(
                    "rb-drive-distance",
                    tr("by distance").to_owned(),
                    matches!(drive, Drive::Distance { .. }),
                    t,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.tweak_rampbrush(|b| b.drive = Drive::Distance { period: 16 }, cx)
                })),
            );
        let period = match drive {
            Drive::Distance { period } => {
                let (m, v, p) = form::stepper("rb-period", period.to_string(), t);
                Some(
                    row()
                        .child(
                            div()
                                .text_color(t.muted)
                                .child(tr("pixels per pass").to_owned()),
                        )
                        .child(m.on_click(cx.listener(|s, _, _, cx| {
                            s.tweak_rampbrush(
                                |b| {
                                    if let Drive::Distance { period } = &mut b.drive {
                                        *period = period.saturating_sub(4).max(4);
                                    }
                                },
                                cx,
                            );
                        })))
                        .child(v)
                        .child(p.on_click(cx.listener(|s, _, _, cx| {
                            s.tweak_rampbrush(
                                |b| {
                                    if let Drive::Distance { period } = &mut b.drive {
                                        *period = (*period + 4).min(512);
                                    }
                                },
                                cx,
                            );
                        }))),
                )
            }
            _ => None,
        };
        let table = curve(d.curve).table();
        let preview = div()
            .flex()
            .items_end()
            .h(px(40.0))
            .gap(px(1.0))
            .children((0..32).map(|i| {
                let v = f32::from(table[i * 255 / 31]) / 255.0;
                div().w(px(5.0)).h(px(2.0 + 38.0 * v)).bg(t.accent)
            }));
        let curves = row().children(CURVES.iter().enumerate().map(|(i, label)| {
            form::chip(("rb-curve", i), tr(label).to_owned(), d.curve == i, t).on_click(
                cx.listener(move |s, _, _, cx| {
                    if let Some(d) = s.rampbrush_dlg.as_mut() {
                        d.curve = i;
                    }
                    s.tweak_rampbrush(|b| b.curve = curve(i), cx);
                }),
            )
        }));
        let (low, high) = b.as_ref().map_or((0, 255), |b| (b.low, b.high));
        let limit =
            |id: &'static str, label: &'static str, value: u8, set: fn(&mut RampBrush, i32)| {
                let (m, v, p) = form::stepper(id, format!("{}%", u32::from(value) * 100 / 255), t);
                row()
                    .child(div().text_color(t.muted).child(tr(label).to_owned()))
                    .child(m.on_click(
                        cx.listener(move |s, _, _, cx| s.tweak_rampbrush(|b| set(b, -16), cx)),
                    ))
                    .child(v)
                    .child(p.on_click(
                        cx.listener(move |s, _, _, cx| s.tweak_rampbrush(|b| set(b, 16), cx)),
                    ))
            };
        Some(
            panel("rampbrush-dialog", tr("ramp brush").to_owned(), 300.0, t)
                .child(toggle)
                .child(div().text_color(t.muted).child(fill(
                    tr("along {0} colors: the locked ramp, or the shade range"),
                    &[&ramp.len()],
                )))
                .child(drives)
                .children(period)
                .child(div().text_color(t.muted).child(tr("response").to_owned()))
                .child(curves)
                .child(preview)
                .child(limit("rb-low", mark("lowest"), low, |b, d| {
                    b.low = (i32::from(b.low) + d).clamp(0, i32::from(b.high)) as u8;
                }))
                .child(limit("rb-high", mark("highest"), high, |b, d| {
                    b.high = (i32::from(b.high) + d).clamp(i32::from(b.low), 255) as u8;
                }))
                .child(
                    form::button("rb-close", tr("close").to_owned(), t)
                        .on_click(cx.listener(|s, _, _, cx| s.toggle_rampbrush_dialog(cx))),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curves_keep_their_ends_and_bend_as_named() {
        for (i, name) in CURVES.iter().enumerate() {
            let t = curve(i).table();
            assert_eq!((t[0], t[255]), (0, 255), "{name}");
        }
        assert!(curve(1).table()[128] < 100 && curve(2).table()[128] > 160);
    }
}
