//! The line angles dialog: the angles Shift locks lines to, typed as a list or taken
//! from a preset, kept in the preferences.

use gpui::{AnyElement, Context, div, prelude::*};
use xd_art_paint::line::{ANGLES, parse_angles};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::form;
use xd_art_ui::generating::panel;
use xd_art_ui::theme::Palette;

use super::Studio;
use super::field::Target;

/// The open dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AnglesDialog;

/// The presets: a name and its angles.
fn presets() -> [(&'static str, Vec<f64>); 3] {
    [
        (
            mark("pixel art: flat, 2:1, diagonal, 1:2, upright"),
            ANGLES.to_vec(),
        ),
        (
            mark("every 15 degrees"),
            (0..=6).map(|i| f64::from(i) * 15.0).collect(),
        ),
        (
            mark("only flat, upright and diagonal"),
            vec![0.0, 45.0, 90.0],
        ),
    ]
}

/// `angles` written as the text field shows them.
#[must_use]
pub fn angles_text(angles: &[f64]) -> String {
    angles
        .iter()
        .map(|a| format!("{}", (a * 1000.0).round() / 1000.0))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_angles_dialog(&mut self, cx: &mut Context<Self>) {
        if self.angles_dlg.take().is_none() {
            self.angles_dlg = Some(AnglesDialog);
        }
        cx.notify();
    }

    /// Makes `angles` the ones lines lock to, and keeps them.
    fn set_line_angles(&mut self, angles: Vec<f64>, cx: &mut Context<Self>) {
        self.tools.line_angles.clone_from(&angles);
        self.prefs.line_angles = angles;
        self.store(cx);
    }

    /// The typed list, from the text field.
    pub(crate) fn typed_line_angles(&mut self, text: &str, cx: &mut Context<Self>) {
        let angles = parse_angles(text);
        if angles.is_empty() {
            self.notice = Some(tr("no angle from 0 to 90 in that").to_owned().into());
            cx.notify();
            return;
        }
        self.set_line_angles(angles, cx);
    }

    /// The dialog, when open.
    pub(crate) fn angles_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.angles_dlg?;
        let now = self.tools.line_angles.clone();
        let text = angles_text(&now);
        let field = self.field_view(Target::LineAngles, t).unwrap_or_else(|| {
            let shown = text.clone();
            div()
                .id("angles-edit")
                .px_1()
                .rounded(gpui::px(3.0))
                .border_1()
                .border_color(t.border)
                .text_color(t.text)
                .hover(|d| d.bg(t.elevated))
                .on_click(
                    cx.listener(move |s, _, _, cx| s.open_field(Target::LineAngles, &shown, cx)),
                )
                .child(text.clone())
                .into_any_element()
        });
        let presets =
            div()
                .flex()
                .flex_col()
                .gap_1()
                .children(
                    presets()
                        .into_iter()
                        .enumerate()
                        .map(|(i, (label, angles))| {
                            let on = angles == now;
                            form::chip(("angles-preset", i), tr(label).to_owned(), on, t).on_click(
                                cx.listener(move |s, _, _, cx| {
                                    s.set_line_angles(angles.clone(), cx)
                                }),
                            )
                        }),
                );
        Some(
            panel("angles-dialog", tr("line angles").to_owned(), 300.0, t)
                .child(div().text_color(t.muted).child(tr("with Shift, lines lock to these angles (0 to 90 degrees, used in every direction)").to_owned()))
                .child(field)
                .child(div().text_color(t.muted).child(fill(tr("{0} angles"), &[&now.len()])))
                .child(presets)
                .child(form::button("angles-close", tr("close").to_owned(), t).on_click(cx.listener(|s, _, _, cx| s.toggle_angles_dialog(cx))))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_reads_back_and_presets_hold_pixel_art_angles() {
        assert_eq!(parse_angles(&angles_text(&ANGLES)), ANGLES.to_vec());
        assert_eq!(presets()[1].1.len(), 7);
        assert!(
            presets()
                .iter()
                .all(|(_, a)| a.iter().all(|x| (0.0..=90.0).contains(x)))
        );
    }
}
