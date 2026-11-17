//! The extensions dialog: what is installed, turn each on or off, remove it, or
//! install one from its `extension.json`. The folder is read when the dialog opens,
//! never at startup.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, PromptLevel, Window, div, prelude::*, px};
use xd_art_lua::extensions::{self, Installed};
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;

/// The folder extensions are installed into.
#[must_use]
pub fn root() -> Option<PathBuf> {
    crate::config::path().and_then(|p| p.parent().map(|d| d.join("extensions")))
}

/// What the dialog shows.
pub struct ExtDialog {
    found: Vec<Installed>,
    errors: Vec<String>,
}

impl ExtDialog {
    fn read() -> Self {
        let (found, errors) = root().map(|r| extensions::list(&r)).unwrap_or_default();
        Self { found, errors }
    }
}

impl Studio {
    /// Opens or closes the dialog.
    pub(crate) fn toggle_extensions(&mut self, cx: &mut Context<Self>) {
        self.ext_dlg = match self.ext_dlg {
            Some(_) => None,
            None => Some(ExtDialog::read()),
        };
        cx.notify();
    }

    fn reread_extensions(&mut self, cx: &mut Context<Self>) {
        if self.ext_dlg.is_some() {
            self.ext_dlg = Some(ExtDialog::read());
        }
        cx.notify();
    }

