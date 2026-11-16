//! What the canvas shows with no document open: templates that make a sprite in one
//! click, and the documents opened or saved last. The recent list comes from the
//! preferences already in memory; nothing on disk is checked to draw it, so a file
//! that went away only shows when it is clicked.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_doc::color::ColorMode;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::newdlg::{Background, Spec};

/// How many recent documents are kept.
pub const RECENT: usize = 10;

/// The templates: common sizes in each color mode.
#[must_use]
pub fn templates() -> Vec<(&'static str, Spec)> {
    let s = |w: u32, mode: ColorMode, bg: Background| Spec { w, h: w, mode, bg };
    vec![
        (
            mark("16 icon"),
            s(16, ColorMode::Indexed, Background::Transparent),
        ),
        (
            mark("32 character"),
            s(32, ColorMode::Rgba, Background::Transparent),
        ),
        (
            mark("64 portrait"),
            s(64, ColorMode::Rgba, Background::Transparent),
        ),
        (
            mark("128 scene"),
            s(128, ColorMode::Rgba, Background::White),
        ),
        (
            mark("32 gray"),
            s(32, ColorMode::Gray, Background::Transparent),
        ),
        (
            mark("64 indexed"),
            s(64, ColorMode::Indexed, Background::Black),
        ),
    ]
}

/// Puts `path` first in `list`, without repeats, at most [`RECENT`] long.
pub fn remember(list: &mut Vec<PathBuf>, path: &Path) {
    list.retain(|p| p != path);
    list.insert(0, path.to_path_buf());
    list.truncate(RECENT);
}

impl Studio {
    /// Makes a sprite from a template.
    pub(crate) fn use_template(&mut self, spec: Spec, cx: &mut Context<Self>) {
        self.untitled += 1;
        match spec.build(self.untitled) {
            Ok(doc) => self.add(doc, cx),
            Err(e) => self.notice = Some(tr(&e.to_string()).to_owned().into()),
        }
        cx.notify();
    }

    /// Keeps `path` in the recent list.
    pub(crate) fn remember_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        remember(&mut self.prefs.recents, path);
        self.store(cx);
    }

    /// The welcome screen.
    pub(crate) fn welcome(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let recovery = self.recovery_view(t, cx);
        let card = |id: (&'static str, usize)| {
            div()
                .id(id)
                .px_3()
                .py_2()
                .rounded(px(5.0))
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .hover(|d| d.border_color(t.accent))
        };
        let templates = templates()
            .into_iter()
            .enumerate()
            .map(|(i, (name, spec))| {
                card(("template", i))
                    .w(px(120.0))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .on_click(cx.listener(move |s, _, _, cx| s.use_template(spec, cx)))
                    .child(div().text_color(t.text).child(tr(name).to_owned()))
                    .child(
                        div()
                            .text_size(theme::size::small())
                            .text_color(t.muted)
                            .child(format!("{} x {}, {}", spec.w, spec.h, tr(spec.mode.name()))),
                    )
            });
        let recents = self.prefs.recents.iter().enumerate().map(|(i, p)| {
            let path = p.clone();
            let name = p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            div()
                .id(("recent-doc", i))
                .px_2()
                .py_1()
                .rounded(px(3.0))
                .flex()
                .gap_3()
                .hover(|d| d.bg(t.elevated))
                .on_click(cx.listener(move |s, _, _, cx| s.open_paths(vec![path.clone()], cx)))
                .child(div().text_color(t.text).child(name))
                .child(
                    div()
                        .text_size(theme::size::small())
                        .text_color(t.muted)
                        .overflow_hidden()
                        .child(
                            p.parent()
                                .map(|d| d.display().to_string())
                                .unwrap_or_default(),
                        ),
                )
        });
        div()
            .id("welcome")
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .bg(t.canvas)
            .overflow_y_scroll()
            .children(recovery)
            .child(
                div()
                    .text_size(theme::size::title())
                    .text_color(t.text)
                    .child(tr("New sprite").to_owned()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_2()
                    .max_w(px(560.0))
                    .children(templates),
            )
            .child(
                div()
                    .text_size(theme::size::small())
                    .text_color(t.muted)
                    .child(fill(
                        tr("{0} for any size, {1} to open a file"),
                        &[
                            &self.keys_of("new sprite").unwrap_or_default(),
                            &self.keys_of("open a sprite or image").unwrap_or_default(),
                        ],
                    )),
            )
            .when(!self.prefs.recents.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(theme::size::title())
                        .text_color(t.text)
                        .child(tr("Recent").to_owned()),
                )
                .child(div().flex().flex_col().min_w(px(360.0)).children(recents))
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_build_sprites() {
        for (name, spec) in templates() {
            let doc = spec.build(1).unwrap();
            assert_eq!(doc.sprite.size(), (spec.w, spec.h), "{name}");
            assert_eq!(doc.sprite.mode(), spec.mode, "{name}");
            assert!(!doc.dirty(), "a template starts unchanged");
        }
    }

    #[test]
    fn recent_documents_are_kept_in_order() {
        let mut l = Vec::new();
        for i in 0..15 {
            remember(&mut l, Path::new(&format!("{i}.xda")));
        }
        assert_eq!(l.len(), RECENT);
        assert_eq!(l[0], PathBuf::from("14.xda"));
        remember(&mut l, Path::new("10.xda"));
        assert_eq!(l[0], PathBuf::from("10.xda"));
        assert_eq!(l.len(), RECENT);
    }
}
