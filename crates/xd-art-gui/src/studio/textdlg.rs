//! The text dialog: type a line, pick a font, see it, and place it on a new layer in
//! the current color. The placed text is selected, so the move tool takes it from
//! there. Fonts other than the built-in one are read from the `fonts` folder next to
//! the config file only when the font list is opened.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, div, prelude::*, px};
use xd_art_doc::color::{ColorMode, pack};
use xd_art_doc::image::Image;
use xd_art_paint::text::{self, Font};
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::field::Target;

/// The folder of the user's fonts.
#[must_use]
pub fn dir() -> Option<PathBuf> {
    crate::config::path().and_then(|p| p.parent().map(|d| d.join("fonts")))
}

/// The font files in `dir` (`.bdf` and `.txt`), sorted.
#[must_use]
pub fn font_files(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| {
            r.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| {
                    p.extension().is_some_and(|e| {
                        e.eq_ignore_ascii_case("bdf") || e.eq_ignore_ascii_case("txt")
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// `text` in `font` as RGBA pixels of `color`, and which pixels are drawn.
#[must_use]
pub fn render(font: &Font, text: &str, color: [u8; 4]) -> (Image, Vec<bool>) {
    let laid = text::lay_out(font, text);
    let (w, h) = laid.size;
    let mut img = Image::new(w, h, ColorMode::Rgba).unwrap_or_else(|_| {
        Image::new(1, 1, ColorMode::Rgba).expect("a 1x1 image can always be made")
    });
    for y in 0..h.min(img.height()) {
        for x in 0..w.min(img.width()) {
            if laid.at(x, y) {
                img.put(x, y, pack(color));
            }
        }
    }
    (img, laid.bits)
}

/// The dialog's state.
pub struct TextDialog {
    /// The text to place.
    pub text: String,
    font: Font,
    /// Fonts found in the folder, once the list was opened.
    files: Option<Vec<PathBuf>>,
    preview: Option<(String, String, Arc<RenderImage>)>,
    retired: Vec<Arc<RenderImage>>,
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_text_dialog(&mut self, cx: &mut Context<Self>) {
        self.text_dlg = match self.text_dlg.take() {
            Some(d) => {
                self.recent_retired.extend(d.preview.map(|p| p.2));
                self.recent_retired.extend(d.retired);
                None
            }
            None => Some(TextDialog {
                text: String::new(),
                font: text::builtin(),
                files: None,
                preview: None,
                retired: Vec::new(),
            }),
        };
        cx.notify();
    }

    fn list_fonts(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = self.text_dlg.as_mut() {
            d.files = Some(dir().map(|d| font_files(&d)).unwrap_or_default());
        }
        cx.notify();
    }

    fn pick_font(&mut self, file: Option<PathBuf>, cx: &mut Context<Self>) {
        let font = match &file {
            None => Ok(text::builtin()),
            Some(p) => text::load(p),
        };
        match font {
            Ok(f) => {
                if let Some(d) = self.text_dlg.as_mut() {
                    d.font = f;
                    d.files = None;
                }
            }
            Err(e) => {
                let name = file.map(|p| p.display().to_string()).unwrap_or_default();
                self.notice = Some(fill(tr("could not open {0}: {1}"), &[&name, &e]).into());
            }
        }
        cx.notify();
    }

    fn paste_text(&mut self, cx: &mut Context<Self>) {
        let typed = cx.read_from_clipboard().and_then(|i| i.text());
        if let (Some(t), Some(d)) = (typed, self.text_dlg.as_mut()) {
            // One line per paste, as the field holds one; line breaks become spaces.
            d.text = t.replace(['\r', '\n'], " ").chars().take(256).collect();
        }
        cx.notify();
    }

    /// Places the text on a new layer, in the middle of the canvas, selected.
    fn place_text(&mut self, cx: &mut Context<Self>) {
        let Some(d) = self.text_dlg.as_ref() else {
            return;
        };
        if d.text.is_empty() {
            return;
        }
        let (img, shape) = render(&d.font, &d.text, self.tools.fg);
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let (w, h) = doc.sprite.size();
        let at = (
            (w as i32 - img.width() as i32) / 2,
            (h as i32 - img.height() as i32) / 2,
        );
        let made = super::clip::Clip::from_pixels(img, shape, at)
            .and_then(|c| super::clip::paste(doc, &c, false));
        match made {
            Ok(()) => self.toggle_text_dialog(cx),
            Err(e) => {
                self.notice = Some(tr(&e).to_owned().into());
                cx.notify();
            }
        }
    }

    /// The dialog.
    pub(crate) fn text_dialog_view(
        &mut self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let fg = self.tools.fg;
        let dpr = self.dpr;
        let d = self.text_dlg.as_mut()?;
        let shown = if d.text.is_empty() {
            "Abc 123".to_owned()
        } else {
            d.text.clone()
        };
        if d.preview
            .as_ref()
            .is_none_or(|(s, f, _)| *s != shown || *f != d.font.name)
        {
            let (img, _) = render(&d.font, &shown, fg);
            let k = ((360.0 * dpr / img.width().max(1) as f32).floor() as u32)
                .clamp(1, (4.0 * dpr) as u32 + 1);
            let size = (img.width() * k, img.height() * k);
            let rgba = super::anim::sample(&img, size, [[40, 42, 48], [52, 55, 62]]);
            let fresh = Arc::new(RenderImage::new(vec![image::Frame::new(rgba)]));
            if let Some((_, _, old)) = d.preview.replace((shown, d.font.name.clone(), fresh)) {
                d.retired.push(old);
            }
        }
        let retired = std::mem::take(&mut d.retired);
        let d = self.text_dlg.as_ref()?;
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
        let current = d.text.clone();
        let field = self.field_view(Target::Text, t).unwrap_or_else(|| {
            div()
                .id("text-field")
                .flex_1()
                .px_1()
                .h(px(18.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(t.border)
                .text_color(if current.is_empty() { t.muted } else { t.text })
                .child(if current.is_empty() {
                    tr("click to type").to_owned()
                } else {
                    current.clone()
                })
                .on_click(cx.listener(move |s, _, _, cx| s.open_field(Target::Text, &current, cx)))
                .into_any_element()
        });
        let fonts = d.files.as_ref().map(|files| {
            let builtin = button(("text-font", 0), tr("Studio 5x7 (built in)"), false)
                .on_click(cx.listener(|s, _, _, cx| s.pick_font(None, cx)));
            let others = files.iter().enumerate().map(|(i, p)| {
                let path = p.clone();
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                button(("text-font", i + 1), &name, false)
                    .on_click(cx.listener(move |s, _, _, cx| s.pick_font(Some(path.clone()), cx)))
            });
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .child(builtin)
                .children(others)
                .when(files.is_empty(), |el| {
                    el.child(
                        div()
                            .text_color(t.muted)
                            .child(tr("no font files in the fonts folder yet").to_owned()),
                    )
                })
        });
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-200.0))
                .w(px(400.0))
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
                                .child(tr("Text").to_owned()),
                        )
                        .child(
                            button(("text-close", 0), tr("close"), false)
                                .on_click(cx.listener(|s, _, _, cx| s.toggle_text_dialog(cx))),
                        ),
                )
                .child(
                    div().flex().gap_1().child(field).child(
                        button(("text-paste", 0), tr("paste"), false)
                            .on_click(cx.listener(|s, _, _, cx| s.paste_text(cx))),
                    ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .text_color(t.muted)
                                .child(fill(tr("font: {0}"), &[&d.font.name])),
                        )
                        .child(
                            button(("text-fonts", 0), tr("other fonts"), d.files.is_some())
                                .on_click(cx.listener(|s, _, _, cx| s.list_fonts(cx))),
                        ),
                )
                .children(fonts)
                .child(
                    div()
                        .w_full()
                        .h(px(80.0))
                        .rounded(px(3.0))
                        .bg(t.canvas)
                        .when_some(d.preview.as_ref().map(|p| p.2.clone()), |el, img| {
                            el.child(super::anim::picture(img, retired))
                        }),
                )
                .child(
                    div().flex().justify_end().child(
                        button(("text-place", 0), tr("Place"), true)
                            .on_click(cx.listener(|s, _, _, cx| s.place_text(cx))),
                    ),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rendered_text_has_the_color_where_drawn() {
        let (img, shape) = render(&text::builtin(), "I", [10, 20, 30, 255]);
        assert_eq!((img.width(), img.height()), (4, 8));
        assert_eq!(xd_art_doc::color::unpack(img.at(0, 0)), [10, 20, 30, 255]);
        assert_eq!(
            xd_art_doc::color::unpack(img.at(3, 0))[3],
            0,
            "spacing stays clear"
        );
        assert_eq!(shape.len(), 32);
        assert!(font_files(std::path::Path::new("no such folder")).is_empty());
    }
}