    fn pick_extension(&mut self, cx: &mut Context<Self>) {
        let pick = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Install").into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = pick.await else {
                return;
            };
            this.update(cx, |s, cx| {
                if let Some(p) = paths.first() {
                    s.install_extension(p, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Installs the extension whose manifest is `manifest`.
    pub(crate) fn install_extension(&mut self, manifest: &Path, cx: &mut Context<Self>) {
        let Some(r) = root() else { return };
        let done = std::fs::create_dir_all(&r)
            .map_err(|e| e.to_string())
            .and_then(|()| extensions::install(manifest, &r));
        self.notice = Some(match done {
            Ok(e) => fill(
                tr("installed {0} {1}"),
                &[&e.manifest.name, &e.manifest.version],
            )
            .into(),
            Err(e) => fill(tr("could not install: {0}"), &[&e]).into(),
        });
        self.reread_extensions(cx);
    }

    fn switch_extension(&mut self, dir: &Path, on: bool, cx: &mut Context<Self>) {
        if let Err(e) = extensions::set_enabled(dir, on) {
            self.notice = Some(fill(tr("could not change {0}: {1}"), &[&dir.display(), &e]).into());
        }
        self.reread_extensions(cx);
    }

    fn ask_remove_extension(&mut self, e: &Installed, window: &mut Window, cx: &mut Context<Self>) {
        let dir = e.dir.clone();
        let answer = window.prompt(
            PromptLevel::Warning,
            &fill(tr("Remove {0}?"), &[&e.manifest.name]),
            Some(tr("Its files are deleted from the extensions folder.")),
            &[tr("Remove"), tr("Cancel")],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await != Ok(0) {
                return;
            }
            this.update(cx, |s, cx| {
                if let Err(e) = extensions::remove(&dir) {
                    s.notice =
                        Some(fill(tr("could not remove {0}: {1}"), &[&dir.display(), &e]).into());
                }
                s.reread_extensions(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The dialog.
    pub(crate) fn extensions_view(&self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let d = self.ext_dlg.as_ref()?;
        let button = |id: (&'static str, usize), text: &str| {
            div()
                .id(id)
                .px_2()
                .py(px(2.0))
                .rounded(px(3.0))
                .border_1()
                .border_color(t.border)
                .text_color(t.muted)
                .hover(|d| d.bg(t.elevated).text_color(t.text))
                .child(text.to_owned())
        };
        let rows = d.found.iter().enumerate().map(|(i, e)| {
            let m = &e.manifest;
            let (dir, on) = (e.dir.clone(), e.enabled);
            let ext = e.clone();
            let counts = fill(
                tr("{0} formats, {1} palettes"),
                &[&m.formats.len(), &m.palettes.len()],
            );
            div()
                .flex()
                .items_center()
                .gap_2()
                .py_1()
                .border_b_1()
                .border_color(t.border)
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_color(if on { t.text } else { t.muted })
                                .child(format!("{} {}", m.name, m.version)),
                        )
                        .child(
                            div()
                                .text_color(t.muted)
                                .child(if m.description.is_empty() {
                                    counts
                                } else {
                                    format!("{}. {counts}", m.description)
                                }),
                        ),
                )
                .children(on.then(|| {
                    // Each palette loads into the open document with one click.
                    div()
                        .flex()
                        .gap_1()
                        .children(e.palettes().into_iter().enumerate().map(|(k, p)| {
                            let label = p
                                .file_stem()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            button(("ext-palette", i * 64 + k), &label)
                                .on_click(cx.listener(move |s, _, _, cx| s.palette_file(&p, cx)))
                        }))
                }))
                .child(
                    button(
                        ("ext-switch", i),
                        if on { tr("turn off") } else { tr("turn on") },
                    )
                    .on_click(cx.listener(move |s, _, _, cx| s.switch_extension(&dir, !on, cx))),
                )
                .child(button(("ext-remove", i), tr("remove")).on_click(
                    cx.listener(move |s, _, window, cx| s.ask_remove_extension(&ext, window, cx)),
                ))
        });
        let errors = d
            .errors
            .iter()
            .map(|e| div().text_color(t.danger).child(e.clone()));
        Some(
            div()
                .absolute()
                .top(px(60.0))
                .left_1_2()
                .ml(px(-240.0))
                .w(px(480.0))
                .flex()
                .flex_col()
                .gap_1()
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
                                .child(tr("Extensions").to_owned()),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_1()
                                .child(
                                    button(("ext-install", 0), tr("install from a file"))
                                        .on_click(cx.listener(|s, _, _, cx| s.pick_extension(cx))),
                                )
                                .child(
                                    button(("ext-close", 0), tr("close")).on_click(
                                        cx.listener(|s, _, _, cx| s.toggle_extensions(cx)),
                                    ),
                                ),
                        ),
                )
                .when(d.found.is_empty(), |el| {
                    el.child(
                        div().text_color(t.muted).child(
                            tr("No extensions yet. Pick the extension.json of one to install it.")
                                .to_owned(),
                        ),
                    )
                })
                .children(rows)
                .children(errors)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use xd_art_lua::extensions;

    /// The example in `examples/extension` installs, and its format and palette work.
    #[test]
    fn the_example_extension_installs_and_works() {
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/extension");
        let root = std::env::temp_dir().join(format!("xd-art-extdlg-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(&root).unwrap();
        let e = extensions::install(&example.join(extensions::MANIFEST), &root).unwrap();
        assert_eq!(e.manifest.name, "gray-tools");
        let pal =
            xd_art_fmt::palette::load(&e.palettes()[0], &xd_art_fmt::container::Limits::default())
                .unwrap();
        assert_eq!(pal.len(), 4);
        let formats: Vec<_> = extensions::format_scripts(&root)
            .iter()
            .flat_map(|s| xd_art_lua::formats::load(s).unwrap())
            .collect();
        let f = super::super::scriptfmt::find(formats, Path::new("a.pgm"), false).unwrap();
        let s = super::super::scriptfmt::open(
            &f,
            b"P5\n2 1\n255\n\x10\xf0",
            &xd_art_fmt::container::Limits::default(),
        )
        .unwrap();
        assert_eq!(s.size(), (2, 1));
        let bytes = super::super::scriptfmt::write(&f, &s, 0).unwrap();
        assert!(bytes.ends_with(&[0x10, 0xf0]), "{bytes:?}");
        std::fs::remove_dir_all(&root).ok();
    }
}
