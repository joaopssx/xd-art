//! The copy settings dialog: after a file name is picked for "save a copy", the settings
//! of that format (scale, GIF palette and loop, JPEG quality) with the size the file
//! will have, worked out again when a setting changes.

use std::path::PathBuf;

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_fmt::formats::kind::Kind;
use xd_art_fmt::formats::options::{self, Options};
use xd_art_fmt::gif::Palettes;
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;

/// The dialog's state.
pub struct CopyDialog {
    index: usize,
    path: PathBuf,
    kind: Kind,
    /// The settings.
    pub options: Options,
    /// The file size for `options`, or why it cannot be written, with the settings it
    /// was worked out for.
    size: Option<(Options, Result<usize, String>)>,
}

/// A size in bytes as people read it.
#[must_use]
pub fn bytes(n: usize) -> String {
    if n < 1024 {
        fill(tr("{0} bytes"), &[&n])
    } else if n < 1024 * 1024 {
        fill(tr("{0} KB"), &[&format!("{:.1}", n as f64 / 1024.0)])
    } else {
        fill(
            tr("{0} MB"),
            &[&format!("{:.1}", n as f64 / 1024.0 / 1024.0)],
        )
    }
}

impl Studio {
    /// Opens the dialog for a copy of document `index` at `path`, or writes the copy
    /// right away when its format has no settings.
    pub(crate) fn ask_copy_settings(
        &mut self,
        index: usize,
        path: PathBuf,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kind) = Kind::of_path(&path).filter(|k| options::applies(*k).0) else {
            self.write_copy(index, path, window, cx);
            return;
        };
        let saved = self
            .docs
            .get(index)
            .and_then(|d| {
                d.sprite
                    .meta()
                    .iter()
                    .find(|(k, _)| k == options::META_KEY)
                    .and_then(|(_, v)| Options::parse(v).ok())
            })
            .unwrap_or_default();
        self.copy_dlg = Some(CopyDialog {
            index,
            path,
            kind,
            options: saved,
            size: None,
        });
        cx.notify();
    }

    fn change_copy(&mut self, f: impl FnOnce(&mut Options), cx: &mut Context<Self>) {
        if let Some(d) = self.copy_dlg.as_mut() {
            f(&mut d.options);
        }
        cx.notify();
    }

    fn confirm_copy(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let Some(d) = self.copy_dlg.take() else {
            return;
        };
        if let Some(doc) = self.docs.get_mut(d.index) {
            let text = d.options.to_text();
            if doc
                .sprite
                .meta()
                .iter()
                .all(|(k, v)| k != options::META_KEY || *v != text)
            {
                doc.sprite.set_meta(options::META_KEY, &text);
            }
        }
        self.write_copy(d.index, d.path, window, cx);
    }

    /// The dialog.
    pub(crate) fn copy_dialog_view(
        &mut self,
        t: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let d = self.copy_dlg.as_ref()?;
        if d.size.as_ref().is_none_or(|(o, _)| *o != d.options) {
            let (index, kind, o) = (d.index, d.kind, d.options);
            let size = self
                .docs
                .get(index)
                .map(|doc| {
                    options::encode(kind, &doc.sprite, doc.frame, &o)
                        .map(|b| b.len())
                        .map_err(|e| e.to_string())
                })
                .unwrap_or_else(|| Err(String::new()));
            if let Some(d) = self.copy_dlg.as_mut() {
                d.size = Some((o, size));
            }
        }
        let d = self.copy_dlg.as_ref()?;
        let (_, gif, jpeg) = options::applies(d.kind);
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
        let stepper = |i: usize, label: &str, value: String, f: fn(&mut Options, i32)| {
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(div().text_color(t.muted).child(label.to_owned()))
                .child(
                    button(("copy-less", i), "-", false)
                        .on_click(cx.listener(move |s, _, _, cx| s.change_copy(|o| f(o, -1), cx))),
                )
                .child(div().min_w(px(24.0)).child(value))
                .child(
                    button(("copy-more", i), "+", false)
                        .on_click(cx.listener(move |s, _, _, cx| s.change_copy(|o| f(o, 1), cx))),
                )
        };
        let o = d.options;
        let size = match d.size.as_ref().map(|(_, s)| s) {
            Some(Ok(n)) => div()
                .text_color(t.muted)
                .child(fill(tr("the file will be {0}"), &[&bytes(*n)])),
            Some(Err(e)) => div().text_color(t.danger).child(e.clone()),
            None => div(),
        };
        let name = d
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        Some(
            div()
                .absolute()
                .top(px(80.0))
                .left_1_2()
                .ml(px(-170.0))
                .w(px(340.0))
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
                        .text_size(theme::size::title())
                        .child(fill(tr("Save {0}"), &[&name])),
                )
                .child(stepper(0, tr("scale"), format!("{}x", o.scale), |o, by| {
                    o.scale = o.scale.saturating_add_signed(by).clamp(1, 16);
                }))
                .when(gif, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                button(
                                    ("copy-global", 0),
                                    tr("one palette"),
                                    o.palettes == Palettes::Global,
                                )
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        s.change_copy(|o| o.palettes = Palettes::Global, cx);
                                    },
                                )),
                            )
                            .child(
                                button(
                                    ("copy-local", 0),
                                    tr("a palette per frame"),
                                    o.palettes == Palettes::Local,
                                )
                                .on_click(cx.listener(
                                    |s, _, _, cx| {
                                        s.change_copy(|o| o.palettes = Palettes::Local, cx);
                                    },
                                )),
                            )
                            .child(button(("copy-loop", 0), tr("loop"), o.looping).on_click(
                                cx.listener(|s, _, _, cx| {
                                    s.change_copy(|o| o.looping = !o.looping, cx);
                                }),
                            )),
                    )
                })
                .when(jpeg, |el| {
                    el.child(stepper(1, tr("quality"), o.quality.to_string(), |o, by| {
                        o.quality = (i32::from(o.quality) + by * 5).clamp(1, 100) as u8;
                    }))
                })
                .child(size)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_1()
                        .child(button(("copy-cancel", 0), tr("Cancel"), false).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.copy_dlg = None;
                                cx.notify();
                            }),
                        ))
                        .child(
                            button(("copy-save", 0), tr("Save"), true).on_click(
                                cx.listener(|s, _, window, cx| s.confirm_copy(window, cx)),
                            ),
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
    fn sizes_read_well() {
        assert_eq!(bytes(512), "512 bytes");
        assert_eq!(bytes(2048), "2.0 KB");
        assert_eq!(bytes(3 * 1024 * 1024), "3.0 MB");
    }
}
