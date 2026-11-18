//! The color mode dialog: pick RGBA, indexed or gray, and for indexed how much to
//! dither, and see how many colors the sprite would have before changing it. The
//! numbers come from converting a copy, made again only when a choice changes.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::color::ColorMode;
use xd_art_doc::sprite::Sprite;
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::propdlg::mode_name;

/// What a conversion would give: palette entries and distinct values drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// Entries in the palette after.
    pub palette: usize,
    /// Different values drawn after, transparency left out.
    pub colors: usize,
}

/// Converts a copy of `s` to `mode` with `dither` and counts.
///
/// # Errors
///
/// The conversion is refused, see `Sprite::set_mode`.
pub fn outcome(s: &Sprite, mode: ColorMode, dither: u8) -> Result<Outcome, String> {
    let mut copy = s.snapshot();
    copy.set_mode_dithered(mode, dither)
        .map_err(|e| e.to_string())?;
    Ok(Outcome {
        palette: if mode == ColorMode::Indexed {
            copy.palette().len()
        } else {
            0
        },
        colors: copy.stats().colors,
    })
}

/// What a result was worked out for: mode, dither and the document's version.
type Choice = (ColorMode, u8, u64);

/// The dialog's state.
pub struct ModeDialog {
    /// The mode to change to.
    pub mode: ColorMode,
    /// Dither strength, 0 to 100.
    pub dither: u8,
    result: Option<(Choice, Result<Outcome, String>)>,
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_mode_dialog(&mut self, cx: &mut Context<Self>) {
        self.mode_dlg = match (self.mode_dlg.take(), self.doc()) {
            (None, Some(d)) => Some(ModeDialog {
                mode: d.sprite.mode(),
                dither: 0,
                result: None,
            }),
            _ => None,
        };
        cx.notify();
    }

    fn change_mode_choice(&mut self, f: impl FnOnce(&mut ModeDialog), cx: &mut Context<Self>) {
        if let Some(d) = self.mode_dlg.as_mut() {
            f(d);
        }
        cx.notify();
    }

    fn apply_mode(&mut self, cx: &mut Context<Self>) {
        let Some((mode, dither)) = self.mode_dlg.as_ref().map(|d| (d.mode, d.dither)) else {
            return;
        };
        if let Some(doc) = self.docs.get_mut(self.active) {
            match doc.sprite.set_mode_dithered(mode, dither) {
                Ok(()) => {
                    doc.refresh();
                    self.mode_dlg = None;
                }
                Err(e) => self.notice = Some(tr(&e.to_string()).to_owned().into()),
            }
        }
        cx.notify();
    }

    /// The dialog.
    pub(crate) fn mode_dialog_view(
        &mut self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let doc = self.docs.get(self.active)?;
        let d = self.mode_dlg.as_mut()?;
        let key = (d.mode, d.dither, doc.sprite.history().version());
        if d.result.as_ref().is_none_or(|(k, _)| *k != key) {
            d.result = Some((key, outcome(&doc.sprite, d.mode, d.dither)));
        }
        let now = doc.sprite.mode();
        let before = doc.sprite.stats().colors;
        let d = self.mode_dlg.as_ref()?;
        let button = |id: (&'static str, usize), text: &str, on: bool| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(if on { t.accent } else { t.border })
                .text_color(if on { t.text } else { t.muted })
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .child(text.to_owned())
        };
        let modes = [ColorMode::Rgba, ColorMode::Indexed, ColorMode::Gray]
            .into_iter()
            .enumerate()
            .map(|(i, m)| {
                button(("mode-pick", i), tr(mode_name(m)), d.mode == m).on_click(
                    cx.listener(move |s, _, _, cx| s.change_mode_choice(|d| d.mode = m, cx)),
                )
            });
        let dithers = [0u8, 25, 50, 75, 100]
            .into_iter()
            .enumerate()
            .map(|(i, v)| {
                button(("mode-dither", i), &format!("{v}%"), d.dither == v).on_click(
                    cx.listener(move |s, _, _, cx| s.change_mode_choice(|d| d.dither = v, cx)),
                )
            });
        let result = match d.result.as_ref().map(|(_, r)| r) {
            Some(Ok(o)) if d.mode == ColorMode::Indexed => div().text_color(t.muted).child(fill(
                tr("{0} colors now, {1} after, in a palette of {2}"),
                &[&before, &o.colors, &o.palette],
            )),
            Some(Ok(o)) => div()
                .text_color(t.muted)
                .child(fill(tr("{0} colors now, {1} after"), &[&before, &o.colors])),
            Some(Err(e)) => div().text_color(t.danger).child(e.clone()),
            None => div(),
        };
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-160.0))
                .w(px(320.0))
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .rounded(px(6.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .text_size(theme::size::small())
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(
                            div()
                                .text_size(theme::size::title())
                                .child(tr("Color mode").to_owned()),
                        )
                        .child(
                            button(("mode-close", 0), tr("close"), false)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_mode_dialog(cx))),
                        ),
                )
                .child(
                    div()
                        .text_color(t.muted)
                        .child(fill(tr("now {0}"), &[&tr(mode_name(now))])),
                )
                .child(div().flex().gap_1().children(modes))
                .when(
                    d.mode == ColorMode::Indexed && now != ColorMode::Indexed,
                    |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().text_color(t.muted).child(tr("dither").to_owned()))
                                .children(dithers),
                        )
                    },
                )
                .child(result)
                .child(
                    div().flex().justify_end().child(
                        button(("mode-apply", 0), tr("Change"), true)
                            .on_click(cx.listener(|s, _, _, cx| s.apply_mode(cx))),
                    ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_doc::image::Rect;

    #[test]
    fn outcomes_count_colors_without_touching_the_sprite() {
        let mut s = Sprite::new(4, 1, ColorMode::Rgba).unwrap();
        let l = s.image_layers()[0];
        s.begin("x");
        let id = s.ensure_cel(l, 0, Rect::new(0, 0, 4, 1)).unwrap();
        let img = s.edit(id, Rect::new(0, 0, 4, 1)).unwrap();
        for x in 0..4 {
            img.set(x, 0, xd_art_doc::color::pack([x as u8 * 60, 0, 0, 255]));
        }
        s.commit();
        let o = outcome(&s, ColorMode::Indexed, 0).unwrap();
        assert_eq!((o.colors, o.palette), (4, 4));
        assert_eq!(outcome(&s, ColorMode::Gray, 0).unwrap().colors, 4);
        assert_eq!(s.mode(), ColorMode::Rgba, "the sprite itself is untouched");
    }
}
