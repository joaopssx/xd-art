//! What the canvas shows with no document open: templates that make a sprite in one
//! click, and the documents opened or saved last. The recent list comes from the
//! preferences already in memory and is drawn at once; the size, frame count and
//! thumbnail of each `.xda` file are read afterwards in the background (only the
//! small chunks, see `xda::summary`) and fill in when ready.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyElement, Context, RenderImage, div, prelude::*, px};
use xd_art_doc::color::ColorMode;
use xd_art_text::{fill, mark, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::newdlg::{Background, Spec};

/// Thumbnail side on the welcome screen, in logical pixels.
const THUMB: f32 = 40.0;

/// What is known about a recent file: a line of text and a thumbnail.
pub type RecentInfo = HashMap<PathBuf, (String, Option<Arc<RenderImage>>)>;

/// The text for a summary: size, frames and layers.
#[must_use]
pub fn describe(s: &xd_art_fmt::xda::Summary) -> String {
    fill(
        tr("{0} x {1}, {2} frames, {3} layers"),
        &[&s.size.0, &s.size.1, &s.frames, &s.layers],
    )
}

/// The thumbnail of a summary at `side` device pixels, over the dark checkerboard.
fn picture_of(s: &xd_art_fmt::xda::Summary, side: u32) -> Option<Arc<RenderImage>> {
    let (w, h, px) = s.thumbnail.as_ref()?;
    let img = xd_art_doc::image::Image::from_bytes(*w, *h, ColorMode::Rgba, px.clone()).ok()?;
    let k = (side as f32 / (*w).max(*h) as f32).max(0.01);
    let size = (((*w as f32) * k) as u32, ((*h as f32) * k) as u32);
    let rgba = super::anim::sample(&img, size, [[40, 42, 48], [52, 55, 62]]);
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])))
}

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
        let palette = (spec.mode == xd_art_doc::color::ColorMode::Indexed)
            .then(super::swatches::default_palette)
            .flatten();
        match spec.build_with(self.untitled, palette) {
            Ok(doc) => self.add(doc, cx),
            Err(e) => self.notice = Some(tr(&e.to_string()).to_owned().into()),
        }
        cx.notify();
    }

    /// Keeps `path` in the recent list.
    pub(crate) fn remember_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        remember(&mut self.prefs.recents, path);
        // The old thumbnails leave the image atlas with the next frame.
        if let Some(old) = self.recent_info.take() {
            self.recent_retired
                .extend(old.into_values().filter_map(|(_, img)| img));
        }
        self.store(cx);
    }

    /// Reads the summaries of the recent `.xda` files in the background, once.
    fn load_recent_info(&mut self, cx: &mut Context<Self>) {
        if self.recent_info.is_some() {
            return;
        }
        self.recent_info = Some(RecentInfo::new());
        let paths: Vec<PathBuf> = self
            .prefs
            .recents
            .iter()
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xda")))
            .cloned()
            // Backups are .xda files too; their thumbnails show in the recovery list.
            .chain(self.backups.iter().map(|b| b.file.clone()))
            .collect();
        let side = (THUMB * self.dpr).round() as u32;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let limits = xd_art_fmt::container::Limits::default();
                    paths
                        .into_iter()
                        .filter_map(|p| {
                            let s = xd_art_fmt::xda::summary_file(&p, &limits).ok()?;
                            Some((p, (describe(&s), picture_of(&s, side))))
                        })
                        .collect::<RecentInfo>()
                })
                .await;
            this.update(cx, |s, cx| {
                s.recent_info = Some(read);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A note about the crash report an earlier run left, if any.
    fn crash_view(&mut self, t: Palette, cx: &mut Context<Self>) -> Option<AnyElement> {
        let found = self.crashes.get_or_insert_with(|| {
            crate::crash::dir()
                .map(|d| crate::crash::list(&d))
                .unwrap_or_default()
        });
        let newest = found.first()?.clone();
        let button = |id: &'static str, text: &str| {
            div()
                .id(id)
                .px_2()
                .rounded(px(3.0))
                .border_1()
                .border_color(t.border)
                .text_color(t.text)
                .hover(|d| d.bg(t.elevated))
                .child(text.to_owned())
        };
        let shown = newest.clone();
        Some(
            div()
                .min_w(px(360.0))
                .max_w(px(560.0))
                .flex()
                .flex_col()
                .gap_1()
                .p_2()
                .rounded(px(5.0))
                .border_1()
                .border_color(t.danger)
                .text_size(theme::size::small())
                .child(
                    div()
                        .text_color(t.text)
                        .child(tr("Studio closed unexpectedly last time.").to_owned()),
                )
                .child(div().text_color(t.muted).child(fill(
                    tr("A report was kept on this computer, nothing was sent: {0}"),
                    &[&newest.display()],
                )))
                .child(
                    div()
                        .flex()
                        .gap_1()
                        .child(
                            button("crash-show", tr("show the report"))
                                .on_click(cx.listener(move |_, _, _, cx| cx.reveal_path(&shown))),
                        )
                        .child(button("crash-dismiss", tr("dismiss")).on_click(cx.listener(
                            |s, _, _, cx| {
                                for f in s.crashes.take().unwrap_or_default() {
                                    std::fs::remove_file(f).ok();
                                }
                                s.crashes = Some(Vec::new());
                                cx.notify();
                            },
                        ))),
                )
                .into_any_element(),
        )
    }

    /// The welcome screen.
    pub(crate) fn welcome(&mut self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        self.load_recent_info(cx);
        let recovery = self.recovery_view(t, cx);
        let crashed = self.crash_view(t, cx);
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
        let info = self.recent_info.clone().unwrap_or_default();
        let mut retired = std::mem::take(&mut self.recent_retired);
        let recents = self.prefs.recents.iter().enumerate().map(|(i, p)| {
            let path = p.clone();
            let name = p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            let (line, thumb) = info.get(p).cloned().unwrap_or_default();
            div()
                .id(("recent-doc", i))
                .px_2()
                .py_1()
                .rounded(px(3.0))
                .flex()
                .gap_3()
                .items_center()
                .hover(|d| d.bg(t.elevated))
                .on_click(cx.listener(move |s, _, _, cx| s.open_paths(vec![path.clone()], cx)))
                .child(
                    div()
                        .size(px(THUMB))
                        .flex_none()
                        .rounded(px(3.0))
                        .bg(t.panel)
                        .when_some(thumb, |d, img| {
                            d.child(super::anim::picture(img, std::mem::take(&mut retired)))
                        }),
                )
                .child(div().text_color(t.text).child(name))
                .when(!line.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(theme::size::small())
                            .text_color(t.muted)
                            .child(line),
                    )
                })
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
            .children(crashed)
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

    #[test]
    fn recent_lines_say_size_frames_and_layers() {
        let mut sp = xd_art_doc::sprite::Sprite::new(12, 7, ColorMode::Rgba).unwrap();
        sp.add_frame(1);
        let bytes = xd_art_fmt::xda::save(&sp);
        let sum =
            xd_art_fmt::xda::summary(&bytes, &xd_art_fmt::container::Limits::default()).unwrap();
        let line = describe(&sum);
        assert!(line.starts_with("12 x 7, 2 "), "{line}");
        assert!(picture_of(&sum, 40).is_some());
    }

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
