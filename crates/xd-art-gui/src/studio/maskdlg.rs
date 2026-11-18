//! Saving the selection as an image and loading one back. A picture of another size
//! than the sprite asks how to place it: at the corner, centered or stretched.

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::selection::Op;
use xd_art_fmt::maskfile::{self, Fit, Picture};
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;

impl Studio {
    /// Asks where to save the selection, and saves it there as a gray PNG.
    pub(crate) fn save_mask(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.doc().and_then(|d| d.sprite.selection().cloned()) else {
            self.notice = Some(tr("nothing is selected").into());
            cx.notify();
            return;
        };
        let dir = self
            .doc()
            .and_then(|d| {
                d.path
                    .as_ref()
                    .and_then(|p| p.parent())
                    .map(std::path::Path::to_path_buf)
            })
            .unwrap_or_else(|| std::path::PathBuf::from("."));
        let pick = cx.prompt_for_new_path(&dir, Some("selection.png"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(mut path))) = pick.await else {
                return;
            };
            if path.extension().is_none() {
                path.set_extension("png");
            }
            let saved = cx
                .background_executor()
                .spawn(async move {
                    let bytes = maskfile::write(&m).map_err(|e| e.to_string())?;
                    std::fs::write(&path, bytes).map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |s, cx| {
                s.notice = Some(match saved {
                    Ok(()) => tr("selection saved").to_owned().into(),
                    Err(e) => e.into(),
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Asks for a picture and makes it the selection, asking how to place it when it is
    /// not the sprite's size.
    pub(crate) fn load_mask(&mut self, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Open").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = cx
                .background_executor()
                .spawn(async move {
                    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
                    maskfile::read(&bytes, &xd_art_fmt::container::Limits::default())
                        .map_err(|e| e.to_string())
                })
                .await;
            this.update(cx, |s, cx| {
                match read {
                    Ok(p) => {
                        let fits = s
                            .doc()
                            .is_some_and(|d| d.sprite.size() == (p.width, p.height));
                        if fits {
                            s.place_mask(&p, Fit::Corner);
                        } else {
                            s.mask_fit = Some(p);
                        }
                    }
                    Err(e) => s.notice = Some(e.into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Makes picture `p` the selection, placed by `fit`.
    fn place_mask(&mut self, p: &Picture, fit: Fit) {
        if let Some(d) = self.docs.get_mut(self.active) {
            let m = p.place(d.sprite.size(), fit);
            if m.is_empty() {
                self.notice = Some(tr("nothing in the picture selects anything").into());
            } else {
                let _ = d.sprite.select(&m, Op::Replace);
            }
        }
    }

    /// The question asked when a loaded picture is not the sprite's size.
    pub(crate) fn mask_fit_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.mask_fit.as_ref()?;
        let (w, h) = self.doc()?.sprite.size();
        let choice = |id: &'static str, label: &'static str, fit: Option<Fit>| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(t.border)
                .hover(|d| d.border_color(t.accent))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let (Some(p), Some(fit)) = (s.mask_fit.take(), fit) {
                        s.place_mask(&p, fit);
                    }
                    cx.notify();
                }))
                .child(tr(label).to_owned())
        };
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
                .child(fill(
                    tr("The picture is {0} x {1}, the sprite {2} x {3}. Place it:"),
                    &[&p.width, &p.height, &w, &h],
                ))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(choice(
                            "fit-corner",
                            mark("at the corner"),
                            Some(Fit::Corner),
                        ))
                        .child(choice("fit-center", mark("centered"), Some(Fit::Center)))
                        .child(choice("fit-stretch", mark("stretched"), Some(Fit::Stretch)))
                        .child(choice("fit-cancel", mark("Cancel"), None)),
                )
                .into_any_element(),
        )
    }
}
